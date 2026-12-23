//! Which of the last strokes hatch a face of a chart: one stroke back and forth, or a few parallel ones beside each
//! other (`///`), as in a textbook. What they mean is always the face they lie in ([`crate::signal_region::find`]),
//! bounded by all curves around it. A stroke that could be something else as well (three strokes of an N) counts only
//! when it fills a good part of a face; in doubt it stays ink. Runs once on pen lift.

use crate::signal::Axes;
use crate::signal_region::{self, Bound, Curve, Region};

type Point = [f64; 2];

/// A stroke with its points on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: String,
    pub points: Vec<Point>,
}

/// Strokes that hatch something together.
#[derive(Clone, Debug, PartialEq)]
pub struct Hatching {
    pub marks: Vec<Mark>,
    kind: Kind,
    /// One stroke again and again over the same ground, however small a part of the face that is.
    dense: bool,
    /// A coarse zigzag, larger than anybody writes.
    coarse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Back and forth many times: nothing else it could be.
    Scribble,
    /// Back and forth, but only just.
    Loose,
    /// Several strokes one after the other, none of them enough on its own.
    Together,
    /// Separate parallel strokes.
    Lines,
    /// Painted with the highlighter, however little: nobody writes with it.
    Painted,
}

impl Hatching {
    /// Separate strokes: the look of the fill is a hatching too.
    pub fn is_lines(&self) -> bool {
        self.kind == Kind::Lines
    }

    /// The same strokes made with a highlighter.
    pub fn painted(self) -> Hatching {
        Hatching {
            kind: Kind::Painted,
            ..self
        }
    }

    pub fn is_sure(&self) -> bool {
        self.dense || matches!(self.kind, Kind::Scribble | Kind::Painted)
    }

    /// The strokes before it that were not enough on their own and lie in the same face: they belong to it as well.
    pub fn take_in(&mut self, waiting: &[Mark], face: &Region, axes: &Axes) {
        let (y0, y1) = axes.y_range();
        for mark in waiting {
            let known = self.marks.iter().any(|m| m.id == mark.id);
            if !known && share_inside(&on_axes(mark, axes), face, y1 - y0) >= 0.8 {
                self.marks.insert(0, mark.clone());
            }
        }
    }

    /// Direction of its lines, for the ones that follow ([`goes_on`]).
    pub fn slant(&self) -> Option<f64> {
        slant(&self.marks.last()?.points)
    }
}

fn extent(pts: &[Point]) -> [f64; 4] {
    pts.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[l, t, r, b], p| [l.min(p[0]), t.min(p[1]), r.max(p[0]), b.max(p[1])],
    )
}

fn length(pts: &[Point]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

fn on_axes(mark: &Mark, axes: &Axes) -> Vec<Point> {
    mark.points.iter().map(|p| axes.axis(*p)).collect()
}

/// Lengths of the ways between the turning points of a stroke, measured along `dir`.
fn ways(pts: &[Point], dir: Point) -> Vec<f64> {
    let [l, t, r, b] = extent(pts);
    let noise = 0.055 * (r - l).hypot(b - t);
    let along = |p: &Point| p[0] * dir[0] + p[1] * dir[1];
    let mut out = Vec::new();
    let (mut from, mut far) = (along(&pts[0]), along(&pts[0]));
    for v in pts[1..].iter().map(along) {
        let back = (far - v) * (far - from).signum();
        if far == from || back <= 0.0 {
            far = v;
        } else if back >= noise {
            out.push((far - from).abs());
            (from, far) = (far, v);
        }
    }
    out.push((far - from).abs());
    out.retain(|w| *w >= noise);
    out
}

/// How often a stroke goes over the same ground: ways that each reach over a good part of it, in the direction with the most
/// of them. Writing moves on to the right instead.
fn passes(pts: &[Point], least: f64) -> usize {
    let across = |dir: Point| {
        let span = pts.iter().map(|p| p[0] * dir[0] + p[1] * dir[1]);
        let (lo, hi) = span.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
        hi - lo
    };
    (0..6)
        .map(|i| {
            let (sin, cos) = (f64::from(i) * 30.0).to_radians().sin_cos();
            let span = across([cos, sin]);
            if span < least || across([-sin, cos]) > 1.2 * span {
                return 0;
            }
            let ways = ways(pts, [cos, sin]);
            ways.iter().filter(|w| **w >= 0.4 * span).count()
        })
        .max()
        .unwrap_or(0)
}

/// Size on the screen (px) beyond which a stroke that goes back and forth is hardly a letter.
const LARGE: f64 = 30.0;

/// Whether a stroke that stayed ink may be part of a hatching: it goes back and forth and is larger than writing.
/// `zoom`: from the page to the screen.
pub fn may_go_on(pts: &[Point], zoom: f64) -> bool {
    if pts.len() < 4 || slant(pts).is_some() {
        return false;
    }
    let [l, t, r, b] = extent(pts);
    (r - l).max(b - t) * zoom >= LARGE
        && ways(pts, [1.0, 0.0]).len().max(ways(pts, [0.0, 1.0]).len()) >= 3
        && length(pts) >= 1.5 * (r - l).hypot(b - t)
}

/// Direction (degrees, 0–180) of a short, slanted, fairly straight stroke: one line of a hatching.
pub fn slant(pts: &[Point]) -> Option<f64> {
    let (a, b) = (*pts.first()?, *pts.last()?);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let chord = dx.hypot(dy);
    if !(6.0..=220.0).contains(&chord) || length(pts) > chord * 1.2 + 4.0 {
        return None;
    }
    let steep = dy.abs().atan2(dx.abs()).to_degrees();
    (18.0..=83.0)
        .contains(&steep)
        .then(|| dy.atan2(dx).to_degrees().rem_euclid(180.0))
}

/// The last short line in a corner of the face: too short to have a direction.
fn is_stub(pts: &[Point]) -> bool {
    let [l, t, r, b] = extent(pts);
    (r - l).hypot(b - t) <= 11.0 && length(pts) <= 20.0
}

/// Whether two directions are those of parallel strokes.
fn parallel(a: f64, b: f64) -> bool {
    let d = (a - b).abs();
    d.min(180.0 - d) <= 24.0
}

/// Several strokes that go back and forth, one after the other ([`may_go_on`]): together they are a hatching if they
/// lie in one face.
pub fn together(waiting: &[Mark], newest: &Mark, zoom: f64) -> Option<Hatching> {
    let more = !waiting.is_empty() && may_go_on(&newest.points, zoom);
    more.then(|| Hatching {
        marks: waiting.iter().chain([newest]).cloned().collect(),
        kind: Kind::Together,
        dense: false,
        coarse: false,
    })
}

/// What the user says is a hatching: it only has to lie in one face.
pub fn asked(newest: Mark, waiting: &[Mark]) -> Hatching {
    let older = waiting.iter().filter(|m| m.id != newest.id).cloned();
    Hatching {
        marks: older.chain([newest.clone()]).collect(),
        kind: Kind::Together,
        dense: false,
        coarse: false,
    }
}

/// The hatching the newest (last) of the `recent` strokes belongs to. `zoom`: from the page to the screen.
pub fn hatching(recent: &[Mark], zoom: f64) -> Option<Hatching> {
    let newest = recent.last()?;
    let one = |kind| Hatching {
        marks: vec![newest.clone()],
        kind,
        dense: false,
        coarse: false,
    };
    // Straight first: the trembling of a very short stroke looks like back and forth.
    let Some(angle) = slant(&newest.points) else {
        if newest.points.len() < 4 {
            return None;
        }
        let turns = signal_region::turns(&newest.points);
        let dense = passes(&newest.points, LARGE / zoom) >= 5;
        let mut ways = ways(&newest.points, [0.0, 1.0]);
        ways.sort_by(f64::total_cmp);
        let coarse = ways.len() >= 6 && ways[ways.len() / 2] * zoom >= 0.7 * LARGE;
        let [l, t, r, b] = extent(&newest.points);
        let far = length(&newest.points) >= 1.9 * (r - l).hypot(b - t);
        // An M or a W turns back three times as well.
        let kind = if signal_region::is_scribble(&newest.points) && turns >= 5 {
            Kind::Scribble
        } else if signal_region::is_scribble(&newest.points) || far && turns >= 2 || dense || coarse
        {
            Kind::Loose
        } else {
            return None;
        };
        return Some(Hatching {
            dense,
            coarse,
            ..one(kind)
        });
    };
    let mut marks: Vec<Mark> = vec![newest.clone()];
    for mark in recent.iter().rev().skip(1) {
        let own = match slant(&mark.points) {
            Some(own) => own,
            None if is_stub(&mark.points) => angle,
            None => break,
        };
        let near = {
            let [l, t, r, b] = extent(&mark.points);
            let [cl, ct, cr, cb] = extent(&marks[marks.len() - 1].points);
            let (gx, gy) = ((l - cr).max(cl - r).max(0.0), (t - cb).max(ct - b).max(0.0));
            // Side by side, not end to end (a zigzag of single strokes, a dashed line).
            let beside = (t.max(ct) - b.min(cb)) < 0.0;
            gx.hypot(gy) <= 40.0 && beside
        };
        if !near || !parallel(own, angle) {
            break;
        }
        marks.push(mark.clone());
    }
    marks.reverse();
    let lines = marks.iter().filter(|m| slant(&m.points).is_some()).count();
    (lines >= 3).then_some(Hatching {
        marks,
        kind: Kind::Lines,
        dense: false,
        coarse: false,
    })
}

/// The face the hatching lies in.
pub fn face(
    hatching: &Hatching,
    axes: &Axes,
    curves: &[Curve],
    bounds: &[Bound],
) -> Option<Region> {
    let (y0, y1) = axes.y_range();
    let marks: Vec<Vec<Point>> = hatching.marks.iter().map(|m| on_axes(m, axes)).collect();
    let all: Vec<Point> = marks.iter().flatten().copied().collect();
    let found = signal_region::find(&all, curves, bounds, axes.x_range(), y1 - y0)?;
    // Whatever could be writing as well must fill the face: the strokes together reach over most of it, or go through
    // a good part of it from bottom to top where they are (a long face is hatched in one place).
    let ([l, t, r, b], [fl, ft, fr, fb]) = (extent(&all), extent(&found.polygon));
    let part = |a: f64, b: f64, lo: f64, hi: f64| (b.min(hi) - a.max(lo)) / (hi - lo).max(1e-9);
    let mostly = part(l, r, fl, fr) >= 0.5 && part(t, b, ft, fb) >= 0.5;
    // Median over the strokes, each at its own place.
    let through = |least: f64| {
        let mut part: Vec<f64> = marks
            .iter()
            .map(|m| {
                let [l, t, r, b] = extent(m);
                signal_region::region_bounds_at(&found, 0.5 * (l + r), 0.0)
                    .map_or(0.0, |(lo, hi)| part(t, b, lo, hi))
            })
            .collect();
        part.sort_by(f64::total_cmp);
        part[part.len() / 2] >= least
    };
    let inside = || share_inside(&all, &found, y1 - y0) >= 0.8;
    let filled = match hatching.kind {
        Kind::Painted => true,
        Kind::Together => (marks.iter()).all(|m| share_inside(m, &found, y1 - y0) >= 0.8),
        Kind::Scribble => mostly || through(0.3),
        Kind::Loose => mostly && inside(),
        Kind::Lines => (mostly || through(0.4)) && inside(),
    };
    // A signal drawn by hand goes on through most of the chart.
    let (x0, x1) = axes.x_range();
    let coarse = hatching.coarse && r - l <= 0.35 * (x1 - x0) && through(0.2);
    let filled = filled || ((hatching.dense || coarse) && inside());
    filled.then_some(found)
}

/// Whether a stroke that fits a periodic signal as well hatches a face instead. Drawn from left to right with round
/// turns, a hatching looks like a wave, but it stays in one face and its lines are long for the gaps between them. In
/// a face the curves close on both sides no wave has room for that; in one that runs on to the ends of the chart
/// (under a constant) the lines have to stand really close, or take up only a small part of the axis.
pub fn instead_of_wave(points: &[Point], axes: &Axes, curves: &[Curve], bounds: &[Bound]) -> bool {
    let [l, t, r, b] = extent(points);
    let (width, height) = (r - l, b - t);
    if points.len() < 8 || width <= 0.0 || height <= 0.0 {
        return false;
    }
    let turns = signal_region::turns_along(points, 1, 4.0 * height);
    let steep = length(points) / width;
    let ((x0, x1), (y0, y1)) = (axes.x_range(), axes.y_range());
    let pts: Vec<Point> = points.iter().map(|p| axes.axis(*p)).collect();
    // Nobody draws a signal with that many waves on so small a part of its axis.
    let [from, _, to, _] = extent(&pts);
    let crowded = turns >= 5 && steep >= 1.5 && to - from <= 0.25 * (x1 - x0);
    if !crowded && (turns < 4 || steep < 2.0) {
        return false;
    }
    let Some(face) = signal_region::find(&pts, curves, bounds, (x0, x1), y1 - y0) else {
        return false;
    };
    let edge = 0.01 * (x1 - x0);
    let closed = face.a > x0 + edge && face.b < x1 - edge;
    (closed || crowded || (turns >= 5 && steep >= 3.5)) && share_inside(&pts, &face, y1 - y0) >= 0.8
}

/// Part of the points (axis units) that lie in the face, give or take a little.
fn share_inside(pts: &[Point], face: &Region, y_span: f64) -> f64 {
    let (tol_t, tol_y) = ((face.b - face.a) * 0.03, y_span * 0.04);
    let inside = pts.iter().filter(|p| {
        signal_region::region_bounds_at(face, p[0], tol_t)
            .is_some_and(|(lo, hi)| (lo - tol_y..=hi + tol_y).contains(&p[1]))
    });
    inside.count() as f64 / pts.len().max(1) as f64
}

/// Whether a stroke goes on hatching a face that was just filled with lines of the direction `along`: it is part of
/// that, not something new.
pub fn goes_on(points: &[Point], along: f64, polygon: &[Point], axes: &Axes) -> bool {
    let same = slant(points).map_or_else(|| is_stub(points), |own| parallel(own, along));
    if !same || polygon.len() < 4 {
        return false;
    }
    let [a, _, b, _] = extent(polygon);
    let face = Region {
        a,
        b,
        upper: None,
        lower: None,
        uppers: Vec::new(),
        lowers: Vec::new(),
        seed: [0.0, 0.0],
        area: 0.0,
        polygon: polygon.to_vec(),
    };
    let (y0, y1) = axes.y_range();
    let pts: Vec<Point> = points.iter().map(|p| axes.axis(*p)).collect();
    share_inside(&pts, &face, y1 - y0) >= 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: usize, a: Point, b: Point) -> Mark {
        Mark {
            id: format!("m{id}"),
            points: (0..=12)
                .map(|i| {
                    let u = f64::from(i) / 12.0;
                    [a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]
                })
                .collect(),
        }
    }

    #[test]
    fn three_parallel_strokes_are_a_hatching_two_or_a_cross_are_not() {
        let l = |i: usize| {
            let x = i as f64 * 9.0;
            line(i, [x, 40.0], [x + 22.0, 8.0])
        };
        assert!(hatching(&[l(0), l(1)], 1.0).is_none());
        let three = hatching(&[l(0), l(1), l(2)], 1.0).unwrap();
        assert_eq!(three.marks.len(), 3);
        assert!(three.is_lines() && !three.is_sure());
        // Drawn the other way round it is the same line.
        let mut back = l(2);
        back.points.reverse();
        assert!(hatching(&[l(0), l(1), back], 1.0).is_some());
        // An × and a tick beside it, or strokes far apart.
        let cross = line(7, [0.0, 8.0], [22.0, 40.0]);
        assert!(hatching(&[l(0), cross, l(1)], 1.0).is_none());
        let far = line(8, [200.0, 40.0], [222.0, 8.0]);
        assert!(hatching(&[l(0), l(1), far], 1.0).is_none());
    }

    #[test]
    fn an_n_is_only_a_loose_hatching() {
        let mut n = line(0, [0.0, 40.0], [2.0, 0.0]).points;
        n.extend(line(0, [2.0, 0.0], [22.0, 40.0]).points);
        n.extend(line(0, [22.0, 40.0], [24.0, 0.0]).points);
        let h = hatching(
            &[Mark {
                id: "n".into(),
                points: n,
            }],
            1.0,
        )
        .unwrap();
        assert!(!h.is_sure() && !h.is_lines());
        assert!(hatching(&[line(0, [0.0, 0.0], [80.0, 3.0])], 1.0).is_none());
    }
}
