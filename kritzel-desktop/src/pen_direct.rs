//! Shared native handoff for Raw HID and evdev. The reader knows no document.
use eframe::egui;
use kritzel_core::{
    direct_pen::{Axis, Calibration, ScanClock, WacomReport},
    ink_input::{ClockSync, InputBuffer, prediction_delta_ms},
    predict::{PenPredictor, Trajectory},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};
use web_time::Instant;

#[cfg(target_os = "linux")]
#[path = "pen_direct_linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "pen_direct_windows.rs"]
mod platform;

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub seq: u64,
    pub unit: [f32; 2],
    pub pressure: f32,
    pub near: bool,
    pub down: bool,
    pub eraser: bool,
    #[cfg(target_os = "linux")]
    pub barrel: bool,
    #[cfg(target_os = "linux")]
    pub secondary: bool,
    pub time_ms: f64,
    pub received: Instant,
    /// Estimated sampling time. Lies the transport delay before `received`.
    pub captured: Instant,
    pub gap: bool,
    /// Prediction from this point. The input thread computes it, each frame only queries it.
    pub tail: Trajectory,
}

/// Model millimeters of a device with WCOM4A00 resolution: training scale of the recordings.
const COUNTS_PER_MODEL_MM: f64 = 97.;

pub struct WacomDecoder {
    axes: [Axis; 3],
    clock: ScanClock,
    sync: ClockSync,
    start: Instant,
}

impl WacomDecoder {
    pub fn new(axes: [Axis; 3]) -> Self {
        Self {
            axes,
            clock: ScanClock::default(),
            sync: ClockSync::default(),
            start: Instant::now(),
        }
    }
    pub fn size_mm(&self) -> [f64; 2] {
        [
            self.axes[0].span() / COUNTS_PER_MODEL_MM,
            self.axes[1].span() / COUNTS_PER_MODEL_MM,
        ]
    }
    pub fn decode(&mut self, bytes: &[u8], received: Instant) -> Option<Reading> {
        let r = WacomReport::decode(bytes)?;
        let arrival_ms = received.saturating_duration_since(self.start).as_secs_f64() * 1000.;
        let time_ms = self.clock.observe(r.scan, arrival_ms).unwrap_or(f64::NAN);
        if time_ms.is_nan() {
            self.sync.reset();
        }
        let scan_ms = self.sync.observe(time_ms, arrival_ms).clamp(0., arrival_ms);
        let captured = self.start + std::time::Duration::from_secs_f64(scan_ms / 1000.);
        Some(Reading {
            seq: 0,
            unit: [self.axes[0].unit(r.x.into()), self.axes[1].unit(r.y.into())],
            pressure: self.axes[2].unit(r.pressure.into()),
            near: r.near(),
            down: r.down(),
            eraser: r.eraser(),
            #[cfg(target_os = "linux")]
            barrel: r.barrel(),
            #[cfg(target_os = "linux")]
            secondary: r.second_switch(),
            time_ms,
            received,
            captured,
            gap: false,
            tail: Trajectory::default(),
        })
    }
}

fn six<T: std::str::FromStr>(name: &str) -> Result<Option<[T; 6]>, String> {
    let Some(s) = std::env::var_os(name) else {
        return Ok(None);
    };
    s.to_str()
        .and_then(|v| {
            v.split(',')
                .map(|s| s.trim().parse().ok())
                .collect::<Option<Vec<T>>>()
        })
        .and_then(|values| values.try_into().ok())
        .map(Some)
        .ok_or_else(|| format!("{name} benötigt sechs kommagetrennte Zahlen."))
}

pub fn configured_axes() -> Result<Option<[Axis; 3]>, String> {
    six::<i32>("KRITZEL_HID_AXES")?
        .map(|[x0, x1, y0, y1, p0, p1]| {
            [Axis::new(x0, x1), Axis::new(y0, y1), Axis::new(p0, p1)]
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .and_then(|axes| axes.try_into().ok())
                .ok_or_else(|| "KRITZEL_HID_AXES: Maxima müssen grösser als Minima sein.".into())
        })
        .transpose()
}

pub fn requested_drawing() -> bool {
    // Windows: an unknown pen or a deviating mapping stays on the WM_POINTER path,
    // because the raw points first have to confirm themselves while hovering.
    #[cfg(windows)]
    {
        !matches!(
            std::env::var("KRITZEL_RAW_PEN").as_deref(),
            Ok("0") | Ok("compare")
        )
    }
    #[cfg(target_os = "linux")]
    {
        #[cfg(feature = "ink-lab")]
        if platform::replay_requested() {
            return true;
        }
        explicit_linux_device() || platform::button_device().is_ok_and(|file| file.is_some())
    }
}

/// Device explicitly chosen: the user is responsible for the mapping, Kritzel starts in fullscreen.
#[cfg(target_os = "linux")]
pub fn explicit_linux_device() -> bool {
    std::env::var_os("KRITZEL_EVDEV_PEN").is_some()
        || std::env::var_os("KRITZEL_HIDRAW_PEN").is_some()
}

#[derive(Clone, Copy, PartialEq)]
pub struct DirectTarget {
    pub viewport: egui::Rect,
    pub display: egui::Rect,
}

impl DirectTarget {
    pub fn position(self, calibration: Calibration, reading: Reading) -> Option<egui::Pos2> {
        let [x, y] = calibration.map(reading.unit)?;
        Some(self.display.min + egui::vec2(x * self.display.width(), y * self.display.height()))
    }
}

#[cfg(windows)]
#[derive(Clone, Copy)]
pub struct Reference {
    pub device: usize,
    pub point: egui::Pos2,
    pub hover: bool,
    pub received: Instant,
}

#[cfg(windows)]
impl Reference {
    pub fn trace(self) -> [f64; 3] {
        [
            f64::from(self.point.x),
            f64::from(self.point.y),
            self.received.elapsed().as_secs_f64() * 1000.,
        ]
    }
}

#[cfg(windows)]
#[derive(Default)]
pub struct PositionCheck {
    device: usize,
    previous: Option<Reading>,
    anchor: Option<egui::Pos2>,
    verified: bool,
}

#[cfg(windows)]
impl PositionCheck {
    pub fn observe(
        &mut self,
        target: DirectTarget,
        calibration: Calibration,
        reference: Reference,
        reading: Option<Reading>,
    ) -> bool {
        if self.device != reference.device {
            *self = Self {
                device: reference.device,
                ..Self::default()
            };
        }
        let Some(reading) = reading else {
            return self.verified;
        };
        let previous = self.previous.replace(reading);
        if reference.hover
            && reading.near
            && !reading.down
            && reference
                .received
                .saturating_duration_since(reading.received)
                .max(
                    reading
                        .received
                        .saturating_duration_since(reference.received),
                )
                .as_millis()
                <= 12
            && let Some(pos) = target.position(calibration, reading)
            && target.viewport.contains(pos)
            && previous
                .filter(|p| p.near && !p.down)
                .and_then(|p| target.position(calibration, p))
                .is_some_and(|p| p.distance(pos) <= 3.)
        {
            let error = pos.distance(reference.point);
            if error > 8. {
                self.anchor = None;
                self.verified = false;
            } else if error <= 4. {
                let anchor = self.anchor.get_or_insert(pos);
                self.verified |= anchor.distance(pos) >= 24.;
            }
        }
        self.verified
    }
}

/// Position of the window on the display. Wayland does not reveal it. But the compositor reports the pen in
/// window coordinates, and the same report is available raw in display coordinates: the difference is the window
/// position.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
pub struct WindowOrigin {
    samples: Vec<egui::Vec2>,
    origin: Option<egui::Pos2>,
    strikes: u8,
    anchor: Option<egui::Pos2>,
    verified: bool,
}

#[cfg(any(target_os = "linux", test))]
impl WindowOrigin {
    /// Points per report. With more, the two sources do not line up closely enough in time.
    const SLOW: f32 = 3.;
    const SAMPLES: usize = 5;
    /// Larger distances are no longer measurement errors: the window is somewhere else now.
    const MOVED: f32 = 8.;
    /// Single outliers occur when the compositor queues up reports.
    const STRIKES: u8 = 3;
    /// This close a raw point must be, and this far the pen must travel meanwhile. A wrong scale shows up that way.
    const CLOSE: f32 = 4.;
    const TRAVEL: f32 = 48.;

    pub fn get(&self) -> Option<egui::Pos2> {
        self.origin
    }

    /// The mapping has confirmed itself over a distance. Stays valid without focus too, until the window moves.
    pub fn verified(&self) -> bool {
        self.verified
    }

    /// While the position is not settled: `measured` is the position from the compositor minus the raw point from the
    /// display corner, `step` the raw point's travel since its predecessor.
    pub fn learn(&mut self, measured: egui::Vec2, step: f32, pixels_per_point: f32) {
        if self.origin.is_some() || step > Self::SLOW {
            return;
        }
        self.samples.push(measured);
        if self.samples.len() < Self::SAMPLES {
            return;
        }
        let median = |axis: fn(&egui::Vec2) -> f32| {
            let mut values: Vec<f32> = self.samples.iter().map(axis).collect();
            values.sort_unstable_by(f32::total_cmp);
            values[values.len() / 2]
        };
        // The window sits on whole pixels. That removes the last bit of measurement error.
        let snap = |value: f32| (value * pixels_per_point).round() / pixels_per_point;
        self.origin = Some(egui::pos2(snap(median(|v| v.x)), snap(median(|v| v.y))));
        self.samples.clear();
    }

    /// `nearest`: distance of the compositor's position `point` to the nearest recent raw point, at this window
    /// position. Comparing by location instead of time holds even at high speed and with delayed reports.
    pub fn confirm(&mut self, nearest: f32, point: egui::Pos2) {
        if nearest > Self::MOVED {
            self.strikes += 1;
            if self.strikes >= Self::STRIKES {
                *self = Self::default();
            }
            return;
        }
        self.strikes = 0;
        if nearest <= Self::CLOSE {
            let anchor = *self.anchor.get_or_insert(point);
            self.verified |= anchor.distance(point) >= Self::TRAVEL;
        }
    }
}

#[cfg(test)]
mod window_origin_tests {
    use super::*;

    fn learn(origin: &mut WindowOrigin, window: egui::Vec2, noise: &[f32]) {
        for n in noise {
            origin.learn(window + egui::vec2(*n, -*n), 1., 1.);
        }
    }

    #[test]
    fn the_window_position_comes_from_slow_hover_and_settles_on_whole_pixels() {
        let mut origin = WindowOrigin::default();
        let window = egui::vec2(100., 50.);
        learn(&mut origin, window, &[0.4, -0.3, 0.2, 0.1]);
        assert_eq!(origin.get(), None, "Noch zu wenige Messungen");
        learn(&mut origin, window, &[-0.2]);
        assert_eq!(origin.get(), Some(window.to_pos2()));
    }

    #[test]
    fn a_fast_pen_tells_nothing_about_a_new_window() {
        let mut origin = WindowOrigin::default();
        for _ in 0..20 {
            origin.learn(egui::vec2(100., 50.), 20., 1.);
        }
        assert_eq!(origin.get(), None);
    }

    #[test]
    fn the_mapping_holds_only_after_the_pen_has_travelled_with_matching_points() {
        let mut origin = WindowOrigin::default();
        learn(&mut origin, egui::vec2(100., 50.), &[0.; 5]);
        assert!(!origin.verified(), "Die Lage allein beweist noch nichts");
        origin.confirm(1., egui::pos2(500., 300.));
        origin.confirm(6., egui::pos2(900., 300.));
        assert!(!origin.verified(), "Zu ungenau, um zu zählen");
        origin.confirm(1., egui::pos2(530., 300.));
        assert!(!origin.verified(), "Noch zu wenig Strecke");
        origin.confirm(1., egui::pos2(560., 300.));
        assert!(origin.verified());
        for _ in 0..3 {
            origin.confirm(300., egui::pos2(560., 300.));
        }
        assert!(
            !origin.verified(),
            "Ein verschobenes Fenster fängt von vorn an"
        );
    }

    #[test]
    fn single_outliers_keep_the_position_and_a_moved_window_is_learned_again() {
        let mut origin = WindowOrigin::default();
        learn(&mut origin, egui::vec2(100., 50.), &[0.; 5]);
        let at = egui::pos2(500., 300.);
        origin.confirm(300., at);
        origin.confirm(300., at);
        origin.confirm(1., at);
        origin.confirm(300., at);
        origin.confirm(300., at);
        assert!(origin.get().is_some(), "Nie drei Ausreisser in Folge");
        origin.confirm(300., at);
        assert_eq!(origin.get(), None);
        learn(&mut origin, egui::vec2(400., 50.), &[0.; 5]);
        assert_eq!(origin.get(), Some(egui::pos2(400., 50.)));
    }
}

pub struct Queue {
    pending: InputBuffer<Reading>,
    recent: VecDeque<Reading>,
    size_mm: [f64; 2],
    seq: u64,
    enabled: bool,
    /// The reader only runs along for the buttons; drawing goes through the compositor.
    #[cfg(target_os = "linux")]
    quiet: bool,
    failure: Option<String>,
    generation: u64,
    seen: bool,
    #[cfg(windows)]
    secondary_edges: VecDeque<bool>,
    buttons: RawButtons,
}

#[derive(Default)]
struct RawButtons {
    near: bool,
    down: [bool; 2],
    edges: VecDeque<(usize, bool)>,
}

impl RawButtons {
    fn observe(&mut self, near: bool, next: [bool; 2]) -> bool {
        let changed = self.near != near || self.down != next;
        self.near = near;
        if self.edges.len() >= 62 {
            self.edges.clear();
            self.edges.extend([(0, false), (1, false)]);
            self.down = [false; 2];
        }
        for (index, down) in next.into_iter().enumerate() {
            if down != self.down[index] {
                self.edges.push_back((index, down));
            }
        }
        self.down = next;
        changed
    }
}

/// Prediction directly at the input, independent of UI and document.
struct InkTrack {
    predictor: PenPredictor,
    down: bool,
    last_ms: f64,
    hover_ms: f64,
    start: Instant,
    size_mm: [f64; 2],
}

impl InkTrack {
    fn new() -> Self {
        Self {
            predictor: PenPredictor::new(1.),
            down: false,
            last_ms: 0.,
            hover_ms: f64::NAN,
            start: Instant::now(),
            size_mm: [311., 194.],
        }
    }

    fn observe(&mut self, reading: &Reading) -> Trajectory {
        let now_ms = reading
            .received
            .saturating_duration_since(self.start)
            .as_secs_f64()
            * 1000.;
        let x = f64::from(reading.unit[0]) * self.size_mm[0];
        let y = f64::from(reading.unit[1]) * self.size_mm[1];
        if reading.gap || !reading.down || reading.eraser {
            if self.down {
                self.predictor.end_stroke_at(now_ms);
                self.down = false;
                self.hover_ms = f64::NAN;
            }
            // The motion before touchdown immediately gives the next stroke direction and speed.
            if reading.near && !reading.eraser && !reading.gap {
                self.predictor
                    .push_hover(reading.time_ms - self.hover_ms, x, y);
                self.hover_ms = reading.time_ms;
            } else {
                self.hover_ms = f64::NAN;
            }
            return Trajectory::default();
        }
        let pressure = f64::from(reading.pressure);
        let dt = self
            .down
            .then(|| prediction_delta_ms(Some(reading.time_ms), Some(self.last_ms)))
            .flatten();
        if let Some(dt) = dt {
            self.predictor.push_sample(dt, x, y, pressure);
        } else {
            self.predictor.begin_stroke_at(now_ms);
            self.predictor.push_sample(0., x, y, pressure);
        }
        self.down = true;
        self.last_ms = reading.time_ms;
        self.predictor.trajectory()
    }
}

pub struct Producer {
    queue: Arc<Mutex<Queue>>,
    ctx: egui::Context,
    track: InkTrack,
    pub stop: Arc<AtomicBool>,
    #[cfg(windows)]
    tracks_position: bool,
    #[cfg(windows)]
    secondary_reset: Arc<AtomicBool>,
}

impl Producer {
    fn wacom_buttons(&self, near: bool, next: [bool; 2]) {
        let changed = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if !q.enabled {
                return;
            }
            q.buttons.observe(near, next)
        };
        if changed {
            crate::host::wake_input(&self.ctx);
        }
    }

    #[cfg(windows)]
    fn secondary_button(&self, down: bool) {
        {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if !q.enabled {
                return;
            }
            if q.secondary_edges.len() == 64 {
                q.secondary_edges.clear();
                q.secondary_edges.push_back(false);
            }
            q.secondary_edges.push_back(down);
        }
        crate::host::wake_input(&self.ctx);
    }

    /// Physical size of the input area in model millimeters.
    pub fn set_size_mm(&mut self, size_mm: [f64; 2]) {
        self.track.size_mm = size_mm;
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).size_mm = size_mm;
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub fn size_mm(&self) -> [f64; 2] {
        self.track.size_mm
    }

    /// Adds prediction and sequence number to `readings` and hands them to the UI and the present thread.
    pub fn publish(&mut self, readings: &mut [Reading]) {
        if readings.is_empty() {
            return;
        }
        // Before the lock: the UI and the present thread share the queue.
        for reading in readings.iter_mut() {
            reading.tail = self.track.observe(reading);
        }
        let (contact_activity, all_down) = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if !q.enabled {
                return;
            }
            #[cfg(target_os = "linux")]
            let quiet = q.quiet;
            #[cfg(not(target_os = "linux"))]
            let quiet = false;
            let mut contact_activity = q.recent.back().is_some_and(|reading| reading.down);
            let mut all_down = contact_activity;
            q.seen = true;
            for reading in readings.iter_mut() {
                contact_activity |= reading.down;
                all_down &= reading.down;
                q.seq += 1;
                reading.seq = q.seq;
                if !q.pending.push(*reading) || reading.gap {
                    q.generation = q.generation.wrapping_add(1);
                    q.recent.clear();
                }
                if q.recent.len() == 64 {
                    q.recent.pop_front();
                }
                q.recent.push_back(*reading);
            }
            if quiet {
                // The UI wakes up via the compositor. Only the buttons count here.
                return;
            }
            (contact_activity, all_down)
        };
        #[cfg(all(target_os = "linux", feature = "ink-lab"))]
        if platform::replay_requested() {
            for &reading in readings.iter() {
                crate::pen_log::lab_input(reading.seq, reading);
            }
        }
        if contact_activity {
            crate::native_latency::pen_sample_arrived();
            crate::native_wet::wake();
        }
        // While the present thread draws the tip itself, a leisurely rate is enough for the UI.
        // Touchdown and lift-off wake it immediately.
        let settled = if all_down && crate::native_wet::is_replaying() {
            #[cfg(all(target_os = "linux", feature = "ink-lab"))]
            let delay = {
                static DELAY: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
                *DELAY.get_or_init(|| {
                    std::env::var("KRITZEL_INK_LAB_UI_MS")
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .filter(|ms| *ms <= 50)
                        .unwrap_or(12)
                })
            };
            #[cfg(not(all(target_os = "linux", feature = "ink-lab")))]
            let delay = 12;
            Some(delay)
        } else if !contact_activity {
            Some(crate::host::HOVER_WAKE_MS)
        } else {
            None
        };
        if let Some(ms) = settled {
            self.ctx.request_repaint_after_for(
                std::time::Duration::from_millis(ms),
                egui::ViewportId::ROOT,
            );
        } else {
            crate::host::wake_input(&self.ctx);
        }
    }
    pub fn failed(&self, error: String) {
        {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.failure = Some(error);
            q.recent.clear();
            q.generation = q.generation.wrapping_add(1);
        }
        self.ctx.request_repaint();
    }
}

pub struct DirectReader {
    pub queue: Arc<Mutex<Queue>>,
    pub calibration: Calibration,
    pub compare: bool,
    pub tracks_position: bool,
    /// Raw points count only once they have confirmed themselves against the compositor while hovering.
    #[cfg(target_os = "linux")]
    pub verify: bool,
    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
    pub replay: bool,
    #[cfg(windows)]
    secondary_reset: Arc<AtomicBool>,
    pub label: &'static str,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    wake: Box<dyn Fn()>,
}

#[derive(Clone)]
pub struct OverlayScope {
    queue: Arc<Mutex<Queue>>,
    pub anchor: Reading,
    generation: u64,
    pub target: DirectTarget,
    calibration: Calibration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContactState {
    Open,
    Ended,
    Busy,
}

pub struct Suffix {
    pub len: usize,
    pub contact: ContactState,
    pub size_mm: [f64; 2],
}

impl OverlayScope {
    #[cfg(test)]
    pub(crate) fn delayed_fixture(self, retained: usize) -> (Self, impl FnOnce()) {
        let queue = self.queue.clone();
        let mut later = queue.lock().unwrap().recent.split_off(retained);
        (self, move || {
            queue.lock().unwrap().recent.append(&mut later)
        })
    }

    pub fn position(&self, reading: Reading) -> Option<egui::Pos2> {
        self.target.position(self.calibration, reading)
    }

    pub fn successors(&self, output: &mut [Reading]) -> Suffix {
        let Ok(queue) = self.queue.try_lock() else {
            return Suffix {
                len: 0,
                contact: ContactState::Busy,
                size_mm: [1.; 2],
            };
        };
        let size_mm = queue.size_mm;
        if !queue.enabled || queue.failure.is_some() || queue.generation != self.generation {
            return Suffix {
                len: 0,
                contact: ContactState::Ended,
                size_mm,
            };
        }
        let mut len = 0;
        // The retained reports are consecutive within a generation.
        let first = queue.recent.front().map_or(0, |report| {
            self.anchor
                .seq
                .saturating_add(1)
                .saturating_sub(report.seq)
                .min(queue.recent.len() as u64) as usize
        });
        for &reading in queue.recent.iter().skip(first) {
            if reading.seq != self.anchor.seq + len as u64 + 1
                || reading.gap
                || !reading.down
                || reading.eraser != self.anchor.eraser
            {
                return Suffix {
                    len,
                    contact: ContactState::Ended,
                    size_mm,
                };
            }
            if len == output.len() {
                break;
            }
            output[len] = reading;
            len += 1;
        }
        Suffix {
            len,
            contact: ContactState::Open,
            size_mm,
        }
    }
}

impl DirectReader {
    pub fn overlay_scope(
        &self,
        anchor: Reading,
        generation: u64,
        target: DirectTarget,
    ) -> OverlayScope {
        OverlayScope {
            queue: self.queue.clone(),
            anchor,
            generation,
            target,
            calibration: self.calibration,
        }
    }
    pub fn new(ctx: &egui::Context) -> Result<Option<Self>, String> {
        let compare = cfg!(windows) && std::env::var("KRITZEL_RAW_PEN").as_deref() == Ok("compare");
        #[cfg(windows)]
        let tracks_position = compare || requested_drawing();
        #[cfg(target_os = "linux")]
        let replay = {
            #[cfg(feature = "ink-lab")]
            {
                platform::replay_requested()
            }
            #[cfg(not(feature = "ink-lab"))]
            {
                false
            }
        };
        #[cfg(target_os = "linux")]
        let button_device = if explicit_linux_device() || replay {
            None
        } else {
            platform::button_device()?
        };
        #[cfg(target_os = "linux")]
        let tracks_position = replay || explicit_linux_device() || button_device.is_some();
        #[cfg(target_os = "linux")]
        if !tracks_position {
            return Ok(None);
        }
        #[cfg(target_os = "linux")]
        let verify = button_device.is_some();
        let calibration = if tracks_position {
            match six::<f32>("KRITZEL_PEN_CALIBRATION")? {
                Some(values) => Calibration::new(values).ok_or("Ungültige Stiftkalibrierung.")?,
                None => Calibration::default(),
            }
        } else {
            Calibration::default()
        };
        let queue = Arc::new(Mutex::new(Queue {
            pending: InputBuffer::new(1024),
            recent: VecDeque::with_capacity(64),
            size_mm: [311., 194.],
            seq: 0,
            enabled: false,
            #[cfg(target_os = "linux")]
            quiet: verify,
            failure: None,
            generation: 0,
            seen: false,
            #[cfg(windows)]
            secondary_edges: VecDeque::new(),
            buttons: RawButtons::default(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        let secondary_reset = Arc::new(AtomicBool::new(false));
        let producer = Producer {
            queue: queue.clone(),
            ctx: ctx.clone(),
            track: InkTrack::new(),
            stop: stop.clone(),
            #[cfg(windows)]
            tracks_position,
            #[cfg(windows)]
            secondary_reset: secondary_reset.clone(),
        };
        #[cfg(windows)]
        let (thread, wake, label) = platform::start(producer)?;
        #[cfg(target_os = "linux")]
        let (thread, wake, label) = platform::start(producer, button_device)?;
        Ok(Some(Self {
            queue,
            calibration,
            compare,
            tracks_position,
            #[cfg(target_os = "linux")]
            verify,
            #[cfg(all(target_os = "linux", feature = "ink-lab"))]
            replay,
            #[cfg(windows)]
            secondary_reset,
            label,
            stop,
            thread: Some(thread),
            wake,
        }))
    }

    #[cfg(target_os = "linux")]
    pub fn drain_linux_buttons(
        &self,
        enabled: bool,
        signals: &mut Vec<(String, bool)>,
    ) -> (bool, Option<String>) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.enabled = enabled;
        if enabled {
            let names = ["BTN:PRIMARY", "BTN:SECONDARY"];
            signals.extend(
                q.buttons
                    .edges
                    .drain(..)
                    .map(|(index, down)| (names[index].into(), down)),
            );
        } else {
            q.buttons = RawButtons::default();
        }
        (q.buttons.near, q.failure.take())
    }

    pub fn drain(
        &self,
        enabled: bool,
        output: &mut Vec<Reading>,
        #[cfg(windows)] signals: &mut Vec<(String, bool)>,
        #[cfg(windows)] raw_buttons_near: &mut bool,
    ) -> (bool, Option<String>, u64, bool) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        // On Linux `drain_linux_buttons` sets the focus. This is only about the positions now.
        #[cfg(target_os = "linux")]
        let was_enabled = !std::mem::replace(&mut q.quiet, !enabled);
        #[cfg(windows)]
        let was_enabled = q.enabled;
        if was_enabled && !enabled {
            q.recent.clear();
            q.generation = q.generation.wrapping_add(1);
        }
        #[cfg(windows)]
        if q.enabled != enabled {
            self.secondary_reset.store(true, Ordering::Release);
        }
        #[cfg(windows)]
        {
            q.enabled = enabled;
        }
        #[cfg(windows)]
        {
            *raw_buttons_near = enabled && (q.buttons.near || !q.buttons.edges.is_empty());
            if enabled {
                let names = ["BTN:PRIMARY", "BTN:SECONDARY"];
                signals.extend(
                    q.buttons
                        .edges
                        .drain(..)
                        .map(|(i, down)| (names[i].into(), down)),
                );
                if !*raw_buttons_near {
                    signals.extend(
                        q.secondary_edges
                            .drain(..)
                            .map(|down| ("BTN:SECONDARY".into(), down)),
                    );
                } else {
                    q.secondary_edges.clear();
                }
            } else {
                q.secondary_edges.clear();
                q.buttons = RawButtons::default();
            }
        }
        let lost = q.pending.take_into(output);
        if !enabled {
            output.clear();
        }
        (lost, q.failure.take(), q.generation, q.seen)
    }

    pub fn invalidate_overlay(&self) -> u64 {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.generation = q.generation.wrapping_add(1);
        q.generation
    }
}

impl Drop for DirectReader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        (self.wake)();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type ReaderThread = (JoinHandle<()>, Box<dyn Fn()>, &'static str);

#[cfg(test)]
impl OverlayScope {
    /// Newest point of a steady contact with real prediction.
    /// The pen is still down: only the test case's first reports, without the lift-off.
    pub(crate) fn with_open_contact(self) -> Self {
        self.queue.lock().unwrap().recent.truncate(3);
        self
    }

    pub(crate) fn with_live_tail(mut self) -> Self {
        let mut predictor = PenPredictor::new(1.);
        predictor.begin_stroke();
        for i in 0..40 {
            predictor.push_sample(7.5, f64::from(i) * 1.5, 0., 0.5);
        }
        self.anchor.tail = predictor.trajectory();
        self.anchor.captured = Instant::now();
        self
    }

    pub(crate) fn fixture(screen: egui::Rect) -> Self {
        let now = Instant::now();
        let make = |seq, down, x| Reading {
            seq,
            unit: [x, 0.5],
            pressure: 0.5,
            near: true,
            down,
            eraser: false,
            #[cfg(target_os = "linux")]
            barrel: false,
            #[cfg(target_os = "linux")]
            secondary: false,
            time_ms: seq as f64 * 7.5,
            received: now,
            captured: now,
            gap: false,
            tail: Trajectory::default(),
        };
        let anchor = make(10, true, 0.2);
        let recent = [
            anchor,
            make(11, true, 0.3),
            make(12, true, 0.4),
            make(13, false, 0.4),
            make(14, true, 0.8),
        ]
        .into();
        let queue = Arc::new(Mutex::new(Queue {
            pending: InputBuffer::new(16),
            recent,
            size_mm: [311., 194.],
            seq: 14,
            enabled: true,
            #[cfg(target_os = "linux")]
            quiet: false,
            failure: None,
            generation: 0,
            seen: true,
            #[cfg(windows)]
            secondary_edges: VecDeque::new(),
            buttons: RawButtons::default(),
        }));
        Self {
            queue,
            anchor,
            generation: 0,
            target: DirectTarget {
                viewport: screen,
                display: screen,
            },
            calibration: Calibration::default(),
        }
    }

    pub(crate) fn lift_fixture(screen: egui::Rect) -> (Self, impl FnOnce()) {
        let scope = Self::fixture(screen);
        {
            let mut queue = scope.queue.lock().unwrap();
            queue.recent.truncate(2);
            queue.recent[1].down = false;
        }
        scope.delayed_fixture(1)
    }
}

#[cfg(test)]
#[test]
fn late_suffix_cannot_cross_up_loss_or_missing_sequence() {
    let scope = OverlayScope::fixture(egui::Rect::EVERYTHING);
    let mut output = [scope.anchor; 16];
    let suffix = scope.successors(&mut output);
    assert_eq!(suffix.len, 2);
    assert!(suffix.contact == ContactState::Ended);
    assert_eq!(output[1].seq, 12);
    scope.queue.lock().unwrap().recent.remove(1);
    let suffix = scope.successors(&mut output);
    assert_eq!(suffix.len, 0);
    assert!(suffix.contact == ContactState::Ended);
    scope.queue.lock().unwrap().generation += 1;
    assert!(scope.successors(&mut output).contact == ContactState::Ended);
}

#[cfg(test)]
#[test]
fn raw_wacom_reports_keep_two_distinct_button_edges() {
    let mut queue = RawButtons::default();
    let mut bytes = [0; 22];
    bytes[0] = 20;
    for flags in [0x20, 0x22, 0x20, 0x30, 0x32, 0x30, 0x00] {
        bytes[1] = flags;
        let report = WacomReport::decode(&bytes).unwrap();
        queue.observe(report.near(), report.barrel_buttons());
    }
    assert!(!queue.near);
    assert_eq!(
        queue.edges.into_iter().collect::<Vec<_>>(),
        [
            (0, true),
            (0, false),
            (1, true),
            (0, true),
            (0, false),
            (1, false)
        ]
    );
}

#[cfg(test)]
#[test]
fn a_busy_queue_does_not_report_a_lift() {
    let scope = OverlayScope::fixture(egui::Rect::EVERYTHING);
    let _locked = scope.queue.lock().unwrap();
    let suffix = scope.successors(&mut [scope.anchor; 16]);
    assert!(suffix.contact == ContactState::Busy);
}
