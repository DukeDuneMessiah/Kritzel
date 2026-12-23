//! Pictures and animations for the README (`docs/media/`), recorded without a window: the real app (header bar,
//! ribbon, canvas) runs frame by frame, pen points are injected like from a tablet, every frame is drawn on the GPU
//! into a texture and written as PNG together with its display time (`frames.txt`).
//! `tools/readme/make_media.sh` turns them into GIFs. All content is invented for the pictures (a self-made exercise
//! sheet as PDF, made-up notebooks); nothing personal.
//!
//! `tools/readme/record.sh` (anonymous: empty config folder and home), frames under `target/readme-media/<scene>/`;
//! details in `tools/readme/README.md`.

use super::handwriting::{ink, script};
use super::*;
use crate::pen::{PenInput, Phase, Sample};
use kritzel_core::model::Element;
use std::io::Write as _;
use std::path::PathBuf;

#[path = "editor_readme_media/charts.rs"]
mod charts;

/// Window in points and pixels per point: 1280 × 720 pixels (16:9).
const W: f32 = 1024.0;
const H: f32 = 576.0;
const PPP: f32 = 1.25;
/// Display time of an ordinary frame in hundredths of a second (about 14 frames per second).
const TICK: u32 = 7;

/// Records one scene.
pub(super) struct Rec {
    ctx: egui::Context,
    pub(super) app: crate::App,
    frame: eframe::Frame,
    dir: PathBuf,
    list: Vec<(String, u32)>,
    n: u32,
    t: f64,
    last: Option<String>,
    /// Caption at the bottom of the picture (explains the scene).
    pub(super) caption: Option<String>,
    /// Window size in points (16:9).
    w: f32,
    h: f32,
    /// Texts on the recorded pictures that look German (report `german.txt` in the scene folder).
    german: std::collections::BTreeSet<String>,
    /// Every text of the last frame and where it stands, for [`Rec::press`].
    labels: Vec<(String, Rect)>,
    /// Where a finger or pen presses a button, drawn as a ring.
    press: Option<Pos2>,
    /// Caption close to the lower edge (scenes without the page and zoom pills).
    pub(super) low: bool,
}

impl Rec {
    pub(super) fn new(scene: &str, app: crate::App) -> Self {
        Self::sized(scene, app, W, H)
    }

    /// Larger window for tall dialogs (keep 16:9; the GIF is scaled to the same width anyway).
    pub(super) fn sized(scene: &str, app: crate::App, w: f32, h: f32) -> Self {
        crate::editor::PREDICT_MS.store(0, std::sync::atomic::Ordering::Relaxed);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/readme-media")
            .join(scene);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Self {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            dir,
            list: Vec::new(),
            n: 0,
            t: 0.0,
            last: None,
            caption: None,
            w,
            h,
            german: Default::default(),
            labels: Vec::new(),
            press: None,
            low: false,
        }
    }

    /// One app frame with these pen points and events; `shot`: keep it as a picture.
    pub(super) fn run(&mut self, samples: Vec<Sample>, events: Vec<egui::Event>, shot: bool) {
        self.t += f64::from(TICK) / 100.0;
        let near = !samples.is_empty();
        self.app.pen.inject(samples, near);
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.w, self.h))),
            time: Some(self.t),
            predicted_dt: TICK as f32 / 100.0,
            events,
            focused: true,
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(PPP);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let caption = self.caption.clone();
        let (w, h) = (self.w, self.h);
        // Above the message line of the app, which also sits at the bottom center; `low` scenes have none and only
        // step aside for a question of the app.
        let caption_up = match &app.editor {
            Some(ed) if self.low => (ed.signal.strip.filter(|strip| strip.bottom() > h - 60.0))
                .map_or(34.0, |strip| h - strip.top() + 30.0),
            _ => 88.0,
        };
        let press = self.press;
        let mut output = self.ctx.run_ui(raw, |ui| {
            eframe::App::ui(app, ui, frame);
            if let Some(at) = press {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("readme_press"),
                ));
                let blue = Color32::from_rgb(0x4C, 0x95, 0xFF);
                painter.circle_filled(at, 13.0, blue.gamma_multiply(0.35));
                painter.circle_stroke(at, 13.0, Stroke::new(2.0, blue));
            }
            if let Some(text) = caption.clone() {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("readme_caption"),
                ));
                let galley = painter.layout_no_wrap(
                    text,
                    crate::theme::font(15.0, crate::theme::W::Semi),
                    Color32::WHITE,
                );
                let pill = Rect::from_center_size(
                    pos2(w / 2.0, h - caption_up),
                    galley.size() + vec2(28.0, 14.0),
                );
                painter.rect_filled(
                    pill,
                    CornerRadius::same(16),
                    Color32::from_rgba_unmultiplied(20, 24, 40, 225),
                );
                painter.rect_stroke(
                    pill,
                    CornerRadius::same(16),
                    Stroke::new(1.0, Color32::from_rgb(0x4C, 0x95, 0xFF)),
                    StrokeKind::Inside,
                );
                painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
            }
        });
        crate::qa_render::upload(&mut output);
        // Freed textures (tab switch) need nothing on the capture GPU.
        output.textures_delta.clear();
        self.labels.clear();
        for clipped in &output.shapes {
            tests::collect_labels(&clipped.shape, clipped.clip_rect, &mut self.labels);
        }
        if !shot {
            return;
        }
        // The README is English: note every drawn text that still looks German.
        let mut texts = Vec::new();
        let shapes: Vec<egui::Shape> = output.shapes.iter().map(|c| c.shape.clone()).collect();
        tests::collect_texts(&shapes, &mut texts);
        // Umlauts and frequent German words, or a German catalog text drawn untranslated (the language is English
        // here, so a translatable text differs from its translation).
        let german = tests::regex_lite_german();
        self.german.extend(
            texts
                .into_iter()
                .filter(|text| german(text) || crate::i18n::tr(text) != text.as_str()),
        );
        let jobs = self.ctx.tessellate(std::mem::take(&mut output.shapes), PPP);
        let size = [(self.w * PPP) as u32, (self.h * PPP) as u32];
        let gpu = crate::qa_render::gpu();
        let pixels =
            crate::gpu_capture::render(gpu, &jobs, size, PPP, eframe::wgpu::Color::BLACK).unwrap();
        let name = format!("{:04}.png", self.n);
        self.n += 1;
        image::RgbaImage::from_raw(size[0], size[1], pixels)
            .unwrap()
            .save(self.dir.join(&name))
            .unwrap();
        self.list.push((name.clone(), TICK));
        self.last = Some(name);
    }

    /// Frames without input until images and pages are loaded (not recorded).
    pub(super) fn settle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.run(Vec::new(), Vec::new(), false);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }

    /// Record the current state and keep it on screen for `seconds`.
    pub(super) fn hold(&mut self, seconds: f32) {
        self.run(Vec::new(), Vec::new(), true);
        if let Some(last) = self.list.last_mut() {
            last.1 = (seconds * 100.0).round() as u32;
        }
    }

    pub(super) fn ed(&mut self) -> &mut Editor {
        self.app.editor.as_mut().expect("Heft offen")
    }

    /// Page point → window point.
    pub(super) fn screen(&mut self, x: f32, y: f32) -> Pos2 {
        let ed = self.ed();
        let rect = ed.canvas_rect.expect("Zeichenfläche");
        ed.view(rect).to_screen(x, y)
    }

    /// Page point of the notebook opened on the right → window point.
    pub(super) fn screen_right(&mut self, x: f32, y: f32) -> Pos2 {
        let right = self
            .ed()
            .split
            .editor
            .as_deref_mut()
            .expect("rechts geöffnet");
        let rect = right.canvas_rect.expect("rechte Zeichenfläche");
        right.view(rect).to_screen(x, y)
    }

    /// Draw a stroke given in page points with the pen, `per_frame` points per recorded frame.
    pub(super) fn stroke(&mut self, page: &[(f32, f32)], per_frame: usize, pressure: f32) {
        let points: Vec<Pos2> = page.iter().map(|&(x, y)| self.screen(x, y)).collect();
        self.pen_path(&points, per_frame, pressure);
    }

    /// Pen stroke along window points, `per_frame` points per recorded frame.
    pub(super) fn pen_path(&mut self, points: &[Pos2], per_frame: usize, pressure: f32) {
        let last = points.len().saturating_sub(1);
        for (chunk_index, chunk) in points.chunks(per_frame.max(1)).enumerate() {
            let samples = chunk
                .iter()
                .enumerate()
                .map(|(i, &pos)| {
                    let index = chunk_index * per_frame + i;
                    Sample {
                        time_ms: Some(self.t * 1000.0 + i as f64 * 4.0),
                        captured_at: Some(web_time::Instant::now()),
                        phase: if index == 0 {
                            Phase::Down
                        } else if index == last {
                            Phase::Up
                        } else {
                            Phase::Move
                        },
                        src: Source::Stift,
                        pos,
                        pressure,
                    }
                })
                .collect();
            self.run(samples, Vec::new(), true);
        }
    }

    /// Mouse drag in window points (press, moves, release), recorded.
    pub(super) fn mouse_drag(&mut self, from: Pos2, to: Pos2, steps: usize) {
        let sample = |phase, pos| Sample {
            time_ms: None,
            captured_at: None,
            phase,
            src: Source::Maus,
            pos,
            pressure: 0.5,
        };
        self.run(vec![sample(Phase::Down, from)], Vec::new(), true);
        for i in 1..=steps {
            let pos = from + (to - from) * (i as f32 / steps as f32);
            let phase = if i == steps { Phase::Up } else { Phase::Move };
            self.run(vec![sample(phase, pos)], Vec::new(), true);
        }
    }

    /// One recorded frame of pinch or Ctrl+wheel zoom by `factor` around the window point `at` (goes through the
    /// editor's own zoom handling, including the OneNote edge).
    pub(super) fn zoom_at(&mut self, at: Pos2, factor: f32) {
        self.run(
            Vec::new(),
            vec![egui::Event::PointerMoved(at), egui::Event::Zoom(factor)],
            true,
        );
    }

    /// Mouse click in window points (for buttons drawn by egui).
    pub(super) fn click(&mut self, pos: Pos2, shot: bool) {
        self.run(Vec::new(), vec![egui::Event::PointerMoved(pos)], false);
        for pressed in [true, false] {
            self.run(
                Vec::new(),
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
                shot && !pressed,
            );
        }
    }

    /// Presses the button or tile that shows `label` (the topmost one), with a ring the viewer can follow.
    pub(super) fn press(&mut self, label: &str) {
        let found = self.labels.iter().rev().find(|(text, _)| text == label);
        let at = found
            .unwrap_or_else(|| {
                let shown: Vec<&String> = self.labels.iter().map(|(text, _)| text).collect();
                panic!("{label:?} is not on the picture: {shown:?}")
            })
            .1
            .center();
        self.press = Some(at);
        self.hold(0.45);
        self.press = None;
        self.click(at, true);
    }

    /// Fade from the picture `from` (file name in this scene) to the last one in `steps` frames.
    pub(super) fn crossfade(&mut self, from: &str, steps: u32) {
        let to = self.last.clone().expect("Zielbild");
        let a = image::open(self.dir.join(from)).unwrap().to_rgba8();
        let b = image::open(self.dir.join(&to)).unwrap().to_rgba8();
        let mut frames = Vec::new();
        for k in 1..steps {
            let t = k as f32 / steps as f32;
            let mut mix = a.clone();
            for (p, q) in mix.pixels_mut().zip(b.pixels()) {
                for c in 0..4 {
                    p.0[c] = (p.0[c] as f32 * (1.0 - t) + q.0[c] as f32 * t).round() as u8;
                }
            }
            let name = format!("{:04}.png", self.n);
            self.n += 1;
            mix.save(self.dir.join(&name)).unwrap();
            frames.push((name, 5));
        }
        // The faded frames go in front of the target picture.
        let target = self.list.pop().expect("Zielbild");
        self.list.extend(frames);
        self.list.push(target);
    }

    /// The current state as a picture without caption that is not part of the animation (for [`Self::collage`]).
    pub(super) fn snapshot(&mut self) -> String {
        let caption = self.caption.take();
        self.run(Vec::new(), Vec::new(), true);
        self.caption = caption;
        let (name, _) = self.list.pop().expect("Bild");
        self.last = self.list.last().map(|(n, _)| n.clone());
        name
    }

    /// The pictures (up to four, 16:9) side by side in two rows as one more frame, shown for `seconds`.
    pub(super) fn collage(&mut self, names: &[String], seconds: f32) {
        let (w, h) = ((self.w * PPP) as u32, (self.h * PPP) as u32);
        let gap = 14;
        let th = (h - 3 * gap) / 2;
        let tw = th * 16 / 9;
        let left = (w - 2 * tw - gap) / 2;
        let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([14, 15, 18, 255]));
        for (i, name) in names.iter().take(4).enumerate() {
            let picture = image::open(self.dir.join(name)).unwrap().to_rgba8();
            let small =
                image::imageops::resize(&picture, tw, th, image::imageops::FilterType::Triangle);
            let (col, row) = (i as u32 % 2, i as u32 / 2);
            let (x, y) = (left + col * (tw + gap), gap + row * (th + gap));
            image::imageops::overlay(&mut out, &small, i64::from(x), i64::from(y));
        }
        let name = format!("{:04}.png", self.n);
        self.n += 1;
        out.save(self.dir.join(&name)).unwrap();
        self.list
            .push((name.clone(), (seconds * 100.0).round() as u32));
        self.last = Some(name);
    }

    /// Name of the last recorded picture.
    pub(super) fn last_name(&self) -> String {
        self.last.clone().expect("Bild")
    }

    /// Write the frame list for the GIF script.
    pub(super) fn finish(self) {
        let mut out = std::fs::File::create(self.dir.join("frames.txt")).unwrap();
        for (name, delay) in &self.list {
            writeln!(out, "{name} {delay}").unwrap();
        }
        if !self.german.is_empty() {
            let report: Vec<&str> = self.german.iter().map(String::as_str).collect();
            std::fs::write(self.dir.join("german.txt"), report.join("\n") + "\n").unwrap();
        }
    }
}

/// Folder "Studium" with made-up notebooks; returns the folder.
pub(super) fn study_folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("kritzel-readme-{name}"))
        .join("Studies");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("_data")).unwrap();
    root
}

pub(super) fn app_for(root: &std::path::Path, dark: bool) -> crate::App {
    app_with(root, dark, |_| {})
}

pub(super) fn app_with(
    root: &std::path::Path,
    dark: bool,
    settings: impl FnOnce(&mut kritzel_core::settings::Settings),
) -> crate::App {
    let mut cfg = crate::Config {
        root: Some(root.to_path_buf()),
        ..Default::default()
    };
    cfg.settings.one_note_layout = true;
    cfg.settings.dark_mode = if dark { 2 } else { 1 };
    cfg.settings.show_perf = false;
    // README in English; no stroke prediction, so recorded strokes look exactly like the hand.
    cfg.settings.language = "en".into();
    cfg.settings.pen_prediction = Some(false);
    settings(&mut cfg.settings);
    crate::App::build(cfg, PenInput::empty(), None)
}

/// Text element.
fn text(id: &str, text: &str, x: f64, y: f64, size: f64, color: i64) -> Element {
    serde_json::from_value(serde_json::json!({
        "t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":color
    }))
    .unwrap()
}

/// A made-up exercise sheet as a real PDF with a text layer (written by Kritzel's own vector export).
pub(super) fn exercise_pdf() -> Vec<u8> {
    let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "blatt", "title": "Problem Set 5", "pages": [{"id":"p","w":595,"h":842,"tpl":"BLANK"}]
    }))
    .unwrap();
    let mut file = kritzel_core::KritzelFile::new(meta);
    let ink = -14540254;
    let grey = -10066330;
    let lines = [
        ("t0", "Calculus I  -  Problem Set 5", 56.0, 54.0, 20.0, ink),
        (
            "t1",
            "Due Friday, 10:15 am  ·  groups of up to three",
            56.0,
            84.0,
            10.5,
            grey,
        ),
        (
            "t2",
            "Problem 1  (Derivatives, 6 points)",
            56.0,
            128.0,
            13.0,
            ink,
        ),
        (
            "t3",
            "Find the derivatives of the following functions.",
            56.0,
            152.0,
            11.0,
            ink,
        ),
        ("t4", "a)   f(x) = x² · sin(x)", 76.0, 178.0, 12.0, ink),
        (
            "t5",
            "b)   g(x) = e^(3x) / (1 + x²)",
            76.0,
            262.0,
            12.0,
            ink,
        ),
        ("t6", "c)   h(x) = ln(cos x)", 76.0, 346.0, 12.0, ink),
        (
            "t7",
            "Problem 2  (Curve sketching, 4 points)",
            56.0,
            444.0,
            13.0,
            ink,
        ),
        (
            "t8",
            "Find the zeros, extrema and inflection points of f(x) = x³ - 3x.",
            56.0,
            468.0,
            11.0,
            ink,
        ),
        (
            "t9",
            "Sketch the graph on the interval [-2, 2].",
            56.0,
            488.0,
            11.0,
            ink,
        ),
    ];
    file.pages.entry("p".into()).or_default().elements = lines
        .iter()
        .map(|&(id, t, x, y, size, c)| text(id, t, x, y, size, c))
        .collect();
    kritzel_core::pdf_overlay::export_vector(&file).unwrap()
}

/// Preset of the default palette by pen kind and color.
pub(super) fn preset(ed: &Editor, kind: &str, color: u32) -> kritzel_core::pen_presets::Preset {
    ed.presets
        .iter()
        .find(|p| p.kind == kind && p.color == color as i32)
        .cloned()
        .unwrap_or(kritzel_core::pen_presets::Preset {
            kind: kind.into(),
            color: color as i32,
            width: if kind == "HIGHLIGHTER" { 14.0 } else { 1.0 },
            extra: Default::default(),
        })
}

fn save_notebook(file: &kritzel_core::KritzelFile, root: &std::path::Path, name: &str) -> PathBuf {
    // A plausible date in the library instead of 1970.
    let mut file = file.clone();
    file.meta.created = 1_794_000_000_000;
    file.meta.modified = 1_795_000_000_000;
    let file = &file;
    let path = root.join("_data").join(format!("{name}.kritzel"));
    crate::host::save_notebook(file, &path).unwrap();
    path
}

/// Paths of the made-up notebooks.
pub(super) struct Study {
    pub(super) analysis: PathBuf,
    pub(super) physik: PathBuf,
    pub(super) ideen: PathBuf,
}

const BLUE: u32 = 0xff1565c0;
const RED: u32 = 0xffd32f2f;

/// The solution of task a) as finished notes on the exercise sheet (highlighter, blue ink, red check).
fn analysis_notes() -> Vec<Element> {
    let mut out: Vec<Element> = vec![
        serde_json::from_value(serde_json::json!({
            "t":"s","id":"hl","pen":"HIGHLIGHTER","c":0xffffe600u32 as i32,"w":14,
            "p":[54,136,0.6,150,135,0.6,250,136.5,0.6,318,136,0.6]
        }))
        .unwrap(),
    ];
    out.extend(ink(
        "a1",
        "f'(x) = 2x · sin(x) + x² · cos(x)",
        96.0,
        214.0,
        15.0,
        BLUE,
    ));
    out.extend(ink(
        "a2",
        "= x · (2 sin(x) + x cos(x))",
        140.0,
        244.0,
        15.0,
        BLUE,
    ));
    out.extend(ink("ok", "✓", 330.0, 246.0, 18.0, RED));
    out
}

/// Notebooks of the study folder: the exercise sheet "Calculus I" (`notes`: with the solution already written),
/// "Physics" with three squared pages, "Ideas" as an endless canvas (mind map on slate paper), "Linear Algebra".
pub(super) fn study_notebooks(root: &std::path::Path, notes: bool) -> Study {
    let ink_light = 0xfff3f4f6u32;
    let lined = |id: &str, title: &str, tpl: &str, pages: usize| {
        let pages: Vec<serde_json::Value> = (0..pages)
            .map(|i| serde_json::json!({"id": format!("p{i}"), "w": 595, "h": 842, "tpl": tpl}))
            .collect();
        let meta: kritzel_core::DocMeta =
            serde_json::from_value(serde_json::json!({"id": id, "title": title, "pages": pages}))
                .unwrap();
        kritzel_core::KritzelFile::new(meta)
    };
    // Physik: squared paper, kinematics in handwriting on three pages.
    let mut physik = lined("ph", "Physics", "GRID", 3);
    let pages = [
        vec![
            text("h0", "Kinematics", 56.0, 48.0, 26.0, -14540254),
            text("h1", "uniform acceleration", 56.0, 92.0, 14.0, -10066330),
        ],
        vec![text(
            "h2",
            "Force and momentum",
            56.0,
            48.0,
            26.0,
            -14540254,
        )],
        vec![text("h3", "Energy", 56.0, 48.0, 26.0, -14540254)],
    ];
    for (i, mut elements) in pages.into_iter().enumerate() {
        match i {
            0 => {
                elements.extend(ink("k1", "v(t) = v0 + a · t", 70.0, 170.0, 20.0, BLUE));
                elements.extend(ink(
                    "k2",
                    "s(t) = s0 + v0 t + a t²/2",
                    70.0,
                    220.0,
                    20.0,
                    BLUE,
                ));
                elements.extend(ink("k3", "a = dv/dt", 70.0, 270.0, 20.0, RED));
            }
            1 => {
                elements.extend(ink("f1", "F = m · a", 70.0, 170.0, 22.0, BLUE));
                elements.extend(ink("f2", "p = m · v", 70.0, 220.0, 22.0, BLUE));
                elements.extend(ink("f3", "F = dp/dt", 70.0, 270.0, 22.0, RED));
            }
            _ => {
                elements.extend(ink("e1", "E = m · v²/2", 70.0, 170.0, 22.0, BLUE));
            }
        }
        physik.pages.entry(format!("p{i}")).or_default().elements = elements;
    }
    for text_el in physik
        .pages
        .values_mut()
        .flat_map(|p| p.elements.iter_mut())
    {
        if let Element::Text(t) = text_el {
            t.extra.insert("f".into(), "hand".into());
        }
    }
    // Ideen: endless canvas on slate paper with a small mind map.
    let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "ideen", "title": "Ideas", "pages": [kritzel_core::endless::new_page("ep".into())]
    }))
    .unwrap();
    let mut ideen = kritzel_core::KritzelFile::new(meta);
    let sticky = |id: &str, label: &str, x: f64, y: f64, bg: u32| -> Element {
        serde_json::from_value(serde_json::json!({
            "t":"x","id":id,"text":label,"x":x,"y":y,"size":20,"c":-14540254,
            "f":"hand","bg":bg as i32,"w":170,"al":"c","sh":1
        }))
        .unwrap()
    };
    let arrow = |id: &str, a: (f64, f64), b: (f64, f64)| -> Element {
        serde_json::from_value(serde_json::json!({
            "t":"f","id":id,"k":"ARROW","pen":"BALLPOINT","c":0xffb0bac8u32 as i32,"w":2.5,
            "p":[a.0,a.1,b.0,b.1]
        }))
        .unwrap()
    };
    let mut map: Vec<Element> = vec![
        serde_json::from_value(serde_json::json!({
            "t":"f","id":"mitte","k":"ELLIPSE","pen":"BALLPOINT","c":0xff4c95ffu32 as i32,"w":3,
            "p":[600,380,760,380,600,450]
        }))
        .unwrap(),
        serde_json::from_value(serde_json::json!({
            "t":"x","id":"titel","text":"Study plan · semester 3","x":470,"y":362,"size":26,"c":ink_light as i32,
            "f":"hand","w":260,"al":"c"
        }))
        .unwrap(),
        sticky("n1", "Calculus I", 120.0, 120.0, 0xfffff3a3),
        sticky("n2", "Physics", 960.0, 120.0, 0xffc8f2d4),
        sticky("n3", "Linear Algebra", 120.0, 640.0, 0xffcfe3ff),
        sticky("n4", "Exams", 960.0, 640.0, 0xffffd1e3),
        arrow("p1", (470.0, 340.0), (300.0, 190.0)),
        arrow("p2", (730.0, 340.0), (950.0, 190.0)),
        arrow("p3", (470.0, 420.0), (300.0, 630.0)),
        arrow("p4", (730.0, 420.0), (950.0, 630.0)),
    ];
    map.extend(ink("m1", "f'(x) = 2x", 140.0, 250.0, 22.0, 0xffffd866));
    map.extend(ink("m2", "F = m · a", 990.0, 250.0, 22.0, 0xff66e07a));
    map.extend(ink("m3", "x² + 1 = 0", 140.0, 770.0, 22.0, 0xff40c4ff));
    map.extend(ink("m4", "13 / 2 / 1", 990.0, 770.0, 22.0, 0xffff4da6));
    ideen.pages.entry("ep".into()).or_default().elements = map;
    ideen
        .set_endless(
            "ep",
            kritzel_core::endless::Config {
                bg: "DOTS".into(),
                paper: Some(0x2B2F36),
                ..Default::default()
            },
        )
        .unwrap();
    // Linear Algebra: lined, a few notes.
    let mut la = lined("la", "Linear Algebra", "LINED", 2);
    la.pages.entry("p0".into()).or_default().elements =
        ink("l1", "x² + 1 = 0", 70.0, 140.0, 20.0, BLUE);
    save_notebook(&la, root, "la");
    let mut analysis = kritzel_core::assets::pdf_notebook(
        "analysis".into(),
        "Calculus I".into(),
        0,
        exercise_pdf(),
    )
    .unwrap();
    if notes {
        let page = analysis.meta.pages[0].id.clone();
        analysis.pages.entry(page).or_default().elements = analysis_notes();
    }
    Study {
        physik: save_notebook(&physik, root, "ph"),
        ideen: save_notebook(&ideen, root, "ideen"),
        analysis: save_notebook(&analysis, root, "analysis"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writing on the exercise sheet in the OneNote view, dark.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_hero() {
        let root = study_folder("hero");
        let study = study_notebooks(&root, false);
        let (lab, xlsx_path, bytes) = lab_notebook(&root);
        let mut rec = Rec::new("hero", app_for(&root, true));
        // 1. Write on the PDF: highlight the task, the solution of a) in blue, checked in red.
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.caption = Some("Write right on your PDFs …".into());
        rec.hold(1.0);
        let marker = preset(rec.ed(), "HIGHLIGHTER", 0xffffe600);
        rec.ed().apply_preset(marker);
        rec.stroke(
            &[
                (54.0, 136.0),
                (150.0, 135.0),
                (250.0, 136.5),
                (318.0, 136.0),
            ],
            2,
            0.6,
        );
        let blue = preset(rec.ed(), "FOUNTAIN", 0xff1565c0);
        rec.ed().apply_preset(blue);
        for stroke in script("f'(x) = 2x · sin(x) + x² · cos(x)", 96.0, 214.0, 15.0) {
            rec.stroke(&stroke, 16, 0.6);
        }
        for stroke in script("= x · (2 sin(x) + x cos(x))", 140.0, 244.0, 15.0) {
            rec.stroke(&stroke, 16, 0.6);
        }
        let red = preset(rec.ed(), "FOUNTAIN", 0xffd32f2f);
        rec.ed().apply_preset(red);
        for stroke in script("✓", 330.0, 246.0, 18.0) {
            rec.stroke(&stroke, 5, 0.7);
        }
        rec.hold(1.0);
        let pdf = rec.last_name();
        let tiles = vec![rec.snapshot()];
        // 2. Endless canvas: the mind map, zooming out.
        rec.app.open_wait(&study.ideen);
        rec.settle(10);
        rec.ed().offset += vec2(-140.0, -250.0);
        rec.settle(2);
        rec.caption = Some("… plan the semester on an endless canvas …".into());
        rec.hold(0.6);
        rec.crossfade(&pdf, 6);
        let middle = rec.ed().canvas_rect.expect("Zeichenfläche").center();
        for _ in 0..12 {
            rec.zoom_at(middle, 0.94);
        }
        rec.hold(1.0);
        let endless = rec.last_name();
        let mut tiles = tiles;
        tiles.push(rec.snapshot());
        // 3. Excel table and chart: a value typed in, the chart grows.
        rec.app.open_wait(&lab);
        rec.settle(6);
        let table = lab_table(&mut rec, xlsx_path, bytes);
        rec.caption = Some("… keep Excel tables and charts in sync …".into());
        rec.settle(8);
        rec.hold(0.6);
        rec.crossfade(&endless, 6);
        type_lab_value(&mut rec, &table);
        rec.hold(1.0);
        let charts = rec.last_name();
        tiles.push(rec.snapshot());
        // 4. Math that tidies itself up (the setting; the editor takes it from there each frame).
        rec.app.cfg.settings.math_mode = true;
        rec.app.open_wait(&study.physik);
        rec.ed().show_pages = false;
        rec.settle(10);
        rec.ed().go(2);
        let blue = preset(rec.ed(), "FOUNTAIN", 0xff1565c0);
        rec.ed().apply_preset(blue);
        rec.settle(4);
        write_math_demo(&mut rec, false, 12, |rec| {
            rec.caption = Some("… and math that tidies itself up".into());
            rec.hold(0.4);
            rec.crossfade(&charts, 6);
        });
        rec.hold(1.2);
        let math = rec.last_name();
        tiles.push(rec.snapshot());
        // 5. Everything at a glance.
        rec.collage(&tiles, 3.2);
        rec.crossfade(&math, 8);
        rec.finish();
    }

    /// The three kinds of notebooks one after the other: pages, endless canvas, PDF.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_modes() {
        use kritzel_core::endless::CanvasMode;
        let root = study_folder("modes");
        let study = study_notebooks(&root, true);
        // OneNote-style page: lecture notes from the top left, more further right and down.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "vorlesung", "title": "Lecture notes", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut notes = kritzel_core::KritzelFile::new(meta);
        let mut elements = vec![
            text("v0", "Lecture 7 · Linear maps", 40.0, 28.0, 24.0, -14540254),
            text("v1", "Example", 640.0, 300.0, 18.0, -10066330),
        ];
        for (n, (line, base)) in [
            ("f(u + v) = f(u) + f(v)", 110.0),
            ("f(a·v) = a·f(v)", 150.0),
            ("→ linear map", 190.0),
        ]
        .iter()
        .enumerate()
        {
            elements.extend(ink(&format!("l{n}"), line, 48.0, *base, 22.0, BLUE));
        }
        elements.extend(ink("b0", "f(x) = 3x", 640.0, 360.0, 22.0, BLUE));
        elements.extend(ink("b1", "f(1) = 3", 640.0, 400.0, 22.0, BLUE));
        elements.extend(ink("b2", "f(2) = 6 ✓", 640.0, 440.0, 22.0, BLUE));
        notes.pages.entry("ep".into()).or_default().elements = elements;
        let notes = save_notebook(&notes, &root, "vorlesung");
        let mut rec = Rec::new(
            "modes",
            app_with(&root, true, |s| s.page_view = "scroll".into()),
        );
        // 1. Pages: zoomed out, so that the sheets and the gaps between them show.
        rec.app.open_wait(&study.physik);
        rec.ed().show_pages = false;
        rec.settle(12);
        let zoom = rec.ed().zoom;
        rec.ed().zoom = zoom * 0.3;
        rec.ed().offset = vec2(330.0, 24.0);
        rec.settle(4);
        rec.caption =
            Some("Pages · like a paper notebook: A4 or A5, lined, squared, dotted".into());
        rec.hold(1.2);
        for _ in 0..12 {
            rec.ed().pan_view(vec2(0.0, -32.0));
            rec.run(Vec::new(), Vec::new(), true);
        }
        rec.hold(0.8);
        let pages = rec.last_name();
        // 2. OneNote page: zooming out keeps it pinned to the top left, it grows to the right and down.
        rec.app.open_wait(&notes);
        rec.ed().set_canvas_override(Some(CanvasMode::OneNote));
        rec.settle(10);
        rec.caption =
            Some("OneNote page · pinned to the top left, grows to the right and down".into());
        rec.hold(1.2);
        rec.crossfade(&pages, 6);
        let rect = rec.ed().canvas_rect.expect("Zeichenfläche");
        for _ in 0..8 {
            rec.zoom_at(rect.center(), 0.91);
        }
        rec.hold(1.0);
        for _ in 0..8 {
            rec.zoom_at(rect.center(), 1.0 / 0.91);
        }
        rec.hold(0.6);
        let onenote = rec.last_name();
        // 3. Endless canvas: zoom out around the mind map, then room in every direction.
        rec.app.open_wait(&study.ideen);
        rec.settle(10);
        // The middle of the mind map (the oval) into the middle of the window.
        rec.ed().offset += vec2(-140.0, -250.0);
        rec.settle(2);
        rec.caption =
            Some("Endless canvas · room in every direction, zoom out for the big picture".into());
        rec.hold(1.2);
        rec.crossfade(&onenote, 6);
        let rect = rec.ed().canvas_rect.expect("Zeichenfläche");
        let middle = rect.center();
        for _ in 0..9 {
            rec.zoom_at(middle, 0.91);
        }
        rec.hold(0.6);
        for i in 0..16 {
            let angle = i as f32 / 16.0 * std::f32::consts::TAU;
            rec.ed().pan_view(vec2(angle.cos(), angle.sin()) * 28.0);
            rec.run(Vec::new(), Vec::new(), true);
        }
        rec.hold(0.8);
        let endless = rec.last_name();
        // 4. PDF.
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.caption =
            Some("PDF · write right on the problem set, the notes stay in the PDF".into());
        rec.hold(2.4);
        rec.crossfade(&endless, 6);
        rec.finish();
    }

    /// Print preview of the endless canvas: frames for A4 portrait, landscape, one page.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_print_preview() {
        let root = study_folder("print");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("print-preview", app_for(&root, true));
        rec.app.open_wait(&study.ideen);
        rec.settle(10);
        rec.ed().fit_endless_content();
        rec.settle(4);
        rec.ed().zoom *= 0.8;
        rec.ed().offset += vec2(70.0, 60.0);
        rec.caption = Some("Exporting shows the print pages first".into());
        rec.hold(1.2);
        rec.ed().toggle_frame_edit();
        rec.ed().pending_toast = None;
        rec.hold(1.6);
        use kritzel_core::print_frames::{Fit, Layout, Paper};
        for (layout, caption) in [
            (
                Layout {
                    paper: Paper::A4,
                    landscape: true,
                    fit: Fit::Width,
                },
                "A4 landscape · page breaks between the lines",
            ),
            (
                Layout {
                    paper: Paper::A4,
                    landscape: false,
                    fit: Fit::Actual,
                },
                "Real size · pages side by side, empty ones left out",
            ),
            (
                Layout {
                    paper: Paper::A3,
                    landscape: true,
                    fit: Fit::OnePage,
                },
                "Everything on one page (A3 landscape)",
            ),
        ] {
            if let Some(edit) = rec.ed().frame_edit.as_mut() {
                edit.layout = layout;
            }
            rec.ed().relayout_frames();
            rec.ed().pending_toast = None;
            rec.caption = Some(caption.into());
            rec.hold(1.8);
        }
        rec.finish();
    }

    /// Selecting PDF text with the mouse while the pen is chosen.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_pdf_text() {
        let root = study_folder("pdftext");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("pdf-text", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        let blue = preset(rec.ed(), "FOUNTAIN", BLUE);
        rec.ed().apply_preset(blue);
        rec.settle(12);
        rec.caption =
            Some("Mouse on PDF text: select instead of draw, the pen keeps writing".into());
        rec.hold(1.0);
        let from = rec.screen(58.0, 158.0);
        let to = rec.screen(318.0, 158.0);
        rec.mouse_drag(from, to, 24);
        rec.hold(2.4);
        rec.finish();
    }

    /// Full view: header bar and ribbon disappear, the pens float.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_full_view() {
        let root = study_folder("full");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("full-view", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.caption = Some("Full view · only the page, the pens float at the top".into());
        rec.hold(1.2);
        let ctx = rec.ctx.clone();
        rec.app.set_full_view(&ctx, true);
        rec.app.toast = None;
        rec.settle(2);
        rec.hold(1.0);
        let red = preset(rec.ed(), "FOUNTAIN", RED);
        rec.ed().apply_preset(red);
        for stroke in script("✓", 330.0, 214.0, 18.0) {
            rec.stroke(&stroke, 5, 0.7);
        }
        rec.hold(1.6);
        rec.app.set_full_view(&ctx, false);
        rec.settle(2);
        rec.hold(1.2);
        rec.finish();
    }

    /// The four looks (Atelier, Sage, Sunset, Classic), dark and light: the same page fades from one to the next.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_theme() {
        let root = study_folder("theme");
        study_notebooks(&root, true);
        // The start page shows more of the look than a full page would.
        let mut rec = Rec::new("theme", app_for(&root, true));
        rec.settle(20);
        // The four looks, each dark or light; back to the first one at the end so the GIF loops smoothly.
        let mut previous: Option<String> = None;
        for (style, dark, caption) in [
            ("atelier", 2, "Atelier · dark"),
            ("atelier", 1, "Atelier · light"),
            ("sage", 1, "Sage · light"),
            ("sunset", 2, "Sunset · dark"),
            ("paper", 2, "Classic · plain paper and deep black"),
            ("paper", 1, "Classic · light"),
            ("atelier", 2, "Atelier · dark"),
        ] {
            rec.app.cfg.settings.ui_theme = style.into();
            rec.app.cfg.settings.dark_mode = dark;
            rec.caption = Some(caption.into());
            rec.settle(3);
            rec.hold(1.6);
            if let Some(from) = &previous {
                rec.crossfade(from, 7);
            }
            previous = Some(rec.last_name());
        }
        rec.finish();
    }

    /// Settings: picture tiles switch dark/light, writing aids show what they do.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_settings() {
        let root = study_folder("settings");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("settings", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.settle(8);
        rec.app.settings_open = true;
        rec.app.settings_section = 0;
        rec.caption = Some("Settings show what they do".into());
        rec.settle(2);
        rec.hold(1.6);
        // The tile "Hell": the whole app switches at once.
        rec.app.cfg.settings.dark_mode = 1;
        rec.settle(2);
        rec.hold(1.6);
        rec.app.cfg.settings.dark_mode = 2;
        rec.settle(2);
        rec.hold(0.8);
        // Writing aids: the animations play once when the page opens.
        rec.app.settings_section = 2;
        rec.caption = None;
        rec.run(Vec::new(), Vec::new(), false);
        for _ in 0..12 {
            rec.run(
                Vec::new(),
                vec![
                    egui::Event::PointerMoved(pos2(W * 0.6, H * 0.6)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -40.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: Default::default(),
                    },
                ],
                false,
            );
        }
        // Let the smooth scrolling arrive.
        for _ in 0..20 {
            rec.run(Vec::new(), Vec::new(), false);
        }
        // Restart the previews now that they are in view, as when a setting changes: switch each value once
        // and back.
        let before = rec.app.cfg.settings.clone();
        {
            let s = &mut rec.app.cfg.settings;
            s.stylus_only = !s.stylus_only;
            s.shape_recognition = !s.shape_recognition;
            s.math_mode = !s.math_mode;
            s.smoothing = (s.smoothing + 1) % 4;
        }
        rec.run(Vec::new(), Vec::new(), false);
        rec.app.cfg.settings = before;
        for _ in 0..50 {
            rec.run(Vec::new(), Vec::new(), true);
        }
        rec.hold(1.2);
        rec.finish();
    }

    /// English check: renders many screens of the app in English and lists every drawn text that still looks
    /// German (notebook content excluded by hand when reading the list). Report in `target/i18n-report.txt`.
    /// `cargo test -p kritzel-desktop --lib english_ui_check -- --ignored --nocapture`
    #[test]
    #[ignore = "Prüfbericht der Übersetzung"]
    fn english_ui_check() {
        let german = regex_lite_german();
        let root = study_folder("english");
        let study = study_notebooks(&root, true);
        crate::i18n::set(crate::i18n::Lang::EN);
        let mut app = app_with(&root, true, |s| s.language = "en".into());
        let mut found: std::collections::BTreeMap<String, String> = Default::default();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut t = 0.0;
        let mut shot = |app: &mut crate::App, screen: &str, events: Vec<egui::Event>| {
            for i in 0..3 {
                t += 0.1;
                let mut raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                    time: Some(t),
                    events: if i == 1 { events.clone() } else { Vec::new() },
                    ..Default::default()
                };
                raw.viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(1.0);
                let mut out = ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut frame));
                out.textures_delta.clear();
                if i == 2 {
                    let mut texts = Vec::new();
                    collect_texts(
                        &out.shapes
                            .iter()
                            .map(|c| c.shape.clone())
                            .collect::<Vec<_>>(),
                        &mut texts,
                    );
                    for text in texts {
                        if german(&text) {
                            found.entry(text).or_insert_with(|| screen.to_string());
                        }
                    }
                }
            }
        };
        shot(&mut app, "Bibliothek", Vec::new());
        app.open_wait(&study.analysis);
        for ribbon in crate::editor::Ribbon::ALL {
            app.ribbon = ribbon;
            shot(&mut app, &format!("Ribbon {ribbon:?}"), Vec::new());
        }
        app.editor
            .as_mut()
            .unwrap()
            .open_canvas_menu(pos2(300.0, 300.0), 100.0, 100.0);
        shot(&mut app, "Kontextmenü", Vec::new());
        app.cfg.settings.one_note_layout = false;
        shot(&mut app, "Klassisch", Vec::new());
        app.cfg.settings.one_note_layout = true;
        app.open_wait(&study.ideen);
        app.ribbon = crate::editor::Ribbon::Page;
        shot(&mut app, "Endlos Seite", Vec::new());
        app.editor.as_mut().unwrap().toggle_frame_edit();
        shot(&mut app, "Ausgaberahmen", Vec::new());
        app.editor.as_mut().unwrap().frame_edit = None;
        app.open_wait(&study.physik);
        app.settings_open = true;
        for section in 0..7 {
            app.settings_section = section;
            shot(&mut app, &format!("Einstellungen {section}"), Vec::new());
        }
        // Toggle conditional settings so hidden sub-rows (pen wheel, classic row, custom palette, etc.) are checked too.
        app.cfg.settings.pen_wheel = true;
        app.cfg.settings.goodnotes_style = true;
        app.cfg.settings.pen_prediction = Some(true);
        app.cfg.settings.stylus_only = true;
        app.cfg.settings.one_note_layout = false;
        for section in 0..7 {
            app.settings_section = section;
            shot(
                &mut app,
                &format!("Einstellungen alt {section}"),
                Vec::new(),
            );
        }
        app.settings_open = false;
        let ed = app.editor.as_ref().unwrap();
        let mut dialog = crate::export_dialog::ExportDialog::new(
            app.cfg.settings.pdf_export.clone(),
            &ed.file.meta.title,
            0,
            ed.file.meta.pages.len(),
        );
        dialog.fits_original = false;
        app.export_dialog = Some(dialog);
        shot(&mut app, "Export", Vec::new());
        crate::i18n::set(crate::i18n::Lang::DE);
        let report: String = found
            .iter()
            .map(|(text, screen)| format!("{screen}\t{}\n", text.replace('\n', "⏎")))
            .collect();
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/i18n-report.txt");
        std::fs::write(&path, &report).unwrap();
        eprintln!(
            "{} deutsche Texte, Bericht: {}",
            found.len(),
            path.display()
        );
    }

    /// Press on the "Physics" tab, drag it in front of "Calculus I", release: the order is stored.
    #[test]
    fn dragging_a_tab_reorders_the_tabs() {
        let root = study_folder("tabdrag");
        let study = study_notebooks(&root, false);
        let mut app = app_with(&root, true, |s| s.language = "de".into());
        crate::i18n::set(crate::i18n::Lang::DE);
        app.open_wait(&study.physik);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut t = 0.0;
        let mut run = |app: &mut crate::App, events: Vec<egui::Event>| {
            t += 0.05;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| eframe::App::ui(app, ui, &mut frame),
            );
            out.textures_delta.clear();
            out.shapes
        };
        let shapes = run(&mut app, Vec::new());
        let find = |shapes: &[egui::epaint::ClippedShape], name: &str| -> Pos2 {
            let mut found = None;
            fn walk(shape: &egui::Shape, name: &str, found: &mut Option<Pos2>) {
                match shape {
                    egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, name, found)),
                    egui::Shape::Text(text) if text.galley.text() == name && text.pos.y < 40.0 => {
                        *found = Some(text.pos + text.galley.size() / 2.0);
                    }
                    _ => {}
                }
            }
            shapes.iter().for_each(|c| walk(&c.shape, name, &mut found));
            found.unwrap_or_else(|| panic!("Tab {name} nicht gefunden"))
        };
        let (from, to) = (find(&shapes, "Physics"), find(&shapes, "Calculus I"));
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut app,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        for k in 1..=10 {
            let p = from + (to - vec2(30.0, 0.0) - from) * (k as f32 / 10.0);
            run(&mut app, vec![egui::Event::PointerMoved(p)]);
        }
        assert!(app.tab_drag.is_some(), "Tab hängt am Zeiger");
        run(&mut app, vec![button(to - vec2(30.0, 0.0), false)]);
        run(&mut app, Vec::new());
        assert!(app.tab_drag.is_none());
        assert_eq!(
            app.cfg.settings.tab_order.first().map(String::as_str),
            Some("ph")
        );
        let shapes = run(&mut app, Vec::new());
        assert!(
            find(&shapes, "Physics").x < find(&shapes, "Calculus I").x,
            "Physik steht jetzt vorne"
        );
    }

    pub(super) fn collect_texts(shapes: &[egui::Shape], out: &mut Vec<String>) {
        for shape in shapes {
            match shape {
                egui::Shape::Vec(list) => collect_texts(list, out),
                egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
                _ => {}
            }
        }
    }

    pub(super) fn collect_labels(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| collect_labels(s, clip, out)),
            egui::Shape::Text(text) => {
                let place = Rect::from_min_size(text.pos, text.galley.size());
                if clip.contains(place.center()) {
                    out.push((text.galley.text().to_owned(), place));
                }
            }
            _ => {}
        }
    }

    /// German markers: umlauts and frequent German words.
    pub(super) fn regex_lite_german() -> impl Fn(&str) -> bool {
        const WORDS: [&str; 40] = [
            "der",
            "die",
            "das",
            "und",
            "oder",
            "nicht",
            "kein",
            "keine",
            "ein",
            "eine",
            "mit",
            "für",
            "auf",
            "aus",
            "ist",
            "wird",
            "zu",
            "von",
            "bei",
            "nach",
            "über",
            "noch",
            "alle",
            "neu",
            "Seite",
            "Seiten",
            "Heft",
            "Hefte",
            "Stift",
            "Datei",
            "Bild",
            "Ordner",
            "Einfügen",
            "Zeichnen",
            "Lernen",
            "Farbe",
            "Papier",
            "Vorlage",
            "Tabelle",
            "Ansicht",
        ];
        |text: &str| {
            text.chars().any(|c| "äöüÄÖÜß".contains(c))
                || text.contains("z. B.")
                || text.split(|c: char| !c.is_alphanumeric()).any(|w| {
                    WORDS
                        .iter()
                        .any(|g| g.eq_ignore_ascii_case(w) && w.len() > 2)
                })
        }
    }

    /// The two views: OneNote view (tabs and ribbon) and the classic view (floating bars like GoodNotes).
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_views() {
        let root = study_folder("views");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("views", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.caption =
            Some("Ribbon view · notebooks as tabs, ribbon with Draw, Insert, Page, Study".into());
        rec.hold(2.2);
        let onenote = rec.last_name();
        rec.app.cfg.settings.one_note_layout = false;
        rec.caption =
            Some("Classic view · floating bars like GoodNotes, more room for the page".into());
        rec.settle(4);
        rec.hold(2.4);
        rec.crossfade(&onenote, 8);
        let classic = rec.last_name();
        rec.app.cfg.settings.one_note_layout = true;
        rec.caption =
            Some("Ribbon view · notebooks as tabs, ribbon with Draw, Insert, Page, Study".into());
        rec.settle(4);
        rec.hold(0.8);
        rec.crossfade(&classic, 8);
        rec.finish();
    }

    /// Excel table on the endless canvas: a cell is changed, the charts follow.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_tables() {
        let root = study_folder("tables");
        study_notebooks(&root, true);
        let (path, xlsx_path, bytes) = lab_notebook(&root);
        let mut rec = Rec::new("tables", app_for(&root, true));
        rec.app.open_wait(&path);
        rec.settle(6);
        let table = lab_table(&mut rec, xlsx_path, bytes);
        rec.caption =
            Some("Excel and CSV tables right on the page · charts follow every cell".into());
        rec.settle(8);
        rec.hold(1.6);
        type_lab_value(&mut rec, &table);
        rec.hold(2.4);
        rec.finish();
    }

    /// Notebook "Physics lab" (endless, slate) and the workbook "Lab data.xlsx" with eight measurements of a free
    /// fall; the distance of the last one is missing (it is typed in while recording).
    fn lab_notebook(root: &std::path::Path) -> (PathBuf, PathBuf, Vec<u8>) {
        use kritzel_core::linked_table::xlsx;
        let mut book = xlsx::Xlsx::parse(&xlsx::blank(3, 9), None).unwrap();
        for (c, name) in ["Time (s)", "Distance (m)", "Speed (m/s)"]
            .iter()
            .enumerate()
        {
            book.set_cell(0, c, name);
        }
        for i in 0..8 {
            let t = i as f64 * 0.1;
            book.set_cell(i + 1, 0, &format!("{t:.1}"));
            if i < 7 {
                book.set_cell(i + 1, 1, &format!("{:.3}", 4.905 * t * t));
            }
            book.set_cell(i + 1, 2, &format!("{:.2}", 9.81 * t));
        }
        let xlsx_path = root.join("Lab data.xlsx");
        let bytes = book.write().unwrap();
        std::fs::write(&xlsx_path, &bytes).unwrap();
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "labor", "title": "Physics lab", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut file = kritzel_core::KritzelFile::new(meta);
        file.pages.entry("ep".into()).or_default().elements = vec![text(
            "titel",
            "Free fall · measured on 14 Nov",
            40.0,
            24.0,
            24.0,
            -1,
        )];
        file.set_endless(
            "ep",
            kritzel_core::endless::Config {
                bg: "GRID".into(),
                paper: Some(0x2B2F36),
                ..Default::default()
            },
        )
        .unwrap();
        (save_notebook(&file, root, "labor"), xlsx_path, bytes)
    }

    /// Imports the workbook into the open lab notebook, puts a line chart next to it; returns the table id.
    fn lab_table(rec: &mut Rec, xlsx_path: PathBuf, bytes: Vec<u8>) -> String {
        use kritzel_core::chart::ChartKind;
        rec.ed()
            .import_table(crate::host::PickedFile {
                name: "Lab data.xlsx".into(),
                bytes,
                path: Some(xlsx_path),
            })
            .unwrap();
        let table = rec.ed().sel[0].clone();
        let place = |ed: &mut Editor, id: &str, x: f64, y: f64| {
            if let Some(Element::Image(image)) =
                ed.elements_mut().iter_mut().find(|e| e.id() == Some(id))
            {
                (image.x, image.y) = (x, y);
            }
        };
        place(rec.ed(), &table, 40.0, 80.0);
        rec.ed()
            .insert_chart(&table, None, ChartKind::Line)
            .unwrap();
        let line = rec.ed().sel[0].clone();
        place(rec.ed(), &line, 420.0, 80.0);
        rec.ed().sel.clear();
        rec.ed().invalidate_shapes();
        rec.ed().zoom = 1.0;
        rec.ed().offset = vec2(30.0, 30.0);
        table
    }

    /// Types the missing distance into the last row: the table writes back into the .xlsx, the chart redraws.
    fn type_lab_value(rec: &mut Rec, table: &str) {
        rec.ed().begin_inline_table(table, Some((8, 1))).unwrap();
        rec.settle(2);
        rec.hold(0.8);
        for typed in ["2", "2.", "2.4", "2.40"] {
            rec.ed().type_into_cell(typed);
            rec.run(Vec::new(), Vec::new(), true);
            rec.run(Vec::new(), Vec::new(), true);
        }
        rec.ed().finish_inline_table();
        rec.settle(6);
    }

    /// Math mode while writing: crooked fraction bar, equals sign, root and double underline get tidy.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_math() {
        let root = study_folder("math");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("math", app_with(&root, true, |s| s.math_mode = true));
        rec.app.open_wait(&study.physik);
        rec.ed().show_pages = false;
        rec.settle(10);
        rec.ed().go(2);
        rec.settle(4);
        write_math_demo(&mut rec, true, 7, |_| {});
        rec.hold(1.2);
        rec.caption = Some(
            "Math mode · fraction bars, equals signs, roots and double underlines get tidied up"
                .into(),
        );
        rec.hold(2.4);
        rec.finish();
    }

    /// Writes the math demo (`math_demo`) with the pen below the energy formula of the open page, zoomed in so the
    /// formula fills the middle of the window; `captions`: one caption per step. `ready` runs once the view is in
    /// place, before the first stroke (e.g. a crossfade into this view).
    fn write_math_demo(
        rec: &mut Rec,
        captions: bool,
        per_frame: usize,
        ready: impl FnOnce(&mut Rec),
    ) {
        let (before, _) = crate::editor::math_demo();
        // Strokes with their group (id without the running number).
        let strokes: Vec<(String, Vec<(f32, f32)>)> = before
            .iter()
            .filter_map(|e| match e {
                Element::Stroke(s) => Some((
                    s.id.split('-').next().unwrap_or_default().to_string(),
                    s.p.chunks(3).map(|q| (q[0] as f32, q[1] as f32)).collect(),
                )),
                _ => None,
            })
            .collect();
        let all = strokes.iter().flat_map(|(_, p)| p);
        let x0 = all.clone().map(|p| p.0).fold(f32::MAX, f32::min);
        let y0 = all.clone().map(|p| p.1).fold(f32::MAX, f32::min);
        let x1 = all.clone().map(|p| p.0).fold(f32::MIN, f32::max);
        let y1 = all.map(|p| p.1).fold(f32::MIN, f32::max);
        let (dx, dy) = (150.0 - x0, 250.0 - y0);
        rec.ed().zoom *= 1.7;
        rec.settle(2);
        let middle = rec.screen(150.0 + (x1 - x0) / 2.0, 250.0 + (y1 - y0) / 2.0);
        let target = rec.ed().canvas_rect.expect("Zeichenfläche").center() - vec2(0.0, 40.0);
        rec.ed().offset += target - middle;
        rec.settle(3);
        ready(rec);
        let caption = |group: &str| match group {
            "zaehler" => "Math mode · write a fraction as usual …",
            "bruch" => "… draw the bar crooked …",
            "nenner" => "… it turns straight once the denominator is there",
            "zaehler2" => "The numerator grows? The bar grows with it",
            "gleich1" | "gleich2" => "Two quick strokes become a clean equals sign",
            "radikand" | "wurzel" => "A root sign wraps around what is under it",
            _ => "A double underline marks the result",
        };
        if captions {
            rec.caption = Some(caption("zaehler").into());
            rec.hold(0.8);
        }
        let mut shown = "zaehler";
        for (group, points) in &strokes {
            let text = caption(group);
            if captions && text != shown {
                // Let the previous step sink in before the next caption.
                rec.hold(0.9);
                rec.caption = Some(text.into());
                shown = text;
            }
            let points: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x + dx, y + dy)).collect();
            rec.stroke(&points, per_frame, 0.6);
            rec.settle(1);
        }
        rec.settle(2);
    }

    /// Study mode: tape covers the solutions, revealing shows them.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_study() {
        let root = study_folder("study");
        let study = study_notebooks(&root, true);
        let mut file = kritzel_core::storage::read_archive(&study.analysis).unwrap();
        let page = file.meta.pages[0].id.clone();
        for (id, y) in [("band1", 196.0), ("band2", 226.0)] {
            file.put_cover(
                &page,
                serde_json::from_value(serde_json::json!({
                    "id": id, "x": 88, "y": y, "w": 300, "h": 28, "c": -16744448
                }))
                .unwrap(),
            )
            .unwrap();
        }
        crate::host::save_notebook(&file, &study.analysis).unwrap();
        let mut rec = Rec::new("study", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.app.ribbon = crate::editor::Ribbon::Study;
        rec.settle(10);
        // In 16:9 the caption would sit on the tape: show the page a little higher.
        rec.ed().offset.y -= 70.0;
        rec.ed().set_study_mode(true);
        rec.caption = Some("Study mode · tape hides the solutions …".into());
        rec.settle(2);
        rec.hold(2.0);
        rec.ed().study_action(study::Action::RevealPage(true));
        rec.caption = Some("… tap to reveal them, page by page or all at once".into());
        rec.settle(2);
        rec.hold(2.4);
        rec.finish();
    }

    /// OneNote import dialog and the sign-in window with Nextcloud chosen (pictures).
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_import_and_sync() {
        let root = study_folder("import");
        study_notebooks(&root, true);
        // The import dialog is taller than the usual window.
        let mut rec = Rec::sized("notebook-import", app_for(&root, true), 1280.0, 720.0);
        rec.settle(10);
        rec.app.open_onenote_import();
        rec.settle(4);
        rec.hold(1.0);
        rec.finish();
        // Sign-in window with Nextcloud chosen; `show_nextcloud_choice` never reads a stored account.
        let root = study_folder("cloud");
        study_notebooks(&root, true);
        let mut rec = Rec::new("cloud", app_for(&root, true));
        rec.settle(8);
        rec.app.onedrive.show_nextcloud_choice();
        rec.settle(4);
        rec.hold(1.0);
        rec.finish();
    }

    /// Clicking through the ribbon: Draw, Insert, Page, Study.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_ribbon() {
        use crate::editor::Ribbon;
        let root = study_folder("ribbon");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("ribbon", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(10);
        let mut previous: Option<String> = None;
        for (ribbon, caption) in [
            (
                Ribbon::Draw,
                "Draw · pens, highlighter, eraser, lasso, shapes, ruler, math mode",
            ),
            (
                Ribbon::Insert,
                "Insert · PDFs, images, Excel and CSV, charts, screen clips, OneNote",
            ),
            (
                Ribbon::Page,
                "Page · paper and templates, endless canvas, output frames",
            ),
            (
                Ribbon::Study,
                "Study · tape over the answers, reveal them one by one",
            ),
        ] {
            rec.app.ribbon = ribbon;
            rec.caption = Some(caption.into());
            rec.settle(3);
            rec.hold(2.2);
            if let Some(from) = &previous {
                rec.crossfade(from, 6);
            }
            previous = Some(rec.last_name());
        }
        rec.finish();
    }

    /// PDF opened alongside, clip tool: drag a frame over the PDF, paste the clip into the notes, solve it.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_split_clip() {
        use super::quick_clip::ClipMode;
        let root = study_folder("split");
        study_notebooks(&root, true);
        let pdf_path = root.join("Problem Set 5.pdf");
        let pdf = exercise_pdf();
        std::fs::write(&pdf_path, &pdf).unwrap();
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "notizen", "title": "Calculus notes",
            "pages": [{"id": "n1", "w": 595, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut file = kritzel_core::KritzelFile::new(meta);
        file.pages.entry("n1".into()).or_default().elements = vec![text(
            "kopf",
            "Week 5 · curve sketching",
            48.0,
            40.0,
            22.0,
            -14540254,
        )];
        let path = save_notebook(&file, &root, "notizen");
        let mut rec = Rec::new("split-clip", app_for(&root, true));
        rec.app.open_wait(&path);
        rec.ed().show_pages = false;
        let blue = preset(rec.ed(), "FOUNTAIN", BLUE);
        rec.ed().apply_preset(blue.clone());
        rec.settle(10);
        rec.caption = Some("Your notes on the left …".into());
        rec.hold(1.2);
        let alone = rec.last_name();
        rec.ed().open_split_pdf_direct(pdf_path, pdf).unwrap();
        rec.caption = Some("… the problem set PDF right next to them".into());
        rec.settle(12);
        rec.hold(1.6);
        rec.crossfade(&alone, 8);
        // Clip tool: a frame with the pen over problem 2 on the right.
        rec.ed().set_clip_mode(ClipMode::Once);
        rec.caption = Some("Clip tool · drag a frame over the PDF with the pen".into());
        rec.settle(2);
        rec.hold(0.8);
        let (from, to) = (
            rec.screen_right(46.0, 432.0),
            rec.screen_right(470.0, 502.0),
        );
        let points: Vec<Pos2> = (0..=24)
            .map(|i| {
                let t = i as f32 / 24.0;
                // Like a hand: first sideways, then down to the corner.
                let x = from.x + (to.x - from.x) * (t * 1.6).min(1.0);
                let y = from.y + (to.y - from.y) * ((t - 0.35).max(0.0) / 0.65);
                pos2(x, y)
            })
            .collect();
        rec.pen_path(&points, 2, 0.5);
        for _ in 0..600 {
            if rec.ed().clipboard.is_some() {
                break;
            }
            rec.settle(1);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let clip = rec.ed().clipboard.clone().expect("Ausschnitt kopiert");
        rec.settle(2);
        rec.hold(1.2);
        rec.ed()
            .paste_clipboard(&clip, Some((260.0, 130.0)))
            .unwrap();
        rec.caption = Some("… paste it into your notes and solve it there".into());
        rec.settle(4);
        rec.hold(1.2);
        rec.ed().sel.clear();
        rec.ed().invalidate_shapes();
        // Pasting switches to the lasso (the clip stays selected); back to the pen for writing.
        rec.ed().apply_preset(blue);
        rec.settle(2);
        let lines = [("f'(x) = 3x² - 3 = 0", 230.0), ("→ x = 1 or x = -1", 270.0)];
        for (line, base) in lines {
            for stroke in crate::editor::handwriting::script(line, 70.0, base, 20.0) {
                rec.stroke(&stroke, 6, 0.6);
            }
        }
        rec.settle(2);
        rec.hold(2.6);
        rec.finish();
    }

    /// Library with the "Neu" menu open: new notebooks, endless canvas, PDF, OneNote import (picture).
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_new_menu() {
        let root = study_folder("neu");
        study_notebooks(&root, true);
        let mut rec = Rec::new("library-new", app_for(&root, true));
        rec.settle(20);
        // "Neu" button at the bottom right of the library.
        rec.click(pos2(W - 72.0, H - 54.0), false);
        rec.settle(4);
        rec.hold(1.0);
        rec.finish();
    }

    /// A notebook with one empty page of this paper, saved in the study folder.
    fn blank_notebook(root: &std::path::Path, id: &str, title: &str, tpl: &str) -> PathBuf {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": title, "pages": [{"id": "p0", "w": 595, "h": 842, "tpl": tpl}]
        }))
        .unwrap();
        save_notebook(&kritzel_core::KritzelFile::new(meta), root, id)
    }

    /// A hand-drawn ring around (cx, cy) in page points, closing a little past its start.
    fn ring(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<(f32, f32)> {
        (0..=44)
            .map(|i| {
                let a = i as f32 / 42.0 * std::f32::consts::TAU - 1.9;
                // A hand is never quite round.
                let wobble = 1.0 + 0.025 * (a * 3.0).sin();
                (cx + rx * wobble * a.cos(), cy + ry * wobble * a.sin())
            })
            .collect()
    }

    /// Points along a polyline, `per_side` per side.
    pub(super) fn along(corners: &[(f32, f32)], per_side: usize) -> Vec<(f32, f32)> {
        let mut out = Vec::new();
        for pair in corners.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            for i in 0..per_side {
                let t = i as f32 / per_side as f32;
                out.push((ax + (bx - ax) * t, ay + (by - ay) * t));
            }
        }
        out.extend(corners.last());
        out
    }

    /// A pen tap at a page point.
    fn tap(rec: &mut Rec, x: f32, y: f32) {
        let at = rec.screen(x, y);
        rec.pen_path(&[at, at], 2, 0.5);
    }

    /// Paint bucket: draw closed shapes by hand, then tap inside them to fill exactly the area the ink encloses.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_bucket() {
        let root = study_folder("bucket");
        study_notebooks(&root, true);
        let path = blank_notebook(&root, "sets", "Set theory", "DOTS");
        let mut rec = Rec::new("bucket", app_for(&root, true));
        rec.app.open_wait(&path);
        rec.ed().show_pages = false;
        rec.settle(10);
        let zoom = rec.ed().zoom;
        rec.ed().zoom = zoom * 0.82;
        rec.settle(2);
        let ink_color = 0xff1a1a1a;
        let pen = preset(rec.ed(), "FOUNTAIN", ink_color);
        rec.ed().apply_preset(pen);
        rec.caption = Some("Draw closed shapes by hand …".into());
        rec.hold(0.6);
        // Two overlapping sets and a house.
        rec.stroke(&ring(170.0, 170.0, 92.0, 80.0), 4, 0.6);
        rec.stroke(&ring(290.0, 170.0, 92.0, 80.0), 4, 0.6);
        let house = [
            (420.0, 250.0),
            (420.0, 160.0),
            (470.0, 104.0),
            (520.0, 160.0),
            (520.0, 250.0),
            (420.0, 250.0),
            (420.0, 232.0),
        ];
        rec.stroke(&along(&house, 6), 4, 0.6);
        for stroke in script("A", 120.0, 280.0, 18.0)
            .into_iter()
            .chain(script("B", 330.0, 280.0, 18.0))
        {
            rec.stroke(&stroke, 6, 0.6);
        }
        rec.hold(0.8);
        // The bucket: every tap fills only the area around it, below the ink.
        rec.ed().select_tool(Tool::Bucket);
        rec.caption = Some("… and the paint bucket fills exactly the area you tap".into());
        for (x, y, color) in [
            (120.0, 170.0, 0xff4c95ffu32),
            (340.0, 170.0, 0xffff6b6b),
            (230.0, 170.0, 0xffb388ff),
            (470.0, 205.0, 0xffffd54f),
        ] {
            rec.ed().pen_color = color;
            rec.settle(1);
            rec.hold(0.5);
            tap(&mut rec, x, y);
            rec.hold(0.6);
        }
        let fills = rec
            .ed()
            .elements()
            .iter()
            .filter(|e| matches!(e, Element::Shape(s) if kritzel_core::region_fill::is_region(s)))
            .count();
        if fills < 3 {
            eprintln!("bucket scene: only {fills} areas were filled");
        }
        rec.hold(2.0);
        rec.finish();
    }

    /// Coordinate system: inserted at once, signals drawn into it by hand become clean, editable signals.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_signals() {
        use crate::editor::Ribbon;
        let root = study_folder("signals");
        study_notebooks(&root, true);
        let path = blank_notebook(&root, "signals", "Signals and Systems", "GRID");
        let mut rec = Rec::new("signals", app_for(&root, true));
        rec.app.open_wait(&path);
        rec.ed().show_pages = false;
        rec.app.ribbon = Ribbon::Insert;
        rec.settle(10);
        let zoom = rec.ed().zoom;
        rec.ed().zoom = zoom * 0.95;
        rec.settle(2);
        rec.caption = Some("Insert › Coordinate system: axes at once, no dialog".into());
        rec.hold(1.0);
        rec.ed().insert_coordinate_system(Some((70.0, 80.0)));
        let chart = rec.ed().sel[0].clone();
        rec.ed().sel.clear();
        rec.ed().invalidate_shapes();
        rec.settle(2);
        rec.hold(1.0);
        let axes = rec
            .ed()
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Diagram(d) if d.id == chart => kritzel_core::signal::Axes::of(d),
                _ => None,
            })
            .expect("axes");
        let page = |corners: &[[f64; 2]]| -> Vec<(f32, f32)> {
            let points: Vec<(f32, f32)> = corners
                .iter()
                .map(|&c| {
                    let [x, y] = axes.page(c);
                    (x as f32, y as f32)
                })
                .collect();
            along(&points, 8)
        };
        rec.caption = Some("Draw a signal into it by hand …".into());
        let blue = preset(rec.ed(), "FOUNTAIN", BLUE);
        rec.ed().apply_preset(blue);
        let before = rec.ed().elements().len();
        rec.stroke(
            &page(&[[0.5, 0.0], [0.5, 1.5], [2.0, 1.5], [2.0, 0.0]]),
            4,
            0.6,
        );
        rec.settle(2);
        rec.hold(0.8);
        rec.caption = Some("… it becomes a clean signal you can change by dragging".into());
        let red = preset(rec.ed(), "FOUNTAIN", RED);
        rec.ed().apply_preset(red);
        rec.stroke(&page(&[[3.0, 0.0], [4.0, 1.0], [5.0, 0.0]]), 4, 0.6);
        rec.settle(2);
        rec.hold(0.8);
        let signals = rec.ed().elements().len() - before;
        if signals != 2 {
            eprintln!("signals scene: {signals} new elements instead of two signals");
        }
        // Tap the pulse: its handles for height, width and position show.
        tap(
            &mut rec,
            axes.page([1.2, 1.5])[0] as f32,
            axes.page([1.2, 1.5])[1] as f32,
        );
        rec.settle(2);
        rec.hold(2.4);
        rec.finish();
    }

    /// Markdown note: source and rendered side by side, then writing right in the rendered note.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_markdown() {
        let root = study_folder("markdown");
        study_notebooks(&root, true);
        let path = root.join("_data").join("Exam prep.md");
        std::fs::write(
            &path,
            "# Exam prep · Linear Algebra\n\n\
             Exam on **Feb 12**, open book, 90 minutes.\n\n\
             ## To do\n\n\
             - [x] Summary of chapter 4 (eigenvalues)\n\
             - [x] Problem sets 1–6\n\
             - [ ] Old exam 2024, problems 3 and 5\n\
             - [ ] Ask about the *Jordan form* in the tutorial\n\n\
             ## Formulas\n\n\
             | Term | Meaning |\n\
             |---|---|\n\
             | det(A) ≠ 0 | A is invertible |\n\
             | Av = λv | v is an eigenvector |\n\
             | rank + nullity = n | dimension theorem |\n\n\
             > Tip: redo the problems without looking at the solutions first.\n",
        )
        .unwrap();
        let mut rec = Rec::new(
            "markdown",
            app_with(&root, true, |s| s.markdown_view = "both".into()),
        );
        rec.settle(6);
        rec.app.open_wait(&path);
        rec.settle(10);
        rec.caption = Some("Markdown notes · plain .md files next to your notebooks".into());
        rec.hold(2.4);
        let both = rec.last_name();
        rec.app.cfg.settings.markdown_view = "write".into();
        rec.caption = Some("Write right in the rendered note, without seeing Markdown".into());
        rec.settle(4);
        rec.hold(2.6);
        rec.crossfade(&both, 8);
        rec.finish();
    }

    /// UX review (not for the README): library in both views, its search, settings with search, canvas menu.
    /// Pictures in `target/readme-media/ux-review`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme zur UX-Prüfung"]
    fn ux_review_shots() {
        let root = study_folder("ux");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new(
            "ux-review",
            app_with(&root, false, |s| s.language = "de".into()),
        );
        crate::i18n::set(crate::i18n::Lang::DE);
        rec.settle(20);
        rec.hold(1.0); // 0000 library, ribbon view
        rec.app.lib.show_folder(
            "Elektrotechnik und Informationstechnik, Grundlagen der Signalverarbeitung",
        );
        rec.app.lib.open_search("Analysis");
        rec.settle(4);
        rec.hold(1.0); // 0001 library search with a long title
        rec.app.lib.show_folder("");
        rec.app.lib.open_search("");
        rec.app.cfg.settings.one_note_layout = false;
        rec.settle(10);
        rec.hold(1.0); // 0002 library, classic view
        rec.app.cfg.settings.one_note_layout = true;
        rec.app.open_wait(&study.physik);
        rec.settle(10);
        rec.app.settings_open = true;
        rec.app.settings_section = 0;
        rec.settle(4);
        rec.hold(1.0); // 0003 settings
        let field = pos2(110.0, 135.0);
        rec.click(field, false);
        for letter in ["v", "o", "r", "h", "e", "r"] {
            rec.run(Vec::new(), vec![egui::Event::Text(letter.into())], false);
        }
        rec.settle(2);
        rec.hold(1.0); // 0004 settings search results
        rec.app.settings_open = false;
        rec.settle(4);
        let at = pos2(W * 0.55, H * 0.6);
        let rect = rec.ed().canvas_rect.unwrap();
        let page = rec.ed().view(rect).to_page(at);
        rec.ed().open_canvas_menu(at, page.0 as f64, page.1 as f64);
        rec.settle(3);
        rec.hold(1.0); // 0005 canvas menu
        rec.app.editor = None;
        rec.app.cfg.settings.library_card_size = "small".into();
        rec.settle(10);
        rec.hold(1.0); // 0006 library, small cards
        rec.app.cfg.settings.library_layout = "list".into();
        rec.settle(4);
        rec.hold(1.0); // 0007 library as a list
        rec.app.settings_open = true;
        rec.app.settings_section = 5;
        rec.settle(2);
        rec.click(pos2(234.0, 137.0), false); // clear the search
        rec.settle(4);
        rec.run(
            Vec::new(),
            vec![
                egui::Event::PointerMoved(pos2(W * 0.6, H * 0.6)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -400.0),
                    modifiers: Default::default(),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
            false,
        );
        rec.settle(4);
        rec.hold(1.0); // 0008 storage and backup with the cloud
        rec.finish();
        crate::i18n::set(crate::i18n::Lang::EN);
    }

    /// UX review: the Draw ribbon in a narrow window, with its "Weitere Befehle" menu (`target/readme-media/ux-narrow`).
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme zur UX-Prüfung"]
    fn ux_review_narrow() {
        let root = study_folder("ux-narrow");
        let study = study_notebooks(&root, true);
        let app = app_with(&root, false, |s| {
            s.language = "de".into();
            s.math_mode = true;
            s.snap_enabled = true;
        });
        let mut rec = Rec::sized("ux-narrow", app, 640.0, 560.0);
        crate::i18n::set(crate::i18n::Lang::DE);
        rec.app.open_wait(&study.physik);
        rec.settle(10);
        rec.hold(1.0); // 0000 narrow ribbon
        let more: Pos2 = std::env::var("KRITZEL_MORE_AT")
            .ok()
            .and_then(|v| {
                let (x, y) = v.split_once(',')?;
                Some(pos2(x.parse().ok()?, y.parse().ok()?))
            })
            .unwrap_or(pos2(600.0, 62.0));
        rec.click(more, false);
        rec.settle(3);
        rec.hold(1.0); // 0001 its menu
        rec.finish();
        crate::i18n::set(crate::i18n::Lang::EN);
    }
}
