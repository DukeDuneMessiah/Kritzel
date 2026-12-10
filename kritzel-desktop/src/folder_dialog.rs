//! "Neuer Ordner" (new folder) dialog like Android `LibraryScreen` (`newFolderDialog`) and web `newFolderDialog`:
//! name (subfolders with `/`) and optionally a base color. The rules live in the core (`library::create_folder`).
//! It is opened by the library ("Neu" › "Neuer Ordner …") and the OneNote header bar ("Neue Gruppe …" / new group).
use super::*;
use kritzel_core::folders;

pub(super) struct FolderDialog {
    /// Folder under which it is created ("" = top level).
    parent: String,
    name: String,
    /// Base color 0–7, `None` = like the parent folder or the default color.
    color: Option<i64>,
    /// Level (shade 0–4) of the base color, `None` = automatic (as in the folder's "Ordnerfarbe" menu).
    accent: Option<i64>,
    error: Option<String>,
    focused: bool,
    /// From the OneNote header bar: show the new group afterwards.
    from_tabs: bool,
}

impl FolderDialog {
    pub(super) fn new(parent: &str, from_tabs: bool) -> Self {
        FolderDialog {
            parent: parent.to_string(),
            name: String::new(),
            color: None,
            accent: None,
            error: None,
            focused: false,
            from_tabs,
        }
    }
}

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl App {
    pub(super) fn open_folder_dialog(&mut self, parent: &str, from_tabs: bool) {
        if self.lib.data_dir().is_none() {
            self.toast("Zuerst eine Ablage wählen.");
            return;
        }
        self.folder_dialog = Some(FolderDialog::new(parent, from_tabs));
    }

    pub(super) fn folder_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(dialog) = &mut self.folder_dialog else {
            return;
        };
        let mut cancel = false;
        let mut create = false;
        // The level swatches show the shades of the color the folder will have (own or inherited).
        let base = dialog
            .color
            .map_or_else(|| self.lib.folder_base(&dialog.parent), |c| c as usize);
        // Folder palette (setting `folderPalette`): the swatches show the colors the folders will have.
        let palette = self.lib.folder_palette.clone();
        let palette = palette.as_deref();
        let title = if dialog.parent.is_empty() {
            "Neuer Ordner".to_string()
        } else {
            let leaf = dialog.parent.rsplit('/').next().unwrap_or(&dialog.parent);
            format!("Neuer Unterordner in „{leaf}“")
        };
        let modal = crate::material::card(
            ctx,
            th,
            egui::Id::unique("kritzel_new_folder"),
            360.0,
            |ui| {
                crate::material::card_title(ui, th, &title, Some("Name (Unterordner mit /)"));
                let field = ui.add(
                    egui::TextEdit::singleline(&mut dialog.name)
                        .hint_text(crate::i18n::t("z. B. Mathe"))
                        .font(font(13.5, W::Regular))
                        .margin(vec2(10.0, 8.0))
                        .desired_width(f32::INFINITY),
                );
                if !dialog.focused {
                    field.request_focus();
                    dialog.focused = true;
                }
                if field.changed() {
                    dialog.error = None;
                }
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
                if let Some(error) = &dialog.error {
                    ui.label(
                        egui::RichText::new(crate::i18n::tx(error))
                            .font(font(12.5, W::Regular))
                            .color(th.err),
                    );
                }
                ui.add_space(8.0);
                let color_name = match dialog.color {
                    Some(c) => folders::base_name(c as usize, palette),
                    None if dialog.parent.is_empty() => "Standardfarbe".into(),
                    None => "wie Oberordner".into(),
                };
                ui.label(
                    egui::RichText::new(crate::i18n::trs(format!("Farbe: {color_name}")))
                        .font(font(12.5, W::Medium))
                        .color(th.muted),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // "Auto": a swatch with a dashed-looking ring (no own color).
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                    if dialog.color.is_none() {
                        ui.painter()
                            .circle_stroke(rect.center(), 13.0, Stroke::new(2.0, th.acc));
                    }
                    ui.painter()
                        .circle_stroke(rect.center(), 10.0, Stroke::new(1.5, th.line2));
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "A",
                        font(11.0, W::Semi),
                        th.muted,
                    );
                    if resp.on_hover_text(crate::i18n::t("Auto")).clicked() {
                        dialog.color = None;
                    }
                    for i in 0..folders::base_count(palette) {
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                        if dialog.color == Some(i as i64) {
                            ui.painter().circle_stroke(
                                rect.center(),
                                13.0,
                                Stroke::new(2.0, th.acc),
                            );
                        }
                        ui.painter().circle_filled(
                            rect.center(),
                            10.0,
                            rgb(folders::base_rgb(i, palette)),
                        );
                        if resp
                            .on_hover_text(crate::i18n::tx(&folders::base_name(i, palette)))
                            .clicked()
                        {
                            dialog.color = Some(i as i64);
                        }
                    }
                });
                ui.add_space(6.0);
                let level_name = match dialog.accent {
                    Some(step) => folders::STEP_NAMES[step as usize],
                    None => "automatisch",
                };
                ui.label(
                    egui::RichText::new(crate::i18n::trs(format!("Stufe: {level_name}")))
                        .font(font(12.5, W::Medium))
                        .color(th.muted),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // "Auto" like the color row: a ring with "A" (the level follows the folder depth).
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                    if dialog.accent.is_none() {
                        ui.painter()
                            .circle_stroke(rect.center(), 13.0, Stroke::new(2.0, th.acc));
                    }
                    ui.painter()
                        .circle_stroke(rect.center(), 10.0, Stroke::new(1.5, th.line2));
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "A",
                        font(11.0, W::Semi),
                        th.muted,
                    );
                    if resp.on_hover_text(crate::i18n::t("Auto")).clicked() {
                        dialog.accent = None;
                    }
                    for (step, name) in folders::STEP_NAMES.iter().enumerate() {
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                        if dialog.accent == Some(step as i64) {
                            ui.painter().circle_stroke(
                                rect.center(),
                                13.0,
                                Stroke::new(2.0, th.acc),
                            );
                        }
                        ui.painter().circle_filled(
                            rect.center(),
                            10.0,
                            rgb(folders::shade_in(base, step, palette)),
                        );
                        if resp.on_hover_text(crate::i18n::tx(name)).clicked() {
                            dialog.accent = Some(step as i64);
                        }
                    }
                });
                ui.add_space(12.0);
                let empty = kritzel_core::library::normalize_folder(&dialog.name).is_empty();
                match crate::material::card_buttons(ui, th, Some("Abbrechen"), "Anlegen", false) {
                    Some(true) if !empty => create = true,
                    Some(false) => cancel = true,
                    _ => {}
                }
            },
        );
        if modal.should_close() {
            cancel = true;
        }
        if cancel {
            self.folder_dialog = None;
            return;
        }
        if !create {
            return;
        }
        let Some(dialog) = self.folder_dialog.as_mut() else {
            return;
        };
        let (parent, name, color, accent, from_tabs) = (
            dialog.parent.clone(),
            dialog.name.clone(),
            dialog.color,
            dialog.accent,
            dialog.from_tabs,
        );
        let leaf = kritzel_core::library::normalize_folder(&name);
        let target = kritzel_core::library::normalize_folder(&format!("{parent}/{leaf}"));
        if self.lib.has_folder(&target) {
            dialog.error = Some(format!("Den Ordner „{leaf}“ gibt es hier schon."));
            return;
        }
        match self.lib.create_folder(&parent, &name, color, accent) {
            Ok(path) => {
                self.folder_dialog = None;
                if from_tabs {
                    self.tab_group = path;
                }
                self.toast(format!("Ordner „{leaf}“ angelegt"));
            }
            Err(error) => {
                if let Some(dialog) = self.folder_dialog.as_mut() {
                    dialog.error = Some(error);
                }
            }
        }
    }
}
