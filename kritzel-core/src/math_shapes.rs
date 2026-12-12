//! Math shapes (user request, 2026-11-09): root, sum, product, integral, contour integral, brackets and absolute value.
//!
//! Control points as for the ellipse, a frame of three points (top left, top right, bottom left). Every
//! translation, rotation and scaling of the frame applies exactly. The symbols are drawn as in a typeset
//! formula: filled areas with thick and thin strokes, serifs and teardrop ends ([`Glyph::fill`], convex
//! polygons). Tapping, frame and eraser use the center lines ([`Glyph::lines`]).
//!
//! The root grows to the right: the check mark follows the height, the bar above it reaches to the right
//! edge of the frame. Dragging it wider therefore only lengthens the bar.
use std::f64::consts::{PI, TAU};

type P = [f64; 2];

/// Math shapes in the shapes menu, with German names.
pub const MENU: [(&str, &str); 12] = [
    ("ROOT", "Wurzel"),
    ("SUM", "Summenzeichen"),
    ("PRODUCT", "Produktzeichen"),
    ("INTEGRAL", "Integral"),
    ("IINT", "Doppelintegral"),
    ("IIINT", "Dreifachintegral"),
    ("OINT", "Ringintegral"),
    ("OIINT", "Doppelringintegral"),
    ("PARENS", "Runde Klammern"),
    ("BRACKETS", "Eckige Klammern"),
    ("BRACES", "Geschweifte Klammern"),
    ("ABS", "Betragsstriche"),
];

/// Single brackets as written by hand (recognized via draw and hold).
pub const SINGLES: [(&str, &str); 6] = [
    ("PAREN_L", "Runde Klammer auf"),
    ("PAREN_R", "Runde Klammer zu"),
    ("BRACKET_L", "Eckige Klammer auf"),
    ("BRACKET_R", "Eckige Klammer zu"),
    ("BRACE_L", "Geschweifte Klammer auf"),
    ("BRACE_R", "Geschweifte Klammer zu"),
];

/// Quick note-taking symbols in the shapes menu, with German names (GitHub #2(10)).
pub const SYMBOLS: [(&str, &str); 6] = [
    ("CHECK", "Häkchen"),
    ("CROSS", "Kreuz"),
    ("BULLET", "Aufzählungspunkt"),
    ("BANG", "Wichtig (!)"),
    ("QUESTION", "Fragezeichen"),
    ("ARROW_BULLET", "Pfeilpunkt"),
];

pub fn is_math(k: &str) -> bool {
    MENU.iter()
        .chain(SINGLES.iter())
        .chain(SYMBOLS.iter())
        .any(|(kind, _)| *kind == k)
}

/// Drawn shape of a math symbol in page coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyph {
    /// Center lines (tapping, frame, eraser, highlighter).
    pub lines: Vec<Vec<P>>,
    /// Filled convex polygons (bars, teardrops).
    pub fill: Vec<Vec<P>>,
    /// A closed operator contour, flattened only for the current raster scale.
    pub contours: Vec<Vec<P>>,
    /// Bands with left and right edges (same number of points): strokes with varying thickness.
    pub strips: Vec<(Vec<P>, Vec<P>)>,
}

impl Glyph {
    /// All areas as convex polygons (bands split into quads), e.g. for the PDF output.
    pub fn polygons(&self) -> Vec<Vec<P>> {
        let mut out = Vec::new();
        for (left, right) in &self.strips {
            for i in 0..left.len().min(right.len()).saturating_sub(1) {
                out.push(vec![left[i], left[i + 1], right[i + 1], right[i]]);
            }
        }
        out.extend(self.fill.iter().cloned());
        if !self.contours.is_empty() {
            let mesh = operator_mesh(
                self.contours
                    .iter()
                    .map(|line| line.iter().map(|&[x, y]| [x as f32, y as f32]).collect())
                    .collect(),
                0.0,
            );
            out.extend(mesh.indices.as_chunks::<3>().0.iter().map(|triangle| {
                triangle
                    .iter()
                    .map(|&i| mesh.positions[i as usize].map(f64::from))
                    .collect()
            }));
        }
        out
    }
}

/// Frame: origin at the top left, vectors to the top right and bottom left corners.
struct Frame {
    o: P,
    u: P,
    v: P,
    w: f64,
    h: f64,
}

impl Frame {
    fn new(p: &[f64]) -> Option<Self> {
        if p.len() < 6 || p[..6].iter().any(|v| !v.is_finite()) {
            return None;
        }
        let u = [p[2] - p[0], p[3] - p[1]];
        let v = [p[4] - p[0], p[5] - p[1]];
        let (w, h) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        (w > 1e-6 && h > 1e-6).then_some(Self {
            o: [p[0], p[1]],
            u,
            v,
            w,
            h,
        })
    }
    /// Point from fractions of width and height.
    fn unit(&self, [a, b]: P) -> P {
        [
            self.o[0] + a * self.u[0] + b * self.v[0],
            self.o[1] + a * self.u[1] + b * self.v[1],
        ]
    }
    /// Point with `x` in page points along the width and `b` as a fraction of the height.
    fn along(&self, x: f64, b: f64) -> P {
        self.unit([x / self.w, b])
    }
    fn map(&self, path: &[P]) -> Vec<P> {
        path.iter().map(|&q| self.unit(q)).collect()
    }
}

/// Cubic Bézier curve as a polyline (without the start point).
fn cubic(out: &mut Vec<P>, steps: usize, p0: P, c1: P, c2: P, p3: P) {
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push([
            a * p0[0] + b * c1[0] + c * c2[0] + d * p3[0],
            a * p0[1] + b * c1[1] + c * c2[1] + d * p3[1],
        ]);
    }
}

// ------------------------------------------------------------ Designs in the unit square (u to the right, v down)

/// Opening round bracket, fills the square.
fn paren_unit(steps: usize) -> Vec<P> {
    let mut p = vec![[1.0, 0.0]];
    cubic(
        &mut p,
        steps,
        [1.0, 0.0],
        [-0.33, 0.22],
        [-0.33, 0.78],
        [1.0, 1.0],
    );
    p
}

fn bracket_unit() -> Vec<P> {
    vec![[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
}

/// Opening curly bracket: arc, straight back, point in the middle.
fn brace_unit(steps: usize) -> Vec<P> {
    let mut p = vec![[1.0, 0.0]];
    cubic(
        &mut p,
        steps,
        [1.0, 0.0],
        [0.5, 0.0],
        [0.5, 0.06],
        [0.5, 0.2],
    );
    p.push([0.5, 0.38]);
    cubic(
        &mut p,
        steps,
        [0.5, 0.38],
        [0.5, 0.46],
        [0.3, 0.5],
        [0.0, 0.5],
    );
    cubic(
        &mut p,
        steps,
        [0.0, 0.5],
        [0.3, 0.5],
        [0.5, 0.54],
        [0.5, 0.62],
    );
    p.push([0.5, 0.8]);
    cubic(
        &mut p,
        steps,
        [0.5, 0.8],
        [0.5, 0.94],
        [0.5, 1.0],
        [1.0, 1.0],
    );
    p
}

fn mirror(path: &[P]) -> Vec<P> {
    path.iter().map(|q| [1.0 - q[0], q[1]]).collect()
}

/// Places a design into the strip `x0..x1` of the width.
fn place(path: &[P], x0: f64, x1: f64) -> Vec<P> {
    path.iter().map(|q| [x0 + q[0] * (x1 - x0), q[1]]).collect()
}

// ------------------------------------------------------------ Fills

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn unit_vec(d: P) -> P {
    let l = d[0].hypot(d[1]);
    if l > 1e-12 {
        [d[0] / l, d[1] / l]
    } else {
        [0.0, 0.0]
    }
}

/// Band along a line with width by arc length (0…1), as quads per segment.
fn ribbon(strips: &mut Vec<(Vec<P>, Vec<P>)>, line: &[P], width: impl Fn(f64) -> f64) {
    if line.len() < 2 {
        return;
    }
    // Subdivide long straight segments so the thickness follows the profile there too.
    let length: f64 = line
        .windows(2)
        .map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]))
        .sum();
    let step = (length / 48.0).max(0.5);
    let mut dense = vec![line[0]];
    for s in line.windows(2) {
        let pieces = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / step)
            .ceil()
            .clamp(1.0, 64.0) as usize;
        for k in 1..=pieces {
            let f = k as f64 / pieces as f64;
            dense.push([
                s[0][0] + (s[1][0] - s[0][0]) * f,
                s[0][1] + (s[1][1] - s[0][1]) * f,
            ]);
        }
    }
    let line = &dense[..];
    let n = line.len();
    let mut s = vec![0.0; n];
    for i in 1..n {
        s[i] = s[i - 1] + (line[i][0] - line[i - 1][0]).hypot(line[i][1] - line[i - 1][1]);
    }
    let total = s[n - 1];
    if total <= 1e-9 {
        return;
    }
    let seg_normal = |i: usize| {
        let d = unit_vec(sub(line[i + 1], line[i]));
        [-d[1], d[0]]
    };
    let normals: Vec<(P, f64)> = (0..n)
        .map(|i| {
            let a = if i > 0 {
                seg_normal(i - 1)
            } else {
                seg_normal(0)
            };
            let b = if i + 1 < n {
                seg_normal(i)
            } else {
                seg_normal(n - 2)
            };
            let m = unit_vec([a[0] + b[0], a[1] + b[1]]);
            if m == [0.0, 0.0] {
                return (b, 1.0);
            }
            // Miter: a bit further out at kinks so the width stays the same.
            let scale = 1.0 / (m[0] * b[0] + m[1] * b[1]).max(0.5);
            (m, scale)
        })
        .collect();
    let offset = |i: usize, side: f64| {
        let (nrm, scale) = normals[i];
        let half = width(s[i] / total) / 2.0 * scale * side;
        [line[i][0] + nrm[0] * half, line[i][1] + nrm[1] * half]
    };
    strips.push((
        (0..n).map(|i| offset(i, 1.0)).collect(),
        (0..n).map(|i| offset(i, -1.0)).collect(),
    ));
}

fn disc_at_scale(out: &mut Vec<Vec<P>>, c: P, r: f64, scale: f64) {
    if r > 0.0 {
        let steps = ((TAU * (r * scale / 2.0).sqrt()).ceil() as usize).clamp(18, 256);
        out.push(
            (0..steps)
                .map(|i| {
                    let a = TAU * i as f64 / steps as f64;
                    [c[0] + r * a.cos(), c[1] + r * a.sin()]
                })
                .collect(),
        );
    }
}

/// Stroke widths as typeset: with the size of the symbol, never thinner than the pen.
fn weights(height: f64, pen: f64, share: f64) -> (f64, f64) {
    let pen = if pen.is_finite() && pen > 0.0 {
        pen
    } else {
        1.0
    };
    let thick = (share * height).clamp(pen * 0.9, pen * 5.0).max(0.5);
    let thin = (thick * 0.3).max(pen * 0.4).max(0.35);
    (thick, thin)
}

fn bracket_fill(out: &mut Vec<(Vec<P>, Vec<P>)>, kind: char, line: &[P], thick: f64, thin: f64) {
    match kind {
        '(' => ribbon(out, line, |t| thin + (thick * 0.8 - thin) * (PI * t).sin()),
        '[' => {
            for (i, pair) in line.windows(2).enumerate() {
                let w = if i == 1 { thick * 0.65 } else { thin * 1.3 };
                ribbon(out, pair, |_| w);
            }
        }
        '{' => ribbon(out, line, |t| {
            thin + (thick * 0.7 - thin) * (TAU * t).sin().abs().powf(0.8)
        }),
        _ => ribbon(out, line, |_| thick * 0.5),
    }
}

/// Strip of the width (from, to) and whether the design is mirrored (closing bracket).
type Side = (f64, f64, bool);

/// A filled outline with exact straight edges and Bézier segments in page coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OperatorPath {
    Move(P),
    Line(P),
    Cubic(P, P, P),
    Close,
}

fn integral_layout(kind: &str) -> Option<(u8, bool)> {
    Some(match kind {
        "INTEGRAL" => (1, false),
        "IINT" => (2, false),
        "IIINT" => (3, false),
        "OINT" => (1, true),
        "OIINT" => (2, true),
        _ => return None,
    })
}

fn integral_copy([x, y]: P, index: u8, count: u8) -> P {
    let pitch = 0.49;
    [
        (x + f64::from(index) * pitch) / (1.0 + f64::from(count - 1) * pitch),
        y,
    ]
}

fn operator_centerlines(kind: &str, f: &Frame, steps: usize) -> Vec<Vec<P>> {
    if let Some((count, ring)) = integral_layout(kind) {
        let top = [0.92, 0.08];
        let mut stroke = vec![top];
        cubic(
            &mut stroke,
            steps,
            top,
            [0.90, -0.02],
            [0.62, -0.03],
            [0.56, 0.16],
        );
        stroke.push([0.44, 0.84]);
        cubic(
            &mut stroke,
            steps,
            [0.44, 0.84],
            [0.38, 1.03],
            [0.10, 1.02],
            [0.08, 0.92],
        );
        let mut lines: Vec<_> = (0..count)
            .map(|index| {
                stroke
                    .iter()
                    .map(|&p| f.unit(integral_copy(p, index, count)))
                    .collect()
            })
            .collect();
        if ring {
            let rx = if count > 1 { 0.3325 } else { 0.3125 };
            lines.push(
                (0..=steps * 2)
                    .map(|i| {
                        let angle = TAU * i as f64 / (steps * 2) as f64;
                        f.unit([0.49 + rx * angle.cos(), 0.51 + 0.0985 * angle.sin()])
                    })
                    .collect(),
            );
        }
        lines
    } else if kind == "SUM" {
        vec![f.map(&[
            [0.94, 0.14],
            [0.9, 0.02],
            [0.08, 0.02],
            [0.58, 0.5],
            [0.06, 0.98],
            [0.9, 0.98],
            [0.95, 0.86],
        ])]
    } else {
        vec![
            f.map(&[[0.045, 0.065], [0.955, 0.065]]),
            f.map(&[[0.24, 0.065], [0.24, 0.94]]),
            f.map(&[[0.76, 0.065], [0.76, 0.94]]),
        ]
    }
}

/// Display operator outlines. Coordinates are normalized to the editable frame, so shear,
/// rotation and mirroring apply to the entire contour, including the Bézier control points.
pub fn operator_outline(kind: &str, points: &[f64]) -> Option<Vec<OperatorPath>> {
    use OperatorPath::{Close, Cubic as C, Line as L, Move as M};
    let f = Frame::new(points)?;
    let (count, ring) = integral_layout(kind).unwrap_or((0, false));
    let path: &[OperatorPath] = match if count == 0 { kind } else { "INTEGRAL" } {
        // A narrow top bar, a slanted upper diagonal, and a slightly heavier base.
        "SUM" => &[
            M([0.06, 0.035]),
            L([0.88, 0.035]),
            L([0.94, 0.24]),
            L([0.90, 0.24]),
            C([0.86, 0.13], [0.81, 0.10], [0.70, 0.10]),
            L([0.23, 0.10]),
            L([0.59, 0.48]),
            L([0.23, 0.88]),
            L([0.73, 0.88]),
            C([0.85, 0.88], [0.90, 0.83], [0.94, 0.73]),
            L([0.98, 0.73]),
            L([0.92, 0.965]),
            L([0.06, 0.965]),
            L([0.06, 0.925]),
            L([0.47, 0.49]),
            L([0.06, 0.075]),
            Close,
        ],
        // Uprights share the crossbar and end in small flared serifs.
        "PRODUCT" => &[
            M([0.045, 0.035]),
            L([0.955, 0.035]),
            L([0.955, 0.095]),
            L([0.89, 0.095]),
            C([0.84, 0.095], [0.82, 0.12], [0.82, 0.19]),
            L([0.82, 0.84]),
            C([0.82, 0.90], [0.845, 0.92], [0.92, 0.92]),
            L([0.92, 0.965]),
            L([0.60, 0.965]),
            L([0.60, 0.92]),
            C([0.675, 0.92], [0.70, 0.90], [0.70, 0.84]),
            L([0.70, 0.105]),
            L([0.30, 0.105]),
            L([0.30, 0.84]),
            C([0.30, 0.90], [0.325, 0.92], [0.40, 0.92]),
            L([0.40, 0.965]),
            L([0.08, 0.965]),
            L([0.08, 0.92]),
            C([0.155, 0.92], [0.18, 0.90], [0.18, 0.84]),
            L([0.18, 0.19]),
            C([0.18, 0.12], [0.16, 0.095], [0.11, 0.095]),
            L([0.045, 0.095]),
            Close,
        ],
        // One continuous silhouette. The tapered spine flows straight into both terminals.
        "INTEGRAL" => &[
            M([0.82, 0.045]),
            C([0.70, -0.005], [0.52, 0.035], [0.46, 0.15]),
            C([0.41, 0.25], [0.39, 0.36], [0.32, 0.68]),
            C([0.29, 0.83], [0.27, 0.95], [0.18, 0.95]),
            C([0.13, 0.95], [0.09, 0.932], [0.09, 0.913]),
            C([0.19, 0.92], [0.21, 0.875], [0.15, 0.854]),
            C([0.085, 0.83], [0.027, 0.868], [0.045, 0.912]),
            C([0.066, 0.976], [0.18, 1.0], [0.28, 0.969]),
            C([0.42, 0.93], [0.47, 0.78], [0.52, 0.63]),
            C([0.57, 0.46], [0.61, 0.22], [0.66, 0.13]),
            C([0.70, 0.035], [0.78, 0.06], [0.80, 0.081]),
            C([0.74, 0.078], [0.72, 0.115], [0.77, 0.134]),
            C([0.84, 0.16], [0.93, 0.124], [0.904, 0.087]),
            C([0.89, 0.066], [0.86, 0.053], [0.82, 0.045]),
            Close,
        ],
        _ => return None,
    };
    let map_path = |command, place: &dyn Fn(P) -> P| match command {
        M(p) => M(f.unit(place(p))),
        L(p) => L(f.unit(place(p))),
        C(a, b, p) => C(f.unit(place(a)), f.unit(place(b)), f.unit(place(p))),
        Close => Close,
    };
    let mut output = Vec::new();
    let copies = count.max(1);
    for i in 0..copies {
        let place = |p| integral_copy(p, i, copies);
        output.extend(path.iter().map(|&cmd| map_path(cmd, &place)));
    }
    if ring {
        // Opposite winding for the inner contour. At the intersections, the stems stay filled.
        let rx = if count > 1 { 0.36 } else { 0.34 };
        for (x, y) in [(rx, -0.115), (rx - 0.055, 0.082)] {
            let k = 0.552_284_749_8;
            let ellipse = [
                M([x, 0.0]),
                C([x, k * y], [k * x, y], [0.0, y]),
                C([-k * x, y], [-x, k * y], [-x, 0.0]),
                C([-x, -k * y], [-k * x, -y], [0.0, -y]),
                C([k * x, -y], [x, -k * y], [x, 0.0]),
                Close,
            ];
            output.extend(
                ellipse
                    .into_iter()
                    .map(|cmd| map_path(cmd, &|[a, b]| [0.49 + a, 0.51 + b])),
            );
        }
    }
    Some(output)
}

fn flatten_operator(path: &[OperatorPath], steps: usize) -> Vec<Vec<P>> {
    let mut contours = Vec::new();
    let mut points = Vec::new();
    for &command in path {
        match command {
            OperatorPath::Move(p) | OperatorPath::Line(p) => points.push(p),
            OperatorPath::Cubic(a, b, p) => {
                if let Some(&from) = points.last() {
                    cubic(&mut points, steps, from, a, b, p);
                }
            }
            OperatorPath::Close => {
                if points.first() == points.last() {
                    points.pop();
                }
                contours.push(std::mem::take(&mut points));
            }
        }
    }
    contours
}

/// Triangulate the whole contour once. Feather only the outer edge to avoid seams inside the sign.
pub fn operator_mesh(contours: Vec<Vec<[f32; 2]>>, feather: f32) -> crate::marker::Mesh {
    use i_triangle::float::triangulatable::Triangulatable;
    if contours.iter().flatten().flatten().any(|v| !v.is_finite()) {
        return crate::marker::Mesh::default();
    }
    let triangles = contours.triangulate().to_triangulation::<u32>();
    let mut mesh = crate::marker::Mesh {
        opacities: vec![1.0; triangles.points.len()],
        positions: triangles.points,
        indices: triangles.indices,
    };
    if feather > 0.0 && !mesh.indices.is_empty() {
        crate::marker::add_feather(&mut mesh, feather);
    }
    mesh
}

/// Center lines and fill of a math symbol. `pen`: stroke width of the shape.
pub fn glyph(k: &str, p: &[f64], pen: f64) -> Option<Glyph> {
    glyph_at_scale(k, p, pen, 1.0)
}

/// Retessellate curved glyph contours for the output scale; straight edges stay exact.
pub fn glyph_at_scale(k: &str, p: &[f64], pen: f64, scale: f64) -> Option<Glyph> {
    if !is_math(k) {
        return None;
    }
    let f = Frame::new(p)?;
    let steps = ((f.w.max(f.h) * scale).sqrt() * 1.5).ceil() as usize;
    let steps = steps.clamp(16, 256);
    let disc = |out: &mut Vec<Vec<P>>, center, radius| disc_at_scale(out, center, radius, scale);
    let mut g = Glyph::default();
    if let Some(path) = operator_outline(k, p) {
        g.contours = flatten_operator(&path, steps);
        g.lines = operator_centerlines(k, &f, steps);
        return Some(g);
    }
    let (thick, thin) = weights(f.h, pen, 0.075);
    match k {
        "ROOT" => {
            // Check mark by height, bar above it to the right edge.
            let cw = (0.34 * f.h).min(f.w);
            let (a, b, c, d, e) = (
                f.along(0.0, 0.6),
                f.along(0.2 * cw, 0.5),
                f.along(0.52 * cw, 1.0),
                f.along(cw, 0.0),
                f.along(f.w, 0.0),
            );
            g.lines.push(vec![a, b, c, d, e]);
            ribbon(&mut g.strips, &[a, b], |t| thin * (0.8 + 0.6 * t));
            ribbon(&mut g.strips, &[b, c], |_| thick * 0.85);
            ribbon(&mut g.strips, &[c, d], |_| thin);
            ribbon(&mut g.strips, &[d, e], |_| thin * 1.1);
        }
        "CHECK" => {
            let line = f.map(&[[0.12, 0.54], [0.38, 0.82], [0.88, 0.18]]);
            let r = thick.max(pen);
            ribbon(&mut g.strips, &line, |_| r);
            disc(&mut g.fill, line[0], r * 0.5);
            disc(&mut g.fill, line[1], r * 0.5);
            disc(&mut g.fill, line[2], r * 0.5);
            g.lines.push(line);
        }
        "CROSS" => {
            let r = thick.max(pen);
            for seg in [[[0.18, 0.18], [0.82, 0.82]], [[0.82, 0.18], [0.18, 0.82]]] {
                let line = f.map(&seg);
                ribbon(&mut g.strips, &line, |_| r);
                disc(&mut g.fill, line[0], r * 0.5);
                disc(&mut g.fill, line[1], r * 0.5);
                g.lines.push(line);
            }
        }
        "BULLET" => {
            let c = f.unit([0.5, 0.5]);
            let rad = (f.w.min(f.h) * 0.28).max(pen);
            disc(&mut g.fill, c, rad);
            let ring: Vec<P> = (0..=16)
                .map(|i| {
                    let a = TAU * i as f64 / 16.0;
                    [c[0] + rad * a.cos(), c[1] + rad * a.sin()]
                })
                .collect();
            g.lines.push(ring);
        }
        "BANG" => {
            let stem = f.map(&[[0.5, 0.10], [0.5, 0.64]]);
            let r = (thick * 1.15).max(pen);
            ribbon(&mut g.strips, &stem, |t| r * (1.1 - 0.35 * t));
            disc(&mut g.fill, stem[0], r * 0.55);
            disc(&mut g.fill, stem[1], r * 0.38);
            g.lines.push(stem);
            let dot = f.unit([0.5, 0.86]);
            disc(&mut g.fill, dot, (r * 0.65).max(pen * 0.8));
            g.lines.push(vec![dot, [dot[0] + 0.5, dot[1]]]);
        }
        "QUESTION" => {
            let r = thick.max(pen);
            let mut pts = Vec::with_capacity(28);
            // Smooth top hook from left up-and-over into the center stem.
            for i in 0..=18 {
                let t = i as f64 / 18.0;
                let a = PI * 1.05 - t * PI * 1.35;
                pts.push([0.5 + 0.26 * a.cos(), 0.28 - 0.19 * a.sin()]);
            }
            pts.push([0.54, 0.48]);
            pts.push([0.50, 0.56]);
            pts.push([0.50, 0.66]);
            let curve = f.map(&pts);
            ribbon(&mut g.strips, &curve, |_| r);
            disc(&mut g.fill, curve[0], r * 0.5);
            disc(&mut g.fill, *curve.last()?, r * 0.5);
            g.lines.push(curve);
            let dot = f.unit([0.5, 0.86]);
            disc(&mut g.fill, dot, (r * 0.65).max(pen * 0.8));
            g.lines.push(vec![dot, [dot[0] + 0.5, dot[1]]]);
        }
        "ARROW_BULLET" => {
            let tri = f.map(&[[0.22, 0.14], [0.84, 0.50], [0.22, 0.86]]);
            g.fill.push(tri.clone());
            let mut outline = tri;
            outline.push(outline[0]);
            g.lines.push(outline);
        }
        _ => {
            let (shape, kind, sides): (Vec<P>, char, &[Side]) = match k {
                "PARENS" => (
                    paren_unit(steps),
                    '(',
                    &[(0.0, 0.14, false), (0.86, 1.0, true)],
                ),
                "BRACKETS" => (
                    bracket_unit(),
                    '[',
                    &[(0.0, 0.12, false), (0.88, 1.0, true)],
                ),
                "BRACES" => (
                    brace_unit(steps),
                    '{',
                    &[(0.0, 0.16, false), (0.84, 1.0, true)],
                ),
                "ABS" => (
                    vec![[0.5, 0.0], [0.5, 1.0]],
                    '|',
                    &[(0.0, 0.1, false), (0.9, 1.0, false)],
                ),
                "PAREN_L" => (paren_unit(steps), '(', &[(0.0, 1.0, false)]),
                "PAREN_R" => (paren_unit(steps), '(', &[(0.0, 1.0, true)]),
                "BRACKET_L" => (bracket_unit(), '[', &[(0.0, 1.0, false)]),
                "BRACKET_R" => (bracket_unit(), '[', &[(0.0, 1.0, true)]),
                "BRACE_L" => (brace_unit(steps), '{', &[(0.0, 1.0, false)]),
                _ => (brace_unit(steps), '{', &[(0.0, 1.0, true)]),
            };
            for &(x0, x1, mirrored) in sides {
                let unit = if mirrored {
                    mirror(&shape)
                } else {
                    shape.clone()
                };
                let line = f.map(&place(&unit, x0, x1));
                bracket_fill(&mut g.strips, kind, &line, thick, thin);
                g.lines.push(line);
            }
        }
    }
    Some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(poly: &[P]) -> f64 {
        let n = poly.len();
        (0..n)
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            / 2.0
    }

    #[test]
    fn every_symbol_has_filled_strokes_inside_its_frame() {
        for (kind, _) in MENU.iter().chain(SINGLES.iter()) {
            let g = glyph(kind, &[100.0, 50.0, 180.0, 50.0, 100.0, 150.0], 2.0).unwrap();
            let polys = g.polygons();
            assert!(!g.lines.is_empty() && !polys.is_empty(), "{kind}");
            let ink: f64 = polys.iter().map(|p| area(p).abs()).sum();
            assert!(ink > 80.0, "{kind}: sichtbare Fläche {ink}");
            for p in polys.iter().flatten() {
                assert!(
                    (94.0..=186.0).contains(&p[0]) && (44.0..=156.0).contains(&p[1]),
                    "{kind}: {p:?}"
                );
            }
        }
        assert!(glyph("RECT", &[0.0; 6], 1.0).is_none());
        assert!(glyph("SUM", &[0.0; 6], 1.0).is_none(), "leerer Rahmen");
    }

    #[test]
    fn a_wider_root_only_lengthens_the_bar() {
        let narrow = glyph("ROOT", &[0.0, 0.0, 60.0, 0.0, 0.0, 40.0], 2.0).unwrap();
        let wide = glyph("ROOT", &[0.0, 0.0, 200.0, 0.0, 0.0, 40.0], 2.0).unwrap();
        // Same check mark, only the bar ends further right.
        let near = |a: P, b: P| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        for i in 0..4 {
            assert!(near(narrow.lines[0][i], wide.lines[0][i]), "Punkt {i}");
        }
        assert!(near(narrow.lines[0][4], [60.0, 0.0]));
        assert!(near(wide.lines[0][4], [200.0, 0.0]));
        // Rotated, it stays the same shape.
        let turned = glyph("ROOT", &[0.0, 0.0, 0.0, 60.0, -40.0, 0.0], 2.0).unwrap();
        for (a, b) in narrow.lines[0].iter().zip(&turned.lines[0]) {
            assert!((b[0] + a[1]).abs() < 1e-9 && (b[1] - a[0]).abs() < 1e-9);
        }
    }

    #[test]
    fn integral_family_preserves_shared_contours_and_ring_holes() {
        let frame = [0., 0., 100., 0., 0., 100.];
        for (kind, count) in [
            ("INTEGRAL", 1),
            ("IINT", 2),
            ("IIINT", 3),
            ("OINT", 3),
            ("OIINT", 4),
        ] {
            let glyph = glyph(kind, &frame, 2.0).unwrap();
            assert_eq!(glyph.contours.len(), count);
            assert!(!glyph.polygons().is_empty(), "{kind}");
            if kind == "OINT" || kind == "OIINT" {
                assert!(area(&glyph.contours[count - 2]) * area(&glyph.contours[count - 1]) < 0.0);
            }
        }
    }

    #[test]
    fn integral_subdivision_increases_with_zoom() {
        let frame = [5., 5., 110., 5., 5., 300.];
        let normal = glyph("INTEGRAL", &frame, 2.0).unwrap();
        let enlarged = glyph_at_scale("INTEGRAL", &frame, 2.0, 64.0).unwrap();
        assert!(enlarged.contours[0].len() > normal.contours[0].len());
        assert_eq!(enlarged.contours[0].first(), normal.contours[0].first());
        for contour in [&normal.contours[0], &enlarged.contours[0]] {
            // Both resolutions contain the same endpoint of the first cubic. The final sample
            // before the closed contour rejoins its start naturally moves as we add vertices.
            assert!(contour.iter().any(|&[x, y]| {
                (x - (5.0 + 105.0 * 0.46)).abs() < 1e-9 && (y - (5.0 + 295.0 * 0.15)).abs() < 1e-9
            }));
        }
    }

    #[test]
    fn quick_note_symbols_render_non_empty_geometry_within_frame() {
        for (k, _) in SYMBOLS {
            assert!(is_math(k), "{k} should be handled by math_shapes");
            let g = glyph(k, &[10.0, 20.0, 50.0, 20.0, 10.0, 60.0], 2.0)
                .unwrap_or_else(|| panic!("missing glyph for {k}"));
            assert!(
                !g.lines.is_empty() || !g.fill.is_empty() || !g.strips.is_empty(),
                "empty geometry for {k}"
            );
        }
    }
}
