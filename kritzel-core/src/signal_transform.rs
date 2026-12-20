//! Domain transforms (LTI z-plane ↔ time/frequency, Fourier ↔ time) and pen gesture recognition
//! for coordinate systems (area hatching, z-plane poles/zeros, custom axis ticks).

use crate::diagram::{Axis, ChartRole, Spec};
use crate::model::{Shape, Stroke};
use crate::signal::{self, Axes, Form, Signal};
use crate::transfer::{Cx, Transfer};
use std::f64::consts::{PI, TAU};

type Point = [f64; 2];

/// Output signal geometry produced by a 1-click domain transformation.
#[derive(Clone, Debug, PartialEq)]
pub enum TransformedContent {
    Discrete {
        stems: Vec<Point>,
        label: String,
    },
    Sampled {
        pts: Vec<Point>,
        label: String,
    },
    Signals(Vec<Signal>),
    /// Several curves with their own look (phasor arrows, a Nyquist curve with its mirror and the point −1).
    Curves(Vec<Curve>),
}

/// One computed curve of a result chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// Points in axis units; need not run left to right (Nyquist curves and arrows in the complex plane).
    pub pts: Vec<Point>,
    /// The curve's formula in the formula box (`X₁ = 2∠30°`).
    pub label: String,
    /// More rows under it in the formula box: a word for the UI to translate (may be empty) and a formula.
    pub rows: Vec<(String, String)>,
    /// Where an arrow head shows its direction.
    pub arrow: signal::ArrowAt,
    pub dashed: bool,
    /// The source signal whose color it takes (index into the signals given), else the result color.
    pub source: Option<usize>,
    /// The source signal this arrow is the phasor of (index into the signals given): dragging its tip steers that
    /// signal's amplitude and phase (`phasor::steer`).
    pub phasor_of: Option<usize>,
    pub tone: Tone,
}

/// What a computed curve stands for, so the UI can pick its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A signal or result (its source's color, else the result color).
    Signal,
    /// A derived quantity such as `H = Y/X` (a quiet grey-blue).
    Neutral,
    /// A point to stay away from, such as −1 in a Nyquist plot (red).
    Warning,
}

impl Curve {
    pub fn new(pts: Vec<Point>, label: impl Into<String>) -> Self {
        Curve {
            pts,
            label: label.into(),
            rows: Vec::new(),
            arrow: signal::ArrowAt::None,
            dashed: false,
            source: None,
            phasor_of: None,
            tone: Tone::Signal,
        }
    }
}

/// Companion coordinate system and signal(s) produced by a domain transformation.
#[derive(Clone, Debug, PartialEq)]
pub struct TransformResult {
    pub spec: Spec,
    pub content: TransformedContent,
}

/// Recognized diagonal hatching gesture underneath an existing signal curve.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchMatch {
    pub signal_id: String,
    pub stroke_ids: Vec<String>,
    /// `None` when the strokes span most of the signal (shade whole signal), `Some((lo, hi))` for a sub-interval.
    pub span: Option<(f64, f64)>,
}

/// Recognized pole (`×`) or zero (`○`) drawn inside a unit-circle z-plane chart.
#[derive(Clone, Debug, PartialEq)]
pub struct PoleZeroMatch {
    pub is_pole: bool,
    pub at: Point,
    pub stroke_ids: Vec<String>,
}

// ---------- Complex arithmetic helpers ----------

#[derive(Clone, Copy, Debug)]
struct C(f64, f64);

impl C {
    fn add(self, o: Self) -> Self {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: Self) -> Self {
        C(self.0 - o.0, self.1 - o.1)
    }
    fn mul(self, o: Self) -> Self {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn exp_j(angle: f64) -> Self {
        C(angle.cos(), angle.sin())
    }
    fn scale(self, k: f64) -> Self {
        C(self.0 * k, self.1 * k)
    }
    fn div(self, o: Self) -> Self {
        let d = o.0 * o.0 + o.1 * o.1;
        if d <= 1e-300 {
            return C(f64::NAN, f64::NAN);
        }
        C(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
    fn arg(self) -> f64 {
        self.1.atan2(self.0)
    }
    /// `e^z`.
    fn exp(self) -> Self {
        C::exp_j(self.1).scale(self.0.exp())
    }
}

/// Expands `∏ (1 - r_i · z^-1)` into polynomial coefficients `[c_0, c_1, ..., c_m]` with `c_0 = 1`.
fn poly_from_roots(roots: &[Point]) -> Vec<C> {
    let mut coeffs = vec![C(1.0, 0.0)];
    for &[re, im] in roots {
        let r = C(re, im);
        let mut next = vec![C(0.0, 0.0); coeffs.len() + 1];
        for (i, &c) in coeffs.iter().enumerate() {
            next[i] = next[i].add(c);
            next[i + 1] = next[i + 1].sub(c.mul(r));
        }
        coeffs = next;
    }
    coeffs
}

fn nice_step(span: f64) -> f64 {
    if !span.is_finite() || span <= 0.0 {
        return 1.0;
    }
    let raw = span / 4.0;
    let exp = 10f64.powf(raw.log10().floor());
    let frac = raw / exp;
    let nice = if frac <= 1.2 {
        1.0
    } else if frac <= 2.5 {
        2.0
    } else if frac <= 6.0 {
        5.0
    } else {
        10.0
    };
    (nice * exp).max(0.1)
}

/// A round step for any span (no lower limit, for milliseconds and microvolts).
pub(crate) fn fine_step(span: f64) -> f64 {
    if !span.is_finite() || span <= 0.0 {
        return 1.0;
    }
    let raw = span / 4.0;
    let exp = 10f64.powf(raw.log10().floor());
    let frac = raw / exp;
    let nice = if frac <= 1.2 {
        1.0
    } else if frac <= 2.5 {
        2.0
    } else if frac <= 6.0 {
        5.0
    } else {
        10.0
    };
    nice * exp
}

/// An axis around `lo … hi` (always including 0) with a round step of any size.
/// The value of a polyline `pts` (ascending x) at `x`, linear between its points; `None` outside it.
pub(crate) fn value_at(pts: &[Point], x: f64) -> Option<f64> {
    pts.windows(2)
        .find(|w| (w[0][0] - x) * (w[1][0] - x) <= 0.0 && w[0][0] != w[1][0])
        .map(|w| w[0][1] + (x - w[0][0]) / (w[1][0] - w[0][0]) * (w[1][1] - w[0][1]))
}

pub(crate) fn fine_axis(lo: f64, hi: f64) -> Axis {
    let (lo, hi) = (lo.min(0.0), hi.max(0.0));
    let span = (hi - lo).max(1e-12);
    let step = fine_step(span);
    let min = (lo / step).floor() * step;
    let mut max = (hi / step).ceil() * step;
    if (max - hi).abs() < step * 0.15 {
        max += step * 0.5;
    }
    Axis { min, max, step }
}

fn nice_y_axis(min_v: f64, max_v: f64, non_negative: bool) -> Axis {
    let lo_raw = if non_negative { 0.0 } else { min_v.min(0.0) };
    let hi_raw = max_v.max(if non_negative { 1.0 } else { 0.5 });
    let span = (hi_raw - lo_raw).max(0.5);
    let step = nice_step(span);
    let min = if non_negative {
        0.0
    } else {
        (lo_raw / step).floor() * step
    };
    let mut max = (hi_raw / step).ceil() * step;
    if (max - hi_raw).abs() < step * 0.15 {
        max += step * 0.5;
    }
    if max <= min {
        max = min + step;
    }
    Axis { min, max, step }
}

// ---------- 1. z-Plane (LTI) → Discrete Impulse Response h[k] ----------

/// Computes the causal discrete-time LTI impulse response `h[k]` (`k = 0..n`) for
/// `H(z) = ∏(1 - z_i z^-1) / ∏(1 - p_j z^-1)`.
pub fn zplane_to_impulse_response(
    poles: &[Point],
    zeros: &[Point],
    n: usize,
    tf: Option<&Transfer>,
) -> TransformResult {
    let n = n.clamp(4, 32);
    if let Some(h) = tf.and_then(|t| t.impulse_z(n)) {
        let stems: Vec<Point> = h
            .iter()
            .enumerate()
            .map(|(k, v)| [k as f64, v.clamp(-50.0, 50.0)])
            .collect();
        return impulse_chart(stems, n);
    }
    let b = poly_from_roots(zeros);
    let a = poly_from_roots(poles);
    let mut h = vec![C(0.0, 0.0); n];
    for k in 0..n {
        let mut acc = if k < b.len() { b[k] } else { C(0.0, 0.0) };
        for m in 1..a.len() {
            if k >= m {
                acc = acc.sub(a[m].mul(h[k - m]));
            }
        }
        // Clamp runaway unstable poles so the plot remains legible while clearly showing divergence.
        let mag = acc.abs();
        if mag > 50.0 {
            let s = 50.0 / mag;
            acc = C(acc.0 * s, acc.1 * s);
        }
        h[k] = acc;
    }
    let stems: Vec<Point> = h.iter().enumerate().map(|(k, v)| [k as f64, v.0]).collect();
    impulse_chart(stems, n)
}

fn impulse_chart(stems: Vec<Point>, n: usize) -> TransformResult {
    let min_y = stems.iter().map(|p| p[1]).fold(0.0_f64, f64::min);
    let max_y = stems.iter().map(|p| p[1]).fold(1.0_f64, f64::max);
    let mut spec = Spec::discrete();
    spec.x = Axis {
        min: -1.0,
        max: (n - 1) as f64,
        step: if n > 14 { 2.0 } else { 1.0 },
    };
    spec.y = nice_y_axis(min_y, max_y, min_y >= -1e-6);
    spec.x_name = "k".into();
    spec.y_name = "h[k]".into();
    TransformResult {
        spec,
        content: TransformedContent::Discrete {
            stems,
            label: "h[k]".into(),
        },
    }
}

// ---------- 2. z-Plane (LTI) → Frequency Response |H(e^{jΩ})| on [-π, π] ----------

/// Computes the exact magnitude frequency response `|H(e^{jΩ})|` over `Ω ∈ [-π, π]`.
pub fn zplane_to_freq_response(
    poles: &[Point],
    zeros: &[Point],
    tf: Option<&Transfer>,
) -> TransformResult {
    const SAMPLES: usize = 256;
    let mut pts = Vec::with_capacity(SAMPLES + 1);
    let mut max_y = 0.5_f64;
    for i in 0..=SAMPLES {
        let omega = -PI + TAU * i as f64 / SAMPLES as f64;
        let z = C::exp_j(omega);
        let mag = if let Some(t) = tf {
            let h = t.eval(Cx(z.0, z.1)).abs();
            if h.is_finite() {
                h.min(25.0)
            } else {
                25.0
            }
        } else {
            let mut num = 1.0_f64;
            for &[re, im] in zeros {
                num *= z.sub(C(re, im)).abs();
            }
            let mut den = 1.0_f64;
            for &[re, im] in poles {
                den *= z.sub(C(re, im)).abs().max(0.04);
            }
            (num / den).min(25.0)
        };
        max_y = max_y.max(mag);
        pts.push([omega, mag]);
    }
    let mut spec = Spec::spectrum_pi();
    spec.y = nice_y_axis(0.0, max_y, true);
    spec.y_name = "|H(Ω)|".into();
    TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: "|H(e^jΩ)|".into(),
        },
    }
}

// ---------- 3. Time Domain → Frequency Spectrum ----------

fn eval_shape_at(shape: &Shape, sig: &Signal, t: f64) -> f64 {
    match sig.form {
        Form::Equation => signal::equation(shape)
            .and_then(crate::plot_expression::Expression::parse)
            .map(|e| {
                let v = sig.base + e.value(t - sig.t0);
                if v.is_finite() {
                    v
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0),
        Form::Sampled => {
            let pts = signal::sampled_points(shape);
            let shifted = t - sig.t0;
            for w in pts.windows(2) {
                if shifted >= w[0][0] && shifted <= w[1][0] && (w[1][0] - w[0][0]).abs() > 1e-12 {
                    let alpha = (shifted - w[0][0]) / (w[1][0] - w[0][0]);
                    return sig.base + w[0][1] + alpha * (w[1][1] - w[0][1]);
                }
            }
            0.0
        }
        Form::Dirac | Form::Discrete => 0.0,
        _ => {
            if sig.from.is_some_and(|a| t < a) || sig.to.is_some_and(|b| t > b) {
                0.0
            } else {
                sig.value(t, true)
            }
        }
    }
}

/// The value of a signal's curve at `t`, or `None` where it has no curve (impulses, sequences, outside a drawn
/// range or a sampled curve's ends). For areas between curves.
pub fn curve_value(shape: &Shape, t: f64) -> Option<f64> {
    region_curve(shape, Signal::of(shape)?)(t)
}

/// Prepare an evaluator once per face. The region tracer probes a curve thousands of times.
pub(crate) fn region_curve(shape: &Shape, sig: Signal) -> Box<dyn Fn(f64) -> Option<f64>> {
    let expression = if sig.form == Form::Equation {
        signal::equation(shape).and_then(crate::plot_expression::Expression::parse)
    } else {
        None
    };
    let samples = if sig.form == Form::Sampled {
        signal::sampled_points(shape)
    } else {
        Vec::new()
    };
    Box::new(move |t| {
        if sig.from.is_some_and(|a| t < a - 1e-9) || sig.to.is_some_and(|b| t > b + 1e-9) {
            return None;
        }
        let v = match sig.form {
            Form::Dirac | Form::Discrete => return None,
            Form::Equation => sig.base + expression.as_ref()?.value(t - sig.t0),
            Form::Sampled => sig.base + value_at(&samples, t - sig.t0)?,
            _ => sig.value(t, true),
        };
        v.is_finite().then_some(v)
    })
}

/// Transforms signal(s) in a time-domain chart into their magnitude spectrum:
/// - Discrete sequence `x[k]` → DTFT `|X(e^{jΩ})|` on `[-π, π]`.
/// - Single pure sine → exact Dirac line spectrum at `±1/T` (and `0` if offset ≠ 0).
/// - General continuous signal(s) → numerical Fourier magnitude spectrum `|X(f)|`.
pub fn time_to_spectrum(shapes: &[&Shape], axes: &Axes) -> Option<TransformResult> {
    let parsed: Vec<(&Shape, Signal)> = shapes
        .iter()
        .filter_map(|&sh| Some((sh, Signal::of(sh)?)))
        .collect();
    if parsed.is_empty() {
        return None;
    }

    // Case A: Discrete-time sequence → DTFT on [-π, π]
    let is_discrete = axes.geo().spec.role() == ChartRole::Discrete
        || parsed.iter().any(|(_, s)| s.form == Form::Discrete);
    if is_discrete {
        let mut samples: Vec<Point> = Vec::new();
        for &(sh, sig) in &parsed {
            if sig.form == Form::Discrete {
                for [k, val] in signal::discrete_stems(sh) {
                    samples.push([k + sig.t0, val + sig.base]);
                }
            } else if sig.form == Form::Dirac {
                samples.push([sig.t0, sig.height]);
            }
        }
        if !samples.is_empty() {
            const M: usize = 256;
            let mut pts = Vec::with_capacity(M + 1);
            let mut max_y = 0.5_f64;
            for i in 0..=M {
                let omega = -PI + TAU * i as f64 / M as f64;
                let mut acc = C(0.0, 0.0);
                for &[k, val] in &samples {
                    acc = acc.add(C(val * (omega * k).cos(), -val * (omega * k).sin()));
                }
                let mag = acc.abs();
                max_y = max_y.max(mag);
                pts.push([omega, mag]);
            }
            let mut spec = Spec::spectrum_pi();
            spec.y = nice_y_axis(0.0, max_y, true);
            spec.y_name = "|X(Ω)|".into();
            return Some(TransformResult {
                spec,
                content: TransformedContent::Sampled {
                    pts,
                    label: "|X(e^jΩ)|".into(),
                },
            });
        }
    }

    // A time axis in ms gives a frequency axis in kHz (user wish 2026-12-18, units through the transforms).
    let f_name = crate::signal_domain::frequency_name(&axes.geo().spec.x_name, false)
        .unwrap_or_else(|| "f".into());

    // Case B: Single pure periodic sine → exact analytical line spectrum (Dirac impulses at ±f0).
    let s = parsed[0].1;
    if parsed.len() == 1
        && s.from.is_none()
        && s.to.is_none()
        && s.form == Form::Line
        && s.height == 0.
        && s.base != 0.
    {
        let mut spec = Spec::signal();
        spec.x = Axis {
            min: -2.,
            max: 2.,
            step: 1.,
        };
        spec.y = nice_y_axis(0., s.base.abs(), true);
        spec.x_name = f_name;
        spec.y_name = "|X(f)|".into();
        return Some(TransformResult {
            spec,
            content: TransformedContent::Signals(vec![Signal {
                form: Form::Dirac,
                t0: 0.,
                height: s.base.abs(),
                base: 0.,
                width: 1.,
                period: None,
                from: None,
                to: None,
            }]),
        });
    }
    if parsed.len() == 1
        && parsed[0].1.form == Form::Sine
        && parsed[0].1.from.is_none()
        && parsed[0].1.to.is_none()
        && parsed[0].1.period.is_some()
    {
        let s = parsed[0].1;
        let p = s.period.unwrap_or(2.0).max(1e-4);
        let f0 = 1.0 / p;
        let amp = s.height.abs() / 2.0;
        let mut out = vec![
            Signal {
                form: Form::Dirac,
                t0: -f0,
                width: 1.0,
                height: amp,
                base: 0.0,
                period: None,
                from: None,
                to: None,
            },
            Signal {
                form: Form::Dirac,
                t0: f0,
                width: 1.0,
                height: amp,
                base: 0.0,
                period: None,
                from: None,
                to: None,
            },
        ];
        let mut max_y = amp;
        if s.base.abs() > 1e-4 {
            out.push(Signal {
                form: Form::Dirac,
                t0: 0.0,
                width: 1.0,
                height: s.base.abs(),
                base: 0.0,
                period: None,
                from: None,
                to: None,
            });
            max_y = max_y.max(s.base.abs());
        }
        let f_lim = (f0 * 2.5).max(2.0).ceil();
        let x_step = nice_step(2.0 * f_lim);
        let spec = Spec {
            x: Axis {
                min: -f_lim,
                max: f_lim,
                step: x_step,
            },
            y: nice_y_axis(0.0, max_y, true),
            x_name: f_name.clone(),
            y_name: "|X(f)|".into(),
            ..Spec::signal()
        };
        return Some(TransformResult {
            spec,
            content: TransformedContent::Signals(out),
        });
    }

    // Case C: General continuous Fourier magnitude spectrum |X(f)| via direct Riemann sum + exact Diracs.
    let (x0, x1) = axes.x_range();
    let span = (x1 - x0).max(1e-9);
    const N: usize = 256;
    let dt = span / N as f64;
    let samples: Vec<(f64, f64)> = (0..N)
        .map(|i| {
            let t = x0 + (i as f64 + 0.5) * dt;
            let y: f64 = parsed.iter().map(|&(sh, s)| eval_shape_at(sh, &s, t)).sum();
            (t, y)
        })
        .collect();
    let diracs: Vec<(f64, f64)> = parsed
        .iter()
        .filter(|(_, s)| s.form == Form::Dirac)
        .map(|(_, s)| (s.t0, s.height))
        .collect();

    let f_lim = (16.0 / span).clamp(2.0, 6.0).ceil();
    const M: usize = 256;
    let mut pts = Vec::with_capacity(M + 1);
    let mut max_y = 0.5_f64;
    for i in 0..=M {
        let f = -f_lim + 2.0 * f_lim * i as f64 / M as f64;
        let mut acc = C(0.0, 0.0);
        for &(t, y) in &samples {
            if y != 0.0 {
                let ang = -TAU * f * t;
                acc = acc.add(C(y * ang.cos() * dt, y * ang.sin() * dt));
            }
        }
        for &(t0, w) in &diracs {
            let ang = -TAU * f * t0;
            acc = acc.add(C(w * ang.cos(), w * ang.sin()));
        }
        let mag = acc.abs();
        max_y = max_y.max(mag);
        pts.push([f, mag]);
    }
    let spec = Spec {
        x: Axis {
            min: -f_lim,
            max: f_lim,
            step: nice_step(2.0 * f_lim),
        },
        y: nice_y_axis(0.0, max_y, true),
        x_name: f_name,
        y_name: "|X(f)|".into(),
        ..Spec::signal()
    };
    Some(TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: "|X(f)|".into(),
        },
    })
}

// ---------- 4. Frequency Spectrum → Time Domain ----------

/// Transforms a frequency-domain spectrum back into the time domain:
/// - `x_pi` (`-π … π`) → Inverse DTFT discrete sequence `h[k]` (`k = -6..=6`).
/// - Continuous `f` spectrum → Inverse Fourier Transform `x(t)` (including Dirac pairs → cosines!).
pub fn spectrum_to_time(shapes: &[&Shape], axes: &Axes) -> Option<TransformResult> {
    let parsed: Vec<(&Shape, Signal)> = shapes
        .iter()
        .filter_map(|&sh| Some((sh, Signal::of(sh)?)))
        .collect();
    if parsed.is_empty() {
        return None;
    }

    if axes.geo().spec.x_pi {
        // Inverse DTFT: h[k] = (1 / 2π) ∫_{-π}^{π} X(Ω) e^{jΩk} dΩ
        const M: usize = 256;
        let d_omega = TAU / M as f64;
        let spec_vals: Vec<(f64, f64)> = (0..M)
            .map(|i| {
                let w = -PI + (i as f64 + 0.5) * d_omega;
                let y: f64 = parsed.iter().map(|&(sh, s)| eval_shape_at(sh, &s, w)).sum();
                (w, y)
            })
            .collect();
        let mut stems = Vec::new();
        let (mut min_y, mut max_y) = (0.0_f64, 0.5_f64);
        for k in -6_i32..=6 {
            let mut sum = 0.0;
            for &(w, y) in &spec_vals {
                sum += y * (w * k as f64).cos() * d_omega;
            }
            let val = sum / TAU;
            min_y = min_y.min(val);
            max_y = max_y.max(val);
            stems.push([k as f64, val]);
        }
        let mut spec = Spec::discrete();
        spec.x = Axis {
            min: -6.0,
            max: 6.0,
            step: 1.0,
        };
        spec.y = nice_y_axis(min_y, max_y, min_y >= -1e-4);
        spec.x_name = "k".into();
        spec.y_name = "h[k]".into();
        return Some(TransformResult {
            spec,
            content: TransformedContent::Discrete {
                stems,
                label: "h[k]".into(),
            },
        });
    }

    // Continuous IFT: x(t) = ∫ X(f) e^{j2πft} df (+ Dirac impulses in frequency → cosines)
    let (f0, f1) = axes.x_range();
    let f_span = (f1 - f0).max(1.0);
    const M: usize = 256;
    let df = f_span / M as f64;
    let freq_samples: Vec<(f64, f64)> = (0..M)
        .map(|i| {
            let f = f0 + (i as f64 + 0.5) * df;
            let y: f64 = parsed.iter().map(|&(sh, s)| eval_shape_at(sh, &s, f)).sum();
            (f, y)
        })
        .collect();
    let diracs: Vec<(f64, f64)> = parsed
        .iter()
        .filter(|(_, s)| s.form == Form::Dirac)
        .map(|(_, s)| (s.t0, s.height))
        .collect();

    let t_lim = 4.0_f64;
    const NT: usize = 256;
    let mut pts = Vec::with_capacity(NT + 1);
    let (mut min_y, mut max_y) = (0.0_f64, 0.5_f64);
    for i in 0..=NT {
        let t = -t_lim + 2.0 * t_lim * i as f64 / NT as f64;
        let mut val = 0.0;
        for &(f, y) in &freq_samples {
            if y != 0.0 {
                val += y * (TAU * f * t).cos() * df;
            }
        }
        for &(fk, w) in &diracs {
            val += w * (TAU * fk * t).cos();
        }
        min_y = min_y.min(val);
        max_y = max_y.max(val);
        pts.push([t, val]);
    }
    let mut spec = Spec::signal();
    spec.x = Axis {
        min: -t_lim,
        max: t_lim,
        step: 1.0,
    };
    spec.y = nice_y_axis(min_y, max_y, min_y >= -1e-4);
    if let Some(name) = crate::signal_domain::time_name(&axes.geo().spec.x_name) {
        spec.x_name = name;
    }
    Some(TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: "x(t)".into(),
        },
    })
}

// ---------- 5. Bode plots ----------

/// Magnitude (dB) and phase (degrees) chart of a Bode plot, both on a logarithmic ω axis (exponents).
#[derive(Clone, Debug, PartialEq)]
pub struct BodePair {
    pub magnitude: TransformResult,
    pub phase: TransformResult,
    /// The response was estimated numerically (equations, sampled curves) rather than computed exactly.
    pub approximate: bool,
}

pub(crate) fn decades(lo: f64, hi: f64) -> (f64, f64) {
    let mut a = lo.max(1e-6).log10().floor();
    let mut b = hi.max(lo * 10.0).log10().ceil();
    if b - a < 2.0 {
        b = a + 2.0;
    }
    if b - a > 5.0 {
        let mid = ((a + b) / 2.0).round();
        a = mid - 2.0;
        b = mid + 3.0;
    }
    (a, b)
}

pub(crate) fn db_axis(values: &[f64]) -> Axis {
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !hi.is_finite() {
        return Spec::bode_magnitude().y;
    }
    let step = if hi - lo > 60.0 { 20.0 } else { 10.0 };
    let min = (lo / step).floor() * step;
    let mut max = (hi / step).ceil() * step;
    if max - min < 2.0 * step {
        max = min + 2.0 * step;
    }
    Axis { min, max, step }
}

pub(crate) fn deg_axis(values: &[f64]) -> Axis {
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !hi.is_finite() {
        return Spec::bode_phase().y;
    }
    let step = if hi - lo > 270.0 { 90.0 } else { 45.0 };
    let min = (lo / step - 1e-6).floor() * step;
    let mut max = (hi / step + 1e-6).ceil() * step;
    if max - min < 2.0 * step {
        if min < 0.0 && max <= 0.0 {
            max = (min + 2.0 * step).min(step);
        } else {
            max = min + 2.0 * step;
        }
    }
    Axis { min, max, step }
}

/// Builds the two charts from `H(jω)` samples `(ω, H)`; phases are unwrapped.
/// Bode markers (user wish 2026-12-18): the −3 dB points of a magnitude curve (x = log₁₀ ω, y in dB) as rows of
/// the formula box. A low pass (flat at the low end) has its corner where it has fallen 3 dB, a high pass (flat at
/// the high end) where it has risen to 3 dB below its end; a band pass (a peak at least 3 dB above both ends) has
/// two, and its bandwidth. `x_name` gives the symbol (`ω`, `f`, `Ω`). Nothing for a curve without such a point.
pub fn bode_rows(pts: &[Point], x_name: &str) -> Vec<(String, String)> {
    let symbol: String = x_name
        .split(['/', ' ', '['])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("ω")
        .to_owned();
    if pts.len() < 8 {
        return Vec::new();
    }
    let n = pts.len();
    let flat = |a: Point, b: Point| (b[1] - a[1]).abs() <= 1.5 * (b[0] - a[0]).abs().max(1e-9);
    let edge = (n / 20).max(2);
    let low_flat = flat(pts[0], pts[edge]);
    let high_flat = flat(pts[n - 1 - edge], pts[n - 1]);
    // Where the curve crosses `level` between two samples, read on the log axis.
    let cross = |level: f64, from_left: bool| -> Option<f64> {
        let pairs: Vec<(Point, Point)> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        let hit = |(a, b): &(Point, Point)| (a[1] - level) * (b[1] - level) <= 0.0 && a[1] != b[1];
        let (a, b) = if from_left {
            pairs.iter().find(|p| hit(p))?
        } else {
            pairs.iter().rev().find(|p| hit(p))?
        };
        let u = (level - a[1]) / (b[1] - a[1]);
        Some(10f64.powf(a[0] + u * (b[0] - a[0])))
    };
    let value = |w: f64| -> String {
        let digits = if w >= 100.0 {
            0
        } else if w >= 10.0 {
            1
        } else if w >= 1.0 {
            2
        } else {
            3
        };
        let k = 10f64.powi(digits);
        signal::format_value((w * k).round() / k)
    };
    let corner = format!("{symbol}_g");
    // −3 dB is |H| / √2.
    let half = 10.0 * 2f64.log10();
    let peak = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let (first, last) = (pts[0][1], pts[n - 1][1]);
    if low_flat && last < first - 3.0 && peak <= first + 3.0 {
        return cross(first - half, true)
            .map(|w| {
                vec![(
                    "Grenzfrequenz (−3 dB)".into(),
                    format!("{corner} = {}", value(w)),
                )]
            })
            .unwrap_or_default();
    }
    if high_flat && first < last - 3.0 && peak <= last + 3.0 {
        return cross(last - half, false)
            .map(|w| {
                vec![(
                    "Grenzfrequenz (−3 dB)".into(),
                    format!("{corner} = {}", value(w)),
                )]
            })
            .unwrap_or_default();
    }
    if peak >= first + 3.0 && peak >= last + 3.0 {
        let top = pts.iter().position(|p| p[1] == peak).unwrap_or(0);
        let (left, right) = (&pts[..=top], &pts[top..]);
        let level = peak - half;
        let lo = left
            .windows(2)
            .rev()
            .find(|w| (w[0][1] - level) * (w[1][1] - level) <= 0.0 && w[0][1] != w[1][1])
            .map(|w| {
                10f64.powf(w[0][0] + (level - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]))
            });
        let hi = right
            .windows(2)
            .find(|w| (w[0][1] - level) * (w[1][1] - level) <= 0.0 && w[0][1] != w[1][1])
            .map(|w| {
                10f64.powf(w[0][0] + (level - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]))
            });
        if let (Some(lo), Some(hi)) = (lo, hi) {
            return vec![
                (
                    "Durchlassbereich (−3 dB)".into(),
                    format!("{} … {}", value(lo), value(hi)),
                ),
                (
                    "Bandbreite".into(),
                    format!("Δ{symbol} = {}", value(hi - lo)),
                ),
            ];
        }
    }
    Vec::new()
}

fn bode_pair(
    samples: &[(f64, C)],
    range: (f64, f64),
    label: &str,
    approximate: bool,
    x_name: &str,
) -> Option<BodePair> {
    let mut mag = Vec::with_capacity(samples.len());
    let mut phase = Vec::with_capacity(samples.len());
    let mut last: Option<f64> = None;
    for &(w, h) in samples {
        let m = h.abs();
        if !m.is_finite() || !w.is_finite() || w <= 0.0 {
            continue;
        }
        let x = w.log10();
        mag.push([x, (20.0 * m.max(1e-12).log10()).clamp(-200.0, 200.0)]);
        let mut a = h.arg().to_degrees();
        if let Some(prev) = last {
            while a - prev > 180.0 {
                a -= 360.0;
            }
            while a - prev < -180.0 {
                a += 360.0;
            }
        }
        last = Some(a);
        phase.push([x, a]);
    }
    if mag.len() < 3 {
        return None;
    }
    // Start the phase in (−180°, 180°] so a low pass begins at 0° and not at 360°.
    let shift = (phase[0][1] / 360.0).round() * 360.0;
    for p in &mut phase {
        p[1] -= shift;
    }
    let x = Axis {
        min: range.0,
        max: range.1,
        step: 1.0,
    };
    let mut ms = Spec::bode_magnitude();
    ms.x = x;
    ms.y = db_axis(&mag.iter().map(|p| p[1]).collect::<Vec<_>>());
    ms.x_name = x_name.into();
    ms.y_name = "|H| dB".into();
    let mut ps = Spec::bode_phase();
    ps.x = x;
    ps.y = deg_axis(&phase.iter().map(|p| p[1]).collect::<Vec<_>>());
    ps.x_name = x_name.into();
    ps.y_name = "∠H °".into();
    Some(BodePair {
        magnitude: TransformResult {
            spec: ms,
            content: TransformedContent::Sampled {
                pts: mag,
                label: format!("|{label}|"),
            },
        },
        phase: TransformResult {
            spec: ps,
            content: TransformedContent::Sampled {
                pts: phase,
                label: format!("∠{label}"),
            },
        },
        approximate,
    })
}

pub(crate) fn log_grid(range: (f64, f64), n: usize) -> impl Iterator<Item = f64> {
    (0..=n).map(move |i| 10f64.powf(range.0 + (range.1 - range.0) * i as f64 / n as f64))
}

/// Bode plot of a discrete LTI system from its z-plane: `H(e^{jΩ})` for Ω from 0.01 to π (exact).
pub fn zplane_to_bode(poles: &[Point], zeros: &[Point], tf: Option<&Transfer>) -> Option<BodePair> {
    let range = (-2.0, 1.0);
    let samples: Vec<(f64, C)> = log_grid((range.0, PI.log10()), 240)
        .map(|w| (w, z_at(poles, zeros, tf, w)))
        .collect();
    bode_pair(&samples, range, "H(e^jΩ)", false, "Ω")
}

/// `H(e^{jΩ})` of a z-plane: from the typed formula (with its gain) or from the poles and zeros
/// (`∏(1 − z_i z⁻¹) / ∏(1 − p_j z⁻¹)`).
fn z_at(poles: &[Point], zeros: &[Point], tf: Option<&Transfer>, w: f64) -> C {
    if let Some(t) = tf {
        let h = t.eval(Cx(w.cos(), w.sin()));
        return C(h.0, h.1);
    }
    let zi = C::exp_j(-w);
    let mut h = C(1.0, 0.0);
    for &[re, im] in zeros {
        h = h.mul(C(1.0, 0.0).sub(C(re, im).mul(zi)));
    }
    for &[re, im] in poles {
        h = h.div(C(1.0, 0.0).sub(C(re, im).mul(zi)));
    }
    h
}

/// Phase response `∠H(e^{jΩ})` in radians on `Ω ∈ [−π, π]`, wrapped to (−π, π] as in the exercises.
pub fn zplane_to_phase(poles: &[Point], zeros: &[Point], tf: Option<&Transfer>) -> TransformResult {
    const SAMPLES: usize = 400;
    let pts: Vec<Point> = (0..=SAMPLES)
        .filter_map(|i| {
            let w = -PI + TAU * i as f64 / SAMPLES as f64;
            let h = z_at(poles, zeros, tf, w);
            (h.abs() > 1e-9 && h.0.is_finite() && h.1.is_finite()).then(|| [w, h.arg()])
        })
        .collect();
    let mut spec = Spec::spectrum_pi();
    spec.y = Axis {
        min: -4.0,
        max: 4.0,
        step: 1.0,
    };
    spec.y_name = "∠H(Ω)".into();
    TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: "∠H(e^jΩ)".into(),
        },
    }
}

/// Bode plot of a typed `H(s)` over f in Hz (as in the exercises), exact. The decades are placed around the corner
/// frequencies |p|/2π and |z|/2π.
pub fn s_bode(tf: &Transfer) -> Option<BodePair> {
    let corners: Vec<f64> = tf
        .poles()
        .into_iter()
        .chain(tf.zeros())
        .map(|[re, im]| re.hypot(im) / TAU)
        .filter(|f| *f > 1e-12 && f.is_finite())
        .collect();
    let range = if corners.is_empty() {
        (-1.0, 2.0)
    } else {
        let lo = corners.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = corners.iter().copied().fold(0.0_f64, f64::max);
        decades(lo / 30.0, hi * 30.0)
    };
    let samples: Vec<(f64, C)> = log_grid(range, 300)
        .filter_map(|f| {
            let h = tf.eval(Cx(0.0, TAU * f));
            h.finite().then_some((f, C(h.0, h.1)))
        })
        .collect();
    bode_pair(&samples, range, "H(f)", false, "f")
}

/// Impulse response `h(t)` of a typed `H(s)` (residues), on a time axis long enough for the slowest pole to decay.
pub fn s_impulse(tf: &Transfer) -> Option<TransformResult> {
    let poles = tf.poles();
    let slow = poles
        .iter()
        .map(|[re, im]| {
            if *re < -1e-9 {
                -re
            } else {
                re.hypot(*im).max(1e-3) / 4.0
            }
        })
        .fold(f64::INFINITY, f64::min);
    let t_end = if slow.is_finite() && slow > 0.0 {
        5.0 / slow
    } else {
        10.0
    };
    let step = fine_step(t_end);
    let t_end = (t_end / step).ceil() * step;
    const N: usize = 400;
    let times: Vec<f64> = (0..=N).map(|i| t_end * i as f64 / N as f64).collect();
    let (h, _direct) = tf.impulse_s(&times)?;
    let peak = h.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let limit = (peak * 1.0).max(1e-12) * 50.0;
    let pts: Vec<Point> = times
        .iter()
        .zip(&h)
        .map(|(&t, &v)| [t, v.clamp(-limit, limit)])
        .collect();
    let min_y = pts.iter().map(|p| p[1]).fold(0.0_f64, f64::min);
    let max_y = pts.iter().map(|p| p[1]).fold(0.0_f64, f64::max);
    let mut spec = Spec::signal();
    spec.x = Axis {
        min: -step,
        max: t_end,
        step,
    };
    spec.y = fine_axis(min_y, max_y);
    spec.y_name = "h(t)".into();
    Some(TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: "h(t)".into(),
        },
    })
}

/// The Laplace transform `X(s)` of a parametric signal, exact, or `None` when it has none in closed form here
/// (periodic, with an offset, equations, sampled curves).
fn laplace(sig: &Signal, s: C) -> Option<C> {
    if sig.period.is_some() || sig.base.abs() > 1e-9 {
        return None;
    }
    let (a, t0, w) = (sig.height, sig.t0, sig.width.max(1e-9));
    if sig.from.is_some_and(|f| f > t0 + 1e-9) {
        return None;
    }
    let e = |t: f64| s.scale(-t).exp();
    let one = C(1.0, 0.0);
    let x = match sig.form {
        Form::Dirac => e(t0).scale(a),
        Form::Step => {
            let tail = sig.to.map_or(C(0.0, 0.0), e);
            e(t0).sub(tail).scale(a).div(s)
        }
        Form::Rect => e(t0).sub(e(t0 + w)).scale(a).div(s),
        Form::Triangle => {
            let k = one.sub(e(w / 2.0));
            e(t0).mul(k.mul(k)).scale(2.0 * a / w).div(s.mul(s))
        }
        Form::Exp => {
            let p = s.add(C(1.0 / w, 0.0));
            let cut = sig.to.map_or(C(0.0, 0.0), |b| p.scale(-(b - t0)).exp());
            e(t0).mul(one.sub(cut)).scale(a).div(p)
        }
        Form::Ramp if sig.to.is_none() => e(t0).scale(a / w).div(s.mul(s)),
        _ => return None,
    };
    (x.0.is_finite() && x.1.is_finite()).then_some(x)
}

/// Characteristic times of a signal (widths, time constants), to place the ω axis.
fn times(sig: &Signal) -> Vec<f64> {
    match sig.form {
        Form::Rect | Form::Triangle | Form::Exp | Form::Ramp => vec![sig.width.abs()],
        _ => sig.period.into_iter().collect(),
    }
}

/// Bode plot of the transfer function `H = Y/X` between two signals of one chart: `input` x(t) and `output` y(t).
/// Recognized forms (Dirac, step, rectangle, triangle, decay, ramp) use their exact Laplace transforms on s = jω,
/// so δ in and `e^(−t/τ)` out gives exactly `1/(s + 1/τ)`. Anything else is estimated numerically on s = σ + jω with
/// a small damping (which keeps a cut-off step from dividing by zero); ω where the input has almost no energy is
/// left out. `None` when nothing usable remains.
pub fn transfer_bode(input: &Shape, output: &Shape, axes: &Axes) -> Option<BodePair> {
    let x = Signal::of(input)?;
    let y = Signal::of(output)?;
    let (x0, x1) = axes.x_range();
    let span = (x1 - x0).max(1e-6);
    let mut char_t: Vec<f64> = times(&x)
        .into_iter()
        .chain(times(&y))
        .filter(|t| *t > 1e-9)
        .collect();
    char_t.push(span / 4.0);
    let t_max = char_t.iter().copied().fold(0.0_f64, f64::max);
    let t_min = char_t.iter().copied().fold(f64::INFINITY, f64::min);
    let w_name = crate::signal_domain::frequency_name(&axes.geo().spec.x_name, true)
        .unwrap_or_else(|| "ω".into());
    let exact = laplace(&x, C(0.0, 1.0)).is_some() && laplace(&y, C(0.0, 1.0)).is_some();
    if exact {
        let range = decades(0.1 / t_max, 30.0 / t_min);
        let samples: Vec<(f64, C)> = log_grid(range, 240)
            .filter_map(|w| {
                let s = C(0.0, w);
                let h = laplace(&y, s)?.div(laplace(&x, s)?);
                (h.0.is_finite() && h.1.is_finite()).then_some((w, h))
            })
            .collect();
        return bode_pair(&samples, range, "H(jω)", false, &w_name);
    }
    // Numerical estimate on the chart's time window.
    const N: usize = 1024;
    let dt = span / N as f64;
    let sigma = 0.5 / span;
    type Samples = Vec<(f64, f64)>;
    let sample = |shape: &Shape, sig: &Signal| -> (Samples, Samples) {
        let curve = (0..N)
            .map(|i| {
                let t = x0 + (i as f64 + 0.5) * dt;
                (t, eval_shape_at(shape, sig, t))
            })
            .collect();
        let mut impulses = Vec::new();
        match sig.form {
            Form::Dirac => {
                let mut t = sig.t0;
                if let Some(p) = sig.period.filter(|p| *p > 1e-6) {
                    t -= ((t - x0) / p).floor() * p;
                    while t <= x1 {
                        impulses.push((t, sig.height));
                        t += p;
                    }
                } else {
                    impulses.push((t, sig.height));
                }
            }
            Form::Discrete => {
                for [k, v] in signal::discrete_stems(shape) {
                    impulses.push((k + sig.t0, v + sig.base));
                }
            }
            _ => {}
        }
        (curve, impulses)
    };
    let (xc, xd) = sample(input, &x);
    let (yc, yd) = sample(output, &y);
    let transform = |curve: &[(f64, f64)], imp: &[(f64, f64)], w: f64| -> C {
        let mut acc = C(0.0, 0.0);
        for &(t, v) in curve {
            if v != 0.0 {
                let damp = (-sigma * (t - x0)).exp() * dt * v;
                acc = acc.add(C::exp_j(-w * t).scale(damp));
            }
        }
        for &(t, v) in imp {
            acc = acc.add(C::exp_j(-w * t).scale(v * (-sigma * (t - x0)).exp()));
        }
        acc
    };
    let w_hi = PI / dt / 8.0;
    let range = decades((0.1 / t_max).max(PI / span / 4.0), (30.0 / t_min).min(w_hi));
    let grid: Vec<f64> = log_grid(range, 200).filter(|w| *w <= w_hi).collect();
    let xs: Vec<C> = grid.iter().map(|&w| transform(&xc, &xd, w)).collect();
    let peak = xs.iter().map(|c| c.abs()).fold(0.0_f64, f64::max);
    if peak <= 1e-12 {
        return None;
    }
    let samples: Vec<(f64, C)> = grid
        .iter()
        .zip(&xs)
        .filter(|(_, xw)| xw.abs() >= peak * 1e-3)
        .map(|(&w, &xw)| (w, transform(&yc, &yd, w).div(xw)))
        .collect();
    bode_pair(&samples, range, "H(jω)", true, &w_name)
}

// ---------- 6. Pen Gesture Recognition ----------

fn stroke_points(stroke: &Stroke) -> Vec<Point> {
    stroke
        .p
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| [p[0], p[1]])
        .collect()
}

fn stroke_bbox(pts: &[Point]) -> Option<(f64, f64, f64, f64)> {
    let first = *pts.first()?;
    let (mut l, mut r, mut t, mut b) = (first[0], first[0], first[1], first[1]);
    for &[x, y] in pts {
        l = l.min(x);
        r = r.max(x);
        t = t.min(y);
        b = b.max(y);
    }
    Some((l, t, r, b))
}

fn is_diagonal_hatch_stroke(pts: &[Point]) -> bool {
    if pts.len() < 2 {
        return false;
    }
    let first = pts[0];
    let last = pts[pts.len() - 1];
    let dx = last[0] - first[0];
    let dy = last[1] - first[1];
    let chord = dx.hypot(dy);
    if !(5.0..=180.0).contains(&chord) {
        return false;
    }
    let path_len: f64 = pts
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    if path_len > chord * 1.45 {
        return false;
    }
    let angle = dy.abs().atan2(dx.abs()).to_degrees();
    (18.0..=76.0).contains(&angle)
}

/// Checks whether a single stroke is a continuous zig-zag hatch scribble (≥3 diagonal reversals).
fn is_zigzag_hatch(pts: &[Point]) -> bool {
    if pts.len() < 8 {
        return false;
    }
    let mut reversals = 0usize;
    let mut prev_dy = 0.0_f64;
    for w in pts.windows(2) {
        let dy = w[1][1] - w[0][1];
        if dy.abs() < 2.0 {
            continue;
        }
        if prev_dy * dy < 0.0 {
            reversals += 1;
        }
        prev_dy = dy;
    }
    reversals >= 3
}

/// Detects when the user draws quick diagonal hatch lines (`///`) or a zig-zag scribble strictly between
/// an existing signal curve and the x-axis (`y = 0`).
pub fn recognize_hatch(
    recent_strokes: &[&Stroke],
    signals: &[&Shape],
    axes: &Axes,
) -> Option<HatchMatch> {
    let newest = *recent_strokes.last()?;
    let newest_pts = stroke_points(newest);
    if newest_pts.len() < 2 {
        return None;
    }

    // Collect either a single zig-zag hatch stroke, or the trailing run of 2–6 diagonal hatch strokes.
    let mut group: Vec<&Stroke> = Vec::new();
    if is_zigzag_hatch(&newest_pts) {
        group.push(newest);
    } else if is_diagonal_hatch_stroke(&newest_pts) {
        for &st in recent_strokes.iter().rev().take(6) {
            let pts = stroke_points(st);
            if !is_diagonal_hatch_stroke(&pts) {
                break;
            }
            if let Some(prev) = group.last() {
                let prev_pts = stroke_points(prev);
                let (pl, pt, pr, pb) = stroke_bbox(&prev_pts)?;
                let (cl, ct, cr, cb) = stroke_bbox(&pts)?;
                let gap_x = (cl - pr).max(pl - cr).max(0.0);
                let gap_y = (ct - pb).max(pt - cb).max(0.0);
                if gap_x.hypot(gap_y) > 48.0 {
                    break;
                }
            }
            group.push(st);
        }
        if group.len() < 2 {
            return None;
        }
    } else {
        return None;
    }

    // Compute axis-coordinate midpoints and horizontal span of the hatch strokes.
    let mut mids: Vec<Point> = Vec::new();
    let (mut min_t, mut max_t) = (f64::INFINITY, f64::NEG_INFINITY);
    for &st in &group {
        let pts = stroke_points(st);
        let (l, t, r, b) = stroke_bbox(&pts)?;
        let mid = axes.axis([(l + r) * 0.5, (t + b) * 0.5]);
        mids.push(mid);
        for p in pts {
            let ap = axes.axis(p);
            min_t = min_t.min(ap[0]);
            max_t = max_t.max(ap[0]);
        }
    }
    let (x0, x1) = axes.x_range();
    if max_t < x0 || min_t > x1 {
        return None;
    }

    // Match against a signal in this chart whose curve encloses the hatch midpoints between 0 and y(t).
    let (y0, y1) = axes.y_range();
    let tol_y = (y1 - y0).abs() * 0.12;
    for &sh in signals {
        let Some(sig) = Signal::of(sh) else {
            continue;
        };
        if matches!(sig.form, Form::Dirac | Form::Discrete) {
            continue;
        }
        let all_inside = mids.iter().all(|&[tm, ym]| {
            let yv = eval_shape_at(sh, &sig, tm);
            if yv.abs() < 1e-4 {
                return false;
            }
            let lo = yv.min(0.0) - tol_y;
            let hi = yv.max(0.0) + tol_y;
            ym >= lo && ym <= hi
        });
        if all_inside {
            let (s_lo, s_hi) = sig.range(axes);
            let vis_lo = s_lo.max(x0);
            let vis_hi = s_hi.min(x1);
            let cover = (max_t - min_t) / (vis_hi - vis_lo).max(1e-6);
            let span = if cover >= 0.65 {
                None
            } else {
                let step = (axes.step_x() / 2.0).max(0.1);
                let a = ((min_t / step).round() * step).clamp(vis_lo, vis_hi);
                let b = ((max_t / step).round() * step).clamp(vis_lo, vis_hi);
                (b - a > step * 0.25).then_some((a, b))
            };
            return Some(HatchMatch {
                signal_id: sh.id.clone(),
                stroke_ids: group.iter().map(|s| s.id.clone()).collect(),
                span,
            });
        }
    }
    None
}

/// A highlighter stroke painted over the area between a curve and the time axis (2026-12-17, "colour the area under
/// the sine and it becomes an integral"): most of its points lie between 0 and the curve. The span is the painted
/// range, snapped to half steps; `None` when it covers nearly all of the visible curve.
pub fn recognize_fill(stroke: &Stroke, signals: &[&Shape], axes: &Axes) -> Option<HatchMatch> {
    let pts: Vec<Point> = stroke_points(stroke)
        .into_iter()
        .map(|p| axes.axis(p))
        .collect();
    if pts.len() < 4 {
        return None;
    }
    let (min_t, max_t) = pts
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p[0]), b.max(p[0]))
        });
    if max_t - min_t < axes.step_x() * 0.3 {
        return None;
    }
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let tol_y = (y1 - y0).abs() * 0.08;
    let mut best: Option<(f64, &Shape, Signal)> = None;
    for &sh in signals {
        let Some(sig) = Signal::of(sh) else {
            continue;
        };
        if matches!(sig.form, Form::Dirac | Form::Discrete) {
            continue;
        }
        let inside = pts
            .iter()
            .filter(|&&[t, y]| {
                let v = eval_shape_at(sh, &sig, t);
                y >= v.min(0.0) - tol_y && y <= v.max(0.0) + tol_y && v.abs() > 1e-4
            })
            .count() as f64
            / pts.len() as f64;
        if inside >= 0.75 && best.as_ref().is_none_or(|b| inside > b.0) {
            best = Some((inside, sh, sig));
        }
    }
    let (_, sh, sig) = best?;
    let (s_lo, s_hi) = sig.range(axes);
    let (vis_lo, vis_hi) = (s_lo.max(x0), s_hi.min(x1));
    let step = (axes.step_x() / 2.0).max(1e-9);
    let a = ((min_t / step).round() * step).clamp(vis_lo, vis_hi);
    let b = ((max_t / step).round() * step).clamp(vis_lo, vis_hi);
    if b - a < step * 0.25 {
        return None;
    }
    let span = ((b - a) / (vis_hi - vis_lo).max(1e-9) < 0.95).then_some((a, b));
    Some(HatchMatch {
        signal_id: sh.id.clone(),
        stroke_ids: vec![stroke.id.clone()],
        span,
    })
}

fn snap_z_coord([re, im]: Point) -> Point {
    let r = re.hypot(im);
    let (mut x, mut y) = (re, im);
    if x.abs() < 0.08 {
        x = 0.0;
    }
    if y.abs() < 0.08 {
        y = 0.0;
    }
    // Snap cleanly onto the unit circle when drawn right along |z| = 1.
    if (r - 1.0).abs() < 0.06 && r > 0.1 {
        x /= r;
        y /= r;
    } else {
        x = (x * 20.0).round() / 20.0;
        y = (y * 20.0).round() / 20.0;
    }
    [x, y]
}

fn segments_cross(a1: Point, a2: Point, b1: Point, b2: Point) -> Option<Point> {
    let (dax, day) = (a2[0] - a1[0], a2[1] - a1[1]);
    let (dbx, dby) = (b2[0] - b1[0], b2[1] - b1[1]);
    let det = dax * dby - day * dbx;
    if det.abs() < 1e-6 {
        return None;
    }
    let t = ((b1[0] - a1[0]) * dby - (b1[1] - a1[1]) * dbx) / det;
    let u = ((b1[0] - a1[0]) * day - (b1[1] - a1[1]) * dax) / det;
    if (0.15..=0.85).contains(&t) && (0.15..=0.85).contains(&u) {
        Some([a1[0] + t * dax, a1[1] + t * day])
    } else {
        None
    }
}

/// Detects a small drawn zero (`○`) or pole (`×`) inside a `unit_circle` z-plane chart.
pub fn recognize_pole_zero(recent_strokes: &[&Stroke], axes: &Axes) -> Option<PoleZeroMatch> {
    // The z-plane and (2026-12-17) the s-plane, a complex plane with j on the imaginary axis.
    let sp = &axes.geo().spec;
    if !sp.unit_circle && !(sp.y_imag && sp.bode == 0) {
        return None;
    }
    let snap = |p: Point| {
        if sp.unit_circle {
            snap_z_coord(p)
        } else {
            let (ux, uy) = (axes.step_x() / 2.0, axes.step_y() / 2.0);
            [(p[0] / ux).round() * ux, (p[1] / uy).round() * uy]
        }
    };
    let newest = *recent_strokes.last()?;
    let pts = stroke_points(newest);
    if pts.len() < 2 {
        return None;
    }
    let (l, t, r, b) = stroke_bbox(&pts)?;
    let (w, h) = (r - l, b - t);
    let mid = [(l + r) * 0.5, (t + b) * 0.5];
    if !axes.contains(mid, 4.0) {
        return None;
    }

    // 1. Check for a small closed circle `○` (Zero)
    if pts.len() >= 8 && (6.0..=36.0).contains(&w) && (6.0..=36.0).contains(&h) {
        let aspect = w.max(h) / w.min(h).max(1.0);
        let gap = (pts[0][0] - pts[pts.len() - 1][0]).hypot(pts[0][1] - pts[pts.len() - 1][1]);
        let radius = (w + h) * 0.25;
        let radial_ok = pts
            .iter()
            .all(|&p| ((p[0] - mid[0]).hypot(p[1] - mid[1]) - radius).abs() <= radius * 0.55);
        if aspect <= 1.65 && gap <= radius * 1.1 && radial_ok {
            return Some(PoleZeroMatch {
                is_pole: false,
                at: snap(axes.axis(mid)),
                stroke_ids: vec![newest.id.clone()],
            });
        }
    }

    // 2. Check for two small crossing diagonal strokes `×` (Pole)
    if recent_strokes.len() >= 2 && (5.0..=36.0).contains(&w.max(h)) {
        let prev = recent_strokes[recent_strokes.len() - 2];
        let prev_pts = stroke_points(prev);
        if prev_pts.len() >= 2 {
            let (pl, pt, pr, pb) = stroke_bbox(&prev_pts)?;
            if (5.0..=36.0).contains(&(pr - pl).max(pb - pt)) {
                let a1 = prev_pts[0];
                let a2 = prev_pts[prev_pts.len() - 1];
                let b1 = pts[0];
                let b2 = pts[pts.len() - 1];
                let (v1x, v1y) = (a2[0] - a1[0], a2[1] - a1[1]);
                let (v2x, v2y) = (b2[0] - b1[0], b2[1] - b1[1]);
                let l1 = v1x.hypot(v1y);
                let l2 = v2x.hypot(v2y);
                if l1 >= 5.0 && l2 >= 5.0 {
                    let cos_ang = ((v1x * v2x + v1y * v2y) / (l1 * l2)).abs();
                    if cos_ang <= 0.65 {
                        if let Some(cross) = segments_cross(a1, a2, b1, b2) {
                            if axes.contains(cross, 4.0) {
                                return Some(PoleZeroMatch {
                                    is_pole: true,
                                    at: snap(axes.axis(cross)),
                                    stroke_ids: vec![prev.id.clone(), newest.id.clone()],
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

/// Detects a short vertical tick stroke crossing the x-axis when `hide_x_nums` is active,
/// returning its axis x position so the user can quickly sketch custom symbolic marks.
pub fn recognize_axis_tick(stroke: &Stroke, axes: &Axes) -> Option<f64> {
    if !axes.geo().spec.hide_x_nums {
        return None;
    }
    let pts = stroke_points(stroke);
    if pts.len() < 2 {
        return None;
    }
    let (l, t, r, b) = stroke_bbox(&pts)?;
    let (w, h) = (r - l, b - t);
    if !(6.0..=36.0).contains(&h) || w > h * 0.45 {
        return None;
    }
    let mid_x = (l + r) * 0.5;
    let ax_top = axes.axis([mid_x, t]);
    let ax_bot = axes.axis([mid_x, b]);
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let axis_y = 0.0_f64.clamp(y0, y1);
    let x_pos = (ax_top[0] + ax_bot[0]) * 0.5;
    if !(x0..=x1).contains(&x_pos) {
        return None;
    }
    // Stroke must cross or touch the x-axis line.
    let min_ay = ax_top[1].min(ax_bot[1]);
    let max_ay = ax_top[1].max(ax_bot[1]);
    let pad = (y1 - y0).abs() * 0.06;
    if min_ay <= axis_y + pad && max_ay >= axis_y - pad {
        Some((x_pos * 4.0).round() / 4.0)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Diagram;
    use serde_json::Map;

    /// The −3 dB points of a low pass, a high pass and a band pass, read off their magnitude curves.
    #[test]
    fn bode_magnitudes_mark_their_minus_three_db_points() {
        let rows = |text: &str| {
            let tf = Transfer::parse(text, 's').unwrap();
            let bode = s_bode(&tf).unwrap();
            let TransformedContent::Sampled { pts, .. } = bode.magnitude.content else {
                panic!("a curve")
            };
            bode_rows(&pts, &bode.magnitude.spec.x_name)
        };
        // 1/(1 + s): ω = 1, f = 1/2π.
        assert_eq!(
            rows("1/(1+s)"),
            vec![("Grenzfrequenz (−3 dB)".to_owned(), "f_g = 0,159".to_owned())]
        );
        assert_eq!(rows("s/(1+s)")[0].1, "f_g = 0,159");
        // A resonance at ω = 1 with Δω = 0.2: Δf = 0.2/2π.
        let band = rows("s/(s^2+0.2*s+1)");
        assert_eq!(band.len(), 2, "{band:?}");
        assert!(band[1].1.starts_with("Δf = 0,03"), "{band:?}");
        // A plain gain has no corner.
        assert!(rows("5").is_empty());
    }

    fn make_axes(spec: Spec) -> Axes {
        let mut s = Map::new();
        spec.write_into(&mut s);
        let d = Diagram {
            id: "d".into(),
            x: 100.0,
            y: 100.0,
            w: 360.0,
            h: 220.0,
            rot: None,
            s,
            extra: Default::default(),
        };
        Axes::of(&d).unwrap()
    }

    fn mk_stroke(id: &str, pts: &[Point]) -> Stroke {
        Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: 0,
            w: 2.0,
            p: pts.iter().flat_map(|p| [p[0], p[1], 0.5]).collect(),
            d: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn zplane_single_pole_gives_exact_exponential_impulse_and_lowpass_response() {
        let res = zplane_to_impulse_response(&[[0.5, 0.0]], &[], 6, None);
        let TransformedContent::Discrete { stems, .. } = res.content else {
            panic!("expected discrete stems");
        };
        assert_eq!(stems.len(), 6);
        for (k, &[idx, val]) in stems.iter().enumerate() {
            assert_eq!(idx, k as f64);
            assert!((val - 0.5f64.powi(k as i32)).abs() < 1e-6, "k={k}: {val}");
        }

        let freq = zplane_to_freq_response(&[[0.5, 0.0]], &[], None);
        assert!(freq.spec.x_pi);
        let TransformedContent::Sampled { pts, .. } = freq.content else {
            panic!("expected sampled frequency response");
        };
        // At Ω = 0: |H(e^j0)| = 1 / |1 - 0.5| = 2.0
        let dc = pts
            .iter()
            .min_by(|a, b| a[0].abs().total_cmp(&b[0].abs()))
            .unwrap();
        assert!((dc[1] - 2.0).abs() < 1e-3, "DC gain was {}", dc[1]);
        // At Ω = π: |H(e^jπ)| = 1 / |-1 - 0.5| = 2/3
        let nyq = pts.last().unwrap();
        assert!(
            (nyq[1] - 2.0 / 3.0).abs() < 1e-3,
            "Nyquist gain was {}",
            nyq[1]
        );
    }

    #[test]
    fn chart_intent_dc_and_windowed_sine_have_different_spectra() {
        let a = make_axes(Spec::signal());
        let spectrum = |s: Signal| {
            time_to_spectrum(&[&s.shape(&a, "s".into(), "BALLPOINT", 0, 1.)], &a)
                .unwrap()
                .content
        };
        let dc = Signal {
            form: Form::Line,
            height: 0.,
            base: -1.5,
            from: None,
            to: None,
            ..Signal::new(Form::Line, 0., 1.)
        };
        let TransformedContent::Signals(lines) = spectrum(dc) else {
            panic!()
        };
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].t0, lines[0].height), (0., 1.5));
        assert!(matches!(
            spectrum(Signal { to: Some(1.), ..dc }),
            TransformedContent::Sampled { .. }
        ));
        let sine = Signal {
            form: Form::Sine,
            height: 0.04,
            base: 0.,
            period: Some(2.),
            ..dc
        };
        let TransformedContent::Signals(lines) = spectrum(sine) else {
            panic!()
        };
        assert_eq!(lines[0].height, 0.02);
        assert!(matches!(
            spectrum(Signal {
                from: Some(0.),
                to: Some(1.),
                ..sine
            }),
            TransformedContent::Sampled { .. }
        ));
    }

    #[test]
    fn sine_transforms_to_exact_dirac_spectrum_and_back_to_cosine() {
        let axes = make_axes(Spec::signal());
        let sine = Signal {
            form: Form::Sine,
            t0: 0.0,
            width: 2.0,
            height: 2.0,
            base: 0.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        let shape = sine.shape(&axes, "s1".into(), "BALLPOINT", 0, 2.0);
        let spec_res = time_to_spectrum(&[&shape], &axes).unwrap();
        let TransformedContent::Signals(diracs) = spec_res.content else {
            panic!("expected Dirac line spectrum");
        };
        assert_eq!(diracs.len(), 2);
        assert!((diracs[0].t0 - (-0.5)).abs() < 1e-6);
        assert!((diracs[1].t0 - 0.5).abs() < 1e-6);
        assert!((diracs[0].height - 1.0).abs() < 1e-6);

        // Inverse transform of those two Dirac impulses returns 2·cos(π·t) (peak = 2 at t = 0).
        let freq_axes = make_axes(spec_res.spec);
        let d_shapes: Vec<Shape> = diracs
            .iter()
            .enumerate()
            .map(|(i, s)| s.shape(&freq_axes, format!("d{i}"), "BALLPOINT", 0, 2.0))
            .collect();
        let refs: Vec<&Shape> = d_shapes.iter().collect();
        let time_res = spectrum_to_time(&refs, &freq_axes).unwrap();
        let TransformedContent::Sampled { pts, .. } = time_res.content else {
            panic!("expected sampled time waveform");
        };
        let at_zero = pts
            .iter()
            .min_by(|a, b| a[0].abs().total_cmp(&b[0].abs()))
            .unwrap();
        assert!(
            (at_zero[1] - 2.0).abs() < 1e-2,
            "t=0 value was {}",
            at_zero[1]
        );
    }

    #[test]
    fn hatch_gesture_recognizes_diagonal_strokes_under_rect() {
        let axes = make_axes(Spec::signal());
        let rect = Signal {
            form: Form::Rect,
            t0: 1.0,
            width: 3.0,
            height: 1.5,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        let shape = rect.shape(&axes, "r1".into(), "BALLPOINT", 0, 2.0);
        let s1 = mk_stroke("h1", &[axes.page([1.4, 0.2]), axes.page([1.9, 1.0])]);
        let s2 = mk_stroke("h2", &[axes.page([2.2, 0.2]), axes.page([2.7, 1.0])]);
        let hit = recognize_hatch(&[&s1, &s2], &[&shape], &axes).unwrap();
        assert_eq!(hit.signal_id, "r1");
        assert_eq!(hit.stroke_ids.len(), 2);
    }

    #[test]
    fn pole_and_zero_gestures_snap_inside_unit_circle() {
        let axes = make_axes(Spec::unit_circle());
        let c = axes.page([0.5, 0.0]);
        let p1 = mk_stroke("p1", &[[c[0] - 8.0, c[1] - 8.0], [c[0] + 8.0, c[1] + 8.0]]);
        let p2 = mk_stroke("p2", &[[c[0] - 8.0, c[1] + 8.0], [c[0] + 8.0, c[1] - 8.0]]);
        let pole = recognize_pole_zero(&[&p1, &p2], &axes).unwrap();
        assert!(pole.is_pole);
        assert!((pole.at[0] - 0.5).abs() < 0.1 && pole.at[1].abs() < 0.05);

        let zc = axes.page([-1.0, 0.0]);
        let ring: Vec<Point> = (0..=16)
            .map(|i| {
                let a = TAU * i as f64 / 16.0;
                [zc[0] + 7.0 * a.cos(), zc[1] + 7.0 * a.sin()]
            })
            .collect();
        let zs = mk_stroke("z1", &ring);
        let zero = recognize_pole_zero(&[&zs], &axes).unwrap();
        assert!(!zero.is_pole);
        assert!((zero.at[0] - (-1.0)).abs() < 0.05 && zero.at[1].abs() < 0.05);
    }

    fn at(res: &TransformResult, x: f64) -> f64 {
        let TransformedContent::Sampled { pts, .. } = &res.content else {
            panic!("sampled")
        };
        pts.iter()
            .min_by(|a, b| (a[0] - x).abs().total_cmp(&(b[0] - x).abs()))
            .unwrap()[1]
    }

    fn sig(form: Form, height: f64, width: f64) -> Signal {
        Signal {
            form,
            t0: 0.0,
            width,
            height,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        }
    }

    #[test]
    fn impulse_in_and_decay_out_gives_an_exact_first_order_low_pass() {
        let axes = make_axes(Spec::signal());
        let x = sig(Form::Dirac, 1.0, 1.0).shape(&axes, "x".into(), "BALLPOINT", 0, 2.0);
        let y = sig(Form::Exp, 1.0, 1.0).shape(&axes, "y".into(), "BALLPOINT", 0, 2.0);
        let bode = transfer_bode(&x, &y, &axes).expect("bode");
        assert!(!bode.approximate);
        // Corner at ω = 1/τ = 1: −3 dB and −45°.
        assert!((at(&bode.magnitude, 0.0) + 3.01).abs() < 0.1);
        assert!((at(&bode.phase, 0.0) + 45.0).abs() < 1.5);
        // Far below: 0 dB, 0°; far above: −20 dB per decade, towards −90°.
        let lo = bode.magnitude.spec.x.min;
        assert!(at(&bode.magnitude, lo).abs() < 0.1);
        assert!(at(&bode.phase, lo).abs() < 2.0);
        assert!((at(&bode.magnitude, 1.0) + 20.04).abs() < 0.2);
        assert!(bode.magnitude.spec.x_log && bode.phase.spec.bode == 2);
        // Swapped: the inverse system, +3 dB.
        let inv = transfer_bode(&y, &x, &axes).expect("inverse");
        assert!((at(&inv.magnitude, 0.0) - 3.01).abs() < 0.1);
    }

    #[test]
    fn a_step_in_and_a_ramp_out_is_an_integrator() {
        let axes = make_axes(Spec::signal());
        let x = sig(Form::Step, 1.0, 1.0).shape(&axes, "x".into(), "BALLPOINT", 0, 2.0);
        let y = sig(Form::Ramp, 1.0, 1.0).shape(&axes, "y".into(), "BALLPOINT", 0, 2.0);
        let bode = transfer_bode(&x, &y, &axes).expect("bode");
        assert!(at(&bode.magnitude, 0.0).abs() < 0.1);
        assert!((at(&bode.phase, 1.0) + 90.0).abs() < 1.0);
    }

    #[test]
    fn a_typed_output_is_estimated_close_to_the_exact_answer() {
        let axes = make_axes(Spec::signal());
        let x = sig(Form::Dirac, 1.0, 1.0).shape(&axes, "x".into(), "BALLPOINT", 0, 2.0);
        let mut y =
            Signal::new(Form::Equation, 0.0, 1.0).shape(&axes, "y".into(), "BALLPOINT", 0, 2.0);
        assert!(Signal::set_equation(&mut y, &axes, "exp(-t)*step(t)"));
        let bode = transfer_bode(&x, &y, &axes).expect("bode");
        assert!(bode.approximate);
        assert!(
            (at(&bode.magnitude, 0.0) + 3.0).abs() < 0.6,
            "{}",
            at(&bode.magnitude, 0.0)
        );
    }

    #[test]
    fn a_single_pole_z_plane_has_its_dc_gain_in_the_bode_plot() {
        let bode = zplane_to_bode(&[[0.5, 0.0]], &[], None).expect("bode");
        // H(1) = 1 / (1 − 0.5) = 2 → 6.02 dB.
        assert!((at(&bode.magnitude, -2.0) - 6.02).abs() < 0.05);
        assert!(at(&bode.magnitude, PI.log10()) < 0.0);
    }

    #[test]
    fn a_log_axis_maps_decades_linearly() {
        let axes = make_axes(Spec::bode_magnitude());
        let a = axes.page([-1.0, 0.0]);
        let b = axes.page([0.0, 0.0]);
        let c = axes.page([1.0, 0.0]);
        assert!(((b[0] - a[0]) - (c[0] - b[0])).abs() < 1e-9);
        assert_eq!(axes.origin(), [-1.0, -60.0]);
    }

    #[test]
    fn a_typed_band_pass_has_its_peak_at_the_corner_in_hz() {
        // Exercise form: H(s) = 10³ s / (s² + 100 s + 10⁶), peak 20 dB at 159 Hz.
        let tf = Transfer::parse("10^3·s/(s^2+100s+10^6)", 's').unwrap();
        let bode = s_bode(&tf).unwrap();
        assert_eq!(bode.magnitude.spec.x_name, "f");
        let peak = at(&bode.magnitude, (1e3f64 / TAU).log10());
        assert!((peak - 20.0).abs() < 0.2, "{peak}");
        // At 1 Hz about −44 dB and +90°, far above −90°.
        assert_eq!(
            (bode.magnitude.spec.x.min, bode.magnitude.spec.x.max),
            (0.0, 4.0)
        );
        assert!((at(&bode.magnitude, 0.0) + 44.0).abs() < 0.5);
        let lo = bode.phase.spec.x.min;
        assert!(
            (at(&bode.phase, lo) - 90.0).abs() < 2.0,
            "{}",
            at(&bode.phase, lo)
        );
        assert!((at(&bode.phase, bode.phase.spec.x.max) + 90.0).abs() < 3.0);
    }

    #[test]
    fn the_s_impulse_response_fits_a_millisecond_system() {
        let tf = Transfer::parse("1/(10^-7 s^2 + 2·10^-4 s + 1)", 's').unwrap();
        let h = s_impulse(&tf).unwrap();
        assert!(
            h.spec.x.max < 0.02 && h.spec.x.step < 0.01,
            "{:?}",
            h.spec.x
        );
        assert!(at(&h, 0.0).abs() < 1.0);
    }

    #[test]
    fn a_typed_h_of_z_keeps_its_gain() {
        // H(z) = 0.1 z / (z − 0.9): |H(1)| = 1, h[k] = 0.1 · 0.9^k
        let tf = Transfer::parse("0.1z/(z-0.9)", 'z').unwrap();
        let f = zplane_to_freq_response(&tf.poles(), &tf.zeros(), Some(&tf));
        assert!((at(&f, 0.0) - 1.0).abs() < 1e-3);
        let h = zplane_to_impulse_response(&tf.poles(), &tf.zeros(), 8, Some(&tf));
        let TransformedContent::Discrete { stems, .. } = &h.content else {
            panic!()
        };
        assert!((stems[2][1] - 0.081).abs() < 1e-9);
        let phase = zplane_to_phase(&tf.poles(), &tf.zeros(), Some(&tf));
        assert!(at(&phase, 0.0).abs() < 1e-6);
    }

    #[test]
    fn a_highlighter_painted_under_a_sine_marks_that_range() {
        let axes = make_axes(Spec::signal());
        let mut sine = Signal::new(Form::Sine, 0.0, 1.0);
        sine.period = Some(2.0);
        sine.height = 1.5;
        let sh = sine.shape(&axes, "s".into(), "BALLPOINT", 0, 2.0);
        // Zig-zag between the axis and the first crest, t from 0.2 to 0.8.
        let mut pts = Vec::new();
        for i in 0..=12 {
            let t = 0.2 + 0.05 * i as f64;
            let y = if i % 2 == 0 { 0.1 } else { 1.0 };
            pts.push(axes.page([t, y]));
        }
        let stroke = mk_stroke("hl", &pts);
        let m = recognize_fill(&stroke, &[&sh], &axes).expect("fill");
        assert_eq!(m.signal_id, "s");
        assert_eq!(m.span, Some((0.0, 1.0)));
        // Painted above the curve: nothing.
        let above: Vec<Point> = (0..=8)
            .map(|i| axes.page([0.2 + 0.1 * i as f64, 1.9]))
            .collect();
        assert!(recognize_fill(&mk_stroke("x", &above), &[&sh], &axes).is_none());
    }
}
