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
    Exp,
}

impl Form {
    /// All forms in menu order.
    pub const ALL: [Form; 8] = [
        Form::Rect,
        Form::Dirac,
        Form::Step,
        Form::Triangle,
        Form::Sine,
        Form::Saw,
        Form::Ramp,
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
            Self::Exp => "exp",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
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
            Self::Exp => "Exponential",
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

    /// Uses `width` (pulse length, ramp run, time constant).
    fn has_width(self) -> bool {
        matches!(self, Self::Rect | Self::Triangle | Self::Ramp | Self::Exp)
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
                // Exactly at a start the left limit belongs to the end of the period before.
                if !right && u.abs() < 1e-12 {
                    p
                } else {
                    u
                }
            }
            _ => u,
        }
    }

    /// Value at time `t`, the right or the left limit at a jump. Impulses have only their base.
    pub fn value(&self, t: f64, right: bool) -> f64 {
        let u = self.phase(t, right);
        let (b, h, w) = (self.base, self.height, self.width);
        match self.form {
            Form::Dirac => b,
            Form::Step => {
                if u > 0.0 || (u == 0.0 && right) {
                    b + h
                } else {
                    b
                }
            }
            Form::Rect => {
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
    fn knots(&self, lo: f64, hi: f64) -> Vec<f64> {
        let w = self.width;
        let offsets: &[f64] = match self.form {
            Form::Step | Form::Ramp | Form::Exp | Form::Saw | Form::Dirac => &[0.0],
            Form::Rect => &[0.0, w],
            Form::Triangle => &[0.0, w / 2.0, w],
            Form::Sine => &[],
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

    /// The drawn polyline (x, y, x, y, … in page points) on these axes: the shape's `p`.
    pub fn polyline(&self, axes: &Axes) -> Vec<f64> {
        let (lo, hi) = self.range(axes);
        self.vertices(lo, hi)
            .into_iter()
            .flat_map(|q| axes.page(q))
            .collect()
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
        self.store(shape);
        let p = self.polyline(axes);
        if p.len() >= 4 && p.iter().all(|v| v.is_finite()) {
            shape.p = p;
        }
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
        let (lo, hi) = self.range(axes);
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
            Form::Ramp => out.push((Role::Height, [self.t0 + w, b + h])),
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
        // The ends of the range (not for a single impulse).
        // The ends of the range (not for a single impulse), where the line starts and ends.
        if !(self.form == Form::Dirac && period.is_none()) {
            let first = self.from.is_none();
            let last = self.to.is_some();
            out.push((Role::Start, [lo, self.edge_value(lo, first)]));
            out.push((Role::End, [hi, self.edge_value(hi, last)]));
        }
        out.into_iter()
            .map(|(role, at)| Grip {
                role,
                at,
                point: axes.page(at),
            })
            .collect()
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
                if self.form == Form::Ramp {
                    s.width = (gt - self.t0).max(ux);
                }
                s.height = nonzero(gv - self.base, self.height);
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
            Form::Step | Form::Ramp | Form::Exp => s.period = None,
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
        s.sane()
    }

    /// Periodic on or off; on: twice the width as period (a square wave of half duty), over the whole axis.
    pub fn with_repeat(&self, on: bool, step: f64) -> Self {
        let mut s = *self;
        if !self.form.repeats() {
            return s;
        }
        if on {
            let w = if self.form == Form::Dirac {
                0.0
            } else {
                self.width
            };
            s.period = Some((2.0 * w).max(w + step.max(1e-6)));
            s.from = None;
            s.to = None;
        } else {
            s.period = None;
        }
        s.sane()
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
                _ => vec![("A", self.height)],
            },
            Role::Width => match self.form {
                Form::Exp => vec![("τ", self.width)],
                _ => vec![("Breite", self.width)],
            },
            Role::Period | Role::Repeat => vec![("T", self.period.unwrap_or(0.0))],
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

/// The axes of an x/y chart: from axis values to page points and back. Not for x/y/z charts and log axes.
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
        if s.kind != 0 || s.x_log || s.y_log || s.x.max <= s.x.min || s.y.max <= s.y.min {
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

/// The handle hit at a page point (`reach` page points), handles first, then the line itself ([`Role::Shift`]).
pub fn hit(shape: &Shape, axes: &Axes, x: f64, y: f64, reach: f64) -> Option<(Role, Point)> {
    let signal = Signal::of(shape)?;
    let best = signal
        .grips(axes)
        .into_iter()
        .map(|g| (g, (g.point[0] - x).hypot(g.point[1] - y)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((g, _)) = best {
        return Some((g.role, g.at));
    }
    let near = shape
        .p
        .as_chunks::<2>()
        .0
        .windows(2)
        .any(|w| crate::geom::seg_dist(x, y, w[0][0], w[0][1], w[1][0], w[1][1]) <= reach);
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
        let expected = signal.polyline(axes);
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
                let expected = signal.polyline(axes);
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
    changed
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

/// Paths of a signal shape as drawn, for impulses: each a shaft and an arrow head at its tip. `None` for the other
/// forms (they are drawn as their polyline).
pub fn paths(shape: &Shape) -> Option<Vec<Vec<Point>>> {
    if shape.k != KIND {
        return None;
    }
    let signal = Signal::of(shape)?;
    if signal.form != Form::Dirac {
        return None;
    }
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
    (!out.is_empty()).then_some(out)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;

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
}
