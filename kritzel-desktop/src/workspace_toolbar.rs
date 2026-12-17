//! Shared workspace header. All editing actions use the normal Editor commands.
use super::tool_row::RowMenu;
use super::*;
use crate::widgets::{icon_button, painted_icon_button};

#[derive(Clone, Copy)]
pub(super) enum WorkspaceInk {
    Pen,
    Pencil,
    Marker,
}

impl WorkspaceInk {
    pub(super) fn paint(
        self,
        icons: &mut Icons,
        painter: &egui::Painter,
        center: Pos2,
        size: f32,
        color: Color32,
        outline: Color32,
    ) {
        let (fill, glyph) = match self {
            Self::Pen => ("workspace_pen_ink", "workspace_pen"),
            Self::Pencil => ("workspace_pencil_ink", "workspace_pencil"),
            Self::Marker => ("workspace_marker_ink", "workspace_marker"),
        };
        icons.paint(painter, center, size, fill, color);
        icons.paint(painter, center, size, glyph, outline);
    }
}

impl Editor {
    pub(super) fn goodnotes_header(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        app_theme: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let th = *app_theme;
        ui.painter().rect_filled(bar, 0, th.surface2);
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 3.0))));
        row.set_clip_rect(ui.clip_rect().intersect(bar));
        let mut action = None;
        crate::wheel_scroll::horizontal(
            &mut row,
            "workspace_header",
            egui::ScrollArea::horizontal().auto_shrink([false, true]),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if icon_button(ui, &th, icons, "m_back", false, "Zurück").clicked() {
                        action = Some(EdAction::Back);
                    }
                    if icon_button(
                        ui,
                        &th,
                        icons,
                        "workspace_pages",
                        self.show_pages,
                        "Seitenübersicht",
                    )
                    .clicked()
                    {
                        self.show_pages = !self.show_pages;
                    }
                    if icon_button(ui, &th, icons, "r_search", false, "Suchen").clicked() {
                        self.begin_search();
                    }
                    if icon_button(ui, &th, icons, "r_undo", false, "Rückgängig").clicked() {
                        self.active_mut().do_undo();
                    }
                    if icon_button(ui, &th, icons, "r_redo", false, "Wiederholen").clicked() {
                        self.active_mut().do_redo();
                    }
                    ui.separator();
                    let pen = match self.tool {
                        Tool::Pen(k) if k != "HIGHLIGHTER" => {
                            self.last_ink_pen = k;
                            k
                        }
                        _ => self.last_ink_pen,
                    };
                    for (tool, icon, label, menu) in [
                        (
                            Tool::Lasso,
                            "workspace_lasso",
                            "Lasso",
                            RowMenu::LassoFilter,
                        ),
                        (Tool::Pen(pen), "workspace_pen", "Stift", RowMenu::PenKind),
                        (
                            Tool::Eraser,
                            "workspace_eraser",
                            "Radierer",
                            RowMenu::EraserMode,
                        ),
                        (Tool::Text, "workspace_text", "Text", RowMenu::TextDefaults),
                        (
                            Tool::Shape,
                            "workspace_shapes",
                            "Formen",
                            RowMenu::ShapeStyle,
                        ),
                    ] {
                        let pen_button = matches!(tool, Tool::Pen(_));
                        let selected = (self.tool == tool
                            || (pen_button && self.tool == Tool::Pen("HIGHLIGHTER")))
                            && !self.study.covering;
                        let button = if pen_button {
                            painted_icon_button(ui, &th, selected, label, |p, center, ink| {
                                WorkspaceInk::Pen.paint(
                                    icons,
                                    p,
                                    center,
                                    24.0,
                                    argb(self.pen_color),
                                    ink,
                                );
                            })
                        } else {
                            icon_button(ui, &th, icons, icon, selected, label)
                        };
                        if button.clicked() {
                            if selected && self.tool == tool {
                                self.toggle_row_menu(menu, button.rect.center_bottom());
                            } else {
                                self.row_menu = None;
                                self.select_tool(tool);
                            }
                        }
                    }
                    if icon_button(ui, &th, icons, "workspace_blocks", false, "Bausteine").clicked()
                    {
                        action = Some(EdAction::BlockGallery);
                    }
                    if icon_button(ui, &th, icons, "workspace_image", false, "Bild einfügen")
                        .clicked()
                        && let Err(e) = self.active_mut().pick_image(ui.ctx())
                    {
                        action = Some(EdAction::Toast(e));
                    }
                    if icon_button(
                        ui,
                        &th,
                        icons,
                        "workspace_laser",
                        self.tool == Tool::Laser,
                        "Laserpointer",
                    )
                    .clicked()
                    {
                        self.toggle_tool(Tool::Laser);
                    }
                    ui.separator();
                    if !self.is_endless_page()
                        && icon_button(
                            ui,
                            &th,
                            icons,
                            "workspace_page_add",
                            false,
                            "Seite hinzufügen",
                        )
                        .clicked()
                    {
                        self.add_page();
                    }
                    let share =
                        icon_button(ui, &th, icons, "r_share", false, "Teilen und exportieren");
                    egui::Popup::menu(&share).app_menu().show(|ui| {
                        for (label, next) in [
                            ("Als PDF exportieren …", EdAction::ExportPdf),
                            ("Seite als Bild teilen", EdAction::SharePageImage),
                            ("Exportieren als …", EdAction::ExportAs),
                        ] {
                            if crate::editor::menu_row(
                                ui, icons, app_theme, "r_share", label, "", true,
                            )
                            .clicked()
                            {
                                action = Some(next);
                                ui.close();
                            }
                        }
                        for label in [
                            "Notizbucharchiv exportieren",
                            "Zusammenarbeitslink erstellen",
                            "Externen Bildschirm spiegeln",
                        ] {
                            crate::editor::menu_row(
                                ui, icons, app_theme, "r_share", label, "", false,
                            )
                            .on_hover_text(crate::i18n::t("Noch nicht verfügbar"));
                        }
                    });
                    if icon_button(ui, &th, icons, "r_gear", false, "Einstellungen").clicked() {
                        action = Some(EdAction::Settings);
                    }
                    let more = icon_button(ui, &th, icons, "r_more", false, "Mehr");
                    if more.clicked() {
                        self.media.menu = !self.media.menu;
                    }
                    if let Some(next) = self.media_menu(&more, app_theme, icons) {
                        action = Some(next);
                    }
                    let extras =
                        icon_button(ui, &th, icons, "mi_Tune", false, "Weitere Werkzeugoptionen");
                    egui::Popup::menu(&extras).app_menu().show(|ui| {
                        for label in [
                            "Handschrift-Rechtschreibprüfung",
                            "KI-Assistent",
                            "Image Playground",
                            "Sticker und GIFs",
                        ] {
                            crate::editor::menu_row(
                                ui, icons, app_theme, "mi_Tune", label, "", false,
                            )
                            .on_hover_text(crate::i18n::t("Noch nicht verfügbar"));
                        }
                    });
                });
            },
        );
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_header_uses_the_selected_theme_in_light_and_dark_mode() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut editor =
            super::super::test_util::editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 48.0));
        let mut icons = Icons::default();
        for style in crate::theme::ThemeStyle::ALL {
            for dark in [false, true] {
                let theme = style.theme(dark);
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 768.0))),
                        ..Default::default()
                    },
                    |ui| {
                        theme.apply(&ctx);
                        editor.goodnotes_header(ui, bar, &theme, &mut icons);
                    },
                );
                assert!(output.shapes.iter().any(|shape| matches!(
                    &shape.shape,
                    egui::epaint::Shape::Rect(rect) if rect.rect == bar && rect.fill == theme.surface2
                )), "workspace header must follow {style:?}, dark={dark}");
                output.drop_without_applying_deltas();
            }
        }
    }

    #[test]
    #[ignore = "explicit GPU snapshot check"]
    fn goodnotes_header_snapshot() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let th = Theme::DARK;
        th.apply(&ctx);
        let mut editor =
            super::super::test_util::editor_with(serde_json::json!([]), Tool::Pen("HIGHLIGHTER"));
        editor.pen_color = 0xff22_afcf;
        editor.hl_color = 0xffff_c33a;
        editor.goodnotes = true;
        editor.goodnotes_view = true;
        editor.show_pages = false;
        editor.show_favs = false;
        let mut icons = Icons::default();
        for frame in 0..4 {
            let mut out = ctx.run_ui(crate::qa_render::input(1024.0, 704.0, frame), |ui| {
                editor.editor_ui(
                    ui,
                    &th,
                    &mut icons,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            });
            if frame == 3 {
                crate::qa_render::save(&ctx, out, 1024.0, 704.0, "goodnotes-tools");
            } else {
                crate::qa_render::upload(&mut out);
                out.drop_without_applying_deltas();
            }
        }
    }
}
