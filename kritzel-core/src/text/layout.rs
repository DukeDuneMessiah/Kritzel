//! Lays out a text box: paragraphs, word wrap within the box width, hanging indent for lists, mixed sizes,
//! alignment per line, padding. Measuring goes through [`Measure`] so every UI uses its real font
//! metrics; without a UI, [`EstimateMeasure`] estimates as before (0.52 × size per character).
//!
//! Without formatting, frame and width the result is exactly the previous picture: first baseline at `size`,
//! lines spaced 1.25 × `size`, width = longest line.

use super::format::{Align, FontKey, Run, RunStyle, TextFormat};
use super::list::parse_paras;
use crate::geom::Bounds;
use crate::model::Text;

/// Line height = 1.25 × the largest font in the line.
pub const LINE: f64 = 1.25;
/// Color of links (ARGB) when the run has no color of its own.
pub const LINK_COLOR: i64 = 0xFF0A_60EEu32 as i32 as i64;

/// Font of a run as needed for measuring and drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunFont {
    pub key: FontKey,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
}

impl RunFont {
    /// Run before box: the run's own size/font, otherwise that of the box.
    pub fn of(size: f64, format: &TextFormat, style: &RunStyle) -> RunFont {
        RunFont {
            key: style.f.unwrap_or(format.font()),
            size: style.sz.unwrap_or(size),
            bold: style.b,
            italic: style.i,
        }
    }
}

/// Width of a string in page points.
pub trait Measure {
    fn width(&self, font: &RunFont, s: &str) -> f64;
}

impl<F: Fn(&RunFont, &str) -> f64> Measure for F {
    fn width(&self, font: &RunFont, s: &str) -> f64 {
        self(font, s)
    }
}

/// Estimate without fonts: 0.52 × size per UTF-16 unit, like the web app without a canvas.
pub struct EstimateMeasure;

impl Measure for EstimateMeasure {
    fn width(&self, font: &RunFont, s: &str) -> f64 {
        s.encode_utf16().count() as f64 * font.size * 0.52
    }
}

/// A run of a line; `x` relative to the line start (before the alignment `Line::dx`).
#[derive(Clone, Debug, PartialEq)]
pub struct Frag {
    pub s: String,
    pub x: f64,
    pub w: f64,
    pub style: RunStyle,
    pub font: RunFont,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub frags: Vec<Frag>,
    /// Top edge, relative to the content (without padding).
    pub top: f64,
    pub h: f64,
    /// Baseline, relative to the content.
    pub base: f64,
    /// Width without trailing spaces.
    pub w: f64,
    /// Offset from the alignment.
    pub dx: f64,
}

/// Laid-out box. `w`/`h` including padding; lines relative to the content (i.e. plus `pad`).
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub w: f64,
    pub h: f64,
    pub pad: f64,
    pub lines: Vec<Line>,
}

impl Layout {
    /// Outline on the page (at least 1 × 1).
    pub fn bounds(&self, t: &Text) -> Bounds {
        Bounds {
            l: t.x,
            t: t.y,
            r: t.x + self.w.max(1.0),
            b: t.y + self.h.max(1.0),
        }
    }

    /// Link at a page point, otherwise `None` (tapping with the hand).
    pub fn href_at<'a>(&'a self, t: &Text, px: f64, py: f64) -> Option<&'a str> {
        let (x, y) = (px - t.x - self.pad, py - t.y - self.pad);
        self.lines
            .iter()
            .filter(|l| y >= l.top && y <= l.top + l.h)
            .flat_map(|l| l.frags.iter().map(move |f| (l.dx, f)))
            .find(|(dx, f)| f.style.href.is_some() && x >= dx + f.x && x <= dx + f.x + f.w)
            .and_then(|(_, f)| f.style.href.as_deref())
    }
}

/// The first `n` UTF-16 units (the web app's way of counting).
fn take_utf16(s: &str, n: usize) -> (&str, usize) {
    let mut units = 0;
    for (i, ch) in s.char_indices() {
        if units >= n {
            return (&s[..i], units);
        }
        units += ch.len_utf16();
    }
    (s, units)
}

/// Words with following spaces as building blocks (`\S+\s*|\s+`).
fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let end = if word == 0 {
            rest.find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len())
        } else {
            word + rest[word..]
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len() - word)
        };
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    out
}

/// The lines of a box are collected here.
struct Lines<'m, M: Measure + ?Sized> {
    measure: &'m M,
    lines: Vec<Line>,
    top: f64,
}

impl<M: Measure + ?Sized> Lines<'_, M> {
    fn push(&mut self, frags: Vec<Frag>, empty_size: f64) {
        let sz = frags
            .iter()
            .map(|f| f.font.size)
            .reduce(f64::max)
            .unwrap_or(empty_size);
        let mut w: f64 = 0.0;
        for f in &frags {
            let trimmed = f.s.trim_end();
            let fw = if trimmed == f.s {
                f.w
            } else {
                self.measure.width(&f.font, trimmed)
            };
            w = w.max(f.x + fw);
        }
        self.lines.push(Line {
            frags,
            top: self.top,
            h: sz * LINE,
            base: self.top + sz,
            w,
            dx: 0.0,
        });
        self.top += sz * LINE;
    }
}

/// Lays out a box.
pub fn layout_text<M: Measure + ?Sized>(t: &Text, format: &TextFormat, measure: &M) -> Layout {
    let pad = format.pad(t.size);
    let max_w = format
        .width
        .map_or(f64::INFINITY, |w| (w - 2.0 * pad).max(8.0));
    let font_of = |r: &Run| RunFont::of(t.size, format, &r.style);

    // Split runs into paragraphs; every part gets a number, the same number = merge.
    let mut paras: Vec<Vec<Run>> = vec![Vec::new()];
    for r in &format.runs {
        for (k, part) in r.s.split('\n').enumerate() {
            if k > 0 {
                paras.push(Vec::new());
            }
            if !part.is_empty() {
                paras.last_mut().expect("mindestens ein Absatz").push(Run {
                    s: part.to_string(),
                    style: r.style.clone(),
                });
            }
        }
    }
    let info = parse_paras(&t.text);
    let mut out = Lines {
        measure,
        lines: Vec::new(),
        top: 0.0,
    };

    for (pi, pr) in paras.iter().enumerate() {
        if pr.is_empty() {
            let prev = if pi > 0 {
                paras[pi - 1].last()
            } else {
                format.runs.first()
            };
            out.push(Vec::new(), prev.and_then(|r| r.style.sz).unwrap_or(t.size));
            continue;
        }
        // Measure the prefix (indent + list marker): continuation lines start there.
        let mut hang = 0.0;
        if let Some(p) = info
            .get(pi)
            .filter(|p| max_w.is_finite() && (p.head > 0 || p.indent > 0))
        {
            let mut need = if p.head > 0 { p.head } else { p.indent };
            for r in pr {
                if need == 0 {
                    break;
                }
                let (part, units) = take_utf16(&r.s, need);
                hang += measure.width(&font_of(r), part);
                need = need.saturating_sub(units);
            }
            if hang > max_w * 0.6 {
                hang = 0.0;
            }
        }

        let mut frags: Vec<Frag> = Vec::new();
        let mut last_piece: Option<usize> = None;
        let (mut x, mut first) = (0.0, true);
        for (piece, r) in pr.iter().enumerate() {
            let font = font_of(r);
            for tok in tokens(&r.s) {
                let tw = measure.width(&font, tok);
                let core = measure.width(&font, tok.trim_end());
                if !frags.is_empty() && x + core > max_w {
                    out.push(std::mem::take(&mut frags), t.size);
                    (x, first, last_piece) = (hang, false, None);
                }
                // Drop spaces at the start of a line after a wrap.
                if frags.is_empty() && !first && tok.trim().is_empty() {
                    continue;
                }
                let new_frag = |s: &str, x: f64, w: f64| Frag {
                    s: s.to_string(),
                    x,
                    w,
                    style: r.style.clone(),
                    font,
                };
                if x + core > max_w && core > max_w - if first { 0.0 } else { hang } {
                    // Word too long: break it character by character.
                    let mut buf = String::new();
                    for ch in tok.chars() {
                        let mut next = buf.clone();
                        next.push(ch);
                        let bw = measure.width(&font, &next);
                        if !buf.is_empty() && x + bw > max_w {
                            frags.push(new_frag(&buf, x, measure.width(&font, &buf)));
                            out.push(std::mem::take(&mut frags), t.size);
                            (x, first) = (hang, false);
                            buf = ch.to_string();
                        } else {
                            buf = next;
                        }
                    }
                    if !buf.is_empty() {
                        let bw = measure.width(&font, &buf);
                        frags.push(new_frag(&buf, x, bw));
                        x += bw;
                    }
                    last_piece = Some(piece);
                    continue;
                }
                match frags.last_mut() {
                    Some(last) if last_piece == Some(piece) => {
                        last.s.push_str(tok);
                        last.w = measure.width(&font, &last.s);
                        x = last.x + last.w;
                    }
                    _ => {
                        frags.push(new_frag(tok, x, tw));
                        x += tw;
                    }
                }
                last_piece = Some(piece);
            }
        }
        out.push(frags, t.size);
    }

    let mut lines = out.lines;
    let content_w = if max_w.is_finite() {
        max_w
    } else {
        lines.iter().map(|l| l.w).fold(0.0, f64::max)
    };
    let align = format.align();
    for l in &mut lines {
        l.dx = match align {
            Align::Left => 0.0,
            Align::Center => (content_w - l.w) / 2.0,
            Align::Right => content_w - l.w,
        };
    }
    Layout {
        w: content_w + 2.0 * pad,
        h: (out.top + 2.0 * pad).max(format.height.unwrap_or(0.0)),
        pad,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// Every character = half the font size wide (like the web tests p67).
    fn m(font: &RunFont, s: &str) -> f64 {
        s.chars().count() as f64 * font.size * 0.5
    }

    fn tx(v: Value) -> Text {
        let mut base = json!({ "id": "t1", "x": 10, "y": 20, "size": 20, "c": -16777216 });
        base.as_object_mut()
            .unwrap()
            .extend(v.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    fn lay(v: Value) -> Layout {
        let t = tx(v);
        layout_text(&t, &TextFormat::read(&t), &m)
    }

    fn texts(l: &Layout) -> Vec<String> {
        l.lines
            .iter()
            .map(|l| l.frags.iter().map(|f| f.s.as_str()).collect())
            .collect()
    }

    #[test]
    fn minimum_height_adds_room_below_and_reads_back() {
        let mut t: Text = serde_json::from_value(serde_json::json!(
            {"id": "t", "text": "a", "x": 0, "y": 0, "size": 20, "c": 0}
        ))
        .unwrap();
        let plain = layout_text(&t, &TextFormat::read(&t), &EstimateMeasure).h;
        let mut f = TextFormat::read(&t);
        f.height = Some(plain + 50.0);
        f.write(&mut t);
        assert_eq!(t.extra["mh"], plain + 50.0);
        let f = TextFormat::read(&t);
        assert_eq!(layout_text(&t, &f, &EstimateMeasure).h, plain + 50.0);
        // Smaller than the text: the box stays as tall as the text.
        let mut small = f.clone();
        small.height = Some(1.0);
        assert_eq!(layout_text(&t, &small, &EstimateMeasure).h, plain);
    }
    #[test]
    fn ohne_formatierung_wie_bisher() {
        let l = lay(json!({ "text": "Hallo\nzweite Zeile" }));
        assert_eq!(l.pad, 0.0);
        assert_eq!(l.lines.len(), 2);
        assert_eq!((l.lines[0].base, l.lines[1].base), (20.0, 45.0));
        assert_eq!((l.w, l.h), (120.0, 50.0));
        assert_eq!((l.lines[0].dx, l.lines[0].frags[0].x), (0.0, 0.0));
    }

    #[test]
    fn breite_umbruch_und_ausrichtung() {
        let l = lay(json!({ "text": "eins zwei drei vier", "w": 100 }));
        assert_eq!(texts(&l), ["eins zwei ", "drei vier"]);
        assert_eq!(l.w, 100.0);
        let c = lay(json!({ "text": "ab cd efghij", "w": 80, "al": "c" }));
        assert_eq!(texts(&c), ["ab cd ", "efghij"]);
        assert_eq!((c.lines[0].dx, c.lines[1].dx), (15.0, 10.0));
        let r = lay(json!({ "text": "ab", "w": 80, "al": "r" }));
        assert_eq!(r.lines[0].dx, 60.0);
        let long = lay(json!({ "text": "abcdefghijkl", "w": 50 }));
        assert_eq!(texts(&long), ["abcde", "fghij", "kl"]);
    }

    #[test]
    fn listen_haengend_eingerueckt() {
        let l = lay(json!({ "text": "1. eins zwei drei", "w": 120 }));
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[1].frags[0].x, 30.0);
        let l2 = lay(json!({ "text": "   a. eins zwei drei", "w": 150 }));
        assert_eq!(l2.lines[1].frags[0].x, 60.0);
    }

    #[test]
    fn gemischte_groessen() {
        let l = lay(json!({ "text": "ab CD", "rt": [{ "s": "ab " }, { "s": "CD", "sz": 40 }] }));
        assert_eq!(l.lines[0].base, 40.0);
        assert_eq!(l.h, 50.0);
        assert_eq!(l.lines[0].frags[1].x, 30.0);
    }

    #[test]
    fn rahmen_innenabstand() {
        let l = lay(json!({ "text": "ab", "bd": { "w": 2, "c": 0, "s": "solid" } }));
        assert_eq!(l.pad, 8.0);
        assert_eq!(l.w, 20.0 + 2.0 * l.pad);
    }

    #[test]
    fn schrift_stueck_vor_feld() {
        let t = tx(
            json!({ "text": "ab", "f": "serif", "rt": [{ "s": "a" }, { "s": "b", "b": 1, "i": 1, "f": "hand", "sz": 30 }] }),
        );
        let f = TextFormat::read(&t);
        assert_eq!(
            RunFont::of(t.size, &f, &f.runs[0].style),
            RunFont {
                key: FontKey::Serif,
                size: 20.0,
                bold: false,
                italic: false
            }
        );
        assert_eq!(
            RunFont::of(t.size, &f, &f.runs[1].style),
            RunFont {
                key: FontKey::Hand,
                size: 30.0,
                bold: true,
                italic: true
            }
        );
    }

    #[test]
    fn leere_zeilen_und_link_treffer() {
        let t = tx(json!({
            "text": "a\n\nLink",
            "rt": [{ "s": "a\n\n" }, { "s": "Link", "href": "https://kritzel.ch" }]
        }));
        let l = layout_text(&t, &TextFormat::read(&t), &m);
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines[1].frags.len(), 0);
        assert_eq!(l.lines[2].top, 50.0);
        assert_eq!(
            l.href_at(&t, 10.0 + 5.0, 20.0 + 55.0),
            Some("https://kritzel.ch")
        );
        assert_eq!(l.href_at(&t, 10.0 + 5.0, 20.0 + 5.0), None);
    }

    #[test]
    fn schaetzung_wie_bisheriger_umriss() {
        let t = tx(json!({ "text": "Hallo\nWelt!!" }));
        let l = layout_text(&t, &TextFormat::read(&t), &EstimateMeasure);
        let b = l.bounds(&t);
        let old = crate::geom::element_bounds(&crate::model::Element::Text(t.clone())).unwrap();
        assert!((b.r - old.r).abs() < 1e-9 && (b.b - old.b).abs() < 1e-9);
    }
}
