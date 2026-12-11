//! Scribble-to-erase gesture detection (GitHub #2(3)): a rapid back-and-forth zigzag over existing
//! ink or shapes erases the covered elements instead of leaving the scribble on the page.
//!
//! Pure core logic, runs once on pen lift-off (never per frame) and filters candidates by bounding
//! box first so its cost stays well below 0.1 ms even on large pages.

use crate::eraser::EraseFilter;
use crate::geom::{self, Bounds};
use crate::model::Element;
use crate::selection;

/// Minimum segment step (page points) when extracting heading directions so micro-jitter never
/// looks like a reversal.
const STEP_MIN: f64 = 4.0;
/// Default minimum sharp direction reversals (dot < -0.35, i.e. turn > ~110°) for a scratch-out gesture.
/// Letters such as `z` (2) or `m`/`w` (2–3 soft turns) stay below this default threshold.
pub const DEFAULT_TURNS: u8 = 4;
/// Minimum bounding box span (page points) so tiny dots/ticks are ignored.
const MIN_EXTENT: f64 = 12.0;

/// Clamps the user-configured scribble reversal threshold to the supported range (`2..=5`).
fn clamp_turns(turns: u8) -> u8 {
    turns.clamp(2, 5)
}

/// How far one pass may move on from the previous one, as a share of the pass length. Cursive writing also goes back
/// and forth, but every stroke of an "m", "u" or "e" moves on by a third of its height or more; a scratch-out goes
/// over the same place again and again.
const ADVANCE_MAX: f64 = 0.29;
/// Up to here, and as long as it stays in one place (`TIGHT_SPREAD` pass lengths), a scribble is so tight that it may
/// also erase something it only covers in part (a piece of a long line).
const ADVANCE_TIGHT: f64 = 0.145;
const TIGHT_SPREAD: f64 = 1.3;
/// Circling instead of going back and forth: only in one place. Rows of loops ("eee", "lll") are letters.
const ADVANCE_LOOPS: f64 = 0.05;
/// Shorter passes (page points) are handwriting of normal size.
const PASS_MIN: f64 = 9.0;
/// Share of an element that a scribble has to cover to erase it.
const COVER_MIN: f64 = 0.5;
/// The ends of a pass do not count: handwriting touches the line it stands on with the ends of its strokes.
const PASS_END: f64 = 0.14;

/// Returns `true` if `points` (`[x, y, p, ...]`) has the tight back-and-forth zigzag geometry of a
/// scratch-out gesture at the default threshold ([`DEFAULT_TURNS`]).
pub fn is_scribble(points: &[f64]) -> bool {
    is_scribble_with(points, DEFAULT_TURNS)
}

/// Returns `true` if `points` (`[x, y, p, ...]`) has the back-and-forth zigzag geometry of a
/// scratch-out gesture with at least `min_turns` sharp direction reversals (`2..=5`).
pub fn is_scribble_with(points: &[f64], min_turns: u8) -> bool {
    Scribble::read(points, min_turns).is_some()
}

/// A recognized scratch-out: its passes from reversal to reversal.
struct Scribble {
    passes: Vec<[[f64; 2]; 2]>,
    /// Typical distance between neighbouring passes (page points).
    spacing: f64,
    /// Typical length of a pass.
    length: f64,
    /// Tight and in one place, see [`ADVANCE_TIGHT`].
    tight: bool,
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

impl Scribble {
    fn read(points: &[f64], min_turns: u8) -> Option<Self> {
        let min_reversals = clamp_turns(min_turns) as usize;
        // Lower turn counts also allow slightly looser density so a quick 2–3 pass scratch-out triggers reliably.
        let min_density_ratio = 1.65 + (min_reversals - 2) as f64 * 0.375;
        if points.len() < 3 * (min_reversals + 2) {
            return None;
        }
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut total_len = 0.0f64;
        let mut prev_raw: Option<[f64; 2]> = None;
        // Steps of at least STEP_MIN: end point and direction.
        let mut steps: Vec<([f64; 2], [f64; 2])> = Vec::new();
        let mut anchor: Option<[f64; 2]> = None;
        for chunk in points.as_chunks::<3>().0 {
            let at = [chunk[0], chunk[1]];
            if !at[0].is_finite() || !at[1].is_finite() {
                continue;
            }
            for axis in 0..2 {
                min[axis] = min[axis].min(at[axis]);
                max[axis] = max[axis].max(at[axis]);
            }
            if let Some(prev) = prev_raw {
                total_len += (at[0] - prev[0]).hypot(at[1] - prev[1]);
            }
            prev_raw = Some(at);
            let Some(from) = anchor else {
                anchor = Some(at);
                continue;
            };
            let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
            let len = dx.hypot(dy);
            if len >= STEP_MIN {
                steps.push((from, [dx / len, dy / len]));
                anchor = Some(at);
            }
        }
        if steps.len() < min_reversals + 1 {
            return None;
        }
        let (w, h) = (max[0] - min[0], max[1] - min[1]);
        let diag = w.hypot(h);
        if w.max(h) < MIN_EXTENT || total_len < diag * min_density_ratio {
            return None;
        }

        // Sharp back-and-forth reversals, compared with the direction of the last confirmed pass.
        let mut passes = Vec::new();
        let mut start = steps[0].0;
        let mut leg = steps[0].1;
        // The step points lie up to STEP_MIN before the real turn; the furthest one along the pass is closest to it.
        let mut far = start;
        // Signed and absolute turning: loops turn one way all the time, a zigzag left and right in turn.
        let (mut turned, mut turning) = (0.0f64, 0.0f64);
        let mut last = steps[0].1;
        for &(at, d) in &steps[1..] {
            let angle = (last[0] * d[1] - last[1] * d[0]).atan2(last[0] * d[0] + last[1] * d[1]);
            turned += angle;
            turning += angle.abs();
            last = d;
            let dot = leg[0] * d[0] + leg[1] * d[1];
            if (at[0] - far[0]) * leg[0] + (at[1] - far[1]) * leg[1] > 0.0 {
                far = at;
            }
            if dot < -0.35 {
                passes.push([start, far]);
                (start, far) = (far, at);
                leg = d;
            } else if dot > 0.5 {
                // Smoothly follow slight curvature along the same pass.
                let n = (leg[0] + d[0]).hypot(leg[1] + d[1]);
                if n > 1e-6 {
                    leg = [(leg[0] + d[0]) / n, (leg[1] + d[1]) / n];
                }
            }
        }
        let reversals = passes.len();
        if reversals < min_reversals {
            return None;
        }
        passes.push([start, prev_raw?]);

        // Main direction of the passes (doubled angles: forth and back are the same direction).
        let (mut c, mut s) = (0.0f64, 0.0f64);
        for [a, b] in &passes {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy).max(1e-9);
            c += (dx * dx - dy * dy) / len;
            s += 2.0 * dx * dy / len;
        }
        let (sin, cos) = (s.atan2(c) / 2.0).sin_cos();
        let across = |p: [f64; 2]| p[1] * cos - p[0] * sin;
        let middle = |pass: &[[f64; 2]; 2]| (across(pass[0]) + across(pass[1])) / 2.0;
        let length = median(
            passes
                .iter()
                .map(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1]))
                .collect(),
        );
        // Progress over the whole gesture, not from pass to pass: retraced strokes of an "m" lie on each other, the
        // letter still moves on.
        let spread = {
            let all = || passes.iter().map(&middle);
            all().fold(f64::MIN, f64::max) - all().fold(f64::MAX, f64::min)
        };
        let spacing = spread / reversals as f64;
        let advance = spacing / length.max(1e-9);
        let loops = turning > 0.0 && turned.abs() / turning > 0.6;
        let limit = if loops { ADVANCE_LOOPS } else { ADVANCE_MAX };
        (length >= PASS_MIN && advance <= limit).then_some(Self {
            passes,
            spacing,
            length,
            tight: advance <= ADVANCE_TIGHT && spread <= length * TIGHT_SPREAD,
        })
    }

    /// Passes that go across `p`, not just end near it.
    fn over<'a>(&'a self, p: [f64; 2], reach: f64) -> impl Iterator<Item = usize> + 'a {
        self.passes
            .iter()
            .enumerate()
            .filter(move |(_, [a, b])| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = dx * dx + dy * dy;
                if len2 < 1e-9 {
                    return false;
                }
                let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2;
                (PASS_END..=1.0 - PASS_END).contains(&t)
                    && ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len2.sqrt() <= reach
            })
            .map(|(i, _)| i)
    }

    /// Whether the scribble was meant for something with these sample points.
    fn erases(&self, samples: &[[f64; 2]], min_turns: u8) -> bool {
        if samples.is_empty() {
            return false;
        }
        let reach = (self.length * 0.25).min(6.0).max(self.spacing * 0.75);
        let mut touched = std::collections::BTreeSet::new();
        let mut covered = 0usize;
        for &p in samples {
            let before = covered;
            for pass in self.over(p, reach) {
                touched.insert(pass);
                covered = before + 1;
            }
        }
        touched.len() >= 2
            && (covered as f64 >= samples.len() as f64 * COVER_MIN
                || (self.tight && touched.len() >= usize::from(clamp_turns(min_turns))))
    }
}

/// At most this many sample points per element.
const SAMPLES: usize = 48;

/// Points at equal distances along a polyline, so a long straight stroke with few points counts like a short one.
fn samples(points: &[f64]) -> Vec<[f64; 2]> {
    let line: Vec<[f64; 2]> = points
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| [p[0], p[1]])
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    let length: f64 = line
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let step = (length / (SAMPLES - 1) as f64).max(2.0);
    let mut out: Vec<[f64; 2]> = line.first().copied().into_iter().collect();
    let mut rest = step;
    for w in line.windows(2) {
        let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let mut at = rest;
        while at <= len && out.len() < SAMPLES + 1 {
            let t = at / len.max(1e-9);
            out.push([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ]);
            at += step;
        }
        rest = at - len;
    }
    out
}

/// Finds indices of existing elements in `elements` that a scratch-out stroke `points` should erase
/// at the default threshold ([`DEFAULT_TURNS`]).
pub fn targets(points: &[f64], elements: &[Element], filter: EraseFilter) -> Vec<usize> {
    targets_with(points, elements, filter, DEFAULT_TURNS)
}

/// Finds indices of existing elements in `elements` that a scratch-out stroke `points` should erase
/// using the user-configured `min_turns` threshold (`2..=5`).
/// Returns an empty vector if `points` is not a scribble or does not go over any erasable element
/// (so scribbling on empty paper and writing next to other ink stay normal ink).
pub fn targets_with(
    points: &[f64],
    elements: &[Element],
    filter: EraseFilter,
    min_turns: u8,
) -> Vec<usize> {
    if elements.is_empty() {
        return Vec::new();
    }
    let Some(scribble) = Scribble::read(points, min_turns) else {
        return Vec::new();
    };
    let margin = 4.0;
    let mut reach = Bounds {
        l: f64::INFINITY,
        t: f64::INFINITY,
        r: f64::NEG_INFINITY,
        b: f64::NEG_INFINITY,
    };
    for c in points.as_chunks::<3>().0 {
        if c[0].is_finite() && c[1].is_finite() {
            reach.l = reach.l.min(c[0] - margin);
            reach.r = reach.r.max(c[0] + margin);
            reach.t = reach.t.min(c[1] - margin);
            reach.b = reach.b.max(c[1] + margin);
        }
    }
    let mut hit = Vec::new();
    for (idx, el) in elements.iter().enumerate() {
        // Never erase images, PDFs, comments, locked elements, or elements filtered out by eraser settings.
        let allowed = match el {
            Element::Stroke(s) => filter.allows_pen(&s.pen),
            Element::Shape(s) => filter.allows_pen(&s.pen),
            Element::Text(_) => filter.text,
            _ => false,
        };
        if !allowed || el.locked() {
            continue;
        }
        let Some(eb) = selection::bounds(el) else {
            continue;
        };
        if !reach.intersects(&eb) {
            continue;
        }
        let points = match el {
            // The middle line of each text row stands for the words on it.
            Element::Text(t) => {
                let rows = t.text.lines().count().max(1);
                let height = (eb.b - eb.t) / rows as f64;
                (0..rows)
                    .flat_map(|row| {
                        let y = eb.t + height * (row as f64 + 0.5);
                        samples(&[eb.l, y, 0.5, eb.r, y, 0.5])
                    })
                    .collect()
            }
            Element::Stroke(s) => samples(&s.p),
            Element::Shape(s) if geom::stored_head(s).is_some() => samples(&geom::shape_outline(s)),
            Element::Shape(s) => samples(&geom::shape_points(&s.k, &s.p, s.w)),
            _ => continue,
        };
        if scribble.erases(&points, min_turns) {
            hit.push(idx);
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Shape, Stroke};

    fn zigzag(x0: f64, y0: f64, width: f64, height: f64, passes: usize) -> Vec<f64> {
        let mut pts = Vec::new();
        for p in 0..passes {
            let y_a = y0 + height * (p as f64 / passes as f64);
            let y_b = y0 + height * ((p + 1) as f64 / passes as f64);
            let (xa, xb) = if p % 2 == 0 {
                (x0, x0 + width)
            } else {
                (x0 + width, x0)
            };
            for s in 0..8 {
                let t = s as f64 / 8.0;
                pts.extend([xa + (xb - xa) * t, y_a + (y_b - y_a) * t, 0.5]);
            }
        }
        pts
    }

    fn stroke_el(id: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> Element {
        Element::Stroke(Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16_777_216,
            w: 2.0,
            p: vec![
                x0,
                y0,
                0.5,
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                0.5,
                x1,
                y1,
                0.5,
            ],
            d: None,
            extra: Default::default(),
        })
    }

    #[test]
    fn zigzag_over_ink_is_recognized_and_erases_only_covered_elements() {
        let scribble = zigzag(100.0, 100.0, 60.0, 20.0, 6);
        assert!(is_scribble(&scribble));
        let elements = vec![
            stroke_el("hit", 105.0, 110.0, 155.0, 110.0),
            stroke_el("far", 400.0, 400.0, 460.0, 400.0),
        ];
        assert_eq!(
            targets(&scribble, &elements, EraseFilter::default()),
            vec![0]
        );
    }

    #[test]
    fn normal_handwriting_and_empty_paper_never_erase() {
        // Straight line and letter "Z" (only 2 reversals) are never scribbles.
        let line: Vec<f64> = (0..20).flat_map(|i| [i as f64 * 5.0, 50.0, 0.5]).collect();
        assert!(!is_scribble(&line));
        let z = zigzag(10.0, 10.0, 30.0, 30.0, 3);
        assert!(!is_scribble(&z));
        // Scribble on empty paper produces no targets.
        let scribble = zigzag(100.0, 100.0, 60.0, 20.0, 6);
        assert!(targets(&scribble, &[], EraseFilter::default()).is_empty());
    }

    /// One connected cursive word. Letters as control points (x-height 1, y upwards), rounded like a real pen.
    fn cursive(
        word: &str,
        x0: f64,
        baseline: f64,
        height: f64,
        slant: f64,
        tight: f64,
    ) -> Vec<f64> {
        let glyph = |c: char| -> (f64, &[(f64, f64)]) {
            match c {
                'm' => (
                    1.25,
                    &[
                        (0.0, 0.0),
                        (0.1, 0.8),
                        (0.14, 0.0),
                        (0.2, 0.7),
                        (0.38, 1.0),
                        (0.5, 0.8),
                        (0.5, 0.0),
                        (0.56, 0.7),
                        (0.74, 1.0),
                        (0.88, 0.8),
                        (0.88, 0.1),
                        (1.0, 0.0),
                    ],
                ),
                'n' => (
                    0.9,
                    &[
                        (0.0, 0.0),
                        (0.1, 0.8),
                        (0.14, 0.0),
                        (0.2, 0.7),
                        (0.38, 1.0),
                        (0.5, 0.8),
                        (0.52, 0.1),
                        (0.65, 0.0),
                    ],
                ),
                'u' => (
                    0.95,
                    &[
                        (0.0, 0.0),
                        (0.18, 1.0),
                        (0.2, 0.3),
                        (0.34, 0.0),
                        (0.52, 0.3),
                        (0.58, 1.0),
                        (0.6, 0.2),
                        (0.75, 0.0),
                    ],
                ),
                'i' => (0.5, &[(0.0, 0.0), (0.18, 1.0), (0.2, 0.2), (0.33, 0.0)]),
                'w' => (
                    1.1,
                    &[
                        (0.0, 0.0),
                        (0.12, 1.0),
                        (0.18, 0.2),
                        (0.3, 0.0),
                        (0.46, 1.0),
                        (0.5, 0.2),
                        (0.64, 0.0),
                        (0.8, 0.9),
                        (0.95, 0.8),
                    ],
                ),
                'e' => (
                    0.6,
                    &[
                        (0.0, 0.2),
                        (0.28, 0.6),
                        (0.3, 0.95),
                        (0.17, 1.0),
                        (0.07, 0.6),
                        (0.12, 0.1),
                        (0.3, 0.0),
                        (0.42, 0.15),
                    ],
                ),
                'l' => (
                    0.6,
                    &[
                        (0.0, 0.0),
                        (0.26, 1.3),
                        (0.32, 2.2),
                        (0.2, 2.3),
                        (0.12, 1.2),
                        (0.14, 0.2),
                        (0.33, 0.0),
                    ],
                ),
                'a' => (
                    0.9,
                    &[
                        (0.5, 0.85),
                        (0.25, 1.0),
                        (0.05, 0.5),
                        (0.2, 0.0),
                        (0.45, 0.4),
                        (0.52, 1.0),
                        (0.55, 0.2),
                        (0.7, 0.0),
                    ],
                ),
                _ => unreachable!("no glyph for {c}"),
            }
        };
        let mut control = Vec::new();
        let mut x = 0.0;
        for c in word.chars() {
            let (advance, points) = glyph(c);
            control.extend(points.iter().map(|&(a, b)| (x + a, b)));
            x += advance;
        }
        // Catmull-Rom through the control points.
        let mut out = Vec::new();
        for i in 0..control.len() - 1 {
            let p =
                |k: isize| control[(i as isize + k).clamp(0, control.len() as isize - 1) as usize];
            let (a, b, c, d) = (p(-1), p(0), p(1), p(2));
            for s in 0..8 {
                let t = s as f64 / 8.0;
                let f = |a: f64, b: f64, c: f64, d: f64| {
                    0.5 * (2.0 * b
                        + (c - a) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                        + (3.0 * b - a - 3.0 * c + d) * t * t * t)
                };
                let (gx, gy) = (f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1));
                out.extend([
                    x0 + (gx * tight + gy * slant) * height,
                    baseline - gy * height,
                    0.5,
                ]);
            }
        }
        out
    }

    /// GitHub issue 2: "Scribble to erase … recognizes cursive writing": a word must never erase what it stands on or next to.
    #[test]
    fn cursive_words_never_erase_the_ink_around_them() {
        let mut wrong = Vec::new();
        let (mut tried, mut through) = (0, 0);
        for word in [
            "minimum", "wellen", "mmmm", "eeee", "llll", "nennen", "wimmeln", "illumine", "alle",
            "uuuu", "m", "mm", "nun", "u", "wem", "ei", "il",
        ] {
            for height in [7.0, 10.0, 14.0, 22.0, 40.0] {
                for slant in [0.0, 0.25, 0.5] {
                    for tight in [0.75, 1.0, 1.3] {
                        let ink = cursive(word, 100.0, 200.0, height, slant, tight);
                        let end = ink[ink.len() - 3];
                        let around = [
                            // Lines through the word and under it, as long as a ruled line; an underline of its length.
                            stroke_el("ruled", 20.0, 200.0, 560.0, 200.0),
                            stroke_el(
                                "strike",
                                20.0,
                                200.0 - height / 2.0,
                                560.0,
                                200.0 - height / 2.0,
                            ),
                            stroke_el("underline", 98.0, 201.0, end, 201.0),
                            // Table border through the word, the dot of an i, the word before.
                            stroke_el("border", 130.0, 60.0, 130.0, 400.0),
                        ];
                        for turns in [3, 4, 5] {
                            tried += 1;
                            let hit = targets_with(&ink, &around, EraseFilter::default(), turns);
                            // A single narrow letter with a line right through its middle looks like crossing the
                            // line out; that may happen now and then ("keep handwriting" brings it back).
                            if !hit.is_empty() && hit.iter().all(|i| [1, 3].contains(i)) {
                                through += 1;
                            } else if !hit.is_empty() {
                                wrong.push((word, height, slant, tight, turns, hit));
                            }
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} of {tried}: {wrong:?}", wrong.len());
        assert!(through * 25 <= tried, "{through} of {tried}");
    }

    /// The other side: quick scratch-outs in every direction still work, flat over a word or upright across it.
    #[test]
    fn scratching_out_works_in_every_direction() {
        let word: Vec<Element> = ["alle", "wellen"]
            .iter()
            .enumerate()
            .map(|(i, word)| {
                Element::Stroke(Stroke {
                    id: format!("w{i}"),
                    pen: "FOUNTAIN".into(),
                    c: -1,
                    w: 1.0,
                    p: cursive(word, 100.0 + 50.0 * i as f64, 200.0, 11.0, 0.2, 1.0),
                    d: None,
                    extra: Default::default(),
                })
            })
            .collect();
        // Upright zigzag over both words (30 pt high, 4 to 8 pt further per pass), rounded turns.
        for further in [4.0, 6.0, 8.0] {
            let mut upright = Vec::new();
            let passes = (130.0 / further) as usize;
            for i in 0..passes * 12 {
                let t = i as f64 / 12.0;
                upright.extend([
                    96.0 + t * further,
                    195.0 + 15.0 * (t * std::f64::consts::PI).cos(),
                    0.5,
                ]);
            }
            assert_eq!(
                targets(&upright, &word, EraseFilter::default()),
                vec![0, 1],
                "upright, {further} per pass"
            );
        }
        // Flat and diagonal passes over the first word only.
        for (dx, dy) in [(48.0, 0.0), (40.0, 14.0), (40.0, -14.0)] {
            let mut flat = Vec::new();
            for i in 0..6 * 12 {
                let t = i as f64 / 12.0;
                let swing = (t * std::f64::consts::PI).cos();
                flat.extend([
                    118.0 + dx / 2.0 * swing,
                    188.0 + t * 3.0 + dy / 2.0 * swing,
                    0.5,
                ]);
            }
            assert_eq!(
                targets(&flat, &word, EraseFilter::default()),
                vec![0],
                "flat, {dx} {dy}"
            );
        }
        // A small tight scribble on a long line removes the line.
        let line = [stroke_el("long", 20.0, 200.0, 560.0, 200.0)];
        let mut small = Vec::new();
        for i in 0..8 * 12 {
            let t = i as f64 / 12.0;
            small.extend([
                200.0 + t * 3.0,
                200.0 + 12.0 * (t * std::f64::consts::PI).cos(),
                0.5,
            ]);
        }
        assert_eq!(targets(&small, &line, EraseFilter::default()), vec![0]);
    }

    #[test]
    fn locked_elements_and_filtered_text_are_protected() {
        let scribble = zigzag(100.0, 100.0, 60.0, 20.0, 6);
        let locked = Element::Shape(Shape {
            id: "sh".into(),
            k: "LINE".into(),
            pen: "BALLPOINT".into(),
            c: -1,
            w: 2.0,
            p: vec![100.0, 110.0, 160.0, 110.0],
            d: None,
            f: None,
            extra: [("lk".into(), serde_json::Value::Bool(true))]
                .into_iter()
                .collect(),
        });
        assert!(targets(&scribble, &[locked], EraseFilter::default()).is_empty());
    }

    #[test]
    fn configurable_turn_threshold_allows_earlier_or_stricter_triggering() {
        // 3 passes => 2 sharp reversals: triggers at turns=2 ("Sehr früh"), not at default turns=4.
        let quick = zigzag(100.0, 100.0, 60.0, 14.0, 3);
        assert!(is_scribble_with(&quick, 2));
        assert!(!is_scribble_with(&quick, 4));
        // 4 passes => 3 sharp reversals: triggers at turns=3 ("Früh"), not at turns=4.
        let medium = zigzag(100.0, 100.0, 60.0, 16.0, 4);
        assert!(is_scribble_with(&medium, 3));
        assert!(!is_scribble_with(&medium, 4));
        // 5 passes => 4 sharp reversals: triggers at default turns=4, not at strict turns=5.
        let normal = zigzag(100.0, 100.0, 60.0, 18.0, 5);
        assert!(is_scribble_with(&normal, 4));
        assert!(!is_scribble_with(&normal, 5));
        let elements = vec![stroke_el("hit", 105.0, 108.0, 155.0, 108.0)];
        assert_eq!(
            targets_with(&quick, &elements, EraseFilter::default(), 2),
            vec![0]
        );
        assert!(targets_with(&quick, &elements, EraseFilter::default(), 4).is_empty());
    }

    #[test]
    fn scribble_sensitivity_defaults_and_round_trips() {
        use crate::settings::Settings;

        let existing: Settings = serde_json::from_str(r#"{"scribbleErase":true}"#).unwrap();
        assert_eq!(existing.scribble_erase_turns, DEFAULT_TURNS);

        let early: Settings = serde_json::from_str(r#"{"scribbleEraseTurns":2}"#).unwrap();
        let saved = serde_json::to_string(&early).unwrap();
        let reopened: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(reopened.scribble_erase_turns, 2);
    }

    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_scribble_erase() {
        use crate::archive::KritzelFile;
        use serde_json::{from_value, json};
        use std::{fs, path::Path};

        let meta = from_value(json!({
            "id": "beispiel-kritzeln",
            "title": "Beispiel: Durch Kritzeln radieren",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut book = KritzelFile::new(meta);
        let page = book.pages.get_mut("p1").unwrap();
        page.elements.extend([
            from_value(json!({
                "t": "x", "id": "title", "text": "Durch Kritzeln radieren",
                "x": 44, "y": 36, "size": 24, "c": -14540254
            }))
            .unwrap(),
            from_value(json!({
                "t": "x", "id": "instructions",
                "text": "In den Einstellungen unter Schreiben und Radieren: „Kritzeln zum Radieren“ einschalten.\nMit „Sehr früh“ zweimal die Richtung wechseln und den Stift anheben.\nZum Vergleichen „Normal“ wählen und die zweite Linie durchkritzeln.",
                "x": 44, "y": 84, "size": 12, "c": -14540254
            }))
            .unwrap(),
            stroke_el("early", 65.0, 208.0, 225.0, 208.0),
            stroke_el("normal", 65.0, 286.0, 225.0, 286.0),
        ]);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/kritzeln");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("Beispiel Durch Kritzeln radieren.kritzel"),
            book.write().unwrap(),
        )
        .unwrap();
    }
}
