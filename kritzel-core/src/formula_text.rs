//! Formula typesetting for the formula boxes (2026-12-17, typeset since 2026-12-20). The user called the earlier
//! text with raised exponents ugly: fractions, integrals and sums should look like an exercise sheet. Later the
//! same formulas are to appear in the user's own handwriting.
//!
//! A formula as the boxes write it is parsed into a tree ([`Node`]): `b_n = 2/(nπ)`, `e^(−jπ/4)`, `x₁(k·T_s)`,
//! `∫_{0}^{2} x₁ dt`, `Σ_{n=1}^{N} b_n` and `√(2)`. [`typeset`] lays the tree out into [`Item`]s:
//! - text runs at a size and baseline;
//! - fraction bars;
//! - stretchable symbols (∫, Σ, ∏, √, tall brackets) as boxes.
//!
//! The layout asks a [`Metrics`] only for the width of a text run, so one layout serves every look:
//! - the app font today;
//! - recorded handwriting glyphs later (`diagram::Glyphs` implements [`Metrics`]).
//!
//! A renderer draws text with its own glyphs. It draws a symbol box either with its own symbol (a recorded ∫) or
//! with the default strokes of [`strokes`].
//!
//! Plain text conventions: `*` → `·`, a minus sign for `-`, `pi` → `π`, `sqrt(…)` → `√`, `<=` → `≤`.
//! A slash between short operands becomes a fraction (`1/T_s`, `2/(nπ)`); a slash between words stays a slash.
//! Pure computation, run on change only: the desktop caches the layout per text and size.

/// The letter or digit a subscript character stands for (`ₙ` → `n`, `₁` → `1`); `None` for every other character.
pub fn lowered(c: char) -> Option<char> {
    match c {
        '₀'..='₉' => char::from_u32(c as u32 - '₀' as u32 + '0' as u32),
        _ => subscript_base(c),
    }
}

/// The letter a subscript letter stands for (`ₙ` → `n`); `None` for every other character, subscript digits
/// included.
pub fn subscript_base(c: char) -> Option<char> {
    Some(match c {
        'ₐ' => 'a',
        'ₑ' => 'e',
        'ₒ' => 'o',
        'ₓ' => 'x',
        'ₕ' => 'h',
        'ₖ' => 'k',
        'ₗ' => 'l',
        'ₘ' => 'm',
        'ₙ' => 'n',
        'ₚ' => 'p',
        'ₛ' => 's',
        'ₜ' => 't',
        'ᵢ' => 'i',
        'ⱼ' => 'j',
        _ => return None,
    })
}

/// The character a superscript character stands for (`²` → `2`, `⁻` → `−`); `None` for every other character.
pub fn raised(c: char) -> Option<char> {
    Some(match c {
        '⁰' => '0',
        '¹' => '1',
        '²' => '2',
        '³' => '3',
        '⁴' => '4',
        '⁵' => '5',
        '⁶' => '6',
        '⁷' => '7',
        '⁸' => '8',
        '⁹' => '9',
        '⁺' => '+',
        '⁻' => '−',
        'ⁿ' => 'n',
        'ⁱ' => 'i',
        _ => return None,
    })
}

/// A formula as a tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// Operators, spaces and punctuation.
    Text(String),
    /// A name or a number (`x`, `T`, `0,5`, `jω`): what scripts and fractions attach to.
    Ident(String),
    /// Several nodes side by side (a `{…}` group, a call `x₁(t)`).
    Row(Vec<Node>),
    /// A base with a subscript, a superscript or both (`T_s`, `e^(−t)`, `x₁²`).
    Scripts {
        base: Box<Node>,
        sub: Option<Box<Node>>,
        sup: Option<Box<Node>>,
    },
    /// Numerator over denominator.
    Frac(Box<Node>, Box<Node>),
    Sqrt(Box<Node>),
    /// ∫, Σ or ∏ with optional limits.
    BigOp {
        op: char,
        lower: Option<Box<Node>>,
        upper: Option<Box<Node>>,
    },
    /// Brackets around a part; they grow with it (`(1/T)`, `[…]`, `|…|`).
    Fence {
        open: char,
        inner: Box<Node>,
        close: char,
    },
}

/// Parses a formula as the boxes write it into a tree.
pub fn parse(text: &str) -> Node {
    let mut p = Parser {
        c: text.chars().collect(),
        i: 0,
        script: false,
    };
    Node::Row(p.row(None))
}

struct Parser {
    c: Vec<char>,
    i: usize,
    /// Inside an exponent, subscript or limit: a slash stays a slash.
    script: bool,
}

fn is_big_op(c: char) -> bool {
    matches!(c, '∫' | '∮' | '∑' | 'Σ' | '∏')
}

/// A character of a name or number (not a script character, which attaches to the name before it).
fn is_word(c: char) -> bool {
    (c.is_alphanumeric() || c == '′')
        && lowered(c).is_none()
        && raised(c).is_none()
        && !is_big_op(c)
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn peek_at(&self, k: usize) -> Option<char> {
        self.c.get(self.i + k).copied()
    }

    /// Nodes up to `until` (not consumed) or the end.
    fn row(&mut self, until: Option<char>) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        while let Some(ch) = self.peek() {
            if Some(ch) == until {
                break;
            }
            // A stray closing bracket of a cut formula stays text.
            if matches!(ch, ')' | ']' | '}') {
                self.i += 1;
                push_text(&mut out, &ch.to_string());
                continue;
            }
            if let Some(atom) = self.atom() {
                out.push(atom);
                continue;
            }
            self.i += 1;
            let text = match ch {
                '*' => "·".to_owned(),
                '<' if self.peek() == Some('=') => {
                    self.i += 1;
                    "≤".to_owned()
                }
                '>' if self.peek() == Some('=') => {
                    self.i += 1;
                    "≥".to_owned()
                }
                '-' => {
                    // A hyphen inside a word (`Phasen-Gang`) stays one; everywhere else it is a minus sign.
                    let word_before = matches!(out.last(), Some(Node::Ident(w)) if w.chars().count() >= 3
                        && w.chars().all(char::is_alphabetic));
                    let letter_after = self.peek().is_some_and(char::is_alphabetic);
                    if word_before && letter_after {
                        "-".to_owned()
                    } else {
                        "−".to_owned()
                    }
                }
                _ => ch.to_string(),
            };
            push_text(&mut out, &text);
        }
        out
    }

    /// An operand with its scripts, call brackets and a following fraction; `None` when the next character is an
    /// operator (or nothing).
    fn atom(&mut self) -> Option<Node> {
        let start = self.i;
        let mut node = self.primary()?;
        node = self.postfix(node);
        if !self.script && self.peek() == Some('/') && fraction_part(&node) {
            let back = self.i;
            self.i += 1;
            let den = self.primary().map(|d| self.postfix(d));
            match den {
                Some(den) if fraction_part(&den) => {
                    return Some(Node::Frac(
                        Box::new(unwrap_parens(node)),
                        Box::new(unwrap_parens(den)),
                    ));
                }
                _ => self.i = back,
            }
        }
        if self.i == start {
            None
        } else {
            Some(node)
        }
    }

    /// A name, number, bracket, group, root or big operator, without what follows it.
    fn primary(&mut self) -> Option<Node> {
        let ch = self.peek()?;
        match ch {
            '(' | '[' => {
                self.i += 1;
                let close = if ch == '(' { ')' } else { ']' };
                let inner = self.row(Some(close));
                let closed = self.peek() == Some(close);
                if closed {
                    self.i += 1;
                }
                Some(Node::Fence {
                    open: ch,
                    inner: Box::new(Node::Row(inner)),
                    close: if closed { close } else { ' ' },
                })
            }
            '{' => {
                self.i += 1;
                let inner = self.row(Some('}'));
                if self.peek() == Some('}') {
                    self.i += 1;
                }
                Some(Node::Row(inner))
            }
            '|' => {
                // Absolute value: up to the next bar, else a plain bar.
                let end = self.c[self.i + 1..].iter().position(|&c| c == '|')?;
                if end == 0 {
                    return None;
                }
                self.i += 1;
                let stop = self.i + end;
                let mut inner = Vec::new();
                while self.i < stop {
                    let before = self.i;
                    let mut part = self.row(Some('|'));
                    inner.append(&mut part);
                    if self.i == before {
                        self.i += 1;
                    }
                }
                self.i = stop + 1;
                Some(Node::Fence {
                    open: '|',
                    inner: Box::new(Node::Row(inner)),
                    close: '|',
                })
            }
            '√' => {
                self.i += 1;
                let arg = self.primary().unwrap_or(Node::Text(String::new()));
                Some(Node::Sqrt(Box::new(unwrap_parens(arg))))
            }
            c if is_big_op(c) => {
                self.i += 1;
                let (mut lower, mut upper) = (None, None);
                loop {
                    match self.peek() {
                        Some('_') if lower.is_none() => {
                            self.i += 1;
                            lower = Some(Box::new(self.script_arg()));
                        }
                        Some('^') if upper.is_none() => {
                            self.i += 1;
                            upper = Some(Box::new(self.script_arg()));
                        }
                        Some(c) if lower.is_none() && lowered(c).is_some() => {
                            lower = Some(Box::new(self.script_chars(lowered)));
                        }
                        Some(c) if upper.is_none() && raised(c).is_some() => {
                            upper = Some(Box::new(self.script_chars(raised)));
                        }
                        _ => break,
                    }
                }
                Some(Node::BigOp {
                    op: if c == '∑' { 'Σ' } else { c },
                    lower,
                    upper,
                })
            }
            c if is_word(c) => {
                let mut word = String::new();
                while let Some(c) = self.peek() {
                    let decimal = matches!(c, '.' | ',')
                        && word.chars().last().is_some_and(|l| l.is_ascii_digit())
                        && self.peek_at(1).is_some_and(|n| n.is_ascii_digit());
                    if !(is_word(c) || decimal) {
                        break;
                    }
                    word.push(c);
                    self.i += 1;
                }
                if word == "sqrt" && self.peek() == Some('(') {
                    let arg = self.primary().unwrap_or(Node::Text(String::new()));
                    return Some(Node::Sqrt(Box::new(unwrap_parens(arg))));
                }
                Some(Node::Ident(tidy_word(&word)))
            }
            _ => None,
        }
    }

    /// Scripts and call brackets after an operand: `T_s`, `e^(−t)`, `x₁²`, `x₁(t)`, `(x₁ ∗ x₂)(t)`.
    fn postfix(&mut self, mut node: Node) -> Node {
        loop {
            let (mut sub, mut sup) = (None, None);
            loop {
                match self.peek() {
                    Some('_') if sub.is_none() => {
                        self.i += 1;
                        sub = Some(Box::new(self.script_arg()));
                    }
                    Some('^') if sup.is_none() => {
                        self.i += 1;
                        sup = Some(Box::new(self.script_arg()));
                    }
                    Some(c) if sub.is_none() && lowered(c).is_some() => {
                        sub = Some(Box::new(self.script_chars(lowered)));
                    }
                    Some(c) if sup.is_none() && raised(c).is_some() => {
                        sup = Some(Box::new(self.script_chars(raised)));
                    }
                    _ => break,
                }
            }
            if sub.is_some() || sup.is_some() {
                node = Node::Scripts {
                    base: Box::new(node),
                    sub,
                    sup,
                };
                continue;
            }
            // A call: brackets right after a name or bracket belong to it.
            if matches!(self.peek(), Some('(' | '[')) {
                let arg = self.primary().unwrap_or(Node::Text(String::new()));
                node = match node {
                    Node::Row(mut parts) => {
                        parts.push(arg);
                        Node::Row(parts)
                    }
                    other => Node::Row(vec![other, arg]),
                };
                continue;
            }
            return node;
        }
    }

    /// What follows `_` or `^`: a bracketed group (without its brackets), else a signed name or number, else one
    /// character.
    fn script_arg(&mut self) -> Node {
        let was = self.script;
        self.script = true;
        let node = match self.peek() {
            Some(open @ ('(' | '{')) => {
                self.i += 1;
                let close = if open == '(' { ')' } else { '}' };
                let inner = self.row(Some(close));
                if self.peek() == Some(close) {
                    self.i += 1;
                }
                Node::Row(inner)
            }
            Some(c) => {
                let mut parts = Vec::new();
                if matches!(c, '-' | '−' | '+') {
                    self.i += 1;
                    parts.push(Node::Text(if c == '+' { "+".into() } else { "−".into() }));
                }
                match self.primary() {
                    Some(p) => parts.push(p),
                    None if parts.is_empty() => {
                        self.i += 1;
                        parts.push(Node::Text(c.to_string()));
                    }
                    None => {}
                }
                Node::Row(parts)
            }
            None => Node::Row(Vec::new()),
        };
        self.script = was;
        node
    }

    /// A run of subscript (or superscript) characters as the plain text they stand for.
    fn script_chars(&mut self, map: fn(char) -> Option<char>) -> Node {
        let mut s = String::new();
        while let Some(c) = self.peek().and_then(map) {
            s.push(c);
            self.i += 1;
        }
        Node::Ident(s)
    }
}

fn push_text(out: &mut Vec<Node>, text: &str) {
    if let Some(Node::Text(last)) = out.last_mut() {
        last.push_str(text);
    } else {
        out.push(Node::Text(text.to_owned()));
    }
}

/// `pi` → `π` where it stands alone (`2pi`, `pi`), not inside a word (`Spitze`).
fn tidy_word(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let mut out = String::with_capacity(word.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let group: String = chars[start..i].iter().collect();
            out.push_str(if group == "pi" { "π" } else { &group });
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Whether an operand may stand above or below a fraction bar: a number, a short name (`T`, `nπ`), a bracket, a
/// call or a root. A word (`dB/Dekade`, `Pol/Nullstelle`) keeps its slash.
fn fraction_part(node: &Node) -> bool {
    match node {
        Node::Ident(w) => {
            w.chars()
                .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
                || w.chars().count() <= 3
        }
        Node::Scripts { base, .. } => fraction_part(base),
        Node::Fence { .. } | Node::Row(_) | Node::Sqrt(_) | Node::Frac(..) => true,
        _ => false,
    }
}

/// The inside of round brackets that only group (`2/(nπ)` → nπ under the bar).
fn unwrap_parens(node: Node) -> Node {
    match node {
        Node::Fence {
            open: '(',
            inner,
            close: ')' | ' ',
        } => *inner,
        other => other,
    }
}

/// Text widths, the only thing the layout asks of a font or a handwriting.
pub trait Metrics {
    /// The advance width of `text` at font size `size`.
    fn width(&mut self, text: &str, size: f32) -> f32;
}

/// A piece of a laid out formula. Coordinates in the units of the size, x to the right, y down, the formula's
/// baseline at y = 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Text whose baseline starts at (x, y).
    Text {
        text: String,
        x: f32,
        y: f32,
        size: f32,
    },
    /// A fraction bar or the bar over a root.
    Rule {
        x0: f32,
        x1: f32,
        y: f32,
        width: f32,
    },
    /// A symbol stretched into a box (∫, Σ, ∏, √, a tall bracket): a handwriting draws its own symbol there, the
    /// app font the default [`strokes`] with pen width `width`.
    Symbol {
        c: char,
        x: f32,
        top: f32,
        w: f32,
        h: f32,
        width: f32,
    },
}

/// A laid out formula: its pieces and its box around the baseline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub items: Vec<Item>,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Layout {
    fn shifted(mut self, dx: f32, dy: f32) -> Vec<Item> {
        for it in &mut self.items {
            match it {
                Item::Text { x, y, .. } => {
                    *x += dx;
                    *y += dy;
                }
                Item::Rule { x0, x1, y, .. } => {
                    *x0 += dx;
                    *x1 += dx;
                    *y += dy;
                }
                Item::Symbol { x, top, .. } => {
                    *x += dx;
                    *top += dy;
                }
            }
        }
        self.items
    }
}

/// Typesets `text` at font size `size`.
pub fn typeset(text: &str, size: f32, m: &mut dyn Metrics) -> Layout {
    let mut t = Typesetter { m, root: size };
    t.node(&parse(text), size)
}

/// Height of the text above and below the baseline, in sizes.
const ASCENT: f32 = 0.74;
const DESCENT: f32 = 0.22;
/// Height of the fraction bar and of the middle of ∫ and Σ above the baseline (the math axis).
const AXIS: f32 = 0.27;

struct Typesetter<'a> {
    m: &'a mut dyn Metrics,
    root: f32,
}

impl Typesetter<'_> {
    fn script_size(&self, s: f32) -> f32 {
        (s * 0.7).max(self.root * 0.5)
    }

    fn text(&mut self, text: &str, s: f32) -> Layout {
        if text.is_empty() {
            return Layout::default();
        }
        Layout {
            width: self.m.width(text, s),
            ascent: ASCENT * s,
            descent: DESCENT * s,
            items: vec![Item::Text {
                text: text.to_owned(),
                x: 0.0,
                y: 0.0,
                size: s,
            }],
        }
    }

    /// Boxes side by side on one baseline; neighbouring plain text goes into one run.
    fn row(&mut self, nodes: &[Node], s: f32) -> Layout {
        let mut out = Layout::default();
        let mut run = String::new();
        let mut flat: Vec<&Node> = Vec::new();
        flatten(nodes, &mut flat);
        for node in flat {
            match node {
                Node::Text(t) | Node::Ident(t) => run.push_str(t),
                other => {
                    let text = std::mem::take(&mut run);
                    let l = self.text(&text, s);
                    append(&mut out, l);
                    let l = self.node(other, s);
                    append(&mut out, l);
                }
            }
        }
        let l = self.text(&run, s);
        append(&mut out, l);
        out
    }

    fn node(&mut self, node: &Node, s: f32) -> Layout {
        match node {
            Node::Text(t) | Node::Ident(t) => self.text(t, s),
            Node::Row(nodes) => self.row(nodes, s),
            Node::Scripts { base, sub, sup } => {
                let mut out = self.node(base, s);
                let ss = self.script_size(s);
                let x = out.width + 0.04 * s;
                let mut w = 0.0_f32;
                if let Some(sup) = sup {
                    let l = self.node(sup, ss);
                    let raise = (0.4 * s).max(out.ascent - 0.32 * s);
                    out.ascent = out.ascent.max(raise + l.ascent);
                    w = w.max(l.width);
                    out.items.extend(l.shifted(x, -raise));
                }
                if let Some(sub) = sub {
                    let l = self.node(sub, ss);
                    let drop = (0.2 * s).max(out.descent - 0.1 * s);
                    out.descent = out.descent.max(drop + l.descent);
                    w = w.max(l.width);
                    out.items.extend(l.shifted(x, drop));
                }
                out.width = x + w + 0.04 * s;
                out
            }
            Node::Frac(num, den) => {
                let fs = (s * 0.85).max(self.root * 0.55);
                let n = self.node(num, fs);
                let d = self.node(den, fs);
                let pad = 0.12 * s;
                let w = n.width.max(d.width) + 2.0 * pad;
                let bar = 0.06 * s;
                let gap = 0.12 * s;
                let axis = AXIS * s;
                let n_base = -axis - bar / 2.0 - gap - n.descent;
                let d_base = -axis + bar / 2.0 + gap + d.ascent;
                let ascent = -n_base + n.ascent;
                let descent = d_base + d.descent;
                let (nw, dw) = (n.width, d.width);
                let mut items = n.shifted((w - nw) / 2.0, n_base);
                items.extend(d.shifted((w - dw) / 2.0, d_base));
                items.push(Item::Rule {
                    x0: pad * 0.4,
                    x1: w - pad * 0.4,
                    y: -axis,
                    width: bar,
                });
                Layout {
                    items,
                    width: w,
                    ascent,
                    descent,
                }
            }
            Node::Sqrt(inner) => {
                let i = self.node(inner, s);
                let pen = 0.06 * s;
                let over = 0.12 * s;
                let top = -(i.ascent + over);
                let rw = 0.55 * s;
                let (iw, ia, id) = (i.width, i.ascent, i.descent);
                let mut items = i.shifted(rw + 0.06 * s, 0.0);
                let end = rw + 0.06 * s + iw + 0.06 * s;
                items.push(Item::Symbol {
                    c: '√',
                    x: 0.0,
                    top,
                    w: rw,
                    h: ia + over + id,
                    width: pen,
                });
                items.push(Item::Rule {
                    x0: rw,
                    x1: end,
                    y: top,
                    width: pen,
                });
                Layout {
                    items,
                    width: end + 0.04 * s,
                    ascent: -top + pen,
                    descent: id,
                }
            }
            Node::BigOp { op, lower, upper } => {
                self.big_op(*op, lower.as_deref(), upper.as_deref(), s)
            }
            Node::Fence { open, inner, close } => {
                let i = self.node(inner, s);
                let tall = i.ascent > 0.95 * s || i.descent > 0.4 * s;
                if !tall {
                    let mut parts = vec![Node::Text(open.to_string())];
                    parts.push((**inner).clone());
                    if *close != ' ' {
                        parts.push(Node::Text(close.to_string()));
                    }
                    return self.row(&parts, s);
                }
                let extra = 0.06 * s;
                let top = -(i.ascent + extra);
                let h = i.ascent + i.descent + 2.0 * extra;
                let dw = if *open == '|' { 0.2 * s } else { 0.32 * s };
                let pen = 0.06 * s;
                let (iw, ia, id) = (i.width, i.ascent, i.descent);
                let mut items = vec![Item::Symbol {
                    c: *open,
                    x: 0.0,
                    top,
                    w: dw,
                    h,
                    width: pen,
                }];
                items.extend(i.shifted(dw + 0.05 * s, 0.0));
                let mut width = dw + 0.05 * s + iw + 0.05 * s;
                if *close != ' ' {
                    items.push(Item::Symbol {
                        c: *close,
                        x: width,
                        top,
                        w: dw,
                        h,
                        width: pen,
                    });
                    width += dw;
                }
                Layout {
                    items,
                    width: width + 0.04 * s,
                    ascent: ia + extra,
                    descent: id + extra,
                }
            }
        }
    }

    /// ∫ with its limits at the right; Σ and ∏ with theirs below and above.
    fn big_op(&mut self, op: char, lower: Option<&Node>, upper: Option<&Node>, s: f32) -> Layout {
        let ls = self.script_size(s);
        let axis = AXIS * s;
        let lo = lower.map(|n| self.node(n, ls));
        let up = upper.map(|n| self.node(n, ls));
        if matches!(op, '∫' | '∮') {
            let (w, h) = (0.42 * s, 1.5 * s);
            let top = -axis - h / 2.0;
            let bottom = top + h;
            let mut items = vec![Item::Symbol {
                c: op,
                x: 0.0,
                top,
                w,
                h,
                width: 0.075 * s,
            }];
            let mut width = w;
            let (mut ascent, mut descent) = (-top, bottom);
            // Clear of the hooks: a limit that touches one reads as part of the sign.
            let (right, foot) = (w + 0.12 * s, w * 0.62 + 0.12 * s);
            if let Some(u) = up {
                let base = top + u.ascent * 0.72;
                ascent = ascent.max(-base + u.ascent);
                width = width.max(right + u.width);
                items.extend(u.shifted(right, base));
            }
            if let Some(l) = lo {
                let base = bottom + l.ascent * 0.12;
                descent = descent.max(base + l.descent);
                width = width.max(foot + l.width);
                items.extend(l.shifted(foot, base));
            }
            return Layout {
                items,
                width: width + 0.14 * s,
                ascent,
                descent,
            };
        }
        let (w, h) = (0.92 * s, 1.3 * s);
        let width = w
            .max(lo.as_ref().map_or(0.0, |l| l.width))
            .max(up.as_ref().map_or(0.0, |u| u.width));
        let top = -axis - h / 2.0;
        let bottom = top + h;
        let mut items = vec![Item::Symbol {
            c: op,
            x: (width - w) / 2.0,
            top,
            w,
            h,
            width: 0.065 * s,
        }];
        let (mut ascent, mut descent) = (-top, bottom);
        if let Some(u) = up {
            let base = top - 0.1 * s - u.descent;
            ascent = -base + u.ascent;
            let uw = u.width;
            items.extend(u.shifted((width - uw) / 2.0, base));
        }
        if let Some(l) = lo {
            let base = bottom + 0.1 * s + l.ascent;
            descent = base + l.descent;
            let lw = l.width;
            items.extend(l.shifted((width - lw) / 2.0, base));
        }
        Layout {
            items,
            width: width + 0.16 * s,
            ascent,
            descent,
        }
    }
}

/// Rows inside rows spliced into one list, so neighbouring text joins into one run.
fn flatten<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
    for n in nodes {
        match n {
            Node::Row(inner) => flatten(inner, out),
            other => out.push(other),
        }
    }
}

fn append(out: &mut Layout, l: Layout) {
    if l.items.is_empty() && l.width == 0.0 {
        return;
    }
    let x = out.width;
    out.width += l.width;
    out.ascent = out.ascent.max(l.ascent);
    out.descent = out.descent.max(l.descent);
    out.items.extend(l.shifted(x, 0.0));
}

/// The default strokes of a stretchable symbol, in a unit box (x to the right, y down, both 0 … 1): what the app
/// font draws for ∫, Σ, ∏, √ and tall brackets. A handwriting replaces them with its recorded symbol.
pub fn strokes(c: char) -> Vec<Vec<[f32; 2]>> {
    fn cubic(p: [[f32; 2]; 4], out: &mut Vec<[f32; 2]>) {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let x = w[0] * p[0][0] + w[1] * p[1][0] + w[2] * p[2][0] + w[3] * p[3][0];
            let y = w[0] * p[0][1] + w[1] * p[1][1] + w[2] * p[2][1] + w[3] * p[3][1];
            if out.last() != Some(&[x, y]) {
                out.push([x, y]);
            }
        }
    }
    let arc = |left: bool| -> Vec<[f32; 2]> {
        (0..=16)
            .map(|i| {
                let y = i as f32 / 16.0;
                let bulge = 0.72 * (std::f32::consts::PI * y).sin();
                [if left { 0.88 - bulge } else { 0.12 + bulge }, y]
            })
            .collect()
    };
    match c {
        '∫' | '∮' => {
            let mut line = Vec::new();
            cubic(
                [[0.96, 0.1], [0.9, -0.04], [0.68, -0.03], [0.6, 0.2]],
                &mut line,
            );
            cubic(
                [[0.6, 0.2], [0.55, 0.42], [0.45, 0.58], [0.4, 0.8]],
                &mut line,
            );
            cubic(
                [[0.4, 0.8], [0.32, 1.03], [0.1, 1.04], [0.04, 0.9]],
                &mut line,
            );
            let mut out = vec![line];
            if c == '∮' {
                let ring = (0..=16)
                    .map(|i| {
                        let a = i as f32 / 16.0 * std::f32::consts::TAU;
                        [0.5 + 0.3 * a.cos(), 0.5 + 0.12 * a.sin()]
                    })
                    .collect();
                out.push(ring);
            }
            out
        }
        'Σ' | '∑' => vec![vec![
            [0.98, 0.16],
            [0.94, 0.0],
            [0.04, 0.0],
            [0.52, 0.5],
            [0.04, 1.0],
            [0.94, 1.0],
            [0.98, 0.84],
        ]],
        '∏' => vec![
            vec![[0.0, 0.0], [1.0, 0.0]],
            vec![[0.18, 0.0], [0.18, 1.0]],
            vec![[0.82, 0.0], [0.82, 1.0]],
        ],
        '√' => vec![vec![[0.0, 0.62], [0.16, 0.54], [0.42, 1.0], [1.0, 0.0]]],
        '(' => vec![arc(true)],
        ')' => vec![arc(false)],
        '[' => vec![vec![[0.85, 0.0], [0.25, 0.0], [0.25, 1.0], [0.85, 1.0]]],
        ']' => vec![vec![[0.15, 0.0], [0.75, 0.0], [0.75, 1.0], [0.15, 1.0]]],
        '|' => vec![vec![[0.5, 0.0], [0.5, 1.0]]],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree as a short text: `{a/b}` a fraction, `x_[s]` a subscript, `x^[2]` a superscript, `√[…]`, `∫(lo,up)`.
    fn show(text: &str) -> String {
        fn s(n: &Node) -> String {
            match n {
                Node::Text(t) | Node::Ident(t) => t.clone(),
                Node::Row(v) => v.iter().map(s).collect(),
                Node::Scripts { base, sub, sup } => {
                    let mut out = s(base);
                    if let Some(b) = sub {
                        out += &format!("_[{}]", s(b));
                    }
                    if let Some(p) = sup {
                        out += &format!("^[{}]", s(p));
                    }
                    out
                }
                Node::Frac(a, b) => format!("{{{}/{}}}", s(a), s(b)),
                Node::Sqrt(a) => format!("√[{}]", s(a)),
                Node::BigOp { op, lower, upper } => format!(
                    "{op}({},{})",
                    lower.as_deref().map(s).unwrap_or_default(),
                    upper.as_deref().map(s).unwrap_or_default()
                ),
                Node::Fence { open, inner, close } => format!("{open}{}{close}", s(inner)),
            }
        }
        s(&parse(text))
    }

    #[test]
    fn exponents_are_raised_and_symbols_tidied() {
        assert_eq!(show("1.5·e^(-t)"), "1.5·e^[−t]");
        assert_eq!(show("2*sin(pi*t)"), "2·sin(π·t)");
        assert_eq!(show("e^(-(t-1)/2)"), "e^[−(t−1)/2]");
        assert_eq!(show("plain"), "plain");
        assert_eq!(show("x₁²"), "x_[1]^[2]");
        assert_eq!(show("s^-1"), "s^[−1]");
    }

    #[test]
    fn short_operands_around_a_slash_make_a_fraction_words_keep_it() {
        assert_eq!(show("b_n = 2/(nπ)"), "b_[n] = {2/nπ}");
        assert_eq!(show("f_s = 1/T_s = 0,625"), "f_[s] = {1/T_[s]} = 0,625");
        assert_eq!(
            show("10^3*s/(s^2+100s+10^6)"),
            "10^[3]·{s/s^[2]+100s+10^[6]}"
        );
        assert_eq!(show("1/(1-0.5z^-1)"), "{1/1−0.5z^[−1]}");
        assert_eq!(show("20 dB/Dekade"), "20 dB/Dekade");
        assert_eq!(show("x₁(t)/2"), "{x_[1](t)/2}");
        // In an exponent the slash stays inline.
        assert_eq!(show("e^(−jπ/4)"), "e^[−jπ/4]");
    }

    #[test]
    fn big_operators_take_their_limits_and_roots_their_argument() {
        assert_eq!(show("∫_{0}^{2} x₁ dt"), "∫(0,2) x_[1] dt");
        assert_eq!(show("Σ_{n=1}^{N} b_n"), "Σ(n=1,N) b_[n]");
        assert_eq!(show("Σ x₁[i]"), "Σ(,) x_[1][i]");
        assert_eq!(show("sqrt(2)·√(1/2)"), "√[2]·√[{1/2}]");
        assert_eq!(show("|f₀ − f_s|"), "|f_[0] − f_[s]|");
        assert_eq!(show("Spitze pi"), "Spitze π");
        assert_eq!(show("Phasen-Gang 3-2"), "Phasen-Gang 3−2");
    }

    #[test]
    fn a_cut_formula_still_parses() {
        assert_eq!(show("H(s) = 1/(s + 2…"), "H(s) = {1/s + 2…}");
        assert_eq!(show("a)"), "a)");
    }

    struct Mono;
    impl Metrics for Mono {
        fn width(&mut self, text: &str, size: f32) -> f32 {
            text.chars().count() as f32 * 0.5 * size
        }
    }

    #[test]
    fn a_fraction_stands_on_the_axis_with_the_numerator_above() {
        let l = typeset("1/T", 10.0, &mut Mono);
        let ys: Vec<f32> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { y, .. } => Some(*y),
                _ => None,
            })
            .collect();
        let bar = l.items.iter().find_map(|i| match i {
            Item::Rule { y, .. } => Some(*y),
            _ => None,
        });
        assert_eq!(ys.len(), 2);
        let bar = bar.unwrap();
        assert!(ys[0] < bar && ys[1] > bar, "{ys:?} around {bar}");
        assert!(
            l.ascent > 10.0 && l.descent > 3.0,
            "taller than a line of text"
        );
        // Plain text is one run.
        let plain = typeset("x = 2·t", 10.0, &mut Mono);
        assert_eq!(plain.items.len(), 1);
        assert!((plain.width - 35.0).abs() < 1e-3);
    }

    #[test]
    fn an_integral_and_a_sum_are_symbols_a_handwriting_can_replace() {
        let l = typeset("∫_{0}^{2} x dt + Σ_{n=1}^{N} b_n", 10.0, &mut Mono);
        let symbols: Vec<char> = l
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Symbol { c, .. } => Some(*c),
                _ => None,
            })
            .collect();
        assert_eq!(symbols, ['∫', 'Σ']);
        assert!(!strokes('∫').is_empty() && !strokes('Σ').is_empty());
        // A tall bracket around a fraction grows, a plain one stays text.
        let tall = typeset("(1/T)·x", 10.0, &mut Mono);
        assert!(tall
            .items
            .iter()
            .any(|i| matches!(i, Item::Symbol { c: '(', .. })));
        let flat = typeset("(t)", 10.0, &mut Mono);
        assert_eq!(flat.items.len(), 1);
    }
}
