//! Ink lab: feed recorded reports through the same producer as hidraw.
use super::*;
use std::io::{BufRead, BufReader};

struct Report {
    offset: Duration,
    bytes: Vec<u8>,
}

fn reports(path: &Path) -> io::Result<Vec<Report>> {
    let mut reports = Vec::new();
    let mut start = None;
    for line in BufReader::new(File::open(path)?).lines() {
        let line = line?;
        let mut fields = line.split_ascii_whitespace();
        if fields.next() != Some("HID") {
            continue;
        }
        let Some(ms) = fields.next().and_then(|s| s.parse::<f64>().ok()) else {
            continue;
        };
        let Some(hex) = fields.nth(3) else {
            continue;
        };
        if !ms.is_finite() || !hex.len().is_multiple_of(2) {
            continue;
        }
        let bytes: Option<Vec<u8>> = hex
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect();
        let Some(bytes) = bytes.filter(|bytes| WacomReport::decode(bytes).is_some()) else {
            continue;
        };
        let elapsed = (ms - *start.get_or_insert(ms)) / 1000.;
        let Ok(offset) = Duration::try_from_secs_f64(elapsed) else {
            continue;
        };
        reports.push(Report { offset, bytes });
    }
    Ok(reports)
}

pub(super) fn start(mut producer: Producer, path: &Path) -> Result<ReaderThread, String> {
    let path = path.to_path_buf();
    let axes = configured_axes()?
        .or_else(wcom4a00_axes)
        .ok_or("Ink lab: Achsen fehlen.")?;
    let mut decoder = WacomDecoder::new(axes);
    producer.set_size_mm(decoder.size_mm());
    let thread = std::thread::Builder::new()
        .name("kritzel-ink-lab".into())
        .spawn(move || {
            let reports = match reports(&path) {
                Ok(reports) if !reports.is_empty() => reports,
                Ok(_) => {
                    producer.failed("Ink lab: Keine WCOM4A00-Berichte.".into());
                    producer.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                Err(err) => {
                    producer.failed(format!("Ink lab: {err}"));
                    producer.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            };
            let start = Instant::now() + Duration::from_secs(1);
            let stop = producer.stop.clone();
            let wait = |until: Instant| {
                while !stop.load(Ordering::Acquire) {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return true;
                    }
                    std::thread::park_timeout(left);
                }
                false
            };
            let subsurface = matches!(
                std::env::var("KRITZEL_INK_LAB_SUBSURFACE").as_deref(),
                Ok("1" | "dma")
            );
            for (seq, report) in reports.into_iter().enumerate() {
                let Some(deadline) = start.checked_add(report.offset) else {
                    break;
                };
                if !wait(deadline) {
                    return;
                }
                if let Some(reading) = decoder.decode(&report.bytes, Instant::now()) {
                    if subsurface {
                        let sample = seq as u64 + 1;
                        crate::pen_log::lab_input(sample, reading);
                        crate::native_present_linux::lab_surface::submit(sample, reading);
                    } else {
                        producer.publish(&mut [reading]);
                    }
                }
            }
            if wait(Instant::now() + Duration::from_secs(1)) {
                producer.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        })
        .map_err(|err| err.to_string())?;
    let wake = thread.thread().clone();
    Ok((
        thread,
        Box::new(move || wake.unpark()),
        "Ink lab · Aufnahme",
    ))
}
