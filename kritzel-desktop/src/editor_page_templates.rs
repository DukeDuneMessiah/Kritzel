//! Create pages from templates, save a page as a template, delete templates (Android: "+" menu of the page bar,
//! ⋮ menu "Seite als Vorlage speichern …" (save page as template) and "Vorlagen löschen …" (delete templates)). The
//! rules live in the core (`kritzel_core::page_templates`), the files in `page_templates_host`.

use super::*;
use crate::page_templates_host as store;

impl Editor {
    /// New page below the current one with one of the four paper templates (format like the current page).
    pub(super) fn add_page_with_template(&mut self, template: &str) {
        let Some(at) = self.insert_page_at(self.page + 1) else {
            return;
        };
        if let Some(page) = self.file.meta.pages.get(at) {
            let id = page.id.clone();
            if let Err(error) = kritzel_core::page_template::set(&mut self.file.meta, &id, template)
            {
                self.pending_toast = Some(error);
            }
        }
        self.invalidate_shapes();
        self.strip_cache.clear();
    }

    /// New page after the current one from a saved template. Returns the inserted page index.
    pub(crate) fn add_page_from_template(&mut self, id: &str) -> Option<usize> {
        let (at, depth) = self.take_insert_place();
        if !self.can_add_paper_pages() && !self.mixes_pages() {
            return None;
        }
        let template = match store::load(id) {
            Ok(template) => template,
            Err(error) => {
                self.pending_toast = Some(error);
                return None;
            }
        };
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        self.record_pages(&[]);
        self.next_id += 1;
        let new_id = format!("p{}-{}", now_ms(), self.next_id);
        match template.insert_into(&mut self.file, &new_id, Some(at)) {
            Ok(index) => {
                if let Some(depth) = depth {
                    self.place_depth(index, depth);
                }
                self.dirty = true;
                self.study.reload(&self.file);
                self.go_aligned(index, scroll::Align::Top);
                Some(index)
            }
            Err(error) => {
                self.page_undo.pop();
                self.pending_toast = Some(error);
                None
            }
        }
    }

    /// Save the current page as a template under the name.
    fn save_page_as_template(&mut self, name: &str) -> Result<(), String> {
        self.finish_text();
        let id = self.page_ref().id.clone();
        let template = kritzel_core::page_templates::PageTemplate::capture(&self.file, &id, name)?;
        store::save(&template)
    }

    /// Dialogs "Seite als Vorlage speichern" (save page as template) and "Vorlagen löschen" (delete templates).
    pub(super) fn template_dialogs(&mut self, ui: &Ui, th: &Theme) -> Option<EdAction> {
        let mut toast = None;
        if let Some(mut name) = self.media.tpl_save.clone() {
            let (mut save, mut cancel) = (false, false);
            egui::Window::new(crate::i18n::t("Seite als Vorlage speichern"))
                .id(egui::Id::unique(("page_tpl_save", &self.file.meta.id)))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.label(crate::i18n::t("Hintergrund, Format und Inhalt der Seite werden zur Vorlage für neue Seiten."));
                    ui.add_space(6.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text(crate::i18n::t("Name der Vorlage"))
                            .desired_width(300.0),
                    );
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        save = true;
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            cancel = true;
                        }
                        if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(crate::i18n::t("Speichern"))).clicked() {
                            save = true;
                        }
                    });
                });
            if save {
                match self.save_page_as_template(&name) {
                    Ok(()) => toast = Some(format!("Vorlage „{}“ gespeichert", name.trim())),
                    Err(error) => toast = Some(error),
                }
                self.media.tpl_save = None;
            } else if cancel {
                self.media.tpl_save = None;
            } else {
                self.media.tpl_save = Some(name);
            }
        }
        if self.media.tpl_delete {
            let mut close = false;
            let mut remove = None;
            let infos = store::list();
            egui::Window::new(crate::i18n::t("Vorlagen löschen"))
                .id(egui::Id::unique(("page_tpl_delete", &self.file.meta.id)))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    if infos.is_empty() {
                        ui.label(crate::i18n::t("Es gibt keine eigenen Vorlagen."));
                    }
                    for info in &infos {
                        ui.horizontal(|ui| {
                            ui.label(&info.name);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(
                                            egui::RichText::new(crate::i18n::t("Löschen"))
                                                .color(th.err),
                                        )
                                        .clicked()
                                    {
                                        remove = Some(info.id.clone());
                                    }
                                },
                            );
                        });
                    }
                    ui.add_space(8.0);
                    if ui.button(crate::i18n::t("Schliessen")).clicked() {
                        close = true;
                    }
                });
            if let Some(id) = remove
                && let Err(error) = store::delete(&id)
            {
                toast = Some(error);
            }
            if close {
                self.media.tpl_delete = false;
            }
        }
        toast.map(EdAction::Toast)
    }

    /// "+" menu of the page bar in the style of the template picker (`paper_picker`): four previews for a new page in
    /// the format and paper color of the current page, "Weitere Vorlagen …" (more templates: choice with format) and
    /// the custom templates (★).
    pub(super) fn add_menu_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(anchor) = self.media.add_menu else {
            return;
        };
        let tablet = cfg!(target_os = "android");
        let current = self.page_ref().clone();
        let pdf = current.extra.contains_key("src");
        let size = [current.w as f32, current.h as f32];
        let paper = if pdf {
            None
        } else {
            kritzel_core::page_template::paper(&current)
        };
        let mut choice = None;
        let mut chooser = false;
        let area = egui::Area::new(egui::Id::unique(("page_add_menu", &self.file.meta.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor.left_bottom() + vec2(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(crate::material::dialog_fill(th, th.surface))
                    .stroke(Stroke::new(1.0, th.line2))
                    .corner_radius(CornerRadius::same(16))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(if th.dark { 110 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::t("Neue Seite"))
                                .font(font(13.0, W::Semi))
                                .color(th.muted),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
                            for template in kritzel_core::page_template::TEMPLATES {
                                let bg = crate::render::Background {
                                    tpl: template,
                                    spacing: 0.0,
                                    size,
                                    paper,
                                };
                                let label = if template == "BLANK" {
                                    "Leer"
                                } else {
                                    kritzel_core::page_template::label(template)
                                };
                                let width = if tablet { 72.0 } else { 54.0 };
                                if crate::paper_picker::sheet(
                                    ui, th, &bg, label, false, width, 11.5,
                                )
                                .on_hover_text(crate::i18n::trs(format!("Neue Seite: {label}")))
                                .clicked()
                                {
                                    choice = Some((true, template.to_owned()));
                                }
                            }
                        });
                        ui.add_space(10.0);
                        let row = |ui: &mut Ui, text: &str, color: Color32, sub: Option<&str>| {
                            let h = if tablet { 48.0 } else { 34.0 };
                            let (rect, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), h),
                                egui::Sense::click(),
                            );
                            if resp.hovered() || resp.is_pointer_button_down_on() {
                                ui.painter()
                                    .rect_filled(rect, CornerRadius::same(8), th.hover());
                            }
                            ui.painter().text(
                                pos2(rect.left() + 10.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                crate::i18n::tx(text),
                                font(14.0, W::Medium),
                                color,
                            );
                            if let Some(sub) = sub {
                                ui.painter().text(
                                    pos2(rect.right() - 10.0, rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    crate::i18n::tx(sub),
                                    font(12.0, W::Regular),
                                    th.muted,
                                );
                            }
                            resp.clicked()
                        };
                        if row(
                            ui,
                            "Weitere Vorlagen …",
                            th.acc,
                            Some("Cornell, Noten, mm …"),
                        ) {
                            chooser = true;
                        }
                        let own = store::list();
                        if !own.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Eigene Vorlagen"))
                                    .font(font(13.0, W::Semi))
                                    .color(th.muted),
                            );
                            ui.add_space(2.0);
                            for info in own {
                                if row(ui, &format!("★ {}", info.name), th.ink, None) {
                                    choice = Some((false, info.id));
                                }
                            }
                        }
                    });
            });
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
        });
        if chooser {
            self.media.add_menu = None;
            self.open_insert_dialog();
        } else if let Some((builtin, key)) = choice {
            self.media.add_menu = None;
            if builtin {
                self.add_page_with_template(&key);
            } else {
                let _ = self.add_page_from_template(&key);
            }
        } else if outside {
            self.media.add_menu = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windowless visual check without a client window: `cargo test -p kritzel-desktop --lib add_menu_snapshots --
    /// --ignored`, images `target/onenote-qa/papier-plus-menue.png` and `papier-seite-einfuegen.png`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn add_menu_snapshots() {
        use crate::qa_render;
        for (name, w, h, dialog) in [
            ("papier-plus-menue", 384.0, 300.0, false),
            ("papier-seite-einfuegen", 576.0, 1000.0, true),
        ] {
            let mut ed = super::super::test_util::editor_pages(2, Tool::Hand);
            ed.file.meta.pages[0].tpl = "DOTS".into();
            ed.media.add_menu = Some(Rect::from_min_size(pos2(16.0, 8.0), vec2(24.0, 24.0)));
            if dialog {
                ed.media.add_menu = None;
                ed.open_insert_dialog();
            }
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            let mut output: Option<egui::FullOutput> = None;
            for frame in 0..3 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    ui.painter()
                        .rect_filled(ui.max_rect(), CornerRadius::ZERO, Theme::LIGHT.bg);
                    ed.add_menu_ui(ui, &Theme::LIGHT);
                    let _ = ed.media_dialogs(ui, &Theme::LIGHT);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        }
    }
}
