//! Shape recognition from the legacy Android ShapeRecognizer.kt, in page coordinates.
use crate::{
    curve_shapes::{recognize_curve_arrow, recognize_semicircle},
    geom::seg_dist,
    stroke_tools::simplify_indices,
};
use serde::Serialize;

type Point = [f64; 2];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecognizedShape {
    pub kind: &'static str,
    pub points: Vec<f64>,
}

impl RecognizedShape {
    pub fn as_element(
        &self,
        mut points: Vec<f64>,
        pen: &str,
        color: i64,
        width: f64,
    ) -> crate::model::Element {
        use crate::model::{Element, Extra, Shape};
        let mut extra = Extra::default();
        if matches!(self.kind, "LINE" | "ARROW" | "DOUBLE_ARROW")
            && points.len() == 4
            && self.points.len() == 4
        {
            points[..2].copy_from_slice(&self.points[..2]);
        }
        if self.kind == "RECT" || (self.kind == "POLY" && points.len() == 8) {
            extra.insert("roundCorners".into(), true.into());
        }
        Element::Shape(Shape {
            id: String::new(),
            k: self.kind.into(),
            pen: pen.into(),
            c: color,
            w: width,
            p: points,
            d: None,
            f: None,
            extra,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Recognition {
    Shape(RecognizedShape),
    Polyline(Vec<RecognizedShape>),
}

impl Recognition {
    pub fn shapes(&self) -> &[RecognizedShape] {
        match self {
            Self::Shape(shape) => std::slice::from_ref(shape),
            Self::Polyline(lines) => lines,
        }
    }
}

pub(crate) fn shape(
    kind: &'static str,
    points: impl IntoIterator<Item = Point>,
) -> RecognizedShape {
    RecognizedShape {
        kind,
        points: points.into_iter().flatten().collect(),
    }
}

pub(crate) fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn deviation(p: Point, a: Point, b: Point) -> f64 {
    seg_dist(p[0], p[1], a[0], a[1], b[0], b[1])
}

fn stroke(input: &[f64]) -> Option<(Vec<Point>, f64)> {
    // 4 points (12 floats) suffice for fast straight lines on 60 Hz tablets while rejecting taps.
    if !input.len().is_multiple_of(3) || input.len() < 12 || input.iter().any(|n| !n.is_finite()) {
        return None;
    }
    let mut points: Vec<_> = input
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| [p[0], p[1]])
        .collect();
    let length = |pts: &[Point]| pts.windows(2).map(|p| distance(p[0], p[1])).sum::<f64>();
    let mut len = length(&points);
    if !len.is_finite() {
        return None;
    }
    if points.len() >= 10 {
        // A return stroke close to the start can cut off the overhang after a closed shape.
        let limit = 0.06 * len;
        let mut far: f64 = 0.0;
        let halfway = points.len() / 2;
        let last = points.len() - 1;
        for (i, &p) in points.iter().enumerate().take(last) {
            let from_start = distance(p, points[0]);
            if i >= halfway && from_start < limit && far > 4.0 * limit {
                points.truncate(i + 1);
                len = length(&points);
                break;
            }
            far = far.max(from_start);
        }
    }
    (points.len() >= 4).then_some((points, len))
}

fn clean_line(first: Point, last: Point) -> RecognizedShape {
    let [dx, dy] = [(last[0] - first[0]).abs(), (last[1] - first[1]).abs()];
    let mut end = last;
    if dy < 0.09 * dx {
        end[1] = first[1];
    } else if dx < 0.09 * dy {
        end[0] = first[0];
    }
    shape("LINE", [first, end])
}

fn straight_path(points: &[Point], length: f64, first: Point, last: Point) -> bool {
    let gap = distance(first, last);
    length < 1.3 * gap
        && points
            .iter()
            .all(|&p| deviation(p, first, last) < (0.10 * gap).max(1.2))
}

fn straight_shaft_before_rest(
    points: &[Point],
    length: f64,
    first: Point,
    gap: f64,
) -> Option<Point> {
    let (end_index, span) = points
        .iter()
        .enumerate()
        .map(|(i, &point)| (i, distance(first, point)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    if span < 48.0 || span - gap < 1.0 {
        return None;
    }
    let tail: f64 = points[end_index..]
        .windows(2)
        .map(|w| distance(w[0], w[1]))
        .sum();
    let end = points[end_index];
    (tail <= (0.10 * span).min(12.0)
        && straight_path(&points[..=end_index], length - tail, first, end))
    .then_some(end)
}

pub fn recognize_shape(input: &[f64]) -> Option<RecognizedShape> {
    // Fast strokes on a low-rate tablet sometimes make it to the hold with just three reports.
    // Accept only a substantial straight pass, so sparse handwriting cannot become a polygon.
    if let [x0, y0, _, x1, y1, _, x2, y2, _] = *input {
        let (first, middle, last) = ([x0, y0], [x1, y1], [x2, y2]);
        let span = distance(first, last);
        if input.iter().all(|v| v.is_finite())
            && span >= 20.0
            && distance(first, middle).min(distance(middle, last)) >= 2.0
            && distance(first, middle) + distance(middle, last) <= 1.03 * span
            && deviation(middle, first, last) <= 0.06 * span
        {
            return Some(clean_line(first, last));
        }
        return None;
    }
    let (points, len) = stroke(input)?;
    let (first, last) = (points[0], *points.last()?);
    let mut min = first;
    let mut max = first;
    for p in &points {
        for axis in 0..2 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    let extent = (max[0] - min[0]).max(max[1] - min[1]);
    let diag = distance(min, max);
    if len < 12.0 || diag < 8.0 {
        return None;
    }
    let gap = distance(first, last);
    if gap >= 0.48 * diag && len - gap > (0.12 * gap).clamp(5.0, 16.0) {
        if let Some(arrow) = recognize_arrow(&points) {
            return Some(arrow);
        }
    }
    // Bent shafts can lead back close to their start, so there is no condition on the gap.
    if let Some(arrow) = recognize_curve_arrow(&points) {
        return Some(arrow);
    }
    let closed = gap < (0.25 * len).max(15.0) && len > 1.9 * extent;
    if !closed {
        if let Some(arc) = recognize_semicircle(&points) {
            return Some(arc);
        }
        if gap < 10.0 {
            return None;
        }
        // A small return as the pen settles into the hold can tilt the chord and make a straight
        // line look curved. Only drop a short tail after a substantial, clearly straight shaft.
        if let Some(end) = straight_shaft_before_rest(&points, len, first, gap) {
            return Some(clean_line(first, end));
        }
        if straight_path(&points, len, first, last) {
            return Some(clean_line(first, last));
        }
        return crate::curve_shapes::recognize_smooth_curve(&points);
    }

    if len < 30.0 || diag < 18.0 {
        return None;
    }
    let xy: Vec<_> = points.iter().flatten().copied().collect();
    // Corner tolerances follow the long side, which is right for compact shapes. A long, flat rectangle (a frame
    // around a line of handwriting) then gets a tolerance larger than its short sides, and its corners vanish.
    // For elongated strokes the scale is capped by the narrow side.
    let scale = extent.min(3.0 * narrow_width(&points));
    for factor in [0.07, 0.09, 0.11] {
        let Some(vertices) = polygon(&points, &xy, factor * scale, extent) else {
            continue;
        };
        let error: f64 = points
            .iter()
            .map(|&p| {
                edges(&vertices)
                    .map(|(a, b)| deviation(p, a, b))
                    .fold(f64::INFINITY, f64::min)
            })
            .sum();
        if error / points.len() as f64 > 0.035 * scale {
            continue;
        }
        if !is_strictly_convex(&vertices, scale) {
            continue;
        }
        if let Some(found) = regularize_polygon(&vertices) {
            return Some(found);
        }
    }
    fit_ellipse(&points)
}

fn recognize_arrow(points: &[Point]) -> Option<RecognizedShape> {
    let start = points[0];
    let farthest = *points
        .iter()
        .max_by(|&&a, &&b| distance(a, start).total_cmp(&distance(b, start)))?;
    let extent = distance(start, farthest);
    if extent < 14.0 {
        return None;
    }
    let axis = [
        (farthest[0] - start[0]) / extent,
        (farthest[1] - start[1]) / extent,
    ];
    let reversal = (0.04 * extent).clamp(2.0, 8.0);
    let (mut peak, mut forward) = (0, 0.0);
    let mut tip = None;
    for (index, &[x, y]) in points.iter().enumerate().skip(1) {
        let along = (x - start[0]) * axis[0] + (y - start[1]) * axis[1];
        if along > forward {
            (peak, forward) = (index, along);
        } else if forward >= 0.82 * extent && forward - along >= reversal {
            tip = Some(peak);
            break;
        }
    }
    let tip = tip?;
    let end = points[tip];
    let shaft = distance(start, end);
    if shaft < 14.0
        || points[..tip]
            .iter()
            .any(|&p| deviation(p, start, end) > 0.10 * shaft)
    {
        return None;
    }
    let direction = [(end[0] - start[0]) / shaft, (end[1] - start[1]) / shaft];
    arrow_head_follows(points, tip, direction, shaft).then(|| shape("ARROW", [start, end]))
}

/// Arrow head drawn in one go after the shaft reached its tip at `points[tip]`: both barbs behind the tip, open or
/// closed. `direction` is the unit vector in which the shaft arrives, `shaft` its length.
pub(crate) fn arrow_head_follows(
    points: &[Point],
    tip: usize,
    [ux, uy]: Point,
    shaft: f64,
) -> bool {
    let end = points[tip];
    let wing = |[x, y]: Point| {
        let (dx, dy) = (x - end[0], y - end[1]);
        [-(dx * ux + dy * uy), dy * ux - dx * uy]
    };
    let min_back = (0.04 * shaft).clamp(2.0, 8.0);
    let min_side = (0.022 * shaft).clamp(2.0, 6.0);
    let (mut left, mut right) = (None, None);
    for (index, &point) in points.iter().enumerate().skip(tip + 1) {
        let [back, side] = wing(point);
        if !(min_back..=0.55 * shaft).contains(&back) || side.abs() > 0.4 * shaft {
            continue;
        }
        let target = if side < 0.0 { &mut left } else { &mut right };
        if side.abs() >= min_side && target.is_none_or(|(_, best)| side.abs() > best) {
            *target = Some((index, side.abs()));
        }
    }
    let (Some((left, _)), Some((right, _))) = (left, right) else {
        return false;
    };
    let (first, second) = (left.min(right), left.max(right));
    let first_wing = points[first];
    let second_wing = points[second];
    let head = distance(first_wing, end).max(distance(second_wing, end));
    let tolerance = (0.25 * head).max(2.0);
    let path_follows =
        |range: &[Point], a, b| range.iter().all(|&p| deviation(p, a, b) <= tolerance);
    if !path_follows(&points[tip..=first], end, first_wing) {
        return false;
    }
    let tail = &points[second..];
    let last = points[points.len() - 1];
    let closed = distance(last, end) <= tolerance * 1.5
        && path_follows(&points[first..=second], first_wing, second_wing)
        && path_follows(tail, second_wing, end);
    if closed {
        return true;
    }
    let between = &points[first..=second];
    let Some((return_index, return_point)) = between
        .iter()
        .enumerate()
        .min_by(|(_, &a), (_, &b)| distance(a, end).total_cmp(&distance(b, end)))
    else {
        return false;
    };
    distance(last, second_wing) <= tolerance
        && distance(*return_point, end) <= tolerance
        && path_follows(&between[..=return_index], first_wing, end)
        && path_follows(&between[return_index..], end, second_wing)
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

/// Interior angle in degrees between the rays from `b` through `a` and `c`.
pub fn angle(a: Point, b: Point, c: Point) -> f64 {
    let (u, v) = ([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]]);
    let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
    if lu < 1e-3 || lv < 1e-3 {
        return 180.0;
    }
    ((u[0] * v[0] + u[1] * v[1]) / (lu * lv))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

fn polygon(points: &[Point], xy: &[f64], epsilon: f64, extent: f64) -> Option<Vec<Point>> {
    let indices = simplify_indices(xy, epsilon).ok()?;
    let mut v: Vec<_> = indices.into_iter().map(|i| points[i]).collect();
    // Three samples only trace two sides, even if the tips of a narrow angle nearly meet.
    if v.len() < 4 {
        return None;
    }
    const ALIGNED: f64 = 150.0;
    let n = v.len();
    if distance(v[0], v[n - 1]) < 2.2 * epsilon {
        // Keep the actual start of a triangle when the last side already heads straight there. Averaging the
        // endpoints in a narrow triangle can shorten its only short edge enough to lose the corner.
        let closing_triangle = n == 4 && angle(v[n - 2], v[n - 1], v[0]) > 170.0;
        let last = v.pop()?;
        if !closing_triangle {
            v[0] = midpoint(v[0], last);
        }
    } else if let Some(corner) =
        close_missing_corner(v[1], v[0], v[n - 2], v[n - 1], epsilon, extent)
    {
        v[0] = corner;
        v.pop();
    } else if angle(v[n - 2], v[n - 1], v[0]) <= ALIGNED && angle(v[n - 1], v[0], v[1]) <= ALIGNED {
        // A wider gap must continue an edge the pen actually drew.
        return None;
    }
    while v.len() >= 4 && angle(v[v.len() - 1], v[0], v[1]) > ALIGNED {
        v.remove(0);
    }
    while v.len() >= 4 && angle(v[v.len() - 2], v[v.len() - 1], v[0]) > ALIGNED {
        v.pop();
    }
    while v.len() > 3 {
        let Some(i) = edges(&v).position(|(a, b)| distance(a, b) < 2.2 * epsilon) else {
            break;
        };
        let j = (i + 1) % v.len();
        v[i] = midpoint(v[i], v[j]);
        v.remove(j);
    }
    while v.len() > 3 {
        let Some(i) = (0..v.len())
            .find(|&i| angle(v[(i + v.len() - 1) % v.len()], v[i], v[(i + 1) % v.len()]) > 160.0)
        else {
            break;
        };
        v.remove(i);
    }
    (3..=4).contains(&v.len()).then_some(v)
}

/// Extends the first edge (`prev_start -> start`) and last edge (`prev_end -> end`) to their intersection when
/// a slightly-open polygon stopped just before closing its corner.
fn close_missing_corner(
    prev_start: Point,
    start: Point,
    prev_end: Point,
    end: Point,
    epsilon: f64,
    extent: f64,
) -> Option<Point> {
    let l1 = distance(prev_start, start);
    let l2 = distance(prev_end, end);
    if l1 < 1e-3 || l2 < 1e-3 {
        return None;
    }
    let d1 = [
        (start[0] - prev_start[0]) / l1,
        (start[1] - prev_start[1]) / l1,
    ];
    let d2 = [(end[0] - prev_end[0]) / l2, (end[1] - prev_end[1]) / l2];
    let denom = d1[0] * d2[1] - d1[1] * d2[0];
    if denom.abs() < 0.35 {
        return None;
    }
    let r = [end[0] - start[0], end[1] - start[1]];
    let t1 = (r[0] * d2[1] - r[1] * d2[0]) / denom;
    let t2 = (r[0] * d1[1] - r[1] * d1[0]) / denom;
    if t1 < -1.5 * epsilon || t2 < -1.5 * epsilon || t1 > 0.45 * extent || t2 > 0.45 * extent {
        return None;
    }
    if t1 <= 0.0 && t2 <= 0.0 {
        return None;
    }
    let corner = [start[0] + t1 * d1[0], start[1] + t1 * d1[1]];
    let gap = distance(start, end);
    let reach = gap * 1.15 + epsilon;
    (distance(corner, start) <= reach && distance(corner, end) <= reach).then_some(corner)
}

fn vec_angle(u: Point, v: Point) -> f64 {
    let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
    if lu < 1e-6 || lv < 1e-6 {
        return 180.0;
    }
    ((u[0] * v[0] + u[1] * v[1]) / (lu * lv))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

fn snap_cardinal(v: Point, max_deg: f64) -> Point {
    let len = v[0].hypot(v[1]);
    if len < 1e-6 {
        return v;
    }
    let limit = len * max_deg.to_radians().sin();
    if v[1].abs() <= limit {
        [v[0].signum() * len, 0.0]
    } else if v[0].abs() <= limit {
        [0.0, v[1].signum() * len]
    } else {
        v
    }
}

fn is_strictly_convex(v: &[Point], extent: f64) -> bool {
    let n = v.len();
    if !(3..=4).contains(&n) {
        return false;
    }
    let mut sign = 0.0_f64;
    for i in 0..n {
        let prev = v[(i + n - 1) % n];
        let curr = v[i];
        let next = v[(i + 1) % n];
        if distance(curr, next) < 0.12 * extent {
            return false;
        }
        if !(18.0..=158.0).contains(&angle(prev, curr, next)) {
            return false;
        }
        let cross =
            (curr[0] - prev[0]) * (next[1] - curr[1]) - (curr[1] - prev[1]) * (next[0] - curr[0]);
        if cross.abs() < 1e-4 {
            return false;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

fn regularize_polygon(v: &[Point]) -> Option<RecognizedShape> {
    match *v {
        [a, b, c] => Some(regularize_triangle([a, b, c])),
        [a, b, c, d] => regularize_quad([a, b, c, d]),
        _ => None,
    }
}

/// Snaps hand-drawn triangles to clean symmetric (isosceles / equilateral) or right triangles,
/// leveling near-horizontal/near-vertical bases.
fn regularize_triangle(mut v: [Point; 3]) -> RecognizedShape {
    let cardinal_limit = 14.0_f64.to_radians().sin();
    let edge_cardinal = |a: Point, b: Point| -> Option<usize> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-6 {
            return None;
        }
        if dy.abs() <= len * cardinal_limit {
            Some(0) // horizontal
        } else if dx.abs() <= len * cardinal_limit {
            Some(1) // vertical
        } else {
            None
        }
    };
    let cardinals = [
        edge_cardinal(v[0], v[1]),
        edge_cardinal(v[1], v[2]),
        edge_cardinal(v[2], v[0]),
    ];
    // Two cardinal legs (one horizontal, one vertical): right triangle aligned to the axes.
    for i in 0..3 {
        let j = (i + 1) % 3;
        if let (Some(ai), Some(aj)) = (cardinals[i], cardinals[j]) {
            if ai != aj {
                let corner = j;
                let a_idx = i;
                let b_idx = (j + 1) % 3;
                let (h_idx, v_idx) = if ai == 0 {
                    (a_idx, b_idx)
                } else {
                    (b_idx, a_idx)
                };
                let y = (v[corner][1] + v[h_idx][1]) / 2.0;
                let x = (v[corner][0] + v[v_idx][0]) / 2.0;
                v[corner] = [x, y];
                v[h_idx][1] = y;
                v[v_idx][0] = x;
                let lh = (v[h_idx][0] - x).abs();
                let lv = (v[v_idx][1] - y).abs();
                if (lh - lv).abs() <= 0.10 * lh.max(lv) {
                    let side = (lh + lv) / 2.0;
                    v[h_idx][0] = x + side * (v[h_idx][0] - x).signum();
                    v[v_idx][1] = y + side * (v[v_idx][1] - y).signum();
                }
                return shape("POLY", v);
            }
        }
    }
    // One cardinal base: level it, then center a nearly-centered apex (isosceles / equilateral)
    // or snap a right-angle corner.
    if let Some((base_edge, axis)) = cardinals
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.map(|axis| (i, axis)))
        .min_by(|&(i, _), &(j, _)| {
            let tilt = |idx: usize| {
                let (a, b) = (v[idx], v[(idx + 1) % 3]);
                let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                dx.min(dy) / dx.hypot(dy).max(1e-6)
            };
            tilt(i).total_cmp(&tilt(j))
        })
    {
        let i0 = base_edge;
        let i1 = (base_edge + 1) % 3;
        let apex_idx = (base_edge + 2) % 3;
        if axis == 0 {
            let y = (v[i0][1] + v[i1][1]) / 2.0;
            v[i0][1] = y;
            v[i1][1] = y;
        } else {
            let x = (v[i0][0] + v[i1][0]) / 2.0;
            v[i0][0] = x;
            v[i1][0] = x;
        }
        let (b0, b1, p) = (v[i0], v[i1], v[apex_idx]);
        let base_len = distance(b0, b1);
        if base_len > 1e-3 {
            let mid = midpoint(b0, b1);
            let u = [(b1[0] - b0[0]) / base_len, (b1[1] - b0[1]) / base_len];
            let n = [-u[1], u[0]];
            let rel = [p[0] - mid[0], p[1] - mid[1]];
            let mut along = rel[0] * u[0] + rel[1] * u[1];
            let mut height = rel[0] * n[0] + rel[1] * n[1];
            if along.abs() <= 0.25 * base_len {
                along = 0.0;
                let eq_h = base_len * 3.0_f64.sqrt() / 2.0;
                if (height.abs() - eq_h).abs() <= 0.12 * base_len {
                    height = eq_h.copysign(height);
                }
            } else if (along.abs() - 0.5 * base_len).abs() <= 0.15 * base_len {
                let corner_ang = if along < 0.0 {
                    angle(b1, b0, p)
                } else {
                    angle(b0, b1, p)
                };
                if (corner_ang - 90.0).abs() <= 14.0 {
                    along = (0.5 * base_len).copysign(along);
                }
            }
            v[apex_idx] = [
                mid[0] + along * u[0] + height * n[0],
                mid[1] + along * u[1] + height * n[1],
            ];
        }
        return shape("POLY", v);
    }
    // Deliberately rotated triangle: regularize equilateral, isosceles, or right triangles.
    let sides = [
        distance(v[1], v[2]),
        distance(v[2], v[0]),
        distance(v[0], v[1]),
    ];
    let max_s = sides.into_iter().fold(0.0_f64, f64::max);
    let min_s = sides.into_iter().fold(f64::INFINITY, f64::min);
    if max_s > 1e-3 && (max_s - min_s) <= 0.18 * max_s {
        let g = [
            (v[0][0] + v[1][0] + v[2][0]) / 3.0,
            (v[0][1] + v[1][1] + v[2][1]) / 3.0,
        ];
        let r = (distance(g, v[0]) + distance(g, v[1]) + distance(g, v[2])) / 3.0;
        let cross =
            (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[1][1] - v[0][1]) * (v[2][0] - v[0][0]);
        let step = (std::f64::consts::TAU / 3.0).copysign(cross);
        let a0 = (v[0][1] - g[1]).atan2(v[0][0] - g[0]);
        for (k, vertex) in v.iter_mut().enumerate() {
            let (s, c) = (a0 + step * k as f64).sin_cos();
            *vertex = [g[0] + r * c, g[1] + r * s];
        }
        return shape("POLY", v);
    }
    // Best isosceles symmetry axis (two sides within 20% of each other).
    if let Some((apex_idx, _)) = (0..3)
        .map(|i| {
            let l1 = sides[(i + 1) % 3];
            let l2 = sides[(i + 2) % 3];
            (i, (l1 - l2).abs() / l1.max(l2).max(1e-6))
        })
        .filter(|&(_, diff)| diff <= 0.20)
        .min_by(|a, b| a.1.total_cmp(&b.1))
    {
        let b0 = v[(apex_idx + 1) % 3];
        let b1 = v[(apex_idx + 2) % 3];
        let base_len = distance(b0, b1);
        if base_len > 1e-3 {
            let mid = midpoint(b0, b1);
            let n = [-(b1[1] - b0[1]) / base_len, (b1[0] - b0[0]) / base_len];
            let height = (v[apex_idx][0] - mid[0]) * n[0] + (v[apex_idx][1] - mid[1]) * n[1];
            v[apex_idx] = [mid[0] + height * n[0], mid[1] + height * n[1]];
        }
    }
    shape("POLY", v)
}

/// Classifies and regularizes a convex 4-gon into a known symmetric shape:
/// rectangle/square (horizontal `RECT` or rotated `POLY`), symmetric parallelogram/rhombus/diamond,
/// or symmetric isosceles trapezoid. Arbitrary crooked quadrilaterals return `None`.
fn regularize_quad(v: [Point; 4]) -> Option<RecognizedShape> {
    let e = [
        [v[1][0] - v[0][0], v[1][1] - v[0][1]],
        [v[2][0] - v[1][0], v[2][1] - v[1][1]],
        [v[3][0] - v[2][0], v[3][1] - v[2][1]],
        [v[0][0] - v[3][0], v[0][1] - v[3][1]],
    ];
    let l = e.map(|s| s[0].hypot(s[1]));
    let ang = [
        angle(v[3], v[0], v[1]),
        angle(v[0], v[1], v[2]),
        angle(v[1], v[2], v[3]),
        angle(v[2], v[3], v[0]),
    ];
    let center = [
        (v[0][0] + v[1][0] + v[2][0] + v[3][0]) / 4.0,
        (v[0][1] + v[1][1] + v[2][1] + v[3][1]) / 4.0,
    ];
    let u = [(e[0][0] - e[2][0]) / 2.0, (e[0][1] - e[2][1]) / 2.0];
    let w = [(e[1][0] - e[3][0]) / 2.0, (e[1][1] - e[3][1]) / 2.0];
    let opp_02 = vec_angle(e[0], [-e[2][0], -e[2][1]]);
    let opp_13 = vec_angle(e[1], [-e[3][0], -e[3][1]]);
    let ratio_02 = l[0].min(l[2]) / l[0].max(l[2]).max(1e-6);
    let ratio_13 = l[1].min(l[3]) / l[1].max(l[3]).max(1e-6);
    let theta = vec_angle(u, w);

    // 1. Rectangle or square (axis-aligned RECT when close to horizontal/vertical, else exact rotated POLY).
    if (theta - 90.0).abs() <= 16.0
        && ang.iter().all(|&a| (a - 90.0).abs() <= 24.0)
        && ratio_02 >= 0.70
        && ratio_13 >= 0.70
    {
        let u_ang = u[1].atan2(u[0]);
        let cardinal = (u_ang / std::f64::consts::FRAC_PI_2).round() * std::f64::consts::FRAC_PI_2;
        if (u_ang - cardinal).abs() <= 16.0_f64.to_radians() {
            let (lu, lw) = (u[0].hypot(u[1]), w[0].hypot(w[1]));
            let (half_w, half_h) = if u[0].abs() >= u[1].abs() {
                (lu / 2.0, lw / 2.0)
            } else {
                (lw / 2.0, lu / 2.0)
            };
            return Some(shape(
                "RECT",
                [
                    [center[0] - half_w, center[1] - half_h],
                    [center[0] + half_w, center[1] + half_h],
                ],
            ));
        }
        // Rotated rectangle / 45° diamond: snap near-45° tilts and make sides strictly perpendicular.
        let diag = (u_ang / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
        let snapped = if (u_ang - diag).abs() <= 10.0_f64.to_radians() {
            diag
        } else {
            u_ang
        };
        let (s, c) = snapped.sin_cos();
        let u_dir = [c, s];
        let perp_sign = if -s * w[0] + c * w[1] >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let w_dir = [-s * perp_sign, c * perp_sign];
        let (mut lu, mut lw) = (u[0].hypot(u[1]), w[0].hypot(w[1]));
        if (lu - lw).abs() <= 0.12 * lu.max(lw) {
            let avg = (lu + lw) / 2.0;
            lu = avg;
            lw = avg;
        }
        let uh = [u_dir[0] * lu / 2.0, u_dir[1] * lu / 2.0];
        let wh = [w_dir[0] * lw / 2.0, w_dir[1] * lw / 2.0];
        return Some(shape(
            "POLY",
            [
                [center[0] - uh[0] - wh[0], center[1] - uh[1] - wh[1]],
                [center[0] + uh[0] - wh[0], center[1] + uh[1] - wh[1]],
                [center[0] + uh[0] + wh[0], center[1] + uh[1] + wh[1]],
                [center[0] - uh[0] + wh[0], center[1] - uh[1] + wh[1]],
            ],
        ));
    }

    // 2. Symmetric parallelogram, rhombus, or axis-aligned diamond.
    if opp_02 <= 25.0 && opp_13 <= 25.0 && ratio_02 >= 0.65 && ratio_13 >= 0.65 {
        let (lu, lw) = (u[0].hypot(u[1]), w[0].hypot(w[1]));
        let d1 = [u[0] + w[0], u[1] + w[1]];
        let d2 = [u[0] - w[0], u[1] - w[1]];
        let d1_s = snap_cardinal(d1, 14.0);
        let d2_s = snap_cardinal(d2, 14.0);
        let d1_cardinal = d1_s[0] == 0.0 || d1_s[1] == 0.0;
        let d2_cardinal = d2_s[0] == 0.0 || d2_s[1] == 0.0;
        let diag_perp = (d1_s[0] == 0.0) != (d2_s[0] == 0.0);
        if (lu - lw).abs() <= 0.16 * lu.max(lw) && d1_cardinal && d2_cardinal && diag_perp {
            let u_d = [(d1_s[0] + d2_s[0]) / 2.0, (d1_s[1] + d2_s[1]) / 2.0];
            let w_d = [(d1_s[0] - d2_s[0]) / 2.0, (d1_s[1] - d2_s[1]) / 2.0];
            return Some(shape(
                "POLY",
                [
                    [
                        center[0] - u_d[0] / 2.0 - w_d[0] / 2.0,
                        center[1] - u_d[1] / 2.0 - w_d[1] / 2.0,
                    ],
                    [
                        center[0] + u_d[0] / 2.0 - w_d[0] / 2.0,
                        center[1] + u_d[1] / 2.0 - w_d[1] / 2.0,
                    ],
                    [
                        center[0] + u_d[0] / 2.0 + w_d[0] / 2.0,
                        center[1] + u_d[1] / 2.0 + w_d[1] / 2.0,
                    ],
                    [
                        center[0] - u_d[0] / 2.0 + w_d[0] / 2.0,
                        center[1] - u_d[1] / 2.0 + w_d[1] / 2.0,
                    ],
                ],
            ));
        }
        let mut us = snap_cardinal(u, 15.0);
        let mut ws = snap_cardinal(w, 15.0);
        if !(20.0..=160.0).contains(&vec_angle(us, ws)) {
            return None;
        }
        let (lus, lws) = (us[0].hypot(us[1]), ws[0].hypot(ws[1]));
        if (lus - lws).abs() <= 0.10 * lus.max(lws) && lus > 1e-6 && lws > 1e-6 {
            let avg = (lus + lws) / 2.0;
            us = [us[0] / lus * avg, us[1] / lus * avg];
            ws = [ws[0] / lws * avg, ws[1] / lws * avg];
        }
        let uh = [us[0] / 2.0, us[1] / 2.0];
        let wh = [ws[0] / 2.0, ws[1] / 2.0];
        return Some(shape(
            "POLY",
            [
                [center[0] - uh[0] - wh[0], center[1] - uh[1] - wh[1]],
                [center[0] + uh[0] - wh[0], center[1] + uh[1] - wh[1]],
                [center[0] + uh[0] + wh[0], center[1] + uh[1] + wh[1]],
                [center[0] - uh[0] + wh[0], center[1] - uh[1] + wh[1]],
            ],
        ));
    }

    // 3. Symmetric (isosceles) trapezoid: one pair of parallel bases, two equal symmetric slanted legs.
    for (a, b, leg1, leg2) in [(0usize, 2usize, 1usize, 3usize), (1, 3, 2, 0)] {
        let base_diff = vec_angle(e[a], [-e[b][0], -e[b][1]]);
        let leg_diff = vec_angle(e[leg1], [-e[leg2][0], -e[leg2][1]]);
        let leg_ratio = l[leg1].min(l[leg2]) / l[leg1].max(l[leg2]).max(1e-6);
        if base_diff > 18.0 || leg_diff <= 25.0 || leg_ratio < 0.72 {
            continue;
        }
        let (long_edge, short_edge) = if l[a] >= l[b] { (a, b) } else { (b, a) };
        let base_ang1 = ang[long_edge];
        let base_ang2 = ang[(long_edge + 1) % 4];
        if (base_ang1 - base_ang2).abs() > 20.0 || base_ang1 >= 86.0 || base_ang2 >= 86.0 {
            continue;
        }
        let raw_dir = [
            e[long_edge][0] - e[short_edge][0],
            e[long_edge][1] - e[short_edge][1],
        ];
        let snapped = snap_cardinal(raw_dir, 15.0);
        let slen = snapped[0].hypot(snapped[1]);
        if slen < 1e-6 {
            continue;
        }
        let dir = [snapped[0] / slen, snapped[1] / slen];
        let mid_long = midpoint(v[long_edge], v[(long_edge + 1) % 4]);
        let mid_short = midpoint(v[short_edge], v[(short_edge + 1) % 4]);
        let mut n = [-dir[1], dir[0]];
        let mut h = (mid_short[0] - mid_long[0]) * n[0] + (mid_short[1] - mid_long[1]) * n[1];
        if h < 0.0 {
            n = [-n[0], -n[1]];
            h = -h;
        }
        let cm = midpoint(mid_long, mid_short);
        let hl = l[long_edge] / 2.0;
        let hs = l[short_edge] / 2.0;
        let c_long = [cm[0] - n[0] * h / 2.0, cm[1] - n[1] * h / 2.0];
        let c_short = [cm[0] + n[0] * h / 2.0, cm[1] + n[1] * h / 2.0];
        let mut out = [[0.0; 2]; 4];
        out[long_edge] = [c_long[0] - dir[0] * hl, c_long[1] - dir[1] * hl];
        out[(long_edge + 1) % 4] = [c_long[0] + dir[0] * hl, c_long[1] + dir[1] * hl];
        out[short_edge] = [c_short[0] + dir[0] * hs, c_short[1] + dir[1] * hs];
        out[(short_edge + 1) % 4] = [c_short[0] - dir[0] * hs, c_short[1] - dir[1] * hs];
        return Some(shape("POLY", out));
    }

    None
}

/// Width of the points across their main direction (the short side of a long, possibly tilted shape).
fn narrow_width(points: &[Point]) -> f64 {
    let n = points.len() as f64;
    let [mx, my] = points
        .iter()
        .fold([0.0, 0.0], |[x, y], p| [x + p[0] / n, y + p[1] / n]);
    let [xx, yy, xy] = points.iter().fold([0.0, 0.0, 0.0], |[xx, yy, xy], p| {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        [xx + dx * dx, yy + dy * dy, xy + dx * dy]
    });
    let (s, c) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
    let (lo, hi) = points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            let across = -(p[0] - mx) * s + (p[1] - my) * c;
            (lo.min(across), hi.max(across))
        });
    if hi >= lo {
        hi - lo
    } else {
        f64::INFINITY
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

fn fit_ellipse(points: &[Point]) -> Option<RecognizedShape> {
    let points = resample(points)?;
    let n = points.len() as f64;
    let [mx, my] = points
        .iter()
        .fold([0.0, 0.0], |[x, y], p| [x + p[0] / n, y + p[1] / n]);
    let [xx, yy, xy] = points.iter().fold([0.0, 0.0, 0.0], |[xx, yy, xy], p| {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        [xx + dx * dx, yy + dy * dy, xy + dx * dy]
    });
    let (s, c) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
    let axes = points.map(|[x, y]| {
        let (dx, dy) = (x - mx, y - my);
        [dx * c + dy * s, -dx * s + dy * c]
    });
    let mut min = axes[0];
    let mut max = axes[0];
    for p in axes {
        for axis in 0..2 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    let [u, v] = midpoint(min, max);
    let (mut a, mut b) = ((max[0] - min[0]) / 2.0, (max[1] - min[1]) / 2.0);
    if a < 7.0 || b < 7.0 {
        return None;
    }
    let [mean, mean_sq] = axes.iter().fold([0.0, 0.0], |[sum, sum_sq], p| {
        let r = ((p[0] - u) / a).hypot((p[1] - v) / b);
        [sum + r / n, sum_sq + r * r / n]
    });
    if (mean_sq - mean * mean).max(0.0).sqrt() >= 0.11 || !(0.85..=1.12).contains(&mean) {
        return None;
    }
    let round = (a - b).abs() < 0.15 * a.max(b);
    if round {
        a = (a + b) / 2.0;
        b = a;
    }
    let (x, y) = (mx + u * c - v * s, my + u * s + v * c);
    // A circle has no turn of its own, and an ellipse that is only a little tilted was meant level (or upright): the
    // fit's arbitrary angle would otherwise show up as tilted handles when the shape is edited.
    let turn = s.atan2(c);
    let level = (turn / std::f64::consts::FRAC_PI_2).round() * std::f64::consts::FRAC_PI_2;
    let (s, c) = if round || (turn - level).abs() < 10f64.to_radians() {
        level.sin_cos()
    } else {
        (s, c)
    };
    Some(shape(
        "ELLIPSE",
        [[x, y], [x + a * c, y + a * s], [x - b * s, y + b * c]],
    ))
}

fn resample(points: &[Point]) -> Option<[Point; 72]> {
    let cumulative: Vec<_> = std::iter::once(0.0)
        .chain(points.windows(2).scan(0.0, |sum, p| {
            *sum += distance(p[0], p[1]);
            Some(*sum)
        }))
        .collect();
    let total = *cumulative.last()?;
    if total < 1e-3 {
        return None;
    }
    let mut segment = 1;
    Some(std::array::from_fn(|i| {
        let target = total * i as f64 / 71.0;
        while segment < points.len() - 1 && cumulative[segment] < target {
            segment += 1;
        }
        let d = cumulative[segment] - cumulative[segment - 1];
        let t = if d < 1e-6 {
            0.0
        } else {
            ((target - cumulative[segment - 1]) / d).clamp(0.0, 1.0)
        };
        let (a, b) = (points[segment - 1], points[segment]);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }))
}

/// Shortest leg of a held angle, in recognition units (about screen points): clearly longer than the strokes of an
/// "L", a "V" or a tick in handwriting, which stay ink.
const ANGLE_LEG_MIN: f64 = 44.0;
/// Long, held angles can be acute. A near reversal with barely separated tips still stays ink.
const ANGLE_MIN: f64 = 15.0;
/// Two straight legs meeting at one corner, an angle (GitHub #2: "New shape request: Angle. Specially, right
/// angle"), as one [`crate::angle_shape`] object. Legs close to the axes become level or upright; the corner snaps
/// ([`crate::angle_shape::snap`]: exactly 45° or 90° from 10° away) while the leg drawn last turns about the corner
/// and keeps its length.
pub fn recognize_angle(input: &[f64]) -> Option<Vec<RecognizedShape>> {
    let vertices = polyline_vertices(input, ANGLE_MIN)?;
    let [a, b, c] = vertices[..] else {
        return None;
    };
    let (leg_a, leg_c) = (distance(a, b), distance(b, c));
    if leg_a.min(leg_c) < ANGLE_LEG_MIN {
        return None;
    }
    // One angle object (GitHub #2): legs, mark and value. The value snaps (right angles and 45° from 10° away, other
    // steps of 15° a little, else whole degrees); the leg drawn last turns, the one drawn first stays where it was.
    use crate::angle_shape::{snap, Angle};
    let drawn = Angle::between(a, b, c);
    let snapped = snap(drawn.degrees());
    let angle = if drawn.first == a {
        drawn.with_degrees(snapped)?
    } else {
        drawn.swapped().with_degrees(360.0 - snapped)?.swapped()
    };
    Some(vec![shape(
        crate::angle_shape::KIND,
        [angle.first, angle.vertex, angle.second],
    )])
}

pub fn recognize_polyline(input: &[f64]) -> Option<Vec<RecognizedShape>> {
    let vertices = polyline_vertices(input, 30.0)?;
    Some(
        vertices
            .windows(2)
            .map(|p| shape("LINE", [p[0], p[1]]))
            .collect(),
    )
}

fn polyline_vertices(input: &[f64], min_angle: f64) -> Option<Vec<Point>> {
    let (points, len) = stroke(input)?;
    if len < 60.0 || distance(points[0], *points.last()?) < 0.12 * len {
        return None;
    }
    let xy: Vec<_> = points.iter().flatten().copied().collect();
    let indices = simplify_indices(&xy, (0.03 * len).max(5.0)).ok()?;
    if !(3..=7).contains(&indices.len()) {
        return None;
    }
    let mut v: Vec<_> = indices.into_iter().map(|i| points[i]).collect();
    if v.windows(2).any(|p| distance(p[0], p[1]) < 0.08 * len)
        || v.windows(3).any(|p| {
            // Tight direction changes like those in handwriting zigzags stay as ink.
            !(min_angle..=(std::f64::consts::PI - 0.45).to_degrees())
                .contains(&angle(p[0], p[1], p[2]))
        })
    {
        return None;
    }
    for i in 1..v.len() {
        let [a, b] = [v[i - 1], v[i]];
        let (dx, dy) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
        let m = midpoint(a, b);
        if dy < 0.12 * dx {
            v[i - 1][1] = m[1];
            v[i][1] = m[1];
        } else if dx < 0.12 * dy {
            v[i - 1][0] = m[0];
            v[i][0] = m[0];
        }
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(vertices: &[Point]) -> Vec<f64> {
        let mut points = Vec::new();
        for seg in vertices.windows(2) {
            for j in 0..10 {
                let t = j as f64 / 10.0;
                points.extend([
                    seg[0][0] + (seg[1][0] - seg[0][0]) * t,
                    seg[0][1] + (seg[1][1] - seg[0][1]) * t,
                    0.5,
                ]);
            }
        }
        let [x, y] = *vertices.last().unwrap();
        points.extend([x, y, 0.5]);
        points
    }

    fn pairs(p: &[f64]) -> Vec<Point> {
        p.as_chunks::<2>().0.to_vec()
    }

    #[test]
    fn a_long_line_can_end_in_a_small_return_before_the_hold() {
        let line = ink(&[[0., 0.], [30., -19.], [62., -38.], [98., -62.], [95., -54.]]);
        let found = recognize_shape(&line).unwrap();
        assert_eq!(found.kind, "LINE");
        assert_eq!(found.points, [0., 0., 98., -62.]);
    }

    #[test]
    fn hand_drawn_parallelogram_becomes_symmetric_with_parallel_level_edges() {
        // Imperfect hand-drawn parallelogram: slightly tilted top/bottom, unequal top/bottom length,
        // slightly different side slants.
        let stroke = ink(&[
            [265., 505.],
            [200., 660.],
            [410., 665.],
            [500., 520.],
            [268., 506.],
        ]);
        let found = recognize_shape(&stroke).expect("parallelogram recognized");
        assert_eq!(found.kind, "POLY");
        let v = pairs(&found.points);
        assert_eq!(v.len(), 4);
        let e = [
            [v[1][0] - v[0][0], v[1][1] - v[0][1]],
            [v[2][0] - v[1][0], v[2][1] - v[1][1]],
            [v[3][0] - v[2][0], v[3][1] - v[2][1]],
            [v[0][0] - v[3][0], v[0][1] - v[3][1]],
        ];
        // Opposite edges are exact negatives of each other (parallel and equal length).
        assert!((e[0][0] + e[2][0]).abs() < 1e-6 && (e[0][1] + e[2][1]).abs() < 1e-6);
        assert!((e[1][0] + e[3][0]).abs() < 1e-6 && (e[1][1] + e[3][1]).abs() < 1e-6);
        // Horizontal top & bottom edges snapped level.
        assert!(e[1][1].abs() < 1e-6 && e[3][1].abs() < 1e-6, "level: {e:?}");
        // Still slanted (not forced into a rectangle).
        assert!(e[0][0].abs() > 40.0, "slanted: {e:?}");
    }

    #[test]
    fn slightly_open_and_tilted_rectangles_become_clean_horizontal_rects() {
        // Started ~30% down the left side and ended at/near top-left (leaving a gap on the left side).
        for stroke in [
            ink(&[[0., 32.], [0., 100.], [100., 100.], [100., 0.], [0., 0.]]),
            ink(&[[0., 30.], [0., 100.], [100., 100.], [100., 0.], [14., 0.]]),
            ink(&[[0., 28.], [0., 100.], [100., 100.], [100., 0.], [-5., 1.]]),
            // Slightly slanted top edge and slightly off-vertical sides.
            ink(&[[2., 12.], [0., 100.], [100., 99.], [98., 0.], [2., 12.]]),
        ] {
            let found = recognize_shape(&stroke).expect("rectangle recognized");
            assert_eq!(found.kind, "RECT", "got {:?}", found);
            assert_eq!(found.points.len(), 4);
            let w = (found.points[2] - found.points[0]).abs();
            let h = (found.points[3] - found.points[1]).abs();
            assert!(
                (85.0..=115.0).contains(&w) && (85.0..=115.0).contains(&h),
                "{found:?}"
            );
        }
    }

    #[test]
    fn a_long_flat_frame_around_a_line_of_handwriting_becomes_a_rect() {
        // Traced from a screen recording: a 1044 x 60 frame drawn around one line of text, wobbling by up to
        // 8 points on its long edges. The corner tolerance used to follow the long side and swallowed the short ones.
        let frame: Vec<Point> = vec![
            [42., 90.],
            [41., 146.],
            [100., 146.],
            [200., 148.],
            [300., 145.],
            [400., 142.],
            [500., 146.],
            [600., 146.],
            [700., 141.],
            [800., 142.],
            [900., 146.],
            [1000., 152.],
            [1080., 157.],
            [1082., 135.],
            [1084., 105.],
            [1084., 91.],
            [1000., 90.],
            [920., 85.],
            [800., 83.],
            [700., 78.],
            [600., 84.],
            [500., 86.],
            [400., 83.],
            [300., 81.],
            [200., 85.],
            [100., 88.],
            [44., 88.],
            [36., 88.],
        ];
        // Also at the size it has on a scaled screen or zoomed-out page.
        for k in [1.0, 0.5, 0.4] {
            let stroke = dense(
                &frame
                    .iter()
                    .map(|p| [p[0] * k, p[1] * k])
                    .collect::<Vec<_>>(),
            );
            let found = recognize_shape(&stroke).expect("flat frame recognized");
            assert_eq!(found.kind, "RECT", "{found:?}");
            let (w, h) = (
                found.points[2] - found.points[0],
                found.points[3] - found.points[1],
            );
            assert!(
                w > 980.0 * k && (45.0 * k..75.0 * k).contains(&h),
                "{found:?}"
            );
        }
        // A long thin ellipse stays an ellipse, and a long rounded outline is no rectangle.
        let ellipse: Vec<f64> = (0..=200)
            .flat_map(|i| {
                let t = i as f64 / 200.0 * std::f64::consts::TAU;
                [500.0 * t.cos(), 60.0 * t.sin(), 0.5]
            })
            .collect();
        assert_eq!(recognize_shape(&ellipse).map(|s| s.kind), Some("ELLIPSE"));
        let mut stadium: Vec<Point> = (0..=100).map(|i| [i as f64 * 10.0, 0.0]).collect();
        for (cx, from) in [(1000.0, -1.0), (0.0, 1.0)] {
            if cx == 0.0 {
                stadium.extend((0..=100).map(|i| [1000.0 - i as f64 * 10.0, 60.0]));
            }
            stadium.extend((0..=30).map(|i| {
                let t = (from + i as f64 / 15.0) * std::f64::consts::FRAC_PI_2;
                [cx + 30.0 * t.cos(), 30.0 + 30.0 * t.sin()]
            }));
        }
        let stadium: Vec<f64> = stadium.iter().flat_map(|p| [p[0], p[1], 0.5]).collect();
        assert_ne!(recognize_shape(&stadium).map(|s| s.kind), Some("RECT"));
    }

    /// Samples every 3 points along the polyline, like a pen report stream.
    fn dense(vertices: &[Point]) -> Vec<f64> {
        let mut out = Vec::new();
        for seg in vertices.windows(2) {
            let n = (distance(seg[0], seg[1]) / 3.0).ceil().max(1.0) as usize;
            for j in 0..n {
                let t = j as f64 / n as f64;
                out.extend([
                    seg[0][0] + (seg[1][0] - seg[0][0]) * t,
                    seg[0][1] + (seg[1][1] - seg[0][1]) * t,
                    0.5,
                ]);
            }
        }
        let [x, y] = *vertices.last().unwrap();
        out.extend([x, y, 0.5]);
        out
    }

    #[test]
    fn hand_drawn_triangles_become_symmetric_with_level_base_and_right_triangles_stay_right() {
        // Two imperfect upward triangles (slanted base, off-center apex).
        for verts in [
            vec![[0., 104.], [62., 0.], [110., 98.], [2., 104.]],
            vec![[10., 100.], [52., 20.], [110., 103.], [11., 100.]],
        ] {
            let found = recognize_shape(&ink(&verts)).expect("triangle recognized");
            assert_eq!(found.kind, "POLY");
            let v = pairs(&found.points);
            assert_eq!(v.len(), 3);
            // Identify the two base vertices (largest y) and apex (smallest y).
            let mut sorted = v.clone();
            sorted.sort_by(|a, b| a[1].total_cmp(&b[1]));
            let (apex, b0, b1) = (sorted[0], sorted[1], sorted[2]);
            assert!((b0[1] - b1[1]).abs() < 1e-6, "level base: {v:?}");
            let mid_x = (b0[0] + b1[0]) / 2.0;
            assert!((apex[0] - mid_x).abs() < 1e-6, "centered apex: {v:?}");
            assert!(
                (distance(apex, b0) - distance(apex, b1)).abs() < 1e-6,
                "symmetric legs: {v:?}"
            );
        }
        // Tall narrow symmetric triangle keeps its tall aspect ratio (not squashed to equilateral).
        let tall =
            recognize_shape(&ink(&[[0., 160.], [34., 0.], [60., 158.], [0., 160.]])).unwrap();
        let tv = pairs(&tall.points);
        let mut sorted = tv.clone();
        sorted.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert!((sorted[1][1] - sorted[0][1]) > 140.0, "kept tall: {tv:?}");

        // Right triangle with nearly horizontal & vertical legs snaps to exact 90°, not isosceles.
        let right = recognize_shape(&ink(&[[0., 0.], [3., 90.], [120., 88.], [0., 0.]])).unwrap();
        let rv = pairs(&right.points);
        let angles = [
            angle(rv[2], rv[0], rv[1]),
            angle(rv[0], rv[1], rv[2]),
            angle(rv[1], rv[2], rv[0]),
        ];
        assert!(
            angles.iter().any(|&a| (a - 90.0).abs() < 1e-6),
            "exact right angle: {angles:?}"
        );
    }

    #[test]
    fn open_angles_concave_and_irregular_quads_are_not_recognized() {
        // Open acute angle (sharp and slightly hand-rounded corner).
        assert!(recognize_shape(&ink(&[[80., 0.], [0., 90.], [130., 90.]])).is_none());
        assert!(recognize_shape(&ink(&[
            [80., 0.],
            [12., 76.],
            [4., 87.],
            [18., 90.],
            [130., 90.]
        ]))
        .is_none());
        // Open L, V, U shapes.
        assert!(recognize_shape(&ink(&[[0., 0.], [0., 100.], [100., 100.]])).is_none());
        assert!(recognize_shape(&ink(&[[0., 0.], [50., 100.], [100., 0.]])).is_none());
        assert!(recognize_shape(&ink(&[[0., 0.], [0., 100.], [100., 100.], [100., 0.]])).is_none());
        // Concave boomerang (closed 4-gon with reflex corner).
        assert!(recognize_shape(&ink(&[
            [0., 100.],
            [50., 0.],
            [100., 100.],
            [50., 65.],
            [0., 100.]
        ]))
        .is_none());
        // Irregular crooked closed quadrilateral (neither rect, parallelogram, nor symmetric trapezoid).
        assert!(recognize_shape(&ink(&[
            [0., 0.],
            [130., 22.],
            [82., 115.],
            [12., 52.],
            [0., 0.]
        ]))
        .is_none());
    }

    #[test]
    fn a_narrow_triangle_requires_a_drawn_third_side() {
        let (a, b, c) = ([139., -41.], [0., 0.], [139., 10.]);
        assert!(recognize_shape(&ink(&[a, b, c])).is_none());
        for end in [a, [139., -34.]] {
            let triangle = recognize_shape(&ink(&[a, b, c, end]))
                .unwrap_or_else(|| panic!("drawn triangle ending at {end:?}"));
            assert_eq!(triangle.kind, "POLY");
            assert_eq!(triangle.points.len(), 6);
        }
    }

    #[test]
    fn symmetric_trapezoid_and_diamond_are_regularized_and_ellipses_still_match() {
        // Symmetric trapezoid (horizontal top & bottom, shorter top).
        let trap = recognize_shape(&ink(&[
            [25., 0.],
            [0., 90.],
            [120., 92.],
            [92., 3.],
            [25., 0.],
        ]))
        .expect("trapezoid");
        assert_eq!(trap.kind, "POLY");
        let tv = pairs(&trap.points);
        let mut sorted = tv.clone();
        sorted.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert!((sorted[0][1] - sorted[1][1]).abs() < 1e-6, "level top");
        assert!((sorted[2][1] - sorted[3][1]).abs() < 1e-6, "level bottom");
        assert!(
            ((sorted[0][0] + sorted[1][0]) - (sorted[2][0] + sorted[3][0])).abs() < 1e-6,
            "symmetric centers"
        );

        // Axis-aligned diamond.
        let diamond = recognize_shape(&ink(&[
            [52., 0.],
            [102., 62.],
            [49., 120.],
            [0., 58.],
            [52., 0.],
        ]))
        .expect("diamond");
        assert_eq!(diamond.kind, "POLY");
        let dv = pairs(&diamond.points);
        let side0 = distance(dv[0], dv[1]);
        assert!(
            (0..4).all(|i| (distance(dv[i], dv[(i + 1) % 4]) - side0).abs() < 1e-6),
            "equal diamond sides: {dv:?}"
        );

        // Hand-drawn oval stays ELLIPSE.
        let oval: Vec<_> = (0..=80)
            .flat_map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 80.0;
                [100.0 + 42.0 * a.cos(), 100.0 + 58.0 * a.sin(), 0.5]
            })
            .collect();
        assert_eq!(recognize_shape(&oval).unwrap().kind, "ELLIPSE");
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;
    use std::f64::consts::TAU;

    /// Small deterministic generator, so a failure is reproducible.
    struct Rng(u64);
    impl Rng {
        fn unit(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.unit()
        }
    }

    /// A shape drawn by hand on a tablet and then held: wobbly outline, start and end that miss each other by up to
    /// 8 % of the outline, 60–240 reports per second and a trembling pen during the hold time.
    /// Returns the points, the report rate and the number of points before the pen rests.
    fn held(kind: &str, rng: &mut Rng) -> (Vec<f64>, f64, usize) {
        let size = rng.range(45.0, 220.0);
        let aspect = rng.range(0.6, 1.0);
        let corners: Option<Vec<Point>> = match kind {
            "RECT" => Some(vec![[0.0, 0.0], [0.0, aspect], [1.0, aspect], [1.0, 0.0]]),
            "POLY" => Some(vec![[0.5, 0.0], [0.0, aspect], [1.0, aspect]]),
            _ => None,
        };
        let close = rng.range(0.96, 1.06);
        let phase = rng.range(0.0, TAU);
        let at = |t: f64| -> Point {
            match &corners {
                Some(c) => {
                    let sides: Vec<f64> = (0..c.len())
                        .map(|i| distance(c[i], c[(i + 1) % c.len()]))
                        .collect();
                    let mut rest = t.rem_euclid(1.0) * sides.iter().sum::<f64>();
                    for (i, side) in sides.iter().enumerate() {
                        if rest <= *side {
                            let (a, b) = (c[i], c[(i + 1) % c.len()]);
                            let f = rest / side;
                            return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                        }
                        rest -= side;
                    }
                    c[0]
                }
                None => {
                    let a = phase + TAU * t;
                    [0.5 + 0.5 * a.cos(), 0.5 + 0.5 * aspect * a.sin()]
                }
            }
        };
        let hz = [60.0, 120.0, 240.0][(rng.unit() * 3.0) as usize % 3];
        let moving = (rng.range(0.5, 1.3) * hz) as usize;
        let (w1, w2) = (rng.range(0.0, TAU), rng.range(0.0, TAU));
        let wobble = rng.range(0.004, 0.018) * size;
        let mut points = Vec::new();
        for i in 0..=moving {
            let t = i as f64 / moving as f64 * close;
            let [x, y] = at(t);
            points.extend([
                x * size + wobble * (9.0 * t + w1).sin() + rng.range(-0.2, 0.2),
                y * size + wobble * (7.0 * t + w2).cos() + rng.range(-0.2, 0.2),
                0.5,
            ]);
        }
        // Holding still: the pen trembles and creeps around the place where it stopped.
        let n = points.len();
        let (cx, cy) = (points[n - 3], points[n - 2]);
        let tremble = rng.range(0.3, 3.5);
        let (mut x, mut y) = (0.0f64, 0.0f64);
        for _ in 0..(rng.range(0.6, 1.0) * hz) as usize {
            x = (x + rng.range(-1.0, 1.0)).clamp(-tremble, tremble);
            y = (y + rng.range(-1.0, 1.0)).clamp(-tremble, tremble);
            points.extend([cx + x, cy + y, 0.5]);
        }
        (points, hz, n / 3)
    }

    /// The whole way like in the editor: the wait starts with the last real movement, the shape appears while the pen
    /// still trembles. Nearly every attempt has to work, otherwise the feature feels broken.
    #[test]
    fn held_closed_shapes_are_recognized_despite_a_trembling_pen() {
        const RUNS: usize = 600;
        for kind in ["ELLIPSE", "RECT", "POLY"] {
            for math in [None, Some(crate::shape_hold::MathRules::default())] {
                let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
                let (mut right, mut early, mut tried) = (0usize, 0usize, 0usize);
                while tried < RUNS {
                    let (points, hz, rests) = held(kind, &mut rng);
                    let size = |axis: usize| {
                        let values = || points.iter().skip(axis).step_by(3).copied();
                        values().fold(f64::MIN, f64::max) - values().fold(f64::MAX, f64::min)
                    };
                    // Math mode leaves everything as large as handwriting alone.
                    if math.is_some() && size(0).min(size(1)) < 60.0 {
                        continue;
                    }
                    tried += 1;
                    let mut hold = crate::shape_hold::ShapeHold::default();
                    hold.set_math(math);
                    for (i, p) in points.as_chunks::<3>().0.iter().enumerate() {
                        let now = (i as f64 * 1000.0 / hz) as u64;
                        hold.moved(now, p[0], p[1]);
                        if let Some(found) = hold.tick(now, &points[..(i + 1) * 3]) {
                            early += usize::from(i < rests);
                            right += usize::from(found.shapes()[0].kind == kind);
                            break;
                        }
                    }
                }
                assert!(
                    right * 100 >= RUNS * 97 && early == 0,
                    "{kind}, math {}: {right} of {RUNS}, {early} while drawing",
                    math.is_some()
                );
            }
        }
    }
}
