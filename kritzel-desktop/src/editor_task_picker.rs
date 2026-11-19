//! "Aufgabe einfügen" (insert task) like the legacy Android app (`TaskPicker.kt`, `EditorController.insertTaskClip`):
//! choose a region from a PDF notebook of the library and place it as a locked image at the top of the solution
//! notebook. The core computes the placement (`task_clip`); the notebook remembers the task sheet (`task`), the app
//! the last used one.
use super::*;
use crate::host;
use crate::library::Entry;
use kritzel_core::{clipboard::Clipboard, pdf, task_clip};
use std::sync::mpsc;

pub(super) struct TaskPicker {
    docs: Vec<Entry>,
    source: Option<Box<Editor>>,
    /// Identifier of the opened task sheet.
    task_id: String,
    page: usize,
    /// Selection in fractions of the page (0..1), stays on the task while zooming and panning.
    bounds: Option<Rect>,
    zoom: f32,
    offset: Vec2,
    /// `true`: a finger pans the page, otherwise it drags the frame.
    move_mode: bool,
    drag: Drag,
    remove_bg: bool,
    /// Shows the list of task sheets instead of the page.
    choosing: bool,
    pending: Option<(mpsc::Receiver<Result<Clipboard, String>>, f64)>,
    error: Option<String>,
}

fn is_pdf_notebook(meta: &kritzel_core::DocMeta) -> bool {
    meta.pages.iter().any(|p| p.extra.contains_key("src"))
}

impl TaskPicker {
    fn open(&mut self, entry: &Entry, page: usize) -> Result<(), String> {
        let file = host::read_notebook(&entry.path)
            .map_err(|e| format!("Aufgabenblatt konnte nicht geöffnet werden: {e}"))?;
        if file.meta.pages.is_empty() {
            return Err("Das Aufgabenblatt hat keine Seiten.".into());
        }
        self.set_page(page.min(file.meta.pages.len() - 1));
        self.task_id = file.meta.id.clone();
        let editor = Editor::new(file, Some(entry.path.clone()));
        self.source = Some(Box::new(editor));
        self.choosing = false;
        self.bounds = None;
        self.error = None;
        Ok(())
    }
}

impl Editor {
    /// The linked task sheet of this notebook (`task`), empty without a link.
    pub fn linked_task(&self) -> Option<&str> {
        self.file.meta.extra.get("task").and_then(|v| v.as_str())
    }

    pub fn begin_task_picker(
        &mut self,
        docs: Vec<Entry>,
        last_id: &str,
        last_page: i32,
        remove_bg: bool,
    ) -> Result<(), String> {
        if self.read_only {
            return Err("Dieses Heft ist schreibgeschützt.".into());
        }
        let linked = self.linked_task().unwrap_or_default().to_owned();
        // The linked task sheet is always offered, even if it cannot be recognized as a PDF notebook.
        let docs: Vec<_> = docs
            .into_iter()
            .filter(|e| {
                e.meta.id != self.file.meta.id && (is_pdf_notebook(&e.meta) || e.meta.id == linked)
            })
            .collect();
        let mut picker = TaskPicker {
            docs,
            source: None,
            task_id: String::new(),
            page: 0,
            bounds: None,
            zoom: 1.0,
            offset: Vec2::ZERO,
            move_mode: false,
            drag: Drag::None,
            remove_bg,
            choosing: true,
            pending: None,
            error: None,
        };
        let known = picker
            .docs
            .iter()
            .find(|e| e.meta.id == linked)
            .or_else(|| picker.docs.iter().find(|e| e.meta.id == last_id))
            .cloned();
        if let Some(entry) = known {
            let page = if entry.meta.id == last_id {
                last_page.max(0) as usize
            } else {
                0
            };
            if let Err(error) = picker.open(&entry, page) {
                picker.error = Some(error);
            }
        }
        self.task_picker = Some(picker);
        Ok(())
    }

    /// Places the clip (core `task_clip::place`) and links the notebook with the task sheet.
    pub(super) fn insert_task_clip(
        &mut self,
        clip: &Clipboard,
        task_page_w: f64,
        task_id: &str,
    ) -> Result<(), String> {
        let Some(Element::Image(image)) = clip.elements.first() else {
            return Err("Der Ausschnitt ist kein Bild.".into());
        };
        let (cw, ch) = (image.w, image.h);
        self.finish_text();
        let page = self.page_ref().clone();
        let page_h = if self.is_endless_page() { 1e9 } else { page.h };
        let mut placement = task_clip::place(
            page.w,
            page_h,
            task_clip::content_bottom(self.elements()),
            cw,
            ch,
            task_page_w,
        );
        let new_page = placement.new_page && self.can_add_paper_pages();
        if new_page {
            self.add_page();
        } else {
            placement.new_page = false;
        }
        let tool = self.tool;
        self.paste_clipboard(
            clip,
            Some((
                placement.x + placement.w / 2.0,
                placement.y + placement.h / 2.0,
            )),
        )?;
        let page_id = self.page_ref().id.clone();
        let id = self
            .sel
            .first()
            .cloned()
            .ok_or("Aufgabe nicht eingefügt.")?;
        task_clip::finish(&mut self.file, &page_id, &id, &placement)?;
        self.sel.clear();
        self.tool = tool;
        self.invalidate_shapes();
        self.file
            .meta
            .extra
            .insert("task".into(), task_id.to_owned().into());
        self.dirty = true;
        if new_page {
            self.pending_toast = Some(
                "Neue Seite angelegt: Die Aufgabe liegt oben, darunter ist Platz zum Lösen.".into(),
            );
        }
        Ok(())
    }

    /// Pill "Aufgabe hinzufügen" (add task) at the top left in solution notebooks (legacy Android app).
    pub(super) fn task_add_button(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme) -> bool {
        if self.read_only || self.linked_task().is_none() || self.task_picker.is_some() {
            return false;
        }
        let galley = ui.painter().layout_no_wrap(
            crate::i18n::t("Aufgabe hinzufügen").to_owned(),
            font(15.0, W::Semi),
            th.onacc,
        );
        let rect = Rect::from_min_size(
            // Next to the floating bars of the classic view, not below them.
            canvas.min + vec2(self.inset_left + 16.0, 16.0),
            galley.size() + vec2(32.0, 20.0),
        );
        let response = ui.interact(rect, ui.scope_id().with("task_add"), Sense::click());
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(22), th.acc);
        painter.galley(rect.center() - galley.size() / 2.0, galley, th.onacc);
        response.clicked()
    }

    pub(super) fn task_picker_dialog(&mut self, ui: &Ui, th: &Theme) -> Option<EdAction> {
        let mut picker = self.task_picker.take()?;
        if let Some((rx, task_w)) = &picker.pending {
            match rx.try_recv() {
                Ok(Ok(clip)) => {
                    let (task_w, task_id) = (*task_w, picker.task_id.clone());
                    return Some(match self.insert_task_clip(&clip, task_w, &task_id) {
                        Ok(()) => {
                            EdAction::TaskMemory(task_id, picker.page as i32, picker.remove_bg)
                        }
                        Err(error) => EdAction::Toast(error),
                    });
                }
                Ok(Err(error)) => {
                    picker.error = Some(error);
                    picker.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    picker.error = Some("Verarbeitung des Ausschnitts wurde beendet.".into());
                    picker.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let ctx = ui.ctx().clone();
        let full = ctx.content_rect();
        let mut close = false;
        let mut chosen: Option<Entry> = None;
        let mut start_clip = false;
        egui::Area::new(egui::Id::unique("task_picker_full"))
            .order(egui::Order::Foreground)
            .fixed_pos(full.min)
            .show(&ctx, |ui| {
                ui.set_clip_rect(full);
                // Covers the editor and catches all input.
                ui.painter().rect_filled(full, 0.0, th.surface);
                ui.allocate_rect(full, Sense::click_and_drag());
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(full));
                if picker.choosing || picker.source.is_none() {
                    picker.chooser(&mut inner, full, th, &mut close, &mut chosen);
                } else {
                    start_clip = picker.viewer(&mut inner, full, th, &mut close);
                }
            });
        if start_clip {
            picker.start_clip(&ctx);
        }
        if let Some(entry) = chosen
            && let Err(error) = picker.open(&entry, 0)
        {
            picker.error = Some(error);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if !close {
            self.task_picker = Some(picker);
        }
        None
    }
}

const PAGE_BG: Color32 = Color32::from_rgb(0x8A, 0x8A, 0x8A);

impl TaskPicker {
    /// List of task sheets like the legacy Android app: back arrow, title, below it folder and page count.
    fn chooser(
        &mut self,
        ui: &mut Ui,
        full: Rect,
        th: &Theme,
        close: &mut bool,
        chosen: &mut Option<Entry>,
    ) {
        let head = Rect::from_min_size(full.min, vec2(full.width(), 56.0));
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(vec2(8.0, 8.0))));
        bar.horizontal_centered(|ui| {
            if ui
                .button("←")
                .on_hover_text(crate::i18n::t("Zurück"))
                .clicked()
            {
                if self.source.is_some() {
                    self.choosing = false;
                } else {
                    *close = true;
                }
            }
            ui.label(egui::RichText::new(crate::i18n::t("Aufgabenblatt wählen")).size(20.0));
        });
        let body = Rect::from_min_max(pos2(full.left(), head.bottom()), full.max);
        let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
        if let Some(error) = &self.error {
            list.colored_label(th.err, error);
        }
        if self.docs.is_empty() {
            list.add_space(24.0);
            list.label(
                crate::i18n::t("Es gibt noch kein PDF-Heft in der Bibliothek. Importiere zuerst das Aufgabenblatt."),
            );
            return;
        }
        egui::ScrollArea::vertical().show(&mut list, |ui| {
            ui.set_width(body.width());
            for entry in &self.docs {
                let sub = if entry.meta.folder.is_empty() {
                    format!("{} Seiten", entry.meta.pages.len())
                } else {
                    format!("{} · {} Seiten", entry.meta.folder, entry.meta.pages.len())
                };
                let (row, response) =
                    ui.allocate_exact_size(vec2(body.width(), 64.0), Sense::click());
                if response.hovered() {
                    ui.painter()
                        .rect_filled(row, 0.0, th.acc.gamma_multiply(0.10));
                }
                ui.painter().text(
                    row.left_top() + vec2(20.0, 12.0),
                    egui::Align2::LEFT_TOP,
                    &entry.meta.title,
                    font(17.0, W::Medium),
                    th.ink,
                );
                ui.painter().text(
                    row.left_top() + vec2(20.0, 38.0),
                    egui::Align2::LEFT_TOP,
                    crate::i18n::tx(&sub),
                    font(13.0, W::Medium),
                    th.muted,
                );
                if response.clicked() {
                    *chosen = Some(entry.clone());
                }
            }
        });
    }

    fn page_geometry(&self, area: Rect, aspect: f32) -> (f32, f32) {
        let dw = area.width() * self.zoom;
        (dw, dw / aspect)
    }

    fn clamp_offsets(&mut self, area: Rect, aspect: f32) {
        let (dw, dh) = self.page_geometry(area, aspect);
        self.offset.x = if dw <= area.width() {
            (area.width() - dw) / 2.0
        } else {
            self.offset.x.clamp(area.width() - dw, 0.0)
        };
        self.offset.y = if dh <= area.height() {
            0.0
        } else {
            self.offset.y.clamp(area.height() - dh, 0.0)
        };
    }

    fn zoom_about(&mut self, area: Rect, aspect: f32, factor: f32, anchor: Pos2) {
        let next = (self.zoom * factor).clamp(0.2, 8.0);
        let k = next / self.zoom;
        let c = anchor - area.min;
        self.offset = c - (c - self.offset) * k;
        self.zoom = next;
        self.clamp_offsets(area, aspect);
    }

    /// Show the whole page, even if it is taller than the screen.
    fn fit_page(&mut self, area: Rect, aspect: f32) {
        let full = area.width() / aspect;
        self.zoom = (area.height() / full).clamp(0.2, 1.0);
        self.offset = Vec2::ZERO;
        self.clamp_offsets(area, aspect);
    }

    fn set_page(&mut self, page: usize) {
        self.page = page;
        self.bounds = None;
        self.zoom = 1.0;
        self.offset = Vec2::ZERO;
        self.error = None;
    }

    /// Full-screen view like the legacy Android app; returns `true` if "Aufgabe einfügen" (insert task) was pressed.
    fn viewer(&mut self, ui: &mut Ui, full: Rect, th: &Theme, close: &mut bool) -> bool {
        let Some(mut source) = self.source.take() else {
            return false;
        };
        let start = self.viewer_with(&mut source, ui, full, th, close);
        self.source = Some(source);
        start
    }

    fn viewer_with(
        &mut self,
        source: &mut Editor,
        ui: &mut Ui,
        full: Rect,
        th: &Theme,
        close: &mut bool,
    ) -> bool {
        let pages = source.file.meta.pages.len();
        let page_ref = source.file.meta.pages[self.page.min(pages - 1)].clone();
        let aspect = (page_ref.w / page_ref.h) as f32;
        let busy = self.pending.is_some();
        let head = Rect::from_min_size(full.min, vec2(full.width(), 56.0));
        let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - 52.0), full.max);
        let area = Rect::from_min_max(
            pos2(full.left(), head.bottom()),
            pos2(full.right(), foot.top()),
        );
        let mut go_page = None;
        let mut change_book = false;
        let mut zoom_step = None;
        let mut fit = false;
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(vec2(8.0, 6.0))));
        bar.horizontal_centered(|ui| {
            if ui
                .button("✕")
                .on_hover_text(crate::i18n::t("Schliessen"))
                .clicked()
            {
                *close = true;
            }
            let hint = if self.bounds.is_some() {
                "Ecken ziehen zum Anpassen"
            } else {
                "Heft wechseln: hier tippen"
            };
            let title = ui
                .vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        egui::RichText::new(&source.file.meta.title)
                            .size(17.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(crate::i18n::trs(format!(
                            "Seite {} von {pages} · {hint}",
                            self.page + 1
                        )))
                        .size(12.0)
                        .color(th.acc),
                    );
                })
                .response
                .interact(Sense::click());
            if title.clicked() {
                change_book = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(self.page + 1 < pages, egui::Button::new("↓"))
                    .on_hover_text(crate::i18n::t("Nächste Seite"))
                    .clicked()
                {
                    go_page = Some(self.page + 1);
                }
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("↑"))
                    .on_hover_text(crate::i18n::t("Vorherige Seite"))
                    .clicked()
                {
                    go_page = Some(self.page - 1);
                }
                if ui
                    .button("+")
                    .on_hover_text(crate::i18n::t("Vergrössern"))
                    .clicked()
                {
                    zoom_step = Some(1.4);
                }
                if ui
                    .button("−")
                    .on_hover_text(crate::i18n::t("Verkleinern"))
                    .clicked()
                {
                    zoom_step = Some(1.0 / 1.4);
                }
                if ui.button(crate::i18n::t("Ganze Seite")).clicked() {
                    fit = true;
                }
                if ui
                    .selectable_label(
                        self.move_mode,
                        if self.move_mode {
                            "Verschieben"
                        } else {
                            "Auswählen"
                        },
                    )
                    .on_hover_text(crate::i18n::t(
                        "Zwischen Rahmen ziehen und Seite verschieben wechseln",
                    ))
                    .clicked()
                {
                    self.move_mode = !self.move_mode;
                }
                if ui
                    .selectable_label(self.remove_bg, crate::i18n::t("Ohne Hintergrund"))
                    .clicked()
                {
                    self.remove_bg = !self.remove_bg;
                }
            });
        });
        if change_book {
            self.choosing = true;
            return false;
        }
        if let Some(page) = go_page {
            self.set_page(page);
            return false;
        }
        if fit {
            self.fit_page(area, aspect);
        }
        if let Some(f) = zoom_step {
            self.zoom_about(area, aspect, f, area.center());
        }
        // Page area
        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, PAGE_BG);
        self.clamp_offsets(area, aspect);
        let (dw, dh) = self.page_geometry(area, aspect);
        let page_rect = Rect::from_min_size(area.min + self.offset, vec2(dw, dh));
        painter.rect_filled(page_rect, 0.0, Color32::WHITE);
        source.pdf_background(ui.ctx(), &painter, &page_ref, page_rect, false);
        let to_frac = |p: Pos2| {
            pos2(
                ((p.x - page_rect.left()) / page_rect.width()).clamp(0.0, 1.0),
                ((p.y - page_rect.top()) / page_rect.height()).clamp(0.0, 1.0),
            )
        };
        let to_screen = |p: Pos2| page_rect.min + p.to_vec2() * page_rect.size();
        let response = ui.interact(
            area,
            ui.scope_id().with("task_picker_page"),
            Sense::click_and_drag(),
        );
        let multi = ui.input(|i| i.multi_touch());
        if let Some(touch) = multi {
            // Two fingers: zoom and pan.
            self.drag = Drag::None;
            self.zoom_about(area, aspect, touch.zoom_delta, touch.center_pos);
            self.offset += touch.translation_delta;
            self.clamp_offsets(area, aspect);
        } else if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0
                && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
            {
                self.zoom_about(area, aspect, (scroll * 0.004).exp(), pos);
            }
        }
        if !busy && multi.is_none() {
            if response.drag_started()
                && let Some(press) = ui.input(|i| i.pointer.press_origin())
            {
                self.drag = if self.move_mode {
                    Drag::Pan
                } else {
                    // If the start is at a corner of the selection, that corner is dragged.
                    let corner = self.bounds.and_then(|b| {
                        let corners = [
                            (b.left_top(), b.right_bottom()),
                            (b.right_top(), b.left_bottom()),
                            (b.left_bottom(), b.right_top()),
                            (b.right_bottom(), b.left_top()),
                        ];
                        corners
                            .into_iter()
                            .map(|(c, opposite)| (to_screen(c).distance(press), opposite))
                            .filter(|(d, _)| *d < 48.0)
                            .min_by(|a, b| a.0.total_cmp(&b.0))
                            .map(|(_, opposite)| opposite)
                    });
                    match corner {
                        Some(anchor) => Drag::Select(anchor, true),
                        None => Drag::Select(to_frac(press), false),
                    }
                };
                self.error = None;
            }
            if response.dragged() {
                match self.drag {
                    Drag::Pan => {
                        self.offset += response.drag_delta();
                        self.clamp_offsets(area, aspect);
                    }
                    Drag::Select(anchor, resizing) => {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let now = to_frac(pos);
                            let far = to_screen(anchor).distance(to_screen(now)) > 8.0;
                            if resizing || far {
                                self.bounds = Some(Rect::from_two_pos(anchor, now));
                            }
                        }
                    }
                    Drag::None => {}
                }
            }
        }
        if response.drag_stopped() || multi.is_some() {
            self.drag = Drag::None;
        }
        if let Some(b) = self.bounds {
            let r = Rect::from_min_max(to_screen(b.min), to_screen(b.max));
            painter.rect_filled(r, 0.0, th.acc.gamma_multiply(0.2));
            painter.rect_stroke(r, 0.0, Stroke::new(2.0, th.acc), StrokeKind::Inside);
            for c in [
                r.left_top(),
                r.right_top(),
                r.left_bottom(),
                r.right_bottom(),
            ] {
                painter.circle_filled(c, 9.0, Color32::WHITE);
                painter.circle_stroke(c, 9.0, Stroke::new(2.0, th.acc));
            }
        }
        // Buttons at the bottom center, as soon as a frame exists.
        let mut start = false;
        if self.bounds.is_some_and(|b| b.is_positive()) {
            let buttons = Rect::from_center_size(
                pos2(area.center().x, area.bottom() - 36.0),
                vec2(340.0, 44.0),
            );
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(buttons));
            row.horizontal_centered(|ui| {
                if ui
                    .add_sized(
                        vec2(130.0, 44.0),
                        egui::Button::new(crate::i18n::t("Abbrechen")),
                    )
                    .clicked()
                {
                    self.bounds = None;
                    self.error = None;
                }
                let label = if busy {
                    "Wird eingefügt …"
                } else {
                    "Aufgabe einfügen"
                };
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::i18n::tx(label))
                            .fill(th.acc)
                            .min_size(vec2(190.0, 44.0)),
                    )
                    .clicked()
                {
                    start = true;
                }
            });
        }
        // Footer: page slider and errors
        let mut foot_ui =
            ui.new_child(egui::UiBuilder::new().max_rect(foot.shrink2(vec2(12.0, 8.0))));
        foot_ui.horizontal_centered(|ui| {
            if pages > 1 {
                let mut value = self.page as f64;
                ui.spacing_mut().slider_width = (foot.width() - 280.0).max(120.0);
                if ui
                    .add(egui::Slider::new(&mut value, 0.0..=(pages - 1) as f64).show_value(false))
                    .changed()
                {
                    go_page = Some(value.round() as usize);
                }
            }
            if let Some(error) = &self.error {
                ui.colored_label(th.err, error);
            }
            if busy {
                ui.spinner();
            }
        });
        if let Some(page) = go_page
            && page != self.page
        {
            self.set_page(page);
        }
        start
    }

    /// Renders the frame in the background; `task_picker_dialog` picks up the result.
    fn start_clip(&mut self, ctx: &egui::Context) {
        let (Some(source), Some(b)) = (self.source.as_deref_mut(), self.bounds) else {
            return;
        };
        let page_ref = source.file.meta.pages[self.page].clone();
        let Some((_, index, bytes)) = source.pdf_source(&page_ref) else {
            self.error = Some("Diese Seite hat keinen PDF-Hintergrund.".into());
            return;
        };
        let bounds = [b.left(), b.top(), b.right(), b.bottom()].map(f64::from);
        let remove_bg = self.remove_bg;
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        host::spawn_job(move || {
            let result =
                std::panic::catch_unwind(|| pdf::clip_page_choice(bytes, index, bounds, remove_bg))
                    .unwrap_or_else(|_| Err("PDF-Verarbeitung fehlgeschlagen.".into()));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.pending = Some((rx, page_ref.w));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Pan,
    /// Fixed opposite point (fractions of the page); `true`: an existing corner is being dragged.
    Select(Pos2, bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clipboard {
        let bytes = std::sync::Arc::new(
            include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec(),
        );
        pdf::clip_page_choice(bytes, 0, [0.0, 0.0, 1.0, 1.0], false).unwrap()
    }

    fn solution() -> Editor {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "l", "title": "Lösung",
            "pages": [{"id": "p1", "w": 595.0, "h": 842.0, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.insert("p1".into(), Default::default());
        Editor::new(file, None)
    }

    #[test]
    fn tasks_stack_locked_behind_the_ink_and_link_the_notebook() {
        let mut ed = solution();
        assert_eq!(ed.linked_task(), None);
        ed.insert_task_clip(&clip(), 595.0, "aufgabe").unwrap();
        assert_eq!(ed.linked_task(), Some("aufgabe"));
        let first = ed.elements().to_vec();
        let Element::Image(a) = &first[0] else {
            panic!("Bild erwartet")
        };
        assert_eq!(
            (a.x, a.y, a.lk),
            (task_clip::MARGIN, task_clip::MARGIN, Some(true))
        );
        assert!(ed.sel.is_empty());
        ed.insert_task_clip(&clip(), 595.0, "aufgabe").unwrap();
        let both = ed.elements();
        assert_eq!(both.len(), 2);
        let Element::Image(b) = &both[0] else {
            panic!("Bild erwartet")
        };
        assert!(
            b.y >= a.y + a.h || ed.file.meta.pages.len() == 2,
            "zweite Aufgabe unter der ersten oder auf neuer Seite"
        );
        assert!(ed.dirty);
    }

    #[test]
    fn only_pdf_notebooks_are_offered() {
        let plain: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "a", "title": "A", "pages": [{"id": "p", "w": 1.0, "h": 1.0, "tpl": "BLANK"}]
        }))
        .unwrap();
        let pdf: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "b", "title": "B",
            "pages": [{"id": "p", "w": 1.0, "h": 1.0, "tpl": "BLANK", "src": "s", "idx": 0}]
        }))
        .unwrap();
        assert!(!is_pdf_notebook(&plain));
        assert!(is_pdf_notebook(&pdf));
    }
}
