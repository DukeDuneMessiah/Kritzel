//! Formulas for reading (2026-12-17): the plain text of a signal formula or a typed transfer function
//! (`1.5·e^(−t)`, `10^3*s/(s^2+100s+10^6)`) as runs of normal text and superscripts, with `·` for products, `π` for
//! `pi`, `√` for `sqrt` and a real minus sign, so the formula boxes beside a chart look like the exercise sheets.
//! Pure text, run on change only.

/// A piece of a formula: its text and whether it is raised (an exponent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub sup: bool,
}

fn push(out: &mut Vec<Run>, text: &str, sup: bool) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if last.sup == sup => last.text.push_str(text),
        _ => out.push(Run {
            text: text.to_owned(),
            sup,
        }),
    }
}

/// Symbols as they are read: `*` → `·`, `-` → `−`, `pi` → `π`, `sqrt` → `√`.
fn tidy(text: &str) -> String {
    let mut s = text
        .replace("sqrt", "√")
        .replace("pi", "π")
        .replace('*', "·")
        .replace("<=", "≤")
        .replace(">=", "≥");
    // A hyphen between operands is a minus sign.
    s = s.replace('-', "−");
    s
}

/// Splits `text` into normal and raised runs: `a^b` raises `b`, `a^(b+c)` raises `b+c` (without the brackets),
/// `a^-2` raises `−2`. Nested exponents stay raised once.
pub fn runs(text: &str) -> Vec<Run> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '^' {
            plain.push(chars[i]);
            i += 1;
            continue;
        }
        push(&mut out, &tidy(&plain), false);
        plain.clear();
        i += 1;
        let mut exp = String::new();
        if chars.get(i) == Some(&'(') {
            let mut depth = 0;
            i += 1;
            while i < chars.len() {
                match chars[i] {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        i += 1;
                        break;
                    }
                    ')' => depth -= 1,
                    _ => {}
                }
                exp.push(chars[i]);
                i += 1;
            }
        } else {
            if matches!(chars.get(i), Some('-' | '−' | '+')) {
                exp.push(chars[i]);
                i += 1;
            }
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '.' | ',')) {
                exp.push(chars[i]);
                i += 1;
            }
        }
        push(&mut out, &tidy(&exp.replace('^', "")), true);
    }
    push(&mut out, &tidy(&plain), false);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(text: &str) -> String {
        runs(text)
            .into_iter()
            .map(|r| {
                if r.sup {
                    format!("[{}]", r.text)
                } else {
                    r.text
                }
            })
            .collect()
    }

    #[test]
    fn exponents_are_raised_and_symbols_tidied() {
        assert_eq!(show("1.5·e^(-t)"), "1.5·e[−t]");
        assert_eq!(show("10^3*s/(s^2+100s+10^6)"), "10[3]·s/(s[2]+100s+10[6])");
        assert_eq!(show("1/(1-0.5z^-1)"), "1/(1−0.5z[−1])");
        assert_eq!(show("2*sin(pi*t)"), "2·sin(π·t)");
        assert_eq!(show("e^(-(t-1)/2)"), "e[−(t−1)/2]");
        assert_eq!(show("plain"), "plain");
    }
}
