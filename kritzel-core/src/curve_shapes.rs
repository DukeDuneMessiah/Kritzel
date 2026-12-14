//! Open curves for "draw and hold": semicircles (`ARC`), curved arrows (`CURVE_ARROW`) and smooth curves (`CURVE`).
//!
//! They store the clean curve itself as a polyline in the shape's control points. Moving, rotating and stretching are
//! therefore exact, and older versions, which draw unknown kinds as their points, still show the curve.
use crate::diagram_edit::fit_sine_at;
use crate::shape_recognition::{arrow_head_follows, distance, shape, RecognizedShape};
use std::f64::consts::PI;

type Point = [f64; 2];

/// Segments of a stored curve: smooth at any zoom that is realistic for hand-drawn shapes.
const SEGMENTS: usize = 48;
/// Samples of the drawn stroke used for fitting and for finding the arrow head.
const SAMPLES: usize = 128;

/// Is this a stored open curve?
pub fn is_curve(kind: &str) -> bool {
    matches!(kind, "ARC" | "CURVE_ARROW" | "CURVE")
}

/// Radius of the rounded corners of right-angle arrows (page points); short legs get a smaller one.
const ELBOW_RADIUS: f64 = 8.0;

/// Replaces each inner corner of the polyline by a small round bend (quadratic curve with the corner as control
/// point), at most `radius` and at most half of each adjacent leg.
fn round_corners(points: &[Point], radius: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = vec![points[0]];
    for w in points.windows(3) {
        let (a, c, b) = (w[0], w[1], w[2]);
        let (la, lb) = (distance(a, c), distance(c, b));
        let r = radius.min(la / 2.0).min(lb / 2.0);
        if r < 0.5 {
            out.push(c);
            continue;
        }
        let p0 = [c[0] + (a[0] - c[0]) / la * r, c[1] + (a[1] - c[1]) / la * r];
        let p2 = [c[0] + (b[0] - c[0]) / lb * r, c[1] + (b[1] - c[1]) / lb * r];
        const STEPS: usize = 8;
        for i in 0..=STEPS {
            let t = i as f64 / STEPS as f64;
            let u = 1.0 - t;
            out.push([
                u * u * p0[0] + 2.0 * u * t * c[0] + t * t * p2[0],
                u * u * p0[1] + 2.0 * u * t * c[1] + t * t * p2[1],
            ]);
        }
    }
    out.push(*points.last().expect("three points"));
    out.dedup_by(|a, b| distance(*a, *b) < 1e-6);
    out
}

/// Right-angle arrow from `start` to `end` (user request 2026-11-30): first along the longer direction, then along
/// the shorter one, with a small rounded corner; stored as a `CURVE_ARROW` path, so the head follows the last part.
/// A drag that is (almost) straight gives a straight arrow.
pub fn elbow_arrow(start: Point, end: Point) -> Vec<f64> {
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    let corner = if dx.abs() >= dy.abs() {
        [end[0], start[1]]
    } else {
        [start[0], end[1]]
    };
    let path = if dx.abs().min(dy.abs()) < 1.0 {
        vec![start, end]
    } else {
        round_corners(&[start, corner, end], ELBOW_RADIUS)
    };
    path.into_iter().flatten().collect()
}

/// How far (page points) the pen has to leave the current leg sideways before the elbow arrow turns.
const ELBOW_TURN: f64 = 14.0;
/// Arc length (page points) over which the turn detection follows a slow sideways drift of the hand.
const ELBOW_DRIFT: f64 = 40.0;

/// One axis-aligned leg of a right-angle arrow while it is being drawn.
struct Leg {
    horizontal: bool,
    /// Sum and count of the sideways coordinates drawn on this leg (its position is their mean).
    sum: f64,
    count: f64,
    /// Sideways coordinate the turn detection compares with: follows slow drift, not a turn.
    follow: f64,
}

impl Leg {
    fn new(horizontal: bool, at: Point) -> Self {
        let cross = if horizontal { at[1] } else { at[0] };
        Leg {
            horizontal,
            sum: cross,
            count: 1.0,
            follow: cross,
        }
    }
    fn cross(&self, p: Point) -> f64 {
        if self.horizontal {
            p[1]
        } else {
            p[0]
        }
    }
    fn position(&self) -> f64 {
        self.sum / self.count
    }
}

/// Right-angle arrow along a drawn path (user request 2026-11-30, steps like a connector): the path is followed from
/// its start, and a new axis-aligned leg begins only when the pen leaves the current one sideways by
/// [`ELBOW_TURN`]. Legs that are finished never change again, so the arrow stays calm while it is drawn (user report
/// 2026-12-12: the last bends jumped around). One leg falls back to the single elbow of [`elbow_arrow`].
pub fn elbow_path(points: &[Point]) -> Option<Vec<f64>> {
    let (start, end) = (*points.first()?, *points.last()?);
    if length(points) < 8.0 {
        return None;
    }
    let mut legs: Vec<Leg> = Vec::new();
    // Arc length at each point, and the index of the point about one turn distance back.
    let mut arc = vec![0.0; points.len()];
    let mut back = 0;
    for (i, &p) in points.iter().enumerate().skip(1) {
        let step = distance(points[i - 1], p);
        arc[i] = arc[i - 1] + step;
        while arc[i] - arc[back + 1] >= ELBOW_TURN {
            back += 1;
        }
        let Some(leg) = legs.last_mut() else {
            // The first leg runs along the direction the pen first clearly moves in; it starts exactly at `start`.
            let (dx, dy) = (p[0] - start[0], p[1] - start[1]);
            if dx.hypot(dy) >= ELBOW_TURN {
                let mut first = Leg::new(dx.abs() >= dy.abs(), start);
                first.count = f64::INFINITY; // stays at the start's coordinate
                legs.push(first);
            }
            continue;
        };
        let cross = leg.cross(p);
        // A turn: far off the leg, and the pen goes mostly sideways now (a diagonal drag is no staircase).
        let (dx, dy) = (p[0] - points[back][0], p[1] - points[back][1]);
        let sideways = if leg.horizontal {
            dy.abs() > dx.abs()
        } else {
            dx.abs() > dy.abs()
        };
        if (cross - leg.follow).abs() > ELBOW_TURN && sideways {
            // A turn: the new leg is perpendicular and sits where the pen goes now.
            let horizontal = !leg.horizontal;
            legs.push(Leg::new(horizontal, p));
            continue;
        }
        // Points already swinging into the next leg do not move this one.
        let calm = (cross - leg.follow).abs() <= ELBOW_TURN / 2.0;
        leg.follow += (cross - leg.follow) * (step / ELBOW_DRIFT).min(1.0);
        if calm && leg.count.is_finite() {
            leg.sum += cross;
            leg.count += 1.0;
        }
    }
    if legs.len() < 2 {
        return Some(elbow_arrow(start, end));
    }
    // Corners where neighbouring legs meet. The last leg runs level with the pen, so the tip is where the pen is.
    let count = legs.len();
    let pos = |i: usize| {
        let leg = &legs[i];
        if i == count - 1 {
            leg.cross(end)
        } else if leg.count.is_finite() {
            leg.position()
        } else {
            leg.cross(start)
        }
    };
    let mut corners = vec![start];
    for i in 1..count {
        let (a, b) = (pos(i - 1), pos(i));
        corners.push(if legs[i - 1].horizontal {
            [b, a]
        } else {
            [a, b]
        });
    }
    corners.push(end);
    corners.dedup_by(|a, b| distance(*a, *b) < 0.5);
    Some(
        round_corners(&corners, ELBOW_RADIUS)
            .into_iter()
            .flatten()
            .collect(),
    )
}

/// Spacing (page points) of the samples a freehand arrow is smoothed on.
const FREEHAND_STEP: f64 = 2.0;
/// At most this many samples, so a very long arrow stays cheap to preview while it is drawn.
const FREEHAND_SAMPLES: usize = 1500;

/// Freehand arrow (user request 2026-11-30): the drawn path smoothed into a calm curve (jitter of the hand gone, start
/// and end kept), stored as a `CURVE_ARROW` path. `None` for a path shorter than 8 points.
///
/// The smoothing works over a distance along the path, not a share of it, and the stored polyline gets finer with
/// the length, so long arrows stay round instead of turning into a polygon (user report 2026-12-12).
pub fn smooth_arrow(points: &[Point]) -> Option<Vec<f64>> {
    let total = length(points);
    if total < 8.0 {
        return None;
    }
    let n = ((total / FREEHAND_STEP) as usize).clamp(64, FREEHAND_SAMPLES);
    let step = total / (n - 1) as f64;
    let mut smooth = resample(points, n)?;
    // Moving average three times (close to a Gaussian). The half window is a distance: wider for longer arrows, but
    // capped so loops keep their shape. Beyond the ends the path is mirrored through the end point, so the ends stay
    // exactly where they were drawn, keep their direction and lose the jitter like the middle (no hook).
    let half = ((0.05 * total).clamp(4.0, 18.0) / step).round().max(1.0) as usize;
    let half = half.min((n - 1) / 2);
    let (first, last) = (smooth[0], smooth[n - 1]);
    let mut padded = vec![[0.0; 2]; n + 2 * half];
    for _ in 0..3 {
        for (j, slot) in padded.iter_mut().enumerate() {
            let i = j as isize - half as isize;
            *slot = if i < 0 {
                let q = smooth[(-i) as usize];
                [2.0 * first[0] - q[0], 2.0 * first[1] - q[1]]
            } else if i as usize >= n {
                let q = smooth[2 * (n - 1) - i as usize];
                [2.0 * last[0] - q[0], 2.0 * last[1] - q[1]]
            } else {
                smooth[i as usize]
            };
        }
        let count = (2 * half + 1) as f64;
        let mut sum = padded[..2 * half]
            .iter()
            .fold([0.0, 0.0], |acc, q| [acc[0] + q[0], acc[1] + q[1]]);
        for (i, out) in smooth.iter_mut().enumerate() {
            let (add, drop) = (padded[i + 2 * half], padded[i]);
            sum = [sum[0] + add[0], sum[1] + add[1]];
            *out = [sum[0] / count, sum[1] / count];
            sum = [sum[0] - drop[0], sum[1] - drop[1]];
        }
        smooth[0] = first;
        smooth[n - 1] = last;
    }
    // Fine enough to look round at any length, then points on straight stretches dropped again.
    let segments = ((total / 3.0) as usize).clamp(SEGMENTS, 600);
    let even = resample(&smooth, segments)?;
    if !even.iter().all(|q| q[0].is_finite() && q[1].is_finite()) {
        return None;
    }
    let xy: Vec<f64> = even.iter().flatten().copied().collect();
    let keep = crate::stroke_tools::simplify_indices(&xy, 0.1).ok()?;
    Some(keep.iter().flat_map(|&i| even[i]).collect())
}

#[cfg(test)]
mod drawn_arrow_tests {
    use super::*;

    fn pairs(p: &[f64]) -> Vec<Point> {
        p.chunks(2).map(|c| [c[0], c[1]]).collect()
    }

    #[test]
    fn an_elbow_arrow_runs_along_the_longer_direction_then_turns_with_a_round_corner() {
        let path = pairs(&elbow_arrow([0.0, 0.0], [200.0, 80.0]));
        assert_eq!(path[0], [0.0, 0.0]);
        assert_eq!(*path.last().unwrap(), [200.0, 80.0]);
        // The shaft is horizontal first (y stays 0 until the corner) and vertical at the end (x is 200).
        assert!(path
            .iter()
            .take_while(|p| p[0] <= 176.0)
            .all(|p| p[1].abs() < 1e-9));
        assert!(path
            .iter()
            .filter(|p| p[1] >= 24.0)
            .all(|p| (p[0] - 200.0).abs() < 1e-9));
        // No sharp corner: every turn between two segments is small.
        for w in path.windows(3) {
            let a = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
            let b = (w[2][1] - w[1][1]).atan2(w[2][0] - w[1][0]);
            assert!((b - a).abs() < 0.3, "smooth corner");
        }
        // Taller than wide: vertical first.
        let tall = pairs(&elbow_arrow([0.0, 0.0], [-40.0, -150.0]));
        assert!((tall[1][0]).abs() < 1e-9, "starts straight up");
        // Straight: a plain line.
        assert_eq!(elbow_arrow([0.0, 0.0], [100.0, 0.4]).len(), 4);
    }

    #[test]
    fn a_stepped_path_becomes_axis_aligned_legs_with_small_round_corners() {
        // Drawn like the user's example: right, down, right, up, right, with a wobbly hand.
        let mut drawn: Vec<Point> = Vec::new();
        let legs = [
            ([0.0, 0.0], [140.0, 2.0]),
            ([140.0, 2.0], [143.0, 120.0]),
            ([143.0, 120.0], [340.0, 118.0]),
            ([340.0, 118.0], [338.0, -50.0]),
            ([338.0, -50.0], [520.0, -47.0]),
        ];
        for (a, b) in legs {
            for i in 0..20 {
                let t = i as f64 / 20.0;
                drawn.push([
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t + (i % 3) as f64 - 1.0,
                ]);
            }
        }
        drawn.push([520.0, -47.0]);
        let path = pairs(&elbow_path(&drawn).unwrap());
        assert_eq!(path[0], drawn[0]);
        assert_eq!(*path.last().unwrap(), [520.0, -47.0]);
        // Every leg between the bends is exactly horizontal or vertical.
        let straight = path
            .windows(2)
            .filter(|w| distance(w[0], w[1]) > 9.0)
            .all(|w| (w[0][0] - w[1][0]).abs() < 1e-9 || (w[0][1] - w[1][1]).abs() < 1e-9);
        assert!(straight, "axis-aligned legs");
        // Four bends, each rounded (several points close together).
        let bends = path
            .windows(2)
            .filter(|w| distance(w[0], w[1]) < 4.0)
            .count();
        assert!(bends >= 4 * 4, "round corners: {bends}");
        assert!(elbow_path(&[[0.0, 0.0], [3.0, 0.0]]).is_none());
    }

    #[test]
    fn a_freehand_arrow_is_smoothed_but_keeps_its_ends() {
        // A wavy hand line with jitter.
        let drawn: Vec<Point> = (0..120)
            .map(|i| {
                let x = i as f64 * 2.0;
                let jitter = if i % 2 == 0 { 1.5 } else { -1.5 };
                [x, (x / 40.0).sin() * 30.0 + jitter]
            })
            .collect();
        let smooth = pairs(&smooth_arrow(&drawn).unwrap());
        assert_eq!(smooth[0], drawn[0]);
        assert_eq!(*smooth.last().unwrap(), *drawn.last().unwrap());
        // The jitter is gone: neighbouring segments change direction only a little.
        let turns = smooth.windows(3).map(|w| {
            let a = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
            let b = (w[2][1] - w[1][1]).atan2(w[2][0] - w[1][0]);
            (b - a).abs()
        });
        assert!(turns.fold(0.0_f64, f64::max) < 0.25);
        assert!(
            smooth_arrow(&[[0.0, 0.0], [3.0, 0.0]]).is_none(),
            "too short"
        );
    }

    /// User report 2026-12-12: long freehand arrows (a big loop) looked like polygons.
    #[test]
    fn a_long_freehand_arrow_stays_round() {
        // A loop of radius 150 and a long tail, drawn with a slight tremor.
        let drawn: Vec<Point> = (0..=900)
            .map(|i| {
                let a = i as f64 / 900.0 * 1.8 * std::f64::consts::TAU;
                let r = 150.0 + 0.02 * i as f64;
                let tremor = 0.8 * (i as f64 * 2.1).sin();
                [400.0 + (r + tremor) * a.cos(), 400.0 + r * a.sin()]
            })
            .collect();
        let smooth = pairs(&smooth_arrow(&drawn).unwrap());
        assert_eq!(smooth[0], drawn[0]);
        assert_eq!(*smooth.last().unwrap(), *drawn.last().unwrap());
        // Every corner of the polyline is a tiny turn (48 segments over this length turned by about 14 degrees).
        for w in smooth.windows(3) {
            let a = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
            let b = (w[2][1] - w[1][1]).atan2(w[2][0] - w[1][0]);
            let mut d = b - a;
            d -= (d / std::f64::consts::TAU).round() * std::f64::consts::TAU;
            assert!(d.abs() < 4_f64.to_radians(), "{}", d.to_degrees());
        }
        // And it stays on the drawn loop: no point is pulled far inside.
        for p in &smooth {
            let near = drawn
                .iter()
                .map(|q| distance(*p, *q))
                .fold(f64::INFINITY, f64::min);
            assert!(near < 2.0, "{p:?} is {near} away");
        }
    }

    /// User report 2026-12-12: while an elbow arrow was drawn, its last bends jumped around.
    #[test]
    fn finished_elbow_legs_stay_put_while_the_arrow_is_drawn() {
        let mut drawn: Vec<Point> = Vec::new();
        let legs = [
            ([0.0, 0.0], [200.0, 3.0]),
            ([200.0, 3.0], [204.0, 150.0]),
            ([204.0, 150.0], [400.0, 146.0]),
            ([400.0, 146.0], [397.0, 20.0]),
            ([397.0, 20.0], [600.0, 24.0]),
        ];
        for (a, b) in legs {
            for i in 0..40 {
                let t = i as f64 / 40.0;
                drawn.push([
                    a[0] + (b[0] - a[0]) * t + ((i * 7) % 5) as f64 * 0.8 - 1.6,
                    a[1] + (b[1] - a[1]) * t + ((i * 3) % 5) as f64 * 0.8 - 1.6,
                ]);
            }
        }
        drawn.push([600.0, 24.0]);
        let bends = |path: &[f64]| -> Vec<Point> {
            // Corner points of the axis-aligned legs: the ends of the long straight pieces.
            pairs(path)
                .windows(2)
                .filter(|w| distance(w[0], w[1]) > 9.0)
                .map(|w| w[1])
                .collect()
        };
        let full = bends(&elbow_path(&drawn).unwrap());
        assert_eq!(full.len(), 5, "{full:?}");
        // From the fourth leg on, every frame shows the first three bends exactly as the finished arrow.
        for upto in (3 * 40 + 20..drawn.len()).step_by(3) {
            let now = bends(&elbow_path(&drawn[..upto]).unwrap());
            assert!(now.len() >= 3, "{upto}: {now:?}");
            for (a, b) in now.iter().zip(&full).take(2) {
                assert!(distance(*a, *b) < 1e-9, "{upto}: {a:?} vs {b:?}");
            }
        }
    }
}

fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|p| distance(p[0], p[1])).sum()
}

/// `n` points at equal distances along the path.
fn resample(points: &[Point], n: usize) -> Option<Vec<Point>> {
    let total = length(points);
    if !total.is_finite() || total < 1e-3 || n < 2 {
        return None;
    }
    let step = total / (n - 1) as f64;
    let mut out = Vec::with_capacity(n);
    out.push(points[0]);
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let d = distance(pair[0], pair[1]);
        while out.len() < n - 1 && walked + d >= step * out.len() as f64 && d > 0.0 {
            let t = ((step * out.len() as f64 - walked) / d).clamp(0.0, 1.0);
            out.push([
                pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                pair[0][1] + (pair[1][1] - pair[0][1]) * t,
            ]);
        }
        walked += d;
    }
    out.resize(n, *points.last()?);
    Some(out)
}

#[derive(Clone, Copy)]
struct CircularArc {
    center: Point,
    radius: f64,
    start: f64,
    /// Signed angle from start to end in radians.
    sweep: f64,
    /// Root mean square and largest radial deviation of the ink, relative to the radius.
    error: [f64; 2],
}

impl CircularArc {
    fn points(self) -> Vec<Point> {
        (0..=SEGMENTS)
            .map(|i| {
                let a = self.start + self.sweep * i as f64 / SEGMENTS as f64;
                let (s, c) = a.sin_cos();
                [
                    self.center[0] + self.radius * c,
                    self.center[1] + self.radius * s,
                ]
            })
            .collect()
    }
}

/// Least-squares circle through evenly spaced samples; `None` if the path is not an arc drawn in one direction.
fn fit_arc(samples: &[Point]) -> Option<CircularArc> {
    let n = samples.len() as f64;
    let [mx, my] = samples
        .iter()
        .fold([0.0, 0.0], |[x, y], p| [x + p[0] / n, y + p[1] / n]);
    let [mut uu, mut uv, mut vv, mut uz, mut vz, mut z] = [0.0; 6];
    for p in samples {
        let (u, v) = (p[0] - mx, p[1] - my);
        let w = u * u + v * v;
        uu += u * u;
        uv += u * v;
        vv += v * v;
        uz += u * w;
        vz += v * w;
        z += w / n;
    }
    let det = uu * vv - uv * uv;
    if det.abs() <= 1e-9 * (uu + vv).powi(2) {
        return None;
    }
    let (a, b) = (
        (uz * vv - vz * uv) / (2.0 * det),
        (vz * uu - uz * uv) / (2.0 * det),
    );
    let radius = (a * a + b * b + z).sqrt();
    let center = [mx + a, my + b];
    if !radius.is_finite() || radius < 1.0 {
        return None;
    }
    let (mut squared, mut worst) = (0.0, 0.0_f64);
    for &p in samples {
        let off = (distance(p, center) - radius).abs() / radius;
        squared += off * off / n;
        worst = worst.max(off);
    }
    if squared.sqrt() > 0.07 || worst > 0.17 {
        return None;
    }
    let angle = |p: Point| (p[1] - center[1]).atan2(p[0] - center[0]);
    let (mut sweep, mut travelled) = (0.0, 0.0);
    for pair in samples.windows(2) {
        let mut d = angle(pair[1]) - angle(pair[0]);
        d -= (d / std::f64::consts::TAU).round() * std::f64::consts::TAU;
        sweep += d;
        travelled += d.abs();
    }
    // Back and forth is handwriting or scribbling.
    (travelled <= 1.15 * sweep.abs()).then_some(CircularArc {
        center,
        radius,
        start: angle(samples[0]),
        sweep,
        error: [squared.sqrt(), worst],
    })
}

/// A hand-drawn semicircle becomes an exact one; its diameter snaps level or upright when it is close to that.
pub(crate) fn recognize_semicircle(points: &[Point]) -> Option<RecognizedShape> {
    let samples = resample(points, SAMPLES)?;
    let mut arc = fit_arc(&samples)?;
    // Stricter than for arrows: open polygons like a trapezoid stay line chains.
    let [rms, worst] = arc.error;
    if rms > 0.04
        || worst > 0.12
        || arc.radius < 9.0
        || !(150.0..=212.0).contains(&arc.sweep.abs().to_degrees())
    {
        return None;
    }
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut middle = arc.start + arc.sweep / 2.0;
    let cardinal = (middle / quarter).round() * quarter;
    if (middle - cardinal).abs() < 8_f64.to_radians() {
        middle = cardinal;
    }
    let half = quarter.copysign(arc.sweep);
    (arc.start, arc.sweep) = (middle - half, 2.0 * half);
    let mut curve = arc.points();
    for value in curve.iter_mut().flatten() {
        // No rounding residue, so level diameters are exactly level.
        *value = (*value * 1e6).round() / 1e6;
    }
    Some(shape("ARC", curve))
}

/// Smooth bend that is not circular: cubic Bézier with fixed ends, fitted by least squares.
fn fit_bezier(samples: &[Point]) -> Option<Vec<Point>> {
    let (first, last) = (samples[0], *samples.last()?);
    let n = (samples.len() - 1) as f64;
    let basis = |t: f64| {
        let s = 1.0 - t;
        [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
    };
    let [mut aa, mut ab, mut bb] = [0.0; 3];
    let (mut ar, mut br) = ([0.0; 2], [0.0; 2]);
    for (i, p) in samples.iter().enumerate() {
        let [b0, b1, b2, b3] = basis(i as f64 / n);
        aa += b1 * b1;
        ab += b1 * b2;
        bb += b2 * b2;
        for axis in 0..2 {
            let rest = p[axis] - b0 * first[axis] - b3 * last[axis];
            ar[axis] += b1 * rest;
            br[axis] += b2 * rest;
        }
    }
    let det = aa * bb - ab * ab;
    if det.abs() < 1e-9 {
        return None;
    }
    let c1: Point = std::array::from_fn(|i| (ar[i] * bb - br[i] * ab) / det);
    let c2: Point = std::array::from_fn(|i| (br[i] * aa - ar[i] * ab) / det);
    let at = |t: f64| -> Point {
        let [b0, b1, b2, b3] = basis(t);
        std::array::from_fn(|i| b0 * first[i] + b1 * c1[i] + b2 * c2[i] + b3 * last[i])
    };
    let tolerance = (0.025 * length(samples)).max(1.5);
    let follows = samples
        .iter()
        .enumerate()
        .all(|(i, &p)| distance(p, at(i as f64 / n)) <= tolerance);
    follows.then(|| {
        (0..=SEGMENTS)
            .map(|i| at(i as f64 / SEGMENTS as f64))
            .collect()
    })
}

/// Total direction change and the part of it that goes the minority way, in radians.
fn turning(samples: &[Point]) -> (f64, f64) {
    // Directions over several samples, so pen jitter does not count.
    let coarse: Vec<_> = samples.iter().step_by(8).copied().collect();
    let (mut left, mut right) = (0.0, 0.0);
    for p in coarse.windows(3) {
        let a = (p[1][1] - p[0][1]).atan2(p[1][0] - p[0][0]);
        let b = (p[2][1] - p[1][1]).atan2(p[2][0] - p[1][0]);
        let mut d = b - a;
        d -= (d / std::f64::consts::TAU).round() * std::f64::consts::TAU;
        if d > 0.0 {
            left += d;
        } else {
            right -= d;
        }
    }
    (left + right, f64::min(left, right))
}

/// A calm hand-drawn curve (a function graph, a swung line) becomes one clean smooth curve with the drawn ends kept.
/// Straight lines are recognized before, loops, waves, scribbles and anything with a sharp corner stay ink.
pub(crate) fn recognize_smooth_curve(points: &[Point]) -> Option<RecognizedShape> {
    let samples = resample(points, SAMPLES)?;
    let total = length(points);
    let (first, last) = (samples[0], *samples.last()?);
    let chord = distance(first, last);
    if total < 40.0 || chord < 24.0 {
        return None;
    }
    // Clearly bent, otherwise it is a (slightly shaky) line.
    let bend = samples
        .iter()
        .map(|&p| crate::geom::seg_dist(p[0], p[1], first[0], first[1], last[0], last[1]))
        .fold(0.0, f64::max);
    if bend <= (0.04 * chord).max(3.0) {
        return None;
    }
    // One bend or a gentle S; no loops, no waves, no sharp corner (that is a polygon or handwriting).
    let (turned, against) = turning(&samples);
    if turned > 200_f64.to_radians() || against > 60_f64.to_radians() {
        return None;
    }
    // The ends are left out: a small hook where the pen came to rest is not a corner.
    let sharpest = (8..SAMPLES - 8)
        .map(|i| {
            let (a, b, c) = (samples[i - 3], samples[i], samples[i + 3]);
            let before = (b[1] - a[1]).atan2(b[0] - a[0]);
            let after = (c[1] - b[1]).atan2(c[0] - b[0]);
            let d = after - before;
            (d - (d / std::f64::consts::TAU).round() * std::f64::consts::TAU).abs()
        })
        .fold(0.0, f64::max);
    if sharpest > 45_f64.to_radians() {
        return None;
    }
    let curve = fit_bezier(&samples)?;
    curve
        .iter()
        .all(|q| q[0].is_finite() && q[1].is_finite())
        .then(|| shape("CURVE", curve))
}

/// Fits an open sinusoid with arbitrary phase to held screen-space ink. One pass over the ink followed by at
/// most 46 fits of 65 equally spaced x positions, using stack storage until a curve is accepted.
pub(crate) fn recognize_wave(points: &[[f64; 3]]) -> Option<RecognizedShape> {
    wave_shape(&fit_wave(points)?)
}

// Charts need the fitted parameters directly, without sampling and fitting again.
pub(crate) fn fit_wave(points: &[[f64; 3]]) -> Option<crate::wave::Wave> {
    let &[x0, y0, p0] = points.first()?;
    let &[x1, y1, _] = points.last()?;
    let dx = x1 - x0;
    let width = dx.abs();
    if points.len() < 12 || !width.is_finite() || width < 64.0 || !y0.is_finite() || !p0.is_finite()
    {
        return None;
    }

    const STEPS: usize = 64;
    let mut ys = [0.0; STEPS + 1];
    let mut next = 1;
    let mut backward = 0.0;
    let mut previous = [0.0, 0.0];
    for &[x, y, pressure] in &points[1..] {
        let t = (x - x0) / dx;
        let y = y - y0;
        if !t.is_finite() || !y.is_finite() || !pressure.is_finite() {
            return None;
        }
        let dt = t - previous[0];
        backward += (-dt).max(0.0);
        // Allow a little jitter. A hook or loop, or a large gap in the sampled ink, makes the fit ambiguous.
        if backward > 0.06 || dt > 0.18 {
            return None;
        }
        while dt > 0.0 && next < STEPS && next as f64 <= t * STEPS as f64 {
            let fraction = (next as f64 / STEPS as f64 - previous[0]) / dt;
            ys[next] = previous[1] + fraction * (y - previous[1]);
            next += 1;
        }
        previous = [t, y];
    }
    ys[STEPS] = y1 - y0;
    let (low, high) = ys.iter().fold((0.0_f64, 0.0_f64), |(low, high), &y| {
        (low.min(y), high.max(y))
    });
    let height = high - low;
    if !(12.0..=0.8 * width).contains(&height) {
        return None;
    }
    let (mut up, mut down) = (0.0, 0.0);
    for pair in ys.windows(2) {
        let d = pair[1] - pair[0];
        up += (-d).max(0.0);
        down += d.max(0.0);
    }
    if up.min(down) < 0.72 * height {
        return None;
    }

    let ts: [f64; STEPS + 1] = std::array::from_fn(|i| 2.0 * i as f64 / STEPS as f64 - 1.0);
    let best_fit = |periods: &mut dyn Iterator<Item = f64>| {
        periods
            .filter_map(|cycles| fit_sine_at(&ts, &ys, PI * cycles).map(|fit| (cycles, fit)))
            .min_by(|a, b| a.1.rms.total_cmp(&b.1.rms))
    };
    let (coarse, _) = best_fit(&mut (0..=34).map(|i| 0.8 + 0.1 * i as f64))?;
    let (cycles, fit) = best_fit(&mut (-5..=5).map(|i| coarse + 0.01 * i as f64))?;
    // Fitting a little past the acceptance interval prevents an incomplete wave from locking to its edge.
    let amp = fit.amplitude();
    if !(0.95..=4.05).contains(&cycles) || amp < 6.0 || fit.rms > 0.11 * amp {
        return None;
    }

    let errors: [f64; STEPS + 1] = std::array::from_fn(|i| ys[i] - fit.eval(ts[i]));
    let reach = (STEPS as f64 / (20.0 * cycles)).round().max(1.0) as usize;
    if errors.iter().any(|err| err.abs() > 0.22 * amp)
        || (reach..=STEPS - reach).any(|i| {
            let bend = errors[i] - (errors[i - reach] + errors[i + reach]) / 2.0;
            // Even a good average fit may have the sharp crests of a triangular wave.
            bend.abs() > 0.15 * amp
        })
    {
        return None;
    }

    Some(fit.wave(x0, x1, y0))
}

/// A recognized wave as a `CURVE` shape.
fn wave_shape(wave: &crate::wave::Wave) -> Option<RecognizedShape> {
    let points = wave.points();
    points
        .iter()
        .all(|v| v.is_finite())
        .then_some(RecognizedShape {
            kind: "CURVE",
            points,
        })
}

/// Hand-drawn sine or cosine wave that [`recognize_wave`] finds too irregular: uneven half periods, flat crests,
/// pointed troughs or a varying amplitude (user wish 2026-12-13: one in twenty held waves became a curve). Only asked
/// after every other held shape, so semicircles, arrows and angles keep their meaning.
///
/// The ink is sampled along x, its turning points found with a hysteresis of a quarter of its height, and the clean
/// wave placed through them: the turning points give the half period and phase, their mean heights amplitude and
/// offset. A single turning point needs a least-squares fit of at least 0.7 periods, so a lone arch stays ink. Straight
/// runs between the turning points (a zigzag) and ink lower than 40 points (handwriting) stay ink too. Constant work: 129 samples, at most 56 small fits.
pub(crate) fn recognize_hand_wave(points: &[[f64; 3]]) -> Option<RecognizedShape> {
    wave_shape(&fit_hand_wave(points)?)
}

// Charts need the fitted parameters directly, without sampling and fitting again.
pub(crate) fn fit_hand_wave(points: &[[f64; 3]]) -> Option<crate::wave::Wave> {
    const STEPS: usize = 128;
    const MAX_TURNS: usize = 16;
    let &[x0, y0, _] = points.first()?;
    let &[x1, _, _] = points.last()?;
    let dx = x1 - x0;
    let width = dx.abs();
    if points.len() < 12 || !width.is_finite() || width < 64.0 || !y0.is_finite() {
        return None;
    }

    // Sample y at even steps of x. Ink that runs backwards (a hook, a small loop) is skipped, up to a limit.
    let mut raw = [0.0; STEPS + 1];
    let mut next = 1;
    let mut backward = 0.0;
    let mut reached = [0.0, 0.0];
    let mut last_t = 0.0;
    for &[x, y, _] in &points[1..] {
        let (t, y) = ((x - x0) / dx, y - y0);
        if !t.is_finite() || !y.is_finite() {
            return None;
        }
        backward += (last_t - t).max(0.0);
        last_t = t;
        if t <= reached[0] {
            continue;
        }
        while next <= STEPS && next as f64 <= t * STEPS as f64 {
            let fraction = (next as f64 / STEPS as f64 - reached[0]) / (t - reached[0]);
            raw[next] = reached[1] + fraction * (y - reached[1]);
            next += 1;
        }
        reached = [t, y];
    }
    if backward > 0.15 || next <= STEPS {
        return None;
    }
    // A light moving average takes out the pen's jitter before the turning points are searched.
    let ys: [f64; STEPS + 1] = std::array::from_fn(|i| {
        let (a, b) = (i.saturating_sub(2), (i + 2).min(STEPS));
        raw[a..=b].iter().sum::<f64>() / (b - a + 1) as f64
    });
    let (low, high) = ys
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), &y| (l.min(y), h.max(y)));
    let height = high - low;
    // Taller than handwriting: a pause after a cursive "mmm" or "www" must not turn the word into a wave.
    if !(40.0..=1.2 * width).contains(&height) {
        return None;
    }

    // Turning points inside the stroke (its two ends do not count).
    let threshold = 0.25 * height;
    let mut turns = [0usize; MAX_TURNS];
    let mut count = 0;
    let (mut dir, mut hi, mut lo) = (0i8, 0, 0);
    for i in 1..=STEPS {
        if ys[i] > ys[hi] {
            hi = i;
        }
        if ys[i] < ys[lo] {
            lo = i;
        }
        let turn = if dir >= 0 && ys[i] < ys[hi] - threshold {
            let turn = (dir == 1).then_some(hi);
            (dir, lo) = (-1, i);
            turn
        } else if dir <= 0 && ys[i] > ys[lo] + threshold {
            let turn = (dir == -1).then_some(lo);
            (dir, hi) = (1, i);
            turn
        } else {
            None
        };
        if let Some(turn) = turn {
            *turns.get_mut(count)? = turn;
            count += 1;
        }
    }
    let turns = &turns[..count];
    if turns.is_empty() {
        return None;
    }

    // Each run between turning points (and the two ends) must bend like a wave; a zigzag has straight runs.
    let mut bends = 0.0;
    let mut runs = 0;
    let ends = std::iter::once(0)
        .chain(turns.iter().copied())
        .chain(std::iter::once(STEPS));
    for (a, b) in ends.clone().zip(ends.skip(1)) {
        let rise = ys[b] - ys[a];
        if b - a < 4 || rise.abs() < threshold {
            continue;
        }
        let off_chord = (a..=b)
            .map(|i| (ys[i] - ys[a] - rise * (i - a) as f64 / (b - a) as f64).abs())
            .fold(0.0, f64::max);
        bends += off_chord / rise.abs();
        runs += 1;
    }
    if runs == 0 || bends / f64::from(runs) < 0.08 {
        return None;
    }

    let t_of = |i: usize| i as f64 / STEPS as f64;
    let wave = if let [_] = turns {
        // One turning point: about a full period (crest to crest) or three quarters of one, never a lone arch.
        let ts: [f64; STEPS + 1] = std::array::from_fn(|i| 2.0 * t_of(i) - 1.0);
        let (cycles, fit) = (0..=55)
            .map(|i| 0.5 + 0.02 * i as f64)
            .filter_map(|cycles| fit_sine_at(&ts, &ys, PI * cycles).map(|fit| (cycles, fit)))
            .min_by(|a, b| a.1.rms.total_cmp(&b.1.rms))?;
        let amp = fit.amplitude();
        if cycles < 0.7 || amp < 6.0 || fit.rms > 0.2 * amp {
            return None;
        }
        fit.wave(x0, x1, y0)
    } else {
        // Turning points of a wave lie half a period apart: a straight line through their positions gives both.
        let n = turns.len() as f64;
        let mean_i = (n - 1.0) / 2.0;
        let mean_t = turns.iter().map(|&i| t_of(i)).sum::<f64>() / n;
        let (mut cov, mut var) = (0.0, 0.0);
        for (k, &i) in turns.iter().enumerate() {
            cov += (k as f64 - mean_i) * (t_of(i) - mean_t);
            var += (k as f64 - mean_i).powi(2);
        }
        let half = cov / var;
        if half.is_nan() || half <= 0.0 {
            return None;
        }
        let first = mean_t - half * mean_i;
        let regular = turns.windows(2).all(|w| {
            let gap = (t_of(w[1]) - t_of(w[0])) / half;
            (0.5..=1.6).contains(&gap)
        }) && turns
            .iter()
            .enumerate()
            .all(|(k, &i)| (t_of(i) - first - half * k as f64).abs() <= 0.35 * half);
        let cycles = 0.5 / half;
        if !regular || !(0.6..=8.0).contains(&cycles) {
            return None;
        }
        // A hand drifts while it draws: the middle line runs through the midpoints between neighbouring turning
        // points and may slope. Crests and troughs must alternate around it.
        let (mut sum_t, mut sum_y, mut sum_tt, mut sum_ty) = (0.0, 0.0, 0.0, 0.0);
        for w in turns.windows(2) {
            let (t, y) = ((t_of(w[0]) + t_of(w[1])) / 2.0, (ys[w[0]] + ys[w[1]]) / 2.0);
            (sum_t, sum_y, sum_tt, sum_ty) = (sum_t + t, sum_y + y, sum_tt + t * t, sum_ty + t * y);
        }
        let pairs = (turns.len() - 1) as f64;
        let spread = sum_tt - sum_t * sum_t / pairs;
        let slope = if turns.len() > 2 && spread > 1e-9 {
            (sum_ty - sum_t * sum_y / pairs) / spread
        } else {
            0.0
        };
        let base = (sum_y - slope * sum_t) / pairs;
        let middle = move |t: f64| base + slope * t;
        let first_high = ys[turns[0]] > middle(t_of(turns[0]));
        let sign = if first_high { 1.0 } else { -1.0 };
        let swings = turns.iter().enumerate().map(|(k, &i)| {
            let alternate = if k % 2 == 0 { sign } else { -sign };
            alternate * (ys[i] - middle(t_of(i)))
        });
        let amp = swings.clone().sum::<f64>() / turns.len() as f64;
        if amp < 6.0 || swings.clone().any(|swing| swing < 0.3 * amp) {
            return None;
        }
        let through_turns = crate::wave::Wave {
            start: x0,
            end: x1,
            middle: y0 + base,
            slope: slope / dx,
            amplitude: amp,
            period: width / cycles,
            phase: crate::wave::phase_for_extreme(sign, first * cycles),
        };
        // A least-squares wave near the same frequency often lies closer to evenly drawn ink; take the closer one.
        let ts: [f64; STEPS + 1] = std::array::from_fn(|i| 2.0 * t_of(i) - 1.0);
        let level: [f64; STEPS + 1] = std::array::from_fn(|i| ys[i] - middle(t_of(i)));
        let rms = |wave: &crate::wave::Wave| {
            (ys.iter()
                .enumerate()
                .map(|(i, y)| (y0 + y - wave.y(x0 + dx * t_of(i))).powi(2))
                .sum::<f64>()
                / (STEPS + 1) as f64)
                .sqrt()
        };
        let nearby = (-10..=10)
            .filter_map(|k| fit_sine_at(&ts, &level, PI * cycles * (1.0 + 0.025 * f64::from(k))))
            .filter(|fit| fit.amplitude() >= 0.6 * amp)
            .min_by(|a, b| a.rms.total_cmp(&b.rms))
            .map(|fit| crate::wave::Wave {
                slope: slope / dx,
                ..fit.wave(x0, x1, y0 + base)
            });
        match nearby {
            Some(fit) if rms(&fit) < rms(&through_turns) => fit,
            _ => through_turns,
        }
    };

    Some(wave)
}

/// Arrow in one stroke with a bent shaft: smooth curve up to the tip, then the head like on a straight arrow.
pub(crate) fn recognize_curve_arrow(points: &[Point]) -> Option<RecognizedShape> {
    let samples = resample(points, SAMPLES)?;
    let total = length(points);
    // The tip is the first sharp reversal: compare the directions shortly before and after each sample.
    let window = 3;
    let turn = |i: usize| {
        let (a, b, c) = (samples[i - window], samples[i], samples[i + window]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (u[0] * v[1] - u[1] * v[0])
            .atan2(u[0] * v[0] + u[1] * v[1])
            .abs()
    };
    let sharp = 100_f64.to_radians();
    let found = (window..SAMPLES - window).find(|&i| turn(i) > sharp)?;
    // The shaft takes most of the stroke; an early corner belongs to a polygon or handwriting.
    if found < SAMPLES / 2 {
        return None;
    }
    // The exact corner is the drawn point next to that sample which sticks out the most.
    let step = total / (SAMPLES - 1) as f64;
    let target = step * found as f64;
    let before = samples[found - window];
    let after = samples[(found + window).min(SAMPLES - 1)];
    let mut walked = 0.0;
    let mut tip: Option<(usize, f64)> = None;
    for (index, pair) in points.windows(2).enumerate() {
        walked += distance(pair[0], pair[1]);
        if (walked - target).abs() <= step * window as f64 {
            let out = distance(pair[1], before) + distance(pair[1], after);
            if tip.is_none_or(|(_, best)| out > best) {
                tip = Some((index + 1, out));
            }
        }
    }
    let tip = tip?.0;
    let end = points[tip];
    let shaft = resample(&points[..=tip], SAMPLES)?;
    let long = length(&shaft);
    if long < 24.0 {
        return None;
    }
    // Straight shafts belong to the straight arrow.
    let (start, chord) = (shaft[0], distance(shaft[0], end));
    let bend = shaft
        .iter()
        .map(|&p| crate::geom::seg_dist(p[0], p[1], start[0], start[1], end[0], end[1]))
        .fold(0.0, f64::max);
    if bend <= (0.09 * chord).max(3.0) {
        return None;
    }
    let curve = match fit_arc(&shaft) {
        Some(arc) if arc.sweep.abs() <= 330_f64.to_radians() => arc.points(),
        _ => {
            let (total, against) = turning(&shaft);
            // One bend or a gentle S; waves and loops stay ink.
            if total > 300_f64.to_radians() || against > 100_f64.to_radians() {
                return None;
            }
            fit_bezier(&shaft)?
        }
    };
    // Direction of the shaft shortly before the tip, where the head sits. Hand-drawn heads follow either the
    // fitted curve or the ink right before the tip, so both count.
    // A short head on a strongly bent shaft sits on the local direction, which a long measure turns away from: try a
    // short measure too.
    let back = (0.12 * long).clamp(8.0, 40.0);
    let follows = [back, 10.0]
        .into_iter()
        .flat_map(|back| {
            [&curve, &shaft]
                .into_iter()
                .filter_map(move |path| arrival(path, back))
        })
        .any(|direction| arrow_head_follows(points, tip, direction, long));
    follows.then(|| shape("CURVE_ARROW", curve))
}

/// Unit direction in which the path reaches its last point, measured over about `back`.
fn arrival(path: &[Point], back: f64) -> Option<Point> {
    let end = *path.last()?;
    let from = path
        .iter()
        .rev()
        .copied()
        .find(|&p| distance(p, end) >= back)?;
    let reach = distance(from, end);
    Some([(end[0] - from[0]) / reach, (end[1] - from[1]) / reach])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geom, shape_hold::Adjustment, shape_recognition::recognize_shape};

    /// Stroke through the given vertices with some points in between.
    fn ink(vertices: &[Point]) -> Vec<f64> {
        let mut out = Vec::new();
        for pair in vertices.windows(2) {
            for i in 0..6 {
                let t = i as f64 / 6.0;
                out.extend([
                    pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                    pair[0][1] + (pair[1][1] - pair[0][1]) * t,
                    0.5,
                ]);
            }
        }
        let [x, y] = *vertices.last().unwrap();
        out.extend([x, y, 0.5]);
        out
    }

    #[test]
    fn held_wave_follows_the_ink_phase_and_direction() {
        use std::f64::consts::{FRAC_PI_2, TAU};

        // Nonuniform pen samples with noise and an arbitrary phase. Screen y grows downwards.
        let x0 = -320.0;
        let y0 = 840.0;
        let width = 251.0;
        for phase in [0.0, FRAC_PI_2, -0.79] {
            let clean_y = |t: f64| y0 + 26.0 * (1.34 * TAU * t + phase).sin();
            let points: Vec<_> = (0..=85)
                .map(|i| {
                    let t = (i as f64 / 85.0).powf(1.4);
                    [x0 + width * t, clean_y(t) + (i as f64 * 1.73).sin(), 0.5]
                })
                .collect();
            for reverse in [false, true] {
                let mut points = points.clone();
                if reverse {
                    points.reverse();
                }
                let found = recognize_wave(&points).expect("a full wave");
                assert_eq!(found.kind, "CURVE");
                assert!(crate::wave::Wave::from_curve(&found.points).is_some());
                let samples = found.points.as_chunks::<2>().0;
                assert_eq!(samples[0][0], points[0][0]);
                assert_eq!(samples.last().unwrap()[0], points.last().unwrap()[0]);
                assert!(samples.windows(2).all(|pair| {
                    let dx = pair[1][0] - pair[0][0];
                    if reverse {
                        dx < 0.0
                    } else {
                        dx > 0.0
                    }
                }));
                for [x, y] in samples {
                    assert!((y - clean_y((x - x0) / width)).abs() < 1.25);
                }
            }
        }
    }

    #[test]
    fn held_wave_keeps_small_marks_arches_and_zigzags_as_ink() {
        use std::f64::consts::{PI, TAU};

        let make = |width, y: &dyn Fn(f64) -> f64| -> Vec<[f64; 3]> {
            (0..=100)
                .map(|i| {
                    let t = i as f64 / 100.0;
                    [width * t, y(t), 0.5]
                })
                .collect()
        };
        let cases = [
            ("short wave", make(55.0, &|t| 12.0 * (1.5 * TAU * t).sin())),
            ("one arch", make(201.0, &|t| 32.0 * (PI * t).sin())),
            (
                "part of a wave",
                make(200.0, &|t| 25.0 * (0.78 * TAU * t).sin()),
            ),
            ("shallow wobble", make(201.0, &|t| 3.0 * (TAU * t).sin())),
            (
                "zigzag",
                make(201.0, &|t| {
                    30.0 * (4.0 * ((2.0 * t).fract() - 0.5).abs() - 1.0)
                }),
            ),
        ];
        for (name, points) in cases {
            assert!(recognize_wave(&points).is_none(), "{name}");
        }
    }

    /// A wave as a hand draws it: uneven half periods and heights, a flat crest, pointed troughs, a drifting middle
    /// line, pen jitter and a short hook back at the end. `turns` are the x positions of the turning points.
    fn hand_wave(turns: &[f64], heights: &[f64], drift: f64, width: f64) -> Vec<[f64; 3]> {
        let mut knots = vec![(0.0, 0.0)];
        knots.extend(
            turns
                .iter()
                .zip(heights)
                .enumerate()
                .map(|(k, (&t, &h))| (t, if k % 2 == 0 { -h } else { h })),
        );
        let last = knots.last().unwrap().1;
        knots.push((1.0, -0.5 * last));
        let mut points: Vec<[f64; 3]> = (0..=240)
            .map(|i| {
                let t = i as f64 / 240.0;
                let k = knots
                    .windows(2)
                    .position(|w| t <= w[1].0)
                    .unwrap_or(knots.len() - 2);
                let ((ta, ya), (tb, yb)) = (knots[k], knots[k + 1]);
                // Cosine easing between turning points, flattened at crests and sharpened in troughs.
                let u = (t - ta) / (tb - ta);
                let eased = (1.0 - (std::f64::consts::PI * u).cos()) / 2.0;
                let shaped = if yb < ya {
                    eased.powf(1.3)
                } else {
                    eased.powf(0.8)
                };
                let y = ya + (yb - ya) * shaped + drift * t + 1.5 * (i as f64 * 1.9).sin();
                [100.0 + width * t, 500.0 + y, 0.5]
            })
            .collect();
        let &[x, y, _] = points.last().unwrap();
        points.extend((1..=4).map(|i| [x - 1.5 * i as f64, y - 3.0 * i as f64, 0.5]));
        points
    }

    #[test]
    fn hand_drawn_uneven_waves_become_smooth_waves() {
        let cases = [
            (
                "one period",
                hand_wave(&[0.27, 0.74], &[60.0, 52.0], 0.0, 340.0),
            ),
            (
                "three quarters, crest first",
                hand_wave(&[0.03, 0.62], &[55.0, 55.0], 0.0, 230.0),
            ),
            (
                "three uneven periods",
                hand_wave(
                    &[0.1, 0.3, 0.47, 0.66, 0.8, 0.95],
                    &[30.0, 45.0, 25.0, 40.0, 34.0, 28.0],
                    0.0,
                    520.0,
                ),
            ),
            (
                "drifting middle line",
                hand_wave(
                    &[0.15, 0.33, 0.52, 0.7, 0.88],
                    &[35.0, 30.0, 38.0, 28.0, 33.0],
                    70.0,
                    480.0,
                ),
            ),
        ];
        for (name, points) in cases {
            for reverse in [false, true] {
                let mut points = points.clone();
                if reverse {
                    points.reverse();
                }
                let found = recognize_hand_wave(&points).unwrap_or_else(|| panic!("{name}"));
                assert_eq!(found.kind, "CURVE", "{name}");
                // Ready to be edited as a wave later (lengthen, type amplitude and period).
                assert!(
                    crate::wave::Wave::from_curve(&found.points).is_some(),
                    "{name}"
                );
                let curve = found.points.as_chunks::<2>().0;
                assert_eq!(curve[0][0], points[0][0], "{name}");
                assert_eq!(
                    curve.last().unwrap()[0],
                    points.last().unwrap()[0],
                    "{name}"
                );
                // The clean wave stays near the ink on average: compare at the ink's own x positions.
                let (x0, x1) = (curve[0][0], curve.last().unwrap()[0]);
                let ink = &points[..points.len() - 4];
                let (low, high) = ink
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[1]), h.max(p[1])));
                let off = ink.iter().map(|&[x, y, _]| {
                    let at = ((x - x0) / (x1 - x0) * (curve.len() - 1) as f64).round() as usize;
                    (curve[at.min(curve.len() - 1)][1] - y).abs()
                });
                let mean = off.sum::<f64>() / ink.len() as f64;
                assert!(
                    mean < 0.2 * (high - low),
                    "{name}: {mean} of {}",
                    high - low
                );
            }
        }
    }

    #[test]
    fn hand_wave_keeps_zigzags_arches_and_handwriting_as_ink() {
        use std::f64::consts::PI;
        let make = |width: f64, y: &dyn Fn(f64) -> f64| -> Vec<[f64; 3]> {
            (0..=120)
                .map(|i| {
                    let t = i as f64 / 120.0;
                    [width * t, y(t), 0.5]
                })
                .collect()
        };
        let cases = [
            (
                "zigzag",
                make(300.0, &|t| {
                    40.0 * (4.0 * ((3.0 * t).fract() - 0.5).abs() - 1.0)
                }),
            ),
            ("lone arch", make(240.0, &|t| 60.0 * (PI * t).sin())),
            ("V", make(200.0, &|t| 90.0 * (2.0 * t - 1.0).abs())),
            (
                "cursive mmm",
                make(150.0, &|t| 12.0 * (3.0 * 2.0 * PI * t).cos()),
            ),
            ("too narrow", make(55.0, &|t| 25.0 * (2.0 * PI * t).sin())),
            (
                "loop",
                (0..=120)
                    .map(|i| {
                        let a = 2.0 * PI * i as f64 / 100.0;
                        [
                            200.0 * i as f64 / 120.0 + 60.0 * a.cos(),
                            60.0 * a.sin(),
                            0.5,
                        ]
                    })
                    .collect(),
            ),
        ];
        for (name, points) in cases {
            assert!(recognize_hand_wave(&points).is_none(), "{name}");
        }
    }

    /// Slightly shaky arc around (200, 200).
    fn arc(radius: f64, from: f64, sweep: f64) -> Vec<Point> {
        (0..=40)
            .map(|i| {
                let a = (from + sweep * i as f64 / 40.0).to_radians();
                let r = radius * (1.0 + 0.025 * (i as f64 * 0.9).sin());
                [200.0 + r * a.cos(), 200.0 + r * a.sin()]
            })
            .collect()
    }

    /// Adds an open head in one go: barb, back to the tip, other barb.
    fn with_head(mut path: Vec<Point>, size: f64) -> Vec<Point> {
        let tip = path[path.len() - 1];
        let before = path[path.len() - 6];
        let d = distance(before, tip);
        let (ux, uy) = ((tip[0] - before[0]) / d, (tip[1] - before[1]) / d);
        let barb = |side: f64| {
            [
                tip[0] - size * (ux * 0.85 + uy * 0.55 * side),
                tip[1] - size * (uy * 0.85 - ux * 0.55 * side),
            ]
        };
        path.extend([barb(1.0), tip, barb(-1.0)]);
        path
    }

    #[test]
    fn semicircles_in_every_direction_become_exact_arcs() {
        for (from, sweep) in [(180.0, 180.0), (0.0, 180.0), (93.0, -172.0), (35.0, 196.0)] {
            let found = recognize_shape(&ink(&arc(70.0, from, sweep))).unwrap();
            assert_eq!(found.kind, "ARC", "{from} {sweep}");
            let p = &found.points;
            assert_eq!(p.len(), 2 * (SEGMENTS + 1));
            let (a, b) = ([p[0], p[1]], [p[p.len() - 2], p[p.len() - 1]]);
            assert!((distance(a, b) - 140.0).abs() < 8.0);
        }
        // Drawn slightly slanted: the diameter snaps level.
        let level = recognize_shape(&ink(&arc(70.0, 184.0, 178.0))).unwrap();
        assert!((level.points[1] - level.points[level.points.len() - 1]).abs() < 1e-5);
    }

    #[test]
    fn other_curves_are_not_semicircles() {
        for path in [arc(70.0, 200.0, 70.0), arc(70.0, 0.0, 260.0)] {
            assert!(recognize_shape(&ink(&path)).is_none_or(|s| s.kind != "ARC"));
        }
        let circle = recognize_shape(&ink(&arc(70.0, 0.0, 360.0))).unwrap();
        assert_eq!(circle.kind, "ELLIPSE");
        for vertices in [
            vec![[0., 0.], [80., 0.], [80., 80.]],
            vec![[80., 0.], [0., 0.], [0., 60.], [80., 60.]],
            vec![[0., 0.], [25., -45.], [75., -45.], [100., 0.]],
            vec![[0., 0.], [50., -50.], [100., 0.]],
        ] {
            assert!(recognize_shape(&ink(&vertices)).is_none_or(|s| !is_curve(s.kind)));
        }
        // The resting pen jitters at the end while it is held.
        let mut held = arc(70.0, 180.0, 180.0);
        let [x, y] = held[held.len() - 1];
        held.extend((0..30).map(|i| [x + (i % 3) as f64 * 0.3, y + (i % 2) as f64 * 0.3]));
        assert_eq!(recognize_shape(&ink(&held)).unwrap().kind, "ARC");
    }

    #[test]
    fn dense_shaky_curved_arrows_with_small_heads_are_found() {
        let mut bad = Vec::new();
        let mut seed = 12345u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f64 / (1u64 << 31) as f64) - 0.5
        };
        for (radius, from, sweep) in [
            (110.0, 220.0, 80.0),
            (70.0, 180.0, 180.0),
            (60.0, 40.0, -270.0),
            (90.0, 0.0, 120.0),
            (200.0, 10.0, 60.0),
            (40.0, 0.0, 150.0),
        ] {
            for rot in (0..360).step_by(45) {
                for head in [12.0, 18.0, 26.0] {
                    let steps = 120;
                    let base: Vec<Point> = (0..=steps)
                        .map(|i| {
                            let a =
                                (from + rot as f64 + sweep * i as f64 / steps as f64).to_radians();
                            [
                                200.0 + radius * a.cos() + rnd() * 1.2,
                                200.0 + radius * a.sin() + rnd() * 1.2,
                            ]
                        })
                        .collect();
                    let path = with_head(base, head);
                    // dense: subdivide each segment finer, add trailing rest samples.
                    let mut pts: Vec<f64> = Vec::new();
                    for pair in path.windows(2) {
                        let d = distance(pair[0], pair[1]);
                        let n = (d / 2.0).ceil().max(1.0) as usize;
                        for k in 0..n {
                            let t = k as f64 / n as f64;
                            pts.extend([
                                pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                                pair[0][1] + (pair[1][1] - pair[0][1]) * t,
                                0.5,
                            ]);
                        }
                    }
                    let last = *path.last().unwrap();
                    for _ in 0..20 {
                        pts.extend([last[0] + rnd() * 0.3, last[1] + rnd() * 0.3, 0.5]);
                    }
                    let math = crate::math_symbols::recognize_math(&pts).map(|s| s.kind);
                    let shape = recognize_shape(&pts).map(|s| s.kind);
                    if math.is_some() || shape != Some("CURVE_ARROW") {
                        bad.push(format!("r{radius} from{from} sweep{sweep} rot{rot} head{head}: math={math:?} shape={shape:?}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} bad\n{}", bad.len(), bad.join("\n"));
    }
    #[test]
    fn curved_arrows_are_found_in_every_direction_and_never_become_math_signs() {
        let mut bad = Vec::new();
        for (radius, from, sweep) in [
            (110.0, 220.0, 80.0),
            (70.0, 180.0, 180.0),
            (60.0, 40.0, -270.0),
            (90.0, 0.0, 120.0),
            (90.0, 90.0, -100.0),
        ] {
            for rot in (0..360).step_by(30) {
                let base = arc(radius, from + rot as f64, sweep);
                let path = with_head(base, 22.0);
                let pts = ink(&path);
                let math = crate::math_symbols::recognize_math(&pts).map(|s| s.kind);
                let shape = recognize_shape(&pts).map(|s| s.kind);
                if math.is_some() || shape != Some("CURVE_ARROW") {
                    bad.push(format!(
                        "r{radius} from{from} sweep{sweep} rot{rot}: math={math:?} shape={shape:?}"
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "{} bad\n{}", bad.len(), bad.join("\n"));
    }
    #[test]
    fn curved_arrows_keep_their_bend_from_slight_to_three_quarters() {
        for (radius, from, sweep) in [
            (110.0, 220.0, 80.0),
            (70.0, 180.0, 180.0),
            (60.0, 40.0, -270.0),
        ] {
            let path = with_head(arc(radius, from, sweep), 22.0);
            let found = recognize_shape(&ink(&path)).unwrap();
            assert_eq!(found.kind, "CURVE_ARROW", "{from} {sweep}");
            let p = &found.points;
            assert!(distance([p[0], p[1]], path[0]) < 6.0);
            assert!(distance([p[p.len() - 2], p[p.len() - 1]], path[40]) < 8.0);
        }
        // Parabolic bend, no circle.
        let parabola: Vec<Point> = (0..=40)
            .map(|i| {
                let x = i as f64 * 5.0;
                [x, 0.006 * (x - 70.0) * (x - 70.0)]
            })
            .collect();
        let found = recognize_shape(&ink(&with_head(parabola, 24.0))).unwrap();
        assert_eq!(found.kind, "CURVE_ARROW");
    }

    /// User report 2026-12-02: a swung line (function graph) has to be recognized and smoothed too.
    #[test]
    fn a_calm_swung_line_becomes_one_smooth_curve_with_its_ends_kept() {
        // Shaky exponential-like graph with a slow start and a steep end, then the pen rests.
        let mut drawn: Vec<Point> = (0..=60)
            .map(|i| {
                let t = i as f64 / 60.0;
                let wobble = 1.2 * (i as f64 * 1.3).sin();
                [20.0 + 400.0 * t, 300.0 - 280.0 * t.powi(2) + wobble]
            })
            .collect();
        let end = *drawn.last().unwrap();
        drawn.extend(
            (0..20).map(|i| [end[0] + (i % 3) as f64 * 0.3, end[1] + (i % 2) as f64 * 0.3]),
        );
        let found = recognize_shape(&ink(&drawn)).expect("curve");
        assert_eq!(found.kind, "CURVE");
        let p = pairs_of(&found.points);
        assert_eq!(p.len(), SEGMENTS + 1);
        assert!(distance(p[0], drawn[0]) < 1e-6);
        assert!(distance(*p.last().unwrap(), end) < 2.0);
        // Smooth: no turn between neighbouring segments is sharp.
        for w in p.windows(3) {
            let a = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
            let b = (w[2][1] - w[1][1]).atan2(w[2][0] - w[1][0]);
            assert!((b - a).abs() < 0.2);
        }
        assert!(is_curve("CURVE"));
        // A gentle S also counts; zigzags, waves and loops stay ink.
        let s: Vec<Point> = (0..=60)
            .map(|i| {
                [
                    i as f64 * 6.0,
                    40.0 * (i as f64 / 60.0 * std::f64::consts::PI).sin(),
                ]
            })
            .collect();
        assert_eq!(recognize_shape(&ink(&s)).map(|c| c.kind), Some("CURVE"));
        let zigzag = [[0., 0.], [60., -50.], [120., 0.], [180., -50.], [240., 0.]];
        assert!(recognize_shape(&ink(&zigzag)).is_none_or(|s| s.kind != "CURVE"));
        let wave: Vec<Point> = (0..=80)
            .map(|i| [i as f64 * 5.0, 25.0 * (i as f64 / 6.0).sin()])
            .collect();
        assert!(recognize_shape(&ink(&wave)).is_none_or(|s| s.kind != "CURVE"));
    }

    fn pairs_of(p: &[f64]) -> Vec<Point> {
        p.chunks(2).map(|c| [c[0], c[1]]).collect()
    }

    #[test]
    fn straight_arrows_stay_straight_and_waves_stay_ink() {
        let line = (0..=20).map(|i| [i as f64 * 8.0, 0.0]).collect();
        let straight = recognize_shape(&ink(&with_head(line, 22.0))).unwrap();
        assert_eq!(straight.kind, "ARROW");
        let wave: Vec<Point> = (0..=60)
            .map(|i| [i as f64 * 5.0, 25.0 * (i as f64 / 5.0).sin()])
            .collect();
        assert!(recognize_shape(&ink(&with_head(wave, 20.0))).is_none_or(|s| !is_curve(s.kind)));
        // A bend without a head is no arrow.
        let bare = recognize_shape(&ink(&arc(110.0, 220.0, 80.0)));
        assert!(bare.is_none_or(|s| s.kind != "CURVE_ARROW"));
    }

    #[test]
    fn stored_curves_draw_a_head_and_follow_the_pen_from_their_start() {
        let path = with_head(arc(70.0, 180.0, 180.0), 22.0);
        let found = recognize_shape(&ink(&path)).unwrap();
        let element = found.as_element(found.points.clone(), "BALLPOINT", -1, 2.0);
        let crate::model::Element::Shape(stored) = &element else {
            panic!("shape expected")
        };
        let paths = geom::shape_paths(&stored.k, &stored.p, stored.w).unwrap();
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1][1], *paths[0].last().unwrap());
        assert!(geom::element_bounds(&element).is_some());
        let originals = [element.clone()];
        let hold = (stored.p[stored.p.len() - 2], stored.p[stored.p.len() - 1]);
        let mut gesture = Adjustment::new(&originals, hold, 1.0)
            .unwrap()
            .with_magnet(false);
        let moved = gesture
            .preview(&originals, (hold.0 + 60.0, hold.1 + 30.0))
            .unwrap();
        let crate::model::Element::Shape(moved) = &moved[0] else {
            panic!("shape expected")
        };
        assert!((moved.p[0] - stored.p[0]).abs() < 0.02 && (moved.p[1] - stored.p[1]).abs() < 0.02);
        assert!((moved.p[moved.p.len() - 2] - hold.0 - 60.0).abs() < 0.05);
        assert_eq!(moved.w, 2.0);
    }
}
