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
        let title = if dialog.parent.is_empty() {
            "Neuer Ordner".to_string()
        } else {
            let leaf = dialog.parent.rsplit('/').next().unwrap_or(&dialog.parent);
            format!("Neuer Unterordner in „{leaf}“")
        };
        let modal = crate::material::modal(ctx, egui::Id::unique("kritzel_new_folder"), |ui| {
            ui.set_width(360.0);
            ui.heading(crate::i18n::tx(&title));
            ui.add_space(8.0);
            ui.label(crate::i18n::t("Name (Unterordner mit /)"));
            let field = ui.add(
                egui::TextEdit::singleline(&mut dialog.name)
                    .hint_text(crate::i18n::t("z. B. Mathe"))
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
            ui.add_space(10.0);
            let color_name = match dialog.color {
                Some(c) => folders::BASE_NAMES[c as usize].to_string(),
                None if dialog.parent.is_empty() => "Standardfarbe".into(),
                None => "wie Oberordner".into(),
            };
            ui.label(
                egui::RichText::new(crate::i18n::trs(format!("Farbe: {color_name}")))
                    .color(th.muted),
            );
            ui.horizontal(|ui| {
                let auto = ui.selectable_label(dialog.color.is_none(), crate::i18n::t("Auto"));
                if auto.clicked() {
                    dialog.color = None;
                }
                for (i, base) in folders::BASE_RGB.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                    let selected = dialog.color == Some(i as i64);
                    if selected {
                        ui.painter()
                            .circle_stroke(rect.center(), 13.0, Stroke::new(2.0, th.acc));
                    }
                    ui.painter().circle_filled(rect.center(), 10.0, rgb(*base));
                    if resp.on_hover_text(folders::BASE_NAMES[i]).clicked() {
                        dialog.color = Some(i as i64);
                    }
                }
            });
            if let Some(error) = &dialog.error {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(crate::i18n::tx(error)).color(th.err));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let empty = kritzel_core::library::normalize_folder(&dialog.name).is_empty();
                if ui
                    .add_enabled(!empty, egui::Button::new(crate::i18n::t("Anlegen")))
                    .clicked()
                {
                    create = true;
                }
                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                    cancel = true;
                }
            });
        });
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
        let (parent, name, color, from_tabs) = (
            dialog.parent.clone(),
            dialog.name.clone(),
            dialog.color,
            dialog.from_tabs,
        );
        let leaf = kritzel_core::library::normalize_folder(&name);
        let target = kritzel_core::library::normalize_folder(&format!("{parent}/{leaf}"));
        if self.lib.has_folder(&target) {
            dialog.error = Some(format!("Den Ordner „{leaf}“ gibt es hier schon."));
            return;
        }
        match self.lib.create_folder(&parent, &name, color) {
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
