//! Continuous view ("Seiten im Heft: Scrollen" / pages in notebook: scroll), like the legacy web app.
//! Rules in `kritzel_core::scroll_view`; here the binding:
//!
//! - `offset` stays the origin of the **current** page (like `ox`/`oy` of the web app). Pen, lasso, text,
//!   eraser etc. therefore work unchanged on exactly one page. Ink that runs over onto a neighbouring page stays on
//!   its own page; eraser and lasso reach it from the page it lies over (`editor_overflow`).
//! - All pages in the window are drawn; shapes are additionally kept ready for one window height above and below
//!   (no gaps when zooming out).
//! - The current page follows scrolling: the page under the hovering pointer, otherwise the one in the window center.
//!   Never during a stroke, a selection, an open text box etc. A press on another page makes it current first and
//!   does not draw yet.
//! - Momentum after a finger swipe.
//!
//! Undo applies per page as when flipping (a page switch clears the stack), like in the web app.

use super::*;
use kritzel_core::scroll_view::{DocLayout, GAP, clamp_axis};

/// Where the view goes after a page switch.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Align {
    /// The screen stays put (following while scrolling).
    Keep,
    /// Zoom stays, page start at the top of the window (jump via page bar, page down …).
    Top,
}

impl Editor {
    /// Continuous scrolling: setting on, more than one page, not an endless page.
    pub(super) fn scroll_mode(&self) -> bool {
        let pages = &self.file.meta.pages;
        self.scroll_pages && pages.len() > 1 && self.can_add_paper_pages()
    }

    /// Flip or scroll, for both halves: the general switch also ends a different choice for the half alongside.
    pub(super) fn set_scroll_pages(&mut self, scroll: bool) {
        self.scroll_pages = scroll;
        self.split.view.scroll = None;
        if let Some(right) = &mut self.split.editor {
            right.scroll_pages = scroll;
        }
    }

    /// Toggling possible (for the button): more than one page, not an endless page.
    pub(super) fn scroll_possible(&self) -> bool {
        let pages = &self.file.meta.pages;
        pages.len() > 1 && self.can_add_paper_pages()
    }

    pub(super) fn doc_layout(&self) -> DocLayout {
        let sizes: Vec<(f64, f64)> = self.file.meta.pages.iter().map(|p| (p.w, p.h)).collect();
        // Comment pages beside their page (`editor_comment_page`).
        DocLayout::with_parents(&sizes, &self.attach_info().parents)
    }

    /// Origin of the whole notebook (relative to the canvas), from the origin of the current page.
    fn doc_origin(&self, lay: &DocLayout) -> Vec2 {
        let (lx, ly) = lay.origin(self.page);
        self.offset - vec2(lx as f32, ly as f32) * self.zoom
    }

    fn set_doc_origin(&mut self, lay: &DocLayout, v: Vec2) {
        let (lx, ly) = lay.origin(self.page);
        self.offset = v + vec2(lx as f32, ly as f32) * self.zoom;
    }

    /// Keep the whole notebook in the window (margin 24; if it fits: centered).
    pub(super) fn scroll_clamp(&mut self, rect: Rect) {
        let lay = self.doc_layout();
        let v = self.doc_origin(&lay);
        let z = self.zoom as f64;
        // With margin comments, the space beside the pages (left and right) belongs to the notebook.
        // Floating bars on the left: computation uses the free part next to them, but the page may run underneath.
        let free = rect.width() - self.inset_left - self.inset_right;
        let (left, right) = self.margin_reserves(free);
        let clamped = vec2(
            clamp_axis(
                (v.x - self.inset_left - left) as f64,
                free as f64,
                lay.w * z + (left + right) as f64,
            ) as f32
                + self.inset_left
                + left,
            clamp_axis(
                v.y as f64,
                (rect.height() - self.inset_bottom) as f64,
                lay.h * z,
            ) as f32,
        );
        if clamped != v {
            self.set_doc_origin(&lay, clamped);
        }
    }

    /// May the current page change right now? Not in the middle of an edit.
    fn may_follow(&self) -> bool {
        // Not `drawing()`: that also counts panning; while panning, the page follows as in the web app.
        self.live.is_none()
            && !self.erasing
            && self.lasso.is_none()
            && self.sel.is_empty()
            && self.drag_sel.is_none()
            && self.text_edit.is_none()
            && self.text_tap.is_none()
            // A page switch saves and closes the open comment: the pointer over the comment window
            // (or while dragging a marker) would otherwise quickly be over another page.
            && self.comment.is_none()
            && self.comment_drag.is_none()
            // A PDF text selection belongs to its page (user report 2026-11-23: hovering over another page
            // cleared it).
            && !self.has_pdf_text_selection()
            && self.shape_draft.is_none()
            && self.study.drag.is_none()
            // A chosen tape belongs to its page too (user report 2026-12-12: the pen on its way to the tape bar
            // passed over the page above and the tape lost its selection, so its color could not be changed).
            && self.study.selected.is_none()
            // An open right-click menu belongs to the page it was opened on (user report 2026-12-14: a menu reaching
            // over the next page closed as soon as the pointer moved into its lower part to pick an entry).
            && self.pointer.menu.is_none()
            && self.object_context.is_none()
            && self.object_touch.is_none()
            && self.shape_touch.is_none()
            && self.ruler_drag.is_none()
            && self.pending_dot.is_none()
    }

    /// Page at a screen position (canvas `rect`).
    pub(super) fn page_at_screen(&self, rect: Rect, pos: Pos2) -> usize {
        if !self.scroll_mode() {
            // Flipping: the pages of the current row (comment pages beside it).
            return self.row_page_at(rect, pos);
        }
        let lay = self.doc_layout();
        let v = self.doc_origin(&lay);
        let x = ((pos.x - rect.min.x - v.x) / self.zoom) as f64;
        let y = ((pos.y - rect.min.y - v.y) / self.zoom) as f64;
        lay.page_at_point(x, y)
    }

    /// Let the current page follow scrolling: the page under the hovering pointer, otherwise the window center.
    /// Only if the view or the hovering pointer changed (like the web app, which follows while scrolling and
    /// hovering); otherwise a press on another page would jump back in the next frame.
    pub(super) fn follow_scroll(&mut self, rect: Rect, hover: Option<Pos2>) {
        // Only remember the state once following is allowed: during a pan or stroke the
        // change stays pending and is caught up afterwards.
        if !self.may_follow() {
            return;
        }
        let lay = self.doc_layout();
        let now = (self.doc_origin(&lay), self.zoom, hover);
        if self.follow_seen == Some(now) {
            return;
        }
        self.follow_seen = Some(now);
        let at = hover.filter(|p| rect.contains(*p)).unwrap_or(rect.center());
        let i = self.page_at_screen(rect, at);
        if i != self.page {
            self.go_aligned(i, Align::Keep);
        }
    }

    /// Whether page `index` can be seen now: the current page or one beside it (comment pages), in the continuous view
    /// every page with a good part of it in the window.
    pub(super) fn page_shown(&self, index: usize) -> bool {
        if index == self.page {
            return true;
        }
        if !self.scroll_mode() {
            return self.row_of(self.page).contains(&index);
        }
        let (Some(rect), Some(page)) = (self.canvas_rect, self.file.meta.pages.get(index)) else {
            return false;
        };
        let lay = self.doc_layout();
        let (lx, ly) = lay.origin(index);
        let min = rect.min + self.doc_origin(&lay) + vec2(lx as f32, ly as f32) * self.zoom;
        let shown = Rect::from_min_size(min, vec2(page.w as f32, page.h as f32) * self.zoom);
        let seen = shown.intersect(rect);
        seen.is_positive() && seen.height() >= 0.3 * shown.height().min(rect.height())
    }

    /// Page switch in the continuous view (otherwise like `go`).
    pub(super) fn go_aligned(&mut self, i: usize, align: Align) {
        // Flipping within a row (a page and its comment pages): the view stays, only the current page changes.
        let in_row = !self.scroll_mode() && i != self.page && self.row_of(self.page).contains(&i);
        if in_row && !self.fit_pending {
            let left = |ed: &Self| {
                ed.row_offsets()
                    .into_iter()
                    .find(|(j, _)| *j == i)
                    .map_or(0.0, |(_, x)| x)
            };
            let dx = left(self);
            let (pan, tap) = (self.pan_from, self.hand_tap.take());
            let cache = std::mem::take(&mut self.cache);
            let (offset, zoom) = (self.offset, self.zoom);
            self.go(i);
            (self.fit_pending, self.offset, self.zoom) =
                (false, offset + vec2(dx * zoom, 0.0), zoom);
            (self.pan_from, self.hand_tap) = (pan, tap);
            self.cache = cache;
            return;
        }
        if !self.scroll_mode() || self.fit_pending {
            self.go(i);
            return;
        }
        let lay = self.doc_layout();
        let v = self.doc_origin(&lay);
        // When following, a pan with the hand/finger keeps going, and the finished shapes stay valid
        // (only the current page changes); `go` would otherwise reset both.
        let (pan, tap) = (self.pan_from, self.hand_tap.take());
        let study_tap = self.study.nav_tap.take();
        let cache = (align == Align::Keep).then(|| std::mem::take(&mut self.cache));
        self.go(i);
        self.fit_pending = false;
        if align == Align::Keep {
            (self.pan_from, self.hand_tap) = (pan, tap);
            self.study.nav_tap = study_tap;
        }
        if let Some(cache) = cache {
            self.cache = cache;
        }
        let v = match align {
            Align::Keep => v,
            Align::Top => {
                let (_, ly) = lay.origin(self.page);
                vec2(v.x, GAP as f32 - ly as f32 * self.zoom)
            }
        };
        self.set_doc_origin(&lay, v);
        if let Some(rect) = self.canvas_rect {
            self.scroll_clamp(rect);
        }
        // The new state counts as seen: otherwise the view would jump back to the page in the window center in the next
        // frame (e.g. after a press on another page).
        let hover = self.follow_seen.and_then(|(_, _, h)| h);
        self.follow_seen = Some((self.doc_origin(&lay), self.zoom, hover));
    }

    /// After fitting (open, "Seite einpassen" / fit page): same zoom as when flipping, notebook centered horizontally.
    pub(super) fn scroll_after_fit(&mut self, rect: Rect) {
        let lay = self.doc_layout();
        let (_, ly) = lay.origin(self.page);
        let free = rect.width() - self.inset_left - self.inset_right;
        let x = if lay.w as f32 * self.zoom <= free {
            self.inset_left + (free - lay.w as f32 * self.zoom) / 2.0
        } else {
            // Wider than the window (rows with comment pages): the current row from its left edge.
            let (row_x, ..) = lay.row_rect(self.page).unwrap_or_default();
            let (left, _) = self.margin_reserves(free);
            self.inset_left + 16.0 + left - row_x as f32 * self.zoom
        };
        let y = self.offset.y - ly as f32 * self.zoom;
        self.set_doc_origin(&lay, vec2(x, y));
        self.scroll_clamp(rect);
    }

    /// Pages that are drawn: index and view (origin of the page). Flipping: only the current one.
    /// `extra` extends the area (screen points) beyond the window.
    pub(super) fn drawn_pages(&self, rect: Rect, view: View, extra: f32) -> Vec<(usize, View)> {
        if !self.scroll_mode() {
            // Flipping: the current page and its row's comment pages beside it.
            return self
                .row_offsets()
                .into_iter()
                .map(|(j, x)| {
                    (
                        j,
                        View {
                            origin: view.origin + vec2(x * view.zoom, 0.0),
                            zoom: view.zoom,
                        },
                    )
                })
                .collect();
        }
        let lay = self.doc_layout();
        let (cx, cy) = lay.origin(self.page);
        let area = rect.expand2(vec2(0.0, extra));
        (0..lay.origins.len())
            .filter_map(|j| {
                let (x, y) = lay.origin(j);
                let (w, h) = lay.sizes[j];
                let origin = view.origin + vec2((x - cx) as f32, (y - cy) as f32) * view.zoom;
                let page_rect = Rect::from_min_size(origin, vec2(w as f32, h as f32) * view.zoom);
                area.intersects(page_rect).then_some((
                    j,
                    View {
                        origin,
                        zoom: view.zoom,
                    },
                ))
            })
            .collect()
    }

    /// Momentum after a finger or touchpad swipe: let it run one step further (once per frame, in every view).
    pub(super) fn fling_step(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(mut fling) = self.fling else { return };
        let dt = ctx.input(|i| i.stable_dt) as f64;
        let single_page = !self.scroll_mode() && self.page_ref().endless != Some(true);
        if single_page {
            self.ease_into_page_bounds(rect, &mut fling);
        }
        let want = fling.step(dt);
        let step = vec2(
            if self.lock_sideways {
                0.0
            } else {
                want.0 as f32
            },
            want.1 as f32,
        );
        let moved = if self.scroll_mode() {
            let lay = self.doc_layout();
            let before = self.doc_origin(&lay);
            self.offset += step;
            self.scroll_clamp(rect);
            let after = self.doc_origin(&lay);
            self.follow_scroll(rect, None);
            after - before
        } else if self.page_ref().endless == Some(true) {
            // Endless canvas: its edges hold the momentum like a swipe (`pan_view`).
            let before = self.offset;
            self.pan_view(step);
            self.offset - before
        } else {
            self.coast_within_page(rect, step)
        };
        let moved = (moved.x as f64, moved.y as f64);
        // Touchpad momentum that started while the fingers may still move: their next steps make up for it.
        let now_ms = ctx.input(|i| i.time) * 1000.0;
        self.touchpad.coasted(now_ms, moved.0, moved.1);
        self.fling = fling.after_step(dt, want, moved).then_some(fling);
        if self.fling.is_some() {
            ctx.request_repaint();
        }
    }

    /// Single page: where momentum may take the page, per axis as offsets `(lo, hi)`. A page larger than the window
    /// coasts up to its edges, so the momentum stops at the end of the page and never turns it (user decision
    /// 2026-12-15: a new drag past the end turns it). A smaller page (zoomed out) may coast as far as it can be
    /// dragged, as long as part of it stays in view (`keep_page_in_view`; user report 2026-12-15: zoomed out, sideways
    /// momentum stopped dead).
    fn coast_bounds(&self, rect: Rect) -> [(f32, f32); 2] {
        let size = vec2(self.page_ref().w as f32, self.page_ref().h as f32) * self.zoom;
        let axis = |view: f32, content: f32| {
            if content > view {
                (view - content, 0.0)
            } else {
                let keep = content.min(view * 0.3);
                (keep - content, view - keep)
            }
        };
        [axis(rect.width(), size.x), axis(rect.height(), size.y)]
    }

    /// Single page: brakes the momentum early enough that it rolls into the limit of [`Self::coast_bounds`] instead
    /// of hitting it at full speed (user report 2026-12-15: it stopped suddenly at the end of the page). A momentum
    /// with speed `v` still covers `v · FLING_DECAY_S`; the speed is capped so that this ends just past the limit.
    fn ease_into_page_bounds(&self, rect: Rect, fling: &mut kritzel_core::scroll_view::Fling) {
        use kritzel_core::scroll_view::{FLING_DECAY_S, FLING_STOP};
        let bounds = self.coast_bounds(rect);
        let ease = |v: &mut f64, at: f32, (lo, hi): (f32, f32)| {
            let room = f64::from(if *v > 0.0 { hi - at } else { at - lo }).max(0.0);
            // A little past the limit, so the page arrives at it with a speed too small to notice the stop.
            let most = (room + FLING_STOP * FLING_DECAY_S) / FLING_DECAY_S;
            if v.abs() > most {
                *v = most.copysign(*v);
            }
        };
        ease(&mut fling.vx, self.offset.x, bounds[0]);
        ease(&mut fling.vy, self.offset.y, bounds[1]);
    }

    /// Single page: moves the page by the momentum's `step`, at most to the limits of [`Self::coast_bounds`] and
    /// never past them. Returns the movement.
    fn coast_within_page(&mut self, rect: Rect, step: Vec2) -> Vec2 {
        let bounds = self.coast_bounds(rect);
        let before = self.offset;
        let axis = |at: f32, by: f32, (lo, hi): (f32, f32)| {
            if by > 0.0 {
                if at >= hi { at } else { (at + by).min(hi) }
            } else if at <= lo {
                at
            } else {
                (at + by).max(lo)
            }
        };
        self.offset = vec2(
            axis(before.x, step.x, bounds[0]),
            axis(before.y, step.y, bounds[1]),
        );
        self.offset - before
    }
}

/// Time of a pen point in ms for momentum; without device time, the frame time.
pub(super) fn sample_time_ms(ui: &Ui, s: &crate::pen::Sample) -> f64 {
    s.time_ms.unwrap_or_else(|| ui.input(|i| i.time) * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_pages, frame_at, frame_with, pen, touch};
    use super::*;
    use crate::pen::Phase;

    fn frame(ed: &mut Editor, ctx: &egui::Context, samples: Vec<crate::pen::Sample>) {
        frame_with(ed, ctx, vec![], samples);
    }

    /// Drag with the finger (only the pen draws) by `dy` screen points, slowly (no momentum).
    fn drag(ed: &mut Editor, ctx: &egui::Context, dy: f32) {
        let a = egui::pos2(400.0, 300.0);
        frame(ed, ctx, vec![touch(Phase::Down, a, 0.0)]);
        let steps = 20;
        for k in 1..=steps {
            let p = a + vec2(0.0, dy * k as f32 / steps as f32);
            frame(ed, ctx, vec![touch(Phase::Move, p, k as f64 * 100.0)]);
        }
        frame(ed, ctx, vec![touch(Phase::Up, a + vec2(0.0, dy), 5000.0)]);
        frame(ed, ctx, vec![]);
    }

    /// Single page view (flipping), fitted to the width: the 600 × 800 page is taller than the window.
    fn single_page(pages: usize) -> (Editor, egui::Context) {
        let mut ed = editor_pages(pages, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        assert!(!ed.scroll_mode());
        (ed, ctx)
    }

    fn wheel_step(lines: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Offset at which the end of the current page lines up with the end of the canvas.
    fn page_end(ed: &Editor) -> f32 {
        ed.canvas_rect.unwrap().height() - ed.page_ref().h as f32 * ed.zoom
    }

    /// User decision 2026-12-15: every view scrolls the same smooth way. On a single page, touchpad steps move at
    /// once and carry on after the lift, but the momentum stops at the end of the page instead of turning it.
    #[test]
    fn a_touchpad_swipe_on_a_single_page_carries_on_and_stops_at_its_end() {
        let (mut ed, ctx) = single_page(3);
        let at = ed.canvas_rect.unwrap().center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        let mut t = 1008;
        for _ in 0..12 {
            let before = ed.offset.y;
            frame_at(&mut ed, &ctx, Some(t), vec![wheel_step(-0.5)], vec![]);
            assert!(
                (ed.offset.y - before + 20.0).abs() < 0.01,
                "at once, not smoothed"
            );
            t += 8;
        }
        assert!(ed.wheel_glide.is_none());
        for _ in 0..250 {
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
            t += 8;
        }
        assert_eq!(ed.page, 0, "momentum never turns the page");
        assert_eq!(ed.flip_over, 0.0);
        assert!(
            (ed.offset.y - page_end(&ed)).abs() < 0.01,
            "stops at the end of the page"
        );
        assert!(ed.fling.is_none());
    }

    /// Scroll trace 2026-12-15: Windows sends its own momentum as one large message about 250 ms after a fast swipe.
    /// On a single page it jumped the view and, pushing past the end, could turn the page by itself.
    #[test]
    fn windows_momentum_message_neither_jumps_nor_turns_a_single_page() {
        let (mut ed, ctx) = single_page(3);
        let at = ed.canvas_rect.unwrap().center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        let mut t = 1008;
        for _ in 0..12 {
            frame_at(&mut ed, &ctx, Some(t), vec![wheel_step(-0.5)], vec![]);
            t += 8;
        }
        let last = t - 8;
        while t < last + 250 {
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
            t += 8;
        }
        let before = ed.offset.y;
        // About 2300 points in one message.
        frame_at(&mut ed, &ctx, Some(t), vec![wheel_step(-57.5)], vec![]);
        assert!(
            (ed.offset.y - before).abs() < 100.0,
            "no jump: {}",
            ed.offset.y - before
        );
        for _ in 0..250 {
            t += 8;
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        }
        assert_eq!(ed.page, 0, "the page is not turned");
        assert_eq!(ed.flip_over, 0.0);
    }

    #[test]
    fn a_finger_swipe_on_a_single_page_carries_on_and_a_drag_past_its_end_turns_it() {
        let (mut ed, ctx) = single_page(3);
        let a = ed.canvas_rect.unwrap().center();
        let start = ed.offset.y;
        // A quick swipe up by 150 points: the page carries on after the finger lifts.
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![],
            vec![touch(Phase::Down, a, 1000.0)],
        );
        let mut t = 1008;
        for k in 1..=5 {
            let p = a - vec2(0.0, 30.0 * k as f32);
            frame_at(
                &mut ed,
                &ctx,
                Some(t),
                vec![],
                vec![touch(Phase::Move, p, t as f64)],
            );
            t += 8;
        }
        let up = a - vec2(0.0, 150.0);
        frame_at(
            &mut ed,
            &ctx,
            Some(t),
            vec![],
            vec![touch(Phase::Up, up, t as f64)],
        );
        assert!(
            ed.fling.is_some(),
            "momentum after a finger swipe on a single page"
        );
        for _ in 0..250 {
            t += 8;
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        }
        assert!(start - ed.offset.y > 200.0, "carried on past the swipe");
        assert_eq!(ed.page, 0);
        assert!(
            (ed.offset.y - page_end(&ed)).abs() < 0.01,
            "stops at the end of the page"
        );
        // A new, slow drag past the end turns the page, and nothing carries on onto the next one.
        t += 500;
        frame_at(
            &mut ed,
            &ctx,
            Some(t),
            vec![],
            vec![touch(Phase::Down, a, t as f64)],
        );
        for k in 1..=20 {
            t += 40;
            let p = a - vec2(0.0, 10.0 * k as f32);
            frame_at(
                &mut ed,
                &ctx,
                Some(t),
                vec![],
                vec![touch(Phase::Move, p, t as f64)],
            );
        }
        t += 40;
        let end = a - vec2(0.0, 200.0);
        frame_at(
            &mut ed,
            &ctx,
            Some(t),
            vec![],
            vec![touch(Phase::Up, end, t as f64)],
        );
        assert_eq!(ed.page, 1, "a drag past the end turns the page");
        assert!(ed.fling.is_none(), "no momentum onto the next page");
    }

    /// Slow finger drag by `dy` points from the canvas centre, released at the end (no momentum).
    fn slow_drag(ed: &mut Editor, ctx: &egui::Context, t: &mut u64, d: Vec2) {
        let a = ed.canvas_rect.unwrap().center();
        frame_at(
            ed,
            ctx,
            Some(*t),
            vec![],
            vec![touch(Phase::Down, a, *t as f64)],
        );
        for k in 1..=20 {
            *t += 40;
            let p = a + d * (k as f32 / 20.0);
            frame_at(
                ed,
                ctx,
                Some(*t),
                vec![],
                vec![touch(Phase::Move, p, *t as f64)],
            );
        }
        *t += 40;
        frame_at(
            ed,
            ctx,
            Some(*t),
            vec![],
            vec![touch(Phase::Up, a + d, *t as f64)],
        );
        *t += 500;
    }

    /// User report 2026-12-15: turning the page by scrolling past its end re-fitted the view, so everything resized.
    /// The next page keeps the zoom and the sideways position; back, the previous page shows its end.
    #[test]
    fn turning_a_single_page_keeps_the_zoom() {
        let (mut ed, ctx) = single_page(3);
        let rect = ed.canvas_rect.unwrap();
        ed.zoom = 2.0;
        ed.offset = vec2(-150.0, page_end(&ed));
        let x = ed.offset.x;
        let mut t = 1000;
        slow_drag(&mut ed, &ctx, &mut t, vec2(0.0, -200.0));
        frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        assert_eq!(ed.page, 1);
        assert_eq!(ed.zoom, 2.0, "no fit to the page");
        assert_eq!(ed.offset.x, x, "same sideways position");
        assert_eq!(
            ed.offset.y,
            super::super::PAGE_TOP_MARGIN,
            "starts at its top"
        );
        // Back: the previous page at the same zoom, showing its end.
        slow_drag(&mut ed, &ctx, &mut t, vec2(0.0, 200.0));
        frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        assert_eq!(ed.page, 0);
        assert_eq!(ed.zoom, 2.0);
        assert_eq!(
            ed.offset.y,
            rect.height() - 800.0 * 2.0 - 8.0,
            "shows its end"
        );
    }

    /// User report 2026-12-15: zoomed out on a single page, sideways momentum stopped dead (the page fits the window,
    /// so it had no room between its edges), and at a limit it stopped suddenly. It now coasts as far as the page may
    /// be dragged and rolls into that limit.
    #[test]
    fn zoomed_out_a_single_page_coasts_sideways_and_rolls_into_the_limit() {
        let (mut ed, ctx) = single_page(3);
        let rect = ed.canvas_rect.unwrap();
        ed.zoom = 0.3;
        ed.offset = vec2(rect.width() * 0.5, 100.0);
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(rect.center())],
            vec![],
        );
        let sideways = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(-0.5, 0.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        let mut t = 1008;
        for _ in 0..12 {
            frame_at(&mut ed, &ctx, Some(t), vec![sideways.clone()], vec![]);
            t += 8;
        }
        let lifted = ed.offset.x;
        let mut steps = Vec::new();
        for _ in 0..300 {
            let before = ed.offset.x;
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
            steps.push(before - ed.offset.x);
            t += 8;
        }
        assert!(
            lifted - ed.offset.x > 100.0,
            "carries on: {}",
            lifted - ed.offset.x
        );
        let limit = 0.0; // the whole page (180 points) stays in view: its left edge at the window's left edge
        assert!(
            (ed.offset.x - limit).abs() < 0.5,
            "ends at the limit: {}",
            ed.offset.x
        );
        let moving: Vec<f32> = steps.into_iter().filter(|s| *s > 0.0).collect();
        let last = moving[moving.len().saturating_sub(5)..]
            .iter()
            .cloned()
            .fold(0.0, f32::max);
        assert!(
            last < 1.0,
            "rolls in slowly, no sudden stop: {last} points in the last frames"
        );
        assert!(ed.fling.is_none());
    }

    /// User report 2026-12-15: on a single page the view could be dragged miles away from the page sideways.
    #[test]
    fn a_single_page_cannot_be_dragged_out_of_view() {
        let (mut ed, ctx) = single_page(3);
        let rect = ed.canvas_rect.unwrap();
        let mut t = 1000;
        for d in [vec2(5000.0, 0.0), vec2(-10000.0, 0.0), vec2(0.0, 5000.0)] {
            slow_drag(&mut ed, &ctx, &mut t, d);
            let page = Rect::from_min_size(rect.min + ed.offset, vec2(600.0, 800.0) * ed.zoom);
            let seen = page.intersect(rect);
            assert!(
                seen.width() >= (page.width().min(rect.width() * 0.3)) - 0.5
                    && seen.height() >= (page.height().min(rect.height() * 0.3)) - 0.5,
                "part of the page stays in view after {d:?}: {seen:?}"
            );
        }
        assert_eq!(
            ed.page, 0,
            "dragging sideways or up at the top does not turn it by itself"
        );
    }

    /// User wish 2026-12-15: a two-finger pan stopped dead when the fingers lifted; now it carries on like a swipe.
    #[test]
    fn a_two_finger_pan_carries_on_after_the_lift() {
        let (mut ed, ctx) = single_page(3);
        ed.stylus_only = true;
        ed.zoom = 2.0;
        ed.offset = vec2(-100.0, -300.0);
        let finger = |id: u64, phase: egui::TouchPhase, p: egui::Pos2| egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: p,
            force: None,
        };
        let (a, b) = (egui::pos2(350.0, 400.0), egui::pos2(450.0, 400.0));
        let mut t = 1000;
        frame_at(
            &mut ed,
            &ctx,
            Some(t),
            vec![
                finger(1, egui::TouchPhase::Start, a),
                finger(2, egui::TouchPhase::Start, b),
            ],
            vec![touch(Phase::Down, a, t as f64)],
        );
        let start = ed.offset.y;
        let mut up = 0.0;
        for _ in 0..8 {
            t += 16;
            up += 12.0;
            let d = vec2(0.0, -up);
            frame_at(
                &mut ed,
                &ctx,
                Some(t),
                vec![
                    finger(1, egui::TouchPhase::Move, a + d),
                    finger(2, egui::TouchPhase::Move, b + d),
                ],
                vec![touch(Phase::Move, a + d, t as f64)],
            );
        }
        let d = vec2(0.0, -up);
        t += 16;
        frame_at(
            &mut ed,
            &ctx,
            Some(t),
            vec![
                finger(1, egui::TouchPhase::End, a + d),
                finger(2, egui::TouchPhase::End, b + d),
            ],
            vec![touch(Phase::Up, a + d, t as f64)],
        );
        let panned = start - ed.offset.y;
        assert!(panned > 50.0, "the fingers moved the page: {panned}");
        for _ in 0..300 {
            t += 8;
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        }
        assert!(
            start - ed.offset.y > panned + 50.0,
            "carries on: {} after {panned}",
            start - ed.offset.y
        );
        assert!(ed.fling.is_none(), "comes to rest");
    }

    /// The endless canvas springs back from its top and left edge; it pulled back every frame while the touchpad
    /// still pushed, so the two fought. It now waits until the swipe is over.
    #[test]
    fn the_endless_edge_springs_back_only_after_the_touchpad_swipe() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.file.meta.pages[0].endless = Some(true);
        ed.endless_canvas_mode = kritzel_core::endless::CanvasMode::OneNote;
        let ctx = egui::Context::default();
        frame(&mut ed, &ctx, vec![]);
        let at = ed.canvas_rect.unwrap().center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        assert_eq!(ed.offset.y, 0.0, "at the top edge");
        let mut t = 1008;
        let mut last = 0.0;
        for _ in 0..12 {
            frame_at(&mut ed, &ctx, Some(t), vec![wheel_step(0.5)], vec![]);
            // Each step pushes further past the edge (with resistance); the spring does not pull back meanwhile.
            assert!(
                ed.offset.y > last,
                "pushes on: {} after {last}",
                ed.offset.y
            );
            last = ed.offset.y;
            t += 8;
        }
        for _ in 0..200 {
            t += 8;
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        }
        assert_eq!(ed.offset.y, 0.0, "springs back once the swipe is over");
    }

    #[test]
    fn a_touchpad_swipe_on_an_endless_canvas_carries_on() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.file.meta.pages[0].endless = Some(true);
        let ctx = egui::Context::default();
        frame(&mut ed, &ctx, vec![]);
        let at = ed.canvas_rect.unwrap().center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        let start = ed.offset.y;
        let mut t = 1008;
        for _ in 0..12 {
            frame_at(&mut ed, &ctx, Some(t), vec![wheel_step(-0.5)], vec![]);
            t += 8;
        }
        let swiped = start - ed.offset.y;
        assert!((swiped - 240.0).abs() < 0.01, "steps at once: {swiped}");
        for _ in 0..250 {
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
            t += 8;
        }
        assert!(
            start - ed.offset.y - swiped > 300.0,
            "momentum on the endless canvas"
        );
        assert!(ed.fling.is_none(), "comes to rest");
    }

    fn scrolling(pages: usize) -> (Editor, egui::Context) {
        let mut ed = editor_pages(pages, Tool::Pen("BALLPOINT"));
        ed.scroll_pages = true;
        let ctx = egui::Context::default();
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        (ed, ctx)
    }

    #[test]
    fn seitliches_wischen_bleibt_in_jedem_bild_innerhalb_der_grenzen() {
        let (mut ed, ctx) = scrolling(3);
        let rect = ed.canvas_rect.unwrap();
        let lay = ed.doc_layout();
        let content = lay.w as f32 * ed.zoom;
        let margin = kritzel_core::scroll_view::MARGIN as f32;
        let (lo, hi) = if content + 2.0 * margin <= rect.width() {
            let c = (rect.width() - content) / 2.0;
            (c, c)
        } else {
            (rect.width() - content - margin, margin)
        };
        let a = egui::pos2(400.0, 300.0);
        frame(&mut ed, &ctx, vec![touch(Phase::Down, a, 0.0)]);
        for k in 1..=12 {
            // Far to the left and right, much more than the allowed slack.
            let dx = if k % 2 == 0 { 260.0 } else { -260.0 };
            frame(
                &mut ed,
                &ctx,
                vec![touch(
                    Phase::Move,
                    a + vec2(dx, 3.0 * k as f32),
                    k as f64 * 40.0,
                )],
            );
            let x = ed.doc_origin(&lay).x;
            assert!(
                x >= lo - 0.01 && x <= hi + 0.01,
                "Bild {k}: {x} ausserhalb {lo}..{hi}"
            );
        }
        frame(&mut ed, &ctx, vec![touch(Phase::Up, a, 600.0)]);
    }

    #[test]
    fn standard_bleibt_blaettern_und_eine_seite_scrollt_nicht() {
        let ed = editor_pages(3, Tool::Pen("BALLPOINT"));
        assert!(!ed.scroll_mode(), "Standard: Blättern");
        let (ed, _) = scrolling(1);
        assert!(!ed.scroll_mode(), "eine Seite: wie bisher");
        assert!(!ed.scroll_possible());
    }

    #[test]
    fn fortlaufend_durch_mehrere_seiten_und_zurueck() {
        let (mut ed, ctx) = scrolling(3);
        assert!(ed.scroll_mode());
        assert_eq!(ed.page, 0);
        for _ in 0..6 {
            drag(&mut ed, &ctx, -400.0);
        }
        assert_eq!(ed.page, 2, "bis zur letzten Seite");
        for _ in 0..6 {
            drag(&mut ed, &ctx, 400.0);
        }
        assert_eq!(ed.page, 0, "und zurück");
        // Clamped: at the top at most the margin.
        let lay = ed.doc_layout();
        assert!(ed.doc_origin(&lay).y <= kritzel_core::scroll_view::MARGIN as f32 + 0.01);
    }

    /// Continuous view: the current page otherwise follows the hovering pointer. If another page lay under the
    /// comment window, merely moving the mouse over it closed the comment (a page switch saves it).
    #[test]
    fn offener_kommentar_bleibt_wenn_der_zeiger_ueber_eine_andere_seite_faehrt() {
        let (mut ed, ctx) = scrolling(3);
        ed.add_comment_at_center();
        assert!(ed.comment.is_some());
        let rect = ed.canvas_rect.unwrap();
        // View such that page 1 is at the top and page 2 in the middle.
        let lay = ed.doc_layout();
        let v = ed.doc_origin(&lay);
        let p1_bottom = (lay.origin(0).1 + lay.sizes[0].1) as f32 * ed.zoom;
        ed.set_doc_origin(&lay, vec2(v.x, rect.height() * 0.5 - p1_bottom));
        let (top, bottom) = (
            rect.center_top() + vec2(0.0, 30.0),
            rect.center_bottom() - vec2(0.0, 30.0),
        );
        assert_ne!(
            ed.page_at_screen(rect, top),
            ed.page_at_screen(rect, bottom)
        );
        for at in [top, bottom, top, rect.center()] {
            frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(at)], vec![]);
            assert!(
                ed.comment.is_some(),
                "Zeiger bei {at:?} schliesst den Kommentar"
            );
        }
        // Only after closing does the page follow the pointer again.
        ed.finish_open_comment().unwrap();
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(bottom)],
            vec![],
        );
        assert_eq!(ed.page, ed.page_at_screen(rect, bottom));
    }

    /// User report 2026-12-12: a tape chosen on the lower page lost its selection as soon as the pen passed over the
    /// page above on its way to the tape bar, so its color could not be changed.
    #[test]
    fn a_chosen_tape_keeps_its_page_while_the_pointer_passes_over_another() {
        let (mut ed, ctx) = scrolling(3);
        let rect = ed.canvas_rect.unwrap();
        let lay = ed.doc_layout();
        let v = ed.doc_origin(&lay);
        let p1_bottom = (lay.origin(0).1 + lay.sizes[0].1) as f32 * ed.zoom;
        ed.set_doc_origin(&lay, vec2(v.x, rect.height() * 0.5 - p1_bottom));
        let (top, bottom) = (
            rect.center_top() + vec2(0.0, 30.0),
            rect.center_bottom() - vec2(0.0, 60.0),
        );
        let (upper, lower) = (
            ed.page_at_screen(rect, top),
            ed.page_at_screen(rect, bottom),
        );
        assert_ne!(upper, lower);
        ed.toggle_cover_tool();
        frame(
            &mut ed,
            &ctx,
            vec![
                pen(Phase::Down, bottom - vec2(60.0, 20.0)),
                pen(Phase::Move, bottom + vec2(60.0, 20.0)),
                pen(Phase::Up, bottom + vec2(60.0, 20.0)),
            ],
        );
        assert_eq!(ed.page, lower);
        assert!(ed.study.selected.is_some(), "the new tape is chosen");
        for at in [top, rect.center(), top] {
            frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(at)], vec![]);
            assert_eq!(ed.page, lower, "pointer at {at:?}");
            assert!(ed.study.selected.is_some(), "pointer at {at:?}");
        }
        // Once the tape is let go, the page follows the pointer again.
        ed.study.selected = None;
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(top)], vec![]);
        assert_eq!(ed.page, upper);
    }

    /// User report 2026-12-14: a right-click menu that reached over the next page closed as soon as the pointer
    /// moved over that page, also inside the menu on the way to an entry.
    #[test]
    fn the_right_click_menu_stays_while_the_pointer_passes_over_another_page() {
        let (mut ed, ctx) = scrolling(3);
        let rect = ed.canvas_rect.unwrap();
        let lay = ed.doc_layout();
        let v = ed.doc_origin(&lay);
        let p1_bottom = (lay.origin(0).1 + lay.sizes[0].1) as f32 * ed.zoom;
        ed.set_doc_origin(&lay, vec2(v.x, rect.height() * 0.5 - p1_bottom));
        let (top, bottom) = (
            rect.center_top() + vec2(0.0, 30.0),
            rect.center_bottom() - vec2(0.0, 60.0),
        );
        let (upper, lower) = (
            ed.page_at_screen(rect, top),
            ed.page_at_screen(rect, bottom),
        );
        assert_ne!(upper, lower);
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(top)], vec![]);
        assert_eq!(ed.page, upper);
        ed.open_canvas_menu(top, 100.0, 100.0);
        for at in [bottom, rect.center(), bottom] {
            frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(at)], vec![]);
            assert_eq!(ed.page, upper, "pointer at {at:?}");
            assert!(
                ed.pointer.menu.is_some(),
                "pointer at {at:?} closes the menu"
            );
        }
        // Once the menu is closed, the page follows the pointer again.
        ed.pointer.menu = None;
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(top)], vec![]);
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(bottom)],
            vec![],
        );
        assert_eq!(ed.page, lower);
    }

    #[test]
    fn stroke_lands_on_page_two_and_the_pen_writes_on_another_page_at_once() {
        let (mut ed, ctx) = scrolling(3);
        while ed.page == 0 {
            drag(&mut ed, &ctx, -200.0);
        }
        assert_eq!(ed.page, 1);
        let rect = ed.canvas_rect.unwrap();
        let mid = rect.center();
        frame(&mut ed, &ctx, vec![pen(Phase::Down, mid)]);
        frame(
            &mut ed,
            &ctx,
            vec![pen(Phase::Move, mid + vec2(30.0, 10.0))],
        );
        frame(&mut ed, &ctx, vec![pen(Phase::Up, mid + vec2(30.0, 10.0))]);
        assert_eq!(ed.file.pages["p2"].elements.len(), 1, "Strich auf Seite 2");
        assert!(
            ed.file.pages["p1"].elements.is_empty(),
            "Seite 1 unverändert"
        );
        // Place the view so that the end of page 1 is visible at the top of the window (window center on page 2).
        let lay = ed.doc_layout();
        let v = ed.doc_origin(&lay);
        let p1_bottom = (lay.origin(0).1 + lay.sizes[0].1) as f32 * ed.zoom;
        ed.set_doc_origin(&lay, vec2(v.x, 80.0 - p1_bottom));
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 1, "Fenstermitte auf Seite 2");
        let at = egui::pos2(mid.x, rect.min.y + 40.0);
        assert_eq!(
            ed.page_at_screen(rect, at),
            0,
            "Druckstelle liegt auf Seite 1"
        );
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, at + vec2(20.0, 0.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at + vec2(20.0, 0.0))]);
        assert_eq!(ed.page, 0, "wird aktuell");
        // Since 2026-11-23 the pen writes there right away (user report: it could not write on another page).
        assert_eq!(
            ed.file.pages["p1"].elements.len(),
            1,
            "the first stroke lands on page 1"
        );
        assert_eq!(ed.file.pages["p2"].elements.len(), 1, "page 2 unchanged");
    }

    #[test]
    fn schwung_nach_schnellem_wisch_nicht_nach_stillhalten() {
        let (mut ed, ctx) = scrolling(4);
        let a = egui::pos2(400.0, 500.0);
        frame(&mut ed, &ctx, vec![touch(Phase::Down, a, 0.0)]);
        for k in 1..=5 {
            frame(
                &mut ed,
                &ctx,
                vec![touch(
                    Phase::Move,
                    a - vec2(0.0, 30.0 * k as f32),
                    k as f64 * 10.0,
                )],
            );
        }
        frame(
            &mut ed,
            &ctx,
            vec![touch(Phase::Up, a - vec2(0.0, 150.0), 55.0)],
        );
        assert!(ed.fling.is_some(), "Schwung nach schnellem Wisch");
        let lay = ed.doc_layout();
        let before = ed.doc_origin(&lay).y;
        for _ in 0..5 {
            frame(&mut ed, &ctx, vec![]);
        }
        assert!(ed.doc_origin(&lay).y < before, "läuft weiter");
        // A tap stops it.
        frame(&mut ed, &ctx, vec![touch(Phase::Down, a, 1000.0)]);
        assert!(ed.fling.is_none());
        frame(&mut ed, &ctx, vec![touch(Phase::Up, a, 1010.0)]);
        // Holding still before release: no momentum.
        frame(&mut ed, &ctx, vec![touch(Phase::Down, a, 2000.0)]);
        for k in 1..=5 {
            frame(
                &mut ed,
                &ctx,
                vec![touch(
                    Phase::Move,
                    a - vec2(0.0, 30.0 * k as f32),
                    2000.0 + k as f64 * 10.0,
                )],
            );
        }
        frame(
            &mut ed,
            &ctx,
            vec![touch(Phase::Up, a - vec2(0.0, 150.0), 2300.0)],
        );
        assert!(ed.fling.is_none(), "nach Stillhalten kein Schwung");
    }

    /// User report 2026-12-14: in the continuous view the mouse wheel went a step, stood still and went a step again.
    /// A notch now glides: it starts gently, moves over many frames and ends exactly where egui's notch would.
    #[test]
    fn a_wheel_notch_glides_over_many_frames_in_the_continuous_view() {
        let (mut ed, ctx) = scrolling(3);
        let rect = ed.canvas_rect.unwrap();
        let at = rect.center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        let start = ed.offset.y;
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, -3.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        let mut moves = Vec::new();
        let mut last = start;
        let mut repaints = Vec::new();
        for k in 0..120u64 {
            let events = if k == 0 { vec![wheel.clone()] } else { vec![] };
            let out = frame_at(&mut ed, &ctx, Some(1008 + k * 8), events, vec![]);
            moves.push(last - ed.offset.y);
            last = ed.offset.y;
            let repaint = out
                .viewport_output
                .values()
                .any(|v| v.repaint_delay.is_zero());
            if ed.wheel_glide.is_some() {
                assert!(repaint, "frame {k}: the glide asks for the next frame");
            }
            repaints.push(repaint);
        }
        // At rest no frame asks for another one (no busy loop).
        assert!(
            repaints[100..].iter().all(|r| !r),
            "repaints after the glide: {repaints:?}"
        );
        let total = start - ed.offset.y;
        assert!(
            (total - 120.0).abs() < 0.01,
            "three lines of 40 points: {total}"
        );
        assert!(ed.wheel_glide.is_none(), "over");
        assert!(moves[0] < 0.05 * 120.0, "starts gently: {}", moves[0]);
        let busy = moves.iter().filter(|m| **m > 0.5).count();
        assert!(busy >= 20, "moves over {busy} frames");
        let peak = moves.iter().cloned().fold(0.0f32, f32::max);
        assert!(peak < 0.1 * 120.0, "no jump: {peak}");
    }

    /// User report 2026-12-14: on Windows a touchpad arrives as fractions of wheel lines. Those steps are already smooth
    /// (Windows adds its own momentum) and must move the view at once; gliding them lagged behind the fingers and then
    /// caught up, so one swipe felt like two scrolls.
    #[test]
    fn touchpad_steps_move_the_view_at_once_without_gliding() {
        let (mut ed, ctx) = scrolling(3);
        let at = ed.canvas_rect.unwrap().center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        let step = |lines: f32| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        for (k, lines) in [-0.25f32, -0.4, -0.15].into_iter().enumerate() {
            let before = ed.offset.y;
            frame_at(
                &mut ed,
                &ctx,
                Some(1008 + k as u64 * 8),
                vec![step(lines)],
                vec![],
            );
            let moved = ed.offset.y - before;
            assert!(
                (moved - lines * 40.0).abs() < 0.01,
                "{lines} lines move {moved} points at once"
            );
            assert!(ed.wheel_glide.is_none(), "no glide for touchpad steps");
        }
        // User report 2026-12-15: a touchpad step of exactly one line in the middle of a swipe moves at once too.
        let before = ed.offset.y;
        frame_at(&mut ed, &ctx, Some(1032), vec![step(-1.0)], vec![]);
        assert!(
            (ed.offset.y - before + 40.0).abs() < 0.01,
            "whole line within a swipe"
        );
        assert!(ed.wheel_glide.is_none(), "no glide within a swipe");
        // A whole notch well after the swipe still glides.
        frame_at(&mut ed, &ctx, Some(1200), vec![step(-1.0)], vec![]);
        assert!(ed.wheel_glide.is_some(), "a wheel notch glides");
    }

    /// User report 2026-12-14 (third recording): on Windows the touchpad page stopped dead when the fingers lifted,
    /// because the classic wheel message brings no momentum. A fast swipe now carries on like a finger swipe.
    #[test]
    fn a_fast_touchpad_swipe_carries_on_after_the_fingers_lift() {
        let (mut ed, ctx) = scrolling(6);
        let at = ed.canvas_rect.unwrap().center();
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![egui::Event::PointerMoved(at)],
            vec![],
        );
        let step = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, -0.5),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        // Position in the notebook (the offset is relative to the current page, which changes on the way).
        let y = |ed: &Editor| ed.doc_origin(&ed.doc_layout()).y;
        let start = y(&ed);
        // 12 steps of 20 points every 8 ms (2500 points per second), then the fingers lift.
        let mut t = 1008;
        for _ in 0..12 {
            frame_at(&mut ed, &ctx, Some(t), vec![step.clone()], vec![]);
            t += 8;
        }
        let swiped = start - y(&ed);
        assert!(
            (swiped - 240.0).abs() < 0.01,
            "steps move at once: {swiped}"
        );
        // Right after the last step the fingers may still move: no momentum yet. User report 2026-12-15: waiting
        // 50 ms made the page stand still before it carried on; the momentum now starts once a step is overdue.
        let last = t - 8;
        while ((t - last) as f64) < kritzel_core::scroll_view::TOUCHPAD_COAST_MS {
            frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
            assert!(ed.fling.is_none(), "{} ms after the last step", t - last);
            t += 8;
        }
        frame_at(&mut ed, &ctx, Some(t), vec![], vec![]);
        assert!(
            ed.fling.is_some(),
            "momentum {} ms after the last step",
            t - last
        );
        t += 8;
        // After the lift the page carries on and then comes to rest.
        let mut out = None;
        for _ in 0..250 {
            t += 8;
            out = Some(frame_at(&mut ed, &ctx, Some(t), vec![], vec![]));
        }
        let carried = start - y(&ed) - swiped;
        assert!(carried > 300.0, "momentum after the lift: {carried} points");
        assert!(ed.fling.is_none(), "comes to rest");
        let resting = out
            .unwrap()
            .viewport_output
            .values()
            .all(|v| !v.repaint_delay.is_zero());
        assert!(resting, "no frames at rest");
    }

    #[test]
    fn umschalten_behaelt_die_seite() {
        let (mut ed, ctx) = scrolling(3);
        while ed.page < 2 {
            drag(&mut ed, &ctx, -400.0);
        }
        ed.scroll_pages = false;
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 2, "Blättern: dieselbe Seite");
        ed.scroll_pages = true;
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 2, "zurück zu Scrollen: dieselbe Seite");
    }
}
