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
        let shown = self.attach_info_number(current);
        let numbers: Vec<usize> = marks
            .iter()
            .map(|(i, _)| self.attach_info_number(*i))
            .chain(
                draft
                    .outline
                    .iter()
                    .map(|(_, i, _)| self.attach_info_number(*i)),
            )
            .collect();
        let modal = crate::material::card(
            ui.ctx(),
            th,
            egui::Id::unique(("bookmarks", &self.file.meta.id)),
            400.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    "Lesezeichen",
                    Some(&crate::i18n::trs(format!("Diese Seite ({shown})"))),
                );
                // Name and "Setzen" in one row; Enter sets it too.
                ui.horizontal(|ui| {
                    let label = if has_mark { "Umbenennen" } else { "Setzen" };
                    let button_w = 104.0;
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut draft.name)
                            .hint_text(crate::i18n::t("Name (optional)"))
                            .font(font(13.5, W::Regular))
                            .margin(vec2(10.0, 8.0))
                            .desired_width(ui.available_width() - button_w - 8.0),
                    );
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        set = true;
                    }
                    let button = egui::Button::new(
                        egui::RichText::new(crate::i18n::t(label))
                            .font(font(13.5, W::Semi))
                            .color(th.onacc),
                    )
                    .fill(th.acc)
                    .corner_radius(10.0)
                    .min_size(vec2(button_w, 34.0));
                    if ui.add(button).clicked() {
                        set = true;
                    }
                });
                if has_mark {
                    let link = ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::t("Lesezeichen entfernen"))
                                .font(font(12.5, W::Medium))
                                .color(th.err),
                        )
                        .sense(Sense::click()),
                    );
                    if link.clicked() {
                        remove = true;
                    }
                }
                ui.add_space(6.0);
                let mut numbers = numbers.iter().copied();
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        pointer::menu_caption(ui, th, "Meine Lesezeichen");
                        if marks.is_empty() {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Noch keine."))
                                    .font(font(12.5, W::Regular))
                                    .color(th.muted),
                            );
                        }
                        for (i, label) in &marks {
                            let number = numbers.next().unwrap_or(i + 1);
                            if list_row(ui, th, label, number, 0, *i == current) {
                                jump = Some(*i);
                            }
                        }
                        if !draft.outline.is_empty() {
                            ui.add_space(6.0);
                            pointer::menu_caption(ui, th, "Inhaltsverzeichnis der PDF");
                            for (title, page, level) in &draft.outline {
                                let number = numbers.next().unwrap_or(page + 1);
                                let title = if title.trim().is_empty() {
                                    crate::i18n::trs(format!("Seite {number}"))
                                } else {
                                    title.clone()
                                };
                                if list_row(ui, th, &title, number, *level, *page == current) {
                                    jump = Some(*page);
                                }
                            }
                        }
                    });
                ui.add_space(10.0);
                if crate::material::card_buttons(ui, th, None, "Schliessen", false).is_some() {
                    close = true;
                }
            },
        );
        if modal.should_close() {
            close = true;
        }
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

/// Row of the bookmark list: title (up to two lines, indented by level) and the page number on the right, like the
/// contents tab of the sidebar. `true` when clicked.
fn list_row(ui: &mut Ui, th: &Theme, text: &str, number: usize, level: u8, current: bool) -> bool {
    let width = ui.available_width();
    let indent = 10.0 + f32::from(level.min(4)) * 14.0;
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        font(13.0, if level == 0 { W::Medium } else { W::Regular }),
        th.ink,
        (width - indent - 44.0).max(40.0),
    );
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = ui.painter().layout_job(job);
    let height = (galley.size().y + 12.0).max(32.0);
    let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if resp.hovered() || current {
        ui.painter()
            .rect_filled(r, egui::CornerRadius::same(8), th.hover());
    }
    ui.painter().galley(
        pos2(r.left() + indent, r.center().y - galley.size().y / 2.0),
        galley,
        th.ink,
    );
    ui.painter().text(
        pos2(r.right() - 10.0, r.center().y),
        egui::Align2::RIGHT_CENTER,
        number.to_string(),
        font(12.0, W::Medium),
        th.muted,
    );
    resp.on_hover_text(text).clicked()
}
