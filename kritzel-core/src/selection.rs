//! Legacy Android rules for lasso, tapping and selection commands. Outlines are computed once per page state.
use crate::{
    geom::{self, Bounds},
    model::{Element, Shape},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionOptions {
    pub comments_visible: bool,
    pub stroke_tolerance: f64,
    pub shape_tolerance: f64,
    pub text_tolerance: f64,
    /// How much of an element must lie inside the lasso (setting `lassoMode`).
    #[serde(default)]
    pub lasso: LassoMode,
    /// Small shapes (both sides below this) can be hit anywhere within a box of this size around their center, so
    /// tiny components are still easy to grab. 0 = off. Page units: pass the wanted screen size divided by the zoom.
    #[serde(default)]
    pub min_target: f64,
}

/// Lasso: enclose fully, at least half (default, like the legacy Android app) or just touch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LassoMode {
    /// Everything must be inside: every stroke point, all corners of the frame.
    Whole,
    /// Strokes and shapes with at least half of their points, otherwise the frame center.
    #[default]
    Half,
    /// A touched part is enough: one point inside, a crossed line or an overlapped frame.
    Partly,
}

impl LassoMode {
    pub const ALL: [LassoMode; 3] = [LassoMode::Whole, LassoMode::Half, LassoMode::Partly];

    /// Value of the setting; anything unknown counts as the default.
    pub fn parse(key: &str) -> LassoMode {
        match key {
            "whole" => LassoMode::Whole,
            "partly" => LassoMode::Partly,
            _ => LassoMode::Half,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            LassoMode::Whole => "whole",
            LassoMode::Half => "half",
            LassoMode::Partly => "partly",
        }
    }
}

/// Do the segments a–b and c–d intersect (touching counts)?
fn segments_cross(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let orient = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let on = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        r.0 >= p.0.min(q.0) && r.0 <= p.0.max(q.0) && r.1 >= p.1.min(q.1) && r.1 <= p.1.max(q.1)
    };
    let (d1, d2, d3, d4) = (
        orient(c, d, a),
        orient(c, d, b),
        orient(a, b, c),
        orient(a, b, d),
    );
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    (d1 == 0.0 && on(c, d, a))
        || (d2 == 0.0 && on(c, d, b))
        || (d3 == 0.0 && on(a, b, c))
        || (d4 == 0.0 && on(a, b, d))
}

/// Does the polyline `path` cross the edge of the polygon `poly`?
fn path_crosses(path: &[(f64, f64)], poly: &[f64]) -> bool {
    let edges = poly.as_chunks::<2>().0;
    let n = edges.len();
    path.windows(2).any(|seg| {
        (0..n).any(|i| {
            let (p, q) = (edges[i], edges[(i + 1) % n]);
            segments_cross(seg[0], seg[1], (p[0], p[1]), (q[0], q[1]))
        })
    })
}
impl Default for SelectionOptions {
    fn default() -> Self {
        Self {
            comments_visible: true,
            stroke_tolerance: 6.0,
            shape_tolerance: 8.0,
            text_tolerance: 4.0,
            lasso: LassoMode::Half,
            min_target: 0.0,
        }
    }
}

/// Whether an element can be selected at all (lasso, tap): not locked (see [`kind_selectable`]).
pub fn selectable(element: &Element, comments_visible: bool) -> bool {
    !element.locked() && kind_selectable(element, comments_visible)
}

/// Whether an element's kind can be selected, locked or not (the mouse's selection rectangle also takes locked
/// objects, to unlock them): not unknown, comments only when they are shown and not anchored (an anchored comment
/// belongs to its highlighted content, user report 2026-11-23).
pub fn kind_selectable(element: &Element, comments_visible: bool) -> bool {
    match element {
        Element::Comment(c) => comments_visible && crate::comments::anchor(c).is_none(),
        Element::Unknown(_) => false,
        _ => true,
    }
}

/// What the lasso selects (tool row of the Goodnotes style, user request 2026-11-30): kinds switched off are left
/// out. All on by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectFilter {
    pub handwriting: bool,
    pub marker: bool,
    pub shapes: bool,
    pub text: bool,
    pub images: bool,
    /// Tables, charts, comments and everything else.
    pub other: bool,
}

impl Default for SelectFilter {
    fn default() -> Self {
        SelectFilter {
            handwriting: true,
            marker: true,
            shapes: true,
            text: true,
            images: true,
            other: true,
        }
    }
}

impl SelectFilter {
    pub fn allows(&self, element: &Element) -> bool {
        match element {
            Element::Stroke(s) if s.pen == "HIGHLIGHTER" => self.marker,
            Element::Shape(s) if s.pen == "HIGHLIGHTER" => self.marker,
            Element::Stroke(_) => self.handwriting,
            Element::Shape(_) => self.shapes,
            Element::Text(_) => self.text,
            Element::Image(_) => self.images,
            _ => self.other,
        }
    }

    /// The selected ids whose kind the filter allows.
    pub fn keep(&self, elements: &[Element], ids: Vec<String>) -> Vec<String> {
        if *self == SelectFilter::default() {
            return ids;
        }
        ids.into_iter()
            .filter(|id| {
                elements
                    .iter()
                    .find(|e| e.id() == Some(id.as_str()))
                    .is_some_and(|e| self.allows(e))
            })
            .collect()
    }
}

pub fn bounds(element: &Element) -> Option<Bounds> {
    let result = match element {
        Element::Comment(c) => Some(Bounds {
            l: c.x - crate::comments::MARKER_RADIUS,
            t: c.y - crate::comments::MARKER_RADIUS,
            r: c.x + crate::comments::MARKER_RADIUS,
            b: c.y + crate::comments::MARKER_RADIUS,
        }),
        Element::Diagram(g) => {
            let (cx, cy) = (g.x + g.w / 2.0, g.y + g.h / 2.0);
            let angle = g.rot.unwrap_or(0.0);
            let rotate = geom::rotation(cx, cy, angle.to_degrees());
            [
                (g.x, g.y),
                (g.x + g.w, g.y),
                (g.x + g.w, g.y + g.h),
                (g.x, g.y + g.h),
            ]
            .into_iter()
            .map(|(x, y)| {
                let (x, y) = rotate(x, y);
                Bounds {
                    l: x,
                    t: y,
                    r: x,
                    b: y,
                }
            })
            .reduce(Bounds::union)
        }
        _ => geom::element_bounds(element),
    };
    result.filter(Bounds::is_valid)
}

struct Cached {
    bounds: Option<Bounds>,
    ink: Option<Vec<f64>>,
    width: f64,
}
pub struct Scene {
    elements: Vec<Element>,
    cache: Vec<Cached>,
}
impl Scene {
    pub fn new(elements: Vec<Element>) -> Self {
        let cache = elements
            .iter()
            .map(|e| {
                let (ink, width) = match e {
                    Element::Stroke(s) => (None, s.w),
                    Element::Shape(s) => (Some(geom::shape_outline(s)), s.w),
                    _ => (None, 0.0),
                };
                let controls_valid = match e {
                    Element::Shape(s) => {
                        s.p.iter().all(|v| v.is_finite())
                            && match s.k.as_str() {
                                "LINE" | "ARROW" | "DOUBLE_ARROW" | "RECT" | "DIAMOND" | "STAR" => {
                                    s.p.len() == 4
                                }
                                "ELLIPSE" => s.p.len() == 6,
                                k if geom::is_math_shape(k) => s.p.len() == 6,
                                crate::signal::KIND => {
                                    s.p.len() >= 4 && s.p.len().is_multiple_of(2)
                                }
                                "POLY" => s.p.len() >= 6 && s.p.len().is_multiple_of(2),
                                k if crate::curve_shapes::is_curve(k) => {
                                    s.p.len() >= 4 && s.p.len().is_multiple_of(2)
                                }
                                _ => false,
                            }
                    }
                    Element::Diagram(g) => {
                        g.w > 0.0 && g.h > 0.0 && g.rot.unwrap_or(0.0).is_finite()
                    }
                    Element::Text(t) => t.size > 0.0,
                    Element::Stroke(s) => {
                        s.p.len().is_multiple_of(3) && s.p.iter().all(|v| v.is_finite())
                    }
                    _ => true,
                };
                let valid = controls_valid
                    && width.is_finite()
                    && width >= 0.0
                    && ink
                        .as_ref()
                        .is_none_or(|p| p.len() % 3 == 0 && p.iter().all(|v| v.is_finite()));
                Cached {
                    bounds: if valid { bounds(e) } else { None },
                    ink,
                    width,
                }
            })
            .collect();
        Self { elements, cache }
    }
    pub fn bounds(&self, ids: &[String]) -> Option<Bounds> {
        self.elements
            .iter()
            .zip(&self.cache)
            .filter(|(e, _)| e.id().is_some_and(|id| ids.iter().any(|s| s == id)))
            .filter_map(|(_, c)| c.bounds)
            .reduce(Bounds::union)
    }
    fn points(&self, index: usize) -> Option<&[f64]> {
        match &self.elements[index] {
            Element::Stroke(s) => Some(&s.p),
            _ => self.cache[index].ink.as_deref(),
        }
    }
    fn selectable(&self, index: usize, options: SelectionOptions) -> bool {
        self.cache[index].bounds.is_some()
            && selectable(&self.elements[index], options.comments_visible)
    }
    fn hits(&self, index: usize, x: f64, y: f64, options: SelectionOptions) -> bool {
        self.selectable(index, options) && self.hits_geometry(index, x, y, options)
    }

    fn hits_geometry(&self, index: usize, x: f64, y: f64, options: SelectionOptions) -> bool {
        let cached = &self.cache[index];
        let Some(b) = cached.bounds else { return false };
        match &self.elements[index] {
            Element::Shape(s) if s.k == crate::signal::KIND => {
                let reach = options.shape_tolerance + s.w / 2.;
                b.expanded(reach).contains(x, y) && crate::signal::distance(s, [x, y]) <= reach
            }
            Element::Stroke(_) | Element::Shape(_) => {
                let reach = if matches!(self.elements[index], Element::Shape(_)) {
                    options.shape_tolerance
                } else {
                    options.stroke_tolerance + cached.width / 2.0
                };
                if !b.expanded(reach).contains(x, y) {
                    return false;
                }
                let Some(points) = self.points(index) else {
                    return false;
                };
                if points.len() == 3 {
                    return (points[0] - x).hypot(points[1] - y) <= reach;
                }
                points
                    .as_chunks::<3>()
                    .0
                    .windows(2)
                    .any(|p| geom::seg_dist(x, y, p[0][0], p[0][1], p[1][0], p[1][1]) <= reach)
            }
            Element::Diagram(g) => {
                if let Some(axes) = crate::signal::Axes::of(g) {
                    return axes.axis_hit([x, y], options.shape_tolerance);
                }
                let (cx, cy) = (g.x + g.w / 2.0, g.y + g.h / 2.0);
                let local = geom::rotation(cx, cy, -g.rot.unwrap_or(0.0).to_degrees());
                let (x, y) = local(x, y);
                Bounds {
                    l: g.x,
                    t: g.y,
                    r: g.x + g.w,
                    b: g.y + g.h,
                }
                .contains(x, y)
            }
            Element::Text(_) => b.expanded(options.text_tolerance).contains(x, y),
            _ => b.contains(x, y),
        }
    }
    pub fn tap(&self, x: f64, y: f64, options: SelectionOptions) -> Option<&str> {
        if ![
            x,
            y,
            options.stroke_tolerance,
            options.shape_tolerance,
            options.text_tolerance,
        ]
        .iter()
        .all(|v| v.is_finite())
            || options.stroke_tolerance < 0.0
            || options.shape_tolerance < 0.0
            || options.text_tolerance < 0.0
        {
            return None;
        }
        let exact = (0..self.elements.len())
            .rev()
            .find(|&i| self.hits(i, x, y, options));
        let small = self.small_shape_at(x, y, options.min_target, |i| self.selectable(i, options));
        // A small shape drawn above what was hit exactly (a tiny component on a large area) wins.
        let index = match (exact, small) {
            (Some(e), Some(s)) if s > e => s,
            (Some(e), _) => e,
            (None, small) => small?,
        };
        if matches!(self.elements[index], Element::Diagram(_)) {
            if let Some(inner) = (0..self.elements.len()).rev().find(|&i| {
                matches!(self.elements[i], Element::Stroke(_) | Element::Shape(_))
                    && self.hits(i, x, y, options)
            }) {
                return self.elements[inner].id();
            }
        }
        self.elements[index].id()
    }

    /// The small shape (both sides of its frame below `min_target`) whose enlarged hit box of `min_target` around its
    /// center contains the point: the smallest one, the topmost among equals. Handwriting never counts, only shapes,
    /// so a stray dot of writing does not steal taps.
    fn small_shape_at(
        &self,
        x: f64,
        y: f64,
        min_target: f64,
        allowed: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if !(min_target.is_finite() && min_target > 0.0) {
            return None;
        }
        let mut best: Option<(usize, f64)> = None;
        for i in (0..self.elements.len()).rev() {
            if !matches!(self.elements[i], Element::Shape(_)) || !allowed(i) {
                continue;
            }
            let Some(b) = self.cache[i].bounds else {
                continue;
            };
            let (w, h) = (b.r - b.l, b.b - b.t);
            if w >= min_target && h >= min_target {
                continue;
            }
            // Short or thin pieces too: the box is at least `min_target` wide and high.
            if w >= min_target * 4.0 || h >= min_target * 4.0 {
                continue;
            }
            let (cx, cy) = b.center();
            let (rx, ry) = (w.max(min_target) / 2.0, h.max(min_target) / 2.0);
            if (x - cx).abs() > rx || (y - cy).abs() > ry {
                continue;
            }
            let area = w * h;
            if best.is_none_or(|(_, a)| area < a) {
                best = Some((i, area));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Finger on an embedded shape, image, text or chart. Empty space
    /// and handwriting stay free for one-finger navigation.
    pub fn touch_object(&self, x: f64, y: f64, tolerance: f64) -> Option<&str> {
        self.touch_hit(x, y, tolerance, false, 0.0)
    }

    pub fn touch_object_for_context(&self, x: f64, y: f64, tolerance: f64) -> Option<&str> {
        self.touch_hit(x, y, tolerance, true, 0.0)
    }

    /// Like [`Self::touch_object_for_context`], and small shapes can be hit anywhere in a box of `min_target`.
    pub fn touch_object_for_context_min(
        &self,
        x: f64,
        y: f64,
        tolerance: f64,
        min_target: f64,
    ) -> Option<&str> {
        self.touch_hit(x, y, tolerance, true, min_target)
    }

    fn touch_hit(
        &self,
        x: f64,
        y: f64,
        tolerance: f64,
        include_locked: bool,
        min_target: f64,
    ) -> Option<&str> {
        if ![x, y, tolerance].iter().all(|v| v.is_finite()) || tolerance < 0.0 {
            return None;
        }
        let options = SelectionOptions {
            comments_visible: false,
            shape_tolerance: tolerance,
            text_tolerance: tolerance,
            stroke_tolerance: tolerance,
            lasso: LassoMode::Half,
            min_target: 0.0,
        };
        let exact = (0..self.elements.len()).rev().find_map(|i| {
            let object = &self.elements[i];
            if !matches!(
                object,
                Element::Shape(_) | Element::Image(_) | Element::Text(_) | Element::Diagram(_)
            ) && !(include_locked && object.locked())
            {
                return None;
            }
            if object.locked() && !include_locked {
                return None;
            }
            if self.hits_geometry(i, x, y, options) {
                return Some(i);
            }
            let Element::Shape(shape) = object else {
                return None;
            };
            if !matches!(
                shape.k.as_str(),
                "RECT" | "ELLIPSE" | "POLY" | "DIAMOND" | "STAR"
            ) || !self.cache[i].bounds.is_some_and(|b| b.contains(x, y))
            {
                return None;
            }
            let polygon: Vec<_> = self
                .points(i)?
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1]])
                .collect();
            geom::in_poly(x, y, &polygon).then_some(i)
        });
        let small = self.small_shape_at(x, y, min_target, |i| {
            include_locked || !self.elements[i].locked()
        });
        let index = match (exact, small) {
            (Some(e), Some(s)) if s > e => s,
            (Some(e), _) => e,
            (None, small) => small?,
        };
        self.elements[index].id()
    }
    pub fn lasso(&self, poly: &[f64], options: SelectionOptions) -> Vec<&str> {
        if poly.len() < 6 || !poly.len().is_multiple_of(2) || poly.iter().any(|v| !v.is_finite()) {
            return vec![];
        }
        let mut enclosed = Vec::new();
        let mut ids: Vec<_> = self
            .elements
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                if !self.selectable(i, options) {
                    return None;
                }
                let selected = if let Some(points) = self.points(i) {
                    let points: Vec<(f64, f64)> = points
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|p| (p[0], p[1]))
                        .collect();
                    let inside = points
                        .iter()
                        .filter(|p| geom::in_poly(p.0, p.1, poly))
                        .count();
                    !points.is_empty()
                        && match options.lasso {
                            LassoMode::Whole => inside == points.len(),
                            LassoMode::Half => inside * 2 >= points.len(),
                            LassoMode::Partly => {
                                inside > 0
                                    || match e {
                                        Element::Shape(s) if s.k == crate::signal::KIND => {
                                            crate::signal::paths(s).is_some_and(|paths| {
                                                paths.iter().any(|run| {
                                                    let path: Vec<_> =
                                                        run.iter().map(|p| (p[0], p[1])).collect();
                                                    path_crosses(&path, poly)
                                                })
                                            })
                                        }
                                        _ => path_crosses(&points, poly),
                                    }
                            }
                        }
                } else {
                    let b = self.cache[i].bounds?;
                    // Charts only when fully enclosed, as before, otherwise the center.
                    let mode = match options.lasso {
                        LassoMode::Half if matches!(e, Element::Diagram(_)) => LassoMode::Whole,
                        mode => mode,
                    };
                    frame_in_lasso(b, poly, mode)
                        || (options.lasso == LassoMode::Half
                            && matches!(e, Element::Diagram(d)
                            if crate::signal::Axes::of(d).is_some_and(|axes| {
                                // Ignore invisible margins, but require both axes, not just the origin.
                                let [x,y] = axes.page(axes.origin());
                                geom::in_poly(x,y,poly) && crate::chart_grips::axis_ends(&axes)
                                    .iter().all(|(_,p)| geom::in_poly(p[0],p[1],poly))
                            })))
                };
                if selected {
                    if options.lasso == LassoMode::Half {
                        if let Element::Diagram(d) = e {
                            enclosed.push(d);
                        }
                    }
                    e.id()
                } else {
                    None
                }
            })
            .collect();
        // A tightly rounded loop can miss the signal in a corner, even when
        // it surrounds both axes. Include chart data, never nearby free ink.
        if !enclosed.is_empty() {
            let mut seen: std::collections::HashSet<_> = ids.iter().copied().collect();
            for e in &self.elements {
                let Element::Shape(shape) = e else { continue };
                if e.locked() || seen.contains(shape.id.as_str()) {
                    continue;
                }
                let area = shape
                    .extra
                    .get("area")
                    .and_then(|v| v.get("chart"))
                    .and_then(|v| v.as_str());
                if enclosed.iter().any(|d| {
                    area == Some(d.id.as_str())
                        || (shape.k == crate::signal::KIND && diagram_contains(d, e))
                }) {
                    seen.insert(&shape.id);
                    ids.push(&shape.id);
                }
            }
        }
        ids
    }
}

/// Does the lasso `poly` take an object with this frame? Whole: all corners inside; half: the center; partly: any
/// touch. Also for study tape (`study::Cover::in_lasso`).
pub fn frame_in_lasso(b: Bounds, poly: &[f64], mode: LassoMode) -> bool {
    if poly.len() < 6 || !poly.len().is_multiple_of(2) || poly.iter().any(|v| !v.is_finite()) {
        return false;
    }
    let corners = [(b.l, b.t), (b.r, b.t), (b.r, b.b), (b.l, b.b)];
    match mode {
        LassoMode::Whole => corners.iter().all(|&(x, y)| geom::in_poly(x, y, poly)),
        LassoMode::Half => {
            let (x, y) = b.center();
            geom::in_poly(x, y, poly)
        }
        LassoMode::Partly => {
            let mut outline = corners.to_vec();
            outline.push(corners[0]);
            corners.iter().any(|&(x, y)| geom::in_poly(x, y, poly))
                || poly
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .any(|q| b.contains(q[0], q[1]))
                || path_crosses(&outline, poly)
        }
    }
}

/// Chart content like Model.containsElement: handwriting and selected elements in the local chart frame.
pub fn diagram_contains(diagram: &crate::model::Diagram, element: &Element) -> bool {
    let (cx, cy) = (diagram.x + diagram.w / 2.0, diagram.y + diagram.h / 2.0);
    let inverse = geom::rotation(cx, cy, -diagram.rot.unwrap_or(0.0).to_degrees());
    let b = Bounds {
        l: diagram.x,
        t: diagram.y,
        r: diagram.x + diagram.w,
        b: diagram.y + diagram.h,
    }
    .expanded(3.0);
    let inside = |x, y| {
        let (x, y) = inverse(x, y);
        b.contains(x, y)
    };
    match element {
        Element::Stroke(s) => {
            !s.p.is_empty() && s.p.as_chunks::<3>().0.iter().all(|p| inside(p[0], p[1]))
        }
        Element::Shape(s) if s.k != "ELLIPSE" => {
            !s.p.is_empty() && s.p.as_chunks::<2>().0.iter().all(|p| inside(p[0], p[1]))
        }
        Element::Shape(_)
        | Element::Text(_)
        | Element::Image(crate::model::Image {
            lk: None | Some(false),
            ..
        }) => bounds(element).is_some_and(|b| {
            [(b.l, b.t), (b.r, b.t), (b.r, b.b), (b.l, b.b)]
                .iter()
                .all(|&(x, y)| inside(x, y))
        }),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Transform {
    pub dx: f64,
    pub dy: f64,
    pub scale: f64,
    pub degrees: f64,
    pub anchor_x: f64,
    pub anchor_y: f64,
    /// Additional factors per axis around the anchor: squeeze or stretch in one direction. Line widths and text
    /// sizes do not follow them.
    pub stretch_x: f64,
    pub stretch_y: f64,
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            scale: 1.0,
            degrees: 0.0,
            anchor_x: 0.0,
            anchor_y: 0.0,
            stretch_x: 1.0,
            stretch_y: 1.0,
        }
    }
}
impl Transform {
    fn valid(self) -> bool {
        [
            self.dx,
            self.dy,
            self.scale,
            self.degrees,
            self.anchor_x,
            self.anchor_y,
            self.stretch_x,
            self.stretch_y,
        ]
        .iter()
        .all(|v| v.is_finite())
            && self.scale > 0.0
            && self.stretch_x > 0.0
            && self.stretch_y > 0.0
    }
    fn stretches(self) -> bool {
        self.stretch_x != 1.0 || self.stretch_y != 1.0
    }
    /// Does it change more than the position?
    pub fn reshapes(self) -> bool {
        self.scale != 1.0 || self.degrees != 0.0 || self.stretches()
    }
    /// Image of a point: scale and rotate around the anchor, then translate.
    pub fn point(self, x: f64, y: f64) -> (f64, f64) {
        let rotate = geom::rotation(self.anchor_x, self.anchor_y, self.degrees);
        let (x, y) = rotate(
            self.anchor_x + (x - self.anchor_x) * self.scale * self.stretch_x,
            self.anchor_y + (y - self.anchor_y) * self.scale * self.stretch_y,
        );
        (x + self.dx, y + self.dy)
    }
}
/// Stretch factors along the own width and height of a frame turned by `rotation` radians: swapped for a quarter
/// turn, none for slanted frames (they only move).
fn own_axes(tf: Transform, rotation: f64) -> (f64, f64) {
    let quarters = rotation / std::f64::consts::FRAC_PI_2;
    if (quarters - quarters.round()).abs() > 0.01 {
        (1.0, 1.0)
    } else if (quarters.round() as i64).rem_euclid(2) == 0 {
        (tf.stretch_x, tf.stretch_y)
    } else {
        (tf.stretch_y, tf.stretch_x)
    }
}
fn rounded(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
pub fn transform(element: &Element, tf: Transform) -> Result<Element, String> {
    if !tf.valid() {
        return Err("Ungültige Auswahl-Transformation.".into());
    }
    if tf.dx == 0.0 && tf.dy == 0.0 && !tf.reshapes() {
        return Ok(element.clone());
    }
    let mut out = match element {
        Element::Stroke(_) | Element::Shape(_) => {
            let mut mapped =
                geom::map_element(element, |x, y| tf.point(x, y), tf.scale, tf.degrees != 0.0);
            crate::schematic::pins_onto_polygon(element, &mut mapped, |x, y| tf.point(x, y));
            mapped
        }
        _ => element.clone(),
    };
    match &mut out {
        Element::Stroke(s) => {
            if tf.scale != 1.0 {
                s.w = s.w.clamp(0.2, 80.0);
            }
        }
        Element::Shape(s) => {
            if tf.scale != 1.0 {
                s.w = s.w.clamp(0.2, 80.0);
                // The end symbols of a wire shrink and grow with it, although its line width stays.
                if crate::schematic::has_marks(element) {
                    let Element::Shape(original) = element else {
                        unreachable!("a shape stays a shape")
                    };
                    let r = (crate::schematic::mark_radius(original) * tf.scale).clamp(0.3, 200.0);
                    s.extra
                        .insert(crate::schematic::MARK_SIZE.into(), rounded(r).into());
                }
                // A chosen arrow head grows and shrinks with its arrow.
                if let Some(head) = geom::stored_head(s) {
                    s.extra
                        .insert(geom::HEAD.into(), rounded(head * tf.scale).into());
                }
            }
        }
        Element::Text(t) => {
            let b = bounds(element).ok_or("Ungültiger Textrahmen.")?;
            let (mx, my) = b.center();
            let (x, y) = if tf.degrees == 0.0 && !tf.stretches() {
                tf.point(t.x, t.y)
            } else {
                let (x, y) = tf.point(mx, my);
                (
                    x - (b.r - b.l) * tf.scale / 2.0,
                    y - (b.b - b.t) * tf.scale / 2.0,
                )
            };
            t.x = rounded(x);
            t.y = rounded(y);
            if tf.scale != 1.0 {
                t.size = rounded((t.size * tf.scale).clamp(4.0, 300.0));
                crate::text::geometry::scale_extras(t, tf.scale);
            }
        }
        Element::Image(i) => {
            let (mx, my) = (i.x + i.w / 2.0, i.y + i.h / 2.0);
            // Tables keep their proportions; a stretch only moves them.
            let (sx, sy) = if crate::linked_table::keeps_shape(i) {
                (1.0, 1.0)
            } else {
                own_axes(tf, i.rotation())
            };
            let (x, y) = if tf.degrees == 0.0 && !tf.stretches() {
                tf.point(i.x, i.y)
            } else {
                let (x, y) = tf.point(mx, my);
                (x - i.w * tf.scale * sx / 2.0, y - i.h * tf.scale * sy / 2.0)
            };
            i.x = rounded(x);
            i.y = rounded(y);
            if tf.scale != 1.0 || tf.stretches() {
                i.w = rounded((i.w * tf.scale * sx).clamp(8.0, 4000.0));
                i.h = rounded((i.h * tf.scale * sy).clamp(8.0, 4000.0));
            }
            // Tables stay upright; only their position follows the rotation (like text).
            if tf.degrees != 0.0 && !crate::linked_table::keeps_shape(i) {
                i.set_rotation(i.rotation() + tf.degrees.to_radians());
            }
        }
        Element::Comment(c) => {
            let (x, y) = tf.point(c.x, c.y);
            c.x = rounded(x);
            c.y = rounded(y);
        }
        Element::Diagram(g) => {
            let (x, y) = tf.point(g.x + g.w / 2.0, g.y + g.h / 2.0);
            let (sx, sy) = own_axes(tf, g.rot.unwrap_or(0.0));
            g.w = rounded(g.w * tf.scale * sx);
            g.h = rounded(g.h * tf.scale * sy);
            g.x = rounded(x - g.w / 2.0);
            g.y = rounded(y - g.h / 2.0);
            if tf.degrees != 0.0 {
                g.rot = Some(g.rot.unwrap_or(0.0) + tf.degrees.to_radians());
            }
            if let Element::Diagram(old) = element {
                crate::chart_legend::carry(old, g);
            }
            if tf.scale != 1.0 {
                if let Some(size) = g.s.get("fps").and_then(|s| s.as_f64()) {
                    g.s.insert("fps".into(), rounded(size * tf.scale).into());
                }
                if let Some(size) = g.s.get("ls").and_then(|s| s.as_f64()) {
                    g.s.insert(
                        "ls".into(),
                        rounded((size * tf.scale).clamp(3.0, 60.0)).into(),
                    );
                }
            }
        }
        _ => {}
    }
    if !matches!(out, Element::Unknown(_)) && bounds(&out).is_none() {
        return Err("Transformation ergibt einen ungültigen Rahmen.".into());
    }
    Ok(out)
}
pub(crate) fn fillable(s: &Shape) -> bool {
    matches!(s.k.as_str(), "RECT" | "ELLIPSE" | "DIAMOND" | "STAR")
        || (s.k == "POLY" && s.p.len() >= 6)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Transform {
        transform: Transform,
    },
    Recolor {
        color: i64,
    },
    Thickness {
        factor: f64,
    },
    /// Sets the stroke width of strokes and shapes to exactly `width` (text stays).
    Width {
        width: f64,
    },
    Dash {
        kind: i64,
    },
    ToggleFill,
    /// Sets the fill color of all fillable shapes to `color` (same opacity as "Form füllen", fill shape).
    FillColor {
        color: i64,
    },
    /// Like `FillColor`, but fully opaque (the shape is filled solid, not tinted).
    FillSolid {
        color: i64,
    },
    LockImages {
        locked: bool,
    },
    LockObjects {
        locked: bool,
    },
    Reorder {
        front: bool,
    },
    Delete,
}

/// Own rotation (radians) of the selection if it is exactly one image. Then rotating snaps to the orientation of the
/// image (0°, 90°, 180° …), not to the change since grabbing the handle. Groups have no own orientation (`None`).
pub fn own_rotation(
    elements: &[Element],
    targets: &std::collections::HashSet<String>,
) -> Option<f64> {
    let [id] = targets.iter().collect::<Vec<_>>()[..] else {
        return None;
    };
    elements.iter().find_map(|element| match element {
        Element::Image(image) if &image.id == id => Some(image.rotation()),
        _ => None,
    })
}

/// Rotation handle like the legacy Android `rotHandle`: snaps the change `degrees` so that the orientation
/// `base_degrees + degrees` lies on a multiple of 15°, always with `always` (Shift), otherwise within 3°.
/// Returns the change.
pub fn snap_turn(base_degrees: f64, degrees: f64, always: bool) -> f64 {
    let heading = base_degrees + degrees;
    let near = (heading / 15.0).round() * 15.0;
    if always || (heading - near).abs() < 3.0 {
        near - base_degrees
    } else {
        degrees
    }
}

pub fn transform_targets(
    elements: &[Element],
    ids: &[String],
) -> std::collections::HashSet<String> {
    let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    // Components move as a whole.
    let mut ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    crate::schematic::expand(elements, &mut ids);
    let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut targets: std::collections::HashSet<String> = elements
        .iter()
        .filter(|element| !element.locked())
        .filter_map(Element::id)
        .filter(|id| ids.contains(id))
        .map(str::to_owned)
        .collect();
    for diagram in elements.iter().filter_map(|e| match e {
        Element::Diagram(g) if !e.locked() && ids.contains(g.id.as_str()) => Some(g),
        _ => None,
    }) {
        for element in elements {
            if let Some(id) = element
                .id()
                .filter(|_| !element.locked() && diagram_contains(diagram, element))
            {
                targets.insert(id.to_owned());
            }
        }
        targets.extend(tip_riders(diagram, elements));
    }
    targets
}

/// Axis names written by hand at the arrow tips of a coordinate system (`chart_grips::tip_riders`): they belong to
/// the chart when it is moved, copied or deleted, even where they stick out of its frame.
pub fn tip_riders(diagram: &crate::model::Diagram, elements: &[Element]) -> Vec<String> {
    crate::signal::Axes::of(diagram)
        .map(|axes| {
            crate::chart_grips::tip_riders(&axes, elements)
                .into_iter()
                .filter_map(|(_, i)| elements[i].id().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

pub fn apply(
    elements: &[Element],
    ids: &[String],
    command: &Command,
) -> Result<Vec<Element>, String> {
    let targets = if matches!(command, Command::Transform { .. } | Command::Delete) {
        transform_targets(elements, ids)
    } else {
        ids.iter().cloned().collect()
    };
    let allow_locked = matches!(
        command,
        Command::LockImages { .. } | Command::LockObjects { .. }
    );
    let selected = |e: &Element| {
        (allow_locked || !e.locked()) && e.id().is_some_and(|id| targets.contains(id))
    };
    if let Command::Reorder { front } = command {
        let (picked, other): (Vec<_>, Vec<_>) = elements.iter().cloned().partition(selected);
        return Ok(if *front {
            other.into_iter().chain(picked).collect()
        } else {
            picked.into_iter().chain(other).collect()
        });
    }
    let clear = elements
        .iter()
        .filter(|e| selected(e))
        .any(|e| matches!(e,Element::Shape(s) if fillable(s)&&s.f.unwrap_or(0)!=0));
    let mut result = Vec::with_capacity(elements.len());
    for element in elements {
        if !selected(element) {
            result.push(element.clone());
            continue;
        }
        if matches!(command, Command::Delete) {
            continue;
        }
        let mut e = element.clone();
        match command {
            Command::Transform { transform: tf } => e = transform(element, *tf)?,
            Command::Recolor { color } => match &mut e {
                Element::Stroke(s) => s.c = *color,
                Element::Shape(s) => {
                    s.c = *color;
                    // The area under a curve is all filling: as strong as before, in the new color.
                    if let (true, Some(f)) = (s.extra.contains_key("area"), &mut s.f) {
                        *f = (*f & 0xFF00_0000) | (*color & 0x00FF_FFFF);
                    }
                }
                Element::Text(t) => t.c = *color,
                Element::Comment(c) => c.col = Some(*color),
                Element::Diagram(g) => {
                    g.s.insert("c".into(), (*color).into());
                }
                _ => {}
            },
            Command::Width { width } => {
                if !width.is_finite() || *width <= 0.0 {
                    return Err("Ungültige Strichstärke.".into());
                }
                let width = width.clamp(0.2, 80.0);
                match &mut e {
                    Element::Stroke(s) => s.w = width,
                    Element::Shape(s) => s.w = width,
                    _ => {}
                }
            }
            Command::Thickness { factor } => {
                if !factor.is_finite() || *factor <= 0.0 {
                    return Err("Ungültige Strichstärke.".into());
                }
                match &mut e {
                    Element::Stroke(s) => s.w = (s.w * factor).clamp(0.2, 80.0),
                    Element::Shape(s) => s.w = (s.w * factor).clamp(0.2, 80.0),
                    Element::Text(t) => {
                        let size = (t.size * factor).clamp(4.0, 300.0);
                        // Own run sizes in the same ratio, also at the limits 4 and 300.
                        crate::text::geometry::scale_run_sizes(t, size / t.size);
                        t.size = size;
                    }
                    _ => {}
                }
            }
            Command::Dash { kind } => {
                if !(0..=3).contains(kind) {
                    return Err("Ungültige Strichart.".into());
                }
                match &mut e {
                    Element::Stroke(s) => s.d = Some(*kind | (s.d.unwrap_or(0) & 16)),
                    Element::Shape(s) => s.d = Some(*kind | (s.d.unwrap_or(0) & 16)),
                    _ => {}
                }
            }
            Command::ToggleFill => {
                if let Element::Shape(s) = &mut e {
                    if fillable(s) {
                        s.f = Some(if clear {
                            0
                        } else {
                            (s.c & 0x00ff_ffff) | 0x5900_0000
                        });
                    }
                }
            }
            Command::FillColor { color } => {
                if let Element::Shape(s) = &mut e {
                    if fillable(s) {
                        s.f = Some((*color & 0x00ff_ffff) | 0x5900_0000);
                    }
                }
            }
            Command::FillSolid { color } => {
                if let Element::Shape(s) = &mut e {
                    if fillable(s) {
                        s.f = Some((*color & 0x00ff_ffff) | 0xFF00_0000);
                    }
                }
            }
            Command::LockImages { locked } => {
                if let Element::Image(i) = &mut e {
                    i.lk = Some(*locked);
                }
            }
            Command::LockObjects { locked } => e.set_locked(*locked),
            _ => {}
        }
        result.push(e);
    }
    if matches!(command, Command::Delete) {
        crate::signal_region::prune_areas(&mut result);
    }
    Ok(result)
}

#[cfg(test)]
mod select_filter_tests {
    use super::*;

    #[test]
    fn the_filter_keeps_only_the_allowed_kinds() {
        let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"s","id":"ink","pen":"BALLPOINT","c":0,"w":2,"p":[0,0,0.5,10,10,0.5]},
            {"t":"s","id":"mark","pen":"HIGHLIGHTER","c":0,"w":12,"p":[0,0,0.5,10,10,0.5]},
            {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":0,"w":2,"p":[0,0,10,10]},
            {"t":"x","id":"txt","text":"a","x":0,"y":0,"size":12,"c":0},
            {"t":"i","id":"img","file":"a.png","x":0,"y":0,"w":10,"h":10}
        ]))
        .unwrap();
        let all: Vec<String> = ["ink", "mark", "box", "txt", "img"]
            .map(String::from)
            .to_vec();
        assert_eq!(SelectFilter::default().keep(&elements, all.clone()), all);
        let only_ink = SelectFilter {
            marker: false,
            shapes: false,
            text: false,
            images: false,
            ..Default::default()
        };
        assert_eq!(only_ink.keep(&elements, all), ["ink"]);
    }
}

#[cfg(test)]
mod image_rotation_tests {
    use super::*;

    #[test]
    fn images_turn_about_their_centre_and_report_turned_bounds() {
        let image: Element = serde_json::from_value(serde_json::json!(
            {"t":"i","id":"b","file":"b.png","x":100,"y":100,"w":200,"h":100}
        ))
        .unwrap();
        let turned = transform(
            &image,
            Transform {
                anchor_x: 200.0,
                anchor_y: 150.0,
                degrees: 90.0,
                ..Default::default()
            },
        )
        .unwrap();
        let Element::Image(i) = &turned else { panic!() };
        assert!((i.rotation() - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!((i.x, i.y, i.w, i.h), (100.0, 100.0, 200.0, 100.0));
        let b = bounds(&turned).unwrap();
        assert!((b.l - 150.0).abs() < 1e-3 && (b.r - 250.0).abs() < 1e-3);
        assert!((b.t - 50.0).abs() < 1e-3 && (b.b - 250.0).abs() < 1e-3);
        // Rotating back removes the field again.
        let back = transform(
            &turned,
            Transform {
                anchor_x: 200.0,
                anchor_y: 150.0,
                degrees: -90.0,
                ..Default::default()
            },
        )
        .unwrap();
        let Element::Image(i) = &back else { panic!() };
        assert!(!i.extra.contains_key("rot"));
        let json = serde_json::to_value(&turned).unwrap();
        assert!(json["rot"].as_f64().is_some(), "{json}");
    }
}

#[cfg(test)]
mod anchored_comment_tests {
    use super::*;

    /// User report 2026-11-23: the lasso caught an anchored comment and showed an empty box to move.
    #[test]
    fn the_lasso_skips_anchored_comments_but_takes_free_markers() {
        let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"c","id":"free","x":50,"y":50,"n":1,"text":"frei"},
            {"t":"c","id":"text","x":60,"y":60,"n":2,"text":"am Text",
             "anchor":{"k":"area","r":[[40,40,90,52]]}}
        ]))
        .unwrap();
        let scene = Scene::new(elements);
        let options = SelectionOptions {
            comments_visible: true,
            ..Default::default()
        };
        let poly = [0.0, 0.0, 200.0, 0.0, 200.0, 200.0, 0.0, 200.0];
        assert_eq!(scene.lasso(&poly, options), ["free"]);
    }

    #[test]
    fn a_selection_can_be_squeezed_in_one_direction() {
        let line: Element = serde_json::from_value(serde_json::json!({
            "t": "f", "id": "l", "k": "LINE", "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": [10.0, 20.0, 110.0, 60.0]
        }))
        .unwrap();
        let image: Element = serde_json::from_value(serde_json::json!({
            "t": "i", "id": "i", "file": "a.png", "x": 10.0, "y": 20.0, "w": 100.0, "h": 40.0
        }))
        .unwrap();
        let tf = Transform {
            anchor_x: 10.0,
            anchor_y: 20.0,
            stretch_x: 0.5,
            ..Default::default()
        };
        assert!(tf.reshapes());
        let Element::Shape(l) = transform(&line, tf).unwrap() else {
            panic!("shape stays a shape");
        };
        assert_eq!(l.p, vec![10.0, 20.0, 60.0, 60.0]);
        assert_eq!(l.w, 2.0, "line width does not follow");
        let Element::Image(i) = transform(&image, tf).unwrap() else {
            panic!("image stays an image");
        };
        assert_eq!((i.x, i.y, i.w, i.h), (10.0, 20.0, 50.0, 40.0));
    }
}

/// Smallest and largest factor of [`scaled_by`], like the two-finger scaling.
pub const SCALE_RANGE: std::ops::RangeInclusive<f64> = 0.05..=20.0;

/// Scales the selected elements by `factor` about the center of their frame (user request, 2026-12-10: 0.5 and so
/// on). With `keep_widths` the line widths stay as they are, so a halved circuit keeps its line weight.
pub fn scaled_by(
    elements: &[Element],
    ids: &[String],
    factor: f64,
    keep_widths: bool,
) -> Result<Vec<Element>, String> {
    if !factor.is_finite() || !SCALE_RANGE.contains(&factor) {
        return Err("Der Faktor muss zwischen 5 % und 2000 % liegen.".into());
    }
    let chosen = |e: &Element| e.id().is_some_and(|id| ids.iter().any(|s| s == id));
    let frame = elements
        .iter()
        .filter(|e| chosen(e))
        .filter_map(bounds)
        .reduce(Bounds::union)
        .ok_or("Es ist nichts zum Skalieren ausgewählt.")?;
    let (x, y) = frame.center();
    let mut out = apply(
        elements,
        ids,
        &Command::Transform {
            transform: Transform {
                scale: factor,
                anchor_x: x,
                anchor_y: y,
                ..Default::default()
            },
        },
    )?;
    if keep_widths && out.len() == elements.len() {
        for (new, old) in out.iter_mut().zip(elements) {
            if !chosen(old) {
                continue;
            }
            match (new, old) {
                (Element::Stroke(n), Element::Stroke(o)) => n.w = o.w,
                (Element::Shape(n), Element::Shape(o)) => n.w = o.w,
                _ => {}
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    fn rect(id: &str, p: [f64; 4]) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "f", "id": id, "k": "RECT", "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": p
        }))
        .unwrap()
    }

    #[test]
    fn scaling_halves_the_frame_about_its_center_and_can_keep_line_widths() {
        let elements = vec![
            rect("a", [0.0, 0.0, 100.0, 60.0]),
            rect("other", [500.0, 0.0, 510.0, 10.0]),
        ];
        let ids = vec!["a".to_owned()];
        let half = scaled_by(&elements, &ids, 0.5, false).unwrap();
        let b = bounds(&half[0]).unwrap();
        // The frame is 50 x 30 around the old center (50, 30); the line width halves too.
        assert!((b.center().0 - 50.0).abs() < 0.6 && (b.center().1 - 30.0).abs() < 0.6);
        let Element::Shape(s) = &half[0] else {
            panic!()
        };
        assert!((s.w - 1.0).abs() < 1e-9);
        assert_eq!(half[1], elements[1], "unselected elements stay");
        let kept = scaled_by(&elements, &ids, 0.5, true).unwrap();
        let Element::Shape(s) = &kept[0] else {
            panic!()
        };
        assert_eq!(s.w, 2.0);
        assert!(bounds(&kept[0]).unwrap().r - bounds(&kept[0]).unwrap().l < 60.0);
        // Out-of-range factors and an empty selection are refused.
        assert!(scaled_by(&elements, &ids, 0.0, true).is_err());
        assert!(scaled_by(&elements, &ids, 25.0, true).is_err());
        assert!(scaled_by(&elements, &[], 0.5, true).is_err());
    }
}
