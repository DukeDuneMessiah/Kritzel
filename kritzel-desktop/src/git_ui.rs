//! Git in the app (desktop): the repository of the current notebook folder for the settings, "Jetzt abgleichen" (sync
//! now), and cloning a repository into a new subject. The work itself is in `git_ablage.rs`.

use super::*;
use std::sync::mpsc;

/// Dialog "Git-Repository klonen".
#[derive(Default)]
pub(super) struct GitClone {
    url: String,
    error: String,
    job: Option<mpsc::Receiver<Result<PathBuf, String>>>,
}

/// Dialog "Frühere Fassungen": the Git history of one notebook or note; a version comes as a copy beside it.
pub(super) struct GitHistory {
    path: PathBuf,
    title: String,
    versions: Option<Result<Vec<kritzel_core::git_store::Version>, String>>,
    loading: Option<mpsc::Receiver<Result<Vec<kritzel_core::git_store::Version>, String>>>,
    restoring: Option<mpsc::Receiver<Result<PathBuf, String>>>,
}

/// Folder that receives clones: beside the Kritzel folder, otherwise in the home folder.
fn clone_parent(root: Option<&Path>) -> Option<PathBuf> {
    root.and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
        })
        .map(|base| base.join("Kritzel-Git"))
}

impl App {
    /// Repository of the current notebook folder (looked up again only when the folder changes; nothing per frame).
    pub(super) fn git_root(&mut self) -> Option<PathBuf> {
        let dir = self.lib.data_dir()?.to_path_buf();
        if self.git_root_for.as_ref().is_none_or(|(d, _)| *d != dir) {
            let root = crate::git_ablage::repo_root(&dir);
            self.git_root_for = Some((dir, root));
        }
        self.git_root_for
            .as_ref()
            .and_then(|(_, root)| root.clone())
    }

    /// Opens "Frühere Fassungen" and reads the history in the background.
    pub(super) fn open_git_history(&mut self, ctx: &egui::Context, path: PathBuf) {
        let title = self.lib.title_of(&path).map_or_else(
            || {
                path.file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
            },
            str::to_string,
        );
        let (tx, rx) = mpsc::channel();
        let (target, repaint) = (path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(crate::git_ablage::history(&target));
            repaint.request_repaint();
        });
        self.git_history = Some(GitHistory {
            path,
            title,
            versions: None,
            loading: Some(rx),
            restoring: None,
        });
    }

    pub(super) fn git_history_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut dialog) = self.git_history.take() else {
            return;
        };
        if let Some(rx) = &dialog.loading
            && let Ok(result) = rx.try_recv()
        {
            dialog.versions = Some(result);
            dialog.loading = None;
        }
        if let Some(rx) = &dialog.restoring
            && let Ok(result) = rx.try_recv()
        {
            dialog.restoring = None;
            match result {
                Ok(copy) => {
                    self.lib.scan();
                    let name = copy
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    self.toast(format!("„{name}“ liegt neben dem Heft"));
                    return;
                }
                Err(error) => dialog.versions = Some(Err(error)),
            }
        }
        let busy = dialog.restoring.is_some();
        let mut chosen = None;
        let mut look = None;
        let mut close = false;
        let modal = material::card(ctx, th, egui::Id::unique("git_history"), 460.0, |ui| {
            material::card_title(
                ui,
                th,
                "Frühere Fassungen",
                Some(&crate::i18n::trs(format!(
                    "„{}“ im Git-Verlauf. Eine Fassung kommt als Kopie neben das Heft; in der Bibliothek kannst du sie behalten oder verwerfen.",
                    dialog.title
                ))),
            );
            ui.add_space(8.0);
            let muted = |ui: &mut egui::Ui, text: &str, color: egui::Color32| {
                ui.label(
                    egui::RichText::new(crate::i18n::tx(text))
                        .font(theme::font(13.0, theme::W::Medium))
                        .color(color),
                );
            };
            match &dialog.versions {
                None => muted(ui, "Verlauf wird gelesen …", th.muted),
                Some(Err(error)) => muted(ui, error, th.err),
                Some(Ok(versions)) if versions.is_empty() => {
                    muted(ui, "Noch keine Fassung in Git gespeichert.", th.muted);
                }
                Some(Ok(versions)) => {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for (i, version) in versions.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(crate::onedrive_host::local_label(
                                                version.time,
                                            ))
                                            .font(theme::font(14.0, theme::W::Semi))
                                            .color(th.ink),
                                        );
                                        ui.label(
                                            egui::RichText::new(&version.subject)
                                                .font(theme::font(12.0, theme::W::Regular))
                                                .color(th.muted),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if crate::widgets::button(
                                                ui,
                                                th,
                                                &mut self.icons,
                                                crate::widgets::Kind::Secondary,
                                                None,
                                                "Als Kopie holen",
                                                !busy,
                                            )
                                            .clicked()
                                            {
                                                chosen = Some(i);
                                            }
                                            if crate::widgets::button(
                                                ui,
                                                th,
                                                &mut self.icons,
                                                crate::widgets::Kind::Primary,
                                                None,
                                                "Ansehen",
                                                !busy,
                                            )
                                            .on_hover_text(crate::i18n::t(
                                                "Im Heft zeigen, was sich in dieser Fassung geändert hat",
                                            ))
                                            .clicked()
                                            {
                                                look = Some(version.rev.clone());
                                            }
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                            }
                        });
                }
            }
            if busy {
                muted(ui, "Fassung wird geholt …", th.muted);
            }
            ui.add_space(6.0);
            close = material::card_buttons(ui, th, None, "Schließen", false).is_some();
        });
        if let (Some(i), Some(Ok(versions))) = (chosen, &dialog.versions) {
            let (tx, rx) = mpsc::channel();
            let (path, version, repaint) = (dialog.path.clone(), versions[i].clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(crate::git_ablage::restore_copy(&path, &version));
                repaint.request_repaint();
            });
            dialog.restoring = Some(rx);
        }
        if let Some(rev) = look {
            let current = self
                .editor
                .as_ref()
                .filter(|ed| ed.path.as_deref() == Some(dialog.path.as_path()))
                .map(|ed| ed.file.clone());
            self.open_versions(
                ctx,
                dialog.path,
                crate::versions_ui::Target::Rev(rev),
                current,
            );
            return;
        }
        if (close || modal.should_close()) && !busy {
            return;
        }
        self.git_history = Some(dialog);
    }

    pub(super) fn open_git_clone(&mut self) {
        self.git_clone = Some(GitClone::default());
    }

    pub(super) fn git_clone_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut dialog) = self.git_clone.take() else {
            return;
        };
        if let Some(rx) = &dialog.job {
            match rx.try_recv() {
                Ok(Ok(folder)) => {
                    let locations = self.cfg.locations.clone();
                    match self.link_location(locations, folder) {
                        Ok(()) => return,
                        Err(error) => dialog.error = error,
                    }
                    dialog.job = None;
                }
                Ok(Err(error)) => {
                    dialog.error = error;
                    dialog.job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => dialog.job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let busy = dialog.job.is_some();
        let mut choice = None;
        let modal = material::card(ctx, th, egui::Id::unique("git_clone"), 440.0, |ui| {
            material::card_title(
                ui,
                th,
                "Git-Repository klonen",
                Some(
                    "Adresse des Repositorys (HTTPS oder SSH). Die Anmeldung kommt von Git selbst, über den Anmeldehelfer oder einen SSH-Schlüssel. Das Repository wird als neues Fach verknüpft; beim Schließen eines Heftes speichert, holt und lädt Kritzel.",
                ),
            );
            ui.add_space(8.0);
            let field = crate::widgets::text_field(
                ui,
                th,
                &mut dialog.url,
                "https://github.com/name/notizen.git",
                400.0,
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !busy {
                choice = Some(true);
            }
            let note = if busy {
                Some((crate::i18n::t("Wird geklont …").to_string(), th.muted))
            } else if dialog.error.is_empty() {
                None
            } else {
                Some((crate::i18n::tx(&dialog.error).to_string(), th.err))
            };
            if let Some((text, color)) = note {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(text)
                        .font(theme::font(12.5, theme::W::Medium))
                        .color(color),
                );
            }
            ui.add_space(6.0);
            if let Some(hit) = material::card_buttons(ui, th, Some("Abbrechen"), "Klonen", false) {
                choice = Some(hit);
            }
        });
        match choice {
            Some(true) if !busy => {
                let url = dialog.url.trim().to_string();
                match clone_parent(self.cfg.root.as_deref()) {
                    Some(parent) if !url.is_empty() => {
                        let (tx, rx) = mpsc::channel();
                        let repaint = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(crate::git_ablage::clone(&url, &parent));
                            repaint.request_repaint();
                        });
                        dialog.error.clear();
                        dialog.job = Some(rx);
                    }
                    Some(_) => dialog.error = "Bitte eine Adresse eingeben.".into(),
                    None => dialog.error = "Kein Ordner für das Repository gefunden.".into(),
                }
            }
            Some(false) => return,
            _ if modal.should_close() && !busy => return,
            _ => {}
        }
        self.git_clone = Some(dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Picture of the clone dialog with an error: `cargo test -p kritzel-desktop --lib git_clone_snapshot --
    /// --ignored`, `target/onenote-qa/git-klonen.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn git_clone_snapshot() {
        use crate::qa_render;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/git-clone")
            .join(format!("{}", std::process::id()));
        std::fs::create_dir_all(root.join("_data")).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.open_git_clone();
        if let Some(dialog) = &mut app.git_clone {
            dialog.url = "git@github.com:name/notizen.git".into();
            dialog.error = "Die Adresse nennt kein Repository.".into();
        }
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut output = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 500.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                app.git_clone_ui(ui.ctx(), &th);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 800.0, 500.0, "git-klonen");
        assert!(app.git_clone.is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Picture of "Frühere Fassungen" with three versions: `cargo test -p kritzel-desktop --lib
    /// git_history_snapshot -- --ignored`, `target/onenote-qa/git-fassungen.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn git_history_snapshot() {
        use crate::qa_render;
        use kritzel_core::git_store::Version;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/git-history")
            .join(format!("{}", std::process::id()));
        std::fs::create_dir_all(root.join("_data")).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        let day = 86_400_000;
        let version = |rev: &str, time: i64, subject: &str| Version {
            rev: rev.into(),
            time,
            subject: subject.into(),
        };
        app.git_history = Some(GitHistory {
            path: root.join("_data/Physik.kritzel"),
            title: "Physik".into(),
            versions: Some(Ok(vec![
                version(
                    "c3",
                    1_765_600_000_000,
                    "Kritzel: Physik.kritzel, Mathe.kritzel",
                ),
                version("b2", 1_765_600_000_000 - day, "Kritzel: zusammengeführt"),
                version("a1", 1_765_600_000_000 - 9 * day, "Kritzel: Physik.kritzel"),
            ])),
            loading: None,
            restoring: None,
        });
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut output = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 560.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                app.git_history_ui(ui.ctx(), &th);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 800.0, 560.0, "git-fassungen");
        assert!(app.git_history.is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clones_land_beside_the_kritzel_folder() {
        let root = Path::new("/data/Kritzel");
        assert_eq!(
            clone_parent(Some(root)),
            Some(PathBuf::from("/data/Kritzel-Git"))
        );
    }
}
