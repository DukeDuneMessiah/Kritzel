//! Clip by frame (user request, 2026-11-08): hold the pen button "Ausschnitt" (clip) or press it once, then drag a
//! frame with pen, finger or mouse, in the left or the right notebook. Over a PDF page (also a PDF page in the
//! endless notebook) the PDF region is cut out, otherwise the objects in the frame are copied.
//! The result is on the clipboard; a single image also as an image on the system clipboard.
//! The detailed path with preview remains Einfügen › PDF-Ausschnitt (insert › PDF clip).

use super::*;
use crate::host;
use kritzel_core::{assets, clipboard::Clipboard, geom::Bounds, pdf};
use std::sync::{Arc, mpsc};

/// Whether the frame is active: one-shot (button pressed or command), while the pen button is held, or as a
/// toggle until the next trigger (double tap/button again, setting `clipStays`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ClipMode {
    #[default]
    Off,
    Once,
    Held,
    Stays,
}

/// Running frame in page coordinates.
pub(super) struct QuickClip {
    from: (f64, f64),
    to: (f64, f64),
}

pub(super) type ClipJob = mpsc::Receiver<Result<Clipboard, String>>;

impl Editor {
    /// Toggles the frame in both notebooks.
    pub(super) fn set_clip_mode(&mut self, mode: ClipMode) {
        if mode != ClipMode::Off && self.clip_mode == ClipMode::Off {
            self.pending_toast = Some(if mode == ClipMode::Stays {
                "Ausschnitt an: Rahmen ziehen. Nochmals auslösen (z. B. Doppeltipp) beendet ihn."
                    .into()
            } else {
                "Rahmen um den Ausschnitt ziehen.".into()
            });
        } else if mode == ClipMode::Off && self.clip_mode == ClipMode::Stays {
            self.pending_toast = Some("Ausschnitt aus.".into());
        }
        self.clip_mode = mode;
        if let Some(right) = &mut self.split.editor {
            right.clip_mode = mode;
        }
    }

    pub(super) fn begin_quick_clip(&mut self, x: f32, y: f32) -> bool {
        if self.clip_mode == ClipMode::Off || self.quick_clip.is_some() {
            return false;
        }
        self.quick_clip = Some(QuickClip {
            from: (x as f64, y as f64),
            to: (x as f64, y as f64),
        });
        self.pointer.hold = None;
        true
    }

    pub(super) fn move_quick_clip(&mut self, x: f32, y: f32) -> bool {
        let Some(clip) = &mut self.quick_clip else {
            return false;
        };
        clip.to = (x as f64, y as f64);
        true
    }

    /// Frame finished. `None`: no frame was running. `Some(false)`: only tapped (no frame); the tap then counts
    /// for double-tap commands, so that the clip mode can also be left by double tap.
    pub(super) fn finish_quick_clip(&mut self, x: f32, y: f32) -> Option<bool> {
        if !self.move_quick_clip(x, y) {
            return None;
        }
        let clip = self.quick_clip.take().expect("Rahmen läuft");
        let rect = Bounds {
            l: clip.from.0.min(clip.to.0),
            t: clip.from.1.min(clip.to.1),
            r: clip.from.0.max(clip.to.0),
            b: clip.from.1.max(clip.to.1),
        };
        let min = 6.0 / self.zoom.max(0.01) as f64;
        if rect.r - rect.l < min || rect.b - rect.t < min {
            return Some(false);
        }
        let (tx, rx) = mpsc::channel();
        match self.pdf_under(&rect) {
            Some((bytes, index, bounds)) => {
                host::spawn_job(move || {
                    let result = std::panic::catch_unwind(|| {
                        pdf::clip_page_choice(bytes, index, bounds, true)
                    })
                    .unwrap_or_else(|_| Err("PDF-Verarbeitung fehlgeschlagen.".into()));
                    let _ = tx.send(result);
                });
            }
            None => {
                let _ = tx.send(self.capture_inside(&rect));
            }
        }
        self.clip_job = Some(rx);
        Some(true)
    }

    /// PDF under the frame: background of the page or the most overlapped PDF page in the endless notebook.
    /// Returns the source and the frame relative to the PDF page (0…1).
    fn pdf_under(&mut self, rect: &Bounds) -> Option<(Arc<Vec<u8>>, usize, [f64; 4])> {
        let page = self.page_ref().clone();
        if let Some((_, index, bytes)) = self.pdf_source(&page) {
            let bounds = [
                rect.l / page.w,
                rect.t / page.h,
                rect.r / page.w,
                rect.b / page.h,
            ];
            return Some((bytes, index, bounds));
        }
        let overlap = |b: &Bounds| {
            ((rect.r.min(b.r) - rect.l.max(b.l)).max(0.0))
                * ((rect.b.min(b.b) - rect.t.max(b.t)).max(0.0))
        };
        let (source, index, image) = self
            .elements()
            .iter()
            .filter_map(|element| {
                let (source, index) = assets::pdf_image_source(element)?;
                let Element::Image(image) = element else {
                    return None;
                };
                let b = Bounds {
                    l: image.x,
                    t: image.y,
                    r: image.x + image.w,
                    b: image.y + image.h,
                };
                (overlap(&b) > 0.0).then_some((source, index, b))
            })
            .max_by(|a, b| overlap(&a.2).total_cmp(&overlap(&b.2)))?;
        let mut extra = kritzel_core::model::Extra::new();
        extra.insert("src".into(), source.clone().into());
        extra.insert("idx".into(), index.into());
        let fake = PageRef {
            id: format!("clip-{source}-{index}"),
            w: image.r - image.l,
            h: image.b - image.t,
            tpl: "BLANK".into(),
            endless: None,
            extra,
        };
        let (_, index, bytes) = self.pdf_source(&fake)?;
        let (w, h) = (image.r - image.l, image.b - image.t);
        Some((
            bytes,
            index,
            [
                (rect.l - image.l) / w,
                (rect.t - image.t) / h,
                (rect.r - image.l) / w,
                (rect.b - image.t) / h,
            ],
        ))
    }

    /// Without a PDF: all objects lying entirely inside the frame.
    fn capture_inside(&self, rect: &Bounds) -> Result<Clipboard, String> {
        let ids: Vec<String> = self
            .elements()
            .iter()
            .filter(|element| {
                kritzel_core::selection::bounds(element).is_some_and(|b| {
                    b.l >= rect.l && b.r <= rect.r && b.t >= rect.t && b.b <= rect.b
                })
            })
            .filter_map(|element| element.id().map(str::to_owned))
            .collect();
        if ids.is_empty() {
            return Err("Im Rahmen liegt nichts zum Kopieren.".into());
        }
        Clipboard::capture(&self.file, &self.page_ref().id, &ids)
    }

    /// Finished clip of this notebook.
    pub(super) fn poll_quick_clip(&mut self) -> Option<Result<Clipboard, String>> {
        let job = self.clip_job.as_ref()?;
        match job.try_recv() {
            Ok(result) => {
                self.clip_job = None;
                Some(result)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.clip_job = None;
                Some(Err("Der Ausschnitt wurde abgebrochen.".into()))
            }
        }
    }

    /// In the main notebook: take clips from both notebooks into the shared clipboard.
    pub(super) fn collect_quick_clips(&mut self, ctx: &egui::Context) {
        let mut results = Vec::new();
        if let Some(result) = self.poll_quick_clip() {
            results.push(result);
        }
        if let Some(right) = &mut self.split.editor
            && let Some(result) = right.poll_quick_clip()
        {
            results.push(result);
        }
        let waiting = self.clip_job.is_some()
            || self
                .split
                .editor
                .as_ref()
                .is_some_and(|right| right.clip_job.is_some());
        if waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        for result in results {
            match result {
                Ok(clipboard) => {
                    self.clipboard = Some(clipboard);
                    self.next_id += 1;
                    self.clipboard_id = format!("{}-{}", now_ms(), self.next_id);
                    self.os_copy_pending = true;
                    self.pending_toast = Some(
                        if cfg!(target_os = "android") {
                            "Ausschnitt kopiert. Mit langem Halten an der Zielstelle einfügen."
                        } else {
                            "Ausschnitt kopiert. Mit Strg+V, Rechtsklick oder langem Halten einfügen."
                        }
                        .into(),
                    );
                    if self.clip_mode == ClipMode::Once {
                        self.set_clip_mode(ClipMode::Off);
                    }
                }
                Err(error) => self.pending_toast = Some(error),
            }
        }
    }

    pub(super) fn paint_quick_clip(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        th: &Theme,
        view: View,
    ) {
        if self.clip_mode == ClipMode::Off && self.quick_clip.is_none() {
            return;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let Some(clip) = &self.quick_clip else {
            return;
        };
        let r = Rect::from_two_pos(
            view.to_screen(clip.from.0 as f32, clip.from.1 as f32),
            view.to_screen(clip.to.0 as f32, clip.to.1 as f32),
        );
        painter.rect(
            r,
            CornerRadius::same(2),
            th.acc.gamma_multiply(0.12),
            Stroke::new(1.5, th.acc),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, pen};
    use super::*;
    use crate::pen::Phase;

    fn frame(ed: &mut Editor, ctx: &egui::Context, samples: Vec<crate::pen::Sample>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                ed.shortcuts(ui.ctx());
                ed.collect_quick_clips(ui.ctx());
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn a_held_clip_button_copies_what_lies_inside_the_frame_instead_of_drawing() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"in","pen":"BALLPOINT","c":-16777216,"w":2,"p":[120,120,0.5,160,140,0.5]},
                {"t":"s","id":"out","pen":"BALLPOINT","c":-16777216,"w":2,"p":[400,400,0.5,440,420,0.5]}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ed.pen_action("CLIP", Some(true)).unwrap();
        frame(&mut ed, &ctx, vec![pen(Phase::Down, pos2(100.0, 100.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, pos2(200.0, 200.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, pos2(200.0, 200.0))]);
        frame(&mut ed, &ctx, vec![]);
        let clipboard = ed.clipboard.as_ref().expect("Ausschnitt kopiert");
        assert_eq!(clipboard.elements.len(), 1);
        assert_eq!(ed.elements().len(), 2, "kein Strich gezeichnet");
        assert_eq!(ed.clip_mode, ClipMode::Held, "gehalten bleibt aktiv");
        ed.pen_action("CLIP", Some(false)).unwrap();
        assert_eq!(ed.clip_mode, ClipMode::Off);
        // Press once (setting "nach einem Rahmen zurück", back after one frame): one frame, then drawing again.
        ed.clip_stays = false;
        ed.pen_action("CLIP", None).unwrap();
        frame(&mut ed, &ctx, vec![pen(Phase::Down, pos2(380.0, 380.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, pos2(460.0, 460.0))]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.clip_mode, ClipMode::Off);
        frame(&mut ed, &ctx, vec![pen(Phase::Down, pos2(300.0, 100.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, pos2(340.0, 130.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, pos2(340.0, 130.0))]);
        assert_eq!(ed.elements().len(), 3);
    }

    /// User feedback, 2026-11-09: a double tap switched to clip mode, a second double tap no longer got out of it.
    #[test]
    fn double_tap_toggles_the_clip_frame_on_and_off_again() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        ed.tap_action = "CLIP".into();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let tap = |ed: &mut Editor, t: f64, x: f32| {
            for (phase, dt) in [(Phase::Down, 0.0), (Phase::Up, 0.02)] {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(t + dt),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                        ..Default::default()
                    },
                    |ui| {
                        ed.editor_ui(
                            ui,
                            &Theme::LIGHT,
                            &mut crate::icons::Icons::default(),
                            &crate::pen::PenFrame {
                                samples: vec![pen(phase, pos2(x, 300.0))],
                                near: false,
                            },
                            false,
                        );
                    },
                );
                out.textures_delta.clear();
            }
        };
        tap(&mut ed, 0.0, 300.0);
        tap(&mut ed, 0.2, 301.0);
        assert_eq!(
            ed.clip_mode,
            ClipMode::Stays,
            "erster Doppeltipp schaltet ein"
        );
        assert!(ed.elements().is_empty());
        // A frame does not end the toggle.
        frame(&mut ed, &ctx, vec![pen(Phase::Down, pos2(100.0, 100.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, pos2(200.0, 200.0))]);
        assert_eq!(ed.clip_mode, ClipMode::Stays);
        tap(&mut ed, 2.0, 400.0);
        tap(&mut ed, 2.2, 401.0);
        assert_eq!(
            ed.clip_mode,
            ClipMode::Off,
            "zweiter Doppeltipp schaltet aus"
        );
        assert!(ed.elements().is_empty(), "keine Punkte gezeichnet");
        assert!(ed.undo.is_empty());
    }

    #[test]
    fn the_frame_on_the_right_pdf_cuts_out_that_pdf_area() {
        let pdf = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut right = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        assets::append_pdf(
            &mut right.file,
            "aufgaben",
            &["pdfseite".to_owned()],
            pdf,
            &[(600.0, 800.0)],
        )
        .unwrap();
        right.go(1);
        right.zoom = 1.0;
        right.offset = Vec2::ZERO;
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.split.editor = Some(Box::new(right));
        ed.split.open = true;
        ed.set_clip_mode(ClipMode::Once);
        let right = ed.split.editor.as_mut().unwrap();
        assert!(right.begin_quick_clip(20.0, 20.0));
        assert_eq!(right.finish_quick_clip(580.0, 300.0), Some(true));
        let ctx = egui::Context::default();
        // Up to 30 s: in the debug build with all tests in parallel, PDF rendering in the background sometimes takes
        // longer.
        for _ in 0..1500 {
            ed.collect_quick_clips(&ctx);
            if ed.clipboard.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let clipboard = ed
            .clipboard
            .as_ref()
            .expect("PDF-Ausschnitt in der Zwischenablage");
        assert!(matches!(clipboard.elements.as_slice(), [Element::Image(_)]));
        assert_eq!(ed.clip_mode, ClipMode::Off);
        assert!(ed.split.editor.as_ref().unwrap().clip_job.is_none());
    }
}
