//! Library selection like the legacy Android app (`LibraryScreen`: selection mode via long press, bar at the top with
//! icons, one dialog per action). Tablet only; the desktop keeps the context menu and text bar.
use super::*;
use crate::material;

pub(super) enum RenameTarget {
    Doc(PathBuf),
    Folder(String),
}

pub(super) enum SelDialog {
    Rename {
        target: RenameTarget,
        text: String,
    },
    MoveDocs {
        paths: Vec<PathBuf>,
        target: String,
        new_name: String,
    },
    MoveFolder {
        path: String,
        dest: String,
    },
    Trash {
        ids: Vec<String>,
    },
    /// Append a quick note to a notebook (list of notebooks, one tap appends).
    Append {
        note: PathBuf,
        targets: Vec<(PathBuf, String)>,
    },
    Color {
        paths: Vec<String>,
        color: i64,
        accent: i64,
    },
}

/// Icon button of the bar (48 dp). The center moves to the left.
fn bar_icon(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    x: &mut f32,
    cy: f32,
    icon: &'static str,
    tip: &str,
    tint: Option<Color32>,
) -> bool {
    let rect = Rect::from_center_size(pos2(*x, cy), vec2(48.0, 48.0));
    *x -= 48.0;
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("sel_icon", icon, tip)),
        Sense::click(),
    );
    if resp.is_pointer_button_down_on() {
        ui.painter().circle_filled(rect.center(), 22.0, th.hover());
    }
    icons.paint(
        ui.painter(),
        rect.center(),
        24.0,
        icon,
        tint.unwrap_or(th.muted),
    );
    resp.on_hover_text(crate::i18n::tx(tip)).clicked()
}

/// Text button of the bar (merge, solve tasks, correct).
fn bar_text(ui: &mut Ui, th: &Theme, x: &mut f32, cy: f32, label: &str) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(14.0, W::Medium), th.acc);
    let w = galley.size().x + 24.0;
    let rect = Rect::from_center_size(pos2(*x - w / 2.0 + 24.0, cy), vec2(w, 40.0));
    *x -= w;
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("sel_text", label)),
        Sense::click(),
    );
    if resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(20), th.acc.gamma_multiply(0.12));
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, th.acc);
    resp.clicked()
}

impl Library {
    /// Bar in selection mode like the legacy Android app.
    pub(super) fn selection_bar_touch(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<Action> {
        let known: BTreeSet<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        self.selected.retain(|p| known.contains(p));
        if !self.selecting() {
            return None;
        }
        ui.painter().rect_filled(bar, CornerRadius::ZERO, th.bg);
        let docs = self.selected_entries();
        let paths: Vec<PathBuf> = docs.iter().map(|e| e.path.clone()).collect();
        let ids: Vec<String> = docs.iter().map(|e| e.meta.id.clone()).collect();
        let doc_count = docs.len();
        let first_doc = docs.first().map(|e| (e.path.clone(), e.meta.title.clone()));
        let pdf_doc = docs.len() == 1
            && docs[0]
                .meta
                .pages
                .iter()
                .any(|p| p.extra.contains_key("src"));
        let solved_doc = docs.len() == 1
            && docs[0]
                .meta
                .extra
                .get("task")
                .and_then(|v| v.as_str())
                .is_some_and(|t| !t.is_empty());
        let all_fav = docs
            .iter()
            .all(|e| e.meta.extra.get("fav").and_then(|v| v.as_bool()) == Some(true))
            && self
                .selected_folders
                .iter()
                .all(|f| self.info.fav_folders.contains(f));
        let folders: Vec<String> = self.selected_folders.iter().cloned().collect();
        let only_docs = folders.is_empty();
        let only_folders = docs.is_empty();
        let count = doc_count + folders.len();
        let one = count == 1;
        let all_archived = folders.iter().all(|f| self.restores_from_archive(f));
        let mut act = None;
        let mut close = false;
        let cy = bar.center().y;
        // left: ✕ and count
        let mut left = bar.left() + 32.0;
        let close_r = Rect::from_center_size(pos2(left, cy), vec2(48.0, 48.0));
        left += 40.0;
        if ui
            .interact(close_r, ui.scope_id().with("sel_close"), Sense::click())
            .clicked()
        {
            close = true;
        }
        icons.paint(ui.painter(), close_r.center(), 24.0, "mi_Close", th.muted);
        ui.painter().text(
            pos2(left, cy),
            Align2::LEFT_CENTER,
            crate::i18n::trs(format!("{count} ausgewählt")),
            font(22.0, W::Semi),
            th.ink,
        );
        // right: from the outside in delete, folder/copy, star, text buttons, rename
        let mut x = bar.right() - 32.0;
        if only_docs || (only_folders && one) {
            let trash = th.muted;
            if bar_icon(
                ui,
                icons,
                th,
                &mut x,
                cy,
                "mi_Delete",
                "Löschen",
                Some(trash),
            ) {
                if only_docs {
                    self.sel_dialog = Some(SelDialog::Trash { ids: ids.clone() });
                } else {
                    self.confirm_delete = Some(folders[0].clone());
                }
            }
        }
        if only_docs {
            if bar_icon(
                ui,
                icons,
                th,
                &mut x,
                cy,
                "lib_folder",
                "In Ordner verschieben",
                None,
            ) {
                self.sel_dialog = Some(SelDialog::MoveDocs {
                    paths: paths.clone(),
                    target: self.folder.clone(),
                    new_name: String::new(),
                });
            }
            if bar_icon(
                ui,
                icons,
                th,
                &mut x,
                cy,
                "a_contentCopy",
                "Duplizieren",
                None,
            ) {
                act = Some(Action::Selection(SelectionAction::Duplicate(paths.clone())));
            }
            if one
                && bar_icon(
                    ui,
                    icons,
                    th,
                    &mut x,
                    cy,
                    "mi_Share",
                    "Als Datei speichern (.kritzel)",
                    None,
                )
            {
                act = Some(Action::ExportArchive(paths[0].clone()));
            }
        }
        if only_folders {
            if one
                && bar_icon(
                    ui,
                    icons,
                    th,
                    &mut x,
                    cy,
                    "lib_folder",
                    "Ordner verschieben",
                    None,
                )
            {
                self.sel_dialog = Some(SelDialog::MoveFolder {
                    path: folders[0].clone(),
                    dest: folders[0]
                        .rsplit_once('/')
                        .map_or(String::new(), |(p, _)| p.to_string()),
                });
            }
            let (icon, tip) = if all_archived {
                ("lib_arch", "Aus dem Archiv holen")
            } else {
                ("lib_arch", "Archivieren")
            };
            if bar_icon(ui, icons, th, &mut x, cy, icon, tip, None) {
                act = Some(Action::Selection(SelectionAction::Archive(
                    folders.clone(),
                    !all_archived,
                )));
            }
            if bar_icon(ui, icons, th, &mut x, cy, "mi_Palette", "Farbe", None) {
                let own = self.colors.get(&folders[0]).filter(|e| !e.gone).cloned();
                self.sel_dialog = Some(SelDialog::Color {
                    paths: folders.clone(),
                    color: own.as_ref().map_or(-1, |e| e.color),
                    accent: own.as_ref().map_or(-1, |e| e.accent),
                });
            }
        }
        let star = if all_fav { th.star } else { th.muted };
        if bar_icon(ui, icons, th, &mut x, cy, "lib_star", "Favorit", Some(star)) {
            act = Some(Action::Selection(SelectionAction::Favorite(
                paths.clone(),
                folders.clone(),
                !all_fav,
            )));
        }
        if only_docs && solved_doc && bar_text(ui, th, &mut x, cy, "Korrigieren") {
            if let Some((path, _)) = &first_doc {
                act = Some(Action::Correct(path.clone()));
                close = true;
            }
        }
        if only_docs && pdf_doc && bar_text(ui, th, &mut x, cy, "Aufgaben lösen") {
            if let Some((path, _)) = &first_doc {
                act = Some(Action::Solve(path.clone()));
                close = true;
            }
        }
        if only_docs && doc_count >= 2 && bar_text(ui, th, &mut x, cy, "Zusammenfügen") {
            self.merge_title = Some(String::new());
        }
        if one && bar_icon(ui, icons, th, &mut x, cy, "mi_Edit", "Umbenennen", None) {
            self.sel_dialog = Some(if let Some((path, title)) = first_doc.clone() {
                SelDialog::Rename {
                    target: RenameTarget::Doc(path),
                    text: title,
                }
            } else {
                SelDialog::Rename {
                    text: folders[0]
                        .rsplit('/')
                        .next()
                        .unwrap_or(&folders[0])
                        .to_string(),
                    target: RenameTarget::Folder(folders[0].clone()),
                }
            });
        }
        if close {
            self.clear_selection();
        }
        act
    }

    /// Dialogs for the selection bar actions.
    pub(super) fn sel_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) -> Option<Action> {
        let mut dialog = self.sel_dialog.take()?;
        let palette = self.folder_palette.clone();
        let mut choice = None;
        let mut act = None;
        let folders = self.all_folders();
        let id = egui::Id::unique("library_sel_dialog");
        let modal = match &mut dialog {
            SelDialog::Rename { target, text } => {
                let title = match target {
                    RenameTarget::Doc(_) => "Heft umbenennen",
                    RenameTarget::Folder(_) => "Ordner umbenennen",
                };
                material::dialog(ctx, th, id, 360.0, |ui| {
                    material::title(ui, th, title);
                    material::text_field(ui, th, text, "Name");
                    ui.add_space(24.0);
                    choice = material::buttons(ui, th, &["Abbrechen", "OK"]);
                })
            }
            SelDialog::MoveDocs {
                target, new_name, ..
            } => material::dialog(ctx, th, id, 400.0, |ui| {
                material::title(ui, th, "In Ordner verschieben");
                folder_choice(ui, th, &folders, "", target);
                ui.add_space(8.0);
                material::text_field(ui, th, new_name, "Neuer Unterordner (optional)");
                ui.add_space(24.0);
                choice = material::buttons(ui, th, &["Abbrechen", "Verschieben"]);
            }),
            SelDialog::MoveFolder { path, dest } => {
                let own = path.clone();
                let title = format!(
                    "Ordner „{}“ verschieben nach",
                    path.rsplit('/').next().unwrap_or(path)
                );
                material::dialog(ctx, th, id, 400.0, |ui| {
                    material::title(ui, th, &title);
                    folder_choice(ui, th, &folders, &own, dest);
                    ui.add_space(24.0);
                    choice = material::buttons(ui, th, &["Abbrechen", "Verschieben"]);
                })
            }
            SelDialog::Append { note, targets } => {
                let note = note.clone();
                let mut picked = None;
                let modal = material::dialog(ctx, th, id, 400.0, |ui| {
                    material::title(ui, th, "An Heft anhängen");
                    if targets.is_empty() {
                        ui.label(
                            egui::RichText::new(crate::i18n::t(
                                "Es gibt noch kein Heft, an das sich die Seite anhängen lässt.",
                            ))
                            .font(font(15.0, W::Regular))
                            .color(th.muted),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(
                                crate::i18n::t("Die Notiz kommt als neue Seite ans Ende des gewählten Hefts. Sie liegt danach 30 Tage im Papierkorb."),
                            )
                            .font(font(14.0, W::Regular))
                            .color(th.muted),
                        );
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for (path, title) in targets.iter() {
                                    let (r, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 48.0),
                                        Sense::click(),
                                    );
                                    if resp.is_pointer_button_down_on() {
                                        ui.painter().rect_filled(
                                            r,
                                            CornerRadius::same(8),
                                            th.hover(),
                                        );
                                    }
                                    ui.painter().text(
                                        pos2(r.left() + 8.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        crate::i18n::tx(title),
                                        font(16.0, W::Regular),
                                        th.ink,
                                    );
                                    if resp.clicked() {
                                        picked = Some(path.clone());
                                    }
                                }
                            });
                    }
                    ui.add_space(16.0);
                    choice = material::buttons(ui, th, &["Abbrechen"]);
                });
                if let Some(target) = picked {
                    self.clear_selection();
                    return Some(Action::AppendQuick(note, target));
                }
                modal
            }
            SelDialog::Trash { ids } => {
                let n = ids.len();
                material::dialog(ctx, th, id, 340.0, |ui| {
                    material::title(
                        ui,
                        th,
                        &crate::i18n::plural(
                            n as u64,
                            "{} Heft in den Papierkorb?",
                            "{} Hefte in den Papierkorb?",
                        ),
                    );
                    ui.label(
                        egui::RichText::new(
                            crate::i18n::t("Im Papierkorb bleiben sie 30 Tage lang und lassen sich dort wiederherstellen."),
                        )
                        .font(font(15.0, W::Regular))
                        .color(th.muted),
                    );
                    ui.add_space(24.0);
                    choice = material::buttons(ui, th, &["Abbrechen", "Papierkorb"]);
                })
            }
            SelDialog::Color {
                paths,
                color,
                accent,
            } => {
                let name = if paths.len() == 1 {
                    paths[0].rsplit('/').next().unwrap_or(&paths[0]).to_string()
                } else {
                    format!("{} Ordner", paths.len())
                };
                let base = (*color).max(0) as usize;
                let palette = palette.as_deref();
                material::dialog(ctx, th, id, 400.0, |ui| {
                    material::title(ui, th, "Ordnerfarbe");
                    ui.label(
                        egui::RichText::new(name)
                            .font(font(17.0, W::Semi))
                            .color(th.ink),
                    );
                    ui.add_space(10.0);
                    let hint = if *color >= 0 {
                        folders::base_name(*color as usize, palette)
                    } else {
                        "wie Oberordner / Standardfarbe".to_string()
                    };
                    ui.label(
                        egui::RichText::new(crate::i18n::trs(format!("Grundfarbe: {hint}")))
                            .font(font(14.0, W::Medium))
                            .color(th.muted),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for i in 0..folders::base_count(palette) {
                            let rgb = folders::base_rgb(i, palette);
                            if big_swatch(ui, rgb, *color == i as i64, th) {
                                *color = i as i64;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Stufe"))
                            .font(font(14.0, W::Medium))
                            .color(th.muted),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if material::chip(ui, th, *accent < 0, "Auto") {
                            *accent = -1;
                        }
                        for step in 0..folders::STEP_NAMES.len() {
                            if big_swatch(
                                ui,
                                folders::shade_in(base, step, palette),
                                *accent == step as i64,
                                th,
                            ) {
                                *accent = step as i64;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    if material::chip(ui, th, false, "Wie Oberordner") {
                        *color = -1;
                        *accent = -1;
                    }
                    ui.add_space(24.0);
                    choice = material::buttons(ui, th, &["Abbrechen", "Fertig"]);
                })
            }
        };
        let confirmed = choice == Some(1) && !matches!(dialog, SelDialog::Append { .. });
        if confirmed {
            match dialog {
                SelDialog::Rename { target, text } => {
                    act = Some(match target {
                        RenameTarget::Doc(path) => Action::Rename(path, text),
                        RenameTarget::Folder(path) => Action::FolderRename(path, text),
                    });
                }
                SelDialog::MoveDocs {
                    paths,
                    target,
                    new_name,
                } => {
                    let clean = new_name.trim();
                    let dest = match (clean.is_empty(), target.is_empty()) {
                        (true, _) => target,
                        (false, true) => clean.to_string(),
                        (false, false) => format!("{target}/{clean}"),
                    };
                    act = Some(Action::Selection(SelectionAction::Move(paths, dest)));
                }
                SelDialog::MoveFolder { path, dest } => act = Some(Action::FolderMove(path, dest)),
                SelDialog::Trash { ids } => {
                    act = Some(Action::Selection(SelectionAction::Trash(ids)));
                }
                SelDialog::Append { .. } => {}
                SelDialog::Color {
                    paths,
                    color,
                    accent,
                } => {
                    let mut all = paths.into_iter();
                    act = all
                        .next()
                        .map(|first| Action::FolderColor(first, color, accent));
                    self.queued
                        .extend(all.map(|p| Action::FolderColor(p, color, accent)));
                }
            }
            self.clear_selection();
        } else if choice.is_none() && !modal.should_close() {
            self.sel_dialog = Some(dialog);
        }
        act
    }
}

use kritzel_core::folders;

fn big_swatch(ui: &mut Ui, rgb: u32, selected: bool, th: &Theme) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
    if selected {
        ui.painter()
            .circle_stroke(rect.center(), 18.0, Stroke::new(2.5, th.acc));
    }
    let c = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    ui.painter().circle_filled(rect.center(), 14.0, c);
    resp.clicked()
}

/// Folder list with radio buttons (indented by depth); `exclude` and its subfolders are left out.
fn folder_choice(ui: &mut Ui, th: &Theme, folders: &[String], exclude: &str, target: &mut String) {
    crate::wheel_scroll::vertical(
        ui,
        "library_select",
        egui::ScrollArea::vertical().max_height(280.0),
        |ui| {
            if material::radio_row(ui, th, target.is_empty(), "Oberste Ebene") {
                target.clear();
            }
            for f in folders {
                if !exclude.is_empty() && kritzel_core::library::in_folder_tree(f, exclude) {
                    continue;
                }
                let depth = f.matches('/').count() as f32;
                let leaf = f.rsplit('/').next().unwrap_or(f);
                ui.horizontal(|ui| {
                    ui.add_space(depth * 16.0);
                    ui.vertical(|ui| {
                        if material::radio_row(ui, th, target == f, leaf) {
                            *target = f.clone();
                        }
                    });
                });
            }
        },
    );
}
