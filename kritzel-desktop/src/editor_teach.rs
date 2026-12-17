//! "Zeichen anlernen": the dialog in which the user teaches the app their own handwriting for math signs (root, sum,
//! integral, brackets, …; GitHub #2: "teach your handwriting to the math model").
//!
//! The user picks a sign and writes it a few times into a field. Every stroke becomes an example in a working copy of the
//! user's `TemplateSet` (`kritzel_core::stroke_template`); "Fertig" hands the copy to the host as one settings change,
//! "Abbrechen" or Esc drops it. A switch teaches a stroke as a counter-example ("this is no root"). The field shows how
//! well the sign was already recognized before the new example was added, so the user sees the effect of the training.
//! Nothing here runs per frame beyond drawing the field; the examples are compared once per finished stroke.
use super::*;
use kritzel_core::stroke_template::{MAX_PER_LABEL, Sample, TemplateSet};

/// Height of the writing field; larger on the tablet, where a finger or the pen writes with bigger movements.
fn field_height() -> f32 {
    if cfg!(target_os = "android") {
        220.0
    } else {
        150.0
    }
}

pub(super) struct TeachDialog {
    /// One id for the whole life of the dialog: the writing field keeps its drag across frames.
    id: egui::Id,
    /// Where the writing field was drawn last (for tests and for clamping).
    field: Rect,
    /// Index into `geom::MATH_KINDS`.
    sign: usize,
    /// Working copy of the user's examples.
    set: TemplateSet,
    /// The stroke being written and the last finished one (shown faded).
    live: Vec<[f32; 2]>,
    last: Vec<[f32; 2]>,
    /// Teach the next strokes as "this is not the sign".
    negative: bool,
    /// Result line of the last stroke.
    note: Option<String>,
}

impl TeachDialog {
    pub(super) fn new(set: TemplateSet) -> Self {
        Self {
            id: egui::Id::unique("teach_dialog"),
            field: Rect::NOTHING,
            sign: 0,
            set,
            live: Vec::new(),
            last: Vec::new(),
            negative: false,
            note: None,
        }
    }

    fn label(&self) -> &'static str {
        kritzel_core::geom::MATH_KINDS[self.sign].0
    }

    /// A finished stroke becomes an example. The line says how well the examples taught so far already knew it.
    fn finish_stroke(&mut self) {
        let points = std::mem::take(&mut self.live);
        let Some(sample) = Sample::from_points(&points) else {
            self.note = Some(crate::i18n::t("Zu kurz, bitte grösser schreiben.").into());
            return;
        };
        let label = self.label();
        let known = self
            .set
            .rank(&sample)
            .into_iter()
            .find(|m| m.label == label)
            .map_or(0.0, |m| m.score);
        self.set.add(label, &sample, self.negative);
        self.last = points;
        self.note = Some(if self.negative {
            crate::i18n::t("Als Gegenbeispiel gelernt.").into()
        } else if known > 0.0 {
            crate::i18n::tx(&format!("Vorher erkannt zu {:.0} %", known * 100.0))
        } else {
            crate::i18n::t("Neu gelernt.").into()
        });
    }
}

impl Editor {
    /// Opens the dialog with the examples taught so far.
    pub(super) fn open_teach(&mut self) {
        self.teach = Some(TeachDialog::new((*self.templates).clone()));
    }

    /// The dialog (both views). Returns the settings change when the user confirms.
    pub(super) fn teach_dialog_ui(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        let mut dialog = self.teach.take()?;
        let mut done = false;
        let mut act = None;
        let icons = &mut self.text_icons;
        let modal = crate::material::card(ui.ctx(), th, dialog.id, 440.0, |ui| {
            crate::material::card_title(
                ui,
                th,
                "Zeichen anlernen",
                Some(
                    "Wähle ein Zeichen und schreibe es mehrmals ins Feld. So erkennt die App deine Handschrift.",
                ),
            );
            // One dropdown instead of twelve chips: the dialog must fit a tablet in landscape.
            let popup_id = ui.make_persistent_id("teach_sign");
            let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
            let current = kritzel_core::geom::MATH_KINDS[dialog.sign].1;
            let pick = crate::widgets::dropdown(ui, th, icons, current, open, 280.0);
            egui::Popup::menu(&pick)
                .id(popup_id)
                .app_menu()
                .frame(pointer::menu_frame(ui, th))
                .show(|ui| {
                    ui.set_min_width(220.0);
                    for (i, (_, name)) in kritzel_core::geom::MATH_KINDS.iter().enumerate() {
                        if pointer::menu_choice(ui, icons, th, name, dialog.sign == i).clicked() {
                            if dialog.sign != i {
                                dialog.sign = i;
                                dialog.live.clear();
                                dialog.last.clear();
                                dialog.note = None;
                            }
                            ui.close();
                        }
                    }
                });
            ui.add_space(4.0);
            writing_field(ui, th, &mut dialog);
            let (positives, negatives) = (
                dialog.set.positives(dialog.label()),
                dialog.set.negatives(dialog.label()),
            );
            let mut line = crate::i18n::tx(&format!("Beispiele: {positives} von {MAX_PER_LABEL}"));
            if negatives > 0 {
                line += " · ";
                line += &crate::i18n::tx(&format!("Gegenbeispiele: {negatives}"));
            }
            if let Some(note) = &dialog.note {
                line += &format!(" · {note}");
            }
            ui.label(
                egui::RichText::new(line)
                    .font(font(12.5, W::Regular))
                    .color(th.muted),
            );
            crate::widgets::switch_row(
                ui,
                th,
                &mut dialog.negative,
                "Als Gegenbeispiel lernen (das ist dieses Zeichen nicht)",
            );
            let label = dialog.label();
            let any = dialog.set.count(label) > 0;
            if crate::widgets::button(
                ui,
                th,
                icons,
                crate::widgets::Kind::Secondary,
                None,
                "Beispiele dieses Zeichens löschen",
                any,
            )
            .clicked()
            {
                dialog.set.forget(label);
                dialog.note = None;
            }
            ui.add_space(6.0);
            match crate::material::card_buttons(ui, th, Some("Abbrechen"), "Fertig", false) {
                Some(true) => {
                    act = Some(EdAction::MathTemplates(dialog.set.to_json()));
                    done = true;
                }
                Some(false) => done = true,
                None => {}
            }
        });
        if modal.should_close() {
            done = true;
        }
        if !done {
            self.teach = Some(dialog);
        }
        act
    }
}

/// The field the sign is written into: drag with pen, finger or mouse. A finished stroke becomes an example.
fn writing_field(ui: &mut Ui, th: &Theme, dialog: &mut TeachDialog) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), field_height()), Sense::drag());
    dialog.field = rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(12), th.surface2);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, th.line2),
        StrokeKind::Inside,
    );
    if dialog.live.is_empty() && dialog.last.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            crate::i18n::t("Hier schreiben"),
            font(13.0, W::Medium),
            th.muted,
        );
    }
    if response.drag_started() {
        dialog.live.clear();
    }
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let pos = rect.clamp(pos);
        let point = [pos.x, pos.y];
        if dialog
            .live
            .last()
            .is_none_or(|last| (last[0] - point[0]).hypot(last[1] - point[1]) >= 0.5)
        {
            dialog.live.push(point);
        }
    }
    if response.drag_stopped() {
        dialog.finish_stroke();
    }
    let line = |points: &[[f32; 2]], color| {
        if points.len() >= 2 {
            let pts: Vec<egui::Pos2> = points.iter().map(|p| pos2(p[0], p[1])).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(2.5, color)));
        }
    };
    line(&dialog.last, th.line2);
    line(&dialog.live, th.ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qa_render;

    fn editor() -> Editor {
        Editor::new(
            kritzel_core::KritzelFile::new(
                serde_json::from_value(serde_json::json!({
                    "id": "t", "title": "T", "pages": [{"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"}]
                }))
                .unwrap(),
            ),
            None,
        )
    }

    /// Runs frames of the open dialog; `events` of one frame each.
    fn frames(ed: &mut Editor, ctx: &egui::Context, th: &Theme, events: Vec<Vec<egui::Event>>) {
        for events in events {
            let frame = ctx.cumulative_pass_nr() as u32;
            let mut input = qa_render::input(900.0, 700.0, frame);
            input.events = events;
            let mut output = ctx.run_ui(input, |ui| {
                let _ = ed.teach_dialog_ui(ui, th);
            });
            // The deltas of fonts and icons are not drawn anywhere in this test.
            output.textures_delta.clear();
        }
    }

    fn press(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// A stroke written with the mouse into the field of the real dialog becomes an example, a stroke outside the
    /// field or one that is too short does not.
    #[test]
    fn writing_into_the_field_teaches_examples() {
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut ed = editor();
        ed.open_teach();
        frames(&mut ed, &ctx, &th, vec![vec![], vec![], vec![]]);
        let field = ed.teach.as_ref().unwrap().field;
        assert!(field.width() > 100.0 && field.height() > 100.0, "{field:?}");

        let at = |x: f32, y: f32| {
            pos2(
                field.left() + x * field.width(),
                field.top() + y * field.height(),
            )
        };
        let root = [(0.1, 0.5), (0.2, 0.45), (0.3, 0.9), (0.45, 0.1), (0.9, 0.1)];
        let mut path = vec![];
        for pair in root.windows(2) {
            for k in 0..6 {
                let f = k as f32 / 6.0;
                path.push(at(
                    pair[0].0 + (pair[1].0 - pair[0].0) * f,
                    pair[0].1 + (pair[1].1 - pair[0].1) * f,
                ));
            }
        }
        path.push(at(0.9, 0.1));
        let mut script = vec![
            vec![egui::Event::PointerMoved(path[0])],
            vec![press(path[0], true)],
        ];
        script.extend(path.iter().map(|p| vec![egui::Event::PointerMoved(*p)]));
        script.push(vec![press(*path.last().unwrap(), false)]);
        script.push(vec![]);
        frames(&mut ed, &ctx, &th, script);
        let dialog = ed.teach.as_ref().unwrap();
        assert_eq!(dialog.set.positives("ROOT"), 1, "note: {:?}", dialog.note);
        assert_eq!(dialog.set.negatives("ROOT"), 0);

        // A tiny scratch is refused with a hint, the set stays the same.
        let tiny = at(0.5, 0.5);
        let script = vec![
            vec![egui::Event::PointerMoved(tiny)],
            vec![press(tiny, true)],
            vec![egui::Event::PointerMoved(tiny + vec2(2.0, 0.0))],
            vec![press(tiny + vec2(2.0, 0.0), false)],
            vec![],
        ];
        frames(&mut ed, &ctx, &th, script);
        let dialog = ed.teach.as_ref().unwrap();
        assert_eq!(dialog.set.positives("ROOT"), 1);
    }

    #[test]
    fn counter_examples_and_forgetting_work_on_the_working_copy() {
        let mut dialog = TeachDialog::new(TemplateSet::new());
        let stroke = |dialog: &mut TeachDialog, negative: bool| {
            dialog.negative = negative;
            dialog.live = vec![[0.0, 10.0], [10.0, 40.0], [24.0, 0.0], [70.0, 0.0]];
            dialog.finish_stroke();
        };
        stroke(&mut dialog, false);
        stroke(&mut dialog, true);
        assert_eq!(
            (dialog.set.positives("ROOT"), dialog.set.negatives("ROOT")),
            (1, 1)
        );
        dialog.set.forget("ROOT");
        assert_eq!(dialog.set.count("ROOT"), 0);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod snapshot {
    use super::*;
    use crate::qa_render;

    /// Windowless picture of the dialog with two taught roots: `cargo test -p kritzel-desktop --lib
    /// teach_dialog_snapshot -- --ignored`, image `teach-dialog.png` in the directory of `qa_render`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn teach_dialog_snapshot() {
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut ed = Editor::new(
            kritzel_core::KritzelFile::new(
                serde_json::from_value(serde_json::json!({
                    "id": "t", "title": "T", "pages": [{"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"}]
                }))
                .unwrap(),
            ),
            None,
        );
        ed.open_teach();
        let dialog = ed.teach.as_mut().unwrap();
        let root = [
            [0.0, 10.0],
            [10.0, 9.0],
            [24.0, 40.0],
            [40.0, 0.0],
            [90.0, 0.0],
        ];
        for _ in 0..2 {
            dialog.live = root.to_vec();
            dialog.finish_stroke();
        }
        let (w, h) = (896.0, 576.0);
        let mut output = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            if frame == 1 {
                // The faded last stroke inside the field, as it stands after the first frame.
                let field = ed.teach.as_ref().unwrap().field;
                ed.teach.as_mut().unwrap().last = root
                    .iter()
                    .map(|p| {
                        [
                            field.left() + 40.0 + p[0] * 2.5,
                            field.top() + 30.0 + p[1] * 2.5,
                        ]
                    })
                    .collect();
            }
            let input = qa_render::input(w, h, frame);
            output = Some(ctx.run_ui(input, |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect(), CornerRadius::ZERO, th.bg);
                let _ = ed.teach_dialog_ui(ui, &th);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "teach-dialog");
    }
}
