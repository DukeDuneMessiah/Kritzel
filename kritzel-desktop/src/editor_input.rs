//! Pen, mouse and touch input on the canvas: down, move, up per sample.
//! Dispatched to the tools (pen, eraser, lasso, hand, text, shapes) and to the ruler.
//!
//! A return value of `true` means: this sample counts for the input → paint measurement (`input_to_paint_ms`).
use super::*;

impl Editor {
    /// Hover points for the prediction. Without contact there is otherwise nothing known about the approaching motion.
    fn feed_hover(&mut self, ui: &Ui, cx: &CanvasFrame) {
        if self.pending_hover.is_empty() {
            return;
        }
        let mm = predict_mm_per_point(ui.ctx().pixels_per_point()) * cx.view.zoom.max(0.01) as f64;
        let pr = self
            .predictor
            .get_or_insert_with(|| kritzel_core::predict::PenPredictor::new(mm));
        pr.set_mm_per_unit(mm);
        for hover in std::mem::take(&mut self.pending_hover) {
            let (x, y) = cx.view.to_page(hover.pos);
            let dt = match (hover.time_ms, self.predict_hover_ms) {
                (Some(now), Some(old)) => now - old,
                (None, _) => 7.5,
                _ => f64::NAN,
            };
            self.predict_hover_ms = hover.time_ms;
            pr.push_hover(dt, x as f64, y as f64);
        }
    }

    /// Estimated sample time of the latest point. The arrival time alone would be jittery.
    fn scan_instant(&mut self, captured: Option<Instant>) -> Option<Instant> {
        let captured = captured?;
        let sample_ms = self.predictor.as_ref().map_or(0., |p| p.sample_time_ms());
        let arrival = captured
            .saturating_duration_since(self.predict_clock)
            .as_secs_f64()
            * 1000.;
        let scan = self
            .predict_sync
            .observe(sample_ms, arrival)
            .clamp(0., arrival);
        Some(self.predict_clock + std::time::Duration::from_secs_f64(scan / 1000.))
    }

    fn prediction_clock_ms(&self, sample: &crate::pen::Sample) -> f64 {
        sample
            .captured_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.predict_clock)
            .as_secs_f64()
            * 1000.
    }

    /// Process all samples of this frame; returns the time of the last counted sample.
    pub(super) fn handle_pen_samples(
        &mut self,
        ui: &Ui,
        pen: &PenFrame,
        cx: &CanvasFrame,
        ignore_touch: bool,
    ) -> Option<Instant> {
        // PenInput distinguishes lift-off and cancel. PointerGone alone is
        // not a cancel: egui-winit also sends it after a normal touch end.
        let mut newest = None;
        self.pointer.mods = ui.input(|i| i.modifiers);
        let mut cx = CanvasFrame { ..*cx };
        self.feed_hover(ui, &cx);
        for s in &pen.samples {
            if s.src == Source::Stift {
                self.note_pen_sample(ui);
                // An open pen wheel owns the pen until it is lifted.
                if self.pen_wheel_sample(s) {
                    newest = Some(Instant::now());
                    continue;
                }
            }
            if self.formula_sample(ui, s, &cx) {
                newest = Some(Instant::now());
                continue;
            }
            if self
                .signal_owner()
                .is_some_and(|owner| owner != s.src || s.phase == Phase::Down)
                || (ignore_touch && s.src == Source::Touch)
                || (self.live.is_some()
                    && self.live_src == Some(Source::Stift)
                    && s.src != Source::Stift)
                || self
                    .drag_sel
                    .as_ref()
                    .is_some_and(|drag| drag.source != s.src || s.phase == Phase::Down)
            {
                continue;
            }
            if cx.endless {
                cx.view = self.view(cx.rect);
            }
            if s.phase == Phase::Down {
                self.press_page = None;
                if s.src == Source::Touch {
                    self.touch_down_view = Some((self.page, self.offset, self.zoom));
                }
            }
            // Continuous view: pen or mouse pressed on another page make it current and act there at once (user
            // report 2026-11-23: the pen could not write on another page, a marker there could not be dragged).
            // Eraser and lasso go to the page whose ink lies there, also when it runs over onto another page.
            if s.phase == Phase::Down
                && self.multi_view()
                && self.tool != Tool::Hand
                && (s.src != Source::Touch || !self.stylus_only)
                && self.comment.is_none()
                && self.may_start_at(s.pos, &cx)
            {
                let eraser = self.tool == Tool::Eraser || cx.pen_eraser;
                let i = self.page_for_press(cx.rect, cx.view, s.pos, eraser, s.src);
                self.press_page = Some(i);
                if i != self.page {
                    self.go_aligned(i, super::scroll::Align::Keep);
                    cx.view = self.view(cx.rect);
                    let page = self.page_ref();
                    (cx.page_w, cx.page_h) = (page.w as f32, page.h as f32);
                }
            } else if s.phase == Phase::Down
                && self.multi_view()
                && (self.tool == Tool::Hand || s.src == Source::Touch)
                && self.comment.is_none()
                && self.may_start_at(s.pos, &cx)
                && !self
                    .text_edit
                    .as_ref()
                    .is_some_and(|draft| draft.covers(s.pos))
                && let Some(i) = self.text_owner_for_tap(cx.rect, cx.view, s.pos)
            {
                // The hand and a finger only pan on another page, but a tap on a text box running over from another
                // page selects it there (user report 2026-12-15).
                self.press_page = Some(i);
                if i != self.page {
                    self.go_aligned(i, super::scroll::Align::Keep);
                    cx.view = self.view(cx.rect);
                    let page = self.page_ref();
                    (cx.page_w, cx.page_h) = (page.w as f32, page.h as f32);
                }
            }
            // An eraser swept from empty paper onto ink that runs over from another page moves to that page (once,
            // before it has erased anything; `editor_overflow`).
            if s.phase == Phase::Move && self.erasing && !self.erase_reach.is_empty() {
                let (x, y) = cx.view.to_page(s.pos);
                if let Some(j) = self.eraser_reach_page(x as f64, y as f64) {
                    self.go_aligned(j, super::scroll::Align::Keep);
                    self.erase_reach.clear();
                    self.erasing = true;
                    cx.view = self.view(cx.rect);
                    let page = self.page_ref();
                    (cx.page_w, cx.page_h) = (page.w as f32, page.h as f32);
                }
            }
            let (x, y) = cx.view.to_page(s.pos);
            if self.diagram_pointer(s.phase, x, y, cx.view.zoom, self.may_start_at(s.pos, &cx)) {
                newest = Some(Instant::now());
                continue;
            }
            let counted = match s.phase {
                Phase::Down if self.may_start_at(s.pos, &cx) => self.pen_down(ui, s, x, y, &cx),
                Phase::Down if self.may_pan_beside_comment(s.pos, &cx) => {
                    // A clip frame on the page, e.g. to paste it into the comment; otherwise pan.
                    if !cx.pen_eraser && self.begin_quick_clip(x, y) {
                        self.tip_begin(cx.tip_time, s);
                    } else {
                        self.read_only_down(ui, s, &cx);
                    }
                    true
                }
                Phase::Down => true,
                Phase::Move => self.pen_move(ui, s, x, y),
                Phase::Cancel => {
                    let pen_stroke = self.live.is_some() && self.live_src == Some(Source::Stift);
                    if pen_stroke && s.src != Source::Stift {
                        // A finger or the mouse was cancelled (palm, second hand): the running pen stroke stays
                        // (bug 2026-11-19: written ink vanished when panning right after writing).
                    } else if pen_stroke {
                        // The pen left without a lift event (fast lift out of range, window lost focus): keep
                        // what was written instead of discarding it.
                        self.finish_cancelled_pen_stroke(ui, &cx);
                    } else if self.grip_source().is_none_or(|owner| s.src == owner) {
                        self.cancel_canvas_input();
                    }
                    true
                }
                Phase::Up => self.pen_up(ui, s, x, y, &cx),
            };
            if counted {
                newest = Some(Instant::now());
            }
        }
        newest
    }

    /// The pen stroke was cancelled: lift it at its last point, so it is kept like a normal stroke.
    fn finish_cancelled_pen_stroke(&mut self, ui: &Ui, cx: &CanvasFrame) {
        let Some(&[x, y, pressure]) = self.live.as_ref().and_then(|p| p.last_chunk::<3>()) else {
            self.cancel_canvas_input();
            return;
        };
        let lift = crate::pen::Sample {
            time_ms: None,
            captured_at: None,
            phase: Phase::Up,
            src: Source::Stift,
            pos: cx.view.to_screen(x as f32, y as f32),
            pressure: pressure as f32,
        };
        self.pen_up(ui, &lift, x as f32, y as f32, cx);
    }

    /// An open comment: a press on the page beside its sheet (and the sheet's bars) pans the page or draws a clip
    /// frame (user wish 2026-12-12).
    fn may_pan_beside_comment(&self, pos: Pos2, cx: &CanvasFrame) -> bool {
        cx.pan_only
            && cx.rect.contains(pos)
            && !self.nav_blocks(cx.rect, pos)
            && !self.comment.as_ref().is_some_and(|draft| draft.covers(pos))
    }

    /// Pen down only in the canvas, not on the selection bar and not on the navigation at the bottom right.
    fn may_start_at(&self, pos: Pos2, cx: &CanvasFrame) -> bool {
        let rect = cx.rect;
        (cx.allow_start || self.comment_anchor_handle_at(pos, cx))
            && rect.contains(pos)
            && !self.float_rects.iter().any(|r| r.contains(pos))
            && !self.card_rects.iter().any(|r| r.contains(pos))
            && !self.sel_bar.is_some_and(|b| b.contains(pos))
            && !self.signal.pad.is_some_and(|r| r.contains(pos))
            && !self.signal.strip.is_some_and(|r| r.contains(pos))
            && !self.signal.panels.iter().any(|(_, r)| r.contains(pos))
            && !self.study.toolbar.is_some_and(|bar| bar.contains(pos))
            && !self.study.tape_bar.is_some_and(|bar| bar.contains(pos))
            && !self.add_hold_rect.is_some_and(|bar| bar.contains(pos))
            && !self.pdf_comment_pill.is_some_and(|pill| pill.contains(pos))
            && !self.nav_blocks(rect, pos)
    }

    pub(super) fn update_grip_cursor(&self, ui: &Ui, cx: &CanvasFrame) {
        if !cx.allow_start || cx.pen_eraser || self.tool == Tool::Eraser {
            return;
        }
        if let Some(pos) = ui.input(|input| input.pointer.hover_pos())
            && (self.grip_source().is_some() || (!self.drawing() && self.may_start_at(pos, cx)))
        {
            let (x, y) = cx.view.to_page(pos);
            if let Some(cursor) = self.grip_cursor(x, y, cx.view.zoom) {
                ui.ctx().set_cursor_icon(cursor);
            }
        }
    }

    fn pen_down(
        &mut self,
        ui: &Ui,
        s: &crate::pen::Sample,
        mut x: f32,
        mut y: f32,
        cx: &CanvasFrame,
    ) -> bool {
        let eraser = self.tool == Tool::Eraser || cx.pen_eraser;
        // A lost mouse release must not take the next pen's move and lift.
        self.pointer.rect = None;
        self.cancel_formula_work();
        self.angle_confirmation = None;
        self.signal.offer = None;
        self.cancel_signal_entry();
        let zoom = cx.view.zoom;
        // Several pages on screen: the page this press acts on (decided in the input loop, `page_for_press`).
        let press_page = if self.multi_view() {
            self.press_page
                .take()
                .unwrap_or_else(|| self.page_at_screen(cx.rect, s.pos))
        } else {
            self.page
        };
        let here = press_page == self.page;
        // A tap stops a running fling.
        self.fling = None;
        self.stop_wheel_motion();
        self.fling_tracker.clear();
        // Frame clip and PDF text selection take precedence over drawing and selecting.
        // A short tap inside the clip still counts for double-tap commands (so it can be switched off again).
        if !eraser && self.begin_quick_clip(x, y) {
            self.tip_begin(cx.tip_time, s);
            return false;
        }
        // Preview of the output frames: edge, number, cross and corners belong to the frame.
        if self.frame_edit_down(s.src, x, y) {
            return false;
        }
        // Comment marker: dragging moves it anywhere, tapping opens the comment. Before everything that can
        // lie under a marker (PDF text selected by the mouse, links, the comment tool), so a marker on PDF text
        // can still be dragged away (bug report 2026-11-23).
        if !eraser && self.begin_comment_drag(s, x, y) {
            return false;
        }
        // The value of an angle: a tap opens its dialog (pen and mouse; a finger's tap comes through panning).
        if !eraser && here && self.begin_angle_tap(s, x, y) {
            return false;
        }
        // A handle of the selected signal or an axis end of the selected coordinate system (pen, mouse and finger).
        if !eraser && here && self.begin_signal_drag(s.src, x, y) {
            self.tip_gestures.cancel();
            return false;
        }
        // Comment tool: this gesture becomes a comment (tap, drag over PDF text or an area).
        if !eraser && self.begin_comment_tool(s.pos, x, y) {
            return false;
        }
        if !eraser && self.begin_pdf_text(x, y) {
            return false;
        }
        // Mouse with a pen on PDF text: select the text like in a PDF viewer instead of drawing (user request
        // 2026-11-19). Only the mouse; pen and finger keep writing and panning. With "Nur der Stift zeichnet" off the
        // mouse is a drawing tool and draws on PDF pages too (user report 2026-11-24).
        if !eraser
            && s.src == Source::Maus
            && self.mouse_selects_pdf_text
            && self.stylus_only
            && matches!(self.tool, Tool::Pen(_))
            && self.begin_pdf_text_mouse(x, y)
        {
            // On a link the click still follows it if the mouse does not move (dragging selects the text). The
            // letters of a link are PDF text too, so without this only its edge above the letters reacted (bug
            // report 2026-11-23).
            self.link_click = self
                .link_at(ui.painter(), x as f64, y as f64)
                .is_some()
                .then(|| TextTap::new(s.pos));
            return false;
        }
        // Read-only (e.g. a PDF opened alongside): pen, finger and mouse only pan.
        if self.read_only {
            self.read_only_down(ui, s, cx);
            return false;
        }
        // Table being edited: select a cell or, outside, end editing.
        if self.inline_table.is_some() && self.inline_table_pointer(x, y) {
            return false;
        }
        // A card being written ends with a press beside it (on it, `may_start_at` already said no).
        if self.cards.writing() {
            self.finish_note_card();
        }
        // Open text box: box and bar handle themselves; next to it the box ends and the press acts as usual
        // (select something else, a selection rectangle, a new box with the text tool).
        // With the pen in the text tool, only the release commits the old box (then the new one is created).
        let selects = self.tool != Tool::Text
            || self.mouse_selects(s.src)
            || (s.src == Source::Touch && self.stylus_only);
        if selects && let Some(draft) = &self.text_edit {
            let on_field = draft
                .screen_rect
                .is_some_and(|r| r.expand(super::text_frame::GRIP_MARGIN).contains(s.pos))
                || draft.toolbar_rect.is_some_and(|r| r.contains(s.pos));
            if on_field {
                return false;
            }
            self.finish_text();
        }
        if s.src == Source::Stift {
            self.cancel_object_touch();
            self.pointer.caret = None;
            // Holding the pen still opens the insert menu; any movement cancels that (`move_press_hold`).
            // Not with a writing pen: there a long press at the same spot is a thick dot
            // (bug list 2026-11-12); the menu is then available via right-click/pen button or with another tool.
            if !eraser && !matches!(self.tool, Tool::Pen(_)) {
                self.begin_press_hold(ui, Source::Stift, s.pos, x, y);
            } else if !eraser {
                // The writing pen rests: after the dwell time the pen wheel opens (setting "Stiftrad", off by default).
                self.arm_pen_wheel(ui, s.pos);
            }
        } else if self.grip_source().is_some() {
            return false;
        }
        // An automatically selected insertion should not get in the way of finger navigation.
        let selection_grips = s.src != Source::Touch || self.explicit_pinch_selection();
        if selection_grips
            && !eraser
            && (self.start_sel_rotate(x, y)
                || self.start_part_button(x, y)
                || self.start_image_grip(s.src, x, y, zoom)
                || self.start_sel_scale(s.src, x, y))
        {
            self.pointer.hold = None;
            return false;
        }
        let study_navigation = !self.study.state.may_write(s.src == Source::Stift);
        if selection_grips
            && !study_navigation
            && !eraser
            && !self.drawing()
            && !self.study.covering
            && self.text_edit.is_none()
            && here
            && !ui.input(|input| input.multi_touch().is_some())
            && self.start_shape_grip(s.src, x, y, zoom)
        {
            return false;
        }
        // Tape tool outside study mode: a finger or the mouse on a tape (or the handles of the chosen one) selects,
        // moves and resizes it like the pen (user report 2026-11-30: tapes could only be picked with the pen). On empty
        // space it still pans, so fingers never draw tapes.
        if self.study.covering
            && !self.study.state.active
            && s.src != Source::Stift
            && !self.drawing()
            && !ui.input(|input| input.multi_touch().is_some())
            && self.cover_at(x as f64, y as f64, zoom)
        {
            self.start_cover(cx, s.pos, x as f64, y as f64);
            return false;
        }
        if study_navigation
            || (s.src == Source::Touch && (self.stylus_only || self.tool == Tool::Hand))
            || self.mouse_selects(s.src)
        {
            if !self.drawing() {
                // A finger or the mouse on a link (text box or PDF): releasing without moving follows it
                // (`editor_links`), dragging pans as everywhere else. The pen never comes here: it writes.
                if !study_navigation
                    && !self.study.covering
                    && self.text_edit.is_none()
                    && here
                    && !ui.input(|input| input.multi_touch().is_some())
                    && self.link_at(ui.painter(), x as f64, y as f64).is_some()
                {
                    self.pan_from = Some(s.pos);
                    self.pan_touch = s.src == Source::Touch;
                    self.hand_tap = Some(TextTap::new(s.pos));
                    self.fling_tracker.push(
                        super::scroll::sample_time_ms(ui, s),
                        s.pos.x as f64,
                        s.pos.y as f64,
                    );
                    return false;
                }
                if !study_navigation
                    && !self.study.covering
                    && self.text_edit.is_none()
                    && here
                    && !ui.input(|input| input.multi_touch().is_some())
                    && self.start_object_touch(s.src, s.pos, x, y, zoom, cx.tip_time)
                {
                    // Shortly after the pen, a still finger is more likely the hand: panning yes, menu by holding no.
                    let palm = s.src == Source::Touch && self.palm_likely(ui);
                    if let Some(draft) = &mut self.object_touch {
                        draft.palm = palm;
                    }
                    return false;
                }
                // Mouse on empty space: selection rectangle instead of panning.
                if !study_navigation && self.mouse_selects(s.src) {
                    self.begin_rect_select(s.pos, x, y);
                    return false;
                }
                if !study_navigation && s.src == Source::Touch {
                    self.begin_press_hold(ui, Source::Touch, s.pos, x, y);
                }
                self.pan_from = Some(s.pos);
                self.pan_touch = s.src == Source::Touch;
                if study_navigation {
                    self.study.nav_tap = Some(TextTap::new(s.pos));
                } else if self.show_comments
                    || self.tool == Tool::Hand
                    || !self.sel.is_empty()
                    || self.study.selected.is_some()
                {
                    self.hand_tap = Some(TextTap::new(s.pos));
                }
                self.fling_tracker.push(
                    super::scroll::sample_time_ms(ui, s),
                    s.pos.x as f64,
                    s.pos.y as f64,
                );
            }
            return false;
        }
        if cx.endless
            && self.tool != Tool::Hand
            && !self.endless_paper_rect(cx.rect).contains(s.pos)
        {
            return false;
        }
        // Continuous: pressing on another page (without hovering over it first) makes it current first and
        // does not draw yet (like the web app). The hand only pans.
        if self.multi_view() && self.tool != Tool::Hand && !here {
            self.go_aligned(press_page, super::scroll::Align::Keep);
            return false;
        }
        let to_screen = move |x, y| cx.view.to_screen(x, y);
        if self.text_input_contains(s.pos, &to_screen) {
            return false;
        }
        if self.study.covering {
            self.start_cover(cx, s.pos, x as f64, y as f64);
            return false;
        }
        if !eraser
            && (s.src == Source::Stift || self.tool == Tool::Lasso)
            && !self.drawing()
            && here
            && self.start_selection_drag(s.src, x, y, zoom)
        {
            return false;
        }
        if let Some(ruler) = self.ruler {
            let (u, v) = ruler.local(x as f64, y as f64);
            if v.abs() < 18.0 * ruler.scale && u.abs() < 300.0 * ruler.scale {
                self.ruler_drag = Some((u > 250.0 * ruler.scale, x as f64, y as f64));
                return false;
            }
            self.ruler_edge = ruler.edge_lock(x as f64, y as f64, zoom as f64);
            if let Some(edge) = self.ruler_edge {
                let point = ruler.project(x as f64, y as f64, edge);
                x = point.0 as f32;
                y = point.1 as f32;
            }
        }
        if eraser && self.pending_dot.is_some() {
            self.finish_pending_dot();
        }
        self.tip_begin(cx.tip_time, s);
        if eraser {
            self.finish_text();
            self.erasing = true;
            self.begin_overflow_reach(cx.rect, cx.view);
            self.erase_at_timed(
                x,
                y,
                s.time_ms.unwrap_or_else(|| ui.input(|i| i.time) * 1000.),
            );
        } else if self.tool == Tool::Text || self.tool == Tool::Shape {
            // A text box that runs over the page edge is opened there too.
            if cx.on_page(x, y) || (self.tool == Tool::Text && self.text_box_at(x as f64, y as f64))
            {
                if self.tool == Tool::Text {
                    self.text_tap = Some(TextTap::new(s.pos));
                } else {
                    self.begin_shape(x as f64, y as f64);
                }
            }
        } else if self.tool == Tool::Bucket {
            // A tap fills at once; nothing is drawn, so there is nothing to finish on lifting.
            if cx.on_page(x, y) {
                self.bucket_tap(x as f64, y as f64);
            }
        } else if self.tool == Tool::Laser {
            self.laser_down(x as f64, y as f64, ui.input(|i| i.time));
        } else if self.tool == Tool::Lasso {
            self.sel.clear();
            self.lasso = Some(vec![x as f64, y as f64]);
            self.lasso_touch = s.src == Source::Touch;
        } else if self.tool == Tool::Hand {
            self.pan_from = Some(s.pos);
            self.pan_touch = s.src == Source::Touch;
            if s.src == Source::Touch {
                self.fling_tracker.push(
                    super::scroll::sample_time_ms(ui, s),
                    s.pos.x as f64,
                    s.pos.y as f64,
                );
            }
            // A short tap without movement may be a link (`editor_links.rs`).
            self.hand_tap = Some(TextTap::new(s.pos));
        } else {
            self.begin_live_stroke(ui, s, x, y, zoom);
        }
        true
    }

    /// New stroke: start raw point, smoother and predictor.
    fn begin_live_stroke(&mut self, ui: &Ui, s: &crate::pen::Sample, x: f32, y: f32, zoom: f32) {
        self.cancel_shape_hold();
        self.live = Some(vec![round2(x as f64), round2(y as f64), s.pressure as f64]);
        self.live_src = Some(s.src);
        self.finger_stroke_at = (s.src == Source::Touch).then(|| ui.input(|i| i.time));
        self.wet_mesh.clear();
        self.wet_layer.reset();
        self.marker_layer.reset();
        // No temporal position smoothing live: the real tip and the model get the same raw points.
        // The optional post-smoothing happens only at contact end, with unchanged end points.
        self.smoother = kritzel_core::stroke_tools::LiveSmoother::new(0);
        self.smoother.push(x as f64, y as f64, s.pressure as f64);
        let mm = predict_mm_per_point(ui.ctx().pixels_per_point()) * zoom.max(0.01) as f64;
        let clock_ms = self.prediction_clock_ms(s);
        let pr = self
            .predictor
            .get_or_insert_with(|| kritzel_core::predict::PenPredictor::new(mm));
        pr.set_mm_per_unit(mm);
        if s.src != Source::Maus {
            pr.begin_stroke_at(clock_ms);
            pr.push_sample(0.0, x as f64, y as f64, s.pressure as f64);
        } else {
            pr.cancel();
        }
        self.predict_origin = Some((x as f64, y as f64));
        self.predict_time_ms = s.time_ms;
        self.predict_sync.reset();
        self.predict_received = self.scan_instant(s.captured_at);
        self.predict_ok = s.src != Source::Maus;
    }

    fn pen_move(&mut self, ui: &Ui, s: &crate::pen::Sample, mut x: f32, mut y: f32) -> bool {
        self.move_press_hold(s.pos);
        self.move_pen_wheel_arm(s.pos);
        if self.move_angle_tap(s.pos) {
            return false;
        }
        if self.move_signal_drag(s.src, x, y) {
            return false;
        }
        if self.move_comment_tool(x, y)
            || self.move_comment_drag(s, x, y)
            || self.frame_edit_move(x, y)
        {
            return false;
        }
        if self.move_quick_clip(x, y) {
            self.tip_move(s.pos);
            return false;
        }
        if self.move_pdf_text(x, y) || self.inline_table_drag(x, y) {
            return false;
        }
        if self.move_sel_rotate(x, y)
            || self.move_part_button()
            || self.move_image_grip(s.src, x, y)
            || self.move_sel_scale(x, y)
            || self.move_rect_select(x, y)
        {
            return false;
        }
        if self.move_object_touch(s.src, s.pos, x, y) {
            return false;
        }
        if self.drag_sel.is_some() {
            self.move_selection_drag(x, y);
            return false;
        }
        if let Some((drag, tap)) = &mut self.study.drag {
            tap.moved(s.pos);
            let _ = drag.update(x as f64, y as f64);
            return false;
        }
        self.tip_move(s.pos);
        if let Some((rotate, px, py)) = self.ruler_drag {
            let angle_lock = self.snap_angle_on();
            if let Some(ruler) = &mut self.ruler {
                if rotate {
                    let raw = (y as f64 - ruler.y).atan2(x as f64 - ruler.x);
                    // 15° steps only with the angle lock on; the edge lock itself always stays.
                    ruler.angle = if angle_lock {
                        kritzel_core::ruler::Ruler::snap(raw)
                    } else {
                        raw
                    };
                } else {
                    ruler.x += x as f64 - px;
                    ruler.y += y as f64 - py;
                }
            }
            self.ruler_drag = Some((rotate, x as f64, y as f64));
            return false;
        }
        if let (Some(ruler), Some(edge)) = (self.ruler, self.ruler_edge) {
            let point = ruler.project(x as f64, y as f64, edge);
            x = point.0 as f32;
            y = point.1 as f32;
        }
        if let Some(tap) = &mut self.text_tap {
            tap.moved(s.pos);
        } else if self.shape_draft.is_some() {
            self.update_shape(x as f64, y as f64);
        } else if self.tool == Tool::Laser
            && self.laser_move(x as f64, y as f64, ui.input(|i| i.time))
        {
        } else if let Some(l) = self.lasso.as_mut() {
            if self.lasso_rect {
                // Rectangle from the press point to the pointer, as a four-corner outline.
                let (x0, y0) = (l[0], l[1]);
                let (x, y) = (x as f64, y as f64);
                *l = vec![x0, y0, x, y0, x, y, x0, y];
            } else {
                l.extend_from_slice(&[x as f64, y as f64]);
            }
        } else if let Some(from) = self.pan_from {
            if let Some(tap) = &mut self.study.nav_tap {
                tap.moved(s.pos);
            }
            if let Some(tap) = &mut self.hand_tap {
                tap.moved(s.pos);
            }
            if s.src == Source::Touch {
                self.fling_tracker.push(
                    super::scroll::sample_time_ms(ui, s),
                    s.pos.x as f64,
                    s.pos.y as f64,
                );
            } else {
                self.fling_tracker.clear();
            }
            // Do not clear the cache: entries know their view; they are moved along when panning.
            self.pan_view(s.pos - from);
            self.pan_from = Some(s.pos);
        } else if self.erasing {
            self.erase_at_timed(
                x,
                y,
                s.time_ms.unwrap_or_else(|| ui.input(|i| i.time) * 1000.),
            );
        } else if self.live.is_some() {
            if self.held_shapes.is_empty() {
                self.extend_live_stroke(s, x, y);
                if self.shape_recognition && self.ruler_edge.is_none() {
                    let now = (ui.input(|i| i.time) * 1000.0) as u64;
                    self.hold_point = Some((x as f64, y as f64));
                    self.shape_hold.set_delay_ms(self.hold_delay);
                    // With the ink length the hold knows which points the resting pen added (its tremor).
                    let ink_points = self.live.as_ref().map_or(0, |l| l.len() / 3);
                    self.shape_hold
                        .moved_at(now, s.pos.x as f64, s.pos.y as f64, ink_points);
                }
            } else {
                self.adjust_held_shapes(x as f64, y as f64);
            }
        }
        true
    }

    fn extend_live_stroke(&mut self, s: &crate::pen::Sample, x: f32, y: f32) {
        let clock_ms = self.prediction_clock_ms(s);
        if self.live.is_none() {
            return;
        }
        if let Some(pr) = self.predictor.as_mut() {
            if self.predict_ok {
                if let Some(dt) =
                    kritzel_core::ink_input::prediction_delta_ms(s.time_ms, self.predict_time_ms)
                {
                    pr.push_sample(dt, x as f64, y as f64, s.pressure as f64);
                } else {
                    // Keep the geometry; after time gaps restart without an invented velocity.
                    pr.cancel();
                    pr.begin_stroke_at(clock_ms);
                    pr.push_sample(0., x as f64, y as f64, s.pressure as f64);
                }
            }
        }
        self.predict_origin = Some((x as f64, y as f64));
        self.predict_time_ms = s.time_ms;
        let captured = self.scan_instant(s.captured_at);
        self.predict_received = captured;
        let Some(l) = self.live.as_mut() else { return };
        if let Some(point) = self.smoother.push(x as f64, y as f64, s.pressure as f64) {
            l.extend_from_slice(&point);
        }
    }

    fn pen_up(
        &mut self,
        ui: &Ui,
        s: &crate::pen::Sample,
        x: f32,
        y: f32,
        cx: &CanvasFrame,
    ) -> bool {
        use kritzel_core::tip_gestures::TapResult;
        self.pointer.hold = None;
        self.pointer.wheel_arm = None;
        if self.finish_angle_tap(s.pos) {
            return false;
        }
        if self.finish_signal_drag(s.src, x, y) {
            return false;
        }
        if self.finish_comment_drag(x, y) || self.frame_edit_up() {
            return false;
        }
        match self.finish_quick_clip(x, y) {
            Some(true) => {
                self.tip_gestures.cancel();
                return false;
            }
            Some(false) => {
                let tip_result = self.tip_gestures.release(
                    cx.tip_time,
                    s.pos.x as f64,
                    s.pos.y as f64,
                    self.double_tip,
                    self.triple_tip,
                );
                self.tip_command(tip_result);
                return false;
            }
            None => {}
        }
        if self.finish_comment_tool(s.pos, x, y) {
            return false;
        }
        if let Some(tap) = self.link_click.take()
            && tap.released(s.pos)
            && cx.rect.contains(s.pos)
        {
            self.link_tap = Some((x, y));
        }
        // Selecting PDF text copies nothing by itself: "Kopieren" above the selection or Ctrl+C does.
        if self.finish_pdf_text(x, y).is_some() {
            return false;
        }
        if let Some(table) = self.inline_table.as_mut()
            && std::mem::take(&mut table.grab)
        {
            return false;
        }
        if self.finish_sel_rotate(x, y)
            || self.finish_part_button(x, y)
            || self.finish_image_grip(s.src, x, y)
            || self.finish_sel_scale(x, y)
            || self.finish_rect_select(s.pos, x, y)
        {
            return false;
        }
        if self.finish_object_touch(s.src, s.pos, x, y) {
            return false;
        }
        if self.drag_sel.is_some() {
            self.finish_selection_drag(x, y);
            return false;
        }
        if self.study.drag.is_some() {
            self.finish_cover(s.pos, x as f64, y as f64);
            return false;
        }
        if let Some(tap) = self.study.nav_tap.take()
            && cx.rect.contains(s.pos)
            && tap.released(s.pos)
        {
            self.study_tap(x as f64, y as f64);
        }
        self.wet_mesh.clear();
        self.wet_layer.reset();
        self.marker_layer.reset();
        let clock_ms = self.prediction_clock_ms(s);
        if let Some(pr) = &mut self.predictor {
            pr.end_stroke_at(clock_ms);
        }
        self.predict_origin = None;
        self.predict_time_ms = None;
        self.shape_hold.cancel();
        // A pen tap on a number of the selected coordinate system makes it a field (no pop-up).
        if self.live.is_some()
            && self.held_shapes.is_empty()
            && !self.hl()
            && cx.rect.contains(s.pos)
            && self
                .tip_gestures
                .is_short_tap(cx.tip_time, s.pos.x as f64, s.pos.y as f64)
            && self.open_tick_edit(x as f64, y as f64)
        {
            self.tip_gestures.cancel();
            self.live = None;
            self.ruler_edge = None;
            self.cancel_shape_hold();
            return false;
        }
        // A pen tap on a signal (or on the axes of a coordinate system) selects it instead of leaving a dot, so its
        // handles show (user wish 2026-12-14).
        if self.live.is_some()
            && self.held_shapes.is_empty()
            && !self.hl()
            && !self.read_only
            && cx.rect.contains(s.pos)
            && self
                .tip_gestures
                .is_short_tap(cx.tip_time, s.pos.x as f64, s.pos.y as f64)
            && let Some(id) = self.signal_tap_target(x as f64, y as f64)
        {
            self.tip_gestures.cancel();
            self.sel = vec![id];
            self.sel_bar = None;
            self.live = None;
            self.ruler_edge = None;
            self.cancel_shape_hold();
            self.selection_scene = None;
            return false;
        }
        if s.src == Source::Stift
            && self.live.is_some()
            && self.held_shapes.is_empty()
            && !self.sel.is_empty()
            && cx.rect.contains(s.pos)
            && self
                .tip_gestures
                .is_short_tap(cx.tip_time, s.pos.x as f64, s.pos.y as f64)
        {
            // The tap only deselects, but it still counts as the first tap of a double tap: cancelling the sequence
            // here made the double tap (tool switch) fail whenever something was selected.
            let tip_result = self.tip_gestures.release(
                cx.tip_time,
                s.pos.x as f64,
                s.pos.y as f64,
                self.double_tip,
                self.triple_tip,
            );
            self.sel.clear();
            self.sel_bar = None;
            self.live = None;
            self.ruler_edge = None;
            self.cancel_shape_hold();
            self.tip_command(tip_result);
            return false;
        }
        let tip_result = self.tip_gestures.release(
            cx.tip_time,
            s.pos.x as f64,
            s.pos.y as f64,
            self.double_tip,
            self.triple_tip,
        );
        if self.tip_command(tip_result) {
            return false;
        }
        self.finish_erase();
        self.ruler_drag = None;
        self.ruler_edge = None;
        if let Some(tap) = self.text_tap.take() {
            if tap.released(s.pos)
                && cx.rect.contains(s.pos)
                && (cx.on_page(x, y) || self.text_box_at(x as f64, y as f64))
            {
                match tip_result {
                    // A double tap switches the text tool off again: open the box only after the waiting time,
                    // otherwise it catches the second tap.
                    TapResult::Pending { deadline_ms }
                        if self.double_tip && self.tap_action == "TEXT" =>
                    {
                        self.pending_text = Some((x as f64, y as f64, deadline_ms));
                    }
                    _ => self.open_text(x as f64, y as f64),
                }
            }
        }
        let before_shape = self.elements().len();
        self.finish_shape(x as f64, y as f64);
        if self.elements().len() > before_shape && self.after_sketch(cx.tip_time) {
            ui.ctx().request_repaint();
        }
        if let Some(tap) = self.hand_tap.take() {
            let tapped = tap.released(s.pos) && cx.rect.contains(s.pos);
            if tapped && self.study.covering {
                // Tape tool: a finger tap beside the tapes lets go of the chosen one, like the pen's tap does (user
                // wish 2026-12-12); a tap on a tape already went to `start_cover`.
                self.study.selected = None;
            } else if tapped {
                if matches!(s.src, Source::Touch | Source::Stift) {
                    self.sel.clear();
                    self.sel_bar = None;
                }
                // A finger tap marks where pasted content lands, but not while reading a PDF (GitHub issue 2: "the
                // text cursor blinks after a tap"); there the menu of a long press pastes at the finger.
                if s.src == Source::Touch && !self.has_pdf_background() {
                    self.set_caret(x as f64, y as f64);
                }
                self.link_tap = Some((x, y));
            }
        }
        // Single page: a drag far enough past the end flips the page, and then nothing carries on.
        let flipped = self.pan_from.is_some() && !self.scroll_mode() && self.finish_flip();
        // Finger swipe: momentum in every view (on a single page only up to its limits, `coast_within_page`), but
        // only if the swipe moved the view: dragging a selected shape leaves the page where it is.
        let panned = self
            .touch_down_view
            .is_none_or(|(page, offset, _)| page != self.page || offset != self.offset);
        if self.pan_from.is_some() && s.src == Source::Touch && !flipped && panned {
            self.fling = self
                .fling_tracker
                .release(super::scroll::sample_time_ms(ui, s));
            if self.fling.is_some() {
                ui.ctx().request_repaint();
            }
        }
        self.fling_tracker.clear();
        self.erasing = false;
        self.erase_reach.clear();
        self.pan_from = None;
        self.laser_up(ui.input(|i| i.time));
        if let Some(poly) = self.lasso.take() {
            self.finish_lasso(&poly, cx.view.zoom);
        }
        if let Some(l) = self.live.take() {
            let before = self.elements().len();
            if self.held_shapes.is_empty() {
                self.finish_live_stroke(l, tip_result);
            } else {
                self.adjust_held_shapes(x as f64, y as f64);
                self.commit_held_shapes(l, cx.tip_time);
            }
            if self.angle_confirmation.is_some()
                || (self.elements().len() > before && self.after_sketch(cx.tip_time))
            {
                ui.ctx().request_repaint();
            }
        }
        true
    }

    /// Lasso finished: barely moved = tap (one element), otherwise select everything inside the outline.
    fn finish_lasso(&mut self, poly: &[f64], zoom: f32) {
        let (l, r, t, b) = poly
            .as_chunks::<2>()
            .0
            .iter()
            .fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |a, q| {
                (a.0.min(q[0]), a.1.max(q[0]), a.2.min(q[1]), a.3.max(q[1]))
            });
        let tol = 6.0 / zoom as f64;
        let comments_visible = self.show_comments;
        let lasso = self.lasso_mode;
        // A finger does not select handwriting by tapping (user request, 2026-11-09), only the pen does.
        let finger = std::mem::take(&mut self.lasso_touch);
        let tapped = r - l < tol && b - t < tol;
        let tap_options = kritzel_core::selection::SelectionOptions {
            comments_visible,
            stroke_tolerance: tol,
            shape_tolerance: tol + 2.0,
            text_tolerance: tol,
            lasso,
            min_target: (if finger { 40.0 } else { 24.0 }) / zoom as f64,
        };
        self.sel = if tapped {
            let hit = self
                .chart_pick([poly[0], poly[1]], if finger { 18. } else { 10. })
                .or_else(|| {
                    self.query_scene()
                        .tap(poly[0], poly[1], tap_options)
                        .map(str::to_owned)
                });
            hit.filter(|id| {
                !finger
                    || !self
                        .elements()
                        .iter()
                        .any(|e| matches!(e, Element::Stroke(st) if st.id == *id))
            })
            .map(|id| vec![id])
            .unwrap_or_default()
        } else {
            self.query_scene()
                .lasso(
                    poly,
                    kritzel_core::selection::SelectionOptions {
                        comments_visible,
                        lasso,
                        ..Default::default()
                    },
                )
                .into_iter()
                .map(str::to_string)
                .collect()
        };
        // What the lasso selects (tool row): kinds switched off are left out.
        let ids = std::mem::take(&mut self.sel);
        self.sel = self.select_filter.keep(self.elements(), ids);
        // Study tape too (filter "Abdeckband", user wish 2026-12-12); a tap takes a tape only where it hits no ink.
        if self.select_tape && (!tapped || self.sel.is_empty()) {
            let tapes = self.covers_in_lasso(poly, tapped.then_some(tol));
            self.sel.extend(tapes);
        }
        // Nothing of its own page: ink that runs over from another page (`editor_overflow`). A finger tap selects no
        // handwriting, so it does not look there.
        if self.sel.is_empty()
            && self.multi_view()
            && !(tapped && finger)
            && self.lasso_overflow(poly, tapped.then_some(tap_options))
        {
            return;
        }
        // Its own ink and ink running over from other pages: that ink joins this page and the selection.
        if !self.sel.is_empty() && !tapped && self.multi_view() {
            let taken = self.lasso_take_over(poly);
            self.sel.extend(taken);
        }
        self.grow_selection();
        self.pinch_selection.clone_from(&self.sel);
    }

    /// Stroke finished: remaining point of the smoother, post-smoothing, commit as an element.
    pub(super) fn finish_live_stroke(
        &mut self,
        mut l: Vec<f64>,
        tip_result: kritzel_core::tip_gestures::TapResult,
    ) {
        if let Some(point) = self.smoother.finish() {
            l.extend_from_slice(&point);
        }
        let dash = crate::ink::dash_kind((!self.hl()).then_some(self.pen_dash));
        // Arc length sets the pattern phase. Moving the path only on lift-off shifts previously drawn gaps and dots.
        if dash == 0 {
            let _ = kritzel_core::stroke_tools::post_smooth(&mut l, self.smoothing);
        }
        if l.len() == 3 {
            l.extend_from_within(0..3);
        }
        self.next_id += 1;
        let mut el = Element::Stroke(kritzel_core::model::Stroke {
            id: format!("s{}-{}", now_ms(), self.next_id),
            pen: self.pen_name().into(),
            c: self.color() as i32 as i64,
            w: self.width(),
            p: l,
            d: (dash != 0).then_some(self.pen_dash),
            extra: Default::default(),
        });
        // Scribble-to-erase (GitHub #2(3)): a tight zigzag over existing ink/shapes erases them in one undo step
        // and offers the "Handschrift behalten" chip to restore the stroke if triggered unintentionally.
        if let Element::Stroke(stroke) = &el
            && self.scribble_erase
            && !self.no_wire
            && !self.hl()
            && !matches!(
                tip_result,
                kritzel_core::tip_gestures::TapResult::Pending { .. }
            )
        {
            let hit = kritzel_core::scribble_erase::targets_with(
                &stroke.p,
                self.elements(),
                self.erase_filter,
                self.scribble_erase_turns,
            );
            if !hit.is_empty() {
                // A fill often crosses its own boundary. Resolve enclosed
                // chart faces before letting a scratch-out delete the curve.
                // So does the second stroke of a hatching over the first one.
                let of_chart = |e: &Element| matches!(e, Element::Shape(s) if s.k == kritzel_core::signal::KIND || s.extra.contains_key("area"));
                let begun =
                    (hit.iter()).all(|&i| self.elements()[i].id().is_some_and(|id| self.waits(id)));
                if (begun || hit.iter().any(|&i| of_chart(&self.elements()[i])))
                    && self.try_chart_fill_before_erase(&el, stroke, begun)
                {
                    return;
                }
                self.snapshot();
                let els = self.elements_mut();
                for idx in hit.into_iter().rev() {
                    els.remove(idx);
                }
                kritzel_core::signal_region::prune_areas(els);
                self.invalidate_shapes();
                if let Element::Stroke(stroke) = el {
                    self.offer_ink(stroke.p);
                }
                return;
            }
        }
        if let Element::Stroke(stroke) = &mut el
            && self.hl()
            && self.marker_merge
        {
            kritzel_core::marker::set_merge(&mut stroke.extra, true);
        }
        if self.no_wire {
            // "Keep handwriting" also bypasses signal, marker and formula recognition.
            self.finish_tip_ink(el, tip_result);
            return;
        }
        if self.schematic_mode
            && !self.hl()
            && !matches!(
                tip_result,
                kritzel_core::tip_gestures::TapResult::Pending { .. }
            )
            && self.try_wire(&el)
        {
            return;
        }
        if !matches!(
            tip_result,
            kritzel_core::tip_gestures::TapResult::Pending { .. }
        ) && self.try_mark_pdf_text(&el)
        {
            return;
        }
        // Drawn into a coordinate system: a signal (Dirac, rectangle, sine …) when it is clearly one.
        if !matches!(
            tip_result,
            kritzel_core::tip_gestures::TapResult::Pending { .. }
        ) && self.try_signal(&el)
        {
            return;
        }
        if !matches!(
            tip_result,
            kritzel_core::tip_gestures::TapResult::Pending { .. }
        ) && self.try_math(&el)
        {
            return;
        }
        // A name written at a chart's arrow tip: the chart's own name steps aside.
        if !matches!(
            tip_result,
            kritzel_core::tip_gestures::TapResult::Pending { .. }
        ) && self.try_tip_name(&el)
        {
            return;
        }
        self.wait_for_more(&el);
        self.finish_tip_ink(el, tip_result);
    }
}
