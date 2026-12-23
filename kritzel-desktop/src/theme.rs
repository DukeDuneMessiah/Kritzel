//! Design system: classic "Ruhiges Papier" (light & OLED dark) plus switchable modern themes
//! (`Atelier`, `Sage`, `Sunset`), each with tailored light and soft dark modes, font Inter.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

/// Switchable visual theme style, paired with light/dark mode (`Settings::ui_theme`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeStyle {
    /// Existing "Ruhiges Papier": crisp cool paper light and OLED pitch-black dark.
    #[default]
    Classic,
    /// Warm modern notebook look: ivory paper in light, soft slate-charcoal with indigo accent in dark.
    Atelier,
    /// Calm botanical green & warm stone surfaces.
    Sage,
    /// Warm sunlit terracotta & cozy twilight plum.
    Sunset,
}

impl ThemeStyle {
    pub const ALL: [Self; 4] = [Self::Classic, Self::Atelier, Self::Sage, Self::Sunset];

    pub fn parse(key: &str) -> Self {
        match key {
            "paper" => Self::Classic,
            "sage" => Self::Sage,
            "sunset" => Self::Sunset,
            _ => Self::Atelier,
        }
    }

    /// Stored value in `Settings::ui_theme`.
    pub const fn setting_value(self) -> &'static str {
        match self {
            Self::Classic => "paper",
            Self::Atelier => "atelier",
            Self::Sage => "sage",
            Self::Sunset => "sunset",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Klassisch",
            Self::Atelier => "Atelier",
            Self::Sage => "Salbei",
            Self::Sunset => "Morgenrot",
        }
    }

    pub const fn theme(self, dark: bool) -> Theme {
        match (self, dark) {
            (Self::Classic, false) => Theme::LIGHT,
            (Self::Classic, true) => Theme::DARK,
            (Self::Atelier, false) => Theme::ATELIER_LIGHT,
            (Self::Atelier, true) => Theme::ATELIER_DARK,
            (Self::Sage, false) => Theme::SAGE_LIGHT,
            (Self::Sage, true) => Theme::SAGE_DARK,
            (Self::Sunset, false) => Theme::SUNSET_LIGHT,
            (Self::Sunset, true) => Theme::SUNSET_DARK,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub style: ThemeStyle,
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub acc: Color32,
    pub onacc: Color32,
    pub accc: Color32,
    pub line: Color32,
    pub line2: Color32,
    #[allow(dead_code)] // Desk behind the page (web); Android shows the background
    pub desk: Color32,
    pub star: Color32,
    #[allow(dead_code)] // for error messages, once banners are ported
    pub err: Color32,
    /// OneNote view: header bar with subject, tabs and sections.
    pub head: Color32,
    /// OneNote view: ribbon below the header bar.
    pub toolbar: Color32,
    /// Plus for new pens.
    pub add: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    // Premultiplied as egui expects
    let a8 = (a * 255.0) as u8;
    Color32::from_rgba_premultiplied(
        (r as f32 * a) as u8,
        (g as f32 * a) as u8,
        (b as f32 * a) as u8,
        a8,
    )
}

impl Theme {
    pub const LIGHT: Theme = Theme {
        style: ThemeStyle::Classic,
        dark: false,
        bg: hex(0xF3F4F7),
        surface: hex(0xFFFFFF),
        surface2: hex(0xF7F8FA),
        ink: hex(0x14161A),
        muted: hex(0x565D6B),
        acc: hex(0x0A60EE),
        onacc: hex(0xFFFFFF),
        accc: hex(0xE7EFFD),
        line: rgba(20, 22, 26, 0.09),
        line2: rgba(20, 22, 26, 0.16),
        desk: hex(0xE8EAEE),
        star: hex(0xFFB300),
        err: hex(0xD4271C),
        head: hex(0xE4E6EB),
        toolbar: hex(0xFFFFFF),
        add: hex(0x16934F),
    };
    pub const DARK: Theme = Theme {
        style: ThemeStyle::Classic,
        dark: true,
        bg: hex(0x000000),
        surface: hex(0x131417),
        surface2: hex(0x1B1C20),
        ink: hex(0xF3F4F6),
        muted: hex(0xA3AAB7),
        acc: hex(0x4C95FF),
        onacc: hex(0x04122B),
        accc: hex(0x112544),
        line: rgba(255, 255, 255, 0.10),
        line2: rgba(255, 255, 255, 0.18),
        desk: hex(0x0A0B0D),
        star: hex(0xFFB300),
        err: hex(0xD4271C),
        head: hex(0x060709),
        toolbar: hex(0x1B1C20),
        add: hex(0x4FCB82),
    };

    /// Warm modern ivory paper light theme with vibrant indigo accent.
    pub const ATELIER_LIGHT: Theme = Theme {
        style: ThemeStyle::Atelier,
        dark: false,
        bg: hex(0xF6F3EC),
        surface: hex(0xFFFDF9),
        surface2: hex(0xEFEBE2),
        ink: hex(0x1D2130),
        muted: hex(0x5A6174),
        acc: hex(0x4B55E8),
        onacc: hex(0xFFFFFF),
        accc: hex(0xE5E8FF),
        line: rgba(29, 33, 48, 0.09),
        line2: rgba(29, 33, 48, 0.17),
        desk: hex(0xE8E3D8),
        star: hex(0xF59E0B),
        err: hex(0xD9382E),
        head: hex(0xECE7DC),
        toolbar: hex(0xFFFDF9),
        add: hex(0x149668),
    };

    /// Soft velvety slate-charcoal dark theme (never pitch black) with luminous periwinkle accent.
    pub const ATELIER_DARK: Theme = Theme {
        style: ThemeStyle::Atelier,
        dark: true,
        bg: hex(0x181B22),
        surface: hex(0x212530),
        surface2: hex(0x292E3C),
        ink: hex(0xF1F4FA),
        muted: hex(0x9FA9BE),
        acc: hex(0x8898FF),
        onacc: hex(0x0E1226),
        accc: hex(0x272E4E),
        line: rgba(224, 232, 255, 0.10),
        line2: rgba(224, 232, 255, 0.19),
        desk: hex(0x12151B),
        star: hex(0xFBBF24),
        err: hex(0xF87171),
        head: hex(0x1D212A),
        toolbar: hex(0x242834),
        add: hex(0x45D69E),
    };

    /// Fresh botanical sage & warm stone light theme.
    pub const SAGE_LIGHT: Theme = Theme {
        style: ThemeStyle::Sage,
        dark: false,
        bg: hex(0xF2F6F2),
        surface: hex(0xFCFDFB),
        surface2: hex(0xE7F0E9),
        ink: hex(0x16241D),
        muted: hex(0x4F655A),
        acc: hex(0x137048),
        onacc: hex(0xFFFFFF),
        accc: hex(0xE0F5EB),
        line: rgba(22, 36, 29, 0.09),
        line2: rgba(22, 36, 29, 0.17),
        desk: hex(0xE0EAE2),
        star: hex(0xE59B00),
        err: hex(0xCF322E),
        head: hex(0xE5EFE7),
        toolbar: hex(0xFCFDFB),
        add: hex(0x178254),
    };

    /// Calm deep forest-slate dark theme with luminous sage-mint accent.
    pub const SAGE_DARK: Theme = Theme {
        style: ThemeStyle::Sage,
        dark: true,
        bg: hex(0x161C1A),
        surface: hex(0x1F2824),
        surface2: hex(0x27332E),
        ink: hex(0xEEF5F0),
        muted: hex(0x9BB0A5),
        acc: hex(0x52CF9E),
        onacc: hex(0x081E15),
        accc: hex(0x1D3A2F),
        line: rgba(218, 242, 228, 0.10),
        line2: rgba(218, 242, 228, 0.19),
        desk: hex(0x101513),
        star: hex(0xF5C542),
        err: hex(0xF57575),
        head: hex(0x1B221F),
        toolbar: hex(0x222C28),
        add: hex(0x5BDCA8),
    };

    /// Warm sunlit blush-ivory light theme with coral-terracotta accent.
    pub const SUNSET_LIGHT: Theme = Theme {
        style: ThemeStyle::Sunset,
        dark: false,
        bg: hex(0xF9F4F0),
        surface: hex(0xFFFCFA),
        surface2: hex(0xF3E9E3),
        ink: hex(0x251A1C),
        muted: hex(0x6B585C),
        acc: hex(0xB5381C),
        onacc: hex(0xFFFFFF),
        accc: hex(0xFDECE7),
        line: rgba(37, 26, 28, 0.09),
        line2: rgba(37, 26, 28, 0.17),
        desk: hex(0xECE1DA),
        star: hex(0xE09100),
        err: hex(0xC92A2A),
        head: hex(0xF1E6DF),
        toolbar: hex(0xFFFCFA),
        add: hex(0x198B56),
    };

    /// Cozy twilight plum-charcoal dark theme with warm coral-peach accent.
    pub const SUNSET_DARK: Theme = Theme {
        style: ThemeStyle::Sunset,
        dark: true,
        bg: hex(0x1B171E),
        surface: hex(0x25202B),
        surface2: hex(0x2F2937),
        ink: hex(0xF7F1F4),
        muted: hex(0xB6A6B4),
        acc: hex(0xF59072),
        onacc: hex(0x240F0A),
        accc: hex(0x3F2A31),
        line: rgba(246, 226, 234, 0.10),
        line2: rgba(246, 226, 234, 0.19),
        desk: hex(0x141117),
        star: hex(0xFBBF24),
        err: hex(0xF87171),
        head: hex(0x201C25),
        toolbar: hex(0x28232F),
        add: hex(0x52D191),
    };

    /// True for the expressive modern styles (Atelier, Sage, Sunset); false for the unchanged Classic look.
    pub const fn is_expressive(&self) -> bool {
        !matches!(self.style, ThemeStyle::Classic)
    }

    /// Key for storing the active theme style in egui context memory so dialogs without `&Theme` follow it.
    const CTX_STYLE_KEY: &'static str = "kritzel_active_theme_style";

    /// Reads the currently applied theme from egui's context (for helpers like `material::modal`).
    pub fn from_ctx(ctx: &egui::Context) -> Theme {
        let dark = ctx.global_style().visuals.dark_mode;
        let style = ctx
            .data(|d| d.get_temp::<ThemeStyle>(egui::Id::unique(Self::CTX_STYLE_KEY)))
            .unwrap_or(ThemeStyle::Classic);
        style.theme(dark)
    }

    /// Translucent frosted surface color for floating bars and panels.
    pub fn glass_surface(&self, alpha: f32) -> Color32 {
        let base = if self.is_expressive() {
            if self.dark {
                self.toolbar
            } else {
                self.surface
            }
        } else if self.dark {
            hex(0x1E1F24)
        } else {
            Color32::WHITE
        };
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a)
    }

    /// Soft accent color per settings category (0..7) for expressive themes, giving the sidebar gentle warmth.
    pub fn section_accent(&self, index: usize) -> Color32 {
        if !self.is_expressive() {
            return self.acc;
        }
        if self.dark {
            match index {
                0 => self.acc,
                1 => hex(0x58B4FF), // Pen, buttons & gestures: sky blue
                2 => hex(0x4ADE80), // Writing & erasing: emerald
                3 => hex(0xFBBF24), // Pages & notebooks: warm amber
                4 => hex(0xE879F9), // Colors: orchid/magenta
                5 => hex(0x2DD4BF), // Storage & backup: teal
                _ => hex(0xFB923C), // Help: tangerine
            }
        } else {
            match index {
                0 => self.acc,
                1 => hex(0x0284C7), // sky
                2 => hex(0x16A34A), // emerald
                3 => hex(0xD97706), // amber
                4 => hex(0xC026D3), // orchid
                5 => hex(0x0D9488), // teal
                _ => hex(0xEA580C), // warm orange
            }
        }
    }

    /// Three cheerful palette accents for the procedural theme preview tiles.
    pub const fn swatch_preview(&self) -> [Color32; 3] {
        [self.acc, self.add, self.star]
    }

    /// Light highlight on hover, matching the theme.
    pub fn hover(&self) -> Color32 {
        if self.dark {
            Color32::from_white_alpha(20)
        } else {
            Color32::from_black_alpha(15)
        }
    }

    pub fn hair(&self) -> Stroke {
        Stroke::new(0.5, self.line2)
    }

    /// egui colors and shapes matching the theme.
    pub fn visuals(&self) -> egui::Visuals {
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = self.bg;
        v.window_fill = self.surface;
        v.extreme_bg_color = self.surface;
        v.override_text_color = Some(self.ink);
        v.selection.bg_fill = self.accc;
        v.selection.stroke = Stroke::new(1.0, self.acc);
        v.hyperlink_color = self.acc;
        v.window_stroke = self.hair();
        v.widgets.noninteractive.bg_stroke = self.hair();
        // Menus and dialogs like the Android app (Material 3): rounded corners, soft shadow, hover in accent color.
        v.menu_corner_radius = egui::CornerRadius::same(14);
        v.window_corner_radius = egui::CornerRadius::same(18);
        v.popup_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark {
                if self.is_expressive() { 82 } else { 110 }
            } else {
                36
            }),
        };
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = egui::CornerRadius::same(10);
        }
        // Input fields stay visible as a surface even in menus (without border lines).
        v.text_edit_bg_color = Some(self.surface2.lerp_to_gamma(self.line, 0.35));
        v.widgets.hovered.weak_bg_fill = self.accc;
        v.widgets.hovered.bg_fill = self.accc;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.open.weak_bg_fill = self.accc;
        v.widgets.active.weak_bg_fill = self.accc.gamma_multiply(1.15);
        v
    }

    /// egui base settings matching the theme.
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(Self::CTX_STYLE_KEY), self.style));
        ctx.set_visuals(self.visuals());
        // Otherwise egui requests pass after pass over buttons with a tooltip until the pointer rests.
        // The wait after the last motion still applies, just with a timer instead of a loop.
        ctx.all_styles_mut(|style| {
            style.interaction.show_tooltips_only_when_still = false;
            // Touch: egui 0.37 lets every scroll area be dragged past its edge (up to a whole area away) and spring
            // back. In pen windows, pen bars and menus a tap or short swipe then threw the content around (GitHub
            // issue 2). Scrolling keeps coasting, but ends at the edge like everywhere else on Android and Windows.
            style.spacing.scroll.kinetic.rubber_band = false;
            // Tablet: no hover tooltips at all. A finger or the pen leaves the pointer resting where it tapped, and
            // the tooltip of that button then covered the tools next to it (GitHub #2: "this popup hides the eraser",
            // reported again after single buttons had lost theirs). Names stay readable as labels under the icons.
            if cfg!(target_os = "android") {
                style.interaction.tooltip_delay = f32::INFINITY;
            }
        });
    }
}

/// Menus in app style instead of egui's compact default (`egui::containers::menu::menu_style` sets the
/// inner padding to 2 × 0 points): rows about 36 points high, 15 point font, entries without a frame,
/// hover in accent color (from [`Theme::apply`]). Applies to submenus too, see [`AppMenu`].
pub fn menu_style(style: &mut egui::Style) {
    use egui::TextStyle;
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size.y = 36.0;
    style.spacing.item_spacing.y = 2.0;
    style.spacing.menu_margin = egui::Margin::same(8);
    style
        .text_styles
        .insert(TextStyle::Button, font(15.0, W::Regular));
    style
        .text_styles
        .insert(TextStyle::Body, font(15.0, W::Regular));
    style
        .text_styles
        .insert(TextStyle::Small, font(12.5, W::Regular));
    let w = &mut style.visuals.widgets;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_stroke = Stroke::NONE;
    w.active.bg_stroke = Stroke::NONE;
    w.open.bg_stroke = Stroke::NONE;
}

/// All app menus in the same style: `egui::Popup::menu(&r).app_menu().show(…)`. The marker in the
/// Ui stack makes submenus (`ui.menu_button`) get the app style too.
pub trait AppMenu {
    fn app_menu(self) -> Self;
}

impl AppMenu for egui::Popup<'_> {
    fn app_menu(self) -> Self {
        let config = egui::containers::menu::MenuConfig::new().style(menu_style);
        self.style(menu_style).info(
            egui::UiStackInfo::new(egui::UiKind::Menu)
                .with_tag_value(egui::containers::menu::MenuConfig::MENU_CONFIG_TAG, config),
        )
    }
}

/// Font weights as in the web app (Inter 400/500/600/700).
#[derive(Clone, Copy)]
pub enum W {
    Regular,
    Medium,
    Semi,
    #[allow(dead_code)] // 700, for headings in dialogs
    Bold,
    /// 800, for folder names on the tiles (Android: titleLarge ExtraBold)
    #[allow(dead_code)]
    Extra,
}

pub fn font(size: f32, w: W) -> FontId {
    let name = match w {
        W::Regular => return FontId::proportional(size),
        W::Medium => "inter500",
        W::Semi => "inter600",
        W::Bold => "inter700",
        W::Extra => "inter800",
    };
    FontId::new(size, FontFamily::Name(name.into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
}

/// All fonts of the app with their fallbacks; the PDF export takes them from here too (`text_render::pdf_fonts`).
pub fn font_definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 5] = [
        ("inter400", include_bytes!("../assets/inter-400.ttf")),
        ("inter500", include_bytes!("../assets/inter-500.ttf")),
        ("inter600", include_bytes!("../assets/inter-600.ttf")),
        ("inter700", include_bytes!("../assets/inter-700.ttf")),
        ("inter800", include_bytes!("../assets/inter-800.ttf")),
    ];
    for (name, data) in faces {
        defs.font_data
            .insert(name.into(), Arc::new(FontData::from_static(data)));
        if name != "inter400" {
            // Fall back to the built-in fonts for glyphs Inter lacks
            let mut chain = vec![name.to_string()];
            chain.extend(defs.families[&FontFamily::Proportional].iter().cloned());
            defs.families.insert(FontFamily::Name(name.into()), chain);
        }
    }
    defs.families
        .get_mut(&FontFamily::Proportional)
        .expect("Standardfamilie")
        .insert(0, "inter400".into());
    install_text_fonts(&mut defs);
    // A π that does not read like an "n" (`tools/signs_font.py`), before every font that has one of its own.
    defs.font_data.insert(
        "signs".into(),
        Arc::new(FontData::from_static(include_bytes!("../assets/signs.ttf"))),
    );
    for (family, chain) in defs.families.iter_mut() {
        if *family != FontFamily::Monospace {
            chain.insert(1.min(chain.len()), "signs".into());
        }
    }
    add_symbol_fallback(&mut defs);
    defs
}

/// Fonts for text fields (`text_render::font_id`): handwriting (Caveat) and serif (Noto Serif), each regular
/// and bold, each latin + latin-ext. Missing glyphs come from Inter or the built-in fonts.
pub const TEXT_FAMILIES: [(&str, [&str; 2]); 4] = [
    ("hand", ["caveat-latin-400", "caveat-latin-ext-400"]),
    ("hand700", ["caveat-latin-700", "caveat-latin-ext-700"]),
    ("serif", ["notoserif-latin-400", "notoserif-latin-ext-400"]),
    (
        "serif700",
        ["notoserif-latin-700", "notoserif-latin-ext-700"],
    ),
];

fn install_text_fonts(defs: &mut FontDefinitions) {
    let faces: [(&str, &'static [u8]); 8] = [
        (
            "caveat-latin-400",
            include_bytes!("../assets/caveat-latin-400.ttf"),
        ),
        (
            "caveat-latin-ext-400",
            include_bytes!("../assets/caveat-latin-ext-400.ttf"),
        ),
        (
            "caveat-latin-700",
            include_bytes!("../assets/caveat-latin-700.ttf"),
        ),
        (
            "caveat-latin-ext-700",
            include_bytes!("../assets/caveat-latin-ext-700.ttf"),
        ),
        (
            "notoserif-latin-400",
            include_bytes!("../assets/notoserif-latin-400.ttf"),
        ),
        (
            "notoserif-latin-ext-400",
            include_bytes!("../assets/notoserif-latin-ext-400.ttf"),
        ),
        (
            "notoserif-latin-700",
            include_bytes!("../assets/notoserif-latin-700.ttf"),
        ),
        (
            "notoserif-latin-ext-700",
            include_bytes!("../assets/notoserif-latin-ext-700.ttf"),
        ),
    ];
    for (name, data) in faces {
        defs.font_data
            .insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    let fallback = defs.families[&FontFamily::Proportional].clone();
    for (family, faces) in TEXT_FAMILIES {
        let mut chain: Vec<String> = faces.iter().map(|f| f.to_string()).collect();
        chain.extend(fallback.iter().cloned());
        defs.families.insert(FontFamily::Name(family.into()), chain);
    }
}

/// Arrows (→ ⇒ ↔ ⇔ ←) and shapes (● ◦ ▪) are missing from Inter, Caveat, Noto Serif and the built-in
/// proportional fonts (otherwise "NOGLYPH"). The built-in monospace font Hack has them: as the last fallback
/// in every family, so they appear everywhere (lists, arrows while typing, buttons).
fn add_symbol_fallback(defs: &mut FontDefinitions) {
    const SYMBOLS: &str = "Hack";
    if !defs.font_data.contains_key(SYMBOLS) {
        return;
    }
    for (family, chain) in defs.families.iter_mut() {
        if *family != FontFamily::Monospace && !chain.iter().any(|f| f == SYMBOLS) {
            chain.push(SYMBOLS.into());
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// A sign the fonts lack shows as an empty box (`Tₛ` once did).
    #[test]
    fn the_interface_has_no_text_with_a_missing_sign() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let table = include_str!("../i18n/en.tsv");
        let mut missing: std::collections::BTreeMap<char, &str> = Default::default();
        ctx.fonts_mut(|f| {
            for line in table.lines().filter(|l| !l.starts_with('#')) {
                for c in line.chars().filter(|c| !c.is_whitespace()) {
                    if !f.has_glyph(&FontId::proportional(14.), c) {
                        missing.entry(c).or_insert(line);
                    }
                }
            }
        });
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn all_themes_meet_wcag_aa_contrast_for_text_and_accents() {
        fn luminance(c: Color32) -> f64 {
            let ch = |v: u8| {
                let s = f64::from(v) / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        }
        fn contrast(a: Color32, b: Color32) -> f64 {
            let (la, lb) = (luminance(a), luminance(b));
            let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
            (hi + 0.05) / (lo + 0.05)
        }
        for style in ThemeStyle::ALL {
            for dark in [false, true] {
                let t = style.theme(dark);
                assert_eq!(t.style, style);
                assert_eq!(t.dark, dark);
                for (name, fg, bg) in [
                    ("ink/bg", t.ink, t.bg),
                    ("ink/surface", t.ink, t.surface),
                    ("ink/surface2", t.ink, t.surface2),
                    ("ink/head", t.ink, t.head),
                    ("ink/toolbar", t.ink, t.toolbar),
                    ("muted/bg", t.muted, t.bg),
                    ("muted/surface", t.muted, t.surface),
                    ("onacc/acc", t.onacc, t.acc),
                    ("acc/surface", t.acc, t.surface),
                    ("acc/accc", t.acc, t.accc),
                ] {
                    let ratio = contrast(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "{style:?} dark={dark} {name}: contrast {ratio:.2} < 4.5"
                    );
                }
            }
        }
    }

    #[test]
    fn from_ctx_returns_the_applied_theme_style() {
        let ctx = egui::Context::default();
        Theme::ATELIER_DARK.apply(&ctx);
        let active = Theme::from_ctx(&ctx);
        assert_eq!(active.style, ThemeStyle::Atelier);
        assert!(active.dark);
    }

    /// Windowless capture of an app-style menu (same frame as all context and popup menus):
    /// `cargo test -p kritzel-desktop --lib menu_snapshot -- --ignored`, images under `target/onenote-qa/`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn menu_snapshot() {
        use crate::qa_render;
        for (dark, name) in [(false, "menue-hell"), (true, "menue-dunkel")] {
            let th = if dark { Theme::DARK } else { Theme::LIGHT };
            let ctx = egui::Context::default();
            install_fonts(&ctx);
            th.apply(&ctx);
            let mut output = None;
            let mut text = "Woche 1".to_string();
            for frame in 0..3 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(480., 520., frame), |ui| {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                    egui::Area::new(egui::Id::unique("menu"))
                        .fixed_pos(egui::pos2(24.0, 24.0))
                        .show(ui.ctx(), |ui| {
                            menu_style(ui.style_mut());
                            egui::Frame::menu(ui.style()).show(ui, |ui| {
                                ui.set_min_width(260.0);
                                ui.with_layout(
                                    egui::Layout::top_down_justified(egui::Align::Min),
                                    |ui| {
                                        let _ = ui.button("Öffnen");
                                        let _ = ui.button("Auswählen");
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut text)
                                                    .desired_width(150.0),
                                            );
                                            let _ = ui.button("Umbenennen");
                                        });
                                        let _ = ui.button("In Ordner verschieben");
                                        let _ = ui.button("Zu Favoriten");
                                        let _ = ui.button("Duplizieren");
                                        ui.separator();
                                        let _ = ui.button(
                                            egui::RichText::new("In den Papierkorb").color(th.err),
                                        );
                                    },
                                );
                            });
                        });
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 480., 520., name);
        }
    }
}

/// Show keyboard shortcuts only where there is a keyboard (not on the tablet app build).
pub fn key_hint(keys: &'static str) -> &'static str {
    if cfg!(target_os = "android") {
        ""
    } else {
        keys
    }
}
