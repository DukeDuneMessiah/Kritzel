//! The shared UI schedules the Android hold timer and takes over the recognized shapes.
use super::*;
use kritzel_core::shape_recognition::Recognition;

/// How long the "keep handwriting" offer stays after a held stroke became a shape.
const KEEP_INK_MS: i64 = 4000;
/// The progress ring only appears once the pen has rested this long (a short pause stays invisible).
const RING_AFTER_MS: u64 = 150;

/// The original ink of a stroke that was turned into a shape, so one tap restores the handwriting.
pub(super) struct KeepInk {
    points: Vec<f64>,
    /// Undo depth right after the shape was committed: only valid while nothing else was done.
    undo_len: usize,
    until: i64,
}

impl Editor {
    pub(super) fn cancel_shape_hold(&mut self) {
        self.shape_hold.cancel();
        self.held_shapes.clear();
        self.hold_scene = None;
        self.hold_point = None;
        self.hold_adjustment = None;
        self.hold_ring = None;
    }

    pub(super) fn tick_shape_hold(&mut self, ctx: &egui::Context, now: u64) {
        if !self.shape_recognition || self.live.is_none() {
            self.cancel_shape_hold();
            return;
        }
        self.hold_ring = None;
        if self.shape_hold.deadline().is_none() {
            return;
        }
        if let Some(result) = self
            .shape_hold
            .tick(now, self.live.as_deref().unwrap_or_default())
        {
            // In math mode the math check comes before shape recognition (otherwise a fraction bar would become a line
            // and a root straight lines). Only the math signs (integral, sum, root) are still created by holding.
            if self.math_mode
                && !result.shapes().iter().all(|shape| {
                    kritzel_core::geom::is_math_shape(shape.kind)
                        && !(self.math.no_brackets
                            && ["PAREN", "BRACKET", "BRACE", "ABS"]
                                .iter()
                                .any(|name| shape.kind.starts_with(name)))
                })
            {
                self.cancel_shape_hold();
                return;
            }
            let scene = (self.snap_enabled
                && matches!(&result, Recognition::Shape(shape) if shape.kind != "ARROW"))
            .then(|| self.with_snap_grid(kritzel_core::snap::Scene::new(self.elements())));
            // Width like the stroke just drawn (`finish_live_stroke`), without page scale: otherwise the shape gets
            // several times thicker than the chosen pen on wide pages (PDF slides) (user report, 2026-11-16).
            let width = self.width();
            self.held_shapes = result
                .shapes()
                .iter()
                .map(|shape| {
                    let ctrl = scene
                        .as_ref()
                        .and_then(|scene| {
                            scene
                                .refine(
                                    shape.kind,
                                    &shape.points,
                                    self.snap_radius_at(16.0),
                                    None,
                                    1,
                                    true,
                                )
                                .ok()
                        })
                        .unwrap_or_else(|| shape.points.clone());
                    shape.as_element(ctrl, self.pen_name(), self.color() as i32 as i64, width)
                })
                .collect();
            // Straight lines, also with corners, connect to components and wires.
            self.hold_scene = (self.snap_enabled
                && result.shapes().iter().all(|shape| shape.kind == "LINE"))
            .then(|| self.with_snap_grid(kritzel_core::snap::Scene::new(self.elements())));
            self.connect_held_lines();
            self.hold_adjustment = self
                .hold_point
                .and_then(|point| {
                    kritzel_core::shape_hold::Adjustment::new(
                        &self.held_shapes,
                        point,
                        self.zoom as f64,
                    )
                })
                .map(|adjustment| {
                    (
                        adjustment.with_magnet(self.snap_enabled),
                        self.held_shapes.clone(),
                    )
                });
            self.wet_mesh.clear();
            self.wet_layer.reset();
            self.marker_layer.reset();
        }
        if let Some(deadline) = self.shape_hold.deadline() {
            let mut wait = deadline.saturating_sub(now);
            // Progress ring while the pen rests: only a cheap overlay, repainted at a low rate.
            if let (Some((start, end)), Some((x, y))) = (self.shape_hold.wait(), self.hold_point) {
                let elapsed = now.saturating_sub(start);
                if elapsed >= RING_AFTER_MS && self.held_shapes.is_empty() {
                    let progress = elapsed as f32 / end.saturating_sub(start).max(1) as f32;
                    self.hold_ring = Some((x, y, progress.min(1.0)));
                    wait = wait.min(50);
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(wait));
        }
    }

    /// Thin ring around the pen tip that fills while a resting stroke is about to become a shape.
    pub(super) fn paint_hold_ring(
        &self,
        painter: &egui::Painter,
        to_screen: &impl Fn(f32, f32) -> Pos2,
    ) {
        let Some((x, y, progress)) = self.hold_ring else {
            return;
        };
        let at = to_screen(x as f32, y as f32);
        let color = Color32::from_rgb(255, 64, 129);
        painter.circle_stroke(at, 14.0, Stroke::new(1.0, color.gamma_multiply(0.25)));
        let steps = (progress * 24.0).ceil().max(1.0) as usize;
        let arc: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2
                    + std::f32::consts::TAU * progress * i as f32 / steps as f32;
                at + vec2(a.cos(), a.sin()) * 14.0
            })
            .collect();
        painter.add(Shape::line(arc, Stroke::new(2.5, color)));
    }

    /// "Keep handwriting" chip after a stroke became a shape. One tap undoes the shape and restores the ink.
    pub(super) fn show_keep_ink(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(keep) = &self.keep_ink else { return };
        if now_ms() > keep.until || self.undo.len() != keep.undo_len || self.live.is_some() {
            self.keep_ink = None;
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        // 48 dp target on the tablet, compact on the PC.
        let height = if cfg!(target_os = "android") {
            48.0
        } else {
            34.0
        };
        let mut clicked = false;
        egui::Area::new(ui.scope_id().with("keep_ink_chip"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(rect.center().x - 80.0, rect.bottom() - height - 24.0))
            .show(ui.ctx(), |ui| {
                let button = egui::Button::new(
                    egui::RichText::new(crate::i18n::t("↶ Handschrift behalten")).size(14.0),
                )
                .min_size(vec2(160.0, height))
                .corner_radius(height / 2.0);
                clicked = ui.add(button).clicked();
            });
        if clicked {
            self.restore_ink();
        }
    }

    /// Undo the held shape and put the handwriting back in its place.
    pub(super) fn restore_ink(&mut self) {
        if let Some(keep) = self.keep_ink.take() {
            self.do_undo();
            self.no_wire = true;
            self.finish_live_stroke(keep.points, kritzel_core::tip_gestures::TapResult::None);
            self.no_wire = false;
        }
    }

    pub(super) fn adjust_held_shapes(&mut self, x: f64, y: f64) {
        if let Some((adjustment, originals)) = &mut self.hold_adjustment
            && let Ok(preview) = adjustment.preview(originals, (x, y))
        {
            self.held_shapes = preview;
            self.connect_held_lines();
        }
    }

    /// Connects the held line (or chain of lines) to connection points and wires nearby.
    fn connect_held_lines(&mut self) {
        let radius = self.snap_radius_at(16.0);
        let Some(scene) = &self.hold_scene else {
            return;
        };
        let mut chain: Vec<[f64; 2]> = Vec::new();
        for element in &self.held_shapes {
            let Element::Shape(line) = element else {
                return;
            };
            let [x0, y0, x1, y1] = line.p[..] else {
                return;
            };
            match chain.last() {
                None => chain.push([x0, y0]),
                // Only a connected chain is one wire.
                Some(last) if (last[0] - x0).hypot(last[1] - y0) > 1.0 => return,
                Some(_) => {}
            }
            chain.push([x1, y1]);
        }
        if !scene.connect_wire(&mut chain, radius) {
            return;
        }
        for (element, ends) in self.held_shapes.iter_mut().zip(chain.windows(2)) {
            if let Element::Shape(line) = element {
                line.p = vec![ends[0][0], ends[0][1], ends[1][0], ends[1][1]];
            }
        }
    }

    /// `ink` is the stroke as drawn; it is kept briefly so the shape can be turned back into handwriting.
    pub(super) fn commit_held_shapes(&mut self, ink: Vec<f64>) {
        self.commit_held_shapes_inner();
        self.offer_ink(ink);
    }

    /// Offers "keep handwriting" for the stroke that just turned into something else (one undo step).
    pub(super) fn offer_ink(&mut self, ink: Vec<f64>) {
        self.keep_ink = (ink.len() >= 9).then(|| KeepInk {
            points: ink,
            undo_len: self.undo.len(),
            until: now_ms() + KEEP_INK_MS,
        });
    }

    fn commit_held_shapes_inner(&mut self) {
        let mut shapes = std::mem::take(&mut self.held_shapes);
        self.cancel_shape_hold();
        for shape in &mut shapes {
            self.next_id += 1;
            shape.set_id(format!("f{}-{}", now_ms(), self.next_id));
        }
        let wires = self.schematic_mode
            && shapes
                .iter()
                .all(|e| matches!(e, Element::Shape(s) if s.k == "LINE"));
        if wires {
            self.snapshot();
            self.elements_mut().append(&mut shapes);
            self.tidy_schematic();
        } else if shapes.len() == 1 {
            self.append_element(shapes.remove(0));
        } else {
            let elements = self.elements_mut();
            let before = elements.len();
            elements.extend(shapes);
            self.undo
                .push(kritzel_core::history::ElementEdit::RemoveSuffix(before).into());
            self.redo.clear();
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;

    fn frame(editor: &mut Editor, ctx: &egui::Context, now: u64, samples: Vec<crate::pen::Sample>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(now as f64 / 1000.0),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                editor.canvas(
                    ui,
                    &Theme::LIGHT,
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        output.textures_delta.clear();
    }

    fn sample(phase: Phase, x: f32, y: f32) -> crate::pen::Sample {
        crate::pen::Sample {
            time_ms: None,
            captured_at: None,
            src: Source::Stift,
            phase,
            pos: pos2(x, y),
            pressure: 0.5,
        }
    }

    fn draw(editor: &mut Editor, ctx: &egui::Context, time: u64) {
        frame(editor, ctx, time, vec![sample(Phase::Down, 140.0, 140.0)]);
        for i in 1..=10 {
            frame(
                editor,
                ctx,
                time + i * 10,
                vec![sample(Phase::Move, 140.0 + i as f32 * 10.0, 140.0)],
            );
        }
    }

    fn painted_texts(
        editor: &mut Editor,
        ctx: &egui::Context,
        now: u64,
        samples: Vec<crate::pen::Sample>,
    ) -> Vec<String> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(now as f64 / 1000.0),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                editor.canvas(
                    ui,
                    &Theme::LIGHT,
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        output.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            fn walk(shape: &egui::epaint::Shape, texts: &mut Vec<String>) {
                match shape {
                    egui::epaint::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                    egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
                    _ => {}
                }
            }
            walk(&clipped.shape, &mut texts);
        }
        texts
    }

    /// User report, 2026-11-16: recognized shapes take over the chosen pen width, also from a favorite and
    /// also on wide pages (PDF slides, page scale above 1), where they used to get thicker by the scale.
    #[test]
    fn a_held_shape_takes_the_selected_pen_width() {
        for (width, favorite) in [(0.5, false), (6.0, false), (0.7, true), (9.0, true)] {
            let mut ed = editor_pages(1, Tool::Pen("FOUNTAIN"));
            ed.file.meta.pages[0].w = 1684.0;
            ed.file.meta.pages[0].h = 1190.0;
            assert_eq!(ed.page_scale(), 2.0);
            ed.shape_recognition = true;
            if favorite {
                ed.apply_preset(kritzel_core::pen_presets::Preset {
                    kind: "FOUNTAIN".into(),
                    color: 0xFF112233u32 as i32,
                    width,
                    extra: Default::default(),
                });
            } else {
                ed.set_width(width);
            }
            let ctx = egui::Context::default();
            frame(&mut ed, &ctx, 0, vec![]);
            draw(&mut ed, &ctx, 100);
            frame(&mut ed, &ctx, 1200, vec![]);
            assert_eq!(ed.held_shapes.len(), 1, "Form erkannt bei Dicke {width}");
            frame(&mut ed, &ctx, 1300, vec![sample(Phase::Up, 240.0, 140.0)]);
            let Some(Element::Shape(shape)) = ed.elements().last() else {
                panic!("keine Form bei Dicke {width}");
            };
            assert_eq!(shape.w, width, "Dicke {width}");
            // As thick as a stroke with the same pen.
            ed.shape_recognition = false;
            draw(&mut ed, &ctx, 2000);
            frame(&mut ed, &ctx, 2200, vec![sample(Phase::Up, 240.0, 140.0)]);
            frame(&mut ed, &ctx, 3000, vec![]);
            let Some(Element::Stroke(stroke)) = ed.elements().last() else {
                panic!("kein Strich bei Dicke {width}");
            };
            assert_eq!(stroke.w, width);
        }
    }

    #[test]
    fn a_line_dragged_over_a_diagram_shows_its_angle() {
        let mut ed = editor_pages(1, Tool::Shape);
        ed.shape_choice = tools::ShapeChoice::Line;
        let mut spec = kritzel_core::diagram::Spec::default();
        let mut map = serde_json::Map::new();
        spec.write_into(&mut map);
        ed.append_element(Element::Diagram(kritzel_core::model::Diagram {
            id: "d".into(),
            x: 20.0,
            y: 20.0,
            w: 300.0,
            h: 220.0,
            rot: None,
            s: map,
            extra: Default::default(),
        }));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let _ = &mut spec;
        painted_texts(&mut ed, &ctx, 0, vec![sample(Phase::Down, 100.0, 150.0)]);
        let texts = painted_texts(&mut ed, &ctx, 20, vec![sample(Phase::Move, 200.0, 100.0)]);
        assert!(ed.shape_draft.is_some(), "Entwurf läuft");
        assert!(
            texts.iter().any(|t| t.contains('°')),
            "Winkel fehlt: {texts:?}"
        );
    }

    #[test]
    fn a_held_line_over_a_diagram_shows_its_angle() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let spec = kritzel_core::diagram::Spec::default();
        let mut map = serde_json::Map::new();
        spec.write_into(&mut map);
        ed.append_element(Element::Diagram(kritzel_core::model::Diagram {
            id: "d".into(),
            x: 50.0,
            y: 50.0,
            w: 300.0,
            h: 220.0,
            rot: None,
            s: map,
            extra: Default::default(),
        }));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        draw(&mut ed, &ctx, 0);
        painted_texts(&mut ed, &ctx, 470, vec![]);
        let texts = painted_texts(&mut ed, &ctx, 481, vec![]);
        assert!(!ed.held_shapes.is_empty(), "Gerade gehalten");
        assert!(
            texts.iter().any(|t| t.contains('°')),
            "Winkel fehlt: {texts:?}"
        );
    }

    #[test]
    fn a_timer_frame_replaces_ink_with_a_preview_then_commits_one_undo_step() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 470, vec![]);
        assert!(ed.held_shapes.is_empty());
        frame(&mut ed, &ctx, 481, vec![]);
        assert!(matches!(ed.held_shapes.as_slice(), [Element::Shape(shape)] if shape.k == "LINE"));
        assert!(ed.elements().is_empty());
        frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
        assert!(
            matches!(ed.elements(), [Element::Shape(shape)] if shape.k == "LINE" && !shape.id.is_empty())
        );
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert!(ed.elements().is_empty());
        ed.do_redo();
        assert!(matches!(ed.elements(), [Element::Shape(_)]));
    }

    #[test]
    fn the_progress_ring_appears_only_after_the_pen_rested_a_moment() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 130, vec![]);
        assert!(ed.hold_ring.is_none(), "kurze Pause bleibt unsichtbar");
        frame(&mut ed, &ctx, 300, vec![]);
        let (_, _, progress) = ed.hold_ring.expect("Ring nach 200 ms Ruhe");
        assert!((0.3..0.9).contains(&progress), "{progress}");
        frame(&mut ed, &ctx, 481, vec![]);
        assert!(ed.hold_ring.is_none(), "mit der Form verschwindet der Ring");
    }

    #[test]
    fn a_longer_hold_time_delays_the_shape() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.hold_delay = 600;
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 481, vec![]);
        assert!(ed.held_shapes.is_empty(), "nach 380 ms noch Tinte");
        frame(&mut ed, &ctx, 701, vec![]);
        assert!(!ed.held_shapes.is_empty());
    }

    #[test]
    fn dragging_a_held_line_snaps_only_with_the_magnet_on() {
        for (magnet, snapped) in [(true, true), (false, false)] {
            let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
            ed.snap_enabled = magnet;
            let ctx = egui::Context::default();
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 481, vec![]);
            frame(&mut ed, &ctx, 490, vec![sample(Phase::Move, 240.0, 145.0)]);
            let [Element::Shape(line)] = ed.held_shapes.as_slice() else {
                panic!("Linie erwartet");
            };
            assert_eq!(
                (line.p[3] - line.p[1]).abs() < 1e-6,
                snapped,
                "Magnet {magnet}: {:?}",
                line.p
            );
        }
    }

    /// User report 2026-11-30: a held line ending near a connection point has to end exactly on it.
    #[test]
    fn a_held_line_connects_to_a_line_end_nearby() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.fit_pending = false;
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let ctx = egui::Context::default();
        ed.elements_mut().push(
            kritzel_core::shapes::shape_from_drag(
                "LINE",
                (246.0, 143.0),
                (300.0, 143.0),
                "pin",
                "BALLPOINT",
                -1,
                2.0,
            )
            .unwrap(),
        );
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 481, vec![]);
        frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
        let Some(Element::Shape(line)) = ed.elements().last() else {
            panic!("line expected");
        };
        assert_eq!(line.p[2..4], [246.0, 143.0]);
        assert_eq!(line.p[1], 143.0, "level with the connection: {:?}", line.p);
    }

    #[test]
    fn keep_handwriting_turns_the_held_shape_back_into_ink_with_one_undo_step() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 481, vec![]);
        frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
        assert!(matches!(ed.elements(), [Element::Shape(_)]));
        assert!(ed.keep_ink.is_some());
        ed.restore_ink();
        assert!(matches!(ed.elements(), [Element::Stroke(_)]));
        assert!(ed.keep_ink.is_none());
        ed.do_undo();
        assert!(ed.elements().is_empty());
    }

    /// User request, 2026-11-09: Σ, ∫ and √ via draw-and-hold like the other shapes.
    #[test]
    fn a_held_hand_drawn_sum_sign_becomes_the_math_shape() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.fit_pending = false;
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let ctx = egui::Context::default();
        let corners = [
            (300.0, 108.0),
            (296.0, 100.0),
            (204.0, 100.0),
            (258.0, 160.0),
            (204.0, 220.0),
            (296.0, 220.0),
            (300.0, 210.0),
        ];
        frame(
            &mut ed,
            &ctx,
            0,
            vec![sample(Phase::Down, corners[0].0, corners[0].1)],
        );
        let mut t = 0;
        for pair in corners.windows(2) {
            for k in 1..=6 {
                let f = k as f32 / 6.0;
                t += 8;
                let (x, y) = (
                    pair[0].0 + (pair[1].0 - pair[0].0) * f,
                    pair[0].1 + (pair[1].1 - pair[0].1) * f,
                );
                frame(&mut ed, &ctx, t, vec![sample(Phase::Move, x, y)]);
            }
        }
        frame(&mut ed, &ctx, t + 400, vec![]);
        assert!(
            matches!(ed.held_shapes.as_slice(), [Element::Shape(shape)] if shape.k == "SUM"),
            "Vorschau als Summenzeichen"
        );
        frame(
            &mut ed,
            &ctx,
            t + 420,
            vec![sample(Phase::Up, 300.0, 210.0)],
        );
        assert!(
            matches!(ed.elements(), [Element::Shape(shape)] if shape.k == "SUM" && shape.p.len() == 6)
        );
        assert_eq!(ed.undo.len(), 1);
    }

    #[test]
    fn the_highlighter_turns_into_a_shape_too_like_on_android() {
        let mut ed = editor_pages(1, Tool::Pen("HIGHLIGHTER"));
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 481, vec![]);
        assert!(
            matches!(ed.held_shapes.as_slice(), [Element::Shape(shape)] if shape.k == "LINE" && shape.pen == "HIGHLIGHTER"),
            "Marker-Vorschau als Linie im Marker-Stil"
        );
        frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
        assert!(matches!(ed.elements(), [Element::Shape(shape)] if shape.pen == "HIGHLIGHTER"));
    }

    #[test]
    fn arrow_hold_and_shape_tool_make_the_same_arrow_even_near_other_ink() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.fit_pending = false;
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let ctx = egui::Context::default();
        ed.elements_mut().push(
            kritzel_core::shapes::shape_from_drag(
                "LINE",
                (244.0, 145.0),
                (300.0, 145.0),
                "nearby",
                "BALLPOINT",
                -1,
                2.0,
            )
            .unwrap(),
        );
        frame(&mut ed, &ctx, 0, vec![sample(Phase::Down, 140.0, 140.0)]);
        let mut now = 0;
        let vertices = [
            (140., 140.),
            (240., 140.),
            (220., 125.),
            (222., 155.),
            (239., 141.),
        ];
        for pair in vertices.windows(2) {
            for j in 1..=8 {
                let t = j as f32 / 8.0;
                let x = pair[0].0 + (pair[1].0 - pair[0].0) * t;
                let y = pair[0].1 + (pair[1].1 - pair[0].1) * t;
                now += 10;
                frame(&mut ed, &ctx, now, vec![sample(Phase::Move, x, y)]);
            }
        }
        let manual = kritzel_core::shapes::shape_from_drag(
            "ARROW",
            (140., 140.),
            (240., 140.),
            "",
            ed.pen_name(),
            ed.color() as i32 as i64,
            ed.width(),
        )
        .unwrap();
        frame(&mut ed, &ctx, now + 400, vec![]);
        assert_eq!(ed.held_shapes.as_slice(), std::slice::from_ref(&manual));
        frame(
            &mut ed,
            &ctx,
            now + 420,
            vec![sample(Phase::Up, 239.0, 141.0)],
        );
        let mut saved = ed.elements().last().unwrap().clone();
        saved.set_id(String::new());
        assert_eq!(saved, manual);
    }

    #[test]
    fn immediate_lift_stays_ink_and_page_change_discards_a_pending_hold() {
        let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 120, vec![sample(Phase::Up, 240.0, 140.0)]);
        assert!(matches!(ed.elements(), [Element::Stroke(_)]));
        draw(&mut ed, &ctx, 500);
        ed.go(1);
        frame(&mut ed, &ctx, 1020, vec![]);
        frame(&mut ed, &ctx, 1040, vec![sample(Phase::Up, 240.0, 140.0)]);
        assert!(ed.held_shapes.is_empty());
        assert!(ed.elements().is_empty());
        assert_eq!(ed.file.pages["p1"].elements.len(), 1);
    }

    #[test]
    fn square_can_grow_and_rotate_before_lift_without_an_extra_undo_step() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        let corners = [
            (140.0, 140.0),
            (240.0, 140.0),
            (240.0, 230.0),
            (140.0, 230.0),
            (140.0, 140.0),
        ];
        frame(&mut ed, &ctx, 0, vec![sample(Phase::Down, 140.0, 140.0)]);
        let mut now = 0;
        for pair in corners.windows(2) {
            for j in 1..=8 {
                now += 10;
                let t = j as f32 / 8.0;
                let x = pair[0].0 + (pair[1].0 - pair[0].0) * t;
                let y = pair[0].1 + (pair[1].1 - pair[0].1) * t;
                frame(&mut ed, &ctx, now, vec![sample(Phase::Move, x, y)]);
            }
        }
        frame(&mut ed, &ctx, now + 400, vec![]);
        let [Element::Shape(original)] = ed.held_shapes.as_slice() else {
            panic!("Viereck fehlt")
        };
        assert_eq!(original.extra["roundCorners"], true);
        let original = original.clone();
        let before = geom::element_bounds(&ed.held_shapes[0]).unwrap();
        frame(
            &mut ed,
            &ctx,
            now + 450,
            vec![sample(Phase::Move, 80.0, 110.0)],
        );
        let [Element::Shape(preview)] = ed.held_shapes.as_slice() else {
            panic!("Vorschau fehlt")
        };
        assert_eq!(preview.k, "POLY");
        assert_eq!(preview.w, original.w);
        assert_eq!(preview.extra["roundCorners"], true);
        let after = geom::element_bounds(&ed.held_shapes[0]).unwrap();
        assert!(after.r - after.l > before.r - before.l);
        assert!(ed.elements().is_empty());
        let view = ed.view(ed.canvas_rect.unwrap());
        let (cx, cy) = before.center();
        let (x, y) = view.to_page(pos2(140., 140.));
        let (sin, cos) = 87_f64.to_radians().sin_cos();
        let (dx, dy) = (x as f64 - cx, y as f64 - cy);
        let near_vertical = view.to_screen(
            (cx + cos * dx - sin * dy) as f32,
            (cy + sin * dx + cos * dy) as f32,
        );
        frame(
            &mut ed,
            &ctx,
            now + 460,
            vec![sample(Phase::Move, near_vertical.x, near_vertical.y)],
        );
        assert!(matches!(&ed.held_shapes[0], Element::Shape(shape) if shape.p[0] == shape.p[2]));
        frame(
            &mut ed,
            &ctx,
            now + 470,
            vec![sample(Phase::Up, near_vertical.x, near_vertical.y)],
        );
        assert!(
            matches!(ed.elements(), [Element::Shape(saved)] if saved.k == "POLY" && saved.p[0] == saved.p[2] && saved.extra["roundCorners"] == true)
        );
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert!(ed.elements().is_empty());
    }
}
