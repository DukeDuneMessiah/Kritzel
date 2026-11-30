//! Native scheduling policy, metrics of the last GPU calls and the time until light output.
use eframe::egui_wgpu::SurfaceTiming;
#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicI32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

static CALL_MS: [AtomicU32; 3] = [const { AtomicU32::new(f32::NAN.to_bits()) }; 3];
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// Assumption without measurement: one compositor frame at 60 Hz, half a frame to the middle of the panel, 1 ms to
/// present.
const ASSUMED_MS: f32 = 26.;
static EXPECTED_MS: AtomicU32 = AtomicU32::new(ASSUMED_MS.to_bits());
static MEASURED: AtomicBool = AtomicBool::new(false);

pub fn record(timing: SurfaceTiming) {
    let (index, ms) = match timing {
        SurfaceTiming::Acquire(ms) => (0, ms),
        SurfaceTiming::Submit(ms) => (1, ms),
        SurfaceTiming::Present(ms) => (2, ms),
    };
    CALL_MS[index].store(ms.to_bits(), Relaxed);
    if index == 2 {
        PRESENTS.fetch_add(1, Relaxed);
    }
}

pub fn recent() -> ([f32; 3], u64) {
    (
        CALL_MS
            .each_ref()
            .map(|value| f32::from_bits(value.load(Relaxed))),
        PRESENTS.load(Relaxed),
    )
}

static QUIET_PASS: AtomicBool = AtomicBool::new(false);

/// Remembers, for drawing right after the pass, whether that pass needs a frame at all.
pub fn set_quiet_pass(quiet: bool) {
    QUIET_PASS.store(quiet, Relaxed);
}

pub fn wants_image() -> bool {
    !QUIET_PASS.load(Relaxed)
}

/// Longest interval between two frames during contact. If reports stay away longer, a frame is produced
/// for the next flip: one frame interval minus the time to draw.
pub fn contact_refresh() -> std::time::Duration {
    #[cfg(any(windows, target_os = "linux"))]
    let period_ms = RefreshPhase::load().map_or(1000. / 60., |phase| phase.period_ms);
    #[cfg(not(any(windows, target_os = "linux")))]
    let period_ms = 1000_f64 / 60.;
    std::time::Duration::from_secs_f64((period_ms - 4.).clamp(4., 13.) / 1000.)
}

/// How long the present thread still holds back a frame before drawing the newest stroke into it and submitting it.
/// Only under Wayland with variable refresh rate (VRR), see [`vrr`]. Otherwise it submits immediately.
/// `for_ui`: the frame still goes to the UI first, which needs some time for it.
pub fn present_delay(for_ui: bool) -> std::time::Duration {
    #[cfg(target_os = "linux")]
    if let Some(wait) = vrr::delay(clock_now(), for_ui) {
        return wait;
    }
    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
    if !for_ui && std::env::var("KRITZEL_INK_LAB_DEADLINE").as_deref() == Ok("1") {
        return lab_overlay_delay();
    }
    let _ = for_ui;
    std::time::Duration::ZERO
}

/// A pen report with contact has arrived (raw path). For submission under VRR.
pub fn pen_sample_arrived() {
    #[cfg(target_os = "linux")]
    if vrr::active() {
        vrr::pen_sample(clock_now());
    }
}

/// Variable refresh rate (VRR, "Adaptive Sync") under Wayland.
///
/// With a fixed rate KWin takes a window's frame about 7-8 ms before the flip and only shows it then. With VRR
/// the panel flips as soon as a new frame is ready, but no earlier than a minimum interval (16.7 ms at 60 Hz) after
/// the last one. If a frame arrives during that wait, KWin takes it early as with the fixed rate, and the stroke is
/// just as old again. So the present thread holds the frame back until shortly before the end of the wait and only then
/// draws the newest pen point into it. Only what the compositor reports is measured: Kritzel detects VRR by `refresh =
/// 0` in `wp_presentation` (KWin and Mutter), and the path from submission to flip from frames that did not have to
/// wait.
/// `KRITZEL_VRR_PACING=0` disables the holding back.
#[cfg(target_os = "linux")]
pub(crate) mod vrr {
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    /// Last reported flip and last submitted frame, in ns of the presentation clock.
    static LAST_FLIP: AtomicI64 = AtomicI64::new(0);
    static LAST_RELEASE: AtomicI64 = AtomicI64::new(0);
    /// Minimum interval between two flips: the rate the compositor reported without VRR.
    static INTERVAL: AtomicI64 = AtomicI64::new(16_666_667);
    /// Path from submission to flip for a frame that does not have to wait (compositor, GPU, commit).
    const LEAD_ASSUMED: i64 = 3_000_000;
    static LEAD: AtomicI64 = AtomicI64::new(LEAD_ASSUMED);
    static LEADS: std::sync::Mutex<([i64; 15], usize, usize)> =
        std::sync::Mutex::new(([0; 15], 0, 0));

    fn lead_override() -> Option<i64> {
        static LEAD_MS: std::sync::OnceLock<Option<i64>> = std::sync::OnceLock::new();
        *LEAD_MS.get_or_init(|| {
            std::env::var("KRITZEL_VRR_LEAD_MS")
                .ok()
                .and_then(|value| value.parse::<f64>().ok())
                .map(|ms| (ms * 1e6) as i64)
        })
    }

    fn enabled() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| std::env::var("KRITZEL_VRR_PACING").as_deref() != Ok("0"))
    }

    pub fn active() -> bool {
        ACTIVE.load(Relaxed)
    }

    pub fn paused(now: i64) -> bool {
        now < PAUSED_UNTIL.load(Relaxed)
    }

    pub fn released(now: i64) {
        LAST_RELEASE.store(now, Relaxed);
    }

    /// Arrival of the newest pen report with contact (raw path), in ns of the presentation clock.
    static LAST_SAMPLE: AtomicI64 = AtomicI64::new(0);

    pub fn pen_sample(now: i64) {
        LAST_SAMPLE.store(now, Relaxed);
    }

    /// Pacing applies only while the pen is writing (raw path). UI-only frames (mouse, menus, page turning)
    /// need more GPU time and, when held back, almost always missed their flip (recording `20261114-154940`).
    fn writing(now: i64) -> bool {
        let sample = LAST_SAMPLE.load(Relaxed);
        sample != 0 && now - sample < 150_000_000
    }

    /// If the newest report is already old at submission, the next one usually comes right away (sampled every 7.5 ms).
    /// It
    /// is worth waiting for it briefly: the frame then flips slightly later but shows an almost new point.
    fn fresh_wait(now: i64) -> i64 {
        static MAX: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        let max = *MAX.get_or_init(|| {
            std::env::var("KRITZEL_VRR_FRESH_MS")
                .ok()
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|ms| (0. ..=8.).contains(ms))
                .map_or(3_000_000, |ms| (ms * 1e6) as i64)
        });
        let sample = LAST_SAMPLE.load(Relaxed);
        let age = now - sample;
        // Only while writing, and only as long as the next report still falls within the wait.
        if max == 0 || sample == 0 || !(4_000_000..=7_500_000 + max).contains(&age) {
            return 0;
        }
        let waited = (now - LAST_RELEASE_TARGET.load(Relaxed)).max(0);
        if waited >= max {
            return 0;
        }
        250_000
    }
    /// The time at which the currently waiting frame would be submitted without waiting for a fresh report.
    static LAST_RELEASE_TARGET: AtomicI64 = AtomicI64::new(0);

    pub fn shown(flip: i64, refresh_ns: u32, immediate: bool, call: Option<i64>) {
        if (2_000_000..=50_000_000).contains(&refresh_ns) {
            INTERVAL.store(i64::from(refresh_ns), Relaxed);
        }
        let vrr = refresh_ns == 0 && !immediate && enabled();
        ACTIVE.store(vrr, Relaxed);
        let previous = LAST_FLIP.fetch_max(flip, Relaxed);
        let Some(call) = call.filter(|_| vrr && previous > 0) else {
            return;
        };
        judge(call, flip, previous);
        // Only frames that did not have to wait for the minimum interval show the actual path.
        if call + 500_000 < previous + INTERVAL.load(Relaxed) {
            return;
        }
        // Only while writing and only the normal path: UI frames while hovering take longer, and a
        // missed flip is not a path. Both would move submission many milliseconds earlier (run of 11-14).
        let lead = flip - call;
        if !writing(call) || !(300_000..=6_000_000).contains(&lead) {
            return;
        }
        let mut guard = LEADS.lock().unwrap_or_else(|e| e.into_inner());
        let (ring, next, filled) = &mut *guard;
        ring[*next] = lead;
        *next = (*next + 1) % ring.len();
        *filled = (*filled + 1).min(ring.len());
        if *filled >= 4 {
            let mut sorted = *ring;
            let sorted = &mut sorted[..*filled];
            sorted.sort_unstable();
            // Upper quartile: submitted too early the frame waits only briefly; too late it does not lose the flip.
            LEAD.store(sorted[sorted.len() * 3 / 4], Relaxed);
        }
    }

    /// Staggered submitted frames that missed their flip, within the last eight (bitmask). Single misses
    /// (about 5 %, when another window happens to register a frame) do not trigger the fallback, only three do.
    static MISSES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    /// Until then Kritzel submits unpaced, in ns of the presentation clock.
    static PAUSED_UNTIL: AtomicI64 = AtomicI64::new(0);

    fn pause_ns() -> i64 {
        static PAUSE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        *PAUSE.get_or_init(|| {
            std::env::var("KRITZEL_VRR_PAUSE_MS")
                .ok()
                .and_then(|value| value.parse::<i64>().ok())
                .filter(|ms| (0..=5_000).contains(ms))
                .map_or(1_000_000_000, |ms| ms * 1_000_000)
        })
    }

    /// Did a staggered submitted frame hit its flip? Under VRR KWin allows only one pending frame.
    /// If another window (animation, clock) has already registered a frame for this flip, KWin takes it early, as with
    /// the fixed rate, and the held-back frame arrives a whole interval later. Then submitting immediately is
    /// better. After one second Kritzel tries again.
    fn judge(call: i64, flip: i64, previous: i64) {
        if PAUSED_UNTIL.load(Relaxed) > call || call < previous || !writing(call) {
            return;
        }
        let interval = INTERVAL.load(Relaxed);
        let missed = flip - call > interval * 3 / 4;
        let history = (MISSES.load(Relaxed) << 1 | u32::from(missed)) & 0xff;
        if history.count_ones() >= 3 && missed {
            MISSES.store(0, Relaxed);
            PAUSED_UNTIL.store(flip + pause_ns(), Relaxed);
            if crate::pen_log::enabled() {
                crate::pen_log::vrr_paused(flip as f64 / 1e6);
            }
        } else {
            MISSES.store(history, Relaxed);
        }
    }

    /// When the panel can flip again at the earliest, and whether a submitted frame is still waiting for confirmation.
    fn next_flip(now: i64) -> Option<(i64, bool)> {
        let interval = INTERVAL.load(Relaxed);
        let flip = LAST_FLIP.load(Relaxed);
        if flip == 0 {
            return None;
        }
        let release = LAST_RELEASE.load(Relaxed);
        // A submitted frame without feedback flips no earlier than after the minimum interval. Another frame before
        // that KWin would take for the flip after next. If feedback stays away (discarded), it counts as received after
        // one interval.
        let pending = release > flip && now < release + interval + 4_000_000;
        let last = if pending {
            (flip + interval).max(release + LEAD.load(Relaxed))
        } else {
            flip.max(release)
        };
        let earliest = last + interval;
        // Nothing shown for a long time: the panel is already waiting, a frame now flips immediately.
        (pending || earliest > now - interval).then_some((earliest, pending))
    }

    /// How long to keep waiting. The present thread polls in short steps until it is zero, so feedback
    /// that has arrived in the meantime counts.
    pub fn delay(now: i64, for_ui: bool) -> Option<std::time::Duration> {
        let result = delay_inner(now, for_ui);
        if crate::pen_log::enabled() {
            static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *DEBUG.get_or_init(|| std::env::var_os("KRITZEL_VRR_DEBUG").is_some()) {
                crate::pen_log::vrr_debug(
                    now as f64 / 1e6,
                    for_ui,
                    LAST_FLIP.load(Relaxed) as f64 / 1e6,
                    LAST_RELEASE.load(Relaxed) as f64 / 1e6,
                    result.map_or(-1., |wait| wait.as_secs_f64() * 1000.),
                );
            }
        }
        result
    }

    fn delay_inner(now: i64, for_ui: bool) -> Option<std::time::Duration> {
        if !active() {
            return None;
        }
        if now < PAUSED_UNTIL.load(Relaxed) || !writing(now) {
            return Some(std::time::Duration::ZERO);
        }
        let Some((earliest, pending)) = next_flip(now) else {
            return Some(std::time::Duration::ZERO);
        };
        // The UI measured usually needs under 1 ms CPU and some GPU for its frame. Afterwards the frame waits
        // the rest at the present thread.
        const UI_MARGIN: i64 = 3_000_000;
        let margin = if for_ui { UI_MARGIN } else { 0 };
        let target = earliest - lead_override().unwrap_or_else(|| LEAD.load(Relaxed));
        let wait = target - margin - now;
        let wait = if pending {
            wait.max(500_000)
        } else if wait <= 0 && !for_ui {
            // Submission time reached: at most wait briefly for a fresh pen report.
            if LAST_RELEASE_TARGET.load(Relaxed) != target {
                LAST_RELEASE_TARGET.store(target, Relaxed);
            }
            fresh_wait(now)
        } else {
            wait
        };
        Some(if wait > 0 {
            std::time::Duration::from_nanos(wait.min(INTERVAL.load(Relaxed) + 4_000_000) as u64)
        } else {
            std::time::Duration::ZERO
        })
    }

    /// Time to flip for a frame drawn and submitted now, in ms.
    pub fn flip_in_ms(now: i64) -> Option<f64> {
        if !active() || now < PAUSED_UNTIL.load(Relaxed) || !writing(now) {
            return None;
        }
        let lead = LEAD.load(Relaxed);
        let wait = next_flip(now).map_or(lead, |(earliest, _)| (earliest - now).max(lead));
        Some(wait as f64 / 1_000_000.)
    }

    pub fn interval_ms() -> f64 {
        INTERVAL.load(Relaxed) as f64 / 1_000_000.
    }

    #[cfg(test)]
    pub fn reset_for_test() {
        ACTIVE.store(false, Relaxed);
        LAST_FLIP.store(0, Relaxed);
        LAST_RELEASE.store(0, Relaxed);
        INTERVAL.store(16_666_667, Relaxed);
        LEAD.store(LEAD_ASSUMED, Relaxed);
        LAST_SAMPLE.store(0, Relaxed);
        LAST_RELEASE_TARGET.store(0, Relaxed);
        MISSES.store(0, Relaxed);
        PAUSED_UNTIL.store(0, Relaxed);
        *LEADS.lock().unwrap_or_else(|e| e.into_inner()) = ([0; 15], 0, 0);
    }
}

/// Mean time from drawing a frame to light on the panel, in milliseconds.
pub fn expected_ms() -> f64 {
    f64::from(f32::from_bits(EXPECTED_MS.load(Relaxed)))
}

/// Time to light for a frame presented now. `row`: position in the scanout, 0 top, 1 bottom.
/// With a known frame phase the exact next flip applies instead of the mean. Otherwise the target time shifts
/// by several milliseconds depending on where the report falls within the frame, and the tip jumps accordingly.
pub fn photon_in_ms(row: f64) -> f64 {
    // With VRR the frame flips as soon as it is ready and the minimum interval is over, not on a fixed grid.
    #[cfg(target_os = "linux")]
    if !FIXED.load(Relaxed)
        && let Some(flip) = vrr::flip_in_ms(clock_now())
    {
        return flip + row.clamp(0., 1.) * vrr::interval_ms() + 1.;
    }
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(phase) = RefreshPhase::load() {
        return phase.photon_in_ms(clock_now(), row.clamp(0., 1.));
    }
    let _ = row;
    expected_ms()
}

/// The same clock in which the system reports display times.
#[cfg(windows)]
fn clock_now() -> i64 {
    let mut now = 0;
    unsafe {
        windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut now);
    }
    now
}

#[cfg(target_os = "linux")]
static PRESENT_CLOCK: AtomicI32 = AtomicI32::new(libc::CLOCK_MONOTONIC);

/// The same clock in which the system reports display times, in nanoseconds.
#[cfg(target_os = "linux")]
fn clock_now() -> i64 {
    read_clock(PRESENT_CLOCK.load(Relaxed))
}

#[cfg(target_os = "linux")]
fn read_clock(clock: libc::clockid_t) -> i64 {
    let mut now: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe {
        libc::clock_gettime(clock, &mut now);
    }
    now.tv_sec as i64 * 1_000_000_000 + now.tv_nsec as i64
}

/// Clock of pen capture: the same one in which the system reports display times.
#[cfg(target_os = "linux")]
pub fn monotonic_ms() -> f64 {
    read_clock(libc::CLOCK_MONOTONIC) as f64 / 1_000_000.
}

/// Clock of pen capture: the same one in which the system reports display times.
#[cfg(windows)]
pub fn monotonic_ms() -> f64 {
    let mut frequency = 0;
    unsafe {
        windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut frequency);
    }
    clock_now() as f64 * 1000. / frequency.max(1) as f64
}

/// The moment the kernel timestamped the report. Wayland passes its time on in milliseconds.
/// That way the path through the compositor, which the arrival alone hides, also counts toward the age.
#[cfg(target_os = "linux")]
pub fn kernel_instant(tick: u32, received: std::time::Instant) -> Option<std::time::Instant> {
    let received_ms = read_clock(libc::CLOCK_MONOTONIC) as f64 / 1_000_000.
        - received.elapsed().as_secs_f64() * 1000.;
    // The compositor's time is truncated, so on average it is half a millisecond too early.
    let age_ms = (received_ms - f64::from(tick)).rem_euclid(f64::from(u32::MAX) + 1.) - 0.5;
    (0. ..=100.)
        .contains(&age_ms)
        .then(|| received.checked_sub(std::time::Duration::from_secs_f64(age_ms / 1000.)))
        .flatten()
}

/// Without measurement: KWin updates the cursor plane about 1 ms before the flip (README, line 1129 of 1200).
#[cfg(target_os = "linux")]
const CURSOR_ASSUMED_MS: f32 = 2.;
#[cfg(target_os = "linux")]
static CURSOR_DEADLINE_MS: AtomicU32 = AtomicU32::new(CURSOR_ASSUMED_MS.to_bits());
#[cfg(target_os = "linux")]
static CURSOR_MEASURED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "linux")]
static CURSOR_TRACKER: std::sync::Mutex<Option<PresentTracker>> = std::sync::Mutex::new(None);

/// A frame of the cursor tip goes to the compositor.
#[cfg(target_os = "linux")]
pub fn cursor_present_called(count: u32) {
    CURSOR_TRACKER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| PresentTracker::new(1e9))
        .called(count, clock_now());
}

/// It became visible. As with the window, the shortest path of the last visible frames counts as the deadline.
#[cfg(target_os = "linux")]
pub fn cursor_present_shown(count: u32, shown: i64) {
    let mut guard = CURSOR_TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(tracker) = guard.as_mut() else {
        return;
    };
    if tracker.shown(count, 0, shown).is_some() {
        CURSOR_DEADLINE_MS.store(tracker.shortest_ms().to_bits(), Relaxed);
        CURSOR_MEASURED.store(true, Relaxed);
    }
}

/// Deadline of the cursor plane in ms and whether it is measured.
#[cfg(target_os = "linux")]
pub fn cursor_deadline_ms() -> (f64, bool) {
    (
        f64::from(f32::from_bits(CURSOR_DEADLINE_MS.load(Relaxed))),
        CURSOR_MEASURED.load(Relaxed),
    )
}

/// Like `photon_in_ms`, but for a cursor-tip frame: it only has to reach the cursor plane's deadline.
#[cfg(target_os = "linux")]
pub fn cursor_photon_in_ms(row: f64) -> f64 {
    let Some(phase) = RefreshPhase::load() else {
        return expected_ms();
    };
    let since = (clock_now() - phase.sync) as f64 * 1000. / phase.frequency;
    let mut flip = phase.period_ms - since.rem_euclid(phase.period_ms);
    while flip < cursor_deadline_ms().0 {
        flip += phase.period_ms;
    }
    flip + row.clamp(0., 1.) * phase.period_ms + 1.
}

/// Last known flip and shortest observed path from present to it.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Clone, Copy)]
struct RefreshPhase {
    sync: i64,
    frequency: f64,
    period_ms: f64,
    shortest_ms: f64,
}

#[cfg(any(windows, target_os = "linux"))]
static PHASE: std::sync::Mutex<Option<RefreshPhase>> = std::sync::Mutex::new(None);

#[cfg(any(windows, target_os = "linux"))]
impl RefreshPhase {
    fn load() -> Option<Self> {
        if FIXED.load(Relaxed) {
            return None;
        }
        *PHASE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn photon_in_ms(self, now: i64, row: f64) -> f64 {
        let since = (now - self.sync) as f64 * 1000. / self.frequency;
        let beam = since.rem_euclid(self.period_ms);
        let model = tearing_model();
        if direct_scanout()
            && let TearingModel::Fixed(light_ms) = model
        {
            return light_ms;
        }
        if direct_scanout() && model == TearingModel::Beam {
            // Without a compositor the frame flips immediately. The row appears as soon as the scanout reaches it.
            const FLIP_MS: f64 = 1.5;
            return (row * self.period_ms - beam - FLIP_MS).rem_euclid(self.period_ms) + FLIP_MS;
        }
        // The first flip a frame presented now can still reach, then the path to the row.
        let mut flip = self.period_ms - beam;
        while flip < self.shortest_ms {
            flip += self.period_ms;
        }
        flip + row * self.period_ms + 1.
    }
}

/// Target time of the tip with tearing under Wayland.
///
/// With tearing a new frame appears equally fast everywhere: it flips in the middle of scanout, and at about 130
/// frames per second every row is new after a few milliseconds. The fixed-rate calculation (next
/// frame start plus path to the row), which Windows uses in a window, gives on average about 9 ms at the top of the
/// screen and about 26 ms at the bottom. On the device (2026-11-14, recording `20261114-203106`) the tip visibly lagged
/// at the top and sat "very, very well" in the lower quarter. So the lower quarter's time applies everywhere, without a
/// grid: present to flip, scanout and above all panel inertia together.
/// `KRITZEL_TEARING_LIGHT_MS` selects a different time, `KRITZEL_TEARING_MODEL=windows` the Windows calculation with
/// row, `=beam` the pure beam calculation.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)] // Fixed and Windows are chosen only through the environment variable in some builds.
enum TearingModel {
    Fixed(f64),
    Windows,
    Beam,
}

#[cfg(any(windows, target_os = "linux"))]
fn tearing_model() -> TearingModel {
    #[cfg(target_os = "linux")]
    {
        static MODEL: std::sync::OnceLock<TearingModel> = std::sync::OnceLock::new();
        *MODEL.get_or_init(|| match std::env::var("KRITZEL_TEARING_MODEL").as_deref() {
            Ok("beam") => TearingModel::Beam,
            Ok("windows") => TearingModel::Windows,
            _ => TearingModel::Fixed(
                std::env::var("KRITZEL_TEARING_LIGHT_MS")
                    .ok()
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|ms| (0. ..=60.).contains(ms))
                    .unwrap_or(24.),
            ),
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        TearingModel::Beam
    }
}

/// The frame goes to the panel without a compositor and flips immediately, not only with the next flip.
#[cfg(any(windows, target_os = "linux"))]
static DIRECT: AtomicBool = AtomicBool::new(false);

#[cfg(any(windows, target_os = "linux"))]
pub fn direct_scanout() -> bool {
    DIRECT.load(Relaxed)
}

/// The compositor passes the frame unchanged to the panel, but waits for the flip.
#[cfg(target_os = "linux")]
static ZERO_COPY: AtomicBool = AtomicBool::new(false);

/// Fixed value for comparisons and for systems without measurement.
pub fn configure() {
    if let Some(value) = std::env::var("KRITZEL_INK_LATENCY_MS")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|value| (0. ..=100.).contains(value))
    {
        EXPECTED_MS.store(value.to_bits(), Relaxed);
        MEASURED.store(true, Relaxed);
        FIXED.store(true, Relaxed);
    }
}
static FIXED: AtomicBool = AtomicBool::new(false);

pub fn is_measured() -> bool {
    MEASURED.load(Relaxed)
}

/// Determines from the DXGI statistics when recently presented frames became visible.
#[cfg(windows)]
pub fn after_present(surface: &eframe::wgpu::Surface<'_>) {
    IMAGES.fetch_add(1, Relaxed);
    use eframe::wgpu::hal::api::Dx12;
    use std::sync::Mutex;
    use windows::{
        Win32::Graphics::Dxgi::{
            DXGI_FRAME_PRESENTATION_MODE_NONE, DXGI_FRAME_PRESENTATION_MODE_OVERLAY,
            DXGI_FRAME_STATISTICS, DXGI_FRAME_STATISTICS_MEDIA, IDXGISwapChainMedia,
        },
        core::Interface,
    };
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    if FIXED.load(Relaxed) {
        return;
    }
    static TRACKER: Mutex<Option<PresentTracker>> = Mutex::new(None);
    let Some(hal) = (unsafe { surface.as_hal::<Dx12>() }) else {
        return;
    };
    let Some(chain) = hal.swap_chain() else {
        return;
    };
    crate::ink_trail::set_swap_chain(&chain);
    // Query rarely: the mode only changes when the window changes.
    static CHECKS: AtomicU32 = AtomicU32::new(0);
    if CHECKS.fetch_add(1, Relaxed).is_multiple_of(32)
        && let Ok(media) = chain.cast::<IDXGISwapChainMedia>()
    {
        let mut stats = DXGI_FRAME_STATISTICS_MEDIA::default();
        if unsafe { media.GetFrameStatisticsMedia(&mut stats) }.is_ok() {
            DIRECT.store(
                matches!(
                    stats.CompositionMode,
                    DXGI_FRAME_PRESENTATION_MODE_NONE | DXGI_FRAME_PRESENTATION_MODE_OVERLAY
                ),
                Relaxed,
            );
        }
    }
    let (mut now, mut frequency) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&mut now);
        QueryPerformanceFrequency(&mut frequency);
    }
    let Ok(count) = (unsafe { chain.GetLastPresentCount() }) else {
        return;
    };
    let mut stats = DXGI_FRAME_STATISTICS::default();
    let shown = unsafe { chain.GetFrameStatistics(&mut stats) }.is_ok();
    let mut guard = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    let tracker = guard.get_or_insert_with(|| PresentTracker::new(frequency as f64));
    let new_image = shown && stats.PresentCount != tracker.last_shown;
    let expected = tracker.observe(
        count,
        now,
        shown.then_some((
            stats.PresentCount,
            stats.SyncRefreshCount,
            stats.SyncQPCTime,
        )),
    );
    if crate::pen_log::enabled() {
        let ms = |ticks: i64| ticks as f64 * 1000. / frequency.max(1) as f64;
        crate::pen_log::present_called(ms(now), count);
        if new_image {
            // SyncQPCTime belongs to the last sampled flip, not to the one in which PresentCount appeared.
            // That one lies PresentRefreshCount flips earlier. Without this correction up to eight frames share one
            // time.
            let behind = stats
                .SyncRefreshCount
                .wrapping_sub(stats.PresentRefreshCount);
            let behind = if behind < 1000 { f64::from(behind) } else { 0. };
            let flip = ms(stats.SyncQPCTime) - behind * f64::from(tracker.period_ms);
            crate::pen_log::present_shown(
                stats.PresentCount,
                flip,
                (tracker.period_ms * 1_000_000.) as u32,
                true,
                direct_scanout(),
            );
            crate::pen_log::frame_statistics(
                stats.PresentCount,
                stats.PresentRefreshCount,
                stats.SyncRefreshCount,
                ms(stats.SyncQPCTime),
            );
        }
    }
    if let Some(expected) = expected {
        tracker.publish(expected, stats.SyncQPCTime);
    }
}

/// The present thread is about to output this frame. Under Wayland the answer comes later via `present_shown`.
#[cfg(target_os = "linux")]
static TRACKER: std::sync::Mutex<Option<PresentTracker>> = std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
pub fn present_called(count: u32) {
    IMAGES.fetch_add(1, Relaxed);
    if FIXED.load(Relaxed) {
        return;
    }
    TRACKER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| PresentTracker::new(1e9))
        .called(count, clock_now());
    vrr::released(clock_now());
}

/// The compositor reports frame `count` as visible. `refresh_ns` is 0 if it does not know the rate.
#[cfg(target_os = "linux")]
pub fn present_shown(count: u32, shown: i64, refresh_ns: u32, immediate: bool, zero_copy: bool) {
    if FIXED.load(Relaxed) {
        return;
    }
    DIRECT.store(immediate, Relaxed);
    ZERO_COPY.store(zero_copy, Relaxed);
    let mut guard = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(tracker) = guard.as_mut() else {
        return;
    };
    if (2_000_000..=50_000_000).contains(&refresh_ns) {
        tracker.period_ms = refresh_ns as f32 / 1_000_000.;
    }
    let (id, call) = tracker.calls[count as usize % 64];
    vrr::shown(shown, refresh_ns, immediate, (id == count).then_some(call));
    if let Some(expected) = tracker.shown(count, 0, shown) {
        tracker.publish(expected, shown);
    }
}

#[cfg(target_os = "linux")]
pub fn set_present_clock(clock: libc::clockid_t) {
    PRESENT_CLOCK.store(clock, Relaxed);
}

#[cfg(all(test, target_os = "linux"))]
pub fn present_clock_id() -> libc::clockid_t {
    PRESENT_CLOCK.load(Relaxed)
}

/// While the pen writes or a finger is down, the UI does not wait for the compositor.
static INK_ACTIVE: AtomicBool = AtomicBool::new(false);

/// From the window thread, once per pass.
pub fn set_ink_active(active: bool) {
    let _was = INK_ACTIVE.swap(active, Relaxed);
    #[cfg(target_os = "linux")]
    if _was != active {
        prefer_fast_cores(active);
    }
}

/// When the raw path draws, motion from the compositor does not wake the UI a second time.
#[cfg(target_os = "linux")]
static RAW_PEN_ACTIVE: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
pub fn set_raw_pen_active(active: bool) {
    RAW_PEN_ACTIVE.store(active, Relaxed);
}

#[cfg(target_os = "linux")]
pub fn raw_pen_active() -> bool {
    RAW_PEN_ACTIVE.load(Relaxed)
}

/// Under Wayland `pre_present_notify` makes the next pass wait for the frame callback. That arrives shortly after the
/// compositor's deadline, and this pass's frame then misses the next one: almost a whole frame behind.
#[cfg(target_os = "linux")]
pub fn paced_by_compositor() -> bool {
    static ALWAYS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ALWAYS.get_or_init(|| std::env::var_os("KRITZEL_COMPOSITOR_PACING").is_some()) {
        return true;
    }
    #[cfg(feature = "ink-lab")]
    {
        static NEVER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *NEVER.get_or_init(|| std::env::var("KRITZEL_INK_LAB_UNPACED").as_deref() == Ok("1")) {
            return false;
        }
    }
    !crate::native_present_linux::fast_window_requested() && !INK_ACTIVE.load(Relaxed)
}

/// In the lab, try to sample once closer to the compositor deadline. Keep an early
/// submission when there is a long wait or the current frame may already be late.
#[cfg(all(target_os = "linux", feature = "ink-lab"))]
pub(crate) fn lab_overlay_delay() -> std::time::Duration {
    let Some(phase) = RefreshPhase::load().filter(|_| !direct_scanout()) else {
        return std::time::Duration::ZERO;
    };
    let since = (clock_now() - phase.sync) as f64 * 1000. / phase.frequency;
    let until_flip = phase.period_ms - since.rem_euclid(phase.period_ms);
    let wait = until_flip - phase.shortest_ms - 2.;
    if (0.3..=5.).contains(&wait) {
        std::time::Duration::from_secs_f64(wait / 1000.)
    } else {
        std::time::Duration::ZERO
    }
}

/// Only the performance cores for the calling thread, or all of them again. The counterpart to opting out of
/// power throttling on Windows. Without separate core types nothing changes.
#[cfg(target_os = "linux")]
fn prefer_fast_cores(fast: bool) {
    fn parse(path: &str) -> Option<libc::cpu_set_t> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        for part in text.trim().split(',') {
            let (from, to) = part.split_once('-').unwrap_or((part, part));
            for cpu in from.parse::<usize>().ok()?..=to.parse::<usize>().ok()? {
                unsafe { libc::CPU_SET(cpu, &mut set) };
            }
        }
        Some(set)
    }
    static CORES: std::sync::OnceLock<Option<(libc::cpu_set_t, libc::cpu_set_t)>> =
        std::sync::OnceLock::new();
    let cores = CORES.get_or_init(|| {
        Some((
            parse("/sys/devices/cpu_core/cpus")?,
            parse("/sys/devices/system/cpu/online")?,
        ))
    });
    if let Some((quick, all)) = cores {
        unsafe {
            libc::sched_setaffinity(
                0,
                size_of::<libc::cpu_set_t>(),
                if fast { quick } else { all },
            );
        }
    }
}

static IMAGES: AtomicU64 = AtomicU64::new(0);

/// Frames output per second, averaged over the last full second. For display, not for timing.
pub fn images_per_second() -> f32 {
    use std::{sync::Mutex, time::Instant};
    static RATE: Mutex<Option<(Instant, u64, f32)>> = Mutex::new(None);
    let total = IMAGES.load(Relaxed);
    let mut guard = RATE.lock().unwrap_or_else(|e| e.into_inner());
    let (since, seen, rate) = guard.get_or_insert((Instant::now(), total, 0.));
    let elapsed = since.elapsed().as_secs_f32();
    if elapsed >= 1. {
        *rate = (total - *seen) as f32 / elapsed;
        *since = Instant::now();
        *seen = total;
    }
    *rate
}

/// Measured: shortest path from present to flip, i.e. how early the frame must be at the compositor.
pub fn present_deadline_ms() -> f64 {
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(phase) = RefreshPhase::load() {
        return phase.shortest_ms;
    }
    f64::NAN
}

pub fn describe_present() -> &'static str {
    #[cfg(any(windows, target_os = "linux"))]
    if direct_scanout() {
        return "gemessen, direkt";
    }
    #[cfg(target_os = "linux")]
    if vrr::active() {
        return if vrr::paused(clock_now()) {
            "gemessen, VRR (kurz ungetaktet)"
        } else {
            "gemessen, VRR getaktet"
        };
    }
    #[cfg(target_os = "linux")]
    if is_measured() && ZERO_COPY.load(Relaxed) {
        return "gemessen, ohne Compositor-Kopie";
    }
    if is_measured() {
        "gemessen, Compositor"
    } else {
        "angenommen"
    }
}

/// Records the QPC time per present and compares it with the display time reported by the system.
#[cfg_attr(not(windows), allow(dead_code))]
struct PresentTracker {
    frequency: f64,
    calls: [(u32, i64); 64],
    last_shown: u32,
    last_sync: Option<(u32, i64)>,
    period_ms: f32,
    latencies: [f32; 31],
    filled: usize,
    next: usize,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl PresentTracker {
    fn new(frequency: f64) -> Self {
        Self {
            frequency: frequency.max(1.),
            calls: [(0, 0); 64],
            last_shown: 0,
            last_sync: None,
            period_ms: 1000. / 60.,
            latencies: [0.; 31],
            filled: 0,
            next: 0,
        }
    }

    /// `shown`: last visible present, its flip number and QPC time.
    #[cfg(any(windows, test))]
    fn observe(&mut self, count: u32, now: i64, shown: Option<(u32, u32, i64)>) -> Option<f32> {
        self.called(count, now);
        let (present, refresh, sync) = shown?;
        self.shown(present, refresh, sync)
    }

    fn called(&mut self, count: u32, now: i64) {
        self.calls[count as usize % 64] = (count, now);
    }

    /// The last visible present, its flip number and time. Result: new mean time to light.
    fn shown(&mut self, present: u32, refresh: u32, sync: i64) -> Option<f32> {
        if let Some((old_refresh, old_sync)) = self.last_sync
            && refresh > old_refresh
        {
            let period = (sync - old_sync) as f64 * 1000.
                / self.frequency
                / f64::from(refresh - old_refresh);
            if (2. ..=50.).contains(&period) {
                self.period_ms += 0.1 * (period as f32 - self.period_ms);
            }
        }
        self.last_sync = Some((refresh, sync));
        if present == self.last_shown {
            return None;
        }
        self.last_shown = present;
        let (id, call) = self.calls[present as usize % 64];
        if id != present {
            return None;
        }
        let latency = ((sync - call) as f64 * 1000. / self.frequency) as f32;
        if !(0. ..=120.).contains(&latency) {
            return None;
        }
        self.latencies[self.next] = latency;
        self.next = (self.next + 1) % self.latencies.len();
        self.filled = (self.filled + 1).min(self.latencies.len());
        if self.filled < 8 {
            return None;
        }
        let mut sorted = self.latencies;
        let sorted = &mut sorted[..self.filled];
        sorted.sort_unstable_by(f32::total_cmp);
        // The middle of the panel becomes visible half a frame after the flip.
        Some(sorted[sorted.len() / 2] + self.period_ms * 0.5 + 1.)
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn publish(&self, expected: f32, sync: i64) {
        EXPECTED_MS.store(expected.to_bits(), Relaxed);
        MEASURED.store(true, Relaxed);
        *PHASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(RefreshPhase {
            sync,
            frequency: self.frequency,
            period_ms: f64::from(self.period_ms),
            shortest_ms: f64::from(self.shortest_ms()),
        });
    }

    /// Shortest safe path from present to flip: lower decile, so single outliers do not count.
    /// Under Wayland the smallest value: anything above it can still reach the flip. With the decile every
    /// eighth visible frame aimed one panel frame too far. If a frame misses it after all, while writing the next one
    /// usually already replaces it.
    fn shortest_ms(&self) -> f32 {
        let mut sorted = self.latencies;
        let sorted = &mut sorted[..self.filled.max(1)];
        sorted.sort_unstable_by(f32::total_cmp);
        if cfg!(target_os = "linux") {
            sorted[0]
        } else {
            sorted[sorted.len() / 10]
        }
    }
}

/// For the whole process. Windows throttles background processes and likes to put economical threads on E-cores.
pub fn boost_process() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            std::ptr::from_ref(&state).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }
}

/// No power throttling for this thread: the scheduler then moves it to performance cores.
#[cfg(windows)]
unsafe fn no_power_throttling() {
    use windows_sys::Win32::System::Threading::*;
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            std::ptr::from_ref(&state).cast(),
            size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

/// MMCSS lifts the thread into the real-time range as long as it does not overrun its time.
#[cfg(windows)]
unsafe fn multimedia_class() {
    use windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
    let mut task = 0;
    unsafe {
        AvSetMmThreadCharacteristicsW(windows_sys::w!("Games"), &mut task);
    }
}

/// Input thread: very little work per report, but every delay is visible.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn boost_reader() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        no_power_throttling();
        multimedia_class();
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        prefer_fast_cores(true);
        // Without RLIMIT_RTPRIO the kernel refuses this. Then the nice value applies.
        let param = libc::sched_param { sched_priority: 20 };
        if libc::sched_setscheduler(0, libc::SCHED_FIFO | libc::SCHED_RESET_ON_FORK, &param) != 0 {
            raise_nice(-15);
        }
    }
}

/// Present thread: waits a lot on the GPU and must not block a core.
pub fn boost_thread() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        no_power_throttling();
        multimedia_class();
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        prefer_fast_cores(true);
        raise_nice(-10);
    }
}

/// Window thread: draws the UI, but must not compete with input and present.
pub fn boost_ui() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        no_power_throttling();
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        raise_nice(-4);
    }
}

#[cfg(target_os = "linux")]
unsafe fn raise_nice(value: libc::c_int) {
    // Linux nice applies per thread. Without suitable permissions the current value stays.
    unsafe {
        if libc::getpriority(libc::PRIO_PROCESS, 0) > value {
            libc::setpriority(libc::PRIO_PROCESS, 0, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PresentTracker;

    /// VRR: the frame waits until shortly before the earliest flip, never two pending frames, after missed flips
    /// one second unpaced. Everything with reported times in ns, without a window.
    #[cfg(target_os = "linux")]
    #[test]
    fn vrr_holds_images_until_shortly_before_the_panel_may_switch() {
        use super::vrr;
        use std::time::Duration;
        const MS: i64 = 1_000_000;
        const P: i64 = 16_666_667;
        vrr::reset_for_test();
        // Fixed rate: no holding back.
        vrr::shown(100 * MS, 16_666_667, false, None);
        assert!(!vrr::active());
        assert_eq!(vrr::delay(101 * MS, false), None);
        // VRR (refresh 0): flip at 200 ms, next one at 200 + P at the earliest.
        vrr::shown(200 * MS, 0, false, None);
        assert!(vrr::active());
        // Without a writing pen (mouse, menus) nothing is held back.
        assert_eq!(vrr::delay(205 * MS, false).unwrap(), Duration::ZERO);
        vrr::pen_sample(204 * MS);
        let wait = vrr::delay(205 * MS, false).unwrap();
        let expected = Duration::from_nanos((200 * MS + P - 3 * MS - 205 * MS) as u64);
        assert_eq!(
            wait, expected,
            "Abgabe 3 ms (angenommener Weg) vor dem frühesten Wechsel"
        );
        // 3 ms earlier for the UI so it can still draw.
        assert_eq!(
            vrr::delay(205 * MS, true).unwrap(),
            expected - Duration::from_millis(3)
        );
        // Time reached and the report is fresh: immediately.
        vrr::pen_sample(200 * MS + P - 3 * MS);
        assert_eq!(
            vrr::delay(200 * MS + P - 2 * MS, false).unwrap(),
            Duration::ZERO
        );
        // If the report is already old, wait briefly for the next one.
        vrr::pen_sample(200 * MS + P - 7 * MS);
        assert_eq!(
            vrr::delay(200 * MS + P - 2 * MS, false).unwrap(),
            Duration::from_micros(250)
        );
        // Submitted, feedback still missing: the next frame waits instead of giving KWin a second one.
        vrr::released(200 * MS + P - 2 * MS);
        vrr::pen_sample(200 * MS + P - MS);
        let pending = vrr::delay(200 * MS + P, false).unwrap();
        assert!(pending >= Duration::from_micros(500), "{pending:?}");
        // The feedback shows the real flip. Path without waiting 1.5 ms, measured on frames after the minimum interval.
        let mut flip = 200 * MS + P + MS;
        for _ in 0..6 {
            let call = flip + P + 4 * MS;
            vrr::pen_sample(call - MS);
            vrr::released(call);
            flip = call + 3 * MS / 2;
            vrr::shown(flip, 0, false, Some(call));
        }
        vrr::pen_sample(flip + 9 * MS);
        let wait = vrr::delay(flip + 10 * MS, false).unwrap();
        assert_eq!(
            wait,
            Duration::from_nanos((flip + P - 3 * MS / 2 - (flip + 10 * MS)) as u64)
        );
        // Nothing shown for a long time: the panel flips immediately.
        assert_eq!(vrr::delay(flip + 3 * P, false).unwrap(), Duration::ZERO);
        // Three staggered frames miss their flip by a whole interval: submit immediately for one second.
        for _ in 0..3 {
            let call = flip + P - 2 * MS;
            vrr::pen_sample(call - MS);
            vrr::released(call);
            flip = call + 2 * MS + P;
            vrr::shown(flip, 0, false, Some(call));
        }
        vrr::pen_sample(flip + 4 * MS);
        assert_eq!(vrr::delay(flip + 5 * MS, false).unwrap(), Duration::ZERO);
        vrr::pen_sample(flip + 1_004 * MS);
        assert!(vrr::delay(flip + 1_000 * MS + 5 * MS, false).unwrap() == Duration::ZERO);
        vrr::shown(flip + 1_010 * MS, 0, false, None);
        vrr::pen_sample(flip + 1_014 * MS);
        assert!(vrr::delay(flip + 1_015 * MS, false).unwrap() > Duration::ZERO);
        vrr::reset_for_test();
    }

    #[test]
    fn latency_comes_from_the_refresh_on_which_a_present_became_visible() {
        // 1 QPC unit = 1 µs. Every frame becomes visible 18 ms after the present.
        let mut tracker = PresentTracker::new(1_000_000.);
        let mut expected = None;
        for frame in 1..=20u32 {
            let call = i64::from(frame) * 16_667;
            let shown = (frame > 1).then(|| {
                let shown = frame - 1;
                (shown, shown, i64::from(shown) * 16_667 + 18_000)
            });
            expected = tracker.observe(frame, call, shown).or(expected);
        }
        let expected = expected.unwrap();
        assert!((expected - (18. + 8.3 + 1.)).abs() < 0.2, "{expected}");
    }

    /// Wayland: the present is known first, the answer comes later and applies only to frames that made it to the
    /// panel.
    #[test]
    fn late_answers_for_shown_images_alone_give_the_latency() {
        let mut tracker = PresentTracker::new(1e9);
        let mut expected = None;
        for frame in 0..40u32 {
            // Two presents per flip. Only the later one is visible, 7 ms before the flip just in time.
            let early = 2 * frame;
            let late = early + 1;
            let flip = i64::from(frame + 1) * 16_666_667;
            tracker.called(early, flip - 12_000_000);
            tracker.called(late, flip - 7_000_000);
            expected = tracker.shown(late, 0, flip).or(expected);
        }
        let expected = expected.unwrap();
        assert!((expected - (7. + 8.33 + 1.)).abs() < 0.2, "{expected}");
        assert!((tracker.shortest_ms() - 7.).abs() < 0.2);
    }

    /// A visible frame that came shortly before the flip proves: this tight is still enough.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_shortest_visible_image_sets_the_deadline() {
        let mut tracker = PresentTracker::new(1e9);
        for frame in 0..31u32 {
            let d_ms = if frame == 7 {
                8
            } else {
                12 + i64::from(frame % 5)
            };
            let flip = i64::from(frame + 1) * 16_666_667;
            tracker.called(frame, flip - d_ms * 1_000_000);
            tracker.shown(frame, 0, flip);
        }
        assert!((tracker.shortest_ms() - 8.).abs() < 0.01);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn kernel_time_counts_the_way_through_the_compositor() {
        use super::read_clock;
        let now = std::time::Instant::now();
        let tick = (read_clock(libc::CLOCK_MONOTONIC) / 1_000_000 - 5) as u32;
        let stamped = super::kernel_instant(tick, now).unwrap();
        let age = now.duration_since(stamped).as_secs_f64() * 1000.;
        assert!((3. ..=6.5).contains(&age), "{age}");
        // A foreign clock or an old event changes nothing.
        assert!(super::kernel_instant(tick.wrapping_add(1000), now).is_none());
        assert!(super::kernel_instant(tick.wrapping_sub(1000), now).is_none());
    }

    #[test]
    fn repeats_and_implausible_statistics_do_not_change_the_estimate() {
        let mut tracker = PresentTracker::new(1_000_000.);
        assert_eq!(tracker.observe(1, 0, None), None);
        assert_eq!(tracker.observe(2, 16_000, Some((1, 1, 500_000))), None);
        assert_eq!(tracker.observe(3, 32_000, Some((1, 2, 516_000))), None);
        assert_eq!(tracker.filled, 0);
    }
}
