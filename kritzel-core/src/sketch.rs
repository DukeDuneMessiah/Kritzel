//! Hand-drawn look for shapes (user wish 2026-12-13, "like Excalidraw"): lines, arrows, rectangles, ellipses, angles,
//! curves and waves can be drawn as if sketched by hand instead of perfectly clean.
//!
//! The method follows rough.js (MIT License, © 2019 Preet Shihn), which Excalidraw uses: every straight stretch is
//! drawn twice as a slightly bowed cubic curve whose control points wander a little; smooth stretches go through
//! jittered points as a Catmull-Rom curve, twice; an ellipse is a jittered loop whose end overlaps its start. The
//! randomness comes from a seed stored with the shape, so the wobble stays the same after zooming, moving or reopening.
//!
//! Only the drawing changes: the shape keeps its clean points (`Shape::p`) for tapping, snapping, editing an angle or
//! a wave, and older versions, which do not know the key, draw it clean.

// The line, ellipse and roughness rules below are ported from rough.js (https://github.com/rough-stuff/rough,
// `src/renderer.ts`, commit 56a2762), which carries this license:
//
// MIT License
//
// Copyright (c) 2019 Preet Shihn
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use crate::model::Shape;

type Point = [f64; 2];

/// Extra key of a hand-drawn shape: `{"seed": n, "rough": r}`.
pub const KEY: &str = "sketch";

/// Hand-drawn, like Excalidraw's "Artist": wavy lines that still meet at their corners.
pub const HAND: f64 = 1.0;
/// Sketchy, like Excalidraw's "Cartoonist": rougher, the ends overshoot the corners.
pub const SKETCHY: f64 = 2.0;

/// How a filled hand-drawn shape is filled, like Excalidraw: hatched lines (the default), crossed lines or solid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillStyle {
    #[default]
    Hachure,
    Cross,
    Solid,
}

impl FillStyle {
    fn key(self) -> &'static str {
        match self {
            Self::Hachure => "hachure",
            Self::Cross => "cross",
            Self::Solid => "solid",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "cross" => Self::Cross,
            "solid" => Self::Solid,
            _ => Self::Hachure,
        }
    }
}

/// The look of one hand-drawn shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sketch {
    pub seed: u32,
    /// 1 hand-drawn, 2 sketchy (Excalidraw's roughness).
    pub roughness: f64,
    /// How its fill (if it has one) is drawn.
    pub fill: FillStyle,
}

impl Sketch {
    /// A new look; `seed` 0 becomes 1 (the generator would otherwise stand still).
    pub fn new(seed: u32, roughness: f64) -> Self {
        Self {
            seed: seed.max(1),
            roughness: roughness.clamp(0.1, 3.0),
            fill: FillStyle::default(),
        }
    }

    /// The same look with another fill.
    pub fn with_fill(self, fill: FillStyle) -> Self {
        Self { fill, ..self }
    }

    /// The look stored with a shape, if it has one. Highlighters and typeset math signs are never hand-drawn.
    pub fn of(shape: &Shape) -> Option<Self> {
        if !can_sketch(shape) {
            return None;
        }
        let value = shape.extra.get(KEY)?;
        let seed = u32::try_from(value.get("seed")?.as_u64()?).ok()?;
        let roughness = value
            .get("rough")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(HAND);
        let fill = value
            .get("fill")
            .and_then(serde_json::Value::as_str)
            .map_or(FillStyle::default(), FillStyle::from_key);
        (roughness > 0.0 && roughness.is_finite())
            .then(|| Self::new(seed, roughness).with_fill(fill))
    }

    /// Stores the look with the shape.
    pub fn store(self, shape: &mut Shape) {
        let mut value = serde_json::json!({"seed": self.seed, "rough": self.roughness});
        if self.fill != FillStyle::default() {
            value["fill"] = self.fill.key().into();
        }
        shape.extra.insert(KEY.into(), value);
    }

    /// The shape's drawn paths in this look, from its clean `paths` (page points).
    pub fn paths(self, shape: &Shape, clean: &[Vec<Point>]) -> Vec<Vec<Point>> {
        let size = extent(clean);
        let linear = matches!(
            shape.k.as_str(),
            "LINE"
                | "ARROW"
                | "DOUBLE_ARROW"
                | "CURVE_ARROW"
                | "CURVE"
                | "ARC"
                | crate::signal::KIND
        );
        let mut opts = Options {
            roughness: adjusted_roughness(self.roughness, size, linear),
            preserve_vertices: self.roughness < SKETCHY,
            // Dashes and dots of a second stroke would not lie on the first one (Excalidraw does the same).
            multi_stroke: shape.d.unwrap_or(0) & 3 == 0,
            curve_fitting: 0.95,
            rng: Rng::new(self.seed),
        };
        let mut out = Vec::new();
        if shape.k == "ELLIPSE" && shape.p.len() == 6 {
            opts.curve_fitting = 1.0;
            ellipse(&shape.p, &mut opts, &mut out);
            if !out.is_empty() {
                return out;
            }
        }
        let arrow = matches!(shape.k.as_str(), "ARROW" | "DOUBLE_ARROW" | "CURVE_ARROW");
        let angle_mark = shape.k == crate::angle_shape::KIND
            && crate::angle_shape::has_dashed_mark(shape)
            && !shape.extra.contains_key(crate::geom::CUT_KEY);
        for (index, path) in clean.iter().enumerate() {
            if angle_mark && index > 0 {
                out.push(path.clone());
            } else if arrow && index > 0 {
                // Arrow heads stay calm, at most hand-drawn (Excalidraw caps their roughness at 1).
                let full = opts.roughness;
                opts.roughness = full.min(HAND);
                sketch_path(path, &mut opts, &mut out);
                opts.roughness = full;
            } else if (arrow || shape.k == "LINE") && path.len() == 2 {
                // Straight lines and shafts like Excalidraw's round lines: two straight strokes between ends that
                // shift a little, no bowing (two bowed strokes crossed each other and looked odd).
                straight_stroke(path[0], path[1], &mut opts, &mut out);
            } else {
                sketch_path(path, &mut opts, &mut out);
            }
        }
        out
    }

    /// Hatched or crossed lines filling a filled shape (`None` for solid fills or no fill), drawn like its outline but
    /// at half its width in the fill color (Excalidraw's `fillWeight`). Lines about four line widths apart at -41°
    /// (rough.js `hachureAngle`), each a short double line.
    pub fn fill_lines(self, shape: &Shape) -> Option<Vec<Vec<Point>>> {
        if shape.f.is_none() || self.fill == FillStyle::Solid {
            return None;
        }
        // A paint bucket fill: its outer ring and its holes (even-odd), else the shape's outline.
        let rings: Vec<Vec<Point>> = crate::region_fill::rings_of(shape).unwrap_or_else(|| {
            vec![crate::geom::shape_outline(shape)
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| [p[0], p[1]])
                .collect()]
        });
        let outline = rings.first().filter(|r| r.len() >= 3)?;
        let mut opts = Options {
            roughness: adjusted_roughness(
                self.roughness,
                extent(std::slice::from_ref(outline)),
                false,
            ),
            preserve_vertices: self.roughness < SKETCHY,
            multi_stroke: true,
            curve_fitting: 0.95,
            rng: Rng::new(self.seed ^ 0x5BD1_E995),
        };
        let gap = (4.0 * shape.w).max(4.0);
        let angles: &[f64] = match self.fill {
            FillStyle::Cross => &[49.0, 139.0],
            _ => &[49.0],
        };
        let mut out = Vec::new();
        for &angle in angles {
            let skip = if opts.roughness >= 1.0 && opts.rng.next() > 0.7 {
                gap
            } else {
                1.0
            };
            for (a, b) in hachure_lines(&rings, gap, angle, skip) {
                double_line(a, b, &mut opts, &mut out);
            }
        }
        Some(out)
    }
}

/// The hatch lines of a hand-drawn shape with a pattern fill, with their color and width: `None` when the shape is
/// filled solid (or not at all). Shared by the screen and every export, so they draw the same.
pub fn pattern_fill(shape: &Shape) -> Option<(Vec<Vec<Point>>, i64, f64)> {
    let lines = Sketch::of(shape)?.fill_lines(shape)?;
    Some((lines, hatch_color(shape.f?), fill_width(shape.w)))
}

/// Width of hatch lines: half the outline's (Excalidraw's `fillWeight`).
pub fn fill_width(width: f64) -> f64 {
    (width / 2.0).max(0.5)
}

/// Color of hatch lines: the fill color at least three quarters opaque, so a light, see-through fill still shows as
/// lines (signed ARGB as stored).
pub fn hatch_color(fill: i64) -> i64 {
    let argb = fill as u32;
    let alpha = (argb >> 24).max(0xC0);
    i64::from(((alpha << 24) | (argb & 0x00FF_FFFF)) as i32)
}

/// Changes how a hand-drawn shape is filled; false when it is not hand-drawn.
pub fn set_fill_style(shape: &mut Shape, fill: FillStyle) -> bool {
    let Some(sketch) = Sketch::of(shape) else {
        return false;
    };
    sketch.with_fill(fill).store(shape);
    true
}

/// Gives any fillable shape a pattern fill (paint bucket): a hand-drawn shape just changes its fill style, a clean
/// one gets the lightest look (roughness 0.1, its outline stays practically straight) so the hatching can be drawn.
/// A bucket fill (`region_fill`) is hatched by hand-drawn lines. False when the shape cannot take a look.
pub fn set_fill_pattern(shape: &mut Shape, fill: FillStyle, seed: u32) -> bool {
    if set_fill_style(shape, fill) {
        return true;
    }
    if !can_sketch(shape) {
        return false;
    }
    let rough = if crate::region_fill::is_region(shape) {
        HAND
    } else {
        0.1
    };
    Sketch::new(seed, rough).with_fill(fill).store(shape);
    true
}

/// Parallel lines `gap` apart at `angle` degrees, clipped to `polygon` with the even-odd rule (the geometry of the
/// `hachure-fill` package rough.js uses): the polygon is turned so the lines run level, scanned, and turned back.
fn hachure_lines(rings: &[Vec<Point>], gap: f64, angle: f64, skip: f64) -> Vec<(Point, Point)> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let turn = |p: Point, back: f64| {
        [
            p[0] * cos + back * p[1] * sin,
            -back * p[0] * sin + p[1] * cos,
        ]
    };
    let turned: Vec<Vec<Point>> = rings
        .iter()
        .map(|ring| ring.iter().map(|&p| turn(p, 1.0)).collect())
        .collect();
    let (low, high) = turned
        .iter()
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
            (l.min(p[1]), h.max(p[1]))
        });
    let mut lines = Vec::new();
    if !(gap > 0.0 && low.is_finite() && high.is_finite()) || (high - low) / gap > 10_000.0 {
        return lines;
    }
    let mut y = low + skip;
    while y <= high {
        let mut xs: Vec<f64> = turned
            .iter()
            .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
            .filter(|(a, b)| (a[1] <= y && b[1] > y) || (b[1] <= y && a[1] > y))
            .map(|(a, b)| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .collect();
        xs.sort_by(f64::total_cmp);
        for &[left, right] in xs.as_chunks::<2>().0 {
            if right - left > 0.5 {
                lines.push((turn([left, y], -1.0), turn([right, y], -1.0)));
            }
        }
        y += gap;
    }
    lines
}

/// A straight line drawn twice between ends that each shift a little (rough.js `curve` with two points, which
/// Excalidraw uses for round lines and arrows).
fn straight_stroke(a: Point, b: Point, opts: &mut Options, out: &mut Vec<Vec<Point>>) {
    let offsets = [
        1.0 + opts.roughness * 0.2,
        1.5 * (1.0 + opts.roughness * 0.22),
    ];
    for (pass, offset) in offsets.into_iter().enumerate() {
        if pass == 1 && !opts.multi_stroke {
            break;
        }
        let shift = |p: Point, opts: &mut Options| {
            [
                p[0] + opts.offset_opt(offset, 1.0),
                p[1] + opts.offset_opt(offset, 1.0),
            ]
        };
        let points = [
            shift(a, opts),
            shift(a, opts),
            shift(b, opts),
            shift(b, opts),
        ];
        out.push(catmull_rom(&points));
    }
}

/// Removes the hand-drawn look: the shape is drawn clean again.
pub fn clear(shape: &mut Shape) {
    shape.extra.remove(KEY);
}

/// Whether a shape can take the hand-drawn look (not highlighters, not typeset math signs).
pub fn can_sketch(shape: &Shape) -> bool {
    shape.pen != "HIGHLIGHTER" && !crate::geom::is_math_shape(&shape.k)
}

/// The paths a shape is drawn with: hand-drawn when it has the look, else `clean` itself.
pub fn drawn_paths(shape: &Shape, clean: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    match Sketch::of(shape) {
        Some(sketch) => sketch.paths(shape, &clean),
        // A curve in a coordinate system is drawn by the hand of its chart.
        None => match crate::hand_line::Hand::of(shape) {
            Some(hand) => hand.lines(&clean),
            None => clean,
        },
    }
}

/// Hand-drawn strokes for a plain polyline in page points (chart axes, ticks and arrow heads): a straight piece as
/// two strokes between slightly shifted ends like a hand-drawn line, a longer path split at its corners.
pub fn polyline_paths(seed: u32, roughness: f64, path: &[Point]) -> Vec<Vec<Point>> {
    if path.len() < 2 {
        return vec![path.to_vec()];
    }
    let mut opts = Options {
        roughness: adjusted_roughness(roughness, extent(&[path.to_vec()]), true),
        preserve_vertices: roughness < SKETCHY,
        multi_stroke: true,
        curve_fitting: 0.95,
        rng: Rng::new(seed),
    };
    let mut out = Vec::new();
    if path.len() == 2 {
        straight_stroke(path[0], path[1], &mut opts, &mut out);
    } else {
        sketch_path(path, &mut opts, &mut out);
    }
    if out.is_empty() {
        out.push(path.to_vec());
    }
    out
}

/// A seed for a new hand-drawn shape from a time and a running number (different for every shape made).
pub fn seed(time_ms: i64, counter: u64) -> u32 {
    let mixed = (time_ms as u64 ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((mixed >> 32) as u32).max(1)
}

/// rough.js's generator (Park–Miller): the same seed gives the same wobble on every device.
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(48271);
        f64::from(self.0 & 0x7FFF_FFFF) / 2_147_483_648.0
    }
}

struct Options {
    roughness: f64,
    preserve_vertices: bool,
    multi_stroke: bool,
    curve_fitting: f64,
    rng: Rng,
}

/// Default largest random offset (page points ≈ pixels at 100 %) and bowing of rough.js.
const MAX_OFFSET: f64 = 2.0;
const BOWING: f64 = 1.0;
const CURVE_STEPS: f64 = 9.0;

impl Options {
    /// A random value between `min` and `max`, scaled by the roughness (rough.js `_offset`).
    fn offset(&mut self, min: f64, max: f64, gain: f64) -> f64 {
        self.roughness * gain * (self.rng.next() * (max - min) + min)
    }

    /// A random value between `-x` and `x`, scaled by the roughness (rough.js `_offsetOpt`).
    fn offset_opt(&mut self, x: f64, gain: f64) -> f64 {
        self.offset(-x, x, gain)
    }
}

/// Width and height of what is drawn.
fn extent(paths: &[Vec<Point>]) -> (f64, f64) {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in paths.iter().flatten() {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    let size = |i: usize| (max[i] - min[i]).max(0.0);
    (size(0), size(1))
}

/// Small shapes wobble less, so a small box still reads as a box (Excalidraw's `adjustRoughness`).
fn adjusted_roughness(roughness: f64, (w, h): (f64, f64), linear: bool) -> f64 {
    let (big, small) = (w.max(h), w.min(h));
    if (small >= 20.0 && big >= 50.0) || (linear && big >= 50.0) {
        roughness
    } else {
        (roughness / if big < 10.0 { 3.0 } else { 2.0 }).min(2.5)
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Turn in radians between the stretches `a→b` and `b→c`.
fn turn(a: Point, b: Point, c: Point) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    let cross = u[0] * v[1] - u[1] * v[0];
    let dot = u[0] * v[0] + u[1] * v[1];
    cross.atan2(dot).abs()
}

/// Sharper turns than this split a path into stretches drawn on their own (corners of rectangles, arrow heads).
const CORNER: f64 = 0.52; // about 30°
/// Shortest side (page points) next to a corner; finer sampling is a curve.
const CORNER_SIDE: f64 = 6.0;

/// One clean path: split at its corners; straight stretches become double lines, smooth ones double curves.
fn sketch_path(path: &[Point], opts: &mut Options, out: &mut Vec<Vec<Point>>) {
    let points: Vec<Point> = path
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .fold(Vec::new(), |mut acc, p| {
            if acc
                .last()
                .is_none_or(|&last: &Point| distance(last, p) > 1e-6)
            {
                acc.push(p);
            }
            acc
        });
    if points.len() < 2 {
        return;
    }
    let mut start = 0;
    for i in 1..points.len() {
        // A corner between two real sides (polygons, arrow heads); the tight bends of a finely sampled curve, such as
        // the crest of a wave, are no corners.
        let corner = i + 1 < points.len()
            && turn(points[i - 1], points[i], points[i + 1]) > CORNER
            && distance(points[i - 1], points[i]) >= CORNER_SIDE
            && distance(points[i], points[i + 1]) >= CORNER_SIDE;
        if corner || i + 1 == points.len() {
            stretch(&points[start..=i], opts, out);
            start = i;
        }
    }
}

/// Segments longer than this (page points) are straight pieces of their own, like the sides of a rounded rectangle;
/// runs of shorter segments are sampled curves (arcs, ellipses, waves).
const LONG_SEGMENT: f64 = 24.0;

/// A run without corners: long straight segments become double lines, the short ones between them double curves.
fn stretch(run: &[Point], opts: &mut Options, out: &mut Vec<Vec<Point>>) {
    let mut smooth: Vec<Point> = vec![run[0]];
    let flush =
        |smooth: &mut Vec<Point>, opts: &mut Options, out: &mut Vec<Vec<Point>>| match smooth.len()
        {
            0 | 1 => {}
            2 => double_line(smooth[0], smooth[1], opts, out),
            _ if straight(smooth) => double_line(smooth[0], smooth[smooth.len() - 1], opts, out),
            _ => curve(smooth, opts, out),
        };
    for w in run.windows(2) {
        if distance(w[0], w[1]) > LONG_SEGMENT {
            flush(&mut smooth, opts, out);
            double_line(w[0], w[1], opts, out);
            smooth = vec![w[1]];
        } else {
            smooth.push(w[1]);
        }
    }
    flush(&mut smooth, opts, out);
}

/// Whether a run of points lies on (almost) one straight line, so it is drawn as one line.
fn straight(run: &[Point]) -> bool {
    let (a, b) = (run[0], run[run.len() - 1]);
    let length = distance(a, b);
    length > 0.0
        && run.iter().all(|p| {
            ((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])).abs() / length < 0.5
        })
}

/// A straight stretch drawn twice (rough.js `_doubleLine`).
fn double_line(a: Point, b: Point, opts: &mut Options, out: &mut Vec<Vec<Point>>) {
    out.push(line(a, b, opts, false));
    if opts.multi_stroke {
        out.push(line(a, b, opts, true));
    }
}

/// One slightly bowed stroke from `a` to `b` (rough.js `_line`), as a polyline.
fn line(a: Point, b: Point, opts: &mut Options, overlay: bool) -> Vec<Point> {
    let length = distance(a, b);
    let gain = if length < 200.0 {
        1.0
    } else if length > 500.0 {
        0.4
    } else {
        -0.0016668 * length + 1.233334
    };
    let mut offset = MAX_OFFSET;
    if offset * offset * 100.0 > length * length {
        offset = length / 10.0;
    }
    let jitter = if overlay { offset / 2.0 } else { offset };
    let diverge = 0.2 + opts.rng.next() * 0.2;
    let mid = [
        BOWING * MAX_OFFSET * (b[1] - a[1]) / 200.0,
        BOWING * MAX_OFFSET * (a[0] - b[0]) / 200.0,
    ];
    let mid = [opts.offset_opt(mid[0], gain), opts.offset_opt(mid[1], gain)];
    let end = |p: Point, opts: &mut Options| {
        if opts.preserve_vertices {
            p
        } else {
            [
                p[0] + opts.offset_opt(jitter, gain),
                p[1] + opts.offset_opt(jitter, gain),
            ]
        }
    };
    let start = end(a, opts);
    let c1 = [
        mid[0] + a[0] + (b[0] - a[0]) * diverge + opts.offset_opt(jitter, gain),
        mid[1] + a[1] + (b[1] - a[1]) * diverge + opts.offset_opt(jitter, gain),
    ];
    let c2 = [
        mid[0] + a[0] + 2.0 * (b[0] - a[0]) * diverge + opts.offset_opt(jitter, gain),
        mid[1] + a[1] + 2.0 * (b[1] - a[1]) * diverge + opts.offset_opt(jitter, gain),
    ];
    let finish = end(b, opts);
    let steps = (length / 8.0).clamp(4.0, 24.0) as usize;
    let mut polyline = vec![start];
    bezier(start, c1, c2, finish, steps, &mut polyline);
    polyline
}

/// Appends the cubic Bézier `p0 … p3` without its start point, in `steps` pieces.
fn bezier(p0: Point, p1: Point, p2: Point, p3: Point, steps: usize, out: &mut Vec<Point>) {
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push([
            a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
            a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
        ]);
    }
}

/// A Catmull-Rom curve through `points` (rough.js `_curve`, tightness 0), as a polyline starting at `points[1]`.
fn catmull_rom(points: &[Point]) -> Vec<Point> {
    let mut out = Vec::new();
    if points.len() < 4 {
        return points.get(1..).map(<[Point]>::to_vec).unwrap_or_default();
    }
    out.push(points[1]);
    for i in 1..points.len() - 2 {
        let (p0, p1, p2, p3) = (points[i - 1], points[i], points[i + 1], points[i + 2]);
        let c1 = [p1[0] + (p2[0] - p0[0]) / 6.0, p1[1] + (p2[1] - p0[1]) / 6.0];
        let c2 = [p2[0] - (p3[0] - p1[0]) / 6.0, p2[1] - (p3[1] - p1[1]) / 6.0];
        let steps = (distance(p1, p2) / 4.0).clamp(3.0, 16.0) as usize;
        bezier(p1, c1, c2, p2, steps, &mut out);
    }
    out
}

/// A smooth run (a wave, an arc, a rounded corner) drawn twice, each stroke pushed off the clean curve by a gentle,
/// slowly changing amount along its normal. Unlike rough.js, which jitters a point every few pixels, this keeps tight
/// bends such as the crest of a wave free of kinks. Hand-drawn strokes keep their ends on the curve, sketchy ones
/// start and stop a little beside it.
fn curve(run: &[Point], opts: &mut Options, out: &mut Vec<Vec<Point>>) {
    let points = subdivided(run, 4.0);
    out.push(wobble(&points, 1.0 + opts.roughness * 0.2, opts));
    if opts.multi_stroke {
        out.push(wobble(&points, 1.5 * (1.0 + opts.roughness * 0.22), opts));
    }
}

/// The run with no piece longer than `step` page points.
fn subdivided(run: &[Point], step: f64) -> Vec<Point> {
    let mut out = vec![run[0]];
    for w in run.windows(2) {
        let pieces = (distance(w[0], w[1]) / step).ceil().max(1.0) as usize;
        for k in 1..=pieces {
            let t = k as f64 / pieces as f64;
            out.push([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ]);
        }
    }
    out
}

/// One stroke along `points`, pushed along the normal by two slow waves of random length and phase (`offset` page
/// points at most, times the roughness).
fn wobble(points: &[Point], offset: f64, opts: &mut Options) -> Vec<Point> {
    use std::f64::consts::TAU;
    let amplitude = offset * opts.roughness;
    let waves = [
        (70.0 + 70.0 * opts.rng.next(), 0.75, TAU * opts.rng.next()),
        (25.0 + 20.0 * opts.rng.next(), 0.3, TAU * opts.rng.next()),
    ];
    let mut along = Vec::with_capacity(points.len());
    let mut walked = 0.0;
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            walked += distance(points[i - 1], *p);
        }
        along.push(walked);
    }
    let length = walked.max(1e-9);
    let pinned = opts.preserve_vertices;
    let (start_shift, end_shift) = if pinned {
        ([0.0; 2], [0.0; 2])
    } else {
        let mut shift = || [opts.offset_opt(offset, 1.0), opts.offset_opt(offset, 1.0)];
        (shift(), shift())
    };
    points
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let (before, after) = (
                points[i.saturating_sub(1)],
                points[(i + 1).min(points.len() - 1)],
            );
            let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
            let norm = dx.hypot(dy).max(1e-9);
            let normal = [-dy / norm, dx / norm];
            let s = along[i];
            let mut push = waves
                .iter()
                .map(|&(wavelength, weight, phase)| weight * (TAU * s / wavelength + phase).sin())
                .sum::<f64>()
                * amplitude;
            // Hand-drawn: the stroke leaves and reaches the curve's ends exactly (like rough.js's kept vertices).
            if pinned {
                push *= (s / 12.0).min((length - s) / 12.0).clamp(0.0, 1.0);
            }
            let t = s / length;
            [
                p[0] + normal[0] * push + start_shift[0] * (1.0 - t) + end_shift[0] * t,
                p[1] + normal[1] * push + start_shift[1] * (1.0 - t) + end_shift[1] * t,
            ]
        })
        .collect()
}

/// An ellipse stored as center and two axis ends (`ELLIPSE`): a jittered loop whose end overlaps its start, drawn
/// twice (rough.js `ellipseWithParams`).
fn ellipse(p: &[f64], opts: &mut Options, out: &mut Vec<Vec<Point>>) {
    let center = [p[0], p[1]];
    let (u, v) = ([p[2] - p[0], p[3] - p[1]], [p[4] - p[0], p[5] - p[1]]);
    let (mut rx, mut ry) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
    if !(rx > 0.0 && ry > 0.0 && rx.is_finite() && ry.is_finite()) {
        return;
    }
    let (ux, vx) = ([u[0] / rx, u[1] / rx], [v[0] / ry, v[1] / ry]);
    let to_page = |q: Point| {
        [
            center[0] + ux[0] * q[0] + vx[0] * q[1],
            center[1] + ux[1] * q[0] + vx[1] * q[1],
        ]
    };
    let psq = (std::f64::consts::TAU * ((rx * rx + ry * ry) / 2.0).sqrt()).sqrt();
    let steps = CURVE_STEPS.max(CURVE_STEPS / 200f64.sqrt() * psq).ceil();
    let increment = std::f64::consts::TAU / steps;
    let fit = 1.0 - opts.curve_fitting;
    rx += opts.offset_opt(rx * fit, 1.0);
    ry += opts.offset_opt(ry * fit, 1.0);
    let overlap_inner = opts.offset(0.4, 1.0, 1.0);
    let overlap = increment * opts.offset(0.1, overlap_inner, 1.0);
    let first = ellipse_points(increment, rx, ry, 1.0, overlap, opts);
    out.push(catmull_rom(&first).into_iter().map(to_page).collect());
    if opts.multi_stroke {
        let second = ellipse_points(increment, rx, ry, 1.5, 0.0, opts);
        out.push(catmull_rom(&second).into_iter().map(to_page).collect());
    }
}

/// The jittered points around an ellipse in its own axes (rough.js `_computeEllipsePoints`).
fn ellipse_points(
    increment: f64,
    rx: f64,
    ry: f64,
    offset: f64,
    overlap: f64,
    opts: &mut Options,
) -> Vec<Point> {
    let at = |radius: f64, angle: f64, opts: &mut Options| {
        [
            opts.offset_opt(offset, 1.0) + radius * rx * angle.cos(),
            opts.offset_opt(offset, 1.0) + radius * ry * angle.sin(),
        ]
    };
    let start = opts.offset_opt(0.5, 1.0) - std::f64::consts::FRAC_PI_2;
    let mut points = vec![at(0.9, start - increment, opts)];
    let end = std::f64::consts::TAU + start - 0.01;
    let mut angle = start;
    while angle < end {
        points.push(at(1.0, angle, opts));
        angle += increment;
    }
    points.push(at(1.0, start + std::f64::consts::TAU + overlap * 0.5, opts));
    points.push(at(0.98, start + overlap, opts));
    points.push(at(0.9, start + overlap * 0.5, opts));
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(kind: &str, p: Vec<f64>) -> Shape {
        Shape {
            id: "s".into(),
            k: kind.into(),
            pen: "BALLPOINT".into(),
            c: 0,
            w: 2.0,
            p,
            d: None,
            f: None,
            extra: Default::default(),
        }
    }

    fn sketched(kind: &str, p: Vec<f64>, look: Sketch) -> (Shape, Vec<Vec<Point>>) {
        let mut s = shape(kind, p);
        look.store(&mut s);
        let clean = crate::geom::base_paths(&s);
        let paths = drawn_paths(&s, clean);
        (s, paths)
    }

    fn near(paths: &[Vec<Point>], target: Point, within: f64) -> bool {
        paths
            .iter()
            .flatten()
            .any(|p| distance(*p, target) <= within)
    }

    #[test]
    fn the_look_is_stored_with_the_shape_and_the_same_seed_draws_the_same() {
        let look = Sketch::new(42, HAND);
        let (stored, a) = sketched("RECT", vec![0.0, 0.0, 200.0, 100.0], look);
        assert_eq!(Sketch::of(&stored), Some(look));
        let (_, b) = sketched("RECT", vec![0.0, 0.0, 200.0, 100.0], look);
        assert_eq!(a, b, "the same wobble every time");
        let (_, other) = sketched("RECT", vec![0.0, 0.0, 200.0, 100.0], Sketch::new(43, HAND));
        assert_ne!(a, other);
        let mut clean = stored.clone();
        clear(&mut clean);
        assert_eq!(Sketch::of(&clean), None);
        let round_trip: Shape =
            serde_json::from_str(&serde_json::to_string(&stored).unwrap()).unwrap();
        assert_eq!(Sketch::of(&round_trip), Some(look));
    }

    #[test]
    fn a_hand_drawn_rectangle_has_two_wavy_strokes_per_side_that_meet_at_the_corners() {
        let mut rect = shape("RECT", vec![0.0, 0.0, 200.0, 100.0]);
        rect.extra.insert("roundCorners".into(), false.into());
        Sketch::new(7, HAND).store(&mut rect);
        let paths = drawn_paths(&rect, crate::geom::base_paths(&rect));
        assert_eq!(paths.len(), 8, "four sides, two strokes each");
        // Hand-drawn keeps the corners where they are; between them the strokes wander off the clean line.
        for corner in [[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]] {
            assert!(near(&paths, corner, 1e-9), "{corner:?}");
        }
        let off_line = paths
            .iter()
            .flatten()
            .map(|p| {
                p[1].abs()
                    .min((p[1] - 100.0).abs())
                    .min(p[0].abs())
                    .min((p[0] - 200.0).abs())
            })
            .fold(0.0_f64, f64::max);
        assert!(off_line > 0.3 && off_line < 6.0, "{off_line}");
        // Rounded corners: the four sides stay double lines, the corners become small double curves.
        let (_, rounded) = sketched("RECT", vec![0.0, 0.0, 200.0, 100.0], Sketch::new(7, HAND));
        assert_eq!(
            rounded.len(),
            16,
            "four sides and four corners, two strokes each"
        );
    }

    #[test]
    fn sketchy_ends_overshoot_the_corners_and_dashed_shapes_get_one_stroke() {
        let (_, paths) = sketched("LINE", vec![0.0, 0.0, 300.0, 0.0], Sketch::new(9, SKETCHY));
        assert_eq!(paths.len(), 2);
        assert!(!near(&paths, [0.0, 0.0], 1e-6), "the ends move");
        assert!(near(&paths, [0.0, 0.0], 8.0));
        let mut dashed = shape("LINE", vec![0.0, 0.0, 300.0, 0.0]);
        dashed.d = Some(1);
        Sketch::new(9, HAND).store(&mut dashed);
        let clean = crate::geom::base_paths(&dashed);
        assert_eq!(drawn_paths(&dashed, clean).len(), 1);
    }

    #[test]
    fn an_ellipse_is_a_loop_that_overlaps_its_start_near_the_clean_outline() {
        let (_, paths) = sketched(
            "ELLIPSE",
            vec![100.0, 100.0, 180.0, 100.0, 100.0, 150.0],
            Sketch::new(3, HAND),
        );
        assert_eq!(paths.len(), 2);
        for path in &paths {
            assert!(path.len() > 30);
            for p in path {
                let (x, y) = ((p[0] - 100.0) / 80.0, (p[1] - 100.0) / 50.0);
                let r = x.hypot(y);
                assert!(r > 0.8 && r < 1.12, "{p:?} at {r}");
            }
        }
    }

    #[test]
    fn waves_angles_and_arrows_keep_their_shape_and_small_shapes_wobble_less() {
        // A sine from the shape menu: two smooth strokes along the wave.
        let Some(crate::model::Element::Shape(mut sine)) = crate::shapes::shape_from_drag(
            "SINE",
            (0.0, 0.0),
            (300.0, 80.0),
            "s",
            "BALLPOINT",
            0,
            2.0,
        ) else {
            panic!("sine")
        };
        Sketch::new(5, HAND).store(&mut sine);
        let clean = crate::geom::base_paths(&sine);
        let paths = drawn_paths(&sine, clean.clone());
        assert_eq!(paths.len(), 2, "the whole wave in one stroke, twice");
        for p in paths.iter().flatten() {
            let nearest = clean
                .iter()
                .flatten()
                .map(|q| distance(*p, *q))
                .fold(f64::INFINITY, f64::min);
            assert!(nearest < 6.0, "{p:?} is {nearest} from the wave");
        }
        // An angle: two legs and the arc, each drawn twice, the vertex kept.
        let (_, angle) = sketched(
            crate::angle_shape::KIND,
            vec![200.0, 300.0, 100.0, 300.0, 100.0, 200.0],
            Sketch::new(11, HAND),
        );
        assert_eq!(angle.len(), 6);
        assert!(near(&angle, [100.0, 300.0], 1e-9));
        // An arrow: the shaft and both sides of its head.
        let (_, arrow) = sketched("ARROW", vec![0.0, 0.0, 200.0, 0.0], Sketch::new(13, HAND));
        assert!(arrow.len() >= 6);
        // A tiny box wobbles less than a large one.
        assert!(adjusted_roughness(1.0, (8.0, 8.0), false) < 0.4);
        assert_eq!(adjusted_roughness(1.0, (80.0, 30.0), false), 1.0);
        assert_eq!(adjusted_roughness(2.0, (90.0, 0.0), true), 2.0);
    }

    #[test]
    fn highlighters_and_math_signs_stay_clean_and_seeds_differ() {
        let mut marker = shape("RECT", vec![0.0, 0.0, 100.0, 100.0]);
        marker.pen = "HIGHLIGHTER".into();
        Sketch::new(1, HAND).store(&mut marker);
        assert_eq!(Sketch::of(&marker), None);
        assert!(!can_sketch(&shape(
            "INTEGRAL",
            vec![0.0, 0.0, 10.0, 0.0, 0.0, 20.0]
        )));
        assert_ne!(seed(1000, 1), seed(1000, 2));
        assert_ne!(seed(1000, 1), 0);
        assert_eq!(Sketch::new(0, HAND).seed, 1);
    }

    #[test]
    fn filled_hand_drawn_shapes_get_hatched_or_crossed_lines_inside_or_a_solid_fill() {
        let mut rect = shape("RECT", vec![0.0, 0.0, 200.0, 100.0]);
        rect.extra.insert("roundCorners".into(), false.into());
        rect.f = Some(0xFFFF_C107_u32 as i32 as i64);
        let look = Sketch::new(21, HAND);
        look.store(&mut rect);
        let hatch = look.fill_lines(&rect).expect("hachure by default");
        assert!(hatch.len() > 20, "{}", hatch.len());
        // Every hatch line stays (about) inside the box.
        assert!(hatch
            .iter()
            .flatten()
            .all(|p| p[0] > -4.0 && p[0] < 204.0 && p[1] > -4.0 && p[1] < 104.0));
        let cross = look.with_fill(FillStyle::Cross).fill_lines(&rect).unwrap();
        assert!(cross.len() > hatch.len() * 3 / 2);
        assert!(look.with_fill(FillStyle::Solid).fill_lines(&rect).is_none());
        assert!(set_fill_style(&mut rect, FillStyle::Cross));
        assert_eq!(Sketch::of(&rect).unwrap().fill, FillStyle::Cross);
        rect.f = None;
        assert!(look.fill_lines(&rect).is_none(), "no fill, no lines");
        let mut clean = shape("RECT", vec![0.0, 0.0, 10.0, 10.0]);
        assert!(!set_fill_style(&mut clean, FillStyle::Solid));
    }

    #[test]
    fn straight_lines_are_two_unbent_strokes_and_arrow_heads_stay_calm() {
        let (_, line) = sketched("LINE", vec![0.0, 0.0, 300.0, 0.0], Sketch::new(9, SKETCHY));
        assert_eq!(line.len(), 2);
        for stroke in &line {
            // Unbent: every point is close to the stroke's own chord.
            let (a, b) = (stroke[0], stroke[stroke.len() - 1]);
            assert!(stroke.iter().all(|p| {
                ((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])).abs()
                    / distance(a, b)
                    < 0.6
            }));
        }
        // The sketchy arrow's head wobbles no more than a hand-drawn one: its strokes stay near the tip.
        let (_, arrow) = sketched(
            "ARROW",
            vec![0.0, 0.0, 200.0, 0.0],
            Sketch::new(13, SKETCHY),
        );
        let head: Vec<&Point> = arrow[2..].iter().flatten().collect();
        assert!(
            head.iter().all(|p| p[0] > 170.0 && p[1].abs() < 20.0),
            "{head:?}"
        );
    }

    /// Side by side with Excalidraw (user wish 2026-12-13): writes `target/sketch-compare/shapes.json` (the clean
    /// geometry, for drawing the same shapes with rough.js the way Excalidraw does) and `kritzel.svg` (our drawing).
    /// `cargo test -p kritzel-core --lib sketch_comparison -- --ignored`.
    #[test]
    #[ignore = "writes comparison files"]
    fn sketch_comparison() {
        use std::fmt::Write as _;
        let kinds = [
            "LINE",
            "ARROW",
            "DOUBLE_ARROW",
            "ELBOW_ARROW",
            "RECT",
            "ELLIPSE",
            "TRIANGLE",
            "DIAMOND",
            "STAR",
            "SINE",
        ];
        let (mut json, mut svg) = (Vec::new(), String::new());
        let columns = ["Glatt", "Handgezeichnet", "Skizze"];
        let _ = write!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="595" height="1060" viewBox="0 0 595 1060"><rect width="595" height="1060" fill="white"/>"#
        );
        for (look, name) in columns.iter().enumerate() {
            let _ = write!(
                svg,
                r##"<text x="{}" y="40" font-family="Inter, sans-serif" font-size="13" fill="#444">{name}</text>"##,
                60 + look * 180
            );
        }
        for (row, kind) in kinds.iter().enumerate() {
            let top = 60.0 + row as f64 * 80.0;
            for look in 0..3 {
                let left = 50.0 + look as f64 * 180.0;
                let (a, b) = if matches!(*kind, "LINE" | "ARROW" | "DOUBLE_ARROW") {
                    ((left, top + 40.0), (left + 140.0, top + 10.0))
                } else {
                    ((left, top), (left + 140.0, top + 52.0))
                };
                let seed = 1000 + (row * 3 + look) as u32;
                let Some(crate::model::Element::Shape(mut shape)) =
                    crate::shapes::shape_from_drag(kind, a, b, "s", "BALLPOINT", 0, 2.0)
                else {
                    panic!("{kind}")
                };
                shape.extra.insert("roundCorners".into(), false.into());
                let clean = crate::geom::base_paths(&shape);
                json.push(serde_json::json!({
                    "kind": shape.k, "p": shape.p, "paths": clean, "seed": seed, "roughness": look,
                    "heads": matches!(shape.k.as_str(), "ARROW" | "DOUBLE_ARROW" | "CURVE_ARROW"),
                }));
                if look > 0 {
                    Sketch::new(seed, look as f64).store(&mut shape);
                }
                for path in drawn_paths(&shape, clean) {
                    let points: Vec<String> = path
                        .iter()
                        .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                        .collect();
                    let _ = write!(
                        svg,
                        r##"<polyline points="{}" fill="none" stroke="#222" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"##,
                        points.join(" ")
                    );
                }
            }
        }
        // Fills, hand-drawn: hatched, crossed and solid in the three columns.
        let fills = [FillStyle::Hachure, FillStyle::Cross, FillStyle::Solid];
        let color = 0xFFFF_C107_u32 as i32 as i64;
        let fills_top = 60.0 + kinds.len() as f64 * 80.0;
        for (column, name) in ["Schraffur", "Kreuzschraffur", "Voll"].iter().enumerate() {
            let _ = write!(
                svg,
                r##"<text x="{}" y="{}" font-family="Inter, sans-serif" font-size="11" fill="#666">Handgezeichnet, {name}</text>"##,
                50 + column * 180,
                fills_top - 8.0
            );
        }
        for (row, kind) in ["RECT", "ELLIPSE"].iter().enumerate() {
            let top = 60.0 + (kinds.len() + row) as f64 * 80.0;
            for (column, fill) in fills.iter().enumerate() {
                let left = 50.0 + column as f64 * 180.0;
                let seed = 2000 + (row * 3 + column) as u32;
                let Some(crate::model::Element::Shape(mut shape)) = crate::shapes::shape_from_drag(
                    kind,
                    (left, top),
                    (left + 140.0, top + 60.0),
                    "s",
                    "BALLPOINT",
                    0,
                    2.0,
                ) else {
                    panic!("{kind}")
                };
                shape.extra.insert("roundCorners".into(), false.into());
                shape.f = Some(color);
                let clean = crate::geom::base_paths(&shape);
                json.push(serde_json::json!({
                    "kind": shape.k, "p": shape.p, "paths": clean, "seed": seed, "roughness": 1,
                    "heads": false, "fill": fill.key(),
                }));
                let look = Sketch::new(seed, HAND).with_fill(*fill);
                look.store(&mut shape);
                match pattern_fill(&shape) {
                    Some((lines, _, width)) => {
                        for line in lines {
                            let points: Vec<String> = line
                                .iter()
                                .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                                .collect();
                            let _ = write!(
                                svg,
                                r##"<polyline points="{}" fill="none" stroke="#ffc107" stroke-width="{width}" stroke-linecap="round"/>"##,
                                points.join(" ")
                            );
                        }
                    }
                    None => {
                        let points: Vec<String> = crate::geom::shape_outline(&shape)
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                            .collect();
                        let _ = write!(
                            svg,
                            r##"<polygon points="{}" fill="#ffc107"/>"##,
                            points.join(" ")
                        );
                    }
                }
                for path in drawn_paths(&shape, clean) {
                    let points: Vec<String> = path
                        .iter()
                        .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                        .collect();
                    let _ = write!(
                        svg,
                        r##"<polyline points="{}" fill="none" stroke="#222" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"##,
                        points.join(" ")
                    );
                }
            }
        }
        svg.push_str("</svg>");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/sketch-compare");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("shapes.json"),
            serde_json::to_string(&json).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("kritzel.svg"), svg).unwrap();
    }
}
