//! View of the canvas: page ↔ screen transform, fitting, mouse wheel/touchpad zoom.
//! The continuous view (scroll mode) also belongs here in the future.
use super::*;
use kritzel_core::endless::{self, CanvasEdge, CanvasMode};

/// Camera of a frame: page origin on screen and zoom. Copyable, so that input and drawing
/// use the same transform without borrowing `self`.
#[derive(Clone, Copy)]
pub(super) struct View {
    pub origin: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn to_screen(self, x: f32, y: f32) -> Pos2 {
        pos2(self.origin.x + x * self.zoom, self.origin.y + y * self.zoom)
    }

    pub fn to_page(self, p: Pos2) -> (f32, f32) {
        (
            (p.x - self.origin.x) / self.zoom,
            (p.y - self.origin.y) / self.zoom,
        )
    }
}

/// What input and drawing of a frame need to know about the canvas.
pub(super) struct CanvasFrame {
    pub rect: Rect,
    pub view: View,
    pub page_w: f32,
    pub page_h: f32,
    pub endless: bool,
    pub allow_start: bool,
    /// An open comment: a press on the page beside it only pans or draws a clip frame.
    pub pan_only: bool,
    pub pen_eraser: bool,
    pub tip_time: u64,
}

impl CanvasFrame {
    /// The point (page coordinates) lies on the sheet; the endless page has no bounds.
    pub fn on_page(&self, x: f32, y: f32) -> bool {
        self.endless || (x >= 0.0 && y >= 0.0 && x <= self.page_w && y <= self.page_h)
    }
}

impl Editor {
    pub(crate) fn canvas_options(&self) -> CanvasOptions {
        let editor = self.active();
        CanvasOptions {
            endless: editor.is_endless_page(),
            can_scroll_pages: editor.scroll_possible(),
            can_convert: editor.can_convert_to_endless(),
            override_mode: editor.canvas_override(),
        }
    }

    pub(crate) fn set_active_canvas_override(&mut self, mode: Option<CanvasMode>) {
        self.active_mut().set_canvas_override(mode);
    }

    pub(crate) fn convert_active_to_endless(&mut self, mode: CanvasMode) -> Result<(), String> {
        self.active_mut().convert_to_endless(mode)
    }

    /// Is page `index` an endless canvas?
    #[cfg(not(target_arch = "wasm32"))]
    pub fn page_is_endless(&self, index: usize) -> bool {
        self.file
            .meta
            .pages
            .get(index)
            .is_some_and(|page| page.endless == Some(true))
    }

    pub(super) fn is_endless_page(&self) -> bool {
        self.page_ref().endless == Some(true)
    }

    pub(super) fn has_page_navigation(&self) -> bool {
        !endless::single_canvas(&self.file.meta)
    }

    pub(super) fn can_add_paper_pages(&self) -> bool {
        endless::can_add_paper(&self.file.meta)
    }

    pub(super) fn can_convert_to_endless(&self) -> bool {
        endless::can_convert_to_canvas(&self.file.meta)
    }

    pub(super) fn convert_to_endless(&mut self, mode: CanvasMode) -> Result<(), String> {
        self.finish_text();
        self.finish_erase();
        self.cancel_canvas_input();
        endless::convert_to_canvas(&mut self.file.meta, mode)?;
        self.endless_config = None;
        self.endless_edge = None;
        self.fit_pending = true;
        self.dirty = true;
        Ok(())
    }

    pub(super) fn canvas_override(&self) -> Option<CanvasMode> {
        CanvasMode::notebook_override(&self.file.meta)
    }

    pub(super) fn set_canvas_override(&mut self, mode: Option<CanvasMode>) {
        if self.is_endless_page() && CanvasMode::set_notebook_override(&mut self.file.meta, mode) {
            self.fit_pending = true;
            self.dirty = true;
        }
    }

    fn canvas_mode(&self) -> CanvasMode {
        self.canvas_override().unwrap_or(self.endless_canvas_mode)
    }

    /// "Endlosblatt" menu of the classic header bar, in the canvas menu style (rows with icons, small captions, the
    /// frame of the other menus, as wide as its longest entry).
    pub(super) fn endless_menu(
        &mut self,
        response: &egui::Response,
        th: &Theme,
        icons: &mut crate::icons::Icons,
    ) {
        use super::pointer::{menu_caption, menu_choice, menu_row, menu_separator, menu_width};
        const MODES: [(Option<CanvasMode>, &str); 3] = [
            (None, "App-Standard"),
            (Some(CanvasMode::Free), "Alle Richtungen"),
            (Some(CanvasMode::OneNote), "Oben links fest"),
        ];
        let current = self.active().canvas_override();
        let mut mode = None;
        let mut fit = false;
        let mut frames = false;
        let (bg, paper) = {
            let config = self.active_mut().endless_config();
            (config.bg.clone(), config.paper)
        };
        let mut paper_change: Option<(Option<&str>, Option<Option<u32>>)> = None;
        let frame = egui::Frame::popup(&response.ctx.global_style())
            .fill(th.surface)
            .stroke(egui::Stroke::new(1.0, th.line2))
            .corner_radius(12)
            .inner_margin(6);
        egui::Popup::from_response(response)
            .open_bool(&mut self.endless_menu_open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(frame)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let rows = MODES
                    .iter()
                    .map(|(_, label)| (*label, ""))
                    .chain([("Inhalt anzeigen", ""), ("Ausgaberahmen …", "")]);
                // At least as wide as the four background chips and the paper color swatches.
                let width = menu_width(ui, rows).max(paper_picker_width(ui));
                ui.set_width(if cfg!(target_os = "android") {
                    width.max(264.0)
                } else {
                    width
                });
                menu_caption(ui, th, "Endlos-Modus");
                for (value, label) in MODES {
                    if menu_choice(ui, icons, th, label, current == value).clicked() {
                        mode = Some(value);
                        ui.close();
                    }
                }
                menu_separator(ui, th);
                if menu_row(ui, icons, th, "r_content", "Inhalt anzeigen", "", true).clicked() {
                    fit = true;
                    ui.close();
                }
                if menu_row(ui, icons, th, "r_print", "Ausgaberahmen …", "", true)
                    .on_hover_text(crate::i18n::t(
                        "Druckseiten der Fläche als Vorschau zeigen und anpassen",
                    ))
                    .clicked()
                {
                    frames = true;
                    ui.close();
                }
                menu_separator(ui, th);
                paper_change = endless_paper_picker(ui, th, &bg, paper);
            });
        if let Some(mode) = mode {
            self.active_mut().set_canvas_override(mode);
        }
        if fit {
            self.active_mut().fit_endless_content();
        }
        if frames {
            self.active_mut().toggle_frame_edit();
        }
        if let Some((bg, paper)) = paper_change
            && let Err(error) = self.active_mut().set_endless_paper(bg, paper)
        {
            self.pending_toast = Some(error);
        }
    }

    /// Fit on the first frame of a page: endless page 1:1 with margin, otherwise to the width as in the app.
    pub(super) fn fit_if_pending(&mut self, rect: Rect, page_w: f32, endless: bool) {
        if !self.fit_pending {
            return;
        }
        self.fit_pending = false;
        if endless {
            self.zoom = 1.0;
            self.offset = if self.canvas_mode() == CanvasMode::OneNote {
                Vec2::ZERO
            } else {
                vec2(24.0, 24.0)
            };
        } else if self.view_locked {
            // A comment's writing sheet fills its area exactly (no desk margin around it).
            self.zoom = (rect.width() / page_w).max(0.1);
            self.offset = Vec2::ZERO;
        } else {
            // As in the app: fit the page to the width, align to the top (16 dp margin)
            // With margin comments, room stays on the right for the cards (legacy Android app: at most 32 % of the
            // width). Floating bars on the left (classic view) stay free: the fitted page starts next to them.
            let free = rect.width() - self.inset_left;
            // Cards may sit on both page edges (comments can be dragged to the left).
            let (left, right) = self.margin_reserves(free);
            self.zoom = ((free - left - right - 32.0) / page_w).max(0.1);
            let top = if self.full_view_flush {
                0.0
            } else {
                super::PAGE_TOP_MARGIN
            };
            // A page with comment pages: the whole row is fitted (`page_w` is its width), the current page may
            // be one to the right.
            let row_left = if self.scroll_mode() {
                0.0
            } else {
                self.row_left()
            };
            self.offset = vec2(self.inset_left + 16.0 + left + row_left * self.zoom, top);
        }
        self.fit_zoom = self.zoom;
        self.invalidate_shapes();
    }

    pub(super) fn endless_config(&mut self) -> &kritzel_core::endless::Config {
        if self.endless_config.is_none() {
            let page = self.page_ref();
            let config = self
                .file
                .endless_data()
                .ok()
                .and_then(|data| data.stored_config(&page.id));
            self.endless_config = Some(config.unwrap_or_else(|| kritzel_core::endless::Config {
                bg: page.tpl.clone(),
                ..Default::default()
            }));
        }
        self.endless_config
            .as_ref()
            .expect("Endlosblatt-Konfiguration wurde geladen")
    }

    /// Change the template (`bg`) and paper color of the endless canvas; `None` leaves the value as is.
    pub(super) fn set_endless_paper(
        &mut self,
        bg: Option<&str>,
        paper: Option<Option<u32>>,
    ) -> Result<(), String> {
        let id = self.page_ref().id.clone();
        let current = self.endless_config().clone();
        let next = kritzel_core::endless::with_paper(
            current.clone(),
            bg.unwrap_or(&current.bg),
            paper.unwrap_or(current.paper),
        )?;
        if next == current {
            return Ok(());
        }
        self.file.set_endless(&id, next)?;
        self.endless_config = None;
        self.dirty = true;
        self.finished_page = None;
        self.invalidate_shapes();
        Ok(())
    }

    fn endless_edge(&mut self) -> CanvasEdge {
        if let Some(edge) = self.endless_edge {
            edge
        } else {
            let mut edge = CanvasEdge::default();
            if let Some(bounds) = self.endless_content_bounds() {
                edge.include(bounds);
            }
            self.endless_edge = Some(edge);
            edge
        }
    }

    /// Flipping like the legacy Android app (`InkPageView.moveNav`): whoever keeps dragging up at the bottom end of the
    /// page (or down at the top end) accumulates "overscroll". If more than 110 points are reached on release, the
    /// page changes (`finish_flip`). The page may move meanwhile, but at least 30 % stays visible.
    fn flip_pan(&mut self, dy: f32) {
        let Some(rect) = self.canvas_rect else { return };
        let (h, ph) = (rect.height(), self.page_ref().h as f32 * self.zoom);
        let before = self.offset.y - dy;
        let at_bottom = before + ph <= h + 1.0;
        let at_top = before >= -1.0;
        if (dy < 0.0 && at_bottom && self.flip_over >= 0.0)
            || (dy > 0.0 && at_top && self.flip_over <= 0.0)
        {
            self.flip_over -= dy;
        } else if self.flip_over > 0.0 && dy > 0.0 {
            self.flip_over = (self.flip_over - dy).max(0.0);
        } else if self.flip_over < 0.0 && dy < 0.0 {
            self.flip_over = (self.flip_over - dy).min(0.0);
        }
        let keep = ph.min(h * 0.3);
        self.offset.y = self.offset.y.clamp(keep - ph, h - keep);
    }

    /// End of the drag: enough overscroll flips the page (positive: next, negative: previous page, shown from the
    /// bottom).
    pub(super) fn finish_flip(&mut self) {
        let over = std::mem::take(&mut self.flip_over);
        if over.abs() <= 110.0 {
            return;
        }
        // Flipping saves in the background: with large notebooks or PDFs, saving otherwise held up every page flip.
        // Comment pages are skipped (`editor_comment_page`).
        if let Some(next) = self.step_page(over > 0.0) {
            self.save_or_toast_in_background();
            self.go(next);
            self.flip_bottom = over < 0.0;
        }
    }

    /// Resizing under the sideways lock preserves the part of the page in view. When the zoom
    /// is locked too, keep it unless the pane gets too narrow, then restore it as space permits.
    pub(super) fn keep_sideways_framing(&mut self, rect: Rect) {
        let width = rect.width();
        let before = self.sideways_width.replace(width);
        if !self.lock_zoom || !self.lock_sideways || self.fit_pending {
            self.sideways_locked_zoom = None;
        }
        if !self.lock_sideways || self.fit_pending {
            return;
        }
        let Some(before) = before.filter(|b| *b > 1.0 && width > 1.0 && (b - width).abs() > 0.5)
        else {
            return;
        };
        if self.lock_zoom {
            let zoom = self.sideways_locked_zoom.unwrap_or(self.zoom);
            let page = self.page_ref();
            let page_width = (page.w as f32).max(1.0);
            let fitted = if page.endless == Some(true) {
                zoom
            } else {
                zoom.min(width / page_width)
            };
            let scale = fitted / self.zoom;
            self.sideways_locked_zoom = (fitted < zoom).then_some(zoom);
            self.offset.x = if fitted < zoom {
                (width - page_width * fitted) / 2.0
            } else {
                (self.offset.x - before / 2.0) * scale + width / 2.0
            };
            self.offset.y *= scale;
            self.zoom = fitted;
        } else {
            let zoom = (self.zoom * width / before).clamp(0.1, 8.0);
            // Scaled around the top left corner: the line at the top stays the line at the top.
            self.offset *= zoom / self.zoom;
            self.zoom = zoom;
        }
        self.invalidate_shapes();
    }

    pub(super) fn pan_view(&mut self, delta: Vec2) {
        let delta = if self.lock_sideways {
            vec2(0.0, delta.y)
        } else {
            delta
        };
        if self.page_ref().endless == Some(true)
            && self.canvas_mode() == CanvasMode::OneNote
            && self.offset.max_elem().max((self.offset + delta).max_elem()) > 0.0
        {
            let [x, y] = self.endless_edge().pan(
                self.zoom as f64,
                [self.offset.x as f64, self.offset.y as f64],
                [delta.x as f64, delta.y as f64],
            );
            self.offset = vec2(x as f32, y as f32);
        } else {
            self.offset += delta;
            if !self.scroll_mode() && self.page_ref().endless != Some(true) {
                self.flip_pan(delta.y);
            }
            // Continuous view: clamp immediately. Otherwise a sideways swipe first shows the moved position and in the
            // next frame the clamped one again, and the pages jitter back and forth.
            if self.scroll_mode()
                && let Some(rect) = self.canvas_rect
            {
                self.scroll_clamp(rect);
            }
        }
    }

    pub(super) fn settle_endless_view(&mut self, ui: &Ui) {
        if self.drawing()
            || self.erasing
            || self.ruler_drag.is_some()
            || self.canvas_mode() != CanvasMode::OneNote
            || self.offset.max_elem() <= 0.0
        {
            return;
        }
        let dt = ui.input(|i| i.stable_dt);
        let [x, y] = self.endless_edge().settle(
            self.zoom as f64,
            [self.offset.x as f64, self.offset.y as f64],
            dt as f64,
        );
        let next = vec2(x as f32, y as f32);
        if next != self.offset {
            self.offset = next;
            ui.ctx().request_repaint();
        }
    }

    /// The spring exposes a gutter outside the writable area.
    pub(super) fn endless_paper_rect(&mut self, rect: Rect) -> Rect {
        if self.offset.max_elem() <= 0.0 || self.canvas_mode() != CanvasMode::OneNote {
            return rect;
        }
        let edge = self.endless_edge();
        let (x, y) =
            edge.clamp_offset(self.zoom as f64, self.offset.x as f64, self.offset.y as f64);
        let gutter = self.offset - vec2(x as f32, y as f32);
        Rect::from_min_max((rect.min + gutter).min(rect.max), rect.max)
    }

    fn endless_content_bounds(&mut self) -> Option<geom::Bounds> {
        self.endless_config();
        let id = &self.file.meta.pages[self.page].id;
        let frames = self
            .endless_config
            .as_ref()
            .map_or(&[][..], |config| config.frames.as_slice());
        let elements = self
            .file
            .pages
            .get(id)
            .map_or(&[][..], |page| page.elements.as_slice());
        endless::content_bounds(elements, frames)
            .into_iter()
            .chain(
                self.study
                    .covers(id)
                    .iter()
                    .map(kritzel_core::study::Cover::bounds),
            )
            .reduce(geom::Bounds::union)
    }

    pub(super) fn fit_endless_content(&mut self) {
        let fit = self
            .canvas_rect
            .zip(self.endless_content_bounds())
            .and_then(|(rect, bounds)| {
                endless::fit_content(
                    bounds,
                    [rect.width() as f64, rect.height() as f64],
                    self.canvas_mode(),
                )
            });
        if let Some((zoom, [x, y])) = fit {
            self.fit_pending = false;
            self.fling = None;
            self.stop_wheel_motion();
            self.zoom = zoom as f32;
            self.offset = vec2(x as f32, y as f32);
            self.invalidate_shapes();
        } else {
            self.fit_pending = true;
        }
    }

    /// Mouse wheel/touchpad: zoom around the pointer or pan. Not while a stroke is running or the pen is in the frame.
    pub(super) fn wheel_navigation(
        &mut self,
        ui: &Ui,
        resp: &egui::Response,
        rect: Rect,
        pen: &PenFrame,
        multi: Option<egui::MultiTouchInfo>,
    ) {
        if (!resp.hovered() && multi.is_none())
            || self.live.is_some()
            || self.study.drag.is_some()
            || self.object_touch.is_some()
            || self.shape_touch.is_some()
            || self.drag_sel.is_some()
            || pen.samples.iter().any(|s| s.src == Source::Stift)
            // A pinch or wheel on an open comment's sheet zooms the sheet, not the page behind it.
            || self.comment.as_ref().and_then(|d| d.sheet_rect()).is_some_and(|sheet| {
                multi.map_or_else(
                    || ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| sheet.contains(p)),
                    |touch| sheet.contains(touch.center_pos),
                )
            })
            || multi.is_some_and(|touch| {
                touch.num_touches != 2
                    || !rect.contains(touch.center_pos)
                    || self.pen_hover.is_some()
                    || Self::stylus_touch_active(ui, pen)
                    || self.finger_tap_pending(ui.input(|i| i.time))
            })
        {
            return;
        }
        let (mut scroll, mut zd, hover) = ui.input(|i| {
            (
                i.smooth_scroll_delta(),
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        // Continuous view and endless canvas: wheel notches glide (`wheel_glide_step`) instead of egui's smoothing,
        // which jumps and then stands still until the next notch; touchpad steps still move the view at once.
        // egui's smoothed delta is left out entirely there, also in the frames after a notch where it is still smoothing.
        let mut notches = Vec2::ZERO;
        let glides = self.wheel_glides();
        if glides {
            let wheel = ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::MouseWheel { .. }))
            });
            (scroll, notches) = if wheel {
                let options = ui.ctx().options(|o| o.input_options);
                ui.input(|i| wheel_input(i, &options, rect.height()))
            } else {
                (Vec2::ZERO, Vec2::ZERO)
            };
        }
        if self.lock_zoom {
            zd = 1.0;
        }
        if zd != 1.0
            || scroll != Vec2::ZERO
            || notches != Vec2::ZERO
            || multi.is_some_and(|touch| touch.translation_delta != Vec2::ZERO)
        {
            // Wheel or touchpad stops a running fling.
            self.fling = None;
        }
        if zd != 1.0 {
            let anchor = multi
                .map(|touch| touch.center_pos - touch.translation_delta)
                .or(hover);
            let mut a = anchor.unwrap_or(rect.center()) - rect.min;
            if self.lock_sideways {
                a.x = rect.width() * 0.5;
            }
            let nz = (self.zoom * zd).clamp(0.1, 8.0);
            self.offset = a - (a - self.offset) * (nz / self.zoom);
            self.zoom = nz;
            if let Some(touch) = multi {
                self.offset.y += touch.translation_delta.y;
                if !self.lock_sideways {
                    self.offset.x += touch.translation_delta.x;
                }
            }
            if self.page_ref().endless == Some(true) && self.canvas_mode() == CanvasMode::OneNote {
                let (x, y) = self.endless_edge().clamp_offset(
                    nz as f64,
                    self.offset.x as f64,
                    self.offset.y as f64,
                );
                self.offset = vec2(x as f32, y as f32);
            }
        } else if let Some(touch) = multi {
            if touch.translation_delta != Vec2::ZERO {
                self.pan_view(touch.translation_delta);
            }
        } else if scroll != Vec2::ZERO || notches != Vec2::ZERO {
            self.scroll_probe.direct += scroll;
            self.scroll_probe.notches += notches;
            if scroll != Vec2::ZERO {
                self.pan_view(scroll);
                // Touchpad steps (only these move at once in the continuous view): momentum after the lift.
                if glides && self.scroll_mode() {
                    let now_ms = ui.input(|i| i.time) * 1000.0;
                    self.touchpad.step(now_ms, scroll.x as f64, scroll.y as f64);
                }
            }
            if notches != Vec2::ZERO {
                self.wheel_glide
                    .get_or_insert_default()
                    .add(notches.x as f64, notches.y as f64);
            }
            // Mouse wheel: no release, so flip immediately as soon as enough has accumulated.
            if self.flip_over.abs() > 110.0 {
                self.finish_flip();
            }
        }
        // Do not clear the cache: entries know their view; they are transformed during the movement.
    }

    /// Whether wheel notches glide: in the continuous view and on an endless canvas. Flipping pages keeps egui's
    /// smoothing, whose accumulated movement turns the page (`flip_over`).
    fn wheel_glides(&self) -> bool {
        self.scroll_mode() || self.page_ref().endless == Some(true)
    }

    /// Stops wheel glide and touchpad momentum: something else (pen, finger, zoom, a jump) takes over the view.
    pub(super) fn stop_wheel_motion(&mut self) {
        self.wheel_glide = None;
        self.touchpad.cancel();
    }

    /// Once per frame: moves the view along the running wheel glide and, once the fingers left the touchpad, starts
    /// its momentum. Constant work; repaints only while something moves or a lift is still to be seen.
    pub(super) fn wheel_glide_step(&mut self, ctx: &egui::Context, rect: Rect) {
        let now_ms = ctx.input(|i| i.time) * 1000.0;
        if let Some(wait) = self.touchpad.waiting_ms(now_ms) {
            if self.live.is_some() || !self.scroll_mode() {
                self.touchpad.cancel();
            } else if wait > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait / 1000.0));
            } else if let Some(fling) = self.touchpad.lift(now_ms) {
                // Carried on by `fling_step` like a finger swipe.
                self.fling = Some(fling);
                ctx.request_repaint();
            }
        }
        let Some(mut glide) = self.wheel_glide else {
            return;
        };
        // A stroke, a page without gliding (flipping) or a zoom gesture take over the view.
        if self.live.is_some() || !self.wheel_glides() {
            self.wheel_glide = None;
            return;
        }
        let dt = ctx.input(|i| i.stable_dt) as f64;
        let want = glide.step(dt);
        let before = self.offset;
        self.pan_view(vec2(want.0 as f32, want.1 as f32));
        if self.scroll_mode() {
            self.scroll_clamp(rect);
        }
        let moved = self.offset - before;
        glide.after_step(want, (moved.x as f64, moved.y as f64));
        self.wheel_glide = glide.moving().then_some(glide);
        if self.wheel_glide.is_some() {
            ctx.request_repaint();
        }
    }

    /// The view's scroll state for this frame's trace row (`KRITZEL_TRACE`), and resets the frame's wheel movement.
    /// Only called while tracing; the notebook origin is recomputed only when the current page changes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_scroll_trace(&mut self) -> crate::trace::Scroll {
        let probe = std::mem::take(&mut self.scroll_probe);
        let page_y = if self.scroll_mode() {
            let y = match probe.page_origin {
                Some((page, y)) if page == self.page => y,
                _ => self.doc_layout().origin(self.page).1 as f32,
            };
            self.scroll_probe.page_origin = Some((self.page, y));
            Some(y)
        } else {
            None
        };
        let fling = self.fling.map_or([0.0; 2], |f| [f.vx as f32, f.vy as f32]);
        let motion = match (self.fling.is_some(), self.wheel_glide.is_some()) {
            (true, true) => "fling+glide",
            (true, false) => "fling",
            (false, true) => "glide",
            (false, false) if self.touchpad.running() => "touchpad",
            (false, false) => "idle",
        };
        crate::trace::Scroll {
            offset: [self.offset.x, self.offset.y],
            doc_y: page_y.map_or(f32::NAN, |y| self.offset.y - y * self.zoom),
            zoom: self.zoom,
            direct: [probe.direct.x, probe.direct.y],
            notches: [probe.notches.x, probe.notches.y],
            motion,
            fling_v: fling,
            ..Default::default()
        }
    }

    /// Page point under the hovering pen (Android), if it is currently hovering over the canvas.
    pub(super) fn hover_page_point(&self) -> Option<(f64, f64)> {
        let (pos, rect) = (self.pen_hover?, self.canvas_rect?);
        let (x, y) = self.view(rect).to_page(pos);
        Some((f64::from(x), f64::from(y)))
    }

    pub(super) fn view(&self, rect: Rect) -> View {
        View {
            origin: rect.min + self.offset,
            zoom: self.zoom,
        }
    }
}

/// How long after the last movement (zoom, pan) the finished shapes are only transformed before
/// everything is re-laid out in the new view (mainly makes text sharp again).
const SETTLE: std::time::Duration = std::time::Duration::from_millis(80);

/// This frame's wheel input for the canvas in points: `(at once, glide)`. Converted and turned like egui does it
/// (lines, pages, Shift for sideways, nothing while the zoom modifier is held, which zooms). Touchpad steps move at
/// once, mouse wheel notches glide ([`is_wheel_notch`]).
fn wheel_input(
    i: &egui::InputState,
    options: &egui::InputOptions,
    page_height: f32,
) -> (Vec2, Vec2) {
    let (mut direct, mut notches) = (Vec2::ZERO, Vec2::ZERO);
    for event in &i.events {
        let egui::Event::MouseWheel {
            unit,
            delta,
            phase: egui::TouchPhase::Move,
            source,
            modifiers,
        } = event
        else {
            continue;
        };
        if modifiers.matches_any(options.zoom_modifier) {
            continue;
        }
        let mut d = match unit {
            egui::MouseWheelUnit::Point => *delta,
            egui::MouseWheelUnit::Line => options.line_scroll_speed * *delta,
            egui::MouseWheelUnit::Page => page_height * *delta,
        };
        let sideways = modifiers.matches_any(options.horizontal_scroll_modifier);
        let upright = modifiers.matches_any(options.vertical_scroll_modifier);
        if sideways && !upright {
            d = vec2(d.x + d.y, 0.0);
        } else if upright && !sideways {
            d = vec2(0.0, d.x + d.y);
        }
        if is_wheel_notch(*unit, *delta, *source) {
            notches += d;
        } else {
            direct += d;
        }
    }
    (direct, notches)
}

/// Whether a wheel event is a mouse wheel notch (glides) rather than a touchpad step (moves at once).
///
/// Windows reports touchpads with the same message as mouse wheels; winit turns both into lines, with a source the
/// app cannot see (user report 2026-12-14: touchpad scrolling glided behind the fingers and then caught up with
/// Windows' own momentum, so one swipe felt like two scrolls). A mouse wheel notch is a whole number of lines
/// (`WHEEL_DELTA`, also on Wayland's discrete steps), a touchpad or a high-resolution wheel sends fractions, which
/// are already smooth; browsers tell them apart the same way. Point steps glide only where they stand for notches:
/// a known wheel, or the browser host, whose wheels report about 100 points per notch.
fn is_wheel_notch(unit: egui::MouseWheelUnit, delta: Vec2, source: egui::MouseWheelSource) -> bool {
    use egui::{MouseWheelSource as Source, MouseWheelUnit as Unit};
    if matches!(source, Source::Trackpad | Source::Momentum) {
        return false;
    }
    let whole = |v: f32| (v - v.round()).abs() < 1e-3;
    match unit {
        Unit::Line | Unit::Page => delta != Vec2::ZERO && whole(delta.x) && whole(delta.y),
        Unit::Point => {
            delta.length() >= 8.0 && (source == Source::Wheel || cfg!(target_arch = "wasm32"))
        }
    }
}

/// Wheel movement applied this frame, for the scroll trace. Constant work: two additions per frame with wheel input.
#[derive(Default)]
pub(super) struct ScrollProbe {
    direct: Vec2,
    notches: Vec2,
    /// Current page and its top in the notebook (page points), kept until the page changes.
    page_origin: Option<(usize, f32)>,
}

/// View in which the finished shapes were last laid out: origin and zoom.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct LayerView {
    pub origin: Pos2,
    pub zoom: f32,
    /// Page and content state that the texture applies to (a different state = no longer move along).
    pub stamp: u64,
}

/// Detects running zoom/pan. Meanwhile the finished vector shapes of all elements of the page are
/// only transformed (scale and translate per point; no gaps when zooming out, strokes stay sharp);
/// only after `SETTLE` of idle is everything re-laid out in the new view.
#[derive(Default)]
pub(super) struct ViewGesture {
    last: Option<(Pos2, f32)>,
    changed_at: Option<Instant>,
    /// View in which the shapes in the cache were last laid out.
    pub layer: Option<LayerView>,
}

impl ViewGesture {
    /// Call once per frame with the current view. Returns the texture's view while the movement is
    /// running (then only transform the texture), otherwise `None` (draw normally).
    pub fn moving(&mut self, ctx: &egui::Context, view: View, stamp: u64) -> Option<LayerView> {
        let now = (view.origin, view.zoom);
        if self.last.is_some_and(|v| v != now) {
            self.changed_at = Some(Instant::now());
        }
        self.last = Some(now);
        let layer = self.layer.filter(|l| l.stamp == stamp)?;
        let since = self.changed_at?.elapsed();
        if since >= SETTLE || (layer.origin == view.origin && layer.zoom == view.zoom) {
            return None;
        }
        // After the movement, request a frame for sharp redrawing, even without further input.
        ctx.request_repaint_after(SETTLE - since);
        Some(layer)
    }

    /// Transform from screen points of the laid-out view to the current view.
    pub fn transform(layer: LayerView, view: View) -> egui::emath::TSTransform {
        let s = view.zoom / layer.zoom;
        egui::emath::TSTransform::new(view.origin.to_vec2() - layer.origin.to_vec2() * s, s)
    }
}

/// Width of [`endless_paper_picker`]: the four template chips side by side (their labels in the UI language).
pub(super) fn paper_picker_width(ui: &Ui) -> f32 {
    let chips: f32 = kritzel_core::page_template::TEMPLATES
        .iter()
        .map(|tpl| chip_width(ui, kritzel_core::page_template::label(tpl)))
        .sum();
    8.0 + chips + 3.0 * 4.0 + 8.0
}

fn chip_width(ui: &Ui, label: &str) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tx(label).to_string(),
        crate::theme::font(12.5, crate::theme::W::Medium),
        Color32::WHITE,
    );
    (galley.size().x + 20.0).max(56.0)
}

/// Template chips and paper color swatches of an endless canvas, shared by the "Endlosblatt" menu of the classic
/// header bar and the canvas menu. Returns the chosen change for [`Editor::set_endless_paper`].
pub(super) fn endless_paper_picker(
    ui: &mut Ui,
    th: &Theme,
    bg: &str,
    paper: Option<u32>,
) -> Option<(Option<&'static str>, Option<Option<u32>>)> {
    use super::pointer::menu_caption;
    let mut change = None;
    menu_caption(ui, th, "Hintergrund");
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        for tpl in kritzel_core::page_template::TEMPLATES {
            if menu_chip(ui, th, kritzel_core::page_template::label(tpl), bg == tpl).clicked() {
                change = Some((Some(tpl), None));
            }
        }
    });
    ui.add_space(6.0);
    menu_caption(ui, th, "Papierfarbe");
    ui.horizontal_wrapped(|ui| {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for (color, name) in kritzel_core::endless::PAPER_COLORS {
            if paper_swatch(ui, color, paper.unwrap_or(0xFFFFFF) == color)
                .on_hover_text(crate::i18n::tx(name))
                .clicked()
            {
                change = Some((None, Some(Some(color))));
            }
        }
    });
    ui.add_space(4.0);
    change
}

/// Small chip of a choice in a menu row (background template): filled in the accent color when chosen.
fn menu_chip(ui: &mut Ui, th: &Theme, label: &str, on: bool) -> egui::Response {
    let height = if cfg!(target_os = "android") {
        40.0
    } else {
        28.0
    };
    let text = crate::i18n::tx(label);
    let width = chip_width(ui, label);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
    let (fill, stroke, ink) = if on {
        (th.acc, egui::Stroke::NONE, th.onacc)
    } else if response.hovered() {
        (th.hover(), egui::Stroke::new(1.0, th.line2), th.ink)
    } else {
        (
            Color32::TRANSPARENT,
            egui::Stroke::new(1.0, th.line2),
            th.ink,
        )
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(8),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        crate::theme::font(12.5, crate::theme::W::Medium),
        ink,
    );
    response
}

/// Round color button for paper colors, ring when selected.
pub(super) fn paper_swatch(ui: &mut Ui, color: u32, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
    let fill = Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
    ui.painter().circle_filled(rect.center(), 11.0, fill);
    ui.painter().circle_stroke(
        rect.center(),
        11.0,
        egui::Stroke::new(1.0, Color32::from_gray(128).gamma_multiply(0.7)),
    );
    if on {
        ui.painter().circle_stroke(
            rect.center(),
            13.5,
            egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, touch};
    use super::*;

    #[test]
    fn single_paper_page_becomes_one_canvas_with_no_page_controls_or_extra_pages() {
        let mut editor = super::super::test_util::editor_pages(1, Tool::Hand);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut icons = Icons::default();
        let mut render = |editor: &mut Editor| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 860.0))),
                    ..Default::default()
                },
                |ui| {
                    editor.editor_ui(ui, &Theme::LIGHT, &mut icons, &PenFrame::default(), false);
                },
            );
            out.textures_delta.clear();
        };
        render(&mut editor);
        let before = editor.canvas_rect.unwrap();
        assert!(editor.canvas_options().can_convert);
        editor
            .convert_active_to_endless(CanvasMode::OneNote)
            .unwrap();
        editor.add_page();
        editor.duplicate_page();
        render(&mut editor);
        assert_eq!(editor.file.meta.pages.len(), 1);
        assert!(!editor.has_page_navigation());
        assert!(!editor.scroll_possible());
        // Paper page: bars float above the canvas. Endless canvas: fixed margin next to the favorites, without page
        // bar.
        assert_eq!(before.left(), 0.0);
        assert_eq!(editor.canvas_rect.unwrap().left(), 84.0);
        assert_eq!(editor.offset, Vec2::ZERO);
        assert_eq!(editor.zoom, 1.0);
        assert_eq!(
            editor.canvas_options().override_mode,
            Some(CanvasMode::OneNote)
        );
        assert!(editor.import_pdf_bytes(vec![]).is_err());
    }

    #[test]
    fn endless_canvas_pan_is_bounded_on_two_axes_and_home_keeps_content() {
        let legacy = serde_json::json!([{
            "t":"s","id":"legacy","pen":"BALLPOINT","c":-16777216,"w":2,"p":[-79,-24,0.5,-50,-10,0.5]
        }]);
        let mut editor = editor_with(legacy.clone(), Tool::Hand);
        editor.file.meta.pages[0].endless = Some(true);
        editor.endless_canvas_mode = kritzel_core::endless::CanvasMode::OneNote;
        editor.fit_pending = true;
        let ctx = egui::Context::default();
        frame_with(&mut editor, &ctx, vec![], vec![]);
        assert_eq!(editor.offset, Vec2::ZERO);
        let start = editor.canvas_rect.unwrap().center();
        let swipe = |ed: &mut Editor, delta: Vec2| {
            frame_with(
                ed,
                &ctx,
                vec![],
                vec![
                    touch(Phase::Down, start, 0.0),
                    touch(Phase::Move, start + delta, 10.0),
                    touch(Phase::Up, start + delta, 20.0),
                ],
            );
        };
        swipe(&mut editor, vec2(160.0, 120.0));
        assert!((80.0..145.0).contains(&editor.offset.x));
        assert!((25.0..90.0).contains(&editor.offset.y));
        let rect = editor.canvas_rect.unwrap();
        assert!(editor.endless_paper_rect(rect).left() > rect.left());
        for _ in 0..40 {
            frame_with(&mut editor, &ctx, vec![], vec![]);
        }
        assert_eq!(editor.offset, vec2(80.0, 25.0));
        assert_eq!(editor.endless_paper_rect(rect), rect);
        swipe(&mut editor, vec2(-300.0, -200.0));
        assert_eq!(editor.offset, vec2(-220.0, -175.0));
        editor.fit_pending = true;
        frame_with(&mut editor, &ctx, vec![], vec![]);
        assert_eq!(editor.offset, Vec2::ZERO);
        assert_eq!(
            editor.elements(),
            serde_json::from_value::<Vec<Element>>(legacy).unwrap()
        );
        editor.endless_canvas_mode = kritzel_core::endless::CanvasMode::Free;
        swipe(&mut editor, vec2(160.0, 120.0));
        assert_eq!(editor.offset, vec2(160.0, 120.0));
    }

    fn view(x: f32, y: f32, zoom: f32) -> View {
        View {
            origin: pos2(x, y),
            zoom,
        }
    }

    #[test]
    fn formen_werden_beim_zoomen_umgerechnet() {
        let layer = LayerView {
            origin: pos2(10.0, 20.0),
            zoom: 1.0,
            stamp: 7,
        };
        let layer_view = view(10.0, 20.0, 1.0);
        for v in [
            view(10.0, 20.0, 2.0),
            view(15.0, 20.0, 1.0),
            view(40.0, -5.0, 1.7),
        ] {
            let tf = ViewGesture::transform(layer, v);
            // After the transform, a page point lies exactly where the new view draws it.
            for p in [(0.0, 0.0), (30.0, 12.0), (-7.5, 300.0)] {
                let mapped = tf * layer_view.to_screen(p.0, p.1);
                assert!(
                    (mapped - v.to_screen(p.0, p.1)).length() < 1e-3,
                    "{p:?} bei {:?}",
                    v.zoom
                );
            }
        }
    }

    #[test]
    fn nur_waehrend_der_bewegung_und_fuer_dieselbe_seite() {
        let ctx = egui::Context::default();
        let mut g = ViewGesture::default();
        let v0 = view(0.0, 0.0, 1.0);
        assert!(g.moving(&ctx, v0, 1).is_none(), "noch keine Textur");
        g.layer = Some(LayerView {
            origin: v0.origin,
            zoom: v0.zoom,
            stamp: 1,
        });
        assert!(g.moving(&ctx, v0, 1).is_none(), "keine Bewegung");
        let v1 = view(0.0, 0.0, 1.5);
        assert!(g.moving(&ctx, v1, 1).is_some(), "Zoomen: Formen umrechnen");
        assert!(
            g.moving(&ctx, v1, 2).is_none(),
            "anderer Inhalt: normal zeichnen"
        );
    }
}
