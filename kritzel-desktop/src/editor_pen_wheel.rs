//! Pen wheel: holding the writing pen still on one spot opens a ring of the favorite pens around the tip.
//! Sliding to a pen and lifting selects it, lifting in the middle (or moving away without a pen) cancels.
//!
//! Speed: nothing runs per pen sample except a distance comparison while arming. Frames are only requested while the
//! dwell countdown or the wheel is on screen, and the overlay is a handful of circles on a foreground layer.

use super::*;
use kritzel_core::pen_presets::{Preset, kind_label};

/// At most this many pens sit on the ring (the first ones of the active favorite set).
pub(super) const MAX_ITEMS: usize = 8;
/// Screen points the pen may wander while waiting before the dwell counts as writing.
const ARM_SLOP: f32 = 10.0;
/// The progress ring is visible this long before the wheel opens.
const RING_LEAD_MS: f64 = 450.0;
/// The wheel opens at least this much later than the shape hold, so the two never compete.
const AFTER_SHAPE_HOLD_MS: u64 = 300;

/// The pen is down and resting; the wheel opens when the dwell time is over.
pub(super) struct WheelArm {
    pub screen: Pos2,
    pub since: f64,
}

/// The open wheel: where it sits, which pens it shows and which one the pen is pointing at.
pub(super) struct PenWheel {
    pub center: Pos2,
    pub items: Vec<Preset>,
    pub hover: Option<usize>,
}

/// Ring radius, pen button radius and dead zone in screen points. The tablet needs 48 dp targets.
fn metrics() -> (f32, f32, f32) {
    if cfg!(target_os = "android") {
        (112.0, 32.0, 36.0)
    } else {
        (84.0, 24.0, 26.0)
    }
}

/// Which segment does `offset` (from the wheel center) point at? Segment 0 sits at the top, then clockwise.
/// Inside the dead zone nothing is selected.
pub(super) fn segment_at(offset: Vec2, count: usize, dead: f32) -> Option<usize> {
    if count == 0 || offset.length() < dead {
        return None;
    }
    let step = std::f32::consts::TAU / count as f32;
    let angle =
        (offset.y.atan2(offset.x) + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
    Some(((angle + step / 2.0) / step) as usize % count)
}

fn segment_center(center: Pos2, index: usize, count: usize, radius: f32) -> Pos2 {
    let angle = std::f32::consts::TAU * index as f32 / count as f32 - std::f32::consts::FRAC_PI_2;
    center + vec2(angle.cos(), angle.sin()) * radius
}

fn rgb(color: i32) -> Color32 {
    let c = color as u32;
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn on_color(color: Color32) -> Color32 {
    let luma = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    if luma > 150.0 {
        Color32::from_gray(30)
    } else {
        Color32::WHITE
    }
}

impl Editor {
    /// Dwell time in ms, never shorter than the shape hold plus a margin.
    pub(super) fn pen_wheel_delay_ms(&self) -> u64 {
        self.pen_wheel_delay
            .max(self.hold_delay + AFTER_SHAPE_HOLD_MS)
            .clamp(500, 1500)
    }

    /// Pen down with a writing pen: start waiting, if the wheel is switched on and there is something to show.
    pub(super) fn arm_pen_wheel(&mut self, ui: &Ui, screen: Pos2) {
        if self.pen_wheel
            && !self.read_only
            && matches!(self.tool, Tool::Pen(_))
            && !self.presets.is_empty()
        {
            let since = ui.input(|i| i.time);
            self.pointer.wheel_arm = Some(WheelArm { screen, since });
        }
    }

    /// The pen moved: wandering off the spot means writing, not waiting.
    pub(super) fn move_pen_wheel_arm(&mut self, screen: Pos2) {
        if self
            .pointer
            .wheel_arm
            .as_ref()
            .is_some_and(|arm| arm.screen.distance(screen) > ARM_SLOP)
        {
            self.pointer.wheel_arm = None;
        }
    }

    /// Once per frame: open the wheel when the pen has rested long enough.
    pub(super) fn tick_pen_wheel(&mut self, ui: &Ui) {
        let Some(arm) = &self.pointer.wheel_arm else {
            return;
        };
        if !self.pen_wheel || !matches!(self.tool, Tool::Pen(_)) || !self.pen_hold_allowed() {
            self.pointer.wheel_arm = None;
            return;
        }
        let now = ui.input(|i| i.time);
        let delay = self.pen_wheel_delay_ms() as f64 / 1000.0;
        let elapsed = now - arm.since;
        if elapsed < delay {
            // Redraw at a low rate for the progress ring only once it is visible.
            let ring_from = delay - RING_LEAD_MS / 1000.0;
            let wait = if elapsed >= ring_from {
                (delay - elapsed).min(0.05)
            } else {
                ring_from - elapsed
            };
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.001)));
            return;
        }
        let center = arm.screen;
        // The started dot was not drawing: discard it, then show the ring.
        self.cancel_canvas_input();
        self.pointer.wheel = Some(PenWheel {
            center,
            items: self.presets.iter().take(MAX_ITEMS).cloned().collect(),
            hover: None,
        });
        ui.ctx().request_repaint();
    }

    /// While the wheel is open the pen belongs to it: moving highlights, lifting selects. Returns true if the sample
    /// was consumed.
    pub(super) fn pen_wheel_sample(&mut self, s: &crate::pen::Sample) -> bool {
        use crate::pen::Phase;
        let Some(wheel) = &mut self.pointer.wheel else {
            return false;
        };
        if s.src != Source::Stift {
            return false;
        }
        let (_, _, dead) = metrics();
        let hover = segment_at(s.pos - wheel.center, wheel.items.len(), dead);
        match s.phase {
            Phase::Down | Phase::Move => wheel.hover = hover,
            Phase::Up => {
                let chosen = hover.and_then(|i| wheel.items.get(i).cloned());
                self.pointer.wheel = None;
                if let Some(preset) = chosen {
                    self.apply_preset(preset);
                }
            }
            Phase::Cancel => self.pointer.wheel = None,
        }
        true
    }

    /// Progress ring while waiting, the wheel once it is open. Drawn on a foreground layer, not into the canvas.
    pub(super) fn paint_pen_wheel(&mut self, ui: &Ui) {
        let accent = Color32::from_rgb(66, 133, 244);
        if let Some(arm) = &self.pointer.wheel_arm {
            let now = ui.input(|i| i.time);
            let delay = self.pen_wheel_delay_ms() as f64 / 1000.0;
            let elapsed = now - arm.since;
            if elapsed >= delay - RING_LEAD_MS / 1000.0 {
                let progress = ((elapsed - (delay - RING_LEAD_MS / 1000.0))
                    / (RING_LEAD_MS / 1000.0))
                    .clamp(0.0, 1.0) as f32;
                let painter = foreground(ui);
                painter.circle_stroke(
                    arm.screen,
                    20.0,
                    Stroke::new(1.0, accent.gamma_multiply(0.25)),
                );
                let steps = (progress * 24.0).ceil().max(1.0) as usize;
                let arc: Vec<Pos2> = (0..=steps)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2
                            + std::f32::consts::TAU * progress * i as f32 / steps as f32;
                        arm.screen + vec2(a.cos(), a.sin()) * 20.0
                    })
                    .collect();
                painter.add(Shape::line(arc, Stroke::new(2.5, accent)));
            }
        }
        let Some(wheel) = &self.pointer.wheel else {
            return;
        };
        let (radius, item, dead) = metrics();
        let painter = foreground(ui);
        let count = wheel.items.len();
        painter.circle_filled(
            wheel.center,
            radius + item + 8.0,
            Color32::from_black_alpha(110),
        );
        painter.circle_filled(wheel.center, dead, Color32::from_black_alpha(90));
        let current = self.current_preset();
        let symbol_art = &mut self.symbol_art;
        for (i, preset) in wheel.items.iter().enumerate() {
            let at = segment_center(wheel.center, i, count, radius);
            let hovered = wheel.hover == Some(i);
            let fill = rgb(preset.color);
            let r = if hovered { item * 1.2 } else { item };
            painter.circle_filled(at, r, fill);
            let ring = if hovered {
                Stroke::new(3.0, Color32::WHITE)
            } else if preset.matches(&current) {
                Stroke::new(3.0, accent)
            } else {
                Stroke::new(1.5, Color32::from_white_alpha(160))
            };
            painter.circle_stroke(at, r, ring);
            // The pen symbol in the color circle (monochrome, in the contrast color) and the width below it.
            let ink = on_color(fill);
            let pen = preset.pen().unwrap_or("FOUNTAIN");
            if !symbol_art.paint_symbol(&painter, at, r * 1.5, pen, ink, ink == Color32::WHITE) {
                painter.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    kind_label(&preset.kind).chars().next().unwrap_or('?'),
                    egui::FontId::proportional(r * 0.8),
                    ink,
                );
            }
            painter.text(
                at + vec2(0.0, r + 10.0),
                egui::Align2::CENTER_CENTER,
                format!("{}", (preset.width * 10.0).round() / 10.0),
                egui::FontId::proportional(item * 0.5),
                Color32::WHITE,
            );
        }
        // Name and width of the pen under the tip in the middle.
        if let Some(preset) = wheel.hover.and_then(|i| wheel.items.get(i)) {
            let label = format!(
                "{} {:.1}",
                crate::i18n::t(kind_label(&preset.kind)),
                preset.width
            );
            painter.text(
                wheel.center,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
        }
    }
}

fn foreground(ui: &Ui) -> egui::Painter {
    ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        ui.scope_id().with("pen_wheel"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pen::{Phase, Sample};

    fn editor() -> Editor {
        let file = KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id":"w","title":"W","pages":[{"id":"p1","w":600,"h":800,"tpl":"BLANK"}]}))
                .unwrap(),
        );
        let mut ed = Editor::new(file, None);
        ed.tool = Tool::Pen("BALLPOINT");
        ed.pen_wheel = true;
        ed.presets = ["PENCIL", "HIGHLIGHTER"]
            .iter()
            .map(|kind| Preset {
                kind: (*kind).into(),
                color: 0x00112233,
                width: 3.0,
                extra: Default::default(),
            })
            .collect();
        ed
    }

    fn frame(ed: &mut Editor, ctx: &egui::Context, time: f64, samples: Vec<Sample>) {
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

    fn sample(phase: Phase, pos: Pos2) -> Sample {
        Sample {
            time_ms: None,
            captured_at: Some(web_time::Instant::now()),
            phase,
            src: Source::Stift,
            pos,
            pressure: 0.5,
        }
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx
    }

    #[test]
    fn resting_pen_opens_the_wheel_and_lifting_on_a_pen_selects_it() {
        let (mut ed, ctx) = (editor(), context());
        let at = pos2(700., 430.);
        frame(&mut ed, &ctx, 1.0, vec![sample(Phase::Down, at)]);
        frame(&mut ed, &ctx, 1.4, vec![]);
        assert!(ed.pointer.wheel.is_none(), "too early");
        frame(&mut ed, &ctx, 2.0, vec![]);
        assert!(ed.pointer.wheel.is_some(), "opens after the dwell time");
        assert!(ed.live.is_none(), "the resting dot is discarded");
        // Two pens: the first sits at the top, the second at the bottom.
        frame(
            &mut ed,
            &ctx,
            2.1,
            vec![sample(Phase::Move, at + vec2(0., 84.))],
        );
        assert_eq!(ed.pointer.wheel.as_ref().unwrap().hover, Some(1));
        frame(
            &mut ed,
            &ctx,
            2.2,
            vec![sample(Phase::Up, at + vec2(0., 84.))],
        );
        assert!(ed.pointer.wheel.is_none());
        assert!(ed.tool == Tool::Pen("HIGHLIGHTER"));
        assert!(ed.elements().is_empty(), "no dot was left on the page");
    }

    #[test]
    fn lifting_in_the_middle_cancels() {
        let (mut ed, ctx) = (editor(), context());
        let at = pos2(700., 430.);
        frame(&mut ed, &ctx, 1.0, vec![sample(Phase::Down, at)]);
        frame(&mut ed, &ctx, 2.0, vec![]);
        assert!(ed.pointer.wheel.is_some());
        frame(&mut ed, &ctx, 2.1, vec![sample(Phase::Up, at)]);
        assert!(ed.pointer.wheel.is_none());
        assert!(ed.tool == Tool::Pen("BALLPOINT"));
    }

    #[test]
    fn writing_or_a_switched_off_wheel_never_opens_it() {
        let (mut ed, ctx) = (editor(), context());
        let at = pos2(700., 430.);
        // Moving away while waiting is writing.
        frame(&mut ed, &ctx, 1.0, vec![sample(Phase::Down, at)]);
        frame(
            &mut ed,
            &ctx,
            1.1,
            vec![sample(Phase::Move, at + vec2(40., 0.))],
        );
        frame(&mut ed, &ctx, 2.5, vec![]);
        assert!(ed.pointer.wheel.is_none());
        frame(
            &mut ed,
            &ctx,
            2.6,
            vec![sample(Phase::Up, at + vec2(40., 0.))],
        );
        // Off: a long rest stays a dot.
        ed.pen_wheel = false;
        frame(&mut ed, &ctx, 3.0, vec![sample(Phase::Down, at)]);
        frame(&mut ed, &ctx, 4.5, vec![]);
        assert!(ed.pointer.wheel.is_none());
    }

    #[test]
    fn the_wheel_waits_longer_than_the_shape_hold() {
        let mut ed = editor();
        ed.hold_delay = 600;
        ed.pen_wheel_delay = 600;
        assert!(ed.pen_wheel_delay_ms() >= 900);
        ed.hold_delay = 250;
        ed.pen_wheel_delay = 800;
        assert_eq!(ed.pen_wheel_delay_ms(), 800);
    }

    #[test]
    fn segments_run_clockwise_from_the_top() {
        let dead = 20.0;
        // Straight up is the first of four.
        assert_eq!(segment_at(vec2(0.0, -60.0), 4, dead), Some(0));
        assert_eq!(segment_at(vec2(60.0, 0.0), 4, dead), Some(1));
        assert_eq!(segment_at(vec2(0.0, 60.0), 4, dead), Some(2));
        assert_eq!(segment_at(vec2(-60.0, 0.0), 4, dead), Some(3));
        // Slightly left of straight up still belongs to the first one (it is centered on the top).
        assert_eq!(segment_at(vec2(-10.0, -60.0), 8, dead), Some(0));
        // Eight segments: up-right is the second.
        assert_eq!(segment_at(vec2(50.0, -50.0), 8, dead), Some(1));
    }

    #[test]
    fn the_middle_selects_nothing() {
        assert_eq!(segment_at(vec2(3.0, 4.0), 6, 20.0), None);
        assert_eq!(segment_at(vec2(30.0, 0.0), 0, 20.0), None);
    }
}
