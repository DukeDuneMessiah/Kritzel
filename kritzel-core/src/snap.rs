//! Snapping, ratio lock and connections from the legacy Android ShapeAssist.kt.
use crate::model::{Element, Shape};
use crate::object_touch::ShapeGrip;

/// Angle magnet with hysteresis: engages within 5° of a multiple of `step`, holds until 8°.
/// One rule for lines while adjusting a held shape (45°) and for rotating objects (90°).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AngleSnap {
    step: f64,
    engaged: bool,
}

impl AngleSnap {
    pub(crate) const fn new(step_degrees: f64) -> Self {
        Self {
            step: step_degrees.to_radians(),
            engaged: false,
        }
    }

    /// Keep the axis through a slightly larger angle once it has been engaged.
    pub(crate) fn target(&mut self, angle: f64) -> Option<f64> {
        let target = (angle / self.step).round() * self.step;
        let tolerance = if self.engaged { 8_f64 } else { 5_f64 }.to_radians();
        self.engaged = (angle - target).abs() <= tolerance;
        self.engaged.then_some(target)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CardinalSnap(AngleSnap);

impl Default for CardinalSnap {
    fn default() -> Self {
        Self(AngleSnap::new(90.0))
    }
}

impl CardinalSnap {
    /// Keep the axis through a slightly larger angle once it has been engaged.
    pub(crate) fn target(&mut self, angle: f64) -> Option<f64> {
        self.0.target(angle)
    }
}

/// Steepness up to which a wire counts as level or upright (about 10°).
const LEVEL: f64 = 0.18;

/// Value of the grid setting (`snapGrid`) that means "as drawn on the paper". Negative, so older versions read it
/// as "off".
pub const GRID_LIKE_PAPER: f64 = -1.0;

/// Snap positions per paper square along each axis with [`GRID_LIKE_PAPER`]: quarters.
const PAPER_PARTS: f64 = 4.0;

fn line(k: &str) -> bool {
    matches!(k, "LINE" | "ARROW" | "DOUBLE_ARROW")
}
pub fn anchors(k: &str, c: &[f64]) -> Option<Vec<f64>> {
    if c.len() < 4 || !c.len().is_multiple_of(2) || c.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let (l, r, t, b) = (
        c[0].min(c[2]),
        c[0].max(c[2]),
        c[1].min(c[3]),
        c[1].max(c[3]),
    );
    let (mx, my) = (l / 2. + r / 2., t / 2. + b / 2.);
    Some(match k {
        "LINE" | "ARROW" | "DOUBLE_ARROW" => c[..4].to_vec(),
        "RECT" => vec![l, t, r, t, r, b, l, b, mx, t, r, my, mx, b, l, my],
        "DIAMOND" | "STAR" => vec![mx, t, r, my, mx, b, l, my],
        "ELLIPSE" if c.len() >= 6 => vec![
            c[2],
            c[3],
            2. * c[0] - c[2],
            2. * c[1] - c[3],
            c[4],
            c[5],
            2. * c[0] - c[4],
            2. * c[1] - c[5],
        ],
        "POLY" => c.to_vec(),
        // Curves connect with their two ends.
        k if crate::curve_shapes::is_curve(k) => {
            vec![c[0], c[1], c[c.len() - 2], c[c.len() - 1]]
        }
        // Math shapes: the four corners of their frame.
        k if crate::geom::is_math_shape(k) && c.len() >= 6 => vec![
            c[0],
            c[1],
            c[2],
            c[3],
            c[2] + c[4] - c[0],
            c[3] + c[5] - c[1],
            c[4],
            c[5],
        ],
        _ => return None,
    })
}
pub fn element_anchors(e: &Element) -> Option<Vec<f64>> {
    match e {
        Element::Shape(s) => anchors(&s.k, &s.p),
        Element::Stroke(s) => straight_stroke(&s.p).map(|seg| seg.to_vec()),
        _ => None,
    }
}

/// Start and end of a stroke that is a straight line (ruler, straightened): at least 30 points long and
/// at most 4 % of the length (at least 3 points) away from the line between start and end. Handwriting does not count,
/// so writing attracts neither snippets nor lines.
fn straight_stroke(p: &[f64]) -> Option<[f64; 4]> {
    if p.len() < 6 || !p.len().is_multiple_of(3) || p.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let n = p.len();
    let (x0, y0, x1, y1) = (p[0], p[1], p[n - 3], p[n - 2]);
    let len = (x1 - x0).hypot(y1 - y0);
    if len < 30. {
        return None;
    }
    let tolerance = (0.04 * len).max(3.);
    let straight = p.as_chunks::<3>().0.iter().all(|q| {
        let off = ((q[0] - x0) * (y1 - y0) - (q[1] - y0) * (x1 - x0)).abs() / len;
        off <= tolerance
    });
    straight.then_some([x0, y0, x1, y1])
}

/// Does `at` lie on a connection point or segment of the element (within `near`)?
pub(crate) fn touches(e: &Element, at: (f64, f64), near: f64) -> bool {
    element_anchors(e).is_some_and(|a| {
        a.as_chunks::<2>()
            .0
            .iter()
            .any(|p| (p[0] - at.0).hypot(p[1] - at.1) <= near)
    }) || element_segments(e)
        .iter()
        .any(|s| on_segment(at.0, at.1, s).0 <= near)
}

/// Targets of an element: of a component only its pins, otherwise all its anchors.
fn target_points(e: &Element) -> Option<Vec<f64>> {
    if crate::schematic::part_of(e).is_some() {
        Some(crate::schematic::pin_points(e)).filter(|p| !p.is_empty())
    } else {
        element_anchors(e)
    }
}

/// Segments of an element to which lines can align and attach (lines, frames, straight strokes).
pub(crate) fn element_segments(e: &Element) -> Vec<[f64; 4]> {
    match e {
        Element::Shape(s) => {
            if line(&s.k) {
                return if s.p.len() >= 4 {
                    vec![[s.p[0], s.p[1], s.p[2], s.p[3]]]
                } else {
                    vec![]
                };
            }
            let Some(a) = anchors(&s.k, &s.p) else {
                return vec![];
            };
            let pts: Vec<[f64; 2]> = match s.k.as_str() {
                "RECT" => vec![[a[0], a[1]], [a[2], a[3]], [a[4], a[5]], [a[6], a[7]]],
                "DIAMOND" => a.as_chunks::<2>().0.to_vec(),
                "POLY" => a.as_chunks::<2>().0.to_vec(),
                _ => return vec![],
            };
            let closed = s.k != "POLY";
            let mut out: Vec<[f64; 4]> = pts
                .windows(2)
                .map(|w| [w[0][0], w[0][1], w[1][0], w[1][1]])
                .collect();
            if closed && pts.len() > 2 {
                let (f, l) = (pts[0], pts[pts.len() - 1]);
                out.push([l[0], l[1], f[0], f[1]]);
            }
            out
        }
        Element::Stroke(s) => straight_stroke(&s.p)
            .map(|seg| vec![seg])
            .unwrap_or_default(),
        _ => vec![],
    }
}

/// Distance of a point from a segment, position of the nearest point on it and parameter (0 = start, 1 = end).
pub(crate) fn on_segment(px: f64, py: f64, s: &[f64; 4]) -> (f64, (f64, f64), f64) {
    let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-9 {
        0.
    } else {
        (((px - s[0]) * dx + (py - s[1]) * dy) / l2).clamp(0., 1.)
    };
    let q = (s[0] + t * dx, s[1] + t * dy);
    ((px - q.0).hypot(py - q.1), q, t)
}
/// Point at distance `len` and angle `angle` from `(fx, fy)`; horizontal and vertical without rounding residue, so
/// snapped lines line up exactly to the fraction (circuit diagrams).
fn polar(fx: f64, fy: f64, len: f64, angle: f64) -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    (
        if c.abs() < 1e-12 { fx } else { fx + len * c },
        if s.abs() < 1e-12 { fy } else { fy + len * s },
    )
}
pub fn lock(k: &str, c: &[f64], moving: usize) -> Result<Vec<f64>, String> {
    lock_with(k, c, moving, true)
}

/// [`lock`], where `angles` says whether a nearly 0°/45°/90° line becomes exactly so (the ratio lock of squares and
/// circles is not part of it).
pub fn lock_with(k: &str, c: &[f64], moving: usize, angles: bool) -> Result<Vec<f64>, String> {
    anchors(k, c).ok_or("Ungültige Form-Kontrollpunkte.")?;
    let mut out = c.to_vec();
    if line(k) {
        if moving > 1 {
            return Err("Ungültiger bewegter Linienpunkt.".into());
        }
        let fixed = 1 - moving;
        let (fx, fy, mx, my) = (
            out[fixed * 2],
            out[fixed * 2 + 1],
            out[moving * 2],
            out[moving * 2 + 1],
        );
        let len = (mx - fx).hypot(my - fy);
        if angles && len >= 6. {
            let angle = (my - fy).atan2(mx - fx);
            let step = std::f64::consts::FRAC_PI_4;
            let snapped = (angle / step + 0.5).floor() * step;
            if (angle - snapped).abs() < 4_f64.to_radians() {
                (out[moving * 2], out[moving * 2 + 1]) = polar(fx, fy, len, snapped);
            }
        }
    } else if matches!(k, "RECT" | "DIAMOND" | "STAR") {
        let (w, h) = ((out[2] - out[0]).abs(), (out[3] - out[1]).abs());
        let m = w.max(h);
        if m > 6. && (w - h).abs() < 0.1 * m {
            let side = (w + h) / 2.;
            out[0] = out[2] + if out[0] < out[2] { -side } else { side };
            out[1] = out[3] + if out[1] < out[3] { -side } else { side };
        }
    } else if k == "ELLIPSE" {
        let (ux, uy, vx, vy) = (
            out[2] - out[0],
            out[3] - out[1],
            out[4] - out[0],
            out[5] - out[1],
        );
        let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
        let m = lu.max(lv);
        if m > 4. && (lu - lv).abs() < 0.08 * m {
            let s = (lu + lv) / 2.;
            out[2] = out[0] + ux / lu * s;
            out[3] = out[1] + uy / lu * s;
            out[4] = out[0] + vx / lv * s;
            out[5] = out[1] + vy / lv * s;
        }
    }
    if out.iter().any(|v| !v.is_finite()) {
        return Err("Die Form ist zu gross zum Einrasten.".into());
    }
    Ok(out)
}
/// What the shape is currently snapped to: a snap point (end, corner, attachment spot) and guide lines for edges
/// (`guide_x`: vertical line at x, `guide_y`: horizontal at y). Only for display, changes nothing about the points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapHint {
    pub point: Option<(f64, f64)>,
    pub guide_x: Option<f64>,
    pub guide_y: Option<f64>,
}

#[derive(Clone, Debug)]
struct AnchorSet {
    id: String,
    points: Vec<f64>,
}
#[derive(Clone, Debug)]
struct Segment {
    id: String,
    s: [f64; 4],
}
/// The moved selection while moving: its frame and its connection points (x/y pairs).
#[derive(Clone, Debug)]
struct MoveInfo {
    bounds: crate::geom::Bounds,
    anchors: Vec<f64>,
    /// The anchors are connection points of components.
    pins: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Scene {
    sets: Vec<AnchorSet>,
    /// Connection points of components: they attract before everything else.
    pins: Vec<AnchorSet>,
    segments: Vec<Segment>,
    /// Frames of the other objects (images, tables, text boxes, shapes, charts; without handwriting) for
    /// moving.
    boxes: Vec<crate::geom::Bounds>,
    moving: Option<MoveInfo>,
    /// Grid size in page points, 0 = no grid.
    grid: f64,
    /// A point the grid runs through (paper patterns that do not start at the page corner).
    grid_origin: [f64; 2],
    /// A line end attaching to the body of another line goes where that line meets the grid.
    lines_to_grid: bool,
    /// Width and height of the other shapes with frames (for equal sizes).
    sizes: Vec<(String, f64, f64)>,
    /// Gaps between the other objects in x and y direction (for equal spacing when moving).
    gaps_x: Vec<f64>,
    gaps_y: Vec<f64>,
    /// Lines do not lock to 0°/45°/90° (setting "Winkel").
    angles_off: bool,
    /// Which alignment guide lines appear while moving a selection.
    guides: Guides,
}

/// Alignment guide lines when moving a selection: edges and centers, only centers, or none (setting `snapGuides`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guides {
    #[default]
    All,
    Centers,
    Off,
}

impl Guides {
    /// From the setting: 0 = all, 1 = only centers, 2 = off (anything else: all).
    pub fn from_setting(value: u8) -> Self {
        match value {
            1 => Self::Centers,
            2 => Self::Off,
            _ => Self::All,
        }
    }
}
/// Points with which a group attaches: the pins of its components if it has any, otherwise all anchors.
fn own_points<'a>(group: impl Iterator<Item = &'a Element> + Clone) -> (Vec<f64>, bool) {
    let pins: Vec<f64> = group
        .clone()
        .flat_map(crate::schematic::pin_points)
        .collect();
    if pins.is_empty() {
        (group.filter_map(element_anchors).flatten().collect(), false)
    } else {
        (pins, true)
    }
}
fn nearest<'a>(
    x: f64,
    y: f64,
    sets: impl Iterator<Item = &'a [f64]>,
    radius: f64,
) -> Option<(f64, f64)> {
    let mut best = None;
    let mut distance = radius;
    for set in sets {
        for p in set.as_chunks::<2>().0 {
            let d = (p[0] - x).hypot(p[1] - y);
            if d < distance {
                distance = d;
                best = Some((p[0], p[1]));
            }
        }
    }
    best
}
/// Gaps between the frames along one axis (0 = x, 1 = y), only between frames that overlap across it.
/// Skipped with very many objects (once per gesture, but quadratic).
fn gaps(boxes: &[crate::geom::Bounds], axis: usize) -> Vec<f64> {
    if boxes.len() > 48 {
        return Vec::new();
    }
    let span = |b: &crate::geom::Bounds| {
        if axis == 0 {
            (b.l, b.r, b.t, b.b)
        } else {
            (b.t, b.b, b.l, b.r)
        }
    };
    let mut out: Vec<f64> = Vec::new();
    for a in boxes {
        for b in boxes {
            let ((_, a_hi, a_lo2, a_hi2), (b_lo, _, b_lo2, b_hi2)) = (span(a), span(b));
            let overlap = a_lo2 < b_hi2 && b_lo2 < a_hi2;
            let gap = b_lo - a_hi;
            if overlap && gap >= 2. {
                out.push(gap);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    out.truncate(64);
    out
}

/// Smallest deviation between one of the `moving` values and a target value within `near`: (correction, target value).
fn nearest_value(
    moving: impl AsRef<[f64]>,
    targets: impl Iterator<Item = f64>,
    near: f64,
) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64)> = None;
    for t in targets.filter(|t| t.is_finite()) {
        for m in moving.as_ref() {
            let d = t - m;
            if d.abs() <= near && best.is_none_or(|(b, _)| d.abs() < b.abs()) {
                best = Some((d, t));
            }
        }
    }
    best
}
impl Scene {
    pub fn new(elements: &[Element]) -> Self {
        Self::build(elements.iter())
    }
    fn build<'a>(elements: impl Iterator<Item = &'a Element> + Clone) -> Self {
        Self {
            sizes: elements
                .clone()
                .filter_map(|e| {
                    let Element::Shape(shape) = e else {
                        return None;
                    };
                    if line(&shape.k) {
                        return None;
                    }
                    let a = anchors(&shape.k, &shape.p)?;
                    let xs = a.iter().step_by(2).copied();
                    let ys = a.iter().skip(1).step_by(2).copied();
                    let extent = |v: &mut dyn Iterator<Item = f64>| {
                        v.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                            (lo.min(x), hi.max(x))
                        })
                    };
                    let (x0, x1) = extent(&mut { xs });
                    let (y0, y1) = extent(&mut { ys });
                    ((x1 - x0).is_finite() && (y1 - y0).is_finite())
                        .then(|| (shape.id.clone(), x1 - x0, y1 - y0))
                })
                .collect(),
            sets: elements
                .clone()
                .filter_map(|e| {
                    target_points(e).map(|points| AnchorSet {
                        id: e.id().unwrap_or("").into(),
                        points,
                    })
                })
                .collect(),
            pins: elements
                .clone()
                .filter_map(|e| {
                    Some(crate::schematic::pin_points(e))
                        .filter(|points| !points.is_empty())
                        .map(|points| AnchorSet {
                            id: e.id().unwrap_or("").into(),
                            points,
                        })
                })
                .collect(),
            segments: elements
                // The drawing inside a component is no target for wires.
                .filter(|e| crate::schematic::part_of(e).is_none())
                .flat_map(|e| {
                    let id = e.id().unwrap_or("").to_string();
                    element_segments(e)
                        .into_iter()
                        .map(move |s| Segment { id: id.clone(), s })
                })
                .collect(),
            boxes: Vec::new(),
            moving: None,
            grid: 0.0,
            grid_origin: [0.0, 0.0],
            lines_to_grid: false,
            gaps_x: Vec::new(),
            gaps_y: Vec::new(),
            angles_off: false,
            guides: Guides::All,
        }
    }

    /// Which guide lines the alignment of a moved selection uses (all, only centers, none).
    pub fn with_guides(mut self, guides: Guides) -> Self {
        self.guides = guides;
        self
    }

    /// Whether lines lock to 0°/45°/90° while they are drawn or adjusted (on by default).
    pub fn with_angles(mut self, on: bool) -> Self {
        self.angles_off = !on;
        self
    }

    /// Chooses which targets count: with `objects` off the anchors, frames, sizes and gaps of other objects attract
    /// nothing (no guide lines, no equal spacing); with `circuit` also off, connection points and line bodies are
    /// gone too. Grid and angle lock are not touched.
    pub fn with_targets(mut self, objects: bool, circuit: bool) -> Self {
        if !objects {
            self.sets.clear();
            self.boxes.clear();
            self.sizes.clear();
            self.gaps_x.clear();
            self.gaps_y.clear();
            if !circuit {
                self.pins.clear();
                self.segments.clear();
            }
        }
        self
    }

    /// Grid in page points (0 or less: off). Shapes, line ends and moved objects snap to it where
    /// they snap to nothing else.
    pub fn with_grid(mut self, grid: f64) -> Self {
        self.grid = if grid.is_finite() && grid > 0. {
            grid
        } else {
            0.
        };
        self
    }

    /// The grid chosen in the settings: a step in page points, or [`GRID_LIKE_PAPER`] for the quarters of the
    /// squares (so also halves and full lines) of the page template (`paper`: `paper::snap_lattice`, `None` = template without a square pattern, no grid).
    pub fn with_setting(mut self, grid: f64, paper: Option<(f64, [f64; 2])>) -> Self {
        if grid != GRID_LIKE_PAPER {
            return self.with_grid(grid);
        }
        let Some((step, origin)) = paper else {
            return self.with_grid(0.);
        };
        self.grid_origin = origin;
        self.with_grid(step / PAPER_PARTS)
    }

    /// Lets line ends that attach to another line also keep to the grid (nothing without a grid).
    pub fn with_line_grid(mut self, on: bool) -> Self {
        self.lines_to_grid = on;
        self
    }

    /// The point of segment `s` next to `q` where it crosses a grid line: counted along x for flat lines, along y
    /// for steep ones. `q` itself if this is off or the crossing lies beyond the segment.
    fn on_line_grid(&self, s: &[f64; 4], q: (f64, f64)) -> (f64, f64) {
        if !self.lines_to_grid {
            return q;
        }
        let d = [s[2] - s[0], s[3] - s[1]];
        let axis = usize::from(d[1].abs() > d[0].abs());
        let Some(value) = self.grid_value(axis, [q.0, q.1][axis]) else {
            return q;
        };
        let t = (value - s[axis]) / d[axis];
        if !(-1e-9..=1. + 1e-9).contains(&t) {
            return q;
        }
        let other = s[1 - axis] + t * d[1 - axis];
        if axis == 0 {
            (value, other)
        } else {
            (other, value)
        }
    }

    /// Nearest grid value along `axis` (0 = x, 1 = y).
    fn grid_value(&self, axis: usize, v: f64) -> Option<f64> {
        let origin = self.grid_origin[axis];
        (self.grid > 0.).then(|| ((v - origin) / self.grid).round() * self.grid + origin)
    }

    /// Puts a point on the grid (unchanged without a grid).
    pub fn grid_point(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.grid_value(0, x).unwrap_or(x),
            self.grid_value(1, y).unwrap_or(y),
        )
    }

    /// Length of another line closest to `len` and deviating at most `near` (equally long lines).
    fn snap_length(&self, len: f64, near: f64, self_id: Option<&str>) -> Option<f64> {
        if len < 6. {
            return None;
        }
        self.segments
            .iter()
            .filter(|s| Some(s.id.as_str()) != self_id)
            .map(|s| (s.s[2] - s.s[0]).hypot(s.s[3] - s.s[1]))
            .filter(|t| *t >= 6. && (t - len).abs() <= near)
            .min_by(|a, b| (a - len).abs().total_cmp(&(b - len).abs()))
    }

    /// Width (`axis` 0) or height (1) of another shape closest to `extent` and deviating at most `near`.
    fn snap_extent(
        &self,
        axis: usize,
        extent: f64,
        near: f64,
        self_id: Option<&str>,
    ) -> Option<f64> {
        self.sizes
            .iter()
            .filter(|s| Some(s.0.as_str()) != self_id)
            .map(|s| if axis == 0 { s.1 } else { s.2 })
            .filter(|t| *t >= 1. && (t - extent).abs() <= near)
            .min_by(|a, b| (a - extent).abs().total_cmp(&(b - extent).abs()))
    }

    /// Value of a moved edge: edge or corner of other shapes (with guide line), otherwise the same width or height
    /// as another shape (`fixed` is the fixed opposite edge), otherwise the grid. (value, guide line)
    fn edge_value(
        &self,
        axis: usize,
        value: f64,
        fixed: f64,
        radius: f64,
        self_id: Option<&str>,
    ) -> (Option<f64>, Option<f64>) {
        if let Some(v) = self.snap_axis(axis, value, radius, self_id) {
            return (Some(v), Some(v));
        }
        if let Some(extent) = self.snap_extent(axis, (value - fixed).abs(), radius * 0.6, self_id) {
            let sign = if value >= fixed { 1. } else { -1. };
            return (Some(fixed + sign * extent), None);
        }
        (self.grid_value(axis, value), None)
    }

    /// Scene for moving the objects `moving`: targets are all other objects (connection points and frames,
    /// handwriting does not count); `snap_move` aligns the moved selection to them. Build once per gesture.
    pub fn for_move(elements: &[Element], moving: &[String]) -> Self {
        let is_moving = |e: &Element| e.id().is_some_and(|id| moving.iter().any(|m| m == id));
        let mut scene = Self::build(elements.iter().filter(|e| !is_moving(e)));
        scene.boxes = elements
            .iter()
            .filter(|e| !is_moving(e))
            .filter(|e| {
                !matches!(
                    e,
                    Element::Stroke(_) | Element::Comment(_) | Element::Unknown(_)
                )
            })
            .filter_map(crate::selection::bounds)
            .filter(|b| b.is_valid())
            .collect();
        scene.gaps_x = gaps(&scene.boxes, 0);
        scene.gaps_y = gaps(&scene.boxes, 1);
        let group: Vec<&Element> = elements.iter().filter(|e| is_moving(e)).collect();
        let (anchors, pins) = own_points(group.iter().copied());
        scene.moving = crate::geom::union_bounds(group.iter().copied()).map(|bounds| MoveInfo {
            bounds,
            anchors,
            pins,
        });
        scene
    }

    /// Connection points that attract (x/y pairs), for showing them while snapping.
    pub fn pin_targets(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.pins
            .iter()
            .flat_map(|s| s.points.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])))
    }

    /// Connection points of the moved components, before the move.
    pub fn moving_pins(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.moving
            .iter()
            .filter(|m| m.pins)
            .flat_map(|m| m.anchors.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])))
    }

    /// Nearest target for the point: a connection point first, otherwise any anchor.
    fn nearest_target(
        &self,
        x: f64,
        y: f64,
        radius: f64,
        self_id: Option<&str>,
    ) -> Option<(f64, f64)> {
        [&self.pins, &self.sets].into_iter().find_map(|sets| {
            nearest(
                x,
                y,
                sets.iter()
                    .filter(|s| self_id.is_none_or(|id| s.id != id))
                    .map(|s| s.points.as_slice()),
                radius,
            )
        })
    }

    /// Displacement that brings one of the points onto the body of a line (a component's pin onto a wire).
    fn onto_segment(&self, points: &[f64], delta: (f64, f64), radius: f64) -> Option<(f64, f64)> {
        // (distance, point on the line, own point)
        let mut best: Option<(f64, [f64; 2], [f64; 2])> = None;
        for p in points.as_chunks::<2>().0 {
            let at = (p[0] + delta.0, p[1] + delta.1);
            for s in &self.segments {
                let (d, q, _) = on_segment(at.0, at.1, &s.s);
                if d <= radius * 0.7 && best.is_none_or(|(b, _, _)| d < b) {
                    let (gx, gy) = self.on_line_grid(&s.s, q);
                    best = Some((d, [gx, gy], [p[0], p[1]]));
                }
            }
        }
        best.map(|(_, q, p)| (q[0] - p[0], q[1] - p[1]))
    }

    /// Targets for wires: shapes only, so handwriting costs nothing and attracts nothing.
    pub fn of_shapes(elements: &[Element]) -> Self {
        Self::build(elements.iter().filter(|e| matches!(e, Element::Shape(_))))
    }

    /// Is there a connection point, corner or line within reach of the point?
    pub fn connects(&self, x: f64, y: f64, radius: f64) -> bool {
        self.nearest_target(x, y, radius, None).is_some()
            || self
                .segments
                .iter()
                .any(|s| on_segment(x, y, &s.s).0 <= radius * 0.7)
    }

    /// Does the point lie in the middle of a line, away from its ends and from every anchor (a branch)?
    pub fn on_body(&self, x: f64, y: f64) -> bool {
        self.nearest_target(x, y, 0.5, None).is_none()
            && self.segments.iter().any(|s| {
                let (d, _, _) = on_segment(x, y, &s.s);
                d < 0.05
                    && (x - s.s[0]).hypot(y - s.s[1]) > 0.5
                    && (x - s.s[2]).hypot(y - s.s[3]) > 0.5
            })
    }

    /// Connects a drawn wire, given as the chain of its corner points (two for a straight line): both ends go onto
    /// a connection point, corner or line nearby, and segments that are nearly level or upright become exactly so,
    /// following the connected ends. `false` (and nothing changed) if neither end finds anything to connect to.
    pub fn connect_wire(&self, chain: &mut [[f64; 2]], radius: f64) -> bool {
        let n = chain.len();
        if n < 2 || !radius.is_finite() || radius <= 0. {
            return false;
        }
        // Per segment the coordinate its two points share: x for upright, y for level ones.
        let shared: Vec<Option<usize>> = chain
            .windows(2)
            .map(|w| {
                let (dx, dy) = ((w[1][0] - w[0][0]).abs(), (w[1][1] - w[0][1]).abs());
                if dy <= dx * LEVEL {
                    Some(1)
                } else if dx <= dy * LEVEL {
                    Some(0)
                } else {
                    None
                }
            })
            .collect();
        let ends: Vec<Option<[f64; 2]>> = [(0, 0), (n - 1, n - 2)]
            .into_iter()
            .map(|(end, segment)| {
                let [x, y] = chain[end];
                if let Some(hit) = self.nearest_target(x, y, radius, None) {
                    return Some([hit.0, hit.1]);
                }
                let mut best: Option<(f64, [f64; 2])> = None;
                for s in &self.segments {
                    let (d, q, _) = on_segment(x, y, &s.s);
                    if d > radius * 0.7 || best.is_some_and(|(b, _)| b <= d) {
                        continue;
                    }
                    // A level or upright wire keeps its direction and meets the line there.
                    let crossing = shared[segment].and_then(|axis| {
                        let at = chain[if end == 0 { 1 } else { n - 2 }][axis];
                        let span = s.s[axis + 2] - s.s[axis];
                        let t = (at - s.s[axis]) / span;
                        (span.abs() > 1e-9 && (0. ..=1.).contains(&t) && n == 2)
                            .then(|| {
                                [
                                    s.s[0] + t * (s.s[2] - s.s[0]),
                                    s.s[1] + t * (s.s[3] - s.s[1]),
                                ]
                            })
                            .filter(|c| (c[0] - x).hypot(c[1] - y) <= radius)
                    });
                    let on_line = crossing.unwrap_or_else(|| {
                        let (gx, gy) = self.on_line_grid(&s.s, q);
                        [gx, gy]
                    });
                    best = Some((d, on_line));
                }
                best.map(|(_, q)| q)
            })
            .collect();
        if ends.iter().all(Option::is_none) {
            return false;
        }
        for point in chain.iter_mut().take(n - 1).skip(1) {
            let (x, y) = self.grid_point(point[0], point[1]);
            *point = [x, y];
        }
        for (end, hit) in [0, n - 1].into_iter().zip(&ends) {
            if let Some(hit) = hit {
                chain[end] = *hit;
            }
        }
        if n == 2 {
            // One end connected: the other one follows it. Both connected: they stay where they connect.
            if let Some(axis) = shared[0] {
                match (ends[0], ends[1]) {
                    (Some(a), None) => chain[1][axis] = a[axis],
                    (None, Some(b)) => chain[0][axis] = b[axis],
                    _ => {}
                }
            }
            return true;
        }
        // Inner corners follow their neighbours, from the start and then from the end.
        for i in 0..n - 2 {
            if let Some(axis) = shared[i] {
                chain[i + 1][axis] = chain[i][axis];
            }
        }
        for i in (1..n - 1).rev() {
            if let Some(axis) = shared[i] {
                if i + 1 == n - 1 || shared[i - 1] != Some(axis) {
                    chain[i][axis] = chain[i + 1][axis];
                }
            }
        }
        true
    }

    /// A nearly level or upright line with exactly one end on a connection point lines up with that point.
    fn level_with_pin(&self, line: &mut [f64]) {
        let on_pin: Vec<bool> = [0, 2]
            .into_iter()
            .map(|i| {
                self.pin_targets()
                    .any(|(x, y)| (x - line[i]).hypot(y - line[i + 1]) < 1e-6)
            })
            .collect();
        if on_pin[0] == on_pin[1] {
            return;
        }
        let (pin, free) = if on_pin[0] { (0, 2) } else { (2, 0) };
        let (dx, dy) = ((line[2] - line[0]).abs(), (line[3] - line[1]).abs());
        if dy <= dx * LEVEL {
            line[free + 1] = line[pin + 1];
        } else if dx <= dy * LEVEL {
            line[free] = line[pin];
        }
    }

    /// Displacement that puts the leftmost (then topmost) connection point of `group` on the grid.
    pub fn pins_onto_grid(&self, group: &[Element]) -> Option<(f64, f64)> {
        let (points, pins) = own_points(group.iter());
        let first = points
            .as_chunks::<2>()
            .0
            .iter()
            .min_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])))?;
        let (x, y) = self.grid_point(first[0], first[1]);
        (pins && self.grid > 0.).then(|| (x - first[0], y - first[1]))
    }

    /// Aligns the displacement `delta` of the moved selection (see `for_move`) to other objects: first
    /// connection points snap to connection points (snippets connect), otherwise edges and centers of the frame per
    /// axis snap to edges, centers and connection points of other objects (guide line). Returns the corrected
    /// displacement, `None` if nothing snaps.
    pub fn snap_move(&self, delta: (f64, f64), radius: f64) -> Option<((f64, f64), SnapHint)> {
        let info = self.moving.as_ref()?;
        if !delta.0.is_finite() || !delta.1.is_finite() || !radius.is_finite() || radius <= 0. {
            return None;
        }
        let (dx, dy) = delta;
        let mut best: Option<((f64, f64), (f64, f64))> = None;
        let mut distance = radius;
        for p in info.anchors.as_chunks::<2>().0 {
            let hit = self.nearest_target(p[0] + dx, p[1] + dy, distance, None);
            if let Some(hit) = hit {
                distance = (hit.0 - p[0] - dx).hypot(hit.1 - p[1] - dy);
                best = Some(((hit.0 - p[0], hit.1 - p[1]), hit));
            }
        }
        if let Some((snapped, point)) = best {
            return Some((
                snapped,
                SnapHint {
                    point: Some(point),
                    ..Default::default()
                },
            ));
        }
        if info.pins {
            if let Some(snapped) = self.onto_segment(&info.anchors, delta, radius) {
                return Some((snapped, SnapHint::default()));
            }
        }
        // Components line up by their pins on the grid, not by the edges of their drawing.
        let near = if info.pins { -1. } else { radius * 0.6 };
        let b = info.bounds;
        let (cx, cy) = b.center();
        let centers = self.guides == Guides::Centers;
        let x_targets = self
            .boxes
            .iter()
            .flat_map(|o| {
                if centers {
                    vec![o.center().0]
                } else {
                    vec![o.l, o.center().0, o.r]
                }
            })
            .chain(
                self.sets
                    .iter()
                    .filter(|_| !centers)
                    .flat_map(|s| s.points.as_chunks::<2>().0.iter().map(|p| p[0])),
            );
        let y_targets = self
            .boxes
            .iter()
            .flat_map(|o| {
                if centers {
                    vec![o.center().1]
                } else {
                    vec![o.t, o.center().1, o.b]
                }
            })
            .chain(
                self.sets
                    .iter()
                    .filter(|_| !centers)
                    .flat_map(|s| s.points.as_chunks::<2>().0.iter().map(|p| p[1])),
            );
        // Guide lines: all edges and centers, only the centers (easy to hit), or none.
        let (mine_x, mine_y) = if centers {
            (vec![cx + dx], vec![cy + dy])
        } else {
            (
                vec![b.l + dx, cx + dx, b.r + dx],
                vec![b.t + dy, cy + dy, b.b + dy],
            )
        };
        let off = self.guides == Guides::Off;
        let sx = (!off)
            .then(|| nearest_value(mine_x, x_targets, near))
            .flatten();
        let sy = (!off)
            .then(|| nearest_value(mine_y, y_targets, near))
            .flatten();
        // Where no edge snaps: the same gap as between other objects, otherwise the grid. On the grid lies the
        // leftmost (then topmost) connection point, so that wires stay on the lines; without connection points the
        // left/top edge of the frame (which includes half the stroke width).
        let (gx, gy) = info
            .anchors
            .as_chunks::<2>()
            .0
            .iter()
            .min_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])))
            .map_or((b.l, b.t), |p| (p[0], p[1]));
        let moved = crate::geom::Bounds {
            l: b.l + dx,
            t: b.t + dy,
            r: b.r + dx,
            b: b.b + dy,
        };
        let adjust_x = sx.map(|v| v.0).or_else(|| {
            self.spacing(0, moved, near)
                .or_else(|| self.grid_value(0, gx + dx).map(|g| g - gx - dx))
        });
        let adjust_y = sy.map(|v| v.0).or_else(|| {
            self.spacing(1, moved, near)
                .or_else(|| self.grid_value(1, gy + dy).map(|g| g - gy - dy))
        });
        if adjust_x.is_none() && adjust_y.is_none() {
            return None;
        }
        Some((
            (dx + adjust_x.unwrap_or(0.), dy + adjust_y.unwrap_or(0.)),
            SnapHint {
                point: None,
                guide_x: sx.map(|v| v.1),
                guide_y: sy.map(|v| v.1),
            },
        ))
    }

    /// Displacement along `axis` so the gap between the moved frame and another object becomes as large as a
    /// gap between other objects (equal spacing, e.g. evenly distributed components).
    fn spacing(&self, axis: usize, moving: crate::geom::Bounds, near: f64) -> Option<f64> {
        let gaps = if axis == 0 {
            &self.gaps_x
        } else {
            &self.gaps_y
        };
        if gaps.is_empty() {
            return None;
        }
        let (lo, hi, cross_lo, cross_hi) = if axis == 0 {
            (moving.l, moving.r, moving.t, moving.b)
        } else {
            (moving.t, moving.b, moving.l, moving.r)
        };
        let mut best: Option<f64> = None;
        for o in &self.boxes {
            let (o_lo, o_hi, o_cross_lo, o_cross_hi) = if axis == 0 {
                (o.l, o.r, o.t, o.b)
            } else {
                (o.t, o.b, o.l, o.r)
            };
            if o_cross_lo >= cross_hi || o_cross_hi <= cross_lo {
                continue;
            }
            for gap in gaps {
                for adjust in [o_hi + gap - lo, o_lo - gap - hi] {
                    if adjust.abs() <= near && best.is_none_or(|b| adjust.abs() < b.abs()) {
                        best = Some(adjust);
                    }
                }
            }
        }
        best
    }
    pub fn snap_group(&self, group: &[Element], radius: f64) -> Option<(f64, f64)> {
        if !radius.is_finite() || radius <= 0. {
            return None;
        }
        let mut best = None;
        let mut distance = radius;
        let (own, pins) = own_points(group.iter());
        for point in own.as_chunks::<2>().0 {
            if let Some(hit) = self.nearest_target(point[0], point[1], distance, None) {
                distance = (hit.0 - point[0]).hypot(hit.1 - point[1]);
                best = Some((hit.0 - point[0], hit.1 - point[1]));
            }
        }
        best.or_else(|| {
            pins.then(|| self.onto_segment(&own, (0., 0.), radius))
                .flatten()
        })
    }
    /// Leans the moved end `m` of a line against other lines (with no connection point nearby):
    /// 1. attach to a nearby line; if the new line is almost perpendicular to it (8°), exactly perpendicular from
    ///    the fixed end (T junction, 90°);
    /// 2. otherwise align the direction parallel or perpendicular to lines that touch the fixed or the moved end
    ///    (6°).
    fn align_line(
        &self,
        out: &mut [f64],
        m: usize,
        radius: f64,
        self_id: Option<&str>,
    ) -> Option<(f64, f64)> {
        let f = 1 - m;
        let (fx, fy) = (out[f * 2], out[f * 2 + 1]);
        let (mx, my) = (out[m * 2], out[m * 2 + 1]);
        let len = (mx - fx).hypot(my - fy);
        if len < 6. {
            return None;
        }
        let angle = (my - fy).atan2(mx - fx);
        let segs: Vec<&[f64; 4]> = self
            .segments
            .iter()
            .filter(|s| Some(s.id.as_str()) != self_id)
            .map(|s| &s.s)
            .collect();
        let half_turn = std::f64::consts::PI;
        // Angular distance between two directions as lines (0 .. 90°).
        let line_gap = |a: f64, b: f64| {
            let d = (a - b).rem_euclid(half_turn);
            d.min(half_turn - d)
        };
        // 1. Attach: nearest line that the moved end almost touches.
        let mut hit: Option<(f64, (f64, f64), &[f64; 4])> = None;
        for &s in &segs {
            let (d, q, _) = on_segment(mx, my, s);
            if d <= radius * 0.7 && hit.is_none_or(|(best, _, _)| d < best) {
                hit = Some((d, q, s));
            }
        }
        if let Some((_, q, seg)) = hit {
            let seg_angle = (seg[3] - seg[1]).atan2(seg[2] - seg[0]);
            let perpendicular = std::f64::consts::FRAC_PI_2;
            if (line_gap(angle, seg_angle) - perpendicular).abs() < 8_f64.to_radians() {
                // Foot of the perpendicular from the fixed end onto the line's straight line.
                let (ux, uy) = (seg_angle.cos(), seg_angle.sin());
                let along = (mx - fx) * ux + (my - fy) * uy;
                let _ = along;
                let t = (q.0 - fx) * ux + (q.1 - fy) * uy;
                let foot = (fx + t * ux, fy + t * uy);
                // Only if the foot lies near the attachment spot (otherwise do not jump).
                if (foot.0 - q.0).hypot(foot.1 - q.1) <= radius * 1.5 {
                    out[m * 2] = foot.0;
                    out[m * 2 + 1] = foot.1;
                    return Some(foot);
                }
            }
            let q = self.on_line_grid(seg, q);
            out[m * 2] = q.0;
            out[m * 2 + 1] = q.1;
            return Some(q);
        }
        // 2. Direction: parallel or perpendicular to touched lines.
        let mut best: Option<(f64, f64)> = None;
        for s in &segs {
            let touching =
                on_segment(fx, fy, s).0 <= radius || on_segment(mx, my, s).0 <= radius * 1.5;
            if !touching {
                continue;
            }
            let seg_angle = (s[3] - s[1]).atan2(s[2] - s[0]);
            for k in 0..4 {
                let target = seg_angle + k as f64 * std::f64::consts::FRAC_PI_2;
                let gap = {
                    let d = (angle - target + half_turn * 2.).rem_euclid(half_turn * 2.);
                    d.min(half_turn * 2. - d)
                };
                if gap < 6_f64.to_radians() && best.is_none_or(|(g, _)| gap < g) {
                    best = Some((gap, target));
                }
            }
        }
        if let Some((_, target)) = best {
            (out[m * 2], out[m * 2 + 1]) = polar(fx, fy, len, target);
        }
        None
    }

    /// Nearest x (`axis` 0) or y value (1) of an edge or corner of other shapes within reach.
    fn snap_axis(
        &self,
        axis: usize,
        value: f64,
        radius: f64,
        self_id: Option<&str>,
    ) -> Option<f64> {
        let near = radius * 0.6;
        let mut best: Option<(f64, f64)> = None;
        let mut consider = |v: f64| {
            let d = (v - value).abs();
            if d <= near && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, v));
            }
        };
        for set in self.sets.iter().filter(|s| Some(s.id.as_str()) != self_id) {
            for p in set.points.as_chunks::<2>().0 {
                consider(p[axis]);
            }
        }
        for s in self
            .segments
            .iter()
            .filter(|s| Some(s.id.as_str()) != self_id)
        {
            consider(s.s[axis]);
            consider(s.s[axis + 2]);
        }
        best.map(|(_, v)| v)
    }

    /// Shape with frame handles (rectangle, triangle, diamond, star, unrotated ellipse); `delta` is the displacement of
    /// the handle. The moved corner of the frame snaps as when drawing it out, an edge handle only on its axis
    /// (frame = outline of the shape, without stroke width). `None` if nothing snaps or the shape does not fit.
    pub fn refine_frame_grip(
        &self,
        shape: &Shape,
        grip: ShapeGrip,
        delta: [f64; 2],
        radius: f64,
        min_size: f64,
    ) -> Option<(Shape, SnapHint)> {
        let boxed = match shape.k.as_str() {
            "RECT" | "DIAMOND" | "STAR" | "ELLIPSE" => true,
            "POLY" => shape.p.len() == 6,
            _ => false,
        };
        // Like `shape_grips`: only the ellipse has its own axis, all other frames are horizontal.
        let axis = if shape.k == "ELLIPSE" {
            crate::geom::frame_axis(shape)
        } else {
            [1., 0.]
        };
        if !boxed || radius <= 0. || (axis[0] - 1.).abs() > 1e-6 || axis[1].abs() > 1e-6 {
            return None;
        }
        let direction = grip.direction();
        let preview = grip.resize(shape, delta, min_size)?;
        let outline = crate::geom::shape_points(&preview.k, &preview.p, preview.w);
        let (mut l, mut r) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut t, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
        for q in outline.as_chunks::<3>().0 {
            l = l.min(q[0]);
            r = r.max(q[0]);
            t = t.min(q[1]);
            b = b.max(q[1]);
        }
        if ![l, r, t, b].iter().all(|v| v.is_finite()) {
            return None;
        }
        let side = |d: f64| (d.abs() > 0.5).then_some(d > 0.);
        let (sx, sy) = (side(direction[0]), side(direction[1]));
        let mut hint = SnapHint::default();
        let (mut ddx, mut ddy) = (0., 0.);
        let id = Some(shape.id.as_str());
        match (sx, sy) {
            (Some(px), Some(py)) => {
                let (x, y) = (if px { r } else { l }, if py { b } else { t });
                let mut out = [if px { l } else { r }, if py { t } else { b }, x, y];
                hint = self.align_corner(&mut out, 1, radius, id);
                (ddx, ddy) = (out[2] - x, out[3] - y);
            }
            (Some(px), None) => {
                let x = if px { r } else { l };
                let (value, guide) = self.edge_value(0, x, if px { l } else { r }, radius, id);
                hint.guide_x = guide;
                ddx = value.map_or(0., |v| v - x);
            }
            (None, Some(py)) => {
                let y = if py { b } else { t };
                let (value, guide) = self.edge_value(1, y, if py { t } else { b }, radius, id);
                hint.guide_y = guide;
                ddy = value.map_or(0., |v| v - y);
            }
            (None, None) => return None,
        }
        if ddx == 0. && ddy == 0. && hint == SnapHint::default() {
            return None;
        }
        // The same scaling with the correction: the anchor stays, the minimum size still applies.
        let snapped = grip.resize(shape, [delta[0] + ddx, delta[1] + ddy], min_size)?;
        Some((snapped, hint))
    }

    /// When drawing out a shape via its frame (triangle, ellipse, diamond, star): the dragged corner `end` snaps
    /// per axis to edges and corners of other shapes, otherwise to the body of a slanted edge. Unlike
    /// `refine_hint` without the square lock; `None` if nothing snaps.
    pub fn refine_drag_box(
        &self,
        start: (f64, f64),
        end: (f64, f64),
        radius: f64,
    ) -> Option<((f64, f64), SnapHint)> {
        if ![start.0, start.1, end.0, end.1, radius]
            .iter()
            .all(|v| v.is_finite())
            || radius <= 0.
        {
            return None;
        }
        let mut out = [start.0, start.1, end.0, end.1];
        let hint = self.align_corner(&mut out, 1, radius, None);
        let changed = (out[2], out[3]) != end;
        (changed || hint != SnapHint::default()).then_some(((out[2], out[3]), hint))
    }

    /// Rectangle: the moved corner snaps each axis separately to edges and corners of other shapes (guide line),
    /// otherwise to the body of a slanted edge.
    fn align_corner(
        &self,
        out: &mut [f64],
        m: usize,
        radius: f64,
        self_id: Option<&str>,
    ) -> SnapHint {
        let mut hint = SnapHint::default();
        let f = 1 - m;
        let (cx, cy) = (out[m * 2], out[m * 2 + 1]);
        let (fx, fy) = (out[f * 2], out[f * 2 + 1]);
        let segs: Vec<&[f64; 4]> = self
            .segments
            .iter()
            .filter(|s| Some(s.id.as_str()) != self_id)
            .map(|s| &s.s)
            .collect();
        // Edge or corner of other shapes, otherwise the same width/height, otherwise the grid.
        let (vx, gx) = self.edge_value(0, cx, fx, radius, self_id);
        let (vy, gy) = self.edge_value(1, cy, fy, radius, self_id);
        if gx.is_some() || gy.is_some() {
            let (nx, ny) = (vx.unwrap_or(cx), vy.unwrap_or(cy));
            out[m * 2] = nx;
            out[m * 2 + 1] = ny;
            hint.guide_x = gx;
            hint.guide_y = gy;
            if gx.is_some() && gy.is_some() {
                hint.point = Some((nx, ny));
            }
            return hint;
        }
        let mut hit: Option<(f64, (f64, f64))> = None;
        for s in &segs {
            let (d, q, _) = on_segment(cx, cy, s);
            if d <= radius * 0.7 && hit.is_none_or(|(b, _)| d < b) {
                hit = Some((d, q));
            }
        }
        if let Some((_, q)) = hit {
            out[m * 2] = q.0;
            out[m * 2 + 1] = q.1;
            hint.point = Some(q);
            return hint;
        }
        out[m * 2] = vx.unwrap_or(cx);
        out[m * 2 + 1] = vy.unwrap_or(cy);
        hint
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refine(
        &self,
        k: &str,
        ctrl: &[f64],
        radius: f64,
        self_id: Option<&str>,
        moving: usize,
        shift: bool,
    ) -> Result<Vec<f64>, String> {
        self.refine_hint(k, ctrl, radius, self_id, moving, shift)
            .map(|(out, _)| out)
    }

    /// Like `refine`, plus snap point and guide lines so the UI can show the snapping.
    #[allow(clippy::too_many_arguments)]
    pub fn refine_hint(
        &self,
        k: &str,
        ctrl: &[f64],
        radius: f64,
        self_id: Option<&str>,
        moving: usize,
        shift: bool,
    ) -> Result<(Vec<f64>, SnapHint), String> {
        if !radius.is_finite() || radius < 0. {
            return Err("Ungültiger Fangradius.".into());
        }
        let mut out = lock_with(k, ctrl, moving, !self.angles_off)?;
        let mut hint = SnapHint::default();
        let sets: Vec<_> = self
            .sets
            .iter()
            .filter(|s| Some(s.id.as_str()) != self_id)
            .map(|s| s.points.as_slice())
            .collect();
        if line(k) {
            let (m, f) = (moving, 1 - moving);
            // Connection points (ends, corners, centers of other shapes) take precedence, for both ends.
            let mut anchored = false;
            for e in [m, f] {
                if let Some(hit) = self.nearest_target(out[e * 2], out[e * 2 + 1], radius, self_id)
                {
                    out[e * 2] = hit.0;
                    out[e * 2 + 1] = hit.1;
                    if e == m {
                        anchored = true;
                        hint.point = Some(hit);
                    }
                }
            }
            if !anchored {
                let before = (out[m * 2], out[m * 2 + 1]);
                hint.point = self.align_line(&mut out, m, radius, self_id);
                if hint.point.is_none() && before == (out[m * 2], out[m * 2 + 1]) {
                    // Nothing leaned against: align the free end to edges and corners of other shapes (guide line),
                    // without leaving a 0°, 45° or 90° direction again.
                    let (dx, dy) = (out[m * 2] - out[f * 2], out[m * 2 + 1] - out[f * 2 + 1]);
                    let horizontal = dy.abs() < 1e-6;
                    let vertical = dx.abs() < 1e-6;
                    let diagonal = (dx.abs() - dy.abs()).abs() < 1e-6;
                    let (mx, my) = (out[m * 2], out[m * 2 + 1]);
                    let (fx, fy) = (out[f * 2], out[f * 2 + 1]);
                    let ox = (!vertical && !diagonal)
                        .then(|| self.snap_axis(0, mx, radius, self_id))
                        .flatten();
                    let oy = (!horizontal && !diagonal)
                        .then(|| self.snap_axis(1, my, radius, self_id))
                        .flatten();
                    let len = dx.hypot(dy);
                    let (nx, ny);
                    if ox.is_some() || oy.is_some() {
                        (nx, ny) = (ox.unwrap_or(mx), oy.unwrap_or(my));
                        hint.guide_x = ox;
                        hint.guide_y = oy;
                        if ox.is_some() && oy.is_some() {
                            hint.point = Some((nx, ny));
                        }
                    } else if let Some(target) = self.snap_length(len, radius * 0.6, self_id) {
                        // As long as another line, the direction stays (also 0°/45°/90°).
                        (nx, ny) = (fx + dx / len * target, fy + dy / len * target);
                    } else {
                        let gx = (!vertical && !diagonal)
                            .then(|| self.grid_value(0, mx))
                            .flatten();
                        let gy = (!horizontal && !diagonal)
                            .then(|| self.grid_value(1, my))
                            .flatten();
                        (nx, ny) = (gx.unwrap_or(mx), gy.unwrap_or(my));
                    }
                    if (nx - fx).hypot(ny - fy) >= 6. {
                        out[m * 2] = nx;
                        out[m * 2 + 1] = ny;
                    } else {
                        hint = SnapHint::default();
                    }
                }
            }
            if out.len() >= 4 {
                self.level_with_pin(&mut out);
            }
        } else if k == "RECT" && !shift && out.len() == 4 && moving < 2 {
            hint = self.align_corner(&mut out, moving, radius, self_id);
        } else if shift {
            let own = anchors(k, &out).ok_or("Ungültige Form.")?;
            let mut distance = radius;
            let mut delta = None;
            for point in own.as_chunks::<2>().0 {
                if let Some(hit) = nearest(point[0], point[1], sets.iter().copied(), distance) {
                    distance = (hit.0 - point[0]).hypot(hit.1 - point[1]);
                    delta = Some((hit.0 - point[0], hit.1 - point[1]));
                }
            }
            if let Some((dx, dy)) = delta {
                for point in out.as_chunks_mut::<2>().0 {
                    point[0] += dx;
                    point[1] += dy;
                }
                hint.point = Some((own[0] + dx, own[1] + dy));
            }
        }
        Ok((out, hint))
    }
}
pub fn snap_group(group: &[Element], others: &[Element], radius: f64) -> Option<(f64, f64)> {
    Scene::new(others).snap_group(group, radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(id: &str, k: &str, p: &[f64]) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "f", "id": id, "k": k, "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": p
        }))
        .unwrap()
    }

    fn stroke(id: &str, p: &[f64]) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "s", "id": id, "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": p
        }))
        .unwrap()
    }

    #[test]
    fn handwriting_does_not_attract_but_straight_strokes_do() {
        // Curvy writing: no anchor.
        let wave: Vec<f64> = (0..20)
            .flat_map(|i| [i as f64 * 5., (i as f64 * 0.7).sin() * 12., 1.])
            .collect();
        assert!(element_anchors(&stroke("w", &wave)).is_none());
        // Short stroke (letter): no anchor.
        assert!(element_anchors(&stroke("s", &[0., 0., 1., 10., 0., 1., 20., 0., 1.])).is_none());
        // Long straight line: anchors at both ends.
        let line: Vec<f64> = (0..11).flat_map(|i| [i as f64 * 10., 0., 1.]).collect();
        assert_eq!(element_anchors(&stroke("l", &line)).unwrap().len(), 4);
    }

    #[test]
    fn a_line_drawn_from_another_line_snaps_to_exactly_90_degrees() {
        let scene = Scene::new(&[shape("a", "LINE", &[0., 0., 100., 0.])]);
        // From the middle of the line almost perpendicularly down (87.6°).
        let out = scene
            .refine("LINE", &[50., 0., 52., 60.], 16., None, 1, false)
            .unwrap();
        assert!((out[2] - 50.).abs() < 1e-6, "senkrecht: {out:?}");
        // Free in the air, only the fixed end lies on the line: direction perpendicular to the line.
        let out = scene
            .refine("LINE", &[50., 0., 53., 90.], 16., None, 1, false)
            .unwrap();
        assert!((out[2] - 50.).abs() < 1e-6, "Richtung: {out:?}");
        // Far away from every line everything stays as it is.
        let far = scene
            .refine("LINE", &[50., 200., 120., 300.], 16., None, 1, false)
            .unwrap();
        assert_eq!(far, vec![50., 200., 120., 300.]);
    }

    #[test]
    fn the_free_end_attaches_to_the_body_of_a_line() {
        let scene = Scene::new(&[shape("a", "LINE", &[0., 0., 100., 0.])]);
        // End just above the line, from far bottom left: attaches (T junction).
        let out = scene
            .refine("LINE", &[20., 80., 60., 4.], 16., None, 1, false)
            .unwrap();
        assert!((out[3]).abs() < 1e-6, "liegt auf der Linie: {out:?}");
    }

    #[test]
    fn endpoints_still_win_over_the_body() {
        let scene = Scene::new(&[shape("a", "LINE", &[0., 0., 100., 0.])]);
        let out = scene
            .refine("LINE", &[40., 80., 98., 3.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (100., 0.));
    }

    #[test]
    fn a_rectangle_corner_snaps_to_edges_and_shows_guides() {
        let scene = Scene::new(&[shape("a", "RECT", &[100., 100., 200., 160.])]);
        // Corner just beside the right edge (x = 200), y far from all values: only x snaps.
        let (out, hint) = scene
            .refine_hint("RECT", &[20., 20., 204., 60.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (200., 60.));
        assert_eq!(hint.guide_x, Some(200.));
        assert_eq!(hint.guide_y, None);
        assert_eq!(hint.point, None);
        // Both axes near a corner: snap point.
        let (out, hint) = scene
            .refine_hint("RECT", &[20., 20., 196., 163.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (200., 160.));
        assert_eq!(hint.point, Some((200., 160.)));
        // Far away: everything stays.
        let (out, hint) = scene
            .refine_hint("RECT", &[20., 20., 60., 70.], 16., None, 1, false)
            .unwrap();
        assert_eq!(out, vec![20., 20., 60., 70.]);
        assert_eq!(hint, SnapHint::default());
    }

    #[test]
    fn a_rectangle_corner_attaches_to_a_slanted_edge() {
        let scene = Scene::new(&[shape("a", "LINE", &[0., 200., 200., 0.])]);
        let (out, hint) = scene
            .refine_hint("RECT", &[10., 10., 103., 103.], 16., None, 1, false)
            .unwrap();
        assert!(((out[2] + out[3]) - 200.).abs() < 1e-6, "{out:?}");
        assert!(hint.point.is_some());
    }

    #[test]
    fn line_snaps_report_their_point() {
        let scene = Scene::new(&[shape("a", "LINE", &[0., 0., 100., 0.])]);
        let (_, hint) = scene
            .refine_hint("LINE", &[40., 80., 98., 3.], 16., None, 1, false)
            .unwrap();
        assert_eq!(hint.point, Some((100., 0.)));
        let (_, hint) = scene
            .refine_hint("LINE", &[20., 80., 60., 4.], 16., None, 1, false)
            .unwrap();
        assert!(hint.point.is_some());
    }

    fn drag_grip(shape: &Shape, index: usize, delta: [f64; 2]) -> Option<(Shape, SnapHint)> {
        let scene = Scene::new(&[shape_el("o", "RECT", &[300., 100., 400., 160.])]);
        let grip = crate::object_touch::shape_grips(shape)[index];
        scene.refine_frame_grip(shape, grip, delta, 16., 8.)
    }

    fn shape_el(id: &str, k: &str, p: &[f64]) -> Element {
        shape(id, k, p)
    }

    fn model_shape(id: &str, k: &str, p: &[f64]) -> Shape {
        let Element::Shape(s) = shape(id, k, p) else {
            unreachable!()
        };
        s
    }

    #[test]
    fn frame_grips_snap_corner_and_side_of_every_boxed_shape() {
        // Rectangle, right edge handle (index 5): x snaps to the edge 300.
        let rect = model_shape("r", "RECT", &[20., 20., 200., 70.]);
        let (out, hint) = drag_grip(&rect, 5, [97., 0.]).expect("rastet ein");
        assert_eq!(out.p, vec![20., 20., 300., 70.]);
        assert_eq!(hint.guide_x, Some(300.));
        // Far away: nothing.
        assert!(drag_grip(&rect, 5, [40., 0.]).is_none());
        // Bottom right corner handle (index 2): corner (300, 160).
        let (out, hint) = drag_grip(&rect, 2, [97., 87.]).expect("rastet ein");
        assert_eq!(out.p, vec![20., 20., 300., 160.]);
        assert_eq!(hint.point, Some((300., 160.)));
        // Triangle (apex at the top, base at the bottom): the right frame snaps, the anchor on the left stays.
        let tri = model_shape("t", "POLY", &[110., 20., 200., 70., 20., 70.]);
        let (out, _) = drag_grip(&tri, 5, [97., 0.]).expect("Dreieck rastet ein");
        assert!((out.p[2] - 300.).abs() < 1e-6, "{:?}", out.p);
        assert_eq!(out.p[4], 20.);
        // Ellipse: center and axis points move with the frame.
        let ellipse = model_shape("e", "ELLIPSE", &[110., 45., 200., 45., 110., 70.]);
        let (out, hint) = drag_grip(&ellipse, 5, [97., 0.]).expect("Ellipse rastet ein");
        assert_eq!(hint.guide_x, Some(300.));
        assert!((out.p[2] - 300.).abs() < 1e-6, "{:?}", out.p);
        // Rotated ellipse: touch nothing.
        let turned = model_shape("t", "ELLIPSE", &[110., 45., 150., 85., 70., 85.]);
        assert!(drag_grip(&turned, 5, [97., 0.]).is_none());
    }

    #[test]
    fn dragging_a_box_shape_snaps_the_corner_without_squaring() {
        let scene = Scene::new(&[shape("a", "RECT", &[300., 100., 400., 160.])]);
        let (end, hint) = scene
            .refine_drag_box((20., 20.), (297., 90.), 16.)
            .expect("rastet ein");
        assert_eq!(end, (300., 90.));
        assert_eq!(hint.guide_x, Some(300.));
        // Almost square stays unchanged (no square lock).
        assert!(
            scene
                .refine_drag_box((20., 20.), (200., 210.), 16.)
                .is_none()
        );
    }

    fn image(id: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "i", "id": id, "file": "a.png", "x": x, "y": y, "w": w, "h": h
        }))
        .unwrap()
    }

    #[test]
    fn moving_objects_snap_edges_and_centers_to_other_objects() {
        let elements = [
            image("m", 20., 20., 40., 40.),
            image("o", 100., 100., 100., 60.),
        ];
        let scene = Scene::for_move(&elements, &["m".to_string()]);
        // Left edge at 98 (target 100), bottom edge at 100 (target 100): both guide lines.
        let (delta, hint) = scene.snap_move((78., 40.), 16.).expect("rastet ein");
        assert_eq!(delta, (80., 40.));
        assert_eq!((hint.guide_x, hint.guide_y), (Some(100.), Some(100.)));
        assert_eq!(hint.point, None);
        // Center on center: x center 150 of the other object.
        let (delta, hint) = scene
            .snap_move((112., 300.), 16.)
            .expect("Mitte rastet ein");
        assert_eq!(delta, (110., 300.));
        assert_eq!((hint.guide_x, hint.guide_y), (Some(150.), None));
        // Far away: nothing.
        assert!(scene.snap_move((600., 600.), 16.).is_none());
    }

    #[test]
    fn guide_lines_can_be_limited_to_the_centers_or_switched_off() {
        let elements = [
            image("m", 20., 20., 40., 40.),
            image("o", 100., 100., 100., 60.),
        ];
        let scene = Scene::for_move(&elements, &["m".to_string()]);
        let centers = scene.clone().with_guides(Guides::Centers);
        let off = scene.with_guides(Guides::Off);
        // Edge on edge (left edge 98 next to 100): only the "all" mode snaps, the other two leave it alone.
        assert!(centers.snap_move((78., 40.), 16.).is_none());
        assert!(off.snap_move((78., 40.), 16.).is_none());
        // Center on center still snaps with "only centers" (x center 152 next to 150), not with "off".
        let (delta, hint) = centers.snap_move((112., 300.), 16.).expect("Mitte");
        assert_eq!(delta, (110., 300.));
        assert_eq!(hint.guide_x, Some(150.));
        assert!(off.snap_move((112., 300.), 16.).is_none());
        assert_eq!(Guides::from_setting(1), Guides::Centers);
        assert_eq!(Guides::from_setting(9), Guides::All);
    }

    #[test]
    fn moving_blocks_connect_their_anchor_points() {
        let elements = [
            shape("m", "RECT", &[20., 20., 60., 60.]),
            shape("o", "RECT", &[100., 100., 200., 160.]),
        ];
        let scene = Scene::for_move(&elements, &["m".to_string()]);
        // Corner (60, 60) lands at (98, 101): snaps to the corner (100, 100).
        let (delta, hint) = scene.snap_move((38., 41.), 16.).expect("verbunden");
        assert_eq!(delta, (40., 40.));
        assert_eq!(hint.point, Some((100., 100.)));
        // Handwriting is not a target.
        let with_ink = [
            shape("m", "RECT", &[20., 20., 60., 60.]),
            stroke("w", &[300., 300., 1., 330., 303., 1., 360., 297., 1.]),
        ];
        let scene = Scene::for_move(&with_ink, &["m".to_string()]);
        assert!(scene.snap_move((282., 282.), 16.).is_none());
    }

    #[test]
    fn a_free_line_end_aligns_to_edges_but_keeps_locked_directions() {
        let scene = Scene::new(&[shape("a", "RECT", &[100., 100., 200., 160.])]);
        // Slanted line, end x = 197 (edge 200), y far away: snaps on x.
        let (out, hint) = scene
            .refine_hint("LINE", &[20., 300., 197., 250.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (200., 250.));
        assert_eq!(hint.guide_x, Some(200.));
        // Horizontal line: y stays (lock), x snaps.
        let (out, _) = scene
            .refine_hint("LINE", &[20., 300., 197., 300.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (200., 300.));
        // Horizontal at y = 163: snapping y would leave the direction, so it stays off.
        let (out, hint) = scene
            .refine_hint("LINE", &[20., 163., 60., 163.], 16., None, 1, false)
            .unwrap();
        assert_eq!(out[3], 163.);
        assert_eq!(hint.guide_y, None);
    }

    #[test]
    fn nearly_horizontal_lines_are_exactly_horizontal() {
        let scene = Scene::new(&[]);
        for angle in [0.5_f64, 1.3, 2.0, 3.1] {
            let end_y = 100. + 300. * angle.to_radians().tan();
            let (out, _) = scene
                .refine_hint("LINE", &[10., 100., 310., end_y], 16., None, 1, false)
                .unwrap();
            assert_eq!(out[3], 100., "exakt waagrecht bei {angle}°");
            let (out, _) = scene
                .refine_hint(
                    "LINE",
                    &[10., 100., 10. + 300. * angle.to_radians().tan(), 400.],
                    16.,
                    None,
                    1,
                    false,
                )
                .unwrap();
            assert_eq!(out[2], 10., "exakt senkrecht bei {angle}°");
        }
    }

    #[test]
    fn the_angle_lock_can_be_switched_off_on_its_own() {
        let others = [shape("a", "RECT", &[100., 100., 200., 160.])];
        let drawn = [10., 100., 310., 100. + 300. * 1.3_f64.to_radians().tan()];
        // Off: the slightly slanted line stays as drawn.
        let (out, _) = Scene::new(&[])
            .with_angles(false)
            .refine_hint("LINE", &drawn, 16., None, 1, false)
            .unwrap();
        assert_eq!(out, drawn.to_vec());
        // The objects still attract without the angle lock: the corner snaps to the rectangle's edge.
        let (out, hint) = Scene::new(&others)
            .with_angles(false)
            .refine_hint("RECT", &[20., 20., 204., 60.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (200., 60.));
        assert_eq!(hint.guide_x, Some(200.));
    }

    #[test]
    fn the_objects_can_be_switched_off_while_angles_and_grid_stay() {
        let others = [shape("a", "RECT", &[100., 100., 200., 160.])];
        let scene = Scene::new(&others)
            .with_grid(10.)
            .with_targets(false, false);
        // No guide line at x = 200: the corner goes onto the grid (210, 60) instead.
        let (out, hint) = scene
            .refine_hint("RECT", &[20., 20., 213., 64.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (210., 60.));
        assert_eq!(hint, SnapHint::default());
        // The angle lock is a separate part and keeps working.
        let (out, _) = scene
            .refine_hint("LINE", &[10., 100., 310., 105.], 16., None, 1, false)
            .unwrap();
        assert_eq!(out[3], 100.);
    }

    #[test]
    fn connections_survive_when_only_objects_are_off() {
        let wire = shape("w", "LINE", &[0., 0., 100., 0.]);
        let with = Scene::new(std::slice::from_ref(&wire)).with_targets(false, true);
        let without = Scene::new(std::slice::from_ref(&wire)).with_targets(false, false);
        // Line bodies are connection targets for wires in schematic mode, not for plain drawing.
        assert!(with.connects(50., 4., 16.));
        assert!(!without.connects(50., 4., 16.));
    }

    #[test]
    fn rectangles_snap_to_the_same_size_as_another_shape() {
        let scene = Scene::new(&[shape("a", "RECT", &[500., 500., 600., 560.])]);
        // Other shape: 100 x 60. The new corner gives 97 x 63: snaps to 100 x 60, without a guide line.
        let (out, hint) = scene
            .refine_hint("RECT", &[20., 20., 117., 83.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (120., 80.));
        assert_eq!(hint, SnapHint::default());
        // Ellipse when drawing out as well.
        let (end, _) = scene
            .refine_drag_box((20., 20.), (117., 83.), 16.)
            .expect("gleiche Grösse");
        assert_eq!(end, (120., 80.));
    }

    #[test]
    fn free_line_ends_snap_to_the_length_of_another_line() {
        let scene = Scene::new(&[shape("a", "LINE", &[500., 500., 600., 500.])]);
        // 97 long, horizontal: becomes 100 long (direction stays).
        let (out, _) = scene
            .refine_hint("LINE", &[20., 300., 117., 300.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (120., 300.));
        // Slanted, 100 long should stay, direction unchanged.
        let (out, _) = scene
            .refine_hint("LINE", &[0., 0., 57., 78.], 16., None, 1, false)
            .unwrap();
        let (dx, dy) = (out[2] - out[0], out[3] - out[1]);
        assert!((dx.hypot(dy) - 100.).abs() < 1e-9, "{out:?}");
        assert!((dy / dx - 78. / 57.).abs() < 1e-9);
    }

    #[test]
    fn the_grid_catches_what_nothing_else_does() {
        let scene = Scene::new(&[]).with_grid(10.);
        assert_eq!(scene.grid_point(23., 38.), (20., 40.));
        // Drawing out a rectangle: corner onto the grid.
        let (out, _) = scene
            .refine_hint("RECT", &[20., 20., 73., 118.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (70., 120.));
        // Free line: both axes on the grid, the length stays above 6.
        let (out, _) = scene
            .refine_hint("LINE", &[20., 20., 73., 118.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (70., 120.));
        // Horizontal line: only x.
        let (out, _) = scene
            .refine_hint("LINE", &[20., 100., 143., 100.], 16., None, 1, false)
            .unwrap();
        assert_eq!((out[2], out[3]), (140., 100.));
        // Moving: left and top edge onto the grid.
        let elements = [image("m", 3., 7., 40., 40.)];
        let scene = Scene::for_move(&elements, &["m".to_string()]).with_grid(10.);
        let (delta, _) = scene.snap_move((18., 23.), 16.).expect("Raster");
        assert_eq!(delta, (17., 23.));
        // Nothing without a grid.
        let scene = Scene::for_move(&elements, &["m".to_string()]);
        assert!(scene.snap_move((18., 23.), 16.).is_none());
    }

    #[test]
    fn the_paper_grid_lies_on_the_drawn_lines() {
        // 5 mm squares: the older template starts at the page corner.
        let five_mm = 5. * crate::paper::PT_PER_MM;
        let lattice = crate::paper::snap_lattice("GRID", 595., 842., five_mm);
        let scene = Scene::new(&[]).with_setting(GRID_LIKE_PAPER, lattice);
        let (x, y) = scene.grid_point(30., 55.);
        assert!((x - 2. * five_mm).abs() < 1e-9 && (y - 4. * five_mm).abs() < 1e-9);
        // Halves and quarters of a square catch too.
        for part in [0.25, 0.5, 0.75] {
            let x = scene.grid_point((2. + part) * five_mm + 0.4, 0.).0;
            assert!((x - (2. + part) * five_mm).abs() < 1e-9, "{part}");
        }
        // Centered patterns: every drawn vertical line is a grid value.
        for tpl in ["SQUARED", "GRAPH_MM"] {
            let lattice = crate::paper::snap_lattice(tpl, 595., 842., 0.);
            let scene = Scene::new(&[]).with_setting(GRID_LIKE_PAPER, lattice);
            let step = lattice.unwrap().0;
            let mut on_lattice = 0;
            for mark in crate::paper::marks(tpl, 595., 842., 0.).unwrap() {
                let crate::paper::Mark::Line { a, b, .. } = mark else {
                    continue;
                };
                if a[0] == b[0] {
                    let snapped = scene.grid_point(a[0] + step * 0.05, 0.).0;
                    on_lattice += usize::from((snapped - a[0]).abs() < 1e-6);
                }
            }
            assert!(on_lattice >= 30, "{tpl}: {on_lattice}");
        }
        // Without a square pattern there is no grid; a number stays a step from the page corner.
        let blank = Scene::new(&[]).with_setting(GRID_LIKE_PAPER, None);
        assert_eq!(blank.grid_point(23., 38.), (23., 38.));
        let fixed = Scene::new(&[]).with_setting(10., lattice);
        assert_eq!(fixed.grid_point(23., 38.), (20., 40.));
    }

    #[test]
    fn a_moved_wire_end_lands_on_the_grid_despite_the_stroke_width() {
        let elements = [shape("m", "LINE", &[0., 0., 40., 0.])];
        let scene = Scene::for_move(&elements, &["m".to_string()]).with_grid(10.);
        let (delta, _) = scene.snap_move((18., 23.), 16.).expect("grid");
        assert_eq!(delta, (20., 20.));
    }

    #[test]
    fn a_line_end_on_another_line_keeps_to_the_grid_if_wanted() {
        let elements = [
            shape("flat", "LINE", &[0., 0., 100., 0.]),
            shape("slope", "LINE", &[200., 0., 300., 50.]),
        ];
        let end = |on: bool, from: (f64, f64), to: (f64, f64)| {
            let out = Scene::new(&elements)
                .with_grid(10.)
                .with_line_grid(on)
                .refine("LINE", &[from.0, from.1, to.0, to.1], 16., None, 1, false)
                .unwrap();
            (out[2], out[3])
        };
        // Slanted onto the flat line: free without the switch, on the grid with it.
        assert_eq!(end(false, (20., 80.), (63., 4.)), (63., 0.));
        assert_eq!(end(true, (20., 80.), (63., 4.)), (60., 0.));
        // Onto a sloped line: where it crosses a vertical grid line, still on the line.
        let (x, y) = end(true, (260., 90.), (243., 24.));
        assert!((x - 240.).abs() < 1e-9 && (y - 20.).abs() < 1e-9, "{x} {y}");
        // Near the end of a line the end still wins.
        assert_eq!(end(true, (40., 80.), (98., 3.)), (100., 0.));
    }

    #[test]
    fn a_wire_with_a_corner_connects_both_ends_and_stays_right_angled() {
        let elements = [
            shape("a", "LINE", &[0., 0., 40., 0.]),
            shape("b", "LINE", &[200., 100., 200., 140.]),
        ];
        let scene = Scene::new(&elements);
        // Level from near (40, 0), then down to near the end (200, 100).
        let mut chain = [[45., 4.], [196., 2.], [199., 95.]];
        assert!(scene.connect_wire(&mut chain, 12.));
        assert_eq!(chain, [[40., 0.], [200., 0.], [200., 100.]]);
        // A single line with one end on a point: the other end follows.
        let mut line = [[43., 3.], [120., 6.]];
        assert!(scene.connect_wire(&mut line, 12.));
        assert_eq!(line, [[40., 0.], [120., 0.]]);
        // Far from everything nothing changes.
        let mut free = [[300., 300.], [400., 305.]];
        assert!(!scene.connect_wire(&mut free, 12.));
        assert_eq!(free, [[300., 300.], [400., 305.]]);
    }

    #[test]
    fn moved_objects_snap_to_equal_gaps() {
        let elements = [
            image("moving", 0., 0., 40., 50.),
            image("a", 0., 200., 50., 50.),
            image("b", 80., 200., 50., 50.),
            image("c", 300., 200., 50., 50.),
        ];
        let scene = Scene::for_move(&elements, &["moving".to_string()]);
        // The gap between a and b is 30. The moved frame (40 wide) should stand left of c with a gap of 30:
        // right edge at 270, so left at 230. A displacement of 228 instead of 230 snaps, and the row lines up at one
        // height.
        let (delta, hint) = scene
            .snap_move((228., 200.), 16.)
            .expect("gleicher Abstand");
        assert_eq!(delta, (230., 200.));
        assert_eq!((hint.guide_x, hint.guide_y), (None, Some(200.)));
    }
}
