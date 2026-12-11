//! PDF output on the desktop (Android `PdfExporter`): the regions from the core are drawn one after another
//! windowlessly with the app's renderer, collected as JPEG and assembled into a PDF by the core. Each page needs
//! at least two frames: fonts, images and PDF backgrounds load in the first, drawing happens in the second.
use crate::editor::Editor;
use eframe::{egui, egui_wgpu, wgpu};
use kritzel_core::pdf_export::{PageImage, Slice};
use std::path::PathBuf;

pub struct PdfExport {
    pub path: PathBuf,
    title: String,
    /// Own view of the filtered copy (core `pdf_export::prepare`); the open notebook stays untouched.
    editor: Box<Editor>,
    slices: Vec<Slice>,
    dpi: u32,
    covers: bool,
    /// Open after saving (dialog).
    pub open_after: bool,
    /// New Android app: then open the share menu (instead of "open").
    pub share_after: bool,
    /// Final notice, e.g. why it was exported as an image instead of vector.
    pub note: Option<&'static str>,
    /// Instead of a PDF, the (only) page as an image in the clipboard ("Seite als Bild teilen", share page as image).
    pub clipboard: bool,
    /// Instead of a PDF, one PNG file per page ("Exportieren als …" › PNG): `path`, then `name-2.png`, … beside it.
    pub png: bool,
    pngs: Vec<Vec<u8>>,
    /// Mixed: only these pages are rendered, the core writes the others as vector
    /// (`pdf_overlay::export_mixed`).
    mixed: Option<kritzel_core::pdf_overlay::VectorOptions>,
    /// Notebook page per rendered image (for the mixed export).
    page_of: Vec<usize>,
    next: usize,
    /// Consecutive frames in which the page was complete.
    frames: u32,
    /// Frames since this page started.
    waited: u32,
    pages: Vec<PageImage>,
}

pub enum Step {
    /// Finished and total page count.
    Working(usize, usize),
    Done(Result<PathBuf, String>),
}

/// Chosen resolution (page units are points), at most 4096 pixels on the long side.
fn pixels_per_unit(w: f64, h: f64, dpi: u32) -> f32 {
    (dpi.clamp(50, 600) as f64 / 72.0).min(4096.0 / w.max(h)) as f32
}

impl PdfExport {
    /// `file` is the already filtered copy; `cover_style` as in the view (tape style).
    pub fn new(
        path: PathBuf,
        title: String,
        file: kritzel_core::KritzelFile,
        options: &kritzel_core::pdf_export::ExportOptions,
        cover_style: i32,
    ) -> Self {
        let mut editor = Box::new(Editor::new(file, None));
        editor.export_view(options.comments, cover_style);
        let slices = editor.export_slices();
        Self {
            path,
            title,
            editor,
            slices,
            dpi: options.dpi,
            covers: options.covers,
            open_after: false,
            share_after: false,
            note: None,
            clipboard: false,
            png: false,
            pngs: Vec::new(),
            mixed: None,
            page_of: Vec::new(),
            next: 0,
            frames: 0,
            waited: 0,
            pages: Vec::new(),
        }
    }

    /// Mixed export: render only pages with a PDF background and endless canvases, the rest as vector.
    pub fn mixed(mut self, options: kritzel_core::pdf_overlay::VectorOptions) -> Self {
        let pages = &self.editor.file.meta.pages;
        self.slices.retain(|slice| {
            pages
                .get(slice.page)
                .is_some_and(|p| p.endless == Some(true) || p.extra.contains_key("src"))
        });
        self.mixed = Some(options);
        self
    }

    pub fn step(&mut self, ctx: &egui::Context, gpu: Option<&egui_wgpu::RenderState>) -> Step {
        if self.slices.is_empty()
            && let Some(options) = &self.mixed
        {
            return Step::Done(self.finish_mixed(options.clone()));
        }
        let editor = &mut self.editor;
        let Some(gpu) = gpu else {
            return Step::Done(Err("Für die PDF-Ausgabe fehlt die GPU-Darstellung.".into()));
        };
        let Some(slice) = self.slices.get(self.next).copied() else {
            return Step::Done(Err("Das Heft hat keinen Inhalt zum Exportieren.".into()));
        };
        let ppp = ctx.pixels_per_point();
        let (w, h) = (slice.rect.r - slice.rect.l, slice.rect.b - slice.rect.t);
        // Output frames of an endless canvas land on their paper (points per page unit).
        let unit_pt = slice.paper_pt.map_or(1.0, |(pw, _)| pw / w);
        let px = pixels_per_unit(w * unit_pt, h * unit_pt, self.dpi) * unit_pt as f32;
        let (shapes, ready) = editor.export_shapes(ctx, &slice, px / ppp, self.covers);
        ctx.request_repaint();
        // New textures (font, images, PDF background) only reach the GPU at the end of a frame: only
        // draw once the page was already complete in the previous frame.
        self.waited += 1;
        self.frames = if ready { self.frames + 1 } else { 0 };
        if self.frames < 2 {
            if self.waited > 600 {
                return Step::Done(Err(
                    "Eine Seite liess sich nicht vollständig laden (PDF-Hintergrund oder Bild)."
                        .into(),
                ));
            }
            return Step::Working(self.next, self.slices.len());
        }
        let size = [
            ((w as f32 * px).round() as u32).max(1),
            ((h as f32 * px).round() as u32).max(1),
        ];
        let jobs = ctx.tessellate(shapes, ppp);
        let rgba = match crate::gpu_capture::render(gpu, &jobs, size, ppp, wgpu::Color::WHITE) {
            Ok(rgba) => rgba,
            Err(error) => return Step::Done(Err(error)),
        };
        // New Android app: no clipboard image, the system share menu instead (PNG via MediaStore).
        #[cfg(target_os = "android")]
        if self.clipboard {
            use image::ImageEncoder;
            let mut png = Vec::new();
            let encoded = image::codecs::png::PngEncoder::new(&mut png).write_image(
                &rgba,
                size[0],
                size[1],
                image::ExtendedColorType::Rgba8,
            );
            let shared = encoded
                .map_err(|error| format!("Seite konnte nicht als Bild erzeugt werden: {error}"))
                .and_then(|()| {
                    let stem: String = self
                        .title
                        .chars()
                        .map(|c| {
                            if c.is_alphanumeric() || c == ' ' || c == '-' {
                                c
                            } else {
                                '_'
                            }
                        })
                        .collect();
                    crate::dialoge::share_bytes(
                        &png,
                        &format!("{}.png", stem.trim()),
                        "image/png",
                        "Seite teilen",
                    )
                });
            return Step::Done(shared.map(|()| self.path.clone()));
        }
        #[cfg(not(target_os = "android"))]
        if self.clipboard {
            ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(
                [size[0] as usize, size[1] as usize],
                &rgba,
            ));
            return Step::Done(Ok(self.path.clone()));
        }
        if self.png {
            use image::ImageEncoder;
            let mut png = Vec::new();
            if let Err(error) = image::codecs::png::PngEncoder::new(&mut png).write_image(
                &rgba,
                size[0],
                size[1],
                image::ExtendedColorType::Rgba8,
            ) {
                return Step::Done(Err(format!(
                    "Seite konnte nicht gespeichert werden: {error}"
                )));
            }
            self.pngs.push(png);
            self.next += 1;
            self.frames = 0;
            self.waited = 0;
            if self.next < self.slices.len() {
                return Step::Working(self.next, self.slices.len());
            }
            return Step::Done(self.write_pngs());
        }
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let mut jpeg = Vec::new();
        if let Err(error) = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode(&rgb, size[0], size[1], image::ExtendedColorType::Rgb8)
        {
            return Step::Done(Err(format!(
                "Seite konnte nicht gespeichert werden: {error}"
            )));
        }
        // Output frames on their paper, otherwise endless canvases at A4 width, paper pages at their own size (page
        // units are points).
        let scale = if slice.paper_pt.is_some() {
            unit_pt
        } else if editor.page_is_endless(slice.page) {
            595.0 / w
        } else {
            1.0
        };
        self.page_of.push(slice.page);
        self.pages.push(PageImage {
            width_pt: w * scale,
            height_pt: h * scale,
            px_w: size[0],
            px_h: size[1],
            jpeg,
        });
        self.next += 1;
        self.frames = 0;
        self.waited = 0;
        if self.next < self.slices.len() {
            return Step::Working(self.next, self.slices.len());
        }
        if let Some(options) = self.mixed.clone() {
            return Step::Done(self.finish_mixed(options));
        }
        let bytes = kritzel_core::pdf_export::write(&self.pages, &self.title);
        Step::Done(crate::host::write_linked(&self.path, &bytes).map(|()| self.path.clone()))
    }

    /// Writes the rendered pages: the first under the chosen name, the others numbered beside it (the same rule as
    /// the core's exports, `ExportedFile::name_for`).
    fn write_pngs(&mut self) -> Result<PathBuf, String> {
        let main = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Kritzel.png".into());
        let pngs = std::mem::take(&mut self.pngs);
        for (index, bytes) in pngs.into_iter().enumerate() {
            let name = kritzel_core::interchange::ExportedFile {
                suffix: if index == 0 {
                    String::new()
                } else {
                    format!("-{}", index + 1)
                },
                bytes: Vec::new(),
            }
            .name_for(&main);
            if index > 0 && cfg!(target_os = "android") {
                // Tablet: the system's save dialog grants exactly one file.
                self.note = Some("Auf dem Tablet wird nur die erste Seite als Bild gespeichert.");
                break;
            }
            crate::host::write_linked(&self.path.with_file_name(name), &bytes)?;
        }
        Ok(self.path.clone())
    }

    fn finish_mixed(
        &mut self,
        options: kritzel_core::pdf_overlay::VectorOptions,
    ) -> Result<PathBuf, String> {
        let mut rendered: std::collections::BTreeMap<usize, Vec<PageImage>> = Default::default();
        for (page, image) in self.page_of.drain(..).zip(self.pages.drain(..)) {
            rendered.entry(page).or_default().push(image);
        }
        let bytes =
            kritzel_core::pdf_overlay::export_mixed(&self.editor.file, &options, &rendered)?;
        crate::host::write_linked(&self.path, &bytes).map(|()| self.path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qa_render;

    fn notebook() -> Editor {
        let mut file = kritzel_core::KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id":"pdf","title":"Übung","pages":[
                {"id":"p1","w":595,"h":842,"tpl":"LINED"}
            ]}))
            .unwrap(),
        );
        file.pages.get_mut("p1").unwrap().elements = serde_json::from_value(serde_json::json!([
            {"t":"s","id":"s","pen":"BALLPOINT","c":-16777216,"w":3,"p":[80,200,0.5,200,170,0.7,320,230,0.5]},
            {"t":"f","id":"f","k":"RECT","pen":"BALLPOINT","c":-14575885,"w":2,"p":[100,300,300,420]},
            {"t":"x","id":"t","text":"Exportierter Text","x":100,"y":480,"size":24,"c":-16777216}
        ]))
        .unwrap();
        let pdf = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        kritzel_core::assets::append_pdf(
            &mut file,
            "blatt",
            &["p2".into()],
            pdf,
            &[(595.0, 842.0)],
        )
        .unwrap();
        Editor::new(file, None)
    }

    /// Windowless on the GPU: `cargo test --lib pdf_export -- --ignored`.
    #[test]
    #[ignore]
    fn exports_every_page_as_it_looks_including_pdf_backgrounds() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let ed = notebook();
        let path = qa_render::dir().join("export.pdf");
        let mut job = PdfExport::new(
            path.clone(),
            "Übung".into(),
            ed.file.clone(),
            &Default::default(),
            0,
        );
        let mut output: Option<egui::FullOutput> = None;
        let mut result = None;
        for frame in 0..400 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 600.0, frame), |ui| {
                if let Step::Done(done) = job.step(ui.ctx(), Some(qa_render::gpu())) {
                    result = Some(done);
                }
            }));
            if result.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        output.unwrap().textures_delta.clear();
        let saved = result.expect("Export fertig").unwrap();
        let bytes = std::sync::Arc::new(std::fs::read(&saved).unwrap());
        let sizes = kritzel_core::pdf::page_sizes(bytes.clone()).unwrap();
        assert_eq!(sizes.len(), 2);
        assert!((sizes[0].0 - 595.0).abs() < 1.0 && (sizes[0].1 - 842.0).abs() < 1.0);
        for i in 0..2 {
            let raster = kritzel_core::pdf::render_page(bytes.clone(), i, 900).unwrap();
            let png = kritzel_core::pdf::raster_png(&raster).unwrap();
            std::fs::write(qa_render::dir().join(format!("export-{}.png", i + 1)), png).unwrap();
            let dark = raster
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] < 100)
                .count();
            assert!(dark > 500, "Seite {} hat Inhalt: {dark}", i + 1);
        }
    }

    /// Exports with options and returns the first page as a raster.
    fn export_first_page(
        file: kritzel_core::KritzelFile,
        options: &kritzel_core::pdf_export::ExportOptions,
        name: &str,
    ) -> kritzel_core::pdf::Raster {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let path = qa_render::dir().join(name);
        let mut job = PdfExport::new(path, "Optionen".into(), file, options, 0);
        let mut output: Option<egui::FullOutput> = None;
        let mut result = None;
        for frame in 0..400 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 600.0, frame), |ui| {
                if let Step::Done(done) = job.step(ui.ctx(), Some(qa_render::gpu())) {
                    result = Some(done);
                }
            }));
            if result.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        output.unwrap().textures_delta.clear();
        let saved = result.expect("Export fertig").unwrap();
        let bytes = std::sync::Arc::new(std::fs::read(saved).unwrap());
        kritzel_core::pdf::render_page(bytes, 0, 600).unwrap()
    }

    /// Export dialog: deselecting contents leaves the page empty; learning covers appear only on request.
    #[test]
    #[ignore]
    fn image_export_follows_the_content_and_cover_options() {
        use kritzel_core::pdf_export::{ExportOptions, prepare};
        let mut ed = notebook();
        ed.file
            .put_cover(
                "p1",
                serde_json::from_value(serde_json::json!(
                    {"id":"band","x":80,"y":600,"w":400,"h":120,"c":-16744448}
                ))
                .unwrap(),
            )
            .unwrap();
        let dark = |r: &kritzel_core::pdf::Raster| {
            r.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] < 100)
                .count()
        };
        let green = |r: &kritzel_core::pdf::Raster| {
            r.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[1] > 90 && p[0] < 60 && p[2] < 60)
                .count()
        };
        let base = ExportOptions {
            vector: false,
            dpi: 100,
            ..Default::default()
        };
        let all = export_first_page(prepare(&ed.file, &[0], &base), &base, "optionen-alle.pdf");
        let none = ExportOptions {
            drawings: false,
            text: false,
            template: false,
            ..base.clone()
        };
        let empty = export_first_page(prepare(&ed.file, &[0], &none), &none, "optionen-leer.pdf");
        assert!(dark(&all) > 500, "mit Inhalt: {}", dark(&all));
        assert!(
            dark(&empty) < 50,
            "ohne Handschrift und Text leer: {}",
            dark(&empty)
        );
        assert!(
            green(&all) < 50,
            "Klebeband standardmässig nicht: {}",
            green(&all)
        );
        let covers = ExportOptions {
            covers: true,
            ..base
        };
        let taped = export_first_page(
            prepare(&ed.file, &[0], &covers),
            &covers,
            "optionen-band.pdf",
        );
        assert!(
            green(&taped) > 2000,
            "Klebeband auf Wunsch: {}",
            green(&taped)
        );
    }

    /// "Exportieren als …" › PNG: one picture per page, the first under the chosen name, the others numbered.
    #[test]
    #[ignore]
    fn png_export_writes_one_picture_per_page() {
        let ed = notebook();
        let pages: Vec<usize> = (0..ed.file.meta.pages.len()).collect();
        assert!(pages.len() >= 2, "the sample has several pages");
        let options = kritzel_core::pdf_export::ExportOptions {
            vector: false,
            dpi: 100,
            ..Default::default()
        };
        let file = kritzel_core::pdf_export::prepare(&ed.file, &pages, &options);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let path = qa_render::dir().join("png-export.png");
        let mut job = PdfExport::new(path.clone(), "Bilder".into(), file, &options, 0);
        job.png = true;
        let mut output: Option<egui::FullOutput> = None;
        let mut result = None;
        for frame in 0..800 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 600.0, frame), |ui| {
                if let Step::Done(done) = job.step(ui.ctx(), Some(qa_render::gpu())) {
                    result = Some(done);
                }
            }));
            if result.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        output.unwrap().textures_delta.clear();
        assert_eq!(result.expect("export finished").unwrap(), path);
        let second = qa_render::dir().join("png-export-2.png");
        for file in [&path, &second] {
            let bytes = std::fs::read(file).unwrap();
            assert!(bytes.starts_with(b"\x89PNG"), "{}", file.display());
            let image = image::load_from_memory(&bytes).unwrap();
            // A4 at 100 dpi.
            assert!((image.width() as i64 - 827).abs() <= 2, "{}", image.width());
        }
    }

    /// "Seite als Bild teilen" (share page as image): one page as an image in the clipboard, no file.
    #[test]
    #[ignore]
    fn share_page_copies_one_image_to_the_clipboard() {
        let ed = notebook();
        let file = kritzel_core::pdf_export::prepare(&ed.file, &[0], &Default::default());
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut job = PdfExport::new(
            PathBuf::new(),
            "Teilen".into(),
            file,
            &Default::default(),
            0,
        );
        job.clipboard = true;
        let mut output: Option<egui::FullOutput> = None;
        let mut copied = None;
        let mut done = false;
        for frame in 0..400 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            let out = ctx.run_ui(qa_render::input(800.0, 600.0, frame), |ui| {
                done |= matches!(
                    job.step(ui.ctx(), Some(qa_render::gpu())),
                    Step::Done(Ok(_))
                );
            });
            for command in &out.platform_output.commands {
                if let egui::OutputCommand::CopyImage(image) = command {
                    copied = Some(image.size);
                }
            }
            output = Some(out);
            if done {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        output.unwrap().textures_delta.clear();
        let size = copied.expect("Bild in der Zwischenablage");
        assert!(size[0] > 500 && size[1] > size[0], "Seite hoch: {size:?}");
    }

    /// Mixed export: paper page as vector (with text), page with a PDF background as an image.
    #[test]
    #[ignore]
    fn mixed_export_keeps_the_paper_page_vector() {
        let ed = notebook();
        let file = kritzel_core::pdf_export::prepare(&ed.file, &[0, 1], &Default::default());
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let path = qa_render::dir().join("gemischt.pdf");
        let mut job = PdfExport::new(
            path.clone(),
            "Gemischt".into(),
            file,
            &Default::default(),
            0,
        )
        .mixed(Default::default());
        let mut output: Option<egui::FullOutput> = None;
        let mut result = None;
        for frame in 0..400 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 600.0, frame), |ui| {
                if let Step::Done(done) = job.step(ui.ctx(), Some(qa_render::gpu())) {
                    result = Some(done);
                }
            }));
            if result.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        output.unwrap().textures_delta.clear();
        result.expect("fertig").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            bytes.windows(5).any(|w| w == b"/Font"),
            "die Papierseite trägt echte Schrift"
        );
        assert!(
            bytes.windows(10).any(|w| w == b"/DCTDecode"),
            "die PDF-Seite als Bild"
        );
        let sizes = kritzel_core::pdf::page_sizes(std::sync::Arc::new(bytes)).unwrap();
        assert_eq!(sizes.len(), 2);
    }
}
