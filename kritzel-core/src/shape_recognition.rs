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

pub fn recognize_shape(input: &[f64]) -> Option<RecognizedShape> {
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
        if len >= 1.3 * gap
            || points
                .iter()
                .any(|&p| deviation(p, first, last) >= (0.10 * gap).max(1.2))
        {
            // Not straight: a calm bend becomes a clean smooth curve.
            return crate::curve_shapes::recognize_smooth_curve(&points);
        }
        let [dx, dy] = [(last[0] - first[0]).abs(), (last[1] - first[1]).abs()];
        let mut end = last;
        if dy < 0.09 * dx {
            end[1] = first[1];
        } else if dx < 0.09 * dy {
            end[0] = first[0];
        }
        return Some(shape("LINE", [first, end]));
    }

    if len < 30.0 || diag < 18.0 {
        return None;
    }
    let xy: Vec<_> = points.iter().flatten().copied().collect();
    for factor in [0.07, 0.09, 0.11] {
        let Some(vertices) = polygon(&points, &xy, factor * extent) else {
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
        if error / points.len() as f64 > 0.03 * extent {
            continue;
        }
        let corners = [min, [max[0], min[1]], max, [min[0], max[1]]];
        if vertices.len() == 4
            && vertices
                .iter()
                .all(|&v| corners.iter().any(|&c| distance(v, c) < 0.14 * diag))
        {
            return Some(shape("RECT", [min, max]));
        }
        return Some(shape("POLY", vertices));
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

fn angle(a: Point, b: Point, c: Point) -> f64 {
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

fn polygon(points: &[Point], xy: &[f64], epsilon: f64) -> Option<Vec<Point>> {
    let mut indices = simplify_indices(xy, epsilon).ok()?;
    indices.pop();
    let mut v: Vec<_> = indices.into_iter().map(|i| points[i]).collect();
    while v.len() >= 4 && angle(v[v.len() - 1], v[0], v[1]) > 150.0 {
        v.remove(0);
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

pub fn recognize_polyline(input: &[f64]) -> Option<Vec<RecognizedShape>> {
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
            !(30.0..=(std::f64::consts::PI - 0.45).to_degrees()).contains(&angle(p[0], p[1], p[2]))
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
    Some(v.windows(2).map(|p| shape("LINE", [p[0], p[1]])).collect())
}
