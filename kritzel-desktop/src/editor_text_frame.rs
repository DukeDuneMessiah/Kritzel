//! Frame and handles of the open text box, selected state (like the web app, addendum 2026-11-04):
//!
//! - Tapping an existing box = **selected**: frame, handles, bar for the whole box, no caret
//!   yet. Dragging moves, arrow keys nudge (Shift = 10 points), Del/Backspace deletes the
//!   box, typing or tapping again = **writing** (caret at the tapped position).
//! - Handles in both states: corners enlarge or shrink the whole box (font, width, height,
//!   frame; core `FieldDraft::scale`), left/right the width (from then on the text wraps), top/bottom the height
//!   (space below the text, field `mh`); the square outside at the bottom left moves the box.
//!
//! Everything only changes the draft; it is committed on done as one undo step. On a sheet (not the endless
//! canvas) resizing and nudging keep the box on its page (`text::geometry::keep_on_page`), and the box is drawn only
//! inside the canvas (user report 2026-12-15: it could be dragged off the page and over the app's bars). Dragging
//! keeps it on its page too, except where several pages are shown: there it moves freely and, when dropped, belongs
//! to the page under its centre (`Editor::drop_text_box`).

use super::text::{FrameDrag, TextMode};
use super::{Editor, View, round2};
use crate::theme::Theme;
use crate::{render, text_render};
use eframe::egui::{self, Color32, CursorIcon, Rect, Sense, Stroke, Ui, vec2};
use kritzel_core::model::Element;
use kritzel_core::text::TextFormat;
use kritzel_core::text::command::{StyleFlag, TextCommand};

/// Size of the handles in screen points.
const HANDLE: f32 = 12.0;
/// Distance of the handle centers from the box edge: handles lie fully outside, a tap into the box always hits the
/// text.
const OUT: f32 = HANDLE / 2.0 + 1.0;
/// Margin around the box that still belongs to the box when tapping (the handles lie there).
pub(super) const GRIP_MARGIN: f32 = 24.0;

/// What was triggered by a key in the selected state.
enum SelectedKey {
    Nudge(f64, f64),
    Delete,
    Write,
    Toggle(StyleFlag),
}

impl Editor {
    /// Frame, handles and (in the selected state) preview and keys. After the inline editor, before the bar.
    pub(super) fn text_frame(&mut self, ui: &mut Ui, th: &Theme, canvas: Rect, view: View) {
        // The sheet the box stays on; the endless canvas has no edge.
        let sheet = (!self.is_endless_page()).then(|| {
            let page = self.page_ref();
            (page.w, page.h)
        });
        // Several pages shown: the box may be dragged onto another one (checked when it is dropped).
        let across_pages = self.multi_view();
        let Some(draft) = &mut self.text_edit else {
            return;
        };
        let ctx = ui.ctx().clone();
        // Preview, frame and handles only inside the canvas, never over the bars around it.
        let painter = ui.painter_at(canvas);
        let zoom = view.zoom;
        let to_screen = move |x: f32, y: f32| view.to_screen(x, y);
        let preview = draft.written();
        let format = TextFormat::read(&preview);
        let layout = text_render::layout(&preview, &format, ui.painter());
        let line = (preview.size as f32 * zoom * 1.25).max(8.0);

        let field = match draft.mode {
            TextMode::Selected => {
                let rect = Rect::from_min_size(
                    to_screen(preview.x as f32, preview.y as f32),
                    vec2(
                        (layout.w as f32 * zoom).max(24.0),
                        (layout.h as f32 * zoom).max(line),
                    ),
                );
                // Preview of the draft (the stored box is hidden while editing).
                let shape = render::element(
                    &Element::Text(preview.clone()),
                    zoom,
                    &to_screen,
                    &painter,
                    &self.textures,
                );
                painter.add(shape);
                painter.rect_stroke(
                    rect.expand(3.0),
                    2.0,
                    Stroke::new(1.5, th.acc),
                    egui::StrokeKind::Middle,
                );
                draft.screen_rect = Some(rect);
                rect
            }
            TextMode::Writing => match draft.screen_rect {
                Some(rect) => rect,
                None => return,
            },
        };

        // Handles: corners enlarge the whole box, left/right the width, top/bottom the height (space below the
        // text), the square outside at the bottom left moves it.
        let side = |c: egui::Pos2, w: f32, h: f32| Rect::from_center_size(c, vec2(w, h));
        let left = side(field.left_center() - vec2(OUT, 0.0), HANDLE, HANDLE * 1.8);
        let right = side(field.right_center() + vec2(OUT, 0.0), HANDLE, HANDLE * 1.8);
        let top = side(field.center_top() - vec2(0.0, OUT), HANDLE * 1.8, HANDLE);
        let bottom = side(field.center_bottom() + vec2(0.0, OUT), HANDLE * 1.8, HANDLE);
        let frame = field.expand(OUT);
        let corners = [
            (
                frame.left_top(),
                -1.0,
                -1.0,
                "grip_nw",
                CursorIcon::ResizeNwSe,
            ),
            (
                frame.right_top(),
                1.0,
                -1.0,
                "grip_ne",
                CursorIcon::ResizeNeSw,
            ),
            (
                frame.left_bottom(),
                -1.0,
                1.0,
                "grip_sw",
                CursorIcon::ResizeNeSw,
            ),
            (
                frame.right_bottom(),
                1.0,
                1.0,
                "grip_se",
                CursorIcon::ResizeNwSe,
            ),
        ];
        let mover = side(field.left_bottom() + vec2(-17.0, 17.0), HANDLE, HANDLE);
        for r in [left, right, top, bottom] {
            painter.rect(
                r.shrink(2.0),
                3.0,
                Color32::WHITE,
                Stroke::new(1.5, th.acc),
                egui::StrokeKind::Middle,
            );
        }
        for (c, ..) in corners {
            painter.circle_filled(c, HANDLE / 2.0 - 1.0, Color32::WHITE);
            painter.circle_stroke(c, HANDLE / 2.0 - 1.0, Stroke::new(1.5, th.acc));
        }
        painter.rect_filled(mover.shrink(1.0), 2.0, th.acc);

        let id = draft.input_id;
        let current_w = format.width.unwrap_or(layout.w);
        let min_w = 2.0 * format.pad(preview.size) + preview.size * 1.5;
        let mut started = None;
        let mut dragging = false;
        let mut clicked_body = None;
        // First the area, then the handles: whatever comes later wins where both overlap.
        if draft.mode == TextMode::Selected {
            let body = ui
                .interact(
                    field.intersect(canvas),
                    id.with("body"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Move);
            if body.drag_started() {
                started = Some(FrameDrag::Move {
                    x: preview.x,
                    y: preview.y,
                });
            }
            dragging |= body.dragged();
            if body.clicked() {
                clicked_body = body.interact_pointer_pos();
            }
        }
        let content_h = || {
            let mut plain = format.clone();
            plain.height = None;
            text_render::layout(&preview, &plain, ui.painter()).h
        };
        let mut handles = vec![
            (left, "grip_left", CursorIcon::ResizeHorizontal),
            (right, "grip_right", CursorIcon::ResizeHorizontal),
            (top, "grip_top", CursorIcon::ResizeVertical),
            (bottom, "grip_bottom", CursorIcon::ResizeVertical),
            (mover, "grip_move", CursorIcon::Move),
        ];
        handles.extend(
            corners
                .iter()
                .map(|&(c, _, _, which, cursor)| (side(c, 2.0 * OUT, 2.0 * OUT), which, cursor)),
        );
        // A handle outside the canvas (under a bar) is neither drawn nor grabbed there.
        for (rect, which, cursor) in handles
            .into_iter()
            .filter(|h| canvas.contains(h.0.center()))
        {
            let resp = ui
                .interact(rect, id.with(which), Sense::drag())
                .on_hover_cursor(cursor);
            if resp.drag_started() {
                started = Some(match which {
                    "grip_left" => FrameDrag::Left {
                        x: preview.x,
                        w: current_w,
                    },
                    "grip_right" => FrameDrag::Right { w: current_w },
                    "grip_top" => FrameDrag::Top {
                        y: preview.y,
                        h: layout.h,
                        content: content_h(),
                    },
                    "grip_bottom" => FrameDrag::Bottom {
                        h: layout.h,
                        content: content_h(),
                    },
                    "grip_move" => FrameDrag::Move {
                        x: preview.x,
                        y: preview.y,
                    },
                    corner => {
                        let &(_, sx, sy, ..) = corners.iter().find(|c| c.3 == corner).unwrap();
                        FrameDrag::Corner {
                            sx,
                            sy,
                            x: preview.x,
                            y: preview.y,
                            w: layout.w.max(1.0),
                            h: layout.h.max(1.0),
                        }
                    }
                });
            }
            dragging |= resp.dragged();
        }
        if let Some(s) = started {
            if matches!(s, FrameDrag::Corner { .. }) {
                draft.sync_runs();
                draft.scale_start = Some(draft.draft(&ctx));
            }
            draft.drag = Some(s);
        }
        if dragging {
            let total = ui
                .input(|i| {
                    i.pointer
                        .interact_pos()
                        .zip(i.pointer.press_origin())
                        .map(|(p, o)| p - o)
                })
                .unwrap_or_default();
            let (dx, dy) = ((total.x / zoom) as f64, (total.y / zoom) as f64);
            // Room on the sheet: a handle stops at the page edge (no limit on the endless canvas, where negative
            // coordinates are fine). `from_left`/`from_top`: room before a point, `page_w`/`page_h`: the far edges.
            let (page_w, page_h) = sheet.unwrap_or((f64::INFINITY, f64::INFINITY));
            let from_left = |x: f64| {
                if sheet.is_some() {
                    x.max(0.0)
                } else {
                    f64::INFINITY
                }
            };
            let from_top = from_left;
            match draft.drag {
                Some(FrameDrag::Move { x, y }) => {
                    let (nx, ny) = match sheet.filter(|_| !across_pages) {
                        Some((pw, ph)) => kritzel_core::text::geometry::keep_on_page(
                            x + dx,
                            y + dy,
                            layout.w,
                            layout.h,
                            pw,
                            ph,
                        ),
                        None => (x + dx, y + dy),
                    };
                    draft.value.x = round2(nx);
                    draft.value.y = round2(ny);
                }
                Some(FrameDrag::Left { x, w }) => {
                    let nw = (w - dx).min(from_left(x) + w).max(min_w);
                    draft.value.x = round2(x + (w - nw));
                    draft.format.width = Some(round2(nw));
                }
                Some(FrameDrag::Right { w }) => {
                    let room = page_w - preview.x;
                    draft.format.width = Some(round2((w + dx).min(room).max(min_w)));
                }
                Some(FrameDrag::Top { y, h, content }) => {
                    let nh = (h - dy).min(from_top(y) + h).max(content);
                    draft.value.y = round2(y + (h - nh));
                    draft.format.height = (nh > content + 0.5).then(|| round2(nh));
                }
                Some(FrameDrag::Bottom { h, content }) => {
                    let room = page_h - preview.y;
                    let nh = (h + dy).min(room).max(content);
                    draft.format.height = (nh > content + 0.5).then(|| round2(nh));
                }
                Some(FrameDrag::Corner { sx, sy, x, y, w, h }) => {
                    if let Some(mut d) = draft.scale_start.clone() {
                        // Average of both directions: drag diagonally like with images. It grows only as far as
                        // the page edge on the side being dragged.
                        let room_x = if sx < 0.0 {
                            from_left(x) + w
                        } else {
                            page_w - x
                        } / w;
                        let room_y = if sy < 0.0 {
                            from_top(y) + h
                        } else {
                            page_h - y
                        } / h;
                        let wanted = (((w + sx * dx) / w + (h + sy * dy) / h) / 2.0)
                            .min(room_x.min(room_y).max(1.0))
                            .max(0.05);
                        let f = d.scale(wanted);
                        draft.value.size = d.size;
                        draft.format = d.format;
                        draft.apply(&ctx, d.state);
                        draft.value.x = round2(if sx < 0.0 { x + w - w * f } else { x });
                        draft.value.y = round2(if sy < 0.0 { y + h - h * f } else { y });
                    }
                }
                None => {}
            }
            ctx.request_repaint();
        } else if draft.drag.is_some() && !ui.input(|i| i.pointer.any_down()) {
            let moved = matches!(draft.drag, Some(FrameDrag::Move { .. }));
            draft.drag = None;
            draft.scale_start = None;
            if moved && across_pages {
                self.drop_text_box(layout.w, layout.h);
                return;
            }
        }

        if draft.mode == TextMode::Writing {
            return;
        }
        if let Some(pos) = clicked_body {
            // Tap again: write, caret at that position.
            draft.mode = TextMode::Writing;
            draft.caret_at = Some(pos);
            draft.focus = true;
            return;
        }
        // Keys in the selected state, as long as no other input field (e.g. link) has focus.
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        use egui::{Key, Modifiers};
        let key = ctx.input_mut(|i| {
            for (k, dx, dy) in [
                (Key::ArrowLeft, -1.0, 0.0),
                (Key::ArrowRight, 1.0, 0.0),
                (Key::ArrowUp, 0.0, -1.0),
                (Key::ArrowDown, 0.0, 1.0),
            ] {
                // Shift = 10 points; what counts are the modifiers of the key itself.
                if i.consume_key(Modifiers::SHIFT, k) {
                    return Some(SelectedKey::Nudge(dx * 10.0, dy * 10.0));
                }
                if i.consume_key(Modifiers::NONE, k) {
                    return Some(SelectedKey::Nudge(dx, dy));
                }
            }
            if i.consume_key(Modifiers::NONE, Key::Delete)
                || i.consume_key(Modifiers::NONE, Key::Backspace)
            {
                Some(SelectedKey::Delete)
            } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                Some(SelectedKey::Write)
            } else if i.consume_key(Modifiers::COMMAND, Key::B) {
                Some(SelectedKey::Toggle(StyleFlag::Bold))
            } else if i.consume_key(Modifiers::COMMAND, Key::I) {
                Some(SelectedKey::Toggle(StyleFlag::Italic))
            } else if i.consume_key(Modifiers::COMMAND, Key::U) {
                Some(SelectedKey::Toggle(StyleFlag::Underline))
            } else {
                None
            }
        });
        match key {
            Some(SelectedKey::Nudge(dx, dy)) => {
                draft.changed(kritzel_core::text::history::ChangeKind::Other);
                let (mut x, mut y) = (draft.value.x + dx, draft.value.y + dy);
                if let Some((pw, ph)) = sheet {
                    (x, y) = kritzel_core::text::geometry::keep_on_page(
                        x, y, layout.w, layout.h, pw, ph,
                    );
                }
                draft.value.x = round2(x);
                draft.value.y = round2(y);
            }
            Some(SelectedKey::Write) => {
                draft.mode = TextMode::Writing;
                draft.focus = true;
            }
            Some(SelectedKey::Toggle(flag)) => draft.command(&ctx, TextCommand::Toggle(flag)),
            Some(SelectedKey::Delete) => {
                draft.value.text.clear();
                draft.runs.clear();
                self.finish_text();
            }
            None => {}
        }
    }
}
