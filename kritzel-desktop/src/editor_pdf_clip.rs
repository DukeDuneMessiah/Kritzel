//! Select a region of a PDF page and take it into the notebook as an image.
use super::*;
use crate::host;
use kritzel_core::{clipboard::Clipboard, pdf};
use std::sync::{Arc, mpsc};

pub(super) struct PdfClip {
    source: PageRef,
    right_source: bool,
    index: usize,
    bytes: Arc<Vec<u8>>,
    target_page: String,
    start: Option<Pos2>,
    bounds: Option<Rect>,
    remove_bg: bool,
    /// Result to the clipboard instead of directly into the notebook.
    to_clipboard: bool,
    pending: Option<mpsc::Receiver<Result<Clipboard, String>>>,
    error: Option<String>,
}

impl Editor {
    pub(super) fn begin_pdf_clip(&mut self) -> Result<(), String> {
        let right_source = self.split.active && self.split.editor.is_some();
        let target_page = self.page_ref().id.clone();
        let source_editor = self.active_mut();
        let mut source = source_editor.page_ref().clone();
        // Endless notebook: the selected PDF page (image with source) or the one most visible in the window serves
        // as the base for the clip.
        if source_editor.pdf_source(&source).is_none()
            && let Some((pdf, index, bounds)) = source_editor.target_pdf_image()
        {
            let mut extra = kritzel_core::model::Extra::new();
            extra.insert("src".into(), pdf.clone().into());
            extra.insert("idx".into(), index.into());
            source = PageRef {
                id: format!("clip-{pdf}-{index}"),
                w: bounds.r - bounds.l,
                h: bounds.b - bounds.t,
                tpl: "BLANK".into(),
                endless: None,
                extra,
            };
        }
        let aspect = (source.w / source.h) as f32;
        if !aspect.is_finite() || aspect <= 0.0 || source.w <= 0.0 || source.h <= 0.0 {
            return Err("Diese Seite hat keine gültige Vorschaugrösse.".into());
        }
        let (_, index, bytes) = source_editor.pdf_source(&source).ok_or(
            "Diese Seite hat keinen PDF-Hintergrund. Im Endlosheft zuerst zu einer PDF-Seite scrollen.",
        )?;
        self.pdf_clip = Some(PdfClip {
            source,
            right_source,
            index,
            bytes,
            target_page,
            start: None,
            bounds: None,
            remove_bg: true,
            to_clipboard: false,
            pending: None,
            error: None,
        });
        Ok(())
    }

    pub(super) fn pdf_clip_dialog(&mut self, ui: &Ui, th: &Theme) -> Result<(), String> {
        let Some(mut draft) = self.pdf_clip.take() else {
            return Ok(());
        };
        if let Some(pending) = &draft.pending {
            match pending.try_recv() {
                Ok(Ok(clipboard)) if draft.to_clipboard => {
                    self.clipboard = Some(clipboard);
                    self.pending_toast = Some(
                        "Ausschnitt kopiert. Rechtsklick oder langes Halten an der Zielstelle, dann Einfügen."
                            .into(),
                    );
                    return Ok(());
                }
                Ok(Ok(clipboard)) => return self.insert_pdf_clip(&draft.target_page, &clipboard),
                Ok(Err(error)) => {
                    draft.error = Some(error);
                    draft.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    draft.error = Some("Verarbeitung des Ausschnitts wurde beendet.".into());
                    draft.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let source_editor = if draft.right_source {
            self.split
                .editor
                .as_deref_mut()
                .ok_or("Das PDF-Heft wurde geschlossen.")?
        } else {
            &mut *self
        };
        let mut cancelled = false;
        let modal = crate::material::modal(ui.ctx(), egui::Id::unique("pdf_clip"), |ui| {
            ui.heading(crate::i18n::t("PDF-Ausschnitt"));
            ui.label(crate::i18n::t(
                "Ziehe einen Rahmen um den gewünschten Inhalt.",
            ));
            let available = ui.ctx().content_rect().size();
            let aspect = (draft.source.w / draft.source.h) as f32;
            let height = (available.y * 0.62).min((available.x * 0.8) / aspect);
            let (rect, response) =
                ui.allocate_exact_size(vec2(height * aspect, height), Sense::drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, Color32::WHITE);
            source_editor.pdf_background(ui.ctx(), &painter, &draft.source, rect, false);
            if draft.pending.is_none() {
                if response.drag_started() {
                    draft.start = ui
                        .input(|input| input.pointer.press_origin())
                        .map(|pos| normalized_point(rect, pos));
                    draft.bounds = None;
                    draft.error = None;
                }
                if let Some(start) = draft.start
                    && (response.dragged() || response.drag_stopped())
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    draft.bounds = Some(Rect::from_two_pos(start, normalized_point(rect, pos)));
                }
                if response.drag_stopped() {
                    draft.start = None;
                }
            }
            if let Some(bounds) = draft.bounds {
                let to_screen = |p: Pos2| rect.min + p.to_vec2() * rect.size();
                let selected = Rect::from_min_max(to_screen(bounds.min), to_screen(bounds.max));
                painter.rect_filled(selected, 0.0, th.acc.gamma_multiply(0.2));
                painter.rect_stroke(selected, 0.0, Stroke::new(2.0, th.acc), StrokeKind::Inside);
            }
            if let Some(error) = &draft.error {
                ui.label(crate::i18n::tx(error));
            }
            ui.add_enabled(
                draft.pending.is_none(),
                egui::Checkbox::new(&mut draft.remove_bg, "Weissen Hintergrund freistellen"),
            );
            ui.horizontal(|ui| {
                cancelled = ui.button(crate::i18n::t("Abbrechen")).clicked();
                if let Some(bounds) = draft.bounds {
                    let label = if draft.right_source {
                        "Ins linke Heft einfügen"
                    } else {
                        "Einfügen"
                    };
                    if ui
                        .add_enabled(
                            draft.pending.is_none()
                                && draft.start.is_none()
                                && bounds.is_positive(),
                            egui::Button::new(crate::i18n::tx(label)),
                        )
                        .clicked()
                    {
                        draft.error = None;
                        draft.to_clipboard = false;
                        draft.render(ui.ctx(), bounds);
                    }
                    if ui
                        .add_enabled(
                            draft.pending.is_none()
                                && draft.start.is_none()
                                && bounds.is_positive(),
                            egui::Button::new(crate::i18n::t("Kopieren")),
                        )
                        .on_hover_text(crate::i18n::t(
                            "In die Zwischenablage, dann an beliebiger Stelle einfügen",
                        ))
                        .clicked()
                    {
                        draft.error = None;
                        draft.to_clipboard = true;
                        draft.render(ui.ctx(), bounds);
                    }
                }
                if draft.pending.is_some() {
                    ui.spinner();
                }
            });
        });
        if !cancelled && !modal.should_close() {
            self.pdf_clip = Some(draft);
        }
        Ok(())
    }

    fn insert_pdf_clip(&mut self, page: &str, clipboard: &Clipboard) -> Result<(), String> {
        if self.page_ref().id != page {
            return Err("Die Zielseite für den Ausschnitt ist nicht mehr geöffnet.".into());
        }
        self.paste_clipboard(clipboard, None)?;
        self.split.active = false;
        Ok(())
    }
}

fn normalized_point(rect: Rect, point: Pos2) -> Pos2 {
    let offset = rect.clamp(point) - rect.min;
    pos2(offset.x / rect.width(), offset.y / rect.height())
}

impl PdfClip {
    fn render(&mut self, ctx: &egui::Context, bounds: Rect) {
        let bounds = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(f64::from);
        let bytes = self.bytes.clone();
        let index = self.index;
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
        self.pending = Some(rx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selected_pdf_page_on_an_endless_canvas_is_the_source_of_an_excerpt() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.canvas_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)));
        assert!(
            ed.begin_pdf_clip().is_err(),
            "ohne PDF-Seite kein Ausschnitt"
        );
        ed.import_pdf_bytes(bytes).unwrap();
        ed.poll_pdf_job(true);
        ed.sel.truncate(1);
        ed.begin_pdf_clip().unwrap();
        let draft = ed.pdf_clip.take().unwrap();
        assert!(!draft.right_source);
        assert_eq!(
            (draft.index, draft.source.w, draft.source.h),
            (0, 300.0, 400.0)
        );
        let clipboard = pdf::clip_page(draft.bytes, draft.index, [0.06, 0.35, 0.4, 0.54], true)
            .unwrap()
            .png_clipboard()
            .unwrap();
        let before = ed.elements().len();
        ed.insert_pdf_clip(&draft.target_page, &clipboard).unwrap();
        assert_eq!(ed.elements().len(), before + 1);
    }

    #[test]
    fn right_pdf_excerpt_becomes_an_undoable_image_at_the_left_endless_viewport() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut left = super::super::test_util::editor_pages(1, Tool::Hand);
        left.file.meta.pages[0].endless = Some(true);
        left.offset = vec2(-3800.0, -4700.0);
        left.zoom = 1.0;
        left.canvas_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0)));
        let pdf_file =
            kritzel_core::assets::pdf_notebook("pdf".into(), "Aufgaben".into(), 0, bytes).unwrap();
        let untouched = pdf_file.clone();
        left.toggle_split(vec![]).unwrap();
        left.split.editor = Some(Box::new(Editor::new(pdf_file, None)));
        left.split.active = true;
        left.begin_pdf_clip().unwrap();
        let draft = left.pdf_clip.take().unwrap();
        assert!(draft.right_source);
        let clipboard = pdf::clip_page(draft.bytes, draft.index, [0.06, 0.35, 0.4, 0.54], true)
            .unwrap()
            .png_clipboard()
            .unwrap();
        left.insert_pdf_clip(&draft.target_page, &clipboard)
            .unwrap();
        let Element::Image(image) = &left.elements()[0] else {
            panic!("Ausschnitt fehlt")
        };
        assert_eq!(
            (image.x + image.w / 2.0, image.y + image.h / 2.0),
            (4000.0, 5000.0)
        );
        let data = left.file.entry(&format!("images/{}", image.file)).unwrap();
        assert_eq!(
            image::load_from_memory(data)
                .unwrap()
                .to_rgba8()
                .get_pixel(0, 0)
                .0,
            [0, 0, 0, 0]
        );
        assert_eq!(left.split.editor.as_ref().unwrap().file, untouched);
        left.do_undo();
        assert!(left.elements().is_empty());
        left.do_redo();
        assert_eq!(left.elements().len(), 1);
    }
}
