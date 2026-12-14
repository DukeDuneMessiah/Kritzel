//! Writing right in the rendered note (the view "Schreiben"): the note looks as when reading, and the block being
//! written in becomes a text field with only its text, without `#`, `- ` or `|`. The field is a window onto the
//! source (`markdown_doc::Block::content`): what is typed replaces exactly that part of the file, Enter and Backspace
//! at its edges follow the rules of `kritzel_core::markdown` (`split`, `join`, `insert_paragraph`), so the file stays
//! plain Markdown. Bold, code and links show their markers only next to the cursor.
//!
//! The cursor of the source (`Note::selection`) stays the one truth: the toolbar, the slash menu, search and undo
//! work on it as in the source view, and the field follows it.
use super::*;
use egui::Pos2;
use egui::text::LayoutJob;
use kritzel_core::markdown::Slot;
use kritzel_core::markdown_doc::{Block, Body, Marker};

/// Text of an empty line or entry kept on purpose (`rules::BLANK`); the field shows it as empty.
use rules::BLANK;

/// What is being written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    /// The text of block `i` (index in `markdown_doc::parse`).
    Block(usize),
    /// Cell (row, column) of the table in block `i`.
    Cell(usize, usize, usize),
    /// An empty line after block `i` (`None`: before the first), at this place in the source (characters).
    Gap(Option<usize>, usize),
}

/// How the field looks: like the block it stands for.
#[derive(Clone, Copy)]
pub(crate) struct FieldLook {
    pub(crate) size: f32,
    pub(crate) bold: bool,
    pub(crate) color: Color32,
    /// Lines of a code block: monospace on a grey ground, no inline formats.
    pub(crate) code: bool,
}

/// What happened in the field or on the page in one frame.
#[derive(Default)]
pub(crate) struct Out {
    pub(crate) changed: bool,
    /// Selection in the field (characters) after this frame.
    pub(crate) selection: Option<Range<usize>>,
    /// The cursor is on the first or last row of the field.
    pub(crate) top: bool,
    pub(crate) bottom: bool,
    /// A click on another block or cell, at this place on the screen.
    pub(crate) clicked: Option<(Unit, Pos2)>,
    /// The laid out field and its place, for the slash menu.
    pub(crate) galley: Option<(Arc<egui::Galley>, Pos2)>,
}

pub(crate) struct Writing {
    pub(crate) unit: Option<Unit>,
    /// Source of the field (bytes); empty for an empty line.
    range: Range<usize>,
    slot: Slot,
    field: String,
    id: egui::Id,
    /// For the next time the field is drawn: its selection (characters), a click to put the cursor at, focus.
    cursor: Option<Range<usize>>,
    click: Option<Pos2>,
    focus: bool,
    /// Escape stays with the field while the slash menu is open.
    escape: bool,
    pub(crate) out: Out,
    /// Text revision and source selection the field was last matched with.
    synced: Option<(u64, Range<usize>)>,
    /// Revision at which the empty line was opened; it goes when the text changes otherwise.
    gap_revision: u64,
    /// Field state of the last frame, for the keys of the next one.
    top: bool,
    bottom: bool,
    /// The field holds a marker without its space yet (`#`, `-`): it stays plain text until the space follows.
    plain: bool,
    /// The block is an empty line kept on purpose ([`BLANK`]).
    blank: bool,
}

impl Writing {
    pub(crate) fn new(serial: u64) -> Self {
        Self {
            unit: None,
            range: 0..0,
            slot: Slot::Text,
            field: String::new(),
            id: egui::Id::unique(("markdown_write", serial)),
            cursor: None,
            click: None,
            focus: false,
            escape: false,
            out: Out::default(),
            synced: None,
            gap_revision: 0,
            top: false,
            bottom: false,
            plain: false,
            blank: false,
        }
    }

    /// The field shows typed text as it is, not yet the format its marker will give (see `plain`).
    pub(crate) fn plain(&self) -> bool {
        self.plain
    }

    pub(crate) fn id(&self) -> egui::Id {
        self.id
    }

    /// Text in the field.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> &str {
        &self.field
    }

    /// Is the field of this block (or this cell, or the empty line after it) on the page?
    pub(crate) fn is(&self, unit: Unit) -> bool {
        self.unit == Some(unit)
    }

    /// The empty line to write in after block `after` (`None`: before the first block).
    pub(crate) fn gap_after(&self, after: Option<usize>) -> bool {
        matches!(self.unit, Some(Unit::Gap(a, _)) if a == after)
    }

    /// The text field in place of a block, a cell or an empty line, as wide as `ui`.
    pub(crate) fn field(&mut self, ui: &mut egui::Ui, th: &Theme, look: FieldLook, hint: &str) {
        let ctx = ui.ctx().clone();
        let id = self.id;
        if let Some(range) = self.cursor.take() {
            let mut state = TextEditState::load(&ctx, id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(range.start),
                CCursor::new(range.end),
            )));
            state.store(&ctx, id);
        }
        if std::mem::take(&mut self.focus) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        // Markers next to the cursor stay visible.
        let cursor = TextEditState::load(&ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index.0);
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
            let text = text.as_str();
            let at = cursor.map(|c| text.char_indices().nth(c).map_or(text.len(), |(i, _)| i));
            let mut job = field_job(text, th, look, at);
            job.wrap.max_width = width;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let edit = egui::TextEdit::multiline(&mut self.field)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(ui.available_width())
            .desired_rows(1)
            .lock_focus(true)
            .hint_text(
                egui::RichText::new(hint)
                    .font(font(look.size, W::Regular))
                    .color(th.muted.gamma_multiply(0.8)),
            )
            .layouter(&mut layouter);
        let edit = keep_escape(edit, self.escape);
        let out = if look.code {
            code_frame(th, look.size).show(ui, |ui| edit.show(ui)).inner
        } else {
            edit.show(ui)
        };
        if let Some(at) = self.click.take() {
            let cursor = out.galley.cursor_from_pos(at - out.galley_pos);
            let mut state = TextEditState::load(&ctx, id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            state.store(&ctx, id);
            ctx.request_repaint();
        }
        self.out.changed |= out.response.changed();
        let selection = TextEditState::load(&ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let r = r.as_sorted_char_range();
                r.start.0..r.end.0
            })
            .unwrap_or(0..0);
        let caret = out.galley.pos_from_cursor(CCursor::new(selection.end));
        let rows = out.galley.rect;
        self.out.top = caret.top() <= rows.top() + 1.0;
        self.out.bottom = caret.bottom() >= rows.bottom() - 1.0;
        self.out.selection = Some(selection);
        self.out.galley = Some((out.galley.clone(), out.galley_pos));
    }
}

/// Grey ground of a code block, as in the reading view.
pub(crate) fn code_frame(th: &Theme, size: f32) -> egui::Frame {
    let k = size / 15.5;
    egui::Frame::new()
        .fill(th.surface2.lerp_to_gamma(th.line, 0.3))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric((12.0 * k) as i8, (10.0 * k) as i8))
}

/// The text of a field: formatted like the block, markers hidden unless the cursor (`at`, bytes) touches them.
fn field_job(text: &str, th: &Theme, look: FieldLook, at: Option<usize>) -> LayoutJob {
    use rules::Kind;
    let size = look.size;
    let base = egui::TextFormat {
        font_id: if look.code {
            egui::FontId::monospace(size * 0.88)
        } else {
            font(size, if look.bold { W::Bold } else { W::Regular })
        },
        line_height: Some(if look.code { size * 1.35 } else { size * 1.5 }),
        valign: egui::Align::BOTTOM,
        color: look.color,
        ..Default::default()
    };
    let mut job = LayoutJob {
        first_row_min_height: size * 1.5,
        ..Default::default()
    };
    if look.code || text.is_empty() {
        job.append(text, 0.0, base);
        return job;
    }
    for (range, kind) in rules::inline_spans(text) {
        let mut format = base.clone();
        match kind {
            Kind::Strong => {
                format.font_id = font(size, if look.bold { W::Bold } else { W::Semi });
            }
            Kind::Emphasis => format.italics = true,
            Kind::Strike => format.strikethrough = Stroke::new(1.2, look.color),
            Kind::Code => {
                format.font_id = egui::FontId::monospace(size * 0.9);
                format.background = th.hover();
                format.line_height = None;
                format.valign = egui::Align::Center;
            }
            Kind::Link => {
                format.color = th.acc;
                format.underline = Stroke::new(1.0, th.acc.gamma_multiply(0.6));
            }
            Kind::Mark if at.is_some_and(|at| range.start <= at && at <= range.end) => {
                format.color = th.muted.gamma_multiply(0.8);
                format.font_id = font(size * 0.85, W::Regular);
            }
            Kind::Mark => {
                // Hidden: no width, no color. The cursor still steps over it, and then shows it.
                format.font_id = font(0.5, W::Regular);
                format.color = Color32::TRANSPARENT;
                format.line_height = None;
            }
            _ => {}
        }
        job.append(&text[range], 0.0, format);
    }
    job
}

/// The parts of a note one can write in, in the order of the page: blocks with text and table cells.
fn units(blocks: &[Block]) -> Vec<(Unit, Range<usize>, Slot)> {
    let mut out = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if let Some(range) = &block.content {
            let slot = if matches!(block.body, Body::Code(_)) {
                Slot::Code
            } else {
                Slot::Text
            };
            out.push((Unit::Block(i), range.clone(), slot));
        }
        for (r, row) in block.cells.iter().enumerate() {
            for (c, range) in row.iter().enumerate() {
                out.push((Unit::Cell(i, r, c), range.clone(), Slot::Cell));
            }
        }
    }
    out
}

/// Bytes of the first `chars` characters.
fn bytes_of(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

fn chars_of(text: &str) -> usize {
    text.chars().count()
}

impl Note {
    /// Is the cursor in the source or in the field of the rendered note?
    pub(super) fn typing(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.has_focus(self.text_id()) || m.has_focus(self.writing.id()))
    }

    /// Selection without scrolling the source to it (the source is not on screen).
    fn set_selection(&mut self, ctx: &egui::Context, range: Range<usize>) {
        self.select(ctx, range);
        self.reveal = false;
    }

    /// Matches the field with the source: the part with the cursor, its text and the cursor in it.
    fn resolve(&mut self, ctx: &egui::Context) {
        let selection = self.selection(ctx);
        let key = (self.revision, selection.clone());
        if self.writing.synced.as_ref() == Some(&key) {
            return;
        }
        if matches!(self.writing.unit, Some(Unit::Gap(..)))
            && self.writing.gap_revision == self.revision
        {
            self.writing.synced = Some(key);
            return;
        }
        let units = units(self.reading.blocks());
        let at = bytes_of(&self.text, selection.end);
        let current = self.writing.unit;
        if let Some(unit @ (Unit::Block(_) | Unit::Cell(..))) = current
            && let Some((_, parsed, _)) = units.iter().find(|u| u.0 == unit)
            && let Some(plain) = self.kept(parsed, at)
        {
            self.writing.plain = plain;
            self.writing.synced = Some(key);
            return;
        }
        self.writing.plain = false;
        let inside =
            |(_, range, _): &&(Unit, Range<usize>, Slot)| range.start <= at && at <= range.end;
        let found = units
            .iter()
            .find(|u| Some(u.0) == current && inside(u))
            .or_else(|| units.iter().find(inside))
            .or_else(|| {
                // Not in any text (a marker, a blank line): the nearest one.
                units.iter().min_by_key(|(_, range, _)| {
                    if at < range.start {
                        range.start - at
                    } else {
                        at.saturating_sub(range.end)
                    }
                })
            })
            .cloned();
        let Some((unit, range, slot)) = found else {
            // Nothing to write in yet: an empty line at the end.
            let end = chars_of(&self.text);
            let last = self.reading.blocks().len().checked_sub(1);
            self.open_gap(last, end);
            self.writing.synced = Some(key);
            return;
        };
        let text = self.text[range.clone()].to_owned();
        let blank = text == BLANK;
        let text = if blank { String::new() } else { text };
        self.writing.blank = blank;
        let start = chars_of(&self.text[..range.start]);
        let len = chars_of(&text);
        let field = selection.start.clamp(start, start + len) - start
            ..selection.end.clamp(start, start + len) - start;
        let same = self.writing.unit == Some(unit)
            && self.writing.range == range
            && self.writing.field == text;
        if !same {
            self.writing.unit = Some(unit);
            self.writing.range = range;
            self.writing.slot = slot;
            self.writing.field = text;
            self.writing.cursor = Some(field.clone());
        } else if self.writing.out.selection.as_ref() != Some(&field) {
            self.writing.cursor = Some(field.clone());
        }
        let snapped = start + field.start..start + field.end;
        if snapped != selection {
            self.set_selection(ctx, snapped.clone());
        }
        self.writing.synced = Some((self.revision, snapped));
    }

    /// The parser leaves spaces at the edges of a block out, and reads a bare `#` or `-` as an empty heading or entry.
    /// While the field holds just what is in the file around `parsed`, it stays as typed: `Some(false)` when only
    /// spaces differ, `Some(true)` for a marker still without its space. `None`: take the parsed block.
    fn kept(&self, parsed: &Range<usize>, at: usize) -> Option<bool> {
        let ours = self.writing.range.clone();
        let inside = ours.start <= parsed.start && parsed.end <= ours.end;
        if !inside || !(ours.start <= at && at <= ours.end) || *parsed == ours {
            return None;
        }
        if self.text.get(ours.clone()) != Some(self.writing.field.as_str()) {
            return None;
        }
        let removed = format!(
            "{}{}",
            &self.text[ours.start..parsed.start],
            &self.text[parsed.end..ours.end]
        );
        if removed.trim_matches([' ', '\t']).is_empty() {
            Some(false)
        } else if !removed.ends_with([' ', '\t']) {
            Some(true)
        } else {
            None
        }
    }

    /// Does block `unit` keep its place when its text is deleted: a paragraph as an empty line, a list entry as an
    /// empty entry (a nested one would otherwise become text of the entry above)?
    fn keeps_line(&self, unit: Unit) -> bool {
        self.is_paragraph(unit)
            || matches!(unit, Unit::Block(i) if self.reading.blocks().get(i).is_some_and(|b| b.marker.is_some()))
    }

    fn is_paragraph(&self, unit: Unit) -> bool {
        let Unit::Block(i) = unit else {
            return false;
        };
        self.reading.blocks().get(i).is_some_and(|b| {
            matches!(b.body, Body::Text(_))
                && b.marker.is_none()
                && b.lists == 0
                && b.quotes == 0
                && b.anchor.is_none()
                && b.content
                    .as_ref()
                    .is_some_and(|r| !self.text[r.clone()].starts_with('<'))
        })
    }

    /// An empty line to write in, after block `after`, at `at` in the source (characters).
    fn open_gap(&mut self, after: Option<usize>, at: usize) {
        self.writing.unit = Some(Unit::Gap(after, at));
        self.writing.range = 0..0;
        self.writing.slot = Slot::Text;
        self.writing.field.clear();
        self.writing.cursor = Some(0..0);
        self.writing.gap_revision = self.revision;
        self.writing.focus = true;
    }

    /// The block after which an empty line at `at` (characters) stands.
    fn block_before(&self, at: usize) -> Option<usize> {
        let at = bytes_of(&self.text, at);
        self.reading
            .blocks()
            .iter()
            .rposition(|b| b.at < at && b.anchor.is_none())
    }

    /// Takes over what was typed into the field, and where its cursor went.
    fn after_field(&mut self, ctx: &egui::Context) {
        let Some(unit) = self.writing.unit else {
            return;
        };
        let out = &self.writing.out;
        let Some(selection) = out.selection.clone() else {
            return;
        };
        self.writing.top = out.top;
        self.writing.bottom = out.bottom;
        let field = &self.writing.field;
        if out.changed {
            match unit {
                // Spaces alone make no paragraph yet.
                Unit::Gap(..) if field.trim().is_empty() => {}
                Unit::Gap(_, at) => {
                    let edit = rules::insert_paragraph(&self.text, at, field);
                    let end = bytes_of(&edit.text, edit.selection.end);
                    let typed = end - field.len()..end;
                    self.text = edit.text;
                    self.touched();
                    self.set_selection(ctx, edit.selection);
                    // The field goes on with what was typed, so a `#` stays a `#` until its space follows.
                    self.refresh_reading();
                    let unit = units(self.reading.blocks())
                        .into_iter()
                        .find(|(_, r, _)| typed.start <= r.start && r.end <= typed.end);
                    self.writing.unit = unit.map(|(u, ..)| u);
                    self.writing.range = typed;
                    self.writing.slot = Slot::Text;
                }
                Unit::Block(..) | Unit::Cell(..) => {
                    let range = self.writing.range.clone();
                    // A paragraph whose text is deleted stays as an empty line.
                    let new = if field.is_empty() && self.keeps_line(unit) {
                        BLANK
                    } else {
                        field.as_str()
                    }
                    .to_owned();
                    if self.text[range.clone()] != new {
                        self.text = rules::put(&self.text, range.clone(), &new, self.writing.slot);
                        self.touched();
                    }
                    self.writing.range = range.start..range.start + new.len();
                    self.writing.blank = new == BLANK;
                    let start = chars_of(&self.text[..range.start]);
                    self.set_selection(ctx, start + selection.start..start + selection.end);
                }
            }
            self.writing.synced = None;
        } else if !matches!(unit, Unit::Gap(..)) {
            let start = chars_of(&self.text[..self.writing.range.start]);
            let wanted = start + selection.start..start + selection.end;
            if self.selection(ctx) != wanted {
                self.set_selection(ctx, wanted.clone());
                self.writing.synced = Some((self.revision, wanted));
            }
        }
        if self.typing(ctx) {
            // Undo steps as in the source view, which shares them.
            let mut state = TextEditState::load(ctx, self.text_id()).unwrap_or_default();
            let mut undoer = state.undoer();
            let cursor = state.cursor.char_range().unwrap_or_default();
            undoer.feed_state(ctx.input(|i| i.time), &(cursor, self.text.clone()));
            state.set_undoer(undoer);
            state.store(ctx, self.text_id());
        }
    }

    /// Goes to the text of `unit`, at its start or end, or where the pointer clicked.
    fn go(&mut self, ctx: &egui::Context, unit: Unit, end: bool, click: Option<Pos2>) {
        let found = units(self.reading.blocks())
            .into_iter()
            .find(|(u, ..)| *u == unit);
        let Some((_, range, _)) = found else {
            return;
        };
        let at = chars_of(&self.text[..if end { range.end } else { range.start }]);
        self.writing.unit = Some(unit);
        self.writing.click = click;
        self.writing.focus = true;
        self.set_selection(ctx, at..at);
        ctx.request_repaint();
    }

    /// The part before or after the one written in.
    fn neighbor(&self, back: bool) -> Option<Unit> {
        let units = units(self.reading.blocks());
        let here = match self.writing.unit? {
            Unit::Gap(after, _) => {
                let after = after.map_or(-1, |a| a as i64);
                let next = units.iter().position(|(u, ..)| match u {
                    Unit::Block(i) | Unit::Cell(i, ..) => *i as i64 > after,
                    Unit::Gap(..) => false,
                });
                return match (back, next) {
                    (false, Some(next)) => Some(units[next].0),
                    (true, Some(next)) => next.checked_sub(1).map(|i| units[i].0),
                    (true, None) => units.last().map(|u| u.0),
                    (false, None) => None,
                };
            }
            unit => units.iter().position(|(u, ..)| *u == unit)?,
        };
        let next = if back { here.checked_sub(1)? } else { here + 1 };
        units.get(next).map(|u| u.0)
    }

    /// Keys of the rendered note that do more than in a plain text field. `true` when taken.
    pub(super) fn writing_keys(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.memory(|m| m.has_focus(self.writing.id())) {
            return false;
        }
        // What was typed in the last frame may have made a new block.
        self.refresh_reading();
        self.resolve(ctx);
        const CMD: Modifiers = Modifiers::COMMAND;
        let take = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if take(CMD | Modifiers::SHIFT, Key::Z) || take(CMD, Key::Y) {
            self.undo(ctx, true);
            return true;
        }
        if take(CMD, Key::Z) {
            self.undo(ctx, false);
            return true;
        }
        let Some(unit) = self.writing.unit else {
            return false;
        };
        let field = TextEditState::load(ctx, self.writing.id())
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let r = r.as_sorted_char_range();
                r.start.0..r.end.0
            })
            .unwrap_or(0..0);
        let len = chars_of(&self.writing.field);
        let empty = field.is_empty();
        let gap = matches!(unit, Unit::Gap(..));
        let cell = matches!(unit, Unit::Cell(..));
        let at = self.selection(ctx).end;
        let plain = |key| ctx.input(|i| i.key_pressed(key) && i.modifiers.is_none());
        if plain(Key::Enter) && self.writing.slot != Slot::Code {
            take(Modifiers::NONE, Key::Enter);
            if let Unit::Gap(_, at) = unit {
                // The empty line stays (as a paragraph of a no-break space), the next one opens below it.
                let edit = rules::insert_paragraph(&self.text, at, BLANK);
                let cursor = edit.selection.start;
                self.apply(ctx, edit);
                let after = self.block_before_after_parse(cursor);
                self.open_gap(after, cursor);
            } else if self.writing.blank && self.is_paragraph(unit) {
                let end = chars_of(&self.text[..self.writing.range.end]);
                let after = self.block_before(end);
                self.open_gap(after, end);
            } else if let Unit::Cell(i, r, c) = unit {
                self.next_row(ctx, i, r, c);
            } else {
                let split = rules::split(&self.text, at);
                let cursor = split.edit.selection.start;
                self.apply(ctx, split.edit);
                if split.gap {
                    let after = self.block_before_after_parse(cursor);
                    self.open_gap(after, cursor);
                }
            }
            return true;
        }
        // Shift+Tab first: the key event carries the Shift.
        let back = take(Modifiers::SHIFT, Key::Tab);
        if back || take(Modifiers::NONE, Key::Tab) {
            if cell {
                match self.neighbor(back) {
                    Some(next @ Unit::Cell(..)) => self.go(ctx, next, true, None),
                    _ if !back => {
                        if let Unit::Cell(i, r, c) = unit {
                            self.next_row(ctx, i, r, c);
                        }
                    }
                    _ => {}
                }
            } else if !gap {
                // Lists move in and out; elsewhere spaces would make code of the text.
                let line = self.text[..bytes_of(&self.text, at)]
                    .rsplit('\n')
                    .next()
                    .unwrap_or("")
                    .trim_start();
                let list = line.starts_with(['-', '*', '+'])
                    || line.split_once(['.', ')']).is_some_and(|(n, _)| {
                        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
                    });
                if list {
                    let edit = rules::nest(&self.text, at, back);
                    self.apply(ctx, edit);
                    self.writing.unit = None;
                }
            }
            return true;
        }
        if plain(Key::Backspace) && empty && field.start == 0 {
            if gap {
                take(Modifiers::NONE, Key::Backspace);
                if let Some(back) = self.neighbor(true) {
                    self.go(ctx, back, true, None);
                }
                return true;
            }
            if cell {
                return false;
            }
            take(Modifiers::NONE, Key::Backspace);
            if self.writing.blank {
                // The empty line goes away, the cursor to the end of what is above.
                let range = self.writing.range.clone();
                let before = self.text[..range.start]
                    .trim_end_matches(['\n', ' ', '\t'])
                    .len();
                let end = if before == 0 {
                    range.end
                        + (self.text[range.end..].len()
                            - self.text[range.end..].trim_start_matches('\n').len())
                } else {
                    range.end
                };
                let text = format!("{}{}", &self.text[..before], &self.text[end..]);
                let cursor = chars_of(&text[..before]);
                self.apply(
                    ctx,
                    rules::Edit {
                        text,
                        selection: cursor..cursor,
                    },
                );
                self.writing.unit = None;
                self.writing.blank = false;
                return true;
            }
            if let Some(edit) = rules::join(&self.text, at) {
                self.apply(ctx, edit);
                self.writing.unit = None;
            } else if let Some(back) = self.neighbor(true) {
                self.go(ctx, back, true, None);
            }
            return true;
        }
        let edge = |key, back: bool, here: bool| -> Option<(Unit, bool)> {
            (plain(key) && empty && here)
                .then(|| self.neighbor(back))
                .flatten()
                .map(|u| (u, back))
        };
        let step = edge(Key::ArrowUp, true, self.writing.top)
            .or_else(|| edge(Key::ArrowDown, false, self.writing.bottom))
            .or_else(|| edge(Key::ArrowLeft, true, field.start == 0))
            .or_else(|| edge(Key::ArrowRight, false, field.end == len));
        if let Some((next, back)) = step {
            for key in [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            ] {
                take(Modifiers::NONE, key);
            }
            self.go(ctx, next, back, None);
            return true;
        }
        false
    }

    /// Block before a place in the text as it will be parsed next.
    fn block_before_after_parse(&mut self, at: usize) -> Option<usize> {
        self.refresh_reading();
        self.block_before(at)
    }

    /// Enter or Tab in a cell: the cell below, in a new row after the last.
    fn next_row(&mut self, ctx: &egui::Context, i: usize, r: usize, c: usize) {
        let Some(block) = self.reading.blocks().get(i) else {
            return;
        };
        if r + 1 < block.cells.len() {
            self.go(ctx, Unit::Cell(i, r + 1, c), true, None);
            return;
        }
        let (Some(row), columns) = (block.cells.get(r), block.cells.first().map_or(1, Vec::len))
        else {
            return;
        };
        let Some(last) = row.last() else { return };
        let (text, at) = rules::add_table_row(&self.text, last.end, columns);
        let cursor = chars_of(&text[..at]);
        self.apply(
            ctx,
            rules::Edit {
                text,
                selection: cursor..cursor,
            },
        );
        self.writing.unit = Some(Unit::Cell(i, r + 1, 0));
        self.writing.focus = true;
    }

    /// One step back (`redo`: forward) in the history shared with the source view.
    fn undo(&mut self, ctx: &egui::Context, redo: bool) {
        let mut state = TextEditState::load(ctx, self.text_id()).unwrap_or_default();
        let mut undoer = state.undoer();
        let current = (
            state.cursor.char_range().unwrap_or_default(),
            self.text.clone(),
        );
        let step = if redo {
            undoer.redo(&current)
        } else {
            undoer.undo(&current)
        }
        .cloned();
        if let Some((cursor, text)) = step {
            self.text = text;
            state.cursor.set_char_range(Some(cursor));
            state.set_undoer(undoer);
            state.store(ctx, self.text_id());
            self.touched();
            self.writing.unit = None;
            self.writing.focus = true;
        }
    }

    /// A format from the toolbar or the slash menu on an empty line: it starts a new block there.
    pub(super) fn format_in_gap(&mut self, ctx: &egui::Context, format: Format) -> bool {
        let Some(Unit::Gap(_, at)) = self.writing.unit else {
            return false;
        };
        if !self.reads_rendered {
            return false;
        }
        let edit = rules::insert_format(&self.text, at, format);
        self.apply(ctx, edit);
        self.writing.unit = None;
        self.writing.focus = true;
        true
    }

    /// The page of the view "Schreiben": the note as when reading, the part with the cursor as a text field.
    pub(super) fn written(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        rect: Rect,
    ) -> Option<Act> {
        let ctx = ui.ctx().clone();
        self.refresh_reading();
        self.resolve(&ctx);
        if self.focus.take() == Some(Focus::Text) {
            self.writing.focus = true;
        }
        self.writing.escape = self.slash.found.is_some();
        self.writing.out = Out::default();
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_written")
                .max_rect(rect),
        );
        pane.set_clip_rect(ui.clip_rect().intersect(rect));
        let dir = self.path.parent().map(Path::to_path_buf);
        let out = egui::ScrollArea::vertical()
            .id_salt(("markdown_written", self.serial))
            .auto_shrink(false)
            .show(&mut pane, |ui| {
                let column = column(ui, rect.width());
                ui.add_space(20.0);
                let place = Rect::from_min_max(
                    pos2(column.0, ui.cursor().top()),
                    pos2(column.0 + column.1, f32::INFINITY),
                );
                let click = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
                        self.reading
                            .ui_writing(ui, th, dir.as_deref(), &mut self.writing)
                    })
                    .inner;
                // Free space below the text: a click writes on at the end.
                let rest = (rect.height() * 0.4).max(80.0);
                let (_, below) =
                    ui.allocate_exact_size(vec2(rect.width(), rest), egui::Sense::click());
                (click, below.clicked())
            });
        let (click, below) = out.inner;
        if let Some((unit, at)) = self.writing.out.clicked.take() {
            self.go(&ctx, unit, true, Some(at));
        } else if below {
            self.write_below(&ctx);
        } else {
            self.after_field(&ctx);
        }
        self.find_slash(&ctx);
        if let (Some((found, _)), Some((galley, at))) =
            (&self.slash.found, self.writing.out.galley.clone())
        {
            let start = chars_of(&self.text[..self.writing.range.start]);
            let local = found.range.start.saturating_sub(start);
            let anchor = galley
                .pos_from_cursor(CCursor::new(local))
                .translate(at.to_vec2());
            self.slash_ui(&ctx, th, icons, anchor);
        }
        self.clicked(&ctx, click)
    }

    /// A click below the note: on at the end of a last paragraph, otherwise on an empty line after everything.
    fn write_below(&mut self, ctx: &egui::Context) {
        let blocks = self.reading.blocks();
        let last = blocks.len().checked_sub(1);
        let paragraph = last.filter(|&i| {
            let b = &blocks[i];
            matches!(b.body, Body::Text(_))
                && b.marker.is_none()
                && b.lists == 0
                && b.quotes == 0
                && b.anchor.is_none()
        });
        match paragraph {
            Some(i) => self.go(ctx, Unit::Block(i), true, None),
            None => {
                let end = chars_of(&self.text);
                self.open_gap(last, end);
                ctx.request_repaint();
            }
        }
    }
}

/// Look of the field for a block, as the reading view draws it (`k`: scale).
pub(crate) fn look_of(block: &Block, th: &Theme, size: f32, k: f32) -> FieldLook {
    let done = matches!(block.marker, Some(Marker::Task { done: true, .. }));
    let color = if done || block.quotes > 0 {
        th.muted
    } else {
        th.ink
    };
    match &block.body {
        Body::Heading { level, .. } => FieldLook {
            size: match level {
                1 => 26.0 * k,
                2 => 21.0 * k,
                3 => 18.0 * k,
                _ => size,
            },
            bold: true,
            color,
            code: false,
        },
        Body::Code(_) => FieldLook {
            size,
            bold: false,
            color: th.ink,
            code: true,
        },
        Body::Image { .. } => FieldLook {
            size: size * 0.92,
            bold: false,
            color: th.muted,
            code: false,
        },
        _ => FieldLook {
            size,
            bold: false,
            color,
            code: false,
        },
    }
}
