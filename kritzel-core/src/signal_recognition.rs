//! Recognizing a signal drawn into a coordinate system (user wish 2026-12-14: "draw a Dirac or a rectangle into it
//! and it is taken over"). Runs once when the pen lifts inside a chart, never per frame.
//!
//! The stroke is read in the chart's own units, scaled to screen points (so angles look as the user saw them, value
//! upward). A vertical line from the time axis is a Dirac impulse. A straight fit precedes a clean sine (told apart from
//! triangles by their sharp tips). Everything else is simplified to a few straight pieces, each level (H), vertical
//! (jump up U / down D) or sloped (rising u / falling d), and the sequence is matched: `H?UH` step, `H?UHDH?`
//! rectangle, `UHDHU…` square wave, `H?udH?` triangle, `udud…` triangle wave, `uDuD…` sawtooth, `H?u` ramp, `H?U`
//! and a falling curve an exponential decay. A loosely drawn sine comes last. Values snap to half steps (finer when
//! zoomed in); small strokes (labels such as "T" or "x(t)") and anything else stay handwriting.

use crate::signal::{Axes, Form, Signal};

type Point = [f64; 2];

/// Strokes smaller than this (screen points) are handwriting.
const MIN_SIZE: f64 = 30.0;
/// Snapping of recognized values: at least this many screen points apart.
const SNAP_PX: f64 = 12.0;
/// Curves lower than this (screen points) are handwriting: a row of small arches is a word.
const MIN_HEIGHT: f64 = 18.0;
/// How close (screen points) the end of a helper line comes to a curve or an axis.
const HELPER_REACH: f64 = 10.0;

/// What a stroke (x, y, pressure triples in page points) drawn into `axes` is, at this zoom. `None`: it stays ink.
pub fn recognize(points: &[f64], axes: &Axes, zoom: f64) -> Option<Signal> {
    let zoom = zoom.clamp(0.05, 50.0);
    let page: Vec<Point> = points
        .as_chunks::<3>()
        .0
        .iter()
        .map(|q| [q[0], q[1]])
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    if page.len() < 2 {
        return None;
    }
    let pad = 14.0 / zoom;
    let inside = page.iter().filter(|p| axes.contains(**p, pad)).count();
    if inside * 10 < page.len() * 9 {
        return None;
    }
    let [sx, sy] = axes.scale();
    let k = [sx * zoom, sy * zoom];
    // Axis units scaled to screen points, value upward.
    let pts: Vec<Point> = page
        .iter()
        .map(|p| {
            let a = axes.axis(*p);
            [a[0] * k[0], a[1] * k[1]]
        })
        .collect();
    let (lo, hi) = bounds(&pts);
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    if w.max(h) < MIN_SIZE {
        return None;
    }
    let unit = axes.unit(zoom, SNAP_PX);
    let ctx = Ctx {
        k,
        unit,
        axes,
        pts: &pts,
    };
    let signal = match dirac(&ctx) {
        Some(impulse) => impulse,
        None => {
            // Handwriting in a chart (a word, a label with loops) is no signal: it runs back against its own
            // direction (user test 2026-12-19, "always what the user means").
            if runs_back(&pts, w) {
                return None;
            }
            let signal = straight_line(&ctx)
                .or_else(|| sine(&ctx, true))
                .or_else(|| pieces(&ctx))
                .or_else(|| sine(&ctx, false))?;
            // A row of small arches ("mmm", "uuu") is a word, not a wave: a curve needs a height of its own,
            // otherwise snapping would invent one.
            if h < MIN_HEIGHT && !matches!(signal.form, Form::Line | Form::Ramp) {
                return None;
            }
            signal
        }
    };
    Some(signal.sane().fit_range(axes))
}

/// Whether a stroke (scaled units, value upward) goes back against its main direction by more than a quarter of its
/// width: the loops of handwriting. Steep parts (edges of pulses, the falling edge of a sawtooth) do not count.
fn runs_back(pts: &[Point], w: f64) -> bool {
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    let dir = if last[0] >= first[0] { 1.0 } else { -1.0 };
    let back: f64 = pts
        .windows(2)
        .map(|s| {
            let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            if dx.abs() > 0.5 * dy.abs() {
                (-dir * dx).max(0.0)
            } else {
                0.0
            }
        })
        .sum();
    back > 0.25 * w.max(MIN_SIZE)
}

/// Lines sharing an intercept may describe two sides of a region. Only
/// replace a line if both ends of the new stroke follow the old line.
pub fn retraces_line(old: &Signal, new: &Signal, axes: &Axes, zoom: f64) -> bool {
    let tolerance = (5. / (axes.scale()[1] * zoom.max(0.05))).min(axes.step_y() * 0.2);
    [new.t0, new.t0 + new.width]
        .iter()
        .all(|&t| (old.value(t, true) - new.value(t, true)).abs() <= tolerance)
}

/// A straight helper line drawn to read a value off a curve rather than a signal (user test 2026-12-19, "always
/// what the user means"): a vertical line from the time axis that ends on a curve and has no arrow head, a segment
/// that runs from an axis or a curve to a curve (the dashed lines of textbooks to t₁ or to the amplitude, a tangent
/// to the time axis), or any straight line drawn with a dashed pen. Such lines stay ink. `points`: the stroke (x, y,
/// pressure triples, page points) that `recognize` read as `found`; `curves`: the chart's signal shapes.
pub fn helper_line(
    points: &[f64],
    found: &Signal,
    axes: &Axes,
    curves: &[&crate::model::Shape],
    dashed: bool,
    zoom: f64,
) -> bool {
    if !matches!(found.form, Form::Dirac | Form::Line) {
        return false;
    }
    if dashed {
        return true;
    }
    let page: Vec<Point> = points
        .as_chunks::<3>()
        .0
        .iter()
        .map(|q| [q[0], q[1]])
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    let (Some(&a), Some(&b)) = (page.first(), page.last()) else {
        return false;
    };
    let zoom = zoom.clamp(0.05, 50.0);
    let reach = HELPER_REACH / zoom;
    // Beside or over the impulses of another signal stands a new impulse, not a line that reads off a value.
    let read =
        |s: &&&crate::model::Shape| found.form != Form::Dirac || crate::impulses::of(s).is_none();
    let on_curve =
        |p: Point| (curves.iter().filter(read)).any(|s| crate::signal::distance(s, p) <= reach);
    match found.form {
        Form::Dirac => {
            // The end away from the time axis.
            let tip = page
                .iter()
                .copied()
                .max_by(|p, q| axes.axis(*p)[1].abs().total_cmp(&axes.axis(*q)[1].abs()))
                .unwrap_or(b);
            !has_head(&page, axes, zoom) && on_curve(tip)
        }
        _ => {
            // A line across the whole axis is a line.
            if found.from.is_none() && found.to.is_none() {
                return false;
            }
            let [sx, sy] = axes.scale();
            let [zx, zy] = axes.origin();
            let on_axis = |p: Point| {
                let [t, v] = axes.axis(p);
                ((t - zx) * sx).abs() <= reach || ((v - zy) * sy).abs() <= reach
            };
            (on_curve(a) && (on_curve(b) || on_axis(b))) || (on_curve(b) && on_axis(a))
        }
    }
}

/// Whether a vertical stroke has an arrow head: points near its far end lie well beside its shaft.
fn has_head(page: &[Point], axes: &Axes, zoom: f64) -> bool {
    let [sx, sy] = axes.scale();
    let pts: Vec<Point> = page
        .iter()
        .map(|p| {
            let a = axes.axis(*p);
            [a[0] * sx * zoom, a[1] * sy * zoom]
        })
        .collect();
    let (lo, hi) = bounds(&pts);
    // The far end is the one farther from the time axis.
    head_at_far_end(&pts, hi[1].abs() >= lo[1].abs())
}

/// Whether an upright stroke (screen points, value upward) ends in an arrowhead at its far end (the top when `up`):
/// points there stand clearly beside the shaft.
fn head_at_far_end(pts: &[Point], up: bool) -> bool {
    let (lo, hi) = bounds(pts);
    let h = hi[1] - lo[1];
    if h <= 0.0 {
        return false;
    }
    let from_base = |p: &Point| if up { p[1] - lo[1] } else { hi[1] - p[1] };
    let mut shaft: Vec<f64> = pts
        .iter()
        .filter(|p| from_base(p) <= 0.65 * h)
        .map(|p| p[0])
        .collect();
    if shaft.is_empty() {
        return false;
    }
    shaft.sort_by(f64::total_cmp);
    let middle = shaft[shaft.len() / 2];
    let beside = (0.08 * h).max(6.0);
    pts.iter()
        .filter(|p| from_base(p) > 0.65 * h)
        .any(|p| (p[0] - middle).abs() > beside)
}

struct Ctx<'a> {
    /// Screen points per axis unit.
    k: Point,
    /// Snapping step in axis units.
    unit: Point,
    axes: &'a Axes,
    /// The stroke in scaled axis units.
    pts: &'a [Point],
}

impl Ctx<'_> {
    fn t(&self, x: f64) -> f64 {
        snap(x / self.k[0], self.unit[0])
    }
    fn v(&self, y: f64) -> f64 {
        snap(y / self.k[1], self.unit[1])
    }
    /// Where the time axis (value 0) lies, in scaled units, if it is in view.
    fn zero(&self) -> Option<f64> {
        let (y0, y1) = self.axes.y_range();
        (y0 <= 0.0 && y1 >= 0.0).then_some(0.0)
    }
    /// The drawn range: from the first to the last point, the whole axis when it covers most of it.
    fn range(&self, signal: &mut Signal) {
        let (a, b) = (self.pts[0][0], self.pts[self.pts.len() - 1][0]);
        let (a, b) = (a.min(b), a.max(b));
        let (x0, x1) = self.axes.x_range();
        let cover = (b - a) / self.k[0] / (x1 - x0);
        if signal.period.is_some() || (cover >= 0.8 && signal.form != Form::Rect) {
            signal.from = None;
            signal.to = None;
        } else {
            signal.from = Some(self.t(a));
            signal.to =
                (!matches!(signal.form, Form::Ramp | Form::Step | Form::Exp)).then(|| self.t(b));
        }
    }
}

fn snap(v: f64, unit: f64) -> f64 {
    let s = (v / unit).round() * unit;
    if s == 0.0 {
        0.0
    } else {
        s
    }
}

fn bounds(pts: &[Point]) -> (Point, Point) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in pts {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}

/// A vertical line from the time axis (an arrow head at its tip may be drawn in the same stroke).
fn dirac(c: &Ctx) -> Option<Signal> {
    let zero = c.zero()?;
    let (lo, hi) = bounds(c.pts);
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    if h < MIN_SIZE || w > 0.45 * h {
        return None;
    }
    let tol = 14.0;
    let up = if (lo[1] - zero).abs() <= tol {
        true
    } else if (hi[1] - zero).abs() <= tol {
        false
    } else {
        return None;
    };
    // Below the axis is where the numbers stand: a "1" written there starts a little below the axis and has no
    // arrowhead; an impulse downward starts on the axis or ends in a head (user test 2026-12-19).
    if !up && zero - hi[1] > 3.0 && !head_at_far_end(c.pts, false) {
        return None;
    }
    // The shaft: the part near the axis, away from a head.
    let shaft: Vec<f64> = c
        .pts
        .iter()
        .filter(|p| {
            let from_base = if up { p[1] - lo[1] } else { hi[1] - p[1] };
            from_base <= 0.65 * h
        })
        .map(|p| p[0])
        .collect();
    let (s_lo, s_hi) = shaft
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(*x), b.max(*x))
        });
    if shaft.is_empty() || s_hi - s_lo > (0.12 * h).max(8.0) {
        return None;
    }
    let mut xs = shaft;
    xs.sort_by(f64::total_cmp);
    let t = xs[xs.len() / 2];
    let height = c.v(if up { hi[1] } else { lo[1] });
    if height == 0.0 {
        return None;
    }
    Some(Signal {
        form: Form::Dirac,
        t0: c.t(t),
        width: c.unit[0],
        height,
        base: 0.0,
        period: None,
        from: None,
        to: None,
    })
}

/// A sine or cosine: the strict recognizer of held waves, or (last of all) the one for uneven hand-drawn waves.
fn sine(c: &Ctx, strict: bool) -> Option<Signal> {
    // The wave recognizers work in screen points of an unrotated, left-to-right page: give them the scaled units with
    // the value downward, like the page.
    let screen: Vec<[f64; 3]> = c.pts.iter().map(|p| [p[0], -p[1], 0.5]).collect();
    let wave = if strict {
        crate::curve_shapes::fit_wave(&screen)
    } else {
        crate::curve_shapes::fit_hand_wave(&screen)
    }?
    .left_to_right();
    if wave.slope.abs() > 0.15 {
        return None;
    }
    // One arch is no wave: an endless one would invent all the rest.
    let (lo, hi) = bounds(c.pts);
    if hi[0] - lo[0] < 0.8 * wave.period {
        return None;
    }
    // y_screen = middle + amplitude · sin(phase + 2π (x − start) / period), value = −y_screen.
    let period = wave.period / c.k[0];
    let t_start = wave.start / c.k[0];
    let base = -(wave.middle + wave.slope * (wave.end - wave.start) / 2.0) / c.k[1];
    let amplitude = wave.amplitude / c.k[1];
    // value = base + A·sin(phase + π + 2π (t − t_start)/T) = base + A·sin(2π (t − t0)/T).
    let t0 = t_start - (wave.phase + std::f64::consts::PI) / std::f64::consts::TAU * period;
    let ux = c.unit[0];
    let period = snap(period, ux).max(ux);
    // Quarter periods matter for a sine (sine or cosine): snap the shift to them when the step is coarser.
    let phase_unit = if period / 4.0 < ux { period / 4.0 } else { ux };
    let t0 = snap(t0.rem_euclid(period), phase_unit);
    let mut signal = Signal {
        form: Form::Sine,
        t0,
        width: period,
        height: c.v(amplitude * c.k[1]).max(c.unit[1]),
        base: c.v(base * c.k[1]),
        period: Some(period),
        from: None,
        to: None,
    };
    c.range(&mut signal);
    Some(signal)
}

/// Kind of a straight piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Level,
    Jump,
    Slope,
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    class: Class,
    /// Upward (jump or slope).
    up: bool,
    a: Point,
    b: Point,
    /// Raw points from `first` to `last` belong to it.
    first: usize,
    last: usize,
}

impl Piece {
    fn token(&self) -> char {
        match (self.class, self.up) {
            (Class::Level, _) => 'H',
            (Class::Jump, true) => 'U',
            (Class::Jump, false) => 'D',
            (Class::Slope, true) => 'u',
            (Class::Slope, false) => 'd',
        }
    }
}

/// Ramer–Douglas–Peucker: indices of the points kept.
fn simplify(pts: &[Point], eps: f64) -> Vec<usize> {
    fn rec(pts: &[Point], a: usize, b: usize, eps: f64, out: &mut Vec<usize>) {
        let (pa, pb) = (pts[a], pts[b]);
        let (mut best, mut at) = (0.0, a);
        for (i, p) in pts.iter().enumerate().take(b).skip(a + 1) {
            let d = crate::geom::seg_dist(p[0], p[1], pa[0], pa[1], pb[0], pb[1]);
            if d > best {
                best = d;
                at = i;
            }
        }
        if best > eps {
            rec(pts, a, at, eps, out);
            out.push(at);
            rec(pts, at, b, eps, out);
        }
    }
    let mut out = vec![0];
    if pts.len() > 1 {
        rec(pts, 0, pts.len() - 1, eps, &mut out);
        out.push(pts.len() - 1);
    }
    out
}

/// The stroke as level, jump and slope pieces, left to right, same pieces merged. `None` when it runs back.
fn pieces_of(pts: &[Point]) -> Option<Vec<Piece>> {
    let (lo, hi) = bounds(pts);
    let diag = (hi[0] - lo[0]).hypot(hi[1] - lo[1]);
    let eps = (0.035 * diag).clamp(3.5, 12.0);
    let mut keep = simplify(pts, eps);
    // Left to right.
    let reversed = pts[pts.len() - 1][0] < pts[0][0];
    let pts: Vec<Point> = if reversed {
        keep = keep.iter().rev().map(|i| pts.len() - 1 - i).collect();
        pts.iter().rev().copied().collect()
    } else {
        pts.to_vec()
    };
    let total: f64 = keep
        .windows(2)
        .map(|w| {
            let (a, b) = (pts[w[0]], pts[w[1]]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        })
        .sum();
    let mut list: Vec<Piece> = Vec::new();
    for w in keep.windows(2) {
        let (a, b) = (pts[w[0]], pts[w[1]]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-9 {
            continue;
        }
        let angle = dy.abs().atan2(dx.abs()).to_degrees();
        let class = if angle < 25.0 {
            Class::Level
        } else if angle > 72.0 {
            Class::Jump
        } else {
            Class::Slope
        };
        list.push(Piece {
            class,
            up: dy > 0.0,
            a,
            b,
            first: w[0],
            last: w[1],
        });
    }
    // Hooks where the pen lands or lifts: short end pieces of another kind.
    let short = (0.07 * total).max(6.0);
    while list.len() > 2 {
        let p = list[0];
        if (p.b[0] - p.a[0]).hypot(p.b[1] - p.a[1]) < short && p.token() != list[1].token() {
            list.remove(0);
        } else {
            break;
        }
    }
    while list.len() > 2 {
        let p = list[list.len() - 1];
        if (p.b[0] - p.a[0]).hypot(p.b[1] - p.a[1]) < short
            && p.token() != list[list.len() - 2].token()
        {
            list.pop();
        } else {
            break;
        }
    }
    // Merge neighbours of the same kind.
    let mut merged: Vec<Piece> = Vec::new();
    for p in list {
        match merged.last_mut() {
            Some(last) if last.token() == p.token() => {
                last.b = p.b;
                last.last = p.last;
            }
            _ => merged.push(p),
        }
    }
    // Levels and slopes run to the right; a jump may lean a little.
    let back = merged
        .iter()
        .any(|p| p.class != Class::Jump && p.b[0] < p.a[0] - 8.0);
    (!back && !merged.is_empty()).then_some(merged)
}

/// Mean value of the raw points of a piece.
fn level(pts: &[Point], p: &Piece) -> f64 {
    let run = &pts[p.first..=p.last];
    run.iter().map(|q| q[1]).sum::<f64>() / run.len() as f64
}

/// Time of a jump: the middle of its ends.
fn jump_t(p: &Piece) -> f64 {
    (p.a[0] + p.b[0]) / 2.0
}

/// How much the raw points of a slope bend like an S around its chord (a sine half wave bends about 0.14 of its height
/// one way in the first half and the other way in the second; a drawn straight line hardly).
fn bend(pts: &[Point], p: &Piece) -> f64 {
    let run = &pts[p.first.min(p.last)..=p.last.max(p.first)];
    let (a, b) = (p.a, p.b);
    let span = b[0] - a[0];
    let height = (b[1] - a[1]).abs().max(1e-9);
    if span.abs() < 1e-9 || run.len() < 4 {
        return 0.0;
    }
    let (mut first, mut second, mut n1, mut n2) = (0.0, 0.0, 0, 0);
    for q in run {
        let u = (q[0] - a[0]) / span;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let dev = q[1] - (a[1] + u * (b[1] - a[1]));
        if u < 0.5 {
            first += dev;
            n1 += 1;
        } else {
            second += dev;
            n2 += 1;
        }
    }
    if n1 == 0 || n2 == 0 {
        return 0.0;
    }
    (first / n1 as f64 - second / n2 as f64).abs() / height
}

/// How far the raw points of a slope lie to one side of its chord on average, relative to its height: the side of a
/// round arch (0.14), not of a tent.
fn bow(pts: &[Point], p: &Piece) -> f64 {
    let run = &pts[p.first.min(p.last)..=p.last.max(p.first)];
    let (dx, dy) = (p.b[0] - p.a[0], p.b[1] - p.a[1]);
    let chord = dx.hypot(dy);
    if chord < 1e-9 || run.len() < 4 {
        return 0.0;
    }
    let side: f64 = run
        .iter()
        .map(|q| ((q[1] - p.a[1]) * dx - (q[0] - p.a[0]) * dy) / chord)
        .sum();
    (side / run.len() as f64).abs() / chord
}

/// Spread of a list around its mean, relative to the mean.
fn uneven(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    values.iter().map(|v| (v - mean).abs()).fold(0.0, f64::max) / mean.abs().max(1e-9)
}

/// Step, rectangles, triangles, sawtooth, ramp and decay from the straight pieces.
fn pieces(c: &Ctx) -> Option<Signal> {
    let list = pieces_of(c.pts)?;
    let tokens: String = list.iter().map(Piece::token).collect();
    let lead = tokens.starts_with('H');
    let tail = tokens.ends_with('H') && tokens.len() > 1;
    let core_start = usize::from(lead);
    let core_end = list.len() - usize::from(tail);
    if core_start >= core_end {
        return None;
    }
    let core = &list[core_start..core_end];
    let core_tokens: String = core.iter().map(Piece::token).collect();
    // Points in left-to-right order, as the pieces index them.
    let pts: Vec<Point> = if c.pts[c.pts.len() - 1][0] < c.pts[0][0] {
        c.pts.iter().rev().copied().collect()
    } else {
        c.pts.to_vec()
    };
    let lead_level = lead.then(|| level(&pts, &list[0]));
    let tail_level = tail.then(|| level(&pts, &list[list.len() - 1]));
    let straight = |p: &Piece| bend(&pts, p) < 0.085;
    let mut signal = match core_tokens.as_str() {
        // Step: one jump and a level after it.
        "U" | "D" if tail => {
            let jump = core[0];
            let high = tail_level?;
            let base = lead_level.unwrap_or(jump.a[1]);
            // The level goes on where the jump ends; after a peak it is something else (a quick decay).
            if (jump.b[1] - high).abs() > 0.3 * (high - base).abs() {
                return decay(c, &pts, &list).map(|mut s| {
                    c.range(&mut s);
                    s
                });
            }
            Signal {
                form: Form::Step,
                t0: c.t(jump_t(&jump)),
                width: c.unit[0],
                height: c.v(high) - c.v(base),
                base: c.v(base),
                period: None,
                from: None,
                to: None,
            }
        }
        // A single pulse up or down.
        "UHD" | "DHU" => {
            let (rise, fall) = (core[0], core[2]);
            let high = level(&pts, &core[1]);
            let base = match (lead_level, tail_level) {
                (Some(a), Some(b)) => (a + b) / 2.0,
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => (rise.a[1] + fall.b[1]) / 2.0,
            };
            let (t0, t1) = (c.t(jump_t(&rise)), c.t(jump_t(&fall)));
            if t1 - t0 < c.unit[0] / 2.0 {
                return None;
            }
            Signal {
                form: Form::Rect,
                t0,
                width: t1 - t0,
                height: c.v(high) - c.v(base),
                base: c.v(base),
                period: None,
                from: None,
                to: None,
            }
        }
        // A triangle pulse.
        "ud" | "du" => {
            let (s1, s2) = (core[0], core[1]);
            // Round on both sides the same way: an arch, not a tent.
            let round = bow(&pts, &s1).min(bow(&pts, &s2)) > 0.035
                || bow(&pts, &s1) + bow(&pts, &s2) > 0.10;
            if !straight(&s1) || !straight(&s2) || round {
                return None;
            }
            let (start, apex, end) = (s1.a, s1.b, s2.b);
            let base = match (lead_level, tail_level) {
                (Some(a), Some(b)) => (a + b) / 2.0,
                _ => (start[1] + end[1]) / 2.0,
            };
            let width = end[0] - start[0];
            if width <= 0.0 || (apex[0] - (start[0] + end[0]) / 2.0).abs() > 0.3 * width {
                return None;
            }
            let t0 = c.t(start[0]);
            Signal {
                form: Form::Triangle,
                t0,
                width: (c.t(end[0]) - t0).max(c.unit[0]),
                height: c.v(apex[1]) - c.v(base),
                base: c.v(base),
                period: None,
                from: None,
                to: None,
            }
        }
        // A ramp: a flat leading level followed by one straight slope (e.g. 0 then rising).
        // A single straight slope without a leading level is handled by `straight_line` as `Form::Line`.
        "u" | "d" => {
            let s = core[0];
            if !straight(&s) || tail {
                return None;
            }
            let base = lead_level?;
            let t0 = c.t(s.a[0]);
            let t1 = c.t(s.b[0]);
            if t1 - t0 < c.unit[0] {
                return None;
            }
            // A corner one meant to draw: a flat part and a clear climb. Anything less is a line with a shaky hand.
            let (flat, rise) = (list[0].b[0] - list[0].a[0], (s.b[1] - s.a[1]).abs());
            let steep = rise.atan2((s.b[0] - s.a[0]).abs()).to_degrees();
            let (a, b) = (list[0].a, s.b);
            let corner = crate::geom::seg_dist(s.a[0], s.a[1], a[0], a[1], b[0], b[1]);
            if flat < 24.0 || rise < 24.0 || steep < 20.0 || corner < 0.08 * (b[0] - a[0]) {
                return None;
            }
            // The stroke itself follows the two parts (a low wave does not).
            let climb = (s.b[1] - base) / (s.b[0] - s.a[0]);
            let off: f64 = pts
                .iter()
                .map(|q| (q[1] - base - climb * (q[0] - s.a[0]).max(0.0)).abs())
                .sum();
            if off / pts.len() as f64 > (0.08 * rise).max(3.0) {
                return None;
            }
            Signal {
                form: Form::Ramp,
                t0,
                width: t1 - t0,
                height: c.v(s.b[1]) - c.v(base),
                base: c.v(base),
                period: None,
                from: None,
                to: None,
            }
        }
        _ => square(c, &pts, core, lead_level)
            .or_else(|| triangle_wave(c, &pts, core))
            .or_else(|| saw(c, &pts, core))
            .or_else(|| decay(c, &pts, &list))?,
    };
    if signal.height == 0.0 {
        return None;
    }
    c.range(&mut signal);
    Some(signal)
}

/// Jumps alternating up and down with levels between, at least three: a square wave.
fn square(c: &Ctx, pts: &[Point], core: &[Piece], lead_level: Option<f64>) -> Option<Signal> {
    let jumps: Vec<&Piece> = core.iter().filter(|p| p.class == Class::Jump).collect();
    if jumps.len() < 3 || core.iter().any(|p| p.class == Class::Slope) {
        return None;
    }
    // Strictly jump, level, jump, …, alternating up and down.
    for (i, p) in core.iter().enumerate() {
        if (p.class == Class::Jump) != (i % 2 == 0) {
            return None;
        }
    }
    if jumps.windows(2).any(|w| w[0].up == w[1].up) {
        return None;
    }
    let rises: Vec<f64> = jumps.iter().filter(|j| j.up).map(|j| jump_t(j)).collect();
    let falls: Vec<f64> = jumps.iter().filter(|j| !j.up).map(|j| jump_t(j)).collect();
    let periods: Vec<f64> = if rises.len() >= 2 {
        rises.windows(2).map(|w| w[1] - w[0]).collect()
    } else {
        falls.windows(2).map(|w| w[1] - w[0]).collect()
    };
    if periods.is_empty() || uneven(&periods) > 0.35 {
        return None;
    }
    let period = periods.iter().sum::<f64>() / periods.len() as f64;
    let widths: Vec<f64> = rises
        .iter()
        .filter_map(|r| falls.iter().find(|f| **f > *r).map(|f| f - r))
        .collect();
    let width = if widths.is_empty() {
        period / 2.0
    } else {
        widths.iter().sum::<f64>() / widths.len() as f64
    };
    // Levels after a rise are high, after a fall low.
    let (mut high, mut low) = (Vec::new(), Vec::new());
    for (i, p) in core.iter().enumerate() {
        if p.class == Class::Level && i > 0 {
            if core[i - 1].up {
                high.push(level(pts, p));
            } else {
                low.push(level(pts, p));
            }
        }
    }
    if let Some(l) = lead_level {
        if core[0].up {
            low.push(l);
        } else {
            high.push(l);
        }
    }
    let mean = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    let high = mean(&high).or_else(|| jumps.iter().find(|j| j.up).map(|j| j.b[1]))?;
    let low = mean(&low).or_else(|| jumps.iter().find(|j| j.up).map(|j| j.a[1]))?;
    let first_rise = rises
        .first()
        .copied()
        .or_else(|| falls.first().map(|f| f - width))?;
    let ux = c.unit[0];
    let period = snap(period / c.k[0], ux).max(2.0 * ux);
    let width = snap(width / c.k[0], ux).clamp(ux, period - ux);
    Some(Signal {
        form: Form::Rect,
        t0: c.t(first_rise),
        width,
        height: c.v(high) - c.v(low),
        base: c.v(low),
        period: Some(period),
        from: None,
        to: None,
    })
}

/// Straight slopes alternating up and down, at least three: a triangle wave without gaps.
fn triangle_wave(c: &Ctx, pts: &[Point], core: &[Piece]) -> Option<Signal> {
    if core.len() < 3
        || core.iter().any(|p| p.class != Class::Slope)
        || core.windows(2).any(|w| w[0].up == w[1].up)
        || core.iter().any(|p| bend(pts, p) >= 0.085)
    {
        return None;
    }
    let halves: Vec<f64> = core.iter().map(|p| p.b[0] - p.a[0]).collect();
    if uneven(&halves) > 0.4 {
        return None;
    }
    let half = halves.iter().sum::<f64>() / halves.len() as f64;
    let corners: Vec<Point> = std::iter::once(core[0].a)
        .chain(core.iter().map(|p| p.b))
        .collect();
    // A corner is low when the slope after it rises (or the one before it falls).
    let low_at = |i: usize| {
        if i < core.len() {
            core[i].up
        } else {
            !core[i - 1].up
        }
    };
    let lows: Vec<f64> = (0..corners.len())
        .filter(|i| low_at(*i))
        .map(|i| corners[i][1])
        .collect();
    let highs: Vec<f64> = (0..corners.len())
        .filter(|i| !low_at(*i))
        .map(|i| corners[i][1])
        .collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let first_low = if core[0].up {
        corners[0][0]
    } else {
        corners[0][0] - half
    };
    let ux = c.unit[0];
    let period = snap(2.0 * half / c.k[0], ux).max(ux);
    Some(Signal {
        form: Form::Triangle,
        t0: c.t(first_low),
        width: period,
        height: c.v(mean(&highs)) - c.v(mean(&lows)),
        base: c.v(mean(&lows)),
        period: Some(period),
        from: None,
        to: None,
    })
}

/// Slopes one way and jumps back the other, alternating: a sawtooth.
fn saw(c: &Ctx, pts: &[Point], core: &[Piece]) -> Option<Signal> {
    let slopes: Vec<&Piece> = core.iter().filter(|p| p.class == Class::Slope).collect();
    let jumps: Vec<&Piece> = core.iter().filter(|p| p.class == Class::Jump).collect();
    if slopes.len() < 2
        || jumps.is_empty()
        || slopes.len() + jumps.len() != core.len()
        || core.windows(2).any(|w| w[0].class == w[1].class)
    {
        return None;
    }
    let rising = slopes[0].up;
    if slopes.iter().any(|s| s.up != rising)
        || jumps.iter().any(|j| j.up == rising)
        || slopes.iter().any(|s| bend(pts, s) >= 0.085)
    {
        return None;
    }
    let drops: Vec<f64> = jumps.iter().map(|j| jump_t(j)).collect();
    let runs: Vec<f64> = slopes.iter().map(|s| s.b[0] - s.a[0]).collect();
    let period = if drops.len() >= 2 {
        let d: Vec<f64> = drops.windows(2).map(|w| w[1] - w[0]).collect();
        if uneven(&d) > 0.35 {
            return None;
        }
        d.iter().sum::<f64>() / d.len() as f64
    } else {
        runs.iter().sum::<f64>() / runs.len() as f64
    };
    let starts: Vec<f64> = slopes.iter().map(|s| s.a[1]).collect();
    let ends: Vec<f64> = slopes.iter().map(|s| s.b[1]).collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (from, to) = (mean(&starts), mean(&ends));
    let ux = c.unit[0];
    let period = snap(period / c.k[0], ux).max(ux);
    Some(Signal {
        form: Form::Saw,
        t0: c.t(drops[0]),
        width: period,
        height: c.v(to) - c.v(from),
        base: c.v(from),
        period: Some(period),
        from: None,
        to: None,
    })
}

/// A jump up and then a falling, flattening curve: an exponential decay.
fn decay(c: &Ctx, pts: &[Point], list: &[Piece]) -> Option<Signal> {
    let jump = list.iter().position(|p| p.class == Class::Jump && p.up)?;
    if list[..jump].iter().any(|p| p.class != Class::Level) {
        return None;
    }
    let rest = &list[jump + 1..];
    if rest.is_empty()
        || !rest
            .iter()
            .all(|p| p.class == Class::Level || (p.class == Class::Slope && !p.up))
        || !rest.iter().any(|p| p.class == Class::Slope)
    {
        return None;
    }
    let top = list[jump].b;
    let run = &pts[list[jump].last..];
    let tail_n = (run.len() / 6).max(1);
    let base = run[run.len() - tail_n..].iter().map(|q| q[1]).sum::<f64>() / tail_n as f64;
    let height = top[1] - base;
    if height < MIN_SIZE / 2.0 {
        return None;
    }
    // τ: where the curve has fallen to 1/e of its height.
    let target = base + height / std::f64::consts::E;
    let t_jump = jump_t(&list[jump]);
    let at = run.iter().find(|q| q[1] <= target)?;
    let tau = at[0] - t_jump;
    if tau <= 0.0 {
        return None;
    }
    // The curve must look like a decay: compare with the model.
    let err = run
        .iter()
        .filter(|q| q[0] >= t_jump)
        .map(|q| (q[1] - (base + height * (-(q[0] - t_jump) / tau).exp())).powi(2))
        .sum::<f64>()
        / run.len() as f64;
    if err.sqrt() > 0.12 * height {
        return None;
    }
    let lead = list[..jump].first().map(|p| level(pts, p));
    let base_level = lead.unwrap_or(base);
    let ux = c.unit[0];
    Some(Signal {
        form: Form::Exp,
        t0: c.t(t_jump),
        width: snap(tau / c.k[0], ux / 2.0).max(ux / 2.0),
        height: c.v(top[1]) - c.v(base_level),
        base: c.v(base_level),
        period: None,
        from: None,
        to: None,
    })
}

/// A straight line or horizontal constant drawn anywhere inside the chart (any slope up to ~78°, any vertical
/// offset). A stroke covering most of the x-axis defaults to a full line (`from`/`to` = `None`); a shorter one
/// defaults to a point-to-point segment (`from`/`to` = drawn endpoints).
fn straight_line(c: &Ctx) -> Option<Signal> {
    if c.pts.len() < 2 {
        return None;
    }
    let reversed = c.pts[c.pts.len() - 1][0] < c.pts[0][0];
    let pts: Vec<Point> = if reversed {
        c.pts.iter().rev().copied().collect()
    } else {
        c.pts.to_vec()
    };
    let mut a = pts[0];
    let mut b = pts[pts.len() - 1];
    // A brief hook at lift-off can tilt the entire chord. Only smooth the two
    // tips when the interior stays in a narrow horizontal band.
    if pts.len() >= 12 && b[0] - a[0] >= 48. {
        let inner = &pts[2..pts.len() - 2];
        let (lo, hi) = bounds(inner);
        let level = (lo[1] + hi[1]) * 0.5;
        if hi[1] - lo[1] <= 5. && pts.iter().all(|p| (p[1] - level).abs() <= 8.) {
            a[1] = level;
            b[1] = level;
        }
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let chord = dx.hypot(dy);
    if dx < MIN_SIZE * 0.7 || chord < MIN_SIZE {
        return None;
    }
    let angle = dy.abs().atan2(dx).to_degrees();
    // Vertical lines stay ink (boundary markers) or were already recognized as Dirac impulses.
    if angle > 78.0 {
        return None;
    }
    // Small horizontal bars (e.g. a minus sign or the top of a "T" label) stay ink.
    if angle < 10.0 && chord < 36.0 {
        return None;
    }
    // Must move steadily forward without loops or scribbles.
    let mut path_len = 0.0;
    let mut max_x = a[0];
    for w in pts.windows(2) {
        if w[1][0] < max_x - 8.0 {
            return None;
        }
        max_x = max_x.max(w[1][0]);
        path_len += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
    }
    if path_len > chord * 1.15 {
        return None;
    }
    // Every point must lie close to the straight chord.
    let tol = (0.065 * chord).clamp(if dy == 0. && dx >= 48. { 8. } else { 4.5 }, 12.0);
    let max_dev = pts
        .iter()
        .map(|p| crate::geom::seg_dist(p[0], p[1], a[0], a[1], b[0], b[1]))
        .fold(0.0_f64, f64::max);
    // At high zoom a long, nearly straight stroke routinely exceeds the pixel cap.
    // Fit the interior independently of the tips. A narrow residual band and a
    // small path excess keep corners and real oscillations out of the line fit.
    if max_dev > tol {
        if chord < 160. || path_len > chord * 1.08 || max_dev > chord * 0.065 {
            return None;
        }
        let residual = |p: &Point| ((p[1] - a[1]) * dx - (p[0] - a[0]) * dy) / chord;
        let mean = pts.iter().map(residual).sum::<f64>() / pts.len() as f64;
        let variance = pts
            .iter()
            .map(|p| (residual(p) - mean).powi(2))
            .sum::<f64>()
            / pts.len() as f64;
        if variance.sqrt() > chord * 0.019 {
            return None;
        }
    }
    let t_a = c.t(a[0]);
    let t_b = c.t(b[0]);
    if t_b - t_a < c.unit[0] {
        return None;
    }
    // How it runs as a whole decides between a constant and a slope, not where the tips happen to be.
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p[0]).sum::<f64>() / n;
    let my = pts.iter().map(|p| p[1]).sum::<f64>() / n;
    let (mut sxx, mut sxy) = (0.0, 0.0);
    for p in &pts {
        let ex = p[0] - mx;
        sxx += ex * ex;
        sxy += ex * (p[1] - my);
    }
    let m = if sxx > 1e-9 { sxy / sxx } else { dy / dx };
    let (va, vb) = if m.abs().atan().to_degrees() < 8.5 {
        // Horizontal constant: snap to the mean value so a slightly tilted hand stroke becomes exact y = c.
        let v = c.v(my);
        (v, v)
    } else {
        // Least-squares fit so landing/lifting tremors at the ends do not skew the slope.
        let ya = my + m * (a[0] - mx);
        let yb = my + m * (b[0] - mx);
        (c.v(ya), c.v(yb))
    };
    let (x0, x1) = c.axes.x_range();
    let cover = (b[0] - a[0]) / c.k[0] / (x1 - x0);
    // A level drawn from the origin across most of the positive side is often just
    // short of the last tick. Preserve shorter strokes and interior segments.
    let long_level = va == vb && cover >= 0.70 && (t_a == 0.0 || t_b == 0.0);
    let (from, to) = if cover >= 0.75 || long_level {
        (None, None)
    } else {
        (Some(t_a), Some(t_b))
    };
    Some(Signal {
        form: Form::Line,
        t0: t_a,
        width: t_b - t_a,
        height: vb - va,
        base: va,
        period: None,
        from,
        to,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Diagram;

    fn axes() -> Axes {
        Axes::of(&chart()).unwrap()
    }

    fn chart() -> Diagram {
        let mut s = serde_json::Map::new();
        crate::diagram::Spec::signal().write_into(&mut s);
        Diagram {
            id: "d".into(),
            x: 100.0,
            y: 100.0,
            w: 420.0,
            h: 240.0,
            rot: None,
            s,
            extra: Default::default(),
        }
    }

    /// A stroke through axis points, sampled every few page points with a little wobble like a hand.
    fn stroke(a: &Axes, corners: &[Point], wobble: f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut n = 0u32;
        for w in corners.windows(2) {
            let (p, q) = (a.page(w[0]), a.page(w[1]));
            let len = (q[0] - p[0]).hypot(q[1] - p[1]);
            let steps = (len / 3.0).ceil().max(1.0) as usize;
            for i in 0..steps {
                let u = i as f64 / steps as f64;
                n += 1;
                let jitter = wobble * ((n as f64 * 1.7).sin() + (n as f64 * 0.37).cos() * 0.5);
                out.extend([
                    p[0] + u * (q[0] - p[0]) + jitter * 0.3,
                    p[1] + u * (q[1] - p[1]) + jitter,
                    0.5,
                ]);
            }
        }
        let last = a.page(corners[corners.len() - 1]);
        out.extend([last[0], last[1], 0.5]);
        out
    }

    fn curve(a: &Axes, f: impl Fn(f64) -> f64, from: f64, to: f64) -> Vec<f64> {
        (0..=200)
            .flat_map(|i| {
                let t = from + (to - from) * i as f64 / 200.0;
                let p = a.page([t, f(t)]);
                [p[0], p[1], 0.5]
            })
            .collect()
    }

    #[test]
    fn a_vertical_line_from_the_axis_is_a_dirac_impulse() {
        let a = axes();
        let s = recognize(&stroke(&a, &[[2.05, 0.05], [1.95, 1.4]], 0.6), &a, 1.0).unwrap();
        assert_eq!((s.form, s.t0, s.height), (Form::Dirac, 2.0, 1.5));
        // With an arrow head in the same stroke.
        let headed = stroke(
            &a,
            &[
                [3.0, 0.0],
                [3.0, 2.0],
                [2.85, 1.75],
                [3.0, 2.0],
                [3.15, 1.75],
            ],
            0.4,
        );
        let s = recognize(&headed, &a, 1.0).unwrap();
        assert_eq!((s.form, s.t0, s.height), (Form::Dirac, 3.0, 2.0));
        // Downwards.
        let s = recognize(&stroke(&a, &[[1.0, 0.0], [1.0, -1.0]], 0.3), &a, 1.0).unwrap();
        assert_eq!((s.form, s.height), (Form::Dirac, -1.0));
    }

    #[test]
    fn up_across_down_is_a_rectangle_pulse() {
        let a = axes();
        let ink = stroke(
            &a,
            &[
                [0.0, 0.05],
                [0.95, 0.0],
                [1.05, 1.1],
                [2.1, 1.0],
                [2.0, -0.05],
                [3.0, 0.0],
            ],
            0.8,
        );
        let s = recognize(&ink, &a, 1.0).unwrap();
        assert_eq!(
            (s.form, s.t0, s.width, s.height, s.base, s.period),
            (Form::Rect, 1.0, 1.0, 1.0, 0.0, None)
        );
        assert_eq!((s.from, s.to), (Some(0.0), Some(3.0)));
        // Only the pulse itself.
        let s = recognize(
            &stroke(&a, &[[1.0, 0.0], [1.0, 1.5], [3.0, 1.5], [3.0, 0.0]], 0.5),
            &a,
            1.0,
        )
        .unwrap();
        assert_eq!(
            (s.form, s.t0, s.width, s.height),
            (Form::Rect, 1.0, 2.0, 1.5)
        );
    }

    #[test]
    fn several_pulses_are_a_square_wave() {
        let a = axes();
        let mut corners = vec![[-1.0, 0.0]];
        for k in 0..3 {
            let t = k as f64 * 2.0;
            corners.extend([[t, 0.0], [t, 1.0], [t + 1.0, 1.0], [t + 1.0, 0.0]]);
        }
        corners.push([6.0, 0.0]);
        let s = recognize(&stroke(&a, &corners, 0.7), &a, 1.0).unwrap();
        assert_eq!(
            (s.form, s.width, s.height, s.period),
            (Form::Rect, 1.0, 1.0, Some(2.0))
        );
        assert_eq!(s.t0.rem_euclid(2.0), 0.0);
        assert_eq!((s.from, s.to), (None, None), "covers the axis");
    }

    #[test]
    fn a_jump_to_a_level_is_a_step() {
        let a = axes();
        let s = recognize(
            &stroke(&a, &[[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0], [5.5, 1.0]], 0.6),
            &a,
            1.0,
        )
        .unwrap();
        assert_eq!(
            (s.form, s.t0, s.height, s.base),
            (Form::Step, 1.0, 1.0, 0.0)
        );
    }

    #[test]
    fn tents_are_triangles_and_teeth_a_sawtooth() {
        let a = axes();
        let tent = stroke(
            &a,
            &[[0.0, 0.0], [1.0, 0.0], [2.0, 1.5], [3.0, 0.0], [4.0, 0.0]],
            0.5,
        );
        let s = recognize(&tent, &a, 1.0).unwrap();
        assert_eq!(
            (s.form, s.t0, s.width, s.height),
            (Form::Triangle, 1.0, 2.0, 1.5)
        );
        let zig = stroke(
            &a,
            &[
                [0.0, 0.0],
                [1.0, 1.0],
                [2.0, 0.0],
                [3.0, 1.0],
                [4.0, 0.0],
                [5.0, 1.0],
            ],
            0.4,
        );
        let s = recognize(&zig, &a, 1.0).unwrap();
        assert_eq!(
            (s.form, s.period, s.height),
            (Form::Triangle, Some(2.0), 1.0)
        );
        let teeth = stroke(
            &a,
            &[
                [0.0, 0.0],
                [2.0, 1.0],
                [2.0, 0.0],
                [4.0, 1.0],
                [4.0, 0.0],
                [6.0, 1.0],
            ],
            0.4,
        );
        let s = recognize(&teeth, &a, 1.0).unwrap();
        assert_eq!(
            (s.form, s.period, s.height, s.base),
            (Form::Saw, Some(2.0), 1.0, 0.0)
        );
    }

    #[test]
    fn a_slope_from_the_axis_is_a_ramp_and_a_decay_an_exponential() {
        let a = axes();
        let ramp = stroke(&a, &[[-1.0, 0.0], [0.0, 0.0], [4.0, 2.0]], 0.4);
        let s = recognize(&ramp, &a, 1.0).unwrap();
        assert_eq!(
            (s.form, s.t0, s.width, s.height),
            (Form::Ramp, 0.0, 4.0, 2.0)
        );
        let mut decay = stroke(&a, &[[-1.0, 0.0], [0.0, 0.0], [0.0, 1.8]], 0.3);
        decay.extend(curve(&a, |t| 1.8 * (-t / 1.0).exp(), 0.0, 5.5));
        let s = recognize(&decay, &a, 1.0).unwrap();
        assert_eq!((s.form, s.t0), (Form::Exp, 0.0));
        assert!((s.width - 1.0).abs() <= 0.25, "{}", s.width);
    }

    #[test]
    fn a_drawn_ramp_extends_to_the_frame_but_a_pulse_is_finite() {
        let a = axes();
        let ramp = recognize(&stroke(&a, &[[-1., 0.], [0., 0.], [1., 1.]], 0.1), &a, 1.).unwrap();
        assert_eq!((ramp.form, ramp.to), (Form::Ramp, None));
        let pulse = recognize(
            &stroke(&a, &[[0., 0.], [0., 1.], [1., 1.], [1., 0.]], 0.1),
            &a,
            1.,
        )
        .unwrap();
        assert_eq!(pulse.to, Some(1.));
    }

    #[test]
    fn long_pen_drift_is_not_a_periodic_signal_even_when_zoomed_in() {
        let a = axes();
        for zoom in [1., 3., 6.] {
            for slope in [0., 0.24] {
                let ink = curve(&a, |x| 0.5 + slope * x + 0.08 * (x * 1.6).sin(), -0.8, 5.5);
                let line = recognize(&ink, &a, zoom).unwrap();
                assert_eq!(line.form, Form::Line);
                assert_eq!(line.height == 0., slope == 0.);
            }
            let wave = curve(&a, |x| 0.5 + 0.45 * (x * 2.8).sin(), -0.8, 5.5);
            assert_eq!(recognize(&wave, &a, zoom).unwrap().form, Form::Sine);
        }
    }

    #[test]
    fn chart_intent_constant_with_lift_hook_in_either_direction() {
        let a = axes();
        for ends in [[[0., 1.], [1.5, 1.]], [[1.5, 1.], [0., 1.]]] {
            let mut ink = stroke(&a, &ends, 0.5);
            let last = ink.len() - 2;
            ink[last] += 7.;
            let s = recognize(&ink, &a, 1.).unwrap();
            assert_eq!(
                (s.form, s.height, s.base, s.to),
                (Form::Line, 0., 1., Some(1.5))
            );
        }
    }

    #[test]
    fn straight_lines_and_constants_are_recognized_anywhere_in_the_chart() {
        let a = axes();
        // Horizontal constant (slightly tilted by hand): snaps flat.
        let flat = recognize(&stroke(&a, &[[0.0, 1.48], [3.0, 1.54]], 0.4), &a, 1.0).unwrap();
        assert_eq!((flat.form, flat.height, flat.base), (Form::Line, 0.0, 1.5));
        assert_eq!((flat.from, flat.to), (Some(0.0), Some(3.0)));
        // Long constant covering most of the axis defaults to full-axis.
        let full_flat = recognize(&stroke(&a, &[[-0.8, 1.0], [5.5, 1.0]], 0.3), &a, 1.0).unwrap();
        assert_eq!(
            (
                full_flat.form,
                full_flat.height,
                full_flat.base,
                full_flat.from,
                full_flat.to
            ),
            (Form::Line, 0.0, 1.0, None, None)
        );
        // Slanted line not starting on y = 0 (previously rejected).
        let slanted = recognize(&stroke(&a, &[[0.0, 1.0], [3.0, 2.0]], 0.4), &a, 1.0).unwrap();
        assert_eq!(
            (
                slanted.form,
                slanted.t0,
                slanted.width,
                slanted.height,
                slanted.base
            ),
            (Form::Line, 0.0, 3.0, 1.0, 1.0)
        );
        assert_eq!((slanted.from, slanted.to), (Some(0.0), Some(3.0)));
        // Shallow slanted line (angle < 25°, previously classified as Level and rejected).
        let shallow = recognize(&stroke(&a, &[[0.0, 0.5], [4.0, 1.0]], 0.3), &a, 1.0).unwrap();
        assert_eq!(shallow.form, Form::Line);
        assert!((shallow.height - 0.5).abs() < 1e-6);
        // Falling line from (0, 2) to (2, 0).
        let falling = recognize(&stroke(&a, &[[0.0, 2.0], [2.0, 0.0]], 0.3), &a, 1.0).unwrap();
        assert_eq!(
            (falling.form, falling.base, falling.height),
            (Form::Line, 2.0, -2.0)
        );
        // Formula formatting for constants and lines.
        assert_eq!(flat.formula("t"), "1.5");
        assert_eq!(falling.formula("t"), "−t + 2");
        assert_eq!(falling.editable_expr("t").as_deref(), Some("-t+2"));
    }

    #[test]
    fn a_sine_is_a_sine_with_round_values() {
        let a = axes();
        let ink = curve(&a, |t| (std::f64::consts::TAU * t / 2.0).sin(), -1.0, 6.0);
        let s = recognize(&ink, &a, 1.0).unwrap();
        assert_eq!(s.form, Form::Sine);
        assert_eq!((s.period, s.height, s.base), (Some(2.0), 1.0, 0.0));
        assert!(s.t0.rem_euclid(2.0).abs() < 1e-9, "{}", s.t0);
        // A cosine is a sine a quarter period earlier.
        let ink = curve(&a, |t| (std::f64::consts::TAU * t / 2.0).cos(), -1.0, 6.0);
        let s = recognize(&ink, &a, 1.0).unwrap();
        assert!((s.t0.rem_euclid(2.0) - 1.5).abs() < 1e-9, "{}", s.t0);
    }

    #[test]
    fn labels_scribbles_and_strokes_outside_stay_ink() {
        let a = axes();
        // A small "T" label.
        assert!(recognize(&stroke(&a, &[[2.0, 1.6], [2.3, 1.6]], 0.2), &a, 1.0).is_none());
        // Outside the plot.
        let outside: Vec<f64> = (0..40)
            .flat_map(|i| [20.0 + i as f64 * 3.0, 20.0, 0.5])
            .collect();
        assert!(recognize(&outside, &a, 1.0).is_none());
        // A loop.
        let ring = curve(&a, |_| 0.0, 0.0, 0.0);
        assert!(recognize(&ring, &a, 1.0).is_none());
        let circle: Vec<f64> = (0..=60)
            .flat_map(|i| {
                let u = std::f64::consts::TAU * i as f64 / 60.0;
                let p = a.page([2.5 + u.cos(), 0.8 + 0.8 * u.sin()]);
                [p[0], p[1], 0.5]
            })
            .collect();
        assert!(recognize(&circle, &a, 1.0).is_none());
        // A vertical line that does not start at the axis (a marker line).
        assert!(recognize(&stroke(&a, &[[4.0, 0.6], [4.0, 1.9]], 0.2), &a, 1.0).is_none());
    }

    /// User test 2026-12-19: a "1" written as a number under the time axis became a negative impulse. An impulse
    /// downward starts on the axis or ends in an arrowhead.
    #[test]
    fn a_one_written_under_the_axis_is_no_impulse() {
        let a = axes();
        let zero = a.page([2.0, 0.0]);
        let page = |pts: &[[f64; 2]]| -> Vec<f64> {
            pts.iter()
                .flat_map(|p| [zero[0] + p[0], zero[1] + p[1], 0.5])
                .collect()
        };
        // Flag and shaft, 34 points tall, its top 7 points below the axis.
        let one = page(&[
            [-5.0, 12.0],
            [0.0, 7.0],
            [0.0, 20.0],
            [0.0, 30.0],
            [0.0, 41.0],
        ]);
        assert!(recognize(&one, &a, 1.0).is_none());
        // From the axis down: an impulse, with or without head; with a head also when started a little below.
        let shaft = page(&[[0.0, 0.0], [0.0, 20.0], [0.0, 40.0]]);
        assert_eq!(
            recognize(&shaft, &a, 1.0).map(|s| s.form),
            Some(Form::Dirac)
        );
        let headed = page(&[
            [0.0, 7.0],
            [0.0, 41.0],
            [-6.0, 32.0],
            [0.0, 41.0],
            [6.0, 32.0],
        ]);
        let impulse = recognize(&headed, &a, 1.0).expect("an impulse with a head");
        assert!(impulse.form == Form::Dirac && impulse.height < 0.0);
    }

    /// User test 2026-12-19: a word written into a chart became a triangle signal.
    #[test]
    fn words_written_into_a_chart_stay_ink() {
        let a = axes();
        let o = a.page([1.0, 0.6]);
        // "mmm": a row of arches 9 points high, moving steadily to the right.
        let arches: Vec<f64> = (0..=200)
            .flat_map(|i| {
                let u = f64::from(i) / 200.0;
                let x = o[0] + 110.0 * u;
                [
                    x,
                    o[1] - 9.0 * (u * 7.0 * std::f64::consts::TAU).sin().abs(),
                    0.5,
                ]
            })
            .collect();
        assert!(recognize(&arches, &a, 1.0).is_none());
        // "eee": loops that run back, 22 points high.
        let loops: Vec<f64> = (0..=240)
            .flat_map(|i| {
                let u = f64::from(i) / 240.0;
                let turn = u * 4.0 * std::f64::consts::TAU;
                [
                    o[0] + 140.0 * u + 12.0 * turn.cos(),
                    o[1] - 11.0 * turn.sin(),
                    0.5,
                ]
            })
            .collect();
        assert!(recognize(&loops, &a, 1.0).is_none());
        // A real sine of the same width is still one.
        let sine = curve(&a, |t| (std::f64::consts::PI * t).sin(), 0.0, 4.0);
        assert_eq!(recognize(&sine, &a, 1.0).map(|s| s.form), Some(Form::Sine));
    }

    /// User test 2026-12-19: the dashed lines of textbooks, from the axis to a curve, became an impulse or a line.
    #[test]
    fn helper_lines_to_a_curve_stay_ink() {
        let a = axes();
        let sine = Signal {
            form: Form::Sine,
            t0: 0.0,
            width: 4.0,
            height: 1.0,
            base: 0.0,
            period: Some(4.0),
            from: None,
            to: None,
        }
        .shape(&a, "s".into(), "BALLPOINT", -16777216, 2.0);
        let curves = [&sine];
        let helper = |ink: &[f64], dashed: bool| {
            let found = recognize(ink, &a, 1.0).expect("recognized");
            helper_line(ink, &found, &a, &curves, dashed, 1.0)
        };
        // From the axis up to the peak of the sine at t = 1, no head: a helper line.
        let up = stroke(&a, &[[1.0, 0.0], [1.0, 1.0]], 0.2);
        assert!(helper(&up, false));
        // With an arrow head it is an impulse.
        let headed = stroke(
            &a,
            &[
                [1.0, 0.0],
                [1.0, 1.0],
                [0.88, 0.82],
                [1.0, 1.0],
                [1.12, 0.82],
            ],
            0.2,
        );
        assert!(!helper(&headed, false));
        // An impulse beside the curve stays an impulse.
        let beside = stroke(&a, &[[3.0, 0.0], [3.0, 1.5]], 0.2);
        assert!(!helper(&beside, false));
        // From the value axis to the peak: a helper line; a constant across the chart is a line.
        let level = stroke(&a, &[[0.0, 1.0], [1.0, 1.0]], 0.2);
        assert!(helper(&level, false));
        let across = stroke(&a, &[[-1.0, 1.5], [6.0, 1.5]], 0.2);
        assert!(!helper(&across, false));
        // A tangent from the curve down to the time axis.
        let tangent = stroke(&a, &[[0.0, 0.0], [0.6, 0.94]], 0.0);
        let found = recognize(&tangent, &a, 1.0);
        assert!(found.is_none_or(|f| helper_line(&tangent, &f, &a, &curves, false, 1.0)));
        // Anything straight with a dashed pen.
        assert!(helper(&beside, true));
    }

    /// A hand: draws a path (screen points, value upward) with a drift that bends it, tremor and a hook where the pen
    /// lifts. `shaky` from 0 (ruler) to about 1.5 (in a hurry, on a tablet held in the other hand).
    struct Hand(u64);

    impl Hand {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn within(&mut self, a: f64, b: f64) -> f64 {
            a + (b - a) * self.next()
        }
        /// `path`: 0…1 → screen point relative to the origin of the axes.
        fn draw(
            &mut self,
            a: &Axes,
            zoom: f64,
            shaky: f64,
            path: &dyn Fn(f64) -> Point,
        ) -> Vec<f64> {
            let len: f64 = (0..200)
                .map(|i| {
                    let (p, q) = (path(i as f64 / 200.0), path((i + 1) as f64 / 200.0));
                    (q[0] - p[0]).hypot(q[1] - p[1])
                })
                .sum();
            let waves: Vec<[f64; 4]> = (0..4)
                .map(|_| {
                    let long = self.within(60.0, 420.0);
                    // A long sway is larger than a short one.
                    let size = shaky * self.within(0.2, 1.0) * (long / 160.0).min(1.6);
                    [long, size, self.within(0.0, 6.3), self.within(-0.6, 0.6)]
                })
                .collect();
            let hook = [
                shaky * self.within(-5.0, 5.0),
                shaky * self.within(-6.0, 6.0),
            ];
            let n = (len / 4.0).ceil().max(8.0) as usize;
            let [sx, sy] = a.scale();
            let o = a.origin();
            let mut out = Vec::new();
            for i in 0..=n {
                let u = i as f64 / n as f64;
                let [mut x, mut y] = path(u);
                for [long, size, phase, lean] in &waves {
                    let w = (u * len / long * std::f64::consts::TAU + phase).sin() * size;
                    y += w;
                    x += w * lean;
                }
                x += shaky * self.within(-0.4, 0.4);
                y += shaky * self.within(-0.4, 0.4);
                let end = ((u * len - (len - 9.0)) / 9.0).clamp(0.0, 1.0);
                x += hook[0] * end;
                y += hook[1] * end;
                let q = a.page([o[0] + x / (sx * zoom), o[1] + y / (sy * zoom)]);
                out.extend([q[0], q[1], 0.5]);
            }
            out
        }
    }

    /// Makes one stroke of a gesture: a path from 0 to 1.
    type Draw = dyn Fn(&mut Hand, f64) -> Box<dyn Fn(f64) -> Point>;

    /// What `n` hands make of a gesture: counts per form (`ink` for none).
    fn tally(n: u64, shaky: [f64; 2], gesture: &Draw) -> std::collections::BTreeMap<String, usize> {
        let a = axes();
        let mut out = std::collections::BTreeMap::new();
        for seed in 1..=n {
            let mut hand = Hand(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            for _ in 0..4 {
                hand.next();
            }
            let zoom = hand.within(0.8, 2.6);
            let s = hand.within(shaky[0], shaky[1]);
            let path = gesture(&mut hand, zoom);
            let ink = hand.draw(&a, zoom, s, &*path);
            let name = match recognize(&ink, &a, zoom) {
                None => "ink".to_owned(),
                Some(s) if s.form == Form::Line && s.height == 0.0 => "Constant".to_owned(),
                Some(s) => format!("{:?}{}", s.form, if s.period.is_some() { "~" } else { "" }),
            };
            *out.entry(name).or_insert(0) += 1;
        }
        out
    }

    /// In doubt a stroke stays ink: what is recognized must be what was meant, also with an unsteady hand.
    #[test]
    fn unsteady_hands_get_what_they_drew_or_keep_their_ink() {
        let share = |n: &str, allowed: &[&str], least: f64| {
            let g = gestures();
            let (_, g) = g.iter().find(|(name, _)| *name == n).unwrap();
            let got = tally(250, [0.0, 1.5], &**g);
            let of = |names: &[&str]| -> usize { names.iter().filter_map(|k| got.get(*k)).sum() };
            let wrong = 250 - of(allowed) - of(&["ink"]);
            assert!(wrong <= 2, "{n}: {got:?}");
            assert!(of(allowed) as f64 >= least * 250.0, "{n}: {got:?}");
        };
        share("flat 0-3 deg", &["Constant"], 0.98);
        share("sloped 10-20", &["Line"], 0.98);
        share("sloped 20-45", &["Line"], 0.88);
        share("sine 1.5-4 waves", &["Sine~"], 0.98);
        share("low sine", &["Sine~"], 0.8);
        share("one arch", &[], 0.0);
        share("flat then ramp", &["Ramp"], 0.95);
        share("rect pulse", &["Rect"], 0.97);
        share("decay", &["Exp"], 0.95);
    }

    #[test]
    #[ignore = "prints what the recognizer makes of thousands of shaky strokes"]
    fn hands_report() {
        for (name, g) in &gestures() {
            for shaky in [[0.0, 0.5], [0.5, 1.5], [1.5, 2.5]] {
                println!("{name:18} {shaky:?}: {:?}", tally(2000, shaky, &**g));
            }
        }
    }

    type Gesture = Box<Draw>;

    fn gestures() -> Vec<(&'static str, Gesture)> {
        // Straight from (x, y) at an angle; lengths in page points times the zoom, as one draws in a chart.
        fn line(lo: f64, hi: f64) -> Gesture {
            Box::new(move |h, z| {
                let len = h.within(110.0, 330.0) * z;
                let ang = h.within(lo, hi).to_radians() * if h.next() < 0.5 { 1.0 } else { -1.0 };
                let (x, y) = (h.within(-20.0, 20.0) * z, h.within(-30.0, 60.0) * z);
                let turn = h.next() < 0.2;
                Box::new(move |u| {
                    let u = if turn { 1.0 - u } else { u };
                    [x + u * len * ang.cos(), y + (u - 0.5) * len * ang.sin()]
                })
            })
        }
        let list: Vec<(&'static str, Gesture)> = vec![
            ("flat 0-3 deg", line(0.0, 3.0)),
            ("tilted 3-8", line(3.0, 8.0)),
            ("sloped 10-20", line(10.0, 20.0)),
            ("sloped 20-45", line(20.0, 45.0)),
            (
                "bowed line",
                Box::new(|h, z| {
                    let (len, bow) = (h.within(140.0, 330.0) * z, h.within(0.03, 0.06));
                    let ang = h.within(0.0, 30.0).to_radians();
                    Box::new(move |u| {
                        let b = 4.0 * u * (1.0 - u) * bow * len;
                        [
                            u * len * ang.cos() - b * ang.sin(),
                            u * len * ang.sin() + b * ang.cos() - 20.0,
                        ]
                    })
                }),
            ),
            (
                "sine 1.5-4 waves",
                Box::new(|h, z| {
                    let (len, n) = (h.within(200.0, 330.0) * z, h.within(1.5, 4.0));
                    let (amp, ph) = (h.within(25.0, 60.0) * z, h.within(0.0, 6.3));
                    Box::new(move |u| [u * len, amp * (u * n * std::f64::consts::TAU + ph).sin()])
                }),
            ),
            (
                "low sine",
                Box::new(|h, z| {
                    let (len, n) = (h.within(200.0, 330.0) * z, h.within(2.0, 4.0));
                    let amp = h.within(12.0, 18.0) * z;
                    Box::new(move |u| [u * len, amp * (u * n * std::f64::consts::TAU).sin()])
                }),
            ),
            (
                "one arch",
                Box::new(|h, z| {
                    let (len, amp) = (h.within(80.0, 200.0) * z, h.within(40.0, 90.0) * z);
                    Box::new(move |u| [u * len, amp * (u * std::f64::consts::PI).sin()])
                }),
            ),
            (
                "flat then ramp",
                Box::new(|h, z| {
                    let (l1, l2) = (h.within(60.0, 120.0) * z, h.within(80.0, 150.0) * z);
                    let ang = h.within(30.0, 50.0).to_radians();
                    Box::new(move |u| {
                        let d = u * (l1 + l2);
                        if d < l1 {
                            [d, 0.0]
                        } else {
                            [l1 + (d - l1) * ang.cos(), (d - l1) * ang.sin()]
                        }
                    })
                }),
            ),
            (
                "rect pulse",
                Box::new(|h, z| {
                    let (l1, w) = (h.within(30.0, 80.0) * z, h.within(50.0, 120.0) * z);
                    let hi = h.within(45.0, 90.0) * z;
                    let lens = [l1, hi, w, hi, l1];
                    Box::new(move |u| {
                        let mut d = u * lens.iter().sum::<f64>();
                        let mut p = [0.0, 0.0];
                        for (i, dir) in [[1., 0.], [0., 1.], [1., 0.], [0., -1.], [1., 0.]]
                            .iter()
                            .enumerate()
                        {
                            let s = d.min(lens[i]);
                            p = [p[0] + dir[0] * s, p[1] + dir[1] * s];
                            d -= s;
                        }
                        p
                    })
                }),
            ),
            (
                "triangle pulse",
                Box::new(|h, z| {
                    let (w, hi) = (h.within(60.0, 110.0) * z, h.within(50.0, 90.0) * z);
                    Box::new(move |u| [2.0 * w * u, hi * (1.0 - (2.0 * u - 1.0).abs())])
                }),
            ),
            (
                "decay",
                Box::new(|h, z| {
                    let (len, hi) = (h.within(150.0, 260.0) * z, h.within(60.0, 100.0) * z);
                    let tau = h.within(0.15, 0.35);
                    Box::new(move |u| {
                        if u < 0.25 {
                            [0.0, hi * u / 0.25]
                        } else {
                            let v = (u - 0.25) / 0.75;
                            [v * len, hi * (-v / tau).exp()]
                        }
                    })
                }),
            ),
        ];
        list
    }
}
