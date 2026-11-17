//! Compares the real old/new Rust prediction, also on short contacts and stroke ends.
//! cargo run --release -p kritzel-core --example adaptive_replay -- 70 file.log [more.log]
//! At the stroke end, the last contact point counts as a resting continuation (stress case, not a measurement of the future).

#[path = "../../docs/stift-latenz/legacy/model.rs"]
mod model;
use kritzel_core::predict::PenPredictor as AdaptivePredictor;
use model::PenPredictor;
use serde_json::json;
use std::time::Instant;

type Point = (f64, f64);
#[derive(Default)]
struct Contact {
    start_ms: f64,
    end_ms: f64,
    samples: Vec<(f64, f64, f64)>,
}
fn length(a: Point) -> f64 {
    a.0.hypot(a.1)
}
fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}
fn read(path: &str, session_start_ms: f64) -> Result<Vec<Contact>, Box<dyn std::error::Error>> {
    let mut strokes = Vec::new();
    let mut stroke = Contact::default();
    let mut previous = None;
    let mut first = None;
    for line in std::fs::read_to_string(path)?.lines() {
        let p: Vec<_> = line.split_whitespace().collect();
        if p.len() < 6 || p[0] != "HID" || p[3] != "20" {
            continue;
        }
        let bytes = (0..p[5].len() / 2)
            .map(|i| u8::from_str_radix(&p[5][i * 2..i * 2 + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        if bytes.len() < 22 {
            return Err("HID-Report ist zu kurz".into());
        }
        let get = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let (x, y, pressure, tick) = (get(2), get(4), get(6), get(20));
        let host_time = p[1].parse::<f64>()?;
        let time_ms = session_start_ms + (host_time - *first.get_or_insert(host_time)).max(0.);
        let gap = previous.is_some_and(|t: u16| !(74..=76).contains(&tick.wrapping_sub(t)));
        previous = Some(tick);
        if (gap || pressure == 0) && !stroke.samples.is_empty() {
            strokes.push(std::mem::take(&mut stroke));
        }
        if pressure > 0 {
            if stroke.samples.is_empty() {
                stroke.start_ms = time_ms;
            }
            stroke.end_ms = time_ms;
            stroke
                .samples
                .push((x as f64 / 97., y as f64 / 97., pressure as f64 / 4095.));
        }
    }
    if !stroke.samples.is_empty() {
        strokes.push(stroke);
    }
    Ok(strokes)
}
fn distribution(values: &[f64]) -> serde_json::Value {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return json!({"n":0});
    }
    let pct = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    json!({"n":v.len(),"mean":v.iter().sum::<f64>()/v.len() as f64,"p95":pct(0.95),"p99":pct(0.99),"max":v[v.len()-1]})
}
#[derive(Default)]
struct Metrics {
    error: Vec<f64>,
    over: Vec<f64>,
    jerk: Vec<f64>,
    short_over: Vec<f64>,
    end_over: Vec<f64>,
    horizon: Vec<f64>,
    push_us: Vec<f64>,
    interior_error: Vec<f64>,
    interior_lag: Vec<f64>,
    interior_over: Vec<f64>,
}
impl Metrics {
    fn json(&self) -> serde_json::Value {
        json!({"error_mm":distribution(&self.error),"overshoot_mm":distribution(&self.over),"tail_second_difference_mm":distribution(&self.jerk),"short_contact_overshoot_mm":distribution(&self.short_over),"end_stress_overshoot_mm":distribution(&self.end_over),"horizon_ms":distribution(&self.horizon),"push_us":distribution(&self.push_us),"interior_error_mm":distribution(&self.interior_error),"interior_lag_mm":distribution(&self.interior_lag),"interior_overshoot_mm":distribution(&self.interior_over)})
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let h = args.next().ok_or("Horizont fehlt")?.parse::<f64>()?;
    if !h.is_finite() || !(0. ..=80.).contains(&h) {
        return Err("Horizont muss 0 bis 80 ms sein".into());
    }
    let mut strokes: Vec<Contact> = Vec::new();
    let mut sources = Vec::new();
    for p in args {
        let start_ms = strokes.last().map_or(0., |s| s.end_ms + 6_000.);
        strokes.extend(read(&p, start_ms)?);
        sources.push(p);
    }
    if strokes.is_empty() {
        return Err("Keine Kontakte in den Eingabedaten".into());
    }
    let mut raw = PenPredictor::new(1.);
    let mut adaptive = match std::env::var_os("INK_REPLAY_MODEL") {
        Some(path) => AdaptivePredictor::from_model_bytes(1., &std::fs::read(path)?)?,
        None => AdaptivePredictor::new(1.),
    };
    let frozen = std::env::var_os("INK_REPLAY_FROZEN").is_some();
    let fixed = std::env::var_os("INK_REPLAY_FIXED_HORIZON").is_some();
    let _ = frozen;
    let mut metrics = [Metrics::default(), Metrics::default()];
    for contact in &strokes {
        let stroke = &contact.samples;
        raw.begin_stroke();
        adaptive.begin_stroke_at(contact.start_ms);
        let mut history = [Vec::<Point>::new(), Vec::new()];
        for (i, &(x, y, pressure)) in stroke.iter().enumerate() {
            let start = Instant::now();
            raw.push(7.5, x, y);
            metrics[0].push_us.push(start.elapsed().as_secs_f64() * 1e6);
            let start = Instant::now();
            adaptive.push_sample(7.5, x, y, pressure);
            metrics[1].push_us.push(start.elapsed().as_secs_f64() * 1e6);
            let old = raw.displacement(h).unwrap_or((0., 0.));
            let mut new = adaptive.prediction(h);
            if fixed {
                let d = adaptive.displacement(h).unwrap_or((0., 0.));
                new = kritzel_core::predict::Prediction {
                    dx: d.0,
                    dy: d.1,
                    horizon_ms: h,
                };
            }
            let future = (i as f64 + h / 7.5).min((stroke.len() - 1) as f64);
            let a = future.floor() as usize;
            let b = (a + 1).min(stroke.len() - 1);
            let f = future - a as f64;
            let truth = (
                stroke[a].0 * (1. - f) + stroke[b].0 * f,
                stroke[a].1 * (1. - f) + stroke[b].1 * f,
            );
            let target = sub(truth, (x, y));
            for (kind, (d, reach)) in [(old, h), ((new.dx, new.dy), new.horizon_ms)]
                .into_iter()
                .enumerate()
            {
                let m = &mut metrics[kind];
                let e = sub(d, target);
                let n = length(target);
                let over = if n < 0.05 {
                    length(d)
                } else {
                    ((e.0 * target.0 + e.1 * target.1) / n).max(0.)
                };
                m.error.push(length(e));
                m.over.push(over);
                m.horizon.push(reach);
                // Same physical target time for both methods. Without artificially clamped end points.
                if i >= 3 && i as f64 + h / 7.5 <= (stroke.len() - 1) as f64 {
                    m.interior_error.push(length(e));
                    m.interior_over.push(over);
                    if n >= 0.05 {
                        m.interior_lag
                            .push((-(e.0 * target.0 + e.1 * target.1) / n).max(0.));
                    }
                }
                if stroke.len() <= 30 {
                    m.short_over.push(over);
                }
                if i as f64 + h / 7.5 >= (stroke.len() - 1) as f64 {
                    m.end_over.push(over);
                }
                let hist = &mut history[kind];
                if hist.len() >= 2 {
                    let (a, b) = (hist[hist.len() - 1], hist[hist.len() - 2]);
                    m.jerk
                        .push(length((d.0 - 2. * a.0 + b.0, d.1 - 2. * a.1 + b.1)));
                }
                hist.push(d);
            }
        }
        adaptive.end_stroke_at(contact.end_ms);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"horizon_cap_ms":h,"new_model_learning":!frozen,"new_model_fixed_horizon":fixed,"sources":sources,"contacts_or_gap_segments":strokes.len(),"short_contacts_le30":strokes.iter().filter(|s|s.samples.len()<=30).count(),"scope":"Positionsreplay mit Host-Zeit zwischen Kontakten und 7,5 ms pro zusammenhängendem Scan. Zukunft nach Kontaktende auf letzten Punkt geklemmt: End-Stressfall, keine physische Latenz.","old":metrics[0].json(),"adaptive":metrics[1].json()})
        )?
    );
    Ok(())
}
