//! Geometry in page points: frames, lasso, tapping. Taken from `lasso.ts` and `shapePoints` in `render.ts` (web v79).

use crate::model::{Element, Shape};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

impl Bounds {
    pub fn is_valid(&self) -> bool {
        [self.l, self.t, self.r, self.b]
            .iter()
            .all(|v| v.is_finite())
            && self.l <= self.r
            && self.t <= self.b
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.l && x <= self.r && y >= self.t && y <= self.b
    }
    pub fn center(&self) -> (f64, f64) {
        (self.l / 2.0 + self.r / 2.0, self.t / 2.0 + self.b / 2.0)
    }
    pub fn expanded(self, pad: f64) -> Self {
        Self {
            l: self.l - pad,
            t: self.t - pad,
            r: self.r + pad,
            b: self.b + pad,
        }
    }
    pub fn union(self, o: Bounds) -> Bounds {
        Bounds {
            l: self.l.min(o.l),
            t: self.t.min(o.t),
            r: self.r.max(o.r),
            b: self.b.max(o.b),
        }
    }
    pub fn intersects(&self, o: &Bounds) -> bool {
        self.l <= o.r && o.l <= self.r && self.t <= o.b && o.t <= self.b
    }
}

pub(crate) fn primary_shape_axis(shape: &Shape) -> [f64; 2] {
    if matches!(shape.k.as_str(), "RECT" | "DIAMOND" | "STAR") {
        return [1.0, 0.0];
    }
    let mut ends = shape.p.first_chunk::<4>().copied();
    // Curves: the chord from the first to the last point.
    if crate::curve_shapes::is_curve(&shape.k) {
        if let (Some(ends), [.., x, y]) = (&mut ends, shape.p.as_slice()) {
            (ends[2], ends[3]) = (*x, *y);
        }
    }
    if let Some([x0, y0, x1, y1]) = ends {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let length = dx.hypot(dy);
        if length.is_finite() && length > 0.0 {
            return [dx / length, dy / length];
        }
    }
    [1.0, 0.0]
}

/// Axis of the frame handles of a shape. Like [`primary_shape_axis`], except for an ellipse that is a circle or lies
/// almost level: its frame stays horizontal. Recognized circles carry an arbitrary turn from the fit, which put the
/// handles at odd places around the circle and made resizing look tilted.
pub(crate) fn frame_axis(shape: &Shape) -> [f64; 2] {
    if let ("ELLIPSE", [cx, cy, ux, uy, ..]) = (shape.k.as_str(), shape.p.as_slice()) {
        let (u, lu) = ([ux - cx, uy - cy], (ux - cx).hypot(uy - cy));
        // Within 10 degrees of horizontal or vertical.
        let level = lu > 0.0 && u[0].abs().min(u[1].abs()) < 0.1736 * lu;
        if circle_radius(shape).is_some() || level {
            return [1.0, 0.0];
        }
    }
    primary_shape_axis(shape)
}

/// Radius of an ellipse whose two radius vectors are equally long and square to each other.
pub(crate) fn circle_radius(shape: &Shape) -> Option<f64> {
    let ("ELLIPSE", [cx, cy, ux, uy, vx, vy, ..]) = (shape.k.as_str(), shape.p.as_slice()) else {
        return None;
    };
    let (u, v) = ([ux - cx, uy - cy], [vx - cx, vy - cy]);
    let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
    let square = (u[0] * v[0] + u[1] * v[1]).abs() < 0.05 * lu * lv;
    (lu > 0.0 && lv > 0.0 && square && (lu - lv).abs() < 0.02 * lu.max(lv)).then_some(lu)
}

/// Extra field of an arrow: length of the head's sides in page points, set by dragging a tip of the head.
pub const HEAD: &str = "head";

/// The chosen head length of an arrow, `None` for the automatic size.
pub fn stored_head(s: &Shape) -> Option<f64> {
    s.extra
        .get(HEAD)
        .and_then(serde_json::Value::as_f64)
        .filter(|h| h.is_finite() && *h > 0.0)
}

fn head_length(width: f64, shaft: f64, chosen: Option<f64>) -> f64 {
    match chosen {
        Some(length) => length.min(shaft * 0.9),
        // Slimmer than before (user feedback 2026-11-30: the heads looked oversized), like common drawing apps.
        None => (width * 3.5).max(7.0).min(shaft * 0.35),
    }
}

/// Barb, tip, barb of an arrow head pointing in the unit direction `(dx, dy)`.
fn head_path([x, y]: [f64; 2], [dx, dy]: [f64; 2], head: f64) -> Vec<[f64; 2]> {
    let (side, back) = (26.0 * PI / 180.0).sin_cos();
    let (cx, cy) = (x - dx * head * back, y - dy * head * back);
    let (sx, sy) = (-dy * head * side, dx * head * side);
    vec![[cx + sx, cy + sy], [x, y], [cx - sx, cy - sy]]
}

/// Curved shaft (the control points) and a head along its last part.
fn curve_arrow_paths(
    k: &str,
    p: &[f64],
    width: f64,
    chosen: Option<f64>,
) -> Option<Vec<Vec<[f64; 2]>>> {
    if k != "CURVE_ARROW" || p.len() < 4 || !p.len().is_multiple_of(2) {
        return None;
    }
    let shaft = p.as_chunks::<2>().0.to_vec();
    let length: f64 = shaft
        .windows(2)
        .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
        .sum();
    let tip = *shaft.last()?;
    let head = head_length(width, length, chosen);
    // Aim from a point most of a head length back, so the head sits symmetrically on the bend.
    let from = shaft
        .iter()
        .rev()
        .find(|q| (q[0] - tip[0]).hypot(q[1] - tip[1]) >= head * 0.7)
        .or_else(|| shaft.first())
        .copied()?;
    let reach = (tip[0] - from[0]).hypot(tip[1] - from[1]);
    let barbs = (length >= 2.0 && reach > 0.0).then(|| {
        let direction = [(tip[0] - from[0]) / reach, (tip[1] - from[1]) / reach];
        head_path(tip, direction, head)
    });
    Some(std::iter::once(shaft).chain(barbs).collect())
}

/// Shaft and separate, symmetric heads. Each barb is drawn once.
pub fn arrow_paths(k: &str, p: &[f64], width: f64) -> Option<Vec<Vec<[f64; 2]>>> {
    sized_arrow_paths(k, p, width, None)
}

fn sized_arrow_paths(
    k: &str,
    p: &[f64],
    width: f64,
    chosen: Option<f64>,
) -> Option<Vec<Vec<[f64; 2]>>> {
    if !matches!(k, "ARROW" | "DOUBLE_ARROW") {
        return None;
    }
    let [x1, y1, x2, y2, ..] = *p else {
        return None;
    };
    let len = (x2 - x1).hypot(y2 - y1);
    let mut paths = vec![vec![[x1, y1], [x2, y2]]];
    if len >= 2.0 {
        let (ux, uy) = ((x2 - x1) / len, (y2 - y1) / len);
        let head = head_length(width, len, chosen);
        let head_path = |x: f64, y: f64, dx: f64, dy: f64| head_path([x, y], [dx, dy], head);
        paths.push(head_path(x2, y2, ux, uy));
        if k == "DOUBLE_ARROW" {
            paths.push(head_path(x1, y1, -ux, -uy));
        }
    }
    Some(paths)
}

/// Math shapes in the shapes menu, see [`crate::math_shapes`] (frame from three points, typeset rendering).
pub const MATH_KINDS: [(&str, &str); 12] = crate::math_shapes::MENU;

/// Quick note-taking symbols in the shapes menu (check, cross, bullet, important, question, arrow bullet).
pub const SYMBOL_KINDS: [(&str, &str); 6] = crate::math_shapes::SYMBOLS;

/// Math shape (menu or a single bracket)?
pub fn is_math_shape(k: &str) -> bool {
    crate::math_shapes::is_math(k)
}

/// Center lines of a math shape in page coordinates. `p` = top left, top right, bottom left.
pub fn math_paths(k: &str, p: &[f64]) -> Option<Vec<Vec<[f64; 2]>>> {
    crate::math_shapes::glyph(k, p, 2.0).map(|g| g.lines)
}

/// Filled convex polygons of a math shape (typeset rendering); `width` is the shape's stroke width.
pub fn math_fill(k: &str, p: &[f64], width: f64) -> Option<Vec<Vec<[f64; 2]>>> {
    crate::math_shapes::glyph(k, p, width).map(|g| g.polygons())
}

/// Separate paths of a shape that is not drawn as one polyline (arrows, math shapes).
pub fn shape_paths(k: &str, p: &[f64], width: f64) -> Option<Vec<Vec<[f64; 2]>>> {
    arrow_paths(k, p, width)
        .or_else(|| curve_arrow_paths(k, p, width, None))
        .or_else(|| math_paths(k, p))
}

/// Like [`shape_paths`] for a stored shape, respecting its head size.
pub fn paths_of(s: &Shape) -> Option<Vec<Vec<[f64; 2]>>> {
    let chosen = stored_head(s);
    sized_arrow_paths(&s.k, &s.p, s.w, chosen)
        .or_else(|| curve_arrow_paths(&s.k, &s.p, s.w, chosen))
        .or_else(|| math_paths(&s.k, &s.p))
        .or_else(|| crate::angle_shape::paths(s))
        .or_else(|| crate::signal::paths(s))
}

/// Key under which a shape stores the stretches of its outline the pixel eraser has taken away.
pub const CUT_KEY: &str = "cut";

/// The outline of a shape as drawn: the paths of [`paths_of`], or the closed outline as one polyline.
pub fn base_paths(s: &Shape) -> Vec<Vec<[f64; 2]>> {
    paths_of(s).unwrap_or_else(|| {
        vec![shape_outline(s)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| [p[0], p[1]])
            .collect()]
    })
}

/// Whether a closed polygon contains a point (even-odd rule).
pub fn polygon_contains(polygon: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    let mut within = false;
    let mut last = polygon.last().copied().unwrap_or_default();
    for &[bx, by] in polygon {
        let [ax, ay] = last;
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            within = !within;
        }
        last = [bx, by];
    }
    within
}

/// Stretches of the outline taken away by the pixel eraser, as fractions (0..1) of the outline length, sorted and
/// disjoint. Fractions follow the shape when it is moved, turned or resized (like the deleted junction marks).
pub fn cuts_of(s: &Shape) -> Vec<(f64, f64)> {
    let Some(list) = s.extra.get(CUT_KEY).and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            let pair = v.as_array()?;
            Some((pair.first()?.as_f64()?, pair.get(1)?.as_f64()?))
        })
        .filter(|(a, b)| a < b)
        .collect()
}

/// The paths of a shape with the erased stretches left out; `None` when nothing was erased (the common case: one
/// lookup, nothing else).
pub fn visible_paths(s: &Shape) -> Option<Vec<Vec<[f64; 2]>>> {
    if !s.extra.contains_key(CUT_KEY) {
        return None;
    }
    let cuts = cuts_of(s);
    (!cuts.is_empty()).then(|| cut_paths(&base_paths(s), &cuts))
}

fn paths_length(paths: &[Vec<[f64; 2]>]) -> f64 {
    paths
        .iter()
        .flat_map(|p| p.windows(2))
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Keeps the parts of `paths` outside the `cuts` (fractions of the total length). A closed outline whose seam is not
/// cut stays joined across the seam.
pub fn cut_paths(paths: &[Vec<[f64; 2]>], cuts: &[(f64, f64)]) -> Vec<Vec<[f64; 2]>> {
    let total = paths_length(paths);
    if total <= 0.0 {
        return paths.to_vec();
    }
    let cut_at = |d: f64| cuts.iter().any(|&(a, b)| d > a * total && d < b * total);
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut walked = 0.0;
    for path in paths {
        let mut current: Vec<[f64; 2]> = Vec::new();
        for (i, p) in path.iter().enumerate() {
            if i == 0 {
                if !cut_at(walked) {
                    current.push(*p);
                }
                continue;
            }
            let q = path[i - 1];
            let len = (p[0] - q[0]).hypot(p[1] - q[1]);
            let (start, end) = (walked, walked + len);
            // Points on this segment where the visibility changes.
            let mut edges: Vec<f64> = cuts
                .iter()
                .flat_map(|&(a, b)| [a * total, b * total])
                .filter(|d| *d > start && *d < end)
                .collect();
            edges.sort_by(f64::total_cmp);
            let at = |d: f64| {
                let t = if len > 0.0 { (d - start) / len } else { 0.0 };
                [q[0] + (p[0] - q[0]) * t, q[1] + (p[1] - q[1]) * t]
            };
            let mut from = start;
            for edge in edges.into_iter().chain([end]) {
                let visible = !cut_at((from + edge) / 2.0);
                if visible {
                    if current.is_empty() {
                        current.push(at(from));
                    }
                    current.push(at(edge));
                } else {
                    if current.len() > 1 {
                        out.push(std::mem::take(&mut current));
                    }
                    current.clear();
                }
                from = edge;
            }
            walked = end;
        }
        if current.len() > 1 {
            out.push(current);
        }
    }
    // Closed outline: join the last piece to the first across the seam.
    if paths.len() == 1 && out.len() > 1 {
        let path = &paths[0];
        let closed = path
            .first()
            .zip(path.last())
            .is_some_and(|(a, b)| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
        let seam_open = !cut_at(1e-9) && !cut_at(total - 1e-9);
        if closed && seam_open {
            let last = out.pop().unwrap_or_default();
            let first = std::mem::take(&mut out[0]);
            out[0] = last.into_iter().chain(first.into_iter().skip(1)).collect();
        }
    }
    out
}

/// Fractions of the outline length of `paths` that lie within `reach` of (x, y).
pub fn cuts_near(paths: &[Vec<[f64; 2]>], x: f64, y: f64, reach: f64) -> Vec<(f64, f64)> {
    let total = paths_length(paths);
    let mut out = Vec::new();
    if total <= 0.0 {
        return out;
    }
    let mut walked = 0.0;
    for w in paths.iter().flat_map(|p| p.windows(2)) {
        let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if let Some((t0, t1)) =
            circle_segment_interval(w[0], w[1], [x, y], reach).filter(|(a, b)| a < b)
        {
            out.push(((walked + t0 * len) / total, (walked + t1 * len) / total));
        }
        walked += len;
    }
    out
}

/// The portion of a nonzero segment inside a circle, in segment coordinates (0..=1).
pub(crate) fn circle_segment_interval(
    from: [f64; 2],
    to: [f64; 2],
    center: [f64; 2],
    radius: f64,
) -> Option<(f64, f64)> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let (fx, fy) = (from[0] - center[0], from[1] - center[1]);
    let a = dx * dx + dy * dy;
    let half_b = fx * dx + fy * dy;
    let c = fx * fx + fy * fy - radius * radius;
    let discriminant = half_b * half_b - a * c;
    if a == 0.0 || discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    let start = ((-half_b - root) / a).max(0.0);
    let end = ((-half_b + root) / a).min(1.0);
    (start <= end).then_some((start, end))
}

/// Adds `new` to the sorted, disjoint `cuts`; returns whether anything was uncovered that was visible before.
pub fn merge_cuts(cuts: &mut Vec<(f64, f64)>, new: &[(f64, f64)]) -> bool {
    // Hairline gaps between neighbouring pieces count as covered.
    const EPS: f64 = 1e-6;
    let covered = |cuts: &[(f64, f64)], a: f64, b: f64| {
        cuts.iter().any(|&(c, d)| c <= a + EPS && d >= b - EPS)
    };
    let mut changed = false;
    for &(a, b) in new {
        if b - a <= EPS || covered(cuts, a, b) {
            continue;
        }
        changed = true;
        cuts.push((a, b));
        cuts.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(cuts.len());
        for &(c, d) in cuts.iter() {
            match merged.last_mut() {
                Some(last) if c <= last.1 + EPS => last.1 = last.1.max(d),
                _ => merged.push((c, d)),
            }
        }
        *cuts = merged;
    }
    changed
}

/// The legacy continuous outline of a straight arrow (x/y pairs), used for hit testing and erasing.
fn continuous_arrow(paths: Vec<Vec<[f64; 2]>>) -> Vec<f64> {
    let mut points = Vec::new();
    if let Some(head) = paths.get(2) {
        points.extend([head[0], head[1], head[2], head[1]]);
    }
    if let Some(shaft) = paths.first() {
        points.extend_from_slice(shaft);
    }
    if let Some(head) = paths.get(1) {
        points.extend([head[0], head[1], head[2]]);
    }
    points.into_iter().flatten().collect()
}

/// Outline of a shape as x, y, pressure (triples).
pub fn shape_points(k: &str, c: &[f64], width: f64) -> Vec<f64> {
    shape_points_at_scale(k, c, width, 1.0)
}

fn shape_points_at_scale(k: &str, c: &[f64], width: f64, scale: f64) -> Vec<f64> {
    let at = |i: usize| c.get(i).copied().unwrap_or(0.0);
    let closed = |mut a: Vec<f64>| {
        if a.len() >= 2 {
            a.push(a[0]);
            a.push(a[1]);
        }
        a
    };
    let (l, r) = (at(0).min(at(2)), at(0).max(at(2)));
    let (t, b) = (at(1).min(at(3)), at(1).max(at(3)));
    let xy: Vec<f64> = match k {
        "LINE" => c.to_vec(),
        // One continuous polyline for tapping, frame and erasing: shaft, then the head.
        "CURVE_ARROW" => curve_arrow_paths(k, c, width, None)
            .map(|paths| paths.into_iter().flatten().flatten().collect())
            .unwrap_or_default(),
        "POLY" => closed(c.to_vec()),
        "RECT" => closed(vec![at(0), at(1), at(2), at(1), at(2), at(3), at(0), at(3)]),
        "DIAMOND" => {
            let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
            closed(vec![cx, t, r, cy, cx, b, l, cy])
        }
        "STAR" => {
            let (cx, cy, rx, ry) = ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0);
            let mut o = Vec::with_capacity(22);
            for i in 0..10 {
                let a = -PI / 2.0 + i as f64 * PI / 5.0;
                let rad = if i % 2 == 0 { 1.0 } else { 0.42 };
                o.push(cx + rx * rad * a.cos());
                o.push(cy + ry * rad * a.sin());
            }
            closed(o)
        }
        "ELLIPSE" => {
            let (ux, uy, vx, vy) = (at(2) - at(0), at(3) - at(1), at(4) - at(0), at(5) - at(1));
            let radius = ux.hypot(uy) + vx.hypot(vy);
            let steps = ((2.0 * PI * (radius * scale / 2.0).sqrt()).ceil() as usize)
                .clamp(96, 4096)
                .next_multiple_of(4);
            (0..=steps)
                .flat_map(|i| {
                    let a = 2.0 * PI * i as f64 / steps as f64;
                    let (sn, cs) = a.sin_cos();
                    [at(0) + ux * cs + vx * sn, at(1) + uy * cs + vy * sn]
                })
                .collect()
        }
        "ARROW" | "DOUBLE_ARROW" => arrow_paths(k, c, width)
            .map(continuous_arrow)
            .unwrap_or_default(),
        // For tapping and the frame, one continuous polyline; drawing goes through `shape_paths`.
        // Center lines and fill corners: frame and tapping cover the whole typeset symbol.
        k if is_math_shape(k) => crate::math_shapes::glyph(k, c, width)
            .map(|g| {
                let fill = if g.contours.is_empty() {
                    g.polygons()
                } else {
                    // Closed outlines cover the bounds without triangulating for hit testing.
                    g.contours
                };
                g.lines
                    .into_iter()
                    .chain(fill)
                    .flatten()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default(),
        _ => c.to_vec(),
    };
    let mut out = Vec::with_capacity(xy.len() / 2 * 3);
    for p in xy.as_chunks::<2>().0 {
        out.extend_from_slice(&[p[0], p[1], 0.5]);
    }
    out
}

pub fn shape_outline(shape: &Shape) -> Vec<f64> {
    shape_outline_at_scale(shape, 1.0)
}

/// Sample smooth shapes at the required output scale (pixels per page point); storage is unchanged.
pub fn shape_outline_at_scale(shape: &Shape, scale: f64) -> Vec<f64> {
    if let Some(sine) = crate::shapes::smooth_sine(shape, scale) {
        return sine
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[x, y]| [x, y, 0.5])
            .collect();
    }
    if stored_head(shape).is_some() {
        if let Some(paths) = paths_of(shape) {
            let xy = if shape.k == "CURVE_ARROW" {
                paths.into_iter().flatten().flatten().collect()
            } else {
                continuous_arrow(paths)
            };
            return xy
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], 0.5])
                .collect();
        }
    }
    let sharp = shape_points_at_scale(&shape.k, &shape.p, shape.w, scale);
    if !shape
        .extra
        .get("roundCorners")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(shape.k == "RECT")
        || !matches!(shape.k.as_str(), "RECT" | "POLY")
        || sharp.len() != 15
    {
        return sharp;
    }
    let points = &sharp.as_chunks::<3>().0[..4];
    let mut output = Vec::with_capacity(4 * 7 * 3 + 3);
    for (index, corner) in points.iter().enumerate() {
        let prev = points[(index + 3) % 4];
        let next = points[(index + 1) % 4];
        let toward = |p: [f64; 3]| [p[0] - corner[0], p[1] - corner[1]];
        let [ax, ay] = toward(prev);
        let [bx, by] = toward(next);
        let (a, b) = (ax.hypot(ay), bx.hypot(by));
        let cut = (a.min(b) * 0.025).min(4.0);
        if !cut.is_finite() || cut <= f64::EPSILON {
            return sharp;
        }
        // Quadratic arc with tangents along the original edges.
        let steps = ((cut * scale).sqrt().ceil() as usize).clamp(6, 128);
        for step in 0..=steps {
            let t = step as f64 / steps as f64;
            let p = (1.0 - t).powi(2) * cut / a;
            let q = t.powi(2) * cut / b;
            output.extend([
                corner[0] + p * ax + q * bx,
                corner[1] + p * ay + q * by,
                0.5,
            ]);
        }
    }
    output.extend_from_within(..3);
    output
}

/// Points (x, y, pressure) and stroke width of a stroke or a shape.
fn ink(e: &Element) -> Option<(std::borrow::Cow<'_, [f64]>, f64)> {
    match e {
        Element::Stroke(s) => Some((std::borrow::Cow::Borrowed(&s.p[..]), s.w)),
        Element::Shape(s) => Some((std::borrow::Cow::Owned(shape_outline(s)), s.w)),
        _ => None,
    }
}

/// Frame of an element (incl. half the stroke width). `None` for comments and unknown elements.
pub fn element_bounds(e: &Element) -> Option<Bounds> {
    if let Some((p, w)) = ink(e) {
        let mut bx: Option<Bounds> = None;
        for q in p.as_chunks::<3>().0 {
            let pt = Bounds {
                l: q[0],
                t: q[1],
                r: q[0],
                b: q[1],
            };
            bx = Some(bx.map_or(pt, |b| b.union(pt)));
        }
        let h = w / 2.0;
        return bx.map(|b| Bounds {
            l: b.l - h,
            t: b.t - h,
            r: b.r + h,
            b: b.b + h,
        });
    }
    match e {
        // Rules for text boxes (unformatted as before, formatted after the layout) are in `text::geometry`.
        Element::Text(x) => Some(crate::text::geometry::bounds(x)),
        Element::Image(i) if i.rotation() != 0.0 => i
            .corners()
            .into_iter()
            .map(|(x, y)| Bounds {
                l: x,
                t: y,
                r: x,
                b: y,
            })
            .reduce(Bounds::union),
        Element::Image(i) => Some(Bounds {
            l: i.x,
            t: i.y,
            r: i.x + i.w,
            b: i.y + i.h,
        }),
        Element::Diagram(g) => Some(Bounds {
            l: g.x,
            t: g.y,
            r: g.x + g.w,
            b: g.y + g.h,
        }),
        _ => None,
    }
}

pub fn union_bounds<'a>(els: impl IntoIterator<Item = &'a Element>) -> Option<Bounds> {
    els.into_iter()
        .filter_map(element_bounds)
        .reduce(Bounds::union)
}

/// Selectable with lasso and tapping.
pub fn selectable(e: &Element) -> bool {
    !e.locked()
        && matches!(
            e,
            Element::Stroke(_)
                | Element::Shape(_)
                | Element::Text(_)
                | Element::Image(_)
                | Element::Diagram(_)
        )
}

/// Point in polygon (`poly` = x, y, x, y, …), even-odd rule.
pub fn in_poly(x: f64, y: f64, poly: &[f64]) -> bool {
    let n = poly.len() / 2;
    if n == 0 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi, xj, yj) = (poly[2 * i], poly[2 * i + 1], poly[2 * j], poly[2 * j + 1]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// IDs of the elements in the lasso: strokes/shapes if at least half of the points are inside; otherwise the frame
/// center.
pub fn pick_by_lasso<'a>(els: &'a [Element], poly: &[f64]) -> Vec<&'a str> {
    let mut out = Vec::new();
    for e in els.iter().filter(|e| selectable(e)) {
        let Some(id) = e.id() else { continue };
        if let Some((p, _)) = ink(e) {
            let (mut n, mut k) = (0usize, 0usize);
            for q in p.as_chunks::<3>().0 {
                k += 1;
                if in_poly(q[0], q[1], poly) {
                    n += 1;
                }
            }
            if k > 0 && n * 2 >= k {
                out.push(id);
            }
        } else if let Some(b) = element_bounds(e) {
            if in_poly((b.l + b.r) / 2.0, (b.t + b.b) / 2.0, poly) {
                out.push(id);
            }
        }
    }
    out
}

pub fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// Topmost element under the point (tapping), `tol` = tolerance in page points.
pub fn pick_at(els: &[Element], x: f64, y: f64, tol: f64) -> Option<&str> {
    for e in els.iter().rev().filter(|e| selectable(e)) {
        if let Some((p, w)) = ink(e) {
            let r = tol + w / 2.0;
            if p.len() <= 3 {
                if p.len() >= 2 && (p[0] - x).hypot(p[1] - y) <= r {
                    return e.id();
                }
                continue;
            }
            if p.windows(6)
                .step_by(3)
                .any(|s| seg_dist(x, y, s[0], s[1], s[3], s[4]) <= r)
            {
                return e.id();
            }
        } else if let Some(b) = element_bounds(e) {
            if x >= b.l - tol && x <= b.r + tol && y >= b.t - tol && y <= b.b + tol {
                return e.id();
            }
        }
    }
    None
}

fn rnd(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// New element, mapped with `f` (points) and scale `s` (widths, font), like `mapEl` in `lasso.ts`.
/// `rotates`: rectangle, diamond and star become a polygon because their corners consist of only two points.
/// Whether the mapping `f` turns the plane over (a mirror) near (x, y).
fn flips(f: &impl Fn(f64, f64) -> (f64, f64), x: f64, y: f64) -> bool {
    let o = f(x, y);
    let a = f(x + 1.0, y);
    let b = f(x, y + 1.0);
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0) < 0.0
}

pub fn map_element(
    e: &Element,
    f: impl Fn(f64, f64) -> (f64, f64),
    s: f64,
    rotates: bool,
) -> Element {
    let map_w = |w: f64| rnd(w * s * 100.0) / 100.0;
    let mut out = e.clone();
    match &mut out {
        Element::Stroke(st) => {
            let mut p = Vec::with_capacity(st.p.len());
            for q in st.p.as_chunks::<3>().0 {
                let (x, y) = f(q[0], q[1]);
                p.extend_from_slice(&[rnd(x), rnd(y), q[2]]);
            }
            st.p = p;
            st.w = map_w(st.w);
        }
        Element::Shape(sh) => {
            if rotates && ["RECT", "DIAMOND", "STAR"].contains(&sh.k.as_str()) {
                let q = shape_points(&sh.k, &sh.p, sh.w);
                let mut xy = Vec::new();
                let mut i = 0;
                while i + 1 < q.len().saturating_sub(3) {
                    xy.extend_from_slice(&[q[i], q[i + 1]]);
                    i += 3;
                }
                sh.p = xy;
                if sh.k == "RECT" {
                    sh.extra
                        .entry("roundCorners".to_owned())
                        .or_insert(true.into());
                }
                sh.k = "POLY".into();
            }
            let mut p = Vec::with_capacity(sh.p.len());
            for q in sh.p.as_chunks::<2>().0 {
                let (x, y) = f(q[0], q[1]);
                p.extend_from_slice(&[rnd(x), rnd(y)]);
            }
            // A mirrored angle keeps its value: its legs swap, so the turn from the first to the second stays the
            // same and the mark stays inside (`angle_shape`).
            if sh.k == crate::angle_shape::KIND && p.len() == 6 && flips(&f, sh.p[2], sh.p[3]) {
                let first = [p[0], p[1]];
                p.copy_within(4..6, 0);
                p[4..6].copy_from_slice(&first);
            }
            sh.p = p;
            sh.w = map_w(sh.w);
            crate::signal::map_shade_base(sh, &f);
        }
        Element::Text(t) => {
            let (x, y) = f(t.x, t.y);
            (t.x, t.y, t.size) = (rnd(x), rnd(y), rnd(t.size * s));
            crate::text::geometry::scale_extras(t, s);
        }
        Element::Image(i) => {
            let (x, y) = f(i.x, i.y);
            (i.x, i.y, i.w, i.h) = (rnd(x), rnd(y), rnd(i.w * s), rnd(i.h * s));
        }
        Element::Diagram(g) => {
            let (x, y) = f(g.x, g.y);
            (g.x, g.y, g.w, g.h) = (rnd(x), rnd(y), rnd(g.w * s), rnd(g.h * s));
        }
        _ => {}
    }
    out
}

/// Rotation around (cx, cy) by `deg` degrees, like `rotTf` in `lasso.ts`.
pub fn rotation(cx: f64, cy: f64, deg: f64) -> impl Fn(f64, f64) -> (f64, f64) {
    let (s, c) = (deg * PI / 180.0).sin_cos();
    move |x, y| {
        (
            cx + (x - cx) * c - (y - cy) * s,
            cy + (x - cx) * s + (y - cy) * c,
        )
    }
}
