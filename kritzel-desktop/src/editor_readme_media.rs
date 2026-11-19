//! Pictures and animations for the README (`docs/media/`), recorded without a window: the real app (header bar,
//! ribbon, canvas) runs frame by frame, pen points are injected like from a tablet, every frame is drawn on the GPU
//! into a texture and written as PNG together with its display time (`frames.txt`).
//! `tools/readme/make_media.sh` turns them into GIFs. All content is invented for the pictures (a self-made exercise
//! sheet as PDF, made-up notebooks); nothing personal.
//!
//! `cargo test -p kritzel-desktop --lib readme_media -- --ignored --test-threads=1`, frames under
//! `target/readme-media/<scene>/`.

use super::*;
use crate::pen::{PenInput, Phase, Sample};
use kritzel_core::model::Element;
use std::io::Write as _;
use std::path::PathBuf;

/// Window in points and pixels per point: 1280 × 800 pixels.
const W: f32 = 1024.0;
const H: f32 = 640.0;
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
}

impl Rec {
    pub(super) fn new(scene: &str, app: crate::App) -> Self {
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
        }
    }

    /// One app frame with these pen points and events; `shot`: keep it as a picture.
    pub(super) fn run(&mut self, samples: Vec<Sample>, events: Vec<egui::Event>, shot: bool) {
        self.t += f64::from(TICK) / 100.0;
        let near = !samples.is_empty();
        self.app.pen.inject(samples, near);
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W, H))),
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
        let mut output = self.ctx.run_ui(raw, |ui| {
            eframe::App::ui(app, ui, frame);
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
                    // Above the message line of the app, which also sits at the bottom center.
                    pos2(W / 2.0, H - 88.0),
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
        if !shot {
            return;
        }
        let jobs = self.ctx.tessellate(std::mem::take(&mut output.shapes), PPP);
        let size = [(W * PPP) as u32, (H * PPP) as u32];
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

    /// Draw a stroke given in page points with the pen, `per_frame` points per recorded frame.
    pub(super) fn stroke(&mut self, page: &[(f32, f32)], per_frame: usize, pressure: f32) {
        let points: Vec<Pos2> = page.iter().map(|&(x, y)| self.screen(x, y)).collect();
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
    }
}

/// Folder "Studium" with made-up notebooks; returns the folder.
pub(super) fn study_folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("kritzel-readme-{name}"))
        .join("Studium");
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
        "id": "blatt", "title": "Übungsblatt 5", "pages": [{"id":"p","w":595,"h":842,"tpl":"BLANK"}]
    }))
    .unwrap();
    let mut file = kritzel_core::KritzelFile::new(meta);
    let ink = -14540254;
    let grey = -10066330;
    let lines = [
        ("t0", "Analysis I  -  Übungsblatt 5", 56.0, 54.0, 20.0, ink),
        (
            "t1",
            "Abgabe: Freitag, 10:15 Uhr  ·  Gruppen bis drei Personen",
            56.0,
            84.0,
            10.5,
            grey,
        ),
        (
            "t2",
            "Aufgabe 1  (Ableitungen, 6 Punkte)",
            56.0,
            128.0,
            13.0,
            ink,
        ),
        (
            "t3",
            "Bestimmen Sie die Ableitungen der folgenden Funktionen.",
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
            "Aufgabe 2  (Kurvendiskussion, 4 Punkte)",
            56.0,
            444.0,
            13.0,
            ink,
        ),
        (
            "t8",
            "Untersuchen Sie f(x) = x³ - 3x auf Nullstellen, Extrema und Wendepunkte.",
            56.0,
            468.0,
            11.0,
            ink,
        ),
        (
            "t9",
            "Skizzieren Sie den Graphen im Intervall [-2, 2].",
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

/// Glyphs of a small handwriting for formulas: advance and strokes, x to the right, y upwards (baseline 0, height 1).
fn glyph(c: char) -> (f32, Vec<Vec<(f32, f32)>>) {
    let two = vec![
        (0.02, 0.72),
        (0.12, 0.93),
        (0.3, 1.0),
        (0.46, 0.86),
        (0.42, 0.6),
        (0.0, 0.0),
        (0.52, 0.03),
    ];
    match c {
        'f' => (
            0.42,
            vec![
                vec![
                    (0.46, 0.95),
                    (0.33, 1.02),
                    (0.22, 0.9),
                    (0.19, 0.55),
                    (0.16, 0.05),
                    (0.1, -0.28),
                    (-0.04, -0.3),
                ],
                vec![(0.02, 0.55), (0.4, 0.58)],
            ],
        ),
        '\'' => (0.16, vec![vec![(0.1, 1.02), (0.03, 0.74)]]),
        '(' => (
            0.3,
            vec![vec![
                (0.27, 1.02),
                (0.1, 0.7),
                (0.05, 0.33),
                (0.1, 0.0),
                (0.26, -0.26),
            ]],
        ),
        ')' => (
            0.3,
            vec![vec![
                (0.04, 1.02),
                (0.21, 0.7),
                (0.25, 0.33),
                (0.2, 0.0),
                (0.04, -0.26),
            ]],
        ),
        'x' => (
            0.46,
            vec![
                vec![(0.0, 0.56), (0.36, 0.0)],
                vec![(0.37, 0.57), (0.0, 0.0)],
            ],
        ),
        '=' => (
            0.62,
            vec![
                vec![(0.02, 0.42), (0.48, 0.43)],
                vec![(0.02, 0.18), (0.48, 0.19)],
            ],
        ),
        '+' => (
            0.6,
            vec![
                vec![(0.0, 0.3), (0.46, 0.31)],
                vec![(0.23, 0.56), (0.22, 0.04)],
            ],
        ),
        '2' => (0.6, vec![two]),
        '²' => (
            0.34,
            vec![
                two.iter()
                    .map(|&(x, y)| (x * 0.5, 0.6 + y * 0.48))
                    .collect(),
            ],
        ),
        '·' => (
            0.28,
            vec![vec![(0.1, 0.3), (0.13, 0.32), (0.12, 0.27), (0.1, 0.3)]],
        ),
        's' => (
            0.44,
            vec![vec![
                (0.36, 0.5),
                (0.2, 0.57),
                (0.05, 0.46),
                (0.12, 0.31),
                (0.3, 0.23),
                (0.36, 0.08),
                (0.18, 0.0),
                (0.0, 0.06),
            ]],
        ),
        'i' => (
            0.22,
            vec![
                vec![(0.09, 0.52), (0.07, 0.0)],
                vec![(0.1, 0.76), (0.11, 0.78)],
            ],
        ),
        'n' => (
            0.48,
            vec![vec![
                (0.0, 0.0),
                (0.02, 0.52),
                (0.06, 0.36),
                (0.2, 0.56),
                (0.36, 0.46),
                (0.37, 0.0),
            ]],
        ),
        'c' => (
            0.44,
            vec![vec![
                (0.37, 0.46),
                (0.21, 0.56),
                (0.05, 0.41),
                (0.03, 0.15),
                (0.16, 0.0),
                (0.37, 0.08),
            ]],
        ),
        'o' => (
            0.48,
            vec![vec![
                (0.21, 0.56),
                (0.05, 0.41),
                (0.05, 0.12),
                (0.21, 0.0),
                (0.37, 0.12),
                (0.38, 0.42),
                (0.23, 0.56),
                (0.15, 0.52),
            ]],
        ),
        '✓' => (0.7, vec![vec![(0.0, 0.45), (0.2, 0.15), (0.65, 1.0)]]),
        'a' => (
            0.5,
            vec![vec![
                (0.36, 0.45),
                (0.2, 0.56),
                (0.05, 0.4),
                (0.05, 0.12),
                (0.18, 0.0),
                (0.33, 0.12),
                (0.37, 0.55),
                (0.38, 0.1),
                (0.46, 0.0),
            ]],
        ),
        't' => (
            0.38,
            vec![
                vec![(0.15, 0.92), (0.12, 0.1), (0.2, 0.0), (0.3, 0.05)],
                vec![(0.0, 0.55), (0.3, 0.57)],
            ],
        ),
        'v' => (0.46, vec![vec![(0.0, 0.56), (0.17, 0.0), (0.37, 0.57)]]),
        'm' => (
            0.6,
            vec![vec![
                (0.0, 0.0),
                (0.02, 0.52),
                (0.05, 0.36),
                (0.15, 0.55),
                (0.25, 0.45),
                (0.26, 0.05),
                (0.27, 0.4),
                (0.37, 0.55),
                (0.48, 0.45),
                (0.5, 0.0),
            ]],
        ),
        'e' => (
            0.46,
            vec![vec![
                (0.05, 0.28),
                (0.35, 0.3),
                (0.33, 0.47),
                (0.2, 0.56),
                (0.05, 0.42),
                (0.04, 0.15),
                (0.17, 0.0),
                (0.36, 0.07),
            ]],
        ),
        'r' => (
            0.38,
            vec![
                vec![(0.02, 0.53), (0.0, 0.0)],
                vec![(0.02, 0.3), (0.1, 0.5), (0.25, 0.56), (0.33, 0.5)],
            ],
        ),
        'd' => (
            0.48,
            vec![
                vec![
                    (0.33, 0.45),
                    (0.18, 0.56),
                    (0.04, 0.4),
                    (0.05, 0.12),
                    (0.18, 0.0),
                    (0.33, 0.15),
                ],
                vec![(0.38, 1.02), (0.35, 0.0)],
            ],
        ),
        'h' => (
            0.46,
            vec![
                vec![(0.03, 1.02), (0.0, 0.0)],
                vec![
                    (0.02, 0.3),
                    (0.12, 0.5),
                    (0.26, 0.55),
                    (0.35, 0.4),
                    (0.36, 0.0),
                ],
            ],
        ),
        'l' => (0.26, vec![vec![(0.1, 1.02), (0.07, 0.1), (0.15, 0.0)]]),
        'u' => (
            0.46,
            vec![vec![
                (0.0, 0.55),
                (0.02, 0.12),
                (0.15, 0.0),
                (0.32, 0.1),
                (0.35, 0.56),
                (0.36, 0.0),
            ]],
        ),
        'p' => (
            0.46,
            vec![
                vec![(0.02, 0.56), (0.0, -0.32)],
                vec![
                    (0.03, 0.45),
                    (0.2, 0.56),
                    (0.36, 0.4),
                    (0.33, 0.1),
                    (0.17, 0.0),
                    (0.03, 0.1),
                ],
            ],
        ),
        'F' => (
            0.52,
            vec![
                vec![(0.05, 1.0), (0.02, 0.0)],
                vec![(0.05, 1.0), (0.45, 1.02)],
                vec![(0.04, 0.52), (0.33, 0.53)],
            ],
        ),
        '0' => (
            0.52,
            vec![vec![
                (0.22, 1.0),
                (0.05, 0.75),
                (0.03, 0.25),
                (0.2, 0.0),
                (0.37, 0.25),
                (0.38, 0.75),
                (0.22, 1.0),
            ]],
        ),
        '1' => (0.4, vec![vec![(0.05, 0.8), (0.22, 1.0), (0.2, 0.0)]]),
        '3' => (
            0.52,
            vec![vec![
                (0.03, 0.9),
                (0.2, 1.0),
                (0.38, 0.88),
                (0.36, 0.65),
                (0.18, 0.55),
                (0.38, 0.42),
                (0.4, 0.15),
                (0.22, 0.0),
                (0.02, 0.08),
            ]],
        ),
        '-' => (0.46, vec![vec![(0.03, 0.3), (0.35, 0.31)]]),
        '/' => (0.42, vec![vec![(0.32, 0.98), (0.02, -0.12)]]),
        '→' => (
            0.8,
            vec![
                vec![(0.0, 0.3), (0.62, 0.31)],
                vec![(0.46, 0.44), (0.62, 0.31), (0.46, 0.18)],
            ],
        ),
        _ => (0.36, Vec::new()),
    }
}

/// Catmull-Rom through the points of a stroke, so that the corners of the glyphs become round like handwriting.
fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if points.len() < 3 {
        let (a, b) = (points[0], *points.last().unwrap());
        return (0..=8)
            .map(|i| {
                let t = i as f32 / 8.0;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            })
            .collect();
    }
    let mut out = Vec::new();
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let (p1, p2) = (points[i], points[i + 1]);
        let p3 = points[(i + 2).min(points.len() - 1)];
        for k in 0..6 {
            let t = k as f32 / 6.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(*points.last().unwrap());
    out
}

/// A line of handwritten formula in page points: one stroke per pen down, slightly slanted and uneven.
pub(super) fn script(text: &str, x0: f32, base: f32, size: f32) -> Vec<Vec<(f32, f32)>> {
    let mut x = x0;
    let mut out = Vec::new();
    for (n, c) in text.chars().enumerate() {
        let (advance, strokes) = glyph(c);
        let jitter = (
            (n as f32 * 1.7).sin() * 0.03,
            (n as f32 * 2.3).cos() * 0.025,
        );
        for stroke in strokes {
            let page: Vec<(f32, f32)> = stroke
                .iter()
                .map(|&(gx, gy)| {
                    let (gx, gy) = (gx + jitter.0, gy + jitter.1);
                    (x + (gx + gy * 0.16) * size, base - gy * size)
                })
                .collect();
            out.push(smooth(&page));
        }
        x += advance * size;
    }
    out
}

/// Finished handwriting as ink elements (for notebooks that already contain notes).
pub(super) fn ink(id: &str, text: &str, x: f32, base: f32, size: f32, color: u32) -> Vec<Element> {
    script(text, x, base, size)
        .into_iter()
        .enumerate()
        .map(|(i, stroke)| {
            let p: Vec<f64> = stroke
                .iter()
                .flat_map(|&(x, y)| [x as f64, y as f64, 0.55])
                .collect();
            serde_json::from_value(serde_json::json!({
                "t":"s","id":format!("{id}-{i}"),"pen":"FOUNTAIN","c":color as i32,"w":1.2,"p":p
            }))
            .unwrap()
        })
        .collect()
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

/// Notebooks of the study folder: the exercise sheet "Analysis I" (`notes`: with the solution already written),
/// "Physik" with three squared pages, "Ideen" as an endless canvas (mind map on slate paper), "Lineare Algebra".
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
    let mut physik = lined("ph", "Physik", "GRID", 3);
    let pages = [
        vec![
            text("h0", "Kinematik", 56.0, 48.0, 26.0, -14540254),
            text(
                "h1",
                "gleichmässig beschleunigt",
                56.0,
                92.0,
                14.0,
                -10066330,
            ),
        ],
        vec![text("h2", "Kraft und Impuls", 56.0, 48.0, 26.0, -14540254)],
        vec![text("h3", "Energie", 56.0, 48.0, 26.0, -14540254)],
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
        "id": "ideen", "title": "Ideen", "pages": [kritzel_core::endless::new_page("ep".into())]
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
            "t":"x","id":"titel","text":"Lernplan Semester 3","x":470,"y":362,"size":26,"c":ink_light as i32,
            "f":"hand","w":260,"al":"c"
        }))
        .unwrap(),
        sticky("n1", "Analysis I", 120.0, 120.0, 0xfffff3a3),
        sticky("n2", "Physik", 960.0, 120.0, 0xffc8f2d4),
        sticky("n3", "Lineare Algebra", 120.0, 640.0, 0xffcfe3ff),
        sticky("n4", "Prüfungen", 960.0, 640.0, 0xffffd1e3),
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
    // Lineare Algebra: lined, a few notes.
    let mut la = lined("la", "Lineare Algebra", "LINED", 2);
    la.pages.entry("p0".into()).or_default().elements =
        ink("l1", "x² + 1 = 0", 70.0, 140.0, 20.0, BLUE);
    save_notebook(&la, root, "la");
    let mut analysis = kritzel_core::assets::pdf_notebook(
        "analysis".into(),
        "Analysis I".into(),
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
        let mut rec = Rec::new("hero", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.hold(1.2);
        // Highlight the task, then the solution of a) in blue handwriting, checked in red.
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
            rec.stroke(&stroke, 8, 0.6);
        }
        for stroke in script("= x · (2 sin(x) + x cos(x))", 140.0, 244.0, 15.0) {
            rec.stroke(&stroke, 8, 0.6);
        }
        let red = preset(rec.ed(), "FOUNTAIN", 0xffd32f2f);
        rec.ed().apply_preset(red);
        for stroke in script("✓", 330.0, 246.0, 18.0) {
            rec.stroke(&stroke, 5, 0.7);
        }
        rec.hold(2.5);
        rec.finish();
    }

    /// The three kinds of notebooks one after the other: pages, endless canvas, PDF.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_modes() {
        let root = study_folder("modes");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new(
            "modes",
            app_with(&root, true, |s| s.page_view = "scroll".into()),
        );
        rec.app.open_wait(&study.physik);
        rec.ed().show_pages = true;
        rec.settle(12);
        rec.caption = Some("Seiten · liniert, kariert, gepunktet · scrollen oder blättern".into());
        rec.hold(1.2);
        for _ in 0..36 {
            rec.ed().offset.y -= 16.0;
            rec.run(Vec::new(), Vec::new(), true);
        }
        rec.hold(0.6);
        rec.app.open_wait(&study.ideen);
        rec.settle(10);
        rec.caption = Some("Endlosfläche · unbegrenzt Platz in alle Richtungen".into());
        rec.hold(1.0);
        for i in 0..40 {
            let d = if i < 20 {
                vec2(-9.0, -5.0)
            } else {
                vec2(9.0, 3.0)
            };
            rec.ed().offset += d;
            rec.run(Vec::new(), Vec::new(), true);
        }
        rec.hold(0.6);
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.caption = Some("PDF · direkt darauf schreiben, Notizen bleiben in der PDF".into());
        rec.hold(2.6);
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
        rec.caption = Some("Exportieren zeigt zuerst die Druckseiten".into());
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
                "A4 quer · Umbrüche zwischen den Zeilen",
            ),
            (
                Layout {
                    paper: Paper::A4,
                    landscape: false,
                    fit: Fit::Actual,
                },
                "Originalgrösse · mehrere Seiten nebeneinander, leere fallen weg",
            ),
            (
                Layout {
                    paper: Paper::A3,
                    landscape: true,
                    fit: Fit::OnePage,
                },
                "Alles auf eine Seite (A3 quer)",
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
            Some("Maus auf PDF-Text: markieren statt malen, der Stift schreibt weiter".into());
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
        rec.caption = Some("Vollansicht · nur das Blatt, die Stifte schweben oben".into());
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

    /// Dark and light: the same page fades from one to the other and back.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme für das README"]
    fn readme_media_theme() {
        let root = study_folder("theme");
        let study = study_notebooks(&root, true);
        let mut rec = Rec::new("theme", app_for(&root, true));
        rec.app.open_wait(&study.analysis);
        rec.ed().show_pages = false;
        rec.settle(12);
        rec.caption = Some("Dunkel oder hell · in den Einstellungen umschaltbar".into());
        rec.hold(1.6);
        let dark = rec.last_name();
        rec.app.cfg.settings.dark_mode = 1;
        rec.settle(3);
        rec.hold(2.0);
        rec.crossfade(&dark, 8);
        let light = rec.last_name();
        rec.app.cfg.settings.dark_mode = 2;
        rec.settle(3);
        rec.hold(1.0);
        rec.crossfade(&light, 8);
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
        rec.caption = Some("Einstellungen zeigen, was sie bewirken".into());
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
}
