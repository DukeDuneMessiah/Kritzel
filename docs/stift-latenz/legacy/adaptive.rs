#![allow(dead_code)]
//! Adaptive temporary pen trail. Platform-independent: the same path on Linux, Windows and WASM.
//!
//! The trained model provides one candidate, not an unbounded extension. A second
//! candidate follows the local motion. Real points that arrive later evaluate both causally.
//! Braking, curvature, short contacts and past errors limit the horizon. No prediction
//! is taken into document data. Input times are intervals of real samples, not frame times.

use super::model::{PenPredictor, MAX_AHEAD_MS};
use std::collections::VecDeque;

const STEP: f64 = 7.5;
const HORIZONS: [f64; 6] = [10., 20., 30., 40., 60., 80.];
type Point = (f64, f64);

fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: Point, s: f64) -> Point {
    (a.0 * s, a.1 * s)
}
fn norm(a: Point) -> f64 {
    a.0.hypot(a.1)
}
fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    p: Point,
}

#[derive(Clone, Copy, Default)]
struct Quality {
    model: f64,
    local: f64,
    over: f64,
    count: u32,
}

struct Forecast {
    from: Sample,
    model: [Point; 6],
    local: [Point; 6],
    next: usize,
    region: usize,
}

/// Result of the temporary stroke end, relative to the last real sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct Prediction {
    pub dx: f64,
    pub dy: f64,
    pub horizon_ms: f64,
}

/// Keep the session state, `begin_stroke` per contact. All distances internally in millimeters.
pub struct AdaptivePredictor {
    model: PenPredictor,
    mm_per_unit: f64,
    samples: VecDeque<Sample>,
    pending: VecDeque<Forecast>,
    quality: [[Quality; 6]; 3],
    grid: Sample,
    next_grid: f64,
    short_context: f64,
    path_length: f64,
    active: bool,
    /// The horizon may drop immediately, but only rises again with new movement.
    reach: f64,
}

impl AdaptivePredictor {
    pub fn new(mm_per_unit: f64) -> Self {
        let scale = if mm_per_unit.is_finite() && mm_per_unit > 0. {
            mm_per_unit
        } else {
            1.
        };
        Self {
            model: PenPredictor::new(1.),
            mm_per_unit: scale,
            samples: VecDeque::with_capacity(9),
            pending: VecDeque::with_capacity(16),
            quality: [[Quality::default(); 6]; 3],
            grid: Sample { t: 0., p: (0., 0.) },
            next_grid: STEP,
            short_context: 0.,
            path_length: 0.,
            active: false,
            reach: 0.,
        }
    }

    pub fn set_mm_per_unit(&mut self, scale: f64) {
        if scale.is_finite() && scale > 0. {
            self.mm_per_unit = scale;
        }
    }

    pub fn begin_stroke(&mut self) {
        self.end_stroke();
        self.samples.clear();
        self.pending.clear();
        self.model.begin_stroke();
        self.next_grid = STEP;
        self.path_length = 0.;
        self.reach = 0.;
        self.active = true;
    }

    /// The end of contact also learns from short strokes that never had an 80 ms future.
    /// Unconfirmed future is discarded, never linked to the next contact.
    pub fn end_stroke(&mut self) {
        if let Some(last) = self.samples.back().filter(|_| self.active) {
            let short = if last.t < 180. && self.path_length < 18. {
                1.
            } else {
                0.
            };
            self.short_context += 0.35 * (short - self.short_context);
        }
        self.active = false;
        self.pending.clear();
        self.reach = 0.;
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.samples.clear();
        self.pending.clear();
        self.reach = 0.;
    }

    /// Irregular samples are resampled causally for the learned 133 Hz model.
    /// A large gap ends the history; it is not a suddenly very fast movement.
    pub fn push(&mut self, dt_ms: f64, x: f64, y: f64) {
        let p = (x * self.mm_per_unit, y * self.mm_per_unit);
        if !x.is_finite() || !y.is_finite() || !p.0.is_finite() || !p.1.is_finite() {
            return;
        }
        if !self.active {
            self.begin_stroke();
        }
        let Some(prev) = self.samples.back().copied() else {
            self.grid = Sample { t: 0., p };
            self.samples.push_back(self.grid);
            self.model.push(0., p.0, p.1);
            return;
        };
        if !dt_ms.is_finite() || dt_ms <= 0. {
            return;
        }
        if dt_ms > 45. {
            self.cancel();
            self.begin_stroke();
            self.push(0., x, y);
            return;
        }
        let now = Sample {
            t: prev.t + dt_ms,
            p,
        };
        self.assess(prev, now);
        self.path_length += norm(sub(p, prev.p));
        while self.next_grid <= now.t + 1e-8 {
            let f = ((self.next_grid - prev.t) / dt_ms).clamp(0., 1.);
            self.grid = Sample {
                t: self.next_grid,
                p: add(prev.p, mul(sub(p, prev.p), f)),
            };
            self.model.push(STEP, self.grid.p.0, self.grid.p.1);
            self.next_grid += STEP;
        }
        self.samples.push_back(now);
        if self.samples.len() > 8 {
            self.samples.pop_front();
        }
        let (v, turn, brake) = self.motion();
        let speed = norm(v);
        let startup = 8. + now.t * (0.8 - 0.45 * self.short_context);
        let curve = if turn.abs() > 1e-6 {
            std::f64::consts::FRAC_PI_2 / turn.abs()
        } else {
            MAX_AHEAD_MS
        };
        let target = startup.min(curve).min(MAX_AHEAD_MS) * brake;
        self.reach = if target < self.reach {
            self.reach + 0.3 * (target - self.reach)
        } else {
            target.min(self.reach + dt_ms * 1.5)
        };
        if speed < 0.003 || brake < 0.05 {
            self.reach = 0.;
        }
        let mut model = [(0., 0.); 6];
        let mut local = model;
        for (i, h) in HORIZONS.iter().enumerate() {
            (model[i], local[i]) = self.candidates(*h);
        }
        self.pending.push_back(Forecast {
            from: now,
            model,
            local,
            next: 0,
            region: region(speed),
        });
        // Even high input rates must not let the hot path grow without bound.
        if self.pending.len() > 128 {
            self.pending.pop_front();
        }
    }

    fn assess(&mut self, prev: Sample, now: Sample) {
        for f in &mut self.pending {
            while f.next < HORIZONS.len() && f.from.t + HORIZONS[f.next] <= now.t {
                let h = f.next;
                let time = f.from.t + HORIZONS[h];
                if time >= prev.t {
                    let fraction = (time - prev.t) / (now.t - prev.t);
                    let truth = sub(add(prev.p, mul(sub(now.p, prev.p), fraction)), f.from.p);
                    let err_model = norm(sub(f.model[h], truth));
                    let err_local = norm(sub(f.local[h], truth));
                    let over = (norm(f.model[h]) - norm(truth)).max(0.);
                    let q = &mut self.quality[f.region][h];
                    let rate = if q.count < 8 {
                        1. / (q.count + 1) as f64
                    } else {
                        0.06
                    };
                    q.model += rate * (err_model - q.model);
                    q.local += rate * (err_local - q.local);
                    q.over += rate * (over - q.over);
                    q.count = q.count.saturating_add(1);
                }
                f.next += 1;
            }
        }
        while self
            .pending
            .front()
            .is_some_and(|f| f.next == HORIZONS.len())
        {
            self.pending.pop_front();
        }
    }

    /// Velocity in mm/ms, local angular velocity and an immediate brake/turn gate.
    fn motion(&self) -> (Point, f64, f64) {
        let n = self.samples.len();
        if n < 3 {
            return ((0., 0.), 0., 0.);
        }
        let (a, b, c) = (
            self.samples[n - 3],
            self.samples[n - 2],
            self.samples[n - 1],
        );
        let u = mul(sub(b.p, a.p), 1. / (b.t - a.t));
        let v = mul(sub(c.p, b.p), 1. / (c.t - b.t));
        let (su, sv) = (norm(u), norm(v));
        if su < 1e-7 || sv < 0.003 {
            return (v, 0., 0.);
        }
        let cosine = (dot(u, v) / (su * sv)).clamp(-1., 1.);
        let immediate_brake =
            ((sv / su - 0.2) / 0.4).clamp(0., 1.) * ((cosine - 0.25) / 0.5).clamp(0., 1.);
        // Do not interpret every digitizer step as acceleration: direction/speed from two
        // consecutive short windows; stops and real turns stay immediate.
        let span = (n - 1).min(3);
        let older = self.samples[n - 1 - span];
        let mut velocity = mul(sub(c.p, older.p), 1. / (c.t - older.t));
        let smoothed_speed = norm(velocity);
        if smoothed_speed > sv {
            velocity = mul(velocity, sv / smoothed_speed);
        }
        let turn = if n >= 5 {
            let old = self.samples[n - 5];
            let before = mul(sub(a.p, old.p), 1. / (a.t - old.t));
            let after = mul(sub(c.p, a.p), 1. / (c.t - a.t));
            (before.0 * after.1 - before.1 * after.0).atan2(dot(before, after))
                / ((c.t - old.t) * 0.5)
        } else {
            0.
        };
        (velocity, turn, immediate_brake)
    }

    fn candidates(&self, ahead: f64) -> (Point, Point) {
        let Some(now) = self.samples.back() else {
            return ((0., 0.), (0., 0.));
        };
        let (v, turn, _) = self.motion();
        let angle = (turn * ahead).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        let local = if angle.abs() < 1e-5 {
            mul(v, ahead)
        } else {
            let (s, c) = (angle.sin(), angle.cos());
            let w = angle / ahead.max(1e-6);
            (
                (v.0 * s + v.1 * (c - 1.)) / w,
                (v.0 * (1. - c) + v.1 * s) / w,
            )
        };
        let model = self
            .model
            .displacement((ahead + now.t - self.grid.t).min(MAX_AHEAD_MS))
            .map(|d| sub(add(self.grid.p, d), now.p))
            .unwrap_or(local);
        (model, local)
    }

    /// Variable prediction up to the requested upper limit. The return value reveals the time actually used.
    pub fn prediction(&self, wanted_ms: f64) -> Prediction {
        let ahead = self.horizon_limit(wanted_ms);
        self.prediction_at(ahead)
    }

    fn prediction_at(&self, ahead: f64) -> Prediction {
        if ahead <= 0. {
            return Prediction::default();
        }
        let (model, local) = self.candidates(ahead);
        let (v, _, _) = self.motion();
        let speed = norm(v);
        let q = self.quality_at(speed, ahead);
        let learned_weight = (1. / (1. + (q.model / (q.local + 1e-6)).powi(4))).clamp(0.05, 0.95);
        let maturity = (q.count as f64 / 12.).clamp(0., 1.);
        let weight = 0.8 + maturity * (learned_weight - 0.8);
        let mut d = add(mul(model, weight), mul(local, 1. - weight));
        // With a slow pen the model must not run on for centimeters from old history.
        // Limit in the direction of movement: discard backward-pointing candidates completely.
        if dot(d, v) <= 0. {
            d = local;
        }
        let cap = speed * ahead * 1.1;
        let length = norm(d);
        if length > cap && length > 0. {
            d = mul(d, cap / length);
        }
        Prediction {
            dx: d.0 / self.mm_per_unit,
            dy: d.1 / self.mm_per_unit,
            horizon_ms: ahead,
        }
    }

    pub fn horizon_limit(&self, wanted_ms: f64) -> f64 {
        if !self.active || !wanted_ms.is_finite() || self.samples.len() < 4 {
            return 0.;
        }
        let wanted = wanted_ms.clamp(0., MAX_AHEAD_MS).min(self.reach);
        let (v, _, _) = self.motion();
        let speed = norm(v);
        let q = self.quality_at(speed, wanted);
        // Separate confidence assessment: large measured model errors shorten the horizon.
        let budget = 0.8 + 0.3 * speed * wanted;
        let risk = q.model.min(q.local) + 0.5 * q.over;
        let maturity = (q.count as f64 / 12.).clamp(0., 1.);
        let confidence = 1. + maturity * ((budget / risk.max(budget)).sqrt() - 1.);
        wanted * confidence
    }

    fn quality_at(&self, speed: f64, ahead: f64) -> Quality {
        fn mix(a: Quality, b: Quality, f: f64) -> Quality {
            Quality {
                model: a.model + (b.model - a.model) * f,
                local: a.local + (b.local - a.local) * f,
                over: a.over + (b.over - a.over) * f,
                count: ((a.count as f64) * (1. - f) + b.count as f64 * f) as u32,
            }
        }
        let centers = [0.025, 0.15, 0.6];
        let hi = centers.iter().position(|v| *v >= speed).unwrap_or(2);
        let lo = hi.saturating_sub(1);
        let f = if lo == hi {
            0.
        } else {
            ((speed - centers[lo]) / (centers[hi] - centers[lo])).clamp(0., 1.)
        };
        let hhi = HORIZONS.iter().position(|v| *v >= ahead).unwrap_or(5);
        let hlo = hhi.saturating_sub(1);
        let hf = if hlo == hhi {
            0.
        } else {
            ((ahead - HORIZONS[hlo]) / (HORIZONS[hhi] - HORIZONS[hlo])).clamp(0., 1.)
        };
        mix(
            mix(self.quality[lo][hlo], self.quality[hi][hlo], f),
            mix(self.quality[lo][hhi], self.quality[hi][hhi], f),
            hf,
        )
    }

    /// Without new samples, withdraw the speculative tip; no invented movement at standstill.
    /// `age_ms` is the age since the last received sample, not a measured display delay.
    pub fn horizon_limit_at(&self, wanted_ms: f64, age_ms: f64) -> f64 {
        if !age_ms.is_finite() || age_ms < 0. {
            return 0.;
        }
        let freshness = ((45. - age_ms) / 30.).clamp(0., 1.);
        self.horizon_limit(wanted_ms) * freshness
    }

    pub fn displacement(&self, ahead_ms: f64) -> Option<Point> {
        if !self.active || !ahead_ms.is_finite() || self.samples.len() < 4 {
            return None;
        }
        let p = self.prediction_at(ahead_ms.clamp(0., MAX_AHEAD_MS).min(self.reach));
        Some((p.dx, p.dy))
    }
}

fn region(speed: f64) -> usize {
    if speed < 0.06 {
        0
    } else if speed < 0.25 {
        1
    } else {
        2
    }
}
