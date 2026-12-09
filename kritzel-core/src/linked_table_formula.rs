//! Computes formulas of linked Excel tables itself (user request, 2026-11-09): when a cell is changed in Kritzel,
//! the results are correct immediately, not only after opening in Excel. Deliberately only the usual school math
//! (user clarification): plus, minus, times, divided, power (`^`), percent, parentheses, references and ranges of
//! the same sheet, plus SUMME, MITTELWERT, MIN, MAX, RUNDEN, ABS, WURZEL, POTENZ and PI. Whatever the computation
//! does not know (other sheets, names, texts, comparisons, further functions) keeps the result stored by Excel.
//!
//! The file stores formulas like Excel, in English with commas (`SUM(A1:A3,2.5)`). Input and display in Kritzel
//! may be German (`=SUMME(A1:A3;2,5)`), see [`from_local`] and [`to_local`].
use std::collections::{HashMap, HashSet};

/// Value of a cell or of a formula result.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    /// Excel error code as in the file (`#DIV/0!`, `#VALUE!` …).
    Error(&'static str),
}

pub const DIV0: &str = "#DIV/0!";
pub const VALUE: &str = "#VALUE!";
pub const NUM: &str = "#NUM!";
/// Circular reference (Excel then warns and shows 0).
pub const CYCLE: &str = "#ZIRKEL!";

/// Display of an error code as in the German Excel UI.
pub fn error_label(code: &str) -> &str {
    match code {
        "#VALUE!" => "#WERT!",
        "#REF!" => "#BEZUG!",
        "#NUM!" => "#ZAHL!",
        "#N/A" => "#NV",
        other => other,
    }
}

/// Functions: English name in the file, German name in the UI.
const NAMES: &[(&str, &str)] = &[
    ("SUM", "SUMME"),
    ("AVERAGE", "MITTELWERT"),
    ("MIN", "MIN"),
    ("MAX", "MAX"),
    ("ROUND", "RUNDEN"),
    ("ABS", "ABS"),
    ("SQRT", "WURZEL"),
    ("POWER", "POTENZ"),
    ("PI", "PI"),
];

fn english(name: &str) -> Option<&'static str> {
    let upper = name.to_uppercase();
    NAMES
        .iter()
        .find(|(en, de)| *en == upper || *de == upper)
        .map(|(en, _)| *en)
}

fn german(name: &str) -> Option<&'static str> {
    let upper = name.to_uppercase();
    NAMES.iter().find(|(en, _)| *en == upper).map(|(_, de)| *de)
}

// ---------------------------------------------------------------- Zerlegen

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    Open,
    Close,
    Comma,
    Colon,
}

fn tokens(src: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\n' | '\r' => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                if i < chars.len() && matches!(chars[i], 'e' | 'E') {
                    let mut j = i + 1;
                    if j < chars.len() && matches!(chars[j], '+' | '-') {
                        j += 1;
                    }
                    if j < chars.len() && chars[j].is_ascii_digit() {
                        i = j;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                let text: String = chars[start..i].iter().collect();
                out.push(Tok::Num(text.parse().ok()?));
            }
            c if c.is_alphabetic() || c == '_' || c == '$' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '$'))
                {
                    i += 1;
                }
                out.push(Tok::Ident(chars[start..i].iter().collect()));
            }
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            ':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            '+' | '-' | '*' | '/' | '^' | '%' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            // Texts, comparisons, sheet names: not part of simple math.
            _ => return None,
        }
    }
    Some(out)
}

/// Cell reference with dollar signs: (row, column, row fixed, column fixed).
fn parse_ref(text: &str) -> Option<(usize, usize, bool, bool)> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let col_abs = bytes.first() == Some(&b'$');
    if col_abs {
        i += 1;
    }
    let col_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    let letters = &text[col_start..i];
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let row_abs = bytes.get(i) == Some(&b'$');
    if row_abs {
        i += 1;
    }
    let digits = &text[i..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = letters.chars().try_fold(0usize, |acc, c| {
        acc.checked_mul(26)?
            .checked_add((c.to_ascii_uppercase() as u8 - b'A') as usize + 1)
    })? - 1;
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    (row < 1_048_576 && col < 16_384).then_some((row, col, row_abs, col_abs))
}

// ---------------------------------------------------------------- Expressions

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Ref(usize, usize),
    Range(usize, usize, usize, usize),
    Neg(Box<Expr>),
    Percent(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    Call(&'static str, Vec<Expr>),
    /// Cannot be computed (name, unknown function): keep the stored result.
    Unsupported,
}

/// Maximum recursion depth while parsing nested parentheses, unary ops, or function calls.
const MAX_PARSE_DEPTH: usize = 64;
/// Maximum call-chain depth while evaluating dependent formula cells.
const MAX_EVAL_DEPTH: usize = 256;
/// Maximum total cell reads across one recalculation pass (prevents CPU freezes on huge ranges).
const MAX_EVAL_STEPS: usize = 200_000;

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn enter<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= MAX_PARSE_DEPTH {
            return None;
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }
    fn op(&self, ops: &[char]) -> Option<char> {
        match self.peek() {
            Some(Tok::Op(o)) if ops.contains(o) => Some(*o),
            _ => None,
        }
    }
    fn additive(&mut self) -> Option<Expr> {
        let mut left = self.mult()?;
        while let Some(op) = self.op(&['+', '-']) {
            self.pos += 1;
            let right = self.mult()?;
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Some(left)
    }
    fn mult(&mut self) -> Option<Expr> {
        let mut left = self.power()?;
        while let Some(op) = self.op(&['*', '/']) {
            self.pos += 1;
            let right = self.power()?;
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Some(left)
    }
    /// Like Excel: `-2^2` = 4 (the sign binds more tightly than power), `2^3^2` = 64 (from the left).
    fn power(&mut self) -> Option<Expr> {
        let mut left = self.unary()?;
        while self.op(&['^']).is_some() {
            self.pos += 1;
            let right = self.unary()?;
            left = Expr::Bin('^', Box::new(left), Box::new(right));
        }
        Some(left)
    }
    fn unary(&mut self) -> Option<Expr> {
        match self.op(&['-', '+']) {
            Some('-') => {
                self.pos += 1;
                Some(Expr::Neg(Box::new(self.enter(Self::unary)?)))
            }
            Some(_) => {
                self.pos += 1;
                self.enter(Self::unary)
            }
            None => {
                let mut e = self.primary()?;
                while self.op(&['%']).is_some() {
                    self.pos += 1;
                    e = Expr::Percent(Box::new(e));
                }
                Some(e)
            }
        }
    }
    fn args(&mut self) -> Option<Vec<Expr>> {
        let mut args = Vec::new();
        if self.peek() == Some(&Tok::Close) {
            self.pos += 1;
            return Some(args);
        }
        loop {
            args.push(self.enter(Self::additive)?);
            match self.next()? {
                Tok::Comma => continue,
                Tok::Close => return Some(args),
                _ => return None,
            }
        }
    }
    fn primary(&mut self) -> Option<Expr> {
        match self.next()? {
            Tok::Num(v) => Some(Expr::Num(v)),
            Tok::Open => {
                let e = self.enter(Self::additive)?;
                (self.next()? == Tok::Close).then_some(e)
            }
            Tok::Ident(name) => {
                if self.peek() == Some(&Tok::Open) {
                    self.pos += 1;
                    let args = self.args()?;
                    return Some(english(&name).map_or(Expr::Unsupported, |f| Expr::Call(f, args)));
                }
                let Some((r, c, _, _)) = parse_ref(&name) else {
                    return Some(Expr::Unsupported);
                };
                if self.peek() == Some(&Tok::Colon) {
                    self.pos += 1;
                    let Some(Tok::Ident(end)) = self.next() else {
                        return None;
                    };
                    let (r2, c2, _, _) = parse_ref(&end)?;
                    return Some(Expr::Range(r.min(r2), c.min(c2), r.max(r2), c.max(c2)));
                }
                Some(Expr::Ref(r, c))
            }
            _ => None,
        }
    }
}

/// Parses a formula in file form (with or without `=`). `None` if it is not simple math.
pub fn parse(formula: &str) -> Option<Expr> {
    let body = formula.trim();
    let toks = tokens(body.strip_prefix('=').unwrap_or(body))?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
    };
    let e = p.additive()?;
    (p.pos == p.toks.len()).then_some(e)
}

// ---------------------------------------------------------------- Umformen

/// Shifts relative references by (rows, columns), for shared Excel formulas (`<f t="shared" si="0"/>`).
pub fn shift(formula: &str, dr: isize, dc: isize) -> Option<String> {
    let mut out = String::with_capacity(formula.len() + 8);
    let mut word = String::new();
    let mut quote: Option<char> = None;
    fn flush(word: &mut String, out: &mut String, dr: isize, dc: isize) -> Option<()> {
        if let Some((r, c, row_abs, col_abs)) = parse_ref(word) {
            let r = if row_abs {
                r
            } else {
                r.checked_add_signed(dr)?
            };
            let c = if col_abs {
                c
            } else {
                c.checked_add_signed(dc)?
            };
            out.push_str(&ref_text(r, c, row_abs, col_abs));
        } else {
            out.push_str(word);
        }
        word.clear();
        Some(())
    }
    for ch in formula.chars() {
        if let Some(q) = quote {
            out.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch.is_alphanumeric() || matches!(ch, '_' | '.' | '$') {
            word.push(ch);
            continue;
        }
        flush(&mut word, &mut out, dr, dc)?;
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
        }
        out.push(ch);
    }
    flush(&mut word, &mut out, dr, dc)?;
    Some(out)
}

fn ref_text(r: usize, c: usize, row_abs: bool, col_abs: bool) -> String {
    let mut name = String::new();
    let mut col = c;
    loop {
        name.insert(0, (b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    format!(
        "{}{name}{}{}",
        if col_abs { "$" } else { "" },
        if row_abs { "$" } else { "" },
        r + 1
    )
}

/// Replaces function names, separators and decimal marks; texts in quotes stay.
fn convert(src: &str, german_in: bool, to_german: bool) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            out.push(c);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                i += 1;
                if chars[i - 1] == c {
                    break;
                }
            }
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '$'))
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let replaced = (chars.get(i) == Some(&'(')).then(|| {
                if to_german {
                    german(&word)
                } else {
                    english(&word)
                }
            });
            out.push_str(replaced.flatten().unwrap_or(&word));
            continue;
        }
        let digit_before = i > 0 && chars[i - 1].is_ascii_digit();
        match c {
            ';' if german_in => out.push(','),
            ',' if to_german => out.push(';'),
            ',' if german_in => out.push('.'),
            '.' if to_german && digit_before => out.push(','),
            '×' | '·' => out.push('*'),
            '÷' => out.push('/'),
            '−' => out.push('-'),
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// Input from Kritzel (`=SUMME(A1;2,5)` or `=SUM(A1,2.5)`) into file form without `=` (`SUM(A1,2.5)`).
pub fn from_local(input: &str) -> String {
    let body = input.trim().strip_prefix('=').unwrap_or(input.trim());
    let upper = body.to_uppercase();
    let german_name = NAMES
        .iter()
        .any(|(en, de)| en != de && upper.contains(&format!("{de}(")));
    // German: a semicolon separates, a comma is the decimal mark. A comma outside a function's parentheses
    // (`=A1*1,5`, `=D5*(1+8,1%)`) can only be a decimal comma.
    let german_in = body.contains(';') || german_name || decimal_comma(body);
    convert(body, german_in, false)
}

/// Is there a comma outside a function's arguments (at the top level or in plain parentheses)?
fn decimal_comma(body: &str) -> bool {
    let mut calls: Vec<bool> = Vec::new();
    let mut word = false;
    let mut quote = None;
    for ch in body.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => calls.push(word),
            ')' => {
                calls.pop();
            }
            ',' if !calls.last().copied().unwrap_or(false) => return true,
            _ => {}
        }
        word = ch.is_alphanumeric() || ch == '_' || ch == '.';
    }
    false
}

/// File form (`SUM(A1,2.5)`) for display while editing: `=SUMME(A1;2,5)`.
pub fn to_local(formula: &str) -> String {
    format!("={}", convert(formula, false, true))
}

// ---------------------------------------------------------------- Berechnen

/// The computation's access to the sheet.
pub trait Cells {
    /// Value of a cell without a formula (for formula cells the stored result).
    fn raw(&self, row: usize, col: usize) -> Value;
    /// Parsed formula of a cell.
    fn formula(&self, row: usize, col: usize) -> Option<&Expr>;
    /// Used range (rows, columns); larger ranges are empty.
    fn used(&self) -> (usize, usize);
}

/// Computes the formula cells. Result per cell; `None` for ones that cannot be computed (the stored result stays).
pub fn evaluate_all<C: Cells>(
    cells: &C,
    formula_cells: &[(usize, usize)],
) -> HashMap<(usize, usize), Option<Value>> {
    let mut eval = Eval {
        cells,
        memo: HashMap::new(),
        visiting: HashSet::new(),
        depth: 0,
        steps: 0,
    };
    for &(r, c) in formula_cells {
        eval.cell(r, c);
    }
    eval.memo
}

struct Eval<'a, C: Cells> {
    cells: &'a C,
    memo: HashMap<(usize, usize), Option<Value>>,
    visiting: HashSet<(usize, usize)>,
    depth: usize,
    steps: usize,
}

/// `Err(None)`: cannot be computed; `Err(Some(error))`: pass on the Excel error.
type Calc<T> = Result<T, Option<Value>>;

fn num(v: f64) -> Calc<Value> {
    if v.is_finite() {
        Ok(Value::Number(if v == 0.0 { 0.0 } else { v }))
    } else {
        Err(Some(Value::Error(NUM)))
    }
}

fn to_number(v: &Value) -> Calc<f64> {
    match v {
        Value::Empty => Ok(0.0),
        Value::Number(n) => Ok(*n),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Text(t) if t.trim().is_empty() => Ok(0.0),
        Value::Text(t) => t
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or(Some(Value::Error(VALUE))),
        Value::Error(code) => Err(Some(Value::Error(code))),
    }
}

impl<C: Cells> Eval<'_, C> {
    fn cell(&mut self, r: usize, c: usize) -> Option<Value> {
        if let Some(v) = self.memo.get(&(r, c)) {
            return v.clone();
        }
        if self.depth >= MAX_EVAL_DEPTH || self.steps >= MAX_EVAL_STEPS {
            return None;
        }
        self.steps += 1;
        let Some(expr) = self.cells.formula(r, c) else {
            return Some(self.cells.raw(r, c));
        };
        if !self.visiting.insert((r, c)) {
            return Some(Value::Error(CYCLE));
        }
        self.depth += 1;
        let result = match self.value(expr) {
            Ok(v) => Some(v),
            Err(e) => e,
        };
        self.depth -= 1;
        self.visiting.remove(&(r, c));
        self.memo.insert((r, c), result.clone());
        result
    }

    /// Value of a cell in a computation: formulas that cannot be computed return their stored result.
    fn cell_value(&mut self, r: usize, c: usize) -> Value {
        self.cell(r, c).unwrap_or_else(|| self.cells.raw(r, c))
    }

    fn value(&mut self, e: &Expr) -> Calc<Value> {
        match e {
            Expr::Num(v) => num(*v),
            Expr::Ref(r, c) => match self.cell_value(*r, *c) {
                Value::Empty => Ok(Value::Number(0.0)),
                v => Ok(v),
            },
            Expr::Range(r0, c0, r1, c1) if r0 == r1 && c0 == c1 => self.value(&Expr::Ref(*r0, *c0)),
            Expr::Range(..) => Err(Some(Value::Error(VALUE))),
            Expr::Unsupported => Err(None),
            Expr::Neg(inner) => num(-self.number(inner)?),
            Expr::Percent(inner) => num(self.number(inner)? / 100.0),
            Expr::Bin(op, a, b) => {
                let (x, y) = (self.number(a)?, self.number(b)?);
                match op {
                    '+' => num(x + y),
                    '-' => num(x - y),
                    '*' => num(x * y),
                    '/' if y == 0.0 => Err(Some(Value::Error(DIV0))),
                    '/' => num(x / y),
                    _ if x == 0.0 && y < 0.0 => Err(Some(Value::Error(DIV0))),
                    _ if x < 0.0 && y.fract() != 0.0 => Err(Some(Value::Error(NUM))),
                    _ => num(x.powf(y)),
                }
            }
            Expr::Call(f, args) => self.call(f, args),
        }
    }

    fn number(&mut self, e: &Expr) -> Calc<f64> {
        let v = self.value(e)?;
        to_number(&v)
    }

    /// Numbers of an aggregate: only real numbers from ranges and references (texts do not count, like in Excel).
    fn numbers(&mut self, args: &[Expr]) -> Calc<Vec<f64>> {
        let mut out = Vec::new();
        for a in args {
            let (r0, c0, r1, c1) = match *a {
                Expr::Ref(r, c) => (r, c, r, c),
                Expr::Range(r0, c0, r1, c1) => (r0, c0, r1, c1),
                _ => {
                    out.push(self.number(a)?);
                    continue;
                }
            };
            let (rows, cols) = self.cells.used();
            let (r1, c1) = (
                r1.min(rows.saturating_sub(1)),
                c1.min(cols.saturating_sub(1)),
            );
            for r in r0..=r1 {
                for c in c0..=c1 {
                    if self.steps >= MAX_EVAL_STEPS {
                        return Err(None);
                    }
                    match self.cell_value(r, c) {
                        Value::Number(n) => out.push(n),
                        Value::Error(code) => return Err(Some(Value::Error(code))),
                        _ => {}
                    }
                }
            }
        }
        Ok(out)
    }

    fn call(&mut self, f: &str, args: &[Expr]) -> Calc<Value> {
        let arity = |n: usize| {
            if args.len() == n {
                Ok(())
            } else {
                Err(Some(Value::Error(VALUE)))
            }
        };
        match f {
            "SUM" => num(self.numbers(args)?.iter().sum()),
            "AVERAGE" => {
                let v = self.numbers(args)?;
                if v.is_empty() {
                    return Err(Some(Value::Error(DIV0)));
                }
                num(v.iter().sum::<f64>() / v.len() as f64)
            }
            "MIN" | "MAX" => {
                let v = self.numbers(args)?;
                let pick = if f == "MIN" { f64::min } else { f64::max };
                num(v.into_iter().reduce(pick).unwrap_or(0.0))
            }
            "ABS" => {
                arity(1)?;
                num(self.number(&args[0])?.abs())
            }
            "SQRT" => {
                arity(1)?;
                let x = self.number(&args[0])?;
                if x < 0.0 {
                    return Err(Some(Value::Error(NUM)));
                }
                num(x.sqrt())
            }
            "POWER" => {
                arity(2)?;
                let e = Expr::Bin('^', Box::new(args[0].clone()), Box::new(args[1].clone()));
                self.value(&e)
            }
            "PI" => {
                arity(0)?;
                num(std::f64::consts::PI)
            }
            "ROUND" => {
                let digits = match args.len() {
                    1 => 0.0,
                    2 => self.number(&args[1])?.trunc(),
                    _ => return Err(Some(Value::Error(VALUE))),
                };
                let x = self.number(&args[0])?;
                let f = 10f64.powi(digits as i32);
                // Half away from zero like Excel; round away small representation errors (2.675) first.
                let scaled = ((x * f) * 1e9).round() / 1e9;
                num(scaled.abs().round().copysign(scaled) / f)
            }
            _ => Err(None),
        }
    }
}

/// Number as text like Excel (at most 15 significant digits), for intermediate results in the display.
pub fn general(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let digits = 15 - (v.abs().log10().floor() as i32 + 1);
    if !(0..=300).contains(&digits) {
        return v;
    }
    let f = 10f64.powi(digits);
    let rounded = (v * f).round() / f;
    if rounded.is_finite() {
        rounded
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sheet {
        values: HashMap<(usize, usize), Value>,
        formulas: HashMap<(usize, usize), Expr>,
    }
    impl Cells for Sheet {
        fn raw(&self, row: usize, col: usize) -> Value {
            self.values
                .get(&(row, col))
                .cloned()
                .unwrap_or(Value::Empty)
        }
        fn formula(&self, row: usize, col: usize) -> Option<&Expr> {
            self.formulas.get(&(row, col))
        }
        fn used(&self) -> (usize, usize) {
            (20, 10)
        }
    }

    fn calc(values: &[((usize, usize), f64)], formula: &str) -> Option<Value> {
        let sheet = Sheet {
            values: values.iter().map(|&(k, v)| (k, Value::Number(v))).collect(),
            formulas: [((9, 9), parse(formula).expect(formula))].into(),
        };
        evaluate_all(&sheet, &[(9, 9)]).remove(&(9, 9)).flatten()
    }

    #[test]
    fn school_maths_with_references_follows_excel_precedence() {
        let cells = [((0, 0), 2.0), ((1, 0), 3.0), ((2, 0), 4.0), ((0, 1), 10.0)];
        let n = |f: &str| match calc(&cells, f) {
            Some(Value::Number(v)) => v,
            other => panic!("{f}: {other:?}"),
        };
        assert_eq!(n("A1+A2*A3"), 14.0);
        assert_eq!(n("(A1+A2)*A3"), 20.0);
        assert_eq!(n("B1/A1-1"), 4.0);
        assert_eq!(n("A1^3"), 8.0);
        assert_eq!(n("-A1^2"), 4.0, "Vorzeichen vor Hoch wie Excel");
        assert_eq!(n("2^3^2"), 64.0, "Hoch von links wie Excel");
        assert_eq!(n("50%*B1"), 5.0);
        assert_eq!(n("SQRT(A3)+POWER(A1,3)"), 10.0);
        assert_eq!(n("SUM(A1:A3)+AVERAGE(A1:A3)"), 12.0);
        assert_eq!(n("MAX(A1:B3)-MIN(A1:A3)"), 8.0);
        assert_eq!(n("ROUND(2.675,2)"), 2.68);
        assert_eq!(n("ROUND(-2.5)"), -3.0);
        assert_eq!(n("ABS(A1-B1)"), 8.0);
        assert!((n("PI()") - std::f64::consts::PI).abs() < 1e-12);
        assert_eq!(n("C9"), 0.0, "leere Zelle zählt 0");
        assert_eq!(calc(&cells, "A1/(A2-3)"), Some(Value::Error(DIV0)));
        assert_eq!(calc(&cells, "SQRT(-1)"), Some(Value::Error(NUM)));
        // Anything unknown keeps the stored result.
        assert_eq!(calc(&cells, "VLOOKUP(A1,B1:B3,1)"), None);
        assert!(parse("A1>2").is_none() && parse("\"a\"&B1").is_none());
    }

    #[test]
    fn chained_formulas_cycles_and_shared_formula_offsets() {
        let sheet = Sheet {
            values: [((0, 0), Value::Number(1.5))].into(),
            formulas: [
                ((1, 0), parse("A1*2").unwrap()),
                ((2, 0), parse("A2+A1").unwrap()),
                ((3, 0), parse("A5+1").unwrap()),
                ((4, 0), parse("A4+1").unwrap()),
            ]
            .into(),
        };
        let out = evaluate_all(&sheet, &[(2, 0), (1, 0), (3, 0), (4, 0)]);
        assert_eq!(out[&(2, 0)], Some(Value::Number(4.5)));
        assert!(matches!(out[&(3, 0)], Some(Value::Error(_))), "Kreisbezug");
        assert_eq!(shift("B2*2+$A$1+C$3", 3, 1).unwrap(), "C5*2+$A$1+D$3");
        assert_eq!(shift("SUM(A1:A3)", 1, 0).unwrap(), "SUM(A2:A4)");
    }

    #[test]
    fn german_input_and_display_round_trip() {
        assert_eq!(from_local("=SUMME(A1:A3;2,5)"), "SUM(A1:A3,2.5)");
        assert_eq!(from_local("=A1*1,5"), "A1*1.5");
        assert_eq!(from_local("=D5*(1+8,1%)"), "D5*(1+8.1%)");
        assert_eq!(from_local("=SQRT(A1)*(1+2.5)"), "SQRT(A1)*(1+2.5)");
        assert_eq!(from_local("=POWER(A1,2)"), "POWER(A1,2)");
        assert_eq!(from_local("=sum(a1,b2)"), "SUM(a1,b2)");
        assert_eq!(from_local("=WURZEL(B2)^2÷4"), "SQRT(B2)^2/4");
        assert_eq!(to_local("SUM(A1:A3,2.5)"), "=SUMME(A1:A3;2,5)");
        assert_eq!(to_local("SQRT(B2)*1.5"), "=WURZEL(B2)*1,5");
        assert_eq!(error_label(VALUE), "#WERT!");
        assert_eq!(general(0.1 + 0.2), 0.3);
    }

    #[test]
    fn adversarial_formulas_do_not_overflow_stack_or_freeze() {
        // Deeply nested parentheses and unary operators must fail cleanly instead of overflowing the stack.
        let deep_parens = format!("{}1{}", "(".repeat(2000), ")".repeat(2000));
        assert!(parse(&deep_parens).is_none());
        let deep_unary = format!("{}1", "-".repeat(2000));
        assert!(parse(&deep_unary).is_none());

        // Deep formula dependency chain must stop cleanly instead of overflowing the stack.
        let mut formulas = HashMap::new();
        for r in 0..400 {
            let next_ref = format!("A{}", r + 2);
            formulas.insert((r, 0), parse(&next_ref).unwrap());
        }
        let sheet = Sheet {
            values: [((400, 0), Value::Number(1.0))].into(),
            formulas,
        };
        let out = evaluate_all(&sheet, &[(0, 0)]);
        assert!(out.contains_key(&(0, 0)));
    }
}
