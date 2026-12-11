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
    // The free text box became a text box at its place (y from the top), as wide as in the PDF.
    let [text] = &taken.texts[0][..] else {
        panic!("one text box expected: {:?}", taken.texts[0]);
    };
    assert_eq!(text.text, "Textfeld");
    assert_eq!((text.x, text.y, text.size), (60.0, 202.0, 12.0));
    assert_eq!(text.c, 0xFF00_0000_u32 as i32 as i64);
    assert_eq!(crate::text::TextFormat::read(text).width, Some(240.0));
    // Only the highlight without a note stays in the background.
    assert_eq!(remaining_annots(&taken.pdf), ["10 R"]);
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

/// Goodnotes writes its own units into `/DA` (13) and draws the text scaled by 6/11: the size is taken from the
/// appearance as drawn.
#[test]
fn text_box_size_comes_from_the_appearance_as_drawn() {
    let goodnotes = b"q Q q 0 0 237.8 45.3 re W n /Cs72 cs 0.1 0.1 0.1 sc q 0.5454546 0 0 0.5454546 5.45 33.07 cm \
                      BT 13 0 0 13 0 0 Tm /TT1 1 Tf [ (Der \\(override\\) Modi) 18 (fizierer) ] TJ ET Q";
    let size = appearance_font_size(goodnotes).unwrap();
    assert!((size - 13.0 * 6.0 / 11.0).abs() < 0.01, "{size}");
    assert_eq!(
        appearance_font_size(b"BT /Helv 12 Tf 10 10 Td (Hallo) Tj ET"),
        Some(12.0)
    );
    assert_eq!(
        appearance_font_size(b"0 0 10 10 re f"),
        None,
        "no text drawn"
    );
    // A larger bullet before the text does not set the size.
    let bullet = b"BT 17 0 0 17 0 0 Tm /TT1 1 Tf (\xa5) Tj ET BT 13 0 0 13 28 0 Tm /TT2 1 Tf (Slew Rate) Tj ET";
    assert_eq!(appearance_font_size(bullet), Some(13.0));
    assert_eq!(
        default_appearance("/HelveticaNeue 13 Tf 0.118 0.106 0.106 rg"),
        (Some(13.0), Some(0x1E1B1B))
    );
    assert_eq!(default_appearance("/Helv 9 Tf 0 g"), (Some(9.0), Some(0)));
}

/// Local check against real exports (never committed): `KRITZEL_PDF_INK_DIR=<folder> cargo test -p kritzel-core
/// --features pdf real_free_texts -- --nocapture` lists the text boxes every PDF gives.
#[test]
fn real_free_texts() {
    let Ok(dir) = std::env::var("KRITZEL_PDF_INK_DIR") else {
        return;
    };
    let mut files = vec![std::path::PathBuf::from(dir)];
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            continue;
        }
        let taken = take_over(std::fs::read(&path).unwrap()).unwrap();
        for (page, texts) in taken.texts.iter().enumerate() {
            for t in texts {
                let width = crate::text::TextFormat::read(t).width.unwrap_or(0.0);
                let first = t.text.lines().next().unwrap_or("");
                println!(
                    "page {page}: {:.1} pt at ({:.0}, {:.0}), width {width:.0}: {first:.30}",
                    t.size, t.x, t.y
                );
            }
        }
        assert!(read_texts(&taken.pdf).unwrap().iter().all(Vec::is_empty));
    }
}
