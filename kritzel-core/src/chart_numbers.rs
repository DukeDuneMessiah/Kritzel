//! Keeps the numbers of the axes readable where a curve runs through them.
//!
//! A sine that crosses the time axis at every whole second would strike out the number below each crossing. By hand
//! one writes such a number a little to the side; [`nudges`] does the same: a number a curve runs through moves to the
//! free side of its tick, all others stay. The result belongs to the chart (key `nd`) and is worked out again whenever
//! a curve changes ([`crate::chart_legend::refreshed`]), never while drawing a frame.

use crate::diagram::{self, Geo, Glyphs, Nudge, Number};
use crate::model::Shape;
use crate::signal;

type Point = [f64; 2];

/// Length of the part of `a`–`b` inside the box (left, top, right, bottom).
fn inside(a: Point, b: Point, [l, t, r, bot]: [f64; 4]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (d, near, far) in [(dx, l - a[0], r - a[0]), (dy, t - a[1], bot - a[1])] {
        if d.abs() < 1e-12 {
            if near > 0.0 || far < 0.0 {
                return 0.0;
            }
            continue;
        }
        let (p, q) = (near / d, far / d);
        from = from.max(p.min(q));
        to = to.min(p.max(q));
    }
    (to - from).max(0.0) * dx.hypot(dy)
}

/// Where a number may stand instead, nearest first: offsets in digit heights from its usual place.
fn places(n: &Number, size: f64) -> Vec<Point> {
    let w = n.width / size;
    let [x, y] = [(n.at[0] - n.left) / size, (n.at[1] - n.baseline) / size];
    if n.v == Nudge::NAME {
        // Higher above the end of its axis.
        return vec![[0.0, -0.5], [0.0, -1.0], [0.0, -1.5], [0.0, -2.0]];
    }
    if n.x {
        // Beside the tick below the axis, else the same above it.
        let (right, left) = (x + 0.32, x - w - 0.32);
        let above = y - 0.55;
        vec![
            [right, 0.0],
            [left, 0.0],
            [right, above],
            [left, above],
            [0.0, above],
        ]
    } else {
        // Above or below its tick, else further out, else on the other side of the axis.
        let (up, down) = (y - 0.2, y + 1.2);
        let other = x + 0.63;
        vec![
            [0.0, up],
            [0.0, down],
            [-0.6, 0.0],
            [-1.2, 0.0],
            [-1.8, 0.0],
            [other, 0.0],
            [other, up],
            [other, down],
        ]
    }
}

/// The lines a curve is drawn with: one polyline, or the pieces of a curve cut at the frame.
fn drawn(shape: &Shape) -> Vec<Vec<Point>> {
    signal::paths(shape).unwrap_or_else(|| vec![shape.p.as_chunks::<2>().0.to_vec()])
}

/// The numbers that move aside for the curves of an unturned chart.
pub fn nudges(geo: &Geo, signals: &[Shape], glyphs: &Glyphs) -> Vec<Nudge> {
    if geo.rot != 0.0 || signals.is_empty() || geo.spec.kind != 0 {
        return Vec::new();
    }
    let lines: Vec<Vec<Point>> = signals.iter().flat_map(drawn).collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let size = diagram::eff_size(geo);
    let numbers = diagram::numbers(geo, glyphs);
    let pad = 0.1 * size;
    let spot = |n: &Number, [dx, dy]: Point| {
        let (l, b) = (n.left + dx * size, n.baseline + dy * size);
        // A name is raised clear of the curve, not onto it.
        let pad = if n.v == Nudge::NAME { 3.0 * pad } else { pad };
        [l - pad, b - size - pad, l + n.width + pad, b + pad]
    };
    let struck = |r: [f64; 4]| -> f64 {
        lines
            .iter()
            .flat_map(|l| l.windows(2))
            .map(|s| inside(s[0], s[1], r))
            .sum::<f64>()
            / size
    };
    let mut out = Vec::new();
    for n in &numbers {
        let now = struck(spot(n, [0.0, 0.0]));
        if now < 0.12 {
            continue;
        }
        let mut best = (now, [0.0, 0.0]);
        for (i, d) in places(n, size).into_iter().enumerate() {
            let cost = struck(spot(n, d)) + 0.03 * (i + 1) as f64;
            if cost < best.0 - 0.05 {
                best = (cost, d);
            }
        }
        if best.1 != [0.0, 0.0] {
            let round = |v: f64| (v * 100.0).round() / 100.0;
            out.push(Nudge {
                x: n.x,
                v: n.v,
                by: best.1.map(round),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;
    use crate::signal::{Axes, Form, Signal};

    fn geo(y: [f64; 2]) -> Geo {
        let mut s = serde_json::Map::new();
        let mut spec = Spec::signal();
        [spec.y.min, spec.y.max] = y;
        spec.write_into(&mut s);
        let d = serde_json::from_value(serde_json::json!({
            "id": "d", "x": 100.0, "y": 100.0, "w": 330.0, "h": 170.0, "s": s
        }))
        .unwrap();
        Geo::from_element(&d)
    }

    fn sine(geo: &Geo) -> Shape {
        let axes = Axes::from_geo(geo.clone()).unwrap();
        let s = Signal {
            form: Form::Sine,
            base: 0.0,
            height: 1.5,
            t0: 0.0,
            width: 2.0,
            period: Some(2.0),
            from: None,
            to: None,
        };
        s.shape(&axes, "s".into(), "BALLPOINT", -1, 2.0)
    }

    #[test]
    fn a_sine_through_the_numbers_moves_each_to_its_free_side() {
        // Cut at the frame, and whole.
        for y in [[-1., 2.], [-2., 2.]] {
            moves_aside(geo(y));
        }
    }

    fn moves_aside(geo: Geo) {
        let g = Glyphs::default();
        let shape = sine(&geo);
        let moved = nudges(&geo, std::slice::from_ref(&shape), &g);
        let of = |v: f64| moved.iter().find(|n| n.x && (n.v - v).abs() < 1e-9);
        // Falling through 1: the curve is right below the axis, the number goes left. Rising through 2: right.
        assert!(of(1.0).unwrap().by[0] < 0.0);
        assert!(of(2.0).unwrap().by[0] > 0.0);
        // Nothing runs through a number any more.
        let mut next = geo.clone();
        next.spec.nudged = moved;
        let lines = drawn(&shape);
        let size = diagram::eff_size(&next);
        for n in diagram::numbers(&next, &g) {
            let by = next.spec.nudge(n.x, n.v);
            let (l, b) = (n.left + by[0] * size, n.baseline + by[1] * size);
            let r = [l, b - size, l + n.width, b];
            let over: f64 = lines
                .iter()
                .flat_map(|l| l.windows(2))
                .map(|s| inside(s[0], s[1], r))
                .sum();
            assert!(over < 0.2 * size, "{} at {}: {over}", n.v, n.x);
        }
    }

    #[test]
    fn numbers_stay_without_a_curve_through_them() {
        let geo = geo([-1., 2.]);
        assert!(nudges(&geo, &[], &Glyphs::default()).is_empty());
        let axes = Axes::from_geo(geo.clone()).unwrap();
        let line = Signal {
            form: Form::Line,
            base: 1.4,
            height: 0.0,
            t0: 0.0,
            width: 5.0,
            period: None,
            from: None,
            to: None,
        };
        let line = line.shape(&axes, "c".into(), "BALLPOINT", -1, 2.0);
        assert!(nudges(&geo, &[line], &Glyphs::default()).is_empty());
    }
}
