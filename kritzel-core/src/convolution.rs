//! Convolution and correlation of the signals of a chart (user wish 2026-12-18, "convolution and correlation of two
//! signals beside them"): `y(t) = (x₁ * x₂)(t) = ∫ x₁(τ)·x₂(t − τ) dτ`, the cross-correlation
//! `φ₁₂(τ) = ∫ x₁(t)·x₂(t + τ) dt` and the autocorrelation `φ₁₁(τ)`, each as a new chart beside the source with what
//! the exercises ask for in the formula box: where the result is not zero (the lengths add up), its area (the product
//! of the areas), its maximum, the energy `φ₁₁(0)` and the shift of best match.
//!
//! Impulses stay impulses (`δ(t − a) * x(t) = x(t − a)`, drawn as arrows), sequences give sequences
//! (`Σ x₁[i]·x₂[k − i]`), and two periodic signals of one period are correlated over one period (power). An integral
//! that does not exist (a sine convolved with a step, two steps correlated) gives `None`. Only what is drawn counts:
//! a signal limited to a range is limited there. Computed once on request and when a linked source changes (a few
//! milliseconds; never per frame).

use crate::diagram::{Axis, Spec};
use crate::model::Shape;
use crate::plot_expression::Expression;
use crate::signal::{self, format_three, ArrowAt, Axes, Form, Signal};
use crate::signal_transform::{fine_axis, fine_step, Curve, TransformResult, TransformedContent};

type Point = [f64; 2];

/// What to compute from two signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// `(a * b)(t) = ∫ a(τ)·b(t − τ) dτ`.
    Convolution,
    /// `φ_ab(τ) = ∫ a(t)·b(t + τ) dt`; of a signal with itself the autocorrelation.
    Correlation,
}

/// A signal as the integrals see it: its impulses and its continuous part.
pub(crate) struct Part<'a> {
    /// Impulses (time, weight).
    impulses: Vec<(f64, f64)>,
    /// The continuous part (zero outside `support`); `None` for pure impulses.
    curve: Option<Box<dyn Fn(f64) -> f64 + 'a>>,
    /// Where the continuous part may differ from zero (may be infinite).
    support: (f64, f64),
    /// Where the whole signal may differ from zero, impulses included (an endless comb is infinite).
    extent: (f64, f64),
    /// Period of a signal that repeats without end.
    pub(crate) period: Option<f64>,
    /// An impulse or a comb of impulses.
    pub(crate) impulsive: bool,
}

impl Part<'_> {
    pub(crate) fn has_curve(&self) -> bool {
        self.curve.is_some()
    }

    pub(crate) fn value(&self, t: f64) -> f64 {
        match &self.curve {
            Some(f) if t >= self.support.0 && t <= self.support.1 => f(t),
            _ => 0.0,
        }
    }
}

/// `t − 2`, `t + 1`, `t` (a time shifted by `s`).
fn shifted(var: &str, s: f64) -> String {
    if s.abs() < 1e-9 {
        var.to_owned()
    } else if s > 0.0 {
        format!("{var} − {}", format_three(s))
    } else {
        format!("{var} + {}", format_three(-s))
    }
}

/// The signal of `shape` as the integrals see it, impulses of an endless comb taken inside `window`.
pub(crate) fn part<'a>(shape: &'a Shape, sig: Signal, window: (f64, f64)) -> Part<'a> {
    let inf = f64::INFINITY;
    let periodic = sig.period.filter(|p| *p > 0.0 && p.is_finite());
    let limit = |(a, b): (f64, f64)| {
        (
            a.max(sig.from.unwrap_or(-inf)),
            b.min(sig.to.unwrap_or(inf)),
        )
    };
    let mut impulses = Vec::new();
    if crate::impulses::over_time(shape) {
        let list = crate::impulses::of(shape).unwrap_or_default();
        let extent = (
            list.first().map_or(inf, |p| p[0]),
            list.last().map_or(-inf, |p| p[0]),
        );
        return Part {
            impulses: list.iter().map(|p| (p[0], p[1])).collect(),
            curve: None,
            support: (inf, -inf),
            extent,
            period: None,
            impulsive: true,
        };
    }
    if sig.form == Form::Dirac {
        let (lo, hi) = limit(match periodic {
            Some(_) => (-inf, inf),
            None => (sig.t0, sig.t0),
        });
        let (lo_w, hi_w) = (lo.max(window.0), hi.min(window.1));
        match periodic {
            Some(p) => {
                let first = ((lo_w - sig.t0) / p).ceil() as i64;
                let last = ((hi_w - sig.t0) / p).floor() as i64;
                // At most 400 impulses (a comb much finer than the chart).
                let last = last.min(first.saturating_add(400));
                if last >= first {
                    impulses.extend((first..=last).map(|k| (sig.t0 + k as f64 * p, sig.height)));
                }
            }
            None if lo <= hi => impulses.push((sig.t0, sig.height)),
            None => {}
        }
    }
    let base = sig.base.abs() > 1e-12;
    let natural = if base || periodic.is_some() {
        (-inf, inf)
    } else {
        let (a, b) = (
            sig.t0.min(sig.t0 + sig.width),
            sig.t0.max(sig.t0 + sig.width),
        );
        match sig.form {
            Form::Rect | Form::Triangle => (a, b),
            Form::Step | Form::Ramp | Form::Exp => (sig.t0, inf),
            Form::Sampled => {
                let pts = signal::sampled_points(shape);
                match (pts.first(), pts.last()) {
                    (Some(f), Some(l)) => (f[0] + sig.t0, l[0] + sig.t0),
                    _ => (inf, -inf),
                }
            }
            Form::Dirac | Form::Discrete => (inf, -inf),
            _ => (-inf, inf),
        }
    };
    let support = limit(natural);
    let curve: Option<Box<dyn Fn(f64) -> f64 + 'a>> = if support.0 > support.1 {
        None
    } else {
        match sig.form {
            Form::Dirac => Some(Box::new(move |_| sig.base)),
            Form::Equation => {
                let e = signal::equation(shape).and_then(Expression::parse);
                Some(Box::new(move |t| {
                    let v = sig.base + e.as_ref().map_or(0.0, |e| e.value(t - sig.t0));
                    if v.is_finite() {
                        v
                    } else {
                        0.0
                    }
                }))
            }
            Form::Sampled => {
                let pts = signal::sampled_points(shape);
                Some(Box::new(move |t| {
                    let u = t - sig.t0;
                    let i = pts.partition_point(|p| p[0] < u);
                    let v = match (i.checked_sub(1).and_then(|j| pts.get(j)), pts.get(i)) {
                        (Some(a), Some(b)) if b[0] > a[0] => {
                            a[1] + (u - a[0]) / (b[0] - a[0]) * (b[1] - a[1])
                        }
                        (_, Some(b)) if (b[0] - u).abs() < 1e-12 => b[1],
                        _ => 0.0,
                    };
                    sig.base + v
                }))
            }
            _ => Some(Box::new(move |t| sig.value(t, true))),
        }
    };
    let mut extent = if curve.is_some() {
        support
    } else {
        (inf, -inf)
    };
    if sig.form == Form::Dirac {
        let (lo, hi) = limit(match periodic {
            Some(_) => (-inf, inf),
            None => (sig.t0, sig.t0),
        });
        extent = (extent.0.min(lo), extent.1.max(hi));
    }
    Part {
        impulses,
        curve,
        support,
        extent,
        period: periodic.filter(|_| sig.from.is_none() && sig.to.is_none()),
        impulsive: sig.form == Form::Dirac,
    }
}

/// The area under a part (`∫x dt`, impulses with their weight) or its energy (`∫x² dt`, no impulses), when finite.
fn integral(p: &Part, square: bool) -> Option<f64> {
    if !(p.extent.0.is_finite() && p.extent.1.is_finite()) || square && !p.impulses.is_empty() {
        return None;
    }
    let (lo, hi) = p.support;
    let curve = if p.curve.is_none() || lo > hi {
        0.0
    } else {
        let n = 4000usize;
        let h = (hi - lo) / n as f64;
        (0..n)
            .map(|i| {
                let v = p.value(lo + (i as f64 + 0.5) * h);
                if square {
                    v * v
                } else {
                    v
                }
            })
            .sum::<f64>()
            * h
    };
    let weights = if square {
        0.0
    } else {
        p.impulses.iter().map(|(_, w)| w).sum::<f64>()
    };
    Some(curve + weights)
}

/// `φ₁₂` for x₁ and x₂, `φ_{xh}` for x and h, plain `φ` for one signal with itself.
pub fn correlation_name([a, b]: [&str; 2]) -> String {
    match (index(a), index(b)) {
        (i, j) if !i.is_empty() && !j.is_empty() => format!("φ{i}{j}"),
        _ if a == b => "φ".into(),
        _ => format!("φ_{{{a}{b}}}"),
    }
}

/// `x₁` → `₁`: the subscript of a name, for `φ₁₂`.
fn index(name: &str) -> String {
    name.chars()
        .filter(|c| ('\u{2080}'..='\u{2089}').contains(c))
        .collect()
}

/// Two periodic signals of one period without impulses: correlated over one period (power).
fn power(pa: &Part, pb: &Part) -> bool {
    match (pa.period, pb.period) {
        (Some(p), Some(q)) => ((p - q) / p).abs() < 1e-6 && !pa.impulsive && !pb.impulsive,
        _ => false,
    }
}

/// Whether the integral exists: for a convolution the two may not run on without end towards each other (a sine
/// with a step), for a correlation not to the same side (two steps), unless both repeat with one period.
fn converges(pa: &Part, pb: &Part, op: Operation) -> bool {
    let inf = f64::INFINITY;
    let (ea, eb) = (pa.extent, pb.extent);
    match op {
        Operation::Convolution => !((ea.0 == -inf && eb.1 == inf) || (ea.1 == inf && eb.0 == -inf)),
        Operation::Correlation => {
            power(pa, pb) || !((ea.0 == -inf && eb.0 == -inf) || (ea.1 == inf && eb.1 == inf))
        }
    }
}

/// Whether [`combine`] gives a result for these two signals, cheap enough for a menu (no sampling): both have
/// something drawn, both are sequences or neither, and the integral exists.
pub fn exists(a: &Shape, b: &Shape, op: Operation) -> bool {
    let (Some(sa), Some(sb)) = (Signal::of(a), Signal::of(b)) else {
        return false;
    };
    let sequence =
        |s: &Shape, sig: Signal| sig.form == Form::Discrete && !crate::impulses::over_time(s);
    match (sequence(a, sa), sequence(b, sb)) {
        (true, true) => return true,
        (false, false) => {}
        _ => return false,
    }
    let (pa, pb) = (part(a, sa, (0.0, 0.0)), part(b, sb, (0.0, 0.0)));
    let drawn = |p: &Part| p.curve.is_some() || p.extent.0 <= p.extent.1;
    drawn(&pa) && drawn(&pb) && converges(&pa, &pb, op)
}

/// Combines the signals `a` and `b` of a chart (named `names` in the formula box, e.g. `x₁`, `x₂`) into a new
/// chart. `None` when the integral does not exist or a signal has nothing to combine.
pub fn combine(
    a: &Shape,
    b: &Shape,
    names: [&str; 2],
    op: Operation,
    axes: &Axes,
) -> Option<TransformResult> {
    let (sa, sb) = (Signal::of(a)?, Signal::of(b)?);
    let spec = &axes.geo().spec;
    let sequence =
        |s: &Shape, sig: Signal| sig.form == Form::Discrete && !crate::impulses::over_time(s);
    match (sequence(a, sa), sequence(b, sb)) {
        (true, true) => return sequences(a, b, sa, sb, names, op, spec),
        (false, false) => {}
        _ => return None,
    }
    let (x0, x1) = axes.x_range();
    let span = (x1 - x0).abs().max(1e-9);
    let window = (x0.min(x1) - span, x0.max(x1) + span);
    let (pa, pb) = (part(a, sa, window), part(b, sb, window));
    if pa.curve.is_none() && pa.impulses.is_empty()
        || pb.curve.is_none() && pb.impulses.is_empty()
        || !converges(&pa, &pb, op)
    {
        return None;
    }
    let time = if spec.x_name.is_empty() {
        "t".to_owned()
    } else {
        spec.x_name.clone()
    };
    let var = signal_symbol(&time);
    match op {
        Operation::Convolution => {
            convolve(&pa, &pb, names, (x0.min(x1), x0.max(x1)), axes, &time, &var)
        }
        Operation::Correlation => {
            if power(&pa, &pb) {
                return power_correlation(&pa, &pb, names, &time, &var);
            }
            correlate(&pa, &pb, names, span, &time, &var)
        }
    }
}

/// The symbol of a time axis name (`t/ms` → `t`).
fn signal_symbol(name: &str) -> String {
    name.split(['/', ' ', '['])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("t")
        .to_owned()
}

/// `t/ms` → `τ/ms` (the shift axis of a correlation keeps the unit).
fn shift_name(time: &str) -> String {
    let sym = signal_symbol(time);
    format!("τ{}", &time[sym.len()..])
}

/// A part's continuous part on the cells around `g0 + i·dt`, `i < n`: the mean over each cell (so a jump inside a
/// cell counts with its share and the areas stay right).
fn sample(p: &Part, g0: f64, dt: f64, n: usize) -> Vec<f64> {
    const SUB: usize = 64;
    (0..n)
        .map(|i| {
            let c = g0 + i as f64 * dt;
            if c + dt < p.support.0 || c - dt > p.support.1 {
                return 0.0;
            }
            (0..SUB)
                .map(|u| p.value(c + ((u as f64 + 0.5) / SUB as f64 - 0.5) * dt))
                .sum::<f64>()
                / SUB as f64
        })
        .collect()
}

/// Impulses as arrows from 0 to their weight; the first one brings their sum, `y(t) = δ(t) + 2δ(t−1)`.
fn impulse_curves(list: &[(f64, f64)], var: &str) -> Vec<Curve> {
    let mut sum = Some(impulse_sum(list, var));
    list.iter()
        .filter(|(_, w)| w.abs() > 1e-12)
        .map(|&(s, w)| {
            let mut c = Curve::new(vec![[s, 0.0], [s, w]], sum.take().unwrap_or_default());
            c.arrow = ArrowAt::End;
            c
        })
        .collect()
}

/// Impulses as one signal of this name.
fn written(list: &[(f64, f64)], name: &'static str) -> TransformedContent {
    TransformedContent::Impulses {
        stems: list.iter().map(|&(t, w)| [t, w]).collect(),
        name: Some(name),
    }
}

fn impulse_sum(list: &[(f64, f64)], var: &str) -> String {
    let list: Vec<Point> = list.iter().map(|&(t, w)| [t, w]).collect();
    crate::impulses::formula(&list, var)
}

/// Joins impulses at one place (`δ(t − 1)` twice is `2·δ(t − 1)`).
fn merged(mut list: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (s, w) in list {
        match out.last_mut() {
            Some(last) if (last.0 - s).abs() < 1e-9 => last.1 += w,
            _ => out.push((s, w)),
        }
    }
    out
}

/// Where a curve is largest: `y = 1,5 für t = 1 … 2` (a plateau) or `y = 1,5 bei t = 1`.
fn maximum_row(pts: &[Point], y: &str, var: &str) -> Option<(String, String)> {
    let (top, at) = pts
        .iter()
        .enumerate()
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]))
        .map(|(i, p)| (p[1], i))?;
    if top <= 1e-9 {
        return None;
    }
    let near = |p: &Point| p[1] >= top - 2e-3 * top.abs();
    let lo = pts[..=at]
        .iter()
        .rposition(|p| !near(p))
        .map_or(0, |i| i + 1);
    let hi = pts[at..]
        .iter()
        .position(|p| !near(p))
        .map_or(pts.len() - 1, |i| at + i - 1);
    let step = pts.get(1).map_or(0.0, |p| p[0] - pts[0][0]).abs();
    // The grid ends a plateau a step early or late (`3 … 3,98`): the simplest value within a step and a half.
    let (t0, t1) = (snap(pts[lo][0], step), snap(pts[hi][0], step));
    let place = if t1 - t0 > 3.0 * step && step > 0.0 {
        format!("{var} = {} … {}", format_three(t0), format_three(t1))
    } else {
        format!("{var} = {}", format_three(pts[at][0]))
    };
    Some((
        "Maximum".into(),
        format!("{y} = {} bei {place}", format_three(top)),
    ))
}

/// The value with the fewest digits within 1,5 grid steps of `t` (`3,98` → `4` on a grid of 0,014).
fn snap(t: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return t;
    }
    let reach = 1.5 * step;
    let mut unit = 10f64.powf((t.abs().max(reach)).log10().ceil());
    for _ in 0..12 {
        for k in [1.0, 0.5, 0.25] {
            let u = unit * k;
            let v = (t / u).round() * u;
            if (v - t).abs() <= reach {
                return v;
            }
        }
        unit /= 10.0;
    }
    t
}

fn convolve(
    pa: &Part,
    pb: &Part,
    names: [&str; 2],
    chart: (f64, f64),
    axes: &Axes,
    time: &str,
    var: &str,
) -> Option<TransformResult> {
    let inf = f64::INFINITY;
    let (ea, eb) = (pa.extent, pb.extent);
    let finite = ea.0 > -inf && ea.1 < inf && eb.0 > -inf && eb.1 < inf;
    // The result's range: where it can differ from zero when that is finite, together with the chart's range.
    let reach = (ea.0 + eb.0, ea.1 + eb.1);
    let range = if finite {
        let pad = 0.1 * (reach.1 - reach.0).max(1e-9);
        (chart.0.min(reach.0 - pad), chart.1.max(reach.1 + pad))
    } else {
        chart
    };
    let n_out = 500usize;
    let dt = (range.1 - range.0) / n_out as f64;
    // The continuous parts sampled where they can matter for the range.
    let clip =
        |s: (f64, f64), other: (f64, f64)| (s.0.max(range.0 - other.1), s.1.min(range.1 - other.0));
    let (ca, cb) = (clip(pa.support, pb.extent), clip(pb.support, pa.extent));
    let mut ys = vec![0.0; n_out + 1];
    let times: Vec<f64> = (0..=n_out).map(|k| range.0 + k as f64 * dt).collect();
    if pa.curve.is_some() && pb.curve.is_some() && ca.0 <= ca.1 && cb.0 <= cb.1 {
        // Grids that start on the output grid: t_i + s_j = range.0 + (i + j + offset)·dt.
        let ga = (ca.0 / dt).floor() * dt;
        let gb = range.0 - ga;
        let gb = gb + ((cb.0 - gb) / dt).floor() * dt;
        let na = (((ca.1 - ga) / dt).ceil() as usize + 1).min(20_000);
        let nb = (((cb.1 - gb) / dt).ceil() as usize + 1).min(20_000);
        let sa = sample(pa, ga, dt, na);
        let sb = sample(pb, gb, dt, nb);
        let offset = ((ga + gb - range.0) / dt).round() as i64;
        for (i, &va) in sa.iter().enumerate() {
            if va == 0.0 {
                continue;
            }
            for (j, &vb) in sb.iter().enumerate() {
                let k = i as i64 + j as i64 + offset;
                if (0..=n_out as i64).contains(&k) && vb != 0.0 {
                    ys[k as usize] += va * vb * dt;
                }
            }
        }
    }
    // An impulse shifts the other signal: δ(t − s) * x(t) = x(t − s).
    for (k, &t) in times.iter().enumerate() {
        ys[k] += pa
            .impulses
            .iter()
            .map(|&(s, w)| w * pb.value(t - s))
            .sum::<f64>();
        ys[k] += pb
            .impulses
            .iter()
            .map(|&(s, w)| w * pa.value(t - s))
            .sum::<f64>();
    }
    let has_curve = pa.curve.is_some() || pb.curve.is_some();
    let impulses = merged(
        pa.impulses
            .iter()
            .flat_map(|&(s, w)| pb.impulses.iter().map(move |&(r, v)| (s + r, w * v)))
            .filter(|(s, _)| *s >= range.0 && *s <= range.1)
            .collect(),
    );
    let pts: Vec<Point> = times.iter().zip(&ys).map(|(&t, &y)| [t, y]).collect();
    let y_name = format!("{} ∗ {}", names[0], names[1]);
    let mut curves = Vec::new();
    if has_curve {
        let mut c = Curve::new(pts.clone(), format!("y({var}) = ({y_name})({var})"));
        c.rows.push((
            String::new(),
            format!("= ∫ {}(τ)·{}({var} − τ) dτ", names[0], names[1]),
        ));
        if finite {
            c.rows.push((
                "Länge = Summe der Längen".into(),
                format!(
                    "{var} = {} … {}",
                    format_three(reach.0),
                    format_three(reach.1)
                ),
            ));
        }
        if let (Some(a1), Some(a2)) = (integral(pa, false), integral(pb, false)) {
            if finite {
                c.rows.push((
                    "Fläche = Produkt der Flächen".into(),
                    format!(
                        "∫y d{var} = {} · {} = {}",
                        format_three(a1),
                        format_three(a2),
                        format_three(a1 * a2)
                    ),
                ));
            }
        }
        if let Some(row) = maximum_row(&pts, "y", var) {
            c.rows.push(row);
        }
        curves.push(c);
    }
    if impulses.is_empty() && curves.is_empty() {
        return None;
    }
    let lo = ys
        .iter()
        .copied()
        .chain(impulses.iter().map(|i| i.1))
        .fold(0.0_f64, f64::min);
    let hi = ys
        .iter()
        .copied()
        .chain(impulses.iter().map(|i| i.1))
        .fold(0.0_f64, f64::max);
    let source = &axes.geo().spec;
    let mut spec = Spec::signal();
    spec.x = if range == chart {
        source.x
    } else {
        let step = if (range.1 - range.0) / source.x.step.abs().max(1e-12) <= 16.0 {
            source.x.step.abs()
        } else {
            fine_step(range.1 - range.0)
        };
        Axis {
            min: (range.0 / step).floor() * step,
            max: (range.1 / step).ceil() * step,
            step,
        }
    };
    spec.y = fine_axis(lo, hi.max(lo + 1e-9));
    spec.x_name = time.to_owned();
    spec.y_name = format!("y({var})");
    let content = if has_curve {
        curves.extend(impulse_curves(&impulses, var));
        TransformedContent::Curves(curves)
    } else {
        let list = |p: &Part| -> Vec<Point> { p.impulses.iter().map(|&(t, w)| [t, w]).collect() };
        spec.way = crate::solution::shifting_steps(&list(pa), &list(pb), names, var);
        written(&impulses, "y")
    };
    Some(TransformResult { spec, content })
}

fn correlate(
    pa: &Part,
    pb: &Part,
    names: [&str; 2],
    span: f64,
    time: &str,
    var: &str,
) -> Option<TransformResult> {
    let inf = f64::INFINITY;
    let (ea, eb) = (pa.extent, pb.extent);
    let finite = ea.0 > -inf && ea.1 < inf && eb.0 > -inf && eb.1 < inf;
    // φ(τ) = ∫ a(t)·b(t + τ) dt is not zero for τ in [b.lo − a.hi, b.hi − a.lo].
    let reach = (eb.0 - ea.1, eb.1 - ea.0);
    let range = if finite {
        let pad = 0.1 * (reach.1 - reach.0).max(1e-9);
        (reach.0.min(0.0) - pad, reach.1.max(0.0) + pad)
    } else {
        (-span / 2.0, span / 2.0)
    };
    let n_out = 500usize;
    let dt = (range.1 - range.0) / n_out as f64;
    let taus: Vec<f64> = (0..=n_out).map(|k| range.0 + k as f64 * dt).collect();
    let mut ys = vec![0.0; n_out + 1];
    if pa.curve.is_some() && pb.curve.is_some() {
        // a on its support, b on the same grid shifted by the range: t_i and t_i + τ_k both on grid points.
        let (lo, hi) = (
            pa.support.0.max(pb.support.0 - range.1),
            pa.support.1.min(pb.support.1 - range.0),
        );
        if lo <= hi && lo.is_finite() && hi.is_finite() {
            let ga = (lo / dt).floor() * dt;
            let na = (((hi - ga) / dt).ceil() as usize + 1).min(20_000);
            let sa = sample(pa, ga, dt, na);
            let gb = ga + range.0;
            let sb = sample(pb, gb, dt, na + n_out + 1);
            for (i, &va) in sa.iter().enumerate() {
                if va == 0.0 {
                    continue;
                }
                for (k, y) in ys.iter_mut().enumerate() {
                    *y += va * sb[i + k] * dt;
                }
            }
        }
    }
    for (k, &tau) in taus.iter().enumerate() {
        // a has an impulse at s: w·b(s + τ); b has one at s: w·a(s − τ).
        ys[k] += pa
            .impulses
            .iter()
            .map(|&(s, w)| w * pb.value(s + tau))
            .sum::<f64>();
        ys[k] += pb
            .impulses
            .iter()
            .map(|&(s, w)| w * pa.value(s - tau))
            .sum::<f64>();
    }
    let impulses = merged(
        pa.impulses
            .iter()
            .flat_map(|&(s, w)| pb.impulses.iter().map(move |&(r, v)| (r - s, w * v)))
            .filter(|(s, _)| *s >= range.0 && *s <= range.1)
            .collect(),
    );
    let auto = names[0] == names[1];
    let phi = correlation_name(names);
    let pts: Vec<Point> = taus.iter().zip(&ys).map(|(&t, &y)| [t, y]).collect();
    let has_curve = pa.curve.is_some() || pb.curve.is_some();
    let mut curves = Vec::new();
    if has_curve {
        let mut c = Curve::new(pts.clone(), format!("{phi}(τ)"));
        c.rows.push((
            String::new(),
            format!("= ∫ {}({var})·{}({var} + τ) d{var}", names[0], names[1]),
        ));
        if auto {
            if let Some(e) = integral(pa, true) {
                c.rows.push((
                    "Energie".into(),
                    format!("{phi}(0) = E = {}", format_three(e)),
                ));
            }
            c.rows.push((
                "Gerade, größter Wert bei τ = 0".into(),
                format!("{phi}(−τ) = {phi}(τ)"),
            ));
        } else if let Some(row) = best_match(&pts, names) {
            c.rows.push(row);
        }
        curves.push(c);
    }
    if impulses.is_empty() && curves.is_empty() {
        return None;
    }
    let lo = ys
        .iter()
        .copied()
        .chain(impulses.iter().map(|i| i.1))
        .fold(0.0_f64, f64::min);
    let hi = ys
        .iter()
        .copied()
        .chain(impulses.iter().map(|i| i.1))
        .fold(0.0_f64, f64::max);
    let mut spec = Spec::signal();
    spec.x = fine_axis(range.0, range.1);
    spec.y = fine_axis(lo, hi.max(lo + 1e-9));
    spec.x_name = shift_name(time);
    spec.y_name = format!("{phi}(τ)");
    let content = if curves.is_empty() {
        written(&impulses, "φ")
    } else {
        curves.extend(impulse_curves(&impulses, "τ"));
        TransformedContent::Curves(curves)
    };
    Some(TransformResult { spec, content })
}

/// The shift where two signals match best: the largest positive value of their cross-correlation.
fn best_match(pts: &[Point], names: [&str; 2]) -> Option<(String, String)> {
    let top = pts.iter().max_by(|a, b| a[1].total_cmp(&b[1]))?;
    if top[1] <= 1e-9 {
        return None;
    }
    // A plateau: its middle.
    let near: Vec<&Point> = pts
        .iter()
        .filter(|p| p[1] >= top[1] - 2e-3 * top[1])
        .collect();
    let tau = if near.len() > 1 && near.last()?[0] - near[0][0] < 0.5 * (pts.last()?[0] - pts[0][0])
    {
        (near[0][0] + near.last()?[0]) / 2.0
    } else {
        top[0]
    };
    let tau = if tau.abs() < 1e-9 { 0.0 } else { tau };
    Some((
        "Größte Ähnlichkeit".into(),
        format!(
            "τ = {}: {}(t) ≈ {}({})",
            format_three(tau),
            names[1],
            names[0],
            shifted("t", tau)
        ),
    ))
}

/// Two periodic signals of one period `T`: `φ(τ) = (1/T)·∫_T a(t)·b(t + τ) dt` over two periods.
fn power_correlation(
    pa: &Part,
    pb: &Part,
    names: [&str; 2],
    time: &str,
    var: &str,
) -> Option<TransformResult> {
    let period = pa.period?;
    let n = 512usize;
    let dt = period / n as f64;
    let sa = sample(pa, 0.0, dt, n);
    let sb = sample(pb, 0.0, dt, n);
    let at = |k: i64| -> f64 {
        (0..n)
            .map(|i| sa[i] * sb[(i as i64 + k).rem_euclid(n as i64) as usize])
            .sum::<f64>()
            / n as f64
    };
    let pts: Vec<Point> = (-(n as i64)..=n as i64)
        .step_by(2)
        .map(|k| [k as f64 * dt, at(k)])
        .collect();
    let auto = names[0] == names[1];
    let phi = correlation_name(names);
    let mut c = Curve::new(pts.clone(), format!("{phi}(τ)"));
    c.rows.push((
        "Über eine Periode gemittelt".into(),
        format!(
            "= (1/T)·∫ {}({var})·{}({var} + τ) d{var}, T = {}",
            names[0],
            names[1],
            format_three(period)
        ),
    ));
    if auto {
        c.rows.push((
            "Leistung".into(),
            format!("{phi}(0) = P = {}", format_three(at(0))),
        ));
        c.rows.push((
            "Periodisch wie das Signal".into(),
            format!("{phi}(τ + T) = {phi}(τ)"),
        ));
    } else if let Some(row) = best_match(&pts[pts.len() / 2..], names) {
        c.rows.push(row);
    }
    let lo = pts.iter().map(|p| p[1]).fold(0.0_f64, f64::min);
    let hi = pts.iter().map(|p| p[1]).fold(0.0_f64, f64::max);
    let mut spec = Spec::signal();
    spec.x = fine_axis(-period, period);
    spec.y = fine_axis(lo, hi.max(lo + 1e-9));
    spec.x_name = shift_name(time);
    spec.y_name = format!("{phi}(τ)");
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(vec![c]),
    })
}

/// Two sequences: `(x₁ * x₂)[k] = Σ x₁[i]·x₂[k − i]` or `φ₁₂[κ] = Σ x₁[k]·x₂[k + κ]`.
fn sequences(
    a: &Shape,
    b: &Shape,
    sa: Signal,
    sb: Signal,
    names: [&str; 2],
    op: Operation,
    source: &Spec,
) -> Option<TransformResult> {
    let stems = |shape: &Shape, sig: Signal| -> Vec<(i64, f64)> {
        signal::discrete_stems(shape)
            .into_iter()
            .map(|[k, v]| ((k + sig.t0).round() as i64, v + sig.base))
            .filter(|(_, v)| v.abs() > 1e-12)
            .collect()
    };
    let (xa, xb) = (stems(a, sa), stems(b, sb));
    if xa.is_empty() || xb.is_empty() {
        return None;
    }
    let mut out: std::collections::BTreeMap<i64, f64> = std::collections::BTreeMap::new();
    for &(i, va) in &xa {
        for &(j, vb) in &xb {
            let k = match op {
                Operation::Convolution => i + j,
                Operation::Correlation => j - i,
            };
            *out.entry(k).or_insert(0.0) += va * vb;
        }
    }
    let (first, last) = (*out.keys().next()?, *out.keys().next_back()?);
    let stems: Vec<Point> = (first..=last)
        .map(|k| [k as f64, out.get(&k).copied().unwrap_or(0.0)])
        .collect();
    let (label, y_name, x_name) = match op {
        Operation::Convolution => {
            let y = format!("({} ∗ {})[k]", names[0], names[1]);
            (
                format!("{y} = Σ {}[i]·{}[k − i]", names[0], names[1]),
                y,
                "k".to_owned(),
            )
        }
        Operation::Correlation => {
            let phi = format!("{}[κ]", correlation_name(names));
            (
                format!("{phi} = Σ {}[k]·{}[k + κ]", names[0], names[1]),
                phi,
                "κ".to_owned(),
            )
        }
    };
    let lo = stems.iter().map(|p| p[1]).fold(0.0_f64, f64::min);
    let hi = stems.iter().map(|p| p[1]).fold(0.0_f64, f64::max);
    let mut spec = Spec::discrete();
    let (min, max) = ((first.min(0) - 1) as f64, (last.max(0) + 1) as f64);
    spec.x = Axis {
        min,
        max,
        step: if max - min > 16.0 { 2.0 } else { 1.0 },
    };
    spec.y = fine_axis(lo, hi.max(lo + 1e-9));
    spec.x_name = x_name;
    spec.y_name = y_name;
    spec.sketch = source.sketch;
    // A short result is written out, `y[k] = δ[k] + 3δ[k−1]`; how it is found stands in the steps.
    let some = stems.iter().filter(|p| p[1].abs() > 1e-9).count();
    let content = if (1..=crate::solution::MOST).contains(&some) {
        let name = match op {
            Operation::Convolution => "y",
            Operation::Correlation => "φ",
        };
        spec.y_name = crate::chart_legend::call(name, &spec.x_name);
        TransformedContent::Impulses {
            stems,
            name: Some(name),
        }
    } else {
        TransformedContent::Discrete { stems, label }
    };
    Some(TransformResult { spec, content })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::tests::chart;
    use crate::signal_transform::value_at;

    fn shape_of(sig: Signal, id: &str) -> Shape {
        let axes = Axes::of(&chart()).unwrap();
        sig.shape(&axes, id.into(), "BALLPOINT", 0, 2.0)
    }

    fn rect(t0: f64, width: f64, height: f64) -> Signal {
        Signal {
            form: Form::Rect,
            t0,
            width,
            height,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        }
    }

    fn curves(r: &TransformResult) -> &[Curve] {
        match &r.content {
            TransformedContent::Curves(c) => c,
            _ => panic!("curves"),
        }
    }

    #[test]
    fn two_rectangles_convolve_into_a_trapezoid() {
        let axes = Axes::of(&chart()).unwrap();
        // 1 on [0, 1] and 1 on [0, 2]: rises on [0, 1], flat 1 on [1, 2], falls on [2, 3].
        let a = shape_of(rect(0.0, 1.0, 1.0), "a");
        let b = shape_of(rect(0.0, 2.0, 1.0), "b");
        let r = combine(&a, &b, ["x₁", "x₂"], Operation::Convolution, &axes).unwrap();
        let c = &curves(&r)[0];
        assert_eq!(c.label, "y(t) = (x₁ ∗ x₂)(t)");
        for (t, want) in [(0.5, 0.5), (1.5, 1.0), (2.5, 0.5), (3.5, 0.0), (-0.5, 0.0)] {
            let got = value_at(&c.pts, t).unwrap();
            assert!((got - want).abs() < 0.02, "y({t}) = {got}, want {want}");
        }
        let rows: Vec<String> = c.rows.iter().map(|r| format!("{} {}", r.0, r.1)).collect();
        assert!(rows.iter().any(|r| r.contains("t = 0 … 3")), "{rows:?}");
        assert!(rows.iter().any(|r| r.contains("1 · 2 = 2")), "{rows:?}");
        assert!(
            rows.iter().any(|r| r.contains("y = 1 bei t = 1 … 2")),
            "{rows:?}"
        );
        assert!(r.spec.y.max >= 1.0 && r.spec.x.min <= 0.0 && r.spec.x.max >= 3.0);
    }

    #[test]
    fn an_impulse_shifts_the_other_signal_and_two_impulses_give_one() {
        let axes = Axes::of(&chart()).unwrap();
        let d = Signal {
            form: Form::Dirac,
            height: 2.0,
            ..rect(1.0, 1.0, 2.0)
        };
        let delta = shape_of(d, "d");
        let pulse = shape_of(rect(0.0, 1.0, 1.0), "p");
        let r = combine(&delta, &pulse, ["x₁", "x₂"], Operation::Convolution, &axes).unwrap();
        let c = &curves(&r)[0];
        // 2·x₂(t − 1): 2 on [1, 2].
        assert!((value_at(&c.pts, 1.5).unwrap() - 2.0).abs() < 1e-9);
        assert!(value_at(&c.pts, 0.5).unwrap().abs() < 1e-9);
        let both = combine(&delta, &delta, ["x₁", "x₁"], Operation::Convolution, &axes).unwrap();
        let TransformedContent::Impulses { stems, name } = &both.content else {
            panic!()
        };
        assert_eq!((stems.as_slice(), *name), (&[[2.0, 4.0]][..], Some("y")));
        // Impulses beside a pulse: arrows, their sum written once.
        let mut both = shape_of(Signal::new(Form::Discrete, 0.0, 1.0), "t");
        crate::impulses::set(&mut both, &axes, &[[0.0, 1.0], [1.0, 3.0]]);
        let r = combine(&both, &pulse, ["x₁", "x₂"], Operation::Convolution, &axes).unwrap();
        let c = &curves(&r)[0];
        assert!((value_at(&c.pts, 0.5).unwrap() - 1.0).abs() < 1e-9);
        assert!((value_at(&c.pts, 1.5).unwrap() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_step_convolved_with_a_step_is_a_ramp_but_a_sine_with_a_step_does_not_exist() {
        let axes = Axes::of(&chart()).unwrap();
        let step = shape_of(Signal::new(Form::Step, 0.0, 1.0), "s");
        let r = combine(&step, &step, ["x₁", "x₁"], Operation::Convolution, &axes).unwrap();
        let c = &curves(&r)[0];
        assert!((value_at(&c.pts, 2.0).unwrap() - 2.0).abs() < 0.03);
        let sine = shape_of(
            Signal {
                form: Form::Sine,
                period: Some(2.0),
                ..rect(0.0, 2.0, 1.0)
            },
            "w",
        );
        assert!(combine(&sine, &step, ["x₁", "x₂"], Operation::Convolution, &axes).is_none());
        // The menu leaves out what does not exist.
        assert!(!exists(&sine, &step, Operation::Convolution));
        assert!(exists(&step, &step, Operation::Convolution));
        assert!(!exists(&step, &step, Operation::Correlation));
        assert!(exists(&sine, &sine, Operation::Correlation));
        assert!(combine(&step, &step, ["x₁", "x₁"], Operation::Correlation, &axes).is_none());
    }

    #[test]
    fn the_cross_correlation_finds_the_delay_and_the_autocorrelation_the_energy() {
        let axes = Axes::of(&chart()).unwrap();
        let a = shape_of(rect(0.0, 1.0, 1.0), "a");
        let b = shape_of(rect(2.0, 1.0, 1.0), "b");
        let r = combine(&a, &b, ["x₁", "x₂"], Operation::Correlation, &axes).unwrap();
        let c = &curves(&r)[0];
        assert_eq!(c.label, "φ₁₂(τ)");
        assert_eq!(r.spec.x_name, "τ");
        assert!(
            c.rows
                .iter()
                .any(|(w, f)| w == "Größte Ähnlichkeit" && f == "τ = 2: x₂(t) ≈ x₁(t − 2)"),
            "{:?}",
            c.rows
        );
        let auto = combine(&b, &b, ["x₂", "x₂"], Operation::Correlation, &axes).unwrap();
        let c = &curves(&auto)[0];
        assert!(
            c.rows.iter().any(|(_, f)| f == "φ₂₂(0) = E = 1"),
            "{:?}",
            c.rows
        );
        // A triangle of height 1 over −1 … 1.
        assert!((value_at(&c.pts, 0.5).unwrap() - 0.5).abs() < 0.02);
    }

    #[test]
    fn a_sine_correlated_with_itself_is_a_cosine_of_its_power() {
        let axes = Axes::of(&chart()).unwrap();
        let sine = shape_of(
            Signal {
                form: Form::Sine,
                period: Some(2.0),
                ..rect(0.0, 2.0, 2.0)
            },
            "w",
        );
        let r = combine(&sine, &sine, ["x₁", "x₁"], Operation::Correlation, &axes).unwrap();
        let c = &curves(&r)[0];
        // A²/2·cos(2πτ/T): 2 at 0, −2 at T/2.
        assert!((value_at(&c.pts, 0.0).unwrap() - 2.0).abs() < 1e-3);
        assert!((value_at(&c.pts, 1.0).unwrap() + 2.0).abs() < 1e-3);
        assert!(
            c.rows
                .iter()
                .any(|(w, f)| w == "Leistung" && f == "φ₁₁(0) = P = 2"),
            "{:?}",
            c.rows
        );
    }

    #[test]
    fn sequences_convolve_into_a_sequence() {
        let mut sheet = chart();
        Spec::discrete().write_into(&mut sheet.s);
        let axes = Axes::of(&sheet).unwrap();
        let seq = |id: &str, vals: &[f64]| {
            let mut sh = shape_of(Signal::new(Form::Discrete, 0.0, 1.0), id);
            let stems: Vec<Point> = vals
                .iter()
                .enumerate()
                .map(|(k, &v)| [k as f64, v])
                .collect();
            Signal::set_discrete(&mut sh, &axes, &stems, None);
            sh
        };
        let x = seq("x", &[1.0, 1.0]);
        let h = seq("h", &[1.0, 2.0, 1.0]);
        let r = combine(&x, &h, ["x₁", "x₂"], Operation::Convolution, &axes).unwrap();
        let TransformedContent::Impulses { stems, name } = &r.content else {
            panic!()
        };
        assert_eq!(*name, Some("y"));
        let vals: Vec<f64> = stems.iter().map(|p| p[1]).collect();
        assert_eq!(vals, vec![1.0, 3.0, 3.0, 1.0]);
    }
}
