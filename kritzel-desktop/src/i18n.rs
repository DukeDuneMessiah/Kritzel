//! Languages of the user interface. German is the language of the code; every other language is one row in
//! [`LANGUAGES`] plus a catalog `i18n/<code>.tsv` (how to add one: `i18n/README.md`).
//!
//! The German text is the key: every place that shows text passes it through [`t`] (fixed text), [`tr`] (text that
//! may have been put together at runtime), [`trs`] (owned string) or [`plural`] (text with a count). With German
//! switched on these return the input unchanged after one atomic load. In another language, fixed texts are a hash
//! lookup; texts with numbers or names in them are matched against templates with `{}` placeholders (`"{} Seiten"` →
//! `"{} pages"`, numbered placeholders like `{1}` may reorder them). Results of template matches are cached, so a text
//! that is drawn every frame is matched once. What a catalog does not translate yet falls back to English, then to
//! German. Nothing here touches the pen path.
//!
//! Notebook content (titles, text boxes, handwriting) is never passed through here.

use kritzel_core::locale::Locale;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// One language of the interface.
pub struct Language {
    /// Code as in the setting `language` and in system locales (`"de"`, `"en"`, `"fr"` …).
    pub code: &'static str,
    /// Name in the language itself, for the language picker.
    pub name: &'static str,
    /// Catalog German → this language (`i18n/<code>.tsv`); empty for German.
    source: &'static str,
    /// Numbers and dates.
    pub locale: Locale,
    /// Index of the plural form for a count (0 = first form in the catalog).
    plural: fn(u64) -> usize,
}

/// Singular for exactly one, plural otherwise (German, English, Dutch, Italian, Spanish …).
fn one_other(n: u64) -> usize {
    usize::from(n != 1)
}

/// The languages; the first is German (the texts in the code), the second English (fallback for every other one).
pub const LANGUAGES: &[Language] = &[
    Language {
        code: "de",
        name: "Deutsch",
        source: "",
        locale: Locale::GERMAN,
        plural: one_other,
    },
    Language {
        code: "en",
        name: "English",
        source: include_str!("../i18n/en.tsv"),
        locale: Locale::ENGLISH,
        plural: one_other,
    },
];

/// A language: index into [`LANGUAGES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lang(u8);

impl Lang {
    pub const DE: Self = Self(0);
    pub const EN: Self = Self(1);

    pub fn info(self) -> &'static Language {
        &LANGUAGES[usize::from(self.0).min(LANGUAGES.len() - 1)]
    }

    /// Language with this code (`"fr"`, also `"fr_CH.UTF-8"` or `"fr-FR"`).
    pub fn by_code(code: &str) -> Option<Self> {
        let code = code.to_ascii_lowercase();
        let prefix: String = code.chars().take_while(char::is_ascii_alphabetic).collect();
        LANGUAGES
            .iter()
            .position(|l| l.code == prefix)
            .map(|i| Self(i as u8))
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

/// Switch the language; the next frame draws everything in it.
pub fn set(lang: Lang) {
    LANG.store(lang.0, Ordering::Relaxed);
    // Numbers and dates shown follow the language: 0,5 and 03.11.2025 in German, 0.5 and 3 Nov 2025 in English.
    kritzel_core::locale::set(lang.info().locale);
    if let Ok(mut cache) = dynamic().lock() {
        cache.clear();
    }
}

pub fn lang() -> Lang {
    Lang(LANG.load(Ordering::Relaxed))
}

/// Setting `language`: a code from [`LANGUAGES`] or empty for the language of the system.
pub fn from_setting(value: &str) -> Lang {
    if value.is_empty() {
        return system();
    }
    Lang::by_code(value).unwrap_or_else(system)
}

/// Language of the operating system or browser. German if it is German or not set ("C"), as before; a language
/// without a catalog gets English.
pub fn system() -> Lang {
    from_system_code(system_code().as_deref(), UNSET)
}

/// Language when the system does not name one: German on the desktop, as before (a bare "C" locale). Android always
/// has a language, so there it only happens when the query failed, and English is understood by more people.
const UNSET: Lang = if cfg!(target_os = "android") {
    Lang::EN
} else {
    Lang::DE
};

fn from_system_code(code: Option<&str>, unset: Lang) -> Lang {
    let code = code.unwrap_or_default().to_ascii_lowercase();
    if code.is_empty() || code == "c" || code.starts_with("c.") || code == "posix" {
        return unset;
    }
    Lang::by_code(&code).unwrap_or(Lang::EN)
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

/// Android sets none of the environment variables below; without this, "Automatic" was always German there.
#[cfg(target_os = "android")]
fn system_code() -> Option<String> {
    crate::dialoge::system_language()
}

#[cfg(not(any(windows, target_arch = "wasm32", target_os = "android")))]
fn system_code() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|value| !value.is_empty())
}

struct Template {
    /// Literal parts of the German text around the placeholders (`parts.len() = placeholders + 1`).
    de: Vec<&'static str>,
    /// Translated text as parts and placeholder numbers: `parts[0] {order[0]} parts[1] …`.
    parts: Vec<&'static str>,
    order: Vec<usize>,
}

struct Catalog {
    exact: HashMap<&'static str, &'static str>,
    templates: Vec<Template>,
    /// Plural entries: `"{} Heft|{} Hefte"` → the forms of this language (`"{} notebook"`, `"{} notebooks"`).
    plurals: HashMap<&'static str, Vec<&'static str>>,
}

/// Catalog lines for plurals start with this marker: `plural:{} Heft|{} Hefte<TAB>{} notebook|{} notebooks`.
const PLURAL: &str = "plural:";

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

fn parse(source: &'static str) -> Catalog {
    let mut exact = HashMap::new();
    let mut templates = Vec::new();
    let mut plurals = HashMap::new();
    for line in source.lines() {
        if line.starts_with('#') {
            continue;
        }
        let Some((de, to)) = line.split_once('\t') else {
            continue;
        };
        let (de, to) = (unescape(de), unescape(to));
        let is_template = de.contains("{}");
        if to.is_empty() || (de == to && !is_template) {
            continue;
        }
        if let Some(key) = de.strip_prefix(PLURAL) {
            plurals.insert(key, to.split('|').collect());
        } else if is_template {
            let (de_parts, _) = split(de);
            let (parts, order) = split(to);
            templates.push(Template {
                de: de_parts,
                parts,
                order,
            });
        } else {
            exact.insert(de, to);
        }
    }
    // Longer literal text first: the most specific template wins.
    templates.sort_by_key(|t| std::cmp::Reverse(t.de.iter().map(|p| p.len()).sum::<usize>()));
    Catalog {
        exact,
        templates,
        plurals,
    }
}

/// Catalog of a language (`None` for German), parsed on first use.
fn catalog(lang: Lang) -> Option<&'static Catalog> {
    static CATALOGS: [OnceLock<Catalog>; LANGUAGES.len()] =
        [const { OnceLock::new() }; LANGUAGES.len()];
    let i = usize::from(lang.0).min(LANGUAGES.len() - 1);
    let source = LANGUAGES[i].source;
    (!source.is_empty()).then(|| CATALOGS[i].get_or_init(|| parse(source)))
}

/// Catalogs to look in, in order: the language itself, then English (when the language is not English).
fn chain(lang: Lang) -> impl Iterator<Item = &'static Catalog> {
    let fallback = (lang != Lang::EN).then_some(Lang::EN);
    catalog(lang).into_iter().chain(fallback.and_then(catalog))
}

fn exact(lang: Lang, text: &str) -> Option<&'static str> {
    chain(lang).find_map(|c| c.exact.get(text).copied())
}

fn dynamic() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Matches `text` against a template; returns the filled translation. Inserted values that are labels themselves
/// ("{} · kommt") are translated as fixed texts of `lang`.
fn fill(t: &Template, text: &str, lang: Lang) -> Option<String> {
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
    let mut out = String::with_capacity(text.len() + 8);
    for (i, part) in t.parts.iter().enumerate() {
        out.push_str(part);
        if let Some(&n) = t.order.get(i) {
            let value = values.get(n).copied().unwrap_or("");
            out.push_str(exact(lang, value).unwrap_or(value));
        }
    }
    if out == text && t.de == t.parts {
        return None;
    }
    Some(out)
}

fn template(lang: Lang, text: &str) -> Option<String> {
    chain(lang).find_map(|c| c.templates.iter().find_map(|tpl| fill(tpl, text, lang)))
}

/// Fixed text (string literal).
pub fn t(text: &'static str) -> &'static str {
    let lang = lang();
    if lang == Lang::DE {
        return text;
    }
    exact(lang, text).unwrap_or(text)
}

/// English labels are also useful as search terms with another UI language selected.
pub(crate) fn english(text: &str) -> &str {
    exact(Lang::EN, text).unwrap_or(text)
}

/// Any text shown in the interface, also put together at runtime.
pub fn tr(text: &str) -> Cow<'_, str> {
    let lang = lang();
    if lang == Lang::DE || text.is_empty() {
        return Cow::Borrowed(text);
    }
    if let Some(found) = exact(lang, text) {
        return Cow::Borrowed(found);
    }
    let Ok(mut cache) = dynamic().lock() else {
        return Cow::Borrowed(text);
    };
    if let Some(hit) = cache.get(text) {
        return hit.clone().map_or(Cow::Borrowed(text), Cow::Owned);
    }
    let found = translate(lang, text);
    if cache.len() > 4096 {
        cache.clear();
    }
    cache.insert(text.to_string(), found.clone());
    found.map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Translation of a text that is not a fixed catalog entry: a template over the whole text (also across lines, like
/// `"{} von {}\naufgedeckt"`), otherwise every line on its own (texts made of several sentences). `None`: unchanged.
fn translate(lang: Lang, text: &str) -> Option<String> {
    if let Some(whole) = template(lang, text) {
        return Some(whole);
    }
    if !text.contains('\n') {
        return None;
    }
    let lines: Vec<String> = text
        .split('\n')
        .map(|l| match exact(lang, l) {
            Some(found) => found.to_string(),
            None => template(lang, l).unwrap_or_else(|| l.to_string()),
        })
        .collect();
    let joined = lines.join("\n");
    (joined != text).then_some(joined)
}

/// Owned text (e.g. `format!(…)`), translated.
pub fn trs(text: String) -> String {
    if lang() == Lang::DE {
        return text;
    }
    match tr(&text) {
        Cow::Borrowed(same) if same.as_ptr() == text.as_ptr() => text,
        other => other.into_owned(),
    }
}

/// Text with a count in the right plural form of the language, `{}` is the count:
/// `plural(n, "{} Heft", "{} Hefte")` → "1 notebook", "3 notebooks". The catalog line is
/// `plural:{} Heft|{} Hefte<TAB>{} notebook|{} notebooks`; languages with more forms list them all (the language's
/// rule in [`LANGUAGES`] picks one).
pub fn plural(n: u64, one: &str, other: &str) -> String {
    plural_in(lang(), n, one, other)
}

fn plural_in(lang: Lang, n: u64, one: &str, other: &str) -> String {
    let german = if n == 1 { one } else { other };
    let form = if lang == Lang::DE {
        german
    } else {
        let key = format!("{one}|{other}");
        let mut forms = None;
        for (catalog, rule) in chain(lang).zip([lang.info().plural, Lang::EN.info().plural]) {
            if let Some(list) = catalog.plurals.get(key.as_str()) {
                forms = list.get(rule(n).min(list.len() - 1)).copied();
                break;
            }
        }
        forms.unwrap_or(german)
    };
    form.replacen("{}", &n.to_string(), 1)
}

/// Keys of the English catalog (for the completeness tests), also a line whose English is the German text again
/// ("Ellipse"), which is listed but not stored.
#[cfg(test)]
pub fn has(de: &str) -> bool {
    let c = catalog(Lang::EN).expect("englischer Katalog");
    c.exact.contains_key(de)
        || c.templates.iter().any(|t| fill(t, de, Lang::EN).is_some())
        || LANGUAGES[1]
            .source
            .lines()
            .any(|line| line.split_once('\t').is_some_and(|(key, _)| key == de))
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
        let (parts, order) = split("{1} pages, page {0}");
        let tpl = Template { de, parts, order };
        assert_eq!(
            fill(&tpl, "3 von 12 Seiten", Lang::EN).as_deref(),
            Some("12 pages, page 3")
        );
        assert_eq!(fill(&tpl, "3 von 12", Lang::EN), None);
        let (de, _) = split("Kopiert ({} Zeichen).");
        let (parts, order) = split("Copied ({} characters).");
        let tpl = Template { de, parts, order };
        assert_eq!(
            fill(&tpl, "Kopiert (42 Zeichen).", Lang::EN).as_deref(),
            Some("Copied (42 characters).")
        );
    }

    #[test]
    fn the_catalog_translates_fixed_texts_and_templates() {
        // Without switching the global language (other tests run in parallel and read German texts).
        assert_eq!(exact(Lang::EN, "Einstellungen"), Some("Settings"));
        assert!(has("Seite 3 von 12"), "Vorlage aus dem Katalog");
        assert!(!has("Unbekannter Text bleibt"));
        assert_eq!(from_setting("de"), Lang::DE);
        assert_eq!(from_setting("en"), Lang::EN);
        assert_eq!(
            translate(Lang::EN, "Seitentaste 1 · Doppelklick").as_deref(),
            Some("Side button 1 · Double click")
        );
        assert_eq!(
            translate(Lang::EN, "Foo · Bar"),
            None,
            "identity template must not match untranslatable text"
        );
        assert_eq!(Lang::by_code("en_GB.UTF-8"), Some(Lang::EN));
        assert_eq!(Lang::by_code("de-CH"), Some(Lang::DE));
        assert_eq!(Lang::by_code("xx"), None);
        assert!(catalog(Lang::DE).is_none(), "Deutsch ist der Text im Code");
    }

    #[test]
    fn the_system_language_decides_and_a_missing_one_uses_the_platform_default() {
        assert_eq!(from_system_code(Some("de-CH"), Lang::EN), Lang::DE);
        assert_eq!(from_system_code(Some("en-US"), Lang::DE), Lang::EN);
        assert_eq!(from_system_code(Some("pt-BR"), Lang::DE), Lang::EN);
        for unset in [None, Some(""), Some("C"), Some("C.UTF-8"), Some("POSIX")] {
            assert_eq!(from_system_code(unset, Lang::DE), Lang::DE);
            assert_eq!(from_system_code(unset, Lang::EN), Lang::EN);
        }
    }

    /// A second entry silently replaced the first one everywhere ("Weiter" became "Resume" in every dialog).
    #[test]
    fn no_text_has_two_different_translations() {
        for language in LANGUAGES {
            let mut seen = HashMap::new();
            for (de, to) in language
                .source
                .lines()
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_once('\t'))
            {
                if let Some(first) = seen.insert(de, to) {
                    assert_eq!(first, to, "{}: two translations for {de:?}", language.code);
                }
            }
        }
    }

    #[test]
    fn a_template_may_span_several_lines() {
        assert_eq!(
            translate(Lang::EN, "0 von 2\naufgedeckt").as_deref(),
            Some("0 of 2\nrevealed")
        );
        // Without a template over the whole text, every line on its own.
        assert_eq!(
            translate(Lang::EN, "Einstellungen\nSeite 3 von 12").as_deref(),
            Some("Settings\nPage 3 of 12")
        );
    }

    #[test]
    fn plurals_pick_the_form_of_the_language() {
        assert_eq!(plural_in(Lang::DE, 1, "{} Heft", "{} Hefte"), "1 Heft");
        assert_eq!(plural_in(Lang::DE, 3, "{} Heft", "{} Hefte"), "3 Hefte");
        assert_eq!(plural_in(Lang::EN, 1, "{} Heft", "{} Hefte"), "1 notebook");
        assert_eq!(plural_in(Lang::EN, 0, "{} Heft", "{} Hefte"), "0 notebooks");
        // Not in the catalog: the German form, with the count.
        assert_eq!(
            plural_in(Lang::EN, 2, "{} Unbekannt", "{} Unbekannte"),
            "2 Unbekannte"
        );
    }

    /// Every fixed text of the interface has its English entry (AGENTS.md, "Language"; GitHub #2: "in other
    /// settings chips it's the other language that shows up"). Finds `t("…")`, `tx("…")` and `tr("…")` in the sources.
    #[test]
    fn every_fixed_interface_text_has_an_english_entry() {
        // The same in every language: names, single letters of the text toolbar, placeholders.
        const NEUTRAL: &[&str] = &[
            "OK",
            "Aa",
            "B",
            "I",
            "U",
            "S",
            "#RRGGBB",
            "x / y",
            "x / y / z",
            "log",
            "https://…",
            "Kritzel",
            "Auto",
            "00_Kritzel",
        ];
        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.to_string_lossy().contains("test")
                {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut missing = Vec::new();
        for file in files {
            let code = std::fs::read_to_string(&file).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap_or_default();
            for call in ["t(\"", "tx(\"", "tr(\""] {
                for (at, _) in code.match_indices(call) {
                    let before = code[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let mut text = String::new();
                    let mut chars = code[at + call.len()..].chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => match chars.next() {
                                Some('n') => text.push('\n'),
                                // Line continuation: the line break and the indentation after it are not part of it
                                // (`\r\n` in a Windows checkout with core.autocrlf).
                                Some('\n' | '\r') => {
                                    let rest = chars.as_str().trim_start();
                                    chars = rest.chars();
                                }
                                Some(other) => text.push(other),
                                None => break,
                            },
                            c => text.push(c),
                        }
                    }
                    if NEUTRAL.contains(&text.as_str()) || !text.chars().any(char::is_alphabetic) {
                        continue;
                    }
                    // A line whose English is the German text again ("Finger") is listed but not stored.
                    let listed = |text: &str| {
                        LANGUAGES[1]
                            .source
                            .lines()
                            .any(|line| line.split_once('\t').is_some_and(|(de, _)| de == text))
                    };
                    if exact(Lang::EN, &text).is_none()
                        && template(Lang::EN, &text).is_none()
                        && !listed(&text.replace('\n', "\\n"))
                    {
                        missing.push(format!("{}: {text:?}", file.display()));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "missing in en.tsv:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn every_catalog_line_is_well_formed() {
        for language in &LANGUAGES[1..] {
            for (n, line) in language.source.lines().enumerate() {
                if line.starts_with('#') || line.is_empty() {
                    continue;
                }
                let at = format!("{}.tsv Zeile {}", language.code, n + 1);
                let (de, to) = line
                    .split_once('\t')
                    .unwrap_or_else(|| panic!("{at}: kein Tabulator: {line}"));
                assert!(!to.contains('\t'), "{at}: zwei Tabulatoren");
                let count = |s: &str| {
                    s.matches("{}").count()
                        + (0..10)
                            .map(|d| s.matches(&format!("{{{d}}}")).count())
                            .sum::<usize>()
                };
                if to.is_empty() {
                    continue;
                }
                if let Some(key) = de.strip_prefix(PLURAL) {
                    let forms: Vec<&str> = key.split('|').collect();
                    assert_eq!(forms.len(), 2, "{at}: deutsch Einzahl|Mehrzahl");
                    for form in to.split('|') {
                        assert_eq!(count(form), 1, "{at}: jede Form mit einem {{}}");
                    }
                } else {
                    assert_eq!(count(de), count(to), "{at}: Platzhalter {de} | {to}");
                }
            }
        }
    }
}
