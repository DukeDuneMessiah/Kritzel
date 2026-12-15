//! How the text of one block looks while it is written in: read with pulldown-cmark like the reading view and the
//! format buttons, so formats nest (`~~**bold *and italic***~~`) and a marker is hidden exactly where the reading view
//! does not show it.

use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

/// The look of a piece of text. Formats combine; a marker (`**`, `` ` ``, `](url)` …) only formats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub mark: bool,
}

impl Look {
    const MARK: Look = Look {
        bold: false,
        italic: false,
        strike: false,
        code: false,
        link: false,
        mark: true,
    };

    pub(super) fn with(mut self, tag: &Tag) -> Look {
        match tag {
            Tag::Strong => self.bold = true,
            Tag::Emphasis => self.italic = true,
            Tag::Strikethrough => self.strike = true,
            Tag::Link { .. } | Tag::Image { .. } => self.link = true,
            _ => {}
        }
        self
    }
}

/// Every line is read behind a no-break space: the text of a block is never a heading, list or code block of its own,
/// and for its markers the space counts as the start of a line.
const LEAD: char = '\u{a0}';

/// The text of a block (without its line markers) as consecutive pieces with their look, byte ranges without gaps.
pub fn inline_looks(text: &str) -> Vec<(Range<usize>, Look)> {
    if text.is_empty() {
        return Vec::new();
    }
    // The text that is parsed, and for each of its bytes the byte of `text` (`None`: a lead space).
    let mut source = String::with_capacity(text.len() + 8);
    let mut origin: Vec<Option<usize>> = Vec::with_capacity(text.len() + 8);
    let mut at = 0;
    for row in text.split('\n') {
        if at > 0 {
            origin.push(Some(at - 1));
            source.push('\n');
        }
        source.push(LEAD);
        origin.extend(std::iter::repeat_n(None, LEAD.len_utf8()));
        origin.extend((at..at + row.len()).map(Some));
        source.push_str(row);
        at += row.len() + 1;
    }
    debug_assert_eq!(origin.len(), source.len());

    let mut looks: Vec<Option<Look>> = vec![None; text.len()];
    let mut set = |range: Range<usize>, look: Look| {
        for at in range {
            if let Some(Some(byte)) = origin.get(at) {
                looks[*byte] = Some(look);
            }
        }
    };
    let mut stack = vec![Look::default()];
    let options = Options::ENABLE_STRIKETHROUGH;
    for (event, range) in Parser::new_ext(&source, options).into_offset_iter() {
        let look = *stack.last().unwrap_or(&Look::default());
        match event {
            Event::Start(tag) => stack.push(look.with(&tag)),
            Event::End(_) => {
                stack.pop();
            }
            Event::Code(_) => {
                let ticks = source[range.clone()]
                    .bytes()
                    .take_while(|b| *b == b'`')
                    .count();
                let inner = range.start + ticks..range.end - ticks;
                set(range.start..inner.start, Look::MARK);
                set(inner.end..range.end, Look::MARK);
                set(inner, Look { code: true, ..look });
            }
            Event::Text(_)
            | Event::InlineHtml(_)
            | Event::Html(_)
            | Event::SoftBreak
            | Event::HardBreak => set(range, look),
            _ => {}
        }
    }
    // Plain web addresses are links, as in the reading view.
    for url in crate::markdown_doc::web_addresses(text) {
        let plain = looks[url.clone()]
            .iter()
            .all(|l| l.is_some_and(|l| !l.code && !l.link && !l.mark));
        if plain {
            for look in looks[url].iter_mut().flatten() {
                look.link = true;
            }
        }
    }

    // What the parser skips is a marker, unless it is a space (at the end of a line, before a line break).
    let bytes = text.as_bytes();
    let mut out: Vec<(Range<usize>, Look)> = Vec::new();
    for (at, look) in looks.into_iter().enumerate() {
        let look = look.unwrap_or(if bytes[at].is_ascii_whitespace() {
            Look::default()
        } else {
            Look::MARK
        });
        match out.last_mut() {
            Some((range, last)) if *last == look => range.end = at + 1,
            _ => out.push((at..at + 1, look)),
        }
    }
    // Pieces end on character boundaries: all bytes of a character get the same look.
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces as (text, flags): b bold, i italic, s strike, c code, l link, m marker.
    fn pieces(text: &str) -> Vec<(&str, String)> {
        inline_looks(text)
            .into_iter()
            .map(|(range, l)| {
                let flags = [
                    (l.bold, 'b'),
                    (l.italic, 'i'),
                    (l.strike, 's'),
                    (l.code, 'c'),
                    (l.link, 'l'),
                    (l.mark, 'm'),
                ]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, c)| *c)
                .collect();
                (&text[range], flags)
            })
            .collect()
    }

    fn p(text: &str, flags: &str) -> (&'static str, String) {
        (
            Box::leak(text.to_owned().into_boxed_str()),
            flags.to_owned(),
        )
    }

    #[test]
    fn formats_nest() {
        assert_eq!(
            pieces("~~a **b *c* d**~~"),
            [
                p("~~", "m"),
                p("a ", "s"),
                p("**", "m"),
                p("b ", "bs"),
                p("*", "m"),
                p("c", "bis"),
                p("*", "m"),
                p(" d", "bs"),
                p("**~~", "m"),
            ]
        );
        assert_eq!(
            pieces("***x***"),
            [p("***", "m"), p("x", "bi"), p("***", "m")]
        );
        // What the format buttons write where two formats meet.
        assert_eq!(
            pieces("***c**d*"),
            [
                p("***", "m"),
                p("c", "bi"),
                p("**", "m"),
                p("d", "i"),
                p("*", "m")
            ]
        );
    }

    #[test]
    fn code_links_and_plain_text() {
        assert_eq!(
            pieces("a `x` [l](u) https://a.ch."),
            [
                p("a ", ""),
                p("`", "m"),
                p("x", "c"),
                p("`", "m"),
                p(" ", ""),
                p("[", "m"),
                p("l", "l"),
                p("](u)", "m"),
                p(" ", ""),
                p("https://a.ch", "l"),
                p(".", ""),
            ]
        );
        // Unclosed markers are text, and a block's text never becomes a heading, list or code block.
        assert_eq!(pieces("**ab"), [p("**ab", "")]);
        assert_eq!(pieces("# a"), [p("# a", "")]);
        assert_eq!(pieces("- a\n1. b"), [p("- a\n1. b", "")]);
        assert_eq!(pieces("    a"), [p("    a", "")]);
        assert_eq!(
            pieces("_a_ b"),
            [p("_", "m"), p("a", "i"), p("_", "m"), p(" b", "")]
        );
        // Spaces at the end of a line and line breaks stay text.
        assert_eq!(
            pieces("a  \n*b*"),
            [p("a  \n", ""), p("*", "m"), p("b", "i"), p("*", "m")]
        );
        assert_eq!(
            pieces("ü **ö**"),
            [p("ü ", ""), p("**", "m"), p("ö", "b"), p("**", "m")]
        );
    }
}
