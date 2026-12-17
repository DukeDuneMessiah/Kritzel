//! First-run guide built from the same settings and controls as the preferences.
use super::*;
use crate::settings_preview::{Mock, tiles_wide};
use kritzel_core::{endless::CanvasMode, settings::Settings, setup::Profile};

pub(super) struct Setup {
    profile: Profile,
    draft: Settings,
    customize: bool,
    error: Option<String>,
}

impl Setup {
    pub(super) fn new(settings: &Settings) -> Self {
        let profile = if settings.one_note_layout {
            Profile::OneNote
        } else {
            Profile::TopToolRow
        };
        let mut draft = settings.clone();
        profile.apply(&mut draft);
        Self {
            profile,
            draft,
            customize: false,
            error: None,
        }
    }

    fn ui(&mut self, ctx: &egui::Context, th: &Theme) -> Option<bool> {
        let width = (ctx.content_rect().width() - 64.0).clamp(220.0, 680.0);
        let mut action = None;
        material::card(ctx, th, egui::Id::unique("quick_setup"), width, |ui| {
            material::card_title(
                ui,
                th,
                if self.customize {
                    "Dein Arbeitsplatz"
                } else {
                    "Willkommen bei Kritzel"
                },
                None,
            );
            crate::wheel_scroll::vertical(
                ui,
                "quick_setup_options",
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 200.0).max(100.0)),
                |ui| {
                    if self.customize {
                        self.customization(ui, th);
                    } else {
                        ui.label(i18n::t("Wähle einen vertrauten Einstieg. Alle Optionen kannst du später einzeln ändern."));
                        ui.add_space(12.0);
                        if tiles_wide(
                            ui,
                            th,
                            &mut self.profile,
                            &[
                                (
                                    Profile::OneNote,
                                    "Ribbon mit Abschnitten",
                                    Mock::NotebookNavigation,
                                ),
                                (Profile::TopToolRow, "Werkzeugzeile oben", Mock::RowClassic),
                            ],
                            140.0,
                        ) {
                            self.profile.apply(&mut self.draft);
                        }
                        ui.add_space(12.0);
                        ui.label(i18n::t(match self.profile {
                            Profile::OneNote => "Ribbon mit Zeichnen, Einfügen, Seite und Lernen. Abschnitte und Seiten links, neue Notizflächen wachsen nach rechts und unten.",
                            Profile::TopToolRow => "Werkzeugleiste mit Stift, Textmarker, Radierer, Dicken und Farben. Papierseiten mit Seitenübersicht und Auswahlleiste am Objekt.",
                        }));
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(th.err, i18n::trs(error.clone()));
                    }
                },
            );
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if self.customize {
                    if widgets::chip(ui, th, false, "Zurück").clicked() {
                        self.customize = false;
                    }
                    if widgets::chip(ui, th, true, "Einrichtung abschließen").clicked() {
                        action = Some(true);
                    }
                } else if widgets::chip(ui, th, true, "Weiter").clicked() {
                    self.customize = true;
                }
                if widgets::chip(ui, th, false, "Abbrechen").clicked() {
                    action = Some(false);
                }
            });
        });
        action
    }

    fn customization(&mut self, ui: &mut egui::Ui, th: &Theme) {
        ui.label(i18n::t(
            "Passe den Vorschlag an. Die vollständigen Einstellungen bleiben jederzeit verfügbar.",
        ));
        ui.add_space(10.0);
        settings_ui::section(ui, "Neue Notizbücher", th, |c| {
            c.switch(
                &mut self.draft.new_notes_endless,
                "Neue Hefte als Endlosheft anlegen",
                None,
            );
            if self.draft.new_notes_endless {
                c.row("Notizfläche", None, |ui| {
                    tiles_wide(
                        ui,
                        th,
                        &mut self.draft.endless_canvas_mode,
                        &[
                            (CanvasMode::OneNote, "Oben links fest", Mock::Bounded),
                            (CanvasMode::Free, "Frei in alle Richtungen", Mock::Free),
                        ],
                        80.0,
                    );
                });
            } else {
                c.row("Seitenansicht", None, |ui| {
                    tiles_wide(
                        ui,
                        th,
                        &mut self.draft.page_view,
                        &[
                            ("flip".to_owned(), "Blättern", Mock::Flip),
                            ("scroll".to_owned(), "Scrollen", Mock::Scroll),
                        ],
                        80.0,
                    );
                });
            }
        });
        settings_ui::section(ui, "Navigation und Werkzeuge", th, |c| {
            if self.draft.one_note_layout {
                c.switch(
                    &mut self.draft.show_notebook_navigation,
                    "Abschnitte und Seiten anzeigen",
                    None,
                );
            } else {
                c.switch(
                    &mut self.draft.tool_row_modern,
                    "Große Werkzeugkacheln",
                    None,
                );
                c.switch(
                    &mut self.draft.show_page_bar,
                    "Seitenübersicht anzeigen",
                    None,
                );
            }
            c.switch(
                &mut self.draft.show_favorites,
                "Gespeicherte Stifte anzeigen",
                None,
            );
            c.switch(&mut self.draft.stylus_only, "Nur mit dem Stift zeichnen", Some("Finger verschieben die Seite. Ausgeschaltet zeichnest du auch mit Maus oder Finger."));
        });
        ui.label(i18n::t("Stift, Textmarker, Radierer, Lasso, Text, Formen und PDF-Werkzeuge stehen in beiden Ansichten bereit."));
    }
}

impl App {
    pub(super) fn setup_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut setup) = self.setup.take() else {
            return;
        };
        match setup.ui(ctx, th) {
            Some(true) => {
                let before = std::mem::replace(&mut self.cfg.settings, setup.draft.clone());
                let completed = self.cfg.setup_completed;
                self.cfg.setup_completed = true;
                if let Err(error) = self.cfg.save() {
                    self.cfg.settings = before;
                    self.cfg.setup_completed = completed;
                    setup.error = Some(error);
                    self.setup = Some(setup);
                    return;
                }
                self.apply_prediction();
                if let Some(editor) = &mut self.editor {
                    editor.apply_settings_options(&before, &self.cfg.settings);
                }
                ctx.request_repaint();
            }
            Some(false) => {
                // First-run cancellation is remembered only after a successful save.
                let completed = self.cfg.setup_completed;
                self.cfg.setup_completed = true;
                if let Err(error) = self.cfg.save() {
                    self.cfg.setup_completed = completed;
                    setup.error = Some(error);
                    self.setup = Some(setup);
                }
            }
            None => self.setup = Some(setup),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "explicit GPU snapshot check"]
    fn guide_snapshots() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        for (name, width, height, customize) in [
            ("setup-profiles", 1024.0, 768.0, false),
            ("setup-options-small", 512.0, 500.0, true),
        ] {
            let mut setup = Setup::new(&Settings::default());
            setup.customize = customize;
            for frame in 0..3 {
                let mut output = ctx.run_ui(crate::qa_render::input(width, height, frame), |_| {
                    Theme::LIGHT.apply(&ctx);
                    setup.ui(&ctx, &Theme::LIGHT);
                });
                if frame == 2 {
                    crate::qa_render::save(&ctx, output, width, height, name);
                } else {
                    crate::qa_render::upload(&mut output);
                    output.drop_without_applying_deltas();
                }
            }
        }
    }

    #[test]
    fn first_run_state_survives_saving_and_preserves_existing_installations() {
        let mut fresh = Config::from_json(serde_json::Value::Null);
        assert!(!fresh.setup_completed);
        assert!(!Config::from_json(fresh.json()).setup_completed);
        fresh.setup_completed = true;
        assert!(Config::from_json(fresh.json()).setup_completed);
        let old = Config::from_json(serde_json::json!({
            "root": "example",
            "settings": {"oneNoteLayout": false, "smoothing": 2},
            "futureConfig": 42
        }));
        assert!(old.setup_completed);
        assert!(!old.settings.one_note_layout);
        assert_eq!(old.json()["futureConfig"], 42);
    }

    #[test]
    fn setup_draft_does_not_modify_preferences_before_confirmation() {
        let settings = Settings::default();
        let original = settings.clone();
        let mut setup = Setup::new(&settings);
        setup.profile = Profile::TopToolRow;
        setup.profile.apply(&mut setup.draft);
        assert_eq!(settings, original);
        assert!(setup.draft.goodnotes_style);
        assert!(!setup.draft.one_note_layout);
    }

    #[test]
    fn guide_renders_both_steps_in_desktop_and_tablet_windows() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        for size in [vec2(1200.0, 800.0), vec2(834.0, 1194.0), vec2(500.0, 500.0)] {
            for customize in [false, true] {
                let mut setup = Setup::new(&Settings::default());
                setup.customize = customize;
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                        ..Default::default()
                    },
                    |_| {
                        assert_eq!(setup.ui(&ctx, &Theme::LIGHT), None);
                    },
                );
                assert!(!output.shapes.is_empty());
                output.drop_without_applying_deltas();
            }
        }
    }
}
