//! Measures what a real editor frame costs on the GPU. Internal textures only, no window.
//!
//! cargo test -p kritzel-desktop --lib frame_cost -- --ignored --nocapture
//! `KRITZEL_COST_BOOK` selects a notebook, otherwise the example notebook. Run alone, the test occupies `GPU`.
use super::*;
use crate::editor::Editor;
use crate::pen::{PenFrame, PenInput, Phase, Sample, Source};
use eframe::epaint::{ClippedPrimitive, Primitive};
use eframe::{egui_wgpu, wgpu};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZE: [u32; 2] = [1920, 1200];
const PPP: f32 = 1.25;

struct Stopwatch {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    period_ms: f64,
}

impl Stopwatch {
    fn new(gpu: &egui_wgpu::RenderState) -> Self {
        let buffer = |usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            set: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
            period_ms: f64::from(gpu.queue.get_timestamp_period()) / 1e6,
        }
    }

    /// Submits the commands, waits for the GPU and returns the time between the two timestamps.
    fn finish(
        &self,
        gpu: &egui_wgpu::RenderState,
        mut encoder: wgpu::CommandEncoder,
        mut commands: Vec<wgpu::CommandBuffer>,
    ) -> f64 {
        encoder.resolve_query_set(&self.set, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, 16);
        commands.push(encoder.finish());
        gpu.queue.submit(commands);
        self.read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let ms = {
            let bytes = self.read.slice(..).get_mapped_range().unwrap();
            let start = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
            let end = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
            end.saturating_sub(start) as f64 * self.period_ms
        };
        self.read.unmap();
        ms
    }

    fn render(
        &self,
        gpu: &egui_wgpu::RenderState,
        target: &wgpu::TextureView,
        jobs: &[ClippedPrimitive],
    ) -> f64 {
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: SIZE,
            pixels_per_point: PPP,
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut renderer = gpu.renderer.write();
        let commands =
            renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                        query_set: &self.set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, jobs, &screen);
        }
        drop(renderer);
        self.finish(gpu, encoder, commands)
    }
}

/// Fraction of the window that a part of the frame actually fills.
fn coverage(job: &ClippedPrimitive) -> f32 {
    let Primitive::Mesh(mesh) = &job.primitive else {
        return 0.;
    };
    let mut bounds = Rect::NOTHING;
    for vertex in &mesh.vertices {
        bounds.extend_with(vertex.pos);
    }
    let shown = bounds.intersect(job.clip_rect);
    if shown.is_positive() {
        shown.area() * PPP * PPP / (SIZE[0] * SIZE[1]) as f32
    } else {
        0.
    }
}

fn read_back(gpu: &egui_wgpu::RenderState, texture: &wgpu::Texture) -> Vec<u8> {
    let row = texture.width() * 4;
    assert_eq!(row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * texture.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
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
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let pixels = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    pixels
}

fn percentiles(name: &str, values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q) as usize];
    eprintln!("  {name:34} p50 {:6.2} ms  p90 {:6.2} ms", at(0.5), at(0.9));
    at(0.5)
}

#[test]
#[ignore = "Expliziter fensterloser GPU-Test; benötigt lokalen wgpu-Adapter"]
fn frame_cost_on_the_gpu() {
    let mut config = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::LowPower;
        // Like the app on Windows. `KRITZEL_COST_VULKAN` checks the Linux backend.
        #[cfg(windows)]
        if std::env::var_os("KRITZEL_COST_VULKAN").is_none() {
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
        }
        setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TIMESTAMP_QUERY
                | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            required_limits: adapter.limits(),
            ..Default::default()
        });
    }
    let gpu = pollster::block_on(async {
        let instance = config.wgpu_setup.new_instance().await;
        egui_wgpu::RenderState::create(&config, &instance, None, Default::default())
            .await
            .unwrap()
    });
    let info = gpu.adapter.get_info();
    eprintln!(
        "GPU: {} ({:?}), Ziel {:?}",
        info.name, info.backend, gpu.target_format
    );
    assert!(GPU.set(gpu).is_ok());
    let gpu = GPU.get().unwrap();
    let target = |label| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: SIZE[0],
                height: SIZE[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let (image, other, spare) = (target("bild"), target("kopie"), target("frei"));
    let view = image.create_view(&Default::default());
    let watch = Stopwatch::new(gpu);

    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let theme = crate::theme::Theme::LIGHT;
    theme.apply(&ctx);
    let book = std::env::var("KRITZEL_COST_BOOK").map_or_else(
        |_| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../claude/beispiele/beispiel-endlosblatt-web-v79.kritzel")
        },
        std::path::PathBuf::from,
    );
    eprintln!("Heft: {}", book.display());
    let mut editor = Editor::new(crate::host::read_notebook(&book).unwrap(), None);
    let mut icons = crate::icons::Icons::default();
    let pen = PenInput::empty();

    let input = || {
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(SIZE[0] as f32 / PPP, SIZE[1] as f32 / PPP),
            )),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(PPP);
        raw
    };
    let (mut full, mut small, mut partial, mut copy) = (vec![], vec![], vec![], vec![]);
    let mut last_jobs = Vec::new();
    let mut spent_cpu = Vec::new();
    let begun = Instant::now();
    let mut retained = egui_wgpu::retained::RetainedImage::default();
    let (mut retained_ms, mut shares) = (vec![], vec![]);
    let (mut unchanged, mut whole, mut compared) = (0_u32, 0_u32, 0_u32);
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: SIZE,
        pixels_per_point: PPP,
    };
    const WHITE: [f32; 4] = [1., 1., 1., 1.];
    for frame in 0..700_u32 {
        let start = Instant::now();
        // Writing motion on the page, a new stroke every few frames.
        let phase = match frame % 90 {
            0 => Phase::Down,
            89 => Phase::Up,
            _ => Phase::Move,
        };
        let t = f64::from(frame) * 0.35;
        let tip = egui::pos2(
            300. + (frame % 900) as f32 * 0.9,
            320. + 40. * t.sin() as f32 + 60. * ((frame / 90) % 6) as f32,
        );
        let pen_frame = PenFrame {
            samples: vec![Sample {
                time_ms: Some(begun.elapsed().as_secs_f64() * 1000.),
                captured_at: Some(web_time::Instant::now()),
                phase,
                src: Source::Stift,
                pos: tip,
                pressure: 0.5,
            }],
            near: true,
        };
        let mut output = ctx.run_ui(input(), |ui| {
            let _ = editor.ui(ui, &theme, &mut icons, &pen_frame, &pen);
        });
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
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), PPP);
        spent_cpu.push(start.elapsed().as_secs_f64() * 1000.);
        // As in the painter: draw only what changed and copy the finished image.
        let change = retained.change(&jobs, &screen, gpu.target_format, WHITE);
        match change {
            egui_wgpu::retained::Change::Nothing => unchanged += 1,
            egui_wgpu::retained::Change::All => whole += 1,
            egui_wgpu::retained::Change::Part(region) => {
                shares.push(f64::from(
                    region.area() * PPP * PPP / (SIZE[0] * SIZE[1]) as f32 * 100.,
                ));
            }
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.write_timestamp(&watch.set, 0);
        let commands = retained.draw(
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
        retained.copy_to(&mut encoder, &other);
        encoder.write_timestamp(&watch.set, 1);
        let spent = watch.finish(gpu, encoder, commands);
        if frame < 100 {
            // Settle, load textures and font atlas.
            let _ = watch.render(gpu, &view, &jobs);
            continue;
        }
        retained_ms.push(spent);
        full.push(watch.render(gpu, &view, &jobs));
        let without_large: Vec<_> = jobs
            .iter()
            .filter(|job| coverage(job) < 0.2)
            .cloned()
            .collect();
        small.push(watch.render(gpu, &view, &without_large));
        let around = Rect::from_center_size(tip, egui::vec2(160., 160.));
        let clipped: Vec<_> = jobs
            .iter()
            .filter_map(|job| {
                let clip_rect = job.clip_rect.intersect(around);
                clip_rect.is_positive().then(|| ClippedPrimitive {
                    clip_rect,
                    primitive: job.primitive.clone(),
                })
            })
            .collect();
        partial.push(watch.render(gpu, &view, &clipped));
        // The image built from parts must match the fully drawn one exactly. `partial` has overwritten `image`.
        if frame % 25 == 0 {
            let _ = watch.render(gpu, &view, &jobs);
            let (drawn, full_image) = (read_back(gpu, &other), read_back(gpu, &image));
            let differing = drawn
                .as_chunks::<4>()
                .0
                .iter()
                .zip(full_image.as_chunks::<4>().0)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differing, 0, "Bild {frame}: {change:?}");
            compared += 1;
        }
        let mut scratch = gpu.device.create_command_encoder(&Default::default());
        scratch.write_timestamp(&watch.set, 0);
        scratch.copy_texture_to_texture(image.as_image_copy(), spare.as_image_copy(), image.size());
        scratch.write_timestamp(&watch.set, 1);
        copy.push(watch.finish(gpu, scratch, Vec::new()));
        last_jobs = jobs;
        // Roughly the report rate: continuous load would clock the GPU higher than while writing.
        let used = start.elapsed();
        std::thread::sleep(Duration::from_micros(7500).saturating_sub(used));
    }
    let mut sorted: Vec<_> = last_jobs
        .iter()
        .map(|job| {
            let (vertices, texture) = match &job.primitive {
                Primitive::Mesh(mesh) => (mesh.vertices.len(), format!("{:?}", mesh.texture_id)),
                Primitive::Callback(_) => (0, "Callback".into()),
            };
            (coverage(job), vertices, texture)
        })
        .collect();
    let overdraw: f32 = sorted.iter().map(|item| item.0).sum();
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));
    eprintln!(
        "Teile im Bild: {}, Eckpunkte {}, Fensterflächen übereinander {overdraw:.2}",
        sorted.len(),
        sorted.iter().map(|item| item.1).sum::<usize>(),
    );
    for (cover, vertices, texture) in sorted.iter().take(8) {
        eprintln!(
            "  {:5.1} %  {vertices:6} Eckpunkte  {texture}",
            cover * 100.
        );
    }
    eprintln!("Zeiten:");
    percentiles("Oberfläche und Tesselierung (CPU)", &mut spent_cpu);
    let cost = percentiles("volles Bild (GPU)", &mut full);
    percentiles("ohne Teile über 20 % (GPU)", &mut small);
    percentiles("nur 200 x 200 um die Spitze (GPU)", &mut partial);
    percentiles("Vollbild-Kopie (GPU)", &mut copy);
    let kept = percentiles("nur Geändertes und Kopie (GPU)", &mut retained_ms);
    if !shares.is_empty() {
        percentiles("geänderter Fensteranteil (Wert in %)", &mut shares);
    }
    eprintln!(
        "Bilder: {} mit Teilbereich, {whole} ganz neu, {unchanged} unverändert. {compared} bildgleich geprüft.",
        shares.len()
    );
    assert!(compared >= 20);
    eprintln!("GPU-Auslastung, gerechnet aus den Bildkosten:");
    for (name, rate, each) in [
        ("133 volle Bilder/s (bisher)", 133., cost),
        ("133 Bilder/s nur Geändertes", 133., kept),
    ] {
        eprintln!("  {name:34} {:5.1} %", rate * each / 10.);
    }
}

/// How long a frame sits on the GPU at the real writing rate, from submission to the end. Continuous load does not
/// measure that: while writing the GPU is idle between frames, sleeps and runs at a low clock. The compositor waits for
/// this end.
#[test]
#[ignore = "Expliziter fensterloser GPU-Test; benötigt lokalen wgpu-Adapter"]
fn gpu_time_at_the_writing_cadence() {
    let mut config = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
    let gpu = pollster::block_on(async {
        let instance = config.wgpu_setup.new_instance().await;
        egui_wgpu::RenderState::create(&config, &instance, None, Default::default())
            .await
            .unwrap()
    });
    let info = gpu.adapter.get_info();
    eprintln!("GPU: {} ({:?})", info.name, info.backend);
    let size = wgpu::Extent3d {
        width: 1920,
        height: 1170,
        depth_or_array_layers: 1,
    };
    let texture = |label, usage| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage,
            view_formats: &[],
        })
    };
    let finished = texture(
        "fertiges Bild",
        wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let surface = texture(
        "wie ein Surface-Bild",
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let frequency = || {
        std::fs::read_to_string("/sys/class/drm/card1/gt_act_freq_mhz")
            .ok()
            .and_then(|text| text.trim().parse::<f64>().ok())
            .unwrap_or(f64::NAN)
    };
    let cadence = std::time::Duration::from_micros(7500);
    for (name, extent) in [
        ("ganzes Fenster", size),
        (
            "nur 300 x 200 um die Spitze",
            wgpu::Extent3d {
                width: 300,
                height: 200,
                depth_or_array_layers: 1,
            },
        ),
    ] {
        // Settle as when writing, measure afterwards.
        let (mut times, mut clocks) = (Vec::new(), Vec::new());
        for frame in 0..800 {
            let start = std::time::Instant::now();
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            encoder.copy_texture_to_texture(
                finished.as_image_copy(),
                surface.as_image_copy(),
                extent,
            );
            gpu.queue.submit([encoder.finish()]);
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            if frame >= 200 {
                times.push(start.elapsed().as_secs_f64() * 1000.);
                clocks.push(frequency());
            }
            std::thread::sleep(cadence.saturating_sub(start.elapsed()));
        }
        let median = percentiles(name, &mut times);
        clocks.sort_by(f64::total_cmp);
        eprintln!(
            "    GPU-Takt im Median {} MHz, Bild {median:.2} ms",
            clocks[clocks.len() / 2]
        );
    }
}
