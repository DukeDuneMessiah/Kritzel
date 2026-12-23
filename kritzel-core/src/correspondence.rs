//! Transform pairs of the signals in a chart, as a row of the formula box (user wish 2026-12-18, "Laplace/z table
//! lookup in the formula box": `e^(−at)·u(t) ○—● 1/(s + a)`). Only the exact pairs of the usual tables, written with
//! the signal's own numbers:
//!
//! - Laplace for what starts at a time and stays (step, ramp, decaying exponential) and for an impulse at t ≥ 0,
//!   the way control engineering reads them;
//! - Fourier for pulses (rectangle → sinc, triangle → sinc²), a periodic sine or cosine (two impulses at ±f₀), an
//!   impulse comb (a comb again) and an impulse before t = 0;
//! - the z-transform of a sequence `x[k]` (a polynomial in z⁻¹).
//!
//! Everything else (a square wave, a cut-off sine, an equation, a constant offset under a step) has no row: a row
//! that is only nearly right would teach the wrong pair.

use crate::model::Shape;
use crate::signal::{self, Form, Signal};
use std::f64::consts::PI;

/// The table a row comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Laplace,
    Fourier,
    Z,
}

impl Table {
    /// The word in front of the row (German, translated by the host).
    pub fn word(self) -> &'static str {
        match self {
            Table::Laplace => "Laplace",
            Table::Fourier => "Fourier",
            Table::Z => "z-Transformation",
        }
    }
}

/// The transform of the signal `shape`, called `name` (`x₁`) in the formula box: the table and the pair's right side,
/// for example `(Laplace, "X₁(s) = 2/s")`. `None` where the table has no exact pair.
pub fn row(shape: &Shape, name: &str) -> Option<(Table, String)> {
    let sig = Signal::of(shape)?;
    let big = capital(name);
    if crate::impulses::over_time(shape) {
        // One term per impulse: `X(s) = 2 + 3·e^(−s)`.
        let stems = crate::impulses::of(shape)?;
        let ahead = stems.iter().any(|p| p[0] < -1e-9);
        if stems.is_empty() || stems.len() > 6 {
            return None;
        }
        let terms: Vec<String> = stems
            .iter()
            .enumerate()
            .map(|(i, &[t, w])| {
                let size = if i > 0 { w.abs() } else { w };
                let term = if ahead {
                    format!("{}{}", factor(size), fourier_shift(t))
                } else {
                    top(size, t)
                };
                match i {
                    0 => term,
                    _ => format!(" {} {term}", sign(w)),
                }
            })
            .collect();
        let body = terms.concat();
        return Some(if ahead {
            (Table::Fourier, format!("{big}(f) = {body}"))
        } else {
            (Table::Laplace, format!("{big}(s) = {body}"))
        });
    }
    if sig.form == Form::Discrete {
        let stems: Vec<[f64; 2]> = signal::discrete_stems(shape)
            .into_iter()
            .map(|[k, v]| [k + sig.t0, v + sig.base])
            .collect();
        return z_row(&stems).map(|r| (Table::Z, format!("{big}(z) = {r}")));
    }
    let laplace = |body: String| Some((Table::Laplace, format!("{big}(s) = {body}")));
    let fourier = |body: String| Some((Table::Fourier, format!("{big}(f) = {body}")));
    let h = sig.height;
    let periodic = sig.period.is_some();
    let ranged = sig.from.is_some() || sig.to.is_some();
    // A constant offset is no part of a one-sided pair; on the Fourier side it is an impulse at f = 0.
    let offset = if sig.base.abs() < 1e-9 {
        String::new()
    } else {
        format!(" {} {}·δ(f)", sign(sig.base), num(sig.base.abs()))
    };
    match sig.form {
        Form::Step | Form::Ramp | Form::Exp if periodic || sig.base.abs() > 1e-9 => None,
        // The one-sided transform of a signal that starts before t = 0 is not its shifted pair: no row.
        Form::Step | Form::Ramp | Form::Exp if sig.t0 < -1e-9 => None,
        Form::Step => laplace(format!("{}/s", top(h, sig.t0))),
        Form::Ramp => {
            let slope = h / sig.width.max(1e-9);
            laplace(format!("{}/s²", top(slope, sig.t0)))
        }
        Form::Exp => {
            let a = 1.0 / sig.width.max(1e-9);
            let den = if (a - 1.0).abs() < 1e-9 {
                "(s + 1)".to_owned()
            } else {
                format!("(s + {})", num(a))
            };
            laplace(format!("{}/{den}", top(h, sig.t0)))
        }
        Form::Dirac if periodic => {
            if sig.base.abs() > 1e-9 || ranged {
                return None;
            }
            let t = sig.period?;
            let comb = format!("{}Σ δ(f − n{})", factor(h / t), per(1.0 / t));
            let shift = (sig.t0 / t).rem_euclid(1.0);
            let comb = if shift.min(1.0 - shift) < 1e-9 {
                comb
            } else {
                format!("{comb}·{}", fourier_shift(sig.t0))
            };
            fourier(comb)
        }
        Form::Dirac if sig.base.abs() > 1e-9 => None,
        Form::Dirac if sig.t0 >= -1e-9 => laplace(top(h, sig.t0)),
        Form::Dirac => fourier(format!("{}{}", factor(h), fourier_shift(sig.t0))),
        Form::Rect | Form::Triangle if periodic || ranged => None,
        Form::Rect => {
            let w = sig.width;
            let mid = sig.t0 + w / 2.0;
            let body = format!("{}sinc({}f)", factor(h * w), coefficient(w));
            fourier(format!("{}{offset}", shifted(body, mid)))
        }
        Form::Triangle => {
            let half = sig.width / 2.0;
            let mid = sig.t0 + half;
            let body = format!("{}sinc²({}f)", factor(h * half), coefficient(half));
            fourier(format!("{}{offset}", shifted(body, mid)))
        }
        Form::Sine if ranged => None,
        Form::Sine => {
            let t = sig.period?;
            let f0 = num(1.0 / t);
            // A·sin(2π(t − t₀)/T) = A·cos(2πf₀t + φ) with φ = −2πt₀/T − π/2.
            let phi = crate::phasor::wrap(-2.0 * PI * sig.t0 / t - PI / 2.0);
            let half = factor(h / 2.0);
            let lines = if phi.abs() < 1e-6 {
                format!("{half}[δ(f − {f0}) + δ(f + {f0})]")
            } else if (phi.abs() - PI).abs() < 1e-6 {
                format!("−{half}[δ(f − {f0}) + δ(f + {f0})]")
            } else if (phi + PI / 2.0).abs() < 1e-6 {
                format!("{}j[δ(f + {f0}) − δ(f − {f0})]", factor(h / 2.0))
            } else if (phi - PI / 2.0).abs() < 1e-6 {
                format!("{}j[δ(f − {f0}) − δ(f + {f0})]", factor(h / 2.0))
            } else {
                let p = crate::phasor::radians(phi.abs());
                let (a, b) = if phi > 0.0 { ("", "−") } else { ("−", "") };
                format!("{half}[e^({a}j{p})·δ(f − {f0}) + e^({b}j{p})·δ(f + {f0})]")
            };
            fourier(format!("{lines}{offset}"))
        }
        _ => None,
    }
}

/// `Σ x[k]·z^(−k)` of the stems, biggest power first, at most six terms (then "…").
fn z_row(stems: &[[f64; 2]]) -> Option<String> {
    let mut terms: Vec<(i64, f64)> = stems
        .iter()
        .filter(|[k, v]| v.abs() > 1e-9 && (k - k.round()).abs() < 1e-6)
        .map(|&[k, v]| (k.round() as i64, v))
        .collect();
    if terms.is_empty() {
        return None;
    }
    terms.sort_by_key(|(k, _)| *k);
    let more = terms.len() > 6;
    let mut out = String::new();
    for (i, &(k, v)) in terms.iter().take(6).enumerate() {
        let power = match k {
            0 => String::new(),
            1 => "z⁻¹".to_owned(),
            -1 => "z".to_owned(),
            k if k > 0 => format!("z⁻{}", superscript(k)),
            k => format!("z{}", superscript(-k)),
        };
        let body = if power.is_empty() {
            num(v.abs())
        } else if (v.abs() - 1.0).abs() < 1e-9 {
            power
        } else {
            format!("{}·{power}", num(v.abs()))
        };
        if i == 0 {
            if v < 0.0 {
                out.push('−');
            }
            out.push_str(&body);
        } else {
            out.push_str(&format!(" {} {body}", sign(v)));
        }
    }
    if more {
        out.push_str(" + …");
    }
    Some(out)
}

/// `x` → `X`; a nameless signal is `X`.
fn capital(name: &str) -> String {
    if name.is_empty() {
        "X".into()
    } else {
        crate::control::capital(name)
    }
}

/// A number as the formulas of the signals write it: at most three decimals, a true minus. Unlike
/// `signal::format_value` it keeps the decimal point: the table rows are stored language-neutral and get the
/// language's decimal sign when shown.
fn num(x: f64) -> String {
    let s = format!("{x:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.replace('-', "−")
    }
}

fn sign(x: f64) -> &'static str {
    if x < 0.0 {
        "−"
    } else {
        "+"
    }
}

/// An amplitude in front of a term: nothing for 1, a minus for −1, else the number and a dot.
fn factor(x: f64) -> String {
    if (x - 1.0).abs() < 1e-9 {
        String::new()
    } else if (x + 1.0).abs() < 1e-9 {
        "−".into()
    } else {
        format!("{}·", num(x))
    }
}

/// A number in front of a variable inside a function (`2f`, `f`, `0.5f`).
fn coefficient(x: f64) -> String {
    if (x - 1.0).abs() < 1e-9 {
        String::new()
    } else {
        num(x)
    }
}

/// `·n/T`-style step of a comb: `n` for 1, `n/2` for ½, `0.25n` otherwise.
fn per(step: f64) -> String {
    if (step - 1.0).abs() < 1e-9 {
        String::new()
    } else {
        let inverse = 1.0 / step;
        if (inverse - inverse.round()).abs() < 1e-9 && inverse.round() >= 2.0 {
            format!("/{}", inverse.round() as i64)
        } else {
            format!("·{}", num(step))
        }
    }
}

/// The numerator of a Laplace pair with the shift theorem: `h·e^(−t₀s)` for a start at t₀ > 0 (`2`, `e^(−3s)`,
/// `2·e^(−s)`).
fn top(h: f64, t0: f64) -> String {
    if t0.abs() < 1e-9 {
        return num(h);
    }
    let e = if (t0 - 1.0).abs() < 1e-9 {
        "e^(−s)".to_owned()
    } else {
        format!("e^(−{}s)", num(t0))
    };
    format!("{}{e}", factor(h))
}

/// The Fourier shift theorem: `e^(−j2π·t₀f)`.
fn fourier_shift(t0: f64) -> String {
    let (s, t) = if t0 < 0.0 { ("", -t0) } else { ("−", t0) };
    if (t - 1.0).abs() < 1e-9 {
        format!("e^({s}j2πf)")
    } else {
        format!("e^({s}j2π·{}f)", num(t))
    }
}

fn shifted(body: String, mid: f64) -> String {
    if mid.abs() < 1e-9 {
        body
    } else {
        format!("{body}·{}", fourier_shift(mid))
    }
}

fn superscript(n: i64) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            _ => '⁹',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shape(sig: serde_json::Value) -> Shape {
        let mut s = Shape {
            id: "s".into(),
            k: signal::KIND.into(),
            pen: "BALLPOINT".into(),
            c: 1,
            w: 2.0,
            p: vec![0.0, 0.0, 10.0, 10.0],
            d: None,
            f: None,
            extra: Default::default(),
        };
        s.extra.insert("sig".into(), sig);
        s
    }

    fn row_of(sig: serde_json::Value) -> Option<(Table, String)> {
        row(&shape(sig), "x₁")
    }

    #[test]
    fn steps_ramps_and_exponentials_read_from_the_laplace_table() {
        assert_eq!(
            row_of(json!({"f": "step", "t0": 0.0, "a": 2.0})),
            Some((Table::Laplace, "X₁(s) = 2/s".into()))
        );
        assert_eq!(
            row_of(json!({"f": "step", "t0": 3.0, "a": 1.0})).unwrap().1,
            "X₁(s) = e^(−3s)/s"
        );
        assert_eq!(
            row_of(json!({"f": "ramp", "t0": 0.0, "a": 2.0, "w": 1.0}))
                .unwrap()
                .1,
            "X₁(s) = 2/s²"
        );
        assert_eq!(
            row_of(json!({"f": "exp", "t0": 0.0, "a": 1.0, "w": 0.5}))
                .unwrap()
                .1,
            "X₁(s) = 1/(s + 2)"
        );
        assert_eq!(
            row_of(json!({"f": "dirac", "t0": 0.0, "a": 1.0})).unwrap(),
            (Table::Laplace, "X₁(s) = 1".into())
        );
        assert_eq!(
            row_of(json!({"f": "dirac", "t0": 2.0, "a": 1.0}))
                .unwrap()
                .1,
            "X₁(s) = e^(−2s)"
        );
        // Starting before t = 0, or sitting on an offset: the table has no such pair.
        assert_eq!(row_of(json!({"f": "step", "t0": -1.0, "a": 1.0})), None);
        assert_eq!(
            row_of(json!({"f": "step", "t0": 0.0, "a": 1.0, "y0": 1.0})),
            None
        );
    }

    #[test]
    fn pulses_sines_and_combs_read_from_the_fourier_table() {
        // rect(t) ○—● sinc(f); rect((t − 1)/2) ○—● 2·sinc(2f)·e^(−j2πf).
        assert_eq!(
            row_of(json!({"f": "rect", "t0": -0.5, "a": 1.0, "w": 1.0})),
            Some((Table::Fourier, "X₁(f) = sinc(f)".into()))
        );
        assert_eq!(
            row_of(json!({"f": "rect", "t0": 0.0, "a": 1.0, "w": 2.0}))
                .unwrap()
                .1,
            "X₁(f) = 2·sinc(2f)·e^(−j2πf)"
        );
        assert_eq!(
            row_of(json!({"f": "tri", "t0": -1.0, "a": 1.0, "w": 2.0}))
                .unwrap()
                .1,
            "X₁(f) = sinc²(f)"
        );
        // sin(2πt/2): f₀ = 0.5; cos; a shifted sine with its phase.
        assert_eq!(
            row_of(json!({"f": "sine", "t0": 0.0, "a": 2.0, "T": 2.0}))
                .unwrap()
                .1,
            "X₁(f) = j[δ(f + 0.5) − δ(f − 0.5)]"
        );
        assert_eq!(
            row_of(json!({"f": "sine", "t0": -0.5, "a": 2.0, "T": 2.0}))
                .unwrap()
                .1,
            "X₁(f) = [δ(f − 0.5) + δ(f + 0.5)]"
        );
        assert_eq!(
            row_of(json!({"f": "sine", "t0": -0.25, "a": 1.0, "T": 2.0}))
                .unwrap()
                .1,
            "X₁(f) = 0.5·[e^(−jπ/4)·δ(f − 0.5) + e^(jπ/4)·δ(f + 0.5)]"
        );
        // A comb of period 2 is a comb of spacing ½ and weight ½.
        assert_eq!(
            row_of(json!({"f": "dirac", "t0": 0.0, "a": 1.0, "T": 2.0}))
                .unwrap()
                .1,
            "X₁(f) = 0.5·Σ δ(f − n/2)"
        );
        // A cut-off sine or a square wave: no exact pair.
        assert_eq!(
            row_of(json!({"f": "sine", "t0": 0.0, "a": 1.0, "T": 2.0, "to": 3.0})),
            None
        );
        assert_eq!(
            row_of(json!({"f": "rect", "t0": 0.0, "a": 1.0, "w": 1.0, "T": 2.0})),
            None
        );
    }

    #[test]
    fn a_sequence_becomes_a_polynomial_in_z() {
        let mut s = shape(json!({"f": "discrete", "t0": 0.0, "a": 1.0}));
        s.extra.insert(
            "stems".into(),
            json!([[0, 1.0], [1, 2.0], [2, -1.0], [3, 0.0]]),
        );
        assert_eq!(
            row(&s, "x₁"),
            Some((Table::Z, "X₁(z) = 1 + 2·z⁻¹ − z⁻²".into()))
        );
    }
}
