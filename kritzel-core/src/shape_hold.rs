//! Timing rules from the legacy Android InkPageView.kt. The host schedules repaints and ends every contact.
use crate::shape_recognition::{recognize_polyline, recognize_shape, Recognition, RecognizedShape};
use crate::{
    geom::{primary_shape_axis, Bounds},
    model::Element,
    selection::{self, Transform},
    snap::{AngleSnap, CardinalSnap},
};

/// Default hold time in ms (Android parity). The second (polyline) stage follows `POLYLINE_EXTRA_MS` later.
pub const DEFAULT_HOLD_MS: u64 = 380;
const POLYLINE_EXTRA_MS: u64 = 180;

/// Allowed hold times; anything else falls back to the default.
pub fn clamp_hold_ms(ms: u64) -> u64 {
    ms.clamp(150, 1200)
}

/// Lines keep their start, other shapes rotate around their center.
#[derive(Clone, Copy, Debug)]
pub struct Adjustment {
    center: (f64, f64),
    start: (f64, f64),
    min_move: f64,
    endpoint: bool,
    heading: Option<f64>,
    /// Lines snap to multiples of 45°.
    line_snap: AngleSnap,
    /// Other shapes snap their heading to the axes.
    rotate_snap: CardinalSnap,
    /// Master switch "Einrasten": when off the angle stays free.
    magnet: bool,
}

impl Adjustment {
    pub fn new(shapes: &[Element], contact: (f64, f64), zoom: f64) -> Option<Self> {
        if !contact.0.is_finite() || !contact.1.is_finite() || !zoom.is_finite() || zoom <= 0.0 {
            return None;
        }
        let line = match shapes {
            [Element::Shape(shape)]
                if matches!(shape.k.as_str(), "LINE" | "ARROW" | "DOUBLE_ARROW")
                    && shape.p.len() == 4 =>
            {
                Some((shape.p[0], shape.p[1]))
            }
            _ => None,
        };
        // Curved arrows grow from their start like straight ones: the tip follows the pen.
        let anchored = line.or_else(|| match shapes {
            [Element::Shape(shape)] if shape.k == "CURVE_ARROW" => {
                Some((*shape.p.first()?, *shape.p.get(1)?))
            }
            _ => None,
        });
        let center = if let Some(start) = anchored {
            start
        } else {
            shapes
                .iter()
                .filter_map(selection::bounds)
                .reduce(Bounds::union)?
                .center()
        };
        let min_move = 3.0 / zoom;
        let heading = match shapes {
            [Element::Shape(shape)] => {
                let [x, y] = primary_shape_axis(shape);
                Some(y.atan2(x))
            }
            _ => None,
        };
        ((contact.0 - center.0).hypot(contact.1 - center.1) >= min_move).then_some(Self {
            center,
            start: contact,
            min_move,
            endpoint: line.is_some(),
            heading,
            line_snap: AngleSnap::new(45.0),
            rotate_snap: CardinalSnap::default(),
            magnet: true,
        })
    }

    /// Switch the angle magnet on or off (setting "Einrasten").
    pub fn with_magnet(mut self, on: bool) -> Self {
        self.magnet = on;
        self
    }

    pub fn preview(
        &mut self,
        originals: &[Element],
        contact: (f64, f64),
    ) -> Result<Vec<Element>, String> {
        if !contact.0.is_finite() || !contact.1.is_finite() {
            return Err("Ungültige Position für die Formvorschau.".into());
        }
        if (contact.0 - self.start.0).hypot(contact.1 - self.start.1) < self.min_move {
            return Ok(originals.to_vec());
        }
        let (cx, cy) = self.center;
        let (x, y) = (contact.0 - cx, contact.1 - cy);
        let radius = x.hypot(y);
        if self.endpoint {
            if let [Element::Shape(line)] = originals {
                if line.p.len() == 4 {
                    let mut tip = [contact.0, contact.1];
                    if radius.is_finite() && radius >= self.min_move {
                        if let Some(angle) = self
                            .magnet
                            .then(|| self.line_snap.target(y.atan2(x)))
                            .flatten()
                        {
                            let (sin, cos) = angle.sin_cos();
                            let clean = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
                            tip = [cx + radius * clean(cos), cy + radius * clean(sin)];
                        }
                    }
                    let mut line = line.clone();
                    line.p[2..4].copy_from_slice(&tip);
                    return Ok(vec![Element::Shape(line)]);
                }
            }
        }
        let (a, b) = (self.start.0 - cx, self.start.1 - cy);
        let scale = (radius / a.hypot(b)).clamp(0.15, 12.0);
        let angle = if radius < self.min_move {
            0.0
        } else {
            let angle = (a * y - b * x).atan2(a * x + b * y);
            if let (Some(heading), true) = (self.heading, self.magnet) {
                let heading = heading + angle;
                self.rotate_snap
                    .target(heading)
                    .map_or(angle, |target| angle + (target - heading))
            } else {
                angle
            }
        };
        let transform = Transform {
            scale,
            degrees: angle.to_degrees(),
            anchor_x: cx,
            anchor_y: cy,
            ..Default::default()
        };
        originals
            .iter()
            .map(|original| {
                let mut result = selection::transform(original, transform)?;
                if let (Element::Shape(original), Element::Shape(result)) = (original, &mut result)
                {
                    result.w = original.w;
                }
                Ok(result)
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Shape,
    Polyline,
}

pub struct ShapeHold {
    anchor: Option<[f64; 2]>,
    pending: Option<(u64, Stage)>,
    snapped: bool,
    delay_ms: u64,
}

impl Default for ShapeHold {
    fn default() -> Self {
        Self {
            anchor: None,
            pending: None,
            snapped: false,
            delay_ms: DEFAULT_HOLD_MS,
        }
    }
}

impl ShapeHold {
    /// Hold time before the stroke becomes a shape (setting "Haltezeit").
    pub fn set_delay_ms(&mut self, ms: u64) {
        self.delay_ms = clamp_hold_ms(ms);
    }

    /// Start and length of the running wait, for the progress ring: (start_ms, deadline_ms).
    pub fn wait(&self) -> Option<(u64, u64)> {
        let (deadline, stage) = self.pending?;
        matches!(stage, Stage::Shape).then(|| (deadline.saturating_sub(self.delay_ms), deadline))
    }

    pub fn moved(&mut self, now_ms: u64, x: f64, y: f64) {
        if self.snapped || !x.is_finite() || !y.is_finite() {
            return;
        }
        // Input in logical screen points, independent of the page zoom.
        if self.anchor.is_none_or(|[a, b]| (x - a).hypot(y - b) > 8.0) {
            self.anchor = Some([x, y]);
            self.pending = Some((now_ms.saturating_add(self.delay_ms), Stage::Shape));
        }
    }

    pub fn deadline(&self) -> Option<u64> {
        self.pending.map(|(deadline, _)| deadline)
    }

    pub fn tick(&mut self, now_ms: u64, points: &[f64]) -> Option<Recognition> {
        self.tick_at_zoom(now_ms, points, 1.0)
    }

    /// Like [`Self::tick`] for a view zoomed by `zoom`: the recognition rules (minimum sizes, tolerances) are tuned in
    /// units of about one screen point, so the page points are scaled to screen size first and the result scaled back.
    /// Small shapes drawn deep inside the page are recognized like large ones.
    pub fn tick_at_zoom(&mut self, now_ms: u64, points: &[f64], zoom: f64) -> Option<Recognition> {
        let scale = if zoom.is_finite() && zoom > 0.0 {
            zoom.clamp(0.05, 200.0)
        } else {
            1.0
        };
        if (scale - 1.0).abs() < 1e-9 {
            return self.tick_page(now_ms, points);
        }
        let scaled: Vec<f64> = points
            .iter()
            .enumerate()
            .map(|(i, v)| if i % 3 == 2 { *v } else { v * scale })
            .collect();
        let back = |shape: &mut RecognizedShape| shape.points.iter_mut().for_each(|v| *v /= scale);
        let mut recognized = self.tick_page(now_ms, &scaled)?;
        match &mut recognized {
            Recognition::Shape(shape) => back(shape),
            Recognition::Polyline(lines) => lines.iter_mut().for_each(back),
        }
        Some(recognized)
    }

    fn tick_page(&mut self, now_ms: u64, points: &[f64]) -> Option<Recognition> {
        let (deadline, stage) = self.pending?;
        if now_ms < deadline {
            return None;
        }
        self.pending = None;
        // 4 points (12 floats) suffice for fast straight strokes on 60 Hz tablets while rejecting taps.
        if points.len() < 12 {
            return None;
        }
        let recognized = match stage {
            // Math symbols (∫, Σ, √) first: their rules are strict and exclude the other shapes.
            Stage::Shape => crate::math_symbols::recognize_math(points)
                .or_else(|| recognize_shape(points))
                .map(Recognition::Shape)
                .or_else(|| {
                    let wait = self.delay_ms + POLYLINE_EXTRA_MS;
                    self.pending = Some((now_ms.saturating_add(wait), Stage::Polyline));
                    None
                }),
            Stage::Polyline => recognize_polyline(points).map(Recognition::Polyline),
        };
        self.snapped = recognized.is_some();
        recognized
    }

    pub fn cancel(&mut self) {
        // Keep the configured hold time across strokes.
        *self = Self {
            delay_ms: self.delay_ms,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink(vertices: &[[f64; 2]]) -> Vec<f64> {
        let mut points = Vec::new();
        for line in vertices.windows(2) {
            for j in 0..8 {
                let t = j as f64 / 8.0;
                points.extend([
                    line[0][0] + (line[1][0] - line[0][0]) * t,
                    line[0][1] + (line[1][1] - line[0][1]) * t,
                    0.5,
                ]);
            }
        }
        let [x, y] = *vertices.last().unwrap();
        points.extend([x, y, 0.5]);
        points
    }

    #[test]
    fn small_shapes_deep_in_a_zoomed_page_are_recognized_like_large_ones() {
        // A 6 x 5 page-point rectangle drawn at zoom 12 is 72 x 60 screen points.
        let rect = ink(&[[0., 0.], [6., 0.], [6., 5.], [0., 5.], [0., 0.]]);
        let mut hold = ShapeHold::default();
        hold.moved(0, 0.0, 0.0);
        assert!(hold.tick_at_zoom(380, &rect, 1.0).is_none());
        hold.cancel();
        hold.moved(0, 0.0, 0.0);
        let Some(Recognition::Shape(found)) = hold.tick_at_zoom(380, &rect, 12.0) else {
            panic!("Rechteck fehlt")
        };
        assert_eq!(found.kind, "RECT");
        assert!(
            found.points.iter().all(|v| (-0.01..=6.01).contains(v)),
            "{:?}",
            found.points
        );
    }

    #[test]
    fn quiet_time_restarts_only_after_real_movement_and_cancel_clears_it() {
        let points = ink(&[[0., 0.], [40., 2.]]);
        let mut hold = ShapeHold::default();
        hold.moved(100, 30.0, 0.0);
        hold.moved(110, 38.0, 0.0);
        assert_eq!(hold.deadline(), Some(480));
        hold.moved(180, 40.0, 0.0);
        assert_eq!(hold.deadline(), Some(560));
        assert!(hold.tick(559, &points).is_none());
        let Some(Recognition::Shape(line)) = hold.tick(560, &points) else {
            panic!("Linie fehlt")
        };
        assert_eq!(line.points, [0.0, 0.0, 40.0, 0.0]);
        hold.moved(700, 70.0, 0.0);
        assert_eq!(hold.deadline(), None);
        hold.cancel();
        hold.moved(800, 5.0, 0.0);
        assert_eq!(hold.deadline(), Some(1180));
        hold.cancel();
        assert!(hold.tick(1180, &points).is_none());
    }

    #[test]
    fn open_polyline_waits_for_the_second_stage_and_handwriting_stays_ink() {
        let points = ink(&[[0., 0.], [60., 1.], [59., 61.], [0., 62.]]);
        let mut hold = ShapeHold::default();
        hold.moved(0, 0.0, 0.0);
        assert!(hold.tick(380, &points).is_none());
        assert_eq!(hold.deadline(), Some(940));
        assert!(hold.tick(939, &points).is_none());
        let Some(Recognition::Polyline(lines)) = hold.tick(940, &points) else {
            panic!("Linienzug fehlt")
        };
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].points, [0.0, 0.5, 59.5, 0.5]);
        let scribble = ink(&[
            [0., 0.],
            [5., -8.],
            [7., 6.],
            [10., -9.],
            [13., 6.],
            [16., -8.],
            [19., 5.],
        ]);
        hold.cancel();
        hold.moved(0, 19.0, 5.0);
        assert!(hold.tick(380, &scribble).is_none());
        assert!(hold.tick(940, &scribble).is_none());
    }

    #[test]
    fn recognizes_rectangle_triangle_and_rotated_ellipse() {
        let rect = ink(&[[0., 0.], [60., 0.], [60., 50.], [0., 50.], [0., 0.]]);
        assert_eq!(recognize_shape(&rect).unwrap().kind, "RECT");
        let triangle = ink(&[[0., 0.], [60., 0.], [30., 50.], [0., 0.]]);
        assert_eq!(recognize_shape(&triangle).unwrap().kind, "POLY");
        let ellipse: Vec<_> = (0..=100)
            .flat_map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 100.0;
                let (x, y) = (60.0 * a.cos(), 28.0 * a.sin());
                let (s, c) = 0.5_f64.sin_cos();
                [20.0 + x * c - y * s, 50.0 + x * s + y * c, 0.5]
            })
            .collect();
        let ellipse = recognize_shape(&ellipse).unwrap();
        assert_eq!(ellipse.kind, "ELLIPSE");
        assert!(ellipse.points.iter().all(|p| p.is_finite()));
        assert!(recognize_shape(&[f64::NAN; 18]).is_none());
    }

    #[test]
    fn rounded_corner_geometry_stays_editable_during_scale_and_rotation() {
        let rect = ink(&[[0., 0.], [60., 0.], [60., 50.], [0., 50.], [0., 0.]]);
        let shape = recognize_shape(&rect).unwrap();
        let element = shape.as_element(shape.points.clone(), "BALLPOINT", -1, 1.53);
        let Element::Shape(rounded) = &element else {
            unreachable!()
        };
        let outline = crate::geom::shape_outline(rounded);
        let Some(Element::Shape(manual)) = crate::shapes::shape_from_drag(
            "RECT",
            (0.0, 0.0),
            (60.0, 50.0),
            "",
            "BALLPOINT",
            -1,
            1.53,
        ) else {
            unreachable!()
        };
        assert_eq!(outline, crate::geom::shape_outline(&manual));
        assert!(outline.len() > 15);
        assert_eq!(&outline[..2], &[0.0, 1.25]);
        assert_eq!(outline[0..3], outline[outline.len() - 3..]);
        assert!(!outline
            .as_chunks::<3>()
            .0
            .iter()
            .any(|p| p[0] == 0.0 && p[1] == 0.0));
        let originals = [element];
        let mut gesture = Adjustment::new(&originals, (60.0, 50.0), 1.0).unwrap();
        assert_eq!(
            gesture.preview(&originals, (61.0, 50.0)).unwrap(),
            originals
        );
        let rotated = gesture.preview(&originals, (80.0, 100.0)).unwrap();
        let [Element::Shape(rotated)] = rotated.as_slice() else {
            unreachable!()
        };
        assert_eq!(rotated.k, "POLY");
        assert_eq!(rotated.p.len(), 8);
        assert_eq!(rotated.w, 1.53);
        assert!(crate::geom::shape_outline(rotated).len() > 15);
    }

    #[test]
    fn held_line_keeps_the_original_start_even_after_snapping() {
        let recognized = recognize_shape(&ink(&[[10., 20.], [110., 20.]])).unwrap();
        let start = recognized.points[..2].to_vec();
        let originals = [recognized.as_element(vec![12., 22., 110., 22.], "BALLPOINT", -1, 2.)];
        let mut gesture = Adjustment::new(&originals, (110., 20.), 1.).unwrap();
        let resized = gesture.preview(&originals, (35., 80.)).unwrap();
        assert!(
            matches!(&resized[0], Element::Shape(line) if line.p[..2] == start && line.p[2..] == [35., 80.])
        );
    }

    #[test]
    fn held_arrow_snaps_to_both_axes_without_changing_its_anchor_or_length() {
        let originals = [crate::shapes::shape_from_drag(
            "ARROW",
            (10., 20.),
            (110., 20.),
            "",
            "BALLPOINT",
            -1,
            2.,
        )
        .unwrap()];
        let mut gesture = Adjustment::new(&originals, (110., 20.), 1.).unwrap();
        for (degrees, expected) in [
            (3_f64, Some([110., 20.])),
            (7., Some([110., 20.])),
            (10., None),
            (87., Some([10., 120.])),
            (97., Some([10., 120.])),
            (101., None),
        ] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let contact = (10. + 100. * cos, 20. + 100. * sin);
            let preview = gesture.preview(&originals, contact).unwrap();
            let [Element::Shape(arrow)] = preview.as_slice() else {
                unreachable!()
            };
            assert_eq!(&arrow.p[..2], &[10., 20.]);
            if let Some(expected) = expected {
                let fixed = usize::from(expected[0] != 10.);
                assert_eq!(arrow.p[2 + fixed], expected[fixed]);
                assert!((arrow.p[3 - fixed] - expected[1 - fixed]).abs() < 1e-10);
            } else {
                assert_eq!(&arrow.p[2..], &[contact.0, contact.1]);
            }
        }
    }

    #[test]
    fn held_line_snaps_to_45_degrees_with_hysteresis_and_only_with_the_magnet() {
        let originals = [crate::shapes::shape_from_drag(
            "LINE",
            (10., 20.),
            (110., 20.),
            "",
            "BALLPOINT",
            -1,
            2.,
        )
        .unwrap()];
        let at = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            (10. + 100. * cos, 20. + 100. * sin)
        };
        let tip = |preview: Vec<Element>| match &preview[0] {
            Element::Shape(line) => (line.p[2], line.p[3]),
            _ => unreachable!(),
        };
        let mut gesture = Adjustment::new(&originals, (110., 20.), 1.).unwrap();
        let (x, y) = tip(gesture.preview(&originals, at(43.)).unwrap());
        assert!((x - at(45.).0).abs() < 1e-9 && (y - at(45.).1).abs() < 1e-9);
        // Engaged: stays at 45° up to 8° away, then lets go.
        let (x, _) = tip(gesture.preview(&originals, at(52.)).unwrap());
        assert!((x - at(45.).0).abs() < 1e-9);
        assert_eq!(tip(gesture.preview(&originals, at(56.)).unwrap()), at(56.));
        // Magnet off: the angle stays free.
        let mut free = Adjustment::new(&originals, (110., 20.), 1.)
            .unwrap()
            .with_magnet(false);
        assert_eq!(tip(free.preview(&originals, at(43.)).unwrap()), at(43.));
        assert_eq!(tip(free.preview(&originals, at(2.)).unwrap()), at(2.));
    }

    #[test]
    fn hold_time_is_configurable_and_kept_across_strokes() {
        let mut hold = ShapeHold::default();
        hold.set_delay_ms(600);
        hold.moved(1000, 0., 0.);
        assert_eq!(hold.deadline(), Some(1600));
        assert_eq!(hold.wait(), Some((1000, 1600)));
        hold.cancel();
        hold.moved(0, 0., 0.);
        assert_eq!(hold.deadline(), Some(600));
        hold.set_delay_ms(10);
        hold.cancel();
        hold.moved(0, 0., 0.);
        assert_eq!(hold.deadline(), Some(150));
    }

    #[test]
    fn held_single_stroke_arrow_keeps_the_first_point_and_follows_the_pen() {
        for angle in [0.0_f64, 0.7, 2.8] {
            let (sin, cos) = angle.sin_cos();
            let vertices = [[0., 0.], [100., 0.], [78., -16.], [80., 15.], [99., 1.]]
                .map(|[x, y]| [20. + x * cos - y * sin, 40. + x * sin + y * cos]);
            let recognized = recognize_shape(&ink(&vertices)).unwrap();
            assert_eq!(recognized.kind, "ARROW");
            let originals = [recognized.as_element(vec![18., 38., 110., 38.], "BALLPOINT", -1, 2.)];
            let mut gesture = Adjustment::new(&originals, (99., 41.), 1.).unwrap();
            let resized = gesture.preview(&originals, (35., 80.)).unwrap();
            assert!(
                matches!(&resized[0], Element::Shape(arrow) if arrow.p == [20., 40., 35., 80.])
            );
        }
        let check = ink(&[[0., 10.], [20., 30.], [80., 0.]]);
        assert!(recognize_shape(&check).is_none_or(|shape| shape.kind != "ARROW"));
    }

    #[test]
    fn arrow_with_a_small_head_or_extra_bends_matches_the_arrow_tool() {
        for vertices in [
            vec![
                [0., 0.],
                [120., 7.],
                [320., 0.],
                [306., -7.],
                [308., 7.],
                [319., 1.],
            ],
            vec![
                [0., 0.],
                [92., -5.],
                [105., 0.],
                [82., -16.],
                [104., 1.],
                [83., 15.],
            ],
            vec![
                [0., 0.],
                [105., 0.],
                [92., -14.],
                [83., -17.],
                [86., -2.],
                [83., 15.],
                [104., 2.],
            ],
        ] {
            let recognized = recognize_shape(&ink(&vertices)).unwrap();
            let [tip_x, tip_y] = vertices
                .iter()
                .copied()
                .max_by(|a, b| a[0].total_cmp(&b[0]))
                .unwrap();
            assert_eq!(recognized.points, [0.0, 0.0, tip_x, tip_y]);
            let expected = crate::shapes::shape_from_drag(
                "ARROW",
                (0.0, 0.0),
                (tip_x, tip_y),
                "",
                "BALLPOINT",
                -1,
                2.0,
            )
            .unwrap();
            assert_eq!(
                recognized.as_element(recognized.points.clone(), "BALLPOINT", -1, 2.0),
                expected
            );
        }
        for vertices in [
            [[0., 0.], [105., 0.], [86., -14.], [93., -5.], [83., -17.]],
            [[0., 0.], [105., 0.], [83., -15.], [73., 20.], [51., 39.]],
        ] {
            assert!(recognize_shape(&ink(&vertices)).is_none_or(|shape| shape.kind != "ARROW"));
        }
    }
}
