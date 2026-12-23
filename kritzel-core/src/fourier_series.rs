//! The Fourier series of a periodic signal (user wish 2026-12-18, "Fourier series with partial sums"):
//! `x(t) = a₀/2 + Σ (aₙ·cos(nω₀t) + bₙ·sin(nω₀t))` with `ω₀ = 2π/T`, measured from t = 0 as in the exercises.
//!
//! Two charts beside the source: the signal (grey) with its fundamental `S₁` (dashed) and the partial sum `S₉`
//! (Gibbs' overshoot shows at the jumps), and the line spectrum `Aₙ = √(aₙ² + bₙ²)` over n. The formula box gives
//! the fundamental frequency, the DC part, the first coefficients as fractions of π where they are (`b₃ = 4/(3π)`)
//! and the general term when it follows one of the textbook patterns (`bₙ = 4/(nπ)` for odd n). Computed once on
//! request and when a linked source changes (a few milliseconds; never per frame).

use crate::convolution::part;
use crate::diagram::{Axis, Spec};
use crate::model::Shape;
use crate::signal::format_three;
use crate::signal::{format_value, Axes, Form, Signal};
use crate::signal_transform::{fine_axis, Curve, Tone, TransformResult, TransformedContent};
use std::f64::consts::{PI, TAU};

type Point = [f64; 2];

/// Harmonics in the partial sum and the line spectrum.
pub const ORDER: usize = 9;

/// `n` in subscript digits.
fn sub(n: usize) -> String {
    n.to_string()
        .chars()
        .map(|c| char::from_u32(0x2080 + c.to_digit(10).unwrap_or(0)).unwrap_or(c))
        .collect()
}

/// A coefficient as a fraction of π or π² where it is one (`4/(3π)`, `−8/π²`, `1/2`), else with three digits.
fn nice(v: f64) -> String {
    if v.abs() < 1e-6 {
        return "0".into();
    }
    // The simplest fraction first (4/π before 14/11); close to the precision of the coefficients.
    for q in 1..=12u32 {
        for (factor, pi) in [(1.0, ""), (PI, "π"), (PI * PI, "π²")] {
            let c = v * factor;
            let p = (c * f64::from(q)).round();
            if p == 0.0 || p.abs() > 64.0 || (v - p / f64::from(q) / factor).abs() > 3e-4 {
                continue;
            }
            let sign = if p < 0.0 { "−" } else { "" };
            let p = p.abs() as u32;
            let g = crate::phasor::gcd(u64::from(p), u64::from(q)) as u32;
            let (p, q) = (p / g, q / g);
            return match (pi, q) {
                ("", 1) => format!("{sign}{p}"),
                ("", _) => format!("{sign}{}", format_three(f64::from(p) / f64::from(q))),
                (_, 1) => format!("{sign}{p}/{pi}"),
                (_, _) => format!("{sign}{p}/({q}{pi})"),
            };
        }
    }
    format_three(v)
}

/// The general term of `c` (`c[n]` for n = 1 …) when it follows a textbook pattern: `C/(nπ)` or `C/(n²π²)`, for every
/// n or only the odd ones, with or without alternating signs. Returns (a word for the formula box, the formula).
fn general_term(c: &[f64], letter: &str) -> Option<(String, String)> {
    let scale = c.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    if scale < 1e-9 || c.len() < 5 {
        return None;
    }
    let zero = |v: f64| v.abs() < 1e-4 * scale;
    let odd_only = c
        .iter()
        .enumerate()
        .all(|(i, v)| (i + 1) % 2 == 1 || zero(*v));
    for power in [1i32, 2] {
        let k: Vec<(usize, f64)> = c
            .iter()
            .enumerate()
            .map(|(i, v)| (i + 1, v * ((i + 1) as f64 * PI).powi(power)))
            .filter(|(n, _)| !odd_only || n % 2 == 1)
            .collect();
        let base = k.first()?.1;
        if zero(base) {
            continue;
        }
        let same = |f: &dyn Fn(usize) -> f64| {
            k.iter()
                .all(|&(n, v)| (v - f(n) * base).abs() < 2e-3 * base.abs())
        };
        let denominator = if power == 1 { "nπ" } else { "n²π²" };
        let constant_text = nice(base);
        if constant_text.contains('π') {
            continue;
        }
        let word = if odd_only { "Nur ungerade n" } else { "" };
        if same(&|_| 1.0) {
            return Some((
                word.into(),
                format!("{letter}ₙ = {}/({denominator})", constant_text),
            ));
        }
        if !odd_only && same(&|n| if n % 2 == 1 { 1.0 } else { -1.0 }) {
            return Some((
                word.into(),
                format!("{letter}ₙ = (−1)^(n+1)·{}/({denominator})", constant_text),
            ));
        }
        if odd_only && same(&|n| if (n / 2) % 2 == 0 { 1.0 } else { -1.0 }) {
            return Some((
                word.into(),
                format!(
                    "{letter}ₙ = (−1)^((n−1)/2)·{}/({denominator})",
                    constant_text
                ),
            ));
        }
    }
    None
}

/// The coefficients `a₀ … a_ORDER`, `b₁ … b_ORDER` of a signal with period `period`, values tiny next to the largest
/// set to zero.
fn coefficients(value: &dyn Fn(f64) -> f64, period: f64, order: usize) -> (Vec<f64>, Vec<f64>) {
    const M: usize = 16384;
    let dt = period / M as f64;
    let xs: Vec<f64> = (0..M).map(|i| value((i as f64 + 0.5) * dt)).collect();
    let w0 = TAU / period;
    let mut a = vec![0.0; order + 1];
    let mut b = vec![0.0; order + 1];
    for n in 0..=order {
        // cos and sin of nω₀t by rotation from the first sample.
        let step = n as f64 * w0 * dt;
        let (sc, ss) = (step.cos(), step.sin());
        let first = n as f64 * w0 * 0.5 * dt;
        let (mut c, mut s) = (first.cos(), first.sin());
        let (mut sa, mut sb) = (0.0, 0.0);
        for &x in &xs {
            sa += x * c;
            sb += x * s;
            (c, s) = (c * sc - s * ss, s * sc + c * ss);
        }
        a[n] = 2.0 * sa / M as f64;
        b[n] = 2.0 * sb / M as f64;
    }
    let scale = a.iter().chain(&b).fold(0.0_f64, |m, v| m.max(v.abs()));
    for v in a.iter_mut().chain(b.iter_mut()) {
        if v.abs() < 1e-5 * scale.max(1e-12) {
            *v = 0.0;
        }
    }
    (a, b)
}

/// The partial sum `S_N(t)` up to the harmonic `order`.
fn partial(a: &[f64], b: &[f64], w0: f64, order: usize, t: f64) -> f64 {
    a[0] / 2.0
        + (1..=order)
            .map(|n| {
                let x = n as f64 * w0 * t;
                a[n] * x.cos() + b[n] * x.sin()
            })
            .sum::<f64>()
}

/// One term of the series as text: `4/π·sin(ω₀t)`, `−2/(3π)·cos(3ω₀t)`.
fn term(c: f64, n: usize, f: &str) -> String {
    let arg = if n == 1 {
        "ω₀t".to_owned()
    } else {
        format!("{n}ω₀t")
    };
    format!("{}·{f}({arg})", nice(c))
}

/// The Fourier series of the periodic signal `shape` (named `name`, e.g. `x₁`) on a chart with `axes`: the partial
/// sums beside the signal and its line spectrum. `None` for a signal that does not repeat without end or is made of
/// impulses.
pub fn series(shape: &Shape, name: &str, axes: &Axes) -> Option<Vec<TransformResult>> {
    series_order(shape, name, axes, ORDER)
}

/// Keep at least nine coefficients for recognizing a pattern even in a low partial sum.
pub fn series_order(
    shape: &Shape,
    name: &str,
    axes: &Axes,
    order: usize,
) -> Option<Vec<TransformResult>> {
    if !(1..=32).contains(&order) {
        return None;
    }
    let sig = Signal::of(shape)?;
    if matches!(sig.form, Form::Dirac | Form::Discrete) {
        return None;
    }
    let p = part(shape, sig, (0.0, 0.0));
    let period = p.period?;
    if p.impulsive || !p.has_curve() {
        return None;
    }
    let value = |t: f64| p.value(t);
    let (a, b) = coefficients(&value, period, order.max(ORDER));
    let w0 = TAU / period;
    let source = &axes.geo().spec;
    let (x0, x1) = axes.x_range();
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let x = if x1 - x0 >= period * 0.99 {
        source.x
    } else {
        fine_axis(0.0, 2.0 * period)
    };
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
    const SAMPLES: usize = 600;
    let ts: Vec<f64> = (0..=SAMPLES)
        .map(|i| x.min + (x.max - x.min) * i as f64 / SAMPLES as f64)
        .collect();
    let curve = |f: &dyn Fn(f64) -> f64| -> Vec<Point> { ts.iter().map(|&t| [t, f(t)]).collect() };
    let original = curve(&|t| p.value(t));
    let first = curve(&|t| partial(&a, &b, w0, 1, t));
    let sum = curve(&|t| partial(&a, &b, w0, order, t));

    let mut signal = Curve::new(original.clone(), format!("{name}({var})"));
    signal.tone = Tone::Neutral;
    let mut s1 = Curve::new(first.clone(), format!("S₁({var})"));
    s1.dashed = true;
    let fundamental: Vec<String> = [(a[1], "cos"), (b[1], "sin")]
        .iter()
        .filter(|(c, _)| *c != 0.0)
        .map(|&(c, f)| term(c, 1, f))
        .collect();
    s1.rows.push((
        "Grundschwingung".into(),
        if fundamental.is_empty() {
            "0".into()
        } else {
            fundamental.join(" + ").replace("+ −", "− ")
        },
    ));
    let mut sn = Curve::new(sum.clone(), format!("S{}({var})", sub(order)));
    sn.rows.push((
        String::new(),
        format!("= a₀/2 + Σ_{{n=1}}^{{{order}}} (aₙ·cos(nω₀{var}) + bₙ·sin(nω₀{var}))"),
    ));
    sn.rows.push((
        "Grundfrequenz".into(),
        format!(
            "f₀ = 1/T = {}, ω₀ = 2π/T = {}",
            format_three(1.0 / period),
            format_three(w0)
        ),
    ));
    if a[0] != 0.0 {
        sn.rows.push((
            "Gleichanteil".into(),
            format!("a₀/2 = {}", nice(a[0] / 2.0)),
        ));
    }
    let mut general = false;
    for (c, letter) in [(&a[1..], "a"), (&b[1..], "b")] {
        if c.iter().all(|v| *v == 0.0) {
            sn.rows.push((String::new(), format!("{letter}ₙ = 0")));
        } else if let Some(row) = general_term(c, letter) {
            sn.rows.push(row);
            general = true;
        }
    }
    // The first terms, each with its value.
    let mut terms: Vec<String> = Vec::new();
    for n in 1..=order {
        for (c, f) in [(a[n], "cos"), (b[n], "sin")] {
            if c != 0.0 && terms.len() < 3 {
                terms.push(term(c, n, f));
            }
        }
    }
    if !terms.is_empty() {
        let start = if a[0] != 0.0 {
            format!("{} + ", nice(a[0] / 2.0))
        } else {
            String::new()
        };
        sn.rows.push((
            String::new(),
            format!("{name}({var}) = {start}{} + …", terms.join(" + ")).replace("+ −", "− "),
        ));
    }
    if !general {
        for n in 1..=order.min(5) {
            for (c, letter) in [(a[n], "a"), (b[n], "b")] {
                if c != 0.0 {
                    sn.rows.push((
                        String::new(),
                        format!("{letter}{} = {} ≈ {}", sub(n), nice(c), format_value(c)),
                    ));
                }
            }
        }
    }
    if matches!(sig.form, Form::Rect | Form::Saw) {
        sn.rows.push((
            "An Sprüngen bleibt ≈ 9 % Überschwingen (Gibbs)".into(),
            String::new(),
        ));
    }
    let lo = original
        .iter()
        .chain(&sum)
        .map(|p| p[1])
        .fold(0.0_f64, f64::min);
    let hi = original
        .iter()
        .chain(&sum)
        .map(|p| p[1])
        .fold(0.0_f64, f64::max);
    let mut time_spec = Spec::signal();
    time_spec.x = x;
    time_spec.y = fine_axis(lo, hi.max(lo + 1e-9));
    time_spec.x_name = time;
    time_spec.y_name = format!("S{}({var})", sub(order));
    time_spec.x_pi = source.x_pi;

    // Line spectrum Aₙ over n.
    let stems: Vec<Point> = (0..=order)
        .map(|n| {
            let amp = if n == 0 {
                (a[0] / 2.0).abs()
            } else {
                a[n].hypot(b[n])
            };
            [n as f64, amp]
        })
        .collect();
    let top = stems.iter().map(|p| p[1]).fold(0.0_f64, f64::max);
    let mut lines = Spec::discrete();
    lines.x = Axis {
        min: -1.0,
        max: order as f64 + 1.0,
        step: 1.0,
    };
    lines.y = fine_axis(0.0, top.max(1e-9));
    lines.x_name = "n".into();
    lines.y_name = "Aₙ".into();
    Some(vec![
        TransformResult {
            spec: time_spec,
            content: TransformedContent::Curves(if order == 1 {
                vec![sn, signal]
            } else {
                vec![sn, s1, signal]
            }),
        },
        TransformResult {
            spec: lines,
            content: TransformedContent::Discrete {
                stems,
                label: "Aₙ = √(aₙ² + bₙ²)".into(),
            },
        },
    ])
}

/// Whether a signal has a Fourier series here (repeats without end, not made of impulses); cheap, for menus.
pub fn has_series(shape: &Shape) -> bool {
    Signal::of(shape).is_some_and(|sig| {
        !matches!(sig.form, Form::Dirac | Form::Discrete)
            && sig.period.is_some_and(|p| p > 0.0 && p.is_finite())
            && sig.from.is_none()
            && sig.to.is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::tests::chart;

    fn wave(form: Form, period: f64, height: f64, width: f64) -> Shape {
        let axes = Axes::of(&chart()).unwrap();
        Signal {
            form,
            t0: 0.0,
            width,
            height,
            base: 0.0,
            period: Some(period),
            from: None,
            to: None,
        }
        .shape(&axes, "w".into(), "BALLPOINT", 0, 2.0)
    }

    fn rows(r: &TransformResult) -> Vec<(String, String)> {
        match &r.content {
            TransformedContent::Curves(c) => c[0].rows.clone(),
            _ => panic!(),
        }
    }

    #[test]
    fn coefficients_read_as_fractions_of_pi() {
        assert_eq!(nice(4.0 / PI), "4/π");
        assert_eq!(nice(4.0 / (3.0 * PI)), "4/(3π)");
        assert_eq!(nice(-8.0 / (PI * PI)), "−8/π²");
        assert_eq!(nice(0.5), "0,5");
        assert_eq!(nice(2.0), "2");
    }

    #[test]
    fn a_square_wave_has_odd_sine_terms_two_over_n_pi() {
        let axes = Axes::of(&chart()).unwrap();
        // 1 on the first half of each period 2, 0 on the second: 1/2 + Σ 2/(nπ)·sin(nπt), n odd.
        let sq = wave(Form::Rect, 2.0, 1.0, 1.0);
        let r = series(&sq, "x₁", &axes).unwrap();
        assert_eq!(r.len(), 2);
        let rows = rows(&r[0]);
        let text: Vec<String> = rows.iter().map(|(w, f)| format!("{w}: {f}")).collect();
        assert!(
            text.iter().any(|t| t == "Gleichanteil: a₀/2 = 0,5"),
            "{text:?}"
        );
        assert!(
            text.iter().any(|t| t == "Nur ungerade n: bₙ = 2/(nπ)"),
            "{text:?}"
        );
        assert!(text.iter().any(|t| t == ": aₙ = 0"), "{text:?}");
        assert!(
            text.iter()
                .any(|t| t.contains("x₁(t) = 0,5 + 2/π·sin(ω₀t) + 2/(3π)·sin(3ω₀t)")),
            "{text:?}"
        );
        assert!(text.iter().any(|t| t.contains("Gibbs")));
        // The partial sum stays near the wave in the middle of a half period, and overshoots at the jump.
        let TransformedContent::Curves(c) = &r[0].content else {
            panic!()
        };
        let at = |pts: &[Point], t: f64| {
            pts.iter()
                .min_by(|a, b| (a[0] - t).abs().total_cmp(&(b[0] - t).abs()))
                .unwrap()[1]
        };
        assert!((at(&c[0].pts, 0.5) - 1.0).abs() < 0.08);
        assert!(c[0].pts.iter().map(|p| p[1]).fold(0.0, f64::max) > 1.05);
        // The line spectrum: A₀ = 0,5, A₁ = 2/π, A₂ = 0.
        let TransformedContent::Discrete { stems, .. } = &r[1].content else {
            panic!()
        };
        assert!((stems[0][1] - 0.5).abs() < 1e-3 && (stems[1][1] - 2.0 / PI).abs() < 1e-3);
        assert!(stems[2][1].abs() < 1e-6);
        assert_eq!(r[1].spec.x_name, "n");
    }

    #[test]
    fn a_sawtooth_alternates_and_a_pulse_alone_has_no_series() {
        let axes = Axes::of(&chart()).unwrap();
        // Saw 0 … 1 over T = 2: 1/2 − Σ 1/(nπ)·sin(nπt).
        let saw = wave(Form::Saw, 2.0, 1.0, 2.0);
        let text: Vec<String> = rows(&series(&saw, "x₁", &axes).unwrap()[0])
            .iter()
            .map(|(w, f)| format!("{w}: {f}"))
            .collect();
        assert!(text.iter().any(|t| t == ": bₙ = −1/(nπ)"), "{text:?}");
        let mut single = Signal::of(&saw).unwrap();
        single.period = None;
        single.form = Form::Rect;
        let pulse = single.shape(&axes, "p".into(), "BALLPOINT", 0, 2.0);
        assert!(series(&pulse, "x₁", &axes).is_none());
        assert!(!has_series(&pulse) && has_series(&saw));
    }
}
