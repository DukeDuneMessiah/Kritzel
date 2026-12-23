//! Impulses that belong together as one signal with one equation, `x[k] = 2δ[k] + 3δ[k−1] − δ[k−2]` (user wish
//! 2026-12-22: "written in one line, as in the exercises, not one row per impulse"). Such a train is a discrete curve
//! (`Form::Discrete`) without a label of its own: a computed sequence carries one. Over time it is drawn as arrows, in
//! a sequence as dots.

use crate::model::Shape;
use crate::plot_expression::Expression;
use crate::signal::{self, Axes, Form, Signal};
use serde_json::{json, Value};

type Point = [f64; 2];

/// Key of the rule a sequence was typed with (`0,5^k·step(k)`): its values follow the axis.
const RULE: &str = "rule";
/// Most impulses that still have handles of their own.
const HANDLES: usize = 40;

/// A signal the user made of single impulses, by drawing or typing (not a computed sequence).
pub fn is_train(shape: &Shape) -> bool {
    Signal::of(shape).is_some_and(|s| s.form == Form::Discrete)
        && signal::equation(shape).is_none()
        && rule(shape).is_none()
}

/// The rule a sequence was typed with.
pub fn rule(shape: &Shape) -> Option<&str> {
    shape.extra.get(RULE)?.as_str().filter(|r| !r.is_empty())
}

/// A single impulse or a train: what a further impulse of the same color is added to.
pub fn joins(shape: &Shape) -> bool {
    is_train(shape)
        || Signal::of(shape)
            .is_some_and(|s| s.form == Form::Dirac && s.period.is_none() && s.base.abs() < 1e-9)
}

/// The impulses of a curve (place and weight), if it consists of impulses only.
pub fn of(shape: &Shape) -> Option<Vec<Point>> {
    let sig = Signal::of(shape)?;
    match sig.form {
        Form::Discrete => {
            let stems = signal::discrete_stems(shape).into_iter();
            Some(stems.map(|[k, v]| [k + sig.t0, v + sig.base]).collect())
        }
        Form::Dirac if joins(shape) => Some(vec![[sig.t0, sig.height]]),
        _ => None,
    }
}

/// Impulses sorted by place, one per place, without those of weight 0.
pub fn merged(mut list: Vec<Point>) -> Vec<Point> {
    list.retain(|p| p[0].is_finite() && p[1].is_finite());
    list.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<Point> = Vec::new();
    for [t, w] in list {
        match out.last_mut() {
            Some(last) if (last[0] - t).abs() < 1e-6 => last[1] += w,
            _ => out.push([t, w]),
        }
    }
    out.retain(|p| p[1].abs() > 1e-9);
    out
}

/// Makes `shape` the train of these impulses; its look stays.
pub fn set(shape: &mut Shape, axes: &Axes, stems: &[Point]) {
    shape.extra.remove(RULE);
    Signal::set_discrete(shape, axes, &merged(stems.to_vec()), None);
}

/// Adds an impulse drawn into a chart; one drawn over another takes its place.
pub fn add(shape: &mut Shape, axes: &Axes, [t, w]: Point) {
    let mut stems = of(shape).unwrap_or_default();
    let near = if on_whole_numbers(axes) {
        0.5
    } else {
        axes.step_x() * 0.12
    };
    stems.retain(|p| (p[0] - t).abs() >= near);
    stems.push([t, w]);
    set(shape, axes, &stems);
}

/// Whether the impulses of this chart stand at whole numbers only.
pub fn on_whole_numbers(axes: &Axes) -> bool {
    axes.geo().spec.role() == crate::diagram::ChartRole::Discrete
}

/// The tips of the impulses in the chart: index in [`of`], place and weight, and the point on the page.
pub fn tips(shape: &Shape, axes: &Axes) -> Vec<(usize, Point, Point)> {
    if !is_train(shape) {
        return Vec::new();
    }
    let ((l, r), (b, t)) = (axes.x_range(), axes.y_range());
    let stems = of(shape).unwrap_or_default();
    if stems.len() > HANDLES {
        return Vec::new();
    }
    let inside = |p: &Point| (l - 1e-9..=r + 1e-9).contains(&p[0]);
    let list = stems.into_iter().enumerate().filter(|(_, p)| inside(p));
    let [dx, dy] = beside(shape, axes);
    list.map(|(i, p)| {
        let at = [p[0], p[1].clamp(b, t)];
        let [x, y] = axes.page(at);
        (i, at, [x + dx, y + dy])
    })
    .collect()
}

/// Key of how far a sequence stands beside its places, in page points along the axis.
const ASIDE: &str = "aside";

/// Sequences that share a place stand next to each other there, as one draws `x[k]` and `h[k]` into one chart. The
/// places in `signals` whose drawing changed.
pub(crate) fn stand_apart(signals: &mut [Shape], axes: &Axes) -> Vec<usize> {
    let mut changed = Vec::new();
    let mut taken: Vec<f64> = Vec::new();
    let mut before = 0;
    for (i, shape) in signals.iter_mut().enumerate() {
        if !is_train(shape) {
            if shape.extra.remove(ASIDE).is_some() {
                changed.push(i);
            }
            continue;
        }
        let places: Vec<f64> = of(shape).unwrap_or_default().iter().map(|p| p[0]).collect();
        let shared = |t: &f64| taken.iter().any(|u| (u - t).abs() < 1e-6);
        let aside = if places.iter().any(shared) {
            // Right, left, further right …
            before += 1;
            let far = f64::from((before + 1) / 2) * 5.0;
            if before % 2 == 1 {
                far
            } else {
                -far
            }
        } else {
            0.0
        };
        taken.extend(places);
        let now = shape.extra.get(ASIDE).and_then(Value::as_f64);
        if now.unwrap_or(0.0) != aside {
            if aside == 0.0 {
                shape.extra.remove(ASIDE);
            } else {
                shape.extra.insert(ASIDE.into(), aside.into());
            }
            changed.push(i);
        }
    }
    for &i in &changed {
        if let Some(sig) = Signal::of(&signals[i]) {
            sig.apply(&mut signals[i], axes);
        }
    }
    changed
}

/// How far a sequence stands beside its places, on the page.
pub(crate) fn beside(shape: &Shape, axes: &Axes) -> Point {
    let Some(aside) = shape.extra.get(ASIDE).and_then(Value::as_f64) else {
        return [0.0, 0.0];
    };
    let (x, y) = (axes.x_range().0, axes.y_range().0);
    let (a, b) = (axes.page([x, y]), axes.page([x + axes.step_x(), y]));
    let long = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
    let k = aside.clamp(-0.35 * long, 0.35 * long) / long;
    [(b[0] - a[0]) * k, (b[1] - a[1]) * k]
}

/// The train after the tip of impulse `i` was dragged by `by` (axis values), snapped to `unit`. Before the pen lifts,
/// impulses may meet or have weight 0; [`merged`] settles that.
pub fn dragged(shape: &Shape, axes: &Axes, i: usize, by: Point, unit: Point) -> Vec<Point> {
    let mut stems = of(shape).unwrap_or_default();
    let ((l, r), whole) = (axes.x_range(), on_whole_numbers(axes));
    if let Some(p) = stems.get_mut(i) {
        let snap = |v: f64, u: f64| {
            let v = (v / u).round() * u;
            (v * 1e9).round() / 1e9
        };
        let ux = if whole { 1.0 } else { unit[0].max(1e-9) };
        // Pulled upwards it stays where it stands, however unsteady the hand.
        let t = snap(p[0] + by[0], ux);
        if by[0].abs() >= 0.6 * ux {
            p[0] = t.clamp(l.min(p[0]), r.max(p[0]));
        }
        p[1] = snap(p[1] + by[1], unit[1].max(1e-9));
    }
    stems
}

/// `2δ[k] + 3δ[k−1] − δ[k−2]`, in square brackets over whole numbers `k`.
pub fn formula(stems: &[Point], var: &str) -> String {
    let (open, close) = if matches!(var, "k" | "κ") {
        ('[', ']')
    } else {
        ('(', ')')
    };
    let mut out = String::new();
    for [t, w] in merged(stems.to_vec()) {
        out.push_str(match (out.is_empty(), w < 0.0) {
            (true, true) => "−",
            (true, false) => "",
            (false, true) => " − ",
            (false, false) => " + ",
        });
        let weight = signal::format_value(w.abs());
        if weight != "1" {
            out.push_str(&weight);
        }
        out.push('δ');
        out.push(open);
        out.push_str(var);
        let place = signal::format_value(t.abs());
        if place != "0" {
            out.push(if t > 0.0 { '−' } else { '+' });
            out.push_str(&place);
        }
        out.push(close);
    }
    if out.is_empty() {
        out.push('0');
    }
    out
}

/// The impulses of an equation as one writes it: a sum of `δ` (also `d`, `delta`, `dirac`) or the values from k = 0 on
/// in braces, `{2; 3; −1}`. `None` for anything else.
pub fn parse(text: &str) -> Option<Vec<Point>> {
    if text.len() > 600 {
        return None;
    }
    let body = text.rsplit_once('=').map_or(text, |(_, body)| body);
    let number = |s: &str| -> Option<f64> {
        let s = s.trim().trim_end_matches(['·', '*']);
        Expression::parse(s)?.constant()
    };
    let body = body.trim();
    if let Some(list) = body.strip_prefix('{') {
        let list = list.trim_end_matches('}').trim();
        let parts: Vec<&str> = if list.contains(';') {
            list.split(';').collect()
        } else if list.contains(", ") || !list.contains(' ') {
            list.split(',').collect()
        } else {
            list.split_whitespace().collect()
        };
        let values: Option<Vec<f64>> = parts.into_iter().map(number).collect();
        let stems = values?.into_iter().enumerate();
        let stems = merged(stems.map(|(k, v)| [k as f64, v]).collect());
        return (!stems.is_empty()).then_some(stems);
    }
    let mut body: String = body
        .to_lowercase()
        .replace("delta", "δ")
        .replace("dirac", "δ")
        .replace('−', "-")
        .replace('[', "(")
        .replace(']', ")");
    body = body.replace("d(", "δ(");
    if !body.contains('δ') {
        return None;
    }
    // Cut into terms at the signs outside of brackets.
    let mut terms: Vec<String> = vec![String::new()];
    let mut depth = 0;
    for c in body.chars() {
        depth += i32::from(c == '(') - i32::from(c == ')');
        let started = !terms
            .last()?
            .trim()
            .trim_start_matches(['+', '-'])
            .is_empty();
        if matches!(c, '+' | '-') && depth == 0 && started {
            terms.push(String::new());
        }
        terms.last_mut()?.push(c);
    }
    let mut stems = Vec::new();
    for term in terms {
        let (weight, place) = term.split_once('δ')?;
        let weight: String = weight.split_whitespace().collect();
        let weight = match weight.trim_start_matches('+') {
            "" => 1.0,
            "-" => -1.0,
            w => number(w)?,
        };
        let (place, after) = place.trim().strip_prefix('(')?.rsplit_once(')')?;
        if !after.trim().is_empty() {
            return None;
        }
        let place = place.trim();
        let shift = ["t", "k", "n", "x", "f", "ω", "τ", "κ"]
            .iter()
            .find_map(|v| place.strip_prefix(v))?
            .trim();
        let at = if shift.is_empty() {
            0.0
        } else if shift.starts_with(['+', '-']) {
            -number(shift)?
        } else {
            return None;
        };
        stems.push([at, weight]);
    }
    let stems = merged(stems);
    (!stems.is_empty()).then_some(stems)
}

/// Makes `shape` the sequence of the typed rule `source` (`0,5^k·step(k)`): one value per whole number on the axis.
pub fn set_rule(shape: &mut Shape, axes: &Axes, source: &str) -> bool {
    let body = source.rsplit_once('=').map_or(source, |(_, body)| body);
    let Some(stems) = values(body, axes) else {
        return false;
    };
    Signal::set_discrete(shape, axes, &stems, None);
    shape.extra.insert(RULE.into(), body.trim().into());
    true
}

fn values(rule: &str, axes: &Axes) -> Option<Vec<Point>> {
    let expr = Expression::parse(&rule.replace('[', "(").replace(']', ")"))?;
    let (l, r) = axes.x_range();
    let (first, last) = (l.ceil() as i64, r.floor() as i64);
    let list: Vec<Point> = (first..=last.min(first + 400))
        .map(|k| [k as f64, expr.value(k as f64)])
        .filter(|p| p[1].is_finite())
        .collect();
    (list.iter().any(|p| p[1].abs() > 1e-9)).then_some(list)
}

/// Before a discrete curve is drawn on `axes`: a typed sequence takes the values of the axis, impulses stand on the
/// axis and, in a sequence, at whole numbers; and whether they are drawn as arrows is noted for the drawing.
pub(crate) fn settle(shape: &mut Shape, sig: &mut Signal, axes: &Axes) {
    let arrow = !on_whole_numbers(axes);
    let is_impulse = matches!(sig.form, Form::Dirac | Form::Discrete);
    if is_impulse && arrow == (sig.form == Form::Discrete) {
        shape.extra.insert(ARROW.into(), arrow.into());
    } else {
        shape.extra.remove(ARROW);
    }
    if sig.form != Form::Discrete || signal::equation(shape).is_some() {
        return;
    }
    let stems = match rule(shape).map(str::to_owned) {
        Some(rule) => values(&rule, axes),
        None if !arrow && sig.t0.fract() != 0.0 => {
            sig.t0 = sig.t0.round();
            None
        }
        None => None,
    };
    if let Some(stems) = stems {
        sig.t0 = 0.0;
        let list: Vec<Value> = stems.iter().map(|p| json!([p[0], p[1]])).collect();
        shape.extra.insert("stems".into(), Value::Array(list));
    }
    sig.base = 0.0;
}

/// Key that says how the impulses are drawn where it is not usual for the kind of curve: `true` arrows, `false` dots.
const ARROW: &str = "arrow_heads";

/// Whether this is a train of impulses over time or frequency (`x(t) = δ(t) + 2δ(t−1)`), not a sequence of numbers.
pub fn over_time(shape: &Shape) -> bool {
    is_train(shape) && arrows(shape, Form::Discrete)
}

/// Whether the impulses of a curve are drawn as arrows (over time) or as stems with dots (a sequence).
pub(crate) fn arrows(shape: &Shape, form: Form) -> bool {
    let noted = shape.extra.get(ARROW).and_then(Value::as_bool);
    noted.unwrap_or(form == Form::Dirac)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;
    use crate::model::Diagram;

    fn axes(spec: Spec) -> Axes {
        let mut s = serde_json::Map::new();
        spec.write_into(&mut s);
        Axes::of(&Diagram {
            id: "d".into(),
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 260.0,
            rot: None,
            s,
            extra: Default::default(),
        })
        .unwrap()
    }

    fn train(axes: &Axes, stems: &[Point]) -> Shape {
        let mut s = Signal::new(Form::Discrete, 0.0, 1.0).shape(axes, "x".into(), "B", 0, 2.0);
        set(&mut s, axes, stems);
        s
    }

    #[test]
    fn one_equation_as_on_paper_and_back() {
        let list = [[0.0, 2.0], [1.0, 3.0], [2.0, -1.0], [3.0, -4.0]];
        let text = formula(&list, "k");
        assert_eq!(text, "2δ[k] + 3δ[k−1] − δ[k−2] − 4δ[k−3]");
        assert_eq!(parse(&text).unwrap(), list);
        assert_eq!(formula(&[[-0.5, -1.0]], "t"), "−δ(t+0,5)");
        for (typed, want) in [
            ("x(t) = δ(t) + 2δ(t−1)", vec![[0.0, 1.0], [1.0, 2.0]]),
            (
                "h[k]=3*d[k]-2 d[k-1]+d[k-2]",
                vec![[0.0, 3.0], [1.0, -2.0], [2.0, 1.0]],
            ),
            ("-delta(t+1/2)", vec![[-0.5, -1.0]]),
            ("0,5·δ(f − 2) + 1/2 δ(f+2)", vec![[-2.0, 0.5], [2.0, 0.5]]),
            ("{2; 0; -1,5}", vec![[0.0, 2.0], [2.0, -1.5]]),
            ("x[k] = {1, 2, 1}", vec![[0.0, 1.0], [1.0, 2.0], [2.0, 1.0]]),
            ("δ[k] + δ[k]", vec![[0.0, 2.0]]),
        ] {
            assert_eq!(parse(typed), Some(want), "{typed}");
        }
        for other in [
            "2t",
            "δ",
            "δ(t",
            "sin(t)",
            "δ(2t)",
            "δ(t-1)·t",
            "",
            "{}",
            "δ[k] − δ[k]",
        ] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn drawn_impulses_join_and_replace_each_other() {
        let time = axes(Spec::signal());
        let mut x = Signal::new(Form::Dirac, 1.0, 1.0).shape(&time, "x".into(), "B", 0, 2.0);
        assert!(joins(&x));
        add(&mut x, &time, [3.0, -2.0]);
        assert_eq!(of(&x).unwrap(), [[1.0, 1.0], [3.0, -2.0]]);
        // Drawn again, taller.
        add(&mut x, &time, [3.05, 1.5]);
        assert_eq!(of(&x).unwrap(), [[1.0, 1.0], [3.05, 1.5]]);
        assert!(arrows(&x, Form::Discrete) && is_train(&x));
        let seq = axes(Spec::discrete());
        let y = train(&seq, &[[0.0, 2.0], [1.0, 1.0]]);
        assert!(!arrows(&y, Form::Discrete));
        let one = Signal::new(Form::Dirac, 1.0, 1.0).shape(&seq, "x".into(), "B", 0, 2.0);
        assert!(!arrows(&one, Form::Dirac), "a dot in a sequence");
    }

    #[test]
    fn a_tip_is_dragged_alone_and_the_whole_train_shifts() {
        let seq = axes(Spec::discrete());
        let mut x = train(&seq, &[[0.0, 2.0], [1.0, 1.0], [2.0, -1.0]]);
        assert_eq!(tips(&x, &seq).len(), 3);
        // A slightly slanted pull upwards.
        let up = dragged(&x, &seq, 1, [0.3, 0.9], [0.5, 0.5]);
        assert_eq!(up, [[0.0, 2.0], [1.0, 2.0], [2.0, -1.0]]);
        let onto = dragged(&x, &seq, 1, [0.9, 0.0], [0.5, 0.5]);
        assert_eq!(merged(onto), [[0.0, 2.0]], "1 and −1 cancel each other");
        let mut sig = Signal::of(&x).unwrap();
        (sig.t0, sig.base) = (1.2, 0.4);
        sig.apply(&mut x, &seq);
        assert_eq!(of(&x).unwrap(), [[1.0, 2.0], [2.0, 1.0], [3.0, -1.0]]);
    }

    #[test]
    fn a_typed_sequence_follows_its_axis() {
        let mut spec = Spec::discrete();
        (spec.x.min, spec.x.max) = (-1.0, 4.0);
        let seq = axes(spec.clone());
        let mut x = Signal::new(Form::Discrete, 0.0, 1.0).shape(&seq, "x".into(), "B", 0, 2.0);
        assert!(set_rule(&mut x, &seq, "x[k] = 0,5^k*step(k)"));
        assert_eq!(
            of(&x).unwrap()[..4],
            [[-1.0, 0.0], [0.0, 1.0], [1.0, 0.5], [2.0, 0.25]]
        );
        assert!(!is_train(&x) && rule(&x) == Some("0,5^k*step(k)"));
        spec.x.max = 9.0;
        Signal::of(&x).unwrap().apply(&mut x, &axes(spec));
        assert_eq!(of(&x).unwrap().len(), 11);
        assert!(!set_rule(&mut x, &seq, "nonsense("));
    }
}
