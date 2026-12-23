//! Function charts (xy and xyz coordinate systems) with handwritten digits, ported from the legacy Android
//! `Glyphs.kt` (`Glyphs`, `DiagramBuilder`). A chart becomes ordinary strokes (axes, grid, digits)
//! that the host draws like handwriting. The host holds the cache; the pure geometry is here.

pub mod integral;
pub mod region;
pub mod study;
use crate::model::{Diagram, Stroke};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const GRID_MAIN: i64 = 0xFFCDD3DAu32 as i32 as i64;
const GRID_FINE: i64 = 0xFFE6E9EDu32 as i32 as i64;
const GRID_LOG: i64 = 0xFFDADFE4u32 as i32 as i64;
pub(crate) const DEFAULT_COLOR: i64 = 0xFF1A1A1Au32 as i32 as i64;
const POLE_COLOR: i64 = 0xFFCB3A31u32 as i32 as i64;
const ZERO_COLOR: i64 = 0xFF1769AAu32 as i32 as i64;
const UNIT_CIRCLE_COLOR: i64 = 0xFF6B7280u32 as i32 as i64;
/// Original recording page. Existing glyphJson entries stay valid.
pub const CHARS: &str = "0123456789-,";
/// Short pages keep the writing field within reach on a tablet.
pub const GLYPH_PAGES: &[&str] = &[
    CHARS,
    "jJtxyzkfsnωπ",
    "αβγδεζηθικλμ",
    "νξοπρστυφχψω",
    "ΓΔΘΛΞΠΣΦΨΩ",
    "∫∮∑∏√∞∂∇±×÷",
    "∬∭∯∰∈∉≠≤≥≈∝",
    "+=/()[]|<>°·",
    "abcdefghijklm",
    "nopqrstuvwxyz",
    "ABCDEFGHIJKLM",
    "NOPQRSTUVWXYZ",
];
pub(crate) const GAP: f64 = 0.16;
/// Size of an index (`x₁`) beside its letter.
const LOWERED: f64 = 0.62;

/// High-level category of a chart, used by adaptive toolbars and domain transforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartRole {
    UnitCircle,
    Spectrum,
    Discrete,
    Bode,
    Signal,
    Function,
}

/// Settings of a chart (`s` in the `g` element). On logarithmic axes min and max are exponents.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// 0 = xy, 1 = xyz.
    pub kind: i64,
    pub study: study::Study,
    pub region: region::Region,
    pub integral: Option<integral::Plot>,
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
    /// Hand-drawn axes, ticks and arrows (key `sk`, like a shape's `sketch`): seed and roughness. Older versions draw
    /// them straight.
    pub sketch: Option<(u32, f64)>,
    /// Names at the ends of the x and y axes (keys `xn`, `yn`), written in the built-in handwriting.
    pub x_name: String,
    pub y_name: String,
    /// Hide numeric labels on the x axis (key `hx`); ticks and custom marks remain.
    pub hide_x_nums: bool,
    /// Hide numeric labels on the y axis (key `hy`); ticks remain.
    pub hide_y_nums: bool,
    /// The axis names are not drawn (`hxn`, `hyn`): the user wrote their own at the arrow tips (2026-12-19).
    pub hide_x_name: bool,
    pub hide_y_name: bool,
    /// Format x-axis ticks as symbolic multiples of π (key `xp`), e.g. `-π`, `-π/2`, `0`, `π/2`, `π`.
    pub x_pi: bool,
    /// Draw the unit circle `|z| = 1` around the origin (key `uc`), for LTI z-plane pole-zero plots.
    pub unit_circle: bool,
    /// Poles `×` in complex coordinates `[re, im]` (key `poles`).
    pub poles: Vec<[f64; 2]>,
    /// Zeros `○` in complex coordinates `[re, im]` (key `zeros`).
    pub zeros: Vec<[f64; 2]>,
    /// Custom symbolic marks `(axis_x, label)` along the x axis (key `xm`), e.g. `-fc`, `fs/2`.
    pub x_marks: Vec<(f64, String)>,
    /// A typed transfer function (key `tf`, 2026-12-17), e.g. `10^3·s/(s^2+100s+10^6)` in an s-plane or Bode chart
    /// or `(z+1)/(z-0.5)` in a z-plane; its poles and zeros are in `poles`/`zeros`, the gain is kept here. Older
    /// versions ignore it.
    pub tf: String,
    /// The formulas of the curves are written beside the chart (key `fp`), as part of the drawing (`chart_legend`).
    pub formulas: bool,
    /// Where they start, as an offset in page points from the chart's top right corner (key `fpa`); absent:
    /// right beside it. Moving the chart takes them along.
    pub formulas_at: Option<[f64; 2]>,
    /// Font size of the formulas in page points (key `fps`), when the user scaled them.
    pub formulas_size: Option<f64>,
    /// What is written there (key `fpr`): derived from the curves, recomputed by the editor (`chart_legend`).
    pub legend: Vec<crate::chart_legend::Row>,
    /// Where the app put the formulas itself (key `fpo`), as `formulas_at`; the user's own place wins.
    pub formulas_auto: Option<[f64; 3]>,
    /// Printed lettering (numbers, names, formulas) instead of handwriting (key `pr`).
    pub print: bool,
    /// Also the transform pair of every curve from the correspondence table (key `fpp`).
    pub formula_pairs: bool,
    /// How the result of a transform is found by hand, step by step (key `wy`, [`crate::solution`]).
    pub way: Vec<crate::solution::Step>,
    /// The steps are written with the formulas beside the chart (key `wyo`).
    pub way_on: bool,
    /// Numbers that stand aside for a curve ([`crate::chart_numbers`]); derived, never chosen by the user.
    pub nudged: Vec<Nudge>,
    /// Rows shown (faintly) only while the chart is being worked on (key `fph`): curve or area ids, or
    /// `<id>#area` for a curve's integral.
    pub formulas_hidden: Vec<String>,
    /// A phasor plane (key `ph`, 2026-12-19): a complex plane that holds phasors, not poles and zeros, so it keeps
    /// its own bar and names even when its arrows are erased. Older versions show a complex plane.
    pub phasor: bool,
    /// Made by a transform from another chart and following it (key `ln`, `chart_link`); `None` for a chart of its
    /// own or a frozen result.
    pub link: Option<crate::chart_link::Link>,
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
            study: Default::default(),
            region: Default::default(),
            integral: None,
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
            sketch: None,
            x_name: String::new(),
            y_name: String::new(),
            hide_x_nums: false,
            hide_y_nums: false,
            hide_x_name: false,
            hide_y_name: false,
            x_pi: false,
            unit_circle: false,
            poles: Vec::new(),
            zeros: Vec::new(),
            x_marks: Vec::new(),
            tf: String::new(),
            formulas: false,
            formulas_at: None,
            formulas_size: None,
            legend: Vec::new(),
            formulas_auto: None,
            print: false,
            formula_pairs: false,
            way: Vec::new(),
            way_on: false,
            nudged: Vec::new(),
            formulas_hidden: Vec::new(),
            phasor: false,
            link: None,
        }
    }
}

impl Spec {
    /// Preset "Gaußsche Zahlenebene" (complex plane): x (Re) and y axis (Im) from −5 to 5, step 1. The axes cross at
    /// the origin, equal ranges give equal scales (`equal_scale_height`), hence square. Like every other chart it is
    /// transparent without a grid (user test 2026-12-18: the white box with a grid looked like a pasted picture on
    /// dark or colored paper); both are switches in "Ansicht".
    pub fn gauss_plane() -> Spec {
        Spec::complex_plane(Axis {
            min: -5.0,
            max: 5.0,
            step: 1.0,
        })
    }

    /// The one base of every complex plane, typed or made by a transform: the s-plane, the z-plane, the phasor
    /// plane and the result planes (Nyquist, root locus, closed loop). Both axes alike and crossing at the origin,
    /// named Re and Im, the imaginary ticks as j, transparent without a grid (2026-12-20: the s-plane had no names,
    /// the z-plane a grid and the result planes names, so three planes looked three ways).
    pub fn complex_plane(axis: Axis) -> Spec {
        Spec {
            x: axis,
            y: axis,
            y_imag: true,
            grid: 0,
            transparent: true,
            x_name: "Re".into(),
            y_name: "Im".into(),
            ..Spec::default()
        }
    }

    /// Preset "Zeigerdiagramm": a complex plane for phasors (`phasor`).
    pub fn phasor_plane() -> Spec {
        Spec {
            phasor: true,
            ..Spec::gauss_plane()
        }
    }

    /// Preset "Signal" (user wish 2026-12-14): a time axis from −1 to 6 and a value axis from −1 to 2 crossing at
    /// zero, ticks and numbers without a grid, no white background, named t and x(t), to draw signals into.
    pub fn signal() -> Spec {
        Spec {
            x: Axis {
                min: -1.0,
                max: 6.0,
                step: 1.0,
            },
            y: Axis {
                min: -1.0,
                max: 2.0,
                step: 1.0,
            },
            grid: 0,
            transparent: true,
            x_name: "t".into(),
            y_name: "x(t)".into(),
            ..Spec::default()
        }
    }

    /// Preset "x/y" for functions: both axes from −2 to 5 through zero, a coarse grid, named x and y.
    pub fn function() -> Spec {
        let axis = Axis {
            min: -2.0,
            max: 5.0,
            step: 1.0,
        };
        Spec {
            x: axis,
            y: axis,
            transparent: true,
            x_name: "x".into(),
            y_name: "y".into(),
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
            transparent: true,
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

    /// Preset "Einheitskreis (z-Ebene)": complex z-plane with `|z| = 1` unit circle for discrete LTI systems.
    pub fn unit_circle() -> Spec {
        Spec {
            unit_circle: true,
            ..Spec::complex_plane(Axis {
                min: -1.5,
                max: 1.5,
                step: 0.5,
            })
        }
    }

    /// A chart made from `source` by a transform looks like it (2026-12-20, "everything should look alike"): the
    /// "Ansicht" choices background, grid, digit height, helper grid, hand-drawn lines and color carry over. The
    /// grid only between charts of one style: a Bode frame keeps its dotted grid when made from a plain chart.
    pub fn look_like(&mut self, source: &Spec) {
        self.transparent = source.transparent;
        self.label_size = source.label_size;
        self.help_grid = source.help_grid;
        self.sketch = source.sketch;
        self.color = source.color;
        self.print = source.print;
        if (self.bode == 0) == (source.bode == 0) {
            self.grid = source.grid;
        }
    }

    /// Preset "Spektrum (−π…π)": normalized digital frequency axis from −π to π in steps of π/2.
    pub fn spectrum_pi() -> Spec {
        Spec {
            x: Axis {
                min: -std::f64::consts::PI,
                max: std::f64::consts::PI,
                step: std::f64::consts::FRAC_PI_2,
            },
            y: Axis {
                min: 0.0,
                max: 2.0,
                step: 1.0,
            },
            grid: 0,
            transparent: true,
            x_pi: true,
            x_name: "Ω".into(),
            y_name: "|X(Ω)|".into(),
            ..Spec::default()
        }
    }

    /// Preset "Spektrum (frei)": clean frequency axes without numeric clutter, ready for symbolic marks (`fc`, `fs/2`).
    pub fn spectrum_symbolic() -> Spec {
        Spec {
            x: Axis {
                min: -5.0,
                max: 5.0,
                step: 1.0,
            },
            y: Axis {
                min: 0.0,
                max: 2.0,
                step: 1.0,
            },
            grid: 0,
            transparent: true,
            hide_x_nums: true,
            hide_y_nums: true,
            x_name: "f".into(),
            y_name: "|X(f)|".into(),
            ..Spec::default()
        }
    }

    /// Preset "Diskret x[k]": discrete-time sequence axis with integer index `k`.
    pub fn discrete() -> Spec {
        Spec {
            x: Axis {
                min: -1.0,
                max: 8.0,
                step: 1.0,
            },
            y: Axis {
                min: -1.0,
                max: 2.0,
                step: 1.0,
            },
            grid: 0,
            transparent: true,
            x_name: "k".into(),
            y_name: "x[k]".into(),
            ..Spec::default()
        }
    }

    /// High-level chart category used to adapt the toolbar and offer matching domain transforms.
    pub fn role(&self) -> ChartRole {
        if self.unit_circle {
            ChartRole::UnitCircle
        } else if self.bode != 0 {
            ChartRole::Bode
        } else if (self.x_pi && !matches!(self.x_name.as_str(), "ωt" | "x" | "φ" | "θ"))
            || matches!(self.x_name.as_str(), "f" | "ω" | "Ω")
            || crate::signal_domain::is_frequency_axis(&self.x_name)
            || self.y_name.contains("|X")
            || self.y_name.contains("|H")
        {
            ChartRole::Spectrum
        } else if self.x_name == "k" || self.x_name == "n" || self.y_name.contains('[') {
            ChartRole::Discrete
        } else if crate::signal_domain::is_time_axis(&self.x_name) || self.y_name.contains("(t)") {
            ChartRole::Signal
        } else {
            ChartRole::Function
        }
    }

    /// How far a number of an axis stands aside (digit heights).
    pub fn nudge(&self, x: bool, v: f64) -> [f64; 2] {
        self.nudged
            .iter()
            .find(|n| n.x == x && (n.v - v).abs() < 1e-9)
            .map_or([0.0, 0.0], |n| n.by)
    }

    /// For a discrete-time LTI z-plane plot (`unit_circle`): BIBO-stable iff every pole lies strictly inside `|z| < 1`.
    pub fn is_stable(&self) -> bool {
        self.poles.iter().all(|&[re, im]| re.hypot(im) < 1.0 - 1e-6)
    }

    /// Parses comma-separated symbolic x-axis marks. Supports either explicit `pos:label` entries
    /// (e.g. `-2:-fc, 0:0, 2:fc, 4:fs/2`) or plain labels (e.g. `-fc, 0, fc, fs/2, fs`) which are
    /// spaced evenly inside `[min, max]` (anchoring `"0"` at `0.0` when `0` is inside the axis).
    pub fn parse_x_marks(raw: &str, min: f64, max: f64) -> Vec<(f64, String)> {
        let parts: Vec<&str> = raw
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() || max <= min {
            return Vec::new();
        }
        let all_explicit = parts.iter().all(|p| {
            p.split_once(':')
                .and_then(|(v, _)| v.trim().parse::<f64>().ok())
                .is_some_and(f64::is_finite)
        });
        if all_explicit {
            return parts
                .into_iter()
                .filter_map(|p| {
                    let (v, label) = p.split_once(':')?;
                    let v = v.trim().parse::<f64>().ok().filter(|x| x.is_finite())?;
                    Some((v, label.trim().to_owned()))
                })
                .collect();
        }
        let n = parts.len();
        let zero_idx = if min < 0.0 && max > 0.0 {
            parts.iter().position(|&p| p == "0")
        } else {
            None
        };
        let mut out = Vec::with_capacity(n);
        if let Some(zi) = zero_idx {
            let left_n = zi;
            let right_n = n - 1 - zi;
            for (i, &label) in parts.iter().enumerate() {
                let pos = if i == zi {
                    0.0
                } else if i < zi {
                    min * 0.85 * ((zi - i) as f64 / left_n.max(1) as f64)
                } else {
                    max * 0.85 * ((i - zi) as f64 / right_n.max(1) as f64)
                };
                out.push((pos, label.to_owned()));
            }
        } else if n == 1 {
            out.push(((min + max) * 0.5, parts[0].to_owned()));
        } else {
            let pad = (max - min) * 0.1;
            let span = (max - min) - 2.0 * pad;
            for (i, &label) in parts.iter().enumerate() {
                let pos = min + pad + span * (i as f64 / (n - 1) as f64);
                out.push((pos, label.to_owned()));
            }
        }
        out
    }

    /// Formats `x_marks` back into an editable string (`pos:label, ...`).
    pub fn format_x_marks(&self) -> String {
        self.x_marks
            .iter()
            .map(|(v, l)| {
                let n = fixed(*v, 2);
                let n = n.trim_end_matches('0').trim_end_matches('.');
                let n = if n == "-0" { "0" } else { n };
                if l.is_empty() {
                    format!("{n}:")
                } else {
                    format!("{n}:{l}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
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
        let text = |k: &str| {
            s.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Spec {
            kind: int("k", 0),
            study: s
                .get("study")
                .and_then(|v| serde_json::from_value::<study::Study>(v.clone()).ok())
                .unwrap_or_default(),
            region: s
                .get("region3d")
                .and_then(region::Region::read)
                .unwrap_or_default(),
            integral: s
                .get("integral3d")
                .filter(|_| int("k", 0) == 1)
                .and_then(|v| serde_json::from_value::<integral::Plot>(v.clone()).ok())
                .map(integral::Plot::bounded),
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
            sketch: s.get("sk").and_then(|v| {
                let seed = u32::try_from(v.get("seed")?.as_u64()?).ok()?;
                let rough = v.get("rough").and_then(Value::as_f64).unwrap_or(1.0);
                (rough > 0.0 && rough.is_finite()).then_some((seed.max(1), rough))
            }),
            x_name: text("xn"),
            y_name: text("yn"),
            tf: text("tf"),
            hide_x_nums: flag("hx"),
            hide_y_nums: flag("hy"),
            hide_x_name: flag("hxn"),
            hide_y_name: flag("hyn"),
            x_pi: flag("xp"),
            unit_circle: flag("uc"),
            formulas: flag("fp"),
            formulas_hidden: s
                .get("fph")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            formulas_size: s
                .get("fps")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| {
                    let r = crate::chart_legend::SIZES;
                    v.clamp(*r.start(), *r.end())
                }),
            legend: crate::chart_legend::read(s.get("fpr")),
            print: flag("pr"),
            formula_pairs: flag("fpp"),
            way: crate::solution::read(s.get("wy")),
            way_on: flag("wyo"),
            nudged: (s.get("nd").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(Nudge::from_value).collect())
                .unwrap_or_default(),
            formulas_at: s.get("fpa").and_then(Value::as_array).and_then(|a| {
                let x = a.first()?.as_f64()?;
                let y = a.get(1)?.as_f64()?;
                (x.is_finite() && y.is_finite()).then_some([x, y])
            }),
            formulas_auto: s.get("fpo").and_then(Value::as_array).and_then(|a| {
                let x = a.first()?.as_f64()?;
                let y = a.get(1)?.as_f64()?;
                let k = a.get(2).and_then(Value::as_f64).unwrap_or(1.0);
                (x.is_finite() && y.is_finite()).then_some([x, y, k.clamp(0.5, 1.0)])
            }),
            poles: read_pairs(s.get("poles")),
            zeros: read_pairs(s.get("zeros")),
            phasor: flag("ph"),
            link: crate::chart_link::Link::read(s),
            x_marks: s
                .get("xm")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let a = item.as_array()?;
                            let v = a.first()?.as_f64().filter(|x| x.is_finite())?;
                            let l = a.get(1)?.as_str()?.to_owned();
                            Some((v, l))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Writes the settings into `s`; unknown keys are kept.
    pub fn write_into(&self, s: &mut Map<String, Value>) {
        if self.study == study::Study::default() {
            s.remove("study");
        } else {
            s.insert("study".into(), json!(self.study));
        }
        if self.kind == 1 && self.integral.is_some() && self.region != region::Region::default() {
            s.insert("region3d".into(), json!(self.region));
        } else {
            s.remove("region3d");
        }
        if let Some(plot) = self.integral.filter(|_| self.kind == 1) {
            s.insert("integral3d".into(), json!(plot.bounded()));
        } else {
            s.remove("integral3d");
        }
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
        for (key, on) in [
            ("hg", self.help_grid),
            ("yi", self.y_imag),
            ("tr", self.transparent),
            ("hx", self.hide_x_nums),
            ("hy", self.hide_y_nums),
            ("hxn", self.hide_x_name),
            ("hyn", self.hide_y_name),
            ("xp", self.x_pi),
            ("uc", self.unit_circle),
            ("fp", self.formulas),
            ("fpp", self.formula_pairs),
            ("wyo", self.way_on),
            ("pr", self.print),
            ("ph", self.phasor),
        ] {
            if on {
                s.insert(key.into(), true.into());
            } else {
                s.remove(key);
            }
        }
        if self.bode != 0 {
            s.insert("bd".into(), self.bode.into());
        } else {
            s.remove("bd");
        }
        match &self.link {
            Some(link) => {
                s.insert(crate::chart_link::KEY.into(), link.to_value());
            }
            None => {
                s.remove(crate::chart_link::KEY);
            }
        }
        match self.sketch {
            Some((seed, rough)) => {
                s.insert("sk".into(), json!({"seed": seed, "rough": rough}));
            }
            None => {
                s.remove("sk");
            }
        }
        if self.formulas_hidden.is_empty() {
            s.remove("fph");
        } else {
            s.insert("fph".into(), serde_json::json!(self.formulas_hidden));
        }
        // The size of the former window beside the chart, in screen points.
        s.remove("fpsize");
        match self.formulas_size {
            Some(size) => s.insert("fps".into(), json!((size * 10.0).round() / 10.0)),
            None => s.remove("fps"),
        };
        if self.legend.is_empty() {
            s.remove("fpr");
        } else {
            s.insert("fpr".into(), crate::chart_legend::write(&self.legend));
        }
        if self.way.is_empty() {
            s.remove("wy");
        } else {
            s.insert("wy".into(), crate::solution::write(&self.way));
        }
        match self.formulas_at {
            Some([x, y]) => {
                let r = |v: f64| (v * 10.0).round() / 10.0;
                s.insert("fpa".into(), serde_json::json!([r(x), r(y)]));
            }
            None => {
                s.remove("fpa");
            }
        }
        if self.nudged.is_empty() {
            s.remove("nd");
        } else {
            let list = self
                .nudged
                .iter()
                .map(|n| serde_json::json!([i32::from(n.x), n.v, n.by[0], n.by[1]]))
                .collect();
            s.insert("nd".into(), Value::Array(list));
        }
        match self.formulas_auto {
            Some([x, y, k]) => {
                let r = |v: f64| (v * 10.0).round() / 10.0;
                let mut at = serde_json::json!([r(x), r(y)]);
                if let (true, Some(at)) = (k < 1.0, at.as_array_mut()) {
                    at.push(k.into());
                }
                s.insert("fpo".into(), at);
            }
            None => {
                s.remove("fpo");
            }
        }
        for (key, name) in [("xn", &self.x_name), ("yn", &self.y_name), ("tf", &self.tf)] {
            if name.is_empty() {
                s.remove(key);
            } else {
                s.insert(key.into(), name.as_str().into());
            }
        }
        for (key, list) in [("poles", &self.poles), ("zeros", &self.zeros)] {
            if list.is_empty() {
                s.remove(key);
            } else {
                let r = |v: f64| (v * 1e4).round() / 1e4;
                let vals: Vec<Value> = list.iter().map(|&[a, b]| json!([r(a), r(b)])).collect();
                s.insert(key.into(), Value::Array(vals));
            }
        }
        if self.x_marks.is_empty() {
            s.remove("xm");
        } else {
            let r = |v: f64| (v * 1e4).round() / 1e4;
            let vals: Vec<Value> = self
                .x_marks
                .iter()
                .map(|(v, l)| json!([r(*v), l]))
                .collect();
            s.insert("xm".into(), Value::Array(vals));
        }
    }
}

fn read_pairs(v: Option<&Value>) -> Vec<[f64; 2]> {
    v.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let a = item.as_array()?;
                    let re = a.first()?.as_f64().filter(|x| x.is_finite())?;
                    let im = a.get(1)?.as_f64().filter(|x| x.is_finite())?;
                    Some([re, im])
                })
                .collect()
        })
        .unwrap_or_default()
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

/// Formats a radian axis value as a clean multiple of π (`-π`, `-π/2`, `0`, `π/2`, `π`, `2π`, …).
pub fn format_pi(v: f64, step: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if v.abs() < 1e-6 {
        return "0".into();
    }
    let ratio = v / std::f64::consts::PI;
    for d in [1_i64, 2, 3, 4, 6] {
        let scaled = ratio * d as f64;
        let n = scaled.round() as i64;
        if (scaled - n as f64).abs() < 2e-3 {
            if n == 0 {
                return "0".into();
            }
            let g = gcd(n.unsigned_abs(), d as u64) as i64;
            let (num, den) = (n / g, d / g);
            return match (num, den) {
                (1, 1) => "π".into(),
                (-1, 1) => "-π".into(),
                (k, 1) => format!("{k}π"),
                (1, q) => format!("π/{q}"),
                (-1, q) => format!("-π/{q}"),
                (k, q) => format!("{k}π/{q}"),
            };
        }
    }
    fmt(v, step)
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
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

/// Printed text of a chart (`Spec::print`): closed outlines, filled with the nonzero or even-odd rule alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    pub color: i64,
    pub rings: Vec<Vec<[f64; 2]>>,
}

impl Print {
    /// The letters cut into triangles.
    pub fn triangles(&self) -> crate::region_fill::Triangles {
        use i_triangle::float::triangulatable::Triangulatable;
        if self.rings.is_empty() {
            return Default::default();
        }
        let tri = self.rings.triangulate().to_triangulation::<u32>();
        crate::region_fill::Triangles {
            points: tri.points,
            indices: tri.indices,
        }
    }

    /// As a filled area (`region_fill`), for the outputs that draw those already.
    pub fn shape(&self, id: String) -> crate::model::Shape {
        let flat = |r: &Vec<[f64; 2]>| r.iter().flatten().copied().collect::<Vec<f64>>();
        let holes: Vec<Vec<f64>> = self.rings.iter().skip(1).map(flat).collect();
        let mut extra = crate::model::Extra::new();
        extra.insert(crate::region_fill::REGION_KEY.into(), true.into());
        extra.insert(crate::region_fill::HOLES_KEY.into(), json!(holes));
        crate::model::Shape {
            id,
            k: "POLY".into(),
            pen: "BALLPOINT".into(),
            c: self.color & 0x00ff_ffff,
            w: 1.0,
            p: self.rings.first().map(flat).unwrap_or_default(),
            d: None,
            f: Some(self.color),
            extra,
        }
    }
}

/// Everything drawn for a chart: its strokes and, in printed lettering, the text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub strokes: Vec<Stroke>,
    pub print: Vec<Print>,
}

impl From<Vec<Stroke>> for Drawing {
    fn from(strokes: Vec<Stroke>) -> Self {
        Drawing {
            strokes,
            print: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyphs {
    map: BTreeMap<char, Glyph>,
    /// Printed letters instead of handwriting.
    print: bool,
}

/// A recorded handwriting sets formulas too (`formula_text::typeset`): the layout asks it for text widths only and
/// draws its own glyphs and symbols into the boxes it gets.
impl crate::formula_text::Metrics for Glyphs {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        Glyphs::width(self, text, f64::from(size)) as f32
    }
}

/// Scale, offset (in digit heights) and rings of a printed letter.
pub(crate) type Outline = (f64, [f64; 2], &'static [Vec<[f64; 2]>]);

impl Glyphs {
    pub fn new(map: BTreeMap<char, Glyph>) -> Self {
        Glyphs { map, print: false }
    }

    /// The printed lettering (`Spec::print`).
    pub fn printed() -> &'static Glyphs {
        static PRINTED: std::sync::LazyLock<Glyphs> = std::sync::LazyLock::new(|| Glyphs {
            map: BTreeMap::new(),
            print: true,
        });
        &PRINTED
    }

    pub fn is_printed(&self) -> bool {
        self.print
    }

    /// The lettering of a chart: this handwriting, unless the chart is set to print.
    pub fn for_chart(&self, spec: &Spec) -> &Glyphs {
        if spec.print {
            Self::printed()
        } else {
            self
        }
    }

    /// Outlines of a printed letter: scale and offset (in digit heights) for lowered ones, and the rings.
    pub(crate) fn outline(&self, c: char) -> Option<Outline> {
        use crate::hand_letters::PRINT;
        if !self.print {
            return None;
        }
        let c = if c == '−' { '–' } else { c };
        if let Some(o) = PRINT.get(&c) {
            return Some((1.0, [0.0, 0.0], &o.rings));
        }
        let o = PRINT.get(&crate::formula_text::lowered(c)?)?;
        Some((LOWERED, [0.02, 0.62], &o.rings))
    }

    /// Start a local edit without disturbing the other characters or the saved set on cancel.
    pub fn recorded(&self) -> &BTreeMap<char, Glyph> {
        &self.map
    }

    /// The sign for `c` in this handwriting: recorded, or the built-in one. `None`: nothing to write (a space, an
    /// emoji).
    pub fn letter(&self, c: char) -> Option<std::borrow::Cow<'_, Glyph>> {
        // One minus, however it was typed.
        let c = if c == '−' && !self.map.contains_key(&c) {
            '-'
        } else {
            c
        };
        self.glyph(c)
    }

    /// All ten digits are present.
    pub fn ready(&self) -> bool {
        CHARS.chars().take(10).all(|c| self.map.contains_key(&c))
    }

    /// Recorded character; otherwise the built-in handwriting (user wish 2026-12-14: no recording before the first
    /// chart).
    fn glyph(&self, c: char) -> Option<std::borrow::Cow<'_, Glyph>> {
        if self.print {
            use crate::hand_letters::PRINT;
            // Only the width: the outlines are filled, not written.
            let blank = |width: f64| {
                Some(std::borrow::Cow::Owned(Glyph {
                    width: width - GAP,
                    strokes: Vec::new(),
                }))
            };
            if let Some(o) = PRINT.get(&if c == '−' { '–' } else { c }) {
                return blank(o.advance);
            }
            if let Some(o) = crate::formula_text::lowered(c).and_then(|c| PRINT.get(&c)) {
                return blank(o.advance * LOWERED + 0.04);
            }
            if c == ' ' {
                return blank(0.38);
            }
        }
        match self.map.get(&c) {
            Some(g) => Some(std::borrow::Cow::Borrowed(g)),
            // A subscript (`x₁`, `Aₙ`, `φ₁₂`): its base character, smaller and below the line (2026-12-20: axis
            // names lost their indices, `φ₁₂(τ)` showed as `φ ( )`).
            None if crate::formula_text::lowered(c).is_some() => {
                let base = self.glyph(crate::formula_text::lowered(c)?)?;
                const K: f64 = LOWERED;
                Some(std::borrow::Cow::Owned(Glyph {
                    width: base.width * K + 0.04,
                    strokes: base
                        .strokes
                        .iter()
                        .map(|s| {
                            s.chunks(2)
                                .flat_map(|p| [p[0] * K + 0.02, 0.62 + p[1] * K])
                                .collect()
                        })
                        .collect(),
                }))
            }
            None => {
                if let Some(base) = crate::hand_letters::umlaut_base(c) {
                    let base = self.glyph(base)?;
                    return Some(std::borrow::Cow::Owned(crate::hand_letters::umlaut(&base)));
                }
                BUILT_IN.get(&c).map(std::borrow::Cow::Borrowed)
            }
        }
    }

    pub fn has(&self, c: char) -> bool {
        self.map.contains_key(&c)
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
        Glyphs::new(map)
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

    /// Normalize letters and digits to their own height. Punctuation and
    /// horizontal operators use the average digit height `ref_h`.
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
        let full_height = !matches!(c, '-' | ',' | '·' | '°' | '=');
        let scale = if full_height {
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
                        let y = if full_height || c == '°' {
                            (p[1] - t) * scale
                        } else if c != ',' {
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
        // The same label is always written the same.
        let mut hand = crate::hand_line::seed_of(text);
        let pressure = |u: f64, v: f64, seed: u32| {
            if self.print {
                0.5
            } else {
                0.5 + 0.4 * crate::hand_line::hills(u * 1.7, v * 1.7, seed)
            }
        };
        let line_w = if self.print {
            size * crate::hand_letters::PRINT_PEN
        } else {
            line_w
        };
        for ch in text.chars() {
            let g = self.glyph(ch);
            if let Some((k, at, rings)) = self.outline(ch) {
                let top = baseline - size;
                out.print(out.color, rings, |[u, v]| {
                    [cx + (at[0] + u * k) * size, top + (at[1] + v * k) * size]
                });
            }
            if let Some(g) = g.as_ref() {
                let top = baseline - size;
                let quirk = crate::hand_letters::Quirk::next(&mut hand, self, ch);
                for st in (g.strokes.iter()).flat_map(|s| crate::hand_letters::pieces(s)) {
                    let pts: Vec<f64> = st
                        .iter()
                        .flat_map(|&p| {
                            let [u, v] = quirk.place(p);
                            [cx + u * size, top + v * size, pressure(u, v, hand)]
                        })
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

/// A number of an axis that stands aside for a curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nudge {
    /// On the x axis (else the y axis), and the value it reads.
    pub x: bool,
    pub v: f64,
    /// How far it moved, in digit heights.
    pub by: [f64; 2],
}

impl Nudge {
    /// Stands for the name of the axis, which steps aside like its numbers.
    pub const NAME: f64 = f64::MAX;

    fn from_value(v: &Value) -> Option<Nudge> {
        let n: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
        let [x, v, dx, dy] = n[..] else { return None };
        (n.iter().all(|n| n.is_finite())).then_some(Nudge {
            x: x != 0.0,
            v,
            by: [dx, dy],
        })
    }
}

/// A number of an axis at its usual place (page points of the unturned chart).
pub(crate) struct Number {
    pub x: bool,
    pub v: f64,
    pub left: f64,
    pub baseline: f64,
    pub width: f64,
    /// Its tick on the axis.
    pub at: [f64; 2],
}

/// The numbers a chart shows along its axes.
pub(crate) fn numbers(d: &Geo, glyphs: &Glyphs) -> Vec<Number> {
    let size = eff_size(d);
    let glyphs = glyphs.for_chart(&d.spec);
    let mut o = Out::new(d, size);
    let (lw, axis_w) = pens(size);
    make_xy(d, glyphs, &mut o, size, lw, axis_w);
    o.numbers
}

/// Pen widths of the lettering and of the axes.
fn pens(size: f64) -> (f64, f64) {
    (0.45f64.max(size * 0.09), 0.6f64.max(size * 0.12))
}

/// Where the axes of an x/y chart cross, on the page of the unturned chart.
fn crossing(d: &Geo) -> Option<[f64; 2]> {
    let mut geo = d.clone();
    geo.rot = 0.0;
    let axes = crate::signal::Axes::from_geo(geo)?;
    Some(axes.page(axes.origin()))
}

struct Out {
    prefix: String,
    list: Vec<Stroke>,
    print: Vec<Print>,
    color: i64,
    /// Grid lines get thinner in small charts.
    grid_k: f64,
    /// Hand-drawn axes, ticks and arrows: seed and roughness; every line gets its own seed from it.
    sketch: Option<(u32, f64)>,
    /// The hand that draws the axes (`hand_line`); a printed chart has none.
    hand: Option<crate::hand_line::Hand>,
    /// Lines drawn by it so far.
    drawn: u32,
    numbers: Vec<Number>,
}

impl Out {
    fn new(d: &Geo, size: f64) -> Out {
        Out {
            prefix: d.id.clone(),
            list: Vec::new(),
            print: Vec::new(),
            color: d.spec.color,
            grid_k: (size / d.spec.label_size).clamp(0.3, 1.0),
            sketch: d.spec.sketch,
            hand: (!d.spec.print && d.spec.sketch.is_none()).then(|| {
                crate::hand_line::Hand::new(crossing(d).unwrap_or([d.x, d.y]), &d.id, size)
            }),
            drawn: 0,
            numbers: Vec::new(),
        }
    }

    fn print(&mut self, color: i64, rings: &[Vec<[f64; 2]>], place: impl Fn([f64; 2]) -> [f64; 2]) {
        let rings = rings.iter().map(|r| r.iter().map(|&p| place(p)).collect());
        match self.print.last_mut().filter(|p| p.color == color) {
            Some(last) => last.rings.extend(rings),
            None => self.print.push(Print {
                color,
                rings: rings.collect(),
            }),
        }
    }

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
        let grid = [GRID_MAIN, GRID_FINE, GRID_LOG].contains(&col);
        let w = if grid { w0 * self.grid_k } else { w0 };
        // Hand-drawn: axes, ticks and arrow heads wobble like a hand-drawn shape; the light grid stays straight.
        if let Some((seed, rough)) = self.sketch.filter(|_| !grid) {
            let path: Vec<[f64; 2]> = p.as_chunks::<2>().0.to_vec();
            let line_seed = seed.wrapping_add((self.list.len() as u32).wrapping_mul(0x9E37_79B9));
            for drawn in crate::sketch::polyline_paths(line_seed, rough, &path) {
                let pts = drawn.iter().flat_map(|q| [q[0], q[1], 0.5]).collect();
                self.push(col, w, pts);
            }
            return;
        }
        if let Some(hand) = self.hand.filter(|_| !grid) {
            self.drawn += 1;
            let salt = self.drawn;
            let line = hand.line(p.as_chunks::<2>().0, salt);
            for stroke in crate::hand_line::pressed(&line, salt) {
                self.push(col, w, stroke);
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
        if self.hand.is_some() {
            // In one go, as a hand does it.
            let color = self.color;
            self.poly(w, color, &[ax, ay, tx, ty, bx, by]);
            return;
        }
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
    stride_fmt(g, a, len_px, size, horizontal, false)
}

fn stride_fmt(g: &Glyphs, a: Axis, len_px: f64, size: f64, horizontal: bool, x_pi: bool) -> usize {
    if a.max <= a.min || a.step <= 0.0 {
        return 1;
    }
    let step_px = len_px * a.step / (a.max - a.min);
    let min_px = if horizontal {
        let label = |v: f64| {
            if x_pi {
                format_pi(v, a.step)
            } else {
                fmt(v, a.step)
            }
        };
        g.width(&label(a.min), size)
            .max(g.width(&label(a.max), size))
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
/// (bug list 2026-11-11). A `want` that sticks out of the page counts as taken (2026-12-19: a correlation chart
/// beside a wide source landed half off an A4 page although there was room below). If there is no room anywhere,
/// it stays at `want`.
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
    let on_page = want.0 >= 0.0
        && want.1 >= 0.0
        && want.0 + w <= page_w + 1e-6
        && want.1 + h <= page_h + 1e-6;
    if !busy(want.0, want.1) && (on_page || w > page_w || h > page_h) {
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

/// Where something made from the chart `source` goes (a result chart, a formula box): right of it, else below,
/// else left, else above (user test 2026-12-18: a spectrum landed above the visible part of the page, half off
/// screen, and a formula box on top of the phasor plane). A place counts when it covers nothing in `others` and
/// lies inside the page (`page`, `None` on an endless canvas); places inside `visible` (the part of the page in the
/// window) come first, shifted along the source's side so they fit the window. Without room beside the source the
/// nearest free place in the window is taken, then the nearest on the page, and at last the place to the right.
pub fn place_beside(
    source: crate::geom::Bounds,
    (w, h): (f64, f64),
    visible: Option<crate::geom::Bounds>,
    page: Option<(f64, f64)>,
    others: &[crate::geom::Bounds],
) -> (f64, f64) {
    const GAP: f64 = 32.0;
    const MARGIN: f64 = 8.0;
    let free = |x: f64, y: f64| {
        !others
            .iter()
            .any(|o| o.l < x + w && o.r > x && o.t < y + h && o.b > y)
    };
    let on_page = |x: f64, y: f64| {
        page.is_none_or(|(pw, ph)| x >= 0.0 && y >= 0.0 && x + w <= pw + 1e-6 && y + h <= ph + 1e-6)
    };
    let in_view = |x: f64, y: f64| {
        visible.is_none_or(|v| x >= v.l && y >= v.t && x + w <= v.r + 1e-6 && y + h <= v.b + 1e-6)
    };
    // Slide along the side into the window when it is roomy enough.
    let slide = |lo: f64, size: f64, vlo: f64, vhi: f64| {
        if vhi - vlo >= size + 2.0 * MARGIN {
            lo.clamp(vlo + MARGIN, vhi - size - MARGIN)
        } else {
            lo
        }
    };
    let candidates = |v: Option<crate::geom::Bounds>| {
        let (sy, sx) = match v {
            Some(v) => (slide(source.t, h, v.t, v.b), slide(source.l, w, v.l, v.r)),
            None => (source.t, source.l),
        };
        [
            (source.r + GAP, sy),
            (sx, source.b + GAP),
            (source.l - GAP - w, sy),
            (sx, source.t - GAP - h),
        ]
    };
    let right = (source.r + GAP, source.t);
    if let Some(p) = visible.and_then(|v| {
        candidates(Some(v))
            .into_iter()
            .find(|&(x, y)| free(x, y) && on_page(x, y) && in_view(x, y))
    }) {
        return p;
    }
    // The nearest free place in the window, then on the page, measured from the place to the right.
    let nearest = |l: f64, t: f64, r: f64, b: f64| {
        const STEP: f64 = 24.0;
        let mut best: Option<(f64, (f64, f64))> = None;
        let (nx, ny) = (((r - w - l) / STEP).floor(), ((b - h - t) / STEP).floor());
        if nx < 0.0 || ny < 0.0 || nx * ny > 40_000.0 {
            return None;
        }
        for i in 0..=ny as i64 {
            for j in 0..=nx as i64 {
                let (x, y) = (l + j as f64 * STEP, t + i as f64 * STEP);
                let d = (x - right.0).hypot(y - right.1);
                if best.is_some_and(|(bd, _)| bd <= d) || !free(x, y) || !on_page(x, y) {
                    continue;
                }
                best = Some((d, (x, y)));
            }
        }
        best.map(|(_, p)| p)
    };
    if let Some(p) =
        visible.and_then(|v| nearest(v.l + MARGIN, v.t + MARGIN, v.r - MARGIN, v.b - MARGIN))
    {
        return p;
    }
    if let Some(p) = candidates(None)
        .into_iter()
        .find(|&(x, y)| free(x, y) && on_page(x, y))
    {
        return p;
    }
    if let Some((pw, ph)) = page {
        return free_spot(right, (w, h), (pw, ph), others);
    }
    right
}

/// Try a smaller result on a crowded fixed page before falling back to the original position.
pub fn fit_result(
    source: crate::geom::Bounds,
    size: (f64, f64),
    visible: Option<crate::geom::Bounds>,
    page: Option<(f64, f64)>,
    others: &[crate::geom::Bounds],
) -> (f64, f64, f64) {
    let first = place_beside(source, size, visible, page, others);
    if let Some((pw, ph)) = page {
        for scale in [1., 0.85, 0.7, 0.55] {
            let (w, h) = (size.0 * scale, size.1 * scale);
            let (x, y) = if scale == 1. {
                first
            } else {
                place_beside(source, (w, h), visible, page, others)
            };
            if x >= 0.
                && y >= 0.
                && x + w <= pw + 1e-6
                && y + h <= ph + 1e-6
                && !others
                    .iter()
                    .any(|o| o.l < x + w && o.r > x && o.t < y + h && o.b > y)
            {
                return (x, y, scale);
            }
        }
    }
    (first.0, first.1, 1.)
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

/// Height of an x/y chart `w` wide in which a unit is equally long on both axes, whatever the ranges (at least 90
/// points). `None` for x/y/z charts and logarithmic axes.
pub fn natural_height_opt(spec: &Spec, w: f64) -> Option<f64> {
    if spec.kind != 0 || spec.x_log || spec.y_log {
        return None;
    }
    let (xr, yr) = (spec.x.max - spec.x.min, spec.y.max - spec.y.min);
    if xr <= 0.0 || yr <= 0.0 || !w.is_finite() || w <= 0.0 {
        return None;
    }
    let mut h = w * 0.6;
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
        h = ((w - ml - mr) / xr * yr + mt + mb).max(90.0);
    }
    Some(h)
}

/// [`natural_height_opt`], or 0.6 of the width.
pub fn natural_height(spec: &Spec, w: f64) -> f64 {
    natural_height_opt(spec, w).unwrap_or(w * 0.6)
}

/// Frame (x, y, w, h) of a chart whose plot area is exactly `px, py, pw, ph` (to build axes around a drawn wave).
pub fn frame_around(
    spec: &Spec,
    px: f64,
    py: f64,
    pw: f64,
    ph: f64,
) -> Option<(f64, f64, f64, f64)> {
    if pw < 20.0 || ph < 20.0 || ![px, py, pw, ph].iter().all(|v| v.is_finite()) {
        return None;
    }
    let (mut w, mut h) = (pw + 60.0, ph + 40.0);
    let mut out = None;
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
        (w, h) = (pw + ml + mr, ph + mt + mb);
        out = Some((px - ml, py - mt, w, h));
    }
    out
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
    if d.spec.grid == 3 {
        return None;
    }
    frame_of(d)
}

/// Plot area of every x/y chart, also of one with axes only: where the axis values lie (signals, axis handles).
pub fn frame_of(d: &Geo) -> Option<Plot> {
    if d.spec.kind != 0 {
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

/// Only the strokes of a chart's [`draw`]ing, always handwritten: for outputs that know nothing but pen strokes.
pub fn build(d: &Geo, glyphs: &Glyphs) -> Vec<Stroke> {
    if !d.spec.print {
        return draw(d, glyphs).strokes;
    }
    let mut written = d.clone();
    written.spec.print = false;
    draw(&written, &Glyphs::default()).strokes
}

/// Draws the chart: axes, grid, lettering and formulas, turned around its center.
/// Stroke IDs are called `<chart>-<number>`.
pub fn draw(d: &Geo, glyphs: &Glyphs) -> Drawing {
    let sp = &d.spec;
    let glyphs = glyphs.for_chart(sp);
    let size = eff_size(d);
    let mut o = Out::new(d, size);
    let (lw, axis_w) = pens(size);
    if sp.kind == 1 {
        if let Some(plot) = sp.integral {
            if sp.region.active(plot) {
                region::draw(plot.bounded(), d, glyphs, &mut o);
            } else {
                integral::draw(plot.bounded(), d, glyphs, &mut o);
            }
        } else {
            make_xyz(d, glyphs, &mut o, size, lw, axis_w);
        }
    } else {
        make_xy(d, glyphs, &mut o, size, lw, axis_w);
        if sp.formulas {
            use crate::chart_legend::{ink, layout, Ink};
            for at in layout(d, glyphs, false).rows {
                let row = &sp.legend[at.row];
                if let Some((letter, at)) = &row.mark {
                    area_letter(d, glyphs, &mut o, (letter, *at), row.color, size);
                }
                for part in ink(glyphs, row, at.bounds.l, at.baseline, at.size) {
                    match part {
                        Ink::Line(line, w) => {
                            let seed = o.list.len() as u32;
                            let hills = crate::hand_line::hills;
                            let press = |x: f64, y: f64| match o.hand {
                                Some(_) => {
                                    0.5 + 0.4 * hills(x - at.bounds.l, at.baseline - y, seed)
                                }
                                None => 0.5,
                            };
                            let p = line.into_iter().flat_map(|[x, y]| [x, y, press(x, y)]);
                            let p = p.collect();
                            o.push(row.color, w, p);
                        }
                        Ink::Area(rings) => o.print(row.color, &rings, |p| p),
                    }
                }
            }
        }
    }
    let mut out = Drawing {
        strokes: o.list,
        print: o.print,
    };
    if d.rot != 0.0 {
        let (sn, c) = d.rot.sin_cos();
        let (cx, cy) = (d.cx(), d.cy());
        let turn = |x: f64, y: f64| {
            let (dx, dy) = (x - cx, y - cy);
            [cx + dx * c - dy * sn, cy + dx * sn + dy * c]
        };
        for st in &mut out.strokes {
            for p in st.p.as_chunks_mut::<3>().0 {
                [p[0], p[1]] = turn(p[0], p[1]);
            }
        }
        for p in out.print.iter_mut().flat_map(|p| &mut p.rings).flatten() {
            *p = turn(p[0], p[1]);
        }
    }
    out
}

/// The letter of an area, in the middle of it.
fn area_letter(
    d: &Geo,
    g: &Glyphs,
    o: &mut Out,
    (letter, [x, y]): (&str, [f64; 2]),
    color: i64,
    size: f64,
) {
    let Some(p) = frame_of(d) else { return };
    let (xa, ya) = (d.spec.x, d.spec.y);
    let cx = p.px + frac(x, xa.min, xa.max, d.spec.x_log) * p.pw;
    let cy = p.py + p.ph - frac(y, ya.min, ya.max, d.spec.y_log) * p.ph;
    let ink = std::mem::replace(&mut o.color, color);
    let size = size * 1.08;
    let left = cx - g.width(letter, size) / 2.0;
    g.emit(o, letter, left, cy + size * 0.42, size, pens(size).0);
    o.color = ink;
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
        stride_fmt(g, xa, pw, size, true, sp.x_pi)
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
            for (i, v) in ticks(xa.min, xa.max, xa.step).into_iter().enumerate() {
                if i % gxm == 0 {
                    o.line(fx(v), py, fx(v), py + ph, 0.6, m);
                }
            }
            if sp.grid >= 2 && x_step_px / 5.0 >= 4.0 {
                for v in ticks(xa.min, xa.max, xa.step / 5.0) {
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
            for (i, v) in ticks(ya.min, ya.max, ya.step).into_iter().enumerate() {
                if i % gym == 0 {
                    o.line(px, fy(v), px + pw, fy(v), 0.6, m);
                }
            }
            if sp.grid >= 2 && y_step_px / 5.0 >= 4.0 {
                for v in ticks(ya.min, ya.max, ya.step / 5.0) {
                    o.line(px, fy(v), px + pw, fy(v), 0.3, Some(GRID_FINE));
                }
            }
        }
    }

    if bode {
        // The titles follow the frequency axis (2026-12-17): f in Hz for a typed H(s), ω for H = Y/X between
        // signals; charts without a name keep Ω.
        let (mag, phase, axis) = match sp.x_name.as_str() {
            "f" => ("|H(f)| in dB", "φ(f) in °", "f in Hz"),
            "ω" => ("|H(jω)| in dB", "φ(jω) in °", "ω"),
            _ => ("|A(jΩ)| in dB", "φ(jΩ) in °", "Ω"),
        };
        let title = if sp.bode == 2 { phase } else { mag };
        let w = g.width(title, size);
        emit_title(
            g,
            o,
            title,
            (d.x + size * 1.3, py + (ph + w) / 2.0),
            size,
            lw,
            true,
        );
        let w = g.width(axis, size * 1.1);
        emit_title(
            g,
            o,
            axis,
            (px + (pw - w) / 2.0, py + ph + size * 3.4),
            size * 1.1,
            lw,
            false,
        );
    } else {
        if sp.unit_circle && !sp.x_log && !sp.y_log {
            // Dashed unit circle |z| = 1 around the origin (clipped to plot area).
            let mut circle = Vec::with_capacity(65 * 2);
            for i in 0..=64 {
                let a = std::f64::consts::TAU * i as f64 / 64.0;
                let (cx, cy) = (a.cos(), a.sin());
                if (xa.min..=xa.max).contains(&cx) && (ya.min..=ya.max).contains(&cy) {
                    circle.push(fx(cx));
                    circle.push(fy(cy));
                } else if circle.len() >= 4 {
                    o.poly(axis_w * 0.85, UNIT_CIRCLE_COLOR, &circle);
                    if let Some(s) = o.list.last_mut() {
                        s.d = Some(1);
                    }
                    circle.clear();
                } else {
                    circle.clear();
                }
            }
            if circle.len() >= 4 {
                o.poly(axis_w * 0.85, UNIT_CIRCLE_COLOR, &circle);
                if let Some(s) = o.list.last_mut() {
                    s.d = Some(1);
                }
            }
        }
        let ext = size * 0.8;
        // A hand starts a little before the first tick and draws a larger head.
        let (early, head) = if o.hand.is_some() {
            (size * 0.4, size * 0.62)
        } else {
            (0.0, size * 0.55)
        };
        o.line(px - early, x_axis_y, px + pw + ext, x_axis_y, axis_w, None);
        o.arrow(px + pw + ext, x_axis_y, 1.0, 0.0, head, axis_w);
        o.line(y_axis_x, py + ph + early, y_axis_x, py - ext, axis_w, None);
        o.arrow(y_axis_x, py - ext, 0.0, -1.0, head, axis_w);
        // Axis names in handwriting: the x name above the end of its arrow, the y name beside the tip of its arrow.
        if !sp.x_name.is_empty() && !sp.hide_x_name {
            let w = g.width(&sp.x_name, size);
            let (left, baseline) = (px + pw + ext - w, x_axis_y - size * 0.5);
            o.numbers.push(Number {
                x: true,
                v: Nudge::NAME,
                left,
                baseline,
                width: w,
                at: [px + pw + ext, x_axis_y],
            });
            let [dx, dy] = sp.nudge(true, Nudge::NAME);
            g.emit(
                o,
                &sp.x_name,
                left + dx * size,
                baseline + dy * size,
                size,
                lw,
            );
        }
        if !sp.y_name.is_empty() && !sp.hide_y_name {
            g.emit(
                o,
                &sp.y_name,
                y_axis_x + size * 0.55,
                py - ext + size * 0.8,
                size,
                lw,
            );
        }
    }

    if !sp.study.points.is_empty() || sp.study.bracket.is_some() {
        study::draw(sp, g, o, size, axis_w, &|[x, y]| [fx(x), fy(y)]);
    }
    if !bode && !sp.x_log && !sp.y_log {
        // Draw poles (×) and zeros (○) in complex coordinates.
        let r_pole = size * 0.42;
        let r_zero = size * 0.38;
        let pz_w = (axis_w * 1.25).max(1.2);
        for &[re, im] in &sp.poles {
            if (xa.min..=xa.max).contains(&re) && (ya.min..=ya.max).contains(&im) {
                let (cx, cy) = (fx(re), fy(im));
                o.line(
                    cx - r_pole,
                    cy - r_pole,
                    cx + r_pole,
                    cy + r_pole,
                    pz_w,
                    Some(POLE_COLOR),
                );
                o.line(
                    cx - r_pole,
                    cy + r_pole,
                    cx + r_pole,
                    cy - r_pole,
                    pz_w,
                    Some(POLE_COLOR),
                );
            }
        }
        for &[re, im] in &sp.zeros {
            if (xa.min..=xa.max).contains(&re) && (ya.min..=ya.max).contains(&im) {
                let (cx, cy) = (fx(re), fy(im));
                let mut ring = Vec::with_capacity(21 * 2);
                for i in 0..=20 {
                    let a = std::f64::consts::TAU * i as f64 / 20.0;
                    ring.push(cx + r_zero * a.cos());
                    ring.push(cy + r_zero * a.sin());
                }
                o.poly(pz_w, ZERO_COLOR, &ring);
            }
        }
    }

    if axes_only {
        return;
    }
    let tick = size * 0.28;
    let number = |o: &mut Out, x: bool, v: f64, s: &str, left: f64, baseline: f64, at: [f64; 2]| {
        let [dx, dy] = sp.nudge(x, v);
        g.emit(o, s, left + dx * size, baseline + dy * size, size, lw);
        o.numbers.push(Number {
            x,
            v,
            left,
            baseline,
            width: g.width(s, size),
            at,
        });
    };
    if sp.x_log {
        for k in xa.min.ceil() as i32..=xa.max.floor() as i32 {
            let xx = px + frac(10f64.powi(k), xa.min, xa.max, true) * pw;
            o.line(xx, x_axis_y - tick, xx, x_axis_y + tick, axis_w * 0.8, None);
            if sp.hide_x_nums {
                continue;
            }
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
        let suppress_default_ticks = sp.hide_x_nums && !sp.x_marks.is_empty();
        if !suppress_default_ticks {
            for (i, v) in ticks(xa.min, xa.max, xa.step).into_iter().enumerate() {
                let xx = fx(v);
                if i % txm == 0 {
                    o.line(xx, x_axis_y - tick, xx, x_axis_y + tick, axis_w * 0.8, None);
                }
                if sp.hide_x_nums || i % xm != 0 {
                    continue;
                }
                let s = if sp.x_pi {
                    format_pi(v, xa.step)
                } else {
                    fmt(v, xa.step)
                };
                // The zero where the axes cross sits left of the y axis, clear of it (as in the book).
                let left = if v.abs() < 1e-9 && (xx - y_axis_x).abs() < 0.5 {
                    xx - g.width(&s, size) - size * 0.3
                } else {
                    xx - g.width(&s, size) / 2.0
                };
                let base = x_axis_y + tick + size * 1.15;
                number(o, true, v, &s, left, base, [xx, x_axis_y]);
            }
        }
        // Custom symbolic marks on the x axis (e.g. -fc, 0, fc, fs/2, fs).
        for (v, label) in &sp.x_marks {
            if *v < xa.min - 1e-9 || *v > xa.max + 1e-9 {
                continue;
            }
            let xx = fx(*v);
            o.line(
                xx,
                x_axis_y - tick * 1.25,
                xx,
                x_axis_y + tick * 1.25,
                axis_w * 0.9,
                None,
            );
            if !label.is_empty() {
                let left = if v.abs() < 1e-9 && (xx - y_axis_x).abs() < 0.5 {
                    xx - g.width(label, size) - size * 0.3
                } else {
                    xx - g.width(label, size) / 2.0
                };
                let base = x_axis_y + tick + size * 1.25;
                number(o, true, *v, label, left, base, [xx, x_axis_y]);
            }
        }
    }
    if sp.y_log {
        for k in ya.min.ceil() as i32..=ya.max.floor() as i32 {
            let yy = py + ph - frac(10f64.powi(k), ya.min, ya.max, true) * ph;
            o.line(y_axis_x - tick, yy, y_axis_x + tick, yy, axis_w * 0.8, None);
            if sp.hide_y_nums {
                continue;
            }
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
        let x_has_zero = !sp.x_log && !sp.hide_x_nums && xa.min <= 0.0 && xa.max >= 0.0;
        for (i, v) in ticks(ya.min, ya.max, ya.step).into_iter().enumerate() {
            let yy = fy(v);
            if i % tym == 0 {
                o.line(y_axis_x - tick, yy, y_axis_x + tick, yy, axis_w * 0.8, None);
            }
            if sp.hide_y_nums || i % ym != 0 || (v.abs() < 1e-9 && x_has_zero) {
                continue;
            }
            let s = y_label(sp, v, ya.step);
            let left = y_axis_x - tick - size * 0.35 - g.width(&s, size);
            number(o, false, v, &s, left, yy + size * 0.5, [y_axis_x, yy]);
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

/// The whole built-in handwriting, its points joined to pen lines: the signs of the axis titles below and those of
/// `hand_letters`, which wins where both have one.
static BUILT_IN: std::sync::LazyLock<BTreeMap<char, Glyph>> = std::sync::LazyLock::new(|| {
    let mut map = crate::hand_letters::LETTERS.clone();
    let titles = (' '..='~').chain("ΔτσκµμφΩω·∗°".chars());
    for c in titles {
        if let (Some((width, lines)), false) = (title_glyph(c), map.contains_key(&c)) {
            let strokes = lines
                .iter()
                .map(|l| {
                    let points: Vec<[f64; 2]> = l.iter().map(|&(x, y)| [x, y]).collect();
                    crate::hand_letters::smooth(&points)
                        .into_iter()
                        .flatten()
                        .collect()
                })
                .collect();
            map.insert(c, Glyph { width, strokes });
        }
    }
    map.insert('j', builtin_j());
    map
});

/// Single-stroke handwriting for the titles: digit height 1, y = 0 top edge, y = 1 baseline.
fn title_glyph(c: char) -> Option<(f64, Lines)> {
    Some(match c {
        'Δ' => (
            0.82,
            &[&[(0.03, 0.98), (0.40, 0.04), (0.79, 0.98), (0.03, 0.98)]],
        ),
        // Greek letters and operators of the signal names (2026-12-20): τ of a correlation, σ, κ, · and ∗.
        'τ' => (
            0.5,
            &[
                &[(0.02, 0.48), (0.12, 0.40), (0.48, 0.40)],
                &[(0.26, 0.41), (0.22, 0.84), (0.28, 0.99), (0.40, 0.95)],
            ],
        ),
        'σ' => (
            0.56,
            &[&[
                (0.54, 0.40),
                (0.26, 0.42),
                (0.08, 0.56),
                (0.05, 0.80),
                (0.18, 0.98),
                (0.36, 0.96),
                (0.46, 0.76),
                (0.40, 0.52),
                (0.26, 0.42),
            ]],
        ),
        'κ' => (
            0.48,
            &[
                &[(0.06, 0.40), (0.05, 1.0)],
                &[(0.42, 0.40), (0.07, 0.72), (0.44, 1.0)],
            ],
        ),
        '·' => (
            0.22,
            &[&[
                (0.09, 0.60),
                (0.12, 0.62),
                (0.13, 0.66),
                (0.10, 0.68),
                (0.08, 0.64),
                (0.09, 0.60),
            ]],
        ),
        '∗' => (
            0.46,
            &[
                &[(0.23, 0.36), (0.23, 0.80)],
                &[(0.04, 0.47), (0.42, 0.69)],
                &[(0.04, 0.69), (0.42, 0.47)],
            ],
        ),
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
        // Built-in handwriting (user wish 2026-12-14): digits and the letters of common axis names, single strokes
        // like a quick hand, so a chart needs no recorded digits.
        '0' => (
            0.54,
            &[&[
                (0.31, 0.02),
                (0.15, 0.10),
                (0.06, 0.32),
                (0.04, 0.60),
                (0.11, 0.86),
                (0.26, 0.99),
                (0.42, 0.93),
                (0.51, 0.69),
                (0.52, 0.38),
                (0.45, 0.12),
                (0.32, 0.02),
                (0.21, 0.07),
            ]],
        ),
        '1' => (
            0.30,
            &[&[
                (0.03, 0.24),
                (0.13, 0.14),
                (0.25, 0.01),
                (0.24, 0.5),
                (0.23, 1.0),
            ]],
        ),
        '2' => (
            0.52,
            &[&[
                (0.05, 0.22),
                (0.14, 0.07),
                (0.30, 0.0),
                (0.44, 0.06),
                (0.49, 0.22),
                (0.43, 0.43),
                (0.26, 0.65),
                (0.04, 0.98),
                (0.27, 0.97),
                (0.52, 0.98),
            ]],
        ),
        '3' => (
            0.50,
            &[&[
                (0.06, 0.10),
                (0.22, 0.01),
                (0.40, 0.04),
                (0.46, 0.20),
                (0.37, 0.37),
                (0.20, 0.45),
                (0.36, 0.49),
                (0.48, 0.63),
                (0.47, 0.83),
                (0.32, 0.98),
                (0.15, 0.98),
                (0.03, 0.88),
            ]],
        ),
        '4' => (
            0.56,
            &[
                &[
                    (0.38, 0.0),
                    (0.20, 0.35),
                    (0.03, 0.68),
                    (0.30, 0.67),
                    (0.55, 0.66),
                ],
                &[(0.41, 0.38), (0.40, 0.70), (0.39, 1.0)],
            ],
        ),
        '5' => (
            0.50,
            &[&[
                (0.46, 0.02),
                (0.12, 0.03),
                (0.08, 0.42),
                (0.25, 0.36),
                (0.42, 0.44),
                (0.49, 0.64),
                (0.44, 0.86),
                (0.28, 0.99),
                (0.12, 0.96),
                (0.02, 0.86),
            ]],
        ),
        '6' => (
            0.52,
            &[&[
                (0.42, 0.03),
                (0.25, 0.14),
                (0.11, 0.36),
                (0.05, 0.62),
                (0.10, 0.88),
                (0.26, 0.99),
                (0.42, 0.92),
                (0.49, 0.74),
                (0.42, 0.56),
                (0.26, 0.52),
                (0.11, 0.60),
                (0.06, 0.72),
            ]],
        ),
        '7' => (
            0.52,
            &[
                &[
                    (0.03, 0.03),
                    (0.28, 0.02),
                    (0.51, 0.02),
                    (0.38, 0.30),
                    (0.25, 0.62),
                    (0.17, 1.0),
                ],
                &[(0.13, 0.52), (0.42, 0.50)],
            ],
        ),
        '8' => (
            0.50,
            &[&[
                (0.40, 0.10),
                (0.26, 0.01),
                (0.11, 0.07),
                (0.08, 0.24),
                (0.24, 0.42),
                (0.42, 0.58),
                (0.47, 0.80),
                (0.33, 0.98),
                (0.14, 0.97),
                (0.04, 0.80),
                (0.10, 0.60),
                (0.26, 0.45),
                (0.40, 0.30),
                (0.42, 0.14),
                (0.38, 0.08),
            ]],
        ),
        '9' => (
            0.50,
            &[&[
                (0.44, 0.28),
                (0.36, 0.42),
                (0.20, 0.46),
                (0.06, 0.36),
                (0.06, 0.15),
                (0.20, 0.02),
                (0.38, 0.04),
                (0.46, 0.20),
                (0.44, 0.55),
                (0.38, 1.0),
            ]],
        ),
        '-' => (0.40, &[&[(0.02, 0.56), (0.38, 0.54)]]),
        ',' => (0.16, &[&[(0.10, 0.88), (0.10, 1.0), (0.04, 1.14)]]),
        '.' => (0.12, &[&[(0.05, 0.94), (0.07, 1.0)]]),
        't' => (
            0.40,
            &[
                &[
                    (0.18, 0.10),
                    (0.17, 0.60),
                    (0.20, 0.92),
                    (0.30, 1.0),
                    (0.40, 0.95),
                ],
                &[(0.02, 0.40), (0.38, 0.39)],
            ],
        ),
        'x' => (
            0.48,
            &[&[(0.03, 0.42), (0.45, 1.0)], &[(0.45, 0.42), (0.03, 1.0)]],
        ),
        'y' => (
            0.50,
            &[
                &[(0.04, 0.42), (0.24, 0.86)],
                &[(0.46, 0.42), (0.30, 0.85), (0.18, 1.15), (0.06, 1.28)],
            ],
        ),
        'f' => (
            0.42,
            &[
                &[
                    (0.40, 0.05),
                    (0.30, 0.0),
                    (0.20, 0.06),
                    (0.17, 0.35),
                    (0.16, 1.0),
                ],
                &[(0.02, 0.42), (0.36, 0.41)],
            ],
        ),
        'u' => (
            0.50,
            &[&[
                (0.04, 0.42),
                (0.05, 0.82),
                (0.16, 0.99),
                (0.32, 0.96),
                (0.44, 0.80),
                (0.45, 0.42),
                (0.45, 1.0),
            ]],
        ),
        'h' => (
            0.50,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[
                    (0.05, 0.62),
                    (0.18, 0.45),
                    (0.34, 0.43),
                    (0.43, 0.58),
                    (0.43, 1.0),
                ],
            ],
        ),
        's' => (
            0.40,
            &[&[
                (0.36, 0.46),
                (0.22, 0.42),
                (0.08, 0.48),
                (0.08, 0.62),
                (0.30, 0.72),
                (0.38, 0.86),
                (0.26, 0.99),
                (0.10, 0.98),
                (0.02, 0.92),
            ]],
        ),
        'e' => (
            0.46,
            &[&[
                (0.06, 0.72),
                (0.40, 0.70),
                (0.40, 0.55),
                (0.28, 0.43),
                (0.12, 0.46),
                (0.04, 0.66),
                (0.08, 0.90),
                (0.22, 1.0),
                (0.40, 0.94),
            ]],
        ),
        'r' => (
            0.38,
            &[
                &[(0.06, 0.42), (0.06, 1.0)],
                &[(0.06, 0.62), (0.18, 0.46), (0.36, 0.43)],
            ],
        ),
        'v' => (0.46, &[&[(0.03, 0.42), (0.22, 1.0), (0.43, 0.42)]]),
        'k' => (
            0.46,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[(0.42, 0.42), (0.06, 0.72)],
                &[(0.18, 0.64), (0.44, 1.0)],
            ],
        ),
        'm' => (
            0.72,
            &[
                &[(0.04, 0.42), (0.04, 1.0)],
                &[
                    (0.04, 0.58),
                    (0.14, 0.44),
                    (0.26, 0.44),
                    (0.34, 0.58),
                    (0.35, 1.0),
                ],
                &[
                    (0.35, 0.58),
                    (0.45, 0.44),
                    (0.58, 0.44),
                    (0.66, 0.58),
                    (0.67, 1.0),
                ],
            ],
        ),
        'R' => (
            0.55,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[
                    (0.06, 0.02),
                    (0.32, 0.01),
                    (0.47, 0.12),
                    (0.45, 0.36),
                    (0.28, 0.48),
                    (0.07, 0.50),
                ],
                &[(0.24, 0.50), (0.52, 1.0)],
            ],
        ),
        'I' => (0.12, &[&[(0.06, 0.0), (0.06, 1.0)]]),
        'T' => (
            0.56,
            &[&[(0.02, 0.02), (0.54, 0.01)], &[(0.28, 0.02), (0.27, 1.0)]],
        ),
        'ω' => (
            0.66,
            &[&[
                (0.10, 0.45),
                (0.03, 0.70),
                (0.10, 0.95),
                (0.22, 0.98),
                (0.32, 0.80),
                (0.33, 0.62),
                (0.34, 0.80),
                (0.44, 0.98),
                (0.56, 0.95),
                (0.63, 0.70),
                (0.56, 0.45),
            ]],
        ),
        'π' => (
            0.62,
            &[
                &[(0.02, 0.46), (0.14, 0.40), (0.58, 0.40)],
                &[(0.20, 0.41), (0.18, 0.75), (0.12, 1.0)],
                &[(0.44, 0.41), (0.43, 0.82), (0.48, 0.98), (0.58, 0.95)],
            ],
        ),
        '/' => (0.40, &[&[(0.36, 0.02), (0.04, 1.05)]]),
        '[' => (
            0.28,
            &[&[(0.24, -0.08), (0.06, -0.08), (0.06, 1.12), (0.24, 1.12)]],
        ),
        ']' => (
            0.28,
            &[&[(0.04, -0.08), (0.22, -0.08), (0.22, 1.12), (0.04, 1.12)]],
        ),
        '+' => (
            0.46,
            &[&[(0.04, 0.55), (0.42, 0.55)], &[(0.23, 0.34), (0.23, 0.76)]],
        ),
        '=' => (
            0.46,
            &[&[(0.04, 0.44), (0.42, 0.44)], &[(0.04, 0.68), (0.42, 0.68)]],
        ),
        '−' => (0.40, &[&[(0.02, 0.56), (0.38, 0.54)]]),
        '_' => (0.44, &[&[(0.02, 1.05), (0.42, 1.05)]]),
        '^' => (0.36, &[&[(0.04, 0.32), (0.18, 0.08), (0.32, 0.32)]]),
        ' ' => (0.34, &[]),
        'c' => (
            0.42,
            &[&[
                (0.38, 0.48),
                (0.24, 0.42),
                (0.10, 0.50),
                (0.04, 0.70),
                (0.10, 0.92),
                (0.24, 0.99),
                (0.39, 0.92),
            ]],
        ),
        'a' => (
            0.48,
            &[
                &[
                    (0.40, 0.52),
                    (0.24, 0.42),
                    (0.08, 0.54),
                    (0.04, 0.76),
                    (0.12, 0.96),
                    (0.28, 0.98),
                    (0.40, 0.82),
                ],
                &[(0.42, 0.44), (0.42, 1.0)],
            ],
        ),
        'b' => (
            0.50,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[
                    (0.06, 0.56),
                    (0.22, 0.42),
                    (0.40, 0.50),
                    (0.46, 0.72),
                    (0.38, 0.94),
                    (0.20, 0.99),
                    (0.05, 0.88),
                ],
            ],
        ),
        'g' => (
            0.48,
            &[
                &[
                    (0.40, 0.52),
                    (0.24, 0.42),
                    (0.08, 0.54),
                    (0.04, 0.74),
                    (0.14, 0.92),
                    (0.30, 0.92),
                    (0.42, 0.78),
                ],
                &[(0.42, 0.44), (0.40, 1.12), (0.28, 1.28), (0.10, 1.24)],
            ],
        ),
        'l' => (0.18, &[&[(0.09, 0.0), (0.08, 0.92), (0.14, 1.0)]]),
        'o' => (
            0.46,
            &[&[
                (0.24, 0.42),
                (0.08, 0.52),
                (0.04, 0.72),
                (0.10, 0.92),
                (0.24, 0.99),
                (0.38, 0.90),
                (0.42, 0.70),
                (0.36, 0.50),
                (0.24, 0.42),
            ]],
        ),
        'p' => (
            0.50,
            &[
                &[(0.06, 0.42), (0.05, 1.28)],
                &[
                    (0.06, 0.54),
                    (0.22, 0.42),
                    (0.40, 0.50),
                    (0.45, 0.72),
                    (0.36, 0.94),
                    (0.20, 0.98),
                    (0.06, 0.88),
                ],
            ],
        ),
        'q' => (
            0.50,
            &[
                &[
                    (0.42, 0.54),
                    (0.26, 0.42),
                    (0.08, 0.52),
                    (0.04, 0.74),
                    (0.14, 0.94),
                    (0.30, 0.96),
                    (0.42, 0.84),
                ],
                &[(0.43, 0.44), (0.42, 1.28)],
            ],
        ),
        'w' => (
            0.68,
            &[&[
                (0.03, 0.42),
                (0.18, 0.98),
                (0.34, 0.54),
                (0.50, 0.98),
                (0.65, 0.42),
            ]],
        ),
        'z' => (
            0.46,
            &[&[(0.04, 0.44), (0.42, 0.44), (0.04, 0.98), (0.44, 0.98)]],
        ),
        'H' => (
            0.58,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[(0.52, 0.0), (0.51, 1.0)],
                &[(0.06, 0.48), (0.52, 0.48)],
            ],
        ),
        'X' => (
            0.56,
            &[&[(0.04, 0.02), (0.52, 1.0)], &[(0.52, 0.02), (0.04, 1.0)]],
        ),
        'Y' => (
            0.56,
            &[
                &[(0.04, 0.02), (0.28, 0.50)],
                &[(0.52, 0.02), (0.28, 0.50), (0.27, 1.0)],
            ],
        ),
        'Z' => (
            0.54,
            &[&[(0.04, 0.02), (0.50, 0.02), (0.04, 0.98), (0.52, 0.98)]],
        ),
        'F' => (
            0.50,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[(0.06, 0.02), (0.48, 0.02)],
                &[(0.06, 0.48), (0.38, 0.48)],
            ],
        ),
        'G' => (
            0.60,
            &[&[
                (0.54, 0.16),
                (0.36, 0.02),
                (0.14, 0.12),
                (0.04, 0.46),
                (0.10, 0.84),
                (0.30, 0.99),
                (0.50, 0.90),
                (0.54, 0.56),
                (0.32, 0.56),
            ]],
        ),
        'S' => (
            0.52,
            &[&[
                (0.46, 0.12),
                (0.30, 0.02),
                (0.10, 0.10),
                (0.08, 0.30),
                (0.36, 0.52),
                (0.48, 0.74),
                (0.36, 0.96),
                (0.14, 0.98),
                (0.04, 0.86),
            ]],
        ),
        'C' => (
            0.54,
            &[&[
                (0.50, 0.14),
                (0.32, 0.02),
                (0.12, 0.16),
                (0.04, 0.50),
                (0.12, 0.86),
                (0.32, 0.99),
                (0.50, 0.86),
            ]],
        ),
        'D' => (
            0.58,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[
                    (0.06, 0.02),
                    (0.32, 0.04),
                    (0.50, 0.24),
                    (0.54, 0.52),
                    (0.46, 0.82),
                    (0.28, 0.98),
                    (0.05, 1.0),
                ],
            ],
        ),
        'E' => (
            0.50,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[(0.06, 0.02), (0.48, 0.02)],
                &[(0.06, 0.48), (0.38, 0.48)],
                &[(0.05, 0.98), (0.48, 0.98)],
            ],
        ),
        'J' => (
            0.58,
            &[
                &[(0.12, 0.03), (0.55, 0.02)],
                &[
                    (0.43, 0.03),
                    (0.42, 0.70),
                    (0.39, 0.86),
                    (0.30, 0.96),
                    (0.17, 0.98),
                    (0.07, 0.93),
                    (0.02, 0.79),
                ],
            ],
        ),
        'K' => (
            0.54,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[(0.50, 0.04), (0.06, 0.52)],
                &[(0.20, 0.40), (0.52, 1.0)],
            ],
        ),
        'L' => (0.48, &[&[(0.06, 0.0), (0.05, 0.98), (0.46, 0.98)]]),
        'M' => (
            0.76,
            &[&[
                (0.05, 1.0),
                (0.06, 0.02),
                (0.38, 0.62),
                (0.70, 0.02),
                (0.71, 1.0),
            ]],
        ),
        'N' => (
            0.60,
            &[&[(0.05, 1.0), (0.06, 0.02), (0.54, 0.98), (0.55, 0.0)]],
        ),
        // For the units the transforms write (t/µs, f/MHz).
        'µ' | 'μ' => (
            0.50,
            &[&[
                (0.05, 1.28),
                (0.04, 0.42),
                (0.05, 0.82),
                (0.16, 0.99),
                (0.32, 0.96),
                (0.44, 0.80),
                (0.45, 0.42),
                (0.45, 1.0),
            ]],
        ),
        'O' => (
            0.60,
            &[&[
                (0.30, 0.02),
                (0.10, 0.16),
                (0.04, 0.50),
                (0.10, 0.84),
                (0.30, 0.99),
                (0.50, 0.84),
                (0.56, 0.50),
                (0.50, 0.16),
                (0.30, 0.02),
            ]],
        ),
        'P' => (
            0.54,
            &[
                &[(0.06, 0.0), (0.05, 1.0)],
                &[
                    (0.06, 0.02),
                    (0.34, 0.02),
                    (0.48, 0.14),
                    (0.46, 0.38),
                    (0.30, 0.50),
                    (0.06, 0.50),
                ],
            ],
        ),
        'U' => (
            0.58,
            &[&[
                (0.06, 0.02),
                (0.06, 0.74),
                (0.18, 0.96),
                (0.38, 0.96),
                (0.52, 0.74),
                (0.52, 0.02),
            ]],
        ),
        'V' => (0.56, &[&[(0.04, 0.02), (0.28, 1.0), (0.52, 0.02)]]),
        'W' => (
            0.78,
            &[&[
                (0.04, 0.02),
                (0.20, 1.0),
                (0.39, 0.36),
                (0.58, 1.0),
                (0.74, 0.02),
            ]],
        ),
        _ => return None,
    })
}

/// Writes a title from `at` (left end of the baseline); `up` runs it from the bottom upward.
fn emit_title(
    glyphs: &Glyphs,
    o: &mut Out,
    text: &str,
    at: (f64, f64),
    size: f64,
    lw: f64,
    up: bool,
) {
    let mut cx = 0.0;
    let lw = if glyphs.print {
        size * crate::hand_letters::PRINT_PEN
    } else {
        lw
    };
    for c in text.chars() {
        let g = glyphs.glyph(c);
        if let Some((k, off, rings)) = glyphs.outline(c) {
            o.print(o.color, rings, |[x, y]| {
                let (u, v) = (cx + (off[0] + x * k) * size, (off[1] + y * k - 1.0) * size);
                if up {
                    [at.0 + v, at.1 - u]
                } else {
                    [at.0 + u, at.1 + v]
                }
            });
        }
        if let Some(glyph) = &g {
            for st in &glyph.strokes {
                let pts: Vec<f64> = st
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|&[x, y]| {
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
        cx += g.map_or(0.5, |g| g.width) * size + GAP * size;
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
    fn bounds(l: f64, t: f64, r: f64, b: f64) -> crate::geom::Bounds {
        crate::geom::Bounds { l, t, r, b }
    }

    #[test]
    fn a_result_goes_right_of_its_source_inside_the_window() {
        let source = bounds(100.0, 300.0, 400.0, 500.0);
        let view = bounds(0.0, 250.0, 1000.0, 900.0);
        let (x, y) = place_beside(
            source,
            (300.0, 200.0),
            Some(view),
            Some((1200.0, 2000.0)),
            &[source],
        );
        assert_eq!((x, y), (432.0, 300.0));
    }

    #[test]
    fn a_result_never_lands_above_the_window_or_on_another_chart() {
        // The source sits at the top of the window: the result slides down into view instead of up.
        let source = bounds(100.0, 260.0, 400.0, 460.0);
        let view = bounds(0.0, 250.0, 1000.0, 900.0);
        let (_, y) = place_beside(source, (300.0, 400.0), Some(view), None, &[source]);
        assert!(y >= 250.0, "{y}");
        // Right of it is taken by another chart: below then.
        let other = bounds(430.0, 250.0, 800.0, 700.0);
        let (x, y) = place_beside(source, (300.0, 200.0), Some(view), None, &[source, other]);
        assert_eq!((x, y), (100.0, 492.0));
        let r = bounds(x, y, x + 300.0, y + 200.0);
        assert!(r.b <= view.b && r.t >= view.t);
    }

    #[test]
    fn a_result_can_shrink_into_the_remaining_space() {
        let source = crate::geom::Bounds {
            l: 0.,
            t: 0.,
            r: 320.,
            b: 500.,
        };
        let (x, y, k) = fit_result(source, (320., 200.), None, Some((580., 500.)), &[source]);
        assert!(k < 1. && x >= 320. && x + 320. * k <= 580. && y + 200. * k <= 500.);
    }

    #[test]
    fn without_room_in_the_window_the_result_still_finds_a_free_place() {
        let source = bounds(0.0, 0.0, 300.0, 200.0);
        let view = bounds(0.0, 0.0, 320.0, 220.0);
        let (x, y) = place_beside(
            source,
            (300.0, 200.0),
            Some(view),
            Some((600.0, 800.0)),
            &[source],
        );
        let r = bounds(x, y, x + 300.0, y + 200.0);
        assert!(
            r.l >= r.r.min(0.0)
                && !(r.l < source.r && r.r > source.l && r.t < source.b && r.b > source.t)
        );
    }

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
        // Free but off the page (right of a wide source): onto the page, still beside the writing.
        let (x, y) = free_spot((452.0, 110.0), (380.0, 170.0), (595.0, 842.0), &[text]);
        assert!(x + 380.0 <= 595.0 + 1e-9, "{x}");
        assert!(x + 380.0 <= text.l || x >= text.r || y + 170.0 <= text.t || y >= text.b);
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
        // Without recorded digits the built-in handwriting labels the axes (user wish 2026-12-14).
        let builtin = build(&d, &Glyphs::default());
        let digits = |list: &[Stroke]| list.iter().filter(|s| s.c == DEFAULT_COLOR).count();
        assert!(digits(&builtin) > 22, "{}", digits(&builtin));
    }

    #[test]
    fn a_signal_chart_has_names_and_a_hand_drawn_one_wobbles() {
        let plain = Spec::signal();
        let mut map = Map::new();
        plain.write_into(&mut map);
        assert_eq!(Spec::from_map(&map), plain, "names survive the file");
        let clean = build(&geo(plain.clone()), &Glyphs::default());
        let named = build(
            &geo(Spec {
                x_name: String::new(),
                y_name: String::new(),
                ..plain.clone()
            }),
            &Glyphs::default(),
        );
        // t is two strokes, x(t) six.
        assert_eq!(clean.len(), named.len() + 8);
        let sketched = Spec {
            sketch: Some((7, 1.0)),
            ..plain
        };
        let mut map = Map::new();
        sketched.write_into(&mut map);
        assert_eq!(Spec::from_map(&map).sketch, Some((7, 1.0)));
        let hand = build(&geo(sketched), &Glyphs::default());
        assert!(hand.len() > clean.len(), "axes drawn twice like by hand");
        assert!(frame_of(&geo(Spec {
            grid: 3,
            ..Spec::signal()
        }))
        .is_some());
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
            // Dotted grid lines run straight across the whole plot area, as straight as a hand draws them.
            let dotted: Vec<_> = strokes.iter().filter(|s| s.d == Some(2)).collect();
            assert!(dotted.len() >= 4, "{}", dotted.len());
            let spread = |s: &Stroke, i: usize| {
                let v = s.p.iter().skip(i).step_by(3);
                v.clone().fold(f64::MIN, |m, v| m.max(*v)) - v.fold(f64::MAX, |m, v| m.min(*v))
            };
            assert!(dotted
                .iter()
                .all(|s| spread(s, 0).min(spread(s, 1)) < 4.0
                    && spread(s, 0).max(spread(s, 1)) > 60.0));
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
        for c in "|A(jΩ)indBφ°H(f)ω Hz".chars().filter(|c| *c != ' ') {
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

    #[test]
    fn pi_formatting_and_new_spec_fields_round_trip() {
        use std::f64::consts::{FRAC_PI_2, PI};
        assert_eq!(format_pi(-PI, FRAC_PI_2), "-π");
        assert_eq!(format_pi(-FRAC_PI_2, FRAC_PI_2), "-π/2");
        assert_eq!(format_pi(0.0, FRAC_PI_2), "0");
        assert_eq!(format_pi(FRAC_PI_2, FRAC_PI_2), "π/2");
        assert_eq!(format_pi(PI, FRAC_PI_2), "π");
        assert_eq!(format_pi(2.0 * PI, FRAC_PI_2), "2π");

        let mut spec = Spec::unit_circle();
        spec.poles = vec![[0.5, 0.5], [0.5, -0.5]];
        spec.zeros = vec![[-1.0, 0.0]];
        assert!(spec.is_stable());
        spec.poles.push([1.2, 0.0]);
        assert!(!spec.is_stable());
        spec.hide_x_nums = true;
        spec.hide_y_nums = true;
        spec.x_pi = true;
        spec.x_marks = Spec::parse_x_marks("-fc, 0, fc, fs/2", -4.0, 4.0);
        assert_eq!(spec.x_marks.len(), 4);
        assert_eq!(spec.x_marks[1], (0.0, "0".into()));

        let mut map = Map::new();
        spec.write_into(&mut map);
        let back = Spec::from_map(&map);
        assert!(back.hide_x_nums);
        assert!(back.hide_y_nums);
        assert!(back.x_pi);
        assert!(back.unit_circle);
        assert_eq!(back.poles.len(), 3);
        assert_eq!(back.zeros.len(), 1);
        assert_eq!(back.x_marks.len(), 4);
    }

    #[test]
    fn hidden_numbers_reduce_strokes_and_unit_circle_draws_circle_and_poles() {
        let g = Glyphs::default();
        let plain = build(&geo(Spec::signal()), &g);
        let hidden = build(
            &geo(Spec {
                hide_x_nums: true,
                hide_y_nums: true,
                ..Spec::signal()
            }),
            &g,
        );
        assert!(hidden.len() < plain.len());

        let mut uc = Spec::unit_circle();
        let base_count = build(&geo(uc.clone()), &g).len();
        uc.poles = vec![[0.5, 0.25]];
        uc.zeros = vec![[-0.5, 0.0]];
        let with_pz = build(&geo(uc), &g);
        assert!(with_pz.len() >= base_count + 3);
    }
}
