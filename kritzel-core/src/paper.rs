//! Paper templates on demand: patterns of lines, dots and boxes for every page size, every spacing and every
//! paper color, without bundled files. The geometry comes from the template generator
//! `docs/referenzen/paper-templates/generator/paper_templates.py` (mm, origin top left) and is checked against its SVG
//! output (`tests/paper.rs`, golden files in `tests/golden/paper/`).
//!
//! The older templates `BLANK`, `LINED`, `GRID` and `DOTS` (legacy Android app) are still drawn by the UI itself so
//! existing notebooks look the same. All other templates are provided by [`marks`] in page points.
//!
//! Tempo: [`marks`] computes once per page (A4 graph paper about 470 lines, dot grid about 2300 dots, under
//! 0.1 ms); the UI keeps the result per format in memory and only draws the visible part per frame.

/// Dark reading view ("Dunkel anzeigen", GitHub #2): the lightness of a color is turned over while hue and
/// saturation stay (in HSL: `L → 1 − L`), then squeezed between a soft black and a soft white. White paper becomes
/// dark gray, black text light gray, a yellow highlight stays yellow, dark blue ink becomes light blue.
pub fn night([r, g, b]: [u8; 3]) -> [u8; 3] {
    const LOW: u16 = 0x1E;
    const HIGH: u16 = 0xE4;
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let shift = 255 - i16::from(max) - i16::from(min);
    let turn = |c: u8| {
        let c = (i16::from(c) + shift).clamp(0, 255) as u16;
        (LOW + c * (HIGH - LOW) / 255) as u8
    };
    [turn(r), turn(g), turn(b)]
}

/// [`night`] for a buffer of RGBA pixels (alpha unchanged).
pub fn night_rgba(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let [r, g, b] = night([px[0], px[1], px[2]]);
        px[..3].copy_from_slice(&[r, g, b]);
    }
}

/// Page points per millimeter (pages are measured in PDF points, A4 = 595 × 842).
pub const PT_PER_MM: f64 = 72.0 / 25.4;

use serde::Serialize;

/// Color role of a pattern part. The color follows from the paper color ([`colors`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Fine line (rows, millimeter lines).
    Line,
    /// Stronger line or dot (header line, frame, staves, dots).
    Major,
    /// Colored margin (legal paper).
    Accent,
}

/// A part of the pattern in page points. Widths and radii in points too.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Mark {
    Line {
        a: [f64; 2],
        b: [f64; 2],
        role: Role,
        width: f64,
        /// Dash and gap in points.
        dash: Option<[f64; 2]>,
        /// Only useful up close (1 mm lines of the graph paper); the UI leaves them out when they run together on
        /// screen.
        fine: bool,
    },
    Dot {
        at: [f64; 2],
        r: f64,
        role: Role,
    },
    Rect {
        min: [f64; 2],
        size: [f64; 2],
        role: Role,
        width: f64,
    },
}

impl Mark {
    /// Bounding rectangle `[x0, y0, x1, y1]` including the stroke width, for clipping to the visible area.
    pub fn bounds(&self) -> [f64; 4] {
        match *self {
            Mark::Line { a, b, width, .. } => {
                let h = width / 2.0;
                [
                    a[0].min(b[0]) - h,
                    a[1].min(b[1]) - h,
                    a[0].max(b[0]) + h,
                    a[1].max(b[1]) + h,
                ]
            }
            Mark::Dot { at, r, .. } => [at[0] - r, at[1] - r, at[0] + r, at[1] + r],
            Mark::Rect {
                min, size, width, ..
            } => {
                let h = width / 2.0;
                [
                    min[0] - h,
                    min[1] - h,
                    min[0] + size[0] + h,
                    min[1] + size[1] + h,
                ]
            }
        }
    }
}

/// A selectable template.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Value in `PageRef::tpl`.
    pub id: &'static str,
    pub label: &'static str,
    /// Group in the picker.
    pub group: &'static str,
    /// Meaning of the spacing (`sp`) for this template, `None` without adjustable spacing.
    pub spacing: Option<Spacing>,
}

/// Adjustable spacing of a template, in millimeters.
#[derive(Clone, Copy, Debug)]
pub struct Spacing {
    pub label: &'static str,
    /// Default when the page carries no `sp`. `0.0`: depends on the page size (staves).
    pub default_mm: f64,
    pub min_mm: f64,
    pub max_mm: f64,
}

const fn sp(label: &'static str, default_mm: f64, min_mm: f64, max_mm: f64) -> Option<Spacing> {
    Some(Spacing {
        label,
        default_mm,
        min_mm,
        max_mm,
    })
}

/// Groups in picker order.
pub const GROUPS: [&str; 4] = ["Einfach", "Schreiben", "Mathe und Technik", "Musik"];

/// All templates in picker order. The first four are the older templates (legacy Android app), whose
/// spacings in points apply as before: "Liniert" (lined) 28 pt, "Kariert" (grid) and "Gepunktet" (dotted) 20 pt.
pub const STYLES: [Style; 17] = [
    Style {
        id: "BLANK",
        label: "Leer",
        group: "Einfach",
        spacing: None,
    },
    Style {
        id: "LINED",
        label: "Liniert",
        group: "Einfach",
        spacing: sp("Zeilenabstand", 28.0 / PT_PER_MM, 4.0, 14.0),
    },
    Style {
        id: "GRID",
        label: "Kariert",
        group: "Einfach",
        spacing: sp("Häuschengrösse", 20.0 / PT_PER_MM, 3.0, 12.0),
    },
    Style {
        id: "DOTS",
        label: "Gepunktet",
        group: "Einfach",
        spacing: sp("Punktabstand", 20.0 / PT_PER_MM, 3.0, 12.0),
    },
    Style {
        id: "RULED_NARROW",
        label: "Liniert eng",
        group: "Schreiben",
        spacing: sp("Zeilenabstand", 6.35, 4.0, 12.0),
    },
    Style {
        id: "RULED_WIDE",
        label: "Liniert weit",
        group: "Schreiben",
        spacing: sp("Zeilenabstand", 8.73, 4.0, 14.0),
    },
    Style {
        id: "CORNELL",
        label: "Cornell",
        group: "Schreiben",
        spacing: sp("Zeilenabstand", 7.1, 4.0, 12.0),
    },
    Style {
        id: "LEGAL",
        label: "Legal",
        group: "Schreiben",
        spacing: sp("Zeilenabstand", 8.73, 4.0, 14.0),
    },
    Style {
        id: "CHECKLIST",
        label: "Checkliste",
        group: "Schreiben",
        spacing: sp("Zeilenabstand", 8.73, 6.0, 14.0),
    },
    Style {
        id: "HANDWRITING",
        label: "Schreiblinien",
        group: "Schreiben",
        spacing: sp("Mittellänge", 4.5, 3.0, 8.0),
    },
    Style {
        id: "SQUARED",
        label: "Karo mit Rand",
        group: "Mathe und Technik",
        spacing: sp("Häuschengrösse", 5.0, 3.0, 10.0),
    },
    Style {
        id: "DOTTED",
        label: "Punktraster",
        group: "Mathe und Technik",
        spacing: sp("Punktabstand", 5.0, 3.0, 10.0),
    },
    Style {
        id: "GRAPH_MM",
        label: "Millimeterpapier",
        group: "Mathe und Technik",
        spacing: None,
    },
    // Engineering blueprint (GitHub #2): white grid on blue paper, a stronger line every five squares and a frame.
    Style {
        id: "BLUEPRINT",
        label: "Blaupause",
        group: "Mathe und Technik",
        spacing: sp("Häuschengrösse", 5.0, 3.0, 10.0),
    },
    Style {
        id: "ISOMETRIC",
        label: "Isometrisch",
        group: "Mathe und Technik",
        spacing: sp("Punktabstand", 5.0, 3.0, 10.0),
    },
    Style {
        id: "MUSIC",
        label: "Notenlinien",
        group: "Musik",
        spacing: sp("Linienabstand", 0.0, 1.2, 3.0),
    },
    Style {
        id: "GUITAR_TAB",
        label: "Gitarrentabulatur",
        group: "Musik",
        spacing: sp("Saitenabstand", 2.6, 1.8, 4.0),
    },
];

/// The selectable templates.
pub fn styles() -> impl Iterator<Item = &'static Style> {
    STYLES.iter()
}

/// Template for `tpl`, `None` for unknown values.
pub fn style(tpl: &str) -> Option<&'static Style> {
    styles().find(|s| s.id == tpl)
}

/// Is `tpl` a known template (older or new)?
pub fn known(tpl: &str) -> bool {
    style(tpl).is_some()
}

/// Does the UI draw `tpl` itself (older templates) instead of using [`marks`]?
pub fn legacy(tpl: &str) -> bool {
    matches!(tpl, "BLANK" | "LINED" | "GRID" | "DOTS")
}

/// Spacing in millimeters as the page actually uses it: `sp` (points) or the template's default.
/// For staves without `sp` it follows from the page size.
pub fn spacing_mm(tpl: &str, sp_pt: f64, w_pt: f64, h_pt: f64) -> Option<f64> {
    let spacing = style(tpl)?.spacing?;
    if sp_pt.is_finite() && sp_pt > 0.0 {
        return Some(sp_pt / PT_PER_MM);
    }
    if tpl == "MUSIC" {
        return Some(music_staff_mm(w_pt / PT_PER_MM, h_pt / PT_PER_MM) / 4.0);
    }
    Some(spacing.default_mm)
}

fn music_staff_mm(w: f64, h: f64) -> f64 {
    (w.min(h) / 26.0).clamp(6.0, 8.0)
}

/// Picker list for mobile hosts (UniFFI): `[{id, label, group, spacing: {label, default_mm, min_mm, max_mm} | null}]`.
pub fn styles_json() -> String {
    let list: Vec<_> = styles()
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "label": s.label,
                "group": s.group,
                "spacing": s.spacing.map(|sp| serde_json::json!({
                    "label": sp.label,
                    "default_mm": sp.default_mm,
                    "min_mm": sp.min_mm,
                    "max_mm": sp.max_mm,
                })),
            })
        })
        .collect();
    serde_json::Value::from(list).to_string()
}

/// Pattern and colors of a page as JSON for mobile hosts: `{"colors": {line, major, accent}, "marks": [...]}`.
/// Colors as `#rrggbb`. Error for older templates (the host draws those itself) and unknown values.
pub fn marks_json(
    tpl: &str,
    w_pt: f64,
    h_pt: f64,
    sp_pt: f64,
    paper: u32,
) -> Result<String, String> {
    let marks = marks(tpl, w_pt, h_pt, sp_pt)
        .ok_or_else(|| format!("„{tpl}“ hat kein berechnetes Muster."))?;
    let c = colors(paper & 0xFF_FFFF);
    let hex = |v: u32| format!("#{v:06x}");
    Ok(serde_json::json!({
        "colors": {"line": hex(c.line), "major": hex(c.major), "accent": hex(c.accent)},
        "marks": marks,
    })
    .to_string())
}

// ------------------------------------------------------------------------------------------------- Farben

/// Line colors for a paper color (0xRRGGBB): light paper gets darker lines, dark paper lighter ones.
/// Like `Theme.__post_init__` in the generator, so every paper color works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub line: u32,
    pub major: u32,
    pub accent: u32,
}

impl Colors {
    pub fn of(&self, role: Role) -> u32 {
        match role {
            Role::Line => self.line,
            Role::Major => self.major,
            Role::Accent => self.accent,
        }
    }
}

pub fn colors(paper: u32) -> Colors {
    let bg = [
        ((paper >> 16) & 255) as f64 / 255.0,
        ((paper >> 8) & 255) as f64 / 255.0,
        (paper & 255) as f64 / 255.0,
    ];
    let mix = |to: [f64; 3], t: f64| hex([0, 1, 2].map(|i| bg[i] + (to[i] - bg[i]) * t));
    if luminance(bg) > 0.35 {
        Colors {
            line: mix([0.10, 0.12, 0.16], 0.20),
            major: mix([0.10, 0.12, 0.16], 0.38),
            accent: mix([0.85, 0.30, 0.25], 0.55),
        }
    } else {
        Colors {
            line: mix([0.92, 0.93, 0.95], 0.16),
            major: mix([0.92, 0.93, 0.95], 0.30),
            accent: mix([0.95, 0.45, 0.40], 0.45),
        }
    }
}

/// Classic blueprint blue (0xRRGGBB), the paper the "Blaupause" template comes with.
pub const BLUEPRINT_PAPER: u32 = 0x1D4E89;

/// Line colors for template `tpl` on `paper`: like [`colors`], except that a blueprint on dark paper draws clearly
/// white lines (on blue the usual faint lines would almost vanish).
pub fn colors_for(tpl: &str, paper: u32) -> Colors {
    let base = colors(paper);
    if tpl != "BLUEPRINT" || luminance(rgb_of(paper)) > 0.35 {
        return base;
    }
    let bg = rgb_of(paper);
    let mix = |t: f64| hex([0, 1, 2].map(|i| bg[i] + (0.97 - bg[i]) * t));
    Colors {
        line: mix(0.35),
        major: mix(0.6),
        accent: mix(0.9),
    }
}

fn rgb_of(paper: u32) -> [f64; 3] {
    [
        ((paper >> 16) & 255) as f64 / 255.0,
        ((paper >> 8) & 255) as f64 / 255.0,
        (paper & 255) as f64 / 255.0,
    ]
}

/// Paper color after choosing template `tpl` instead of `before` on paper `paper` (`None` = white): the blueprint
/// brings its blue onto white paper, and leaving it takes that blue away again. Every other choice stays.
pub fn paper_for_template(tpl: &str, before: &str, paper: Option<u32>) -> Option<u32> {
    let white = paper.is_none_or(|c| c == 0xFF_FFFF);
    if tpl == "BLUEPRINT" && before != "BLUEPRINT" && white {
        return Some(BLUEPRINT_PAPER);
    }
    if before == "BLUEPRINT" && tpl != "BLUEPRINT" && paper == Some(BLUEPRINT_PAPER) {
        return None;
    }
    paper
}

fn luminance(rgb: [f64; 3]) -> f64 {
    let lin = |c: f64| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

fn hex(rgb: [f64; 3]) -> u32 {
    // Python `round` rounds halves to the even number; rounded the same way so the colors match the generator.
    rgb.iter().fold(0, |acc, c| {
        (acc << 8) | (c.clamp(0.0, 1.0) * 255.0).round_ties_even() as u32
    })
}

// ------------------------------------------------------------------------------------------------- Muster

/// Pattern of template `tpl` for a page `w_pt` × `h_pt` with spacing `sp_pt` (0 = the template's default).
/// `None` for the older templates ([`legacy`]) and unknown values; empty for invalid measures.
pub fn marks(tpl: &str, w_pt: f64, h_pt: f64, sp_pt: f64) -> Option<Vec<Mark>> {
    if legacy(tpl) || !known(tpl) {
        return None;
    }
    let mut p = Page {
        w: w_pt / PT_PER_MM,
        h: h_pt / PT_PER_MM,
        items: Vec::new(),
    };
    let valid = |v: f64| v.is_finite() && v > 0.0 && v < 100_000.0;
    if !valid(p.w) || !valid(p.h) {
        return Some(Vec::new());
    }
    let s = spacing_mm(tpl, sp_pt, w_pt, h_pt).unwrap_or(0.0);
    match tpl {
        "DOTTED" => style_dotted(&mut p, s),
        "RULED_NARROW" | "RULED_WIDE" => ruled(&mut p, s),
        "SQUARED" => style_squared(&mut p, s),
        "GRAPH_MM" => style_graph_mm(&mut p),
        "BLUEPRINT" => style_blueprint(&mut p, s),
        "ISOMETRIC" => style_isometric(&mut p, s),
        "CORNELL" => style_cornell(&mut p, s),
        "LEGAL" => style_legal(&mut p, s),
        "MUSIC" => style_music(&mut p, s),
        "GUITAR_TAB" => staves(&mut p, 6, s, 1.0),
        "CHECKLIST" => style_checklist(&mut p, s),
        "HANDWRITING" => style_handwriting(&mut p, s),
        _ => {}
    }
    Some(p.items.into_iter().map(|m| m.scaled(PT_PER_MM)).collect())
}

/// Pattern of any template, the older ones ([`legacy`]) included, for a page or region `w_pt` × `h_pt`: what file
/// exports draw (SVG; the PDF export draws the older ones with the same geometry). Empty for blank paper, unknown
/// templates, and dot grids too large to be worth writing out.
pub fn pattern(tpl: &str, w_pt: f64, h_pt: f64, sp_pt: f64) -> Vec<Mark> {
    if let Some(marks) = marks(tpl, w_pt, h_pt, sp_pt) {
        return marks;
    }
    if !(w_pt.is_finite() && h_pt.is_finite() && w_pt > 0.0 && h_pt > 0.0) {
        return Vec::new();
    }
    // Spacing of the older templates as in the app: lined 28 pt, grid and dots 20 pt.
    let step = if sp_pt.is_finite() && sp_pt > 0.0 {
        sp_pt.max(2.0)
    } else if tpl == "LINED" {
        28.0
    } else {
        20.0
    };
    let line = |a: [f64; 2], b: [f64; 2], role: Role| Mark::Line {
        a,
        b,
        role,
        width: 0.6,
        dash: None,
        fine: false,
    };
    let mut out = Vec::new();
    match tpl {
        "LINED" => {
            let mut y = 2.0 * step + 8.0;
            while y < h_pt - 20.0 {
                out.push(line([0.0, y], [w_pt, y], Role::Line));
                y += step;
            }
            out.push(line([64.0, 0.0], [64.0, h_pt], Role::Accent));
        }
        "GRID" => {
            let mut x = step;
            while x < w_pt {
                out.push(line([x, 0.0], [x, h_pt], Role::Line));
                x += step;
            }
            let mut y = step;
            while y < h_pt {
                out.push(line([0.0, y], [w_pt, y], Role::Line));
                y += step;
            }
        }
        "DOTS" if (w_pt / step) * (h_pt / step) <= 100_000.0 => {
            let r = dot_radius(step);
            let mut y = step;
            while y < h_pt - 10.0 {
                let mut x = step;
                while x < w_pt - 10.0 {
                    out.push(Mark::Dot {
                        at: [x, y],
                        r,
                        role: Role::Line,
                    });
                    x += step;
                }
                y += step;
            }
        }
        _ => {}
    }
    out
}

/// Only the parts that touch `view` (`[x0, y0, x1, y1]` in page points).
pub fn visible(marks: &[Mark], view: [f64; 4]) -> impl Iterator<Item = &Mark> {
    marks.iter().filter(move |m| {
        let b = m.bounds();
        b[2] >= view[0] && b[0] <= view[2] && b[3] >= view[1] && b[1] <= view[3]
    })
}

impl Mark {
    fn scaled(self, k: f64) -> Mark {
        let s2 = |p: [f64; 2]| [p[0] * k, p[1] * k];
        match self {
            Mark::Line {
                a,
                b,
                role,
                width,
                dash,
                fine,
            } => Mark::Line {
                a: s2(a),
                b: s2(b),
                role,
                width: width * k,
                dash: dash.map(s2),
                fine,
            },
            Mark::Dot { at, r, role } => Mark::Dot {
                at: s2(at),
                r: r * k,
                role,
            },
            Mark::Rect {
                min,
                size,
                role,
                width,
            } => Mark::Rect {
                min: s2(min),
                size: s2(size),
                role,
                width: width * k,
            },
        }
    }
}

/// Lattice on which the pattern's crossings or dots lie: `(step, [x, y] of one of them)` in page points, so that
/// snapping hits exactly what is drawn. `None` for templates without a square lattice (blank, ruled, isometric,
/// music). Graph paper: its 5 mm lines.
pub fn snap_lattice(tpl: &str, w_pt: f64, h_pt: f64, sp_pt: f64) -> Option<(f64, [f64; 2])> {
    match tpl {
        // Older templates, drawn by the UI from the page origin with the spacing in points (default 20).
        "GRID" | "DOTS" => {
            let step = if sp_pt.is_finite() && sp_pt > 0.0 {
                sp_pt.max(2.0)
            } else {
                20.0
            };
            Some((step, [0.0, 0.0]))
        }
        "SQUARED" | "DOTTED" | "GRAPH_MM" => {
            let (step, line_step, margin) = if tpl == "GRAPH_MM" {
                (5.0, 10.0, 8.0)
            } else {
                let s = spacing_mm(tpl, sp_pt, w_pt, h_pt)?;
                (s, s, 5.0)
            };
            let first = |length: f64| grid(length / PT_PER_MM, line_step, margin).first().copied();
            Some((
                step * PT_PER_MM,
                [first(w_pt)? * PT_PER_MM, first(h_pt)? * PT_PER_MM],
            ))
        }
        _ => None,
    }
}

/// Dot radius for a dot spacing (any unit). User request, 2026-11-12, after GoodNotes: small, soft,
/// light gray dots that do not disturb while writing. The diameter is 4.4 % of the spacing (5 mm → 0.22 mm), the color
/// the paper's light line color. The generator draws larger, darker dots (0.35 mm, role "major"); the
/// positions are the same. Also applies to "Gepunktet" (dotted, `DOTS`).
pub fn dot_radius(step: f64) -> f64 {
    step * DOT_RATIO
}

/// Dot radius relative to the dot spacing, see [`dot_radius`].
pub const DOT_RATIO: f64 = 0.022;

/// Page in millimeters during construction, like `Page` in the generator.
struct Page {
    w: f64,
    h: f64,
    items: Vec<Mark>,
}

impl Page {
    fn line(&mut self, a: [f64; 2], b: [f64; 2], role: Role, width: f64) {
        self.items.push(Mark::Line {
            a,
            b,
            role,
            width,
            dash: None,
            fine: false,
        });
    }
    fn hline(&mut self, y: f64, x1: f64, x2: f64, role: Role, width: f64) {
        self.line([x1, y], [x2, y], role, width);
    }
    fn vline(&mut self, x: f64, y1: f64, y2: f64, role: Role, width: f64) {
        self.line([x, y1], [x, y2], role, width);
    }
    fn dot(&mut self, x: f64, y: f64, step: f64) {
        self.items.push(Mark::Dot {
            at: [x, y],
            r: dot_radius(step),
            role: Role::Line,
        });
    }
}

/// Grid positions, centered on the page, with at least `margin` of margin (`_grid`).
fn grid(length: f64, step: f64, margin: f64) -> Vec<f64> {
    let n = ((length - 2.0 * margin) / step + 1e-9).floor();
    if !(0.0..=100_000.0).contains(&n) {
        return Vec::new();
    }
    let n = n as usize;
    let start = (length - n as f64 * step) / 2.0;
    (0..=n).map(|i| start + i as f64 * step).collect()
}

fn top_margin(p: &Page) -> f64 {
    (p.h * 0.07).clamp(12.0, 25.0)
}

fn bottom_edge(p: &Page) -> f64 {
    p.h - (p.h * 0.035).max(8.0)
}

/// Lines from `top` to `bottom` with spacing `spacing` (`_ruled_lines`). Added up continuously as in the generator.
fn ruled_lines(top: f64, bottom: f64, spacing: f64) -> Vec<f64> {
    let mut ys = Vec::new();
    let mut y = top;
    while y <= bottom + 1e-6 && ys.len() < 100_000 {
        ys.push(y);
        y += spacing;
    }
    ys
}

fn style_dotted(p: &mut Page, step: f64) {
    for y in grid(p.h, step, 5.0) {
        for x in grid(p.w, step, 5.0) {
            p.dot(x, y, step);
        }
    }
}

fn ruled(p: &mut Page, spacing: f64) {
    let top = top_margin(p);
    let w = p.w;
    p.hline(top, 0.0, w, Role::Major, 0.3);
    for y in ruled_lines(top, bottom_edge(p), spacing)
        .into_iter()
        .skip(1)
    {
        p.hline(y, 0.0, w, Role::Line, 0.2);
    }
}

fn style_squared(p: &mut Page, step: f64) {
    let (xs, ys) = (grid(p.w, step, 5.0), grid(p.h, step, 5.0));
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
        (xs.first(), xs.last(), ys.first(), ys.last())
    else {
        return;
    };
    for &x in &xs {
        p.vline(x, y0, y1, Role::Line, 0.18);
    }
    for &y in &ys {
        p.hline(y, x0, x1, Role::Line, 0.18);
    }
}

/// Blueprint: a fine grid, every fifth line stronger, inside a drawing frame 8 mm from the edge.
fn style_blueprint(p: &mut Page, step: f64) {
    let (xs, ys) = (grid(p.w, step, 8.0), grid(p.h, step, 8.0));
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
        (xs.first(), xs.last(), ys.first(), ys.last())
    else {
        return;
    };
    for (i, &x) in xs.iter().enumerate() {
        let (role, width) = if i % 5 == 0 {
            (Role::Major, 0.3)
        } else {
            (Role::Line, 0.15)
        };
        p.vline(x, y0, y1, role, width);
    }
    for (i, &y) in ys.iter().enumerate() {
        let (role, width) = if i % 5 == 0 {
            (Role::Major, 0.3)
        } else {
            (Role::Line, 0.15)
        };
        p.hline(y, x0, x1, role, width);
    }
    // The drawing frame a little outside the grid.
    let (l, t, r, b) = (x0 - 2.0, y0 - 2.0, x1 + 2.0, y1 + 2.0);
    p.hline(t, l, r, Role::Accent, 0.5);
    p.hline(b, l, r, Role::Accent, 0.5);
    p.vline(l, t, b, Role::Accent, 0.5);
    p.vline(r, t, b, Role::Accent, 0.5);
}

fn style_graph_mm(p: &mut Page) {
    let (xs, ys) = (grid(p.w, 10.0, 8.0), grid(p.h, 10.0, 8.0));
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
        (xs.first(), xs.last(), ys.first(), ys.last())
    else {
        return;
    };
    let (nx, ny) = ((x1 - x0).round() as usize, (y1 - y0).round() as usize);
    let kind = |i: usize| {
        if i.is_multiple_of(10) {
            (Role::Major, 0.3, false)
        } else if i.is_multiple_of(5) {
            (Role::Major, 0.18, false)
        } else {
            (Role::Line, 0.08, true)
        }
    };
    for i in 0..=nx {
        let (role, width, fine) = kind(i);
        let x = x0 + i as f64;
        p.items.push(Mark::Line {
            a: [x, y0],
            b: [x, y1],
            role,
            width,
            dash: None,
            fine,
        });
    }
    for i in 0..=ny {
        let (role, width, fine) = kind(i);
        let y = y0 + i as f64;
        p.items.push(Mark::Line {
            a: [x0, y],
            b: [x1, y],
            role,
            width,
            dash: None,
            fine,
        });
    }
}

fn style_isometric(p: &mut Page, step: f64) {
    let dy = step * 3f64.sqrt() / 2.0;
    let rows = ((p.h - 10.0) / dy).floor().max(0.0) as usize;
    let mut y = (p.h - rows as f64 * dy) / 2.0;
    for r in 0..=rows {
        let mut x = 5.0 + if r % 2 == 1 { step / 2.0 } else { 0.0 };
        while x <= p.w - 5.0 + 1e-6 {
            p.dot(x, y, step);
            x += step;
        }
        y += dy;
    }
}

fn style_cornell(p: &mut Page, spacing: f64) {
    let landscape = p.w > p.h;
    let header = (p.h * if landscape { 0.10 } else { 0.08 }).max(15.0);
    let cue_w = p.w * if landscape { 0.25 } else { 0.30 };
    let summary_top = p.h * if landscape { 0.78 } else { 0.80 };
    let w = p.w;
    p.hline(header, 0.0, w, Role::Major, 0.35);
    p.hline(summary_top, 0.0, w, Role::Major, 0.35);
    p.vline(cue_w, header, summary_top, Role::Major, 0.35);
    let mut y = header + spacing;
    while y < summary_top - 2.0 {
        p.hline(y, 0.0, w, Role::Line, 0.2);
        y += spacing;
    }
}

fn style_legal(p: &mut Page, spacing: f64) {
    let top = (p.h * 0.10).clamp(20.0, 32.0);
    let margin = (p.w * 0.15).min(32.0);
    let (w, h) = (p.w, p.h);
    for y in ruled_lines(top + spacing, bottom_edge(p), spacing) {
        p.hline(y, 0.0, w, Role::Line, 0.2);
    }
    p.hline(top, 0.0, w, Role::Accent, 0.25);
    p.hline(top + 1.2, 0.0, w, Role::Accent, 0.25);
    p.vline(margin, 0.0, h, Role::Accent, 0.25);
    p.vline(margin + 1.5, 0.0, h, Role::Accent, 0.25);
}

/// Staves of `n_lines` lines with spacing `line_gap` (`_staves`).
fn staves(p: &mut Page, n_lines: usize, line_gap: f64, gap_factor: f64) {
    let staff_h = line_gap * (n_lines - 1) as f64;
    let side = (p.w * 0.07).max(10.0);
    let top = (p.h * 0.06).max(14.0);
    let bottom = p.h - (p.h * 0.05).max(10.0);
    let mut gap = staff_h * gap_factor;
    let avail = bottom - top;
    let n = ((avail + gap) / (staff_h + gap)).floor();
    if !(1.0..=10_000.0).contains(&n) {
        return;
    }
    let n = n as usize;
    if n > 1 {
        gap = (avail - n as f64 * staff_h) / (n - 1) as f64;
    }
    let w = p.w;
    for s in 0..n {
        let y0 = top + s as f64 * (staff_h + gap);
        for i in 0..n_lines {
            p.hline(y0 + i as f64 * line_gap, side, w - side, Role::Major, 0.18);
        }
        p.vline(side, y0, y0 + staff_h, Role::Major, 0.25);
        p.vline(w - side, y0, y0 + staff_h, Role::Major, 0.25);
    }
}

fn style_music(p: &mut Page, line_gap: f64) {
    staves(p, 5, line_gap, 1.7);
}

fn style_checklist(p: &mut Page, spacing: f64) {
    let top = top_margin(p);
    let w = p.w;
    p.hline(top, 0.0, w, Role::Major, 0.3);
    let side = (p.w * 0.05).max(8.0);
    let bx = (spacing * 0.48).min(4.0);
    for y in ruled_lines(top, bottom_edge(p), spacing)
        .into_iter()
        .skip(1)
    {
        p.hline(y, 0.0, w, Role::Line, 0.2);
        p.items.push(Mark::Rect {
            min: [side, y - spacing / 2.0 - bx / 2.0],
            size: [bx, bx],
            role: Role::Major,
            width: 0.25,
        });
    }
}

/// Four-line handwriting lines (ascender, dashed x-height, baseline, descender). `xh` is the x-height;
/// the other measures grow with it (default 4.5 mm: ascender 9, descender 3.5, spacing 5 mm as in the generator).
fn style_handwriting(p: &mut Page, xh: f64) {
    let k = xh / 4.5;
    let (asc, desc, gap) = (9.0 * k, 3.5 * k, 5.0 * k);
    let group = asc + desc;
    let top = top_margin(p);
    let bottom = bottom_edge(p);
    let side = (p.w * 0.05).max(8.0);
    let (x1, x2) = (side, p.w - side);
    let mut y = top;
    while y + group <= bottom {
        let base = y + asc;
        p.hline(y, x1, x2, Role::Line, 0.2);
        p.items.push(Mark::Line {
            a: [x1, base - xh],
            b: [x2, base - xh],
            role: Role::Line,
            width: 0.2,
            dash: Some([1.2, 1.2]),
            fine: false,
        });
        p.hline(base, x1, x2, Role::Major, 0.3);
        p.hline(base + desc, x1, x2, Role::Line, 0.15);
        y += group + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_night_view_turns_lightness_and_keeps_the_hue() {
        assert_eq!(
            night([255, 255, 255]),
            [0x1E; 3],
            "white paper becomes dark gray"
        );
        assert_eq!(night([0, 0, 0]), [0xE4; 3], "black text becomes light gray");
        // Yellow (lightness 50 %) keeps its color; dark blue becomes light blue.
        assert_eq!(night([255, 255, 0]), [0xE4, 0xE4, 0x1E]);
        let [r, g, b] = night([0, 0, 120]);
        assert!(b > r && b > g && r > 100, "light blue, got {r} {g} {b}");
        let mut px = [255, 255, 255, 7];
        night_rgba(&mut px);
        assert_eq!(px, [0x1E, 0x1E, 0x1E, 7]);
    }

    #[test]
    fn every_style_is_known_and_new_styles_have_marks() {
        for s in styles() {
            assert!(known(s.id));
            let m = marks(s.id, 595.0, 842.0, 0.0);
            if legacy(s.id) {
                assert!(m.is_none(), "{}", s.id);
            } else {
                assert!(!m.unwrap().is_empty(), "{}", s.id);
            }
        }
        assert!(!known(""));
        assert!(marks("UNBEKANNT", 595.0, 842.0, 0.0).is_none());
        assert_eq!(styles().count(), 17);
        assert!(styles().all(|s| GROUPS.contains(&s.group)));
    }

    #[test]
    fn spacing_changes_the_pattern_and_bad_sizes_stay_empty() {
        let lines = |sp: f64| marks("RULED_WIDE", 595.0, 842.0, sp).unwrap().len();
        assert!(lines(5.0 * PT_PER_MM) > lines(0.0));
        assert_eq!(lines(0.0), lines(8.73 * PT_PER_MM));
        assert!(marks("DOTTED", f64::NAN, 842.0, 0.0).unwrap().is_empty());
        assert!(marks("DOTTED", 0.0, 842.0, 0.0).unwrap().is_empty());
        // Spacing larger than the page: no crash, at most one dot.
        assert!(marks("DOTTED", 20.0, 20.0, 1000.0).unwrap().len() <= 1);
        assert!(marks("MUSIC", 20.0, 20.0, 0.0).unwrap().is_empty());
    }

    #[test]
    fn line_colours_follow_the_paper() {
        // Values from the generator's SVG files (CSS fallback colors).
        let white = colors(0xFFFFFF);
        assert_eq!(
            (white.line, white.major, white.accent),
            (0xD1D2D4, 0xA8AAAE, 0xEA9D96)
        );
        let dark = colors(0x26272B);
        assert_eq!(
            (dark.line, dark.major, dark.accent),
            (0x45474B, 0x616267, 0x824946)
        );
        let paper = colors(0xFAF5E8);
        assert_eq!(
            (paper.line, paper.major, paper.accent),
            (0xCDCAC2, 0xA5A49F, 0xE8988B)
        );
    }

    #[test]
    fn json_for_mobile_hosts() {
        let list: serde_json::Value = serde_json::from_str(&styles_json()).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 17);
        assert_eq!(list[6]["id"], "CORNELL");
        assert_eq!(list[12]["spacing"], serde_json::Value::Null);
        let m: serde_json::Value =
            serde_json::from_str(&marks_json("CHECKLIST", 595.0, 842.0, 0.0, 0x26272B).unwrap())
                .unwrap();
        assert_eq!(m["colors"]["line"], "#45474b");
        let kinds: std::collections::BTreeSet<_> = m["marks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["t"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(kinds.into_iter().collect::<Vec<_>>(), ["line", "rect"]);
        assert!(marks_json("LINED", 595.0, 842.0, 0.0, 0).is_err());
    }

    #[test]
    fn visible_keeps_only_marks_in_view() {
        let all = marks("SQUARED", 595.0, 842.0, 0.0).unwrap();
        let some = visible(&all, [0.0, 0.0, 100.0, 100.0]).count();
        assert!(some > 0 && some < all.len());
        assert_eq!(
            visible(&all, [-10.0, -10.0, 1000.0, 1000.0]).count(),
            all.len()
        );
    }

    /// GitHub #2: "classic blueprint format" (white on blue).
    #[test]
    fn a_blueprint_is_a_white_grid_on_blue_paper_with_a_frame() {
        let marks = marks("BLUEPRINT", 595.0, 842.0, 0.0).unwrap();
        let roles = |role: Role| {
            marks
                .iter()
                .filter(|m| matches!(m, Mark::Line { role: r, .. } if *r == role))
                .count()
        };
        assert_eq!(roles(Role::Accent), 4, "frame");
        assert!(
            roles(Role::Major) * 3 < roles(Role::Line),
            "every fifth line stronger"
        );
        let colors = colors_for("BLUEPRINT", BLUEPRINT_PAPER);
        let light = |c: u32| (c >> 16 & 255) + (c >> 8 & 255) + (c & 255);
        assert!(
            light(colors.line) > light(BLUEPRINT_PAPER) + 150,
            "lines read white"
        );
        assert!(light(colors.major) > light(colors.line));
        assert_eq!(
            colors_for("GRID", BLUEPRINT_PAPER),
            self::colors(BLUEPRINT_PAPER)
        );
        assert_eq!(colors_for("BLUEPRINT", 0xFF_FFFF), self::colors(0xFF_FFFF));
        // The template brings its paper onto white and takes it away again.
        assert_eq!(
            paper_for_template("BLUEPRINT", "GRID", None),
            Some(BLUEPRINT_PAPER)
        );
        assert_eq!(
            paper_for_template("BLUEPRINT", "GRID", Some(0x2B2F36)),
            Some(0x2B2F36)
        );
        assert_eq!(
            paper_for_template("GRID", "BLUEPRINT", Some(BLUEPRINT_PAPER)),
            None
        );
        assert_eq!(
            paper_for_template("GRID", "LINED", Some(0xFBF6E9)),
            Some(0xFBF6E9)
        );
    }
}
