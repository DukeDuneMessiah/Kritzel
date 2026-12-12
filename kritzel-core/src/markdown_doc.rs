//! A Markdown text as a flat list of blocks, ready to draw. The reading view of a note and its card in a notebook
//! (`markdown_card`) both draw this list, so they always agree on what a text means.

use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::{collections::HashMap, ops::Range};

/// Text with one look. A `\n` in it is a line break.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    Number(u64),
    /// Check box; `at` is the place of `[ ]` in the source in bytes.
    Task {
        done: bool,
        at: Range<usize>,
    },
}

/// Side on which the cells of a table column line up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Heading {
        level: u8,
        /// Target of links within the note (`#like-on-github`).
        slug: String,
        spans: Vec<Span>,
    },
    Text(Vec<Span>),
    Code(String),
    /// First row: the header.
    Table {
        align: Vec<Align>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Image {
        src: String,
        alt: String,
    },
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// How many lists and quotes the block lies in.
    pub lists: usize,
    pub quotes: usize,
    /// Only on the first block of a list entry.
    pub marker: Option<Marker>,
    pub body: Body,
    /// Start in the source in bytes.
    pub at: usize,
    /// Target of links within the note other than headings: `fn-<name>` on the first block of a footnote.
    pub anchor: Option<String>,
}

pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// Name of a heading as a link target like on GitHub: lowercase, spaces as `-`, without punctuation.
pub fn slug(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// Ticks or clears the check box at `at` (see [`Marker::Task`]). `None` if the text has changed since.
pub fn toggle(text: &str, at: &Range<usize>) -> Option<String> {
    let next = match text.get(at.clone())? {
        "[ ]" => "[x]",
        "[x]" | "[X]" => "[ ]",
        _ => return None,
    };
    let mut out = text.to_owned();
    out.replace_range(at.clone(), next);
    Some(out)
}

/// Path of a file a link or picture names, with `%20` and the like resolved. `None` for web addresses and targets within
/// the note.
pub fn local_path(target: &str) -> Option<String> {
    let target = target.strip_prefix("file://").unwrap_or(target);
    let scheme = target.split_once(':').map_or("", |(scheme, _)| scheme);
    // One letter is a Windows drive.
    if target.is_empty() || target.starts_with('#') || scheme.len() > 1 && !scheme.contains('/') {
        return None;
    }
    let path = target.split('#').next().unwrap_or(target).as_bytes();
    let mut out = Vec::with_capacity(path.len());
    let mut i = 0;
    while i < path.len() {
        let hex = path
            .get(i + 1..i + 3)
            .filter(|_| path[i] == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(hex.unwrap_or(path[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).ok()
}

/// Text of an HTML block without its tags and comments.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let end = if rest[start..].starts_with("<!--") {
            rest[start..].find("-->").map(|i| i + 3)
        } else {
            rest[start..].find('>').map(|i| i + 1)
        };
        rest = end.map_or("", |end| &rest[start + end..]);
    }
    out.push_str(rest);
    out.trim().to_owned()
}

/// Plain web addresses become links, as on GitHub.
fn push_linked(out: &mut Vec<Span>, span: Span) {
    let mut rest = span.text.as_str();
    let mut done = 0;
    while let Some(found) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| rest[done..].find(scheme).map(|i| i + done))
        .min()
    {
        let starts_word = rest[..found]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let len = rest[found..]
            .find(|c: char| c.is_whitespace() || "<>\"".contains(c))
            .unwrap_or(rest.len() - found);
        let url = rest[found..found + len].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        if !starts_word || url.ends_with("//") {
            done = found + len;
            continue;
        }
        if found > 0 {
            out.push(Span {
                text: rest[..found].into(),
                ..span.clone()
            });
        }
        out.push(Span {
            text: url.into(),
            link: Some(url.into()),
            ..span.clone()
        });
        rest = &rest[found + url.len()..];
        done = 0;
    }
    if !rest.is_empty() {
        out.push(Span {
            text: rest.into(),
            ..span.clone()
        });
    }
}

#[derive(Default)]
struct Builder {
    out: Vec<Block>,
    spans: Vec<Span>,
    lists: Vec<Option<u64>>,
    quotes: usize,
    marker: Option<Marker>,
    heading: Option<u8>,
    slugs: HashMap<String, usize>,
    at: usize,
    /// Footnote number by name, in the order of the first reference.
    notes: HashMap<String, u64>,
    /// Footnote being read: its name and the first of its blocks in `out`.
    note: Option<(String, usize)>,
    /// Finished footnotes, shown at the end of the note.
    note_blocks: Vec<(String, Vec<Block>)>,
}

impl Builder {
    fn push(&mut self, body: Body) {
        self.out.push(Block {
            lists: self.lists.len(),
            quotes: self.quotes,
            marker: self.marker.take(),
            body,
            at: self.at,
            anchor: None,
        });
    }

    /// Number of footnote `name` (a new one gets the next number).
    fn note_number(&mut self, name: &str) -> u64 {
        let next = self.notes.len() as u64 + 1;
        *self.notes.entry(name.to_owned()).or_insert(next)
    }

    /// The footnotes at the end of the note, below a rule, numbered like their references (like GitHub).
    fn finish(mut self, end: usize) -> Vec<Block> {
        if self.note_blocks.is_empty() {
            return self.out;
        }
        let mut notes = std::mem::take(&mut self.note_blocks);
        for (name, _) in &notes {
            self.note_number(name);
        }
        notes.sort_by_key(|(name, _)| self.notes[name]);
        self.at = end;
        self.push(Body::Rule);
        for (name, mut blocks) in notes {
            let number = self.notes[&name];
            for block in &mut blocks {
                block.lists += 1;
            }
            if blocks.is_empty() {
                blocks.push(Block {
                    lists: 1,
                    quotes: 0,
                    marker: None,
                    body: Body::Text(Vec::new()),
                    at: end,
                    anchor: None,
                });
            }
            blocks[0].marker = Some(Marker::Number(number));
            blocks[0].anchor = Some(footnote_anchor(&name));
            self.out.extend(blocks);
        }
        self.out
    }

    /// Ends the running text.
    fn flush(&mut self) {
        if self.spans.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        let body = match self.heading {
            Some(level) => {
                let name = slug(&plain(&spans));
                let seen = self.slugs.entry(name.clone()).or_default();
                *seen += 1;
                let slug = if *seen == 1 {
                    name
                } else {
                    format!("{name}-{}", *seen - 1)
                };
                Body::Heading { level, slug, spans }
            }
            None => Body::Text(spans),
        };
        self.push(body);
    }
}

/// Link target of a footnote within the note.
fn footnote_anchor(name: &str) -> String {
    format!("fn-{}", slug(name))
}

pub fn parse(text: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut b = Builder::default();
    let (mut bold, mut italic, mut strike) = (0u32, 0u32, 0u32);
    let mut link: Option<String> = None;
    let mut code: Option<String> = None;
    let mut html = String::new();
    let mut table: Option<Vec<Vec<Vec<Span>>>> = None;
    let mut align: Vec<Align> = Vec::new();
    let mut image: Option<(String, String)> = None;
    let mut hidden = false;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if hidden {
            hidden = !matches!(event, Event::End(TagEnd::MetadataBlock(_)));
            continue;
        }
        if b.spans.is_empty() && table.is_none() && code.is_none() {
            b.at = range.start;
        }
        let add = |b: &mut Builder, text: &str, is_code: bool| {
            let span = Span {
                text: text.into(),
                bold: bold > 0,
                italic: italic > 0,
                strike: strike > 0,
                code: is_code,
                link: link.clone(),
            };
            if is_code || span.link.is_some() {
                b.spans.push(span);
            } else {
                push_linked(&mut b.spans, span);
            }
        };
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    b.flush();
                    b.at = range.start;
                    b.heading = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    });
                }
                Tag::Paragraph => b.flush(),
                Tag::List(first) => {
                    b.flush();
                    b.lists.push(first);
                }
                Tag::Item => {
                    b.marker = Some(match b.lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            Marker::Number(*n - 1)
                        }
                        _ => Marker::Bullet,
                    });
                }
                Tag::BlockQuote(_) => {
                    b.flush();
                    b.quotes += 1;
                }
                Tag::CodeBlock(_) => {
                    b.flush();
                    b.at = range.start;
                    code = Some(String::new());
                }
                Tag::HtmlBlock => {
                    b.flush();
                    html.clear();
                }
                Tag::MetadataBlock(_) => hidden = true,
                Tag::FootnoteDefinition(name) => {
                    b.flush();
                    b.note = Some((name.to_string(), b.out.len()));
                }
                Tag::Table(columns) => {
                    align = columns
                        .iter()
                        .map(|column| match column {
                            Alignment::Center => Align::Center,
                            Alignment::Right => Align::Right,
                            _ => Align::Left,
                        })
                        .collect();
                    b.flush();
                    b.at = range.start;
                    table = Some(Vec::new());
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some(table) = &mut table {
                        table.push(Vec::new());
                    }
                }
                Tag::Emphasis => italic += 1,
                Tag::Strong => bold += 1,
                Tag::Strikethrough => strike += 1,
                Tag::Link { dest_url, .. } => link = Some(dest_url.to_string()),
                Tag::Image { dest_url, .. } => {
                    image = Some((dest_url.to_string(), String::new()));
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.flush(),
                TagEnd::Heading(_) => {
                    b.flush();
                    b.heading = None;
                }
                TagEnd::Item => {
                    b.flush();
                    if b.marker.is_some() {
                        // An entry without text still shows its symbol.
                        b.push(Body::Text(Vec::new()));
                    }
                }
                TagEnd::List(_) => {
                    b.lists.pop();
                }
                TagEnd::BlockQuote(_) => {
                    b.flush();
                    b.quotes = b.quotes.saturating_sub(1);
                }
                TagEnd::CodeBlock => {
                    if let Some(code) = code.take() {
                        b.push(Body::Code(code.trim_end_matches('\n').into()));
                    }
                }
                TagEnd::HtmlBlock => {
                    let shown = strip_tags(&html);
                    if !shown.is_empty() {
                        add(&mut b, &shown, false);
                        b.flush();
                    }
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut b.spans);
                    if let Some(row) = table.as_mut().and_then(|t| t.last_mut()) {
                        row.push(cell);
                    }
                }
                TagEnd::Table => {
                    if let Some(rows) = table.take() {
                        let align = std::mem::take(&mut align);
                        b.push(Body::Table { align, rows });
                    }
                }
                TagEnd::Emphasis => italic -= 1,
                TagEnd::Strong => bold -= 1,
                TagEnd::Strikethrough => strike -= 1,
                TagEnd::FootnoteDefinition => {
                    b.flush();
                    if let Some((name, first)) = b.note.take() {
                        let blocks = b.out.split_off(first.min(b.out.len()));
                        b.note_blocks.push((name, blocks));
                    }
                }
                TagEnd::Link => link = None,
                TagEnd::Image => {
                    if let Some((src, alt)) = image.take() {
                        if table.is_some() {
                            add(&mut b, &alt, false);
                        } else {
                            b.flush();
                            b.push(Body::Image { src, alt });
                        }
                    }
                }
                _ => {}
            },
            Event::TaskListMarker(done) => b.marker = Some(Marker::Task { done, at: range }),
            Event::Rule => {
                b.flush();
                b.push(Body::Rule);
            }
            Event::Html(text) => html.push_str(&text),
            Event::InlineHtml(tag) => {
                let name = tag.trim_start_matches(['<', '/']).to_ascii_lowercase();
                if name.starts_with("br") {
                    add(&mut b, "\n", false);
                }
            }
            Event::Text(text) => {
                if let Some(code) = &mut code {
                    code.push_str(&text);
                } else if let Some((_, alt)) = &mut image {
                    alt.push_str(&text);
                } else {
                    add(&mut b, &text, false);
                }
            }
            Event::Code(text) => match &mut image {
                Some((_, alt)) => alt.push_str(&text),
                None => add(&mut b, &text, true),
            },
            Event::SoftBreak if image.is_none() => add(&mut b, " ", false),
            Event::HardBreak if image.is_none() => add(&mut b, "\n", false),
            Event::FootnoteReference(name) => {
                let number = b.note_number(&name);
                b.spans.push(Span {
                    text: format!("[{number}]"),
                    bold: bold > 0,
                    italic: italic > 0,
                    strike: strike > 0,
                    code: false,
                    link: Some(format!("#{}", footnote_anchor(&name))),
                });
            }
            _ => {}
        }
    }
    b.flush();
    b.finish(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(block: &Block) -> String {
        match &block.body {
            Body::Heading { spans, .. } | Body::Text(spans) => plain(spans),
            Body::Code(code) => code.clone(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn footnotes_are_numbered_links_and_gather_at_the_end() {
        let blocks = parse(
            "Erst[^quelle], dann[^a].\n\n[^a]: Zweite.\n\n[^quelle]: Erste mit **fett**.\n\nWeiter.\n",
        );
        let Body::Text(spans) = &blocks[0].body else {
            panic!("first block is text");
        };
        let refs: Vec<_> = spans
            .iter()
            .filter(|s| s.link.is_some())
            .map(|s| (s.text.as_str(), s.link.as_deref().unwrap()))
            .collect();
        assert_eq!(refs, [("[1]", "#fn-quelle"), ("[2]", "#fn-a")]);
        assert_eq!(
            text(&blocks[1]),
            "Weiter.",
            "definitions leave the running text"
        );
        assert_eq!(blocks[2].body, Body::Rule);
        let notes: Vec<_> = blocks[3..]
            .iter()
            .map(|b| (b.marker.clone(), b.anchor.clone(), b.lists, text(b)))
            .collect();
        assert_eq!(
            notes,
            [
                (
                    Some(Marker::Number(1)),
                    Some("fn-quelle".into()),
                    1,
                    "Erste mit fett.".into()
                ),
                (
                    Some(Marker::Number(2)),
                    Some("fn-a".into()),
                    1,
                    "Zweite.".into()
                ),
            ]
        );
        assert!(parse("Ohne Fußnote.").iter().all(|b| b.body != Body::Rule));
    }

    #[test]
    fn nested_lists_keep_depth_and_symbols() {
        let blocks = parse("1. eins\n   - tief\n2. zwei\n- [x] fertig\n- [ ] offen\n-\n");
        let shown: Vec<_> = blocks
            .iter()
            .map(|b| (b.lists, b.marker.clone(), text(b)))
            .collect();
        assert_eq!(shown[0], (1, Some(Marker::Number(1)), "eins".into()));
        assert_eq!(shown[1], (2, Some(Marker::Bullet), "tief".into()));
        assert_eq!(shown[2], (1, Some(Marker::Number(2)), "zwei".into()));
        assert!(matches!(shown[3].1, Some(Marker::Task { done: true, .. })));
        assert_eq!(shown[5], (1, Some(Marker::Bullet), String::new()));
    }

    #[test]
    fn a_check_box_is_toggled_at_its_place_in_the_source() {
        let source = "Über\n\n- [ ] ä\n- [x] b\n";
        let boxes: Vec<_> = parse(source)
            .into_iter()
            .filter_map(|b| match b.marker {
                Some(Marker::Task { at, .. }) => Some(at),
                _ => None,
            })
            .collect();
        let ticked = toggle(source, &boxes[0]).unwrap();
        assert_eq!(ticked, "Über\n\n- [x] ä\n- [x] b\n");
        assert_eq!(
            toggle(&ticked, &boxes[1]).unwrap(),
            "Über\n\n- [x] ä\n- [ ] b\n"
        );
        assert_eq!(toggle("kurz", &boxes[1]), None);
    }

    #[test]
    fn headings_get_unique_link_targets() {
        let slugs: Vec<_> = parse("# Über uns!\n## Plan B\n## Plan B\n")
            .into_iter()
            .filter_map(|b| match b.body {
                Body::Heading { slug, .. } => Some(slug),
                _ => None,
            })
            .collect();
        assert_eq!(slugs, ["über-uns", "plan-b", "plan-b-1"]);
    }

    #[test]
    fn local_targets_are_told_from_web_addresses() {
        let path = |t: &str| local_path(t);
        assert_eq!(
            path("Bilder/mein%20Bild.png"),
            Some("Bilder/mein Bild.png".into())
        );
        assert_eq!(path("a.md#teil"), Some("a.md".into()));
        assert_eq!(path("C:/x.png"), Some("C:/x.png".into()));
        assert_eq!(path("100%.png"), Some("100%.png".into()));
        for web in [
            "https://a.ch",
            "mailto:a@b.ch",
            "javascript:x",
            "data:image/png;x",
            "#teil",
            "",
        ] {
            assert_eq!(path(web), None, "{web}");
        }
    }

    #[test]
    fn plain_addresses_become_links_without_their_punctuation() {
        let blocks = parse("Siehe https://a.ch/x?y=1, oder (http://b.ch). `https://c.ch`");
        let Body::Text(spans) = &blocks[0].body else {
            panic!()
        };
        let links: Vec<_> = spans.iter().filter_map(|s| s.link.as_deref()).collect();
        assert_eq!(links, ["https://a.ch/x?y=1", "http://b.ch"]);
        assert_eq!(
            plain(spans),
            "Siehe https://a.ch/x?y=1, oder (http://b.ch). https://c.ch"
        );
    }

    #[test]
    fn tables_images_code_and_html_are_blocks_of_their_own() {
        let blocks = parse(
            "---\ntitle: x\n---\n\nText ![Bild](b.png) danach\n\n| A | **B** |\n|---|--:|\n| 1 | 2 |\n\n```rs\na\n\nb\n```\n\n<div>Hallo <b>du</b></div>\n\n<!-- weg -->\n\n> Zitat\n",
        );
        assert_eq!(text(&blocks[0]), "Text ", "front matter is hidden");
        assert_eq!(
            blocks[1].body,
            Body::Image {
                src: "b.png".into(),
                alt: "Bild".into()
            }
        );
        let Body::Table { align, rows } = &blocks[3].body else {
            panic!("{:?}", blocks[3])
        };
        assert_eq!(*align, [Align::Left, Align::Right]);
        assert_eq!((rows.len(), rows[0].len()), (2, 2));
        assert!(rows[0][1][0].bold);
        assert_eq!(text(&blocks[4]), "a\n\nb");
        assert_eq!(text(&blocks[5]), "Hallo du");
        assert_eq!((blocks[6].quotes, text(&blocks[6])), (1, "Zitat".into()));
        assert_eq!(blocks.len(), 7);
    }

    #[test]
    fn every_input_ends_without_a_panic() {
        for text in [
            "",
            "#",
            "- ",
            "> ",
            "|",
            "```",
            "[",
            "![",
            "![a](",
            "- [ ]",
            "<br>",
            "http://",
            "https:// x",
            "* * *",
            "1. a\n\n   b\n\n   > c\n",
            "[^1]: x\n\ny[^1]",
        ] {
            parse(text);
        }
    }
}
