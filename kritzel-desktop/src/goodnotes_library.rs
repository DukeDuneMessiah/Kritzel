//! Document browser for the workspace view. Storage, selection and previews belong to Library.
use super::*;

/// A landscape folder fills the notebook preview's width, with room for its label below.
pub(super) fn folder_card_height(cell: f32) -> f32 {
    (cell - 2.0 * COVER_INSET).max(1.0) * 0.9 + (CARD_H - THUMB_H)
}

impl Library {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn folder_cover(
        &self,
        ui: &mut Ui,
        r: Rect,
        name: &str,
        count: Option<usize>,
        color: Color32,
        favorite: bool,
        th: &Theme,
        id: &str,
    ) -> egui::Response {
        if !self.goodnotes_view {
            return folder_tile(ui, r, name, count, color, favorite, th, id);
        }
        let hit = ui.interact(r, ui.scope_id().with(("tile", id)), Sense::click());
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
        let cover = Rect::from_min_size(
            r.min + vec2(COVER_INSET, COVER_INSET),
            vec2(
                (r.width() - 2.0 * COVER_INSET).max(1.0),
                r.height() - (CARD_H - THUMB_H),
            ),
        );
        let front = color.lerp_to_gamma(Color32::WHITE, if hit.hovered() { 0.45 } else { 0.30 });
        let back = color.lerp_to_gamma(Color32::BLACK, 0.12);
        p.rect_filled(
            Rect::from_min_size(cover.min, vec2(cover.width() * 0.34, cover.height() * 0.35)),
            7,
            back,
        );
        let mut face = cover;
        face.min.y += cover.height() * 0.09;
        p.rect_filled(face, 8, back);
        face.min.y += 4.0;
        p.rect_filled(face, 8, front);
        if favorite {
            p.text(
                face.right_top() + vec2(-8.0, 6.0),
                Align2::RIGHT_TOP,
                "★",
                font(14.0, W::Semi),
                Color32::WHITE,
            );
        }
        p.text(
            pos2(r.center().x, cover.bottom() + 16.0),
            Align2::CENTER_TOP,
            name,
            font(14.0, W::Medium),
            th.ink,
        );
        if let Some(n) = count {
            p.text(
                pos2(r.center().x, cover.bottom() + 36.0),
                Align2::CENTER_TOP,
                n.to_string(),
                font(10.0, W::Regular),
                th.muted,
            );
        }
        hit.on_hover_text(name)
    }

    /// Both kinds of entries share the same grid. Notebook stacks still open their chooser.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn document_covers(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        folders: &[(String, usize)],
        list: &[Entry],
        left: f32,
        cell: f32,
        cols: usize,
    ) -> Option<Action> {
        let metas: Vec<_> = list.iter().map(|e| &e.meta).collect();
        let groups = kritzel_core::notebook_new::stacks(&metas, self.stack_front);
        let total = groups.len() + folders.len();
        let mut act = None;
        let folder_height = folder_card_height(cell);
        for start in (0..total).step_by(cols) {
            let end = (start + cols).min(total);
            let min_height = if end > groups.len() {
                folder_height
            } else {
                0.0
            };
            let h = (start..end)
                .filter_map(|i| groups.get(i))
                .map(|g| self.card_height(&list[g[0]], cell))
                .fold(min_height, f32::max);
            let (row, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), h + GAP), Sense::hover());
            for i in start..end {
                let origin = pos2(left + (i - start) as f32 * (cell + GAP), row.top());
                if let Some(group) = groups.get(i) {
                    let e = &list[group[0]];
                    let height = self.card_height(e, cell);
                    let rect =
                        Rect::from_min_size(origin + vec2(0.0, h - height), vec2(cell, height));
                    match self.card_with(ui, th, icons, e, rect, false) {
                        Some(Action::Open(_)) if group.len() > 1 => {
                            self.stack_popup =
                                Some(group.iter().map(|&j| list[j].clone()).collect())
                        }
                        Some(next) => act = Some(next),
                        None => {}
                    }
                } else {
                    let (path, count) = &folders[i - groups.len()];
                    let r = Rect::from_min_size(
                        origin + vec2(0.0, h - folder_height),
                        vec2(cell, folder_height),
                    );
                    let hit = self.folder_cover(
                        ui,
                        r,
                        path.rsplit('/').next().unwrap_or(path),
                        Some(*count),
                        self.folder_rgb(path),
                        self.info.fav_folders.contains(path),
                        th,
                        path,
                    );
                    if self.selecting() {
                        selection_mark(ui, r, self.selected_folders.contains(path), th);
                    }
                    if hit.clicked() {
                        if self.selecting() || ui.input(|i| i.modifiers.command) {
                            toggle(&mut self.selected_folders, path.clone());
                        } else {
                            self.folder = path.clone();
                            self.chip = Chip::All;
                        }
                    }
                    if let Some(next) = self.folder_menu(&hit, path, th) {
                        act = Some(next);
                    }
                }
            }
        }
        act
    }

    pub(super) fn documents_ui(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        compact: bool,
    ) -> Option<Action> {
        let full = ui.max_rect();
        let wide = full.width() >= 700.0;
        let side = if wide {
            (full.width() * 0.25).clamp(170.0, 260.0)
        } else {
            0.0
        };
        let mut action = None;
        ui.painter().rect_filled(full, 0, th.bg);
        let area = Rect::from_min_max(full.min + vec2(side, 0.0), full.max);
        let mut main = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 4.0))));
        main.set_clip_rect(main.max_rect());
        if wide {
            let r = Rect::from_min_size(full.min, vec2(side, full.height()));
            ui.painter().rect_filled(r, 0, th.surface2);
            let mut nav = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(12.0)));
            nav.add_space(18.0);
            self.documents_navigation(&mut nav, th, icons);
        }
        main.horizontal_wrapped(|ui| {
            if !wide {
                let menu =
                    crate::widgets::icon_button(ui, th, icons, "r_side", false, "Navigation");
                egui::Popup::menu(&menu)
                    .app_menu()
                    .show(|ui| self.documents_navigation(ui, th, icons));
            }
            if !self.folder.is_empty() || (!self.in_subjects() && self.has_subjects()) {
                if crate::widgets::icon_button(ui, th, icons, "m_back", false, "Zurück").clicked()
                {
                    if self.folder.is_empty() {
                        self.open_subjects();
                    } else {
                        self.folder = self
                            .folder
                            .rsplit_once('/')
                            .map_or(String::new(), |(p, _)| p.to_owned());
                    }
                }
            }
            let title = if self.in_trash {
                crate::i18n::t("Papierkorb").to_string()
            } else if self.in_archive && self.folder.is_empty() {
                crate::i18n::t("Archiv").to_string()
            } else if self.chip == Chip::Quick {
                crate::i18n::t("Schnelle Notizen").to_string()
            } else if self.chip == Chip::Fav {
                crate::i18n::t("Favoriten").to_string()
            } else if self.folder.is_empty() {
                crate::i18n::t("Dokumente").to_string()
            } else {
                self.folder
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            };
            ui.label(
                egui::RichText::new(title)
                    .font(font(23.0, W::Semi))
                    .color(th.ink),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = crate::widgets::icon_button(ui, th, icons, "r_more", false, "Mehr");
                egui::Popup::menu(&more).app_menu().show(|ui| {
                    for (label, icon, next) in [
                        (
                            "Mit dem Sync-Ordner abgleichen",
                            "m_refresh",
                            Action::Refresh,
                        ),
                        (
                            "Ablagen wechseln und verknüpfen",
                            "m_folderOpen",
                            Action::Locations,
                        ),
                        ("Cloud", "a_cloud", Action::OneDrive),
                    ] {
                        if cfg!(target_arch = "wasm32")
                            && matches!(next, Action::Locations | Action::OneDrive)
                        {
                            continue;
                        }
                        if crate::editor::menu_row(ui, icons, th, icon, label, "", true).clicked() {
                            action = Some(next);
                            ui.close();
                        }
                    }
                });
                if crate::widgets::icon_button(ui, th, icons, "m_settings", false, "Einstellungen")
                    .clicked()
                {
                    action = Some(Action::Settings);
                }
                if !self.in_subjects()
                    && crate::widgets::icon_button(
                        ui,
                        th,
                        icons,
                        "m_search",
                        self.search_open,
                        "In allen Heften suchen",
                    )
                    .clicked()
                {
                    self.search_open = !self.search_open;
                    self.query.clear();
                    self.search_focus = self.search_open;
                }
            });
        });
        if self.search_open {
            let width = main.available_width();
            let field = crate::widgets::text_field(
                &mut main,
                th,
                &mut self.query,
                "In allen Heften suchen …",
                width,
            );
            if std::mem::take(&mut self.search_focus) {
                field.request_focus();
            }
        }
        let subjects = self.in_subjects();
        main.horizontal_wrapped(|ui| {
            if !subjects && !self.in_trash {
                let at = ui.cursor().min;
                if let Some(order) = self.sort_button(
                    ui,
                    &ui.painter().clone(),
                    th,
                    icons,
                    at.x,
                    at.x + 132.0,
                    at.y,
                ) {
                    action = Some(Action::Sort(order));
                }
                ui.allocate_space(vec2(132.0, 38.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let at = ui.available_rect_before_wrap().right_top();
                if let Some(view) = self.view_button(
                    ui,
                    &ui.painter().clone(),
                    th,
                    icons,
                    at.x - 36.0,
                    at.y,
                    compact,
                ) {
                    action = Some(view);
                }
                ui.allocate_space(vec2(40.0, 38.0));
                if subjects {
                    if crate::widgets::chip(ui, th, true, "Fach verknüpfen").clicked() {
                        action = Some(Action::Locations);
                    }
                } else if !self.in_trash && self.directory.is_some() {
                    let new = crate::widgets::chip(ui, th, true, "+ Neu");
                    let folder = !self.in_archive && self.folder != QUICK_FOLDER;
                    let menu = NewMenu {
                        endless: self.new_endless,
                        folder: if folder { &self.folder } else { "" },
                        new_folder: folder.then_some("Neuer Ordner"),
                        hints: false,
                        quick: true,
                    };
                    egui::Popup::menu(&new).app_menu().show(|ui| {
                        new_menu::scrolling(ui, NewMenu::WIDTH, |ui| {
                            if let Some(n) = menu.show(ui, th, icons) {
                                action = Some(Action::New(n));
                            }
                        })
                    });
                }
            });
        });
        if self.selecting() {
            let (r, _) =
                main.allocate_exact_size(vec2(main.available_width(), 56.0), Sense::hover());
            if let Some(a) = self.selection_bar(&mut main, r, th, icons) {
                action = Some(a);
            }
        }
        if !subjects && self.directory.is_none() {
            if crate::widgets::chip(&mut main, th, true, "Ordner wählen").clicked() {
                action = Some(Action::PickRoot);
            }
        } else {
            let documents_id = egui::IdSalt::new((
                "documents",
                &self.folder,
                self.in_trash,
                self.chip == Chip::Fav,
            ));
            main.push_id(documents_id, |ui| {
                crate::wheel_scroll::vertical(
                    ui,
                    "workspace_documents",
                    egui::ScrollArea::vertical().auto_shrink([false, false]),
                    |ui| {
                        let a = if subjects {
                            self.subjects_body(ui, th, icons, compact)
                        } else {
                            self.body(ui, th, icons, compact)
                        };
                        if a.is_some() {
                            action = a;
                        }
                    },
                );
            });
        }
        action
    }

    fn documents_navigation(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        for (label, chip, archive, trash) in [
            ("Dokumente", Chip::All, false, false),
            ("Favoriten", Chip::Fav, false, false),
            ("Schnelle Notizen", Chip::Quick, false, false),
            ("Archiv", Chip::All, true, false),
            ("Papierkorb", Chip::All, false, true),
        ] {
            let selected =
                self.in_trash == trash && self.in_archive == archive && self.chip == chip;
            if crate::editor::menu_choice(ui, icons, th, label, selected).clicked() {
                self.navigate_documents(chip, archive, trash);
            }
        }
        for (label, icon) in [("Geteilt", "r_share"), ("Marketplace", "m_folderOpen")] {
            crate::editor::menu_row(ui, icons, th, icon, label, "", false)
                .on_hover_text(crate::i18n::t("Noch nicht verfügbar"));
        }
    }

    fn navigate_documents(&mut self, chip: Chip, archive: bool, trash: bool) {
        self.folder.clear();
        self.query.clear();
        self.search_open = false;
        self.clear_selection();
        self.confirm_purge = false;
        self.in_trash = trash;
        self.in_archive = archive;
        self.chip = chip;
        if chip == Chip::All && !archive && !trash && self.has_subjects() {
            self.open_subjects();
        } else {
            self.close_subjects();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_navigation_clears_stale_filters_and_reaches_archive_and_quick_notes() {
        let mut lib = Library::new();
        for (chip, archive, trash) in [
            (Chip::Quick, false, false),
            (Chip::All, true, false),
            (Chip::All, false, true),
            (Chip::Fav, false, false),
            (Chip::All, false, false),
        ] {
            lib.folder = "Old folder".into();
            lib.query = "old query".into();
            lib.search_open = true;
            lib.selected.insert("old-notebook".into());
            lib.navigate_documents(chip, archive, trash);
            assert!(lib.chip == chip && lib.in_archive == archive && lib.in_trash == trash);
            assert!(lib.folder.is_empty() && lib.query.is_empty() && !lib.search_open);
            assert!(!lib.selecting());
        }
    }

    #[test]
    #[ignore = "explicit GPU snapshot check"]
    fn goodnotes_documents_snapshot() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let th = Theme::DARK;
        th.apply(&ctx);
        let mut lib = Library::new();
        lib.goodnotes_view = true;
        lib.preview_format = true;
        let list: Vec<Entry> = [
            ("portrait", "Portrait notebook", 595.0, 842.0),
            ("landscape", "Landscape notebook", 842.0, 595.0),
        ]
        .into_iter()
        .map(|(id, title, w, h)| Entry {
            path: PathBuf::from(format!("{id}.kritzel")),
            meta: serde_json::from_value(serde_json::json!({
                "id": id, "title": title,
                "pages": [{"id": "page", "w": w, "h": h, "tpl": "LINED"}]
            }))
            .unwrap(),
            copies: vec![],
            placeholder: false,
        })
        .collect();
        let folders = [("Example folder".into(), 2)];
        let mut icons = Icons::default();
        for frame in 0..4 {
            let mut out = ctx.run_ui(crate::qa_render::input(1024.0, 704.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0, th.bg);
                lib.document_covers(ui, &th, &mut icons, &folders, &list, 24.0, 185.0, 3);
            });
            if frame == 3 {
                crate::qa_render::save(&ctx, out, 1024.0, 704.0, "goodnotes-documents");
            } else {
                crate::qa_render::upload(&mut out);
                out.drop_without_applying_deltas();
            }
        }
    }
}
