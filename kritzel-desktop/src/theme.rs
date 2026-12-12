//! Design system "Ruhiges Papier" (calm paper) like the Android app (`Theme.kt`) and `kritzel-web/src/style.css`:
//! colors
//! light/dark, font Inter.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Theme {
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
            color: Color32::from_black_alpha(if self.dark { 110 } else { 40 }),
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
    add_symbol_fallback(&mut defs);
    ctx.set_fonts(defs);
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
