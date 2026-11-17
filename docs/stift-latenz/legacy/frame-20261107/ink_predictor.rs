//! One shared production path for pen prediction on all platforms.
//!
//! A trained context model predicts the trajectory and at the same time estimates its own error.
//! The reach depends on the time until light output of the respective frame, on the speed and
//! on this uncertainty. Raw points stay unchanged.

use std::collections::VecDeque;

#[path = "ink_horizon.rs"]
mod horizon;
use horizon::Horizon;
pub use horizon::Tuning;

const STEP: f64 = 7.5;
const K: usize = 24;
const INPUT: usize = 60;
const H1: usize = 96;
const H2: usize = 48;
const OUTPUT: usize = 12;
const HZ: [f64; 6] = [10., 20., 30., 40., 60., 80.];
pub const MAX_AHEAD_MS: f64 = 80.;
const MODEL: &[u8] = include_bytes!("ink_model.bin");
const MEAN: usize = 0;
const STD: usize = INPUT;
const W1: usize = STD + INPUT;
const B1: usize = W1 + INPUT * H1;
const W2: usize = B1 + H1;
const B2: usize = W2 + H1 * H2;
const W3: usize = B2 + H2;
const B3: usize = W3 + H2 * OUTPUT;
const PARAMS: usize = B3 + OUTPUT;
/// Expected error per horizon: linear heads on the last hidden layer, result in log(mm).
const ERROR_HEAD: usize = (H2 + 1) * HZ.len();
type Point = (f64, f64);

fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}
fn norm(a: Point) -> f64 {
    a.0.hypot(a.1)
}

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    p: Point,
    pressure: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Prediction {
    pub dx: f64,
    pub dy: f64,
    pub horizon_ms: f64,
}

/// Immutable snapshot after the last real point. Can be passed to another thread,
/// which uses it to compute the tip for its own frame without touching the predictor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trajectory {
    offsets: [Point; 6],
    /// Distance of the last real point to the model's grid point.
    lag_ms: f64,
    limit_ms: f64,
    hold_ms: f64,
    nib_ms: f64,
    fade_ms: (f64, f64),
    mm_per_unit: f64,
    live: bool,
}

impl Trajectory {
    fn offset(&self, time: f64) -> Point {
        let (mut low_t, mut low) = (0., (0., 0.));
        for (i, t) in HZ.iter().enumerate() {
            if time <= *t {
                let f = (time - low_t) / (t - low_t);
                return (
                    low.0 + (self.offsets[i].0 - low.0) * f,
                    low.1 + (self.offsets[i].1 - low.1) * f,
                );
            }
            low_t = *t;
            low = self.offsets[i];
        }
        self.offsets[5]
    }

    /// Visible lead of a frame. `age_ms`: since sampling the last point.
    /// `latency_ms`: from now until light output. This keeps the target time continuous from frame to frame,
    /// even if the digitizer's reports arrive irregularly.
    pub fn lead_ms(&self, age_ms: f64, latency_ms: f64) -> f64 {
        if !self.live
            || !age_ms.is_finite()
            || !latency_ms.is_finite()
            || latency_ms <= 0.
            || !(0. ..self.fade_ms.1).contains(&age_ms)
        {
            return 0.;
        }
        let required = age_ms.min(self.fade_ms.0) + latency_ms.max(0.);
        (required - self.hold_ms.max(self.nib_ms)).clamp(0., self.limit_ms)
            * (1. - smoothstep(age_ms, self.fade_ms.0, self.fade_ms.1))
    }

    /// Path from the last real point after `lead_ms`, in the caller's units.
    pub fn displacement(&self, lead_ms: f64) -> Point {
        if !self.live || !lead_ms.is_finite() || lead_ms <= 0. {
            return (0., 0.);
        }
        let d = sub(
            self.offset((lead_ms + self.lag_ms).min(MAX_AHEAD_MS)),
            self.offset(self.lag_ms),
        );
        if d.0.is_finite() && d.1.is_finite() {
            (d.0 / self.mm_per_unit, d.1 / self.mm_per_unit)
        } else {
            (0., 0.)
        }
    }

    pub fn prediction(&self, age_ms: f64, latency_ms: f64) -> Prediction {
        let horizon_ms = self.lead_ms(age_ms, latency_ms);
        let (dx, dy) = self.displacement(horizon_ms);
        Prediction { dx, dy, horizon_ms }
    }

    /// From this age of the last point on, the tip has disappeared.
    pub fn expiry_ms(&self) -> f64 {
        self.fade_ms.1
    }
}

/// Geometric movement context; no OCR and no reliable semantic recognition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
    Writing,
    Straight,
    Wave,
    Drawing,
}
impl MotionKind {
    fn index(self) -> usize {
        match self {
            Self::Writing => 0,
            Self::Straight => 1,
            Self::Wave => 2,
            Self::Drawing => 3,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct MotionContext {
    pub kind: MotionKind,
    pub confidence: f64,
    pub speed_mm_s: f64,
}

/// The digitizer samples evenly; the reports may arrive irregularly. The time interval therefore counts as
/// the nearest multiple of the learned period. Otherwise an error of 1 ms distorts speed and tip more than
/// any model inaccuracy. The threshold follows the measured spread: with clean hardware times a missing
/// sample is detected immediately, with jittery arrival times only at a real gap.
#[derive(Clone, Copy)]
struct Cadence {
    period: f64,
    jitter: f64,
    ahead: f64,
}

impl Default for Cadence {
    fn default() -> Self {
        Self {
            period: 7.5,
            jitter: 0.1,
            ahead: 0.,
        }
    }
}

impl Cadence {
    fn begin(&mut self) {
        self.ahead = 0.;
    }

    fn step(&mut self, dt: f64) -> f64 {
        let clean = (dt - self.period).abs();
        if dt <= self.period * 3. {
            self.jitter += 0.05 * (clean - self.jitter);
            self.period += 0.01 * (dt.clamp(1., 25.) - self.period);
        }
        self.ahead += dt;
        let guard = (self.jitter * 3.).max(self.period * 0.4);
        let steps = ((self.ahead - guard) / self.period).round().max(1.);
        let regular = steps * self.period;
        self.ahead = (self.ahead - regular).clamp(-45., 45.);
        regular
    }
}

struct Pending {
    at: Sample,
    hidden: [f32; H2],
    learning_rate: f32,
    scale: f64,
    speed: f64,
    c: f64,
    s: f64,
    next: usize,
}

// Store the length and angle once per grid segment. Context still sums the
// same window in the same order, including its thresholds for short segments.
struct Segment {
    length: f64,
    heading: f64,
    turn: f64,
}

pub struct PenPredictor {
    parameters: Vec<f32>,
    prior_head: Vec<f32>,
    error_head: Vec<f32>,
    errors: [(f64, f64); 6],
    tuning: Tuning,
    mm_per_unit: f64,
    samples: VecDeque<Sample>,
    segments: VecDeque<Segment>,
    pending: VecDeque<Pending>,
    first: Point,
    latest: Option<Sample>,
    next_grid: f64,
    total: usize,
    path_length: f64,
    context_duration: f64,
    context_length: f64,
    output: [Point; 6],
    active: bool,
    learning: bool,
    moving: bool,
    context: [f64; 4],
    speed: f64,
    horizon: Horizon,
    cadence: Cadence,
    #[cfg(feature = "ink-calibration")]
    calibration: Option<([f32; H2], [f64; 7])>,
}

impl PenPredictor {
    pub fn new(mm_per_unit: f64) -> Self {
        Self::from_model_bytes(mm_per_unit, MODEL).expect("Eingechecktes Ink-Modell ist gültig")
    }

    pub fn from_model_bytes(mm_per_unit: f64, bytes: &[u8]) -> Result<Self, String> {
        // INK1 contains only the trajectory, INK2 additionally the expected error.
        let total = match bytes.get(..4) {
            Some(b"INK1") => 24 + PARAMS * 4,
            Some(b"INK2") => 24 + (PARAMS + ERROR_HEAD) * 4,
            _ => return Err("Ungültiges Ink-Modell.".into()),
        };
        if bytes.len() != total {
            return Err("Ungültiges Ink-Modell.".into());
        }
        let dimensions: [usize; 5] = std::array::from_fn(|i| {
            u32::from_le_bytes(
                bytes[4 + i * 4..8 + i * 4]
                    .try_into()
                    .expect("Geprüfter Kopf"),
            ) as usize
        });
        if dimensions != [INPUT, H1, H2, OUTPUT, 2] {
            return Err("Nicht unterstützte Ink-Modellversion.".into());
        }
        let mut parameters: Vec<f32> = bytes[24..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        if parameters.iter().any(|p| !p.is_finite()) || parameters[STD..W1].iter().any(|p| *p <= 0.)
        {
            return Err("Ink-Modell enthält ungültige Zahlen.".into());
        }
        let error_head = parameters.split_off(PARAMS);
        let prior_head = parameters[W3..PARAMS].to_vec();
        Ok(Self {
            parameters,
            prior_head,
            error_head,
            errors: [(0., 0.); 6],
            tuning: Tuning::default(),
            mm_per_unit: valid_scale(mm_per_unit),
            samples: VecDeque::with_capacity(K + 2),
            segments: VecDeque::with_capacity(K + 1),
            pending: VecDeque::with_capacity(16),
            first: (0., 0.),
            latest: None,
            next_grid: STEP,
            total: 0,
            path_length: 0.,
            context_duration: 250.,
            context_length: 25.,
            output: [(0., 0.); 6],
            active: false,
            learning: false,
            moving: false,
            context: [0., 0., 0., 1.],
            speed: 0.,
            horizon: Horizon::default(),
            cadence: Cadence::default(),
            #[cfg(feature = "ink-calibration")]
            calibration: None,
        })
    }

    /// Causal continued learning of the output. In the replay it brought no gain and pulled the asymmetrically
    /// trained output back again; therefore off in the client.
    pub fn set_learning(&mut self, learning: bool) {
        self.learning = learning;
    }
    #[doc(hidden)]
    pub fn set_tuning(&mut self, tuning: Tuning) {
        self.tuning = tuning;
    }
    pub fn set_mm_per_unit(&mut self, scale: f64) {
        if scale.is_finite() && scale > 0. {
            self.mm_per_unit = scale;
        }
    }
    pub fn begin_stroke(&mut self) {
        self.begin(None);
    }
    /// Start time from the caller's monotonic clock, including pauses between contacts.
    pub fn begin_stroke_at(&mut self, time_ms: f64) {
        self.begin(Some(time_ms));
    }
    fn begin(&mut self, time_ms: Option<f64>) {
        self.end_stroke();
        self.horizon.begin(time_ms, &self.tuning);
        self.cadence.begin();
        self.samples.clear();
        self.segments.clear();
        self.pending.clear();
        self.latest = None;
        self.total = 0;
        self.path_length = 0.;
        self.next_grid = STEP;
        self.output = [(0., 0.); 6];
        self.active = true;
        self.moving = false;
        self.speed = 0.;
        self.context = [0., 0., 0., 1.];
        #[cfg(feature = "ink-calibration")]
        {
            self.calibration = None;
        }
    }
    pub fn end_stroke(&mut self) {
        self.end(None);
    }
    pub fn end_stroke_at(&mut self, time_ms: f64) {
        self.end(Some(time_ms));
    }
    fn end(&mut self, time_ms: Option<f64>) {
        if self.active {
            if let Some(last) = self.latest {
                self.horizon.finish(time_ms, last.t, self.path_length);
            }
            if let Some(last) = self.latest.filter(|_| self.learning) {
                self.learn_until(last, last, true);
            }
            if let Some(last) = self.samples.back().filter(|_| self.total >= 4) {
                self.context_duration += 0.35 * (last.t - self.context_duration);
                self.context_length += 0.35 * (self.path_length - self.context_length);
            }
        }
        self.active = false;
        self.pending.clear();
        self.moving = false;
        self.output = [(0., 0.); 6];
    }
    pub fn cancel(&mut self) {
        if let Some(last) = self.latest.filter(|_| self.active) {
            self.horizon.skip(last.t);
        }
        self.active = false;
        self.samples.clear();
        self.segments.clear();
        self.pending.clear();
        self.latest = None;
        self.moving = false;
        self.output = [(0., 0.); 6];
    }

    pub fn push(&mut self, dt_ms: f64, x: f64, y: f64) {
        self.push_sample(dt_ms, x, y, 0.5);
    }

    pub fn push_sample(&mut self, dt_ms: f64, x: f64, y: f64, pressure: f64) {
        let p = (x * self.mm_per_unit, y * self.mm_per_unit);
        if !p.0.is_finite() || !p.1.is_finite() || p.0.abs() > 1e12 || p.1.abs() > 1e12 {
            return;
        }
        let pressure = if pressure.is_finite() {
            pressure.clamp(0., 1.)
        } else {
            0.5
        };
        if !self.active {
            self.begin_stroke();
        }
        let Some(prev) = self.latest else {
            let first = Sample { t: 0., p, pressure };
            self.first = p;
            self.latest = Some(first);
            self.grid(first);
            return;
        };
        if !dt_ms.is_finite() || dt_ms <= 0. {
            return;
        }
        if dt_ms > 45. {
            self.cancel();
            self.begin_stroke();
            self.push_sample(0., x, y, pressure);
            return;
        }
        let dt_ms = if self.tuning.regular_clock {
            self.cadence.step(dt_ms)
        } else {
            dt_ms
        };
        self.horizon.cadence_ms += 0.15 * (dt_ms.clamp(1., 25.) - self.horizon.cadence_ms);
        let now = Sample {
            t: prev.t + dt_ms,
            p,
            pressure,
        };
        if self.learning {
            self.learn_until(prev, now, false);
        }
        self.latest = Some(now);
        while self.next_grid <= now.t + 1e-8 {
            let f = ((self.next_grid - prev.t) / dt_ms).clamp(0., 1.);
            self.grid(Sample {
                t: self.next_grid,
                p: (
                    prev.p.0 + (p.0 - prev.p.0) * f,
                    prev.p.1 + (p.1 - prev.p.1) * f,
                ),
                pressure: prev.pressure + (pressure - prev.pressure) * f,
            });
            self.next_grid += STEP;
        }
        // A confirmed standstill is not extended along the old trajectory.
        self.moving = norm(sub(now.p, prev.p)) / dt_ms >= 0.003;
    }

    fn back(&self, lag: usize) -> Sample {
        let n = self.samples.len();
        if lag < n {
            self.samples[n - 1 - lag]
        } else {
            Sample {
                t: 0.,
                p: self.first,
                pressure: self.samples.front().map_or(0.5, |p| p.pressure),
            }
        }
    }

    fn grid(&mut self, at: Sample) {
        if let Some(previous) = self.samples.back() {
            let step = sub(at.p, previous.p);
            let length = norm(step);
            self.path_length += length;
            let heading = if length > 0.05 {
                step.1.atan2(step.0)
            } else {
                0.
            };
            let turn = self
                .segments
                .back()
                .filter(|old| length > 0.05 && old.length > 0.05)
                .map_or(0., |old| {
                    (heading - old.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                        - std::f64::consts::PI
                });
            self.segments.push_back(Segment {
                length,
                heading,
                turn,
            });
        }
        self.samples.push_back(at);
        if self.samples.len() > K + 1 {
            self.samples.pop_front();
            self.segments.pop_front();
        }
        self.total += 1;
        if self.total < 4 {
            return;
        }
        let d = sub(at.p, self.back(3).p);
        let heading = d.1.atan2(d.0);
        let (s, c) = heading.sin_cos();
        let speed = norm(d) / (3. * STEP);
        let scale = (speed * 30.).max(0.5);
        self.speed = speed;
        self.context = self.context_features();
        let previous = self.back(4);
        let per_ms = |d: Point| (d.0 / (2. * STEP), d.1 / (2. * STEP));
        let recent = per_ms(sub(at.p, self.back(2).p));
        let before = per_ms(sub(self.back(2).p, self.back(4).p));
        let mut features = [0f32; INPUT];
        for k in 1..=K {
            let d = sub(self.back(k).p, at.p);
            features[2 * (k - 1)] = ((d.0 * c + d.1 * s) / scale) as f32;
            features[2 * (k - 1) + 1] = ((-d.0 * s + d.1 * c) / scale) as f32;
        }
        let extra = [
            (speed * 1000.).ln_1p() / 7.,
            at.t.ln_1p() / 7.,
            self.path_length.ln_1p() / 5.,
            norm(sub(at.p, self.first)) / self.path_length.max(0.1),
            self.context_duration.ln_1p() / 7.,
            self.context_length.ln_1p() / 5.,
            at.pressure,
            at.pressure - self.back(3).pressure,
            self.context[0],
            self.context[1],
            self.context[2],
            self.context[3],
        ];
        for (i, v) in extra.into_iter().enumerate() {
            features[K * 2 + i] = v as f32;
        }
        for (i, v) in features.iter_mut().enumerate() {
            *v = ((*v - self.parameters[MEAN + i]) / self.parameters[STD + i]).clamp(-8., 8.);
        }
        let mut first = [0f32; H1];
        let mut hidden = [0f32; H2];
        let mut out = [0f32; OUTPUT];
        layer(
            &features,
            &self.parameters[W1..B1],
            &self.parameters[B1..W2],
            &mut first,
            true,
        );
        layer(
            &first,
            &self.parameters[W2..B2],
            &self.parameters[B2..W3],
            &mut hidden,
            true,
        );
        layer(
            &hidden,
            &self.parameters[W3..B3],
            &self.parameters[B3..],
            &mut out,
            false,
        );
        for (h, t) in HZ.iter().enumerate() {
            let x = out[h * 2] as f64 * scale + speed * t;
            let y = out[h * 2 + 1] as f64 * scale;
            self.output[h] = (x * c - y * s, x * s + y * c);
        }
        let errors = (!self.error_head.is_empty()).then(|| {
            for (h, t) in HZ.iter().enumerate() {
                let weights = &self.error_head[h * (H2 + 1)..(h + 1) * (H2 + 1)];
                let log_error = weights[H2]
                    + weights[..H2]
                        .iter()
                        .zip(hidden)
                        .map(|(w, v)| w * v)
                        .sum::<f32>();
                self.errors[h] = (*t, f64::from(log_error).exp());
            }
            self.errors
        });
        self.horizon.update(
            STEP,
            at.t,
            self.path_length,
            recent,
            before,
            [at.pressure, previous.pressure],
            errors.as_ref(),
            &self.tuning,
        );
        #[cfg(feature = "ink-calibration")]
        {
            self.calibration = Some((hidden, [scale, c, s, speed, at.t, at.p.0, at.p.1]));
        }
        if self.learning {
            self.pending.push_back(Pending {
                at,
                hidden,
                learning_rate: 0.01 / (1. + hidden.iter().map(|v| v * v).sum::<f32>()),
                scale,
                speed,
                c,
                s,
                next: 0,
            });
            if self.pending.len() > 16 {
                self.pending.pop_front();
            }
        }
    }

    fn learn_until(&mut self, prev: Sample, now: Sample, ended: bool) {
        for sample in &mut self.pending {
            while sample.next < 6 && (ended || sample.at.t + HZ[sample.next] <= now.t) {
                let h = sample.next;
                let deadline = sample.at.t + HZ[h];
                if ended || deadline >= prev.t {
                    let f = if ended {
                        1.
                    } else {
                        ((deadline - prev.t) / (now.t - prev.t)).clamp(0., 1.)
                    };
                    let p = (
                        prev.p.0 + (now.p.0 - prev.p.0) * f,
                        prev.p.1 + (now.p.1 - prev.p.1) * f,
                    );
                    let d = sub(p, sample.at.p);
                    let target = [
                        (d.0 * sample.c + d.1 * sample.s - sample.speed * HZ[h]) / sample.scale,
                        (-d.0 * sample.s + d.1 * sample.c) / sample.scale,
                    ];
                    for (axis, t) in target.into_iter().enumerate() {
                        let j = h * 2 + axis;
                        // Learn with TODAY's head: the error of back then belongs to the evaluation,
                        // not as a stale gradient onto weights that have changed in the meantime.
                        let current = self.parameters[B3 + j]
                            + sample
                                .hidden
                                .iter()
                                .enumerate()
                                .map(|(k, v)| v * self.parameters[W3 + k * OUTPUT + j])
                                .sum::<f32>();
                        let error = (current - t as f32).clamp(-2., 2.);
                        let rate = sample.learning_rate;
                        for k in 0..H2 {
                            let i = W3 + k * OUTPUT + j;
                            let prior = self.prior_head[k * OUTPUT + j];
                            self.parameters[i] = (self.parameters[i]
                                - rate * error * sample.hidden[k])
                                .clamp(prior - 0.15, prior + 0.15);
                        }
                        let prior = self.prior_head[H2 * OUTPUT + j];
                        self.parameters[B3 + j] = (self.parameters[B3 + j] - rate * error)
                            .clamp(prior - 0.15, prior + 0.15);
                    }
                }
                sample.next += 1;
            }
        }
        while self.pending.front().is_some_and(|p| p.next == 6) {
            self.pending.pop_front();
        }
    }

    /// Regular time of the last point since contact start, for [`crate::ink_input::ClockSync`].
    pub fn sample_time_ms(&self) -> f64 {
        self.latest.map_or(0., |p| p.t)
    }

    /// Snapshot for the per-frame query, also from another thread.
    pub fn trajectory(&self) -> Trajectory {
        let live = self.active && self.moving && self.total >= 4;
        Trajectory {
            offsets: self.output,
            lag_ms: self.latest.map_or(0., |p| p.t - self.back(0).t),
            limit_ms: self.horizon.limit,
            hold_ms: self.horizon.hold_ms(&self.tuning),
            nib_ms: self.tuning.nib_mm / self.speed.max(1e-3),
            fade_ms: self.tuning.fade_ms,
            mm_per_unit: self.mm_per_unit,
            live,
        }
    }

    /// Tip for a specific frame, see [`Trajectory::lead_ms`].
    pub fn frame_tip(&self, age_ms: f64, latency_ms: f64) -> Prediction {
        self.trajectory().prediction(age_ms, latency_ms)
    }

    /// Lead when `wanted` milliseconds until light output have to be compensated.
    pub fn horizon_limit(&self, wanted: f64) -> f64 {
        self.trajectory().lead_ms(0., wanted)
    }
    pub fn horizon_limit_at(&self, wanted: f64, age_ms: f64) -> f64 {
        self.trajectory().lead_ms(age_ms, wanted)
    }
    /// Age of the last real point from which the tip has disappeared.
    pub fn expiry_ms(&self) -> f64 {
        self.tuning.fade_ms.1
    }
    pub fn prediction(&self, wanted: f64) -> Prediction {
        self.trajectory().prediction(0., wanted)
    }

    /// Raw model output for a fixed lead, independent of the reach rule.
    pub fn displacement(&self, ahead: f64) -> Option<Point> {
        if !ahead.is_finite() || !self.active || self.total < 4 {
            return None;
        }
        Some(self.trajectory().displacement(ahead.max(0.)))
    }

    fn model_kind(&self) -> MotionKind {
        let i = (0..4)
            .max_by(|&a, &b| self.context[a].total_cmp(&self.context[b]))
            .unwrap_or(3);
        [
            MotionKind::Writing,
            MotionKind::Straight,
            MotionKind::Wave,
            MotionKind::Drawing,
        ][i]
    }
    pub fn motion_context(&self) -> MotionContext {
        let kind = if self.horizon.writing {
            MotionKind::Writing
        } else {
            self.model_kind()
        };
        MotionContext {
            kind,
            confidence: self.context[kind.index()],
            speed_mm_s: self.speed * 1000.,
        }
    }

    /// Causal state for the optional offline training export.
    #[cfg(feature = "ink-calibration")]
    #[doc(hidden)]
    pub fn calibration_grid(&self) -> Option<([f32; H2], [f64; 7])> {
        self.calibration
    }

    fn context_features(&self) -> [f64; 4] {
        let mut path = 0.;
        let mut total_turn = 0.;
        let mut flips = 0.;
        let mut last_sign = 0.;
        for (i, step) in self.segments.iter().enumerate() {
            path += step.length;
            // The turn into the oldest segment started outside this window.
            if i > 0 {
                let turn = step.turn;
                total_turn += turn.abs();
                if turn.abs() > 0.08 {
                    let sign = turn.signum();
                    if sign * last_sign < 0. {
                        flips += 1.;
                    }
                    last_sign = sign;
                }
            }
        }
        let chord = self
            .samples
            .front()
            .map_or(0., |p| norm(sub(self.back(0).p, p.p)));
        let straight = chord / path.max(0.001);
        let mut line = smoothstep(straight, 0.88, 0.99)
            * smoothstep(self.back(0).t, 80., 220.)
            * smoothstep(path, 6., 20.);
        let mut wave = smoothstep(flips, 1., 3.)
            * smoothstep(straight, 0.15, 0.55)
            * smoothstep(total_turn, 1., 2.5)
            * (1. - line);
        let short = (1. - smoothstep(self.context_duration, 100., 500.))
            * (1. - smoothstep(self.context_length, 6., 30.));
        let writing = short * (1. - line) * (1. - wave * 0.6);
        line *= 1. - writing;
        wave *= 1. - writing;
        let free = (1. - writing - line - wave).max(0.);
        let sum = writing + line + wave + free;
        [writing / sum, line / sum, wave / sum, free / sum]
    }
}

fn smoothstep(x: f64, lo: f64, hi: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn layer<const N: usize>(
    input: &[f32],
    weights: &[f32],
    bias: &[f32],
    out: &mut [f32; N],
    activate: bool,
) {
    out.copy_from_slice(bias);
    let (rows, rest) = weights.as_chunks::<N>();
    debug_assert!(rest.is_empty() && rows.len() == input.len());
    for (value, row) in input.iter().zip(rows) {
        for (o, weight) in out.iter_mut().zip(row) {
            *o += value * weight;
        }
    }
    if activate {
        for o in out {
            *o = o.tanh();
        }
    }
}
fn valid_scale(v: f64) -> f64 {
    if v.is_finite() && v > 0. {
        v
    } else {
        1.
    }
}
