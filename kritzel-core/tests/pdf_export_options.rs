//! Export dialog (requested 2026-11-09): page selection, content filter, vector or image.
use kritzel_core::model::Element;
use kritzel_core::pdf_export::{prepare, vector_blocker, ExportOptions, PageChoice};
use kritzel_core::KritzelFile;
use serde_json::json;

fn notebook() -> KritzelFile {
    let mut file = KritzelFile::new(
        serde_json::from_value(json!({
            "id": "export",
            "title": "Übung",
            "pages": [
                {"id":"a","w":595,"h":842,"tpl":"LINED"},
                {"id":"b","w":595,"h":842,"tpl":"GRID"},
                {"id":"c","w":595,"h":842,"tpl":"BLANK"}
            ]
        }))
        .unwrap(),
    );
    for id in ["a", "b", "c"] {
        file.pages.entry(id.into()).or_default().elements = serde_json::from_value(json!([
            {"t":"s","id":format!("{id}s"),"pen":"BALLPOINT","c":-16777216,"w":3,"p":[80,200,0.5,200,170,0.7]},
            {"t":"f","id":format!("{id}f"),"k":"RECT","pen":"BALLPOINT","c":-14575885,"w":2,"p":[100,300,300,420]},
            {"t":"x","id":format!("{id}x"),"text":"Text","x":100,"y":480,"size":24,"c":-16777216},
            {"t":"c","id":format!("{id}c"),"x":50,"y":50,"n":1,"text":"Kommentar"}
        ]))
        .unwrap();
    }
    file
}

fn kinds(file: &KritzelFile, page: &str) -> Vec<&'static str> {
    file.pages[page]
        .elements
        .iter()
        .map(|e| match e {
            Element::Stroke(_) => "s",
            Element::Shape(_) => "f",
            Element::Text(_) => "x",
            Element::Comment(_) => "c",
            Element::Image(_) => "i",
            Element::Diagram(_) => "g",
            Element::Unknown(_) => "?",
        })
        .collect()
}

#[test]
fn page_choice_lists_only_valid_pages() {
    assert_eq!(PageChoice::All.indices(3), [0, 1, 2]);
    assert_eq!(PageChoice::One(1).indices(3), [1]);
    assert!(PageChoice::One(5).indices(3).is_empty());
    assert_eq!(
        PageChoice::Range(2, 0).indices(3),
        [0, 1, 2],
        "umgedreht gilt auch"
    );
    assert_eq!(PageChoice::Range(1, 9).indices(3), [1, 2]);
    assert_eq!(PageChoice::Odd.indices(5), [0, 2, 4], "pages 1, 3, 5");
    assert_eq!(PageChoice::Even.indices(5), [1, 3]);
}

#[test]
fn page_ranges_read_like_a_printer_dialog_and_round_trip() {
    use kritzel_core::pdf_export::{format_page_ranges, parse_page_ranges};
    assert_eq!(
        parse_page_ranges("1-4, 6-8, 12", 12).unwrap(),
        [0, 1, 2, 3, 5, 6, 7, 11]
    );
    assert_eq!(parse_page_ranges(" 3 ", 5).unwrap(), [2], "a single page");
    assert_eq!(
        parse_page_ranges("4–2; 2 5", 5).unwrap(),
        [1, 2, 3, 4],
        "en dash, reversed, semicolon, spaces, each once"
    );
    assert_eq!(parse_page_ranges("4-", 6).unwrap(), [3, 4, 5]);
    assert_eq!(parse_page_ranges("-2", 6).unwrap(), [0, 1]);
    assert!(parse_page_ranges("", 6).unwrap().is_empty());
    assert!(parse_page_ranges("0", 6).is_err());
    assert!(parse_page_ranges("7", 6).is_err());
    assert!(parse_page_ranges("a-b", 6).is_err());
    assert_eq!(format_page_ranges(&[5, 0, 1, 2, 3, 7, 8, 3]), "1-4, 6, 8-9");
    let text = format_page_ranges(&[0, 2, 3, 4, 9]);
    assert_eq!(parse_page_ranges(&text, 10).unwrap(), [0, 2, 3, 4, 9]);
}

#[test]
fn prepare_keeps_chosen_pages_and_content() {
    let file = notebook();
    let all = prepare(&file, &[0, 1, 2], &ExportOptions::default());
    assert_eq!(kinds(&all, "a"), ["s", "f", "x", "c"]);
    let options = ExportOptions {
        drawings: false,
        comments: false,
        template: false,
        ..Default::default()
    };
    let only = prepare(&file, &[2, 0], &options);
    let ids: Vec<_> = only.meta.pages.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["c", "a"], "Reihenfolge der Wahl");
    assert!(!only.pages.contains_key("b"));
    assert_eq!(kinds(&only, "a"), ["x"], "nur Text bleibt");
    assert!(only.meta.pages.iter().all(|p| p.tpl == "BLANK"));
    // The original stays unchanged.
    assert_eq!(kinds(&file, "a"), ["s", "f", "x", "c"]);
}

#[test]
fn vector_is_blocked_only_by_pdf_backgrounds_and_endless_pages() {
    let mut file = notebook();
    assert_eq!(vector_blocker(&file.meta), None);
    file.meta.pages[1].extra.insert("src".into(), "pdf".into());
    assert!(vector_blocker(&file.meta).is_some());
    // Without PDF backgrounds it works as vector again.
    let options = ExportOptions {
        pdf_backgrounds: false,
        ..Default::default()
    };
    assert_eq!(
        vector_blocker(&prepare(&file, &[0, 1, 2], &options).meta),
        None
    );
    // For the dialog without a copy: only the selected pages count.
    use kritzel_core::pdf_export::vector_blocker_for;
    let all = ExportOptions::default();
    assert!(vector_blocker_for(&file.meta, &[0, 1, 2], &all).is_some());
    assert_eq!(vector_blocker_for(&file.meta, &[0, 2], &all), None);
    assert_eq!(vector_blocker_for(&file.meta, &[1], &options), None);
}

#[test]
fn export_options_are_remembered_in_the_settings() {
    let mut settings: kritzel_core::settings::Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.pdf_export, ExportOptions::default());
    assert!(
        !settings.pdf_export.covers,
        "Lernabdeckungen standardmässig nicht"
    );
    settings.pdf_export.dpi = 300;
    settings.pdf_export.covers = true;
    let back: kritzel_core::settings::Settings =
        serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
    assert_eq!(back.pdf_export.dpi, 300);
    assert!(back.pdf_export.covers);
}

#[cfg(feature = "pdf")]
#[test]
fn filtered_vector_export_has_the_chosen_pages_and_comment_pages() {
    use kritzel_core::pdf_overlay::{export_vector_with, VectorOptions};
    let file = notebook();
    let pages = |bytes: Vec<u8>| {
        kritzel_core::pdf::page_sizes(std::sync::Arc::new(bytes))
            .unwrap()
            .len()
    };
    let two = prepare(&file, &[0, 2], &ExportOptions::default());
    let with = export_vector_with(
        &two,
        &VectorOptions {
            comments: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(pages(with) > 2, "Kommentarseiten nach den Seiten");
    let without = prepare(
        &file,
        &[0, 2],
        &ExportOptions {
            comments: false,
            ..Default::default()
        },
    );
    let plain = export_vector_with(&without, &VectorOptions::default()).unwrap();
    assert_eq!(pages(plain), 2);
}

/// Mixed export: paper pages as vector, the rest as finished images in the same PDF.
#[cfg(feature = "pdf")]
#[test]
fn mixed_export_keeps_paper_pages_vector_and_inserts_rendered_pages() {
    use kritzel_core::pdf_export::PageImage;
    use kritzel_core::pdf_overlay::{export_mixed, VectorOptions};
    use std::collections::BTreeMap;
    let mut file = notebook();
    file.meta.pages[1].extra.insert("src".into(), "pdf".into());
    let options = VectorOptions::default();
    assert!(
        export_mixed(&file, &options, &BTreeMap::new()).is_err(),
        "ohne Bild geht die PDF-Seite nicht"
    );
    let image = |w: f64, h: f64| PageImage {
        width_pt: w,
        height_pt: h,
        px_w: 10,
        px_h: 14,
        jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
    };
    let rendered = BTreeMap::from([(1, vec![image(500.0, 700.0), image(500.0, 700.0)])]);
    let bytes = export_mixed(&file, &options, &rendered).unwrap();
    let sizes = kritzel_core::pdf::page_sizes(std::sync::Arc::new(bytes)).unwrap();
    assert_eq!(
        sizes.len(),
        4,
        "Seite 1 Vektor, zwei Bilder für Seite 2, Seite 3 Vektor"
    );
    assert_eq!(sizes[0], (595.0, 842.0));
    assert_eq!(sizes[1], (500.0, 700.0));
    assert_eq!(sizes[3], (595.0, 842.0));
}

/// A notebook that is exactly one PDF: export onto the original, the background stays vector.
#[cfg(feature = "pdf")]
#[test]
fn a_single_source_with_another_name_exports_onto_its_original_too() {
    use kritzel_core::pdf_overlay::{adopt_single_source, export_on_original, open};
    let original = include_bytes!("fixtures/media.pdf").to_vec();
    let mut file =
        kritzel_core::assets::pdf_notebook("p".into(), "Skript".into(), 0, original.clone())
            .unwrap();
    // As the legacy Android app stored it: a source with an ID of its own.
    let bytes = file.entry("sources/pdf.pdf").unwrap().to_vec();
    file.remove_entry("sources/pdf.pdf");
    file.set_entry("sources/5b4f.pdf", bytes);
    for page in &mut file.meta.pages {
        page.extra.insert("src".into(), "5b4f".into());
    }
    file.meta.sources = vec!["5b4f".into()];
    let first = file.meta.pages[0].id.clone();
    file.pages.entry(first.clone()).or_default().elements = serde_json::from_value(serde_json::json!([
        {"t":"s","id":"s","pen":"BALLPOINT","c":-16777216,"w":3,"p":[80,200,0.5,200,170,0.7,320,230,0.5]}
    ]))
    .unwrap();
    assert!(export_on_original(&file, None).is_none());
    adopt_single_source(&mut file);
    let out = export_on_original(&file, None).expect("passt").unwrap();
    assert!(out.starts_with(&original));
    // The result opens again with the strokes.
    let again = open(out, "q".into(), "Skript".into(), 0).unwrap();
    assert_eq!(again.pages[&first].elements.len(), 1);
    // A second source or a paper page: left as it is.
    let mut mixed = file.clone();
    mixed.meta.pages[0].extra.remove("src");
    let before = mixed.meta.clone();
    adopt_single_source(&mut mixed);
    assert_eq!(mixed.meta, before);
}

#[cfg(feature = "pdf")]
#[test]
fn a_pdf_notebook_exports_onto_its_original_pages() {
    use kritzel_core::pdf_overlay::export_on_original;
    let original = include_bytes!("fixtures/media.pdf").to_vec();
    let mut file =
        kritzel_core::assets::pdf_notebook("p".into(), "Skript".into(), 0, original.clone())
            .unwrap();
    let first = file.meta.pages[0].id.clone();
    file.pages.entry(first).or_default().elements = serde_json::from_value(json!([
        {"t":"s","id":"s","pen":"BALLPOINT","c":-16777216,"w":3,"p":[80,200,0.5,200,170,0.7,320,230,0.5]}
    ]))
    .unwrap();
    let bytes = export_on_original(&file, None).expect("passt").unwrap();
    assert!(
        bytes.starts_with(&original),
        "das Original bleibt unverändert vorne"
    );
    let pages = |b: Vec<u8>| {
        kritzel_core::pdf::page_sizes(std::sync::Arc::new(b))
            .unwrap()
            .len()
    };
    assert_eq!(pages(bytes), pages(original.clone()));
    // Only some of the pages, or reordered: not onto the original.
    if file.meta.pages.len() > 1 {
        let mut part = file.clone();
        part.meta.pages.pop();
        assert!(export_on_original(&part, None).is_none());
    }
    let mut paper = notebook();
    assert!(
        export_on_original(&paper, None).is_none(),
        "Papierheft ohne PDF-Quelle"
    );
    paper.meta.pages.clear();
    assert!(export_on_original(&paper, None).is_none());
}
