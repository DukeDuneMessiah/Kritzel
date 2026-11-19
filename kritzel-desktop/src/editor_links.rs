//! Open links in text boxes, like in the web app: tapping a link with the **hand** opens it after
//! a confirmation ("Link öffnen?", open link?); over a link the pointer becomes a hand.
//!
//! Hit testing with the real layout (`kritzel_core::text::Layout::href_at`, measured with the egui fonts).
//! Before opening, the core checks the URI again (only http/https/mailto), so that a crafted notebook cannot open
//! other URIs (e.g. `file:`, `javascript:`). Opening goes through `host::open_url`.

use super::{Editor, Tool, View};
use crate::text_render;
use crate::theme::Theme;
use eframe::egui::{self, Rect, RichText, Ui};
use kritzel_core::model::Element;
use kritzel_core::text::TextFormat;
use kritzel_core::text::command::normalize_link;

impl Editor {
    /// Link at a page point (topmost box first), already validated; otherwise `None`.
    fn link_at(&self, painter: &egui::Painter, x: f64, y: f64) -> Option<String> {
        self.elements().iter().rev().find_map(|e| {
            let Element::Text(t) = e else { return None };
            // Quick rejection: outside the (estimated) outline or without formatting there is no link.
            let b = kritzel_core::text::geometry::bounds(t);
            if x < b.l - 2.0 || x > b.r + 2.0 || y < b.t - 2.0 || y > b.b + 2.0 {
                return None;
            }
            let format = TextFormat::read(t);
            if !format.has_runs || format.runs.iter().all(|r| r.style.href.is_none()) {
                return None;
            }
            let layout = text_render::layout(t, &format, painter);
            layout.href_at(t, x, y).and_then(normalize_link)
        })
    }

    /// After drawing the page: pointer over links, evaluate taps with the hand, show the confirmation.
    pub(super) fn link_ui(&mut self, ui: &mut Ui, rect: Rect, th: &Theme, view: View) {
        if self.input_blocked {
            return;
        }
        let ctx = ui.ctx().clone();
        if self.tool == Tool::Hand && self.text_edit.is_none() && self.link_prompt.is_none() {
            if let Some(pos) = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| rect.contains(*p))
            {
                let (x, y) = view.to_page(pos);
                if self.link_at(ui.painter(), x as f64, y as f64).is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        }
        if let Some((x, y)) = self.link_tap.take() {
            if !self.open_comment_at(x as f64, y as f64) && self.tool == Tool::Hand {
                self.link_prompt = self.link_at(ui.painter(), x as f64, y as f64);
            }
        }
        let Some(url) = self.link_prompt.clone() else {
            return;
        };
        let mut close = false;
        let mut error = None;
        let modal = crate::material::modal(
            &ctx,
            egui::Id::unique(("link_prompt", &self.file.meta.id)),
            |ui| {
                ui.set_max_width(420.0);
                ui.label(
                    RichText::new(crate::i18n::t("Link öffnen?"))
                        .strong()
                        .size(17.0),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(&url).color(th.acc));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new(crate::i18n::t("Öffnen")).strong())
                        .clicked()
                    {
                        error = crate::host::open_url(&ctx, &url).err();
                        close = true;
                    }
                    if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                        close = true;
                    }
                });
            },
        );
        if close || modal.should_close() {
            self.link_prompt = None;
        }
        if let Some(e) = error {
            self.pending_toast = Some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, pen};
    use super::*;
    use crate::pen::Phase;
    use serde_json::json;

    fn page_with_link() -> Editor {
        editor_with(
            json!([
                { "t": "x", "id": "plain", "text": "Ohne Link", "x": 40, "y": 40, "size": 20, "c": -16777216 },
                { "t": "x", "id": "l", "text": "Seite und Link", "x": 40, "y": 200, "size": 20, "c": -16777216,
                  "rt": [{ "s": "Seite und " }, { "s": "Link", "href": "kritzel.ch" }] },
                { "t": "x", "id": "bad", "text": "Gefahr", "x": 40, "y": 300, "size": 20, "c": -16777216,
                  "rt": [{ "s": "Gefahr", "href": "file:///etc/passwd" }] }
            ]),
            Tool::Hand,
        )
    }

    /// Short tap with the hand (page point), then one frame for evaluation.
    fn tap(ed: &mut Editor, ctx: &egui::Context, x: f32, y: f32) {
        let at = ed.view(ed.canvas_rect.unwrap()).to_screen(x, y);
        frame_with(ed, ctx, vec![], vec![pen(Phase::Down, at)]);
        frame_with(ed, ctx, vec![], vec![pen(Phase::Up, at)]);
        frame_with(ed, ctx, vec![], vec![]);
    }

    #[test]
    fn hand_tippt_link_an_rueckfrage_dann_oeffnen() {
        let mut ed = page_with_link();
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Tap on "Link" (after "Seite und ", 10 characters).
        let painter =
            egui::Painter::new(ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
        let link_x = 40.0 + EguiWidth::of(&painter, "Seite und ", 20.0) + 5.0;
        tap(&mut ed, &ctx, link_x, 210.0);
        assert_eq!(
            ed.link_prompt.as_deref(),
            Some("https://kritzel.ch"),
            "Rückfrage mit geprüfter Adresse"
        );
        // Cancelling via Esc/click outside is egui's business; here: a tap without a link changes nothing.
        ed.link_prompt = None;
        tap(&mut ed, &ctx, 50.0, 50.0);
        assert_eq!(ed.link_prompt, None, "Feld ohne Link");
    }

    #[test]
    fn unsichere_adresse_wird_nicht_angeboten_ziehen_ist_kein_antippen() {
        let mut ed = page_with_link();
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        tap(&mut ed, &ctx, 50.0, 310.0);
        assert_eq!(ed.link_prompt, None, "file:-Link wird nicht geöffnet");
        // Panning with the hand over a link: not a tap.
        let v = ed.view(ed.canvas_rect.unwrap());
        let painter =
            egui::Painter::new(ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
        let link_x = 40.0 + EguiWidth::of(&painter, "Seite und ", 20.0) + 5.0;
        let a = v.to_screen(link_x, 210.0);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, a)]);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Move, a + egui::vec2(40.0, 0.0))],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Up, a + egui::vec2(40.0, 0.0))],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.link_prompt, None);
    }

    /// Width of a text in page points with the app fonts (as the layout measures).
    struct EguiWidth;
    impl EguiWidth {
        fn of(painter: &egui::Painter, s: &str, size: f64) -> f32 {
            use kritzel_core::text::{FontKey, Measure, RunFont};
            let f = RunFont {
                key: FontKey::Sans,
                size,
                bold: false,
                italic: false,
            };
            text_render::EguiMeasure(painter).width(&f, s) as f32
        }
    }
}
