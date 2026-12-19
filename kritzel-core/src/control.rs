//! Views for signals & systems and control engineering (2026-12-18): the phasor diagram of sinusoids with the
//! transfer function at their frequency, and for a transfer function `H(s)` its Nyquist curve (with stability
//! margins), its step response (with final value, overshoot, rise and settling time) and the closed loop
//! `T = H/(1 + H)`.
//!
//! Each returns a [`TransformResult`]: a new chart beside the source, made once on request (never per frame). Words
//! for the formula box are German UI strings the UI translates; formulas are language-neutral.

use crate::convolution::three;
use crate::diagram::{Axis, Spec};
use crate::model::Shape;
use crate::phasor::{self, Phasor};
use crate::signal::{format_value, ArrowAt};
use crate::signal_transform::{
    bode_rows, db_axis, deg_axis, fine_axis, fine_step, log_grid, BodePair, Curve, Tone,
    TransformResult, TransformedContent,
};
use crate::transfer::{Cx, Transfer};
use std::f64::consts::{PI, TAU};

type Point = [f64; 2];

/// A complex plane around `x0 … x1`, `y0 … y1` (always with the origin) whose two axes share one step, so the
/// chart can show it at equal scale and angles stay true.
pub(crate) fn plane(x0: f64, x1: f64, y0: f64, y1: f64) -> Spec {
    let (ax, ay) = (fine_axis(x0, x1), fine_axis(y0, y1));
    let step = ax.step.max(ay.step);
    let fit = |lo: f64, hi: f64| {
        let min = (lo.min(0.0) / step).floor() * step;
        let mut max = (hi.max(0.0) / step).ceil() * step;
        if max - hi < step * 0.15 {
            max += step * 0.5;
        }
        let min = if lo - min < step * 0.15 && min < 0.0 {
            min - step * 0.5
        } else {
            min
        };
        Axis { min, max, step }
    };
    Spec {
        x: fit(x0, x1),
        y: fit(y0, y1),
        x_name: "Re".into(),
        y_name: "Im".into(),
        ..Spec::gauss_plane()
    }
}

/// `x₁` → `X₁` (the phasor of a signal gets its capital letter).
fn capital(name: &str) -> String {
    let mut c = name.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The phasor diagram of the periodic signals among `shapes` (named `names` in the formula box), all of the same
/// frequency as the first one (or as `pair`'s input). With a `pair` (input, output) also `H(jω) = Y/X` as a dashed
/// arrow and the phase shift as an arc, with the polar, exponential and cartesian forms, the gain in dB and the time
/// shift in the formula box. `None` when no signal has a phasor.
pub fn phasor_diagram(
    shapes: &[&Shape],
    names: &[String],
    pair: Option<(usize, usize)>,
    var: &str,
) -> Option<TransformResult> {
    let axis = Var::of(var);
    let all = phasor::phasors(shapes);
    let reference = match pair {
        Some((i, _)) => all.iter().find(|(k, _)| *k == i)?.1,
        None => all.first()?.1,
    };
    let list: Vec<(usize, Phasor)> = all
        .into_iter()
        .filter(|(_, p)| p.same_frequency(&reference))
        .collect();
    let name = |i: usize| {
        names
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("x{}", i + 1))
    };
    let h = pair.and_then(|(i, o)| {
        let x = list.iter().find(|(k, _)| *k == i)?.1;
        let y = list.iter().find(|(k, _)| *k == o)?.1;
        Some((i, o, x, y, phasor::transfer(&x, &y)?))
    });
    // H and the phase shift first (the answer, on top of the formula box; drawn below the phasors).
    let mut curves = Vec::new();
    let mut reach: f64 = list.iter().fold(0.0, |m, (_, p)| m.max(p.amp));
    let w = if axis.angle {
        "ω".to_owned()
    } else {
        phasor::radians(reference.omega)
    };
    if let Some((i, o, x, y, t)) = h {
        reach = reach.max(t.gain);
        let (xn, yn) = (capital(&name(i)), capital(&name(o)));
        let mut c = Curve::new(
            vec![[0.0, 0.0], [t.h.0, t.h.1]],
            format!("H(j{w}) = {yn}/{xn} = {}", phasor::polar(t.h)),
        );
        if t.shift.abs() > 1e-9 {
            c.rows
                .push((String::new(), format!("= {}", phasor::exponential(t.h))));
        }
        c.rows.extend([
            (String::new(), format!("= {}", phasor::cartesian(t.h))),
            (
                String::new(),
                format!(
                    "|H| = {} dB",
                    format_value((t.gain_db * 100.0).round() / 100.0)
                ),
            ),
            (
                if t.shift > 1e-9 {
                    "Ausgang eilt vor"
                } else if t.shift < -1e-9 {
                    "Ausgang eilt nach"
                } else {
                    "In Phase"
                }
                .into(),
                if axis.angle {
                    String::new()
                } else {
                    format!("Δt = {}{}", format_value(t.lead_time.abs()), axis.after())
                },
            ),
        ]);
        if !t.exact {
            c.rows
                .push(("Aus den Grundschwingungen".into(), String::new()));
        }
        c.arrow = ArrowAt::End;
        c.dashed = true;
        c.tone = Tone::Neutral;
        curves.push(c);
        if t.shift.abs() > 1e-6 {
            let r = 0.3 * x.amp.min(y.amp).max(reach * 0.15);
            let mut arc = Curve::new(
                phasor::arc(x.phase, y.phase, r),
                format!("Δφ = {}", phasor::degrees(t.shift)),
            );
            arc.rows = vec![(String::new(), format!("= {} rad", phasor::radians(t.shift)))];
            arc.arrow = ArrowAt::End;
            arc.source = Some(o);
            curves.push(arc);
        }
    }
    // Several phasors without a pair (user feedback 2026-12-18, "three sines: see their phase shifts"): fewer rows
    // each, so the box stays readable.
    let many = pair.is_none() && list.len() >= 3;
    let mut phasor_curves = Vec::new();
    for (i, p) in &list {
        let mark = if p.exact { "" } else { "≈ " };
        let mut c = Curve::new(
            phasor::arrow(p),
            format!("{mark}{} = {}", capital(&name(*i)), phasor::polar(p.cx())),
        );
        if p.phase.abs() > 1e-9 && !many {
            c.rows
                .push((String::new(), format!("= {}", phasor::exponential(p.cx()))));
        }
        c.rows.push((
            String::new(),
            format!(
                "{}({}) = {}",
                name(*i),
                axis.arg,
                phasor::time_form(p, axis.wt)
            ),
        ));
        if !p.exact {
            c.rows.push(("Grundschwingung".into(), String::new()));
        }
        c.arrow = ArrowAt::End;
        c.source = Some(*i);
        c.phasor_of = Some(*i);
        phasor_curves.push(c);
    }
    let mut extra = Vec::new();
    if pair.is_none() && list.len() >= 2 {
        let (shifts, sum) = phase_shifts(&list, &name, reach, many, axis);
        extra = shifts;
        let names: Vec<String> = list.iter().map(|(i, _)| capital(&name(*i))).collect();
        let sum_name = if names.len() <= 4 {
            names.join(" + ")
        } else {
            "ΣX".into()
        };
        if sum.amp < 0.02 * reach {
            // The phasors cancel: no arrow, the fact goes on the first phasor's rows.
            if let Some(first) = phasor_curves.first_mut() {
                first.rows.push(("Summe".into(), format!("{sum_name} = 0")));
                if three_phase(&list) {
                    first
                        .rows
                        .push(("Symmetrisches Drehstromsystem".into(), "120°".into()));
                }
            }
            if three_phase(&list) {
                extra.extend(line_voltages(&list, &name));
            }
        } else {
            reach = reach.max(sum.amp);
            let mut c = Curve::new(
                phasor::arrow(&sum),
                format!("{sum_name} = {}", phasor::polar(sum.cx())),
            );
            c.rows.push((
                "Summe".into(),
                format!("Σ({}) = {}", axis.arg, phasor::time_form(&sum, axis.wt)),
            ));
            c.arrow = ArrowAt::End;
            c.dashed = true;
            c.tone = Tone::Neutral;
            extra.push(c);
        }
    }
    curves.extend(phasor_curves);
    curves.extend(extra);
    let r = reach.max(1e-9) * 1.1;
    let mut spec = plane(-r, r, -r, r);
    spec.phasor = true;
    spec.x.min = -spec.x.max.max(-spec.x.min);
    spec.x.max = -spec.x.min;
    spec.y = spec.x;
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(curves),
    })
}

/// The phase shift of every phasor against the first one (the reference) as an arc with its angle, lead or lag; and
/// the sum phasor (superposition at one frequency, e.g. `u = u_R + u_L`). Arcs get growing radii so they do not
/// cover each other. `list` is not empty.
fn phase_shifts(
    list: &[(usize, Phasor)],
    name: &dyn Fn(usize) -> String,
    reach: f64,
    many: bool,
    axis: Var,
) -> (Vec<Curve>, Phasor) {
    let (r_index, reference) = list[0];
    let mut out = Vec::new();
    let small = list.iter().fold(f64::INFINITY, |m, (_, p)| m.min(p.amp));
    for (k, (i, p)) in list.iter().enumerate().skip(1) {
        let shift = phasor::wrap(p.phase - reference.phase);
        if shift.abs() < 1e-6 {
            continue;
        }
        let radius = (0.22 + 0.12 * (k - 1) as f64) * small.min(reach).max(reach * 0.35);
        let (xr, xo) = (capital(&name(r_index)), capital(&name(*i)));
        let mut arc = Curve::new(
            phasor::arc(reference.phase, p.phase, radius),
            format!("∠{xo} − ∠{xr} = {}", phasor::degrees(shift)),
        );
        if !many {
            arc.rows
                .push((String::new(), format!("= {} rad", phasor::radians(shift))));
        }
        let word = if (shift.abs() - PI).abs() < 1e-3 {
            "Gegenphasig"
        } else if shift > 0.0 {
            "Eilt vor"
        } else {
            "Eilt nach"
        };
        arc.rows.push((
            word.into(),
            if axis.angle {
                xo
            } else {
                format!(
                    "{xo}, Δt = {}{}",
                    format_value(shift.abs() / p.omega),
                    axis.after()
                )
            },
        ));
        arc.arrow = ArrowAt::End;
        arc.source = Some(*i);
        out.push(arc);
    }
    let total = list.iter().fold(Cx(0.0, 0.0), |acc, (_, p)| {
        Cx(acc.0 + p.cx().0, acc.1 + p.cx().1)
    });
    let sum = Phasor {
        amp: total.abs(),
        phase: phasor::wrap(total.arg()),
        omega: reference.omega,
        offset: list.iter().map(|(_, p)| p.offset).sum(),
        exact: list.iter().all(|(_, p)| p.exact),
    };
    (out, sum)
}

/// How the chart's x axis reads in formulas: `t` (also `t/ms`, `t/s`), `x` for a function, or the angle `ωt` (then
/// ω is the symbol, not a number, and a time shift has no meaning).
#[derive(Clone, Copy)]
struct Var {
    /// The argument in `x₁(t)`.
    arg: &'static str,
    /// The variable inside the sine: `t`, `x` or `ωt`.
    wt: &'static str,
    angle: bool,
    /// The unit of time of the axis (`t/ms`), written after a time shift.
    unit: Option<&'static str>,
}

impl Var {
    /// ` ms` after a time on an axis in ms, nothing without a unit.
    fn after(self) -> String {
        self.unit.map(|u| format!(" {u}")).unwrap_or_default()
    }

    fn of(name: &str) -> Var {
        match name {
            "x" => Var {
                arg: "x",
                wt: "x",
                angle: false,
                unit: None,
            },
            "ωt" => Var {
                arg: "t",
                wt: "ωt",
                angle: true,
                unit: None,
            },
            _ => Var {
                arg: "t",
                wt: "t",
                angle: false,
                unit: crate::signal_domain::time_unit(name),
            },
        }
    }
}

/// The line-to-line phasors of a symmetric three-phase system (user wish 2026-12-18): `U₁₂ = U₁ − U₂`, drawn from the
/// tip of U₂ to the tip of U₁ as in the textbook picture, with `√3` and the 30° against the phase phasor.
fn line_voltages(list: &[(usize, Phasor)], name: &dyn Fn(usize) -> String) -> Vec<Curve> {
    let mut out = Vec::new();
    for k in 0..3 {
        let ((i, a), (j, b)) = (list[k], list[(k + 1) % 3]);
        let (na, nb) = (capital(&name(i)), capital(&name(j)));
        let line = a.cx().sub(b.cx());
        // `X₁` and `X₂` share their letter: `X₁₂`; other names: just the difference.
        let joined = match (na.chars().next(), nb.chars().next()) {
            (Some(la), Some(lb)) if la == lb => {
                Some(format!("{na}{}", nb.chars().skip(1).collect::<String>()))
            }
            _ => None,
        };
        let label = match &joined {
            Some(n) => format!("{n} = {na} − {nb} = {}", phasor::polar(line)),
            None => format!("{na} − {nb} = {}", phasor::polar(line)),
        };
        let lead = phasor::wrap(line.arg() - a.phase).to_degrees().round();
        let (sign, deg) = if lead < 0.0 {
            ("−", -lead)
        } else {
            ("", lead)
        };
        let mut c = Curve::new(
            vec![[b.cx().0, b.cx().1], [line.0 + b.cx().0, line.1 + b.cx().1]],
            label,
        );
        c.rows.push((
            "Leiterspannung".into(),
            format!("√3·{na}·e^({sign}j{}°)", format_value(deg)),
        ));
        c.arrow = ArrowAt::End;
        c.dashed = true;
        c.tone = Tone::Neutral;
        out.push(c);
    }
    out
}

/// Three phasors of equal amplitude, 120° apart: a symmetric three-phase system.
fn three_phase(list: &[(usize, Phasor)]) -> bool {
    if list.len() != 3 {
        return false;
    }
    let amp = list[0].1.amp;
    let equal = list.iter().all(|(_, p)| (p.amp - amp).abs() <= 0.05 * amp);
    let apart = (0..3).all(|a| {
        (a + 1..3).all(|b| {
            let d = phasor::wrap(list[a].1.phase - list[b].1.phase).abs();
            (d - 2.0 * PI / 3.0).abs() < 3f64.to_radians()
        })
    });
    equal && apart
}

/// Stability margins of an open loop `L(jω)`, read from the curve: phase margin at |L| = 1 and gain margin at
/// ∠L = −180°.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    /// (phase margin in degrees, crossover ω).
    pub phase: Option<(f64, f64)>,
    /// (gain margin in dB, ω where the phase is −180°).
    pub gain: Option<(f64, f64)>,
}

/// Unwrapped phase in degrees along the samples, starting on (−180°, 180°].
fn unwrapped(h: &[Cx]) -> Vec<f64> {
    let mut out = Vec::with_capacity(h.len());
    let mut last: Option<f64> = None;
    for v in h {
        let mut a = v.arg().to_degrees();
        if let Some(prev) = last {
            while a - prev > 180.0 {
                a -= 360.0;
            }
            while a - prev < -180.0 {
                a += 360.0;
            }
        }
        out.push(a);
        last = Some(a);
    }
    out
}

/// The margins of `tf` as an open loop.
pub fn margins(tf: &Transfer) -> Margins {
    let ws: Vec<f64> = log_grid(omega_range(tf), 2000).collect();
    let h: Vec<Cx> = ws.iter().map(|&w| tf.eval(Cx(0.0, w))).collect();
    let phase = unwrapped(&h);
    let mut out = Margins {
        phase: None,
        gain: None,
    };
    for k in 1..ws.len() {
        let (m0, m1) = (h[k - 1].abs(), h[k].abs());
        if out.phase.is_none()
            && m0.is_finite()
            && m1.is_finite()
            && (m0 - 1.0) * (m1 - 1.0) <= 0.0
            && m0 != m1
        {
            let a = (m0 - 1.0) / (m0 - m1);
            let w = ws[k - 1] + a * (ws[k] - ws[k - 1]);
            let p = phase[k - 1] + a * (phase[k] - phase[k - 1]);
            // Phase margin: distance to −180° on the same branch.
            let pm = p + 180.0 - 360.0 * ((p + 180.0) / 360.0).floor();
            let pm = if pm > 180.0 { pm - 360.0 } else { pm };
            out.phase = Some((pm, w));
        }
        let (p0, p1) = (phase[k - 1] + 180.0, phase[k] + 180.0);
        let crosses = |q0: f64, q1: f64| q0 * q1 <= 0.0 && q0 != q1;
        if out.gain.is_none() {
            for turn in [0.0, 360.0, -360.0] {
                if crosses(p0 + turn, p1 + turn) {
                    let a = (p0 + turn) / ((p0 + turn) - (p1 + turn));
                    let m = m0 + a * (m1 - m0);
                    if m.is_finite() && m > 1e-12 {
                        let w = ws[k - 1] + a * (ws[k] - ws[k - 1]);
                        out.gain = Some((-20.0 * m.log10(), w));
                    }
                    break;
                }
            }
        }
    }
    out
}

/// The ω range (log10 exponents) around the poles and zeros, wide enough to see where the curve starts and ends.
fn omega_range(tf: &Transfer) -> (f64, f64) {
    let corners: Vec<f64> = tf
        .poles()
        .into_iter()
        .chain(tf.zeros())
        .map(|[re, im]| re.hypot(im))
        .filter(|w| *w > 1e-9 && w.is_finite())
        .collect();
    if corners.is_empty() {
        return (-2.0, 2.0);
    }
    let lo = corners.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = corners.iter().copied().fold(0.0_f64, f64::max);
    let a = (lo / 100.0).log10().floor();
    let b = (hi * 100.0).log10().ceil();
    (a.max(b - 9.0), b)
}

/// Splits a curve where it leaves `|z| ≤ cap` (towards a pole on the imaginary axis) into pieces of two or more
/// points.
pub(crate) fn pieces(pts: &[Point], cap: f64) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut cur: Vec<Point> = Vec::new();
    for p in pts {
        if p[0].is_finite() && p[1].is_finite() && p[0].hypot(p[1]) <= cap {
            cur.push(*p);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.retain(|c| c.len() >= 2);
    out
}

/// The Nyquist curve (Ortskurve) `H(jω)` in the complex plane: ω from 0 to ∞ solid with an arrow in the direction
/// of rising ω, the mirror for ω < 0 dashed, and the critical point −1 marked. The formula box shows the phase and
/// gain margins and whether the closed loop `H/(1 + H)` is stable.
pub fn s_nyquist(tf: &Transfer) -> Option<TransformResult> {
    let mut ws: Vec<f64> = Vec::new();
    let h0 = tf.eval(Cx(0.0, 0.0));
    if h0.finite() {
        ws.push(0.0);
    }
    ws.extend(log_grid(omega_range(tf), 600));
    let pts: Vec<Point> = ws
        .iter()
        .map(|&w| {
            let h = tf.eval(Cx(0.0, w));
            [h.0, h.1]
        })
        .collect();
    let mut mags: Vec<f64> = pts
        .iter()
        .map(|p| p[0].hypot(p[1]))
        .filter(|m| m.is_finite())
        .collect();
    if mags.is_empty() {
        return None;
    }
    mags.sort_by(f64::total_cmp);
    let median = mags[mags.len() / 2];
    let cap = (median * 4.0).max(2.5).min(mags[mags.len() - 1].max(2.5));
    let main = pieces(&pts, cap);
    if main.is_empty() {
        return None;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (-1.2_f64, 0.2_f64, -0.2_f64, 0.2_f64);
    for p in main.iter().flatten() {
        (x0, x1) = (x0.min(p[0]), x1.max(p[0]));
        (y0, y1) = (y0.min(p[1].min(-p[1])), y1.max(p[1].max(-p[1])));
    }
    let spec = plane(x0, x1, y0, y1);
    let mut curves = Vec::new();
    let last = main.len() - 1;
    for (k, piece) in main.iter().enumerate() {
        let mut c = Curve::new(piece.clone(), if k == 0 { "H(jω), ω ≥ 0" } else { "" });
        // The direction of rising ω, halfway along (at the end it would sit in the origin).
        if k == last || k == 0 {
            c.arrow = ArrowAt::Middle;
        }
        if k == 0 {
            c.rows = margin_rows(tf);
        }
        curves.push(c);
    }
    for piece in &main {
        let mirror: Vec<Point> = piece.iter().rev().map(|p| [p[0], -p[1]]).collect();
        let mut c = Curve::new(mirror, "");
        c.dashed = true;
        c.arrow = ArrowAt::Middle;
        curves.push(c);
    }
    if let Some(c) = curves.iter_mut().rev().find(|c| c.dashed) {
        c.label = "H(jω), ω < 0".into();
    }
    // The critical point −1 as a small ring.
    let r = spec.x.step * 0.12;
    let ring: Vec<Point> = (0..=24)
        .map(|i| {
            let a = 2.0 * PI * i as f64 / 24.0;
            [-1.0 + r * a.cos(), r * a.sin()]
        })
        .collect();
    let mut c = Curve::new(ring, "−1");
    c.rows = vec![("Kritischer Punkt".into(), String::new())];
    c.tone = Tone::Warning;
    curves.push(c);
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(curves),
    })
}

/// The y value of a curve that runs left to right, at `x` (linear between samples).
fn value_at(pts: &[Point], x: f64) -> Option<f64> {
    pts.windows(2)
        .find(|w| (w[0][0] - x) * (w[1][0] - x) <= 0.0 && w[0][0] != w[1][0])
        .map(|w| w[0][1] + (x - w[0][0]) / (w[1][0] - w[0][0]) * (w[1][1] - w[0][1]))
}

/// The Bode plot of `H(s)` read as an open loop, with its stability margins drawn in (user wish 2026-12-18, "Bode
/// markers at the margins"): on the magnitude a dashed line at the crossover frequency `f_D` (|H| = 0 dB) and the
/// gain margin `AR` as a dashed arrow from |H| up to 0 dB where the phase is −180°; on the phase the −180° line and
/// the phase margin `φR` as a dashed arrow from it to the phase at `f_D`. The formula box gives both with f and ω,
/// the −3 dB point and whether the closed loop is stable. Without a crossover and a −180° phase it is the plain pair.
pub fn s_bode_margins(tf: &Transfer) -> Option<BodePair> {
    let mut pair = crate::signal_transform::s_bode(tf)?;
    let m = margins(tf);
    if m.phase.is_none() && m.gain.is_none() {
        return Some(pair);
    }
    let (
        TransformedContent::Sampled {
            pts: mag,
            label: mag_label,
        },
        TransformedContent::Sampled {
            pts: ph,
            label: ph_label,
        },
    ) = (&pair.magnitude.content, &pair.phase.content)
    else {
        return Some(pair);
    };
    let (mag, ph) = (mag.clone(), ph.clone());
    let (x0, x1) = (pair.magnitude.spec.x.min, pair.magnitude.spec.x.max);
    let inside = |w: f64| {
        let x = (w / TAU).log10();
        (x.is_finite() && x >= x0 && x <= x1).then_some(x)
    };
    let at = |w: f64| format!("f = {}, ω = {}", three(w / TAU), three(w));

    // Magnitude: the curve, the crossover and the gain margin.
    let mut main = Curve::new(mag.clone(), mag_label.clone());
    main.rows = bode_rows(&mag, "f");
    let mut levels: Vec<f64> = mag.iter().map(|p| p[1]).collect();
    levels.push(0.0);
    let mut mag_curves = vec![main];
    let mut gain_arrow = None;
    if let Some((gm, w)) = m.gain {
        mag_curves[0].rows.push((
            "Amplitudenreserve".into(),
            format!("AR = {} dB ({})", three(gm), at(w)),
        ));
        if let Some(x) = inside(w) {
            levels.push(-gm);
            let mut c = Curve::new(vec![[x, -gm], [x, 0.0]], format!("AR = {} dB", three(gm)));
            c.dashed = true;
            c.arrow = ArrowAt::End;
            c.tone = if gm < 0.0 {
                Tone::Warning
            } else {
                Tone::Neutral
            };
            gain_arrow = Some(c);
        }
    }
    let y = db_axis(&levels);
    if let Some((_, w)) = m.phase {
        if let Some(x) = inside(w) {
            let mut c = Curve::new(
                vec![[x, y.min], [x, 0.0]],
                format!("f_D = {}", three(w / TAU)),
            );
            c.rows = vec![("Durchtrittsfrequenz (|H| = 0 dB)".into(), String::new())];
            c.dashed = true;
            c.tone = Tone::Neutral;
            mag_curves.push(c);
        }
    }
    mag_curves.extend(gain_arrow);
    pair.magnitude.spec.y = y;
    pair.magnitude.content = TransformedContent::Curves(mag_curves);

    // Phase: the curve, the −180° line and the phase margin.
    let mut main = Curve::new(ph.clone(), ph_label.clone());
    let mut levels: Vec<f64> = ph.iter().map(|p| p[1]).collect();
    let mut extra = Vec::new();
    // The −180° line on the branch the drawn phase uses.
    let mut line = None;
    if let Some((pm, w)) = m.phase {
        main.rows.push((
            "Phasenreserve".into(),
            format!("φR = {}° ({})", three(pm), at(w)),
        ));
        if let Some(x) = inside(w) {
            if let Some(p) = value_at(&ph, x) {
                // −180° on the branch of the drawn phase (the margin is measured to it).
                let r = ((p - pm + 180.0) / 360.0).round() * 360.0 - 180.0;
                line = Some(r);
                let mut c = Curve::new(vec![[x, r], [x, p]], format!("φR = {}°", three(pm)));
                c.dashed = true;
                c.arrow = ArrowAt::End;
                c.tone = if pm < 0.0 {
                    Tone::Warning
                } else {
                    Tone::Neutral
                };
                extra.push(c);
            }
        }
    }
    if line.is_none() {
        if let Some(p) = m.gain.and_then(|(_, w)| value_at(&ph, inside(w)?)) {
            line = Some(((p + 180.0) / 360.0).round() * 360.0 - 180.0);
        }
    }
    let closed = closed_loop(tf);
    main.rows.push((
        if closed.stable() {
            "Geschlossener Kreis stabil"
        } else {
            "Geschlossener Kreis instabil"
        }
        .into(),
        "T = H/(1 + H)".into(),
    ));
    let mut ph_curves = vec![main];
    if let Some(r) = line {
        levels.push(r);
        let mut c = Curve::new(vec![[x0, r], [x1, r]], format!("{}°", format_value(r)));
        c.dashed = true;
        c.tone = Tone::Neutral;
        ph_curves.push(c);
    }
    ph_curves.extend(extra);
    pair.phase.spec.y = deg_axis(&levels);
    pair.phase.content = TransformedContent::Curves(ph_curves);
    Some(pair)
}

/// Formula box rows of a Nyquist curve: margins and closed-loop stability.
fn margin_rows(tf: &Transfer) -> Vec<(String, String)> {
    let m = margins(tf);
    let mut rows = Vec::new();
    rows.push(match m.phase {
        Some((pm, w)) => (
            "Phasenreserve".into(),
            format!(
                "φR = {} (ω = {})",
                phasor::degrees(pm.to_radians()),
                format_value(w)
            ),
        ),
        None => ("Keine Durchtrittsfrequenz (|H| ≠ 1)".into(), String::new()),
    });
    rows.push((
        "Amplitudenreserve".into(),
        match m.gain {
            Some((gm, w)) => format!(
                "AR = {} dB (ω = {})",
                format_value((gm * 100.0).round() / 100.0),
                format_value(w)
            ),
            None => "AR = ∞".into(),
        },
    ));
    let closed = closed_loop(tf);
    rows.push((
        if closed.stable() {
            "Geschlossener Kreis stabil"
        } else {
            "Geschlossener Kreis instabil"
        }
        .into(),
        "T = H/(1 + H)".into(),
    ));
    rows
}

/// The closed loop with unity negative feedback, `T = H/(1 + H)` = num / (den + num).
pub fn closed_loop(tf: &Transfer) -> Transfer {
    let n = tf.num.len().max(tf.den.len());
    let den: Vec<f64> = (0..n)
        .map(|i| tf.den.get(i).copied().unwrap_or(0.0) + tf.num.get(i).copied().unwrap_or(0.0))
        .collect();
    Transfer {
        var: tf.var,
        num: tf.num.clone(),
        den,
    }
}

/// The closed loop `T = H/(1 + H)` as a new s-plane: its formula, poles and zeros, axes wide enough for all of them.
pub fn closed_loop_plane(tf: &Transfer) -> TransformResult {
    let t = closed_loop(tf);
    let (poles, zeros) = (t.poles(), t.zeros());
    let reach = poles
        .iter()
        .chain(&zeros)
        .map(|p| p[0].abs().max(p[1].abs()))
        .fold(1.0_f64, f64::max)
        * 1.25;
    let step = fine_step(reach);
    let lim = (reach / step).ceil() * step;
    let axis = Axis {
        min: -lim,
        max: lim,
        step,
    };
    let spec = Spec {
        x: axis,
        y: axis,
        poles,
        zeros,
        tf: format!("T(s) = {}", to_text(&t)),
        ..Spec::gauss_plane()
    };
    TransformResult {
        spec,
        content: TransformedContent::Curves(Vec::new()),
    }
}

/// The step response `y(t)` of `H(s)` (the response to a unit step, `H(s)/s`), on a time axis long enough for the
/// slowest pole; the formula box shows the final value, the overshoot, the rise time (10–90 %) and the settling
/// time (±2 %).
pub fn s_step(tf: &Transfer) -> Option<TransformResult> {
    let mut den = vec![0.0];
    den.extend(&tf.den);
    let g = Transfer {
        var: 's',
        num: tf.num.clone(),
        den,
    };
    let slow = tf
        .poles()
        .iter()
        .filter(|[re, im]| re.hypot(*im) > 1e-9)
        .map(|[re, im]| {
            if *re < -1e-9 {
                -re
            } else {
                re.hypot(*im) / 4.0
            }
        })
        .fold(f64::INFINITY, f64::min);
    let t_end = if slow.is_finite() && slow > 0.0 {
        (6.0 / slow).min(1e6)
    } else {
        10.0
    };
    let step = fine_step(t_end);
    let t_end = (t_end / step).ceil() * step;
    const N: usize = 500;
    let times: Vec<f64> = (0..=N).map(|i| t_end * i as f64 / N as f64).collect();
    let (y, direct) = g.impulse_s(&times)?;
    let peak = y
        .iter()
        .fold(0.0_f64, |m, v| m.max(v.abs()))
        .max(direct.abs());
    let limit = peak.max(1e-12) * 50.0;
    let pts: Vec<Point> = times
        .iter()
        .zip(&y)
        .map(|(&t, &v)| [t, v.clamp(-limit, limit)])
        .collect();
    let (lo, hi) = pts
        .iter()
        .fold((0.0_f64, 0.0_f64), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let mut spec = Spec::signal();
    spec.x = Axis {
        min: -step,
        max: t_end,
        step,
    };
    spec.y = fine_axis(lo, hi);
    spec.y_name = "y(t)".into();
    let mut c = Curve::new(pts.clone(), "y(t)");
    c.rows = vec![("Antwort auf den Einheitssprung ε(t)".into(), String::new())];
    c.rows.extend(step_rows(tf, &pts));
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(vec![c]),
    })
}

/// Formula box rows of a step response.
fn step_rows(tf: &Transfer, pts: &[Point]) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let den0 = tf.den.first().copied().unwrap_or(0.0);
    if !tf.stable() || den0.abs() < 1e-300 {
        rows.push(("Kein Endwert (nicht stabil)".into(), String::new()));
        return rows;
    }
    let k = tf.num.first().copied().unwrap_or(0.0) / den0;
    rows.push((
        "Endwert".into(),
        format!("y(∞) = H(0) = {}", format_value(k)),
    ));
    if k.abs() < 1e-12 {
        return rows;
    }
    let peak = pts
        .iter()
        .map(|p| p[1] / k)
        .fold(f64::NEG_INFINITY, f64::max);
    if peak > 1.001 {
        rows.push((
            "Überschwingen".into(),
            format!("{} %", format_value(((peak - 1.0) * 1000.0).round() / 10.0)),
        ));
    }
    let first = |level: f64| pts.iter().find(|p| p[1] / k >= level).map(|p| p[0]);
    if let (Some(a), Some(b)) = (first(0.1), first(0.9)) {
        rows.push((
            "Anstiegszeit 10–90 %".into(),
            format!("t = {}", format_value(b - a)),
        ));
    }
    if let Some(p) = pts.iter().rev().find(|p| (p[1] / k - 1.0).abs() > 0.02) {
        rows.push((
            "Einschwingzeit ±2 %".into(),
            format!("t = {}", format_value(p[0])),
        ));
    }
    rows
}

/// A transfer function as text the parser reads back (`10/(s^2 + 3s + 12)`), six significant digits.
pub fn to_text(tf: &Transfer) -> String {
    fn num(v: f64) -> String {
        let t = format!("{:.6}", v);
        let t = t.trim_end_matches('0').trim_end_matches('.');
        let digits = format!("{:.6e}", v);
        if v != 0.0 && (v.abs() >= 1e6 || v.abs() < 1e-4) {
            let (m, e) = digits.split_once('e').unwrap_or((&digits, "0"));
            let m = m.trim_end_matches('0').trim_end_matches('.');
            return format!("{m}*10^({e})");
        }
        if t.is_empty() || t == "-0" {
            "0".into()
        } else {
            t.to_owned()
        }
    }
    let var = tf.var;
    let poly = |p: &[f64]| -> String {
        let mut terms: Vec<String> = Vec::new();
        for (i, &c) in p.iter().enumerate().rev() {
            if c.abs() < 1e-12 {
                continue;
            }
            let mag = num(c.abs());
            let power = match i {
                0 => String::new(),
                1 => var.to_string(),
                _ => format!("{var}^{i}"),
            };
            let body = if i == 0 {
                mag
            } else if mag == "1" {
                power
            } else {
                format!("{mag}{power}")
            };
            let sign = if c < 0.0 { "-" } else { "+" };
            if terms.is_empty() {
                terms.push(if c < 0.0 { format!("-{body}") } else { body });
            } else {
                terms.push(format!(" {sign} {body}"));
            }
        }
        if terms.is_empty() {
            "0".into()
        } else {
            terms.concat()
        }
    };
    let (n, d) = (poly(&tf.num), poly(&tf.den));
    let wrap = |s: String, p: &[f64]| {
        if p.iter().filter(|c| c.abs() >= 1e-12).count() > 1 {
            format!("({s})")
        } else {
            s
        }
    };
    if d == "1" {
        return n;
    }
    format!("{}/{}", wrap(n, &tf.num), wrap(d, &tf.den))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{Form, Signal};

    fn sine_shape(amp: f64, t0: f64, period: f64, id: &str) -> Shape {
        let chart = crate::signal::tests::chart();
        let axes = crate::signal::Axes::of(&chart).unwrap();
        Signal {
            form: Form::Sine,
            t0,
            width: 1.0,
            height: amp,
            base: 0.0,
            period: Some(period),
            from: None,
            to: None,
        }
        .shape(&axes, id.into(), "BALLPOINT", 0, 2.0)
    }

    #[test]
    fn two_sines_give_their_phasors_and_h() {
        let x = sine_shape(2.0, 0.0, 2.0, "x");
        let y = sine_shape(1.0, 0.25, 2.0, "y");
        let names = vec!["x₁".to_owned(), "x₂".to_owned()];
        let r = phasor_diagram(&[&x, &y], &names, Some((0, 1)), "t").unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        // H and the arc first (the answer on top), then X₁ and X₂.
        assert_eq!(curves.len(), 4);
        assert!(
            curves[0].label.starts_with("H(jπ) = X₂/X₁"),
            "{}",
            curves[0].label
        );
        assert!(curves[0].dashed && curves[0].arrow == ArrowAt::End);
        assert!(curves[0].rows.iter().any(|(w, _)| w == "Ausgang eilt nach"));
        assert!(curves[1].label.starts_with("Δφ = −45°"));
        assert!(
            curves[2].label.starts_with("X₁ = 2∠0°"),
            "{}",
            curves[2].label
        );
        assert!(curves[3].label.contains("∠−45°"), "{}", curves[3].label);
        // Equal axes around all arrows.
        assert_eq!(r.spec.x, r.spec.y);
        assert!(r.spec.x.max >= 2.0 && r.spec.y_imag);
        // Tips sit where the phasors point.
        let tip = curves[3].pts[1];
        let s = 0.5f64.sqrt();
        assert!((tip[0] - s).abs() < 1e-9 && (tip[1] + s).abs() < 1e-9);
        // On an axis in ms the time shift says so (units through the transforms).
        let r = phasor_diagram(&[&x, &y], &names, Some((0, 1)), "t/ms").unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        assert!(
            curves[0].rows.iter().any(|(_, f)| f == "Δt = 0,25 ms"),
            "{:?}",
            curves[0].rows
        );
    }

    #[test]
    fn an_open_loop_bode_pair_shows_its_margins() {
        // L(s) = 2/(s + 1)³: crossover at ω ≈ 0,766 with φR ≈ 67,6°, phase −180° at ω = √3 with AR = 20·lg 4.
        let tf = Transfer::parse("2/(s+1)^3", 's').unwrap();
        let pair = s_bode_margins(&tf).unwrap();
        let TransformedContent::Curves(mag) = &pair.magnitude.content else {
            panic!("curves")
        };
        assert!(mag[0].label.starts_with("|H"), "{}", mag[0].label);
        let ar = mag.iter().find(|c| c.label.starts_with("AR = ")).unwrap();
        assert_eq!(ar.label, "AR = 12 dB");
        assert!(ar.dashed && ar.arrow == ArrowAt::End);
        // From |L| = −12 dB up to 0 dB at f = √3/2π.
        let x = (3f64.sqrt() / TAU).log10();
        assert!((ar.pts[0][0] - x).abs() < 1e-3 && (ar.pts[0][1] + 12.04).abs() < 0.05);
        assert_eq!(ar.pts[1][1], 0.0);
        assert!(mag.iter().any(|c| c.label == "f_D = 0,122"));
        assert!(mag[0]
            .rows
            .iter()
            .any(|(w, f)| w == "Amplitudenreserve" && f.contains("ω = 1,73")));
        let TransformedContent::Curves(ph) = &pair.phase.content else {
            panic!("curves")
        };
        assert!(
            ph.iter().any(|c| c.label == "−180°"),
            "{:?}",
            ph.iter().map(|c| &c.label).collect::<Vec<_>>()
        );
        let pm = ph.iter().find(|c| c.label.starts_with("φR = ")).unwrap();
        assert_eq!(pm.label, "φR = 67,6°");
        assert!((pm.pts[0][1] + 180.0).abs() < 0.5 && (pm.pts[1][1] + 112.4).abs() < 0.5);
        assert!(pair.phase.spec.y.min <= -180.0);
        assert!(ph[0]
            .rows
            .iter()
            .any(|(w, _)| w == "Geschlossener Kreis stabil"));
        // A plain low pass has no crossover and no −180°: the plain pair.
        let lp = s_bode_margins(&Transfer::parse("1/(s+1)", 's').unwrap()).unwrap();
        assert!(matches!(
            lp.magnitude.content,
            TransformedContent::Sampled { .. }
        ));
    }

    #[test]
    fn three_sines_120_degrees_apart_are_a_symmetric_three_phase_system() {
        let a = sine_shape(1.0, 0.0, 2.0, "a");
        let b = sine_shape(1.0, 2.0 / 3.0, 2.0, "b");
        let c = sine_shape(1.0, 4.0 / 3.0, 2.0, "c");
        let names = vec!["x₁".to_owned(), "x₂".to_owned(), "x₃".to_owned()];
        let r = phasor_diagram(&[&a, &b, &c], &names, None, "t").unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        let labels: Vec<&str> = curves.iter().map(|c| c.label.as_str()).collect();
        // Three phasors, the two shifts against X₁, no sum arrow (the sum is zero), the three line phasors.
        assert_eq!(curves.len(), 8, "{labels:?}");
        assert!(labels[3].starts_with("∠X₂ − ∠X₁ = −120°"), "{labels:?}");
        assert!(labels[4].starts_with("∠X₃ − ∠X₁ = 120°"), "{labels:?}");
        assert!(curves[3].rows.iter().any(|(w, _)| w == "Eilt nach"));
        assert!(curves[4].rows.iter().any(|(w, _)| w == "Eilt vor"));
        assert!(curves[0]
            .rows
            .iter()
            .any(|(w, f)| w == "Summe" && f == "X₁ + X₂ + X₃ = 0"));
        assert!(curves[0]
            .rows
            .iter()
            .any(|(w, _)| w == "Symmetrisches Drehstromsystem"));
        // The arcs do not lie on each other.
        let radius = |c: &Curve| c.pts[0][0].hypot(c.pts[0][1]);
        assert!((radius(&curves[3]) - radius(&curves[4])).abs() > 0.05);
        // X₁₂ = X₁ − X₂ = √3∠30°, from the tip of X₂ to the tip of X₁; then X₂₃ and X₃₁.
        assert!(
            labels[5].starts_with("X₁₂ = X₁ − X₂ = 1,732∠30°"),
            "{labels:?}"
        );
        assert!(labels[6].starts_with("X₂₃ = X₂ − X₃"), "{labels:?}");
        assert!(labels[7].starts_with("X₃₁ = X₃ − X₁"), "{labels:?}");
        assert_eq!(curves[5].rows[0].1, "√3·X₁·e^(j30°)");
        let [start, end] = [curves[5].pts[0], curves[5].pts[1]];
        assert!(
            (start[0] + 0.5).abs() < 1e-6 && (start[1] + 0.866).abs() < 1e-3,
            "{start:?}"
        );
        assert!(
            (end[0] - 1.0).abs() < 1e-6 && end[1].abs() < 1e-6,
            "{end:?}"
        );
        assert!(curves[5].dashed && curves[5].phasor_of.is_none());
    }

    #[test]
    fn two_sines_without_a_pair_add_up_to_their_sum_phasor() {
        // u_R = sin(πt) and u_L = sin(πt + 90°): u = √2·sin(πt + 45°).
        let ur = sine_shape(1.0, 0.0, 2.0, "r");
        let ul = sine_shape(1.0, -0.5, 2.0, "l");
        let names = vec!["u₁".to_owned(), "u₂".to_owned()];
        let r = phasor_diagram(&[&ur, &ul], &names, None, "t").unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        let labels: Vec<&str> = curves.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(curves.len(), 4, "{labels:?}");
        assert!(labels[2].starts_with("∠U₂ − ∠U₁ = 90°"), "{labels:?}");
        assert!(labels[3].starts_with("U₁ + U₂ = 1,414∠45°"), "{labels:?}");
        assert!(curves[3].dashed && curves[3].tone == Tone::Neutral);
        assert!(
            curves[3].rows[0].1.contains("sin(πt + 45°)"),
            "{:?}",
            curves[3].rows
        );
        let tip = curves[3].pts[1];
        assert!(
            (tip[0] - 1.0).abs() < 1e-6 && (tip[1] - 1.0).abs() < 1e-6,
            "{tip:?}"
        );
        // The plane reaches the sum too.
        assert!(r.spec.x.max >= 1.0 && r.spec.y.max >= 1.0);
    }

    #[test]
    fn nyquist_of_a_third_order_loop_has_margins() {
        // L(s) = 2/(s+1)^3: |L| = 1 at ω = √(2^(2/3) − 1) ≈ 0.766, ∠ = −3·atan(0.766) ≈ −112.5° → PM ≈ 67.5°;
        // ∠ = −180° at ω = √3, |L| = 2/8 → GM = 12.04 dB. Closed loop stable.
        let tf = Transfer::parse("2/(s+1)^3", 's').unwrap();
        let m = margins(&tf);
        let (pm, wc) = m.phase.unwrap();
        assert!((wc - 0.766).abs() < 0.01, "{wc}");
        assert!((pm - 67.5).abs() < 0.5, "{pm}");
        let (gm, w180) = m.gain.unwrap();
        assert!((w180 - 3f64.sqrt()).abs() < 0.01, "{w180}");
        assert!((gm - 12.04).abs() < 0.05, "{gm}");
        assert!(closed_loop(&tf).stable());
        let r = s_nyquist(&tf).unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        assert!(curves[0].pts[0][0] > 1.9, "starts at H(0) = 2");
        assert!(curves.iter().any(|c| c.label == "−1"));
        assert!(curves.iter().any(|c| c.dashed));
        assert!(r.spec.x.min <= -1.0);
        // Gain 10 makes the loop unstable (GM < 0).
        let hot = Transfer::parse("10/(s+1)^3", 's').unwrap();
        assert!(!closed_loop(&hot).stable());
        assert!(margins(&hot).gain.unwrap().0 < 0.0);
    }

    #[test]
    fn an_integrator_loop_is_cut_where_it_runs_away() {
        let tf = Transfer::parse("1/(s(s+1))", 's').unwrap();
        let r = s_nyquist(&tf).unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        assert!(curves
            .iter()
            .all(|c| c.pts.iter().all(|p| p[0].is_finite() && p[1].is_finite())));
        assert!(r.spec.y.min > -1e3);
    }

    #[test]
    fn step_response_of_a_second_order_system() {
        // ω₀ = 1, ζ = 0.5: overshoot e^(−πζ/√(1−ζ²)) = 16.3 %, final value 1.
        let tf = Transfer::parse("1/(s^2+s+1)", 's').unwrap();
        let r = s_step(&tf).unwrap();
        let TransformedContent::Curves(curves) = r.content else {
            panic!()
        };
        let pts = &curves[0].pts;
        assert!((pts.last().unwrap()[1] - 1.0).abs() < 0.02);
        let rows = &curves[0].rows;
        let over = rows.iter().find(|(w, _)| w == "Überschwingen").unwrap();
        assert!(over.1.starts_with("16"), "{}", over.1);
        assert!(rows.iter().any(|(w, _)| w == "Endwert"));
        assert!(rows.iter().any(|(w, _)| w.starts_with("Einschwingzeit")));
    }

    #[test]
    fn the_closed_loop_gets_its_own_plane() {
        let tf = Transfer::parse("10/(s(s+2))", 's').unwrap();
        let r = closed_loop_plane(&tf);
        // s² + 2s + 10: poles −1 ± 3j.
        assert_eq!(r.spec.poles.len(), 2);
        assert!(r
            .spec
            .poles
            .iter()
            .all(|p| (p[0] + 1.0).abs() < 1e-9 && (p[1].abs() - 3.0).abs() < 1e-9));
        assert!(r.spec.x.max >= 3.0 && r.spec.y == r.spec.x);
        let back = Transfer::parse(&r.spec.tf, 's').unwrap();
        assert_eq!(back.den, vec![10.0, 2.0, 1.0]);
        assert_eq!(
            crate::signal_domain::Kind::of(&r.spec),
            crate::signal_domain::Kind::Complex
        );
    }

    #[test]
    fn closed_loop_text_reads_back() {
        let tf = Transfer::parse("10/(s(s+2))", 's').unwrap();
        let t = closed_loop(&tf);
        let text = to_text(&t);
        assert_eq!(text, "10/(s^2 + 2s + 10)");
        let back = Transfer::parse(&text, 's').unwrap();
        assert_eq!(back.den, t.den);
        assert_eq!(
            to_text(&Transfer::parse("(s-1)/(2s+0.5)", 's').unwrap()),
            "(s - 1)/(2s + 0.5)"
        );
    }
}
