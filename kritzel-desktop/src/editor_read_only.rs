//! Read-only mode for one half (user request, 2026-11-09): only view a PDF opened alongside. Pen, finger and
//! mouse then pan the view; clip (frame), text selection, search, PDF clip and copy still work. In addition, a
//! safeguard reverts every change that would get in through another path (menu, paste, page commands), so that a
//! read-only PDF is never saved modified.
use super::*;

pub(super) const READ_ONLY_HINT: &str = "Die PDF ist schreibgeschützt. Oben in der PDF auf „Bearbeiten“ tippen, um darauf zu schreiben.";

impl Editor {
    /// Switch read-only on or off. When switching on, the current state counts as the boundary.
    pub fn set_read_only(&mut self, on: bool) {
        if on == self.read_only {
            return;
        }
        if on {
            self.finish_text();
            self.finish_pending_dot();
            self.cancel_canvas_input();
            self.sel.clear();
            self.sel_bar = None;
            self.read_only_mark = (self.undo.len(), self.page_undo.len(), self.dirty);
        }
        self.read_only = on;
    }

    /// Reverts changes since switching on. `true` if something was reverted.
    pub(super) fn revert_read_only(&mut self) -> bool {
        if !self.read_only {
            return false;
        }
        let (elements, pages, dirty) = self.read_only_mark;
        if self.undo.len() <= elements && self.page_undo.len() <= pages {
            return false;
        }
        self.finish_text();
        self.cancel_canvas_input();
        while self.undo.len() > elements {
            if let Some(edit) = self.undo.pop() {
                let _ = edit.apply(self);
            }
        }
        while self.page_undo.len() > pages {
            if !self.undo_pages() {
                break;
            }
            self.page_redo.pop();
        }
        self.redo.clear();
        self.sel.clear();
        self.sel_bar = None;
        self.invalidate_shapes();
        self.dirty = dirty;
        true
    }

    /// Touch-down on a read-only half: only pan (double-tap commands remain possible).
    pub(super) fn read_only_down(&mut self, ui: &Ui, s: &crate::pen::Sample, cx: &CanvasFrame) {
        if self.drawing() {
            return;
        }
        if s.src == Source::Stift {
            self.tip_begin(cx.tip_time, s);
        }
        self.pan_from = Some(s.pos);
        self.pan_touch = s.src == Source::Touch;
        // A tap without movement still opens links.
        self.hand_tap = Some(super::TextTap::new(s.pos));
        if s.src == Source::Touch {
            self.fling_tracker.push(
                super::scroll::sample_time_ms(ui, s),
                s.pos.x as f64,
                s.pos.y as f64,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, pen};
    use super::*;

    fn frame(ed: &mut Editor, ctx: &egui::Context, t: f64, samples: Vec<crate::pen::Sample>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(t),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                ed.shortcuts(ui.ctx());
                ed.collect_quick_clips(ui.ctx());
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn a_read_only_half_pans_instead_of_drawing_and_reverts_other_edits() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"old","pen":"BALLPOINT","c":-16777216,"w":2,"p":[50,50,0.5,90,90,0.5]}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.set_read_only(true);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        frame(&mut ed, &ctx, 0.0, vec![]);
        let before = ed.offset;
        frame(
            &mut ed,
            &ctx,
            0.1,
            vec![pen(Phase::Down, pos2(300.0, 300.0))],
        );
        frame(
            &mut ed,
            &ctx,
            0.2,
            vec![pen(Phase::Move, pos2(360.0, 340.0))],
        );
        frame(&mut ed, &ctx, 0.3, vec![pen(Phase::Up, pos2(360.0, 340.0))]);
        frame(&mut ed, &ctx, 1.0, vec![]);
        assert_eq!(ed.elements().len(), 1, "kein Strich gezeichnet");
        assert!(ed.undo.is_empty() && !ed.dirty);
        assert!(ed.offset != before, "Stift verschiebt die Ansicht");
        // Change via another path (e.g. menu): gets reverted.
        ed.snapshot();
        ed.elements_mut().clear();
        assert!(ed.revert_read_only());
        assert_eq!(ed.elements().len(), 1);
        assert!(ed.undo.is_empty() && !ed.dirty);
        // Switched off, the pen draws again.
        ed.set_read_only(false);
        frame(
            &mut ed,
            &ctx,
            2.0,
            vec![pen(Phase::Down, pos2(300.0, 300.0))],
        );
        frame(
            &mut ed,
            &ctx,
            2.1,
            vec![pen(Phase::Move, pos2(360.0, 340.0))],
        );
        frame(&mut ed, &ctx, 2.2, vec![pen(Phase::Up, pos2(360.0, 340.0))]);
        assert_eq!(ed.elements().len(), 2);
    }

    #[test]
    fn the_clip_frame_still_copies_from_a_read_only_half() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"in","pen":"BALLPOINT","c":-16777216,"w":2,"p":[120,120,0.5,160,140,0.5]}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.set_read_only(true);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ed.pen_action("CLIP", None).unwrap();
        frame(
            &mut ed,
            &ctx,
            0.0,
            vec![pen(Phase::Down, pos2(100.0, 100.0))],
        );
        frame(
            &mut ed,
            &ctx,
            0.1,
            vec![pen(Phase::Move, pos2(200.0, 200.0))],
        );
        frame(&mut ed, &ctx, 0.2, vec![pen(Phase::Up, pos2(200.0, 200.0))]);
        frame(&mut ed, &ctx, 0.3, vec![]);
        assert_eq!(ed.clipboard.as_ref().map(|c| c.elements.len()), Some(1));
        assert_eq!(ed.elements().len(), 1);
        assert!(!ed.dirty);
    }
}
