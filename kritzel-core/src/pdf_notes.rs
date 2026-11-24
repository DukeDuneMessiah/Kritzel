//! PDF notes <-> Kritzel comments (user request 2026-11-23).
//!
//! **Import** ([`take_over`]): sticky notes (`/Text`) and text markup with a note (`/Highlight`, `/Underline`,
//! `/StrikeOut`, `/Squiggly` with `/Contents`) from Acrobat, Xodo, Goodnotes, Preview … become Kritzel comments on
//! their page. A sticky note becomes a free comment at its icon, a markup note a comment anchored to the marked text
//! (its quads become the highlight). Replies (`/IRT`) are appended to the note they answer. The converted annotations
//! and their popups leave the background PDF like converted ink ([`crate::pdf_overlay::without_annots`]), so nothing
//! is shown twice. Markup without a note and free text boxes (`/FreeText`, visible page content) stay as they are.
//! Authors (`/T`) are not taken over.
//!
//! **Export** ([`note_dicts`]): every comment with content goes out as a real PDF note, so other PDF readers list it
//! in their comment panel: anchored comments as `/Highlight` over their text, free ones as a `/Text` note at the
//! marker. The text is the comment's text (handwriting only: "Kommentar n (handschriftlich)"). The notes carry
//! Kritzel's overlay key, so saving into the PDF again replaces them instead of adding copies.
//!
//! Speed: import runs once when a PDF is imported, export once per export; never while drawing.
use crate::comments::{self, Anchor};
use crate::model::{Comment, Element};
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, ObjRef, Object, ObjectIdentifier};
use hayro::hayro_syntax::Pdf;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

/// Annotation flags "Hidden" and "NoView".
const HIDDEN: u32 = 2 | 32;
/// Text markup that can carry a note.
const MARKUP: [&[u8]; 4] = [b"Highlight", b"Underline", b"StrikeOut", b"Squiggly"];

/// A note read from the PDF (display coordinates: page points, y down).
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Position in the page's `/Annots` array.
    pub pos: usize,
    /// Where the comment marker goes.
    pub at: [f64; 2],
    pub text: String,
    /// 0xRRGGBB, if the note has a color.
    pub color: Option<u32>,
    /// Marked text (`[l, t, r, b]` each); empty for a sticky note.
    pub rects: Vec<[f64; 4]>,
}

/// Result of [`take_over`].
pub struct TakenNotes {
    /// The PDF without the converted notes (unchanged if there were none).
    pub pdf: Vec<u8>,
    /// Comments per PDF page (index as in the PDF), numbered from 1 on each page.
    pub pages: Vec<Vec<Comment>>,
}

/// One annotation as read, before replies are merged.
struct Raw {
    note: Note,
    own: Option<ObjRef>,
    reply_to: Option<ObjRef>,
    popup: Option<ObjRef>,
}

/// Reads the notes of every page; replies are already merged into their note.
pub fn read(bytes: &[u8]) -> Result<Vec<Vec<Note>>, String> {
    Ok(read_with_drops(bytes)?.0)
}

/// Notes per page plus the `/Annots` positions to remove (notes, replies and their popups).
#[allow(clippy::type_complexity)]
fn read_with_drops(bytes: &[u8]) -> Result<(Vec<Vec<Note>>, BTreeSet<(usize, usize)>), String> {
    let pdf = Pdf::new(Arc::new(bytes.to_vec()))
        .map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let xref = pdf.xref();
    let mut pages = Vec::new();
    let mut drop = BTreeSet::new();
    for (index, page) in pdf.pages().iter().enumerate() {
        let (to_user, _) = crate::pdf_overlay::page_frame(page);
        let to_display = invert(to_user);
        let mut raws: Vec<Raw> = Vec::new();
        // Reference of every entry, to find the popups of converted notes.
        let mut refs: Vec<(usize, ObjRef)> = Vec::new();
        if let Some(list) = page.raw().get::<Array<'_>>(b"Annots") {
            for (pos, item) in list.raw_iter().enumerate() {
                let (annot, own) = match item {
                    MaybeRef::Ref(r) => {
                        refs.push((pos, r));
                        (xref.get::<Dict<'_>>(ObjectIdentifier::from(r)), Some(r))
                    }
                    MaybeRef::NotRef(Object::Dict(d)) => (Some(d), None),
                    MaybeRef::NotRef(_) => (None, None),
                };
                if let Some(note) = annot.as_ref().and_then(|a| note(a, to_display)) {
                    let annot = annot.as_ref().expect("checked above");
                    raws.push(Raw {
                        note: Note { pos, ..note },
                        own,
                        reply_to: annot.get_ref(b"IRT"),
                        popup: annot.get_ref(b"Popup"),
                    });
                }
            }
        }
        // Replies go into the note they answer (in order), the rest stay notes of their own.
        let mut notes: Vec<Note> = Vec::new();
        let mut by_ref: HashMap<ObjRef, usize> = HashMap::new();
        let mut popups: HashSet<ObjRef> = HashSet::new();
        for raw in raws {
            drop.insert((index, raw.note.pos));
            popups.extend(raw.popup);
            if let Some(parent) = raw.reply_to.and_then(|r| by_ref.get(&r).copied()) {
                let text = &mut notes[parent].text;
                text.push_str("\n\n");
                text.push_str(&raw.note.text);
                if let Some(own) = raw.own {
                    by_ref.insert(own, parent);
                }
                continue;
            }
            if let Some(own) = raw.own {
                by_ref.insert(own, notes.len());
            }
            notes.push(raw.note);
        }
        for (pos, r) in refs {
            if popups.contains(&r) {
                drop.insert((index, pos));
            }
        }
        pages.push(notes);
    }
    Ok((pages, drop))
}

/// Converts the notes of a PDF into comments and removes them from the PDF (see the module comment).
pub fn take_over(bytes: Vec<u8>) -> Result<TakenNotes, String> {
    let (notes, drop) = read_with_drops(&bytes)?;
    let page_count = notes.len();
    let pages: Vec<Vec<Comment>> = notes
        .iter()
        .enumerate()
        .map(|(index, list)| comments_of(index, list))
        .collect();
    if drop.is_empty() {
        return Ok(TakenNotes { pdf: bytes, pages });
    }
    match crate::pdf_overlay::without_annots(&bytes, &drop) {
        Ok(pdf) => Ok(TakenNotes { pdf, pages }),
        // Not writable (e.g. encrypted): the notes stay in the background instead of appearing twice.
        Err(_) => Ok(TakenNotes {
            pdf: bytes,
            pages: vec![Vec::new(); page_count],
        }),
    }
}

/// Kritzel comments for the notes of one page.
fn comments_of(index: usize, notes: &[Note]) -> Vec<Comment> {
    let mut out: Vec<Element> = Vec::new();
    for (k, note) in notes.iter().enumerate() {
        let color = note.color.map_or(comments::DEFAULT_COLOR, |rgb| {
            (0xFF00_0000 | rgb) as i32 as i64
        });
        let Ok(mut comment) =
            comments::new_comment(&out, format!("pn{index}-{}", k + 1), note.at, None, color)
        else {
            continue;
        };
        comment.text = Some(note.text.clone());
        if !note.rects.is_empty() {
            comments::set_anchor(
                &mut comment,
                Some(&Anchor::Area {
                    r: note.rects.clone(),
                }),
            );
        }
        out.push(Element::Comment(comment));
    }
    out.into_iter()
        .filter_map(|e| match e {
            Element::Comment(c) => Some(c),
            _ => None,
        })
        .collect()
}

fn note(annot: &Dict<'_>, to_display: [f64; 6]) -> Option<Note> {
    let subtype = annot.get::<Name<'_>>(b"Subtype")?;
    let markup = MARKUP.contains(&subtype.as_ref());
    if &*subtype != b"Text" && !markup {
        return None;
    }
    if annot.get::<u32>(b"F").unwrap_or(0) & HIDDEN != 0 {
        return None;
    }
    let text = annot
        .get::<hayro::hayro_syntax::object::String<'_>>(b"Contents")
        .map(|s| text_string(s.as_bytes()))?;
    let text = text.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    let color = annot
        .get::<Array<'_>>(b"C")
        .and_then(|c| color(&c.iter::<f64>().collect::<Vec<_>>()));
    let corners = |numbers: &[f64]| -> Option<[f64; 4]> {
        let points: Vec<(f64, f64)> = numbers
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| apply(to_display, x, y))
            .collect();
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in points {
            l = l.min(x);
            t = t.min(y);
            r = r.max(x);
            b = b.max(y);
        }
        (l.is_finite() && t.is_finite() && r > l && b > t).then_some([l, t, r, b])
    };
    let rect: Vec<f64> = annot
        .get::<Array<'_>>(b"Rect")
        .map(|r| r.iter::<f64>().collect())
        .unwrap_or_default();
    if markup {
        let quads: Vec<f64> = annot
            .get::<Array<'_>>(b"QuadPoints")
            .map(|q| q.iter::<f64>().collect())
            .unwrap_or_default();
        let mut rects: Vec<[f64; 4]> = quads
            .as_chunks::<8>()
            .0
            .iter()
            .filter_map(|q| corners(q))
            .collect();
        if rects.is_empty() {
            let [x0, y0, x1, y1] = rect[..] else {
                return None;
            };
            rects.extend(corners(&[x0, y0, x1, y0, x0, y1, x1, y1]));
        }
        // The marker at the end of the marked text, like a comment made in Kritzel.
        let last = *rects.last()?;
        return Some(Note {
            pos: 0,
            at: [last[2], (last[1] + last[3]) / 2.0],
            text,
            color,
            rects,
        });
    }
    let [x0, y0, x1, y1] = rect[..] else {
        return None;
    };
    let [l, t, r, b] = corners(&[x0, y0, x1, y0, x0, y1, x1, y1]).unwrap_or({
        let (x, y) = apply(to_display, x0, y0);
        [x, y, x, y]
    });
    Some(Note {
        pos: 0,
        at: [(l + r) / 2.0, (t + b) / 2.0],
        text,
        color,
        rects: Vec::new(),
    })
}

/// PDF text string: UTF-16BE with BOM, UTF-8 with BOM, otherwise PDFDocEncoding (Latin-1 is close enough here).
fn text_string(bytes: &[u8]) -> String {
    let text = if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_be_bytes(c))
            .collect();
        String::from_utf16_lossy(&units)
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else {
        bytes.iter().map(|&b| b as char).collect()
    };
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// PDF color (gray, RGB or CMYK) as 0xRRGGBB; `None` for no color.
fn color(c: &[f64]) -> Option<u32> {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let (r, g, b) = match *c {
        [g] => (g, g, g),
        [r, g, b] => (r, g, b),
        [c, m, y, k] => (
            (1.0 - c) * (1.0 - k),
            (1.0 - m) * (1.0 - k),
            (1.0 - y) * (1.0 - k),
        ),
        _ => return None,
    };
    Some(byte(r) << 16 | byte(g) << 8 | byte(b))
}

fn apply(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn invert(m: [f64; 6]) -> [f64; 6] {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if det.abs() < 1e-12 {
        return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    [ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)]
}

fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

/// PDF note dictionaries for the comments of a page (see the module comment). `to_user` maps page points (y down)
/// to the PDF page's user space. Comments without text or handwriting are left out.
pub fn note_dicts(
    elements: &[Element],
    to_user: impl Fn(f64, f64) -> (f64, f64),
    page_ref: Option<(u32, u16)>,
) -> Vec<String> {
    let mut list: Vec<&Comment> = elements
        .iter()
        .filter_map(|e| match e {
            Element::Comment(c) => Some(c),
            _ => None,
        })
        .filter(|c| {
            c.text.as_deref().is_some_and(|t| !t.trim().is_empty())
                || c.ink.as_ref().is_some_and(|i| !i.is_empty())
        })
        .collect();
    list.sort_by(|a, b| a.n.total_cmp(&b.n));
    let mut out = Vec::new();
    for c in list {
        let text = match c.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => t.to_owned(),
            None => format!("Kommentar {} (handschriftlich)", c.n as i64),
        };
        let rgb = (c.col.unwrap_or(comments::DEFAULT_COLOR) as u32) & 0xFF_FFFF;
        let channel = |shift: u32| format!("{:.4}", ((rgb >> shift) & 0xFF) as f64 / 255.0);
        let mut dict = format!(
            "<< /Type /Annot /F 4 /NM {} /T (Kritzel) /Contents {} /C [{} {} {}] /{} true",
            crate::pdf_export::pdf_text_string(&format!("kritzel-note-{}", c.id)),
            crate::pdf_export::pdf_text_string(&text),
            channel(16),
            channel(8),
            channel(0),
            String::from_utf8_lossy(crate::pdf_overlay::OVERLAY_KEY),
        );
        if let Some((id, generation)) = page_ref {
            let _ = write!(dict, " /P {id} {generation} R");
        }
        let rects = comments::anchor_rects(c, elements);
        let bbox = |points: &[(f64, f64)]| {
            let (mut l, mut b, mut r, mut t) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for &(x, y) in points {
                l = l.min(x);
                b = b.min(y);
                r = r.max(x);
                t = t.max(y);
            }
            format!("[{} {} {} {}]", num(l), num(b), num(r), num(t))
        };
        if rects.is_empty() {
            let (x, y) = to_user(c.x, c.y);
            let _ = write!(
                dict,
                " /Subtype /Text /Name /Comment /Open false /Rect {}",
                bbox(&[(x - 10.0, y - 10.0), (x + 10.0, y + 10.0)])
            );
        } else {
            // Quads in the order upper left, upper right, lower left, lower right (as Acrobat writes them).
            let mut quads = String::new();
            let mut all = Vec::new();
            for r in &rects {
                let corners = [
                    to_user(r.l, r.t),
                    to_user(r.r, r.t),
                    to_user(r.l, r.b),
                    to_user(r.r, r.b),
                ];
                for (x, y) in corners {
                    let _ = write!(quads, "{} {} ", num(x), num(y));
                }
                all.extend(corners);
            }
            let _ = write!(
                dict,
                " /Subtype /Highlight /CA 0.35 /QuadPoints [{}] /Rect {}",
                quads.trim_end(),
                bbox(&all)
            );
        }
        dict.push_str(" >>");
        out.push(dict);
    }
    out
}

/// Synthetic PDF with notes as Acrobat writes them: a sticky note with a popup and a reply, a highlight with a note
/// over the heading, a highlight without a note (stays) and a free text box (stays). For tests and the example.
#[cfg(any(test, feature = "test-data"))]
pub fn sample_pdf() -> Vec<u8> {
    let text = "BT /F1 20 Tf 60 770 Td (Kapitel 2: Fourier-Reihen) Tj ET \
                BT /F1 12 Tf 60 740 Td (Jede periodische Funktion laesst sich als Summe schreiben.) Tj ET";
    let stream = |data: &str| format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len());
    let bodies: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> /Annots [6 0 R 7 0 R 8 0 R 9 0 R 10 0 R 11 0 R] >>"
            .into(),
        stream(text),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        // 6: sticky note (UTF-16 with umlauts), its popup 7, a reply 8.
        "<< /Type /Annot /Subtype /Text /Rect [500 700 520 720] /F 4 /T (Jemand) /C [1 0.8 0] \
         /Contents "
            .to_string()
            + &crate::pdf_export::pdf_text_string("Woher kommt die Konstante a? Fläche!")
            + " /Popup 7 0 R >>",
        "<< /Type /Annot /Subtype /Popup /Rect [520 600 700 720] /Parent 6 0 R >>".into(),
        "<< /Type /Annot /Subtype /Text /Rect [500 700 520 720] /F 4 /IRT 6 0 R /Contents (Siehe Satz 2.3) >>"
            .into(),
        // 9: highlight with a note over "Kapitel 2", 10: highlight without a note.
        "<< /Type /Annot /Subtype /Highlight /Rect [58 766 160 790] /F 4 /C [0.2 0.6 1] \
         /QuadPoints [58 790 160 790 58 766 160 766] /Contents (Wichtig fuer die Pruefung) >>"
            .into(),
        "<< /Type /Annot /Subtype /Highlight /Rect [58 736 200 752] /F 4 /C [1 1 0] \
         /QuadPoints [58 752 200 752 58 736 200 736] >>"
            .into(),
        // 11: free text box (visible page content).
        "<< /Type /Annot /Subtype /FreeText /Rect [60 600 300 640] /F 4 /Contents (Textfeld) /DA (/Helv 12 Tf 0 g) >>"
            .into(),
    ];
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
#[path = "pdf_notes_tests.rs"]
mod tests;
