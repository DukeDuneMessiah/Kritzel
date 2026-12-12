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
            ("CURVE", sine_points(l, r, t, b, SINE_PERIODS))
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
        extra: if kind == "SINE" {
            // Only a sine made here can be given another number of periods later.
            std::iter::once((SINE_KEY.to_owned(), SINE_PERIODS.into())).collect()
        } else {
            Default::default()
        },
    }))
}

/// Frame (left, right, top, bottom) of the points of a sine shape.
fn sine_frame(shape: &Shape) -> Option<(f64, f64, f64, f64)> {
    let pairs = shape.p.as_chunks::<2>().0;
    let l = pairs.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let r = pairs.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let t = pairs.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let b = pairs.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    (pairs.len() > 2 && [l, r, t, b].iter().all(|v| v.is_finite()) && r - l > 0.0 && b - t > 0.0)
        .then_some((l, r, t, b))
}

/// Number of periods of a sine shape, when it is one that can still be adjusted: made as a sine and not turned or
/// otherwise reshaped since (its points still are the wave of its frame).
pub fn sine_periods(shape: &Shape) -> Option<u32> {
    let n = u32::try_from(shape.extra.get(SINE_KEY)?.as_u64()?).ok()?;
    if shape.k != "CURVE" || !(1..=SINE_MAX_PERIODS).contains(&n) {
        return None;
    }
    let (l, r, t, b) = sine_frame(shape)?;
    let wave = sine_points(l, r, t, b, n);
    let same = wave.len() == shape.p.len()
        && wave
            .iter()
            .zip(&shape.p)
            .all(|(a, c)| (a - c).abs() < 0.02 * (r - l).max(b - t).max(1.0));
    same.then_some(n)
}

/// Resample a stored sine from its affine basis. Its polyline stays in the file for older readers
/// and for edits that change the path itself. Scaling, rotating and mirroring preserve the basis.
pub(crate) fn smooth_sine(shape: &Shape, scale: f64) -> Option<Vec<f64>> {
    let periods = shape.extra.get(SINE_KEY)?.as_u64()?;
    let points = shape.p.as_chunks::<2>().0;
    if shape.k != "CURVE"
        || points.len() != 65
        || !(1..=u64::from(SINE_MAX_PERIODS)).contains(&periods)
    {
        return None;
    }
    let [x, y] = points[0];
    let [dx, dy] = [points[64][0] - x, points[64][1] - y];
    let omega = std::f64::consts::TAU * periods as f64;
    let mut amplitude = [0.0, 0.0];
    for (index, &[px, py]) in points.iter().enumerate() {
        let t = index as f64 / 64.0;
        let wave = (omega * t).sin();
        amplitude[0] += wave * (px - x - dx * t) / 32.0;
        amplitude[1] += wave * (py - y - dy * t) / 32.0;
    }
    let magnitude = amplitude[0].hypot(amplitude[1]);
    let sample = |t: f64| {
        let wave = (omega * t).sin();
        [
            x + dx * t + amplitude[0] * wave,
            y + dy * t + amplitude[1] * wave,
        ]
    };
    let steps = (omega * (magnitude * scale / 2.0).sqrt()).ceil() as usize;
    if steps <= 64 {
        return None;
    }
    let tolerance = 0.025 + 0.001 * dx.hypot(dy).max(magnitude);
    if points.iter().enumerate().any(|(index, &[px, py])| {
        let [a, b] = sample(index as f64 / 64.0);
        !(px - a).hypot(py - b).is_finite() || (px - a).hypot(py - b) > tolerance
    }) {
        return None;
    }
    let steps = steps.min(4096);
    Some(
        (0..=steps)
            .flat_map(|index| sample(index as f64 / steps as f64))
            .collect(),
    )
}

/// Gives a sine shape another number of periods; its frame (position and size) stays. False when it is not an
/// adjustable sine or the number is out of range.
pub fn set_sine_periods(shape: &mut Shape, periods: u32) -> bool {
    if !(1..=SINE_MAX_PERIODS).contains(&periods) || sine_periods(shape).is_none() {
        return false;
    }
    let Some((l, r, t, b)) = sine_frame(shape) else {
        return false;
    };
    shape.p = sine_points(l, r, t, b, periods);
    shape.extra.insert(SINE_KEY.to_owned(), periods.into());
    true
}

/// Periods ("repetitions") a new sine shape has inside its frame.
pub const SINE_PERIODS: u32 = 2;
/// Most repetitions the user can choose.
pub const SINE_MAX_PERIODS: u32 = 8;
/// Key in a shape's extra data that marks a sine drawn with an adjustable number of periods (the value).
pub const SINE_KEY: &str = "sine";

/// Points (x, y, x, y, …) of a sine wave from the left to the right edge of the frame, starting at the middle line
/// and going up first.
fn sine_points(l: f64, r: f64, t: f64, b: f64, periods: u32) -> Vec<f64> {
    const STEPS: usize = 64;
    let (cy, amplitude) = ((t + b) / 2.0, (b - t) / 2.0);
    (0..=STEPS)
        .flat_map(|i| {
            let f = i as f64 / STEPS as f64;
            let angle = std::f64::consts::TAU * f64::from(periods) * f;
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

    /// User request 2026-12-09: the number of repetitions of a sine is adjustable.
    #[test]
    fn a_sine_gets_another_number_of_periods_and_keeps_its_frame() {
        let Some(Element::Shape(mut sine)) = shape_from_drag(
            "SINE",
            (10.0, 40.0),
            (210.0, 100.0),
            "s",
            "BALLPOINT",
            0,
            2.0,
        ) else {
            panic!("sine");
        };
        assert_eq!(sine_periods(&sine), Some(2));
        assert!(set_sine_periods(&mut sine, 5));
        assert_eq!(sine_periods(&sine), Some(5));
        let (l, r, t, b) = sine_frame(&sine).unwrap();
        assert_eq!((l, r, t, b), (10.0, 210.0, 40.0, 100.0));
        // Five crests: count the sign changes of the wave around the middle line.
        let ys: Vec<f64> = sine
            .p
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| p[1] - 70.0)
            .collect();
        let up = ys.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert_eq!(up, 5, "starts going up, five troughs");
        assert!(!set_sine_periods(&mut sine, 9));
        assert!(!set_sine_periods(&mut sine, 0));
        // An older sine (no marker) or a reshaped one is left alone.
        sine.extra.remove(SINE_KEY);
        assert!(!set_sine_periods(&mut sine, 3));
        sine.extra.insert(SINE_KEY.into(), 5.into());
        sine.p[11] += 9.0;
        assert_eq!(sine_periods(&sine), None);
    }

    #[test]
    fn sine_and_ellipse_gain_detail_at_high_zoom_and_edited_sines_keep_their_path() {
        let make = |kind| match shape_from_drag(
            kind,
            (10.0, 40.0),
            (210.0, 100.0),
            "shape",
            "BALLPOINT",
            0,
            2.0,
        ) {
            Some(Element::Shape(shape)) => shape,
            _ => panic!("missing {kind}"),
        };
        let mut sine = make("SINE");
        for pair in sine.p.as_chunks_mut::<2>().0 {
            *pair = [400.0 - pair[1] * 3.0, pair[0] * 2.0];
        }
        let normal = crate::geom::shape_outline_at_scale(&sine, 1.0);
        let enlarged = crate::geom::shape_outline_at_scale(&sine, 100.0);
        assert!(enlarged.len() > normal.len());
        assert_eq!(enlarged[..2], sine.p[..2]);
        sine.p[11] += 20.0;
        assert_eq!(
            crate::geom::shape_outline_at_scale(&sine, 100.0).len(),
            65 * 3
        );
        let ellipse = make("ELLIPSE");
        assert!(
            crate::geom::shape_outline_at_scale(&ellipse, 100.0).len()
                > crate::geom::shape_outline(&ellipse).len()
        );
    }

    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_scalable_shapes() {
        use crate::KritzelFile;
        use serde_json::{from_value, json};
        use std::{fs, path::Path};
        let meta = from_value(json!({
            "id": "beispiel-formen-zoom",
            "title": "Beispiel: Formen beim Zoomen",
            "pages": [{"id":"p1","w":595,"h":842,"tpl":"GRID"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        let page = file.pages.get_mut("p1").unwrap();
        page.elements.push(
            from_value(json!({
                "t":"x","id":"title","text":"Formen vergrössern und hineinzoomen",
                "x":40,"y":28,"size":22,"c":-14540254
            }))
            .unwrap(),
        );
        for (index, (kind, x, y, width, height)) in [
            ("SINE", 45., 86., 500., 144.),
            ("SUM", 45., 285., 105., 110.),
            ("PRODUCT", 211., 285., 105., 110.),
            ("STAR", 420., 285., 105., 110.),
            ("INTEGRAL", 60., 450., 52., 130.),
            ("IINT", 181., 450., 75., 130.),
            ("IIINT", 311., 450., 100., 130.),
            ("OINT", 462., 450., 65., 130.),
            ("OIINT", 69., 657., 84., 130.),
            ("ELLIPSE", 234., 657., 270., 130.),
        ]
        .into_iter()
        .enumerate()
        {
            page.elements.push(
                shape_from_drag(
                    kind,
                    (x, y),
                    (x + width, y + height),
                    &format!("shape-{index}"),
                    "BALLPOINT",
                    -14540254,
                    2.5,
                )
                .unwrap(),
            );
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/formen-zoom");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Beispiel Formen beim Zoomen.kritzel"),
            file.write().unwrap(),
        )
        .unwrap();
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
