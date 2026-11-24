//! Header bar dialogs like the legacy Android app: tapping the title opens "Heft umbenennen" (rename notebook), tapping
//! "Seite x von y" opens "Zu Seite springen" (go to page); the ⋮ (page) menu has "Seiten auswählen …" (select pages:
//! new notebook from the chosen pages). On the tablet in the legacy Android style (`material::modal`), on the PC as a
//! familiar egui window.
use super::*;

pub(super) enum HeaderDialog {
    Rename(String),
    Jump(String),
    /// Chosen pages (same order as the notebook's pages).
    Extract(Vec<bool>),
}

impl Editor {
    pub(super) fn open_rename_dialog(&mut self) {
        self.header_dialog = Some(HeaderDialog::Rename(self.file.meta.title.clone()));
    }

    pub(super) fn open_jump_dialog(&mut self) {
        self.header_dialog = Some(HeaderDialog::Jump(self.page_numbers().0.to_string()));
    }

    pub(super) fn open_extract_dialog(&mut self) {
        self.header_dialog = Some(HeaderDialog::Extract(vec![
            false;
            self.file.meta.pages.len()
        ]));
    }

    pub(super) fn header_dialog_ui(&mut self, ui: &Ui) -> Option<EdAction> {
        let mut dialog = self.header_dialog.take()?;
        // Comment pages do not count (`editor_comment_page`).
        let pages = self.page_numbers().1;
        let mut done = false;
        let mut act = None;
        let modal = crate::material::modal(
            ui.ctx(),
            egui::Id::unique("editor_header_dialog"),
            |ui| {
                ui.set_width(340.0);
                match &mut dialog {
                    HeaderDialog::Rename(name) => {
                        ui.heading(crate::i18n::t("Heft umbenennen"));
                        let field =
                            ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                        field.request_focus();
                        let enter =
                            field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::t("OK")).clicked() || enter {
                                let title = name.trim();
                                if !title.is_empty() && title != self.file.meta.title {
                                    self.file.meta.title = title.to_owned();
                                    self.dirty = true;
                                }
                                done = true;
                            }
                            if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                                done = true;
                            }
                        });
                    }
                    HeaderDialog::Jump(text) => {
                        ui.heading(crate::i18n::trs(format!("Zu Seite springen (1 – {pages})")));
                        let field =
                            ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                        field.request_focus();
                        text.retain(|c| c.is_ascii_digit());
                        text.truncate(5);
                        let enter =
                            field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::t("Springen")).clicked() || enter {
                                if let Ok(n) = text.parse::<usize>() {
                                    let target = self.index_of_number(n.clamp(1, pages.max(1)));
                                    if let Some(target) = target {
                                        self.go_aligned(target, scroll::Align::Top);
                                    }
                                }
                                done = true;
                            }
                            if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                                done = true;
                            }
                        });
                    }
                    HeaderDialog::Extract(chosen) => {
                        ui.heading(crate::i18n::t("Seiten auswählen"));
                        ui.label(crate::i18n::t("Wähle Seiten und lege daraus ein neues Heft an. Als PDF geht es über „Als PDF exportieren“ (Seiten wählbar)."));
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for (i, on) in chosen.iter_mut().enumerate() {
                                    ui.checkbox(on, crate::i18n::trs(format!("Seite {}", i + 1)));
                                }
                            });
                        let any = chosen.iter().any(|on| *on);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(any, egui::Button::new(crate::i18n::t("Neues Heft")))
                                .clicked()
                            {
                                let ids: Vec<String> = self
                                    .file
                                    .meta
                                    .pages
                                    .iter()
                                    .zip(chosen.iter())
                                    .filter(|(_, on)| **on)
                                    .map(|(p, _)| p.id.clone())
                                    .collect();
                                act = Some(EdAction::ExtractPages(ids));
                                done = true;
                            }
                            if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                                done = true;
                            }
                        });
                    }
                }
            },
        );
        if !done && !modal.should_close() {
            self.header_dialog = Some(dialog);
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extract_dialog_starts_with_no_page_chosen() {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Heft",
            "pages": [{"id": "a", "w": 1.0, "h": 1.0, "tpl": "BLANK"}, {"id": "b", "w": 1.0, "h": 1.0, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.open_extract_dialog();
        match &ed.header_dialog {
            Some(HeaderDialog::Extract(chosen)) => assert_eq!(chosen, &[false, false]),
            _ => panic!("Dialog erwartet"),
        }
    }
}
