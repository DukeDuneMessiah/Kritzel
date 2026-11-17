//! Thin binding of the shared tip gestures: provisional point and existing commands.
use super::*;
pub(super) struct PendingDot {
    pub element: Element,
    pub deadline: u64,
}
impl Editor {
    /// Finger gestures like the legacy Android app (`InkPageView`): short tap with two fingers = undo, with three =
    /// redo; swipe up with three fingers = copy selection, down = paste.
    pub(super) fn finger_gestures(
        &mut self,
        ui: &Ui,
        rect: Rect,
        allow: bool,
        multi: Option<egui::MultiTouchInfo>,
    ) {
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
                });
            }
            (Some((n, center, delta, extra)), Some(mut t)) => {
                t.fingers = t.fingers.max(n);
                t.travel += delta.length() + extra;
                t.delta += delta;
                t.center = center;
                self.finger_track = Some(t);
            }
            (None, Some(t)) => {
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
                    && now - t.start < 0.35
                    && t.travel < 16.0
                    && self.object_touch.is_none()
                    && self.shape_touch.is_none()
                    && self.pointer.pinch.is_none()
                {
                    match t.fingers {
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

impl Editor {
    pub(super) fn cancel_canvas_input(&mut self) {
        self.pointer.hold = None;
        self.pointer.scale = None;
        self.pointer.rotate = None;
        self.pointer.pinch = None;
        self.comment_drag = None;
        self.quick_clip = None;
        self.cancel_object_touch();
        self.study.cancel_input();
        self.hand_tap = None;
        self.erase_session = None;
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
