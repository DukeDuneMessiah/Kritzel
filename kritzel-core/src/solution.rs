//! The way to a result, step by step, as one writes it down in an exercise (user wish 2026-12-22): impulses →
//! `z⁻ⁿ` → extend → zeros, poles and region of convergence; a convolution value by value; a difference equation with
//! its partial fractions; Fourier and Laplace transforms from their integral. Written beside the result chart
//! (`Spec::way`) when the user wants it.
//!
//! Only for exercises one solves by hand: with more than [`MOST`] impulses there are no steps.

use crate::diagram::{Axis, Spec};
use crate::impulses;
use crate::model::Shape;
use crate::signal::{format_value as num, Axes, Form, Signal};
use crate::signal_transform::{TransformResult, TransformedContent};
use crate::transfer::{roots, Transfer};
use serde_json::{json, Value};

type Point = [f64; 2];

/// One line: a German word (translated where it is shown) and a formula, either may be empty. `arg` stands for the `#`
/// in the word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub word: String,
    pub arg: String,
    pub text: String,
}

/// Steps as they are saved in a chart.
pub(crate) fn write(way: &[Step]) -> Value {
    way.iter().map(|s| json!([s.word, s.text, s.arg])).collect()
}

pub(crate) fn read(v: Option<&Value>) -> Vec<Step> {
    let list = v.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(|s| {
        let at = |i: usize| s.get(i).and_then(Value::as_str).map(str::to_owned);
        Some(Step {
            word: at(0)?,
            text: at(1)?,
            arg: at(2).unwrap_or_default(),
        })
    })
    .collect()
}

/// Most impulses of a signal whose steps still fit beside a chart.
pub const MOST: usize = 9;

#[derive(Default)]
struct Way(Vec<Step>);

impl Way {
    fn add(&mut self, word: &str, text: impl Into<String>) {
        self.with(word, "", text);
    }

    fn with(&mut self, word: &str, arg: &str, text: impl Into<String>) {
        self.0.push(Step {
            word: word.into(),
            arg: arg.into(),
            text: text.into(),
        });
    }

    fn done(self) -> Vec<Step> {
        self.0
    }
}

/// `z⁻²`, `z`, `1`.
fn power(var: &str, n: i64) -> String {
    match n {
        0 => "1".into(),
        1 => var.into(),
        _ => format!("{var}{}", raised(n)),
    }
}

fn raised(n: i64) -> String {
    let digit = |c: char| match c {
        '-' => '⁻',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '0' => '⁰',
        c => char::from_u32(0x2070 + c.to_digit(10).unwrap_or(0)).unwrap_or(c),
    };
    n.to_string().chars().map(digit).collect()
}

/// `2 + 3z⁻¹ − z⁻²` from factors and what they stand before; `1` is left out before a name.
fn sum(terms: impl IntoIterator<Item = (f64, String)>) -> String {
    let mut out = String::new();
    for (w, what) in terms {
        if w.abs() < 1e-9 {
            continue;
        }
        out.push_str(match (out.is_empty(), w < 0.0) {
            (true, true) => "−",
            (true, false) => "",
            (false, true) => " − ",
            (false, false) => " + ",
        });
        let weight = num(w.abs());
        let bare = what.is_empty() || what == "1";
        if weight != "1" || bare {
            out.push_str(&weight);
            if !bare {
                out.push_str(&what);
            }
        } else {
            out.push_str(what.trim_start_matches('·'));
        }
    }
    if out.is_empty() {
        out.push('0');
    }
    out
}

/// A polynomial, highest power first; `p` ascending.
fn poly(p: &[f64], var: &str) -> String {
    let terms = p.iter().enumerate().rev();
    sum(terms.map(|(n, c)| (*c, power(var, n as i64))))
}

/// `(2z² + 3z − 1)/z²`.
fn fraction(num: &[f64], den: &[f64], var: &str) -> String {
    let (n, d) = (poly(num, var), poly(den, var));
    let group = |t: String| {
        if t.contains(' ') || t.starts_with('−') {
            format!("({t})")
        } else {
            t
        }
    };
    if d == "1" {
        n
    } else {
        format!("{}/{}", group(n), group(d))
    }
}

/// A factor in a product: `(−2)`.
fn factor(v: f64) -> String {
    if v < 0.0 {
        format!("({})", num(v))
    } else {
        num(v)
    }
}

fn complex([re, im]: Point) -> String {
    if im.abs() < 1e-6 {
        return num(re);
    }
    let j = match num(im.abs()).as_str() {
        "1" => "j".to_owned(),
        v => format!("{v}j"),
    };
    let sign = if im < 0.0 { "−" } else { "+" };
    if re.abs() < 1e-6 {
        return format!("{}{j}", if im < 0.0 { "−" } else { "" });
    }
    format!("{} {sign} {j}", num(re))
}

/// Lists roots: `0 (2-fach); 0,5; −1 ± 2j`.
fn root_list(list: &[Point]) -> String {
    let same = |a: &Point, b: &Point| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3;
    let mut seen: Vec<(Point, usize)> = Vec::new();
    for r in list {
        match seen.iter_mut().find(|(s, _)| same(s, r)) {
            Some((_, n)) => *n += 1,
            None => seen.push((*r, 1)),
        }
    }
    let mut out = Vec::new();
    for ([re, im], n) in &seen {
        let mirrored = seen.iter().any(|(s, _)| same(s, &[*re, -*im]));
        if *im < -1e-6 && mirrored {
            continue;
        }
        let mut text = if im.abs() > 1e-6 && mirrored {
            complex([*re, *im]).replacen(" + ", " ± ", 1)
        } else {
            complex([*re, *im])
        };
        if im.abs() > 1e-6 && mirrored && re.abs() < 1e-6 {
            text = format!("±{text}");
        }
        if *n > 1 {
            text.push_str(&format!(" ({n}×)"));
        }
        out.push(text);
    }
    out.join(";  ")
}

/// How the roots of a polynomial are found by hand: a factor `z` taken out, then the quadratic formula.
fn solve(way: &mut Way, word: &str, p: &[f64], var: &str) {
    let at_zero = p.iter().take_while(|c| c.abs() < 1e-12).count();
    let rest = &p[at_zero..];
    let all = roots(p);
    if all.is_empty() {
        return;
    }
    if at_zero + 1 == p.len() && at_zero > 0 {
        // Only `z²`: nothing to solve.
        let power = match at_zero {
            1 => String::new(),
            n => format!("{} = 0;  ", power(var, n as i64)),
        };
        way.add(word, format!("{power}{var} = {}", root_list(&all)));
        return;
    }
    way.add(word, format!("{} = 0", poly(p, var)));
    if let [c, b, a] = *rest {
        let inner = b * b - 4.0 * a * c;
        let top = match (b.abs() < 1e-12, num(inner.abs())) {
            (true, r) if inner < 0.0 => format!("±√(−{r})"),
            (true, r) => format!("±√({r})"),
            (false, r) if inner < 0.0 => format!("{} ± √(−{r})", num(-b)),
            (false, r) => format!("{} ± √({r})", num(-b)),
        };
        let below = num(2.0 * a);
        let formula = match (below.as_str(), below.starts_with('−')) {
            ("1", _) => top,
            (_, true) => format!("({top})/({below})"),
            _ => format!("({top})/{below}"),
        };
        way.add("", format!("{var}₁,₂ = {formula}"));
    }
    way.add("", format!("{var} = {}", root_list(&all)));
}

/// Whether these impulses stand at whole numbers and are few enough to calculate by hand.
fn by_hand(stems: &[Point]) -> bool {
    (1..=MOST).contains(&stems.len())
        && stems
            .iter()
            .all(|p| p[0].fract().abs() < 1e-9 && p[0].abs() <= 12.0)
}

/// `X` for the signal `x`, `H` for `h`, with its index.
pub fn capital(name: &str) -> String {
    let mut c = name.chars();
    let first = c.next().map(|f| f.to_uppercase().to_string());
    first.unwrap_or_default() + c.as_str()
}

/// `X(z)` of impulses as a ratio of polynomials in `z`.
fn ratio(stems: &[Point]) -> Option<Transfer> {
    let last = stems.iter().map(|p| p[0] as i64).max()?.max(0);
    let first = stems.iter().map(|p| p[0] as i64).min()?;
    let mut above = vec![0.0; (last - first) as usize + 1];
    for [k, w] in stems {
        above[(last - *k as i64) as usize] += w;
    }
    while above.last().is_some_and(|c| c.abs() < 1e-12) {
        above.pop();
    }
    let mut below = vec![0.0; last as usize + 1];
    below[last as usize] = 1.0;
    (!above.is_empty()).then_some(Transfer {
        var: 'z',
        num: above,
        den: below,
    })
}

/// The z-transform of a sequence as a new z-plane with its poles and zeros. `None` when it does not end or has too
/// many values for a polynomial.
pub fn z_plane(shape: &Shape, name: &str) -> Option<TransformResult> {
    let stems = impulses::merged(impulses::of(shape)?);
    let whole = |p: &Point| p[0].fract().abs() < 1e-9 && p[0].abs() <= 12.0;
    if stems.is_empty() || !stems.iter().all(whole) || impulses::rule(shape).is_some() {
        return None;
    }
    let tf = ratio(&stems)?;
    let big = capital(name);
    let text = crate::control::to_text(&tf);
    let mut spec = plane(&tf, Spec::unit_circle(), format!("{big}(z) = {text}"));
    spec.way = z_steps(&stems, name);
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(Vec::new()),
    })
}

/// A plane large enough for the poles and zeros of `tf`.
fn plane(tf: &Transfer, base: Spec, text: String) -> Spec {
    let (poles, zeros) = (tf.poles(), tf.zeros());
    let far = poles.iter().chain(&zeros);
    let far = far.map(|p| p[0].abs().max(p[1].abs()));
    let reach = far.fold(0.0_f64, f64::max) * 1.2;
    let mut spec = Spec {
        poles,
        zeros,
        tf: text,
        ..base
    };
    if reach > spec.x.max {
        // Whole numbers where they fit: `−0,5` and `0,0` would touch in a small plane.
        let step = crate::signal_transform::fine_step(reach).max(1.0);
        let lim = (reach / step).ceil() * step;
        let axis = Axis {
            min: -lim,
            max: lim,
            step,
        };
        (spec.x, spec.y) = (axis, axis);
    }
    spec
}

/// `x[k] = 2δ[k] + 3δ[k−1]` → `X(z)`, extended, with zeros, poles and region of convergence.
pub fn z_steps(stems: &[Point], name: &str) -> Vec<Step> {
    let Some(tf) = ratio(stems).filter(|_| by_hand(stems)) else {
        return Vec::new();
    };
    let big = capital(name);
    let mut way = Way::default();
    way.add("", format!("{name}[k] = {}", impulses::formula(stems, "k")));
    way.add("Verschiebungssatz", "δ[k−n] → z⁻ⁿ");
    let terms = |p: &Point| (p[1], power("z", -(p[0] as i64)));
    way.add("", format!("{big}(z) = {}", sum(stems.iter().map(terms))));
    let last = tf.den.len() - 1;
    if last > 0 && stems.len() > 1 {
        let by = power("z", last as i64);
        let text = format!("{big}(z) = {}", fraction(&tf.num, &tf.den, "z"));
        way.with("Erweitern mit #", &by, text);
    }
    solve(&mut way, "Nullstellen", &tf.num, "z");
    if last > 0 {
        solve(&mut way, "Pole", &tf.den, "z");
    } else {
        way.add("Keine Pole", "");
    }
    let ahead = stems.iter().any(|p| p[0] < 0.0);
    way.add(
        "ROC",
        match (last > 0, ahead) {
            (true, true) => "0 < |z| < ∞",
            (true, false) => "|z| > 0",
            (false, true) => "|z| < ∞",
            (false, false) => "|z| ≥ 0",
        },
    );
    way.done()
}

/// `y[k] = Σ x[i]·h[k−i]` value by value, checked with the z-transform.
pub fn convolution_steps(x: &[Point], h: &[Point], names: [&str; 2]) -> Vec<Step> {
    let (x, h) = (impulses::merged(x.to_vec()), impulses::merged(h.to_vec()));
    if !by_hand(&x) || !by_hand(&h) {
        return Vec::new();
    }
    let [a, b] = names;
    let (ks, products) = products(&x, &h, |i, j| i + j);
    if ks.len() > 12 {
        return Vec::new();
    }
    let mut way = Way::default();
    way.add("", format!("y[k] = Σ_{{i}} {a}[i]·{b}[k−i]"));
    way.with("# spiegeln, um k schieben, Produkte addieren", b, "");
    for (k, list) in ks.iter().zip(&products) {
        value_step(&mut way, &format!("y[{}]", num(*k as f64)), list, false);
    }
    let z = |stems: &[Point]| sum(stems.iter().map(|p| (p[1], power("z", -(p[0] as i64)))));
    let result: Vec<Point> = ks
        .iter()
        .zip(&products)
        .map(|(k, l)| [*k as f64, l.iter().map(|(u, v)| u * v).sum()])
        .collect();
    let group = |t: String| if t.contains(' ') { format!("({t})") } else { t };
    way.add(
        "Probe",
        format!(
            "Y(z) = {}(z)·{}(z) = {}·{}",
            capital(a),
            capital(b),
            group(z(&x)),
            group(z(&h))
        ),
    );
    way.add("", format!("Y(z) = {}", z(&result)));
    way.done()
}

/// Impulses over time: every pair of them gives one, places added and weights multiplied.
pub fn shifting_steps(x: &[Point], h: &[Point], names: [&str; 2], var: &str) -> Vec<Step> {
    if x.is_empty() || h.is_empty() || x.len() * h.len() > MOST {
        return Vec::new();
    }
    let [a, b] = names;
    let one = |p: &Point| impulses::formula(&[*p], var);
    let mut way = Way::default();
    way.add("", format!("y({var}) = {a}({var}) ∗ {b}({var})"));
    let rule = format!("δ({var}−a) ∗ δ({var}−b) = δ({var}−a−b)");
    way.add("Orte addieren, Gewichte multiplizieren", rule);
    let mut all = Vec::new();
    for p in x {
        for q in h {
            let r = [p[0] + q[0], p[1] * q[1]];
            way.add("", format!("{} ∗ {} = {}", one(p), one(q), one(&r)));
            all.push(r);
        }
    }
    let sum = impulses::formula(&all, var);
    way.add("Summe", format!("y({var}) = {sum}"));
    way.done()
}

/// `φ[κ] = Σ x[k]·y[k+κ]` value by value.
pub fn correlation_steps(x: &[Point], y: &[Point], names: [&str; 2]) -> Vec<Step> {
    let (x, y) = (impulses::merged(x.to_vec()), impulses::merged(y.to_vec()));
    if !by_hand(&x) || !by_hand(&y) {
        return Vec::new();
    }
    let auto = names[0] == names[1];
    let (ks, products) = products(&x, &y, |i, j| j - i);
    let shown = ks.iter().filter(|k| !auto || **k >= 0).count();
    if shown > 12 {
        return Vec::new();
    }
    let phi = crate::convolution::correlation_name(names);
    let [a, b] = names;
    let mut way = Way::default();
    way.add("", format!("{phi}[κ] = Σ_{{k}} {a}[k]·{b}[k+κ]"));
    for (k, list) in ks.iter().zip(&products) {
        if auto && *k < 0 {
            continue;
        }
        value_step(
            &mut way,
            &format!("{phi}[{}]", num(*k as f64)),
            list,
            auto && *k == 0,
        );
    }
    if auto {
        way.add("Symmetrie", format!("{phi}[−κ] = {phi}[κ]"));
        let energy: f64 = x.iter().map(|p| p[1] * p[1]).sum();
        way.add("Energie", format!("E = {phi}[0] = {}", num(energy)));
    }
    way.done()
}

/// The factors of every product that falls on one place.
type Products = Vec<Vec<(f64, f64)>>;
/// For every place `at(i, j)` of a sum the products that fall there, without gaps.
fn products(x: &[Point], y: &[Point], at: impl Fn(i64, i64) -> i64) -> (Vec<i64>, Products) {
    let mut all: Vec<(i64, (f64, f64))> = Vec::new();
    for [i, u] in x {
        for [j, v] in y {
            all.push((at(*i as i64, *j as i64), (*u, *v)));
        }
    }
    let (Some(lo), Some(hi)) = (all.iter().map(|p| p.0).min(), all.iter().map(|p| p.0).max())
    else {
        return Default::default();
    };
    let ks: Vec<i64> = (lo..=hi).collect();
    let on = |k: &i64| all.iter().filter(|p| p.0 == *k).map(|p| p.1).collect();
    let products = ks.iter().map(on).collect();
    (ks, products)
}

/// `squares`: equal factors as a square, as in an energy.
fn value_step(way: &mut Way, head: &str, list: &[(f64, f64)], squares: bool) {
    let total: f64 = list.iter().map(|(u, v)| u * v).sum();
    if list.is_empty() {
        way.add("", format!("{head} = 0"));
        return;
    }
    let product = |(u, v): &(f64, f64)| {
        if squares && (u - v).abs() < 1e-12 {
            format!("{}²", factor(*u))
        } else {
            format!("{}·{}", factor(*u), factor(*v))
        }
    };
    let terms: Vec<String> = list.iter().map(product).collect();
    way.add(
        "",
        format!("{head} = {} = {}", terms.join(" + "), num(total)),
    );
}

/// `X(Ω) = Σ x[k]·e^(−jΩk)` with the values at Ω = 0 and π.
pub fn dtft_steps(stems: &[Point], name: &str) -> Vec<Step> {
    let stems = impulses::merged(stems.to_vec());
    if !by_hand(&stems) {
        return Vec::new();
    }
    let big = capital(name);
    let mut way = Way::default();
    way.add("", format!("{big}(Ω) = Σ_{{k}} {name}[k]·e^(−jΩk)"));
    let turn = |k: i64| match k {
        0 => "1".to_owned(),
        1 => "e^(−jΩ)".into(),
        -1 => "e^(jΩ)".into(),
        k if k > 0 => format!("e^(−j{k}Ω)"),
        k => format!("e^(j{}Ω)", -k),
    };
    let terms = stems.iter().map(|p| (p[1], turn(p[0] as i64)));
    way.add("", format!("{big}(Ω) = {}", sum(terms)));
    // Even or odd about its middle: one cosine or sine per pair.
    if let Some(text) = paired(&stems) {
        way.add("Paare zusammenfassen", format!("|{big}(Ω)| = |{text}|"));
    }
    let at = |sign: fn(i64) -> f64| -> (String, f64) {
        let list: Vec<(f64, String)> = stems
            .iter()
            .map(|p| (p[1] * sign(p[0] as i64), String::new()))
            .collect();
        let total = list.iter().map(|t| t.0).sum();
        (sum(list), total)
    };
    let (text, total) = at(|_| 1.0);
    way.add("Ω = 0", format!("{big}(0) = {text} = {}", num(total)));
    let (text, total) = at(|k| if k % 2 == 0 { 1.0 } else { -1.0 });
    way.add("Ω = π", format!("{big}(π) = {text} = {}", num(total)));
    way.done()
}

/// `1 + 2·cos(Ω)` for impulses that mirror about their middle.
fn paired(stems: &[Point]) -> Option<String> {
    if stems.len() < 2 {
        return None;
    }
    let middle = (stems.first()?[0] + stems.last()?[0]) / 2.0;
    let mirror = |p: &Point| {
        let other = stems
            .iter()
            .find(|q| (q[0] + p[0] - 2.0 * middle).abs() < 1e-9);
        other.map_or(0.0, |q| q[1])
    };
    let even = stems.iter().all(|p| (mirror(p) - p[1]).abs() < 1e-9);
    let odd = stems.iter().all(|p| (mirror(p) + p[1]).abs() < 1e-9);
    if !even && !odd {
        return None;
    }
    let mut terms = Vec::new();
    for [k, w] in stems.iter().rev() {
        let d = k - middle;
        if d < -1e-9 {
            break;
        }
        let angle = match num(d).as_str() {
            "1" => "Ω".to_owned(),
            "0,5" | "0.5" => "Ω/2".into(),
            d => format!("{d}Ω"),
        };
        let name = if even { "cos" } else { "sin" };
        terms.push(if d < 1e-9 {
            (*w, String::new())
        } else {
            (2.0 * w, format!("·{name}({angle})"))
        });
    }
    terms.reverse();
    // Written as a magnitude: the sign of the whole does not matter.
    if terms.iter().find(|t| t.0.abs() > 1e-9)?.0 < 0.0 {
        terms.iter_mut().for_each(|t| t.0 = -t.0);
    }
    Some(sum(terms))
}

/// `H(z)` → difference equation → the first values of `h[k]`, and partial fractions where the poles are real and
/// single.
pub fn impulse_response_steps(tf: &Transfer) -> Vec<Step> {
    let (n, d) = (&tf.num, &tf.den);
    let Some(lead) = d.last().copied().filter(|c| c.abs() > 1e-12) else {
        return Vec::new();
    };
    let degree = d.len() - 1;
    if n.len() > d.len() || degree > 4 || degree == 0 {
        return Vec::new();
    }
    // Coefficients of x[k−i] and y[k−i].
    let b: Vec<f64> = (0..=degree)
        .map(|i| n.get(degree - i).copied().unwrap_or(0.0) / lead)
        .collect();
    let a: Vec<f64> = (0..=degree).map(|i| d[degree - i] / lead).collect();
    let mut way = Way::default();
    way.add("", format!("H(z) = {}", fraction(n, d, "z")));
    let delayed = |c: &[f64]| {
        let terms = c.iter().enumerate();
        sum(terms.map(|(i, c)| (*c, power("z", -(i as i64)))))
    };
    let group = |t: String| if t.contains(' ') { format!("({t})") } else { t };
    let (above, below) = (delayed(&b), delayed(&a));
    if below != "1" {
        way.with(
            "Kürzen mit #",
            &power("z", degree as i64),
            format!("H(z) = {}/{}", group(above), group(below)),
        );
    }
    let late = |name: &str, i: usize| match i {
        0 => format!("{name}[k]"),
        i => format!("{name}[k−{i}]"),
    };
    let feedback = a
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, c)| (-c, late("y", i)));
    let input = b.iter().enumerate().map(|(i, c)| (*c, late("x", i)));
    way.add(
        "Differenzengleichung",
        format!("y[k] = {}", sum(feedback.chain(input))),
    );
    // h[k] by hand, one value after the other.
    let mut h: Vec<f64> = Vec::new();
    let mut shown = Vec::new();
    for k in 0..4 {
        let back: f64 = (1..=degree.min(k)).map(|i| -a[i] * h[k - i]).sum();
        h.push(back + b.get(k).copied().unwrap_or(0.0));
        shown.push(format!("h[{k}] = {}", num(h[k])));
    }
    way.add("x[k] = δ[k]", shown.join(";  "));
    partial_fractions(&mut way, tf);
    stability(&mut way, &tf.poles());
    way.done()
}

/// The largest pole against the unit circle.
fn stability(way: &mut Way, poles: &[Point]) {
    let size = |p: &Point| p[0].hypot(p[1]);
    let largest = poles.iter().map(size).fold(0.0, f64::max);
    // A pole that lies twice on the circle.
    let twice = poles.iter().enumerate().any(|(i, p)| {
        let same = |q: &Point| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-3;
        (size(p) - 1.0).abs() < 1e-3 && poles[i + 1..].iter().any(same)
    });
    let radius = num(largest);
    if twice {
        way.add("Instabil", "|z| = 1 (2×)");
    } else if (largest - 1.0).abs() < 1e-6 {
        way.add("Grenzstabil", "|z| = 1");
    } else if largest < 1.0 {
        way.add("Stabil", format!("|z| = {radius} < 1"));
    } else {
        way.add("Instabil", format!("|z| = {radius} > 1"));
    }
}

/// `H(z) = Y(z)/X(z)` of the system that turns `x[k]` into `y[k]`, as a new z-plane: the way back from a convolution.
/// `None` when a sequence does not end.
pub fn system(x: &Shape, y: &Shape, names: [&str; 2]) -> Option<TransformResult> {
    let finite = |s: &Shape| {
        let stems = impulses::merged(impulses::of(s)?);
        let whole = |p: &Point| p[0].fract().abs() < 1e-9 && p[0].abs() <= 12.0;
        let fits = !stems.is_empty() && stems.iter().all(whole);
        (fits && impulses::rule(s).is_none()).then_some(stems)
    };
    let (x, y) = (finite(x)?, finite(y)?);
    let (above, below) = (ratio(&y)?, ratio(&x)?);
    // (Y/zⁿ)/(X/zᵐ): the powers of z meet on one side.
    let (n, m) = (above.den.len() - 1, below.den.len() - 1);
    let up = |p: &[f64], by: usize| [vec![0.0; by], p.to_vec()].concat();
    let common = n.min(m);
    let long = [up(&above.num, m - common), up(&below.num, n - common)];
    let shared = shared_factor(&long[0], &long[1]);
    let [num, den] = [&long[0], &long[1]].map(|p| divide(p, &shared).0);
    let lead = den.last().copied().filter(|c| c.abs() > 1e-12)?;
    let scaled = |p: Vec<f64>| p.iter().map(|c| c / lead).collect::<Vec<f64>>();
    let tf = Transfer {
        var: 'z',
        num: scaled(num),
        den: scaled(den),
    };
    let text = crate::control::to_text(&tf);
    let mut spec = plane(&tf, Spec::unit_circle(), format!("H(z) = {text}"));
    if by_hand(&x) && by_hand(&y) {
        spec.way = system_steps(&x, &y, names, &long, shared.len() > 1, &tf);
    }
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(Vec::new()),
    })
}

fn system_steps(
    x: &[Point],
    y: &[Point],
    [a, b]: [&str; 2],
    long: &[Vec<f64>; 2],
    shortened: bool,
    tf: &Transfer,
) -> Vec<Step> {
    let (big_x, big_y) = (capital(a), capital(b));
    let z = |stems: &[Point]| sum(stems.iter().map(|p| (p[1], power("z", -(p[0] as i64)))));
    let group = |t: String| if t.contains(' ') { format!("({t})") } else { t };
    let mut way = Way::default();
    way.add("Verschiebungssatz", "δ[k−n] → z⁻ⁿ");
    way.add("", format!("{big_x}(z) = {}", z(x)));
    way.add("", format!("{big_y}(z) = {}", z(y)));
    way.add(
        "Faltung wird Produkt",
        format!("{big_y}(z) = H(z)·{big_x}(z)"),
    );
    let ratio = format!("{}/{}", group(z(y)), group(z(x)));
    way.add("", format!("H(z) = {big_y}(z)/{big_x}(z) = {ratio}"));
    let extended = fraction(&long[0], &long[1], "z");
    let short = fraction(&tf.num, &tf.den, "z");
    if extended != ratio && extended != short {
        way.add("Erweitern", format!("H(z) = {extended}"));
    }
    if short != ratio {
        way.add(
            if shortened { "Kürzen" } else { "Erweitern" },
            format!("H(z) = {short}"),
        );
    }
    solve(&mut way, "Nullstellen", &tf.num, "z");
    let last = tf.den.len() - 1;
    if last == 0 {
        way.add("Keine Pole", "");
    } else {
        solve(&mut way, "Pole", &tf.den, "z");
    }
    // Only powers of z below: the system answers with a sequence that ends.
    let ends = tf.den[..last].iter().all(|c| c.abs() < 1e-9);
    if ends {
        let h: Vec<Point> = tf
            .num
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| c.abs() > 1e-9)
            .map(|(n, c)| [last as f64 - n as f64, *c])
            .collect();
        way.add(
            "Rücktransformation",
            format!("h[k] = {}", impulses::formula(&h, "k")),
        );
    } else {
        stability(&mut way, &tf.poles());
    }
    way.done()
}

const REGRESSION: &str = "Ausgleichsgerade durch # Punkte";

/// The line of best fit from the means and the sums about them. `line`: its formula as the chart writes it.
pub fn regression_steps(n: usize, fit: &crate::statistics::Fit, line: &str) -> Vec<Step> {
    let [xx, xy, yy] = fit.sums.map(num);
    let [x, y] = fit.mean.map(num);
    let mut way = Way::default();
    way.with(REGRESSION, &n.to_string(), "");
    way.add("Mittelwerte", format!("x_{{m}} = {x};  y_{{m}} = {y}"));
    let xi = "(x_{i} − x_{m})";
    let yi = "(y_{i} − y_{m})";
    way.add("", format!("S_{{xx}} = Σ_{{i}} {xi}² = {xx}"));
    way.add("", format!("S_{{xy}} = Σ_{{i}} {xi}·{yi} = {xy}"));
    way.add("", format!("S_{{yy}} = Σ_{{i}} {yi}² = {yy}"));
    let (m, b) = (num(fit.slope), num(fit.offset));
    way.add("Steigung", format!("m = S_{{xy}}/S_{{xx}} = {m}"));
    way.add("Achsenabschnitt", format!("b = y_{{m}} − m·x_{{m}} = {b}"));
    let r = num(fit.r);
    way.add(
        "Korrelation",
        format!("r = S_{{xy}}/√(S_{{xx}}·S_{{yy}}) = {r}"),
    );
    way.add("", format!("y = {line}"));
    way.done()
}

/// Steps about a curve that is gone or was changed since.
pub(crate) fn outdated(spec: &Spec, signals: &[Shape]) -> bool {
    let first = spec.way.first().is_some_and(|s| s.word == REGRESSION);
    first
        && spec.way.last().is_some_and(|s| {
            let line = s.text.strip_prefix("y = ");
            !signals
                .iter()
                .any(|s| crate::signal::formula_of(s, "x").as_deref() == line)
        })
}

/// Polynomial division (ascending coefficients): quotient and remainder.
fn divide(p: &[f64], by: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut rest = p.to_vec();
    let lead = by.last().copied().unwrap_or(1.0);
    if rest.len() < by.len() || lead.abs() < 1e-12 {
        return (vec![0.0], rest);
    }
    let mut out = vec![0.0; rest.len() - by.len() + 1];
    for i in (0..out.len()).rev() {
        let q = rest[i + by.len() - 1] / lead;
        out[i] = q;
        for (j, c) in by.iter().enumerate() {
            rest[i + j] -= q * c;
        }
    }
    rest.truncate(by.len().max(2) - 1);
    (out, rest)
}

/// The greatest common divisor of two polynomials, leading coefficient 1.
fn shared_factor(a: &[f64], b: &[f64]) -> Vec<f64> {
    let size = |p: &[f64]| p.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
    let clean = |mut p: Vec<f64>| {
        while p.len() > 1 && p.last().is_some_and(|c| c.abs() < 1e-7) {
            p.pop();
        }
        let lead = p.last().copied().unwrap_or(1.0);
        if lead.abs() > 1e-12 {
            p.iter_mut().for_each(|c| *c /= lead);
        }
        p
    };
    let (mut a, mut b) = (clean(a.to_vec()), clean(b.to_vec()));
    if a.len() < b.len() {
        std::mem::swap(&mut a, &mut b);
    }
    for _ in 0..40 {
        if b.len() <= 1 {
            return vec![1.0];
        }
        let rest = divide(&a, &b).1;
        if size(&rest) < 1e-7 * size(&a).max(1.0) {
            return b;
        }
        a = std::mem::replace(&mut b, clean(rest));
    }
    vec![1.0]
}

/// `H(z)/z = A/z + B/(z − ½)` → `h[k] = Aδ[k] + B·(½)ᵏ·ε[k]`.
fn partial_fractions(way: &mut Way, tf: &Transfer) {
    let poles = tf.poles();
    let mut all: Vec<f64> = poles.iter().map(|p| p[0]).collect();
    if poles.iter().any(|p| p[1].abs() > 1e-6) || tf.num.len() > tf.den.len() {
        return;
    }
    // H(z)/z has one more pole at 0, unless a zero of H cancels it.
    let mut above = tf.num.clone();
    if above[0].abs() < 1e-12 && above.len() > 1 {
        above.remove(0);
    } else {
        all.push(0.0);
    }
    all.sort_by(f64::total_cmp);
    let apart = all.windows(2).all(|w| w[1] - w[0] > 1e-4);
    if !apart || all.len() > 3 || all.iter().filter(|p| p.abs() > 1e-9).count() == 0 {
        return;
    }
    all.sort_by_key(|p| p.abs() > 1e-9);
    let lead = tf.den.last().copied().unwrap_or(1.0);
    let value = |x: f64| above.iter().rev().fold(0.0, |s, c| s * x + c);
    let letters = ["A", "B", "C"];
    let under = |p: f64| match p {
        p if p.abs() < 1e-9 => "z".to_owned(),
        p if p < 0.0 => format!("(z + {})", num(-p)),
        p => format!("(z − {})", num(p)),
    };
    let parts: Vec<String> = all
        .iter()
        .zip(letters)
        .map(|(p, l)| format!("{l}/{}", under(*p)))
        .collect();
    way.add("Partialbrüche", format!("H(z)/z = {}", parts.join(" + ")));
    let residues: Vec<f64> = all
        .iter()
        .map(|p| {
            let others = all.iter().filter(|q| (*q - p).abs() > 1e-9);
            value(*p) / lead / others.map(|q| p - q).product::<f64>()
        })
        .collect();
    let list: Vec<String> = residues
        .iter()
        .zip(letters)
        .map(|(r, l)| format!("{l} = {}", num(*r)))
        .collect();
    way.add("", list.join(";  "));
    let terms = all.iter().zip(&residues).map(|(p, r)| {
        if p.abs() < 1e-9 {
            (*r, "δ[k]".to_owned())
        } else if (p - 1.0).abs() < 1e-9 {
            (*r, "ε[k]".to_owned())
        } else {
            (*r, format!("·{}^k·ε[k]", factor(*p)))
        }
    });
    way.add("Rücktransformation", format!("h[k] = {}", sum(terms)));
}

/// The Fourier transform of one signal from its integral, where one does it by hand.
pub fn fourier_steps(shape: &Shape, name: &str) -> Vec<Step> {
    let Some(sig) = Signal::of(shape) else {
        return Vec::new();
    };
    let big = capital(name);
    let mut way = Way::default();
    let (h, w, t0) = (sig.height, sig.width, sig.t0);
    let whole = sig.from.is_none() && sig.to.is_none();
    let integral =
        |a: &str, b: &str, body: &str| format!("{big}(f) = ∫_{{{a}}}^{{{b}}} {body}·e^(−j2πft) dt");
    if let Some(stems) = impulses::of(shape) {
        if stems.is_empty() || stems.len() > MOST {
            return Vec::new();
        }
        way.add(
            "",
            format!("{name}(t) = {}", impulses::formula(&stems, "t")),
        );
        way.add("Verschiebungssatz", "δ(t−t₀) → e^(−j2πft₀)");
        let turn = |t: f64| match num(2.0 * t.abs()).as_str() {
            "0" => "1".to_owned(),
            a => {
                let a = if a == "1" { "" } else { a };
                format!("e^({}j{a}πf)", if t > 0.0 { "−" } else { "" })
            }
        };
        way.add(
            "",
            format!(
                "{big}(f) = {}",
                sum(stems.iter().map(|p| (p[1], turn(p[0]))))
            ),
        );
        let total: f64 = stems.iter().map(|p| p[1]).sum();
        way.add("f = 0", format!("{big}(0) = {}", num(total)));
        return way.done();
    }
    match sig.form {
        Form::Sine if whole && sig.period.is_some() => {
            let period = sig.period.unwrap_or(1.0);
            let f0 = 1.0 / period;
            // A sine that starts a quarter period early is a cosine.
            let phase = (-t0 / period).rem_euclid(1.0);
            let cosine = (phase - 0.25).abs() < 1e-6;
            if !cosine && phase > 1e-6 && phase < 1.0 - 1e-6 {
                way.add("Verschoben um t₀", format!("t₀ = {}", num(t0)));
            }
            way.add("", format!("f₀ = 1/T = 1/{} = {}", num(period), num(f0)));
            let (word, pair) = if cosine {
                ("cos", "cos(2πf₀t) = (e^(j2πf₀t) + e^(−j2πf₀t))/2")
            } else {
                ("sin", "sin(2πf₀t) = (e^(j2πf₀t) − e^(−j2πf₀t))/(2j)")
            };
            way.add(
                "",
                format!("{name}(t) = {}", sum([(h, format!("·{word}(2πf₀t)"))])),
            );
            way.add("Euler", pair);
            let half = if cosine { "/2" } else { "/(2j)" };
            let sign = if cosine { "+" } else { "−" };
            way.add(
                "",
                format!("{big}(f) = {}{half}·[δ(f−f₀) {sign} δ(f+f₀)]", num(h)),
            );
            way.add(
                "Betrag",
                format!("|{big}(±f₀)| = {}/2 = {}", num(h.abs()), num(h.abs() / 2.0)),
            );
            if sig.base.abs() > 1e-9 {
                way.add("Gleichanteil", format!("{big}(0) = {}", num(sig.base)));
            }
        }
        Form::Rect | Form::Triangle if sig.period.is_none() && sig.base.abs() < 1e-9 => {
            let (a, b) = (num(t0), num(t0 + w));
            let area = if sig.form == Form::Rect {
                h * w
            } else {
                h * w / 2.0
            };
            let middle = t0 + w / 2.0;
            let turn = match num(2.0 * middle.abs()).as_str() {
                "0" => String::new(),
                m => {
                    let m = if m == "1" { "" } else { m };
                    format!("·e^({}j{m}πf)", if middle > 0.0 { "−" } else { "" })
                }
            };
            let width = |v: f64| match num(v).as_str() {
                "1" => "πf".to_owned(),
                v => format!("{v}πf"),
            };
            let zero = if sig.form == Form::Rect {
                way.add("", integral(&a, &b, &num(h)));
                way.add(
                    "",
                    format!(
                        "= {}/(j2πf)·[e^(−j2πf·{}) − e^(−j2πf·{})]",
                        num(h),
                        factor(t0),
                        factor(t0 + w)
                    ),
                );
                way.add(
                    "",
                    format!("{big}(f) = {}·si({}){turn}", num(area), width(w)),
                );
                1.0 / w
            } else {
                let half = w / 2.0;
                let height = (h / half).abs().sqrt();
                way.add("Dreieck", "tri = rect ∗ rect");
                way.add(
                    "Rechteck",
                    format!("T = {};  A = {}", num(half), num(height)),
                );
                way.add(
                    "Faltung wird Produkt",
                    format!("{big}(f) = {}·si²({}){turn}", num(area), width(half)),
                );
                1.0 / half
            };
            way.add("Fläche", format!("{big}(0) = {}", num(area)));
            way.add(
                "Nullstellen",
                format!("f = n·{},  n = ±1, ±2, …", num(zero)),
            );
        }
        Form::Exp if sig.period.is_none() && sig.base.abs() < 1e-9 && t0.abs() < 1e-9 => {
            let a = 1.0 / w.max(1e-9);
            way.add(
                "",
                integral("0", "∞", &format!("{}^(−{}t)", exp_head(h), bare(a))),
            );
            way.add(
                "",
                format!(
                    "= [{}/(−({} + j2πf))·e^(−({} + j2πf)t)]_{{0}}^{{∞}}",
                    num(h),
                    num(a),
                    num(a)
                ),
            );
            way.add("", format!("{big}(f) = {}/({} + j2πf)", num(h), num(a)));
            way.add(
                "Betrag",
                format!("|{big}(f)| = {}/√({} + (2πf)²)", num(h.abs()), num(a * a)),
            );
        }
        _ => {}
    }
    way.done()
}

/// `e`, `2·e`: before the exponent.
fn exp_head(h: f64) -> String {
    match num(h).as_str() {
        "1" => "e".into(),
        "−1" => "−e".into(),
        h => format!("{h}·e"),
    }
}

/// A factor before a letter; 1 is not written.
fn bare(v: f64) -> String {
    match num(v).as_str() {
        "1" => String::new(),
        v => v.into(),
    }
}

/// `X(s)` of a signal that starts at t = 0, when it is a ratio of polynomials.
fn laplace(sig: &Signal) -> Option<Transfer> {
    if sig.base.abs() > 1e-9 || sig.to.is_some() {
        return None;
    }
    let make = |num: Vec<f64>, den: Vec<f64>| Some(Transfer { var: 's', num, den });
    let (h, w) = (sig.height, sig.width.max(1e-9));
    let at_zero = sig.t0.abs() < 1e-9;
    match sig.form {
        Form::Step if at_zero && sig.period.is_none() => make(vec![h], vec![0.0, 1.0]),
        Form::Ramp if at_zero && sig.period.is_none() => make(vec![h / w], vec![0.0, 0.0, 1.0]),
        Form::Exp if at_zero && sig.period.is_none() => make(vec![h], vec![1.0 / w, 1.0]),
        // Switched on at t = 0.
        Form::Sine if sig.from.is_some_and(|f| f.abs() < 1e-9) => {
            let omega = std::f64::consts::TAU / sig.period?;
            let phase = -omega * sig.t0;
            let (sin, cos) = phase.sin_cos();
            let tidy = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
            let above = vec![tidy(h * omega * cos), tidy(h * sin)];
            make(trim(above), vec![omega * omega, 0.0, 1.0])
        }
        _ => None,
    }
}

fn trim(mut p: Vec<f64>) -> Vec<f64> {
    while p.len() > 1 && p.last() == Some(&0.0) {
        p.pop();
    }
    p
}

/// Whether a signal has a Laplace transform with poles and zeros to draw.
pub fn has_laplace(shape: &Shape) -> bool {
    Signal::of(shape).is_some_and(|s| laplace(&s).is_some())
}

/// The Laplace transform of a signal as a new s-plane with its poles and zeros.
pub fn s_plane(shape: &Shape, name: &str) -> Option<TransformResult> {
    let sig = Signal::of(shape)?;
    let tf = laplace(&sig)?;
    let big = capital(name);
    let text = format!("{big}(s) = {}", crate::control::to_text(&tf));
    let mut spec = plane(&tf, Spec::gauss_plane(), text);
    spec.way = laplace_steps(&sig, &tf, name);
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(Vec::new()),
    })
}

fn laplace_steps(sig: &Signal, tf: &Transfer, name: &str) -> Vec<Step> {
    let big = capital(name);
    let (h, w) = (sig.height, sig.width.max(1e-9));
    let mut way = Way::default();
    way.add("", format!("{big}(s) = ∫_{{0}}^{{∞}} {name}(t)·e^(−st) dt"));
    let result = |h: f64, below: &str| format!("{big}(s) = {}/{below}", num(h));
    let (mut edge, a) = (0.0, 1.0 / w);
    match sig.form {
        Form::Step => {
            way.add("", format!("= [−{}/s·e^(−st)]_{{0}}^{{∞}}", num(h)));
            way.add("", result(h, "s"));
        }
        Form::Ramp => {
            let m = h / w;
            way.add("", format!("{name}(t) = {}t·ε(t)", bare(m)));
            way.add(
                "Partielle Integration",
                format!("= {}/s·∫_{{0}}^{{∞}} e^(−st) dt", num(m)),
            );
            way.add("", result(m, "s²"));
        }
        Form::Exp => {
            edge = -a;
            way.add(
                "",
                format!("= ∫_{{0}}^{{∞}} {}^(−(s + {})t) dt", exp_head(h), num(a)),
            );
            way.add(
                "",
                format!(
                    "= [−{}/(s + {})·e^(−(s + {})t)]_{{0}}^{{∞}}",
                    num(h),
                    num(a),
                    num(a)
                ),
            );
            way.add("", result(h, &format!("(s + {})", num(a))));
        }
        _ => {
            let omega = std::f64::consts::TAU / sig.period.unwrap_or(1.0);
            way.add("", format!("ω = 2π/T = {}", num(omega)));
            if tf.num.len() == 1 {
                way.add("Euler", "sin(ωt) = (e^(jωt) − e^(−jωt))/(2j)");
                way.add("", format!("= {}/(2j)·[1/(s − jω) − 1/(s + jω)]", num(h)));
            }
            way.add(
                "",
                format!("{big}(s) = {}", fraction(&tf.num, &tf.den, "s")),
            );
        }
    }
    way.add("Konvergiert für", format!("Re(s) > {}", num(edge)));
    way.add("Pole", format!("s = {}", root_list(&tf.poles())));
    if !tf.zeros().is_empty() {
        way.add("Nullstellen", format!("s = {}", root_list(&tf.zeros())));
    }
    way.done()
}

/// The impulses of `shape` for steps by hand, if it is a sequence drawn or typed by the user or computed.
pub fn stems(shape: &Shape, axes: &Axes) -> Option<Vec<Point>> {
    let sig = Signal::of(shape)?;
    let sequence = impulses::on_whole_numbers(axes)
        || sig.form == Form::Discrete && !impulses::over_time(shape);
    sequence.then(|| impulses::of(shape)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(way: &[Step]) -> Vec<String> {
        let word = |s: &Step| s.word.replace('#', &s.arg);
        way.iter()
            .map(|s| format!("{}|{}", word(s), s.text))
            .collect()
    }

    fn curve(form: Form, t0: f64, width: f64, set: impl FnOnce(&mut Signal)) -> Shape {
        let mut settings = serde_json::Map::new();
        Spec::signal().write_into(&mut settings);
        let axes = Axes::of(&crate::model::Diagram {
            id: "d".into(),
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
            rot: None,
            s: settings,
            extra: Default::default(),
        });
        let mut signal = Signal::new(form, t0, width);
        signal.height = 2.0;
        set(&mut signal);
        signal.shape(&axes.unwrap(), "a".into(), "BALLPOINT", 0, 2.0)
    }

    #[test]
    fn impulses_go_to_the_z_plane_the_way_one_writes_it_down() {
        let steps = z_steps(&[[0.0, 2.0], [1.0, 3.0], [2.0, -1.0]], "x");
        assert_eq!(
            text(&steps),
            [
                "|x[k] = 2δ[k] + 3δ[k−1] − δ[k−2]",
                "Verschiebungssatz|δ[k−n] → z⁻ⁿ",
                "|X(z) = 2 + 3z⁻¹ − z⁻²",
                "Erweitern mit z²|X(z) = (2z² + 3z − 1)/z²",
                "Nullstellen|2z² + 3z − 1 = 0",
                "|z₁,₂ = (−3 ± √(17))/4",
                "|z = −1,781;  0,281",
                "Pole|z² = 0;  z = 0 (2×)",
                "ROC||z| > 0",
            ]
        );
        // A pair of complex zeros, and one value before zero.
        let steps = text(&z_steps(&[[-1.0, 1.0], [0.0, 2.0], [1.0, 2.0]], "h"));
        assert_eq!(steps[2], "|H(z) = z + 2 + 2z⁻¹");
        assert!(steps.contains(&"|z = −1 ± j".to_owned()), "{steps:?}");
        assert_eq!(steps.last().unwrap(), "ROC|0 < |z| < ∞");
        // Nobody writes that by hand.
        let long: Vec<Point> = (0..40).map(|k| [f64::from(k), 1.0]).collect();
        assert!(z_steps(&long, "x").is_empty());
    }

    #[test]
    fn sums_are_written_value_by_value() {
        let (x, h) = (
            [[0.0, 1.0], [1.0, 2.0]],
            [[0.0, 1.0], [1.0, -1.0], [2.0, 3.0]],
        );
        let steps = text(&convolution_steps(&x, &h, ["x", "h"]));
        assert_eq!(steps[1], "h spiegeln, um k schieben, Produkte addieren|");
        assert_eq!(steps[3], "|y[1] = 1·(−1) + 2·1 = 1");
        assert_eq!(steps.last().unwrap(), "|Y(z) = 1 + z⁻¹ + z⁻² + 6z⁻³");
        let steps = text(&correlation_steps(&x, &x, ["x", "x"]));
        assert_eq!(steps[1], "|φ[0] = 1² + 2² = 5");
        assert_eq!(steps.last().unwrap(), "Energie|E = φ[0] = 5");
        let steps = text(&dtft_steps(&[[0.0, 1.0], [1.0, -1.0]], "x"));
        assert_eq!(steps[1], "|X(Ω) = 1 − e^(−jΩ)");
        assert_eq!(steps[2], "Paare zusammenfassen||X(Ω)| = |2·sin(Ω/2)|");
    }

    #[test]
    fn a_system_becomes_a_recursion_and_partial_fractions() {
        let of = |t: &str| text(&impulse_response_steps(&Transfer::parse(t, 'z').unwrap()));
        let steps = of("(z+1)/(z-0.5)");
        for line in [
            "Kürzen mit z|H(z) = (1 + z⁻¹)/(1 − 0,5z⁻¹)",
            "Differenzengleichung|y[k] = 0,5y[k−1] + x[k] + x[k−1]",
            "x[k] = δ[k]|h[0] = 1;  h[1] = 1,5;  h[2] = 0,75;  h[3] = 0,375",
            "|A = −2;  B = 3",
            "Rücktransformation|h[k] = −2δ[k] + 3·0,5^k·ε[k]",
            "Stabil||z| = 0,5 < 1",
        ] {
            assert!(steps.contains(&line.to_owned()), "{line}: {steps:?}");
        }
        let steps = of("z^2/(z^2-1.5z+0.5)");
        let line = "Rücktransformation|h[k] = −0,5^k·ε[k] + 2ε[k]";
        assert!(steps.contains(&line.to_owned()), "{steps:?}");
        assert_eq!(steps.last().unwrap(), "Grenzstabil||z| = 1");
        // Twice the same pole on the circle grows without end.
        assert_eq!(of("1/(z^2-2z+1)").last().unwrap(), "Instabil||z| = 1 (2×)");
    }

    #[test]
    fn a_system_is_found_from_its_input_and_output() {
        let axes = Axes::of(&crate::model::Diagram {
            id: "g".into(),
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 200.0,
            rot: None,
            s: {
                let mut s = serde_json::Map::new();
                crate::signal_domain::Kind::Sequence
                    .spec()
                    .write_into(&mut s);
                s
            },
            extra: Default::default(),
        })
        .unwrap();
        let stems = |list: &[f64]| {
            let list: Vec<Point> = (0..)
                .map(f64::from)
                .zip(list)
                .map(|(k, v)| [k, *v])
                .collect();
            let mut s = Signal::new(Form::Discrete, 0.0, 1.0).shape(&axes, "a".into(), "P", 0, 2.0);
            Signal::set_discrete(&mut s, &axes, &list, None);
            s
        };
        // y = x ∗ h with h = 1, 2, −1.
        let found = system(
            &stems(&[1.0, -1.0]),
            &stems(&[1.0, 1.0, -3.0, 1.0]),
            ["x", "y"],
        );
        let spec = found.unwrap().spec;
        assert_eq!(spec.poles.len(), 2);
        assert_eq!(
            text(&spec.way),
            [
                "Verschiebungssatz|δ[k−n] → z⁻ⁿ",
                "|X(z) = 1 − z⁻¹",
                "|Y(z) = 1 + z⁻¹ − 3z⁻² + z⁻³",
                "Faltung wird Produkt|Y(z) = H(z)·X(z)",
                "|H(z) = Y(z)/X(z) = (1 + z⁻¹ − 3z⁻² + z⁻³)/(1 − z⁻¹)",
                "Erweitern|H(z) = (z³ + z² − 3z + 1)/(z³ − z²)",
                "Kürzen|H(z) = (z² + 2z − 1)/z²",
                "Nullstellen|z² + 2z − 1 = 0",
                "|z₁,₂ = (−2 ± √(8))/2",
                "|z = −2,414;  0,414",
                "Pole|z² = 0;  z = 0 (2×)",
                "Rücktransformation|h[k] = δ[k] + 2δ[k−1] − δ[k−2]",
            ]
        );
        // An answer that never ends: a pole inside the circle.
        let found = system(&stems(&[2.0, -1.0]), &stems(&[1.0]), ["x", "y"]).unwrap();
        assert_eq!(found.spec.tf, "H(z) = 0.5z/(z - 0.5)");
        assert_eq!(
            text(&found.spec.way).last().unwrap(),
            "Stabil||z| = 0,5 < 1"
        );
    }

    #[test]
    fn integrals_of_pulses_and_signals_from_zero_on() {
        let steps = text(&fourier_steps(&curve(Form::Rect, 0.0, 2.0, |_| {}), "x"));
        assert_eq!(steps[0], "|X(f) = ∫_{0}^{2} 2·e^(−j2πft) dt");
        assert_eq!(steps[2], "|X(f) = 4·si(2πf)·e^(−j2πf)");
        let steps = text(&fourier_steps(
            &curve(Form::Triangle, -1.0, 2.0, |_| {}),
            "x",
        ));
        assert_eq!(steps[2], "Faltung wird Produkt|X(f) = 2·si²(πf)");
        let cosine = curve(Form::Sine, -0.5, 2.0, |s| s.period = Some(2.0));
        let steps = text(&fourier_steps(&cosine, "x"));
        assert_eq!(steps[1], "|x(t) = 2·cos(2πf₀t)");

        let plane = s_plane(&curve(Form::Exp, 0.0, 2.0, |_| {}), "x")
            .unwrap()
            .spec;
        assert_eq!(plane.poles, [[-0.5, 0.0]]);
        let steps = text(&plane.way);
        assert_eq!(steps[3], "|X(s) = 2/(s + 0,5)");
        assert_eq!(steps[4], "Konvergiert für|Re(s) > −0,5");
        let sine = curve(Form::Sine, 0.0, 2.0, |s| {
            (s.period, s.from) = (Some(2.0), Some(0.0));
        });
        let plane = s_plane(&sine, "x").unwrap().spec;
        assert!((plane.poles[0][1].abs() - std::f64::consts::PI).abs() < 1e-6);
        // Runs since ever: no Laplace transform with poles.
        assert!(s_plane(&curve(Form::Sine, 0.0, 2.0, |s| s.period = Some(2.0)), "x").is_none());
    }

    #[test]
    fn steps_are_saved_with_the_chart() {
        let way = z_steps(&[[0.0, 1.0], [1.0, 2.0]], "x");
        assert_eq!(read(Some(&write(&way))), way);
    }
}
