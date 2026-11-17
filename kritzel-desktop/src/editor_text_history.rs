//! Undo/redo in the open text box: Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z.
//!
//! Once per frame the box's state is reported to `kritzel_core::text::history::History`; that way every kind
//! of change counts (typing, bar, lists, moving, width) without hooking up every place individually. The keys
//! are intercepted before the egui input field, whose own undo does not know about formatting.
//! After done, the page's undo applies again (one step for the whole edit).

use super::{Editor, TextEdit};
use eframe::egui;
use kritzel_core::model::Text;
use kritzel_core::text::edit::EditState;
use kritzel_core::text::history::{ChangeKind, History};
use kritzel_core::text::{Run, TextFormat};

/// State of a box for undo. The caret is carried along but does not count as a change.
#[derive(Clone, Debug)]
pub(super) struct FieldSnap {
    value: Text,
    runs: Vec<Run>,
    format: TextFormat,
    a: usize,
    b: usize,
}

impl PartialEq for FieldSnap {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value && self.runs == other.runs && self.format == other.format
    }
}

pub(super) type FieldHistory = History<FieldSnap>;

impl TextEdit {
    fn snap(&self, ctx: &egui::Context) -> FieldSnap {
        let st = self.draft(ctx).state;
        FieldSnap {
            value: self.value.clone(),
            runs: self.runs.clone(),
            format: self.format.clone(),
            a: st.a,
            b: st.b,
        }
    }

    fn restore(&mut self, ctx: &egui::Context, s: FieldSnap) {
        self.value = s.value;
        self.format = s.format;
        self.arrow = None;
        self.drag = None;
        self.apply(ctx, EditState::new(s.runs, s.a, s.b));
    }

    /// Remember the kind of change of this frame (for merging typing and dragging).
    pub(super) fn changed(&mut self, kind: ChangeKind) {
        // Other changes take precedence over typing in the same frame.
        if self.change != Some(ChangeKind::Other) {
            self.change = Some(kind);
        }
    }
}

impl Editor {
    /// Intercept Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z. Call before the input field.
    pub(super) fn text_history_keys(&mut self, ctx: &egui::Context) {
        let Some(draft) = &mut self.text_edit else {
            return;
        };
        // Another input field (e.g. link URI in the bar) keeps its own undo.
        if ctx.memory(|m| m.focused().is_some_and(|id| id != draft.input_id)) {
            return;
        }
        use egui::{Key, Modifiers};
        let (redo, undo) = ctx.input_mut(|i| {
            (
                // egui ignores an additional Shift: the more specific redo first.
                i.consume_key(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y),
                i.consume_key(Modifiers::COMMAND, Key::Z),
            )
        });
        if !(undo || redo) {
            return;
        }
        draft.sync_runs();
        let current = draft.snap(ctx);
        let history = draft
            .history
            .get_or_insert_with(|| History::new(current.clone()));
        let next = if undo {
            history.undo(&current)
        } else {
            history.redo(&current)
        };
        if let Some(s) = next {
            draft.restore(ctx, s);
            draft.change = None;
        }
    }

    /// Report this frame's state. Call after the input field, frame and bar.
    pub(super) fn text_history_observe(&mut self, ctx: &egui::Context) {
        let Some(draft) = &mut self.text_edit else {
            return;
        };
        draft.sync_runs();
        let current = draft.snap(ctx);
        let kind = if draft.drag.is_some() {
            ChangeKind::Drag
        } else {
            draft.change.take().unwrap_or(ChangeKind::Other)
        };
        let now = ctx.input(|i| i.time) * 1000.0;
        draft
            .history
            .get_or_insert_with(|| History::new(current.clone()))
            .observe(&current, kind, now);
    }
}
