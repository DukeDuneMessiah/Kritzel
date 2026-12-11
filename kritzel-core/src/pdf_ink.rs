//! Handwriting from PDF ink annotations (user request, 2026-11-23: "import editable PDFs from a Goodnotes export").
//!
//! Note apps (Goodnotes "editierbar exportieren", Acrobat, Xodo, Samsung Notes, …) store handwriting in a PDF as
//! `/Ink` annotations: one polyline per stroke (`/InkList`, in PDF user space), a line width (`/BS /W` or `/Border`)
//! and a color (`/C`). [`take_over`] turns them into ordinary Kritzel strokes, so they are editable as if drawn in
//! Kritzel, and removes exactly the converted annotations from the background PDF. Otherwise the renderer would
//! draw every stroke twice (once from the PDF, once from the notebook).
//!
//! - The original bytes stay in front; the annotations are only dropped from the pages' `/Annots` in an appended
//!   incremental update ([`crate::pdf_overlay::without_annots`]). Other annotations (Goodnotes stamps for pictures
//!   and connector arrows, links) stay in the background as they are; notes and free text boxes are taken over by
//!   [`crate::pdf_notes`].
//! - Highlighters are recognized by transparency (`/CA` of the annotation or of its appearance, Goodnotes 0.5 with
//!   `/BM /Multiply`, Edge 0.8), by the intent `/IT /InkHighlight` or by multiply blending in the appearance (Firefox
//!   draws its highlighter opaque with `/BM /Multiply`), and become `HIGHLIGHTER` strokes, everything else `BALLPOINT`. The PDF stores no pressure,
//!   hence 0.5 (ballpoint width factor 1.0, so the Kritzel width equals the PDF line width).
//! - Annotations may be objects of their own (Goodnotes) or dictionaries written directly into `/Annots` (PDFium).
//!   Both are converted; hidden annotations and ink without points stay in the background unchanged.
//! - Encrypted PDFs cannot be rewritten: then nothing is converted and the handwriting stays visible as background.
//!
//! Speed: runs once on import (a Goodnotes export with 18,000 strokes takes well under a second, see the test
//! `real_exports`), never while drawing.
use crate::model::Stroke;
use crate::onenote::{stroke_element, InkStroke};
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, Stream};
use hayro::hayro_syntax::Pdf;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Below this opacity an ink annotation counts as a highlighter.
const HIGHLIGHTER_ALPHA: f64 = 0.9;
/// Annotation flags "Hidden" and "NoView": the annotation is not shown, so it is not taken over either.
const HIDDEN: u32 = 2 | 32;

/// Result of [`take_over`].
pub struct TakenOver {
    /// The PDF without the converted ink annotations (the input unchanged if none were converted).
    pub pdf: Vec<u8>,
    /// Strokes per PDF page (index as in the PDF), coordinates in page points with y downwards.
    pub pages: Vec<Vec<Stroke>>,
}

impl TakenOver {
    pub fn strokes(&self) -> usize {
        self.pages.iter().map(Vec::len).sum()
    }
}

/// An ink annotation read from the PDF, before it becomes a stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct InkAnnot {
    /// Position in the page's `/Annots` array.
    pub pos: usize,
    /// One polyline per stroke, in display coordinates (page points, y down).
    pub lines: Vec<Vec<(f64, f64)>>,
    pub width: f64,
    /// 0xRRGGBB.
    pub color: u32,
    pub highlighter: bool,
}

/// Reads the visible ink annotations of every page (index as in the PDF).
pub fn read(bytes: &[u8]) -> Result<Vec<Vec<InkAnnot>>, String> {
    let pdf = Pdf::new(Arc::new(bytes.to_vec()))
        .map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let xref = pdf.xref();
    let mut pages = Vec::new();
    for page in pdf.pages().iter() {
        let (to_user, _) = crate::pdf_overlay::page_frame(page);
        let to_display = invert(to_user);
        let mut inks = Vec::new();
        if let Some(list) = page.raw().get::<Array<'_>>(b"Annots") {
            for (pos, item) in list.raw_iter().enumerate() {
                let annot = match item {
                    MaybeRef::Ref(r) => xref.get::<Dict<'_>>(ObjectIdentifier::from(r)),
                    MaybeRef::NotRef(Object::Dict(d)) => Some(d),
                    MaybeRef::NotRef(_) => None,
                };
                if let Some(ink) = annot.and_then(|a| ink_annot(&a, to_display)) {
                    inks.push(InkAnnot { pos, ..ink });
                }
            }
        }
        pages.push(inks);
    }
    Ok(pages)
}

/// Converts the ink annotations of a PDF into strokes and removes them from the PDF (see the module comment).
pub fn take_over(bytes: Vec<u8>) -> Result<TakenOver, String> {
    let annots = read(&bytes)?;
    let page_count = annots.len();
    let mut drop = BTreeSet::new();
    let mut pages = Vec::with_capacity(page_count);
    for (index, inks) in annots.iter().enumerate() {
        let mut strokes = Vec::new();
        for ink in inks {
            let before = strokes.len();
            for line in &ink.lines {
                let id = format!("pi{index}-{}", strokes.len() + 1);
                let stroke = stroke_element(
                    id,
                    &InkStroke {
                        points: line.clone(),
                        width: ink.width,
                        color: ink.color,
                        highlighter: ink.highlighter,
                    },
                );
                strokes.extend(stroke);
            }
            if strokes.len() > before {
                drop.insert((index, ink.pos));
            }
        }
        pages.push(strokes);
    }
    if drop.is_empty() {
        return Ok(TakenOver { pdf: bytes, pages });
    }
    match crate::pdf_overlay::without_annots(&bytes, &drop) {
        Ok(pdf) => Ok(TakenOver { pdf, pages }),
        // Not writable (e.g. encrypted): keep the handwriting as background instead of showing it twice.
        Err(_) => Ok(TakenOver {
            pdf: bytes,
            pages: vec![Vec::new(); page_count],
        }),
    }
}

fn ink_annot(annot: &Dict<'_>, to_display: [f64; 6]) -> Option<InkAnnot> {
    if annot.get::<Name<'_>>(b"Subtype").as_deref() != Some(b"Ink") {
        return None;
    }
    if annot.get::<u32>(b"F").unwrap_or(0) & HIDDEN != 0 {
        return None;
    }
    let list = annot.get::<Array<'_>>(b"InkList")?;
    let mut lines = Vec::new();
    for line in list.iter::<Array<'_>>() {
        let numbers: Vec<f64> = line.iter::<f64>().collect();
        let points: Vec<(f64, f64)> = numbers
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| apply(to_display, x, y))
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        if !points.is_empty() {
            lines.push(points);
        }
    }
    if lines.is_empty() {
        return None;
    }
    // An empty `/C` means "no color": the annotation draws nothing.
    let color = match annot.get::<Array<'_>>(b"C") {
        Some(c) => color(&c.iter::<f64>().collect::<Vec<_>>())?,
        None => 0,
    };
    let width = annot
        .get::<Dict<'_>>(b"BS")
        .and_then(|bs| bs.get::<f64>(b"W"))
        .or_else(|| {
            annot
                .get::<Array<'_>>(b"Border")
                .and_then(|b| b.iter::<f64>().nth(2))
        })
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or(1.0);
    let (appearance_alpha, multiply) = appearance_blend(annot);
    let alpha = annot.get::<f64>(b"CA").unwrap_or(1.0).min(appearance_alpha);
    // Browsers name their highlighter (pdf.js and Edge: `/IT /InkHighlight`); Firefox draws it opaque, multiplied.
    let intent = annot
        .get::<Name<'_>>(b"IT")
        .is_some_and(|it| &*it == b"InkHighlight");
    Some(InkAnnot {
        pos: 0,
        lines,
        width,
        color,
        highlighter: alpha < HIGHLIGHTER_ALPHA || intent || multiply,
    })
}

/// Lowest stroke opacity (`/CA`) in the graphics states of the normal appearance (Goodnotes puts the highlighter's
/// transparency there, not on the annotation), and whether one of them multiplies (`/BM /Multiply`, a highlighter
/// that lets the text show through).
fn appearance_blend(annot: &Dict<'_>) -> (f64, bool) {
    let Some(normal) = annot
        .get::<Dict<'_>>(b"AP")
        .and_then(|ap| ap.get::<Stream<'_>>(b"N"))
    else {
        return (1.0, false);
    };
    let Some(states) = normal
        .dict()
        .get::<Dict<'_>>(b"Resources")
        .and_then(|r| r.get::<Dict<'_>>(b"ExtGState"))
    else {
        return (1.0, false);
    };
    let states: Vec<Dict<'_>> = states
        .keys()
        .filter_map(|key| states.get::<Dict<'_>>(&*key))
        .collect();
    let alpha = states
        .iter()
        .filter_map(|s| s.get::<f64>(b"CA"))
        .fold(1.0, f64::min);
    let multiply = states.iter().any(|s| {
        s.get::<Name<'_>>(b"BM")
            .is_some_and(|bm| &*bm == b"Multiply")
    });
    (alpha, multiply)
}

/// PDF color (gray, RGB or CMYK, components 0…1) as 0xRRGGBB. `None` for no color.
fn color(c: &[f64]) -> Option<u32> {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let (r, g, b) = match *c {
        [] => return None,
        [g] => (g, g, g),
        [r, g, b] => (r, g, b),
        [c, m, y, k] => (
            (1.0 - c) * (1.0 - k),
            (1.0 - m) * (1.0 - k),
            (1.0 - y) * (1.0 - k),
        ),
        _ => (0.0, 0.0, 0.0),
    };
    Some(byte(r) << 16 | byte(g) << 8 | byte(b))
}

fn apply(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// Inverse of an affine matrix `[a b c d e f]` (the page matrices here are always invertible).
fn invert(m: [f64; 6]) -> [f64; 6] {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if det.abs() < 1e-12 {
        return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    [ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)]
}

/// Synthetic export like Goodnotes writes it (no real notes): an A4 task sheet with printed text, handwriting as ink
/// annotations of their own with appearance (pen, red pen, highlighter with `/CA 0.5`), a PDFium-style ink
/// dictionary directly in `/Annots` with two strokes and a foreign note that stays. For tests and the example
/// notebook `claude/beispiele/pdf-handschrift/`.
#[cfg(any(test, feature = "test-data"))]
pub fn sample_pdf() -> Vec<u8> {
    sample_pdf_sized(595.0, 842.0)
}

/// [`sample_pdf`] on a page of `w` × `h` points; a large one stands for a Goodnotes "Infinite Space" export (one page
/// cropped to the written area), which the import turns into an endless notebook.
#[cfg(any(test, feature = "test-data"))]
pub fn sample_pdf_sized(w: f64, h: f64) -> Vec<u8> {
    use std::fmt::Write as _;
    let text = "BT /F1 20 Tf 60 770 Td (Aufgabe 1) Tj ET \
                BT /F1 12 Tf 60 740 Td (Skizziere das Signal x\\(t\\) = sin\\(t\\) und markiere die Nullstellen.) Tj ET \
                0.6 G 0.5 w 60 620 m 535 620 l S 60 520 m 60 720 l S";
    // Ink in PDF user space (y up), as Goodnotes stores it: one polyline per stroke.
    let wave: Vec<(f64, f64)> = (0..=120)
        .map(|i| {
            let t = i as f64 / 120.0 * std::f64::consts::TAU * 2.0;
            (
                60.0 + i as f64 * 3.9,
                620.0 + 60.0 * t.sin() + (i as f64 * 0.7).sin(),
            )
        })
        .collect();
    let underline: Vec<(f64, f64)> = (0..=20)
        .map(|i| (60.0 + i as f64 * 5.0, 764.0 - (i as f64 * 0.9).sin() * 0.8))
        .collect();
    let circle = |cx: f64, cy: f64| -> Vec<(f64, f64)> {
        (0..=36)
            .map(|i| {
                let a = i as f64 / 36.0 * std::f64::consts::TAU * 1.05;
                (cx + 9.0 * a.cos(), cy + 9.0 * a.sin())
            })
            .collect()
    };
    let zeros: Vec<Vec<(f64, f64)>> = [0.0, 0.5, 1.0, 1.5, 2.0]
        .iter()
        .map(|k| circle(60.0 + k * 234.0, 620.0))
        .collect();
    let marker = vec![(56.0, 744.0), (300.0, 744.0)];
    let list = |lines: &[Vec<(f64, f64)>]| {
        let mut s = String::from("[");
        for line in lines {
            s.push('[');
            for (x, y) in line {
                let _ = write!(s, "{x:.2} {y:.2} ");
            }
            s.push(']');
        }
        s.push(']');
        s
    };
    let path = |lines: &[Vec<(f64, f64)>]| {
        let mut s = String::new();
        for line in lines {
            for (i, (x, y)) in line.iter().enumerate() {
                let _ = write!(s, "{x:.2} {y:.2} {} ", if i == 0 { "m" } else { "l" });
            }
        }
        s + "S"
    };
    let stream = |dict: &str, data: &str| {
        format!(
            "<< {dict} /Length {} >>\nstream\n{data}\nendstream",
            data.len()
        )
    };
    let mut bodies: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        String::new(), // page, filled in below
        stream("", text),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        "<< /Type /ExtGState /CA 0.5 >>".into(),
    ];
    type Lines = Vec<Vec<(f64, f64)>>;
    // (lines, width, color, highlighter)
    let inks: [(Lines, f64, &str, bool); 4] = [
        (vec![wave], 1.2, "0.01 0.27 0.56", false),
        (vec![underline], 0.8, "0 0 0", false),
        (zeros, 1.0, "0.82 0 0", false),
        (vec![marker], 12.0, "1 0.9 0", true),
    ];
    let mut annots = Vec::new();
    for (lines, width, color, highlighter) in &inks {
        let form = bodies.len() + 2;
        let gs = if *highlighter {
            "/Resources << /ExtGState << /Gs1 6 0 R >> >>"
        } else {
            ""
        };
        bodies.push(format!(
            "<< /Type /Annot /Subtype /Ink /Rect [0 0 {w} {h}] /F 4 /T (Mobile User) /BS << /W {width} >> \
             /Border [0 0 {width}] /C [{color}] /InkList {} /AP << /N {form} 0 R >> >>",
            list(lines)
        ));
        annots.push(format!("{} 0 R", bodies.len()));
        bodies.push(stream(
            &format!("/Type /XObject /Subtype /Form /BBox [0 0 {w} {h}] {gs}"),
            &format!(
                "{} {width} w 1 J 1 j {color} RG {}",
                if *highlighter { "/Gs1 gs" } else { "" },
                path(lines)
            ),
        ));
    }
    // PDFium style: written directly into the page, two strokes in one annotation ("y" next to the axis).
    let y = vec![
        vec![(40.0, 705.0), (44.0, 698.0), (48.0, 705.0)],
        vec![(48.0, 705.0), (42.0, 690.0)],
    ];
    annots.push(format!(
        "<< /Type /Annot /Subtype /Ink /Rect [38 688 50 707] /F 4 /C [0 0 0] /CA 1 /BS << /W 0.9 >> /InkList {} >>",
        list(&y)
    ));
    bodies.push(
        "<< /Type /Annot /Subtype /Text /Rect [540 790 560 810] /Contents (Notiz eines anderen Programms) >>"
            .into(),
    );
    annots.push(format!("{} 0 R", bodies.len()));
    bodies[2] = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> /Annots [{}] >>",
        annots.join(" ")
    );
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let at = out.len();
    let size = bodies.len() + 1;
    let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for o in &offsets {
        let _ = writeln!(table, "{o:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n"
    );
    out.extend_from_slice(table.as_bytes());
    out
}

#[cfg(test)]
#[path = "pdf_ink_tests.rs"]
mod tests;
