//! Domain transforms (LTI z-plane ↔ time/frequency, Fourier ↔ time) and pen gesture recognition
//! for coordinate systems (area hatching, z-plane poles/zeros, custom axis ticks).

use crate::diagram::{Axis, ChartRole, Spec};
use crate::model::{Shape, Stroke};
use crate::signal::{self, Axes, Form, Signal};
use std::f64::consts::{PI, TAU};

type Point = [f64; 2];

/// Output signal geometry produced by a 1-click domain transformation.
#[derive(Clone, Debug, PartialEq)]
pub enum TransformedContent {
    Discrete { stems: Vec<Point>, label: String },
    Sampled { pts: Vec<Point>, label: String },
    Signals(Vec<Signal>),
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
pub fn zplane_to_impulse_response(poles: &[Point], zeros: &[Point], n: usize) -> TransformResult {
    let n = n.clamp(4, 32);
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
pub fn zplane_to_freq_response(poles: &[Point], zeros: &[Point]) -> TransformResult {
    const SAMPLES: usize = 256;
    let mut pts = Vec::with_capacity(SAMPLES + 1);
    let mut max_y = 0.5_f64;
    for i in 0..=SAMPLES {
        let omega = -PI + TAU * i as f64 / SAMPLES as f64;
        let z = C::exp_j(omega);
        let mut num = 1.0_f64;
        for &[re, im] in zeros {
            num *= z.sub(C(re, im)).abs();
        }
        let mut den = 1.0_f64;
        for &[re, im] in poles {
            den *= z.sub(C(re, im)).abs().max(0.04);
        }
        let mag = (num / den).min(25.0);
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

    // Case B: Single pure periodic sine → exact analytical line spectrum (Dirac impulses at ±f0).
    if parsed.len() == 1 && parsed[0].1.form == Form::Sine {
        let s = parsed[0].1;
        let p = s.period.unwrap_or(2.0).max(1e-4);
        let f0 = 1.0 / p;
        let amp = (s.height.abs() / 2.0).max(0.1);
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
            grid: 0,
            transparent: true,
            x_name: "f".into(),
            y_name: "|X(f)|".into(),
            ..Spec::default()
        };
        return Some(TransformResult {
            spec,
            content: TransformedContent::Signals(out),
        });
    }

    // Case C: General continuous Fourier magnitude spectrum |X(f)| via direct Riemann sum + exact Diracs.
    let (x0, x1) = axes.x_range();
    let span = (x1 - x0).max(1.0);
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
        grid: 0,
        transparent: true,
        x_name: "f".into(),
        y_name: "|X(f)|".into(),
        ..Spec::default()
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
    Some(TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: "x(t)".into(),
        },
    })
}

// ---------- 5. Pen Gesture Recognition ----------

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
    if !axes.geo().spec.unit_circle {
        return None;
    }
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
                at: snap_z_coord(axes.axis(mid)),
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
                                    at: snap_z_coord(axes.axis(cross)),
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
        let res = zplane_to_impulse_response(&[[0.5, 0.0]], &[], 6);
        let TransformedContent::Discrete { stems, .. } = res.content else {
            panic!("expected discrete stems");
        };
        assert_eq!(stems.len(), 6);
        for (k, &[idx, val]) in stems.iter().enumerate() {
            assert_eq!(idx, k as f64);
            assert!((val - 0.5f64.powi(k as i32)).abs() < 1e-6, "k={k}: {val}");
        }

        let freq = zplane_to_freq_response(&[[0.5, 0.0]], &[]);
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
}
