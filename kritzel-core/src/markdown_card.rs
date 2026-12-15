//! A Markdown note as a card in a notebook. On the page the card is an ordinary image element so older clients at
//! least show it. The text itself travels in the element under `markdown` ([`NoteLink`]): copying, undo, merging and
//! sync need nothing extra, and the card stays editable without the file it came from.

use crate::markdown_doc::{Align, Body, Marker, Span};
use crate::{
    linked_table::{self, Rendered},
    model::{Element, Image},
    text::{FontKey, Measure, RunFont},
    KritzelFile,
};
use serde::{Deserialize, Serialize};

const KEY: &str = "markdown";
/// Layout widths offered for a card in points.
pub const WIDTHS: [f64; 3] = [280.0, 400.0, 560.0];
/// Longer notes are cut off on the page; in the editor everything stays visible.
pub const MAX_HEIGHT: f64 = 1400.0;
/// A card is a note on a page, not a book: larger files are refused.
pub const MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteLink {
    /// Whole text of the note; for a linked file its state when it was last read.
    pub text: String,
    /// Source file on this device; missing if the note is only in the notebook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The same file relative to the notebook's folder, see [`linked_table::relative_path`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    /// Show only the part below this heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// Layout width in points.
    pub w: f64,
    /// `text` was changed while the file was out of reach: it must not be replaced by the older file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ahead: bool,
}

impl NoteLink {
    pub fn linked(&self) -> bool {
        self.path.is_some() || self.rel.is_some()
    }

    /// The text the card shows.
    pub fn shown(&self) -> &str {
        self.section
            .as_deref()
            .and_then(|title| section(&self.text, title))
            .unwrap_or(&self.text)
    }

    /// Where the file may be: first the stored path, then relative to the notebook's folder.
    pub fn candidates(&self, notebook_dir: Option<&std::path::Path>) -> Vec<std::path::PathBuf> {
        linked_table::candidates(self.path.as_deref(), self.rel.as_deref(), notebook_dir)
    }
}

pub fn is_note(image: &Image) -> bool {
    image.extra.contains_key(KEY)
}

pub fn link_of(image: &Image) -> Option<NoteLink> {
    serde_json::from_value(image.extra.get(KEY)?.clone()).ok()
}

/// The part of `text` from the heading `title` up to the next heading of the same or a higher level.
pub fn section<'a>(text: &'a str, title: &str) -> Option<&'a str> {
    let outline = crate::markdown::outline(text);
    let start = outline.iter().position(|h| h.title == title)?;
    let end = outline[start + 1..]
        .iter()
        .find(|h| h.level <= outline[start].level);
    let byte = |at: usize| {
        text.char_indices()
            .nth(at)
            .map_or(text.len(), |(byte, _)| byte)
    };
    Some(&text[byte(outline[start].at)..end.map_or(text.len(), |h| byte(h.at))])
}

fn image_mut<'a>(file: &'a mut KritzelFile, page: &str, id: &str) -> Option<&'a mut Image> {
    file.pages
        .get_mut(page)?
        .elements
        .iter_mut()
        .find_map(|e| match e {
            Element::Image(image) if image.id == id => Some(image),
            _ => None,
        })
}

fn store(image: &mut Image, link: &NoteLink) -> Result<(), String> {
    let value = serde_json::to_value(link).map_err(|e| e.to_string())?;
    image.extra.insert(KEY.into(), value);
    Ok(())
}

/// Inserts a card. `png` is the drawn note with `pixels`, `size` its size in points from [`render_svg`].
pub fn insert(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    link: &NoteLink,
    png: Vec<u8>,
    pixels: (u32, u32),
    size: (f64, f64),
) -> Result<(), String> {
    crate::assets::insert_image(file, page, id, "png", png, pixels)?;
    let page_ref = file
        .meta
        .pages
        .iter()
        .find(|p| p.id == page)
        .cloned()
        .ok_or("Seite nicht gefunden.")?;
    let scale = if page_ref.endless == Some(true) {
        1.0
    } else {
        (page_ref.w * 0.9 / size.0)
            .min(page_ref.h * 0.9 / size.1)
            .min(1.0)
    };
    let image = image_mut(file, page, id).ok_or("Notiz nicht gefunden.")?;
    image.w = size.0 * scale;
    image.h = size.1 * scale;
    image.x = ((page_ref.w - image.w) / 2.0).max(0.0);
    image.y = ((page_ref.h - image.h) / 3.0).max(0.0);
    store(image, link)
}

/// Replaces text and picture of a card. The picture gets a new file name so undo shows the old state; position and
/// font size stay, the height follows the content.
pub fn update(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    link: &NoteLink,
    png: Vec<u8>,
    size: (f64, f64),
) -> Result<(), String> {
    let mut version = 2;
    while file.entry(&format!("images/{id}-v{version}.png")).is_some() {
        version += 1;
    }
    let name = format!("{id}-v{version}.png");
    let image = image_mut(file, page, id).ok_or("Notiz nicht gefunden.")?;
    let old = link_of(image).ok_or("Das Bild ist keine Markdown-Notiz.")?;
    let scale = if old.w > 0.0 { image.w / old.w } else { 1.0 };
    image.w = size.0 * scale;
    image.h = size.1 * scale;
    image.file = name.clone();
    store(image, link)?;
    file.set_entry(&format!("images/{name}"), png);
    Ok(())
}

/// Size of plain text and inner margin of a card in layout points.
pub const SIZE: f64 = 13.0;
pub const PAD: f64 = 14.0;
const INK: &str = "#1F2328";
const MUTED: &str = "#59636E";
const LINK: &str = "#0B57D0";
const LINE: &str = "#D5DBE3";

struct Card<'a, M: Measure + ?Sized> {
    measure: &'a M,
    svg: String,
    y: f64,
    width: f64,
    /// The height limit was reached: the rest is left out.
    full: bool,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("    "),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

impl<M: Measure + ?Sized> Card<'_, M> {
    fn width_of(&self, run: &Span, size: f64, bold: bool, text: &str) -> f64 {
        let font = RunFont {
            key: if run.code {
                FontKey::Mono
            } else {
                FontKey::Sans
            },
            size: if run.code { size * 0.92 } else { size },
            bold: bold || run.bold,
            italic: run.italic,
        };
        self.measure.width(&font, text)
    }

    /// Wraps and draws runs between `left` and the right margin. Returns the baseline of the first line.
    fn flow(&mut self, runs: &[Span], left: f64, size: f64, bold: bool, color: &str) -> f64 {
        let right = self.width - PAD;
        let leading = size * 1.5;
        let mut x = left;
        let mut base = self.y + size * 1.1;
        let first = base;
        for run in runs {
            for (i, part) in run.text.split('\n').enumerate() {
                if i > 0 {
                    x = left;
                    base += leading;
                }
                let mut rest = part;
                while !rest.is_empty() {
                    // Word with its following spaces.
                    let word = rest.find(' ').unwrap_or(rest.len());
                    let mut end = rest[word..]
                        .find(|c| c != ' ')
                        .map_or(rest.len(), |spaces| word + spaces);
                    let mut w = self.width_of(run, size, bold, &rest[..word]);
                    if x + w > right && x > left {
                        x = left;
                        base += leading;
                    }
                    if x + w > right {
                        // Longer than a line (address, long word): break inside.
                        end = 0;
                        for (at, c) in rest[..word].char_indices() {
                            let next = at + c.len_utf8();
                            if end > 0 && x + self.width_of(run, size, bold, &rest[..next]) > right
                            {
                                break;
                            }
                            end = next;
                        }
                        w = self.width_of(run, size, bold, &rest[..end]);
                        self.text(run, x, base, size, bold, color, &rest[..end], w);
                        rest = &rest[end..];
                        if !rest.is_empty() {
                            x = left;
                            base += leading;
                        }
                        continue;
                    }
                    let token = &rest[..end];
                    let full = self.width_of(run, size, bold, token);
                    self.text(run, x, base, size, bold, color, token, full);
                    x += full;
                    rest = &rest[end..];
                }
            }
            if self.full {
                break;
            }
        }
        self.y = base + size * 0.4;
        first
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        run: &Span,
        x: f64,
        y: f64,
        size: f64,
        bold: bool,
        color: &str,
        text: &str,
        w: f64,
    ) {
        if y > MAX_HEIGHT - 2.0 * PAD {
            self.full = true;
            return;
        }
        if run.code {
            self.svg.push_str(&format!(
                r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="#EEF1F5"/>"##,
                x,
                y - size * 0.98,
                w,
                size * 1.32
            ));
        }
        let shown = text.trim_end();
        if shown.is_empty() {
            return;
        }
        let fill = if run.link.is_some() { LINK } else { color };
        let weight = if bold || run.bold {
            r##" font-weight="600""##
        } else {
            ""
        };
        let family = if run.code {
            format!(r##" font-family="Hack" font-size="{:.2}""##, size * 0.92)
        } else {
            format!(r##" font-size="{size:.2}""##)
        };
        // Inter has no italic face here: slanted around the baseline.
        let place = if run.italic {
            format!(r##"transform="translate({x:.2} {y:.2}) skewX(-11)""##)
        } else {
            format!(r##"x="{x:.2}" y="{y:.2}""##)
        };
        self.svg.push_str(&format!(
            r##"<text {place}{family}{weight} fill="{fill}">{}</text>"##,
            escape(shown)
        ));
        let mut rule = |at: f64| {
            self.svg.push_str(&format!(
                r##"<line x1="{x:.1}" y1="{at:.1}" x2="{:.1}" y2="{at:.1}" stroke="{fill}" stroke-width="{:.2}"/>"##,
                x + w,
                size / 14.0
            ));
        };
        if run.strike {
            rule(y - size * 0.3);
        }
        if run.link.is_some() {
            rule(y + size * 0.16);
        }
    }

    fn check_box(&mut self, x: f64, y: f64, done: bool) {
        let (fill, edge) = if done {
            (LINK, LINK)
        } else {
            ("#FFFFFF", "#8A94A0")
        };
        self.svg.push_str(&format!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="11" height="11" rx="2.5" fill="{fill}" stroke="{edge}"/>"##
        ));
        if done {
            self.svg.push_str(&format!(
                r##"<path d="M{:.1} {:.1} l2.4 2.5 l4.4 -5" fill="none" stroke="#FFFFFF" stroke-width="1.6"/>"##,
                x + 2.2,
                y + 5.7
            ));
        }
    }

    fn code(&mut self, text: &str, left: f64) {
        let size = SIZE * 0.88;
        let leading = size * 1.45;
        let right = self.width - PAD;
        let room = ((MAX_HEIGHT - 2.0 * PAD - self.y) / leading).max(0.0) as usize;
        let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
        self.full |= lines.len() > room;
        let shown = lines.len().min(room);
        let height = shown as f64 * leading + 14.0;
        self.svg.push_str(&format!(
            r##"<rect x="{left:.1}" y="{:.1}" width="{:.1}" height="{height:.1}" rx="5" fill="#F3F5F8"/>"##,
            self.y,
            right - left
        ));
        let font = RunFont {
            key: FontKey::Mono,
            size,
            bold: false,
            italic: false,
        };
        // The same width for every character.
        let columns = ((right - left - 18.0) / self.measure.width(&font, "m").max(1.0)) as usize;
        for (i, line) in lines[..shown].iter().enumerate() {
            let line = line.replace('\t', "    ");
            let cut: String = if line.chars().count() > columns {
                line.chars()
                    .take(columns.saturating_sub(1))
                    .chain(['…'])
                    .collect()
            } else {
                line
            };
            self.svg.push_str(&format!(
                r##"<text xml:space="preserve" x="{:.1}" y="{:.1}" font-family="Hack" font-size="{size:.2}" fill="{INK}">{}</text>"##,
                left + 9.0,
                self.y + 7.0 + (i as f64 + 0.76) * leading,
                escape(&cut)
            ));
        }
        self.y += height;
    }

    /// Runs of a table cell on one line with their widths, shortened with "…" to `room`.
    fn one_line(&self, runs: &[Span], room: f64, size: f64, bold: bool) -> Vec<(Span, f64)> {
        let mut out: Vec<(Span, f64)> = runs
            .iter()
            .map(|run| {
                let text = run.text.replace('\n', " ");
                let w = self.width_of(run, size, bold, &text);
                let text = Span {
                    text,
                    ..run.clone()
                };
                (text, w)
            })
            .collect();
        if out.iter().map(|(_, w)| w).sum::<f64>() <= room {
            return out;
        }
        let mut used = 0.0;
        for i in 0..out.len() {
            let dots = self.width_of(&out[i].0, size, bold, "…");
            if used + out[i].1 + dots <= room {
                used += out[i].1;
                continue;
            }
            let run = &out[i].0;
            let ends: Vec<usize> = run.text.char_indices().map(|(at, _)| at).collect();
            let short = |end: usize| format!("{}…", &run.text[..end]);
            let fits = ends
                .partition_point(|end| used + self.width_of(run, size, bold, &short(*end)) <= room);
            let text = short(ends[..fits].last().copied().unwrap_or(0));
            let w = self.width_of(run, size, bold, &text);
            out.truncate(i + 1);
            out[i].0.text = text;
            out[i].1 = w;
            break;
        }
        out
    }

    fn table(&mut self, align: &[Align], rows: &[Vec<Vec<Span>>], left: f64) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        let size = SIZE * 0.94;
        let total = self.width - PAD - left;
        let mut widths: Vec<f64> = (0..cols)
            .map(|c| {
                rows.iter()
                    .enumerate()
                    .filter_map(|(r, row)| Some((r == 0, row.get(c)?)))
                    .map(|(head, cell)| {
                        let runs = cell.iter();
                        16.5 + runs
                            .map(|run| self.width_of(run, size, head, &run.text))
                            .sum::<f64>()
                    })
                    .fold(28.0, f64::max)
            })
            .collect();
        let sum: f64 = widths.iter().sum();
        if sum > total {
            // Narrow columns keep their width, the wide ones share the rest.
            let fair = total / cols as f64;
            let small: f64 = widths.iter().filter(|w| **w <= fair).sum();
            let large: f64 = sum - small;
            for w in widths.iter_mut().filter(|w| **w > fair) {
                *w *= (total - small) / large;
            }
        }
        let sum: f64 = widths.iter().sum();
        let row_h = size * 1.9;
        let top = self.y;
        for (r, row) in rows.iter().enumerate() {
            if self.y + row_h > MAX_HEIGHT - 2.0 * PAD {
                self.full = true;
                break;
            }
            if r == 0 {
                self.svg.push_str(&format!(
                    r##"<rect x="{left:.1}" y="{top:.1}" width="{sum:.1}" height="{row_h:.1}" fill="#EDF1F6"/>"##
                ));
            }
            let mut x = left;
            for (c, w) in widths.iter().enumerate() {
                let runs = row.get(c).map_or(&[][..], Vec::as_slice);
                let runs = self.one_line(runs, w - 16.0, size, r == 0);
                let free = w - 16.0 - runs.iter().map(|(_, w)| w).sum::<f64>();
                let mut at = x
                    + 8.0
                    + match align.get(c) {
                        Some(Align::Center) => free / 2.0,
                        Some(Align::Right) => free,
                        _ => 0.0,
                    };
                for (run, w) in &runs {
                    let base = self.y + row_h * 0.66;
                    self.text(run, at, base, size, r == 0, INK, &run.text, *w);
                    at += w;
                }
                x += w;
            }
            self.y += row_h;
            self.svg.push_str(&format!(
                r##"<line x1="{left:.1}" y1="{0:.1}" x2="{1:.1}" y2="{0:.1}" stroke="{LINE}"/>"##,
                self.y,
                left + sum
            ));
        }
    }
}

/// Draws the note as a card of the given layout `width`. Fonts in the SVG: Inter (400, 600) and Hack for code.
pub fn render_svg<M: Measure + ?Sized>(text: &str, width: f64, measure: &M) -> Rendered {
    let mut card = Card {
        measure,
        svg: String::new(),
        y: PAD,
        width,
        full: false,
    };
    let mut blocks = crate::markdown_doc::parse(text);
    // A divider at the end only repeats the edge of the card (a section often ends with one).
    while blocks.len() > 1 && blocks.last().is_some_and(|b| b.body == Body::Rule) {
        blocks.pop();
    }
    // Tops of the quotes the current block lies in.
    let mut quotes: Vec<f64> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if card.full {
            break;
        }
        while quotes.len() < block.quotes {
            quotes.push(card.y);
        }
        let left = PAD + block.lists as f64 * 20.0 + block.quotes as f64 * 14.0;
        let color = if block.quotes == 0 { INK } else { MUTED };
        let top = card.y;
        let mut first = top + SIZE * 1.1;
        match &block.body {
            Body::Heading { level, spans, .. } => {
                let size = match level {
                    1 => 22.0,
                    2 => 18.0,
                    3 => 15.5,
                    _ => 13.5,
                };
                if i > 0 {
                    card.y += size * 0.35;
                }
                first = card.flow(spans, left, size, true, color);
            }
            Body::Text(spans) => {
                let done = matches!(block.marker, Some(Marker::Task { done: true, .. }));
                let color = if done { MUTED } else { color };
                first = card.flow(spans, left, SIZE, false, color);
            }
            Body::Code(code) => card.code(code, left),
            Body::Table { align, rows } => card.table(align, rows, left),
            Body::Image { src, alt } => {
                // The picture itself stays in its file; the card names it.
                let name = if alt.is_empty() { src } else { alt };
                let span = Span {
                    text: format!("[{name}]"),
                    italic: true,
                    ..Default::default()
                };
                first = card.flow(&[span], left, SIZE, false, MUTED);
            }
            Body::Rule => {
                card.svg.push_str(&format!(
                    r##"<line x1="{PAD}" y1="{0:.1}" x2="{1:.1}" y2="{0:.1}" stroke="{LINE}" stroke-width="1.5"/>"##,
                    card.y + 5.0,
                    width - PAD
                ));
                card.y += 10.0;
            }
        }
        match &block.marker {
            Some(Marker::Task { done, .. }) => card.check_box(left - 17.0, first - 9.6, *done),
            Some(marker) => {
                let symbol = match marker {
                    Marker::Number(n) => format!("{n}."),
                    _ => "•".into(),
                };
                card.svg.push_str(&format!(
                    r##"<text x="{:.1}" y="{first:.1}" text-anchor="end" font-size="{SIZE}" fill="{MUTED}">{symbol}</text>"##,
                    left - 6.0
                ));
            }
            None => {}
        }
        let next = blocks.get(i + 1);
        // A quote ends where the next block lies outside of it.
        while quotes.len() > next.map_or(0, |n| n.quotes) {
            if let Some(top) = quotes.pop() {
                card.svg.push_str(&format!(
                    r##"<rect x="{:.1}" y="{top:.1}" width="3" height="{:.1}" rx="1.5" fill="#B9C2CD"/>"##,
                    PAD + quotes.len() as f64 * 14.0,
                    (card.y - top).max(2.0)
                ));
            }
        }
        let within_list = block.lists > 0 && next.is_some_and(|n| n.lists > 0);
        card.y += SIZE
            * if next.is_some_and(|n| n.line) {
                0.0
            } else if within_list {
                0.15
            } else {
                0.6
            };
    }
    let mut height = card.y + PAD * 0.6;
    if text.trim().is_empty() {
        card.svg.push_str(&format!(
            r##"<text x="{PAD}" y="{:.1}" font-size="{SIZE}" fill="{MUTED}">Leere Notiz</text>"##,
            PAD + SIZE
        ));
        height = 2.0 * PAD + SIZE * 1.4;
    }
    if card.full {
        height = card.y.min(MAX_HEIGHT - 2.0 * PAD) + 22.0;
        card.svg.push_str(&format!(
            r##"<text x="{PAD}" y="{:.1}" font-size="{SIZE}" fill="{MUTED}">…</text>"##,
            height - 10.0
        ));
    }
    let height = height.ceil();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="Inter"><rect x="0.5" y="0.5" width="{0}" height="{1}" rx="8" fill="#FFFFFF" stroke="#C3CBD6"/>{2}</svg>"##,
        width - 1.0,
        height - 1.0,
        card.svg
    );
    Rendered { svg, width, height }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::EstimateMeasure;

    fn link(text: &str) -> NoteLink {
        NoteLink {
            text: text.into(),
            path: None,
            rel: None,
            section: None,
            ahead: false,
            w: 280.0,
        }
    }

    fn file() -> KritzelFile {
        let meta = serde_json::from_value(serde_json::json!({"id":"n","title":"N","pages":[
            {"id":"p","w":600,"h":800,"tpl":"BLANK"}]}))
        .unwrap();
        KritzelFile::new(meta)
    }

    #[test]
    fn a_card_is_an_image_that_carries_its_text() {
        let mut file = file();
        let mut note = link("# A");
        insert(
            &mut file,
            "p",
            "n1",
            &note,
            vec![1],
            (560, 100),
            (280.0, 50.0),
        )
        .unwrap();
        let image = |file: &KritzelFile| match &file.pages["p"].elements[0] {
            Element::Image(image) => image.clone(),
            other => panic!("{other:?}"),
        };
        let first = image(&file);
        assert!(is_note(&first) && linked_table::keeps_shape(&first));
        assert_eq!(link_of(&first), Some(note.clone()));
        // Enlarged on the page: the font size stays when the text grows.
        if let Element::Image(i) = &mut file.pages.get_mut("p").unwrap().elements[0] {
            (i.w, i.h) = (560.0, 100.0);
        }
        note.text.push_str("\nmehr");
        update(&mut file, "p", "n1", &note, vec![2], (280.0, 80.0)).unwrap();
        let second = image(&file);
        assert_eq!((second.w, second.h), (560.0, 160.0));
        assert_ne!(first.file, second.file, "undo still finds the old picture");
        assert!(file.entry(&format!("images/{}", first.file)).is_some());
    }

    #[test]
    fn a_section_ends_at_the_next_heading_of_its_level() {
        let text = "# Ä\neins\n## B\nzwei\n### C\ndrei\n## D\nvier";
        assert_eq!(section(text, "B"), Some("## B\nzwei\n### C\ndrei\n"));
        assert_eq!(section(text, "D"), Some("## D\nvier"));
        assert_eq!(section(text, "X"), None);
        let mut note = link(text);
        note.section = Some("X".into());
        assert_eq!(note.shown(), text, "a renamed heading shows the whole note");
    }

    #[test]
    fn every_block_is_drawn_and_escaped() {
        let text = "# Titel & <x>\n\nEin **fetter** *schräger* `code` ~~weg~~ [Link](https://a.ch)\n\n- a\n  1. b\n- [x] c\n- [ ] d\n\n> Zitat\n\n```\nlet x = 1 < 2;\n```\n\n| K | L |\n|---|---|\n| 1 | 2 |\n\n---\n";
        let out = render_svg(text, 280.0, &EstimateMeasure);
        let doc = roxmltree::Document::parse(&out.svg).unwrap();
        let shown: Vec<_> = doc.descendants().filter_map(|n| n.text()).collect();
        for part in [
            "Titel",
            "&",
            "fetter",
            "code",
            "weg",
            "Link",
            "•",
            "1.",
            "Zitat",
            "let x = 1 < 2;",
            "K",
            "2",
        ] {
            assert!(
                shown.iter().any(|s| s.trim() == part),
                "{part} in {shown:?}"
            );
        }
        assert_eq!(out.svg.matches("skewX").count(), 1);
        assert_eq!(
            out.svg.matches(r#"width="11""#).count(),
            2,
            "two check boxes"
        );
    }

    #[test]
    fn table_cells_keep_their_emphasis_and_are_shortened() {
        let long = "lang ".repeat(40);
        let text =
            format!("| K | L |\n|---|--:|\n| **fett** und `code` | 2 |\n| {long}| 3 |\n\n---\n");
        let out = render_svg(&text, 280.0, &EstimateMeasure);
        let doc = roxmltree::Document::parse(&out.svg).unwrap();
        let cell = |text: &str| {
            doc.descendants()
                .find(|n| n.text().is_some_and(|t| t.trim() == text))
                .unwrap_or_else(|| panic!("{text} in {}", out.svg))
        };
        assert_eq!(cell("fett").attribute("font-weight"), Some("600"));
        assert_eq!(cell("und").attribute("font-weight"), None);
        assert_eq!(cell("code").attribute("font-family"), Some("Hack"));
        let cut = doc
            .descendants()
            .filter_map(|n| n.text())
            .find(|t| t.starts_with("lang"))
            .unwrap();
        assert!(cut.ends_with('…') && cut.len() < long.len(), "{cut}");
        assert!(
            !out.svg.contains(r#"stroke-width="1.5""#),
            "no divider at the edge"
        );
    }

    #[test]
    fn text_wraps_inside_the_card_and_long_notes_are_cut_off() {
        let word = "wort ".repeat(60);
        let out = render_svg(&word, 280.0, &EstimateMeasure);
        assert!(out.height > 150.0);
        let long = format!("{}\n\n{}", "x".repeat(400), "Absatz\n\n".repeat(400));
        let out = render_svg(&long, 280.0, &EstimateMeasure);
        assert!(out.height <= MAX_HEIGHT, "{}", out.height);
        assert!(out.svg.contains(">…<"));
        for node in roxmltree::Document::parse(&out.svg).unwrap().descendants() {
            if let Some(x) = node.attribute("x").and_then(|x| x.parse::<f64>().ok()) {
                assert!(x < 280.0);
            }
        }
        assert!(render_svg("", 280.0, &EstimateMeasure)
            .svg
            .contains("Leere Notiz"));
    }
}
