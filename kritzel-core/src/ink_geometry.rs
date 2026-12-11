//! Shared pressure-dependent stroke geometry and incremental wet ink center line.
//! The host supplies screen units; no egui, no GPU, no temporal smoothing.

pub const MIN_POINT_GAP: f32 = 1.2;
pub const FEATHER: f32 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// Opacity of the edge on the side of the normal (`ink_style`, pencil grain); 1 = full.
    pub alpha_left: f32,
    /// Opacity of the opposite edge.
    pub alpha_right: f32,
}
impl Point {
    pub const fn new(x: f32, y: f32, radius: f32) -> Self {
        Self {
            x,
            y,
            radius,
            alpha_left: 1.,
            alpha_right: 1.,
        }
    }
    fn distance(self, other: Self) -> f32 {
        let (x, y) = (self.x - other.x, self.y - other.y);
        x.hypot(y)
    }
    fn midpoint(self, other: Self) -> Self {
        Self {
            x: (self.x + other.x) / 2.,
            y: (self.y + other.y) / 2.,
            radius: (self.radius + other.radius) / 2.,
            alpha_left: (self.alpha_left + other.alpha_left) / 2.,
            alpha_right: (self.alpha_right + other.alpha_right) / 2.,
        }
    }
}

pub fn width_factor(pen: &str, pressure: f32) -> f32 {
    let p = pressure.clamp(0., 1.);
    match pen {
        // Since 2026-11-11 (bug list "pens all behave the same") more clearly separated: ballpoint
        // almost uniform, fountain pen pressure-dependent, pencil slimmer and light. The fountain pen never drops below
        // 0.3: the pen reports pressure around 0 at touchdown and when resting lightly, and a hairline of 0.12 looked
        // like a gap ("handwriting looks choppy", 2026-11-12).
        "BALLPOINT" => 0.9 + 0.2 * p,
        "FOUNTAIN" => 0.3 + 1.2 * p.powf(0.85),
        "PENCIL" => 0.4 + 0.7 * p,
        // Further pens (plan "Pens that are fun", part E, 2026-11-16). The brush ranges from the hair tip
        // to the full tuft, the calligraphy nib takes its width from the writing direction (`ink_style`) and only
        // a little from the pressure, the colored pencil is a broad, soft pencil.
        "BRUSH" => 0.05 + 1.9 * p.powf(1.1),
        "CALLIGRAPHY" => 1.4 + 0.4 * p,
        "CRAYON" => 1.0 + 0.8 * p,
        // True ballpoint feel: fine crisp tip at light touch, subtle ballpoint pressure depth at firm press.
        // Separate from "BALLPOINT" so existing notebooks stay completely unchanged.
        "REAL_BALLPOINT" => 0.30 + 0.92 * p.powf(0.85),
        _ => 1.,
    }
}

/// Lightest a zoomed-out stroke gets, so faint handwriting does not vanish completely.
pub const ZOOMED_OUT_MIN_ALPHA: f32 = 0.15;

/// Soft edge actually drawn at `zoom` for a stroke whose edge is `feather` at 100 %: narrower when zoomed out (down to
/// half), so thin strokes stay crisp and keep their color instead of being mostly blurred edge. Unchanged at 100 %
/// and above. The live and the finished stroke use the same value.
pub fn zoomed_out_feather(feather: f32, zoom: f32) -> f32 {
    if zoom > 0. && zoom < 1. {
        feather * zoom.max(0.5)
    } else {
        feather
    }
}

/// Radius and opacity of a stroke point drawn at `zoom` < 1, so that the page looks like its 100 % picture scaled
/// down (bug report 2026-12-11: far zoomed out, handwriting ran together into dark areas).
///
/// `radius` is the point's radius on screen at this zoom, `min_radius` the smallest radius drawn, and `feather` the
/// soft edge outside the radius at 100 % (drawn with [`zoomed_out_feather`]). A thin stroke would otherwise stay at
/// `min_radius` plus the edge and cover several times more of the page than at 100 %. Instead the ink across the
/// stroke (core plus half the edge on each side) keeps its share of the 100 % picture: first the core gets narrower,
/// and once it would go below `min_radius`, the point gets lighter instead. At 100 % and above this is exactly
/// `(radius.max(min_radius), 1)`.
pub fn zoomed_out(radius: f32, zoom: f32, min_radius: f32, feather: f32) -> (f32, f32) {
    let shown = radius.max(min_radius);
    if !(zoom > 0. && zoom < 1.) || !radius.is_finite() {
        return (shown, 1.);
    }
    // Width at 100 % (at least the minimum), with its edge, scaled to this zoom.
    let target = zoom * (2. * (radius / zoom).max(min_radius) + feather);
    let edge = zoomed_out_feather(feather, zoom);
    let core = (target - edge) / 2.;
    if core >= min_radius {
        return (core.min(shown), 1.);
    }
    let alpha = target / (2. * min_radius + edge);
    (min_radius, alpha.clamp(ZOOMED_OUT_MIN_ALPHA, 1.))
}

fn curve(output: &mut Vec<Point>, start: Point, control: Point, end: Point) {
    let chord = start.distance(end);
    let steps = if chord < 3. {
        1
    } else if chord < 8. {
        2
    } else {
        4
    };
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let u = 1. - t;
        output.push(Point {
            x: u * u * start.x + 2. * u * t * control.x + t * t * end.x,
            y: u * u * start.y + 2. * u * t * control.y + t * t * end.y,
            radius: u * u * start.radius + 2. * u * t * control.radius + t * t * end.radius,
            alpha_left: u * u * start.alpha_left
                + 2. * u * t * control.alpha_left
                + t * t * end.alpha_left,
            alpha_right: u * u * start.alpha_right
                + 2. * u * t * control.alpha_right
                + t * t * end.alpha_right,
        });
    }
}

/// Reference for finished strokes; identical decimation/curves as in the previous renderer.
pub fn centerline(points: &[Point]) -> Vec<Point> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut selected = vec![points[0]];
    for point in &points[1..points.len() - 1] {
        if point.distance(*selected.last().unwrap()) >= MIN_POINT_GAP {
            selected.push(*point);
        }
    }
    let last = *points.last().unwrap();
    if selected.len() > 1 && last.distance(*selected.last().unwrap()) < MIN_POINT_GAP * 0.5 {
        selected.pop();
    }
    selected.push(last);
    if selected.len() < 3 {
        return selected;
    }
    let mut line = vec![selected[0]];
    let mut start = selected[0];
    for i in 1..selected.len() - 1 {
        let end = selected[i].midpoint(selected[i + 1]);
        curve(&mut line, start, selected[i], end);
        start = end;
    }
    line.push(last);
    line
}

/// The confirmed prefix only grows. The last curves stay replaceable
/// because decimation and the end point can still change the second-to-last control point.
#[derive(Default)]
pub struct StrokeStream {
    interior: Vec<Point>,
    last: Option<Point>,
    stable: Vec<Point>,
    next_control: usize,
}
impl StrokeStream {
    pub fn push(&mut self, point: Point) -> bool {
        if !point.x.is_finite()
            || !point.y.is_finite()
            || !point.radius.is_finite()
            || point.radius <= 0.
        {
            return false;
        }
        if let Some(previous) = self.last {
            if self.interior.is_empty() {
                self.interior.push(previous);
                self.stable.push(previous);
                self.next_control = 1;
            } else if previous.distance(*self.interior.last().unwrap()) >= MIN_POINT_GAP {
                self.interior.push(previous);
            }
        }
        self.last = Some(point);
        while self.next_control + 1 < self.interior.len().saturating_sub(1) {
            let i = self.next_control;
            let start = *self.stable.last().unwrap();
            let end = self.interior[i].midpoint(self.interior[i + 1]);
            curve(&mut self.stable, start, self.interior[i], end);
            self.next_control += 1;
        }
        true
    }
    pub fn stable(&self) -> &[Point] {
        &self.stable
    }

    /// Only the changeable remainder, without the end already contained in `stable`.
    pub fn tail(&self) -> Vec<Point> {
        let Some(last) = self.last else {
            return Vec::new();
        };
        if self.interior.is_empty() {
            return vec![last];
        }
        let mut count = self.interior.len();
        if count > 1 && last.distance(self.interior[count - 1]) < MIN_POINT_GAP * 0.5 {
            count -= 1;
        }
        let mut tail = Vec::with_capacity(13);
        let mut start = *self.stable.last().unwrap();
        for i in self.next_control..count {
            let next = if i + 1 == count {
                last
            } else {
                self.interior[i + 1]
            };
            let end = self.interior[i].midpoint(next);
            curve(&mut tail, start, self.interior[i], end);
            start = end;
        }
        tail.push(last);
        tail
    }
}

impl StrokeStream {
    /// The line the stream would continue with if `extra` points were pushed too, without changing the stream:
    /// the new confirmed curves and the replaceable end. Costs only the length of the end, not of the stroke.
    fn preview_line(&self, extra: &[Point]) -> Vec<Point> {
        let anchored = !self.interior.is_empty();
        let mut copy = if anchored {
            StrokeStream {
                interior: self.interior[self.next_control..].to_vec(),
                last: self.last,
                stable: vec![*self.stable.last().unwrap()],
                next_control: 0,
            }
        } else {
            StrokeStream {
                interior: Vec::new(),
                last: self.last,
                stable: self.stable.clone(),
                next_control: 0,
            }
        };
        for point in extra {
            copy.push(*point);
        }
        let mut line = copy.stable[usize::from(anchored)..].to_vec();
        line.extend(copy.tail());
        line
    }
}

/// Shared packetizer for native/WASM renderers and prepared mobile bindings.
/// Every prefix mesh is emitted exactly once; `tail` replaces the previous end each time.
#[derive(Default)]
pub struct StrokeTessellator {
    stream: StrokeStream,
    segments: usize,
    /// Soft edge, `None` = [`FEATHER`] (narrower when zoomed out, [`zoomed_out_feather`]).
    feather: Option<f32>,
}
pub struct MeshUpdate {
    pub prefix: Vec<Geometry>,
    pub tail: Geometry,
    pub confirmed_segments: u32,
}
impl StrokeTessellator {
    pub fn push(&mut self, point: Point) -> bool {
        self.stream.push(point)
    }
    /// Soft edge of all meshes from now on; set it before the first point.
    pub fn set_feather(&mut self, feather: f32) {
        self.feather = Some(feather);
    }
    fn span(&self, line: &[Point], first: usize, last: usize, start: bool, end: bool) -> Geometry {
        tessellate_span_feather(
            line,
            first,
            last,
            start,
            end,
            self.feather.unwrap_or(FEATHER),
        )
    }
    /// Mesh of the end of the stroke as it would look with the provisional points `extra` appended, without
    /// consuming them (they may still change). Replaces the `tail` of [`Self::take_update`].
    pub fn preview_tail(&self, extra: &[Point]) -> Geometry {
        let line = self.stream.stable();
        let from = self.segments.saturating_sub(1);
        let mut tail = line[from.min(line.len())..].to_vec();
        tail.extend(self.stream.preview_line(extra));
        self.span(
            &tail,
            usize::from(self.segments > 0),
            tail.len().saturating_sub(1),
            self.segments == 0,
            true,
        )
    }
    pub fn take_update(&mut self) -> MeshUpdate {
        let line = self.stream.stable();
        let mut prefix = Vec::new();
        const SEGMENTS_PER_CHUNK: usize = 128;
        while self.segments + SEGMENTS_PER_CHUNK + 1 < line.len() {
            let end = self.segments + SEGMENTS_PER_CHUNK;
            prefix.push(self.span(line, self.segments, end, self.segments == 0, false));
            self.segments = end;
        }
        let from = self.segments.saturating_sub(1);
        let mut tail = line[from..].to_vec();
        tail.extend(self.stream.tail());
        MeshUpdate {
            prefix,
            tail: self.span(
                &tail,
                usize::from(self.segments > 0),
                tail.len().saturating_sub(1),
                self.segments == 0,
                true,
            ),
            confirmed_segments: self.segments as u32,
        }
    }
}

#[derive(Default, Debug)]
pub struct Geometry {
    pub positions: Vec<[f32; 2]>,
    pub coverage: Vec<f32>,
    pub indices: Vec<u32>,
}
impl Geometry {
    /// Half end cap outward (`dir` = direction in which the stroke would "continue" there). With translucent
    /// pens (pencil) the cap must not cover the strip, otherwise the opacity there is counted twice
    /// and every stroke end and turning point shows a dark dot (bug list 2026-11-13).
    fn cap_half(&mut self, point: Point, dir: (f32, f32), alphas: (f32, f32), feather: f32) {
        let len = dir.0.hypot(dir.1);
        if !len.is_finite() || len < 1e-6 {
            self.cap(point, feather);
            return;
        }
        let base = dir.1.atan2(dir.0);
        // Two quarter discs, each with the opacity of its strip side (`alphas` = first, second half
        // counterclockwise from the angle `base - 90°`), so the cap matches the grain of the strip.
        let half = ((point.radius * 0.4).ceil() as usize).clamp(2, 8);
        for (part, alpha) in [alphas.0, alphas.1].into_iter().enumerate() {
            let center = self.positions.len() as u32;
            self.vertex(point.x, point.y, alpha);
            for k in 0..=half {
                let angle = base - std::f32::consts::FRAC_PI_2
                    + (part * half + k) as f32 / (2 * half) as f32 * std::f32::consts::PI;
                let (x, y) = (angle.cos(), angle.sin());
                self.vertex(
                    point.x + x * point.radius,
                    point.y + y * point.radius,
                    alpha,
                );
                self.vertex(
                    point.x + x * (point.radius + feather),
                    point.y + y * (point.radius + feather),
                    0.,
                );
            }
            for k in 0..half as u32 {
                let (a, b) = (center + 1 + k * 2, center + 3 + k * 2);
                self.indices
                    .extend_from_slice(&[center, a, b, a, a + 1, b + 1, a, b + 1, b]);
            }
        }
    }

    fn vertex(&mut self, x: f32, y: f32, coverage: f32) {
        self.positions.push([x, y]);
        self.coverage.push(coverage);
    }
    fn arc_fan(
        &mut self,
        center: [f32; 2],
        radius: f32,
        feather: f32,
        start_angle: f32,
        sweep: f32,
        steps: usize,
    ) {
        let base = self.positions.len() as u32;
        self.vertex(center[0], center[1], 1.0);
        for i in 0..=steps {
            let angle = start_angle + sweep * (i as f32 / steps as f32);
            let (s, c) = angle.sin_cos();
            self.vertex(center[0] + c * radius, center[1] + s * radius, 1.0);
            self.vertex(
                center[0] + c * (radius + feather),
                center[1] + s * (radius + feather),
                0.0,
            );
        }
        for i in 0..steps as u32 {
            let (a, b) = (base + 1 + i * 2, base + 3 + i * 2);
            self.indices
                .extend_from_slice(&[base, a, b, a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    fn cap(&mut self, point: Point, feather: f32) {
        let segments = ((point.radius * 1.5).ceil() as usize).clamp(8, 32);
        let center = self.positions.len() as u32;
        let alpha = (point.alpha_left + point.alpha_right) / 2.;
        self.vertex(point.x, point.y, alpha);
        for i in 0..=segments {
            let angle = i as f32 / segments as f32 * std::f32::consts::TAU;
            let (x, y) = (angle.cos(), angle.sin());
            self.vertex(
                point.x + x * point.radius,
                point.y + y * point.radius,
                alpha,
            );
            self.vertex(
                point.x + x * (point.radius + feather),
                point.y + y * (point.radius + feather),
                0.,
            );
        }
        for i in 0..segments as u32 {
            let (a, b) = (center + 1 + i * 2, center + 3 + i * 2);
            self.indices
                .extend_from_slice(&[center, a, b, a, a + 1, b + 1, a, b + 1, b]);
        }
    }
}

/// Strip section with global neighbors for identical seam normals.
/// Neighboring sections only share the edge; no extra end cap/opacity.
pub fn tessellate_span(
    line: &[Point],
    first: usize,
    last: usize,
    start_cap: bool,
    end_cap: bool,
) -> Geometry {
    tessellate_span_feather(line, first, last, start_cap, end_cap, FEATHER)
}

/// Like [`tessellate_span`] with its own edge width for anti-aliasing (in the same units as `Point::radius`).
/// Scaled-down previews need a narrow edge, otherwise thin strokes look several times too thick.
pub fn tessellate_span_feather(
    line: &[Point],
    first: usize,
    last: usize,
    start_cap: bool,
    end_cap: bool,
    feather: f32,
) -> Geometry {
    let mut geometry = Geometry::default();
    if first > last || last >= line.len() {
        return geometry;
    }
    if first == last {
        if start_cap || end_cap {
            geometry.cap(line[first], feather);
        }
        return geometry;
    }
    // Pencil grain: if the two edges have different opacity, the strip is split in the middle and each
    // half keeps the opacity of its edge (fine longitudinal stripes instead of a gradient). Six instead of four
    // edge points per cross section; without grain it stays at four.
    let halves = line[first..=last]
        .iter()
        .any(|p| p.alpha_left != p.alpha_right);
    let per = if halves { 6u32 } else { 4 };
    for i in first..=last {
        let prev = line[i.saturating_sub(1)];
        let next = line[(i + 1).min(line.len() - 1)];
        let (x, y) = (next.x - prev.x, next.y - prev.y);
        let len = x.hypot(y);
        let (nx, ny) = if len.is_finite() && len > 0. {
            (y / len, -x / len)
        } else {
            (1., 0.)
        };
        let p = line[i];
        geometry.vertex(
            p.x + nx * (p.radius + feather),
            p.y + ny * (p.radius + feather),
            0.,
        );
        geometry.vertex(p.x + nx * p.radius, p.y + ny * p.radius, p.alpha_left);
        if halves {
            geometry.vertex(p.x, p.y, p.alpha_left);
            geometry.vertex(p.x, p.y, p.alpha_right);
        }
        geometry.vertex(p.x - nx * p.radius, p.y - ny * p.radius, p.alpha_right);
        geometry.vertex(
            p.x - nx * (p.radius + feather),
            p.y - ny * (p.radius + feather),
            0.,
        );
    }
    for i in 0..(last - first) as u32 {
        let (a, b) = (i * per, (i + 1) * per);
        for k in 0..per - 1 {
            // The two center points coincide: the strip between them has no area.
            if halves && k == 2 {
                continue;
            }
            geometry.indices.extend_from_slice(&[
                a + k,
                b + k,
                b + k + 1,
                a + k,
                b + k + 1,
                a + k + 1,
            ]);
        }
    }
    // Translucent pens: caps only outward, never over the strip (see `Geometry::cap_half`).
    let translucent = line[first..=last]
        .iter()
        .any(|p| p.alpha_left < 0.999 || p.alpha_right < 0.999);
    // Round turning points: where the direction reverses sharply (foot of h, m, n), the edge points are offset along
    // the chord before/after and the stroke gets an angular tip. A disc of stroke width makes it round,
    // as with a nib. The shared point of two sections belongs to the front one so nothing lies twice.
    for i in first..=last {
        if (i == first && !start_cap && first > 0) || i == 0 || i + 1 >= line.len() {
            continue;
        }
        // Translucent: a turning point right at the stroke end (jitter at touchdown or lift-off) would get a disc
        // in addition to the end cap; the area would lie three times and show as a dark wedge.
        if translucent && (i < 3 || i + 4 > line.len()) {
            continue;
        }
        if is_turning_point(line, i) {
            match turn_outward(line, i).filter(|_| translucent) {
                Some(dir) => {
                    let alpha = (line[i].alpha_left + line[i].alpha_right) / 2.;
                    geometry.cap_half(line[i], dir, (alpha, alpha), feather);
                }
                None => geometry.cap(line[i], feather),
            }
        }
    }
    if start_cap {
        let a = line[first];
        let b = line[first + 1];
        if translucent {
            // Backward: the first half (angle from `base - 90°`) lies on the right side of the strip.
            geometry.cap_half(
                a,
                (a.x - b.x, a.y - b.y),
                (a.alpha_right, a.alpha_left),
                feather,
            );
        } else {
            geometry.cap(a, feather);
        }
    }
    if end_cap {
        let a = line[last];
        let b = line[last - 1];
        if translucent {
            // Forward: the first half lies on the left side of the strip.
            geometry.cap_half(
                a,
                (a.x - b.x, a.y - b.y),
                (a.alpha_left, a.alpha_right),
                feather,
            );
        } else {
            geometry.cap(a, feather);
        }
    }
    geometry
}

/// Constant-width stroked polyline with smooth round end caps and round corner joins (matching PDF `1 J 1 j`
/// and freehand pen strokes). Closed polylines (`first == last`) join seamlessly at vertex 0 with no end caps.
pub fn stroke_polyline(points: &[[f32; 2]], half_width: f32, feather: f32) -> Geometry {
    let mut geometry = Geometry::default();
    if !half_width.is_finite()
        || half_width <= 0.0
        || !feather.is_finite()
        || feather < 0.0
        || points
            .iter()
            .any(|p| !p[0].is_finite() || !p[1].is_finite())
    {
        return geometry;
    }
    let dist = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for &p in points {
        if pts.last().is_none_or(|&q| dist(q, p) > 1e-4) {
            pts.push(p);
        }
    }
    if pts.is_empty() {
        return geometry;
    }
    if pts.len() == 1 {
        geometry.cap(Point::new(pts[0][0], pts[0][1], half_width), feather);
        return geometry;
    }
    let closed = pts.len() >= 4 && dist(pts[0], pts[pts.len() - 1]) < 1e-3;
    if closed {
        pts.pop();
    }
    let n = pts.len();
    let seg_count = if closed { n } else { n - 1 };
    let mut dirs: Vec<[f32; 2]> = Vec::with_capacity(seg_count);
    let r = half_width;
    let rf = r + feather;
    for k in 0..seg_count {
        let a = pts[k];
        let b = pts[(k + 1) % n];
        let len = dist(a, b);
        let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        dirs.push(dir);
        let nrm = [-dir[1], dir[0]];
        let base = geometry.positions.len() as u32;
        for p in [a, b] {
            geometry.vertex(p[0] + nrm[0] * rf, p[1] + nrm[1] * rf, 0.0);
            geometry.vertex(p[0] + nrm[0] * r, p[1] + nrm[1] * r, 1.0);
            geometry.vertex(p[0] - nrm[0] * r, p[1] - nrm[1] * r, 1.0);
            geometry.vertex(p[0] - nrm[0] * rf, p[1] - nrm[1] * rf, 0.0);
        }
        for band in 0..3u32 {
            let u = base + band;
            let v = base + 4 + band;
            geometry
                .indices
                .extend_from_slice(&[u, v, v + 1, u, v + 1, u + 1]);
        }
    }
    // Round joins on the outside of every bend (no sharp miter spikes on acute corners).
    let join_indices = if closed { 0..n } else { 1..n - 1 };
    for i in join_indices {
        let d1 = dirs[(i + seg_count - 1) % seg_count];
        let d2 = dirs[i % seg_count];
        let n1 = [-d1[1], d1[0]];
        let cross = d1[0] * d2[1] - d1[1] * d2[0];
        let dot = d1[0] * d2[0] + d1[1] * d2[1];
        let turn = cross.abs().atan2(dot);
        if turn <= 1e-3 {
            continue;
        }
        let steps = ((turn * (r * 0.5).max(3.8)).ceil() as usize).clamp(1, 24);
        let (start, sweep) = if cross.abs() < 1e-6 && dot < 0.0 {
            ((-n1[1]).atan2(-n1[0]), std::f32::consts::PI)
        } else if cross > 0.0 {
            ((-n1[1]).atan2(-n1[0]), turn)
        } else {
            (n1[1].atan2(n1[0]), -turn)
        };
        geometry.arc_fan(pts[i], r, feather, start, sweep, steps);
    }
    // Smooth semicircular end caps on open polylines (lines, arrows, curves, dashes).
    if !closed {
        let cap_steps = ((r * 1.2).ceil() as usize).clamp(8, 24);
        let d0 = dirs[0];
        let n0 = [-d0[1], d0[0]];
        geometry.arc_fan(
            pts[0],
            r,
            feather,
            n0[1].atan2(n0[0]),
            std::f32::consts::PI,
            cap_steps,
        );
        let dl = dirs[seg_count - 1];
        let nl = [-dl[1], dl[0]];
        geometry.arc_fan(
            pts[n - 1],
            r,
            feather,
            (-nl[1]).atan2(-nl[0]),
            std::f32::consts::PI,
            cap_steps,
        );
    }
    geometry
}

/// Outward direction at a turning point: incoming direction minus outgoing direction (for a reversal, the direction
/// in which the stroke would "continue" there).
fn turn_outward(line: &[Point], i: usize) -> Option<(f32, f32)> {
    let p = line[i];
    let reach = (p.radius * 0.9).max(1.0);
    let far = |step: isize| {
        let mut j = i as isize;
        for _ in 0..6 {
            let next = j + step;
            if next < 0 || next as usize >= line.len() {
                break;
            }
            j = next;
            if line[j as usize].distance(p) >= reach {
                break;
            }
        }
        line[j as usize]
    };
    let (a, b) = (far(-1), far(1));
    let (ux, uy, vx, vy) = (p.x - a.x, p.y - a.y, b.x - p.x, b.y - p.y);
    let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
    (lu > 1e-4 && lv > 1e-4).then(|| (ux / lu - vx / lv, uy / lu - vy / lv))
}

/// Cosine of the direction change at point `i`, measured over neighbors about one stroke width away
/// (on the smoothed line the kink is otherwise spread over several points and small per point).
fn turn_cos(line: &[Point], i: usize) -> Option<f32> {
    let p = line[i];
    let reach = (p.radius * 0.9).max(1.0);
    let far = |step: isize| {
        let mut j = i as isize;
        for _ in 0..6 {
            let next = j + step;
            if next < 0 || next as usize >= line.len() {
                break;
            }
            j = next;
            if line[j as usize].distance(p) >= reach {
                break;
            }
        }
        line[j as usize]
    };
    let (a, b) = (far(-1), far(1));
    let (ux, uy, vx, vy) = (p.x - a.x, p.y - a.y, b.x - p.x, b.y - p.y);
    let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
    (lu > 1e-4 && lv > 1e-4).then(|| (ux * vx + uy * vy) / (lu * lv))
}

/// Sharpest point of a reversal (direction change above about 75°) with a thick stroke.
fn is_turning_point(line: &[Point], i: usize) -> bool {
    if line[i].radius < 1.0 {
        return false;
    }
    let Some(here) = turn_cos(line, i) else {
        return false;
    };
    if here > 0.25 {
        return false;
    }
    let lo = i.saturating_sub(3);
    let hi = (i + 3).min(line.len() - 1);
    (lo..=hi).filter(|&j| j != i).all(|j| {
        turn_cos(line, j).is_none_or(|other| if j < i { other > here } else { other >= here })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ink across the stroke: core plus half of the soft edge on each side.
    fn ink(radius: f32, alpha: f32, feather: f32) -> f32 {
        alpha * (2. * radius + feather)
    }

    #[test]
    fn at_full_zoom_and_closer_nothing_changes() {
        for zoom in [1.0, 1.5, 4.0] {
            assert_eq!(zoomed_out_feather(FEATHER, zoom), FEATHER);
            for radius in [0.05, 0.2, 0.35, 0.75, 3.0] {
                assert_eq!(
                    zoomed_out(radius * zoom, zoom, 0.35, FEATHER),
                    ((radius * zoom).max(0.35), 1.0)
                );
            }
        }
    }

    #[test]
    fn zoomed_out_strokes_keep_the_ink_of_their_full_zoom_picture() {
        // A 1.5 pt ballpoint (radius 0.75) on the canvas and in a thumbnail edge.
        for (min, feather) in [(0.35, FEATHER), (0.1, 0.3)] {
            let full = ink(0.75_f32.max(min), 1.0, feather);
            for zoom in [0.9, 0.6, 0.4, 0.26, 0.15] {
                let (r, a) = zoomed_out(0.75 * zoom, zoom, min, feather);
                let edge = zoomed_out_feather(feather, zoom);
                assert!(edge < feather && edge >= feather / 2.0);
                assert!(r >= min - 1e-6, "never below the minimum radius");
                assert!(
                    r <= (0.75 * zoom).max(min) + 1e-6,
                    "never wider than before"
                );
                let scaled = full * zoom;
                if a > ZOOMED_OUT_MIN_ALPHA {
                    assert!(
                        (ink(r, a, edge) - scaled).abs() < 1e-4,
                        "zoom {zoom}: ink {} instead of {scaled}",
                        ink(r, a, edge)
                    );
                }
            }
        }
        // Far out the stroke gets lighter, but stays visible.
        let (r, a) = zoomed_out(0.75 * 0.26, 0.26, 0.35, FEATHER);
        assert_eq!(r, 0.35);
        assert!((ZOOMED_OUT_MIN_ALPHA..0.6).contains(&a), "alpha {a}");
        assert_eq!(
            zoomed_out(0.001, 0.01, 0.35, FEATHER).1,
            ZOOMED_OUT_MIN_ALPHA
        );
    }

    #[test]
    fn thick_strokes_zoomed_out_keep_their_width_and_stay_opaque() {
        // Down to half zoom the narrower edge alone scales the stroke's ink; the core keeps its radius.
        assert_eq!(zoomed_out(4.0 * 0.5, 0.5, 0.35, FEATHER), (2.0, 1.0));
        // Further out the edge stops shrinking, so the core gives up a little.
        let (r, a) = zoomed_out(4.0 * 0.25, 0.25, 0.35, FEATHER);
        assert_eq!(a, 1.0);
        assert!(r < 1.0 && r > 0.8, "radius {r}");
    }

    #[test]
    fn translucent_strokes_get_half_caps_that_do_not_cover_the_strip() {
        // Bug list 2026-11-13: the pencil (opacity < 1) showed a dark dot at every end and turning point
        // because the full cap covered the strip a second time.
        let line = |left: f32, right: f32| -> Vec<Point> {
            (0..6)
                .map(|i| Point {
                    x: 10.0 + i as f32 * 3.0,
                    y: 5.0,
                    radius: 2.0,
                    alpha_left: left,
                    alpha_right: right,
                })
                .collect()
        };
        let opaque = tessellate_span(&line(1.0, 1.0), 0, 5, true, true);
        let pencil = tessellate_span(&line(0.4, 0.9), 0, 5, true, true);
        let covered = |g: &Geometry, x0: f32| -> usize {
            // Cap apex behind the first point (x < 10): only the outer half may lie there.
            g.positions.iter().filter(|p| p[0] < x0).count()
        };
        assert!(
            covered(&pencil, 10.0 - 1e-3) > 0,
            "Kappe nach aussen vorhanden"
        );
        // The cap does not reach into the strip: no cap vertex right of the first point except the strip itself.
        let cap_vertices_inside = pencil
            .positions
            .iter()
            .filter(|p| {
                p[0] > 10.0 + 0.5
                    && p[0] < 10.0 + 2.5
                    && (p[1] - 5.0).abs() > 0.01
                    && (p[1] - 5.0).abs() < 1.9
            })
            .count();
        assert_eq!(
            cap_vertices_inside, 0,
            "keine Kappenpunkte über dem Streifen"
        );
        assert!(pencil.positions.len() < opaque.positions.len() + 40);
    }

    #[test]
    fn every_prefix_matches_full_curve_including_close_endpoints_and_pressure() {
        let mut stream = StrokeStream::default();
        let mut points = Vec::new();
        for i in 0..1200 {
            let t = i as f32 * 0.17;
            // Mix of small handwriting movements, long lines and returns to the same point.
            let p = Point::new(
                (t * 0.6).sin() * 100.,
                t.cos() * 13.,
                1. + (t.sin() + 1.) * 2.,
            );
            points.push(p);
            let before = stream.stable().to_vec();
            stream.push(p);
            assert_eq!(&stream.stable()[..before.len()], &before);
            let actual: Vec<_> = stream
                .stable()
                .iter()
                .copied()
                .chain(stream.tail())
                .collect();
            assert_eq!(actual, centerline(&points), "Präfix {i}");
            assert!(stream.tail().len() <= 13);
        }
    }
    #[test]
    fn chunk_seams_have_identical_vertices_without_extra_caps() {
        let line: Vec<_> = (0..40)
            .map(|i| Point::new(i as f32, (i as f32 * 0.1).sin(), 2.))
            .collect();
        let all = tessellate_span(&line, 0, 39, true, true);
        let left = tessellate_span(&line, 0, 20, true, false);
        let right = tessellate_span(&line, 20, 39, false, true);
        assert_eq!(&left.positions[..84], &all.positions[..84]);
        assert_eq!(&right.positions[..80], &all.positions[80..160]);
        assert_eq!(left.indices.len() + right.indices.len(), all.indices.len());
    }
    #[test]
    fn dot_and_repeated_samples_remain_finite() {
        let mut stream = StrokeStream::default();
        let p = Point::new(1., 2., 0.35);
        for _ in 0..20 {
            stream.push(p);
        }
        let line: Vec<_> = stream
            .stable()
            .iter()
            .copied()
            .chain(stream.tail())
            .collect();
        let mesh = tessellate_span(&line, 0, line.len() - 1, true, true);
        assert!(mesh.positions.iter().flatten().all(|v| v.is_finite()));
    }

    #[test]
    fn stroke_polyline_adds_round_caps_and_round_joins_without_miter_spikes() {
        // Horizontal line: round end caps extend outward by radius (2.0) beyond both endpoints.
        let line = stroke_polyline(&[[10.0, 20.0], [110.0, 20.0]], 2.0, 0.8);
        assert!(line.positions.iter().flatten().all(|v| v.is_finite()));
        assert!(line
            .indices
            .iter()
            .all(|&i| (i as usize) < line.positions.len()));
        let solid_xs: Vec<f32> = line
            .positions
            .iter()
            .zip(&line.coverage)
            .filter(|(_, c)| **c > 0.99)
            .map(|(p, _)| p[0])
            .collect();
        let min_x = solid_xs.iter().copied().fold(f32::INFINITY, f32::min);
        let max_x = solid_xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x - 8.0).abs() < 0.05, "left round cap: {min_x}");
        assert!((max_x - 112.0).abs() < 0.05, "right round cap: {max_x}");

        // Closed acute triangle (apex at (50, 0), base at y = 100): round join stays within radius + feather,
        // never extruding a sharp miter spike far past y = 0.
        let tri = stroke_polyline(
            &[[0.0, 100.0], [50.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            3.0,
            0.8,
        );
        assert!(tri.positions.iter().flatten().all(|v| v.is_finite()));
        let solid_top = tri
            .positions
            .iter()
            .zip(&tri.coverage)
            .filter(|(_, c)| **c > 0.99)
            .map(|(p, _)| p[1])
            .fold(f32::INFINITY, f32::min);
        // Miter join at this ~53° apex would spike past y = -6.7; round join stays right at y = -3.0.
        assert!(
            (solid_top - (-3.0)).abs() < 0.1,
            "round join at acute apex without miter spike: {solid_top}"
        );
        // Invalid input returns empty geometry.
        assert!(stroke_polyline(&[[f32::NAN, 0.0], [10.0, 0.0]], 2.0, 0.8)
            .positions
            .is_empty());
        assert!(stroke_polyline(&[[0.0, 0.0], [10.0, 0.0]], 0.0, 0.8)
            .positions
            .is_empty());
    }
}
