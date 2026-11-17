//! Input field of a text box directly on the page (egui `TextEdit`).
//!
//! The egui field only edits the plain text (`value.text`); after every change,
//! `kritzel_core::text::edit::sync_text` syncs the formatted pieces, so that formatting survives typing.
//! Keys with their own meaning are intercepted before the field (same rules as the web app):
//! - Enter: continue the list / an empty item moves one level up or ends the list
//! - Tab / Shift+Tab: list level deeper / higher
//! - Backspace right after an automatic arrow: the typed characters again
//! - Ctrl+B / Ctrl+I / Ctrl+U: bold / italic / underline (without a selection for the whole box)
//!
//! After typing: "- " / "* " at the start of a line becomes a bullet, `->` `=>` `<->` `<=>` become arrows.

use super::{Editor, TextEdit};
use crate::text_render;
use crate::theme::Theme;
use eframe::egui::{self, Rect, Stroke, Ui, vec2};
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat as EguiFormat};
use kritzel_core::text::Run;
use kritzel_core::text::command::{FieldDraft, StyleFlag, TextCommand};
use kritzel_core::text::edit::{
    EditState, auto_arrow, insert, list_enter, list_shortcut, list_tab, sync_text, text_of,
    undo_arrow,
};
use kritzel_core::text::history::ChangeKind;
use kritzel_core::text::layout::{LINE, LINK_COLOR, RunFont};

/// Keys that the box handles itself before egui takes them as text input.
enum KeyAction {
    Enter,
    Tab { out: bool },
    Backspace,
    Toggle(StyleFlag),
}

impl TextEdit {
    fn cursor(&self, ctx: &egui::Context) -> (usize, usize) {
        let n = self.value.text.chars().count();
        let (a, b) = egui::TextEdit::load_state(ctx, self.input_id)
            .and_then(|s| s.cursor.char_range())
            .map_or((n, n), |r| (r.secondary.index.0, r.primary.index.0));
        // Without focus (a bar button was pressed) egui has cleared the selection: the remembered one applies.
        match self.marking {
            Some((ma, mb))
                if a == b && ma.max(mb) <= n && !ctx.memory(|m| m.has_focus(self.input_id)) =>
            {
                (ma, mb)
            }
            _ => (a, b),
        }
    }

    pub(super) fn state(&self, ctx: &egui::Context) -> EditState {
        let (a, b) = self.cursor(ctx);
        EditState::new(self.runs.clone(), a, b)
    }

    /// Take over a new state: pieces, input field buffer and selection.
    pub(super) fn apply(&mut self, ctx: &egui::Context, st: EditState) {
        self.value.text = text_of(&st.runs);
        self.runs = st.runs;
        let mut state = egui::TextEdit::load_state(ctx, self.input_id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange {
            secondary: CCursor::new(st.a),
            primary: CCursor::new(st.b),
            h_pos: None,
        }));
        egui::TextEdit::store_state(ctx, self.input_id, state);
        self.marking = (st.a != st.b).then_some((st.a, st.b));
        ctx.request_repaint();
    }

    /// State for the bar commands (field values, field formatting, content with selection).
    pub(super) fn draft(&self, ctx: &egui::Context) -> FieldDraft {
        FieldDraft {
            size: self.value.size,
            color: self.value.c,
            format: self.format.clone(),
            state: self.state(ctx),
        }
    }

    /// Execute a bar or key command (rules in `kritzel_core::text::command`).
    pub(super) fn command(&mut self, ctx: &egui::Context, cmd: TextCommand) {
        self.command_as(ctx, cmd, ChangeKind::Other);
    }

    /// Like `command`, with the kind of change for undo (e.g. dragging the size handle = one step).
    pub(super) fn command_as(&mut self, ctx: &egui::Context, cmd: TextCommand, kind: ChangeKind) {
        self.sync_runs();
        let mut d = self.draft(ctx);
        d.apply(cmd);
        self.changed(kind);
        self.value.size = d.size;
        self.value.c = d.color;
        self.format = d.format;
        self.arrow = None;
        self.apply(ctx, d.state);
    }

    /// Intercept our own keys while the box has focus.
    fn handle_keys(&mut self, ctx: &egui::Context) {
        if !ctx.memory(|m| m.has_focus(self.input_id)) {
            return;
        }
        self.clipboard_events(ctx);
        use egui::{Key, Modifiers};
        let arrow_pending = self.arrow.is_some();
        let action = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                Some(KeyAction::Enter)
            } else if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                Some(KeyAction::Tab { out: true })
            } else if i.consume_key(Modifiers::NONE, Key::Tab) {
                Some(KeyAction::Tab { out: false })
            } else if arrow_pending && i.key_pressed(Key::Backspace) && i.modifiers.is_none() {
                Some(KeyAction::Backspace)
            } else if i.consume_key(Modifiers::COMMAND, Key::B) {
                Some(KeyAction::Toggle(StyleFlag::Bold))
            } else if i.consume_key(Modifiers::COMMAND, Key::I) {
                Some(KeyAction::Toggle(StyleFlag::Italic))
            } else if i.consume_key(Modifiers::COMMAND, Key::U) {
                Some(KeyAction::Toggle(StyleFlag::Underline))
            } else {
                None
            }
        });
        let Some(action) = action else { return };
        self.sync_runs();
        let st = self.state(ctx);
        let next = match action {
            KeyAction::Enter => Some(list_enter(&st).unwrap_or_else(|| insert(&st, "\n", None))),
            KeyAction::Tab { out } => list_tab(&st, out),
            KeyAction::Backspace => {
                let undone = self.arrow.as_ref().and_then(|a| undo_arrow(&st, a));
                if undone.is_some() {
                    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace));
                }
                undone
            }
            KeyAction::Toggle(flag) => {
                self.command(ctx, TextCommand::Toggle(flag));
                None
            }
        };
        self.arrow = None;
        if let Some(next) = next {
            self.changed(ChangeKind::Other);
            self.apply(ctx, next);
        }
    }

    /// After a free change in the box: sync the pieces, then list shortcuts and arrows.
    fn after_input(&mut self, ctx: &egui::Context, caret: Option<usize>) {
        if text_of(&self.runs) == self.value.text {
            return;
        }
        let change = sync_text(&self.runs, &self.value.text, caret);
        self.runs = change.runs;
        self.changed(ChangeKind::Typing);
        self.arrow = None;
        let Some(caret) = caret else { return };
        let st = EditState::new(self.runs.clone(), caret, caret);
        if change.removed == 0 && change.inserted == " " {
            if let Some(next) = list_shortcut(&st) {
                self.apply(ctx, next);
            }
        } else if change.removed == 0 && change.inserted.ends_with('>') {
            if let Some(arrow) = auto_arrow(&st) {
                self.apply(ctx, arrow.state.clone());
                self.arrow = Some(arrow);
            }
        }
    }
}

/// Snapshot for display in the input field (own data, so that egui may change the buffer at the same time).
struct RichLayout {
    runs: Vec<Run>,
    format: kritzel_core::text::TextFormat,
    size: f64,
    color: i64,
    zoom: f32,
    wrap: f32,
}

impl RichLayout {
    fn of(draft: &TextEdit, zoom: f32, wrap: f32) -> RichLayout {
        RichLayout {
            runs: draft.runs.clone(),
            format: draft.format.clone(),
            size: draft.value.size,
            color: draft.value.c,
            zoom,
            wrap,
        }
    }

    /// Text with the formatting of the pieces (font, size, color, highlight, lines). If the text no longer
    /// matches the pieces, it is shown plainly in the box's style.
    fn job(&self, text: &str) -> LayoutJob {
        let mut job = LayoutJob::default();
        job.wrap.max_width = self.wrap;
        // Alignment as on the page; needs a fixed width (otherwise the row is as wide as the text).
        if self.wrap.is_finite() {
            job.halign = match self.format.align() {
                kritzel_core::text::Align::Left => egui::Align::Min,
                kritzel_core::text::Align::Center => egui::Align::Center,
                kritzel_core::text::Align::Right => egui::Align::Max,
            };
        }
        let plain = [Run::plain(text)];
        let runs: &[Run] = if text_of(&self.runs) == text {
            &self.runs
        } else {
            &plain
        };
        for r in runs {
            let st = &r.style;
            let font = RunFont::of(self.size, &self.format, st);
            let font_id = text_render::font_id(&font, self.zoom);
            let color = crate::ink::color(
                st.c.unwrap_or(if st.href.is_some() {
                    LINK_COLOR
                } else {
                    self.color
                }),
                "",
            );
            let line = (font.size as f32 * self.zoom * 0.08).max(1.0);
            let stroke = |on: bool| {
                if on {
                    Stroke::new(line, color)
                } else {
                    Stroke::NONE
                }
            };
            job.append(
                &r.s,
                0.0,
                EguiFormat {
                    line_height: Some(font_id.size * LINE as f32),
                    font_id,
                    color,
                    italics: st.i,
                    underline: stroke(st.u || st.href.is_some()),
                    strikethrough: stroke(st.st),
                    background: st
                        .hl
                        .map_or(egui::Color32::TRANSPARENT, |c| crate::ink::color(c, "")),
                    ..Default::default()
                },
            );
        }
        job
    }
}

impl Editor {
    pub(super) fn text_input_contains(
        &self,
        pos: egui::Pos2,
        to_screen: &impl Fn(f32, f32) -> egui::Pos2,
    ) -> bool {
        self.text_edit.as_ref().is_some_and(|draft| {
            draft.toolbar_rect.is_some_and(|bar| bar.contains(pos))
                || draft.screen_rect.is_some_and(|rect| {
                    // With margin: the handles lie there.
                    Rect::from_min_size(
                        to_screen(draft.value.x as f32, draft.value.y as f32),
                        rect.size(),
                    )
                    .expand(super::text_frame::GRIP_MARGIN)
                    .contains(pos)
                })
        })
    }

    pub(super) fn inline_text_editor(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        th: &Theme,
        zoom: f32,
        to_screen: &impl Fn(f32, f32) -> egui::Pos2,
    ) {
        let Some(draft) = &mut self.text_edit else {
            return;
        };
        // Selected: no input field; preview and handles are drawn by `text_frame`.
        if draft.mode == super::text::TextMode::Selected {
            return;
        }
        let ctx = ui.ctx().clone();
        draft.handle_keys(&ctx);
        let anchor = to_screen(draft.value.x as f32, draft.value.y as f32);
        let line_h = (draft.value.size as f32 * zoom).max(1.0) * LINE as f32;
        let bounds = Rect::from_min_max(
            anchor,
            egui::pos2(
                canvas.right().max(anchor.x + 48.0),
                canvas.bottom().max(anchor.y + line_h),
            ),
        );
        // Fixed box width: wrap inside it (as on the page); otherwise as wide as the text.
        let pad = draft.format.pad(draft.value.size);
        let fixed = draft
            .format
            .width
            .map(|w| (((w - 2.0 * pad) as f32) * zoom).max(16.0));
        let wrap = fixed.unwrap_or(f32::INFINITY);
        let rich = RichLayout::of(draft, zoom, wrap);
        // egui counts the padding toward the width: add it, otherwise the text wraps earlier than on the page.
        let margin_x = 2.0 * (pad as f32 * zoom).round().clamp(0.0, 127.0);
        let content_width = fixed.unwrap_or_else(|| {
            ui.painter()
                .layout_job(
                    RichLayout {
                        wrap: f32::INFINITY,
                        ..RichLayout::of(draft, zoom, wrap)
                    }
                    .job(&draft.value.text),
                )
                .size()
                .x
                .max(48.0)
                .min(bounds.width())
        });
        let desired_width = content_width + margin_x;
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _width: f32| {
            ui.fonts_mut(|fonts| fonts.layout_job(rich.job(text.as_str())))
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
        child.set_clip_rect(canvas);
        // While writing, the box looks as on the page: background, shadow, frame and padding.
        // Placeholders, so that these shapes lie below the text (the rectangle is only known after the input field).
        let box_slot = child.painter().add(egui::Shape::Noop);
        let margin = egui::Margin::same((margin_x / 2.0) as i8);
        // Without its own background, a hint of accent color so that the empty box is visible.
        let fill = if draft.format.bg.is_some() {
            egui::Color32::TRANSPARENT
        } else {
            th.acc.gamma_multiply(0.06)
        };
        // Give focus back before drawing: without focus egui clears the selection in this frame, and the next
        // bar button would no longer find a selected word (user finding, 2026-11-09).
        // Only for a box already drawn: a new one would otherwise receive the key that opened it a second time.
        if draft.focus && draft.screen_rect.is_some() {
            ctx.memory_mut(|m| m.request_focus(draft.input_id));
        }
        let output = egui::TextEdit::multiline(&mut draft.value.text)
            .id(draft.input_id)
            .desired_width(desired_width)
            // The box's minimum height (`mh`) also applies while writing.
            .min_size(vec2(
                48.0,
                draft
                    .format
                    .height
                    .map_or(line_h, |h| (h as f32 * zoom).max(line_h)),
            ))
            .desired_rows(1)
            .lock_focus(true)
            .layouter(&mut layouter)
            // A custom frame replaces the input field's border in egui: so the padding goes on the frame.
            .frame(egui::Frame::new().fill(fill).inner_margin(margin))
            .show(&mut child);
        let field = output.response.rect;
        child.painter().set(
            box_slot,
            egui::Shape::Vec(text_render::box_shapes(field, &draft.format, zoom)),
        );
        // Editing recognizable as in the selected state: thin accent frame outside.
        ui.painter().rect_stroke(
            field.expand(3.0),
            2.0,
            Stroke::new(1.5, th.acc),
            egui::StrokeKind::Middle,
        );
        draft.screen_rect = Some(field);
        if ctx.memory(|m| m.has_focus(draft.input_id)) {
            draft.marking = egui::TextEdit::load_state(&ctx, draft.input_id)
                .and_then(|s| s.cursor.char_range())
                .filter(|r| !r.is_empty())
                .map(|r| (r.secondary.index.0, r.primary.index.0));
        }
        // Position of the selected characters for a comment on them (like in Word).
        draft.marking_rects = draft.marking.map_or_else(Vec::new, |(a, b)| {
            super::comments::galley_range_rects(&output.galley, a.min(b), a.max(b))
                .into_iter()
                .map(|r| r.translate(output.galley_pos.to_vec2()))
                .collect()
        });
        // Switched from the selected state to writing: caret at the tapped position.
        if let Some(pos) = draft.caret_at.take() {
            let c = output.galley.cursor_from_pos(pos - output.galley_pos);
            let mut state = egui::TextEdit::load_state(&ctx, draft.input_id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(c)));
            egui::TextEdit::store_state(&ctx, draft.input_id, state);
        }
        let caret = output.cursor_range.map(|r| r.primary.index.0);
        draft.after_input(&ctx, caret);
        if draft.focus {
            output.response.request_focus();
            draft.focus = false;
        }
    }
}

#[cfg(test)]
#[path = "editor_text_tests.rs"]
mod tests;
