//! Thin desktop binding of the shared button rules to existing editor commands.
use super::*;
impl App {
    pub(super) fn handle_pen_signals(&mut self, ctx: &egui::Context) {
        let now = self.input_clock.elapsed().as_millis() as u64;
        let mut actions = self.pen_router.configure(&self.cfg.settings);
        let signals = std::mem::take(&mut self.pen.signals);
        #[cfg(windows)]
        for (signal, down) in &signals {
            if signal.starts_with("BTN:") {
                crate::pen_button_diag::log(format_args!("Kritzel {signal} down={down}"));
            }
        }
        let focused = ctx.input(|i| i.focused);
        for (signal, down) in &signals {
            if *down {
                if let Some((last, at)) = &self.last_pen_press
                    && last == signal
                {
                    self.pen_press_gap = Some((signal.clone(), now.saturating_sub(*at)));
                }
                self.last_pen_press = Some((signal.clone(), now));
            }
        }
        if self.settings_open || self.location_dialog_open() || !focused {
            actions.extend(self.pen_router.cancel());
            if let Some(ed) = &mut self.editor {
                ed.release_pen_hold();
            }
            for (signal, down) in signals {
                if down {
                    self.last_pen_signal = Some(signal.clone());
                    if self.learn_pen && self.settings_open {
                        let mut bindings = self.cfg.settings.effective_bindings();
                        if !bindings.iter().any(|b| b.signal == signal) {
                            bindings.push(kritzel_core::settings::PenBinding {
                                signal,
                                action: self.cfg.settings.pen_action.clone(),
                                hold: false,
                                extra: Default::default(),
                            });
                            self.cfg.settings.pen_bindings = Some(bindings);
                            if let Err(e) = self.cfg.save() {
                                self.toast(e);
                            }
                        }
                        self.learn_pen = false;
                    }
                }
            }
            return;
        }
        for (signal, down) in signals {
            if down {
                self.last_pen_signal = Some(signal.clone());
            }
            actions.extend(self.pen_router.emit(&signal, down, now));
        }
        // A custom single-press assignment of the second button takes precedence over the pen's eraser. A
        // double-click alone leaves the eraser in place while holding.
        if self.pen_router.has_single("BTN:SECONDARY") {
            self.pen.eraser = false;
        }
        actions.extend(self.pen_router.tick(now));
        if let Some(deadline) = self.pen_router.deadline() {
            ctx.request_repaint_after(Duration::from_millis(deadline.saturating_sub(now)));
        }
        for action in actions {
            // Screen clip from another program: the app starts the system tool (Kritzel steps aside first).
            if action.id == "SCREEN_CLIP" {
                if action.held != Some(false) {
                    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                    if let Err(e) = self.screen_clip.start(ctx, true) {
                        self.toast(e);
                    }
                }
                continue;
            }
            if let Some(ed) = &mut self.editor {
                if let Err(e) = ed.pen_action(&action.id, action.held) {
                    self.toast(e);
                }
            } else if action.held != Some(false)
                && (action.id == "QUICK_NOTE" || self.cfg.settings.quick_pen_button)
            {
                self.new_note(true, None);
            }
        }
    }
}
