//! Page sidebar of the classic view (user request 2026-11-24): everything about pages in one place.
//!
//! - Selecting like in a file manager: click opens a page, Ctrl+click adds or removes it, Shift+click selects a
//!   range; on touch "Auswählen" in the menu switches to tapping to select.
//! - One page menu for the selection (right-click, holding still, or the "⋯" button of the bar): new page
//!   above/below, duplicate, background, paper color, PDF pages, page from template, comment page, as a new
//!   notebook, move, delete.
//! - The table of contents (PDF outline and own bookmarks) as a second tab of the bar, read only when opened.
//!
//! The selection is the overview's (`media.page_sel`, page indices); it is cleared by every page operation
//! (`record_pages`), so it never points at moved pages.

use super::*;

/// A command of the page menu, for the chosen pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageCmd {
    Above,
    Below,
    Duplicate,
    Background,
    Paper(u32),
    Pdf,
    Template,
    CommentPage,
    Extract,
    Select,
    Up,
    Down,
    Bookmark,
    Export,
    Delete,
}

impl Editor {
    /// The pages the menu acts on: the selection, otherwise the current page.
    pub(super) fn chosen_pages(&self) -> Vec<usize> {
        let n = self.file.meta.pages.len();
        let sel: Vec<usize> = self
            .media
            .page_sel
            .iter()
            .copied()
            .filter(|&i| i < n)
            .collect();
        if sel.is_empty() {
            vec![self.page.min(n.saturating_sub(1))]
        } else {
            sel
        }
    }

    /// A click on preview `i` with the keyboard modifiers: `true` if the page should open (a plain click).
    pub(super) fn strip_click(&mut self, i: usize, mods: egui::Modifiers) -> bool {
        let sel = &mut self.media.page_sel;
        if mods.shift {
            let anchor = self.media.sel_anchor.unwrap_or(self.page);
            let (a, b) = (anchor.min(i), anchor.max(i));
            if !mods.command {
                sel.clear();
            }
            sel.extend(a..=b);
            return false;
        }
        if mods.command || self.media.page_select {
            if !sel.remove(&i) {
                sel.insert(i);
            }
            self.media.sel_anchor = Some(i);
            return false;
        }
        sel.clear();
        self.media.sel_anchor = Some(i);
        true
    }

    /// Before the menu of page `i` opens: a page outside the selection becomes the only selected one.
    pub(super) fn menu_on_page(&mut self, i: usize) {
        if !self.media.page_sel.contains(&i) {
            self.media.page_sel.clear();
            self.media.page_sel.insert(i);
            self.media.sel_anchor = Some(i);
        }
    }

    /// The page menu in the menu style of the canvas. Returns the chosen command.
    pub(super) fn page_menu_items(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<PageCmd> {
        let pages = self.chosen_pages();
        let total = self.file.meta.pages.len();
        let one = pages.len() == 1;
        let can_add = self.can_add_paper_pages();
        let mut cmd = None;
        ui.set_width(pointer::menu_width(
            ui,
            [
                ("Ausgewählte Seiten als neues Heft …", ""),
                ("Seite aus Vorlage …", ""),
            ],
        ));
        pointer::menu_caption(
            ui,
            th,
            &if one {
                let shown = self.attach_info_number(pages[0]);
                crate::i18n::trs(format!("Seite {shown}"))
            } else {
                crate::i18n::trs(format!("{} Seiten ausgewählt", pages.len()))
            },
        );
        let mut row = |ui: &mut Ui, icon, label: &str, enabled, c| {
            if pointer::menu_row(ui, icons, th, icon, label, "", enabled).clicked() {
                cmd = Some(c);
            }
        };
        if one {
            row(
                ui,
                "r_addpage",
                "Neue Seite darüber",
                can_add,
                PageCmd::Above,
            );
            row(
                ui,
                "r_addpage",
                "Neue Seite darunter",
                can_add,
                PageCmd::Below,
            );
            row(
                ui,
                "r_addpage",
                "Seite aus Vorlage …",
                can_add,
                PageCmd::Template,
            );
            row(
                ui,
                "mi_AttachFile",
                "PDF-Seiten einfügen …",
                can_add,
                PageCmd::Pdf,
            );
        }
        row(
            ui,
            "a_contentCopy",
            "Duplizieren",
            can_add,
            PageCmd::Duplicate,
        );
        pointer::menu_separator(ui, th);
        row(
            ui,
            "a_gridView",
            "Hintergrund …",
            can_add,
            PageCmd::Background,
        );
        // Paper color as a row of swatches.
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            for (color, name) in kritzel_core::endless::PAPER_COLORS {
                let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                ui.painter()
                    .circle_filled(r.center(), 9.0, argb(color | 0xFF00_0000));
                ui.painter()
                    .circle_stroke(r.center(), 9.0, Stroke::new(1.0, th.line2));
                if resp.hovered() {
                    ui.painter()
                        .circle_stroke(r.center(), 11.0, Stroke::new(1.5, th.acc));
                }
                if resp
                    .on_hover_text(crate::i18n::trs(format!(
                        "Papierfarbe: {}",
                        crate::i18n::tx(name)
                    )))
                    .clicked()
                    && can_add
                {
                    cmd = Some(PageCmd::Paper(color));
                }
            }
        });
        let mut row = |ui: &mut Ui, icon, label: &str, enabled, c| {
            if pointer::menu_row(ui, icons, th, icon, label, "", enabled).clicked() {
                cmd = Some(c);
            }
        };
        if one {
            row(
                ui,
                "a_addComment",
                "Kommentarseite anfügen",
                self.can_add_comment_page_at(pages[0]),
                PageCmd::CommentPage,
            );
            row(ui, "mi_Bookmarks", "Lesezeichen …", true, PageCmd::Bookmark);
        }
        pointer::menu_separator(ui, th);
        if one {
            row(
                ui,
                "a_arrowUpward",
                "Nach oben",
                can_add && pages[0] > 0,
                PageCmd::Up,
            );
            row(
                ui,
                "a_arrowDownward",
                "Nach unten",
                can_add && pages[0] + 1 < total,
                PageCmd::Down,
            );
        }
        if !self.media.page_select {
            row(ui, "mi_Assignment", "Auswählen", true, PageCmd::Select);
        }
        row(
            ui,
            "mi_Assignment",
            if one {
                "Als neues Heft …"
            } else {
                "Ausgewählte Seiten als neues Heft …"
            },
            true,
            PageCmd::Extract,
        );
        row(
            ui,
            "a_pictureAsPdf",
            if one {
                "Als PDF exportieren …"
            } else {
                "Ausgewählte Seiten als PDF …"
            },
            true,
            PageCmd::Export,
        );
        pointer::menu_separator(ui, th);
        row(
            ui,
            "a_delete",
            &if one {
                crate::i18n::t("Löschen …").to_owned()
            } else {
                crate::i18n::trs(format!("{} Seiten löschen …", pages.len()))
            },
            can_add && total > pages.len(),
            PageCmd::Delete,
        );
        cmd
    }

    fn can_add_comment_page_at(&self, i: usize) -> bool {
        let main = self.row_of(i)[0];
        self.can_add_paper_pages() && kritzel_core::page_attach::can_attach(&self.file.meta, main)
    }

    /// Carry out a command of the page menu for the chosen pages.
    pub(super) fn run_page_cmd(&mut self, cmd: PageCmd, ctx: &egui::Context) {
        // The page bar belongs to the left notebook.
        self.split.active = false;
        let pages = self.chosen_pages();
        let first = pages[0];
        let go = |ed: &mut Self, i: usize| {
            if ed.page != i {
                ed.save_or_toast_in_background();
                ed.go_aligned(i, scroll::Align::Top);
            }
        };
        match cmd {
            PageCmd::Above => {
                go(self, first);
                self.insert_page_at(first);
            }
            PageCmd::Below => {
                go(self, first);
                let at = self.after_row();
                self.insert_page_at(at);
            }
            PageCmd::Template => {
                go(self, first);
                self.open_insert_dialog();
            }
            PageCmd::Pdf => {
                go(self, first);
                if let Err(error) = self.pick_pdf(ctx) {
                    self.pending_toast = Some(error);
                }
            }
            PageCmd::Duplicate => {
                for &i in pages.iter().rev() {
                    self.go(i);
                    self.duplicate_page();
                }
            }
            PageCmd::Background => {
                go(self, first);
                self.open_background_dialog();
                if pages.len() > 1 {
                    // Scope "Ausgewählte Seiten" (3); the dialog keeps the selection.
                    if let Some((_, scope)) = &mut self.media.bg_dialog {
                        *scope = 3;
                    }
                    self.media.bg_pages = pages;
                }
            }
            PageCmd::Paper(color) => self.set_pages_paper(&pages, color),
            PageCmd::CommentPage => {
                go(self, first);
                self.add_comment_page(None);
            }
            PageCmd::Bookmark => {
                go(self, first);
                self.open_bookmarks();
            }
            PageCmd::Export => self.export_pages = Some(pages),
            PageCmd::Extract => {
                self.header_dialog = Some(header_dialogs::HeaderDialog::Extract(
                    (0..self.file.meta.pages.len())
                        .map(|i| pages.contains(&i))
                        .collect(),
                ));
            }
            PageCmd::Select => {
                self.media.page_select = true;
                self.media.page_sel = pages.into_iter().collect();
            }
            PageCmd::Up | PageCmd::Down => {
                go(self, first);
                self.move_page(if cmd == PageCmd::Up { -1 } else { 1 });
            }
            PageCmd::Delete => {
                if pages.len() == 1 {
                    go(self, first);
                    self.delete_page_prompt = true;
                } else {
                    self.media.delete_pages = Some(
                        pages
                            .iter()
                            .map(|&i| self.file.meta.pages[i].id.clone())
                            .collect(),
                    );
                }
            }
        }
        if !matches!(
            cmd,
            PageCmd::Select | PageCmd::Background | PageCmd::Extract | PageCmd::Delete
        ) {
            self.media.page_sel.clear();
            self.media.page_select = false;
        }
    }

    /// Paper color of several pages, one undo step.
    fn set_pages_paper(&mut self, pages: &[usize], color: u32) {
        self.record_pages(&[]);
        let mut changed = false;
        for &i in pages {
            match kritzel_core::page_template::set_range_paper(
                &mut self.file.meta,
                i,
                i,
                Some(color),
            ) {
                Ok(n) => changed |= n > 0,
                Err(error) => {
                    self.pending_toast = Some(error);
                }
            }
        }
        if changed {
            self.dirty = true;
            self.finished_page = None;
            self.strip_cache.clear();
            self.invalidate_shapes();
        } else {
            self.page_undo.pop();
        }
    }

    /// Delete several pages (with their comment pages) in one undo step.
    pub(super) fn delete_pages(&mut self, ids: &[String]) -> Result<(), String> {
        if !self.can_add_paper_pages() {
            return Err("Im Endlosheft gibt es keine Seiten zum Löschen.".into());
        }
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        self.finish_open_comment()?;
        let pages = &self.file.meta.pages;
        let mut all: Vec<String> = Vec::new();
        for id in ids {
            if let Some(i) = pages.iter().position(|p| &p.id == id) {
                for j in self.row_of(i).iter().copied() {
                    // A page takes its comment pages along; a comment page alone goes by itself.
                    if j == i || self.attach_info().parents[i].is_none() {
                        let id = pages[j].id.clone();
                        if !all.contains(&id) {
                            all.push(id);
                        }
                    }
                }
            }
        }
        if all.len() >= pages.len() {
            return Err("Die letzte Seite eines Hefts bleibt bestehen.".into());
        }
        let current = self.page_ref().id.clone();
        let refs: Vec<&str> = all.iter().map(String::as_str).collect();
        self.record_pages(&refs);
        for id in &all {
            if let Err(error) = self.file.delete_paper_page(id) {
                self.undo_pages();
                self.page_redo.clear();
                return Err(error);
            }
            self.strip_cache.remove(id);
        }
        self.attach_changed();
        self.study.reload(&self.file);
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        self.sel_bar = None;
        self.dirty = true;
        self.finished_page = None;
        let n = self.file.meta.pages.len();
        self.page = self
            .file
            .meta
            .pages
            .iter()
            .position(|p| p.id == current)
            .unwrap_or(self.page.min(n - 1));
        self.go_aligned(self.page, scroll::Align::Top);
        self.invalidate_shapes();
        Ok(())
    }

    /// Confirmation for deleting several pages.
    pub(super) fn delete_pages_dialog(&mut self, ui: &Ui, th: &Theme) {
        let Some(ids) = self.media.delete_pages.clone() else {
            return;
        };
        let modal = crate::material::card(
            ui.ctx(),
            th,
            egui::Id::unique(("delete_pages", &self.file.meta.id)),
            380.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    &crate::i18n::trs(format!("{} Seiten löschen?", ids.len())),
                    Some(
                        "Die Seiten und ihre Kommentarseiten werden gelöscht. Mit „Rückgängig“ kommen sie zurück.",
                    ),
                );
                crate::material::card_buttons(ui, th, Some("Abbrechen"), "Löschen", true)
            },
        );
        let pressed = modal.inner;
        if pressed == Some(true) {
            self.media.delete_pages = None;
            self.media.page_sel.clear();
            self.media.page_select = false;
            if let Err(error) = self.delete_pages(&ids) {
                self.pending_toast = Some(error);
            }
        } else if pressed == Some(false) || modal.should_close() {
            self.media.delete_pages = None;
        }
    }

    /// Whether the notebook can have a table of contents: PDF pages or own bookmarks (no PDF is read for this).
    pub(super) fn may_have_contents(&self) -> bool {
        self.attach_info().contents
    }

    /// Table of contents in the page bar (tab "Inhalt"): own bookmarks first, then the PDF outline. Read once when the
    /// tab opens.
    pub(super) fn strip_contents(&mut self, ui: &mut Ui, list: Rect, th: &Theme) {
        if self.media.toc.is_none() {
            self.media.toc = Some(self.notebook_outline());
        }
        let marks: Vec<(String, usize)> = self
            .file
            .meta
            .pages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                p.extra
                    .get("mark")
                    .and_then(|v| v.as_str())
                    .map(|m| (m.to_owned(), i))
            })
            .collect();
        let outline = self.media.toc.clone().unwrap_or_default();
        let mut go_to = None;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink2(vec2(6.0, 4.0))));
        crate::wheel_scroll::vertical(
            &mut child,
            "page_panel",
            egui::ScrollArea::vertical()
                .id_salt("strip_contents")
                .auto_shrink([false, false]),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if marks.is_empty() && outline.is_empty() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Kein Inhaltsverzeichnis"))
                            .font(font(11.5, W::Regular))
                            .color(th.muted),
                    );
                }
                let mut entry = |ui: &mut Ui, text: &str, page: usize, level: u8, bold: bool| {
                    let shown = self.attach_info_number(page);
                    let indent = 6.0 + level.min(4) as f32 * 10.0;
                    let width = ui.available_width();
                    // At most three lines, then "…"; the row is as high as its text.
                    let mut job = egui::text::LayoutJob::simple(
                        text.to_owned(),
                        font(12.0, if bold { W::Semi } else { W::Regular }),
                        th.ink,
                        (width - indent - 26.0).max(20.0),
                    );
                    job.wrap.max_rows = 3;
                    job.wrap.overflow_character = Some('…');
                    let galley = ui.painter().layout_job(job);
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(width, galley.size().y + 10.0), Sense::click());
                    if resp.hovered() || page == self.page {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(6), th.hover());
                    }
                    ui.painter().text(
                        pos2(r.right() - 6.0, r.top() + 5.0),
                        Align2::RIGHT_TOP,
                        shown.to_string(),
                        font(11.0, W::Medium),
                        th.muted,
                    );
                    ui.painter()
                        .galley(pos2(r.left() + indent, r.top() + 5.0), galley, th.ink);
                    if resp.on_hover_text(text).clicked() {
                        go_to = Some(page);
                    }
                };
                if !marks.is_empty() {
                    pointer::menu_caption(ui, th, "Lesezeichen");
                    for (text, page) in &marks {
                        entry(ui, text, *page, 0, true);
                    }
                }
                if !outline.is_empty() {
                    pointer::menu_caption(ui, th, "Inhaltsverzeichnis");
                    for (text, page, level) in &outline {
                        entry(ui, text, *page, *level, *level == 0);
                    }
                }
            },
        );
        if let Some(page) = go_to {
            self.save_or_toast_in_background();
            self.go_aligned(page, scroll::Align::Top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;

    #[test]
    fn clicks_select_like_a_file_manager() {
        let mut ed = editor_pages(6, Tool::Pen("BALLPOINT"));
        let plain = egui::Modifiers::NONE;
        assert!(ed.strip_click(1, plain), "a plain click opens");
        assert!(ed.media.page_sel.is_empty());
        assert!(!ed.strip_click(3, egui::Modifiers::COMMAND));
        assert!(!ed.strip_click(4, egui::Modifiers::COMMAND));
        assert_eq!(ed.chosen_pages(), [3, 4]);
        assert!(
            !ed.strip_click(4, egui::Modifiers::COMMAND),
            "Ctrl+click again removes it"
        );
        assert_eq!(ed.chosen_pages(), [3]);
        assert!(!ed.strip_click(5, egui::Modifiers::SHIFT));
        assert_eq!(
            ed.chosen_pages(),
            [4, 5],
            "range from the last clicked page"
        );
        // The menu on a page outside the selection acts on that page only.
        ed.menu_on_page(0);
        assert_eq!(ed.chosen_pages(), [0]);
        // Touch: "Auswählen", then taps toggle.
        ed.run_page_cmd(PageCmd::Select, &egui::Context::default());
        assert!(!ed.strip_click(2, plain));
        assert_eq!(ed.chosen_pages(), [0, 2]);
    }

    #[test]
    fn exporting_selected_pages_hands_them_to_the_export_dialog() {
        let mut ed = editor_pages(6, Tool::Pen("BALLPOINT"));
        ed.media.page_sel = [1, 2, 4].into_iter().collect();
        ed.run_page_cmd(PageCmd::Export, &egui::Context::default());
        assert_eq!(ed.export_pages.as_deref(), Some(&[1, 2, 4][..]));
        assert!(ed.media.page_sel.is_empty(), "the selection is done");
        // A right-click on one page outside the selection exports that page.
        ed.media.page_sel = [0, 1].into_iter().collect();
        ed.menu_on_page(3);
        ed.run_page_cmd(PageCmd::Export, &egui::Context::default());
        assert_eq!(ed.export_pages.as_deref(), Some(&[3][..]));
        let dialog = crate::export_dialog::ExportDialog::new(Default::default(), "Heft", 0, 6)
            .with_pages(&ed.export_pages.take().unwrap());
        assert_eq!(dialog.indices(), [3]);
    }

    #[test]
    fn the_menu_acts_on_all_selected_pages_in_one_undo_step() {
        let mut ed = editor_pages(5, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        ed.media.page_sel = [1, 3].into_iter().collect();
        ed.run_page_cmd(PageCmd::Paper(0xFBF6E9), &ctx);
        let paper =
            |ed: &Editor, i: usize| kritzel_core::page_template::paper(&ed.file.meta.pages[i]);
        assert_eq!(
            (paper(&ed, 1), paper(&ed, 3)),
            (Some(0xFBF6E9), Some(0xFBF6E9))
        );
        assert_eq!(paper(&ed, 2), None);
        assert!(ed.media.page_sel.is_empty(), "the selection is done");
        assert!(ed.undo_pages());
        assert_eq!(paper(&ed, 1), None);
        // Delete two pages with a confirmation.
        let ids: Vec<String> = ed.file.meta.pages.iter().map(|p| p.id.clone()).collect();
        ed.media.page_sel = [0, 4].into_iter().collect();
        ed.run_page_cmd(PageCmd::Delete, &ctx);
        let asked = ed.media.delete_pages.clone().unwrap();
        assert_eq!(asked, [ids[0].clone(), ids[4].clone()]);
        ed.delete_pages(&asked).unwrap();
        let left: Vec<String> = ed.file.meta.pages.iter().map(|p| p.id.clone()).collect();
        assert_eq!(left, ids[1..4]);
        assert!(ed.undo_pages());
        assert_eq!(ed.file.meta.pages.len(), 5);
    }
}
