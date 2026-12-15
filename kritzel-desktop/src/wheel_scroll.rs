//! Wheel and touchpad scrolling shared by the notebook view (`editor_view.rs`) and scroll panes such as Markdown
//! notes ([`PaneScroll`]): touchpad steps move at once and carry on as momentum after the fingers lift, mouse wheel
//! notches glide (`kritzel_core::scroll_view`).
use eframe::egui::{self, Rect, Ui, Vec2, vec2};
use kritzel_core::scroll_view::{Fling, TouchpadScroll, WheelGlide};

/// Kritzel's wheel and touchpad scrolling for a vertical [`egui::ScrollArea`] (user report 2026-12-15: Markdown
/// notes, scrolled by egui's own wheel handling, lagged behind the fingers and stopped dead when they lifted).
/// The area's own wheel handling is switched off; dragging and the scroll bar stay egui's. Constant work per frame;
/// repaints only while something moves or a lift is still to be seen.
#[derive(Clone, Default)]
pub(crate) struct PaneScroll {
    touchpad: TouchpadScroll,
    fling: Option<Fling>,
    glide: Option<WheelGlide>,
    /// The area's offset after the last frame, and its largest offset then (content height less the pane's).
    offset: f32,
    max: f32,
    /// This frame's movement (content points, wheel direction) and the shares of momentum and glide in it.
    frame: Option<Frame>,
    /// Where the area was shown last (for [`vertical`], which does not know it before showing it).
    rect: Option<Rect>,
    /// Scrolls sideways ([`horizontal`]) instead of up and down.
    horizontal: bool,
}

/// Like [`vertical`] for a row that scrolls sideways (user report 2026-12-15: the "Zuletzt geöffnet" row on the
/// start page lagged behind a sideways touchpad swipe, stood still and then hopped on with Windows' own momentum).
pub(crate) fn horizontal<R>(
    ui: &mut Ui,
    salt: &str,
    area: egui::ScrollArea,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let id = ui.make_persistent_id(("kritzel_wheel_scroll", salt));
    let mut pane: PaneScroll = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
    pane.horizontal = true;
    let rect = pane.rect.unwrap_or_else(|| ui.available_rect_before_wrap());
    let out = pane.drive(ui, rect, area).show(ui, add_contents);
    pane.shown(&out);
    pane.rect = Some(out.inner_rect);
    ui.ctx().data_mut(|d| d.insert_temp(id, pane));
    out
}

/// A vertical [`egui::ScrollArea`] with Kritzel's wheel and touchpad scrolling, for lists such as the library and
/// the settings (user wish 2026-12-15: they still used egui's own wheel handling, which lags behind the fingers and
/// stops dead). The scroll state lives in egui's memory under `salt`, so callers need no field of their own.
pub(crate) fn vertical<R>(
    ui: &mut Ui,
    salt: &str,
    area: egui::ScrollArea,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let id = ui.make_persistent_id(("kritzel_wheel_scroll", salt));
    let mut pane: PaneScroll = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let rect = pane.rect.unwrap_or_else(|| ui.available_rect_before_wrap());
    let out = pane.drive(ui, rect, area).show(ui, add_contents);
    pane.shown(&out);
    pane.rect = Some(out.inner_rect);
    ui.ctx().data_mut(|d| d.insert_temp(id, pane));
    out
}

/// Like [`vertical`] for [`egui::ScrollArea::show_rows`]: only the visible rows of `total` are built.
pub(crate) fn vertical_rows<R>(
    ui: &mut Ui,
    salt: &str,
    area: egui::ScrollArea,
    row_height: f32,
    total: usize,
    add_contents: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let id = ui.make_persistent_id(("kritzel_wheel_scroll", salt));
    let mut pane: PaneScroll = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let rect = pane.rect.unwrap_or_else(|| ui.available_rect_before_wrap());
    let out = pane
        .drive(ui, rect, area)
        .show_rows(ui, row_height, total, add_contents);
    pane.shown(&out);
    pane.rect = Some(out.inner_rect);
    ui.ctx().data_mut(|d| d.insert_temp(id, pane));
    out
}

#[derive(Clone, Copy)]
struct Frame {
    now_ms: f64,
    dt: f64,
    want: f64,
    fling: f64,
    glide: f64,
}

impl PaneScroll {
    /// Before `area.show`: takes this frame's wheel input over the pane `rect` and sets the area's offset.
    pub(crate) fn drive(
        &mut self,
        ui: &Ui,
        rect: Rect,
        area: egui::ScrollArea,
    ) -> egui::ScrollArea {
        let area = area.scroll_source(egui::scroll_area::ScrollSource {
            mouse_wheel: false,
            ..Default::default()
        });
        let ctx = ui.ctx();
        let (now_ms, dt) = ctx.input(|i| (i.time * 1000.0, f64::from(i.stable_dt)));
        let (direct, notches) = if ui.rect_contains_pointer(rect) {
            let options = ctx.options(|o| o.input_options);
            let swiping = self.touchpad.swiping(now_ms);
            ctx.input(|i| wheel_input(i, &options, rect.height(), swiping))
        } else {
            (Vec2::ZERO, Vec2::ZERO)
        };
        // The pane's axis: one number per frame from here on.
        let (direct, notches) = if self.horizontal {
            (direct.x, notches.x)
        } else {
            (direct.y, notches.y)
        };
        // A held-back step (Windows' own momentum after a swipe) moves nothing and lets ours run on.
        let step = if direct != 0.0 {
            self.touchpad
                .step(now_ms, 0.0, f64::from(direct))
                .map_or(0.0, |(_, y)| y)
        } else {
            0.0
        };
        let mut want = step;
        if step != 0.0 || notches != 0.0 {
            self.fling = None;
        }
        if notches != 0.0 {
            self.glide
                .get_or_insert_default()
                .add(0.0, f64::from(notches));
        }
        if let Some(wait) = self.touchpad.waiting_ms(now_ms) {
            if wait > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait / 1000.0));
            } else {
                if let Some(fling) = self.touchpad.lift(now_ms) {
                    self.fling = Some(fling);
                }
                // What is left of a large first step glides in.
                let (_, rest) = self.touchpad.take_lag();
                if rest != 0.0 {
                    self.glide.get_or_insert_default().add(0.0, rest);
                }
            }
        }
        let fling = self.fling.map_or(0.0, |f| f.step(dt).1);
        let glide = self.glide.as_mut().map_or(0.0, |g| g.step(dt).1);
        want += fling + glide;
        if self.fling.is_some() || self.glide.is_some() {
            ctx.request_repaint();
        }
        self.frame = Some(Frame {
            now_ms,
            dt,
            want,
            fling,
            glide,
        });
        if want == 0.0 {
            area
        } else {
            // Wheel up (positive) shows what lies above: the offset gets smaller. Clamped here, because egui draws
            // the frame at the offset it is given and clamps only afterwards (user report 2026-12-15: pushing past
            // the top of a Markdown note made the text jump down and back on every step).
            let offset = (self.offset - want as f32).clamp(0.0, self.max);
            if self.horizontal {
                area.horizontal_scroll_offset(offset)
            } else {
                area.vertical_scroll_offset(offset)
            }
        }
    }

    /// After `area.show`: notes where the area ended up and stops momentum and glide at the ends of the pane.
    pub(crate) fn shown<R>(&mut self, out: &egui::scroll_area::ScrollAreaOutput<R>) {
        let (offset, max) = if self.horizontal {
            (
                out.state.clamped_offset().x,
                out.content_size.x - out.inner_rect.width(),
            )
        } else {
            (
                out.state.clamped_offset().y,
                out.content_size.y - out.inner_rect.height(),
            )
        };
        self.max = max.max(0.0);
        let before = std::mem::replace(&mut self.offset, offset);
        let Some(frame) = self.frame.take() else {
            return;
        };
        let moved = f64::from(before - offset);
        let blocked = (moved - frame.want).abs() > 0.5;
        if let Some(mut fling) = self.fling {
            let at = if blocked { 0.0 } else { frame.fling };
            self.touchpad.coasted(frame.now_ms, 0.0, at);
            self.fling = fling
                .after_step(frame.dt, (0.0, frame.fling), (0.0, at))
                .then_some(fling);
        }
        if let Some(glide) = &mut self.glide {
            let at = if blocked { 0.0 } else { frame.glide };
            glide.after_step((0.0, frame.glide), (0.0, at));
            if !glide.moving() {
                self.glide = None;
            }
        }
    }
}

/// This frame's wheel input in points: `(at once, glide)`. Converted and turned like egui does it
/// (lines, pages, Shift for sideways, nothing while the zoom modifier is held, which zooms). Touchpad steps move at
/// once, mouse wheel notches glide ([`is_wheel_notch`]). While a touchpad swipe is under way (`swiping`), a step of
/// whole lines is a touchpad step too (user report 2026-12-15: touchpad steps of exactly ±120 glided behind the
/// fingers).
pub(crate) fn wheel_input(
    i: &egui::InputState,
    options: &egui::InputOptions,
    page_height: f32,
    mut swiping: bool,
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
        if !swiping && is_wheel_notch(*unit, *delta, *source) {
            notches += d;
        } else {
            direct += d;
            swiping = true;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn step(lines: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// One frame of a 400 point high pane over 20000 points of content at `t_ms`; returns the area's offset.
    fn frame(
        ctx: &egui::Context,
        pane: &mut PaneScroll,
        t_ms: u64,
        events: Vec<egui::Event>,
    ) -> f32 {
        frame_drawn(ctx, pane, t_ms, events).0
    }

    /// Like [`frame`], also returns how far below the pane's top the content was drawn in this frame.
    fn frame_drawn(
        ctx: &egui::Context,
        pane: &mut PaneScroll,
        t_ms: u64,
        events: Vec<egui::Event>,
    ) -> (f32, f32) {
        let mut events = events;
        events.insert(0, egui::Event::PointerMoved(egui::pos2(200.0, 200.0)));
        let (mut offset, mut drawn) = (0.0, 0.0);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 400.0))),
                time: Some(t_ms as f64 / 1000.0),
                events,
                ..Default::default()
            },
            |ui| {
                let rect = ui.max_rect();
                let area = egui::ScrollArea::vertical().auto_shrink(false);
                let out = pane.drive(ui, rect, area).show(ui, |ui| {
                    let top = ui.min_rect().top();
                    ui.allocate_space(vec2(300.0, 20000.0));
                    top
                });
                drawn = out.inner + out.state.clamped_offset().y - out.inner_rect.top();
                offset = out.state.clamped_offset().y;
                pane.shown(&out);
            },
        );
        out.textures_delta.clear();
        (offset, drawn)
    }

    /// User wish 2026-12-15: the library and settings lists scroll like the notebook. [`vertical`] keeps the pane's
    /// state in egui's memory, so a swipe moves the list at once and carries on after the lift.
    #[test]
    fn a_list_shown_with_vertical_moves_at_once_and_carries_on() {
        let ctx = egui::Context::default();
        let run = |t_ms: u64, events: Vec<egui::Event>| {
            let mut events = events;
            events.insert(0, egui::Event::PointerMoved(egui::pos2(200.0, 200.0)));
            let mut offset = 0.0;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 400.0))),
                    time: Some(t_ms as f64 / 1000.0),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let area = egui::ScrollArea::vertical().auto_shrink(false);
                    let out = vertical(ui, "list", area, |ui| {
                        ui.allocate_space(vec2(300.0, 20000.0));
                    });
                    offset = out.state.clamped_offset().y;
                },
            );
            out.textures_delta.clear();
            offset
        };
        run(1000, vec![]);
        run(1004, vec![]);
        let mut t = 1008;
        for k in 1..=12 {
            let offset = run(t, vec![step(-0.5)]);
            assert!((offset - 20.0 * k as f32).abs() < 0.01, "at once: {offset}");
            t += 8;
        }
        let mut offset = 0.0;
        for _ in 0..200 {
            offset = run(t, vec![]);
            t += 8;
        }
        assert!(
            offset > 240.0 + 300.0,
            "carries on after the lift: {offset}"
        );
    }

    /// User report 2026-12-15: the "Zuletzt geöffnet" row lagged behind a sideways swipe, stood still and then
    /// hopped on with Windows' own momentum message. [`horizontal`] moves it at once, carries on, and drops the lump.
    #[test]
    fn a_row_shown_with_horizontal_follows_a_sideways_swipe_without_a_second_hop() {
        let ctx = egui::Context::default();
        let run = |t_ms: u64, events: Vec<egui::Event>| {
            let mut events = events;
            events.insert(0, egui::Event::PointerMoved(egui::pos2(200.0, 50.0)));
            let mut offset = 0.0;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 400.0))),
                    time: Some(t_ms as f64 / 1000.0),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let area = egui::ScrollArea::horizontal().auto_shrink(false);
                    let out = horizontal(ui, "row", area, |ui| {
                        ui.allocate_space(vec2(20000.0, 100.0));
                    });
                    offset = out.state.clamped_offset().x;
                },
            );
            out.textures_delta.clear();
            offset
        };
        let sideways = |lines: f32| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(lines, 0.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        run(1000, vec![]);
        run(1004, vec![]);
        let mut t = 1008;
        for k in 1..=12 {
            let offset = run(t, vec![sideways(-0.5)]);
            assert!((offset - 20.0 * k as f32).abs() < 0.01, "at once: {offset}");
            t += 8;
        }
        let last = t - 8;
        while t < last + 250 {
            run(t, vec![]);
            t += 8;
        }
        let before = run(t, vec![]);
        // Windows' lump 250 ms after the swipe: about 2300 points in one message.
        let after = run(t + 8, vec![sideways(-57.5)]);
        assert!(after - before < 100.0, "no second hop: {}", after - before);
    }

    /// User report 2026-12-15: pushing a Markdown note further up while it already showed its top made the text
    /// flicker: egui drew each frame at the offset above the top and only clamped it afterwards.
    #[test]
    fn pushing_past_the_top_of_a_pane_never_draws_it_shifted() {
        let ctx = egui::Context::default();
        let mut pane = PaneScroll::default();
        frame(&ctx, &mut pane, 1000, vec![]);
        for k in 1..=12 {
            let (offset, drawn) = frame_drawn(&ctx, &mut pane, 1000 + k * 8, vec![step(0.5)]);
            assert_eq!(offset, 0.0);
            assert!(
                drawn.abs() < 0.01,
                "content drawn {drawn} points off the top"
            );
        }
        // The same at the bottom (user report 2026-12-15): first to the end, then further down.
        let mut t = 2000;
        frame(&ctx, &mut pane, t, vec![step(-1000.5)]);
        let mut end = 0.0;
        for _ in 0..120 {
            t += 8;
            end = frame(&ctx, &mut pane, t, vec![]);
        }
        assert!(end > 19000.0, "at the end: {end}");
        for _ in 0..12 {
            t += 8;
            let (offset, drawn) = frame_drawn(&ctx, &mut pane, t, vec![step(-0.5)]);
            assert!(
                drawn.abs() < 0.01,
                "content drawn {drawn} points past the end at {offset}"
            );
        }
    }

    /// User report 2026-12-15: a Markdown note scrolled by egui's own wheel handling lagged behind the fingers and
    /// stopped dead when they lifted. Touchpad steps now move the pane at once and carry on after the lift.
    #[test]
    fn a_touchpad_swipe_moves_a_pane_at_once_and_carries_on() {
        let ctx = egui::Context::default();
        let mut pane = PaneScroll::default();
        let mut t = 1000;
        frame(&ctx, &mut pane, t, vec![]);
        // 12 steps of half a line (20 points) every 8 ms downwards: 2500 points per second.
        for k in 0..12 {
            t += 8;
            let offset = frame(&ctx, &mut pane, t, vec![step(-0.5)]);
            assert!(
                (offset - 20.0 * (k + 1) as f32).abs() < 0.01,
                "at once: {offset}"
            );
        }
        let swiped = frame(&ctx, &mut pane, t + 8, vec![]);
        assert!(
            (swiped - 240.0).abs() < 0.01,
            "no glide behind the fingers: {swiped}"
        );
        t += 8;
        let mut last = swiped;
        for _ in 0..200 {
            t += 8;
            last = frame(&ctx, &mut pane, t, vec![]);
        }
        assert!(
            last - swiped > 300.0,
            "momentum after the lift: {}",
            last - swiped
        );
        assert!(pane.fling.is_none(), "comes to rest");
    }

    #[test]
    fn a_wheel_notch_glides_in_a_pane_and_stops_at_its_top() {
        let ctx = egui::Context::default();
        let mut pane = PaneScroll::default();
        frame(&ctx, &mut pane, 1000, vec![]);
        let first = frame(&ctx, &mut pane, 1008, vec![step(-1.0)]);
        assert!(first > 0.0 && first < 40.0, "starts gently: {first}");
        let mut offset = first;
        for k in 0..60 {
            offset = frame(&ctx, &mut pane, 1016 + k * 8, vec![]);
        }
        assert!(
            (offset - 40.0).abs() < 0.01,
            "one notch is one line: {offset}"
        );
        assert!(pane.glide.is_none());
        // Up past the top: the glide stops there instead of pushing on.
        frame(&ctx, &mut pane, 2000, vec![step(3.0)]);
        for k in 0..60 {
            offset = frame(&ctx, &mut pane, 2008 + k * 8, vec![]);
        }
        assert_eq!(offset, 0.0);
        assert!(pane.glide.is_none(), "stopped at the top");
    }
}
