use super::*;
use hayro::hayro_syntax::object::Array;

/// Annotation references left on page 1.
fn remaining_annots(pdf: &[u8]) -> Vec<String> {
    let doc = Pdf::new(Arc::new(pdf.to_vec())).unwrap();
    let pages = doc.pages();
    let page = pages.iter().next().unwrap();
    let list = page.raw().get::<Array<'_>>(b"Annots").unwrap();
    list.raw_iter()
        .map(|item| match item {
            MaybeRef::Ref(r) => format!("{} R", r.obj_number),
            MaybeRef::NotRef(_) => "direct".into(),
        })
        .collect()
}

#[test]
fn sticky_notes_with_replies_and_highlight_notes_are_read() {
    let notes = read(&sample_pdf()).unwrap();
    assert_eq!(notes.len(), 1);
    let [sticky, highlight] = &notes[0][..] else {
        panic!("two notes expected: {:?}", notes[0]);
    };
    assert_eq!(
        sticky.text,
        "Woher kommt die Konstante a? Fläche!\n\nSiehe Satz 2.3"
    );
    assert_eq!(
        sticky.at,
        [510.0, 132.0],
        "center of the icon, y from the top"
    );
    assert_eq!(sticky.color, Some(0xFFCC00));
    assert!(sticky.rects.is_empty());
    assert_eq!(highlight.text, "Wichtig fuer die Pruefung");
    assert_eq!(highlight.rects, [[58.0, 52.0, 160.0, 76.0]]);
    assert_eq!(highlight.at, [160.0, 64.0], "at the end of the marked text");
    assert_eq!(highlight.color, Some(0x3399FF));
}

#[test]
fn take_over_makes_comments_and_removes_notes_replies_and_popups_only() {
    let taken = take_over(sample_pdf()).unwrap();
    let comments = &taken.pages[0];
    assert_eq!(comments.len(), 2);
    assert_eq!(comments.iter().map(|c| c.n).collect::<Vec<_>>(), [1.0, 2.0]);
    assert!(comments::anchor(&comments[0]).is_none());
    assert_eq!(
        comments::anchor(&comments[1]),
        Some(Anchor::Area {
            r: vec![[58.0, 52.0, 160.0, 76.0]]
        })
    );
    assert_eq!(comments[1].col, Some(0xFF3399FF_u32 as i32 as i64));
    // Highlight without a note and the free text box stay in the background.
    assert_eq!(remaining_annots(&taken.pdf), ["10 R", "11 R"]);
    // Nothing left to convert the second time.
    assert!(read(&taken.pdf).unwrap()[0].is_empty());
}

#[test]
fn a_pdf_without_notes_stays_unchanged() {
    let plain = crate::pdf_ink::sample_pdf_sized(300.0, 300.0);
    let without_note = take_over(crate::pdf_ink::take_over(plain).unwrap().pdf)
        .unwrap()
        .pdf;
    let again = take_over(without_note.clone()).unwrap();
    assert_eq!(again.pdf, without_note);
    assert!(again.pages[0].is_empty());
}

#[test]
fn importing_a_pdf_brings_its_notes_as_comments() {
    let file = crate::assets::pdf_notebook("n1".into(), "Skript".into(), 1, sample_pdf()).unwrap();
    let comments: Vec<&Comment> = file.pages["p0"]
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::Comment(c) => Some(c),
            _ => None,
        })
        .collect();
    assert_eq!(comments.len(), 2);
    assert!(comments[0].text.as_deref().unwrap().starts_with("Woher"));
}

#[test]
fn text_strings_in_all_three_encodings() {
    assert_eq!(text_string(&[0xFE, 0xFF, 0x00, 0xE4, 0x00, 0x21]), "ä!");
    assert_eq!(text_string(b"\xEF\xBB\xBF\xC3\xA4"), "ä");
    assert_eq!(text_string(b"Gr\xFCn\r\nzwei"), "Grün\nzwei");
}
