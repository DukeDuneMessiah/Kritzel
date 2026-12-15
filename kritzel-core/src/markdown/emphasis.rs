//! Bold, italic and strikethrough switched on and off like in a word processor. A selection that holds the format
//! anywhere loses it there (what lies outside keeps it); a selection without it gets it. Markers are only moved where
//! the format changes, and new ones never cross the markers of other formats, so the text reads the same everywhere.

use super::{chars, lines, marker, Edit, Fences, Look, Marker};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

/// Which of the three formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Style {
    Bold,
    Italic,
    Strike,
}

impl Style {
    /// Does `look` have this format?
    fn of(self, look: Look) -> bool {
        match self {
            Style::Bold => look.bold,
            Style::Italic => look.italic,
            Style::Strike => look.strike,
        }
    }

    fn set(self, look: &mut Look, on: bool) {
        match self {
            Style::Bold => look.bold = on,
            Style::Italic => look.italic = on,
            Style::Strike => look.strike = on,
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Style::Bold => "**",
            Style::Italic => "*",
            Style::Strike => "~~",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Style(Style),
    /// A link: its text can hold formats, its address cannot.
    Link,
    /// Code, a picture, inline HTML: a whole that formats only from outside.
    Whole,
}

/// An inline element of the source: `outer` with its markers, `inner` its text.
#[derive(Clone, Debug)]
struct Element {
    kind: Kind,
    outer: Range<usize>,
    inner: Range<usize>,
}

/// An element still open while reading: its kind (`None`: one that does not matter here), source, text seen so far.
type Open = (Option<Kind>, Range<usize>, Option<Range<usize>>);

/// The parser options of the reading view.
fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

/// Every inline element of `text`, read as the reading view reads it.
fn elements(text: &str) -> Vec<Element> {
    let mut out = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let widen = |open: &mut Vec<Open>, range: &Range<usize>| {
        if let Some((_, _, inner)) = open.last_mut() {
            *inner = Some(match inner.take() {
                Some(seen) => seen.start.min(range.start)..seen.end.max(range.end),
                None => range.clone(),
            });
        }
    };
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                let kind = match tag {
                    Tag::Strong => Some(Kind::Style(Style::Bold)),
                    Tag::Emphasis => Some(Kind::Style(Style::Italic)),
                    Tag::Strikethrough => Some(Kind::Style(Style::Strike)),
                    Tag::Link { .. } => Some(Kind::Link),
                    Tag::Image { .. } => Some(Kind::Whole),
                    _ => None,
                };
                widen(&mut open, &range);
                open.push((kind, range, None));
            }
            Event::End(_) => {
                if let Some((Some(kind), outer, inner)) = open.pop() {
                    let inner = inner.unwrap_or(outer.start..outer.start);
                    out.push(Element { kind, outer, inner });
                }
            }
            Event::Code(_) | Event::InlineHtml(_) => {
                widen(&mut open, &range);
                out.push(Element {
                    kind: Kind::Whole,
                    outer: range.clone(),
                    inner: range,
                });
            }
            _ => widen(&mut open, &range),
        }
    }
    out
}

/// Start of the text of a line: after its quote, list and heading markers.
fn text_start(row: &str) -> usize {
    let mut at = 0;
    loop {
        match marker(&row[at..]).1 {
            Some((Marker::Quote, end)) if end > 0 => at += end,
            Some((_, end)) => return at + end,
            None => return at,
        }
    }
}

/// The parts of `range` that are text one can format: line by line, without line markers and code blocks.
fn texts(text: &str, range: &Range<usize>) -> Vec<Range<usize>> {
    let mut fences = Fences::default();
    let mut out = Vec::new();
    for line in lines(text) {
        let code = fences.step(&text[line.clone()]);
        if line.end < range.start || code {
            continue;
        }
        if line.start > range.end || line.start == range.end && !range.is_empty() {
            break;
        }
        let start = (line.start + text_start(&text[line.clone()])).max(range.start);
        let end = line.end.min(range.end);
        if start < end {
            out.push(start..end);
        }
    }
    out
}

fn overlap(a: &Range<usize>, b: &Range<usize>) -> Range<usize> {
    a.start.max(b.start)..a.end.min(b.end)
}

fn blank(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t'))
}

/// Toggles `style` on `range` (bytes); an empty selection toggles the word the cursor stands in, and the cursor stays
/// where it was in it. The selection keeps what it held. `None`: nothing to format there (no word at the cursor, or
/// only spaces selected).
///
/// Markdown cannot format every piece a word processor can: markers within a word only hold where no other marker
/// stands beside them (`b~~***old` does not end the bold), and a marker between a letter and a punctuation mark does
/// not open (`Hallo**,**`). Every result is read back as the reading view reads it; where the selection cannot be
/// formatted as it is, the whole words it touches are, and where even that fails the text stays as it is.
pub(super) fn toggle(text: &str, range: Range<usize>, style: Style) -> Option<Edit> {
    if text[range.clone()].trim().is_empty() {
        let at = range.start;
        if !range.is_empty() {
            return None;
        }
        let word = word_at(text, at)?;
        let Some(out) = [word.clone(), words(text, &word)]
            .into_iter()
            .find_map(|word| checked(text, word, style))
        else {
            let cursor = chars(&text[..at]);
            return Some(Edit {
                text: text.to_owned(),
                selection: cursor..cursor,
            });
        };
        // The cursor stays where it was in the word.
        let cursor = out.map(at, at == word.start);
        let cursor = chars(&out.text[..cursor]);
        return Some(Edit {
            text: out.text,
            selection: cursor..cursor,
        });
    }
    let Some(out) = [range.clone(), words(text, &range)]
        .into_iter()
        .find_map(|range| checked(text, range, style))
    else {
        return Some(Edit {
            text: text.to_owned(),
            selection: chars(&text[..range.start])..chars(&text[..range.end]),
        });
    };
    let range = out.range.clone();
    let start = out.map(range.start, true);
    // On one line the selection keeps to the text; over several it keeps the whole lines, markers included.
    let lines = text[range.clone()].contains('\n');
    let end = out.map(range.end, lines).max(start);
    let start_chars = chars(&out.text[..start]);
    Some(Edit {
        selection: start_chars..start_chars + chars(&out.text[start..end]),
        text: out.text,
    })
}

/// `range` grown to the whole words at its ends (up to spaces), markers included.
fn words(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start]
        .char_indices()
        .rev()
        .take_while(|(_, c)| !c.is_whitespace())
        .last()
        .map_or(range.start, |(i, _)| i);
    let end = range.end
        + text[range.end..]
            .chars()
            .take_while(|c| !c.is_whitespace())
            .map(char::len_utf8)
            .sum::<usize>();
    start..end
}

/// The change, if the reading view shows it as meant: the same text, `style` on the whole selection or off it
/// (spaces aside, which Markdown cannot format at the edges), everything else as before.
fn checked(text: &str, range: Range<usize>, style: Style) -> Option<Changed> {
    let out = change(text, range.clone(), style);
    let before = shown(text);
    let after = shown(&out.text);
    if before.len() != after.len() {
        return None;
    }
    let inside = |at: usize| out.range.start <= at && at < out.range.end;
    let on = !before
        .iter()
        .any(|(at, _, look)| inside(*at) && style.of(*look));
    let fits = before
        .iter()
        .zip(&after)
        .all(|((at, c, old), (_, d, new))| {
            let mut want = *old;
            if inside(*at) {
                style.set(&mut want, on);
            }
            c == d && *new == want
        });
    fits.then_some(out)
}

/// The characters the reading view shows (bytes, spaces left out), with their look.
fn shown(text: &str) -> Vec<(usize, char, Look)> {
    let mut out = Vec::new();
    let mut stack = vec![Look::default()];
    let mut add = |range: Range<usize>, look: Look| {
        for (i, c) in text[range.clone()].char_indices() {
            if !c.is_whitespace() {
                out.push((range.start + i, c, look));
            }
        }
    };
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        let look = *stack.last().unwrap_or(&Look::default());
        match event {
            Event::Start(tag) => stack.push(look.with(&tag)),
            Event::End(_) => {
                stack.pop();
            }
            Event::Code(_) => {
                let ticks = text[range.clone()]
                    .bytes()
                    .take_while(|b| *b == b'`')
                    .count();
                let inner = range.start + ticks..range.end - ticks;
                add(inner, Look { code: true, ..look });
            }
            Event::Text(_) | Event::InlineHtml(_) | Event::Html(_) => add(range, look),
            _ => {}
        }
    }
    out
}

/// The word around `at` (bytes), if the cursor stands in or at one.
fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| super::is_word(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = at
        + text[at..]
            .chars()
            .take_while(|c| super::is_word(*c))
            .map(char::len_utf8)
            .sum::<usize>();
    (start < end).then_some(start..end)
}

/// The text after a change, and what was inserted and deleted to get there.
struct Changed {
    text: String,
    /// The selection, widened over code or a picture it ended in.
    range: Range<usize>,
    /// Places in the old text where a marker was inserted, with its length.
    inserted: Vec<(usize, usize)>,
    deleted: Vec<Range<usize>>,
}

impl Changed {
    /// Where `at` of the old text lies in the new one. `after`: behind what was inserted right there.
    fn map(&self, at: usize, after: bool) -> usize {
        let plus: usize = self
            .inserted
            .iter()
            .filter(|(p, _)| *p < at || *p == at && after)
            .map(|(_, len)| len)
            .sum();
        let minus: usize = self
            .deleted
            .iter()
            .filter(|d| d.start < at)
            .map(|d| d.end.min(at) - d.start)
            .sum();
        at + plus - minus
    }
}

fn change(text: &str, range: Range<usize>, style: Style) -> Changed {
    let elements = elements(text);
    // A selection that ends inside code, a picture or HTML takes all of it.
    let mut range = range;
    for e in elements.iter().filter(|e| e.kind == Kind::Whole) {
        if e.outer.start < range.start && range.start < e.outer.end {
            range.start = e.outer.start;
        }
        if e.outer.start < range.end && range.end < e.outer.end {
            range.end = e.outer.end;
        }
    }
    let parts = texts(text, &range);
    let kind = Kind::Style(style);
    let ours: Vec<&Element> = elements.iter().filter(|e| e.kind == kind).collect();
    // Only the outermost; one inside another of its kind stays as it is.
    let ours: Vec<&Element> = ours
        .iter()
        .filter(|e| {
            !ours.iter().any(|o| {
                o.outer != e.outer && o.outer.start <= e.outer.start && e.outer.end <= o.outer.end
            })
        })
        .copied()
        .collect();
    let has = ours.iter().any(|e| {
        parts.iter().any(|p| {
            let o = overlap(&e.inner, p);
            o.start < o.end && !text[o].trim().is_empty()
        })
    });
    // The elements of this format whose markers are rewritten: those in the selection, and when it is switched on,
    // those right beside it, which grow together with it.
    let touches = |e: &Element| {
        parts.iter().any(|p| {
            let o = overlap(&e.outer, p);
            o.start < o.end
                || !has
                    && (e.outer.end <= p.start && blank(&text[e.outer.end..p.start])
                        || p.end <= e.outer.start && blank(&text[p.end..e.outer.start]))
        })
    };
    let changed: Vec<&Element> = ours.iter().copied().filter(|e| touches(e)).collect();
    let deleted: Vec<Range<usize>> = changed
        .iter()
        .flat_map(|e| [e.outer.start..e.inner.start, e.inner.end..e.outer.end])
        .filter(|d| !d.is_empty())
        .collect();
    let gone = |at: usize| deleted.iter().any(|d| d.start <= at && at < d.end);

    // Where the format is to be after the change.
    let mut covered: Vec<Range<usize>> = changed.iter().map(|e| e.inner.clone()).collect();
    if has {
        covered = covered
            .into_iter()
            .flat_map(|c| {
                let mut kept = vec![c];
                for p in &parts {
                    kept = kept
                        .into_iter()
                        .flat_map(|k| [k.start..k.end.min(p.start), k.start.max(p.end)..k.end])
                        .filter(|k| k.start < k.end)
                        .collect();
                }
                kept
            })
            .collect();
    } else {
        covered.extend(parts.iter().cloned());
    }
    covered.sort_by_key(|c| c.start);
    // Pieces that only spaces or vanishing markers separate grow into one.
    let mut joined: Vec<Range<usize>> = Vec::new();
    for c in covered {
        let grows = joined.last().is_some_and(|last: &Range<usize>| {
            (last.end..c.start).all(|i| gone(i) || matches!(text.as_bytes()[i], b' ' | b'\t'))
        });
        if let (true, Some(last)) = (grows, joined.last_mut()) {
            last.end = last.end.max(c.end);
            continue;
        }
        joined.push(c);
    }
    // Pieces must not cross the markers of other elements.
    let others: Vec<&Element> = elements
        .iter()
        .filter(|e| e.kind != Kind::Whole && !changed.iter().any(|c| c.outer == e.outer))
        .collect();
    let mut pieces = Vec::new();
    for piece in joined {
        cut(piece, &others, &mut pieces);
    }
    let mut inserted = Vec::new();
    let mark = style.mark();
    for piece in pieces {
        // Spaces and vanishing markers at the edges stay outside.
        let bytes = text.as_bytes();
        let (mut start, mut end) = (piece.start, piece.end);
        while start < end && (gone(start) || bytes[start].is_ascii_whitespace()) {
            start += 1;
        }
        while end > start && (gone(end - 1) || bytes[end - 1].is_ascii_whitespace()) {
            end -= 1;
        }
        if start < end && !text[start..end].trim().is_empty() {
            inserted.push((start, mark.len()));
            inserted.push((end, mark.len()));
        }
    }
    let mut out = String::with_capacity(text.len() + inserted.len() * 2);
    let mut at = 0;
    let mut cuts: Vec<(usize, usize, bool)> = deleted
        .iter()
        .map(|d| (d.start, d.end, false))
        .chain(inserted.iter().map(|(p, _)| (*p, *p, true)))
        .collect();
    cuts.sort_by_key(|(s, _, insert)| (*s, *insert));
    for (start, end, insert) in cuts {
        out.push_str(&text[at..start.max(at)]);
        at = at.max(start);
        if insert {
            out.push_str(mark);
        } else {
            at = at.max(end);
        }
    }
    out.push_str(&text[at..]);
    Changed {
        text: out,
        range,
        inserted,
        deleted,
    }
}

/// Splits `piece` where it reaches into another element without taking all of it: the parts before, inside the text
/// of, and after that element get their own markers.
fn cut(piece: Range<usize>, others: &[&Element], out: &mut Vec<Range<usize>>) {
    if piece.start >= piece.end {
        return;
    }
    let crossed = others.iter().find(|e| {
        let o = overlap(&e.outer, &piece);
        o.start < o.end && !(piece.start <= e.outer.start && e.outer.end <= piece.end)
    });
    let Some(e) = crossed else {
        out.push(piece);
        return;
    };
    let inside = overlap(&e.inner, &piece);
    // Inside the element a piece crossing it again is cut there as well; others outside the element do not matter.
    let within: Vec<&Element> = others
        .iter()
        .copied()
        .filter(|o| {
            o.outer != e.outer && e.inner.start <= o.outer.start && o.outer.end <= e.inner.end
        })
        .collect();
    cut(piece.start..piece.end.min(e.outer.start), others, out);
    cut(inside, &within, out);
    cut(piece.start.max(e.outer.end)..piece.end, others, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::byte_at;

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) % n as u64) as usize
        }
    }

    /// Any selection, pressed with any of the three formats in any order, keeps the text as it reads: the result is
    /// what was meant for the selection or its whole words (`checked`), or nothing changes; the selection stays on it.
    #[test]
    fn any_selection_formats_as_meant_or_stays() {
        let start = "Hallo, dies ist ein testfeld. Hier will ich bold machen. hier kursiv. usw";
        let styles = [Style::Bold, Style::Italic, Style::Strike];
        let (mut kept, mut words_used) = (0, 0);
        for seed in 0..400u64 {
            let mut rng = Rng(seed);
            let mut text = start.to_owned();
            let mut sel: Option<Range<usize>> = None;
            for step in 0..14 {
                let visible: String = shown(&text).iter().map(|(_, c, _)| *c).collect();
                assert_eq!(
                    visible,
                    start.replace(' ', ""),
                    "seed {seed} step {step}: {text:?}"
                );
                let n = text.chars().count();
                let range = match sel.clone() {
                    Some(s) if rng.below(2) == 0 => s,
                    _ => {
                        let a = rng.below(n);
                        a..a + rng.below(n - a + 1)
                    }
                };
                let style = styles[rng.below(3)];
                let bytes = byte_at(&text, range.start)..byte_at(&text, range.end);
                let Some(edit) = toggle(&text, bytes.clone(), style) else {
                    sel = None;
                    continue;
                };
                let context =
                    format!("seed {seed} step {step}: {style:?} on {range:?} of {text:?}");
                if edit.text == text {
                    kept += 1;
                } else if range.is_empty() {
                    assert!(
                        word_at(&text, bytes.start).is_some_and(|w| checked(
                            &text,
                            w.clone(),
                            style
                        )
                        .or_else(|| checked(&text, words(&text, &w), style))
                        .is_some_and(|c| c.text == edit.text)),
                        "{context}"
                    );
                } else {
                    let exact = checked(&text, bytes.clone(), style).map(|c| c.text);
                    if exact.as_ref() != Some(&edit.text) {
                        words_used += 1;
                        let wide = checked(&text, words(&text, &bytes), style).map(|c| c.text);
                        assert_eq!(wide.as_ref(), Some(&edit.text), "{context}");
                    }
                    // The selection holds the same shown characters.
                    let held = |t: &str, r: Range<usize>| -> String {
                        let r = byte_at(t, r.start)..byte_at(t, r.end);
                        shown(t)
                            .iter()
                            .filter(|(at, ..)| r.contains(at))
                            .map(|(_, c, _)| *c)
                            .collect()
                    };
                    if exact.is_some() {
                        assert_eq!(
                            held(&edit.text, edit.selection.clone()),
                            held(&text, range.clone()),
                            "{context}"
                        );
                    }
                }
                text = edit.text;
                sel = Some(edit.selection);
            }
        }
        println!("kept {kept}, widened to words {words_used}");
    }
}
