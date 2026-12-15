//! Preview and application of the shared handwriting alignment.
use super::*;
use kritzel_core::ink_alignment::{InkAlignment, MAX_CORRECTION};
use std::collections::HashSet;

pub(super) struct AlignmentDraft {
    page: String,
    selection: Vec<String>,
    original: Vec<Element>,
    preview: Vec<Element>,
    alignment: InkAlignment,
    degrees: f64,
    /// Also put each word on the common baseline (GitHub #2); `None` when the selection has no several words.
    words: Option<bool>,
}

impl AlignmentDraft {
    fn update_preview(&mut self) -> Result<(), String> {
        self.preview = if self.words == Some(true) {
            self.alignment.preview_words(&self.original, self.degrees)?
        } else {
            self.alignment.preview(&self.original, self.degrees)?
        };
        Ok(())
    }
}

fn picked<'a>(elements: &'a [Element], ids: &[String]) -> impl Iterator<Item = &'a Element> {
    let ids: HashSet<_> = ids.iter().map(String::as_str).collect();
    elements
        .iter()
        .filter(move |element| element.id().is_some_and(|id| ids.contains(id)))
}

impl Editor {
    pub(super) fn begin_alignment(&mut self) -> Result<(), String> {
        let alignment = InkAlignment::for_selection(self.elements(), &self.sel)
            .ok_or("Zum Ausrichten nur Handschrift auswählen.")?;
        let original: Vec<_> = picked(self.elements(), &self.sel).cloned().collect();
        let degrees = alignment.suggestion.unwrap_or(0.0);
        let preview = alignment.preview(&original, degrees)?;
        // Word by word is on whenever the line has several words to move.
        let words = kritzel_core::ink_alignment::has_words(&preview).then_some(true);
        let mut draft = AlignmentDraft {
            page: self.page_ref().id.clone(),
            selection: self.sel.clone(),
            original,
            preview,
            alignment,
            degrees,
            words,
        };
        draft.update_preview()?;
        self.alignment = Some(draft);
        Ok(())
    }

    fn commit_alignment(&mut self, draft: AlignmentDraft) -> Result<(), String> {
        if self.page_ref().id != draft.page
            || self.sel != draft.selection
            || !picked(self.elements(), &draft.selection).eq(draft.original.iter())
        {
            return Err("Die Auswahl hat sich geändert. Bitte erneut ausrichten.".into());
        }
        if draft.preview == draft.original {
            return Ok(());
        }
        self.snapshot();
        let mut updated: HashMap<_, _> = draft
            .preview
            .into_iter()
            .filter_map(|element| element.id().map(str::to_owned).map(|id| (id, element)))
            .collect();
        for element in self.elements_mut() {
            if let Some(updated) = element.id().and_then(|id| updated.remove(id)) {
                *element = updated;
            }
        }
        self.invalidate_shapes();
        Ok(())
    }

    pub(super) fn alignment_ui(&mut self, ui: &Ui, th: &Theme) {
        if self.input_blocked {
            return;
        }
        let Some(draft) = &mut self.alignment else {
            return;
        };
        let id = ui.scope_id().with(("ink_alignment", &self.file.meta.id));
        let modal = crate::material::modal(ui.ctx(), id, |ui| {
            ui.heading(crate::i18n::t("Handschrift ausrichten"));
            if let Some(suggestion) = draft.alignment.suggestion {
                ui.label(crate::i18n::trs(format!("Vorschlag {suggestion:+.2}°")));
            } else {
                ui.label(crate::i18n::t(
                    "Keine eindeutige Schreiblinie. Den Winkel kannst du von Hand einstellen.",
                ));
            }
            if ui
                .add(
                    egui::Slider::new(&mut draft.degrees, -MAX_CORRECTION..=MAX_CORRECTION)
                        .suffix("°")
                        .fixed_decimals(2),
                )
                .changed()
            {
                draft.update_preview()?;
            }
            if let Some(words) = &mut draft.words
                && crate::widgets::switch_row(ui, th, words, "Wörter auf eine Linie setzen")
                    .changed()
            {
                draft.update_preview()?;
            }
            let width = (ui.ctx().content_rect().width() - 44.0).clamp(100.0, 430.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 140.0), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 6.0, Color32::WHITE);
            let bounds = draft
                .preview
                .iter()
                .filter_map(kritzel_core::selection::bounds)
                .fold(draft.alignment.bounds, geom::Bounds::union);
            let inner = rect.shrink(12.0);
            let zoom = (inner.width() / ((bounds.r - bounds.l) as f32).max(1.0))
                .min(inner.height() / ((bounds.b - bounds.t) as f32).max(1.0))
                .min(3.0);
            let (x, y) = bounds.center();
            let center = inner.center();
            let to_screen = |px: f32, py: f32| center + vec2(px - x as f32, py - y as f32) * zoom;
            for stroke in &draft.preview {
                painter.add(render::element(
                    stroke,
                    zoom,
                    &to_screen,
                    &painter,
                    &self.textures,
                ));
            }
            Ok(ui
                .horizontal(|ui| {
                    if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                        Some(false)
                    } else if ui
                        .add(egui::Button::new(crate::i18n::t("Übernehmen")).fill(th.accc))
                        .clicked()
                    {
                        Some(true)
                    } else {
                        None
                    }
                })
                .inner)
        });
        let close = modal.should_close();
        match modal.inner {
            Ok(Some(true)) => {
                if let Some(draft) = self.alignment.take()
                    && let Err(error) = self.commit_alignment(draft)
                {
                    self.pending_toast = Some(error);
                }
            }
            Ok(Some(false)) => self.alignment = None,
            Ok(None) if close => self.alignment = None,
            Ok(None) => {}
            Err(error) => {
                self.alignment = None;
                self.pending_toast = Some(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;

    fn editor() -> Editor {
        let mut editor = editor_with(
            serde_json::json!([
                {"t":"s","id":"a","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[40,90,0.6,48,110,0.4]},
                {"t":"s","id":"b","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[80,94,0.6,88,114,0.4]},
                {"t":"s","id":"c","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[125,99,0.6,132,119,0.4]},
                {"t":"x","id":"label","x":125,"y":20,"text":"Notiz","size":14,"c":-16777216}
            ]),
            Tool::Lasso,
        );
        editor.sel = ["a", "b", "c"].map(str::to_owned).to_vec();
        editor
    }

    #[test]
    fn alignment_preview_is_read_only_and_commit_has_one_undo() {
        let mut editor = editor();
        let before = editor.elements().to_vec();
        editor.begin_alignment().unwrap();
        let draft = editor.alignment.take().unwrap();
        assert!(draft.degrees < 0.0);
        assert_ne!(draft.preview, draft.original);
        assert_eq!(editor.elements(), before);
        assert!(editor.undo.is_empty());
        editor.commit_alignment(draft).unwrap();
        assert_ne!(editor.elements(), before);
        assert_eq!(editor.elements()[3], before[3]);
        assert_eq!(editor.undo.len(), 1);
        editor.do_undo();
        assert_eq!(editor.elements(), before);
    }

    /// GitHub #2: the words of a crooked line end up on one baseline, and the switch brings back the plain turn.
    #[test]
    fn words_move_onto_one_baseline_and_the_switch_turns_that_off() {
        let mut editor = editor_with(
            serde_json::json!([
                {"t":"s","id":"a","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[40,90,0.6,44,96,0.5,48,100,0.4]},
                {"t":"s","id":"b","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[100,96,0.6,104,102,0.5,108,106,0.4]},
                {"t":"s","id":"c","pen":"BALLPOINT","c":-16777216,"w":1.2,"p":[160,88,0.6,164,94,0.5,168,98,0.4]}
            ]),
            Tool::Lasso,
        );
        editor.sel = ["a", "b", "c"].map(str::to_owned).to_vec();
        editor.begin_alignment().unwrap();
        let mut draft = editor.alignment.take().unwrap();
        assert_eq!(draft.words, Some(true));
        let bottoms = |elements: &[Element]| -> Vec<f64> {
            elements
                .iter()
                .map(|e| kritzel_core::selection::bounds(e).unwrap().b)
                .collect()
        };
        let together = bottoms(&draft.preview);
        assert!(
            together.iter().all(|b| (b - together[0]).abs() < 0.5),
            "{together:?}"
        );
        draft.words = Some(false);
        draft.update_preview().unwrap();
        let apart = bottoms(&draft.preview);
        assert!((apart[1] - apart[2]).abs() > 2.0, "{apart:?}");
        draft.words = Some(true);
        draft.update_preview().unwrap();
        editor.commit_alignment(draft).unwrap();
        let stored = bottoms(editor.elements());
        assert!(
            stored.iter().all(|b| (b - stored[0]).abs() < 0.5),
            "{stored:?}"
        );
    }

    #[test]
    fn changed_selection_or_elements_cannot_be_overwritten_by_an_old_preview() {
        let mut editor = editor();
        editor.begin_alignment().unwrap();
        let draft = editor.alignment.take().unwrap();
        editor.sel.pop();
        assert!(editor.commit_alignment(draft).is_err());
        editor.begin_alignment().unwrap();
        let draft = editor.alignment.take().unwrap();
        if let Element::Stroke(stroke) = &mut editor.elements_mut()[0] {
            stroke.c = -65536;
        }
        assert!(editor.commit_alignment(draft).is_err());
        assert!(editor.undo.is_empty());
    }
}
