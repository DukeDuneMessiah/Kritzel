//! The formulas of a coordinate system, written beside it in the notebook's handwriting.
//!
//! They used to be a window of the app over the page: it kept its size on screen while the drawing zoomed, covered
//! curves and was missing in thumbnails and exports. Now the rows are part of the chart's drawing
//! (`diagram::build` draws them), like its axis names: they zoom, move, print and adapt to the paper with it.
//!
//! The rows are derived from the curves and filled areas in the chart. They are stored with the chart (key `fpr`), so
//! every drawing path that only knows the chart can write them; the editor recomputes them whenever the page changes
//! ([`rows`]) and stores the result only when it differs. A deleted curve therefore takes its formula and its
//! integral along without anybody having to remember it.
//!
//! Units are page points. Positions are those of the unrotated chart; `diagram::build` turns them with it.

use crate::diagram::{Geo, Glyphs, Spec, GAP};
use crate::formula_text::{self, Item, Metrics};
use crate::geom::Bounds;
use crate::hand_letters::{wobble, Quirk};
use crate::model::{Diagram, Element, Shape};
use crate::signal::{self, Axes, Form, Shade, Signal};
use crate::signal_domain::{self, Kind};
use serde_json::{json, Value};

/// Font size of the formulas (page points) unless the user scaled them.
pub const SIZE: f64 = 16.0;
pub const SIZES: std::ops::RangeInclusive<f64> = 7.0..=60.0;
/// Digit height in font sizes, as the typesetting assumes (`formula_text`).
const DIGIT: f64 = 0.72;
/// Longest formula written out; the rest is cut with `…` (the curve keeps the whole formula).
const LONGEST: usize = 64;

/// Key of the row with the transfer function of the chart itself.
pub const TRANSFER: &str = "#tf";

/// Signs of one written line of a solution before it goes on in the next.
const WIDE: usize = 46;

/// Breaks a long formula before a sign or an equals sign that stands outside of every bracket, as one does on paper.
fn wrap(text: &str, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let (mut depth, mut last) = (0i32, ' ');
    // Pieces up to the next place where the line may end.
    let mut piece = String::new();
    // A list of values stays whole between its semicolons.
    let list = text.contains(';');
    // What is not written itself (`x_{m}`) takes no room.
    let width = |t: &str| {
        t.chars()
            .filter(|c| !matches!(c, '_' | '^' | '{' | '}'))
            .count()
    };
    let mut place = |piece: &mut String| {
        let line = lines.last_mut().expect("starts with one");
        if !line.is_empty() && width(line) + width(piece) > most {
            lines.push(piece.trim_start().to_owned());
        } else {
            line.push_str(piece);
        }
        piece.clear();
    };
    for c in text.chars() {
        if !list
            && depth == 0
            && last == ' '
            && matches!(c, '+' | '−' | '=')
            && !piece.trim().is_empty()
        {
            place(&mut piece);
        }
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        piece.push(c);
        if depth == 0 && last == ';' && c == ' ' {
            place(&mut piece);
        }
        last = c;
    }
    place(&mut piece);
    lines.iter().map(|l| l.trim_end().to_owned()).collect()
}

/// Start of the keys of the rows with the steps to the result ([`crate::solution`]).
pub const WAY: &str = "#way";

/// One line beside the chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Names the row in `Spec::formulas_hidden`: the curve or area id, `<id>#area` for a curve's own integral.
    pub key: String,
    /// The curve or area this row belongs to.
    pub owner: String,
    /// A word before the formula (`Abtastung:`), already in the language of the app.
    pub word: String,
    pub text: String,
    pub color: i64,
    /// A further line of the row above (another form of the result): smaller, hidden together with it.
    pub sub: bool,
    /// The letter of an area (`A₁`) and where it stands in the drawing (axis values).
    pub mark: Option<(String, [f64; 2])>,
}

/// Where a row stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Index in `Spec::legend`.
    pub row: usize,
    pub bounds: Bounds,
    pub baseline: f64,
    /// Font size of this row.
    pub size: f64,
    pub hidden: bool,
}

/// All rows of a chart, the visible ones first and in order, then the hidden ones: showing them while the chart is
/// selected must not move the visible ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub rows: Vec<Placed>,
    /// Box around the visible rows; empty at the start point when there are none.
    pub bounds: Bounds,
    /// Font size of a main row.
    pub size: f64,
}

/// The names of the curves of a chart over `var`: `x₁`, `x₂`, … for signals, `X₁`, … for spectra and `f₁`, … otherwise.
/// The only one is just `x`, and a curve that was given a name (`h`) keeps it.
pub fn names(signals: &[Shape], var: &str) -> Vec<String> {
    let own: Vec<Option<&str>> = signals.iter().map(|s| own_name(s, var)).collect();
    let count = own.iter().filter(|n| n.is_none()).count();
    let mut n = 0;
    let name = own.into_iter().map(|own| match own {
        Some(name) => name.to_owned(),
        None => {
            n += 1;
            numbered(n, count, var)
        }
    });
    name.collect()
}

fn own_name<'a>(shape: &'a Shape, var: &str) -> Option<&'a str> {
    signal::formula_name(shape).filter(|_| matches!(var, "t" | "ωt" | "k" | "τ" | "κ"))
}

fn numbered(n: usize, of: usize, var: &str) -> String {
    let letter = match var {
        "t" | "ωt" | "k" | "τ" | "κ" => "x",
        "f" | "Ω" => "X",
        _ => "f",
    };
    let number = if of > 1 { subscript(n) } else { String::new() };
    format!("{letter}{number}")
}

/// The name a further curve gets.
pub fn next_name(signals: &[Shape], var: &str) -> String {
    let unnamed = signals.iter().filter(|s| own_name(s, var).is_none());
    let n = unnamed.count() + 1;
    numbered(n, n, var)
}

/// `x₁(t)`, and `x₁[k]` for a sequence.
pub fn call(name: &str, var: &str) -> String {
    if matches!(var, "k" | "κ") {
        format!("{name}[{var}]")
    } else if var == "ωt" {
        // Over the angle one writes x(t) = sin(ωt).
        format!("{name}(t)")
    } else {
        format!("{name}({var})")
    }
}

/// What a curve of this chart shows: `x₁(t)`, over a magnitude axis `|X(f)|`.
pub fn shown(spec: &crate::diagram::Spec, name: &str) -> String {
    let var = variable(spec);
    let plain = call(name, var);
    if matches!(var, "f" | "Ω") && spec.y_name.starts_with('|') {
        format!("|{plain}|")
    } else {
        plain
    }
}

/// `n` in subscript digits (x₁, x₂, … x₁₂).
pub fn subscript(n: usize) -> String {
    n.to_string()
        .chars()
        .filter_map(|c| char::from_u32(0x2080 + c.to_digit(10)?))
        .collect()
}

/// The variable a chart's formulas are written in: a time axis with a unit (`t/ms`) still reads in `t`.
pub fn variable(spec: &crate::diagram::Spec) -> &'static str {
    match Kind::of(spec) {
        // The shift of a correlation.
        Kind::Sequence if spec.x_name == "κ" => "κ",
        Kind::Time if spec.x_name.starts_with('τ') => "τ",
        Kind::Time if spec.x_name.starts_with("ωt") => "ωt",
        Kind::Sequence => "k",
        Kind::SpectrumNorm => "Ω",
        Kind::Spectrum | Kind::SpectrumFree if spec.x_name.starts_with('f') => "f",
        _ if signal_domain::is_time_axis(&spec.x_name) => "t",
        _ => "x",
    }
}

/// `∫_{a}^{b} f dt = v`, of a sequence `Σ_{k=a}^{b} x[k] = v`.
fn integral(a: f64, b: f64, body: &str, var: &str, v: f64) -> String {
    if matches!(var, "k" | "κ") {
        return format!(
            "Σ_{{{var}={}}}^{{{}}} {} = {}",
            signal::format_value(a.ceil()),
            signal::format_value(b.floor()),
            call(body, var),
            signal::format_value(v)
        );
    }
    let var = if var == "ωt" { "(ωt)" } else { var };
    format!(
        "∫_{{{}}}^{{{}}} {body} d{var} = {}",
        signal::format_value(a),
        signal::format_value(b),
        signal::format_value(v)
    )
}

/// The integral over an integrand the user wrote himself. One without a value (a pole between the limits) says so.
fn own_integral(
    stored: Option<&Value>,
    axes: &Axes,
    signals: &[Shape],
    a: f64,
    b: f64,
    var: &str,
) -> Option<String> {
    let stored = stored?.as_str()?;
    let body = crate::integrand::bracketed(&crate::integrand::written(stored, signals, var)?);
    let text = integral(a, b, &body, var, 0.0);
    let (front, _) = text.rsplit_once(" = ")?;
    let value = crate::integrand::value(stored, axes, signals, a, b);
    let value = value.map_or("?".to_owned(), signal::format_value);
    Some(format!("{front} = {value}"))
}

/// Where the limits and the integrand stand in the text of an integral (byte ranges), so that a tap on one of them can
/// open just that. `None` for every other row.
pub fn integral_parts(text: &str) -> Option<[std::ops::Range<usize>; 2]> {
    let start = text.find("∫_{")?;
    let upper = start + text[start..].find("^{")?;
    let body = upper + text[upper..].find("} ")? + 2;
    let end = body + text[body..].rfind(" d")?;
    (text[end..].contains(" = ")).then_some([start..body, body..end])
}

/// Where a piece of the text of a placed row stands on the page: from and to (unrotated chart).
pub fn part_span(
    glyphs: &Glyphs,
    row: &Row,
    placed: &Placed,
    part: &std::ops::Range<usize>,
) -> [f64; 2] {
    let until = |end: usize| {
        let row = Row {
            text: row.text[..end].to_owned(),
            ..row.clone()
        };
        placed.bounds.l + width(glyphs, &row, placed.size)
    };
    [until(part.start), until(part.end)]
}

/// The filled piece of a normal density as a probability.
fn chance(axes: &Axes, shape: &Shape, a: f64, b: f64) -> Option<String> {
    let normal = crate::statistics::Normal::read(signal::equation(shape)?)?;
    let (l, r) = axes.x_range();
    let near = (r - l) * 1e-3;
    Some(normal.chance(a, b, [a <= l + near, b >= r - near]))
}

fn shorten(text: String) -> String {
    if text.chars().count() <= LONGEST {
        return text;
    }
    // A long sum ends after a whole term.
    let mut t: String = text.chars().take(LONGEST - 4).collect();
    let whole = [" + ", " − ", " - "]
        .iter()
        .filter_map(|s| t.rfind(s))
        .max();
    if let Some(at) = whole.filter(|at| 2 * at > t.len()) {
        t.truncate(at);
        t.push_str(" + ");
    }
    t.push('…');
    t
}

/// The words of a computed curve as one would write them beside a chart. The curves carry whole sentences, also in
/// notebooks from before the formulas stood on the page; written out they are wider than the chart.
fn brief(word: &str) -> &str {
    match word {
        "Pole des geschlossenen Kreises für K = 0 … ∞" => "Pole für K = 0 … ∞",
        "Stabilitätsgrenze: instabil ab" => "Instabil ab",
        "Stabilitätsgrenze: stabil ab" => "Stabil ab",
        "Mit K = 1 (wie eingegeben) stabil" => "Mit K = 1 stabil",
        "Mit K = 1 (wie eingegeben) instabil" => "Mit K = 1 instabil",
        "Abtasttheorem verletzt: Aliasing" => "Aliasing",
        "Die Abtastwerte liegen auf einem langsameren Sinus" => "Scheinbar",
        "Antwort auf den Einheitssprung ε(t)" => "Sprungantwort",
        "Symmetrisches Drehstromsystem" => "Symmetrisch",
        "Durchtrittsfrequenz (|H| = 0 dB)" => "Durchtritt bei 0 dB",
        "Keine Durchtrittsfrequenz (|H| ≠ 1)" => "Kein Durchtritt",
        "Länge = Summe der Längen" => "Länge",
        "Fläche = Produkt der Flächen" => "Fläche",
        "An Sprüngen bleibt ≈ 9 % Überschwingen (Gibbs)" => "Gibbs: ≈ 9 % Überschwingen",
        other => other,
    }
}

/// The rows of a chart from its curves (in drawing order) and filled areas. `tr` translates the German words.
/// `pairs` adds the transform pair of each curve from the correspondence table.
pub fn rows(
    axes: &Axes,
    signals: &[Shape],
    areas: &[Shape],
    pairs: bool,
    tr: &dyn Fn(&str) -> String,
) -> Vec<Row> {
    let spec = &axes.geo().spec;
    let kind = Kind::of(spec);
    let var = variable(spec);
    let names: Vec<(&str, String)> = signals
        .iter()
        .map(|s| s.id.as_str())
        .zip(names(signals, var))
        .collect();
    let name_of = |id: &str| {
        names
            .iter()
            .find(|(own, _)| *own == id)
            .map(|(_, n)| n.clone())
    };
    let word_of = |w: &str, formula: &str| match (brief(w), formula.is_empty()) {
        ("", _) => String::new(),
        (w, true) => tr(w),
        (w, _) => format!("{}:", tr(w)),
    };
    let mut out = Vec::new();
    // The rows with an integral and the areas they stand for (page points).
    let mut filled: Vec<(usize, Vec<Vec<[f64; 2]>>)> = Vec::new();
    // A typed transfer function heads the list: it makes the poles, zeros and curves below.
    if let Some(v) = kind.transfer_var().filter(|_| !spec.tf.is_empty()) {
        out.push(Row {
            key: TRANSFER.into(),
            owner: axes.id().to_owned(),
            word: String::new(),
            // Named by its transform (`X(z) = …`), else the transfer function of a system.
            text: shorten(if spec.tf.contains('=') {
                spec.tf.clone()
            } else {
                format!("H({v}) = {}", spec.tf)
            }),
            color: spec.color,
            sub: false,
            mark: None,
        });
    }
    for shape in signals {
        // A helper line of a result (a further branch of a root locus, an asymptote) has no formula of its own.
        let Some(sig) = Signal::of(shape).filter(|_| !signal::quiet(shape)) else {
            continue;
        };
        let color = shape.c;
        let name = name_of(&shape.id).unwrap_or_default();
        let computed = match sig.form {
            Form::Sampled => true,
            Form::Discrete => signal::equation(shape).is_some(),
            _ => false,
        };
        let Some(formula) = signal::formula_of(shape, var).filter(|f| !f.trim().is_empty()) else {
            continue;
        };
        // A computed curve that names itself (`X₁ = 2∠30°`, `|H(f)|`) stands alone.
        let named = computed
            && (formula.contains(" = ")
                || formula.contains(", ")
                || signal::names_itself(&formula)
                || matches!(kind, Kind::Complex | Kind::Phasor));
        let text = if named {
            formula
        } else {
            format!("{} = {formula}", shown(spec, &name))
        };
        let mut push = |key: String, word: String, text: String, sub: bool| {
            out.push(Row {
                key,
                owner: shape.id.clone(),
                word,
                text: shorten(text),
                color,
                sub,
                mark: None,
            });
        };
        if crate::impulses::is_train(shape) {
            // A long sum of impulses goes on in the next line.
            let mut lines = wrap(&text, LONGEST - 10);
            if lines.len() > 4 {
                lines.truncate(4);
                lines[3].push_str(" + …");
            }
            for (n, line) in lines.into_iter().enumerate() {
                push(shape.id.clone(), String::new(), line, n > 0);
            }
        } else {
            push(shape.id.clone(), String::new(), text, false);
        }
        for (word, formula) in signal::extra_rows(shape) {
            push(shape.id.clone(), word_of(&word, &formula), formula, true);
        }
        if let Some((table, formula)) = pairs.then(|| pair(shape, kind, var, &name)).flatten() {
            push(
                shape.id.clone(),
                word_of(table.word(), &formula),
                formula,
                true,
            );
        }
        let shaded = signal::shade(shape) != Shade::None;
        if let Some(v) = shaded
            .then(|| sig.integral_area(axes, Some(shape), signal::shade_span(shape)))
            .flatten()
        {
            let (a, b) = sig.visible_span(axes, signal::shade_span(shape));
            let own = shape.extra.get(crate::integrand::SHADE_KEY);
            let own = own_integral(own, axes, signals, a, b, var);
            push(
                format!("{}#area", shape.id),
                String::new(),
                own.or_else(|| chance(axes, shape, a, b))
                    .unwrap_or_else(|| integral(a, b, &name, var, v)),
                false,
            );
            // In the color of the fill, not of the curve.
            if let (Some(own), Some(row)) = (
                shape.extra.get("shadeColor").and_then(Value::as_i64),
                out.last_mut(),
            ) {
                row.color = (own | 0xFF00_0000) as i32 as i64;
            }
            filled.push((out.len() - 1, signal::shade_polygons(shape)));
        }
    }
    for area in areas {
        let Some(info) = area.extra.get("area") else {
            continue;
        };
        let num = |k: &str| info.get(k).and_then(Value::as_f64);
        let (Some(a), Some(b), Some(v)) = (num("a"), num("b"), num("A")) else {
            continue;
        };
        // One boundary, or the lowest / highest of several.
        let edge = |one: &str, many: &str, pick: &str| -> Option<String> {
            let list: Vec<String> = info
                .get(many)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(name_of)
                .collect();
            if list.len() >= 2 {
                return Some(format!("{pick}({})", list.join(", ")));
            }
            info.get(one).and_then(Value::as_str).and_then(name_of)
        };
        let body = match (edge("up", "ups", "min"), edge("lo", "los", "max")) {
            (Some(u), None) => u,
            (None, Some(l)) => format!("−{l}"),
            (Some(u), Some(l)) => format!("({u} − {l})"),
            (None, None) => "1".into(),
        };
        // The area down to the axis under one density is a probability.
        let only = |one: &str, many: &str| {
            let many = info.get(many).and_then(Value::as_array);
            let id = info.get(one).and_then(Value::as_str);
            let id = id.filter(|id| !id.is_empty());
            id.filter(|_| many.is_none_or(|m| m.len() < 2))
        };
        let density = only("up", "ups")
            .filter(|_| only("lo", "los").is_none())
            .and_then(|id| signals.iter().find(|s| s.id == id));
        let own = info.get(crate::integrand::KEY);
        let text = own_integral(own, axes, signals, a, b, var)
            .or_else(|| density.and_then(|s| chance(axes, s, a, b)))
            .unwrap_or_else(|| integral(a, b, &body, var, v));
        out.push(Row {
            key: area.id.clone(),
            owner: area.id.clone(),
            word: String::new(),
            text,
            color: (area.f.unwrap_or(area.c) | 0xFF00_0000) as i32 as i64,
            sub: false,
            mark: None,
        });
        filled.push((out.len() - 1, vec![area.p.as_chunks::<2>().0.to_vec()]));
    }
    letter(axes, &mut out, &filled);
    if spec.way_on {
        for (i, step) in spec.way.iter().enumerate() {
            let word = tr(&step.word).replace('#', &step.arg);
            let word = match (word.is_empty(), step.text.is_empty()) {
                (false, false) => format!("{word}:"),
                _ => word,
            };
            for (n, text) in wrap(&step.text, WIDE).into_iter().enumerate() {
                out.push(Row {
                    key: format!("{WAY}{i}"),
                    owner: axes.id().to_owned(),
                    word: if n == 0 { word.clone() } else { String::new() },
                    text,
                    color: spec.color,
                    sub: n > 0,
                    mark: None,
                });
            }
        }
    }
    out
}

impl Content {
    /// Lets the hand of the chart draw its curves and areas (or prints them with it): they may come from an older
    /// version or from a chart that was lettered differently until now. The ones that changed.
    pub fn redrawn(&mut self) -> Vec<Shape> {
        let apart = crate::impulses::stand_apart(&mut self.signals, &self.axes);
        let mut changed: Vec<Shape> = apart.iter().map(|&i| self.signals[i].clone()).collect();
        for shape in self.signals.iter_mut().chain(&mut self.areas) {
            let before = shape.extra.get(crate::hand_line::KEY).cloned();
            crate::hand_line::Hand::store(shape, &self.axes);
            if shape.extra.get(crate::hand_line::KEY) != before.as_ref() {
                changed.push(shape.clone());
            }
        }
        changed
    }
}

/// The numbers under the t axis as boxes on the page: left, top, right, bottom.
fn axis_numbers(axes: &Axes) -> Vec<[f64; 4]> {
    let spec = &axes.geo().spec;
    if spec.hide_x_nums || spec.x_log {
        return Vec::new();
    }
    let ((x0, x1), step) = (axes.x_range(), axes.step_x());
    let (y0, y1) = axes.y_range();
    let size = spec.label_size;
    let count = ((x1 - x0) / step).clamp(0.0, 60.0) as i64;
    let first = (x0 / step).ceil() as i64;
    (first..=first + count)
        .map(|k| axes.page([k as f64 * step, 0f64.clamp(y0, y1)]))
        .map(|[x, y]| [x - size * 0.45, y, x + size * 0.45, y + size * 1.7])
        .collect()
}

/// A place for a letter near `p` that no axis number stands in: to the side, as far as the face has room for it.
fn beside_numbers(ring: &[[f64; 2]], p: [f64; 2], room: f64, numbers: &[[f64; 4]]) -> [f64; 2] {
    let free = |[x, y]: [f64; 2]| {
        let (w, h) = (room * 1.15, room * 0.95);
        (numbers.iter())
            .all(|[l, t, r, b]| x + w <= *l || x - w >= *r || y + h <= *t || y - h >= *b)
    };
    if free(p) {
        return p;
    }
    let steps = (1..=24).flat_map(|i| [f64::from(i), -f64::from(i)]);
    let places = steps.map(|i| [p[0] + i * room * 0.2, p[1]]);
    let lower = places.flat_map(|[x, y]| [0.0, 0.25, -0.25, 0.5].map(|d| [x, y + d * room]));
    (lower.into_iter())
        .find(|q| free(*q) && crate::area_mark::depth(ring, *q) >= 0.72 * room)
        .unwrap_or(p)
}

/// Letters several areas and their integrals A₁, A₂ …
fn letter(axes: &Axes, rows: &mut [Row], filled: &[(usize, Vec<Vec<[f64; 2]>>)]) {
    if filled.len() < 2 {
        return;
    }
    let room = font_size(axes.geo()) * 0.62;
    let numbers = axis_numbers(axes);
    let round = |v: f64, range: (f64, f64)| {
        let unit = (range.1 - range.0) / 1000.0;
        ((v / unit).round() * unit * 1e9).round() / 1e9
    };
    for (n, (row, polygons)) in filled.iter().enumerate() {
        let row = &mut rows[*row];
        let name = format!("A{}", subscript(n + 1));
        row.text = shorten(format!("{name} = {}", row.text));
        // In the largest piece; a sliver has no room for a letter.
        let best = polygons
            .iter()
            .filter_map(|p| Some((p, crate::area_mark::inside(p)?)));
        let best = best.max_by(|(_, a), (_, b)| a.1.total_cmp(&b.1));
        // In a long band many places are as good as each other: the letter stays where it is while there is room, or
        // it jumps from gap to gap while a curve is dragged.
        let old = (axes.geo().spec.legend.iter())
            .find(|r| r.key == row.key)
            .and_then(|r| r.mark.as_ref())
            .map(|(_, at)| *at);
        let stays = |ring: &[[f64; 2]], room: f64| {
            let (l, r) =
                (ring.iter()).fold((f64::MAX, f64::MIN), |(l, r), p| (l.min(p[0]), r.max(p[0])));
            old.filter(|at| {
                r - l > 5.0 * room && crate::area_mark::depth(ring, axes.page(*at)) >= 0.7 * room
            })
        };
        row.mark = best.filter(|(_, (_, r))| *r >= room).map(|(ring, (p, r))| {
            let at = stays(ring, r).unwrap_or_else(|| {
                let [x, y] = axes.axis(beside_numbers(ring, p, room, &numbers));
                [round(x, axes.x_range()), round(y, axes.y_range())]
            });
            (name, at)
        });
    }
}

/// A coordinate system with what is drawn in it, in the order of the page.
#[derive(Clone, Debug)]
pub struct Content {
    pub axes: Axes,
    pub signals: Vec<Shape>,
    /// Filled areas between its curves (`area` key on a bucket fill shape).
    pub areas: Vec<Shape>,
}

/// The unlocked coordinate systems of a page with their curves and areas.
pub fn contents(elements: &[Element]) -> Vec<Content> {
    let mut charts: Vec<Content> = elements
        .iter()
        .filter_map(|e| match e {
            Element::Diagram(d) if !e.locked() && !d.s.contains_key("integral3d") => Axes::of(d)
                .map(|axes| Content {
                    axes,
                    signals: Vec::new(),
                    areas: Vec::new(),
                }),
            _ => None,
        })
        .collect();
    if charts.is_empty() {
        return charts;
    }
    for e in elements {
        let Element::Shape(shape) = e else { continue };
        let chart = shape.extra.get("area").and_then(|a| a.get("chart"));
        if let Some(c) = chart
            .and_then(Value::as_str)
            .and_then(|id| charts.iter_mut().find(|c| c.axes.id() == id))
        {
            c.areas.push(shape.clone());
        } else if shape.k == signal::KIND && !e.locked() {
            let Some(b) = crate::geom::element_bounds(e) else {
                continue;
            };
            let middle = [(b.l + b.r) / 2.0, (b.t + b.b) / 2.0];
            if let Some(c) = charts
                .iter_mut()
                .rev()
                .find(|c| c.axes.contains(middle, 6.0))
            {
                c.signals.push(shape.clone());
            }
        }
    }
    charts
}

/// The chart's settings with its lettering brought up to date, or `None` when it is: the formulas belong to the curves
/// as they are now, their block stands where it covers nothing, and no curve strikes out a number of the axes. `obstacles` is asked only when a new place is
/// needed, because it looks at the whole page. A place the user chose is never touched.
pub fn refreshed(
    c: &Content,
    glyphs: &Glyphs,
    page: Option<(f64, f64)>,
    obstacles: &dyn Fn() -> Around,
    tr: &dyn Fn(&str) -> String,
) -> Option<Spec> {
    let geo = c.axes.geo();
    let mut next = geo.clone();
    next.spec.nudged = crate::chart_numbers::nudges(geo, &c.signals, glyphs);
    if crate::solution::outdated(&geo.spec, &c.signals) {
        next.spec.way.clear();
        next.spec.way_on = false;
    }
    if !geo.spec.formulas {
        return (next.spec != geo.spec).then_some(next.spec);
    }
    next.spec.legend = rows(&c.axes, &c.signals, &c.areas, geo.spec.formula_pairs, tr);
    let grown = next.spec.legend.len() != geo.spec.legend.len();
    if next.spec.formulas_at.is_none() && geo.rot == 0.0 && !next.spec.legend.is_empty() {
        let inside = |b: Bounds| {
            let near = MARGIN / 2.0;
            page.is_none_or(|(w, h)| {
                b.l >= near && b.t >= near && b.r <= w - near && b.b <= h - near
            })
        };
        // A chart that grew over its formulas needs a new place for them.
        let beside = |b: Bounds| {
            let (l, t) = (geo.x.max(b.l), geo.y.max(b.t));
            let (r, b) = ((geo.x + geo.w).min(b.r), (geo.y + geo.h).min(b.b));
            r - l < 1.0 || b - t < 1.0
        };
        let stands = next.spec.formulas_auto.is_some()
            && !grown
            && covered(&next, glyphs).is_none_or(|b| inside(b) && beside(b));
        if !stands {
            let [x, y, k] = place(&next, glyphs, page, &obstacles());
            // As it is stored: the next look at the page must find the same place.
            let round = |v: f64| (v * 10.0).round() / 10.0;
            next.spec.formulas_auto = Some([round(x), round(y), k]);
        }
    }
    (next.spec != geo.spec).then_some(next.spec)
}

/// The formulas keep their side when the frame of their chart changes from `old` to `new`: beside it they follow its
/// right edge, below it its bottom edge. (They are stored as an offset from the top right corner.)
pub fn carry(old: &Diagram, new: &mut Diagram) {
    let (dw, dh) = (new.w - old.w, new.h - old.h);
    if dw == 0.0 && dh == 0.0 {
        return;
    }
    // An axis that grows to the left: the corner the offset counts from has not moved.
    let corner_stays = (new.x + new.w - old.x - old.w).abs() < 0.02;
    for key in ["fpa", "fpo"] {
        let Some(at) = new.s.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        let [Some(x), Some(y)] = [0, 1].map(|i| at.get(i).and_then(Value::as_f64)) else {
            continue;
        };
        let round = |v: f64| Value::from((v * 10.0).round() / 10.0);
        if x < -1.0 && !corner_stays {
            at[0] = round(x - dw);
        }
        if y > old.h - 1.0 {
            at[1] = round(y + dh);
        }
    }
}

/// What the formulas of a chart must not cover.
#[derive(Default)]
pub struct Around {
    pub all: Vec<Bounds>,
    /// The other charts among them: formulas right beside one would read as its own.
    pub charts: Vec<Bounds>,
}

/// Room between the formulas and the edge of the page.
const MARGIN: f64 = 8.0;

/// Which parts of a region are taken: asking about any box costs the same, however much there is on the page.
struct Taken {
    l: f64,
    t: f64,
    cols: usize,
    /// Number of taken cells above and left of each cell corner.
    sum: Vec<u32>,
}

impl Taken {
    const CELL: f64 = 4.0;

    fn new(region: Bounds, taken: &[Bounds]) -> Taken {
        let cells = |len: f64| (len / Self::CELL).ceil().max(1.0) as usize;
        let (cols, rows) = (cells(region.r - region.l), cells(region.b - region.t));
        let mut cell = vec![false; cols * rows];
        for b in taken {
            let span = |lo: f64, hi: f64, from: f64, n: usize| {
                let at = |v: f64| ((v - from) / Self::CELL).clamp(0.0, n as f64);
                (at(lo).floor() as usize)..(at(hi).ceil() as usize)
            };
            let across = span(b.l, b.r, region.l, cols);
            for row in span(b.t, b.b, region.t, rows) {
                cell[row * cols..][across.clone()].fill(true);
            }
        }
        let mut sum = vec![0; (cols + 1) * (rows + 1)];
        for row in 0..rows {
            let mut line = 0;
            for col in 0..cols {
                line += u32::from(cell[row * cols + col]);
                sum[(row + 1) * (cols + 1) + col + 1] = sum[row * (cols + 1) + col + 1] + line;
            }
        }
        Taken {
            l: region.l,
            t: region.t,
            cols: cols + 1,
            sum,
        }
    }

    /// How much of the box is taken (square points).
    fn within(&self, b: Bounds) -> f64 {
        let rows = self.sum.len() / self.cols;
        let at = |v: f64, from: f64, n: usize| ((v - from) / Self::CELL).clamp(0.0, n as f64 - 1.0);
        let (c0, c1) = (
            at(b.l, self.l, self.cols).floor() as usize,
            at(b.r, self.l, self.cols).ceil() as usize,
        );
        let (r0, r1) = (
            at(b.t, self.t, rows).floor() as usize,
            at(b.b, self.t, rows).ceil() as usize,
        );
        let s = |r: usize, c: usize| self.sum[r * self.cols + c];
        f64::from(s(r1, c1) + s(r0, c0) - s(r0, c1) - s(r1, c0)) * Self::CELL * Self::CELL
    }
}

/// How far two boxes are apart sideways and down (0 where they overlap).
fn apart(a: Bounds, b: Bounds) -> [f64; 2] {
    [
        (b.l - a.r).max(a.l - b.r).max(0.0),
        (b.t - a.b).max(a.t - b.b).max(0.0),
    ]
}

/// A free place for the formulas beside their chart, as an offset from its top right corner and a scale of the
/// lettering: where they stand now, else right of the chart, else the nearest free place around it. On a crowded page
/// they are written a little smaller before they move away, as one does by hand. Without any free place, the one that
/// covers the least.
fn place(geo: &Geo, glyphs: &Glyphs, page: Option<(f64, f64)>, around: &Around) -> [f64; 3] {
    /// Smallest scale the app chooses on its own.
    const SCALES: [f64; 4] = [1.0, 0.88, 0.78, 0.7];
    let mut plain = geo.clone();
    plain.spec.formulas_auto = None;
    let b = layout(&plain, glyphs, false).bounds;
    let (w, h) = ((b.r - b.l).max(40.0), (b.b - b.t).max(20.0));
    let gap = crate::diagram::eff_size(geo);
    let [dx, dy] = default_offset(geo);
    // The chart with a little room; right of it the handles of its frame want more (`dx`), when there is some.
    let own = Bounds {
        l: geo.x - gap,
        t: geo.y - gap,
        r: geo.x + geo.w + 2.0,
        b: geo.y + geo.h + gap * 1.7 + 6.0,
    };
    // Up to this far from the chart; further away they would not belong to it.
    let far = 48.0;
    let mut region = Bounds {
        l: own.l - w - far,
        t: own.t - h - far,
        r: own.r + w + far,
        b: own.b + h + far,
    };
    if let Some((pw, ph)) = page {
        region = Bounds {
            l: region.l.max(MARGIN),
            t: region.t.max(MARGIN),
            r: region.r.min(pw - MARGIN),
            b: region.b.min(ph - MARGIN),
        };
    }
    let start = [dx, dy, 1.0];
    if region.r <= region.l || region.b <= region.t {
        return start;
    }
    let taken: Vec<Bounds> = (around.all.iter().map(|b| b.expanded(2.0)))
        .chain(around.charts.iter().map(|b| b.expanded(6.0)))
        .collect();
    let taken = Taken::new(region, &taken);
    let spot = |[x, y, k]: [f64; 3]| Bounds {
        l: geo.x + geo.w + x,
        t: geo.y + y,
        r: geo.x + geo.w + x + w * k,
        b: geo.y + y + h * k,
    };
    let over_own = |b: Bounds| {
        // A place is rounded when it is stored.
        let side = |lo: f64, hi: f64| if hi - lo > 0.2 { hi - lo } else { 0.0 };
        side(own.l.max(b.l), own.r.min(b.r)) * side(own.t.max(b.t), own.b.min(b.b))
    };
    let free = |b: Bounds| {
        let inside = b.l >= region.l && b.t >= region.t && b.r <= region.r && b.b <= region.b;
        inside && over_own(b) == 0.0 && taken.within(b) == 0.0
    };
    let scales = if geo.spec.formulas_size.is_some() {
        &SCALES[..1]
    } else {
        &SCALES[..]
    };
    // Formulas that are already written stay where they are, a little smaller if a new one needs the room: a block that
    // jumps to the other side of the chart is lost to the eye.
    let now = geo.spec.formulas_auto.map_or([dx, dy], |[x, y, _]| [x, y]);
    // Nearer to the chart when they got wider, and only as far up as they must when they got longer: the block grows
    // downwards, as one writes. (It used to climb over the upper edge of the page for the sake of a few points of
    // width.)
    // Room for the handle at the end of the axis, given up last.
    let shifts = move |least: f64| {
        let n = ((now[0] - least) / 4.0).max(0.0) as usize;
        (0..=n).map(move |i| now[0] - 4.0 * i as f64)
    };
    let lifts = ((now[1] - (region.t - geo.y).max(-gap)) / 6.0).max(0.0) as usize;
    let near = (0..=lifts).flat_map(|up| {
        let y = now[1] - 6.0 * up as f64;
        let at = move |least: f64| {
            let sizes = scales.iter();
            sizes.flat_map(move |k| shifts(least).map(move |x| [x, y, *k]))
        };
        at(15.0).chain(at(2.5))
    });
    if let Some(good) = [start]
        .into_iter()
        .filter(|_| geo.spec.formulas_auto.is_none())
        .chain(near)
        .find(|s| free(spot(*s)))
    {
        return good;
    }
    let cost = |b: Bounds, k: f64| {
        let [ax, ay] = apart(own, b);
        // Read first beside the chart, then below it.
        let side = if ax > 0.0 || b.l >= own.r {
            let along = 0.15 * (b.t - geo.y - dy).abs();
            let handles = 0.8 * (geo.x + geo.w + dx - b.l).clamp(0.0, dx);
            along + if b.l >= own.r { handles } else { 14.0 }
        } else {
            0.08 * (b.l - geo.x - gap).abs() + if b.t >= own.b { 6.0 } else { 24.0 }
        };
        let near = around.charts.iter().any(|c| {
            let [cx, cy] = apart(*c, b);
            cx + cy < ax + ay + 16.0
        });
        2.0 * (ax + ay)
            + side
            + 220.0 * (1.0 - k)
            + if near { 90.0 } else { 0.0 }
            + 0.5 * (taken.within(b) + over_own(b))
    };
    let mut best = (f64::INFINITY, start);
    for &k in scales {
        let steps = |lo: f64, hi: f64, len: f64| {
            let n = ((hi - lo - len) / 6.0).floor();
            (0..if n >= 0.0 { n as usize + 1 } else { 0 }).map(move |i| lo + 6.0 * i as f64)
        };
        for t in steps(region.t, region.b, h * k) {
            for l in steps(region.l, region.r, w * k) {
                let at = [l - geo.x - geo.w, t - geo.y, k];
                let c = cost(spot(at), k);
                if c < best.0 {
                    best = (c, at);
                }
            }
        }
    }
    best.1
}

/// Brings the formulas of every chart of a page up to date, for pages nobody has open.
pub fn refresh_page(
    elements: &mut [Element],
    glyphs: &Glyphs,
    page: Option<(f64, f64)>,
    tr: &dyn Fn(&str) -> String,
) -> bool {
    let mut changed = false;
    for mut c in contents(elements) {
        let id = c.axes.id().to_owned();
        for shape in c.redrawn() {
            changed = true;
            for e in elements.iter_mut().filter(|e| e.id() == Some(&shape.id)) {
                *e = Element::Shape(shape.clone());
            }
        }
        let around = || obstacles(elements, &c);
        if let Some(spec) = refreshed(&c, glyphs, page, &around, tr) {
            for e in elements.iter_mut() {
                match e {
                    Element::Diagram(d) if d.id == id => {
                        spec.write_into(&mut d.s);
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
    }
    changed
}

/// [`refresh_page`] for a whole notebook, before it is exported: a page nobody has opened since an older version wrote
/// it has no formulas beside its charts yet.
pub fn refresh_notebook(
    file: &mut crate::archive::KritzelFile,
    glyphs: &Glyphs,
    tr: &dyn Fn(&str) -> String,
) {
    let crate::archive::KritzelFile { meta, pages, .. } = file;
    for page in &meta.pages {
        if let Some(content) = pages.get_mut(&page.id) {
            let limits = (page.endless != Some(true)).then_some((page.w, page.h));
            refresh_page(&mut content.elements, glyphs, limits, tr);
        }
    }
}

/// Takes the formulas and area letters away whose curve or area is gone, at once: the whole of [`refreshed`] waits for
/// the end of a gesture, and until then an erased curve would leave its formula and its A₁ standing. The charts that
/// changed.
pub fn strike_gone(elements: &mut [Element]) -> Vec<String> {
    let mut shaded = std::collections::HashMap::new();
    for e in elements.iter() {
        if let Element::Shape(s) = e {
            shaded.insert(s.id.clone(), signal::shade(s) != Shade::None);
        }
    }
    let mut changed = Vec::new();
    for e in elements {
        let Element::Diagram(d) = e else { continue };
        let Some(rows) = d.s.get_mut("fpr").and_then(Value::as_array_mut) else {
            continue;
        };
        let before = rows.len();
        rows.retain(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
            let owner = text("o");
            owner.is_empty()
                || owner == d.id
                || shaded
                    .get(owner)
                    .is_some_and(|fill| *fill || !text("k").ends_with("#area"))
        });
        if rows.len() != before {
            changed.push(d.id.clone());
        }
    }
    changed
}

/// What the formulas of `c` must not cover: everything on the page but the chart's own curves, with the formulas of
/// the other charts. The chart itself counts too.
pub fn obstacles(elements: &[Element], c: &Content) -> Around {
    let own = |id: &str| c.signals.iter().chain(&c.areas).any(|s| s.id == id);
    let mut around = Around::default();
    for e in elements {
        if e.id().is_some_and(own) {
            continue;
        }
        let bounds = crate::geom::element_bounds(e);
        around.all.extend(bounds);
        if let Element::Diagram(d) = e {
            if d.id != c.axes.id() {
                around.charts.extend(bounds);
                // Two blocks of formulas right below each other would read as one.
                around.all.extend(element_cover(d).map(|b| b.expanded(8.0)));
            }
        }
    }
    around
}

/// What an element takes on the page: its box and, for a chart, its formulas beside it.
pub fn element_boxes(e: &Element) -> impl Iterator<Item = Bounds> {
    let legend = match e {
        Element::Diagram(d) => element_cover(d),
        _ => None,
    };
    crate::geom::element_bounds(e).into_iter().chain(legend)
}

/// What the formulas of a chart element cover on the page.
pub fn element_cover(d: &crate::model::Diagram) -> Option<Bounds> {
    // Most charts have none; reading the settings costs more than this look.
    d.s.get("fpr")?;
    covered(&Geo::from_element(d), &Glyphs::default())
}

fn pair(
    shape: &Shape,
    kind: Kind,
    var: &str,
    name: &str,
) -> Option<(crate::correspondence::Table, String)> {
    match kind {
        Kind::Time if var == "t" => crate::correspondence::row(shape, name),
        Kind::Sequence => {
            // A sequence goes by the name its formula gives it (`h[k]` → H(z)).
            let own = signal::formula_of(shape, var).and_then(|f| {
                f.split(['[', '('])
                    .next()
                    .map(str::trim)
                    .filter(|n| !n.is_empty() && n.chars().count() <= 3)
                    .map(str::to_owned)
            });
            crate::correspondence::row(shape, own.as_deref().unwrap_or(name))
        }
        _ => None,
    }
}

pub(crate) fn read(v: Option<&Value>) -> Vec<Row> {
    let text = |r: &Value, k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|r| r.is_object())
        .map(|r| Row {
            key: text(r, "k"),
            owner: text(r, "o"),
            word: text(r, "w"),
            text: text(r, "t"),
            color: r
                .get("c")
                .and_then(Value::as_i64)
                .unwrap_or(crate::diagram::DEFAULT_COLOR),
            sub: r.get("s").and_then(Value::as_bool).unwrap_or(false),
            mark: r.get("m").and_then(Value::as_array).and_then(|m| {
                let [x, y] = [1, 2].map(|i| m.get(i).and_then(Value::as_f64));
                Some((m.first()?.as_str()?.to_owned(), [x?, y?]))
            }),
        })
        .collect()
}

pub(crate) fn write(rows: &[Row]) -> Value {
    rows.iter()
        .map(|r| {
            let mut o = json!({"k": r.key, "t": r.text, "c": r.color, "o": r.owner});
            if !r.word.is_empty() {
                o["w"] = r.word.clone().into();
            }
            if r.sub {
                o["s"] = true.into();
            }
            if let Some((letter, [x, y])) = &r.mark {
                o["m"] = json!([letter, x, y]);
            }
            o
        })
        .collect()
}

/// The handwriting as the typesetting sees it.
struct Hand<'a>(&'a Glyphs);

impl Metrics for Hand<'_> {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        let h = f64::from(size) * DIGIT;
        text.chars().map(|c| advance(self.0, c, h)).sum::<f64>() as f32
    }
}

/// Width of a letter with the room after it, at digit height `h`.
fn advance(g: &Glyphs, c: char, h: f64) -> f64 {
    match c {
        ' ' => 0.36 * h,
        _ => (g.letter(c).map_or(0.45, |g| g.width) + GAP) * h,
    }
}

/// Font size of the words before a formula, in sizes of the row.
const WORD: f64 = 0.9;

struct Laid {
    formula: formula_text::Layout,
    word: f64,
    width: f64,
    ascent: f64,
    descent: f64,
}

fn typeset(g: &Glyphs, row: &Row, size: f64) -> Laid {
    let formula = formula_text::typeset(
        &crate::locale::decimal(&row.text),
        size as f32,
        &mut Hand(g),
    );
    let word = if row.word.is_empty() {
        0.0
    } else {
        f64::from(Hand(g).width(&row.word, (size * WORD) as f32)) + 0.35 * size
    };
    Laid {
        word,
        width: word + f64::from(formula.width),
        ascent: f64::from(formula.ascent).max(0.74 * size),
        descent: f64::from(formula.descent).max(0.22 * size),
        formula,
    }
}

/// How long a row gets at a font size.
pub fn width(g: &Glyphs, row: &Row, size: f64) -> f64 {
    typeset(g, row, size).width
}

/// Top left corner of the block for a chart whose place was never chosen: just right of it.
pub fn default_offset(geo: &Geo) -> [f64; 2] {
    let size = crate::diagram::eff_size(geo);
    // Clear of the selection frame and its handles.
    [size * 0.8 + 18.0, size * 1.1]
}

pub fn font_size(geo: &Geo) -> f64 {
    (geo.spec.formulas_size)
        .unwrap_or_else(|| SIZE * geo.spec.formulas_auto.map_or(1.0, |[_, _, k]| k))
}

pub fn origin(geo: &Geo) -> [f64; 2] {
    let [dx, dy] = (geo.spec.formulas_at)
        .or(geo.spec.formulas_auto.map(|[x, y, _]| [x, y]))
        .unwrap_or_else(|| default_offset(geo));
    [geo.x + geo.w + dx, geo.y + dy]
}

/// Lays the rows out. `all`: the hidden rows too, below the visible ones (while the chart is being worked on).
pub fn layout(geo: &Geo, glyphs: &Glyphs, all: bool) -> Block {
    let spec = &geo.spec;
    let glyphs = glyphs.for_chart(spec);
    let size = font_size(geo);
    let [x, top] = origin(geo);
    let mut y = top;
    let first_step = format!("{WAY}0");
    let mut rows = Vec::new();
    let mut bounds = Bounds {
        l: x,
        t: top,
        r: x,
        b: top,
    };
    for want_hidden in [false, true] {
        if want_hidden && !all {
            break;
        }
        for (i, row) in spec.legend.iter().enumerate() {
            let hidden = spec.formulas_hidden.contains(&row.key);
            if hidden != want_hidden {
                continue;
            }
            let step = row.key.starts_with(WAY);
            let s = match (step, row.sub) {
                (true, _) => size * 0.88,
                (_, true) => size * 0.8,
                _ => size,
            };
            let laid = typeset(glyphs, row, s);
            // More room above a new formula than between the forms of one result; the steps of a solution are one
            // text, a little apart from the formulas above them.
            if y > top {
                y += size
                    * match (step, row.sub) {
                        (true, _) if row.key == first_step => 0.8,
                        (true, false) if !row.word.is_empty() => 0.42,
                        (true, false) => 0.3,
                        (_, true) => 0.16,
                        _ => 0.5,
                    };
            }
            let left = if row.sub { x + 0.9 * size } else { x };
            let b = Bounds {
                l: left,
                t: y,
                r: left + laid.width,
                b: y + laid.ascent + laid.descent,
            };
            rows.push(Placed {
                row: i,
                bounds: b,
                baseline: y + laid.ascent,
                size: s,
                hidden,
            });
            y = b.b;
            if !hidden {
                bounds.r = bounds.r.max(b.r);
                bounds.b = b.b;
            }
        }
    }
    Block { rows, bounds, size }
}

/// What the formulas cover on the page (unrotated chart), `None` when nothing is written.
pub fn covered(geo: &Geo, glyphs: &Glyphs) -> Option<Bounds> {
    if !geo.spec.formulas || geo.spec.legend.is_empty() {
        return None;
    }
    let b = layout(geo, glyphs, false);
    (!b.rows.is_empty()).then_some(b.bounds)
}

/// A piece of a written formula.
#[derive(Clone, Debug, PartialEq)]
pub enum Ink {
    /// A pen line: points and pen width.
    Line(Vec<[f64; 2]>, f64),
    /// Printed letters: closed outlines to fill.
    Area(Vec<Vec<[f64; 2]>>),
}

/// The strokes (or printed letters) of one row, its baseline starting at `(x, baseline)`.
pub fn ink(glyphs: &Glyphs, row: &Row, x: f64, baseline: f64, size: f64) -> Vec<Ink> {
    let laid = typeset(glyphs, row, size);
    let mut out = Vec::new();
    // The same row always looks the same: the irregularities of the hand come from its text.
    let mut hand = crate::hand_line::seed_of(&row.text);
    if !row.word.is_empty() {
        write_text(
            glyphs,
            &row.word,
            x,
            baseline,
            size * WORD,
            &mut hand,
            &mut out,
        );
    }
    write_formula(
        glyphs,
        &laid.formula,
        x + laid.word,
        baseline,
        &mut hand,
        &mut out,
    );
    out
}

/// The strokes of any formula in this handwriting, for a line that is being typed.
pub fn formula_ink(
    glyphs: &Glyphs,
    text: &str,
    x: f64,
    baseline: f64,
    size: f64,
) -> (Vec<Ink>, f64) {
    let row = Row {
        key: String::new(),
        owner: String::new(),
        word: String::new(),
        text: text.to_owned(),
        color: 0,
        sub: false,
        mark: None,
    };
    let width = typeset(glyphs, &row, size).width;
    (ink(glyphs, &row, x, baseline, size), width)
}

fn write_formula(
    g: &Glyphs,
    laid: &formula_text::Layout,
    x0: f64,
    baseline: f64,
    hand: &mut u32,
    out: &mut Vec<Ink>,
) {
    for item in &laid.items {
        match item {
            Item::Text { text, x, y, size } => write_text(
                g,
                text,
                x0 + f64::from(*x),
                baseline + f64::from(*y),
                f64::from(*size),
                hand,
                out,
            ),
            Item::Rule { x0: a, x1, y, .. } => {
                let y = baseline + f64::from(*y);
                let (a, b) = (x0 + f64::from(*a), x0 + f64::from(*x1));
                let sag = (b - a) * 0.008 * wobble(hand);
                let sag = if g.is_printed() { 0.0 } else { sag };
                out.push(Ink::Line(
                    vec![[a, y - sag], [(a + b) / 2.0, y + sag], [b, y - sag]],
                    pen(g, laid_size(laid)),
                ));
            }
            Item::Symbol {
                c, x, top, w, h, ..
            } => {
                let (left, top) = (x0 + f64::from(*x), baseline + f64::from(*top));
                let (w, h) = (f64::from(*w), f64::from(*h));
                let width = pen(g, laid_size(laid));
                // The user's own sign, stretched to the height it needs; otherwise the built-in one.
                if let Some(own) = g.recorded().get(c) {
                    let sx = (w / own.width.max(0.05)).min(h * 1.2);
                    let left = left + (w - own.width * sx) / 2.0;
                    for s in &own.strokes {
                        let p = s.as_chunks::<2>().0.iter();
                        let line = p.map(|p| [left + p[0] * sx, top + p[1] * h]).collect();
                        out.push(Ink::Line(line, width));
                    }
                    continue;
                }
                for s in formula_text::strokes(*c) {
                    let p = s.iter();
                    out.push(Ink::Line(
                        p.map(|p| [left + f64::from(p[0]) * w, top + f64::from(p[1]) * h])
                            .collect(),
                        width,
                    ));
                }
            }
        }
    }
}

/// Font size a layout was made with, from its largest text.
fn laid_size(laid: &formula_text::Layout) -> f64 {
    laid.items
        .iter()
        .filter_map(|i| match i {
            Item::Text { size, .. } => Some(f64::from(*size)),
            _ => None,
        })
        .fold(0.0, f64::max)
}

fn pen(g: &Glyphs, size: f64) -> f64 {
    let k = if g.is_printed() {
        crate::hand_letters::PRINT_PEN * 0.85
    } else {
        0.1
    };
    (size * DIGIT * k).max(0.4)
}

fn write_text(
    g: &Glyphs,
    text: &str,
    x: f64,
    baseline: f64,
    size: f64,
    hand: &mut u32,
    out: &mut Vec<Ink>,
) {
    let h = size * DIGIT;
    let mut cx = x;
    for c in text.chars() {
        if let Some((k, at, rings)) = g.outline(c) {
            let place = |p: &[f64; 2]| {
                [
                    cx + (at[0] + p[0] * k) * h,
                    baseline + (at[1] + p[1] * k - 1.0) * h,
                ]
            };
            out.push(Ink::Area(
                rings
                    .iter()
                    .map(|r| r.iter().map(place).collect())
                    .collect(),
            ));
            cx += advance(g, c, h);
            continue;
        }
        let Some(glyph) = g.letter(c) else {
            cx += advance(g, c, h);
            continue;
        };
        let quirk = Quirk::next(hand, g, c);
        for s in (glyph.strokes.iter()).flat_map(|s| crate::hand_letters::pieces(s)) {
            let points: Vec<[f64; 2]> = s
                .iter()
                .map(|&p| {
                    let [u, v] = quirk.place(p);
                    [cx + u * h, baseline + (v - 1.0) * h]
                })
                .collect();
            if !points.is_empty() {
                out.push(Ink::Line(points, pen(g, size)));
            }
        }
        cx += advance(g, c, h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::{build, Spec};

    fn chart(edit: impl FnOnce(&mut Spec)) -> Diagram {
        let mut spec = Spec::signal();
        spec.formulas = true;
        edit(&mut spec);
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        Diagram {
            id: "c".into(),
            x: 40.0,
            y: 60.0,
            w: 300.0,
            h: 180.0,
            rot: None,
            s,
            extra: Default::default(),
        }
    }

    fn curve(axes: &Axes, id: &str, sig: Signal) -> Shape {
        sig.shape(axes, id.into(), "BALLPOINT", -1, 2.0)
    }

    fn sine() -> Signal {
        Signal {
            period: Some(2.0),
            ..Signal::new(Form::Sine, 0.0, 1.0)
        }
    }

    #[test]
    fn a_long_sum_goes_on_in_the_next_line_outside_of_brackets() {
        let text = "x[k] = 2δ[k] + 3δ[k−1] − δ[k−2] + 4δ[k−3]";
        assert_eq!(wrap(text, 60), [text]);
        assert_eq!(
            wrap(text, 24),
            ["x[k] = 2δ[k] + 3δ[k−1]", "− δ[k−2] + 4δ[k−3]"]
        );
        let text = "X(z) = (z² + 2z + 1)/(z² − 1)";
        assert_eq!(wrap(text, 12), ["X(z)", "= (z² + 2z + 1)/(z² − 1)"]);
        assert_eq!(wrap("", 12), [""]);
        assert_eq!(wrap("h[0] = 1;  h[1] = 2", 12), ["h[0] = 1;", "h[1] = 2"]);
        let text = "S_{xy} = Σ_{i} (x_{i} − x_{m})";
        assert_eq!(wrap(text, 24), [text], "marks of an index take no room");
    }

    #[test]
    fn every_curve_is_named_and_a_shaded_one_brings_its_integral() {
        let axes = Axes::of(&chart(|_| {})).unwrap();
        let mut a = curve(&axes, "a", sine());
        signal::set_shade(&mut a, &axes, Shade::Solid, Some((0.0, 1.0)));
        let b = curve(
            &axes,
            "b",
            Signal {
                base: 1.0,
                height: 0.0,
                ..Signal::new(Form::Line, 0.0, 1.0)
            },
        );
        let list = rows(&axes, &[a, b.clone()], &[], false, &|w| w.to_owned());
        let texts: Vec<&str> = list.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(list.len(), 3, "{texts:?}");
        assert!(texts[0].starts_with("x₁(t) = "), "{texts:?}");
        assert!(texts[1].starts_with("∫_{0}^{1} x₁ dt = 0,63"), "{texts:?}");
        assert_eq!(list[1].key, "a#area");
        assert_eq!(texts[2], "x₂(t) = 1");
        // Without the first curve nothing of it is left, and the second one moves up.
        let left = rows(&axes, &[b], &[], false, &|w| w.to_owned());
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].text, "x(t) = 1");
    }

    #[test]
    fn rows_survive_saving_and_are_drawn_with_the_chart() {
        let row = Row {
            key: "a".into(),
            owner: "a".into(),
            word: "Abtastung:".into(),
            text: "f_s = 1/T_s".into(),
            color: -65536,
            sub: true,
            mark: None,
        };
        let plain = chart(|_| {});
        let with = chart(|s| s.legend = vec![row.clone()]);
        assert_eq!(Spec::from_map(&with.s).legend, vec![row]);
        let g = Glyphs::default();
        let ink = |d: &Diagram| build(&Geo::from_element(d), &g);
        let extra = ink(&with).len() - ink(&plain).len();
        assert!(extra > 12, "{extra}");
        assert!(ink(&with).iter().any(|s| s.c == -65536));
        // Hidden, or the formulas switched off: only the chart.
        let hidden = chart(|s| {
            s.legend = Spec::from_map(&with.s).legend;
            s.formulas_hidden = vec!["a".into()];
        });
        assert_eq!(ink(&hidden).len(), ink(&plain).len());
        let off = chart(|s| {
            s.legend = Spec::from_map(&with.s).legend;
            s.formulas = false;
        });
        assert_eq!(ink(&off).len(), ink(&plain).len());
    }

    #[test]
    fn the_formulas_find_a_free_place_on_a_crowded_page() {
        // Two charts below each other on A4, too little room right of them for the full size.
        let page = Some((595.0, 842.0));
        let below = chart(|_| {});
        let mut geo = Geo::from_element(&below);
        geo.spec.legend = (0..4)
            .map(|i| Row {
                key: i.to_string(),
                owner: "s".into(),
                word: "Abtastung:".into(),
                text: "f = |f₀ − f_s| = 0,125 = 0,25·f₀".into(),
                color: 0,
                sub: true,
                mark: None,
            })
            .collect();
        (geo.x, geo.y, geo.w, geo.h) = (40.0, 300.0, 370.0, 170.0);
        let frame = |y: f64| Bounds {
            l: 40.0,
            t: y,
            r: 410.0,
            b: y + 170.0,
        };
        let around = Around {
            all: vec![frame(300.0), frame(110.0), frame(490.0)],
            charts: vec![frame(110.0), frame(490.0)],
        };
        let [x, y, k] = place(&geo, &Glyphs::default(), page, &around);
        geo.spec.formulas_auto = Some([x, y, k]);
        let b = layout(&geo, &Glyphs::default(), false).bounds;
        assert!(k < 1.0 && b.l >= 410.0 && b.r <= 595.0, "{k} {b:?}");
        assert!(b.t >= 280.0 && b.b <= 490.0, "beside its own chart: {b:?}");
        // With the page to itself it stands in full size right of the chart, and stays there.
        geo.spec.formulas_auto = None;
        let alone = Around {
            all: vec![frame(300.0)],
            charts: Vec::new(),
        };
        let at = place(&geo, &Glyphs::default(), None, &alone);
        let [dx, dy] = default_offset(&geo);
        assert_eq!(at, [dx, dy, 1.0]);
        geo.spec.formulas_auto = Some(at);
        assert_eq!(place(&geo, &Glyphs::default(), None, &alone), at);
        // A longer formula on a page that ends soon: nearer to the chart and smaller, at the same height.
        geo.spec.legend[0].sub = false;
        let b = layout(&geo, &Glyphs::default(), false).bounds;
        let page = Some((b.l + 0.85 * (b.r - b.l) + MARGIN, 842.0));
        let [x, y, k] = place(&geo, &Glyphs::default(), page, &alone);
        assert!(x > 0.0 && x <= dx && y == dy && k < 1.0, "{x} {y} {k}");
    }

    #[test]
    fn formulas_keep_their_side_when_the_chart_is_resized() {
        let tf = |sx: f64, sy: f64, e: &Diagram| crate::selection::Transform {
            anchor_x: e.x,
            anchor_y: e.y,
            stretch_x: sx,
            stretch_y: sy,
            ..Default::default()
        };
        let resized = |at: [f64; 2], sx: f64, sy: f64| {
            let mut e = chart(|s| s.formulas_at = Some(at));
            e.rot = None;
            let element = Element::Diagram(e.clone());
            let Element::Diagram(d) =
                crate::selection::transform(&element, tf(sx, sy, &e)).unwrap()
            else {
                panic!()
            };
            (e, d)
        };
        let at = |d: &Diagram| origin(&Geo::from_element(d));
        // Below: at the same height under the chart, and not moved sideways.
        let (e, _) = resized([0.0, 0.0], 1.0, 1.0);
        let (old, new) = resized([-e.w, e.h + 20.0], 1.5, 1.8);
        assert!((at(&new)[0] - at(&old)[0]).abs() < 0.2);
        assert!(
            (at(&new)[1] - new.y - new.h - 20.0).abs() < 0.2,
            "{:?}",
            at(&new)
        );
        // Beside: at the same distance from the right edge.
        let (_, new) = resized([24.0, 10.0], 0.6, 1.8);
        assert!((at(&new)[0] - new.x - new.w - 24.0).abs() < 0.2);
        assert!((at(&new)[1] - new.y - 10.0).abs() < 0.2);
    }

    #[test]
    fn a_long_series_ends_after_a_whole_term() {
        let long = (1..9)
            .map(|n| format!("2/{n}·sin({n}ω₀t)"))
            .collect::<Vec<_>>();
        let short = shorten(long.join(" + "));
        assert!(short.ends_with("ω₀t) + …"), "{short}");
        assert!(short.chars().count() <= LONGEST);
    }

    #[test]
    fn showing_hidden_rows_leaves_the_visible_ones_in_place() {
        let row = |k: &str| Row {
            key: k.into(),
            owner: k.into(),
            word: String::new(),
            text: format!("{k}(t) = 1"),
            color: -1,
            sub: false,
            mark: None,
        };
        let d = chart(|s| {
            s.legend = vec![row("a"), row("b"), row("c")];
            s.formulas_hidden = vec!["a".into()];
        });
        let geo = Geo::from_element(&d);
        let g = Glyphs::default();
        let quiet = layout(&geo, &g, false);
        let full = layout(&geo, &g, true);
        assert_eq!(quiet.rows.len(), 2);
        assert_eq!(full.rows[..2], quiet.rows[..]);
        assert_eq!(full.bounds, quiet.bounds);
        assert!(full.rows[2].hidden && full.rows[2].row == 0);
        assert_eq!(covered(&geo, &g), Some(quiet.bounds));
    }

    /// The lines of a sine have phases: over a magnitude axis the sum is `|X(f)|`, never `X(f)`.
    #[test]
    fn a_magnitude_axis_names_the_magnitude() {
        let mut spec = crate::diagram::Spec::signal();
        spec.x_name = "f".into();
        spec.y_name = "|X(f)|".into();
        assert_eq!(shown(&spec, "X₁"), "|X₁(f)|");
        spec.y_name = "X(f)".into();
        assert_eq!(shown(&spec, "X"), "X(f)");
        spec.x_name = "t".into();
        assert_eq!(shown(&spec, "x"), "x(t)");
    }

    #[test]
    fn the_ink_stays_inside_the_box_of_its_row() {
        for (g, text) in [Glyphs::default(), Glyphs::printed().clone()]
            .into_iter()
            .flat_map(|g| {
                [
                    "x₁(t) = 1,5·sin(π·t)",
                    "∫_{0}^{1} x₁ dt = 0,955",
                    "H(jπ) = X₂/X₁ = 0,6∠−45°",
                    "sqrt(2)·e^(−t/2)",
                    "Σ_{n=1}^{N} b_n",
                ]
                .map(|t| (g.clone(), t))
            })
        {
            let d = chart(|s| {
                s.legend = vec![Row {
                    key: "a".into(),
                    owner: "a".into(),
                    word: "Größe:".into(),
                    text: text.into(),
                    color: -1,
                    sub: false,
                    mark: None,
                }];
            });
            let geo = Geo::from_element(&d);
            let block = layout(&geo, &g, false);
            let b = block.rows[0].bounds;
            let at = &block.rows[0];
            let pad = 0.16 * at.size;
            for part in ink(&g, &geo.spec.legend[0], b.l, at.baseline, at.size) {
                let points = match part {
                    Ink::Line(p, _) => p,
                    Ink::Area(rings) => rings.concat(),
                };
                for [x, y] in points {
                    assert!(
                        x >= b.l - pad && x <= b.r + pad && y >= b.t - pad && y <= b.b + pad,
                        "{text}: {x} {y} outside {b:?}"
                    );
                }
            }
        }
    }

    /// A letter without strokes leaves a hole in the page, not a fallback font: everything the app writes into
    /// formulas needs a sign.
    #[test]
    fn every_sign_of_a_formula_can_be_written() {
        let g = Glyphs::default();
        let all = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZäöüÄÖÜß0123456789\
                   αβγδεζηθικλμνξοπρστυφχψωΓΔΘΛΞΠΣΦΨΩ₀₁₂₃₄₅₆₇₈₉\
                   +-−·*/=≈≠<>≤≥()[]{}|,.;:…°∠∞∂∇√±×÷'′%!?→∗∈&#_~";
        let missing: String = all.chars().filter(|&c| g.letter(c).is_none()).collect();
        assert_eq!(missing, "", "without strokes");
    }
}
