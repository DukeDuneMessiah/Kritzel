//! Windowless visual check for tests: draw egui output on the GPU into a texture and store it as PNG.
//! No window, no screen capture. Used only in explicitly started `#[ignore]` tests.
//! The GPU renderer is shared by the whole test process, and every egui context numbers its textures from zero: run
//! several snapshot tests with `--test-threads=1`, otherwise their fonts and icons overwrite each other.
use eframe::egui::{self, Pos2, Rect, vec2};
use eframe::{egui_wgpu, wgpu};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const PPP: f32 = 2.0;

pub fn gpu() -> &'static egui_wgpu::RenderState {
    static GPU: OnceLock<egui_wgpu::RenderState> = OnceLock::new();
    GPU.get_or_init(|| {
        let config = egui_wgpu::WgpuConfiguration::default();
        pollster::block_on(async {
            let instance = config.wgpu_setup.new_instance().await;
            egui_wgpu::RenderState::create(&config, &instance, None, Default::default())
                .await
                .expect("wgpu-Adapter")
        })
    })
}

/// Target folder `target/onenote-qa`.
pub fn dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/onenote-qa");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Input for a frame in points, with a fixed time for animations.
pub fn input(width: f32, height: f32, frame: u32) -> egui::RawInput {
    let mut raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
        time: Some(f64::from(frame) * 0.25),
        ..Default::default()
    };
    raw.viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(PPP);
    raw
}

/// Takes over a frame's changed textures (call before the next frame).
pub fn upload(output: &mut egui::FullOutput) {
    let gpu = gpu();
    let mut renderer = gpu.renderer.write();
    for (id, changes) in output.textures_delta.set.drain() {
        for delta in changes {
            renderer.update_texture(&gpu.device, &gpu.queue, id, &delta);
        }
    }
    for id in output.textures_delta.free.drain() {
        renderer.free_texture(&id);
    }
}

/// Draws the output at image size `width` × `height` points and writes it as PNG.
pub fn save(
    ctx: &egui::Context,
    mut output: egui::FullOutput,
    width: f32,
    height: f32,
    name: &str,
) {
    upload(&mut output);
    let gpu = gpu();
    let size = [(width * PPP) as u32, (height * PPP) as u32];
    assert_eq!(
        size[0] * 4 % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT,
        0,
        "Breite auf 32 Punkte runden"
    );
    let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
    let pixels = crate::gpu_capture::render(gpu, &jobs, size, PPP, wgpu::Color::BLACK).unwrap();
    image::RgbaImage::from_raw(size[0], size[1], pixels)
        .unwrap()
        .save(dir().join(format!("{name}.png")))
        .unwrap();
}
