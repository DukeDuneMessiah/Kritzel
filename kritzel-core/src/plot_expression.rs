//! Bounded plot expressions in one or two variables. Parse on edit or axis change only.
//! A fixed stack avoids allocating anything per sample. No script or external functions.
use std::f64::consts::{E, PI};

type BinaryOp = fn(f64, f64) -> f64;

#[derive(Clone, Copy)]
enum Op {
    Num(f64),
    X,
    Y,
    /// The value of another curve at the same place ([`Expression::parse_over`]).
    Named(usize),
    Unary(fn(f64) -> f64),
    Binary(BinaryOp),
}

pub struct Expression(Vec<Op>);

/// An expression as one writes it and as the keypad types it: `1.5*sin(pi*t)` becomes `1,5·sin(π·t)`. It reads as
/// the same function.
pub fn as_written(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let letter = |i: usize| chars.get(i).is_some_and(|c| c.is_alphabetic());
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let alone = (i == 0 || !letter(i - 1)) && !letter(i + 2);
        match chars[i] {
            'p' if chars.get(i + 1) == Some(&'i') && alone => {
                out.push('π');
                i += 1;
            }
            '*' => out.push('·'),
            c => out.push(c),
        }
        i += 1;
    }
    crate::locale::decimal(&out)
}

/// A formula beside a chart: the step is `ε(t)`, the exponential `e^(…)`, as one writes them.
pub fn handwritten(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let begins = !out.ends_with(char::is_alphabetic) || out.ends_with(['t', 'x']);
        let found = [("exp(", "e^("), ("step(", "ε("), ("u(", "ε(")]
            .into_iter()
            .find(|(name, _)| begins && rest.starts_with(name));
        if let Some((name, sign)) = found {
            out.push_str(sign);
            rest = &rest[name.len()..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

impl Expression {
    pub fn parse(input: &str) -> Option<Self> {
        Self::parse_impl(input, false, None)
    }

    pub fn parse_xy(input: &str) -> Option<Self> {
        Self::parse_impl(input, true, None)
    }

    /// An expression over `var` alone in which `{2}` stands for the curve number 2.
    pub fn parse_over(input: &str, var: &str) -> Option<Self> {
        if input.contains('=') {
            return None;
        }
        Self::parse_impl(input, false, Some(if var == "ωt" { "x" } else { var }))
    }

    /// The numbers of the curves it needs.
    pub fn names(&self) -> Vec<usize> {
        (self.0.iter())
            .filter_map(|op| match op {
                Op::Named(i) => Some(*i),
                _ => None,
            })
            .collect()
    }

    /// The value at `x`, where the curve number `i` has the value `curve(i)`.
    pub fn value_over(&self, x: f64, curve: &dyn Fn(usize) -> f64) -> f64 {
        self.run(x, 0., curve)
    }

    fn parse_impl(input: &str, xy: bool, over: Option<&str>) -> Option<Self> {
        if input.len() > 256 {
            return None;
        }
        let text = input
            .to_ascii_lowercase()
            .replace(['·', '×'], "*")
            .replace('π', "(pi)")
            .replace("ε", "u")
            .replace("σ(", "u(")
            .replace("ωt", "x")
            .replace("ω*t", "x")
            .replace(['ω', 'Ω'], "x")
            .replace('−', "-")
            .replace('²', "^2");
        let body = if let Some((lhs, rhs)) = text.split_once('=') {
            // Accept the exact labels produced by the editor, including a pasted
            // x₁(t) or f₂(x). Keep rejecting assignments to unrelated variables.
            let name: String = lhs.chars().filter(|c| !c.is_whitespace()).collect();
            let numbered = ["x", "f"].iter().any(|base| {
                let Some(tail) = name.strip_prefix(base) else {
                    return false;
                };
                let Some(digits) = tail
                    .strip_suffix("(t)")
                    .or_else(|| tail.strip_suffix("(x)"))
                else {
                    return false;
                };
                !digits.is_empty()
                    && digits
                        .chars()
                        .all(|c| c.is_ascii_digit() || ('₀'..='₉').contains(&c))
            });
            let valid = if xy {
                matches!(name.as_str(), "z" | "f(x,y)" | "z(x,y)")
            } else {
                numbered
                    || matches!(
                        name.as_str(),
                        "" | "f"
                            | "y"
                            | "f(x)"
                            | "f(t)"
                            | "x(t)"
                            | "y(t)"
                            | "p(t)"
                            | "j(t)"
                            | "u(t)"
                            | "h(t)"
                            | "x(f)"
                            | "h(f)"
                            | "|x(f)|"
                            | "|h(f)|"
                            | "|x(x)|"
                            | "|h(x)|"
                            | "x[k]"
                            | "h[k]"
                    )
            };
            if !valid {
                return None;
            }
            rhs
        } else {
            &text
        };
        let body = body.replace(',', ".");
        let mut parser = Parser {
            xy,
            over,
            rest: &body,
            ops: Vec::new(),
        };
        parser.expr(0, 0)?;
        (parser.rest.trim().is_empty() && parser.ops.len() <= 64).then_some(Self(parser.ops))
    }

    /// Structural check: sampling at a few equal points would misclassify periodic functions.
    pub fn constant(&self) -> Option<f64> {
        if (self.0.iter()).any(|op| matches!(op, Op::X | Op::Y | Op::Named(_))) {
            return None;
        }
        let v = self.value(0.);
        v.is_finite().then_some(v)
    }

    pub fn value(&self, x: f64) -> f64 {
        self.at(x, 0.)
    }

    pub fn at(&self, x: f64, y: f64) -> f64 {
        self.run(x, y, &|_| f64::NAN)
    }

    #[inline]
    fn run(&self, x: f64, y: f64, curve: &dyn Fn(usize) -> f64) -> f64 {
        let mut stack = [0.; 64];
        let mut n = 0;
        for &op in &self.0 {
            match op {
                Op::Num(v) => {
                    stack[n] = v;
                    n += 1;
                }
                Op::X | Op::Y => {
                    stack[n] = if matches!(op, Op::X) { x } else { y };
                    n += 1;
                }
                Op::Named(i) => {
                    stack[n] = curve(i);
                    n += 1;
                }
                Op::Unary(f) => stack[n - 1] = f(stack[n - 1]),
                Op::Binary(f) => {
                    n -= 1;
                    stack[n - 1] = f(stack[n - 1], stack[n]);
                }
            }
            if !stack[n - 1].is_finite() {
                return f64::NAN;
            }
        }
        stack[0]
    }
}

struct Parser<'a> {
    xy: bool,
    /// The only variable, where curves may stand in the expression.
    over: Option<&'a str>,
    rest: &'a str,
    ops: Vec<Op>,
}

impl Parser<'_> {
    fn next(&mut self) -> Option<u8> {
        self.rest = self.rest.trim_start();
        self.rest.as_bytes().first().copied()
    }

    fn expr(&mut self, min: u8, depth: u8) -> Option<()> {
        if depth > 24 {
            return None;
        }
        let first = self.next()?;
        match first {
            b'+' | b'-' => {
                self.rest = &self.rest[1..];
                self.expr(5, depth + 1)?;
                if first == b'-' {
                    self.ops.push(Op::Unary(|v| -v));
                }
            }
            b'0'..=b'9' | b'.' => {
                let len = self
                    .rest
                    .bytes()
                    .take_while(|c| c.is_ascii_digit() || *c == b'.')
                    .count();
                // Read a signed decimal exponent as part of the number. A
                // standalone e and a product such as 2e still mean Euler's e.
                let mut len = len;
                if let Some(rest) = self.rest[len..].strip_prefix('e') {
                    let sign = usize::from(rest.starts_with(['+', '-']));
                    let digits = rest[sign..].bytes().take_while(u8::is_ascii_digit).count();
                    if digits > 0 {
                        len += 1 + sign + digits;
                    }
                }
                let num = self.rest[..len]
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())?;
                self.rest = &self.rest[len..];

                self.ops.push(Op::Num(num));
            }
            b'{' => {
                self.over?;
                let (number, rest) = self.rest[1..].split_once('}')?;
                self.ops.push(Op::Named(number.parse().ok()?));
                self.rest = rest;
            }
            _ => {
                let len = self
                    .rest
                    .bytes()
                    .take_while(u8::is_ascii_alphabetic)
                    .count();
                let len = if self.xy && matches!(self.rest.as_bytes().first(), Some(b'x' | b'y')) {
                    1
                } else {
                    len
                };
                let name = &self.rest[..len];
                self.rest = &self.rest[len..];
                match name {
                    "x" | "t" | "f" | "k" | "w" if self.over.is_some_and(|var| var != name) => {
                        return None;
                    }
                    "x" => self.ops.push(Op::X),
                    "y" if self.xy => self.ops.push(Op::Y),
                    "t" | "f" | "k" | "w" if !self.xy => self.ops.push(Op::X),
                    "pi" => self.ops.push(Op::Num(PI)),
                    "e" => self.ops.push(Op::Num(E)),
                    // The normal density N(μ; σ).
                    "n" if !self.xy => {
                        self.ops.push(Op::X);
                        for (end, action) in [
                            (b';', (|a, b| a - b) as BinaryOp),
                            (b')', crate::statistics::density),
                        ] {
                            if end == b';' {
                                (self.next()? == b'(').then_some(())?;
                                self.rest = &self.rest[1..];
                            }
                            self.expr(0, depth + 1)?;
                            (self.next()? == end).then_some(())?;
                            self.rest = &self.rest[1..];
                            self.ops.push(Op::Binary(action));
                        }
                    }
                    _ => {
                        if self.next()? != b'(' {
                            return None;
                        }
                        self.rest = &self.rest[1..];
                        self.expr(0, depth + 1)?;
                        if self.next()? != b')' {
                            return None;
                        }
                        self.rest = &self.rest[1..];
                        if !name.is_empty() {
                            self.ops.push(Op::Unary(match name {
                                "sin" => f64::sin,
                                "cos" => f64::cos,
                                "tan" => f64::tan,
                                "sinc" => |v| {
                                    if v.abs() < 1e-9 {
                                        1.0
                                    } else {
                                        (PI * v).sin() / (PI * v)
                                    }
                                },
                                "si" => |v| if v.abs() < 1e-9 { 1.0 } else { v.sin() / v },
                                "exp" => f64::exp,
                                "ln" => f64::ln,
                                "log" => f64::log10,
                                "sqrt" => f64::sqrt,
                                "abs" => f64::abs,
                                "sgn" => |v| {
                                    if v > 0.0 {
                                        1.0
                                    } else if v < 0.0 {
                                        -1.0
                                    } else {
                                        0.0
                                    }
                                },
                                "rect" => |v| if v.abs() <= 0.5 { 1.0 } else { 0.0 },
                                "tri" => |v| (1.0 - v.abs()).max(0.0),
                                "step" | "u" => |v| if v >= 0.0 { 1.0 } else { 0.0 },
                                "ramp" => |v| v.max(0.0),
                                _ => return None,
                            }));
                        }
                    }
                }
            }
        }
        while let Some(op) = self.next() {
            let (prec, action, implicit): (u8, BinaryOp, bool) = match op {
                b'+' => (1, |a, b| a + b, false),
                b'-' => (1, |a, b| a - b, false),
                b'*' => (3, |a, b| a * b, false),
                b'/' => (3, |a, b| a / b, false),
                b'^' => (6, f64::powf, false),
                b'(' | b'{' | b'a'..=b'z' => (3, |a, b| a * b, true),
                _ => break,
            };
            if prec < min {
                break;
            }
            if !implicit {
                self.rest = &self.rest[1..];
            }
            self.expr(prec + u8::from(op != b'^'), depth + 1)?;
            self.ops.push(Op::Binary(action));
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graph_notation_and_precedence() {
        for (src, x, y) in [
            ("x(t) = 2·rect((t−1)/2)", 1., 2.),
            ("y=-x² + 2x + 0,5", 3., -2.5),
            ("2sin(π*t)", 0.5, 2.),
            ("cos(pi*x)+exp(0)", 1., 0.),
            ("2^3^2", 0., 512.),
            ("f = 5", 0., 5.),
            ("x₁(t) = 1,5e−3", 0., 0.0015),
            ("f₂ ( x ) = 2x", 3., 6.),
            ("2e", 0., 2. * E),
            ("3E+2", 0., 300.),
        ] {
            assert!(
                (Expression::parse(src).unwrap().value(x) - y).abs() < 1e-8,
                "{src}"
            );
        }
        for bad in [
            "",
            "sin(",
            "y=t+",
            "()",
            "1.2.3",
            "z=t",
            "1e9999",
            "x₁(x)=y=t",
            "x;",
            "tan(δ)",
            &"-".repeat(255),
        ] {
            assert!(Expression::parse(bad).is_none(), "{bad}");
        }
        assert!(!Expression::parse("1/x").unwrap().value(0.).is_finite());
    }

    #[test]
    fn a_written_expression_is_the_same_function() {
        for text in [
            "1.5*sin(pi*t)",
            "2*exp(-0.5*t)",
            "0.25*t+0.2",
            "sin(2*pi*(t-0.25))",
        ] {
            let written = as_written(text);
            assert!(
                !written.contains(['*', 'i']) || written.contains("sin"),
                "{written}"
            );
            let (a, b) = (
                Expression::parse(text).unwrap(),
                Expression::parse(&written).unwrap(),
            );
            for k in -8..=8 {
                let x = f64::from(k) * 0.37;
                assert_eq!(a.at(x, 0.0), b.at(x, 0.0), "{written} at {x}");
            }
        }
        assert_eq!(as_written("1.5*sin(pi*t)"), "1,5·sin(π·t)");
    }
}
