//! An angle as one object (GitHub #2): two legs from a vertex, a mark at the vertex (an arc, or a small square for a
//! right angle) and its value in degrees, which can be typed to turn the second leg.
//!
//! Stored as the shape kind [`KIND`] with three points: the end of the first leg, the vertex and the end of the second
//! leg. Versions without this kind draw the stored points as an open polyline, so they still show both legs.
//!
//! The angle is the turn from the first leg to the second in the positive direction of page coordinates (clockwise on
//! screen, where y points down), 0..360°. Reflex and straight angles therefore need no extra field. Mirroring swaps the
//! legs ([`crate::geom::map_element`]), so a mirrored angle keeps its value and its mark stays inside.

use crate::model::{Element, Shape, Text};

type Point = [f64; 2];

/// Shape kind of an angle.
pub const KIND: &str = "ANGLE";
/// Extra key: how the vertex is marked ([`Mark`]); absent means automatic.
pub const MARK_KEY: &str = "angleMark";
/// Extra key: `false` hides the value beside the mark.
pub const LABEL_KEY: &str = "angleLabel";
// Existing angles keep their original paths, including distance-based pixel eraser cuts.
const DASHED_KEY: &str = "angleDashed";

pub fn set_dashed_mark(shape: &mut Shape) {
    shape.extra.insert(DASHED_KEY.into(), true.into());
}

pub(crate) fn has_dashed_mark(shape: &Shape) -> bool {
    shape
        .extra
        .get(DASHED_KEY)
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

/// How the vertex of an angle is marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    /// A square for a right angle, an arc for every other angle (a half circle for a straight one).
    #[default]
    Auto,
    /// Always an arc, also for a right angle.
    Arc,
    /// No mark.
    None,
}

impl Mark {
    pub fn of(shape: &Shape) -> Self {
        match shape
            .extra
            .get(MARK_KEY)
            .and_then(serde_json::Value::as_str)
        {
            Some("arc") => Self::Arc,
            Some("none") => Self::None,
            _ => Self::Auto,
        }
    }

    /// Writes the choice into the shape; automatic is the absence of the key.
    pub fn store(self, shape: &mut Shape) {
        match self {
            Self::Auto => {
                shape.extra.remove(MARK_KEY);
            }
            Self::Arc => {
                shape.extra.insert(MARK_KEY.into(), "arc".into());
            }
            Self::None => {
                shape.extra.insert(MARK_KEY.into(), "none".into());
            }
        }
    }
}

/// Whether the value is shown beside the mark (on unless switched off).
pub fn shows_label(shape: &Shape) -> bool {
    shape
        .extra
        .get(LABEL_KEY)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true)
}

/// Shows or hides the value.
pub fn set_label(shape: &mut Shape, on: bool) {
    if on {
        shape.extra.remove(LABEL_KEY);
    } else {
        shape.extra.insert(LABEL_KEY.into(), false.into());
    }
}

/// The three points of an angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Angle {
    pub first: Point,
    pub vertex: Point,
    pub second: Point,
}

/// Shortest leg that still counts (page points).
const MIN_LEG: f64 = 1e-6;

fn heading(from: Point, to: Point) -> f64 {
    (to[1] - from[1]).atan2(to[0] - from[0])
}

fn length(from: Point, to: Point) -> f64 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

fn at(from: Point, heading: f64, length: f64) -> Point {
    let (sin, cos) = heading.sin_cos();
    let clean = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    [from[0] + length * clean(cos), from[1] + length * clean(sin)]
}

impl Angle {
    /// The angle of a stored shape, if it is one with two legs of some length.
    pub fn of(shape: &Shape) -> Option<Self> {
        if shape.k != KIND {
            return None;
        }
        Self::from_points(&shape.p)
    }

    /// The angle of three stored points (first leg end, vertex, second leg end).
    pub fn from_points(p: &[f64]) -> Option<Self> {
        let &[x0, y0, x1, y1, x2, y2] = p else {
            return None;
        };
        let angle = Self {
            first: [x0, y0],
            vertex: [x1, y1],
            second: [x2, y2],
        };
        let (a, b) = angle.legs();
        (p.iter().all(|v| v.is_finite()) && a > MIN_LEG && b > MIN_LEG).then_some(angle)
    }

    /// Two legs drawn in either order, ordered so that the angle is the one between them (at most 180°).
    pub fn between(first: Point, vertex: Point, second: Point) -> Self {
        let angle = Self {
            first,
            vertex,
            second,
        };
        if angle.degrees() > 180.0 {
            angle.swapped()
        } else {
            angle
        }
    }

    /// The same legs the other way round: the angle on the other side (360° minus this one).
    pub fn swapped(self) -> Self {
        Self {
            first: self.second,
            vertex: self.vertex,
            second: self.first,
        }
    }

    pub fn points(&self) -> Vec<f64> {
        vec![
            self.first[0],
            self.first[1],
            self.vertex[0],
            self.vertex[1],
            self.second[0],
            self.second[1],
        ]
    }

    /// Lengths of the first and second leg.
    pub fn legs(&self) -> (f64, f64) {
        (
            length(self.vertex, self.first),
            length(self.vertex, self.second),
        )
    }

    /// The angle in degrees, 0 ≤ value < 360.
    pub fn degrees(&self) -> f64 {
        let turn = heading(self.vertex, self.second) - heading(self.vertex, self.first);
        let degrees = turn.to_degrees().rem_euclid(360.0);
        // Rounding of saved coordinates must not make a right angle 89.99999°.
        let rounded = (degrees * 1e6).round() / 1e6;
        if rounded >= 360.0 {
            0.0
        } else {
            rounded
        }
    }

    /// The angle with another value: the first leg and the length of the second stay, the second leg turns about the
    /// vertex. None for values outside 0 < degrees < 360.
    pub fn with_degrees(&self, degrees: f64) -> Option<Self> {
        if !degrees.is_finite() || degrees <= 0.0 || degrees >= 360.0 {
            return None;
        }
        let (_, second) = self.legs();
        Some(Self {
            second: at(
                self.vertex,
                heading(self.vertex, self.first) + degrees.to_radians(),
                second,
            ),
            ..*self
        })
    }

    /// Radius of the mark (page points): a share of the shorter leg, within readable limits.
    pub fn mark_radius(&self) -> f64 {
        let (a, b) = self.legs();
        (0.3 * a.min(b)).clamp(6.0, 28.0)
    }

    /// The modern mark stays within short legs, even when the canvas is zoomed in.
    pub fn compact_mark_radius(&self) -> f64 {
        let (a, b) = self.legs();
        self.mark_radius().min(24.0).min(0.65 * a.min(b))
    }

    /// Whether the automatic mark is the square of a right angle.
    pub fn is_right(&self) -> bool {
        (self.degrees() - 90.0).abs() < 0.05
    }

    /// The arc or right-angle square at a radius and optional dash pitch in page points.
    pub fn mark_paths(&self, mark: Mark, radius: f64, pitch: Option<f64>) -> Vec<Vec<Point>> {
        let sweep = self.degrees().to_radians();
        if mark == Mark::None || sweep < 0.5_f64.to_radians() {
            return Vec::new();
        }
        let start = heading(self.vertex, self.first);
        if mark == Mark::Auto && self.is_right() {
            let side = 0.7 * radius;
            let along = at(self.vertex, start, side);
            let across = at(self.vertex, start + sweep, side);
            return vec![vec![
                along,
                [
                    along[0] + across[0] - self.vertex[0],
                    along[1] + across[1] - self.vertex[1],
                ],
                across,
            ]];
        }
        let Some(pitch) = pitch else {
            let steps = ((sweep.to_degrees() / 6.0).ceil() as usize).max(4);
            return vec![(0..=steps)
                .map(|i| at(self.vertex, start + sweep * i as f64 / steps as f64, radius))
                .collect()];
        };
        let count = ((radius * sweep / pitch).floor() as usize).clamp(1, 24);
        let step = sweep / count as f64;
        // Equal gaps, including half a gap next to each leg. Sample the curved parts at most 6° apart.
        let dash = 0.45 * step;
        let samples = (dash.to_degrees() / 6.0).ceil().max(1.0) as usize;
        (0..count)
            .map(|i| {
                let from = start + step * i as f64 + (step - dash) / 2.0;
                (0..=samples)
                    .map(|j| at(self.vertex, from + dash * j as f64 / samples as f64, radius))
                    .collect()
            })
            .collect()
    }

    /// Center of a value label whose box has the half size `half` (page points): on the bisector, as close to the
    /// vertex as it can stand without touching the mark or either leg (with a small gap), so narrow angles push it
    /// further out instead of laying the number over a leg.
    pub fn label_center(&self, half: Point) -> Point {
        self.label_center_at_radius(half, self.mark_radius())
    }

    /// Positions the label beside a mark with a custom radius, in page coordinates.
    pub fn label_center_at_radius(&self, half: Point, radius: f64) -> Point {
        let degrees = self.degrees();
        let start = heading(self.vertex, self.first);
        let bisector = start + (degrees / 2.0).to_radians();
        let gap = 0.25 * half[1];
        // How far the box reaches in a direction: the support of an axis-aligned box.
        let reach = |direction: f64| {
            let (sin, cos) = direction.sin_cos();
            half[0] * cos.abs() + half[1] * sin.abs()
        };
        // Clear of the mark: the box's nearest point stays outside the mark's circle (found by halving, a few dozen
        // multiplications).
        let clear = radius + gap;
        let (sin_b, cos_b) = bisector.sin_cos();
        let outside = |d: f64| {
            ((d * cos_b).abs() - half[0])
                .max(0.0)
                .hypot(((d * sin_b).abs() - half[1]).max(0.0))
                >= clear
        };
        let (mut low, mut high) = (0.0, clear + reach(bisector));
        while !outside(high) && high < 1e6 {
            high *= 2.0;
        }
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if outside(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        let mut distance = high;
        if degrees < 180.0 {
            // The perpendicular distance from a point on the bisector to each leg is distance · sin(half angle).
            let sin = (degrees / 2.0)
                .to_radians()
                .sin()
                .max((7.5_f64).to_radians().sin());
            let end = start + degrees.to_radians();
            for leg in [start, end] {
                let normal = leg + std::f64::consts::FRAC_PI_2;
                distance = distance.max((reach(normal) + gap) / sin);
            }
        }
        at(self.vertex, bisector, distance)
    }
}

/// Half size of the value label's box for a label `size` points high (estimated text width, as for tapping).
pub fn label_half_size(text: &str, size: f64) -> Point {
    [estimated_width(text, size) / 2.0, 0.6 * size]
}

/// Height of the value label in page points: grows a little with the line width.
pub fn label_size(shape: &Shape) -> f64 {
    (9.0 + shape.w).clamp(10.0, 16.0)
}

/// The value as shown: whole degrees without decimals ("90°"), otherwise one decimal ("37.5°"). Decimal point; the UI
/// passes it through `locale::decimal`.
pub fn label_text(degrees: f64) -> String {
    let tenths = (degrees * 10.0).round() / 10.0;
    if (tenths - tenths.round()).abs() < 1e-9 {
        format!("{}°", tenths.round() as i64)
    } else {
        format!("{tenths:.1}°")
    }
}

/// Legs and mark of a stored angle as drawn paths (legs first), for drawing, export and the pixel eraser.
pub fn paths(shape: &Shape) -> Option<Vec<Vec<Point>>> {
    let angle = Angle::of(shape)?;
    let mut paths = vec![vec![angle.first, angle.vertex, angle.second]];
    let dashed = has_dashed_mark(shape);
    let (radius, pitch) = if dashed {
        (angle.compact_mark_radius(), Some((3.0 * shape.w).max(7.0)))
    } else {
        (angle.mark_radius(), None)
    };
    paths.extend(angle.mark_paths(Mark::of(shape), radius, pitch));
    Some(paths)
}

/// Rough width of the label text for `size`: for tapping and export, where the real font is not at hand.
fn estimated_width(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * 0.58 * size
}

/// The value label of an angle as center and half size (page points), when it is shown.
pub fn label_box(shape: &Shape) -> Option<(Point, Point)> {
    if !shows_label(shape) {
        return None;
    }
    let angle = Angle::of(shape)?;
    let size = label_size(shape);
    let half = label_half_size(&label_text(angle.degrees()), size);
    let center = if has_dashed_mark(shape) {
        angle.label_center_at_radius(half, angle.compact_mark_radius())
    } else {
        angle.label_center(half)
    };
    Some((center, half))
}

/// The topmost unlocked angle whose value label lies under (x, y), with `slop` page points of room around it. Looks
/// only at shapes of this kind (one comparison per element), like the hit test of comment markers.
pub fn label_hit(elements: &[Element], x: f64, y: f64, slop: f64) -> Option<&Shape> {
    elements.iter().rev().find_map(|element| match element {
        Element::Shape(shape) if shape.k == KIND && !element.locked() => {
            let (center, half) = label_box(shape)?;
            ((x - center[0]).abs() <= half[0] + slop && (y - center[1]).abs() <= half[1] + slop)
                .then_some(shape)
        }
        _ => None,
    })
}

/// The label as a text box (for exports that write text, e.g. the PDF), centered where the app draws it.
pub fn label_as_text(shape: &Shape) -> Option<Text> {
    let (center, _) = label_box(shape)?;
    let angle = Angle::of(shape)?;
    let size = label_size(shape);
    let text = crate::locale::decimal(&label_text(angle.degrees()));
    let width = estimated_width(&text, size);
    Some(Text {
        id: format!("{}-label", shape.id),
        text,
        x: center[0] - width / 2.0,
        y: center[1] - 0.6 * size,
        size,
        c: shape.c,
        extra: Default::default(),
    })
}

/// Snaps a measured angle: right angles and 45° steps pull from 10° away (as the held angle always did) or 5° for the
/// larger ones, other multiples of 15° from 2.5°; everything else becomes a whole degree.
pub fn snap(degrees: f64) -> f64 {
    let degrees = degrees.rem_euclid(360.0);
    let nearest = |step: f64| (degrees / step).round() * step;
    let strong = nearest(45.0);
    let reach = if strong == 45.0 || strong == 90.0 {
        10.0
    } else {
        5.0
    };
    if strong > 0.0 && strong < 360.0 && (degrees - strong).abs() <= reach {
        return strong;
    }
    let weak = nearest(15.0);
    if weak > 0.0 && weak < 360.0 && (degrees - weak).abs() <= 2.5 {
        return weak;
    }
    degrees.round().clamp(1.0, 359.0)
}

/// Gives a stored angle another value (see [`Angle::with_degrees`]). False when the shape is no angle or the value is
/// out of range.
pub fn set_degrees(shape: &mut Shape, degrees: f64) -> bool {
    let Some(turned) = Angle::of(shape).and_then(|a| a.with_degrees(degrees)) else {
        return false;
    };
    shape.p = turned
        .points()
        .into_iter()
        .map(|v| (v * 100.0).round() / 100.0)
        .collect();
    true
}

/// Reads a typed value: "37,5", "37.5°", " 90 ". None outside 0 < value < 360.
pub fn parse_degrees(text: &str) -> Option<f64> {
    let value: f64 = text
        .trim()
        .trim_end_matches('°')
        .trim()
        .replace(',', ".")
        .parse()
        .ok()?;
    (value.is_finite() && value > 0.0 && value < 360.0).then_some(value)
}

/// After a handle moved one leg end of an angle: its value snaps ([`snap`]) while the moved leg keeps the length the
/// handle gave it. `index` is the moved point (0 first leg, 2 second leg; the vertex does not snap).
pub fn snap_leg(shape: &mut Shape, index: usize) {
    let Some(angle) = Angle::of(shape) else {
        return;
    };
    let snapped = snap(angle.degrees());
    let result = match index {
        2 => angle.with_degrees(snapped),
        0 => angle
            .swapped()
            .with_degrees(360.0 - snapped)
            .map(Angle::swapped),
        _ => None,
    };
    if let Some(result) = result {
        shape.p = result.points();
    }
}

/// The two legs as plain lines (x0, y0, x1, y1 each), for circuits where every straight piece is a wire.
pub fn legs_as_lines(points: &[f64]) -> Option<[[f64; 4]; 2]> {
    let angle = Angle::from_points(points)?;
    Some([
        [
            angle.first[0],
            angle.first[1],
            angle.vertex[0],
            angle.vertex[1],
        ],
        [
            angle.vertex[0],
            angle.vertex[1],
            angle.second[0],
            angle.second[1],
        ],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(points: [Point; 3]) -> Shape {
        Shape {
            id: "w".into(),
            k: KIND.into(),
            pen: "BALLPOINT".into(),
            c: 0,
            w: 2.0,
            p: points.into_iter().flatten().collect(),
            d: None,
            f: None,
            extra: Default::default(),
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn the_value_is_the_turn_from_the_first_leg_to_the_second() {
        // y points down: from right (0°) to down (90°) is a positive quarter turn.
        let right = Angle::from_points(&[100.0, 0.0, 0.0, 0.0, 0.0, 100.0]).unwrap();
        assert!(close(right.degrees(), 90.0));
        assert!(close(right.swapped().degrees(), 270.0));
        let ordered = Angle::between([0.0, 100.0], [0.0, 0.0], [100.0, 0.0]);
        assert!(close(ordered.degrees(), 90.0), "{ordered:?}");
        assert!(Angle::from_points(&[0.0, 0.0, 0.0, 0.0, 5.0, 5.0]).is_none());
        assert!(Angle::from_points(&[0.0, 0.0, 1.0, 1.0]).is_none());
    }

    #[test]
    fn a_typed_value_turns_the_second_leg_and_keeps_both_lengths() {
        let angle = Angle::between([120.0, 300.0], [20.0, 300.0], [70.0, 250.0]);
        for degrees in [1.0, 30.0, 37.5, 90.0, 179.0, 180.0, 200.0, 270.0, 359.0] {
            let turned = angle.with_degrees(degrees).unwrap();
            assert!(close(turned.degrees(), degrees), "{degrees}: {turned:?}");
            assert_eq!(turned.first, angle.first);
            assert_eq!(turned.vertex, angle.vertex);
            let (a, b) = turned.legs();
            assert!(close(a, angle.legs().0) && close(b, angle.legs().1));
        }
        assert!(angle.with_degrees(0.0).is_none());
        assert!(angle.with_degrees(360.0).is_none());
        assert!(angle.with_degrees(f64::NAN).is_none());
    }

    #[test]
    fn a_right_angle_gets_a_square_other_angles_an_arc_and_a_straight_one_a_half_circle() {
        let right = shape([[100.0, 0.0], [0.0, 0.0], [0.0, 100.0]]);
        let right_paths = paths(&right).unwrap();
        assert_eq!(right_paths.len(), 2);
        assert_eq!(right_paths[1].len(), 3, "square: {:?}", right_paths[1]);
        // The square's middle corner lies on the bisector, inside the angle.
        let corner = right_paths[1][1];
        assert!(corner[0] > 0.0 && corner[1] > 0.0 && close(corner[0], corner[1]));
        let mut arc = right.clone();
        Mark::Arc.store(&mut arc);
        assert_eq!(paths(&arc).unwrap().len(), 2);
        set_dashed_mark(&mut arc);
        assert!(paths(&arc).unwrap().len() > 3);
        let mut none = right.clone();
        Mark::None.store(&mut none);
        assert_eq!(super::paths(&none).unwrap().len(), 1);
        Mark::Auto.store(&mut none);
        assert!(!none.extra.contains_key(MARK_KEY));
        let mut straight = shape([[100.0, 50.0], [0.0, 50.0], [-100.0, 50.0]]);
        set_dashed_mark(&mut straight);
        let half = paths(&straight).unwrap();
        assert!(half.len() > 3);
        let r = Angle::of(&straight).unwrap().compact_mark_radius();
        // Every point of the half circle is on one side of the line, at the mark's radius.
        assert!(half
            .iter()
            .skip(1)
            .flatten()
            .all(|p| close((p[0]).hypot(p[1] - 50.0), r) && p[1] >= 50.0 - 1e-9));
        let [x, y] = *half[1].last().unwrap();
        let [next_x, next_y] = half[2][0];
        assert!(half[1][0][1] > 50.0);
        assert!((x - next_x).hypot(y - next_y) > straight.w);
    }

    #[test]
    fn the_label_sits_inside_the_angle_and_can_be_tapped_or_hidden() {
        let mut angle = shape([[100.0, 0.0], [0.0, 0.0], [0.0, 100.0]]);
        let (center, half) = label_box(&angle).unwrap();
        assert!(center[0] > 0.0 && close(center[0], center[1]));
        assert!(half[0] > 0.0 && half[1] > 0.0);
        let elements = vec![Element::Shape(angle.clone())];
        assert!(label_hit(&elements, center[0], center[1], 0.0).is_some());
        assert!(label_hit(&elements, 80.0, 80.0, 0.0).is_none());
        let text = label_as_text(&angle).unwrap();
        assert_eq!(text.text, "90°");
        set_label(&mut angle, false);
        assert!(label_box(&angle).is_none());
        assert!(label_hit(&[Element::Shape(angle.clone())], center[0], center[1], 4.0).is_none());
        set_label(&mut angle, true);
        assert!(shows_label(&angle) && !angle.extra.contains_key(LABEL_KEY));
    }

    /// The value never lies on the mark or a leg, from narrow to reflex angles.
    #[test]
    fn the_label_box_keeps_clear_of_the_mark_and_the_legs() {
        // From 15°, the narrowest angle a hold makes; below that the label stops moving out at some point.
        for degrees in [
            15.0, 20.0, 37.5, 60.0, 90.0, 120.0, 179.0, 180.0, 200.0, 270.0, 350.0,
        ] {
            let mut stored = shape([[100.0, 0.0], [0.0, 0.0], [0.0, 100.0]]);
            assert!(set_degrees(&mut stored, degrees));
            let angle = Angle::of(&stored).unwrap();
            let (center, half) = label_box(&stored).unwrap();
            let nearest = (center[0].abs() - half[0])
                .max(0.0)
                .hypot((center[1].abs() - half[1]).max(0.0));
            assert!(nearest >= angle.mark_radius(), "{degrees}°: mark");
            if degrees < 180.0 {
                for leg in [angle.first, angle.second] {
                    let length = leg[0].hypot(leg[1]);
                    let normal = [-leg[1] / length, leg[0] / length];
                    let to_line = (center[0] * normal[0] + center[1] * normal[1]).abs();
                    let reach = half[0] * normal[0].abs() + half[1] * normal[1].abs();
                    assert!(to_line >= reach, "{degrees}°: leg");
                }
            }
        }
    }

    #[test]
    fn values_snap_to_right_angles_steps_of_15_degrees_or_whole_degrees() {
        assert_eq!(snap(84.0), 90.0);
        assert_eq!(snap(51.0), 45.0);
        assert_eq!(snap(176.0), 180.0);
        assert_eq!(snap(61.9), 60.0);
        assert_eq!(snap(28.0), 30.0);
        assert_eq!(snap(37.4), 45.0);
        assert_eq!(snap(22.4), 22.0);
        assert_eq!(snap(101.6), 102.0);
        assert_eq!(snap(0.2), 1.0);
        assert_eq!(snap(272.0), 270.0);
        assert_eq!(label_text(37.0), "37°");
        assert_eq!(label_text(37.46), "37.5°");
        assert_eq!(label_text(89.99), "90°");
    }

    #[test]
    fn typed_values_accept_comma_and_degree_sign() {
        assert_eq!(parse_degrees("37,5"), Some(37.5));
        assert_eq!(parse_degrees(" 90° "), Some(90.0));
        assert_eq!(parse_degrees("270"), Some(270.0));
        assert_eq!(parse_degrees("0"), None);
        assert_eq!(parse_degrees("360"), None);
        assert_eq!(parse_degrees("abc"), None);
        let mut angle = shape([[100.0, 0.0], [0.0, 0.0], [0.0, 100.0]]);
        assert!(set_degrees(&mut angle, 60.0));
        // Stored coordinates are rounded to 0.01 points like every shape, so the value is exact to a few thousandths.
        assert!((Angle::of(&angle).unwrap().degrees() - 60.0).abs() < 0.01);
        assert!(!set_degrees(&mut angle, 400.0));
    }

    #[test]
    fn mirroring_or_turning_keeps_the_value_and_the_mark_inside() {
        let element = Element::Shape(shape([[100.0, 0.0], [0.0, 0.0], [30.0, 100.0]]));
        let Element::Shape(original) = &element else {
            unreachable!()
        };
        let before = Angle::of(original).unwrap().degrees();
        type Map = fn(f64, f64) -> (f64, f64);
        let maps: [Map; 3] = [|x, y| (-x, y), |x, y| (x, 200.0 - y), |x, y| (-y, x)];
        for map in maps {
            let Element::Shape(mapped) = crate::geom::map_element(&element, map, 1.0, true) else {
                panic!("a shape stays a shape")
            };
            let after = Angle::of(&mapped).unwrap().degrees();
            assert!((after - before).abs() < 0.01, "{before} → {after}");
        }
    }

    #[test]
    fn a_dragged_leg_snaps_its_value_from_either_side() {
        let mut angle = shape([[100.0, 0.0], [0.0, 0.0], [10.0, 100.0]]);
        snap_leg(&mut angle, 2);
        assert!(close(Angle::of(&angle).unwrap().degrees(), 90.0));
        let mut other = shape([[100.0, 8.0], [0.0, 0.0], [0.0, 100.0]]);
        snap_leg(&mut other, 0);
        let snapped = Angle::of(&other).unwrap();
        assert!(close(snapped.degrees(), 90.0), "{snapped:?}");
        assert_eq!(snapped.second, [0.0, 100.0]);
        assert_eq!(legs_as_lines(&other.p).unwrap()[1][2..], [0.0, 100.0]);
    }
}
