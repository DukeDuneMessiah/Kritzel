//! Highlights and copies text from the PDF as in the legacy Android app and the legacy web app (`pdftext.ts`, W-5):
//! dragging from the start to the end point highlights the characters in between in reading order, the text comes
//! out with spaces and line breaks as in the PDF, the highlight as one rectangle per line.
//! Pure logic without a PDF reader: `pdf::page_text_layout` provides the characters with their positions.

use crate::geom::Bounds;
use std::ops::Range;

/// Text of a PDF page with the position of every character.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    /// Page text in reading order, with spaces and line breaks.
    pub text: String,
    /// Characters in reading order: position in the text and frame.
    pub glyphs: Vec<TextGlyph>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextGlyph {
    pub range: Range<usize>,
    pub bounds: Bounds,
}

/// Highlighted characters `start..=end` (indices into `glyphs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: usize,
    pub end: usize,
}

fn distance(b: &Bounds, x: f64, y: f64) -> f64 {
    let dx = if x < b.l {
        b.l - x
    } else if x > b.r {
        x - b.r
    } else {
        0.0
    };
    let dy = if y < b.t {
        b.t - y
    } else if y > b.b {
        y - b.b
    } else {
        0.0
    };
    dx.hypot(dy)
}

impl PageText {
    /// The same page with frames in other coordinates: `map` maps a frame (e.g. from fractions of the
    /// PDF page to notebook points).
    pub fn mapped(&self, map: impl Fn(Bounds) -> Bounds) -> Self {
        Self {
            text: self.text.clone(),
            glyphs: self
                .glyphs
                .iter()
                .map(|g| TextGlyph {
                    range: g.range.clone(),
                    bounds: map(g.bounds),
                })
                .collect(),
        }
    }

    fn visible(&self, i: usize) -> bool {
        self.text
            .get(self.glyphs[i].range.clone())
            .is_some_and(|s| !s.trim().is_empty())
    }

    /// Visible character closest to the point, at most `max_distance` away.
    pub fn nearest(&self, x: f64, y: f64, max_distance: f64) -> Option<usize> {
        let mut best = None;
        let mut best_distance = max_distance;
        for (i, g) in self.glyphs.iter().enumerate() {
            if !self.visible(i) || !g.bounds.is_valid() {
                continue;
            }
            let d = distance(&g.bounds, x, y);
            if d < best_distance || (d == 0.0 && best.is_none()) {
                best_distance = d;
                best = Some(i);
            }
        }
        best
    }

    /// Highlight from point `a` to point `b` (any order). `None` if no text is close enough.
    /// If a point lies in the right half of a character, that character is still included or no longer included
    /// (as when selecting with the mouse), so a single character can be highlighted precisely.
    pub fn select(&self, a: (f64, f64), b: (f64, f64), max_distance: f64) -> Option<Selection> {
        let ia = self.nearest(a.0, a.1, max_distance)?;
        let ib = self.nearest(b.0, b.1, max_distance)?;
        let ((i, pa), (j, pb)) = if ia <= ib {
            ((ia, a), (ib, b))
        } else {
            ((ib, b), (ia, a))
        };
        let past = |k: usize, x: f64| {
            let g = &self.glyphs[k].bounds;
            x > (g.l + g.r) / 2.0
        };
        let mut start = i;
        let mut end = j;
        // Start right of the character center: only the next character.
        if past(i, pa.0) && i < j {
            start = i + 1;
        }
        // End left of the character center: the character is no longer included.
        if !past(j, pb.0) && j > start {
            end = j - 1;
        }
        if i == j && (pa.0 - pb.0).abs() < 1e-9 && (pa.1 - pb.1).abs() < 1e-9 {
            return None;
        }
        (start <= end).then_some(Selection { start, end })
    }

    /// The whole word around the highlighted characters (up to the next space or line end).
    pub fn word_around(&self, sel: Selection) -> Selection {
        let mut start = sel.start.min(self.glyphs.len().saturating_sub(1));
        let mut end = sel.end.min(self.glyphs.len().saturating_sub(1));
        // Spaces and line breaks can be their own characters or only exist as a gap in the text between two characters.
        let joined = |a: usize, b: usize| {
            self.visible(a)
                && self.visible(b)
                && self
                    .text
                    .get(self.glyphs[a].range.end..self.glyphs[b].range.start)
                    .is_some_and(|gap| !gap.chars().any(char::is_whitespace))
        };
        while start > 0 && joined(start - 1, start) {
            start -= 1;
        }
        while end + 1 < self.glyphs.len() && joined(end, end + 1) {
            end += 1;
        }
        Selection { start, end }
    }

    /// Highlighted text: excerpt of the page text, lines without superfluous spaces.
    pub fn text_of(&self, sel: Selection) -> String {
        let Some(range) = self.range_of(sel) else {
            return String::new();
        };
        self.text[range]
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string()
    }

    fn range_of(&self, sel: Selection) -> Option<Range<usize>> {
        let first = self.glyphs.get(sel.start)?;
        let last = self.glyphs.get(sel.end)?;
        let range = first.range.start..last.range.end;
        self.text.get(range.clone()).map(|_| range)
    }

    /// Rectangles of the highlight, one per line (contiguous, overlapping characters).
    pub fn rects_of(&self, sel: Selection) -> Vec<Bounds> {
        let mut out = Vec::new();
        let mut line: Option<Bounds> = None;
        for i in sel.start..=sel.end.min(self.glyphs.len().saturating_sub(1)) {
            if !self.visible(i) {
                continue;
            }
            let b = self.glyphs[i].bounds;
            if let Some(current) = line {
                let overlap = current.b.min(b.b) - current.t.max(b.t);
                let height = (current.b - current.t).max(b.b - b.t);
                let gap = (b.l - current.r).max(current.l - b.r);
                if overlap > 0.25 * (current.b - current.t).min(b.b - b.t) && gap < height * 3.0 {
                    line = Some(current.union(b));
                    continue;
                }
                out.push(current);
            }
            line = Some(b);
        }
        out.extend(line);
        out
    }

    /// Text of all characters whose center lies in the rectangle. The spaces of the page text go in between,
    /// and a line break between characters from different lines.
    pub fn text_in(&self, rect: Bounds) -> String {
        let mut out = String::new();
        let mut prev: Option<usize> = None;
        for i in 0..self.glyphs.len() {
            let b = self.glyphs[i].bounds;
            let (cx, cy) = ((b.l + b.r) / 2.0, (b.t + b.b) / 2.0);
            if !self.visible(i) || cx < rect.l || cx > rect.r || cy < rect.t || cy > rect.b {
                continue;
            }
            if let Some(p) = prev {
                let a = self.glyphs[p].bounds;
                let height = (a.b - a.t).max(b.b - b.t);
                let between = self
                    .text
                    .get(self.glyphs[p].range.end..self.glyphs[i].range.start)
                    .unwrap_or("");
                if ((a.t + a.b) / 2.0 - cy).abs() > 0.5 * height {
                    out.push('\n');
                } else if p + 1 != i || !between.is_empty() {
                    out.push(' ');
                }
            }
            out.push_str(&self.text[self.glyphs[i].range.clone()]);
            prev = Some(i);
        }
        out.lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Highlight rectangles for every case- and whitespace-insensitive occurrence of `raw`, one rectangle per line.
    pub fn match_bounds(&self, raw: &str) -> Vec<Bounds> {
        let query = crate::search::normalize_query(raw);
        if query.is_empty() || self.glyphs.is_empty() {
            return Vec::new();
        }
        let mut folded = String::new();
        let mut offsets = Vec::new();
        for (source, ch) in self.text.char_indices() {
            if ch.is_whitespace() {
                if folded.is_empty() || folded.ends_with(' ') {
                    continue;
                }
                offsets.push((folded.len(), source));
                folded.push(' ');
            } else {
                offsets.push((folded.len(), source));
                folded.extend(ch.to_lowercase());
            }
        }
        offsets.push((folded.len(), self.text.len()));
        let mut out = Vec::new();
        for (at, _) in folded.match_indices(&query) {
            let start = offsets.partition_point(|(f, _)| *f <= at).saturating_sub(1);
            let end = offsets.partition_point(|(f, _)| *f < at + query.len());
            let source = offsets[start].1..offsets[end].1;
            let first = self
                .glyphs
                .partition_point(|glyph| glyph.range.end <= source.start);
            let last = self
                .glyphs
                .partition_point(|glyph| glyph.range.start < source.end);
            if first < last {
                out.extend(self.rects_of(Selection {
                    start: first,
                    end: last - 1,
                }));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two lines "Hallo Welt" and "Zweite", characters 10 wide, 20 high.
    fn page() -> PageText {
        let mut text = String::new();
        let mut glyphs = Vec::new();
        for (row, line) in ["Hallo Welt", "Zweite"].iter().enumerate() {
            if row > 0 {
                text.push('\n');
            }
            for (col, ch) in line.chars().enumerate() {
                let start = text.len();
                text.push(ch);
                let (x, y) = (10.0 + col as f64 * 10.0, 10.0 + row as f64 * 30.0);
                glyphs.push(TextGlyph {
                    range: start..text.len(),
                    bounds: Bounds {
                        l: x,
                        t: y,
                        r: x + 10.0,
                        b: y + 20.0,
                    },
                });
            }
        }
        PageText { text, glyphs }
    }

    #[test]
    fn dragging_over_a_word_selects_it() {
        let p = page();
        // From the left half of the "W" into the right half of the "t".
        let sel = p.select((72.0, 20.0), (108.0, 20.0), 20.0).unwrap();
        assert_eq!(p.text_of(sel), "Welt");
        assert_eq!(
            p.rects_of(sel),
            [Bounds {
                l: 70.0,
                t: 10.0,
                r: 110.0,
                b: 30.0
            }]
        );
        // Dragged backwards: the same.
        assert_eq!(p.select((108.0, 20.0), (72.0, 20.0), 20.0), Some(sel));
    }

    #[test]
    fn a_selection_over_two_lines_keeps_the_line_break_and_gives_one_rect_per_line() {
        let p = page();
        let sel = p.select((12.0, 20.0), (48.0, 50.0), 20.0).unwrap();
        assert_eq!(p.text_of(sel), "Hallo Welt\nZwei");
        assert_eq!(p.rects_of(sel).len(), 2);
    }

    #[test]
    fn far_from_any_text_or_a_mere_tap_selects_nothing() {
        let p = page();
        assert_eq!(p.select((500.0, 500.0), (600.0, 600.0), 20.0), None);
        assert_eq!(p.select((22.0, 20.0), (22.0, 20.0), 20.0), None);
        assert_eq!(
            PageText::default().select((0.0, 0.0), (5.0, 5.0), 20.0),
            None
        );
    }

    #[test]
    fn text_inside_a_rectangle_and_mapped_coordinates() {
        let p = page();
        assert_eq!(
            p.text_in(Bounds {
                l: 65.0,
                t: 0.0,
                r: 200.0,
                b: 35.0
            }),
            "Welt"
        );
        // Two lines: only the characters in the frame, none in between.
        assert_eq!(
            p.text_in(Bounds {
                l: 0.0,
                t: 0.0,
                r: 42.0,
                b: 60.0
            }),
            "Hal\nZwe"
        );
        let scaled = p.mapped(|b| Bounds {
            l: b.l * 2.0,
            t: b.t * 2.0,
            r: b.r * 2.0,
            b: b.b * 2.0,
        });
        let sel = scaled.select((144.0, 40.0), (216.0, 40.0), 40.0).unwrap();
        assert_eq!(scaled.text_of(sel), "Welt");
    }
}

#[cfg(test)]
mod word_tests {
    use super::*;

    #[test]
    fn a_word_extends_to_the_spaces_around_it() {
        let text = "ab cde f";
        let glyphs: Vec<_> = (0..text.len())
            .map(|i| TextGlyph {
                range: i..i + 1,
                bounds: Bounds {
                    l: i as f64 * 10.0,
                    t: 0.0,
                    r: i as f64 * 10.0 + 9.0,
                    b: 10.0,
                },
            })
            .collect();
        let page = PageText {
            text: text.into(),
            glyphs,
        };
        let word = page.word_around(Selection { start: 4, end: 4 });
        assert_eq!((word.start, word.end), (3, 5));
        assert_eq!(page.text_of(word), "cde");
    }
}

#[cfg(test)]
mod word_gap_tests {
    use super::*;

    /// Spaces only exist as a gap in the text, not as their own character.
    #[test]
    fn spaces_between_glyph_ranges_end_the_word() {
        let text = "ab cd";
        let ranges = [0..1, 1..2, 3..4, 4..5];
        let glyphs: Vec<_> = ranges
            .iter()
            .enumerate()
            .map(|(i, r)| TextGlyph {
                range: r.clone(),
                bounds: Bounds {
                    l: i as f64 * 10.0,
                    t: 0.0,
                    r: i as f64 * 10.0 + 9.0,
                    b: 10.0,
                },
            })
            .collect();
        let page = PageText {
            text: text.into(),
            glyphs,
        };
        let word = page.word_around(Selection { start: 2, end: 2 });
        assert_eq!(page.text_of(word), "cd");
        assert_eq!(
            page.text_of(page.word_around(Selection { start: 1, end: 1 })),
            "ab"
        );
    }
}
