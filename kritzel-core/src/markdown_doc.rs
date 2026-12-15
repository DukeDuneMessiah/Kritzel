//! A Markdown text as a flat list of blocks, ready to draw. The reading view of a note and its card in a notebook
//! (`markdown_card`) both draw this list, so they always agree on what a text means.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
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
    /// Where the text of the block stands in the source (bytes), for writing right in the rendered note: what follows
    /// its marker, inline markers included (`**`, `[…](…)`). A picture or an HTML block is its whole source, code the
    /// lines between the fences. `None`: nothing to write in (a rule, a table, whose cells are in `cells`).
    pub content: Option<Range<usize>>,
    /// The text of every cell of a table in the source, row by row (header first), like `content`.
    pub cells: Vec<Vec<Range<usize>>>,
    /// A further line of the quote paragraph above, after a line break (`> eins··` / `> zwei`, `·` a space): it stands
    /// right below it, without the space between paragraphs, and is written in as a block of its own.
    pub line: bool,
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

/// Plain web addresses in `text` (bytes), which become links as on GitHub.
pub(crate) fn web_addresses(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut done = 0;
    while let Some(found) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| text[done..].find(scheme).map(|i| i + done))
        .min()
    {
        let starts_word = text[..found]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let len = text[found..]
            .find(|c: char| c.is_whitespace() || "<>\"".contains(c))
            .unwrap_or(text.len() - found);
        let url = text[found..found + len].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        done = found + len;
        if starts_word && !url.ends_with("//") {
            out.push(found..found + url.len());
        }
    }
    out
}

/// Plain web addresses become links, as on GitHub.
fn push_linked(out: &mut Vec<Span>, span: Span) {
    let text = span.text.as_str();
    let mut at = 0;
    for url in web_addresses(text) {
        if url.start > at {
            out.push(Span {
                text: text[at..url.start].into(),
                ..span.clone()
            });
        }
        out.push(Span {
            text: text[url.clone()].into(),
            link: Some(text[url.clone()].into()),
            ..span.clone()
        });
        at = url.end;
    }
    if at < text.len() {
        out.push(Span {
            text: text[at..].into(),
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
    /// Source of the running text: from its first to its last inline piece.
    inline: Option<Range<usize>>,
    /// Source of the next block pushed, if not the running text.
    content: Option<Range<usize>>,
    /// Number of blocks when each open quote started (an empty quote still gets a block).
    quote_starts: Vec<usize>,
    /// The next block is a further line of a quote paragraph, whose text starts here at the earliest (bytes).
    line: Option<usize>,
}

impl Builder {
    fn push(&mut self, body: Body) {
        let content = self.content.take();
        self.push_with(body, content, Vec::new());
    }

    fn push_with(
        &mut self,
        body: Body,
        content: Option<Range<usize>>,
        cells: Vec<Vec<Range<usize>>>,
    ) {
        let line = self.line.take().is_some();
        self.out.push(Block {
            lists: self.lists.len(),
            quotes: self.quotes,
            marker: self.marker.take(),
            body,
            at: self.at,
            anchor: None,
            content,
            cells,
            line,
        });
    }

    /// The running text reaches over `range` of the source.
    fn widen(&mut self, range: &Range<usize>) {
        self.inline = Some(match self.inline.take() {
            Some(seen) => seen.start.min(range.start)..seen.end.max(range.end),
            None => range.clone(),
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
                    content: None,
                    cells: Vec::new(),
                    line: false,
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
        self.content = self.inline.take().or(self.content.take());
        // A format reaching over lines of a quote must not pull in the line before.
        if let (Some(floor), Some(content)) = (self.line, &mut self.content) {
            content.start = content.start.max(floor).min(content.end);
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

/// Start of the text of an empty entry, heading or quote at `at`: after the markers of its line (`> `, `- [ ] `, `## `).
fn after_markers(text: &str, at: usize) -> usize {
    let line = text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let end = text[line..].find('\n').map_or(text.len(), |i| line + i);
    let mut i = line;
    let bytes = text.as_bytes();
    let space = |i: &mut usize| {
        while *i < end && matches!(bytes[*i], b' ' | b'\t') {
            *i += 1;
        }
    };
    loop {
        space(&mut i);
        let rest = &text[i..end];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let bullet = rest.starts_with(['-', '*', '+'])
            && (rest.len() == 1 || rest[1..].starts_with([' ', '\t']));
        let len = if rest.starts_with('>') || bullet {
            1
        } else if digits > 0 && rest[digits..].starts_with(['.', ')']) {
            digits + 1
        } else if rest.starts_with('#') {
            let hashes = rest.len() - rest.trim_start_matches('#').len();
            i += hashes;
            space(&mut i);
            return i;
        } else if rest.starts_with("[ ]") || rest.starts_with("[x]") || rest.starts_with("[X]") {
            3
        } else {
            return i;
        };
        i += len;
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
    // Sources for `Block::content`: of the open code block (and whether it is fenced), its lines, an HTML block,
    // a picture, the cell being read and the cells read so far.
    let mut code_source: Option<(Range<usize>, bool)> = None;
    let mut code_lines: Option<Range<usize>> = None;
    let mut html_source = 0..0;
    let mut image_source = 0..0;
    let mut cell_source = 0..0;
    let mut cells: Vec<Vec<Range<usize>>> = Vec::new();
    let mut heading_at = 0;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if hidden {
            hidden = !matches!(event, Event::End(TagEnd::MetadataBlock(_)));
            continue;
        }
        if b.spans.is_empty() && table.is_none() && code.is_none() {
            b.at = range.start;
        }
        let inline = match &event {
            Event::Text(_) | Event::Code(_) => code.is_none() && image.is_none(),
            Event::SoftBreak
            | Event::HardBreak
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_) => image.is_none(),
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. })
            | Event::End(
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link,
            ) => true,
            _ => false,
        };
        if inline {
            b.widen(&range);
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
                    heading_at = range.start;
                    b.heading = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    });
                }
                Tag::Paragraph => {
                    b.flush();
                    b.line = None;
                }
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
                    b.quote_starts.push(b.out.len());
                }
                Tag::CodeBlock(kind) => {
                    b.flush();
                    b.at = range.start;
                    code = Some(String::new());
                    code_source = Some((range.clone(), matches!(kind, CodeBlockKind::Fenced(_))));
                    code_lines = None;
                }
                Tag::HtmlBlock => {
                    b.flush();
                    html.clear();
                    html_source = range.clone();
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
                    cells.clear();
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some(table) = &mut table {
                        table.push(Vec::new());
                        cells.push(Vec::new());
                    }
                }
                Tag::TableCell => {
                    cell_source = range.clone();
                    b.inline = None;
                }
                Tag::Emphasis => italic += 1,
                Tag::Strong => bold += 1,
                Tag::Strikethrough => strike += 1,
                Tag::Link { dest_url, .. } => link = Some(dest_url.to_string()),
                Tag::Image { dest_url, .. } => {
                    image = Some((dest_url.to_string(), String::new()));
                    image_source = range.clone();
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.flush(),
                TagEnd::Heading(_) => {
                    if b.spans.is_empty() {
                        // An empty heading is still a place to write.
                        b.content = Some(after_markers(text, heading_at)).map(|at| at..at);
                        b.push(Body::Heading {
                            level: b.heading.unwrap_or(1),
                            slug: String::new(),
                            spans: Vec::new(),
                        });
                    }
                    b.flush();
                    b.heading = None;
                }
                TagEnd::Item => {
                    b.flush();
                    if b.marker.is_some() {
                        // An entry without text still shows its symbol.
                        let at = after_markers(text, range.start);
                        b.content = Some(at..at);
                        b.push(Body::Text(Vec::new()));
                    }
                }
                TagEnd::List(_) => {
                    b.lists.pop();
                }
                TagEnd::BlockQuote(_) => {
                    b.flush();
                    if b.quote_starts.pop() == Some(b.out.len()) {
                        // An empty quote is still a place to write.
                        let at = after_markers(text, range.start);
                        b.at = range.start;
                        b.content = Some(at..at);
                        b.push(Body::Text(Vec::new()));
                    }
                    b.quotes = b.quotes.saturating_sub(1);
                }
                TagEnd::CodeBlock => {
                    if let Some(code) = code.take() {
                        b.content = match (code_lines.take(), code_source.take()) {
                            // Without the line break before the closing fence.
                            (Some(lines), _) => {
                                let end =
                                    lines.end - usize::from(text[..lines.end].ends_with('\n'));
                                Some(lines.start..end.max(lines.start))
                            }
                            (None, Some((whole, true))) => {
                                let at = text[whole.clone()]
                                    .find('\n')
                                    .map_or(whole.end, |i| whole.start + i + 1);
                                Some(at..at)
                            }
                            (None, _) => None,
                        };
                        b.push(Body::Code(code.trim_end_matches('\n').into()));
                    }
                }
                TagEnd::HtmlBlock => {
                    let shown = strip_tags(&html);
                    if !shown.is_empty() {
                        add(&mut b, &shown, false);
                        let end =
                            html_source.end - usize::from(text[..html_source.end].ends_with('\n'));
                        b.inline = Some(html_source.start..end.max(html_source.start));
                        b.flush();
                    }
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut b.spans);
                    let source = b.inline.take().unwrap_or_else(|| {
                        // An empty cell: in the middle of its spaces.
                        let at = cell_source.start + usize::from(!cell_source.is_empty());
                        at..at
                    });
                    if let Some(row) = cells.last_mut() {
                        row.push(source);
                    }
                    if let Some(row) = table.as_mut().and_then(|t| t.last_mut()) {
                        row.push(cell);
                    }
                }
                TagEnd::Table => {
                    if let Some(rows) = table.take() {
                        let align = std::mem::take(&mut align);
                        b.push_with(
                            Body::Table { align, rows },
                            None,
                            std::mem::take(&mut cells),
                        );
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
                            b.widen(&image_source);
                        } else {
                            b.flush();
                            b.content = Some(image_source.clone());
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
            Event::Text(part) => {
                if let Some(code) = &mut code {
                    code_lines = Some(match code_lines.take() {
                        Some(seen) => seen.start..range.end,
                        None => range.clone(),
                    });
                    code.push_str(&part);
                } else if let Some((_, alt)) = &mut image {
                    alt.push_str(&part);
                } else {
                    add(&mut b, &part, false);
                }
            }
            Event::Code(text) => match &mut image {
                Some((_, alt)) => alt.push_str(&text),
                None => add(&mut b, &text, true),
            },
            // A line break in a quote (two spaces or `\` at the end of the line) makes the next line a block of
            // its own, so it can be written in as one.
            Event::HardBreak
                if image.is_none()
                    && b.quotes > 0
                    && b.lists.is_empty()
                    && b.heading.is_none()
                    && table.is_none()
                    && b.note.is_none() =>
            {
                if let Some(inline) = &mut b.inline {
                    inline.end = inline.end.min(range.start).max(inline.start);
                }
                b.flush();
                b.line = Some(after_markers(text, range.end));
            }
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

    /// Every block with the source of its text (`|` for an empty place), cells joined with `¦`.
    fn sources(source: &str) -> Vec<String> {
        let show = |r: &Range<usize>| {
            if r.is_empty() {
                format!("|@{}", r.start)
            } else {
                source[r.clone()].to_owned()
            }
        };
        parse(source)
            .iter()
            .map(|b| match &b.content {
                Some(r) => show(r),
                None if !b.cells.is_empty() => b
                    .cells
                    .iter()
                    .map(|row| row.iter().map(show).collect::<Vec<_>>().join("¦"))
                    .collect::<Vec<_>>()
                    .join(" / "),
                None => "-".into(),
            })
            .collect()
    }

    #[test]
    fn every_block_knows_where_its_text_stands() {
        assert_eq!(
            sources("# Über **uns** #\n\nEin [Link](x.md) und\nmehr.\n\n---\n\n> Zitat\n"),
            ["Über **uns**", "Ein [Link](x.md) und\nmehr.", "-", "Zitat"]
        );
        assert_eq!(
            sources("- eins\n  - zwei\n- [ ] drei\n1. vier\n"),
            ["eins", "zwei", "drei", "vier"]
        );
        // Empty places still have a block to write in.
        assert_eq!(
            sources("# \n\n- \n- [ ] \n\n> \n\n> - [x] \n"),
            ["|@2", "|@6", "|@13", "|@17", "|@27"]
        );
        assert_eq!(
            sources("| A | **B** |\n|---|--|\n|  | x |\n"),
            ["A¦**B** / |@25¦x"]
        );
        assert_eq!(
            sources("```rs\na\n\nb\n```\n\n```\n```\n\nText ![Bild](b.png) da\n\n<div>h</div>\n"),
            [
                "a\n\nb",
                "|@20",
                "Text ",
                "![Bild](b.png)",
                " da",
                "<div>h</div>"
            ]
        );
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
    fn every_line_of_a_quote_after_a_line_break_is_a_block_of_its_own() {
        let source =
            "> eins  \n> **zwei\\\n> drei**  \n> \u{a0}\n>\n> neu\n> weiter\n\nText\nweiter";
        let blocks = parse(source);
        let lines: Vec<_> = blocks
            .iter()
            .map(|b| {
                let content = b.content.clone().map(|r| &source[r]);
                (text(b), b.quotes, b.line, content)
            })
            .collect();
        assert_eq!(
            lines,
            [
                ("eins".into(), 1, false, Some("eins")),
                ("zwei".into(), 1, true, Some("**zwei")),
                ("drei".into(), 1, true, Some("drei**")),
                ("\u{a0}".into(), 1, true, Some("\u{a0}")),
                // Without a line break the lines join, as everywhere in Markdown.
                ("neu weiter".into(), 1, false, Some("neu\n> weiter")),
                ("Text weiter".into(), 0, false, Some("Text\nweiter")),
            ]
        );
        let Body::Text(spans) = &blocks[2].body else {
            panic!()
        };
        assert!(spans[0].bold, "bold goes on over the line");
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
