//! Tool row of the "Goodnotes-Stil" (classic view, user request 2026-11-30): with a pen, the marker or the eraser
//! chosen, a second row floats below the header bar. Pen: the pen kinds | three presets (width and stroke type) | the
//! colors. Marker: three widths | the colors. Eraser: mode | advanced settings | three sizes. Pen, color and preset
//! are chosen independently (the rules and the stored presets are in the core, `tool_bar`). Tapping the chosen
//! preset opens its menu (width slider, stroke type), tapping the chosen color mixes a new one.
use super::tools::ShapeChoice;
use super::workspace_toolbar::WorkspaceInk;
use super::*;
use kritzel_core::tool_bar::{self, PenSlot};

/// Pen kinds in the pen row (the marker has its own header button).
const ROW_PENS: [&str; 7] = [
    "BALLPOINT",
    "REAL_BALLPOINT",
    "FOUNTAIN",
    "PENCIL",
    "BRUSH",
    "CALLIGRAPHY",
    "CRAYON",
];
pub(super) const DASH_NAMES: [&str; 4] =
    ["Durchgezogen", "Gestrichelt", "Gepunktet", "Strich-Punkt"];
const ROW_H: f32 = 44.0;
/// Width of a folded part (pens, marker mode, colors) in a narrow window: icon and chevron.
const COMPACT_W: f32 = 62.0;
/// Height of the modern look: the buttons on tiles, like the favorites column.
const ROW_H_MODERN: f32 = 50.0;
const BTN: f32 = 38.0;
/// Corner radius of the modern row's glass panel (`Editor::panel`).
const PANEL_RADIUS: f32 = 24.0;

/// Open menu of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowMenu {
    /// Width (and stroke type) of the chosen preset.
    Slot,
    /// Chosen palette color: palette colors are changed in the settings ("Farbpalette bearbeiten").
    PaletteColor,
    /// Palette of the row's tool (pens or marker), from the palette button after the colors.
    PaletteChoice,
    /// Eraser mode: whole stroke or pixel.
    EraserMode,
    /// Eraser filter, auto-deselect, clear page.
    EraserAdvanced,
    /// Shapes: thickness, stroke type and color in one menu.
    ShapeStyle,
    /// Lasso: free outline or rectangle.
    LassoShape,
    /// Lasso: what it selects.
    LassoFilter,
    /// Lasso: whole, half or touched.
    LassoHow,
    /// Text tool: font of new boxes.
    TextFont,
    /// Text tool: all defaults for new boxes.
    TextDefaults,
    /// Marker: snap to PDF text or draw freely.
    MarkerMode,
    /// Narrow window: the pen kinds behind one button.
    PenKind,
    /// Narrow window: the colors behind one button.
    Palette,
    /// Narrow window: the shapes behind one button.
    Shapes,
}

/// Which row the current tool shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Pen,
    Marker,
    Eraser,
    Shape,
    Lasso,
    Text,
    Laser,
    Bucket,
}

fn argb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Line of a preset in the row and its menu: width (capped for the button) and stroke type.
pub(super) fn line_preview(
    p: &egui::Painter,
    a: Pos2,
    b: Pos2,
    width: f32,
    dash: i64,
    color: Color32,
) {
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
                if x + 12.0 <= b.x {
                    p.circle_filled(pos2(x + 12.0, a.y), (width / 2.0).max(1.0), color);
                }
                x += 17.0;
            }
        }
        _ => {
            p.line_segment([a, b], stroke);
        }
    }
}

impl Editor {
    /// Colors of the tool row and its menus. Modern (like the favorites column): neutral selection instead of the
    /// accent, a lighter tile and ink-colored icons and rings.
    pub(super) fn row_theme(&self, th: &Theme) -> Theme {
        if !self.row_modern {
            return *th;
        }
        let mut t = *th;
        t.accc = if th.is_expressive() {
            th.surface2.lerp_to_gamma(th.ink, 0.22)
        } else if th.dark {
            Color32::from_rgb(0x5C, 0x5E, 0x66)
        } else {
            Color32::from_rgb(0xD2, 0xD4, 0xDA)
        };
        t.acc = th.ink;
        t.surface = th.surface2;
        t
    }

    /// Corners of a button tile in the row. Modern: tiles at the row's ends follow the panel's round ends (concentric
    /// corners) instead of looking cut off (user report 2026-12-01). Tiles outside the row (menus) keep `base`.
    fn tile_corners(&self, r: Rect, base: u8) -> CornerRadius {
        let Some(row) = self
            .tool_row_rect
            .filter(|row| self.row_modern && row.expand(1.0).contains_rect(r))
        else {
            return CornerRadius::same(base);
        };
        let outer = |inset: f32| {
            if inset < 20.0 {
                ((PANEL_RADIUS - inset.max(0.0)).round() as u8).max(base)
            } else {
                base
            }
        };
        let (left, right) = (outer(r.left() - row.left()), outer(row.right() - r.right()));
        CornerRadius {
            nw: left,
            sw: left,
            ne: right,
            se: right,
        }
    }

    /// Modern: a small gap between neighbouring tiles (pens, shapes), like between the thickness tiles.
    fn tile_gap(&self, r: Rect) -> Rect {
        if self.row_modern {
            r.shrink2(vec2(2.0, 0.0))
        } else {
            r
        }
    }

    fn row_kind(&self) -> Option<Row> {
        match self.tool {
            Tool::Pen("HIGHLIGHTER") => Some(Row::Marker),
            Tool::Pen(_) => Some(Row::Pen),
            Tool::Eraser => Some(Row::Eraser),
            Tool::Shape => Some(Row::Shape),
            Tool::Lasso => Some(Row::Lasso),
            Tool::Text => Some(Row::Text),
            Tool::Laser => Some(Row::Laser),
            Tool::Bucket => Some(Row::Bucket),
            Tool::Hand => None,
        }
    }

    /// Takes the chosen presets over into the tools (after reading the settings and when a preset changes).
    pub(crate) fn apply_tool_bar(&mut self) {
        let PenSlot { w, dash } = self.tool_bar.pen();
        self.pen_w = w;
        self.pen_dash = dash;
        self.hl_w = self.tool_bar.marker();
        // The eraser size is not taken over here: it is also set elsewhere (width menu, settings, ribbon), and every
        // pen or marker change would have put it back to the slot value (12). Only the eraser row of the tool row
        // and loading the settings do that, through `sync_eraser_from_bar`.
        if let Some(right) = &mut self.split.editor {
            right.pen_w = self.pen_w;
            right.pen_dash = self.pen_dash;
            right.hl_w = self.hl_w;
        }
        self.tool_bar_changed = true;
    }

    /// Takes the eraser size of the chosen eraser preset over into the eraser.
    pub(crate) fn sync_eraser_from_bar(&mut self) {
        self.eraser_radius = self.tool_bar.eraser();
        if let Some(right) = &mut self.split.editor {
            right.eraser_radius = self.eraser_radius;
        }
    }

    /// A direct change of the eraser size (width menu, settings) is also written into the chosen eraser preset, so
    /// that the tool row shows it and nothing puts the old value back.
    pub(crate) fn remember_eraser_size(&mut self) {
        self.tool_bar.set_eraser_size(self.eraser_radius);
    }

    pub(super) fn choose_eraser_mode(&mut self, mode: EraserMode) {
        self.eraser_mode = mode;
        if let Some(right) = &mut self.split.editor {
            right.eraser_mode = mode;
        }
    }

    /// Room the row takes at the top of the canvas (last frame), so the pen does not start on it.
    pub(super) fn tool_row_block(&self) -> Option<Rect> {
        (self.goodnotes && self.row_kind().is_some())
            .then_some(self.tool_row_rect)
            .flatten()
    }

    /// Draws the row centered below the header bar over `canvas`, and its menus.
    pub(super) fn tool_row(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons, canvas: Rect) {
        let study_bar = self.study.covering || self.study.state.active;
        let Some(row) = self.row_kind().filter(|row| {
            self.goodnotes
                && !self.input_blocked
                // The tape and study bars take this place (user report 2026-11-30: both overlapped).
                && !study_bar
                // An open text box has its own bar.
                && !(*row == Row::Text && self.text_edit.is_some())
        }) else {
            self.tool_row_rect = None;
            self.row_menu = None;
            self.row_menu_rect = None;
            return;
        };
        let modern = self.row_modern;
        let row_h = if modern { ROW_H_MODERN } else { ROW_H };
        self.row_labels.clear();
        // The menus take the app's theme and derive the row's look themselves (their switches keep the accent).
        let base_theme = *th;
        let row_theme = self.row_theme(th);
        let th = &row_theme;
        // Width of the row from its parts (drawn centered).
        let sep = 17.0;
        // The tool's palette, a line and the palette button (pens and marker each have their own palette).
        let colors = self.tool_palette(row == Row::Marker).len() as f32 + 1.0;
        let colors_w = colors * 34.0 + sep;
        // Space right of the side columns (favorites, page bar); the row never reaches over them. When it gets
        // narrow, parts fold behind buttons (user wish 2026-12-01): first the pens (marker: the mode text), then
        // the colors.
        let left = self.row_left.max(canvas.left()) + 8.0;
        // Favorites column at the right edge: the row stays left of it, too.
        let right = canvas.right() - self.inset_right;
        let avail = right - 8.0 - left;
        let width_at = |fold: u8| {
            let pens = if self.goodnotes_view {
                BTN * if fold >= 1 { 3.0 } else { 5.0 }
            } else if fold >= 1 {
                COMPACT_W
            } else {
                ROW_PENS.len() as f32 * BTN
            };
            let mode = if fold >= 1 { COMPACT_W } else { 172.0 };
            let palette = if fold >= 2 { COMPACT_W } else { colors_w };
            16.0 + match row {
                Row::Pen => pens + sep + 3.0 * 46.0 + sep + palette,
                Row::Marker => {
                    (if self.goodnotes_view { pens } else { mode })
                        + sep
                        + 3.0 * 46.0
                        + sep
                        + palette
                }
                Row::Eraser => 156.0 + BTN + sep + 3.0 * 46.0,
                Row::Shape if fold >= 1 => COMPACT_W + BTN + sep + 78.0,
                Row::Shape => 11.0 * BTN + 2.0 * sep + sep + 78.0,
                Row::Lasso => 128.0 + BTN + sep + 144.0,
                // Exactly the buttons: the ends then follow the panel's round ends (`tile_corners`).
                Row::Text => 240.0,
                Row::Laser => 196.0,
                Row::Bucket => 360.0,
            }
        };
        let fold = (0..=2u8).find(|f| width_at(*f) <= avail).unwrap_or(2);
        self.row_fold = fold;
        let width = width_at(fold);
        // Centered on the canvas, pushed right where the side columns would be covered.
        let cx = canvas
            .center()
            .x
            .max(left + width / 2.0)
            .min((right - 8.0 - width / 2.0).max(left + width / 2.0));
        let rect = Rect::from_center_size(
            pos2(cx, canvas.top() + 10.0 + row_h / 2.0),
            vec2(width, row_h),
        );
        self.tool_row_rect = Some(rect);
        // The row is an Area over the canvas: it takes its clicks itself and lies below its menus.
        egui::Area::new(egui::Id::unique("kritzel_tool_row_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                ui.allocate_rect(rect, Sense::hover());
                let p = ui.painter().clone();
                if modern {
                    // Like the favorites column: frosted glass with a soft shadow, round ends.
                    Editor::panel(ui, rect, th, 1.0);
                } else {
                    p.rect_filled(
                        rect.translate(vec2(0.0, 3.0)),
                        CornerRadius::same(16),
                        Color32::from_black_alpha(if th.dark { 90 } else { 34 }),
                    );
                    p.rect_filled(rect, CornerRadius::same(16), th.surface2);
                }
                let mut x = rect.left() + 8.0;
                // Modern: the buttons sit higher, their labels below.
                let cy = rect.center().y;
                match row {
                    Row::Pen | Row::Marker => {
                        x = if self.goodnotes_view {
                            self.drawing_tools(ui, &p, th, icons, pos2(x, cy), fold >= 1)
                        } else if row == Row::Marker {
                            // Narrow: only the icon (the menu still names the mode).
                            self.row_dropdown(
                                ui,
                                &p,
                                th,
                                icons,
                                x,
                                cy,
                                if fold >= 1 { COMPACT_W - 4.0 } else { 168.0 },
                                "g_HIGHLIGHTER",
                                if fold >= 1 {
                                    ""
                                } else if self.marker_pdf_text {
                                    "Text markieren"
                                } else {
                                    "Frei markieren"
                                },
                                RowMenu::MarkerMode,
                            )
                        } else if fold >= 1 {
                            self.row_pen_button(ui, &p, th, icons, x, cy)
                        } else {
                            self.row_pens(ui, &p, th, x, cy)
                        };
                        x = row_separator(&p, th, x, cy);
                        x = self.row_slots(ui, &p, th, row, x, cy);
                        x = row_separator(&p, th, x, cy);
                        if fold >= 2 {
                            self.row_palette_button(ui, &p, th, icons, row, x, cy);
                        } else {
                            self.row_colors(ui, &p, th, icons, row, x, cy);
                        }
                    }
                    Row::Eraser => {
                        x = self.row_eraser_mode(ui, &p, th, icons, x, cy);
                        x = self.row_eraser_advanced(ui, &p, th, icons, x, cy);
                        x = row_separator(&p, th, x, cy);
                        self.row_slots(ui, &p, th, row, x, cy);
                    }
                    Row::Shape => {
                        self.row_shapes(ui, &p, th, icons, x, cy);
                    }
                    Row::Lasso => self.row_lasso(ui, &p, th, icons, x, cy),
                    Row::Text => self.row_text(ui, &p, th, icons, x, cy),
                    Row::Laser => self.row_laser(ui, &p, th, x, cy),
                    Row::Bucket => self.row_bucket(ui, &p, th, x, cy),
                }
            });
        self.row_menus(ui, &base_theme, icons, row);
    }

    fn drawing_tools(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        start: Pos2,
        compact: bool,
    ) -> f32 {
        let pen = match self.tool {
            Tool::Pen(kind) if kind != "HIGHLIGHTER" => kind,
            _ => self.last_ink_pen,
        };
        let mut x = start.x;
        let cy = start.y;
        for (glyph, label, tool, menu, color) in [
            (
                WorkspaceInk::Pen,
                "Stift",
                Tool::Pen(pen),
                RowMenu::PenKind,
                self.pen_color,
            ),
            (
                WorkspaceInk::Marker,
                "Textmarker",
                Tool::Pen("HIGHLIGHTER"),
                RowMenu::MarkerMode,
                self.hl_color,
            ),
        ] {
            let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(BTN, BTN));
            let hit = ui
                .interact(
                    r,
                    ui.scope_id().with(("workspace_ink", label)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::t(label));
            let active = self.tool == tool;
            if active || hit.hovered() {
                p.rect_filled(r.shrink(2.0), 8, if active { th.accc } else { th.hover() });
            }
            glyph.paint(icons, p, r.center(), 32.0, argb(color), th.ink);
            if hit.clicked() {
                if active {
                    self.toggle_row_menu(menu, r.center_bottom());
                } else {
                    self.last_ink_pen = pen;
                    self.row_menu = None;
                    self.select_tool(tool);
                    ui.ctx().request_repaint();
                }
            }
            x += BTN;
        }
        let extra = [
            ("workspace_tape", "Klebeband", None),
            ("workspace_shapes", "Formen", Some(Tool::Shape)),
            ("workspace_pencil", "Bleistift", Some(Tool::Pen("PENCIL"))),
        ];
        for (icon, label, tool) in extra
            .into_iter()
            .take(if compact { 1 } else { extra.len() })
        {
            let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
            let hit = ui
                .interact(
                    r,
                    ui.scope_id().with(("drawing_tool", icon)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::t(label));
            if hit.hovered() {
                p.rect_filled(r, 8, th.hover());
            }
            if tool == Some(Tool::Pen("PENCIL")) {
                WorkspaceInk::Pencil.paint(
                    icons,
                    p,
                    r.center(),
                    30.0,
                    argb(self.pen_color),
                    th.ink,
                );
            } else {
                icons.paint(p, r.center(), 22.0, icon, th.ink);
            }
            if hit.clicked() {
                self.row_menu = None;
                if let Some(tool) = tool {
                    self.select_tool(tool);
                } else {
                    self.cover_button();
                }
                ui.ctx().request_repaint();
            }
            x += BTN;
        }
        x
    }

    fn row_pens(&mut self, ui: &mut Ui, p: &egui::Painter, th: &Theme, mut x: f32, cy: f32) -> f32 {
        for kind in ROW_PENS {
            let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
            let resp = ui
                .interact(r, egui::Id::unique(("row_pen", kind)), Sense::click())
                .on_hover_text(crate::i18n::tx(kritzel_core::pen_presets::kind_label(kind)));
            let on = self.tool == Tool::Pen(kind);
            let r = self.tile_gap(r);
            if on {
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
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
            self.row_label(
                r.center().x,
                crate::i18n::tx(short_pen_name(kind)).to_string(),
            );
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
            Row::Pen | Row::Shape | Row::Lasso | Row::Text | Row::Laser | Row::Bucket => {
                self.tool_bar.pen_slot
            }
            Row::Marker => self.tool_bar.marker_slot,
            Row::Eraser => self.tool_bar.eraser_slot,
        };
        for slot in 0..3 {
            let r = Rect::from_center_size(pos2(x + 23.0, cy), vec2(42.0, BTN));
            let tip = match row {
                Row::Pen | Row::Shape | Row::Lasso | Row::Text | Row::Laser | Row::Bucket => {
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
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
            }
            let ink = if slot == chosen { th.acc } else { th.ink };
            let names = if row == Row::Eraser {
                ["Klein", "Mittel", "Gross"]
            } else {
                ["Dünn", "Mittel", "Dick"]
            };
            self.row_label(r.center().x, crate::i18n::tx(names[slot]).to_string());
            match row {
                Row::Pen | Row::Shape | Row::Lasso | Row::Text | Row::Laser | Row::Bucket => {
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
                    p.circle_filled(
                        r.center(),
                        radius,
                        if self.goodnotes_view {
                            th.ink.gamma_multiply(0.9)
                        } else {
                            th.surface
                        },
                    );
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
                        Row::Pen
                        | Row::Shape
                        | Row::Lasso
                        | Row::Text
                        | Row::Laser
                        | Row::Bucket => self.tool_bar.pen_slot = slot,
                        Row::Marker => self.tool_bar.marker_slot = slot,
                        Row::Eraser => self.tool_bar.eraser_slot = slot,
                    }
                    self.row_menu = None;
                    self.apply_tool_bar();
                    if row == Row::Eraser {
                        self.sync_eraser_from_bar();
                    }
                }
            }
            x += 46.0;
        }
        x
    }

    #[allow(clippy::too_many_arguments)]
    /// Narrow window: the chosen pen with a chevron; its menu holds all pen kinds.
    fn row_pen_button(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x: f32,
        cy: f32,
    ) -> f32 {
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(COMPACT_W - 4.0, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_pen_kind"), Sense::click())
            .on_hover_text(crate::i18n::t("Stiftart wählen"));
        let open = self.row_menu == Some(RowMenu::PenKind);
        if open {
            p.rect_filled(r, self.tile_corners(r, 10), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, self.tile_corners(r, 10), th.hover());
        } else if self.row_modern {
            p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
        }
        let kind = match self.tool {
            Tool::Pen(kind) => kind,
            _ => "BALLPOINT",
        };
        let at = pos2(r.left() + 20.0, cy);
        if !self
            .symbol_art
            .paint_symbol(p, at, 26.0, kind, argb(self.pen_color), th.dark)
        {
            p.circle_filled(at, 5.0, argb(self.pen_color));
        }
        icons.paint(
            p,
            pos2(r.right() - 11.0, cy),
            16.0,
            "a_arrowDropDown",
            th.muted,
        );
        if resp.clicked() {
            self.row_menu = if open { None } else { Some(RowMenu::PenKind) };
            self.row_menu_anchor = r.center_bottom();
        }
        x + COMPACT_W
    }

    /// Narrow window: the chosen color with a chevron; its menu holds the palette.
    #[allow(clippy::too_many_arguments)]
    fn row_palette_button(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        row: Row,
        x: f32,
        cy: f32,
    ) -> f32 {
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(COMPACT_W - 4.0, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_palette"), Sense::click())
            .on_hover_text(crate::i18n::t("Farbe"));
        let open = self.row_menu == Some(RowMenu::Palette);
        if open {
            p.rect_filled(r, self.tile_corners(r, 10), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, self.tile_corners(r, 10), th.hover());
        }
        let c = if row == Row::Marker {
            self.hl_color
        } else {
            self.pen_color
        };
        let at = pos2(r.left() + 19.0, cy);
        p.circle_filled(at, 12.0, argb(c));
        p.circle_stroke(at, 12.0, Stroke::new(0.5, th.line2));
        icons.paint(
            p,
            pos2(r.right() - 11.0, cy),
            16.0,
            "a_arrowDropDown",
            th.muted,
        );
        if resp.clicked() {
            self.row_menu = if open { None } else { Some(RowMenu::Palette) };
            self.row_menu_anchor = r.center_bottom();
        }
        x + COMPACT_W
    }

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
        let marker = row == Row::Marker;
        let colors = self.tool_palette(marker).to_vec();
        let group = x + colors.len() as f32 * 17.0;
        self.row_label(group, crate::i18n::t("Farbe").to_string());
        // Only the palette's colors (user wish 2026-12-10): new colors are added in the palette, and the marker can
        // have a palette of its own (palette button at the end).
        for (index, c) in colors.into_iter().enumerate() {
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
                // Chosen color: a chevron, tapping it again opens its menu (like Goodnotes).
                icons.paint(p, ctr, 14.0, "a_arrowDropDown", contrast_ink(c));
            } else if resp.hovered() {
                p.circle_stroke(ctr, 14.5, Stroke::new(1.5, th.line2));
            }
            if resp.clicked() {
                if !on {
                    self.set_row_color(row, c);
                } else {
                    self.toggle_row_menu(RowMenu::PaletteColor, ctr + vec2(0.0, 20.0));
                }
            }
            x += 34.0;
        }
        x = row_separator(p, th, x, cy);
        let at = pos2(x + 17.0, cy);
        let resp = ui
            .interact(
                Rect::from_center_size(at, vec2(32.0, BTN)),
                egui::Id::unique("row_palette_choice"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t(if marker {
                "Palette für Marker wählen"
            } else {
                "Palette für Stifte wählen"
            }));
        let open = self.row_menu == Some(RowMenu::PaletteChoice);
        if open {
            p.circle_filled(at, 16.0, th.accc);
        } else if resp.hovered() {
            p.circle_filled(at, 16.0, th.hover());
        }
        icons.paint(
            p,
            at,
            20.0,
            "mi_Palette",
            if open { th.acc } else { th.ink },
        );
        if resp.clicked() {
            self.toggle_row_menu(RowMenu::PaletteChoice, at + vec2(0.0, 20.0));
        }
    }

    pub(super) fn toggle_row_menu(&mut self, menu: RowMenu, anchor: Pos2) {
        self.row_menu = if self.row_menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        self.row_menu_anchor = anchor;
    }

    fn set_row_color(&mut self, row: Row, c: u32) {
        if row == Row::Marker {
            self.hl_color = c;
        } else {
            self.pen_color = c;
        }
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
            self.tile_corners(r, 10),
            if resp.hovered() {
                th.hover()
            } else {
                th.surface
            },
        );
        let icon = if self.goodnotes_view {
            "workspace_eraser"
        } else {
            "g_erase"
        };
        icons.paint(p, pos2(r.left() + 18.0, cy), 20.0, icon, th.ink);
        let label = eraser_mode_short_label(self.eraser_mode);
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
            p.rect_filled(r, self.tile_corners(r, 10), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, self.tile_corners(r, 10), th.hover());
        } else if self.row_modern {
            p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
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
            // A menu closed by its own button or a tool change: its area must not keep blocking the pen
            // (user report 2026-12-11: an invisible spot below the row where no stroke could start).
            self.row_menu_rect = None;
            return;
        };
        let modern = self.row_modern;
        let row_theme = self.row_theme(th);
        // Switches stay blue when on, also in the modern look (user report 2026-12-12: grey read as "off").
        let switch_theme = Theme {
            acc: th.acc,
            ..row_theme
        };
        let th = &row_theme;
        let glass = if th.dark {
            Color32::from_rgba_unmultiplied(0x1E, 0x1F, 0x24, 235)
        } else {
            Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 240)
        };
        let frame = egui::Frame::popup(ui.style())
            .fill(if modern { glass } else { th.surface })
            .stroke(Stroke::new(1.0, if modern { th.line } else { th.line2 }))
            .corner_radius(if modern { 20 } else { 14 })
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
                    RowMenu::PaletteColor => self.palette_color_menu(ui, th, row),
                    RowMenu::PaletteChoice => self.palette_choice_menu(ui, th, row),
                    RowMenu::EraserMode => self.eraser_mode_menu(ui, th, icons),
                    RowMenu::EraserAdvanced => self.eraser_advanced_menu(ui, &switch_theme, icons),
                    RowMenu::ShapeStyle => self.shape_style_menu(ui, th),
                    RowMenu::LassoShape => self.lasso_shape_menu(ui, th, icons),
                    RowMenu::LassoFilter => self.lasso_filter_menu(ui, &switch_theme, icons),
                    RowMenu::LassoHow => self.lasso_how_menu(ui, th, icons),
                    RowMenu::TextFont => self.text_font_menu(ui, th, icons),
                    RowMenu::TextDefaults => self.text_defaults_menu(ui, th, icons),
                    RowMenu::MarkerMode => self.marker_mode_menu(ui, th, icons),
                    RowMenu::PenKind => {
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ROW_PENS.len() as f32 * BTN, BTN),
                            Sense::hover(),
                        );
                        let p = ui.painter().clone();
                        let before = self.tool;
                        self.row_pens(ui, &p, th, r.left(), r.center().y);
                        if self.goodnotes_view {
                            for label in [
                                "Schärfe der Spitze",
                                "Rundung der Spitze",
                                "Stabilisierung pro Stift",
                            ] {
                                super::pointer::menu_row(
                                    ui, icons, th, "mi_Tune", label, "", false,
                                )
                                .on_hover_text(crate::i18n::t("Noch nicht verfügbar"));
                            }
                        }
                        if self.tool != before {
                            self.row_menu = None;
                        }
                    }
                    RowMenu::Shapes => {
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ShapeChoice::ALL.len() as f32 * BTN + 17.0, BTN),
                            Sense::hover(),
                        );
                        let p = ui.painter().clone();
                        let before = self.shape_choice;
                        self.row_shape_buttons(ui, &p, th, r.left(), r.center().y);
                        if self.shape_choice != before {
                            self.row_menu = None;
                        }
                    }
                    RowMenu::Palette => {
                        let n = self.tool_palette(row == Row::Marker).len() as f32 + 1.0;
                        let (r, _) =
                            ui.allocate_exact_size(vec2(n * 34.0 + 17.0, BTN), Sense::hover());
                        let p = ui.painter().clone();
                        let before = (self.pen_color, self.hl_color);
                        self.row_colors(ui, &p, th, icons, row, r.left(), r.center().y);
                        if (self.pen_color, self.hl_color) != before {
                            self.row_menu = None;
                        }
                    }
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
            Row::Pen | Row::Shape | Row::Lasso | Row::Text | Row::Laser | Row::Bucket => {
                tool_bar::PEN_RANGE
            }
            Row::Marker => tool_bar::MARKER_RANGE,
            Row::Eraser => tool_bar::ERASER_RANGE,
        };
        let value = match row {
            Row::Pen | Row::Shape | Row::Lasso | Row::Text | Row::Laser | Row::Bucket => {
                self.tool_bar.pen().w
            }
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
        let (_, chosen) = tapered_slider(ui, th, value, range, 300.0);
        if let Some(w) = chosen {
            if (w - value).abs() > 1e-9 {
                match row {
                    Row::Pen | Row::Shape | Row::Lasso | Row::Text | Row::Laser | Row::Bucket => {
                        self.tool_bar.set_pen_width(w)
                    }
                    Row::Marker => self.tool_bar.set_marker_width(w),
                    Row::Eraser => self.tool_bar.set_eraser_size(w),
                }
                self.apply_tool_bar();
                if row == Row::Eraser {
                    self.sync_eraser_from_bar();
                }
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
                    } else if self.row_modern {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(12), th.surface2);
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

    /// Chosen palette color: no mixer, the palette is changed in the settings (user wish 2026-12-01).
    fn palette_color_menu(&mut self, ui: &mut Ui, th: &Theme, row: Row) {
        ui.set_width(250.0);
        let index = self
            .tool_palette_index(row == Row::Marker)
            .unwrap_or(self.palette_index);
        let name = self
            .palette_choices
            .iter()
            .find(|(i, ..)| *i == index)
            .map(|(_, name, _)| crate::i18n::tx(name))
            .unwrap_or_default();
        ui.label(
            egui::RichText::new(format!("{} «{name}»", crate::i18n::t("Farbe der Palette")))
                .font(font(14.0, W::Semi))
                .color(th.ink),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Neue Farben fügst du in der Palette hinzu. Eine andere Palette wählst du mit dem Palettenknopf rechts.",
            ))
            .font(font(12.5, W::Regular))
            .color(th.muted),
        );
        ui.add_space(8.0);
        self.edit_palette_button(ui, th);
    }

    fn edit_palette_button(&mut self, ui: &mut Ui, th: &Theme) {
        let edit = egui::Button::new(
            egui::RichText::new(crate::i18n::t("Farbpalette bearbeiten"))
                .color(th.onacc)
                .strong(),
        )
        .fill(th.acc);
        if ui.add(edit).clicked() {
            self.pending_action = Some(EdAction::EditPalette);
            self.row_menu = None;
        }
    }

    /// Palette of the row's tool (user wish 2026-12-10): pens and marker each choose their own; the marker can also
    /// follow the pens' palette.
    fn palette_choice_menu(&mut self, ui: &mut Ui, th: &Theme, row: Row) {
        ui.set_width(280.0);
        let marker = row == Row::Marker;
        ui.label(
            egui::RichText::new(crate::i18n::t(if marker {
                "Palette für Marker"
            } else {
                "Palette für Stifte"
            }))
            .font(font(14.0, W::Semi))
            .color(th.ink),
        );
        ui.add_space(4.0);
        let current = self.tool_palette_index(marker);
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .max_height(340.0)
            .show(ui, |ui| {
                if marker
                    && crate::color_picker::palette_row(
                        ui,
                        th,
                        "Wie Stift",
                        &self.palette,
                        current.is_none(),
                    )
                    .clicked()
                {
                    chosen = Some(None);
                }
                for (index, name, colors) in &self.palette_choices {
                    if crate::color_picker::palette_row(
                        ui,
                        th,
                        name,
                        colors,
                        current == Some(*index),
                    )
                    .clicked()
                    {
                        chosen = Some(Some(*index));
                    }
                }
            });
        ui.add_space(8.0);
        self.edit_palette_button(ui, th);
        if let Some(index) = chosen {
            self.choose_tool_palette(marker, index);
            self.row_menu = None;
        }
    }

    fn eraser_mode_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(200.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for mode in ERASER_MODES {
            if super::pointer::menu_choice(
                ui,
                icons,
                th,
                eraser_mode_label(mode),
                self.eraser_mode == mode,
            )
            .clicked()
            {
                self.choose_eraser_mode(mode);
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

/// Steps of − and + for the size of new text boxes.
const TEXT_SIZES: [f64; 15] = [
    6.0, 7.0, 8.0, 9.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 40.0, 48.0,
];
/// Range of a typed text size (pt).
const TEXT_SIZE_RANGE: (f64, f64) = (4.0, 144.0);
/// Width of the controls in the text defaults menu.
const TEXT_MENU_W: f32 = 330.0;

/// A typed text size: comma or dot, clamped to [`TEXT_SIZE_RANGE`], to quarter points; `None` for no number.
fn parse_text_size(text: &str) -> Option<f64> {
    let v: f64 = text
        .trim()
        .trim_end_matches("pt")
        .trim()
        .replace(',', ".")
        .parse()
        .ok()?;
    v.is_finite()
        .then(|| (v.clamp(TEXT_SIZE_RANGE.0, TEXT_SIZE_RANGE.1) * 4.0).round() / 4.0)
}

impl Editor {
    /// The shapes as buttons (in the row, or in the menu of the folded shape button).
    fn row_shape_buttons(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        mut x: f32,
        cy: f32,
    ) -> f32 {
        let ink = i32::from_be_bytes([th.ink.a(), th.ink.r(), th.ink.g(), th.ink.b()]) as i64;
        for (index, (choice, label)) in ShapeChoice::ALL.into_iter().enumerate() {
            if index == 5 {
                x = row_separator(p, th, x, cy);
            }
            let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
            let resp = ui
                .interact(r, egui::Id::unique(("row_shape", label)), Sense::click())
                .on_hover_text(choice.shown(label, self.sine_periods));
            let on = self.tool == Tool::Shape && self.shape_choice == choice;
            let r = self.tile_gap(r);
            if on {
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
            }
            if let Some(element) = choice.preview(ink) {
                let origin = r.center() - vec2(16.0, 18.0);
                p.add(render::element(
                    &element,
                    1.0,
                    &|x, y| origin + vec2(x, y),
                    p,
                    &self.textures,
                ));
            }
            if resp.clicked() {
                self.cycle_sine_again(choice);
                self.shape_choice = choice;
            }
            self.row_label(
                r.center().x,
                crate::i18n::tx(ShapeChoice::name(label)).to_string(),
            );
            x += BTN;
        }
        x
    }

    /// Narrow window: the chosen shape with a chevron; its menu holds all shapes.
    fn row_shape_button(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x: f32,
        cy: f32,
    ) -> f32 {
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(COMPACT_W - 4.0, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_shape_kind"), Sense::click())
            .on_hover_text(crate::i18n::t("Form wählen"));
        let open = self.row_menu == Some(RowMenu::Shapes);
        if open {
            p.rect_filled(r, self.tile_corners(r, 10), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, self.tile_corners(r, 10), th.hover());
        } else if self.row_modern {
            p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
        }
        let ink = i32::from_be_bytes([th.ink.a(), th.ink.r(), th.ink.g(), th.ink.b()]) as i64;
        let shown = if matches!(self.shape_choice, ShapeChoice::Math(_)) {
            ShapeChoice::ALL[0].0
        } else {
            self.shape_choice
        };
        if let Some(element) = shown.preview(ink) {
            let origin = pos2(r.left() + 20.0, cy) - vec2(16.0, 18.0);
            p.add(render::element(
                &element,
                1.0,
                &|x, y| origin + vec2(x, y),
                p,
                &self.textures,
            ));
        }
        icons.paint(
            p,
            pos2(r.right() - 11.0, cy),
            16.0,
            "a_arrowDropDown",
            th.muted,
        );
        if resp.clicked() {
            self.row_menu = if open { None } else { Some(RowMenu::Shapes) };
            self.row_menu_anchor = r.center_bottom();
        }
        x + COMPACT_W
    }

    fn row_shapes(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        mut x: f32,
        cy: f32,
    ) -> f32 {
        x = if self.row_fold >= 1 {
            self.row_shape_button(ui, p, th, icons, x, cy)
        } else {
            self.row_shape_buttons(ui, p, th, x, cy)
        };
        // Math signs: the tiles of the shape menu.
        let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_shape_math"), Sense::click())
            .on_hover_text(crate::i18n::t("Mathe-Zeichen"));
        let math = matches!(self.shape_choice, ShapeChoice::Math(_));
        let r = self.tile_gap(r);
        if math {
            p.rect_filled(r, self.tile_corners(r, 10), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, self.tile_corners(r, 10), th.hover());
        } else if self.row_modern {
            p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            "∑",
            font(19.0, W::Medium),
            if math { th.acc } else { th.ink },
        );
        if resp.clicked() {
            self.shape_menu = !self.shape_menu;
        }
        self.shape_popup(&resp, th);
        x = row_separator(p, th, x + BTN, cy);
        // One button for thickness, stroke type and color (no presets for shapes).
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(78.0, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_shape_style"), Sense::click())
            .on_hover_text(crate::i18n::t("Dicke, Strichart und Farbe"));
        let open = self.row_menu == Some(RowMenu::ShapeStyle);
        p.rect_filled(
            r,
            self.tile_corners(r, 10),
            if open {
                th.accc
            } else if resp.hovered() {
                th.hover()
            } else {
                th.surface
            },
        );
        let PenSlot { w, dash } = self.tool_bar.pen();
        line_preview(
            p,
            pos2(r.left() + 10.0, cy),
            pos2(r.left() + 40.0, cy),
            (w as f32 * 0.9).clamp(1.0, 7.0),
            dash,
            th.ink,
        );
        p.circle_filled(pos2(r.right() - 22.0, cy), 10.0, argb(self.pen_color));
        p.circle_stroke(pos2(r.right() - 22.0, cy), 10.0, Stroke::new(0.5, th.line2));
        icons.paint(
            p,
            pos2(r.right() - 22.0, cy),
            13.0,
            "a_arrowDropDown",
            contrast_ink(self.pen_color),
        );
        if resp.clicked() {
            self.row_menu = if open {
                None
            } else {
                Some(RowMenu::ShapeStyle)
            };
            self.row_menu_anchor = r.center_bottom();
        }
        x + 78.0
    }

    /// A button with an icon, a label and a dropdown arrow that opens `menu`.
    #[allow(clippy::too_many_arguments)]
    fn row_dropdown(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x: f32,
        cy: f32,
        width: f32,
        icon: &'static str,
        label: &str,
        menu: RowMenu,
    ) -> f32 {
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(width, BTN));
        let resp = ui.interact(r, egui::Id::unique(("row_dropdown", label)), Sense::click());
        let open = self.row_menu == Some(menu);
        p.rect_filled(
            r,
            self.tile_corners(r, 10),
            if open {
                th.accc
            } else if resp.hovered() {
                th.hover()
            } else {
                th.surface
            },
        );
        icons.paint(p, pos2(r.left() + 18.0, cy), 19.0, icon, th.ink);
        // Narrow window: icon only (the menu still names the choice).
        if !label.is_empty() {
            p.text(
                pos2(r.left() + 34.0, cy),
                Align2::LEFT_CENTER,
                crate::i18n::tx(label),
                font(13.0, W::Semi),
                th.ink,
            );
        }
        icons.paint(
            p,
            pos2(r.right() - 12.0, cy),
            16.0,
            "a_arrowDropDown",
            th.muted,
        );
        if resp.clicked() {
            self.row_menu = if open { None } else { Some(menu) };
            self.row_menu_anchor = r.center_bottom();
        }
        x + width + 4.0
    }

    fn row_lasso(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        mut x: f32,
        cy: f32,
    ) {
        let (icon, label) = if self.lasso_rect {
            ("t_border", "Rechteck")
        } else {
            ("r_lasso", "Lasso")
        };
        x = self.row_dropdown(
            ui,
            p,
            th,
            icons,
            x,
            cy,
            124.0,
            icon,
            label,
            RowMenu::LassoShape,
        );
        // What it selects: the same "advanced" button as the eraser.
        let r = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_lasso_filter"), Sense::click())
            .on_hover_text(crate::i18n::t("Was der Lasso auswählt"));
        let open = self.row_menu == Some(RowMenu::LassoFilter);
        advanced_icon(p, th, r, open, resp.hovered());
        if resp.clicked() {
            self.row_menu = if open {
                None
            } else {
                Some(RowMenu::LassoFilter)
            };
            self.row_menu_anchor = r.center_bottom();
        }
        x = row_separator(p, th, x + BTN, cy);
        let how = match self.lasso_mode {
            kritzel_core::selection::LassoMode::Whole => "Ganz",
            kritzel_core::selection::LassoMode::Half => "Zur Hälfte",
            kritzel_core::selection::LassoMode::Partly => "Berührt",
        };
        self.row_dropdown(
            ui,
            p,
            th,
            icons,
            x,
            cy,
            140.0,
            "r_lasso",
            how,
            RowMenu::LassoHow,
        );
    }

    /// Text tool: one button with the defaults for new text boxes (font · size · color); its menu changes them. The
    /// formatting of written text stays in the text box's own bar (user feedback 2026-11-30: two similar bars).
    fn row_text(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x: f32,
        cy: f32,
    ) {
        let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(240.0, BTN));
        let resp = ui
            .interact(r, egui::Id::unique("row_text_defaults"), Sense::click())
            .on_hover_text(crate::i18n::t(
                "Schrift, Grösse, Farbe und Stil für neue Textfelder",
            ));
        let open = self.row_menu == Some(RowMenu::TextDefaults);
        p.rect_filled(
            r,
            self.tile_corners(r, 10),
            if open {
                th.accc
            } else if resp.hovered() {
                th.hover()
            } else {
                th.surface
            },
        );
        let font_label = self
            .text_font
            .unwrap_or(kritzel_core::text::format::FontKey::Sans)
            .label();
        p.text(
            pos2(r.left() + 14.0, cy),
            Align2::LEFT_CENTER,
            "Aa",
            font(16.0, W::Semi),
            // Readable on the tile also with dark text on the dark style.
            Self::visible_pen_color(argb(self.text_color), th.surface),
        );
        p.text(
            pos2(r.left() + 44.0, cy),
            Align2::LEFT_CENTER,
            format!(
                "{} · {} pt",
                crate::i18n::tx(font_label),
                fmt_w(self.text_size)
            ),
            font(13.0, W::Semi),
            th.ink,
        );
        icons.paint(
            p,
            pos2(r.right() - 13.0, cy),
            16.0,
            "a_arrowDropDown",
            th.muted,
        );
        if resp.clicked() {
            self.row_menu = if open {
                None
            } else {
                Some(RowMenu::TextDefaults)
            };
            self.row_menu_anchor = r.center_bottom();
        }
        self.row_label(
            r.center().x,
            crate::i18n::t("Standard für neue Textfelder").to_string(),
        );
    }

    /// The text defaults: font, size, color, bold/italic and alignment of new boxes (the former row, now in the menu).
    fn text_defaults_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(330.0);
        ui.label(
            egui::RichText::new(crate::i18n::t("Neue Textfelder"))
                .font(font(15.0, W::Semi))
                .color(th.ink),
        );
        ui.add_space(4.0);
        // Draw first, then move the layout below the block: the size field (`ui.put`) sets the cursor back up to
        // its own bottom, which put the note on top of the colors.
        let row = Rect::from_min_size(ui.cursor().min, vec2(TEXT_MENU_W, 3.0 * 46.0));
        let p = ui.painter().clone();
        self.row_text_controls(ui, &p, th, icons, row.left(), row.top() + 23.0);
        ui.advance_cursor_after_rect(row);
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Gilt für neue Textfelder; geschriebenen Text formatiert die Leiste am Textfeld.",
            ))
            .font(font(12.0, W::Regular))
            .color(th.muted),
        );
    }

    fn marker_mode_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(250.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (snap, label) in [
            (true, "Text markieren: rastet auf PDF-Text ein"),
            (false, "Frei markieren"),
        ] {
            if super::pointer::menu_choice(ui, icons, th, label, self.marker_pdf_text == snap)
                .clicked()
            {
                self.set_marker_pdf_text(snap);
                self.row_menu = None;
            }
        }
        ui.add_space(6.0);
        // Where two markers overlap: intensify, or look like one area. Stored per stroke.
        for (merge, label) in [
            (false, "Überlagern: verstärken"),
            (true, "Überlagern: gleich"),
        ] {
            if super::pointer::menu_choice(ui, icons, th, label, self.marker_merge == merge)
                .clicked()
            {
                self.set_marker_merge(merge);
                self.row_menu = None;
            }
        }
    }

    /// Label below a button in the modern look.
    fn row_label(&mut self, _x: f32, _label: String) {
        // No labels any more (user feedback 2026-11-30); kept as the one place to add them again.
    }

    /// Font, size, colors, bold/italic and alignment of new text boxes (inside the defaults menu).
    #[allow(clippy::too_many_arguments)]
    fn row_text_controls(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        x0: f32,
        cy0: f32,
    ) {
        // Three lines on one common width (user feedback 2026-12-01: unevenly spaced): font and size, colors, style
        // and alignment.
        let w = TEXT_MENU_W;
        let mut cy = cy0;
        // Line 1: font dropdown fills the space left of − [size] +.
        let size_w = 32.0 + 60.0 + 32.0;
        let font_label = self
            .text_font
            .unwrap_or(kritzel_core::text::format::FontKey::Sans)
            .label();
        self.row_dropdown(
            ui,
            p,
            th,
            icons,
            x0,
            cy,
            w - size_w - 12.0,
            "g_text",
            font_label,
            RowMenu::TextFont,
        );
        let sx = x0 + w - size_w;
        let step = |size: f64, up: bool| {
            if up {
                TEXT_SIZES.iter().copied().find(|s| *s > size + 0.01)
            } else {
                TEXT_SIZES.iter().rev().copied().find(|s| *s < size - 0.01)
            }
        };
        for (up, icon, at) in [(false, "m_minus", sx), (true, "m_add", sx + 92.0)] {
            let r = Rect::from_min_size(pos2(at, cy - BTN / 2.0), vec2(32.0, BTN));
            let next = step(self.text_size, up);
            let resp = ui
                .interact(r, egui::Id::unique(("row_text_size", up)), Sense::click())
                .on_hover_text(crate::i18n::t(if up { "Grösser" } else { "Kleiner" }));
            if resp.hovered() && next.is_some() {
                p.rect_filled(r, self.tile_corners(r, 8), th.hover());
            }
            icons.paint(
                p,
                r.center(),
                18.0,
                icon,
                if next.is_some() { th.ink } else { th.muted },
            );
            if resp.clicked()
                && let Some(size) = next
            {
                self.text_size = size;
            }
        }
        // The size can also be typed (TEXT_SIZE_RANGE); applied on Enter or when the field loses focus.
        let field = Rect::from_min_size(pos2(sx + 34.0, cy - 15.0), vec2(56.0, 30.0));
        let buf_id = egui::Id::unique("row_text_size_field");
        let mut buf: String = ui
            .data(|d| d.get_temp(buf_id))
            .unwrap_or_else(|| fmt_w(self.text_size));
        let resp = ui.put(
            field,
            egui::TextEdit::singleline(&mut buf)
                .align(egui::Align2::CENTER_CENTER)
                .font(font(14.0, W::Semi))
                .text_color(th.ink)
                .margin(egui::Margin::symmetric(4, 4)),
        );
        if resp.has_focus() || resp.changed() {
            ui.data_mut(|d| d.insert_temp(buf_id, buf.clone()));
        }
        if resp.lost_focus() {
            if let Some(size) = parse_text_size(&buf) {
                self.text_size = size;
            }
            ui.data_mut(|d| d.remove::<String>(buf_id));
        }
        cy += 46.0;
        // Line 2: colors spread over the width.
        // The text boxes' palette (the pens' unless chosen otherwise in the settings).
        let n = self.text_palette.len().max(1) as f32;
        let pitch = w / n;
        for index in 0..self.text_palette.len() {
            let c = self.text_palette[index];
            let ctr = pos2(x0 + pitch * (index as f32 + 0.5), cy);
            let resp = ui.interact(
                Rect::from_center_size(ctr, vec2(pitch.min(34.0), BTN)),
                egui::Id::unique(("row_text_color", index)),
                Sense::click(),
            );
            p.circle_filled(ctr, 11.0, argb(c));
            p.circle_stroke(ctr, 11.0, Stroke::new(0.5, th.line2));
            if (self.text_color | 0xFF00_0000) == (c | 0xFF00_0000) {
                p.circle_stroke(ctr, 14.0, Stroke::new(2.5, th.acc));
            }
            if resp.clicked() {
                self.text_color = c;
            }
        }
        cy += 46.0;
        // Line 3: bold, italic, underline, strikethrough | left, center, right; seven buttons spread over the width.
        use kritzel_core::text::format::Align;
        let sep = 17.0;
        let pitch = (w - sep) / 7.0;
        let at = |k: usize| x0 + pitch * (k as f32 + 0.5) + if k >= 4 { sep } else { 0.0 };
        for (k, name) in ["Fett", "Kursiv", "Unterstrichen", "Durchgestrichen"]
            .into_iter()
            .enumerate()
        {
            let r = Rect::from_center_size(pos2(at(k), cy), vec2(38.0, BTN));
            let on = [
                self.text_bold,
                self.text_italic,
                self.text_underline,
                self.text_strike,
            ][k];
            let resp = ui
                .interact(r, egui::Id::unique(("row_text_style", k)), Sense::click())
                .on_hover_text(crate::i18n::tx(name));
            if on {
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
            }
            let ink = if on { th.acc } else { th.ink };
            let c = r.center();
            match k {
                0 => {
                    p.text(c, Align2::CENTER_CENTER, "B", font(16.0, W::Semi), ink);
                }
                1 => {
                    // A slanted I (the fonts have no italic glyph here).
                    let stroke = Stroke::new(1.8, ink);
                    p.line_segment([c + vec2(-2.5, 7.0), c + vec2(2.5, -7.0)], stroke);
                    p.line_segment([c + vec2(-0.5, -7.0), c + vec2(5.5, -7.0)], stroke);
                    p.line_segment([c + vec2(-5.5, 7.0), c + vec2(0.5, 7.0)], stroke);
                }
                2 => {
                    p.text(
                        c + vec2(0.0, -2.0),
                        Align2::CENTER_CENTER,
                        "U",
                        font(16.0, W::Medium),
                        ink,
                    );
                    p.line_segment(
                        [c + vec2(-6.0, 9.0), c + vec2(6.0, 9.0)],
                        Stroke::new(1.6, ink),
                    );
                }
                _ => {
                    p.text(c, Align2::CENTER_CENTER, "S", font(16.0, W::Medium), ink);
                    p.line_segment(
                        [c + vec2(-7.0, 0.5), c + vec2(7.0, 0.5)],
                        Stroke::new(1.6, ink),
                    );
                }
            }
            if resp.clicked() {
                let flag = match k {
                    0 => &mut self.text_bold,
                    1 => &mut self.text_italic,
                    2 => &mut self.text_underline,
                    _ => &mut self.text_strike,
                };
                *flag = !*flag;
                self.text_prefs_changed = true;
            }
        }
        let sep_x = x0 + pitch * 4.0 + sep / 2.0;
        p.line_segment(
            [pos2(sep_x, cy - 12.0), pos2(sep_x, cy + 12.0)],
            Stroke::new(1.0, th.line2),
        );
        for (k, (align, name)) in [
            (Align::Left, "Linksbündig"),
            (Align::Center, "Zentriert"),
            (Align::Right, "Rechtsbündig"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_center_size(pos2(at(k + 4), cy), vec2(38.0, BTN));
            let on = self.text_align == align;
            let resp = ui
                .interact(
                    r,
                    egui::Id::unique(("row_text_align", name)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::tx(name));
            if on {
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
            }
            let ink = if on { th.acc } else { th.ink };
            for (row, len) in [(0, 14.0), (1, 9.0), (2, 14.0), (3, 9.0)] {
                let y = cy - 7.0 + row as f32 * 4.7;
                let (a, b) = match align {
                    Align::Left => (r.center().x - 7.0, r.center().x - 7.0 + len),
                    Align::Center => (r.center().x - len / 2.0, r.center().x + len / 2.0),
                    Align::Right => (r.center().x + 7.0 - len, r.center().x + 7.0),
                };
                p.line_segment([pos2(a, y), pos2(b, y)], Stroke::new(1.6, ink));
            }
            if resp.clicked() {
                self.text_align = align;
                self.text_prefs_changed = true;
            }
        }
    }

    fn row_laser(&mut self, ui: &mut Ui, p: &egui::Painter, th: &Theme, mut x: f32, cy: f32) {
        let red = super::laser::laser_rgb(self.laser_color);
        for (line, label) in [(false, "Punkt"), (true, "Linie")] {
            let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(96.0, BTN));
            let on = self.laser_line == line;
            let resp = ui.interact(r, egui::Id::unique(("row_laser", line)), Sense::click());
            if on {
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
            }
            let icon = pos2(r.left() + 22.0, cy);
            if line {
                let pts: Vec<Pos2> = (0..12)
                    .map(|i| {
                        let t = i as f32 / 11.0;
                        icon + vec2(-10.0 + 20.0 * t, (t * 3.2).sin() * 4.0 - 1.0)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(2.5, red)));
            } else {
                p.circle_filled(icon, 7.0, red.gamma_multiply(0.3));
                p.circle_filled(icon, 3.5, red);
            }
            p.text(
                pos2(r.left() + 42.0, cy),
                Align2::LEFT_CENTER,
                crate::i18n::tx(label),
                font(13.0, W::Semi),
                if on { th.acc } else { th.ink },
            );
            if resp.clicked() && !on {
                self.laser_line = line;
                self.lasso_prefs_changed = true;
            }
            x += 100.0;
        }
        // Colors for online teaching (GitHub #2), swatches like the pen colors.
        x += 8.0;
        for rgb in kritzel_core::settings::LASER_COLORS {
            let r = Rect::from_center_size(pos2(x + 15.0, cy), vec2(30.0, BTN));
            let resp = ui.interact(
                r,
                egui::Id::unique(("row_laser_color", rgb)),
                Sense::click(),
            );
            let on = self.laser_color == rgb;
            p.circle_filled(r.center(), 11.0, super::laser::laser_rgb(rgb));
            p.circle_stroke(r.center(), 11.0, Stroke::new(0.5, th.line2));
            if on {
                p.circle_stroke(r.center(), 14.0, Stroke::new(2.5, th.acc));
            } else if resp.hovered() {
                p.circle_stroke(r.center(), 14.0, Stroke::new(1.0, th.line2));
            }
            if resp.clicked() && !on {
                self.laser_color = rgb;
                self.lasso_prefs_changed = true;
            }
            x += 32.0;
        }
    }

    /// Thickness, stroke type and color of the shapes in one menu.
    fn shape_style_menu(&mut self, ui: &mut Ui, th: &Theme) {
        self.slot_menu(ui, th, Row::Pen);
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(crate::i18n::t("Farbe"))
                .font(font(13.0, W::Semi))
                .color(th.ink),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            // The pens' palette, as in the pen row; new colors are added in the palette.
            for c in self.palette.clone() {
                let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                ui.painter().circle_filled(r.center(), 11.0, argb(c));
                if (self.pen_color | 0xFF00_0000) == (c | 0xFF00_0000) {
                    ui.painter()
                        .circle_stroke(r.center(), 14.0, Stroke::new(2.5, th.acc));
                }
                if resp.clicked() {
                    self.pen_color = c;
                }
            }
        });
    }

    fn lasso_shape_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(200.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (rect, label) in [(false, "Lasso"), (true, "Rechteck")] {
            if super::pointer::menu_choice(ui, icons, th, label, self.lasso_rect == rect).clicked()
            {
                self.lasso_rect = rect;
                self.lasso_prefs_changed = true;
                self.row_menu = None;
            }
        }
    }

    fn lasso_filter_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.set_width(260.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(
            egui::RichText::new(crate::i18n::t("Was wird ausgewählt"))
                .font(font(15.0, W::Semi))
                .color(th.ink),
        );
        ui.add_space(6.0);
        let mut f = self.select_filter;
        let mut tape = self.select_tape;
        let rows: [(&'static str, &str, &mut bool); 7] = [
            ("g_FOUNTAIN", "Handschrift", &mut f.handwriting),
            ("g_HIGHLIGHTER", "Textmarker", &mut f.marker),
            ("ag_shape", "Formen", &mut f.shapes),
            ("g_text", "Textfelder", &mut f.text),
            ("r_image", "Bilder", &mut f.images),
            ("ag_cover", "Abdeckband", &mut tape),
            ("r_table", "Tabellen und Weiteres", &mut f.other),
        ];
        for (icon, label, on) in rows {
            if super::pointer::menu_toggle(ui, icons, th, icon, label, *on).clicked() {
                *on = !*on;
            }
        }
        if f != self.select_filter || tape != self.select_tape {
            self.select_filter = f;
            self.select_tape = tape;
            self.lasso_prefs_changed = true;
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(crate::i18n::t("Der Lasso lässt Ausgeschaltetes stehen."))
                .font(font(12.0, W::Regular))
                .color(th.muted),
        );
    }

    fn lasso_how_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        use kritzel_core::selection::LassoMode;
        ui.set_width(260.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        super::pointer::menu_caption(ui, th, "Wie viel innen liegen muss");
        for (mode, label) in [
            (LassoMode::Whole, "Ganz: alles im Lasso"),
            (LassoMode::Half, "Zur Hälfte"),
            (LassoMode::Partly, "Berührt: ein Teil genügt"),
        ] {
            if super::pointer::menu_choice(ui, icons, th, label, self.lasso_mode == mode).clicked()
            {
                self.lasso_mode = mode;
                self.lasso_prefs_changed = true;
                self.row_menu = None;
            }
        }
    }

    fn text_font_menu(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        use kritzel_core::text::format::FontKey;
        ui.set_width(200.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let current = self.text_font.unwrap_or(FontKey::Sans);
        for key in FontKey::ALL {
            if super::pointer::menu_choice(ui, icons, th, key.label(), current == key).clicked() {
                self.text_font = Some(key);
                self.text_prefs_changed = true;
                self.row_menu = None;
            }
        }
    }
}

/// The "advanced settings" button: two small switches (eraser and lasso).
fn advanced_icon(p: &egui::Painter, th: &Theme, r: Rect, open: bool, hovered: bool) {
    if open {
        p.rect_filled(r, CornerRadius::same(10), th.accc);
    } else if hovered {
        p.rect_filled(r, CornerRadius::same(10), th.hover());
    }
    let ink = if open { th.acc } else { th.ink };
    for (dy, on) in [(-5.0, true), (5.0, false)] {
        let track = Rect::from_center_size(pos2(r.center().x, r.center().y + dy), vec2(18.0, 8.0));
        p.rect_stroke(
            track,
            CornerRadius::same(4),
            Stroke::new(1.4, ink),
            egui::StrokeKind::Inside,
        );
        let knob = if on {
            track.right() - 4.0
        } else {
            track.left() + 4.0
        };
        p.circle_filled(pos2(knob, track.center().y), 2.4, ink);
    }
}

/// Short name of a pen kind for the labels of the modern look.
fn short_pen_name(kind: &str) -> &'static str {
    match kind {
        "BALLPOINT" => "Kuli",
        "REAL_BALLPOINT" => "Echt-Kuli",
        "FOUNTAIN" => "Füller",
        "PENCIL" => "Bleistift",
        "BRUSH" => "Pinsel",
        "CALLIGRAPHY" => "Feder",
        _ => "Buntstift",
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

/// Tapered width slider like Goodnotes: thin on the left, thick on the right, the knob at `value` (logarithmic over
/// `range`). Returns the response and the width under the pointer while it is dragged or clicked. Shared by the tool
/// row and the width menu of the selection bar.
pub(super) fn tapered_slider(
    ui: &mut Ui,
    th: &Theme,
    value: f64,
    range: (f64, f64),
    width: f32,
) -> (egui::Response, Option<f64>) {
    let (track, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click_and_drag());
    let (l, r) = (track.left() + 12.0, track.right() - 12.0);
    let mid = track.center().y;
    let shape = vec![
        pos2(l, mid - 1.0),
        pos2(r, mid - 7.0),
        pos2(r, mid + 7.0),
        pos2(l, mid + 1.0),
    ];
    ui.painter()
        .add(egui::Shape::convex_polygon(shape, th.line2, Stroke::NONE));
    let t = tool_bar::slider_position(value, range) as f32;
    let knob = pos2(l + (r - l) * t, mid);
    ui.painter().circle_filled(knob, 11.0, Color32::WHITE);
    ui.painter().circle_filled(knob, 7.5, th.acc);
    let chosen = (resp.dragged() || resp.clicked() || resp.drag_stopped())
        .then(|| resp.interact_pointer_pos())
        .flatten()
        .map(|q| tool_bar::slider_width(((q.x - l) / (r - l)).clamp(0.0, 1.0) as f64, range));
    (resp, chosen)
}

impl Editor {
    /// Tool row of the paint bucket: the options of its menu as three tiles (opaque or tint, pattern, clear mode).
    fn row_bucket(&mut self, ui: &mut Ui, p: &egui::Painter, th: &Theme, mut x: f32, cy: f32) {
        use kritzel_core::sketch::FillStyle;
        const W_TILE: f32 = 116.0;
        let pattern = match self.bucket.pattern {
            None => "Muster: aus",
            Some(FillStyle::Hachure) => "Schraffur",
            Some(FillStyle::Cross) => "Kreuz",
            Some(_) => "Voll",
        };
        let tiles = [
            (
                0u8,
                if self.bucket.tint {
                    "Getönt"
                } else {
                    "Deckend"
                },
                self.bucket.tint,
            ),
            (1, pattern, self.bucket.pattern.is_some()),
            (2, "Entfernen", self.bucket.clear),
        ];
        for (id, label, on) in tiles {
            let r = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(W_TILE, BTN));
            let resp = ui.interact(r, egui::Id::unique(("row_bucket", id)), Sense::click());
            if on {
                p.rect_filled(r, self.tile_corners(r, 10), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, self.tile_corners(r, 10), th.hover());
            } else if self.row_modern {
                p.rect_filled(r, self.tile_corners(r, 12), th.surface2);
            }
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tx(label),
                font(13.0, W::Semi),
                if on { th.acc } else { th.ink },
            );
            if resp.clicked() {
                match id {
                    0 => self.bucket.tint = !self.bucket.tint,
                    1 => {
                        // off → hatch → cross → solid → off
                        self.bucket.pattern = match self.bucket.pattern {
                            None => Some(FillStyle::Hachure),
                            Some(FillStyle::Hachure) => Some(FillStyle::Cross),
                            Some(FillStyle::Cross) => Some(FillStyle::Solid),
                            Some(_) => None,
                        }
                    }
                    _ => self.bucket.clear = !self.bucket.clear,
                }
            }
            x += W_TILE + 4.0;
        }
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
    fn pen_and_marker_rows_choose_their_palettes_apart() {
        use kritzel_core::palette::ALL;
        let mut ed = ink_page();
        // The marker row chooses Neon: the pen row keeps Standard.
        ed.choose_tool_palette(true, Some(6));
        assert_eq!(ed.tool_palette(true), ALL[6].colors);
        assert_eq!(ed.tool_palette(false), ALL[0].colors);
        // The pen row chooses Meer: the marker keeps Neon.
        ed.choose_tool_palette(false, Some(2));
        assert_eq!(ed.tool_palette(false), ALL[2].colors);
        assert_eq!(ed.tool_palette(true), ALL[6].colors);
        // "Wie Stift" in the marker row: the pens' palette again, also after another change.
        ed.choose_tool_palette(true, None);
        ed.choose_tool_palette(false, Some(3));
        assert_eq!(ed.tool_palette(true), ALL[3].colors);
        assert_eq!(ed.tool_palette_index(true), None);
        // The pen row has no "Wie Stift": nothing changes.
        ed.choose_tool_palette(false, None);
        assert_eq!(ed.tool_palette_index(false), Some(3));
    }

    #[test]
    fn workspace_ink_switches_both_ways_in_the_compact_row() {
        let mut ed = ink_page();
        ed.goodnotes_view = true;
        ed.select_tool(Tool::Pen("FOUNTAIN"));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(384.0, 600.0));
        let mut icons = Icons::default();
        let mut frame = |ed: &mut Editor, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| ed.tool_row(ui, &Theme::DARK, &mut icons, screen),
            )
            .drop_without_applying_deltas();
        };
        frame(&mut ed, vec![]);
        frame(&mut ed, vec![]);
        assert!(ed.row_fold >= 1);
        for (index, tool, menu) in [
            (1.5, Tool::Pen("HIGHLIGHTER"), None),
            (1.5, Tool::Pen("HIGHLIGHTER"), Some(RowMenu::MarkerMode)),
            (0.5, Tool::Pen("FOUNTAIN"), None),
        ] {
            let row = ed.tool_row_rect.unwrap();
            let pos = pos2(row.left() + 8.0 + index * BTN, row.center().y);
            for pressed in [true, false] {
                frame(
                    &mut ed,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            assert!(ed.tool == tool);
            assert_eq!(ed.row_menu, menu);
        }
    }

    #[test]
    fn workspace_tape_enters_and_exits_from_the_lower_toolbar() {
        let mut ed = ink_page();
        ed.goodnotes_view = true;
        ed.show_pages = false;
        ed.show_favs = false;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(384.0, 600.0));
        let pen = crate::pen::PenFrame {
            samples: vec![],
            near: false,
        };
        let mut icons = Icons::default();
        let mut time = 0.0;
        let mut frame = |ed: &mut Editor, events| {
            time += 0.25;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    ed.editor_ui(ui, &Theme::DARK, &mut icons, &pen, false);
                },
            );
            let shapes = std::mem::take(&mut output.shapes);
            output.drop_without_applying_deltas();
            shapes
        };
        frame(&mut ed, vec![]);
        frame(&mut ed, vec![]);
        let mut click = |ed: &mut Editor, pos| {
            for pressed in [true, false] {
                frame(
                    ed,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            frame(ed, vec![]);
            frame(ed, vec![])
        };
        let row = ed.tool_row_rect.unwrap();
        assert!(ed.row_fold >= 1);
        let shapes = click(&mut ed, pos2(row.left() + 8.0 + 2.5 * BTN, row.center().y));
        assert!(ed.study.covering);
        assert!(
            ed.tool_row_rect.is_none(),
            "the tape options replace the pen row"
        );
        let tape_bar = ed.study.toolbar.unwrap();
        let active_button = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                Shape::Circle(circle)
                    if circle.fill == Theme::DARK.accc && tape_bar.contains(circle.center) =>
                {
                    Some(circle.center)
                }
                _ => None,
            })
            .expect("the selected tape button is visible inside the lower toolbar");
        click(&mut ed, active_button);
        assert!(!ed.study.covering);
        assert!(ed.study.toolbar.is_none());
        assert!(ed.tool_row_rect.is_some(), "the pen row is restored");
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

    /// Pen samples along a path from `a` to `b` (page points), through the real input path.
    fn drag(ed: &mut Editor, a: (f32, f32), b: (f32, f32)) {
        use super::super::test_util::{frame_with, pen};
        use crate::pen::Phase;
        let ctx = egui::Context::default();
        frame_with(ed, &ctx, vec![], vec![]);
        let view = ed.view(ed.canvas_rect.unwrap());
        let at = |t: f32| view.to_screen(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        frame_with(ed, &ctx, vec![], vec![pen(Phase::Down, at(0.0))]);
        for i in 1..=8 {
            frame_with(ed, &ctx, vec![], vec![pen(Phase::Move, at(i as f32 / 8.0))]);
        }
        frame_with(ed, &ctx, vec![], vec![pen(Phase::Up, at(1.0))]);
    }

    #[test]
    fn the_rectangle_lasso_selects_only_the_kinds_switched_on() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"ink","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,200,110,0.5]},
                {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[300,100,400,150]}
            ]),
            Tool::Lasso,
        );
        ed.lasso_rect = true;
        ed.select_filter.shapes = false;
        drag(&mut ed, (60.0, 60.0), (450.0, 200.0));
        assert_eq!(
            ed.sel,
            ["ink"],
            "the rectangle covers both, the filter leaves the shape"
        );
        ed.select_filter.shapes = true;
        ed.sel.clear();
        drag(&mut ed, (60.0, 60.0), (450.0, 200.0));
        assert_eq!(ed.sel.len(), 2);
    }

    #[test]
    fn the_laser_draws_nothing_into_the_page() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Laser);
        drag(&mut ed, (100.0, 100.0), (300.0, 200.0));
        assert!(
            ed.elements().is_empty() && ed.undo.is_empty(),
            "nothing written"
        );
        assert!(ed.laser.point_count() >= 5, "a trail to fade");
    }

    /// One whole editor frame (header, canvas, row), without a GPU.
    fn frame_with(ed: &mut Editor, ctx: &egui::Context, _: Vec<egui::Event>, _: Vec<()>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                ed.editor_ui(
                    ui,
                    &crate::theme::Theme::LIGHT,
                    &mut Icons::default(),
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn the_row_hides_for_dialogs_the_study_bar_and_an_open_text_box() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.goodnotes = true;
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.tool_row_rect.is_some(), "shown with a pen");
        // Settings open (user report 2026-11-30: the row lay over the settings page).
        ed.input_blocked = true;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.tool_row_rect.is_none());
        ed.input_blocked = false;
        // The study bar takes the place.
        ed.study.covering = true;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.tool_row_rect.is_none());
        ed.study.covering = false;
        // Text tool: the row shows the defaults, an open text box has its own bar.
        ed.select_tool(Tool::Text);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.tool_row_rect.is_some());
        ed.open_text(100.0, 100.0);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.tool_row_rect.is_none());
    }

    /// User report 2026-12-15: with a second notebook (or the picker) alongside, the row lay over the header of the
    /// other half. It stays over the notebook's half, on either side, and folds there instead.
    #[test]
    fn the_row_stays_over_the_notebook_half_when_a_document_is_alongside() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.goodnotes = true;
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.row_fold, 0, "the whole window: nothing folded");
        let alone = ed.tool_row_rect.expect("row shown with a pen");
        for (on_left, with_editor) in [(false, false), (false, true), (true, true)] {
            ed.split.open = true;
            ed.split.view.on_left = on_left;
            ed.split.editor = with_editor
                .then(|| Box::new(editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"))));
            frame_with(&mut ed, &ctx, vec![], vec![]);
            let row = ed.tool_row_rect.expect("row shown with a pen");
            let half = ed.canvas_rect.expect("notebook half laid out");
            assert!(half.width() < 700.0, "split in halves: {half:?}");
            assert!(
                row.left() >= half.left() && row.right() <= half.right(),
                "on_left {on_left}, editor {with_editor}: row {row:?} outside the notebook {half:?}"
            );
            assert!(ed.row_fold > 0, "folded to fit the half");
        }
        ed.close_split().unwrap();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.tool_row_rect, Some(alone), "back to the whole window");
    }

    /// User report 2026-12-11: an invisible area below the row where the pen could not start (white hover dot), the
    /// size of a closed menu. A menu closed by its own button (or a tool change) must not keep blocking the pen.
    #[test]
    fn a_closed_row_menu_no_longer_blocks_the_pen() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.goodnotes = true;
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let row = ed.tool_row_rect.expect("row shown with a pen");
        ed.row_menu = Some(RowMenu::Slot);
        ed.row_menu_anchor = row.center_bottom();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let menu = ed.row_menu_rect.expect("open menu blocks the pen");
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.float_rects.contains(&menu));
        // Closed like a second click on its button does (no press outside, no Esc).
        ed.row_menu = None;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.row_menu_rect.is_none());
        assert!(
            !ed.float_rects.iter().any(|r| r.contains(menu.center())),
            "nothing invisible is left where the menu was"
        );
        // Same when the row hides while a menu is open (settings, study bar, …).
        ed.row_menu = Some(RowMenu::Slot);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.row_menu_rect.is_some());
        ed.input_blocked = true;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.input_blocked = false;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.row_menu_rect.is_none());
    }

    #[test]
    fn a_typed_text_size_is_read_with_comma_or_dot_and_kept_in_range() {
        assert_eq!(super::parse_text_size("9"), Some(9.0));
        assert_eq!(super::parse_text_size(" 7,5 pt"), Some(7.5));
        assert_eq!(super::parse_text_size("1"), Some(4.0));
        assert_eq!(super::parse_text_size("500"), Some(144.0));
        assert_eq!(super::parse_text_size("abc"), None);
        assert_eq!(super::TEXT_SIZES[0], 6.0);
    }

    #[test]
    fn with_the_laser_the_mouse_points_instead_of_selecting() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Laser);
        ed.stylus_only = true;
        assert!(!ed.mouse_selects(crate::pen::Source::Maus));
        ed.select_tool(Tool::Lasso);
        assert!(ed.mouse_selects(crate::pen::Source::Maus));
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
            ("formen", Tool::Shape, Some(RowMenu::ShapeStyle)),
            ("formen-mathe", Tool::Shape, None),
            ("lasso", Tool::Lasso, Some(RowMenu::LassoFilter)),
            ("text", Tool::Text, Some(RowMenu::TextDefaults)),
            ("stift-modern", Tool::Pen("FOUNTAIN"), None),
            (
                "stift-dicke-modern",
                Tool::Pen("FOUNTAIN"),
                Some(RowMenu::Slot),
            ),
            ("abdecken-modern", Tool::Pen("FOUNTAIN"), None),
            ("abdecken-klassisch-gn", Tool::Pen("FOUNTAIN"), None),
            ("klassisch-ohne", Tool::Pen("CALLIGRAPHY"), None),
            (
                "textmarker-modern",
                Tool::Pen("HIGHLIGHTER"),
                Some(RowMenu::MarkerMode),
            ),
            ("laser", Tool::Laser, None),
            ("formen-modern", Tool::Shape, None),
            (
                "textmarker-palette-modern",
                Tool::Pen("HIGHLIGHTER"),
                Some(RowMenu::PaletteChoice),
            ),
            (
                "palettenfarbe",
                Tool::Pen("FOUNTAIN"),
                Some(RowMenu::PaletteColor),
            ),
            ("text-modern", Tool::Text, None),
            ("text-dunkel-modern", Tool::Text, None),
            ("laser-dunkel-modern", Tool::Laser, None),
            // User report 2026-12-12: the switches have to be blue when on, also in the modern look.
            (
                "radierer-erweitert-dunkel-modern",
                Tool::Eraser,
                Some(RowMenu::EraserAdvanced),
            ),
            // Narrow windows with the page bar open: the row folds instead of covering the side columns.
            ("stift-schmal", Tool::Pen("FOUNTAIN"), None),
            ("stift-eng", Tool::Pen("FOUNTAIN"), Some(RowMenu::PenKind)),
            (
                "textmarker-eng",
                Tool::Pen("HIGHLIGHTER"),
                Some(RowMenu::Palette),
            ),
            ("formen-eng", Tool::Shape, Some(RowMenu::Shapes)),
        ] {
            let narrow = name.ends_with("-schmal") || name.ends_with("-eng");
            let w = if name.ends_with("-eng") {
                672.0
            } else if narrow {
                864.0
            } else {
                1280.0
            };
            let mut ed = editor_with(serde_json::json!([]), tool);
            ed.goodnotes = !name.starts_with("klassisch-ohne");
            ed.row_modern = name.ends_with("modern");
            ed.selection_bar_top = false;
            ed.show_pages = narrow;
            ed.apply_tool_bar();
            ed.pen_color = ed.palette[1];
            if name.starts_with("abdecken") {
                ed.toggle_cover_tool();
            }
            ed.shape_menu = name == "formen-mathe";
            if name.contains("palette") {
                // The marker on a palette of its own (Pastell).
                ed.choose_marker_palette(Some(5));
                ed.hl_color = ed.hl_palette[2];
            }
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let theme = if name.contains("dunkel") {
                crate::theme::Theme::DARK
            } else {
                crate::theme::Theme::LIGHT
            };
            theme.apply(&ctx);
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
                        Some(RowMenu::ShapeStyle) => pos2(r.right() - 40.0, r.bottom() - 4.0),
                        Some(RowMenu::TextDefaults) => pos2(r.center().x, r.bottom() - 4.0),
                        Some(RowMenu::MarkerMode) => pos2(r.left() + 90.0, r.bottom() - 4.0),
                        Some(RowMenu::PenKind | RowMenu::Shapes) => {
                            pos2(r.left() + 36.0, r.bottom() - 4.0)
                        }
                        Some(RowMenu::Palette | RowMenu::PaletteChoice) => {
                            pos2(r.right() - 36.0, r.bottom() - 4.0)
                        }
                        _ => pos2(r.left() + 150.0, r.bottom() - 4.0),
                    };
                }
                output = Some(ctx.run_ui(qa_render::input(w, 520.0, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &theme,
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
                w,
                520.0,
                &format!("werkzeugzeile-{name}"),
            );
        }
    }
}
