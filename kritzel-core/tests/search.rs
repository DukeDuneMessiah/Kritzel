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
