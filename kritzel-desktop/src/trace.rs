//! Opt-in latency log: only fixed records on the UI path, formatting/file I/O in the worker.
use std::io::{self, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, SyncSender},
};
use web_time::Instant;

#[derive(Clone, Copy, Default)]
pub struct Record {
    pub t_ms: f64,
    pub frame_ms: f32,
    pub samples: usize,
    pub phase: i32,
    pub pos: [f32; 2],
    pub hover: [f32; 2],
    pub pressure: f32,
    pub poll_ms: f32,
    pub editor_ms: f32,
    pub dt_ms: f32,
    pub predict_ms: f64,
    pub context: &'static str,
    pub predict_pos: [f32; 2],
    pub input_age_ms: f64,
    pub dropped: u64,
    pub windows_clock: [f64; 4],
    pub gpu_calls_ms: [f32; 3],
    pub presents: u64,
    pub raw_pen: [f64; 7],
    pub late_points: u64,
    pub ink_replays: u64,
    pub native_pen: [f64; 3],
    pub direct_active: bool,
    pub photon_ms: f64,
    pub direct_scanout: bool,
    pub expected_ms: f64,
    pub deadline_ms: f64,
    pub scroll: Scroll,
}

/// What the view did this frame, for the scroll trace (user report 2026-12-15: touchpad scrolling still has small
/// hitches). Filled by the editor; the per-message wheel log goes to a second file ([`Wheel`]).
#[derive(Clone, Copy, Default)]
pub struct Scroll {
    /// View offset in screen points (jumps by a page height when the current page changes in the continuous view).
    pub offset: [f32; 2],
    /// Origin of the whole notebook in screen points: continuous with the movement across pages; NaN outside the
    /// continuous view.
    pub doc_y: f32,
    pub zoom: f32,
    /// Wheel events egui delivered this frame.
    pub wheel_events: u32,
    /// Touchpad steps applied at once, and mouse notches handed to the glide (screen points).
    pub direct: [f32; 2],
    pub notches: [f32; 2],
    /// `idle`, `touchpad` (steps running, waiting for the lift), `fling`, `glide`, or `fling+glide`.
    pub motion: &'static str,
    /// Momentum speed after this frame (points per second).
    pub fling_v: [f32; 2],
    /// Time step the momentum and glide used this frame (egui's `stable_dt`).
    pub step_dt_ms: f32,
}

/// One wheel message from Windows (`WM_MOUSEWHEEL`), on the trace's clock.
#[derive(Clone, Copy, Default)]
pub struct Wheel {
    pub t_ms: f64,
    pub queued_ms: u32,
    pub delta: i16,
    pub horizontal: bool,
}

// Not boxed: a box would allocate on the UI thread every frame; the channel's slots are allocated once.
#[allow(clippy::large_enum_variant)]
enum Line {
    Frame(Record),
    // Only Windows reports wheel messages; elsewhere just the tests build this line.
    #[cfg_attr(not(windows), allow(dead_code))]
    Wheel(Wheel),
}

pub struct Trace {
    sender: Option<SyncSender<Line>>,
    thread: Option<std::thread::JoinHandle<()>>,
    failed: Arc<AtomicBool>,
    start: Instant,
    dropped: u64,
}

impl Trace {
    pub fn from_env() -> Option<Self> {
        let path = std::path::PathBuf::from(std::env::var_os("KRITZEL_TRACE")?);
        let file = std::fs::File::create(&path).ok()?;
        // Wheel messages beside it: `scroll-1.csv` → `scroll-1.wheel.csv` (only Windows reports them).
        let wheels: Box<dyn Write + Send> = if cfg!(windows) {
            let file = std::fs::File::create(path.with_extension("wheel.csv")).ok()?;
            Box::new(std::io::BufWriter::new(file))
        } else {
            Box::new(io::sink())
        };
        Self::with_writer(std::io::BufWriter::new(file), wheels, 2048).ok()
    }
    fn with_writer(
        writer: impl Write + Send + 'static,
        wheels: impl Write + Send + 'static,
        capacity: usize,
    ) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        let failed = Arc::new(AtomicBool::new(false));
        let error = failed.clone();
        let thread = std::thread::Builder::new()
            .name("kritzel-trace".into())
            .spawn(move || {
                if write_records(writer, wheels, receiver).is_err() {
                    error.store(true, Ordering::Release);
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            thread: Some(thread),
            failed,
            start: Instant::now(),
            dropped: 0,
        })
    }
    pub fn record(&mut self, mut record: Record) {
        record.t_ms = self.start.elapsed().as_secs_f64() * 1000.;
        record.dropped = self.dropped;
        self.send(Line::Frame(record));
    }
    /// A wheel message that reached the window at `arrived` (only Windows reports them).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn record_wheel(&mut self, arrived: Instant, queued_ms: u32, delta: i16, horizontal: bool) {
        let t_ms = arrived
            .checked_duration_since(self.start)
            .map_or(0., |d| d.as_secs_f64() * 1000.);
        self.send(Line::Wheel(Wheel {
            t_ms,
            queued_ms,
            delta,
            horizontal,
        }));
    }
    fn send(&mut self, line: Line) {
        if self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.try_send(line).is_err())
        {
            self.dropped += 1;
        }
    }
    pub fn status(&self) -> (u64, bool) {
        (self.dropped, self.failed.load(Ordering::Acquire))
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn write_records(
    mut writer: impl Write,
    mut wheels: impl Write,
    receiver: mpsc::Receiver<Line>,
) -> io::Result<()> {
    writeln!(wheels, "t_ms,queued_ms,delta,horizontal")?;
    writeln!(
        writer,
        "t_ms,frame_ms,samples,phase,sx,sy,hover_x,hover_y,pressure,poll_ms,ed_ms,dt_ms,predict_ms,predict_context,predict_x,predict_y,input_age_ms,trace_dropped,pointer_qpc_age_ms,pointer_tick_age_ms,message_tick_age_ms,history_count,last_acquire_ms,last_submit_ms,last_present_ms,present_count,raw_seq,raw_source_time_ms,raw_arrival_age_ms,raw_capture_age_ms,raw_unit_x,raw_unit_y,raw_down,late_real_points_total,ink_replay_frames_total,native_pen_x,native_pen_y,native_pen_age_ms,direct_active,photon_ms,direct_scanout,expected_ms,deadline_ms,scroll_x,scroll_y,doc_y,zoom,wheel_events,direct_x,direct_y,notch_x,notch_y,motion,fling_vx,fling_vy,step_dt_ms"
    )?;
    loop {
        match receiver.recv_timeout(std::time::Duration::from_millis(250)) {
            Ok(Line::Wheel(w)) => writeln!(
                wheels,
                "{:.3},{},{},{}",
                w.t_ms,
                w.queued_ms,
                w.delta,
                u8::from(w.horizontal)
            )?,
            Ok(Line::Frame(r)) => writeln!(
                writer,
                "{:.2},{:.2},{},{},{},{},{},{},{:.3},{:.3},{:.3},{:.2},{:.2},{},{},{},{:.3},{},{:.3},{:.3},{:.3},{},{:.3},{:.3},{:.3},{},{},{:.3},{:.3},{:.3},{:.5},{:.5},{},{},{},{:.3},{:.3},{:.3},{},{:.2},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.4},{},{:.2},{:.2},{:.2},{:.2},{},{:.1},{:.1},{:.2}",
                r.t_ms,
                r.frame_ms,
                r.samples,
                r.phase,
                r.pos[0],
                r.pos[1],
                r.hover[0],
                r.hover[1],
                r.pressure,
                r.poll_ms,
                r.editor_ms,
                r.dt_ms,
                r.predict_ms,
                r.context,
                r.predict_pos[0],
                r.predict_pos[1],
                r.input_age_ms,
                r.dropped,
                r.windows_clock[0],
                r.windows_clock[1],
                r.windows_clock[2],
                r.windows_clock[3],
                r.gpu_calls_ms[0],
                r.gpu_calls_ms[1],
                r.gpu_calls_ms[2],
                r.presents,
                r.raw_pen[0],
                r.raw_pen[1],
                r.raw_pen[2],
                r.raw_pen[3],
                r.raw_pen[4],
                r.raw_pen[5],
                r.raw_pen[6],
                r.late_points,
                r.ink_replays,
                r.native_pen[0],
                r.native_pen[1],
                r.native_pen[2],
                u8::from(r.direct_active),
                r.photon_ms,
                u8::from(r.direct_scanout),
                r.expected_ms,
                r.deadline_ms,
                r.scroll.offset[0],
                r.scroll.offset[1],
                r.scroll.doc_y,
                r.scroll.zoom,
                r.scroll.wheel_events,
                r.scroll.direct[0],
                r.scroll.direct[1],
                r.scroll.notches[0],
                r.scroll.notches[1],
                if r.scroll.motion.is_empty() {
                    "-"
                } else {
                    r.scroll.motion
                },
                r.scroll.fling_v[0],
                r.scroll.fling_v[1],
                r.scroll.step_dt_ms
            )?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                writer.flush()?;
                wheels.flush()?;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                wheels.flush()?;
                return writer.flush();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_disk_never_blocks_producer_and_overflow_is_counted() {
        struct BlockedWriter {
            entered: Option<mpsc::Sender<()>>,
            resume: mpsc::Receiver<()>,
        }
        impl Write for BlockedWriter {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if let Some(entered) = self.entered.take() {
                    entered.send(()).unwrap();
                    self.resume.recv().unwrap();
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (entered, wait) = mpsc::channel();
        let (resume, blocked) = mpsc::channel();
        let mut trace = Trace::with_writer(
            BlockedWriter {
                entered: Some(entered),
                resume: blocked,
            },
            io::sink(),
            2,
        )
        .unwrap();
        wait.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        for _ in 0..100 {
            trace.record(Record::default());
        }
        assert_eq!(trace.status(), (98, false));
        resume.send(()).unwrap();
        drop(trace);
    }
    #[test]
    fn csv_retains_input_age_separately_from_cpu_work() {
        let (tx, rx) = mpsc::channel();
        tx.send(Line::Frame(Record {
            input_age_ms: 22.,
            frame_ms: 2.,
            context: "line",
            ..Default::default()
        }))
        .unwrap();
        drop(tx);
        let mut bytes = Vec::new();
        write_records(&mut bytes, io::sink(), rx).unwrap();
        let csv = String::from_utf8(bytes).unwrap();
        assert!(csv.contains("input_age_ms,trace_dropped"));
        assert!(csv.contains(",22.000,0,"));
        let mut lines = csv.lines();
        assert_eq!(
            lines.next().unwrap().split(',').count(),
            lines.next().unwrap().split(',').count()
        );
    }
    #[test]
    fn wheel_messages_go_to_their_own_file_and_frames_keep_scroll_columns() {
        let (tx, rx) = mpsc::channel();
        tx.send(Line::Wheel(Wheel {
            t_ms: 12.5,
            queued_ms: 3,
            delta: -17,
            horizontal: false,
        }))
        .unwrap();
        tx.send(Line::Frame(Record {
            scroll: Scroll {
                offset: [0., -340.],
                wheel_events: 2,
                motion: "touchpad",
                ..Default::default()
            },
            ..Default::default()
        }))
        .unwrap();
        drop(tx);
        let (mut frames, mut wheels) = (Vec::new(), Vec::new());
        write_records(&mut frames, &mut wheels, rx).unwrap();
        let wheels = String::from_utf8(wheels).unwrap();
        assert_eq!(wheels, "t_ms,queued_ms,delta,horizontal\n12.500,3,-17,0\n");
        let frames = String::from_utf8(frames).unwrap();
        let mut lines = frames.lines();
        let (head, row) = (lines.next().unwrap(), lines.next().unwrap());
        assert_eq!(head.split(',').count(), row.split(',').count());
        assert!(head.contains("scroll_y,doc_y,zoom,wheel_events"));
        assert!(row.contains(",-340.00,"));
        assert!(row.contains(",touchpad,"));
    }
}
