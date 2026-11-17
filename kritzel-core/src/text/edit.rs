//! Edits text boxes without UI: changing runs, arrows while typing, lists (Enter, Tab, shortcuts,
//! numbering, setting the kind). Same rules as `kritzel-web/src/textedit.ts`.
//!
//! Everything works on [`EditState`] (runs + selection `a..b`) and returns a new state; the UI only displays
//! it. Positions count **characters** (`char`, like the egui cursor). The web app counts UTF-16 units; that is
//! the same as long as no character outside the basic plane (e.g. emoji) occurs.

use super::format::{norm_runs, Run, RunStyle};
use super::list::{marker_for, parse_para, parse_paras, ListKind, Para, BULLETS, INDENT};

/// Runs and selection (`a` = anchor, `b` = end; equal = caret). Not necessarily `a <= b`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditState {
    pub runs: Vec<Run>,
    pub a: usize,
    pub b: usize,
}

impl EditState {
    pub fn new(runs: Vec<Run>, a: usize, b: usize) -> EditState {
        EditState { runs, a, b }
    }

    pub fn text(&self) -> String {
        text_of(&self.runs)
    }

    fn caret(&self) -> Option<usize> {
        (self.a == self.b).then_some(self.a)
    }
}

/// Result of an arrow replacement: new state, the typed characters and their position (for Backspace).
#[derive(Clone, Debug, PartialEq)]
pub struct ArrowEdit {
    pub state: EditState,
    pub orig: &'static str,
    pub to: &'static str,
    pub at: usize,
}

/// Replacements while typing; the longer ones first.
pub const ARROWS: [(&str, &str); 4] = [("<->", "↔"), ("<=>", "⇔"), ("->", "→"), ("=>", "⇒")];

pub fn text_of(runs: &[Run]) -> String {
    runs.iter().map(|r| r.s.as_str()).collect()
}

// ---------- Character positions ----------

fn clen(s: &str) -> usize {
    s.chars().count()
}

fn byte_at(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(i, _)| i)
}

/// Characters `a..b` (character positions).
fn cslice(s: &str, a: usize, b: usize) -> &str {
    let start = byte_at(s, a);
    let end = start + byte_at(&s[start..], b.saturating_sub(a));
    &s[start..end]
}

fn cslice_from(s: &str, a: usize) -> &str {
    &s[byte_at(s, a)..]
}

/// Shifts a position when `old` characters at `at` were replaced by `new` characters (prefix of a paragraph).
fn shift_head(x: usize, at: usize, old: usize, new: usize) -> usize {
    if x >= at + old {
        x + new - old
    } else if x > at {
        at + new
    } else {
        x
    }
}

// ---------- Runs ----------

/// Style at a position: that of the character before it, at the start that of the first. Newly typed characters get it.
pub fn style_at(runs: &[Run], pos: usize) -> RunStyle {
    let mut i = 0;
    for r in runs {
        let n = clen(&r.s);
        if pos <= i + n && (pos > i || i == 0) {
            return r.style.clone();
        }
        i += n;
    }
    runs.last().map(|r| r.style.clone()).unwrap_or_default()
}

/// Every run with its range `[s0, s1)`.
fn spans(runs: &[Run]) -> impl Iterator<Item = (usize, usize, &Run)> {
    runs.iter().scan(0, |i, r| {
        let s0 = *i;
        *i += clen(&r.s);
        Some((s0, *i, r))
    })
}

fn piece(r: &Run, from: usize, to: usize) -> Run {
    Run {
        s: cslice(&r.s, from, to).to_string(),
        style: r.style.clone(),
    }
}

/// Replaces the range `[a, b)` with `ins`, with style `style` (otherwise the style at `a`).
pub fn splice(runs: &[Run], a: usize, b: usize, ins: &str, style: Option<RunStyle>) -> Vec<Run> {
    let style = style.unwrap_or_else(|| style_at(runs, a));
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut new = Some(Run {
        s: ins.to_string(),
        style,
    });
    let mut put = |out: &mut Vec<Run>| {
        if let Some(r) = new.take().filter(|r| !r.s.is_empty()) {
            out.push(r);
        }
    };
    for (s0, s1, r) in spans(runs) {
        if s1 <= a {
            out.push(r.clone());
            continue;
        }
        if s0 >= b {
            put(&mut out);
            out.push(r.clone());
            continue;
        }
        if s0 < a {
            out.push(piece(r, 0, a - s0));
        }
        put(&mut out);
        if s1 > b {
            out.push(piece(r, b - s0, s1 - s0));
        }
    }
    put(&mut out);
    norm_runs(&out)
}

/// Runs in the range `[a, b)` with their style.
pub fn slice(runs: &[Run], a: usize, b: usize) -> Vec<Run> {
    let out: Vec<Run> = spans(runs)
        .filter(|(s0, s1, _)| *s1 > a && *s0 < b)
        .map(|(s0, s1, r)| piece(r, a.max(s0) - s0, b.min(s1) - s0))
        .collect();
    norm_runs(&out)
}

/// Changes the style in the range (`patch` sets or removes values).
pub fn apply_style(runs: &[Run], a: usize, b: usize, patch: impl Fn(&mut RunStyle)) -> Vec<Run> {
    if b <= a {
        return runs.to_vec();
    }
    let mut out = Vec::with_capacity(runs.len() + 2);
    for (s0, s1, r) in spans(runs) {
        if s1 <= a || s0 >= b {
            out.push(r.clone());
            continue;
        }
        let (lo, hi) = (a.max(s0) - s0, b.min(s1) - s0);
        if lo > 0 {
            out.push(piece(r, 0, lo));
        }
        let mut m = piece(r, lo, hi);
        patch(&mut m.style);
        out.push(m);
        if hi < s1 - s0 {
            out.push(piece(r, hi, s1 - s0));
        }
    }
    norm_runs(&out)
}

/// Do all characters in the range satisfy the condition (e.g. bold)? Empty range: style at the position.
pub fn all_have(runs: &[Run], a: usize, b: usize, has: impl Fn(&RunStyle) -> bool) -> bool {
    if b <= a {
        return has(&style_at(runs, a));
    }
    spans(runs)
        .filter(|(s0, s1, _)| *s1 > a && *s0 < b)
        .all(|(_, _, r)| has(&r.style))
}

/// Common value in the range (display in the menu); `None` = mixed. Empty range: value at the position.
pub fn common<T: PartialEq>(
    runs: &[Run],
    a: usize,
    b: usize,
    get: impl Fn(&RunStyle) -> T,
) -> Option<T> {
    if b <= a {
        return Some(get(&style_at(runs, a)));
    }
    let mut values = spans(runs)
        .filter(|(s0, s1, _)| *s1 > a && *s0 < b)
        .map(|(_, _, r)| get(&r.style));
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

/// Inserts at the selection (replaces it), caret afterwards.
pub fn insert(st: &EditState, s: &str, style: Option<RunStyle>) -> EditState {
    let (a, b) = (st.a.min(st.b), st.a.max(st.b));
    let style = style.unwrap_or_else(|| style_at(&st.runs, a));
    let p = a + clen(s);
    EditState::new(splice(&st.runs, a, b, s, Some(style)), p, p)
}

/// Result of [`sync_text`]: new runs and what has changed.
#[derive(Clone, Debug, PartialEq)]
pub struct TextChange {
    pub runs: Vec<Run>,
    /// Position of the change (characters).
    pub at: usize,
    /// Number of removed characters.
    pub removed: usize,
    pub inserted: String,
}

/// Adapts the runs to a freely changed text (typing, deleting, pasting in a text field of the UI).
/// The common start and common end stay with their style; in between is replaced, new characters get
/// the style before them. `caret` (caret in the new text) resolves ambiguities like typing "a" next to "a".
pub fn sync_text(runs: &[Run], new: &str, caret: Option<usize>) -> TextChange {
    let old: Vec<char> = text_of(runs).chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let mut p = old
        .iter()
        .zip(&new_chars)
        .take_while(|(a, b)| a == b)
        .count();
    if let Some(c) = caret {
        // The caret sits behind the inserted text: start at most caret minus growth.
        p = p.min(c.saturating_sub(new_chars.len().saturating_sub(old.len())));
    }
    let max_s = old.len().min(new_chars.len()) - p;
    let s = old[p..]
        .iter()
        .rev()
        .zip(new_chars[p..].iter().rev())
        .take(max_s)
        .take_while(|(a, b)| a == b)
        .count();
    let removed = old.len() - p - s;
    let inserted: String = new_chars[p..new_chars.len() - s].iter().collect();
    let runs = if removed == 0 && inserted.is_empty() {
        runs.to_vec()
    } else {
        splice(runs, p, p + removed, &inserted, None)
    };
    TextChange {
        runs,
        at: p,
        removed,
        inserted,
    }
}

/// Inserts formatted runs at the selection (replaces it), then renumbers lists.
/// Every run keeps its style (paste with formatting).
pub fn insert_runs(st: &EditState, pieces: &[Run]) -> EditState {
    let (a, b) = (st.a.min(st.b), st.a.max(st.b));
    let mut runs = splice(&st.runs, a, b, "", None);
    let mut p = a;
    for r in pieces.iter().filter(|r| !r.s.is_empty()) {
        runs = splice(&runs, p, p, &r.s, Some(r.style.clone()));
        p += clen(&r.s);
    }
    renumber(&EditState::new(runs, p, p))
}

// ---------- Pfeile ----------

/// After typing (the character before the caret is the new one): insert an arrow?
pub fn auto_arrow(st: &EditState) -> Option<ArrowEdit> {
    let p = st.caret()?;
    let t = st.text();
    let (from, to) = ARROWS.into_iter().find(|(from, _)| {
        let n = clen(from);
        p >= n && cslice(&t, p - n, p) == *from
    })?;
    let at = p - clen(from);
    let style = style_at(&st.runs, at + 1);
    let q = at + clen(to);
    Some(ArrowEdit {
        state: EditState::new(splice(&st.runs, at, p, to, Some(style)), q, q),
        orig: from,
        to,
        at,
    })
}

/// Backspace right after an arrow: back to the typed characters. `None` if something else happened in the meantime.
pub fn undo_arrow(st: &EditState, last: &ArrowEdit) -> Option<EditState> {
    let p = st.caret()?;
    let n = clen(last.to);
    if p != last.at + n || cslice(&st.text(), last.at, p) != last.to {
        return None;
    }
    let style = style_at(&st.runs, last.at + 1);
    let q = last.at + clen(last.orig);
    Some(EditState::new(
        splice(&st.runs, last.at, p, last.orig, Some(style)),
        q,
        q,
    ))
}

// ---------- Listen ----------

fn line_starts(t: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            t.chars()
                .enumerate()
                .filter(|(_, c)| *c == '\n')
                .map(|(i, _)| i + 1),
        )
        .collect()
}

/// Paragraph for a position: number, start, end (without the line break).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParaPos {
    pub i: usize,
    pub start: usize,
    pub end: usize,
}

pub fn para_at(t: &str, pos: usize) -> ParaPos {
    let ls = line_starts(t);
    let i = ls.iter().rposition(|s| *s <= pos).unwrap_or(0);
    let end = ls.get(i + 1).map_or(clen(t), |s| s - 1);
    ParaPos {
        i,
        start: ls[i],
        end,
    }
}

fn ordered(k: ListKind) -> bool {
    !matches!(k, ListKind::Bullet | ListKind::Arrow)
}

/// List marker of a paragraph as it appears in the text.
fn marker_text<'a>(line: &'a str, p: &Para) -> &'a str {
    cslice(line, p.indent, p.head.saturating_sub(1))
}

/// Kind for a new (deeper) level: that of the previous entry on this level, otherwise the classic sequence
/// (1. → a. → i.; A. → 1.; I. → A.; bullets and arrows stay).
pub fn kind_for_level(
    paras: &[Para],
    idx: usize,
    level: usize,
    parent: Option<ListKind>,
) -> ListKind {
    for p in paras[..idx].iter().rev() {
        let Some(kind) = p.kind else { break };
        if p.level < level {
            break;
        }
        if p.level == level {
            return kind;
        }
    }
    use ListKind::*;
    match parent {
        None => Bullet,
        Some(k @ (Bullet | Arrow)) => k,
        Some(Num) => Alpha,
        Some(Alpha) => Roman,
        Some(AlphaUpper) => Num,
        Some(Roman) => Alpha,
        Some(RomanUpper) => AlphaUpper,
    }
}

/// Resets list markers: numbers count continuously per level (restart under a new parent entry,
/// after an empty line or a paragraph without marker and without indent). Bullets match the
/// level. The first entry of the top level keeps its start number, sublists start at 1.
pub fn renumber(st: &EditState) -> EditState {
    let t = st.text();
    let paras = parse_paras(&t);
    let ls = line_starts(&t);
    let lines: Vec<&str> = t.split('\n').collect();
    let mut counter: Vec<Option<u32>> = Vec::new();
    let mut kinds: Vec<Option<ListKind>> = Vec::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for (i, p) in paras.iter().enumerate() {
        let Some(kind) = p.kind else {
            if lines[i].trim().is_empty() || p.indent < INDENT.len() {
                counter.clear();
                kinds.clear();
            }
            continue;
        };
        counter.resize(p.level + 1, None);
        kinds.resize(p.level + 1, None);
        let v = match counter[p.level] {
            Some(c) if ordered(kind) && kinds[p.level] == Some(kind) => c + 1,
            _ if ordered(kind) && p.level == 0 => p.value,
            _ => 1,
        };
        counter[p.level] = Some(v);
        kinds[p.level] = Some(kind);
        let want = marker_for(kind, v, p.level);
        let have = marker_text(lines[i], p);
        if want != have {
            edits.push((ls[i] + p.indent, clen(have), want));
        }
    }
    let (mut runs, mut a, mut b) = (st.runs.clone(), st.a, st.b);
    for (at, len, to) in edits.into_iter().rev() {
        let style = style_at(&runs, at + 1);
        runs = splice(&runs, at, at + len, &to, Some(style));
        let new = clen(&to);
        let fix = |x: usize| {
            if x > at {
                (x + new).saturating_sub(len).max(at)
            } else {
                x
            }
        };
        (a, b) = (fix(a), fix(b));
    }
    EditState::new(runs, a, b)
}

/// Enter in a list entry: start the next entry; empty entry → one level up; on the
/// top level the list ends. `None` = not a list entry, normal line break.
pub fn list_enter(st: &EditState) -> Option<EditState> {
    let pos = st.caret()?;
    let t = st.text();
    let pa = para_at(&t, pos);
    let line = cslice(&t, pa.start, pa.end);
    let paras = parse_paras(&t);
    let p = paras[pa.i];
    let kind = p.kind?;
    if pos < pa.start + p.head {
        return None;
    }
    let rest = cslice_from(line, p.head);
    let trailing = clen(line) - clen(line.trim_end());
    if rest.trim().is_empty() && pos >= pa.end - trailing {
        if p.level > 0 {
            return Some(renumber(&set_level(st, pa.i, p.level - 1)));
        }
        let style = style_at(&st.runs, pa.start + 1);
        let runs = splice(&st.runs, pa.start, pa.end, "", Some(style));
        return Some(EditState::new(runs, pa.start, pa.start));
    }
    let value = if ordered(kind) { p.value + 1 } else { 1 };
    let ins = format!(
        "\n{}{} ",
        " ".repeat(p.indent),
        marker_for(kind, value, p.level)
    );
    let style = style_at(&st.runs, pa.start + p.indent + 1);
    let runs = splice(&st.runs, pos, pos, &ins, Some(style));
    let q = pos + clen(&ins);
    Some(renumber(&EditState::new(runs, q, q)))
}

/// Sets the level of a list entry (indent and matching marker).
pub fn set_level(st: &EditState, pi: usize, level: usize) -> EditState {
    let t = st.text();
    let ls = line_starts(&t);
    let paras = parse_paras(&t);
    let p = paras[pi];
    let Some(own) = p.kind else {
        return st.clone();
    };
    let parent = paras[..pi]
        .iter()
        .rev()
        .map_while(|q| q.kind.map(|k| (q.level, k)))
        .find(|(l, _)| *l < level)
        .map(|(_, k)| k);
    let kind = if level == p.level {
        own
    } else if level == 0 {
        // Back to the top level: kind of the last entry there.
        paras[..pi]
            .iter()
            .rev()
            .find(|q| q.kind.is_some() && q.level == 0)
            .and_then(|q| q.kind)
            .unwrap_or(own)
    } else {
        kind_for_level(&paras, pi, level, Some(parent.unwrap_or(own)))
    };
    let head = format!("{}{} ", INDENT.repeat(level), marker_for(kind, 1, level));
    let at = ls[pi];
    let style = style_at(&st.runs, at + p.indent + 1);
    let runs = splice(&st.runs, at, at + p.head, &head, Some(style));
    let n = clen(&head);
    EditState::new(
        runs,
        shift_head(st.a, at, p.head, n),
        shift_head(st.b, at, p.head, n),
    )
}

/// Tab (`out = false`) / Shift+Tab (`out = true`): all list entries of the selection one level deeper/higher.
/// Deeper only if an entry of at least this level stands above. `None` = no list entry affected.
pub fn list_tab(st: &EditState, out: bool) -> Option<EditState> {
    let t = st.text();
    let (p0, p1) = (para_at(&t, st.a.min(st.b)), para_at(&t, st.a.max(st.b)));
    let mut ed = st.clone();
    let mut any = false;
    for i in p0.i..=p1.i {
        let paras = parse_paras(&ed.text());
        let p = paras[i];
        if p.kind.is_none() || (out && p.level == 0) {
            continue;
        }
        if !out
            && i > 0
            && paras[i - 1]
                .kind
                .is_none_or(|_| paras[i - 1].level < p.level)
        {
            continue;
        }
        let level = if out { p.level - 1 } else { p.level + 1 };
        ed = set_level(&ed, i, level);
        any = true;
    }
    any.then(|| renumber(&ed))
}

/// Shortcuts when typing the space: at the start of a line "- " / "* " → bullet of the level; right after
/// a list marker "- " or "→ " → the entry becomes a bullet or arrow respectively (same level).
pub fn list_shortcut(st: &EditState) -> Option<EditState> {
    let pos = st.caret()?;
    let t = st.text();
    let pa = para_at(&t, pos);
    let before = cslice(&t, pa.start, pos);
    let spaces = clen(before) - clen(before.trim_start_matches(' '));
    let rest = &before[spaces..];
    if rest == "- " || rest == "* " {
        let bullet = BULLETS[(spaces / INDENT.len()) % BULLETS.len()].to_string();
        let at = pa.start + spaces;
        let style = style_at(&st.runs, at + 1);
        let runs = splice(&st.runs, at, at + 1, &bullet, Some(style));
        return Some(renumber(&EditState::new(runs, pos, pos)));
    }
    let p = parse_para(before, None);
    p.kind?;
    let kind = match cslice_from(before, p.head) {
        "→ " => ListKind::Arrow,
        "- " | "* " => ListKind::Bullet,
        _ => return None,
    };
    let head = format!("{}{} ", " ".repeat(p.indent), marker_for(kind, 1, p.level));
    let style = style_at(&st.runs, pa.start + p.indent + 1);
    let runs = splice(&st.runs, pa.start, pos, &head, Some(style));
    let q = pa.start + clen(&head);
    Some(renumber(&EditState::new(runs, q, q)))
}

/// List kind via the menu: all paragraphs of the selection get this kind (`None` = remove list, indent stays).
pub fn set_list_kind(st: &EditState, kind: Option<ListKind>) -> EditState {
    let t = st.text();
    let (p0, p1) = (para_at(&t, st.a.min(st.b)), para_at(&t, st.a.max(st.b)));
    let mut ed = st.clone();
    for i in (p0.i..=p1.i).rev() {
        let tt = ed.text();
        let at = line_starts(&tt)[i];
        let p = parse_paras(&tt)[i];
        let level = if p.kind.is_some() {
            p.level
        } else {
            p.indent / INDENT.len()
        };
        let head = match kind {
            Some(k) => format!("{}{} ", INDENT.repeat(level), marker_for(k, 1, level)),
            None => " ".repeat(p.indent),
        };
        let old = if p.kind.is_some() { p.head } else { p.indent };
        let style = style_at(&ed.runs, at + old + 1);
        let runs = splice(&ed.runs, at, at + old, &head, Some(style));
        let n = clen(&head);
        ed = EditState::new(
            runs,
            shift_head(ed.a, at, old, n),
            shift_head(ed.b, at, old, n),
        );
    }
    renumber(&ed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed(text: &str) -> EditState {
        let n = clen(text);
        ed_at(text, n, n)
    }

    fn ed_at(text: &str, a: usize, b: usize) -> EditState {
        let runs = if text.is_empty() {
            Vec::new()
        } else {
            vec![Run::plain(text)]
        };
        EditState::new(runs, a, b)
    }

    fn bold(s: &str) -> Run {
        let mut r = Run::plain(s);
        r.style.b = true;
        r
    }

    /// Typing as in the editor: insert characters, then check shortcuts/arrows; '\n' = Enter.
    fn typed(mut e: EditState, s: &str) -> EditState {
        for ch in s.chars() {
            if ch == '\n' {
                e = list_enter(&e).unwrap_or_else(|| insert(&e, "\n", None));
                continue;
            }
            e = insert(&e, &ch.to_string(), None);
            if ch == ' ' {
                e = list_shortcut(&e).unwrap_or(e);
            }
            if ch == '>' {
                e = auto_arrow(&e).map_or(e, |r| r.state);
            }
        }
        e
    }

    fn t(e: &EditState) -> String {
        e.text()
    }

    #[test]
    fn stuecke_einfuegen_stil_setzen_gemeinsame_werte() {
        let r = vec![bold("ab"), Run::plain("cd")];
        assert_eq!(splice(&r, 2, 2, "X", None), [bold("abX"), Run::plain("cd")]);
        assert_eq!(splice(&r, 1, 3, "Y", None), [bold("aY"), Run::plain("d")]);
        assert_eq!(splice(&r, 0, 0, "Z", None), [bold("Zab"), Run::plain("cd")]);
        let r = apply_style(&[Run::plain("Hallo Welt")], 6, 10, |s| {
            s.b = true;
            s.hl = Some(5);
        });
        let mut welt = bold("Welt");
        welt.style.hl = Some(5);
        assert_eq!(r, [Run::plain("Hallo "), welt.clone()]);
        let unbold = apply_style(&r, 0, 10, |s| s.b = false);
        welt.style.b = false;
        assert_eq!(unbold, [Run::plain("Hallo "), welt]);
        assert!(all_have(&r, 6, 10, |s| s.b));
        assert!(!all_have(&r, 4, 10, |s| s.b));
        assert_eq!(common(&r, 6, 10, |s| s.hl), Some(Some(5)));
        assert_eq!(common(&r, 0, 10, |s| s.hl), None);
        assert_eq!(
            slice(&r, 4, 8),
            [Run::plain("o "), {
                let mut w = bold("We");
                w.style.hl = Some(5);
                w
            }]
        );
    }

    #[test]
    fn pfeile_und_ruecktaste() {
        assert_eq!(t(&typed(ed(""), "a -> b")), "a → b");
        assert_eq!(t(&typed(ed(""), "x => y")), "x ⇒ y");
        assert_eq!(t(&typed(ed(""), "a <-> b")), "a ↔ b");
        assert_eq!(t(&typed(ed(""), "a <=> b")), "a ⇔ b");
        assert_eq!(t(&typed(ed(""), "a > b - c")), "a > b - c");
        let r = auto_arrow(&insert(&ed("a -"), ">", None)).unwrap();
        assert_eq!((t(&r.state), r.orig), ("a →".to_string(), "->"));
        let back = undo_arrow(&r.state, &r).unwrap();
        assert_eq!((t(&back), back.a), ("a ->".to_string(), 4));
        assert_eq!(
            undo_arrow(&insert(&r.state, "x", None), &r),
            None,
            "nur direkt danach"
        );
        let f = auto_arrow(&EditState::new(vec![Run::plain("a "), bold("->")], 4, 4)).unwrap();
        assert_eq!(f.state.runs, [Run::plain("a "), bold("→")]);
    }

    #[test]
    fn bisheriges_verhalten_bleibt() {
        let e = typed(ed(""), "Liste\n- eins\nzwei\n\n1. a\nb");
        assert_eq!(t(&e), "Liste\n• eins\n• zwei\n1. a\n2. b");
    }

    #[test]
    fn eingabe_setzt_alle_arten_fort() {
        assert_eq!(t(&typed(ed(""), "-> eins\nzwei")), "→ eins\n→ zwei");
        assert_eq!(t(&typed(ed(""), "a. x\ny\nz")), "a. x\nb. y\nc. z");
        assert_eq!(t(&typed(ed(""), "A. x\ny")), "A. x\nB. y");
        assert_eq!(
            t(&typed(ed(""), "i. x\ny\nz\nw")),
            "i. x\nii. y\niii. z\niv. w"
        );
        assert_eq!(t(&typed(ed(""), "I. x\ny\nz")), "I. x\nII. y\nIII. z");
        assert_eq!(
            t(&typed(ed(""), "3. x\ny")),
            "3. x\n4. y",
            "Startzahl bleibt"
        );
    }

    #[test]
    fn tab_und_umschalt_tab() {
        let mut e = typed(ed(""), "1. eins\nzwei");
        e = list_tab(&e, false).unwrap();
        assert_eq!(t(&e), "1. eins\n   a. zwei");
        e = typed(e, "\ndrei");
        assert_eq!(t(&e), "1. eins\n   a. zwei\n   b. drei");
        e = list_tab(&e, false).unwrap();
        assert_eq!(t(&e), "1. eins\n   a. zwei\n      i. drei");
        e = list_tab(&e, true).unwrap();
        e = list_tab(&e, true).unwrap();
        assert_eq!(t(&e), "1. eins\n   a. zwei\n2. drei");
        let mut b = typed(ed(""), "- a\nb");
        b = list_tab(&b, false).unwrap();
        assert_eq!(t(&b), "• a\n   ◦ b");
        b = typed(b, "\nc");
        b = list_tab(&b, false).unwrap();
        assert_eq!(t(&b), "• a\n   ◦ b\n      ▪ c");
        assert_eq!(t(&typed(ed(""), "1. a\n- x")), "1. a\n• x");
        assert_eq!(t(&typed(ed(""), "1. a\n-> x")), "1. a\n→ x");
        assert_eq!(list_tab(&ed("Text ohne Liste"), false), None);
    }

    #[test]
    fn leerer_eintrag_erst_hoeher_dann_ende() {
        let mut e = typed(ed(""), "1. a\n");
        e = list_tab(&e, false).unwrap();
        assert_eq!(t(&e), "1. a\n   a. ");
        e = typed(e, "\n");
        assert_eq!(t(&e), "1. a\n2. ");
        e = typed(e, "\n");
        assert_eq!(t(&e), "1. a\n");
    }

    #[test]
    fn nummerieren() {
        assert_eq!(t(&renumber(&ed("1. a\n5. b\n9. c"))), "1. a\n2. b\n3. c");
        assert_eq!(
            t(&renumber(&ed("1. a\n2. b\n\n7. c\n1. d"))),
            "1. a\n2. b\n\n7. c\n8. d"
        );
        assert_eq!(
            t(&renumber(&ed("1. a\n   a. x\n   c. y\n2. b\n   d. z"))),
            "1. a\n   a. x\n   b. y\n2. b\n   a. z"
        );
        let r = renumber(&EditState::new(
            vec![Run::plain("1. a\n"), bold("7. b")],
            9,
            9,
        ));
        assert_eq!((t(&r), r.a), ("1. a\n2. b".to_string(), 9));
    }

    #[test]
    fn listenart_ueber_das_menue() {
        let mut e = ed_at("eins\nzwei\ndrei", 0, 13);
        e = set_list_kind(&e, Some(ListKind::RomanUpper));
        assert_eq!(t(&e), "I. eins\nII. zwei\nIII. drei");
        let all = |e: &EditState| ed_at(&t(e), 0, clen(&t(e)));
        e = set_list_kind(&all(&e), Some(ListKind::Alpha));
        assert_eq!(t(&e), "a. eins\nb. zwei\nc. drei");
        e = set_list_kind(&all(&e), Some(ListKind::Arrow));
        assert_eq!(t(&e), "→ eins\n→ zwei\n→ drei");
        e = set_list_kind(&all(&e), None);
        assert_eq!(t(&e), "eins\nzwei\ndrei");
        assert_eq!(
            t(&set_list_kind(&ed_at("a\nb\nc", 2, 2), Some(ListKind::Num))),
            "a\n1. b\nc"
        );
    }

    #[test]
    fn umlaute_und_zeichenpositionen() {
        let e = typed(ed(""), "- Grüsse\nÄpfel");
        assert_eq!(t(&e), "• Grüsse\n• Äpfel");
        assert_eq!(e.a, clen(&t(&e)));
        let r = apply_style(&[Run::plain("Grüsse")], 2, 4, |s| s.b = true);
        assert_eq!(r, [Run::plain("Gr"), bold("üs"), Run::plain("se")]);
    }

    #[test]
    fn freie_aenderung_behaelt_stil() {
        let runs = vec![bold("Hallo"), Run::plain(" Welt")];
        // Typing at the end of the bold word: new character bold.
        let c = sync_text(&runs, "Hallo! Welt", Some(6));
        assert_eq!(c.runs, [bold("Hallo!"), Run::plain(" Welt")]);
        assert_eq!((c.at, c.removed, c.inserted.as_str()), (5, 0, "!"));
        // Deleting across the boundary.
        let c = sync_text(&runs, "Halt", Some(3));
        assert_eq!(c.runs, [bold("Hal"), Run::plain("t")]);
        // Equal characters: the caret decides where the insertion happened.
        let aa = vec![bold("a"), Run::plain("a")];
        assert_eq!(sync_text(&aa, "aaa", Some(1)).at, 0);
        assert_eq!(
            sync_text(&aa, "aaa", Some(1)).runs,
            [bold("aa"), Run::plain("a")]
        );
        assert_eq!(
            sync_text(&aa, "aaa", Some(3)).runs,
            [bold("a"), Run::plain("aa")]
        );
        // Unchanged.
        let same = sync_text(&runs, "Hallo Welt", None);
        assert_eq!(
            (same.runs, same.removed, same.inserted.is_empty()),
            (runs.clone(), 0, true)
        );
        // Everything replaced (pasting over a selection).
        let c = sync_text(&runs, "Neu", Some(3));
        assert_eq!(c.runs, [bold("Neu")]);
    }

    #[test]
    fn einfuegen_mit_formatierung() {
        let st = EditState::new(vec![Run::plain("ab")], 1, 1);
        let out = insert_runs(&st, &[bold("X"), Run::plain("y")]);
        assert_eq!(out.runs, [Run::plain("a"), bold("X"), Run::plain("yb")]);
        assert_eq!((out.a, out.b), (3, 3));
        // Over a selection, with a list: gets renumbered.
        let st = EditState::new(vec![Run::plain("1. a\n2. b")], 9, 9);
        let out = insert_runs(&st, &[Run::plain("\n7. c")]);
        assert_eq!(text_of(&out.runs), "1. a\n2. b\n3. c");
    }
}
