//! Clipboard for text with formatting.
//!
//! egui exchanges only plain text with the system clipboard. Therefore the app additionally remembers the
//! formatted pieces when copying/cutting (in egui memory, shared by all notebooks).
//! When pasting:
//! - If the system clipboard still holds exactly this text, it is pasted **with formatting**.
//! - Otherwise (e.g. from Word or the browser) as plain text in the style at that position; egui handles that itself.
//!
//! A whole selected box is copied by the page clipboard (`editor_clipboard.rs`) as an element.

use super::TextEdit;
use eframe::egui;
use kritzel_core::text::Run;
use kritzel_core::text::edit::{EditState, insert_runs, renumber, slice, splice, text_of};
use kritzel_core::text::history::ChangeKind;

fn clip_id() -> egui::Id {
    egui::Id::unique("kritzel_text_clipboard")
}

/// Remember formatted pieces (the plain text goes to the system via egui).
pub(super) fn remember(ctx: &egui::Context, runs: Vec<Run>) {
    ctx.data_mut(|d| d.insert_temp(clip_id(), runs));
}

/// Remembered pieces, if they match the pasted text.
fn matching(ctx: &egui::Context, pasted: &str) -> Option<Vec<Run>> {
    let runs: Vec<Run> = ctx.data(|d| d.get_temp(clip_id()))?;
    (text_of(&runs) == pasted.replace("\r\n", "\n")).then_some(runs)
}

impl TextEdit {
    /// Call before the input field while it has focus: copy/cut remember the pieces of the
    /// selection; pasting our own text happens with formatting.
    pub(super) fn clipboard_events(&mut self, ctx: &egui::Context) {
        let events: Vec<egui::Event> = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| {
                    matches!(
                        e,
                        egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)
                    )
                })
                .cloned()
                .collect()
        });
        if events.is_empty() {
            return;
        }
        self.sync_runs();
        let st = self.state(ctx);
        let (a, b) = (st.a.min(st.b), st.a.max(st.b));
        for event in events {
            match event {
                egui::Event::Copy | egui::Event::Cut if a < b => {
                    // Do not consume: egui copies the plain text to the system and cuts.
                    remember(ctx, slice(&st.runs, a, b));
                }
                egui::Event::Paste(text) => {
                    let Some(runs) = matching(ctx, &text) else {
                        continue;
                    };
                    ctx.input_mut(|i| {
                        i.events
                            .retain(|e| !matches!(e, egui::Event::Paste(p) if *p == text))
                    });
                    self.changed(ChangeKind::Other);
                    let next = insert_runs(&st, &runs);
                    self.apply(ctx, next);
                    return;
                }
                _ => {}
            }
        }
    }

    /// The selection, otherwise the whole text.
    fn selection_or_all(&mut self, ctx: &egui::Context) -> (EditState, usize, usize, bool) {
        self.sync_runs();
        let st = self.state(ctx);
        let (a, b) = (st.a.min(st.b), st.a.max(st.b));
        if a < b {
            (st, a, b, true)
        } else {
            let n = text_of(&st.runs).chars().count();
            (st, 0, n, false)
        }
    }

    /// Bar "Kopieren" (copy): the selection, otherwise the whole text; plain text to the system, pieces for pasting.
    pub(super) fn copy_selection_or_all(&mut self, ctx: &egui::Context) {
        let (st, a, b, _) = self.selection_or_all(ctx);
        let runs = slice(&st.runs, a, b);
        ctx.copy_text(text_of(&runs));
        remember(ctx, runs);
    }

    /// Remove the selection; returns `false` if nothing is selected.
    fn remove_selection(&mut self, ctx: &egui::Context) -> bool {
        let (st, a, b, selected) = self.selection_or_all(ctx);
        if selected {
            self.changed(ChangeKind::Other);
            let runs = splice(&st.runs, a, b, "", None);
            self.apply(ctx, renumber(&EditState::new(runs, a, a)));
        }
        selected
    }

    /// Bar "Ausschneiden" (cut): copy and remove the selection. Without a selection, the whole box: `true` = box gone.
    pub(super) fn cut_selection_or_field(&mut self, ctx: &egui::Context) -> bool {
        self.copy_selection_or_all(ctx);
        !self.remove_selection(ctx)
    }

    /// Bar "Löschen" (delete): remove the selection. Without a selection: `true` = delete the whole box.
    pub(super) fn delete_selection_or_field(&mut self, ctx: &egui::Context) -> bool {
        !self.remove_selection(ctx)
    }
}
