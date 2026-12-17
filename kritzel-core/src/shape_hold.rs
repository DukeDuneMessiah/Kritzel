//! Timing rules from the legacy Android InkPageView.kt. The host schedules repaints and ends every contact.
use crate::shape_recognition::{recognize_angle, recognize_shape, Recognition, RecognizedShape};
use crate::{
    geom::{primary_shape_axis, Bounds},
    model::Element,
    selection::{self, Transform},
    snap::{AngleSnap, CardinalSnap},
};

/// Default hold time in ms (Android parity).
pub const DEFAULT_HOLD_MS: u64 = 380;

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
    /// A held angle: the point (0 or 2) of the leg whose end follows the pen; the vertex stays.
    angle_leg: Option<usize>,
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
        // A held angle turns about its vertex: the leg the pen rests on (the one drawn last) follows it.
        let angle_leg = match shapes {
            [Element::Shape(shape)] => crate::angle_shape::Angle::of(shape).map(|angle| {
                let away = |p: [f64; 2]| (p[0] - contact.0).hypot(p[1] - contact.1);
                (
                    if away(angle.first) < away(angle.second) {
                        0
                    } else {
                        2
                    },
                    (angle.vertex[0], angle.vertex[1]),
                )
            }),
            _ => None,
        };
        let anchored = anchored.or(angle_leg.map(|(_, vertex)| vertex));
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
            angle_leg: angle_leg.map(|(index, _)| index),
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
        if let (Some(index), [Element::Shape(original)]) = (self.angle_leg, originals) {
            if !radius.is_finite() || radius < self.min_move {
                return Ok(originals.to_vec());
            }
            let mut moved = original.clone();
            if let Some(point) = moved.p.get_mut(2 * index..2 * index + 2) {
                point.copy_from_slice(&[contact.0, contact.1]);
            }
            if self.magnet {
                crate::angle_shape::snap_leg(&mut moved, index);
            }
            return Ok(vec![Element::Shape(moved)]);
        }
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

/// The pen may wander this far (screen points) from where the wait began.
const REST_RADIUS: f64 = 8.0;
/// Writing inside that circle is not resting: after more than `REST_STEPS` moves of `REST_STEP` points each the wait
/// starts again. Small handwriting otherwise counted as a resting pen.
const REST_STEP: f64 = 4.0;
const REST_STEPS: u8 = 4;
/// Share of a new position in the smoothed one: the jitter of a resting pen is not movement.
const REST_SMOOTH: f64 = 0.25;

/// What a held stroke may become in math mode, where most strokes are signs of a calculation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MathRules {
    /// Round, square, curly brackets and absolute value bars stay ink.
    pub no_brackets: bool,
}

impl MathRules {
    /// Sizes in screen points: clearly larger than handwriting, so a "0", a "Δ" or an implication arrow stays ink.
    const CLOSED_MIN: f64 = 56.0;
    const ARROW_MIN: f64 = 90.0;
    // Screen points, above the width of ordinary handwritten formula marks.
    const LINE_MIN: f64 = 180.0;

    /// Math signs, large closed shapes, long arrows and deliberate long lines. Formula-sized lines stay ink,
    /// so a held minus, fraction bar or absolute value bar can still be used as part of a formula.
    fn allows(self, found: &Recognition, ink: &[f64]) -> bool {
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for point in ink.as_chunks::<3>().0 {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        let (w, h) = (max[0] - min[0], max[1] - min[1]);
        // A held angle in a formula is the sign ∠ (or a "<"): it stays ink.
        if matches!(found, Recognition::Polyline(_)) {
            return false;
        }
        found.shapes().iter().all(|shape| {
            if crate::geom::is_math_shape(shape.kind) {
                return !(self.no_brackets
                    && ["PAREN", "BRACKET", "BRACE", "ABS"]
                        .iter()
                        .any(|name| shape.kind.starts_with(name)));
            }
            match shape.kind {
                "ARROW" | "DOUBLE_ARROW" | "CURVE_ARROW" => w.hypot(h) >= Self::ARROW_MIN,
                "LINE" => w.hypot(h) >= Self::LINE_MIN,
                "ARC" | "CURVE" => false,
                _ => w.min(h) >= Self::CLOSED_MIN,
            }
        })
    }
}

pub struct ShapeHold {
    anchor: Option<[f64; 2]>,
    pending: Option<u64>,
    snapped: bool,
    delay_ms: u64,
    math: Option<MathRules>,
    /// The user's own examples of math signs (`stroke_template`); empty = the rules alone.
    templates: std::sync::Arc<crate::stroke_template::TemplateSet>,
    /// Smoothed position, last counted position and number of counted moves since the wait began.
    smooth: [f64; 2],
    step: [f64; 2],
    steps: u8,
    /// Whether the stroke would become a shape now ([`Self::promising`]); asked at most once per wait.
    promising: Option<bool>,
    /// Index of the ink point where the running wait began ([`Self::moved_at`]). Everything after it is the resting
    /// pen. `None`: not known (the caller uses [`Self::moved`]), the resting part is found from the geometry.
    rest_from: Option<usize>,
}

impl Default for ShapeHold {
    fn default() -> Self {
        Self {
            anchor: None,
            pending: None,
            snapped: false,
            delay_ms: DEFAULT_HOLD_MS,
            math: None,
            templates: Default::default(),
            smooth: [0.0; 2],
            step: [0.0; 2],
            steps: 0,
            promising: None,
            rest_from: None,
        }
    }
}

impl ShapeHold {
    /// Hold time before the stroke becomes a shape (setting "Haltezeit").
    pub fn set_delay_ms(&mut self, ms: u64) {
        self.delay_ms = clamp_hold_ms(ms);
    }

    /// Math mode: which shapes may still come from holding (`None` = math mode is off, all of them).
    pub fn set_math(&mut self, rules: Option<MathRules>) {
        self.math = rules;
    }

    /// The user's taught examples of math signs; see [`crate::stroke_template`].
    pub fn set_templates(
        &mut self,
        templates: std::sync::Arc<crate::stroke_template::TemplateSet>,
    ) {
        self.templates = templates;
    }

    /// Start and length of the running wait, for the progress ring: (start_ms, deadline_ms).
    pub fn wait(&self) -> Option<(u64, u64)> {
        let deadline = self.pending?;
        Some((deadline.saturating_sub(self.delay_ms), deadline))
    }

    pub fn moved(&mut self, now_ms: u64, x: f64, y: f64) {
        self.track(now_ms, x, y, None);
    }

    /// Like [`Self::moved`], with the number of ink points the stroke has so far (this sample included). Then the
    /// points drawn while the pen rests are known exactly and left out of the recognition.
    pub fn moved_at(&mut self, now_ms: u64, x: f64, y: f64, ink_points: usize) {
        self.track(now_ms, x, y, Some(ink_points.saturating_sub(1)));
    }

    fn track(&mut self, now_ms: u64, x: f64, y: f64, index: Option<usize>) {
        if self.snapped || !x.is_finite() || !y.is_finite() {
            return;
        }
        // Input in logical screen points, independent of the page zoom.
        if self
            .anchor
            .is_none_or(|[a, b]| (x - a).hypot(y - b) > REST_RADIUS)
        {
            self.start_wait(now_ms, [x, y], index);
            return;
        }
        // Once the wait is over (nothing recognized) only real movement starts another one, not a trembling pen.
        if self.pending.is_none() {
            return;
        }
        self.smooth[0] += (x - self.smooth[0]) * REST_SMOOTH;
        self.smooth[1] += (y - self.smooth[1]) * REST_SMOOTH;
        let [a, b] = self.step;
        if (self.smooth[0] - a).hypot(self.smooth[1] - b) > REST_STEP {
            self.step = self.smooth;
            self.steps += 1;
            if self.steps > REST_STEPS {
                self.start_wait(now_ms, [x, y], index);
            }
        }
    }

    fn start_wait(&mut self, now_ms: u64, at: [f64; 2], index: Option<usize>) {
        self.anchor = Some(at);
        self.rest_from = index;
        self.pending = Some(now_ms.saturating_add(self.delay_ms));
        (self.smooth, self.step, self.steps) = (at, at, 0);
        self.promising = None;
    }

    /// Whether the stroke as it is now would become a shape, for the progress ring: it must not announce something
    /// that will not come. Recognizes at most once per wait.
    pub fn promising(&mut self, points: &[f64], zoom: f64) -> bool {
        if let Some(known) = self.promising {
            return known;
        }
        let found = self.recognize_at_zoom(points, zoom).is_some();
        self.promising = Some(found);
        found
    }

    pub fn deadline(&self) -> Option<u64> {
        self.pending
    }

    pub fn tick(&mut self, now_ms: u64, points: &[f64]) -> Option<Recognition> {
        self.tick_at_zoom(now_ms, points, 1.0)
    }

    /// Like [`Self::tick`] for a view zoomed by `zoom`: the recognition rules (minimum sizes, tolerances) are tuned in
    /// units of about one screen point, so the page points are scaled to screen size first and the result scaled back.
    /// Small shapes drawn deep inside the page are recognized like large ones.
    pub fn tick_at_zoom(&mut self, now_ms: u64, points: &[f64], zoom: f64) -> Option<Recognition> {
        if now_ms < self.pending? {
            return None;
        }
        self.pending = None;
        let recognized = self.recognize_at_zoom(points, zoom);
        self.snapped = recognized.is_some();
        recognized
    }

    fn recognize_at_zoom(&self, points: &[f64], zoom: f64) -> Option<Recognition> {
        let scale = if zoom.is_finite() && zoom > 0.0 {
            zoom.clamp(0.05, 200.0)
        } else {
            1.0
        };
        if (scale - 1.0).abs() < 1e-9 {
            return self.recognize(points);
        }
        let scaled: Vec<f64> = points
            .iter()
            .enumerate()
            .map(|(i, v)| if i % 3 == 2 { *v } else { v * scale })
            .collect();
        let back = |shape: &mut RecognizedShape| shape.points.iter_mut().for_each(|v| *v /= scale);
        let mut recognized = self.recognize(&scaled)?;
        match &mut recognized {
            Recognition::Shape(shape) => back(shape),
            Recognition::Polyline(lines) => lines.iter_mut().for_each(back),
        }
        Some(recognized)
    }

    fn recognize(&self, points: &[f64]) -> Option<Recognition> {
        let points = &*self.without_rest(points);
        // Math symbols (∫, Σ, √) first: their rules are strict and exclude the other shapes.
        // Only known shapes are recognized, and angles with two long legs; other polylines stay ink.
        let found = if let Some(symbol) =
            crate::math_symbols::recognize_math_with(points, &self.templates)
        {
            Some(Recognition::Shape(symbol))
        } else {
            let (triples, rest) = points.as_chunks::<3>();
            if !rest.is_empty() {
                return None;
            }
            if let Some(wave) = crate::curve_shapes::recognize_wave(triples) {
                // A large, clearly periodic wave also belongs in math mode. Ordinary curves and
                // small formula marks still go through the shape restrictions below.
                return Some(Recognition::Shape(wave));
            }
            let found = recognize_shape(points)
                .map(Recognition::Shape)
                // Angles only from holding: drawn freely, two legs are as likely an "L" or a "V".
                .or_else(|| recognize_angle(points).map(Recognition::Polyline))
                .filter(|found| self.math.is_none_or(|rules| rules.allows(found, points)));
            // A hand-drawn, uneven wave comes last, so it never takes a stroke from another shape. Like the
            // clean wave above it is allowed in math mode.
            return found.or_else(|| {
                crate::curve_shapes::recognize_hand_wave(triples).map(Recognition::Shape)
            });
        };
        found.filter(|found| self.math.is_none_or(|rules| rules.allows(found, points)))
    }

    /// The ink without the trembling of the resting pen (GitHub #2: held lines stayed ink on the tablet). While the
    /// pen rests for the hold time it shakes around its last position and adds dozens of points. They add path
    /// length but no shape: a straight stroke then looked bent (`len >= 1.3 * gap`) and became a curve or nothing,
    /// while closed shapes did not care. The resting part collapses into its last point. `points` are in recognition
    /// units (about one screen point), so the geometric fallback can use [`REST_RADIUS`].
    fn without_rest<'a>(&self, points: &'a [f64]) -> std::borrow::Cow<'a, [f64]> {
        let all = points.as_chunks::<3>().0;
        let Some(&last) = all.last() else {
            return points.into();
        };
        let n = all.len();
        let from = match self.rest_from {
            Some(index) => index.min(n - 1),
            None => {
                let mut cut = n - 1;
                while cut > 0
                    && (all[cut - 1][0] - last[0]).hypot(all[cut - 1][1] - last[1]) <= REST_RADIUS
                {
                    cut -= 1;
                }
                cut
            }
        };
        if from + 2 >= n {
            return points.into();
        }
        let mut kept: Vec<f64> = all[..=from].iter().flatten().copied().collect();
        kept.extend_from_slice(&last);
        // A stroke that was nearly all rest keeps its points: the recognizers need a few of them.
        if kept.len() < 12 {
            return points.into();
        }
        kept.into()
    }

    pub fn cancel(&mut self) {
        // Keep the settings across strokes.
        *self = Self {
            delay_ms: self.delay_ms,
            math: self.math,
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

    /// GitHub #2 (v0.4.2, again in v0.4.3): circles, triangles and rectangles came from holding, lines did not. The
    /// resting pen trembles for the whole hold time; those points made a straight stroke look bent.
    #[test]
    fn held_lines_are_recognized_although_the_resting_pen_trembles() {
        let mut seed = 11_u64;
        let mut noise = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1_u64 << 53) as f64 * 2.0 - 1.0
        };
        for exact_index in [true, false] {
            for hz in [120.0, 240.0] {
                for tremor in [1.0, 2.0, 3.0] {
                    for len in [60.0, 120.0, 250.0] {
                        let mut hold = ShapeHold::default();
                        let mut ink = Vec::new();
                        let mut found = None;
                        let step = 1000.0 / hz;
                        let mut sample = |i: usize, x: f64, y: f64, hold: &mut ShapeHold| {
                            ink.extend([x, y, 0.5]);
                            let now = (i as f64 * step) as u64;
                            if exact_index {
                                hold.moved_at(now, x, y, ink.len() / 3);
                            } else {
                                hold.moved(now, x, y);
                            }
                            hold.tick(now, &ink)
                        };
                        let drawn = (0.25 * hz) as usize;
                        for i in 0..=drawn {
                            let t = i as f64 / drawn as f64;
                            let along = len * t * t * (3.0 - 2.0 * t);
                            sample(i, along + 0.3 * noise(), 0.6 * noise(), &mut hold);
                        }
                        for i in 1..(0.8 * hz) as usize {
                            let phase = i as f64 / hz * 8.0 * std::f64::consts::TAU;
                            let x = len + tremor * phase.sin() + 0.3 * tremor * noise();
                            let y = 0.5 * tremor * (1.3 * phase).cos() + 0.3 * tremor * noise();
                            if let Some(result) = sample(drawn + i, x, y, &mut hold) {
                                found = Some(result);
                                break;
                            }
                        }
                        let Some(Recognition::Shape(line)) = found else {
                            panic!(
                                "no line: {len} pt, {hz} Hz, tremor {tremor}, exact {exact_index}"
                            )
                        };
                        assert_eq!(line.kind, "LINE");
                        assert!(
                            (line.points[2] - len).abs() <= 2.5 * tremor + 1.0,
                            "{line:?}"
                        );
                    }
                }
            }
        }
    }

    /// The one angle object a held corner became (GitHub #2).
    fn held_angle(found: Option<Recognition>) -> crate::angle_shape::Angle {
        let Some(Recognition::Polyline(shapes)) = &found else {
            panic!("angle missing: {found:?}")
        };
        let [angle] = &shapes[..] else {
            panic!("one angle object: {shapes:?}")
        };
        assert_eq!(angle.kind, crate::angle_shape::KIND);
        crate::angle_shape::Angle::from_points(&angle.points).expect("three points")
    }

    /// The end of the leg that is not `kept` (which must be one of the leg ends unchanged).
    fn other_end(angle: &crate::angle_shape::Angle, kept: [f64; 2]) -> [f64; 2] {
        if angle.first == kept {
            angle.second
        } else {
            assert_eq!(angle.second, kept, "the leg drawn first stays: {angle:?}");
            angle.first
        }
    }

    /// GitHub #2: "New shape request: Angle. Specially, right angle."
    #[test]
    fn a_held_angle_becomes_one_angle_and_a_nearly_right_one_a_right_angle() {
        let held = |points: &[f64]| {
            let mut hold = ShapeHold::default();
            hold.moved(0, 0.0, 0.0);
            hold.tick(380, points)
        };
        // Tilted, 96° at the corner: the second leg turns to exactly 90° and keeps its length.
        let tilted = held_angle(held(&ink(&[[0., 0.], [80., 30.], [58., 115.]])));
        assert_eq!(tilted.vertex, [80., 30.]);
        assert!((tilted.degrees() - 90.0).abs() < 1e-6, "{tilted:?}");
        let c = other_end(&tilted, [0., 0.]);
        let leg = (c[0] - 80.0).hypot(c[1] - 30.0);
        assert!((leg - 22.0_f64.hypot(85.0)).abs() < 1.0);
        // An open 60° angle stays 60°.
        let open = held_angle(held(&ink(&[[0., 100.], [100., 100.], [50., 13.4]])));
        assert!((open.degrees() - 60.0).abs() < 1e-6);
        let c = other_end(&open, [0., 100.]);
        assert!(
            (c[0] - 50.0).abs() < 0.01 && (c[1] - 13.4).abs() < 0.01,
            "{c:?}"
        );
        // An angle that is no step of 15° becomes a whole number of degrees.
        let odd = held_angle(held(&ink(&[[0., 100.], [100., 100.], [40., 30.]])));
        assert!(
            (odd.degrees() - odd.degrees().round()).abs() < 1e-6,
            "{odd:?}"
        );
        // Handwriting-sized "L" and "V" and a tick stay ink.
        for small in [
            ink(&[[0., 0.], [0., 30.], [22., 30.]]),
            ink(&[[0., 0.], [14., 34.], [28., 0.]]),
            ink(&[[0., 11.], [6., 20.], [23., 0.]]),
        ] {
            assert!(held(&small).is_none(), "{small:?}");
        }
    }

    #[test]
    fn a_held_angle_close_to_45_degrees_snaps_on_either_side_of_its_first_leg() {
        for side in [-1.0, 1.0] {
            let (a, b, c) = ([0., 0.], [80., side * 30.], [52., side * -55.]);
            let mut hold = ShapeHold::default();
            hold.moved(0, c[0], c[1]);
            let angle = held_angle(hold.tick(380, &ink(&[a, b, c])));
            assert_eq!(angle.vertex, b);
            assert!((angle.degrees() - 45.0).abs() < 1e-6, "45°: {angle:?}");
            let end = other_end(&angle, a);
            assert!(
                ((end[0] - b[0]).hypot(end[1] - b[1]) - (c[0] - b[0]).hypot(c[1] - b[1])).abs()
                    < 1e-6
            );
        }
    }

    #[test]
    fn close_tips_do_not_turn_held_acute_angles_into_triangles() {
        // Two examples from the reported drawing, and a rounded version of the sharper corner.
        for vertices in [
            &[[139., -41.], [0., 0.], [139., 10.]][..],
            &[[188., -79.], [0., 0.], [198., 16.]],
            &[[139., -41.], [12., -5.], [0., 0.], [9., 3.], [139., 10.]],
        ] {
            let mut hold = ShapeHold::default();
            let end = vertices.last().unwrap();
            hold.moved(0, end[0], end[1]);
            let angle = held_angle(hold.tick(380, &ink(vertices)));
            assert!((angle.first[1] - angle.second[1]).abs() > 40.0, "{angle:?}");
        }
    }

    /// After the hold the pen keeps turning the leg it rests on: the value snaps, the vertex stays.
    #[test]
    fn moving_the_pen_after_the_hold_turns_the_angle_about_its_vertex() {
        let points = ink(&[[0., 100.], [100., 100.], [40., 30.]]);
        let mut hold = ShapeHold::default();
        hold.moved(0, 40.0, 30.0);
        let found = hold.tick(380, &points).expect("angle");
        let shape =
            found.shapes()[0].as_element(found.shapes()[0].points.clone(), "BALLPOINT", 0, 2.0);
        let held = [shape];
        let mut adjustment = Adjustment::new(&held, (40.0, 30.0), 1.0).expect("adjustment");
        // Straight up from the vertex: a right angle.
        let [Element::Shape(turned)] = &adjustment.preview(&held, (101.0, 20.0)).unwrap()[..]
        else {
            panic!("one angle")
        };
        let angle = crate::angle_shape::Angle::of(turned).unwrap();
        assert_eq!(angle.vertex, [100., 100.]);
        assert!((angle.degrees() - 90.0).abs() < 1e-6, "{angle:?}");
        // Without the magnet the pen sets the value freely.
        let mut free = Adjustment::new(&held, (40.0, 30.0), 1.0)
            .unwrap()
            .with_magnet(false);
        let [Element::Shape(turned)] = &free.preview(&held, (101.0, 20.0)).unwrap()[..] else {
            panic!("one angle")
        };
        let angle = crate::angle_shape::Angle::of(turned).unwrap();
        assert!((angle.degrees() - 90.0).abs() > 0.1, "{angle:?}");
        let _ = &mut adjustment;
    }

    #[test]
    fn a_held_uneven_hand_wave_becomes_a_curve_after_the_other_shapes() {
        // One period with a flat crest and a pointed trough, too uneven for the clean-wave fit.
        let wave: Vec<[f64; 2]> = (0..=60)
            .map(|i| {
                let t = i as f64 / 60.0;
                let y = if t < 0.45 {
                    -70.0 * (std::f64::consts::PI * t / 0.45).sin().powf(0.5)
                } else {
                    80.0 * (std::f64::consts::PI * (t - 0.45) / 0.55).sin().powf(1.6)
                };
                [300.0 * t, y]
            })
            .collect();
        let mut hold = ShapeHold::default();
        let end = wave.last().unwrap();
        hold.moved(0, end[0], end[1]);
        let Some(Recognition::Shape(found)) = hold.tick(380, &ink(&wave)) else {
            panic!("wave missing");
        };
        assert_eq!(found.kind, "CURVE");
        // A semicircle is still a semicircle.
        let arc: Vec<[f64; 2]> = (0..=40)
            .map(|i| {
                let a = std::f64::consts::PI * i as f64 / 40.0;
                [100.0 - 100.0 * a.cos(), -100.0 * a.sin()]
            })
            .collect();
        let mut hold = ShapeHold::default();
        hold.moved(0, 200.0, 0.0);
        let Some(Recognition::Shape(found)) = hold.tick(380, &ink(&arc)) else {
            panic!("semicircle missing");
        };
        assert_ne!(found.kind, "CURVE");
    }

    #[test]
    fn three_reports_are_enough_for_a_long_straight_held_line() {
        let held = |points: &[f64], math: bool| {
            let mut hold = ShapeHold::default();
            hold.set_math(math.then(MathRules::default));
            hold.moved(0, 0.0, 0.0);
            hold.tick(380, points).map(|found| found.shapes()[0].kind)
        };
        let fast_line = [0., 0., 0.5, 19., 1., 0.5, 41., 2., 0.5];
        let checkmark = [0., 11., 0.5, 6., 20., 0.5, 23., 0., 0.5];
        assert_eq!(held(&fast_line, false), Some("LINE"));
        assert_eq!(held(&checkmark, false), None);
        assert_eq!(held(&fast_line, true), None);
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

    fn ellipse(w: f64, h: f64) -> Vec<f64> {
        (0..=60)
            .flat_map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 60.0;
                [w / 2.0 * a.cos(), h / 2.0 * a.sin(), 0.5]
            })
            .collect()
    }

    /// GitHub issue 2: with math mode on, holding never made a shape and the ring started over and over.
    #[test]
    fn math_mode_keeps_signs_as_ink_but_large_shapes_still_come_from_holding() {
        let held = |points: &[f64], math: bool| {
            let mut hold = ShapeHold::default();
            hold.set_math(math.then(MathRules::default));
            hold.moved(0, 0.0, 0.0);
            let promised = hold.promising(points, 1.0);
            let found = hold.tick(380, points);
            assert_eq!(promised, found.is_some(), "the ring announces the result");
            found.map(|found| found.shapes()[0].kind)
        };
        let rect = ink(&[[0., 0.], [120., 0.], [120., 80.], [0., 80.], [0., 0.]]);
        for (points, kind) in [(ellipse(140.0, 100.0), "ELLIPSE"), (rect, "RECT")] {
            assert_eq!(held(&points, false), Some(kind));
            assert_eq!(held(&points, true), Some(kind));
        }
        // Digits and formula-sized lines (fraction bar, minus) stay ink in math mode only.
        let fraction_bar = ink(&[[0., 0.], [160., 1.]]);
        for points in [ellipse(34.0, 52.0), fraction_bar] {
            assert!(held(&points, false).is_some());
            assert_eq!(held(&points, true), None);
        }
        let long_line = ink(&[[0., 0.], [240., 1.]]);
        assert_eq!(held(&long_line, true), Some("LINE"));
    }

    #[test]
    fn a_failed_attempt_waits_for_real_movement_instead_of_starting_over() {
        let zero = ellipse(34.0, 52.0);
        let mut hold = ShapeHold::default();
        hold.set_math(Some(MathRules::default()));
        hold.moved(0, 17.0, 0.0);
        assert!(hold.tick(380, &zero).is_none());
        for t in 0..100 {
            hold.moved(400 + t * 8, 17.0 + (t % 3) as f64, (t % 2) as f64);
            assert_eq!(hold.deadline(), None, "trembling starts no new ring");
        }
        hold.moved(1300, 30.0, 0.0);
        assert_eq!(hold.deadline(), Some(1680));
    }

    #[test]
    fn a_trembling_pen_rests_but_small_writing_inside_the_circle_does_not() {
        // Rest: 240 Hz with one point of noise and a slow tremor.
        let mut hold = ShapeHold::default();
        let mut seed = 7_u64;
        let mut noise = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1_u64 << 31) as f64 * 2.0 - 1.0
        };
        hold.moved(0, 100.0, 100.0);
        for i in 1..90_u64 {
            let t = i as f64 / 240.0;
            let tremor = (t * 10.0 * std::f64::consts::TAU).sin();
            hold.moved(i * 4, 100.0 + tremor + noise(), 100.0 + tremor + noise());
        }
        assert_eq!(hold.deadline(), Some(380));
        // Writing: a letter of 12 points, two strokes per 100 ms, never leaves the circle.
        let mut hold = ShapeHold::default();
        hold.moved(0, 100.0, 100.0);
        for i in 1..200_u64 {
            let a = i as f64 * 0.16;
            hold.moved(i * 4, 100.0 + 6.0 * a.sin(), 100.0 + 5.0 * (a * 0.7).sin());
            assert!(
                hold.tick(i * 4, &ellipse(60.0, 60.0)).is_none(),
                "still writing at {} ms",
                i * 4
            );
        }
    }

    #[test]
    fn open_angles_polylines_and_handwriting_stay_ink() {
        // Since GitHub #2 a held angle with two long legs becomes an angle shape, but not in math mode (∠ sign).
        let angle = ink(&[[60., 0.], [0., 80.], [110., 80.]]);
        let mut hold = ShapeHold::default();
        hold.set_math(Some(MathRules::default()));
        hold.moved(0, 0.0, 0.0);
        assert!(hold.tick(380, &angle).is_none());
        let mut hold = ShapeHold::default();
        hold.moved(0, 0.0, 0.0);
        assert!(matches!(
            hold.tick(380, &angle),
            Some(Recognition::Polyline(_))
        ));
        // An open U-polyline or a zigzag is not a known shape and must stay ink.
        for unknown in [
            ink(&[[0., 0.], [60., 1.], [59., 61.], [0., 62.]]),
            ink(&[
                [0., 0.],
                [5., -8.],
                [7., 6.],
                [10., -9.],
                [13., 6.],
                [16., -8.],
                [19., 5.],
            ]),
        ] {
            let mut hold = ShapeHold::default();
            hold.moved(0, 0.0, 0.0);
            assert!(hold.tick(380, &unknown).is_none());
            assert_eq!(hold.deadline(), None);
            assert!(hold.tick(1000, &unknown).is_none());
        }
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
