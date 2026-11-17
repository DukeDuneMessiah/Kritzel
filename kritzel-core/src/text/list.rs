//! List paragraphs: level (3 spaces per level), list markers and numbering styles.
//! Lists are ordinary characters in the text so they stay readable everywhere (also on the tablet without formatting).

/// One list level = 3 spaces.
pub const INDENT: &str = "   ";
/// Bullet per level, then starting over.
pub const BULLETS: [char; 3] = ['•', '◦', '▪'];
const ARROW: char = '→';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Arrow,
    Num,
    /// a. b. c.
    Alpha,
    /// A. B. C.
    AlphaUpper,
    /// i. ii. iii.
    Roman,
    /// I. II. III.
    RomanUpper,
}

/// A parsed paragraph. `indent` and `head` count characters (all list markers are single characters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Para {
    pub level: usize,
    /// Leading spaces.
    pub indent: usize,
    pub kind: Option<ListKind>,
    /// Length of the prefix: indent + marker + space; 0 without a list.
    pub head: usize,
    /// Value of the marker (number, letter a = 1, Roman); 1 for bullets/arrows, 0 without a list.
    pub value: u32,
}

const ROMAN: [(u32, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];

pub fn to_roman(mut n: u32) -> String {
    let mut s = String::new();
    for (v, r) in ROMAN {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// Parses a Roman numeral; 0 if it is not a valid (canonical) one.
pub fn from_roman(s: &str) -> u32 {
    let t = s.to_ascii_lowercase();
    if t.is_empty() || !t.chars().all(|c| "mdclxvi".contains(c)) {
        return 0;
    }
    let (mut n, mut i) = (0, 0);
    for (v, r) in ROMAN {
        while t[i..].starts_with(r) {
            n += v;
            i += r.len();
        }
    }
    if i == t.len() && to_roman(n) == t {
        n
    } else {
        0
    }
}

/// 1 → a, 26 → z, 27 → aa.
pub fn to_alpha(mut n: u32) -> String {
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    s.reverse();
    String::from_utf8(s).expect("ASCII")
}

/// a → 1, aa → 27; 0 for everything else.
pub fn from_alpha(s: &str) -> u32 {
    let mut n: u32 = 0;
    for ch in s.chars() {
        let c = ch.to_ascii_lowercase();
        if !c.is_ascii_lowercase() {
            return 0;
        }
        n = n
            .saturating_mul(26)
            .saturating_add(c as u32 - 'a' as u32 + 1);
    }
    n
}

pub fn marker_for(kind: ListKind, value: u32, level: usize) -> String {
    match kind {
        ListKind::Bullet => BULLETS[level % BULLETS.len()].to_string(),
        ListKind::Arrow => ARROW.to_string(),
        ListKind::Num => format!("{value}."),
        ListKind::Alpha => format!("{}.", to_alpha(value)),
        ListKind::AlphaUpper => format!("{}.", to_alpha(value).to_ascii_uppercase()),
        ListKind::Roman => format!("{}.", to_roman(value)),
        ListKind::RomanUpper => format!("{}.", to_roman(value).to_ascii_uppercase()),
    }
}

/// List marker at the start of a line: spaces, then `•`/`◦`/`▪`/`→`, 1–4 digits + `.` or 1–6 letters + `.`,
/// then a space. Returns (indent, marker without spaces).
fn marker(line: &str) -> Option<(usize, &str)> {
    let ind = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[ind..];
    let first = rest.chars().next()?;
    let mk_len = if BULLETS.contains(&first) || first == ARROW {
        first.len_utf8()
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        let n = if (1..=4).contains(&digits) {
            digits
        } else if digits == 0 && (1..=6).contains(&letters) {
            letters
        } else {
            return None;
        };
        if rest.as_bytes().get(n) != Some(&b'.') {
            return None;
        }
        n + 1
    };
    (rest[mk_len..].starts_with(' ')).then(|| (ind, &rest[..mk_len]))
}

/// Parses a paragraph. Single letters like "i." / "v." / "c." are ambiguous: `prev` (kind of the previous entry
/// on the same level) decides; without a predecessor "i."/"I." count as Roman (list start), others as letters.
pub fn parse_para(line: &str, prev: Option<ListKind>) -> Para {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    let none = |level, indent| Para {
        level,
        indent,
        kind: None,
        head: 0,
        value: 0,
    };
    let Some((ind, mk)) = marker(line) else {
        return none(spaces / INDENT.len(), spaces);
    };
    let level = ind / INDENT.len();
    let head = ind + mk.chars().count() + 1;
    let found = |kind, value| Para {
        level,
        indent: ind,
        kind: Some(kind),
        head,
        value,
    };
    let first = mk.chars().next().expect("Zeichen vorhanden");
    if BULLETS.contains(&first) {
        return found(ListKind::Bullet, 1);
    }
    if first == ARROW {
        return found(ListKind::Arrow, 1);
    }
    let word = &mk[..mk.len() - 1];
    if word.bytes().all(|b| b.is_ascii_digit()) {
        return found(ListKind::Num, word.parse().unwrap_or(0));
    }
    let (up, lo) = (
        word == word.to_ascii_uppercase(),
        word == word.to_ascii_lowercase(),
    );
    if !up && !lo {
        return none(level, ind);
    }
    let rv = from_roman(word);
    let av = if word.len() == 1 { from_alpha(word) } else { 0 };
    let (roman, alpha) = if up {
        (ListKind::RomanUpper, ListKind::AlphaUpper)
    } else {
        (ListKind::Roman, ListKind::Alpha)
    };
    match (rv, av) {
        (0, 0) => none(level, ind),
        (r, 0) => found(roman, r),
        (0, a) => found(alpha, a),
        (r, _) if prev == Some(roman) => found(roman, r),
        (_, a) if prev == Some(alpha) => found(alpha, a),
        (1, _) => found(roman, 1),
        (_, a) => found(alpha, a),
    }
}

/// All paragraphs of a text with resolved list kind (predecessor per level; an empty line ends all lists).
pub fn parse_paras(text: &str) -> Vec<Para> {
    let mut last: Vec<Option<ListKind>> = Vec::new();
    text.split('\n')
        .map(|line| {
            let p0 = parse_para(line, None);
            let p = if p0.kind.is_some() {
                parse_para(line, last.get(p0.level).copied().flatten())
            } else {
                p0
            };
            if p.kind.is_some() {
                if last.len() <= p.level {
                    last.resize(p.level + 1, None);
                }
                last[p.level] = p.kind;
                last.truncate(p.level + 1);
            } else if line.trim().is_empty() {
                last.clear();
            }
            p
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ListKind::*;

    fn k(s: &str) -> (Option<ListKind>, usize, u32) {
        let p = parse_para(s, None);
        (p.kind, p.level, p.value)
    }

    #[test]
    fn arten_ebenen_werte() {
        assert_eq!(k("• a"), (Some(Bullet), 0, 1));
        assert_eq!(k("   ◦ a"), (Some(Bullet), 1, 1));
        assert_eq!(k("→ a"), (Some(Arrow), 0, 1));
        assert_eq!(k("12. a"), (Some(Num), 0, 12));
        assert_eq!(k("b. a"), (Some(Alpha), 0, 2));
        assert_eq!(k("C. a"), (Some(AlphaUpper), 0, 3));
        assert_eq!(k("iv. a"), (Some(Roman), 0, 4));
        assert_eq!(k("XII. a"), (Some(RomanUpper), 0, 12));
        assert_eq!(k("      i. a"), (Some(Roman), 2, 1));
        assert_eq!(k("Hallo"), (None, 0, 0));
        assert_eq!(k("Ab. x"), (None, 0, 0));
        assert_eq!(k("1.x"), (None, 0, 0));
        assert_eq!(k("12345. x"), (None, 0, 0));
        assert_eq!(parse_para("1. eins", None).head, 3);
        assert_eq!(parse_para("   • x", None).head, 5);
    }

    #[test]
    fn mehrdeutige_buchstaben_nach_vorgaenger() {
        assert_eq!(parse_para("i. a", None).kind, Some(Roman));
        assert_eq!(parse_para("i. a", Some(Alpha)).kind, Some(Alpha));
        assert_eq!(parse_para("i. a", Some(Alpha)).value, 9);
        let ps = parse_paras("g. x\nh. x\ni. x\nI. x\nII. x");
        assert_eq!(
            ps.iter().map(|p| p.kind.unwrap()).collect::<Vec<_>>(),
            [Alpha, Alpha, Alpha, RomanUpper, RomanUpper]
        );
        assert_eq!(
            ps.iter().map(|p| p.value).collect::<Vec<_>>(),
            [7, 8, 9, 1, 2]
        );
    }

    #[test]
    fn zaehlweisen() {
        let r: Vec<_> = [1, 4, 9, 14, 40, 1994].map(to_roman).into();
        assert_eq!(r, ["i", "iv", "ix", "xiv", "xl", "mcmxciv"]);
        assert_eq!(from_roman("mcmxciv"), 1994);
        assert_eq!(from_roman("iiii"), 0);
        assert_eq!(from_roman("abc"), 0);
        let a: Vec<_> = [1, 26, 27, 52].map(to_alpha).into();
        assert_eq!(a, ["a", "z", "aa", "az"]);
        assert_eq!(from_alpha("aa"), 27);
        let b: Vec<_> = (0..4).map(|l| marker_for(Bullet, 1, l)).collect();
        assert_eq!(b, ["•", "◦", "▪", "•"]);
        assert_eq!(marker_for(RomanUpper, 3, 0), "III.");
        assert_eq!(marker_for(AlphaUpper, 2, 0), "B.");
        assert_eq!(marker_for(Arrow, 5, 1), "→");
    }
}
