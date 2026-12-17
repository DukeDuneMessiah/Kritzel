//! Windowless writing test bench: CPU time per frame of the whole editor while writing in a large notebook.
//!
//! `cargo test -p kritzel-desktop --release --lib write_bench -- --ignored --nocapture --test-threads=1`
//!
//! The notebook is created in the test (pages with handwriting, optionally a PDF background), so the same state runs on
//! older commits and before/after stays comparable. `KRITZEL_BENCH_BOOK` takes a real notebook instead.
//! Only the UI thread's CPU is measured (editor plus tessellation), not the GPU. The test occupies `GPU`.
use super::*;
use crate::editor::Editor;
use crate::pen::{PenFrame, PenInput, Phase, Sample, Source};
use eframe::{egui_wgpu, wgpu};
use std::time::Instant;

const PPP: f32 = 1.25;
const SCREEN: [f32; 2] = [1920.0 / PPP, 1200.0 / PPP];
/// Interval between two pen reports (133 Hz like the Wacom digitizer).
const REPORT_S: f64 = 0.0075;

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Notebook with `pages` pages of `strokes` handwriting strokes each; with `pdf` every page has a PDF background.
/// Paper template via `KRITZEL_BENCH_TPL` (default `LINED`, e.g. `DOTS`, `DOTTED`, `GRAPH_MM`).
fn book(pages: usize, strokes: usize, pdf: bool) -> kritzel_core::KritzelFile {
    let tpl = std::env::var("KRITZEL_BENCH_TPL").unwrap_or_else(|_| "LINED".into());
    let pages_json: Vec<_> = (0..pages)
        .map(|i| {
            let mut page = serde_json::json!({
                "id": format!("p{i}"), "w": 595, "h": 842, "tpl": tpl
            });
            if pdf {
                page["src"] = "bench".into();
                page["idx"] = (i % 2).into();
            }
            page
        })
        .collect();
    let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "bench", "title": "Messheft", "pages": pages_json
    }))
    .unwrap();
    let mut file = kritzel_core::KritzelFile::new(meta);
    for i in 0..pages {
        let elements = (0..strokes)
            .map(|k| {
                // Lines of "words": small loops like cursive, 24 points per stroke.
                let (col, row) = ((k % 14) as f64, ((k / 14) % 26) as f64);
                let (x0, y0) = (40.0 + col * 38.0, 60.0 + row * 29.0);
                let mut p = Vec::with_capacity(72);
                for j in 0..24 {
                    let t = j as f64 / 23.0;
                    p.push(x0 + t * 30.0 + 4.0 * (t * 12.0).cos());
                    p.push(y0 + 7.0 * (t * 12.0 + k as f64).sin());
                    p.push(0.4 + 0.3 * (t * 3.0).sin().abs());
                }
                kritzel_core::model::Element::Stroke(kritzel_core::model::Stroke {
                    id: format!("s{i}-{k}"),
                    pen: "BALLPOINT".into(),
                    c: -16777216,
                    w: 2.0,
                    p,
                    d: None,
                    extra: Default::default(),
                })
            })
            .collect();
        file.pages.get_mut(&format!("p{i}")).unwrap().elements = elements;
    }
    if pdf {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../kritzel-core/tests/fixtures/media.pdf");
        file.set_entry("sources/bench.pdf", std::fs::read(fixture).unwrap());
    }
    file
}

fn gpu() -> Option<&'static egui_wgpu::RenderState> {
    if std::env::var_os("KRITZEL_BENCH_NOGPU").is_some() {
        return None;
    }
    let mut config = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
    let state = pollster::block_on(async {
        let instance = config.wgpu_setup.new_instance().await;
        egui_wgpu::RenderState::create(&config, &instance, None, Default::default()).await
    })
    .ok()?;
    let info = state.adapter.get_info();
    eprintln!("GPU: {} ({:?})", info.name, info.backend);
    let _ = GPU.set(state);
    GPU.get()
}

struct Stats(Vec<f64>);

impl Stats {
    fn line(&mut self, name: &str) {
        if self.0.is_empty() {
            return;
        }
        self.0.sort_by(f64::total_cmp);
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q).round() as usize];
        let mean = self.0.iter().sum::<f64>() / self.0.len() as f64;
        eprintln!(
            "  {name:22} n {:5}  Mittel {:6.3}  p50 {:6.3}  p90 {:6.3}  p99 {:6.3}  max {:7.3} ms",
            self.0.len(),
            mean,
            at(0.5),
            at(0.9),
            at(0.99),
            at(1.0)
        );
    }
}

/// One measurement run: writing over `frames` frames, one report per frame (133 Hz), with brief hovering in between.
fn run(label: &str, mut editor: Editor, frames: usize) {
    let gpu = GPU.get();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let theme = crate::theme::Theme::LIGHT;
    theme.apply(&ctx);
    let mut icons = crate::icons::Icons::default();
    let pen = PenInput::empty();
    editor.one_note_layout = true;
    let target = gpu.map(|gpu| {
        gpu.device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("bench"),
                size: wgpu::Extent3d {
                    width: (SCREEN[0] * PPP) as u32,
                    height: (SCREEN[1] * PPP) as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: gpu.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    });
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [(SCREEN[0] * PPP) as u32, (SCREEN[1] * PPP) as u32],
        pixels_per_point: PPP,
    };
    let (mut down, mut moves, mut up, mut hover, mut tess) = (
        Stats(vec![]),
        Stats(vec![]),
        Stats(vec![]),
        Stats(vec![]),
        Stats(vec![]),
    );
    let mut uploads = 0_usize;
    const STROKE: usize = 46;
    const GAP: usize = 8;
    const WARMUP: usize = 120;
    let begun = Instant::now();
    for frame in 0..frames + WARMUP {
        let time = frame as f64 * REPORT_S;
        // Stroke `k`: 46 reports of cursive, then 8 frames of hovering. Line by line across the page.
        let cycle = frame % (STROKE + GAP);
        let k = frame / (STROKE + GAP);
        let samples = if cycle < STROKE {
            let phase = match cycle {
                0 => Phase::Down,
                c if c == STROKE - 1 => Phase::Up,
                _ => Phase::Move,
            };
            let t = cycle as f32 / (STROKE - 1) as f32;
            let x0 = 420.0 + (k % 10) as f32 * 52.0;
            let y0 = 330.0 + ((k / 10) % 8) as f32 * 40.0;
            vec![Sample {
                time_ms: Some(time * 1000.0),
                captured_at: Some(web_time::Instant::now()),
                phase,
                src: Source::Stift,
                pos: egui::pos2(
                    x0 + t * 40.0 + 5.0 * (t * 14.0).cos(),
                    y0 + 9.0 * (t * 14.0).sin(),
                ),
                pressure: 0.6,
            }]
        } else {
            Vec::new()
        };
        let kind = samples.first().map(|s| s.phase);
        let pen_frame = PenFrame {
            samples,
            near: true,
        };
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(SCREEN[0], SCREEN[1]),
            )),
            time: Some(time),
            predicted_dt: REPORT_S as f32,
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(PPP);
        let start = Instant::now();
        let mut output = ctx.run_ui(raw, |ui| {
            let _ = editor.ui(ui, &theme, &mut icons, &pen_frame, &pen);
        });
        let ui_ms = start.elapsed().as_secs_f64() * 1000.0;
        let t_tess = Instant::now();
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), PPP);
        let tess_ms = t_tess.elapsed().as_secs_f64() * 1000.0;
        if let (Some(gpu), Some(view)) = (gpu, &target) {
            let mut renderer = gpu.renderer.write();
            for (id, changes) in output.textures_delta.set.drain() {
                uploads += 1;
                for change in changes {
                    renderer.update_texture(&gpu.device, &gpu.queue, id, &change);
                }
            }
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let mut commands =
                renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
            {
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: None,
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    })
                    .forget_lifetime();
                renderer.render(&mut pass, &jobs, &screen);
            }
            for id in &output.textures_delta.free {
                renderer.free_texture(id);
            }
            drop(renderer);
            commands.push(encoder.finish());
            gpu.queue.submit(commands);
            // Like a swapchain with few images: do not run ahead without limit.
            if frame % 4 == 0 {
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            }
        } else {
            uploads += output.textures_delta.set.len();
        }
        if frame < WARMUP {
            continue;
        }
        let total = ui_ms + tess_ms;
        tess.0.push(tess_ms);
        match kind {
            Some(Phase::Down) => down.0.push(total),
            Some(Phase::Up) => up.0.push(total),
            Some(_) => moves.0.push(total),
            None => hover.0.push(total),
        }
    }
    let elements: usize = editor.file.pages.values().map(|p| p.elements.len()).sum();
    eprintln!(
        "{label}: {frames} Bilder in {:.1} s, {elements} Elemente am Ende, Textur-Uploads {uploads}",
        begun.elapsed().as_secs_f64()
    );
    eprintln!("  (UI-Thread je Bild: Editor + Tessellierung)");
    down.line("Aufsetzen");
    moves.line("Schreiben");
    up.line("Abheben");
    hover.line("Schweben");
    tess.line("davon Tessellierung");
}

#[test]
#[ignore = "Expliziter Messstand; mit --release ausführen"]
fn write_bench() {
    let has_gpu = gpu().is_some();
    if !has_gpu {
        eprintln!("ohne GPU: fertige Striche laufen über den CPU-Rückfall");
    }
    let frames = env_usize("KRITZEL_BENCH_FRAMES", 1500);
    if let Ok(path) = std::env::var("KRITZEL_BENCH_BOOK") {
        let file = crate::host::read_notebook(std::path::Path::new(&path)).unwrap();
        run(&format!("Heft {path}"), Editor::new(file, None), frames);
        return;
    }
    let pages = env_usize("KRITZEL_BENCH_PAGES", 12);
    let strokes = env_usize("KRITZEL_BENCH_STROKES", 600);
    run(
        &format!("Papier {pages}×{strokes}"),
        Editor::new(book(pages, strokes, false), None),
        frames,
    );
    run(
        &format!("PDF {pages}×{strokes}"),
        Editor::new(book(pages, strokes, true), None),
        frames,
    );
}

/// What saving the notebook costs (runs on the UI thread during auto-save).
#[test]
#[ignore = "Expliziter Messstand; mit --release ausführen"]
fn save_bench() {
    let pages = env_usize("KRITZEL_BENCH_PAGES", 12);
    let strokes = env_usize("KRITZEL_BENCH_STROKES", 600);
    let pdf_mb = env_usize("KRITZEL_BENCH_PDF_MB", 20);
    let mut file = book(pages, strokes, true);
    // Lecture slides are often several tens of MB; random bytes barely compress, like images in a PDF.
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let blob: Vec<u8> = (0..pdf_mb << 20)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u8
        })
        .collect();
    file.set_entry("sources/folien.pdf", blob);
    let dir = std::env::temp_dir().join("kritzel-save-bench");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("messheft.kritzel");
    let mut times = Stats(vec![]);
    for _ in 0..5 {
        let start = Instant::now();
        crate::host::save_notebook(&file, &path).unwrap();
        times.0.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!(
        "Speichern {pages}×{strokes} mit {pdf_mb} MB PDF ({:.1} MB Datei):",
        std::fs::metadata(&path).unwrap().len() as f64 / 1e6
    );
    times.line("save_notebook");
    let _ = std::fs::remove_dir_all(dir);
}

/// Pen reports of a recording from `trainingsdaten/predict/` (local-only, not published; WCOM4A00, report 20, 133 Hz),
/// at most `limit`, scaled to the drawing area. `None` = pen hovers in this frame.
fn recorded(path: &std::path::Path, limit: usize) -> Vec<Option<(Phase, Pos2, f32)>> {
    let reports: Vec<_> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let p: Vec<_> = line.split_whitespace().collect();
            if p.len() < 6 || p[0] != "HID" || p[3] != "20" {
                return None;
            }
            let bytes: Option<Vec<u8>> = (0..p[5].len() / 2)
                .map(|i| u8::from_str_radix(&p[5][i * 2..i * 2 + 2], 16).ok())
                .collect();
            kritzel_core::direct_pen::WacomReport::decode(&bytes?)
        })
        .filter(|r| r.near())
        .take(limit)
        .collect();
    let max_x = reports.iter().map(|r| r.x).max().unwrap_or(1).max(1) as f32;
    let max_y = reports.iter().map(|r| r.y).max().unwrap_or(1).max(1) as f32;
    // Map the digitizer area onto the drawing area below the header bar and sidebar, so no report hits a button.
    let (left, top) = (160.0, 180.0);
    let (width, height) = (SCREEN[0] - left - 24.0, SCREEN[1] - top - 24.0);
    let mut down = false;
    let mut out = Vec::with_capacity(reports.len());
    for r in &reports {
        let pos = egui::pos2(
            left + r.x as f32 / max_x * width,
            top + r.y as f32 / max_y * height,
        );
        let pressure = r.pressure as f32 / 4095.0;
        out.push(match (down, r.down() && r.pressure > 0) {
            (false, true) => Some((Phase::Down, pos, pressure)),
            (true, true) => Some((Phase::Move, pos, pressure)),
            (true, false) => Some((Phase::Up, pos, pressure)),
            (false, false) => None,
        });
        down = r.down() && r.pressure > 0;
    }
    eprintln!(
        "Aufnahme {}: {} Berichte, {} Striche",
        path.display(),
        out.len(),
        out.iter()
            .filter(|f| matches!(f, Some((Phase::Down, ..))))
            .count()
    );
    out
}

/// Whole app frame while writing (header bar, tabs, storage location, auto-save, editor), like `write_bench`.
/// `cargo test -p kritzel-desktop --release --lib app_write_bench -- --ignored --nocapture`
#[test]
#[ignore = "Expliziter Messstand; mit --release ausführen"]
fn app_write_bench() {
    let _ = gpu();
    let frames = env_usize("KRITZEL_BENCH_FRAMES", 1500);
    let pages = env_usize("KRITZEL_BENCH_PAGES", 12);
    let strokes = env_usize("KRITZEL_BENCH_STROKES", 600);
    let root = std::env::temp_dir().join("kritzel-app-bench");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("_data")).unwrap();
    let path = root.join("_data").join("messheft.kritzel");
    let mut file = book(pages, strokes, true);
    file.set_entry("sources/folien.pdf", vec![7u8; 8 << 20]);
    crate::host::save_notebook(&file, &path).unwrap();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut cfg = crate::Config {
        root: Some(root.clone()),
        ..Default::default()
    };
    // `KRITZEL_BENCH_CLASSIC=1` measures the classic view (bars float above the drawing area).
    cfg.settings.one_note_layout = std::env::var("KRITZEL_BENCH_CLASSIC").is_err();
    // Exercise the workspace with the same document and input script as the other views.
    if std::env::var_os("KRITZEL_BENCH_WORKSPACE").is_some() {
        cfg.settings.set_goodnotes_view(true);
        cfg.settings.one_note_layout = false;
    }
    cfg.settings.show_notebook_navigation = std::env::var_os("KRITZEL_BENCH_NAVIGATION").is_some();
    // `KRITZEL_BENCH_PEN=HIGHLIGHTER` measures the highlighter.
    if let Ok(pen) = std::env::var("KRITZEL_BENCH_PEN") {
        cfg.settings.last_pen = pen;
    }
    // `KRITZEL_BENCH_INKSTYLE=off|subtle|strong` switches the pen effects (`ink_style`) for comparison.
    if let Ok(style) = std::env::var("KRITZEL_BENCH_INKSTYLE") {
        cfg.settings.ink_style = style;
    }
    let mut app = crate::App::build(cfg, PenInput::empty(), None);
    app.open_wait(&path);
    let mut frame = eframe::Frame::_new_kittest();
    let (mut moves, mut up, mut hover, mut idle) =
        (Stats(vec![]), Stats(vec![]), Stats(vec![]), Stats(vec![]));
    const STROKE: usize = 46;
    const GAP: usize = 8;
    const WARMUP: usize = 120;
    let begun = Instant::now();
    let total = frames + WARMUP;
    let mut retained = egui_wgpu::retained::RetainedImage::default();
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [(SCREEN[0] * PPP) as u32, (SCREEN[1] * PPP) as u32],
        pixels_per_point: PPP,
    };
    const WHITE: [f32; 4] = [1., 1., 1., 1.];
    let (mut unchanged, mut whole, mut shares) = (0_u32, 0_u32, Stats(vec![]));
    // One pen report per frame: from a real recording (`KRITZEL_BENCH_LOG`) or cursive loops.
    let script = match std::env::var("KRITZEL_BENCH_LOG") {
        Ok(log) => recorded(std::path::Path::new(&log), total),
        Err(_) => (0..total)
            .map(|i| {
                let (cycle, k) = (i % (STROKE + GAP), i / (STROKE + GAP));
                (cycle < STROKE).then(|| {
                    let phase = match cycle {
                        0 => Phase::Down,
                        c if c == STROKE - 1 => Phase::Up,
                        _ => Phase::Move,
                    };
                    let t = cycle as f32 / (STROKE - 1) as f32;
                    let x0 = 420.0 + (k % 10) as f32 * 52.0;
                    let y0 = 330.0 + ((k / 10) % 8) as f32 * 40.0;
                    let pos = egui::pos2(
                        x0 + t * 40.0 + 5.0 * (t * 14.0).cos(),
                        y0 + 9.0 * (t * 14.0).sin(),
                    );
                    (phase, pos, 0.6)
                })
            })
            .collect(),
    };
    let total = script.len();
    for i in 0..total + 200 {
        let time = i as f64 * REPORT_S;
        let writing = i < total;
        let mut kind = None;
        if let Some(Some((phase, pos, pressure))) = script.get(i).copied() {
            kind = Some(phase);
            app.pen.inject(
                vec![Sample {
                    time_ms: Some(time * 1000.0),
                    captured_at: Some(web_time::Instant::now()),
                    phase,
                    src: Source::Stift,
                    pos,
                    pressure,
                }],
                true,
            );
        } else {
            app.pen.inject(Vec::new(), writing);
        }
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(SCREEN[0], SCREEN[1]),
            )),
            time: Some(time),
            predicted_dt: REPORT_S as f32,
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(PPP);
        let start = Instant::now();
        let mut output = ctx.run_ui(raw, |ui| {
            eframe::App::ui(&mut app, ui, &mut frame);
        });
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), PPP);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        if let Some(gpu) = GPU.get() {
            {
                let mut renderer = gpu.renderer.write();
                if !output.textures_delta.set.is_empty() {
                    egui_wgpu::retained::invalidate(None);
                }
                for (id, changes) in output.textures_delta.set.drain() {
                    for change in changes {
                        renderer.update_texture(&gpu.device, &gpu.queue, id, &change);
                    }
                }
            }
            // Like the painter: which part of the window must be redrawn?
            let change = retained.change(&jobs, &screen, gpu.target_format, WHITE);
            if i >= WARMUP && writing {
                match change {
                    egui_wgpu::retained::Change::Nothing => unchanged += 1,
                    egui_wgpu::retained::Change::All => whole += 1,
                    egui_wgpu::retained::Change::Part(region) => shares.0.push(f64::from(
                        region.area() * PPP * PPP / (SCREEN[0] * SCREEN[1] * PPP * PPP) * 100.,
                    )),
                }
            }
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let mut commands = retained.draw(
                &gpu.device,
                &gpu.queue,
                &mut gpu.renderer.write(),
                &mut encoder,
                &jobs,
                change,
                &screen,
                gpu.target_format,
                WHITE,
            );
            commands.push(encoder.finish());
            gpu.queue.submit(commands);
            if i % 4 == 0 {
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            }
        }
        if i < WARMUP {
            continue;
        }
        match (writing, kind) {
            (true, Some(Phase::Up)) => up.0.push(ms),
            (true, Some(_)) => moves.0.push(ms),
            (true, None) => hover.0.push(ms),
            (false, _) => idle.0.push(ms),
        }
        if !writing {
            // Rest after writing: 1.5 s per frame, so auto-save can kick in.
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
    eprintln!(
        "App, PDF {pages}×{strokes} mit 8 MB Anhang: {} Bilder in {:.1} s",
        total + 200,
        begun.elapsed().as_secs_f64()
    );
    eprintln!("  (UI-Thread je App-Bild inklusive Tessellierung)");
    moves.line("Schreiben");
    up.line("Abheben");
    hover.line("Schweben");
    idle.line("Ruhe danach");
    eprintln!(
        "  Fenster beim Schreiben: {unchanged} Bilder unverändert, {whole} ganz neu, {} mit Teilbereich",
        shares.0.len()
    );
    shares.line("Teilbereich in % Fenster");
    let saved = app.editor.as_ref().is_some_and(|ed| !ed.dirty);
    eprintln!("  nach der Ruhe gespeichert: {saved}");
    drop(app);
    let _ = std::fs::remove_dir_all(root);
}

/// What the live highlighter costs per frame: `marker_mesh` over the whole stroke (back and forth, crossing itself).
#[test]
#[ignore = "Expliziter Messstand; mit --release ausführen"]
fn marker_bench() {
    for n in [50_usize, 150, 400, 800] {
        let mut pts = Vec::with_capacity(n * 3);
        for i in 0..n {
            let t = i as f64 / 10.0;
            // Sweep a line back and forth as when highlighting.
            pts.extend([
                100.0 + 120.0 * (t * 0.35).sin().abs() * 2.0 + t,
                200.0 + 3.0 * t.sin(),
                0.5,
            ]);
        }
        let mut times = Stats(vec![]);
        for _ in 0..30 {
            let start = Instant::now();
            let mesh = crate::ink::marker_mesh(&pts, -256, 18.0, 1.4, egui::pos2, &[]);
            std::hint::black_box(mesh);
            times.0.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.line(&format!("Textmarker {n} Punkte"));
        let points: Vec<kritzel_core::marker::Point> = pts
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| kritzel_core::marker::Point {
                x: p[0] as f32 * 1.4,
                y: p[1] as f32 * 1.4,
                opacity: 1.0,
            })
            .collect();
        let mut plain = Stats(vec![]);
        for _ in 0..30 {
            let start = Instant::now();
            std::hint::black_box(kritzel_core::marker::tessellate(&points, 12.6, 0.8));
            plain.0.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        plain.line(&format!("  nur tessellate {n}"));
    }
}

/// The live highlighter via the opaque layer looks like the merged area of the finished stroke
/// (`marker_mesh`): same pixels except for rounding at the edges, also where the stroke crosses itself.
/// `cargo test -p kritzel-desktop --lib marker_layer_matches_the_flat_mesh -- --ignored`
#[test]
#[ignore = "Fensterloser GPU-Test; benötigt lokalen wgpu-Adapter"]
fn marker_layer_matches_the_flat_mesh() {
    if gpu().is_none() {
        return;
    }
    let gpu = GPU.get().unwrap();
    let size = [448_u32, 240_u32];
    let ppp = 1.0;
    // Back and forth over the same line, with a crossing.
    let mut pts = Vec::new();
    for i in 0..160 {
        let t = i as f64 / 159.0;
        let x = 40.0 + 300.0 * (t * std::f64::consts::PI * 2.0).sin().abs();
        let y = 120.0 + 30.0 * (t * 9.0).sin();
        pts.extend([x, y, 0.5]);
    }
    let color = 0xFFFF_E600_u32 as i32 as i64;
    let to_screen = |x: f32, y: f32| egui::pos2(x, y);
    let render = |shapes: Vec<Shape>, ctx: &egui::Context| -> Vec<u8> {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let jobs = ctx.tessellate(
            shapes
                .into_iter()
                .map(|s| egui::epaint::ClippedShape::new(clip, s))
                .collect(),
            ppp,
        );
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: ppp,
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut renderer = gpu.renderer.write();
        let mut commands =
            renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, &jobs, &screen);
        }
        drop(renderer);
        let row = size[0] * 4;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * size[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        commands.push(encoder.finish());
        gpu.queue.submit(commands);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(size[0] as f32, size[1] as f32),
        )),
        ..Default::default()
    };
    raw.viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(ppp);
    let mut layer = MarkerLayer::default();
    let mut image = None;
    // Upload the font atlas first (as after the app's first frame), then the layer draws too.
    let mut warm = ctx.run_ui(raw.clone(), |_| {});
    {
        let mut renderer = gpu.renderer.write();
        for (id, changes) in warm.textures_delta.set.drain() {
            for change in changes {
                renderer.update_texture(&gpu.device, &gpu.queue, id, &change);
            }
        }
    }
    let mut output = ctx.run_ui(raw, |ui| {
        let (mesh, alpha) = crate::ink::marker_mesh_opaque(&pts, color, 18.0, 1.0, to_screen, &[]);
        image = layer.update(ui.ctx(), ui.max_rect(), mesh, alpha);
    });
    {
        // Font atlas with the white pixel that untextured meshes sit on.
        let mut renderer = gpu.renderer.write();
        for (id, changes) in output.textures_delta.set.drain() {
            for change in changes {
                renderer.update_texture(&gpu.device, &gpu.queue, id, &change);
            }
        }
    }
    let flat = render(
        vec![Shape::mesh(crate::ink::marker_mesh(
            &pts,
            color,
            18.0,
            1.0,
            to_screen,
            &[],
        ))],
        &ctx,
    );
    let layered = render(vec![image.expect("Ebene")], &ctx);
    let (mut differing, mut worst, mut covered) = (0_usize, 0_u8, 0_usize);
    for (a, b) in flat
        .as_chunks::<4>()
        .0
        .iter()
        .zip(layered.as_chunks::<4>().0)
    {
        if a[..3] != [255, 255, 255] {
            covered += 1;
        }
        let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
        worst = worst.max(d);
        if d > 3 {
            differing += 1;
        }
    }
    eprintln!(
        "Textmarker: {covered} Pixel bedeckt, {differing} weichen um mehr als 3 ab, höchstens {worst}"
    );
    assert!(covered > 5000, "der Strich ist zu sehen");
    // Edges may differ slightly due to smoothing, the area must not.
    assert!(
        differing * 50 < covered,
        "{differing} von {covered} Pixeln weichen ab"
    );
}
