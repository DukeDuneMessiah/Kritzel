//! Commands of the text toolbar, without UI (same rules as `texted.ts`/`texttoolbar.ts` of the web app):
//!
//! - Bold/italic/underline/strikethrough, highlight, link: on the selection, without a selection on the
//!   whole box. Toggling: if all characters have it → off, otherwise on.
//! - Font, size, color: with a selection on the characters; without a selection it becomes the value of the **box**,
//!   and differing values of individual characters are dropped.
//! - Alignment, frame, background, shadow: always the box. Shadow only with a frame or background.
//! - List: paragraphs of the selection (or the paragraph of the caret); level deeper/higher like Tab.

use super::edit::{all_have, apply_style, common, list_tab, set_list_kind, text_of, EditState};
use super::format::{Align, Border, FontKey, RunStyle, TextFormat};
use super::list::ListKind;

/// Limits of the text size (like the web app's input field).
pub const SIZE_RANGE: (f64, f64) = (4.0, 300.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleFlag {
    Bold,
    Italic,
    Underline,
    Strike,
}

impl StyleFlag {
    fn get(self, s: &RunStyle) -> bool {
        match self {
            StyleFlag::Bold => s.b,
            StyleFlag::Italic => s.i,
            StyleFlag::Underline => s.u,
            StyleFlag::Strike => s.st,
        }
    }

    fn set(self, s: &mut RunStyle, on: bool) {
        match self {
            StyleFlag::Bold => s.b = on,
            StyleFlag::Italic => s.i = on,
            StyleFlag::Underline => s.u = on,
            StyleFlag::Strike => s.st = on,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextCommand {
    Toggle(StyleFlag),
    /// `None` = default (sans serif).
    Font(Option<FontKey>),
    Size(f64),
    Color(i64),
    Highlight(Option<i64>),
    /// Only http/https/mailto; without a scheme `https://` is added. `None` removes the link.
    Link(Option<String>),
    Align(Align),
    List(Option<ListKind>),
    Indent {
        out: bool,
    },
    Border(Option<Border>),
    Background(Option<i64>),
    Shadow(bool),
    /// Fixed width in page points (text wraps inside it); `None` = automatic width.
    Width(Option<f64>),
}

/// A text box while being edited: box values, box formatting and content with selection.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDraft {
    pub size: f64,
    pub color: i64,
    /// Box formatting; `format.runs` is not used here (the content is in `state`).
    pub format: TextFormat,
    pub state: EditState,
}

impl FieldDraft {
    /// Whole box without a selection (toolbar display and [`apply_to_field`]).
    pub fn of_text(text: &crate::model::Text) -> FieldDraft {
        let format = TextFormat::read(text);
        let n = text_of(&format.runs).chars().count();
        FieldDraft {
            size: text.size,
            color: text.c,
            state: EditState::new(format.runs.clone(), n, n),
            format,
        }
    }

    fn len(&self) -> usize {
        text_of(&self.state.runs).chars().count()
    }

    /// Selection, if any.
    fn selection(&self) -> Option<(usize, usize)> {
        let (a, b) = (
            self.state.a.min(self.state.b),
            self.state.a.max(self.state.b),
        );
        (a < b).then_some((a, b))
    }

    /// Range for style commands: the selection, otherwise the whole box.
    fn range(&self) -> (usize, usize) {
        self.selection().unwrap_or((0, self.len()))
    }

    fn style(&mut self, patch: impl Fn(&mut RunStyle)) {
        let (a, b) = self.range();
        self.state.runs = apply_style(&self.state.runs, a, b, patch);
    }

    /// With a selection on the characters, otherwise set the box value and remove differing character values.
    fn field_or_run(
        &mut self,
        run: impl Fn(&mut RunStyle),
        field: impl FnOnce(&mut Self),
        clear: impl Fn(&mut RunStyle),
    ) {
        if let Some((a, b)) = self.selection() {
            self.state.runs = apply_style(&self.state.runs, a, b, run);
        } else {
            field(self);
            let n = self.len();
            self.state.runs = apply_style(&self.state.runs, 0, n, clear);
        }
    }

    pub fn apply(&mut self, cmd: TextCommand) {
        match cmd {
            TextCommand::Toggle(flag) => {
                let on = !self.has(flag);
                self.style(|s| flag.set(s, on));
            }
            TextCommand::Font(f) => {
                self.field_or_run(|s| s.f = f, |d| d.format.font = f, |s| s.f = None)
            }
            TextCommand::Size(sz) => {
                let sz = sz.clamp(SIZE_RANGE.0, SIZE_RANGE.1);
                self.field_or_run(|s| s.sz = Some(sz), |d| d.size = sz, |s| s.sz = None);
            }
            TextCommand::Color(c) => {
                self.field_or_run(|s| s.c = Some(c), |d| d.color = c, |s| s.c = None)
            }
            TextCommand::Highlight(hl) => self.style(|s| s.hl = hl),
            TextCommand::Link(href) => {
                let href = href.and_then(|h| normalize_link(&h));
                self.style(|s| s.href = href.clone());
            }
            TextCommand::Align(al) => {
                self.format.align = (al != Align::Left).then_some(al);
            }
            TextCommand::List(kind) => self.state = set_list_kind(&self.state, kind),
            TextCommand::Indent { out } => {
                if let Some(st) = list_tab(&self.state, out) {
                    self.state = st;
                }
            }
            TextCommand::Border(bd) => {
                self.format.border = bd;
                self.fix_shadow();
            }
            TextCommand::Background(bg) => {
                self.format.bg = bg;
                self.fix_shadow();
            }
            TextCommand::Shadow(on) => {
                self.format.shadow = on;
                self.fix_shadow();
            }
            TextCommand::Width(w) => {
                self.format.width = w.filter(|w| w.is_finite() && *w > 0.0);
            }
        }
    }

    /// Enlarges or shrinks the whole box (dragging a corner): box size, own character sizes, width,
    /// minimum height and frame grow equally. The sizes stay within [`SIZE_RANGE`]; the factor actually applied
    /// is returned so the UI can adjust the position afterwards.
    pub fn scale(&mut self, factor: f64) -> f64 {
        if !factor.is_finite() || factor <= 0.0 {
            return 1.0;
        }
        let sizes = std::iter::once(self.size)
            .chain(self.state.runs.iter().filter_map(|r| r.style.sz))
            .fold((f64::INFINITY, 0.0_f64), |(lo, hi), s| {
                (lo.min(s), hi.max(s))
            });
        let f = factor
            .max(SIZE_RANGE.0 / sizes.0.max(1e-9))
            .min(SIZE_RANGE.1 / sizes.1.max(1e-9));
        let round = |v: f64| (v * 100.0).round() / 100.0;
        self.size = round(self.size * f);
        for run in &mut self.state.runs {
            if let Some(sz) = &mut run.style.sz {
                *sz = round(*sz * f);
            }
        }
        self.format.width = self.format.width.map(|w| round(w * f));
        self.format.height = self.format.height.map(|h| round(h * f));
        if let Some(border) = &mut self.format.border {
            border.w = round(border.w * f);
        }
        f
    }

    /// Shadows only exist with a frame or background.
    fn fix_shadow(&mut self) {
        if self.format.border.is_none() && self.format.bg.is_none() {
            self.format.shadow = false;
        }
    }

    /// Is the style on everywhere in the range? (toolbar display)
    pub fn has(&self, flag: StyleFlag) -> bool {
        let (a, b) = self.range();
        self.len() > 0 && all_have(&self.state.runs, a, b, |s| flag.get(s))
    }

    /// Effective font in the range; `None` = mixed.
    pub fn font(&self) -> Option<FontKey> {
        let (a, b) = self.range();
        let field = self.format.font();
        common(&self.state.runs, a, b, |s| s.f.unwrap_or(field))
    }

    /// Effective size in the range; `None` = mixed.
    pub fn size_value(&self) -> Option<f64> {
        let (a, b) = self.range();
        let size = self.size;
        common(&self.state.runs, a, b, |s| s.sz.unwrap_or(size).to_bits()).map(f64::from_bits)
    }

    /// Effective color in the range; `None` = mixed.
    pub fn color_value(&self) -> Option<i64> {
        let (a, b) = self.range();
        let color = self.color;
        common(&self.state.runs, a, b, |s| s.c.unwrap_or(color))
    }

    /// Common highlight or common link in the range.
    pub fn highlight(&self) -> Option<Option<i64>> {
        let (a, b) = self.range();
        common(&self.state.runs, a, b, |s| s.hl)
    }

    pub fn link(&self) -> Option<Option<String>> {
        let (a, b) = self.range();
        common(&self.state.runs, a, b, |s| s.href.clone())
    }
}

/// Checks a link: only http, https, mailto; without a scheme `https://` is added. Empty/invalid = `None`.
/// Applies a command to a whole text box that is not open (formatting several selected boxes together):
/// like the toolbar without a selection. Content and unknown fields are kept.
pub fn apply_to_field(text: &crate::model::Text, cmd: TextCommand) -> crate::model::Text {
    let mut draft = FieldDraft::of_text(text);
    draft.apply(cmd);
    let mut out = text.clone();
    out.size = draft.size;
    out.c = draft.color;
    let mut format = draft.format;
    format.runs = draft.state.runs;
    format.write(&mut out);
    out
}

/// Strict check for an external web/mail link that may be handed to the OS browser or mail client:
/// only `http://`, `https://`, or `mailto:`, with no whitespace or control characters (e.g. NUL, CR, LF).
pub fn is_web_link(url: &str) -> bool {
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

pub fn normalize_link(href: &str) -> Option<String> {
    let h = href.trim();
    if h.is_empty() || h.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    if is_web_link(h) {
        return Some(h.to_string());
    }
    let lower = h.to_ascii_lowercase();
    if lower.contains("://")
        || lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("\\\\")
    {
        return None;
    }
    Some(format!("https://{h}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::format::BorderStyle;
    use crate::text::Run;

    fn bold(s: &str) -> Run {
        let mut r = Run::plain(s);
        r.style.b = true;
        r
    }

    fn draft(runs: Vec<Run>, a: usize, b: usize) -> FieldDraft {
        FieldDraft {
            size: 20.0,
            color: -16777216,
            format: TextFormat::default(),
            state: EditState::new(runs, a, b),
        }
    }

    #[test]
    fn whole_fields_take_commands_without_losing_content_or_unknown_fields() {
        let text: crate::model::Text = serde_json::from_value(serde_json::json!({
            "id": "t", "text": "Hallo Welt", "x": 0, "y": 0, "size": 20, "c": -16777216,
            "rt": [{ "s": "Hallo " }, { "s": "Welt", "c": -65536 }], "fremd": 7
        }))
        .unwrap();
        let bold = apply_to_field(&text, TextCommand::Toggle(StyleFlag::Bold));
        assert_eq!(bold.text, "Hallo Welt");
        assert_eq!(bold.extra["fremd"], 7);
        let format = TextFormat::read(&bold);
        assert!(format.runs.iter().all(|r| r.style.b), "ganzes Feld fett");
        assert_eq!(
            format.runs.iter().find(|r| r.s == "Welt").unwrap().style.c,
            Some(-65536),
            "eigene Zeichenfarbe bleibt"
        );
        let bigger = apply_to_field(&bold, TextCommand::Size(30.0));
        assert_eq!(bigger.size, 30.0);
        let centered = apply_to_field(&bigger, TextCommand::Align(Align::Center));
        assert_eq!(TextFormat::read(&centered).align(), Align::Center);
    }

    #[test]
    fn scaling_grows_the_whole_field_and_stops_at_the_size_limits() {
        let mut big = Run::plain("Welt");
        big.style.sz = Some(40.0);
        let mut d = draft(vec![Run::plain("Hallo "), big], 0, 0);
        d.format.width = Some(120.0);
        d.format.height = Some(80.0);
        d.format.border = Some(Border {
            w: 2.0,
            c: 0,
            s: BorderStyle::Solid,
        });
        assert_eq!(d.scale(1.5), 1.5);
        assert_eq!(d.size, 30.0);
        assert_eq!(d.state.runs[1].style.sz, Some(60.0));
        assert_eq!(
            d.state.runs[0].style.sz, None,
            "Zeichen ohne eigene Grösse folgen dem Feld"
        );
        assert_eq!(
            (d.format.width, d.format.height),
            (Some(180.0), Some(120.0))
        );
        assert_eq!(d.format.border.unwrap().w, 3.0);
        // The largest character size limits: 60 × 10 would be above 300.
        assert_eq!(d.scale(10.0), 5.0);
        assert_eq!(d.state.runs[1].style.sz, Some(300.0));
        assert_eq!(d.scale(f64::NAN), 1.0);
        assert_eq!(d.scale(0.0), 1.0);
    }

    #[test]
    fn umschalten_mit_und_ohne_markierung() {
        let mut d = draft(vec![Run::plain("Hallo Welt")], 6, 10);
        d.apply(TextCommand::Toggle(StyleFlag::Bold));
        assert_eq!(d.state.runs, [Run::plain("Hallo "), bold("Welt")]);
        assert!(d.has(StyleFlag::Bold));
        // Without a selection: whole box; not all bold → all bold, then off again.
        d.state.a = 3;
        d.state.b = 3;
        assert!(!d.has(StyleFlag::Bold));
        d.apply(TextCommand::Toggle(StyleFlag::Bold));
        assert_eq!(d.state.runs, [bold("Hallo Welt")]);
        d.apply(TextCommand::Toggle(StyleFlag::Bold));
        assert_eq!(d.state.runs, [Run::plain("Hallo Welt")]);
    }

    #[test]
    fn schrift_groesse_farbe_feld_oder_zeichen() {
        let mut big = Run::plain("Welt");
        big.style.sz = Some(40.0);
        let mut d = draft(vec![Run::plain("Hallo "), big.clone()], 0, 5);
        // With a selection: only the characters.
        d.apply(TextCommand::Color(-65536));
        assert_eq!(d.state.runs[0].style.c, Some(-65536));
        assert_eq!(d.color, -16777216);
        assert_eq!(d.size_value(), Some(20.0));
        // Without a selection: box value, differing character values are dropped.
        d.state.a = 0;
        d.state.b = 0;
        assert_eq!(d.size_value(), None, "gemischt");
        d.apply(TextCommand::Size(24.0));
        assert_eq!(d.size, 24.0);
        assert!(d.state.runs.iter().all(|r| r.style.sz.is_none()));
        assert_eq!(d.size_value(), Some(24.0));
        d.apply(TextCommand::Font(Some(FontKey::Hand)));
        assert_eq!(
            (d.format.font, d.font()),
            (Some(FontKey::Hand), Some(FontKey::Hand))
        );
        d.apply(TextCommand::Size(1000.0));
        assert_eq!(d.size, 300.0, "Grenze");
    }

    #[test]
    fn feldwerte_und_schatten_nur_mit_rahmen_oder_hintergrund() {
        let mut d = draft(vec![Run::plain("x")], 1, 1);
        d.apply(TextCommand::Shadow(true));
        assert!(!d.format.shadow);
        d.apply(TextCommand::Background(Some(-1376)));
        d.apply(TextCommand::Shadow(true));
        assert!(d.format.shadow);
        d.apply(TextCommand::Border(Some(Border {
            w: 2.0,
            c: 0,
            s: BorderStyle::Dash,
        })));
        d.apply(TextCommand::Background(None));
        assert!(d.format.shadow, "Rahmen trägt den Schatten weiter");
        d.apply(TextCommand::Border(None));
        assert!(!d.format.shadow);
        d.apply(TextCommand::Align(Align::Center));
        assert_eq!(d.format.align, Some(Align::Center));
        d.apply(TextCommand::Align(Align::Left));
        assert_eq!(d.format.align, None, "Standard wird nicht gespeichert");
        d.apply(TextCommand::Width(Some(180.0)));
        assert_eq!(d.format.width, Some(180.0));
        d.apply(TextCommand::Width(None));
        assert_eq!(d.format.width, None, "Breite automatisch");
    }

    #[test]
    fn listen_und_links() {
        let mut d = draft(vec![Run::plain("eins\nzwei")], 0, 9);
        d.apply(TextCommand::List(Some(ListKind::Num)));
        assert_eq!(text_of(&d.state.runs), "1. eins\n2. zwei");
        d.state.a = 12;
        d.state.b = 12;
        d.apply(TextCommand::Indent { out: false });
        assert_eq!(text_of(&d.state.runs), "1. eins\n   a. zwei");
        let mut l = draft(vec![Run::plain("Seite")], 0, 5);
        l.apply(TextCommand::Link(Some("kritzel.ch".into())));
        assert_eq!(l.link(), Some(Some("https://kritzel.ch".into())));
        l.apply(TextCommand::Link(Some("javascript:alert(1)".into())));
        assert_eq!(l.link(), Some(None), "ungültig = kein Link");
        assert_eq!(
            normalize_link("mailto:a@b.ch").as_deref(),
            Some("mailto:a@b.ch")
        );
        assert_eq!(normalize_link("ftp://x"), None);
        assert_eq!(normalize_link("file:///etc/passwd"), None);
        assert_eq!(normalize_link("file:C:/Windows/win.ini"), None);
        assert_eq!(normalize_link("\\\\attacker\\share\\evil.exe"), None);
        assert_eq!(normalize_link("https://example.com/\0evil"), None);
        assert_eq!(normalize_link("https://example.com/\r\nX-Inject: 1"), None);
        assert!(is_web_link("https://example.com/a?b=1"));
        assert!(is_web_link("mailto:a@b.ch"));
        assert!(!is_web_link("file:///C:/Windows/System32/calc.exe"));
        assert!(!is_web_link("ms-msdt:/id"));
        assert!(!is_web_link("https://example.com\0"));
        assert!(!is_web_link("--evil-flag"));
    }
}
