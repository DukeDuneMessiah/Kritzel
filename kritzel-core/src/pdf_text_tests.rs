use super::*;
use crate::archive::KritzelFile;
use crate::pdf::{page_sizes, page_text, render_page};
use crate::pdf_overlay::{export_vector, export_vector_with, open, save_with, VectorOptions};
use crate::text::{layout_text, TextFormat};
use serde_json::json;

const INTER: &[u8] = include_bytes!("../../kritzel-desktop/assets/inter-400.ttf");
const SERIF: &[u8] = include_bytes!("../../kritzel-desktop/assets/notoserif-latin-400.ttf");

/// The app's fonts in the order of its fallback: Inter, then egui's built-in ones (Greek, arrows, indices).
fn fonts() -> Arc<TextFonts> {
    let face = |name: &str, bytes: &'static [u8]| FontFace {
        name: name.into(),
        bytes: Arc::new(bytes),
        scale: 1.0,
    };
    let faces = [
        face("inter400", INTER),
        face("serif", SERIF),
        face("Ubuntu-Light", epaint_default_fonts::UBUNTU_LIGHT),
        face("Hack", epaint_default_fonts::HACK_REGULAR),
    ];
    let chain = |key, _| {
        let first = match key {
            FontKey::Serif => "serif",
            FontKey::Mono => "Hack",
            _ => "inter400",
        };
        [first, "Ubuntu-Light", "Hack"].map(String::from).to_vec()
    };
    Arc::new(TextFonts::new(faces, chain).unwrap())
}

fn with_fonts() -> VectorOptions {
    VectorOptions {
        comments: true,
        fonts: Some(fonts()),
        ..Default::default()
    }
}

fn notebook(pages: &[serde_json::Value]) -> KritzelFile {
    let meta: Vec<_> = (0..pages.len())
        .map(|i| json!({"id": format!("p{i}"), "w": 595, "h": 842, "tpl": "BLANK"}))
        .collect();
    let mut file = KritzelFile::new(
        serde_json::from_value(json!({"id": "n", "title": "Zeichen π", "pages": meta})).unwrap(),
    );
    for (i, elements) in pages.iter().enumerate() {
        file.pages.get_mut(&format!("p{i}")).unwrap().elements =
            serde_json::from_value(elements.clone()).unwrap();
    }
    file
}

fn text(s: &str, y: f64) -> serde_json::Value {
    json!({"t": "x", "id": format!("t{y}"), "text": s, "x": 40, "y": y, "size": 14, "c": -16777216})
}

fn count(pdf: &[u8], needle: &str) -> usize {
    pdf.windows(needle.len())
        .filter(|w| *w == needle.as_bytes())
        .count()
}

/// Dark pixels of a region of the first page in points, drawn at two pixels per point.
fn ink(pdf: &[u8], x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> usize {
    let pdf = Arc::new(pdf.to_vec());
    let (w, h) = page_sizes(pdf.clone()).unwrap()[0];
    let raster = render_page(pdf, 0, w.max(h) as u16 * 2).unwrap();
    let mut n = 0;
    for py in y.start * 2..y.end * 2 {
        for px in x.start * 2..x.end * 2 {
            n += usize::from(raster.rgba[(py * raster.width + px) * 4] < 128);
        }
    }
    n
}

#[test]
fn greek_arrows_math_and_indices_stay_readable_and_searchable() {
    let lines = [
        "Brüche von π (2/(nπ)), ωt und Δφ",
        "Umwandeln › Fourier-Reihe → S₁ ⇒ x⁴ ↔ y",
        "X₁₂ = X₁ − X₂ = √3·X₁·e^(j30°), ∞ ≠ ≤ ≥ ∫ ∑ ∂",
        "Łódź, Dvořák, Привет",
    ];
    let boxes: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| text(l, 40.0 + 30.0 * i as f64))
        .collect();
    let file = notebook(&[json!(boxes)]);
    let pdf = export_vector_with(&file, &with_fonts()).unwrap();
    let read = page_text(Arc::new(pdf.clone()), 0).unwrap();
    for line in lines {
        assert!(read.contains(line), "{line:?} missing in {read:?}");
    }
    assert!(!read.contains('?'));
    assert_eq!(count(&pdf, "/ToUnicode"), count(&pdf, "/FontFile2"));
}

#[test]
fn a_sign_is_drawn_and_not_replaced() {
    let draw = |s: &str| {
        let pdf = export_vector_with(&notebook(&[json!([text(s, 40.0)])]), &with_fonts()).unwrap();
        ink(&pdf, 40..60, 40..60)
    };
    let (pi, question, arrow) = (draw("π"), draw("?"), draw("→"));
    assert!(pi > 20 && arrow > 20, "drawn: {pi} {arrow}");
    assert!(pi != question && arrow != question, "not the question mark");
}

#[test]
fn every_font_is_embedded_once_with_the_used_letters_only() {
    let page = json!([text("Winkel π und ω", 40.0), text("Abschnitt → S₁", 80.0)]);
    let one = export_vector_with(&notebook(std::slice::from_ref(&page)), &with_fonts()).unwrap();
    let five = export_vector_with(&notebook(&vec![page; 5]), &with_fonts()).unwrap();
    // Inter for the letters, Ubuntu for Greek and indices, Hack for the arrow.
    assert_eq!(count(&one, "/FontFile2"), 3);
    assert_eq!(count(&five, "/FontFile2"), 3);
    assert!(one.len() < 12_000, "{} bytes", one.len());
    assert!(five.len() < one.len() + 6_000, "{} bytes", five.len());
    // A page without text needs no font.
    let empty = export_vector_with(&notebook(&[json!([])]), &with_fonts()).unwrap();
    assert_eq!(count(&empty, "/FontFile2"), 0);
}

#[test]
fn lines_break_where_the_fonts_break_them() {
    let words =
        "Die Teilsummen über dem Rechtecksignal nähern sich mit jeder Welle der Form ωt → 2π an";
    let mut element = text(words, 40.0);
    element["w"] = json!(150);
    let fonts = fonts();
    let t: crate::model::Text = serde_json::from_value(element.clone()).unwrap();
    let layout = layout_text(&t, &TextFormat::read(&t), &*fonts);
    let expected: Vec<String> = layout
        .lines
        .iter()
        .map(|l| l.frags.iter().map(|f| f.s.trim_end()).collect())
        .collect();
    assert!(expected.len() > 2);
    for line in &layout.lines {
        assert!(line.w <= 150.0, "{line:?}");
    }
    let pdf = export_vector_with(&notebook(&[json!([element])]), &with_fonts()).unwrap();
    let read = page_text(Arc::new(pdf), 0).unwrap();
    let lines: Vec<&str> = read
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(lines, expected);
}

#[test]
fn letters_the_font_joins_or_swaps_keep_their_text() {
    // Noto Serif joins "fi"; Inter draws the x between digits as a times sign, the same glyph as ×.
    let mut serif = text("Definition fließt", 40.0);
    serif["f"] = json!("serif");
    let file = notebook(&[json!([serif, text("Raster 3x4 und 3×4", 80.0)])]);
    let pdf = export_vector_with(&file, &with_fonts()).unwrap();
    let read = page_text(Arc::new(pdf), 0).unwrap();
    assert!(read.contains("Definition fließt"), "{read:?}");
    assert!(read.contains("Raster 3x4 und 3×4"), "{read:?}");
}

#[test]
fn comment_pages_show_the_signs_too() {
    let file = notebook(&[json!([
        {"t": "c", "id": "c1", "x": 50, "y": 60, "n": 1, "text": "Periode 2π → Δt prüfen"}
    ])]);
    let pdf = export_vector_with(&file, &with_fonts()).unwrap();
    let read = page_text(Arc::new(pdf), 1).unwrap();
    assert!(read.contains("Periode 2π → Δt prüfen"), "{read:?}");
    assert!(read.contains("Kommentare – Zeichen π"), "{read:?}");
}

#[test]
fn text_written_onto_a_pdf_keeps_its_signs_and_is_replaced_on_the_next_save() {
    let original = include_bytes!("../tests/fixtures/media.pdf");
    let mut file = open(original.to_vec(), "n".into(), "Serie".into(), 1).unwrap();
    let page = file.meta.pages[0].id.clone();
    let element = serde_json::from_value(text("Phase ωt → π", 200.0)).unwrap();
    file.pages.get_mut(&page).unwrap().elements.push(element);
    let saved = save_with(original, &file, Some(&fonts())).unwrap();
    assert!(saved.starts_with(original));
    assert_eq!(count(&saved, "/FontFile2"), 3);
    let blank = ink(original, 40..140, 200..220);
    assert!(ink(&saved, 40..140, 200..220) > blank + 100);
    let again = save_with(&saved, &file, Some(&fonts())).unwrap();
    assert_eq!(count(&again, "/FontFile2"), 3, "replaced, not appended");
}

#[test]
fn without_fonts_the_standard_font_covers_all_of_its_own_signs() {
    let file = notebook(&[json!([text("Datei › Export ‹1› Œuvre Šabac ‰", 40.0)])]);
    let read = page_text(Arc::new(export_vector(&file).unwrap()), 0).unwrap();
    assert!(
        read.contains("Datei › Export ‹1› Œuvre Šabac ‰"),
        "{read:?}"
    );
}

#[test]
fn a_letter_no_font_has_stays_searchable() {
    let file = notebook(&[json!([text("Zeichen \u{4E2D} hier", 40.0)])]);
    let pdf = export_vector_with(&file, &with_fonts()).unwrap();
    let read = page_text(Arc::new(pdf), 0).unwrap();
    assert!(read.contains("Zeichen \u{4E2D} hier"), "{read:?}");
}
