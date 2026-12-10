//! Save the WM_POINTER history before winit consumes it. Window thread, not an ink thread.
use crate::pen::{Phase, Sample, Source};
use crate::pen_direct::DirectTarget;
pub use crate::pen_direct::Reference;
use eframe::egui::{Pos2, Rect, pos2, vec2};
use kritzel_core::ink_input::{InputBuffer, IntervalClock, MillisecondClock};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashSet;
use web_time::Instant;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    System::{Performance::*, SystemInformation::GetTickCount},
    UI::{
        Controls::{
            FEEDBACK_PEN_BARRELVISUALIZATION, FEEDBACK_PEN_DOUBLETAP, FEEDBACK_PEN_PRESSANDHOLD,
            FEEDBACK_PEN_RIGHTTAP, FEEDBACK_PEN_TAP, SetWindowFeedbackSetting,
        },
        Input::Pointer::*,
        Shell::*,
        WindowsAndMessaging::*,
    },
};

pub struct State {
    pub pens: HashSet<u64>,
    pub signals: Vec<(String, bool)>,
    pub eraser: bool,
    pub near: bool,
    pub pos: Pos2,
    pub samples: InputBuffer<Sample>,
    pub hover: Vec<crate::pen::HoverPoint>,
    /// The raw reader draws. WM_POINTER then only serves the alignment while hovering.
    pub direct: bool,
    pub history_failures: u64,
    pub timing: Option<super::pen::WindowsTiming>,
    hide_cursor: bool,
    barrel: bool,
    second: bool,
    contact: Option<u32>,
    last: Option<(u32, u64, u32, u32, u32)>,
    clock: MillisecondClock,
    intervals: IntervalClock,
    frequency: f64,
    history: Vec<POINTER_PEN_INFO>,
    reference: Option<(RECT, POINT, usize, bool, Instant)>,
    repaint: Option<eframe::egui::Context>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            pens: HashSet::new(),
            signals: Vec::new(),
            eraser: false,
            near: false,
            pos: Pos2::ZERO,
            samples: InputBuffer::new(4096),
            hover: Vec::with_capacity(64),
            direct: false,
            history_failures: 0,
            timing: None,
            hide_cursor: false,
            barrel: false,
            second: false,
            contact: None,
            last: None,
            clock: Default::default(),
            intervals: Default::default(),
            frequency: 0.,
            history: vec![POINTER_PEN_INFO::default(); 256],
            reference: None,
            repaint: None,
        }
    }
}
impl State {
    pub fn discard(&mut self) {
        self.samples.discard();
        self.signals.clear();
        self.hover.clear();
    }
    fn cancel(&mut self) {
        self.reference = None;
        if self.contact.take().is_some() {
            self.samples.push(Sample {
                time_ms: None,
                captured_at: Some(Instant::now()),
                phase: Phase::Cancel,
                src: Source::Stift,
                pos: self.pos,
                pressure: 0.,
            });
        }
        self.near = false;
        self.hide_cursor = false;
        if self.barrel {
            self.signals.push(("BTN:PRIMARY".into(), false));
        }
        self.barrel = false;
        if self.second {
            self.signals.push(("BTN:SECONDARY".into(), false));
        }
        self.second = false;
        self.eraser = false;
    }
    fn accept(&mut self, info: &POINTER_PEN_INFO, pos: Pos2, captured_at: Instant) {
        let p = &info.pointerInfo;
        if self.contact.is_some_and(|id| id != p.pointerId) || !pos.is_finite() {
            return;
        }
        let key = (
            p.pointerId,
            p.PerformanceCount,
            p.dwTime,
            p.frameId,
            p.pointerFlags,
        );
        if let Some(last) = self.last {
            if last == key {
                return;
            }
            // The frame ID determines packet order. A corrected input clock
            // must not discard current geometry and in particular Up.
            if last.0 == key.0 && key.3.wrapping_sub(last.3) > i32::MAX as u32 {
                return;
            }
        }
        self.last = Some(key);
        self.pos = pos;
        self.near = p.pointerFlags & POINTER_FLAG_INRANGE != 0;
        let phase = if p.pointerFlags & POINTER_FLAG_CANCELED != 0 {
            if self.contact.take().is_none() {
                return;
            }
            Phase::Cancel
        } else if p.pointerFlags & POINTER_FLAG_UP != 0 {
            if self.contact.take() != Some(p.pointerId) {
                return;
            }
            Phase::Up
        } else if p.pointerFlags & POINTER_FLAG_DOWN != 0 {
            if self.contact.is_some() {
                return;
            }
            self.contact = Some(p.pointerId);
            Phase::Down
        } else if p.pointerFlags & POINTER_FLAG_INCONTACT != 0 && self.contact == Some(p.pointerId)
        {
            Phase::Move
        } else {
            if self.contact.is_none() && !self.direct && self.hover.len() < 64 {
                let fine = (p.PerformanceCount > 0 && self.frequency > 0.)
                    .then(|| p.PerformanceCount as f64 * 1000. / self.frequency);
                let coarse = (p.dwTime != 0)
                    .then(|| self.clock.observe(p.dwTime))
                    .flatten();
                self.hover.push(crate::pen::HoverPoint {
                    time_ms: self.intervals.observe(fine, coarse),
                    pos,
                });
            }
            return;
        };
        let fine = (p.PerformanceCount > 0 && self.frequency > 0.)
            .then(|| p.PerformanceCount as f64 * 1000. / self.frequency);
        let coarse = (p.dwTime != 0)
            .then(|| self.clock.observe(p.dwTime))
            .flatten();
        let time_ms = Some(self.intervals.observe(fine, coarse).unwrap_or(f64::NAN));
        let pressure = if info.penMask & PEN_MASK_PRESSURE != 0 {
            (info.pressure as f32 / 1024.).clamp(0., 1.)
        } else {
            0.5
        };
        if !self.samples.push(Sample {
            time_ms,
            captured_at: Some(captured_at),
            phase,
            src: Source::Stift,
            pos,
            pressure,
        }) {
            self.contact = None;
        }
    }
}
pub struct WindowsPen {
    hwnd: HWND,
    state: Box<State>,
}
impl WindowsPen {
    pub fn new(
        window: &impl HasWindowHandle,
        repaint: eframe::egui::Context,
    ) -> Result<Self, String> {
        let RawWindowHandle::Win32(handle) =
            window.window_handle().map_err(|e| e.to_string())?.as_raw()
        else {
            return Err("Kein Windows-Fenster für Stifteingabe.".into());
        };
        let mut driver = Self {
            hwnd: handle.hwnd.get() as HWND,
            state: Box::new(State {
                repaint: Some(repaint),
                ..Default::default()
            }),
        };
        crate::ink_trail::set_window(driver.hwnd as isize);
        // Without Windows rings and tap marks at the pen: they sit as their own layer above the window
        // and can prevent direct flips.
        for feedback in [
            FEEDBACK_PEN_BARRELVISUALIZATION,
            FEEDBACK_PEN_TAP,
            FEEDBACK_PEN_DOUBLETAP,
            FEEDBACK_PEN_PRESSANDHOLD,
            FEEDBACK_PEN_RIGHTTAP,
        ] {
            let enabled: i32 = 0;
            unsafe {
                SetWindowFeedbackSetting(
                    driver.hwnd,
                    feedback,
                    0,
                    size_of::<i32>() as u32,
                    std::ptr::from_ref(&enabled).cast(),
                );
            }
        }
        let mut frequency = 0;
        unsafe {
            QueryPerformanceFrequency(&mut frequency);
        }
        driver.state.frequency = frequency as f64;
        // Stable box; callback and retrieval on the same window thread.
        if unsafe {
            SetWindowSubclass(
                driver.hwnd,
                Some(callback),
                0x4b525a50,
                (&mut *driver.state as *mut State) as usize,
            )
        } == 0
        {
            return Err("Windows-Stifthistorie konnte nicht angebunden werden.".into());
        }
        Ok(driver)
    }
    pub fn state(&mut self) -> &mut State {
        &mut self.state
    }

    pub fn hide_stylus_cursor(&mut self, hide: bool) {
        if hide && !self.state.hide_cursor && self.state.near {
            // Winit may not have a mouse position yet for pure WM_POINTER events.
            unsafe { SetCursor(std::ptr::null_mut()) };
        }
        self.state.hide_cursor = hide;
    }

    pub fn direct_target(&self, ppp: f32) -> Option<(DirectTarget, Reference)> {
        let (display, point, device, hover, received) = self.state.reference?;
        let mut client = RECT::default();
        let mut origin = POINT::default();
        if unsafe {
            GetClientRect(self.hwnd, &mut client) == 0
                || ClientToScreen(self.hwnd, &mut origin) == 0
        } {
            return None;
        }
        let (target, point) = client_mapping(display, client, origin, point, ppp)?;
        Some((
            target,
            Reference {
                device,
                point,
                hover,
                received,
            },
        ))
    }
}
impl Drop for WindowsPen {
    fn drop(&mut self) {
        unsafe {
            RemoveWindowSubclass(self.hwnd, Some(callback), 0x4b525a50);
        }
    }
}

/// HIMETRIC keeps fractions of pixels; ScreenToClient only shifts the origin.
fn physical_position(p: &POINTER_INFO, device: RECT, display: RECT, origin: POINT) -> Pos2 {
    let dx = (device.right - device.left) as f64;
    let dy = (device.bottom - device.top) as f64;
    if dx <= 0. || dy <= 0. {
        return pos2(
            (p.ptPixelLocation.x + origin.x) as f32,
            (p.ptPixelLocation.y + origin.y) as f32,
        );
    }
    pos2(
        (display.left as f64
            + (p.ptHimetricLocation.x - device.left) as f64 * (display.right - display.left) as f64
                / dx
            + origin.x as f64) as f32,
        (display.top as f64
            + (p.ptHimetricLocation.y - device.top) as f64 * (display.bottom - display.top) as f64
                / dy
            + origin.y as f64) as f32,
    )
}

fn client_mapping(
    display: RECT,
    client: RECT,
    origin: POINT,
    point: POINT,
    ppp: f32,
) -> Option<(DirectTarget, Pos2)> {
    if !ppp.is_finite()
        || ppp <= 0.
        || client.right <= client.left
        || client.bottom <= client.top
        || display.right <= display.left
        || display.bottom <= display.top
    {
        return None;
    }
    let local = |x: i32, y: i32| {
        pos2(
            (x as f32 - origin.x as f32) / ppp,
            (y as f32 - origin.y as f32) / ppp,
        )
    };
    let target = DirectTarget {
        viewport: Rect::from_min_size(
            Pos2::ZERO,
            vec2(
                (client.right - client.left) as f32,
                (client.bottom - client.top) as f32,
            ) / ppp,
        ),
        display: Rect::from_min_max(
            local(display.left, display.top),
            local(display.right, display.bottom),
        ),
    };
    Some((target, local(point.x, point.y)))
}

unsafe fn collect(state: &mut State, hwnd: HWND, id: u32) {
    let received_at = Instant::now();
    let mut latest = POINTER_PEN_INFO::default();
    if unsafe { GetPointerPenInfo(id, &mut latest) } == 0 {
        state.history_failures += 1;
        state.cancel();
        return;
    }
    let barrel = latest.penFlags & PEN_FLAG_BARREL != 0;
    if barrel != state.barrel {
        crate::pen_button_diag::log(format_args!("WM_POINTER barrel={barrel}"));
        state.signals.push(("BTN:PRIMARY".into(), barrel));
        state.barrel = barrel;
    }
    // The second button arrives here as the eraser tool. Without an assignment it stays the eraser.
    state.eraser = latest.penFlags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED) != 0;
    if state.eraser != state.second {
        crate::pen_button_diag::log(format_args!("WM_POINTER eraser={}", state.eraser));
        state.signals.push(("BTN:SECONDARY".into(), state.eraser));
        state.second = state.eraser;
    }
    let mut device = RECT::default();
    let mut display = RECT::default();
    let mut origin = POINT::default();
    let mapped = unsafe {
        let mapped =
            GetPointerDeviceRects(latest.pointerInfo.sourceDevice, &mut device, &mut display);
        ScreenToClient(hwnd, &mut origin);
        mapped != 0
    };
    let info = &latest.pointerInfo;
    state.reference = (mapped && !info.sourceDevice.is_null()).then_some((
        display,
        info.ptPixelLocation,
        info.sourceDevice as usize,
        info.pointerFlags & (POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT) == POINTER_FLAG_INRANGE,
        received_at,
    ));
    let mut count = state.history.len() as u32;
    let mut ok =
        unsafe { GetPointerPenInfoHistory(id, &mut count, state.history.as_mut_ptr()) } != 0;
    // Windows may return a larger total despite success.
    if count as usize > state.history.len() && count <= 4096 {
        state
            .history
            .resize(count as usize, POINTER_PEN_INFO::default());
        ok = unsafe { GetPointerPenInfoHistory(id, &mut count, state.history.as_mut_ptr()) } != 0;
    }
    if count as usize > state.history.len() {
        state.history_failures += 1;
        state.cancel();
        return;
    }
    if !ok || count == 0 {
        state.history_failures += 1;
        state.history[0] = latest;
        count = 1;
    }
    let mut counter = 0;
    let tick = unsafe { GetTickCount() };
    let message = unsafe { GetMessageTime() } as u32;
    unsafe {
        QueryPerformanceCounter(&mut counter);
    }
    // Log the Windows clocks separately. The local input stays the
    // measured time of the callback, even with a calibrated QPC value.
    let info = &latest.pointerInfo;
    if info.pointerFlags & (POINTER_FLAG_INCONTACT | POINTER_FLAG_UP | POINTER_FLAG_CANCELED) != 0 {
        state.timing = Some(super::pen::WindowsTiming {
            qpc_age_ms: if counter > 0 && state.frequency > 0. && info.PerformanceCount > 0 {
                (counter as f64 - info.PerformanceCount as f64) * 1000. / state.frequency
            } else {
                f64::NAN
            },
            pointer_tick_age_ms: tick_age(tick, info.dwTime),
            message_tick_age_ms: tick_age(tick, message),
            history_count: count,
        });
    }
    for i in (0..count as usize).rev() {
        let info = state.history[i];
        state.accept(
            &info,
            physical_position(&info.pointerInfo, device, display, origin),
            received_at,
        );
    }
}

fn tick_age(now: u32, then: u32) -> f64 {
    let age = now.wrapping_sub(then);
    if then == 0 || age > i32::MAX as u32 {
        f64::NAN
    } else {
        f64::from(age)
    }
}
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let state = unsafe { &mut *(data as *mut State) };
    if msg == WM_SETCURSOR && l as u16 as u32 == HTCLIENT && state.near && state.hide_cursor {
        unsafe { SetCursor(std::ptr::null_mut()) };
        return 1;
    }
    // No Rust panic may cross the Windows callback boundary.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> bool {
        let id = (w & 0xffff) as u32;
        let mut changed = false;
        if matches!(
            msg,
            WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERENTER
        ) {
            let mut kind = 0;
            if unsafe { GetPointerType(id, &mut kind) } != 0 {
                if kind == PT_PEN {
                    state.pens.insert(id as u64);
                    unsafe {
                        collect(state, hwnd, id);
                    }
                    changed = true;
                } else {
                    state.pens.remove(&(id as u64));
                }
            }
        }
        if msg == WM_KILLFOCUS
            || msg == WM_ENTERSIZEMOVE
            || (matches!(msg, WM_POINTERLEAVE | WM_POINTERCAPTURECHANGED)
                && state.pens.contains(&(id as u64)))
        {
            state.cancel();
            changed = true;
        }
        // In the raw path the reports themselves wake the UI, and only as often as necessary.
        if changed
            && !state.direct
            && let Some(ctx) = &state.repaint
        {
            crate::host::wake_input(ctx);
        }
        // During contact the raw reader counts. Otherwise winit triggers a separate UI pass for every report.
        msg == WM_POINTERUPDATE && state.direct && state.contact.is_some()
    }));
    let handled = result.unwrap_or_else(|_| {
        state.cancel();
        state.history_failures += 1;
        false
    });
    if handled {
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pen_direct::{PositionCheck, Reading};
    use kritzel_core::direct_pen::Calibration;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn hovering(unit: [f32; 2], time: Instant) -> Reading {
        Reading {
            seq: 0,
            unit,
            pressure: 0.,
            near: true,
            down: false,
            eraser: false,
            time_ms: 0.,
            received: time,
            captured: time,
            gap: false,
            tail: Default::default(),
        }
    }

    #[test]
    fn raw_coordinates_follow_the_display_and_client_origin_at_scaled_dpi() {
        let reading = hovering([0.75, 0.6], Instant::now());
        let display = rect(-1920, 0, 0, 1200);
        let client = rect(0, 0, 1400, 820);
        let physical = POINT { x: -480, y: 720 };
        let (first, reference) =
            client_mapping(display, client, POINT { x: -1400, y: 80 }, physical, 1.25).unwrap();
        assert_eq!(first.viewport.size(), vec2(1120., 656.));
        assert_eq!(reference, pos2(736., 512.));
        assert!(
            first
                .position(Calibration::default(), reading)
                .unwrap()
                .distance(reference)
                < 0.001
        );

        let (moved, reference) =
            client_mapping(display, client, POINT { x: -1300, y: 180 }, physical, 1.25).unwrap();
        assert_eq!(reference, pos2(656., 432.));
        assert!(
            moved
                .position(Calibration::default(), reading)
                .unwrap()
                .distance(reference)
                < 0.001
        );
    }

    #[test]
    fn unverified_or_shifted_raw_positions_keep_the_native_pointer_path() {
        let now = Instant::now();
        let target = DirectTarget {
            display: Rect::from_min_size(Pos2::ZERO, vec2(1920., 1200.)),
            viewport: Rect::from_min_size(Pos2::ZERO, vec2(1400., 820.)),
        };
        let calibration = Calibration::default();
        let mut check = PositionCheck::default();
        let a = hovering([0.3, 0.3], now);
        let b = hovering([0.45, 0.5], now);
        let observe = |check: &mut PositionCheck, sample, offset, device| {
            check.observe(
                target,
                calibration,
                Reference {
                    device,
                    point: target.position(calibration, sample).unwrap() + offset,
                    hover: true,
                    received: now,
                },
                Some(sample),
            )
        };
        assert!(!observe(&mut check, a, vec2(120., 100.), 1));
        assert!(!observe(&mut check, a, vec2(120., 100.), 1));
        assert!(!observe(&mut check, a, vec2(0., 0.), 1));
        assert!(!observe(&mut check, b, vec2(0., 0.), 1));
        assert!(observe(&mut check, b, vec2(0., 0.), 1));
        assert!(!observe(&mut check, b, vec2(120., 100.), 1));
        assert!(!observe(&mut check, b, vec2(0., 0.), 2));
    }

    #[test]
    fn new_frame_survives_a_rewound_qpc_including_release() {
        let mut state = State::default();
        let now = Instant::now();
        let mut down = packet(100, POINTER_FLAG_DOWN | POINTER_FLAG_INCONTACT, 500);
        down.pointerInfo.PerformanceCount = 100_000;
        state.accept(&down, pos2(0., 0.), now);
        let mut moved = packet(108, POINTER_FLAG_INCONTACT, 600);
        moved.pointerInfo.PerformanceCount = 200;
        state.accept(&moved, pos2(1., 0.), now);
        state.accept(&down, pos2(0., 0.), now);
        let mut up = packet(116, POINTER_FLAG_UP, 0);
        up.pointerInfo.PerformanceCount = 100;
        state.accept(&up, pos2(2., 0.), now);
        let mut out = Vec::new();
        state.samples.take_into(&mut out);
        assert_eq!(
            out.iter().map(|s| s.phase).collect::<Vec<_>>(),
            [Phase::Down, Phase::Move, Phase::Up]
        );
    }
    fn packet(t: u32, flags: u32, pressure: u32) -> POINTER_PEN_INFO {
        POINTER_PEN_INFO {
            pointerInfo: POINTER_INFO {
                pointerId: 7,
                dwTime: t,
                frameId: t,
                pointerFlags: flags | POINTER_FLAG_INRANGE,
                ..Default::default()
            },
            penMask: PEN_MASK_PRESSURE,
            pressure,
            ..Default::default()
        }
    }
    #[test]
    fn history_keeps_individual_time_pressure_and_one_contact() {
        let mut state = State::default();
        let now = Instant::now();
        let down = packet(100, POINTER_FLAG_DOWN | POINTER_FLAG_INCONTACT, 128);
        state.accept(&down, pos2(1., 2.), now);
        state.accept(&down, pos2(1., 2.), now);
        state.accept(
            &packet(108, POINTER_FLAG_UPDATE | POINTER_FLAG_INCONTACT, 768),
            pos2(3., 4.),
            now,
        );
        state.accept(&packet(116, POINTER_FLAG_UP, 0), pos2(5., 6.), now);
        state.accept(&packet(120, POINTER_FLAG_UPDATE, 0), pos2(6., 7.), now);
        let mut out = Vec::new();
        assert!(!state.samples.take_into(&mut out));
        assert_eq!(
            out.iter().map(|p| p.phase).collect::<Vec<_>>(),
            [Phase::Down, Phase::Move, Phase::Up]
        );
        assert_eq!(
            out.iter().map(|p| p.time_ms).collect::<Vec<_>>(),
            [Some(0.), Some(8.), Some(16.)]
        );
        assert_eq!(
            out.iter().map(|p| p.pressure).collect::<Vec<_>>(),
            [0.125, 0.75, 0.]
        );
    }
    #[test]
    fn capture_loss_cancels_and_does_not_restart_from_moves() {
        let mut state = State::default();
        state.accept(
            &packet(1, POINTER_FLAG_DOWN, 400),
            Pos2::ZERO,
            Instant::now(),
        );
        state.cancel();
        state.accept(
            &packet(2, POINTER_FLAG_UPDATE | POINTER_FLAG_INCONTACT, 400),
            Pos2::ZERO,
            Instant::now(),
        );
        let mut out = Vec::new();
        state.samples.take_into(&mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].phase, Phase::Cancel);
    }
    #[test]
    fn coordinates_keep_subpixels_on_negative_monitor_origins() {
        let p = POINTER_INFO {
            ptHimetricLocation: POINT { x: 125, y: 225 },
            ..Default::default()
        };
        let pos = physical_position(
            &p,
            RECT {
                left: 100,
                top: 200,
                right: 1100,
                bottom: 1200,
            },
            RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
            POINT { x: 1900, y: -10 },
        );
        assert_eq!(pos, pos2(28., 17.));
    }
}
