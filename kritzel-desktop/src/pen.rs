//! Merge pen input from several sources into one stream.
//!
//! - **Linux tablet** via `octotablet` (Wayland tablet protocol): with pressure and tilt.
//! - **Windows pen** directly via WM_POINTER history; touch still via winit/egui.
//! - **Mouse** as a fallback (pressure fixed at 0.5).
//!
//! Prototype: belongs in `kritzel-engine` later as its own pen layer (ARCHITECTURE.md, section 5).

use eframe::egui::{self, Event, PointerButton, Pos2, TouchPhase, pos2};
use web_time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Maus,
    Touch,
    Stift,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> PenInput {
        PenInput::empty()
    }

    fn touch(id: u64, phase: TouchPhase, pos: Pos2, force: Option<f32>) -> Event {
        Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force,
        }
    }

    fn mouse(pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(10.0, 20.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn frame(input: &mut PenInput, events: Vec<Event>) -> PenFrame {
        let ctx = egui::Context::default();
        let mut result = PenFrame::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |_| {
                result = input.poll(&ctx);
            },
        );
        output.textures_delta.clear();
        result
    }

    #[test]
    fn touch_and_promoted_mouse_are_exactly_one_stroke() {
        let mut input = input();
        let result = frame(
            &mut input,
            vec![
                mouse(true),
                touch(1, TouchPhase::Start, pos2(10.0, 20.0), Some(0.25)),
                touch(1, TouchPhase::End, pos2(20.0, 30.0), Some(0.75)),
                mouse(true),
                mouse(false),
            ],
        );
        assert_eq!(
            result.samples.iter().map(|s| s.phase).collect::<Vec<_>>(),
            vec![Phase::Down, Phase::Up]
        );
        assert_eq!(result.samples[0].pressure, 0.25);
        assert!(!result.near);
        assert_eq!(
            frame(&mut input, vec![mouse(true), mouse(false)])
                .samples
                .len(),
            2
        );
    }

    #[test]
    fn pen_hover_allows_real_fingers_but_pen_contact_rejects_them() {
        let mut input = input();
        input.tablet_near = true;
        input.pen_ids.insert(5);
        let pos = pos2(10.0, 20.0);
        let fingers = frame(
            &mut input,
            vec![
                touch(5, TouchPhase::Start, pos, Some(0.5)),
                touch(9, TouchPhase::Start, pos, None),
                touch(9, TouchPhase::End, pos, None),
            ],
        );
        assert_eq!(fingers.samples.len(), 2);
        assert!(fingers.samples.iter().all(|s| s.src == Source::Touch));
        input.tablet_stroke = true;
        let palm = frame(&mut input, vec![touch(10, TouchPhase::Start, pos, None)]);
        assert!(palm.samples.is_empty());
    }

    #[test]
    fn pen_cursor_replaces_the_native_icon_only_while_the_stylus_owns_it() {
        let mut input = input();
        let position = pos2(10., 20.);
        let color = egui::Color32::RED;
        input.tablet_pos = position;
        input.tablet_near = true;
        let render = |input: &mut PenInput, cursor| {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
                ctx.set_cursor_icon(cursor);
                input.paint_cursor(&ctx, |_| Some(color));
            });
            output.textures_delta.clear();
            output
        };
        let hover = render(&mut input, egui::CursorIcon::Default);
        assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::None);
        assert!(hover.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Circle(dot) if dot.center == position && dot.fill == color)
        }));

        let resize = render(&mut input, egui::CursorIcon::ResizeHorizontal);
        assert_eq!(
            resize.platform_output.cursor_icon,
            egui::CursorIcon::ResizeHorizontal
        );

        input.tablet_stroke = true;
        let contact = render(&mut input, egui::CursorIcon::Default);
        assert_eq!(contact.platform_output.cursor_icon, egui::CursorIcon::None);
        assert!(
            !contact
                .shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::Circle(_)))
        );

        input.tablet_near = false;
        let mouse = render(&mut input, egui::CursorIcon::Default);
        assert_eq!(mouse.platform_output.cursor_icon, egui::CursorIcon::Default);
    }

    #[test]
    fn second_contact_cannot_move_or_finish_the_first_contact() {
        let mut input = input();
        let first = frame(
            &mut input,
            vec![
                touch(1, TouchPhase::Start, pos2(10.0, 20.0), None),
                touch(2, TouchPhase::Start, pos2(90.0, 90.0), None),
                touch(2, TouchPhase::Move, pos2(100.0, 100.0), None),
                touch(2, TouchPhase::End, pos2(100.0, 100.0), None),
            ],
        );
        assert_eq!(first.samples.len(), 1);
        assert!(first.near);
        let end = frame(
            &mut input,
            vec![touch(1, TouchPhase::End, pos2(20.0, 30.0), None)],
        );
        assert_eq!(end.samples.len(), 1);
        assert_eq!(end.samples[0].phase, Phase::Up);
    }

    #[test]
    fn nonfinite_coordinates_are_ignored_and_pressure_is_bounded() {
        let mut input = input();
        let result = frame(
            &mut input,
            vec![
                touch(1, TouchPhase::Start, pos2(10.0, 20.0), Some(f32::NAN)),
                touch(1, TouchPhase::Move, pos2(f32::INFINITY, 30.0), None),
                touch(1, TouchPhase::Move, pos2(20.0, 30.0), Some(2.0)),
                touch(1, TouchPhase::End, pos2(20.0, 30.0), Some(-1.0)),
            ],
        );
        assert_eq!(result.samples.len(), 3);
        assert_eq!(
            result
                .samples
                .iter()
                .map(|s| s.pressure)
                .collect::<Vec<_>>(),
            vec![0.5, 1.0, 0.0]
        );
        assert!(result.samples.iter().all(|s| s.pos.is_finite()));
    }

    /// Lost "pen left" report: after a silence the mouse works again, a running stroke ends (user report 2026-11-20).
    #[test]
    fn a_silent_pen_no_longer_blocks_mouse_and_fingers() {
        let mut input = input();
        input.tablet_near = true;
        input.tablet_stroke = true;
        let start = Instant::now();
        let mut tablet = PenFrame::default();
        let click = egui::RawInput {
            events: vec![mouse(true)],
            ..Default::default()
        };
        // The pen was just there: palm rejection stays.
        input.release_silent_pen(&egui::RawInput::default(), &mut tablet, start);
        input.release_silent_pen(&click, &mut tablet, start + PEN_SILENT / 2);
        assert!(input.tablet_near && tablet.samples.is_empty());
        // Silent for longer, nothing else used: nothing changes either.
        let later = start + PEN_SILENT * 2;
        input.release_silent_pen(&egui::RawInput::default(), &mut tablet, later);
        assert!(input.tablet_near);
        // Then a mouse click: the pen counts as gone, its stroke ends as cancelled.
        input.release_silent_pen(&click, &mut tablet, later);
        assert!(!input.tablet_near && !input.tablet_stroke);
        assert_eq!(tablet.samples.last().map(|s| s.phase), Some(Phase::Cancel));
        assert_eq!(input.silent_releases, 1);
        assert!(
            !frame(&mut input, vec![mouse(true), mouse(false)])
                .samples
                .is_empty()
        );
        // A moving pen is never released, however old its last report.
        input.tablet_near = true;
        input.tablet_pos = pos2(5.0, 5.0);
        let mut tablet = PenFrame::default();
        input.release_silent_pen(&click, &mut tablet, later + PEN_SILENT * 3);
        assert!(input.tablet_near);
    }

    #[test]
    fn losing_focus_releases_mouse_and_touch() {
        let mut input = input();
        frame(&mut input, vec![mouse(true)]);
        let cancelled = frame(&mut input, vec![Event::WindowFocused(false)]);
        assert_eq!(cancelled.samples[0].phase, Phase::Cancel);
        assert!(!input.mouse_down);
        assert!(
            frame(&mut input, vec![Event::PointerMoved(pos2(30.0, 40.0))])
                .samples
                .is_empty()
        );
        frame(
            &mut input,
            vec![touch(1, TouchPhase::Start, pos2(10.0, 20.0), None)],
        );
        assert!(!frame(&mut input, vec![Event::WindowFocused(false)]).near);
    }

    #[test]
    fn touch_cancel_differs_from_normal_release_with_pointer_gone() {
        let mut input = input();
        frame(
            &mut input,
            vec![touch(1, TouchPhase::Start, pos2(10.0, 20.0), None)],
        );
        let released = frame(
            &mut input,
            vec![
                touch(1, TouchPhase::End, pos2(20.0, 30.0), None),
                mouse(false),
                Event::PointerGone,
            ],
        );
        assert_eq!(released.samples.len(), 1);
        assert_eq!(released.samples[0].phase, Phase::Up);
        frame(
            &mut input,
            vec![touch(1, TouchPhase::Start, pos2(10.0, 20.0), None)],
        );
        let cancelled = frame(
            &mut input,
            vec![
                touch(1, TouchPhase::Cancel, pos2(f32::NAN, 0.0), None),
                Event::PointerGone,
            ],
        );
        assert_eq!(cancelled.samples.len(), 1);
        assert_eq!(cancelled.samples[0].phase, Phase::Cancel);
        assert_eq!(cancelled.samples[0].pos, pos2(10.0, 20.0));
        assert!(!cancelled.near);
    }
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Maus => "Maus",
            Source::Touch => "Touch",
            Source::Stift => "Stift (Tablet)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// Time of the input source in ms (Windows QPC, Wayland frame, browser event).
    /// Not necessarily the time of the physical digitizer scan.
    pub time_ms: Option<f64>,
    /// Earliest time known in the host. Preserved during transport to the UI.
    pub captured_at: Option<Instant>,
    pub phase: Phase,
    /// Where the point comes from (mouse, touch/pen via Windows pointer, tablet).
    pub src: Source,
    /// Position in egui points (logical pixels in the window).
    pub pos: Pos2,
    pub pressure: f32,
}

/// Pen position without contact, for the prediction's history.
#[derive(Clone, Copy, Debug)]
pub struct HoverPoint {
    pub time_ms: Option<f64>,
    pub pos: Pos2,
}

/// Result of a frame: all pen points since the last frame, in order of arrival.
#[derive(Default)]
pub struct PenFrame {
    pub samples: Vec<Sample>,
    /// Pen is close to the tablet (hovering or touching): keep polling fast.
    pub near: bool,
}

#[cfg(windows)]
#[derive(Clone, Copy)]
pub struct WindowsTiming {
    pub qpc_age_ms: f64,
    pub pointer_tick_age_ms: f64,
    pub message_tick_age_ms: f64,
    pub history_count: u32,
}

/// Smaller steps of the hovering pen are noise and move nothing in the UI.
const POINTER_STEP: f32 = 0.2;
/// A pen that reported nothing for this long no longer counts as near once the mouse or a finger is used
/// ([`PenInput::release_silent_pen`]). A hovering hand always trembles a little; an unmoved pen this long is gone.
const PEN_SILENT: std::time::Duration = std::time::Duration::from_millis(1500);
/// With a hovering pen the frame rarely changes. Without an event this interval is enough.
#[cfg(not(target_arch = "wasm32"))]
const HOVER_REFRESH: std::time::Duration = std::time::Duration::from_millis(33);

/// The compositor's view of the pen. The raw path knows nothing about other windows and window positions.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct WaylandPen {
    tool: Option<u64>,
    wacom: bool,
    near: bool,
    down: bool,
    /// New positions with arrival time.
    poses: Vec<(Pos2, Instant)>,
    /// Section lost since the compositor path last read.
    lost: bool,
    failure: Option<String>,
}

pub struct PenInput {
    #[cfg(any(windows, target_os = "linux"))]
    direct: Option<crate::pen_direct::DirectReader>,
    #[cfg(any(windows, target_os = "linux"))]
    direct_packets: Vec<crate::pen_direct::Reading>,
    #[cfg(any(windows, target_os = "linux"))]
    direct_contact: kritzel_core::direct_pen::Contact,
    #[cfg(any(windows, target_os = "linux"))]
    direct_active: bool,
    #[cfg(target_os = "linux")]
    direct_barrel: bool,
    #[cfg(target_os = "linux")]
    direct_secondary: bool,
    #[cfg(any(windows, target_os = "linux"))]
    pub direct_last: Option<crate::pen_direct::Reading>,
    #[cfg(any(windows, target_os = "linux"))]
    direct_anchor: Option<crate::pen_direct::Reading>,
    #[cfg(any(windows, target_os = "linux"))]
    direct_generation: u64,
    #[cfg(any(windows, target_os = "linux"))]
    direct_target: Option<crate::pen_direct::DirectTarget>,
    #[cfg(windows)]
    direct_check: crate::pen_direct::PositionCheck,
    #[cfg(target_os = "linux")]
    window_origin: crate::pen_direct::WindowOrigin,
    /// Newest raw reports: the compositor delivers the same reports a few milliseconds later.
    #[cfg(target_os = "linux")]
    direct_recent: std::collections::VecDeque<crate::pen_direct::Reading>,
    /// What the compositor said about the pen since the last pass, even while the raw path draws.
    #[cfg(target_os = "linux")]
    wayland: WaylandPen,
    #[cfg(windows)]
    pub direct_reference: Option<crate::pen_direct::Reference>,
    #[cfg(windows)]
    pub windows_timing: Option<WindowsTiming>,
    #[cfg(windows)]
    windows: Option<crate::pen_windows::WindowsPen>,
    pen_ids: std::collections::HashSet<u64>,
    pending: PenFrame,
    spare_samples: Vec<Sample>,
    /// Hover points since the last frame. The raw path computes its prediction itself and does not need them here.
    pub hover: Vec<HoverPoint>,
    pub signals: Vec<(String, bool)>,
    #[cfg(target_os = "linux")]
    tablet: Option<crate::pen_tablet::TabletReader>,
    #[cfg(any(target_os = "linux", test))]
    tablet_packets: Vec<crate::pen_tablet::Packet>,
    #[cfg(any(target_os = "linux", test))]
    tablet_tool: Option<u64>,
    #[cfg(any(target_os = "linux", test))]
    tablet_wacom: bool,
    #[cfg(any(windows, target_os = "linux", test))]
    raw_buttons_near: bool,
    #[cfg(any(target_os = "linux", test))]
    tablet_clock: kritzel_core::ink_input::MillisecondClock,
    pub tablet_error: Option<String>,
    pub source: Source,
    pub pressure: f32,
    pub tilt: Option<[f32; 2]>,
    /// The pen's eraser end is active.
    pub eraser: bool,
    tablet_near: bool,
    /// Where egui last saw the pen. `None`: the mouse or a finger drives the pointer.
    widget_pointer: Option<Pos2>,
    /// Last pass that requested a frame.
    #[cfg(not(target_arch = "wasm32"))]
    last_image: Option<Instant>,
    /// This pass received new points. While writing, egui no longer learns about them.
    #[cfg(not(target_arch = "wasm32"))]
    pass_samples: bool,
    /// The editor is currently drawing a stroke.
    #[cfg(not(target_arch = "wasm32"))]
    pub inking: bool,
    tablet_down: bool,
    /// A tablet stroke is open (Down sent, Up not yet).
    tablet_stroke: bool,
    tablet_pos: Pos2,
    active_touch: Option<(egui::TouchDeviceId, egui::TouchId)>,
    mouse_down: bool,
    pointer_pos: Pos2,
    /// Time of the last pen point (for displaying the input rate).
    pub last_sample: Option<Instant>,
    pub samples_total: u64,
    pub discontinuities: u64,
    /// Last sign of life of the pen (point, hover, new position) and the position then.
    pen_seen: Instant,
    pen_seen_pos: Pos2,
    /// How often a silent pen was released because the mouse or a finger was used (diagnostics).
    pub silent_releases: u64,
}

impl PenInput {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // winit 0.30 delivers PT_PEN with pressure via WM_POINTER on Windows.
        // The additional octotablet/COM path is not initialized there:
        // its error handling in 0.1.0 contains a panicking todo!() path.
        #[cfg(target_os = "windows")]
        {
            let mut input = Self::empty();
            match crate::pen_windows::WindowsPen::new(cc, cc.egui_ctx.clone()) {
                Ok(driver) => input.windows = Some(driver),
                Err(error) => input.tablet_error = Some(error),
            }
            input.init_direct(cc);
            input
        }
        #[cfg(target_os = "linux")]
        {
            let mut input = Self::empty();
            let built = crate::pen_tablet::TabletReader::new(cc);
            match built {
                Ok(m) => input.tablet = Some(m),
                Err(e) => input.tablet_error = Some(e.to_string()),
            }
            input.init_direct(cc);
            input
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            let _ = cc;
            Self::empty()
        }
    }

    pub(crate) fn empty() -> Self {
        PenInput {
            #[cfg(any(windows, target_os = "linux"))]
            direct: None,
            #[cfg(any(windows, target_os = "linux"))]
            direct_packets: Vec::new(),
            #[cfg(any(windows, target_os = "linux"))]
            direct_contact: Default::default(),
            #[cfg(any(windows, target_os = "linux"))]
            direct_active: false,
            #[cfg(target_os = "linux")]
            direct_barrel: false,
            #[cfg(target_os = "linux")]
            direct_secondary: false,
            #[cfg(any(windows, target_os = "linux"))]
            direct_last: None,
            #[cfg(any(windows, target_os = "linux"))]
            direct_anchor: None,
            #[cfg(any(windows, target_os = "linux"))]
            direct_generation: 0,
            #[cfg(any(windows, target_os = "linux"))]
            direct_target: None,
            #[cfg(windows)]
            direct_check: Default::default(),
            #[cfg(target_os = "linux")]
            window_origin: Default::default(),
            #[cfg(target_os = "linux")]
            direct_recent: Default::default(),
            #[cfg(target_os = "linux")]
            wayland: Default::default(),
            #[cfg(windows)]
            direct_reference: None,
            #[cfg(windows)]
            windows: None,
            pen_ids: Default::default(),
            pending: Default::default(),
            spare_samples: Vec::with_capacity(4096),
            hover: Vec::with_capacity(64),
            signals: Vec::new(),
            #[cfg(target_os = "linux")]
            tablet: None,
            #[cfg(any(target_os = "linux", test))]
            tablet_packets: Vec::with_capacity(4096),
            #[cfg(any(target_os = "linux", test))]
            tablet_tool: None,
            #[cfg(any(target_os = "linux", test))]
            tablet_wacom: false,
            #[cfg(any(windows, target_os = "linux", test))]
            raw_buttons_near: false,
            #[cfg(any(target_os = "linux", test))]
            tablet_clock: Default::default(),
            tablet_error: None,
            source: Source::Maus,
            pressure: 0.0,
            tilt: None,
            eraser: false,
            tablet_near: false,
            widget_pointer: None,
            #[cfg(not(target_arch = "wasm32"))]
            last_image: None,
            #[cfg(not(target_arch = "wasm32"))]
            pass_samples: false,
            #[cfg(not(target_arch = "wasm32"))]
            inking: false,
            tablet_down: false,
            tablet_stroke: false,
            tablet_pos: pos2(0.0, 0.0),
            active_touch: None,
            mouse_down: false,
            pointer_pos: Pos2::ZERO,
            last_sample: None,
            samples_total: 0,
            discontinuities: 0,
            pen_seen: Instant::now(),
            pen_seen_pos: pos2(0.0, 0.0),
            silent_releases: 0,
            #[cfg(windows)]
            windows_timing: None,
        }
    }

    pub fn shutdown(&mut self) {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.direct = None;
        }
        #[cfg(target_os = "linux")]
        {
            self.tablet = None;
        }
        #[cfg(windows)]
        {
            self.windows = None;
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn init_direct(&mut self, cc: &eframe::CreationContext<'_>) {
        match crate::pen_direct::DirectReader::new(&cc.egui_ctx) {
            Ok(reader) => self.direct = reader,
            Err(error) => self.tablet_error = Some(error),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn poll_direct(
        &mut self,
        ctx: &egui::Context,
        raw: &egui::RawInput,
        out: &mut PenFrame,
    ) -> bool {
        use kritzel_core::direct_pen::Edge;
        let Some(reader) = self.direct.as_ref() else {
            return false;
        };
        #[cfg(target_os = "linux")]
        {
            #[cfg(feature = "ink-lab")]
            let focused = raw.focused || reader.replay;
            #[cfg(not(feature = "ink-lab"))]
            let focused = raw.focused;
            let (near, error) = reader.drain_linux_buttons(focused, &mut self.signals);
            self.raw_buttons_near = near && reader.verify;
            if let Some(error) = error {
                self.tablet_error = Some(error);
                self.direct = None;
                self.raw_buttons_near = false;
                self.signals.push(("BTN:PRIMARY".into(), false));
                self.signals.push(("BTN:SECONDARY".into(), false));
                return false;
            }
        }
        #[cfg(windows)]
        if !reader.tracks_position {
            let (_, error, _, _) = reader.drain(
                raw.focused,
                &mut self.direct_packets,
                &mut self.signals,
                &mut self.raw_buttons_near,
            );
            if let Some(error) = error {
                self.tablet_error = Some(error);
                self.direct = None;
                self.raw_buttons_near = false;
                self.signals.push(("BTN:PRIMARY".into(), false));
                self.signals.push(("BTN:SECONDARY".into(), false));
            }
            return false;
        }
        #[cfg(windows)]
        let native_target = {
            let ppp = raw
                .viewports
                .get(&raw.viewport_id)
                .and_then(|v| v.native_pixels_per_point)
                .map_or_else(
                    || ctx.pixels_per_point(),
                    |native| native * ctx.zoom_factor(),
                );
            self.windows
                .as_ref()
                .and_then(|driver| driver.direct_target(ppp))
        };
        #[cfg(windows)]
        let (target, enabled) = {
            self.direct_reference = native_target.map(|(_, reference)| reference);
            (native_target.map(|(target, _)| target), raw.focused)
        };
        // An explicitly chosen device applies to the whole screen in fullscreen. Otherwise the mapping follows the
        // compositor.
        #[cfg(target_os = "linux")]
        let (target, enabled) = {
            let screen = raw.screen_rect.unwrap_or_else(|| ctx.viewport_rect());
            let info = raw.viewports.get(&raw.viewport_id);
            #[cfg(feature = "ink-lab")]
            let replay = reader.replay;
            #[cfg(not(feature = "ink-lab"))]
            let replay = false;
            if replay {
                let display = egui::Rect::from_min_max(
                    screen.min + screen.size() * egui::vec2(0.24, 0.29),
                    screen.min + screen.size() * egui::vec2(0.88, 0.88),
                );
                (
                    Some(crate::pen_direct::DirectTarget {
                        viewport: screen,
                        display,
                    }),
                    true,
                )
            } else if reader.verify {
                let display = info
                    .and_then(|v| v.monitor_size)
                    .filter(|s| s.x > 0. && s.y > 0.);
                (
                    display.and_then(|size| {
                        Some(crate::pen_direct::DirectTarget {
                            viewport: screen,
                            display: egui::Rect::from_min_size(self.window_origin.get()?, size),
                        })
                    }),
                    raw.focused,
                )
            } else {
                (
                    Some(crate::pen_direct::DirectTarget {
                        viewport: screen,
                        display: screen,
                    }),
                    raw.focused && info.and_then(|v| v.fullscreen).unwrap_or(false),
                )
            }
        };
        #[cfg(windows)]
        let (lost, error, generation, seen) = reader.drain(
            enabled,
            &mut self.direct_packets,
            &mut self.signals,
            &mut self.raw_buttons_near,
        );
        #[cfg(target_os = "linux")]
        let (lost, error, generation, seen) = reader.drain(enabled, &mut self.direct_packets);
        self.direct_generation = generation;
        self.direct_last = self.direct_packets.last().copied();
        let calibration = reader.calibration;
        let compare = reader.compare;
        #[cfg(target_os = "linux")]
        let reader_verify = reader.verify;
        if let Some(error) = error {
            self.tablet_error = Some(error);
            self.direct = None;
            self.direct_packets.clear();
        }
        if compare {
            return false;
        }
        // The window position from what the compositor and the raw path see at the same time. This carries over to the
        // next target.
        #[cfg(target_os = "linux")]
        if reader_verify {
            let size = raw
                .viewports
                .get(&raw.viewport_id)
                .and_then(|v| v.monitor_size)
                .filter(|s| s.x > 0. && s.y > 0.);
            self.observe_window_origin(calibration, size, ctx.pixels_per_point());
        }
        #[cfg(target_os = "linux")]
        let target = if reader_verify {
            target.filter(|_| self.window_origin.get().is_some())
        } else {
            target
        };
        let changed_target = self.direct_target != target;
        self.direct_target = target;
        #[cfg(windows)]
        let verified = {
            if changed_target || !enabled || lost {
                self.direct_check = Default::default();
            }
            native_target.is_some_and(|(target, reference)| {
                self.direct_check
                    .observe(target, calibration, reference, self.direct_last)
            })
        };
        // An automatically found device must confirm itself: with a rotated screen or a different display
        // the mapping is wrong, and then it stays with the compositor.
        #[cfg(target_os = "linux")]
        let verified = !reader_verify || (target.is_some() && self.window_origin.verified());
        // A running stroke via the compositor finishes first. Otherwise the switch would cut it off.
        let use_direct = enabled
            && seen
            && self.direct.is_some()
            && verified
            && (self.direct_active || !self.tablet_stroke);
        let switched = use_direct != self.direct_active;
        let was_drawing_direct = self.direct_active && self.tablet_stroke;
        if switched || (self.direct_active && (changed_target || lost)) {
            if let Some(reader) = &self.direct {
                self.direct_generation = reader.invalidate_overlay();
            }
            self.direct_contact.cancel();
            self.direct_anchor = None;
            #[cfg(target_os = "linux")]
            {
                self.direct_barrel = false;
            }
            self.cancel(out);
            self.direct_active = use_direct;
            self.discontinuities += u64::from(lost);
            // The compositor path has not read along in the meantime.
            #[cfg(target_os = "linux")]
            if !use_direct {
                self.tablet_tool = self.wayland.tool;
                self.tablet_wacom = self.wayland.wacom;
                self.tablet_near = self.wayland.near;
            }
        }
        // The cursor tip computes with the same mapping on the input thread. Without the raw path only the window
        // draws.
        #[cfg(target_os = "linux")]
        crate::cursor_tip_linux::set_mapping(target.filter(|_| use_direct).and_then(|target| {
            let native = raw
                .viewports
                .get(&raw.viewport_id)
                .and_then(|v| v.native_pixels_per_point)?;
            Some(crate::cursor_tip_linux::Mapping {
                target,
                calibration,
                pixels_per_point: native * ctx.zoom_factor(),
            })
        }));
        let Some(target) = target.filter(|_| use_direct) else {
            return switched && was_drawing_direct;
        };
        #[cfg(windows)]
        crate::ink_trail::set_mapping(target, calibration, ctx.pixels_per_point());
        let mut packets = std::mem::take(&mut self.direct_packets);
        for p in packets.drain(..) {
            if p.gap {
                self.direct_contact.cancel();
                self.direct_anchor = None;
                self.cancel(out);
                self.discontinuities += 1;
            }
            let Some(pos) = target.position(calibration, p) else {
                if self.direct_contact.cancel().is_some() {
                    self.cancel(out);
                }
                self.direct_anchor = None;
                continue;
            };
            let in_client = target.viewport.contains(pos);
            // Another window may lie above this one. Only the compositor knows that.
            #[cfg(target_os = "linux")]
            let in_client = in_client && (!reader_verify || self.wayland.near);
            if p.down && !in_client && !self.tablet_stroke {
                self.direct_contact.cancel();
                self.tablet_near = false;
                continue;
            }
            self.tablet_pos = pos;
            self.tablet_near = p.near && (in_client || self.tablet_stroke);
            self.eraser = p.eraser;
            #[cfg(target_os = "linux")]
            if !reader_verify && p.barrel != self.direct_barrel {
                self.direct_barrel = p.barrel;
                self.signals.push(("BTN:PRIMARY".into(), p.barrel));
            }
            #[cfg(target_os = "linux")]
            if !reader_verify && p.secondary != self.direct_secondary {
                self.direct_secondary = p.secondary;
                self.signals.push(("BTN:SECONDARY".into(), p.secondary));
            }
            let edge = self.direct_contact.observe(p.down);
            if let Some(edge) = edge {
                let phase = match edge {
                    Edge::Down => Phase::Down,
                    Edge::Move => Phase::Move,
                    Edge::Up => Phase::Up,
                    Edge::Cancel => Phase::Cancel,
                };
                self.tablet_down = matches!(phase, Phase::Down | Phase::Move);
                self.tablet_stroke = self.tablet_down;
                self.direct_anchor = self.tablet_down.then_some(p);
                self.push(out, phase, pos, p.pressure, Source::Stift);
                if let Some(s) = out.samples.last_mut() {
                    s.time_ms = Some(p.time_ms);
                    s.captured_at = Some(p.captured);
                }
                self.last_sample = Some(p.received);
            }
        }
        self.direct_packets = packets;
        true
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub fn overlay_scope(&self) -> Option<crate::pen_direct::OverlayScope> {
        Some(self.direct.as_ref()?.overlay_scope(
            self.direct_anchor?,
            self.direct_generation,
            self.direct_target?,
        ))
    }

    /// Before egui's hit testing: the Linux tablet operates the same widgets as mouse/Windows pen.
    pub fn prepare_raw(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(target_os = "ios")]
        {
            // UIKit explicitly marks Pencil contacts in our winit adapter.
            // Keep identity through End/Cancel, independent of pressure.
            self.pen_ids.clear();
            self.pen_ids.extend(crate::ios::pencil_ids(raw));
        }
        self.signals.clear();
        self.hover.clear();
        let mut tablet = PenFrame {
            samples: std::mem::take(&mut self.spare_samples),
            near: false,
        };
        #[cfg(windows)]
        let raw_buttons_were_near = self.raw_buttons_near;
        #[cfg(target_os = "linux")]
        self.drain_tablet(_ctx.zoom_factor());
        #[cfg(any(windows, target_os = "linux"))]
        let direct = self.poll_direct(_ctx, raw, &mut tablet);
        #[cfg(not(any(windows, target_os = "linux")))]
        let direct = false;
        #[cfg(windows)]
        if let Some(driver) = &mut self.windows {
            let state = driver.state();
            state.direct = direct;
            self.windows_timing = state.timing.take();
            self.pen_ids.clone_from(&state.pens);
            if direct {
                state.discard();
            } else {
                let scale = _ctx.pixels_per_point();
                self.hover
                    .extend(state.hover.drain(..).map(|hover| HoverPoint {
                        pos: hover.pos / scale,
                        ..hover
                    }));
                let raw_buttons_own_contact = self.raw_buttons_near || raw_buttons_were_near;
                self.signals
                    .extend(state.signals.drain(..).filter(|(signal, _)| {
                        !raw_buttons_own_contact
                            || !matches!(signal.as_str(), "BTN:PRIMARY" | "BTN:SECONDARY")
                    }));
                self.eraser = state.eraser;
                self.tablet_near = state.near;
                self.tablet_pos = state.pos / _ctx.pixels_per_point();
                let overflow = state.samples.take_into(&mut tablet.samples);
                for sample in &mut tablet.samples {
                    sample.pos = sample.pos / _ctx.pixels_per_point();
                }
                if overflow {
                    self.discontinuities += 1;
                    self.cancel(&mut tablet);
                }
                if let Some(last) = tablet.samples.last() {
                    self.tablet_stroke = matches!(last.phase, Phase::Down | Phase::Move);
                    self.tablet_down = self.tablet_stroke;
                    self.pointer_pos = last.pos;
                    self.pressure = last.pressure;
                    self.source = Source::Stift;
                    self.last_sample = last.captured_at;
                    self.samples_total += tablet.samples.len() as u64;
                }
            }
        }
        if !direct {
            self.poll_tablet(&mut tablet);
        }
        #[cfg(target_os = "linux")]
        {
            crate::native_latency::set_raw_pen_active(direct);
            if direct {
                self.tablet_packets.clear();
                self.wayland.lost = false;
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if !raw.focused {
                crate::web::cancel_pen();
            }
            let (samples, near, eraser, signals, pos) = crate::web::drain_pen();
            tablet.samples = samples;
            self.tablet_near = near;
            self.eraser = eraser;
            self.signals.extend(signals);
            self.tablet_pos = pos;
            if let Some(sample) = tablet.samples.last() {
                self.source = Source::Stift;
                self.pressure = sample.pressure;
                self.last_sample = Some(Instant::now());
                self.samples_total += tablet.samples.len() as u64;
            }
        }
        self.release_silent_pen(raw, &mut tablet, Instant::now());
        self.replace_pointer_contact(&mut tablet);
        self.tablet_widgets(raw, &tablet);
        self.pending = tablet;
    }

    /// A pen that has not reported anything for [`PEN_SILENT`] cannot keep holding the mouse and the fingers
    /// hostage. While the pen is near, mouse and touch events are filtered out (palm rejection). If the "pen left"
    /// report gets lost (raw device asleep, compositor event missing), proximity would stay on and every click and
    /// touch would be ignored until a restart (user report 2026-11-20: after about 40 minutes nothing could be clicked
    /// any more). The first real mouse click, wheel turn or finger touch after the silence counts as "the pen is gone";
    /// a running pen stroke ends like a cancelled one, its ink stays.
    fn release_silent_pen(&mut self, raw: &egui::RawInput, tablet: &mut PenFrame, now: Instant) {
        let alive = !tablet.samples.is_empty()
            || !self.hover.is_empty()
            || self.tablet_pos != self.pen_seen_pos
            || !(self.tablet_near || self.tablet_stroke);
        if alive {
            self.pen_seen = now;
            self.pen_seen_pos = self.tablet_pos;
            return;
        }
        let other_input = raw.events.iter().any(|event| match event {
            Event::PointerButton { pressed: true, .. } | Event::MouseWheel { .. } => true,
            Event::Touch {
                id,
                phase: TouchPhase::Start,
                ..
            } => !self.pen_ids.contains(&id.0),
            _ => false,
        });
        if !other_input || now.saturating_duration_since(self.pen_seen) < PEN_SILENT {
            return;
        }
        self.cancel(tablet);
        // The Windows driver reports its proximity anew every pass.
        #[cfg(windows)]
        if let Some(driver) = &mut self.windows {
            driver.state().near = false;
        }
        self.silent_releases += 1;
        self.pen_seen = now;
    }

    pub fn recycle(&mut self, mut frame: PenFrame) {
        frame.samples.clear();
        self.spare_samples = frame.samples;
    }

    /// Desktop: where the stylus hovers above the tablet without touching it (screen points). `None` while it touches,
    /// is away, or a finger drives the pointer. Android reports its hover separately (`kritzel_pen_hover`).
    pub fn hover_pos(&self) -> Option<Pos2> {
        // Android: the hover arrives as `kritzel_pen_hover`, `tablet_pos` is not kept up to date there.
        (!cfg!(target_os = "android")
            && self.tablet_near
            && !self.tablet_down
            && !self.tablet_stroke
            && self.active_touch.is_none())
        .then_some(self.tablet_pos)
    }

    pub fn paint_cursor(
        &mut self,
        ctx: &egui::Context,
        color: impl FnOnce(Pos2) -> Option<egui::Color32>,
    ) {
        let pos = self.tablet_pos;
        let position =
            (self.tablet_near && self.active_touch.is_none() && ctx.content_rect().contains(pos))
                .then_some(pos);
        let (focused, pressed) = if position.is_some() {
            ctx.input(|input| {
                (
                    input.focused,
                    self.tablet_stroke || input.pointer.primary_down(),
                )
            })
        } else {
            (false, false)
        };
        #[cfg(target_os = "linux")]
        let software_cursor = self.tablet.is_some();
        #[cfg(not(target_os = "linux"))]
        let software_cursor = false;
        let tool_cursor = focused
            && !pressed
            && !software_cursor
            && ctx.output(|out| {
                !matches!(
                    out.cursor_icon,
                    egui::CursorIcon::Default | egui::CursorIcon::None
                )
            });
        let hidden = focused && !tool_cursor;
        #[cfg(windows)]
        if let Some(driver) = &mut self.windows {
            driver.hide_stylus_cursor(hidden);
        }
        if !hidden {
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::None);
        #[cfg(target_os = "linux")]
        let on_cursor_plane = crate::cursor_tip_linux::shows_hover();
        #[cfg(not(target_os = "linux"))]
        let on_cursor_plane = false;
        if !pressed
            && !on_cursor_plane
            && let Some(pos) = position
            && let Some(fill) = color(pos)
        {
            let outline = if fill.r().max(fill.g()).max(fill.b()) > 160 {
                egui::Color32::from_black_alpha(160)
            } else {
                egui::Color32::from_white_alpha(160)
            };
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("pen_cursor"),
            ))
            .circle(pos, 2.5, fill, egui::Stroke::new(0.75, outline));
        }
    }

    fn replace_pointer_contact(&mut self, tablet: &mut PenFrame) {
        if (self.mouse_down || self.active_touch.is_some())
            && tablet.samples.iter().any(|s| s.phase == Phase::Down)
        {
            tablet.samples.insert(
                0,
                Sample {
                    time_ms: None,
                    captured_at: Some(Instant::now()),
                    phase: Phase::Cancel,
                    src: Source::Touch,
                    pos: self.pointer_pos,
                    pressure: 0.,
                },
            );
            self.mouse_down = false;
            self.active_touch = None;
        }
    }

    fn tablet_widgets(&mut self, raw: &mut egui::RawInput, tablet: &PenFrame) {
        #[cfg(windows)]
        if self.direct_active
            && raw
                .events
                .iter()
                .any(|e| matches!(e, Event::Touch{id,..} if self.pen_ids.contains(&id.0)))
        {
            raw.events.retain(|e| {
                !matches!(e, Event::Touch{id,..} if self.pen_ids.contains(&id.0))
                    && !matches!(
                        e,
                        Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone
                    )
            });
        }
        if self.tablet_near
            && !self.tablet_stroke
            && tablet.samples.is_empty()
            && (self.active_touch.is_some()
                || raw.events.iter().any(|event| {
                    matches!(event, Event::Touch { id, .. } if !self.pen_ids.contains(&id.0))
                }))
        {
            // Hover alone must not swallow a real finger or move its promoted pointer.
            self.widget_pointer = None;
            return;
        }
        if self.tablet_near || !tablet.samples.is_empty() {
            raw.events.retain(|e| {
                if let Event::Touch {
                    id,
                    phase: TouchPhase::End | TouchPhase::Cancel,
                    ..
                } = e
                {
                    // Clear fingers egui already knew before the pen interrupted them.
                    return !self.pen_ids.contains(&id.0);
                }
                !matches!(
                    e,
                    Event::PointerMoved(_)
                        | Event::PointerButton { .. }
                        | Event::PointerGone
                        | Event::Touch { .. }
                )
            });
            for s in &tablet.samples {
                // Every event makes egui run two more passes, i.e. three per report. While writing no
                // widget depends on them; the stroke runs via the samples. Start and end stay visible.
                #[cfg(not(target_arch = "wasm32"))]
                if self.inking && s.phase == Phase::Move {
                    continue;
                }
                raw.events.push(Event::Touch {
                    device_id: egui::TouchDeviceId(u64::MAX),
                    id: egui::TouchId(1),
                    phase: match s.phase {
                        Phase::Down => TouchPhase::Start,
                        Phase::Move => TouchPhase::Move,
                        Phase::Up => TouchPhase::End,
                        Phase::Cancel => TouchPhase::Cancel,
                    },
                    pos: s.pos,
                    force: Some(s.pressure),
                });
                raw.events.push(Event::PointerMoved(s.pos));
                if matches!(s.phase, Phase::Down | Phase::Up | Phase::Cancel) {
                    raw.events.push(Event::PointerButton {
                        pos: s.pos,
                        button: PointerButton::Primary,
                        pressed: s.phase == Phase::Down,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            if let Some(last) = tablet.samples.last() {
                self.widget_pointer = Some(last.pos);
            }
            // Every event makes egui request the next pass immediately. Without real motion
            // the UI would otherwise spin idly while the pen is nearby.
            if self.tablet_near
                && tablet.samples.is_empty()
                && self
                    .widget_pointer
                    .is_none_or(|seen| seen.distance(self.tablet_pos) >= POINTER_STEP)
            {
                raw.events.push(Event::PointerMoved(self.tablet_pos));
                self.widget_pointer = Some(self.tablet_pos);
            }
        } else {
            self.widget_pointer = None;
        }
    }

    /// `true`: this pass has nothing new to show and needs no frame.
    ///
    /// Only concerns pen proximity. egui appends a second pass to every pen event, which would otherwise draw a full
    /// frame without new data. After `refresh` at the latest a frame is produced again: so with a gap in
    /// the reports the tip stays current, and a skipped frame can never get stuck.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn quiet_pass(&mut self, ctx: &egui::Context) -> bool {
        self.quiet_pass_at(ctx, Instant::now())
    }

    /// Like [`Self::quiet_pass`] with a given time (so tests run independently of machine load).
    #[cfg(not(target_arch = "wasm32"))]
    fn quiet_pass_at(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        let refresh = if self.tablet_stroke {
            crate::native_latency::contact_refresh()
        } else if self.tablet_near {
            HOVER_REFRESH
        } else {
            self.last_image = None;
            return false;
        };
        let idle = ctx.current_pass_index() == 0
            && !self.pass_samples
            && ctx.input(|i| i.events.is_empty());
        if idle
            && let Some(since) = self.last_image.map(|last| now.duration_since(last))
            && since < refresh
        {
            ctx.request_repaint_after(refresh - since);
            return true;
        }
        self.last_image = Some(now);
        // Without an event to egui nothing runs on by itself any more. If points stop coming, a frame still comes.
        if self.tablet_stroke {
            ctx.request_repaint_after(refresh);
        }
        false
    }

    /// Number of detected tablets/pens (for display).
    pub fn devices(&self) -> (usize, usize) {
        #[cfg(target_os = "linux")]
        {
            self.tablet.as_ref().map_or((0, 0), |m| m.devices())
        }
        #[cfg(not(target_os = "linux"))]
        {
            (0, 0)
        }
    }

    pub fn backend(&self) -> String {
        #[cfg(any(windows, target_os = "linux"))]
        if self.direct_active
            && let Some(reader) = &self.direct
        {
            return reader.label.into();
        }
        #[cfg(target_os = "linux")]
        {
            let backend = self.tablet.as_ref().map_or_else(
                || "winit (X11/Fallback)".into(),
                |_| "Wayland Tablet · eigener Eingabethread".to_owned(),
            );
            if self
                .direct
                .as_ref()
                .is_some_and(|reader| !reader.tracks_position)
            {
                format!("{backend} · Wacom HID-Tasten")
            } else {
                backend
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            "Browser Pointer Events".into()
        }
        #[cfg(windows)]
        {
            if self.windows.is_some() {
                "Windows Pointer + native Historie/QPC".into()
            } else {
                "winit".into()
            }
        }
        #[cfg(not(any(windows, target_os = "linux", target_arch = "wasm32")))]
        {
            "winit".into()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn uses_direct_input(&self) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.direct_active
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            false
        }
    }

    fn push(&mut self, out: &mut PenFrame, phase: Phase, pos: Pos2, pressure: f32, src: Source) {
        if !pos.is_finite() {
            return;
        }
        let pressure = if pressure.is_finite() {
            pressure.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.pointer_pos = pos;
        self.source = src;
        self.pressure = pressure;
        self.samples_total += 1;
        self.last_sample = Some(Instant::now());
        out.samples.push(Sample {
            time_ms: None,
            captured_at: Some(web_time::Instant::now()),
            phase,
            src,
            pos,
            pressure,
        });
    }

    /// Test bench: feed pen points for the next frame as if they came from the device.
    #[cfg(test)]
    pub(crate) fn inject(&mut self, samples: Vec<Sample>, near: bool) {
        self.pending.samples.extend(samples);
        self.tablet_near = near;
    }

    /// Whether a real stylus (not a mouse button or finger touch) is currently hovering or touching.
    /// Unlike `PenFrame::near`, this stays `false` when pressing the mouse button (e.g. on window resize edges).
    /// Only the non-Windows resize-edge test uses it, so it is compiled only there.
    #[cfg(all(test, not(windows)))]
    pub fn stylus_near(&self) -> bool {
        self.tablet_near || self.tablet_down || self.tablet_stroke
    }

    /// Fetches all inputs of this frame.
    pub fn poll(&mut self, ctx: &egui::Context) -> PenFrame {
        // Android: side buttons (also while hovering) and pen key codes from the patched winit.
        #[cfg(target_os = "android")]
        {
            self.signals
                .extend(winit::platform::android::take_stylus_signals());
            // Hovering pen: remember the position for the prediction and for pasting.
            let scale = ctx.pixels_per_point().max(0.1);
            let id = egui::Id::unique("kritzel_pen_hover");
            for (x, y, inside) in winit::platform::android::take_stylus_hover() {
                // Keep `tablet_near` synchronized with Android stylus hover so palm rejection
                // is already active while the S-Pen hovers between strokes.
                self.tablet_near = inside;
                if inside {
                    let pos = pos2(x / scale, y / scale);
                    if self.hover.len() < 64 {
                        self.hover.push(HoverPoint { time_ms: None, pos });
                    }
                    let now = ctx.input(|i| i.time);
                    ctx.data_mut(|d| d.insert_temp(id, (pos, now)));
                } else {
                    ctx.data_mut(|d| d.remove::<(Pos2, f64)>(id));
                }
            }
        }
        let mut out = std::mem::take(&mut self.pending);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pass_samples = !out.samples.is_empty();
        }
        let tablet_frame = self.tablet_near || !out.samples.is_empty();
        let tablet_writing = self.tablet_stroke
            || out.samples.iter().any(|sample| {
                sample.src == Source::Stift && matches!(sample.phase, Phase::Down | Phase::Move)
            });
        ctx.input(|input| {
            let events = &input.events;
            // Also at the end of a touch and with reversed event order
            // skip all mouse events generated from it in this frame.
            let touch_frame = self.active_touch.is_some()
                || events.iter().any(|e| matches!(e, Event::Touch { .. }));
            for ev in events {
                if tablet_frame && !matches!(ev, Event::WindowFocused(false))
                    && !matches!(ev, Event::Touch { id, .. } if !tablet_writing && !self.pen_ids.contains(&id.0))
                {
                    continue;
                }
                if touch_frame
                    && matches!(
                        ev,
                        Event::PointerButton { .. } | Event::PointerMoved(_) | Event::PointerGone
                    )
                {
                    continue;
                }
                self.handle_egui(&mut out, ev);
            }
        });
        out.near =
            self.tablet_near || self.tablet_down || self.active_touch.is_some() || self.mouse_down;
        out
    }

    fn cancel(&mut self, out: &mut PenFrame) {
        if self.mouse_down || self.active_touch.is_some() || self.tablet_stroke {
            self.push(out, Phase::Cancel, self.pointer_pos, 0.0, self.source);
        }
        self.active_touch = None;
        self.mouse_down = false;
        self.tablet_near = false;
        self.tablet_down = false;
        self.tablet_stroke = false;
        self.eraser = false;
        self.tilt = None;
        self.signals.push(("BTN:PRIMARY".into(), false));
        #[cfg(target_os = "linux")]
        {
            self.direct_secondary = false;
            self.signals.push(("BTN:SECONDARY".into(), false));
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn poll_tablet(&mut self, _out: &mut PenFrame) {}

    /// Reads the compositor on every pass: even when the raw path draws, it stays the reference for its mapping.
    #[cfg(target_os = "linux")]
    fn drain_tablet(&mut self, scale: f32) {
        self.wayland.poses.clear();
        let Some(reader) = self.tablet.as_ref() else {
            return;
        };
        let (overflow, error) = reader.drain(&mut self.tablet_packets);
        self.wayland.lost |= overflow;
        if error.is_some() {
            self.wayland.failure = error;
        }
        self.read_compositor_view(scale);
    }

    #[cfg(target_os = "linux")]
    fn read_compositor_view(&mut self, scale: f32) {
        use crate::pen_tablet::Event;
        for packet in &mut self.tablet_packets {
            match &mut packet.event {
                Event::In { wacom } => {
                    self.wayland.tool = Some(packet.tool);
                    self.wayland.wacom = *wacom;
                    self.wayland.near = true;
                }
                Event::Down => {
                    self.wayland.tool = Some(packet.tool);
                    self.wayland.near = true;
                    self.wayland.down = true;
                }
                Event::Up => self.wayland.down = false,
                Event::Out | Event::Removed => {
                    self.wayland.tool = None;
                    self.wayland.wacom = false;
                    self.wayland.near = false;
                    self.wayland.down = false;
                }
                Event::Pose { position, .. } => {
                    position[0] /= scale;
                    position[1] /= scale;
                    if self.wayland.tool == Some(packet.tool) {
                        self.wayland
                            .poses
                            .push((pos2(position[0], position[1]), packet.received_at));
                    }
                }
                Event::Button { .. } | Event::Frame(_) => {}
            }
        }
    }

    /// Pairs the compositor's new positions with the raw reports of the same time and derives the window position from
    /// them.
    #[cfg(target_os = "linux")]
    fn observe_window_origin(
        &mut self,
        calibration: kritzel_core::direct_pen::Calibration,
        size: Option<egui::Vec2>,
        pixels_per_point: f32,
    ) {
        for reading in &self.direct_packets {
            if self.direct_recent.len() == 16 {
                self.direct_recent.pop_front();
            }
            self.direct_recent.push_back(*reading);
        }
        let Some(size) = size else {
            return;
        };
        let place = |reading: &crate::pen_direct::Reading| {
            let [x, y] = calibration.map(reading.unit)?;
            Some(egui::vec2(x * size.x, y * size.y))
        };
        for &(point, received) in &self.wayland.poses {
            if let Some(origin) = self.window_origin.get() {
                let nearest = self
                    .direct_recent
                    .iter()
                    .filter(|reading| reading.near)
                    .filter_map(place)
                    .map(|on_display| (origin + on_display).distance(point))
                    .min_by(f32::total_cmp);
                if let Some(nearest) = nearest {
                    self.window_origin.confirm(nearest, point);
                }
                continue;
            }
            let gap = |reading: &crate::pen_direct::Reading| {
                received
                    .saturating_duration_since(reading.received)
                    .max(reading.received.saturating_duration_since(received))
            };
            let Some(index) = (0..self.direct_recent.len())
                .filter(|index| self.direct_recent[*index].near)
                .min_by_key(|index| gap(&self.direct_recent[*index]))
                .filter(|index| gap(&self.direct_recent[*index]).as_millis() <= 12)
            else {
                continue;
            };
            if let Some(on_display) = place(&self.direct_recent[index])
                && let Some(before) = index
                    .checked_sub(1)
                    .and_then(|before| place(&self.direct_recent[before]))
            {
                self.window_origin.learn(
                    (point - on_display).to_vec2(),
                    (on_display - before).length(),
                    pixels_per_point,
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn poll_tablet(&mut self, out: &mut PenFrame) {
        if std::mem::take(&mut self.wayland.lost) || self.wayland.failure.is_some() {
            self.discontinuities += 1;
            self.cancel(out);
            self.tablet_tool = None;
            self.tablet_packets.clear();
        }
        if let Some(error) = self.wayland.failure.take() {
            self.tablet_error = Some(error);
            self.tablet = None;
            return;
        }
        if self.tablet.is_some() {
            self.consume_tablet(out);
        }
    }

    #[cfg(any(target_os = "linux", test))]
    fn consume_tablet(&mut self, out: &mut PenFrame) {
        use crate::pen_tablet::Event;
        let mut packets = std::mem::take(&mut self.tablet_packets);
        let mut frame_start = out.samples.len();
        for packet in packets.drain(..) {
            if self.tablet_tool.is_none() && matches!(packet.event, Event::In { .. } | Event::Down)
            {
                self.tablet_tool = Some(packet.tool);
            }
            if self.tablet_tool != Some(packet.tool) {
                continue;
            }
            match packet.event {
                Event::In { wacom } => {
                    self.tablet_wacom = wacom;
                    self.tablet_near = true;
                    self.eraser = packet.eraser;
                    // Second button as a tool switch. Leaving it resolves `cancel` again.
                    if packet.eraser && !(self.raw_buttons_near && wacom) {
                        self.signals.push(("BTN:SECONDARY".into(), true));
                    }
                }
                Event::Down => {
                    self.tablet_near = true;
                    self.tablet_down = true;
                    self.eraser = packet.eraser;
                }
                Event::Up => {
                    self.tablet_down = false;
                    if self.tablet_stroke {
                        self.tablet_stroke = false;
                        self.push(out, Phase::Up, self.tablet_pos, 0., Source::Stift);
                        out.samples.last_mut().unwrap().captured_at = Some(packet.received_at);
                    }
                }
                Event::Out | Event::Removed => {
                    self.cancel(out);
                    if matches!(packet.event, Event::Removed) {
                        self.tablet_tool = None;
                    }
                }
                Event::Pose {
                    position,
                    pressure,
                    tilt,
                } => {
                    let pos = pos2(position[0], position[1]);
                    if !pos.is_finite() {
                        continue;
                    }
                    self.tilt = tilt;
                    self.pressure = pressure;
                    self.tablet_pos = pos;
                    if !self.tablet_down && self.hover.len() < 64 {
                        self.hover.push(HoverPoint { time_ms: None, pos });
                    }
                    // On lift-off the compositor first reports pressure 0 and only then `up`. In the raw report that is
                    // already no contact.
                    if self.tablet_down && pressure > 0. {
                        let phase = if self.tablet_stroke {
                            Phase::Move
                        } else {
                            Phase::Down
                        };
                        self.tablet_stroke = true;
                        self.push(out, phase, pos, pressure, Source::Stift);
                        out.samples.last_mut().unwrap().captured_at = Some(packet.received_at);
                    }
                }
                Event::Frame(tick) => {
                    let time = tick.map(|tick| self.tablet_clock.observe(tick).unwrap_or(f64::NAN));
                    #[cfg(target_os = "linux")]
                    let stamped = tick.and_then(|tick| {
                        crate::native_latency::kernel_instant(tick, packet.received_at)
                    });
                    #[cfg(not(target_os = "linux"))]
                    let stamped = None;
                    for sample in &mut out.samples[frame_start..] {
                        sample.time_ms = time;
                        sample.captured_at = stamped.or(sample.captured_at);
                    }
                    if let Some(hover) = self.hover.last_mut() {
                        hover.time_ms = hover.time_ms.or(time);
                    }
                    frame_start = out.samples.len();
                    if !self.tablet_near {
                        self.tablet_tool = None;
                        self.tablet_wacom = false;
                    }
                }
                Event::Button { signal, pressed } => {
                    if !(self.raw_buttons_near
                        && self.tablet_wacom
                        && matches!(signal.as_str(), "BTN:PRIMARY" | "BTN:SECONDARY"))
                    {
                        self.signals.push((signal, pressed));
                    }
                }
            }
        }
        self.tablet_packets = packets;
    }

    fn handle_egui(&mut self, out: &mut PenFrame, ev: &Event) {
        match *ev {
            Event::Touch {
                device_id,
                id,
                phase,
                pos,
                force,
            } => {
                // Android: the pen buttons sit in bits 34/35 of the ID (patched winit); report them as signals
                // and strip them from the ID, so the contact stays the same during the stroke.
                let id = if cfg!(target_os = "android") {
                    egui::TouchId(id.0 & !(3u64 << 34))
                } else {
                    id
                };
                let contact = (device_id, id);
                let pos = if pos.is_finite() {
                    pos
                } else if matches!(phase, TouchPhase::End | TouchPhase::Cancel)
                    && self.active_touch == Some(contact)
                {
                    self.pointer_pos
                } else {
                    return;
                };
                let pr = force.unwrap_or(0.5);
                // Android: the patched winit puts the tool type into the upper bits of the ID.
                let android_tool = if cfg!(target_os = "android") {
                    id.0 >> 32
                } else {
                    0
                };
                if phase == TouchPhase::Start && cfg!(target_os = "android") {
                    self.eraser = android_tool == 2;
                }
                let src = if android_tool != 0 || self.pen_ids.contains(&id.0) {
                    Source::Stift
                } else {
                    Source::Touch
                };
                match phase {
                    TouchPhase::Start
                        if self.active_touch.is_none()
                            || src == Source::Stift && self.source != Source::Stift =>
                    {
                        if self.mouse_down || self.active_touch.is_some() {
                            self.cancel(out);
                        }
                        self.active_touch = Some(contact);
                        self.push(out, Phase::Down, pos, pr, src);
                    }
                    TouchPhase::Move if self.active_touch == Some(contact) => {
                        self.push(out, Phase::Move, pos, pr, src)
                    }
                    TouchPhase::End | TouchPhase::Cancel if self.active_touch == Some(contact) => {
                        self.active_touch = None;
                        self.push(
                            out,
                            if phase == TouchPhase::Cancel {
                                Phase::Cancel
                            } else {
                                Phase::Up
                            },
                            pos,
                            pr,
                            src,
                        );
                    }
                    _ => {}
                }
            }
            // Touch additionally produces mouse events in egui: these are skipped
            Event::WindowFocused(false) => self.cancel(out),
            _ if self.active_touch.is_some() => {}
            Event::PointerGone => self.cancel(out),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                ..
            } => {
                if pressed && !self.mouse_down {
                    self.mouse_down = true;
                    self.push(out, Phase::Down, pos, 0.5, Source::Maus);
                } else if !pressed && self.mouse_down {
                    self.mouse_down = false;
                    self.push(out, Phase::Up, pos, 0.5, Source::Maus);
                }
            }
            Event::PointerMoved(pos) if self.mouse_down => {
                self.push(out, Phase::Move, pos, 0.5, Source::Maus)
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;
    use crate::pen_tablet::{Event as TabletEvent, Packet};
    use std::time::Duration;

    fn tablet_packet(tool: u64, event: TabletEvent, received_at: Instant) -> Packet {
        Packet {
            tool,
            event,
            eraser: false,
            received_at,
        }
    }

    #[test]
    fn raw_wacom_buttons_replace_only_that_tablets_duplicate_wayland_buttons() {
        let mut input = PenInput::empty();
        input.raw_buttons_near = true;
        let now = Instant::now();
        let button = || TabletEvent::Button {
            signal: "BTN:PRIMARY".into(),
            pressed: true,
        };
        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::In { wacom: true }, now),
            tablet_packet(1, button(), now),
        ];
        let mut out = PenFrame::default();
        input.consume_tablet(&mut out);
        assert!(input.signals.is_empty());
        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::Out, now),
            tablet_packet(1, TabletEvent::Frame(None), now),
            tablet_packet(2, TabletEvent::In { wacom: false }, now),
            tablet_packet(2, button(), now),
        ];
        input.consume_tablet(&mut out);
        assert_eq!(input.signals.last(), Some(&("BTN:PRIMARY".into(), true)));
    }

    #[test]
    fn reader_batch_preserves_frame_times_age_and_ignores_other_tools() {
        let mut input = PenInput::empty();
        let earlier = Instant::now() - std::time::Duration::from_millis(40);
        let pose = |x| TabletEvent::Pose {
            position: [x, 20.],
            pressure: 0.7,
            tilt: Some([0.1, 0.2]),
        };
        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::In { wacom: false }, earlier),
            tablet_packet(1, TabletEvent::Down, earlier),
            tablet_packet(1, pose(10.), earlier),
            tablet_packet(1, TabletEvent::Frame(Some(u32::MAX - 2)), earlier),
            tablet_packet(2, TabletEvent::In { wacom: false }, earlier),
            tablet_packet(2, TabletEvent::Down, earlier),
            tablet_packet(2, pose(900.), earlier),
            tablet_packet(2, TabletEvent::Up, earlier),
            tablet_packet(1, pose(30.), earlier),
            tablet_packet(
                1,
                TabletEvent::Button {
                    signal: "BTN:PRIMARY".into(),
                    pressed: true,
                },
                earlier,
            ),
            tablet_packet(1, TabletEvent::Frame(Some(5)), earlier),
            tablet_packet(1, TabletEvent::Up, earlier),
            tablet_packet(1, TabletEvent::Out, earlier),
            tablet_packet(1, TabletEvent::Frame(Some(6)), earlier),
        ];
        let mut out = PenFrame::default();
        input.consume_tablet(&mut out);
        assert_eq!(
            out.samples.iter().map(|s| s.phase).collect::<Vec<_>>(),
            [Phase::Down, Phase::Move, Phase::Up]
        );
        assert_eq!(
            out.samples[1].time_ms.unwrap() - out.samples[0].time_ms.unwrap(),
            8.
        );
        assert_eq!(out.samples[1].pos, pos2(30., 20.));
        assert_eq!(out.samples[1].captured_at, Some(earlier));
        assert!(!input.tablet_down);
        assert_eq!(input.tablet_tool, None);
    }

    #[test]
    fn unplugging_tablet_cancels_contact_without_a_ghost_continuation() {
        let mut input = PenInput::empty();
        let now = Instant::now();
        let pose = || TabletEvent::Pose {
            position: [10., 20.],
            pressure: 0.5,
            tilt: None,
        };
        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::Down, now),
            tablet_packet(1, pose(), now),
            tablet_packet(1, TabletEvent::Frame(Some(10)), now),
            tablet_packet(1, TabletEvent::Removed, now),
            tablet_packet(1, pose(), now),
        ];
        let mut out = PenFrame::default();
        input.consume_tablet(&mut out);
        assert_eq!(
            out.samples.iter().map(|s| s.phase).collect::<Vec<_>>(),
            [Phase::Down, Phase::Cancel]
        );
        assert!(!input.tablet_stroke);
    }

    #[test]
    fn native_pen_cancels_an_existing_touch_before_its_down() {
        let mut input = PenInput::empty();
        input.active_touch = Some((egui::TouchDeviceId(2), egui::TouchId(8)));
        let mut out = PenFrame::default();
        input.push(&mut out, Phase::Down, pos2(10., 20.), 0.6, Source::Stift);
        input.replace_pointer_contact(&mut out);
        assert_eq!(
            out.samples.iter().map(|s| s.phase).collect::<Vec<_>>(),
            [Phase::Cancel, Phase::Down]
        );
        assert!(input.active_touch.is_none());
    }

    #[test]
    fn pen_hover_keeps_two_real_touches_and_writing_only_keeps_their_releases() {
        let mut input = PenInput::empty();
        input.tablet_near = true;
        let touch = |id, phase| Event::Touch {
            device_id: egui::TouchDeviceId(2),
            id: egui::TouchId(id),
            phase,
            pos: pos2(20.0, 30.0),
            force: None,
        };
        let first = touch(8, TouchPhase::Start);
        let second = touch(9, TouchPhase::Start);
        let pointer = Event::PointerMoved(pos2(20.0, 30.0));
        let mut raw = egui::RawInput {
            events: vec![first.clone(), second.clone(), pointer.clone()],
            ..Default::default()
        };
        input.tablet_widgets(&mut raw, &PenFrame::default());
        assert_eq!(raw.events, [first, second, pointer]);
        input.tablet_stroke = true;
        let release = touch(8, TouchPhase::End);
        raw.events = vec![touch(9, TouchPhase::Move), release.clone()];
        input.tablet_widgets(&mut raw, &PenFrame::default());
        assert!(raw.events.contains(&release));
        assert!(!raw.events.contains(&touch(9, TouchPhase::Move)));
    }
    #[cfg(target_os = "linux")]
    fn raw_reading(x: f32, y: f32, received: Instant) -> crate::pen_direct::Reading {
        crate::pen_direct::Reading {
            seq: 0,
            unit: [x, y],
            pressure: 0.,
            near: true,
            down: false,
            eraser: false,
            barrel: false,
            secondary: false,
            time_ms: 0.,
            received,
            captured: received,
            gap: false,
            tail: Default::default(),
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_compositor_stays_readable_while_the_raw_path_draws() {
        use crate::pen_tablet::Event as TabletEvent;
        let now = Instant::now();
        let mut input = PenInput::empty();
        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::In { wacom: true }, now),
            tablet_packet(
                1,
                TabletEvent::Pose {
                    position: [20., 40.],
                    pressure: 0.,
                    tilt: None,
                },
                now,
            ),
            tablet_packet(1, TabletEvent::Down, now),
        ];
        input.read_compositor_view(2.);
        assert!(input.wayland.near && input.wayland.down);
        assert_eq!(input.wayland.tool, Some(1));
        assert_eq!(input.wayland.poses, [(pos2(10., 20.), now)]);

        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::Up, now),
            tablet_packet(1, TabletEvent::Out, now),
        ];
        input.read_compositor_view(2.);
        assert!(!input.wayland.near && !input.wayland.down);
        assert_eq!(input.wayland.tool, None);
    }

    /// Window at (100, 50), display 1000 x 500. The compositor reports the same report 3 ms after the raw path.
    #[cfg(target_os = "linux")]
    #[test]
    fn hover_reports_from_both_sources_locate_the_window() {
        let start = Instant::now();
        let mut input = PenInput::empty();
        let window = pos2(100., 50.);
        let display = egui::vec2(1000., 500.);
        for i in 0..8u32 {
            let raw_at = start + std::time::Duration::from_micros(7500 * u64::from(i));
            let x = 0.3 + i as f32 * 0.001;
            input.direct_packets = vec![raw_reading(x, 0.4, raw_at)];
            input.wayland.poses = vec![(
                window + egui::vec2(x * display.x, 0.4 * display.y),
                raw_at + std::time::Duration::from_millis(3),
            )];
            input.observe_window_origin(Default::default(), Some(display), 1.);
        }
        assert_eq!(input.window_origin.get(), Some(window));
    }

    /// While writing, the pen is rarely slow. Fast motion still confirms the mapping by location.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_fast_pen_confirms_a_known_window_even_with_late_reports() {
        let start = Instant::now();
        let mut input = PenInput::empty();
        let window = pos2(100., 50.);
        let display = egui::vec2(1000., 500.);
        let feed = |input: &mut PenInput, i: u32, step: f32, late_reports: u32| {
            let raw_at = start + std::time::Duration::from_micros(7500 * u64::from(i));
            let x = 0.1 + i as f32 * step;
            input.direct_packets = vec![raw_reading(x, 0.4, raw_at)];
            let shown = 0.1 + i.saturating_sub(late_reports) as f32 * step;
            input.wayland.poses = vec![(
                window + egui::vec2(shown * display.x, 0.4 * display.y),
                raw_at,
            )];
            input.observe_window_origin(Default::default(), Some(display), 1.);
        };
        for i in 0..8 {
            feed(&mut input, i, 0.001, 0);
        }
        assert_eq!(input.window_origin.get(), Some(window));
        assert!(!input.window_origin.verified());
        // The compositor lags two reports behind: the time does not match, the location does.
        for i in 8..30 {
            feed(&mut input, i, 0.02, 2);
        }
        assert!(input.window_origin.verified());
        assert_eq!(input.window_origin.get(), Some(window));
    }

    #[test]
    fn the_pressureless_report_before_a_lift_is_not_part_of_the_stroke() {
        use crate::pen_tablet::Event as TabletEvent;
        let now = Instant::now();
        let pose = |x, pressure| TabletEvent::Pose {
            position: [x, 10.],
            pressure,
            tilt: None,
        };
        let mut input = PenInput::empty();
        input.tablet_packets = vec![
            tablet_packet(1, TabletEvent::In { wacom: true }, now),
            tablet_packet(1, TabletEvent::Down, now),
            tablet_packet(1, pose(10., 0.4), now),
            tablet_packet(1, pose(20., 0.5), now),
            tablet_packet(1, pose(30., 0.), now),
            tablet_packet(1, TabletEvent::Up, now),
        ];
        let mut out = PenFrame::default();
        input.consume_tablet(&mut out);
        let phases: Vec<_> = out.samples.iter().map(|s| (s.phase, s.pressure)).collect();
        assert_eq!(
            phases,
            [(Phase::Down, 0.4), (Phase::Move, 0.5), (Phase::Up, 0.)]
        );
        assert_eq!(
            out.samples[2].pos,
            pos2(30., 10.),
            "Das Ende bleibt, wo der Stift war"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_compositor_report_without_a_raw_report_of_that_time_locates_nothing() {
        let start = Instant::now();
        let mut input = PenInput::empty();
        for i in 0..8 {
            let at = start + std::time::Duration::from_millis(i * 40);
            input.direct_packets = vec![raw_reading(0.3, 0.4, at)];
            input.wayland.poses =
                vec![(pos2(400., 250.), at + std::time::Duration::from_millis(20))];
            input.observe_window_origin(Default::default(), Some(egui::vec2(1000., 500.)), 1.);
        }
        assert_eq!(input.window_origin.get(), None);
    }

    #[test]
    fn resting_pen_lets_egui_go_idle() {
        let mut input = PenInput::empty();
        input.tablet_near = true;
        input.tablet_pos = pos2(200., 100.);
        let ctx = egui::Context::default();
        let mut delay = web_time::Duration::ZERO;
        for _ in 0..4 {
            let mut raw = egui::RawInput::default();
            input.tablet_widgets(&mut raw, &PenFrame::default());
            let mut output = ctx.run_ui(raw, |ui| {
                ui.label("Blatt");
            });
            output.textures_delta.clear();
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert_eq!(
            delay,
            web_time::Duration::MAX,
            "egui fordert ohne Änderung weiter Durchläufe an"
        );
    }

    #[test]
    fn hover_tells_egui_about_real_movement_only() {
        fn moves(input: &mut PenInput) -> usize {
            let mut raw = egui::RawInput::default();
            input.tablet_widgets(&mut raw, &PenFrame::default());
            raw.events
                .iter()
                .filter(|event| matches!(event, Event::PointerMoved(_)))
                .count()
        }
        let mut input = PenInput::empty();
        input.tablet_near = true;
        input.tablet_pos = pos2(200., 100.);
        assert_eq!(moves(&mut input), 1, "Beim Eintritt sieht egui den Stift");
        assert_eq!(moves(&mut input), 0);
        input.tablet_pos = pos2(200.05, 100.05);
        assert_eq!(moves(&mut input), 0, "Rauschen bewegt nichts");
        input.tablet_pos = pos2(205., 100.);
        assert_eq!(moves(&mut input), 1);
        // The mouse has moved the pointer elsewhere in the meantime: on return the pen position applies again.
        input.tablet_near = false;
        assert_eq!(moves(&mut input), 0);
        input.tablet_near = true;
        assert_eq!(moves(&mut input), 1);
    }

    #[test]
    fn stroke_samples_always_reach_egui() {
        let mut input = PenInput::empty();
        input.tablet_near = true;
        input.tablet_stroke = true;
        input.tablet_pos = pos2(50., 50.);
        for _ in 0..3 {
            let mut raw = egui::RawInput::default();
            input.tablet_widgets(
                &mut raw,
                &PenFrame {
                    samples: vec![Sample {
                        time_ms: None,
                        captured_at: Some(web_time::Instant::now()),
                        phase: Phase::Move,
                        src: Source::Stift,
                        pos: pos2(50., 50.),
                        pressure: 0.5,
                    }],
                    near: true,
                },
            );
            assert!(
                raw.events
                    .iter()
                    .any(|e| matches!(e, Event::PointerMoved(_)))
            );
            assert!(raw.events.iter().any(|e| matches!(e, Event::Touch { .. })));
        }
    }

    fn sample(phase: Phase) -> Sample {
        Sample {
            time_ms: None,
            captured_at: Some(web_time::Instant::now()),
            phase,
            src: Source::Stift,
            pos: pos2(50., 50.),
            pressure: 0.5,
        }
    }

    /// 133 reports/s would otherwise trigger 400 passes/s: egui follows every event with two more.
    #[test]
    fn while_inking_only_the_ends_of_a_stroke_reach_egui() {
        let mut input = PenInput::empty();
        input.tablet_near = true;
        input.tablet_stroke = true;
        input.inking = true;
        let events = |input: &mut PenInput, phase| {
            let mut raw = egui::RawInput::default();
            input.tablet_widgets(
                &mut raw,
                &PenFrame {
                    samples: vec![sample(phase)],
                    near: true,
                },
            );
            raw.events
        };
        assert!(events(&mut input, Phase::Move).is_empty());
        for phase in [Phase::Down, Phase::Up, Phase::Cancel] {
            let events = events(&mut input, phase);
            assert!(events.iter().any(|e| matches!(e, Event::PointerMoved(_))));
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, Event::PointerButton { .. }))
            );
        }
        // A stroke on a widget stays as before: there the interaction depends on every point.
        input.inking = false;
        assert!(!events(&mut input, Phase::Move).is_empty());
    }

    #[test]
    fn a_new_point_draws_without_any_event_and_a_silent_pen_still_gets_an_image() {
        let ctx = egui::Context::default();
        let mut input = PenInput::empty();
        input.tablet_near = true;
        input.tablet_stroke = true;
        let t0 = Instant::now();
        let pass = |input: &mut PenInput, ms: u64| {
            let mut quiet = false;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                quiet = input.quiet_pass_at(ui.ctx(), t0 + Duration::from_millis(ms));
            });
            output.textures_delta.clear();
            (
                quiet,
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        input.last_image = Some(t0);
        input.pass_samples = true;
        let (quiet, wake) = pass(&mut input, 1);
        assert!(!quiet, "Neue Punkte brauchen ein Bild");
        assert!(wake <= crate::native_latency::contact_refresh());
        // The next pass without points comes by itself and skips the frame until the deadline expires.
        input.pass_samples = false;
        let (quiet, wake) = pass(&mut input, 2);
        assert!(quiet);
        assert!(wake <= crate::native_latency::contact_refresh());
    }

    #[test]
    fn quiet_passes_only_skip_images_near_the_pen_and_never_for_long() {
        let ctx = egui::Context::default();
        let mut input = PenInput::empty();
        // Fixed times at millisecond intervals: the result does not depend on how fast the machine currently is.
        let t0 = Instant::now();
        let tick = std::cell::Cell::new(0_u64);
        let run = |input: &mut PenInput, events: Vec<Event>| {
            let mut quiet = false;
            tick.set(tick.get() + 1);
            let now = t0 + Duration::from_millis(tick.get());
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    quiet = input.quiet_pass_at(ui.ctx(), now);
                },
            );
            output.textures_delta.clear();
            (
                quiet,
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        // Without a pen the pen path never decides.
        assert!(!run(&mut input, Vec::new()).0);
        assert!(!run(&mut input, Vec::new()).0);
        input.tablet_near = true;
        input.tablet_stroke = true;
        let moved = || vec![Event::PointerMoved(pos2(9., 9.))];
        assert!(!run(&mut input, moved()).0, "Neue Punkte zeichnen immer");
        let (quiet, wake) = run(&mut input, Vec::new());
        assert!(quiet, "Der Nachlauf ohne neue Punkte braucht kein Bild");
        assert!(
            wake <= crate::native_latency::contact_refresh(),
            "Bleiben Punkte aus, kommt von selbst ein neues Bild"
        );
        assert!(!run(&mut input, moved()).0);
        // After the deadline a frame is produced even without an event.
        input.last_image = Some(t0 + Duration::from_millis(tick.get()) - HOVER_REFRESH * 2);
        assert!(!run(&mut input, Vec::new()).0);
        // Pen gone: back to normal.
        input.tablet_near = false;
        input.tablet_stroke = false;
        assert!(!run(&mut input, Vec::new()).0);
    }

    #[test]
    fn windows_pen_identity_survives_pressureless_release_and_ignores_palm() {
        let mut input = PenInput::empty();
        input.pen_ids.insert(7);
        let mut out = PenFrame::default();
        let touch = |id, phase| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: pos2(20., 30.),
            force: None,
        };
        input.handle_egui(&mut out, &touch(7, TouchPhase::Start));
        input.handle_egui(&mut out, &touch(8, TouchPhase::Start));
        input.handle_egui(&mut out, &touch(8, TouchPhase::End));
        input.handle_egui(&mut out, &touch(7, TouchPhase::End));
        assert_eq!(out.samples.len(), 2);
        assert!(out.samples.iter().all(|s| s.src == Source::Stift));
        assert_eq!(out.samples[1].phase, Phase::Up);
    }
    #[test]
    fn tablet_contact_clicks_an_egui_icon_without_promoted_mouse() {
        let mut input = PenInput::empty();
        let ctx = egui::Context::default();
        let mut rect = egui::Rect::NOTHING;
        let mut clicked = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            rect = ui.button("Stift auswählen").rect;
        });
        output.textures_delta.clear();
        for phase in [Phase::Down, Phase::Up] {
            let mut raw = egui::RawInput::default();
            input.tablet_widgets(
                &mut raw,
                &PenFrame {
                    samples: vec![Sample {
                        time_ms: None,
                        captured_at: Some(web_time::Instant::now()),
                        phase,
                        src: Source::Stift,
                        pos: rect.center(),
                        pressure: 0.5,
                    }],
                    near: true,
                },
            );
            let mut output = ctx.run_ui(raw, |ui| {
                clicked |= ui.button("Stift auswählen").clicked();
            });
            output.textures_delta.clear();
        }
        assert!(clicked);
    }
}
