//! Tool row of the "Goodnotes-Stil" (classic view, user request 2026-11-30): with a pen, the marker or the eraser
//! chosen, a second row floats below the header bar. Pen: the pen kinds | three presets (width and stroke type) | the
//! colors. Marker: three widths | the colors. Eraser: mode | advanced settings | three sizes. Pen, color and preset
//! are chosen independently (the rules and the stored presets are in the core, `tool_bar`). Tapping the chosen
//! preset opens its menu (width slider, stroke type), tapping the chosen color mixes a new one.
use super::*;
use kritzel_core::tool_bar::{self, PenSlot};

/// Pen kinds in the pen row (the marker has its own header button).
const ROW_PENS: [&str; 6] = [
    "BALLPOINT",
    "FOUNTAIN",
    "PENCIL",
    "BRUSH",
    "CALLIGRAPHY",
    "CRAYON",
];
const DASH_NAMES: [&str; 4] = ["Durchgezogen", "Gestrichelt", "Gepunktet", "Strich-Punkt"];
const ROW_H: f32 = 44.0;
const BTN: f32 = 38.0;

/// Open menu of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowMenu {
    /// Width (and stroke type) of the chosen preset.
    Slot,
    /// New color (mixer), anchored at the chosen color or "+".
    Color,
    /// Eraser mode: whole stroke or pixel.
    EraserMode,
    /// Eraser filter, auto-deselect, clear page.
    EraserAdvanced,
}

/// Which row the current tool shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Pen,
    Marker,
    Eraser,
}

fn argb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Line of a preset in the row and its menu: width (capped for the button) and stroke type.
fn line_preview(p: &egui::Painter, a: Pos2, b: Pos2, width: f32, dash: i64, color: Color32) {
    let stroke = Stroke::new(width, color);
    let len = b.x - a.x;
    match dash {
        1 => {
            let mut x = a.x;
            while x < b.x {
                p.line_segment([pos2(x, a.y), pos2((x + 6.0).min(b.x), a.y)], stroke);
                x += 10.0;
            }
        }
        2 => {
            let n = (len / 6.0).floor().max(1.0) as usize;
            for i in 0..=n {
                p.circle_filled(
                    pos2(a.x + len * i as f32 / n as f32, a.y),
                    (width / 2.0).max(1.0),
                    color,
                );
            }
        }
        3 => {
            let mut x = a.x;
            while x < b.x {
                p.line_segment([pos2(x, a.y), pos2((x + 8.0).min(b.x), a.y)], stroke);
                p.circle_filled(pos2(x + 12.0, a.y), (width / 2.0).max(1.0), color);
                x += 17.0;
            }
        }
        _ => {
            p.line_segment([a, b], stroke);
        }
    }
}

impl Editor {
    fn row_kind(&self) -> Option<Row> {
        match self.tool {
            Tool::Pen("HIGHLIGHTER") => Some(Row::Marker),
            Tool::Pen(_) => Some(Row::Pen),
            Tool::Eraser => Some(Row::Eraser),
            _ => None,
        }
    }

    /// Takes the chosen presets over into the tools (after reading the settings and when a preset changes).
    pub(crate) fn apply_tool_bar(&mut self) {
        let PenSlot { w, dash } = self.tool_bar.pen();
        self.pen_w = w;
        self.pen_dash = dash;
        self.hl_w = self.tool_bar.marker();
        self.eraser_radius = self.tool_bar.eraser();
        if let Some(right) = &mut self.split.editor {
            right.pen_w = self.pen_w;
            right.pen_dash = self.pen_dash;
            right.hl_w = self.hl_w;
            right.eraser_radius = self.eraser_radius;
        }
        self.tool_bar_changed = true;
    }

    /// Room the row takes at the top of the canvas (last frame), so the pen does not start on it.
    pub(super) fn tool_row_block(&self) -> Option<Rect> {
        (self.goodnotes && self.row_kind().is_some())
            .then_some(self.tool_row_rect)
            .flatten()
    }

    /// Draws the row centered below the header bar over `canvas`, and its menus.
    pub(super) fn tool_row(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons, canvas: Rect) {
        let Some(row) = self.row_kind().filter(|_| self.goodnotes) else {
            self.tool_row_rect = None;
            self.row_menu = None;
            return;
        };
        // Width of the row from its parts (drawn centered).
        let sep = 17.0;
        let colors = self.palette.len() as f32 + 1.0;
        let width = 16.0
            + match row {
                Row::Pen => ROW_PENS.len() as f32 * BTN + sep + 3.0 * 46.0 + sep + colors * 34.0,
                Row::Marker => 3.0 * 46.0 + sep + colors * 34.0,
                Row::Eraser => 156.0 + BTN + sep + 3.0 * 46.0,
            };
        let rect = Rect::from_center_size(
            pos2(canvas.center().x, canvas.top() + 10.0 + ROW_H / 2.0),
            vec2(width, ROW_H),
        );
        self.tool_row_rect = Some(rect);
        // The row is an Area over the canvas: it takes its clicks itself and lies below its menus.
        egui::Area::new(egui::Id::unique("kritzel_tool_row_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                ui.allocate_rect(rect, Sense::hover());
                let p = ui.painter().clone();
                p.rect_filled(
                    rect.translate(vec2(0.0, 3.0)),
                    CornerRadius::same(16),
                    Color32::from_black_alpha(if th.dark { 90 } else { 34 }),
                );
                p.rect_filled(rect, CornerRadius::same(16), th.surface2);
                let mut x = rect.left() + 8.0;
                let cy = rect.center().y;
                match row {
                    Row::Pen => {
                        x = self.row_pens(ui, &p, th, x, cy);
                        x = row_separator(&p, th, x, cy);
                        x = self.row_slots(ui, &p, th, row, x, cy);
                        x = row_separator(&p, th, x, cy);
                        self.row_colors(ui, &p, th, icons, row, x, cy);
                    }
                    Row::Marker => {
                        x = self.row_slots(ui, &p, th, row, x, cy);
                        x = row_separator(&p, th, x, cy);
                        self.row_colors(ui, &p, th, icons, row, x, cy);
                    }
                    Row::Eraser => {
                        x = self.row_eraser_mode(ui, &p, th, icons, x, cy);
                        x = self.row_eraser_advanced(ui, &p, th, icons, x, cy);
                        x = row_separator(&p, th, x, cy);
                        self.row_slots(ui, &p, th, row, x, cy);
                    }
                }
            });
        self.row_menus(ui, th, icons, row);
    }

    fn row_pens(&mut self, ui: &mut Ui, p: &egui::Painter, th: &Theme, mut x: f32, cy: f32) -> f32 {
        for kind in ROW_PENS {
            let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
            let resp = ui
                .interact(r, egui::Id::unique(("row_pen", kind)), Sense::click())
                .on_hover_text(crate::i18n::tx(kritzel_core::pen_presets::kind_label(kind)));
            let on = self.tool == Tool::Pen(kind);
            if on {
                p.rect_filled(r, CornerRadius::same(10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(10), th.hover());
            }
            if !self.symbol_art.paint_symbol(
                p,
                r.center(),
                26.0,
                kind,
                argb(self.pen_color),
                th.dark,
            ) {
                p.circle_filled(r.center(), 5.0, argb(self.pen_color));
            }
            if resp.clicked() && !on {
                // Another pen: color and preset stay.
                self.select_tool(Tool::Pen(kind));
            }
            x += BTN;
        }
        x
    }

    fn row_slots(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        row: Row,
        mut x: f32,
        cy: f32,
    ) -> f32 {
        let chosen = match row {
            Row::Pen => self.tool_bar.pen_slot,
            Row::Marker => self.tool_bar.marker_slot,
            Row::Eraser => self.tool_bar.eraser_slot,
        };
        for slot in 0..3 {
            let r = Rect::from_center_size(pos2(x + 23.0, cy), vec2(42.0, BTN));
            let tip = match row {
                Row::Pen => {
                    let s = self.tool_bar.pen[slot];
                    format!(
                        "{} pt · {}",
                        fmt_w(s.w),
                        crate::i18n::tx(DASH_NAMES[s.dash as usize])
                    )
                }
                Row::Marker => format!("{} pt", fmt_w(self.tool_bar.marker[slot])),
                Row::Eraser => format!("{} pt", fmt_w(self.tool_bar.eraser[slot])),
            };
            let resp = ui
                .interact(r, egui::Id::unique(("row_slot", slot)), Sense::click())
                .on_hover_text(if slot == chosen {
                    format!(
                        "{tip} · {}",
                        crate::i18n::t("nochmal tippen: Dicke und Strichart")
                    )
                } else {
                    tip
                });
            if slot == chosen {
                p.rect_filled(r, CornerRadius::same(10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(10), th.hover());
            }
            let ink = if slot == chosen { th.acc } else { th.ink };
            match row {
                Row::Pen => {
                    let s = self.tool_bar.pen[slot];
                    let w = (s.w as f32 * 0.9).clamp(1.0, 7.0);
                    line_preview(
                        p,
                        pos2(r.left() + 9.0, cy),
                        pos2(r.right() - 9.0, cy),
                        w,
                        s.dash,
                        ink,
                    );
                }
                Row::Marker => {
                    let w = (self.tool_bar.marker[slot] as f32 * 0.45).clamp(3.0, 14.0);
                    p.line_segment(
                        [pos2(r.left() + 10.0, cy), pos2(r.right() - 10.0, cy)],
                        Stroke::new(w, argb(self.hl_color).gamma_multiply(0.55)),
                    );
                }
                Row::Eraser => {
                    // Eraser size as a circle (like Goodnotes), largest fills the button.
                    let radius = (self.tool_bar.eraser[slot] as f32 * 0.45).clamp(4.0, 16.0);
                    p.circle_filled(r.center(), radius, th.surface);
                    p.circle_stroke(
                        r.center(),
                        radius,
                        Stroke::new(if slot == chosen { 2.5 } else { 1.5 }, ink),
                    );
                }
            }
            if resp.clicked() {
                if slot == chosen {
                    self.row_menu = match self.row_menu {
                        Some(RowMenu::Slot) => None,
                        _ => Some(RowMenu::Slot),
                    };
                    self.row_menu_anchor = r.center_bottom();
                } else {
                    match row {
                        Row::Pen => self.tool_bar.pen_slot = slot,
                        Row::Marker => self.tool_bar.marker_slot = slot,
                        Row::Eraser => self.tool_bar.eraser_slot = slot,
                    }
                    self.row_menu = None;
                    self.apply_tool_bar();
                }
            }
            x += 46.0;
        }
        x
    }

    #[allow(clippy::too_many_arguments)]
    fn row_colors(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        row: Row,
        mut x: f32,
        cy: f32,
    ) {
        let current = if row == Row::Marker {
            self.hl_color
        } else {
            self.pen_color
        } | 0xFF00_0000;
        for index in 0..self.palette.len() {
            let c = self.palette[index];
            let ctr = pos2(x + 17.0, cy);
            let resp = ui.interact(
                Rect::from_center_size(ctr, vec2(32.0, BTN)),
                egui::Id::unique(("row_color", index)),
                Sense::click(),
            );
            let on = current == (c | 0xFF00_0000);
            p.circle_filled(ctr, 12.0, argb(c));
            p.circle_stroke(ctr, 12.0, Stroke::new(0.5, th.line2));
            if on {
                p.circle_stroke(ctr, 15.5, Stroke::new(2.5, th.acc));
                // Chosen color: a chevron, tapping it again mixes a new color (like Goodnotes).
                icons.paint(p, ctr, 14.0, "a_arrowDropDown", contrast_ink(c));
            } else if resp.hovered() {
                p.circle_stroke(ctr, 14.5, Stroke::new(1.5, th.line2));
            }
            if resp.clicked() {
                if on {
                    self.open_row_color(c, ctr);
                } else {
                    self.set_row_color(row, c);
                }
            }
            x += 34.0;
        }
        let plus = pos2(x + 17.0, cy);
        let resp = ui
            .interact(
                Rect::from_center_size(plus, vec2(32.0, BTN)),
                egui::Id::unique("row_color_plus"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Eigene Farbe mischen (mit Hex-Wert)"));
        p.circle_stroke(
            plus,
            12.0,
            Stroke::new(1.2, if resp.hovered() { th.acc } else { th.line2 }),
        );
        icons.paint(p, plus, 16.0, "m_add", th.ink);
        if resp.clicked() {
            self.open_row_color(current, plus);
        }
    }

    fn set_row_color(&mut self, row: Row, c: u32) {
        if row == Row::Marker {
            self.hl_color = c;
        } else {
            self.pen_color = c;
        }
    }

    fn open_row_color(&mut self, color: u32, at: Pos2) {
        self.row_menu = match self.row_menu {
            Some(RowMenu::Color) => None,
            _ => Some(RowMenu::Color),
        };
        self.row_mixer = Some(crate::color_picker::ColorPicker::new(color));
        self.row_menu_anchor = at + vec2(0.0, 20.0);
    }

    fn row_eraser_mode(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x: f32,
        cy: f32,
    ) -> f32 {
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(152.0, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_eraser_mode"), Sense::click())
            .on_hover_text(crate::i18n::t("Was der Radierer entfernt"));
        p.rect_filled(
            r,
            CornerRadius::same(10),
            if resp.hovered() {
                th.hover()
            } else {
                th.surface
            },
        );
        icons.paint(p, pos2(r.left() + 18.0, cy), 20.0, "g_erase", th.ink);
        let label = if self.eraser_pixel {
            "Pixel"
        } else {
            "Ganzer Strich"
        };
        p.text(
            pos2(r.left() + 34.0, cy),
            Align2::LEFT_CENTER,
            crate::i18n::tx(label),
            font(13.0, W::Semi),
            th.ink,
        );
        icons.paint(
            p,
            pos2(r.right() - 12.0, cy),
            16.0,
            "a_arrowDropDown",
            th.muted,
        );
        if resp.clicked() {
            self.row_menu = match self.row_menu {
                Some(RowMenu::EraserMode) => None,
                _ => Some(RowMenu::EraserMode),
            };
            self.row_menu_anchor = r.left_bottom() + vec2(r.width() / 2.0, 0.0);
        }
        x + 156.0
    }

    fn row_eraser_advanced(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x: f32,
        cy: f32,
    ) -> f32 {
        let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_eraser_advanced"), Sense::click())
            .on_hover_text(crate::i18n::t("Erweiterte Einstellungen"));
        let open = self.row_menu == Some(RowMenu::EraserAdvanced);
        if open {
            p.rect_filled(r, CornerRadius::same(10), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(10), th.hover());
        }
        // Two small switches, like Goodnotes' "advanced" button.
        for (dy, on) in [(-5.0, true), (5.0, false)] {
            let track = Rect::from_center_size(pos2(r.center().x, cy + dy), vec2(18.0, 8.0));
            p.rect_stroke(
                track,
                CornerRadius::same(4),
                Stroke::new(1.4, if open { th.acc } else { th.ink }),
                egui::StrokeKind::Inside,
            );
            let knob = if on {
                track.right() - 4.0
            } else {
                track.left() + 4.0
            };
            p.circle_filled(
                pos2(knob, track.center().y),
                2.4,
                if open { th.acc } else { th.ink },
            );
        }
        let _ = icons;
        if resp.clicked() {
            self.row_menu = if open {
                None
            } else {
                Some(RowMenu::EraserAdvanced)
            };
            self.row_menu_anchor = r.center_bottom();
        }
        x + BTN
    }

    /// The open menu of the row, below its button.
    fn row_menus(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons, row: Row) {
        let Some(menu) = self.row_menu else {
            return;
        };
        let frame = egui::Frame::popup(ui.style())
            .fill(th.surface)
            .stroke(Stroke::new(1.0, th.line2))
            .corner_radius(14)
            .inner_margin(12);
        let anchor = self.row_menu_anchor + vec2(0.0, 10.0);
        let area = egui::Area::new(egui::Id::unique("kritzel_tool_row_menu"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(anchor)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                frame.show(ui, |ui| match menu {
                    RowMenu::Slot => self.slot_menu(ui, th, row),
                    RowMenu::Color => self.color_menu(ui, th, row),
                    RowMenu::EraserMode => self.eraser_mode_menu(ui, th, icons),
                    RowMenu::EraserAdvanced => self.eraser_advanced_menu(ui, th, icons),
                })
            });
        // A press outside the menu and the row closes it.
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|q| {
                    !area.response.rect.contains(q)
                        && !self.tool_row_rect.is_some_and(|r| r.contains(q))
                })
        });
        if outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.row_menu = None;
        }
        // The menu blocks the pen below it too.
        self.row_menu_rect = self.row_menu.map(|_| area.response.rect);
    }

    /// Menu of the chosen preset: the three presets, a width slider, the stroke type (pens).
    fn slot_menu(&mut self, ui: &mut Ui, th: &Theme, row: Row) {
        ui.set_width(300.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        let range = match row {
            Row::Pen => tool_bar::PEN_RANGE,
            Row::Marker => tool_bar::MARKER_RANGE,
            Row::Eraser => tool_bar::ERASER_RANGE,
        };
        let value = match row {
            Row::Pen => self.tool_bar.pen().w,
            Row::Marker => self.tool_bar.marker(),
            Row::Eraser => self.tool_bar.eraser(),
        };
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::t(if row == Row::Eraser {
                    "Grösse"
                } else {
                    "Dicke"
                }))
                .font(font(13.0, W::Semi))
                .color(th.ink),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{} pt", fmt_w(value)))
                        .font(font(13.0, W::Medium))
                        .color(th.muted),
                );
            });
        });
        // Tapered slider like Goodnotes: thin on the left, thick on the right; the knob at the width.
        let (track, resp) = ui.allocate_exact_size(vec2(300.0, 34.0), Sense::click_and_drag());
        let (l, r) = (track.left() + 12.0, track.right() - 12.0);
        let mid = track.center().y;
        let mut shape = vec![
            pos2(l, mid - 1.0),
            pos2(r, mid - 7.0),
            pos2(r, mid + 7.0),
            pos2(l, mid + 1.0),
        ];
        shape.dedup();
        ui.painter()
            .add(egui::Shape::convex_polygon(shape, th.line2, Stroke::NONE));
        let t = tool_bar::slider_position(value, range) as f32;
        let knob = pos2(l + (r - l) * t, mid);
        ui.painter().circle_filled(knob, 11.0, Color32::WHITE);
        ui.painter().circle_filled(knob, 7.5, th.acc);
        if (resp.dragged() || resp.clicked())
            && let Some(q) = resp.interact_pointer_pos()
        {
            let t = ((q.x - l) / (r - l)).clamp(0.0, 1.0) as f64;
            let w = tool_bar::slider_width(t, range);
            if (w - value).abs() > 1e-9 {
                match row {
                    Row::Pen => self.tool_bar.set_pen_width(w),
                    Row::Marker => self.tool_bar.set_marker_width(w),
                    Row::Eraser => self.tool_bar.set_eraser_size(w),
                }
                self.apply_tool_bar();
            }
        }
        if row == Row::Pen {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(crate::i18n::t("Strichart"))
                    .font(font(13.0, W::Semi))
                    .color(th.ink),
            );
            let dash = self.tool_bar.pen().dash;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (k, name) in DASH_NAMES.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(71.0, 36.0), Sense::click());
                    let on = dash == k as i64;
                    if on {
                        ui.painter().rect_filled(r, CornerRadius::same(10), th.accc);
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(10), th.hover());
                    }
                    line_preview(
                        ui.painter(),
                        pos2(r.left() + 12.0, r.center().y),
                        pos2(r.right() - 12.0, r.center().y),
                        2.5,
                        k as i64,
                        if on { th.acc } else { th.ink },
                    );
                    if resp.on_hover_text(crate::i18n::tx(name)).clicked() && !on {
                        self.tool_bar.set_pen_dash(k as i64);
                        self.apply_tool_bar();
                    }
                }
            });
        }
    }

    /// Mixer for a new color: taken over and kept in the own palette.
    fn color_menu(&mut self, ui: &mut Ui, th: &Theme, row: Row) {
        ui.set_width(300.0);
        let Some(picker) = &mut self.row_mixer else {
            return;
        };
        picker.ui_on(ui, th, th.surface);
        let color = picker.color();
        ui.add_space(8.0);
        let mut take = false;
        ui.horizontal(|ui| {
            let primary = egui::Button::new(
                egui::RichText::new(crate::i18n::t("Verwenden und merken"))
                    .color(th.onacc)
                    .strong(),
            )
            .fill(th.acc);
            take = ui.add(primary).clicked();
        });
        if take {
            self.set_row_color(row, color);
            self.add_mixed_color(color);
            self.row_menu = None;
            self.row_mixer = None;
        }
    }

    fn eraser_mode_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(200.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (pixel, label) in [(false, "Ganzer Strich"), (true, "Pixel")] {
            if super::pointer::menu_choice(ui, icons, th, label, self.eraser_pixel == pixel)
                .clicked()
            {
                self.eraser_pixel = pixel;
                if let Some(right) = &mut self.split.editor {
                    right.eraser_pixel = pixel;
                }
                self.row_menu = None;
            }
        }
    }

    /// Eraser filter (like Goodnotes), auto-deselect and clearing the page.
    fn eraser_advanced_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(280.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(
            egui::RichText::new(crate::i18n::t("Erweiterte Einstellungen"))
                .font(font(15.0, W::Semi))
                .color(th.ink),
        );
        ui.add_space(6.0);
        super::pointer::menu_caption(ui, th, "RADIERER-FILTER");
        let mut filter = self.erase_filter;
        let mut tape = self.eraser_erases_tape;
        let rows: [(&'static str, &str, &mut bool); 5] = [
            ("g_FOUNTAIN", "Stifte", &mut filter.pens),
            ("g_PENCIL", "Bleistift", &mut filter.pencil),
            ("g_HIGHLIGHTER", "Textmarker", &mut filter.marker),
            ("ag_cover", "Abdeckband", &mut tape),
            ("g_text", "Textfelder", &mut filter.text),
        ];
        for (icon, label, on) in rows {
            if super::pointer::menu_toggle(ui, icons, th, icon, label, *on).clicked() {
                *on = !*on;
            }
        }
        if filter != self.erase_filter || tape != self.eraser_erases_tape {
            self.erase_filter = filter;
            self.eraser_erases_tape = tape;
            self.eraser_prefs_changed = true;
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Der Radierer lässt Spuren der ausgeschalteten Werkzeuge stehen.",
            ))
            .font(font(12.0, W::Regular))
            .color(th.muted),
        );
        super::pointer::menu_separator(ui, th);
        let auto = self.eraser_auto_deselect;
        if super::pointer::menu_toggle(ui, icons, th, "r_undo", "Automatisch zurück", auto)
            .on_hover_text(crate::i18n::t(
                "Nach dem Radieren wieder das Werkzeug von vorher",
            ))
            .clicked()
        {
            self.eraser_auto_deselect = !auto;
            self.eraser_prefs_changed = true;
        }
        super::pointer::menu_separator(ui, th);
        if super::pointer::menu_row(ui, icons, th, "r_del", "Seite leeren …", "", true).clicked()
        {
            self.row_menu = None;
            self.clear_page_confirm = true;
        }
    }

    /// "Seite leeren": confirmation, then everything on the page that is not locked goes (comments stay), one undo
    /// step.
    pub(super) fn clear_page_dialog(&mut self, ui: &Ui, th: &Theme) {
        if !self.clear_page_confirm {
            return;
        }
        let modal = crate::material::card(
            ui.ctx(),
            th,
            egui::Id::unique("kritzel_clear_page"),
            360.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    "Seite leeren?",
                    Some(
                        "Alles auf dieser Seite wird entfernt, ausser gesperrten Elementen und Kommentaren. Rückgängig mit Strg+Z.",
                    ),
                );
                crate::material::card_buttons(ui, th, Some("Abbrechen"), "Leeren", true)
            },
        );
        let answer = modal.inner;
        if modal.should_close() || answer == Some(false) {
            self.clear_page_confirm = false;
        } else if answer == Some(true) {
            self.clear_page_confirm = false;
            self.clear_page();
        }
    }

    pub(super) fn clear_page(&mut self) {
        let keep = |e: &Element| e.locked() || matches!(e, Element::Comment(_));
        if self.elements().iter().all(keep) {
            return;
        }
        self.finish_text();
        self.snapshot();
        self.elements_mut().retain(keep);
        self.sel.clear();
        self.sel_bar = None;
        self.selection_scene = None;
        self.invalidate_shapes();
        self.pending_toast = Some("Seite geleert. Rückgängig mit Strg+Z.".into());
    }
}

fn row_separator(p: &egui::Painter, th: &Theme, x: f32, cy: f32) -> f32 {
    p.line_segment(
        [pos2(x + 8.0, cy - 12.0), pos2(x + 8.0, cy + 12.0)],
        Stroke::new(1.0, th.line2),
    );
    x + 17.0
}

/// Dark or light ink on a color (for the chevron on the chosen color).
fn contrast_ink(c: u32) -> Color32 {
    let (r, g, b) = ((c >> 16) & 255, (c >> 8) & 255, c & 255);
    if r * 299 + g * 587 + b * 114 > 150_000 {
        Color32::from_black_alpha(200)
    } else {
        Color32::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;

    fn ink_page() -> Editor {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"ink","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,300,100,0.5]},
                {"t":"s","id":"mark","pen":"HIGHLIGHTER","c":-256,"w":14,"p":[100,140,0.5,300,140,0.5]},
                {"t":"i","id":"pdf","file":"p.png","x":0,"y":300,"w":100,"h":80,"lk":true},
                {"t":"c","id":"note","x":20,"y":20,"n":1}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        ed.goodnotes = true;
        ed
    }

    fn ids(ed: &Editor) -> Vec<String> {
        ed.elements()
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect()
    }

    #[test]
    fn pen_color_and_preset_are_chosen_independently() {
        let mut ed = ink_page();
        ed.apply_tool_bar();
        let red = ed.palette[1];
        ed.set_row_color(Row::Pen, red);
        // Another preset: the color stays.
        ed.tool_bar.pen_slot = 2;
        ed.apply_tool_bar();
        assert_eq!(ed.pen_w, ed.tool_bar.pen[2].w);
        assert_eq!(ed.pen_color, red);
        // Another pen: color and preset stay.
        ed.select_tool(Tool::Pen("FOUNTAIN"));
        assert_eq!((ed.pen_w, ed.pen_color), (ed.tool_bar.pen[2].w, red));
        // A stroke type of the preset applies with it; the marker keeps its own width and color.
        ed.tool_bar.set_pen_dash(1);
        ed.apply_tool_bar();
        assert_eq!(ed.pen_dash, 1);
        ed.set_row_color(Row::Marker, ed.palette[3]);
        assert_eq!(ed.pen_color, red, "the marker color is its own");
        assert_eq!(ed.hl_w, ed.tool_bar.marker());
    }

    #[test]
    fn the_eraser_filter_leaves_the_marker_and_auto_deselect_returns_to_the_pen() {
        let mut ed = ink_page();
        ed.select_tool(Tool::Eraser);
        ed.erase_filter.marker = false;
        ed.eraser_auto_deselect = true;
        ed.eraser_radius = 30.0;
        ed.erase_at(200.0, 120.0);
        ed.finish_erase();
        assert_eq!(ids(&ed), ["mark", "pdf", "note"], "only the ink is erased");
        assert!(ed.tool == Tool::Pen("BALLPOINT"), "back to the pen");
    }

    #[test]
    fn clearing_the_page_keeps_locked_elements_and_comments_and_undoes_in_one_step() {
        let mut ed = ink_page();
        ed.clear_page();
        assert_eq!(ids(&ed), ["pdf", "note"]);
        ed.do_undo();
        assert_eq!(ids(&ed), ["ink", "mark", "pdf", "note"]);
    }

    /// Visual check of the Goodnotes-style row: `cargo test -p kritzel-desktop --lib tool_row_snapshot -- --ignored`,
    /// images `target/onenote-qa/werkzeugzeile-*.png`.
    #[test]
    #[ignore]
    fn tool_row_snapshot() {
        use crate::qa_render;
        for (name, tool, menu) in [
            ("stift", Tool::Pen("FOUNTAIN"), None),
            ("stift-dicke", Tool::Pen("FOUNTAIN"), Some(RowMenu::Slot)),
            ("textmarker", Tool::Pen("HIGHLIGHTER"), None),
            ("radierer", Tool::Eraser, None),
            (
                "radierer-erweitert",
                Tool::Eraser,
                Some(RowMenu::EraserAdvanced),
            ),
        ] {
            let mut ed = editor_with(serde_json::json!([]), tool);
            ed.goodnotes = true;
            ed.selection_bar_top = false;
            ed.show_pages = false;
            ed.apply_tool_bar();
            ed.pen_color = ed.palette[1];
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::Theme::LIGHT.apply(&ctx);
            let mut icons = Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                if i == 3 && menu.is_some() {
                    ed.row_menu = menu;
                    let r = ed.tool_row_rect.unwrap();
                    ed.row_menu_anchor = match menu {
                        Some(RowMenu::Slot) => pos2(r.center().x + 20.0, r.bottom() - 4.0),
                        _ => pos2(r.left() + 150.0, r.bottom() - 4.0),
                    };
                }
                output = Some(ctx.run_ui(qa_render::input(1280.0, 520.0, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &crate::theme::Theme::LIGHT,
                        &mut icons,
                        &crate::pen::PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(
                &ctx,
                output.unwrap(),
                1280.0,
                520.0,
                &format!("werkzeugzeile-{name}"),
            );
        }
    }
}
