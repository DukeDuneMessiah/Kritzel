//! Internal GPU textures only, no surface, no window, no screen capture.
use super::*;
use eframe::{egui_wgpu, wgpu};

pub(crate) fn read_pixels(layer: &ShapeLayer) -> Vec<u8> {
    let gpu = GPU.get().unwrap();
    let texture = &layer.target.as_ref().unwrap()._texture;
    let row = texture.width() * 4;
    assert_eq!(row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ink_test_readback"),
        size: (row * texture.height()) as u64,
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
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    receiver.recv().unwrap().unwrap();
    let pixels = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    pixels
}

#[test]
#[ignore = "Expliziter fensterloser GPU-Test; benötigt lokalen wgpu-Adapter"]
fn incremental_prefix_matches_full_gpu_render_and_resets_on_view_change() {
    let config = egui_wgpu::WgpuConfiguration::default();
    let gpu = pollster::block_on(async {
        let instance = config.wgpu_setup.new_instance().await;
        egui_wgpu::RenderState::create(&config, &instance, None, Default::default())
            .await
            .unwrap()
    });
    eprintln!("Headless-GPU: {:?}", gpu.adapter.get_info());
    assert!(GPU.set(gpu).is_ok());
    let gpu = GPU.get().unwrap();
    let ctx = egui::Context::default();
    let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(256., 128.));
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(clip),
            ..Default::default()
        },
        |ui| {
            ui.label("Atlas");
        },
    );
    for (id, changes) in output.textures_delta.set.drain() {
        for change in changes {
            gpu.renderer
                .write()
                .update_texture(&gpu.device, &gpu.queue, id, &change);
        }
    }
    let mut cache = ink::LiveMeshCache::default();
    let mut wet = WetLayer::default();
    let mut full = ShapeLayer::default();
    let mut combined = ShapeLayer::default();
    let mut points = Vec::new();
    for i in 0..400 {
        let t = i as f64 * 0.12;
        points.extend_from_slice(&[
            20. + i as f64 * 0.5,
            60. + 24. * t.sin(),
            0.5 + 0.3 * t.cos(),
        ]);
    }
    let mut wet_texture = None;
    for (end, key, offset) in [
        (300, 1, 0.),
        (600, 1, 0.),
        (900, 1, 0.),
        (1200, 1, 0.),
        (1200, 2, 6.),
        (1200, 3, 6.),
    ] {
        if key == 3 {
            wet.reset();
            cache.clear();
            assert!(wet.update(&ctx, clip, key, &[]).is_none());
        }
        let color = if key == 3 {
            0x805080f0u32 as i32 as i64
        } else {
            -16777216
        };
        let to_screen = |x, y| egui::pos2(x, y + offset);
        let meshes = cache.get_stroke(key, &points[..end], "BALLPOINT", color, 4., 1., to_screen);
        let (tail, prefix) = meshes.split_last().unwrap();
        let mut shapes = Vec::new();
        if let Some(image) = wet.update(&ctx, clip, key, prefix) {
            let current = wet.layer.texture().unwrap();
            assert_eq!(*wet_texture.get_or_insert(current), current);
            shapes.push(image);
        } else {
            shapes.extend(prefix.iter().cloned().map(Shape::Mesh));
        }
        shapes.push(Shape::Mesh(tail.clone()));
        combined.draw(
            &ctx,
            [256, 128],
            1.,
            clip,
            &shapes,
            wgpu::FilterMode::Nearest,
        );
        full.draw(
            &ctx,
            [256, 128],
            1.,
            clip,
            &[Shape::mesh(ink::stroke_mesh(
                &points[..end],
                "BALLPOINT",
                color,
                4.,
                1.,
                to_screen,
            ))],
            wgpu::FilterMode::Nearest,
        );
        let actual = read_pixels(&combined);
        let expected = read_pixels(&full);
        let max_error = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(
            max_error <= 2,
            "Abschnitt {end}, Ansicht {key}: maximaler Kanalfehler {max_error}/255"
        );
    }

    // Wet -> dry: confirmed strokes leave the prebaked page geometry in place.
    let first = Shape::mesh(ink::stroke_mesh(
        &points[..600],
        "BALLPOINT",
        -16777216,
        4.,
        1.,
        egui::pos2,
    ));
    let second = Shape::mesh(ink::stroke_mesh(
        &points[600..],
        "FOUNTAIN",
        0x805080f0u32 as i32 as i64,
        6.,
        1.,
        |x, y| egui::pos2(x - 60., y + 4.),
    ));
    let mut dry = ShapeLayer::default();
    assert!(dry.stale(1));
    dry.draw(
        &ctx,
        [256, 128],
        1.,
        clip,
        std::slice::from_ref(&first),
        wgpu::FilterMode::Nearest,
    );
    assert!(!dry.append_ink(
        1,
        2,
        &ctx,
        [256, 128],
        1.,
        clip,
        std::slice::from_ref(&second),
        None,
    ));
    assert!(dry.stale(1)); // Atlas settling done.
    assert!(!dry.append_ink(
        99,
        2,
        &ctx,
        [256, 128],
        1.,
        clip,
        std::slice::from_ref(&second),
        None,
    ));
    assert!(dry.append_ink(
        1,
        2,
        &ctx,
        [256, 128],
        1.,
        clip,
        std::slice::from_ref(&second),
        None,
    ));
    full.draw(
        &ctx,
        [256, 128],
        1.,
        clip,
        &[first, second],
        wgpu::FilterMode::Nearest,
    );
    assert_eq!(read_pixels(&dry), read_pixels(&full));
    #[cfg(any(windows, target_os = "linux"))]
    {
        full.draw(&ctx, [256, 128], 1., clip, &[], wgpu::FilterMode::Nearest);
        crate::native_wet::test_submit(
            &full.target.as_ref().unwrap()._texture,
            &dry.target.as_ref().unwrap()._texture,
        );
        let initial = read_pixels(&full);
        let replay = read_pixels(&dry);
        let alpha = |pixels: &[u8], x: usize, y: usize| pixels[(y * 256 + x) * 4 + 3];
        assert_eq!(alpha(&initial, 65, 64), 255);
        assert_eq!(alpha(&initial, 85, 64), 0);
        // Real points and the tip belong in the same frame, otherwise the tip blinks.
        assert_eq!(alpha(&initial, 70, 45), 255);
        assert_eq!(alpha(&replay, 65, 64), 255);
        assert_eq!(alpha(&replay, 85, 64), 255);
        assert_eq!(alpha(&replay, 190, 64), 0); // The following contact does not belong to the frame.

        let dry_mark = Shape::rect_filled(
            Rect::from_min_max(Pos2::new(16., 16.), Pos2::new(25., 30.)),
            0.,
            Color32::BLACK,
        );
        full.draw(
            &ctx,
            [256, 128],
            1.,
            clip,
            std::slice::from_ref(&dry_mark),
            wgpu::FilterMode::Nearest,
        );
        let base = read_pixels(&full);
        let mut retained = ShapeLayer::default();
        retained.draw(
            &ctx,
            [256, 128],
            1.,
            clip,
            &[dry_mark],
            wgpu::FilterMode::Nearest,
        );
        crate::native_wet::test_lift(
            &full.target.as_ref().unwrap()._texture,
            &dry.target.as_ref().unwrap()._texture,
            Some(retained.target.as_ref().unwrap()._texture.clone()),
        );
        let with_prediction = read_pixels(&full);
        assert_eq!(alpha(&with_prediction, 70, 45), 255);
        assert_eq!(base, read_pixels(&dry));
    }
}
