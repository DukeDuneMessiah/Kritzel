//! OneNote import (user request, 2026-11-16): `.one` sections of OneNote 2016/365 (desktop format
//! [MS-ONESTORE] and OneDrive format) become Kritzel notebooks whose content is editable as if drawn in Kritzel.
//!
//! Procedure in two steps so the rules stay testable without a real `.one` file:
//!
//! 1. [`read`] (feature `onenote`, library `onenote_parser`, MPL-2.0, only as a dependency) reads a section into
//!    this module's small intermediate model ([`Section`], [`OnePage`], [`Item`]).
//! 2. [`build_page`] turns a page into an endless notebook in OneNote mode (`endlessCanvasMode: oneNote`), just as
//!    OneNote shows a page as an unbounded surface:
//!    - Ink → ordinary strokes (`BALLPOINT`, uniform like OneNote pens; highlighter → `HIGHLIGHTER`), color
//!      and width taken over. OneNote does not store pressure in the file (only X/Y), hence 0.5.
//!    - PDF printouts (OneNote "Als Ausdruck einfügen", insert as printout) → images with `src`/`idx` pointing to the
//!      embedded original PDF under `sources/`, like [`crate::assets::place_pdf_images`]. With the feature `pdf` they
//!      are redrawn sharply from the original PDF (OneNote only stores 96 dpi). Background printouts are locked (`lk`)
//!      so nothing gets moved while writing.
//!    - Text boxes → formatted text boxes (`rt`) with bold/italic/…, color, size, highlight, lists and links.
//!    - Embedded Excel tables (`.xlsx`, `.csv`) → linked tables ([`crate::linked_table`]); if the workbook contains a
//!      chart, it is placed next to it as a Kritzel chart ([`crate::chart`]). Excel's preview image (EMF) is dropped.
//!    - OneNote tables → linked CSV tables. Other attachments are stored under `attachments/` in the notebook and
//!      noted on the page as a text box "Anhang: …" (attachment).
//!
//! Measures: OneNote measures positions in half inches, ink in 0.01 mm. Kritzel computes in page points (1/72 inch).
use crate::{
    chart::{self, ChartLink},
    linked_table::{self, Grid, Rendered, Table},
    model::{DocMeta, Element, Extra, Image, Stroke, Text},
    text::{Run, RunStyle, TextFormat},
    KritzelFile,
};
use serde_json::Value;

#[cfg(feature = "onenote")]
pub mod read;
mod xlsx_chart;
#[cfg(any(test, feature = "test-data"))]
pub use xlsx_chart::sample_with_chart;
pub use xlsx_chart::spreadsheet_charts;

/// Half an inch in page points (positions and sizes in OneNote).
pub const HALF_INCH: f64 = 36.0;
/// One ink unit (0.01 mm) in page points.
pub const INK_UNIT: f64 = 72.0 / 2540.0;
/// Font size when OneNote gives none (Calibri 11).
pub const DEFAULT_FONT_SIZE: f64 = 11.0;
const BLACK: i64 = 0xFF00_0000u32 as i32 as i64;

/// A read section (`.one` file).
#[derive(Clone, Debug, Default)]
pub struct Section {
    pub name: String,
    pub pages: Vec<OnePage>,
    /// Notices from the reader (damaged parts that were skipped).
    pub warnings: Vec<String>,
}

/// A OneNote page.
#[derive(Clone, Debug, Default)]
pub struct OnePage {
    pub title: String,
    /// Indentation in the page list (1 = page, 2 = subpage …).
    pub level: i32,
    /// Zeitpunkte in ms seit 1970.
    pub created: i64,
    pub modified: i64,
    pub items: Vec<Item>,
    /// Embedded files by name (original PDFs of the printouts, Excel workbooks, attachments).
    pub files: Vec<(String, Vec<u8>)>,
    /// What the reader could not take over (kind → count), for the summary.
    pub skipped: Vec<(String, usize)>,
}

impl OnePage {
    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.files
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, d)| d.as_slice())
    }

    pub fn skip(&mut self, what: &str) {
        match self.skipped.iter_mut().find(|(w, _)| w == what) {
            Some((_, n)) => *n += 1,
            None => self.skipped.push((what.into(), 1)),
        }
    }
}

/// Content of a page, positions in page points.
#[derive(Clone, Debug)]
pub enum Item {
    Ink(InkStroke),
    Picture(Picture),
    Text(TextBox),
    Table(TableBox),
    /// Embedded Excel or CSV file (data in [`OnePage::files`]).
    Spreadsheet {
        x: f64,
        y: f64,
        name: String,
    },
    /// Other attachment (data in [`OnePage::files`]).
    File {
        x: f64,
        y: f64,
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct InkStroke {
    pub points: Vec<(f64, f64)>,
    /// Strichbreite in Seitenpunkten.
    pub width: f64,
    /// Color as 0xRRGGBB.
    pub color: u32,
    pub highlighter: bool,
}

#[derive(Clone, Debug)]
pub struct Picture {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Image data (PNG/JPEG; [`build_page`] discards other formats with a notice).
    pub data: Vec<u8>,
    /// Set as page background (OneNote "Bild als Hintergrund festlegen", set picture as background; printouts).
    pub background: bool,
    /// Printout of a PDF: file name of the original PDF and page (from 0).
    pub printout: Option<(String, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct TextBox {
    pub x: f64,
    pub y: f64,
    /// Width of the box in page points (line wrapping); `None` = as wide as the longest line.
    pub w: Option<f64>,
    pub paragraphs: Vec<Paragraph>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paragraph {
    pub runs: Vec<TextRun>,
    /// List level (0 = no indentation).
    pub level: usize,
    pub list: Option<ListMark>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ListMark {
    Bullet,
    Number,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// 0xRRGGBB
    pub color: Option<u32>,
    pub highlight: Option<u32>,
    /// Points.
    pub size: Option<f64>,
    pub href: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct TableBox {
    pub x: f64,
    pub y: f64,
    pub rows: Vec<Vec<String>>,
}

/// Drawn table or chart: PNG, pixels, size in points (like `editor::table::rasterize`).
pub type Drawn = (Vec<u8>, (u32, u32), (f64, f64));

/// Settings and services of the host for [`build_page`].
pub struct BuildOptions<'a> {
    /// ID of the new notebook (valid archive ID).
    pub id: String,
    /// Title of the notebook.
    pub title: String,
    /// Folder in the library.
    pub folder: String,
    /// Draws tables and charts (SVG from the core → PNG). The core has no SVG rasterizer.
    pub draw: &'a dyn Fn(Rendered) -> Result<Drawn, String>,
    /// Redraws PDF printouts sharply from the original PDF (only with feature `pdf`, otherwise the OneNote image).
    pub sharp_pdf: bool,
    /// Progress while redrawing: (finished pages, all pages).
    pub progress: &'a dyn Fn(usize, usize),
}

/// What ended up in a notebook, for the summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub strokes: usize,
    /// Shapes (lines, rectangles, ellipses); the Goodnotes import counts them, OneNote has none.
    pub shapes: usize,
    pub pdf_pages: usize,
    pub pictures: usize,
    pub texts: usize,
    pub links: usize,
    pub tables: usize,
    pub charts: usize,
    pub attachments: usize,
    /// Not taken over (kind → count).
    pub skipped: Vec<(String, usize)>,
}

impl Stats {
    pub fn add(&mut self, other: &Stats) {
        self.strokes += other.strokes;
        self.shapes += other.shapes;
        self.pdf_pages += other.pdf_pages;
        self.pictures += other.pictures;
        self.texts += other.texts;
        self.links += other.links;
        self.tables += other.tables;
        self.charts += other.charts;
        self.attachments += other.attachments;
        for (what, n) in &other.skipped {
            self.skip_n(what, *n);
        }
    }

    fn skip_n(&mut self, what: &str, n: usize) {
        match self.skipped.iter_mut().find(|(w, _)| w == what) {
            Some((_, m)) => *m += n,
            None => self.skipped.push((what.into(), n)),
        }
    }

    /// One line for the notice after the import, only with the kinds that occur.
    pub fn summary(&self) -> String {
        let parts: Vec<String> = [
            (self.strokes, "Strich", "Striche"),
            (self.shapes, "Form", "Formen"),
            (self.pdf_pages, "PDF-Seite", "PDF-Seiten"),
            (self.pictures, "Bild", "Bilder"),
            (self.texts, "Textfeld", "Textfelder"),
            (self.links, "Link", "Links"),
            (self.tables, "Tabelle", "Tabellen"),
            (self.charts, "Diagramm", "Diagramme"),
            (self.attachments, "Anhang", "Anhänge"),
        ]
        .iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if *n == 1 { one } else { many }))
        .collect();
        let mut out = if parts.is_empty() {
            "leer".to_string()
        } else {
            parts.join(", ")
        };
        if !self.skipped.is_empty() {
            let skipped: Vec<String> = self
                .skipped
                .iter()
                .map(|(w, n)| format!("{n} × {w}"))
                .collect();
            out.push_str(&format!("; nicht übernommen: {}", skipped.join(", ")));
        }
        out
    }
}

/// Finished notebook of a OneNote page.
pub struct Built {
    pub file: KritzelFile,
    pub stats: Stats,
}

/// ARGB (signed as in Kritzel) from 0xRRGGBB.
fn argb(rgb: u32) -> i64 {
    (0xFF00_0000 | (rgb & 0xFF_FFFF)) as i32 as i64
}

fn finite(v: f64) -> bool {
    v.is_finite() && v.abs() < 1.0e7
}

/// Image format from the first bytes; only PNG and JPEG can be shown by every Kritzel app.
pub fn picture_kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else {
        None
    }
}

/// Name of the format for the "nicht übernommen" (not taken over) notice.
pub fn picture_format_name(data: &[u8]) -> &'static str {
    if data.len() > 44 && &data[40..44] == b" EMF" {
        "EMF-Bild"
    } else if data.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) || data.starts_with(&[1, 0, 9, 0]) {
        "WMF-Bild"
    } else if data.starts_with(b"GIF8") {
        "GIF-Bild"
    } else if data.starts_with(b"BM") {
        "BMP-Bild"
    } else if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        "TIFF-Bild"
    } else {
        "Bild in unbekanntem Format"
    }
}

/// Pixel size of a PNG or JPEG from the file header.
pub fn picture_pixels(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(b"\x89PNG") && data.len() >= 24 {
        let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
        return (w > 0 && h > 0).then_some((w, h));
    }
    if data.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = data[i + 1];
            let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
            // SOF0–SOF15 except DHT/JPG/DAC carry the size.
            if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
                let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
                return (w > 0 && h > 0).then_some((w, h));
            }
            i += 2 + len;
        }
    }
    None
}

/// Kritzel name of a file from OneNote: only characters that work everywhere in archive paths.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_string();
    if cleaned.is_empty() {
        "Anhang".into()
    } else {
        cleaned
    }
}

/// Text of a paragraph with list markers according to the Kritzel rules (three spaces per level, marker, space).
fn paragraph_prefix(p: &Paragraph, number: usize) -> String {
    let indent = "   ".repeat(p.level.min(8));
    match p.list {
        Some(ListMark::Bullet) => {
            let mark = ["•", "◦", "▪"][p.level % 3];
            format!("{indent}{mark} ")
        }
        Some(ListMark::Number) => format!("{indent}{number}. "),
        None => indent,
    }
}

/// Web address of a OneNote link. Kritzel only opens http, https and mailto; links to files or other
/// OneNote pages (`file:`, `onenote:`) stay as text without a link (the reader counts them under "not taken over").
pub fn web_link(target: &str) -> Option<String> {
    let t = target.trim();
    let lower = t.to_ascii_lowercase();
    let web = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:");
    if web {
        crate::text::command::normalize_link(t)
    } else {
        None
    }
}

/// Most frequent font size of the runs (weighted by length), otherwise Calibri 11.
fn field_size(paragraphs: &[Paragraph]) -> f64 {
    let mut sizes: Vec<(f64, usize)> = Vec::new();
    for run in paragraphs.iter().flat_map(|p| &p.runs) {
        let size = run.size.unwrap_or(DEFAULT_FONT_SIZE);
        let n = run.text.chars().count();
        match sizes.iter_mut().find(|(s, _)| (*s - size).abs() < 0.01) {
            Some((_, m)) => *m += n,
            None => sizes.push((size, n)),
        }
    }
    sizes
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map_or(DEFAULT_FONT_SIZE, |(s, _)| s)
}

/// Text box from OneNote paragraphs. `None` if no visible text remains.
pub fn text_element(id: String, tb: &TextBox, links: &mut usize) -> Option<Text> {
    if tb
        .paragraphs
        .iter()
        .all(|p| p.runs.iter().all(|r| r.text.trim().is_empty()))
    {
        return None;
    }
    if !finite(tb.x) || !finite(tb.y) {
        return None;
    }
    let size = field_size(&tb.paragraphs);
    let mut runs: Vec<Run> = Vec::new();
    let mut number = 0;
    for (i, p) in tb.paragraphs.iter().enumerate() {
        if i > 0 {
            runs.push(Run::plain("\n"));
        }
        number = match p.list {
            Some(ListMark::Number) => number + 1,
            _ => 0,
        };
        let prefix = paragraph_prefix(p, number);
        if !prefix.is_empty() {
            runs.push(Run::plain(prefix));
        }
        for r in &p.runs {
            let text: String = r
                .text
                .chars()
                .map(|c| match c {
                    '\u{000B}' | '\r' | '\n' => '\n',
                    c if (c as u32) < 0x20 && c != '\t' => ' ',
                    c => c,
                })
                .collect();
            if text.is_empty() {
                continue;
            }
            let href = r.href.as_deref().and_then(web_link);
            if href.is_some() {
                *links += 1;
            }
            runs.push(Run {
                s: text,
                style: RunStyle {
                    b: r.bold,
                    i: r.italic,
                    u: r.underline,
                    st: r.strike,
                    c: r.color.filter(|&c| c != 0).map(argb),
                    sz: r.size.filter(|s| (s - size).abs() > 0.01 && *s > 0.0),
                    f: None,
                    hl: r.highlight.map(argb),
                    href,
                },
            });
        }
    }
    let mut t = Text {
        id,
        text: String::new(),
        x: tb.x,
        y: tb.y,
        size,
        c: BLACK,
        extra: Extra::new(),
    };
    TextFormat {
        runs,
        has_runs: true,
        width: tb.w.filter(|w| finite(*w) && *w > 8.0),
        ..Default::default()
    }
    .write(&mut t);
    (!t.text.trim().is_empty()).then_some(t)
}

/// Longest distance between two points that the import leaves without intermediate points (page points).
const STRAIGHT_GAP: f64 = 2.0;

/// OneNote stores rectangles, lines and frames as ink with few corner points (a rectangle = 5 points) and
/// connects them straight. Kritzel's stroke rendering instead lays soft arcs through the midpoints between the points
/// (`ink_geometry`); with 5 points the rectangle would become an oval. Therefore long segments get straight
/// intermediate points at most 2 pt apart: lines stay straight, corners sharp. Dense handwriting does not
/// change.
fn keep_straight(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len() + 16);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        out.push(a);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len > STRAIGHT_GAP {
            // At most 2000 intermediate points per segment (a line over 4000 pt thus stays affordable).
            let steps = ((len / STRAIGHT_GAP).ceil() as usize).min(2000);
            for s in 1..steps {
                let t = s as f64 / steps as f64;
                out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
        }
    }
    out.push(points[points.len() - 1]);
    out
}

/// Stroke from OneNote ink. `None` without valid points.
pub fn stroke_element(id: String, ink: &InkStroke) -> Option<Stroke> {
    let mut clean: Vec<(f64, f64)> = Vec::with_capacity(ink.points.len());
    for &(x, y) in &ink.points {
        if finite(x) && finite(y) && clean.last() != Some(&(x, y)) {
            clean.push((x, y));
        }
    }
    let mut p = Vec::with_capacity(clean.len() * 3);
    for (x, y) in keep_straight(&clean) {
        p.extend_from_slice(&[round2(x), round2(y), 0.5]);
    }
    if p.is_empty() {
        return None;
    }
    if p.len() == 3 {
        // A single point (tap): as a short stroke so it stays visible and selectable.
        p.extend_from_slice(&[p[0] + 0.01, p[1], 0.5]);
    }
    let width = if ink.width.is_finite() && ink.width > 0.0 {
        ink.width
    } else {
        25.0 * INK_UNIT
    };
    Some(Stroke {
        id,
        pen: if ink.highlighter {
            "HIGHLIGHTER"
        } else {
            "BALLPOINT"
        }
        .into(),
        c: argb(ink.color),
        w: round2(width.clamp(0.3, 60.0)),
        p,
        d: None,
        extra: Extra::new(),
    })
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Grid of a OneNote table for [`linked_table`].
struct Rows<'a>(&'a [Vec<String>], usize);
impl Grid for Rows<'_> {
    fn cell(&self, row: usize, col: usize) -> &str {
        self.0
            .get(row)
            .and_then(|r| r.get(col))
            .map_or("", String::as_str)
    }
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn columns(&self) -> usize {
        self.1
    }
}

/// CSV (UTF-8, comma, CRLF like Excel) from cells.
pub fn rows_to_csv(rows: &[Vec<String>]) -> Vec<u8> {
    let mut out = String::new();
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .map(|c| {
                if c.contains([',', '"', '\n', '\r']) {
                    format!("\"{}\"", c.replace('"', "\"\""))
                } else {
                    c.clone()
                }
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// Running IDs for the elements of a notebook.
struct Ids(usize);
impl Ids {
    fn next(&mut self, prefix: &str) -> String {
        self.0 += 1;
        format!("{prefix}{}", self.0)
    }
}

/// Puts an image into the notebook (file under `images/`).
#[allow(clippy::too_many_arguments)]
fn push_image(
    file: &mut KritzelFile,
    elements: &mut Vec<Element>,
    id: String,
    ext: &str,
    data: Vec<u8>,
    bounds: (f64, f64, f64, f64),
    extra: Extra,
    locked: bool,
) {
    let name = format!("{id}.{ext}");
    file.set_entry(&format!("images/{name}"), data);
    elements.push(Element::Image(Image {
        id,
        file: name,
        x: round2(bounds.0),
        y: round2(bounds.1),
        w: round2(bounds.2),
        h: round2(bounds.3),
        lk: locked.then_some(true),
        extra,
    }));
}

/// Inserts a linked table (embedded copy) and its charts at `at`. Returns (tables, charts).
fn push_spreadsheet(
    file: &mut KritzelFile,
    elements: &mut Vec<Element>,
    ids: &mut Ids,
    opts: &BuildOptions,
    name: &str,
    data: &[u8],
    at: (f64, f64),
) -> Result<(usize, usize), String> {
    let kind = linked_table::kind_for(name);
    let table = Table::parse(kind, data, None)?;
    let (png, _, size) = (opts.draw)(linked_table::render_svg(&table, "Inter"))?;
    let id = ids.next("tbl");
    let src = format!("tables/{id}.{kind}");
    let link = linked_table::TableLink {
        src: src.clone(),
        path: None,
        rel: None,
        kind: kind.into(),
        sheet: table.sheet().map(Into::into),
        w: size.0,
    };
    let mut extra = Extra::new();
    extra.insert(
        "table".into(),
        serde_json::to_value(link).map_err(|e| e.to_string())?,
    );
    extra.insert("oneNote".into(), Value::from(name));
    file.set_entry(&src, data.to_vec());
    push_image(
        file,
        elements,
        id.clone(),
        "png",
        png,
        (at.0, at.1, size.0, size.1),
        extra,
        false,
    );
    let mut charts = 0;
    if kind == "xlsx" {
        let mut x = at.0 + size.0 + 18.0;
        for (chart_kind, range) in spreadsheet_charts(data, table.sheet()) {
            let Ok(cd) = chart::data(&table, range) else {
                continue;
            };
            let Ok((png, _, csize)) = (opts.draw)(chart::render_svg(&cd, chart_kind, "Inter"))
            else {
                continue;
            };
            let cid = ids.next("chart");
            let link = ChartLink {
                table: id.clone(),
                range,
                kind: chart_kind,
                w: csize.0,
            };
            let mut extra = Extra::new();
            extra.insert(
                "chart".into(),
                serde_json::to_value(link).map_err(|e| e.to_string())?,
            );
            push_image(
                file,
                elements,
                cid,
                "png",
                png,
                (x, at.1, csize.0, csize.1),
                extra,
                false,
            );
            x += csize.0 + 18.0;
            charts += 1;
        }
    }
    Ok((1, charts))
}

/// ID of a source PDF in the notebook (`sources/<id>.pdf`).
fn source_id(index: usize) -> String {
    format!("one{}", index + 1)
}

/// A OneNote page as a new endless notebook in OneNote mode.
pub fn build_page(page: &OnePage, now: i64, opts: &BuildOptions) -> Result<Built, String> {
    build_pages(std::slice::from_ref(page), now, opts, &|| false)?
        .ok_or_else(|| "Import abgebrochen.".into())
}

/// Import a section as one notebook with a separate endless canvas for each source page.
/// Cancellation between pages leaves no partial notebook to save.
pub fn build_section(
    section: &Section,
    now: i64,
    opts: &BuildOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Built>, String> {
    build_pages(&section.pages, now, opts, cancelled)
}

fn build_pages(
    pages: &[OnePage],
    now: i64,
    opts: &BuildOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Built>, String> {
    if !crate::model::valid_archive_id(&opts.id) {
        return Err("Ungültige Heftkennung.".into());
    }
    if pages.is_empty() {
        return Err("Der OneNote-Abschnitt enthält keine Seiten.".into());
    }
    let created = pages
        .iter()
        .filter_map(|page| (page.created > 0).then_some(page.created))
        .min()
        .unwrap_or(now);
    let mut extra = Extra::new();
    extra.insert("version".into(), 1.into());
    extra.insert("endlessCanvasMode".into(), "oneNote".into());
    extra.insert("importedFrom".into(), "onenote".into());
    let mut file = KritzelFile::new(DocMeta {
        id: opts.id.clone(),
        title: opts.title.clone(),
        folder: opts.folder.clone(),
        created,
        modified: now,
        sources: vec![],
        pages: vec![],
        extra,
    });
    let mut endless = crate::endless::EndlessData::default();
    let mut ids = Ids(0);
    let mut stats = Stats::default();
    for (index, page) in pages.iter().enumerate() {
        if cancelled() {
            return Ok(None);
        }
        let id = format!("p{}", index + 1);
        let mut page_ref = crate::endless::new_page(id.clone());
        page_ref.tpl = "BLANK".into();
        page_ref.set_title(&page.title);
        let depth = page.level.saturating_sub(1).max(0);
        if depth > 0 {
            page_ref
                .extra
                .insert("navigationDepth".into(), depth.into());
        }
        endless.set_config(
            &id,
            crate::endless::Config {
                bg: "BLANK".into(),
                ..Default::default()
            },
        )?;
        let (content, page_stats) = build_content(&mut file, page, &mut ids, opts)?;
        file.pages.insert(id, content);
        file.meta.pages.push(page_ref);
        stats.add(&page_stats);
    }
    if cancelled() {
        return Ok(None);
    }
    file.set_entry("endless.json", endless.write()?);
    Ok(Some(Built { file, stats }))
}

fn build_content(
    file: &mut KritzelFile,
    page: &OnePage,
    ids: &mut Ids,
    opts: &BuildOptions,
) -> Result<(crate::model::Page, Stats), String> {
    let mut stats = Stats {
        skipped: page.skipped.clone(),
        ..Default::default()
    };
    let mut elements: Vec<Element> = Vec::new();

    // Original PDFs that printouts point to: store them once under `sources/`.
    let mut sources: Vec<(String, String)> = Vec::new(); // (file name, ID)
    for item in &page.items {
        let Item::Picture(Picture {
            printout: Some((pdf, _)),
            ..
        }) = item
        else {
            continue;
        };
        if sources.iter().any(|(n, _)| n.eq_ignore_ascii_case(pdf)) {
            continue;
        }
        if let Some(data) = page.file(pdf).filter(|d| d.starts_with(b"%PDF-")) {
            let id = source_id(file.meta.sources.len());
            file.set_entry(&format!("sources/{id}.pdf"), data.to_vec());
            file.meta.sources.push(id.clone());
            sources.push((pdf.clone(), id));
        }
    }
    // Printouts with a source: (index in `page.items`, source, page).
    let printouts: Vec<(usize, usize, usize)> = page
        .items
        .iter()
        .enumerate()
        .filter_map(|(n, item)| match item {
            Item::Picture(Picture {
                printout: Some((pdf, idx)),
                ..
            }) => sources
                .iter()
                .position(|(s, _)| s.eq_ignore_ascii_case(pdf))
                .map(|i| (n, i, *idx)),
            _ => None,
        })
        .collect();
    #[cfg(feature = "pdf")]
    let sharp = if opts.sharp_pdf {
        let pdfs: Vec<std::sync::Arc<Vec<u8>>> = sources
            .iter()
            .map(|(n, _)| std::sync::Arc::new(page.file(n).unwrap_or_default().to_vec()))
            .collect();
        render_printouts(&pdfs, &printouts, opts.progress)
    } else {
        std::collections::HashMap::new()
    };
    #[cfg(not(feature = "pdf"))]
    let sharp: std::collections::HashMap<usize, Vec<u8>> = std::collections::HashMap::new();

    // Backgrounds first so ink and text lie on top (order = drawing order).
    let mut order: Vec<(usize, &Item)> = page.items.iter().enumerate().collect();
    order.sort_by_key(|(_, i)| match i {
        Item::Picture(p) if p.background => 0,
        Item::Picture(_) | Item::Table(_) | Item::Spreadsheet { .. } | Item::File { .. } => 1,
        Item::Text(_) => 2,
        Item::Ink(_) => 3,
    });

    for (n, item) in order {
        match item {
            Item::Ink(ink) => {
                if let Some(s) = stroke_element(ids.next("s"), ink) {
                    elements.push(Element::Stroke(s));
                    stats.strokes += 1;
                }
            }
            Item::Picture(pic) => {
                if ![pic.x, pic.y, pic.w, pic.h].into_iter().all(finite)
                    || pic.w <= 0.0
                    || pic.h <= 0.0
                {
                    stats.skip_n("Bild ohne gültige Grösse", 1);
                    continue;
                }
                let source = printouts
                    .iter()
                    .find(|(m, _, _)| *m == n)
                    .map(|&(_, i, idx)| (i, idx));
                let data = sharp.get(&n).cloned().unwrap_or_else(|| pic.data.clone());
                let mut extra = Extra::new();
                if let Some((i, idx)) = source {
                    extra.insert("src".into(), sources[i].1.clone().into());
                    extra.insert("idx".into(), idx.into());
                }
                let Some(ext) = picture_kind(&data) else {
                    stats.skip_n(picture_format_name(&data), 1);
                    continue;
                };
                if source.is_some() || pic.printout.is_some() {
                    stats.pdf_pages += 1;
                } else {
                    stats.pictures += 1;
                }
                let id = ids.next(if source.is_some() { "pdf" } else { "img" });
                push_image(
                    file,
                    &mut elements,
                    id,
                    ext,
                    data,
                    (pic.x, pic.y, pic.w, pic.h),
                    extra,
                    pic.background,
                );
            }
            Item::Text(tb) => {
                if let Some(t) = text_element(ids.next("x"), tb, &mut stats.links) {
                    elements.push(Element::Text(t));
                    stats.texts += 1;
                }
            }
            Item::Table(tb) => {
                let cols = tb.rows.iter().map(Vec::len).max().unwrap_or(0);
                if tb.rows.is_empty() || cols == 0 {
                    continue;
                }
                let data = rows_to_csv(&tb.rows);
                let grid = Rows(&tb.rows, cols);
                let drawn = (opts.draw)(linked_table::render_svg(&grid, "Inter"));
                match drawn.and_then(|(png, _, size)| {
                    let id = ids.next("tbl");
                    let src = format!("tables/{id}.csv");
                    let link = linked_table::TableLink {
                        src: src.clone(),
                        path: None,
                        rel: None,
                        kind: "csv".into(),
                        sheet: None,
                        w: size.0,
                    };
                    let mut extra = Extra::new();
                    extra.insert(
                        "table".into(),
                        serde_json::to_value(link).map_err(|e| e.to_string())?,
                    );
                    file.set_entry(&src, data);
                    push_image(
                        file,
                        &mut elements,
                        id,
                        "png",
                        png,
                        (tb.x, tb.y, size.0, size.1),
                        extra,
                        false,
                    );
                    Ok(())
                }) {
                    Ok(()) => stats.tables += 1,
                    Err(_) => stats.skip_n("Tabelle", 1),
                }
            }
            Item::Spreadsheet { x, y, name } => {
                let Some(data) = page.file(name) else {
                    stats.skip_n("Excel-Datei ohne Daten", 1);
                    continue;
                };
                match push_spreadsheet(file, &mut elements, ids, opts, name, data, (*x, *y)) {
                    Ok((t, c)) => {
                        stats.tables += t;
                        stats.charts += c;
                    }
                    Err(_) => {
                        // Unreadable: keep it at least as an attachment.
                        push_attachment(file, &mut elements, ids, name, data, (*x, *y));
                        stats.attachments += 1;
                    }
                }
            }
            Item::File { x, y, name } => {
                // The original PDF of the printouts is already under `sources/`: only note it, do not store it twice.
                if let Some((_, id)) = sources.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                    attachment_label(
                        &mut elements,
                        ids,
                        name,
                        format!("sources/{id}.pdf"),
                        (*x, *y),
                    );
                    stats.attachments += 1;
                    continue;
                }
                let Some(data) = page.file(name) else {
                    stats.skip_n("Anhang ohne Daten", 1);
                    continue;
                };
                push_attachment(file, &mut elements, ids, name, data, (*x, *y));
                stats.attachments += 1;
            }
        }
    }
    let content = crate::model::Page {
        elements,
        ..Default::default()
    };
    Ok((content, stats))
}

/// Redraws PDF printouts sharply from the original PDF, like [`crate::assets::render_pdf_images`]
/// ([`crate::assets::CANVAS_PDF_EDGE`] pixels long edge). Natively spread over all cores (63 pages: 14 s on one
/// core), in the browser one after another. Pages that fail keep OneNote's image. Result by index in the content.
#[cfg(feature = "pdf")]
fn render_printouts(
    pdfs: &[std::sync::Arc<Vec<u8>>],
    jobs: &[(usize, usize, usize)],
    progress: &dyn Fn(usize, usize),
) -> std::collections::HashMap<usize, Vec<u8>> {
    let render = |&(n, i, idx): &(usize, usize, usize)| {
        let png = crate::pdf::render_page(pdfs[i].clone(), idx, crate::assets::CANVAS_PDF_EDGE)
            .and_then(|r| crate::pdf::raster_png(&r))
            .ok();
        (n, png)
    };
    let mut out = std::collections::HashMap::new();
    let total = jobs.len();
    #[cfg(not(target_arch = "wasm32"))]
    {
        // One core stays free so the UI and the pen stay smooth if writing happens during the import.
        let workers = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .saturating_sub(1)
            .clamp(1, 6)
            .min(total.max(1));
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let (tx, next, render) = (tx.clone(), &next, &render);
                scope.spawn(move || loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(job) = jobs.get(k) else { break };
                    if tx.send(render(job)).is_err() {
                        break;
                    }
                });
            }
            drop(tx);
            for (done, (n, png)) in rx.iter().enumerate() {
                if let Some(png) = png {
                    out.insert(n, png);
                }
                progress(done + 1, total);
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    for (done, job) in jobs.iter().enumerate() {
        if let (n, Some(png)) = render(job) {
            out.insert(n, png);
        }
        progress(done + 1, total);
    }
    out
}

/// Stores an attachment under `attachments/` and notes it on the page as a text box.
fn push_attachment(
    file: &mut KritzelFile,
    elements: &mut Vec<Element>,
    ids: &mut Ids,
    name: &str,
    data: &[u8],
    at: (f64, f64),
) {
    let mut stored = safe_name(name);
    let mut n = 2;
    while file.entry(&format!("attachments/{stored}")).is_some() {
        stored = format!("{n} {}", safe_name(name));
        n += 1;
    }
    let path = format!("attachments/{stored}");
    file.set_entry(&path, data.to_vec());
    attachment_label(elements, ids, name, path, at);
}

/// Note of an attachment on the page (at the place where OneNote shows the file icon); `att` = path in the notebook.
fn attachment_label(
    elements: &mut Vec<Element>,
    ids: &mut Ids,
    name: &str,
    path: String,
    at: (f64, f64),
) {
    let mut t = Text {
        id: ids.next("att"),
        text: format!("Anhang: {name}"),
        x: at.0,
        y: at.1,
        size: DEFAULT_FONT_SIZE,
        c: BLACK,
        extra: Extra::new(),
    };
    t.extra.insert("att".into(), path.into());
    TextFormat {
        runs: vec![Run::plain(t.text.clone())],
        border: Some(crate::text::Border {
            w: 1.0,
            c: 0xFF7A_8190u32 as i32 as i64,
            s: crate::text::BorderStyle::Solid,
        }),
        ..Default::default()
    }
    .write(&mut t);
    elements.push(Element::Text(t));
}

// ---------------------------------------------------------------------------------------------------------------
// Folders and order when importing whole notebooks

/// Folder that OneNote creates itself and that is skipped by default during import.
pub const RECYCLE_BIN: &str = "OneNote_RecycleBin";

/// Is this a section (`.one`)? Notebook tables of contents (`.onetoc2`) and packages do not count.
pub fn is_section_file(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".one") && !name.starts_with("~$")
}

/// Natural order as in Explorer: "2" before "10", case-insensitive.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x
                    .to_lowercase()
                    .cmp(y.to_lowercase())
                    .then(std::cmp::Ordering::Equal);
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// How the chosen folder structure arrives in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Structure {
    /// Section groups and subfolders become subfolders (notebook → folder).
    Keep,
    /// All notebooks directly into the target folder.
    Flat,
}

/// Library folder of a notebook. `target` = chosen target folder, `dirs` = subfolders of the source relative to the
/// chosen folder (e.g. `["Theorie"]`), `root` = name of the chosen folder if it should be created as its own
/// folder.
pub fn target_folder(
    target: &str,
    root: Option<&str>,
    dirs: &[&str],
    structure: Structure,
) -> String {
    let mut parts: Vec<String> = target
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Into::into)
        .collect();
    if structure == Structure::Keep {
        parts.extend(root.map(Into::into));
        parts.extend(dirs.iter().map(|d| (*d).into()));
    }
    crate::library::normalize_folder(&parts.join("/"))
}

/// Artificial OneNote page for tests and the example notebook: two printout pages of a PDF as background, red and
/// blue ink on and next to them, a highlighter, a text box with a list and a link, an embedded Excel workbook with
/// a scatter chart, a OneNote table and an attachment. Positions as in real sections (half inches × 36).
#[cfg(any(test, feature = "test-data"))]
pub fn sample_page() -> OnePage {
    // Smallest valid PNG (1 × 1): stands for OneNote's 96 dpi printout, which the import replaces with a sharp one.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0,
        0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53, 0xDE, 0, 0, 0, 0x0C, 0x49, 0x44,
        0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xFF, 0xFF, 0x3F, 0, 0x05, 0xFE, 0x02, 0xFE, 0xDC,
        0xCC, 0x59, 0xE7, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let pdf = include_bytes!("../../tests/fixtures/media.pdf").to_vec();
    let (w, h) = (16.52 * HALF_INCH, 23.38 * HALF_INCH);
    let mut items = Vec::new();
    for i in 0..2 {
        items.push(Item::Picture(Picture {
            x: 1.11 * HALF_INCH,
            y: (3.9 + 23.5 * i as f64) * HALF_INCH,
            w,
            h,
            data: PNG.to_vec(),
            background: true,
            printout: Some(("Skript.pdf".into(), i)),
        }));
    }
    // Underline on the PDF, circle next to it in the margin, a dot (tap) and a highlighter.
    let wave = |x0: f64, y0: f64, color: u32| {
        Item::Ink(InkStroke {
            points: (0..40)
                .map(|i| (x0 + i as f64 * 6.0, y0 + (i as f64 * 0.6).sin() * 4.0))
                .collect(),
            width: 25.0 * INK_UNIT,
            color,
            highlighter: false,
        })
    };
    items.push(wave(80.0, 220.0, 0xE71224));
    items.push(Item::Ink(InkStroke {
        points: (0..=48)
            .map(|i| {
                let a = i as f64 / 48.0 * std::f64::consts::TAU;
                (720.0 + 40.0 * a.cos(), 200.0 + 40.0 * a.sin())
            })
            .collect(),
        width: 35.0 * INK_UNIT,
        color: 0x4400EE,
        highlighter: false,
    }));
    items.push(Item::Ink(InkStroke {
        points: vec![(700.0, 300.0)],
        width: 50.0 * INK_UNIT,
        color: 0x4400EE,
        highlighter: false,
    }));
    items.push(Item::Ink(InkStroke {
        points: vec![(80.0, 260.0), (300.0, 262.0)],
        width: 6.0,
        color: 0xFFFF00,
        highlighter: true,
    }));
    items.push(Item::Text(TextBox {
        x: 680.0,
        y: 330.0,
        w: Some(13.0 * HALF_INCH),
        paragraphs: vec![
            Paragraph {
                runs: vec![TextRun {
                    text: "Aus OneNote übernommen".into(),
                    bold: true,
                    size: Some(14.0),
                    ..Default::default()
                }],
                ..Default::default()
            },
            Paragraph {
                runs: vec![TextRun {
                    text: "Tinte bleibt bearbeitbar".into(),
                    ..Default::default()
                }],
                level: 0,
                list: Some(ListMark::Bullet),
            },
            Paragraph {
                runs: vec![
                    TextRun {
                        text: "Mehr dazu: ".into(),
                        ..Default::default()
                    },
                    TextRun {
                        text: "kritzel.ch".into(),
                        href: Some("https://kritzel.ch".into()),
                        ..Default::default()
                    },
                ],
                level: 1,
                list: Some(ListMark::Bullet),
            },
            Paragraph {
                runs: vec![TextRun {
                    text: "Anderer Abschnitt".into(),
                    href: Some("onenote:#Seite&section-id={1}".into()),
                    color: Some(0x0A60EE),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
    }));
    items.push(Item::Spreadsheet {
        x: 680.0,
        y: 480.0,
        name: "Messung - Spreadsheet.xlsx".into(),
    });
    items.push(Item::Table(TableBox {
        x: 680.0,
        y: 760.0,
        rows: vec![
            vec!["Grösse".into(), "Wert".into()],
            vec!["U".into(), "5 V".into()],
            vec!["I, max".into(), "2 A".into()],
        ],
    }));
    items.push(Item::File {
        x: 40.0,
        y: 74.0,
        name: "Skript.pdf".into(),
    });
    items.push(Item::File {
        x: 680.0,
        y: 880.0,
        name: "Aufgaben.docx".into(),
    });
    OnePage {
        title: "Beispiel Abschnittsimport".into(),
        level: 1,
        created: 1_763_000_000_000,
        modified: 1_763_100_000_000,
        items,
        files: vec![
            ("Skript.pdf".into(), pdf),
            ("Messung - Spreadsheet.xlsx".into(), sample_with_chart()),
            (
                "Aufgaben.docx".into(),
                b"PK\x03\x04 Beispielanhang".to_vec(),
            ),
        ],
        skipped: vec![("EMF-Bild".into(), 1)],
    }
}

#[cfg(test)]
mod tests;
