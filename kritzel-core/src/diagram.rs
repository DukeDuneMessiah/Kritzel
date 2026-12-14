//! Function charts (xy and xyz coordinate systems) with handwritten digits, ported from the legacy Android
//! `Glyphs.kt` (`Glyphs`, `DiagramBuilder`). A chart becomes ordinary strokes (axes, grid, digits)
//! that the host draws like handwriting. The host holds the cache; the pure geometry is here.

use crate::model::{Diagram, Stroke};
use crate::signal::{self, Signal};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const GRID_MAIN: i64 = 0xFFCDD3DAu32 as i32 as i64;
const GRID_FINE: i64 = 0xFFE6E9EDu32 as i32 as i64;
const GRID_LOG: i64 = 0xFFDADFE4u32 as i32 as i64;
const DEFAULT_COLOR: i64 = 0xFF1A1A1Au32 as i32 as i64;
/// All characters to be recorded: first the digits, then minus and comma.
pub const CHARS: &str = "0123456789-,";
const GAP: f64 = 0.16;

/// Settings of a chart (`s` in the `g` element). On logarithmic axes min and max are exponents.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// 0 = xy, 1 = xyz.
    pub kind: i64,
    pub x: Axis,
    pub y: Axis,
    pub z: Axis,
    pub x_log: bool,
    pub y_log: bool,
    /// 0 = no grid, 1 = coarse, 2 = fine, 3 = axes only.
    pub grid: i64,
    pub color: i64,
    /// Digit height in points.
    pub label_size: f64,
    pub help_grid: bool,
    /// Without white background (key `tr`); the default is a white background as in the legacy Android app.
    pub transparent: bool,
    /// y axis of the complex plane: ticks as j, 2j, … instead of numbers (key `yi`).
    pub y_imag: bool,
    /// Bode plot (key `bd`): 0 = no, 1 = magnitude, 2 = phase. Frame with dotted grid and axis titles
    /// instead of axes with arrows; older versions show an ordinary chart.
    pub bode: i64,
    /// Present for a continuous-time diagram, including one with no signals.
    pub signals: Option<Vec<Signal>>,
    pub signal_sum: bool,
    pub signal_look: u8,
    pub signal_seed: u32,
    pub traces: Vec<Option<signal::Trace>>,
    pub correlation: Option<signal::Correlation>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Default for Spec {
    fn default() -> Self {
        let a = |step| Axis {
            min: 0.0,
            max: 10.0,
            step,
        };
        Spec {
            kind: 0,
            x: a(1.0),
            y: a(1.0),
            z: a(2.0),
            x_log: false,
            y_log: false,
            grid: 1,
            color: DEFAULT_COLOR,
            label_size: 10.0,
            help_grid: false,
            transparent: false,
            y_imag: false,
            bode: 0,
            signals: None,
            signal_sum: false,
            signal_look: 0,
            signal_seed: 1,
            traces: Vec::new(),
            correlation: None,
        }
    }
}

impl Spec {
    /// Preset "Gaußsche Zahlenebene" (complex plane): x (Re) and y axis (Im) from −5 to 5, step 1, coarse grid. The
    /// axes cross at the origin, equal ranges give equal scales (`equal_scale_height`), hence square.
    pub fn gauss_plane() -> Spec {
        let axis = Axis {
            min: -5.0,
            max: 5.0,
            step: 1.0,
        };
        Spec {
            x: axis,
            y: axis,
            y_imag: true,
            ..Spec::default()
        }
    }

    /// Preset "Bode, magnitude": empty frame, logarithmic frequency axis from 0.1 to 100, -60 to 20 dB.
    pub fn bode_magnitude() -> Spec {
        Spec {
            x: Axis {
                min: -1.0,
                max: 2.0,
                step: 1.0,
            },
            y: Axis {
                min: -60.0,
                max: 20.0,
                step: 20.0,
            },
            x_log: true,
            bode: 1,
            ..Spec::default()
        }
    }

    /// Preset "Bode, phase": the same frequency axis, -180° to 0° in steps of 45°.
    pub fn bode_phase() -> Spec {
        Spec {
            y: Axis {
                min: -180.0,
                max: 0.0,
                step: 45.0,
            },
            bode: 2,
            ..Spec::bode_magnitude()
        }
    }

    pub fn signal_plot(signals: Vec<Signal>) -> Self {
        Self {
            x: Axis {
                min: -2.0,
                max: 6.0,
                step: 1.0,
            },
            y: Axis {
                min: -2.0,
                max: 2.0,
                step: 1.0,
            },
            signals: Some(signals),
            ..Self::default()
        }
    }

    /// Signals use a linear time and amplitude plane with a usable range on each axis.
    pub fn accepts_signals(&self) -> bool {
        self.kind == 0
            && !self.x_log
            && !self.y_log
            && !self.y_imag
            && self.bode == 0
            && self.grid != 3
            && [self.x, self.y]
                .into_iter()
                .all(|a| (a.max - a.min).is_finite() && a.max > a.min)
    }

    /// Reads `s` leniently with the legacy Android default values.
    pub fn from_map(s: &Map<String, Value>) -> Spec {
        let d = Spec::default();
        let num = |k: &str, def: f64| {
            s.get(k)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(def)
        };
        let int = |k: &str, def: i64| s.get(k).and_then(Value::as_i64).unwrap_or(def);
        let flag = |k: &str| s.get(k).and_then(Value::as_bool).unwrap_or(false);
        Spec {
            kind: int("k", 0),
            x: Axis {
                min: num("x0", 0.0),
                max: num("x1", 10.0),
                step: num("xs", 1.0),
            },
            y: Axis {
                min: num("y0", 0.0),
                max: num("y1", 10.0),
                step: num("ys", 1.0),
            },
            z: Axis {
                min: num("z0", 0.0),
                max: num("z1", 10.0),
                step: num("zs", 2.0),
            },
            x_log: flag("xl"),
            y_log: flag("yl"),
            grid: int("g", 1),
            color: int("c", d.color),
            label_size: num("ls", 10.0),
            help_grid: flag("hg"),
            transparent: flag("tr"),
            y_imag: flag("yi"),
            bode: int("bd", 0),
            signals: s.get("signals").and_then(Value::as_array).map(|items| {
                items
                    .iter()
                    .take(signal::MAX_SIGNALS)
                    .filter_map(|value| {
                        let signal: Signal = serde_json::from_value(value.clone()).ok()?;
                        signal.valid().then_some(signal)
                    })
                    .collect()
            }),
            signal_sum: flag("signalSum"),
            signal_look: int("signalLook", 0).clamp(0, 2) as u8,
            signal_seed: u32::try_from(int("signalSeed", 1)).unwrap_or(1),
            traces: s.get("signalTraces").and_then(Value::as_array).map_or_else(
                Vec::new,
                |traces| {
                    traces
                        .iter()
                        .take(signal::MAX_SIGNALS)
                        .map(|value| {
                            serde_json::from_value::<signal::Trace>(value.clone())
                                .ok()
                                .filter(|trace| {
                                    trace.points.len() <= 513
                                        && (0.0..=1000.0).contains(&trace.width)
                                })
                        })
                        .collect()
                },
            ),
            correlation: s.get("signalCorrelation").and_then(|value| {
                serde_json::from_value::<signal::Correlation>(value.clone())
                    .ok()
                    .filter(|corr| corr.reference < signal::MAX_SIGNALS && corr.lag.abs() <= 1e6)
            }),
        }
    }

    /// Writes the settings into `s`; unknown keys are kept.
    pub fn write_into(&self, s: &mut Map<String, Value>) {
        let pairs = [
            ("k", json!(self.kind)),
            ("x0", json!(self.x.min)),
            ("x1", json!(self.x.max)),
            ("xs", json!(self.x.step)),
            ("y0", json!(self.y.min)),
            ("y1", json!(self.y.max)),
            ("ys", json!(self.y.step)),
            ("z0", json!(self.z.min)),
            ("z1", json!(self.z.max)),
            ("zs", json!(self.z.step)),
            ("xl", json!(self.x_log)),
            ("yl", json!(self.y_log)),
            ("g", json!(self.grid)),
            ("c", json!(self.color)),
            ("ls", json!(self.label_size)),
        ];
        for (k, v) in pairs {
            s.insert(k.into(), v);
        }
        if let Some(signals) = &self.signals {
            s.insert("signals".into(), json!(signals));
            s.insert("signalSum".into(), json!(self.signal_sum));
            s.insert("signalLook".into(), json!(self.signal_look));
            s.insert("signalSeed".into(), json!(self.signal_seed));
            if self.traces.iter().any(Option::is_some) {
                s.insert("signalTraces".into(), json!(self.traces));
            } else {
                s.remove("signalTraces");
            }
            if let Some(correlation) = self.correlation {
                s.insert("signalCorrelation".into(), json!(correlation));
            } else {
                s.remove("signalCorrelation");
            }
        }
        if self.help_grid {
            s.insert("hg".into(), true.into());
        } else {
            s.remove("hg");
        }
        if self.y_imag {
            s.insert("yi".into(), true.into());
        } else {
            s.remove("yi");
        }
        if self.bode != 0 {
            s.insert("bd".into(), self.bode.into());
        } else {
            s.remove("bd");
        }
        if self.transparent {
            s.insert("tr".into(), true.into());
        } else {
            s.remove("tr");
        }
    }
}

/// A chart with position: `(x, y)` is the top left corner before rotation, `rot` the rotation around the center.
#[derive(Clone, Debug, PartialEq)]
pub struct Geo {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rot: f64,
    pub spec: Spec,
}

impl Geo {
    pub fn from_element(d: &Diagram) -> Geo {
        Geo {
            id: d.id.clone(),
            x: d.x,
            y: d.y,
            w: d.w,
            h: d.h,
            rot: d.rot.unwrap_or(0.0),
            spec: Spec::from_map(&d.s),
        }
    }
    pub fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    /// Page coordinate → coordinate in the unrotated chart.
    pub fn to_local(&self, px: f64, py: f64) -> (f64, f64) {
        self.turn(px, py, -self.rot)
    }
    /// Coordinate in the unrotated chart → page coordinate.
    pub fn to_world(&self, px: f64, py: f64) -> (f64, f64) {
        self.turn(px, py, self.rot)
    }
    fn turn(&self, px: f64, py: f64, a: f64) -> (f64, f64) {
        if self.rot == 0.0 {
            return (px, py);
        }
        let (s, c) = a.sin_cos();
        let (dx, dy) = (px - self.cx(), py - self.cy());
        (self.cx() + dx * c - dy * s, self.cy() + dx * s + dy * c)
    }
}

// ---------- Number formats (Java `String.format` behavior: round half up) ----------

/// Decimal digits of the shortest representation of `v` (|v|): (digits without leading zeros, power of ten of the
/// first).
fn digits(v: f64) -> (Vec<u8>, i32) {
    let s = format!("{:e}", v.abs());
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let d: Vec<u8> = m
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    (d, e.parse().unwrap_or(0))
}

/// Rounds the digit sequence to `keep` places (half up); returns digits and the possibly increased exponent.
fn round_digits(mut d: Vec<u8>, mut exp: i32, keep: i64) -> (Vec<u8>, i32) {
    if keep < 0 {
        return (vec![0], exp);
    }
    let keep = keep as usize;
    if d.len() > keep {
        let up = d[keep] >= 5;
        d.truncate(keep);
        if up {
            let mut i = keep;
            loop {
                if i == 0 {
                    d.insert(0, 1);
                    exp += 1;
                    d.truncate(keep.max(1));
                    break;
                }
                i -= 1;
                if d[i] == 9 {
                    d[i] = 0;
                } else {
                    d[i] += 1;
                    break;
                }
            }
        }
    }
    (d, exp)
}

/// `%.{dec}f` like Java (Locale.US).
pub fn fixed(v: f64, dec: usize) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let (d, exp) = if v == 0.0 { (vec![0], 0) } else { digits(v) };
    // Places before the decimal point: exp + 1; digits to keep in total: exp + 1 + dec.
    let (d, exp) = round_digits(d, exp, exp as i64 + 1 + dec as i64);
    // The digits stand as 0.d0 d1 d2 … × 10^(exp+1); place `i` (from 0) belongs to the power of ten exp - i.
    let at = |i: i64| -> char {
        let digit = if i >= 0 && (i as usize) < d.len() {
            d[i as usize]
        } else {
            0
        };
        (b'0' + digit) as char
    };
    let int: String = if exp < 0 {
        "0".into()
    } else {
        (0..=exp as i64).map(at).collect()
    };
    let frac: String = (0..dec as i64).map(|k| at(exp as i64 + 1 + k)).collect();
    let neg = v < 0.0 && (int.bytes().any(|b| b != b'0') || frac.bytes().any(|b| b != b'0'));
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&int);
    if dec > 0 {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

/// Axis number: as many decimal places as the step size needs (at most 4), with the decimal separator of the
/// UI language (`locale`), without "-0".
pub fn fmt(v: f64, step: f64) -> String {
    let mut dec = 0;
    while dec < 4 && {
        let s = step * 10f64.powi(dec);
        (s - (s + 0.5).floor()).abs() > 1e-6
    } {
        dec += 1;
    }
    let mut s = crate::locale::decimal(&fixed(v, dec as usize));
    if s.starts_with('-') && s[1..].chars().all(|c| matches!(c, '0' | ',' | '.')) {
        s.remove(0);
    }
    s
}

/// Label of the y axis: number, in the complex plane as a multiple of j ("j", "2j", "-j").
fn y_label(sp: &Spec, v: f64, step: f64) -> String {
    if !sp.y_imag {
        return fmt(v, step);
    }
    let n = fmt(v, step);
    match n.as_str() {
        "1" => "j".into(),
        "-1" => "-j".into(),
        _ => format!("{n}j"),
    }
}

/// Built-in "j" (complex plane) if none was written when recording: stroke with a hook downward
/// and a dot, in digit heights (y grows downward, the baseline is at 1).
fn builtin_j() -> Glyph {
    Glyph {
        width: 0.34,
        strokes: vec![
            vec![0.24, 0.34, 0.24, 0.92, 0.2, 1.12, 0.08, 1.24, 0.0, 1.2],
            vec![0.24, 0.08, 0.25, 0.1],
        ],
    }
}

/// Display of an axis value (step divided by 10 like the legacy Android app).
pub fn format(v: f64, step: f64) -> String {
    fmt(v, step / 10.0)
}

/// Display of an axis value; on logarithmic axes with 3 significant digits (e.g. `2,5e4` or `0,02`).
pub fn format_axis(v: f64, step: f64, log: bool) -> String {
    if !log {
        return format(v, step);
    }
    if v <= 0.0 {
        return "0".into();
    }
    let a = v.abs();
    let s = if !(1e-3..1e5).contains(&a) {
        let (d, exp) = digits(v);
        let (mut d, exp) = round_digits(d, exp, 3);
        while d.len() < 3 {
            d.push(0);
        }
        while d.len() > 1 && d.last() == Some(&0) {
            d.pop();
        }
        let mut m = d[0].to_string();
        if d.len() > 1 {
            m.push('.');
            m.extend(d[1..].iter().map(|x| x.to_string()));
        }
        format!("{m}e{exp}")
    } else {
        let s = fixed(v, 3);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    crate::locale::decimal(&s)
}

// ---------- Handwritten digits ----------

/// A recorded character, normalized to digit height 1 (y = 0 top edge, y = 1 baseline).
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub width: f64,
    /// Strokes as alternating x, y.
    pub strokes: Vec<Vec<f64>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyphs {
    map: BTreeMap<char, Glyph>,
}

impl Glyphs {
    pub fn new(map: BTreeMap<char, Glyph>) -> Self {
        Glyphs { map }
    }

    /// All ten digits are present.
    pub fn ready(&self) -> bool {
        CHARS.chars().take(10).all(|c| self.map.contains_key(&c))
    }

    /// Recorded character; for "j" the built-in one as a substitute.
    fn glyph(&self, c: char) -> Option<std::borrow::Cow<'_, Glyph>> {
        match self.map.get(&c) {
            Some(g) => Some(std::borrow::Cow::Borrowed(g)),
            None if c == 'j' => Some(std::borrow::Cow::Owned(builtin_j())),
            None => None,
        }
    }

    pub fn has(&self, c: char) -> bool {
        self.map.contains_key(&c)
    }

    /// A readable single-line alphabet for signal plots when no personal digits have been recorded.
    fn for_signals(&self) -> Self {
        let mut glyphs = self.clone();
        for (digit, width, lines) in plot_digits() {
            glyphs.map.entry(*digit).or_insert_with(|| Glyph {
                width: *width,
                strokes: lines
                    .iter()
                    .map(|line| line.iter().flat_map(|&(x, y)| [x, y]).collect())
                    .collect(),
            });
        }
        glyphs
    }

    /// Reads `glyphJson` from the settings. Empty or damaged gives an empty set.
    pub fn from_json(raw: &str) -> Glyphs {
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(raw) else {
            return Glyphs::default();
        };
        let mut map = BTreeMap::new();
        for (key, o) in root {
            let (Some(c), Some(w), Some(arr)) = (
                key.chars().next(),
                o.get("w").and_then(Value::as_f64),
                o.get("s").and_then(Value::as_array),
            ) else {
                return Glyphs::default();
            };
            let strokes = arr
                .iter()
                .map(|a| {
                    a.as_array()
                        .map(|a| a.iter().filter_map(Value::as_f64).collect())
                        .unwrap_or_default()
                })
                .collect();
            map.insert(c, Glyph { width: w, strokes });
        }
        Glyphs { map }
    }

    /// For `glyphJson`; coordinates rounded to three places.
    pub fn to_json(&self) -> String {
        let mut root = Map::new();
        for (c, g) in &self.map {
            let strokes: Vec<Value> = g
                .strokes
                .iter()
                .map(|s| {
                    Value::from(
                        s.iter()
                            .map(|v| (v * 1000.0).round() / 1000.0)
                            .collect::<Vec<_>>(),
                    )
                })
                .collect();
            root.insert(c.to_string(), json!({"w": g.width, "s": strokes}));
        }
        Value::Object(root).to_string()
    }

    /// Converts the strokes of an input field (`p` as x, y, pressure) into a normalized character. Digits are
    /// normalized to their own height; minus and comma need the average digit height `ref_h`.
    pub fn normalize(c: char, strokes: &[Vec<f64>], ref_h: f64) -> Option<Glyph> {
        let (mut l, mut t, mut r, mut b, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN, 0);
        for s in strokes {
            for p in s.as_chunks::<3>().0 {
                l = l.min(p[0]);
                r = r.max(p[0]);
                t = t.min(p[1]);
                b = b.max(p[1]);
                n += 1;
            }
        }
        if n == 0 || ![l, t, r, b].iter().all(|v| v.is_finite()) {
            return None;
        }
        let is_digit = c.is_ascii_digit();
        let scale = if is_digit {
            if b - t < 8.0 {
                return None;
            }
            1.0 / (b - t)
        } else {
            if ref_h.is_nan() || ref_h < 8.0 {
                return None;
            }
            1.0 / ref_h
        };
        let cy = (t + b) / 2.0;
        let strokes = strokes
            .iter()
            .filter(|s| s.len() >= 3)
            .map(|s| {
                s.as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|p| {
                        let y = if is_digit {
                            (p[1] - t) * scale
                        } else if c == '-' {
                            (p[1] - cy) * scale + 0.55
                        } else {
                            (p[1] - t) * scale + 0.80
                        };
                        [(p[0] - l) * scale, y]
                    })
                    .collect()
            })
            .collect();
        Some(Glyph {
            width: (r - l) * scale,
            strokes,
        })
    }

    /// Width of the text at digit height `size`; unknown characters count 0.5.
    pub fn width(&self, text: &str, size: f64) -> f64 {
        let mut w = 0.0;
        for (i, ch) in text.chars().enumerate() {
            if i > 0 {
                w += GAP * size;
            }
            w += self.glyph(ch).map_or(0.5, |g| g.width) * size;
        }
        w
    }

    /// Sets the text with the baseline at `baseline`; `x` is the left edge.
    fn emit(&self, out: &mut Out, text: &str, x: f64, baseline: f64, size: f64, line_w: f64) {
        let mut cx = x;
        for ch in text.chars() {
            let g = self.glyph(ch);
            if let Some(g) = g.as_ref() {
                let top = baseline - size;
                for st in &g.strokes {
                    let pts: Vec<f64> = st
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .flat_map(|p| [cx + p[0] * size, top + p[1] * size, 0.5])
                        .collect();
                    if pts.len() >= 3 {
                        out.push(out.color, line_w, pts);
                    }
                }
            }
            cx += g.as_ref().map_or(0.5, |g| g.width) * size + GAP * size;
        }
    }
}

// ---------- Aufbau ----------

struct Out {
    prefix: String,
    list: Vec<Stroke>,
    color: i64,
    /// Grid lines get thinner in small charts.
    grid_k: f64,
    plot_ink: Option<(u32, f64)>,
}

impl Out {
    fn push(&mut self, color: i64, w: f64, p: Vec<f64>) {
        let id = format!("{}-{}", self.prefix, self.list.len() + 1);
        self.list.push(Stroke {
            id,
            pen: "BALLPOINT".into(),
            c: color,
            w,
            p,
            d: Some(0),
            extra: Default::default(),
        });
    }

    fn poly(&mut self, w0: f64, col: i64, p: &[f64]) {
        let w = if [GRID_MAIN, GRID_FINE, GRID_LOG].contains(&col) {
            w0 * self.grid_k
        } else {
            w0
        };
        if let Some((seed, rough)) = self
            .plot_ink
            .filter(|_| ![GRID_MAIN, GRID_FINE, GRID_LOG].contains(&col))
        {
            let sketch =
                crate::sketch::Sketch::new(seed.wrapping_add(self.list.len() as u32), rough);
            for path in sketch.plot_path(p.as_chunks::<2>().0) {
                self.push(
                    col,
                    w,
                    path.into_iter().flat_map(|[x, y]| [x, y, 0.5]).collect(),
                );
            }
            return;
        }
        let pts = p
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|q| [q[0], q[1], 0.5])
            .collect();
        self.push(col, w, pts);
    }

    /// Dotted line in the chart color (Bode grid).
    fn dotted(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, w: f64) {
        self.line(x1, y1, x2, y2, w, None);
        if let Some(s) = self.list.last_mut() {
            s.d = Some(2);
        }
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, w: f64, col: Option<i64>) {
        let col = col.unwrap_or(self.color);
        self.poly(w, col, &[x1, y1, x2, y2]);
    }

    /// Pfeilspitze an (tx, ty), Richtung (dx, dy) normiert.
    fn arrow(&mut self, tx: f64, ty: f64, dx: f64, dy: f64, len: f64, w: f64) {
        let (ca, sa) = (0.9, 0.42);
        let (ax, ay) = (
            tx - len * (dx * ca - dy * sa),
            ty - len * (dy * ca + dx * sa),
        );
        let (bx, by) = (
            tx - len * (dx * ca + dy * sa),
            ty - len * (dy * ca - dx * sa),
        );
        self.line(ax, ay, tx, ty, w, None);
        self.line(bx, by, tx, ty, w, None);
    }
}

/// Which helper lines (2 to 9) are drawn within a decade, depending on the room per decade (in points).
fn log_minors(px_per_decade: f64) -> &'static [i32] {
    match px_per_decade {
        p if p < 16.0 => &[],
        p if p < 28.0 => &[5],
        p if p < 40.0 => &[2, 5],
        _ => &[2, 3, 4, 5, 6, 7, 8, 9],
    }
}

fn ticks(min: f64, max: f64, step: f64) -> Vec<f64> {
    let st = if step <= 0.0 || (max - min) / step > 500.0 {
        (max - min) / 10.0
    } else {
        step
    };
    if st <= 0.0 || max <= min {
        return vec![min];
    }
    let n = ((max - min) / st + 1e-9).floor() as usize;
    (0..=n).map(|i| min + i as f64 * st).collect()
}

/// With very many ticks only sensible steps are labeled (every 2nd, 5th, 10th, 20th …).
fn stride(g: &Glyphs, a: Axis, len_px: f64, size: f64, horizontal: bool) -> usize {
    if a.max <= a.min || a.step <= 0.0 {
        return 1;
    }
    let step_px = len_px * a.step / (a.max - a.min);
    let min_px = if horizontal {
        g.width(&fmt(a.min, a.step), size)
            .max(g.width(&fmt(a.max, a.step), size))
            + size * 0.8
    } else {
        size * 1.8
    };
    let mut mult = 1usize;
    while mult <= 100_000 {
        for b in [1, 2, 5] {
            let k = b * mult;
            if k as f64 * step_px >= min_px {
                return k;
            }
        }
        mult *= 10;
    }
    1
}

fn frac(v: f64, min: f64, max: f64, log: bool) -> f64 {
    if max == min {
        0.0
    } else if log {
        (v.max(1e-12).log10() - min) / (max - min)
    } else {
        (v - min) / (max - min)
    }
}

fn power_width(g: &Glyphs, k: i32, size: f64) -> f64 {
    match k {
        0..=2 => g.width(&10i32.pow(k as u32).to_string(), size),
        _ => g.width("10", size) + 0.06 * size + g.width(&k.to_string(), size * 0.62),
    }
}

fn emit_power(g: &Glyphs, o: &mut Out, k: i32, x: f64, b: f64, size: f64, lw: f64) {
    if (0..=2).contains(&k) {
        g.emit(o, &10i32.pow(k as u32).to_string(), x, b, size, lw);
    } else {
        g.emit(o, "10", x, b, size, lw);
        let w10 = g.width("10", size);
        g.emit(
            o,
            &k.to_string(),
            x + w10 + 0.06 * size,
            b - size * 0.55,
            size * 0.62,
            lw,
        );
    }
}

/// Label size: shrinks with the chart.
pub fn eff_size(d: &Geo) -> f64 {
    d.spec.label_size.min(4f64.max((d.h / 9.0).min(d.w / 12.0)))
}

/// Margins around the plot area: left, top, right, bottom.
fn margins(spec: &Spec, size: f64) -> (f64, f64, f64, f64) {
    let axes_only = spec.grid == 3;
    // A Bode plot has titles left of and below the numbers.
    let bode = spec.bode != 0 && !axes_only;
    let ml = if axes_only {
        size
    } else if bode {
        size * 5.6
    } else {
        size * 3.6
    };
    let mb = if axes_only {
        size
    } else if bode {
        size * 3.9
    } else {
        size * 2.3
    };
    let mr = if axes_only { size * 1.2 } else { size * 1.5 };
    (ml, size * 1.1, mr, mb)
}

/// Room for a new chart (`w` × `h`), as close as possible to `want` (top left corner), that covers no existing
/// writing, drawing or image. The chart has a white background and takes everything in its
/// frame along as content when tidying and changing; therefore it must not land on top of writing
/// (bug list 2026-11-11). If there is no room anywhere, it stays at `want`.
pub fn free_spot(
    want: (f64, f64),
    (w, h): (f64, f64),
    (page_w, page_h): (f64, f64),
    others: &[crate::geom::Bounds],
) -> (f64, f64) {
    const STEP: f64 = 24.0;
    let busy = |x: f64, y: f64| {
        others
            .iter()
            .any(|o| o.l < x + w && o.r > x && o.t < y + h && o.b > y)
    };
    if !busy(want.0, want.1) {
        return want;
    }
    let max_x = (page_w - w).max(0.0);
    let max_y = (page_h - h).max(0.0);
    let xs = [
        want.0.clamp(0.0, max_x),
        (max_x / 2.0).max(0.0),
        STEP.min(max_x),
        (max_x - STEP).max(0.0),
    ];
    let mut best: Option<(f64, (f64, f64))> = None;
    for k in -200_i32..=200 {
        let y = want.1 + f64::from(k) * STEP;
        if !(0.0..=max_y).contains(&y) {
            continue;
        }
        for &x in &xs {
            let d = (x - want.0).hypot(y - want.1);
            if best.is_some_and(|(b, _)| b <= d) || busy(x, y) {
                continue;
            }
            best = Some((d, (x, y)));
        }
    }
    best.map_or(want, |(_, p)| p)
}

/// Height of the chart (at width `w`) at which x and y have the same number of points per unit (1 : 1).
/// Only for x/y charts with equally long, non-logarithmic x and y ranges, otherwise `None`.
pub fn equal_scale_height(spec: &Spec, w: f64) -> Option<f64> {
    if spec.kind != 0 || spec.x_log || spec.y_log {
        return None;
    }
    let (xr, yr) = (spec.x.max - spec.x.min, spec.y.max - spec.y.min);
    if xr <= 0.0 || yr <= 0.0 || (xr - yr).abs() > 1e-9 * xr.max(yr) {
        return None;
    }
    let mut h = w * 0.7;
    for _ in 0..6 {
        let size = eff_size(&Geo {
            id: String::new(),
            x: 0.0,
            y: 0.0,
            w,
            h,
            rot: 0.0,
            spec: spec.clone(),
        });
        let (ml, mt, mr, mb) = margins(spec, size);
        h = (w - ml - mr) + mt + mb;
    }
    Some(h)
}

/// Plot area (without label margins) of an x/y chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plot {
    pub px: f64,
    pub py: f64,
    pub pw: f64,
    pub ph: f64,
}

pub fn plot_of(d: &Geo) -> Option<Plot> {
    if d.spec.kind != 0 || d.spec.grid == 3 {
        return None;
    }
    let size = eff_size(d);
    let (ml, mt, mr, mb) = margins(&d.spec, size);
    let p = Plot {
        px: d.x + ml,
        py: d.y + mt,
        pw: d.w - ml - mr,
        ph: d.h - mt - mb,
    };
    (p.pw >= 20.0 && p.ph >= 20.0).then_some(p)
}

/// Page position of a linear diagram's time/amplitude value.
pub fn position_at(d: &Geo, time: f64, value: f64) -> Option<(f64, f64)> {
    let p = plot_of(d)?;
    Some(d.to_world(
        p.px + (time - d.spec.x.min) / (d.spec.x.max - d.spec.x.min) * p.pw,
        p.py + (d.spec.y.max - value) / (d.spec.y.max - d.spec.y.min) * p.ph,
    ))
}

/// Place a diagram so the fitted wave's time zero and amplitude scale coincide with the source ink.
pub fn capture_bounds(spec: &Spec, wave: crate::wave::Wave) -> crate::geom::Bounds {
    let wave = wave.left_to_right();
    let width = (spec.x.max - spec.x.min) * wave.period;
    let height = (spec.y.max - spec.y.min) * wave.amplitude;
    let left = wave.start + spec.x.min * wave.period;
    let top = wave.middle - spec.y.max * wave.amplitude;
    // Solve the label sizing rule with the margins included. Margins depend linearly on the label size.
    let (l, t, r, b) = margins(spec, 1.0);
    let label = spec.label_size.min(
        (width / (12.0 - l - r))
            .min(height / (9.0 - t - b))
            .max(4.0),
    );
    crate::geom::Bounds {
        l: left - l * label,
        t: top - t * label,
        r: left + width + r * label,
        b: top + height + b * label,
    }
}

/// Axis values (x, y) at a place on the page; `None` outside the plot area.
pub fn value_at(d: &Geo, wx: f64, wy: f64) -> Option<(f64, f64)> {
    let p = plot_of(d)?;
    let (x, y) = d.to_local(wx, wy);
    let (fx, fy) = ((x - p.px) / p.pw, 1.0 - (y - p.py) / p.ph);
    if !(-0.02..=1.02).contains(&fx) || !(-0.02..=1.02).contains(&fy) {
        return None;
    }
    let s = &d.spec;
    let ex = s.x.min + fx * (s.x.max - s.x.min);
    let ey = s.y.min + fy * (s.y.max - s.y.min);
    Some((
        if s.x_log { 10f64.powf(ex) } else { ex },
        if s.y_log { 10f64.powf(ey) } else { ey },
    ))
}

/// Finer snapping than the labels: step size divided by 5 (or 4, 2), as long as a sub-step
/// stays at least 2.5 points wide.
fn sub_step(step: f64, px_per_step: f64) -> f64 {
    let mant = step / 10f64.powf(step.log10().floor());
    let opts: &[i32] = if mant < 1.5 {
        &[10, 5, 2, 1]
    } else if mant < 3.0 {
        &[5, 4, 2, 1]
    } else if mant < 7.0 {
        &[5, 2, 1]
    } else {
        &[4, 2, 1]
    };
    let n = opts
        .iter()
        .copied()
        .find(|&n| px_per_step / n as f64 >= 2.5)
        .unwrap_or(1);
    step / n as f64
}

/// Snap points on a logarithmic axis (`e` = exponent): depending on the room per decade whole decades, 1-2-5,
/// 1 to 9 or, with plenty of room, additionally the E12 standard series.
fn snap_log(e: f64, px_per_decade: f64) -> f64 {
    let dec = e.floor();
    let ms: &[f64] = if px_per_decade < 45.0 {
        &[1.0]
    } else if px_per_decade < 90.0 {
        &[1.0, 2.0, 5.0]
    } else if px_per_decade < 220.0 {
        &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]
    } else {
        &[
            1.0, 1.2, 1.5, 1.8, 2.0, 2.2, 2.7, 3.0, 3.3, 3.9, 4.0, 4.7, 5.0, 5.6, 6.0, 6.8, 7.0,
            8.0, 8.2, 9.0,
        ]
    };
    let mut best = dec + 1.0;
    let mut bd = (e - best).abs();
    for m in ms {
        let c = dec + m.log10();
        if (e - c).abs() < bd {
            bd = (e - c).abs();
            best = c;
        }
    }
    best
}

fn half_up(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Snaps a point to the nearest grid value (sub-step of the step size, for log axes the series).
pub fn snap_point(d: &Geo, wx: f64, wy: f64) -> (f64, f64) {
    let Some(p) = plot_of(d) else {
        return (wx, wy);
    };
    let (x, y) = d.to_local(wx, wy);
    let s = &d.spec;
    let (mut nx, mut ny) = (x, y);
    let (xr, yr) = (s.x.max - s.x.min, s.y.max - s.y.min);
    if s.x_log {
        let e = s.x.min + (x - p.px) / p.pw * xr;
        let se = snap_log(e, p.pw / xr).clamp(s.x.min, s.x.max);
        nx = p.px + (se - s.x.min) / xr * p.pw;
    } else if s.x.step > 0.0 {
        let v = s.x.min + (x - p.px) / p.pw * xr;
        let st = sub_step(s.x.step, s.x.step / xr * p.pw);
        let sv = (half_up((v - s.x.min) / st) * st + s.x.min).clamp(s.x.min, s.x.max);
        nx = p.px + (sv - s.x.min) / xr * p.pw;
    }
    if s.y_log {
        let e = s.y.min + (1.0 - (y - p.py) / p.ph) * yr;
        let se = snap_log(e, p.ph / yr).clamp(s.y.min, s.y.max);
        ny = p.py + p.ph - (se - s.y.min) / yr * p.ph;
    } else if s.y.step > 0.0 {
        let v = s.y.min + (1.0 - (y - p.py) / p.ph) * yr;
        let st = sub_step(s.y.step, s.y.step / yr * p.ph);
        let sv = (half_up((v - s.y.min) / st) * st + s.y.min).clamp(s.y.min, s.y.max);
        ny = p.py + p.ph - (sv - s.y.min) / yr * p.ph;
    }
    d.to_world(nx, ny)
}

/// Builds the strokes from the chart (axes, grid, digits), rotated around the center if rotated.
/// Stroke IDs are called `<chart>-<number>`.
pub fn build(d: &Geo, glyphs: &Glyphs) -> Vec<Stroke> {
    let sp = &d.spec;
    let size = eff_size(d);
    let mut o = Out {
        prefix: d.id.clone(),
        list: Vec::new(),
        color: sp.color,
        grid_k: (size / sp.label_size).clamp(0.3, 1.0),
        plot_ink: (sp.signals.is_some() && sp.signal_look != 0)
            .then_some((sp.signal_seed, f64::from(sp.signal_look))),
    };
    let lw = 0.45f64.max(size * 0.09);
    let axis_w = 0.6f64.max(size * 0.12);
    if sp.kind == 1 {
        make_xyz(d, glyphs, &mut o, size, lw, axis_w);
    } else if let Some(signals) = &sp.signals {
        make_xy(d, &glyphs.for_signals(), &mut o, size, lw, axis_w);
        draw_signals(d, &mut o, signals, size);
    } else {
        make_xy(d, glyphs, &mut o, size, lw, axis_w);
    }
    let mut list = o.list;
    if d.rot != 0.0 {
        let (sn, c) = d.rot.sin_cos();
        let (cx, cy) = (d.cx(), d.cy());
        for st in &mut list {
            for p in st.p.as_chunks_mut::<3>().0 {
                let (dx, dy) = (p[0] - cx, p[1] - cy);
                p[0] = cx + dx * c - dy * sn;
                p[1] = cy + dx * sn + dy * c;
            }
        }
    }
    list
}

pub const SIGNAL_COLORS: [u32; signal::MAX_SIGNALS] = [
    0xff1769aa, 0xffcb3a31, 0xff11805a, 0xff8b48ad, 0xffa75c00, 0xff007f91, 0xffa03165, 0xff5f6b26,
];

pub const CORRELATION_COLOR: u32 = 0xff886022;

pub fn signal_color(spec: &Spec, index: usize) -> i64 {
    spec.traces.get(index).and_then(Option::as_ref).map_or_else(
        || SIGNAL_COLORS[index % SIGNAL_COLORS.len()] as i32 as i64,
        |trace| trace.color,
    )
}

fn draw_signals(d: &Geo, out: &mut Out, signals: &[Signal], size: f64) {
    let s = &d.spec;
    let Some(p) = plot_of(d) else {
        return;
    };
    if !s.accepts_signals() {
        return;
    }
    let world = |[t, y]: [f64; 2]| {
        [
            p.px + (t - s.x.min) / (s.x.max - s.x.min) * p.pw,
            p.py + (s.y.max - y) / (s.y.max - s.y.min) * p.ph,
        ]
    };
    let width = (size * 0.16).max(1.0);
    let draw_impulse = |out: &mut Out, t: f64, weight: f64, color: i64, width: f64| {
        if weight == 0.0 || !(s.x.min..=s.x.max).contains(&t) {
            return;
        }
        let Some([a, b]) = signal::clip_y([t, 0.0], [t, weight], s.y.min, s.y.max) else {
            return;
        };
        let ([x, start], [_, end]) = (world(a), world(b));
        out.line(x, start, x, end, width, Some(color));
        if b[1] == weight {
            let arrow = (end - start).abs().min(size * 0.7);
            let back = end + weight.signum() * arrow;
            out.poly(
                width,
                color,
                &[x - arrow * 0.42, back, x, end, x + arrow * 0.42, back],
            );
        }
    };
    let draw_path = |out: &mut Out, points: &[[f64; 2]], color: i64, width: f64| {
        let mut path = Vec::new();
        let mut last = None;
        for pair in points.windows(2) {
            let clip = signal::clip_y(pair[0], pair[1], s.y.min, s.y.max).and_then(|[a, b]| {
                let swap = |[t, y]: [f64; 2]| [y, t];
                signal::clip_y(swap(a), swap(b), s.x.min, s.x.max).map(|[a, b]| [swap(a), swap(b)])
            });
            if last.is_some() && clip.is_none_or(|[a, _]| Some(a) != last) {
                out.poly(width, color, &path);
                path.clear();
            }
            if let Some([a, b]) = clip {
                if path.is_empty() {
                    path.extend(world(a));
                }
                path.extend(world(b));
                last = Some(b);
            } else {
                last = None;
            }
        }
        if !path.is_empty() {
            out.poly(width, color, &path);
        }
    };
    let mut paths = Vec::new();
    let comparison = s
        .correlation
        .and_then(|mode| Some((mode, mode.shifted(signals)?)));
    for (index, signal) in signals
        .iter()
        .filter(|s| s.valid())
        .take(signal::MAX_SIGNALS)
        .enumerate()
    {
        let color = signal_color(s, index);
        let shifted = comparison
            .filter(|(mode, _)| mode.reference == index)
            .map(|(_, y)| y);
        let signal = shifted.unwrap_or(*signal);
        let preserved = s
            .traces
            .get(index)
            .and_then(Option::as_ref)
            .filter(|_| s.signal_look != 0)
            .and_then(|trace| Some((trace.width, trace.for_signal(signal)?)));
        if let Some((trace_width, points)) = preserved {
            let ink = out.plot_ink.take();
            draw_path(out, &points, color, trace_width);
            out.plot_ink = ink;
            if s.signal_look == 2 {
                draw_path(out, &points, color, trace_width * 0.48);
            }
            if s.signal_sum {
                paths.push(signal.points(s.x.min, s.x.max));
            }
            continue;
        }
        if signal.kind == signal::Kind::Dirac {
            draw_impulse(out, signal.delay, signal.impulse_weight(), color, width);
        } else {
            let points = signal.points(s.x.min, s.x.max);
            draw_path(out, &points, color, width);
            if s.signal_sum {
                paths.push(points);
            }
        }
    }
    if let Some((mode, _)) = comparison {
        if let Some((points, _)) = mode.product(signals) {
            let ink = out.plot_ink.take();
            draw_path(out, &points, CORRELATION_COLOR as i32 as i64, width * 0.82);
            out.plot_ink = ink;
        }
    } else if s.signal_sum && signals.len() > 1 {
        // Paint the result slightly thinner, so the individual colors remain visible where curves coincide.
        let sum = signal::sum_paths(paths.into_iter(), s.x.min, s.x.max);
        draw_path(out, &sum, s.color, width * 0.7);
        for (t, weight) in signal::sum_impulses(signals) {
            draw_impulse(out, t, weight, s.color, width * 0.7);
        }
    }
}

fn make_xy(d: &Geo, g: &Glyphs, o: &mut Out, size: f64, lw: f64, axis_w: f64) {
    let sp = &d.spec;
    let axes_only = sp.grid == 3;
    let (ml, mt, mr, mb) = margins(sp, size);
    let bode = sp.bode != 0 && !axes_only;
    let (px, py, pw, ph) = (d.x + ml, d.y + mt, d.w - ml - mr, d.h - mt - mb);
    if pw < 20.0 || ph < 20.0 {
        return;
    }
    let (xa, ya) = (sp.x, sp.y);
    let axis_ticks = |axis: Axis, step: f64| {
        let span = axis.max - axis.min;
        if sp.signals.is_some() && step > 0.0 && span / step <= 500.0 {
            // Tick multiples are tied to the time origin, not to the current viewport limits.
            let first = (axis.min / step - 1e-9).ceil() * step;
            if first > axis.max {
                Vec::new()
            } else {
                ticks(first, axis.max, step)
            }
        } else {
            ticks(axis.min, axis.max, step)
        }
    };
    let fx = |v: f64| px + frac(v, xa.min, xa.max, sp.x_log) * pw;
    let fy = |v: f64| py + ph - frac(v, ya.min, ya.max, sp.y_log) * ph;
    let x_axis_y = if !bode && !sp.y_log && ya.min < 0.0 && ya.max > 0.0 {
        fy(0.0)
    } else {
        py + ph
    };
    let y_axis_x = if !bode && !sp.x_log && xa.min < 0.0 && xa.max > 0.0 {
        fx(0.0)
    } else {
        px
    };
    let x_step_px = if sp.x_log {
        0.0
    } else {
        pw * xa.step / (xa.max - xa.min)
    };
    let y_step_px = if sp.y_log {
        0.0
    } else {
        ph * ya.step / (ya.max - ya.min)
    };
    let xm = if sp.x_log {
        1
    } else {
        stride(g, xa, pw, size, true)
    };
    let ym = if sp.y_log {
        1
    } else {
        stride(g, ya, ph, size, false)
    };
    let gxm = if x_step_px >= 5.0 { 1 } else { xm };
    let gym = if y_step_px >= 5.0 { 1 } else { ym };
    let txm = if x_step_px >= 3.0 { 1 } else { xm };
    let tym = if y_step_px >= 3.0 { 1 } else { ym };

    if bode {
        bode_grid(o, sp, (px, py, pw, ph), size, axis_w);
    } else if (1..=2).contains(&sp.grid) {
        let m = Some(GRID_MAIN);
        o.line(px, py, px + pw, py, 0.5, m);
        o.line(px + pw, py, px + pw, py + ph, 0.5, m);
        o.line(px + pw, py + ph, px, py + ph, 0.5, m);
        o.line(px, py + ph, px, py, 0.5, m);
        if sp.x_log {
            let minors = log_minors(pw / (xa.max - xa.min));
            for k in xa.min.floor() as i32..=xa.max.floor() as i32 {
                for mm in 1..=9 {
                    if mm != 1 && !minors.contains(&mm) {
                        continue;
                    }
                    let f = frac(mm as f64 * 10f64.powi(k), xa.min, xa.max, true);
                    if !(-0.001..=1.001).contains(&f) {
                        continue;
                    }
                    if mm == 1 {
                        o.line(px + f * pw, py, px + f * pw, py + ph, 0.7, m);
                    } else {
                        o.line(px + f * pw, py, px + f * pw, py + ph, 0.4, Some(GRID_LOG));
                    }
                }
            }
        } else {
            for (i, v) in axis_ticks(xa, xa.step).into_iter().enumerate() {
                if i % gxm == 0 {
                    o.line(fx(v), py, fx(v), py + ph, 0.6, m);
                }
            }
            if sp.grid >= 2 && x_step_px / 5.0 >= 4.0 {
                for v in axis_ticks(xa, xa.step / 5.0) {
                    o.line(fx(v), py, fx(v), py + ph, 0.3, Some(GRID_FINE));
                }
            }
        }
        if sp.y_log {
            let minors = log_minors(ph / (ya.max - ya.min));
            for k in ya.min.floor() as i32..=ya.max.floor() as i32 {
                for mm in 1..=9 {
                    if mm != 1 && !minors.contains(&mm) {
                        continue;
                    }
                    let f = frac(mm as f64 * 10f64.powi(k), ya.min, ya.max, true);
                    if !(-0.001..=1.001).contains(&f) {
                        continue;
                    }
                    let yy = py + ph - f * ph;
                    if mm == 1 {
                        o.line(px, yy, px + pw, yy, 0.7, m);
                    } else {
                        o.line(px, yy, px + pw, yy, 0.4, Some(GRID_LOG));
                    }
                }
            }
        } else {
            for (i, v) in axis_ticks(ya, ya.step).into_iter().enumerate() {
                if i % gym == 0 {
                    o.line(px, fy(v), px + pw, fy(v), 0.6, m);
                }
            }
            if sp.grid >= 2 && y_step_px / 5.0 >= 4.0 {
                for v in axis_ticks(ya, ya.step / 5.0) {
                    o.line(px, fy(v), px + pw, fy(v), 0.3, Some(GRID_FINE));
                }
            }
        }
    }

    if bode {
        let title = if sp.bode == 2 {
            "φ(jΩ) in °"
        } else {
            "|A(jΩ)| in dB"
        };
        let w = title_width(title, size);
        emit_title(
            o,
            title,
            (d.x + size * 1.3, py + (ph + w) / 2.0),
            size,
            lw,
            true,
        );
        let w = title_width("Ω", size * 1.1);
        emit_title(
            o,
            "Ω",
            (px + (pw - w) / 2.0, py + ph + size * 3.4),
            size * 1.1,
            lw,
            false,
        );
    } else {
        let ext = size * 0.8;
        o.line(px, x_axis_y, px + pw + ext, x_axis_y, axis_w, None);
        o.arrow(px + pw + ext, x_axis_y, 1.0, 0.0, size * 0.55, axis_w);
        o.line(y_axis_x, py + ph, y_axis_x, py - ext, axis_w, None);
        o.arrow(y_axis_x, py - ext, 0.0, -1.0, size * 0.55, axis_w);
        if sp.signals.is_some() {
            emit_title(
                o,
                "t",
                (px + pw + ext, x_axis_y + size * 1.2),
                size,
                lw,
                false,
            );
            emit_title(
                o,
                "x(t)",
                (y_axis_x + size * 0.4, py - ext + size * 0.6),
                size,
                lw,
                false,
            );
        }
    }

    if axes_only {
        return;
    }
    let tick = size * 0.28;
    if sp.x_log {
        for k in xa.min.ceil() as i32..=xa.max.floor() as i32 {
            let xx = px + frac(10f64.powi(k), xa.min, xa.max, true) * pw;
            o.line(xx, x_axis_y - tick, xx, x_axis_y + tick, axis_w * 0.8, None);
            // Bode: a little lower, clear of the lowest y number in the corner.
            let base = x_axis_y + tick + size * if bode { 1.45 } else { 1.15 };
            if bode && (-2..=3).contains(&k) {
                let s = crate::locale::decimal(&fixed(10f64.powi(k), (-k).max(0) as usize));
                g.emit(o, &s, xx - g.width(&s, size) / 2.0, base, size, lw);
            } else {
                let w = power_width(g, k, size);
                emit_power(g, o, k, xx - w / 2.0, base, size, lw);
            }
        }
    } else {
        for (i, v) in axis_ticks(xa, xa.step).into_iter().enumerate() {
            let xx = fx(v);
            if i % txm == 0 {
                o.line(xx, x_axis_y - tick, xx, x_axis_y + tick, axis_w * 0.8, None);
            }
            let zero = sp.signals.is_some() && v.abs() <= 1e-9 && !sp.y_log;
            if i % xm != 0 && !zero {
                continue;
            }
            let label = fmt(if zero { 0.0 } else { v }, xa.step);
            g.emit(
                o,
                &label,
                if zero {
                    xx - tick - size * 0.28 - g.width(&label, size)
                } else {
                    xx - g.width(&label, size) / 2.0
                },
                x_axis_y + tick + size * 1.15,
                size,
                lw,
            );
        }
    }
    if sp.y_log {
        for k in ya.min.ceil() as i32..=ya.max.floor() as i32 {
            let yy = py + ph - frac(10f64.powi(k), ya.min, ya.max, true) * ph;
            o.line(y_axis_x - tick, yy, y_axis_x + tick, yy, axis_w * 0.8, None);
            let w = power_width(g, k, size);
            emit_power(
                g,
                o,
                k,
                y_axis_x - tick - size * 0.35 - w,
                yy + size * 0.35,
                size,
                lw,
            );
        }
    } else {
        let x_has_zero = !sp.x_log && xa.min <= 0.0 && xa.max >= 0.0;
        for (i, v) in axis_ticks(ya, ya.step).into_iter().enumerate() {
            let yy = fy(v);
            if i % tym == 0 {
                o.line(y_axis_x - tick, yy, y_axis_x + tick, yy, axis_w * 0.8, None);
            }
            if i % ym != 0 || (v.abs() < 1e-9 && x_has_zero) {
                continue;
            }
            let s = y_label(sp, v, ya.step);
            g.emit(
                o,
                &s,
                y_axis_x - tick - size * 0.35 - g.width(&s, size),
                yy + size * 0.5,
                size,
                lw,
            );
        }
    }
}

/// Frame, dotted grid and 0 line of a Bode plot. Grid "coarse" shows the decades and labeled values,
/// "fine" also the lines within a decade and between the values.
fn bode_grid(
    o: &mut Out,
    sp: &Spec,
    (px, py, pw, ph): (f64, f64, f64, f64),
    size: f64,
    axis_w: f64,
) {
    let (xa, ya) = (sp.x, sp.y);
    let (right, bottom) = (px + pw, py + ph);
    let dot_w = 0.35f64.max(size * 0.07);
    let inside = |f: f64| f > 0.001 && f < 0.999;
    if (1..=2).contains(&sp.grid) {
        let fine = sp.grid == 2;
        if sp.x_log {
            let minors = log_minors(pw / (xa.max - xa.min));
            for k in xa.min.floor() as i32..=xa.max.floor() as i32 {
                for mm in 1..=9 {
                    if mm != 1 && !(fine && minors.contains(&mm)) {
                        continue;
                    }
                    let f = frac(f64::from(mm) * 10f64.powi(k), xa.min, xa.max, true);
                    if !inside(f) {
                        continue;
                    }
                    let x = px + f * pw;
                    if mm == 1 {
                        o.dotted(x, py, x, bottom, dot_w);
                    } else {
                        o.line(x, py, x, bottom, 0.3, Some(GRID_LOG));
                    }
                }
            }
        } else {
            for v in ticks(xa.min, xa.max, xa.step) {
                let f = frac(v, xa.min, xa.max, false);
                if inside(f) {
                    o.dotted(px + f * pw, py, px + f * pw, bottom, dot_w);
                }
            }
        }
        if !sp.y_log {
            if fine && ph * ya.step / (ya.max - ya.min) / 2.0 >= 8.0 {
                for v in ticks(ya.min, ya.max, ya.step / 2.0) {
                    let f = frac(v, ya.min, ya.max, false);
                    if inside(f) {
                        o.line(
                            px,
                            bottom - f * ph,
                            right,
                            bottom - f * ph,
                            0.3,
                            Some(GRID_LOG),
                        );
                    }
                }
            }
            for v in ticks(ya.min, ya.max, ya.step) {
                let f = frac(v, ya.min, ya.max, false);
                // The 0 line is drawn solid below.
                if inside(f) && v.abs() > 1e-9 {
                    o.dotted(px, bottom - f * ph, right, bottom - f * ph, dot_w);
                }
            }
        }
    }
    // The 0 dB (0°) line inside the frame stands out.
    if !sp.y_log {
        let f = frac(0.0, ya.min, ya.max, false);
        if inside(f) {
            o.line(
                px,
                bottom - f * ph,
                right,
                bottom - f * ph,
                axis_w * 0.5,
                None,
            );
        }
    }
    o.line(px, py, right, py, axis_w, None);
    o.line(right, py, right, bottom, axis_w, None);
    o.line(right, bottom, px, bottom, axis_w, None);
    o.line(px, bottom, px, py, axis_w, None);
}

// ---------- Axis titles of the Bode plot ----------

/// Pen strokes of a character as points.
type Lines = &'static [&'static [(f64, f64)]];

fn plot_digits() -> &'static [(char, f64, Lines)] {
    &[
        (
            '0',
            0.61,
            &[&[
                (0.32, 0.02),
                (0.16, 0.09),
                (0.08, 0.28),
                (0.05, 0.57),
                (0.10, 0.83),
                (0.23, 0.98),
                (0.40, 0.99),
                (0.53, 0.84),
                (0.57, 0.59),
                (0.55, 0.30),
                (0.46, 0.08),
                (0.32, 0.02),
            ]],
        ),
        ('1', 0.45, &[&[(0.06, 0.22), (0.28, 0.04), (0.28, 0.99)]]),
        (
            '2',
            0.60,
            &[&[
                (0.06, 0.19),
                (0.17, 0.06),
                (0.37, 0.02),
                (0.52, 0.13),
                (0.54, 0.31),
                (0.40, 0.51),
                (0.08, 0.88),
                (0.04, 0.98),
                (0.55, 0.98),
            ]],
        ),
        (
            '3',
            0.59,
            &[&[
                (0.07, 0.14),
                (0.23, 0.04),
                (0.41, 0.05),
                (0.52, 0.17),
                (0.49, 0.33),
                (0.35, 0.45),
                (0.23, 0.48),
                (0.43, 0.50),
                (0.55, 0.66),
                (0.52, 0.85),
                (0.40, 0.98),
                (0.20, 1.0),
                (0.06, 0.90),
            ]],
        ),
        (
            '4',
            0.65,
            &[
                &[(0.40, 0.04), (0.05, 0.64), (0.60, 0.64)],
                &[(0.44, 0.25), (0.44, 1.0)],
            ],
        ),
        (
            '5',
            0.60,
            &[&[
                (0.54, 0.05),
                (0.12, 0.05),
                (0.09, 0.47),
                (0.26, 0.41),
                (0.43, 0.45),
                (0.54, 0.58),
                (0.55, 0.77),
                (0.46, 0.93),
                (0.28, 0.99),
                (0.09, 0.91),
            ]],
        ),
        (
            '6',
            0.60,
            &[&[
                (0.49, 0.05),
                (0.29, 0.09),
                (0.14, 0.29),
                (0.07, 0.51),
                (0.08, 0.78),
                (0.19, 0.95),
                (0.36, 0.99),
                (0.51, 0.91),
                (0.56, 0.73),
                (0.51, 0.55),
                (0.37, 0.46),
                (0.20, 0.49),
                (0.08, 0.61),
            ]],
        ),
        (
            '7',
            0.57,
            &[&[(0.03, 0.06), (0.54, 0.06), (0.33, 0.48), (0.19, 0.98)]],
        ),
        (
            '8',
            0.60,
            &[&[
                (0.32, 0.48),
                (0.48, 0.31),
                (0.52, 0.15),
                (0.42, 0.04),
                (0.23, 0.02),
                (0.10, 0.12),
                (0.10, 0.28),
                (0.25, 0.44),
                (0.47, 0.58),
                (0.55, 0.76),
                (0.49, 0.92),
                (0.31, 0.99),
                (0.13, 0.93),
                (0.06, 0.78),
                (0.12, 0.60),
                (0.32, 0.48),
            ]],
        ),
        (
            '9',
            0.60,
            &[&[
                (0.53, 0.39),
                (0.40, 0.50),
                (0.22, 0.51),
                (0.08, 0.39),
                (0.06, 0.22),
                (0.16, 0.06),
                (0.35, 0.02),
                (0.49, 0.11),
                (0.55, 0.34),
                (0.49, 0.65),
                (0.34, 0.87),
                (0.16, 0.98),
            ]],
        ),
        ('-', 0.49, &[&[(0.04, 0.50), (0.44, 0.49)]]),
        (',', 0.20, &[&[(0.16, 0.90), (0.07, 1.13)]]),
        ('.', 0.20, &[&[(0.09, 0.98), (0.12, 1.0)]]),
    ]
}

/// Single-stroke handwriting for the titles: digit height 1, y = 0 top edge, y = 1 baseline.
fn title_glyph(c: char) -> Option<(f64, Lines)> {
    Some(match c {
        '|' => (0.12, &[&[(0.07, -0.15), (0.06, 0.5), (0.05, 1.2)]]),
        '(' => (
            0.28,
            &[&[
                (0.26, -0.12),
                (0.09, 0.18),
                (0.03, 0.55),
                (0.08, 0.92),
                (0.22, 1.18),
            ]],
        ),
        ')' => (
            0.28,
            &[&[
                (0.04, -0.12),
                (0.19, 0.18),
                (0.25, 0.55),
                (0.20, 0.92),
                (0.06, 1.18),
            ]],
        ),
        'A' => (
            0.74,
            &[
                &[(0.01, 1.0), (0.36, 0.0), (0.71, 1.0)],
                &[(0.15, 0.65), (0.58, 0.65)],
            ],
        ),
        'j' => (
            0.36,
            &[
                &[
                    (0.28, 0.36),
                    (0.26, 0.70),
                    (0.22, 1.08),
                    (0.12, 1.28),
                    (0.0, 1.22),
                ],
                &[(0.31, 0.08), (0.32, 0.13)],
            ],
        ),
        'Ω' => (
            0.74,
            &[&[
                (0.02, 0.98),
                (0.24, 0.97),
                (0.23, 0.84),
                (0.09, 0.64),
                (0.08, 0.34),
                (0.20, 0.10),
                (0.38, 0.01),
                (0.56, 0.10),
                (0.68, 0.34),
                (0.67, 0.64),
                (0.52, 0.84),
                (0.51, 0.97),
                (0.73, 0.98),
            ]],
        ),
        't' => (
            0.40,
            &[
                &[(0.24, 0.10), (0.15, 0.85), (0.19, 1.0), (0.36, 0.91)],
                &[(0.04, 0.42), (0.4, 0.42)],
            ],
        ),
        'x' => (
            0.44,
            &[&[(0.05, 0.39), (0.39, 1.0)], &[(0.36, 0.39), (0.03, 1.0)]],
        ),
        'i' => (
            0.14,
            &[&[(0.07, 0.38), (0.06, 1.0)], &[(0.08, 0.10), (0.09, 0.15)]],
        ),
        'n' => (
            0.48,
            &[
                &[(0.05, 0.38), (0.04, 1.0)],
                &[
                    (0.05, 0.62),
                    (0.20, 0.42),
                    (0.37, 0.40),
                    (0.43, 0.58),
                    (0.42, 1.0),
                ],
            ],
        ),
        'd' => (
            0.52,
            &[
                &[
                    (0.42, 0.52),
                    (0.24, 0.40),
                    (0.08, 0.52),
                    (0.02, 0.74),
                    (0.10, 0.96),
                    (0.26, 0.98),
                    (0.42, 0.82),
                ],
                &[(0.46, 0.0), (0.43, 0.50), (0.42, 1.0)],
            ],
        ),
        'B' => (
            0.56,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[
                    (0.06, 0.02),
                    (0.32, 0.01),
                    (0.45, 0.14),
                    (0.39, 0.37),
                    (0.07, 0.48),
                    (0.40, 0.50),
                    (0.52, 0.70),
                    (0.42, 0.93),
                    (0.05, 1.0),
                ],
            ],
        ),
        'φ' => (
            0.66,
            &[
                &[
                    (0.32, 0.40),
                    (0.12, 0.50),
                    (0.03, 0.70),
                    (0.14, 0.92),
                    (0.32, 0.97),
                    (0.52, 0.86),
                    (0.62, 0.64),
                    (0.52, 0.44),
                    (0.32, 0.40),
                ],
                &[(0.40, 0.12), (0.32, 0.70), (0.25, 1.28)],
            ],
        ),
        '°' => (
            0.28,
            &[&[
                (0.15, 0.0),
                (0.04, 0.09),
                (0.07, 0.23),
                (0.20, 0.24),
                (0.26, 0.11),
                (0.15, 0.0),
            ]],
        ),
        _ => return None,
    })
}

fn title_width(text: &str, size: f64) -> f64 {
    let mut w = 0.0;
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            w += GAP * size;
        }
        w += title_glyph(c).map_or(0.5, |g| g.0) * size;
    }
    w
}

/// Writes a title from `at` (left end of the baseline); `up` runs it from the bottom upward.
fn emit_title(o: &mut Out, text: &str, at: (f64, f64), size: f64, lw: f64, up: bool) {
    let mut cx = 0.0;
    for c in text.chars() {
        let g = title_glyph(c);
        if let Some((_, strokes)) = g {
            for st in strokes {
                let pts: Vec<f64> = st
                    .iter()
                    .flat_map(|&(x, y)| {
                        let (u, v) = (cx + x * size, (y - 1.0) * size);
                        if up {
                            [at.0 + v, at.1 - u, 0.5]
                        } else {
                            [at.0 + u, at.1 + v, 0.5]
                        }
                    })
                    .collect();
                o.push(o.color, lw, pts);
            }
        }
        cx += g.map_or(0.5, |g| g.0) * size + GAP * size;
    }
}

fn make_xyz(d: &Geo, g: &Glyphs, o: &mut Out, size: f64, lw: f64, axis_w: f64) {
    let sp = &d.spec;
    let px = d.x + size * 3.6;
    let py = d.y + size * 1.1;
    let pw = d.w - size * 3.6 - size * 1.6;
    let ph = d.h - size * 1.1 - size * 0.8;
    if pw < 40.0 || ph < 40.0 {
        return;
    }
    let zl = 0.30 * pw.min(ph);
    let (zdx, zdy) = (-zl, 0.75 * zl);
    let ox = px + zl;
    let oy = py + ph - zdy - size * 1.6;
    let x_len = pw - zl;
    let y_len = oy - py - size * 0.4;
    let ext = size * 0.8;
    let tick = size * 0.28;
    let (xa, ya, za) = (sp.x, sp.y, sp.z);
    let skip = |i: usize, v: f64| i == 0 && v.abs() < 1e-9;

    if sp.help_grid && sp.grid != 3 {
        let gx = stride(g, xa, x_len, size, true);
        let gy = stride(g, ya, y_len, size, false);
        let gz = stride(g, za, zdy, size, false);
        let (gw, f) = (0.3, Some(GRID_FINE));
        for (i, v) in ticks(xa.min, xa.max, xa.step).into_iter().enumerate() {
            if i % gx != 0 || skip(i, v) {
                continue;
            }
            let xx = ox + frac(v, xa.min, xa.max, false) * x_len;
            o.line(xx, oy, xx, oy - y_len, gw, f);
            o.line(xx, oy, xx + zdx, oy + zdy, gw, f);
        }
        for (i, v) in ticks(ya.min, ya.max, ya.step).into_iter().enumerate() {
            if i % gy != 0 || skip(i, v) {
                continue;
            }
            let yy = oy - frac(v, ya.min, ya.max, false) * y_len;
            o.line(ox, yy, ox + x_len, yy, gw, f);
            o.line(ox, yy, ox + zdx, yy + zdy, gw, f);
        }
        for (i, v) in ticks(za.min, za.max, za.step).into_iter().enumerate() {
            if i % gz != 0 || skip(i, v) {
                continue;
            }
            let fr = frac(v, za.min, za.max, false);
            let (zx, zy) = (ox + zdx * fr, oy + zdy * fr);
            o.line(zx, zy, zx + x_len, zy, gw, f);
            o.line(zx, zy, zx, zy - y_len, gw, f);
        }
    }

    o.line(ox, oy, ox + x_len + ext, oy, axis_w, None);
    o.arrow(ox + x_len + ext, oy, 1.0, 0.0, size * 0.55, axis_w);
    o.line(ox, oy, ox, oy - y_len - ext, axis_w, None);
    o.arrow(ox, oy - y_len - ext, 0.0, -1.0, size * 0.55, axis_w);
    let zn = zdx.hypot(zdy);
    let (zex, zey) = (ox + zdx * 1.12, oy + zdy * 1.12);
    o.line(ox, oy, zex, zey, axis_w, None);
    o.arrow(zex, zey, zdx / zn, zdy / zn, size * 0.55, axis_w);

    if sp.grid == 3 {
        return;
    }
    let xm = stride(g, xa, x_len, size, true);
    let ym = stride(g, ya, y_len, size, false);
    let zm = stride(g, za, zdy, size, false);
    for (i, v) in ticks(xa.min, xa.max, xa.step).into_iter().enumerate() {
        if i % xm != 0 {
            continue;
        }
        let xx = ox + frac(v, xa.min, xa.max, false) * x_len;
        o.line(xx, oy - tick, xx, oy + tick, axis_w * 0.8, None);
        let s = fmt(v, xa.step);
        g.emit(
            o,
            &s,
            xx - g.width(&s, size) / 2.0,
            oy + tick + size * 1.15,
            size,
            lw,
        );
    }
    for (i, v) in ticks(ya.min, ya.max, ya.step).into_iter().enumerate() {
        if i % ym != 0 || skip(i, v) {
            continue;
        }
        let yy = oy - frac(v, ya.min, ya.max, false) * y_len;
        o.line(ox - tick, yy, ox + tick, yy, axis_w * 0.8, None);
        let s = fmt(v, ya.step);
        g.emit(
            o,
            &s,
            ox - tick - size * 0.35 - g.width(&s, size),
            yy + size * 0.5,
            size,
            lw,
        );
    }
    for (i, v) in ticks(za.min, za.max, za.step).into_iter().enumerate() {
        if i % zm != 0 || skip(i, v) {
            continue;
        }
        let fr = frac(v, za.min, za.max, false);
        let (tx, ty) = (ox + zdx * fr, oy + zdy * fr);
        o.line(tx - tick, ty, tx + tick, ty, axis_w * 0.8, None);
        let s = fmt(v, za.step);
        g.emit(
            o,
            &s,
            tx - tick - size * 0.35 - g.width(&s, size),
            ty + size * 0.5,
            size,
            lw,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_diagram_avoids_writing_already_on_the_page() {
        use crate::geom::Bounds;
        let text = Bounds {
            l: 100.0,
            t: 100.0,
            r: 500.0,
            b: 400.0,
        };
        // Free: stays where it is.
        assert_eq!(
            free_spot((100.0, 500.0), (400.0, 280.0), (595.0, 842.0), &[text]),
            (100.0, 500.0)
        );
        // Occupied: moves aside without touching the writing.
        let (x, y) = free_spot((100.0, 150.0), (400.0, 280.0), (595.0, 842.0), &[text]);
        assert!(x + 400.0 <= text.l || x >= text.r || y + 280.0 <= text.t || y >= text.b);
        assert!(x >= 0.0 && y >= 0.0 && x + 400.0 <= 595.0 && y + 280.0 <= 842.0);
        // No room anywhere: stays at the desired place.
        let all = Bounds {
            l: 0.0,
            t: 0.0,
            r: 595.0,
            b: 842.0,
        };
        assert_eq!(
            free_spot((100.0, 150.0), (400.0, 280.0), (595.0, 842.0), &[all]),
            (100.0, 150.0)
        );
    }

    fn glyphs() -> Glyphs {
        // Every character: a vertical stroke, width 0.5.
        Glyphs::new(
            CHARS
                .chars()
                .map(|c| {
                    (
                        c,
                        Glyph {
                            width: 0.5,
                            strokes: vec![vec![0.25, 0.0, 0.25, 1.0]],
                        },
                    )
                })
                .collect(),
        )
    }

    fn geo(spec: Spec) -> Geo {
        Geo {
            id: "d".into(),
            x: 100.0,
            y: 50.0,
            w: 300.0,
            h: 200.0,
            rot: 0.0,
            spec,
        }
    }

    #[test]
    fn numbers_format_like_java_with_commas() {
        assert_eq!(fixed(0.125, 2), "0.13");
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(-1.005, 2), "-1.01");
        assert_eq!(fixed(1234.5678, 1), "1234.6");
        assert_eq!(fixed(0.0004, 3), "0.000");
        assert_eq!(fixed(0.02, 3), "0.020");
        assert_eq!(fixed(9.9996, 3), "10.000");
        assert_eq!(fmt(2.0, 1.0), "2");
        assert_eq!(fmt(0.5, 0.5), "0,5");
        assert_eq!(fmt(-0.0001, 0.5), "0,0");
        assert_eq!(fmt(-0.0, 1.0), "0");
        assert_eq!(fmt(0.25, 0.05), "0,25");
        assert_eq!(format(3.0, 10.0), "3");
        assert_eq!(format_axis(0.02, 1.0, true), "0,02");
        assert_eq!(format_axis(2.5e4, 1.0, true), "25000");
        assert_eq!(format_axis(2.5e5, 1.0, true), "2,5e5");
        assert_eq!(format_axis(1e5, 1.0, true), "1e5");
        assert_eq!(format_axis(1.5e-4, 1.0, true), "1,5e-4");
        assert_eq!(format_axis(0.0, 1.0, true), "0");
        assert_eq!(format_axis(100.0, 1.0, true), "100");
    }

    #[test]
    fn spec_reads_defaults_and_roundtrips_unknown_keys() {
        let s = Spec::from_map(&Map::new());
        assert_eq!(s, Spec::default());
        let mut m = Map::new();
        m.insert("zukunft".into(), 1.into());
        let mut spec = Spec {
            x_log: true,
            help_grid: true,
            ..Spec::default()
        };
        spec.write_into(&mut m);
        assert_eq!(m["zukunft"], 1);
        assert_eq!(Spec::from_map(&m), spec);
        spec.help_grid = false;
        spec.write_into(&mut m);
        assert!(!m.contains_key("hg"));
    }

    #[test]
    fn glyph_store_roundtrips_and_normalizes() {
        let g = glyphs();
        assert!(g.ready() && g.has('-'));
        assert_eq!(Glyphs::from_json(&g.to_json()), g);
        assert!(!Glyphs::from_json("kaputt").ready());
        let stroke = vec![vec![10.0, 100.0, 0.5, 20.0, 120.0, 0.5, 10.0, 140.0, 0.5]];
        let n = Glyphs::normalize('3', &stroke, 20.0).unwrap();
        assert!((n.width - 0.25).abs() < 1e-9);
        assert_eq!(n.strokes[0][1], 0.0);
        assert!((n.strokes[0][5] - 1.0).abs() < 1e-9);
        // Minus needs the reference height and lies at 0.55.
        let minus = vec![vec![0.0, 50.0, 0.5, 10.0, 50.0, 0.5]];
        assert!(Glyphs::normalize('-', &minus, 0.0).is_none());
        let m = Glyphs::normalize('-', &minus, 20.0).unwrap();
        assert!((m.strokes[0][1] - 0.55).abs() < 1e-9);
        assert!(
            Glyphs::normalize('3', &[vec![0.0, 0.0, 0.5, 5.0, 5.0, 0.5]], 20.0).is_none(),
            "zu niedrig"
        );
        assert!(Glyphs::normalize('3', &[], 20.0).is_none());
        assert!((g.width("12", 10.0) - (5.0 + 1.6 + 5.0)).abs() < 1e-9);
    }

    #[test]
    fn xy_diagram_has_axes_grid_and_numbers() {
        let g = glyphs();
        let d = geo(Spec::default());
        let strokes = build(&d, &g);
        assert!(strokes.len() > 40, "{}", strokes.len());
        assert!(strokes
            .iter()
            .all(|s| s.p.len() % 3 == 0 && s.id.starts_with("d-")));
        let ids: std::collections::HashSet<_> = strokes.iter().map(|s| &s.id).collect();
        assert_eq!(ids.len(), strokes.len(), "Kennungen eindeutig");
        let grid = strokes.iter().filter(|s| s.c == GRID_MAIN).count();
        assert!(grid >= 4 + 2 * 11, "{grid}");
        let ink = strokes.iter().filter(|s| s.c == DEFAULT_COLOR).count();
        assert!(ink > 20);
        // Without grid and axes only: fewer strokes.
        let axes = build(
            &geo(Spec {
                grid: 3,
                ..Spec::default()
            }),
            &g,
        );
        assert_eq!(axes.len(), 6);
        let none = build(
            &geo(Spec {
                grid: 0,
                ..Spec::default()
            }),
            &g,
        );
        assert!(none.iter().all(|s| s.c == DEFAULT_COLOR) && none.len() < strokes.len());
        // Without a digit set only axes, ticks and grid are created.
        assert!(build(&d, &Glyphs::default()).len() < strokes.len());
    }

    #[test]
    fn the_gauss_plane_preset_is_square_and_crosses_at_zero() {
        let sp = Spec::gauss_plane();
        assert_eq!(
            (sp.x.min, sp.x.max, sp.y.min, sp.y.max),
            (-5.0, 5.0, -5.0, 5.0)
        );
        assert_eq!(sp.kind, 0);
        // Equal ranges: height such that both axes are scaled equally.
        let h = equal_scale_height(&sp, 400.0).expect("quadratisch skaliert");
        assert!(h > 300.0 && h < 450.0, "{h}");
    }

    #[test]
    fn a_bode_plot_is_an_empty_frame_with_straight_dotted_grid_and_titles() {
        let g = glyphs();
        for spec in [Spec::bode_magnitude(), Spec::bode_phase()] {
            let d = geo(spec.clone());
            let strokes = build(&d, &g);
            let p = plot_of(&d).unwrap();
            // Dotted grid lines are straight and run across the whole plot area.
            let dotted: Vec<_> = strokes.iter().filter(|s| s.d == Some(2)).collect();
            assert!(dotted.len() >= 4, "{}", dotted.len());
            assert!(dotted.iter().all(|s| s.p.len() == 6
                && ((s.p[0] - s.p[3]).abs() < 1e-9 || (s.p[1] - s.p[4]).abs() < 1e-9)));
            // Nothing leaves the chart, titles included.
            assert!(strokes
                .iter()
                .flat_map(|s| s.p.as_chunks::<3>().0)
                .all(|q| { q[0] >= d.x && q[0] <= d.x + d.w && q[1] >= d.y && q[1] <= d.y + d.h }));
            // Values are read in the same plot area.
            let (vx, vy) = value_at(&d, p.px, p.py).unwrap();
            assert!((vx - 0.1).abs() < 1e-9 && (vy - spec.y.max).abs() < 1e-9);
            let mut map = Map::new();
            spec.write_into(&mut map);
            assert_eq!(Spec::from_map(&map), spec);
        }
        for c in "|A(jΩ)indBφ°".chars() {
            assert!(title_glyph(c).is_some(), "{c}");
        }
    }

    #[test]
    fn log_axes_use_decades_and_powers() {
        let g = glyphs();
        let spec = Spec {
            x: Axis {
                min: 0.0,
                max: 4.0,
                step: 1.0,
            },
            y: Axis {
                min: -1.0,
                max: 2.0,
                step: 1.0,
            },
            x_log: true,
            y_log: true,
            grid: 2,
            ..Spec::default()
        };
        let s = build(&geo(spec), &g);
        let minor = s.iter().filter(|s| s.c == GRID_LOG).count();
        assert!(minor > 0);
        assert!(s.len() > 30);
    }

    #[test]
    fn xyz_diagram_and_rotation() {
        let g = glyphs();
        let spec = Spec {
            kind: 1,
            help_grid: true,
            ..Spec::default()
        };
        let flat = build(&geo(spec.clone()), &g);
        assert!(flat.len() > 30);
        let mut rotated = geo(spec);
        rotated.rot = std::f64::consts::FRAC_PI_2;
        let turned = build(&rotated, &g);
        assert_eq!(turned.len(), flat.len());
        // Rotation by 90° around the center: (dx, dy) → (-dy, dx).
        let (cx, cy) = (rotated.cx(), rotated.cy());
        let (a, b) = (&flat[0].p, &turned[0].p);
        assert!(
            (b[0] - (cx - (a[1] - cy))).abs() < 1e-6 && (b[1] - (cy + (a[0] - cx))).abs() < 1e-6
        );
        // Charts that are too small stay empty.
        let mut tiny = geo(Spec {
            kind: 1,
            ..Spec::default()
        });
        tiny.w = 40.0;
        tiny.h = 40.0;
        assert!(build(&tiny, &g).len() < 10);
    }

    #[test]
    fn values_and_snapping_follow_the_plot_area() {
        let d = geo(Spec::default());
        let p = plot_of(&d).unwrap();
        let (v, w) = value_at(&d, p.px + p.pw / 2.0, p.py + p.ph / 4.0).unwrap();
        assert!((v - 5.0).abs() < 1e-9 && (w - 7.5).abs() < 1e-9);
        assert!(value_at(&d, p.px - 50.0, p.py).is_none());
        assert!(plot_of(&geo(Spec {
            grid: 3,
            ..Spec::default()
        }))
        .is_none());
        // Snapping: a point just beside the 3 lands on a sub-step.
        let near3 = p.px + p.pw * 0.31;
        let (sx, _) = snap_point(&d, near3, p.py + p.ph / 2.0);
        let val = (sx - p.px) / p.pw * 10.0;
        assert!(
            ((val * 10.0).round() / 10.0 - val).abs() < 1e-9
                || (val * 5.0 - (val * 5.0).round()).abs() < 1e-9,
            "{val}"
        );
        // Rotated chart: round trip world ↔ local.
        let mut r = d.clone();
        r.rot = 0.7;
        let (lx, ly) = r.to_local(123.0, 77.0);
        let (wx, wy) = r.to_world(lx, ly);
        assert!((wx - 123.0).abs() < 1e-9 && (wy - 77.0).abs() < 1e-9);
        // Log axis snaps to decades when there is little room.
        let log = geo(Spec {
            x: Axis {
                min: 0.0,
                max: 6.0,
                step: 1.0,
            },
            x_log: true,
            ..Spec::default()
        });
        let pl = plot_of(&log).unwrap();
        let (sx, _) = snap_point(&log, pl.px + pl.pw * 0.34, pl.py);
        let e = (sx - pl.px) / pl.pw * 6.0;
        assert!((e - e.round()).abs() < 1e-9 || pl.pw / 6.0 >= 45.0);
    }

    #[test]
    fn equal_scale_makes_the_plot_square() {
        let spec = Spec {
            y: Axis {
                min: 0.0,
                max: 10.0,
                step: 1.0,
            },
            ..Spec::default()
        };
        let h = equal_scale_height(&spec, 300.0).unwrap();
        let d = Geo {
            id: "e".into(),
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h,
            rot: 0.0,
            spec,
        };
        let p = plot_of(&d).unwrap();
        assert!((p.pw - p.ph).abs() < 0.5, "{} {}", p.pw, p.ph);
        assert!(equal_scale_height(
            &Spec {
                kind: 1,
                ..Spec::default()
            },
            300.0
        )
        .is_none());
        assert!(equal_scale_height(
            &Spec {
                y: Axis {
                    min: 0.0,
                    max: 5.0,
                    step: 1.0
                },
                ..Spec::default()
            },
            300.0
        )
        .is_none());
        assert!(equal_scale_height(
            &Spec {
                x_log: true,
                ..Spec::default()
            },
            300.0
        )
        .is_none());
    }

    #[test]
    fn the_white_background_is_the_default_and_round_trips_as_transparent() {
        let mut map = Map::new();
        Spec::default().write_into(&mut map);
        assert!(
            !map.contains_key("tr"),
            "Standard: weisser Grund, kein Schlüssel"
        );
        assert!(!Spec::from_map(&map).transparent);
        let spec = Spec {
            transparent: true,
            ..Spec::default()
        };
        spec.write_into(&mut map);
        assert_eq!(map.get("tr"), Some(&Value::Bool(true)));
        assert!(Spec::from_map(&map).transparent);
        Spec::default().write_into(&mut map);
        assert!(!map.contains_key("tr"));
    }
}
