//! Screenshot for visual checks without interaction: `KRITZEL_SCREENSHOT=bild.png` saves the window after
//! a few frames as PNG and closes the app. Only for checking (e.g. new rendering, before/after comparison);
//! without the variable nothing happens.

use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Screenshot {
    path: std::path::PathBuf,
    frames: u32,
    requested: bool,
    saved: Arc<AtomicBool>,
}

/// How many frames to wait before capturing (fonts, images and fitting are done by then).
const WAIT_FRAMES: u32 = 12;

impl Screenshot {
    pub fn from_env() -> Option<Screenshot> {
        let path = std::env::var_os("KRITZEL_SCREENSHOT")?;
        Some(Screenshot {
            path: path.into(),
            frames: 0,
            requested: false,
            saved: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        if self.saved.load(Ordering::Acquire) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if !self.requested && self.frames >= WAIT_FRAMES {
            self.requested = true;
            let (path, saved, repaint) = (self.path.clone(), self.saved.clone(), ctx.clone());
            ctx.request_screenshot(move |image| {
                let [w, h] = image.size;
                let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                match image::RgbaImage::from_raw(w as u32, h as u32, rgba)
                    .map(|img| img.save(&path))
                {
                    Some(Ok(())) => eprintln!("Bildschirmfoto: {}", path.display()),
                    Some(Err(e)) => eprintln!("Bildschirmfoto fehlgeschlagen: {e}"),
                    None => eprintln!("Bildschirmfoto fehlgeschlagen: ungültige Bildgrösse"),
                }
                saved.store(true, Ordering::Release);
                repaint.request_repaint();
            });
        }
        ctx.request_repaint();
    }
}
