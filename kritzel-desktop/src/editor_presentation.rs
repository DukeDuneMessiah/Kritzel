//! Presentation like Android `startPresentation`: only the page in full screen, page selection at the bottom right,
//! "Beenden" (exit) at the top right. If something was drawn meanwhile, exiting asks whether the drawings stay.
//!
//! On an endless canvas with output frames the frames are the slides ("Prezi"-like, GitHub #2): the camera moves
//! from frame to frame in their number order, drawing back on the way between distant frames (rule in the core,
//! `print_frames::camera_between`). Arrow keys, space and Page Up/Down step; a pill at the bottom center shows
//! "Rahmen 2 / 5" with arrows. The camera moves only during the short transition (repaints only then).

use super::*;
use kritzel_core::endless::Frame;
use kritzel_core::model::Page;
use kritzel_core::print_frames;
use std::collections::BTreeMap;
use std::time::Duration;
use web_time::Instant;

/// Length of the move from one frame to the next.
const MOVE: Duration = Duration::from_millis(750);
/// Screen points around a frame on screen.
const SLIDE_MARGIN: f64 = 24.0;

pub(super) struct Presentation {
    /// Content of all pages at the start, for discarding drawings.
    base: BTreeMap<String, Page>,
    /// The confirmation on exit is open.
    pub(super) asking: bool,
    /// Output frames of the endless canvas as slides (empty: the page as before).
    slides: Vec<Frame>,
    /// Slide shown (or being moved to).
    pub(super) slide: usize,
    /// Camera at the start of a running move and when it started.
    pub(super) moving: Option<(print_frames::Camera, Instant)>,
    /// The first slide still has to be shown (needs the canvas size).
    jump: bool,
}

impl Editor {
    pub(super) fn start_presentation(&mut self) {
        self.finish_text();
        self.finish_erase();
        self.sel.clear();
        self.sel_bar = None;
        let _ = self.save();
        let slides = if self.is_endless_page() {
            print_frames::slides(&self.endless_config().frames)
        } else {
            Vec::new()
        };
        let jump = !slides.is_empty();
        self.presentation = Some(Presentation {
            base: self.file.pages.clone(),
            asking: false,
            slides,
            slide: 0,
            moving: None,
            jump,
        });
        self.fit_pending = !jump;
    }

    /// Goes to slide `index` with the camera move.
    fn go_slide(&mut self, index: usize) {
        let camera = (
            f64::from(self.zoom),
            [f64::from(self.offset.x), f64::from(self.offset.y)],
        );
        if let Some(p) = &mut self.presentation
            && index < p.slides.len()
            && (index != p.slide || p.moving.is_some())
        {
            p.slide = index;
            p.moving = Some((camera, Instant::now()));
        }
    }

    /// Slides: keys and the camera move, before the canvas is drawn (the frame shows the camera of this frame).
    pub(super) fn present_camera(&mut self, ui: &Ui, canvas: Rect) {
        let Some(p) = &self.presentation else { return };
        if p.slides.is_empty() {
            return;
        }
        let (count, slide) = (p.slides.len(), p.slide);
        if !p.asking && self.text_edit.is_none() {
            let (next, back, first, last) = ui.input(|i| {
                let any = |keys: &[egui::Key]| keys.iter().any(|k| i.key_pressed(*k));
                (
                    any(&[
                        egui::Key::ArrowRight,
                        egui::Key::ArrowDown,
                        egui::Key::PageDown,
                        egui::Key::Space,
                    ]),
                    any(&[egui::Key::ArrowLeft, egui::Key::ArrowUp, egui::Key::PageUp]),
                    i.key_pressed(egui::Key::Home),
                    i.key_pressed(egui::Key::End),
                )
            });
            if next && slide + 1 < count {
                self.go_slide(slide + 1);
            } else if back && slide > 0 {
                self.go_slide(slide - 1);
            } else if first {
                self.go_slide(0);
            } else if last {
                self.go_slide(count - 1);
            }
        }
        let size = [f64::from(canvas.width()), f64::from(canvas.height())];
        let Some(p) = &mut self.presentation else {
            return;
        };
        let target = p.slides[p.slide].clone();
        let camera = if std::mem::take(&mut p.jump) {
            Some(print_frames::frame_camera(&target, size, SLIDE_MARGIN))
        } else if let Some((from, since)) = p.moving {
            let t = since.elapsed().as_secs_f64() / MOVE.as_secs_f64();
            if t >= 1.0 {
                p.moving = None;
            } else {
                ui.ctx().request_repaint();
            }
            Some(print_frames::camera_between(
                from,
                &target,
                size,
                SLIDE_MARGIN,
                t,
            ))
        } else {
            None
        };
        if let Some((zoom, offset)) = camera {
            self.fit_pending = false;
            self.fling = None;
            self.stop_wheel_motion();
            self.zoom = zoom as f32;
            self.offset = vec2(offset[0] as f32, offset[1] as f32);
            self.invalidate_shapes();
        }
    }

    /// A veil around the slide (it reads as a slide, the canvas stays faintly visible; it lifts during a move) and
    /// the pill at the bottom center: ‹  Rahmen 2 / 5  ›.
    fn slides_ui(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme, icons: &mut Icons) {
        let Some(p) = &self.presentation else { return };
        if p.slides.is_empty() {
            return;
        }
        let (count, slide) = (p.slides.len(), p.slide);
        let strength = p.moving.map_or(1.0, |(_, since)| {
            let t = (since.elapsed().as_secs_f32() / MOVE.as_secs_f32()).min(1.0);
            (2.0 * t - 1.0).abs()
        });
        let f = &p.slides[slide];
        let view = self.view(canvas);
        let frame = Rect::from_two_pos(
            view.to_screen(f.x as f32, f.y as f32),
            view.to_screen((f.x + f.w) as f32, (f.y + f.h) as f32),
        );
        let veil = th.bg.gamma_multiply(0.82 * strength);
        let painter = ui.painter().with_clip_rect(canvas);
        for r in [
            Rect::from_min_max(canvas.min, pos2(canvas.max.x, frame.min.y)),
            Rect::from_min_max(pos2(canvas.min.x, frame.max.y), canvas.max),
            Rect::from_min_max(
                pos2(canvas.min.x, frame.min.y),
                pos2(frame.min.x, frame.max.y),
            ),
            Rect::from_min_max(
                pos2(frame.max.x, frame.min.y),
                pos2(canvas.max.x, frame.max.y),
            ),
        ] {
            if r.is_positive() {
                painter.rect_filled(r, CornerRadius::ZERO, veil);
            }
        }
        // Pill: ‹  Rahmen 2 / 5  ›
        let label = crate::i18n::trs(format!("Rahmen {} / {count}", slide + 1));
        let text_w = ui
            .painter()
            .layout_no_wrap(label.clone(), font(15.0, W::Semi), th.ink)
            .size()
            .x;
        let h = 44.0;
        let w = h + 10.0 + text_w + 10.0 + h;
        let r = Rect::from_center_size(
            pos2(canvas.center().x, canvas.bottom() - 16.0 - h / 2.0),
            vec2(w, h),
        );
        let (bg, fg) = if th.dark {
            (Color32::from_rgb(0x3A, 0x3C, 0x42), Color32::WHITE)
        } else {
            (th.surface, th.ink)
        };
        let painter = ui.painter();
        painter.rect_filled(
            r.translate(vec2(0.0, 3.0)),
            CornerRadius::same(22),
            Color32::from_black_alpha(40),
        );
        painter.rect_filled(r, CornerRadius::same(22), bg);
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font(15.0, W::Semi),
            fg,
        );
        for (back, icon) in [(true, "r_chevl"), (false, "r_chevr")] {
            let at = if back {
                r.left() + h / 2.0
            } else {
                r.right() - h / 2.0
            };
            let hit = Rect::from_center_size(pos2(at, r.center().y), vec2(h, h));
            let enabled = if back { slide > 0 } else { slide + 1 < count };
            let resp = ui
                .interact(
                    hit,
                    ui.scope_id().with(("present_slide", back)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::t(if back {
                    "Vorheriger Rahmen"
                } else {
                    "Nächster Rahmen"
                }));
            if enabled && resp.hovered() {
                ui.painter()
                    .circle_filled(hit.center(), h / 2.0 - 4.0, th.hover());
            }
            icons.paint(
                ui.painter(),
                hit.center(),
                20.0,
                icon,
                if enabled { fg } else { fg.gamma_multiply(0.3) },
            );
            if enabled && resp.clicked() {
                self.go_slide(if back { slide - 1 } else { slide + 1 });
                ui.ctx().request_repaint();
            }
        }
    }

    fn present_drawn(&self) -> bool {
        self.presentation
            .as_ref()
            .is_some_and(|p| p.base != self.file.pages)
    }

    fn end_presentation(&mut self, keep: bool) {
        let Some(presentation) = self.presentation.take() else {
            return;
        };
        if !keep {
            self.finish_text();
            self.file.pages = presentation.base;
            self.undo.clear();
            self.redo.clear();
            self.history_page = None;
            self.strip_cache.clear();
            self.invalidate_shapes();
            self.dirty = false;
        }
        self.fit_pending = true;
    }

    /// "Beenden" (exit) at the top right and the confirmation; the page selection is the usual pill at the bottom
    /// right.
    pub(super) fn presentation_ui(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) {
        if self.presentation.is_none() {
            return;
        }
        self.slides_ui(ui, canvas, th, icons);
        let label = "Beenden";
        let width = ui
            .painter()
            .layout_no_wrap(crate::i18n::tx(label), font(15.0, W::Semi), th.ink)
            .size()
            .x;
        let r = Rect::from_min_size(
            pos2(
                canvas.right() - 16.0 - (18.0 + 22.0 + 8.0 + width + 18.0),
                canvas.top() + 16.0,
            ),
            vec2(18.0 + 22.0 + 8.0 + width + 18.0, 44.0),
        );
        let resp = ui.interact(r, ui.scope_id().with("present_end"), Sense::click());
        let (bg, fg) = if th.dark {
            (Color32::from_rgb(0x3A, 0x3C, 0x42), Color32::WHITE)
        } else {
            (th.surface, th.ink)
        };
        let p = ui.painter();
        p.rect_filled(
            r.translate(vec2(0.0, 3.0)),
            CornerRadius::same(22),
            Color32::from_black_alpha(40),
        );
        p.rect_filled(r, CornerRadius::same(22), bg);
        icons.paint(
            p,
            pos2(r.left() + 18.0 + 11.0, r.center().y),
            20.0,
            "m_close",
            fg,
        );
        p.text(
            pos2(r.left() + 18.0 + 22.0 + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tx(label),
            font(15.0, W::Semi),
            fg,
        );
        if resp.clicked() {
            if self.present_drawn() {
                if let Some(p) = &mut self.presentation {
                    p.asking = true;
                }
            } else {
                self.end_presentation(true);
                return;
            }
        }
        let asking = self.presentation.as_ref().is_some_and(|p| p.asking);
        if !asking {
            return;
        }
        let (mut keep, mut resume, mut discard) = (false, false, false);
        crate::material::modal(ui.ctx(), egui::Id::unique("kritzel_present_end"), |ui| {
            ui.set_width(380.0);
            ui.label(
                egui::RichText::new(crate::i18n::t("Präsentation beenden"))
                    .font(font(17.0, W::Semi)),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    crate::i18n::t("Du hast während der Präsentation gezeichnet. Sollen die Zeichnungen übernommen werden?"),
                )
                .color(th.muted),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                keep = ui.button(crate::i18n::t("Übernehmen")).clicked();
                resume = ui.button(crate::i18n::t("Fortsetzen")).clicked();
                discard = ui
                    .button(egui::RichText::new(crate::i18n::t("Verwerfen")).color(th.err))
                    .clicked();
            });
        });
        if keep {
            self.end_presentation(true);
        } else if discard {
            self.end_presentation(false);
        } else if resume && let Some(p) = &mut self.presentation {
            p.asking = false;
        }
    }
}
