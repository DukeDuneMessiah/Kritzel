//! Annotates a PDF directly, without copying it into a notebook.
//!
//! Kritzel appends its layer to the file as an incremental update. The original bytes stay unchanged
//! in front of it. Every annotated page gets an annotation with a vector appearance (strokes, markers, shapes,
//! text, JPEG/PNG images) that every PDF viewer shows. The complete notebook is additionally stored as an archive in
//! the catalog (`/KritzelDoc`) so Kritzel restores everything editably on the next open.
//!
//! If Kritzel's update is the last one in the file, saving again replaces it instead of appending another one.
//! An empty notebook thus restores the original file byte for byte. If another program appended something afterwards,
//! its part is kept and Kritzel only replaces its own annotations.
use crate::archive::KritzelFile;
use crate::ink_geometry::{centerline, width_factor, Point};
use crate::model::{Element, Image, PageRef, Shape, Stroke, Text};
use crate::pdf_text::{Embedded, TextFonts, FONT_OBJECTS};
use crate::text::{layout_text, EstimateMeasure, FontKey, Measure, RunFont, TextFormat};
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Object, ObjectIdentifier, Stream};
use hayro::hayro_syntax::page::Rotation;
use hayro::hayro_syntax::Pdf;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// Source of the PDF in the notebook (as in `assets::pdf_notebook`).
pub const SOURCE: &str = "pdf";
/// Start of Kritzel's update; before it is the file without the Kritzel layer.
const MARKER: &[u8] = b"\n%KritzelOverlay 1\n";
pub(crate) const OVERLAY_KEY: &[u8] = b"KritzelOverlay";
const DOC_KEY: &[u8] = b"KritzelDoc";

/// Opens a PDF for annotating. Returns a notebook with all PDF pages. If Kritzel has already annotated the file,
/// the stored notebook comes back with all elements; the PDF without Kritzel's layer serves as background.
pub fn open(bytes: Vec<u8>, id: String, title: String, now: i64) -> Result<KritzelFile, String> {
    let (display, payload) = split(bytes)?;
    if let Some(mut file) = payload.and_then(|p| KritzelFile::read(&p).ok()) {
        if file.meta.sources.iter().any(|s| s == SOURCE) && !file.meta.pages.is_empty() {
            let sizes = crate::pdf::page_sizes(Arc::new(display.clone()))?;
            add_missing_pages(&mut file, &sizes);
            file.set_entry(&format!("sources/{SOURCE}.pdf"), display);
            file.meta.title = title;
            return Ok(file);
        }
    }
    crate::assets::pdf_background_notebook(id, title, now, display)
}

/// Splits a PDF into the display without the Kritzel layer and the embedded notebook archive (if present).
pub fn split(bytes: Vec<u8>) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let parsed = parse(&bytes)?;
    let payload = parsed.payload.clone();
    if let Some(base) = own_base(&bytes) {
        let mut display = bytes;
        display.truncate(base);
        return Ok((display, payload));
    }
    if parsed.pages.iter().any(|p| p.annots.iter().any(|a| a.ours)) {
        // Foreign changes after Kritzel's layer: only hide its own annotations.
        let display = update(&bytes, &parsed, &BTreeMap::new(), None, true)?;
        return Ok((display, payload));
    }
    Ok((bytes, payload))
}

/// Whether Kritzel can write into this PDF (readable cross-reference, not encrypted).
pub fn writable(bytes: &[u8]) -> Result<(), String> {
    let trailer = trailer(bytes)?;
    if trailer.encrypted {
        return Err("Die PDF ist verschlüsselt; Kritzel kann nicht in sie schreiben.".into());
    }
    Ok(())
}

/// Writes the notebook into the PDF `current` (current file content) and returns the new bytes.
pub fn save(current: &[u8], file: &KritzelFile) -> Result<Vec<u8>, String> {
    save_with(current, file, None)
}

/// Like [`save`], with typed text in the app's fonts (`None`: Helvetica, which lacks Greek letters, arrows and more).
pub fn save_with(
    current: &[u8],
    file: &KritzelFile,
    fonts: Option<&Arc<TextFonts>>,
) -> Result<Vec<u8>, String> {
    let fonts = shared_fonts(fonts);
    let start = match own_base(current) {
        Some(base) => &current[..base],
        None => current,
    };
    let parsed = parse(start)?;
    let mut overlays: BTreeMap<usize, Overlay> = BTreeMap::new();
    for page in &file.meta.pages {
        let Some(index) = pdf_index(page) else {
            continue;
        };
        let Some(info) = parsed.pages.get(index) else {
            continue;
        };
        let elements = file
            .pages
            .get(&page.id)
            .map_or(&[][..], |p| &p.elements[..]);
        if elements.is_empty() {
            continue;
        }
        let overlay = overlays
            .entry(index)
            .or_insert_with(|| Overlay::new(&fonts));
        // Comments as real PDF notes, so other readers show them too.
        let to_user = info.to_user;
        overlay.notes = crate::pdf_notes::note_dicts(
            elements,
            |x, y| {
                (
                    to_user[0] * x + to_user[2] * y + to_user[4],
                    to_user[1] * x + to_user[3] * y + to_user[5],
                )
            },
            Some((info.id.0 as u32, info.id.1 as u16)),
        );
        let before = overlay.content.len();
        overlay.content.push_str("q ");
        matrix(&mut overlay.content, info.to_user);
        overlay.content.push_str(" cm\n");
        let body = overlay.content.len();
        for element in elements {
            draw(overlay, element, file);
        }
        if overlay.content.len() == body {
            overlay.content.truncate(before);
        } else {
            overlay.content.push_str("Q\n");
        }
    }
    overlays.retain(|_, o| !o.content.is_empty() || !o.notes.is_empty());
    let payload = if has_content(file) {
        Some(file.write_without(&format!("sources/{SOURCE}.pdf"))?)
    } else {
        None
    };
    let touches_pages =
        !overlays.is_empty() || parsed.pages.iter().any(|p| p.annots.iter().any(|a| a.ours));
    if !touches_pages && payload.is_none() && !parsed.root_has_doc {
        return Ok(start.to_vec());
    }
    update(start, &parsed, &overlays, payload, true)
}

/// Line spacing of the templates as in the Rust UI.
fn template_step(tpl: &str) -> f64 {
    if tpl == "LINED" {
        28.0
    } else {
        20.0
    }
}

fn template_content(o: &mut Overlay, page: &PageRef) {
    let (w, h) = (page.w, page.h);
    let paper = crate::page_template::paper(page);
    if let Some(paper) = paper {
        color_op(o, rgb(paper), "rg");
        let _ = writeln!(o.content, "0 0 {} {} re f", fmt(w), fmt(h));
    }
    // Pattern in page coordinates (y down) as on screen. Until 2026-11-12 it was not mirrored, so lines started
    // at the bottom of the PDF instead of the top.
    let _ = writeln!(o.content, "q 1 0 0 -1 0 {} cm", fmt(h));
    let sp = crate::page_template::spacing(page);
    let step = if sp > 0.0 {
        sp.max(2.0)
    } else {
        template_step(&page.tpl)
    };
    let colors = crate::paper::colors_for(&page.tpl, paper.unwrap_or(0xFF_FFFF));
    let line = [196.0 / 255.0, 208.0 / 255.0, 222.0 / 255.0];
    match page.tpl.as_str() {
        "LINED" => {
            color_op(o, line, "RG");
            let _ = writeln!(o.content, "0.6 w");
            let mut y = 2.0 * step + 8.0;
            while y < h - 20.0 {
                let _ = writeln!(o.content, "0 {0} m {1} {0} l S", fmt(y), fmt(w));
                y += step;
            }
            color_op(o, [230.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0], "RG");
            let _ = writeln!(o.content, "64 0 m 64 {} l S", fmt(h));
        }
        "GRID" => {
            color_op(o, line, "RG");
            let _ = writeln!(o.content, "0.6 w");
            let mut x = step;
            while x < w {
                let _ = writeln!(o.content, "{0} 0 m {0} {1} l S", fmt(x), fmt(h));
                x += step;
            }
            let mut y = step;
            while y < h {
                let _ = writeln!(o.content, "0 {0} m {1} {0} l S", fmt(y), fmt(w));
                y += step;
            }
        }
        "DOTS" => {
            // Small light dots like in GoodNotes (`paper::dot_radius`), all in one path.
            color_op(o, rgb(colors.line), "rg");
            let r = crate::paper::dot_radius(step);
            let mut y = step;
            while y < h - 10.0 {
                let mut x = step;
                while x < w - 10.0 {
                    circle_path(o, x, y, r);
                    x += step;
                }
                y += step;
            }
            let _ = writeln!(o.content, "f");
        }
        tpl => {
            if let Some(marks) = crate::paper::marks(tpl, w, h, sp) {
                paper_marks(o, &marks, colors);
            }
        }
    }
    let _ = writeln!(o.content, "Q");
}

fn rgb(c: u32) -> [f64; 3] {
    [
        ((c >> 16) & 255) as f64 / 255.0,
        ((c >> 8) & 255) as f64 / 255.0,
        (c & 255) as f64 / 255.0,
    ]
}

/// Circle as four Bézier arcs (without fill operator) so many dots stay one path.
fn circle_path(o: &mut Overlay, x: f64, y: f64, r: f64) {
    let k = r * 0.552_284_75;
    let _ = writeln!(
        o.content,
        "{} {} m {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c",
        fmt(x + r),
        fmt(y),
        fmt(x + r),
        fmt(y + k),
        fmt(x + k),
        fmt(y + r),
        fmt(x),
        fmt(y + r),
        fmt(x - k),
        fmt(y + r),
        fmt(x - r),
        fmt(y + k),
        fmt(x - r),
        fmt(y),
        fmt(x - r),
        fmt(y - k),
        fmt(x - k),
        fmt(y - r),
        fmt(x),
        fmt(y - r),
        fmt(x + k),
        fmt(y - r),
        fmt(x + r),
        fmt(y - k),
        fmt(x + r),
        fmt(y),
    );
}

/// Pattern from [`crate::paper::marks`] as vectors: lines and boxes stroked, dots filled per color in one path.
fn paper_marks(o: &mut Overlay, marks: &[crate::paper::Mark], colors: crate::paper::Colors) {
    use crate::paper::Mark;
    let mut state: Option<(u32, String, Option<[f64; 2]>)> = None;
    for mark in marks {
        let (role, width, dash) = match *mark {
            Mark::Line {
                role, width, dash, ..
            } => (role, width, dash),
            Mark::Rect { role, width, .. } => (role, width, None),
            Mark::Dot { .. } => continue,
        };
        let key = (colors.of(role), fmt(width), dash);
        if state.as_ref() != Some(&key) {
            color_op(o, rgb(key.0), "RG");
            let _ = writeln!(o.content, "{} w 0 J", key.1);
            match dash {
                Some(d) => {
                    let _ = writeln!(o.content, "[{} {}] 0 d", fmt(d[0]), fmt(d[1]));
                }
                None => {
                    let _ = writeln!(o.content, "[] 0 d");
                }
            }
            state = Some(key);
        }
        match *mark {
            Mark::Line { a, b, .. } => {
                let _ = writeln!(
                    o.content,
                    "{} {} m {} {} l S",
                    fmt(a[0]),
                    fmt(a[1]),
                    fmt(b[0]),
                    fmt(b[1])
                );
            }
            Mark::Rect { min, size, .. } => {
                let _ = writeln!(
                    o.content,
                    "{} {} {} {} re S",
                    fmt(min[0]),
                    fmt(min[1]),
                    fmt(size[0]),
                    fmt(size[1])
                );
            }
            Mark::Dot { .. } => {}
        }
    }
    let _ = writeln!(o.content, "[] 0 d");
    for role in [
        crate::paper::Role::Line,
        crate::paper::Role::Major,
        crate::paper::Role::Accent,
    ] {
        let mut any = false;
        for mark in marks {
            let Mark::Dot { at, r, role: rr } = *mark else {
                continue;
            };
            if rr == role {
                if !any {
                    color_op(o, rgb(colors.of(role)), "rg");
                    any = true;
                }
                circle_path(o, at[0], at[1], r);
            }
        }
        if any {
            let _ = writeln!(o.content, "f");
        }
    }
}

/// What the vector export draws additionally.
#[derive(Clone, Debug, Default)]
pub struct VectorOptions {
    /// Print study covers too (legacy Android: default no, the PDF shows everything).
    pub covers: bool,
    /// Draw comment markers with a number.
    pub comments: bool,
    /// Own handwritten digits for charts; without them charts stay without numbers.
    pub glyphs: Option<crate::diagram::Glyphs>,
    /// The app's fonts for typed text; without them it is set in Helvetica, which lacks Greek letters, arrows and more.
    pub fonts: Option<Arc<TextFonts>>,
}

/// Tape as a filled polygon with a light gloss stripe, opaque (legacy Android `drawCover`).
fn cover(o: &mut Overlay, c: &crate::study::Cover) {
    let outline = c.outline();
    if outline.len() < 6 {
        return;
    }
    let (rgb, _) = argb(c.c);
    o.content.push_str("q\n");
    color_op(o, rgb, "rg");
    let mut pts = outline.as_chunks::<2>().0.iter();
    if let Some(p) = pts.next() {
        let _ = writeln!(o.content, "{} {} m", fmt(p[0]), fmt(p[1]));
    }
    for p in pts {
        let _ = writeln!(o.content, "{} {} l", fmt(p[0]), fmt(p[1]));
    }
    o.content.push_str("h f\n");
    let inset = 3.5f64.min(c.w.min(c.h) / 6.0).max(0.8) + 1.0;
    if c.w > inset * 2.0 && c.h >= 6.0 {
        set_alpha(o, 0.27);
        color_op(o, [1.0, 1.0, 1.0], "rg");
        let _ = writeln!(
            o.content,
            "{} {} {} {} re f",
            fmt(c.x + inset),
            fmt(c.y + c.h * 0.16),
            fmt(c.w - 2.0 * inset),
            fmt(c.h * 0.24)
        );
    }
    o.content.push_str("Q\n");
}

/// Circle as four Bézier curves.
fn circle(content: &mut String, cx: f64, cy: f64, r: f64) {
    let k = 0.5523 * r;
    let _ = writeln!(
        content,
        "{} {} m {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c h",
        fmt(cx + r),
        fmt(cy),
        fmt(cx + r),
        fmt(cy + k),
        fmt(cx + k),
        fmt(cy + r),
        fmt(cx),
        fmt(cy + r),
        fmt(cx - k),
        fmt(cy + r),
        fmt(cx - r),
        fmt(cy + k),
        fmt(cx - r),
        fmt(cy),
        fmt(cx - r),
        fmt(cy - k),
        fmt(cx - k),
        fmt(cy - r),
        fmt(cx),
        fmt(cy - r),
        fmt(cx + k),
        fmt(cy - r),
        fmt(cx + r),
        fmt(cy - k),
        fmt(cx + r),
        fmt(cy)
    );
}

/// Comment marker on the page (opacity 0.65).
fn comment_badge(o: &mut Overlay, c: &crate::model::Comment) {
    let color = c.col.unwrap_or(crate::comments::DEFAULT_COLOR);
    badge(
        o,
        c.x,
        c.y,
        crate::comments::MARKER_RADIUS,
        c.n.round() as i64,
        0.65,
        color,
        true,
    );
}

/// Colored circle with a darker border and the number (legacy Android `drawBadge`). `flipped`: drawing surface with
/// y down (page content) instead of the PDF's default orientation (comment pages).
#[allow(clippy::too_many_arguments)]
fn badge(o: &mut Overlay, cx: f64, cy: f64, r: f64, n: i64, alpha: f64, color: i64, flipped: bool) {
    let (rgb, _) = argb(color);
    let dark = [rgb[0] * 0.6, rgb[1] * 0.6, rgb[2] * 0.6];
    o.content.push_str("q\n");
    if alpha < 1.0 {
        set_alpha(o, alpha);
    }
    color_op(o, rgb, "rg");
    circle(&mut o.content, cx, cy, r);
    o.content.push_str("f\n");
    color_op(o, dark, "RG");
    let _ = writeln!(o.content, "{} w", fmt(r * 0.12));
    circle(&mut o.content, cx, cy, r);
    o.content.push_str("S\n");
    // Number in Helvetica-Bold (digits 0.556 em wide), color by the brightness of the circle.
    let text = n.to_string();
    let size = r * 1.1;
    let width = text.len() as f64 * 0.556 * size;
    let light = 0.299 * rgb[0] * 255.0 + 0.587 * rgb[1] * 255.0 + 0.114 * rgb[2] * 255.0 > 150.0;
    color_op(
        o,
        if light {
            [0.102, 0.102, 0.102]
        } else {
            [1.0, 1.0, 1.0]
        },
        "rg",
    );
    o.fonts[1] = true;
    let (d, base) = if flipped {
        (-1, cy + size * 0.35)
    } else {
        (1, cy - size * 0.35)
    };
    let _ = writeln!(
        o.content,
        "BT /F1 {} Tf 1 0 0 {d} {} {} Tm ({text}) Tj ET",
        fmt(size),
        fmt(cx - width / 2.0),
        fmt(base)
    );
    o.content.push_str("Q\n");
}

/// Widths of the standard font Helvetica in thousandths for the characters 32 to 126.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Width of a character in Helvetica (umlauts like their base letter, the rest 556).
fn helvetica_width(c: char) -> f64 {
    let w = match c {
        ' '..='~' => HELVETICA[c as usize - 32],
        'Ä' => 667,
        'Ö' => 778,
        'Ü' => 722,
        'ß' => 611,
        _ => 556,
    };
    w as f64 / 1000.0
}

fn text_width(s: &str, size: f64) -> f64 {
    s.chars().map(helvetica_width).sum::<f64>() * size
}

/// Wraps text to the width (paragraphs stay, words move; a word that is too long stands alone).
fn wrap(text: &str, max_w: f64, width: impl Fn(&str) -> f64) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let cand = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width(&cand) <= max_w || line.is_empty() {
                line = cand;
            } else {
                out.push(std::mem::take(&mut line));
                line = word.to_string();
            }
        }
        out.push(line);
    }
    out
}

/// Comments of a page with content (text or handwriting), by number.
fn comments_of<'a>(file: &'a KritzelFile, page_id: &str) -> Vec<&'a crate::model::Comment> {
    let mut list: Vec<&crate::model::Comment> = file
        .pages
        .get(page_id)
        .into_iter()
        .flat_map(|p| &p.elements)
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
    list
}

/// A4 pages for the comments of a slide (legacy Android `addCommentPages`): the slide small at the top (form `/Fm0`),
/// below it every comment with its number, two columns, with its handwriting. The first page contains the slide.
fn comment_pages(
    markers: &[&crate::model::Comment],
    title: &str,
    slide: (f64, f64),
    file: &KritzelFile,
    fonts: &SharedFonts,
) -> Vec<Overlay> {
    const PW: f64 = 595.0;
    const PH: f64 = 842.0;
    const MARGIN: f64 = 40.0;
    const FS: f64 = 11.0;
    let lead = FS * 1.3;
    let col_w = (PW - 2.0 * MARGIN) / 2.0;
    let text_w = col_w - 40.0;
    let ink_w = col_w - 36.0;
    // Each comment's sheet in the column width, at its own aspect ratio (sheets can be dragged larger).
    let ink_scale = |m: &crate::model::Comment| {
        let [w, h] = crate::comments::sheet_size(m);
        let s = ink_w / w;
        (s, h * s)
    };
    let thumb_w = PW - 2.0 * MARGIN;
    let ts = (thumb_w / slide.0).min(300.0 / slide.1);

    let mut pages: Vec<Overlay> = Vec::new();
    let mut y = 0.0;
    let new_page = |pages: &mut Vec<Overlay>, first: bool, y: &mut f64| {
        let mut o = Overlay::new(fonts);
        *y = PH - MARGIN;
        if first {
            let (tw, th) = (slide.0 * ts, slide.1 * ts);
            let (x0, y0) = (MARGIN + (thumb_w - tw) / 2.0, *y - th);
            let _ = writeln!(
                o.content,
                "q {0} 0 0 {0} {1} {2} cm /Fm0 Do Q",
                fmt(ts),
                fmt(x0),
                fmt(y0)
            );
            let _ = writeln!(
                o.content,
                "q 0.588 0.588 0.588 RG 0.6 w {} {} {} {} re S Q",
                fmt(x0),
                fmt(y0),
                fmt(tw),
                fmt(th)
            );
            *y = y0 - 26.0;
        }
        o.content.push_str("q 0.51 0.51 0.51 rg\n");
        let heading = RunFont {
            italic: true,
            ..sans(8.0)
        };
        let title = format!("Kommentare – {title}");
        text_line(&mut o, &heading, (MARGIN, 22.0), false, &title);
        o.content.push_str("Q\n");
        pages.push(o);
    };
    new_page(&mut pages, true, &mut y);
    for row in markers.chunks(2) {
        let layouts: Vec<Vec<String>> = row
            .iter()
            .map(|m| match m.text.as_deref() {
                Some(t) if !t.trim().is_empty() => match fonts {
                    Some(f) => wrap(t, text_w, |s| f.borrow().fonts().width(&sans(FS), s)),
                    None => wrap(t, text_w, |s| text_width(s, FS)),
                },
                _ => vec![],
            })
            .collect();
        let has_ink = |m: &crate::model::Comment| m.ink.as_ref().is_some_and(|i| !i.is_empty());
        let need = row
            .iter()
            .zip(&layouts)
            .map(|(m, l)| {
                24f64.max(l.len() as f64 * lead)
                    + if has_ink(m) {
                        ink_scale(m).1 + 8.0
                    } else {
                        0.0
                    }
                    + 16.0
            })
            .fold(0.0, f64::max);
        if y - need < MARGIN {
            new_page(&mut pages, false, &mut y);
        }
        let top = y;
        let o = pages.last_mut().expect("mindestens eine Seite");
        for (k, (m, lines)) in row.iter().zip(&layouts).enumerate() {
            let col_x = MARGIN + k as f64 * col_w;
            badge(
                o,
                col_x + 11.0,
                top - 11.0,
                11.0,
                m.n.round() as i64,
                1.0,
                m.col.unwrap_or(crate::comments::DEFAULT_COLOR),
                false,
            );
            let mut ty = top - FS;
            if !lines.is_empty() {
                o.content.push_str("q 0 0 0 rg\n");
                for l in lines {
                    if !l.is_empty() {
                        text_line(o, &sans(FS), (col_x + 30.0, ty), false, l);
                    }
                    ty -= lead;
                }
                o.content.push_str("Q\n");
            }
            if let Some(ink) = m.ink.as_ref().filter(|i| !i.is_empty()) {
                let (ink_s, ink_h) = ink_scale(m);
                let iy = (if lines.is_empty() {
                    top - 2.0
                } else {
                    ty - 2.0
                }) - ink_h;
                let ix = col_x + 30.0;
                let _ = writeln!(
                    o.content,
                    "q 0.843 0.843 0.843 RG 0.5 w {0} {1} {2} {3} re S {0} {1} {2} {3} re W n {4} 0 0 {5} {0} {6} cm",
                    fmt(ix),
                    fmt(iy),
                    fmt(ink_w),
                    fmt(ink_h),
                    fmt(ink_s),
                    fmt(-ink_s),
                    fmt(iy + ink_h)
                );
                for el in ink {
                    draw(o, el, file);
                }
                o.content.push_str("Q\n");
            }
        }
        y -= need;
    }
    pages
}

/// Chart: white background as in the app, axes, grid and digits drawn on top as strokes.
fn diagram(
    o: &mut Overlay,
    d: &crate::model::Diagram,
    file: &KritzelFile,
    glyphs: &crate::diagram::Glyphs,
) {
    let geo = crate::diagram::Geo::from_element(d);
    let corners = [
        (geo.x, geo.y),
        (geo.x + geo.w, geo.y),
        (geo.x + geo.w, geo.y + geo.h),
        (geo.x, geo.y + geo.h),
    ];
    if !geo.spec.transparent {
        o.content.push_str("q 1 1 1 rg\n");
        for (i, (x, y)) in corners.iter().enumerate() {
            let (wx, wy) = geo.to_world(*x, *y);
            let _ = writeln!(
                o.content,
                "{} {} {}",
                fmt(wx),
                fmt(wy),
                if i == 0 { "m" } else { "l" }
            );
        }
        o.content.push_str("h f Q\n");
    }
    let drawing = crate::diagram::draw(&geo, glyphs);
    for st in drawing.strokes {
        draw(o, &Element::Stroke(st), file);
    }
    for text in &drawing.print {
        draw(o, &Element::Shape(text.shape(geo.id.clone())), file);
    }
}

/// Notebook as a real vector PDF (legacy Android `PdfExporter`): strokes, shapes, text (standard font), JPEG/PNG
/// images and the page template with paper color are stored as drawing commands in the file, without rasterizing.
/// Applies to paper pages without a PDF background; notebooks with PDF sources or endless surfaces are reported as an
/// error, and the caller then takes the raster path of `pdf_export`. Comments, charts and study covers are not drawn
/// here.
pub fn export_vector(file: &KritzelFile) -> Result<Vec<u8>, String> {
    export_vector_with(file, &VectorOptions::default())
}

/// Like [`export_vector`], with covers, comment markers and digits for charts according to `options`.
pub fn export_vector_with(file: &KritzelFile, options: &VectorOptions) -> Result<Vec<u8>, String> {
    export_mixed(file, options, &BTreeMap::new())
}

/// Mixed PDF: pages with finished images in `rendered` (index of the notebook page → one image per PDF page, e.g.
/// PDF backgrounds or endless surfaces in strips) go out as images, all others as vectors. That way strokes
/// and text on paper pages stay sharp even if other pages of the notebook have to be rasterized.
pub fn export_mixed(
    file: &KritzelFile,
    options: &VectorOptions,
    rendered: &BTreeMap<usize, Vec<crate::pdf_export::PageImage>>,
) -> Result<Vec<u8>, String> {
    if file.meta.pages.is_empty() {
        return Err("Das Heft hat keine Seiten.".into());
    }
    let vector_pages = || {
        file.meta
            .pages
            .iter()
            .enumerate()
            .filter(|(i, _)| !rendered.contains_key(i))
            .map(|(_, p)| p)
    };
    if vector_pages().any(|p| p.endless == Some(true) || p.extra.contains_key("src")) {
        return Err("Vektor-Export gilt nur für Papierseiten ohne PDF-Hintergrund.".into());
    }
    if vector_pages().any(|p| !(p.w.is_finite() && p.h.is_finite() && p.w > 0.0 && p.h > 0.0)) {
        return Err("Ungültige Seitengrösse.".into());
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    // Numbers 1 to 3 are catalog, page tree and info; the page objects follow. The page tree is created last.
    let mut offsets: Vec<usize> = vec![0; 3];
    let put =
        |out: &mut Vec<u8>, offsets: &mut Vec<usize>, id: Option<usize>, body: &[u8]| -> usize {
            let id = id.unwrap_or_else(|| {
                offsets.push(0);
                offsets.len()
            });
            offsets[id - 1] = out.len();
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
            id
        };
    put(
        &mut out,
        &mut offsets,
        Some(1),
        b"<< /Type /Catalog /Pages 2 0 R >>",
    );
    let title = crate::pdf_export::pdf_text_string(&file.meta.title);
    put(
        &mut out,
        &mut offsets,
        Some(3),
        format!("<< /Title {title} /Creator (Kritzel) /Producer (Kritzel) >>").as_bytes(),
    );
    let mut page_ids = Vec::new();
    let fonts = shared_fonts(options.fonts.as_ref());
    // Embedded fonts, shared by all pages: their first object number, given at their first use and written at the end.
    let mut font_ids: BTreeMap<usize, usize> = BTreeMap::new();
    let reserve = |ids: &mut BTreeMap<usize, usize>, offsets: &mut Vec<usize>, o: &Overlay| {
        for face in &o.faces {
            ids.entry(*face).or_insert_with(|| {
                offsets.extend([0; FONT_OBJECTS]);
                offsets.len() - FONT_OBJECTS + 1
            });
        }
    };
    for (index, page) in file.meta.pages.iter().enumerate() {
        if let Some(images) = rendered.get(&index) {
            for image in images {
                let (w, h) = (image.width_pt.max(1.0), image.height_pt.max(1.0));
                let image_id = put(
                    &mut out,
                    &mut offsets,
                    None,
                    &stream(
                        &format!(
                            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode",
                            image.px_w, image.px_h
                        ),
                        &image.jpeg,
                    ),
                );
                let content = format!("q {} 0 0 {} 0 0 cm /Im0 Do Q", fmt(w), fmt(h));
                let content_id = put(
                    &mut out,
                    &mut offsets,
                    None,
                    &stream("", content.as_bytes()),
                );
                // One image for the whole page (PDF backgrounds): the comments as PDF notes on it.
                let notes = match (options.comments, images.len(), file.pages.get(&page.id)) {
                    (true, 1, Some(content))
                        if page.endless != Some(true) && page.w > 0.0 && page.h > 0.0 =>
                    {
                        let (sx, sy) = (w / page.w, h / page.h);
                        crate::pdf_notes::note_dicts(
                            &content.elements,
                            |x, y| (x * sx, h - y * sy),
                            None,
                        )
                    }
                    _ => Vec::new(),
                };
                let annots = note_refs(&mut out, &mut offsets, &put, &notes);
                let page_obj = format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R{annots} >>",
                    fmt(w),
                    fmt(h)
                );
                page_ids.push(put(&mut out, &mut offsets, None, page_obj.as_bytes()));
            }
            continue;
        }
        let mut o = Overlay::new(&fonts);
        template_content(&mut o, page);
        let _ = writeln!(o.content, "q 1 0 0 -1 0 {} cm", fmt(page.h));
        let no_glyphs = crate::diagram::Glyphs::default();
        if let Some(content) = file.pages.get(&page.id) {
            // Highlighters below the ink and the PDF text, like on screen (unless they lie on an image inserted
            // before them); markers set to merge are united where they overlap.
            let under = markers_below(&content.elements);
            let (merged, plain): (Vec<usize>, Vec<usize>) = under
                .iter()
                .copied()
                .partition(|i| merge_marker(&content.elements[*i]).is_some());
            marker_groups(
                &mut o,
                merged
                    .iter()
                    .filter_map(|i| merge_marker(&content.elements[*i])),
            );
            for i in plain {
                draw(&mut o, &content.elements[i], file);
            }
            for (i, element) in content.elements.iter().enumerate() {
                if under.contains(&i) {
                    continue;
                }
                match element {
                    Element::Diagram(d) => diagram(
                        &mut o,
                        d,
                        file,
                        options.glyphs.as_ref().unwrap_or(&no_glyphs),
                    ),
                    Element::Comment(c) if options.comments => comment_badge(&mut o, c),
                    other => draw(&mut o, other, file),
                }
            }
        }
        if options.covers {
            for c in file.study_data()?.covers(&page.id) {
                cover(&mut o, &c);
            }
        }
        o.content.push_str("Q\n");
        let mut xobjects = String::new();
        for (i, image) in o.images.iter().enumerate() {
            let mut dict = image.dict.clone();
            if let Some((mask_dict, mask)) = &image.mask {
                let mask_id = put(&mut out, &mut offsets, None, &stream(mask_dict, mask));
                let _ = write!(dict, " /SMask {mask_id} 0 R");
            }
            let image_id = put(&mut out, &mut offsets, None, &stream(&dict, &image.data));
            let _ = write!(xobjects, " /Im{i} {image_id} 0 R");
        }
        let content_id = put(
            &mut out,
            &mut offsets,
            None,
            &stream("/Filter /FlateDecode", &deflate(o.content.as_bytes())),
        );
        reserve(&mut font_ids, &mut offsets, &o);
        let resources = resources_dict(&o, &xobjects, &font_ids);
        let notes = match (options.comments, file.pages.get(&page.id)) {
            (true, Some(content)) => {
                let h = page.h;
                crate::pdf_notes::note_dicts(&content.elements, |x, y| (x, h - y), None)
            }
            _ => Vec::new(),
        };
        let annots = note_refs(&mut out, &mut offsets, &put, &notes);
        let page_obj = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources {resources} /Contents {content_id} 0 R{annots} >>",
            fmt(page.w),
            fmt(page.h)
        );
        page_ids.push(put(&mut out, &mut offsets, None, page_obj.as_bytes()));
        // Comment pages: the slide small as a form, below it every comment (after the slide, as in the legacy Android
        // app).
        let markers = if options.comments {
            comments_of(file, &page.id)
        } else {
            vec![]
        };
        if !markers.is_empty() {
            let form = format!(
                "/Type /XObject /Subtype /Form /BBox [0 0 {} {}] /Resources {resources} /Filter /FlateDecode",
                fmt(page.w),
                fmt(page.h)
            );
            let form_id = put(
                &mut out,
                &mut offsets,
                None,
                &stream(&form, &deflate(o.content.as_bytes())),
            );
            for c in comment_pages(&markers, &file.meta.title, (page.w, page.h), file, &fonts) {
                let mut cx = format!(" /Fm0 {form_id} 0 R");
                for (i, image) in c.images.iter().enumerate() {
                    let image_id = put(
                        &mut out,
                        &mut offsets,
                        None,
                        &stream(&image.dict, &image.data),
                    );
                    let _ = write!(cx, " /Im{i} {image_id} 0 R");
                }
                let c_content = put(
                    &mut out,
                    &mut offsets,
                    None,
                    &stream("/Filter /FlateDecode", &deflate(c.content.as_bytes())),
                );
                reserve(&mut font_ids, &mut offsets, &c);
                let c_res = resources_dict(&c, &cx, &font_ids);
                let c_obj = format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources {c_res} /Contents {c_content} 0 R >>"
                );
                page_ids.push(put(&mut out, &mut offsets, None, c_obj.as_bytes()));
            }
        }
    }
    if let Some(fonts) = &fonts {
        for (face, first) in &font_ids {
            for (i, body) in fonts.borrow().objects(*face, *first).iter().enumerate() {
                put(&mut out, &mut offsets, Some(first + i), body);
            }
        }
    }
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    put(
        &mut out,
        &mut offsets,
        Some(2),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            page_ids.len()
        )
        .as_bytes(),
    );
    let xref_at = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for offset in &offsets {
        let _ = writeln!(table, "{offset:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
        offsets.len() + 1
    );
    out.extend_from_slice(table.as_bytes());
    Ok(out)
}

/// Writes the note dictionaries as objects and returns the page's ` /Annots [...]` entry (empty without notes).
fn note_refs(
    out: &mut Vec<u8>,
    offsets: &mut Vec<usize>,
    put: &impl Fn(&mut Vec<u8>, &mut Vec<usize>, Option<usize>, &[u8]) -> usize,
    notes: &[String],
) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let refs: Vec<String> = notes
        .iter()
        .map(|n| format!("{} 0 R", put(out, offsets, None, n.as_bytes())))
        .collect();
    format!(" /Annots [{}]", refs.join(" "))
}

/// A notebook whose pages all come from one source PDF with another name (legacy Android app: `sources/<id>.pdf`
/// or a file next to the archive) gets that source renamed to [`SOURCE`], so [`export_on_original`] can take it. For a
/// copy that is only exported; does nothing if the notebook already has [`SOURCE`] or uses several sources or paper
/// pages.
pub fn adopt_single_source(file: &mut KritzelFile) {
    let own = format!("sources/{SOURCE}.pdf");
    let of = |p: &PageRef| {
        p.extra
            .get("src")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    };
    let Some(id) = file.meta.pages.first().and_then(of) else {
        return;
    };
    if file.entry(&own).is_some() || file.meta.pages.iter().any(|p| of(p).as_ref() != Some(&id)) {
        return;
    }
    let old = format!("sources/{id}.pdf");
    let Some(bytes) = file.entry(&old).map(<[u8]>::to_vec) else {
        return;
    };
    file.remove_entry(&old);
    file.set_entry(&own, bytes);
    for page in &mut file.meta.pages {
        page.extra.insert("src".into(), SOURCE.into());
    }
    file.meta.sources.retain(|s| *s != id);
    file.meta.sources.push(SOURCE.into());
}

/// Export onto the original PDF: if the notebook is exactly one PDF (all pages from the source `pdf`, complete and in
/// their order), the PDF background stays vector as in the original, and Kritzel's content lies on top as annotations
/// (like [`save_with`]). Kritzel can open and edit the file again. `None` if the notebook does not fit;
/// then [`export_mixed`] applies.
pub fn export_on_original(
    file: &KritzelFile,
    fonts: Option<&Arc<TextFonts>>,
) -> Option<Result<Vec<u8>, String>> {
    let source = file.entry(&format!("sources/{SOURCE}.pdf"))?;
    fits_original(file).then(|| save_with(source, file, fonts))
}

/// Is the notebook exactly its PDF (all pages, in order)? For the dialog before the export.
pub fn fits_original(file: &KritzelFile) -> bool {
    let Some(source) = file.entry(&format!("sources/{SOURCE}.pdf")) else {
        return false;
    };
    let Ok(count) = crate::pdf::page_sizes(Arc::new(source.to_vec())).map(|s| s.len()) else {
        return false;
    };
    file.meta.pages.len() == count
        && file
            .meta
            .pages
            .iter()
            .enumerate()
            .all(|(i, p)| p.endless != Some(true) && pdf_index(p) == Some(i))
}

/// Does the notebook contain anything that needs to be saved?
fn has_content(file: &KritzelFile) -> bool {
    file.pages.values().any(|p| !p.elements.is_empty())
        || file.meta.pages.iter().any(|p| pdf_index(p).is_none())
        || file.entry("study.json").is_some()
}

fn pdf_index(page: &PageRef) -> Option<usize> {
    if page.extra.get("src").and_then(|v| v.as_str()) != Some(SOURCE) {
        return None;
    }
    page.extra
        .get("idx")
        .and_then(|v| v.as_u64())
        .map(|i| i as usize)
}

/// Appends pages newly added in the PDF to the notebook.
fn add_missing_pages(file: &mut KritzelFile, sizes: &[(f64, f64)]) {
    for (index, &(w, h)) in sizes.iter().enumerate() {
        if file.meta.pages.iter().any(|p| pdf_index(p) == Some(index)) {
            continue;
        }
        let mut id = format!("p{index}");
        while file.meta.pages.iter().any(|p| p.id == id) {
            id.push('x');
        }
        let mut extra = crate::model::Extra::new();
        extra.insert("src".into(), SOURCE.into());
        extra.insert("idx".into(), index.into());
        file.meta.pages.push(PageRef {
            id: id.clone(),
            w,
            h,
            tpl: "BLANK".into(),
            endless: None,
            extra,
        });
        file.pages.insert(id, Default::default());
    }
}

// ------------------------------------------------------------------------------------------------ Lesen

struct Annot {
    /// Reference `N G R` or a direct dictionary.
    text: Vec<u8>,
    /// Position in the page's `/Annots` array.
    pos: usize,
    ours: bool,
}

struct PageInfo {
    id: (i32, i32),
    dict: Vec<u8>,
    annots: Vec<Annot>,
    /// Display (y down, page points as in the notebook) → PDF user space.
    to_user: [f64; 6],
    /// Page frame in user space.
    bbox: [f64; 4],
}

struct Parsed {
    pages: Vec<PageInfo>,
    root: (i32, i32),
    root_dict: Vec<u8>,
    root_has_doc: bool,
    payload: Option<Vec<u8>>,
}

fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    let pdf = Pdf::new(Arc::new(bytes.to_vec()))
        .map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let xref = pdf.xref();
    let root_id = xref.root_id();
    let root = xref
        .get::<Dict<'_>>(root_id)
        .ok_or("Der PDF-Katalog fehlt.")?;
    let payload = root
        .get_ref(DOC_KEY)
        .and_then(|r| xref.get::<Stream<'_>>(ObjectIdentifier::from(r)))
        .map(|s| s.raw_data().into_owned());
    let mut pages = Vec::new();
    for page in pdf.pages().iter() {
        let raw = page.raw();
        let id = raw
            .obj_id()
            .ok_or("Eine PDF-Seite ist kein eigenes Objekt.")?;
        let mut annots = Vec::new();
        if let Some(list) = raw.get::<Array<'_>>(b"Annots") {
            for (pos, item) in list.raw_iter().enumerate() {
                match item {
                    MaybeRef::Ref(r) => {
                        let ours = xref
                            .get::<Dict<'_>>(ObjectIdentifier::from(r))
                            .is_some_and(|d| d.contains_key(OVERLAY_KEY));
                        annots.push(Annot {
                            text: format!("{} {} R", r.obj_number, r.gen_number).into_bytes(),
                            pos,
                            ours,
                        });
                    }
                    MaybeRef::NotRef(Object::Dict(d)) => annots.push(Annot {
                        text: dict_bytes(d.data()),
                        pos,
                        ours: d.contains_key(OVERLAY_KEY),
                    }),
                    MaybeRef::NotRef(_) => {}
                }
            }
        }
        let (to_user, bbox) = page_frame(page);
        pages.push(PageInfo {
            id: (id.obj_number, id.gen_number),
            dict: dict_bytes(raw.data()),
            annots,
            to_user,
            bbox,
        });
    }
    if pages.is_empty() {
        return Err("PDF enthält keine gültigen Seiten.".into());
    }
    Ok(Parsed {
        pages,
        root: (root_id.obj_number, root_id.gen_number),
        root_has_doc: root.contains_key(DOC_KEY),
        root_dict: dict_bytes(root.data()),
        payload,
    })
}

/// Display (y down, page points as in the notebook) → PDF user space, and the page frame in user space.
pub(crate) fn page_frame(page: &hayro::hayro_syntax::page::Page<'_>) -> ([f64; 6], [f64; 4]) {
    let crop = page.intersected_crop_box();
    let (x0, y0, x1, y1) = if crop.x1 - crop.x0 > 0.5 && crop.y1 - crop.y0 > 0.5 {
        (crop.x0, crop.y0, crop.x1, crop.y1)
    } else {
        (0.0, 0.0, 595.0, 842.0)
    };
    // Like `Page::initial_transform(true)`, inverted: from the display back into user space.
    let to_user = match page.rotation() {
        Rotation::None => [1.0, 0.0, 0.0, -1.0, x0, y1],
        Rotation::Horizontal => [0.0, 1.0, 1.0, 0.0, x0, y0],
        Rotation::Flipped => [-1.0, 0.0, 0.0, 1.0, x1, y0],
        Rotation::FlippedHorizontal => [0.0, -1.0, -1.0, 0.0, x1, y1],
    };
    (to_user, [x0, y0, x1, y1])
}

/// Removes the annotations `drop` (page index, position in the page's `/Annots`) as an ordinary incremental update
/// (without Kritzel's overlay marker, so the result counts as an unannotated PDF). Everything else, including
/// Kritzel's own layer and other programs' annotations, stays. Returns the bytes unchanged if nothing is to be dropped.
pub(crate) fn without_annots(
    bytes: &[u8],
    drop: &std::collections::BTreeSet<(usize, usize)>,
) -> Result<Vec<u8>, String> {
    if drop.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut parsed = parse(bytes)?;
    let mut any = false;
    for (index, page) in parsed.pages.iter_mut().enumerate() {
        for annot in &mut page.annots {
            annot.ours = drop.contains(&(index, annot.pos));
            any |= annot.ours;
        }
    }
    if !any {
        return Ok(bytes.to_vec());
    }
    // Leave the catalog (and a stored Kritzel notebook in it) untouched.
    parsed.root_has_doc = false;
    update(bytes, &parsed, &BTreeMap::new(), None, false)
}

/// Raw data of a dictionary, always with `<< >>`.
fn dict_bytes(data: &[u8]) -> Vec<u8> {
    let start = skip_ws(data, 0);
    if data[start..].starts_with(b"<<") {
        data[start..].to_vec()
    } else {
        [b"<<".as_slice(), data, b">>"].concat()
    }
}

/// Length of the file without Kritzel's update, if that is the last one in the file.
fn own_base(bytes: &[u8]) -> Option<usize> {
    let base = rfind(bytes, MARKER)?;
    let tail = &bytes[base..];
    let at = rfind(tail, b"startxref")?;
    if find(tail, b"startxref") != Some(at) {
        return None;
    }
    // Only skip whitespace: `%%EOF` is not a comment here.
    let blank = |mut i: usize| {
        while i < tail.len() && is_ws(tail[i]) {
            i += 1;
        }
        i
    };
    let mut i = blank(at + 9);
    let digits = i;
    while i < tail.len() && tail[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits {
        return None;
    }
    i = blank(i);
    if !tail[i..].starts_with(b"%%EOF") {
        return None;
    }
    tail[i + 5..].iter().all(|b| is_ws(*b)).then_some(base)
}

struct Trailer {
    startxref: usize,
    stream: bool,
    size: i64,
    info: Option<Vec<u8>>,
    id: Option<Vec<u8>>,
    encrypted: bool,
}

fn trailer(bytes: &[u8]) -> Result<Trailer, String> {
    let unreadable = || "Der Querverweis der PDF ist nicht lesbar.".to_string();
    let at = rfind(bytes, b"startxref").ok_or_else(unreadable)?;
    let start = skip_ws(bytes, at + 9);
    let mut end = start;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    let startxref: usize = std::str::from_utf8(&bytes[start..end])
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&s: &usize| s < bytes.len())
        .ok_or_else(unreadable)?;
    let at = skip_ws(bytes, startxref);
    let (stream, dict_at) = if bytes[at..].starts_with(b"xref") {
        let t = find(&bytes[at..], b"trailer").ok_or_else(unreadable)? + at + 7;
        (false, skip_ws(bytes, t))
    } else if let Some(o) = object_header(bytes, at) {
        (true, skip_ws(bytes, o))
    } else {
        // Shifted reference (e.g. changed line endings): last classic trailer.
        let t = rfind(bytes, b"trailer").ok_or_else(unreadable)? + 7;
        (false, skip_ws(bytes, t))
    };
    let (entries, _) = dict_entries(bytes, dict_at).ok_or_else(unreadable)?;
    let value = |key: &[u8]| {
        entries
            .iter()
            .find(|(k, _)| &bytes[k.start + 1..k.end] == key)
            .map(|(_, v)| bytes[v.clone()].to_vec())
    };
    let size = value(b"Size")
        .and_then(|v| std::str::from_utf8(&v).ok()?.trim().parse().ok())
        .ok_or_else(unreadable)?;
    Ok(Trailer {
        startxref,
        stream,
        size,
        info: value(b"Info"),
        id: value(b"ID"),
        encrypted: value(b"Encrypt").is_some(),
    })
}

// ------------------------------------------------------------------------------------------------ Schreiben

#[derive(Default)]
struct Overlay {
    content: String,
    /// PDF notes for the page's comments (`pdf_notes::note_dicts`), written as annotations of their own.
    notes: Vec<String>,
    /// Transparenzstufen in Tausendsteln.
    alphas: Vec<u32>,
    /// Which of the four Helvetica fonts are used.
    fonts: [bool; 4],
    /// Fonts of the whole file for typed text and which of them this layer uses.
    embedded: SharedFonts,
    faces: Vec<usize>,
    images: Vec<ImageObj>,
}

type SharedFonts = Option<Rc<RefCell<Embedded>>>;

fn shared_fonts(fonts: Option<&Arc<TextFonts>>) -> SharedFonts {
    fonts.map(|f| Rc::new(RefCell::new(Embedded::new(f.clone()))))
}

impl Overlay {
    fn new(fonts: &SharedFonts) -> Self {
        Overlay {
            embedded: fonts.clone(),
            ..Default::default()
        }
    }
}

struct ImageObj {
    dict: String,
    data: Vec<u8>,
    mask: Option<(String, Vec<u8>)>,
}

/// Appends an update at `start`: new page versions with Kritzel's annotations and, if given,
/// the notebook archive in the catalog. Annotations marked `ours` are dropped. `mark` starts the update with
/// Kritzel's overlay marker so the next save can replace it.
fn update(
    start: &[u8],
    parsed: &Parsed,
    overlays: &BTreeMap<usize, Overlay>,
    payload: Option<Vec<u8>>,
    mark: bool,
) -> Result<Vec<u8>, String> {
    let trailer = trailer(start)?;
    if trailer.encrypted {
        return Err("Die PDF ist verschlüsselt; Kritzel kann nicht in sie schreiben.".into());
    }
    let max_id = parsed
        .pages
        .iter()
        .map(|p| p.id.0)
        .chain([parsed.root.0])
        .max()
        .unwrap_or(0) as i64;
    let mut next = trailer.size.max(max_id + 1);
    let mut alloc = || {
        let id = next;
        next += 1;
        id
    };
    let mut out = start.to_vec();
    out.extend_from_slice(if mark { MARKER } else { b"\n" });
    let mut offsets: Vec<(i64, i64, usize)> = Vec::new();
    let mut object = |out: &mut Vec<u8>, id: (i64, i64), body: &[u8]| {
        offsets.push((id.0, id.1, out.len()));
        out.extend_from_slice(format!("{} {} obj\n", id.0, id.1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    // Embedded fonts: first object number, given at their first use and written after the pages.
    let mut font_ids: BTreeMap<usize, usize> = BTreeMap::new();
    for (index, page) in parsed.pages.iter().enumerate() {
        let overlay = overlays.get(&index);
        let had_ours = page.annots.iter().any(|a| a.ours);
        if overlay.is_none() && !had_ours {
            continue;
        }
        let mut annots: Vec<Vec<u8>> = page
            .annots
            .iter()
            .filter(|a| !a.ours)
            .map(|a| a.text.clone())
            .collect();
        if let Some(overlay) = overlay.filter(|o| !o.content.is_empty()) {
            let annot_id = alloc();
            let form_id = alloc();
            let mut xobjects = String::new();
            for (i, image) in overlay.images.iter().enumerate() {
                let image_id = alloc();
                let mut dict = image.dict.clone();
                if let Some((mask_dict, mask)) = &image.mask {
                    let mask_id = alloc();
                    object(&mut out, (mask_id, 0), &stream(mask_dict, mask));
                    let _ = write!(dict, " /SMask {mask_id} 0 R");
                }
                object(&mut out, (image_id, 0), &stream(&dict, &image.data));
                let _ = write!(xobjects, " /Im{i} {image_id} 0 R");
            }
            for face in &overlay.faces {
                font_ids.entry(*face).or_insert_with(|| {
                    let ids: [i64; FONT_OBJECTS] = std::array::from_fn(|_| alloc());
                    ids[0] as usize
                });
            }
            let resources = resources_dict(overlay, &xobjects, &font_ids);
            let [x0, y0, x1, y1] = page.bbox;
            let rect = format!("[{} {} {} {}]", fmt(x0), fmt(y0), fmt(x1), fmt(y1));
            let content = deflate(overlay.content.as_bytes());
            object(
                &mut out,
                (form_id, 0),
                &stream(
                    &format!(
                        "/Type /XObject /Subtype /Form /BBox {rect} /Resources {resources} /Filter /FlateDecode"
                    ),
                    &content,
                ),
            );
            object(
                &mut out,
                (annot_id, 0),
                format!(
                    "<< /Type /Annot /Subtype /Stamp /Rect {rect} /F 4 /NM (kritzel-{index}) \
                     /Contents (Kritzel) /KritzelOverlay true /P {} {} R /AP << /N {form_id} 0 R >> >>",
                    page.id.0, page.id.1
                )
                .as_bytes(),
            );
            annots.push(format!("{annot_id} 0 R").into_bytes());
        }
        for note in overlay.map_or(&[][..], |o| &o.notes[..]) {
            let note_id = alloc();
            object(&mut out, (note_id, 0), note.as_bytes());
            annots.push(format!("{note_id} 0 R").into_bytes());
        }
        let mut add = Vec::new();
        if !annots.is_empty() {
            add.extend_from_slice(b" /Annots [");
            add.extend_from_slice(&annots.join(&b' '));
            add.push(b']');
        }
        let dict = rewrite_dict(&page.dict, b"Annots", &add)
            .ok_or("Eine PDF-Seite lässt sich nicht lesen.")?;
        object(&mut out, (page.id.0 as i64, page.id.1 as i64), &dict);
    }
    if let Some(fonts) = overlays.values().find_map(|o| o.embedded.as_ref()) {
        for (face, first) in &font_ids {
            for (i, body) in fonts.borrow().objects(*face, *first).iter().enumerate() {
                object(&mut out, ((first + i) as i64, 0), body);
            }
        }
    }
    if payload.is_some() || parsed.root_has_doc {
        let mut add = Vec::new();
        if let Some(payload) = &payload {
            let doc_id = alloc();
            object(
                &mut out,
                (doc_id, 0),
                &stream("/Type /KritzelNotebook /Subtype /Archive", payload),
            );
            add = format!(" /KritzelDoc {doc_id} 0 R").into_bytes();
        }
        let dict = rewrite_dict(&parsed.root_dict, DOC_KEY, &add)
            .ok_or("Der PDF-Katalog lässt sich nicht lesen.")?;
        object(
            &mut out,
            (parsed.root.0 as i64, parsed.root.1 as i64),
            &dict,
        );
    }
    let mut tail = format!(
        " /Root {} {} R /Prev {}",
        parsed.root.0, parsed.root.1, trailer.startxref
    );
    if let Some(info) = &trailer.info {
        let _ = write!(tail, " /Info {}", String::from_utf8_lossy(info));
    }
    if let Some(id) = &trailer.id {
        let _ = write!(tail, " /ID {}", String::from_utf8_lossy(id));
    }
    let xref_at;
    if trailer.stream {
        let xref_id = alloc();
        xref_at = out.len();
        offsets.push((xref_id, 0, xref_at));
        offsets.sort_unstable();
        let size = next.max(trailer.size);
        let mut index = String::new();
        let mut rows = Vec::new();
        for (id, generation, offset) in &offsets {
            let _ = write!(index, " {id} 1");
            rows.push(1u8);
            rows.extend_from_slice(&(*offset as u32).to_be_bytes());
            rows.extend_from_slice(&(*generation as u16).to_be_bytes());
        }
        out.extend_from_slice(format!("{xref_id} 0 obj\n").as_bytes());
        out.extend_from_slice(&stream(
            &format!(
                "/Type /XRef /Size {size} /W [1 4 2] /Index [{} ]{tail}",
                index.trim_start()
            ),
            &rows,
        ));
        out.extend_from_slice(b"\nendobj\n");
    } else {
        offsets.sort_unstable();
        xref_at = out.len();
        let mut table = String::from("xref\n0 1\n0000000000 65535 f \n");
        for (id, generation, offset) in &offsets {
            let _ = write!(table, "{id} 1\n{offset:010} {generation:05} n \n");
        }
        let size = next.max(trailer.size);
        let _ = write!(table, "trailer\n<< /Size {size}{tail} >>\n");
        out.extend_from_slice(table.as_bytes());
    }
    out.extend_from_slice(format!("startxref\n{xref_at}\n%%EOF\n").as_bytes());
    Ok(out)
}

/// Resource dictionary of a drawing layer: transparency levels, the four standard fonts, embedded fonts (`font_ids`:
/// object number per font) and images.
fn resources_dict(overlay: &Overlay, xobjects: &str, font_ids: &BTreeMap<usize, usize>) -> String {
    let mut resources = String::from("<<");
    if !overlay.alphas.is_empty() {
        resources.push_str(" /ExtGState <<");
        for a in &overlay.alphas {
            let v = *a as f64 / 1000.0;
            let _ = write!(resources, " /A{a} << /CA {v} /ca {v} >>");
        }
        resources.push_str(" >>");
    }
    if overlay.fonts.iter().any(|f| *f) || !overlay.faces.is_empty() {
        resources.push_str(" /Font <<");
        for (i, name) in [
            "Helvetica",
            "Helvetica-Bold",
            "Helvetica-Oblique",
            "Helvetica-BoldOblique",
        ]
        .iter()
        .enumerate()
        {
            if overlay.fonts[i] {
                let _ = write!(
                    resources,
                    " /F{i} << /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
                );
            }
        }
        for face in &overlay.faces {
            if let Some(id) = font_ids.get(face) {
                let _ = write!(resources, " /G{face} {id} 0 R");
            }
        }
        resources.push_str(" >>");
    }
    if !xobjects.is_empty() {
        let _ = write!(resources, " /XObject <<{xobjects} >>");
    }
    resources.push_str(" >>");
    resources
}

pub(crate) fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

pub(crate) fn deflate(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing into a Vec does not fail.
    let _ = encoder.write_all(data);
    encoder.finish().unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------ Zeichnen

pub(crate) fn fmt(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.into()
    }
}

fn matrix(out: &mut String, m: [f64; 6]) {
    let parts: Vec<String> = m.iter().map(|v| fmt(*v)).collect();
    out.push_str(&parts.join(" "));
}

/// Color (ARGB) as PDF color values and opacity.
fn argb(c: i64) -> ([f64; 3], f64) {
    let c = c as u32;
    (
        [
            ((c >> 16) & 255) as f64 / 255.0,
            ((c >> 8) & 255) as f64 / 255.0,
            (c & 255) as f64 / 255.0,
        ],
        ((c >> 24) & 255) as f64 / 255.0,
    )
}

fn set_alpha(o: &mut Overlay, alpha: f64) {
    let key = (alpha.clamp(0.0, 1.0) * 1000.0).round() as u32;
    if !o.alphas.contains(&key) {
        o.alphas.push(key);
    }
    let _ = writeln!(o.content, "/A{key} gs");
}

fn color_op(o: &mut Overlay, rgb: [f64; 3], op: &str) {
    let _ = writeln!(
        o.content,
        "{} {} {} {op}",
        fmt(rgb[0]),
        fmt(rgb[1]),
        fmt(rgb[2])
    );
}

fn is_marker(e: &Element) -> bool {
    match e {
        Element::Stroke(s) => s.pen == "HIGHLIGHTER",
        Element::Shape(s) => s.pen == "HIGHLIGHTER",
        _ => false,
    }
}

/// Indices of the highlighters that lie below the ink: all, except those that lie on an image inserted before them
/// (a PDF page of the endless notebook, a photo): there they stay visible above the image, as on screen.
fn markers_below(elements: &[Element]) -> Vec<usize> {
    let mut images: Vec<crate::geom::Bounds> = Vec::new();
    let mut below = Vec::new();
    for (i, e) in elements.iter().enumerate() {
        if matches!(e, Element::Image(_)) {
            images.extend(crate::selection::bounds(e));
        } else if is_marker(e) {
            let over_image = crate::selection::bounds(e).is_some_and(|b| {
                images
                    .iter()
                    .any(|m| m.l < b.r && b.l < m.r && m.t < b.b && b.t < m.b)
            });
            if !over_image {
                below.push(i);
            }
        }
    }
    below
}

/// A marker with the merge flag, reduced to what the merged drawing needs: color, width and the polylines.
struct MergeMarker {
    c: i64,
    width: f64,
    paths: Vec<Vec<[f64; 2]>>,
}

fn merge_marker(e: &Element) -> Option<MergeMarker> {
    match e {
        Element::Stroke(s) if s.pen == "HIGHLIGHTER" && crate::marker::merges(&s.extra) => {
            let chunks = s.p.as_chunks::<3>().0;
            let line: Vec<[f64; 2]> = chunks
                .iter()
                .filter(|p| p[0].is_finite() && p[1].is_finite())
                .map(|p| [p[0], p[1]])
                .collect();
            let widest = chunks
                .iter()
                .map(|p| s.w * width_factor(&s.pen, p[2] as f32) as f64)
                .fold(0.0, f64::max);
            (!line.is_empty()).then_some(MergeMarker {
                c: s.c,
                width: widest.max(0.3),
                paths: vec![line],
            })
        }
        Element::Shape(s)
            if s.pen == "HIGHLIGHTER" && s.f.is_none() && crate::marker::merges(&s.extra) =>
        {
            let paths = crate::geom::visible_paths(s).unwrap_or_else(|| crate::geom::base_paths(s));
            Some(MergeMarker {
                c: s.c,
                width: (s.w * width_factor(&s.pen, 0.5) as f64).max(0.2),
                paths,
            })
        }
        _ => None,
    }
}

/// Merged markers: all of one color and width in ONE stroked path, so where they overlap the area is painted once
/// and does not get darker. (A different width or color stays its own group and intensifies where it overlaps.)
fn marker_groups(o: &mut Overlay, markers: impl Iterator<Item = MergeMarker>) {
    let mut groups: Vec<MergeMarker> = Vec::new();
    for m in markers {
        match groups
            .iter_mut()
            .find(|g| g.c == m.c && (g.width - m.width).abs() < 0.01)
        {
            Some(group) => group.paths.extend(m.paths),
            None => groups.push(m),
        }
    }
    for MergeMarker { c, width, paths } in groups {
        let (rgb, alpha) = argb(c);
        let alpha = alpha * crate::marker::ALPHA as f64;
        if alpha <= 0.0 {
            continue;
        }
        o.content.push_str(
            "q 1 J 1 j
",
        );
        set_alpha(o, alpha);
        color_op(o, rgb, "RG");
        let _ = write!(o.content, "{} w", fmt(width));
        for path in paths.iter().filter(|p| !p.is_empty()) {
            for (i, p) in path.iter().enumerate() {
                let op = if i == 0 { "m" } else { "l" };
                let _ = write!(o.content, " {} {} {op}", fmt(p[0]), fmt(p[1]));
            }
            if path.len() == 1 {
                let _ = write!(o.content, " {} {} l", fmt(path[0][0]), fmt(path[0][1]));
            }
        }
        o.content.push_str(
            " S
Q
",
        );
    }
}

fn draw(o: &mut Overlay, element: &Element, file: &KritzelFile) {
    match element {
        Element::Stroke(s) => stroke(o, s),
        Element::Shape(s) => {
            shape(o, s);
            // The value of an angle stands beside its mark, as on screen.
            if let Some(label) = crate::angle_shape::label_as_text(s) {
                text(o, &label);
            }
        }
        Element::Text(t) => text(o, t),
        Element::Image(i) => image(o, i, file),
        // Comments, charts and unknown elements stay only in the embedded notebook.
        _ => {}
    }
}

/// Dash pattern of a line, as on screen; empty for a solid one.
fn dash_op(kind: Option<i64>, width: f64) -> String {
    match kind.unwrap_or(0) & 15 {
        1 => format!(" [{} {}] 0 d", fmt(width * 6.), fmt(width * 3.)),
        2 => format!(" [0 {}] 0 d", fmt(width * 2.)),
        3 => format!(
            " [{} {} 0 {}] 0 d",
            fmt(width * 6.),
            fmt(width * 3.),
            fmt(width * 3.)
        ),
        _ => String::new(),
    }
}

fn stroke(o: &mut Overlay, s: &Stroke) {
    let (rgb, mut alpha) = argb(s.c);
    let marker = s.pen == "HIGHLIGHTER";
    if marker {
        alpha *= crate::marker::ALPHA as f64;
    }
    // Simplify more finely than on screen: printed, page points are large.
    const SCALE: f32 = 4.0;
    let points: Vec<Point> =
        s.p.as_chunks::<3>()
            .0
            .iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .map(|p| {
                Point::new(
                    p[0] as f32 * SCALE,
                    p[1] as f32 * SCALE,
                    (s.w as f32 * width_factor(&s.pen, p[2] as f32) / 2.0).max(0.15) * SCALE,
                )
            })
            .collect();
    if points.is_empty() || alpha <= 0.0 {
        return;
    }
    let line = if marker { points } else { centerline(&points) };
    let at = |p: &Point| {
        format!(
            "{} {}",
            fmt((p.x / SCALE) as f64),
            fmt((p.y / SCALE) as f64)
        )
    };
    o.content.push_str("q 1 J 1 j\n");
    set_alpha(o, alpha);
    color_op(o, rgb, "RG");
    // A dashed line has one width: a new one would start the pattern again.
    let dash = |width: f32| dash_op(s.d, f64::from(width));
    if marker || line.len() == 1 || !dash(1.0).is_empty() {
        let radii = line.iter().map(|p| p.radius);
        let radius = if marker {
            radii.fold(0.0, f32::max)
        } else {
            radii.sum::<f32>() / line.len() as f32
        };
        let width = radius * 2.0 / SCALE;
        let _ = write!(
            o.content,
            "{} w{} {} m",
            fmt(width as f64),
            dash(width),
            at(&line[0])
        );
        if line.len() == 1 {
            let _ = write!(o.content, " {} l", at(&line[0]));
        }
        for p in &line[1..] {
            let _ = write!(o.content, " {} l", at(p));
        }
        o.content.push_str(" S\nQ\n");
        return;
    }
    // Sections of equal width (rounded to 0.05 pt) as one path with round caps.
    let mut current: Option<f32> = None;
    for pair in line.windows(2) {
        let width = ((pair[0].radius + pair[1].radius) / SCALE * 20.0).round() / 20.0;
        let width = width.max(0.2);
        if current != Some(width) {
            if current.is_some() {
                o.content.push_str(" S\n");
            }
            let _ = write!(o.content, "{} w {} m", fmt(width as f64), at(&pair[0]));
            current = Some(width);
        }
        let _ = write!(o.content, " {} l", at(&pair[1]));
    }
    o.content.push_str(" S\nQ\n");
}

#[test]
fn signal_dash_styles_are_scoped_to_the_pdf_path() {
    let Some(Element::Shape(mut s)) =
        crate::shapes::shape_from_drag("LINE", (0., 0.), (100., 100.), "test", "BALLPOINT", -1, 2.)
    else {
        panic!()
    };
    s.k = crate::signal::KIND.into();
    for kind in 0..=3 {
        s.d = Some(kind);
        let mut out = Overlay::default();
        shape(&mut out, &s);
        assert_eq!(out.content.contains("] 0 d"), kind != 0);
        assert!(out.content.ends_with("Q\n"));
    }
    // The unit circle of a z-plane is a dashed stroke.
    let mut line = Stroke {
        id: "s".into(),
        pen: "BALLPOINT".into(),
        c: -1,
        w: 1.,
        p: vec![0., 0., 0.5, 30., 0., 0.5, 60., 0., 0.5],
        d: Some(1),
        extra: Default::default(),
    };
    let dashed = |line: &Stroke| {
        let mut out = Overlay::default();
        stroke(&mut out, line);
        out.content.contains("] 0 d")
    };
    assert!(dashed(&line));
    line.d = None;
    assert!(!dashed(&line));
}

fn shape(o: &mut Overlay, s: &Shape) {
    let (rgb, mut alpha) = argb(s.c);
    if s.pen == "HIGHLIGHTER" {
        alpha *= crate::marker::ALPHA as f64;
    }
    let operator = (s.pen != "HIGHLIGHTER")
        .then(|| crate::math_shapes::operator_outline(&s.k, &s.p))
        .flatten();
    if let Some(path) = operator {
        use crate::math_shapes::OperatorPath;
        o.content.push_str("q\n");
        set_alpha(o, alpha);
        color_op(o, rgb, "rg");
        for command in path {
            match command {
                OperatorPath::Move([x, y]) => {
                    let _ = writeln!(o.content, "{} {} m", fmt(x), fmt(y));
                }
                OperatorPath::Line([x, y]) => {
                    let _ = writeln!(o.content, "{} {} l", fmt(x), fmt(y));
                }
                OperatorPath::Cubic([ax, ay], [bx, by], [x, y]) => {
                    let _ = writeln!(
                        o.content,
                        "{} {} {} {} {} {} c",
                        fmt(ax),
                        fmt(ay),
                        fmt(bx),
                        fmt(by),
                        fmt(x),
                        fmt(y)
                    );
                }
                OperatorPath::Close => o.content.push_str("h\n"),
            }
        }
        o.content.push_str("f\nQ\n");
        return;
    }
    // A paint bucket fill: one area with its holes (even-odd), no outline.
    if let Some(rings) = crate::region_fill::rings_of(s) {
        if let Some((lines, color, line_width)) = crate::sketch::pattern_fill(s) {
            let (frgb, falpha) = argb(color);
            o.content.push_str("q 1 J 1 j\n");
            set_alpha(o, falpha);
            color_op(o, frgb, "RG");
            let _ = write!(o.content, "{} w", fmt(line_width));
            for line in lines.iter().filter(|l| l.len() >= 2) {
                for (i, p) in line.iter().enumerate() {
                    let _ = write!(
                        o.content,
                        " {} {} {}",
                        fmt(p[0]),
                        fmt(p[1]),
                        if i == 0 { "m" } else { "l" }
                    );
                }
                o.content.push_str(" S");
            }
            o.content.push_str("\nQ\n");
            return;
        }
        if let Some(fill) = s.f {
            let (frgb, falpha) = argb(fill);
            if falpha > 0.0 {
                o.content.push_str("q\n");
                set_alpha(o, falpha);
                color_op(o, frgb, "rg");
                for ring in &rings {
                    for (i, p) in ring.iter().enumerate() {
                        let _ = write!(
                            o.content,
                            "{} {} {} ",
                            fmt(p[0]),
                            fmt(p[1]),
                            if i == 0 { "m" } else { "l" }
                        );
                    }
                    o.content.push_str("h\n");
                }
                o.content.push_str("f*\nQ\n");
            }
        }
        return;
    }
    let width = (s.w * width_factor(&s.pen, 0.5) as f64).max(0.2);
    let paths = crate::geom::paths_of(s).unwrap_or_else(|| {
        vec![crate::geom::shape_outline_at_scale(s, 8.0)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| [p[0], p[1]])
            .collect()]
    });
    // Stretches taken away by the pixel eraser: the fill stays, the outline has gaps.
    let drawn = crate::geom::visible_paths(s).unwrap_or_else(|| paths.clone());
    // Hand-drawn shapes are written as drawn on screen (`sketch`); the fill keeps the clean outline.
    let drawn = crate::sketch::drawn_paths(s, drawn);
    let path_ops = |path: &[[f64; 2]]| {
        let mut ops = String::new();
        for (i, p) in path.iter().enumerate() {
            let _ = write!(
                ops,
                " {} {} {}",
                fmt(p[0]),
                fmt(p[1]),
                if i == 0 { "m" } else { "l" }
            );
        }
        ops
    };
    // Math symbols as typeset: filled areas, each on its own (so overlaps do not punch anything out).
    let math = (s.pen != "HIGHLIGHTER")
        .then(|| crate::math_shapes::glyph_at_scale(&s.k, &s.p, s.w, 8.0).map(|g| g.polygons()))
        .flatten();
    if let Some(fill) = math {
        if alpha > 0.0 {
            o.content.push_str("q\n");
            set_alpha(o, alpha);
            color_op(o, rgb, "rg");
            for poly in fill.iter().filter(|p| p.len() >= 3) {
                let _ = writeln!(o.content, "{} h f", path_ops(poly));
            }
            o.content.push_str("Q\n");
        }
        return;
    }
    o.content.push_str("q 1 J 1 j\n");
    // The filled area under a curve of a coordinate system.
    let (polygons, argb_fill) = crate::signal::drawn_fill(s);
    if !polygons.is_empty() {
        let (frgb, falpha) = argb(argb_fill);
        set_alpha(o, falpha);
        color_op(o, frgb, "rg");
        for poly in polygons.iter().filter(|p| p.len() >= 3) {
            let _ = writeln!(o.content, "{} h f", path_ops(poly));
        }
    }
    // A hand-drawn shape with a pattern fill: hatch lines instead of a filled area (`sketch`).
    let pattern = crate::sketch::pattern_fill(s);
    if let Some((lines, color, line_width)) = &pattern {
        let (frgb, falpha) = argb(*color);
        set_alpha(o, falpha);
        color_op(o, frgb, "RG");
        let _ = write!(o.content, "{} w", fmt(*line_width));
        for line in lines.iter().filter(|l| l.len() >= 2) {
            o.content.push_str(&path_ops(line));
            o.content.push_str(" S");
        }
        o.content.push('\n');
    }
    if let (Some(fill), Some(first), None) = (s.f, paths.first(), &pattern) {
        let closed = first.len() > 2
            && first
                .first()
                .zip(first.last())
                .is_some_and(|(a, b)| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01);
        let (frgb, falpha) = argb(fill);
        if closed && falpha > 0.0 {
            set_alpha(o, falpha);
            color_op(o, frgb, "rg");
            let _ = writeln!(o.content, "{} h f", path_ops(first));
        }
    }
    if alpha > 0.0 {
        set_alpha(o, alpha);
        color_op(o, rgb, "RG");
        let _ = write!(o.content, "{} w", fmt(width));
        if s.k == crate::signal::KIND {
            o.content.push_str(&dash_op(s.d, width));
        }
        for path in &drawn {
            if path.len() >= 2 {
                o.content.push_str(&path_ops(path));
                o.content.push_str(" S");
            }
        }
        o.content.push('\n');
    }
    o.content.push_str("Q\n");
}

fn text(o: &mut Overlay, t: &Text) {
    let format = TextFormat::read(t);
    // The app's own widths, so lines break as on screen.
    let layout = match &o.embedded {
        Some(f) => layout_text(t, &format, &**f.borrow().fonts()),
        None => layout_text(t, &format, &EstimateMeasure),
    };
    let (ox, oy) = (t.x + layout.pad, t.y + layout.pad);
    for line in &layout.lines {
        for frag in &line.frags {
            if frag.s.trim().is_empty() {
                continue;
            }
            let size = frag.font.size;
            let (x, base) = (ox + line.dx + frag.x, oy + line.base);
            if let Some(hl) = frag.style.hl {
                let (rgb, alpha) = argb(hl);
                o.content.push_str("q\n");
                set_alpha(o, alpha);
                color_op(o, rgb, "rg");
                let _ = writeln!(
                    o.content,
                    "{} {} {} {} re f\nQ",
                    fmt(x),
                    fmt(base - size * 0.92),
                    fmt(frag.w),
                    fmt(size * 1.15)
                );
            }
            let (rgb, alpha) = argb(frag.style.c.unwrap_or(t.c));
            if alpha <= 0.0 {
                continue;
            }
            o.content.push_str("q\n");
            set_alpha(o, alpha);
            color_op(o, rgb, "rg");
            text_line(o, &frag.font, (x, base), true, &frag.s);
            for (on, dy) in [(frag.style.u, size * 0.12), (frag.style.st, -size * 0.3)] {
                if on {
                    color_op(o, rgb, "RG");
                    let _ = writeln!(
                        o.content,
                        "{} w {} {} m {} {} l S",
                        fmt((size * 0.06).max(0.4)),
                        fmt(x),
                        fmt(base + dy),
                        fmt(x + frag.w),
                        fmt(base + dy)
                    );
                }
            }
            o.content.push_str("Q\n");
        }
    }
}

fn sans(size: f64) -> RunFont {
    RunFont {
        key: FontKey::Sans,
        size,
        bold: false,
        italic: false,
    }
}

/// One line of text, from its baseline at `x`, `y`, in the app's font or else in Helvetica. `flipped`: drawing surface
/// with y down (page content) instead of the PDF's default orientation (comment pages).
fn text_line(o: &mut Overlay, font: &RunFont, (x, y): (f64, f64), flipped: bool, s: &str) {
    let (shown, slant) = match &o.embedded {
        // The app has no italic fonts and slants the upright letters by a quarter.
        Some(fonts) => (
            fonts.borrow_mut().show(font, s, &mut o.faces),
            if font.italic { "0.25" } else { "0" },
        ),
        None => {
            let face = usize::from(font.bold) + 2 * usize::from(font.italic);
            o.fonts[face] = true;
            let shown = format!("/F{face} {} Tf {} Tj ", fmt(font.size), win_ansi(s));
            (shown, "0")
        }
    };
    let up = if flipped { -1 } else { 1 };
    let _ = writeln!(
        o.content,
        "BT 1 0 {slant} {up} {} {} Tm {shown}ET",
        fmt(x),
        fmt(y)
    );
}

/// Text as a PDF string in WinAnsi; unknown characters become `?`.
fn win_ansi(s: &str) -> String {
    let mut out = String::from("(");
    for c in s.chars() {
        let byte = match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
                continue;
            }
            ' '..='~' => {
                out.push(c);
                continue;
            }
            '€' => 0x80,
            '‚' => 0x82,
            'ƒ' => 0x83,
            '„' => 0x84,
            '…' => 0x85,
            '†' => 0x86,
            '‡' => 0x87,
            'ˆ' => 0x88,
            '‰' => 0x89,
            'Š' => 0x8A,
            '‹' => 0x8B,
            'Œ' => 0x8C,
            'Ž' => 0x8E,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            '˜' => 0x98,
            '™' => 0x99,
            'š' => 0x9A,
            '›' => 0x9B,
            'œ' => 0x9C,
            'ž' => 0x9E,
            'Ÿ' => 0x9F,
            '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '\t' => b' ',
            _ => b'?',
        };
        if byte < 0x80 {
            out.push(byte as char);
        } else {
            let _ = write!(out, "\\{byte:03o}");
        }
    }
    out.push(')');
    out
}

fn image(o: &mut Overlay, img: &Image, file: &KritzelFile) {
    let Some(bytes) = file.entry(&format!("images/{}", img.file)) else {
        return;
    };
    let Some(obj) = image_object(bytes) else {
        return;
    };
    let name = o.images.len();
    o.images.push(obj);
    // Unit square (image row 0 at the top) onto the corners top left, top right, bottom right, bottom left.
    let [tl, _, br, bl] = img.corners();
    let m = [
        br.0 - bl.0,
        br.1 - bl.1,
        tl.0 - bl.0,
        tl.1 - bl.1,
        bl.0,
        bl.1,
    ];
    o.content.push_str("q ");
    matrix(&mut o.content, m);
    let _ = writeln!(o.content, " cm /Im{name} Do Q");
}

fn image_object(bytes: &[u8]) -> Option<ImageObj> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let (w, h, components) = jpeg_size(bytes)?;
        let space = match components {
            1 => "/DeviceGray",
            3 => "/DeviceRGB",
            _ => return None,
        };
        return Some(ImageObj {
            dict: format!(
                "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace {space} \
                 /BitsPerComponent 8 /Filter /DCTDecode"
            ),
            data: bytes.to_vec(),
            mask: None,
        });
    }
    if !bytes.starts_with(b"\x89PNG") {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let (color, alpha): (Vec<u8>, Option<Vec<u8>>) = match info.color_type {
        png::ColorType::Rgb => (buf[..info.buffer_size()].to_vec(), None),
        png::ColorType::Rgba => {
            let px = buf[..info.buffer_size()].as_chunks::<4>().0.iter();
            let rgb = px.clone().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let a = px.map(|p| p[3]).collect();
            (rgb, Some(a))
        }
        png::ColorType::Grayscale => (
            buf[..info.buffer_size()]
                .iter()
                .flat_map(|g| [*g; 3])
                .collect(),
            None,
        ),
        png::ColorType::GrayscaleAlpha => {
            let px = buf[..info.buffer_size()].as_chunks::<2>().0.iter();
            let rgb = px.clone().flat_map(|p| [p[0]; 3]).collect();
            let a = px.map(|p| p[1]).collect();
            (rgb, Some(a))
        }
        png::ColorType::Indexed => return None,
    };
    let alpha = alpha.filter(|a| a.iter().any(|v| *v != 255));
    Some(ImageObj {
        dict: format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /FlateDecode"
        ),
        data: deflate(&color),
        mask: alpha.map(|a| {
            (
                format!(
                    "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray \
                     /BitsPerComponent 8 /Filter /FlateDecode"
                ),
                deflate(&a),
            )
        }),
    })
}

/// Width, height and color channels from the SOF segment of a JPEG file.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32, u8)> {
    let mut i = 2;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            return None;
        }
        let marker = bytes[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let s = bytes.get(i + 4..i + 10)?;
            let h = u16::from_be_bytes([s[1], s[2]]) as u32;
            let w = u16::from_be_bytes([s[3], s[4]]) as u32;
            return (w > 0 && h > 0).then_some((w, h, s[5]));
        }
        i += 2 + len;
    }
    None
}

// ------------------------------------------------------------------------------------------------ PDF-Syntax

fn is_ws(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn skip_ws(d: &[u8], mut i: usize) -> usize {
    while i < d.len() {
        if is_ws(d[i]) {
            i += 1;
        } else if d[i] == b'%' {
            while i < d.len() && d[i] != b'\n' && d[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    i
}

/// End of the object that starts at `i`.
fn skip_object(d: &[u8], i: usize) -> Option<usize> {
    let rest = d.get(i..)?;
    if rest.starts_with(b"<<") {
        let mut j = i + 2;
        loop {
            j = skip_ws(d, j);
            if d.get(j..)?.starts_with(b">>") {
                return Some(j + 2);
            }
            j = skip_object(d, j)?;
        }
    }
    match *rest.first()? {
        b'<' => Some(i + find(rest, b">")? + 1),
        b'[' => {
            let mut j = i + 1;
            loop {
                j = skip_ws(d, j);
                if *d.get(j)? == b']' {
                    return Some(j + 1);
                }
                j = skip_object(d, j)?;
            }
        }
        b'(' => {
            let (mut depth, mut j) = (1, i + 1);
            while depth > 0 {
                match *d.get(j)? {
                    b'\\' => j += 1,
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            Some(j)
        }
        b'{' | b'}' => Some(i + 1),
        b'/' => {
            let mut j = i + 1;
            while j < d.len() && !is_ws(d[j]) && !is_delim(d[j]) {
                j += 1;
            }
            Some(j)
        }
        _ => {
            let mut j = i;
            while j < d.len() && !is_ws(d[j]) && !is_delim(d[j]) {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// End of `N G obj` if an object starts at `at`.
fn object_header(d: &[u8], at: usize) -> Option<usize> {
    let n = skip_object(d, at).filter(|&e| is_int(&d[at..e]))?;
    let g_at = skip_ws(d, n);
    let g = skip_object(d, g_at).filter(|&e| is_int(&d[g_at..e]))?;
    let o = skip_ws(d, g);
    d.get(o..)?.starts_with(b"obj").then_some(o + 3)
}

fn is_int(token: &[u8]) -> bool {
    !token.is_empty() && token.iter().all(u8::is_ascii_digit)
}

/// Key and value ranges of a dictionary.
type Entries = Vec<(Range<usize>, Range<usize>)>;

/// Entries (key, value) of a dictionary that starts at `at` with `<<`, and the end after `>>`.
fn dict_entries(d: &[u8], at: usize) -> Option<(Entries, usize)> {
    if !d.get(at..)?.starts_with(b"<<") {
        return None;
    }
    let mut entries = Vec::new();
    let mut i = at + 2;
    loop {
        i = skip_ws(d, i);
        if d.get(i..)?.starts_with(b">>") {
            return Some((entries, i + 2));
        }
        if d[i] != b'/' {
            return None;
        }
        let key_end = skip_object(d, i)?;
        let value = skip_ws(d, key_end);
        let mut end = skip_object(d, value)?;
        // Reference `N G R` as one value.
        if is_int(&d[value..end]) {
            let g = skip_ws(d, end);
            if let Some(g_end) = skip_object(d, g).filter(|&e| is_int(&d[g..e])) {
                let r = skip_ws(d, g_end);
                if d.get(r) == Some(&b'R') && d.get(r + 1).is_none_or(|b| is_ws(*b) || is_delim(*b))
                {
                    end = r + 1;
                }
            }
        }
        entries.push((i..key_end, value..end));
        i = end;
    }
}

/// Dictionary without the entry `drop`, but with `add` instead (raw, e.g. ` /Annots [..]`).
fn rewrite_dict(d: &[u8], drop: &[u8], add: &[u8]) -> Option<Vec<u8>> {
    let at = skip_ws(d, 0);
    let (entries, _) = dict_entries(d, at)?;
    let mut out = b"<<".to_vec();
    for (key, value) in entries {
        if &d[key.start + 1..key.end] == drop {
            continue;
        }
        out.push(b' ');
        out.extend_from_slice(&d[key]);
        out.push(b' ');
        out.extend_from_slice(&d[value]);
    }
    out.extend_from_slice(add);
    out.extend_from_slice(b" >>");
    Some(out)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

#[cfg(test)]
#[path = "pdf_overlay_tests.rs"]
mod tests;
