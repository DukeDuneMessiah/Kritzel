//! Text matching for handwriting search, ported from the legacy Android `InkText.kt`.
//!
//! Normalization never changes the length (one character stays one character). All positions therefore count in
//! characters (`char`), not bytes, and map 1:1 onto the recognized text and the position in the line.

/// Accented character → base letter (Latin-1 and Latin Extended-A), like the NFD decomposition in Android.
fn strip_accent(c: char) -> char {
    const FROM: &str =
        "àáâãåāăąçćĉċčďđèéêëēĕėęěĝğġģĥħìíîïĩīĭįıĵķĺļľŀłñńņňòóôõōŏőŕŗřśŝşšţťŧùúûũūŭůűųŵýÿŷźżž";
    const TO: &str =
        "aaaaaaaacccccddeeeeeeeeegggghhiiiiiiiiijklllllnnnnooooooorrrssssttttuuuuuuuuuwyyyzzz";
    FROM.chars()
        .position(|f| f == c)
        .and_then(|i| TO.chars().nth(i))
        .unwrap_or(c)
}

/// Lowercase, ä/ö/ü → a/o/u, ß → s, accents removed. The character count stays the same.
pub fn norm(s: &str) -> String {
    s.chars()
        .map(|c0| {
            let mut lower = c0.to_lowercase();
            let c = match (lower.next(), lower.next()) {
                (Some(c), None) => c,
                _ => c0,
            };
            match c {
                'ä' => 'a',
                'ö' => 'o',
                'ü' => 'u',
                'ß' => 's',
                c if c.is_ascii() => c,
                c => strip_accent(c),
            }
        })
        .collect()
}

/// Word in a line: start and length in characters of the normalized text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tok {
    pub start: usize,
    pub len: usize,
}

pub fn tokens(norm: &[char]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < norm.len() {
        if norm[i].is_alphanumeric() {
            let start = i;
            while i < norm.len() && norm[i].is_alphanumeric() {
                i += 1;
            }
            out.push(Tok {
                start,
                len: i - start,
            });
        } else {
            i += 1;
        }
    }
    out
}

/// A search word with spelling variants (ae/ue/oe, ss) and whether small typos are allowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QWord {
    pub variants: Vec<Vec<char>>,
    pub fuzzy: bool,
    pub short: bool,
}

/// Splits the input into search words. Empty if it contains nothing usable.
pub fn parse_query(q: &str) -> Vec<QWord> {
    let n: Vec<char> = norm(q).chars().collect();
    tokens(&n)
        .into_iter()
        .map(|t| {
            let base: String = n[t.start..t.start + t.len].iter().collect();
            let d = base
                .replace("ae", "a")
                .replace("oe", "o")
                .replace("ue", "u");
            let mut variants: Vec<String> = vec![
                base.clone(),
                d.clone(),
                base.replace("ss", "s"),
                d.replace("ss", "s"),
            ];
            let mut seen = Vec::new();
            variants.retain(|v| {
                let new = !seen.contains(v);
                seen.push(v.clone());
                new
            });
            QWord {
                variants: variants.iter().map(|v| v.chars().collect()).collect(),
                fuzzy: t.len >= 5,
                short: t.len < 5,
            }
        })
        .collect()
}

fn index_of(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == *needle)
}

/// Occurrences of a search word in a normalized line as (start, length).
/// Short words (under 5 letters) must be at the start of a word, longer ones are also found in the middle of a word.
/// In addition, a distance of at most 1 to a whole word if nothing matches exactly.
pub fn find(norm: &[char], toks: &[Tok], w: &QWord) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for v in &w.variants {
        if v.is_empty() {
            continue;
        }
        let mut from = 0;
        while out.len() < 6 {
            let Some(at) = index_of(norm, v, from) else {
                break;
            };
            from = at + 1;
            if w.short && !toks.iter().any(|t| t.start == at) {
                continue;
            }
            if !out.iter().any(|o| o.0 == at) {
                out.push((at, v.len()));
            }
        }
    }
    if out.is_empty() && w.fuzzy {
        for t in toks {
            let tw = &norm[t.start..t.start + t.len];
            if w.variants.iter().any(|v| within1(tw, v)) {
                out.push((t.start, t.len));
            }
            if out.len() >= 6 {
                break;
            }
        }
    }
    out
}

/// `true` if `a` and `b` are at most one typo (insertion, deletion, substitution) apart.
pub fn within1(a: &[char], b: &[char]) -> bool {
    let (la, lb) = (a.len(), b.len());
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if i == la && i == lb {
        return true;
    }
    match la.cmp(&lb) {
        std::cmp::Ordering::Equal => a[i + 1..] == b[i + 1..],
        std::cmp::Ordering::Greater => a[i + 1..] == b[i..],
        std::cmp::Ordering::Less => a[i..] == b[i + 1..],
    }
}

/// Cleans recognized text. `None` if it looks like garbage (hardly any letters or digits).
pub fn clean(text: Option<&str>) -> Option<String> {
    let t = text?.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() || !t.chars().any(char::is_alphanumeric) {
        return None;
    }
    let good = t
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .count();
    (good as f32 / t.chars().count() as f32 >= 0.5).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn normalization_keeps_the_length() {
        for s in ["Größe Ärger Über", "Café Señor Łódź", "ΑΒΓ ß", "İstanbul"] {
            assert_eq!(norm(s).chars().count(), s.chars().count(), "{s}");
        }
        assert_eq!(norm("Größe Ärger Über Café"), "grose arger uber cafe");
    }

    #[test]
    fn queries_get_variants_and_fuzzy_only_when_long() {
        let q = parse_query("Müller Strasse");
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].variants, vec![chars("muller")]);
        assert!(q[0].fuzzy && !q[0].short);
        assert!(q[1].variants.contains(&chars("strase")));
        let q = parse_query("Auto");
        assert!(q[0].short && !q[0].fuzzy);
        assert_eq!(
            parse_query("Mueller")[0].variants,
            vec![chars("mueller"), chars("muller")]
        );
        assert!(parse_query("  ?! ").is_empty());
    }

    #[test]
    fn short_words_match_at_the_start_long_words_anywhere_or_one_typo() {
        let line = chars(&norm("Das Haus am Hausberg"));
        let toks = tokens(&line);
        let q = parse_query("aus");
        assert!(
            find(&line, &toks, &q[0]).is_empty(),
            "kurz: nur am Wortanfang"
        );
        let q = parse_query("Hau");
        assert_eq!(find(&line, &toks, &q[0]), vec![(4, 3), (12, 3)]);
        let q = parse_query("berg");
        assert!(find(&line, &toks, &q[0]).is_empty());
        let q = parse_query("hausberg");
        assert_eq!(find(&line, &toks, &q[0]), vec![(12, 8)]);
        let q = parse_query("hausbarg");
        assert_eq!(find(&line, &toks, &q[0]), vec![(12, 8)]);
        let q = parse_query("hausbxxg");
        assert!(find(&line, &toks, &q[0]).is_empty());
    }

    #[test]
    fn within_one_edit() {
        let w = |a: &str, b: &str| within1(&chars(a), &chars(b));
        assert!(w("haus", "haus") && w("haus", "hans") && w("haus", "hau") && w("hau", "haus"));
        assert!(!w("haus", "hxxs") && !w("haus", "ha") && w("", "") && w("a", ""));
    }

    #[test]
    fn clean_drops_junk() {
        assert_eq!(clean(Some("  Hallo \n  Welt ")), Some("Hallo Welt".into()));
        assert_eq!(clean(Some("-- ~~ !!")), None);
        assert_eq!(clean(Some("a ~~~~~~~~~~")), None);
        assert_eq!(clean(None), None);
        assert_eq!(clean(Some("   ")), None);
    }
}
