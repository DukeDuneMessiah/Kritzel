#![allow(dead_code)]
//! Comparison method (physics): Kalman filter with a trajectory model, self-assessment and speed gate. No longer used in
//! the app (see `predict`); kept as a cross-check on the test bench `examples/predict_lab.rs`.
//!
//! Adaptive pen tip prediction.
//!
//! Building blocks (developed and measured offline on recordings from `docs/stift-latenz`):
//! - Kalman filter with acceleration per axis; process noise grows with speed
//!   (slow: calm velocity, no flicker).
//! - Trajectory model instead of a parabola: speed changes linearly and stays ≥ 0 (braking ends at a stop, no
//!   swinging back), the direction turns with the estimated turn rate, acceleration only half taken over.
//! - Speed gate: no prediction below about 10 mm/s, gently increasing up to 40 mm/s.
//! - Cap from the raw data: never further than 2× what the last measured velocity gives.
//! - Self-assessment: the filter compares its own 15 ms predictions with what is measured later; if it hits
//!   badly (change of direction, zigzag), the prediction time shrinks immediately and grows back slowly.
//!
//! No platform API, runs on all UIs. The parameters were chosen on recordings from a single
//! laptop.

// Explicit row/column indices here correspond to the Kalman matrix equations.
#![allow(clippy::needless_range_loop)]
use std::collections::VecDeque;

/// Time step in which the noise was measured (Wacom scan, 133/s).
const STEP_MS: f64 = 7.5;
/// Prediction only starts after this many points.
const MIN_POINTS: u32 = 4;
/// Time of the self-assessment.
const SELF_CHECK_MS: f64 = 15.0;

/// Tunable parameters of the predictor. The defaults come from optimization with
/// `examples/predict_lab.rs` on recordings (not on the test data).
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Process noise on the jerk (fast / slow), mm²/step⁵.
    pub q_fast: f64,
    pub q_slow: f64,
    /// Measurement noise of the position, mm².
    pub r: f64,
    /// Speed range (mm/s) for the process noise transition and the speed gate.
    pub q_v: (f64, f64),
    pub gate_v: (f64, f64),
    /// Longest prediction (ms) at full confidence.
    pub h_max: f64,
    /// Target error (mm) of the 15 ms self-assessment; above it the prediction shrinks.
    pub tolerance: f64,
    /// Share of the estimated acceleration in the direction of travel when accelerating.
    pub accel_gain: f64,
    /// Factor on the raw velocity as an upper limit.
    pub raw_cap: f64,
    /// How fast confidence returns (0–1 per point).
    pub trust_rise: f64,
    /// Lower bound of confidence.
    pub trust_min: f64,
    /// Smoothing of the self-assessment (0–1, higher = slower).
    pub err_smooth: f64,
    /// Upper limit of the total direction turn (rad) over the prediction.
    pub max_turn: f64,
    /// How fast confidence drops (0–1 per point, 1 = immediately).
    pub trust_fall: f64,
    /// Smoothing (0–1, higher = slower) of acceleration in the direction of travel and turn rate.
    pub at_smooth: f64,
    pub om_smooth: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            q_fast: 1.0,
            q_slow: 0.05,
            r: 0.3,
            q_v: (15.0, 80.0),
            gate_v: (10.0, 40.0),
            h_max: 45.0,
            tolerance: 0.5,
            accel_gain: 0.5,
            raw_cap: 2.0,
            trust_rise: 0.15,
            trust_min: 0.15,
            err_smooth: 0.7,
            max_turn: 1.2,
            trust_fall: 1.0,
            at_smooth: 0.3,
            om_smooth: 0.3,
        }
    }
}

fn smooth(x: f64, lo: f64, hi: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy)]
struct Axis {
    /// Position, velocity (per step), acceleration (per step²).
    x: [f64; 3],
    p: [[f64; 3]; 3],
}

impl Axis {
    fn new(pos: f64) -> Self {
        Axis {
            x: [pos, 0.0, 0.0],
            p: [[1.0, 0.0, 0.0], [0.0, 100.0, 0.0], [0.0, 0.0, 100.0]],
        }
    }

    fn update(&mut self, dt: f64, q: f64, r: f64, z: f64) {
        let f = [[1.0, dt, 0.5 * dt * dt], [0.0, 1.0, dt], [0.0, 0.0, 1.0]];
        let x = self.x;
        self.x = [
            x[0] + dt * x[1] + 0.5 * dt * dt * x[2],
            x[1] + dt * x[2],
            x[2],
        ];
        let mut fp = [[0.0; 3]; 3];
        for a in 0..3 {
            for b in 0..3 {
                fp[a][b] = (0..3).map(|c| f[a][c] * self.p[c][b]).sum();
            }
        }
        let (d2, d3, d4, d5) = (dt * dt, dt.powi(3), dt.powi(4), dt.powi(5));
        let qm = [
            [q * d5 / 20.0, q * d4 / 8.0, q * d3 / 6.0],
            [q * d4 / 8.0, q * d3 / 3.0, q * d2 / 2.0],
            [q * d3 / 6.0, q * d2 / 2.0, q * dt],
        ];
        for a in 0..3 {
            for b in 0..3 {
                self.p[a][b] = (0..3).map(|c| fp[a][c] * f[b][c]).sum::<f64>() + qm[a][b];
            }
        }
        let s = self.p[0][0] + r;
        let k = [self.p[0][0] / s, self.p[1][0] / s, self.p[2][0] / s];
        let inn = z - self.x[0];
        for a in 0..3 {
            self.x[a] += k[a] * inn;
        }
        let row = self.p[0];
        for a in 0..3 {
            for b in 0..3 {
                self.p[a][b] -= k[a] * row[b];
            }
        }
    }
}

/// Predictor for one stroke. Coordinates in any unit; `mm_per_unit` converts them to millimeters.
#[derive(Clone)]
pub struct PhysikPredictor {
    prm: Params,
    mm_per_unit: f64,
    axes: Option<[Axis; 2]>,
    n: u32,
    t: f64,
    /// Last raw points (time ms, x mm, y mm).
    raw: VecDeque<(f64, f64, f64)>,
    /// Pending self-assessments (target time, x, y).
    pending: VecDeque<(f64, f64, f64)>,
    err: f64,
    trust: f64,
    /// Smoothed trajectory parameters (per ms): acceleration in the direction of travel, turn rate.
    at_s: f64,
    om_s: f64,
}

impl PhysikPredictor {
    pub fn new(mm_per_unit: f64) -> Self {
        Self::with_params(mm_per_unit, Params::default())
    }

    pub fn with_params(mm_per_unit: f64, prm: Params) -> Self {
        let mm_per_unit = if mm_per_unit.is_finite() && mm_per_unit > 0.0 {
            mm_per_unit
        } else {
            0.2
        };
        PhysikPredictor {
            prm,
            mm_per_unit,
            axes: None,
            n: 0,
            t: 0.0,
            raw: VecDeque::new(),
            pending: VecDeque::new(),
            err: 0.0,
            trust: 1.0,
            at_s: 0.0,
            om_s: 0.0,
        }
    }

    /// New sample. `dt_ms` = time since the previous point (meaningless for the first point).
    /// Non-finite values are ignored.
    pub fn push(&mut self, dt_ms: f64, x: f64, y: f64) {
        if !(x.is_finite() && y.is_finite() && dt_ms.is_finite()) {
            return;
        }
        let (mx, my) = (x * self.mm_per_unit, y * self.mm_per_unit);
        let dt_ms = dt_ms.clamp(0.75, 60.0);
        match &mut self.axes {
            None => self.axes = Some([Axis::new(mx), Axis::new(my)]),
            Some(a) => {
                self.t += dt_ms;
                let sp = a[0].x[1].hypot(a[1].x[1]) / STEP_MS * 1000.0;
                let q = self.prm.q_slow
                    + (self.prm.q_fast - self.prm.q_slow)
                        * smooth(sp, self.prm.q_v.0, self.prm.q_v.1);
                let dt = dt_ms / STEP_MS;
                a[0].update(dt, q, self.prm.r, mx);
                a[1].update(dt, q, self.prm.r, my);
            }
        }
        self.n += 1;
        self.raw.push_back((self.t, mx, my));
        if self.raw.len() > 6 {
            self.raw.pop_front();
        }
        // Self-assessment: own due prediction against the point measured now.
        while let Some(&(tt, px, py)) = self.pending.front() {
            if tt <= self.t + 1.0 {
                self.pending.pop_front();
                let e = (px - mx).hypot(py - my);
                self.err = if self.n > 6 {
                    self.prm.err_smooth * self.err + (1.0 - self.prm.err_smooth) * e
                } else {
                    e
                };
            } else {
                break;
            }
        }
        if self.n >= MIN_POINTS {
            let (dx, dy) = self.path(SELF_CHECK_MS);
            if let Some(a) = &self.axes {
                self.pending
                    .push_back((self.t + SELF_CHECK_MS, a[0].x[0] + dx, a[1].x[0] + dy));
            }
        }
        if let Some((at, om)) = self.raw_motion() {
            self.at_s = self.prm.at_smooth * self.at_s + (1.0 - self.prm.at_smooth) * at;
            self.om_s = self.prm.om_smooth * self.om_s + (1.0 - self.prm.om_smooth) * om;
        }
        // Confidence drops fast, rises slowly.
        let target = (self.prm.tolerance / (self.err + 1e-6)).clamp(self.prm.trust_min, 1.0);
        self.trust = if target < self.trust {
            self.trust + (target - self.trust) * self.prm.trust_fall
        } else {
            (1.0 - self.prm.trust_rise) * self.trust + self.prm.trust_rise * target
        };
    }

    /// Acceleration in the direction of travel and turn rate (per ms) from the filter state.
    fn raw_motion(&self) -> Option<(f64, f64)> {
        let a = self.axes.as_ref()?;
        let (vx, vy) = (a[0].x[1] / STEP_MS, a[1].x[1] / STEP_MS);
        let (ax, ay) = (
            a[0].x[2] / (STEP_MS * STEP_MS),
            a[1].x[2] / (STEP_MS * STEP_MS),
        );
        let s = vx.hypot(vy);
        if s < 0.002 {
            return None;
        }
        let (ux, uy) = (vx / s, vy / s);
        Some((ax * ux + ay * uy, (ux * ay - uy * ax) / s))
    }

    /// Displacement relative to the filtered position after `t_ms` (mm), without gate and cap.
    fn path(&self, t_ms: f64) -> (f64, f64) {
        let Some(a) = &self.axes else {
            return (0.0, 0.0);
        };
        let (vx, vy) = (a[0].x[1] / STEP_MS, a[1].x[1] / STEP_MS);
        let s = vx.hypot(vy);
        if s < 0.002 || t_ms <= 0.0 {
            return (0.0, 0.0);
        }
        let mut at = self.at_s;
        if at > 0.0 {
            at *= self.prm.accel_gain;
        }
        let lim = self.prm.max_turn / t_ms.max(1.0);
        let om = self.om_s.clamp(-lim, lim);
        let h0 = vy.atan2(vx);
        let (mut px, mut py, mut t) = (0.0, 0.0, 0.0);
        while t < t_ms - 1e-9 {
            let d = (t_ms - t).min(1.5);
            let mid = t + d / 2.0;
            let sp = (s + at * mid).max(0.0);
            let h = h0 + om * mid;
            px += sp * d * h.cos();
            py += sp * d * h.sin();
            t += d;
        }
        (px, py)
    }

    /// How far (ms) the prediction currently reaches reliably, at most `wanted_ms`.
    pub fn horizon_limit(&self, wanted_ms: f64) -> f64 {
        wanted_ms.min(self.prm.h_max * self.trust).max(0.0)
    }

    /// Displacement `ahead_ms` after the last raw point, in the input unit. Does not reach beyond
    /// `horizon_limit`. `None` while there are too few points.
    pub fn displacement(&self, ahead_ms: f64) -> Option<(f64, f64)> {
        if self.n < MIN_POINTS || !ahead_ms.is_finite() {
            return None;
        }
        let heff = self.horizon_limit(ahead_ms);
        let (dx, dy) = self.path(heff);
        let a = self.axes.as_ref()?;
        let speed = a[0].x[1].hypot(a[1].x[1]) / STEP_MS * 1000.0;
        let mut g = smooth(speed, self.prm.gate_v.0, self.prm.gate_v.1);
        let mut rv: f64 = 0.0;
        for k in [2usize, 4] {
            if self.raw.len() > k {
                let (t1, x1, y1) = self.raw[self.raw.len() - 1];
                let (t0, x0, y0) = self.raw[self.raw.len() - 1 - k];
                if t1 > t0 {
                    rv = rv.max((x1 - x0).hypot(y1 - y0) / (t1 - t0));
                }
            }
        }
        let cap = self.prm.raw_cap * rv * heff + 0.1;
        let n = dx.hypot(dy) * g;
        if n > cap {
            g *= cap / n;
        }
        Some((dx * g / self.mm_per_unit, dy * g / self.mm_per_unit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Last raw point plus displacement against the true position `ahead` later.
    fn lauf(f: impl Fn(f64) -> (f64, f64), n: usize, ahead: f64) -> f64 {
        let mut p = PhysikPredictor::new(1.0);
        for i in 0..n {
            let (x, y) = f(i as f64 * STEP_MS);
            p.push(STEP_MS, x, y);
        }
        let (lx, ly) = f((n - 1) as f64 * STEP_MS);
        let (dx, dy) = p.displacement(ahead).unwrap();
        let (tx, ty) = f((n - 1) as f64 * STEP_MS + ahead);
        ((lx + dx - tx).powi(2) + (ly + dy - ty).powi(2)).sqrt()
    }

    #[test]
    fn gleichfoermige_bewegung_wird_fortgesetzt() {
        let e = lauf(|t| (t * 0.2, t * 0.1), 40, 15.0);
        assert!(e < 0.2, "Fehler {e}");
    }

    #[test]
    fn kreisbewegung_bleibt_nahe() {
        let e = lauf(
            |t| {
                (
                    50.0 + 20.0 * (t / 150.0).cos(),
                    50.0 + 20.0 * (t / 150.0).sin(),
                )
            },
            60,
            15.0,
        );
        assert!(e < 1.0, "Fehler {e}");
    }

    #[test]
    fn stillstand_bleibt_stehen() {
        let e = lauf(|_| (10.0, 20.0), 30, 40.0);
        assert!(e < 1e-3, "Fehler {e}");
    }

    #[test]
    fn langsamer_stift_sagt_fast_nichts_voraus() {
        let mut p = PhysikPredictor::new(1.0);
        for i in 0..40 {
            p.push(STEP_MS, i as f64 * 0.01, 0.0); // 1.3 mm/s
        }
        let (dx, dy) = p.displacement(45.0).unwrap();
        assert!(dx.hypot(dy) < 0.05);
    }

    #[test]
    fn bremsen_schwingt_nicht_ueber_den_halt_hinaus() {
        // Brake evenly from 400 mm/s to 0 in 80 ms, then standstill.
        let mut p = PhysikPredictor::new(1.0);
        let mut x = 0.0;
        for i in 0..30 {
            let v = if i < 20 {
                3.0
            } else {
                (3.0 * (1.0 - (i - 20) as f64 / 10.0)).max(0.0)
            };
            x += v;
            p.push(STEP_MS, x, 0.0);
        }
        let (dx, _) = p.displacement(45.0).unwrap();
        assert!((0.0..3.0).contains(&dx), "Verschiebung {dx}");
    }

    #[test]
    fn ohne_punkt_keine_vorhersage_und_unsinn_wird_ignoriert() {
        let mut p = PhysikPredictor::new(0.2);
        assert!(p.displacement(15.0).is_none());
        p.push(7.5, f64::NAN, 1.0);
        assert!(p.displacement(15.0).is_none());
        for i in 0..10 {
            p.push(7.5, i as f64, i as f64);
        }
        p.push(f64::INFINITY, 2.0, 2.0);
        let (x, y) = p.displacement(15.0).unwrap();
        assert!(x.is_finite() && y.is_finite());
    }

    #[test]
    fn unregelmaessige_zeitschritte_stoeren_nicht() {
        let mut p = PhysikPredictor::new(1.0);
        let mut t = 0.0;
        for dt in [
            5.0, 10.0, 5.0, 10.0, 7.5, 7.5, 5.0, 10.0, 7.5, 7.5, 7.5, 7.5,
        ] {
            t += dt;
            p.push(dt, t * 0.2, 0.0);
        }
        let (dx, _) = p.displacement(15.0).unwrap();
        assert!((dx - 15.0 * 0.2).abs() < 1.0, "dx {dx}");
    }
}
