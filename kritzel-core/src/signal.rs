//! Signals in a coordinate system (user wish 2026-12-14, `docs/COORDINATE_SYSTEMS.md`): a Dirac impulse, step,
//! rectangle, triangle, ramp, sawtooth, sine or exponential drawn into a chart (`Diagram`) is kept as numbers in axis
//! units, so it can be shifted, stretched and made periodic by dragging and stays exact when the axes change.
//!
//! A signal is a shape of kind [`KIND`] whose points `p` are the drawn polyline in page points (what older versions,
//! tapping, the eraser and the exporters see) and whose numbers sit under `sig`. Impulses add arrow heads through
//! [`paths`] (from `geom::paths_of`), so the screen, PDF, SVG and the hand-drawn look need nothing of their own.
//! A signal belongs to the chart it lies in ([`axes_for`]); no chart id is stored, so copies need no fixing.

use crate::diagram::{self, Geo, Plot};
use crate::model::{Diagram, Element, Shape};
use serde_json::{json, Map, Value};
use std::f64::consts::{E, TAU};

/// Shape kind of a signal.
pub const KIND: &str = "SIGNAL";
/// Key of the numbers in the shape.
const KEY: &str = "sig";

type Point = [f64; 2];

/// What a signal looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    Rect,
    Dirac,
    Step,
    Triangle,
    Sine,
    Saw,
    Ramp,
    Line,
    Exp,
    Equation,
    /// Discrete-time sequence `x[k]` / `h[k]` rendered as stems with circle heads (`extra["stems"]`).
    Discrete,
    /// Arbitrary sampled curve (e.g. frequency response `|H(e^{jΩ})|` or Fourier spectrum `|X(f)|`, `extra["pts"]`).
    Sampled,
}

/// Area fill / hatching mode between a signal curve and the x-axis (`y = 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shade {
    None,
    Hatch,
    Solid,
}

impl Shade {
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Hatch => Some("hatch"),
            Self::Solid => Some("solid"),
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "hatch" => Self::Hatch,
            "solid" => Self::Solid,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Keine",
            Self::Hatch => "Schraffiert",
            Self::Solid => "Gefüllt",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Hatch,
            Self::Hatch => Self::Solid,
            Self::Solid => Self::None,
        }
    }
}

impl Form {
    /// All forms in menu order.
    pub const ALL: [Form; 9] = [
        Form::Rect,
        Form::Dirac,
        Form::Step,
        Form::Triangle,
        Form::Sine,
        Form::Saw,
        Form::Ramp,
        Form::Line,
        Form::Exp,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Dirac => "dirac",
            Self::Step => "step",
            Self::Triangle => "tri",
            Self::Sine => "sine",
            Self::Saw => "saw",
            Self::Ramp => "ramp",
            Self::Line => "line",
            Self::Exp => "exp",
            Self::Equation => "eq",
            Self::Discrete => "discrete",
            Self::Sampled => "sampled",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .chain([Self::Equation, Self::Discrete, Self::Sampled])
            .find(|f| f.key() == key)
    }

    /// Name shown in the app (German; the language tables translate it).
    pub fn label(self) -> &'static str {
        match self {
            Self::Rect => "Rechteck",
            Self::Dirac => "Dirac-Impuls",
            Self::Step => "Sprung",
            Self::Triangle => "Dreieck",
            Self::Sine => "Sinus",
            Self::Saw => "Sägezahn",
            Self::Ramp => "Rampe",
            Self::Line => "Gerade",
            Self::Exp => "Exponential",
            Self::Equation => "Gleichung",
            Self::Discrete => "Folge x[k]",
            Self::Sampled => "Spektrum / Kurve",
        }
    }

    /// Can be single or periodic (a sine and a sawtooth always repeat, a step, ramp and decay never).
    pub fn repeats(self) -> bool {
        matches!(self, Self::Dirac | Self::Rect | Self::Triangle)
    }

    /// Always has a period.
    pub fn periodic(self) -> bool {
        matches!(self, Self::Sine | Self::Saw)
    }

    /// Uses `width` (pulse length, ramp/line run, time constant).
    fn has_width(self) -> bool {
        matches!(
            self,
            Self::Rect | Self::Triangle | Self::Ramp | Self::Line | Self::Exp
        )
    }
}

/// A signal in axis units.
///
/// - Dirac: impulses of weight `height` at `t0` (+ k·period).
/// - Step: `base` before `t0`, `base + height` from `t0`.
/// - Rect: `base + height` from `t0` for `width` (+ k·period), else `base`.
/// - Triangle: from `base` at `t0` up to `base + height` at `t0 + width/2` and back at `t0 + width`.
/// - Sine: `base + height · sin(2π (t − t0) / period)`.
/// - Saw: rises from `base` at `t0` to `base + height` over one period, then drops.
/// - Ramp: `base` before `t0`, then rises by `height` every `width`.
/// - Exp: `base` before `t0`, then `base + height · e^(−(t − t0) / width)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    pub form: Form,
    pub t0: f64,
    pub width: f64,
    pub height: f64,
    pub base: f64,
    /// `None` = once.
    pub period: Option<f64>,
    /// Drawn range on the time axis; `None` = from the start or to the end of the axis.
    pub from: Option<f64>,
    pub to: Option<f64>,
}

/// How near to a jump a computed time counts as the jump itself.
fn jump_tolerance(t: f64, length: f64) -> f64 {
    1e-10 * (1.0 + t.abs() + length.abs())
}

impl Signal {
    /// A signal of `form` with plain values for an axis with this step: one step wide, one high, at `t0`.
    pub fn new(form: Form, t0: f64, step: f64) -> Self {
        let step = if step.is_finite() && step > 0.0 {
            step
        } else {
            1.0
        };
        let mut signal = Self {
            form,
            t0,
            width: step,
            height: step,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        if form.periodic() {
            signal.period = Some(2.0 * step);
        }
        if form == Form::Exp {
            signal.width = step;
        }
        signal
    }

    /// Keep the existing x range and frame. Expand only the necessary side
    /// of the value axis and thin the ticks for a large change in magnitude.
    pub fn include_level(spec: &mut crate::diagram::Spec, level: f64) {
        let y = &mut spec.y;
        if !level.is_finite() || (y.min..=y.max).contains(&level) {
            return;
        }
        let span = y.max.max(level) - y.min.min(level);
        let step = crate::signal_transform::fine_step(span).max(y.step);
        if level > y.max {
            y.max = (level / step + 0.15).ceil() * step;
        }
        if level < y.min {
            y.min = (level / step - 0.15).floor() * step;
        }
        y.step = step;
    }

    /// Makes room for a typed formula: a curve that leaves the values a little is shown whole, one that lies outside
    /// altogether comes into view. One that shoots far off (a steep line, a square) stays cut at the frame instead of
    /// flattening everything else.
    pub fn include_formula(spec: &mut crate::diagram::Spec, source: &str) {
        let Some(expr) = crate::plot_expression::Expression::parse(source) else {
            return;
        };
        let (a, b) = (spec.x.min, spec.x.max);
        if spec.x_log || spec.y_log || b.is_nan() || a.is_nan() || b <= a {
            return;
        }
        let (mut lo, mut hi, mut seen) = (f64::INFINITY, f64::NEG_INFINITY, false);
        for i in 0..=512 {
            let v = expr.value(a + (b - a) * f64::from(i) / 512.);
            if v.is_finite() {
                (lo, hi) = (lo.min(v), hi.max(v));
                seen |= (spec.y.min..=spec.y.max).contains(&v);
            }
        }
        if hi < lo || lo.abs().max(hi.abs()) > 1e9 {
            return;
        }
        let mut next = spec.clone();
        for v in [lo, hi] {
            // A curve sampled at its peak: 1,4999 is 1,5.
            Self::include_level(&mut next, (v * 1e3).round() / 1e3);
        }
        let span = |s: &crate::diagram::Spec| s.y.max - s.y.min;
        if !seen || span(&next) <= 2.5 * span(spec) {
            spec.y = next.y;
        }
    }

    /// The numbers of a signal shape.
    pub fn of(shape: &Shape) -> Option<Self> {
        if shape.k != KIND {
            return None;
        }
        let o = shape.extra.get(KEY)?.as_object()?;
        let num = |k: &str| o.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
        let signal = Self {
            form: Form::from_key(o.get("f")?.as_str()?)?,
            t0: num("t0").unwrap_or(0.0),
            width: num("w").unwrap_or(1.0),
            height: num("a").unwrap_or(1.0),
            base: num("y0").unwrap_or(0.0),
            period: num("T").filter(|t| *t > 0.0),
            from: num("from"),
            to: num("to"),
        };
        Some(signal.sane())
    }

    /// Writes the numbers into the shape (rounded like the rest of the file).
    pub fn store(&self, shape: &mut Shape) {
        let r = |v: f64| (v * 1e6).round() / 1e6;
        let mut o = Map::new();
        o.insert("f".into(), self.form.key().into());
        o.insert("t0".into(), json!(r(self.t0)));
        if self.form.has_width() {
            o.insert("w".into(), json!(r(self.width)));
        }
        o.insert("a".into(), json!(r(self.height)));
        if self.base != 0.0 {
            o.insert("y0".into(), json!(r(self.base)));
        }
        if let Some(t) = self.period {
            o.insert("T".into(), json!(r(t)));
        }
        if let Some(v) = self.from {
            o.insert("from".into(), json!(r(v)));
        }
        if let Some(v) = self.to {
            o.insert("to".into(), json!(r(v)));
        }
        shape.extra.insert(KEY.into(), Value::Object(o));
    }

    /// The same signal apart from its drawn range: the pieces one signal falls into when a stretch of it is erased
    /// (`settle_cut`). They count as one signal where only the model matters (one phasor, steered together). Not for
    /// forms whose numbers live elsewhere (equations, sequences, sampled curves).
    pub fn same_model(&self, other: &Signal) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
        !matches!(self.form, Form::Equation | Form::Discrete | Form::Sampled)
            && self.form == other.form
            && close(self.t0, other.t0)
            && close(self.width, other.width)
            && close(self.height, other.height)
            && close(self.base, other.base)
            && match (self.period, other.period) {
                (Some(a), Some(b)) => close(a, b),
                (None, None) => true,
                _ => false,
            }
    }

    /// Repairs impossible numbers (zero widths, a period shorter than its pulse, a periodic form without period).
    pub fn sane(mut self) -> Self {
        let fix = |v: f64, fallback: f64| if v.is_finite() { v } else { fallback };
        self.t0 = fix(self.t0, 0.0);
        self.base = fix(self.base, 0.0);
        self.height = fix(self.height, 1.0);
        self.width = fix(self.width, 1.0).abs().max(1e-6);
        if self.form.periodic() && self.period.is_none() {
            self.period = Some(2.0 * self.width);
        }
        if !self.form.periodic() && !self.form.repeats() {
            self.period = None;
        }
        if let Some(t) = self.period {
            let t = fix(t, 2.0 * self.width).abs().max(1e-6);
            self.period = Some(t);
            match self.form {
                Form::Rect if self.width >= t => self.width = t / 2.0,
                Form::Triangle if self.width > t => self.width = t,
                _ => {}
            }
        }
        if let (Some(a), Some(b)) = (self.from, self.to) {
            if b < a {
                self.from = Some(b);
                self.to = Some(a);
            }
        }
        self
    }

    /// The time range drawn on these axes.
    pub fn range(&self, axes: &Axes) -> (f64, f64) {
        let (x0, x1) = axes.x_range();
        let lo = self.from.unwrap_or(x0);
        let hi = self.to.unwrap_or(x1);
        if hi > lo {
            (lo, hi)
        } else {
            (hi, lo)
        }
    }

    /// Times of the repetitions that start in `[lo, hi]` (just `t0` for a single signal), at most 2000.
    fn starts(&self, lo: f64, hi: f64) -> Vec<f64> {
        match self.period {
            Some(t) if t > 0.0 => {
                let first = ((lo - self.t0) / t).floor() as i64;
                let last = ((hi - self.t0) / t).ceil() as i64;
                if last - first > 2000 {
                    return vec![self.t0];
                }
                (first..=last).map(|k| self.t0 + k as f64 * t).collect()
            }
            _ => vec![self.t0],
        }
    }

    /// Time since the start of the current repetition, and whether there is one at all.
    fn phase(&self, t: f64, right: bool) -> f64 {
        let u = t - self.t0;
        match self.period {
            Some(p) if p > 0.0 => {
                let u = u.rem_euclid(p);
                // At a start the right limit is the new period, the left one the end of the period before. A start
                // is computed too (t0 + k·p): without the tolerance rounding puts it on the wrong side, and the
                // edge of a pulse becomes a ramp.
                if u.min(p - u) > jump_tolerance(t, p) {
                    u
                } else if right {
                    0.0
                } else {
                    p
                }
            }
            _ if u.abs() <= jump_tolerance(t, self.width) => 0.0,
            _ => u,
        }
    }

    /// Value at time `t`, the right or the left limit at a jump. Impulses have only their base.
    pub fn value(&self, t: f64, right: bool) -> f64 {
        let u = self.phase(t, right);
        let (b, h, w) = (self.base, self.height, self.width);
        match self.form {
            Form::Dirac | Form::Equation | Form::Discrete | Form::Sampled => b,
            Form::Step => {
                if u > 0.0 || (u == 0.0 && right) {
                    b + h
                } else {
                    b
                }
            }
            Form::Rect => {
                let u = if (u - w).abs() <= jump_tolerance(t, w) {
                    w
                } else {
                    u
                };
                let inside = if right {
                    u >= 0.0 && u < w
                } else {
                    u > 0.0 && u <= w
                };
                if inside {
                    b + h
                } else {
                    b
                }
            }
            Form::Triangle => {
                if (0.0..=w).contains(&u) {
                    b + h * (1.0 - (2.0 * u / w - 1.0).abs())
                } else {
                    b
                }
            }
            Form::Ramp => {
                if u > 0.0 {
                    b + h * u / w
                } else {
                    b
                }
            }
            Form::Line => b + h * (t - self.t0) / w,
            Form::Saw => {
                let p = self.period.unwrap_or(1.0);
                b + h * u / p
            }
            Form::Sine => {
                let p = self.period.unwrap_or(1.0);
                b + h * (TAU * (t - self.t0) / p).sin()
            }
            Form::Exp => {
                if u > 0.0 || (u == 0.0 && right) {
                    b + h * (-u / w).exp()
                } else {
                    b
                }
            }
        }
    }

    /// Times inside `(lo, hi)` where the line bends or jumps.
    pub(crate) fn knots(&self, lo: f64, hi: f64) -> Vec<f64> {
        let w = self.width;
        let offsets: &[f64] = match self.form {
            Form::Step | Form::Ramp | Form::Exp | Form::Saw | Form::Dirac => &[0.0],
            Form::Rect => &[0.0, w],
            Form::Triangle => &[0.0, w / 2.0, w],
            Form::Line | Form::Sine | Form::Equation | Form::Discrete | Form::Sampled => &[],
        };
        let mut out: Vec<f64> = self
            .starts(lo, hi)
            .into_iter()
            .flat_map(|s| offsets.iter().map(move |o| s + o))
            .filter(|t| *t > lo + 1e-9 && *t < hi - 1e-9)
            .collect();
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        out
    }

    /// The line in axis units over its range: corners (twice at a jump), sampled curves for sine and decay. For
    /// impulses: base, tip, base for each.
    pub fn vertices(&self, lo: f64, hi: f64) -> Vec<Point> {
        if hi <= lo {
            return Vec::new();
        }
        let mut out: Vec<Point> = Vec::new();
        let mut push = |p: Point| {
            if out
                .last()
                .is_none_or(|q: &Point| (q[0] - p[0]).abs() > 1e-12 || (q[1] - p[1]).abs() > 1e-12)
            {
                out.push(p);
            }
        };
        match self.form {
            Form::Dirac => {
                let ts: Vec<f64> = match self.period {
                    Some(_) => self
                        .starts(lo, hi)
                        .into_iter()
                        .filter(|t| *t >= lo - 1e-9 && *t <= hi + 1e-9)
                        .collect(),
                    None => vec![self.t0],
                };
                let ts = if ts.is_empty() { vec![self.t0] } else { ts };
                for t in ts {
                    push([t, self.base]);
                    push([t, self.base + self.height]);
                    push([t, self.base]);
                }
            }
            Form::Sine => {
                let p = self.period.unwrap_or(1.0);
                let n = (((hi - lo) / p * 64.0).ceil() as usize).clamp(32, 4096);
                for i in 0..=n {
                    let t = lo + (hi - lo) * i as f64 / n as f64;
                    push([t, self.value(t, true)]);
                }
            }
            Form::Exp => {
                if self.from.is_some() {
                    push([lo, self.value(lo, false)]);
                }
                push([lo, self.value(lo, true)]);
                if self.t0 > lo && self.t0 < hi {
                    push([self.t0, self.value(self.t0, false)]);
                }
                let start = self.t0.max(lo);
                let end = (self.t0 + 6.0 * self.width).min(hi);
                if end > start {
                    for i in 0..=48 {
                        let t = start + (end - start) * i as f64 / 48.0;
                        push([t, self.value(t, true)]);
                    }
                }
                push([hi, self.value(hi, false)]);
            }
            _ => {
                // A drawn range that starts or ends on a jump shows the jump (a pulse drawn on its own keeps its
                // edges); over the whole axis the line just runs on.
                if self.from.is_some() {
                    push([lo, self.value(lo, false)]);
                }
                push([lo, self.value(lo, true)]);
                for t in self.knots(lo, hi) {
                    push([t, self.value(t, false)]);
                    push([t, self.value(t, true)]);
                }
                push([hi, self.value(hi, false)]);
                if self.to.is_some() {
                    push([hi, self.value(hi, true)]);
                }
            }
        }
        out
    }

    /// The drawn polyline on these axes. Equations also need their source (see geometry).
    pub fn polyline(&self, axes: &Axes) -> Vec<f64> {
        self.geometry(axes, None).0
    }

    /// Finite visible runs. Clip at the actual boundary, so changing either axis re-exposes
    /// the function without losing its defining values. Work is bounded per signal.
    fn geometry(&self, axes: &Axes, shape: Option<&Shape>) -> (Vec<f64>, Vec<usize>) {
        let equation = shape.and_then(equation);
        let (left, right) = axes.x_range();
        let (lo, hi) = self.range(axes);
        let (lo, hi) = (lo.max(left), hi.min(right));
        let (bottom, top) = axes.y_range();
        let mut points = Vec::new();
        let mut breaks = Vec::new();
        let mut connected = false;
        let mut segment = |[x, y]: Point, [u, v]: Point| {
            if ![y, v, v - y].iter().all(|a| a.is_finite()) || y.max(v) < bottom || y.min(v) > top {
                connected = false;
                return;
            }
            let crop = |t: f64, z: f64| {
                let c = z.clamp(bottom, top);
                let t = if c == z {
                    t
                } else {
                    x + (u - x) * ((c - y) / (v - y))
                };
                axes.page([t, c])
            };
            let a = crop(x, y);
            let b = crop(u, v);
            if a == b {
                return;
            }
            if !connected || !(bottom..=top).contains(&y) {
                if !points.is_empty() {
                    breaks.push(points.len() / 2);
                }
                points.extend(a);
            }
            points.extend(b);
            connected = true;
        };
        if self.form == Form::Equation {
            if let Some(expr) = equation.and_then(crate::plot_expression::Expression::parse) {
                let n = (axes.plot.pw.ceil() as usize).clamp(256, 1024);
                let point = |t: f64| [t, self.base + expr.value(t - self.t0)];
                let mut a = point(lo);
                for i in 1..=n {
                    let b = point(lo + (hi - lo) * i as f64 / n as f64);
                    // Do not draw a vertical bridge across a pole, including one between samples.
                    if a[1].min(b[1]) < bottom
                        && a[1].max(b[1]) > top
                        && (point((a[0] + b[0]) * 0.5)[1] - (a[1] + b[1]) * 0.5).abs()
                            > (top - bottom) * 0.5
                    {
                        segment([0., f64::NAN], b);
                    } else {
                        segment(a, b);
                    }
                    a = b;
                }
            }
        } else if self.form == Form::Discrete {
            if let Some(stems) = shape.map(discrete_stems) {
                for [k, val] in stems {
                    let x = k + self.t0;
                    if (left..=right).contains(&x) {
                        let y0 = self.base.clamp(bottom, top);
                        let y1 = (self.base + val).clamp(bottom, top);
                        points.extend(axes.page([x, y0]));
                        points.extend(axes.page([x, y1]));
                        points.extend(axes.page([x, y0]));
                    }
                }
            }
        } else if self.form == Form::Sampled {
            if let Some(pts) = shape.map(sampled_points) {
                for pair in pts.windows(2) {
                    let a = [pair[0][0] + self.t0, pair[0][1] + self.base];
                    let b = [pair[1][0] + self.t0, pair[1][1] + self.base];
                    if b[0] >= left && a[0] <= right {
                        segment(a, b);
                    }
                }
            }
        } else if self.form == Form::Dirac {
            for [x, y] in self.vertices(lo, hi) {
                if (left..=right).contains(&x) {
                    points.extend(axes.page([x, y.clamp(bottom, top)]));
                }
            }
        } else {
            for pair in self.vertices(lo, hi).windows(2) {
                segment(pair[0], pair[1]);
            }
        }
        (points, breaks)
    }

    /// Replaces only valid, visible input. Invalid edits leave the previous graph intact.
    pub fn set_equation(shape: &mut Shape, axes: &Axes, source: &str) -> bool {
        let eq = Self::new(Form::Equation, 0., 1.);
        let mut probe = shape.clone();
        probe.extra.insert("expr".into(), source.trim().into());
        let (points, breaks) = eq.geometry(axes, Some(&probe));
        if points.is_empty() {
            return false;
        }
        shape.extra.insert("expr".into(), source.trim().into());
        eq.store(shape);
        crate::typed_signal::forget(shape);
        store_points(shape, points, breaks);
        update_shade_base(shape, axes);
        true
    }

    /// Whether anything of the signal lies inside these axes.
    pub fn shows(&self, axes: &Axes) -> bool {
        !self.geometry(axes, None).0.is_empty()
    }

    /// Creates or replaces a discrete-time stem sequence `h[k]` / `x[k]`.
    pub fn set_discrete(shape: &mut Shape, axes: &Axes, stems: &[[f64; 2]], label: Option<&str>) {
        let r = |v: f64| (v * 1e4).round() / 1e4;
        let arr: Vec<Value> = stems
            .iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .map(|p| json!([r(p[0]), r(p[1])]))
            .collect();
        shape.extra.insert("stems".into(), Value::Array(arr));
        if let Some(expr) = label {
            shape.extra.insert("expr".into(), expr.into());
        } else {
            shape.extra.remove("expr");
        }
        let sig = Self {
            form: Form::Discrete,
            t0: 0.0,
            width: 1.0,
            height: 1.0,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        sig.apply(shape, axes);
    }

    /// Creates or replaces an arbitrary sampled curve (e.g. spectrum `|X(f)|` or `|H(e^{jΩ})|`).
    pub fn set_sampled(shape: &mut Shape, axes: &Axes, pts: &[[f64; 2]], label: Option<&str>) {
        let r = |v: f64| (v * 1e4).round() / 1e4;
        let arr: Vec<Value> = pts
            .iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .map(|p| json!([r(p[0]), r(p[1])]))
            .collect();
        shape.extra.insert("pts".into(), Value::Array(arr));
        if let Some(expr) = label {
            shape.extra.insert("expr".into(), expr.into());
        } else {
            shape.extra.remove("expr");
        }
        let sig = Self {
            form: Form::Sampled,
            t0: 0.0,
            width: 1.0,
            height: 1.0,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        sig.apply(shape, axes);
    }

    /// A new signal shape.
    pub fn shape(&self, axes: &Axes, id: String, pen: &str, color: i64, width: f64) -> Shape {
        let mut shape = Shape {
            id,
            k: KIND.into(),
            pen: pen.into(),
            c: color,
            w: width,
            p: Vec::new(),
            d: None,
            f: None,
            extra: Default::default(),
        };
        self.apply(&mut shape, axes);
        shape
    }

    /// Stores the numbers and redraws the shape's line on these axes.
    pub fn apply(&self, shape: &mut Shape, axes: &Axes) {
        let mut settled = *self;
        crate::impulses::settle(shape, &mut settled, axes);
        settled.store(shape);
        let (mut points, breaks) = settled.geometry(axes, Some(shape));
        if points.is_empty() {
            // Keep an anchor for chart membership so expanding a previously clipped chart restores the graph.
            points.extend(axes.page([axes.x_range().0, axes.y_range().0]));
        }
        if settled.form == Form::Discrete {
            let [dx, dy] = crate::impulses::beside(shape, axes);
            for p in points.as_chunks_mut::<2>().0 {
                p[0] += dx;
                p[1] += dy;
            }
        }
        store_points(shape, points, breaks);
        update_shade_base(shape, axes);
        crate::hand_line::Hand::store(shape, axes);
    }

    /// The start of the repetition the handles sit on: `t0` while it lies in the range, else the first in it.
    fn anchor(&self, lo: f64, hi: f64) -> f64 {
        match self.period {
            Some(t) if t > 0.0 && !(lo - 1e-9..=hi + 1e-9).contains(&self.t0) => {
                self.t0 + ((lo - self.t0) / t).ceil() * t
            }
            _ => self.t0,
        }
    }

    /// The same signal with `t0` moved by whole periods into its range (after a drag, so its handles are in view).
    pub fn settled(self, axes: &Axes) -> Self {
        let (lo, hi) = self.range(axes);
        Self {
            t0: self.anchor(lo, hi),
            ..self
        }
        .sane()
    }

    /// The handles of the signal on these axes (page points).
    pub fn grips(&self, axes: &Axes) -> Vec<Grip> {
        self.grips_near(axes, None, 0.)
    }

    /// One set of handles around the user's most recent contact. Work is independent of cycle count.
    /// Keep range ends at their true coordinates and separate parameter handles in screen space.
    pub fn grips_near(&self, axes: &Axes, near: Option<f64>, separation: f64) -> Vec<Grip> {
        if matches!(self.form, Form::Equation | Form::Discrete | Form::Sampled) {
            return Vec::new();
        }
        let (lo, hi) = self.range(axes);
        let (x0, x1) = axes.x_range();
        let (lo, hi) = (lo.max(x0), hi.min(x1));
        if lo >= hi {
            return Vec::new();
        }
        let ta = self.anchor(lo, hi);
        let (b, h, w) = (self.base, self.height, self.width);
        let inside = |t: f64| t >= lo - 1e-9 && t <= hi + 1e-9;
        let mut out: Vec<(Role, Point)> = Vec::new();
        let period = self.period;
        match self.form {
            Form::Dirac => {
                out.push((Role::Height, [ta, b + h]));
                if let Some(t) = period.filter(|t| inside(ta + t)) {
                    out.push((Role::Period, [ta + t, b + h / 2.0]));
                }
            }
            Form::Rect => {
                out.push((Role::Height, [ta + w / 2.0, b + h]));
                out.push((Role::Width, [ta + w, b + h / 2.0]));
                if let Some(t) = period.filter(|t| inside(ta + t)) {
                    out.push((Role::Period, [ta + t, b + h / 2.0]));
                }
            }
            Form::Triangle => {
                out.push((Role::Height, [ta + w / 2.0, b + h]));
                match period {
                    // A triangle wave without gaps: its end is the next start, one handle for both.
                    Some(t) if (t - w).abs() < 1e-9 => {
                        if inside(ta + t) {
                            out.push((Role::Period, [ta + t, b]));
                        }
                    }
                    Some(t) => {
                        out.push((Role::Width, [ta + w, b]));
                        if inside(ta + t) {
                            out.push((Role::Period, [ta + t, b]));
                        }
                    }
                    None => out.push((Role::Width, [ta + w, b])),
                }
            }
            Form::Step => {
                let d = (hi - self.t0).min(axes.step_x()) / 2.0;
                out.push((Role::Height, [self.t0 + d.max(0.0), b + h]));
            }
            Form::Equation | Form::Discrete | Form::Sampled => {}
            Form::Ramp => out.push((Role::Height, [self.t0 + w, b + h])),
            Form::Line => {
                if h.abs() < 1e-9 {
                    out.push((Role::Height, [0.5 * (lo + hi), b]));
                } else {
                    let (y0, y1) = axes.y_range();
                    let t_y0 = self.t0 + w * (y0 - b) / h;
                    let t_y1 = self.t0 + w * (y1 - b) / h;
                    let vis_lo = lo.max(t_y0.min(t_y1));
                    let vis_hi = hi.min(t_y0.max(t_y1));
                    let pt = [self.t0 + w, b + h];
                    if pt[0] >= vis_lo - 1e-9
                        && pt[0] <= vis_hi + 1e-9
                        && pt[1] >= y0 - 1e-8
                        && pt[1] <= y1 + 1e-8
                    {
                        out.push((Role::Height, pt));
                    } else if vis_hi > vis_lo {
                        let th = vis_lo + 0.65 * (vis_hi - vis_lo);
                        out.push((Role::Height, [th, self.value(th, true)]));
                    }
                }
            }
            Form::Saw => {
                let t = period.unwrap_or(1.0);
                out.push((Role::Height, [ta + t, b + h]));
                if inside(ta + t) {
                    out.push((Role::Period, [ta + t, b]));
                }
            }
            Form::Sine => {
                let t = period.unwrap_or(1.0);
                let crest = if inside(ta + t / 4.0) {
                    ta + t / 4.0
                } else {
                    ta - 3.0 * t / 4.0
                };
                out.push((Role::Height, [crest, b + h]));
                if inside(ta + t) {
                    out.push((Role::Period, [ta + t, b]));
                }
            }
            Form::Exp => {
                out.push((Role::Height, [self.t0, b + h]));
                out.push((Role::Width, [self.t0 + w, b + h / E]));
            }
        }
        if let Some(t) = period {
            if !out.iter().any(|(r, _)| *r == Role::Period) {
                let y = if matches!(self.form, Form::Rect | Form::Dirac) {
                    b + h / 2.
                } else {
                    b
                };
                out.push((Role::Period, [ta, y]));
            }
            for (_, p) in &mut out {
                let min = ((lo - p[0]) / t - 1e-8).ceil();
                let max = ((hi - p[0]) / t + 1e-8).floor();
                if min <= max {
                    let steps = near.map_or(0., |x| ((x - p[0]) / t).round());
                    p[0] += steps.clamp(min, max) * t;
                }
            }
        }
        // A single pulse offers to repeat: a faint copy one gap to the right.
        let gap = self
            .ghost_period(axes)
            .filter(|_| self.form.repeats() && period.is_none());
        if let Some(gap) = gap {
            let t = self.t0 + gap;
            let v = if self.form == Form::Triangle {
                b
            } else {
                b + h / 2.0
            };
            if t <= axes.x_range().1 + 1e-9 {
                out.push((Role::Repeat, [t, v]));
            }
        }
        // The ends of the range (not for a single impulse), where the line starts and ends.
        if !(self.form == Form::Dirac && period.is_none()) {
            let first = self.from.is_none();
            let last = self.to.is_some();
            let (start_edge, end_edge) = if self.form == Form::Ramp {
                let (min, max) = axes.y_range();
                let limit = if h > 0.0 { max } else { min };
                (lo, hi.min(self.t0 + w * (limit - b) / h))
            } else if self.form == Form::Line && h.abs() >= 1e-9 {
                let (min, max) = axes.y_range();
                let t_min = self.t0 + w * (min - b) / h;
                let t_max = self.t0 + w * (max - b) / h;
                let vis_lo = lo.max(t_min.min(t_max));
                let vis_hi = hi.min(t_min.max(t_max));
                if vis_hi >= vis_lo {
                    (vis_lo, vis_hi)
                } else {
                    (lo, hi)
                }
            } else {
                (lo, hi)
            };
            out.push((
                Role::Start,
                [start_edge, self.edge_value(start_edge, first)],
            ));
            out.push((Role::End, [end_edge, self.edge_value(end_edge, last)]));
        }
        let (y0, y1) = axes.y_range();
        // A narrow pulse needs its width handle right on the falling edge.
        // Range handles keep priority over the crest at a sine endpoint.
        out.sort_by_key(|(role, _)| *role == Role::Width);
        let mut grips: Vec<Grip> = Vec::new();
        for (role, at) in out.into_iter().rev() {
            if (!inside(at[0]) && role != Role::Repeat) || at[1] < y0 - 1e-8 || at[1] > y1 + 1e-8 {
                continue;
            }
            let mut point = axes.page(at);
            let mut n = 0;
            while n < 6
                && grips
                    .iter()
                    .any(|g| (g.point[0] - point[0]).hypot(g.point[1] - point[1]) < separation)
            {
                if matches!(role, Role::Start | Role::End) {
                    point[0] += if role == Role::End {
                        separation
                    } else {
                        -separation
                    };
                } else {
                    point[1] += if at[1] > b { -separation } else { separation };
                }
                n += 1;
            }
            grips.push(Grip { role, at, point });
        }
        grips.reverse();
        grips
    }

    fn edge_value(&self, t: f64, right: bool) -> f64 {
        if self.form == Form::Dirac {
            self.base
        } else {
            self.value(t, right)
        }
    }

    /// The period a single pulse would get from its "repeat" handle before it is dragged: twice its width, at least
    /// its width plus one step.
    fn ghost_period(&self, axes: &Axes) -> Option<f64> {
        let step = axes.step_x();
        let w = if self.form == Form::Dirac {
            0.0
        } else {
            self.width
        };
        let gap = (2.0 * w).max(w + step);
        gap.is_finite().then_some(gap)
    }

    /// The faint copy shown at the "repeat" handle (page points), for a single pulse.
    pub fn ghost(&self, axes: &Axes) -> Option<Vec<Point>> {
        if !self.form.repeats() || self.period.is_some() {
            return None;
        }
        let gap = self.ghost_period(axes)?;
        let t0 = self.t0 + gap;
        let (lo, hi) = match self.form {
            Form::Dirac => (t0, t0 + 1e-6),
            _ => (t0, t0 + self.width),
        };
        let copy = Self {
            t0,
            from: Some(lo),
            to: Some(hi),
            ..*self
        };
        if lo > axes.x_range().1 + 1e-9 {
            return None;
        }
        let points: Vec<Point> = copy
            .vertices(lo, hi)
            .into_iter()
            .map(|q| axes.page(q))
            .collect();
        (points.len() >= 2).then_some(points)
    }

    /// The signal after a handle (or the line itself, [`Role::Shift`]) was dragged from axis point `grab` to `now`.
    /// `unit` is the snapping step on both axes; every value lands on it.
    pub fn dragged(&self, role: Role, grip: Point, grab: Point, now: Point, unit: Point) -> Self {
        let (ux, uy) = (unit[0].max(1e-9), unit[1].max(1e-9));
        let snap_t = |t: f64| (t / ux).round() * ux;
        let snap_v = |v: f64| (v / uy).round() * uy;
        let (dt, dv) = (now[0] - grab[0], now[1] - grab[1]);
        let (gt, gv) = (snap_t(grip[0] + dt), snap_v(grip[1] + dv));
        let mut s = *self;
        let nonzero = |v: f64, old: f64| {
            if v.abs() < 1e-9 {
                if old < 0.0 {
                    -uy
                } else {
                    uy
                }
            } else {
                v
            }
        };
        match role {
            Role::Shift => {
                let t0 = snap_t(self.t0 + dt);
                let shift = t0 - self.t0;
                s.t0 = t0;
                s.base = snap_v(self.base + dv);
                s.from = self.from.map(|v| v + shift);
                s.to = self.to.map(|v| v + shift);
            }
            Role::Height => {
                if self.form == Form::Line {
                    if self.height.abs() < 1e-9 {
                        // Horizontal constant: dragging the center handle shifts y = c up/down.
                        s.base = gv;
                    } else {
                        let run = gt - self.t0;
                        if run.abs() >= ux {
                            s.width = run.abs();
                            s.height = if run >= 0.0 {
                                gv - self.base
                            } else {
                                self.base - gv
                            };
                        } else {
                            s.height = gv - self.base;
                        }
                        if s.height.abs() < 1e-9 {
                            s.height = 0.0;
                        }
                    }
                } else {
                    if self.form == Form::Ramp {
                        s.width = (gt - self.t0).max(ux);
                    }
                    s.height = nonzero(gv - self.base, self.height);
                }
            }
            Role::Width => {
                let ta = grip[0] - self.width;
                let mut w = (gt - ta).max(ux);
                if self.form == Form::Exp {
                    w = (gt - self.t0).max(ux);
                }
                if let Some(t) = self.period {
                    w = match self.form {
                        Form::Rect => w.min(t - ux).max(ux.min(t / 2.0)),
                        Form::Triangle => w.min(t),
                        _ => w,
                    };
                }
                s.width = w;
            }
            Role::Period => {
                s.from = None;
                s.to = None;
                let ta = grip[0] - self.period.unwrap_or(0.0);
                let min = match self.form {
                    Form::Rect => self.width + ux,
                    Form::Triangle => self.width,
                    _ => ux,
                };
                let t = (gt - ta).max(min);
                // A triangle wave without gaps keeps none.
                if self.form == Form::Triangle
                    && self
                        .period
                        .is_some_and(|old| (old - self.width).abs() < 1e-9)
                {
                    s.width = (gt - ta).max(ux);
                    s.period = Some(s.width);
                } else {
                    s.period = Some(t);
                }
                if self.form == Form::Saw {
                    s.width = s.period.unwrap_or(t);
                }
            }
            Role::Repeat => {
                let min = match self.form {
                    Form::Dirac => ux,
                    Form::Rect => self.width + ux,
                    _ => self.width,
                };
                s.period = Some((gt - self.t0).max(min));
                // Repeating fills the whole axis, like a periodic signal in the book.
                s.from = None;
                s.to = None;
            }
            Role::Stem(_) => {}
            Role::Start => {
                let end = self.to.unwrap_or(f64::INFINITY);
                s.from = Some(gt.min(end - ux));
            }
            Role::End => {
                let start = self.from.unwrap_or(f64::NEG_INFINITY);
                s.to = Some(gt.max(start + ux));
            }
        }
        // A single pulse stays whole inside its drawn range: the range grows with it.
        if s.period.is_none() && matches!(s.form, Form::Rect | Form::Triangle) {
            if let Some(from) = s.from {
                s.from = Some(from.min(s.t0));
            }
            if let Some(to) = s.to {
                s.to = Some(to.max(s.t0 + s.width));
            }
        }
        s.sane()
    }

    /// The range ends back to "whole axis" when they lie on (or beyond) the axis ends.
    pub fn fit_range(mut self, axes: &Axes) -> Self {
        let (x0, x1) = axes.x_range();
        let tiny = (x1 - x0).abs() * 1e-6;
        if self.from.is_some_and(|v| v <= x0 + tiny) {
            self.from = None;
        }
        if self.to.is_some_and(|v| v >= x1 - tiny) {
            self.to = None;
        }
        self
    }

    /// The same signal in another form, keeping where it starts, how wide, high and how often it repeats.
    pub fn with_form(&self, form: Form) -> Self {
        let mut s = Self { form, ..*self };
        let span = self.period.unwrap_or(2.0 * self.width.max(1e-6));
        match form {
            Form::Sine | Form::Saw => {
                s.period = Some(self.period.unwrap_or(span));
                s.width = s.period.unwrap_or(span);
            }
            Form::Step
            | Form::Ramp
            | Form::Line
            | Form::Exp
            | Form::Equation
            | Form::Discrete
            | Form::Sampled => s.period = None,
            Form::Dirac | Form::Rect | Form::Triangle => {
                if self.form.periodic() {
                    // From a sine or sawtooth: a pulse train with the same period, half of it high.
                    s.width = span / 2.0;
                    if form == Form::Triangle {
                        s.width = span;
                    }
                }
            }
        }
        if form != self.form && s.period.is_some() {
            s.from = None;
            s.to = None;
        }
        s.sane()
    }

    /// An explicit endpoint marks a user-selected excerpt. Re-enable repetition
    /// to fill both ends again without changing the existing period.
    pub fn fills_axis(&self) -> bool {
        self.period.is_some() && self.from.is_none() && self.to.is_none()
    }

    /// Periodic on or off; on: twice the width as period (a square wave of half duty), over the whole axis.
    pub fn with_repeat(&self, on: bool, step: f64) -> Self {
        let mut s = *self;
        if self.form.periodic() {
            s.from = (!on).then_some(self.t0);
            s.to = (!on).then_some(self.t0 + self.period.unwrap_or(step));
            return s;
        }
        if !self.form.repeats() {
            return s;
        }
        if on {
            let w = if self.form == Form::Dirac {
                0.0
            } else {
                self.width
            };
            s.period.get_or_insert((2.0 * w).max(w + step.max(1e-6)));
            s.from = None;
            s.to = None;
        } else {
            s.period = None;
        }
        s.sane()
    }

    /// Restore the full axis or keep one complete cycle in view, including a cosine's leading quarter.
    pub fn repeat_on_axis(&self, on: bool, axes: &Axes) -> Self {
        let mut s = self.with_repeat(on, axes.step_x());
        if s.form.periodic() && !on {
            let (lo, hi) = axes.x_range();
            let span = s.period.unwrap_or(1.0).min(hi - lo);
            let start = self.anchor(lo, hi).clamp(lo, (hi - span).max(lo));
            s.from = Some(start);
            s.to = Some(start + span);
        }
        s
    }

    /// Change T keeping phase at the pinned time. With no pin, a dragged T moves just
    /// one cycle relative to its predecessor, even far from the first cycle.
    pub fn pin_period(&self, mut next: Self, anchor: Option<f64>) -> Self {
        if let (Some(old), Some(new), Some(a)) = (self.period, next.period, anchor) {
            next.t0 = a + (self.t0 - a) * new / old;
        }
        next
    }

    pub fn drag_period(&self, grip: f64, delta: f64, unit: f64, anchor: Option<f64>) -> Self {
        let Some(t) = self.period else {
            return *self;
        };
        let a = anchor.unwrap_or(grip - t);
        let cycles = (grip - a) / t;
        if anchor.is_some() && cycles.abs() < 0.1 {
            // The phase crossing itself is fixed. Moving its handle changes the distance to the next one.
            return self.pin_period(self.drag_period(grip, delta, unit, None), anchor);
        }
        let min = match self.form {
            Form::Rect => self.width + unit,
            Form::Triangle if self.width != t => self.width,
            _ => unit,
        };
        let snap = unit / cycles.abs().max(1.);
        let new = ((t + delta / cycles) / snap).round() * snap;
        let Some(next) = self.with_period(new.max(min)) else {
            return *self;
        };
        self.pin_period(next, Some(a))
    }

    /// An explicit period should always result in a visible repetition, even for a short drawn pulse.
    pub fn with_period(&self, t: f64) -> Option<Self> {
        if !(self.form.repeats() || self.form.periodic())
            || !(1e-6..=1e9).contains(&t)
            || (self.form == Form::Rect && t <= self.width)
        {
            return None;
        }
        let mut s = *self;
        if s.form == Form::Triangle && s.period == Some(s.width) {
            s.width = t;
        }
        if s.form == Form::Triangle && t < s.width {
            return None;
        }
        s.period = Some(t);
        s.from = None;
        s.to = None;
        Some(s.sane())
    }

    /// Clean mathematical formula for display (e.g. `2·sin(π·t)`, `rect((t − 1)/2)`).
    pub fn formula(&self, var: &str) -> String {
        let v = if var.is_empty() { "t" } else { var };
        // Over an angle the numbers are multiples of π.
        let angle = matches!(v, "ωt" | "Ω");
        let num = |x: f64| -> String {
            let twelfths = x * 12.0 / std::f64::consts::PI;
            if angle && twelfths.abs() > 0.5 && (twelfths - twelfths.round()).abs() < 1e-6 {
                return crate::diagram::format_pi(x, 1.0).replace('-', "−");
            }
            // The middle of a pulse lies halfway between two steps of its edges: 0.625, not 0.62.
            let eighths = (x * 8.0 - (x * 8.0).round()).abs() < 1e-6;
            let s = if eighths {
                format!("{x:.3}")
            } else {
                format!("{x:.2}")
            };
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s == "-0" {
                "0".into()
            } else {
                s.into()
            }
        };
        let shifted = |t0: f64| -> String {
            if t0.abs() < 1e-4 {
                v.to_owned()
            } else if t0 > 0.0 {
                format!("({v} − {})", num(t0))
            } else {
                format!("({v} + {})", num(-t0))
            }
        };
        let with_amp_base = |body: String, amp: f64, base: f64| -> String {
            let term = if (amp - 1.0).abs() < 1e-4 {
                body
            } else if (amp + 1.0).abs() < 1e-4 {
                format!("−{body}")
            } else {
                format!("{}·{body}", num(amp))
            };
            if base.abs() < 1e-4 {
                term
            } else if term.starts_with('−') {
                format!("{} − {}", num(base), &term['−'.len_utf8()..])
            } else {
                format!("{} + {term}", num(base))
            }
        };
        // A repeated pulse says how often: without it a train read like a single pulse.
        let repeated = |text: String| match self.period {
            Some(p) => format!("{text},  T = {}", num(p)),
            None => text,
        };
        match self.form {
            Form::Sine => {
                let p = self.period.unwrap_or(2.0).max(1e-6);
                // Detect cosine alignment: sin(2π(t - t0)/T) = ±cos(2π(t)/T) when t0 ≈ ±T/4 (mod T).
                let rem = (self.t0 / p).rem_euclid(1.0);
                let (fn_name, amp, shift) = if (rem - 0.75).abs() < 1e-7 {
                    ("cos", self.height, 0.0)
                } else if (rem - 0.25).abs() < 1e-7 {
                    ("cos", -self.height, 0.0)
                } else if (rem - 0.5).abs() < 1e-7 {
                    ("sin", -self.height, 0.0)
                } else if !(1e-7..=1.0 - 1e-7).contains(&rem) {
                    ("sin", self.height, 0.0)
                } else {
                    ("sin", self.height, self.t0)
                };
                let arg_t = shifted(shift);
                let two_over_p = 2.0 / p;
                let omega = std::f64::consts::PI * two_over_p;
                let arg = if omega > 0.9 && (omega - omega.round()).abs() < 1e-5 {
                    // A whole number of periods in 2π: sin(x), cos(3x − π/2).
                    let factor = match omega.round() as i64 {
                        1 => String::new(),
                        n if v == "ωt" => format!("{n}·"),
                        n => n.to_string(),
                    };
                    let phase = (-omega.round() * shift + std::f64::consts::PI)
                        .rem_euclid(std::f64::consts::TAU)
                        - std::f64::consts::PI;
                    let twelfths = phase * 12.0 / std::f64::consts::PI;
                    let size = if (twelfths - twelfths.round()).abs() < 1e-6 {
                        crate::diagram::format_pi(phase.abs(), 1.0)
                    } else {
                        num(phase.abs())
                    };
                    match phase {
                        p if p.abs() < 1e-4 => format!("{factor}{v}"),
                        p if p < 0.0 => format!("{factor}{v} − {size}"),
                        _ => format!("{factor}{v} + {size}"),
                    }
                } else if (two_over_p - 1.0).abs() < 1e-3 {
                    format!("π·{arg_t}")
                } else if (two_over_p - two_over_p.round()).abs() < 1e-3
                    && two_over_p.round() >= 2.0
                {
                    format!("{}π·{arg_t}", two_over_p.round() as i64)
                } else if (p - p.round()).abs() < 1e-3 && p.round() >= 2.0 {
                    format!("2π·{arg_t}/{}", p.round() as i64)
                } else {
                    format!("2π·{arg_t}/{}", num(p))
                };
                with_amp_base(format!("{fn_name}({arg})"), amp, self.base)
            }
            Form::Rect => {
                let mid = self.t0 + self.width / 2.0;
                let inner = if (self.width - 1.0).abs() < 1e-4 {
                    if mid.abs() < 1e-4 {
                        v.to_owned()
                    } else if mid > 0.0 {
                        format!("{v} − {}", num(mid))
                    } else {
                        format!("{v} + {}", num(-mid))
                    }
                } else {
                    format!("{}/{}", shifted(mid), num(self.width))
                };
                repeated(with_amp_base(
                    format!("rect({inner})"),
                    self.height,
                    self.base,
                ))
            }
            Form::Triangle => {
                let mid = self.t0 + self.width / 2.0;
                let half = self.width / 2.0;
                let inner = if (half - 1.0).abs() < 1e-4 {
                    if mid.abs() < 1e-4 {
                        v.to_owned()
                    } else if mid > 0.0 {
                        format!("{v} − {}", num(mid))
                    } else {
                        format!("{v} + {}", num(-mid))
                    }
                } else {
                    format!("{}/{}", shifted(mid), num(half))
                };
                repeated(with_amp_base(
                    format!("tri({inner})"),
                    self.height,
                    self.base,
                ))
            }
            Form::Dirac => {
                let inner = if self.t0.abs() < 1e-4 {
                    v.to_owned()
                } else if self.t0 > 0.0 {
                    format!("{v} − {}", num(self.t0))
                } else {
                    format!("{v} + {}", num(-self.t0))
                };
                repeated(with_amp_base(format!("δ({inner})"), self.height, self.base))
            }
            Form::Step => {
                let inner = if self.t0.abs() < 1e-4 {
                    v.to_owned()
                } else if self.t0 > 0.0 {
                    format!("{v} − {}", num(self.t0))
                } else {
                    format!("{v} + {}", num(-self.t0))
                };
                with_amp_base(format!("ε({inner})"), self.height, self.base)
            }
            Form::Ramp => {
                let slope = self.height / self.width.max(1e-6);
                let inner = if self.t0.abs() < 1e-4 {
                    v.to_owned()
                } else if self.t0 > 0.0 {
                    format!("{v} − {}", num(self.t0))
                } else {
                    format!("{v} + {}", num(-self.t0))
                };
                with_amp_base(format!("ramp({inner})"), slope, self.base)
            }
            Form::Line => {
                let slope = self.height / self.width.max(1e-6);
                let intercept = self.base - slope * self.t0;
                let signed = |x: f64| -> String {
                    if x < -1e-4 {
                        format!("−{}", num(-x))
                    } else {
                        num(x.abs())
                    }
                };
                if slope.abs() < 1e-4 {
                    signed(self.base)
                } else {
                    let term = if (slope - 1.0).abs() < 1e-4 {
                        v.to_owned()
                    } else if (slope + 1.0).abs() < 1e-4 {
                        format!("−{v}")
                    } else {
                        format!("{}·{v}", signed(slope))
                    };
                    if intercept.abs() < 1e-4 {
                        term
                    } else if intercept > 0.0 {
                        format!("{term} + {}", num(intercept))
                    } else {
                        format!("{term} − {}", num(-intercept))
                    }
                }
            }
            Form::Exp => {
                let arg = if (self.width - 1.0).abs() < 1e-4 {
                    format!("−{}", shifted(self.t0))
                } else {
                    format!("−{}/{}", shifted(self.t0), num(self.width))
                };
                // Switched on at its start; before that there is nothing.
                let on = shifted(self.t0);
                let on = if on.starts_with('(') {
                    on
                } else {
                    format!("({on})")
                };
                with_amp_base(format!("e^({arg})·ε{on}"), self.height, self.base)
            }
            Form::Saw => {
                let p = self.period.unwrap_or(2.0);
                with_amp_base(format!("saw({v}, T={})", num(p)), self.height, self.base)
            }
            Form::Equation => "f(x)".into(),
            Form::Discrete => "h[k]".into(),
            Form::Sampled => "|X(f)|".into(),
        }
    }

    /// Expression-parser-compatible version of [`Self::formula`] so clicking a signal's formula
    /// opens the live equation editor pre-filled with an identical curve.
    pub fn editable_expr(&self, var: &str) -> Option<String> {
        let v = match var {
            "t" | "x" | "f" | "k" => var,
            _ => "t",
        };
        let n = |x: f64| -> String {
            let s = format!("{x:.4}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s == "-0" {
                "0".into()
            } else {
                s.into()
            }
        };
        let shift = |t0: f64| -> String {
            if t0.abs() < 1e-4 {
                v.to_owned()
            } else if t0 > 0.0 {
                format!("({v}-{})", n(t0))
            } else {
                format!("({v}+{})", n(-t0))
            }
        };
        let body = match self.form {
            Form::Sine => {
                let p = self.period.unwrap_or(2.0).max(1e-6);
                let rem = (self.t0 / p).rem_euclid(1.0);
                let (fn_name, amp, sh) = if (rem - 0.75).abs() < 1e-7 {
                    ("cos", self.height, 0.0)
                } else if (rem - 0.25).abs() < 1e-7 {
                    ("cos", -self.height, 0.0)
                } else if (rem - 0.5).abs() < 1e-7 {
                    ("sin", -self.height, 0.0)
                } else if !(1e-7..=1.0 - 1e-7).contains(&rem) {
                    ("sin", self.height, 0.0)
                } else {
                    ("sin", self.height, self.t0)
                };
                let arg_t = shift(sh);
                let two_over_p = 2.0 / p;
                let omega = std::f64::consts::PI * two_over_p;
                let arg = if omega > 0.9 && (omega - omega.round()).abs() < 1e-5 {
                    match omega.round() as i64 {
                        1 => arg_t,
                        n => format!("{n}*{arg_t}"),
                    }
                } else if (two_over_p - 1.0).abs() < 1e-3 {
                    format!("pi*{arg_t}")
                } else if (two_over_p - two_over_p.round()).abs() < 1e-3
                    && two_over_p.round() >= 2.0
                {
                    format!("{}*pi*{arg_t}", two_over_p.round() as i64)
                } else {
                    format!("2*pi*{arg_t}/{}", n(p))
                };
                return Some(format_amp_base(format!("{fn_name}({arg})"), amp, self.base));
            }
            Form::Rect | Form::Triangle => {
                let mid = self.t0 + self.width / 2.0;
                let (name, unit) = match self.form {
                    Form::Rect => ("rect", self.width),
                    _ => ("tri", self.width / 2.0),
                };
                let inner = if (unit - 1.0).abs() < 1e-4 {
                    shift(mid).trim_matches(['(', ')']).to_owned()
                } else {
                    format!("{}/{}", shift(mid), n(unit))
                };
                let text = format_amp_base(format!("{name}({inner})"), self.height, self.base);
                return Some(match self.period {
                    Some(p) => format!("{text}, T = {}", n(p)),
                    None => text,
                });
            }
            Form::Step => format!("step({})", shift(self.t0)),
            Form::Ramp => {
                let slope = self.height / self.width.max(1e-6);
                return Some(format_amp_base(
                    format!("ramp({})", shift(self.t0)),
                    slope,
                    self.base,
                ));
            }
            Form::Line => {
                let slope = self.height / self.width.max(1e-6);
                let intercept = self.base - slope * self.t0;
                if slope.abs() < 1e-4 {
                    return Some(n(self.base));
                }
                let term = if (slope - 1.0).abs() < 1e-4 {
                    v.to_owned()
                } else if (slope + 1.0).abs() < 1e-4 {
                    format!("-{v}")
                } else {
                    format!("{}*{v}", n(slope))
                };
                return Some(if intercept.abs() < 1e-4 {
                    term
                } else if intercept > 0.0 {
                    format!("{term}+{}", n(intercept))
                } else {
                    format!("{term}-{}", n(-intercept))
                });
            }
            Form::Exp => {
                let sh = shift(self.t0);
                format!("step({sh})*exp(-{sh}/{})", n(self.width))
            }
            _ => return None,
        };
        Some(format_amp_base(body, self.height, self.base))
    }

    /// Interval shared by shading and the integral label, also after trimming a curve.
    pub fn visible_span(&self, axes: &Axes, span: Option<(f64, f64)>) -> (f64, f64) {
        let (x0, x1) = axes.x_range();
        let (lo, hi) = self.range(axes);
        let (a, b) = span.unwrap_or((x0, x1));
        (lo.max(x0).max(a.min(b)), hi.min(x1).min(a.max(b)))
    }

    /// Numerical signed integral `∫ y(t) dt` over `span` (or the visible range on `axes`).
    pub fn integral_area(
        &self,
        axes: &Axes,
        shape: Option<&Shape>,
        span: Option<(f64, f64)>,
    ) -> Option<f64> {
        let (lo, hi) = self.visible_span(axes, span);
        if hi <= lo {
            return None;
        }
        match self.form {
            // The sampling density of the displayed polyline must not change the integral.
            Form::Sine => {
                let omega = TAU / self.period.unwrap_or(1.);
                let phase = |t: f64| omega * (t - self.t0);
                Some(
                    self.base * (hi - lo)
                        + self.height * (phase(lo).cos() - phase(hi).cos()) / omega,
                )
            }
            Form::Dirac => {
                let n = self
                    .starts(lo, hi)
                    .into_iter()
                    .filter(|t| *t >= lo - 1e-9 && *t <= hi + 1e-9)
                    .count();
                Some(n as f64 * self.height)
            }
            Form::Discrete => {
                let stems = shape.map(discrete_stems).unwrap_or_default();
                let sum: f64 = stems
                    .into_iter()
                    .filter(|[k, _]| *k + self.t0 >= lo - 1e-9 && *k + self.t0 <= hi + 1e-9)
                    .map(|[_, y]| y + self.base)
                    .sum();
                Some(sum)
            }
            Form::Sampled => {
                let pts = shape.map(sampled_points).unwrap_or_default();
                let mut area = 0.0;
                for w in pts.windows(2) {
                    let (a, b) = (w[0][0] + self.t0, w[1][0] + self.t0);
                    if b <= lo || a >= hi || b <= a {
                        continue;
                    }
                    let (ya, yb) = (w[0][1] + self.base, w[1][1] + self.base);
                    let cl = a.max(lo);
                    let cr = b.min(hi);
                    let yl = ya + (yb - ya) * ((cl - a) / (b - a));
                    let yr = ya + (yb - ya) * ((cr - a) / (b - a));
                    area += 0.5 * (yl + yr) * (cr - cl);
                }
                Some(area)
            }
            Form::Equation => {
                let expr = shape
                    .and_then(equation)
                    .and_then(crate::plot_expression::Expression::parse)?;
                // Gauss points: the digits shown are right for smooth curves, and a jump (rect, step) costs at most a
                // tiny part of one interval. Twice, so that a pole (1/t) is noticed: its sum never settles.
                let sum = |steps: usize| {
                    let dt = (hi - lo) / steps as f64;
                    let gauss = dt / 2. / 3f64.sqrt();
                    let (mut sum, mut size) = (0.0, 0.0);
                    for i in 0..steps {
                        let at = lo + i as f64 * dt - self.t0;
                        let (a, b) = (
                            self.base + expr.value(at + dt / 2. - gauss),
                            self.base + expr.value(at + dt / 2. + gauss),
                        );
                        if !(a + b + expr.value(at)).is_finite() {
                            return None;
                        }
                        sum += 0.5 * (a + b) * dt;
                        size += 0.5 * (a.abs() + b.abs()) * dt;
                    }
                    (sum + expr.value(hi - self.t0))
                        .is_finite()
                        .then_some((sum, size))
                };
                let ((rough, _), (fine, size)) = (sum(700)?, sum(1024)?);
                ((fine - rough).abs() <= 0.02 * size + 1e-9).then_some(fine)
            }
            _ => {
                let verts = self.vertices(lo, hi);
                let mut area = 0.0;
                for w in verts.windows(2) {
                    area += 0.5 * (w[0][1] + w[1][1]) * (w[1][0] - w[0][0]);
                }
                Some(area)
            }
        }
    }

    /// Name and value shown while a handle is dragged ("T", 2.0). Names are German and go through the language
    /// tables.
    pub fn readout(&self, role: Role) -> Vec<(&'static str, f64)> {
        match role {
            Role::Shift => {
                let mut v = vec![("t₀", self.t0)];
                if self.base != 0.0 || self.form == Form::Sine {
                    v.push(("Versatz", self.base));
                }
                v
            }
            Role::Height => match self.form {
                Form::Dirac => vec![("Gewicht", self.height)],
                Form::Ramp => vec![("Steigung", self.height / self.width)],
                Form::Line if self.height.abs() < 1e-9 => vec![("y", self.base)],
                Form::Line => vec![("Steigung", self.height / self.width)],
                _ => vec![("A", self.height)],
            },
            Role::Width => match self.form {
                Form::Exp => vec![("τ", self.width)],
                _ => vec![("Breite", self.width)],
            },
            Role::Period | Role::Repeat => vec![("T", self.period.unwrap_or(0.0))],
            Role::Stem(_) => Vec::new(),
            Role::Start => vec![("von", self.from.unwrap_or(f64::NAN))],
            Role::End => vec![("bis", self.to.unwrap_or(f64::NAN))],
        }
    }
}

/// What dragging a handle changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// The line itself: moves in time and up or down.
    Shift,
    /// Height, weight or amplitude (for a ramp its slope).
    Height,
    /// Pulse width, triangle base, time constant.
    Width,
    /// Length of one period.
    Period,
    /// Makes a single pulse periodic.
    Repeat,
    /// The tip of one impulse of several (its index).
    Stem(u16),
    /// Where the drawn range starts or ends.
    Start,
    End,
}

impl Role {
    /// Moves only sideways (the value is read on the time axis).
    pub fn sideways(self) -> bool {
        matches!(
            self,
            Self::Width | Self::Period | Self::Repeat | Self::Start | Self::End
        )
    }
}

/// A handle: what it does, where it sits on the axes and on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    pub role: Role,
    pub at: Point,
    pub point: Point,
}

/// The axes of an x/y chart: from axis values to page points and back. Not for x/y/z charts and logarithmic value
/// axes. A logarithmic x axis (Bode, 2026-12-17) is linear in its exponents, so signals on it are stored in decades.
#[derive(Clone, Debug, PartialEq)]
pub struct Axes {
    geo: Geo,
    plot: Plot,
}

impl Axes {
    pub fn of(d: &Diagram) -> Option<Self> {
        Self::from_geo(Geo::from_element(d))
    }

    pub fn from_geo(geo: Geo) -> Option<Self> {
        let s = &geo.spec;
        if s.kind != 0 || s.y_log || s.x.max <= s.x.min || s.y.max <= s.y.min {
            return None;
        }
        let plot = diagram::frame_of(&geo)?;
        Some(Self { geo, plot })
    }

    /// The chart's id.
    pub fn id(&self) -> &str {
        &self.geo.id
    }

    pub fn geo(&self) -> &Geo {
        &self.geo
    }

    pub fn x_range(&self) -> (f64, f64) {
        (self.geo.spec.x.min, self.geo.spec.x.max)
    }

    pub fn y_range(&self) -> (f64, f64) {
        (self.geo.spec.y.min, self.geo.spec.y.max)
    }

    pub fn step_x(&self) -> f64 {
        let s = self.geo.spec.x.step;
        if s > 0.0 && s.is_finite() {
            s
        } else {
            1.0
        }
    }

    pub fn step_y(&self) -> f64 {
        let s = self.geo.spec.y.step;
        if s > 0.0 && s.is_finite() {
            s
        } else {
            1.0
        }
    }

    /// Page points per axis unit, (x, y).
    pub fn scale(&self) -> Point {
        let (x0, x1) = self.x_range();
        let (y0, y1) = self.y_range();
        [self.plot.pw / (x1 - x0), self.plot.ph / (y1 - y0)]
    }

    /// Axis values → page point.
    pub fn page(&self, [t, v]: Point) -> Point {
        let [sx, sy] = self.scale();
        let (x0, _) = self.x_range();
        let (y0, _) = self.y_range();
        let x = self.plot.px + (t - x0) * sx;
        let y = self.plot.py + self.plot.ph - (v - y0) * sy;
        let (x, y) = self.geo.to_world(x, y);
        [x, y]
    }

    /// Page point → axis values.
    pub fn axis(&self, [x, y]: Point) -> Point {
        let (x, y) = self.geo.to_local(x, y);
        let [sx, sy] = self.scale();
        let (x0, _) = self.x_range();
        let (y0, _) = self.y_range();
        [
            x0 + (x - self.plot.px) / sx,
            y0 + (self.plot.py + self.plot.ph - y) / sy,
        ]
    }

    /// Where the axes cross, in axis units: at zero (clamped into the ranges), for a Bode frame at the lower left.
    pub fn origin(&self) -> Point {
        let (x0, x1) = self.x_range();
        let (y0, y1) = self.y_range();
        if self.geo.spec.bode != 0 {
            [x0, y0]
        } else {
            [0f64.clamp(x0, x1), 0f64.clamp(y0, y1)]
        }
    }

    /// Only visible axis lines count as the chart. Empty plot space is paper.
    pub fn axis_hit(&self, p: Point, reach: f64) -> bool {
        let (x0, x1) = self.x_range();
        let (y0, y1) = self.y_range();
        let [u, v] = self.origin();
        let [sx, sy] = self.scale();
        let ext = diagram::eff_size(self.geo()) * 0.8;
        let hit = |a, b| {
            let [x, y] = self.page(a);
            let [xx, yy] = self.page(b);
            crate::geom::seg_dist(p[0], p[1], x, y, xx, yy) <= reach
        };
        hit([x0, v], [x1 + ext / sx, v]) || hit([u, y0], [u, y1 + ext / sy])
    }

    /// Whether a page point lies in the plot area, with `pad` page points of room around it.
    pub fn contains(&self, [x, y]: Point, pad: f64) -> bool {
        let (x, y) = self.geo.to_local(x, y);
        let p = &self.plot;
        x >= p.px - pad && x <= p.px + p.pw + pad && y >= p.py - pad && y <= p.py + p.ph + pad
    }

    /// Snapping steps (x, y) in axis units: the axis step divided by 1, 2, 4 or 10, the finest that still is at
    /// least `min_px` screen points apart at this zoom.
    pub fn unit(&self, zoom: f64, min_px: f64) -> Point {
        let [sx, sy] = self.scale();
        let pick = |step: f64, scale: f64| {
            [10.0, 4.0, 2.0, 1.0]
                .into_iter()
                .map(|n| step / n)
                .find(|u| u * scale * zoom.max(0.01) >= min_px)
                .unwrap_or(step)
        };
        [pick(self.step_x(), sx), pick(self.step_y(), sy)]
    }
}

/// The x/y chart a signal shape lies in: the topmost whose plot area holds the middle of the shape.
pub fn axes_for(elements: &[Element], shape: &Shape) -> Option<Axes> {
    let b = crate::geom::element_bounds(&Element::Shape(shape.clone()))?;
    let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
    elements.iter().rev().find_map(|e| match e {
        Element::Diagram(d) => Axes::of(d).filter(|a| a.contains(middle, 6.0)),
        _ => None,
    })
}

fn store_points(shape: &mut Shape, points: Vec<f64>, breaks: Vec<usize>) {
    if points.iter().all(|v| v.is_finite()) {
        shape.p = points;
        if breaks.is_empty() {
            shape.extra.remove("breaks");
        } else {
            shape.extra.insert("breaks".into(), json!(breaks));
        }
    }
}

pub fn equation(shape: &Shape) -> Option<&str> {
    shape.extra.get("expr")?.as_str()
}

/// Keep an explicit time-domain name even when a constant becomes a line
/// and loses its expression. Editing just the right hand side keeps the name.
pub fn remember_name(shape: &mut Shape, input: &str) {
    let Some((lhs, _)) = input.split_once('=') else {
        return;
    };
    let name: String = lhs.chars().filter(|c| !c.is_whitespace()).collect();
    let call = name.strip_suffix("(t)").or(name.strip_suffix("[k]"));
    if let Some(letter) = call.filter(|ch| {
        matches!(
            *ch,
            "P" | "p" | "J" | "j" | "Y" | "y" | "u" | "U" | "h" | "H"
        )
    }) {
        shape.extra.insert("formulaName".into(), letter.into());
    } else {
        shape.extra.remove("formulaName");
    }
}

/// Calls a curve `name` in its formula (`None`: as usual).
pub fn set_name(shape: &mut Shape, name: Option<&str>) {
    match name {
        Some(name) => shape.extra.insert("formulaName".into(), name.into()),
        None => shape.extra.remove("formulaName"),
    };
}

pub fn formula_name(shape: &Shape) -> Option<&str> {
    shape
        .extra
        .get("formulaName")?
        .as_str()
        .filter(|s| *s == "φ" || s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic())
}

/// No imaginary connecting lines between impulses or disjoint visible branches.
pub fn distance(shape: &Shape, [x, y]: Point) -> f64 {
    let dist = |points: &[Point]| {
        points
            .windows(2)
            .map(|w| crate::geom::seg_dist(x, y, w[0][0], w[0][1], w[1][0], w[1][1]))
            .fold(f64::INFINITY, f64::min)
    };
    let points = shape.p.as_chunks::<2>().0;
    if matches!(
        shape
            .extra
            .get(KEY)
            .and_then(|v| v.get("f"))
            .and_then(Value::as_str),
        Some("dirac" | "discrete")
    ) {
        return points
            .as_chunks::<3>()
            .0
            .iter()
            .map(|triplet| dist(triplet))
            .fold(f64::INFINITY, f64::min);
    }
    let Some(breaks) = shape.extra.get("breaks").and_then(Value::as_array) else {
        return dist(points);
    };
    let mut start = 0;
    let mut best = f64::INFINITY;
    for end in breaks
        .iter()
        .filter_map(Value::as_u64)
        .map(|n| n as usize)
        .chain([points.len()])
    {
        if end > start && end <= points.len() {
            best = best.min(dist(&points[start..end]));
            start = end;
        }
    }
    best
}

/// What the pixel eraser took from a signal, made part of its model (user principle 2026-12-19, "always what the user
/// means"): erasing an end shortens the signal's range, erasing a stretch in the middle splits it into two signals,
/// erased impulses of a comb or stems of a sequence are gone. Before, the cut was only drawn: the range stayed, the
/// spectrum and the formula box still saw the whole signal, and a drag redrew it whole.
///
/// Returns the signals that replace `shape` (the first keeps its id, the others get `new_id()`), an empty list when
/// nothing is left, or `None` when the cut stays as it is drawn: nothing of the time range was lost (only an
/// upright edge or an arrow head), or the curve does not run along t (a phasor, a Nyquist curve).
pub fn settle_cut(
    shape: &Shape,
    axes: &Axes,
    mut new_id: impl FnMut() -> String,
) -> Option<Vec<Shape>> {
    let sig = Signal::of(shape)?;
    let cuts = crate::geom::cuts_of(shape);
    if cuts.is_empty() {
        return None;
    }
    let paths = crate::geom::base_paths(shape);
    let visible = visible_by_path(&paths, &cuts);
    let length = |path: &[Point]| -> f64 {
        path.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    };
    let t = |p: &Point| axes.axis(*p)[0];
    let piece = |from: Option<f64>, to: Option<f64>, id: String| {
        let mut out = shape.clone();
        out.id = id;
        out.extra.remove(crate::geom::CUT_KEY);
        Signal { from, to, ..sig }.sane().apply(&mut out, axes);
        out
    };
    // How much of a path is still there (0..1).
    let kept = |i: usize| -> f64 {
        let whole = length(&paths[i]);
        if whole < 1e-9 {
            return if visible[i].is_empty() { 0.0 } else { 1.0 };
        }
        visible[i].iter().map(|v| length(v)).sum::<f64>() / whole
    };
    match sig.form {
        Form::Discrete => {
            // Stem i is path 2i (its head ring 2i+1); the stems drawn are those inside the x range, in order.
            let (left, right) = axes.x_range();
            let stems = discrete_stems(shape);
            let drawn: Vec<usize> = (0..stems.len())
                .filter(|&k| (left..=right).contains(&(stems[k][0] + sig.t0)))
                .collect();
            let gone: Vec<usize> = drawn
                .iter()
                .enumerate()
                .filter(|(m, _)| {
                    let stem = 2 * m;
                    stem < paths.len() && {
                        let ring = (stem + 1).min(paths.len() - 1);
                        let solid = length(&paths[stem]) > 1e-6;
                        (if solid { kept(stem) } else { kept(ring) }) < 0.5
                    }
                })
                .map(|(_, &k)| k)
                .collect();
            if gone.is_empty() {
                return None;
            }
            let left_over: Vec<Point> = (0..stems.len())
                .filter(|k| !gone.contains(k))
                .map(|k| stems[k])
                .collect();
            if left_over.is_empty() {
                return Some(Vec::new());
            }
            let mut out = shape.clone();
            out.extra.remove(crate::geom::CUT_KEY);
            out.extra.insert(
                "stems".into(),
                Value::Array(left_over.iter().map(|p| json!([p[0], p[1]])).collect()),
            );
            sig.apply(&mut out, axes);
            Some(vec![out])
        }
        Form::Dirac => {
            // Impulse i is path 2i (its head 2i+1); one counts as erased when most of its shaft is gone.
            let shafts: Vec<(f64, bool)> = (0..paths.len())
                .step_by(2)
                .filter_map(|i| Some((t(paths[i].first()?), kept(i) >= 0.5)))
                .collect();
            if shafts.iter().all(|s| s.1) {
                return None;
            }
            let Some(period) = sig.period.filter(|_| shafts.len() > 1) else {
                return Some(Vec::new());
            };
            let mut out = Vec::new();
            let mut run: Option<(usize, usize)> = None;
            for (i, &(_, keep)) in shafts.iter().enumerate() {
                match (keep, run) {
                    (true, None) => run = Some((i, i)),
                    (true, Some((a, _))) => run = Some((a, i)),
                    (false, Some(r)) => {
                        out.push(r);
                        run = None;
                    }
                    (false, None) => {}
                }
            }
            out.extend(run);
            let last = shafts.len() - 1;
            Some(
                out.into_iter()
                    .enumerate()
                    .map(|(k, (a, b))| {
                        let from = if a == 0 {
                            sig.from
                        } else {
                            Some(shafts[a].0 - period / 2.0)
                        };
                        let to = if b == last {
                            sig.to
                        } else {
                            Some(shafts[b].0 + period / 2.0)
                        };
                        let id = if k == 0 { shape.id.clone() } else { new_id() };
                        piece(from, to, id)
                    })
                    .collect(),
            )
        }
        _ => {
            // A curve that does not run along t (phasor, Nyquist) keeps the cut as drawn.
            if arrow_at(shape) != ArrowAt::None
                || (sig.form == Form::Sampled
                    && sampled_points(shape).windows(2).any(|w| w[1][0] < w[0][0]))
            {
                return None;
            }
            let branches = if self::paths(shape).is_some() {
                shape_branches(shape).len().min(paths.len())
            } else {
                paths.len()
            };
            let eps = 1.5 / axes.scale()[0].max(1e-9);
            // The stretches of t that were erased: per branch, what its visible parts no longer cover.
            let mut lost: Vec<(f64, f64)> = Vec::new();
            for i in 0..branches {
                let span = |ps: &[Point]| {
                    ps.iter()
                        .map(t)
                        .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
                };
                let (lo, hi) = span(&paths[i]);
                let mut seen: Vec<(f64, f64)> = visible[i].iter().map(|v| span(v)).collect();
                seen.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut at = lo;
                for (a, b) in seen {
                    if a > at + eps {
                        lost.push((at, a));
                    }
                    at = at.max(b);
                }
                if hi > at + eps {
                    lost.push((at, hi));
                }
            }
            if lost.is_empty() {
                return None;
            }
            lost.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (lo, hi) = sig.range(axes);
            let (x0, x1) = axes.x_range();
            let (lo, hi) = (lo.max(x0), hi.min(x1));
            let mut parts = Vec::new();
            let mut at = lo;
            for (a, b) in lost {
                if a > at + eps {
                    parts.push((at, a.min(hi)));
                }
                at = at.max(b);
            }
            if hi > at + eps {
                parts.push((at, hi));
            }
            let id = |k: usize, new_id: &mut dyn FnMut() -> String| {
                if k == 0 {
                    shape.id.clone()
                } else {
                    new_id()
                }
            };
            Some(
                parts
                    .into_iter()
                    .enumerate()
                    .map(|(k, (a, b))| {
                        let from = if (a - lo).abs() <= eps {
                            sig.from
                        } else {
                            Some(a)
                        };
                        let to = if (b - hi).abs() <= eps {
                            sig.to
                        } else {
                            Some(b)
                        };
                        piece(from, to, id(k, &mut new_id))
                    })
                    .collect(),
            )
        }
    }
}

/// The parts of each path the cuts (fractions of the length of all paths together) leave.
fn visible_by_path(paths: &[Vec<Point>], cuts: &[(f64, f64)]) -> Vec<Vec<Vec<Point>>> {
    let lengths: Vec<f64> = paths
        .iter()
        .map(|p| {
            p.windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum()
        })
        .collect();
    let total: f64 = lengths.iter().sum();
    let mut start = 0.0;
    paths
        .iter()
        .zip(&lengths)
        .map(|(path, &len)| {
            let local: Vec<(f64, f64)> = if total > 0.0 && len > 0.0 {
                cuts.iter()
                    .map(|&(a, b)| {
                        (
                            ((a * total - start) / len).clamp(0.0, 1.0),
                            ((b * total - start) / len).clamp(0.0, 1.0),
                        )
                    })
                    .filter(|(a, b)| b > a)
                    .collect()
            } else {
                Vec::new()
            };
            start += len;
            if local.is_empty() {
                vec![path.clone()]
            } else {
                crate::geom::cut_paths(std::slice::from_ref(path), &local)
                    .into_iter()
                    .filter(|p| p.len() > 1)
                    .collect()
            }
        })
        .collect()
}

/// A signal shape on relabeled axes (`signal_domain::relabel_axis`): its numbers are multiplied by `fx` along t and
/// `fy` upward, so what is drawn stays where it is on `axes` (the relabeled ones). A typed formula keeps its formula
/// and is drawn anew. Returns `false` for a shape that is no signal.
pub fn relabel(shape: &mut Shape, axes: &Axes, fx: f64, fy: f64) -> bool {
    let Some(sig) = Signal::of(shape) else {
        return false;
    };
    let scale = |shape: &mut Shape, key: &str, f: f64| {
        if let Some(v) = shape.extra.get(key).and_then(Value::as_f64) {
            shape.extra.insert(key.into(), json!(v * f));
        }
    };
    scale(shape, "phaseAnchor", fx);
    scale(shape, "shadeFrom", fx);
    scale(shape, "shadeTo", fx);
    let pairs = |shape: &mut Shape, key: &str| {
        let pts: Vec<Value> = read_point_pairs(shape.extra.get(key))
            .into_iter()
            .map(|p| json!([p[0] * fx, p[1] * fy]))
            .collect();
        if !pts.is_empty() {
            shape.extra.insert(key.into(), Value::Array(pts));
        }
    };
    match sig.form {
        Form::Equation => {}
        Form::Discrete => pairs(shape, "stems"),
        Form::Sampled => pairs(shape, "pts"),
        _ => {}
    }
    let next = match sig.form {
        Form::Equation | Form::Discrete | Form::Sampled => sig,
        _ => Signal {
            t0: sig.t0 * fx,
            width: sig.width * fx,
            period: sig.period.map(|p| p * fx),
            from: sig.from.map(|v| v * fx),
            to: sig.to.map(|v| v * fx),
            height: sig.height * fy,
            base: sig.base * fy,
            ..sig
        },
    };
    next.apply(shape, axes);
    true
}

/// The source signal a phasor arrow stands for (its id), so dragging the arrow's tip steers that signal.
pub fn phasor_of(shape: &Shape) -> Option<&str> {
    shape.extra.get("of")?.as_str()
}

pub fn set_phasor_of(shape: &mut Shape, id: &str) {
    shape.extra.insert("of".into(), id.into());
}

/// A pinned phase reference in axis units. Stored on the shape so it survives copying and undo.
pub fn pin(shape: &Shape) -> Option<f64> {
    shape
        .extra
        .get("phaseAnchor")?
        .as_f64()
        .filter(|v| v.is_finite())
}

pub fn set_pin(shape: &mut Shape, t: Option<f64>) {
    if let Some(t) = t {
        shape.extra.insert("phaseAnchor".into(), json!(t));
    } else {
        shape.extra.remove("phaseAnchor");
    }
}

/// The handle hit at a page point (`reach` page points), handles first, then the line itself ([`Role::Shift`]).
pub fn hit(shape: &Shape, axes: &Axes, x: f64, y: f64, reach: f64) -> Option<(Role, Point)> {
    hit_near(shape, axes, [x, y], reach, None, 0.)
}

pub fn hit_near(
    shape: &Shape,
    axes: &Axes,
    [x, y]: Point,
    reach: f64,
    near: Option<f64>,
    separation: f64,
) -> Option<(Role, Point)> {
    let signal = Signal::of(shape)?;
    // A tip comes before the line; of two close ones the nearer.
    let tip = crate::impulses::tips(shape, axes)
        .into_iter()
        .map(|(i, at, p)| (i, at, (p[0] - x).hypot(p[1] - y)))
        .filter(|t| t.2 <= reach)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((i, at, _)) = tip {
        return Some((Role::Stem(i as u16), at));
    }
    let best = signal
        .grips_near(axes, near, separation)
        .into_iter()
        .map(|g| (g, (g.point[0] - x).hypot(g.point[1] - y)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((g, _)) = best {
        return Some((g.role, g.at));
    }
    // An unmarked repetition can be grabbed directly too. Give all visible controls priority.
    if signal.period.is_some() && separation > 0. {
        let t = axes.axis([x, y])[0];
        if let Some(g) = signal
            .grips_near(axes, Some(t), separation)
            .into_iter()
            .find(|g| (g.point[0] - x).hypot(g.point[1] - y) <= reach * 0.75)
        {
            return Some((g.role, g.at));
        }
    }
    let near = distance(shape, [x, y]) <= reach;
    near.then(|| (Role::Shift, axes.axis([x, y])))
}

/// Redraws every signal on the page after charts or signals were moved, scaled or changed: a signal that was
/// moved on its own takes over the move as a shift in time and level (snapped), every signal gets its exact line
/// on the axes it lies in now. Returns whether anything changed.
pub fn resync(elements: &mut [Element]) -> bool {
    let charts: Vec<Axes> = elements
        .iter()
        .filter_map(|e| match e {
            Element::Diagram(d) => Axes::of(d),
            _ => None,
        })
        .collect();
    if charts.is_empty() {
        return false;
    }
    let mut changed = false;
    for e in elements.iter_mut() {
        let Element::Shape(shape) = e else {
            continue;
        };
        let Some(signal) = Signal::of(shape) else {
            continue;
        };
        let Some(b) = crate::geom::element_bounds(&Element::Shape(shape.clone())) else {
            continue;
        };
        let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
        let Some(axes) = charts.iter().rev().find(|a| a.contains(middle, 6.0)) else {
            continue;
        };
        let expected = signal.geometry(axes, Some(shape)).0;
        let (Some(first), Some(now)) = (expected.first_chunk::<2>(), shape.p.first_chunk::<2>())
        else {
            continue;
        };
        let [ea, eb] = [axes.axis(*first), axes.axis(*now)];
        let unit = axes.unit(1.0, 18.0);
        // Less than half a step is the chart's own reshaping (its margins do not scale), not a move of the signal.
        let still = (eb[0] - ea[0]).abs() < unit[0] / 2.0 && (eb[1] - ea[1]).abs() < unit[1] / 2.0;
        let moved = if still {
            signal
        } else {
            signal.dragged(Role::Shift, [0.0, 0.0], ea, eb, unit)
        };
        let before = shape.clone();
        moved.apply(shape, axes);
        changed |= *shape != before;
    }
    for c in &charts {
        changed |= crate::signal_region::refit_chart_areas(elements, c.id());
    }
    changed
}

/// After a move, scale or turn (`before` → `after`): a signal whose chart changed too is redrawn exactly on the
/// chart's new axes with the same numbers; a signal moved on its own takes the move as a shift in time and level
/// (snapped), on the chart it lies in now. Returns whether anything changed.
pub fn follow(before: &[Element], after: &mut [Element]) -> bool {
    if !after
        .iter()
        .any(|e| matches!(e, Element::Shape(s) if s.k == KIND))
    {
        return false;
    }
    let charts = |list: &[Element]| -> Vec<Axes> {
        list.iter()
            .filter_map(|e| match e {
                Element::Diagram(d) => Axes::of(d),
                _ => None,
            })
            .collect()
    };
    let (old_charts, new_charts) = (charts(before), charts(after));
    let middle = |shape: &Shape| {
        crate::geom::element_bounds(&Element::Shape(shape.clone()))
            .map(|b| [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0])
    };
    let mut changed = false;
    for e in after.iter_mut() {
        let Element::Shape(shape) = e else {
            continue;
        };
        if shape.k != KIND {
            continue;
        }
        let Some(signal) = Signal::of(shape) else {
            continue;
        };
        let old_shape = before.iter().find_map(|o| match o {
            Element::Shape(s) if s.id == shape.id => Some(s),
            _ => None,
        });
        let old_chart = old_shape
            .and_then(middle)
            .and_then(|m| old_charts.iter().rev().find(|a| a.contains(m, 6.0)));
        let Some(now) = middle(shape) else {
            continue;
        };
        let new_chart = new_charts.iter().rev().find(|a| a.contains(now, 6.0));
        let moved_alone = old_shape.is_some_and(|o| o.p != shape.p)
            && old_chart.is_none_or(|old| {
                new_charts
                    .iter()
                    .find(|n| n.id() == old.id())
                    .is_some_and(|n| n == old)
            });
        let before_shape = shape.clone();
        match (old_chart, new_chart) {
            // Its chart changed: same numbers, new axes.
            (Some(old), _) if !moved_alone => {
                let Some(axes) = new_charts.iter().find(|n| n.id() == old.id()) else {
                    continue;
                };
                if axes == old && old_shape.is_some_and(|o| o.p == shape.p) {
                    continue;
                }
                signal.apply(shape, axes);
            }
            // Moved on its own into (or within) a chart: the move becomes a shift.
            (_, Some(axes)) if moved_alone || old_shape.is_none() => {
                let expected = signal.geometry(axes, Some(shape)).0;
                let (Some(first), Some(at)) =
                    (expected.first_chunk::<2>(), shape.p.first_chunk::<2>())
                else {
                    continue;
                };
                let [ea, eb] = [axes.axis(*first), axes.axis(*at)];
                let unit = axes.unit(1.0, 18.0);
                let still =
                    (eb[0] - ea[0]).abs() < unit[0] / 2.0 && (eb[1] - ea[1]).abs() < unit[1] / 2.0;
                let moved = if still {
                    signal
                } else {
                    signal.dragged(Role::Shift, [0.0, 0.0], ea, eb, unit)
                };
                moved.apply(shape, axes);
            }
            _ => continue,
        }
        changed |= *shape != before_shape;
    }
    for c in &new_charts {
        changed |= crate::signal_region::refit_chart_areas(after, c.id());
    }
    changed
}

/// The curves, areas and coordinate systems of a page while `moves` are being dragged or scaled by `tf`, exactly as
/// [`follow`] leaves them when they are let go: a chart keeps the margins of its axes when its frame is stretched, so
/// stretching the picture of a curve would push it off them. Only what differs from `elements` or moves is returned.
pub fn previewed(
    elements: &[Element],
    moves: impl Fn(&str) -> bool,
    tf: crate::selection::Transform,
) -> Vec<Element> {
    let part = |e: &&Element| match e {
        Element::Diagram(_) => true,
        Element::Shape(s) => s.k == KIND || s.extra.contains_key("area"),
        _ => false,
    };
    let moved = |e: &Element| e.id().is_some_and(&moves);
    if !elements.iter().filter(part).any(moved) {
        return Vec::new();
    }
    let before: Vec<Element> = elements.iter().filter(part).cloned().collect();
    let mut after: Vec<Element> = (before.iter())
        .map(|e| match moved(e) {
            true => crate::selection::transform(e, tf).unwrap_or_else(|_| e.clone()),
            false => e.clone(),
        })
        .collect();
    follow(&before, &mut after);
    let changed = after
        .into_iter()
        .zip(&before)
        .filter(|(now, was)| moved(was) || now != *was);
    changed.map(|(now, _)| now).collect()
}

/// Colors the earlier signal diagram gave its components, in order.
const INLINE_COLORS: [u32; 8] = [
    0xff1769aa, 0xffcb3a31, 0xff11805a, 0xff8b48ad, 0xffa75c00, 0xff007f91, 0xffa03165, 0xff5f6b26,
];

/// Charts saved with the earlier signal diagram (dea86a1, replaced 2026-12-14) kept their signals inside the chart
/// (`s.signals` and the other `signal…` keys). Each of them becomes a signal shape right after its chart, with an id
/// made of the chart's id and its number, so every device converts alike; the inline keys go. Runs when a notebook is
/// read (a key check per chart). Returns whether anything changed.
pub fn adopt_inline(elements: &mut Vec<Element>) -> bool {
    if !elements
        .iter()
        .any(|e| matches!(e, Element::Diagram(d) if d.s.contains_key("signals")))
    {
        return false;
    }
    let mut out = Vec::with_capacity(elements.len() + 4);
    for e in elements.drain(..) {
        let Element::Diagram(mut d) = e else {
            out.push(e);
            continue;
        };
        let items = d.s.remove("signals");
        let traces = d.s.remove("signalTraces");
        let look = d.s.get("signalLook").and_then(Value::as_u64).unwrap_or(0);
        let seed =
            d.s.get("signalSeed")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(1);
        for key in ["signalSum", "signalLook", "signalSeed", "signalCorrelation"] {
            d.s.remove(key);
        }
        let axes = Axes::of(&d);
        let id = d.id.clone();
        out.push(Element::Diagram(d));
        let (Some(Value::Array(items)), Some(axes)) = (items, axes) else {
            continue;
        };
        let trace = |n: usize, key: &str| {
            traces
                .as_ref()
                .and_then(Value::as_array)
                .and_then(|t| t.get(n))
                .and_then(|t| t.get(key))
                .and_then(Value::as_f64)
        };
        for (n, item) in items.iter().enumerate() {
            let Some(sig) = from_inline(item) else {
                continue;
            };
            let color = trace(n, "color")
                .map(|c| c as i64)
                .unwrap_or(INLINE_COLORS[n % INLINE_COLORS.len()] as i32 as i64);
            let width = trace(n, "width").filter(|w| *w > 0.0).unwrap_or(2.0);
            let mut shape = sig.sane().fit_range(&axes).shape(
                &axes,
                format!("{id}-sig{n}"),
                "BALLPOINT",
                color,
                width,
            );
            if look > 0 {
                crate::sketch::Sketch::new(seed.wrapping_add(n as u32), look.min(2) as f64)
                    .store(&mut shape);
            }
            out.push(Element::Shape(shape));
        }
    }
    *elements = out;
    true
}

/// One component of the earlier signal diagram: `u = (t − delay) / scale`, value `offset + amplitude · f(u)`.
fn from_inline(v: &Value) -> Option<Signal> {
    let num = |key: &str, fallback: f64| {
        v.get(key)
            .and_then(Value::as_f64)
            .filter(|x| x.is_finite())
            .unwrap_or(fallback)
    };
    let (amplitude, delay, scale) = (num("amplitude", 1.0), num("delay", 0.0), num("scale", 1.0));
    let (width, period, phase, offset) = (
        num("width", 1.0),
        num("period", 2.0),
        num("phase", 0.0),
        num("offset", 0.0),
    );
    if scale.abs() < 1e-6 {
        return None;
    }
    let k = scale.abs();
    let mut s = Signal {
        form: Form::Rect,
        t0: delay,
        width: width * k,
        height: amplitude,
        base: offset,
        period: None,
        from: None,
        to: None,
    };
    // Where a finite pulse starts when time runs backwards (scale < 0).
    let start = delay.min(delay + scale * width);
    match v.get("kind").and_then(Value::as_str).unwrap_or("sine") {
        "sine" => {
            let t = period * k;
            s.form = Form::Sine;
            s.period = Some(t);
            s.width = t;
            // sin(2π (u/P + φ/360)): forwards t0 = delay − φ/360·T; backwards the wave is mirrored.
            if scale > 0.0 {
                s.t0 = delay - phase / 360.0 * t;
            } else {
                s.t0 = delay + phase / 360.0 * t;
                s.height = -amplitude;
            }
            if let Some(d) = v.get("duration").and_then(Value::as_f64) {
                let end = delay + scale * d;
                s.from = Some(delay.min(end));
                s.to = Some(delay.max(end));
            }
        }
        "dirac" => {
            s.form = Form::Dirac;
            s.height = amplitude * k;
        }
        "step" => {
            s.form = Form::Step;
            if scale < 0.0 {
                s.base = offset + amplitude;
                s.height = -amplitude;
            }
        }
        "pulse" => s.t0 = start,
        "square" => {
            s.period = Some(period * k);
            if scale < 0.0 {
                s.t0 = delay - width * k;
            }
        }
        "triangle" => {
            s.form = Form::Triangle;
            s.t0 = start;
        }
        "ramp" => {
            s.form = Form::Ramp;
            s.width = k;
        }
        "exponential" => s.form = Form::Exp,
        _ => return None,
    }
    Some(s)
}

/// Formats `base + amp * body` for the expression parser.
fn format_amp_base(body: String, amp: f64, base: f64) -> String {
    let n = |x: f64| -> String {
        let s = format!("{x:.4}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".into()
        } else {
            s.into()
        }
    };
    let term = if (amp - 1.0).abs() < 1e-4 {
        body
    } else if (amp + 1.0).abs() < 1e-4 {
        format!("-{body}")
    } else {
        format!("{}*{body}", n(amp))
    };
    if base.abs() < 1e-4 {
        term
    } else if let Some(rest) = term.strip_prefix('-') {
        format!("{}-{rest}", n(base))
    } else {
        format!("{}+{term}", n(base))
    }
}

/// Stored discrete-time stems `[k, y]` on a `Form::Discrete` signal shape.
pub fn discrete_stems(shape: &Shape) -> Vec<Point> {
    read_point_pairs(shape.extra.get("stems"))
}

/// Stored sampled curve points `[x, y]` on a `Form::Sampled` signal shape.
pub fn sampled_points(shape: &Shape) -> Vec<Point> {
    read_point_pairs(shape.extra.get("pts"))
}

fn read_point_pairs(v: Option<&Value>) -> Vec<Point> {
    v.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let a = item.as_array()?;
                    let x = a.first()?.as_f64().filter(|f| f.is_finite())?;
                    let y = a.get(1)?.as_f64().filter(|f| f.is_finite())?;
                    Some([x, y])
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Pretty mathematical formula for any signal shape (equation text if present, otherwise derived from parameters).
pub fn formula_of(shape: &Shape, var: &str) -> Option<String> {
    if let Some(expr) = equation(shape) {
        if !expr.trim().is_empty() {
            // The legend supplies its own name. Preserve the full expression
            // for editing and keep labels of computed data sets untouched.
            if Signal::of(shape).is_some_and(|s| s.form == Form::Equation) {
                let body = expr.split_once('=').map_or(expr, |(_, body)| body);
                return Some(crate::plot_expression::handwritten(body.trim()));
            }
            return Some(expr.trim().to_owned());
        }
    }
    if let Some(rule) = crate::impulses::rule(shape) {
        return Some(crate::plot_expression::as_written(rule));
    }
    if let Some(stems) = crate::impulses::of(shape) {
        return Some(crate::impulses::formula(&stems, var));
    }
    if let Some(typed) = crate::typed_signal::text(shape) {
        let body = typed.rsplit_once('=').map_or(typed, |(_, body)| body);
        let body = crate::plot_expression::as_written(body.trim());
        return Some(crate::plot_expression::handwritten(&body));
    }
    Some(Signal::of(shape)?.formula(var))
}

/// Current area shading mode on a signal shape.
pub fn shade(shape: &Shape) -> Shade {
    shape
        .extra
        .get("shade")
        .and_then(Value::as_str)
        .map(Shade::from_key)
        .unwrap_or(Shade::None)
}

/// Optional shaded axis x-interval `(from, to)` on a signal shape.
pub fn shade_span(shape: &Shape) -> Option<(f64, f64)> {
    let a = shape
        .extra
        .get("shadeFrom")?
        .as_f64()
        .filter(|v| v.is_finite())?;
    let b = shape
        .extra
        .get("shadeTo")?
        .as_f64()
        .filter(|v| v.is_finite())?;
    Some((a.min(b), a.max(b)))
}

/// Restore the source-dependent fill on a retraced or regenerated curve.
pub fn inherit_shade(old: &Shape, next: &mut Shape, axes: &Axes) {
    if shade(old) != Shade::None {
        set_shade(next, axes, shade(old), shade_span(old));
        if let Some(color) = old.extra.get("shadeColor") {
            next.extra.insert("shadeColor".into(), color.clone());
        }
    }
}

/// Sets area shading mode and optional sub-interval on a signal shape, updating its baseline geometry.
pub fn set_shade(shape: &mut Shape, axes: &Axes, mode: Shade, span: Option<(f64, f64)>) {
    match mode.key() {
        Some(k) => {
            shape.extra.insert("shade".into(), k.into());
        }
        None => {
            shape.extra.remove("shade");
            shape.extra.remove("shadeColor");
            shape.extra.remove(crate::integrand::SHADE_KEY);
        }
    }
    match (mode, span) {
        (Shade::None, _) | (_, None) => {
            shape.extra.remove("shadeFrom");
            shape.extra.remove("shadeTo");
        }
        (_, Some((a, b))) => {
            let r = |v: f64| (v * 1e4).round() / 1e4;
            shape.extra.insert("shadeFrom".into(), json!(r(a.min(b))));
            shape.extra.insert("shadeTo".into(), json!(r(a.max(b))));
        }
    }
    update_shade_base(shape, axes);
}

/// Takes the fill off a curve; the curve stays.
pub fn clear_shade(shape: &mut Shape) {
    let own = crate::integrand::SHADE_KEY;
    for key in [
        "shade",
        "shadeColor",
        "shadeFrom",
        "shadeTo",
        "shadeBase",
        own,
    ] {
        shape.extra.remove(key);
    }
}

/// Stores the page-coordinate `y = 0` baseline segment `[x0, y0, x1, y1]` (and optional clip span `[s0, s1]`)
/// so hatch lines and solid fills stay locked to the x-axis even without `Axes` during rendering/export.
fn update_shade_base(shape: &mut Shape, axes: &Axes) {
    if shade(shape) == Shade::None {
        shape.extra.remove("shadeBase");
        return;
    }
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let zero_y = 0.0_f64.clamp(y0, y1);
    let a = axes.page([x0, zero_y]);
    let b = axes.page([x1, zero_y]);
    let (cl, cr) = match shade_span(shape) {
        Some((lo, hi)) => {
            let pa = axes.page([lo.clamp(x0, x1), zero_y]);
            let pb = axes.page([hi.clamp(x0, x1), zero_y]);
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let len = dx.hypot(dy).max(1e-6);
            let s0 = ((pa[0] - a[0]) * dx + (pa[1] - a[1]) * dy) / len;
            let s1 = ((pb[0] - a[0]) * dx + (pb[1] - a[1]) * dy) / len;
            (s0.min(s1), s0.max(s1))
        }
        None => (-1e9, 1e9),
    };
    let r = |v: f64| (v * 1e3).round() / 1e3;
    shape.extra.insert(
        "shadeBase".into(),
        json!([r(a[0]), r(a[1]), r(b[0]), r(b[1]), r(cl), r(cr)]),
    );
}

/// The stored base line of a filled curve goes along when the curve is moved, scaled or turned.
pub(crate) fn map_shade_base(shape: &mut Shape, f: impl Fn(f64, f64) -> (f64, f64)) {
    let Some(base) = shape
        .extra
        .get_mut("shadeBase")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let v: Vec<f64> = base.iter().filter_map(Value::as_f64).collect();
    let &[x0, y0, x1, y1, ref span @ ..] = v.as_slice() else {
        return;
    };
    let ((a, b), (c, d)) = (f(x0, y0), f(x1, y1));
    let was = (x1 - x0).hypot(y1 - y0);
    let grown = if was > 1e-6 {
        (c - a).hypot(d - b) / was
    } else {
        1.0
    };
    // The part that is filled is measured along the base line; without one the ends lie far outside.
    let span = span
        .iter()
        .map(|s| if s.abs() < 1e8 { s * grown } else { *s });
    let r = |v: f64| (v * 1e3).round() / 1e3;
    *base = ([a, b, c, d].into_iter().chain(span))
        .map(|v| json!(r(v)))
        .collect();
}

struct ShadeBasis {
    origin: Point,
    u: Point,
    n: Point,
    s_min: f64,
    s_max: f64,
}

impl ShadeBasis {
    fn from_shape(shape: &Shape) -> Option<Self> {
        let arr = shape.extra.get("shadeBase")?.as_array()?;
        if arr.len() < 4 {
            return None;
        }
        let a = [arr[0].as_f64()?, arr[1].as_f64()?];
        let b = [arr[2].as_f64()?, arr[3].as_f64()?];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len < 1e-6 {
            return None;
        }
        let u = [dx / len, dy / len];
        // Upward normal in page coordinates (screen y grows down, so rotate u by -90°: (uy, -ux)).
        let n = [u[1], -u[0]];
        let s_min = arr.get(4).and_then(Value::as_f64).unwrap_or(-1e9);
        let s_max = arr.get(5).and_then(Value::as_f64).unwrap_or(1e9);
        Some(Self {
            origin: a,
            u,
            n,
            s_min,
            s_max,
        })
    }

    fn to_local(&self, p: Point) -> Point {
        let rx = p[0] - self.origin[0];
        let ry = p[1] - self.origin[1];
        [
            rx * self.u[0] + ry * self.u[1],
            rx * self.n[0] + ry * self.n[1],
        ]
    }

    fn to_page(&self, [s, h]: Point) -> Point {
        [
            self.origin[0] + s * self.u[0] + h * self.n[0],
            self.origin[1] + s * self.u[1] + h * self.n[1],
        ]
    }
}

fn shape_branches(shape: &Shape) -> Vec<Vec<Point>> {
    let points = shape.p.as_chunks::<2>().0;
    if points.len() < 2 {
        return Vec::new();
    }
    let Some(breaks) = shape.extra.get("breaks").and_then(Value::as_array) else {
        return vec![points.to_vec()];
    };
    let mut start = 0;
    let mut out = Vec::new();
    for end in breaks
        .iter()
        .filter_map(Value::as_u64)
        .map(|i| i as usize)
        .chain([points.len()])
    {
        if end > start && end <= points.len() {
            out.push(points[start..end].to_vec());
            start = end;
        }
    }
    out
}

/// Clips a local polyline `[(s, h)]` horizontally to `[s_min, s_max]`.
fn clip_local_x(pts: &[Point], s_min: f64, s_max: f64) -> Vec<Point> {
    if pts.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut push = |p: Point| {
        if out
            .last()
            .is_none_or(|q: &Point| (q[0] - p[0]).abs() > 1e-6 || (q[1] - p[1]).abs() > 1e-6)
        {
            out.push(p);
        }
    };
    for w in pts.windows(2) {
        let (mut a, mut b) = (w[0], w[1]);
        if a[0].max(b[0]) < s_min || a[0].min(b[0]) > s_max {
            continue;
        }
        let dx = b[0] - a[0];
        if dx.abs() > 1e-9 {
            if a[0] < s_min {
                let t = (s_min - a[0]) / dx;
                a = [s_min, a[1] + t * (b[1] - a[1])];
            } else if a[0] > s_max {
                let t = (s_max - a[0]) / dx;
                a = [s_max, a[1] + t * (b[1] - a[1])];
            }
            if b[0] < s_min {
                let t = (s_min - a[0]) / (b[0] - a[0]);
                b = [s_min, a[1] + t * (b[1] - a[1])];
            } else if b[0] > s_max {
                let t = (s_max - a[0]) / (b[0] - a[0]);
                b = [s_max, a[1] + t * (b[1] - a[1])];
            }
        }
        push(a);
        push(b);
    }
    out
}

/// The filled area under a curve as it is drawn, with its color (ARGB); empty for a curve without one. Shared by the
/// screen and every export.
pub fn drawn_fill(shape: &Shape) -> (Vec<Vec<Point>>, i64) {
    let mut polygons = area_polygons(shape);
    if polygons.is_empty() {
        return (polygons, 0);
    }
    if let Some(hand) = crate::hand_line::Hand::of(shape) {
        polygons = polygons.iter().map(|p| hand.ring(p)).collect();
    }
    let own = shape.extra.get("shadeColor").and_then(Value::as_i64);
    let (rgb, alpha) = own.map_or((shape.c, 0.18), |c| (c, 0.34));
    let argb = ((alpha * 255.0_f64).round() as u32) << 24 | (rgb as u32 & 0x00ff_ffff);
    (polygons, i64::from(argb as i32))
}

/// Closed polygons between a shaded signal curve and the x-axis (`y = 0`), in page coordinates.
/// Used by the renderer for `Shade::Solid` translucent area fills.
pub fn area_polygons(shape: &Shape) -> Vec<Vec<Point>> {
    if shade(shape) != Shade::Solid {
        return Vec::new();
    }
    shade_polygons(shape)
}

/// The areas between a curve and the line it is filled to, however they are filled.
pub fn shade_polygons(shape: &Shape) -> Vec<Vec<Point>> {
    if shape.k != KIND {
        return Vec::new();
    }
    let Some(basis) = ShadeBasis::from_shape(shape) else {
        return Vec::new();
    };
    let mut polys = Vec::new();
    for branch in shape_branches(shape) {
        let local: Vec<Point> = branch.iter().map(|&p| basis.to_local(p)).collect();
        let clipped = clip_local_x(&local, basis.s_min, basis.s_max);
        if clipped.len() < 2 {
            continue;
        }
        let mut poly = Vec::with_capacity(clipped.len() + 2);
        poly.push(basis.to_page([clipped[0][0], 0.0]));
        for p in &clipped {
            poly.push(basis.to_page(*p));
        }
        poly.push(basis.to_page([clipped[clipped.len() - 1][0], 0.0]));
        polys.push(poly);
    }
    polys
}

/// Generates 45° diagonal hatch segments clipped strictly between the curve and `y = 0`.
fn hatch_segments(shape: &Shape) -> Vec<Vec<Point>> {
    let Some(basis) = ShadeBasis::from_shape(shape) else {
        return Vec::new();
    };
    const SPACING: f64 = 9.0;
    let mut segs = Vec::new();
    for branch in shape_branches(shape) {
        let local: Vec<Point> = branch.iter().map(|&p| basis.to_local(p)).collect();
        let clipped = clip_local_x(&local, basis.s_min, basis.s_max);
        if clipped.len() < 2 {
            continue;
        }
        let mut poly = Vec::with_capacity(clipped.len() + 2);
        poly.push([clipped[0][0], 0.0]);
        poly.extend_from_slice(&clipped);
        poly.push([clipped[clipped.len() - 1][0], 0.0]);

        let (mut c_min, mut c_max) = (f64::INFINITY, f64::NEG_INFINITY);
        for &[s, h] in &poly {
            let c = s - h;
            c_min = c_min.min(c);
            c_max = c_max.max(c);
        }
        if !c_min.is_finite() || !c_max.is_finite() {
            continue;
        }
        let k0 = (c_min / SPACING).ceil() as i64;
        let k1 = (c_max / SPACING).floor() as i64;
        if k1 - k0 > 400 {
            continue;
        }
        let mut hits = Vec::new();
        for k in k0..=k1 {
            let c = k as f64 * SPACING;
            hits.clear();
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                let ua = a[0] - a[1];
                let ub = b[0] - b[1];
                if (ua <= c && ub > c) || (ub <= c && ua > c) {
                    let frac = (c - ua) / (ub - ua);
                    let h = a[1] + frac * (b[1] - a[1]);
                    hits.push(h);
                }
            }
            hits.sort_by(f64::total_cmp);
            for pair in hits.as_chunks::<2>().0 {
                if (pair[1] - pair[0]).abs() >= 1.5 {
                    let p0 = basis.to_page([c + pair[0], pair[0]]);
                    let p1 = basis.to_page([c + pair[1], pair[1]]);
                    segs.push(vec![p0, p1]);
                }
            }
        }
    }
    segs
}

/// Paths of a signal shape as drawn, for impulses: each a shaft and an arrow head at its tip; for discrete
/// sequences: stems with circle heads; for hatched signals: the curve plus clipped 45° diagonal hatch lines.
/// `None` for plain continuous forms (they are drawn as their polyline).
pub fn paths(shape: &Shape) -> Option<Vec<Vec<Point>>> {
    if shape.k != KIND {
        return None;
    }
    let signal = Signal::of(shape)?;
    if shape.p.len() < 4 {
        return Some(vec![]);
    }
    let impulses = matches!(signal.form, Form::Discrete | Form::Dirac);
    if impulses && !crate::impulses::arrows(shape, signal.form) {
        let mut out = Vec::new();
        // A dot as a pen fills it: round and round, from the middle to its edge.
        let r = (shape.w * 1.05).clamp(1.5, 3.2);
        for triple in shape.p.as_chunks::<6>().0 {
            let (base, tip) = ([triple[0], triple[1]], [triple[2], triple[3]]);
            out.push(vec![base, tip]);
            let mut ring = Vec::with_capacity(25);
            for i in 0..=24 {
                let a = TAU * i as f64 / 12.0;
                let r = r * (i as f64 / 11.0).min(1.0);
                ring.push([tip[0] + r * a.cos(), tip[1] + r * a.sin()]);
            }
            out.push(ring);
        }
        return (!out.is_empty()).then_some(out);
    }
    if impulses {
        let mut out = Vec::new();
        for triple in shape.p.as_chunks::<6>().0 {
            let (base, tip) = ([triple[0], triple[1]], [triple[2], triple[3]]);
            let (dx, dy) = (tip[0] - base[0], tip[1] - base[1]);
            let len = dx.hypot(dy);
            if len < 1e-6 {
                continue;
            }
            let (ux, uy) = (dx / len, dy / len);
            let head = (shape.w * 3.5).max(7.0).min(len * 0.45);
            let (sin, cos) = (26f64.to_radians()).sin_cos();
            let back = [tip[0] - ux * head * cos, tip[1] - uy * head * cos];
            let side = [-uy * head * sin, ux * head * sin];
            out.push(vec![base, tip]);
            out.push(vec![
                [back[0] + side[0], back[1] + side[1]],
                tip,
                [back[0] - side[0], back[1] - side[1]],
            ]);
        }
        return (!out.is_empty()).then_some(out);
    }
    let has_breaks = shape
        .extra
        .get("breaks")
        .and_then(Value::as_array)
        .is_some();
    let is_hatched = shade(shape) == Shade::Hatch;
    let arrow = arrow_at(shape);
    if !has_breaks && !is_hatched && arrow == ArrowAt::None {
        return None;
    }
    let mut out = shape_branches(shape);
    let head = match arrow {
        ArrowAt::None => None,
        ArrowAt::End => out.last().and_then(|b| arrow_head(b, shape.w)),
        ArrowAt::Middle => out
            .iter()
            .max_by(|a, b| length(a).total_cmp(&length(b)))
            .and_then(|b| arrow_head(&up_to_half(b), shape.w)),
    };
    out.extend(head);
    if is_hatched {
        out.extend(hatch_segments(shape));
    }
    Some(out)
}

/// Where a computed curve shows its direction with an arrow head: at its end (`"arrow": true`, phasors) or halfway
/// along (`"arrow": "mid"`, the direction of rising ω on a Nyquist curve).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowAt {
    None,
    End,
    Middle,
}

pub fn arrow_at(shape: &Shape) -> ArrowAt {
    match shape.extra.get(ARROW) {
        Some(Value::Bool(true)) => ArrowAt::End,
        Some(Value::String(s)) if s == "mid" => ArrowAt::Middle,
        _ => ArrowAt::None,
    }
}

pub fn has_arrow(shape: &Shape) -> bool {
    arrow_at(shape) != ArrowAt::None
}

/// File key of [`arrow_at`].
pub const ARROW: &str = "arrow";

fn length(line: &[Point]) -> f64 {
    line.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// The first half of a line by length (ending exactly halfway).
fn up_to_half(line: &[Point]) -> Vec<Point> {
    let half = length(line) / 2.0;
    let mut out = vec![line[0]];
    let mut run = 0.0;
    for w in line.windows(2) {
        let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if run + d >= half && d > 0.0 {
            let u = (half - run) / d;
            out.push([
                w[0][0] + u * (w[1][0] - w[0][0]),
                w[0][1] + u * (w[1][1] - w[0][1]),
            ]);
            return out;
        }
        run += d;
        out.push(w[1]);
    }
    out
}

/// The two strokes of an arrow head at the end of `line` (page points), pointing along its last stretch.
fn arrow_head(line: &[Point], width: f64) -> Option<Vec<Point>> {
    let tip = *line.last()?;
    let head = (width * 3.5).max(8.0).min(length(line) * 0.45);
    if head < 1.0 {
        return None;
    }
    // The point a head length back along the line gives the direction (a curve bends under its head).
    let back = line
        .iter()
        .rev()
        .find(|p| (tip[0] - p[0]).hypot(tip[1] - p[1]) >= head)
        .copied()
        .unwrap_or(line[0]);
    let (dx, dy) = (tip[0] - back[0], tip[1] - back[1]);
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (sin, cos) = 26f64.to_radians().sin_cos();
    let b = [tip[0] - ux * head * cos, tip[1] - uy * head * cos];
    let side = [-uy * head * sin, ux * head * sin];
    Some(vec![
        [b[0] + side[0], b[1] + side[1]],
        tip,
        [b[0] - side[0], b[1] - side[1]],
    ])
}

/// Extra rows of a computed curve in the formula box (`"rows": [["Phasenreserve", "φR = 52°"], …]`): a German word
/// for the UI to translate (may be empty) and a formula.
pub fn extra_rows(shape: &Shape) -> Vec<(String, String)> {
    shape
        .extra
        .get(ROWS)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|r| {
                    let a = r.as_array()?;
                    Some((
                        a.first()?.as_str()?.to_owned(),
                        a.get(1)?.as_str()?.to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// File key of [`extra_rows`].
pub const ROWS: &str = "rows";

/// File key of [`quiet`].
const QUIET: &str = "qt";

/// A computed helper line without a name of its own (a further branch of a root locus, an asymptote): drawn, but
/// no row in the formula box.
pub fn quiet(shape: &Shape) -> bool {
    shape.extra.get(QUIET).and_then(Value::as_bool) == Some(true)
}

pub fn set_quiet(shape: &mut Shape, on: bool) {
    if on {
        shape.extra.insert(QUIET.into(), Value::Bool(true));
    } else {
        shape.extra.remove(QUIET);
    }
}

/// A curve label that is just a name with its argument (`S₉(t)`, `|H(f)|`, `φ₁₂(τ)`, `x₁[k]`, `≈ X(f)`): the
/// formula box shows it as it is, without the curve's own `x₁(t) =` in front.
pub fn names_itself(label: &str) -> bool {
    let t = label.trim().trim_start_matches("≈ ").trim();
    let t = t
        .strip_prefix('|')
        .and_then(|i| i.strip_suffix('|'))
        .unwrap_or(t);
    let Some(open) = t.find(['(', '[']) else {
        return false;
    };
    let head = &t[..open];
    !head.is_empty()
        && head.chars().count() <= 8
        && !head.contains([' ', '=', '+', '·', '/', '−', '-'])
        && t.ends_with([')', ']'])
        && t.matches(['(', '[']).count() == 1
}

/// Stores the look and rows of a computed curve on its shape.
pub fn set_curve_extras(shape: &mut Shape, arrow: ArrowAt, rows: &[(String, String)]) {
    match arrow {
        ArrowAt::None => {
            shape.extra.remove(ARROW);
        }
        ArrowAt::End => {
            shape.extra.insert(ARROW.into(), Value::Bool(true));
        }
        ArrowAt::Middle => {
            shape.extra.insert(ARROW.into(), "mid".into());
        }
    }
    if rows.is_empty() {
        shape.extra.remove(ROWS);
    } else {
        shape.extra.insert(
            ROWS.into(),
            Value::Array(rows.iter().map(|(w, f)| json!([w, f])).collect()),
        );
    }
}

/// A small picture of a signal form for menus (2026-12-18: forms are chosen from pictures, not from a word list):
/// the form's own line from the signal model, in the unit square with x to the right and y up, and the height of
/// its time axis. An impulse gets its arrow head as a second path.
#[derive(Clone, Debug, PartialEq)]
pub struct Pictogram {
    pub paths: Vec<Vec<Point>>,
    pub axis_y: f64,
}

/// A level is a line with zero slope in the document. Its own tile avoids
/// making the user drag a slope exactly to zero with the pen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Standard(Form),
    Constant,
}

impl Preset {
    pub fn of(s: Signal) -> Self {
        if s.form == Form::Line && s.height.abs() < 1e-9 {
            Self::Constant
        } else {
            Self::Standard(s.form)
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Constant => "Konstante",
            Self::Standard(f) => f.label(),
        }
    }
    pub fn inserted(self, axes: &Axes) -> Signal {
        let form = match self {
            Self::Standard(f) => f,
            Self::Constant => Form::Line,
        };
        let step = axes.step_x();
        let (x0, x1) = axes.x_range();
        let t0 = ((x0 + (x1 - x0) / 4.0) / step).round() * step;
        let mut sig = Signal::new(form, t0.max(x0), step);
        sig.height = axes.step_y();
        if self == Self::Constant {
            sig.width = (x1 - x0) * 0.5;
            sig.base = axes.step_y();
            sig.height = 0.;
            return self.apply(sig, axes);
        }
        if form == Form::Rect || form == Form::Triangle {
            sig.from = Some(x0.max(t0 - step));
            sig.to = Some((t0 + sig.width + step).min(x1));
        }
        sig
    }

    pub fn apply(self, s: Signal, axes: &Axes) -> Signal {
        let (lo, hi) = axes.y_range();
        let step = axes.step_y().min((hi - lo) / 2.);
        match self {
            Self::Constant => {
                let value = if s.form == Form::Line {
                    s.base + 0.5 * s.height
                } else {
                    s.base + s.height
                };
                let base = if value > lo && value < hi {
                    value
                } else if lo < step && step < hi {
                    step
                } else {
                    0.5 * (lo + hi)
                };
                Signal {
                    form: Form::Line,
                    height: 0.,
                    period: None,
                    base,
                    ..s
                }
            }
            Self::Standard(form) if Self::of(s) == Self::Constant => {
                let height = if s.base.abs() > 1e-9 { s.base } else { step };
                Signal {
                    height,
                    base: 0.,
                    ..s
                }
                .with_form(form)
            }
            Self::Standard(form) => s.with_form(form),
        }
    }
}

pub fn pictogram(form: Form) -> Pictogram {
    let (lo, hi) = (-0.5, 3.5);
    let mut sig = Signal::new(form, 0.5, 1.0);
    match form {
        Form::Rect => sig.width = 1.5,
        Form::Triangle => (sig.t0, sig.width) = (0.25, 2.5),
        Form::Step | Form::Dirac => sig.t0 = 1.0,
        Form::Sine => (sig.t0, sig.period) = (0.0, Some(2.0)),
        Form::Saw => (sig.t0, sig.period) = (0.0, Some(1.5)),
        Form::Ramp => sig.width = 2.5,
        Form::Line => (sig.t0, sig.width, sig.height, sig.base) = (lo, hi - lo, 1.0, -0.15),
        Form::Exp => (sig.t0, sig.width) = (0.25, 0.7),
        Form::Equation | Form::Discrete | Form::Sampled => {}
    }
    let points = sig.vertices(lo, hi);
    let v_lo = points.iter().fold(0.0_f64, |m, p| m.min(p[1]));
    let v_hi = points
        .iter()
        .fold(0.0_f64, |m, p| m.max(p[1]))
        .max(v_lo + 1e-9);
    let x = |t: f64| (t - lo) / (hi - lo);
    let y = |v: f64| 0.14 + 0.72 * (v - v_lo) / (v_hi - v_lo);
    let line: Vec<Point> = points.iter().map(|p| [x(p[0]), y(p[1])]).collect();
    let mut paths = vec![line];
    if form == Form::Dirac {
        let tip = [x(sig.t0), y(sig.height)];
        paths.push(vec![
            [tip[0] - 0.07, tip[1] - 0.12],
            tip,
            [tip[0] + 0.07, tip[1] - 0.12],
        ]);
    }
    Pictogram {
        paths,
        axis_y: y(0.0),
    }
}

/// A number for people: at most three decimals, no trailing zeros, the language's decimal sign.
pub fn format_value(v: f64) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let text = format!("{v:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    let text = if text == "-0" { "0".to_owned() } else { text };
    crate::locale::decimal(&text.replace('-', "−"))
}

/// A value with three significant digits.
pub fn format_three(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return format_value(v);
    }
    let digits = (2 - v.abs().log10().floor() as i32).clamp(0, 9) as usize;
    let text = format!("{v:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    let text = if text == "-0" { "0" } else { text };
    crate::locale::decimal(&text.replace('-', "−"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::diagram::Spec;

    #[test]
    fn a_computed_curve_can_end_in_an_arrow() {
        let chart = chart();
        let axes = Axes::of(&chart).unwrap();
        let mut sh =
            Signal::new(Form::Sampled, 0.0, 1.0).shape(&axes, "a".into(), "BALLPOINT", 0, 2.0);
        Signal::set_sampled(
            &mut sh,
            &axes,
            &[[0.0, 0.0], [2.0, 1.0]],
            Some("X₁ = 2∠30°"),
        );
        assert!(paths(&sh).is_none(), "a plain curve is drawn as its line");
        set_curve_extras(
            &mut sh,
            ArrowAt::End,
            &[("Phasenreserve".into(), "φR = 52°".into())],
        );
        let p = paths(&sh).unwrap();
        assert_eq!(p.len(), 2, "line and head");
        let tip = *p[0].last().unwrap();
        assert_eq!(p[1][1], tip);
        assert_eq!(
            extra_rows(&sh),
            vec![("Phasenreserve".to_owned(), "φR = 52°".to_owned())]
        );
        // Halfway: the head sits in the middle of the line.
        set_curve_extras(&mut sh, ArrowAt::Middle, &[]);
        let p = paths(&sh).unwrap();
        let (a, b) = (p[0][0], *p[0].last().unwrap());
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        assert!((p[1][1][0] - mid[0]).abs() < 1e-6 && (p[1][1][1] - mid[1]).abs() < 1e-6);
        set_curve_extras(&mut sh, ArrowAt::None, &[]);
        assert!(!has_arrow(&sh) && extra_rows(&sh).is_empty());
    }

    #[test]
    fn every_form_has_a_picture_inside_the_unit_square() {
        for form in Form::ALL {
            let pic = pictogram(form);
            assert!(!pic.paths.is_empty() && pic.paths[0].len() >= 2, "{form:?}");
            for p in pic.paths.iter().flatten() {
                assert!(
                    (-0.01..=1.01).contains(&p[0]) && (-0.01..=1.01).contains(&p[1]),
                    "{form:?} {p:?}"
                );
            }
            assert!((0.0..=1.0).contains(&pic.axis_y));
        }
        // The sine swings around its axis, the step rises from it.
        let sine = pictogram(Form::Sine);
        assert!((sine.axis_y - 0.5).abs() < 0.02);
        let step = pictogram(Form::Step);
        assert!((step.axis_y - 0.14).abs() < 1e-9);
        assert_eq!(
            pictogram(Form::Dirac).paths.len(),
            2,
            "impulse with its head"
        );
    }

    /// Erases with the pixel eraser along page points `path` (radius 5) and settles the cut signals.
    fn erase_signal(shape: Shape, path: &[Point]) -> (Option<Vec<Shape>>, Axes) {
        let chart = chart();
        let axes = Axes::of(&chart).unwrap();
        let page = crate::model::Page {
            elements: vec![Element::Diagram(chart), Element::Shape(shape)],
            extra: Default::default(),
        };
        let mut eraser = crate::eraser::EraserSession::new(
            page,
            crate::eraser::EraserMode::Pixel,
            5.0,
            "e".into(),
        )
        .unwrap();
        for p in path {
            eraser.sample(p[0], p[1]).unwrap();
        }
        let page = eraser.into_page();
        let Some(Element::Shape(cut)) = page.elements.last() else {
            return (Some(Vec::new()), axes);
        };
        assert!(
            !crate::geom::cuts_of(cut).is_empty(),
            "the eraser touched it"
        );
        let mut n = 0;
        let settled = settle_cut(cut, &axes, || {
            n += 1;
            format!("new{n}")
        });
        (settled, axes)
    }

    /// User finding 2026-12-19: a signal partly erased only looked cut; its range stayed. Erasing the end now shortens
    /// it, erasing the middle splits it in two, erased impulses of a comb and stems of a sequence are gone, and a
    /// touched upright edge alone stays a drawn cut.
    #[test]
    fn erasing_part_of_a_signal_shortens_or_splits_it() {
        let axes = Axes::of(&chart()).unwrap();
        let sine = Signal {
            period: Some(2.0),
            ..Signal::new(Form::Sine, 0.0, 1.0)
        };
        let shape = sine.shape(&axes, "s".into(), "BALLPOINT", 0, 2.0);
        let (x0, x1) = axes.x_range();
        // Down through t = 2 (the middle): two signals, the gap about the eraser's width.
        let across = |t: f64| {
            let top = axes.page([t, 1.3]);
            let bottom = axes.page([t, -1.3]);
            (0..=20)
                .map(|i| {
                    let u = f64::from(i) / 20.0;
                    [top[0], top[1] + u * (bottom[1] - top[1])]
                })
                .collect::<Vec<_>>()
        };
        let (settled, axes) = erase_signal(shape.clone(), &across(2.0));
        let parts = settled.expect("split");
        assert_eq!(parts.len(), 2);
        let (a, b) = (
            Signal::of(&parts[0]).unwrap(),
            Signal::of(&parts[1]).unwrap(),
        );
        assert_eq!((parts[0].id.as_str(), parts[1].id.as_str()), ("s", "new1"));
        assert_eq!(
            (a.from, b.to),
            (None, None),
            "the outer ends still follow the axis"
        );
        let gap = 5.0 / axes.scale()[0];
        assert!((a.to.unwrap() - 2.0).abs() < 2.0 * gap && a.to.unwrap() < 2.0);
        assert!((b.from.unwrap() - 2.0).abs() < 2.0 * gap && b.from.unwrap() > 2.0);
        assert!(parts
            .iter()
            .all(|p| !p.extra.contains_key(crate::geom::CUT_KEY)));
        // Across the right end: shortened, one signal.
        let (settled, _) = erase_signal(shape.clone(), &across(x1 - 0.05));
        let parts = settled.expect("shortened");
        assert_eq!(parts.len(), 1);
        let s = Signal::of(&parts[0]).unwrap();
        assert!(s.from.is_none() && s.to.unwrap() < x1 && s.to.unwrap() > x1 - 0.5);
        // A pulse train: erasing the second impulse leaves two combs, each with its own range.
        let comb = Signal {
            period: Some(1.0),
            ..Signal::new(Form::Dirac, 0.0, 1.0)
        };
        let shape = comb.shape(&axes, "c".into(), "BALLPOINT", 0, 2.0);
        let (settled, _) = erase_signal(shape, &across(1.0));
        let parts = settled.expect("comb split");
        assert_eq!(parts.len(), 2);
        let (a, b) = (
            Signal::of(&parts[0]).unwrap(),
            Signal::of(&parts[1]).unwrap(),
        );
        assert_eq!(
            (a.from, a.to, b.from, b.to),
            (None, Some(0.5), Some(1.5), None)
        );
        assert!(x0 < 0.0);
        // A single impulse erased is gone.
        let one = Signal::new(Form::Dirac, 3.0, 1.0).shape(&axes, "i".into(), "BALLPOINT", 0, 2.0);
        let (settled, _) = erase_signal(one, &across(3.0));
        assert_eq!(settled.map(|v| v.len()), Some(0));
        // Only the upright edge of a pulse, in its middle: nothing of t is lost, the cut stays as drawn.
        let pulse = Signal::new(Form::Rect, 1.0, 1.0).shape(&axes, "r".into(), "BALLPOINT", 0, 2.0);
        let edge = axes.page([1.0, 0.5]);
        let (settled, _) = erase_signal(pulse, &[edge, [edge[0], edge[1] + 1.0]]);
        assert!(settled.is_none());
    }

    pub(crate) fn chart() -> Diagram {
        let mut s = Map::new();
        Spec::signal().write_into(&mut s);
        Diagram {
            id: "d".into(),
            x: 100.0,
            y: 100.0,
            w: 400.0,
            h: 220.0,
            rot: None,
            s,
            extra: Default::default(),
        }
    }

    #[test]
    fn crest_at_range_end_has_two_distinct_controls_and_later_cycles_are_editable() {
        let a = axes();
        let mut s = Signal::new(Form::Sine, 0., 1.);
        s.to = Some(4.5);
        let grips = s.grips_near(&a, Some(4.5), 26.);
        let shape = s.shape(&a, "sine".into(), "BALLPOINT", 0, 1.);
        for role in [Role::Height, Role::Period, Role::End] {
            let g = grips.iter().find(|g| g.role == role).unwrap();
            assert!(g.at[0] >= 4.);
            assert_eq!(
                hit_near(&shape, &a, g.point, 12., Some(4.5), 26.)
                    .unwrap()
                    .0,
                role
            );
        }
        let moved = s.drag_period(4., 1., 0.25, Some(0.));
        assert_eq!(moved.period, Some(2.5));
        let pinned = s.pin_period(s.with_period(3.).unwrap(), Some(2.5));
        assert!((pinned.value(2.5, true) - 1.).abs() < 1e-8);
        assert_eq!(s.drag_period(4., 0.5, 0.25, None).period, Some(2.5));
    }

    #[test]
    fn clipped_graphs_expand_again_and_keep_their_source() {
        let axes = axes();
        let mut a = axes.geo().clone();
        a.spec.y.min = -3.;
        a.spec.y.max = 2.;
        let small = Axes::from_geo(a.clone()).unwrap();
        let ramp = Signal::new(Form::Ramp, 0., 1.);
        let p = ramp.polyline(&small);
        assert_eq!(small.axis(*p.last_chunk::<2>().unwrap()), [2., 2.]);
        a.spec.y.max = 4.;
        let large = Axes::from_geo(a).unwrap();
        let p = ramp.polyline(&large);
        assert_eq!(large.axis(*p.last_chunk::<2>().unwrap()), [4., 4.]);
        let mut shape = ramp.shape(&small, "eq".into(), "BALLPOINT", -1, 1.);
        assert!(Signal::set_equation(&mut shape, &small, "y=x^2"));
        let original = shape.clone();
        assert!(!Signal::set_equation(&mut shape, &small, "1/0"));
        assert_eq!(shape, original);
        let mut loaded: Shape =
            serde_json::from_value(serde_json::to_value(&shape).unwrap()).unwrap();
        let sig = Signal::of(&loaded).unwrap();
        sig.apply(&mut loaded, &large);
        assert_eq!(equation(&loaded), Some("y=x^2"));
        assert_ne!(loaded.p, original.p);
        assert!(Signal::set_equation(&mut loaded, &small, "1/x"));
        assert_eq!(paths(&loaded).unwrap().len(), 2);
        assert!(distance(&loaded, small.page([0., 0.])) > 5.);
    }

    #[test]
    fn a_short_sine_can_repeat_and_change_period_even_without_a_visible_grip() {
        let a = axes();
        let mut s = Signal::new(Form::Sine, 0., 1.);
        s.from = Some(0.1);
        s.to = Some(0.5);
        assert!(!s.grips(&a).iter().any(|g| g.role == Role::Period));
        let full = s.repeat_on_axis(true, &a);
        assert_eq!(full.range(&a), a.x_range());
        let once = full.repeat_on_axis(false, &a);
        assert_eq!(once.range(&a), (0., 2.));
        let next = once.with_period(1.25).unwrap();
        assert_eq!(next.period, Some(1.25));
        assert_eq!(next.range(&a), a.x_range());
        assert!(next.with_period(0.).is_none());
        assert!(rect().with_period(0.1).is_none());
    }

    fn axes() -> Axes {
        Axes::of(&chart()).unwrap()
    }

    fn rect() -> Signal {
        Signal {
            form: Form::Rect,
            t0: 1.0,
            width: 1.0,
            height: 1.0,
            base: 0.0,
            period: None,
            from: Some(0.0),
            to: Some(3.0),
        }
    }

    #[test]
    fn periodic_shapes_extend_to_both_axis_ends_and_retain_their_timing() {
        let a = axes();
        let mut geo = a.geo().clone();
        geo.spec.x.min = -3.25;
        geo.spec.x.max = 9.7;
        let longer = Axes::from_geo(geo).unwrap();
        for form in [Form::Sine, Form::Saw, Form::Rect, Form::Triangle] {
            let mut wave = rect().with_form(form).with_period(2.75).unwrap();
            wave.to = Some(2.5);
            assert!(!wave.fills_axis());
            let full = wave.repeat_on_axis(true, &a);
            assert!(full.fills_axis());
            assert_eq!(full.period, Some(2.75));
            for axes in [&a, &longer] {
                let p = full.polyline(axes);
                let (l, r) = axes.x_range();
                assert!((axes.axis(*p.first_chunk::<2>().unwrap())[0] - l).abs() < 1e-8);
                assert!((axes.axis(*p.last_chunk::<2>().unwrap())[0] - r).abs() < 1e-8);
            }
        }
        assert!(rect().with_form(Form::Sine).fills_axis());
    }

    #[test]
    fn axes_map_both_ways() {
        let a = axes();
        for p in [[0.0, 0.0], [3.5, -1.0], [-1.0, 2.0]] {
            let back = a.axis(a.page(p));
            assert!((back[0] - p[0]).abs() < 1e-9 && (back[1] - p[1]).abs() < 1e-9);
        }
        // Up in value is up on the page.
        assert!(a.page([0.0, 1.0])[1] < a.page([0.0, 0.0])[1]);
    }

    #[test]
    fn a_rect_pulse_is_drawn_with_vertical_edges() {
        let v = rect().vertices(0.0, 3.0);
        assert_eq!(
            v,
            vec![
                [0.0, 0.0],
                [1.0, 0.0],
                [1.0, 1.0],
                [2.0, 1.0],
                [2.0, 0.0],
                [3.0, 0.0]
            ]
        );
    }

    #[test]
    fn a_square_wave_repeats_over_its_range() {
        let s = Signal {
            period: Some(2.0),
            from: None,
            to: None,
            ..rect()
        };
        let v = s.vertices(-1.0, 6.0);
        let ups = v
            .windows(2)
            .filter(|w| w[0][0] == w[1][0] && w[1][1] > w[0][1])
            .count();
        // Rising edges at 1, 3, 5.
        assert_eq!(ups, 3, "{v:?}");
        assert_eq!(
            v.first(),
            Some(&[-1.0, 1.0]),
            "−1 lies in the pulse from −1 to 0"
        );
    }

    #[test]
    fn impulses_are_shafts_with_heads() {
        let a = axes();
        let s = Signal {
            form: Form::Dirac,
            height: 2.0,
            period: Some(2.0),
            ..rect()
        };
        let mut shape = s.shape(&a, "s".into(), "BALLPOINT", 0, 2.0);
        shape.p = s.polyline(&a);
        let paths = paths(&shape).unwrap();
        // Impulses at 1 and 3 within 0..3.
        assert_eq!(paths.len(), 4);
        assert_eq!(paths[1].len(), 3);
        assert!(paths[0][1][1] < paths[0][0][1], "the tip is above the base");
    }

    #[test]
    fn numbers_survive_the_file() {
        let a = axes();
        let s = Signal {
            form: Form::Sine,
            period: Some(2.5),
            base: 0.5,
            ..rect()
        };
        let shape = s.shape(&a, "s".into(), "BALLPOINT", 0, 2.0);
        let text = serde_json::to_string(&Element::Shape(shape)).unwrap();
        let Element::Shape(back) = serde_json::from_str(&text).unwrap() else {
            panic!()
        };
        assert_eq!(Signal::of(&back), Some(s.sane()));
        assert!(back.p.len() > 60);
    }

    #[test]
    fn dragging_handles_changes_one_number_each_snapped() {
        let a = axes();
        let unit = [0.5, 0.5];
        let s = rect();
        let grips = s.grips(&a);
        let grip = |role| grips.iter().find(|g| g.role == role).unwrap().at;
        let h = s.dragged(
            Role::Height,
            grip(Role::Height),
            [1.5, 1.0],
            [1.6, 1.8],
            unit,
        );
        assert_eq!((h.height, h.t0, h.width), (2.0, 1.0, 1.0));
        let w = s.dragged(Role::Width, grip(Role::Width), [2.0, 0.5], [2.9, 0.5], unit);
        assert_eq!((w.width, w.t0), (2.0, 1.0));
        let moved = s.dragged(Role::Shift, [0.0, 0.0], [1.2, 0.3], [2.3, 0.2], unit);
        assert_eq!(
            (moved.t0, moved.base, moved.from, moved.to),
            (2.0, 0.0, Some(1.0), Some(4.0))
        );
        let repeat = s.dragged(
            Role::Repeat,
            grip(Role::Repeat),
            grip(Role::Repeat),
            [4.1, 0.5],
            unit,
        );
        assert_eq!(
            (repeat.period, repeat.from, repeat.to),
            (Some(3.0), None, None)
        );
        let p = repeat.dragged(Role::Period, [4.0, 0.5], [4.0, 0.5], [2.2, 0.5], unit);
        assert_eq!(
            p.period,
            Some(1.5),
            "never shorter than the pulse and a gap"
        );
    }

    #[test]
    fn a_triangle_wave_keeps_no_gaps_when_its_period_changes() {
        let s = Signal {
            form: Form::Triangle,
            width: 2.0,
            period: Some(2.0),
            from: None,
            to: None,
            ..rect()
        };
        let grips = s.grips(&axes());
        assert!(!grips.iter().any(|g| g.role == Role::Width));
        let p = s.dragged(Role::Period, [3.0, 0.0], [3.0, 0.0], [4.0, 0.0], [0.5, 0.5]);
        assert_eq!((p.width, p.period), (3.0, Some(3.0)));
    }

    #[test]
    fn forms_convert_keeping_timing() {
        let square = Signal {
            period: Some(2.0),
            ..rect()
        };
        let sine = square.with_form(Form::Sine);
        assert_eq!((sine.period, sine.t0, sine.height), (Some(2.0), 1.0, 1.0));
        let back = sine.with_form(Form::Rect);
        assert_eq!((back.width, back.period), (1.0, Some(2.0)));
        let step = square.with_form(Form::Step);
        assert_eq!(step.period, None);
    }

    #[test]
    fn a_moved_signal_takes_its_move_as_a_shift_and_redraws_exactly() {
        let a = axes();
        let s = rect();
        let mut shape = s.shape(&a, "s".into(), "BALLPOINT", 0, 2.0);
        let [sx, _] = a.scale();
        for v in shape.p.as_chunks_mut::<2>().0 {
            v[0] += sx * 1.1;
        }
        let mut els = vec![Element::Diagram(chart()), Element::Shape(shape)];
        assert!(resync(&mut els));
        let Element::Shape(shape) = &els[1] else {
            panic!()
        };
        let moved = Signal::of(shape).unwrap();
        assert_eq!(
            (moved.t0, moved.from, moved.to),
            (2.0, Some(1.0), Some(4.0))
        );
        assert_eq!(shape.p, moved.polyline(&a));
        assert!(!resync(&mut els), "nothing left to do");
    }

    #[test]
    fn a_signal_scaled_with_its_chart_keeps_its_numbers() {
        let a = axes();
        let shape = rect().shape(&a, "s".into(), "BALLPOINT", 0, 2.0);
        let before = vec![Element::Diagram(chart()), Element::Shape(shape)];
        let ids = vec!["d".to_string(), "s".to_string()];
        let command = crate::selection::Command::Transform {
            transform: crate::selection::Transform {
                anchor_x: 100.0,
                anchor_y: 100.0,
                scale: 1.7,
                ..Default::default()
            },
        };
        let mut after = crate::selection::apply(&before, &ids, &command).unwrap();
        assert!(follow(&before, &mut after));
        let (Element::Diagram(d), Element::Shape(s)) = (&after[0], &after[1]) else {
            panic!()
        };
        assert_eq!(Signal::of(s), Some(rect()));
        assert_eq!(s.p, rect().polyline(&Axes::of(d).unwrap()));
        // Moved on its own: a shift.
        let mut alone = before.clone();
        if let Element::Shape(s) = &mut alone[1] {
            for v in s.p.as_chunks_mut::<2>().0 {
                v[0] += a.scale()[0];
            }
        }
        assert!(follow(&before, &mut alone));
        let Element::Shape(s) = &alone[1] else {
            panic!()
        };
        assert_eq!(Signal::of(s).unwrap().t0, 2.0);
    }

    /// A recording of 2026-12-22: while a chart was dragged by its corner, the filled area kept its old base line and
    /// ran across the chart, and the curve slid off the axes.
    #[test]
    fn the_running_resize_looks_like_its_result() {
        let a = axes();
        let mut shape = rect().shape(&a, "s".into(), "BALLPOINT", 0, 2.0);
        set_shade(&mut shape, &a, Shade::Solid, Some((1.2, 1.8)));
        let before = vec![Element::Diagram(chart()), Element::Shape(shape.clone())];
        let tf = crate::selection::Transform {
            anchor_x: chart().x,
            anchor_y: chart().y,
            stretch_x: 0.7,
            stretch_y: 1.6,
            ..Default::default()
        };
        // The area belongs to the curve through every mapping.
        let Element::Shape(alone) =
            crate::selection::transform(&Element::Shape(shape.clone()), tf).unwrap()
        else {
            panic!()
        };
        let (was, is) = (area_polygons(&shape), area_polygons(&alone));
        assert!(!was.is_empty() && was.len() == is.len());
        for (p, q) in was.iter().flatten().zip(is.iter().flatten()) {
            let (x, y) = tf.point(p[0], p[1]);
            assert!(
                (x - q[0]).abs() < 0.1 && (y - q[1]).abs() < 0.1,
                "{p:?} {q:?}"
            );
        }
        // The chart being dragged: the same as after letting go.
        let ids = vec!["d".to_string(), "s".to_string()];
        let command = crate::selection::Command::Transform { transform: tf };
        let mut after = crate::selection::apply(&before, &ids, &command).unwrap();
        follow(&before, &mut after);
        assert_eq!(previewed(&before, |id| id == "d" || id == "s", tf), after);
        // Only what moves is handed back.
        let one = previewed(&before, |id| id == "s", tf);
        assert_eq!(one.iter().map(Element::id).collect::<Vec<_>>(), [Some("s")]);
    }

    #[test]
    fn charts_of_the_earlier_signal_diagram_are_converted_once() {
        let mut d = chart();
        d.s.insert(
            "signals".into(),
            json!([
                {"kind": "pulse", "amplitude": 1.5, "delay": 1.0, "scale": 1.0, "width": 2.0},
                {"kind": "dirac", "amplitude": 1.0, "delay": 4.0, "scale": 1.0},
                {"kind": "sine", "amplitude": 1.0, "delay": 0.0, "scale": 1.0, "period": 2.0, "phase": 90.0},
                {"kind": "square", "amplitude": 1.0, "delay": 0.5, "scale": 1.0, "width": 1.0, "period": 3.0}
            ]),
        );
        d.s.insert("signalSum".into(), json!(true));
        d.s.insert("signalLook".into(), json!(1));
        let mut els = vec![Element::Diagram(d)];
        assert!(adopt_inline(&mut els));
        let Element::Diagram(d) = &els[0] else {
            panic!()
        };
        assert!(!d.s.contains_key("signals") && !d.s.contains_key("signalSum"));
        let sigs: Vec<Signal> = els
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) => Signal::of(s),
                _ => None,
            })
            .collect();
        assert_eq!(sigs.len(), 4);
        assert_eq!(
            (sigs[0].form, sigs[0].t0, sigs[0].width, sigs[0].height),
            (Form::Rect, 1.0, 2.0, 1.5)
        );
        assert_eq!((sigs[1].form, sigs[1].t0), (Form::Dirac, 4.0));
        assert_eq!((sigs[2].form, sigs[2].period), (Form::Sine, Some(2.0)));
        assert!((sigs[2].t0.rem_euclid(2.0) - 1.5).abs() < 1e-9, "a cosine");
        assert_eq!(sigs[3].period, Some(3.0));
        assert!(els.iter().all(|e| match e {
            Element::Shape(s) => crate::sketch::Sketch::of(s).is_some(),
            _ => true,
        }));
        assert!(!adopt_inline(&mut els), "only once");
    }

    #[test]
    fn format_uses_a_true_minus() {
        assert_eq!(format_value(-0.5).replace(',', "."), "−0.5");
        assert_eq!(format_value(2.0), "2");
        assert_eq!(format_value(-0.0001), "0");
    }

    #[test]
    fn typed_equations_keep_one_name_and_do_not_integrate_across_undefined_samples() {
        let a = axes();
        let mut sh =
            Signal::new(Form::Equation, 0., 1.).shape(&a, "curve".into(), "BALLPOINT", 0, 2.);
        assert!(Signal::set_equation(&mut sh, &a, "x₁(t) = 1/t"));
        assert_eq!(equation(&sh), Some("x₁(t) = 1/t"));
        assert_eq!(formula_of(&sh, "t").as_deref(), Some("1/t"));
        assert_eq!(
            Signal::of(&sh)
                .unwrap()
                .integral_area(&a, Some(&sh), Some((-1., 1.))),
            None
        );
    }

    /// Over an angle one writes sin(ωt + π/4), not sin(2π·(ωt − 0.79)/6.28).
    #[test]
    fn a_sine_over_an_angle_is_written_with_its_phase_in_pi() {
        use std::f64::consts::PI;
        let sine = |period: f64, t0: f64| Signal {
            form: Form::Sine,
            t0,
            width: period,
            height: 1.0,
            base: 0.0,
            period: Some(period),
            from: None,
            to: None,
        };
        assert_eq!(sine(TAU, 0.0).formula("ωt"), "sin(ωt)");
        assert_eq!(sine(TAU, -PI / 4.0).formula("ωt"), "sin(ωt + π/4)");
        assert_eq!(sine(TAU, PI / 3.0).formula("x"), "sin(x − π/3)");
        assert_eq!(sine(TAU / 3.0, 0.0).formula("x"), "sin(3x)");
        assert_eq!(sine(TAU, 0.5).formula("x"), "sin(x − 0.5)");
        assert_eq!(sine(2.0, 0.0).formula("t"), "sin(π·t)");
        assert_eq!(sine(TAU, 0.0).editable_expr("x").unwrap(), "sin(x)");
        let typed = crate::plot_expression::Expression::parse("sin(ωt + π/2)").unwrap();
        assert!((typed.value(0.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn sine_and_rect_derive_clean_formulas_and_editable_expressions() {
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
        assert_eq!(sine.formula("t"), "2·sin(π·t)");
        let expr_str = sine.editable_expr("t").unwrap();
        let expr = crate::plot_expression::Expression::parse(&expr_str).unwrap();
        assert!((expr.value(0.5) - 2.0).abs() < 1e-6);

        let shifted = Signal {
            t0: 0.06,
            base: 1.,
            ..sine
        };
        let expr = crate::plot_expression::Expression::parse(&shifted.editable_expr("t").unwrap())
            .unwrap();
        assert!((expr.value(0.) - shifted.value(0., true)).abs() < 1e-6);
        let integral = shifted
            .integral_area(&axes(), None, Some((0.06, 1.06)))
            .unwrap();
        assert!((integral - 1. - 4. / std::f64::consts::PI).abs() < 1e-10);
        let cosine = Signal { t0: -0.5, ..sine };
        assert_eq!(cosine.formula("t"), "2·cos(π·t)");
    }

    #[test]
    fn shading_generates_clipped_hatch_lines_and_solid_polygons() {
        let a = axes();
        let rect = Signal {
            form: Form::Rect,
            t0: 1.0,
            width: 2.0,
            height: 1.5,
            base: 0.0,
            period: None,
            from: None,
            to: None,
        };
        let mut sh = rect.shape(&a, "s".into(), "BALLPOINT", 0, 2.0);
        set_shade(&mut sh, &a, Shade::Hatch, None);
        let p = paths(&sh).unwrap();
        // 1 branch curve + multiple diagonal hatch segments
        assert!(p.len() > 5, "expected hatch lines, got {}", p.len());

        set_shade(&mut sh, &a, Shade::Solid, Some((1.0, 2.0)));
        let polys = area_polygons(&sh);
        assert_eq!(polys.len(), 1);
        assert!(polys[0].len() >= 4);

        let area = rect.integral_area(&a, Some(&sh), None).unwrap();
        assert!(
            (area - 3.0).abs() < 1e-3,
            "rect area should be 3.0, got {area}"
        );
    }

    #[test]
    fn a_typed_formula_gets_room_but_does_not_flatten_the_chart() {
        let y = |source: &str| {
            let mut spec = crate::diagram::Spec::signal();
            (spec.y.min, spec.y.max, spec.y.step) = (-1., 2., 1.);
            Signal::include_formula(&mut spec, source);
            (spec.y.min, spec.y.max)
        };
        assert_eq!(y("1.5*sin(pi*t)"), (-2., 2.));
        assert_eq!(y("t/4"), (-1., 2.));
        // Steep: cut at the frame. Quite outside: brought into view.
        assert_eq!(y("9*t"), (-1., 2.));
        let (lo, hi) = y("sin(t)+8");
        assert!(lo <= -1. && hi >= 9., "{lo} {hi}");
        assert_eq!(y("sin("), (-1., 2.));
    }

    #[test]
    fn the_integral_of_a_formula_is_right_to_the_digits_shown() {
        let axes = axes();
        let sig = Signal::new(Form::Equation, 0., 1.);
        let mut shape = sig.shape(&axes, "a".into(), "BALLPOINT", -1, 2.);
        assert!(Signal::set_equation(&mut shape, &axes, "1.5*sin(pi*t)"));
        let v = sig
            .integral_area(&axes, Some(&shape), Some((0., 1.)))
            .unwrap();
        assert!((v - 3. / std::f64::consts::PI).abs() < 1e-6, "{v}");
        // A pole inside the range has no area, wherever it falls between the samples.
        assert!(Signal::set_equation(&mut shape, &axes, "1/(t-0.3337)"));
        let v = sig.integral_area(&axes, Some(&shape), Some((0., 1.)));
        assert_eq!(v, None);
    }

    /// User test 2026-12-23: while the period was dragged, edges of a pulse train became ramps. The times of the edges
    /// are computed (t0 + k·T) and rounding put some on the wrong side of the jump.
    #[test]
    fn the_edges_of_a_pulse_train_are_always_vertical() {
        let a = axes();
        let mut period = 0.31;
        while period < 4.0 {
            for (t0, share) in [(0.0, 0.5), (-0.37, 0.31), (1.234, 0.77)] {
                let mut s = Signal::new(Form::Rect, t0, 1.1);
                (s.period, s.width) = (Some(period), share * period);
                let (l, r) = a.x_range();
                for w in s.vertices(l, r).windows(2) {
                    let (dx, dy) = ((w[1][0] - w[0][0]).abs(), (w[1][1] - w[0][1]).abs());
                    assert!(dx < 1e-9 || dy < 1e-9, "T = {period}, t0 = {t0}: {w:?}");
                }
            }
            period += 0.0137;
        }
    }
}
