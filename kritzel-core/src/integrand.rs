//! What is integrated over a filled area when the user writes it himself (user wish 2026-12-23: "why can I only change
//! the limits of an integral and not the integral?"): `x₁²` for the energy of a signal, `t·x₁` for a moment, another
//! curve or a difference of two.
//!
//! An area remembers its integrand (key [`KEY`]) with the ids of the curves in place of their names (`{sg12}^2`): the
//! names are numbers that change when a curve comes or goes.

use crate::model::{Element, Shape};
use crate::plot_expression::Expression;
use crate::signal::{Axes, Form, Signal};
use crate::signal_transform::region_curve;

/// In the `area` entry of an area shape, and on a curve that is filled as a whole.
pub const KEY: &str = "expr";
pub const SHADE_KEY: &str = "shadeExpr";

/// The curves of a chart that have a value at every place, with their names. Impulses and sequences have none.
fn named<'a>(signals: &'a [Shape], var: &str) -> Vec<(&'a Shape, Signal, String)> {
    let names = crate::chart_legend::names(signals, var);
    (signals.iter().zip(names))
        .filter_map(|(s, name)| Some((s, Signal::of(s)?, name)))
        .filter(|(_, g, _)| !matches!(g.form, Form::Dirac | Form::Discrete))
        .collect()
}

/// The names an integrand can use, for the keypad.
pub fn names(signals: &[Shape], var: &str) -> Vec<String> {
    (named(signals, var).into_iter())
        .map(|(_, _, name)| name)
        .collect()
}

/// `x₁` as it may be typed or written: `x₁`, `x1`, `x_1`.
fn spellings(name: &str) -> Vec<String> {
    let digit = |c: char| ('₀'..='₉').contains(&c);
    let plain: String = (name.chars())
        .map(|c| match digit(c) {
            true => char::from(b'0' + (c as u32 - '₀' as u32) as u8),
            false => c,
        })
        .collect();
    let mut all = vec![name.to_owned(), plain.clone()];
    if let Some(at) = plain.find(|c: char| c.is_ascii_digit()).filter(|i| *i > 0) {
        all.push(format!("{}_{}", &plain[..at], &plain[at..]));
    }
    all
}

/// The text with the ids of the curves in place of their names; `None` when it is no integrand over `var`. A plain `x`
/// is the curve `own`, where none has that name.
pub fn store(text: &str, signals: &[Shape], var: &str, own: Option<&str>) -> Option<String> {
    let mut words: Vec<(String, &str)> = named(signals, var)
        .into_iter()
        .flat_map(|(s, _, name)| spellings(&name).into_iter().map(|w| (w, s.id.as_str())))
        .collect();
    // One curve alone is called x; x₁ is meant just as well.
    if let Some(id) = words.iter().find(|(w, _)| w == "x").map(|(_, id)| *id) {
        words.extend(spellings("x₁").into_iter().map(|w| (w, id)));
    }
    if var != "x" && words.iter().all(|(w, _)| w != "x") {
        words.extend(own.map(|id| ("x".to_owned(), id)));
    }
    // `x₁₂` before `x₁`.
    words.sort_by_key(|(w, _)| std::cmp::Reverse(w.chars().count()));
    let mut out = String::new();
    let mut rest = text.trim();
    let mut last = ' ';
    while let Some(c) = rest.chars().next() {
        let begins = !last.is_alphabetic();
        let found = words.iter().filter(|_| begins).find_map(|(word, id)| {
            let after = rest.strip_prefix(word.as_str())?;
            let digit = |c: char| c.is_ascii_digit() || ('₀'..='₉').contains(&c);
            let numbered = word.ends_with(digit);
            let goes_on = |c: char| digit(c) || (!numbered && c.is_alphabetic());
            let ends = !after.starts_with(goes_on);
            ends.then_some((id, after))
        });
        if let Some((id, after)) = found {
            out.push_str(&format!("{{{id}}}"));
            // `x₁(t)` is `x₁`.
            rest = after.strip_prefix(&format!("({var})")).unwrap_or(after);
            last = '}';
        } else {
            out.push(c);
            last = c;
            rest = &rest[c.len_utf8()..];
        }
    }
    parse(&out, signals, var).map(|_| out)
}

/// The stored text as an expression over `var`, its curves numbered as in `signals`.
fn parse(stored: &str, signals: &[Shape], var: &str) -> Option<Expression> {
    let mut text = String::new();
    let mut rest = stored;
    while let Some((before, after)) = rest.split_once('{') {
        let (id, after) = after.split_once('}')?;
        let at = signals.iter().position(|s| s.id == id)?;
        text.push_str(&format!("{before}{{{at}}}"));
        rest = after;
    }
    text.push_str(rest);
    Expression::parse_over(&text, var)
}

/// The stored integrand with the names the curves have now, as one writes it.
pub fn written(stored: &str, signals: &[Shape], var: &str) -> Option<String> {
    let names = crate::chart_legend::names(signals, var);
    let mut text = String::new();
    let mut rest = stored;
    while let Some((before, after)) = rest.split_once('{') {
        let (id, after) = after.split_once('}')?;
        let at = signals.iter().position(|s| s.id == id)?;
        text.push_str(before);
        text.push_str(&names[at]);
        rest = after;
    }
    text.push_str(rest);
    let text = crate::plot_expression::as_written(&text);
    Some(crate::plot_expression::handwritten(&text))
}

/// `body` in brackets when it is a sum: `∫ (x₁ + 1) dt`.
pub fn bracketed(body: &str) -> String {
    let mut depth = 0;
    let sum = body.char_indices().any(|(i, c)| {
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            _ => {}
        }
        let after_sign = body[..i].trim_end().ends_with(['·', '/', '^', '(']);
        i > 0 && depth == 0 && matches!(c, '+' | '-' | '−') && !after_sign
    });
    if sum {
        format!("({body})")
    } else {
        body.to_owned()
    }
}

/// A single curve or the difference of two, as `(upper, lower)`: the area itself can show it.
pub fn plain(stored: &str) -> Option<(String, Option<String>)> {
    let text: String = (stored.chars().filter(|c| !c.is_whitespace()))
        .map(|c| if c == '−' { '-' } else { c })
        .collect();
    let text = text
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or(&text);
    let (first, rest) = text.strip_prefix('{')?.split_once('}')?;
    let second = match rest {
        "" => None,
        _ => Some(rest.strip_prefix("-{")?.strip_suffix('}')?),
    };
    let clean = |id: &str| !id.contains(['{', '}']);
    (clean(first) && second.is_none_or(clean))
        .then(|| (first.to_owned(), second.map(str::to_owned)))
}

/// The only curve an area lies under, or the filled curve itself.
pub fn own_curve(shape: &Shape) -> Option<&str> {
    let Some(area) = shape.extra.get("area") else {
        return Some(&shape.id);
    };
    let mut all = crate::signal_region::boundaries(area);
    let first = all.next()?;
    all.all(|id| id == first).then_some(first)
}

/// Integrates `stored` over the filled area `id` (an area, or a curve that is filled as a whole), `None` for the area
/// itself again. A curve or the difference of two moves the filling there; anything else leaves it where it is.
pub fn set(elements: &mut [Element], id: &str, axes: &Axes, stored: Option<&str>) -> bool {
    let at = |elements: &[Element]| {
        (elements.iter()).position(|e| matches!(e, Element::Shape(s) if s.id == id))
    };
    let Some(i) = at(elements) else {
        return false;
    };
    let Element::Shape(old) = elements[i].clone() else {
        return false;
    };
    let mut new = old.clone();
    let target = stored.and_then(plain);
    let Some(area) = new.extra.get_mut("area").and_then(|a| a.as_object_mut()) else {
        let itself = target.is_some_and(|(up, lo)| up == id && lo.is_none());
        match stored.filter(|_| !itself) {
            Some(text) => new.extra.insert(SHADE_KEY.into(), text.into()),
            None => new.extra.remove(SHADE_KEY),
        };
        elements[i] = Element::Shape(new);
        return true;
    };
    area.remove(KEY);
    // The end of a face is found numerically: 1,9999999995 is 2.
    let limit = |v: Option<&serde_json::Value>| Some((v?.as_f64()? * 1e7).round() / 1e7);
    let (Some(stored), Some(a), Some(b)) = (stored, limit(area.get("a")), limit(area.get("b")))
    else {
        elements[i] = Element::Shape(new);
        return true;
    };
    if let Some((up, lo)) = target {
        let lo = lo.unwrap_or_default();
        let same = area.get("up").and_then(|v| v.as_str()) == Some(&up)
            && area.get("lo").and_then(|v| v.as_str()) == Some(&lo)
            && !area.contains_key("ups")
            && !area.contains_key("los");
        if same {
            elements[i] = Element::Shape(new);
            return true;
        }
        for key in ["ups", "los", "wavePeak", "cycle", "seed"] {
            area.remove(key);
        }
        area.insert("up".into(), up.into());
        area.insert("lo".into(), lo.into());
        crate::signal_region::set_limits(new.extra.get_mut("area").unwrap(), [Some(a), Some(b)]);
        elements[i] = Element::Shape(new);
        crate::signal_region::refit_chart_areas(elements, axes.id());
        let signals: Vec<Shape> = (elements.iter())
            .filter_map(|e| match e {
                Element::Shape(s) if s.k == crate::signal::KIND => Some(s.clone()),
                _ => None,
            })
            .collect();
        let want = value(stored, axes, &signals, a, b);
        let fits = match &elements[i] {
            Element::Shape(s) => {
                let got = s.extra["area"].get("A").and_then(|v| v.as_f64());
                let close = |(v, w): (f64, f64)| (v - w).abs() <= 1e-3 * (1.0 + w.abs());
                got.zip(want).is_some_and(close)
            }
            _ => false,
        };
        if fits {
            return true;
        }
    }
    // Below the axis, across a zero or a product: the filling shows from where to where, the row says what.
    let mut kept = old;
    kept.extra.get_mut("area").unwrap()[KEY] = stored.into();
    elements[i] = Element::Shape(kept);
    true
}

/// `∫ₐᵇ` of a stored integrand; `None` when it has no finite value there.
pub fn value(stored: &str, axes: &Axes, signals: &[Shape], a: f64, b: f64) -> Option<f64> {
    let var = crate::chart_legend::variable(&axes.geo().spec);
    let expression = parse(stored, signals, var)?;
    let used = expression.names();
    type Read = Box<dyn Fn(f64) -> Option<f64>>;
    let mut curves: Vec<Option<Read>> = Vec::new();
    let mut cuts = vec![a, b];
    for (i, shape) in signals.iter().enumerate() {
        let sig = Signal::of(shape).filter(|_| used.contains(&i));
        curves.push(sig.map(|sig| {
            cuts.extend(sig.knots(a, b));
            cuts.extend(
                [sig.from, sig.to]
                    .into_iter()
                    .flatten()
                    .filter(|t| *t > a && *t < b),
            );
            region_curve(shape, sig)
        }));
    }
    cuts.sort_by(f64::total_cmp);
    // Outside of the piece it was drawn on a signal is zero.
    let curve = |i: usize, t: f64| curves[i].as_ref().and_then(|f| f(t)).unwrap_or(0.0);
    let sum = |steps: f64| -> f64 {
        const NODES: [(f64, f64); 3] = [
            (0.0, 8.0 / 9.0),
            (0.774_596_669_241_483_4, 5.0 / 9.0),
            (-0.774_596_669_241_483_4, 5.0 / 9.0),
        ];
        let mut total = 0.0;
        for w in cuts.windows(2) {
            let length = w[1] - w[0];
            if length <= 1e-12 {
                continue;
            }
            let n = (steps * length / (b - a)).ceil().max(4.0);
            let h = length / n;
            for k in 0..n as usize {
                let middle = w[0] + (k as f64 + 0.5) * h;
                for (at, weight) in NODES {
                    let t = middle + at * h / 2.0;
                    total += weight * h / 2.0 * expression.value_over(t, &|i| curve(i, t));
                }
            }
        }
        total
    };
    // Twice: next to a pole the sum never settles.
    let (rough, fine) = (sum(240.0), sum(630.0));
    let settled = (rough - fine).abs() <= 2e-3 * fine.abs().max(0.05);
    (fine.is_finite() && settled).then_some(fine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;

    fn chart() -> (Axes, Vec<Shape>) {
        let mut d = crate::model::Diagram {
            id: "c".into(),
            x: 0.0,
            y: 0.0,
            w: 380.0,
            h: 175.0,
            rot: None,
            s: Default::default(),
            extra: Default::default(),
        };
        Spec::signal().write_into(&mut d.s);
        let axes = Axes::of(&d).unwrap();
        let mut train = Signal::new(Form::Rect, 0.0, 2.0);
        (train.period, train.width) = (Some(2.0), 1.0);
        let mut level = Signal::new(Form::Line, 0.0, 0.0);
        (level.height, level.base) = (0.0, 1.5);
        let shape = |s: Signal, id: &str| s.shape(&axes, id.into(), "BALLPOINT", 0, 2.0);
        let all = vec![shape(train, "sg-A"), shape(level, "sg-B")];
        (axes, all)
    }

    #[test]
    fn an_integrand_is_read_with_the_names_of_the_curves() {
        let (axes, signals) = chart();
        for (text, stored, shown, a, b, want) in [
            ("x₁²", "{sg-A}²", "x₁²", 2.0, 3.0, 4.0),
            ("x1^2", "{sg-A}^2", "x₁^2", 0.0, 6.0, 12.0),
            ("x_1(t)·x2", "{sg-A}·{sg-B}", "x₁·x₂", 0.0, 1.0, 3.0),
            ("t*x1", "t*{sg-A}", "t·x₁", 2.0, 3.0, 5.0),
            ("2x1", "2{sg-A}", "2x₁", 2.0, 2.5, 2.0),
            ("x₂ − x₁", "{sg-B} − {sg-A}", "x₂ − x₁", 0.0, 1.0, -0.5),
            (
                "cos(pi*t)*x2",
                "cos(pi*t)*{sg-B}",
                "cos(π·t)·x₂",
                0.0,
                0.5,
                1.5 / std::f64::consts::PI,
            ),
            (
                "abs(x1-x2)",
                "abs({sg-A}-{sg-B})",
                "abs(x₁-x₂)",
                0.0,
                2.0,
                2.0,
            ),
            ("1", "1", "1", 1.0, 4.0, 3.0),
        ] {
            assert_eq!(
                store(text, &signals, "t", None).as_deref(),
                Some(stored),
                "{text}"
            );
            assert_eq!(
                written(stored, &signals, "t").as_deref(),
                Some(shown),
                "{text}"
            );
            let v = value(stored, &axes, &signals, a, b).unwrap();
            assert!((v - want).abs() < 1e-6, "{text}: {v}");
        }
    }

    #[test]
    fn nonsense_and_unknown_curves_are_refused() {
        let (axes, signals) = chart();
        for text in [
            "x3", "x", "", "x1+", "y", "k", "sin", "x1;x2", "{sg-A", "{5}",
        ] {
            assert!(store(text, &signals, "t", None).is_none(), "{text}");
        }
        // A pole inside the limits.
        assert!(value("1/(t-1)^2", &axes, &signals, 0.0, 2.0).is_none());
        // A curve that is gone.
        assert!(written("{sg-A}", &signals[1..], "t").is_none());
        // One curve alone is just x.
        for text in ["x^2", "x₁^2", "x1^2"] {
            let stored = store(text, &signals[..1], "t", None);
            assert_eq!(stored.as_deref(), Some("{sg-A}^2"), "{text}");
        }
        assert_eq!(
            written("{sg-A}^2", &signals[..1], "t").as_deref(),
            Some("x^2")
        );
    }

    #[test]
    fn an_area_takes_what_is_integrated_over_it() {
        let (axes, signals) = chart();
        let area = |up: &str, lo: &str, a: f64, b: f64| {
            Shape {
            id: "ar".into(),
            k: "POLY".into(),
            extra: serde_json::from_value(serde_json::json!({"area": {
                "chart": "c", "a": a, "b": b, "up": up, "lo": lo, "seed": [(a + b) / 2.0, 0.5], "A": 2.0
            }}))
            .unwrap(),
            ..signals[0].clone()
        }
        };
        let page = |shape: Shape| {
            let mut d = axes.geo().clone();
            d.spec = Spec::signal();
            let mut chart = crate::model::Diagram {
                id: "c".into(),
                x: d.x,
                y: d.y,
                w: d.w,
                h: d.h,
                rot: None,
                s: Default::default(),
                extra: Default::default(),
            };
            d.spec.write_into(&mut chart.s);
            let mut all = vec![Element::Diagram(chart)];
            all.extend(signals.iter().cloned().map(Element::Shape));
            all.push(Element::Shape(shape));
            crate::signal_region::refit_chart_areas(&mut all, "c");
            all
        };
        let info = |all: &[Element]| match all.last().unwrap() {
            Element::Shape(s) => s.extra["area"].clone(),
            _ => panic!(),
        };
        let mut all = page(area("sg-A", "", 2.0, 3.0));
        let before = info(&all);
        // The energy: the area stays, and the integrand stays with it when the curve changes.
        assert!(set(&mut all, "ar", &axes, Some("{sg-A}^2")));
        assert_eq!(info(&all)[KEY], "{sg-A}^2");
        assert_eq!(info(&all)["up"], "sg-A");
        if let Element::Shape(s) = &mut all[1] {
            let taller = Signal {
                height: 1.5,
                ..Signal::of(s).unwrap()
            };
            taller.apply(s, &axes);
        }
        crate::signal_region::refit_chart_areas(&mut all, "c");
        assert_eq!(info(&all)[KEY], "{sg-A}^2");
        assert!((info(&all)["A"].as_f64().unwrap() - 1.5).abs() < 1e-9);
        // The curve itself again: just the area.
        assert!(set(&mut all, "ar", &axes, Some("{sg-A}")));
        assert!(info(&all).get(KEY).is_none());
        // Another curve, a difference: the filling moves there, between the same limits.
        let mut all = page(area("sg-A", "", 2.0, 3.0));
        assert_eq!(info(&all), before);
        assert!(set(&mut all, "ar", &axes, Some("{sg-B}")));
        let now = info(&all);
        assert_eq!(now["up"], "sg-B");
        assert!((now["A"].as_f64().unwrap() - 1.5).abs() < 1e-9, "{now}");
        assert!(now.get(KEY).is_none());
        // Where the first lies above the second it is that face; else the value is negative and only the row says it.
        assert!(set(&mut all, "ar", &axes, Some("{sg-A} - {sg-B}")));
        assert!(
            (info(&all)["A"].as_f64().unwrap() - 0.5).abs() < 1e-9,
            "{}",
            info(&all)
        );
        assert!(set(&mut all, "ar", &axes, Some("{sg-B} - {sg-A}")));
        assert_eq!(info(&all)[KEY], "{sg-B} - {sg-A}");
        assert_eq!(
            value("{sg-B} - {sg-A}", &axes, &signals, 2.0, 3.0).map(|v| (v * 1e6).round()),
            Some(-5e5)
        );
    }

    #[test]
    fn a_plain_x_is_the_curve_of_the_area() {
        let (_, signals) = chart();
        assert_eq!(
            store("x²", &signals, "t", Some("sg-B")).as_deref(),
            Some("{sg-B}²")
        );
        assert_eq!(
            store("exp(x)", &signals, "t", Some("sg-B")).as_deref(),
            Some("exp({sg-B})")
        );
        assert_eq!(own_curve(&signals[0]), Some("sg-A"));
    }

    #[test]
    fn a_curve_or_a_difference_is_told_from_the_rest() {
        assert_eq!(plain("{a}"), Some(("a".into(), None)));
        assert_eq!(plain("({a} − {b})"), Some(("a".into(), Some("b".into()))));
        for other in ["{a}^2", "-{a}", "{a}+{b}", "{a}-{b}-{c}", "t", "{a}-1"] {
            assert_eq!(plain(other), None, "{other}");
        }
        assert_eq!(bracketed("x₁ + 1"), "(x₁ + 1)");
        assert_eq!(bracketed("x₁·(1 + t)"), "x₁·(1 + t)");
        assert_eq!(bracketed("−x₁"), "−x₁");
        assert_eq!(bracketed("t·x₁^2"), "t·x₁^2");
    }
}
