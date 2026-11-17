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
}

pub struct Trace {
    sender: Option<SyncSender<Record>>,
    thread: Option<std::thread::JoinHandle<()>>,
    failed: Arc<AtomicBool>,
    start: Instant,
    dropped: u64,
}

impl Trace {
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("KRITZEL_TRACE")?;
        let file = std::fs::File::create(path).ok()?;
        Self::with_writer(std::io::BufWriter::new(file), 512).ok()
    }
    fn with_writer(writer: impl Write + Send + 'static, capacity: usize) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        let failed = Arc::new(AtomicBool::new(false));
        let error = failed.clone();
        let thread = std::thread::Builder::new()
            .name("kritzel-trace".into())
            .spawn(move || {
                if write_records(writer, receiver).is_err() {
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
        if self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.try_send(record).is_err())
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

fn write_records(mut writer: impl Write, receiver: mpsc::Receiver<Record>) -> io::Result<()> {
    writeln!(
        writer,
        "t_ms,frame_ms,samples,phase,sx,sy,hover_x,hover_y,pressure,poll_ms,ed_ms,dt_ms,predict_ms,predict_context,predict_x,predict_y,input_age_ms,trace_dropped,pointer_qpc_age_ms,pointer_tick_age_ms,message_tick_age_ms,history_count,last_acquire_ms,last_submit_ms,last_present_ms,present_count,raw_seq,raw_source_time_ms,raw_arrival_age_ms,raw_capture_age_ms,raw_unit_x,raw_unit_y,raw_down,late_real_points_total,ink_replay_frames_total,native_pen_x,native_pen_y,native_pen_age_ms,direct_active,photon_ms,direct_scanout,expected_ms,deadline_ms"
    )?;
    loop {
        match receiver.recv_timeout(std::time::Duration::from_millis(250)) {
            Ok(r) => writeln!(
                writer,
                "{:.2},{:.2},{},{},{},{},{},{},{:.3},{:.3},{:.3},{:.2},{:.2},{},{},{},{:.3},{},{:.3},{:.3},{:.3},{},{:.3},{:.3},{:.3},{},{},{:.3},{:.3},{:.3},{:.5},{:.5},{},{},{},{:.3},{:.3},{:.3},{},{:.2},{},{:.2},{:.2}",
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
                r.deadline_ms
            )?,
            Err(mpsc::RecvTimeoutError::Timeout) => writer.flush()?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return writer.flush(),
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
        tx.send(Record {
            input_age_ms: 22.,
            frame_ms: 2.,
            context: "line",
            ..Default::default()
        })
        .unwrap();
        drop(tx);
        let mut bytes = Vec::new();
        write_records(&mut bytes, rx).unwrap();
        let csv = String::from_utf8(bytes).unwrap();
        assert!(csv.contains("input_age_ms,trace_dropped"));
        assert!(csv.contains(",22.000,0,"));
        let mut lines = csv.lines();
        assert_eq!(
            lines.next().unwrap().split(',').count(),
            lines.next().unwrap().split(',').count()
        );
    }
}
