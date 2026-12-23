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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Back and forth many times: nothing else it could be.
    Scribble,
    /// Back and forth, but only just.
    Loose,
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
        matches!(self.kind, Kind::Scribble | Kind::Painted)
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

/// The hatching the newest (last) of the `recent` strokes belongs to.
pub fn hatching(recent: &[Mark]) -> Option<Hatching> {
    let newest = recent.last()?;
    let one = |kind| Hatching {
        marks: vec![newest.clone()],
        kind,
    };
    // Straight first: the trembling of a very short stroke looks like back and forth.
    let Some(angle) = slant(&newest.points) else {
        let turns = signal_region::turns(&newest.points);
        if signal_region::is_scribble(&newest.points) {
            // An M or a W turns back three times as well.
            return Some(one(if turns >= 5 {
                Kind::Scribble
            } else {
                Kind::Loose
            }));
        }
        let [l, t, r, b] = extent(&newest.points);
        let far = length(&newest.points) >= 1.9 * (r - l).hypot(b - t);
        return (far && turns >= 2).then(|| one(Kind::Loose));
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
    let marks: Vec<Vec<Point>> = (hatching.marks.iter())
        .map(|m| m.points.iter().map(|p| axes.axis(*p)).collect())
        .collect();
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
    let filled = match hatching.kind {
        Kind::Painted => true,
        Kind::Scribble => mostly || through(0.3),
        Kind::Loose => mostly && share_inside(&all, &found, y1 - y0) >= 0.8,
        Kind::Lines => (mostly || through(0.4)) && share_inside(&all, &found, y1 - y0) >= 0.8,
    };
    filled.then_some(found)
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
        assert!(hatching(&[l(0), l(1)]).is_none());
        let three = hatching(&[l(0), l(1), l(2)]).unwrap();
        assert_eq!(three.marks.len(), 3);
        assert!(three.is_lines() && !three.is_sure());
        // Drawn the other way round it is the same line.
        let mut back = l(2);
        back.points.reverse();
        assert!(hatching(&[l(0), l(1), back]).is_some());
        // An × and a tick beside it, or strokes far apart.
        let cross = line(7, [0.0, 8.0], [22.0, 40.0]);
        assert!(hatching(&[l(0), cross, l(1)]).is_none());
        let far = line(8, [200.0, 40.0], [222.0, 8.0]);
        assert!(hatching(&[l(0), l(1), far]).is_none());
    }

    #[test]
    fn an_n_is_only_a_loose_hatching() {
        let mut n = line(0, [0.0, 40.0], [2.0, 0.0]).points;
        n.extend(line(0, [2.0, 0.0], [22.0, 40.0]).points);
        n.extend(line(0, [22.0, 40.0], [24.0, 0.0]).points);
        let h = hatching(&[Mark {
            id: "n".into(),
            points: n,
        }])
        .unwrap();
        assert!(!h.is_sure() && !h.is_lines());
        assert!(hatching(&[line(0, [0.0, 0.0], [80.0, 3.0])]).is_none());
    }
}
