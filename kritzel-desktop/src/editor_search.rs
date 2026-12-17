//! Search in the active notebook, like the find box of an editor (user wish 2026-12-01): the hits on the current page
//! are marked without jumping, the buttons (and Enter, Shift+Enter, F3) step to the first, previous, next or last hit,
//! and the list below holds all hits. Hits stay assigned to the page and the chosen half.
use super::*;
use crate::host;
use kritzel_core::geom::Bounds;
use kritzel_core::search::{BookText, SearchResult, TextKind};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

/// Height of one row of the hit list; the list shows about six rows and scrolls. Tablet: 48 dp touch targets.
const HIT_ROW: f32 = if cfg!(target_os = "android") {
    48.0
} else {
    40.0
};
/// Size of the find buttons (tablet: 44 dp, there are no keyboard shortcuts there).
const FIND_BUTTON: f32 = if cfg!(target_os = "android") {
    44.0
} else {
    30.0
};

pub(super) struct SearchWindow {
    right: bool,
    query: String,
    focus: bool,
    task: Option<SearchTask>,
    report: Option<Result<SearchResult, String>>,
    /// Hit stepped to (index into the report), `None` while none is chosen.
    current: Option<usize>,
    /// A new report still has to be placed on the current page.
    placed: bool,
    /// Bring this page point into view once the page is shown (page index, x, y).
    reveal: Option<(usize, f64, f64)>,
    /// Waiting for exact word match bounds inside an inserted PDF image or clip to refine pan-to-hit:
    /// (page index, element id, occurrence index within that element).
    reveal_pdf_element: Option<(usize, String, usize)>,
    /// The list scrolls to the chosen row once.
    scroll_list: bool,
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
    fn start(
        ctx: &egui::Context,
        file: &KritzelFile,
        sidecar_dir: Option<std::path::PathBuf>,
        query: String,
    ) -> Self {
        // Check if any referenced PDF source lives only in the `<notebook>.src/` sidecar folder.
        let missing: Vec<String> = sidecar_dir
            .as_ref()
            .map(|_| {
                kritzel_core::search::pdf_source_names(file)
                    .into_iter()
                    .filter(|s| file.entry(&format!("sources/{s}.pdf")).is_none())
                    .collect()
            })
            .unwrap_or_default();
        let file_for_sidecar = (!missing.is_empty()).then(|| file.clone());
        let book = missing.is_empty().then(|| BookText::with_pdf(file));
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        host::spawn_job(move || {
            let report = std::panic::catch_unwind(|| {
                let book = match book {
                    Some(book) => book,
                    None => {
                        let mut file =
                            file_for_sidecar.expect("file present when sidecars missing");
                        if let Some(dir) = sidecar_dir {
                            for source in missing {
                                if let Ok(bytes) = std::fs::read(dir.join(format!("{source}.pdf")))
                                {
                                    file.set_entry(&format!("sources/{source}.pdf"), bytes);
                                }
                            }
                        }
                        BookText::with_pdf(&file)
                    }
                };
                book.search(&query, || worker_cancelled.load(Ordering::Relaxed))
            })
            .map_err(|_| "Der Heftinhalt konnte nicht durchsucht werden.".into());
            let _ = tx.send(report);
            ctx.request_repaint();
        });
        Self { cancelled, rx }
    }
}

/// Where the find buttons step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    First,
    Prev,
    Next,
    Last,
}

/// The hit a step leads to. Without a chosen hit, "next" starts at the current page (`page`, index) and "previous"
/// before it; both wrap around at the ends.
pub(super) fn step(
    pages: &[usize],
    current: Option<usize>,
    page: usize,
    step: Step,
) -> Option<usize> {
    let n = pages.len();
    if n == 0 {
        return None;
    }
    Some(match (step, current) {
        (Step::First, _) => 0,
        (Step::Last, _) => n - 1,
        (Step::Next, Some(i)) => (i + 1) % n,
        (Step::Prev, Some(i)) => (i + n - 1) % n,
        (Step::Next, None) => pages.iter().position(|p| *p >= page).unwrap_or(0),
        (Step::Prev, None) => pages.iter().rposition(|p| *p <= page).unwrap_or(n - 1),
    })
}

impl Editor {
    pub(super) fn begin_search(&mut self) {
        let active = self.active_mut();
        active.finish_text();
        active.clear_pdf_matches();
        active.search_marks.clear();
        self.search_window = Some(SearchWindow {
            right: self.split.active && self.split.editor.is_some(),
            query: String::new(),
            focus: true,
            task: None,
            report: None,
            current: None,
            placed: true,
            reveal: None,
            reveal_pdf_element: None,
            scroll_list: false,
        });
    }

    /// Marks of the text boxes and comments with a hit (page coordinates), worked out once per report or step, so the
    /// frame only paints them. Inserted PDF pages and clips are highlighted word-by-word via `paint_pdf_element_matches`.
    fn mark_hits(&mut self, report: &SearchResult, current: Option<usize>) {
        let mut marks = Vec::new();
        for (index, hit) in report.hits.iter().enumerate() {
            if hit.kind == TextKind::Pdf {
                continue;
            }
            let Some(id) = &hit.element else {
                continue;
            };
            let Some(element) = self.file.pages.get(&hit.page_id).and_then(|page| {
                page.elements
                    .iter()
                    .find(|e| e.id().is_some_and(|e| e == id.as_str()))
            }) else {
                continue;
            };
            let bounds = match element {
                Element::Comment(c) => Some(Bounds {
                    l: c.x - 14.0,
                    t: c.y - 14.0,
                    r: c.x + 14.0,
                    b: c.y + 14.0,
                }),
                other => kritzel_core::geom::element_bounds(other),
            };
            if let Some(bounds) = bounds {
                marks.push((hit.page_id.clone(), bounds, Some(index) == current));
            }
        }
        self.search_marks = marks;
    }

    /// Steps to hit `index`: its page, its marks (PDF text too) and its place in view.
    fn go_to_hit(&mut self, ctx: &egui::Context, search: &mut SearchWindow, index: usize) {
        let Some(Ok(report)) = &search.report else {
            return;
        };
        let Some(hit) = report.hits.get(index) else {
            return;
        };
        let Some(page) = self
            .file
            .meta
            .pages
            .iter()
            .position(|p| p.id == hit.page_id)
        else {
            return;
        };
        let (kind, element, page_id) = (hit.kind, hit.element.clone(), hit.page_id.clone());
        let pdf_nth = if kind == TextKind::Pdf {
            report.hits[..index]
                .iter()
                .filter(|h| h.kind == TextKind::Pdf && h.page_id == page_id && h.element == element)
                .count()
        } else {
            0
        };
        if page != self.page {
            self.go_aligned(page, super::scroll::Align::Top);
        }
        if kind == TextKind::Pdf {
            self.show_pdf_matches(ctx, search.query.clone(), element.clone(), pdf_nth);
        } else {
            self.clear_pdf_matches();
        }
        search.current = Some(index);
        search.scroll_list = true;
        let marks_report = search.report.take();
        if let Some(Ok(report)) = &marks_report {
            self.mark_hits(report, search.current);
        }
        search.report = marks_report;
        search.reveal_pdf_element = None;
        search.reveal = if kind == TextKind::Pdf {
            element.and_then(|id| {
                if id.is_empty() {
                    return None;
                }
                if let Some((x, y)) = self.pdf_element_match_point(&page_id, &id, pdf_nth) {
                    return Some((page, x, y));
                }
                search.reveal_pdf_element = Some((page, id.clone(), pdf_nth));
                self.file.pages.get(&page_id).and_then(|p| {
                    p.elements
                        .iter()
                        .find(|e| e.id().is_some_and(|e| e == id.as_str()))
                        .and_then(kritzel_core::geom::element_bounds)
                        .map(|b| (page, (b.l + b.r) / 2.0, b.t + (b.b - b.t).min(240.0) * 0.5))
                })
            })
        } else {
            element.and_then(|id| {
                self.search_marks
                    .iter()
                    .find(|(_, _, current)| *current)
                    .map(|(_, b, _)| (page, (b.l + b.r) / 2.0, (b.t + b.b) / 2.0))
                    .filter(|_| !id.is_empty())
            })
        };
    }

    /// A new report: mark what is on the current page, without jumping (none there: nothing moves).
    fn place_report(&mut self, ctx: &egui::Context, search: &mut SearchWindow) {
        search.placed = true;
        search.current = None;
        search.reveal_pdf_element = None;
        let Some(Ok(report)) = &search.report else {
            self.search_marks.clear();
            return;
        };
        let here = self.page_ref().id.clone();
        let first = report.hits.iter().position(|hit| hit.page_id == here);
        let pdf_here = report
            .hits
            .iter()
            .any(|hit| hit.page_id == here && hit.kind == TextKind::Pdf);
        let active_pdf_element = first
            .and_then(|i| report.hits.get(i))
            .filter(|hit| hit.kind == TextKind::Pdf)
            .and_then(|hit| hit.element.clone());
        let marks_report = search.report.take();
        if let Some(Ok(report)) = &marks_report {
            self.mark_hits(report, first);
        }
        search.report = marks_report;
        search.current = first;
        search.scroll_list = first.is_some();
        if pdf_here {
            self.show_pdf_matches(ctx, search.query.clone(), active_pdf_element, 0);
        }
    }

    /// Brings the chosen hit into view once its page is laid out.
    fn reveal_hit(&mut self, search: &mut SearchWindow) {
        if let Some((page, id, nth)) = search.reveal_pdf_element.clone() {
            if page == self.page {
                let page_id = self.page_ref().id.clone();
                if let Some((x, y)) = self.pdf_element_match_point(&page_id, &id, nth) {
                    search.reveal_pdf_element = None;
                    search.reveal = Some((page, x, y));
                }
            } else {
                search.reveal_pdf_element = None;
            }
        }
        let Some((page, x, y)) = search.reveal else {
            return;
        };
        let Some(canvas) = self.canvas_rect else {
            return;
        };
        if page != self.page || self.fit_pending {
            return;
        }
        search.reveal = None;
        let at = self.view(canvas).to_screen(x as f32, y as f32);
        // Keep hits clear of the search card on the right side when jumping.
        let card_right_pad = self
            .search_card
            .map_or(0.0, |r| (canvas.right() - r.left() + 16.0).max(0.0))
            .min(canvas.width() * 0.45);
        let safe = Rect::from_min_max(
            pos2(canvas.left() + 48.0, canvas.top() + 64.0),
            pos2(
                (canvas.right() - card_right_pad.max(48.0)).max(canvas.left() + 120.0),
                (canvas.bottom() - 64.0).max(canvas.top() + 120.0),
            ),
        );
        if safe.contains(at) {
            return;
        }
        let target = if self.is_endless_page() {
            pos2(safe.center().x, safe.top() + safe.height() * 0.4)
        } else {
            pos2(
                at.x.clamp(safe.left(), safe.right()),
                canvas.top() + canvas.height() * 0.4,
            )
        };
        self.offset += target - at;
        self.fling = None;
        self.wheel_glide = None;
        if self.is_endless_page() {
            if self.canvas_mode() == kritzel_core::endless::CanvasMode::OneNote {
                self.offset.x = self.offset.x.min(0.0);
                self.offset.y = self.offset.y.min(0.0);
            }
        } else {
            self.scroll_clamp(canvas);
        }
    }

    /// Search as a card at the top right in the menu style: field, counter with the find buttons, and the hits as a
    /// list of about six rows. Esc or ✕ closes it (and removes the marks). The pen starts nothing under the card.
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
                search.placed = false;
            }
        }
        if !search.placed {
            editor.place_report(ui.ctx(), &mut search);
        }
        editor.reveal_hit(&mut search);
        let mut pick: Option<Step> = None;
        let mut pick_index = None;
        let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
        // F3 / Shift+F3 step through the hits as in other programs.
        if ui.input(|i| i.key_pressed(egui::Key::F3)) {
            pick = Some(if ui.input(|i| i.modifiers.shift) {
                Step::Prev
            } else {
                Step::Next
            });
        }
        let width = (canvas.width() - 32.0).clamp(220.0, 400.0);
        let at = pos2(canvas.right() - width - 16.0, canvas.top() + 12.0);
        let current_page = editor.page_ref().id.clone();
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
                                search.current = None;
                            }
                            let enter = field.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter));
                            if enter {
                                // Enter again: the next hit (Shift: the previous one), as in a code editor.
                                if matches!(search.report, Some(Ok(_))) {
                                    pick = Some(if ui.input(|i| i.modifiers.shift) {
                                        Step::Prev
                                    } else {
                                        Step::Next
                                    });
                                } else {
                                    start = !busy && !search.query.trim().is_empty();
                                }
                                search.focus = true;
                            }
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
                            let sidecar_dir = editor.path.as_ref().map(|p| p.with_extension("src"));
                            search.task = Some(SearchTask::start(
                                ui.ctx(),
                                &editor.file,
                                sidecar_dir,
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
                                let n = report.hits.len();
                                if n == 0 {
                                    note(ui, "Keine Treffer.");
                                } else {
                                    // Counter on the left, the find buttons on the right.
                                    ui.horizontal(|ui| {
                                        let shown = search
                                            .current
                                            .map_or_else(|| "–".to_owned(), |i| (i + 1).to_string());
                                        ui.label(
                                            egui::RichText::new(format!("{shown} / {n}"))
                                                .font(font(13.0, W::Semi))
                                                .color(th.ink),
                                        );
                                        if search.current.is_none() {
                                            ui.label(
                                                egui::RichText::new(crate::i18n::t("nicht auf dieser Seite"))
                                                    .font(font(12.0, W::Regular))
                                                    .color(th.muted),
                                            );
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            // Right to left: last, next, previous, first.
                                            for (step, tip) in [
                                                (Step::Last, "Letzter Treffer"),
                                                (Step::Next, "Nächster Treffer (Enter, F3)"),
                                                (Step::Prev, "Vorheriger Treffer (Umschalt+Enter)"),
                                                (Step::First, "Erster Treffer"),
                                            ] {
                                                if find_button(ui, th, icons, step)
                                                    .on_hover_text(crate::i18n::t(tip))
                                                    .clicked()
                                                {
                                                    pick = Some(step);
                                                }
                                            }
                                        });
                                    });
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
                                let scroll_to = std::mem::take(&mut search.scroll_list)
                                    .then_some(search.current)
                                    .flatten();
                                let max_list_h = (canvas.bottom() - at.y - 140.0).clamp(160.0, 560.0);
                                let list_h = ((n as f32) * (HIT_ROW + 2.0) + 4.0).min(max_list_h);
                                crate::wheel_scroll::vertical(
                                    ui,
                                    "notebook_search_hits",
                                    egui::ScrollArea::vertical()
                                        .min_scrolled_height(list_h)
                                        .max_height(list_h)
                                        .auto_shrink([false, false]),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        for (index, hit) in report.hits.iter().enumerate() {
                                            let kind = match hit.kind {
                                                TextKind::Note => "Text",
                                                TextKind::Comment => "Kommentar",
                                                TextKind::Pdf => "PDF",
                                            };
                                            let (r, resp) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), HIT_ROW),
                                                Sense::click(),
                                            );
                                            let chosen = search.current == Some(index);
                                            if chosen {
                                                ui.painter().rect_filled(r, CornerRadius::same(8), th.accc);
                                            } else if resp.hovered() || hit.page_id == current_page {
                                                ui.painter().rect_filled(r, CornerRadius::same(8), th.hover());
                                            }
                                            if scroll_to == Some(index) {
                                                ui.scroll_to_rect(r, None);
                                            }
                                            // Page number as a badge, the kind above a one-line excerpt.
                                            let badge = Rect::from_min_size(
                                                pos2(r.left() + 6.0, r.center().y - 11.0),
                                                vec2(36.0, 22.0),
                                            );
                                            ui.painter().rect_filled(
                                                badge,
                                                CornerRadius::same(11),
                                                if chosen { th.surface } else { th.accc },
                                            );
                                            ui.painter().text(
                                                badge.center(),
                                                Align2::CENTER_CENTER,
                                                hit.page_number.to_string(),
                                                font(12.0, W::Semi),
                                                th.acc,
                                            );
                                            let text_x = badge.right() + 10.0;
                                            ui.painter().text(
                                                pos2(text_x, r.top() + 4.0),
                                                Align2::LEFT_TOP,
                                                crate::i18n::tx(kind),
                                                font(10.5, W::Medium),
                                                th.muted,
                                            );
                                            let mut job = egui::text::LayoutJob::simple_singleline(
                                                hit.excerpt.replace('\n', " "),
                                                font(13.0, W::Regular),
                                                th.ink,
                                            );
                                            job.wrap.max_width = r.right() - 8.0 - text_x;
                                            job.wrap.max_rows = 1;
                                            job.wrap.overflow_character = Some('…');
                                            let galley = ui.painter().layout_job(job);
                                            ui.painter().galley(pos2(text_x, r.top() + 18.0), galley, th.ink);
                                            if resp.clicked() {
                                                pick_index = Some(index);
                                            }
                                        }
                                    },
                                );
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
        if let (Some(step_to), Some(Ok(report))) = (pick, &search.report) {
            let pages: Vec<usize> = report.hits.iter().map(|hit| hit.page_number - 1).collect();
            pick_index = step(&pages, search.current, editor.page, step_to).or(pick_index);
        }
        if let Some(index) = pick_index {
            editor.go_to_hit(ui.ctx(), &mut search, index);
        }
        if close {
            // The marks go with the card.
            editor.search_marks.clear();
            editor.clear_pdf_matches();
        }
        // No stroke under the card (taken into `float_rects` in the next frame, before the canvas).
        self.search_card = (!close).then_some(card);
        if !close {
            self.search_window = Some(search);
        }
    }

    /// Marks of the search hits under the ink of a drawn page: a yellow marker on each text box or comment with a hit,
    /// the chosen one with an orange frame. Only the few cached rectangles of the report, nothing per element.
    pub(super) fn paint_search_marks(&self, painter: &egui::Painter, page: &str, view: View) {
        for (page_id, b, current) in &self.search_marks {
            if page_id != page {
                continue;
            }
            let r = Rect::from_min_max(
                view.to_screen(b.l as f32, b.t as f32),
                view.to_screen(b.r as f32, b.b as f32),
            )
            .expand(3.0);
            let yellow =
                Color32::from_rgba_unmultiplied(255, 197, 0, if *current { 110 } else { 60 });
            painter.rect_filled(r, CornerRadius::same(4), yellow);
            if *current {
                painter.rect_stroke(
                    r,
                    CornerRadius::same(4),
                    Stroke::new(2.0, Color32::from_rgb(0xF5, 0x8A, 0x00)),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }
}

/// A round find button: up/down arrow, for first/last with a bar at the end.
fn find_button(ui: &mut Ui, th: &Theme, icons: &mut Icons, step: Step) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(FIND_BUTTON, FIND_BUTTON), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same((FIND_BUTTON / 2.0) as u8), th.hover());
    }
    let up = matches!(step, Step::First | Step::Prev);
    let icon = if up {
        "a_keyboardArrowUp"
    } else {
        "a_keyboardArrowDown"
    };
    let c = r.center();
    if matches!(step, Step::First | Step::Last) {
        let y = if up { c.y - 7.0 } else { c.y + 7.0 };
        ui.painter().line_segment(
            [pos2(c.x - 6.0, y), pos2(c.x + 6.0, y)],
            Stroke::new(1.8, th.ink),
        );
        icons.paint(
            ui.painter(),
            c + vec2(0.0, if up { 2.5 } else { -2.5 }),
            20.0,
            icon,
            th.ink,
        );
    } else {
        icons.paint(ui.painter(), c, 20.0, icon, th.ink);
    }
    resp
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
    fn find_buttons_step_and_wrap_like_a_code_editor() {
        // Hits on pages 0, 2, 2, 5.
        let pages = [0, 2, 2, 5];
        assert_eq!(step(&pages, Some(1), 3, Step::Next), Some(2));
        assert_eq!(step(&pages, Some(3), 3, Step::Next), Some(0), "wraps");
        assert_eq!(step(&pages, Some(0), 3, Step::Prev), Some(3), "wraps back");
        assert_eq!(step(&pages, Some(2), 3, Step::First), Some(0));
        assert_eq!(step(&pages, None, 3, Step::Last), Some(3));
        // Nothing chosen (no hit on page 3): next goes forward from the page, previous backward.
        assert_eq!(step(&pages, None, 3, Step::Next), Some(3));
        assert_eq!(step(&pages, None, 3, Step::Prev), Some(2));
        assert_eq!(
            step(&pages, None, 6, Step::Next),
            Some(0),
            "past the last page: from the start"
        );
        assert_eq!(step(&[], None, 0, Step::Next), None);
    }

    #[test]
    fn a_report_marks_the_current_page_without_jumping() {
        use kritzel_core::search::Hit;
        let mut ed = editor_pages(3, Tool::Pen("BALLPOINT"));
        let ids: Vec<String> = ed.file.meta.pages.iter().map(|p| p.id.clone()).collect();
        let text = |id: &str, y: f64| {
            serde_json::from_value::<Element>(serde_json::json!({
                "t": "x", "id": id, "text": "Satz des Pythagoras", "x": 40.0, "y": y, "size": 16.0, "c": -16777216
            }))
            .unwrap()
        };
        ed.file
            .pages
            .get_mut(&ids[2])
            .unwrap()
            .elements
            .push(text("t2", 120.0));
        let hit = |page: usize, element: &str| Hit {
            page_id: ids[page].clone(),
            page_number: page + 1,
            kind: TextKind::Note,
            excerpt: "Satz des Pythagoras".into(),
            element: Some(element.into()),
        };
        let ctx = egui::Context::default();
        ed.begin_search();
        let mut search = ed.search_window.take().unwrap();
        search.query = "pythagoras".into();
        search.report = Some(Ok(SearchResult {
            hits: vec![hit(2, "t2")],
            unreadable_pdf_pages: 0,
        }));
        // Nothing on page 1: no jump, nothing chosen.
        ed.place_report(&ctx, &mut search);
        assert_eq!(ed.page, 0);
        assert_eq!(search.current, None);
        assert_eq!(ed.search_marks.len(), 1, "the mark waits on its page");
        assert!(!ed.search_marks[0].2);
        // "Next" goes there and marks it as chosen.
        ed.go_to_hit(&ctx, &mut search, 0);
        assert_eq!(ed.page, 2);
        assert_eq!(search.current, Some(0));
        assert!(ed.search_marks[0].2);
        // A new report on that page chooses its hit at once, still without moving.
        search.placed = false;
        ed.place_report(&ctx, &mut search);
        assert_eq!((ed.page, search.current), (2, Some(0)));
    }

    /// The find card with marks on the page: `cargo test -p kritzel-desktop --lib search_card_snapshot -- --ignored`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn search_card_snapshot() {
        use crate::qa_render;
        use kritzel_core::search::Hit;
        let mut ed = editor_pages(3, Tool::Pen("BALLPOINT"));
        let ids: Vec<String> = ed.file.meta.pages.iter().map(|p| p.id.clone()).collect();
        let mut hits = Vec::new();
        for (page, id, y, text) in [
            (
                0,
                "a",
                120.0,
                "Der Satz des Pythagoras gilt im rechtwinkligen Dreieck.",
            ),
            (0, "b", 300.0, "Pythagoras: a² + b² = c²"),
            (1, "c", 200.0, "Beweis nach Pythagoras mit Flächen"),
            (2, "d", 160.0, "Umkehrung des Satzes von Pythagoras"),
        ] {
            let element: Element = serde_json::from_value(serde_json::json!({
                "t": "x", "id": id, "text": text, "x": 60.0, "y": y, "size": 16.0, "c": -16777216
            }))
            .unwrap();
            ed.file
                .pages
                .get_mut(&ids[page])
                .unwrap()
                .elements
                .push(element);
            hits.push(Hit {
                page_id: ids[page].clone(),
                page_number: page + 1,
                kind: TextKind::Note,
                excerpt: text.into(),
                element: Some(id.into()),
            });
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut icons = crate::icons::Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        let (w, h) = (1280.0, 760.0);
        for i in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            if i == 1 {
                ed.begin_search();
                let search = ed.search_window.as_mut().unwrap();
                search.query = "Pythagoras".into();
                search.focus = false;
                search.report = Some(Ok(SearchResult {
                    hits: std::mem::take(&mut hits),
                    unreadable_pdf_pages: 0,
                }));
                search.placed = false;
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, i), |ui| {
                ed.editor_ui(
                    ui,
                    &Theme::LIGHT,
                    &mut icons,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "heftsuche");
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

    #[test]
    fn inserted_pdf_pages_on_canvas_are_searchable_highlighted_and_revealed() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let page_id = ed.file.meta.pages[0].id.clone();
        // Place a two-page PDF far down on the canvas so revealing it must pan.
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let ids = kritzel_core::assets::place_pdf_pages(
            &mut ed.file,
            &page_id,
            "slides",
            bytes,
            (80.0, 2000.0),
            24.0,
        )
        .unwrap();
        assert_eq!(ids.len(), 2);

        let ctx = egui::Context::default();
        full(&mut ed, &ctx, vec![], vec![]);
        let report = BookText::with_pdf(&ed.file).search("zweite seite", || false);
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.hits[0].kind, TextKind::Pdf);
        assert_eq!(report.hits[0].element.as_deref(), Some(ids[1].as_str()));

        ed.begin_search();
        let mut search = ed.search_window.take().unwrap();
        search.query = "zweite seite".into();
        search.report = Some(Ok(report));
        ed.go_to_hit(&ctx, &mut search, 0);
        // Should schedule revealing the inserted PDF element (and not paint a whole-image search mark).
        assert!(ed.search_marks.is_empty());
        assert!(search.reveal.is_some());
        let before_y = ed.offset.y;
        ed.reveal_hit(&mut search);
        assert!(
            ed.offset.y < before_y,
            "stepping to an inserted PDF hit below the viewport must scroll down to it"
        );
        // Wait briefly for the background PDF match job to deliver word highlight bounds.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut found_point = None;
        while std::time::Instant::now() < deadline {
            if let Some(pt) = ed.pdf_element_match_point(&page_id, &ids[1], 0) {
                found_point = Some(pt);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let (_, match_y) = found_point.expect("PDF match bounds inside inserted page image");
        assert!(match_y > 2000.0, "match coordinates map into canvas space");
    }

    #[test]
    fn endless_canvas_search_jumps_to_far_off_pdf_hit() {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "endless-search",
            "title": "Endlos",
            "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        assert!(ed.is_endless_page());
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let ids = kritzel_core::assets::place_pdf_pages(
            &mut ed.file,
            "ep",
            "slides",
            bytes,
            (2400.0, 1800.0),
            24.0,
        )
        .unwrap();
        let ctx = egui::Context::default();
        full(&mut ed, &ctx, vec![], vec![]);
        let canvas = ed.canvas_rect.unwrap();
        let report = BookText::with_pdf(&ed.file).search("zweite seite", || false);
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.hits[0].element.as_deref(), Some(ids[1].as_str()));

        ed.begin_search();
        let mut search = ed.search_window.take().unwrap();
        search.query = "zweite seite".into();
        search.report = Some(Ok(report));
        ed.go_to_hit(&ctx, &mut search, 0);
        let (_, hx, hy) = search.reveal.expect("should schedule reveal");
        ed.reveal_hit(&mut search);
        let screen_pt = ed.view(canvas).to_screen(hx as f32, hy as f32);
        assert!(
            canvas.contains(screen_pt),
            "endless canvas must pan to bring ({hx}, {hy}) into {canvas:?}, landed at {screen_pt:?}"
        );
    }
}
