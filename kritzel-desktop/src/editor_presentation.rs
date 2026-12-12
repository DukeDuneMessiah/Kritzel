//! Presentation like Android `startPresentation`: only the page in full screen, page selection at the bottom right,
//! "Beenden" (exit) at the top right. If something was drawn meanwhile, exiting asks whether the drawings stay.

use super::*;
use kritzel_core::model::Page;
use std::collections::BTreeMap;

pub(super) struct Presentation {
    /// Content of all pages at the start, for discarding drawings.
    base: BTreeMap<String, Page>,
    /// The confirmation on exit is open.
    pub(super) asking: bool,
}

impl Editor {
    pub(super) fn start_presentation(&mut self) {
        self.finish_text();
        self.finish_erase();
        self.sel.clear();
        self.sel_bar = None;
        let _ = self.save();
        self.presentation = Some(Presentation {
            base: self.file.pages.clone(),
            asking: false,
        });
        self.fit_pending = true;
    }

    fn present_drawn(&self) -> bool {
        self.presentation
            .as_ref()
            .is_some_and(|p| p.base != self.file.pages)
    }

    fn end_presentation(&mut self, keep: bool) {
        let Some(presentation) = self.presentation.take() else {
            return;
        };
        if !keep {
            self.finish_text();
            self.file.pages = presentation.base;
            self.undo.clear();
            self.redo.clear();
            self.history_page = None;
            self.strip_cache.clear();
            self.invalidate_shapes();
            self.dirty = false;
        }
        self.fit_pending = true;
    }

    /// "Beenden" (exit) at the top right and the confirmation; the page selection is the usual pill at the bottom
    /// right.
    pub(super) fn presentation_ui(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) {
        if self.presentation.is_none() {
            return;
        }
        let label = "Beenden";
        let width = ui
            .painter()
            .layout_no_wrap(crate::i18n::tx(label), font(15.0, W::Semi), th.ink)
            .size()
            .x;
        let r = Rect::from_min_size(
            pos2(
                canvas.right() - 16.0 - (18.0 + 22.0 + 8.0 + width + 18.0),
                canvas.top() + 16.0,
            ),
            vec2(18.0 + 22.0 + 8.0 + width + 18.0, 44.0),
        );
        let resp = ui.interact(r, ui.scope_id().with("present_end"), Sense::click());
        let (bg, fg) = if th.dark {
            (Color32::from_rgb(0x3A, 0x3C, 0x42), Color32::WHITE)
        } else {
            (th.surface, th.ink)
        };
        let p = ui.painter();
        p.rect_filled(
            r.translate(vec2(0.0, 3.0)),
            CornerRadius::same(22),
            Color32::from_black_alpha(40),
        );
        p.rect_filled(r, CornerRadius::same(22), bg);
        icons.paint(
            p,
            pos2(r.left() + 18.0 + 11.0, r.center().y),
            20.0,
            "m_close",
            fg,
        );
        p.text(
            pos2(r.left() + 18.0 + 22.0 + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tx(label),
            font(15.0, W::Semi),
            fg,
        );
        if resp.clicked() {
            if self.present_drawn() {
                if let Some(p) = &mut self.presentation {
                    p.asking = true;
                }
            } else {
                self.end_presentation(true);
                return;
            }
        }
        let asking = self.presentation.as_ref().is_some_and(|p| p.asking);
        if !asking {
            return;
        }
        let (mut keep, mut resume, mut discard) = (false, false, false);
        crate::material::modal(ui.ctx(), egui::Id::unique("kritzel_present_end"), |ui| {
            ui.set_width(380.0);
            ui.label(
                egui::RichText::new(crate::i18n::t("Präsentation beenden"))
                    .font(font(17.0, W::Semi)),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    crate::i18n::t("Du hast während der Präsentation gezeichnet. Sollen die Zeichnungen übernommen werden?"),
                )
                .color(th.muted),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                keep = ui.button(crate::i18n::t("Übernehmen")).clicked();
                resume = ui.button(crate::i18n::t("Fortsetzen")).clicked();
                discard = ui
                    .button(egui::RichText::new(crate::i18n::t("Verwerfen")).color(th.err))
                    .clicked();
            });
        });
        if keep {
            self.end_presentation(true);
        } else if discard {
            self.end_presentation(false);
        } else if resume && let Some(p) = &mut self.presentation {
            p.asking = false;
        }
    }
}
