use kritzel_core::{
    endless::{EndlessData, Frame},
    study::{Cover, StudyData, StudyState},
    KritzelFile,
};
use serde_json::{json, Value};
fn cover(id: &str) -> Cover {
    serde_json::from_value(json!({"id":id,"x":10,"y":20,"w":100,"h":40,"c":-1})).unwrap()
}
#[test]
fn study_edit_preserves_unknown_records_fields_and_other_pages() {
    let raw=br#" {"v":1,"future":{"a":1},"pages":{"p":[{"id":"c","x":1,"y":2,"w":100,"h":40,"future":true},{"futureRecord":17}],"other":[{"future":2}]}} "#;
    let mut data = StudyData::read(raw).unwrap();
    assert_eq!(data.write().unwrap(), raw);
    data.put("p", cover("c")).unwrap();
    let value: Value = serde_json::from_slice(&data.write().unwrap()).unwrap();
    assert_eq!(value["future"], json!({"a":1}));
    assert_eq!(value["pages"]["p"][0]["future"], true);
    assert_eq!(value["pages"]["p"][1]["futureRecord"], 17);
    assert_eq!(value["pages"]["other"], json!([{"future":2}]));
    assert_eq!(data.hit("p", 30., 30., 0.).unwrap().id, "c");
    data.remove("p", "c").unwrap();
    assert!(data.covers("p").is_empty());
    let value: Value = serde_json::from_slice(&data.write().unwrap()).unwrap();
    assert_eq!(value["pages"]["p"], json!([{"futureRecord":17}]));
}
#[test]
fn study_mode_resets_and_page_actions_do_not_affect_other_pages() {
    let mut data = StudyData::default();
    data.put("p", cover("c1")).unwrap();
    data.put("other", cover("c2")).unwrap();
    let mut state = StudyState::default();
    state.reveal_all(&data);
    assert_eq!(state.revealed.len(), 2);
    state.set_active(true);
    assert!(state.revealed.is_empty());
    state.reveal_page(&data, "p");
    assert!(state.revealed.contains("c1"));
    assert!(!state.revealed.contains("c2"));
    state.toggle("c1");
    assert!(state.revealed.is_empty());
    state.reveal_all(&data);
    state.hide_page(&data, "p");
    assert_eq!(state.revealed.len(), 1);
    assert!(Cover::from_drag("x".into(), (0., 0.), (11., 100.), -1).is_none());
    assert!(
        Cover::from_drag("x".into(), (50., 60.), (10., 20.), -1)
            .unwrap()
            .outline()
            .len()
            > 8
    );
}

#[test]
fn paper_duplicate_keeps_pdf_and_extensions_but_covers_have_independent_ids() {
    let mut file = KritzelFile::new(
        serde_json::from_value(json!({
            "id": "study",
            "sources": ["pdf"],
            "pages": [{"id":"p","w":300,"h":400,"tpl":"BLANK","src":"pdf","idx":0,"future":true}]
        }))
        .unwrap(),
    );
    file.pages
        .get_mut("p")
        .unwrap()
        .extra
        .insert("unknown".into(), 17.into());
    file.set_entry("sources/pdf.pdf", b"%PDF-source".to_vec());
    let mut original = cover("copy-cover-1");
    original.extra.insert("pattern".into(), json!("future"));
    file.put_cover("p", original.clone()).unwrap();
    file.duplicate_paper_page("p", "copy").unwrap();
    let mut expected = file.meta.pages[0].clone();
    expected.id = "copy".into();
    assert_eq!(file.meta.pages[1], expected);
    assert_eq!(file.pages["p"], file.pages["copy"]);
    assert_eq!(file.meta.sources, ["pdf"]);
    let mut cloned = original.clone();
    cloned.id = "copy-cover-2".into();
    assert_eq!(
        file.study_data().unwrap().covers("copy"),
        std::slice::from_ref(&cloned)
    );
    assert_eq!(
        file.study_data().unwrap().covers("p"),
        std::slice::from_ref(&original)
    );
    file.remove_cover("copy", &cloned.id).unwrap();
    assert_eq!(file.study_data().unwrap().covers("p"), [original]);
    let before = file.clone();
    assert!(file.duplicate_paper_page("p", "copy").is_err());
    assert!(file.duplicate_paper_page("p", "../escape").is_err());
    assert_eq!(before, file);
}
#[test]
fn endless_frames_preserve_unknowns_and_export_in_number_order() {
    let raw=br#"{"v":1,"future":true,"pages":{"p":{"futurePage":"keep","origin":[-20,10],"bg":"GRID","show":true,"frames":[{"id":"f1","x":0,"y":0,"w":595,"h":842,"n":2,"futureFrame":true},{"id":"f2","x":600,"y":0,"w":595,"h":842,"n":1},{"unknown":17}]}}}"#;
    let mut data = EndlessData::read(raw).unwrap();
    assert_eq!(data.write().unwrap(), raw);
    let mut config = data.config("p");
    assert_eq!(config.origin, [-20., 10.]);
    assert_eq!(config.frames.len(), 2);
    config.frames[0].x = 20.;
    data.set_config("p", config).unwrap();
    assert_eq!(
        data.export_frames("p")
            .iter()
            .map(|f| f.id.as_str())
            .collect::<Vec<_>>(),
        vec!["f2", "f1"]
    );
    let value: Value = serde_json::from_slice(&data.write().unwrap()).unwrap();
    assert_eq!(value["future"], true);
    assert_eq!(value["pages"]["p"]["futurePage"], "keep");
    assert_eq!(value["pages"]["p"]["frames"][0]["futureFrame"], true);
    assert_eq!(value["pages"]["p"]["frames"][2], json!({"unknown":17}));
}
#[test]
fn future_or_damaged_sidecars_cannot_be_overwritten() {
    for raw in [
        br#"{"v":2,"pages":{},"future":true}"#.as_slice(),
        br#"{"v":1,"pages":"broken"}"#.as_slice(),
    ] {
        let mut study = StudyData::read(raw).unwrap();
        assert!(study.put("p", cover("c")).is_err());
        assert_eq!(study.write().unwrap(), raw);
        let mut endless = EndlessData::read(raw).unwrap();
        assert!(endless.set_config("p", Default::default()).is_err());
        assert_eq!(endless.write().unwrap(), raw);
    }
    assert!(StudyData::read(b"broken").is_err());
    assert!(EndlessData::read(b"[]").is_err());
    let mut endless = EndlessData::default();
    let mut config = endless.config("p");
    let f: Frame =
        serde_json::from_value(json!({"id":"f","x":0,"y":0,"w":100,"h":100,"n":1})).unwrap();
    config.frames = vec![f.clone(), f];
    assert!(endless.set_config("p", config).is_err());
}

#[test]
fn deleting_a_paper_page_sets_its_content_aside_and_keeps_the_last_page() {
    let mut file = KritzelFile::new(
        serde_json::from_value(json!({
            "id": "del",
            "pages": [
                {"id":"a","w":300,"h":400,"tpl":"BLANK"},
                {"id":"b","w":300,"h":400,"tpl":"LINED"},
                {"id":"c","w":300,"h":400,"tpl":"GRID"}
            ]
        }))
        .unwrap(),
    );
    file.pages
        .get_mut("b")
        .unwrap()
        .extra
        .insert("inhalt".into(), 5.into());
    file.put_cover("b", cover("weg")).unwrap();
    file.put_cover("c", cover("bleibt")).unwrap();
    assert_eq!(file.delete_paper_page("b").unwrap(), 0);
    let ids: Vec<_> = file.meta.pages.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["a", "c"]);
    assert!(!file.pages.contains_key("b"));
    let backup: Value =
        serde_json::from_slice(file.entry("pages/b.json.geloescht").unwrap()).unwrap();
    assert_eq!(backup["inhalt"], 5);
    assert!(file.study_data().unwrap().covers("b").is_empty());
    assert_eq!(file.study_data().unwrap().covers("c").len(), 1);
    // Stays like this after saving, and the last page cannot be deleted.
    let mut reopened = KritzelFile::read(&file.write().unwrap()).unwrap();
    assert!(reopened.entry("pages/b.json.geloescht").is_some());
    assert_eq!(reopened.delete_paper_page("a").unwrap(), 0);
    assert!(reopened.delete_paper_page("c").is_err());
    assert!(reopened.delete_paper_page("fehlt").is_err());
}

/// Page sidebar: hold and drag reorders pages; the content is tied to the ID and moves along.
#[test]
fn moving_a_page_keeps_its_content_and_survives_saving() {
    let mut file = KritzelFile::new(
        serde_json::from_value(json!({
            "id": "d",
            "pages": [
                {"id":"a","w":300,"h":400,"tpl":"BLANK"},
                {"id":"b","w":300,"h":400,"tpl":"LINED"},
                {"id":"c","w":300,"h":400,"tpl":"GRID"}
            ]
        }))
        .unwrap(),
    );
    file.pages
        .entry("a".into())
        .or_default()
        .extra
        .insert("inhalt".into(), 1.into());
    let ids = |f: &KritzelFile| {
        f.meta
            .pages
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(file.move_paper_page(0, 2).unwrap(), 2);
    assert_eq!(ids(&file), ["b", "c", "a"]);
    assert_eq!(file.move_paper_page(2, 1).unwrap(), 1);
    assert_eq!(ids(&file), ["b", "a", "c"]);
    assert_eq!(
        file.move_paper_page(1, 1).unwrap(),
        1,
        "gleiche Stelle ändert nichts"
    );
    assert_eq!(ids(&file), ["b", "a", "c"]);
    assert!(file.move_paper_page(3, 0).is_err());
    assert!(file.move_paper_page(0, 3).is_err());
    let reopened = KritzelFile::read(&file.write().unwrap()).unwrap();
    assert_eq!(ids(&reopened), ["b", "a", "c"]);
    assert_eq!(reopened.pages["a"].extra["inhalt"], 1);
}

#[test]
fn a_blank_page_goes_above_or_below_and_copies_paper_but_not_pdf() {
    let meta: kritzel_core::DocMeta = serde_json::from_value(json!({
        "id": "d", "title": "D",
        "pages": [
            {"id": "a", "w": 595, "h": 842, "tpl": "GRID", "sp": 14, "paper": "#FFF8E1"},
            {"id": "pdf", "w": 842, "h": 595, "tpl": "BLANK", "src": "skript", "idx": 3}
        ]
    }))
    .unwrap();
    let mut file = KritzelFile::new(meta);
    let like = file.meta.pages[0].clone();
    // Below the first page: same format, squared with spacing and paper color.
    assert_eq!(file.insert_blank_page(1, "below", &like).unwrap(), 1);
    let below = &file.meta.pages[1];
    assert_eq!(
        (below.w, below.h, below.tpl.as_str()),
        (595.0, 842.0, "GRID")
    );
    assert_eq!(below.extra["sp"], json!(14));
    assert_eq!(below.extra["paper"], json!("#FFF8E1"));
    assert!(file.pages["below"].elements.is_empty());
    // Over a PDF page: blank paper in the PDF page's format, without a PDF reference.
    let pdf = file.meta.pages[2].clone();
    assert_eq!(file.insert_blank_page(2, "above", &pdf).unwrap(), 2);
    let above = &file.meta.pages[2];
    assert_eq!(
        (above.w, above.h, above.tpl.as_str()),
        (842.0, 595.0, "BLANK")
    );
    assert!(!above.extra.contains_key("src") && !above.extra.contains_key("idx"));
    let order: Vec<&str> = file.meta.pages.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(order, ["a", "below", "above", "pdf"]);
    // Duplicate or invalid ID: rejected; a position past the end lands at the end.
    assert!(file.insert_blank_page(0, "a", &like).is_err());
    assert!(file.insert_blank_page(0, "../x", &like).is_err());
    assert_eq!(file.insert_blank_page(99, "end", &like).unwrap(), 4);
}
