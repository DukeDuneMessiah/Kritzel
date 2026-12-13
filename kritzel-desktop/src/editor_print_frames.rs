//! Output frames of the endless canvas with a print preview (user request 2026-11-19, F12): the frames that become
//! PDF pages lie over the canvas; a small panel chooses paper, orientation and size and lays the frames out again
//! (rule in the core, `kritzel_core::print_frames`). Frames are moved at their edge or number, resized at their
//! corners, removed with "×" and added with "+ Seite". Exporting an endless notebook opens this preview first;
//! "Exportieren …" in the panel then opens the export dialog.
//!
//! Inside a frame the pen keeps writing: only edge, number, "×" and corners belong to the frame. Frames are written
//! into `endless.json` on release, not while dragging. Nothing here runs while the preview is closed.

use super::*;
use kritzel_core::endless::Frame;
use kritzel_core::print_frames::{self, Fit, Layout, Paper};

/// Part of a frame that was grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Move,
    /// Corner 0 = top left, 1 = top right, 2 = bottom right, 3 = bottom left.
    Corner(u8),
}

struct FrameDrag {
    id: String,
    grip: Grip,
    from: (f64, f64),
    original: Frame,
    moved: bool,
}

pub(super) struct FrameEdit {
    pub(super) layout: Layout,
    /// Working copy of the frames (written on change).
    pub(super) frames: Vec<Frame>,
    drag: Option<FrameDrag>,
    /// Panel of the last frame (input there does not draw).
    pub(super) panel: Option<Rect>,
}

/// Screen size of the grips (edge band, corners, number, "×").
const GRIP: f32 = 9.0;
const BADGE: f32 = 22.0;

impl Editor {
    /// Open or close the preview of the output frames. Without stored frames they are laid out at once.
    pub(super) fn toggle_frame_edit(&mut self) {
        if self.frame_edit.is_some() {
            self.frame_edit = None;
            return;
        }
        if !self.is_endless_page() {
            self.pending_toast = Some("Ausgaberahmen gibt es nur auf der Endlosfläche.".into());
            return;
        }
        self.finish_text();
        self.sel.clear();
        let frames = self.endless_config().frames.clone();
        let layout = match print_frames::layout_of(&frames) {
            Some((paper, landscape)) => Layout {
                paper,
                landscape,
                fit: Fit::Width,
            },
            None => Layout::default(),
        };
        self.frame_edit = Some(FrameEdit {
            layout,
            frames,
            drag: None,
            panel: None,
        });
        if self
            .frame_edit
            .as_ref()
            .is_some_and(|e| e.frames.is_empty())
        {
            self.relayout_frames();
        }
        self.pending_toast = Some(
            "Seitenaufteilung: Rahmen am Rand oder an der Nummer verschieben, an den Ecken in der Grösse ändern."
                .into(),
        );
    }

    /// Lay the frames out again with the panel's settings.
    pub(super) fn relayout_frames(&mut self) {
        let Some(layout) = self.frame_edit.as_ref().map(|e| e.layout) else {
            return;
        };
        let frames = print_frames::auto_frames(self.elements(), layout);
        if frames.is_empty() {
            self.pending_toast = Some("Auf der Fläche ist noch nichts zum Drucken.".into());
        }
        self.store_frames(frames);
    }

    /// Write the frames into `endless.json` (one change for the next save).
    fn store_frames(&mut self, frames: Vec<Frame>) {
        let id = self.page_ref().id.clone();
        let mut config = self.endless_config().clone();
        if config.frames == frames {
            if let Some(edit) = &mut self.frame_edit {
                edit.frames = frames;
            }
            return;
        }
        config.frames = frames.clone();
        match self.file.set_endless(&id, config) {
            Ok(()) => {
                self.endless_config = None;
                self.endless_edge = None;
                self.dirty = true;
                if let Some(edit) = &mut self.frame_edit {
                    edit.frames = frames;
                }
            }
            Err(error) => self.pending_toast = Some(error),
        }
    }

    /// Frames as currently shown: the working copy while editing, otherwise the stored ones if switched visible.
    fn shown_frames(&mut self) -> Option<Vec<Frame>> {
        if let Some(edit) = &self.frame_edit {
            return Some(edit.frames.clone());
        }
        let config = self.endless_config();
        config.show.then(|| config.frames.clone())
    }

    /// Hit test on the grips of a frame (page coordinates). Returns the frame id and the grip, or `Delete`.
    fn frame_grip_at(&self, x: f64, y: f64, touch: bool) -> Option<(String, Option<Grip>)> {
        let edit = self.frame_edit.as_ref()?;
        let zoom = self.zoom.max(0.01) as f64;
        let tol = (if touch { 2.2 } else { 1.0 }) * GRIP as f64 / zoom;
        let badge = BADGE as f64 / zoom;
        for frame in edit.frames.iter().rev() {
            let b = frame.bounds();
            let corners = [(b.l, b.t), (b.r, b.t), (b.r, b.b), (b.l, b.b)];
            for (i, (cx, cy)) in corners.into_iter().enumerate() {
                if (x - cx).abs() <= tol && (y - cy).abs() <= tol {
                    return Some((frame.id.clone(), Some(Grip::Corner(i as u8))));
                }
            }
            // "×" right of the number.
            let cross_l = b.l + badge + 4.0 / zoom;
            if x >= cross_l && x <= cross_l + badge && y >= b.t && y <= b.t + badge {
                return Some((frame.id.clone(), None));
            }
            let on_badge = x >= b.l && x <= b.l + badge && y >= b.t && y <= b.t + badge;
            let near_edge = x >= b.l - tol
                && x <= b.r + tol
                && y >= b.t - tol
                && y <= b.b + tol
                && ((x - b.l).abs() <= tol
                    || (x - b.r).abs() <= tol
                    || (y - b.t).abs() <= tol
                    || (y - b.b).abs() <= tol);
            if on_badge || near_edge {
                return Some((frame.id.clone(), Some(Grip::Move)));
            }
        }
        None
    }

    /// Pointer down while the preview is open: grab a frame or delete it. `false`: not on a frame, the pen writes.
    pub(super) fn frame_edit_down(&mut self, src: Source, x: f32, y: f32) -> bool {
        if self.frame_edit.is_none() {
            return false;
        }
        let (x, y) = (x as f64, y as f64);
        let Some((id, grip)) = self.frame_grip_at(x, y, src == Source::Touch) else {
            return false;
        };
        let Some(edit) = self.frame_edit.as_mut() else {
            return false;
        };
        let Some(original) = edit.frames.iter().find(|f| f.id == id).cloned() else {
            return false;
        };
        match grip {
            None => {
                let mut frames = edit.frames.clone();
                frames.retain(|f| f.id != id);
                print_frames::renumber(&mut frames);
                self.store_frames(frames);
            }
            Some(grip) => {
                edit.drag = Some(FrameDrag {
                    id,
                    grip,
                    from: (x, y),
                    original,
                    moved: false,
                });
            }
        }
        true
    }

    /// Dragging a frame; `true` while one is dragged.
    pub(super) fn frame_edit_move(&mut self, x: f32, y: f32) -> bool {
        let Some(edit) = self.frame_edit.as_mut() else {
            return false;
        };
        let Some(drag) = edit.drag.as_mut() else {
            return false;
        };
        let (dx, dy) = (x as f64 - drag.from.0, y as f64 - drag.from.1);
        drag.moved |= dx != 0.0 || dy != 0.0;
        let o = &drag.original;
        let min = print_frames::MIN_SIDE;
        let next = match drag.grip {
            Grip::Move => (o.x + dx, o.y + dy, o.w, o.h),
            Grip::Corner(corner) => {
                let (mut l, mut t, mut r, mut b) = (o.x, o.y, o.x + o.w, o.y + o.h);
                match corner {
                    0 => (l, t) = ((l + dx).min(r - min), (t + dy).min(b - min)),
                    1 => (r, t) = ((r + dx).max(l + min), (t + dy).min(b - min)),
                    2 => (r, b) = ((r + dx).max(l + min), (b + dy).max(t + min)),
                    _ => (l, b) = ((l + dx).min(r - min), (b + dy).max(t + min)),
                }
                (l, t, r - l, b - t)
            }
        };
        let id = drag.id.clone();
        if let Some(frame) = edit.frames.iter_mut().find(|f| f.id == id) {
            (frame.x, frame.y, frame.w, frame.h) = next;
        }
        true
    }

    /// Release: write the moved frame. `true` if a frame was being dragged.
    pub(super) fn frame_edit_up(&mut self) -> bool {
        let Some(drag) = self.frame_edit.as_mut().and_then(|e| e.drag.take()) else {
            return false;
        };
        if drag.moved {
            let frames = self.frame_edit.as_ref().map(|e| e.frames.clone());
            if let Some(frames) = frames {
                self.store_frames(frames);
            }
        }
        true
    }

    /// Draw the frames over the canvas: as a thin outline when only switched visible, as a preview with numbers,
    /// paper, "×" and corner handles while editing. A handful of rectangles per frame, nothing that grows with the
    /// notebook.
    pub(super) fn paint_endless_frames(&mut self, painter: &egui::Painter, cx: &CanvasFrame) {
        let Some(frames) = self.shown_frames() else {
            return;
        };
        let editing = self.frame_edit.is_some();
        let color = Color32::from_rgb(64, 111, 180);
        for frame in &frames {
            let bounds = frame.bounds();
            let rect = Rect::from_min_max(
                cx.view.to_screen(bounds.l as f32, bounds.t as f32),
                cx.view.to_screen(bounds.r as f32, bounds.b as f32),
            );
            if !cx.rect.intersects(rect.expand(BADGE)) {
                continue;
            }
            if !editing {
                painter.rect_stroke(
                    rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, color),
                    StrokeKind::Inside,
                );
                painter.text(
                    rect.min + vec2(6.0, 4.0),
                    Align2::LEFT_TOP,
                    format!("{}", frame.n),
                    font(12.0, W::Medium),
                    color,
                );
                continue;
            }
            painter.rect(
                rect,
                CornerRadius::ZERO,
                color.gamma_multiply(0.05),
                Stroke::new(1.6, color),
                StrokeKind::Middle,
            );
            // The part of the paper that stays empty (frame shorter than the paper) as a dashed continuation.
            let (pw, ph) = print_frames::paper_of(frame);
            let area = print_frames::print_area(&bounds, (pw, ph));
            if area.b > bounds.b + 1.0 {
                let bottom = cx.view.to_screen(area.r as f32, area.b as f32);
                let paper =
                    Rect::from_min_max(cx.view.to_screen(area.l as f32, bounds.b as f32), bottom);
                for segment in dashes(paper.left_bottom(), paper.right_bottom())
                    .into_iter()
                    .chain(dashes(paper.left_top(), paper.left_bottom()))
                    .chain(dashes(paper.right_top(), paper.right_bottom()))
                {
                    painter.line_segment(segment, Stroke::new(1.0, color.gamma_multiply(0.5)));
                }
            }
            let badge = Rect::from_min_size(rect.min, vec2(BADGE, BADGE));
            painter.rect_filled(
                badge,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 0,
                    se: 6,
                },
                color,
            );
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                format!("{}", frame.n),
                font(12.0, W::Semi),
                Color32::WHITE,
            );
            let cross = Rect::from_min_size(rect.min + vec2(BADGE + 4.0, 0.0), vec2(BADGE, BADGE));
            painter.rect_filled(cross, CornerRadius::same(6), color.gamma_multiply(0.15));
            painter.text(
                cross.center(),
                Align2::CENTER_CENTER,
                "×",
                font(15.0, W::Semi),
                color,
            );
            let label = frame
                .fmt
                .as_deref()
                .and_then(print_frames::Layout::parse_fmt)
                .map(|(paper, landscape)| {
                    Layout {
                        paper,
                        landscape,
                        fit: Fit::Width,
                    }
                    .describe()
                })
                .unwrap_or_else(|| "A4 hoch".into());
            painter.text(
                cross.right_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                crate::i18n::tx(&label),
                font(11.0, W::Medium),
                color,
            );
            for corner in [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
            ] {
                let handle = Rect::from_center_size(corner, vec2(9.0, 9.0));
                painter.rect(
                    handle,
                    CornerRadius::same(2),
                    Color32::WHITE,
                    Stroke::new(1.5, color),
                    StrokeKind::Inside,
                );
            }
        }
    }

    /// Panel of the preview at the top of the canvas. Returns an action (export, message).
    pub(super) fn frame_panel_ui(&mut self, ui: &Ui, canvas: Rect, th: &Theme) -> Option<EdAction> {
        let edit = self.frame_edit.as_ref()?;
        if !self.is_endless_page() {
            self.frame_edit = None;
            return None;
        }
        let mut layout = edit.layout;
        let count = edit.frames.len();
        let mut relayout = false;
        let mut add = false;
        let mut close = false;
        let mut export = false;
        let area = egui::Area::new(ui.scope_id().with("frame_panel"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(canvas.center().x, canvas.top() + 10.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                super::pointer::menu_frame(ui, th)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_max_width((canvas.width() - 32.0).max(280.0));
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Seitenaufteilung"))
                                    .font(font(14.0, W::Semi))
                                    .color(th.ink),
                            );
                            ui.label(
                                egui::RichText::new(match count {
                                    0 => crate::i18n::t("keine Seite").to_string(),
                                    1 => crate::i18n::t("1 Seite").to_string(),
                                    n => crate::i18n::trs(format!("{n} Seiten")),
                                })
                                .font(font(12.5, W::Regular))
                                .color(th.muted),
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            for paper in Paper::ALL {
                                if ui
                                    .selectable_label(layout.paper == paper, crate::i18n::tx(paper.label()))
                                    .clicked()
                                    && layout.paper != paper
                                {
                                    layout.paper = paper;
                                    relayout = true;
                                }
                            }
                            ui.separator();
                            for (landscape, label) in [(false, "Hoch"), (true, "Quer")] {
                                if ui
                                    .selectable_label(layout.landscape == landscape, crate::i18n::tx(label))
                                    .clicked()
                                    && layout.landscape != landscape
                                {
                                    layout.landscape = landscape;
                                    relayout = true;
                                }
                            }
                            ui.separator();
                            for fit in Fit::ALL {
                                let tip = match fit {
                                    Fit::Width => "So breit wie das Papier, so viele Seiten nach unten wie nötig",
                                    Fit::Actual => "Wie auf dem Bildschirm bei 100 %; breiter Inhalt auf Seiten nebeneinander",
                                    Fit::OnePage => "Alles verkleinert auf ein Blatt",
                                };
                                if ui
                                    .selectable_label(layout.fit == fit, crate::i18n::tx(fit.label()))
                                    .on_hover_text(crate::i18n::tx(tip))
                                    .clicked()
                                    && layout.fit != fit
                                {
                                    layout.fit = fit;
                                    relayout = true;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .button(crate::i18n::t("Neu anordnen"))
                                .on_hover_text(crate::i18n::t("Rahmen nach den Einstellungen neu verteilen, Umbrüche zwischen den Zeilen"))
                                .clicked()
                            {
                                relayout = true;
                            }
                            if ui
                                .button(crate::i18n::t("+ Seite"))
                                .on_hover_text(crate::i18n::t("Einen Rahmen in Originalgrösse in der Mitte des Fensters"))
                                .clicked()
                            {
                                add = true;
                            }
                            ui.add_space(8.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(crate::i18n::t("Exportieren …")).color(th.onacc),
                                    )
                                    .fill(th.acc),
                                )
                                .clicked()
                            {
                                export = true;
                            }
                            if ui.button(crate::i18n::t("Fertig")).clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if let Some(edit) = &mut self.frame_edit {
            edit.panel = Some(area.response.rect);
            edit.layout = layout;
        }
        if relayout {
            self.relayout_frames();
        }
        if add {
            let (x, y) = self.view(canvas).to_page(canvas.center());
            let frames = self
                .frame_edit
                .as_ref()
                .map(|e| e.frames.clone())
                .unwrap_or_default();
            let mut next = frames.clone();
            next.push(print_frames::new_frame(&frames, layout, x as f64, y as f64));
            self.store_frames(next);
        }
        if close || (ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.sel.is_empty()) {
            self.frame_edit = None;
        }
        if export {
            self.frame_edit = None;
            self.export_confirmed = true;
            return Some(EdAction::ExportPdf);
        }
        self.pending_toast.take().map(EdAction::Toast)
    }

    /// Exporting an endless notebook first shows the page layout as a preview (user request 2026-11-19);
    /// "Exportieren …" in it then opens the export dialog.
    pub(super) fn route_export(&mut self, act: Option<EdAction>) -> Option<EdAction> {
        if !matches!(act, Some(EdAction::ExportPdf)) {
            return act;
        }
        if std::mem::take(&mut self.export_confirmed)
            || self.frame_edit.is_some()
            || !self.file.meta.pages.iter().any(|p| p.endless == Some(true))
            || !self.is_endless_page()
        {
            return act;
        }
        self.toggle_frame_edit();
        self.pending_toast = None;
        Some(EdAction::Toast(
            "Vorschau der Druckseiten: Papier und Grösse wählen, Rahmen anpassen, dann „Exportieren …“."
                .into(),
        ))
    }
}

/// Dashed line as segments of 6 points with gaps of 4.
fn dashes(a: Pos2, b: Pos2) -> Vec<[Pos2; 2]> {
    let length = (b - a).length();
    if length <= 0.0 {
        return Vec::new();
    }
    let dir = (b - a) / length;
    let mut out = Vec::new();
    let mut s = 0.0;
    while s < length {
        let e = (s + 6.0).min(length);
        out.push([a + dir * s, a + dir * e]);
        s += 10.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endless_editor() -> Editor {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(kritzel_core::KritzelFile::new(meta), None);
        let lines: Vec<Element> = (0..60)
            .map(|i| {
                let y = 100.0 + i as f64 * 40.0;
                serde_json::from_value(serde_json::json!({
                    "t":"s","id":format!("l{i}"),"pen":"BALLPOINT","c":-16777216,"w":2,
                    "p":[100.0, y, 0.5, 600.0, y + 30.0, 0.5]
                }))
                .unwrap()
            })
            .collect();
        ed.file.pages.entry("ep".into()).or_default().elements = lines;
        ed
    }

    /// Endless canvas with three hand-placed "slides": a title, a sketch far to the right and a summary below.
    fn framed_editor() -> Editor {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-praesentation", "title": "Beispiel: Präsentation",
            "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(kritzel_core::KritzelFile::new(meta), None);
        let el = |v: serde_json::Value| -> Element { serde_json::from_value(v).unwrap() };
        let mut elements = vec![
            el(
                serde_json::json!({"t":"x","id":"t1","text":"Wasserkreislauf","x":120,"y":120,"size":44,"c":-14540254}),
            ),
            el(
                serde_json::json!({"t":"x","id":"t1b","text":"Pfeiltasten oder ‹ › blättern von Rahmen zu Rahmen","x":120,"y":200,"size":18,"c":-10066330}),
            ),
            el(
                serde_json::json!({"t":"f","id":"sonne","k":"ELLIPSE","pen":"BALLPOINT","c":-26368,"w":4,"p":[1700,120,1820,120,1700,240]}),
            ),
            el(
                serde_json::json!({"t":"f","id":"wolke","k":"ELLIPSE","pen":"BALLPOINT","c":-12627531,"w":4,"p":[1950,180,2200,180,1950,280]}),
            ),
            el(
                serde_json::json!({"t":"x","id":"t2","text":"Verdunstung → Wolken → Regen","x":1680,"y":660,"size":22,"c":-14540254}),
            ),
            el(
                serde_json::json!({"t":"x","id":"t3","text":"Zusammenfassung","x":620,"y":1320,"size":34,"c":-14540254}),
            ),
            el(
                serde_json::json!({"t":"x","id":"t3b","text":"1. Sonne erwärmt das Meer\n2. Dampf steigt auf und kühlt ab\n3. Regen fällt zurück","x":620,"y":1400,"size":20,"c":-12303292}),
            ),
        ];
        // Handwritten wave under the title.
        let wave: Vec<f64> = (0..40)
            .flat_map(|i| {
                let x = 120.0 + f64::from(i) * 15.0;
                [x, 280.0 + (f64::from(i) * 0.6).sin() * 12.0, 0.5]
            })
            .collect();
        elements.push(el(serde_json::json!({"t":"s","id":"welle","pen":"BALLPOINT","c":-14575885,"w":3,"p":wave})));
        // The sea on the second slide.
        let sea: Vec<f64> = (0..41)
            .flat_map(|i| {
                let x = 1650.0 + f64::from(i) * 15.0;
                [x, 560.0 + (f64::from(i) * 0.8).sin() * 14.0, 0.5]
            })
            .collect();
        elements.push(el(
            serde_json::json!({"t":"s","id":"meer","pen":"BALLPOINT","c":-14575885,"w":5,"p":sea}),
        ));
        *ed.elements_mut() = elements;
        let frame = |n: f64, x: f64, y: f64, w: f64, h: f64| -> Frame {
            serde_json::from_value(serde_json::json!({
                "id": format!("r{n}"), "x": x, "y": y, "w": w, "h": h, "n": n, "fmt": "A4q"
            }))
            .unwrap()
        };
        ed.store_frames(vec![
            frame(1.0, 60.0, 40.0, 842.0, 595.0),
            frame(2.0, 1580.0, 60.0, 760.0, 680.0),
            frame(3.0, 560.0, 1240.0, 842.0, 595.0),
        ]);
        ed
    }

    fn present_frame(
        ed: &mut Editor,
        ctx: &egui::Context,
        frame: u32,
        keys: &[egui::Key],
    ) -> egui::FullOutput {
        let mut input = crate::qa_render::input(1024.0, 640.0, frame);
        for key in keys {
            input.events.push(egui::Event::Key {
                key: *key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            });
        }
        let mut icons = crate::icons::Icons::default();
        ctx.run_ui(input, |ui| {
            ed.editor_ui(
                ui,
                &Theme::LIGHT,
                &mut icons,
                &PenFrame {
                    samples: vec![],
                    near: false,
                },
                false,
            );
        })
    }

    /// Presenting an endless canvas with output frames shows them one by one (GitHub #2, "Prezi"-like).
    #[test]
    fn presenting_an_endless_canvas_moves_from_frame_to_frame() {
        let mut ed = framed_editor();
        let slides = print_frames::slides(&ed.endless_config().frames);
        assert!(
            slides.len() >= 2,
            "the example content needs several frames"
        );
        ed.start_presentation();
        let ctx = egui::Context::default();
        present_frame(&mut ed, &ctx, 0, &[]).textures_delta.clear();
        let canvas = ed.canvas_rect.expect("canvas drawn");
        let size = [f64::from(canvas.width()), f64::from(canvas.height())];
        let camera = |ed: &Editor| {
            (
                f64::from(ed.zoom),
                [f64::from(ed.offset.x), f64::from(ed.offset.y)],
            )
        };
        let near = |a: print_frames::Camera, b: print_frames::Camera| {
            (a.0 - b.0).abs() < 1e-3
                && (a.1[0] - b.1[0]).abs() < 0.5
                && (a.1[1] - b.1[1]).abs() < 0.5
        };
        assert!(near(
            camera(&ed),
            print_frames::frame_camera(&slides[0], size, 24.0)
        ));
        present_frame(&mut ed, &ctx, 1, &[egui::Key::ArrowRight])
            .textures_delta
            .clear();
        // Finish the move at once.
        if let Some(p) = &mut ed.presentation
            && let Some((_, since)) = &mut p.moving
        {
            *since -= std::time::Duration::from_secs(2);
        }
        present_frame(&mut ed, &ctx, 2, &[]).textures_delta.clear();
        assert!(near(
            camera(&ed),
            print_frames::frame_camera(&slides[1], size, 24.0)
        ));
        // Back with the left arrow; a paper notebook keeps the old presentation.
        present_frame(&mut ed, &ctx, 3, &[egui::Key::ArrowLeft])
            .textures_delta
            .clear();
        assert_eq!(ed.presentation.as_ref().map(|p| p.slide), Some(0));
    }

    /// Picture of a presentation half-way between two frames: `cargo test -p kritzel-desktop --lib
    /// presentation_slides_snapshot -- --ignored`, `target/onenote-qa/praesentation-rahmen*.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn presentation_slides_snapshot() {
        let mut ed = framed_editor();
        ed.start_presentation();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut output = None;
        for (frame, name) in [
            (0, ""),
            (1, ""),
            (2, ""),
            (3, "praesentation-rahmen"),
            (4, ""),
            (5, ""),
            (6, "praesentation-rahmen-weg"),
        ] {
            if let Some(out) = output.as_mut() {
                crate::qa_render::upload(out);
            }
            let keys: &[egui::Key] = if frame == 4 {
                &[egui::Key::ArrowRight]
            } else {
                &[]
            };
            if frame == 6
                && let Some(p) = &mut ed.presentation
                && let Some((_, since)) = &mut p.moving
            {
                // Half-way through the move.
                *since = web_time::Instant::now() - std::time::Duration::from_millis(375);
            }
            if frame == 5 || frame == 6 {
                ed.invalidate_shapes();
            }
            let out = present_frame(&mut ed, &ctx, frame, keys);
            if name.is_empty() {
                output = Some(out);
            } else {
                crate::qa_render::save(&ctx, out, 1024.0, 640.0, name);
                output = None;
            }
        }
    }

    /// Example notebook for the presentation of an endless canvas: `cargo test -p kritzel-desktop --lib
    /// example_notebook_presentation -- --ignored`, written to `claude/beispiele/praesentation/`.
    #[test]
    #[ignore = "Schreibt das Beispielheft ins Repo"]
    fn example_notebook_presentation() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/praesentation");
        std::fs::create_dir_all(&dir).unwrap();
        let ed = framed_editor();
        let path = dir.join("Beispiel Präsentation.kritzel");
        kritzel_core::storage::save_archive(&ed.file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        assert_eq!(back.endless_data().unwrap().export_frames("ep").len(), 3);
    }

    #[test]
    fn exporting_an_endless_notebook_shows_the_page_preview_first() {
        let mut ed = endless_editor();
        let act = ed.route_export(Some(EdAction::ExportPdf));
        assert!(
            matches!(act, Some(EdAction::Toast(_))),
            "zuerst die Vorschau"
        );
        let edit = ed.frame_edit.as_ref().expect("Vorschau offen");
        assert!(edit.frames.len() >= 2);
        // The frames are stored and become the PDF pages.
        assert_eq!(ed.export_slices().len(), edit.frames.len());
        assert!(ed.dirty);
        // "Exportieren …" in the panel goes on to the dialog.
        ed.frame_edit = None;
        ed.export_confirmed = true;
        assert!(matches!(
            ed.route_export(Some(EdAction::ExportPdf)),
            Some(EdAction::ExportPdf)
        ));
        // Paper notebooks go straight to the dialog.
        let mut paper = super::super::test_util::editor_pages(1, Tool::Hand);
        assert!(matches!(
            paper.route_export(Some(EdAction::ExportPdf)),
            Some(EdAction::ExportPdf)
        ));
        assert!(paper.frame_edit.is_none());
    }

    #[test]
    fn frames_move_at_the_edge_resize_at_corners_and_delete_with_the_cross() {
        let mut ed = endless_editor();
        ed.zoom = 1.0;
        ed.toggle_frame_edit();
        let first = ed.frame_edit.as_ref().unwrap().frames[0].clone();
        let count = ed.frame_edit.as_ref().unwrap().frames.len();
        // Inside the frame the pen writes.
        let (cx, cy) = (first.x + first.w / 2.0, first.y + first.h / 2.0);
        assert!(!ed.frame_edit_down(Source::Stift, cx as f32, cy as f32));
        // Edge: move.
        let (ex, ey) = ((first.x + first.w / 2.0) as f32, first.y as f32);
        assert!(ed.frame_edit_down(Source::Maus, ex, ey));
        assert!(ed.frame_edit_move(ex + 50.0, ey + 20.0));
        assert!(ed.frame_edit_up());
        let moved = ed.endless_config().frames[0].clone();
        assert!((moved.x - first.x - 50.0).abs() < 1e-6 && (moved.y - first.y - 20.0).abs() < 1e-6);
        // Bottom right corner: larger.
        let (rx, ry) = ((moved.x + moved.w) as f32, (moved.y + moved.h) as f32);
        assert!(ed.frame_edit_down(Source::Maus, rx, ry));
        ed.frame_edit_move(rx + 100.0, ry + 100.0);
        ed.frame_edit_up();
        let grown = ed.endless_config().frames[0].clone();
        assert!((grown.w - moved.w - 100.0).abs() < 1e-6);
        // Cross right of the number: removes the frame, the others are renumbered.
        let (kx, ky) = (
            (grown.x + (BADGE + 4.0 + BADGE / 2.0) as f64) as f32,
            (grown.y + 5.0) as f32,
        );
        assert!(ed.frame_edit_down(Source::Maus, kx, ky));
        let frames = ed.endless_config().frames.clone();
        assert_eq!(frames.len(), count - 1);
        assert_eq!(frames[0].n, 1.0);
        // Changing the paper lays them out again.
        ed.frame_edit.as_mut().unwrap().layout.landscape = true;
        ed.relayout_frames();
        assert!(
            ed.endless_config()
                .frames
                .iter()
                .all(|f| f.fmt.as_deref() == Some("A4q"))
        );
    }

    /// Example notebook "Ausgaberahmen": an endless surface with lines, a drawing on the side and stored frames
    /// (A4 portrait, fitted to the width). `cargo test -p kritzel-desktop --lib example_notebook_print_frames --
    /// --ignored`, written to `claude/beispiele/ausgaberahmen/`.
    #[test]
    #[ignore = "Schreibt das Beispielheft ins Repo"]
    fn example_notebook_print_frames() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/ausgaberahmen");
        std::fs::create_dir_all(&dir).unwrap();
        let mut ed = endless_editor();
        ed.file.meta.id = "beispiel-ausgaberahmen".into();
        ed.file.meta.title = "Beispiel: Ausgaberahmen".into();
        let mut elements = ed.elements().to_vec();
        elements.push(
            serde_json::from_value(serde_json::json!({
                "t":"x","id":"titel","text":"Ausgaberahmen: Teilen › Als PDF exportieren zeigt zuerst die Druckseiten",
                "x":100,"y":40,"size":18,"c":-14540254
            }))
            .unwrap(),
        );
        elements.push(
            serde_json::from_value(serde_json::json!({
                "t":"f","id":"skizze","k":"ELLIPSE","pen":"BALLPOINT","c":-14575885,"w":2,
                "p":[900,500,1100,500,900,660]
            }))
            .unwrap(),
        );
        *ed.elements_mut() = elements;
        ed.toggle_frame_edit();
        ed.relayout_frames();
        let path = dir.join("Beispiel Ausgaberahmen.kritzel");
        kritzel_core::storage::save_archive(&ed.file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        assert!(!back.endless_data().unwrap().export_frames("ep").is_empty());
    }
}
