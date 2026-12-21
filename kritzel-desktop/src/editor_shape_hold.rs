//! The shared UI schedules the Android hold timer and takes over the recognized shapes.
use super::*;
use kritzel_core::angle_shape::{self, Angle, Mark};
use kritzel_core::shape_recognition::Recognition;

/// How long the "keep handwriting" offer stays after a held stroke became a shape.
const KEEP_INK_MS: i64 = 4000;
const CONFIRM_ANGLE_MS: u64 = 2000;
/// The progress ring only appears once the pen has rested this long (a short pause stays invisible).
const RING_AFTER_MS: u64 = 150;

/// The last angle may gain a mark and value as part of the same undo step.
pub(super) struct AngleConfirmation {
    id: String,
    undo_len: usize,
    until: u64,
}

/// The original ink of a stroke that was turned into a shape, so one tap restores the handwriting.
pub(super) struct KeepInk {
    points: Vec<f64>,
    /// Undo depth right after the shape was committed: only valid while nothing else was done.
    undo_len: usize,
    until: i64,
}

/// An angle as its two legs (plain lines); every other element as it is.
fn angle_as_lines(element: Element) -> Vec<Element> {
    let lines = match &element {
        Element::Shape(shape) if shape.k == kritzel_core::angle_shape::KIND => {
            kritzel_core::angle_shape::legs_as_lines(&shape.p)
        }
        _ => None,
    };
    let (Some(lines), Element::Shape(shape)) = (lines, &element) else {
        return vec![element];
    };
    lines
        .into_iter()
        .map(|p| {
            let mut line = shape.clone();
            line.k = "LINE".into();
            line.p = p.to_vec();
            line.extra.remove(kritzel_core::angle_shape::MARK_KEY);
            line.extra.remove(kritzel_core::angle_shape::LABEL_KEY);
            Element::Shape(line)
        })
        .collect()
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
        self.shape_hold.set_templates(self.templates.clone());
        // Math mode protects the signs of a calculation (otherwise a fraction bar would become a line and a "0" an
        // ellipse); large shapes still come from holding.
        self.shape_hold.set_math(
            self.math_mode
                .then_some(kritzel_core::shape_hold::MathRules {
                    no_brackets: self.math.no_brackets,
                }),
        );
        if let Some(result) = self.shape_hold.tick_at_zoom(
            now,
            self.live.as_deref().unwrap_or_default(),
            self.zoom as f64,
        ) {
            let scene = (self.snap_enabled
                // Arrows and curves keep their drawn geometry: snapping single control points would bend them.
                && matches!(&result, Recognition::Shape(shape)
                    if shape.kind != "ARROW" && !kritzel_core::curve_shapes::is_curve(shape.kind)))
            .then(|| self.with_snap_grid(kritzel_core::snap::Scene::new(self.elements())));
            // Width like the stroke just drawn (`finish_live_stroke`), without page scale: otherwise the shape gets
            // several times thicker than the chosen pen on wide pages (PDF slides) (user report, 2026-11-16).
            let pen = self.pen_name();
            let mut width = self.width();
            if self.pen_dash != 0 && !self.hl() {
                // The shape stores its geometric width, while patterned ink uses the pen's medium-pressure width.
                width = f64::from(ink::patterned_width(pen, width as f32));
            }
            // One seed per held shape, fixed for the whole hold so the hand-drawn wobble does not flicker.
            let seed_base = self.next_id;
            self.held_shapes = result
                .shapes()
                .iter()
                .enumerate()
                .map(|(index, shape)| {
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
                    // A color of its own for recognized shapes (GitHub #2), unless off or a highlighter.
                    let color = self.shape_colors.color_for(
                        shape.kind,
                        self.color() as i32 as i64,
                        self.hl(),
                    );
                    let mut element = shape.as_element(ctrl, pen, color, width);
                    if !self.schematic_mode
                        && let Element::Shape(angle) = &mut element
                        && angle.k == angle_shape::KIND
                    {
                        angle_shape::set_label(angle, false);
                        angle_shape::set_dashed_mark(angle);
                        Mark::None.store(angle);
                    }
                    // The held shape keeps the line style of the pen (dashed, dotted, dash-dot).
                    self.apply_pen_dash(&mut element);
                    self.apply_shape_look(
                        &mut element,
                        kritzel_core::sketch::seed(now_ms(), seed_base + index as u64),
                    );
                    element
                })
                .collect();
            // In circuits every straight piece is a wire: a held angle stays two lines there.
            if self.schematic_mode {
                self.held_shapes = std::mem::take(&mut self.held_shapes)
                    .into_iter()
                    .flat_map(angle_as_lines)
                    .collect();
            }
            // Straight lines, also with corners, connect to components and wires; ordinary drawings attract them
            // no more than before.
            self.hold_scene = ((self.snap_enabled || self.schematic_mode)
                && result.shapes().iter().all(|shape| shape.kind == "LINE"))
            .then(|| {
                let circuit = kritzel_core::schematic::circuit(self.elements());
                self.with_snap_grid(kritzel_core::snap::Scene::new(&circuit))
            });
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
                        adjustment.with_magnet(self.snap_angle_on()),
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
            // Switched off (`holdAnimation`): no ring and no extra repaints, only the deadline wakes up.
            if let (true, Some((start, end)), Some((x, y))) =
                (self.hold_animation, self.shape_hold.wait(), self.hold_point)
            {
                let elapsed = now.saturating_sub(start);
                if self.held_shapes.is_empty() {
                    if elapsed < RING_AFTER_MS {
                        // Wake up when the progress ring becomes visible even if no motion events arrive.
                        wait = wait.min(RING_AFTER_MS - elapsed);
                    } else if self
                        .shape_hold
                        .promising(self.live.as_deref().unwrap_or_default(), self.zoom as f64)
                    {
                        // Only a stroke that really becomes a shape gets a ring; a pause while writing does not.
                        let progress = elapsed as f32 / end.saturating_sub(start).max(1) as f32;
                        self.hold_ring = Some((x, y, progress.min(1.0)));
                        wait = wait.min(50);
                    }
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

    /// One non-modal action shared by angle and chart recognition. Only the pill intercepts a tap.
    pub(super) fn sketch_action(
        &mut self,
        ui: &Ui,
        th: &Theme,
        cx: &CanvasFrame,
        at: [f64; 2],
        until: u64,
        label: &'static str,
    ) -> bool {
        let remaining = until.saturating_sub(cx.tip_time);
        if remaining == 0 {
            return false;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(remaining));
        let point = cx.rect.clamp(cx.view.to_screen(at[0] as f32, at[1] as f32));
        let above = point.y - cx.rect.top() > 74.;
        let area = egui::Area::new(ui.scope_id().with(("sketch_action", label)))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .pivot(if above {
                Align2::CENTER_BOTTOM
            } else {
                Align2::CENTER_TOP
            })
            .fixed_pos(point + vec2(0., if above { -20. } else { 20. }))
            .constrain_to(cx.rect.shrink(6.))
            .show(ui.ctx(), |ui| {
                if cfg!(target_os = "android") {
                    ui.spacing_mut().interact_size.y = 48.;
                }
                crate::widgets::button(
                    ui,
                    th,
                    &mut self.text_icons,
                    crate::widgets::Kind::Primary,
                    Some("mi_Check"),
                    label,
                    true,
                )
                .clicked()
            });
        self.float_rects.push(area.response.rect);
        area.inner
    }

    /// Offer at the corner, away from the tip. Only the last appended element is inspected.
    pub(super) fn show_angle_confirmation(&mut self, ui: &egui::Ui, th: &Theme, cx: &CanvasFrame) {
        let Some(offer) = &self.angle_confirmation else {
            return;
        };
        let Some(angle) = self
            .elements()
            .last()
            .filter(|e| e.id() == Some(offer.id.as_str()) && !e.locked())
            .and_then(|e| match e {
                Element::Shape(shape) => Angle::of(shape),
                _ => None,
            })
            .filter(|_| {
                self.angle_suggestions
                    && cx.tip_time < offer.until
                    && offer.undo_len == self.undo.len()
                    && cx.allow_start
                    && ui.is_enabled()
                    && !self.input_blocked
                    && !self.read_only
            })
        else {
            self.angle_confirmation = None;
            return;
        };
        let at = angle.vertex;
        let until = offer.until;
        if self.sketch_action(ui, th, cx, at, until, "Winkel anzeigen") {
            self.angle_confirmation = None;
            if let Some(Element::Shape(shape)) = self.elements_mut().last_mut() {
                angle_shape::set_label(shape, true);
                Mark::Auto.store(shape);
                self.invalidate_shapes();
                self.dirty = true;
            }
        }
    }

    /// "Keep handwriting" chip after a stroke became a shape. One tap undoes the shape and restores the ink.
    pub(super) fn show_keep_ink(&mut self, ui: &mut egui::Ui, rect: Rect, th: &Theme) {
        let Some(keep) = &self.keep_ink else { return };
        if now_ms() > keep.until || self.undo.len() != keep.undo_len || self.live.is_some() {
            self.keep_ink = None;
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        let action = egui::Area::new(ui.scope_id().with("keep_ink_chip"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(rect.center_bottom() - vec2(0., 24.))
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                crate::widgets::button(
                    ui,
                    th,
                    &mut self.text_icons,
                    crate::widgets::Kind::Secondary,
                    None,
                    "↶ Handschrift behalten",
                    true,
                )
                .clicked()
            });
        self.float_rects.push(action.response.rect);
        if action.inner {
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
    pub(super) fn commit_held_shapes(&mut self, mut ink: Vec<f64>, now: u64) {
        let mut shapes = std::mem::take(&mut self.held_shapes);
        self.cancel_shape_hold();
        for shape in &mut shapes {
            self.next_id += 1;
            shape.set_id(format!("f{}-{}", now_ms(), self.next_id));
        }
        if shapes.len() >= 3
            && (!self.schematic_mode || self.held_in_chart(&shapes))
            && self.held_pulse(&shapes, &mut ink, now)
        {
            return;
        }
        let wires = self.schematic_mode
            && !self.held_in_chart(&shapes)
            && shapes
                .iter()
                .all(|e| matches!(e, Element::Shape(s) if s.k == "LINE"));
        if wires {
            shapes
                .iter_mut()
                .for_each(kritzel_core::schematic::mark_wire);
            self.snapshot();
            self.elements_mut().append(&mut shapes);
            self.tidy_schematic();
        } else if shapes.len() == 1 {
            if let Element::Shape(shape) = &shapes[0]
                && shape.k == angle_shape::KIND
                && self.angle_suggestions
            {
                self.angle_confirmation = Some(AngleConfirmation {
                    id: shape.id.clone(),
                    undo_len: self.undo.len() + 1,
                    until: now + CONFIRM_ANGLE_MS,
                });
            }
            self.append_element(shapes.remove(0));
            self.offer_held_line();
        } else {
            let elements = self.elements_mut();
            let before = elements.len();
            elements.extend(shapes);
            self.undo
                .push(kritzel_core::history::ElementEdit::RemoveSuffix(before).into());
            self.redo.clear();
            self.dirty = true;
        }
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
        painted_frame(editor, ctx, now, samples, vec![])
    }

    fn painted_frame(
        editor: &mut Editor,
        ctx: &egui::Context,
        now: u64,
        samples: Vec<crate::pen::Sample>,
        events: Vec<egui::Event>,
    ) -> Vec<String> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(now as f64 / 1000.0),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                editor.float_rects.clear();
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

    #[test]
    fn partial_erasers_refresh_the_recognized_line_before_lift_off() {
        for mode in [EraserMode::Standard, EraserMode::Pixel] {
            let mut ed = editor_pages(1, Tool::Pen("FOUNTAIN"));
            ed.shape_recognition = true;
            let ctx = egui::Context::default();
            frame(&mut ed, &ctx, 0, vec![]);
            draw(&mut ed, &ctx, 100);
            frame(&mut ed, &ctx, 1200, vec![]);
            frame(&mut ed, &ctx, 1300, vec![sample(Phase::Up, 240.0, 140.0)]);
            frame(&mut ed, &ctx, 1350, vec![]);
            let [Element::Shape(line)] = ed.elements() else {
                panic!("the held stroke should be committed as a line");
            };
            assert_eq!(line.k, "LINE");
            let id = line.id.clone();
            let x = (line.p[0] + line.p[2]) as f32 / 2.0;
            let y = (line.p[1] + line.p[3]) as f32 / 2.0;
            let before = ed.cache[&id].shape.clone();

            ed.select_tool(Tool::Eraser);
            ed.eraser_mode = mode;
            ed.erase_at(x, y);
            frame(&mut ed, &ctx, 1400, vec![]);
            assert!(ed.erase_session.is_some());
            let [Element::Shape(cut)] = ed.elements() else {
                panic!("partial erasing must keep the shape editable");
            };
            assert_eq!(cut.id, id);
            assert_eq!(geom::visible_paths(cut).unwrap().len(), 2);
            assert_ne!(
                ed.cache[&id].shape, before,
                "the cut must already be visible"
            );

            ed.finish_erase();
            ed.do_undo();
            assert!(
                matches!(ed.elements(), [Element::Shape(line)] if geom::cuts_of(line).is_empty())
            );
        }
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

    /// User wish 2026-12-13: with "Handgezeichnet" a held shape is hand-drawn, with the same wobble from the preview to
    /// the stored shape; in a circuit the wires stay clean.
    #[test]
    fn a_held_shape_takes_the_hand_drawn_look_and_keeps_its_wobble() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.shape_sketch = 1;
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 481, vec![]);
        let [Element::Shape(preview)] = ed.held_shapes.as_slice() else {
            panic!("held line")
        };
        let look = kritzel_core::sketch::Sketch::of(preview).expect("hand-drawn preview");
        assert_eq!(look.roughness, kritzel_core::sketch::HAND);
        frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
        let Some(Element::Shape(stored)) = ed.elements().last() else {
            panic!("stored shape")
        };
        assert_eq!(kritzel_core::sketch::Sketch::of(stored), Some(look));
        // Clean by default, and wires stay clean.
        for (sketch, schematic) in [(0, false), (2, true)] {
            let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
            ed.shape_sketch = sketch;
            ed.schematic_mode = schematic;
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 481, vec![]);
            assert!(
                ed.held_shapes
                    .iter()
                    .all(|e| matches!(e, Element::Shape(s) if kritzel_core::sketch::Sketch::of(s).is_none())),
                "{sketch} {schematic}"
            );
        }
    }

    /// GitHub #2: with "Formen einfärben" a held shape takes the shape color, a highlighter keeps its own.
    #[test]
    fn a_held_shape_takes_the_shape_color_when_switched_on() {
        let shape_color = |pen: &'static str, on: bool| {
            let mut ed = editor_pages(1, Tool::Pen(pen));
            ed.shape_colors.on = on;
            ed.shape_colors.all = 0xFF1E_88E5;
            let ctx = egui::Context::default();
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 481, vec![]);
            frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
            let Some(Element::Shape(shape)) = ed.elements().last() else {
                panic!("shape expected");
            };
            (shape.c, ed.color() as i32 as i64)
        };
        let (stored, _) = shape_color("BALLPOINT", true);
        assert_eq!(stored, i64::from(0xFF1E_88E5_u32 as i32));
        let (stored, pen) = shape_color("BALLPOINT", false);
        assert_eq!(stored, pen);
        let (stored, pen) = shape_color("HIGHLIGHTER", true);
        assert_eq!(stored, pen);
    }

    /// User report 2026-12-02: a shape made by holding a dashed pen has to stay dashed, preview and saved shape.
    #[test]
    fn a_held_shape_keeps_the_dashed_line_style_of_the_pen() {
        for dash in [1, 2, 3] {
            let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
            ed.pen_dash = dash;
            let ctx = egui::Context::default();
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 481, vec![]);
            let [Element::Shape(preview)] = ed.held_shapes.as_slice() else {
                panic!("shape preview expected");
            };
            assert_eq!(preview.d, Some(dash), "preview");
            frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
            let Some(Element::Shape(saved)) = ed.elements().last() else {
                panic!("shape expected");
            };
            assert_eq!(saved.d, Some(dash), "saved");
        }
        let mut solid = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        draw(&mut solid, &ctx, 0);
        frame(&mut solid, &ctx, 481, vec![]);
        assert!(matches!(solid.held_shapes.as_slice(), [Element::Shape(s)] if s.d.is_none()));
    }

    #[test]
    fn a_held_patterned_line_keeps_the_ink_width_of_the_pen() {
        for (pen, dash) in [("CRAYON", 1), ("FOUNTAIN", 2), ("PENCIL", 3)] {
            let mut ed = editor_pages(1, Tool::Pen(pen));
            ed.set_width(5.0);
            ed.pen_dash = dash;
            let ctx = egui::Context::default();
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 481, vec![]);
            let [Element::Shape(preview)] = ed.held_shapes.as_slice() else {
                panic!("shape preview expected");
            };
            let ink_width = 5.0 * ink::width_factor(pen, 0.5);
            assert!((preview.w - f64::from(ink_width)).abs() < 1e-6, "{pen}");
            frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
            let Some(Element::Shape(saved)) = ed.elements().last() else {
                panic!("shape expected");
            };
            assert!((saved.w - f64::from(ink_width)).abs() < 1e-6, "{pen}");
        }
    }

    #[test]
    fn a_new_marker_carries_the_overlap_mode_chosen_in_the_marker_options() {
        let merge_of = |element: &Element| match element {
            Element::Shape(s) => kritzel_core::marker::merges(&s.extra),
            Element::Stroke(s) => kritzel_core::marker::merges(&s.extra),
            _ => panic!("stroke or shape expected"),
        };
        for merge in [false, true] {
            // Held: the marker turns into a straight shape.
            let mut ed = editor_pages(1, Tool::Pen("HIGHLIGHTER"));
            ed.marker_merge = merge;
            let ctx = egui::Context::default();
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 481, vec![]);
            frame(&mut ed, &ctx, 500, vec![sample(Phase::Up, 240.0, 140.0)]);
            let held = ed.elements().last().expect("shape saved").clone();
            assert!(matches!(held, Element::Shape(_)));
            assert_eq!(merge_of(&held), merge, "held shape");
            // Lifted at once: a plain stroke.
            let mut ed = editor_pages(1, Tool::Pen("HIGHLIGHTER"));
            ed.marker_merge = merge;
            draw(&mut ed, &ctx, 0);
            frame(&mut ed, &ctx, 100, vec![sample(Phase::Up, 240.0, 140.0)]);
            let stroke = ed.elements().last().expect("stroke saved").clone();
            assert!(matches!(stroke, Element::Stroke(_)));
            assert_eq!(merge_of(&stroke), merge, "stroke");
        }
        // A pen is not a marker: it never gets the flag.
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.marker_merge = true;
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 100, vec![sample(Phase::Up, 240.0, 140.0)]);
        assert!(
            matches!(ed.elements().last(), Some(Element::Stroke(s)) if !kritzel_core::marker::merges(&s.extra))
        );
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

    fn draw_held_angle() -> (Editor, egui::Context) {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        draw(&mut ed, &ctx, 0);
        for i in 1..=10 {
            frame(
                &mut ed,
                &ctx,
                100 + i * 10,
                vec![sample(
                    Phase::Move,
                    240.0 - i as f32 * 6.0,
                    140.0 + i as f32 * 7.0,
                )],
            );
        }
        let texts = painted_texts(&mut ed, &ctx, 590, vec![]);
        assert!(
            matches!(ed.held_shapes.as_slice(), [Element::Shape(s)] if s.k == angle_shape::KIND)
        );
        assert!(texts.iter().any(|t| t == "45°"), "{texts:?}");
        painted_texts(&mut ed, &ctx, 600, vec![sample(Phase::Up, 180.0, 210.0)]);
        let [Element::Shape(shape)] = ed.elements() else {
            panic!("expected one angle");
        };
        let angle = Angle::of(shape).unwrap();
        assert!((angle.degrees() - 45.0).abs() < 0.01, "{angle:?}");
        assert!(!angle_shape::shows_label(shape) && Mark::of(shape) == Mark::None);
        assert_eq!(ed.undo.len(), 1);
        (ed, ctx)
    }

    fn tap_confirmation(ed: &mut Editor, ctx: &egui::Context) {
        let button = ed.float_rects.last().expect("confirmation button").center();
        for (now, phase) in [(700, Phase::Down), (750, Phase::Up)] {
            painted_frame(
                ed,
                ctx,
                now,
                vec![sample(phase, button.x, button.y)],
                vec![
                    egui::Event::PointerMoved(button),
                    egui::Event::PointerButton {
                        pos: button,
                        button: egui::PointerButton::Primary,
                        pressed: phase == Phase::Down,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }

    #[test]
    fn a_pen_cross_needs_a_tap_and_leaves_no_extra_ink() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 115, vec![sample(Phase::Up, 240., 140.)]);
        frame(&mut ed, &ctx, 200, vec![sample(Phase::Down, 190., 90.)]);
        for i in 1..=10 {
            frame(
                &mut ed,
                &ctx,
                200 + i * 10,
                vec![sample(Phase::Move, 190., 90. + i as f32 * 10.)],
            );
        }
        frame(&mut ed, &ctx, 320, vec![sample(Phase::Up, 190., 190.)]);
        painted_texts(&mut ed, &ctx, 360, vec![]);
        painted_texts(&mut ed, &ctx, 420, vec![]);
        assert!(matches!(
            ed.elements(),
            [Element::Stroke(_), Element::Stroke(_)]
        ));
        tap_confirmation(&mut ed, &ctx);
        assert!(matches!(ed.elements(), [Element::Diagram(_)]));
        assert!(ed.live.is_none());
        ed.do_undo();
        assert!(matches!(
            ed.elements(),
            [Element::Stroke(_), Element::Stroke(_)]
        ));
    }

    #[test]
    fn the_held_angle_requires_a_click_before_the_deadline() {
        let (mut ed, ctx) = draw_held_angle();
        painted_texts(&mut ed, &ctx, 610, vec![]);
        let texts = painted_texts(&mut ed, &ctx, 640, vec![]);
        assert!(!texts.iter().any(|t| t == "45°"), "{texts:?}");
        tap_confirmation(&mut ed, &ctx);
        let annotated = |ed: &Editor| {
            matches!(ed.elements(), [Element::Shape(shape)]
                if angle_shape::shows_label(shape) && Mark::of(shape) == Mark::Auto
                    && angle_shape::paths(shape).is_some_and(|paths| paths.len() > 2))
        };
        assert!(annotated(&ed));
        assert!(ed.angle_confirmation.is_none() && ed.live.is_none());
        ed.do_undo();
        assert!(ed.elements().is_empty());
        ed.do_redo();
        assert!(annotated(&ed));
    }

    #[test]
    fn the_held_angle_offer_expires_after_two_seconds() {
        let (mut ed, ctx) = draw_held_angle();
        painted_texts(&mut ed, &ctx, 2599, vec![]);
        assert!(ed.angle_confirmation.is_some());
        painted_texts(&mut ed, &ctx, 2601, vec![]);
        assert!(ed.angle_confirmation.is_none());
        assert!(
            matches!(ed.elements(), [Element::Shape(s)] if !angle_shape::shows_label(s)
            && Mark::of(s) == Mark::None)
        );
    }

    /// In circuits every straight piece is a wire, so a held angle stays two lines there.
    #[test]
    fn a_held_angle_in_a_circuit_stays_two_lines() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.schematic_mode = true;
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        for i in 1..=10 {
            frame(
                &mut ed,
                &ctx,
                100 + i * 10,
                vec![sample(Phase::Move, 240.0, 140.0 + i as f32 * 8.0)],
            );
        }
        frame(&mut ed, &ctx, 590, vec![]);
        assert!(
            matches!(ed.held_shapes.as_slice(), [Element::Shape(a), Element::Shape(b)] if a.k == "LINE" && b.k == "LINE"),
            "{:?}",
            ed.held_shapes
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
    fn without_hold_animation_no_ring_appears_but_the_shape_still_does() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.hold_animation = false;
        let ctx = egui::Context::default();
        draw(&mut ed, &ctx, 0);
        frame(&mut ed, &ctx, 300, vec![]);
        assert!(ed.hold_ring.is_none());
        frame(&mut ed, &ctx, 481, vec![]);
        assert!(matches!(ed.held_shapes.as_slice(), [Element::Shape(shape)] if shape.k == "LINE"));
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
        // The line end is a connection point of a component.
        if let Some(Element::Shape(pin)) = ed.elements_mut().last_mut() {
            pin.extra.insert("pins".into(), serde_json::json!([0]));
            pin.extra.insert("part".into(), "c".into());
        }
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

    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_shapes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/formerkennung");
        std::fs::create_dir_all(&dir).unwrap();
        let notebook = dir
            .canonicalize()
            .unwrap()
            .join("Beispiel Formerkennung.kritzel");
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-formerkennung",
            "title": "Beispiel: Formerkennung",
            "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook));
        let ink = -14540254;
        let text = |id: String, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!(
                {"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink}
            ))
            .unwrap()
        };
        // A slightly shaky arc from `from` over `sweep` degrees, optionally with a head in the same stroke.
        let hand = |cy: f64, r: f64, from: f64, sweep: f64, head: bool| -> Vec<f64> {
            let mut vertices: Vec<[f64; 2]> = (0..=40)
                .map(|i| {
                    let a = (from + sweep * i as f64 / 40.0).to_radians();
                    let r = r * (1.0 + 0.02 * (i as f64 * 0.7).sin());
                    [150.0 + r * a.cos(), cy + r * a.sin()]
                })
                .collect();
            if head {
                let (tip, before) = (vertices[40], vertices[34]);
                let d = (tip[0] - before[0]).hypot(tip[1] - before[1]);
                let (ux, uy) = ((tip[0] - before[0]) / d, (tip[1] - before[1]) / d);
                let barb = |side: f64| {
                    [
                        tip[0] - 16.0 * (ux * 0.85 + uy * 0.55 * side),
                        tip[1] - 16.0 * (uy * 0.85 - ux * 0.55 * side),
                    ]
                };
                vertices.extend([barb(1.0), tip, barb(-1.0)]);
            }
            let mut stroke = Vec::new();
            for pair in vertices.windows(2) {
                for i in 0..6 {
                    let t = i as f64 / 6.0;
                    stroke.extend([
                        pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                        pair[0][1] + (pair[1][1] - pair[0][1]) * t,
                        0.6,
                    ]);
                }
            }
            stroke
        };
        let mut elements = vec![
            text(
                "titel".into(),
                "Formerkennung: Halbkreise und Pfeile",
                40.0,
                30.0,
                20.0,
            ),
            text(
                "hinweis".into(),
                "Einen Strich links nachzeichnen und den Stift am Ende ruhig halten.\nDie Pfeilspitze im selben Strich zeichnen.",
                40.0,
                64.0,
                11.0,
            ),
        ];
        let rows = [
            ("Halbkreis", "ARC", 180.0, 178.0, 55.0, false),
            ("Halbkreis, seitlich", "ARC", 92.0, 184.0, 45.0, false),
            (
                "Leicht gebogener Pfeil",
                "CURVE_ARROW",
                225.0,
                90.0,
                80.0,
                true,
            ),
            ("Halbrunder Pfeil", "CURVE_ARROW", 180.0, 180.0, 55.0, true),
            ("Drehpfeil", "CURVE_ARROW", 40.0, -270.0, 45.0, true),
        ];
        for (i, (label, kind, from, sweep, r, head)) in rows.into_iter().enumerate() {
            let y = 175.0 + i as f64 * 135.0;
            elements.push(text(format!("t{i}"), label, 40.0, y - 75.0, 12.0));
            let stroke = hand(y, r, from, sweep, head);
            let shape = kritzel_core::shape_recognition::recognize_shape(&stroke).unwrap();
            assert_eq!(shape.kind, kind, "{label}");
            let moved: Vec<f64> = shape
                .points
                .chunks(2)
                .flat_map(|p| [p[0] + 270.0, p[1]])
                .collect();
            let mut result = shape.as_element(moved, "BALLPOINT", ink, 2.5);
            result.set_id(format!("f{i}"));
            elements.push(
                serde_json::from_value(serde_json::json!(
                    {"t":"s","id":format!("s{i}"),"pen":"BALLPOINT","c":ink,"w":2.0,"p":stroke}
                ))
                .unwrap(),
            );
            elements.push(result);
        }
        ed.elements_mut().extend(elements);
        ed.dirty = true;
        ed.save().unwrap();
    }

    /// Held angles (GitHub #2): hand strokes on the left, the angles the hold makes of them on the right.
    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_angles() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/winkel");
        std::fs::create_dir_all(&dir).unwrap();
        let notebook = dir.canonicalize().unwrap().join("Beispiel Winkel.kritzel");
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-winkel",
            "title": "Beispiel: Winkel",
            "folder": "",
            "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "GRID"}
            ]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook));
        let ink = -14540254;
        let text = |id: String, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!(
                {"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink}
            ))
            .unwrap()
        };
        // Two slightly shaky legs through `corners`, with the tremor of a resting pen at the end.
        let hand = |corners: [[f64; 2]; 3]| -> Vec<f64> {
            let mut stroke = Vec::new();
            for (leg, pair) in corners.windows(2).enumerate() {
                for i in 0..24 {
                    let t = i as f64 / 24.0;
                    let wobble = 0.8 * ((i + leg * 7) as f64 * 0.9).sin();
                    stroke.extend([
                        pair[0][0] + (pair[1][0] - pair[0][0]) * t + wobble,
                        pair[0][1] + (pair[1][1] - pair[0][1]) * t - wobble,
                        0.6,
                    ]);
                }
            }
            let [x, y] = corners[2];
            for i in 0..30 {
                let a = i as f64 * 1.3;
                stroke.extend([x + 1.5 * a.sin(), y + 1.2 * a.cos(), 0.6]);
            }
            stroke
        };
        let mut elements = vec![
            text("titel".into(), "Winkel beim Halten", 40.0, 30.0, 20.0),
            text(
                "hinweis".into(),
                "Zwei Schenkel zeichnen und den Stift am Ende ruhig halten. Bogen und Gradzahl erscheinen.\nNach dem Loslassen bleiben zwei Sekunden für „Winkel anzeigen“.\nÜber die sichtbare Gradzahl lässt sich der Winkel bearbeiten.",
                40.0,
                64.0,
                11.0,
            ),
        ];
        let rows = [
            (
                "Rechter Winkel",
                [[60.0, 0.0], [60.0, 110.0], [200.0, 112.0]],
            ),
            (
                "Fast rechter Winkel",
                [[50.0, 0.0], [130.0, 30.0], [108.0, 115.0]],
            ),
            ("Fast 45°", [[45.0, 105.0], [158.0, 105.0], [90.0, 27.0]]),
            (
                "Offener Winkel",
                [[40.0, 110.0], [180.0, 110.0], [110.0, 0.0]],
            ),
            (
                "Ohne Bestätigung",
                [[195.0, 18.0], [56.0, 59.0], [195.0, 69.0]],
            ),
        ];
        for (i, (label, corners)) in rows.into_iter().enumerate() {
            let top = 130.0 + i as f64 * 145.0;
            elements.push(text(format!("t{i}"), label, 40.0, top - 25.0, 12.0));
            let corners = corners.map(|[x, y]| [x, y + top]);
            let stroke = hand(corners);
            let mut hold = kritzel_core::shape_hold::ShapeHold::default();
            hold.moved(0, 0.0, 0.0);
            let Some(Recognition::Polyline(legs)) = hold.tick(380, &stroke) else {
                panic!("{label}: no angle")
            };
            elements.push(
                serde_json::from_value(serde_json::json!(
                    {"t":"s","id":format!("s{i}"),"pen":"BALLPOINT","c":ink,"w":2.0,"p":stroke}
                ))
                .unwrap(),
            );
            for (j, mut leg) in legs.into_iter().enumerate() {
                for x in leg.points.iter_mut().step_by(2) {
                    *x += 270.0;
                }
                let mut result = leg.as_element(leg.points.clone(), "BALLPOINT", ink, 2.5);
                if let Element::Shape(shape) = &mut result
                    && shape.k == angle_shape::KIND
                {
                    angle_shape::set_dashed_mark(shape);
                    if i == 4 {
                        angle_shape::set_label(shape, false);
                        Mark::None.store(shape);
                    }
                }
                result.set_id(format!("f{i}-{j}"));
                elements.push(result);
            }
        }
        ed.elements_mut().extend(elements);
        // Second page: values typed after a tap on the number, and the marks to choose from.
        let mut typed_page = vec![
            text("titel2".into(), "Gradzahl eintippen", 40.0, 30.0, 20.0),
            text(
                "hinweis2".into(),
                "Auf die Gradzahl eines Winkels tippen (Stift, Maus oder Finger) oder ihn auswählen und „Winkel …“ wählen.\nDer erste Schenkel bleibt, der zweite dreht sich um den Scheitel. Über 180° wird der Winkel überstumpf.",
                40.0,
                64.0,
                11.0,
            ),
        ];
        let typed = [
            ("Eingetippt: 37,5°", 37.5_f64, None),
            ("Eingetippt: 120°", 120.0, None),
            ("Gestreckt: 180° (Halbkreis)", 180.0, None),
            ("Überstumpf: 270°", 270.0, None),
            (
                "Rechter Winkel mit Bogen",
                90.0,
                Some(kritzel_core::angle_shape::Mark::Arc),
            ),
            (
                "Ohne Markierung, ohne Zahl",
                60.0,
                Some(kritzel_core::angle_shape::Mark::None),
            ),
        ];
        for (i, (label, degrees, mark)) in typed.into_iter().enumerate() {
            let (column, row) = ((i % 2) as f64, (i / 2) as f64);
            let (left, top) = (60.0 + column * 270.0, 150.0 + row * 230.0);
            typed_page.push(text(
                format!("typed{i}"),
                label,
                left - 20.0,
                top - 30.0,
                12.0,
            ));
            let vertex = [left + 80.0, top + 100.0];
            // First leg up by the value, second leg to the right: on screen the value opens counterclockwise from
            // the right leg, as in mathematics (stored as the turn from the first leg to the second).
            let (sin, cos) = degrees.to_radians().sin_cos();
            let mut shape: kritzel_core::model::Shape = serde_json::from_value(serde_json::json!({
                "id": format!("typed-angle{i}"), "k": "ANGLE", "pen": "BALLPOINT", "c": ink, "w": 2.5,
                "p": [
                    vertex[0] + 80.0 * cos, vertex[1] - 80.0 * sin,
                    vertex[0], vertex[1],
                    vertex[0] + 110.0, vertex[1]
                ]
            }))
            .unwrap();
            let value = kritzel_core::angle_shape::Angle::of(&shape)
                .unwrap()
                .degrees();
            assert!((value - degrees).abs() < 1e-6, "{label}: {value}");
            kritzel_core::angle_shape::set_dashed_mark(&mut shape);
            if let Some(mark) = mark {
                mark.store(&mut shape);
                if mark == kritzel_core::angle_shape::Mark::None {
                    kritzel_core::angle_shape::set_label(&mut shape, false);
                }
            }
            typed_page.push(Element::Shape(shape));
        }
        ed.page = 1;
        ed.elements_mut().extend(typed_page);
        ed.page = 0;
        ed.dirty = true;
        ed.save().unwrap();
    }

    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_markers() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/marker");
        std::fs::create_dir_all(&dir).unwrap();
        let notebook = dir.canonicalize().unwrap().join("Beispiel Marker.kritzel");
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-marker",
            "title": "Beispiel: Marker",
            "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook));
        let ink = -14540254;
        let text = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!(
                {"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink}
            ))
            .unwrap()
        };
        // A marker stroke straight across the page, optionally with the merge flag ("gleich").
        let marker = |id: String,
                      c: i64,
                      w: f64,
                      (x0, y0): (f64, f64),
                      (x1, y1): (f64, f64),
                      merge: bool| {
            let mut v = serde_json::json!(
                {"t":"s","id":id,"pen":"HIGHLIGHTER","c":c,"w":w,"p":[x0,y0,0.5,(x0+x1)/2.0,(y0+y1)/2.0,0.5,x1,y1,0.5]}
            );
            if merge {
                v["merge"] = true.into();
            }
            serde_json::from_value::<Element>(v).unwrap()
        };
        let yellow = -256;
        let blue = -16744193;
        let mut elements = vec![
            text("titel", "Marker: sehr duenn und Ueberlagern", 40.0, 30.0, 20.0),
            text(
                "hinweis",
                "Marker-Einstellungen (Stiftmenue): Ueberlagern \"verstaerken\" oder \"gleich\"; die Wahl gilt pro Strich.
Sehr duenne Marker (1.5 bis 4) eignen sich zum Unterstreichen. Im PDF-Export liegt der Marker unter der Schrift.",
                40.0,
                64.0,
                11.0,
            ),
            text("t1", "Duenne Marker: 1.5, 2, 3, 4", 40.0, 140.0, 12.0),
            text("t2", "Verstaerken: zwei Marker uebereinander werden dunkler", 40.0, 290.0, 12.0),
            text("t3", "Gleich: zwei Marker uebereinander sehen wie eine Flaeche aus", 40.0, 440.0, 12.0),
            text("t4", "Marker unter der Schrift (auch im PDF-Export)", 40.0, 590.0, 12.0),
        ];
        for (i, w) in [1.5, 2.0, 3.0, 4.0].into_iter().enumerate() {
            let y = 175.0 + i as f64 * 22.0;
            elements.push(marker(
                format!("thin{i}"),
                yellow,
                w,
                (40.0, y),
                (300.0, y),
                false,
            ));
        }
        for (row, merge) in [(0, false), (1, true)] {
            let top = 325.0 + row as f64 * 150.0;
            for (k, c) in [yellow, blue].into_iter().enumerate() {
                // A crossing pair of each color: a horizontal and a slanted marker.
                let x = 40.0 + k as f64 * 270.0;
                elements.push(marker(
                    format!("a{row}{k}"),
                    c,
                    18.0,
                    (x, top),
                    (x + 240.0, top),
                    merge,
                ));
                elements.push(marker(
                    format!("b{row}{k}"),
                    c,
                    18.0,
                    (x + 40.0, top - 30.0),
                    (x + 190.0, top + 50.0),
                    merge,
                ));
            }
        }
        // Drawn after the ink: in the app and in the export it still lies below.
        elements.push(text(
            "under",
            "Dieser Text liegt ueber dem Marker",
            60.0,
            640.0,
            18.0,
        ));
        elements.push(marker(
            "m_under".into(),
            yellow,
            22.0,
            (50.0, 651.0),
            (400.0, 651.0),
            false,
        ));
        ed.elements_mut().extend(elements);
        ed.dirty = true;
        ed.save().unwrap();
    }
}
