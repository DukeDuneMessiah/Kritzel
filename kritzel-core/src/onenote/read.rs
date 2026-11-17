//! Reads a `.one` section (feature `onenote`) and translates it into the intermediate model. The reading itself is
//! done by `onenote_parser` (MPL-2.0, only included as a dependency, not copied); only the Kritzel rules are here:
//! converting measures, advancing positions in text blocks, mapping printouts to their original PDF.
use super::{
    InkStroke, Item, ListMark, OnePage, Paragraph, Picture, Section, TableBox, TextBox, TextRun,
    HALF_INCH, INK_UNIT,
};
use onenote_parser::contents::{Content, EmbeddedFile, Image, Ink, Outline, OutlineItem, RichText};
use onenote_parser::page::{Page, PageContent};
use onenote_parser::property::common::ColorRef;
use std::io::Read;
use typed_path::{TypedPath, TypedPathBuf};

/// File system without files: Kritzel always passes sections as bytes (also in the browser).
#[derive(Clone, Copy)]
struct NoFs;

fn no_file() -> std::io::Error {
    std::io::Error::other("Kritzel liest OneNote-Abschnitte nur aus dem Speicher.")
}

impl onenote_parser::FileSystem for NoFs {
    fn is_directory(&self, _: TypedPath) -> Result<bool, std::io::Error> {
        Ok(false)
    }
    fn read_dir(&self, _: TypedPath) -> Result<Vec<TypedPathBuf>, std::io::Error> {
        Err(no_file())
    }
    fn read_file(&self, _: TypedPath) -> Result<Vec<u8>, std::io::Error> {
        Err(no_file())
    }
    fn write_file(&self, _: TypedPath, _: &[u8]) -> Result<(), std::io::Error> {
        Err(no_file())
    }
    fn stream_to_file(&self, _: TypedPath, _: &mut dyn Read) -> Result<(), std::io::Error> {
        Err(no_file())
    }
    fn make_dir(&self, _: TypedPath) -> Result<(), std::io::Error> {
        Err(no_file())
    }
    fn canonicalize(&self, _: TypedPath) -> Result<TypedPathBuf, std::io::Error> {
        Err(no_file())
    }
    fn exists(&self, _: TypedPath) -> Result<bool, std::io::Error> {
        Ok(false)
    }
}

/// Is this a OneNote file (desktop or OneDrive format)? Only checks the file header.
pub fn looks_like_section(bytes: &[u8]) -> bool {
    // guidFileType {7B5C52E4-D88C-4DA7-AEB1-5378D02996D3} (section) in little-endian representation.
    const SECTION: [u8; 16] = [
        0xE4, 0x52, 0x5C, 0x7B, 0x8C, 0xD8, 0xA7, 0x4D, 0xAE, 0xB1, 0x53, 0x78, 0xD0, 0x29, 0x96,
        0xD3,
    ];
    bytes.starts_with(&SECTION)
}

/// Reads one section. `name` = file name without `.one` (display and error messages).
pub fn read_section(bytes: &[u8], name: &str) -> Result<Section, String> {
    let parser = onenote_parser::Parser::new_with_fs(NoFs);
    let section = parser
        .parse_section_buffer(bytes, TypedPath::derive(&format!("{name}.one")))
        .map_err(|e| format!("„{name}“ ist kein lesbarer OneNote-Abschnitt: {e}"))?;
    // Name of the tab in OneNote (section data), otherwise the file name.
    let shown = section.display_name().trim();
    let mut out = Section {
        name: if shown.is_empty() { name } else { shown }.to_string(),
        pages: vec![],
        warnings: section
            .report()
            .warnings()
            .iter()
            .map(|w| w.message().to_string())
            .collect(),
    };
    for series in section.page_series() {
        for page in series.pages() {
            out.pages.push(read_page(page));
        }
    }
    Ok(out)
}

fn millis(nanos: i128) -> i64 {
    (nanos / 1_000_000).clamp(0, i128::from(i64::MAX)) as i64
}

/// Position of the page title when OneNote stores none (default layout, measured against OneNote 2016):
/// title 36 pt from the left edge and 12 pt from the top, date line 30 pt lower.
const TITLE_AT: (f64, f64) = (36.0, 12.0);
const DATE_DY: f64 = 30.0;
/// Font of the title and date when the runs carry none of their own (Calibri Light 20, date 10 in gray).
const TITLE_SIZE: f64 = 20.0;
const DATE_SIZE: f64 = 10.0;
const DATE_COLOR: u32 = 0x59_59_59;

fn read_page(page: &Page) -> OnePage {
    let mut out = OnePage {
        title: page.title_text().unwrap_or_default().trim().to_string(),
        level: page.level(),
        created: millis(page.created_time().unix_timestamp_nanos()),
        modified: millis(page.updated_time().unix_timestamp_nanos()),
        ..Default::default()
    };
    if let Some(title) = page.title() {
        let base = (
            TITLE_AT.0 + f64::from(title.offset_horizontal()) * HALF_INCH,
            TITLE_AT.1 + f64::from(title.offset_vertical()) * HALF_INCH,
        );
        for (k, o) in title.contents().iter().enumerate() {
            let mut state = OutlineState {
                x: base.0
                    + o.offset_horizontal()
                        .map_or(0.0, |v| f64::from(v) * HALF_INCH),
                y: base.1
                    + o.offset_vertical()
                        .map_or(if k == 0 { 0.0 } else { DATE_DY }, |v| {
                            f64::from(v) * HALF_INCH
                        }),
                w: o.layout_max_width().map(|w| f64::from(w) * HALF_INCH),
                text: None,
                skip_preview: false,
            };
            read_items(o.items(), 0, &mut state, &mut out);
            let Some(mut tb) = state.text.take() else {
                continue;
            };
            let (size, color) = if k == 0 {
                (TITLE_SIZE, None)
            } else {
                (DATE_SIZE, Some(DATE_COLOR))
            };
            for run in tb.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
                run.size = run.size.or(Some(size));
                run.color = run.color.or(color);
            }
            // Date and time are two paragraphs that OneNote shows on one line.
            if k > 0 && tb.paragraphs.len() > 1 {
                let mut line = tb.paragraphs.remove(0);
                for p in tb.paragraphs.drain(..) {
                    if let Some(first) = p.runs.first() {
                        let mut gap = first.clone();
                        gap.text = "      ".into();
                        gap.href = None;
                        line.runs.push(gap);
                    }
                    line.runs.extend(p.runs);
                }
                tb.paragraphs.push(line);
            }
            out.items.push(Item::Text(tb));
        }
    }
    for content in page.contents() {
        match content {
            PageContent::Outline(o) => read_outline(o, &mut out),
            PageContent::Image(im) => {
                let x = f64::from(im.offset_horizontal().unwrap_or(0.0)) * HALF_INCH;
                let y = f64::from(im.offset_vertical().unwrap_or(0.0)) * HALF_INCH;
                read_image(im, (x, y), &mut out);
            }
            PageContent::EmbeddedFile(f) => {
                let x = f64::from(f.offset_horizontal().unwrap_or(0.0)) * HALF_INCH;
                let y = f64::from(f.offset_vertical().unwrap_or(0.0)) * HALF_INCH;
                read_file(f, (x, y), &mut out);
            }
            PageContent::Ink(ink) => read_ink(ink, (0.0, 0.0), &mut out),
            _ => out.skip("unbekannter Seiteninhalt"),
        }
    }
    out
}

fn bytes_of(mut reader: Box<dyn Read>) -> Vec<u8> {
    let mut data = Vec::new();
    let _ = reader.read_to_end(&mut data);
    data
}

/// `Skript_10.pdf` with page number 10 → (`Skript.pdf`, 9).
fn printout_of(file_name: &str, page_number: Option<u32>) -> Option<(String, usize)> {
    let number = page_number?;
    let lower = file_name.to_ascii_lowercase();
    let stem = file_name.get(..lower.strip_suffix(".pdf")?.len())?;
    let (base, n) = stem.rsplit_once('_')?;
    (n.parse::<u32>().ok()? == number && number > 0)
        .then(|| (format!("{base}.pdf"), number as usize - 1))
}

fn read_image(im: &Image, at: (f64, f64), out: &mut OnePage) -> f64 {
    let Some(reader) = im.read() else {
        out.skip("Bild ohne Daten");
        return 0.0;
    };
    let data = bytes_of(reader);
    let pixels = super::picture_pixels(&data);
    let size = |v: Option<f32>| v.map(|v| f64::from(v) * HALF_INCH).filter(|v| *v > 0.0);
    // Displayed size (`LayoutMax…`, after shrinking in OneNote) before the original size of the image.
    let (w, h) = match (
        size(im.layout_max_width()).or(size(im.picture_width())),
        size(im.layout_max_height()).or(size(im.picture_height())),
    ) {
        (Some(w), Some(h)) => (w, h),
        // Without a value: 96 dpi like OneNote.
        _ => pixels.map_or((200.0, 150.0), |(pw, ph)| {
            (f64::from(pw) * 0.75, f64::from(ph) * 0.75)
        }),
    };
    let printout = im
        .image_filename()
        .and_then(|n| printout_of(n, im.displayed_page_number()));
    out.items.push(Item::Picture(Picture {
        x: at.0,
        y: at.1,
        w,
        h,
        data,
        background: im.is_background(),
        printout,
    }));
    h
}

fn read_file(f: &EmbeddedFile, at: (f64, f64), out: &mut OnePage) {
    let name = f.filename().to_string();
    let data = bytes_of(f.read());
    if data.is_empty() {
        out.skip("leerer Anhang");
        return;
    }
    let lower = name.to_ascii_lowercase();
    let item = if lower.ends_with(".xlsx") || lower.ends_with(".csv") {
        Item::Spreadsheet {
            x: at.0,
            y: at.1,
            name: name.clone(),
        }
    } else {
        Item::File {
            x: at.0,
            y: at.1,
            name: name.clone(),
        }
    };
    if out.file(&name).is_none() {
        out.files.push((name, data));
    }
    out.items.push(item);
}

fn rgb(c: Option<ColorRef>) -> Option<u32> {
    match c? {
        ColorRef::Auto => None,
        ColorRef::Manual { r, g, b } => {
            Some((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
        }
    }
}

/// Ink: position of the container in half inches, points in 0.01 mm relative to it. Nested groups add their positions.
fn read_ink(ink: &Ink, parent: (f64, f64), out: &mut OnePage) {
    let at = (
        parent.0
            + ink
                .offset_horizontal()
                .map_or(0.0, |v| f64::from(v) * HALF_INCH),
        parent.1
            + ink
                .offset_vertical()
                .map_or(0.0, |v| f64::from(v) * HALF_INCH),
    );
    for stroke in ink.ink_strokes() {
        let points: Vec<(f64, f64)> = stroke
            .absolute_path()
            .iter()
            .map(|p| {
                (
                    at.0 + f64::from(p.x()) * INK_UNIT,
                    at.1 + f64::from(p.y()) * INK_UNIT,
                )
            })
            .collect();
        if points.is_empty() {
            continue;
        }
        // COLORREF 0x00BBGGRR.
        let color = stroke.color().map_or(0, |c| {
            ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
        });
        // Highlighter: rectangular tip or translucent.
        let highlighter =
            stroke.pen_tip() == Some(1) || stroke.transparency().is_some_and(|t| t > 0 && t < 255);
        let width = f64::from(stroke.width().max(stroke.height())) * INK_UNIT;
        out.items.push(Item::Ink(InkStroke {
            points,
            width,
            color,
            highlighter,
        }));
    }
    for child in ink.child_groups() {
        read_ink(child, at, out);
    }
}

/// Height of a paragraph by font and lines (estimated), to place the following content below it.
fn paragraph_height(p: &Paragraph) -> f64 {
    let size = p
        .runs
        .iter()
        .filter_map(|r| r.size)
        .fold(super::DEFAULT_FONT_SIZE, f64::max);
    let lines = 1 + p
        .runs
        .iter()
        .map(|r| r.text.matches(['\n', '\u{000B}']).count())
        .sum::<usize>();
    lines as f64 * size * 1.25
}

struct OutlineState {
    x: f64,
    y: f64,
    w: Option<f64>,
    text: Option<TextBox>,
    /// The next image is Excel's preview of a just inserted workbook.
    skip_preview: bool,
}

impl OutlineState {
    fn flush(&mut self, out: &mut OnePage) {
        if let Some(tb) = self.text.take().filter(|tb| !tb.paragraphs.is_empty()) {
            out.items.push(Item::Text(tb));
        }
    }
}

fn read_outline(o: &Outline, out: &mut OnePage) {
    let mut state = OutlineState {
        x: f64::from(o.offset_horizontal().unwrap_or(0.0)) * HALF_INCH,
        y: f64::from(o.offset_vertical().unwrap_or(0.0)) * HALF_INCH,
        w: o.layout_max_width().map(|w| f64::from(w) * HALF_INCH),
        text: None,
        skip_preview: false,
    };
    read_items(o.items(), 0, &mut state, out);
    state.flush(out);
}

fn read_items(items: &[OutlineItem], level: usize, state: &mut OutlineState, out: &mut OnePage) {
    for item in items {
        match item {
            OutlineItem::Group(g) => read_items(g.outlines(), level, state, out),
            OutlineItem::Element(e) => {
                let list = e.list_contents().first().map(|l| {
                    if l.list_format().contains(&'\u{fffd}') {
                        ListMark::Number
                    } else {
                        ListMark::Bullet
                    }
                });
                for content in e.contents() {
                    read_content(content, level, list.clone(), state, out);
                }
                read_items(e.children(), level + 1, state, out);
            }
        }
    }
}

fn read_content(
    content: &Content,
    level: usize,
    list: Option<ListMark>,
    state: &mut OutlineState,
    out: &mut OnePage,
) {
    let indent = level as f64 * 18.0;
    match content {
        Content::RichText(t) => {
            let p = paragraph(t, level, list, out);
            state.skip_preview = false;
            let height = paragraph_height(&p);
            let tb = state.text.get_or_insert_with(|| TextBox {
                x: state.x,
                y: state.y,
                w: state.w,
                paragraphs: vec![],
            });
            tb.paragraphs.push(p);
            state.y += height;
        }
        Content::Image(im) => {
            state.flush(out);
            if std::mem::take(&mut state.skip_preview) {
                // Preview (EMF) of an embedded Excel workbook: Kritzel draws the table and chart itself.
                state.y += im
                    .picture_height()
                    .map_or(0.0, |h| f64::from(h) * HALF_INCH);
                return;
            }
            let h = read_image(im, (state.x + indent, state.y), out);
            state.y += h + 4.0;
        }
        Content::EmbeddedFile(f) => {
            state.flush(out);
            read_file(f, (state.x + indent, state.y), out);
            let lower = f.filename().to_ascii_lowercase();
            state.skip_preview = lower.ends_with(".xlsx") || lower.ends_with(".csv");
            if !state.skip_preview {
                state.y += 22.0;
            }
        }
        Content::Ink(ink) => {
            state.flush(out);
            let before = out.items.len();
            read_ink(ink, (state.x + indent, state.y), out);
            let bottom = out.items[before..]
                .iter()
                .filter_map(|i| match i {
                    Item::Ink(s) => s.points.iter().map(|p| p.1).reduce(f64::max),
                    _ => None,
                })
                .reduce(f64::max);
            if let Some(bottom) = bottom {
                state.y = state.y.max(bottom + 4.0);
            }
        }
        Content::Table(table) => {
            state.flush(out);
            let rows: Vec<Vec<String>> = table
                .contents()
                .iter()
                .map(|row| {
                    row.contents()
                        .iter()
                        .map(|cell| {
                            let mut text = Vec::new();
                            for e in cell.contents() {
                                for c in e.contents() {
                                    if let Content::RichText(t) = c {
                                        text.push(visible_text(t));
                                    }
                                }
                            }
                            text.join("\n")
                        })
                        .collect()
                })
                .collect();
            let height = rows.len() as f64 * 26.0 + 8.0;
            out.items.push(Item::Table(TableBox {
                x: state.x + indent,
                y: state.y,
                rows,
            }));
            state.y += height;
        }
        _ => out.skip("unbekannter Inhalt"),
    }
}

/// Runs of a paragraph between the run ends (UTF-16 positions); hidden runs (link markers) are dropped.
fn runs_of(t: &RichText) -> Vec<(String, usize)> {
    let units: Vec<u16> = t.text().encode_utf16().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    let ends = t.text_run_indices();
    for (i, &end) in ends
        .iter()
        .chain(std::iter::once(&(units.len() as u32)))
        .enumerate()
    {
        let end = (end as usize).min(units.len());
        if end > start {
            out.push((String::from_utf16_lossy(&units[start..end]), i));
        }
        start = start.max(end);
    }
    out
}

fn visible_text(t: &RichText) -> String {
    let styles = t.text_run_formatting();
    runs_of(t)
        .into_iter()
        .filter(|(_, i)| !styles.get(*i).is_some_and(|s| s.hidden()))
        .map(|(s, _)| s)
        .collect()
}

fn paragraph(t: &RichText, level: usize, list: Option<ListMark>, out: &mut OnePage) -> Paragraph {
    let styles = t.text_run_formatting();
    let base = t.paragraph_style();
    // Links by UTF-16 range.
    let links: Vec<(u32, u32, String)> = t
        .hyperlinks()
        .into_iter()
        .map(|h| (h.start(), h.end(), h.target().to_string()))
        .collect();
    let mut runs = Vec::new();
    let mut pos = 0u32;
    let mut dropped_link = false;
    for (text, i) in runs_of(t) {
        let len = text.encode_utf16().count() as u32;
        let (start, end) = (pos, pos + len);
        pos = end;
        let style = styles.get(i).unwrap_or(base);
        if style.hidden() {
            continue;
        }
        let href = links
            .iter()
            .find(|(a, b, _)| *a < end && *b > start)
            .map(|(_, _, target)| target.clone());
        if href
            .as_deref()
            .is_some_and(|h| super::web_link(h).is_none())
        {
            dropped_link = true;
        }
        let size = style
            .font_size()
            .or(base.font_size())
            .map(|half_points| f64::from(half_points) / 2.0);
        runs.push(TextRun {
            text,
            bold: style.bold(),
            italic: style.italic(),
            underline: style.underline() && href.is_none(),
            strike: style.strikethrough(),
            color: rgb(style.font_color()).or(rgb(base.font_color())),
            highlight: rgb(style.highlight()),
            size,
            href,
        });
    }
    if dropped_link {
        out.skip("Link auf Datei oder OneNote-Seite (als Text übernommen)");
    }
    Paragraph { runs, level, list }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ausdruck_findet_seite_und_quelle() {
        assert_eq!(
            printout_of("ELO2 - H26 - SW07_11.pdf", Some(11)),
            Some(("ELO2 - H26 - SW07.pdf".into(), 10))
        );
        assert_eq!(
            printout_of("Physik_2B_3_Drehimpuls_1.PDF", Some(1)),
            Some(("Physik_2B_3_Drehimpuls.pdf".into(), 0))
        );
        assert_eq!(printout_of("Bild.png", Some(1)), None);
        assert_eq!(printout_of("Skript_3.pdf", Some(4)), None);
        assert_eq!(printout_of("Skript_3.pdf", None), None);
    }
}
