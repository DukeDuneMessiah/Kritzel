//! Bookmarks and table of contents like Android `BookmarkDialog`: custom bookmarks per page (field `mark` on the
//! page) and the table of contents of the PDF sources (core `pdf_nav`).

use super::*;

/// Open dialog: name for the current page and the table of contents (title, notebook page from 0, level).
pub(super) struct BookmarkDialog {
    name: String,
    outline: Vec<(String, usize, u8)>,
}

impl Editor {
    /// Open the dialog: read the tables of contents of all PDF sources of the notebook and map them to notebook pages.
    pub(super) fn open_bookmarks(&mut self) {
        let name = self
            .page_ref()
            .extra
            .get("mark")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        let outline = self.notebook_outline();
        self.media.bookmarks = Some(BookmarkDialog { name, outline });
    }

    /// Table of contents of all PDF sources, mapped to notebook pages: (title, page from 0, level). Reads the PDFs;
    /// only on request (dialog, tab "Inhalt" of the page bar).
    pub(super) fn notebook_outline(&mut self) -> Vec<(String, usize, u8)> {
        let mut outline = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let pages = self.file.meta.pages.clone();
        for page in &pages {
            let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) else {
                continue;
            };
            if seen.iter().any(|s| s == source) {
                continue;
            }
            seen.push(source.to_owned());
            let Some(bytes) = self.pdf_source(page).map(|(_, _, bytes)| bytes) else {
                continue;
            };
            let Ok(entries) = kritzel_core::pdf_nav::outline(bytes) else {
                continue;
            };
            for entry in entries {
                // Notebook page that shows this PDF page.
                let at = pages.iter().position(|p| {
                    p.extra.get("src").and_then(|v| v.as_str()) == Some(source)
                        && p.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize
                            == entry.page
                });
                if let Some(at) = at {
                    outline.push((entry.title, at, entry.level));
                }
            }
        }
        outline
    }

    fn set_bookmark(&mut self, label: Option<String>) {
        let id = self.page_ref().id.clone();
        if let Some(page) = self.file.meta.pages.iter_mut().find(|p| p.id == id) {
            match label {
                Some(label) => {
                    page.extra.insert("mark".into(), label.into());
                }
                None => {
                    page.extra.remove("mark");
                }
            }
            self.dirty = true;
            // The sidebar's contents tab shows bookmarks (`editor_page_panel`).
            self.attach_changed();
        }
    }

    /// The dialog itself; returns nothing but remembers input.
    pub(super) fn bookmark_dialog(&mut self, ui: &Ui, th: &Theme) {
        let Some(mut draft) = self.media.bookmarks.take() else {
            return;
        };
        let current = self.page;
        let has_mark = self.page_ref().extra.contains_key("mark");
        let marks: Vec<(usize, String)> = self
            .file
            .meta
            .pages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let label = p.extra.get("mark")?.as_str()?.trim();
                Some((
                    i,
                    if label.is_empty() {
                        format!("Seite {}", i + 1)
                    } else {
                        label.to_owned()
                    },
                ))
            })
            .collect();
        let mut close = false;
        let mut jump = None;
        let mut set = false;
        let mut remove = false;
        egui::Window::new(crate::i18n::t("Lesezeichen"))
            .id(egui::Id::unique(("bookmarks", &self.file.meta.id)))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                egui::ScrollArea::vertical()
                    .max_height(520.0)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(crate::i18n::trs(format!(
                                "Diese Seite ({})",
                                current + 1
                            )))
                            .strong(),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut draft.name)
                                .hint_text(crate::i18n::t("Name (optional)"))
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal(|ui| {
                            if ui
                                .button(if has_mark {
                                    "Name ändern"
                                } else {
                                    "Lesezeichen setzen"
                                })
                                .clicked()
                            {
                                set = true;
                            }
                            if has_mark && ui.button(crate::i18n::t("Entfernen")).clicked() {
                                remove = true;
                            }
                        });
                        ui.separator();
                        ui.label(egui::RichText::new(crate::i18n::t("Meine Lesezeichen")).strong());
                        if marks.is_empty() {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Noch keine.")).color(th.muted),
                            );
                        }
                        for (i, label) in &marks {
                            if ui
                                .add(
                                    egui::Button::new(crate::i18n::trs(format!(
                                        "Seite {}: {label}",
                                        i + 1
                                    )))
                                    .frame(false),
                                )
                                .clicked()
                            {
                                jump = Some(*i);
                            }
                        }
                        if !draft.outline.is_empty() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Inhaltsverzeichnis der PDF"))
                                    .strong(),
                            );
                            for (title, page, level) in &draft.outline {
                                ui.horizontal(|ui| {
                                    ui.add_space(f32::from(*level) * 16.0);
                                    let text = if title.trim().is_empty() {
                                        format!("Seite {}", page + 1)
                                    } else {
                                        format!("{title}  ·  {}", page + 1)
                                    };
                                    if ui.add(egui::Button::new(text).frame(false)).clicked() {
                                        jump = Some(*page);
                                    }
                                });
                            }
                        }
                    });
                ui.add_space(6.0);
                if ui.button(crate::i18n::t("Schliessen")).clicked() {
                    close = true;
                }
            });
        if set {
            self.set_bookmark(Some(draft.name.trim().to_owned()));
        }
        if remove {
            self.set_bookmark(None);
            draft.name.clear();
        }
        if let Some(page) = jump {
            self.save_or_toast_in_background();
            self.go_aligned(page, scroll::Align::Top);
            close = true;
        }
        if !close {
            self.media.bookmarks = Some(draft);
        }
    }
}
