//! Markdown as plain text: the editing rules of the Markdown page (formatting, lists, tasks), outline, statistics and
//! the spans for coloring the source. The text stays exactly what is in the file, nothing is reformatted.
//!
//! Positions of cursor and selection are counted in characters like in the text field; spans are byte ranges.

use std::ops::Range;

mod emphasis;
use emphasis::Style;

/// What a button or shortcut does with the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    /// Heading level 1 to 6; the same level again makes normal text of it.
    Heading(u8),
    Bullets,
    Numbers,
    Tasks,
    Quote,
    CodeBlock,
    Link,
    Table,
    Rule,
}

/// Text after a command, with the new selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    pub selection: Range<usize>,
}

fn byte_at(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(at, _)| at)
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// Byte range as a character selection.
fn selection(text: &str, bytes: Range<usize>) -> Range<usize> {
    let start = chars(&text[..bytes.start]);
    start..start + chars(&text[bytes])
}

fn replaced(text: &str, range: Range<usize>, new: &str) -> String {
    let mut out = String::with_capacity(text.len() + new.len());
    out.push_str(&text[..range.start]);
    out.push_str(new);
    out.push_str(&text[range.end..]);
    out
}

/// Beginning of a list entry, a quote or a heading, split from the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Heading(u8),
    Bullet(char),
    Number(u64, char),
    /// Task with its bullet; checked?
    Task(char, bool),
    Quote,
}

/// Indentation in bytes, marker and start of the content of a line (without line break).
fn marker(line: &str) -> (usize, Option<(Marker, usize)>) {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[indent..];
    let bytes = rest.as_bytes();
    // A marker is followed by a space, or it stands alone on the line.
    let after = |len: usize| match bytes.get(len) {
        None => Some(len),
        Some(b' ' | b'\t') => Some(len + 1),
        _ => None,
    };
    let found = match bytes.first() {
        Some(b'#') => {
            let level = rest.len() - rest.trim_start_matches('#').len();
            (level <= 6)
                .then(|| after(level))
                .flatten()
                .map(|end| (Marker::Heading(level as u8), end))
        }
        Some(b'>') => Some((Marker::Quote, after(1).unwrap_or(1))),
        Some(b @ (b'-' | b'*' | b'+')) => after(1).map(|end| {
            let bullet = *b as char;
            let task = &rest.as_bytes()[end..];
            let checked = match task.get(..3) {
                Some(b"[ ]") => Some(false),
                Some(b"[x]" | b"[X]") => Some(true),
                _ => None,
            };
            match checked {
                Some(checked) if matches!(task.get(3), None | Some(b' ')) => {
                    (Marker::Task(bullet, checked), (end + 4).min(rest.len()))
                }
                _ => (Marker::Bullet(bullet), end),
            }
        }),
        Some(b'0'..=b'9') => {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            match bytes.get(digits) {
                Some(b @ (b'.' | b')')) if digits <= 9 => after(digits + 1).map(|end| {
                    let number = rest[..digits].parse().unwrap_or(1);
                    (Marker::Number(number, *b as char), end)
                }),
                _ => None,
            }
        }
        _ => None,
    };
    (indent, found.map(|(m, end)| (m, indent + end)))
}

/// Start and end (without line break) of every line as byte ranges.
fn lines(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let end = text[start..].find('\n').map(|at| start + at);
        let line = start..end.unwrap_or(text.len());
        match end {
            Some(end) => start = end + 1,
            None => done = true,
        }
        Some(line)
    })
}

/// Opens or closes a fenced code block: the fence character and its length.
fn fence(line: &str) -> Option<(char, usize)> {
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return None;
    }
    let c = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = rest.len() - rest.trim_start_matches(c).len();
    (len >= 3 && !(c == '`' && rest[len..].contains('`'))).then_some((c, len))
}

/// Follows fenced code blocks from line to line.
#[derive(Default)]
struct Fences(Option<(char, usize)>);

impl Fences {
    /// Does this line belong to a code block (the fences included)?
    fn step(&mut self, line: &str) -> bool {
        match (self.0, fence(line)) {
            (None, found @ Some(_)) => {
                self.0 = found;
                true
            }
            (None, None) => false,
            (Some((open, len)), Some((c, n))) if c == open && n >= len => {
                if line.trim().chars().all(|x| x == c) {
                    self.0 = None;
                }
                true
            }
            (Some(_), _) => true,
        }
    }
}

fn in_code_block(text: &str, at: usize) -> bool {
    let mut fences = Fences::default();
    for line in lines(text) {
        let code = fences.step(&text[line.clone()]);
        if line.end >= at {
            return code;
        }
    }
    false
}

/// Applies `format` to the selection `sel` (characters).
pub fn apply(text: &str, sel: Range<usize>, format: Format) -> Edit {
    let (from, to) = (sel.start.min(sel.end), sel.start.max(sel.end));
    let range = byte_at(text, from)..byte_at(text, to);
    match format {
        Format::Bold => styled(text, range, Style::Bold, "**"),
        Format::Italic => styled(text, range, Style::Italic, "*"),
        Format::Strike => styled(text, range, Style::Strike, "~~"),
        Format::Code => inline(text, range, "`"),
        Format::Heading(level) => prefix(text, range, Prefix::Heading(level.clamp(1, 6))),
        Format::Bullets => prefix(text, range, Prefix::Bullets),
        Format::Numbers => prefix(text, range, Prefix::Numbers),
        Format::Tasks => prefix(text, range, Prefix::Tasks),
        Format::Quote => prefix(text, range, Prefix::Quote),
        Format::Link => link(text, range),
        Format::CodeBlock => {
            let inner = text[range.clone()].trim_end_matches('\n');
            // The fence is longer than every run of backticks inside.
            let longest = inner.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest.max(2) + 1);
            let body = format!("{fence}\n{inner}\n{fence}");
            let at = fence.len() + 1;
            block(text, range, &body, at..at + inner.len())
        }
        Format::Rule => {
            let end = range.end;
            block(text, end..end, "---\n", 4..4)
        }
        Format::Table => {
            let end = range.end;
            block(
                text,
                end..end,
                "| Spalte 1 | Spalte 2 |\n| --- | --- |\n|  |  |",
                2..10,
            )
        }
    }
}

/// Bold, italic or strikethrough on the selection or the word at the cursor, else a pair of empty markers to type in.
fn styled(text: &str, range: Range<usize>, style: Style, mark: &str) -> Edit {
    emphasis::toggle(text, range.clone(), style).unwrap_or_else(|| inline(text, range, mark))
}

/// Replaces `range` by a block that stands on its own lines with a blank line around it. `inside`: selection in it.
fn block(text: &str, range: Range<usize>, body: &str, inside: Range<usize>) -> Edit {
    let before = &text[..range.start];
    let lead = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let after = &text[range.end..];
    let tail = if after.is_empty()
        || after.starts_with("\n\n")
        || body.ends_with('\n') && after.starts_with('\n')
    {
        ""
    } else if after.starts_with('\n') || body.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let at = range.start + lead.len();
    let out = replaced(text, range, &format!("{lead}{body}{tail}"));
    let selection = selection(&out, at + inside.start..at + inside.end);
    Edit {
        text: out,
        selection,
    }
}

fn link(text: &str, range: Range<usize>) -> Edit {
    let chosen = &text[range.clone()];
    let url = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| chosen.starts_with(scheme))
        && !chosen.contains(char::is_whitespace);
    // The part still missing is selected: the text of a pasted address, otherwise the address.
    let (new, inside) = if url {
        (format!("[Text]({chosen})"), 1..5)
    } else {
        let label = if chosen.is_empty() { "Text" } else { chosen };
        let at = label.len() + 3;
        (format!("[{label}](https://)"), at..at + 8)
    };
    let start = range.start;
    let out = replaced(text, range, &new);
    let selection = selection(&out, start + inside.start..start + inside.end);
    Edit {
        text: out,
        selection,
    }
}

/// Number of `c` directly before and after `range`.
fn around(text: &str, range: &Range<usize>, c: char) -> usize {
    let before = &text[..range.start];
    let after = &text[range.end..];
    let left = before.len() - before.trim_end_matches(c).len();
    let right = after.len() - after.trim_start_matches(c).len();
    left.min(right)
}

/// Does a run of `count` markers contain `mark`? `***` is bold and italic at once.
fn contains_mark(mark: &str, count: usize) -> bool {
    match mark {
        "*" => count % 2 == 1,
        _ => count >= mark.len(),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '’' | '-')
}

/// Puts `mark` around the selection or takes it away again.
fn inline(text: &str, range: Range<usize>, mark: &str) -> Edit {
    let chosen = &text[range.clone()];
    if chosen.contains('\n') {
        return inline_lines(text, range, mark);
    }
    let c = mark.chars().next().unwrap_or('*');
    if chosen.trim().is_empty() {
        let at = range.start;
        let here = at..at;
        // Between two markers that are still empty: take them away.
        if contains_mark(mark, around(text, &here, c)) {
            let out = replaced(text, at - mark.len()..at + mark.len(), "");
            let at = chars(&out[..at - mark.len()]);
            return Edit {
                text: out,
                selection: at..at,
            };
        }
        let start = text[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c))
            .last()
            .map_or(at, |(i, _)| i);
        let end = at
            + text[at..]
                .chars()
                .take_while(|c| is_word(*c))
                .map(char::len_utf8)
                .sum::<usize>();
        if start < end {
            // The cursor is in a word: format the word and keep the cursor where it was.
            let cursor = chars(&text[..at]);
            let edit = wrap(text, start..end, mark, c);
            let cursor = if edit.text.len() > text.len() {
                cursor + mark.len()
            } else {
                cursor - mark.len()
            };
            return Edit {
                text: edit.text,
                selection: cursor..cursor,
            };
        }
        let out = replaced(text, here, &format!("{mark}{mark}"));
        let cursor = chars(&out[..at]) + mark.len();
        return Edit {
            text: out,
            selection: cursor..cursor,
        };
    }
    // Spaces at the edges stay outside, otherwise the markers do not work.
    let start = range.start + (chosen.len() - chosen.trim_start().len());
    let end = range.end - (chosen.len() - chosen.trim_end().len());
    wrap(text, start..end, mark, c)
}

fn wrap(text: &str, range: Range<usize>, mark: &str, c: char) -> Edit {
    let n = mark.len();
    if contains_mark(mark, around(text, &range, c)) {
        let out = replaced(text, range.start - n..range.end + n, &text[range.clone()]);
        let selection = selection(&out, range.start - n..range.end - n);
        return Edit {
            text: out,
            selection,
        };
    }
    let chosen = &text[range.clone()];
    let left = chosen.len() - chosen.trim_start_matches(c).len();
    let right = chosen.len() - chosen.trim_end_matches(c).len();
    if chosen.len() > 2 * n && contains_mark(mark, left.min(right)) {
        let inner = chosen[n..chosen.len() - n].to_owned();
        let out = replaced(text, range.clone(), &inner);
        let selection = selection(&out, range.start..range.start + inner.len());
        return Edit {
            text: out,
            selection,
        };
    }
    let out = replaced(text, range.clone(), &format!("{mark}{chosen}{mark}"));
    let selection = selection(&out, range.start + n..range.end + n);
    Edit {
        text: out,
        selection,
    }
}

/// Emphasis does not reach over paragraphs and list entries: every line gets its own markers.
fn inline_lines(text: &str, range: Range<usize>, mark: &str) -> Edit {
    let c = mark.chars().next().unwrap_or('*');
    let n = mark.len();
    let parts: Vec<Range<usize>> = lines(text)
        .filter_map(|line| {
            let content = marker(&text[line.clone()]).1.map_or(0, |(_, end)| end);
            let start = (line.start + content).max(range.start);
            let end = line.end.min(range.end);
            let part = text.get(start..end)?;
            let trimmed = part.trim();
            let start = start + (part.len() - part.trim_start().len());
            (!trimmed.is_empty()).then(|| start..start + trimmed.len())
        })
        .collect();
    let marked = |part: &Range<usize>| {
        let t = &text[part.clone()];
        let left = t.len() - t.trim_start_matches(c).len();
        let right = t.len() - t.trim_end_matches(c).len();
        t.len() > 2 * n && contains_mark(mark, left.min(right))
    };
    let remove = !parts.is_empty() && parts.iter().all(marked);
    let mut out = String::with_capacity(text.len() + parts.len() * 2 * n);
    let mut at = 0;
    for part in &parts {
        out.push_str(&text[at..part.start]);
        let t = &text[part.clone()];
        if remove {
            out.push_str(&t[n..t.len() - n]);
        } else if marked(part) {
            out.push_str(t);
        } else {
            out.push_str(mark);
            out.push_str(t);
            out.push_str(mark);
        }
        at = part.end;
    }
    let tail = text.len() - range.end.max(at);
    out.push_str(&text[at..]);
    let end = out.len() - tail;
    let selection = selection(&out, range.start..end);
    Edit {
        text: out,
        selection,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Prefix {
    Heading(u8),
    Bullets,
    Numbers,
    Tasks,
    Quote,
}

/// Lines touched by `range`.
fn touched(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    // A selection that ends at the start of a line does not include that line.
    let last = if range.end > range.start && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        range.end
    };
    let end = text[last..].find('\n').map_or(text.len(), |at| last + at);
    start..end
}

fn prefix(text: &str, range: Range<usize>, want: Prefix) -> Edit {
    let area = touched(text, &range);
    let rows: Vec<&str> = text[area.clone()].split('\n').collect();
    let alone = rows.len() == 1;
    let used = |row: &str| alone || !row.trim().is_empty();
    let has = |row: &str| {
        matches!(
            (want, marker(row).1.map(|(m, _)| m)),
            (Prefix::Bullets, Some(Marker::Bullet(_)))
                | (Prefix::Numbers, Some(Marker::Number(..)))
                | (Prefix::Tasks, Some(Marker::Task(..)))
                | (Prefix::Quote, Some(Marker::Quote))
        ) || matches!((want, marker(row).1), (Prefix::Heading(l), Some((Marker::Heading(h), _))) if l == h)
    };
    let remove = rows.iter().filter(|r| used(r)).all(|r| has(r));
    let mut number = 0;
    let mut out = String::new();
    // Where the cursor of an empty selection goes: it keeps its distance to the end of the line.
    let from_end = area.end.saturating_sub(range.end);
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if !used(row) {
            out.push_str(row);
            continue;
        }
        let (indent, found) = marker(row);
        let content = match (want, found) {
            // A quote goes around what is there, the others replace each other.
            (Prefix::Quote, Some((Marker::Quote, end))) => &row[end..],
            (Prefix::Quote, _) => &row[indent..],
            (_, Some((Marker::Quote, _))) | (_, None) => &row[indent..],
            (_, Some((_, end))) => &row[end..],
        };
        // Headings are never indented, otherwise they turn into code.
        if !matches!(want, Prefix::Heading(_)) {
            out.push_str(&row[..indent]);
        }
        if !remove {
            match want {
                Prefix::Heading(level) => {
                    out.push_str(&"#".repeat(level.into()));
                    out.push(' ');
                }
                Prefix::Bullets => out.push_str("- "),
                Prefix::Numbers => {
                    number += 1;
                    out.push_str(&format!("{number}. "));
                }
                Prefix::Tasks => match found {
                    Some((Marker::Task(_, true), _)) => out.push_str("- [x] "),
                    _ => out.push_str("- [ ] "),
                },
                Prefix::Quote => out.push_str("> "),
            }
        }
        out.push_str(content);
    }
    let new = replaced(text, area.clone(), &out);
    let bytes = if range.is_empty() {
        let first = out.len() - out.trim_start().len();
        let at = area.start + out.len().saturating_sub(from_end).max(first);
        let at = floor_char(&new, at);
        at..at
    } else {
        area.start..area.start + out.len()
    };
    let selection = selection(&new, bytes);
    Edit {
        text: new,
        selection,
    }
}

fn floor_char(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Enter in a list or quote: the next line continues it; on an empty entry the list ends. `None`: normal line break.
pub fn enter(text: &str, cursor: usize) -> Option<Edit> {
    let at = byte_at(text, cursor);
    let line = touched(text, &(at..at));
    let row = &text[line.clone()];
    let (indent, found) = marker(row);
    let (kind, content) = found?;
    if matches!(kind, Marker::Heading(_)) || at < line.start + content || in_code_block(text, at) {
        return None;
    }
    if row[content..].trim().is_empty() {
        let out = replaced(text, line.clone(), "");
        let at = chars(&out[..line.start]);
        return Some(Edit {
            text: out,
            selection: at..at,
        });
    }
    let next = match kind {
        Marker::Heading(_) => return None,
        Marker::Bullet(c) => format!("{c} "),
        Marker::Number(n, c) => format!("{}{c} ", n + 1),
        Marker::Task(c, _) => format!("{c} [ ] "),
        Marker::Quote => "> ".into(),
    };
    let new = format!("\n{}{next}", &row[..indent]);
    let out = replaced(text, at..at, &new);
    let cursor = cursor + chars(&new);
    Some(Edit {
        text: out,
        selection: cursor..cursor,
    })
}

/// Tab (`back` = Shift+Tab): moves list entries and selected lines in or out, otherwise inserts spaces.
pub fn indent(text: &str, sel: Range<usize>, back: bool) -> Edit {
    let (from, to) = (sel.start.min(sel.end), sel.start.max(sel.end));
    let range = byte_at(text, from)..byte_at(text, to);
    let area = touched(text, &range);
    let rows: Vec<&str> = text[area.clone()].split('\n').collect();
    let width = |row: &str| match marker(row).1 {
        // The text of the entry above decides how far a nested entry must be in.
        Some((Marker::Number(n, _), _)) => n.to_string().len() + 2,
        _ => 2,
    };
    let list = |row: &&str| {
        matches!(
            marker(row).1,
            Some((Marker::Bullet(_) | Marker::Number(..) | Marker::Task(..), _))
        )
    };
    if !back && rows.len() == 1 && !rows.iter().any(list) {
        let out = replaced(text, range.clone(), "    ");
        let at = from + 4;
        return Edit {
            text: out,
            selection: at..at,
        };
    }
    let mut out = String::new();
    let mut first = 0i64;
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let step = width(row);
        let before = out.len() as i64;
        if back {
            let spaces = row.len() - row.trim_start_matches(' ').len();
            let cut = if row.starts_with('\t') {
                1
            } else {
                spaces.min(step)
            };
            out.push_str(&row[cut..]);
        } else if row.trim().is_empty() {
            out.push_str(row);
        } else {
            out.push_str(&" ".repeat(step));
            out.push_str(row);
        }
        if i == 0 {
            first = out.len() as i64 - before - row.len() as i64;
        }
    }
    let new = replaced(text, area.clone(), &out);
    let bytes = if range.is_empty() {
        let at = (range.start as i64 + first).max(area.start as i64) as usize;
        at..at
    } else {
        area.start..area.start + out.len()
    };
    let selection = selection(&new, bytes);
    Edit {
        text: new,
        selection,
    }
}

/// Checks or unchecks the task in the line of `cursor` (characters). `None`: no task there.
pub fn toggle_task(text: &str, cursor: usize) -> Option<String> {
    let at = byte_at(text, cursor);
    let line = touched(text, &(at..at));
    let (_, found) = marker(&text[line.clone()]);
    let Some((Marker::Task(_, checked), _)) = found else {
        return None;
    };
    let bracket = line.start + text[line].find('[')? + 1;
    Some(replaced(
        text,
        bracket..bracket + 1,
        if checked { " " } else { "x" },
    ))
}

/// Heading for the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    /// Position of its line in characters.
    pub at: usize,
}

pub fn outline(text: &str) -> Vec<Heading> {
    let mut fences = Fences::default();
    let mut out = Vec::new();
    let (mut at, mut counted) = (0, 0);
    for line in lines(text) {
        let row = &text[line.clone()];
        if fences.step(row) {
            continue;
        }
        let (indent, found) = marker(row);
        if let (0..=3, Some((Marker::Heading(level), end))) = (indent, found) {
            at += chars(&text[counted..line.start]);
            counted = line.start;
            out.push(Heading {
                level,
                title: plain(row[end..].trim().trim_end_matches('#').trim_end()),
                at,
            });
        }
    }
    out
}

/// Numbers for the status line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub words: usize,
    pub chars: usize,
    pub tasks: usize,
    pub done: usize,
}

pub fn stats(text: &str) -> Stats {
    let mut stats = Stats {
        chars: chars(text),
        ..Default::default()
    };
    let mut fences = Fences::default();
    for line in lines(text) {
        let row = &text[line];
        stats.words += row
            .split_whitespace()
            .filter(|word| word.chars().any(char::is_alphanumeric))
            .count();
        if fences.step(row) {
            continue;
        }
        if let Some((Marker::Task(_, checked), _)) = marker(row).1 {
            stats.words -= usize::from(checked);
            stats.tasks += 1;
            stats.done += usize::from(checked);
        }
    }
    stats
}

/// Kind of a piece of source text, for its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    /// Text of a heading with its level.
    Heading(u8),
    Strong,
    Emphasis,
    Strike,
    Code,
    Quote,
    Link,
    /// Text of a checked task.
    Done,
    /// Characters that only format (`#`, `**`, `-` …).
    Mark,
}

/// The whole text as consecutive spans (byte ranges, no gaps).
pub fn highlight(text: &str) -> Vec<(Range<usize>, Kind)> {
    let mut out: Vec<(Range<usize>, Kind)> = Vec::new();
    let mut fences = Fences::default();
    for line in lines(text) {
        let row = &text[line.clone()];
        // The line break belongs to its line, so the spans leave no gap.
        let next = (line.end + 1).min(text.len());
        if fences.step(row) {
            let kind = if fence(row).is_some() {
                Kind::Mark
            } else {
                Kind::Code
            };
            push(&mut out, line.start..next, kind);
            continue;
        }
        let (_, found) = marker(row);
        let content = found.map_or(0, |(_, end)| end);
        push(&mut out, line.start..line.start + content, Kind::Mark);
        let base = match found.map(|(m, _)| m) {
            Some(Marker::Heading(level)) => Kind::Heading(level),
            Some(Marker::Quote) => Kind::Quote,
            Some(Marker::Task(_, true)) => Kind::Done,
            _ => Kind::Text,
        };
        if found.is_none() && is_rule(row) {
            push(&mut out, line.start..line.end, Kind::Mark);
        } else {
            spans(text, line.start + content..line.end, base, &mut out);
        }
        push(&mut out, line.end..next, base);
    }
    out
}

fn push(out: &mut Vec<(Range<usize>, Kind)>, range: Range<usize>, kind: Kind) {
    if range.is_empty() {
        return;
    }
    match out.last_mut() {
        Some((last, k)) if *k == kind && last.end == range.start => last.end = range.end,
        _ => out.push((range, kind)),
    }
}

fn is_rule(row: &str) -> bool {
    let t = row.trim();
    t.len() >= 3
        && ['-', '*', '_']
            .iter()
            .any(|c| t.chars().all(|x| x == *c || x == ' ') && t.matches(*c).count() >= 3)
}

/// Emphasis, code and links within one line.
fn spans(text: &str, range: Range<usize>, base: Kind, out: &mut Vec<(Range<usize>, Kind)>) {
    let end = range.end;
    let mut at = range.start;
    let mut plain = at;
    while at < end {
        let rest = &text[at..end];
        let Some(c) = rest.chars().next() else { break };
        if c == '\\' {
            at += c.len_utf8() + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        let found = match c {
            '`' => {
                let n = rest.len() - rest.trim_start_matches('`').len();
                closing_code(&rest[n..], n).map(|len| (n, len, n, Kind::Code))
            }
            '*' | '_' => {
                let n = (rest.len() - rest.trim_start_matches(c).len()).min(3);
                // `snake_case` is not emphasis.
                let word = c == '_' && text[range.start..at].ends_with(char::is_alphanumeric);
                let open = !word && rest[n..].starts_with(|x: char| !x.is_whitespace());
                let mark = &rest[..n];
                open.then(|| closing(&rest[n..], mark))
                    .flatten()
                    .map(|len| {
                        let kind = if n == 1 { Kind::Emphasis } else { Kind::Strong };
                        (n, len, n, kind)
                    })
            }
            '~' if rest.starts_with("~~") => {
                closing(&rest[2..], "~~").map(|len| (2, len, 2, Kind::Strike))
            }
            '[' => rest.find("](").and_then(|close| {
                let tail = &rest[close + 2..];
                (!rest[1..close].contains('['))
                    .then(|| tail.find(')'))
                    .flatten()
                    .map(|paren| (1, close - 1, paren + 3, Kind::Link))
            }),
            'h' if (rest.starts_with("https://") || rest.starts_with("http://"))
                && !text[range.start..at].ends_with(char::is_alphanumeric) =>
            {
                let len = rest
                    .find(|x: char| x.is_whitespace() || matches!(x, '<' | '>' | ')'))
                    .unwrap_or(rest.len());
                Some((0, len, 0, Kind::Link))
            }
            _ => None,
        };
        let Some((open, len, close, kind)) = found else {
            at += if matches!(c, '*' | '_' | '`') {
                rest.len() - rest.trim_start_matches(c).len()
            } else {
                c.len_utf8()
            };
            continue;
        };
        push(out, plain..at, base);
        push(out, at..at + open, Kind::Mark);
        push(out, at + open..at + open + len, kind);
        push(out, at + open + len..at + open + len + close, Kind::Mark);
        at += open + len + close;
        plain = at;
    }
    push(out, plain..end, base);
}

/// Length of the content up to a closing run of exactly `n` backticks.
fn closing_code(rest: &str, n: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = rest[at..].find('`') {
        let start = at + found;
        let run = rest[start..].len() - rest[start..].trim_start_matches('`').len();
        if run == n {
            return (start > 0).then_some(start);
        }
        at = start + run;
    }
    None
}

/// Length of the content up to the closing `mark`, which must not follow a space.
fn closing(rest: &str, mark: &str) -> Option<usize> {
    let c = mark.chars().next()?;
    let mut at = 0;
    while let Some(found) = rest[at..].find(mark) {
        let start = at + found;
        let run = rest[start..].len() - rest[start..].trim_start_matches(c).len();
        let after = rest[start + run..].chars().next();
        let glued = c == '_' && after.is_some_and(char::is_alphanumeric);
        if start > 0 && !rest[..start].ends_with(char::is_whitespace) && run >= mark.len() && !glued
        {
            // A longer run closes inner emphasis first; the outer marker is its end.
            return Some(start + run - mark.len());
        }
        at = start + run;
    }
    None
}

/// Text without inline markers, for outline and previews.
pub fn plain(line: &str) -> String {
    let mut out = Vec::new();
    spans(line, 0..line.len(), Kind::Text, &mut out);
    let text: String = out
        .into_iter()
        .filter(|(_, kind)| *kind != Kind::Mark)
        .map(|(range, _)| &line[range])
        .collect();
    text.trim().to_owned()
}

/// A line of the small preview on a library card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewLine {
    pub kind: PreviewKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Heading(u8),
    Text,
    Bullet,
    Number(u64),
    Task(bool),
    Quote,
    Code,
    Rule,
}

/// The first `max` lines with content, without the Markdown characters.
pub fn preview(text: &str, max: usize) -> Vec<PreviewLine> {
    let mut out = Vec::new();
    let mut fences = Fences::default();
    for line in lines(text) {
        if out.len() >= max {
            break;
        }
        let row = text[line].trim_end_matches('\r');
        if fences.step(row) {
            if fence(row).is_none() && !row.trim().is_empty() {
                out.push(PreviewLine {
                    kind: PreviewKind::Code,
                    text: row.to_owned(),
                });
            }
            continue;
        }
        if row.trim().is_empty() {
            continue;
        }
        let (_, found) = marker(row);
        let (kind, content) = match found {
            None if is_rule(row) => (PreviewKind::Rule, row.len()),
            None => (PreviewKind::Text, 0),
            Some((Marker::Heading(level), end)) => (PreviewKind::Heading(level), end),
            Some((Marker::Bullet(_), end)) => (PreviewKind::Bullet, end),
            Some((Marker::Number(n, _), end)) => (PreviewKind::Number(n), end),
            Some((Marker::Task(_, checked), end)) => (PreviewKind::Task(checked), end),
            Some((Marker::Quote, end)) => (PreviewKind::Quote, end),
        };
        out.push(PreviewLine {
            kind,
            text: plain(&row[content..]),
        });
    }
    out
}

/// Entry of the slash menu: what it does and the words that find it (German and English, lowercase).
pub struct SlashCommand {
    pub format: Format,
    pub words: &'static [&'static str],
}

/// Everything the slash menu offers, in the order it shows them.
pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        format: Format::Heading(1),
        words: &["überschrift 1", "h1", "heading 1", "titel", "title"],
    },
    SlashCommand {
        format: Format::Heading(2),
        words: &["überschrift 2", "h2", "heading 2"],
    },
    SlashCommand {
        format: Format::Heading(3),
        words: &["überschrift 3", "h3", "heading 3"],
    },
    SlashCommand {
        format: Format::Bullets,
        words: &["liste", "aufzählung", "punkte", "list", "bullets"],
    },
    SlashCommand {
        format: Format::Numbers,
        words: &[
            "nummerierte liste",
            "nummern",
            "zahlen",
            "numbered list",
            "ordered",
        ],
    },
    SlashCommand {
        format: Format::Tasks,
        words: &[
            "aufgaben",
            "checkliste",
            "kästchen",
            "todo",
            "tasks",
            "checkbox",
            "checklist",
        ],
    },
    SlashCommand {
        format: Format::Table,
        words: &["tabelle", "table"],
    },
    SlashCommand {
        format: Format::Rule,
        words: &[
            "trennlinie",
            "linie",
            "strich",
            "divider",
            "line",
            "rule",
            "hr",
        ],
    },
    SlashCommand {
        format: Format::Quote,
        words: &["zitat", "quote"],
    },
    SlashCommand {
        format: Format::CodeBlock,
        words: &["codeblock", "code"],
    },
    SlashCommand {
        format: Format::Link,
        words: &["link", "verweis", "url"],
    },
];

/// A `/` being typed to choose a block from the slash menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slash {
    /// From the `/` to the cursor, in characters.
    pub range: Range<usize>,
    /// What was typed after the `/`.
    pub query: String,
}

/// Longest word after `/` that still counts as a search in the slash menu.
const SLASH_QUERY: usize = 24;

/// The slash command typed right before `cursor` (characters): a `/` at the start of a line or after a space,
/// followed only by letters and digits. Never in code, so paths and `a/b` stay plain text.
pub fn slash(text: &str, cursor: usize) -> Option<Slash> {
    let at = byte_at(text, cursor);
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line..at];
    let query = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric())
        .last()
        .map_or(before.len(), |(i, _)| i);
    let mark = before[..query].strip_suffix('/')?;
    if !(mark.is_empty() || mark.ends_with([' ', '\t'])) || chars(&before[query..]) > SLASH_QUERY {
        return None;
    }
    // Inline code is open while an odd number of backticks stands before the `/`.
    if mark.matches('`').count() % 2 == 1 || in_code_block(text, at) {
        return None;
    }
    let start = chars(&text[..line + mark.len()]);
    Some(Slash {
        range: start..cursor,
        query: before[query..].to_owned(),
    })
}

/// Commands that fit what was typed after the `/`, in the order of [`SLASH_COMMANDS`]. A word fits when it starts
/// with the query; from three letters on, the query may also stand inside a word. Spaces in a word do not count.
pub fn slash_matches(query: &str) -> Vec<Format> {
    let query = query.to_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|command| {
            command.words.iter().any(|word| {
                let word = word.replace(' ', "");
                word.starts_with(&query) || (query.chars().count() >= 3 && word.contains(&query))
            })
        })
        .map(|command| command.format)
        .collect()
}

/// Takes the typed `/command` (`slash`: characters) out of the text and applies `format` where it stood. A line
/// format (heading, list, quote) changes the line; a table, line or code block goes below what is written.
pub fn slash_apply(text: &str, slash: &Range<usize>, format: Format) -> Edit {
    let mut start = byte_at(text, slash.start);
    let end = byte_at(text, slash.end);
    let block = matches!(format, Format::Table | Format::Rule | Format::CodeBlock);
    if block {
        // The space before the `/` would stay alone at the end of the line.
        let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
        let kept = text[line..start].trim_end_matches([' ', '\t']).len();
        if kept > 0 {
            start = line + kept;
        }
    }
    let out = replaced(text, start..end, "");
    let at = chars(&out[..start]);
    apply(&out, at..at, format)
}

// ------------------------------------------------------------ Writing in the rendered note
//
// There every block is a window onto its text in the source (`markdown_doc::Block::content`). Typing changes that
// part of the source only; Enter and Backspace at the edges of a block follow these rules, so the file stays plain
// Markdown that other programs read the same way.

/// Result of Enter while writing in the rendered note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    pub edit: Edit,
    /// The cursor stands where a new paragraph begins that has no text yet (Markdown has no empty paragraphs): the
    /// page shows an empty line there, and [`insert_paragraph`] makes a block of what is typed into it.
    pub gap: bool,
}

/// Enter at `cursor` (characters) while writing in the rendered note. In a list the next entry starts (an empty entry
/// ends the list), at the end of a heading, paragraph or quote an empty line follows, in the middle the block splits
/// in two, at its start an empty line comes before it. In code it is a plain line break.
pub fn split(text: &str, cursor: usize) -> Split {
    let at = byte_at(text, cursor);
    let keep = |gap: bool| Split {
        edit: Edit {
            text: text.to_owned(),
            selection: cursor..cursor,
        },
        gap,
    };
    let edit = |out: String, at: usize, gap: bool| {
        let cursor = chars(&out[..at]);
        Split {
            edit: Edit {
                text: out,
                selection: cursor..cursor,
            },
            gap,
        }
    };
    if in_code_block(text, at) {
        return edit(replaced(text, at..at, "\n"), at + 1, false);
    }
    let line = touched(text, &(at..at));
    let row = &text[line.clone()];
    let (indent, found) = marker(row);
    let content = line.start + found.map_or(indent, |(_, end)| end);
    let list = matches!(
        found,
        Some((Marker::Bullet(_) | Marker::Number(..) | Marker::Task(..), _))
    );
    if list && at >= content {
        return match enter(text, cursor) {
            // An empty entry ends the list; its line is the place of the new paragraph.
            Some(e) if e.text.len() < text.len() => Split { edit: e, gap: true },
            Some(e) => Split {
                edit: e,
                gap: false,
            },
            None => keep(false),
        };
    }
    if matches!(found, Some((Marker::Quote, _))) && at >= content {
        // `> ` and nested `> > ` in front of the text.
        let prefix_len = row.len() - row.trim_start_matches(['>', ' ', '\t']).len();
        let prefix = &row[..prefix_len];
        let between = prefix.trim_end();
        if row[prefix_len..].trim().is_empty() {
            // An empty line of the quote ends it: the line goes, the new paragraph comes after the quote.
            let above = text[..line.start].trim_end_matches('\n');
            // A line between two paragraphs of the quote goes along.
            let last = above.rsplit('\n').next().unwrap_or(above);
            let above = if last.trim_end() == between {
                above[..above.len() - last.len()].trim_end_matches('\n')
            } else {
                above
            };
            // The last line keeps no line break.
            let kept = above.rsplit('\n').next().unwrap_or(above);
            let above = &above[..above.len() - kept.len() + text_end(kept)];
            let out = format!("{above}{}", &text[line.end..]);
            return edit(out, above.len(), true);
        }
        // The quote goes on in the next line after a line break (two spaces, read the same by every Markdown reader);
        // an empty line keeps its place with a BLANK. A line break the line had stays at its end.
        let start = line.start + prefix_len;
        if text[start..at].trim().is_empty() {
            let new = format!("{prefix}{BLANK}{LINE_BREAK}\n");
            let out = replaced(text, line.start..line.start, &new);
            return edit(out, start + new.len(), false);
        }
        let end = line.start + text_end(row).max(at - line.start);
        let before = text[..at].trim_end_matches([' ', '\t']);
        let after = text[at..end].trim_start_matches([' ', '\t']);
        let after = if after.is_empty() { BLANK } else { after };
        let new = format!("{LINE_BREAK}\n{prefix}");
        let out = format!("{before}{new}{after}{}", &text[end..]);
        return edit(out, before.len() + new.len(), false);
    }
    let next_blank = text[line.end..]
        .strip_prefix('\n')
        .is_none_or(|rest| rest.split('\n').next().is_none_or(|l| l.trim().is_empty()));
    if text[at..line.end].trim().is_empty() && next_blank {
        return edit(text.to_owned(), line.end, true);
    }
    let first_line = text[..line.start].trim_end_matches([' ', '\t']).is_empty()
        || text[..line.start].ends_with("\n\n")
        || found.is_some();
    if at <= content && first_line && !text[content..line.end].trim().is_empty() {
        return edit(text.to_owned(), line.start, true);
    }
    let before = text[..at].trim_end_matches([' ', '\t']);
    let after = text[at..].trim_start_matches([' ', '\t']);
    // At the end of a line of the paragraph, the next line starts the new one.
    let after = after
        .strip_prefix('\n')
        .map_or(after, |rest| rest.trim_start_matches([' ', '\t']));
    let out = format!("{before}\n\n{after}");
    edit(out, before.len() + 2, false)
}

/// `new` as a paragraph of its own at `at` (characters, the place of an empty line, see [`Split::gap`]), with a blank
/// line before and after it. The cursor goes to its end.
pub fn insert_paragraph(text: &str, at: usize, new: &str) -> Edit {
    let at = byte_at(text, at);
    let before = text[..at].trim_end_matches(['\n', ' ', '\t']);
    let after = text[at..].trim_start_matches(['\n', ' ', '\t']);
    let lead = if before.is_empty() { "" } else { "\n\n" };
    let tail = if after.is_empty() {
        if text.ends_with('\n') {
            "\n"
        } else {
            ""
        }
    } else {
        "\n\n"
    };
    let out = format!("{before}{lead}{new}{tail}{after}");
    let cursor = chars(&out[..before.len() + lead.len() + new.len()]);
    Edit {
        text: out,
        selection: cursor..cursor,
    }
}

/// A format chosen while the cursor stands on an empty line (see [`Split::gap`]): an empty heading, list entry or
/// quote to write in, or a table, line or code block.
pub fn insert_format(text: &str, at: usize, format: Format) -> Edit {
    let empty = insert_paragraph(text, at, "");
    apply(&empty.text, empty.selection, format)
}

/// Backspace at `cursor` (characters) at the start of the text of a block while writing in the rendered note: a
/// nested entry moves out one level, a heading, entry or quote becomes a plain paragraph, a plain paragraph joins the
/// block above (a line above goes away). `None`: the cursor is not at the start of a block, or nothing is above.
pub fn join(text: &str, cursor: usize) -> Option<Edit> {
    let at = byte_at(text, cursor);
    let line = touched(text, &(at..at));
    let row = &text[line.clone()];
    let (indent, found) = marker(row);
    if let Some((Marker::Quote, _)) = found {
        let prefix = row.len() - row.trim_start_matches(['>', ' ', '\t']).len();
        if at == line.start + prefix {
            if let Some(edit) = join_quote_line(text, line.clone()) {
                return Some(edit);
            }
        }
    }
    if let Some((kind, end)) = found {
        if at != line.start + end {
            return None;
        }
        if indent > 0 && !matches!(kind, Marker::Heading(_) | Marker::Quote) {
            return Some(self::indent(text, cursor..cursor, true));
        }
        let before = &text[..line.start];
        let lead = if before.is_empty() || before.ends_with("\n\n") {
            ""
        } else {
            "\n"
        };
        let out = format!("{before}{lead}{}", &text[line.start + end..]);
        let cursor = chars(&out[..line.start + lead.len()]);
        return Some(Edit {
            text: out,
            selection: cursor..cursor,
        });
    }
    let start = text[..line.start].trim_end_matches(['\n', ' ', '\t']).len();
    if at != line.start + indent || start == 0 || !text[..line.start].ends_with("\n\n") {
        return None;
    }
    let above = touched(text, &(start..start));
    let prev = &text[above.clone()];
    let cursor = chars(&text[..start]);
    // A line above, or an empty line kept on purpose (a paragraph of a no-break space), goes away.
    let blank = prev.trim().is_empty();
    if found.is_none() && (blank || is_rule(prev) && marker(prev).1.is_none()) {
        let out = replaced(text, above.start..line.start, "");
        let cursor = chars(&out[..above.start]);
        return Some(Edit {
            text: out,
            selection: cursor..cursor,
        });
    }
    if in_code_block(text, start - 1) || prev.trim_start().starts_with('|') {
        return None;
    }
    Some(Edit {
        text: replaced(text, start..line.start + indent, ""),
        selection: cursor..cursor,
    })
}

/// Backspace at the start of a further line of a quote (see `split`): it joins the line above, or an empty line
/// above goes away. `None`: the line above is not a line of the same quote.
fn join_quote_line(text: &str, line: Range<usize>) -> Option<Edit> {
    let depth = |row: &str| {
        let prefix = row.len() - row.trim_start_matches(['>', ' ', '\t']).len();
        (row[..prefix].matches('>').count(), prefix)
    };
    let row = &text[line.clone()];
    let (level, prefix) = depth(row);
    let above = touched(
        text,
        &(line.start.checked_sub(1)?..line.start.checked_sub(1)?),
    );
    let prev = &text[above.clone()];
    let (above_level, above_prefix) = depth(prev);
    // `>` alone stands between two paragraphs of the quote.
    if above_level != level || prev[above_prefix..].is_empty() {
        return None;
    }
    if prev[above_prefix..].trim().is_empty() {
        // An empty line above (a BLANK) goes.
        let out = replaced(text, above.start..line.start, "");
        let cursor = chars(&out[..above.start + prefix]);
        return Some(Edit {
            text: out,
            selection: cursor..cursor,
        });
    }
    // The text joins the line above, which loses its line break; an empty line (a BLANK) leaves nothing behind but
    // its own line break.
    let rest = &row[prefix..];
    let rest_start = if rest.trim().is_empty() {
        line.start + text_end(row)
    } else {
        line.start + prefix
    };
    let end = above.start + text_end(prev);
    let out = replaced(text, end..rest_start, "");
    let cursor = chars(&out[..end]);
    Some(Edit {
        text: out,
        selection: cursor..cursor,
    })
}

/// A line break within a paragraph that every Markdown reader shows: two spaces at the end of the line.
const LINE_BREAK: &str = "  ";

/// End of the text of a line, before a line break at its end (spaces, or a `\`).
fn text_end(row: &str) -> usize {
    let trimmed = row.trim_end_matches([' ', '\t']);
    if trimmed.len() < row.len() {
        trimmed.len()
    } else {
        trimmed.strip_suffix('\\').unwrap_or(trimmed).len()
    }
}

/// Text of an empty line or entry kept on purpose: a no-break space. Markdown has no empty paragraphs, and an empty
/// entry cannot start a nested list; with this they exist and show as empty in every reader.
pub const BLANK: &str = "\u{a0}";

/// Tab (`back`: Shift+Tab) on the list entry at `cursor` (characters) while writing in the rendered note: it moves in
/// or out one level like [`indent`]. An entry that now starts a nested list gets the number 1 and, if it is empty,
/// a [`BLANK`], because Markdown would otherwise read it as text of the entry above. The cursor goes to its text.
pub fn nest(text: &str, cursor: usize, back: bool) -> Edit {
    let moved = indent(text, cursor..cursor, back);
    let out = moved.text;
    let at = byte_at(&out, moved.selection.start);
    let line = touched(&out, &(at..at));
    let row = &out[line.clone()];
    let (depth, found) = marker(row);
    let Some((kind, end)) = found else {
        return Edit {
            text: out,
            selection: moved.selection,
        };
    };
    let above = out[..line.start].trim_end_matches('\n');
    let above_depth = above
        .rsplit('\n')
        .next()
        .map_or(0, |l| l.len() - l.trim_start_matches([' ', '\t']).len());
    let first = depth > above_depth;
    let mut new = row.to_owned();
    let mut end = end;
    if let (Marker::Number(n, c), true, false) = (kind, first, n_is_one(kind)) {
        let digits = n.to_string().len();
        new.replace_range(depth..depth + digits + 1, &format!("1{c}"));
        end = end + 1 - digits;
    }
    if first && new[end..].trim().is_empty() {
        new.truncate(end);
        if !new.ends_with(' ') {
            new.push(' ');
            end += 1;
        }
        new.push_str(BLANK);
    }
    let out = replaced(&out, line.clone(), &new);
    let cursor = chars(&out[..line.start + end]);
    Edit {
        text: out,
        selection: cursor..cursor,
    }
}

/// Delete at `cursor` (characters) at the end of the text of a block while writing in the rendered note: the text of
/// the next block joins it (its marker goes), a divider or an empty line below goes away. `None`: the cursor is not at
/// the end of its line, or code or a table follows.
pub fn join_next(text: &str, cursor: usize) -> Option<Edit> {
    let at = byte_at(text, cursor);
    let line = touched(text, &(at..at));
    if !text[at..line.end].trim_matches([' ', '\t']).is_empty() || in_code_block(text, at) {
        return None;
    }
    let next = lines(text)
        .skip_while(|l| l.start <= line.start)
        .find(|l| !text[l.clone()].trim_matches([' ', '\t']).is_empty())?;
    let row = &text[next.clone()];
    if in_code_block(text, next.start) || row.trim_start().starts_with('|') {
        return None;
    }
    let (indent, found) = marker(row);
    let gone = found.is_none() && (row.trim().is_empty() || is_rule(row));
    let cut = if gone {
        line.end..next.end
    } else {
        at..next.start + found.map_or(indent, |(_, end)| end)
    };
    Some(Edit {
        text: replaced(text, cut, ""),
        selection: cursor..cursor,
    })
}

/// Whole lines from the line of `range.start` to the line of `range.end` (bytes).
pub fn whole_lines(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |i| range.end + i);
    start..end.max(start)
}

/// Takes the whole lines of `range` (bytes) out, e.g. blocks selected together. The blocks around keep their
/// separation, so a list or table stays one when its middle goes. The cursor goes to the end of what is above, with
/// `forward` to the start of what follows.
pub fn remove_lines(text: &str, range: Range<usize>, forward: bool) -> Edit {
    let range = whole_lines(text, range);
    let before = &text[..range.start];
    let after = &text[range.end..];
    let above = before.trim_end_matches('\n');
    let below = after.trim_start_matches('\n');
    let single = |s: &str| s.matches('\n').count() == 1;
    let tight = single(&before[above.len()..]) && single(&after[..after.len() - below.len()]);
    let gap = if above.is_empty() || below.is_empty() {
        ""
    } else if tight {
        "\n"
    } else {
        "\n\n"
    };
    let tail = if below.is_empty() && !above.is_empty() && text.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let out = format!("{above}{gap}{below}{tail}");
    let at = if forward {
        above.len() + gap.len()
    } else {
        above.len()
    };
    let cursor = chars(&out[..at]);
    Edit {
        text: out,
        selection: cursor..cursor,
    }
}

/// A change to the rows or columns of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableEdit {
    RowAbove,
    RowBelow,
    DeleteRow,
    ColumnLeft,
    ColumnRight,
    DeleteColumn,
}

/// Cells of a table line without the pipes at its edges, each trimmed; `\|` stays inside its cell.
fn table_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut escaped = false;
    for c in line.chars() {
        if c == '|' && !escaped {
            cells.push(std::mem::take(&mut cell));
        } else {
            cell.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    cells.push(cell);
    if line.starts_with('|') {
        cells.remove(0);
    }
    if line.ends_with('|') && !line.ends_with("\\|") && !cells.is_empty() {
        cells.pop();
    }
    cells.into_iter().map(|c| c.trim().to_owned()).collect()
}

/// A table line as Kritzel writes it: `| a | b |`, an empty cell `|  |`.
fn table_line(cells: &[String]) -> String {
    let mut out = String::new();
    for cell in cells {
        out.push_str("| ");
        out.push_str(cell);
        out.push(' ');
    }
    out.push('|');
    out
}

/// Changes the rows or columns of the table whose lines `table` (bytes) covers, at cell (`row`, `column`); row 0 is the
/// header, which stays. Returns the text and the cell to write in next. `None`: nothing to change (the header row or
/// the last column cannot go, no row above the header).
pub fn edit_table(
    text: &str,
    table: Range<usize>,
    row: usize,
    column: usize,
    edit: TableEdit,
) -> Option<(String, usize, usize)> {
    let table = whole_lines(text, table);
    let mut rows: Vec<String> = text[table.clone()].split('\n').map(str::to_owned).collect();
    let columns = table_cells(rows.first()?).len().max(1);
    // Line of each row: the header, then the body after the delimiter line.
    let line = if row == 0 { 0 } else { row + 1 };
    if line >= rows.len() {
        return None;
    }
    let empty = || table_line(&vec![String::new(); columns]);
    let target = match edit {
        TableEdit::RowAbove if row == 0 => return None,
        TableEdit::RowAbove => {
            rows.insert(line, empty());
            (row, column)
        }
        TableEdit::RowBelow => {
            rows.insert(if row == 0 { 2 } else { line + 1 }.min(rows.len()), empty());
            (row + 1, column)
        }
        TableEdit::DeleteRow if row == 0 => return None,
        TableEdit::DeleteRow => {
            rows.remove(line);
            let body = rows.len().saturating_sub(2);
            (row.min(body), column)
        }
        TableEdit::DeleteColumn if columns <= 1 => return None,
        TableEdit::ColumnLeft | TableEdit::ColumnRight | TableEdit::DeleteColumn => {
            let at = match edit {
                TableEdit::ColumnRight => column + 1,
                _ => column,
            };
            for (i, line) in rows.iter_mut().enumerate() {
                let mut cells = table_cells(line);
                cells.resize(columns, String::new());
                let at = at.min(cells.len());
                if edit == TableEdit::DeleteColumn {
                    cells.remove(at.min(cells.len() - 1));
                } else {
                    cells.insert(at, if i == 1 { "---".into() } else { String::new() });
                }
                *line = table_line(&cells);
            }
            let next = match edit {
                TableEdit::DeleteColumn => column.min(columns - 2),
                _ => at,
            };
            (row, next)
        }
    };
    Some((replaced(text, table, &rows.join("\n")), target.0, target.1))
}

fn n_is_one(kind: Marker) -> bool {
    matches!(kind, Marker::Number(1, _))
}

/// What a text field of the rendered note writes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Text,
    /// Lines of a code block.
    Code,
    /// A table cell: one line, a `|` in it is kept from ending the cell.
    Cell,
}

/// The source with `range` (bytes, a [`markdown_doc::Block::content`](crate::markdown_doc::Block)) replaced by `new`.
pub fn put(text: &str, range: Range<usize>, new: &str, slot: Slot) -> String {
    let new = match slot {
        Slot::Text => new.to_owned(),
        // The closing fence stays on a line of its own.
        Slot::Code
            if range.is_empty() && !new.is_empty() && !text[range.end..].starts_with('\n') =>
        {
            format!("{new}\n")
        }
        Slot::Code => new.to_owned(),
        Slot::Cell => {
            let mut out = String::with_capacity(new.len());
            let mut escaped = false;
            for c in new.chars() {
                match c {
                    '\n' | '\r' => out.push(' '),
                    '|' if !escaped => out.push_str("\\|"),
                    c => out.push(c),
                }
                escaped = c == '\\' && !escaped;
            }
            out
        }
    };
    replaced(text, range, &new)
}

/// A new empty row below the table row that ends at byte `row_end` (the end of its line), with `columns` cells.
/// Returns the text and the place of its first cell in bytes.
pub fn add_table_row(text: &str, row_end: usize, columns: usize) -> (String, usize) {
    let end = text[row_end..]
        .find('\n')
        .map_or(text.len(), |i| row_end + i);
    let row = format!("\n|{}", "  |".repeat(columns.max(1)));
    (replaced(text, end..end, &row), end + 3)
}

/// Emphasis, code and links of a piece of text without line markers (the text of a block), as consecutive spans.
pub fn inline_spans(text: &str) -> Vec<(Range<usize>, Kind)> {
    let mut out = Vec::new();
    for line in lines(text) {
        spans(text, line.clone(), Kind::Text, &mut out);
        let next = (line.end + 1).min(text.len());
        push(&mut out, line.end..next, Kind::Text);
    }
    out
}

/// All places of `query` in character positions, without regard to case.
pub fn find(text: &str, query: &str) -> Vec<Range<usize>> {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let query: Vec<char> = query.chars().map(fold).collect();
    let text: Vec<char> = text.chars().map(fold).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while !query.is_empty() && at + query.len() <= text.len() {
        if text[at..at + query.len()] == query[..] {
            out.push(at..at + query.len());
            at += query.len();
        } else {
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks the cursor, `<`…`>` the selection.
    fn parse(marked: &str) -> (String, Range<usize>) {
        if let Some(at) = marked.find('|') {
            let at = chars(&marked[..at]);
            return (marked.replacen('|', "", 1), at..at);
        }
        let start = chars(&marked[..marked.find('⟨').unwrap()]);
        let end = chars(&marked[..marked.find('⟩').unwrap()]) - 1;
        (marked.replace(['⟨', '⟩'], ""), start..end)
    }

    fn show(edit: &Edit) -> String {
        let mut out: Vec<char> = edit.text.chars().collect();
        if edit.selection.is_empty() {
            out.insert(edit.selection.start, '|');
        } else {
            out.insert(edit.selection.end, '⟩');
            out.insert(edit.selection.start, '⟨');
        }
        out.into_iter().collect()
    }

    #[track_caller]
    fn check(before: &str, format: Format, after: &str) {
        let (text, sel) = parse(before);
        assert_eq!(show(&apply(&text, sel, format)), after);
    }

    /// The slash command found at the cursor `|`, as the text it covers and the query.
    fn found(marked: &str) -> Option<(String, String)> {
        let (text, sel) = parse(marked);
        slash(&text, sel.start).map(|s| {
            let covered: String = text
                .chars()
                .skip(s.range.start)
                .take(s.range.len())
                .collect();
            (covered, s.query)
        })
    }

    #[test]
    fn a_slash_opens_the_menu_only_where_a_block_can_start() {
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(found("/|"), pair("/", ""));
        assert_eq!(found("eins\n/tab|"), pair("/tab", "tab"));
        assert_eq!(found("- /über|"), pair("/über", "über"));
        assert_eq!(found("Text /h1|"), pair("/h1", "h1"));
        assert_eq!(found("eins\n  /|"), pair("/", ""));
        // Paths, fractions and links stay text.
        assert_eq!(found("a/b|"), None);
        assert_eq!(found("1/2|"), None);
        assert_eq!(found("https://x|"), None);
        // A space after the word or the cursor elsewhere ends it.
        assert_eq!(found("/tab |"), None);
        assert_eq!(found("/ta|b"), pair("/ta", "ta"));
        // Not in code.
        assert_eq!(found("```\n/|\n```"), None);
        assert_eq!(found("`a /|"), None);
        assert_eq!(found("`a` /|"), pair("/", ""));
        assert_eq!(found("/abcdefghijklmnopqrstuvwxyz|"), None);
    }

    #[test]
    fn the_slash_menu_filters_in_both_languages() {
        let all = slash_matches("");
        assert_eq!(all.len(), SLASH_COMMANDS.len());
        assert_eq!(slash_matches("tab"), vec![Format::Table]);
        assert_eq!(slash_matches("TABLE"), vec![Format::Table]);
        assert_eq!(slash_matches("h2"), vec![Format::Heading(2)]);
        assert_eq!(
            slash_matches("überschrift"),
            vec![Format::Heading(1), Format::Heading(2), Format::Heading(3)]
        );
        assert_eq!(slash_matches("heading3"), vec![Format::Heading(3)]);
        assert_eq!(
            slash_matches("liste"),
            vec![Format::Bullets, Format::Numbers, Format::Tasks]
        );
        assert_eq!(slash_matches("todo"), vec![Format::Tasks]);
        assert!(slash_matches("xyz").is_empty());
    }

    #[track_caller]
    fn slashed(before: &str, format: Format, after: &str) {
        let (text, sel) = parse(before);
        let found = slash(&text, sel.start).expect("slash command at the cursor");
        assert_eq!(show(&slash_apply(&text, &found.range, format)), after);
    }

    #[test]
    fn a_slash_command_replaces_what_was_typed() {
        slashed("/h1|", Format::Heading(1), "# |");
        slashed("Titel /h2|", Format::Heading(2), "## Titel |");
        slashed("eins\n/todo|", Format::Tasks, "eins\n- [ ] |");
        slashed("eins\n- /|", Format::Numbers, "eins\n1. |");
        slashed("eins\n/|\nzwei", Format::Rule, "eins\n\n---\n|\nzwei");
        slashed("eins /hr|", Format::Rule, "eins\n\n---\n|");
        slashed(
            "/tab|",
            Format::Table,
            "| ⟨Spalte 1⟩ | Spalte 2 |\n| --- | --- |\n|  |  |",
        );
        slashed("/code|", Format::CodeBlock, "```\n|\n```");
        slashed("Siehe /link|", Format::Link, "Siehe [Text](⟨https://⟩)");
    }

    /// Enter in the rendered note: the text after it, `¶` where the cursor is on an empty line.
    #[track_caller]
    fn enters(before: &str, after: &str) {
        let (text, sel) = parse(before);
        let out = split(&text, sel.start);
        let shown = show(&out.edit);
        let shown = if out.gap {
            shown.replace('|', "¶")
        } else {
            shown
        };
        assert_eq!(shown, after);
    }

    #[test]
    fn enter_in_the_rendered_note_splits_blocks_or_opens_an_empty_line() {
        enters("# Titel|\n\nText", "# Titel¶\n\nText");
        enters("Text|", "Text¶");
        enters("# Ti|tel", "# Ti\n\n|tel");
        enters("ein |Satz", "ein\n\n|Satz");
        enters("eins\nzw|ei", "eins\nzw\n\n|ei");
        enters("eins|\nzwei", "eins\n\n|zwei");
        enters("Text\n\n|Mehr", "Text\n\n¶Mehr");
        // A quote goes on line by line, after a line break of two spaces.
        enters("> Zitat|", "> Zitat  \n> |\u{a0}");
        enters("> Zi|tat", "> Zi  \n> |tat");
        enters("> |Zitat", "> \u{a0}  \n> |Zitat");
        enters("> > tief|", "> > tief  \n> > |\u{a0}");
        enters("> a|  \n> b", "> a  \n> |\u{a0}  \n> b");
        enters("> a|\\\n> b", "> a  \n> |\u{a0}\\\n> b");
        // An empty line of a quote ends it, also between two of its paragraphs.
        enters("> eins  \n> |\u{a0}", "> eins¶");
        enters("> eins  \n> |\u{a0}\n\nText", "> eins¶\n\nText");
        enters("> eins\n>\n> |\u{a0}", "> eins¶");
        enters("> eins->  \n> |\u{a0}", "> eins->¶");
        enters("- eins|", "- eins\n- |");
        enters("- eins\n- |\n\nText", "- eins\n¶\n\nText");
        enters("```\na|\n```", "```\na\n|\n```");
    }

    #[test]
    fn typing_on_an_empty_line_makes_a_paragraph_of_its_own() {
        let typed = |before: &str, new: &str| {
            let (text, sel) = parse(before);
            show(&insert_paragraph(&text, sel.start, new))
        };
        assert_eq!(typed("# Titel|\n\nText", "neu"), "# Titel\n\nneu|\n\nText");
        assert_eq!(typed("- eins\n|\nText", "x"), "- eins\n\nx|\n\nText");
        assert_eq!(typed("|", "x"), "x|");
        assert_eq!(typed("|Text\n", "x"), "x|\n\nText\n");
        assert_eq!(typed("Text\n|", "x"), "Text\n\nx|\n");
        let (text, sel) = parse("Text|\n\nMehr");
        assert_eq!(
            show(&insert_format(&text, sel.start, Format::Heading(2))),
            "Text\n\n## |\n\nMehr"
        );
        assert_eq!(
            show(&insert_format(&text, sel.start, Format::Rule)),
            "Text\n\n---\n|\n\nMehr"
        );
    }

    #[track_caller]
    fn joins(before: &str, after: Option<&str>) {
        let (text, sel) = parse(before);
        assert_eq!(join(&text, sel.start).map(|e| show(&e)).as_deref(), after);
    }

    #[test]
    fn backspace_at_the_start_of_a_block() {
        joins("# |Titel", Some("|Titel"));
        joins("Text\n- |eins", Some("Text\n\n|eins"));
        joins("- a\n  - |b", Some("- a\n- |b"));
        joins("> |Zitat", Some("|Zitat"));
        joins("> eins  \n> |zwei", Some("> eins|zwei"));
        joins("> eins  \n> |\u{a0}", Some("> eins|"));
        joins("> \u{a0}  \n> |zwei", Some("> |zwei"));
        joins("> > a  \n> > |b", Some("> > a|b"));
        joins("> a  \n> |b  \n> c", Some("> a|b  \n> c"));
        joins("> a\\\n> |\u{a0}  \n> c", Some("> a|  \n> c"));
        joins("eins\n\n|zwei", Some("eins|zwei"));
        joins("eins\n\n---\n\n|zwei", Some("eins\n\n|zwei"));
        joins("eins\n\n\u{a0}\n\n|zwei", Some("eins\n\n|zwei"));
        joins("|erste", None);
        joins("eins\n|zwei", None);
        joins("ei|ns", None);
        joins("```\na\n```\n\n|b", None);
    }

    #[test]
    fn tab_starts_a_nested_list_that_markdown_reads_as_one() {
        let nested = |before: &str, back: bool| {
            let (text, sel) = parse(before);
            show(&nest(&text, sel.start, back))
        };
        assert_eq!(nested("1. eins\n2. |", false), "1. eins\n   1. |\u{a0}");
        assert_eq!(nested("- eins\n- |", false), "- eins\n  - |\u{a0}");
        assert_eq!(nested("- eins\n- zw|ei", false), "- eins\n  - |zwei");
        // A second entry of the nested list keeps its number.
        assert_eq!(
            nested("1. a\n   1. b\n   2. c|", false),
            "1. a\n   1. b\n      1. |c"
        );
        assert_eq!(
            nested("1. a\n   1. b\n   2. |c", true),
            "1. a\n   1. b\n2. |c"
        );
    }

    #[test]
    fn delete_at_the_end_of_a_block_joins_the_next() {
        let deleted = |before: &str| {
            let (text, sel) = parse(before);
            join_next(&text, sel.start).map(|e| show(&e))
        };
        assert_eq!(deleted("eins|\n\nzwei").as_deref(), Some("eins|zwei"));
        assert_eq!(deleted("eins|\n\n## zwei").as_deref(), Some("eins|zwei"));
        assert_eq!(deleted("- a|\n  - b\n- c").as_deref(), Some("- a|b\n- c"));
        assert_eq!(
            deleted("eins|\n\n---\n\nzwei").as_deref(),
            Some("eins|\n\nzwei")
        );
        assert_eq!(
            deleted("eins|\n\n\u{a0}\n\nzwei").as_deref(),
            Some("eins|\n\nzwei")
        );
        assert_eq!(deleted("ei|ns\n\nzwei"), None);
        assert_eq!(deleted("eins|"), None);
        assert_eq!(deleted("eins|\n\n| a |\n|---|"), None);
        assert_eq!(deleted("eins|\n\n```\nx\n```"), None);
    }

    #[test]
    fn removing_selected_blocks_keeps_lists_and_tables_together() {
        let removed = |text: &str, what: &str| {
            let at = text.find(what).unwrap();
            remove_lines(text, at..at + what.len(), false).text
        };
        assert_eq!(removed("- a\n- b\n- c\n", "- b"), "- a\n- c\n");
        assert_eq!(
            removed("Text\n\n- a\n- b\n\nMehr\n", "- a\n- b"),
            "Text\n\nMehr\n"
        );
        assert_eq!(removed("# T\n\nText\n", "# T"), "Text\n");
        assert_eq!(removed("Text\n\n---\n", "---"), "Text\n");
        let edit = remove_lines("eins\n\nzwei\n\ndrei", 6..10, true);
        assert_eq!(show(&edit), "eins\n\n|drei");
    }

    #[test]
    fn rows_and_columns_of_a_table_change() {
        let table = "Vor\n\n| A | B |\n| --- | ---: |\n| 1 | 2 |\n| 3 | 4 |\n\nNach";
        let range = 5..table.find("\n\nNach").unwrap();
        let edited = |row, column, edit| edit_table(table, range.clone(), row, column, edit);
        let (out, r, c) = edited(1, 0, TableEdit::DeleteRow).unwrap();
        assert_eq!(out, "Vor\n\n| A | B |\n| --- | ---: |\n| 3 | 4 |\n\nNach");
        assert_eq!((r, c), (1, 0));
        let (out, r, _) = edited(2, 1, TableEdit::RowAbove).unwrap();
        assert_eq!(
            out,
            "Vor\n\n| A | B |\n| --- | ---: |\n| 1 | 2 |\n|  |  |\n| 3 | 4 |\n\nNach"
        );
        assert_eq!(r, 2);
        let (out, r, _) = edited(0, 0, TableEdit::RowBelow).unwrap();
        assert!(out.contains("| --- | ---: |\n|  |  |\n| 1 | 2 |"), "{out}");
        assert_eq!(r, 1);
        let (out, _, c) = edited(1, 0, TableEdit::ColumnRight).unwrap();
        assert_eq!(
            out,
            "Vor\n\n| A |  | B |\n| --- | --- | ---: |\n| 1 |  | 2 |\n| 3 |  | 4 |\n\nNach"
        );
        assert_eq!(c, 1);
        let (out, _, c) = edited(1, 1, TableEdit::DeleteColumn).unwrap();
        assert_eq!(out, "Vor\n\n| A |\n| --- |\n| 1 |\n| 3 |\n\nNach");
        assert_eq!(c, 0);
        assert_eq!(edited(0, 0, TableEdit::DeleteRow), None, "the header stays");
        assert_eq!(table_cells("| a\\|b | c |"), ["a\\|b", "c"]);
    }

    #[test]
    fn cells_and_code_keep_their_form() {
        assert_eq!(put("|  |", 2..2, "a|b\nc", Slot::Cell), "| a\\|b c |");
        assert_eq!(put("| x |", 2..3, "a\\|b", Slot::Cell), "| a\\|b |");
        assert_eq!(put("```\n```", 4..4, "x", Slot::Code), "```\nx\n```");
        assert_eq!(put("```\na\n```", 4..5, "b", Slot::Code), "```\nb\n```");
        assert_eq!(put("# a", 2..3, "b", Slot::Text), "# b");
        let (out, at) = add_table_row("| A | B |\n|---|---|\n| 1 | 2 |\nText", 25, 2);
        assert_eq!(out, "| A | B |\n|---|---|\n| 1 | 2 |\n|  |  |\nText");
        assert_eq!(
            &out[at - 2..at + 1],
            "|  ",
            "in the middle of the empty cell"
        );
    }

    #[test]
    fn inline_spans_of_a_block() {
        let text = "a **b** [c](d)";
        let kinds: Vec<_> = inline_spans(text)
            .into_iter()
            .map(|(r, k)| (&text[r], k))
            .collect();
        assert_eq!(
            kinds,
            [
                ("a ", Kind::Text),
                ("**", Kind::Mark),
                ("b", Kind::Strong),
                ("**", Kind::Mark),
                (" ", Kind::Text),
                ("[", Kind::Mark),
                ("c", Kind::Link),
                ("](d)", Kind::Mark),
            ]
        );
    }

    #[test]
    fn inline_formats_switch_on_and_off() {
        check("ein ⟨großes⟩ Wort", Format::Bold, "ein **⟨großes⟩** Wort");
        check("ein **⟨großes⟩** Wort", Format::Bold, "ein ⟨großes⟩ Wort");
        check("ein ⟨**großes**⟩ Wort", Format::Bold, "ein ⟨großes⟩ Wort");
        check("ein gro|ßes Wort", Format::Italic, "ein *gro|ßes* Wort");
        check("ein *gro|ßes* Wort", Format::Italic, "ein gro|ßes Wort");
        check("leer | hier", Format::Strike, "leer ~~|~~ hier");
        check("leer ~~|~~ hier", Format::Strike, "leer | hier");
        check("⟨ Rand ⟩", Format::Code, " `⟨Rand⟩` ");
    }

    #[test]
    fn bold_and_italic_combine_and_separate() {
        check("**⟨fett⟩**", Format::Italic, "***⟨fett⟩***");
        check("***⟨fett⟩***", Format::Italic, "**⟨fett⟩**");
        check("***⟨fett⟩***", Format::Bold, "*⟨fett⟩*");
        check("*⟨kursiv⟩*", Format::Bold, "***⟨kursiv⟩***");
    }

    #[test]
    fn a_format_comes_off_where_the_selection_has_it_and_back_on_again() {
        // Within a bold part: only the selection loses it.
        check(
            "**eins ⟨zwei⟩ drei**",
            Format::Bold,
            "**eins** ⟨zwei⟩ **drei**",
        );
        check(
            "**eins** ⟨zwei⟩ **drei**",
            Format::Bold,
            "**eins ⟨zwei⟩ drei**",
        );
        // Partly bold: first it comes off, the next time the whole selection gets it.
        check("aa **bb ⟨cc** dd⟩ ee", Format::Bold, "aa **bb** ⟨cc dd⟩ ee");
        check("aa **bb** ⟨cc dd⟩ ee", Format::Bold, "aa **bb ⟨cc dd⟩** ee");
        check("⟨aa **bb⟩ cc**", Format::Bold, "⟨aa bb⟩ **cc**");
        check("⟨aa bb⟩ **cc**", Format::Bold, "**⟨aa bb⟩ cc**");
        check("x **a⟨b**c⟩ y", Format::Bold, "x **a**⟨bc⟩ y");
        check("*eins ⟨zwei* drei⟩", Format::Italic, "*eins* ⟨zwei drei⟩");
        check("~~a ⟨b~~ c⟩", Format::Strike, "~~a~~ ⟨b c⟩");
        check("~~a~~ ⟨b c⟩", Format::Strike, "~~a ⟨b c⟩~~");
        // The word at the cursor.
        check("**eins zw|ei**", Format::Bold, "**eins** zw|ei");
        check("**eins** zw|ei", Format::Bold, "**eins zw|ei**");
    }

    #[test]
    fn new_markers_never_cross_other_formats() {
        check("**ab ⟨cd** ef⟩", Format::Italic, "**ab *⟨cd*** *ef⟩*");
        check("**ab *⟨cd*** *ef⟩*", Format::Italic, "**ab ⟨cd** ef⟩");
        check("**ab *c⟨d* e⟩f**", Format::Bold, "**ab** ***c**⟨d* e⟩**f**");
        check("a ⟨b `co⟩de` c", Format::Bold, "a **⟨b `code`⟩** c");
        check(
            "[li⟨nk](https://x) text⟩",
            Format::Bold,
            "[li**⟨nk**](https://x) **text⟩**",
        );
        check(
            "> **Zi⟨tat**\n> wei⟩ter",
            Format::Bold,
            "> **Zi**⟨tat\n> wei⟩ter",
        );
        // What the reading view makes of it.
        let (text, sel) = parse("**ab *c⟨d* e⟩f**");
        let out = apply(&text, sel, Format::Bold).text;
        let blocks = crate::markdown_doc::parse(&out);
        let crate::markdown_doc::Body::Text(spans) = &blocks[0].body else {
            panic!("a paragraph");
        };
        let looks: Vec<_> = spans
            .iter()
            .map(|s| (s.text.as_str(), s.bold, s.italic))
            .collect();
        assert_eq!(
            looks,
            [
                ("ab", true, false),
                (" ", false, false),
                ("c", true, true),
                ("d", false, true),
                (" e", false, false),
                ("f", true, false),
            ]
        );
    }

    #[test]
    fn several_lines_get_their_own_markers() {
        check(
            "⟨- eins\n\n- zwei⟩",
            Format::Bold,
            "⟨- **eins**\n\n- **zwei**⟩",
        );
        check("⟨- **eins**\n- **zwei**⟩", Format::Bold, "⟨- eins\n- zwei⟩");
    }

    #[test]
    fn line_formats_replace_each_other_and_toggle() {
        check("Tit|el", Format::Heading(2), "## Tit|el");
        check("## Tit|el", Format::Heading(2), "Tit|el");
        check("## Tit|el", Format::Heading(1), "# Tit|el");
        check(
            "⟨eins\nzwei\n\ndrei⟩",
            Format::Numbers,
            "⟨1. eins\n2. zwei\n\n3. drei⟩",
        );
        check(
            "⟨1. eins\n2. zwei⟩",
            Format::Tasks,
            "⟨- [ ] eins\n- [ ] zwei⟩",
        );
        check(
            "⟨- [x] eins\nzwei⟩",
            Format::Tasks,
            "⟨- [x] eins\n- [ ] zwei⟩",
        );
        check("⟨- [x] eins\n- [ ] zwei⟩", Format::Tasks, "⟨eins\nzwei⟩");
        check("  - in|nen", Format::Numbers, "  1. in|nen");
        check("- Pu|nkt", Format::Quote, "> - Pu|nkt");
        check("|", Format::Bullets, "- |");
        check("über|\nunten", Format::Bullets, "- über|\nunten");
    }

    #[test]
    fn blocks_stand_on_their_own_lines() {
        check("Text|", Format::Rule, "Text\n\n---\n|");
        check(
            "a\n⟨let x;⟩\nb",
            Format::CodeBlock,
            "a\n\n```\n⟨let x;⟩\n```\n\nb",
        );
        check("⟨a ``` b⟩", Format::CodeBlock, "````\n⟨a ``` b⟩\n````");
        let table = apply("", 0..0, Format::Table);
        assert!(table.text.starts_with("| Spalte 1 | Spalte 2 |\n| --- |"));
        assert_eq!(table.selection, 2..10);
        check("⟨Kritzel⟩", Format::Link, "[Kritzel](⟨https://⟩)");
        check("⟨https://a.ch/x⟩", Format::Link, "[⟨Text⟩](https://a.ch/x)");
    }

    #[track_caller]
    fn check_enter(before: &str, after: Option<&str>) {
        let (text, sel) = parse(before);
        assert_eq!(enter(&text, sel.start).as_ref().map(show).as_deref(), after);
    }

    #[test]
    fn enter_continues_lists_and_ends_them_on_an_empty_entry() {
        check_enter("- eins|", Some("- eins\n- |"));
        check_enter("  * eins|", Some("  * eins\n  * |"));
        check_enter("9. neun|", Some("9. neun\n10. |"));
        check_enter("- [x] fertig|", Some("- [x] fertig\n- [ ] |"));
        check_enter("> Zi|tat", Some("> Zi\n> |tat"));
        check_enter("- eins\n- |", Some("- eins\n|"));
        check_enter("- [ ] |", Some("|"));
        check_enter("Absatz|", None);
        check_enter("# Titel|", None);
        check_enter("|- eins", None);
        check_enter("```\n- code|\n```", None);
    }

    #[test]
    fn tab_nests_list_entries() {
        let tab = |before: &str, back: bool| {
            let (text, sel) = parse(before);
            show(&indent(&text, sel, back))
        };
        assert_eq!(tab("- a\n- b|", false), "- a\n  - b|");
        assert_eq!(tab("- a\n  - b|", true), "- a\n- b|");
        assert_eq!(tab("1. a\n2. b|", false), "1. a\n   2. b|");
        assert_eq!(tab("⟨- a\n- b⟩", false), "⟨  - a\n  - b⟩");
        assert_eq!(tab("Te|xt", false), "Te    |xt");
        assert_eq!(tab("Te|xt", true), "Te|xt");
    }

    #[test]
    fn tasks_are_checked_in_place() {
        let text = "Liste\n- [ ] ä eins\n- [x] zwei";
        let once = toggle_task(text, 9).unwrap();
        assert_eq!(once, "Liste\n- [x] ä eins\n- [x] zwei");
        assert_eq!(toggle_task(&once, 9).unwrap(), text);
        assert_eq!(toggle_task(text, 2), None);
    }

    #[test]
    fn outline_and_statistics_skip_code() {
        let text =
            "# Über **uns**\n\n```sh\n# kein Titel\n```\n## Zwei ##\n- [x] a\n- [ ] b c\n#kein";
        let titles: Vec<_> = outline(text)
            .into_iter()
            .map(|h| (h.level, h.title, h.at))
            .collect();
        assert_eq!(titles, [(1, "Über uns".into(), 0), (2, "Zwei".into(), 39)]);
        assert_eq!(text.chars().skip(39).take(2).collect::<String>(), "##");
        let stats = stats("- [x] eins zwei\n- [ ] drei – vier\n");
        assert_eq!((stats.words, stats.tasks, stats.done), (4, 2, 1));
    }

    #[test]
    fn highlighting_covers_the_text_without_gaps() {
        let text = "# Ü **f**\r\ntext *k* `c` snake_case_x [L](https://a) https://b.ch\n\n> Zitat\n- [x] ok\n```\n**nicht**\n```\n***beides*** 2 * 3 * 4 \\*x\\*\n---";
        let spans = highlight(text);
        let mut at = 0;
        for (range, _) in &spans {
            assert_eq!(range.start, at);
            assert!(text.is_char_boundary(range.end));
            at = range.end;
        }
        assert_eq!(at, text.len());
        let of = |kind: Kind| -> Vec<&str> {
            spans
                .iter()
                .filter(|(_, k)| *k == kind)
                .map(|(r, _)| &text[r.clone()])
                .collect()
        };
        assert_eq!(of(Kind::Strong), ["f", "beides"]);
        assert_eq!(of(Kind::Emphasis), ["k"]);
        assert_eq!(of(Kind::Code), ["c", "**nicht**\n"]);
        assert_eq!(of(Kind::Link), ["L", "https://b.ch"]);
        assert_eq!(of(Kind::Done), ["ok\n"]);
        assert!(highlight("").is_empty());
    }

    #[test]
    fn no_input_panics() {
        // Every command at every position of awkward text.
        let text = "*ä* **\n- \n1) 🙂\n>\n``` `\n~~x\n\t- [ ]\r\n[a](b\\";
        let n = chars(text);
        highlight(text);
        preview(text, 99);
        for a in 0..=n {
            enter(text, a);
            toggle_task(text, a);
            highlight(&text[..byte_at(text, a)]);
            for b in a..=n {
                for format in [
                    Format::Bold,
                    Format::Italic,
                    Format::Strike,
                    Format::Code,
                    Format::Heading(3),
                    Format::Bullets,
                    Format::Numbers,
                    Format::Tasks,
                    Format::Quote,
                    Format::CodeBlock,
                    Format::Link,
                    Format::Table,
                    Format::Rule,
                ] {
                    let edit = apply(text, a..b, format);
                    assert!(
                        edit.selection.end <= chars(&edit.text),
                        "{format:?} {a} {b}"
                    );
                }
                for back in [false, true] {
                    let edit = indent(text, a..b, back);
                    assert!(edit.selection.end <= chars(&edit.text));
                }
            }
        }
    }

    #[test]
    fn the_preview_shows_content_without_markers() {
        let lines = preview(
            "\n# **Titel**\n\n- [x] fertig\n3. drei\n```\nx = 1\n```\n> so\n",
            9,
        );
        let got: Vec<_> = lines.iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(
            got,
            [
                (PreviewKind::Heading(1), "Titel"),
                (PreviewKind::Task(true), "fertig"),
                (PreviewKind::Number(3), "drei"),
                (PreviewKind::Code, "x = 1"),
                (PreviewKind::Quote, "so"),
            ]
        );
        assert_eq!(preview("a\nb\nc", 2).len(), 2);
    }

    #[test]
    fn find_ignores_case_and_counts_characters() {
        assert_eq!(find("Ä über ÜBER", "über"), [2..6, 7..11]);
        assert_eq!(find("aaa", "aa"), vec![Range { start: 0, end: 2 }]);
        assert!(find("a", "").is_empty() && find("a", "ab").is_empty());
    }
}
