//! Dragged shape construction shared by native, Android and browser interfaces.

use crate::model::{Element, Shape};

/// Construct a v1 shape from a page-space drag, matching Android's ShapeFactory.
///
/// `kind` is LINE, ARROW, DOUBLE_ARROW, RECT, ELLIPSE, TRIANGLE, DIAMOND, STAR or SINE (stored as CURVE).
/// TRIANGLE is stored as POLY. Drags shorter than 8 page points, ellipses with
/// a radius below 2 points, nonfinite coordinates and nonpositive/nonfinite
/// widths are rejected. Near-circular ellipses become circles, as on Android.
/// Outlines are produced separately by [`crate::geom::shape_points`].
#[allow(clippy::too_many_arguments)]
pub fn shape_from_drag(
    kind: &str,
    start: (f64, f64),
    end: (f64, f64),
    id: &str,
    pen: &str,
    color: i64,
    width: f64,
) -> Option<Element> {
    let (x1, y1) = start;
    let (x2, y2) = end;
    if ![x1, y1, x2, y2, width].iter().all(|v| v.is_finite()) || width <= 0.0 {
        return None;
    }
    let length = (x2 - x1).hypot(y2 - y1);
    if !length.is_finite() || length < 8.0 {
        return None;
    }
    let (l, r, t, b) = (x1.min(x2), x1.max(x2), y1.min(y2), y1.max(y2));
    let (stored_kind, points) = match kind {
        "LINE" | "ARROW" | "DOUBLE_ARROW" => (kind, vec![x1, y1, x2, y2]),
        // Right-angle arrow: a rounded elbow, stored as a curved arrow path.
        "ELBOW_ARROW" => (
            "CURVE_ARROW",
            crate::curve_shapes::elbow_arrow([x1, y1], [x2, y2]),
        ),
        "RECT" | "DIAMOND" | "STAR" => (kind, vec![l, t, r, b]),
        "TRIANGLE" => ("POLY", vec![l / 2.0 + r / 2.0, t, r, b, l, b]),
        // Sine wave of two periods across the frame, stored as a smooth curve (so its ends, frame handles, turning and
        // scaling work like for every curve).
        "SINE" => {
            if b - t < 4.0 || r - l < 8.0 {
                return None;
            }
            ("CURVE", sine_points(l, r, t, b))
        }
        "ELLIPSE" => {
            let (cx, cy) = (l / 2.0 + r / 2.0, t / 2.0 + b / 2.0);
            let (mut rx, mut ry) = ((r - l) / 2.0, (b - t) / 2.0);
            if rx < 2.0 || ry < 2.0 {
                return None;
            }
            if (rx - ry).abs() < 0.1 * rx.max(ry) {
                let radius = (rx + ry) / 2.0;
                rx = radius;
                ry = radius;
            }
            ("ELLIPSE", vec![cx, cy, cx + rx, cy, cx, cy + ry])
        }
        // Math shapes: frame top left, top right, bottom left (see `geom::MATH_KINDS`).
        k if crate::geom::is_math_shape(k) => {
            if r - l < 4.0 || b - t < 4.0 {
                return None;
            }
            (kind, vec![l, t, r, t, l, b])
        }
        _ => return None,
    };
    if !points.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some(Element::Shape(Shape {
        id: id.into(),
        k: stored_kind.into(),
        pen: pen.into(),
        c: color,
        w: width,
        p: points,
        d: None,
        f: None,
        extra: Default::default(),
    }))
}

/// Periods of the sine shape inside its frame.
const SINE_PERIODS: f64 = 2.0;

/// Points (x, y, x, y, …) of a sine wave from the left to the right edge of the frame, starting at the middle line
/// and going up first.
fn sine_points(l: f64, r: f64, t: f64, b: f64) -> Vec<f64> {
    const STEPS: usize = 64;
    let (cy, amplitude) = ((t + b) / 2.0, (b - t) / 2.0);
    (0..=STEPS)
        .flat_map(|i| {
            let f = i as f64 / STEPS as f64;
            let angle = std::f64::consts::TAU * SINE_PERIODS * f;
            // Rounded to 0.01 point: exact in the saved file and small.
            [l + (r - l) * f, cy - amplitude * angle.sin()].map(|v| (v * 100.0).round() / 100.0)
        })
        .collect()
}

/// Right-angle arrow along the drawn path (page points): axis-aligned legs with small round corners
/// (`curve_shapes::elbow_path`), stored as a curved arrow.
pub fn elbow_arrow_path(
    points: &[[f64; 2]],
    id: &str,
    pen: &str,
    color: i64,
    width: f64,
) -> Option<Element> {
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let p = crate::curve_shapes::elbow_path(points)?;
    Some(Element::Shape(Shape {
        id: id.into(),
        k: "CURVE_ARROW".into(),
        pen: pen.into(),
        c: color,
        w: width,
        p,
        d: None,
        f: None,
        extra: Default::default(),
    }))
}

/// Freehand arrow from the drawn path (page points): smoothed into a curved arrow (`CURVE_ARROW`). `None` for a path
/// shorter than 8 points or invalid values.
pub fn freehand_arrow(
    points: &[[f64; 2]],
    id: &str,
    pen: &str,
    color: i64,
    width: f64,
) -> Option<Element> {
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let p = crate::curve_shapes::smooth_arrow(points)?;
    Some(Element::Shape(Shape {
        id: id.into(),
        k: "CURVE_ARROW".into(),
        pen: pen.into(),
        c: color,
        w: width,
        p,
        d: None,
        f: None,
        extra: Default::default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geom, model::Element};

    #[test]
    fn a_sine_shape_is_a_curve_of_two_periods_inside_its_frame() {
        let Some(Element::Shape(sine)) = shape_from_drag(
            "SINE",
            (210.0, 100.0),
            (10.0, 40.0),
            "s",
            "BALLPOINT",
            0,
            2.0,
        ) else {
            panic!("sine");
        };
        assert_eq!(sine.k, "CURVE");
        assert!(crate::curve_shapes::is_curve(&sine.k));
        let pairs = sine.p.as_chunks::<2>().0;
        let near =
            |p: [f64; 2], x: f64, y: f64| (p[0] - x).abs() < 0.011 && (p[1] - y).abs() < 0.011;
        assert!(
            near(pairs[0], 10.0, 70.0),
            "starts on the middle line, left"
        );
        assert!(near(pairs[64], 210.0, 70.0), "ends there, right");
        // Up first: a crest after an eighth of the width, then a trough, then the second period.
        assert!(near(pairs[8], 35.0, 40.0), "{:?}", pairs[8]);
        assert!(near(pairs[24], 85.0, 100.0), "{:?}", pairs[24]);
        assert!(near(pairs[40], 135.0, 40.0), "{:?}", pairs[40]);
        assert!(near(pairs[56], 185.0, 100.0), "{:?}", pairs[56]);
        // Too flat or too narrow: no shape.
        assert!(
            shape_from_drag("SINE", (0.0, 0.0), (200.0, 2.0), "s", "BALLPOINT", 0, 2.0).is_none()
        );
        assert!(
            shape_from_drag("SINE", (0.0, 0.0), (6.0, 80.0), "s", "BALLPOINT", 0, 2.0).is_none()
        );
    }

    #[test]
    fn drag_controls_match_android_for_every_choice() {
        for (kind, stored_kind, controls) in [
            ("LINE", "LINE", vec![70.0, 100.0, 10.0, 20.0]),
            ("ARROW", "ARROW", vec![70.0, 100.0, 10.0, 20.0]),
            (
                "DOUBLE_ARROW",
                "DOUBLE_ARROW",
                vec![70.0, 100.0, 10.0, 20.0],
            ),
            ("RECT", "RECT", vec![10.0, 20.0, 70.0, 100.0]),
            (
                "ELLIPSE",
                "ELLIPSE",
                vec![40.0, 60.0, 70.0, 60.0, 40.0, 100.0],
            ),
            (
                "TRIANGLE",
                "POLY",
                vec![40.0, 20.0, 70.0, 100.0, 10.0, 100.0],
            ),
            ("DIAMOND", "DIAMOND", vec![10.0, 20.0, 70.0, 100.0]),
            ("STAR", "STAR", vec![10.0, 20.0, 70.0, 100.0]),
        ] {
            let element = shape_from_drag(
                kind,
                (70.0, 100.0),
                (10.0, 20.0),
                "shape",
                "FOUNTAIN",
                -65536,
                3.0,
            )
            .unwrap();
            let Element::Shape(shape) = &element else {
                panic!("expected shape")
            };
            assert_eq!(shape.k, stored_kind);
            assert_eq!(shape.p, controls);
            assert_eq!(shape.id, "shape");
            assert_eq!(shape.pen, "FOUNTAIN");
            assert_eq!(shape.c, -65536);
            assert_eq!(shape.w, 3.0);
            assert_eq!((shape.d, shape.f), (None, None));
            assert!(shape.extra.is_empty());
            assert!(geom::element_bounds(&element).is_some());
        }
    }

    #[test]
    fn math_shapes_use_a_three_point_frame_and_follow_rotation_exactly() {
        for (kind, _) in geom::MATH_KINDS {
            let element = shape_from_drag(
                kind,
                (90.0, 120.0),
                (10.0, 20.0),
                "m",
                "BALLPOINT",
                -16777216,
                2.0,
            )
            .unwrap();
            let Element::Shape(shape) = &element else {
                panic!("expected shape")
            };
            assert_eq!(shape.k, kind);
            assert_eq!(shape.p, vec![10.0, 20.0, 90.0, 20.0, 10.0, 120.0]);
            let paths = geom::shape_paths(&shape.k, &shape.p, shape.w).unwrap();
            assert!(!paths.is_empty() && paths.iter().all(|p| p.len() >= 2));
            let b = geom::element_bounds(&element).unwrap();
            // Filled strokes extend beyond the center line by half their width.
            assert!(
                b.l >= 6.0 && b.r <= 94.0 && b.t >= 16.0 && b.b <= 124.0,
                "{kind}: {b:?}"
            );
            // Rotated by 90°: the same shape, just rotated (affine mapping of the frame points).
            let turned = geom::map_element(&element, |x, y| (-y, x), 1.0, true);
            let Element::Shape(turned) = turned else {
                panic!()
            };
            assert_eq!(turned.k, kind, "bleibt eine Mathe-Form");
            let rotated = geom::shape_paths(&turned.k, &turned.p, turned.w).unwrap();
            for (a, b) in paths.iter().flatten().zip(rotated.iter().flatten()) {
                assert!((b[0] + a[1]).abs() < 0.02 && (b[1] - a[0]).abs() < 0.02);
            }
        }
        // Too flat: no math symbol from one stroke.
        assert!(
            shape_from_drag("SUM", (0.0, 0.0), (80.0, 2.0), "m", "BALLPOINT", 0, 1.0).is_none()
        );
        assert!(geom::is_math_shape("ROOT") && !geom::is_math_shape("RECT"));
    }

    #[test]
    fn drag_minimum_accepts_boundary_and_rejects_accidental_taps() {
        assert!(
            shape_from_drag("LINE", (0.0, 0.0), (7.99, 0.0), "id", "BALLPOINT", 0, 1.0).is_none()
        );
        let element =
            shape_from_drag("LINE", (0.0, 0.0), (8.0, 0.0), "id", "BALLPOINT", 0, 1.0).unwrap();
        let Element::Shape(shape) = element else {
            panic!("expected shape")
        };
        assert_eq!(shape.p, vec![0.0, 0.0, 8.0, 0.0]);
    }

    #[test]
    fn ellipse_rejects_flat_drags_and_rounds_near_circles_like_android() {
        assert!(shape_from_drag(
            "ELLIPSE",
            (0.0, 0.0),
            (3.99, 100.0),
            "id",
            "BALLPOINT",
            0,
            1.0
        )
        .is_none());
        let element = shape_from_drag(
            "ELLIPSE",
            (0.0, 0.0),
            (100.0, 96.0),
            "id",
            "BALLPOINT",
            0,
            1.0,
        )
        .unwrap();
        let Element::Shape(shape) = element else {
            panic!("expected shape")
        };
        assert_eq!(shape.p, vec![50.0, 48.0, 99.0, 48.0, 50.0, 97.0]);
    }

    #[test]
    fn invalid_coordinates_widths_and_unknown_kinds_are_rejected() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for (start, end) in [
                ((bad, 0.0), (100.0, 100.0)),
                ((0.0, bad), (100.0, 100.0)),
                ((0.0, 0.0), (bad, 100.0)),
                ((0.0, 0.0), (100.0, bad)),
            ] {
                assert!(shape_from_drag("RECT", start, end, "id", "BALLPOINT", 0, 1.0).is_none());
            }
        }
        for width in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(shape_from_drag(
                "RECT",
                (0.0, 0.0),
                (100.0, 100.0),
                "id",
                "BALLPOINT",
                0,
                width
            )
            .is_none());
        }
        assert!(shape_from_drag(
            "UNKNOWN",
            (0.0, 0.0),
            (100.0, 100.0),
            "id",
            "BALLPOINT",
            0,
            1.0
        )
        .is_none());
        assert!(shape_from_drag(
            "RECT",
            (-f64::MAX, 0.0),
            (f64::MAX, 100.0),
            "id",
            "BALLPOINT",
            0,
            1.0
        )
        .is_none());
    }
}
