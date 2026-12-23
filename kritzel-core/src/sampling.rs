//! Sampling and aliasing (user wish 2026-12-18): `x[k] = x(k·T_s)` of a drawn signal, as the stems over the signal
//! and as a sequence of its own, and for a sine sampled below twice its frequency the alias it turns into.
//!
//! The rate follows the signal, so a linked result stays meaningful when the signal changes: a sine is sampled ten
//! times per period (the sampling theorem holds) or 1,25 times (it does not: the samples lie on a slow sine of
//! `|f₀ − f_s| = 0,25·f₀`); another periodic signal eight times per period, anything else four times per step of
//! the time axis. Computed once on request and when a linked source changes; never per frame.

use crate::convolution::part;
use crate::diagram::{Axis, Spec};
use crate::model::Shape;
use crate::signal::format_three;
use crate::signal::{Axes, Form, Signal};
use crate::signal_transform::{fine_axis, Curve, Tone, TransformResult, TransformedContent};
use std::f64::consts::TAU;

type Point = [f64; 2];

/// Samples a sine gets per period, sampled well or below the Nyquist rate.
const FINE: f64 = 10.0;
const ALIAS: f64 = 1.25;

/// The frequency of a sine that repeats without end.
fn sine_frequency(sig: &Signal) -> Option<f64> {
    (sig.form == Form::Sine && sig.from.is_none() && sig.to.is_none())
        .then_some(sig.period?)
        .filter(|p| *p > 0.0 && p.is_finite())
        .map(|p| 1.0 / p)
}

/// Whether a signal can be sampled here (it has a curve; impulses and sequences cannot).
pub fn can_sample(shape: &Shape) -> bool {
    Signal::of(shape).is_some_and(|s| !matches!(s.form, Form::Dirac | Form::Discrete))
}

/// Whether sampling it can show aliasing (a sine without end).
pub fn can_alias(shape: &Shape) -> bool {
    Signal::of(shape).is_some_and(|s| sine_frequency(&s).is_some())
}

/// The sampling rate `f_s` for a signal on a chart with `axes`.
pub fn rate(shape: &Shape, axes: &Axes, alias: bool) -> Option<f64> {
    let sig = Signal::of(shape)?;
    if let Some(f0) = sine_frequency(&sig) {
        return Some(f0 * if alias { ALIAS } else { FINE });
    }
    if alias {
        return None;
    }
    match sig.period.filter(|p| *p > 0.0 && p.is_finite()) {
        Some(p) => Some(8.0 / p),
        None => {
            let step = axes.geo().spec.x.step.abs();
            (step > 0.0).then(|| 4.0 / step)
        }
    }
}

/// Samples the signal `shape` (named `name`, e.g. `x₁`): the chart with the signal, its samples as stems and the alias
/// a sine turns into, and the sequence `x₁[k]`. `None` when nothing can be sampled or more than 400 samples would fall
/// on the chart.
pub fn sample(shape: &Shape, name: &str, axes: &Axes, alias: bool) -> Option<Vec<TransformResult>> {
    sample_interval(shape, name, axes, 1. / rate(shape, axes, alias)?)
}

/// A fixed interval in units of the source axis, independent of later period changes.
pub fn sample_interval(
    shape: &Shape,
    name: &str,
    axes: &Axes,
    ts: f64,
) -> Option<Vec<TransformResult>> {
    if !can_sample(shape) || !ts.is_finite() || ts <= 0. || !(1. / ts).is_finite() {
        return None;
    }
    let sig = Signal::of(shape)?;
    let fs = 1. / ts;
    let p = part(shape, sig, (0.0, 0.0));
    if !p.has_curve() {
        return None;
    }
    let source = &axes.geo().spec;
    let (x0, x1) = axes.x_range();
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let (k0, k1) = ((x0 / ts).ceil() as i64, (x1 / ts).floor() as i64);
    if k1 < k0 || k1.checked_sub(k0)? >= 400 || k0 == i64::MIN || k1 == i64::MAX {
        return None;
    }
    let samples: Vec<(i64, f64)> = (k0..=k1).map(|k| (k, p.value(k as f64 * ts))).collect();
    let time = if source.x_name.is_empty() {
        "t".to_owned()
    } else {
        source.x_name.clone()
    };
    let var: String = time
        .split(['/', ' ', '['])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("t")
        .to_owned();

    // The signal in grey, the samples as stems from the axis (one path), the alias dashed in red.
    const N: usize = 600;
    let line: Vec<Point> = (0..=N)
        .map(|i| {
            let t = x0 + (x1 - x0) * i as f64 / N as f64;
            [t, p.value(t)]
        })
        .collect();
    let mut signal = Curve::new(line.clone(), format!("{name}({var})"));
    signal.tone = Tone::Neutral;
    // One stem per sample: a single path through all of them ran along the t axis from stem to stem (2026-12-20).
    let mut stems: Vec<Curve> = samples
        .iter()
        .map(|&(k, v)| {
            let t = k as f64 * ts;
            Curve::new(vec![[t, 0.0], [t, v]], "")
        })
        .collect();
    let mut taken = if stems.is_empty() {
        Curve::new(Vec::new(), "")
    } else {
        stems.remove(0)
    };
    taken.label = format!("{name}(k·T_s)");
    taken.rows.push((
        "Abtastung".into(),
        format!(
            "T_s = {}, f_s = 1/T_s = {}",
            format_three(ts),
            format_three(fs)
        ),
    ));
    let mut curves = vec![taken];
    let mut lo = line.iter().map(|q| q[1]).fold(0.0_f64, f64::min);
    let mut hi = line.iter().map(|q| q[1]).fold(0.0_f64, f64::max);
    if let Some(f0) = sine_frequency(&sig) {
        let ratio = fs / f0;
        if ratio > 2.0 {
            curves[0].rows.push((
                "Abtasttheorem erfüllt".into(),
                format!("f_s = {}·f₀ > 2·f₀", format_three(ratio)),
            ));
        } else if (ratio - 2.).abs() < 1e-10 {
            curves[0]
                .rows
                .push(("Nyquist-Grenze".into(), "f_s = 2·f₀".into()));
        } else {
            curves[0].rows.push((
                "Abtasttheorem verletzt: Aliasing".into(),
                format!("f_s = {}·f₀ < 2·f₀", format_three(ratio)),
            ));
            // The samples of A·sin(2πf₀(t − t₀)) + c lie on A·sin(2πd(t − t₀)·…) with d = f₀ − m·f_s.
            let m = (f0 / fs).round();
            let d = f0 - m * fs;
            let alias_line: Vec<Point> = (0..=N)
                .map(|i| {
                    let t = x0 + (x1 - x0) * i as f64 / N as f64;
                    let phase = -TAU * f0 * sig.t0;
                    [t, sig.base + sig.height * (TAU * d * t + phase).sin()]
                })
                .collect();
            for q in &alias_line {
                (lo, hi) = (lo.min(q[1]), hi.max(q[1]));
            }
            let mut c = Curve::new(alias_line, format!("Alias: f = {}", format_three(d.abs())));
            c.rows.push((
                "Die Abtastwerte liegen auf einem langsameren Sinus".into(),
                format!(
                    "f = |f₀ − {}| = {} = {}·f₀",
                    if m == 1.0 {
                        "f_s".to_owned()
                    } else {
                        format!("{}·f_s", format_three(m))
                    },
                    format_three(d.abs()),
                    format_three(d.abs() / f0)
                ),
            ));
            c.dashed = true;
            c.tone = Tone::Warning;
            curves.push(c);
        }
    }
    curves.push(signal);
    curves.append(&mut stems);
    let mut time_spec = Spec::signal();
    time_spec.x = source.x;
    time_spec.x_pi = source.x_pi;
    time_spec.y = fine_axis(lo, hi.max(lo + 1e-9));
    time_spec.x_name = time;
    time_spec.y_name = format!("{name}({var})");

    // The sequence x[k].
    let seq: Vec<Point> = samples.iter().map(|&(k, v)| [k as f64, v]).collect();
    let mut seq_spec = Spec::discrete();
    let (first, last) = (k0.min(0) as f64, k1.max(0) as f64);
    seq_spec.x = Axis {
        min: first - 1.0,
        max: last + 1.0,
        step: if last - first > 16.0 {
            ((last - first) / 8.0).ceil()
        } else {
            1.0
        },
    };
    seq_spec.y = fine_axis(
        seq.iter().map(|q| q[1]).fold(0.0_f64, f64::min),
        seq.iter().map(|q| q[1]).fold(0.0_f64, f64::max).max(1e-9),
    );
    seq_spec.x_name = "k".into();
    seq_spec.y_name = format!("{name}[k]");
    Some(vec![
        TransformResult {
            spec: time_spec,
            content: TransformedContent::Curves(curves),
        },
        TransformResult {
            spec: seq_spec,
            content: TransformedContent::Discrete {
                stems: seq,
                label: format!("{name}[k] = {name}(k·T_s), T_s = {}", format_three(ts)),
            },
        },
    ])
}

/// Reconstruct only between known samples. The horizontal axis is normalized to the sampling interval.
pub fn reconstruct(shape: &Shape, linear: bool) -> Option<TransformResult> {
    let mut samples = crate::signal::discrete_stems(shape);
    if !(2..=4096).contains(&samples.len()) {
        return None;
    }
    samples.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut pts = vec![samples[0]];
    for pair in samples.windows(2) {
        let [x, y] = pair[0];
        let [u, v] = pair[1];
        if u <= x {
            return None;
        }
        if !linear {
            pts.push([u, y]);
        }
        pts.push([u, v]);
    }
    let mut spec = Spec::signal();
    spec.x = fine_axis(samples[0][0], samples.last()?[0]);
    spec.x_name = "t/Tₛ".into();
    spec.y = fine_axis(
        samples.iter().map(|q| q[1]).fold(0., f64::min),
        samples.iter().map(|q| q[1]).fold(0., f64::max).max(1e-9),
    );
    Some(TransformResult {
        spec,
        content: TransformedContent::Sampled {
            pts,
            label: if linear { "x_lin(t)" } else { "x_ZOH(t)" }.into(),
        },
    })
}

/// Pointwise sum or a graphical convolution step over the visible window.
/// The product integral is a midpoint estimate over this window, never the unbounded result.
pub fn overlay(a: &Shape, b: &Shape, axes: &Axes, shift: Option<f64>) -> Option<TransformResult> {
    let (lo, hi) = axes.x_range();
    let t = shift.unwrap_or_default();
    let x = part(a, Signal::of(a)?, (lo, hi));
    let y = part(
        b,
        Signal::of(b)?,
        if shift.is_some() {
            (t - hi, t - lo)
        } else {
            (lo, hi)
        },
    );
    if !x.has_curve() || !y.has_curve() {
        return None;
    }
    let mut left = Curve::new(Vec::new(), "a(τ)");
    left.tone = Tone::Neutral;
    let mut right = Curve::new(Vec::new(), format!("b({} − τ)", format_three(t)));
    right.tone = Tone::Warning;
    right.dashed = true;
    let mut result = Curve::new(
        Vec::new(),
        if shift.is_some() {
            "a(τ)·b(t − τ)"
        } else {
            "a(t) + b(t)"
        },
    );
    let (mut min, mut max) = (0_f64, 0_f64);
    let dt = (hi - lo) / 800.;
    let mut area = 0.;
    for i in 0..=800 {
        let u = lo + dt * f64::from(i);
        let (l, r) = (x.value(u), y.value(if shift.is_some() { t - u } else { u }));
        let value = if shift.is_some() {
            left.pts.push([u, l]);
            right.pts.push([u, r]);
            min = min.min(l).min(r);
            max = max.max(l).max(r);
            if i < 800 {
                area += dt * x.value(u + dt / 2.) * y.value(t - u - dt / 2.);
            }
            l * r
        } else {
            l + r
        };
        if !value.is_finite() || !area.is_finite() {
            return None;
        }
        min = min.min(value);
        max = max.max(value);
        result.pts.push([u, value]);
    }
    let mut spec = Spec::signal();
    spec.x = axes.geo().spec.x;
    spec.x_name = axes.geo().spec.x_name.clone();
    spec.y = fine_axis(min, max.max(min + 1e-9));
    let curves = if shift.is_some() {
        spec.x_name = "τ".into();
        spec.formulas = true;
        result.rows.push((
            "Integral im Ausschnitt".into(),
            format!("∫ ≈ {}", format_three(area)),
        ));
        vec![left, right, result]
    } else {
        vec![result]
    };
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(curves),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::tests::chart;

    fn sine(period: f64) -> Shape {
        let axes = Axes::of(&chart()).unwrap();
        Signal {
            form: Form::Sine,
            t0: 0.0,
            width: period,
            height: 1.0,
            base: 0.0,
            period: Some(period),
            from: None,
            to: None,
        }
        .shape(&axes, "s".into(), "BALLPOINT", 0, 2.0)
    }

    #[test]
    fn reconstruction_holds_or_interpolates_between_samples() {
        let mut seq = sine(1.);
        let axes = Axes::of(&chart()).unwrap();
        Signal::set_discrete(&mut seq, &axes, &[[0., 1.], [1., 3.]], None);
        for linear in [true, false] {
            let TransformedContent::Sampled { pts, .. } =
                reconstruct(&seq, linear).unwrap().content
            else {
                panic!()
            };
            assert_eq!(pts.len(), if linear { 2 } else { 3 });
            assert_eq!(pts[1], if linear { [1., 3.] } else { [1., 1.] });
        }
    }

    #[test]
    fn a_sine_sampled_well_keeps_its_shape_and_below_twice_its_frequency_aliases() {
        let axes = Axes::of(&chart()).unwrap();
        let s = sine(2.0);
        let fine = sample(&s, "x₁", &axes, false).unwrap();
        let TransformedContent::Curves(c) = &fine[0].content else {
            panic!()
        };
        assert!(c[0]
            .rows
            .iter()
            .any(|(w, f)| w == "Abtasttheorem erfüllt" && f == "f_s = 10·f₀ > 2·f₀"));
        assert!(
            c[0].rows
                .iter()
                .any(|(_, f)| f == "T_s = 0,2, f_s = 1/T_s = 5"),
            "{:?}",
            c[0].rows
        );
        assert_eq!(
            c.iter().filter(|c| !c.label.is_empty()).count(),
            2,
            "no alias"
        );
        assert!(
            c.iter()
                .all(|c| c.pts.len() > 2 || c.pts.len() == 2 && c.pts[0][0] == c.pts[1][0]),
            "every stem stands alone"
        );
        let TransformedContent::Discrete { stems, .. } = &fine[1].content else {
            panic!()
        };
        // x[5] = sin(2π·0,5·1) = 0, x[2] = sin(2π·0,5·0,4) = sin(0,4π).
        let at = |k: f64| stems.iter().find(|p| p[0] == k).unwrap()[1];
        assert!(
            at(5.0).abs() < 1e-9 && (at(2.0) - (0.4 * std::f64::consts::PI).sin()).abs() < 1e-9
        );
        let alias = sample(&s, "x₁", &axes, true).unwrap();
        let TransformedContent::Curves(c) = &alias[0].content else {
            panic!()
        };
        assert!(c[0]
            .rows
            .iter()
            .any(|(w, _)| w == "Abtasttheorem verletzt: Aliasing"));
        let a = c.iter().find(|c| c.label.starts_with("Alias")).unwrap();
        assert_eq!(a.label, "Alias: f = 0,125");
        assert!(a.dashed && a.tone == Tone::Warning);
        // Every sample lies on the alias.
        let TransformedContent::Discrete { stems, .. } = &alias[1].content else {
            panic!()
        };
        let ts = 1.0 / (0.5 * ALIAS);
        for p in stems {
            let t = p[0] * ts;
            let on = (TAU * -0.125 * t).sin();
            assert!((p[1] - on).abs() < 1e-9, "k = {}", p[0]);
        }
    }

    #[test]
    fn a_pulse_is_sampled_four_times_per_step_and_an_impulse_not_at_all() {
        let axes = Axes::of(&chart()).unwrap();
        let pulse = Signal::new(Form::Rect, 0.0, 1.0).shape(&axes, "p".into(), "BALLPOINT", 0, 2.0);
        assert_eq!(rate(&pulse, &axes, false), Some(4.0));
        assert!(!can_alias(&pulse) && rate(&pulse, &axes, true).is_none());
        let impulse =
            Signal::new(Form::Dirac, 0.0, 1.0).shape(&axes, "d".into(), "BALLPOINT", 0, 2.0);
        assert!(!can_sample(&impulse));
        assert!(sample(&impulse, "x₁", &axes, false).is_none());
    }
}
