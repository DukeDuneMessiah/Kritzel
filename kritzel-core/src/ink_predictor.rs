//! One shared production path for pen prediction on all platforms.
//!
//! A trained network predicts the path and at the same time estimates its own error. It knows the last points,
//! the hover movement before touchdown, the length and kind of the current stroke and the style of the last strokes.
//! The reach depends on the time until the respective frame emits light, on the speed and on
//! this uncertainty. Raw points stay unchanged.

use std::collections::VecDeque;

#[path = "ink_horizon.rs"]
mod horizon;
use horizon::Horizon;
pub use horizon::Tuning;

const STEP: f64 = 7.5;
/// Fine history: 24 grid points, i.e. 180 ms.
const K: usize = 24;
const SPEED_WINDOWS: [usize; 5] = [1, 2, 6, 12, 24];
pub const INPUT: usize = K * 2 + 12 + 13;
const H1: usize = 128;
const H2: usize = 64;
const OUTPUT: usize = 12;
const HZ: [f64; 6] = [10., 20., 30., 40., 60., 80.];
pub const MAX_AHEAD_MS: f64 = 80.;
const MODEL: &[u8] = include_bytes!("ink_model.bin");
const MEAN: usize = 0;
const STD: usize = INPUT;
const NETS_AT: usize = STD + INPUT;
// Within one network.
const W1: usize = 0;
const B1: usize = W1 + INPUT * H1;
const W2: usize = B1 + H1;
const B2: usize = W2 + H1 * H2;
const W3: usize = B2 + H2;
const B3: usize = W3 + H2 * OUTPUT;
const NET: usize = B3 + OUTPUT;
const MAX_NETS: usize = 8;
/// Two linear heads per horizon, result in log(mm): expected total error and expected spread
/// along the path. They see the last hidden layer and how far apart the networks are.
const HEAD: usize = H2 + 2;
const ERROR_HEADS: usize = HEAD * HZ.len() * 2;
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

/// Immutable state after the last real point. Can be passed to another thread,
/// which uses it to compute the tip for its own frame without touching the predictor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trajectory {
    offsets: [Point; 6],
    /// The same path without the deduction for uncertainty. It shows where the pen most likely is.
    likely: [Point; 6],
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
    fn interpolate(table: &[Point; 6], time: f64) -> Point {
        let (mut low_t, mut low) = (0., (0., 0.));
        for (i, t) in HZ.iter().enumerate() {
            if time <= *t {
                let f = (time - low_t) / (t - low_t);
                return (
                    low.0 + (table[i].0 - low.0) * f,
                    low.1 + (table[i].1 - low.1) * f,
                );
            }
            low_t = *t;
            low = table[i];
        }
        table[5]
    }

    fn fade(&self, age_ms: f64) -> Option<f64> {
        (self.live && age_ms.is_finite() && (0. ..self.fade_ms.1).contains(&age_ms))
            .then(|| 1. - smoothstep(age_ms, self.fade_ms.0, self.fade_ms.1))
    }

    /// Visible lead of a frame. `age_ms`: since the last point was sampled.
    /// `latency_ms`: from now until light output. That way the target time stays continuous from frame to frame,
    /// even if the digitizer's reports arrive irregularly.
    pub fn lead_ms(&self, age_ms: f64, latency_ms: f64) -> f64 {
        self.reach_ms(age_ms, latency_ms).min(self.limit_ms)
    }

    /// Like `lead_ms`, but without the limit from the model uncertainty: up to the likely position of the pen.
    pub fn reach_ms(&self, age_ms: f64, latency_ms: f64) -> f64 {
        let Some(fade) = self.fade(age_ms) else {
            return 0.;
        };
        if !latency_ms.is_finite() || latency_ms <= 0. {
            return 0.;
        }
        let required = age_ms.min(self.fade_ms.0) + latency_ms;
        (required - self.hold_ms.max(self.nib_ms)).clamp(0., MAX_AHEAD_MS) * fade
    }

    fn along(&self, table: &[Point; 6], lead_ms: f64) -> Point {
        if !self.live || !lead_ms.is_finite() || lead_ms <= 0. {
            return (0., 0.);
        }
        let d = sub(
            Self::interpolate(table, (lead_ms + self.lag_ms).min(MAX_AHEAD_MS)),
            Self::interpolate(table, self.lag_ms),
        );
        if d.0.is_finite() && d.1.is_finite() {
            (d.0 / self.mm_per_unit, d.1 / self.mm_per_unit)
        } else {
            (0., 0.)
        }
    }

    /// Path from the last real point after `lead_ms`, in the caller's units. Cautious path.
    pub fn displacement(&self, lead_ms: f64) -> Point {
        self.along(&self.offsets, lead_ms)
    }

    /// Like `displacement`, but without the deduction for uncertainty.
    pub fn likely_displacement(&self, lead_ms: f64) -> Point {
        self.along(&self.likely, lead_ms)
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

/// Geometric motion context; no OCR and no reliable semantic recognition.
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

/// The digitizer samples evenly, but the reports may arrive irregularly. The time gap therefore counts as
/// the nearest multiple of the learned period. Otherwise an error of 1 ms distorts speed and tip more
/// than any model inaccuracy. The threshold follows the measured spread: with clean hardware times
/// a missing sample is detected immediately, with jittery arrival times only at a real gap.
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

// Store the length and angle once per grid segment. Context still sums the
// same window in the same order, including its thresholds for short segments.
struct Segment {
    length: f64,
    heading: f64,
    turn: f64,
}

/// Hover points before touchdown. They provide direction and speed already for the first contact point.
#[derive(Default)]
struct Hover {
    points: VecDeque<(f64, Point)>,
    clock: f64,
}

impl Hover {
    fn push(&mut self, dt_ms: f64, p: Point) {
        if !dt_ms.is_finite() || !(0. ..=45.).contains(&dt_ms) {
            self.points.clear();
            self.clock = 0.;
        } else {
            self.clock += dt_ms;
        }
        if self.points.len() == K + 2 {
            self.points.pop_front();
        }
        self.points.push_back((self.clock, p));
    }

    /// Position `back_ms` before the most recent hover point.
    fn at(&self, back_ms: f64) -> Option<Point> {
        let target = self.clock - back_ms;
        let mut newer = *self.points.back()?;
        for &older in self.points.iter().rev().skip(1) {
            if older.0 <= target {
                let f = (target - older.0) / (newer.0 - older.0).max(1e-6);
                return Some((
                    older.1 .0 + (newer.1 .0 - older.1 .0) * f,
                    older.1 .1 + (newer.1 .1 - older.1 .1) * f,
                ));
            }
            newer = older;
        }
        (back_ms <= 0.).then_some(newer.1)
    }
}

pub struct PenPredictor {
    /// Input scaling and the weights of all networks. Several networks average out their random errors.
    parameters: Vec<f32>,
    nets: usize,
    error_heads: Vec<f32>,
    /// Expected error in mm per model horizon. For display and comparison.
    errors: [f64; 6],
    tuning: Tuning,
    mm_per_unit: f64,
    samples: VecDeque<Sample>,
    segments: VecDeque<Segment>,
    hover: Hover,
    hover_steps: usize,
    first: Point,
    latest: Option<Sample>,
    next_grid: f64,
    total: usize,
    path_length: f64,
    context_duration: f64,
    context_length: f64,
    output: [Point; 6],
    likely: [Point; 6],
    active: bool,
    moving: bool,
    context: [f64; 4],
    speed: f64,
    horizon: Horizon,
    cadence: Cadence,
    #[cfg(feature = "ink-calibration")]
    calibration: Option<([f32; INPUT], [f64; 7])>,
}

impl PenPredictor {
    pub fn new(mm_per_unit: f64) -> Self {
        Self::from_model_bytes(mm_per_unit, MODEL).expect("Eingechecktes Ink-Modell ist gültig")
    }

    /// Only for the training export: the features do not depend on the weights.
    #[cfg(feature = "ink-calibration")]
    #[doc(hidden)]
    pub fn for_export(mm_per_unit: f64) -> Self {
        let mut parameters = vec![0f32; NETS_AT + NET];
        parameters[STD..NETS_AT].fill(1.);
        Self::with_parameters(mm_per_unit, parameters, 1)
    }

    pub fn from_model_bytes(mm_per_unit: f64, bytes: &[u8]) -> Result<Self, String> {
        if bytes.get(..4) != Some(b"INK3") || bytes.len() < 24 {
            return Err("Ungültiges Ink-Modell.".into());
        }
        let dimensions: [usize; 5] = std::array::from_fn(|i| {
            u32::from_le_bytes(
                bytes[4 + i * 4..8 + i * 4]
                    .try_into()
                    .expect("Geprüfter Kopf"),
            ) as usize
        });
        let [inputs, first, second, output, nets] = dimensions;
        if [inputs, first, second, output] != [INPUT, H1, H2, OUTPUT]
            || !(1..=MAX_NETS).contains(&nets)
            || bytes.len() != 24 + (NETS_AT + NET * nets + ERROR_HEADS) * 4
        {
            return Err("Nicht unterstützte Ink-Modellversion.".into());
        }
        let parameters: Vec<f32> = bytes[24..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        if parameters.iter().any(|p| !p.is_finite())
            || parameters[STD..NETS_AT].iter().any(|p| *p <= 0.)
        {
            return Err("Ink-Modell enthält ungültige Zahlen.".into());
        }
        Ok(Self::with_parameters(mm_per_unit, parameters, nets))
    }

    fn with_parameters(mm_per_unit: f64, mut parameters: Vec<f32>, nets: usize) -> Self {
        let error_heads = parameters.split_off(NETS_AT + NET * nets);
        Self {
            parameters,
            nets,
            error_heads,
            errors: [0.; 6],
            tuning: Tuning::default(),
            mm_per_unit: valid_scale(mm_per_unit),
            samples: VecDeque::with_capacity(K + 2),
            segments: VecDeque::with_capacity(K + 1),
            hover: Hover::default(),
            hover_steps: 0,
            first: (0., 0.),
            latest: None,
            next_grid: STEP,
            total: 0,
            path_length: 0.,
            context_duration: 250.,
            context_length: 25.,
            output: [(0., 0.); 6],
            likely: [(0., 0.); 6],
            active: false,
            moving: false,
            context: [0., 0., 0., 1.],
            speed: 0.,
            horizon: Horizon::default(),
            cadence: Cadence::default(),
            #[cfg(feature = "ink-calibration")]
            calibration: None,
        }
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
        self.hover_steps = 0;
        self.latest = None;
        self.total = 0;
        self.path_length = 0.;
        self.next_grid = STEP;
        self.output = [(0., 0.); 6];
        self.likely = [(0., 0.); 6];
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
            if let Some(last) = self.samples.back().filter(|_| self.total >= 4) {
                self.context_duration += 0.35 * (last.t - self.context_duration);
                self.context_length += 0.35 * (self.path_length - self.context_length);
            }
            // The hover movement after lift-off belongs to the next stroke.
            self.hover = Hover::default();
        }
        self.active = false;
        self.moving = false;
        self.output = [(0., 0.); 6];
        self.likely = [(0., 0.); 6];
    }
    pub fn cancel(&mut self) {
        if let Some(last) = self.latest.filter(|_| self.active) {
            self.horizon.skip(last.t);
        }
        self.active = false;
        self.samples.clear();
        self.segments.clear();
        self.hover = Hover::default();
        self.hover_steps = 0;
        self.latest = None;
        self.moving = false;
        self.output = [(0., 0.); 6];
        self.likely = [(0., 0.); 6];
    }

    /// Pen position without contact. Optional: without hover data the prediction only starts after a few points.
    pub fn push_hover(&mut self, dt_ms: f64, x: f64, y: f64) {
        let p = (x * self.mm_per_unit, y * self.mm_per_unit);
        if p.0.is_finite() && p.1.is_finite() && p.0.abs() <= 1e12 && p.1.abs() <= 1e12 {
            self.hover.push(dt_ms, p);
        }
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
            self.seed_from_hover(p);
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
        // A confirmed standstill is not extended along the old path.
        self.moving = norm(sub(now.p, prev.p)) / dt_ms >= 0.003;
    }

    /// Puts the hover movement onto the time grid as history, backwards from touchdown.
    fn seed_from_hover(&mut self, touch: Point) {
        if self.tuning.ignore_hover {
            return;
        }
        let mut older = Vec::with_capacity(K);
        for k in 0..K {
            let Some(p) = self.hover.at(k as f64 * STEP) else {
                break;
            };
            older.push(p);
        }
        // A hover point far away does not belong to this contact.
        if older.first().is_none_or(|p| norm(sub(*p, touch)) > 6.) {
            return;
        }
        for (k, p) in older.iter().enumerate().rev() {
            self.append(
                Sample {
                    t: -((k + 1) as f64) * STEP,
                    p: *p,
                    pressure: 0.,
                },
                false,
            );
        }
        self.hover_steps = older.len();
        if let [newest, next, ..] = older.as_slice() {
            self.moving = norm(sub(*newest, *next)) / STEP >= 0.003;
        }
    }

    fn back(&self, lag: usize) -> Sample {
        let n = self.samples.len();
        if lag < n {
            self.samples[n - 1 - lag]
        } else {
            self.samples.front().copied().unwrap_or(Sample {
                t: 0.,
                p: self.first,
                pressure: 0.5,
            })
        }
    }

    /// New grid point in history and segments. The length only counts in contact.
    fn append(&mut self, at: Sample, contact: bool) {
        if let Some(previous) = self.samples.back() {
            let step = sub(at.p, previous.p);
            let length = norm(step);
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
            if contact {
                self.path_length += length;
            }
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
    }

    fn grid(&mut self, at: Sample) {
        self.append(at, true);
        self.total += 1;
        if self.total + self.hover_steps < 4 {
            return;
        }
        let d = sub(at.p, self.back(3).p);
        let heading = d.1.atan2(d.0);
        let (s, c) = heading.sin_cos();
        let speed = norm(d) / (3. * STEP);
        let scale = (speed * 30.).max(0.5);
        self.speed = speed;
        self.context = self.context_features();
        let features = self.features(at, heading, speed, scale);
        #[cfg(feature = "ink-calibration")]
        {
            self.calibration = Some((features, [scale, c, s, speed, at.t, at.p.0, at.p.1]));
        }
        let mut normalized = features;
        for (i, v) in normalized.iter_mut().enumerate() {
            *v = ((*v - self.parameters[MEAN + i]) / self.parameters[STD + i]).clamp(-8., 8.);
        }
        let mut first = [0f32; H1];
        let mut hidden = [0f32; H2];
        let mut first_hidden = [0f32; H2];
        let mut outs = [[0f32; OUTPUT]; MAX_NETS];
        for (net, result) in outs.iter_mut().enumerate().take(self.nets) {
            let weights = &self.parameters[NETS_AT + NET * net..NETS_AT + NET * (net + 1)];
            layer(
                &normalized,
                &weights[W1..B1],
                &weights[B1..W2],
                &mut first,
                true,
            );
            layer(
                &first,
                &weights[W2..B2],
                &weights[B2..W3],
                &mut hidden,
                true,
            );
            layer(&hidden, &weights[W3..B3], &weights[B3..], result, false);
            if net == 0 {
                first_hidden = hidden;
            }
        }
        let share = 1. / self.nets as f32;
        let mut out = [0f32; OUTPUT];
        for net in &outs[..self.nets] {
            for (o, v) in out.iter_mut().zip(net) {
                *o += v * share;
            }
        }
        // Where the networks disagree, the movement is hard to predict.
        let mut spread = [0f64; 6];
        for (h, value) in spread.iter_mut().enumerate() {
            let sum: f32 = outs[..self.nets]
                .iter()
                .map(|net| {
                    let (x, y) = (net[h * 2] - out[h * 2], net[h * 2 + 1] - out[h * 2 + 1]);
                    x * x + y * y
                })
                .sum();
            *value = f64::from((sum * share).sqrt()) * scale;
        }
        let head = |index: usize, h: usize| -> f64 {
            let weights = &self.error_heads[index * HEAD..(index + 1) * HEAD];
            let log = f64::from(
                weights[H2] * ((spread[h] + 0.03) as f32).ln()
                    + weights[H2 + 1]
                    + weights[..H2]
                        .iter()
                        .zip(first_hidden)
                        .map(|(w, v)| w * v)
                        .sum::<f32>(),
            );
            log.exp()
        };
        let trained = !self.error_heads.is_empty();
        let mut radius: f64 = 0.;
        for (h, t) in HZ.iter().enumerate() {
            let x = out[h * 2] as f64 * scale + speed * t;
            let y = out[h * 2 + 1] as f64 * scale;
            self.likely[h] = (x * c - y * s, x * s + y * c);
            // Only the uncertain part is deducted. With a confident path the full length stays.
            let doubt = if trained { head(h + 6, h) } else { 0. };
            let length = x.hypot(y);
            let kept = (length - self.tuning.doubt * doubt)
                .max(radius.min(length))
                .max(0.);
            radius = kept;
            let f = if length > 1e-9 { kept / length } else { 0. };
            self.output[h] = ((x * c - y * s) * f, (x * s + y * c) * f);
            if trained {
                self.errors[h] = head(h, h);
            }
        }
        let recent = sub(at.p, self.back(2).p);
        let recent = (recent.0 / (2. * STEP), recent.1 / (2. * STEP));
        self.horizon.update(
            STEP,
            at.t,
            self.path_length,
            recent,
            [at.pressure, self.back(4).pressure],
            self.hover_steps >= 4,
            &self.tuning,
        );
    }

    /// Everything the network learns about the movement. The order is part of the model format.
    fn features(&self, at: Sample, heading: f64, speed: f64, scale: f64) -> [f32; INPUT] {
        let (s, c) = heading.sin_cos();
        let rotate = |d: Point| (d.0 * c + d.1 * s, -d.0 * s + d.1 * c);
        let mut f = [0f32; INPUT];
        let mut n = 0;
        let mut put = |v: f64| {
            f[n] = v as f32;
            n += 1;
        };
        // History in the direction of travel, normalized to the speed.
        for k in 1..=K {
            let d = rotate(sub(self.back(k).p, at.p));
            put(d.0 / scale);
            put(d.1 / scale);
        }
        // Speed, time, path, pressure and rough kind of movement.
        put((speed * 1000.).ln_1p() / 7.);
        put(at.t.max(0.).ln_1p() / 7.);
        put(self.path_length.ln_1p() / 5.);
        put(norm(sub(at.p, self.first)) / self.path_length.max(0.1));
        put(self.context_duration.ln_1p() / 7.);
        put(self.context_length.ln_1p() / 5.);
        put(at.pressure);
        put(at.pressure - self.back(3).pressure);
        for v in self.context {
            put(v);
        }
        // Speed history and curvature on several time scales.
        let window_speed = |k: usize| norm(sub(at.p, self.back(k).p)) / (k as f64 * STEP);
        for k in SPEED_WINDOWS {
            put((window_speed(k) * 1000.).ln_1p() / 7.);
        }
        let v3 = sub(at.p, self.back(3).p);
        let v6 = sub(self.back(3).p, self.back(6).p);
        let v9 = sub(self.back(6).p, self.back(9).p);
        let v12 = sub(self.back(9).p, self.back(12).p);
        put((norm(v3) - norm(v6)) / (3. * STEP) * 30. / scale);
        put((norm(v6) - norm(v9)) / (3. * STEP) * 30. / scale);
        for (a, b) in [(v3, v6), (v6, v9), (v9, v12)] {
            let base = norm(a) * norm(b);
            if base > 1e-6 {
                put((a.0 * b.0 + a.1 * b.1) / base);
                put((a.0 * b.1 - a.1 * b.0) / base);
            } else {
                put(1.);
                put(0.);
            }
        }
        debug_assert_eq!(n, INPUT);
        f
    }

    /// Expected error in mm at the model horizons 10, 20, 30, 40, 60 and 80 ms.
    pub fn expected_errors_mm(&self) -> [f64; 6] {
        self.errors
    }

    /// Regular time of the last point since contact start, for [`crate::ink_input::ClockSync`].
    pub fn sample_time_ms(&self) -> f64 {
        self.latest.map_or(0., |p| p.t)
    }

    /// State for the per-frame query, also from another thread.
    pub fn trajectory(&self) -> Trajectory {
        let live = self.active && self.moving && self.total + self.hover_steps >= 4;
        Trajectory {
            offsets: self.output,
            likely: self.likely,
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

    /// Lead when `wanted` milliseconds until light output need to be compensated.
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

    /// Raw output of the model for a fixed lead, independent of the reach rule.
    pub fn displacement(&self, ahead: f64) -> Option<Point> {
        if !ahead.is_finite() || !self.active || self.total + self.hover_steps < 4 {
            return None;
        }
        Some(self.trajectory().likely_displacement(ahead.max(0.)))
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
    pub fn calibration_grid(&self) -> Option<([f32; INPUT], [f64; 7])> {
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
        let chord = norm(sub(self.back(0).p, self.back(K).p));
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
