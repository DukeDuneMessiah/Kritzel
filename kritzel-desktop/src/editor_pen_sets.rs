//! Pen sets menu at the star (plan "Stifte, die Spass machen" / pens that are fun, part D): choose, rename,
//! duplicate, reorder, delete, create from template, import and export any number of named sets. One menu for the
//! classic view (star of the favorites bar) and the OneNote view (arrow next to the pens). The rules
//! live in the core (`kritzel_core::pen_sets`); the commands are executed in `store_preferences`.
use super::*;
use kritzel_core::pen_sets::{Command, MAX_SETS, TEMPLATES};

pub(super) enum SetDialog {
    Rename(usize, String),
    Delete(usize),
}

impl Editor {
    /// Name, count and colors of a set; the active one comes from the editor's pens (including changes not yet
    /// saved).
    fn set_summary(&self, index: usize) -> (String, usize, Vec<i32>) {
        let mut summary = self
            .set_summaries
            .get(index)
            .cloned()
            .unwrap_or_else(|| (format!("Set {}", index + 1), 0, vec![]));
        if index == self.preset_set {
            summary.1 = self.presets.len();
            summary.2 = self.presets.iter().take(5).map(|p| p.color).collect();
        }
        summary
    }

    /// Content of the menu. Returns an action for the app (import/export via the file dialog).
    pub(super) fn pen_sets_menu(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        let mut act = None;
        let count = self.set_count.max(1);
        // Tablet: 48 dp high rows.
        let row_h = if cfg!(target_os = "android") {
            48.0
        } else {
            40.0
        };
        let width = 292.0;
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(
            egui::RichText::new(crate::i18n::t("Stift-Sets"))
                .color(th.muted)
                .size(11.0),
        );
        egui::ScrollArea::vertical()
            .max_height(row_h * 7.5)
            .show(ui, |ui| {
                for index in 0..count {
                    let (name, pens, colors) = self.set_summary(index);
                    let on = index == self.preset_set;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let (row, hit) =
                            ui.allocate_exact_size(vec2(width - 40.0, row_h), Sense::click());
                        let p = ui.painter();
                        if on {
                            p.rect_filled(row, CornerRadius::same(10), th.accc);
                        } else if hit.hovered() {
                            p.rect_filled(row, CornerRadius::same(10), th.surface2);
                        }
                        let galley = p.layout(
                            crate::i18n::tx(&name),
                            font(14.5, if on { W::Semi } else { W::Medium }),
                            if on { th.acc } else { th.ink },
                            row.width() - 112.0,
                        );
                        let text_y = row.center().y
                            - galley.rows.first().map_or(9.0, |r| r.rect().height() / 2.0);
                        p.with_clip_rect(Rect::from_min_max(
                            row.min,
                            pos2(row.right() - 100.0, row.bottom()),
                        ))
                        .galley(
                            pos2(row.left() + 12.0, text_y),
                            galley,
                            th.ink,
                        );
                        // Up to five color dots and the count.
                        for (k, color) in colors.iter().enumerate() {
                            let c = pos2(row.right() - 92.0 + k as f32 * 13.0, row.center().y);
                            p.circle_filled(c, 5.0, argb(*color as u32));
                            p.circle_stroke(c, 5.0, Stroke::new(1.0, th.line2));
                        }
                        p.text(
                            pos2(row.right() - 8.0, row.center().y),
                            Align2::RIGHT_CENTER,
                            pens.to_string(),
                            font(12.0, W::Medium),
                            th.muted,
                        );
                        if hit.clicked() {
                            self.switch_preset_set(index);
                            ui.close();
                        }
                        ui.menu_button(egui::RichText::new("⋯").size(18.0), |ui| {
                            if ui.button(crate::i18n::t("Umbenennen …")).clicked() {
                                let name = self.set_summary(index).0;
                                self.set_dialog = Some(SetDialog::Rename(index, name));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    count < MAX_SETS,
                                    egui::Button::new(crate::i18n::t("Duplizieren")),
                                )
                                .clicked()
                            {
                                self.pending_set_command = Some(Command::Duplicate(index));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    index > 0,
                                    egui::Button::new(crate::i18n::t("Nach oben")),
                                )
                                .clicked()
                            {
                                self.pending_set_command = Some(Command::Move(index, index - 1));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    index + 1 < count,
                                    egui::Button::new(crate::i18n::t("Nach unten")),
                                )
                                .clicked()
                            {
                                self.pending_set_command = Some(Command::Move(index, index + 1));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    count > 1,
                                    egui::Button::new(
                                        egui::RichText::new(crate::i18n::t("Löschen …"))
                                            .color(th.err),
                                    ),
                                )
                                .clicked()
                            {
                                self.set_dialog = Some(SetDialog::Delete(index));
                                ui.close();
                            }
                        });
                    });
                }
            });
        ui.separator();
        let room = count < MAX_SETS;
        if ui
            .add_enabled(room, egui::Button::new(crate::i18n::t("Neues Set")))
            .clicked()
        {
            self.pending_set_command = Some(Command::New(format!("Set {}", count + 1)));
            ui.close();
        }
        ui.add_enabled_ui(room, |ui| {
            ui.menu_button(crate::i18n::t("Aus Vorlage"), |ui| {
                for (key, label) in TEMPLATES {
                    if ui.button(crate::i18n::tx(label)).clicked() {
                        self.pending_set_command = Some(Command::Template(key.into()));
                        ui.close();
                    }
                }
            });
        });
        ui.separator();
        if ui
            .button(crate::i18n::t("Importieren …"))
            .on_hover_text(crate::i18n::t(
                "Stifte aus einer Datei (.kritzel-pens) an das aktuelle Set anhängen",
            ))
            .clicked()
        {
            act = Some(EdAction::PenLooks(true));
            ui.close();
        }
        if ui
            .button(crate::i18n::t("Exportieren …"))
            .on_hover_text(crate::i18n::t(
                "Das aktuelle Set als Datei (.kritzel-pens) weitergeben",
            ))
            .clicked()
        {
            act = Some(EdAction::PenLooks(false));
            ui.close();
        }
        act
    }

    /// Rename, and confirmation before deleting.
    pub(super) fn pen_set_dialog_ui(&mut self, ui: &Ui) {
        let Some(mut dialog) = self.set_dialog.take() else {
            return;
        };
        let mut done = false;
        let modal = crate::material::modal(ui.ctx(), egui::Id::unique("pen_set_dialog"), |ui| {
            ui.set_width(340.0);
            match &mut dialog {
                SetDialog::Rename(index, name) => {
                    ui.heading(crate::i18n::t("Stift-Set umbenennen"));
                    let field = ui.add(
                        egui::TextEdit::singleline(name)
                            .char_limit(kritzel_core::pen_sets::MAX_NAME)
                            .desired_width(f32::INFINITY),
                    );
                    field.request_focus();
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::t("OK")).clicked() || enter {
                            if !name.trim().is_empty() {
                                self.pending_set_command =
                                    Some(Command::Rename(*index, name.clone()));
                            }
                            done = true;
                        }
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            done = true;
                        }
                    });
                }
                SetDialog::Delete(index) => {
                    let (name, pens, _) = self.set_summary(*index);
                    ui.heading(crate::i18n::t("Stift-Set löschen?"));
                    ui.label(crate::i18n::trs(format!(
                            "„{name}“ mit {pens} {} wird gelöscht. Das lässt sich nicht rückgängig machen.",
                            if pens == 1 { "Stift" } else { "Stiften" }
                        )));
                    ui.horizontal(|ui| {
                        if ui
                            .button(
                                egui::RichText::new(crate::i18n::t("Löschen"))
                                    .color(crate::theme::Theme::DARK.err),
                            )
                            .clicked()
                        {
                            self.pending_set_command = Some(Command::Delete(*index));
                            done = true;
                        }
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            done = true;
                        }
                    });
                }
            }
        });
        if !done && !modal.should_close() {
            self.set_dialog = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kritzel_core::settings::Settings;

    fn editor() -> Editor {
        test_util::editor_pages(1, Tool::Pen("BALLPOINT"))
    }

    /// As in the app after a frame: the editor writes its state into the settings (a command from the menu runs
    /// meanwhile), the next frame reads them back in.
    fn round(ed: &mut Editor, s: &mut Settings) {
        ed.store_preferences(s).unwrap();
        ed.sync_favorites(s);
    }

    #[test]
    fn menu_commands_run_through_the_settings_and_the_editor_follows() {
        let mut s = Settings::default();
        let mut ed = editor();
        ed.sync_favorites(&s);
        round(&mut ed, &mut s);
        assert_eq!((ed.set_count, ed.preset_set, ed.presets.len()), (3, 0, 13));
        // A new set from a template becomes active and provides its pens, including the new pen types.
        ed.pending_set_command = Some(Command::Template("draw".into()));
        round(&mut ed, &mut s);
        assert_eq!((ed.set_count, ed.preset_set), (4, 3));
        assert_eq!(ed.set_summary(3).0, "Zeichnen");
        assert!(ed.presets.iter().any(|p| p.kind == "BRUSH"));
        // Change a favorite in the new set: ends up in `penSets`, the old keys stay.
        ed.edit_presets(kritzel_core::pen_presets::Command::Remove(0));
        let pens = ed.presets.len();
        assert_eq!(
            ed.set_summary(3).1,
            pens,
            "Menü zeigt den ungespeicherten Stand"
        );
        round(&mut ed, &mut s);
        assert_eq!(s.favorite_set(3).unwrap().len(), pens);
        assert!(s.presets_json.is_empty());
        // Switching across all sets (no longer only three).
        ed.switch_preset_set(ed.preset_set + 1);
        round(&mut ed, &mut s);
        assert_eq!((ed.preset_set, ed.presets.len()), (0, 13));
        ed.switch_preset_set(3);
        round(&mut ed, &mut s);
        assert_eq!(ed.preset_set, 3);
        // Deleting the active set: afterwards the editor is on a valid set with its pens.
        ed.pending_set_command = Some(Command::Delete(3));
        round(&mut ed, &mut s);
        assert_eq!((ed.set_count, ed.preset_set), (3, 2));
        assert_eq!(ed.presets, s.favorite_set(2).unwrap());
        // Errors (deleting the last set) come as a message, nothing changes.
        for _ in 0..2 {
            ed.pending_set_command = Some(Command::Delete(0));
            round(&mut ed, &mut s);
        }
        assert_eq!(ed.set_count, 1);
        ed.pending_set_command = Some(Command::Delete(0));
        ed.pending_toast = None;
        round(&mut ed, &mut s);
        assert_eq!(ed.set_count, 1);
        assert!(ed.pending_toast.is_some());
    }

    #[test]
    fn an_unsaved_favorite_change_is_stored_before_a_set_command_runs() {
        let mut s = Settings::default();
        let mut ed = editor();
        ed.sync_favorites(&s);
        round(&mut ed, &mut s);
        // Remove a pen and duplicate the set in the same frame: the copy has the new state.
        ed.edit_presets(kritzel_core::pen_presets::Command::Remove(0));
        ed.pending_set_command = Some(Command::Duplicate(0));
        round(&mut ed, &mut s);
        assert_eq!(ed.preset_set, 1);
        assert_eq!(s.favorite_set(0).unwrap().len(), 12);
        assert_eq!(s.favorite_set(1).unwrap().len(), 12);
        assert_eq!(ed.presets.len(), 12);
    }
}

#[cfg(test)]
mod example {
    use super::*;
    use kritzel_core::model::{Element, Stroke};

    /// Page with a wavy line (light/fast/firm) and loops in brush, calligraphy nib and colored pencil.
    fn elements() -> Vec<Element> {
        let label = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!({
                "t": "x", "id": id, "text": text, "x": x, "y": y, "size": size, "c": -14935012
            }))
            .unwrap()
        };
        let stroke = |id: String, pen: &str, c: u32, w: f64, p: Vec<f64>| {
            Element::Stroke(Stroke {
                id,
                pen: pen.into(),
                c: i64::from(c as i32),
                w,
                p,
                d: None,
                extra: Default::default(),
            })
        };
        let mut elements = vec![
            label(
                "t",
                "Weitere Stifte: Pinsel, Kalligrafiefeder, Buntstift",
                40.0,
                40.0,
                14.0,
            ),
            label(
                "h",
                "Kopfzeile: der Stift-Knopf (nochmal tippen zeigt alle Stifte). Sets: Stern › Aus Vorlage › Zeichnen.",
                40.0,
                62.0,
                10.0,
            ),
        ];
        for (row, (pen, name, color, w)) in [
            (
                "BRUSH",
                "Pinsel: dünner Ansatz, Breite nach Druck, Auslauf beim Abheben",
                0xff1a_1a1au32,
                4.0,
            ),
            (
                "CALLIGRAPHY",
                "Kalligrafiefeder: breit quer zur Federkante (40°), schlank entlang",
                0xff15_65c0,
                3.0,
            ),
            (
                "CRAYON",
                "Buntstift: breit, körnig, nie ganz deckend",
                0xffd3_2f2f,
                4.0,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y0 = 150.0 + row as f64 * 220.0;
            elements.push(label(&format!("n{row}"), name, 40.0, y0 - 50.0, 11.0));
            let mut p = Vec::new();
            let mut x = 40.0;
            for i in 0..260 {
                let t = f64::from(i) / 259.0;
                x += if (0.35..0.65).contains(&t) { 4.5 } else { 0.9 };
                let pressure = if t < 0.35 {
                    0.25
                } else if t < 0.65 {
                    0.5
                } else {
                    0.9
                };
                p.extend([x, y0 + (f64::from(i) * 0.09).sin() * 28.0, pressure]);
            }
            elements.push(stroke(format!("w{row}"), pen, color, w, p));
            let mut p = Vec::new();
            for i in 0..200 {
                let t = f64::from(i) * 0.16;
                p.extend([
                    60.0 + t * 12.0 + t.cos() * 12.0,
                    y0 + 80.0 + t.sin() * 16.0,
                    0.5 + 0.4 * (t * 0.5).sin(),
                ]);
            }
            elements.push(stroke(format!("l{row}"), pen, color, w, p));
        }
        elements
    }

    fn notebook() -> KritzelFile {
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispielweiterestifte", "title": "Beispiel Weitere Stifte", "created": 1, "modified": 1,
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.get_mut("p1").unwrap().elements = elements();
        file
    }

    /// Example notebook `claude/beispiele/weitere-stifte/Beispiel Weitere Stifte.kritzel`.
    /// Generate: `cargo test -p kritzel-desktop --lib example_notebook_more_pens -- --ignored`.
    #[test]
    #[ignore = "schreibt das Beispielheft ins Repository"]
    fn example_notebook_more_pens() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/weitere-stifte");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&notebook(), &dir.join("Beispiel Weitere Stifte.kritzel"))
            .unwrap();
    }

    /// Visual check: the three pens in the notebook, the sets menu at the star and the menu of all pens at the pen button.
    /// `cargo test -p kritzel-desktop --lib more_pens_snapshot -- --ignored --test-threads=1`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn more_pens_snapshot() {
        use crate::qa_render;
        for (name, sets, extra) in [
            ("stifte-sets-menue", true, false),
            ("stifte-auswahl", false, true),
        ] {
            let mut settings = kritzel_core::settings::Settings::default();
            settings
                .pen_set_command(Command::Template("draw".into()))
                .unwrap();
            settings
                .pen_set_command(Command::Template("pastel".into()))
                .unwrap();
            settings.preset_set = 3;
            let mut ed = Editor::new(notebook(), None);
            ed.restore_preferences(&settings);
            ed.select_tool(Tool::Pen("CALLIGRAPHY"));
            ed.show_pages = false;
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut icons = Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                if i == 3 {
                    ed.sets_menu = sets;
                    ed.extra_pen_menu = extra;
                }
                output = Some(ctx.run_ui(qa_render::input(1088.0, 704.0, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::DARK,
                        &mut icons,
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1088.0, 704.0, name);
        }
    }
}
