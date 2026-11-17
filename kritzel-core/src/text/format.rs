//! Reads and writes the formatting of a text box (extra fields `rt`, `f`, `al`, `w`, `bd`, `bg`, `sh`).
//!
//! Reading from `Text::extra` is lenient: anything unknown or broken is skipped so a notebook always loads.
//! Writing matches what the web app writes (missing values = field removed, integers without ".0").

use crate::model::Text;
use crate::num;
use serde_json::{Map, Value};

/// Font kind. The kind is stored, not a font name; the UI picks the matching font.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontKey {
    #[default]
    Sans,
    Serif,
    Mono,
    Hand,
}

impl FontKey {
    pub const ALL: [FontKey; 4] = [FontKey::Sans, FontKey::Serif, FontKey::Mono, FontKey::Hand];

    pub fn key(self) -> &'static str {
        match self {
            FontKey::Sans => "sans",
            FontKey::Serif => "serif",
            FontKey::Mono => "mono",
            FontKey::Hand => "hand",
        }
    }

    pub fn parse(s: &str) -> Option<FontKey> {
        FontKey::ALL.into_iter().find(|f| f.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            FontKey::Sans => "Ohne Serifen",
            FontKey::Serif => "Mit Serifen",
            FontKey::Mono => "Schreibmaschine",
            FontKey::Hand => "Handschrift",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    pub fn key(self) -> &'static str {
        match self {
            Align::Left => "l",
            Align::Center => "c",
            Align::Right => "r",
        }
    }

    pub fn parse(s: &str) -> Option<Align> {
        match s {
            "l" => Some(Align::Left),
            "c" => Some(Align::Center),
            "r" => Some(Align::Right),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderStyle {
    #[default]
    Solid,
    Dash,
    Long,
    Dot,
}

impl BorderStyle {
    pub fn key(self) -> &'static str {
        match self {
            BorderStyle::Solid => "solid",
            BorderStyle::Dash => "dash",
            BorderStyle::Long => "long",
            BorderStyle::Dot => "dot",
        }
    }

    pub fn parse(s: &str) -> Option<BorderStyle> {
        match s {
            "solid" => Some(BorderStyle::Solid),
            "dash" => Some(BorderStyle::Dash),
            "long" => Some(BorderStyle::Long),
            "dot" => Some(BorderStyle::Dot),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    /// Dicke in Seitenpunkten.
    pub w: f64,
    /// Color (ARGB as a signed 32-bit number, like `c`).
    pub c: i64,
    pub s: BorderStyle,
}

/// Formatting of a run. All empty = style of the box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunStyle {
    pub b: bool,
    pub i: bool,
    pub u: bool,
    pub st: bool,
    /// Color (ARGB); missing = color of the box.
    pub c: Option<i64>,
    /// Size; missing = size of the box.
    pub sz: Option<f64>,
    /// Font; missing = font of the box.
    pub f: Option<FontKey>,
    /// Highlight (ARGB).
    pub hl: Option<i64>,
    /// Link (http/https/mailto).
    pub href: Option<String>,
}

impl RunStyle {
    pub fn is_plain(&self) -> bool {
        *self == RunStyle::default()
    }
}

/// A piece of text with uniform formatting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub s: String,
    pub style: RunStyle,
}

impl Run {
    pub fn plain(s: impl Into<String>) -> Run {
        Run {
            s: s.into(),
            style: RunStyle::default(),
        }
    }
}

/// Formatting of a whole box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextFormat {
    /// Valid runs; never empty. Without its own formatting, a single run with the whole text.
    pub runs: Vec<Run>,
    /// `true` if the box carries its own runs that match the text.
    pub has_runs: bool,
    pub font: Option<FontKey>,
    pub align: Option<Align>,
    pub width: Option<f64>,
    /// Minimum height of the whole box in page points (`mh`, Kritzel extension): room below the text.
    /// The text sits at the top; if it is taller, the box grows as without the value.
    pub height: Option<f64>,
    pub border: Option<Border>,
    pub bg: Option<i64>,
    pub shadow: bool,
}

impl TextFormat {
    /// Reads the formatting from the box. Never an error: anything invalid counts as not set.
    pub fn read(t: &Text) -> TextFormat {
        let x = &t.extra;
        let parsed = x.get("rt").and_then(|rt| parse_runs(rt, &t.text));
        let has_runs = parsed.is_some();
        TextFormat {
            runs: parsed.unwrap_or_else(|| vec![Run::plain(t.text.clone())]),
            has_runs,
            font: x.get("f").and_then(Value::as_str).and_then(FontKey::parse),
            align: x.get("al").and_then(Value::as_str).and_then(Align::parse),
            width: x
                .get("w")
                .and_then(Value::as_f64)
                .filter(|w| w.is_finite() && *w > 0.0),
            height: x
                .get("mh")
                .and_then(Value::as_f64)
                .filter(|h| h.is_finite() && *h > 0.0),
            border: x.get("bd").and_then(parse_border),
            bg: x.get("bg").and_then(Value::as_i64),
            shadow: x.get("sh").is_some_and(truthy),
        }
    }

    /// Writes the formatting into the box. `text` is set from the runs; runs without formatting produce no `rt`.
    pub fn write(&self, t: &mut Text) {
        let runs = norm_runs(&self.runs);
        t.text = runs.iter().map(|r| r.s.as_str()).collect();
        let x = &mut t.extra;
        set(
            x,
            "rt",
            (!plain_runs(&runs)).then(|| Value::Array(runs.iter().map(run_value).collect())),
        );
        set(x, "f", self.font.map(|f| f.key().into()));
        set(x, "al", self.align.map(|a| a.key().into()));
        set(x, "w", self.width.map(num::value));
        set(x, "mh", self.height.map(num::value));
        set(
            x,
            "bd",
            self.border.map(|b| {
                let mut m = Map::new();
                m.insert("w".into(), num::value(b.w));
                m.insert("c".into(), b.c.into());
                m.insert("s".into(), b.s.key().into());
                Value::Object(m)
            }),
        );
        set(x, "bg", self.bg.map(Value::from));
        set(x, "sh", self.shadow.then(|| 1.into()));
    }

    /// Does the box carry any formatting? Otherwise the previous simple rules apply everywhere.
    pub fn is_formatted(&self) -> bool {
        self.has_runs
            || self.font.is_some()
            || self.align.is_some()
            || self.width.is_some()
            || self.border.is_some()
            || self.bg.is_some()
            || self.shadow
    }

    /// Font of the box (missing = sans serif).
    pub fn font(&self) -> FontKey {
        self.font.unwrap_or_default()
    }

    pub fn align(&self) -> Align {
        self.align.unwrap_or_default()
    }

    /// Padding: only with a frame or background, so the text does not touch the edge.
    pub fn pad(&self, size: f64) -> f64 {
        if self.border.is_some() || self.bg.is_some() {
            (size * 0.35).max(4.0) + self.border.map_or(0.0, |b| b.w) / 2.0
        } else {
            0.0
        }
    }
}

fn set(x: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    match v {
        Some(v) => {
            x.insert(key.into(), v);
        }
        None => {
            x.remove(key);
        }
    }
}

/// Truthy like in JavaScript for the values that occur: `1`, `true`, non-empty string.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
        Value::Null => false,
    }
}

/// Checks the runs: non-empty list, each with a string `s`, together exactly `text`. Otherwise `None`.
fn parse_runs(rt: &Value, text: &str) -> Option<Vec<Run>> {
    let items = rt.as_array().filter(|a| !a.is_empty())?;
    let mut runs = Vec::with_capacity(items.len());
    for item in items {
        let o = item.as_object()?;
        let s = o.get("s")?.as_str()?;
        runs.push(Run {
            s: s.to_string(),
            style: RunStyle {
                b: o.get("b").is_some_and(truthy),
                i: o.get("i").is_some_and(truthy),
                u: o.get("u").is_some_and(truthy),
                st: o.get("st").is_some_and(truthy),
                c: o.get("c").and_then(Value::as_i64),
                sz: o
                    .get("sz")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v > 0.0),
                f: o.get("f").and_then(Value::as_str).and_then(FontKey::parse),
                hl: o.get("hl").and_then(Value::as_i64),
                href: o
                    .get("href")
                    .and_then(Value::as_str)
                    .filter(|h| !h.is_empty())
                    .map(str::to_string),
            },
        });
    }
    let joined: String = runs.iter().map(|r| r.s.as_str()).collect();
    (joined == text).then_some(runs)
}

fn parse_border(v: &Value) -> Option<Border> {
    let o = v.as_object()?;
    Some(Border {
        w: o.get("w").and_then(Value::as_f64).unwrap_or(0.0).max(0.0),
        c: o.get("c")
            .and_then(Value::as_i64)
            .unwrap_or(0xFF00_0000u32 as i32 as i64),
        s: o.get("s")
            .and_then(Value::as_str)
            .and_then(BorderStyle::parse)
            .unwrap_or_default(),
    })
}

fn run_value(r: &Run) -> Value {
    let st = &r.style;
    let mut m = Map::new();
    m.insert("s".into(), r.s.clone().into());
    for (key, on) in [("b", st.b), ("i", st.i), ("u", st.u), ("st", st.st)] {
        if on {
            m.insert(key.into(), 1.into());
        }
    }
    if let Some(c) = st.c {
        m.insert("c".into(), c.into());
    }
    if let Some(sz) = st.sz {
        m.insert("sz".into(), num::value(sz));
    }
    if let Some(f) = st.f {
        m.insert("f".into(), f.key().into());
    }
    if let Some(hl) = st.hl {
        m.insert("hl".into(), hl.into());
    }
    if let Some(href) = &st.href {
        m.insert("href".into(), href.clone().into());
    }
    Value::Object(m)
}

/// Drop empty runs, merge equal neighbors.
pub fn norm_runs(runs: &[Run]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::with_capacity(runs.len());
    for r in runs.iter().filter(|r| !r.s.is_empty()) {
        match out.last_mut() {
            Some(last) if last.style == r.style => last.s.push_str(&r.s),
            _ => out.push(r.clone()),
        }
    }
    out
}

/// Runs without any formatting need no `rt`.
pub fn plain_runs(runs: &[Run]) -> bool {
    runs.iter().all(|r| r.style.is_plain())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(v: Value) -> Text {
        let mut base = json!({ "id": "t1", "x": 10, "y": 20, "size": 20, "c": -16777216 });
        base.as_object_mut()
            .unwrap()
            .extend(v.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn schutzregel_stuecke_muessen_zum_text_passen() {
        let ok = TextFormat::read(&text(
            json!({ "text": "Hallo Welt", "rt": [{ "s": "Hallo ", "b": 1 }, { "s": "Welt" }] }),
        ));
        assert!(ok.has_runs);
        assert_eq!(ok.runs.len(), 2);
        assert!(ok.runs[0].style.b);
        let bad = TextFormat::read(&text(
            json!({ "text": "Hallo Welt!", "rt": [{ "s": "Hallo ", "b": 1 }, { "s": "Welt" }] }),
        ));
        assert!(!bad.has_runs);
        assert_eq!(bad.runs, vec![Run::plain("Hallo Welt!")]);
        for rt in [json!("kaputt"), json!([{ "b": 1 }]), json!([])] {
            let f = TextFormat::read(&text(json!({ "text": "x", "rt": rt })));
            assert_eq!(f.runs, vec![Run::plain("x")]);
        }
    }

    #[test]
    fn norm_runs_leere_weg_gleiche_zusammen_ungueltige_schrift_weg() {
        let f = TextFormat::read(&text(json!({
            "text": "abcd",
            "rt": [{ "s": "a", "b": 1 }, { "s": "" }, { "s": "b", "b": 1 }, { "s": "c", "f": "comic" }, { "s": "d" }]
        })));
        let mut bold = Run::plain("ab");
        bold.style.b = true;
        assert_eq!(norm_runs(&f.runs), vec![bold, Run::plain("cd")]);
        assert!(plain_runs(&[Run::plain("a"), Run::plain("b")]));
        let mut hl = Run::plain("a");
        hl.style.hl = Some(5);
        assert!(!plain_runs(&[hl]));
    }

    #[test]
    fn felder_lesen_und_unveraendert_zurueckschreiben() {
        let src = json!({
            "text": "Hallo Welt",
            "rt": [{ "s": "Hallo ", "b": 1, "sz": 30 }, { "s": "Welt", "href": "https://x.ch" }],
            "f": "hand", "al": "c", "w": 120, "bd": { "w": 2, "c": -16777216, "s": "dash" },
            "bg": -1, "sh": 1, "fremd": "bleibt"
        });
        let mut t = text(src.clone());
        let f = TextFormat::read(&t);
        assert_eq!(f.font, Some(FontKey::Hand));
        assert_eq!(f.align, Some(Align::Center));
        assert_eq!(f.width, Some(120.0));
        assert_eq!(f.border.unwrap().s, BorderStyle::Dash);
        assert_eq!(f.bg, Some(-1));
        assert!(f.shadow);
        let before = serde_json::to_value(&t).unwrap();
        f.write(&mut t);
        assert_eq!(serde_json::to_value(&t).unwrap(), before);
        assert_eq!(t.extra["fremd"], "bleibt");
    }

    #[test]
    fn ohne_formatierung_kein_rt_und_entfernte_felder() {
        let mut t =
            text(json!({ "text": "ab", "rt": [{ "s": "a", "b": 1 }, { "s": "b" }], "al": "r" }));
        let mut f = TextFormat::read(&t);
        f.runs = vec![Run::plain("a"), Run::plain("bc")];
        f.align = None;
        f.write(&mut t);
        assert_eq!(t.text, "abc");
        assert!(!t.extra.contains_key("rt"));
        assert!(!t.extra.contains_key("al"));
    }

    #[test]
    fn innenabstand_nur_mit_rahmen_oder_hintergrund() {
        let plain = TextFormat::read(&text(json!({ "text": "a" })));
        assert_eq!(plain.pad(20.0), 0.0);
        let framed = TextFormat::read(&text(
            json!({ "text": "a", "bd": { "w": 2, "c": 0, "s": "solid" } }),
        ));
        assert_eq!(framed.pad(20.0), 7.0 + 1.0);
        let note = TextFormat::read(&text(json!({ "text": "a", "bg": -1 })));
        assert_eq!(note.pad(8.0), 4.0);
    }
}
