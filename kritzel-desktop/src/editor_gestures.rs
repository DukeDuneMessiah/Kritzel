//! Thin binding of the shared tip gestures: provisional point and existing commands.
use super::*;
pub(super) struct PendingDot {
    pub element: Element,
    pub deadline: u64,
}
/// Grace period after stylus contact/hover during which multi-touch contacts are treated as resting palm
/// and never trigger 2-/3-finger undo/redo taps.
const PALM_TAP_COOLDOWN_S: f64 = 0.45;
/// Brief tap-vs-pan deadzone so slight finger wobble during a 2-finger undo tap does not nudge the view first.
pub(super) const TAP_DEADZONE_S: f64 = 0.16;
pub(super) const TAP_DEADZONE_PX: f32 = 12.0;

impl Editor {
    /// True while a fresh multi-finger touch is still within the short tap deadzone (so tiny finger wobble
    /// does not pan/zoom the page and swallow an intentional 2-finger undo tap).
    pub(super) fn finger_tap_pending(&self, now: f64) -> bool {
        self.finger_undo
            && self
                .finger_track
                .is_some_and(|t| now - t.start < TAP_DEADZONE_S && t.travel < TAP_DEADZONE_PX)
    }

    /// Finger gestures like the legacy Android app (`InkPageView`): short tap with two fingers = undo, with three =
    /// redo; swipe up with three fingers = copy selection, down = paste.
    pub(super) fn finger_gestures(
        &mut self,
        ui: &Ui,
        rect: Rect,
        allow: bool,
        palm_blocked: bool,
        multi: Option<egui::MultiTouchInfo>,
    ) {
        if palm_blocked || self.palm_likely_within(ui, PALM_TAP_COOLDOWN_S) {
            self.finger_track = None;
            return;
        }
        if multi.is_none() && self.finger_track.is_none() {
            return;
        }
        let now = ui.input(|i| i.time);
        let info = multi.map(|m| {
            // Pinching and rotating count as movement, otherwise a zoom or rotation would count as a tap.
            let extra = (m.zoom_delta - 1.0).abs() * 400.0 + m.rotation_delta.abs() * 200.0;
            (m.num_touches, m.center_pos, m.translation_delta, extra)
        });
        match (info, self.finger_track) {
            (Some((n, center, delta, extra)), None) if rect.contains(center) && allow => {
                self.finger_track = Some(FingerTrack {
                    start: now,
                    fingers: n,
                    center,
                    travel: delta.length() + extra,
                    delta,
                    offset: self.offset,
                    zoom: self.zoom,
                    ended: None,
                });
            }
            (Some((n, center, delta, extra)), Some(mut t)) => {
                t.fingers = t.fingers.max(n);
                t.travel += delta.length() + extra;
                t.delta += delta;
                t.center = center;
                t.ended = None;
                self.finger_track = Some(t);
            }
            (None, Some(mut t)) => {
                // One finger may still be down (lifted at slightly different times): wait for it, and count its
                // movement too. A finger that keeps panning makes it a pan.
                let (touching, moved) = ui.input(|i| (i.any_touches(), i.pointer.delta().length()));
                if touching {
                    t.ended.get_or_insert(now);
                    t.travel += moved;
                    self.finger_track = Some(t);
                    return;
                }
                self.finger_track = None;
                let (dx, dy) = (t.delta.x, t.delta.y);
                if self.finger_clipboard
                    && t.fingers >= 3
                    && dy.abs() > 70.0
                    && dy.abs() > 1.5 * dx.abs()
                {
                    let action = if dy < 0.0 {
                        super::clipboard::ClipboardAction::Copy
                    } else {
                        super::clipboard::ClipboardAction::Paste
                    };
                    if let Err(error) = self.clipboard_action(action) {
                        self.pending_toast = Some(error);
                    }
                } else if self.finger_undo
                    && self.object_touch.is_none()
                    && self.shape_touch.is_none()
                    && self.pointer.pinch.is_none()
                    && let Some(fingers) = finger_tap(
                        &t,
                        now,
                        (self.offset - t.offset).length(),
                        self.zoom - t.zoom,
                    )
                {
                    match fingers {
                        2 => self.active_mut().do_undo(),
                        3 => self.active_mut().do_redo(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn commit_pending_dot(&mut self, cancel_sequence: bool) {
        if let Some(dot) = self.pending_dot.take() {
            self.append_element(dot.element);
            if cancel_sequence {
                self.tip_gestures.cancel();
            }
        }
    }
    pub(super) fn finish_pending_dot(&mut self) {
        self.commit_pending_dot(true);
    }
    pub(super) fn tip_timer(&mut self, ctx: &egui::Context) {
        let now = (ctx.input(|i| i.time) * 1000.) as u64;
        if let Some(dot) = &self.pending_dot {
            if now >= dot.deadline {
                self.finish_pending_dot();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(dot.deadline - now));
            }
        }
        if let Some((x, y, deadline)) = self.pending_text {
            if now >= deadline {
                self.pending_text = None;
                if self.tool == Tool::Text {
                    self.open_text(x, y);
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(deadline - now));
            }
        }
    }
    /// Tool that the double tap switches into: another double tap there must also lead back out.
    fn tip_target_active(&self) -> bool {
        self.clip_mode != super::quick_clip::ClipMode::Off
            || match self.tap_action.as_str() {
                "TEXT" => self.tool == Tool::Text,
                "SHAPE" => self.tool == Tool::Shape,
                _ => false,
            }
    }
    pub(super) fn tip_begin(&mut self, now: u64, s: &crate::pen::Sample) {
        let continues = self
            .tip_gestures
            .can_continue(now, s.pos.x as f64, s.pos.y as f64);
        if self.pending_dot.is_some() && !continues {
            self.finish_pending_dot();
        }
        if !continues {
            // Another tap: open the pending text box immediately instead of losing it.
            if let Some((x, y, _)) = self.pending_text.take()
                && self.tool == Tool::Text
            {
                self.open_text(x, y);
            }
        }
        self.tip_gestures.begin(
            now,
            s.pos.x as f64,
            s.pos.y as f64,
            s.src == Source::Stift,
            matches!(self.tool, Tool::Pen(_) | Tool::Eraser | Tool::Lasso)
                || self.read_only
                || self.tip_target_active(),
        );
    }
    /// Execute a double or triple tap. `true`: the tap was a command and draws nothing.
    pub(super) fn tip_command(&mut self, result: kritzel_core::tip_gestures::TapResult) -> bool {
        use kritzel_core::tip_gestures::TapResult;
        if !matches!(result, TapResult::Double | TapResult::Triple) {
            return false;
        }
        self.pending_dot = None;
        self.pending_text = None;
        self.live = None;
        self.cancel_shape_hold();
        self.lasso = None;
        self.text_tap = None;
        self.shape_draft = None;
        self.drag_sel = None;
        self.pan_from = None;
        self.quick_clip = None;
        self.finish_erase();
        self.erasing = false;
        match result {
            TapResult::Triple if self.triple_tip => {
                self.pending_pen_action = Some("PRESET_NEXT".into())
            }
            TapResult::Double if self.double_tip => {
                self.pending_pen_action = Some(self.tap_action.clone())
            }
            _ => {}
        }
        true
    }
    pub(super) fn tip_move(&mut self, pos: Pos2) {
        if !self.tip_gestures.moved(pos.x as f64, pos.y as f64) {
            self.finish_pending_dot();
        }
    }
    pub(super) fn finish_tip_ink(
        &mut self,
        element: Element,
        result: kritzel_core::tip_gestures::TapResult,
    ) {
        if let kritzel_core::tip_gestures::TapResult::Pending { deadline_ms } = result {
            self.commit_pending_dot(false);
            self.pending_dot = Some(PendingDot {
                element,
                deadline: deadline_ms,
            });
        } else {
            self.append_element(element);
        }
    }
}

/// Was a gesture with several fingers a tap (undo/redo)? Only if it was short, the fingers hardly moved, the view
/// neither moved nor zoomed, and the last finger lifted right after the others. Returns the number of fingers.
pub(super) fn finger_tap(
    t: &FingerTrack,
    now: f64,
    view_moved: f32,
    zoom_changed: f32,
) -> Option<usize> {
    let short = now - t.start < 0.3;
    let still = t.travel < 10.0;
    let view_still = view_moved < 1.0 && zoom_changed.abs() < 1e-4;
    let together = t.ended.is_none_or(|ended| now - ended < 0.12);
    (short && still && view_still && together).then_some(t.fingers)
}

/// How soon after a finger starts drawing a second finger still turns the gesture into a pinch.
const FINGER_PINCH_S: f64 = 0.5;

impl Editor {
    /// Fingers draw ("Nur der Stift zeichnet" off): a second finger landing soon after the first turns its stroke
    /// into a pinch that zooms and moves the page (user wish 2026-12-12: fingers could no longer zoom there). The bit
    /// the first finger drew before is dropped. A second finger later in a long stroke is more likely the hand.
    pub(super) fn finger_pinch(&mut self, multi: Option<egui::MultiTouchInfo>, now: f64) {
        if multi.is_some_and(|m| m.num_touches >= 2)
            && self.live.is_some()
            && self.live_src == Some(Source::Touch)
            && self
                .finger_stroke_at
                .is_some_and(|start| now - start < FINGER_PINCH_S)
        {
            self.cancel_canvas_input();
            self.finger_stroke_at = None;
        }
    }

    pub(super) fn cancel_canvas_input(&mut self) {
        self.cancel_formula_work();
        self.pointer.rect = None;
        self.link_click = None;
        self.comment_tool_drag = None;
        if std::mem::take(&mut self.pdf_text_temp) {
            self.pdf_text_mode = false;
            self.pdf_text = None;
        }
        self.pointer.hold = None;
        self.pointer.wheel_arm = None;
        self.pointer.scale = None;
        self.pointer.rotate = None;
        self.pointer.part_button = None;
        self.pointer.pinch = None;
        self.comment_drag = None;
        self.angle_tap = None;
        self.cancel_signal_drag();
        self.quick_clip = None;
        self.cancel_object_touch();
        self.study.cancel_input();
        self.hand_tap = None;
        if self.erase_session.take().is_some_and(|s| s.changed()) {
            // What the eraser had already taken away in the picture comes back.
            self.invalidate_shapes();
        }
        self.pending_text = None;
        self.finish_pending_dot();
        self.tip_gestures.cancel();
        self.wet_mesh.clear();
        self.wet_layer.reset();
        self.marker_layer.reset();
        if let Some(pr) = &mut self.predictor {
            pr.cancel();
        }
        self.predict_origin = None;
        self.predict_time_ms = None;
        self.selection_scene = None;
        self.invalidate_shapes();
        self.ruler_drag = None;
        self.ruler_edge = None;
        self.text_tap = None;
        self.shape_draft = None;
        self.live = None;
        self.cancel_shape_hold();
        self.lasso = None;
        self.erasing = false;
        self.pan_from = None;
        self.drag_sel = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor() -> Editor {
        Editor::new(KritzelFile::new(serde_json::from_value(serde_json::json!({"id":"tips","title":"Tips","pages":[{"id":"p1","w":600,"h":800,"tpl":"BLANK"},{"id":"p2","w":600,"h":800,"tpl":"BLANK"}]})).unwrap()),None)
    }
    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx
    }
    fn frame(ed: &mut Editor, ctx: &egui::Context, time: f64, samples: Vec<crate::pen::Sample>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 860.))),
                ..Default::default()
            },
            |ui| {
                ed.editor_ui(
                    ui,
                    &Theme::LIGHT,
                    &mut Icons::default(),
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                );
            },
        );
        output.textures_delta.clear();
    }
    fn sample(phase: Phase, x: f32, y: f32, source: Source) -> crate::pen::Sample {
        crate::pen::Sample {
            time_ms: None,
            captured_at: Some(web_time::Instant::now()),
            phase,
            src: source,
            pos: pos2(x, y),
            pressure: 0.5,
        }
    }
    fn tap(ed: &mut Editor, ctx: &egui::Context, time: f64, x: f32) {
        frame(
            ed,
            ctx,
            time,
            vec![
                sample(Phase::Down, x, 200., Source::Stift),
                sample(Phase::Up, x, 200., Source::Stift),
            ],
        );
    }
    /// Visual check of highlighter shapes (line, rectangle, ellipse, arrow) with round ends.
    /// `cargo test -p kritzel-desktop --lib marker_shapes_snapshot -- --ignored`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn marker_shapes_snapshot() {
        use crate::qa_render;
        let yellow = 0xFFFFEB3Bu32 as i32 as i64;
        let shape = |id: &str, k: &str, p: &[f64]| serde_json::json!({"t": "f", "id": id, "k": k, "pen": "HIGHLIGHTER", "c": yellow, "w": 14, "p": p});
        let elements = serde_json::json!([
            shape("l", "LINE", &[60., 80., 300., 80.]),
            shape("r", "RECT", &[60., 140., 300., 300.]),
            shape("e", "DIAMOND", &[340., 140., 540., 300.]),
            shape("a", "ARROW", &[60., 380., 300., 460.]),
        ]);
        let mut ed = crate::editor::test_util::editor_with(elements, Tool::Hand);
        let ctx = context();
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1408.0, 860.0, i), |ui| {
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
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1408.0, 860.0, "marker-formen");
        // With selection: bar with color dot and width.
        ed.sel = vec!["r".into()];
        let mut output: Option<egui::FullOutput> = None;
        for i in 4..8 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1408.0, 860.0, i), |ui| {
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
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1408.0, 860.0, "auswahl-leiste");
    }

    /// Visual check of a highlighter that crosses itself: while the pen is still down and afterwards.
    /// `cargo test -p kritzel-desktop --lib marker_live_snapshot -- --ignored`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn marker_live_snapshot() {
        use crate::qa_render;
        let mut ed = editor();
        ed.tool = Tool::Pen("HIGHLIGHTER");
        let ctx = context();
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        let mut run =
            |ed: &mut Editor, i: u32, samples: Vec<crate::pen::Sample>, name: Option<&str>| {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                let out = ctx.run_ui(qa_render::input(1408.0, 860.0, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: samples.clone(),
                            near: true,
                        },
                        false,
                    );
                });
                if let Some(name) = name {
                    qa_render::save(&ctx, out, 1408.0, 860.0, name);
                    output = None;
                } else {
                    output = Some(out);
                }
            };
        run(&mut ed, 0, vec![], None);
        run(&mut ed, 1, vec![], None);
        // Loop: right, up, left and vertically back through its own line,
        // then tight arcs with dense points (like fast scribbling with a wide marker).
        let path: Vec<(f32, f32)> = (0..=40)
            .map(|k| (500.0 + k as f32 * 5.0, 400.0))
            .chain((1..=20).map(|k| (700.0, 400.0 - k as f32 * 5.0)))
            .chain((1..=20).map(|k| (700.0 - k as f32 * 5.0, 300.0)))
            .chain((1..=40).map(|k| (600.0, 300.0 + k as f32 * 5.0)))
            .chain((1..=60).map(|k| {
                let a = k as f32 * 0.21;
                (
                    600.0 + k as f32 * 2.5 + 9.0 * a.sin(),
                    500.0 + 9.0 * a.cos() - 9.0,
                )
            }))
            .collect();
        let mut frame_no = 2;
        for (k, chunk) in path.chunks(6).enumerate() {
            let samples = chunk
                .iter()
                .enumerate()
                .map(|(j, &(x, y))| {
                    let phase = if k == 0 && j == 0 {
                        Phase::Down
                    } else {
                        Phase::Move
                    };
                    sample(phase, x, y, Source::Stift)
                })
                .collect();
            run(&mut ed, frame_no, samples, None);
            frame_no += 1;
        }
        run(&mut ed, frame_no, vec![], Some("marker-live"));
        frame_no += 1;
        // Hold the pen still (like on the device, with slight jitter), with real time.
        let (hx, hy) = *path.last().unwrap();
        for k in 0..90u32 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            let jitter = if k % 2 == 0 { 0.3 } else { -0.3 };
            let name = match k {
                30 => Some("marker-halten-0.5s"),
                89 => Some("marker-halten-1.5s"),
                _ => None,
            };
            run(
                &mut ed,
                frame_no,
                vec![sample(Phase::Move, hx + jitter, hy, Source::Stift)],
                name,
            );
            frame_no += 1;
        }
        let (x, y) = *path.last().unwrap();
        run(
            &mut ed,
            frame_no,
            vec![sample(Phase::Up, x, y, Source::Stift)],
            None,
        );
        for i in 1..4 {
            run(&mut ed, frame_no + i, vec![], None);
        }
        run(&mut ed, frame_no + 4, vec![], Some("marker-fertig"));
    }

    #[test]
    fn double_and_triple_taps_change_tools_without_ink_or_undo_entries() {
        let mut ed = editor();
        let ctx = context();
        tap(&mut ed, &ctx, 0., 500.);
        assert!(ed.pending_dot.is_some());
        assert!(ed.elements().is_empty());
        assert!(ed.undo.is_empty());
        tap(&mut ed, &ctx, 0.2, 501.);
        assert!(ed.tool == Tool::Eraser);
        assert!(ed.pending_dot.is_none());
        assert!(ed.elements().is_empty());
        tap(&mut ed, &ctx, 0.4, 502.);
        assert!(ed.tool == Tool::Pen("FOUNTAIN"));
        assert!(ed.elements().is_empty());
        assert!(ed.undo.is_empty());
        assert!(!ed.dirty);
    }
    /// A tool chosen by double tap (text, shapes) is left with a second double tap.
    #[test]
    fn a_second_double_tap_leaves_the_text_and_shape_tools_again() {
        for (action, tool) in [("TEXT", Tool::Text), ("SHAPE", Tool::Shape)] {
            let mut ed = editor();
            ed.tap_action = action.into();
            let ctx = context();
            tap(&mut ed, &ctx, 0., 500.);
            tap(&mut ed, &ctx, 0.2, 501.);
            assert!(ed.tool == tool, "{action}: eingeschaltet");
            tap(&mut ed, &ctx, 2., 500.);
            tap(&mut ed, &ctx, 2.2, 501.);
            assert!(ed.tool == Tool::Pen("BALLPOINT"), "{action}: wieder zurück");
            assert!(ed.text_edit.is_none(), "{action}: kein Textfeld");
            assert!(ed.elements().is_empty());
            // A simple tap with the text tool opens the box after the waiting time.
            if tool == Tool::Text {
                ed.select_tool(Tool::Text);
                tap(&mut ed, &ctx, 4., 500.);
                frame(&mut ed, &ctx, 4.6, vec![]);
                assert!(ed.text_edit.is_some(), "Textfeld nach einem Tipp");
            }
        }
    }
    #[test]
    fn single_dot_timer_and_save_page_change_preserve_ink_once() {
        let mut ed = editor();
        let ctx = context();
        tap(&mut ed, &ctx, 0., 500.);
        frame(&mut ed, &ctx, 0.5, vec![]);
        assert_eq!(ed.elements().len(), 1);
        assert_eq!(ed.undo.len(), 1);
        assert!(ed.pending_dot.is_none());
        ed.do_undo();
        assert!(ed.elements().is_empty());
        ed.do_redo();
        assert_eq!(ed.elements().len(), 1);
        tap(&mut ed, &ctx, 1., 550.);
        assert!(ed.pending_dot.is_some());
        ed.go(1);
        assert_eq!(ed.file.pages["p1"].elements.len(), 2);
        assert!(ed.elements().is_empty());
        tap(&mut ed, &ctx, 2., 500.);
        ed.save().unwrap();
        assert!(ed.pending_dot.is_none());
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert_eq!(reopened.pages["p2"].elements.len(), 1);
    }
    #[test]
    fn colon_and_real_strokes_are_not_consumed_as_tip_gestures() {
        let mut ed = editor();
        let ctx = context();
        tap(&mut ed, &ctx, 0., 500.);
        tap(&mut ed, &ctx, 0.2, 520.);
        frame(&mut ed, &ctx, 0.8, vec![]);
        assert_eq!(ed.elements().len(), 2);
        assert_eq!(ed.undo.len(), 2);
        assert!(ed.tool == Tool::Pen("BALLPOINT"));
        frame(
            &mut ed,
            &ctx,
            1.,
            vec![
                sample(Phase::Down, 500., 300., Source::Stift),
                sample(Phase::Move, 550., 310., Source::Stift),
                sample(Phase::Up, 580., 320., Source::Stift),
            ],
        );
        assert_eq!(ed.elements().len(), 3);
        assert!(ed.pending_dot.is_none());
        // With "Nur der Stift zeichnet" (only the pen draws) the mouse selects; without this setting it draws a dot.
        ed.stylus_only = false;
        frame(
            &mut ed,
            &ctx,
            2.,
            vec![
                sample(Phase::Down, 500., 400., Source::Maus),
                sample(Phase::Up, 500., 400., Source::Maus),
            ],
        );
        assert_eq!(ed.elements().len(), 4);
        assert!(ed.pending_dot.is_none());
    }
    #[test]
    fn right_notebook_taps_use_shared_tools_and_keep_both_histories_clean() {
        let mut ed = editor();
        ed.split.open = true;
        ed.split.editor = Some(Box::new(editor()));
        let ctx = context();
        tap(&mut ed, &ctx, 0., 1050.);
        assert!(ed.split.editor.as_ref().unwrap().pending_dot.is_some());
        tap(&mut ed, &ctx, 0.2, 1051.);
        assert!(ed.tool == Tool::Eraser);
        tap(&mut ed, &ctx, 0.4, 1052.);
        frame(&mut ed, &ctx, 0.5, vec![]);
        assert!(ed.tool == Tool::Pen("FOUNTAIN"));
        let right = ed.split.editor.as_ref().unwrap();
        assert!(right.tool == ed.tool);
        assert!(right.elements().is_empty());
        assert!(right.undo.is_empty());
        assert!(ed.undo.is_empty());
    }
    #[test]
    fn modal_open_mid_stroke_cancels_both_canvases_and_preserves_completed_dots() {
        for x in [500., 1050.] {
            let mut ed = editor();
            ed.split.open = true;
            ed.split.editor = Some(Box::new(editor()));
            let ctx = context();
            frame(
                &mut ed,
                &ctx,
                0.,
                vec![sample(Phase::Down, x, 200., Source::Stift)],
            );
            ed.input_blocked = true;
            frame(
                &mut ed,
                &ctx,
                0.1,
                vec![
                    sample(Phase::Move, x + 30., 220., Source::Stift),
                    sample(Phase::Up, x + 40., 220., Source::Stift),
                ],
            );
            assert!(ed.elements().is_empty());
            assert!(ed.split.editor.as_ref().unwrap().elements().is_empty());
            assert!(!ed.drawing());
        }
        let mut ed = editor();
        let ctx = context();
        tap(&mut ed, &ctx, 0., 500.);
        ed.input_blocked = true;
        frame(&mut ed, &ctx, 0.1, vec![]);
        assert_eq!(ed.elements().len(), 1);
        assert_eq!(ed.undo.len(), 1);
        assert!(ed.pending_dot.is_none());
    }
    #[test]
    fn hardware_eraser_hold_commits_the_previous_dot_before_starting_an_erase_session() {
        let mut ed = editor();
        let ctx = context();
        tap(&mut ed, &ctx, 0., 500.);
        assert!(ed.pending_dot.is_some());
        ed.pen_action("ERASER", Some(true)).unwrap();
        assert!(ed.pending_dot.is_none());
        assert_eq!(ed.elements().len(), 1);
        assert_eq!(ed.undo.len(), 1);
        ed.pen_action("ERASER", Some(false)).unwrap();
        assert_eq!(ed.elements().len(), 1);
    }
}

#[cfg(test)]
mod finger_tap_tests {
    use super::*;

    fn track(start: f64, travel: f32, ended: Option<f64>) -> FingerTrack {
        FingerTrack {
            start,
            fingers: 2,
            center: Pos2::ZERO,
            travel,
            delta: Vec2::ZERO,
            offset: Vec2::ZERO,
            zoom: 1.0,
            ended,
        }
    }

    #[test]
    fn a_short_nudge_that_moves_the_view_never_undoes() {
        // A real tap: short, still, view unchanged, both fingers up together.
        assert_eq!(finger_tap(&track(0.0, 2.0, None), 0.15, 0.0, 0.0), Some(2));
        // Bug 2026-11-19: a short pan of a few points with two fingers undid the last stroke.
        assert_eq!(
            finger_tap(&track(0.0, 8.0, None), 0.2, 8.0, 0.0),
            None,
            "view moved"
        );
        assert_eq!(
            finger_tap(&track(0.0, 2.0, None), 0.2, 0.0, 0.02),
            None,
            "zoomed"
        );
        // One finger lifted early and the other kept going.
        assert_eq!(
            finger_tap(&track(0.0, 2.0, Some(0.1)), 0.4, 0.0, 0.0),
            None,
            "too long"
        );
        assert_eq!(
            finger_tap(&track(0.0, 2.0, Some(0.1)), 0.28, 0.0, 0.0),
            None,
            "lifted apart"
        );
        assert_eq!(
            finger_tap(&track(0.0, 12.0, None), 0.2, 0.0, 0.0),
            None,
            "fingers moved"
        );
        assert_eq!(
            finger_tap(&track(0.0, 2.0, None), 0.5, 0.0, 0.0),
            None,
            "held too long"
        );
    }

    /// User wish 2026-12-12: with "Nur der Stift zeichnet" off the finger draws, but two fingers still zoom and move
    /// the page. The bit the first finger drew before the second one landed is dropped.
    #[test]
    fn a_second_finger_turns_a_finger_stroke_into_a_zoom() {
        let ctx = egui::Context::default();
        let mut ed =
            super::super::test_util::editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.stylus_only = false;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let run = |ed: &mut Editor,
                   time: f64,
                   events: Vec<egui::Event>,
                   samples: Vec<crate::pen::Sample>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ed.canvas(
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
            out.textures_delta.clear();
        };
        let finger = |id: u64, phase: egui::TouchPhase, x: f32| egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: pos2(x, 300.0),
            force: None,
        };
        let first = |phase: crate::pen::Phase, x: f32| crate::pen::Sample {
            time_ms: None,
            captured_at: None,
            phase,
            src: Source::Touch,
            pos: pos2(x, 300.0),
            pressure: 0.5,
        };
        run(&mut ed, 0.0, vec![], vec![]);
        // One finger draws.
        run(
            &mut ed,
            1.0,
            vec![
                egui::Event::PointerMoved(pos2(300.0, 300.0)),
                finger(1, egui::TouchPhase::Start, 300.0),
            ],
            vec![first(crate::pen::Phase::Down, 300.0)],
        );
        run(
            &mut ed,
            1.02,
            vec![finger(1, egui::TouchPhase::Move, 305.0)],
            vec![first(crate::pen::Phase::Move, 305.0)],
        );
        assert!(ed.live.is_some(), "the finger draws");
        // A second finger lands and both spread apart.
        let zoom = ed.zoom;
        run(
            &mut ed,
            1.05,
            vec![
                finger(1, egui::TouchPhase::Move, 305.0),
                finger(2, egui::TouchPhase::Start, 405.0),
            ],
            vec![first(crate::pen::Phase::Move, 305.0)],
        );
        let mut time = 1.05;
        for k in 1..=8 {
            time += 0.016;
            let d = k as f32 * 10.0;
            run(
                &mut ed,
                time,
                vec![
                    finger(1, egui::TouchPhase::Move, 305.0 - d),
                    finger(2, egui::TouchPhase::Move, 405.0 + d),
                ],
                vec![first(crate::pen::Phase::Move, 305.0 - d)],
            );
        }
        run(
            &mut ed,
            time + 0.016,
            vec![
                finger(1, egui::TouchPhase::End, 225.0),
                finger(2, egui::TouchPhase::End, 485.0),
            ],
            vec![first(crate::pen::Phase::Up, 225.0)],
        );
        run(&mut ed, time + 0.05, vec![], vec![]);
        assert!(ed.zoom > zoom * 1.3, "zoomed: {zoom} → {}", ed.zoom);
        assert!(ed.live.is_none());
        assert!(ed.elements().is_empty(), "the pinch draws nothing");
        assert!(ed.undo.is_empty());
    }

    /// Regression test (GitHub #2(1)): a palm resting/shifting during or right after a stylus stroke
    /// must never trigger a 2-finger undo tap; a clean 2-finger tap after the cooldown still undoes.
    #[test]
    fn palm_after_stylus_never_triggers_two_finger_undo() {
        let ctx = egui::Context::default();
        let mut ed =
            super::super::test_util::editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let run = |ed: &mut Editor,
                   time: f64,
                   events: Vec<egui::Event>,
                   pen_samples: Vec<crate::pen::Sample>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ed.canvas(
                        ui,
                        &Theme::LIGHT,
                        &PenFrame {
                            samples: pen_samples.clone(),
                            near: false,
                        },
                        false,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
        };
        let touch_ev = |id: u64, phase: egui::TouchPhase, pos: Pos2| egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        };
        let pen_sample = |phase: crate::pen::Phase, pos: Pos2| crate::pen::Sample {
            time_ms: None,
            captured_at: None,
            phase,
            src: Source::Stift,
            pos,
            pressure: 0.6,
        };

        // Draw a stroke with stylus at t = 0.0..0.1.
        run(
            &mut ed,
            0.0,
            vec![],
            vec![pen_sample(crate::pen::Phase::Down, pos2(150.0, 150.0))],
        );
        run(
            &mut ed,
            0.05,
            vec![],
            vec![pen_sample(crate::pen::Phase::Move, pos2(250.0, 150.0))],
        );
        run(
            &mut ed,
            0.10,
            vec![],
            vec![pen_sample(crate::pen::Phase::Up, pos2(300.0, 150.0))],
        );
        assert_eq!(ed.elements().len(), 1);

        // Immediately afterwards (t = 0.20, within palm cooldown): two palm contacts tap and lift.
        run(
            &mut ed,
            0.20,
            vec![
                egui::Event::PointerMoved(pos2(400.0, 400.0)),
                touch_ev(1, egui::TouchPhase::Start, pos2(400.0, 400.0)),
                touch_ev(2, egui::TouchPhase::Start, pos2(460.0, 410.0)),
            ],
            vec![],
        );
        run(
            &mut ed,
            0.28,
            vec![
                touch_ev(1, egui::TouchPhase::End, pos2(400.0, 400.0)),
                touch_ev(2, egui::TouchPhase::End, pos2(460.0, 410.0)),
            ],
            vec![],
        );
        assert_eq!(
            ed.elements().len(),
            1,
            "palm contacts right after writing must not undo the stroke"
        );

        // Well after the cooldown (t = 1.0): an intentional 2-finger tap with slight 2px wobble undoes cleanly
        // without panning the page.
        let offset_before = ed.offset;
        run(
            &mut ed,
            1.00,
            vec![
                egui::Event::PointerMoved(pos2(400.0, 400.0)),
                touch_ev(3, egui::TouchPhase::Start, pos2(400.0, 400.0)),
                touch_ev(4, egui::TouchPhase::Start, pos2(480.0, 400.0)),
            ],
            vec![],
        );
        run(
            &mut ed,
            1.05,
            vec![
                touch_ev(3, egui::TouchPhase::Move, pos2(402.0, 401.0)),
                touch_ev(4, egui::TouchPhase::Move, pos2(482.0, 401.0)),
            ],
            vec![],
        );
        run(
            &mut ed,
            1.10,
            vec![
                touch_ev(3, egui::TouchPhase::End, pos2(402.0, 401.0)),
                touch_ev(4, egui::TouchPhase::End, pos2(482.0, 401.0)),
            ],
            vec![],
        );
        run(&mut ed, 1.12, vec![], vec![]);
        assert_eq!(
            ed.offset, offset_before,
            "2-finger tap wobble must not pan view"
        );
        assert_eq!(ed.elements().len(), 0, "intentional 2-finger tap must undo");
    }
}

#[cfg(test)]
mod cancel_tests {
    use super::super::test_util::{editor_with, frame_with, pen, touch};
    use super::*;
    use crate::pen::Phase;

    fn strokes(ed: &Editor) -> usize {
        ed.elements()
            .iter()
            .filter(|e| matches!(e, Element::Stroke(_)))
            .count()
    }

    #[test]
    fn interrupted_rectangle_does_not_take_the_next_pen_stroke() {
        for lost_focus in [true, false] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
            ed.zoom = 1.;
            ed.offset = Vec2::ZERO;
            ed.begin_rect_select(pos2(150., 120.), 150., 120.);
            if lost_focus {
                ed.cancel_canvas_input();
                assert!(ed.pointer.rect.is_none());
            }
            frame_with(
                &mut ed,
                &ctx,
                vec![],
                vec![
                    pen(Phase::Down, pos2(180., 220.)),
                    pen(Phase::Move, pos2(220., 240.)),
                    pen(Phase::Up, pos2(250., 245.)),
                ],
            );
            assert!(ed.pointer.rect.is_none() && ed.live.is_none());
            assert_eq!(strokes(&ed), 1);
        }
    }

    #[test]
    fn palm_move_and_release_cannot_supply_pen_points_or_finish_the_stroke() {
        for stylus_only in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
            ed.stylus_only = stylus_only;
            ed.pen_dash = 2;
            ed.double_tip = false;
            ed.triple_tip = false;
            ed.zoom = 1.0;
            ed.offset = Vec2::ZERO;
            frame_with(
                &mut ed,
                &ctx,
                vec![],
                vec![pen(Phase::Down, pos2(180., 220.))],
            );
            let view = ed.offset;
            let before = ed.live.clone();
            frame_with(
                &mut ed,
                &ctx,
                vec![],
                vec![
                    touch(Phase::Down, pos2(540., 450.), 0.0),
                    touch(Phase::Move, pos2(570., 510.), 0.0),
                    touch(Phase::Up, pos2(570., 510.), 0.0),
                ],
            );
            assert_eq!(ed.live, before);
            assert_eq!(ed.offset, view);
            frame_with(
                &mut ed,
                &ctx,
                vec![],
                vec![pen(Phase::Move, pos2(210., 220.))],
            );
            frame_with(
                &mut ed,
                &ctx,
                vec![],
                vec![pen(Phase::Up, pos2(210., 220.))],
            );
            let [Element::Stroke(stroke)] = ed.elements() else {
                panic!("one pen stroke expected");
            };
            assert_eq!(stroke.d, Some(2));
            assert_eq!(stroke.p.len(), 6);
        }
    }

    /// User report 2026-12-12: with the palm on the display while writing the page jumped forward. The hand lands
    /// first and slides; only when the pen comes close is the contact known as the palm. Its swipe is undone.
    #[test]
    fn a_palm_that_landed_before_the_pen_puts_the_view_back_and_cannot_flip_the_page() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.stylus_only = true;
        ed.double_tip = false;
        ed.triple_tip = false;
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let view = (ed.offset, ed.zoom, ed.page);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                touch(Phase::Down, pos2(540., 450.), 0.0),
                touch(Phase::Move, pos2(545., 330.), 0.0),
                touch(Phase::Move, pos2(550., 200.), 0.0),
            ],
        );
        assert_ne!(
            ed.offset, view.0,
            "the hand moved the view before it was known as the palm"
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Down, pos2(180., 220.))],
        );
        assert_eq!((ed.offset, ed.zoom, ed.page), view);
        assert_eq!(ed.flip_over, 0.0);
        assert!(ed.pan_from.is_none());
    }

    #[test]
    fn a_resting_palm_stays_blocked_after_the_pen_lifts_until_the_whole_touch_ends() {
        let mut pointer = super::super::pointer::Pointer::default();
        assert!(!pointer.block_palm_touch(false, false));
        assert!(pointer.block_palm_touch(true, true));
        assert!(pointer.block_palm_touch(true, false));
        assert!(pointer.block_palm_touch(true, false));
        assert!(pointer.block_palm_touch(false, false));
        assert!(!pointer.block_palm_touch(true, false));
    }

    /// Bug 2026-11-19: written ink sometimes vanished when the view was moved right after writing.
    #[test]
    fn a_cancel_never_throws_away_written_pen_ink() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let line: Vec<Pos2> = (0..12)
            .map(|i| pos2(100.0 + i as f32 * 8.0, 200.0))
            .collect();
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, line[0])]);
        for p in &line[1..6] {
            frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Move, *p)]);
        }
        // A finger is cancelled (palm, second hand) in the middle of the stroke: the stroke goes on.
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![touch(Phase::Cancel, pos2(f32::NAN, 0.0), 0.0)],
        );
        assert!(ed.live.is_some(), "pen stroke keeps running");
        for p in &line[6..] {
            frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Move, *p)]);
        }
        // The pen leaves without a lift event: what was written stays.
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Cancel, *line.last().unwrap())],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.live.is_none());
        assert_eq!(strokes(&ed), 1, "stroke kept");
        // A finger cancel without a running pen stroke changes nothing.
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![touch(Phase::Cancel, pos2(f32::NAN, 0.0), 0.0)],
        );
        assert_eq!(strokes(&ed), 1);
    }

    /// Robustness against every kind of input (user report 2026-11-20: after a while nothing could be clicked any
    /// more): random gestures with mouse, finger (also two fingers), pen, wheel and zoom, with every tool, also with
    /// lost releases and cancels. Afterwards nothing may be stuck: a cancel per source frees everything, the pen
    /// writes again and the wheel moves the view. A short run by default; the long one (12 rounds of 160 steps, about
    /// 5 minutes in the debug build): `KRITZEL_FUZZ_ROUNDS=12 KRITZEL_FUZZ_STEPS=160 cargo test -p kritzel-desktop
    /// --lib random_input_of_every_kind`.
    #[test]
    fn random_input_of_every_kind_never_gets_stuck() {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                self.0 >> 33
            }
            fn below(&mut self, n: u64) -> u64 {
                self.next() % n
            }
            fn coord(&mut self, max: f32) -> f32 {
                (self.below(1000) as f32 / 1000.0) * max
            }
        }
        fn run(
            ed: &mut Editor,
            ctx: &egui::Context,
            time: f64,
            samples: Vec<crate::pen::Sample>,
            events: Vec<egui::Event>,
        ) {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 860.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut Icons::default(),
                        &PenFrame {
                            samples: samples.clone(),
                            near: false,
                        },
                        false,
                    );
                },
            );
            output.textures_delta.clear();
        }
        fn editor() -> Editor {
            let meta = serde_json::json!({"id": "fuzz", "title": "Fuzz", "pages": [
                {"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"},
                {"id": "p2", "w": 600, "h": 800, "tpl": "BLANK"}
            ]});
            Editor::new(
                KritzelFile::new(serde_json::from_value(meta).unwrap()),
                None,
            )
        }
        fn context() -> egui::Context {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            ctx
        }
        fn sample(phase: Phase, x: f32, y: f32, src: Source) -> crate::pen::Sample {
            crate::pen::Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                phase,
                src,
                pos: pos2(x, y),
                pressure: 0.5,
            }
        }
        let sources = [Source::Maus, Source::Touch, Source::Stift];
        let tools = [
            Tool::Hand,
            Tool::Pen("BALLPOINT"),
            Tool::Pen("HIGHLIGHTER"),
            Tool::Eraser,
            Tool::Lasso,
            Tool::Shape,
        ];
        let env = |key: &str, default: u64| {
            std::env::var(key)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default)
        };
        let (rounds, steps) = (env("KRITZEL_FUZZ_ROUNDS", 1), env("KRITZEL_FUZZ_STEPS", 60));
        // Reproduce one failing sequence without replaying all earlier ones.
        let first = env("KRITZEL_FUZZ_FIRST", 1);
        for seed in first..first.saturating_add(rounds) {
            let mut rng = Rng(seed);
            let mut ed = editor();
            let ctx = context();
            let time = std::cell::Cell::new(0.0);
            let step = |ed: &mut Editor, samples, events| {
                time.set(time.get() + 1.0 / 60.0);
                run(ed, &ctx, time.get(), samples, events);
            };
            step(&mut ed, vec![], vec![]);
            for _ in 0..steps {
                let kind = rng.below(100);
                if kind < 50 {
                    // One gesture: down, moves, then mostly up, sometimes lost or cancelled.
                    let src = sources[rng.below(3) as usize];
                    let (mut x, mut y) = (rng.coord(1400.0), rng.coord(860.0));
                    step(&mut ed, vec![sample(Phase::Down, x, y, src)], vec![]);
                    for _ in 0..rng.below(8) {
                        x += rng.coord(60.0) - 30.0;
                        y += rng.coord(60.0) - 30.0;
                        step(&mut ed, vec![sample(Phase::Move, x, y, src)], vec![]);
                    }
                    match rng.below(20) {
                        0 => {}
                        1 => step(&mut ed, vec![sample(Phase::Cancel, x, y, src)], vec![]),
                        _ => step(&mut ed, vec![sample(Phase::Up, x, y, src)], vec![]),
                    }
                } else if kind < 60 {
                    ed.select_tool(tools[rng.below(tools.len() as u64) as usize]);
                    step(&mut ed, vec![], vec![]);
                } else if kind < 68 {
                    // Two fingers: egui sees both, the first finger also arrives as a touch sample.
                    let (x, y) = (rng.coord(1200.0) + 100.0, rng.coord(600.0) + 120.0);
                    let touch =
                        |id: u64, phase: egui::TouchPhase, x: f32, y: f32| egui::Event::Touch {
                            device_id: egui::TouchDeviceId(1),
                            id: egui::TouchId(id),
                            phase,
                            pos: pos2(x, y),
                            force: None,
                        };
                    step(
                        &mut ed,
                        vec![sample(Phase::Down, x, y, Source::Touch)],
                        vec![
                            touch(1, egui::TouchPhase::Start, x, y),
                            touch(2, egui::TouchPhase::Start, x + 80.0, y),
                        ],
                    );
                    let spread = rng.coord(60.0) - 30.0;
                    for k in 1..=4 {
                        let d = k as f32 * 6.0;
                        step(
                            &mut ed,
                            vec![sample(Phase::Move, x + d, y + d, Source::Touch)],
                            vec![
                                touch(1, egui::TouchPhase::Move, x + d, y + d),
                                touch(2, egui::TouchPhase::Move, x + 80.0 + d + spread, y + d),
                            ],
                        );
                    }
                    step(
                        &mut ed,
                        vec![sample(Phase::Up, x + 24.0, y + 24.0, Source::Touch)],
                        vec![
                            touch(1, egui::TouchPhase::End, x + 24.0, y + 24.0),
                            touch(2, egui::TouchPhase::End, x + 104.0, y + 24.0),
                        ],
                    );
                } else if kind < 76 {
                    let at = pos2(rng.coord(1200.0) + 100.0, rng.coord(600.0) + 120.0);
                    let wheel = egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(rng.coord(80.0) - 40.0, rng.coord(80.0) - 40.0),
                        modifiers: Default::default(),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    };
                    step(&mut ed, vec![], vec![egui::Event::PointerMoved(at), wheel]);
                } else if kind < 80 {
                    let at = pos2(rng.coord(1200.0) + 100.0, rng.coord(600.0) + 120.0);
                    let factor = 0.8 + rng.coord(0.4);
                    step(
                        &mut ed,
                        vec![],
                        vec![egui::Event::PointerMoved(at), egui::Event::Zoom(factor)],
                    );
                } else if kind < 85 {
                    ed.sel = ed
                        .elements()
                        .iter()
                        .filter_map(|e| e.id().map(String::from))
                        .collect();
                    step(&mut ed, vec![], vec![]);
                } else if kind < 90 {
                    if rng.below(2) == 0 {
                        ed.do_undo();
                    } else {
                        ed.do_redo();
                    }
                    step(&mut ed, vec![], vec![]);
                } else if kind < 94 {
                    // Long pause (time jump), e.g. hold timers.
                    time.set(time.get() + rng.coord(3.0) as f64);
                    step(&mut ed, vec![], vec![]);
                } else {
                    // Window loses focus: PenInput cancels every source.
                    let cancels = sources
                        .iter()
                        .map(|&src| sample(Phase::Cancel, 700.0, 400.0, src))
                        .collect();
                    step(&mut ed, cancels, vec![egui::Event::WindowFocused(false)]);
                }
            }
            // Release everything as losing the focus does, then nothing may be left hanging.
            let cancels: Vec<_> = sources
                .iter()
                .map(|&src| sample(Phase::Cancel, 700.0, 400.0, src))
                .collect();
            step(&mut ed, cancels, vec![egui::Event::WindowFocused(false)]);
            for _ in 0..3 {
                step(&mut ed, vec![], vec![]);
            }
            let at = format!("seed {seed}");
            assert!(ed.pointer.rect.is_none(), "{at}: selection rectangle hangs");
            assert!(ed.live.is_none(), "{at}: stroke hangs");
            assert!(ed.drag_sel.is_none(), "{at}: selection drag hangs");
            assert!(
                ed.object_touch.is_none() && ed.shape_touch.is_none(),
                "{at}: object grip hangs"
            );
            assert!(
                ed.pan_from.is_none() && ed.lasso.is_none(),
                "{at}: pan or lasso hangs"
            );
            assert!(
                ed.study.drag.is_none() && ed.ruler_drag.is_none(),
                "{at}: drag hangs"
            );
            // A menu left open by a long press closes with a tap beside it, like any menu.
            if ed.pointer.menu.is_some() || ed.object_context.is_some() {
                let beside = pos2(4.0, 852.0);
                for pressed in [true, false] {
                    let button = egui::Event::PointerButton {
                        pos: beside,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    };
                    step(
                        &mut ed,
                        vec![],
                        vec![egui::Event::PointerMoved(beside), button],
                    );
                }
                step(&mut ed, vec![], vec![]);
                assert!(
                    ed.pointer.menu.is_none() && ed.object_context.is_none(),
                    "{at}: the menu does not close"
                );
            }
            // The pen writes again.
            ed.sel.clear();
            ed.select_tool(Tool::Pen("BALLPOINT"));
            step(&mut ed, vec![], vec![]);
            let before = strokes(&ed);
            let line: Vec<_> = (0..12)
                .map(|k| {
                    let phase = match k {
                        0 => Phase::Down,
                        11 => Phase::Up,
                        _ => Phase::Move,
                    };
                    sample(
                        phase,
                        500.0 + k as f32 * 12.0,
                        430.0 + k as f32 * 3.0,
                        Source::Stift,
                    )
                })
                .collect();
            for s in line {
                step(&mut ed, vec![s], vec![]);
            }
            assert_eq!(strokes(&ed), before + 1, "{at}: the pen no longer writes");
            // The wheel moves the view.
            let offset = ed.offset;
            step(
                &mut ed,
                vec![],
                vec![
                    egui::Event::PointerMoved(pos2(700.0, 400.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -60.0),
                        modifiers: Default::default(),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ],
            );
            for _ in 0..4 {
                step(
                    &mut ed,
                    vec![],
                    vec![egui::Event::PointerMoved(pos2(700.0, 400.0))],
                );
            }
            assert_ne!(ed.offset, offset, "{at}: the view no longer moves");
        }
    }
}
