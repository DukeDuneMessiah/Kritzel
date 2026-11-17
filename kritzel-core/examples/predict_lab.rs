//! Test bench for the pen predictor: replays recordings (docs/stift-latenz, report 20) causally, predicts
//! 40 ms ahead and compares with what the pen actually did afterwards. Optimizes parameters only on the
//! training recordings and reports the test recording separately.
//!
//! cargo run --release -p kritzel-core --example predict_lab -- --train a.log b.log --test c.log [--opt 3000]

#![allow(clippy::needless_range_loop)]

#[path = "../../docs/stift-latenz/legacy/adaptive.rs"]
mod adaptive;
#[path = "../../docs/stift-latenz/legacy/model.rs"]
mod model;
#[path = "../../docs/stift-latenz/legacy/physik.rs"]
mod physik;
use adaptive::AdaptivePredictor;
use model::PenPredictor;
use physik::{Params, PhysikPredictor};

const MM_PER_UNIT: f64 = 1.0 / 97.0;
const STEP: f64 = 7.5;
/// Screen pixels (0.157 mm). The app gets more precise positions (himetric); rasterization only with LAB_QUANT=1.
const PX: f64 = 0.157;
fn horizon() -> f64 {
    std::env::var("LAB_L")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40.0)
}

type Stroke = Vec<(f64, f64)>;

fn lade(pfad: &str) -> Vec<Stroke> {
    let text = std::fs::read_to_string(pfad).expect("Log lesbar");
    let mut out: Vec<Stroke> = vec![];
    let mut cur: Stroke = vec![];
    let mut prev: Option<u16> = None;
    for z in text.lines() {
        let p: Vec<&str> = z.split_whitespace().collect();
        if p.len() < 6 || p[0] != "HID" || p[3] != "20" {
            continue;
        }
        let h: Vec<u8> = (0..p[5].len() / 2)
            .map(|i| u8::from_str_radix(&p[5][2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let g = |i: usize| h[i] as u16 | (h[i + 1] as u16) << 8;
        let (x, y, pr, c) = (g(2), g(4), g(6), g(20));
        let luecke = prev.is_some_and(|q| !(74..=76).contains(&c.wrapping_sub(q)));
        prev = Some(c);
        if luecke || pr == 0 {
            if cur.len() > 12 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        if pr > 0 {
            cur.push((x as f64 * MM_PER_UNIT, y as f64 * MM_PER_UNIT));
        }
    }
    if cur.len() > 12 {
        out.push(cur);
    }
    out
}

#[derive(Default, Clone, Debug)]
struct Metrics {
    n: usize,
    err: Vec<f64>,
    over: Vec<f64>,
    flick: Vec<f64>,
    /// Only with a slow pen (< 30 mm/s): jerk and length of the predicted piece.
    slow_flick: Vec<f64>,
    slow_len: Vec<f64>,
    /// Per point: speed (mm/s), error/overshoot/jerk for the evaluation by speed range.
    spd: Vec<f64>,
    flick_all: Vec<f64>,
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}
fn pct(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s.get(((q * s.len() as f64) as usize).min(s.len().saturating_sub(1)))
        .copied()
        .unwrap_or(f64::NAN)
}

impl Metrics {
    /// Loss: mean error + 2 × mean overshoot + 5 × mean flicker (all mm).
    /// Flicker = second difference of the visible predicted piece.
    fn loss(&self) -> f64 {
        mean(&self.err) + 2.0 * mean(&self.over) + 5.0 * mean(&self.flick)
    }
    /// Extra line: means by speed range (slow < 60, medium 60–250, fast > 250 mm/s).
    fn bins(&self) -> String {
        let mut o = String::new();
        for (name, lo, hi) in [
            ("langsam", 0.0, 60.0),
            ("mittel", 60.0, 250.0),
            ("schnell", 250.0, 1e9),
        ] {
            let idx: Vec<usize> = (0..self.spd.len())
                .filter(|&i| self.spd[i] >= lo && self.spd[i] < hi)
                .collect();
            let m = |v: &[f64]| {
                mean(
                    &idx.iter()
                        .filter_map(|&i| v.get(i).copied())
                        .collect::<Vec<_>>(),
                )
            };
            o += &format!(
                " | {name} (n={}): Fehler {:.2} Ue {:.2} Ruck {:.2}",
                idx.len(),
                m(&self.err),
                m(&self.over),
                m(&self.flick_all)
            );
        }
        o
    }
    fn line(&self, name: &str) -> String {
        let notable = self
            .err
            .iter()
            .zip(&self.over)
            .filter(|(e, o)| **e > 3.0 && **o > 2.0)
            .count() as f64
            / self.n.max(1) as f64
            * 1000.0;
        format!(
            "{name:26} Verlust {:6.3} | Fehler mittel {:5.2} med {:5.2} p95 {:5.2} p99 {:5.2} | Ueberschw. mittel {:4.2} p95 {:4.2} | Flackern mittel {:4.2} p95 {:4.2} | grobe Fehler {:5.1}/1000 | langsam: Ruck {:4.2} Laenge p99 {:4.2}",
            self.loss(),
            mean(&self.err),
            pct(&self.err, 0.5),
            pct(&self.err, 0.95),
            pct(&self.err, 0.99),
            mean(&self.over),
            pct(&self.over, 0.95),
            mean(&self.flick),
            pct(&self.flick, 0.95),
            notable,
            mean(&self.slow_flick),
            pct(&self.slow_len, 0.99)
        )
    }
}

/// A method: receives points one after another, returns the displacement of the tip for `L` ms.
trait Verfahren {
    /// A new stroke begins (reset the history, keep what was learned).
    fn begin(&mut self) {}
    fn push(&mut self, x: f64, y: f64);
    fn disp(&self) -> (f64, f64);
}

struct Nichts;
impl Verfahren for Nichts {
    fn push(&mut self, _: f64, _: f64) {}
    fn disp(&self) -> (f64, f64) {
        (0.0, 0.0)
    }
}

/// Simple: continue the velocity of the last two steps.
struct Gerade(Vec<(f64, f64)>);
impl Verfahren for Gerade {
    fn push(&mut self, x: f64, y: f64) {
        self.0.push((x, y));
    }
    fn disp(&self) -> (f64, f64) {
        let n = self.0.len();
        if n < 3 {
            return (0.0, 0.0);
        }
        let (a, b) = (self.0[n - 3], self.0[n - 1]);
        let k = horizon() / (2.0 * STEP);
        ((b.0 - a.0) * k, (b.1 - a.1) * k)
    }
}

struct Physik(PhysikPredictor);
impl Verfahren for Physik {
    fn push(&mut self, x: f64, y: f64) {
        self.0.push(STEP, x, y);
    }
    fn disp(&self) -> (f64, f64) {
        self.0.displacement(horizon()).unwrap_or((0.0, 0.0))
    }
}

thread_local! {
    /// lo, hi (mm/s), lower bound of the speed gate, tolerance of the self-assessment (mm, 0 = off), weight of direction stability.
    static GATE: std::cell::Cell<[f64; 5]> = const { std::cell::Cell::new([0.0, 0.0, 1.0, 0.0, 0.0]) };
    /// Soft threshold (mm): displacements below it are swallowed, those above it shortened by this amount.
    static DEAD: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    /// Speed-dependent smoothing: factor for a slow pen, for a fast pen, speed (mm/s) at which the transition starts / ends. Length 0 = off.
    static BETA: std::cell::Cell<[f64; 4]> = const { std::cell::Cell::new([0.0, 0.0, 0.0, 0.0]) };
}

fn smoothstep(x: f64, lo: f64, hi: f64) -> f64 {
    if hi <= lo {
        return 1.0;
    }
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn quant(v: f64) -> f64 {
    if std::env::var("LAB_QUANT").is_err() {
        return v;
    }
    (v / PX).round() * PX
}

fn evaluate(strokes: &[Stroke], mk: &dyn Fn() -> Box<dyn Verfahren>) -> Metrics {
    let mut m = Metrics::default();
    let hi = (horizon() / STEP).ceil() as usize;
    let mut v = mk();
    for pts in strokes {
        v.begin();
        let mut last_d: Option<(f64, f64)> = None;
        let mut last_d2: Option<(f64, f64)> = None;
        for i in 0..pts.len() {
            let (qx, qy) = (quant(pts[i].0), quant(pts[i].1));
            v.push(qx, qy);
            if i < 8 || i + hi + 1 >= pts.len() {
                last_d = None;
                last_d2 = None;
                continue;
            }
            let (dx, dy) = v.disp();
            let tt = i as f64 + horizon() / STEP;
            let a = tt as usize;
            let fr = tt - a as f64;
            let truth = (
                pts[a].0 * (1.0 - fr) + pts[a + 1].0 * fr,
                pts[a].1 * (1.0 - fr) + pts[a + 1].1 * fr,
            );
            let tip = (qx + dx, qy + dy);
            // Flicker: second difference of the visible predicted piece (tip minus pen). A piece that grows or shrinks
            // evenly does not flicker, a twitching one does.
            let ev = (dx, dy);
            let spd = if i >= 4 {
                (pts[i].0 - pts[i - 4].0).hypot(pts[i].1 - pts[i - 4].1) / (4.0 * STEP) * 1000.0
            } else {
                0.0
            };
            m.spd.push(spd);
            let slow = i >= 4
                && (pts[i].0 - pts[i - 4].0).hypot(pts[i].1 - pts[i - 4].1) / (4.0 * STEP) * 1000.0
                    < 30.0;
            if slow {
                m.slow_len.push(dx.hypot(dy));
            }
            if let (Some(a), Some(b)) = (last_d, last_d2) {
                let j = (ev.0 - 2.0 * a.0 + b.0).hypot(ev.1 - 2.0 * a.1 + b.1);
                m.flick.push(j);
                m.flick_all.push(j);
                if slow {
                    m.slow_flick.push(j);
                }
            }
            if last_d2.is_none() || last_d.is_none() {
                m.flick_all.push(0.0);
            }
            last_d2 = last_d;
            last_d = Some(ev);
            m.err.push((tip.0 - truth.0).hypot(tip.1 - truth.1));
            let tv = (truth.0 - pts[i].0, truth.1 - pts[i].1);
            let nt = tv.0.hypot(tv.1);
            let over = if nt > 0.05 {
                (((tip.0 - truth.0) * tv.0 + (tip.1 - truth.1) * tv.1) / nt).max(0.0)
            } else {
                0.0
            };
            m.over.push(over);
            m.n += 1;
        }
    }
    m
}

// ---- Lineares Modell in Fahrtrichtung (Wiener-artig), offline an Trainingsdaten gelernt ----

const K: usize = 8;
const HZ: [f64; 6] = [10.0, 20.0, 30.0, 40.0, 60.0, 80.0];
/// Learning delay in steps: how long it takes until the future of the longest horizon is known.
const LEARN_DELAY: usize = 11;
const NF: usize = 2 * K;

/// Features: last K positions relative to the current one, rotated into a coordinate system whose x axis points in the
/// direction of the last three steps. Returns (features, rotation angle).
fn features(hist: &[(f64, f64)]) -> Option<([f64; NF], f64)> {
    let n = hist.len();
    if n < K + 1 {
        return None;
    }
    let cur = hist[n - 1];
    let back = hist[n - 4];
    let (dx, dy) = (cur.0 - back.0, cur.1 - back.1);
    let h = if dx.hypot(dy) > 1e-9 {
        dy.atan2(dx)
    } else {
        0.0
    };
    let (c, s) = (h.cos(), h.sin());
    let mut f = [0.0; NF];
    for k in 1..=K {
        let (ux, uy) = (hist[n - 1 - k].0 - cur.0, hist[n - 1 - k].1 - cur.1);
        f[2 * (k - 1)] = ux * c + uy * s;
        f[2 * (k - 1) + 1] = -ux * s + uy * c;
    }
    Some((f, h))
}

fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for i in 0..n {
        let piv = (i..n)
            .max_by(|&x, &y| a[x][i].abs().partial_cmp(&a[y][i].abs()).unwrap())
            .unwrap();
        a.swap(i, piv);
        b.swap(i, piv);
        let d = a[i][i];
        for r in 0..n {
            if r != i {
                let f = a[r][i] / d;
                for c in i..n {
                    a[r][c] -= f * a[i][c];
                }
                b[r] -= f * b[i];
            }
        }
    }
    (0..n).map(|i| b[i] / a[i][i]).collect()
}

#[derive(Clone)]
struct LinModel {
    /// w[h][axis][feature]
    w: Vec<[[f64; NF]; 2]>,
    /// Sums from training (as prior knowledge for online learning): A = Σ f fᵀ, b[h][axis] = Σ f y, count.
    ata: Vec<Vec<f64>>,
    atb: Vec<Vec<[f64; NF]>>,
    cnt: f64,
}

fn rot_features(f: &[f64; NF], da: f64) -> [f64; NF] {
    let (c, s) = (da.cos(), da.sin());
    let mut o = [0.0; NF];
    for k in 0..K {
        let (x, y) = (f[2 * k], f[2 * k + 1]);
        o[2 * k] = x * c - y * s;
        o[2 * k + 1] = x * s + y * c;
    }
    o
}

/// Ridge regression per horizon and axis, with an additional penalty `mu` on the jerk of the predicted piece
/// (second difference over three consecutive points, rotated into the coordinate system of the current point).
fn train_lin(strokes: &[Stroke], lambda: f64, mu: f64) -> LinModel {
    let hn = HZ.len();
    let mut ata = vec![vec![0.0; NF]; NF];
    let mut jj = vec![vec![0.0; NF]; NF];
    let mut atb = vec![vec![[0.0; NF]; 2]; hn];
    let mut cnt = 0usize;
    let steps: Vec<f64> = HZ.iter().map(|h| h / STEP).collect();
    let maxs = steps.last().unwrap().ceil() as usize;
    for pts in strokes {
        let q: Vec<(f64, f64)> = pts.iter().map(|p| (quant(p.0), quant(p.1))).collect();
        let mut prev: Vec<Option<([f64; NF], f64)>> = vec![None; pts.len()];
        for i in K..pts.len() {
            prev[i] = features(&q[..=i]);
        }
        for i in K..pts.len() {
            let Some((f, h)) = prev[i] else { continue };
            if i + maxs + 1 >= pts.len() {
                continue;
            }
            for a in 0..NF {
                for b in 0..NF {
                    ata[a][b] += f[a] * f[b];
                }
            }
            if i >= K + 2 {
                if let (Some((f1, h1)), Some((f2, h2))) = (prev[i - 1], prev[i - 2]) {
                    let r1 = rot_features(&f1, h1 - h);
                    let r2 = rot_features(&f2, h2 - h);
                    let mut g = [0.0; NF];
                    for a in 0..NF {
                        g[a] = f[a] - 2.0 * r1[a] + r2[a];
                    }
                    for a in 0..NF {
                        for b in 0..NF {
                            jj[a][b] += g[a] * g[b];
                        }
                    }
                }
            }
            let (c, s) = (h.cos(), h.sin());
            for (hi, st) in steps.iter().enumerate() {
                let tt = i as f64 + st;
                let a0 = tt as usize;
                let fr = tt - a0 as f64;
                let tx = pts[a0].0 * (1.0 - fr) + pts[a0 + 1].0 * fr - q[i].0;
                let ty = pts[a0].1 * (1.0 - fr) + pts[a0 + 1].1 * fr - q[i].1;
                let (lx, ly) = (tx * c + ty * s, -tx * s + ty * c);
                for a in 0..NF {
                    atb[hi][0][a] += f[a] * lx;
                    atb[hi][1][a] += f[a] * ly;
                }
            }
            cnt += 1;
        }
    }
    let mut m = ata.clone();
    for a in 0..NF {
        for b in 0..NF {
            m[a][b] += mu * jj[a][b];
        }
        m[a][a] += lambda * cnt as f64 / 1000.0 + 1e-9;
    }
    let mut w = vec![[[0.0; NF]; 2]; hn];
    for hi in 0..hn {
        for ax in 0..2 {
            let sol = solve(m.clone(), atb[hi][ax].to_vec());
            w[hi][ax].copy_from_slice(&sol);
        }
    }
    LinModel {
        w,
        ata,
        atb,
        cnt: cnt as f64,
    }
}

struct Lin {
    m: LinModel,
    hist: Vec<(f64, f64)>,
    gain: f64,
    beta: f64,
    out: (f64, f64),
    gate: [f64; 5],
    n: usize,
    pend: std::collections::VecDeque<(usize, (f64, f64))>,
    err: f64,
    trust: f64,
}
impl Verfahren for Lin {
    fn push(&mut self, x: f64, y: f64) {
        self.hist.push((x, y));
        if self.hist.len() > 16 {
            self.hist.remove(0);
        }
        self.n += 1;
        // Self-assessment: own prediction from 5 steps ago (37.5 ms) against the current position.
        while let Some(&(due, (px, py))) = self.pend.front() {
            if due <= self.n {
                self.pend.pop_front();
                let e = (px - x).hypot(py - y);
                self.err = 0.7 * self.err + 0.3 * e;
            } else {
                break;
            }
        }
        if self.gate[3] > 0.0 {
            // Relative self-assessment: error measured against the distance covered recently (5 steps).
            let nh = self.hist.len();
            let travel = if nh >= 6 {
                (self.hist[nh - 1].0 - self.hist[nh - 6].0)
                    .hypot(self.hist[nh - 1].1 - self.hist[nh - 6].1)
            } else {
                0.0
            };
            let rel = self.err / (travel + 0.5);
            let target = (self.gate[3] / (rel + 1e-6)).clamp(0.3, 1.0);
            self.trust = if target < self.trust {
                target
            } else {
                0.9 * self.trust + 0.1 * target
            };
        }
        let d = self.raw_disp();
        let n = self.hist.len();
        let ungated = self.raw_disp_ungated();
        if n >= 1 {
            self.pend.push_back((
                self.n + 5,
                (x + ungated.0 * 5.0 / 5.333, y + ungated.1 * 5.0 / 5.333),
            ));
        }
        let bp = BETA.with(|b| b.get());
        let beta = if bp[2] > 0.0 && n >= 5 {
            let sp = (self.hist[n - 1].0 - self.hist[n - 5].0)
                .hypot(self.hist[n - 1].1 - self.hist[n - 5].1)
                / (4.0 * STEP)
                * 1000.0;
            bp[0] + (bp[1] - bp[0]) * smoothstep(sp, bp[2], bp[3])
        } else {
            self.beta
        };
        self.out = (
            beta * self.out.0 + (1.0 - beta) * d.0,
            beta * self.out.1 + (1.0 - beta) * d.1,
        );
    }
    fn disp(&self) -> (f64, f64) {
        self.out
    }
}
impl Lin {
    fn raw_disp(&self) -> (f64, f64) {
        let Some((f, h)) = features(&self.hist) else {
            return (0.0, 0.0);
        };
        // Horizon L is in HZ: last entry.
        let hi = HZ
            .iter()
            .position(|&z| z >= horizon())
            .unwrap_or(HZ.len() - 1);
        let (mut lx, mut ly) = (0.0, 0.0);
        for a in 0..NF {
            lx += self.m.w[hi][0][a] * f[a];
            ly += self.m.w[hi][1][a] * f[a];
        }
        let (c, s) = (h.cos(), h.sin());
        let n = self.hist.len();
        let sp = (self.hist[n - 1].0 - self.hist[n - 5].0)
            .hypot(self.hist[n - 1].1 - self.hist[n - 5].1)
            / (4.0 * STEP)
            * 1000.0;
        let mut g = self.gain
            * (self.gate[2] + (1.0 - self.gate[2]) * smoothstep(sp, self.gate[0], self.gate[1]));
        if self.gate[3] > 0.0 {
            g *= self.trust;
        }
        if self.gate[4] > 0.0 && n >= 9 {
            // Direction stability: angle between the last two steps and the two steps before them.
            let v1 = (
                self.hist[n - 1].0 - self.hist[n - 3].0,
                self.hist[n - 1].1 - self.hist[n - 3].1,
            );
            let v2 = (
                self.hist[n - 3].0 - self.hist[n - 5].0,
                self.hist[n - 3].1 - self.hist[n - 5].1,
            );
            let (n1, n2) = (v1.0.hypot(v1.1), v2.0.hypot(v2.1));
            let cons = if n1 > 0.05 && n2 > 0.05 {
                smoothstep((v1.0 * v2.0 + v1.1 * v2.1) / (n1 * n2), -0.2, 0.9)
            } else {
                1.0
            };
            g *= 1.0 - self.gate[4] + self.gate[4] * cons;
        }
        let (dx, dy) = (g * (lx * c - ly * s), g * (lx * s + ly * c));
        let dead = DEAD.with(|d| d.get());
        let mag = dx.hypot(dy);
        if dead > 0.0 && mag > 0.0 {
            let k = (mag - dead).max(0.0) / mag;
            return (dx * k, dy * k);
        }
        (dx, dy)
    }

    /// Without gate, confidence and direction stability (for the self-assessment).
    fn raw_disp_ungated(&self) -> (f64, f64) {
        let Some((f, h)) = features(&self.hist) else {
            return (0.0, 0.0);
        };
        let hi = HZ
            .iter()
            .position(|&z| z >= horizon())
            .unwrap_or(HZ.len() - 1);
        let (mut lx, mut ly) = (0.0, 0.0);
        for a in 0..NF {
            lx += self.m.w[hi][0][a] * f[a];
            ly += self.m.w[hi][1][a] * f[a];
        }
        let (c, s) = (h.cos(), h.sin());
        (self.gain * (lx * c - ly * s), self.gain * (lx * s + ly * c))
    }
}

/// The shipped predictor (kritzel_core::predict), with a time step of 7.5 ms.
struct Produkt(PenPredictor);
struct Adaptiv(AdaptivePredictor);
impl Verfahren for Adaptiv {
    fn begin(&mut self) {
        self.0.begin_stroke();
    }
    fn push(&mut self, x: f64, y: f64) {
        self.0.push(STEP, x, y);
    }
    fn disp(&self) -> (f64, f64) {
        let p = self.0.prediction(horizon());
        (p.dx, p.dy)
    }
}
impl Verfahren for Produkt {
    fn begin(&mut self) {
        self.0.begin_stroke();
    }
    fn push(&mut self, x: f64, y: f64) {
        self.0.push(STEP, x, y);
    }
    fn disp(&self) -> (f64, f64) {
        self.0.displacement(horizon()).unwrap_or((0.0, 0.0))
    }
}

#[allow(dead_code)]
fn lin(m: LinModel, gain: f64, beta: f64) -> impl Fn() -> Box<dyn Verfahren> {
    move || {
        Box::new(Lin {
            m: m.clone(),
            hist: vec![],
            gain,
            beta,
            out: (0.0, 0.0),
            gate: GATE.with(|g| g.get()),
            n: 0,
            pend: Default::default(),
            err: 0.0,
            trust: 1.0,
        })
    }
}

/// Like `Lin`, but keeps learning: sums with a forgetting factor, prior knowledge from training. The target is
/// only what the pen actually (rasterized) did after the prediction, i.e. strictly causal.
struct LinOnline {
    base: Lin,
    ata: Vec<Vec<f64>>,
    atb: Vec<Vec<[f64; NF]>>,
    rho: f64,
    lambda: f64,
    cnt: f64,
    feats: Vec<Option<([f64; NF], f64)>>,
    pos: Vec<(f64, f64)>,
    since: usize,
    every: usize,
}

fn lin_online(
    m: LinModel,
    gain: f64,
    beta: f64,
    window_s: f64,
    prior: f64,
    every: usize,
) -> impl Fn() -> Box<dyn Verfahren> {
    move || {
        let scale = prior / m.cnt.max(1.0);
        Box::new(LinOnline {
            ata: m
                .ata
                .iter()
                .map(|r| r.iter().map(|v| v * scale).collect())
                .collect(),
            atb: m
                .atb
                .iter()
                .map(|h| h.iter().map(|a| a.map(|v| v * scale)).collect())
                .collect(),
            base: Lin {
                m: m.clone(),
                hist: vec![],
                gain,
                beta,
                out: (0.0, 0.0),
                gate: GATE.with(|g| g.get()),
                n: 0,
                pend: Default::default(),
                err: 0.0,
                trust: 1.0,
            },
            rho: 1.0 - 1.0 / (1000.0 / STEP * window_s),
            lambda: 10.0,
            cnt: prior,
            feats: vec![],
            pos: vec![],
            since: 0,
            every,
        })
    }
}

impl Verfahren for LinOnline {
    fn begin(&mut self) {
        self.base.hist.clear();
        self.base.out = (0.0, 0.0);
        self.feats.clear();
        self.pos.clear();
    }
    fn push(&mut self, x: f64, y: f64) {
        self.pos.push((x, y));
        self.base.push(x, y);
        let n = self.pos.len();
        self.feats.push(features(&self.pos));
        // Learn from the point whose future (6 steps) is now known.
        if n > LEARN_DELAY + K {
            let j = n - 1 - LEARN_DELAY;
            if let Some((f, h)) = self.feats[j] {
                let (c, s) = (h.cos(), h.sin());
                for a in 0..NF {
                    for b in 0..NF {
                        self.ata[a][b] = self.rho * self.ata[a][b] + f[a] * f[b];
                    }
                }
                for (hi, hz) in HZ.iter().enumerate() {
                    let st = hz / STEP;
                    let a0 = st as usize;
                    let fr = st - a0 as f64;
                    let p0 = self.pos[j + a0];
                    let p1 = self.pos[j + a0 + 1];
                    let tx = p0.0 * (1.0 - fr) + p1.0 * fr - self.pos[j].0;
                    let ty = p0.1 * (1.0 - fr) + p1.1 * fr - self.pos[j].1;
                    let (lx, ly) = (tx * c + ty * s, -tx * s + ty * c);
                    for a in 0..NF {
                        self.atb[hi][0][a] = self.rho * self.atb[hi][0][a] + f[a] * lx;
                        self.atb[hi][1][a] = self.rho * self.atb[hi][1][a] + f[a] * ly;
                    }
                }
                self.cnt = self.rho * self.cnt + 1.0;
                self.since += 1;
                if self.since >= self.every {
                    self.since = 0;
                    let mut m = self.ata.clone();
                    for a in 0..NF {
                        m[a][a] += self.lambda * self.cnt / 1000.0 + 1e-9;
                    }
                    for hi in 0..HZ.len() {
                        for ax in 0..2 {
                            let sol = solve(m.clone(), self.atb[hi][ax].to_vec());
                            self.base.m.w[hi][ax].copy_from_slice(&sol);
                        }
                    }
                }
            }
        }
        if self.pos.len() > 40 {
            let cut = self.pos.len() - 40;
            self.pos.drain(..cut);
            self.feats.drain(..cut);
        }
    }
    fn disp(&self) -> (f64, f64) {
        self.base.disp()
    }
}

// ---- Parametersuche ----

fn to_vec(p: &Params) -> Vec<f64> {
    vec![
        p.q_fast,
        p.q_slow,
        p.r,
        p.q_v.0,
        p.q_v.1,
        p.gate_v.0,
        p.gate_v.1,
        p.h_max,
        p.tolerance,
        p.accel_gain,
        p.raw_cap,
        p.trust_rise,
        p.trust_min,
        p.err_smooth,
        p.max_turn,
        p.trust_fall,
        p.at_smooth,
        p.om_smooth,
    ]
}
fn from_vec(v: &[f64]) -> Params {
    Params {
        q_fast: v[0],
        q_slow: v[1],
        r: v[2],
        q_v: (v[3], v[4].max(v[3] + 1.0)),
        gate_v: (v[5], v[6].max(v[5] + 1.0)),
        h_max: v[7],
        tolerance: v[8],
        accel_gain: v[9],
        raw_cap: v[10],
        trust_rise: v[11],
        trust_min: v[12],
        err_smooth: v[13],
        max_turn: v[14],
        trust_fall: v[15],
        at_smooth: v[16],
        om_smooth: v[17],
    }
}
const NAMES: [&str; 18] = [
    "q_fast",
    "q_slow",
    "r",
    "q_v0",
    "q_v1",
    "gate0",
    "gate1",
    "h_max",
    "tol",
    "accel_gain",
    "raw_cap",
    "trust_rise",
    "trust_min",
    "err_smooth",
    "max_turn",
    "trust_fall",
    "at_smooth",
    "om_smooth",
];
/// (min, max) per parameter.
const RANGE: [(f64, f64); 18] = [
    (0.05, 30.0),
    (0.005, 2.0),
    (0.02, 3.0),
    (2.0, 60.0),
    (20.0, 300.0),
    (1.0, 40.0),
    (10.0, 150.0),
    (20.0, 60.0),
    (0.1, 3.0),
    (0.0, 1.5),
    (1.0, 4.0),
    (0.02, 0.6),
    (0.02, 0.6),
    (0.3, 0.95),
    (0.2, 3.0),
    (0.02, 1.0),
    (0.0, 0.98),
    (0.0, 0.98),
];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        let (a, b) = (self.next().max(1e-12), self.next());
        (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }
}

fn physik(p: Params) -> impl Fn() -> Box<dyn Verfahren> {
    move || Box::new(Physik(PhysikPredictor::with_params(1.0, p)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut train, mut test, mut mode, mut opt) = (vec![], vec![], 0, 0usize);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--train" => mode = 1,
            "--test" => mode = 2,
            "--opt" => {
                opt = args[i + 1].parse().unwrap();
                i += 1;
            }
            f => (if mode == 1 { &mut train } else { &mut test }).extend(lade(f)),
        }
        i += 1;
    }
    let cnt = |s: &[Stroke]| s.iter().map(Vec::len).sum::<usize>();
    println!(
        "Training: {} Striche / {} Punkte, Test: {} Striche / {} Punkte, Horizont {} ms",
        train.len(),
        cnt(&train),
        test.len(),
        cnt(&test),
        horizon()
    );
    let report = |name: &str, mk: &dyn Fn() -> Box<dyn Verfahren>| {
        println!("{}", evaluate(&train, mk).line(&format!("{name} [train]")));
        let mt = evaluate(&test, mk);
        println!("{}", mt.line(&format!("{name} [TEST]")));
        println!("{}", mt.bins());
    };
    report("keine Vorhersage", &|| Box::new(Nichts));
    report("gerade 2 Schritte", &|| Box::new(Gerade(vec![])));
    let m0 = train_lin(&train, 10.0, 0.0);
    DEAD.with(|c| c.set(0.6));
    GATE.with(|c| c.set([0.0, 1.0, 1.0, 0.0, 0.0]));
    for (name, b) in [
        ("beta .45 fest", [0.0, 0.0, 0.0, 0.0]),
        ("beta .65->.3 (150..500)", [0.65, 0.3, 150.0, 500.0]),
        ("beta .75->.3 (150..500)", [0.75, 0.3, 150.0, 500.0]),
        ("beta .8->.3 (100..300)", [0.8, 0.3, 100.0, 300.0]),
        ("beta .85->.4 (100..400)", [0.85, 0.4, 100.0, 400.0]),
    ] {
        BETA.with(|c| c.set(b));
        report(
            &format!("online {name}"),
            &lin_online(m0.clone(), 0.85, 0.45, 5.0, 2000.0, 8),
        );
    }
    report("PRODUKT (predict.rs)", &|| {
        Box::new(Produkt(PenPredictor::new(1.0)))
    });
    report("ADAPTIV", &|| Box::new(Adaptiv(AdaptivePredictor::new(1.))));
    let base = Params::default();
    report("Physik (Standard)", &physik(base));
    if opt > 0 {
        let mut rng = Rng(0x9E3779B97F4A7C15);
        let mut best = to_vec(&base);
        let mut best_l = evaluate(&train, &physik(from_vec(&best))).loss();
        let mut sigma = 0.25;
        for it in 0..opt {
            let mut cand = best.clone();
            let k = 1 + (rng.next() * 3.0) as usize;
            for _ in 0..k {
                let j = (rng.next() * cand.len() as f64) as usize;
                let (lo, hi) = RANGE[j];
                cand[j] = (cand[j] * (sigma * rng.gauss()).exp()).clamp(lo, hi);
            }
            let l = evaluate(&train, &physik(from_vec(&cand))).loss();
            if l < best_l {
                best_l = l;
                best = cand;
            }
            if it % 500 == 499 {
                sigma = (sigma * 0.8).max(0.04);
                println!(
                    "  Schritt {}: bester Trainingsverlust {:.4}",
                    it + 1,
                    best_l
                );
            }
        }
        let p = from_vec(&best);
        for (n, v) in NAMES.iter().zip(&best) {
            print!("{n}={v:.3} ");
        }
        println!();
        report("Physik (optimiert)", &physik(p));
        println!("{p:?}");
    }
}
