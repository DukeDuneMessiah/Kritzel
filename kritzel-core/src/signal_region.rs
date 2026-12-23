//! Smart area fill in coordinate systems (user wish 2026-12-17, "scribble a little and it paints the rest, but
//! cleverly, and writes the formula"): from a rough scribble the enclosed region is found. Above and below the
//! scribble's middle the nearest curves bound it (signals, the t axis, a line); to the left and right it closes
//! where those two curves meet, where another curve cuts in, at a drawn vertical line (or an impulse) or at the end
//! of the axis. The result is the region `a ≤ t ≤ b` between `lower` and `upper`, its area
//! `∫ₐᵇ (upper − lower) dt` and its outline. Runs once on pen lift, on a few curves.

use crate::geom;
use crate::model::{Element, Shape};
use crate::signal::{Axes, Form, Signal};
use crate::signal_transform;
use serde_json::{json, Map, Value};

type Point = [f64; 2];

/// A curve that can bound a region: a signal (its id) or the t axis (`None`).
pub struct Curve<'a> {
    pub id: Option<String>,
    pub f: Box<dyn Fn(f64) -> Option<f64> + 'a>,
    /// Where the curve bends or jumps, in order: outline and integral are cut there, so that the edge of a pulse is an
    /// edge and not a steep line between two samples.
    pub knots: Vec<f64>,
}

impl Curve<'_> {
    /// The t axis, y = 0.
    pub fn axis() -> Curve<'static> {
        Curve {
            id: None,
            f: Box::new(|_| Some(0.0)),
            knots: Vec::new(),
        }
    }
}

/// A vertical line drawn into the chart (or an impulse): at `t`, from `lo` to `hi` (axis units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    pub t: f64,
    pub lo: f64,
    pub hi: f64,
}

/// The region a scribble lies in.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub a: f64,
    pub b: f64,
    /// Id of the dominant upper and lower curve; `None` is the t axis.
    pub upper: Option<String>,
    pub lower: Option<String>,
    /// Distinct curves forming the upper and lower boundary across `[a, b]` (in left-to-right order).
    pub uppers: Vec<Option<String>>,
    pub lowers: Vec<Option<String>>,
    /// Interior seed point in axis units, used to track the same face when curves change.
    pub seed: Point,
    /// `∫ₐᵇ (upper − lower) dt`, never negative.
    pub area: f64,
    /// Outline in axis units: the upper boundary from a to b, the lower boundary back.
    pub polygon: Vec<Point>,
}

/// Whether a stroke is a scribble (back and forth), not a line or a curve: it reverses direction horizontally
/// (unlike any single-valued function y(t)), zig-zags vertically inside a tall region, or is much longer than its
/// extent.
pub fn is_scribble(pts: &[Point]) -> bool {
    if pts.len() < 8 {
        return false;
    }
    let (mut l, mut r, mut t, mut b) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for p in pts {
        l = l.min(p[0]);
        r = r.max(p[0]);
        t = t.min(p[1]);
        b = b.max(p[1]);
    }
    let diag = (r - l).hypot(b - t).max(1e-9);
    let length: f64 = pts
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let (x_turns, y_turns) = (turns_along(pts, 0, diag), turns_along(pts, 1, diag));
    let tall = (b - t) > (r - l);
    x_turns >= 3
        || (x_turns >= 2 && (y_turns >= 3 || length > diag * 2.5))
        || (tall && y_turns >= 3)
        || length > diag * 3.0
}

/// How often the stroke turns back along one axis.
pub(crate) fn turns_along(pts: &[Point], axis: usize, diag: f64) -> usize {
    let mut turns = 0;
    // Measure the excursion since the last extremum. At high sample rates each individual delta can be smaller than
    // the noise floor.
    let mut extreme = pts[0][axis];
    let mut direction = 0;
    for p in &pts[1..] {
        let d = p[axis] - extreme;
        let next = if d > 0. { 1 } else { -1 };
        if next == direction {
            extreme = p[axis];
        } else if d.abs() >= diag * 0.055 {
            if direction != 0 {
                turns += 1;
            }
            extreme = p[axis];
            direction = next;
        }
    }
    turns
}

/// How often a stroke turns back, sideways or up and down, whichever is more.
pub(crate) fn turns(pts: &[Point]) -> usize {
    if pts.len() < 3 {
        return 0;
    }
    let (lo, hi) = pts
        .iter()
        .fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(l, h), p| {
            (
                [l[0].min(p[0]), l[1].min(p[1])],
                [h[0].max(p[0]), h[1].max(p[1])],
            )
        });
    // Only real strokes back count, not the wobble of a line.
    let diag = 4.0 * (hi[0] - lo[0]).hypot(hi[1] - lo[1]).max(1e-9);
    turns_along(pts, 0, diag).max(turns_along(pts, 1, diag))
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn bisect(mut lo: f64, mut hi: f64, g: impl Fn(f64) -> Option<f64>) -> f64 {
    let sign = g(lo).unwrap_or(1.0).signum();
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        match g(mid) {
            // Zero is on neither side (`0.0.signum()` is 1): behind the edge of a pulse the curve lies on the axis,
            // and the search ran past the edge to the end of the step (an area from 1.998 instead of 2).
            Some(v) if v != 0.0 && v.signum() == sign => lo = mid,
            _ => hi = mid,
        }
    }
    0.5 * (lo + hi)
}

#[derive(Clone, Copy, Debug)]
struct Span {
    t0: f64,
    t1: f64,
    up: usize,
    lo: usize,
}

fn at_curve(c: &Curve, t: f64) -> Option<f64> {
    (c.f)(t).filter(|v| v.is_finite())
}

/// Traces the 2D enclosed face containing `(ts, ys)`: walks left and right from `ts`, switching the active upper or
/// lower curve whenever another curve crosses into the strip, and closing where upper meets lower, at a vertical
/// bound, where a boundary curve ends, or at the axis edges.
fn trace_face(
    ts: f64,
    ys: f64,
    curves: &[Curve],
    bounds: &[Bound],
    x: (f64, f64),
) -> Option<Region> {
    let (x0, x1) = x;
    if !x0.is_finite() || !x1.is_finite() || x1 <= x0 || ts <= x0 || ts >= x1 {
        return None;
    }
    // Nearest curve strictly above and strictly below `(ts, ys)`.
    // On an exact tie (e.g. a ramp resting on the t axis), prefer the non-axis curve.
    let mut up: Option<(usize, f64)> = None;
    let mut lo: Option<(usize, f64)> = None;
    for (i, c) in curves.iter().enumerate() {
        let Some(v) = at_curve(c, ts) else {
            continue;
        };
        if v > ys + 1e-9 {
            let better = match up {
                None => true,
                Some((pi, u)) => {
                    v < u - 1e-9
                        || ((v - u).abs() <= 1e-9 && c.id.is_some() && curves[pi].id.is_none())
                }
            };
            if better {
                up = Some((i, v));
            }
        }
        if v < ys - 1e-9 {
            let better = match lo {
                None => true,
                Some((pi, l)) => {
                    v > l + 1e-9
                        || ((v - l).abs() <= 1e-9 && c.id.is_some() && curves[pi].id.is_none())
                }
            };
            if better {
                lo = Some((i, v));
            }
        }
    }
    let (init_ui, _) = up?;
    let (init_li, _) = lo?;
    let dt = (x1 - x0) / 1500.0;
    const MAX_SWITCHES: usize = 32;

    let walk = |dir: f64| -> Vec<Span> {
        let mut spans = Vec::new();
        let mut ui = init_ui;
        let mut li = init_li;
        let mut span_start = ts;
        let mut t = ts;
        let mut switches = 0usize;
        let push_span = |spans: &mut Vec<Span>, a: f64, b: f64, up: usize, lo: usize| {
            let (t0, t1) = if a <= b { (a, b) } else { (b, a) };
            if t1 - t0 > 1e-12 {
                spans.push(Span { t0, t1, up, lo });
            }
        };
        loop {
            let next = t + dir * dt;
            if next <= x0 {
                push_span(&mut spans, span_start, x0, ui, li);
                break;
            }
            if next >= x1 {
                push_span(&mut spans, span_start, x1, ui, li);
                break;
            }
            let (Some(u0), Some(l0)) = (at_curve(&curves[ui], t), at_curve(&curves[li], t)) else {
                push_span(&mut spans, span_start, t, ui, li);
                break;
            };
            // Closest drawn vertical bound covering most of the gap closes the region.
            let mut hit_bound: Option<f64> = None;
            for b in bounds {
                if (b.t - t) * dir > 0.0 && (b.t - next) * dir <= 0.0 {
                    let overlap = b.hi.min(u0) - b.lo.max(l0);
                    if overlap >= 0.5 * (u0 - l0)
                        && hit_bound.is_none_or(|prev| (b.t - t).abs() < (prev - t).abs())
                    {
                        hit_bound = Some(b.t);
                    }
                }
            }
            if let Some(bt) = hit_bound {
                push_span(&mut spans, span_start, bt, ui, li);
                break;
            }
            let (Some(u1), Some(l1)) = (at_curve(&curves[ui], next), at_curve(&curves[li], next))
            else {
                // One of the boundary curves ended (finite segment/sampled range): bisect its exact end.
                let end_t = bisect(t, next, |s| {
                    if at_curve(&curves[ui], s).is_some() && at_curve(&curves[li], s).is_some() {
                        Some(1.0)
                    } else {
                        Some(-1.0)
                    }
                });
                push_span(&mut spans, span_start, end_t, ui, li);
                break;
            };

            // Find the earliest crossing event inside `(t, next]`: either `cu` meets `cl` (pinch),
            // or another curve enters the strip from above or below and takes over that boundary.
            enum Event {
                Pinch(f64),
                Upper(f64, usize),
                Lower(f64, usize),
            }
            let event_dist = |ev: &Event| -> f64 {
                let s = match *ev {
                    Event::Pinch(s) | Event::Upper(s, _) | Event::Lower(s, _) => s,
                };
                (s - t) * dir
            };
            let mut best: Option<Event> = None;
            let consider = |best: &mut Option<Event>, ev: Event| {
                let d = event_dist(&ev);
                if d >= -1e-12 && best.as_ref().is_none_or(|b| d < event_dist(b)) {
                    *best = Some(ev);
                }
            };
            if u1 - l1 <= 0.0 {
                let tp = bisect(t, next, |s| {
                    Some(at_curve(&curves[ui], s)? - at_curve(&curves[li], s)?)
                });
                consider(&mut best, Event::Pinch(tp));
            }
            for (k, c) in curves.iter().enumerate() {
                if k == ui || k == li {
                    continue;
                }
                let Some(v1) = at_curve(c, next) else {
                    continue;
                };
                let v0 = at_curve(c, t);
                // Curve `k` enters from above (was at or above `u0`, now strictly below `u1`).
                if v1 < u1 - 1e-10 && v0.is_some_and(|v| v >= u0 - 1e-7) {
                    let tc = if v0.unwrap_or(u0) <= u0 + 1e-10 {
                        t
                    } else {
                        bisect(t, next, |s| {
                            Some(at_curve(c, s)? - at_curve(&curves[ui], s)?)
                        })
                    };
                    consider(&mut best, Event::Upper(tc, k));
                }
                // Curve `k` enters from below (was at or below `l0`, now strictly above `l1`).
                if v1 > l1 + 1e-10 && v0.is_some_and(|v| v <= l0 + 1e-7) {
                    let tc = if v0.unwrap_or(l0) >= l0 - 1e-10 {
                        t
                    } else {
                        bisect(t, next, |s| {
                            Some(at_curve(&curves[li], s)? - at_curve(c, s)?)
                        })
                    };
                    consider(&mut best, Event::Lower(tc, k));
                }
            }

            match best {
                None => t = next,
                Some(Event::Pinch(tp)) => {
                    push_span(&mut spans, span_start, tp, ui, li);
                    break;
                }
                Some(Event::Upper(tc, k)) => {
                    push_span(&mut spans, span_start, tc, ui, li);
                    switches += 1;
                    if switches > MAX_SWITCHES {
                        break;
                    }
                    ui = k;
                    span_start = tc;
                    let vk1 = at_curve(&curves[ui], next).unwrap_or(l1);
                    if vk1 <= l1 {
                        let tp = bisect(tc, next, |s| {
                            Some(at_curve(&curves[ui], s)? - at_curve(&curves[li], s)?)
                        });
                        push_span(&mut spans, tc, tp, ui, li);
                        break;
                    }
                    // Step slightly past `tc` so the new curve is strictly active on the next iteration.
                    let nudge = (dt * 1e-3).min((next - tc).abs() * 0.5);
                    t = tc + dir * nudge.max(1e-11);
                }
                Some(Event::Lower(tc, k)) => {
                    push_span(&mut spans, span_start, tc, ui, li);
                    switches += 1;
                    if switches > MAX_SWITCHES {
                        break;
                    }
                    li = k;
                    span_start = tc;
                    let vk1 = at_curve(&curves[li], next).unwrap_or(u1);
                    if vk1 >= u1 {
                        let tp = bisect(tc, next, |s| {
                            Some(at_curve(&curves[ui], s)? - at_curve(&curves[li], s)?)
                        });
                        push_span(&mut spans, tc, tp, ui, li);
                        break;
                    }
                    let nudge = (dt * 1e-3).min((next - tc).abs() * 0.5);
                    t = tc + dir * nudge.max(1e-11);
                }
            }
        }
        spans
    };

    let mut left = walk(-1.0);
    left.reverse();
    let right = walk(1.0);
    let mut spans: Vec<Span> = Vec::with_capacity(left.len() + right.len());
    for s in left.into_iter().chain(right) {
        let merged = spans.last_mut().is_some_and(|last| {
            if last.up == s.up && last.lo == s.lo && (s.t0 - last.t1).abs() < 1e-9 {
                last.t1 = s.t1;
                true
            } else {
                false
            }
        });
        if !merged {
            spans.push(s);
        }
    }
    let (a, b) = (spans.first()?.t0, spans.last()?.t1);
    if b - a < dt * 3.0 {
        return None;
    }

    // Integrate and build the polygon across every span. Evaluate span ends slightly inward so vertical jumps
    // (rectangles, steps) keep crisp 90° edges instead of chamfered corners.
    const TOTAL_INT: usize = 600;
    const TOTAL_POLY: usize = 160;
    let total_w = (b - a).max(1e-12);
    let mut area = 0.0;
    let mut upper_pts: Vec<Point> = Vec::with_capacity(TOTAL_POLY + spans.len() * 2);
    let mut lower_pts: Vec<Point> = Vec::with_capacity(TOTAL_POLY + spans.len() * 2);
    let pieces = spans.iter().flat_map(|s| {
        let mut cuts = vec![s.t0];
        for i in [s.up, s.lo] {
            let inner = |t: &&f64| **t > s.t0 + 1e-9 && **t < s.t1 - 1e-9;
            cuts.extend(curves[i].knots.iter().filter(inner));
        }
        cuts.push(s.t1);
        cuts.sort_by(f64::total_cmp);
        cuts.windows(2)
            .map(|w| Span {
                t0: w[0],
                t1: w[1],
                ..*s
            })
            .collect::<Vec<_>>()
    });
    for s in pieces {
        let sw = s.t1 - s.t0;
        if sw <= 1e-12 {
            continue;
        }
        let eps = (sw * 1e-5).min(1e-7);
        let eval = |idx: usize, t: f64| -> f64 {
            let te = t.clamp(s.t0 + eps, s.t1 - eps);
            at_curve(&curves[idx], te).unwrap_or(0.0)
        };
        let n_int = ((sw / total_w * TOTAL_INT as f64).ceil() as usize).max(2);
        let h = sw / n_int as f64;
        for i in 0..n_int {
            let (s0, s1) = (s.t0 + i as f64 * h, s.t0 + (i + 1) as f64 * h);
            let g0 = (eval(s.up, s0) - eval(s.lo, s0)).max(0.0);
            let g1 = (eval(s.up, s1) - eval(s.lo, s1)).max(0.0);
            area += 0.5 * (g0 + g1) * h;
        }
        let n_poly = ((sw / total_w * TOTAL_POLY as f64).ceil() as usize).max(1);
        for i in 0..=n_poly {
            let t = s.t0 + sw * i as f64 / n_poly as f64;
            let p = [t, eval(s.up, t)];
            if upper_pts
                .last()
                .is_none_or(|q| (q[0] - p[0]).abs() > 1e-9 || (q[1] - p[1]).abs() > 1e-9)
            {
                upper_pts.push(p);
            }
        }
        for i in 0..=n_poly {
            let t = s.t0 + sw * i as f64 / n_poly as f64;
            let p = [t, eval(s.lo, t)];
            if lower_pts
                .last()
                .is_none_or(|q| (q[0] - p[0]).abs() > 1e-9 || (q[1] - p[1]).abs() > 1e-9)
            {
                lower_pts.push(p);
            }
        }
    }
    let mut polygon = upper_pts;
    polygon.extend(lower_pts.into_iter().rev());

    // Dominant upper/lower curve (by span width) and ordered distinct list.
    let mut uppers: Vec<Option<String>> = Vec::new();
    let mut lowers: Vec<Option<String>> = Vec::new();
    let mut up_weights: Vec<(Option<String>, f64)> = Vec::new();
    let mut lo_weights: Vec<(Option<String>, f64)> = Vec::new();
    for s in &spans {
        let sw = s.t1 - s.t0;
        let uid = curves[s.up].id.clone();
        let lid = curves[s.lo].id.clone();
        if !uppers.contains(&uid) {
            uppers.push(uid.clone());
        }
        if !lowers.contains(&lid) {
            lowers.push(lid.clone());
        }
        if let Some(slot) = up_weights.iter_mut().find(|(id, _)| *id == uid) {
            slot.1 += sw;
        } else {
            up_weights.push((uid, sw));
        }
        if let Some(slot) = lo_weights.iter_mut().find(|(id, _)| *id == lid) {
            slot.1 += sw;
        } else {
            lo_weights.push((lid, sw));
        }
    }
    let upper = up_weights
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .and_then(|(id, _)| id);
    let lower = lo_weights
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .and_then(|(id, _)| id);

    // Seed inside the widest span, so `refit` locks onto the heart of this region.
    let widest = spans
        .iter()
        .max_by(|a, b| (a.t1 - a.t0).total_cmp(&(b.t1 - b.t0)))?;
    let sm = 0.5 * (widest.t0 + widest.t1);
    let ym = 0.5
        * (at_curve(&curves[widest.up], sm).unwrap_or(ys)
            + at_curve(&curves[widest.lo], sm).unwrap_or(ys));

    Some(Region {
        a,
        b,
        upper,
        lower,
        uppers,
        lowers,
        seed: [sm, ym],
        area,
        polygon,
    })
}

/// Evaluates the upper and lower envelope of `region.polygon` at `t` (for checking whether scribble points lie inside).
pub(crate) fn region_bounds_at(region: &Region, t: f64, tol: f64) -> Option<(f64, f64)> {
    if t < region.a - tol || t > region.b + tol || region.polygon.len() < 4 {
        return None;
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let tc = t.clamp(region.a, region.b);
    for w in region.polygon.windows(2) {
        let (x0, x1) = (w[0][0], w[1][0]);
        let (min_x, max_x) = (x0.min(x1), x0.max(x1));
        if tc >= min_x - 1e-9 && tc <= max_x + 1e-9 {
            let y = if (x1 - x0).abs() < 1e-12 {
                0.5 * (w[0][1] + w[1][1])
            } else {
                let u = ((tc - x0) / (x1 - x0)).clamp(0.0, 1.0);
                w[0][1] + u * (w[1][1] - w[0][1])
            };
            lo = lo.min(y);
            hi = hi.max(y);
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// The region the scribble (points in axis units) lies in, or `None` when it is not enclosed or the scribble lies
/// mostly outside what was found. `x` is the visible t range, `y_span` the height of the value axis.
pub fn find(
    scribble: &[Point],
    curves: &[Curve],
    bounds: &[Bound],
    x: (f64, f64),
    y_span: f64,
) -> Option<Region> {
    if scribble.len() < 3 || curves.len() < 2 {
        return None;
    }
    let (x0, x1) = x;
    let dt = (x1 - x0) / 1500.0;
    let tm = median(scribble.iter().map(|p| p[0]).collect());
    let ym = median(scribble.iter().map(|p| p[1]).collect());

    // Try the median first, then evenly spaced points from the scribble itself (handles curved crescents and
    // narrow arches whose coordinate-wise median falls outside the face).
    let mut candidates: Vec<Point> = vec![[tm, ym]];
    let step = (scribble.len() / 8).max(1);
    for p in scribble.iter().step_by(step) {
        candidates.push(*p);
    }

    let tol_y = y_span * 0.05;
    let tol_t = dt * 2.0;
    let mut best: Option<(f64, Region)> = None;
    for [ct, cy] in candidates {
        let Some(reg) = trace_face(ct, cy, curves, bounds, x) else {
            continue;
        };
        let inside = scribble
            .iter()
            .filter(|&&[t, y]| {
                region_bounds_at(&reg, t, tol_t)
                    .is_some_and(|(l, u)| y >= l - tol_y && y <= u + tol_y)
            })
            .count() as f64
            / scribble.len() as f64;
        if inside >= 0.55 && best.as_ref().is_none_or(|(score, _)| inside > *score) {
            best = Some((inside, reg));
            if inside >= 0.8 {
                break;
            }
        }
    }
    best.map(|(_, r)| r)
}

/// Recomputes a previously filled region after one or more curves or axes changed: tracks the enclosed face around
/// `seed` (or the midpoint of `[old_a, old_b]`) between `up_hint` and `lo_hint`, and if the curves shifted so
/// `up_hint > lo_hint` no longer holds there, scans outward for the nearest lobe where `up_hint > lo_hint`.
#[allow(clippy::too_many_arguments)]
pub fn refit(
    old_a: f64,
    old_b: f64,
    seed: Option<Point>,
    up_hint: Option<&str>,
    lo_hint: Option<&str>,
    curves: &[Curve],
    bounds: &[Bound],
    x: (f64, f64),
) -> Option<Region> {
    let old = (old_a, old_b);
    refit_within(old, seed, up_hint, lo_hint, curves, bounds, x, x)
}

/// [`refit`] that looks for the face only inside `window`.
#[allow(clippy::too_many_arguments)]
fn refit_within(
    (old_a, old_b): (f64, f64),
    seed: Option<Point>,
    up_hint: Option<&str>,
    lo_hint: Option<&str>,
    curves: &[Curve],
    bounds: &[Bound],
    x: (f64, f64),
    window: (f64, f64),
) -> Option<Region> {
    let (x0, x1) = x;
    if !x0.is_finite() || !x1.is_finite() || x1 <= x0 || curves.len() < 2 {
        return None;
    }
    let find_curve = |hint: Option<&str>| -> Option<usize> {
        match hint.filter(|s| !s.is_empty()) {
            Some(id) => curves.iter().position(|c| c.id.as_deref() == Some(id)),
            None => curves.iter().position(|c| c.id.is_none()),
        }
    };
    let mut ui = find_curve(up_hint)?;
    let mut li = find_curve(lo_hint)?;
    let dt = (x1 - x0) / 1500.0;
    let t_mid = seed
        .map(|p| p[0])
        .unwrap_or(0.5 * (old_a + old_b))
        .clamp(x0 + dt, x1 - dt);
    let (from, to) = (window.0.max(x0 + dt), window.1.min(x1 - dt));
    if to <= from {
        return None;
    }
    let t_mid = t_mid.clamp(from, to);

    // Moving a level through the axis swaps the bounds. Only flip when
    // the old ordering is reversed across the entire previous interval.
    if curves.len() == 2
        && [old_a, t_mid, old_b].iter().all(|&t| {
            let t = t.clamp(x0, x1);
            matches!((at_curve(&curves[ui],t),at_curve(&curves[li],t)),(Some(u),Some(l)) if u<l)
        })
    {
        std::mem::swap(&mut ui, &mut li);
    }

    // Helper: pick an interior y at `t` between `curves[li]` and `curves[ui]`, preferring the band closest to `pref_y`.
    let interior_y = |t: f64, pref_y: Option<f64>| -> Option<f64> {
        let u = at_curve(&curves[ui], t)?;
        let l = at_curve(&curves[li], t)?;
        if u <= l + 1e-6 {
            return None;
        }
        // Collect any other curves that lie strictly inside `(l, u)` at `t` so we stay in the right sub-band.
        let mut cuts = vec![l, u];
        for (k, c) in curves.iter().enumerate() {
            if k != ui && k != li {
                if let Some(v) = at_curve(c, t) {
                    if v > l + 1e-6 && v < u - 1e-6 {
                        cuts.push(v);
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        if let Some(py) = pref_y {
            // If `py` already lies strictly inside a sub-band, keep it; else pick the midpoint of the nearest band.
            if let Some(w) = cuts
                .windows(2)
                .find(|w| py > w[0] + 1e-6 && py < w[1] - 1e-6)
            {
                return Some(0.5 * (w[0] + w[1]));
            }
            return cuts
                .windows(2)
                .map(|w| 0.5 * (w[0] + w[1]))
                .min_by(|a, b| (a - py).abs().total_cmp(&(b - py).abs()));
        }
        // Without a preferred y, take the widest sub-band between `l` and `u`.
        cuts.windows(2)
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
            .map(|w| 0.5 * (w[0] + w[1]))
    };

    // Attempt 1: directly at `t_mid` (covers amplitude, shape and small phase/period changes).
    if let Some(ym) = interior_y(t_mid, seed.map(|p| p[1])) {
        if let Some(reg) = trace_face(t_mid, ym, curves, bounds, x) {
            return Some(reg);
        }
    }

    // Attempt 2: scan outward from `t_mid` for the nearest lobe where `up_hint > lo_hint`.
    let scan_steps = 400usize;
    let step = (to - from) / scan_steps as f64;
    for k in 1..=scan_steps {
        for dir in [-1.0, 1.0] {
            let t = t_mid + dir * k as f64 * step;
            if t <= from || t >= to {
                continue;
            }
            if let Some(ym) = interior_y(t, None) {
                if let Some(reg) = trace_face(t, ym, curves, bounds, x) {
                    return Some(reg);
                }
            }
        }
    }
    None
}

/// Collects all bounding curves (signals, non-vertical `LINE` shapes, and the t axis) and vertical bounds (drawn
/// vertical strokes/lines and Dirac impulses) inside `axes`. Runs once on pen lift or when refitting areas after
/// a curve/axis edit.
pub fn chart_curves_and_bounds<'a>(
    elements: &'a [Element],
    axes: &Axes,
    ignore_id: Option<&str>,
) -> (Vec<Curve<'a>>, Vec<Bound>) {
    curves_and_bounds(elements, axes, ignore_id, &|_| true)
}

/// [`chart_curves_and_bounds`] with only the curves whose id `keep` takes (the t axis and the bounds always).
fn curves_and_bounds<'a>(
    elements: &'a [Element],
    axes: &Axes,
    ignore_id: Option<&str>,
    keep: &dyn Fn(&str) -> bool,
) -> (Vec<Curve<'a>>, Vec<Bound>) {
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let step = axes.step_x();
    let geo = axes.geo();
    let frame = geom::Bounds {
        l: geo.x,
        t: geo.y,
        r: geo.x + geo.w,
        b: geo.y + geo.h,
    };

    let mut curves: Vec<Curve<'a>> = Vec::new();
    let mut bounds: Vec<Bound> = Vec::new();

    for e in elements {
        if let Element::Shape(s) = e {
            if s.k == crate::signal::KIND && !e.locked() {
                if let Some(b) = geom::element_bounds(e) {
                    let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
                    if axes.contains(middle, 6.0) {
                        if let Some(g) = Signal::of(s) {
                            if g.form == Form::Dirac {
                                let (lo, hi) =
                                    (g.base.min(g.base + g.height), g.base.max(g.base + g.height));
                                let mut t = g.t0;
                                if let Some(p) = g.period.filter(|p| *p > 1e-6) {
                                    t -= ((t - x0) / p).floor() * p;
                                    while t <= x1 && bounds.len() < 4096 {
                                        bounds.push(Bound { t, lo, hi });
                                        if t + p <= t {
                                            break;
                                        }
                                        t += p;
                                    }
                                } else {
                                    bounds.push(Bound { t, lo, hi });
                                }
                            } else if g.form != Form::Discrete && keep(&s.id) {
                                curves.push(Curve {
                                    id: Some(s.id.clone()),
                                    knots: g.knots(x0, x1),
                                    f: signal_transform::region_curve(s, g),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let snap = |t: f64| {
        let q = step / 4.0;
        let r = (t / q).round() * q;
        if (r - t).abs() < step * 0.08 {
            r
        } else {
            t
        }
    };

    for e in elements {
        if ignore_id.is_some() && e.id() == ignore_id {
            continue;
        }
        if !matches!(e, Element::Stroke(_)) && !matches!(e,Element::Shape(s) if s.k=="LINE") {
            continue;
        }
        let Some(b) = geom::element_bounds(e) else {
            continue;
        };
        if b.r < frame.l || b.l > frame.r || b.b < frame.t || b.t > frame.b {
            continue;
        }
        let is_line_shape = matches!(e, Element::Shape(s) if s.k == "LINE");
        let line: Option<Vec<[f64; 2]>> = match e {
            Element::Stroke(s) => Some(
                s.p.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| [p[0], p[1]])
                    .collect(),
            ),
            Element::Shape(s) if s.k == "LINE" => Some(
                s.p.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| [p[0], p[1]])
                    .collect(),
            ),
            _ => None,
        };
        let Some(line) = line.filter(|l| l.len() >= 2) else {
            continue;
        };
        let ax: Vec<[f64; 2]> = line.iter().map(|p| axes.axis(*p)).collect();
        let (mut tl, mut tr, mut lo, mut hi) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for [t, y] in &ax {
            tl = tl.min(*t);
            tr = tr.max(*t);
            lo = lo.min(*y);
            hi = hi.max(*y);
        }
        if tr - tl < (x1 - x0) * 0.03 && hi - lo > (y1 - y0) * 0.2 {
            bounds.push(Bound {
                t: snap(0.5 * (tl + tr)),
                lo,
                hi,
            });
        } else if is_line_shape
            && ax.len() == 2
            && (ax[1][0] - ax[0][0]).abs() > 1e-6
            && e.id().is_none_or(keep)
        {
            let (p0, p1) = if ax[0][0] <= ax[1][0] {
                (ax[0], ax[1])
            } else {
                (ax[1], ax[0])
            };
            let id = e.id().map(str::to_owned);
            curves.push(Curve {
                id,
                knots: Vec::new(),
                f: Box::new(move |t| {
                    if t < p0[0] - 1e-9 || t > p1[0] + 1e-9 {
                        None
                    } else {
                        let u = (t - p0[0]) / (p1[0] - p0[0]);
                        Some(p0[1] + u * (p1[1] - p0[1]))
                    }
                }),
            });
        }
    }

    curves.push(Curve::axis());
    (curves, bounds)
}

/// Where the hatching itself ends, when the face goes on far beyond it. A lobe or the face between two curves closes
/// at its corners; under a bell or a ramp only the end of the axis closes it, and the integral from 1,5 on is asked
/// for just as often as the whole. Ends that lie near a tick take it. `None`: that side reaches as far as the face.
pub fn own_limits(
    region: &Region,
    scribble: &[Point],
    axes: &Axes,
    curves: &[Curve],
    bounds: &[Bound],
) -> [Option<f64>; 2] {
    let one = |list: &[Option<String>]| (list.len() == 1).then(|| list[0].clone());
    let id = match (one(&region.uppers), one(&region.lowers)) {
        (Some(Some(id)), Some(None)) | (Some(None), Some(Some(id))) => id,
        _ => return [None; 2],
    };
    let Some(curve) = curves.iter().find(|c| c.id.as_ref() == Some(&id)) else {
        return [None; 2];
    };
    let (x0, x1) = axes.x_range();
    let (width, step, near) = (region.b - region.a, axes.step_x(), (x1 - x0) * 1e-3);
    let drawn = |at: f64| bounds.iter().any(|b| (b.t - at).abs() < near);
    let open = [region.a <= x0 + near, region.b >= x1 - near];
    if !(open[0] && !drawn(region.a)) && !(open[1] && !drawn(region.b)) {
        return [None; 2];
    }
    let height = |t: f64| at_curve(curve, t).map_or(0.0, f64::abs);
    let highest = |from: f64, to: f64| {
        (0..=60)
            .map(|i| height(from + (to - from) * f64::from(i) / 60.0))
            .fold(0.0, f64::max)
    };
    let top = highest(region.a, region.b);
    let snapped = |t: f64| {
        let tick = (2.0 * t / step).round() * step / 2.0;
        if (tick - t).abs() <= 0.15 * step {
            tick
        } else {
            (10.0 * t / step).round() * step / 10.0
        }
    };
    let (l, r) = scribble
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, r), p| {
            (l.min(p[0]), r.max(p[0]))
        });
    // Left out on purpose: a good part of the face, and one where there is something to hatch.
    let left_out = |from: f64, to: f64| {
        to - from > (0.2 * width).max(0.5 * step) && highest(from, to) > 0.1 * top
    };
    let from = left_out(region.a, l).then(|| snapped(l));
    let to = left_out(r, region.b).then(|| snapped(r));
    match (from, to) {
        (Some(a), Some(b)) if b <= a => [None; 2],
        limits => limits.into(),
    }
}

/// The same face cut off at limits of its own.
pub fn limited(
    region: Region,
    limits: [Option<f64>; 2],
    curves: &[Curve],
    bounds: &[Bound],
    x: (f64, f64),
) -> Region {
    let [from, to] = limits;
    if from.is_none() && to.is_none() {
        return region;
    }
    let (a, b) = (from.unwrap_or(region.a), to.unwrap_or(region.b));
    let mut all = bounds.to_vec();
    all.extend(limits.into_iter().flatten().map(walls));
    let (up, lo) = (region.upper.as_deref(), region.lower.as_deref());
    refit(a, b, None, up, lo, curves, &all, x).unwrap_or(region)
}

fn walls(t: f64) -> Bound {
    Bound {
        t,
        lo: f64::NEG_INFINITY,
        hi: f64::INFINITY,
    }
}

/// Whether two areas (their `area` entries) fill the same face, however exactly its ends were found.
pub fn same_face(one: &Value, other: &Value) -> bool {
    let near = |key: &str| match (one[key].as_f64(), other[key].as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(1.0),
        (a, b) => a.is_none() && b.is_none(),
    };
    (["chart", "up", "lo", "ups", "los"].iter()).all(|key| one[*key] == other[*key])
        && near("a")
        && near("b")
}

/// The limits an area was given (`own_limits`, or typed).
pub fn limits_of(area: &Value) -> [Option<f64>; 2] {
    ["from", "to"].map(|key| {
        area.get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
    })
}

/// Gives an area limits of its own; [`refit_chart_areas`] then cuts it.
pub fn set_limits(area: &mut Value, limits: [Option<f64>; 2]) {
    let Some(area) = area.as_object_mut() else {
        return;
    };
    for (key, limit) in ["from", "to"].into_iter().zip(limits) {
        match limit {
            Some(v) => area.insert(key.into(), json!(v)),
            None => area.remove(key),
        };
    }
    if limits.iter().any(Option::is_some) {
        // No longer the whole crest.
        area.remove("wavePeak");
    }
}

/// Writes a computed `Region` into a filled-area shape (`p` in page points, `extra["area"]` metadata).
pub fn write_area_meta(shape: &mut Shape, axes: &Axes, region: &Region) {
    let (y0, y1) = axes.y_range();
    shape.p = region
        .polygon
        .iter()
        .flat_map(|p| axes.page([p[0], p[1].clamp(y0, y1)]))
        .collect();
    let mut obj = Map::new();
    obj.insert("chart".into(), json!(axes.id()));
    obj.insert("a".into(), json!(region.a));
    obj.insert("b".into(), json!(region.b));
    obj.insert("up".into(), json!(region.upper.clone().unwrap_or_default()));
    obj.insert("lo".into(), json!(region.lower.clone().unwrap_or_default()));
    if region.uppers.len() > 1 {
        let list: Vec<Value> = region
            .uppers
            .iter()
            .map(|id| json!(id.clone().unwrap_or_default()))
            .collect();
        obj.insert("ups".into(), Value::Array(list));
    }
    if region.lowers.len() > 1 {
        let list: Vec<Value> = region
            .lowers
            .iter()
            .map(|id| json!(id.clone().unwrap_or_default()))
            .collect();
        obj.insert("los".into(), Value::Array(list));
    }
    obj.insert("seed".into(), json!([region.seed[0], region.seed[1]]));
    obj.insert("A".into(), json!(region.area));
    shape.extra.insert("area".into(), Value::Object(obj));
    crate::hand_line::Hand::store(shape, axes);
}

/// When a mark singles out a sine half-wave, remember which crest or trough
/// the user chose. A fixed x coordinate can land in a different cycle after
/// editing the period. Keep multi-curve and vertically bounded faces geometric.
pub fn write_marked_area(
    shape: &mut Shape,
    axes: &Axes,
    region: &Region,
    signals: &[Shape],
    bounds: &[Bound],
) {
    if let Some((lobe, phase)) = marked_peak(region, signals, bounds)
        .and_then(|(id, s, phase)| Some((wave_face(id, s, phase, axes)?, phase)))
    {
        write_area_meta(shape, axes, &lobe);
        shape.extra.get_mut("area").unwrap()["wavePeak"] = json!(phase);
    } else {
        write_area_meta(shape, axes, region);
        let own = region.uppers.iter().chain(&region.lowers).flatten();
        let wave = first_wave(own.map(String::as_str), |id| {
            signals.iter().find(|s| s.id == id).and_then(Signal::of)
        });
        remember_cycle(shape, region, wave, bounds);
    }
}

/// The first periodic curve among the boundaries of a face: start and period.
fn first_wave<'a>(
    mut ids: impl Iterator<Item = &'a str>,
    signal: impl Fn(&str) -> Option<Signal>,
) -> Option<(f64, f64)> {
    ids.find_map(|id| {
        let s = signal(id)?;
        let period = s.period.filter(|p| *p > 1e-9)?;
        Some((s.t0, period))
    })
}

/// Notes in which repetition of its curve a face lies (`cycle`, in periods from the start), so that it stays under its
/// pulse when the period or the start changes: found by its place alone it slid into the neighbour, and two areas ended
/// up in one pulse. Not for a face over several repetitions or one closed by a drawn line.
fn remember_cycle(shape: &mut Shape, region: &Region, wave: Option<(f64, f64)>, bounds: &[Bound]) {
    let Some(area) = shape.extra.get_mut("area").and_then(Value::as_object_mut) else {
        return;
    };
    let closed = |t: f64| bounds.iter().any(|b| (b.t - t).abs() < 1e-5);
    let cycle = wave
        .filter(|(_, period)| region.b - region.a <= period * (1.0 + 1e-6))
        .filter(|_| !closed(region.a) && !closed(region.b))
        .map(|(start, period)| (region.seed[0] - start) / period);
    match cycle {
        Some(c) => area.insert("cycle".into(), json!((c * 1e6).round() / 1e6)),
        None => area.remove("cycle"),
    };
}

fn marked_peak<'a>(
    region: &'a Region,
    signals: &[Shape],
    bounds: &[Bound],
) -> Option<(&'a str, Signal, f64)> {
    let mut ids = region.uppers.iter().chain(&region.lowers).flatten();
    let id = ids.next()?;
    if ids.any(|other| other != id)
        || bounds
            .iter()
            .any(|b| (b.t - region.a).abs() < 1e-5 || (b.t - region.b).abs() < 1e-5)
    {
        return None;
    }
    let s = signals.iter().find(|s| s.id == *id).and_then(Signal::of)?;
    if s.form != Form::Sine || s.height.abs() <= s.base.abs() {
        return None;
    }
    let period = s.period.filter(|p| *p > 0.)?;
    let t = (region.a + region.b) / 2.;
    let peak = if s.value(t, true) * s.height > 0. {
        0.25
    } else {
        0.75
    };
    let cycle = ((t - s.t0) / period - peak).round();
    Some((id, s, cycle + peak))
}

/// Clip the original lobe to the current view. A temporarily offscreen
/// face goes dormant instead of moving to another visible crest.
fn wave_face(id: &str, s: Signal, phase: f64, axes: &Axes) -> Option<Region> {
    let period = s.period?;
    let amplitude = if phase.rem_euclid(1.) < 0.5 {
        s.height
    } else {
        -s.height
    };
    if amplitude.abs() <= s.base.abs() {
        return None;
    }
    let center = s.t0 + period * phase;
    let half = period * (-s.base / amplitude).acos() / std::f64::consts::TAU;
    let (lo, hi) = s.visible_span(axes, Some((center - half, center + half)));
    if hi <= lo {
        return None;
    }
    let t = (lo + hi) / 2.;
    // The same analytical limits drive creation and every refit. A new curve
    // drawn through the lobe cannot change its endpoints or its integral.
    let above = amplitude > 0.;
    let upper = above.then(|| id.to_owned());
    let lower = (!above).then(|| id.to_owned());
    let edge = |i: usize, top: bool| {
        let x = lo + (hi - lo) * i as f64 / 160.;
        [x, if top == above { s.value(x, true) } else { 0. }]
    };
    let polygon = (0..=160)
        .map(|i| edge(i, true))
        .chain((0..=160).rev().map(|i| edge(i, false)))
        .collect();
    Some(Region {
        a: lo,
        b: hi,
        uppers: vec![upper.clone()],
        lowers: vec![lower.clone()],
        upper,
        lower,
        seed: [t, 0.5 * s.value(t, true)],
        area: s.integral_area(axes, None, Some((lo, hi)))?.abs(),
        polygon,
    })
}

/// IDs of the boundaries actually used by this face, including secondary
/// curves at intersections. An empty ID is the horizontal axis.
pub fn boundaries(info: &Value) -> impl Iterator<Item = &str> {
    ["up", "lo"]
        .into_iter()
        .filter_map(|k| info.get(k))
        .chain(
            ["ups", "los"]
                .into_iter()
                .filter_map(|k| info.get(k)?.as_array())
                .flatten(),
        )
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Run as part of the deletion itself, so undo restores both the source
/// and its fills. Ordinary bucket fills have no chart metadata.
pub fn prune_areas(elements: &mut Vec<Element>) -> bool {
    let mut required = std::collections::HashSet::new();
    for e in elements.iter() {
        let Element::Shape(s) = e else {
            continue;
        };
        let Some(area) = s.extra.get("area") else {
            continue;
        };
        if let Some(chart) = area.get("chart").and_then(Value::as_str) {
            required.insert(chart.to_owned());
            required.extend(boundaries(area).map(str::to_owned));
        }
    }
    if required.is_empty() {
        return false;
    }
    for e in elements.iter() {
        if let Some(id) = e.id() {
            required.remove(id);
        }
    }
    if required.is_empty() {
        return false;
    }
    let before = elements.len();
    elements.retain(|e| {
        !matches!(e,Element::Shape(s) if s.extra.get("area").is_some_and(|area|
        area.get("chart").and_then(Value::as_str).is_some_and(|chart|
            required.contains(chart) || boundaries(area).any(|id| required.contains(id)))))
    });
    before != elements.len()
}

/// Recomputes every filled area belonging to `chart_id` after a signal or the chart's axes changed.
/// Returns whether any area shape was updated. Zero work when the chart has no filled areas.
pub fn refit_chart_areas(elements: &mut [Element], chart_id: &str) -> bool {
    let has_areas = elements.iter().any(|e| {
        matches!(e, Element::Shape(s) if s
            .extra
            .get("area")
            .and_then(|a| a.get("chart"))
            .and_then(Value::as_str) == Some(chart_id))
    });
    if !has_areas {
        return false;
    }
    let Some(axes) = elements.iter().find_map(|e| match e {
        Element::Diagram(d) if d.id == chart_id => Axes::of(d),
        _ => None,
    }) else {
        return false;
    };
    // Defer writes until the curve borrows end. Dragging a handle used to
    // clone the point buffers of every stroke on the page for each update.
    let (x0, x1) = axes.x_range();
    let mut updates = Vec::new();
    for (index, e) in elements.iter().enumerate() {
        let Element::Shape(shape) = e else {
            continue;
        };
        let Some(info) = shape.extra.get("area") else {
            continue;
        };
        if info.get("chart").and_then(Value::as_str) != Some(chart_id) {
            continue;
        }
        let (Some(a), Some(b)) = (
            info.get("a").and_then(Value::as_f64),
            info.get("b").and_then(Value::as_f64),
        ) else {
            continue;
        };
        let up = info.get("up").and_then(Value::as_str).map(str::to_owned);
        let lo = info.get("lo").and_then(Value::as_str).map(str::to_owned);
        let seed = info.get("seed").and_then(Value::as_array).and_then(|arr| {
            let sx = arr.first()?.as_f64()?;
            let sy = arr.get(1)?.as_f64()?;
            (sx.is_finite() && sy.is_finite()).then_some([sx, sy])
        });
        // Only the curves the area was drawn between (and the t axis): a curve drawn into the chart later does not
        // cut it (user test 2026-12-18: a third curve turned ∫(x₁ − x₂) into ∫(x₁ − max(x₂, x₃))).
        let own: Vec<_> = boundaries(info).collect();
        let peak = info
            .get("wavePeak")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .and_then(|phase| {
                let id = own.first()?;
                elements.iter().find_map(|e| match e {
                    Element::Shape(shape) if shape.id == *id => Signal::of(shape)
                        .filter(|s| s.form == Form::Sine)
                        .map(|s| (*id, s, phase)),
                    _ => None,
                })
            });
        let limits = limits_of(info);
        let wave = first_wave(own.iter().copied(), |id| {
            elements.iter().find_map(|e| match e {
                Element::Shape(shape) if shape.id == id => Signal::of(shape),
                _ => None,
            })
        });
        let cycle = info
            .get("cycle")
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && limits == [None; 2])
            .zip(wave);
        let mut closed_by = Vec::new();
        let next = if let Some((id, s, phase)) = peak {
            wave_face(id, s, phase, &axes)
        } else if let Some((cycle, (start, period))) = cycle {
            let (curves, bounds) =
                curves_and_bounds(elements, &axes, None, &|id| own.contains(&id));
            let t = start + cycle * period;
            let half = (b - a) / 2.0;
            // Out of view it waits for its pulse to come back.
            let next = refit_within(
                (t - half, t + half),
                Some([t, seed.map_or(0.0, |p| p[1])]),
                up.as_deref(),
                lo.as_deref(),
                &curves,
                &bounds,
                (x0, x1),
                (t - period / 2.0, t + period / 2.0),
            );
            closed_by = bounds;
            next
        } else {
            let (curves, mut bounds) =
                curves_and_bounds(elements, &axes, None, &|id| own.contains(&id));
            // Between limits of its own the face is wherever they are, not where it was.
            let [from, to] = limits;
            let (a, b) = (from.unwrap_or(a), to.unwrap_or(b));
            let seed = seed.filter(|p| p[0] > a && p[0] < b);
            bounds.extend(limits.into_iter().flatten().map(walls));
            let next = refit(
                a,
                b,
                seed,
                up.as_deref(),
                lo.as_deref(),
                &curves,
                &bounds,
                (x0, x1),
            );
            closed_by = bounds;
            next
        };
        let peak = peak.map(|(_, _, phase)| phase);
        updates.push((index, next, peak, limits, wave, closed_by));
    }
    let mut changed = false;
    for (index, next, peak, limits, wave, bounds) in updates {
        if let Element::Shape(shape) = &mut elements[index] {
            let old_points = std::mem::take(&mut shape.p);
            // The face can vanish temporarily (zero amplitude or a clipped domain).
            // Retain its references for the next drag, never its stale geometry or value.
            let Some(next) = next else {
                changed |= !old_points.is_empty();
                if let Some(obj) = shape.extra.get_mut("area").and_then(Value::as_object_mut) {
                    changed |= obj.remove("A").is_some();
                }
                continue;
            };
            let old_info = shape.extra.remove("area");
            write_area_meta(shape, &axes, &next);
            // What the user integrates over it stays.
            if let Some(own) = old_info.as_ref().and_then(|a| a.get(crate::integrand::KEY)) {
                shape.extra.get_mut("area").unwrap()[crate::integrand::KEY] = own.clone();
            }
            match peak {
                Some(phase) => shape.extra.get_mut("area").unwrap()["wavePeak"] = json!(phase),
                None => remember_cycle(shape, &next, wave, &bounds),
            }
            if let Some(area) = shape.extra.get_mut("area") {
                set_limits(area, limits);
            }
            changed |= shape.p != old_points || old_info.as_ref() != shape.extra.get("area");
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine() -> Curve<'static> {
        Curve {
            id: Some("sin".into()),
            knots: Vec::new(),
            f: Box::new(|t| Some((PI * t / 4.0).cos() * 2.0)),
        }
    }

    fn zigzag(t0: f64, t1: f64, y0: f64, y1: f64) -> Vec<Point> {
        (0..=16)
            .map(|i| {
                let t = t0 + (t1 - t0) * i as f64 / 16.0;
                [t, if i % 2 == 0 { y0 } else { y1 }]
            })
            .collect()
    }

    #[test]
    fn scribbles_are_told_from_lines() {
        assert!(is_scribble(&zigzag(0.0, 1.0, 0.1, 0.9)));
        let line: Vec<Point> = (0..20).map(|i| [i as f64, i as f64 * 0.5]).collect();
        assert!(!is_scribble(&line));
        // Horizontal back-and-forth inside a tall narrow peak is recognized as a scribble too.
        let tall_peak: Vec<Point> = (0..=12)
            .map(|i| {
                let y = 0.2 + 2.4 * i as f64 / 12.0;
                [if i % 2 == 0 { 0.1 } else { 0.5 }, y]
            })
            .collect();
        assert!(is_scribble(&tall_peak));
        let dense: Vec<_> = tall_peak
            .windows(2)
            .flat_map(|w| {
                (0..100).map(move |i| {
                    let u = i as f64 / 100.;
                    [
                        w[0][0] * (1. - u) + w[1][0] * u,
                        w[0][1] * (1. - u) + w[1][1] * u,
                    ]
                })
            })
            .collect();
        assert!(is_scribble(&dense));
        // A clean circle is not a scribble.
        let circle: Vec<Point> = (0..=40)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 40.0;
                [a.cos(), a.sin()]
            })
            .collect();
        assert!(!is_scribble(&circle));
    }

    #[test]
    fn under_a_curve_between_two_drawn_lines() {
        // Like the sketch: a hump above the axis, vertical lines at −1 and 1.
        let curves = [sine(), Curve::axis()];
        let bounds = [
            Bound {
                t: -1.0,
                lo: -0.2,
                hi: 2.2,
            },
            Bound {
                t: 1.0,
                lo: -0.2,
                hi: 2.2,
            },
        ];
        let r = find(
            &zigzag(-0.6, 0.6, 0.3, 1.5),
            &curves,
            &bounds,
            (-4.0, 6.0),
            4.0,
        )
        .expect("region");
        assert!(
            (r.a + 1.0).abs() < 1e-9 && (r.b - 1.0).abs() < 1e-9,
            "{} {}",
            r.a,
            r.b
        );
        assert_eq!(r.upper.as_deref(), Some("sin"));
        assert_eq!(r.lower, None);
        // ∫₋₁¹ 2 cos(πt/4) dt = 16/π · sin(π/4)
        let want = 16.0 / PI * (PI / 4.0).sin();
        assert!((r.area - want).abs() < 1e-3, "{}", r.area);
        // Without the lines it runs to the zeros of the curve at ±2.
        let r = find(&zigzag(-0.6, 0.6, 0.3, 1.5), &curves, &[], (-4.0, 6.0), 4.0).unwrap();
        assert!((r.a + 2.0).abs() < 1e-6 && (r.b - 2.0).abs() < 1e-6);
        // Outside a line: the small piece between the line and the zero.
        let r = find(
            &zigzag(-1.7, -1.3, 0.1, 0.4),
            &curves,
            &bounds,
            (-4.0, 6.0),
            4.0,
        )
        .unwrap();
        assert!((r.a + 2.0).abs() < 1e-6 && (r.b + 1.0).abs() < 1e-9);
    }

    #[test]
    fn between_a_curve_and_a_slanted_line() {
        // The second sketch: the area between the hump and a rising line, closed where they cross.
        let line = Curve {
            id: Some("ramp".into()),
            knots: Vec::new(),
            f: Box::new(|t| Some(0.8 + 0.25 * t)),
        };
        let curves = [sine(), line, Curve::axis()];
        let r = find(&zigzag(-0.8, 0.8, 1.2, 1.7), &curves, &[], (-4.0, 6.0), 4.0).expect("region");
        assert_eq!(r.upper.as_deref(), Some("sin"));
        assert_eq!(r.lower.as_deref(), Some("ramp"));
        // The ends are where 2cos(πt/4) = 0.8 + 0.25t.
        for t in [r.a, r.b] {
            assert!(((PI * t / 4.0).cos() * 2.0 - 0.8 - 0.25 * t).abs() < 1e-6);
        }
        assert!(r.a < -1.0 && r.b > 1.0);
        // A scribble above everything is not enclosed.
        assert!(find(&zigzag(-0.5, 0.5, 2.5, 3.0), &curves, &[], (-4.0, 6.0), 4.0).is_none());
    }

    #[test]
    fn multi_curve_face_follows_crossing_boundaries_without_leaving_gaps() {
        // Like Image 1: sin(πt) and line y = 1.13·t above the t-axis.
        // Scribbling in the lower region (below min(sin, line), above t-axis) must fill the ENTIRE arch [0, 1],
        // switching the upper boundary seamlessly from line to sin where they cross around t ≈ 0.706!
        let s = Curve {
            id: Some("x1".into()),
            knots: Vec::new(),
            f: Box::new(|t| Some((PI * t).sin())),
        };
        let line = Curve {
            id: Some("x2".into()),
            knots: Vec::new(),
            f: Box::new(|t| Some(1.13 * t)),
        };
        let curves = [s, line, Curve::axis()];
        let r = find(
            &zigzag(0.2, 0.55, 0.08, 0.25),
            &curves,
            &[],
            (-1.0, 4.0),
            4.0,
        )
        .expect("full multi-curve arch");
        assert!(r.a.abs() < 1e-4, "left close at 0, got {}", r.a);
        assert!((r.b - 1.0).abs() < 1e-4, "right close at 1, got {}", r.b);
        assert_eq!(r.uppers.len(), 2, "upper boundary uses both x2 and x1");
        assert_eq!(r.lower, None);
        // Exact integral of min(sin(πt), 1.13t) over [0, 1] ≈ 0.448
        assert!(r.area > 0.40 && r.area < 0.50, "area {}", r.area);
    }

    #[test]
    fn chart_intent_level_below_axis_swaps_fill_boundaries() {
        let curves = [
            Curve::axis(),
            Curve {
                id: Some("level".into()),
                knots: Vec::new(),
                f: Box::new(|_| Some(-2.)),
            },
        ];
        let r = refit(
            0.,
            3.,
            Some([1., 0.2]),
            Some("level"),
            None,
            &curves,
            &[],
            (0., 4.),
        )
        .unwrap();
        assert_eq!(r.lower.as_deref(), Some("level"));
        assert!((r.area - 8.).abs() < 1e-6);
    }

    #[test]
    fn refit_updates_area_when_amplitude_or_phase_changes() {
        let make = |amp: f64, shift: f64| -> Vec<Curve<'static>> {
            vec![
                Curve {
                    id: Some("s".into()),
                    knots: Vec::new(),
                    f: Box::new(move |t| Some(amp * (PI * (t - shift)).sin())),
                },
                Curve::axis(),
            ]
        };
        let c1 = make(1.75, 0.0);
        let orig = find(&zigzag(0.2, 0.8, 0.4, 1.2), &c1, &[], (-1.0, 4.0), 4.0).unwrap();
        // Integral of 1.75·sin(πt) on [0, 1] = 3.5 / π ≈ 1.114
        assert!((orig.area - 3.5 / PI).abs() < 1e-3);

        // Increase amplitude to 2.75: refit stretches polygon and updates integral to 5.5 / π ≈ 1.751.
        let c2 = make(2.75, 0.0);
        let grown = refit(
            orig.a,
            orig.b,
            Some(orig.seed),
            orig.upper.as_deref(),
            orig.lower.as_deref(),
            &c2,
            &[],
            (-1.0, 4.0),
        )
        .unwrap();
        assert!((grown.area - 5.5 / PI).abs() < 1e-3, "{}", grown.area);
        let max_y = grown.polygon.iter().map(|p| p[1]).fold(0.0_f64, f64::max);
        assert!((max_y - 2.75).abs() < 1e-2, "{max_y}");

        // Shift phase by +0.9 so the old seed (0.5) is now in a negative trough: refit tracks the shifted lobe!
        let c3 = make(1.5, 0.9);
        let shifted = refit(
            grown.a,
            grown.b,
            Some(grown.seed),
            grown.upper.as_deref(),
            grown.lower.as_deref(),
            &c3,
            &[],
            (-1.0, 4.0),
        )
        .unwrap();
        assert!((shifted.a - 0.9).abs() < 1e-3, "{}", shifted.a);
        assert!((shifted.b - 1.9).abs() < 1e-3, "{}", shifted.b);
        assert!((shifted.area - 3.0 / PI).abs() < 1e-3, "{}", shifted.area);
    }

    /// A chart from −1 to 6 with a pulse train (period, width, height) and a line at 1.7.
    fn pulses(t0: f64, period: f64, width: f64, height: f64) -> Vec<Element> {
        let spec = crate::diagram::Spec::signal();
        let mut chart = crate::model::Diagram {
            id: "c".into(),
            x: 40.0,
            y: 70.0,
            w: 380.0,
            h: 175.0,
            rot: None,
            s: Map::new(),
            extra: Map::new(),
        };
        spec.write_into(&mut chart.s);
        let axes = Axes::of(&chart).unwrap();
        let mut train = Signal::new(Form::Rect, t0, height);
        (train.period, train.width) = (Some(period), width);
        let mut level = Signal::new(Form::Line, 0.0, 0.0);
        (level.height, level.base) = (0.0, 1.7);
        let shape = |s: Signal, id: &str| {
            Element::Shape(s.shape(&axes, id.into(), "BALLPOINT", -16777216, 2.0))
        };
        vec![
            shape(train, "train"),
            shape(level, "level"),
            Element::Diagram(chart),
        ]
    }

    fn put(els: &mut Vec<Element>, id: &str, at: Point) -> Region {
        let axes = axes_in(els);
        let shapes: Vec<Shape> = els
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) if s.k == crate::signal::KIND => Some(s.clone()),
                _ => None,
            })
            .collect();
        let (curves, bounds) = chart_curves_and_bounds(els, &axes, None);
        let (l, r) = (at[0] - 0.1, at[0] + 0.1);
        let marks = zigzag(l, r, at[1] - 0.1, at[1] + 0.1);
        let found = find(&marks, &curves, &bounds, axes.x_range(), 3.0).expect("a face");
        drop(curves);
        let mut area = shapes[0].clone();
        area.id = id.into();
        area.k = "FREE".into();
        area.extra = Map::new();
        write_marked_area(&mut area, &axes, &found, &shapes, &bounds);
        els.insert(0, Element::Shape(area));
        found
    }

    fn axes_in(els: &[Element]) -> Axes {
        let Some(Element::Diagram(d)) = els.last() else {
            panic!("the chart comes last")
        };
        Axes::of(d).unwrap()
    }

    fn change(els: &mut [Element], edit: impl Fn(&mut Signal)) {
        let axes = axes_in(els);
        for e in els.iter_mut() {
            if let Element::Shape(s) = e {
                if s.id == "train" {
                    let mut sig = Signal::of(s).unwrap();
                    edit(&mut sig);
                    sig.apply(s, &axes);
                }
            }
        }
        refit_chart_areas(els, "c");
    }

    fn area_of<'a>(els: &'a [Element], id: &str) -> &'a Shape {
        els.iter()
            .find_map(|e| match e {
                Element::Shape(s) if s.id == id => Some(s),
                _ => None,
            })
            .unwrap()
    }

    /// User test 2026-12-23: the integral of a pulse ran from 1.998 to 3.001.
    #[test]
    fn the_limits_and_the_integral_of_a_pulse_are_exact() {
        let mut els = pulses(0.0, 2.0, 1.0, 1.0);
        let pulse = put(&mut els, "a", [2.5, 0.5]);
        assert!(
            (pulse.a - 2.0).abs() < 1e-9 && (pulse.b - 3.0).abs() < 1e-9,
            "{pulse:?}"
        );
        assert!((pulse.area - 1.0).abs() < 1e-9);
        let band = put(&mut els, "b", [1.5, 1.4]);
        assert!((band.area - 8.9).abs() < 1e-9, "{}", band.area);
        // The outline has the corners of every pulse, no slanted edge.
        for w in band.polygon.windows(2) {
            let (dx, dy) = ((w[1][0] - w[0][0]).abs(), (w[1][1] - w[0][1]).abs());
            assert!(dx < 1e-6 || dy < 1e-6, "{w:?}");
        }
    }

    /// User test 2026-12-23: while the period was dragged two areas slid into the same pulse.
    #[test]
    fn an_area_stays_under_its_pulse_while_the_train_changes() {
        let mut els = pulses(0.0, 2.0, 1.0, 1.0);
        put(&mut els, "second", [2.5, 0.5]);
        put(&mut els, "third", [4.5, 0.5]);
        put(&mut els, "band", [1.5, 1.4]);
        let mut period = 2.0;
        while period > 0.62 {
            period -= 0.013;
            change(&mut els, |s| {
                (s.period, s.width) = (Some(period), period / 2.0)
            });
            for (id, k) in [("second", 1.0), ("third", 2.0)] {
                let info = &area_of(&els, id).extra["area"];
                let (a, b) = (info["a"].as_f64().unwrap(), info["b"].as_f64().unwrap());
                assert!((a - k * period).abs() < 1e-6, "{id} at T = {period}: {a}");
                assert!(
                    (b - (k + 0.5) * period).abs() < 1e-6,
                    "{id} at T = {period}: {b}"
                );
            }
            let band = &area_of(&els, "band").extra["area"];
            assert_eq!(
                [band["a"].as_f64(), band["b"].as_f64()],
                [Some(-1.0), Some(6.0)]
            );
        }
        // The start moves: the area goes along.
        change(&mut els, |s| s.t0 += 0.3);
        let a = area_of(&els, "third").extra["area"]["a"].as_f64().unwrap();
        assert!((a - 2.0 * period - 0.3).abs() < 1e-6, "{a}");
        // Its pulse leaves the picture: the area waits for it and does not take another one.
        change(&mut els, |s| (s.period, s.width) = (Some(3.5), 1.0));
        assert!(area_of(&els, "third").p.is_empty());
        assert!(!area_of(&els, "second").p.is_empty());
        change(&mut els, |s| (s.period, s.width) = (Some(2.0), 1.0));
        let a = area_of(&els, "third").extra["area"]["a"].as_f64().unwrap();
        assert!((a - 4.3).abs() < 1e-6, "{a}");
    }
}
