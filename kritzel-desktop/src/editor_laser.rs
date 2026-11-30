//! Laser pointer (user request 2026-11-30, like PowerPoint and Goodnotes): a red line that follows the pen, mouse or
//! finger and fades shortly after lifting, or only a red dot. Nothing is written into the notebook; the trail lives in
//! memory, on the page it was drawn on. Frames are requested only while something is visible or fading.
use super::*;

/// How long the line stays after lifting before it is gone (seconds); the dot fades quicker.
const LINE_FADE: f64 = 1.0;
const DOT_FADE: f64 = 0.35;
/// A long trail keeps only its newest points (the oldest have faded in practice).
const MAX_POINTS: usize = 2000;

/// Trail of the laser pointer: page points with their time (seconds, egui time).
#[derive(Default)]
pub(super) struct LaserTrail {
    page: String,
    pub(super) points: Vec<(f64, f64, f64)>,
    down: bool,
    /// Time the pen was lifted (start of the fade).
    lifted: Option<f64>,
}

impl Editor {
    pub(super) fn laser_down(&mut self, x: f64, y: f64, now: f64) {
        let page = self.page_ref().id.clone();
        // A new gesture starts a new line (a line still fading disappears).
        self.laser = LaserTrail {
            page,
            points: vec![(x, y, now)],
            down: true,
            lifted: None,
        };
    }

    pub(super) fn laser_move(&mut self, x: f64, y: f64, now: f64) -> bool {
        if !self.laser.down {
            return false;
        }
        let points = &mut self.laser.points;
        if points.last().is_none_or(|p| (p.0 - x).hypot(p.1 - y) > 0.3) {
            points.push((x, y, now));
            if points.len() > MAX_POINTS {
                points.drain(..points.len() - MAX_POINTS);
            }
        }
        true
    }

    pub(super) fn laser_up(&mut self, now: f64) {
        if self.laser.down {
            self.laser.down = false;
            self.laser.lifted = Some(now);
        }
    }

    /// Opacity of the trail at `now`: 1 while drawing, then fading to 0.
    fn laser_alpha(&self, now: f64) -> f32 {
        let fade = if self.laser_line { LINE_FADE } else { DOT_FADE };
        match self.laser.lifted {
            None if self.laser.down => 1.0,
            None => 0.0,
            Some(t) => (1.0 - (now - t) / fade).clamp(0.0, 1.0) as f32,
        }
    }

    /// Draws the trail (line) or the dot over the page.
    pub(super) fn paint_laser(&mut self, ui: &Ui, painter: &egui::Painter, view: View) {
        let now = ui.input(|i| i.time);
        let red = Color32::from_rgb(0xFF, 0x2D, 0x2D);
        // Dot mode with the mouse: the dot follows the pointer also without pressing.
        if self.tool == Tool::Laser
            && !self.laser_line
            && !self.laser.down
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
            && painter.clip_rect().contains(pos)
            // Over a menu or a bar the normal cursor comes back.
            && ui.ctx().layer_id_at(pos).is_none_or(|layer| layer == ui.layer_id())
            && !self.float_rects.iter().any(|r| r.contains(pos))
        {
            laser_dot(painter, pos, 1.0, red);
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        if self.laser.page != self.page_ref().id || self.laser.points.is_empty() {
            return;
        }
        let alpha = self.laser_alpha(now);
        if alpha <= 0.0 {
            self.laser.points.clear();
            return;
        }
        let screen: Vec<Pos2> = self
            .laser
            .points
            .iter()
            .map(|p| view.to_screen(p.0 as f32, p.1 as f32))
            .collect();
        if self.laser_line {
            if screen.len() >= 2 {
                // A soft glow under a bright core.
                painter.add(egui::Shape::line(
                    screen.clone(),
                    Stroke::new(9.0, red.gamma_multiply(0.25 * alpha)),
                ));
                painter.add(egui::Shape::line(
                    screen.clone(),
                    Stroke::new(3.5, red.gamma_multiply(alpha)),
                ));
            }
            if let Some(last) = screen.last() {
                laser_dot(painter, *last, alpha, red);
            }
        } else if let Some(last) = screen.last() {
            laser_dot(painter, *last, alpha, red);
        }
        if alpha < 1.0 || self.laser.down {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}

fn laser_dot(painter: &egui::Painter, at: Pos2, alpha: f32, red: Color32) {
    painter.circle_filled(at, 11.0, red.gamma_multiply(0.22 * alpha));
    painter.circle_filled(at, 6.0, red.gamma_multiply(0.55 * alpha));
    painter.circle_filled(at, 3.2, Color32::WHITE.gamma_multiply(alpha));
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;

    #[test]
    fn the_laser_leaves_nothing_in_the_notebook_and_fades_after_lifting() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Laser);
        ed.laser_line = true;
        ed.laser_down(10.0, 10.0, 0.0);
        for i in 1..20 {
            assert!(ed.laser_move(10.0 + i as f64 * 5.0, 10.0, i as f64 * 0.01));
        }
        assert_eq!(ed.laser.points.len(), 20);
        assert_eq!(ed.laser_alpha(0.5), 1.0, "visible while drawing");
        ed.laser_up(1.0);
        assert!(ed.elements().is_empty(), "nothing written");
        assert!(ed.undo.is_empty());
        assert!(
            ed.laser_alpha(1.5) > 0.0 && ed.laser_alpha(1.5) < 1.0,
            "fading"
        );
        assert_eq!(ed.laser_alpha(1.0 + LINE_FADE + 0.01), 0.0, "gone");
        // Moving without pressing adds nothing.
        assert!(!ed.laser_move(300.0, 300.0, 2.0));
    }
}
