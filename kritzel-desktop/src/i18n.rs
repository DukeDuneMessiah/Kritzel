//! Languages of the user interface: German (the texts in the code) and English (`i18n/en.tsv`).
//!
//! The German text is the key: every place that shows text passes it through [`t`] (fixed text), [`tr`] (text that
//! may have been put together at runtime) or [`trs`] (owned string). With German switched on these return the input
//! unchanged after one atomic load. In English, fixed texts are a hash lookup; texts with numbers or names in them
//! are matched against templates with `{}` placeholders (`"{} Seiten"` → `"{} pages"`, numbered placeholders like
//! `{1}` may reorder them). Results of template matches are cached, so a text that is drawn every frame is matched
//! once. Nothing here touches the pen path.
//!
//! Notebook content (titles, text boxes, handwriting) is never passed through here.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(0);

/// Switch the language; the next frame draws everything in it.
pub fn set(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
    // Numbers and dates shown follow the language: 0,5 and 03.11.2025 in German, 0.5 and 3 Nov 2025 in English.
    kritzel_core::locale::set_german(lang == Lang::De);
    if let Ok(mut cache) = dynamic().lock() {
        cache.clear();
    }
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == Lang::En as u8 {
        Lang::En
    } else {
        Lang::De
    }
}

/// Setting `language`: "de", "en" or empty for the language of the system.
pub fn from_setting(value: &str) -> Lang {
    match value {
        "de" => Lang::De,
        "en" => Lang::En,
        _ => system(),
    }
}

/// Language of the operating system or browser; German if it is German, unknown or not set ("C"), as before.
pub fn system() -> Lang {
    let code = system_code().unwrap_or_default().to_ascii_lowercase();
    if code.is_empty()
        || code.starts_with("de")
        || code == "c"
        || code.starts_with("c.")
        || code == "posix"
    {
        Lang::De
    } else {
        Lang::En
    }
}

#[cfg(target_arch = "wasm32")]
fn system_code() -> Option<String> {
    web_sys::window()?.navigator().language()
}

#[cfg(windows)]
fn system_code() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is valid and its length is passed.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..(n - 1) as usize]))
}

#[cfg(not(any(windows, target_arch = "wasm32")))]
fn system_code() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|value| !value.is_empty())
}

struct Template {
    /// Literal parts of the German text around the placeholders (`parts.len() = placeholders + 1`).
    de: Vec<&'static str>,
    /// English text as parts and placeholder numbers: `en_parts[0] {en_order[0]} en_parts[1] …`.
    en_parts: Vec<&'static str>,
    en_order: Vec<usize>,
}

struct Catalog {
    exact: HashMap<&'static str, &'static str>,
    templates: Vec<Template>,
}

const SOURCE: &str = include_str!("../i18n/en.tsv");

/// Splits at placeholders `{}` or `{0}`…`{9}`; returns the parts and the numbers (counting up for `{}`).
fn split(text: &'static str) -> (Vec<&'static str>, Vec<usize>) {
    let bytes = text.as_bytes();
    let (mut parts, mut order) = (Vec::new(), Vec::new());
    let (mut start, mut i, mut next) = (0, 0, 0);
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let close = bytes[i..].iter().position(|&b| b == b'}').map(|p| i + p);
            if let Some(close) = close {
                let inner = &text[i + 1..close];
                if inner.is_empty() || inner.chars().all(|c| c.is_ascii_digit()) {
                    parts.push(&text[start..i]);
                    order.push(if inner.is_empty() {
                        next
                    } else {
                        inner.parse().unwrap_or(next)
                    });
                    next += 1;
                    i = close + 1;
                    start = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    parts.push(&text[start..]);
    (parts, order)
}

/// Leaks the unescaped catalog once: the texts live as long as the program.
fn unescape(s: &'static str) -> &'static str {
    if !s.contains('\\') {
        return s;
    }
    let out = s
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\");
    Box::leak(out.into_boxed_str())
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut templates = Vec::new();
        for line in SOURCE.lines() {
            if line.starts_with('#') {
                continue;
            }
            let Some((de, en)) = line.split_once('\t') else {
                continue;
            };
            let (de, en) = (unescape(de), unescape(en));
            if en.is_empty() || de == en {
                continue;
            }
            if de.contains("{}") {
                let (de_parts, _) = split(de);
                let (en_parts, en_order) = split(en);
                templates.push(Template {
                    de: de_parts,
                    en_parts,
                    en_order,
                });
            } else {
                exact.insert(de, en);
            }
        }
        // Longer literal text first: the most specific template wins.
        templates.sort_by_key(|t| std::cmp::Reverse(t.de.iter().map(|p| p.len()).sum::<usize>()));
        Catalog { exact, templates }
    })
}

fn dynamic() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Matches `text` against a template; returns the filled English text.
fn fill(t: &Template, text: &str) -> Option<String> {
    let first = t.de[0];
    let mut rest = text.strip_prefix(first)?;
    let mut values = Vec::with_capacity(t.de.len() - 1);
    for (i, part) in t.de[1..].iter().enumerate() {
        let last = i + 2 == t.de.len();
        let at = if last {
            if part.is_empty() {
                Some(rest.len())
            } else {
                rest.ends_with(part).then(|| rest.len() - part.len())
            }
        } else if part.is_empty() {
            return None;
        } else {
            rest.find(part)
        }?;
        values.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    if !rest.is_empty() {
        return None;
    }
    // Inserted values are often labels themselves ("{} · kommt"): translate them as fixed texts.
    let exact = &catalog().exact;
    let mut out = String::with_capacity(text.len() + 8);
    for (i, part) in t.en_parts.iter().enumerate() {
        out.push_str(part);
        if let Some(&n) = t.en_order.get(i) {
            let value = values.get(n).copied().unwrap_or("");
            out.push_str(exact.get(value).copied().unwrap_or(value));
        }
    }
    Some(out)
}

/// Fixed text (string literal).
pub fn t(text: &'static str) -> &'static str {
    if lang() == Lang::De {
        return text;
    }
    catalog().exact.get(text).copied().unwrap_or(text)
}

/// Any text shown in the interface, also put together at runtime.
pub fn tr(text: &str) -> Cow<'_, str> {
    if lang() == Lang::De || text.is_empty() {
        return Cow::Borrowed(text);
    }
    let catalog = catalog();
    if let Some(en) = catalog.exact.get(text) {
        return Cow::Borrowed(en);
    }
    let Ok(mut cache) = dynamic().lock() else {
        return Cow::Borrowed(text);
    };
    if let Some(hit) = cache.get(text) {
        return hit.clone().map_or(Cow::Borrowed(text), Cow::Owned);
    }
    let found = translate(catalog, text);
    if cache.len() > 4096 {
        cache.clear();
    }
    cache.insert(text.to_string(), found.clone());
    found.map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Translation of a text that is not a fixed catalog entry: a template over the whole text (also across lines, like
/// `"{} von {}\naufgedeckt"`), otherwise every line on its own (texts made of several sentences). `None`: unchanged.
fn translate(catalog: &Catalog, text: &str) -> Option<String> {
    if let Some(whole) = catalog.templates.iter().find_map(|tpl| fill(tpl, text)) {
        return Some(whole);
    }
    if !text.contains('\n') {
        return None;
    }
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| match catalog.exact.get(l) {
            Some(en) => (*en).to_string(),
            None => catalog
                .templates
                .iter()
                .find_map(|tpl| fill(tpl, l))
                .unwrap_or_else(|| l.to_string()),
        })
        .collect();
    let joined = lines.join("\n");
    (joined != text).then_some(joined)
}

/// Owned text (e.g. `format!(…)`), translated.
pub fn trs(text: String) -> String {
    if lang() == Lang::De {
        return text;
    }
    match tr(&text) {
        Cow::Borrowed(same) if same.as_ptr() == text.as_ptr() => text,
        other => other.into_owned(),
    }
}

/// Keys of the catalog (for the completeness test).
#[cfg(test)]
pub fn has(de: &str) -> bool {
    let c = catalog();
    c.exact.contains_key(de) || c.templates.iter().any(|t| fill(t, de).is_some())
}

/// Text of a variable (label of a command, title of a row …), as an owned string for egui.
pub fn tx(text: &str) -> String {
    tr(text).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_fill_and_reorder_placeholders() {
        let (de, _) = split("{} von {} Seiten");
        let (en_parts, en_order) = split("{1} pages, page {0}");
        let tpl = Template {
            de,
            en_parts,
            en_order,
        };
        assert_eq!(
            fill(&tpl, "3 von 12 Seiten").as_deref(),
            Some("12 pages, page 3")
        );
        assert_eq!(fill(&tpl, "3 von 12"), None);
        let (de, _) = split("Kopiert ({} Zeichen).");
        let (en_parts, en_order) = split("Copied ({} characters).");
        let tpl = Template {
            de,
            en_parts,
            en_order,
        };
        assert_eq!(
            fill(&tpl, "Kopiert (42 Zeichen).").as_deref(),
            Some("Copied (42 characters).")
        );
    }

    #[test]
    fn the_catalog_translates_fixed_texts_and_templates() {
        // Without switching the global language (other tests run in parallel and read German texts).
        assert_eq!(catalog().exact.get("Einstellungen"), Some(&"Settings"));
        assert!(has("Seite 3 von 12"), "Vorlage aus dem Katalog");
        assert!(!has("Unbekannter Text bleibt"));
        assert_eq!(from_setting("de"), Lang::De);
        assert_eq!(from_setting("en"), Lang::En);
    }

    #[test]
    fn a_template_may_span_several_lines() {
        let c = catalog();
        assert_eq!(
            translate(c, "0 von 2\naufgedeckt").as_deref(),
            Some("0 of 2\nrevealed")
        );
        // Without a template over the whole text, every line on its own.
        assert_eq!(
            translate(c, "Einstellungen\nSeite 3 von 12").as_deref(),
            Some("Settings\nPage 3 of 12")
        );
    }

    #[test]
    fn every_catalog_line_is_well_formed() {
        for (n, line) in SOURCE.lines().enumerate() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let (de, en) = line
                .split_once('\t')
                .unwrap_or_else(|| panic!("Zeile {}: kein Tabulator: {line}", n + 1));
            assert!(!en.contains('\t'), "Zeile {}: zwei Tabulatoren", n + 1);
            let count = |s: &str| {
                s.matches("{}").count()
                    + (0..10)
                        .map(|d| s.matches(&format!("{{{d}}}")).count())
                        .sum::<usize>()
            };
            if !en.is_empty() {
                assert_eq!(
                    count(de),
                    count(en),
                    "Zeile {}: Platzhalter {de} | {en}",
                    n + 1
                );
            }
        }
    }
}
