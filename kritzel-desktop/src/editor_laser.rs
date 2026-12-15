//! Laser pointer (user request 2026-11-30, like PowerPoint and Goodnotes): a red line that follows the pen, mouse or
//! finger and fades shortly after lifting, or only a red dot. Nothing is written into the notebook; the trail lives in
//! memory, on the page it was drawn on. Frames are requested only while something is visible or fading.
use super::*;

/// How long the line stays after lifting before it is gone (seconds); the dot fades quicker. The line first stays fully
/// visible for `LINE_HOLD`, so the next stroke of a word or sketch can follow.
const LINE_HOLD: f64 = 0.5;
const LINE_FADE: f64 = 1.0;
const DOT_FADE: f64 = 0.35;
/// A long trail keeps only its newest points (the oldest have faded in practice).
const MAX_POINTS: usize = 2000;

/// Trail of the laser pointer: strokes of page points with their time (seconds, egui time). All strokes fade together:
/// a new stroke while the earlier ones are still visible brings them back to full strength, and they go only after
/// the last stroke has faded (user wish 2026-12-01: write several strokes, let them go when done).
#[derive(Default)]
pub(super) struct LaserTrail {
    page: String,
    pub(super) strokes: Vec<Vec<(f64, f64, f64)>>,
    down: bool,
    /// Time the pen was lifted (start of the fade).
    lifted: Option<f64>,
}

impl LaserTrail {
    pub(super) fn point_count(&self) -> usize {
        self.strokes.iter().map(Vec::len).sum()
    }
}

impl Editor {
    pub(super) fn laser_down(&mut self, x: f64, y: f64, now: f64) {
        let page = self.page_ref().id.clone();
        // Still visible on the same page (line mode): the new stroke joins them and all are bright again.
        let keep = self.laser_line && self.laser.page == page && self.laser_alpha(now) > 0.0;
        if !keep {
            self.laser.strokes.clear();
        }
        self.laser.page = page;
        self.laser.strokes.push(vec![(x, y, now)]);
        self.laser.down = true;
        self.laser.lifted = None;
    }

    pub(super) fn laser_move(&mut self, x: f64, y: f64, now: f64) -> bool {
        if !self.laser.down {
            return false;
        }
        let Some(points) = self.laser.strokes.last_mut() else {
            return false;
        };
        if points.last().is_none_or(|p| (p.0 - x).hypot(p.1 - y) > 0.3) {
            points.push((x, y, now));
        }
        // Bounded memory: the oldest points go first (whole strokes when they are used up).
        let mut over = self.laser.point_count().saturating_sub(MAX_POINTS);
        while over > 0 {
            let first = &mut self.laser.strokes[0];
            let n = over.min(first.len());
            first.drain(..n);
            over -= n;
            if first.is_empty() {
                self.laser.strokes.remove(0);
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

    /// Opacity of the trail at `now`: 1 while drawing and shortly after (line), then fading to 0.
    fn laser_alpha(&self, now: f64) -> f32 {
        let (hold, fade) = if self.laser_line {
            (LINE_HOLD, LINE_FADE)
        } else {
            (0.0, DOT_FADE)
        };
        match self.laser.lifted {
            None if self.laser.down => 1.0,
            None => 0.0,
            Some(t) => (1.0 - (now - t - hold).max(0.0) / fade).clamp(0.0, 1.0) as f32,
        }
    }

    /// Draws the trail (line) or the dot over the page.
    pub(super) fn paint_laser(&mut self, ui: &Ui, painter: &egui::Painter, view: View) {
        let now = ui.input(|i| i.time);
        let red = laser_rgb(self.laser_color);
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
        if self.laser.page != self.page_ref().id || self.laser.strokes.is_empty() {
            return;
        }
        let alpha = self.laser_alpha(now);
        if alpha <= 0.0 {
            self.laser.strokes.clear();
            return;
        }
        let mut last = None;
        for stroke in &self.laser.strokes {
            let screen: Vec<Pos2> = stroke
                .iter()
                .map(|p| view.to_screen(p.0 as f32, p.1 as f32))
                .collect();
            if self.laser_line && screen.len() >= 2 {
                let smooth = smooth_laser_points(&screen);
                // Soft outer glow, saturated red body, and a crisp luminous core.
                painter.add(egui::Shape::line(
                    smooth.clone(),
                    Stroke::new(9.5, red.gamma_multiply(0.22 * alpha)),
                ));
                painter.add(egui::Shape::line(
                    smooth.clone(),
                    Stroke::new(3.8, red.gamma_multiply(alpha)),
                ));
                painter.add(egui::Shape::line(
                    smooth,
                    Stroke::new(1.4, laser_core(red).gamma_multiply(0.85 * alpha)),
                ));
            }
            last = screen.last().copied().or(last);
        }
        // The dot only at the end of the newest stroke.
        if let Some(last) = last {
            laser_dot(painter, last, alpha, red);
        }
        // While drawing, holding and fading (only while something is visible).
        if alpha < 1.0 || self.laser.down || self.laser.lifted.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}

/// The laser color (0xRRGGBB) as a color to draw.
pub(super) fn laser_rgb(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The luminous core of the trail: the color most of the way to white (red gives the former pale pink).
fn laser_core(color: Color32) -> Color32 {
    let lift = |c: u8| (f32::from(c) + (255.0 - f32::from(c)) * 0.78).round() as u8;
    Color32::from_rgb(lift(color.r()), lift(color.g()), lift(color.b()))
}

/// One Chaikin corner-cutting pass over screen points so the laser trail curves smoothly while keeping endpoints exact.
fn smooth_laser_points(points: &[Pos2]) -> Vec<Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len() * 2);
    out.push(points[0]);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        out.push(pos2(0.75 * a.x + 0.25 * b.x, 0.75 * a.y + 0.25 * b.y));
        out.push(pos2(0.25 * a.x + 0.75 * b.x, 0.25 * a.y + 0.75 * b.y));
    }
    out.push(*points.last().unwrap());
    out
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
        assert_eq!(ed.laser.point_count(), 20);
        assert_eq!(ed.laser_alpha(0.5), 1.0, "visible while drawing");
        ed.laser_up(1.0);
        assert!(ed.elements().is_empty(), "nothing written");
        assert!(ed.undo.is_empty());
        assert_eq!(
            ed.laser_alpha(1.0 + LINE_HOLD / 2.0),
            1.0,
            "bright a moment"
        );
        let mid = 1.0 + LINE_HOLD + LINE_FADE / 2.0;
        assert!(
            ed.laser_alpha(mid) > 0.0 && ed.laser_alpha(mid) < 1.0,
            "fading"
        );
        assert_eq!(
            ed.laser_alpha(1.0 + LINE_HOLD + LINE_FADE + 0.01),
            0.0,
            "gone"
        );
        // Moving without pressing adds nothing.
        assert!(!ed.laser_move(300.0, 300.0, 2.0));
    }

    #[test]
    fn a_new_laser_stroke_brings_the_fading_ones_back_until_it_fades_itself() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Laser);
        ed.laser_line = true;
        ed.laser_down(10.0, 10.0, 0.0);
        ed.laser_move(60.0, 10.0, 0.1);
        ed.laser_up(0.2);
        // Half faded: the next stroke joins, everything is bright again.
        let t = 0.2 + LINE_HOLD + LINE_FADE / 2.0;
        assert!(ed.laser_alpha(t) < 1.0);
        ed.laser_down(10.0, 50.0, t);
        ed.laser_move(60.0, 50.0, t + 0.1);
        assert_eq!(ed.laser.strokes.len(), 2);
        assert_eq!(ed.laser_alpha(t + 0.1), 1.0);
        ed.laser_up(t + 0.2);
        // The first stroke stays as long as the new one.
        assert!(ed.laser_alpha(t + 0.2 + LINE_HOLD + LINE_FADE / 2.0) > 0.0);
        // After everything faded, a new stroke starts alone.
        let later = t + 0.2 + LINE_HOLD + LINE_FADE + 0.1;
        ed.laser_down(10.0, 90.0, later);
        assert_eq!(ed.laser.strokes.len(), 1);
    }

    #[test]
    fn laser_toggle_returns_to_previous_pen_and_smoothing_keeps_endpoints() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.toggle_tool(Tool::Laser);
        assert!(ed.tool == Tool::Laser);
        ed.toggle_tool(Tool::Laser);
        assert!(ed.tool == Tool::Pen("BALLPOINT"));
        let raw = [pos2(0.0, 0.0), pos2(20.0, 40.0), pos2(60.0, 0.0)];
        let smoothed = smooth_laser_points(&raw);
        assert_eq!(smoothed.first().copied(), Some(raw[0]));
        assert_eq!(smoothed.last().copied(), Some(raw[2]));
        assert!(smoothed.len() > raw.len());
    }

    /// GitHub #2: the laser in another color for online teaching; its trail and dot take that color.
    #[test]
    fn the_laser_draws_in_the_chosen_color() {
        let colors_of = |rgb: u32| {
            let mut ed = editor_with(serde_json::json!([]), Tool::Laser);
            ed.laser_line = true;
            ed.laser_color = rgb;
            ed.laser_down(10.0, 10.0, 0.0);
            for i in 1..10 {
                ed.laser_move(10.0 + i as f64 * 8.0, 10.0, i as f64 * 0.01);
            }
            let ctx = egui::Context::default();
            let mut colors = Vec::new();
            ctx.run_ui(Default::default(), |ui| {
                let painter = ui.painter().clone();
                let view = ed.view(ui.max_rect());
                ed.paint_laser(ui, &painter, view);
            })
            .textures_delta
            .clear();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let painter = ui.painter().clone();
                let view = ed.view(ui.max_rect());
                ed.paint_laser(ui, &painter, view);
            });
            output.textures_delta.clear();
            for clipped in &output.shapes {
                if let egui::epaint::Shape::Path(path) = &clipped.shape {
                    if let egui::epaint::ColorMode::Solid(c) = path.stroke.color {
                        colors.push(c);
                    }
                }
                if let egui::epaint::Shape::Circle(circle) = &clipped.shape {
                    colors.push(circle.fill);
                }
            }
            colors
        };
        let green = colors_of(0x22C55E);
        assert!(
            green.iter().any(|c| c.g() > c.r() && c.g() > c.b()),
            "{green:?}"
        );
        assert!(
            !green.iter().any(|c| c.r() > 200 && c.g() < 100),
            "no red left"
        );
    }
}
