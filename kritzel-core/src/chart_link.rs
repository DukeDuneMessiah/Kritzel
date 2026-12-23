//! Live link between a chart made by a transform and the chart it came from (user test 2026-12-18,
//! `docs/COORDINATE_SYSTEMS.md` 3.11): "both hang on the same function". A derived chart (spectrum, phasor plane,
//! Bode pair, step response, …) remembers its source chart, the transform and the source signals (`ln` in the
//! chart's settings). When the source changes, the host computes the transform again and puts the new curves in
//! place of the old ones; this module holds the rules: what counts as a change ([`fingerprint`]), which settings of
//! the derived chart stay ([`follow_spec`]) and which look its curves keep ([`restyle`]).
//!
//! Older versions ignore `ln` and show the last result.

use crate::diagram::{Axis, Spec};
use crate::model::Shape;
use serde_json::{json, Map, Value};

/// Settings key of the link.
pub const KEY: &str = "ln";

/// How a derived chart hangs on its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Id of the source chart.
    pub src: String,
    /// The transform, a short key the host maps to its transform (`spectrum`, `phasors`, `bode2`, …).
    pub mode: String,
    /// The source signals (shape ids) it was made from; empty: every signal of the source chart, so a signal drawn
    /// in later is taken in too.
    pub ids: Vec<String>,
    /// Input and output of a transfer function between two signals (H = Y/X).
    pub pair: Option<(String, String)>,
    /// Which of the result charts this is (a Bode pair: 0 magnitude, 1 phase).
    pub part: usize,
    /// [`fingerprint`] of the source when this chart was computed.
    pub fp: u64,
    /// Matching result panels of one transform, independent of other runs on the same signal.
    pub group: Option<String>,
    /// Fixed sampling interval or Fourier order. Absent keeps the adaptive defaults.
    pub parameter: Option<serde_json::Number>,
}

impl Link {
    /// Reads the link from a chart's settings (`s`).
    pub fn read(s: &Map<String, Value>) -> Option<Link> {
        let v = s.get(KEY)?.as_object()?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let ids = v
            .get("ids")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let pair = v.get("pair").and_then(Value::as_array).and_then(|a| {
            Some((
                a.first()?.as_str()?.to_owned(),
                a.get(1)?.as_str()?.to_owned(),
            ))
        });
        Some(Link {
            group: text("group").filter(|g| !g.is_empty()),
            parameter: v.get("param").and_then(Value::as_number).cloned(),
            src: text("src").filter(|s| !s.is_empty())?,
            mode: text("m").filter(|s| !s.is_empty())?,
            ids,
            pair,
            part: v
                .get("part")
                .and_then(Value::as_u64)
                .and_then(|p| usize::try_from(p).ok())
                .unwrap_or(0),
            fp: text("fp")
                .and_then(|h| u64::from_str_radix(&h, 16).ok())
                .unwrap_or(0),
        })
    }

    /// The source signal `id` was split into more pieces by erasing (`signal::settle_cut`): a link that lists it
    /// takes the new pieces in too, so a spectrum of that signal sees all of what is drawn. Whether it changed.
    pub fn adopt_pieces(&mut self, id: &str, pieces: &[String]) -> bool {
        let Some(at) = self.ids.iter().position(|i| i == id) else {
            return false;
        };
        let new: Vec<String> = pieces
            .iter()
            .filter(|p| p.as_str() != id && !self.ids.contains(p))
            .cloned()
            .collect();
        if new.is_empty() {
            return false;
        }
        self.ids.splice(at + 1..at + 1, new);
        true
    }

    /// The link as stored in a chart's settings. The fingerprint is a hex string (JSON numbers lose bits above 2⁵³).
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("src".into(), self.src.clone().into());
        m.insert("m".into(), self.mode.clone().into());
        if let Some(group) = &self.group {
            m.insert("group".into(), json!(group));
        }
        if let Some(value) = &self.parameter {
            m.insert("param".into(), json!(value));
        }
        if !self.ids.is_empty() {
            m.insert("ids".into(), json!(self.ids));
        }
        if let Some((a, b)) = &self.pair {
            m.insert("pair".into(), json!([a, b]));
        }
        if self.part != 0 {
            m.insert("part".into(), json!(self.part));
        }
        m.insert("fp".into(), format!("{:016x}", self.fp).into());
        Value::Object(m)
    }
}

/// What a derived chart depends on, as one number: the source chart's axes and system (ranges, scales, poles,
/// zeros, a typed H) and, per source signal, its id and model (`sig`, a typed formula, computed points). Positions
/// on the page and colors are left out, so moving the source chart or recoloring a curve changes nothing.
/// Stable across runs (FNV-1a), so a notebook opened again does not recompute what is already up to date.
pub fn fingerprint(source: &Spec, signals: &[&Shape]) -> u64 {
    let mut h = Fnv::new();
    for a in [source.x, source.y] {
        h.f64(a.min);
        h.f64(a.max);
        h.f64(a.step);
    }
    for flag in [
        source.x_log,
        source.y_log,
        source.x_pi,
        source.y_imag,
        source.unit_circle,
    ] {
        h.byte(u8::from(flag));
    }
    h.int(source.bode);
    for list in [&source.poles, &source.zeros] {
        h.int(list.len() as i64);
        for p in list {
            h.f64(p[0]);
            h.f64(p[1]);
        }
    }
    h.str(&source.tf);
    h.str(&source.x_name);
    h.str(&source.y_name);
    h.int(signals.len() as i64);
    for s in signals {
        h.str(&s.id);
        h.str(&s.k);
        for key in ["sig", "expr", "pts", "stems"] {
            match s.extra.get(key) {
                Some(v) => h.str(&v.to_string()),
                None => h.byte(0),
            }
        }
    }
    h.0
}

/// The settings of a derived chart after its source changed: `new` is the freshly computed result. The axes stay
/// as they are while the new result fits into them (so a phasor grows on a still plane instead of the plane
/// shrinking under it); when it does not fit, the result's axes are taken. Everything the user set on the derived
/// chart stays: grid, numbers, look, background, digit height, formula box and the link itself.
pub fn follow_spec(old: &Spec, new: &Spec) -> Spec {
    let fits = |o: Axis, n: Axis| o.min <= n.min + 1e-9 && o.max >= n.max - 1e-9 && o.max > o.min;
    let same_scales = old.x_log == new.x_log
        && old.y_log == new.y_log
        && old.x_pi == new.x_pi
        && old.y_imag == new.y_imag
        && old.bode == new.bode;
    let keep_axes = same_scales && fits(old.x, new.x) && fits(old.y, new.y);
    Spec {
        x: if keep_axes { old.x } else { new.x },
        y: if keep_axes { old.y } else { new.y },
        grid: old.grid,
        color: old.color,
        label_size: old.label_size,
        help_grid: old.help_grid,
        transparent: old.transparent,
        sketch: old.sketch,
        hide_x_nums: old.hide_x_nums,
        hide_y_nums: old.hide_y_nums,
        formulas: old.formulas,
        formulas_at: old.formulas_at,
        formulas_auto: old.formulas_auto,
        formulas_size: old.formulas_size,
        formula_pairs: old.formula_pairs,
        way_on: old.way_on,
        print: old.print,
        legend: old.legend.clone(),
        formulas_hidden: old.formulas_hidden.clone(),
        phasor: old.phasor || new.phasor,
        study: old.study.clone(),
        link: old.link.clone(),
        ..new.clone()
    }
}

/// The new curves of a derived chart take the look of the old ones: id (so a selected curve, a hidden formula row
/// or a filled area keeps pointing at it), color, line style, width, pen and hand-drawn look. A curve finds its old
/// self by what its formula names (`X₁` in `X₁ = 2∠30°`, `H(jω)`), so a phasor keeps its color when another sine
/// adds an arc before it; curves without a name pair up in order. New curves keep their computed look.
pub fn restyle(old: &[&Shape], new: &mut [Shape]) {
    let mut taken = vec![false; old.len()];
    let mut pairs: Vec<Option<usize>> = vec![None; new.len()];
    for (n, slot) in new.iter().zip(pairs.iter_mut()) {
        let Some(key) = curve_key(n) else {
            continue;
        };
        if let Some(i) =
            (0..old.len()).find(|&i| !taken[i] && curve_key(old[i]).as_deref() == Some(&key))
        {
            taken[i] = true;
            *slot = Some(i);
        }
    }
    for (n, slot) in new.iter().zip(pairs.iter_mut()) {
        if slot.is_some()
            || curve_key(n).is_some_and(|k| old.iter().any(|o| curve_key(o) == Some(k.clone())))
        {
            continue;
        }
        if let Some(i) = (0..old.len()).find(|&i| !taken[i] && curve_key(old[i]).is_none()) {
            taken[i] = true;
            *slot = Some(i);
        }
    }
    for (n, slot) in new.iter_mut().zip(pairs) {
        let Some(o) = slot.map(|i| old[i]) else {
            continue;
        };
        n.id = o.id.clone();
        n.c = o.c;
        n.d = o.d;
        n.w = o.w;
        n.pen = o.pen.clone();
        match o.extra.get("sketch") {
            Some(sk) => {
                n.extra.insert("sketch".into(), sk.clone());
            }
            None => {
                n.extra.remove("sketch");
            }
        }
    }
}

/// What a computed curve's formula names: the part before its first " = " (`X₁`, `H(jω)`, `∠X₂ − ∠X₁`).
fn curve_key(shape: &Shape) -> Option<String> {
    let label = shape.extra.get("expr")?.as_str()?.trim_start_matches("≈ ");
    let head = label.split(" = ").next()?.trim();
    (!head.is_empty()).then(|| head.to_owned())
}

/// FNV-1a, 64 bit.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    fn byte(&mut self, b: u8) {
        self.0 ^= u64::from(b);
        self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
    }

    fn bytes(&mut self, bs: &[u8]) {
        for &b in bs {
            self.byte(b);
        }
    }

    fn f64(&mut self, v: f64) {
        // Rounded like the file stores numbers, so a save and reload give the same print.
        let r = (v * 1e6).round();
        self.bytes(&r.to_bits().to_le_bytes());
    }

    fn int(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }

    fn str(&mut self, s: &str) {
        self.int(s.len() as i64);
        self.bytes(s.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(id: &str, sig: Value) -> Shape {
        let mut s = Shape {
            id: id.into(),
            k: "SIGNAL".into(),
            pen: "BALLPOINT".into(),
            c: 1,
            w: 2.0,
            p: vec![0.0, 0.0, 10.0, 10.0],
            d: None,
            f: None,
            extra: Default::default(),
        };
        s.extra.insert("sig".into(), sig);
        s
    }

    #[test]
    fn the_link_round_trips_through_the_chart_settings() {
        let link = Link {
            src: "dg1".into(),
            mode: "phasors".into(),
            ids: vec!["a".into(), "b".into()],
            pair: Some(("a".into(), "b".into())),
            part: 1,
            group: None,
            parameter: None,
            fp: u64::MAX - 7,
        };
        let mut s = Map::new();
        s.insert(KEY.into(), link.to_value());
        assert_eq!(Link::read(&s), Some(link));
        // Without a source or a mode it is no link.
        s.insert(KEY.into(), json!({"m": "spectrum"}));
        assert_eq!(Link::read(&s), None);
    }

    #[test]
    fn a_split_source_signal_brings_its_pieces_into_the_link() {
        let mut link = Link {
            src: "dg1".into(),
            mode: "spectrum".into(),
            ids: vec!["a".into()],
            pair: None,
            part: 0,
            group: None,
            parameter: None,
            fp: 1,
        };
        assert!(link.adopt_pieces("a", &["a".into(), "a2".into()]));
        assert_eq!(link.ids, vec!["a".to_owned(), "a2".to_owned()]);
        // Once is enough; a link without that signal (or of all signals) stays.
        assert!(!link.adopt_pieces("a", &["a".into(), "a2".into()]));
        assert!(!link.adopt_pieces("b", &["b".into(), "b2".into()]));
        let mut all = Link {
            ids: Vec::new(),
            ..link
        };
        assert!(!all.adopt_pieces("a", &["a".into(), "a3".into()]));
    }

    #[test]
    fn the_spec_keeps_its_link_when_written_and_read() {
        let mut spec = Spec::signal();
        spec.link = Some(Link {
            src: "dg7".into(),
            mode: "spectrum".into(),
            ids: Vec::new(),
            pair: None,
            part: 0,
            group: None,
            parameter: None,
            fp: 42,
        });
        let mut s = Map::new();
        spec.write_into(&mut s);
        assert_eq!(Spec::from_map(&s).link, spec.link);
        spec.link = None;
        spec.write_into(&mut s);
        assert!(!s.contains_key(KEY), "a frozen chart drops the key");
    }

    #[test]
    fn the_fingerprint_follows_the_signal_model_not_its_place_or_color() {
        let spec = Spec::signal();
        let a = shape("a", json!({"f": "sine", "a": 1.0, "T": 2.0}));
        let base = fingerprint(&spec, &[&a]);
        let mut moved = a.clone();
        moved.p = vec![50.0, 50.0, 60.0, 60.0];
        moved.c = 99;
        assert_eq!(fingerprint(&spec, &[&moved]), base);
        let b = shape("a", json!({"f": "sine", "a": 2.0, "T": 2.0}));
        assert_ne!(fingerprint(&spec, &[&b]), base);
        let mut longer = spec.clone();
        longer.x.max += 1.0;
        assert_ne!(fingerprint(&longer, &[&a]), base);
        // A grid or the formula box of the source is no change of its content.
        let mut looks = spec.clone();
        looks.grid = 2;
        looks.formulas = true;
        assert_eq!(fingerprint(&looks, &[&a]), base);
        // A new signal is.
        assert_ne!(fingerprint(&spec, &[&a, &b]), base);
    }

    #[test]
    fn the_axes_stay_while_the_new_result_fits_and_the_users_settings_always_stay() {
        let mut old = Spec::gauss_plane();
        old.grid = 2;
        old.sketch = Some((3, 1.0));
        old.formulas = true;
        let smaller = Spec {
            x: Axis {
                min: -2.0,
                max: 2.0,
                step: 1.0,
            },
            y: Axis {
                min: -2.0,
                max: 2.0,
                step: 1.0,
            },
            ..Spec::gauss_plane()
        };
        let kept = follow_spec(&old, &smaller);
        assert_eq!((kept.x, kept.y), (old.x, old.y));
        assert_eq!(kept.grid, 2);
        assert!(kept.formulas && kept.sketch.is_some());
        let larger = Spec {
            x: Axis {
                min: -8.0,
                max: 8.0,
                step: 2.0,
            },
            y: Axis {
                min: -8.0,
                max: 8.0,
                step: 2.0,
            },
            ..Spec::gauss_plane()
        };
        let grown = follow_spec(&old, &larger);
        assert_eq!((grown.x, grown.y), (larger.x, larger.y));
        assert_eq!(grown.grid, 2);
    }

    #[test]
    fn new_curves_keep_the_ids_and_look_of_the_old_ones_in_order() {
        let mut o1 = shape("keep1", json!({}));
        o1.c = 7;
        o1.d = Some(1);
        let o2 = shape("keep2", json!({}));
        let mut new = vec![
            shape("n1", json!({})),
            shape("n2", json!({})),
            shape("n3", json!({})),
        ];
        restyle(&[&o1, &o2], &mut new);
        assert_eq!(new[0].id, "keep1");
        assert_eq!((new[0].c, new[0].d), (7, Some(1)));
        assert_eq!(new[1].id, "keep2");
        assert_eq!(new[2].id, "n3");
    }

    #[test]
    fn a_named_curve_finds_its_old_self_when_another_comes_before_it() {
        let named = |id: &str, expr: &str, c: i64| {
            let mut s = shape(id, json!({}));
            s.extra.insert("expr".into(), expr.into());
            s.c = c;
            s
        };
        let old = [named("x1", "X₁ = 1∠0°", 11), named("x2", "X₂ = 1∠−90°", 22)];
        // A third sine adds an arc in front of them; the phasors keep their ids and colors.
        let mut new = vec![
            named("a", "∠X₂ − ∠X₁ = −90°", 0),
            named("b", "X₁ = 2∠0°", 0),
            named("c", "X₂ = 1∠−90°", 0),
        ];
        let refs: Vec<&Shape> = old.iter().collect();
        restyle(&refs, &mut new);
        assert_eq!((new[1].id.as_str(), new[1].c), ("x1", 11));
        assert_eq!((new[2].id.as_str(), new[2].c), ("x2", 22));
        assert_eq!(new[0].id, "a", "the new arc keeps its own id");
    }
}
