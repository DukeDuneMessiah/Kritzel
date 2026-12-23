//! Time and movement limits for touch control of an object.
use crate::{
    geom,
    model::{Element, Image, Shape},
    selection::{self, Transform},
    snap::CardinalSnap,
};

type Point = [f64; 2];

#[derive(Clone, Copy)]
pub struct ShapeGrip {
    pub point: Point,
    kind: GripKind,
}

#[derive(Clone, Copy)]
enum GripKind {
    /// A tip at the side of an arrow head: its distance from the arrow's point sets the head size.
    Head {
        tip: Point,
        length: f64,
    },
    Endpoint {
        index: usize,
        axis: Point,
    },
    /// An end of a curve (arc, curved arrow, smooth curve): it moves on its own while the other end stays, and the
    /// whole curve turns and scales with it, so its shape is kept.
    CurveEnd {
        index: usize,
        axis: Point,
    },
    Frame {
        axis: Point,
        anchor: Point,
        spans: Point,
    },
}

fn project([x, y]: Point, [a, b]: Point) -> Point {
    [a * x + b * y, a * y - b * x]
}

fn unproject([x, y]: Point, [a, b]: Point) -> Point {
    [a * x - b * y, b * x + a * y]
}

/// Least distance of a head handle from the arrow's point, in page points.
const HEAD_HANDLE: f64 = 12.0;
/// Smallest head that can be set by hand.
const MIN_HEAD: f64 = 3.0;

/// Handles at the side tips of an arrow's head or heads.
fn head_grips(shape: &Shape) -> Vec<ShapeGrip> {
    if !matches!(shape.k.as_str(), "ARROW" | "DOUBLE_ARROW" | "CURVE_ARROW") {
        return vec![];
    }
    // After the shaft every path is a head: barb, tip, barb.
    geom::paths_of(shape)
        .into_iter()
        .flat_map(|paths| paths.into_iter().skip(1))
        .filter(|head| head.len() == 3)
        .flat_map(|head| {
            let tip = head[1];
            [head[0], head[2]].map(|barb| {
                let length = (barb[0] - tip[0]).hypot(barb[1] - tip[1]);
                // Handles of a small head sit further out, clear of the handle at the arrow's end.
                let out = if length > 0.0 {
                    length.max(HEAD_HANDLE) / length
                } else {
                    1.0
                };
                ShapeGrip {
                    point: [
                        tip[0] + (barb[0] - tip[0]) * out,
                        tip[1] + (barb[1] - tip[1]) * out,
                    ],
                    kind: GripKind::Head { tip, length },
                }
            })
        })
        .collect()
}

pub fn shape_grips(shape: &Shape) -> Vec<ShapeGrip> {
    // A filled area of a chart follows its curves and its limits; pulled at a corner it would lie about both.
    if !shape.p.iter().all(|v| v.is_finite()) || shape.extra.contains_key("area") {
        return vec![];
    }
    match shape.k.as_str() {
        "LINE" | "ARROW" | "DOUBLE_ARROW" => {
            let axis = geom::primary_shape_axis(shape);
            return shape
                .p
                .as_chunks::<2>()
                .0
                .iter()
                .take(2)
                .enumerate()
                .map(|(index, &point)| ShapeGrip {
                    point,
                    kind: GripKind::Endpoint { index, axis },
                })
                .chain(head_grips(shape))
                .collect();
        }
        // An angle: both leg ends and the vertex can be moved on their own.
        crate::angle_shape::KIND if shape.p.len() == 6 => {
            let axis = geom::primary_shape_axis(shape);
            return shape
                .p
                .as_chunks::<2>()
                .0
                .iter()
                .enumerate()
                .map(|(index, &point)| ShapeGrip {
                    point,
                    kind: GripKind::Endpoint { index, axis },
                })
                .collect();
        }
        "RECT" | "POLY" | "DIAMOND" | "STAR" | "ELLIPSE" => {}
        k if geom::is_math_shape(k) || crate::curve_shapes::is_curve(k) => {}
        _ => return vec![],
    }
    let axis = if (shape.k == "POLY" && shape.p.len() == 8)
        || shape.k == "ELLIPSE"
        || geom::is_math_shape(&shape.k)
        || crate::curve_shapes::is_curve(&shape.k)
    {
        geom::frame_axis(shape)
    } else {
        [1.0, 0.0]
    };
    let ends: Vec<Point> = curve_end_grips(shape).iter().map(|g| g.point).collect();
    let outline = geom::shape_points(&shape.k, &shape.p, shape.w);
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for &[x, y, _] in outline.as_chunks::<3>().0 {
        let point = project([x, y], axis);
        for i in 0..2 {
            low[i] = low[i].min(point[i]);
            high[i] = high[i].max(point[i]);
        }
    }
    if (0..2).any(|i| !(high[i] - low[i]).is_finite() || high[i] <= low[i]) {
        return vec![];
    }
    let middle = [low[0].midpoint(high[0]), low[1].midpoint(high[1])];
    [
        (0, 0),
        (2, 0),
        (2, 2),
        (0, 2),
        (1, 0),
        (2, 1),
        (1, 2),
        (0, 1),
    ]
    .into_iter()
    .map(|(x, y)| {
        let xs = [low[0], middle[0], high[0]];
        let ys = [low[1], middle[1], high[1]];
        let anchor = [xs[2 - x], ys[2 - y]];
        let point = [xs[x], ys[y]];
        ShapeGrip {
            point: unproject(point, axis),
            kind: GripKind::Frame {
                axis,
                anchor,
                spans: [point[0] - anchor[0], point[1] - anchor[1]],
            },
        }
    })
    // A frame handle on the end of a curve (the ends are corners of its frame) would scale the whole curve and move
    // both ends; the end has a handle of its own, so the frame one goes.
    .filter(|grip| {
        !ends
            .iter()
            .any(|end| (grip.point[0] - end[0]).hypot(grip.point[1] - end[1]) < 3.0)
    })
    .chain(head_grips(shape))
    .fold(
        // The ends of a curve come first.
        curve_end_grips(shape),
        |mut all, grip| {
            all.push(grip);
            all
        },
    )
}

/// The two ends of a curve as handles of their own.
fn curve_end_grips(shape: &Shape) -> Vec<ShapeGrip> {
    if !crate::curve_shapes::is_curve(&shape.k) || shape.p.len() < 4 {
        return vec![];
    }
    let axis = geom::primary_shape_axis(shape);
    let pairs = shape.p.as_chunks::<2>().0;
    [(0, pairs[0]), (1, pairs[pairs.len() - 1])]
        .into_iter()
        .map(|(index, point)| ShapeGrip {
            point,
            kind: GripKind::CurveEnd { index, axis },
        })
        .collect()
}

/// What a handle does, so the UI can draw the kinds apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GripRole {
    /// Moves the start of a line or arrow.
    Start,
    /// Moves the end of a line or arrow (the tip of an arrow).
    End,
    /// Sets the size of an arrow head; `tip` is the point the head's side hangs on.
    Head { tip: Point },
    /// Scales the whole object from the opposite side of its frame.
    Frame,
}

impl ShapeGrip {
    pub fn role(self) -> GripRole {
        match self.kind {
            GripKind::Endpoint { index: 0, .. } | GripKind::CurveEnd { index: 0, .. } => {
                GripRole::Start
            }
            GripKind::Endpoint { .. } | GripKind::CurveEnd { .. } => GripRole::End,
            GripKind::Head { tip, .. } => GripRole::Head { tip },
            GripKind::Frame { .. } => GripRole::Frame,
        }
    }

    /// Which end point of a line (0 start, 1 end) is moved with this handle; `None` for frame handles.
    pub fn endpoint_index(self) -> Option<usize> {
        match self.kind {
            GripKind::Endpoint { index, .. } | GripKind::CurveEnd { index, .. } => Some(index),
            GripKind::Frame { .. } | GripKind::Head { .. } => None,
        }
    }

    pub fn direction(self) -> Point {
        match self.kind {
            GripKind::Head { tip, .. } => [self.point[0] - tip[0], self.point[1] - tip[1]],
            GripKind::Endpoint { axis, .. } | GripKind::CurveEnd { axis, .. } => axis,
            GripKind::Frame { axis, spans, .. } => {
                unproject(spans.map(|v| if v == 0.0 { 0.0 } else { v.signum() }), axis)
            }
        }
    }

    pub fn resize(self, shape: &Shape, delta: Point, min_size: f64) -> Option<Shape> {
        if !delta.iter().all(|v| v.is_finite()) || !min_size.is_finite() || min_size <= 0.0 {
            return None;
        }
        if delta[0].hypot(delta[1]) < min_size / 4.0 {
            return Some(shape.clone());
        }
        let mut resized = shape.clone();
        match self.kind {
            GripKind::Head { tip, length } => {
                // As far as the handle moved towards or away from the point.
                let reach = |x: f64, y: f64| (x - tip[0]).hypot(y - tip[1]);
                let moved = reach(self.point[0] + delta[0], self.point[1] + delta[1])
                    - reach(self.point[0], self.point[1]);
                let length = (length + moved).clamp(MIN_HEAD, 200.0);
                resized
                    .extra
                    .insert(geom::HEAD.into(), ((length * 100.0).round() / 100.0).into());
            }
            GripKind::Endpoint { index, .. } => {
                let point = resized.p.get_mut(2 * index..2 * index + 2)?;
                point[0] += delta[0];
                point[1] += delta[1];
            }
            GripKind::CurveEnd { index, .. } => {
                let pairs = resized.p.as_chunks_mut::<2>().0;
                let last = pairs.len().checked_sub(1)?;
                let (fixed, old) = if index == 0 {
                    (pairs[last], pairs[0])
                } else {
                    (pairs[0], pairs[last])
                };
                let moved = [old[0] + delta[0], old[1] + delta[1]];
                let (before, after) = (
                    [old[0] - fixed[0], old[1] - fixed[1]],
                    [moved[0] - fixed[0], moved[1] - fixed[1]],
                );
                let (from, to) = (before[0].hypot(before[1]), after[0].hypot(after[1]));
                if from < 1e-9 || to < min_size / 4.0 {
                    return None;
                }
                // Turn and scale about the fixed end so that the old chord becomes the new one.
                let scale = to / from;
                let turn = after[1].atan2(after[0]) - before[1].atan2(before[0]);
                let (sin, cos) = turn.sin_cos();
                for point in pairs.iter_mut() {
                    let (x, y) = (point[0] - fixed[0], point[1] - fixed[1]);
                    *point = [
                        fixed[0] + scale * (cos * x - sin * y),
                        fixed[1] + scale * (sin * x + cos * y),
                    ];
                }
                // The end that was dragged lands exactly where the pen is.
                pairs[if index == 0 { 0 } else { last }] = moved;
            }
            GripKind::Frame {
                axis,
                anchor,
                spans,
            } => {
                let delta = project(delta, axis);
                let scale = std::array::from_fn::<_, 2, _>(|i| {
                    if spans[i] == 0.0 {
                        1.0
                    } else {
                        (1.0 + delta[i] / spans[i])
                            .clamp((min_size / spans[i].abs()).min(1.0), 100.0)
                    }
                });
                for point in resized.p.as_chunks_mut::<2>().0 {
                    let [x, y] = project(*point, axis);
                    *point = unproject(
                        [
                            anchor[0] + (x - anchor[0]) * scale[0],
                            anchor[1] + (y - anchor[1]) * scale[1],
                        ],
                        axis,
                    );
                }
                // A circle becomes a level ellipse with the radii of the new frame (its own turn means nothing), so
                // the handles stay where they are and do not jump after the first drag.
                let round = geom::circle_radius(shape).filter(|_| axis == [1.0, 0.0]);
                if let Some(r) = round {
                    let (cx, cy) = (resized.p[0], resized.p[1]);
                    resized.p = vec![cx, cy, cx + r * scale[0], cy, cx, cy + r * scale[1]];
                }
            }
        }
        resized.p.iter().all(|v| v.is_finite()).then_some(resized)
    }
}

pub struct ShapePinch {
    start: Point,
    scale: f64,
    angle: f64,
    rotated: bool,
    snap: CardinalSnap,
}

impl ShapePinch {
    pub fn new(start: Point) -> Self {
        Self {
            start,
            scale: 1.0,
            angle: 0.0,
            rotated: false,
            snap: CardinalSnap::default(),
        }
    }

    pub fn preview(
        &mut self,
        shape: &Shape,
        center: Point,
        scale_delta: f64,
        angle_delta: f64,
    ) -> Option<Shape> {
        if !center.iter().all(|v| v.is_finite())
            || !scale_delta.is_finite()
            || scale_delta <= 0.0
            || !angle_delta.is_finite()
        {
            return None;
        }
        self.scale = (self.scale * scale_delta).clamp(0.05, 20.0);
        self.angle = (self.angle + angle_delta) % std::f64::consts::TAU;
        self.rotated |= self.angle.abs() >= 2_f64.to_radians();
        let [x, y] = geom::primary_shape_axis(shape);
        let heading = y.atan2(x) + self.angle;
        let angle = if self.rotated {
            self.snap
                .target(heading)
                .map_or(self.angle, |target| self.angle + (target - heading))
        } else {
            self.angle
        };
        let transform = Transform {
            anchor_x: self.start[0],
            anchor_y: self.start[1],
            dx: center[0] - self.start[0],
            dy: center[1] - self.start[1],
            scale: self.scale,
            degrees: angle.to_degrees(),
            ..Default::default()
        };
        let Element::Shape(mut preview) =
            selection::transform(&Element::Shape(shape.clone()), transform).ok()?
        else {
            return None;
        };
        preview.w = shape.w;
        Some(preview)
    }
}

/// Handle of a single image, as for shapes: corners scale with a fixed aspect ratio, edge midpoints
/// stretch. The handles follow the image's rotation; the opposite corner or edge stays in place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageGrip {
    pub point: Point,
    /// Position in the unrotated image: -1 left/top, 0 center, 1 right/bottom.
    pub sx: i8,
    pub sy: i8,
}

pub fn image_grips(image: &Image) -> Vec<ImageGrip> {
    let (cx, cy) = (image.x + image.w / 2.0, image.y + image.h / 2.0);
    let turn = geom::rotation(cx, cy, image.rotation().to_degrees());
    let mut grips = Vec::with_capacity(8);
    for (sx, sy) in [
        (-1, -1),
        (0, -1),
        (1, -1),
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
    ] {
        // Tables only at the corners: stretching would distort the text.
        if crate::linked_table::keeps_shape(image) && (sx == 0 || sy == 0) {
            continue;
        }
        let (x, y) = turn(
            cx + f64::from(sx) * image.w / 2.0,
            cy + f64::from(sy) * image.h / 2.0,
        );
        grips.push(ImageGrip {
            point: [x, y],
            sx,
            sy,
        });
    }
    grips
}

impl ImageGrip {
    /// The image when this handle is dragged to `point`; `min` is the smallest edge length.
    pub fn resize(self, base: &Image, point: Point, min: f64) -> Option<Image> {
        if !point.iter().all(|v| v.is_finite()) || base.w <= 0.0 || base.h <= 0.0 {
            return None;
        }
        let rot = base.rotation();
        let (cx, cy) = (base.x + base.w / 2.0, base.y + base.h / 2.0);
        // In image coordinates (unrotated, origin at the center).
        let (lx, ly) = geom::rotation(0.0, 0.0, -rot.to_degrees())(point[0] - cx, point[1] - cy);
        let (hw, hh) = (base.w / 2.0, base.h / 2.0);
        let (sx, sy) = (f64::from(self.sx), f64::from(self.sy));
        let (mut w, mut h) = (base.w, base.h);
        if self.sx != 0 && self.sy != 0 {
            // Corner: along the diagonal from the fixed corner, the aspect ratio stays.
            let (fx, fy) = (-sx * hw, -sy * hh);
            let (dx, dy) = (sx * base.w, sy * base.h);
            let f = (((lx - fx) * dx + (ly - fy) * dy) / (dx * dx + dy * dy))
                .max(min / base.w.min(base.h));
            w = base.w * f;
            h = base.h * f;
        } else if self.sx != 0 {
            w = ((lx + sx * hw) * sx).max(min);
        } else {
            h = ((ly + sy * hh) * sy).max(min);
        }
        // New center such that the opposite edge stays in place.
        let mx = if self.sx == 0 {
            0.0
        } else {
            -sx * hw + sx * w / 2.0
        };
        let my = if self.sy == 0 {
            0.0
        } else {
            -sy * hh + sy * h / 2.0
        };
        let (ox, oy) = geom::rotation(0.0, 0.0, rot.to_degrees())(mx, my);
        let mut image = base.clone();
        image.w = (w * 100.0).round() / 100.0;
        image.h = (h * 100.0).round() / 100.0;
        image.x = ((cx + ox - image.w / 2.0) * 100.0).round() / 100.0;
        image.y = ((cy + oy - image.h / 2.0) * 100.0).round() / 100.0;
        Some(image)
    }
}

/// Two fingers on any selection (images, strokes, text, several objects): the same gesture as
/// [`ShapePinch`], as a transform of the whole selection. Rotation snaps to multiples of 90°.
#[derive(Clone, Debug)]
pub struct SelectionPinch {
    start: Point,
    /// Own orientation of the selection (a single image), against which snapping is measured.
    base: f64,
    scale: f64,
    angle: f64,
    rotated: bool,
    snap: CardinalSnap,
}

impl SelectionPinch {
    /// `start` is the finger center in page coordinates, relative to the position before an already running move.
    pub fn new(start: Point) -> Self {
        Self::with_base(start, 0.0)
    }

    /// Like [`Self::new`], but snaps the orientation `base + rotation` to multiples of 90°
    /// (see `selection::own_rotation`): an image that is already slanted lands at 0°, 90° … instead of slanted.
    pub fn with_base(start: Point, base: f64) -> Self {
        Self {
            start,
            base: if base.is_finite() { base } else { 0.0 },
            scale: 1.0,
            angle: 0.0,
            rotated: false,
            snap: CardinalSnap::default(),
        }
    }

    /// Takes the change of an image and returns the transform since the start of the gesture.
    pub fn update(
        &mut self,
        center: Point,
        scale_delta: f64,
        angle_delta: f64,
    ) -> Option<Transform> {
        if !center.iter().all(|v| v.is_finite())
            || !scale_delta.is_finite()
            || scale_delta <= 0.0
            || !angle_delta.is_finite()
        {
            return None;
        }
        self.scale = (self.scale * scale_delta).clamp(0.05, 20.0);
        self.angle = (self.angle + angle_delta) % std::f64::consts::TAU;
        self.rotated |= self.angle.abs() >= 2_f64.to_radians();
        let angle = if self.rotated {
            self.snap
                .target(self.base + self.angle)
                .map_or(self.angle, |heading| heading - self.base)
        } else {
            0.0
        };
        Some(Transform {
            anchor_x: self.start[0],
            anchor_y: self.start[1],
            dx: center[0] - self.start[0],
            dy: center[1] - self.start[1],
            scale: self.scale,
            degrees: angle.to_degrees(),
            ..Default::default()
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureState {
    Tap,
    Drag,
    Context,
}

pub struct ObjectTouch {
    start: [f64; 2],
    deadline: u64,
    state: GestureState,
}

impl ObjectTouch {
    pub fn new(now_ms: u64, x: f64, y: f64) -> Self {
        Self {
            start: [x, y],
            deadline: now_ms.saturating_add(500),
            state: GestureState::Tap,
        }
    }

    pub fn moved(&mut self, x: f64, y: f64) -> GestureState {
        if self.state == GestureState::Tap && (x - self.start[0]).hypot(y - self.start[1]) >= 8.0 {
            self.state = GestureState::Drag;
        }
        self.state
    }

    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.deadline().is_some_and(|deadline| now_ms >= deadline) {
            self.state = GestureState::Context;
            return true;
        }
        false
    }

    pub fn deadline(&self) -> Option<u64> {
        (self.state == GestureState::Tap).then_some(self.deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_a_tip_of_an_arrow_head_sets_its_size_without_moving_the_arrow() {
        let arrow: crate::model::Shape = serde_json::from_value(serde_json::json!({
            "id": "a", "k": "ARROW", "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": [0.0, 0.0, 100.0, 0.0]
        }))
        .unwrap();
        let grips = super::shape_grips(&arrow);
        assert_eq!(grips.len(), 4, "two ends and two head tips");
        let barb = grips[2];
        assert!(barb.endpoint_index().is_none());
        let tip = [100.0, 0.0];
        // 3.5 towards the point: half the head (default 7 for a 2-point arrow, since 2026-11-30). The handle of such a
        // small head sits further out than the head reaches.
        let share = 3.5 / (barb.point[0] - tip[0]).hypot(barb.point[1] - tip[1]);
        let delta = [
            (tip[0] - barb.point[0]) * share,
            (tip[1] - barb.point[1]) * share,
        ];
        let small = barb.resize(&arrow, delta, 1.0).unwrap();
        assert_eq!(small.p, arrow.p);
        let head = crate::geom::stored_head(&small).unwrap();
        assert!((head - 3.5).abs() < 0.02, "{head}");
        let paths = crate::geom::paths_of(&small).unwrap();
        let side = (paths[1][0][0] - tip[0]).hypot(paths[1][0][1] - tip[1]);
        assert!((side - 3.5).abs() < 0.02, "{side}");
        // Dragged all the way onto the point: the head keeps a smallest size and can be made larger again.
        let grip = super::shape_grips(&small)[2];
        let onto = [tip[0] - grip.point[0], tip[1] - grip.point[1]];
        let tiny = grip.resize(&small, onto, 1.0).unwrap();
        assert_eq!(crate::geom::stored_head(&tiny), Some(3.0));
        let grip = super::shape_grips(&tiny)[2];
        let away = (grip.point[0] - tip[0]).hypot(grip.point[1] - tip[1]);
        assert!(away >= 12.0 - 1e-9, "reachable: {away}");
        let out = [grip.point[0] - tip[0], grip.point[1] - tip[1]];
        let larger = grip.resize(&tiny, out, 1.0).unwrap();
        assert!(crate::geom::stored_head(&larger).unwrap() > 10.0);
    }

    /// User report 2026-12-05: the handles of a drawn circle sat at odd places and resizing looked tilted, because the
    /// recognized circle carried an arbitrary turn.
    #[test]
    fn a_circle_keeps_level_handles_also_with_its_own_turn_and_after_resizing() {
        let turn = 0.6_f64;
        let (s, c) = turn.sin_cos();
        let circle = |p: Vec<f64>| -> crate::model::Shape {
            serde_json::from_value(serde_json::json!({
                "id": "e", "k": "ELLIPSE", "pen": "BALLPOINT", "c": 0, "w": 2.0, "p": p
            }))
            .unwrap()
        };
        let turned = circle(vec![
            100.0,
            100.0,
            100.0 + 40.0 * c,
            100.0 + 40.0 * s,
            100.0 - 40.0 * s,
            100.0 + 40.0 * c,
        ]);
        let level = |shape: &crate::model::Shape| {
            let xs: Vec<f64> = super::shape_grips(shape)
                .iter()
                .map(|g| g.point[0])
                .collect();
            let ys: Vec<f64> = super::shape_grips(shape)
                .iter()
                .map(|g| g.point[1])
                .collect();
            let near = |v: &[f64], a: f64| v.iter().filter(|x| (**x - a).abs() < 0.01).count();
            // Corners and sides on the horizontal and vertical frame: three handles on each of its four lines.
            (
                near(&xs, 60.0),
                near(&xs, 140.0),
                near(&ys, 60.0),
                near(&ys, 140.0),
            )
        };
        assert_eq!(level(&turned), (3, 3, 3, 3), "frame is level");
        // Dragging the lower right corner out: the handles stay level, the circle becomes a level ellipse.
        let grips = super::shape_grips(&turned);
        let corner = *grips
            .iter()
            .find(|g| (g.point[0] - 140.0).abs() < 0.01 && (g.point[1] - 140.0).abs() < 0.01)
            .unwrap();
        let wide = corner.resize(&turned, [40.0, 0.0], 1.0).unwrap();
        // (the frame comes from the outline polygon, so the numbers are right to about a thousandth)
        let expected = [120.0, 100.0, 180.0, 100.0, 120.0, 140.0];
        assert!(
            wide.p
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 0.01),
            "{:?}",
            wide.p
        );
        let again = super::shape_grips(&wide);
        let xs: Vec<f64> = again.iter().map(|g| g.point[0]).collect();
        assert!(
            xs.iter().any(|x| (x - 60.0).abs() < 0.01)
                && xs.iter().any(|x| (x - 180.0).abs() < 0.01)
        );
    }

    /// User report 2026-12-02: the ends of an arc, a curved arrow and a smooth curve move independently.
    #[test]
    fn the_ends_of_a_curve_move_on_their_own_and_keep_its_shape() {
        let found = crate::shape_recognition::recognize_shape(
            &(0..=40)
                .flat_map(|i| {
                    let a = (180.0 + 180.0 * i as f64 / 40.0).to_radians();
                    [200.0 + 70.0 * a.cos(), 200.0 + 70.0 * a.sin(), 0.5]
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(found.kind, "ARC");
        let Element::Shape(arc) = found.as_element(found.points.clone(), "BALLPOINT", -1, 2.0)
        else {
            panic!("shape expected")
        };
        let grips = shape_grips(&arc);
        // The ends are corners of the frame: no frame handle may sit on them, or it would move both ends.
        let on_end = |p: [f64; 2]| {
            [&arc.p[..2], &arc.p[arc.p.len() - 2..]]
                .iter()
                .any(|e| (p[0] - e[0]).hypot(p[1] - e[1]) < 3.0)
        };
        assert_eq!(
            grips
                .iter()
                .filter(|g| g.role() == GripRole::Frame && on_end(g.point))
                .count(),
            0
        );
        let (start, end) = (arc.p[..2].to_vec(), arc.p[arc.p.len() - 2..].to_vec());
        let first = grips[0];
        assert_eq!(first.role(), GripRole::Start);
        assert_eq!(first.point.to_vec(), start);
        assert_eq!(grips[1].role(), GripRole::End);
        assert_eq!(grips[1].point.to_vec(), end);
        // Dragging the start leaves the end where it was and puts the start under the pen.
        let moved = first.resize(&arc, [30.0, -20.0], 8.0).unwrap();
        assert!((moved.p[0] - (start[0] + 30.0)).abs() < 1e-9);
        assert!((moved.p[1] - (start[1] - 20.0)).abs() < 1e-9);
        let n = moved.p.len();
        assert!((moved.p[n - 2] - end[0]).abs() < 1e-9 && (moved.p[n - 1] - end[1]).abs() < 1e-9);
        // The curve stays a circular arc: all points are at the same distance from one center.
        let pts: Vec<[f64; 2]> = moved.p.as_chunks::<2>().0.to_vec();
        let (a, b, c) = (pts[0], pts[pts.len() / 2], pts[pts.len() - 1]);
        let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
        let center = [
            ((a[0].powi(2) + a[1].powi(2)) * (b[1] - c[1])
                + (b[0].powi(2) + b[1].powi(2)) * (c[1] - a[1])
                + (c[0].powi(2) + c[1].powi(2)) * (a[1] - b[1]))
                / d,
            ((a[0].powi(2) + a[1].powi(2)) * (c[0] - b[0])
                + (b[0].powi(2) + b[1].powi(2)) * (a[0] - c[0])
                + (c[0].powi(2) + c[1].powi(2)) * (b[0] - a[0]))
                / d,
        ];
        let radius = (a[0] - center[0]).hypot(a[1] - center[1]);
        for p in &pts {
            assert!(((p[0] - center[0]).hypot(p[1] - center[1]) - radius).abs() < 1e-6);
        }
        // The end moves without touching the start.
        let other = grips[1].resize(&arc, [-10.0, 15.0], 8.0).unwrap();
        assert_eq!(other.p[..2], arc.p[..2]);
        assert!((other.p[n - 2] - (end[0] - 10.0)).abs() < 1e-9);
        // Straight onto the other end is refused.
        assert!(first
            .resize(&arc, [end[0] - start[0], end[1] - start[1]], 8.0)
            .is_none());
    }

    #[test]
    fn pinch_snaps_the_heading_of_a_tilted_image_not_the_turn() {
        let base = 7_f64.to_radians();
        let mut pinch = SelectionPinch::with_base([0.0, 0.0], base);
        // Rotated 80° further: orientation 87°, snaps to 90°, so an 83° change.
        let tf = pinch.update([0.0, 0.0], 1.0, 80_f64.to_radians()).unwrap();
        assert!((tf.degrees - 83.0).abs() < 1e-6, "{}", tf.degrees);
        // Small change of −5°: orientation 2°, snaps to 0°.
        let mut pinch = SelectionPinch::with_base([0.0, 0.0], base);
        let tf = pinch
            .update([0.0, 0.0], 1.0, (-5_f64).to_radians())
            .unwrap();
        assert!((tf.degrees + 7.0).abs() < 1e-6, "{}", tf.degrees);
        // Without its own orientation, as before.
        let mut pinch = SelectionPinch::new([0.0, 0.0]);
        let tf = pinch.update([0.0, 0.0], 1.0, 88_f64.to_radians()).unwrap();
        assert!((tf.degrees - 90.0).abs() < 1e-6);
    }

    #[test]
    fn pinch_snaps_the_shape_heading_and_releases_past_the_snap_band() {
        let Element::Shape(shape) = crate::shapes::shape_from_drag(
            "LINE",
            (0., 0.),
            (100., 20.),
            "line",
            "BALLPOINT",
            -1,
            2.,
        )
        .unwrap() else {
            unreachable!()
        };
        let mut pinch = ShapePinch::new([0., 0.]);
        assert_eq!(pinch.preview(&shape, [0., 0.], 1., 0.).unwrap().p, shape.p);
        let aim = std::f64::consts::FRAC_PI_2 - 0.2_f64.atan();
        for delta in [aim - 4_f64.to_radians(), 10_f64.to_radians()] {
            let preview = pinch.preview(&shape, [0., 0.], 1., delta).unwrap();
            assert_eq!(preview.p[2], 0.);
        }
        let preview = pinch
            .preview(&shape, [0., 0.], 1., 3_f64.to_radians())
            .unwrap();
        assert!(preview.p[2] < -10.);
    }

    #[test]
    fn slight_motion_allows_hold_and_drag_cancels_it() {
        let mut hold = ObjectTouch::new(100, 10.0, 20.0);
        assert_eq!(hold.moved(13.0, 22.0), GestureState::Tap);
        assert!(!hold.tick(599));
        assert!(hold.tick(600));
        assert_eq!(hold.moved(80.0, 80.0), GestureState::Context);
        assert!(!hold.tick(1000));
        let mut drag = ObjectTouch::new(100, 10.0, 20.0);
        assert_eq!(drag.moved(18.0, 20.0), GestureState::Drag);
        assert!(drag.deadline().is_none());
        assert!(!drag.tick(1000));
    }

    #[test]
    fn two_fingers_turn_scale_and_move_a_whole_selection() {
        let mut pinch = SelectionPinch::new([100.0, 100.0]);
        let tf = pinch
            .update([110.0, 100.0], 2.0, 0.5_f64.to_radians())
            .unwrap();
        assert_eq!(
            (tf.scale, tf.degrees, tf.dx),
            (2.0, 0.0, 10.0),
            "kleine Drehung zählt noch nicht"
        );
        let tf = pinch
            .update([110.0, 100.0], 1.0, 40_f64.to_radians())
            .unwrap();
        assert!((tf.degrees - 40.5).abs() < 1e-9);
        let tf = pinch
            .update([110.0, 100.0], 1.0, 47_f64.to_radians())
            .unwrap();
        assert!((tf.degrees - 90.0).abs() < 1e-9, "rastet bei 90° ein");
        let (x, y) = tf.point(150.0, 100.0);
        assert!((x - 110.0).abs() < 1e-9 && (y - 200.0).abs() < 1e-9);
        assert!(pinch.update([f64::NAN, 0.0], 1.0, 0.0).is_none());
    }

    #[test]
    fn image_grips_keep_the_opposite_edge_also_when_turned() {
        let mut image: Image = serde_json::from_value(serde_json::json!(
            {"id":"b","file":"b.png","x":100,"y":100,"w":200,"h":100}
        ))
        .unwrap();
        let grips = image_grips(&image);
        assert_eq!(grips.len(), 8);
        // Stretch the right edge: the left one stays in place.
        let right = grips.iter().find(|g| (g.sx, g.sy) == (1, 0)).unwrap();
        let wide = right.resize(&image, [400.0, 170.0], 8.0).unwrap();
        assert_eq!(
            (wide.x, wide.y, wide.w, wide.h),
            (100.0, 100.0, 300.0, 100.0)
        );
        // Bottom right corner: the aspect ratio stays, the top left stays in place.
        let corner = grips.iter().find(|g| (g.sx, g.sy) == (1, 1)).unwrap();
        let big = corner.resize(&image, [500.0, 300.0], 8.0).unwrap();
        assert_eq!((big.x, big.y, big.w, big.h), (100.0, 100.0, 400.0, 200.0));
        // Rotated by 90°: the right handle is now at the bottom and stretches downward.
        image.set_rotation(std::f64::consts::FRAC_PI_2);
        let grips = image_grips(&image);
        let right = grips.iter().find(|g| (g.sx, g.sy) == (1, 0)).unwrap();
        assert!((right.point[0] - 200.0).abs() < 1e-3 && (right.point[1] - 250.0).abs() < 1e-3);
        let long = right.resize(&image, [200.0, 350.0], 8.0).unwrap();
        assert!((long.w - 300.0).abs() < 0.02 && (long.h - 100.0).abs() < 0.02);
        let top = image_grips(&long)
            .into_iter()
            .find(|g| (g.sx, g.sy) == (-1, 0))
            .unwrap();
        assert!(
            (top.point[1] - 50.0).abs() < 0.05,
            "obere Kante bleibt: {:?}",
            top.point
        );
    }
}
