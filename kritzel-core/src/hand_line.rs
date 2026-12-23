//! The hand that draws a coordinate system (user wish 2026-12-22: "not handwritten enough yet"): axes, ticks and
//! curves swing a little like lines drawn without a ruler, with the pressure of a pen.
//!
//! All lines of a chart swing through one field that is fixed to the crossing of its axes. So a curve still touches
//! the axis where it crosses it, an impulse stands on the axis and a filled area ends at its curve, and the lines
//! keep their shape while the chart is moved or its axes grow. On top every line trembles a little on its own.
//!
//! Only the drawing changes. The stored points stay exact for tapping, snapping and reading values.

use crate::model::Shape;
use crate::signal::Axes;
use serde_json::{json, Value};

type Point = [f64; 2];

/// Key of a curve or area drawn by the hand of its chart: `[dx, dy, seed, size]`, the way from its first point to the
/// crossing of the axes, the seed of the chart and the size of the swing. Printed charts leave it out.
pub const KEY: &str = "hand";

/// Swing of a long line and of the shorter waves on it (page points at 10 pt lettering).
const SWING: f64 = 1.4;
const WAVE: f64 = 0.5;
/// Lengths of these waves (page points).
const LONG: f64 = 105.0;
const SHORT: f64 = 34.0;
/// Tremble of a single line, and how long one is.
const TREMBLE: f64 = 0.28;
const TREMBLE_LENGTH: f64 = 17.0;
/// Distance of the points of a drawn line.
const STEP: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    origin: Point,
    seed: u32,
    size: f64,
}

/// A number for a name that never changes (FNV-1a).
pub(crate) fn seed_of(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// −1 … 1, always the same for the same place.
fn dice(x: i32, y: i32, seed: u32) -> f64 {
    let mut h = (x as u32)
        .wrapping_mul(0x8da6_b343)
        .wrapping_add((y as u32).wrapping_mul(0xd816_3841))
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    f64::from(h % 20_001) / 10_000.0 - 1.0
}

fn soft(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A soft landscape of −1 … 1 with hills one unit apart.
pub(crate) fn hills(x: f64, y: f64, seed: u32) -> f64 {
    let (x0, y0) = (x.floor(), y.floor());
    let (u, v) = (soft(x - x0), soft(y - y0));
    let (i, j) = (x0 as i32, y0 as i32);
    let row = |j: i32| dice(i, j, seed) * (1.0 - u) + dice(i.wrapping_add(1), j, seed) * u;
    row(j) * (1.0 - v) + row(j.wrapping_add(1)) * v
}

impl Hand {
    /// The hand of a chart; `None` when it is printed or has the rough look of a sketch.
    pub fn of_chart(axes: &Axes) -> Option<Self> {
        let geo = axes.geo();
        if geo.spec.print || geo.spec.sketch.is_some() {
            return None;
        }
        Some(Self::new(
            axes.page(axes.origin()),
            &geo.id,
            crate::diagram::eff_size(geo),
        ))
    }

    pub(crate) fn new(origin: Point, id: &str, lettering: f64) -> Self {
        Self {
            origin,
            seed: seed_of(id) % 10_000,
            size: (lettering / 10.0).clamp(0.35, 1.3),
        }
    }

    /// The hand a curve or area is drawn with.
    pub fn of(shape: &Shape) -> Option<Self> {
        let v = shape.extra.get(KEY)?.as_array()?;
        let [dx, dy, seed, size] = [0, 1, 2, 3].map(|i| v.get(i).and_then(Value::as_f64));
        let [x, y, ..] = shape.p[..] else { return None };
        let (dx, dy, size) = (dx?, dy?, size?);
        (dx.is_finite() && dy.is_finite() && (0.0..=4.0).contains(&size)).then_some(Self {
            origin: [x + dx, y + dy],
            seed: seed? as u32,
            size,
        })
    }

    /// Lets the chart's hand draw `shape`, or prints it with a printed chart.
    pub fn store(shape: &mut Shape, axes: &Axes) {
        let hand = Self::of_chart(axes).zip(shape.p.first_chunk::<2>().copied());
        let Some((hand, [x, y])) = hand else {
            shape.extra.remove(KEY);
            return;
        };
        let r = |v: f64| (v * 100.0).round() / 100.0;
        let value = json!([
            r(hand.origin[0] - x),
            r(hand.origin[1] - y),
            hand.seed,
            r(hand.size)
        ]);
        // Leave an unchanged key alone: rounding must not count as a change.
        let same = Self::of(shape).is_some_and(|old| {
            old.seed == hand.seed
                && (old.size - hand.size).abs() < 0.02
                && (old.origin[0] - hand.origin[0]).abs() < 0.02
                && (old.origin[1] - hand.origin[1]).abs() < 0.02
        });
        if !same {
            shape.extra.insert(KEY.into(), value);
        }
    }

    /// Where the hand puts a point.
    pub fn place(&self, [x, y]: Point) -> Point {
        let (u, v) = (x - self.origin[0], y - self.origin[1]);
        let at = |salt: u32| {
            SWING * hills(u / LONG + 0.37, v / LONG + 0.61, self.seed ^ salt)
                + WAVE
                    * hills(
                        u / SHORT + 0.13,
                        v / SHORT + 0.71,
                        self.seed ^ salt ^ 0x5a5a,
                    )
        };
        [x + self.size * at(0x11), y + self.size * at(0x2200)]
    }

    /// A line as the hand draws it. Corners stay corners; `salt` tells apart the lines of a chart.
    pub fn line(&self, path: &[Point], salt: u32) -> Vec<Point> {
        let seed = self.seed ^ salt.wrapping_mul(0x9e37_79b9) ^ 0x7070;
        let mut out = Vec::with_capacity(path.len() * 2);
        let mut along = 0.0;
        let mut put = |p: Point, along: f64| {
            let t = along / TREMBLE_LENGTH;
            let [x, y] = self.place(p);
            let k = TREMBLE * self.size;
            out.push([x + k * hills(t, 0.5, seed), y + k * hills(t, 7.5, seed)]);
        };
        for (i, w) in path.windows(2).enumerate() {
            let [a, b] = [w[0], w[1]];
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            if i == 0 {
                put(a, 0.0);
            }
            // A curve far outside its chart must not fill the memory.
            let steps = ((length / STEP).ceil() as usize).clamp(1, 2000);
            for k in 1..=steps {
                let t = k as f64 / steps as f64;
                put(
                    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                    along + length * t,
                );
            }
            along += length;
        }
        if let ([p], true) = (path, out.is_empty()) {
            out.push(self.place(*p));
        }
        out
    }

    /// The outline of an area under a curve as drawn: it swings with the curve, without the tremble.
    pub fn ring(&self, ring: &[Point]) -> Vec<Point> {
        let mut out = Vec::with_capacity(ring.len());
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            let steps = ((length / (STEP * 3.0)).ceil() as usize).clamp(1, 200);
            for k in 0..steps {
                let t = k as f64 / steps as f64;
                out.push(self.place([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]));
            }
        }
        out
    }

    /// The drawn lines of a curve.
    pub fn lines(&self, clean: &[Vec<Point>]) -> Vec<Vec<Point>> {
        clean
            .iter()
            .enumerate()
            .map(|(i, path)| self.line(path, i as u32))
            .collect()
    }
}

/// Pen strokes `x, y, pressure` for a drawn line: cut at its corners (the renderers round a stroke), pressed a little
/// harder here and lighter there.
pub fn pressed(line: &[Point], seed: u32) -> Vec<Vec<f64>> {
    let flat: Vec<f64> = line.iter().flatten().copied().collect();
    let mut along = 0.0;
    crate::hand_letters::pieces_from(&flat, 0.3)
        .into_iter()
        .map(|piece| {
            let mut last = piece[0];
            piece
                .iter()
                .flat_map(|&[x, y]| {
                    along += (x - last[0]).hypot(y - last[1]);
                    last = [x, y];
                    let p = 0.5 + 0.42 * hills(along / 26.0, 3.5, seed);
                    [x, y, (p * 1e3).round() / 1e3]
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;
    use crate::model::Diagram;
    use crate::signal::{Form, Signal};

    fn chart(x: f64, edit: impl FnOnce(&mut Spec)) -> Diagram {
        let mut spec = Spec::signal();
        edit(&mut spec);
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        Diagram {
            id: "c".into(),
            x,
            y: 60.0,
            w: 380.0,
            h: 180.0,
            rot: None,
            s,
            extra: Default::default(),
        }
    }

    fn drawn(d: &Diagram) -> (Shape, Vec<Vec<Point>>) {
        let axes = Axes::of(d).unwrap();
        let sig = Signal::new(Form::Rect, 0.0, 1.0);
        let shape = sig.shape(&axes, "s".into(), "BALLPOINT", -1, 2.0);
        let clean = crate::geom::base_paths(&shape);
        let lines = crate::sketch::drawn_paths(&shape, clean);
        (shape, lines)
    }

    #[test]
    fn a_curve_swings_with_its_axes_and_stays_close() {
        let d = chart(40.0, |_| {});
        let axes = Axes::of(&d).unwrap();
        let hand = Hand::of_chart(&axes).unwrap();
        let (shape, lines) = drawn(&d);
        // The curve finds the hand of its chart from its own key.
        let own = Hand::of(&shape).unwrap();
        for v in [[0.0, 0.0], [3.0, 1.0], [-1.0, 0.0]] {
            let p = axes.page(v);
            let (a, b) = (hand.place(p), own.place(p));
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.05, "{a:?} {b:?}");
        }
        let mut most = 0.0_f64;
        for p in lines.iter().flatten() {
            let off = crate::signal::distance(&shape, *p);
            assert!(off < 2.6, "{off}");
            most = most.max(off);
        }
        assert!(most > 0.3, "still drawn with a ruler: {most}");
    }

    #[test]
    fn moving_a_chart_does_not_change_its_lines() {
        let (_, here) = drawn(&chart(40.0, |_| {}));
        let (_, there) = drawn(&chart(90.0, |_| {}));
        for (a, b) in here.iter().flatten().zip(there.iter().flatten()) {
            assert!((a[0] + 50.0 - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05);
        }
    }

    #[test]
    fn a_printed_chart_has_clean_curves() {
        let (shape, lines) = drawn(&chart(40.0, |s| s.print = true));
        assert!(Hand::of(&shape).is_none());
        assert_eq!(lines, crate::geom::base_paths(&shape));
    }

    #[test]
    fn a_stroke_is_cut_at_its_corners_only() {
        let line = [[0.0, 0.0], [50.0, 1.0], [50.0, 60.0], [90.0, 61.0]];
        let strokes = pressed(&line, 3);
        assert_eq!(strokes.len(), 3);
        for w in strokes.windows(2) {
            let end = &w[0][w[0].len() - 3..];
            assert_eq!(end[..2], w[1][..2]);
        }
        assert!(strokes.iter().flatten().all(|v| v.is_finite()));
    }
}
