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
    if let [x0, y0, x1, y1, ..] = shape.p.as_slice() {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let length = dx.hypot(dy);
        if length.is_finite() && length > 0.0 {
            return [dx / length, dy / length];
        }
    }
    [1.0, 0.0]
}

/// Shaft and separate, symmetric heads. Each barb is drawn once.
pub fn arrow_paths(k: &str, p: &[f64], width: f64) -> Option<Vec<Vec<[f64; 2]>>> {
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
        let head = (width * 5.0).max(14.0).min(len * 0.45);
        let (side, back) = (26.0 * PI / 180.0).sin_cos();
        let head_path = |x: f64, y: f64, dx: f64, dy: f64| {
            let (cx, cy) = (x - dx * head * back, y - dy * head * back);
            let (sx, sy) = (-dy * head * side, dx * head * side);
            vec![[cx + sx, cy + sy], [x, y], [cx - sx, cy - sy]]
        };
        paths.push(head_path(x2, y2, ux, uy));
        if k == "DOUBLE_ARROW" {
            paths.push(head_path(x1, y1, -ux, -uy));
        }
    }
    Some(paths)
}

/// Math shapes in the shapes menu, see [`crate::math_shapes`] (frame from three points, typeset rendering).
pub const MATH_KINDS: [(&str, &str); 9] = crate::math_shapes::MENU;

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
    arrow_paths(k, p, width).or_else(|| math_paths(k, p))
}

/// Outline of a shape as x, y, pressure (triples).
pub fn shape_points(k: &str, c: &[f64], width: f64) -> Vec<f64> {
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
            (0..=96)
                .flat_map(|i| {
                    let a = 2.0 * PI * i as f64 / 96.0;
                    let (sn, cs) = a.sin_cos();
                    [at(0) + ux * cs + vx * sn, at(1) + uy * cs + vy * sn]
                })
                .collect()
        }
        "ARROW" | "DOUBLE_ARROW" => {
            let mut points = Vec::new();
            if let Some(paths) = arrow_paths(k, c, width) {
                // The legacy continuous outline is used for hit testing and erasing.
                if let Some(head) = paths.get(2) {
                    points.extend([head[0], head[1], head[2], head[1]]);
                }
                points.extend_from_slice(&paths[0]);
                if let Some(head) = paths.get(1) {
                    points.extend([head[0], head[1], head[2]]);
                }
            }
            points.into_iter().flatten().collect()
        }
        // For tapping and the frame, one continuous polyline; drawing goes through `shape_paths`.
        // Center lines and fill corners: frame and tapping cover the whole typeset symbol.
        k if is_math_shape(k) => crate::math_shapes::glyph(k, c, width)
            .map(|g| {
                let fill = g.polygons();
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
    let sharp = shape_points(&shape.k, &shape.p, shape.w);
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
        for step in 0..=6 {
            let t = step as f64 / 6.0;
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
            sh.p = p;
            sh.w = map_w(sh.w);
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
