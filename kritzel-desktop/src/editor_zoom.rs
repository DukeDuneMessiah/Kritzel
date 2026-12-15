//! Zoom at the bottom right, left of the page numbers (like PowerPoint or a picture viewer): − / + step the zoom,
//! the percentage opens presets and a field to type a value, the last button fits the page (user request
//! 2026-11-24). 100 % is one page point per screen point.

use super::*;

/// Preset zoom levels in percent.
const PRESETS: [u32; 7] = [50, 75, 100, 125, 150, 200, 300];
/// Zoom range (as for the wheel and pinch).
const MIN: f32 = 0.1;
const MAX: f32 = 8.0;

/// Width and height of the zoom pill (screen points).
const PILL_W: f32 = 196.0;
const PILL_H: f32 = 46.0;

impl Editor {
    /// The page pill at the bottom right (page arrows and "1 / 3").
    pub(super) fn nav_rect(canvas: Rect) -> Rect {
        Rect::from_min_size(
            canvas.right_bottom() - vec2(16.0 + 120.0, 16.0 + 46.0),
            vec2(120.0, 46.0),
        )
    }

    /// The zoom pill, left of the page pill.
    pub(super) fn zoom_rect(canvas: Rect) -> Rect {
        let nav = Self::nav_rect(canvas);
        Rect::from_min_size(
            pos2(nav.left() - 10.0 - PILL_W, nav.top()),
            vec2(PILL_W, PILL_H),
        )
    }

    /// Both pills: the pen and the mouse start nothing there.
    pub(super) fn nav_blocks(&self, canvas: Rect, pos: Pos2) -> bool {
        self.has_page_navigation()
            && (Self::nav_rect(canvas).contains(pos) || Self::zoom_rect(canvas).contains(pos))
    }

    /// Zoom around the middle of the canvas to `zoom` (clamped).
    pub(super) fn zoom_to(&mut self, zoom: f32) {
        let Some(rect) = self.canvas_rect else {
            return;
        };
        let nz = zoom.clamp(MIN, MAX);
        let a = rect.center() - rect.min;
        self.offset = a - (a - self.offset) * (nz / self.zoom);
        self.zoom = nz;
        self.fling = None;
        self.stop_wheel_motion();
    }

    /// Next preset step up or down from the current zoom.
    fn zoom_step(&self, up: bool) -> f32 {
        let now = self.zoom * 100.0;
        let next = if up {
            PRESETS.iter().map(|&p| p as f32).find(|&p| p > now + 0.5)
        } else {
            PRESETS
                .iter()
                .rev()
                .map(|&p| p as f32)
                .find(|&p| p < now - 0.5)
        };
        next.map_or(if up { MAX } else { MIN }, |p| p / 100.0)
    }

    /// Draw the zoom pill and act on it.
    pub(super) fn zoom_pill(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme, icons: &mut Icons) {
        let r = Self::zoom_rect(canvas);
        let p = ui.painter().clone();
        let (bg, fg) = if th.dark {
            (Color32::from_rgb(0x3A, 0x3C, 0x42), Color32::WHITE)
        } else {
            (th.surface, th.ink)
        };
        Self::soft_shadow(&p, r, 23, th);
        p.rect_filled(r, CornerRadius::same(23), bg);
        let y = r.center().y;
        let minus = pos2(r.left() + 24.0, y);
        let plus = pos2(r.left() + 120.0, y);
        let fit = pos2(r.right() - 26.0, y);
        let label = Rect::from_center_size(pos2(r.left() + 72.0, y), vec2(58.0, 34.0));
        let button = |ui: &mut Ui, at: Pos2, id: &str, tip: &'static str| {
            ui.interact(
                Rect::from_center_size(at, vec2(36.0, 36.0)),
                ui.scope_id().with(id),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t(tip))
        };
        let out = button(ui, minus, "zoom_out", "Verkleinern");
        let into = button(ui, plus, "zoom_in", "Vergrössern");
        let fitted = button(
            ui,
            fit,
            "zoom_fit",
            if self.page_ref().endless == Some(true) {
                "Zum Ursprung des Endlosblatts"
            } else {
                "Seite einpassen"
            },
        );
        let percent = ui
            .interact(label, ui.scope_id().with("zoom_level"), Sense::click())
            .on_hover_text(crate::i18n::t("Zoomstufe wählen"));
        for (resp, rect) in [
            (&out, Rect::from_center_size(minus, vec2(32.0, 32.0))),
            (&into, Rect::from_center_size(plus, vec2(32.0, 32.0))),
            (&fitted, Rect::from_center_size(fit, vec2(32.0, 32.0))),
            (&percent, label),
        ] {
            if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(16), th.hover());
            }
        }
        icons.paint(&p, minus, 20.0, "mi_ZoomOut", fg);
        icons.paint(&p, plus, 20.0, "mi_ZoomIn", fg);
        icons.paint(&p, fit, 20.0, "r_fit", fg);
        p.line_segment(
            [pos2(fit.x - 22.0, y - 12.0), pos2(fit.x - 22.0, y + 12.0)],
            Stroke::new(1.0, th.line2),
        );
        p.text(
            label.center(),
            Align2::CENTER_CENTER,
            format!("{} %", (self.zoom * 100.0).round() as i64),
            font(15.0, W::Semi),
            fg,
        );
        if out.clicked() {
            let z = self.zoom_step(false);
            self.zoom_to(z);
        }
        if into.clicked() {
            let z = self.zoom_step(true);
            self.zoom_to(z);
        }
        if fitted.clicked() {
            self.fit_pending = true;
        }
        let mut chosen = None;
        let mut fit_from_menu = false;
        egui::Popup::menu(&percent)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(150.0);
                for level in PRESETS.iter().rev() {
                    let on = ((self.zoom * 100.0).round() as u32) == *level;
                    if ui.selectable_label(on, format!("{level} %")).clicked() {
                        chosen = Some(*level as f32 / 100.0);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button(crate::i18n::t("Seite einpassen")).clicked() {
                    fit_from_menu = true;
                    ui.close();
                }
                ui.separator();
                // Own value: type it and press Enter.
                ui.horizontal(|ui| {
                    let id = ui.scope_id().with("zoom_typed");
                    let mut text = ui.data_mut(|d| {
                        d.get_temp::<String>(id)
                            .unwrap_or_else(|| format!("{}", (self.zoom * 100.0).round() as i64))
                    });
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .desired_width(56.0)
                            .char_limit(4),
                    );
                    text.retain(|c| c.is_ascii_digit());
                    ui.label("%");
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if enter {
                        if let Ok(v) = text.parse::<f32>() {
                            chosen = Some(v / 100.0);
                        }
                        ui.data_mut(|d| d.remove::<String>(id));
                        ui.close();
                    } else {
                        ui.data_mut(|d| d.insert_temp(id, text));
                    }
                });
            });
        if let Some(z) = chosen {
            self.zoom_to(z);
        }
        if fit_from_menu {
            self.fit_pending = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_pages, frame_with};
    use super::*;

    #[test]
    fn the_zoom_steps_through_the_presets_around_the_middle_and_fits_again() {
        let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let rect = ed.canvas_rect.unwrap();
        let fit = ed.zoom;
        let middle = ed.view(rect).to_page(rect.center());
        ed.zoom = 1.1;
        assert_eq!(ed.zoom_step(true), 1.25);
        assert_eq!(ed.zoom_step(false), 1.0);
        ed.zoom = 1.0;
        assert_eq!(ed.zoom_step(true), 1.25, "from a preset to the next one");
        ed.zoom = fit;
        ed.zoom_to(2.0);
        assert_eq!(ed.zoom, 2.0);
        let after = ed.view(rect).to_page(rect.center());
        assert!(
            (after.0 - middle.0).abs() < 0.5 && (after.1 - middle.1).abs() < 0.5,
            "around the middle"
        );
        ed.zoom_to(50.0);
        assert_eq!(ed.zoom, MAX);
        ed.fit_pending = true;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!((ed.zoom - fit).abs() < 1e-4);
    }

    #[test]
    fn the_pen_starts_nothing_on_the_zoom_pill() {
        use super::super::test_util::pen;
        use crate::pen::Phase;
        let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let rect = ed.canvas_rect.unwrap();
        let at = Editor::zoom_rect(rect).center();
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, at),
                pen(Phase::Move, at + vec2(30.0, 0.0)),
                pen(Phase::Up, at + vec2(40.0, 0.0)),
            ],
        );
        assert!(ed.elements().is_empty());
    }
}
