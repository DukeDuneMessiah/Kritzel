//! A typed or handwritten formula that is one of the signal forms: `2·sin(2π·t)`, `rect((t−1)/2)`, `3·e^(−2t)·ε(t)`.
//! It becomes that form instead of a mere equation, so it gets the handles of a drawn signal, its exact spectrum
//! (lines instead of a smeared window), phasors, the Laplace transform and the steps of the solution. The text stays
//! as it was typed for as long as it says the same as the curve.

use crate::model::Shape;
use crate::plot_expression::Expression;
use crate::signal::{Axes, Form, Signal};
use crate::signal_domain::Kind;
use std::f64::consts::{FRAC_PI_2, TAU};

const KEY: &str = "typed";

/// Draws `source` as the signal form it is. `false`: it is another function, or nothing of it would show.
pub fn set(shape: &mut Shape, axes: &Axes, source: &str) -> bool {
    let Some(sig) = read(source) else {
        return false;
    };
    if !Kind::of(&axes.geo().spec).forms().contains(&sig.form) || !sig.shows(axes) {
        return false;
    }
    shape.extra.remove("expr");
    shape.extra.insert(KEY.into(), source.trim().into());
    sig.apply(shape, axes);
    true
}

/// The text a signal was typed as, while the signal still is that function.
pub fn text(shape: &Shape) -> Option<&str> {
    let source = shape.extra.get(KEY)?.as_str()?;
    let sig = Signal::of(shape)?;
    let ends = sig.from.is_none() && sig.to.is_none();
    (ends && same(&Expression::parse(source)?, &sig)).then_some(source)
}

pub(crate) fn forget(shape: &mut Shape) {
    shape.extra.remove(KEY);
}

/// A formula with its period behind it, `rect(t − 0,5), T = 2`: the formula and the period.
pub fn split_period(source: &str) -> (&str, Option<f64>) {
    let found = source.rsplit_once('=').and_then(|(before, value)| {
        let before = before.trim_end().strip_suffix('T')?.trim_end();
        let before = before.strip_suffix([',', ';'])?;
        let period = Expression::parse(value.trim())?.constant()?;
        (period > 0.0).then_some((before.trim_end(), Some(period)))
    });
    found.unwrap_or((source, None))
}

/// The signal form a formula stands for.
pub fn read(source: &str) -> Option<Signal> {
    let (once, period) = split_period(source);
    let Some(period) = period else {
        return read_once(source);
    };
    let mut sig = match crate::impulses::parse(once).as_deref() {
        Some([[t, weight]]) => Signal::new(Form::Dirac, *t, *weight),
        Some(_) => return None,
        None => read_once(once)?,
    };
    let fits = match sig.form {
        Form::Dirac => true,
        Form::Rect | Form::Triangle => sig.width <= period * (1.0 + 1e-9),
        _ => false,
    };
    sig.period = Some(period);
    fits.then_some(sig)
}

fn read_once(source: &str) -> Option<Signal> {
    let whole = Expression::parse(source)?;
    let body = source.rsplit_once('=').map_or(source, |(_, b)| b);
    let body = body
        .to_ascii_lowercase()
        .replace('ε', "u")
        .replace("step(", "u(")
        .replace("cos(", "cosine(");
    let sig = [
        ("sin(", Form::Sine),
        ("cosine(", Form::Sine),
        ("rect(", Form::Rect),
        ("tri(", Form::Triangle),
        ("ramp(", Form::Ramp),
        ("u(", Form::Step),
        ("u(", Form::Exp),
        ("u(", Form::Ramp),
    ]
    .into_iter()
    .filter(|(name, _)| body.matches(name).count() == 1)
    .find_map(|(name, form)| {
        let (slope, offset) = straight(argument(&body, name)?)?;
        let sig = fitted(&whole, form, slope, offset, name == "cosine(")?;
        same(&whole, &sig).then_some(sig)
    });
    sig
}

/// What stands in the brackets after `name`.
fn argument<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let at = body.find(name)?;
    // `u(` at the end of another name is not the step.
    if body[..at].ends_with(|c: char| c.is_ascii_alphabetic() && !matches!(c, 't' | 'x' | 'i')) {
        return None;
    }
    let rest = &body[at + name.len()..];
    let mut depth = 1;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(&rest[..i]);
        }
    }
    None
}

/// `slope·t + offset` of a linear argument.
fn straight(text: &str) -> Option<(f64, f64)> {
    let g = Expression::parse(text)?;
    let offset = g.value(0.0);
    let slope = g.value(1.0) - offset;
    let on = |t: f64| (g.value(t) - offset - slope * t).abs() < 1e-9 * (1.0 + (slope * t).abs());
    (slope.abs() > 1e-9 && [2.7, -3.3, 11.0].into_iter().all(on)).then_some((slope, offset))
}

/// The form with this argument, height and level read off the function.
fn fitted(f: &Expression, form: Form, slope: f64, offset: f64, cosine: bool) -> Option<Signal> {
    let zero = -offset / slope;
    let unit = 1.0 / slope.abs();
    let mut sig = Signal::new(form, zero, unit);
    sig.period = None;
    let positive = slope > 0.0;
    match form {
        Form::Sine => {
            let period = TAU * unit;
            let quarter = if cosine { FRAC_PI_2 / slope } else { 0.0 };
            sig.t0 = zero - quarter;
            sig.width = period;
            sig.period = Some(period);
            let (top, low) = (
                f.value(sig.t0 + period / 4.0),
                f.value(sig.t0 - period / 4.0),
            );
            sig.height = (top - low) / 2.0;
            sig.base = (top + low) / 2.0;
            sig.t0 = sig.t0.rem_euclid(period);
            if period - sig.t0 < 1e-9 * period {
                sig.t0 = 0.0;
            }
        }
        Form::Rect | Form::Triangle => {
            sig.width = if form == Form::Rect { unit } else { 2.0 * unit };
            sig.t0 = zero - sig.width / 2.0;
            sig.base = f.value(zero + 5.0 * sig.width);
            sig.height = f.value(zero) - sig.base;
        }
        Form::Step if positive => {
            sig.base = f.value(zero - 1.0);
            sig.height = f.value(zero + 1.0) - sig.base;
        }
        Form::Ramp if positive => {
            sig.base = f.value(zero - 1.0);
            sig.width = 1.0;
            sig.height = f.value(zero + 1.0) - sig.base;
        }
        Form::Exp if positive => {
            sig.base = f.value(zero - 1.0);
            // A hair after the switch, where rounding cannot fall before it.
            let start = zero + 1e-9 * (1.0 + zero.abs());
            sig.height = f.value(start) - sig.base;
            let ratio = (f.value(start + 0.01) - sig.base) / sig.height;
            if !(ratio > 0.0 && ratio < 1.0) {
                return None;
            }
            sig.width = -0.01 / ratio.ln();
        }
        _ => return None,
    }
    let good = [sig.t0, sig.width, sig.height, sig.base];
    let flat = sig.height.abs() < 1e-9;
    (good.iter().all(|v| v.is_finite()) && !flat && sig.width > 1e-6).then_some(sig)
}

/// Whether formula and signal agree everywhere one looks.
fn same(f: &Expression, sig: &Signal) -> bool {
    if matches!(
        sig.form,
        Form::Equation | Form::Discrete | Form::Sampled | Form::Dirac
    ) {
        return false;
    }
    let reach = sig.period.unwrap_or(sig.width).max(1e-6);
    let size = sig.height.abs() + sig.base.abs();
    let ends = [sig.t0, sig.t0 + sig.width];
    (0..64).all(|i| {
        let t = sig.t0 + reach * (f64::from(i) * 0.137_3 - 4.2);
        // Right at a jump the two may disagree about the side.
        if ends.iter().any(|e| (t - e).abs() < 1e-3 * reach) && sig.period.is_none() {
            return true;
        }
        (f.value(t) - sig.value(t, true)).abs() <= 2e-4 * size
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pulse_train_is_written_and_read_with_its_period() {
        for (text, form, t0, width, height, period) in [
            ("rect(t − 0,5), T = 2", Form::Rect, 0.0, 1.0, 1.0, 2.0),
            (
                "x₁(t) = 1.5·rect((t−1)/0.5); T=1",
                Form::Rect,
                0.75,
                0.5,
                1.5,
                1.0,
            ),
            ("tri(t), T = 4", Form::Triangle, -1.0, 2.0, 1.0, 4.0),
            ("2δ(t−1), T = 3", Form::Dirac, 1.0, 1.0, 2.0, 3.0),
        ] {
            let s = read(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((s.form, s.period), (form, Some(period)), "{text}");
            assert!(
                (s.t0 - t0).abs() < 1e-9 && (s.height - height).abs() < 1e-9,
                "{text}"
            );
            assert!(
                form == Form::Dirac || (s.width - width).abs() < 1e-9,
                "{text}"
            );
            // What the chart writes and what it offers for typing read back as the same train.
            for again in [Some(s.formula("t")), s.editable_expr("t")] {
                let Some(again) = again else { continue };
                let t = read(&again).unwrap_or_else(|| panic!("{again}"));
                assert_eq!(t.period, s.period, "{again}");
                assert!((t.t0 - s.t0).abs() < 1e-6, "{again}");
            }
        }
        // Wider than its period, or nothing that repeats.
        for text in [
            "rect(t/3), T = 2",
            "sin(t), T = 2",
            "rect(t), T = 0",
            "rect(t), T =",
        ] {
            assert!(read(text).is_none(), "{text}");
        }
    }
    use std::f64::consts::PI;

    #[test]
    fn typed_formulas_are_the_forms_one_draws() {
        let of = |text: &str| {
            let s = read(text).unwrap_or_else(|| panic!("{text}"));
            let r = |v: f64| (v * 1e4).round() / 1e4;
            (s.form, r(s.t0), r(s.width), r(s.height), r(s.base))
        };
        assert_eq!(of("x(t) = 2·sin(2π·t)"), (Form::Sine, 0.0, 1.0, 2.0, 0.0));
        assert_eq!(of("1,5cos(pi*t)+1"), (Form::Sine, 1.5, 2.0, 1.5, 1.0));
        assert_eq!(of("sin(t - π/2)").1, (PI / 2.0 * 1e4).round() / 1e4);
        assert_eq!(of("-sin(-t)"), of("sin(t)"));
        assert_eq!(of("rect((t−1)/2)"), (Form::Rect, 0.0, 2.0, 1.0, 0.0));
        assert_eq!(of("3·tri(t/2)"), (Form::Triangle, -2.0, 4.0, 3.0, 0.0));
        assert_eq!(of("2ε(t−1)"), (Form::Step, 1.0, 1.0, 2.0, 0.0));
        assert_eq!(of("2*exp(-t/3)*u(t)"), (Form::Exp, 0.0, 3.0, 2.0, 0.0));
        assert_eq!(of("e^(−2t)·ε(t)"), (Form::Exp, 0.0, 0.5, 1.0, 0.0));
        assert_eq!(of("0,5·t·ε(t)"), (Form::Ramp, 0.0, 1.0, 0.5, 0.0));
        for other in [
            "sin(t)·t",
            "sin(t)+cos(t)",
            "sin(t^2)",
            "e^(−t)",
            "e^(−t)·sin(t)·ε(t)",
            "t^2",
            "u(t) − u(t−1)",
            "sin(t)·ε(t)",
            "2",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }
}
