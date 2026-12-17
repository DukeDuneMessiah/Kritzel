//! Template matching for single strokes (math signs, later maybe more): the shared core of "teach the app your
//! handwriting".
//!
//! A stroke is resampled to [`POINTS`] points and normalized (centered, uniformly scaled, writing direction kept). It is
//! compared with the stored examples of the user ($1/$P family). The result is a score from 0 to 1 instead of a yes/no,
//! so callers can combine it with context (is there writing under the stroke?) and with the geometric rules.
//!
//! * Positive examples teach a symbol; **negative examples** ("this was not a root") disqualify a label for strokes that
//!   look more like the negative than like any positive example.
//! * The matcher tolerates small rotations ([`ANGLES`]), but no mirroring and no reversed direction: a root written from
//!   the right is not a root.
//! * Cost: one comparison is `ANGLES.len() * POINTS` distance steps per stored example, a few microseconds. It runs once
//!   per lifted stroke and only for strokes the caller considers candidates, never per frame and never per page element.
//! * Storage: [`TemplateSet::to_json`] / [`TemplateSet::from_json`] (versioned, rounded to three decimals). The host
//!   decides where the text lives (settings, per device); nothing leaves the device.

use serde::{Deserialize, Serialize};

/// Number of resampled points per stroke.
pub const POINTS: usize = 32;
/// Examples kept per label and kind (positive / negative); the oldest ones are dropped first.
pub const MAX_PER_LABEL: usize = 10;
/// Mean distance (in units of the stroke's longer side) at which the score reaches 0.
pub const MAX_DISTANCE: f32 = 0.30;
/// Rotations tried when comparing, in degrees.
const ANGLES: [f32; 5] = [-12.0, -6.0, 0.0, 6.0, 12.0];
/// Strokes shorter than this (path length, page points) or with a smaller extent are never matched.
const MIN_PATH: f32 = 6.0;
const MIN_EXTENT: f32 = 4.0;
/// Default acceptance: minimum score and minimum lead over the best other label.
pub const DEFAULT_MIN_SCORE: f32 = 0.55;
pub const DEFAULT_MIN_MARGIN: f32 = 0.12;

/// A stroke ready for comparison.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pts: [[f32; 2]; POINTS],
}

impl Sample {
    /// From points `[x, y]`. `None` if the stroke is too short, too small or contains non-finite values.
    pub fn from_points(points: &[[f32; 2]]) -> Option<Sample> {
        if points.len() < 3
            || points
                .iter()
                .any(|p| !p[0].is_finite() || !p[1].is_finite())
        {
            return None;
        }
        let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut cum = Vec::with_capacity(points.len());
        let mut path = 0f32;
        for (i, p) in points.iter().enumerate() {
            l = l.min(p[0]);
            r = r.max(p[0]);
            t = t.min(p[1]);
            b = b.max(p[1]);
            if i > 0 {
                path += (p[0] - points[i - 1][0]).hypot(p[1] - points[i - 1][1]);
            }
            cum.push(path);
        }
        let side = (r - l).max(b - t);
        if path < MIN_PATH || side < MIN_EXTENT {
            return None;
        }
        // Resample evenly by path length.
        let mut out = [[0f32; 2]; POINTS];
        let mut seg = 1usize;
        for (k, o) in out.iter_mut().enumerate() {
            let target = path * k as f32 / (POINTS - 1) as f32;
            while seg < points.len() - 1 && cum[seg] < target {
                seg += 1;
            }
            let (c0, c1) = (cum[seg - 1], cum[seg]);
            let f = if c1 > c0 {
                ((target - c0) / (c1 - c0)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let (a, bp) = (points[seg - 1], points[seg]);
            *o = [a[0] + (bp[0] - a[0]) * f, a[1] + (bp[1] - a[1]) * f];
        }
        // Center on the bounding box, scale uniformly (keeps the aspect ratio, which tells a root from a tick).
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        for p in &mut out {
            *p = [(p[0] - cx) / side, (p[1] - cy) / side];
        }
        Some(Sample { pts: out })
    }

    /// From a flat list `x, y, pressure, x, y, pressure, …` (the stroke format of the notebook).
    pub fn from_xyp(p: &[f32]) -> Option<Sample> {
        let pts: Vec<[f32; 2]> = p.as_chunks::<3>().0.iter().map(|q| [q[0], q[1]]).collect();
        Sample::from_points(&pts)
    }

    /// Same as [`Sample::from_xyp`] for the `f64` points of the notebook model.
    pub fn from_xyp_f64(p: &[f64]) -> Option<Sample> {
        let pts: Vec<[f32; 2]> = p
            .as_chunks::<3>()
            .0
            .iter()
            .map(|q| [q[0] as f32, q[1] as f32])
            .collect();
        Sample::from_points(&pts)
    }

    /// Mean point distance to a stored example, the best over the small rotations.
    fn distance(&self, other: &[[f32; 2]; POINTS]) -> f32 {
        let mut best = f32::MAX;
        for deg in ANGLES {
            let (s, c) = deg.to_radians().sin_cos();
            let mut sum = 0f32;
            for (a, b) in self.pts.iter().zip(other) {
                let x = a[0] * c - a[1] * s;
                let y = a[0] * s + a[1] * c;
                sum += (x - b[0]).hypot(y - b[1]);
            }
            best = best.min(sum / POINTS as f32);
        }
        best
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    #[serde(rename = "l")]
    label: String,
    /// Negative example: "this stroke is not `label`".
    #[serde(rename = "n", default, skip_serializing_if = "is_false")]
    negative: bool,
    /// `x0, y0, x1, y1, …` of the normalized sample.
    #[serde(rename = "p")]
    pts: Vec<f32>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Entry {
    fn array(&self) -> Option<[[f32; 2]; POINTS]> {
        if self.pts.len() != POINTS * 2 || self.pts.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let mut out = [[0f32; 2]; POINTS];
        for (o, c) in out.iter_mut().zip(self.pts.as_chunks::<2>().0) {
            *o = *c;
        }
        Some(out)
    }
}

/// Result of a comparison.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub label: String,
    /// 0 (not similar) to 1 (identical).
    pub score: f32,
    /// Lead over the best other label (equals `score` if there is no other label).
    pub margin: f32,
}

/// The learned examples of one user / device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TemplateSet {
    #[serde(rename = "v")]
    version: u32,
    entries: Vec<Entry>,
}

impl TemplateSet {
    const VERSION: u32 = 1;

    pub fn new() -> TemplateSet {
        TemplateSet {
            version: Self::VERSION,
            entries: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of examples (positive and negative) of a label.
    pub fn count(&self, label: &str) -> usize {
        self.entries.iter().filter(|e| e.label == label).count()
    }

    /// Positive examples of a label.
    pub fn positives(&self, label: &str) -> usize {
        self.entries
            .iter()
            .filter(|e| e.label == label && !e.negative)
            .count()
    }

    /// Counter-examples of a label ("this is not `label`").
    pub fn negatives(&self, label: &str) -> usize {
        self.entries
            .iter()
            .filter(|e| e.label == label && e.negative)
            .count()
    }

    /// All labels that have at least one positive example, in order of first appearance.
    pub fn labels(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for e in self.entries.iter().filter(|e| !e.negative) {
            if !out.contains(&e.label.as_str()) {
                out.push(&e.label);
            }
        }
        out
    }

    /// Teaches a stroke as an example of `label` (or, with `negative`, as "not `label`"). `false` if the stroke is
    /// unusable. Beyond [`MAX_PER_LABEL`] the oldest example of that label and kind goes.
    pub fn add(&mut self, label: &str, sample: &Sample, negative: bool) -> bool {
        if label.is_empty() {
            return false;
        }
        let pts: Vec<f32> = sample
            .pts
            .iter()
            .flatten()
            .map(|v| (v * 1000.0).round() / 1000.0)
            .collect();
        self.entries.push(Entry {
            label: label.to_string(),
            negative,
            pts,
        });
        let same = |e: &Entry| e.label == label && e.negative == negative;
        let total = self.entries.iter().filter(|e| same(e)).count();
        if total > MAX_PER_LABEL {
            if let Some(i) = self.entries.iter().position(same) {
                self.entries.remove(i);
            }
        }
        true
    }

    /// Removes all examples of a label ("forget this symbol").
    pub fn forget(&mut self, label: &str) {
        self.entries.retain(|e| e.label != label);
    }

    /// All labels with a score, best first. A label whose nearest negative example is closer than its nearest positive
    /// one is left out.
    pub fn rank(&self, sample: &Sample) -> Vec<Match> {
        let mut per: Vec<(&str, f32, f32)> = Vec::new(); // label, best positive, best negative
        for e in &self.entries {
            let Some(arr) = e.array() else { continue };
            let d = sample.distance(&arr);
            let slot = match per.iter().position(|p| p.0 == e.label) {
                Some(i) => i,
                None => {
                    per.push((&e.label, f32::MAX, f32::MAX));
                    per.len() - 1
                }
            };
            if e.negative {
                per[slot].2 = per[slot].2.min(d);
            } else {
                per[slot].1 = per[slot].1.min(d);
            }
        }
        let mut out: Vec<Match> = per
            .into_iter()
            .filter(|(_, pos, neg)| *pos < f32::MAX && neg >= pos)
            .map(|(label, pos, _)| Match {
                label: label.to_string(),
                score: (1.0 - pos / MAX_DISTANCE).clamp(0.0, 1.0),
                margin: 0.0,
            })
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        for i in 0..out.len() {
            let next = out.get(i + 1).map_or(0.0, |m| m.score);
            out[i].margin = out[i].score - next;
        }
        out
    }

    /// Did the user teach that strokes like this one are **not** `label`? True if the nearest negative example is
    /// clearly similar and closer than the nearest positive one. The geometric rules use this as a veto.
    pub fn rejects(&self, sample: &Sample, label: &str) -> bool {
        let (mut pos, mut neg) = (f32::MAX, f32::MAX);
        for e in self.entries.iter().filter(|e| e.label == label) {
            let Some(arr) = e.array() else { continue };
            let d = sample.distance(&arr);
            if e.negative {
                neg = neg.min(d);
            } else {
                pos = pos.min(d);
            }
        }
        neg < pos && neg < 0.5 * MAX_DISTANCE
    }

    /// The best label if it is similar enough and clearly ahead of every other label.
    pub fn classify(&self, sample: &Sample, min_score: f32, min_margin: f32) -> Option<Match> {
        let best = self.rank(sample).into_iter().next()?;
        (best.score >= min_score && best.margin >= min_margin).then_some(best)
    }

    /// [`TemplateSet::classify`] with the default limits.
    pub fn recognize(&self, sample: &Sample) -> Option<Match> {
        self.classify(sample, DEFAULT_MIN_SCORE, DEFAULT_MIN_MARGIN)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Reads a stored set. Damaged text gives an empty set; entries of the wrong size are dropped; unknown newer
    /// versions are read as far as they fit.
    pub fn from_json(text: &str) -> TemplateSet {
        let mut set: TemplateSet = serde_json::from_str(text).unwrap_or_default();
        set.version = Self::VERSION;
        set.entries
            .retain(|e| e.array().is_some() && !e.label.is_empty());
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rnd(u64);
    impl Rnd {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
        fn range(&mut self, a: f32, b: f32) -> f32 {
            a + (b - a) * self.next()
        }
    }

    const ROOT: &[[f32; 2]] = &[
        [0.0, 0.55],
        [0.12, 0.48],
        [0.3, 1.0],
        [0.62, 0.0],
        [1.6, 0.0],
    ];
    const TICK: &[[f32; 2]] = &[[0.0, 0.5], [0.3, 1.0], [1.0, 0.0]];
    const ZEE: &[[f32; 2]] = &[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
    const LINE: &[[f32; 2]] = &[[0.0, 0.0], [1.5, 0.1]];

    fn circle() -> Vec<[f32; 2]> {
        (0..=24)
            .map(|i| {
                let a = i as f32 / 24.0 * std::f32::consts::TAU;
                [0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()]
            })
            .collect()
    }

    /// A hand-drawn version of a polyline: corners moved, size, rotation, shear, jitter and point density vary.
    fn hand(shape: &[[f32; 2]], rnd: &mut Rnd, wild: f32) -> Sample {
        let size = rnd.range(20.0, 80.0);
        let rot = rnd.range(-8.0, 8.0) * wild;
        let shear = rnd.range(-0.12, 0.12) * wild;
        let (sx, sy) = (
            1.0 + rnd.range(-0.18, 0.18) * wild,
            1.0 + rnd.range(-0.18, 0.18) * wild,
        );
        let (s, c) = rot.to_radians().sin_cos();
        let corners: Vec<[f32; 2]> = shape
            .iter()
            .map(|p| {
                let (x, y) = (
                    p[0] + rnd.range(-0.05, 0.05) * wild,
                    p[1] + rnd.range(-0.05, 0.05) * wild,
                );
                let (x, y) = (x + shear * y, y);
                let (x, y) = (x * sx, y * sy);
                [(x * c - y * s) * size, (x * s + y * c) * size]
            })
            .collect();
        let mut pts = Vec::new();
        for w in corners.windows(2) {
            let n = (rnd.range(4.0, 14.0)) as usize;
            for k in 0..n {
                let f = k as f32 / n as f32;
                pts.push([
                    w[0][0] + (w[1][0] - w[0][0]) * f + rnd.range(-0.4, 0.4),
                    w[0][1] + (w[1][1] - w[0][1]) * f + rnd.range(-0.4, 0.4),
                ]);
            }
        }
        pts.push(*corners.last().unwrap());
        Sample::from_points(&pts).expect("usable stroke")
    }

    fn trained() -> TemplateSet {
        let mut rnd = Rnd(0x9e37_79b9_7f4a_7c15);
        let mut set = TemplateSet::new();
        for _ in 0..4 {
            assert!(set.add("root", &hand(ROOT, &mut rnd, 0.6), false));
            assert!(set.add("check", &hand(TICK, &mut rnd, 0.6), false));
        }
        set
    }

    fn rate(set: &TemplateSet, shape: &[[f32; 2]], label: Option<&str>, wild: f32) -> f32 {
        let mut rnd = Rnd(0x1234_5678_9abc_def1);
        let n = 300;
        let ok = (0..n)
            .filter(|_| {
                let m = set.recognize(&hand(shape, &mut rnd, wild));
                m.as_ref().map(|m| m.label.as_str()) == label
            })
            .count();
        ok as f32 / n as f32
    }

    #[test]
    fn distorted_roots_and_ticks_are_told_apart() {
        let set = trained();
        let root = rate(&set, ROOT, Some("root"), 1.0);
        let tick = rate(&set, TICK, Some("check"), 1.0);
        assert!(root >= 0.95, "roots recognized: {root}");
        assert!(tick >= 0.95, "ticks recognized: {tick}");
    }

    #[test]
    fn very_sloppy_roots_are_mostly_still_found_without_taking_ticks_for_roots() {
        let set = trained();
        let root = rate(&set, ROOT, Some("root"), 2.0);
        let wrong = rate(&set, TICK, Some("root"), 2.0);
        assert!(root >= 0.85, "sloppy roots recognized: {root}");
        assert!(wrong <= 0.02, "sloppy ticks taken for roots: {wrong}");
    }

    #[test]
    fn other_strokes_are_not_taken_for_a_root() {
        let set = trained();
        for (name, shape) in [
            ("Z", ZEE.to_vec()),
            ("line", LINE.to_vec()),
            ("circle", circle()),
        ] {
            let none = rate(&set, &shape, None, 1.0);
            assert!(none >= 0.95, "{name} rejected: {none}");
        }
    }

    #[test]
    fn a_root_written_backwards_or_mirrored_is_not_a_root() {
        let set = trained();
        let mut rnd = Rnd(77);
        let back: Vec<[f32; 2]> = ROOT.iter().rev().copied().collect();
        let mirror: Vec<[f32; 2]> = ROOT.iter().map(|p| [-p[0], p[1]]).collect();
        for shape in [back, mirror] {
            let hits = (0..100)
                .filter(|_| {
                    set.recognize(&hand(&shape, &mut rnd, 1.0))
                        .is_some_and(|m| m.label == "root")
                })
                .count();
            assert!(hits <= 3, "reversed or mirrored roots accepted: {hits}");
        }
    }

    #[test]
    fn a_negative_example_disqualifies_the_label_for_similar_strokes() {
        let mut set = trained();
        let mut rnd = Rnd(5);
        // A tick the user did not want as a root: teach it as "not a root". A set with only the root label would
        // accept it, with the negative example next to it the root is out.
        let mut only_root = TemplateSet::new();
        let mut rnd2 = Rnd(11);
        for _ in 0..4 {
            only_root.add("root", &hand(ROOT, &mut rnd2, 0.6), false);
        }
        let odd = hand(
            &[[0.0, 0.5], [0.3, 1.0], [0.62, 0.05], [1.4, 0.0]],
            &mut rnd,
            0.3,
        );
        let before = only_root.rank(&odd).first().map(|m| m.score).unwrap_or(0.0);
        assert!(
            before > 0.0,
            "the odd stroke is similar enough to need the test"
        );
        assert!(only_root.add("root", &odd, true));
        assert!(
            only_root.rank(&odd).is_empty(),
            "negative example wins for the same stroke"
        );
        // Genuine roots stay recognized.
        let genuine = hand(ROOT, &mut Rnd(3), 0.4);
        assert_eq!(
            set.recognize(&genuine).map(|m| m.label).as_deref(),
            Some("root")
        );
        set.forget("root");
        assert_eq!(set.count("root"), 0);
    }

    #[test]
    fn only_the_newest_examples_of_a_label_are_kept() {
        let mut set = TemplateSet::new();
        let mut rnd = Rnd(9);
        for _ in 0..(MAX_PER_LABEL + 5) {
            set.add("root", &hand(ROOT, &mut rnd, 0.5), false);
        }
        assert_eq!(set.count("root"), MAX_PER_LABEL);
        assert_eq!(set.labels(), vec!["root"]);
    }

    #[test]
    fn the_set_survives_storing_and_damaged_text_is_harmless() {
        let set = trained();
        let back = TemplateSet::from_json(&set.to_json());
        assert_eq!(back.count("root"), 4);
        let probe = hand(ROOT, &mut Rnd(21), 0.5);
        assert_eq!(
            back.recognize(&probe).map(|m| m.label),
            set.recognize(&probe).map(|m| m.label)
        );
        assert!(TemplateSet::from_json("not json").is_empty());
        assert!(
            TemplateSet::from_json("{\"v\":1,\"entries\":[{\"l\":\"x\",\"p\":[1,2]}]}").is_empty()
        );
    }

    #[test]
    fn tiny_or_broken_strokes_are_refused() {
        assert!(Sample::from_points(&[[0.0, 0.0], [1.0, 0.0], [1.5, 0.5]]).is_none());
        assert!(Sample::from_points(&[[0.0, 0.0], [f32::NAN, 0.0], [10.0, 10.0]]).is_none());
        assert!(Sample::from_xyp(&[0.0, 0.0, 0.5, 30.0, 0.0, 0.5, 60.0, 5.0, 0.5]).is_some());
    }

    #[test]
    fn matching_is_fast_enough_for_pen_up() {
        let set = trained();
        let probe = hand(ROOT, &mut Rnd(1), 1.0);
        let start = std::time::Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(set.recognize(&probe));
        }
        let per_call = start.elapsed().as_secs_f64() / 1000.0;
        // 8 examples, even in a debug build far below the budget of one frame.
        assert!(per_call < 0.001, "{per_call} s per recognition");
    }
}
