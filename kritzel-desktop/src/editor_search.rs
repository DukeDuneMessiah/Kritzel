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

    /// Search as a card at the top right in the menu style (user request 2026-11-24, before a plain dialog): field
    /// with icon, hits as rows (page, kind, excerpt). A hit jumps there and the card stays open to step through them;
    /// Esc or ✕ closes it. The pen starts nothing under the card.
    pub(super) fn search_dialog(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons) {
        let Some(mut search) = self.search_window.take() else {
            self.search_card = None;
            return;
        };
        let canvas = self.canvas_rect.unwrap_or(ui.ctx().content_rect());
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
        let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let width = (canvas.width() - 32.0).clamp(220.0, 400.0);
        let at = pos2(canvas.right() - width - 16.0, canvas.top() + 12.0);
        let current = editor.page_ref().id.clone();
        let area = egui::Area::new(egui::Id::unique("notebook_search"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                pointer::menu_frame(ui, th)
                    .inner_margin(egui::Margin::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 4],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(40),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        // Field with the search icon, ✕ on the right.
                        let busy = search.task.is_some();
                        let mut start = false;
                        ui.horizontal(|ui| {
                            let (icon, _) = ui.allocate_exact_size(vec2(24.0, 32.0), Sense::hover());
                            icons.paint(ui.painter(), icon.center(), 20.0, "r_search", th.muted);
                            let field = ui.add_sized(
                                [ui.available_width() - 40.0, 32.0],
                                egui::TextEdit::singleline(&mut search.query)
                                    .hint_text(crate::i18n::t("Im Heft suchen"))
                                    .font(font(15.0, W::Regular))
                                    .align(egui::Align2::LEFT_CENTER),
                            );
                            if std::mem::take(&mut search.focus) {
                                field.request_focus();
                            }
                            if field.changed() {
                                search.report = None;
                            }
                            let enter = field.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter));
                            start = enter && !busy && !search.query.trim().is_empty();
                            let (x, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(x, CornerRadius::same(16), th.hover());
                            }
                            icons.paint(ui.painter(), x.center(), 18.0, "m_close", th.ink);
                            if resp.on_hover_text(crate::i18n::t("Schliessen")).clicked() {
                                close = true;
                            }
                        });
                        if start {
                            search.report = None;
                            search.task = Some(SearchTask::start(
                                ui.ctx(),
                                &editor.file,
                                search.query.clone(),
                            ));
                        }
                        let note = |ui: &mut Ui, text: &str| {
                            ui.label(
                                egui::RichText::new(crate::i18n::tx(text))
                                    .font(font(12.0, W::Regular))
                                    .color(th.muted),
                            );
                        };
                        if busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                note(ui, "Suche läuft …");
                            });
                        }
                        match &search.report {
                            Some(Ok(report)) => {
                                pointer::menu_separator(ui, th);
                                if report.hits.is_empty() {
                                    note(ui, "Keine Treffer.");
                                } else {
                                    let n = report.hits.len();
                                    pointer::menu_caption(
                                        ui,
                                        th,
                                        &if n == 1 {
                                            crate::i18n::t("1 Treffer").to_owned()
                                        } else {
                                            crate::i18n::trs(format!("{n} Treffer"))
                                        },
                                    );
                                }
                                if report.unreadable_pdf_pages > 0 {
                                    note(
                                        ui,
                                        &crate::i18n::trs(format!(
                                            "{} PDF-Seite(n) konnten nicht gelesen werden.",
                                            report.unreadable_pdf_pages
                                        )),
                                    );
                                }
                                egui::ScrollArea::vertical()
                                    .max_height((canvas.height() * 0.6).max(160.0))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        for hit in &report.hits {
                                            let kind = match hit.kind {
                                                TextKind::Note => "Text",
                                                TextKind::Comment => "Kommentar",
                                                TextKind::Pdf => "PDF",
                                            };
                                            let mut job = egui::text::LayoutJob::simple(
                                                hit.excerpt.clone(),
                                                font(13.0, W::Regular),
                                                th.ink,
                                                ui.available_width() - 56.0,
                                            );
                                            job.wrap.max_rows = 2;
                                            job.wrap.overflow_character = Some('…');
                                            let galley = ui.painter().layout_job(job);
                                            let (r, resp) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), galley.size().y + 30.0),
                                                Sense::click(),
                                            );
                                            if resp.hovered() || hit.page_id == current {
                                                ui.painter().rect_filled(r, CornerRadius::same(8), th.hover());
                                            }
                                            // Page number as a badge, the kind above the excerpt.
                                            let badge = Rect::from_min_size(
                                                r.min + vec2(6.0, 8.0),
                                                vec2(36.0, 22.0),
                                            );
                                            ui.painter().rect_filled(badge, CornerRadius::same(11), th.accc);
                                            ui.painter().text(
                                                badge.center(),
                                                Align2::CENTER_CENTER,
                                                hit.page_number.to_string(),
                                                font(12.0, W::Semi),
                                                th.acc,
                                            );
                                            ui.painter().text(
                                                pos2(badge.right() + 10.0, r.top() + 10.0),
                                                Align2::LEFT_TOP,
                                                crate::i18n::tx(kind),
                                                font(11.0, W::Medium),
                                                th.muted,
                                            );
                                            ui.painter().galley(
                                                pos2(badge.right() + 10.0, r.top() + 25.0),
                                                galley,
                                                th.ink,
                                            );
                                            if resp.clicked() {
                                                pick = Some((hit.page_id.clone(), hit.kind));
                                            }
                                        }
                                    });
                            }
                            Some(Err(error)) => note(ui, error),
                            None if !busy => {
                                note(ui, "Durchsucht getippten Text, Kommentare und PDF-Text. Enter startet die Suche.")
                            }
                            None => {}
                        }
                    });
            });
        let card = area.response.rect;
        if let Some((id, kind)) = pick {
            if let Some(index) = editor.file.meta.pages.iter().position(|page| page.id == id) {
                if index != editor.page {
                    editor.go_aligned(index, super::scroll::Align::Top);
                }
                if kind == TextKind::Pdf {
                    editor.show_pdf_matches(ui.ctx(), search.query.clone());
                }
            }
        }
        // No stroke under the card (taken into `float_rects` in the next frame, before the canvas).
        self.search_card = (!close).then_some(card);
        if !close {
            self.search_window = Some(search);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_pages, pen};
    use super::*;
    use crate::pen::{PenFrame, Phase, Sample};

    /// A whole editor frame (bars, dialogs, canvas), like the app.
    fn full(ed: &mut Editor, ctx: &egui::Context, events: Vec<egui::Event>, samples: Vec<Sample>) {
        let mut icons = crate::icons::Icons::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                events,
                ..Default::default()
            },
            |ui| {
                ed.editor_ui(
                    ui,
                    &Theme::LIGHT,
                    &mut icons,
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                );
            },
        );
        out.textures_delta.clear();
    }

    /// A stroke as the app gets it: down, move and up in three frames.
    fn stroke(ed: &mut Editor, ctx: &egui::Context, at: Pos2) {
        for (phase, d) in [(Phase::Down, 0.0), (Phase::Move, 30.0), (Phase::Up, 60.0)] {
            full(ed, ctx, vec![], vec![pen(phase, at + vec2(d, d / 3.0))]);
        }
        full(ed, ctx, vec![], vec![]);
    }

    #[test]
    fn the_search_card_keeps_the_pen_off_and_escape_closes_it() {
        let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        full(&mut ed, &ctx, vec![], vec![]);
        ed.begin_search();
        full(&mut ed, &ctx, vec![], vec![]);
        let rect = ed.canvas_rect.unwrap();
        let at = ed.search_card.expect("the card is shown").center();
        stroke(&mut ed, &ctx, at);
        assert!(ed.elements().is_empty(), "no stroke under the search card");
        assert!(ed.search_window.is_some());
        // Outside the card the pen writes as usual.
        let free = rect.center();
        stroke(&mut ed, &ctx, free);
        assert_eq!(ed.elements().len(), 1);
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        full(&mut ed, &ctx, vec![escape], vec![]);
        assert!(ed.search_window.is_none());
    }
}
