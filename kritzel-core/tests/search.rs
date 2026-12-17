use kritzel_core::{
    search::{BookText, TextKind},
    KritzelFile,
};
use serde_json::json;

fn notebook() -> KritzelFile {
    let mut file = KritzelFile::new(
        serde_json::from_value(json!({
            "id": "heft",
            "pages": [{"id":"p1","w":300,"h":400,"tpl":"BLANK"},
                      {"id":"p2","w":300,"h":400,"tpl":"BLANK"}]
        }))
        .unwrap(),
    );
    file.pages.get_mut("p1").unwrap().elements.push(
        serde_json::from_value(json!({
            "t":"x","id":"t","x":0,"y":0,"size":14,"c":-1,
            "text":"Ein Text vor der Übung. İST\n\tWICHTIG für die Rechnung."
        }))
        .unwrap(),
    );
    file.pages.get_mut("p2").unwrap().elements.push(
        serde_json::from_value(json!({
            "t":"c","id":"c","x":0,"y":0,"n":1,"text":"ÜBUNG anschauen"
        }))
        .unwrap(),
    );
    file
}

#[test]
fn searches_notes_and_comments_in_page_order_and_keeps_display_case() {
    let book = BookText::notes(&notebook());
    let result = book.search("  üBuNG ", || false);
    assert_eq!(result.hits.len(), 2);
    assert_eq!(result.hits[0].kind, TextKind::Note);
    assert_eq!(result.hits[0].page_id, "p1");
    assert_eq!(result.hits[1].kind, TextKind::Comment);
    assert_eq!(result.hits[1].page_number, 2);
    let result = book.search("i\u{307}st   wichtig", || false);
    assert!(result.hits[0].excerpt.contains("İST WICHTIG"));
    assert!(book.search(" ", || false).hits.is_empty());
    assert!(book.search("übung", || true).hits.is_empty());
}

#[cfg(feature = "pdf")]
#[test]
fn finds_embedded_pdf_text_and_counts_missing_or_invalid_pages() {
    let mut file = notebook();
    let pages = ["pdf0".into(), "pdf1".into()];
    let bytes = include_bytes!("fixtures/media.pdf").to_vec();
    kritzel_core::assets::append_pdf(
        &mut file,
        "source",
        &pages,
        bytes,
        &[(300.0, 400.0), (400.0, 300.0)],
    )
    .unwrap();
    let mut broken = file.meta.pages[0].clone();
    broken.id = "bad-index".into();
    broken.extra.insert("src".into(), json!("source"));
    broken.extra.insert("idx".into(), json!(999));
    file.meta.pages.push(broken.clone());
    broken.id = "missing-source".into();
    broken.extra.insert("src".into(), json!("missing"));
    file.meta.pages.push(broken);
    let book = BookText::with_pdf(&file);
    let first = book.search("mathe: 2  +  2", || false);
    assert_eq!(first.hits.len(), 1);
    assert_eq!(first.hits[0].kind, TextKind::Pdf);
    assert_eq!(first.hits[0].page_id, "pdf0");
    assert_eq!(first.hits[0].page_number, 3);
    assert_eq!(first.unreadable_pdf_pages, 2);
    let second = book.search("zweite seite", || false);
    assert_eq!(second.hits[0].page_id, "pdf1");
}

#[cfg(feature = "pdf")]
#[test]
fn finds_inserted_pdf_pages_and_clips_on_canvas() {
    let mut file = notebook();
    let bytes = include_bytes!("fixtures/media.pdf").to_vec();
    let ids = kritzel_core::assets::place_pdf_pages(
        &mut file,
        "p1",
        "canvaspdf",
        bytes,
        (40.0, 80.0),
        16.0,
    )
    .unwrap();
    assert_eq!(ids.len(), 2);

    // Also attach a PDF clip with embedded clipText on page 2.
    let layout = kritzel_core::pdf_select::PageText {
        text: "Aufgabe Kraftfluss".into(),
        glyphs: "Aufgabe Kraftfluss"
            .char_indices()
            .enumerate()
            .map(|(i, (byte, ch))| kritzel_core::pdf_select::TextGlyph {
                range: byte..byte + ch.len_utf8(),
                bounds: kritzel_core::geom::Bounds {
                    l: 0.05 + i as f64 * 0.04,
                    t: 0.2,
                    r: 0.09 + i as f64 * 0.04,
                    b: 0.4,
                },
            })
            .collect(),
    };
    let clip_value = kritzel_core::clip_text::encode(&layout, [0.0, 0.0, 1.0, 1.0]).unwrap();
    let mut clip_img: kritzel_core::Element = serde_json::from_value(json!({
        "t": "i", "id": "clip1", "file": "clip1.png", "x": 10.0, "y": 20.0, "w": 200.0, "h": 100.0
    }))
    .unwrap();
    if let kritzel_core::Element::Image(ref mut image) = clip_img {
        image
            .extra
            .insert(kritzel_core::clip_text::KEY.into(), clip_value);
    }
    file.pages.get_mut("p2").unwrap().elements.push(clip_img);

    assert_eq!(
        kritzel_core::search::pdf_source_names(&file),
        vec!["canvaspdf".to_string()]
    );

    let book = BookText::with_pdf(&file);
    let first = book.search("mathe: 2 + 2", || false);
    assert_eq!(first.hits.len(), 1);
    assert_eq!(first.hits[0].kind, TextKind::Pdf);
    assert_eq!(first.hits[0].page_id, "p1");
    assert_eq!(first.hits[0].element.as_deref(), Some(ids[0].as_str()));

    let second = book.search("zweite seite", || false);
    assert_eq!(second.hits.len(), 1);
    assert_eq!(second.hits[0].page_id, "p1");
    assert_eq!(second.hits[0].element.as_deref(), Some(ids[1].as_str()));

    let clip = book.search("kraftfluss", || false);
    assert_eq!(clip.hits.len(), 1);
    assert_eq!(clip.hits[0].kind, TextKind::Pdf);
    assert_eq!(clip.hits[0].page_id, "p2");
    assert_eq!(clip.hits[0].element.as_deref(), Some("clip1"));

    // Verify match_bounds locates the word inside the decoded clip layout.
    let rects = layout.match_bounds("kraftfluss");
    assert_eq!(rects.len(), 1);
    assert!(rects[0].l > 0.3 && rects[0].r > rects[0].l);
}
