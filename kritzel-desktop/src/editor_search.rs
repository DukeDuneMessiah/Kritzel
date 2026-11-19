//! Search in the active notebook. Hits stay assigned to the page and the chosen half.
use super::*;
use crate::host;
use kritzel_core::search::{BookText, SearchResult, TextKind};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub(super) struct SearchWindow {
    right: bool,
    query: String,
    focus: bool,
    task: Option<SearchTask>,
    report: Option<Result<SearchResult, String>>,
}

struct SearchTask {
    cancelled: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<SearchResult, String>>,
}

impl Drop for SearchTask {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl SearchTask {
    fn start(ctx: &egui::Context, file: &KritzelFile, query: String) -> Self {
        let book = BookText::with_pdf(file);
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        host::spawn_job(move || {
            let report = std::panic::catch_unwind(|| {
                book.search(&query, || worker_cancelled.load(Ordering::Relaxed))
            })
            .map_err(|_| "Der Heftinhalt konnte nicht durchsucht werden.".into());
            let _ = tx.send(report);
            ctx.request_repaint();
        });
        Self { cancelled, rx }
    }
}

impl Editor {
    pub(super) fn begin_search(&mut self) {
        let active = self.active_mut();
        active.finish_text();
        active.clear_pdf_matches();
        self.search_window = Some(SearchWindow {
            right: self.split.active && self.split.editor.is_some(),
            query: String::new(),
            focus: true,
            task: None,
            report: None,
        });
    }

    pub(super) fn search_dialog(&mut self, ui: &Ui) {
        let Some(mut search) = self.search_window.take() else {
            return;
        };
        let editor = if search.right {
            let Some(editor) = self.split.editor.as_deref_mut() else {
                return;
            };
            editor
        } else {
            &mut *self
        };
        if let Some(task) = &search.task {
            let report = match task.rx.try_recv() {
                Ok(report) => Some(report),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Die Suche wurde beendet.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(report) = report {
                search.report = Some(report);
                search.task = None;
            }
        }
        let mut pick = None;
        let mut close = false;
        let modal = crate::material::modal(ui.ctx(), egui::Id::unique("notebook_search"), |ui| {
            let available = ui.ctx().content_rect().size();
            ui.set_width((available.x - 48.0).clamp(160.0, 520.0));
            ui.heading(crate::i18n::t("Im Heft suchen"));
            ui.label(&editor.file.meta.title);
            ui.label(crate::i18n::t(
                "Durchsucht getippten Text, Kommentare und PDF-Text.",
            ));
            let busy = search.task.is_some();
            let response = ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut search.query)
                    .hint_text(crate::i18n::t("Suchbegriff"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut search.focus) {
                response.request_focus();
            }
            if response.changed() {
                search.report = None;
            }
            let enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let ready = !busy && !search.query.trim().is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new(crate::i18n::t("Suchen")))
                    .clicked()
                    || (ready && enter)
                {
                    search.report = None;
                    search.task = Some(SearchTask::start(
                        ui.ctx(),
                        &editor.file,
                        search.query.clone(),
                    ));
                }
                if busy {
                    ui.spinner();
                }
                close = ui.button(crate::i18n::t("Schliessen")).clicked();
            });
            match &search.report {
                Some(Ok(report)) => {
                    if report.unreadable_pdf_pages > 0 {
                        ui.label(crate::i18n::trs(format!(
                            "{} PDF-Seite(n) konnten nicht gelesen werden.",
                            report.unreadable_pdf_pages
                        )));
                    }
                    if report.hits.is_empty() {
                        ui.label(crate::i18n::t("Keine Treffer."));
                    }
                    egui::ScrollArea::vertical()
                        .max_height(available.y * 0.42)
                        .show(ui, |ui| {
                            for hit in &report.hits {
                                let kind = match hit.kind {
                                    TextKind::Note => "Text",
                                    TextKind::Comment => "Kommentar",
                                    TextKind::Pdf => "PDF",
                                };
                                if ui
                                    .button(crate::i18n::trs(format!(
                                        "Seite {} · {kind}\n{}",
                                        hit.page_number, hit.excerpt
                                    )))
                                    .clicked()
                                {
                                    pick = Some((hit.page_id.clone(), hit.kind));
                                }
                            }
                        });
                }
                Some(Err(error)) => {
                    ui.label(crate::i18n::tx(error));
                }
                None => {}
            }
        });
        if let Some((id, kind)) = pick {
            if let Some(index) = editor.file.meta.pages.iter().position(|page| page.id == id) {
                if index != editor.page {
                    editor.go_aligned(index, super::scroll::Align::Top);
                }
                if kind == TextKind::Pdf {
                    editor.show_pdf_matches(ui.ctx(), search.query);
                }
            }
        } else if !close && !modal.should_close() {
            self.search_window = Some(search);
        }
    }
}
