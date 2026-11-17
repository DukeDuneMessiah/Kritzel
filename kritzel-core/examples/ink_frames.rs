//! Evaluates the pen tip as it appears on the panel, instead of per sample.
//!
//! The example replays real HID recordings with their measured arrival times, simulates a panel and
//! compares, per frame, the visible tip with the true pen position at the moment of light output.
//! It separates lag, overshoot, lateral error and the flicker of the tip from frame to frame.
//!
//! cargo run --release -p kritzel-core --example ink_frames -- --latency 26 --hz 60 file.log [more.log]
//!
//! The latency is an assumption about compositor and panel, not a measurement. Comparisons apply to the same
//! frames and the same target time; on recordings already trained on, they are retests, not holdouts.

#[path = "../../docs/stift-latenz/legacy/horizon-20261106/ink_predictor.rs"]
#[allow(dead_code)]
mod baseline;
#[path = "../../docs/stift-latenz/legacy/frame-20261107/ink_predictor.rs"]
#[allow(dead_code)]
mod morning;

use kritzel_core::predict::PenPredictor;
use serde_json::json;

type Point = (f64, f64);

fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}
fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn len(a: Point) -> f64 {
    a.0.hypot(a.1)
}

#[derive(Clone, Copy)]
struct Sample {
    arrival: f64,
    scan: f64,
    p: Point,
    pressure: f64,
    dt_scan: f64,
    dt_arrival: f64,
}

struct Contact {
    samples: Vec<Sample>,
    /// Reports without pressure right before touch-down, oldest first: interval to the predecessor, position.
    hover: Vec<(f64, Point)>,
    file: usize,
}

/// Contacts of a recording. `scan` is the hardware time, mapped onto the recording's host clock.
/// The offset is the minimum of arrival minus scan over the contiguous section.
fn read(
    path: &str,
    file: usize,
    start: f64,
) -> Result<(Vec<Contact>, f64), Box<dyn std::error::Error>> {
    #[derive(Clone, Copy)]
    struct Raw {
        arrival: f64,
        ticks: f64,
        x: f64,
        y: f64,
        pressure: f64,
    }
    let mut runs: Vec<Vec<Raw>> = vec![vec![]];
    let mut previous: Option<(u16, f64)> = None;
    let mut ticks = 0.;
    let mut first = None;
    let mut last_time = start;
    for line in std::fs::read_to_string(path)?.lines() {
        let p: Vec<_> = line.split_whitespace().collect();
        if p.len() < 6 || p[0] != "HID" || p[3] != "20" {
            continue;
        }
        let b = (0..p[5].len() / 2)
            .map(|i| u8::from_str_radix(&p[5][i * 2..i * 2 + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        if b.len() < 22 {
            continue;
        }
        let get = |i| u16::from_le_bytes([b[i], b[i + 1]]);
        let host: f64 = p[1].parse()?;
        let arrival = start + (host - *first.get_or_insert(host)).max(0.);
        last_time = arrival;
        let tick = get(20);
        if let Some((old, old_arrival)) = previous {
            let delta = tick.wrapping_sub(old);
            if delta <= 1250 && arrival - old_arrival < 125. {
                ticks += f64::from(delta);
            } else {
                runs.push(vec![]);
                ticks = 0.;
            }
        }
        previous = Some((tick, arrival));
        runs.last_mut().unwrap().push(Raw {
            arrival,
            ticks,
            x: f64::from(get(2)) / 97.,
            y: f64::from(get(4)) / 97.,
            pressure: f64::from(get(6)) / 4095.,
        });
    }
    let mut contacts = vec![];
    for run in runs {
        let Some(offset) = run
            .iter()
            .map(|r| r.arrival - r.ticks * 0.1)
            .min_by(f64::total_cmp)
        else {
            continue;
        };
        let mut current: Vec<Sample> = vec![];
        let mut hover: Vec<(f64, Point)> = vec![];
        let mut previous_ticks: Option<f64> = None;
        let mut pending_hover: Vec<(f64, Point)> = vec![];
        for r in run {
            let scan = r.ticks * 0.1 + offset;
            let since = previous_ticks.map_or(0., |t| (r.ticks - t) * 0.1);
            previous_ticks = Some(r.ticks);
            if r.pressure == 0. {
                hover.push((since, (r.x, r.y)));
                if hover.len() > 80 {
                    hover.remove(0);
                }
            } else if current.is_empty() {
                pending_hover = std::mem::take(&mut hover);
            }
            if r.pressure > 0. {
                let (dt_scan, dt_arrival) = current
                    .last()
                    .map_or((0., 0.), |s| (scan - s.scan, r.arrival - s.arrival));
                // A scan gap separates the contact, as in the client.
                if dt_scan > 45. {
                    contacts.push(Contact {
                        samples: std::mem::take(&mut current),
                        hover: std::mem::take(&mut pending_hover),
                        file,
                    });
                }
                let new = current.is_empty();
                current.push(Sample {
                    arrival: r.arrival,
                    scan,
                    p: (r.x, r.y),
                    pressure: r.pressure,
                    dt_scan: if new { 0. } else { dt_scan },
                    dt_arrival: if new { 0. } else { dt_arrival },
                });
            } else if !current.is_empty() {
                contacts.push(Contact {
                    samples: std::mem::take(&mut current),
                    hover: std::mem::take(&mut pending_hover),
                    file,
                });
            }
        }
        if !current.is_empty() {
            contacts.push(Contact {
                samples: current,
                hover: pending_hover,
                file,
            });
        }
    }
    Ok((contacts, last_time))
}

fn truth(samples: &[Sample], t: f64) -> Point {
    let last = samples[samples.len() - 1];
    if t >= last.scan {
        return last.p;
    }
    if t <= samples[0].scan {
        return samples[0].p;
    }
    let i = samples.partition_point(|s| s.scan <= t);
    let (a, b) = (samples[i - 1], samples[i]);
    let f = (t - a.scan) / (b.scan - a.scan).max(1e-6);
    (a.p.0 + (b.p.0 - a.p.0) * f, a.p.1 + (b.p.1 - a.p.1) * f)
}

#[derive(Default)]
struct Bin {
    over: Vec<f64>,
    lag: Vec<f64>,
    cross: Vec<f64>,
    flicker: Vec<f64>,
    side_flicker: Vec<f64>,
    back: Vec<f64>,
    lead: Vec<f64>,
    frames: usize,
}

fn stats(values: &[f64]) -> serde_json::Value {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return json!({"n": 0});
    }
    let q = |f: f64| v[((v.len() - 1) as f64 * f).round() as usize];
    json!({"mean": v.iter().sum::<f64>() / v.len() as f64, "p50": q(0.5), "p95": q(0.95), "p99": q(0.99)})
}

fn value(v: &serde_json::Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(f64::NAN)
}

const BINS: [(&str, f64, f64); 6] = [
    ("<25", 0., 25.),
    ("25-80", 25., 80.),
    ("80-200", 80., 200.),
    ("200-450", 200., 450.),
    ("450-800", 450., 800.),
    (">800", 800., f64::INFINITY),
];

/// Time since touch-down in ms: how good is the tip on a new stroke?
const AGES: [(&str, f64, f64); 5] = [
    ("<30ms", f64::NEG_INFINITY, 30.),
    ("30-60", 30., 60.),
    ("60-120", 60., 120.),
    ("120-250", 120., 250.),
    (">250", 250., f64::INFINITY),
];

/// A tip that behaves like the client: input per sample, query per frame.
trait Tip {
    fn hover(&mut self, _dt: f64, _p: Point) {}
    fn begin(&mut self, t: f64);
    fn push(&mut self, dt: f64, p: Point, pressure: f64);
    fn end(&mut self, t: f64);
    /// `age`: ms since sampling the last point. `latency`: ms until light output. Result: offset, lead.
    fn tip(&mut self, age: f64, latency: f64) -> (Point, f64);
}

struct Baseline {
    predictor: baseline::PenPredictor,
    cap: f64,
}
impl Tip for Baseline {
    fn begin(&mut self, t: f64) {
        self.predictor.begin_stroke_at(t);
    }
    fn push(&mut self, dt: f64, p: Point, pressure: f64) {
        self.predictor.push_sample(dt, p.0, p.1, pressure);
    }
    fn end(&mut self, t: f64) {
        self.predictor.end_stroke_at(t);
    }
    fn tip(&mut self, age: f64, _latency: f64) -> (Point, f64) {
        let reach = self.predictor.horizon_limit_at(self.cap, age);
        (
            self.predictor.displacement(reach).unwrap_or((0., 0.)),
            reach,
        )
    }
}

struct Morning {
    predictor: morning::PenPredictor,
}
impl Tip for Morning {
    fn begin(&mut self, t: f64) {
        self.predictor.begin_stroke_at(t);
    }
    fn push(&mut self, dt: f64, p: Point, pressure: f64) {
        self.predictor.push_sample(dt, p.0, p.1, pressure);
    }
    fn end(&mut self, t: f64) {
        self.predictor.end_stroke_at(t);
    }
    fn tip(&mut self, age: f64, latency: f64) -> (Point, f64) {
        let plan = self.predictor.frame_tip(age, latency);
        ((plan.dx, plan.dy), plan.horizon_ms)
    }
}

struct Current {
    predictor: PenPredictor,
    frame: u64,
}
impl Tip for Current {
    fn hover(&mut self, dt: f64, p: Point) {
        self.predictor.push_hover(dt, p.0, p.1);
    }
    fn begin(&mut self, t: f64) {
        self.predictor.begin_stroke_at(t);
    }
    fn push(&mut self, dt: f64, p: Point, pressure: f64) {
        self.predictor.push_sample(dt, p.0, p.1, pressure);
    }
    fn end(&mut self, t: f64) {
        self.predictor.end_stroke_at(t);
    }
    fn tip(&mut self, age: f64, latency: f64) -> (Point, f64) {
        self.frame += 1;
        let plan = self.predictor.frame_tip(age, latency);
        ((plan.dx, plan.dy), plan.horizon_ms)
    }
}

struct None_;
impl Tip for None_ {
    fn begin(&mut self, _: f64) {}
    fn push(&mut self, _: f64, _: Point, _: f64) {}
    fn end(&mut self, _: f64) {}
    fn tip(&mut self, _: f64, _: f64) -> (Point, f64) {
        ((0., 0.), 0.)
    }
}

/// When the tip is computed and what is known about the light time at that point.
#[derive(Clone, Copy, PartialEq)]
enum Timing {
    /// Shortly before each frame's deadline, with exact knowledge of the light time.
    AtDeadline,
    /// On every arriving report, with exact knowledge of the frame phase.
    OnArrivalPhase,
    /// On every arriving report, with a fixed mean latency.
    OnArrivalFixed,
    /// Once per frame, shortly after the last compositing: this is how the Wayland frame callback paces the UI.
    FrameCallback,
}

struct Options {
    hz: f64,
    latency: f64,
    guard: f64,
    jitter_input: bool,
    timing: Timing,
    /// Path from the kernel to the app via the compositor, ms. The sampling time stays, only the arrival shifts.
    transport: f64,
    /// From the arrival of a report to the present, ms.
    draw: f64,
    /// With the frame callback: how long after the previous frame's deadline the UI reads the input, ms.
    callback: f64,
    /// Fixed assumption until light instead of the measurement. Then the prediction does not know the transport either.
    assume: Option<f64>,
    /// The prediction believes the deadline is this early; the real one stays `guard`. It then sometimes aims one frame too far.
    believed_guard: Option<f64>,
}

/// Replays all contacts frame by frame. Frames keep running between contacts.
fn run(contacts: &[Contact], tip: &mut dyn Tip, o: &Options) -> Vec<Bin> {
    let mut bins: Vec<Bin> = (0..BINS.len() + AGES.len())
        .map(|_| Bin::default())
        .collect();
    let period = 1000. / o.hz;
    for contact in contacts {
        let s = &contact.samples;
        if s.len() < 2 {
            continue;
        }
        for &(dt, p) in &contact.hover {
            tip.hover(dt, p);
        }
        tip.begin(s[0].arrival);
        let start = s[0].arrival;
        let end = s[s.len() - 1].arrival;
        // Fixed frame phase over the recording: the frame grid does not depend on the contact.
        let mut frame = (start / period).ceil() * period;
        let mut next = 0;
        let mut previous: Option<(Point, Point, Point)> = None;
        let mut older: Option<Point> = None;
        let mut presented: Option<(Point, f64, Sample)> = None;
        while frame - o.guard <= end + 0.001 {
            let cutoff = frame - o.guard;
            // This frame sees the reports that have arrived up to here.
            let sampled = if o.timing == Timing::FrameCallback {
                cutoff - period + o.callback
            } else {
                cutoff
            };
            while next < s.len() && s[next].arrival + o.transport <= sampled {
                let sample = s[next];
                let dt = if o.jitter_input {
                    sample.dt_arrival.max(0.01)
                } else {
                    sample.dt_scan
                };
                tip.push(if next == 0 { 0. } else { dt }, sample.p, sample.pressure);
                next += 1;
                if !matches!(o.timing, Timing::AtDeadline | Timing::FrameCallback) {
                    // The frame is produced shortly after arrival and replaces the previous one.
                    let drawn = sample.arrival + o.transport + o.draw;
                    let photon_frame = if drawn <= cutoff {
                        cutoff
                    } else {
                        cutoff + period
                    };
                    let latency = if let Some(believed) = o.believed_guard {
                        // The frame flip the prediction considers reachable, then the same path down to the scanline.
                        ((drawn + believed) / period).ceil() * period + o.latency - o.guard - drawn
                    } else if o.timing == Timing::OnArrivalPhase {
                        photon_frame + o.latency - drawn
                    } else {
                        o.latency + 4.
                    };
                    let origin = if o.jitter_input {
                        sample.arrival
                    } else {
                        sample.scan
                    };
                    let (offset, lead) = tip.tip((drawn - origin).max(0.), latency);
                    if drawn <= cutoff {
                        presented = Some((offset, lead, sample));
                    }
                }
            }
            if next == 0 {
                frame += period;
                continue;
            }
            let last = s[next - 1];
            let photon = cutoff + o.latency;
            let age = sampled
                - if o.jitter_input {
                    last.arrival
                } else {
                    last.scan + o.assume.map_or(0., |_| o.transport)
                };
            let (offset, lead, last) =
                if matches!(o.timing, Timing::AtDeadline | Timing::FrameCallback) {
                    let target = o.assume.unwrap_or(photon - sampled);
                    let (offset, lead) = tip.tip(age.max(0.), target);
                    (offset, lead, last)
                } else if let Some(shown) = presented {
                    shown
                } else {
                    frame += period;
                    continue;
                };
            let shown = add(last.p, offset);
            // Error evaluation only while the pen is still down at light time.
            let end_scan = s[s.len() - 1].scan;
            if photon <= end_scan {
                let pen = truth(s, photon);
                let around = sub(truth(s, photon + 6.), truth(s, photon - 6.));
                let speed = len(around) / 12. * 1000.;
                let bin = BINS
                    .iter()
                    .position(|(_, lo, hi)| speed >= *lo && speed < *hi)
                    .unwrap_or(0);
                let since_touch = photon - s[0].scan;
                let age_bin = BINS.len()
                    + AGES
                        .iter()
                        .position(|(_, lo, hi)| since_touch >= *lo && since_touch < *hi)
                        .unwrap_or(0);
                let (speed_part, age_part) = bins.split_at_mut(BINS.len());
                let aged = &mut age_part[age_bin - BINS.len()];
                let m = &mut speed_part[bin];
                m.frames += 1;
                aged.frames += 1;
                let e = sub(shown, pen);
                let axis = if len(around) > 0.02 {
                    (around.0 / len(around), around.1 / len(around))
                } else {
                    (1., 0.)
                };
                let along = dot(e, axis);
                let side = dot(e, (-axis.1, axis.0));
                m.over.push(along.max(0.));
                m.lag.push((-along).max(0.));
                m.cross.push(side.abs());
                m.lead.push(lead);
                aged.over.push(along.max(0.));
                aged.lag.push((-along).max(0.));
                aged.cross.push(side.abs());
                aged.lead.push(lead);
                if let Some((old_shown, old_pen, old_e)) = previous {
                    if let Some(oldest) = older {
                        let d = (e.0 - 2. * old_e.0 + oldest.0, e.1 - 2. * old_e.1 + oldest.1);
                        m.flicker.push(len(d));
                        m.side_flicker.push(dot(d, (-axis.1, axis.0)).abs());
                    }
                    older = Some(old_e);
                    let travel = sub(pen, old_pen);
                    if len(travel) > 0.1 {
                        let dir = (travel.0 / len(travel), travel.1 / len(travel));
                        m.back.push((-dot(sub(shown, old_shown), dir)).max(0.));
                    }
                }
                previous = Some((shown, pen, e));
            } else {
                previous = None;
                older = None;
            }
            frame += period;
        }
        tip.end(end);
        let _ = contact.file;
    }
    bins
}

fn report(name: &str, bins: &[Bin]) -> serde_json::Value {
    println!(
        "\n{name}\n  {:>8} {:>7} {:>6} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}",
        "mm/s",
        "Bilder",
        "Lead",
        "Rück p50",
        "Rück p95",
        "Over p95",
        "Over p99",
        "Flck p95",
        "Rücks p95"
    );
    let mut rows = vec![];
    let mut all = Bin::default();
    for (label, m) in AGES.iter().map(|a| a.0).zip(&bins[BINS.len()..]) {
        println!(
            "  seit Aufsetzen {:>8} {:>7} Lead {:>5.1} Rück {:>5.2}/{:>5.2} Over {:>5.2}/{:>5.2} quer95 {:>5.2}",
            label,
            m.frames,
            value(&stats(&m.lead), "mean"),
            value(&stats(&m.lag), "p50"),
            value(&stats(&m.lag), "p95"),
            value(&stats(&m.over), "p95"),
            value(&stats(&m.over), "p99"),
            value(&stats(&m.cross), "p95"),
        );
    }
    for ((label, _, _), m) in BINS.iter().zip(bins) {
        all.over.extend(&m.over);
        all.lag.extend(&m.lag);
        all.cross.extend(&m.cross);
        all.flicker.extend(&m.flicker);
        all.side_flicker.extend(&m.side_flicker);
        all.back.extend(&m.back);
        all.lead.extend(&m.lead);
        all.frames += m.frames;
        rows.push(line(label, m));
    }
    rows.push(line("alle", &all));
    json!(rows)
}

fn line(label: &str, m: &Bin) -> serde_json::Value {
    let (over, lag, cross, flicker, side, back, lead) = (
        stats(&m.over),
        stats(&m.lag),
        stats(&m.cross),
        stats(&m.flicker),
        stats(&m.side_flicker),
        stats(&m.back),
        stats(&m.lead),
    );
    println!(
        "  {:>8} {:>7} {:>6.1} {:>10.2} {:>10.2} {:>10.2} {:>10.2} {:>10.2} {:>10.2}   quer95 {:>5.2} qFlck95 {:>5.2}",
        label,
        m.frames,
        value(&lead, "mean"),
        value(&lag, "p50"),
        value(&lag, "p95"),
        value(&over, "p95"),
        value(&over, "p99"),
        value(&flicker, "p95"),
        value(&back, "p95"),
        value(&cross, "p95"),
        value(&side, "p95"),
    );
    json!({"speed_mm_s": label, "frames": m.frames, "lead_ms": lead, "lag_mm": lag, "overshoot_mm": over, "cross_mm": cross, "flicker_mm": flicker, "side_flicker_mm": side, "retraction_mm": back})
}

/// Causal features and later ground truth per grid point for offline training.
/// Only Rust computes features. The ground truth lies on the predictor's regular time axis.
#[cfg(feature = "ink-calibration")]
fn dump(
    contacts: &[Contact],
    path: &str,
    tuning: kritzel_core::predict::Tuning,
) -> Result<(), Box<dyn std::error::Error>> {
    use kritzel_core::predict::INPUT;
    use std::io::Write;
    const HZ: [f64; 6] = [10., 20., 30., 40., 60., 80.];
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut predictor = PenPredictor::for_export(1.);
    predictor.set_tuning(tuning);
    let mut clock = PenPredictor::for_export(1.);
    let mut rows = 0usize;
    for (index, contact) in contacts.iter().enumerate() {
        let s = &contact.samples;
        clock.begin_stroke();
        let times: Vec<f64> = s
            .iter()
            .enumerate()
            .map(|(i, sample)| {
                clock.push_sample(
                    if i == 0 { 0. } else { sample.dt_scan },
                    sample.p.0,
                    sample.p.1,
                    sample.pressure,
                );
                clock.sample_time_ms()
            })
            .collect();
        clock.cancel();
        let duration = times[times.len() - 1];
        let end = s[s.len() - 1].p;
        for &(dt, p) in &contact.hover {
            predictor.push_hover(dt, p.0, p.1);
        }
        predictor.begin_stroke_at(s[0].arrival);
        let mut seen = f64::NEG_INFINITY;
        for (i, sample) in s.iter().enumerate() {
            predictor.push_sample(
                if i == 0 { 0. } else { sample.dt_scan },
                sample.p.0,
                sample.p.1,
                sample.pressure,
            );
            let Some((features, state)) = predictor.calibration_grid() else {
                continue;
            };
            let grid = state[4];
            if grid <= seen {
                continue;
            }
            seen = grid;
            let [scale, c, sn, speed, at, ox, oy] = state;
            let origin = (ox, oy);
            let mut row: Vec<f32> = features.to_vec();
            row.extend([
                scale as f32,
                c as f32,
                sn as f32,
                speed as f32,
                at as f32,
                (duration - at) as f32,
                index as f32,
                sample.pressure as f32,
            ]);
            for h in HZ {
                let target = at + h;
                let p = if target >= duration {
                    end
                } else {
                    let j = times.partition_point(|v| *v <= target).max(1);
                    let f = (target - times[j - 1]) / (times[j] - times[j - 1]).max(1e-6);
                    (
                        s[j - 1].p.0 + (s[j].p.0 - s[j - 1].p.0) * f,
                        s[j - 1].p.1 + (s[j].p.1 - s[j - 1].p.1) * f,
                    )
                };
                let d = sub(p, origin);
                row.push((d.0 * c + d.1 * sn) as f32);
                row.push((-d.0 * sn + d.1 * c) as f32);
            }
            for v in row {
                out.write_all(&v.to_le_bytes())?;
            }
            rows += 1;
        }
        predictor.end_stroke_at(s[s.len() - 1].arrival);
    }
    out.flush()?;
    println!("{rows} Zeilen, {} f32 je Zeile", INPUT + 20);
    Ok(())
}

/// Reference values for the tests: real strokes, features and output of the shipped model.
#[cfg(feature = "ink-calibration")]
fn golden(input: &str, output: &str) -> Result<(), Box<dyn std::error::Error>> {
    let fixture: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(input)?)?;
    let mut predictor = PenPredictor::new(1.);
    let mut expected = vec![];
    for (sid, stroke) in fixture["strokes"]
        .as_array()
        .ok_or("strokes")?
        .iter()
        .enumerate()
    {
        let stroke = stroke.as_array().ok_or("stroke")?;
        predictor.begin_stroke();
        for (i, point) in stroke.iter().enumerate() {
            let a = point.as_array().ok_or("point")?;
            let v = |k: usize| a[k].as_f64().unwrap_or(0.);
            predictor.push_sample(7.5, v(0), v(1), v(2));
            let Some((features, state)) = predictor.calibration_grid() else {
                continue;
            };
            if i % 13 != 0 && i != stroke.len() - 1 {
                continue;
            }
            let Some(d40) = predictor.displacement(40.) else {
                continue;
            };
            let d60 = predictor.displacement(60.).unwrap_or((0., 0.));
            if d40 == (0., 0.) {
                continue;
            }
            expected.push(json!({
                "stroke": sid,
                "point": i,
                "features": features.to_vec(),
                "state": [state[0], state[1], state[2], state[3]],
                "horizons": [
                    {"horizon_ms": 40, "dx": d40.0, "dy": d40.1},
                    {"horizon_ms": 60, "dx": d60.0, "dy": d60.1},
                ],
            }));
        }
        predictor.end_stroke();
    }
    std::fs::write(
        output,
        serde_json::to_string(&json!({
            "source": fixture["source"],
            "strokes": fixture["strokes"],
            "expected": expected,
        }))?,
    )?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = Options {
        hz: 60.,
        latency: 26.,
        guard: 1.5,
        jitter_input: false,
        timing: Timing::AtDeadline,
        transport: 0.,
        draw: 1.5,
        callback: 2.,
        assume: None,
        believed_guard: None,
    };
    let mut files = vec![];
    let mut output = None;
    let mut cap = 40.;
    let mut tuning = kritzel_core::predict::Tuning::default();
    let mut quick = false;
    let mut dump_to: Option<String> = None;
    let mut model: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--hz" => options.hz = args.next().ok_or("--hz")?.parse()?,
            "--latency" => options.latency = args.next().ok_or("--latency")?.parse()?,
            "--guard" => options.guard = args.next().ok_or("--guard")?.parse()?,
            "--cap" => cap = args.next().ok_or("--cap")?.parse()?,
            "--arrival-clock" => options.jitter_input = true,
            "--on-arrival" => options.timing = Timing::OnArrivalPhase,
            "--on-arrival-fixed" => options.timing = Timing::OnArrivalFixed,
            "--frame-callback" => options.timing = Timing::FrameCallback,
            "--transport" => options.transport = args.next().ok_or("--transport")?.parse()?,
            "--draw" => options.draw = args.next().ok_or("--draw")?.parse()?,
            "--callback" => options.callback = args.next().ok_or("--callback")?.parse()?,
            "--assume" => options.assume = Some(args.next().ok_or("--assume")?.parse()?),
            "--believed-guard" => {
                options.believed_guard = Some(args.next().ok_or("--believed-guard")?.parse()?)
            }
            "--json" => output = Some(args.next().ok_or("--json")?),
            "--quick" => quick = true,
            #[cfg(feature = "ink-calibration")]
            "--golden" => {
                let input = args.next().ok_or("--golden Eingabe")?;
                let target = args.next().ok_or("--golden Ausgabe")?;
                return golden(&input, &target);
            }
            "--dump" => dump_to = Some(args.next().ok_or("--dump")?),
            "--model" => model = Some(args.next().ok_or("--model")?),
            "--set" => {
                let text = args.next().ok_or("--set")?;
                let (k, v) = text.split_once('=').ok_or("--set name=value")?;
                let mut pair = v.split(',').map(|x| x.parse::<f64>());
                let a = pair.next().ok_or("--set")??;
                let b = pair.next().transpose()?.unwrap_or(a);
                match k {
                    "tempo_tau" => tuning.tempo_tau_ms = a,
                    "fast" => tuning.fast_mm_s = (a, b),
                    "fast_lag" => tuning.fast_lag_ms = a,
                    "nib" => tuning.nib_mm = a,
                    "start" => tuning.start_ms = (a, b),
                    "fade" => tuning.fade_ms = (a, b),
                    "regular" => tuning.regular_clock = a > 0.,
                    "doubt" => tuning.doubt = a,
                    "hover" => tuning.ignore_hover = a <= 0.,
                    _ => return Err(format!("unbekannter Parameter {k}").into()),
                }
            }
            _ => files.push(arg),
        }
    }
    let mut contacts = vec![];
    let mut clock = 0.;
    for (i, file) in files.iter().enumerate() {
        let (mut found, end) = read(file, i, clock)?;
        contacts.append(&mut found);
        clock = end + 6_000.;
    }
    println!(
        "{} Kontakte, {} Punkte; {} Hz, {} ms bis Licht, Eingabeuhr {}",
        contacts.len(),
        contacts.iter().map(|c| c.samples.len()).sum::<usize>(),
        options.hz,
        options.latency,
        if options.jitter_input {
            "Ankunft"
        } else {
            "Scan"
        }
    );
    #[cfg(feature = "ink-calibration")]
    if let Some(path) = &dump_to {
        return dump(&contacts, path, tuning);
    }
    let _ = &dump_to;
    let make = || -> Result<Current, Box<dyn std::error::Error>> {
        let mut predictor = match &model {
            Some(path) => PenPredictor::from_model_bytes(1., &std::fs::read(path)?)?,
            None => PenPredictor::new(1.),
        };
        predictor.set_tuning(tuning);
        Ok(Current {
            predictor,
            frame: 0,
        })
    };
    if quick {
        let tuned = run(&contacts, &mut make()?, &options);
        report("Versuch", &tuned);
        return Ok(());
    }
    let none = run(&contacts, &mut None_, &options);
    let a = report("Ohne Vorhersage", &none);
    let old = run(
        &contacts,
        &mut Baseline {
            predictor: baseline::PenPredictor::new(1.),
            cap,
        },
        &options,
    );
    let b = report(&format!("Stand 06.11. (Obergrenze {cap} ms)"), &old);
    let new = run(&contacts, &mut make()?, &options);
    let c = report("Aktueller Kern", &new);
    let middle = run(
        &contacts,
        &mut Morning {
            predictor: morning::PenPredictor::new(1.),
        },
        &options,
    );
    let d = report("Stand 07.11. früh", &middle);
    if let Some(path) = output {
        std::fs::write(
            path,
            serde_json::to_string_pretty(&json!({
                "hz": options.hz,
                "latency_ms": options.latency,
                "guard_ms": options.guard,
                "input_clock": if options.jitter_input { "arrival" } else { "scan" },
                "files": files,
                "contacts": contacts.len(),
                "none": a,
                "baseline_20261106": b,
                "morning_20261107": d,
                "current": c,
            }))?,
        )?;
    }
    Ok(())
}
