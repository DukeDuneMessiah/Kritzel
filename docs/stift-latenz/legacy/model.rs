#![allow(dead_code)]
//! Pen tip prediction: a linear model in the direction of travel per speed range that keeps learning while drawing.
//!
//! Structure (training and measurement in `docs/stift-latenz/vorhersage_training.py`):
//! - Features: the last 24 positions relative to the current one, rotated into the direction of the last three steps. At
//!   the stroke start the first point counts as the past, so four points are enough.
//! - Output: displacement for +10, +20, +30, +40, +60 and +80 ms. Four speed ranges (25, 100, 300, 900 mm/s) with their own
//!   weights, softly blended: slow handwriting and fast strokes behave differently.
//! - Learning: initial weights offline (`predict_prior.bin`), then from what the pen actually did (memory about 5 s, also
//!   across stroke boundaries), strictly causal: learning only uses points whose future has passed.
//! - Calmness comes from training (penalty on the jerk of the predicted piece). There is deliberately no temporal smoothing
//!   and no damping of the output: both kept the tip behind the pen.
//!
//! Assumptions: about 133 points/s (7.5 ms interval), positions not rounded to pixels. No platform API.

use std::collections::VecDeque;

const STEP_MS: f64 = 7.5;
const K: usize = 24;
const NF: usize = 2 * K;
const NH: usize = 6;
const NR: usize = 4;
/// Model horizons (ms).
const HZ: [f64; NH] = [10.0, 20.0, 30.0, 40.0, 60.0, 80.0];
/// Centers of the speed ranges (mm/s).
const REGIONS: [f64; NR] = [25.0, 100.0, 300.0, 900.0];
/// Prediction only starts after this many points of a stroke.
const MIN_POINTS: usize = 4;
/// This many steps until the future of the longest horizon is known.
const LEARN_DELAY: usize = 12;
/// Forgetting factor per point (memory about 5 s).
const RHO: f64 = 1.0 - 1.0 / (1000.0 / STEP_MS * 5.0);
/// Re-solve every this many learning points.
const SOLVE_EVERY: usize = 16;
/// History needed for features and learning.
const HISTORY: usize = K + LEARN_DELAY + 4;
/// Longest prediction in ms.
pub const MAX_AHEAD_MS: f64 = HZ[NH - 1];

static PRIOR_BYTES: &[u8] = include_bytes!("predict_prior.bin");

type Weights = [[[f64; NF]; 2]; NH];

/// Weights and sums for online learning from `predict_prior.bin`.
struct Prior {
    count: f64,
    lambda: f64,
    w: Vec<Weights>,
    a: Vec<Vec<f64>>,
    b: Vec<[[[f64; NF]; 2]; NH]>,
    jerk: Vec<Vec<f64>>,
}

fn load_prior() -> Prior {
    let mut pos = 0;
    let u32_at = |pos: &mut usize| {
        let v = u32::from_le_bytes(PRIOR_BYTES[*pos..*pos + 4].try_into().expect("Kopf"));
        *pos += 4;
        v as usize
    };
    let head = [
        u32_at(&mut pos),
        u32_at(&mut pos),
        u32_at(&mut pos),
        u32_at(&mut pos),
    ];
    assert_eq!(head, [NR, NH, K, 1], "predict_prior.bin passt nicht");
    let mut f64_at = |pos: &mut usize| {
        let v = f64::from_le_bytes(PRIOR_BYTES[*pos..*pos + 8].try_into().expect("Wert"));
        *pos += 8;
        v
    };
    let count = f64_at(&mut pos);
    let lambda = f64_at(&mut pos);
    // Order as in numpy: range, feature, output (2 * horizon + axis).
    let table = |pos: &mut usize, f64_at: &mut dyn FnMut(&mut usize) -> f64| {
        let mut out = Vec::with_capacity(NR);
        for _ in 0..NR {
            let mut w: Weights = [[[0.0; NF]; 2]; NH];
            for k in 0..NF {
                for row in w.iter_mut() {
                    for axis in row.iter_mut() {
                        axis[k] = f64_at(pos);
                    }
                }
            }
            out.push(w);
        }
        out
    };
    let matrix = |pos: &mut usize, f64_at: &mut dyn FnMut(&mut usize) -> f64| {
        (0..NR)
            .map(|_| (0..NF * NF).map(|_| f64_at(pos)).collect::<Vec<f64>>())
            .collect::<Vec<_>>()
    };
    let w = table(&mut pos, &mut f64_at);
    let a = matrix(&mut pos, &mut f64_at);
    let b = table(&mut pos, &mut f64_at);
    let jerk = matrix(&mut pos, &mut f64_at);
    assert_eq!(
        pos,
        PRIOR_BYTES.len(),
        "predict_prior.bin hat falsche Länge"
    );
    Prior {
        count,
        lambda,
        w,
        a,
        b,
        jerk,
    }
}

/// Soft membership in the speed ranges, sum 1.
fn memberships(speed: f64) -> [f64; NR] {
    let x = speed
        .max(1.0)
        .ln()
        .clamp(REGIONS[0].ln(), REGIONS[NR - 1].ln());
    let mut m = [0.0; NR];
    for i in 0..NR - 1 {
        let (a, b) = (REGIONS[i].ln(), REGIONS[i + 1].ln());
        if x >= a && x <= b {
            let t = (x - a) / (b - a);
            m[i] = 1.0 - t;
            m[i + 1] = t;
            break;
        }
    }
    m
}

/// Solves A x = b for the outputs of a speed range (Gauss with column pivoting). `None` if A is nearly singular.
fn solve(a: &[f64], lambda: f64, b: &Weights) -> Option<Weights> {
    const R: usize = 2 * NH;
    let mut m = vec![0.0; NF * (NF + R)];
    for r in 0..NF {
        let row = &mut m[r * (NF + R)..(r + 1) * (NF + R)];
        row[..NF].copy_from_slice(&a[r * NF..(r + 1) * NF]);
        row[r] += lambda;
        for (h, per_axis) in b.iter().enumerate() {
            row[NF + 2 * h] = per_axis[0][r];
            row[NF + 2 * h + 1] = per_axis[1][r];
        }
    }
    let w = NF + R;
    for i in 0..NF {
        let piv = (i..NF).max_by(|&x, &y| m[x * w + i].abs().total_cmp(&m[y * w + i].abs()))?;
        if m[piv * w + i].abs() < 1e-12 {
            return None;
        }
        if piv != i {
            for c in 0..w {
                m.swap(i * w + c, piv * w + c);
            }
        }
        let d = m[i * w + i];
        for r in 0..NF {
            if r == i {
                continue;
            }
            let f = m[r * w + i] / d;
            if f != 0.0 {
                for c in i..w {
                    m[r * w + c] -= f * m[i * w + c];
                }
            }
        }
    }
    let mut out: Weights = [[[0.0; NF]; 2]; NH];
    for r in 0..NF {
        let d = m[r * w + r];
        for (h, per_axis) in out.iter_mut().enumerate() {
            per_axis[0][r] = m[r * w + NF + 2 * h] / d;
            per_axis[1][r] = m[r * w + NF + 2 * h + 1] / d;
        }
    }
    out.iter()
        .flatten()
        .flatten()
        .all(|v| v.is_finite())
        .then_some(out)
}

#[derive(Clone, Copy)]
struct Feature {
    f: [f64; NF],
    heading: f64,
    m: [f64; NR],
}

/// Predictor. Coordinates in any unit; `mm_per_unit` converts them to millimeters. One instance should live for the
/// whole session (`begin_stroke` per stroke) so that what was learned is kept.
pub struct PenPredictor {
    mm_per_unit: f64,
    prior_count: f64,
    lambda: f64,
    w: Vec<Weights>,
    a: Vec<Vec<f64>>,
    b: Vec<Weights>,
    jerk: Vec<Vec<f64>>,
    count: [f64; NR],
    since_solve: usize,
    /// History of the current stroke (mm) and the matching features.
    pos: VecDeque<(f64, f64)>,
    feats: VecDeque<Feature>,
    /// Total points of the stroke (the history is bounded).
    n: usize,
    first: (f64, f64),
    /// Output per horizon (mm, world axes).
    out: [(f64, f64); NH],
}

impl PenPredictor {
    pub fn new(mm_per_unit: f64) -> Self {
        let mm_per_unit = if mm_per_unit.is_finite() && mm_per_unit > 0.0 {
            mm_per_unit
        } else {
            0.2
        };
        let p = load_prior();
        PenPredictor {
            mm_per_unit,
            prior_count: p.count,
            lambda: p.lambda,
            w: p.w,
            a: p.a,
            b: p.b,
            jerk: p.jerk,
            count: [p.count; NR],
            since_solve: 0,
            pos: VecDeque::with_capacity(HISTORY + 1),
            feats: VecDeque::with_capacity(HISTORY + 1),
            n: 0,
            first: (0.0, 0.0),
            out: [(0.0, 0.0); NH],
        }
    }

    /// New stroke: discard the history, keep what was learned.
    pub fn begin_stroke(&mut self) {
        self.pos.clear();
        self.feats.clear();
        self.n = 0;
        self.out = [(0.0, 0.0); NH];
    }

    /// Change the scale (zoom) without losing what was learned; applies from the next stroke.
    pub fn set_mm_per_unit(&mut self, mm_per_unit: f64) {
        if mm_per_unit.is_finite() && mm_per_unit > 0.0 {
            self.mm_per_unit = mm_per_unit;
        }
    }

    /// Position `lag` points before the current one; before the stroke start, the first point applies.
    fn back(&self, lag: usize) -> (f64, f64) {
        let len = self.pos.len();
        if lag < len {
            self.pos[len - 1 - lag]
        } else {
            self.first
        }
    }

    fn feature(&self) -> Feature {
        let cur = self.back(0);
        let d = self.back(3);
        let (dx, dy) = (cur.0 - d.0, cur.1 - d.1);
        let heading = dy.atan2(dx);
        let (c, s) = (heading.cos(), heading.sin());
        let mut f = [0.0; NF];
        for k in 1..=K {
            let p = self.back(k);
            let (ux, uy) = (p.0 - cur.0, p.1 - cur.1);
            f[2 * (k - 1)] = ux * c + uy * s;
            f[2 * (k - 1) + 1] = -ux * s + uy * c;
        }
        let b = self.back(4);
        let speed = (cur.0 - b.0).hypot(cur.1 - b.1) / (4.0 * STEP_MS) * 1000.0;
        Feature {
            f,
            heading,
            m: memberships(speed),
        }
    }

    /// New sample. `dt_ms` is not used (the model assumes even intervals) and stays in the call for later
    /// resampling. Non-finite values are ignored.
    pub fn push(&mut self, dt_ms: f64, x: f64, y: f64) {
        let _ = dt_ms;
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        let p = (x * self.mm_per_unit, y * self.mm_per_unit);
        if self.n == 0 {
            self.first = p;
        }
        self.n += 1;
        self.pos.push_back(p);
        if self.pos.len() > HISTORY {
            self.pos.pop_front();
        }
        let feat = self.feature();
        self.feats.push_back(feat);
        if self.feats.len() > HISTORY {
            self.feats.pop_front();
        }
        self.learn();
        self.out = self.predict(&feat);
    }

    /// Learn from the point whose future is now known.
    fn learn(&mut self) {
        if self.n <= MIN_POINTS - 1 + LEARN_DELAY {
            return;
        }
        let j = self.feats.len() - 1 - LEARN_DELAY;
        let fe = self.feats[j];
        let cur = self.pos[j];
        let (c, s) = (fe.heading.cos(), fe.heading.sin());
        let mut targets = [(0.0, 0.0); NH];
        for (h, hz) in HZ.iter().enumerate() {
            let st = hz / STEP_MS;
            let a0 = st as usize;
            let fr = st - a0 as f64;
            let (p0, p1) = (self.pos[j + a0], self.pos[j + a0 + 1]);
            let tx = p0.0 * (1.0 - fr) + p1.0 * fr - cur.0;
            let ty = p0.1 * (1.0 - fr) + p1.1 * fr - cur.1;
            targets[h] = (tx * c + ty * s, -tx * s + ty * c);
        }
        for r in 0..NR {
            let wj = fe.m[r];
            if wj > 0.0 {
                let a = &mut self.a[r];
                for (row, fa) in fe.f.iter().enumerate() {
                    for (col, fb) in fe.f.iter().enumerate() {
                        a[row * NF + col] = RHO * a[row * NF + col] + wj * fa * fb;
                    }
                }
                for (h, target) in targets.iter().enumerate() {
                    for k in 0..NF {
                        self.b[r][h][0][k] = RHO * self.b[r][h][0][k] + wj * fe.f[k] * target.0;
                        self.b[r][h][1][k] = RHO * self.b[r][h][1][k] + wj * fe.f[k] * target.1;
                    }
                }
                self.count[r] = RHO * self.count[r] + wj;
            }
        }
        self.since_solve += 1;
        if self.since_solve >= SOLVE_EVERY {
            self.since_solve = 0;
            for r in 0..NR {
                let scale = self.count[r] / self.prior_count;
                let m: Vec<f64> = self.a[r]
                    .iter()
                    .zip(&self.jerk[r])
                    .map(|(a, j)| a + scale * j)
                    .collect();
                if let Some(w) = solve(&m, self.lambda * self.count[r] / 1000.0, &self.b[r]) {
                    self.w[r] = w;
                }
            }
        }
    }

    /// Displacement per horizon (mm, world axes).
    fn predict(&self, fe: &Feature) -> [(f64, f64); NH] {
        if self.n < MIN_POINTS {
            return [(0.0, 0.0); NH];
        }
        let (c, s) = (fe.heading.cos(), fe.heading.sin());
        let mut out = [(0.0, 0.0); NH];
        for (r, weight) in fe.m.iter().enumerate() {
            if *weight <= 0.0 {
                continue;
            }
            for (h, o) in out.iter_mut().enumerate() {
                let (mut lx, mut ly) = (0.0, 0.0);
                for k in 0..NF {
                    lx += self.w[r][h][0][k] * fe.f[k];
                    ly += self.w[r][h][1][k] * fe.f[k];
                }
                o.0 += weight * (lx * c - ly * s);
                o.1 += weight * (lx * s + ly * c);
            }
        }
        out
    }

    /// How far (ms) the prediction reaches, at most `wanted_ms`.
    pub fn horizon_limit(&self, wanted_ms: f64) -> f64 {
        wanted_ms.clamp(0.0, MAX_AHEAD_MS)
    }

    /// Displacement `ahead_ms` after the last point, in the input unit. `None` while there is too little history.
    /// Between the horizons, values are interpolated linearly between (0, 0) and the model values.
    pub fn displacement(&self, ahead_ms: f64) -> Option<(f64, f64)> {
        if !ahead_ms.is_finite() || self.n < MIN_POINTS {
            return None;
        }
        let t = ahead_ms.clamp(0.0, MAX_AHEAD_MS);
        let (mut lo_t, mut lo) = (0.0, (0.0, 0.0));
        let mut d = self.out[NH - 1];
        for (hi, hz) in HZ.iter().enumerate() {
            if t <= *hz {
                let f = (t - lo_t) / (hz - lo_t);
                d = (
                    lo.0 + (self.out[hi].0 - lo.0) * f,
                    lo.1 + (self.out[hi].1 - lo.1) * f,
                );
                break;
            }
            lo_t = *hz;
            lo = self.out[hi];
        }
        Some((d.0 / self.mm_per_unit, d.1 / self.mm_per_unit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lauf(f: impl Fn(f64) -> (f64, f64), n: usize, ahead: f64) -> (f64, f64) {
        let mut p = PenPredictor::new(1.0);
        for i in 0..n {
            let (x, y) = f(i as f64 * STEP_MS);
            p.push(STEP_MS, x, y);
        }
        let (lx, ly) = f((n - 1) as f64 * STEP_MS);
        let (dx, dy) = p.displacement(ahead).unwrap();
        let (tx, ty) = f((n - 1) as f64 * STEP_MS + ahead);
        (lx + dx - tx, ly + dy - ty)
    }

    #[test]
    fn gleichfoermige_bewegung_erreicht_den_stift() {
        // 300 mm/s over 40 ms is 12 mm.
        let (ex, ey) = lauf(|t| (t * 0.27, t * 0.13), 80, 40.0);
        assert!(ex.hypot(ey) < 2.0, "Fehler {ex} {ey}");
    }

    #[test]
    fn kreisbewegung_bleibt_nahe() {
        let (ex, ey) = lauf(
            |t| {
                (
                    50.0 + 30.0 * (t / 150.0).cos(),
                    50.0 + 30.0 * (t / 150.0).sin(),
                )
            },
            100,
            30.0,
        );
        assert!(ex.hypot(ey) < 2.5, "Fehler {ex} {ey}");
    }

    #[test]
    fn langsamer_stift_sagt_wenig_voraus() {
        let mut p = PenPredictor::new(1.0);
        for i in 0..60 {
            p.push(STEP_MS, 10.0 + i as f64 * 0.01, 20.0); // ~1.3 mm/s
        }
        let (dx, dy) = p.displacement(40.0).unwrap();
        assert!(dx.hypot(dy) < 0.3, "{dx} {dy}");
    }

    #[test]
    fn stillstand_bleibt_stehen() {
        let mut p = PenPredictor::new(1.0);
        for _ in 0..60 {
            p.push(STEP_MS, 10.0, 20.0);
        }
        let (dx, dy) = p.displacement(80.0).unwrap();
        assert!(dx.hypot(dy) < 1e-9, "{dx} {dy}");
    }

    #[test]
    fn strichanfang_sagt_schon_nach_vier_punkten_voraus() {
        let mut p = PenPredictor::new(1.0);
        for i in 0..3 {
            p.push(STEP_MS, i as f64 * 2.0, 0.0);
        }
        assert!(p.displacement(40.0).is_none());
        p.push(STEP_MS, 6.0, 0.0);
        let (dx, _) = p.displacement(40.0).unwrap();
        assert!(dx > 0.0, "{dx}");
    }

    #[test]
    fn ohne_verlauf_keine_vorhersage_und_unsinn_wird_ignoriert() {
        let mut p = PenPredictor::new(0.2);
        assert!(p.displacement(15.0).is_none());
        p.push(7.5, f64::NAN, 1.0);
        assert!(p.displacement(15.0).is_none());
        for i in 0..20 {
            p.push(7.5, i as f64, i as f64);
        }
        p.push(7.5, f64::INFINITY, 2.0);
        let (x, y) = p.displacement(40.0).unwrap();
        assert!(x.is_finite() && y.is_finite());
    }

    #[test]
    fn neuer_strich_behaelt_gelerntes_und_vergisst_verlauf() {
        let mut p = PenPredictor::new(1.0);
        for i in 0..120 {
            p.push(STEP_MS, i as f64 * 1.5, 0.0);
        }
        let start = PenPredictor::new(1.0);
        assert!(p.w[1][3][0] != start.w[1][3][0] || p.w[2][3][0] != start.w[2][3][0]);
        let w = p.w[2][3][0];
        p.begin_stroke();
        assert!(p.displacement(10.0).is_none());
        assert_eq!(w, p.w[2][3][0]);
    }

    #[test]
    fn lernen_bleibt_stabil() {
        let mut p = PenPredictor::new(1.0);
        for i in 0..3000 {
            let t = i as f64 * 0.05;
            p.push(
                STEP_MS,
                100.0 * t.sin() + i as f64 * 0.1,
                60.0 * (2.3 * t).cos(),
            );
        }
        let (x, y) = p.displacement(80.0).unwrap();
        assert!(
            x.is_finite() && y.is_finite() && x.hypot(y) < 200.0,
            "{x} {y}"
        );
    }
}
