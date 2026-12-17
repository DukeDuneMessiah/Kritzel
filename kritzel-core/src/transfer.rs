//! Typed transfer functions (2026-12-17): `H(s) = 10^3·s/(s^2+100s+10^6)` or `H(z) = (z+1)/(z-0.5)`, also with
//! negative powers (`1/(1-0.5z^-1)`). The formula becomes a ratio of two real polynomials; from it come the poles and
//! zeros (for the pole-zero plot), `H` at any complex point (for Bode and frequency responses) and the impulse
//! response. Parse on entry only; nothing here runs per frame.

/// A complex number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cx(pub f64, pub f64);

// Plain methods instead of operator traits, like the private helper in `signal_transform`.
#[allow(clippy::should_implement_trait)]
impl Cx {
    pub fn add(self, o: Self) -> Self {
        Cx(self.0 + o.0, self.1 + o.1)
    }
    pub fn sub(self, o: Self) -> Self {
        Cx(self.0 - o.0, self.1 - o.1)
    }
    pub fn mul(self, o: Self) -> Self {
        Cx(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    pub fn div(self, o: Self) -> Self {
        let d = o.0 * o.0 + o.1 * o.1;
        if d <= 1e-300 {
            return Cx(f64::NAN, f64::NAN);
        }
        Cx(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
    pub fn scale(self, k: f64) -> Self {
        Cx(self.0 * k, self.1 * k)
    }
    pub fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
    pub fn arg(self) -> f64 {
        self.1.atan2(self.0)
    }
    pub fn exp(self) -> Self {
        let m = self.0.exp();
        Cx(m * self.1.cos(), m * self.1.sin())
    }
    pub fn finite(self) -> bool {
        self.0.is_finite() && self.1.is_finite()
    }
}

/// Highest power a polynomial may reach (keeps root finding exact and fast).
const MAX_DEGREE: usize = 16;

/// Polynomial with ascending coefficients.
type Poly = Vec<f64>;

fn trim(mut p: Poly) -> Poly {
    let scale = p.iter().fold(0.0_f64, |m, c| m.max(c.abs())).max(1e-300);
    while p.len() > 1 && p.last().is_some_and(|c| c.abs() <= scale * 1e-14) {
        p.pop();
    }
    if p.is_empty() {
        p.push(0.0);
    }
    p
}

fn padd(a: &[f64], b: &[f64], sign: f64) -> Poly {
    let n = a.len().max(b.len());
    trim(
        (0..n)
            .map(|i| a.get(i).copied().unwrap_or(0.0) + sign * b.get(i).copied().unwrap_or(0.0))
            .collect(),
    )
}

fn pmul(a: &[f64], b: &[f64]) -> Poly {
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    trim(out)
}

fn is_const(p: &[f64]) -> bool {
    p.len() == 1
}

fn peval(p: &[f64], x: Cx) -> Cx {
    p.iter()
        .rev()
        .fold(Cx(0.0, 0.0), |acc, &c| acc.mul(x).add(Cx(c, 0.0)))
}

/// A rational function while parsing.
#[derive(Clone, Debug)]
struct Rat {
    num: Poly,
    den: Poly,
}

impl Rat {
    fn constant(v: f64) -> Self {
        Rat {
            num: vec![v],
            den: vec![1.0],
        }
    }
    fn var() -> Self {
        Rat {
            num: vec![0.0, 1.0],
            den: vec![1.0],
        }
    }
    fn value(&self) -> Option<f64> {
        (is_const(&self.num) && is_const(&self.den)).then(|| self.num[0] / self.den[0])
    }
    fn norm(mut self) -> Result<Self, &'static str> {
        // Common powers of the variable cancel (from z^-1 forms), a constant denominator divides through.
        while self.num.len() > 1 && self.den.len() > 1 && self.num[0] == 0.0 && self.den[0] == 0.0 {
            self.num.remove(0);
            self.den.remove(0);
        }
        if self.den.iter().all(|c| *c == 0.0) {
            return Err("Division durch null");
        }
        if is_const(&self.den) {
            let d = self.den[0];
            self.num = self.num.iter().map(|c| c / d).collect();
            self.den = vec![1.0];
        }
        if self.num.len() > MAX_DEGREE + 1 || self.den.len() > MAX_DEGREE + 1 {
            return Err("Grad zu hoch (höchstens 16)");
        }
        Ok(self)
    }
    fn add(self, o: Self, sign: f64) -> Result<Self, &'static str> {
        if self.den == o.den {
            return Rat {
                num: padd(&self.num, &o.num, sign),
                den: self.den,
            }
            .norm();
        }
        Rat {
            num: padd(&pmul(&self.num, &o.den), &pmul(&o.num, &self.den), sign),
            den: pmul(&self.den, &o.den),
        }
        .norm()
    }
    fn mul(self, o: Self) -> Result<Self, &'static str> {
        Rat {
            num: pmul(&self.num, &o.num),
            den: pmul(&self.den, &o.den),
        }
        .norm()
    }
    fn div(self, o: Self) -> Result<Self, &'static str> {
        if o.num.iter().all(|c| *c == 0.0) {
            return Err("Division durch null");
        }
        Rat {
            num: pmul(&self.num, &o.den),
            den: pmul(&self.den, &o.num),
        }
        .norm()
    }
    fn pow(self, e: &Rat) -> Result<Self, &'static str> {
        let Some(e) = e.value() else {
            return Err("Exponent muss eine Zahl sein");
        };
        if let Some(b) = self.value() {
            let v = b.powf(e);
            return if v.is_finite() {
                Ok(Rat::constant(v))
            } else {
                Err("Zahl zu gross")
            };
        }
        if e.fract() != 0.0 || e.abs() > MAX_DEGREE as f64 {
            return Err("Potenz von s oder z muss ganz sein");
        }
        let n = e.abs() as usize;
        let mut out = Rat::constant(1.0);
        for _ in 0..n {
            out = out.mul(self.clone())?;
        }
        if e < 0.0 {
            out = Rat::constant(1.0).div(out)?;
        }
        Ok(out)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Var,
    Open,
    Close,
    Op(char),
}

fn tokens(text: &str, var: char) -> Result<Vec<Tok>, &'static str> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' => i += 1,
            '0'..='9' | '.' | ',' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | ','))
                {
                    i += 1;
                }
                // 1e3, 2.5E-4
                if i + 1 < chars.len()
                    && matches!(chars[i], 'e' | 'E')
                    && (chars[i + 1].is_ascii_digit()
                        || (matches!(chars[i + 1], '-' | '+' | '−')
                            && chars.get(i + 2).is_some_and(char::is_ascii_digit)))
                {
                    i += 2;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let s: String = chars[start..i]
                    .iter()
                    .map(|c| match c {
                        ',' => '.',
                        '−' => '-',
                        c => *c,
                    })
                    .collect();
                out.push(Tok::Num(s.parse().map_err(|_| "Zahl prüfen")?));
            }
            'π' => {
                out.push(Tok::Num(std::f64::consts::PI));
                i += 1;
            }
            'p' if chars.get(i + 1) == Some(&'i') => {
                out.push(Tok::Num(std::f64::consts::PI));
                i += 2;
            }
            '(' | '[' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' | ']' => {
                out.push(Tok::Close);
                i += 1;
            }
            '+' | '-' | '−' | '*' | '·' | '×' | '/' | '^' => {
                out.push(Tok::Op(match c {
                    '−' => '-',
                    '·' | '×' => '*',
                    c => c,
                }));
                i += 1;
            }
            '⁻' | '¹' | '²' | '³' | '⁴' => {
                // Superscripts: z⁻¹, s², s³
                let mut exp = String::new();
                while i < chars.len() && matches!(chars[i], '⁻' | '¹' | '²' | '³' | '⁴') {
                    exp.push(match chars[i] {
                        '⁻' => '-',
                        '¹' => '1',
                        '²' => '2',
                        '³' => '3',
                        _ => '4',
                    });
                    i += 1;
                }
                out.push(Tok::Op('^'));
                out.push(Tok::Num(exp.parse().map_err(|_| "Hochzahl prüfen")?));
            }
            c if c.to_ascii_lowercase() == var => {
                out.push(Tok::Var);
                i += 1;
            }
            _ => {
                return Err(if var == 's' {
                    "Nur s, Zahlen, π, + − · / ^ und Klammern"
                } else {
                    "Nur z, Zahlen, π, + − · / ^ und Klammern"
                })
            }
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<Tok> {
        self.toks.get(self.at).copied()
    }
    fn expr(&mut self) -> Result<Rat, &'static str> {
        self.depth += 1;
        if self.depth > 24 {
            return Err("Zu viele Klammern");
        }
        let mut left = self.term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek() {
            self.at += 1;
            let right = self.term()?;
            left = left.add(right, if op == '+' { 1.0 } else { -1.0 })?;
        }
        self.depth -= 1;
        Ok(left)
    }
    fn term(&mut self) -> Result<Rat, &'static str> {
        let mut left = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => {
                    self.at += 1;
                    left = left.mul(self.unary()?)?;
                }
                Some(Tok::Op('/')) => {
                    self.at += 1;
                    left = left.div(self.unary()?)?;
                }
                // Implicit multiplication: 2s, 10^3 s, (s+1)(s+2), 3(z-1)
                Some(Tok::Num(_) | Tok::Var | Tok::Open) => left = left.mul(self.power()?)?,
                _ => return Ok(left),
            }
        }
    }
    fn unary(&mut self) -> Result<Rat, &'static str> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.at += 1;
                Ok(Rat::constant(-1.0).mul(self.unary()?)?)
            }
            Some(Tok::Op('+')) => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }
    fn power(&mut self) -> Result<Rat, &'static str> {
        let base = self.primary()?;
        if self.peek() == Some(Tok::Op('^')) {
            self.at += 1;
            // The exponent: a signed number or a bracket (10^-7, z^(-2)).
            let exp = match self.peek() {
                Some(Tok::Op('-')) => {
                    self.at += 1;
                    Rat::constant(-1.0).mul(self.primary()?)?
                }
                _ => self.primary()?,
            };
            return base.pow(&exp);
        }
        Ok(base)
    }
    fn primary(&mut self) -> Result<Rat, &'static str> {
        let tok = self.peek().ok_or("Formel ist unvollständig")?;
        self.at += 1;
        match tok {
            Tok::Num(v) => Ok(Rat::constant(v)),
            Tok::Var => Ok(Rat::var()),
            Tok::Open => {
                let inner = self.expr()?;
                if self.peek() != Some(Tok::Close) {
                    return Err("Klammer fehlt");
                }
                self.at += 1;
                Ok(inner)
            }
            _ => Err("Formel prüfen"),
        }
    }
}

/// A transfer function `H = num / den` in `s` (continuous) or `z` (discrete), as real polynomials.
#[derive(Clone, Debug, PartialEq)]
pub struct Transfer {
    pub var: char,
    /// Ascending coefficients.
    pub num: Vec<f64>,
    pub den: Vec<f64>,
}

impl Transfer {
    /// Reads `text` in the variable `var` (`'s'` or `'z'`). A left side such as `H(s) =` is allowed. The error is a
    /// German message for the user (translated by the UI).
    pub fn parse(text: &str, var: char) -> Result<Self, &'static str> {
        if text.len() > 256 {
            return Err("Formel zu lang");
        }
        let body = match text.split_once('=') {
            Some((_, rhs)) => rhs,
            None => text,
        };
        let toks = tokens(body.trim(), var)?;
        if toks.is_empty() {
            return Err("Formel eingeben");
        }
        let mut p = Parser {
            toks,
            at: 0,
            depth: 0,
        };
        let r = p.expr()?;
        if p.at != p.toks.len() {
            return Err("Formel prüfen");
        }
        if r.num.iter().all(|c| *c == 0.0) {
            return Err("H ist null");
        }
        if r.num.iter().chain(&r.den).any(|c| !c.is_finite()) {
            return Err("Zahl zu gross");
        }
        Ok(Transfer {
            var,
            num: r.num,
            den: r.den,
        })
    }

    /// `H = ∏(x − zᵢ) / ∏(x − pⱼ)` from poles and zeros (gain 1), for a pole-zero plot without a typed formula.
    /// Complex roots should come in conjugate pairs; an unpaired imaginary part is dropped from the coefficients.
    pub fn from_roots(var: char, poles: &[[f64; 2]], zeros: &[[f64; 2]]) -> Option<Self> {
        let expand = |roots: &[[f64; 2]]| -> Poly {
            let mut c = vec![Cx(1.0, 0.0)];
            for &[re, im] in roots {
                let mut next = vec![Cx(0.0, 0.0); c.len() + 1];
                for (i, &v) in c.iter().enumerate() {
                    next[i + 1] = next[i + 1].add(v);
                    next[i] = next[i].sub(v.mul(Cx(re, im)));
                }
                c = next;
            }
            trim(c.into_iter().map(|v| v.0).collect())
        };
        if poles.is_empty() && zeros.is_empty() {
            return None;
        }
        Some(Transfer {
            var,
            num: expand(zeros),
            den: expand(poles),
        })
    }

    /// `H(x)`.
    pub fn eval(&self, x: Cx) -> Cx {
        peval(&self.num, x).div(peval(&self.den, x))
    }

    pub fn zeros(&self) -> Vec<[f64; 2]> {
        roots(&self.num)
    }

    pub fn poles(&self) -> Vec<[f64; 2]> {
        roots(&self.den)
    }

    /// Continuous: every pole in the left half-plane; discrete: every pole inside the unit circle.
    pub fn stable(&self) -> bool {
        self.poles().iter().all(|&[re, im]| {
            if self.var == 's' {
                re < -1e-9
            } else {
                re.hypot(im) < 1.0 - 1e-9
            }
        })
    }

    /// Discrete impulse response `h[0..n]` (causal), `None` when H is not causal (more powers of z above than
    /// below).
    pub fn impulse_z(&self, n: usize) -> Option<Vec<f64>> {
        let m = self.num.len().max(self.den.len()) - 1;
        if self.den.len() - 1 < self.num.len() - 1 {
            return None;
        }
        // Coefficients of z^-k after dividing numerator and denominator by z^m.
        let b = |k: usize| self.num.get(m.checked_sub(k)?).copied();
        let a = |k: usize| self.den.get(m.checked_sub(k)?).copied();
        let a0 = a(0).filter(|v| v.abs() > 1e-300)?;
        let mut h = Vec::with_capacity(n);
        for k in 0..n {
            let mut acc = b(k).unwrap_or(0.0);
            for i in 1..=k.min(m) {
                acc -= a(i).unwrap_or(0.0) * h[k - i];
            }
            h.push(acc / a0);
        }
        Some(h)
    }

    /// Continuous impulse response `h(t)` for `t ≥ 0` at the given times (residues of the poles), plus the weight of
    /// a Dirac impulse at `t = 0` when numerator and denominator have the same degree. `None` when H is improper.
    pub fn impulse_s(&self, times: &[f64]) -> Option<(Vec<f64>, f64)> {
        let (dn, dd) = (self.num.len() - 1, self.den.len() - 1);
        if dn > dd || dd == 0 {
            return None;
        }
        let lead = self.den[dd];
        // Proper part: subtract the direct term.
        let direct = if dn == dd { self.num[dn] / lead } else { 0.0 };
        let num: Poly = if dn == dd {
            padd(
                &self.num,
                &self.den.iter().map(|c| c * direct).collect::<Vec<_>>(),
                -1.0,
            )
        } else {
            self.num.clone()
        };
        let mut poles: Vec<Cx> = roots(&self.den)
            .into_iter()
            .map(|[r, i]| Cx(r, i))
            .collect();
        // Repeated poles: spread them a little so the residues stay finite; the sum stays accurate.
        for i in 0..poles.len() {
            for j in 0..i {
                if poles[i].sub(poles[j]).abs() < 1e-6 * (1.0 + poles[i].abs()) {
                    let eps = 1e-5 * (1.0 + poles[i].abs()) * (i as f64);
                    poles[i] = poles[i].add(Cx(eps, eps * 0.5));
                }
            }
        }
        let residues: Vec<Cx> = poles
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let mut d = Cx(lead, 0.0);
                for (j, &q) in poles.iter().enumerate() {
                    if j != i {
                        d = d.mul(p.sub(q));
                    }
                }
                peval(&num, p).div(d)
            })
            .collect();
        let h = times
            .iter()
            .map(|&t| {
                if t < 0.0 {
                    return 0.0;
                }
                poles
                    .iter()
                    .zip(&residues)
                    .map(|(&p, &r)| r.mul(p.scale(t).exp()).0)
                    .sum::<f64>()
            })
            .collect();
        Some((h, direct))
    }
}

/// The complex roots of a polynomial (ascending coefficients), Durand–Kerner, real ones snapped to the axis.
pub fn roots(p: &[f64]) -> Vec<[f64; 2]> {
    let p = trim(p.to_vec());
    let n = p.len() - 1;
    if n == 0 {
        return Vec::new();
    }
    // Roots at zero first (keeps the iteration well conditioned).
    let zeros_at_origin = p.iter().take_while(|c| **c == 0.0).count();
    let rest: Vec<f64> = p[zeros_at_origin..].to_vec();
    let mut out: Vec<[f64; 2]> = vec![[0.0, 0.0]; zeros_at_origin];
    let m = rest.len() - 1;
    if m == 0 {
        return out;
    }
    let lead = rest[m];
    let monic: Vec<f64> = rest.iter().map(|c| c / lead).collect();
    let radius = 1.0 + monic[..m].iter().fold(0.0_f64, |a, c| a.max(c.abs()));
    let mut z: Vec<Cx> = (0..m)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / m as f64 + 0.4;
            Cx(radius * 0.5 * a.cos(), radius * 0.5 * a.sin())
        })
        .collect();
    for _ in 0..800 {
        let mut moved = 0.0_f64;
        for i in 0..m {
            let mut d = Cx(1.0, 0.0);
            for j in 0..m {
                if i != j {
                    d = d.mul(z[i].sub(z[j]));
                }
            }
            let step = peval(&monic, z[i]).div(d);
            if step.finite() {
                z[i] = z[i].sub(step);
                moved = moved.max(step.abs());
            }
        }
        if moved < 1e-14 * radius {
            break;
        }
    }
    for c in z {
        let scale = 1.0 + c.abs();
        let im = if c.1.abs() < 1e-7 * scale { 0.0 } else { c.1 };
        let round = |v: f64| {
            let r = (v * 1e9).round() / 1e9;
            if r == 0.0 {
                0.0
            } else {
                r
            }
        };
        out.push([round(c.0), round(im)]);
    }
    out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(b[1].total_cmp(&a[1])));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn exercise_forms_parse_with_powers_and_implicit_products() {
        let h = Transfer::parse("H(s) = 10^3·s/(s^2+100s+10^6)", 's').unwrap();
        assert_eq!(h.num, vec![0.0, 1000.0]);
        assert_eq!(h.den, vec![1e6, 100.0, 1.0]);
        let z = h.zeros();
        assert_eq!(z, vec![[0.0, 0.0]]);
        let p = h.poles();
        assert!(p.iter().any(|q| close(*q, [-50.0, 998.749218])));
        assert!(h.stable());
        let rlc = Transfer::parse("1/(10^-7 s^2 + 2·10^-4 s + 1)", 's').unwrap();
        assert!(rlc.poles().iter().all(|q| (q[0] + 1000.0).abs() < 1e-3));
        let prod = Transfer::parse("(s+2)/((s+3)(s+1))", 's').unwrap();
        assert!(close(prod.poles()[0], [-3.0, 0.0]) && close(prod.poles()[1], [-1.0, 0.0]));
        assert!(close(prod.zeros()[0], [-2.0, 0.0]));
        let sup = Transfer::parse("1/(1 − 0,5z⁻¹)", 'z').unwrap();
        assert!(close(sup.poles()[0], [0.5, 0.0]));
        assert!(close(sup.zeros()[0], [0.0, 0.0]));
    }

    #[test]
    fn bad_input_says_what_is_wrong() {
        assert!(Transfer::parse("1/(s+", 's').is_err());
        assert!(Transfer::parse("sin(s)", 's').is_err());
        assert!(Transfer::parse("s^0.5", 's').is_err());
        assert!(Transfer::parse("1/0", 's').is_err());
        assert!(Transfer::parse("", 'z').is_err());
    }

    #[test]
    fn discrete_impulse_response_runs_the_difference_equation() {
        // y[k] = 1/3 y[k−1] − 1/2 y[k−2] + 3x[k] + x[k−2]
        let h = Transfer::parse("(3 + z^-2)/(1 - 1/3 z^-1 + 1/2 z^-2)", 'z').unwrap();
        let r = h.impulse_z(4).unwrap();
        assert!((r[0] - 3.0).abs() < 1e-12);
        assert!((r[1] - 1.0).abs() < 1e-12);
        assert!((r[2] - (1.0 / 3.0 - 1.5 + 1.0)).abs() < 1e-12);
        let fir = Transfer::parse("3 - 2z^-1 + z^-2", 'z').unwrap();
        assert_eq!(fir.impulse_z(4).unwrap(), vec![3.0, -2.0, 1.0, 0.0]);
        assert!(Transfer::parse("z^2/(z-0.5)", 'z')
            .unwrap()
            .impulse_z(3)
            .is_none());
    }

    #[test]
    fn continuous_impulse_response_from_residues() {
        // (s+2)/((s+3)(s+1)) → h(t) = ½e^−3t + ½e^−t
        let h = Transfer::parse("(s+2)/((s+3)(s+1))", 's').unwrap();
        let (v, direct) = h.impulse_s(&[0.0, 1.0]).unwrap();
        assert!((v[0] - 1.0).abs() < 1e-9 && direct == 0.0);
        let want = 0.5 * (-3.0f64).exp() + 0.5 * (-1.0f64).exp();
        assert!((v[1] - want).abs() < 1e-9);
        // A double pole: 1/(s+1)^2 → t e^−t
        let d = Transfer::parse("1/(s+1)^2", 's').unwrap();
        let (v, _) = d.impulse_s(&[2.0]).unwrap();
        assert!((v[0] - 2.0 * (-2.0f64).exp()).abs() < 1e-3);
    }
}
