//! Recording of pen data for comparing Linux and Windows: raw reports and frame times, on Linux also what comes from
//! the compositor.
//!
//! `KRITZEL_PEN_LOG=datei`. The `HID` lines have the format of the training recordings. Storage and evaluation:
//! `trainingsdaten/vergleich/` (local-only, not published).
//! Formatting happens on the input thread, but only with the variable set. A separate thread writes the file.
use std::{
    io::Write,
    sync::{
        OnceLock,
        mpsc::{RecvTimeoutError, SyncSender, sync_channel},
    },
    time::Duration,
};

static WRITER: OnceLock<Option<SyncSender<String>>> = OnceLock::new();

/// Once before the input threads: so the writer thread does not inherit their priority.
pub fn init() {
    WRITER.get_or_init(|| {
        let path = std::env::var_os("KRITZEL_PEN_LOG")?;
        let mut file = std::io::BufWriter::new(std::fs::File::create(path).ok()?);
        let (sender, receiver) = sync_channel::<String>(16_384);
        std::thread::Builder::new()
            .name("kritzel-pen-log".into())
            .spawn(move || {
                loop {
                    match receiver.recv_timeout(Duration::from_millis(250)) {
                        Ok(line) => {
                            let _ = writeln!(file, "{line}");
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            let _ = file.flush();
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok()?;
        Some(sender)
    });
}

pub fn enabled() -> bool {
    WRITER.get().is_some_and(Option::is_some)
}

fn write(line: String) {
    if let Some(Some(sender)) = WRITER.get() {
        // Better to lose a line than to hold up the input thread.
        let _ = sender.try_send(line);
    }
}

/// A raw report as contained in the training recordings.
pub fn raw(at_ms: f64, bytes: &[u8]) {
    let Some(&report) = bytes.first() else {
        return;
    };
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    write(format!("HID {at_ms:.3} 0 {report} {} {hex}", bytes.len()));
}

/// An event from the compositor as the tablet thread receives it.
#[cfg(target_os = "linux")]
pub fn wayland(at_ms: f64, event: &crate::pen_tablet::Event) {
    use crate::pen_tablet::Event;
    write(match event {
        Event::In { wacom } => format!("WL {at_ms:.3} in {}", u8::from(*wacom)),
        Event::Down => format!("WL {at_ms:.3} down"),
        Event::Up => format!("WL {at_ms:.3} up"),
        Event::Out => format!("WL {at_ms:.3} out"),
        Event::Removed => format!("WL {at_ms:.3} removed"),
        Event::Pose {
            position,
            pressure,
            tilt,
        } => {
            let [tilt_x, tilt_y] = tilt.unwrap_or([f32::NAN; 2]);
            format!(
                "WL {at_ms:.3} pose {} {} {pressure} {tilt_x} {tilt_y}",
                position[0], position[1]
            )
        }
        Event::Button { signal, pressed } => {
            format!("WL {at_ms:.3} button {signal} {}", u8::from(*pressed))
        }
        Event::Frame(tick) => format!("WL {at_ms:.3} frame {}", tick.map_or(-1, i64::from)),
    });
}

/// Frame `count` is going to the compositor right now.
pub fn present_called(at_ms: f64, count: u32) {
    write(format!("PC {at_ms:.3} {count}"));
}

#[cfg(all(target_os = "linux", feature = "ink-lab"))]
pub fn lab_present(count: u32, sample: u64, captured_ms: f64, replay: bool) {
    write(format!(
        "LP {captured_ms:.3} {count} {sample} {}",
        u8::from(replay)
    ));
}

#[cfg(all(target_os = "linux", feature = "ink-lab"))]
pub fn lab_input(sample: u64, reading: crate::pen_direct::Reading) {
    if !enabled() {
        return;
    }
    let now = crate::native_latency::monotonic_ms();
    let capture = now - reading.captured.elapsed().as_secs_f64() * 1000.;
    let arrival = now - reading.received.elapsed().as_secs_f64() * 1000.;
    write(format!(
        "LI {arrival:.3} {capture:.3} {sample} {}",
        u8::from(reading.down)
    ));
}

/// Frame `count` became visible. `shown_ms` is the time of the flip.
pub fn present_shown(count: u32, shown_ms: f64, refresh_ns: u32, vsync: bool, zero_copy: bool) {
    write(format!(
        "PS {shown_ms:.3} {count} {refresh_ns} {} {}",
        u8::from(vsync),
        u8::from(zero_copy)
    ));
}

/// DXGI frame statistics unchanged, to recompute the assignment of `PS`.
#[cfg(windows)]
pub fn frame_statistics(present: u32, present_refresh: u32, sync_refresh: u32, sync_ms: f64) {
    write(format!(
        "PR {sync_ms:.3} {present} {present_refresh} {sync_refresh}"
    ));
}

/// VRR pacing: present thread query (`ui`: before providing), last flip and last submission, wait time
/// (−1: no VRR).
#[cfg(target_os = "linux")]
pub fn vrr_debug(now_ms: f64, ui: bool, flip_ms: f64, release_ms: f64, wait_ms: f64) {
    write(format!(
        "VD {now_ms:.3} {} {flip_ms:.3} {release_ms:.3} {wait_ms:.3}",
        u8::from(ui)
    ));
}

/// VRR pacing: staggered frames missed their flip, Kritzel submits unpaced for one second.
#[cfg(target_os = "linux")]
pub fn vrr_paused(flip_ms: f64) {
    write(format!("VP {flip_ms:.3}"));
}

/// Cursor tip: frame `count` goes to the compositor, and when it became visible.
#[cfg(target_os = "linux")]
pub fn cursor_called(at_ms: f64, count: u32) {
    write(format!("CC {at_ms:.3} {count}"));
}

#[cfg(target_os = "linux")]
pub fn cursor_shown(count: u32, shown_ms: f64) {
    write(format!("CS {shown_ms:.3} {count}"));
}

/// Frame `count` was replaced before the compositor took it.
#[cfg(target_os = "linux")]
pub fn present_discarded(at_ms: f64, count: u32) {
    write(format!("PD {at_ms:.3} {count}"));
}

/// Present thread tip: age of the last point, time to light, actual lead.
pub fn tail(at_ms: f64, age_ms: f64, latency_ms: f64, lead_ms: f64) {
    write(format!(
        "PT {at_ms:.3} {age_ms:.2} {latency_ms:.2} {lead_ms:.2}"
    ));
}
