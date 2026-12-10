//! Color picker in the app's style (like the legacy Android app's `ColorPickerDialog`: hue, saturation, value and hex
//! value): color field for saturation and value, hue bar, preview and hex input. Computation (HSV, hex) lives in the
//! core (`kritzel_core::palette`), here only drawing and interaction. Costs only while the picker is open.
use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2,
};
use kritzel_core::palette::{argb_to_hsv, hex, hsv_to_argb, parse_hex};

/// State of a color picker. The hue is kept even when saturation or value is zero.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorPicker {
    hue: f32,
    saturation: f32,
    value: f32,
    /// Text in the hex field; it may be invalid while typing.
    hex: String,
    /// Color from which `hex` was last written (otherwise the field follows the color).
    hex_for: u32,
}

impl Default for ColorPicker {
    fn default() -> Self {
        Self::new(0xFF2F_6BFF)
    }
}

/// Sizes chosen so that finger and pen hit the handles.
const FIELD_H: f32 = 150.0;
const BAR_H: f32 = 18.0;
const RADIUS: u8 = 6;

impl ColorPicker {
    pub fn new(color: u32) -> Self {
        let (hue, saturation, value) = argb_to_hsv(color);
        Self {
            hue,
            saturation,
            value,
            hex: hex(color),
            hex_for: color | 0xFF00_0000,
        }
    }

    /// Opaque ARGB color.
    pub fn color(&self) -> u32 {
        hsv_to_argb(self.hue, self.saturation, self.value)
    }

    /// Take over another color (e.g. tapping a palette color); the hue of gray colors is kept.
    pub fn set_color(&mut self, color: u32) {
        let (hue, saturation, value) = argb_to_hsv(color);
        if saturation > 0.0 && value > 0.0 {
            self.hue = hue;
        }
        self.saturation = saturation;
        self.value = value;
        self.hex = hex(color);
        self.hex_for = color | 0xFF00_0000;
    }

    /// Draws the picker on a card (`th.surface`). Returns `true` if the color changed.
    pub fn ui(&mut self, ui: &mut egui::Ui, th: &Theme) -> bool {
        self.ui_on(ui, th, th.surface)
    }

    /// Like [`Self::ui`] on a different background (`background` rounds the corners of the color field and hue bar).
    /// Width: available width, at most 360.
    pub fn ui_on(&mut self, ui: &mut egui::Ui, th: &Theme, background: Color32) -> bool {
        let before = self.color();
        let width = ui.available_width().clamp(200.0, 360.0);
        // Color field: saturation horizontally, value vertically.
        let (field, response) =
            ui.allocate_exact_size(vec2(width, FIELD_H), Sense::click_and_drag());
        if let Some(at) = response.interact_pointer_pos().filter(|_| {
            response.dragged() || response.clicked() || response.is_pointer_button_down_on()
        }) {
            self.saturation = ((at.x - field.left()) / field.width()).clamp(0.0, 1.0);
            self.value = 1.0 - ((at.y - field.top()) / field.height()).clamp(0.0, 1.0);
        }
        paint_field(ui.painter(), field, self.hue, th, background);
        let knob = pos2(
            field.left() + self.saturation * field.width(),
            field.top() + (1.0 - self.value) * field.height(),
        );
        paint_knob(ui.painter(), knob, argb(self.color()));
        ui.add_space(10.0);
        // Hue bar.
        let (bar, response) = ui.allocate_exact_size(vec2(width, BAR_H), Sense::click_and_drag());
        if let Some(at) = response.interact_pointer_pos().filter(|_| {
            response.dragged() || response.clicked() || response.is_pointer_button_down_on()
        }) {
            self.hue = ((at.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * 360.0;
        }
        paint_hue_bar(ui.painter(), bar, th, background);
        paint_knob(
            ui.painter(),
            pos2(bar.left() + self.hue / 360.0 * bar.width(), bar.center().y),
            argb(hsv_to_argb(self.hue, 1.0, 1.0)),
        );
        ui.add_space(12.0);
        // Preview and hex value.
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 16.0, argb(self.color()));
            ui.painter()
                .circle_stroke(dot.center(), 16.0, Stroke::new(1.0, th.line2));
            ui.add_space(4.0);
            let color = self.color();
            if self.hex_for != color {
                self.hex = hex(color);
                self.hex_for = color;
            }
            let valid = parse_hex(&self.hex).is_some();
            let edit = egui::TextEdit::singleline(&mut self.hex)
                .font(font(15.0, W::Medium))
                .desired_width(110.0)
                .char_limit(9)
                .hint_text(crate::i18n::t("#RRGGBB"))
                .margin(egui::Margin::symmetric(10, 7));
            let field = ui
                .add(edit)
                .on_hover_text(crate::i18n::t("Hex-Wert, z. B. #2F6BFF oder #F80"));
            if cfg!(target_os = "android") && field.has_focus() {
                field.scroll_to_me(Some(egui::Align::Center));
            }
            if !valid {
                ui.painter().rect_stroke(
                    field.rect,
                    CornerRadius::same(6),
                    Stroke::new(1.5, Color32::from_rgb(0xE5, 0x38, 0x4D)),
                    StrokeKind::Outside,
                );
            }
            if field.changed()
                && let Some(parsed) = parse_hex(&self.hex)
            {
                let text = std::mem::take(&mut self.hex);
                self.set_color(parsed);
                // What the user types (e.g. lowercase, without #) stays as typed.
                self.hex = text;
            }
            if field.lost_focus() && valid {
                self.hex = hex(self.color());
            }
            ui.label(
                egui::RichText::new(if valid {
                    ""
                } else {
                    crate::i18n::t("ungültig")
                })
                .font(font(12.0, W::Medium))
                .color(Color32::from_rgb(0xE5, 0x38, 0x4D)),
            );
        });
        self.color() != before
    }
}

fn argb(color: u32) -> Color32 {
    let [_, r, g, b] = color.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Color field as a mesh: top left white, top right full hue, bottom black. Row by row so that the transition
/// to black stays even (a single quad blends the corners inaccurately).
fn paint_field(painter: &egui::Painter, rect: Rect, hue: f32, th: &Theme, background: Color32) {
    const ROWS: usize = 12;
    const COLS: usize = 12;
    let mut mesh = Mesh::default();
    for row in 0..=ROWS {
        let v = 1.0 - row as f32 / ROWS as f32;
        for col in 0..=COLS {
            let s = col as f32 / COLS as f32;
            let at = pos2(
                rect.left() + s * rect.width(),
                rect.top() + (1.0 - v) * rect.height(),
            );
            mesh.colored_vertex(at, argb(hsv_to_argb(hue, s, v)));
        }
    }
    let stride = (COLS + 1) as u32;
    for row in 0..ROWS as u32 {
        for col in 0..COLS as u32 {
            let a = row * stride + col;
            mesh.add_triangle(a, a + 1, a + stride);
            mesh.add_triangle(a + 1, a + stride + 1, a + stride);
        }
    }
    painter.add(mesh);
    round_frame(painter, rect, th, background);
}

fn paint_hue_bar(painter: &egui::Painter, rect: Rect, th: &Theme, background: Color32) {
    const STEPS: usize = 24;
    let mut mesh = Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let x = rect.left() + t * rect.width();
        let color = argb(hsv_to_argb(t * 360.0, 1.0, 1.0));
        mesh.colored_vertex(pos2(x, rect.top()), color);
        mesh.colored_vertex(pos2(x, rect.bottom()), color);
    }
    for i in 0..STEPS as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    painter.add(mesh);
    round_frame(painter, rect, th, background);
}

/// Round corners over a square gradient: cover the corners with the background color, then a thin line. The cover
/// extends only `RADIUS / 2` beyond the field (the edge of the card or menu stays free).
fn round_frame(painter: &egui::Painter, rect: Rect, th: &Theme, background: Color32) {
    let r = f32::from(RADIUS);
    painter.rect_stroke(
        rect.expand(r / 4.0),
        CornerRadius::same(RADIUS + RADIUS / 4),
        Stroke::new(r / 2.0, background),
        StrokeKind::Middle,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS),
        Stroke::new(1.0, th.line2),
        StrokeKind::Inside,
    );
}

/// Handle: white ring with a dark border, the color inside. Visible on light and dark colors.
fn paint_knob(painter: &egui::Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 9.0, Color32::from_black_alpha(60));
    painter.circle_filled(at, 8.0, Color32::WHITE);
    painter.circle_filled(at, 5.5, color);
}

/// One row of the palette choice: name and as many color dots as fit the width. `selected` highlights it.
pub fn palette_row(
    ui: &mut egui::Ui,
    th: &Theme,
    name: &str,
    colors: &[u32],
    selected: bool,
) -> egui::Response {
    let width = ui.available_width().max(220.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(10), th.accc);
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(10), th.hover());
    }
    painter.text(
        pos2(rect.left() + 12.0, rect.top() + 13.0),
        Align2::LEFT_CENTER,
        crate::i18n::tx(name),
        font(13.0, if selected { W::Semi } else { W::Medium }),
        if selected { th.acc } else { th.ink },
    );
    if colors.is_empty() {
        painter.text(
            pos2(rect.left() + 12.0, rect.bottom() - 12.0),
            Align2::LEFT_CENTER,
            crate::i18n::t("noch leer"),
            font(11.0, W::Regular),
            th.muted,
        );
    }
    // Leave room for "+n" at the end in case not all fit.
    let fit = ((rect.width() - 60.0) / 18.0).floor().max(1.0) as usize;
    let shown = colors.len().min(fit);
    for (i, color) in colors.iter().take(shown).enumerate() {
        let at = pos2(rect.left() + 18.0 + i as f32 * 18.0, rect.bottom() - 12.0);
        painter.circle_filled(at, 7.0, argb(*color));
        painter.circle_stroke(at, 7.0, Stroke::new(0.5, th.line2));
    }
    if colors.len() > shown {
        painter.text(
            pos2(
                rect.left() + 18.0 + shown as f32 * 18.0,
                rect.bottom() - 12.0,
            ),
            Align2::LEFT_CENTER,
            format!("+{}", colors.len() - shown),
            font(11.0, W::Medium),
            th.muted,
        );
    }
    response
}

/// Small palette choice (settings "Paletten", user wish 2026-12-10): a button with the chosen palette's colors and
/// name, a click lists all palettes with their colors. `first` is an extra entry before them (e.g. "Wie Stift" =
/// `None`). Returns the new choice once one is clicked.
pub fn palette_picker(
    ui: &mut egui::Ui,
    th: &Theme,
    id: &str,
    current: Option<i32>,
    first: Option<(&str, &[u32])>,
    choices: &[(i32, String, Vec<u32>)],
) -> Option<Option<i32>> {
    let (name, colors): (&str, &[u32]) = match current {
        None => first.unwrap_or(("", &[])),
        Some(index) => choices
            .iter()
            .find(|(i, ..)| *i == index)
            .map_or(("", &[][..]), |(_, name, colors)| (name.as_str(), colors)),
    };
    // Tablet: a 48 dp target (touch); PC: as high as the other setting controls.
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        36.0
    };
    let (rect, response) = ui.allocate_exact_size(vec2(260.0, height), Sense::click());
    let response = response.on_hover_text(crate::i18n::t("Palette wählen"));
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(10),
        if response.hovered() {
            th.hover()
        } else {
            th.surface2
        },
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, th.line2),
        StrokeKind::Inside,
    );
    // Up to eight colors as dots, then the name, a chevron at the end.
    let shown = colors.len().min(8);
    for (i, color) in colors.iter().take(shown).enumerate() {
        let at = pos2(rect.left() + 16.0 + i as f32 * 12.0, rect.center().y);
        painter.circle_filled(at, 5.5, argb(*color));
        painter.circle_stroke(at, 5.5, Stroke::new(0.5, th.line2));
    }
    let text_left = rect.left() + 16.0 + shown.max(1) as f32 * 12.0 + 4.0;
    let galley = painter.layout_no_wrap(crate::i18n::tx(name), font(13.0, W::Medium), th.ink);
    let clip = Rect::from_min_max(
        pos2(text_left, rect.top()),
        pos2(rect.right() - 26.0, rect.bottom()),
    );
    painter.with_clip_rect(clip).galley(
        pos2(text_left, rect.center().y - galley.size().y / 2.0),
        galley,
        th.ink,
    );
    let tip = pos2(rect.right() - 14.0, rect.center().y + 3.0);
    painter.add(egui::Shape::convex_polygon(
        vec![tip, tip + vec2(-5.0, -6.0), tip + vec2(5.0, -6.0)],
        th.muted,
        Stroke::NONE,
    ));
    let mut chosen = None;
    egui::Popup::menu(&response)
        .id(ui.make_persistent_id(("palette_picker", id)))
        .show(|ui| {
            ui.set_width(280.0);
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    if let Some((name, colors)) = first
                        && palette_row(ui, th, name, colors, current.is_none()).clicked()
                    {
                        chosen = Some(None);
                    }
                    for (index, name, colors) in choices {
                        if palette_row(ui, th, name, colors, current == Some(*index)).clicked() {
                            chosen = Some(Some(*index));
                        }
                    }
                });
        });
    chosen
}

/// All selectable palettes (built-in first, then custom) as (number for `palette_index`, name, colors).
pub fn palette_choices(s: &kritzel_core::settings::Settings) -> Vec<(i32, String, Vec<u32>)> {
    let builtin = kritzel_core::palette::ALL
        .iter()
        .enumerate()
        .map(|(i, p)| (i as i32, p.name.to_owned(), p.colors.to_vec()));
    let custom = s.custom_palettes().into_iter().enumerate().map(|(i, p)| {
        (
            kritzel_core::palette::CUSTOM_INDEX + i as i32,
            p.name.clone(),
            p.argb(),
        )
    });
    builtin.chain(custom).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two frames: the first lays out the field (remember the origin), the second presses at `offset` inside it.
    fn press(picker: &mut ColorPicker, offset: egui::Vec2) {
        let ctx = egui::Context::default();
        let mut origin = Pos2::ZERO;
        let raw = |events| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw(Vec::new()), |ui| {
            origin = ui.cursor().min;
            picker.ui(ui, &Theme::LIGHT);
        });
        output.textures_delta.clear();
        let at = origin + offset;
        let mut output = ctx.run_ui(
            raw(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ]),
            |ui| {
                picker.ui(ui, &Theme::LIGHT);
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn hex_entry_sets_the_color_and_the_field_follows_it() {
        let mut picker = ColorPicker::new(0xFFE5_384D);
        assert_eq!(picker.hex, "#E5384D");
        picker.set_color(parse_hex("12b8d8").unwrap());
        assert_eq!(picker.color(), 0xFF12_B8D8);
        assert_eq!(picker.hex, "#12B8D8");
    }

    #[test]
    fn grey_keeps_the_hue_and_the_field_sets_saturation_and_value() {
        let mut picker = ColorPicker::new(0xFF00_FF00);
        picker.set_color(0xFF80_8080);
        picker.set_color(0xFF00_0000);
        assert!(
            (picker.hue - 120.0).abs() < 0.5,
            "Farbton bleibt bei Grau und Schwarz"
        );
        // Top right of the color field: full saturation and value in the kept hue (green).
        press(&mut picker, vec2(359.0, 1.0));
        assert!(
            picker.saturation > 0.95 && picker.value > 0.95,
            "{picker:?}"
        );
        let [_, r, g, b] = picker.color().to_be_bytes();
        assert!(g > 240 && r < 20 && b < 20, "{:08X}", picker.color());
        // Middle of the hue bar: cyan (180°).
        press(&mut picker, vec2(180.0, FIELD_H + 10.0 + BAR_H / 2.0));
        assert!((picker.hue - 180.0).abs() < 3.0, "{}", picker.hue);
    }

    /// Colors of the example palette "Vorlesung" (lecture): black for text, muted colors for highlights and sketches.
    const LECTURE: [u32; 10] = [
        0xFF14_161A,
        0xFF1F_4E9C,
        0xFFC6_2828,
        0xFF2E_7D32,
        0xFFEF_6C00,
        0xFF6A_1B9A,
        0xFF00_838F,
        0xFF5D_4037,
        0xFF75_7575,
        0xFFAD_1457,
    ];

    fn examples() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/paletten")
    }

    /// Regenerates `claude/beispiele/paletten/Kritzel Vorlesung.gpl`:
    /// `cargo test -p kritzel-desktop --lib example_palette -- --ignored`.
    #[test]
    #[ignore = "Schreibt die Beispielpalette ins Repo"]
    fn example_palette() {
        let text = kritzel_core::palette::to_gpl("Kritzel Vorlesung", &LECTURE);
        std::fs::write(examples().join("Kritzel Vorlesung.gpl"), text).unwrap();
    }

    #[test]
    fn example_palettes_import_with_their_names() {
        let mut settings = kritzel_core::settings::Settings::default();
        for (file, name, colors) in [
            ("Xournal++ Standard.gpl", "Xournal++ Standard", 11),
            ("Kritzel Vorlesung.gpl", "Kritzel Vorlesung", LECTURE.len()),
        ] {
            let text = std::fs::read_to_string(examples().join(file)).unwrap();
            let report = settings.import_gpl(&text, "Datei").unwrap();
            assert_eq!(report.name, name);
            assert_eq!(report.colors, colors);
            assert_eq!(report.skipped, 0);
        }
        assert_eq!(settings.palette_name(), "Kritzel Vorlesung");
        assert_eq!(settings.palette_colors(), LECTURE);
    }
}
