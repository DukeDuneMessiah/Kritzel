//! Parametric continuous-time signals on linear diagram axes.
use crate::wave::Wave;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

pub const MAX_SIGNALS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Sine,
    Dirac,
    Step,
    Pulse,
    Square,
    Triangle,
    Ramp,
    Exponential,
}

/// u = (t - delay) / scale. Negative scale reverses time. Durations and periods refer to u.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Signal {
    pub kind: Kind,
    pub amplitude: f64,
    pub delay: f64,
    pub scale: f64,
    pub width: f64,
    pub period: f64,
    pub phase: f64,
    pub offset: f64,
    pub slope: f64,
    /// Duration of a captured wave, in units of u. Presets continue across the plot.
    pub duration: Option<f64>,
}

impl Default for Signal {
    fn default() -> Self {
        Self {
            kind: Kind::Sine,
            amplitude: 1.0,
            delay: 0.0,
            scale: 1.0,
            width: 1.0,
            period: 2.0,
            phase: 0.0,
            offset: 0.0,
            slope: 0.0,
            duration: None,
        }
    }
}

/// A captured pen trace in axis units. The original ink stays available when changing the chart style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    pub source: Signal,
    pub points: Vec<[f64; 2]>,
    pub color: i64,
    pub width: f64,
}

impl Trace {
    pub fn capture(wave: Wave, points: &[[f64; 2]], color: i64, width: f64) -> Option<Self> {
        let wave = wave.left_to_right();
        let source = Signal::from_wave(wave);
        if !source.valid() || !width.is_finite() || width <= 0.0 {
            return None;
        }
        let stride = points.len().div_ceil(512).max(1);
        let points = points
            .iter()
            .step_by(stride)
            .chain(
                points
                    .last()
                    .filter(|_| !points.len().saturating_sub(1).is_multiple_of(stride)),
            )
            .filter(|p| p.iter().all(|v| v.is_finite()))
            .map(|[x, y]| {
                [
                    (x - wave.start) / wave.period,
                    (wave.middle - y) / wave.amplitude,
                ]
            })
            .collect::<Vec<_>>();
        (points.len() >= 2).then_some(Self {
            source,
            points,
            color,
            width,
        })
    }

    /// Position and amplitude edits carry the ink along. A new analytic shape uses the renderer's sketch style.
    pub fn for_signal(&self, s: Signal) -> Option<Vec<[f64; 2]>> {
        let base = self.source;
        if s.kind != Kind::Sine
            || s.phase != base.phase
            || s.duration != base.duration
            || s.period != base.period
            || s.slope != base.slope
            || self.points.len() > 513
        {
            return None;
        }
        Some(
            self.points
                .iter()
                .map(|&[t, y]| {
                    let slope = base.slope * t;
                    [
                        s.delay + s.scale * t,
                        (y - slope) * s.amplitude + slope + s.offset,
                    ]
                })
                .collect(),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Correlation {
    /// Which component moves. The other components form x(t).
    pub reference: usize,
    pub lag: f64,
}

impl Correlation {
    pub fn shifted(self, signals: &[Signal]) -> Option<Signal> {
        let mut y = *signals.get(self.reference)?;
        y.delay += self.lag;
        y.valid().then_some(y)
    }

    /// Plot lag against correlation for combinations of rectangular and triangular pulses.
    /// Their edge alignments are included even when a uniform sample would miss a narrow pulse.
    pub fn sweep(self, signals: &[Signal]) -> Option<Vec<[f64; 2]>> {
        if signals.len() < 2
            || signals
                .iter()
                .any(|s| !matches!(s.kind, Kind::Pulse | Kind::Triangle))
        {
            return None;
        }
        let reference = *signals.get(self.reference)?;
        let (a, b) = reference.support()?;
        let y = [a, (a + b) / 2.0, b];
        let mut lags = Vec::new();
        for (_, signal) in signals
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.reference)
        {
            let (a, b) = signal.support()?;
            for t in [a, (a + b) / 2.0, b] {
                lags.extend(y.map(|q| t - q));
            }
        }
        lags.sort_by(f64::total_cmp);
        let (min, max) = (*lags.first()?, *lags.last()?);
        let width = max - min;
        lags.extend((0..=48).map(|i| min + width * f64::from(i) / 48.0));
        lags.extend([min - width * 0.05, max + width * 0.05]);
        lags.sort_by(f64::total_cmp);
        lags.dedup();
        Some(
            lags.into_iter()
                .filter_map(|lag| {
                    let (_, value) = Self { lag, ..self }.product(signals)?;
                    Some([lag, value])
                })
                .collect(),
        )
    }

    /// Continuous correlation using x(t)y(t−lag). For finite piecewise linear signals the integral is exact.
    /// Smooth captured waves are integrated using their existing bounded sampling.
    pub fn product(self, signals: &[Signal]) -> Option<(Vec<[f64; 2]>, f64)> {
        let y = self.shifted(signals)?;
        let (lo, hi) = y.support()?;
        if signals.len() < 2 {
            return None;
        }
        let mut xs = Vec::new();
        for (_, x) in signals
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.reference)
        {
            let (start, end) = x.support()?;
            if start < hi && end > lo {
                xs.push(x.points(lo, hi));
            }
        }
        let x = sum_paths(xs.into_iter(), lo, hi);
        let mut y = y.points(lo, hi);
        if y.first()?.first()? > y.last()?.first()? {
            y.reverse();
        }
        let mut times: Vec<_> = x.iter().chain(&y).map(|p| p[0]).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let mut points = Vec::new();
        let mut integral = 0.0;
        for interval in times.windows(2) {
            let (a, b) = (interval[0], interval[1]);
            let (xa, xb) = (limits(&x, a).1, limits(&x, b).0);
            let (ya, yb) = (limits(&y, a).1, limits(&y, b).0);
            let mid = (xa + xb) * (ya + yb) / 4.0;
            let ends = [xa * ya, xb * yb];
            // Simpson is exact for the product of two linear stretches within this interval.
            integral += (b - a) * (ends[0] + 4.0 * mid + ends[1]) / 6.0;
            points.extend([[a, ends[0]], [(a + b) / 2.0, mid], [b, ends[1]]]);
        }
        if let Some(first) = points.first().copied() {
            points.insert(0, [first[0], 0.0]);
        }
        if let Some(last) = points.last().copied() {
            points.push([last[0], 0.0]);
        }
        Some((points, integral))
    }
}

impl Signal {
    /// A sketch sets the relative proportions. Its first period and amplitude define the initial axis units.
    pub fn from_wave(wave: Wave) -> Self {
        let wave = wave.left_to_right();
        Self {
            period: 1.0,
            phase: wave.math_phase_degrees(),
            slope: -wave.slope * wave.period / wave.amplitude,
            duration: Some(wave.periods()),
            ..Self::default()
        }
    }

    /// Fit a single, explicitly selected ink stroke using the same recognition as draw-and-hold.
    pub fn wave_from_ink(points: &[[f64; 3]]) -> Option<Wave> {
        let curve = crate::curve_shapes::recognize_wave(points)
            .or_else(|| crate::curve_shapes::recognize_hand_wave(points))?;
        Wave::from_curve(&curve.points)
    }

    pub fn valid(self) -> bool {
        [
            self.amplitude,
            self.delay,
            self.scale,
            self.width,
            self.period,
            self.phase,
            self.offset,
            self.slope,
        ]
        .into_iter()
        .all(|v| v.is_finite() && v.abs() <= 1e6)
            && self.scale.abs() >= 1e-6
            && self.period >= 1e-6
            && self.width >= 1e-6
            && (self.kind != Kind::Square || self.width < self.period)
            && self.duration.is_none_or(|v| (1e-6..=1e6).contains(&v))
    }

    fn support(self) -> Option<(f64, f64)> {
        if !self.valid() {
            return None;
        }
        let width = match self.kind {
            Kind::Pulse | Kind::Triangle if self.offset == 0.0 && self.slope == 0.0 => self.width,
            Kind::Sine => self.duration?,
            _ => return None,
        };
        let end = self.delay + self.scale * width;
        Some((self.delay.min(end), self.delay.max(end)))
    }

    /// x(-t), reflected about the time origin. A subsequent delay adds to the new origin.
    pub fn reflected(self) -> Self {
        Self {
            delay: -self.delay,
            scale: -self.scale,
            ..self
        }
    }

    /// The coefficient of delta(t - delay), including the scaling law for delta.
    pub fn impulse_weight(self) -> f64 {
        self.amplitude * self.scale.abs()
    }

    fn value(self, u: f64, middle: f64) -> f64 {
        use Kind::*;
        let value = match self.kind {
            Sine => (TAU * (u / self.period + self.phase / 360.0)).sin(),
            Step => f64::from(middle >= 0.0),
            Pulse => f64::from((0.0..self.width).contains(&middle)),
            Square => {
                let cycle = (middle / self.period).floor();
                f64::from(middle - cycle * self.period < self.width)
            }
            Triangle => (1.0 - (2.0 * u / self.width - 1.0).abs()).max(0.0),
            Ramp => u.max(0.0),
            Exponential => {
                if middle < 0.0 {
                    0.0
                } else {
                    (-u / self.width).exp()
                }
            }
            Dirac => 0.0,
        };
        self.offset + self.amplitude * value + self.slope * u
    }

    /// Plot vertices in axis units. Include both one-sided limits at jumps.
    pub fn points(self, min: f64, max: f64) -> Vec<[f64; 2]> {
        if !self.valid() || !min.is_finite() || !max.is_finite() || min >= max {
            return Vec::new();
        }
        let (mut lo, mut hi) = (
            (min - self.delay) / self.scale,
            (max - self.delay) / self.scale,
        );
        if lo > hi {
            (lo, hi) = (hi, lo);
        }
        if let Some(duration) = self.duration {
            lo = lo.max(0.0);
            hi = hi.min(duration);
        }
        if !lo.is_finite() || !hi.is_finite() || lo >= hi {
            return Vec::new();
        }
        use Kind::*;
        let mut edges = vec![lo, hi];
        match self.kind {
            Step | Ramp => edges.push(0.0),
            Exponential => edges.extend([0.0, self.width, 4.0 * self.width, 12.0 * self.width]),
            Pulse => edges.extend([0.0, self.width]),
            Triangle => edges.extend([0.0, self.width / 2.0, self.width]),
            Square => {
                let first = (lo / self.period).floor();
                let cycles = (hi / self.period).floor() - first + 1.0;
                if cycles > 512.0 {
                    // The pulses cannot be resolved at this scale. Keep their duty cycle visible.
                    let mean = self.offset + self.amplitude * self.width / self.period;
                    return vec![
                        [self.delay + self.scale * lo, mean + self.slope * lo],
                        [self.delay + self.scale * hi, mean + self.slope * hi],
                    ];
                }
                for i in 0..cycles as usize {
                    let start = (first + i as f64) * self.period;
                    edges.extend([start, start + self.width]);
                }
            }
            _ => {}
        }
        edges.retain(|x| *x >= lo && *x <= hi);
        edges.sort_by(f64::total_cmp);
        edges.dedup();
        let mut points = Vec::new();
        for interval in edges.windows(2) {
            let (a, b) = (interval[0], interval[1]);
            let middle = (a + b) / 2.0;
            let parts = match self.kind {
                Sine => (((b - a) * 48.0 / self.period).ceil() as usize).clamp(16, 768),
                Exponential if a >= 0.0 => 64,
                _ => 1,
            };
            for i in 0..=parts {
                let fraction = i as f64 / parts as f64;
                let u = a * (1.0 - fraction) + b * fraction;
                let point = [
                    (self.delay + self.scale * u).clamp(min, max),
                    self.value(u, middle),
                ];
                if points.last() != Some(&point) {
                    points.push(point);
                }
            }
        }
        points
    }
}

/// Add sampled continuous parts on the shared time axis, preserving both limits at every jump.
pub(crate) fn sum_paths(
    paths: impl Iterator<Item = Vec<[f64; 2]>>,
    min: f64,
    max: f64,
) -> Vec<[f64; 2]> {
    let paths: Vec<_> = paths
        .filter(|path| path.len() >= 2)
        .map(|mut path| {
            if path[0][0] > path[path.len() - 1][0] {
                path.reverse();
            }
            // A bounded wave contributes zero outside its captured interval.
            let [first, _] = path[0];
            let [last, _] = path[path.len() - 1];
            if first > min {
                path.insert(0, [first, 0.0]);
            }
            if last < max {
                path.push([last, 0.0]);
            }
            path
        })
        .collect();
    if paths.is_empty() {
        return Vec::new();
    }
    let mut times: Vec<f64> = paths.iter().flatten().map(|p| p[0]).collect();
    times.extend([min, max]);
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut sum = Vec::new();
    for t in times {
        let (left, right) = paths
            .iter()
            .map(|path| limits(path, t))
            .fold((0.0, 0.0), |(a, b), (l, r)| (a + l, b + r));
        sum.push([t, left]);
        if right != left {
            sum.push([t, right]);
        }
    }
    sum
}

fn limits(path: &[[f64; 2]], t: f64) -> (f64, f64) {
    let i = path.partition_point(|p| p[0] < t);
    if let Some([x, y]) = path.get(i) {
        if *x == t {
            let j = i + path[i..].partition_point(|p| p[0] == t) - 1;
            return (*y, path[j][1]);
        }
        if i > 0 {
            let [prev_x, prev_y] = path[i - 1];
            let value = prev_y + (*y - prev_y) * ((t - prev_x) / (*x - prev_x));
            return (value, value);
        }
    }
    (0.0, 0.0)
}

/// Add Dirac coefficients at identical times. A distribution's weights are kept separate from the ordinary curve.
pub(crate) fn sum_impulses(signals: &[Signal]) -> Vec<(f64, f64)> {
    let mut impulses: Vec<_> = signals
        .iter()
        .filter(|s| s.kind == Kind::Dirac && s.valid())
        .map(|s| (s.delay, s.impulse_weight()))
        .collect();
    impulses.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sum: Vec<(f64, f64)> = Vec::new();
    for (time, weight) in impulses {
        if let Some((_, total)) = sum.last_mut().filter(|(t, _)| *t == time) {
            *total += weight;
        } else {
            sum.push((time, weight));
        }
    }
    sum
}

/// Clip a polyline segment against the two y limits. The x coordinates were already clipped during sampling.
pub(crate) fn clip_y(
    mut a: [f64; 2],
    mut b: [f64; 2],
    min: f64,
    max: f64,
) -> Option<[[f64; 2]; 2]> {
    if !a.into_iter().chain(b).all(f64::is_finite)
        || (a[1] < min && b[1] < min)
        || (a[1] > max && b[1] > max)
    {
        return None;
    }
    let dy = b[1] - a[1];
    let dx = b[0] - a[0];
    let ca = a[1].clamp(min, max);
    let cb = b[1].clamp(min, max);
    if ca != a[1] {
        a = [a[0] + dx * ((ca - a[1]) / dy), ca];
    }
    if cb != b[1] {
        b = [b[0] + dx * ((cb - b[1]) / dy), cb];
    }
    Some([a, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_correlation_of_a_two_section_signal_and_a_rectangle() {
        let rect = Signal {
            kind: Kind::Pulse,
            ..Signal::default()
        };
        let signals = [
            rect,
            Signal {
                delay: 1.0,
                amplitude: 0.5,
                ..rect
            },
            rect,
        ];
        for (lag, expected) in [
            (-1., 0.),
            (-0.5, 0.5),
            (0., 1.),
            (0.5, 0.75),
            (1., 0.5),
            (2., 0.),
        ] {
            let (_, area) = Correlation { reference: 2, lag }.product(&signals).unwrap();
            assert!((area - expected).abs() < 1e-12, "lag {lag}, area {area}");
        }
        let curve = Correlation {
            reference: 2,
            lag: 0.,
        }
        .sweep(&signals)
        .unwrap();
        assert!(curve.contains(&[0., 1.]));
        assert_eq!(curve[0][1], 0.0);
    }

    #[test]
    fn reflected_pulse_has_exact_edges_and_swapped_support() {
        let pulse = Signal {
            kind: Kind::Pulse,
            delay: 1.0,
            width: 2.0,
            ..Signal::default()
        };
        let points = pulse.reflected().points(-4.0, 2.0);
        assert_eq!(
            points,
            [
                [2., 0.],
                [-1., 0.],
                [-1., 1.],
                [-3., 1.],
                [-3., 0.],
                [-4., 0.]
            ]
        );
    }

    #[test]
    fn dirac_weight_scales_and_wave_keeps_its_phase_and_slope() {
        let impulse = Signal {
            kind: Kind::Dirac,
            scale: -2.0,
            amplitude: -3.0,
            ..Signal::default()
        };
        assert_eq!(impulse.impulse_weight(), -6.0);
        let wave = Wave {
            start: 20.,
            end: 60.,
            amplitude: 4.,
            period: 20.,
            phase: 0.7,
            middle: 30.,
            slope: 0.2,
        };
        let sig = Signal::from_wave(wave);
        assert_eq!(sig.duration, Some(2.0));
        for u in [0., 0.3, 1.4, 2.] {
            assert!(
                (sig.value(u, u)
                    - (wave.middle - wave.y(wave.start + u * wave.period)) / wave.amplitude)
                    .abs()
                    < 1e-10
            );
        }
    }

    #[test]
    fn sum_of_adjacent_pulses_retains_the_jump_and_adds_dirac_weights() {
        let a = Signal {
            kind: Kind::Pulse,
            ..Signal::default()
        };
        let b = Signal {
            delay: 1.0,
            amplitude: 0.5,
            ..a
        };
        let sum = sum_paths([a, b].into_iter().map(|s| s.points(-1.0, 3.0)), -1.0, 3.0);
        assert_eq!(
            sum,
            [
                [-1., 0.],
                [0., 0.],
                [0., 1.],
                [1., 1.],
                [1., 0.5],
                [2., 0.5],
                [2., 0.],
                [3., 0.]
            ]
        );
        let impulse = Signal {
            kind: Kind::Dirac,
            scale: -2.0,
            ..a
        };
        let opposite = Signal {
            amplitude: -2.0,
            scale: 1.0,
            ..impulse
        };
        assert_eq!(sum_impulses(&[impulse, opposite]), [(0.0, 0.0)]);
    }

    #[test]
    fn recognizes_a_selected_raw_wave_without_using_draw_and_hold() {
        let wave = Wave {
            start: 20.0,
            end: 340.0,
            middle: 140.0,
            slope: 0.0,
            amplitude: 40.0,
            period: 160.0,
            phase: 0.0,
        };
        let ink: Vec<_> = wave
            .points()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| [x, y, 0.5])
            .collect();
        let recognized = Signal::wave_from_ink(&ink).expect("recognizable raw waveform");
        assert!((recognized.periods() - 2.0).abs() < 0.02);
        let line: Vec<_> = ink.iter().map(|p| [p[0], 0.0, p[2]]).collect();
        assert!(Signal::wave_from_ink(&line).is_none());
    }

    #[test]
    fn clipping_preserves_edge_intersections() {
        assert_eq!(
            clip_y([0., -2.], [4., 2.], -1., 1.),
            Some([[1., -1.], [3., 1.]])
        );
        assert!(clip_y([0., -3.], [4., -2.], -1., 1.).is_none());
    }
}
