use super::*;

// Unchanged earlier full tessellation as an independent porting reference.
fn legacy_stroke_mesh(
    pts: &[f64],
    pen: &str,
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
) -> Mesh {
    if pen == "HIGHLIGHTER" {
        return marker_mesh(pts, c, width, zoom, to_screen, &[]);
    }
    let col = color(c, pen);
    let mut mesh = Mesh::default();
    let raw: Vec<(Pos2, f32)> = pts
        .as_chunks::<3>()
        .0
        .iter()
        .map(|q| {
            let hw = (width as f32 * width_factor(pen, q[2] as f32) * zoom / 2.0).max(0.35);
            (to_screen(q[0] as f32, q[1] as f32), hw)
        })
        .collect();
    let raw = decimate(raw, MIN_POINT_GAP);
    let line = centerline(&raw);
    match line.len() {
        0 => return mesh,
        1 => {
            cap(&mut mesh, line[0].0, line[0].1, col);
            return mesh;
        }
        _ => {}
    }
    let base = mesh.vertices.len() as u32;
    for i in 0..line.len() {
        let prev = line[i.saturating_sub(1)].0;
        let next = line[(i + 1).min(line.len() - 1)].0;
        let dir = (next - prev).normalized();
        let nrm = if dir.is_finite() && dir != Vec2::ZERO {
            dir.rot90()
        } else {
            Vec2::X
        };
        let (p, hw) = line[i];
        mesh.colored_vertex(p + nrm * (hw + FEATHER), Color32::TRANSPARENT);
        mesh.colored_vertex(p + nrm * hw, col);
        mesh.colored_vertex(p - nrm * hw, col);
        mesh.colored_vertex(p - nrm * (hw + FEATHER), Color32::TRANSPARENT);
    }
    for i in 0..(line.len() as u32 - 1) {
        let (a, b) = (base + i * 4, base + (i + 1) * 4);
        for k in 0..3 {
            mesh.add_triangle(a + k, b + k, b + k + 1);
            mesh.add_triangle(a + k, b + k + 1, a + k + 1);
        }
    }
    let (first, last) = (line[0], line[line.len() - 1]);
    cap(&mut mesh, first.0, first.1, col);
    cap(&mut mesh, last.0, last.1, col);
    mesh
}

#[test]
fn wet_geometry_is_shared_until_samples_or_view_change() {
    let mut cache = LiveMeshCache::default();
    let pts = [0., 0., 0.5, 10., 10., 0.8];
    let first = cache.get_stroke(1, &pts, "BALLPOINT", -1, 2., 1., pos2);
    let same = cache.get_stroke(1, &pts, "BALLPOINT", -1, 2., 1., |_, _| {
        panic!("Keine neue Geometrie ohne Eingabe")
    });
    assert!(std::sync::Arc::ptr_eq(&first[0], &same[0]));
    let changed = cache.get_stroke(2, &pts, "BALLPOINT", -1, 2., 1., pos2);
    assert!(!std::sync::Arc::ptr_eq(&first[0], &changed[0]));
    cache.clear();
    let next = cache.get_stroke(2, &pts, "BALLPOINT", -1, 2., 1., pos2);
    assert!(!std::sync::Arc::ptr_eq(&changed[0], &next[0]));
}

#[test]
fn live_smoothing_matches_the_finished_stroke_while_writing() {
    // Small wobbly handwriting (jitter around a loop), fed point by point like the pen does.
    let mut raw = Vec::new();
    for i in 0..120 {
        let t = i as f64 * 0.12;
        let jitter = if i % 2 == 0 { 0.35 } else { -0.35 };
        raw.extend([
            20.0 + 6.0 * t.cos() + jitter,
            20.0 + 6.0 * t.sin() - jitter,
            0.6,
        ]);
    }
    let mut cache = LiveMeshCache::default();
    let mut live = Vec::new();
    for n in 1..=120 {
        live = cache.get_smoothed_stroke(1, &raw[..n * 3], "BALLPOINT", -1, 1.5, 4., pos2, 1);
    }
    let mut smoothed = raw.clone();
    kritzel_core::stroke_tools::post_smooth(&mut smoothed, 1).unwrap();
    let finished = stroke_mesh(&smoothed, "BALLPOINT", -1, 1.5, 4., pos2);
    let area = |meshes: &[Mesh]| -> f32 {
        meshes
            .iter()
            .map(|m| {
                m.indices
                    .chunks(3)
                    .map(|t| {
                        let (a, b, c) = (
                            m.vertices[t[0] as usize].pos,
                            m.vertices[t[1] as usize].pos,
                            m.vertices[t[2] as usize].pos,
                        );
                        ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
                    })
                    .sum::<f32>()
            })
            .sum()
    };
    let live_meshes: Vec<Mesh> = live.iter().map(|m| (**m).clone()).collect();
    let (live_area, finished_area) = (area(&live_meshes), area(&[finished]));
    assert!(
        (live_area - finished_area).abs() / finished_area < 0.03,
        "live {live_area} vs finished {finished_area}"
    );
}

#[test]
fn core_geometry_matches_the_previous_renderer() {
    let mut pts = Vec::new();
    for i in 0..250 {
        let t = i as f64 * 0.19;
        pts.extend_from_slice(&[t.cos() * 80., t.sin() * 20., (t.sin() + 1.) / 2.]);
        // Fountain pen and pencil have pen effects (`ink_style`) since 2026-11-11 and deliberately differ.
        for pen in ["BALLPOINT", "FOUNTAIN", "PENCIL"] {
            let old = legacy_stroke_mesh(&pts, pen, -16777216, 3., 1.5, pos2);
            // Pen effects "Aus" (off) give exactly the previous result.
            let new = stroke_mesh_end(
                &pts,
                pen,
                -16777216,
                3.,
                1.5,
                pos2,
                0.35,
                kritzel_core::ink_geometry::FEATHER,
                kritzel_core::ink_style::StyleLevel::Off,
                true,
            );
            assert_eq!(old.indices, new.indices);
            assert_eq!(old.vertices.len(), new.vertices.len());
            for (old, new) in old.vertices.iter().zip(&new.vertices) {
                assert!(
                    old.pos.distance(new.pos) < 0.0001,
                    "{pen}: {:?} / {:?}",
                    old.pos,
                    new.pos
                );
                assert_eq!(old.color, new.color);
            }
        }
    }
}

#[test]
fn growing_stroke_keeps_prefix_meshes_and_has_no_extra_seam_triangles() {
    // The additional pens too (brush, calligraphy nib, colored pencil): their shape is causal, the stroke does not
    // jump.
    for pen in [
        "BALLPOINT",
        "FOUNTAIN",
        "PENCIL",
        "BRUSH",
        "CALLIGRAPHY",
        "CRAYON",
        "REAL_BALLPOINT",
    ] {
        growing_stroke_matches_the_finished_mesh(pen);
    }
}

/// Live stroke (including pen effects) and finished stroke produce the same triangles including color.
fn growing_stroke_matches_the_finished_mesh(pen: &str) {
    let mut cache = LiveMeshCache::default();
    let mut pts = Vec::new();
    let mut previous: Vec<Arc<Mesh>> = Vec::new();
    for i in 0..500 {
        let t = i as f64 * 0.2;
        pts.extend_from_slice(&[t * 5., t.sin() * 20., 0.3 + 0.5 * (t * 0.7).sin().abs()]);
        let chunks = cache.get_stroke(1, &pts, pen, -16777216, 2., 1., pos2);
        for (old, new) in previous
            .iter()
            .take(previous.len().saturating_sub(1))
            .zip(&chunks)
        {
            assert!(Arc::ptr_eq(old, new), "Stabiles Präfix wurde ersetzt");
        }
        let full = stroke_mesh_end(
            &pts,
            pen,
            -16777216,
            2.,
            1.,
            pos2,
            0.35,
            kritzel_core::ink_geometry::FEATHER,
            kritzel_core::ink_style::StyleLevel::Subtle,
            false,
        );
        assert_eq!(
            chunks.iter().map(|m| m.indices.len()).sum::<usize>(),
            full.indices.len()
        );
        let triangles = |mesh: &Mesh| {
            mesh.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|ids| {
                    ids.iter()
                        .map(|i| {
                            let v = mesh.vertices[*i as usize];
                            (v.pos.x.to_bits(), v.pos.y.to_bits(), v.color)
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let actual: Vec<_> = chunks.iter().flat_map(|mesh| triangles(mesh)).collect();
        let expected: std::collections::HashSet<_> = triangles(&full).into_iter().collect();
        // The order of the start cap changes when splitting; the triangles stay identical.
        for triangle in &actual {
            assert!(expected.contains(triangle));
        }
        previous = chunks;
    }
    assert!(previous.len() > 2);
}

#[test]
#[ignore = "Manueller CPU-Vergleich; kein Geräte-/Input-to-Photon-Test"]
fn benchmark_incremental_wet_geometry() {
    let mut points = Vec::new();
    for i in 0..2000 {
        let t = i as f64 * 0.13;
        points.extend_from_slice(&[t * 3., t.sin() * 30., 0.4 + 0.3 * t.cos()]);
    }
    let start = std::time::Instant::now();
    for end in (3..=points.len()).step_by(3) {
        std::hint::black_box(legacy_stroke_mesh(
            &points[..end],
            "BALLPOINT",
            -16777216,
            2.,
            1.,
            pos2,
        ));
    }
    let full = start.elapsed();
    let start = std::time::Instant::now();
    let mut cache = LiveMeshCache::default();
    for end in (3..=points.len()).step_by(3) {
        std::hint::black_box(cache.get_stroke(
            1,
            &points[..end],
            "BALLPOINT",
            -16777216,
            2.,
            1.,
            pos2,
        ));
    }
    eprintln!(
        "2000 aufeinanderfolgende Präfixe: vollständig={full:?}, inkrementell={:?}",
        start.elapsed()
    );
}
fn alpha_at(mesh: &Mesh, p: Pos2) -> f32 {
    let mut alpha = 0.;
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [
            mesh.vertices[triangle[0] as usize],
            mesh.vertices[triangle[1] as usize],
            mesh.vertices[triangle[2] as usize],
        ];
        let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
        let area = cross(b.pos - a.pos, c.pos - a.pos);
        if area.abs() < 1e-7 {
            continue;
        }
        let u = cross(b.pos - p, c.pos - p) / area;
        let v = cross(c.pos - p, a.pos - p) / area;
        let w = 1. - u - v;
        // No shared triangle edge: GPUs rasterize it for only one of the two triangles.
        if u > 1e-6 && v > 1e-6 && w > 1e-6 {
            let current =
                (u * a.color.a() as f32 + v * b.color.a() as f32 + w * c.color.a() as f32) / 255.;
            alpha = current + alpha * (1. - current);
        }
    }
    alpha
}
fn marker(points: &[f64]) -> Mesh {
    stroke_mesh(
        points,
        "HIGHLIGHTER",
        0xffffe600u32 as i32 as i64,
        18.,
        1.,
        pos2,
    )
}
fn picture(mesh: &Mesh, name: &str, origin: Pos2, size: (u32, u32)) {
    let Some(dir) = std::env::var_os("KRITZEL_MARKER_QA_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut image = image::RgbImage::new(size.0, size.1);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let alpha = alpha_at(
            mesh,
            pos2(x as f32 + 0.317 - origin.x, y as f32 + 0.193 - origin.y),
        );
        *pixel = image::Rgb([255, (255. - 25. * alpha) as u8, (255. * (1. - alpha)) as u8]);
    }
    image.save(dir.join(format!("{name}.png"))).unwrap();
}
#[test]
fn a_marker_line_has_one_opacity_at_both_caps_and_in_its_body() {
    let mesh = marker(&[0., 0., 0.5, 100., 0., 0.5]);
    picture(&mesh, "gerade", pos2(24., 28.), (150, 56));
    let expected = color(-1, "HIGHLIGHTER").a() as f32 / 255.;
    for p in [
        pos2(-3.7, 1.3),
        pos2(3.7, 1.3),
        pos2(50.3, 1.3),
        pos2(96.3, 1.3),
        pos2(103.7, 1.3),
    ] {
        let actual = alpha_at(&mesh, p);
        assert!(
            (actual - expected).abs() < 0.01,
            "Ungleichmässige Deckkraft bei {p:?}: {actual}, erwartet {expected}"
        );
    }
}
#[test]
fn repeated_stationary_samples_do_not_darkenen_a_marker_dot() {
    let single = marker(&[0., 0., 0.2]);
    let repeated = marker(&[0., 0., 0.2, 0., 0., 0.8, 0., 0., 0.4]);
    assert!((alpha_at(&single, pos2(1.7, 2.1)) - alpha_at(&repeated, pos2(1.7, 2.1))).abs() < 0.01);
}
#[test]
fn marker_curves_and_self_crossings_are_uniform_but_a_second_stroke_adds_ink() {
    let points: Vec<_> = (0..=32)
        .flat_map(|i| {
            let a = i as f64 / 32. * std::f64::consts::PI;
            [50. * a.cos(), 50. * a.sin(), 0.5]
        })
        .collect();
    let mesh = marker(&points);
    let expected = color(-1, "HIGHLIGHTER").a() as f32 / 255.;
    picture(&mesh, "kurve", pos2(70., 20.), (140, 92));
    for i in 1..30 {
        let a = (i as f32 + 0.173) / 32. * std::f32::consts::PI;
        let p = pos2(49.3 * a.cos(), 49.3 * a.sin());
        let actual = alpha_at(&mesh, p);
        assert!(
            (actual - expected).abs() < 0.015,
            "Kurve hat eine Überlappung/Lücke bei {p:?}: {actual}"
        );
    }
    // The same stroke crossing itself: as strong as everywhere else (user request, like Goodnotes).
    let crossing = marker(&[0., 0., 0.5, 100., 100., 0.5, 0., 100., 0.5, 100., 0., 0.5]);
    let at = alpha_at(&crossing, pos2(49.7, 47.3));
    assert!(
        (at - expected).abs() < 0.015,
        "Eigene Kreuzung darf nicht dichter werden: {at}, erwartet {expected}"
    );
    // A second stroke on top still intensifies the color.
    let first = marker(&[0., 0., 0.5, 100., 100., 0.5]);
    let second = marker(&[0., 100., 0.5, 100., 0., 0.5]);
    let both = 1.0
        - (1.0 - alpha_at(&first, pos2(49.7, 49.7))) * (1.0 - alpha_at(&second, pos2(49.7, 49.7)));
    assert!(
        both > expected + 0.1,
        "Zweiter Strich muss dichter werden: {both}"
    );
}
#[test]
fn a_closed_marker_loop_has_no_dark_join_and_the_prediction_join_has_no_extra_cap() {
    let circle: Vec<_> = (0..=64)
        .flat_map(|i| {
            let a = i as f64 / 64. * std::f64::consts::TAU;
            [50. * a.cos(), 50. * a.sin(), 0.5]
        })
        .collect();
    let mesh = marker(&circle);
    let expected = color(-1, "HIGHLIGHTER").a() as f32 / 255.;
    for i in 0..64 {
        let a = (i as f32 + 0.173) / 64. * std::f32::consts::TAU;
        let p = pos2(49.3 * a.cos(), 49.3 * a.sin());
        assert!((alpha_at(&mesh, p) - expected).abs() < 0.015);
    }
    let tail = [
        (pos2(100., 0.), 0.8),
        (pos2(110., 0.), 0.5),
        (pos2(120., 0.), 0.),
    ];
    let live = marker_mesh(&[0., 0., 0.5, 100., 0., 0.5], -1, 18., 1., pos2, &tail);
    for x in [93.7, 97.3, 99.7, 100.3, 103.7] {
        assert!(
            alpha_at(&live, pos2(x, 1.3)) <= expected + 0.01,
            "Vorhersage macht den Marker dichter"
        );
    }
}

#[test]
fn prediction_tip_starts_at_the_stroke_width_and_grows_only_slightly() {
    let points: Vec<_> = (0..=6).map(|i| (pos2(i as f32 * 10., 0.), 1.)).collect();
    let mesh = tail_mesh(&points, 2., Color32::BLACK);
    let half_width = |x: f32| {
        mesh.vertices
            .iter()
            .filter(|v| (v.pos.x - x).abs() < 0.01 && v.color.a() == 255)
            .map(|v| v.pos.y.abs())
            .fold(0., f32::max)
    };
    assert!((half_width(0.) - 2.).abs() < 0.01, "{}", half_width(0.));
    let tip = half_width(50.);
    assert!(tip > 2.25 && tip < 2.5, "{tip}");
}

/// Example notebook `claude/beispiele/stift-effekte/Beispiel Stift-Effekte.kritzel`: lines and loops with all pens,
/// slow and fast, light and firm pressure. The level (Aus/Dezent/Kräftig: off/subtle/strong) is in the settings.
/// Generate: `cargo test -p kritzel-desktop --lib example_notebook_ink_style -- --ignored`.
#[test]
#[ignore = "schreibt das Beispielheft ins Repository"]
fn example_notebook_ink_style() {
    use kritzel_core::archive::KritzelFile;
    use kritzel_core::model::{Element, Stroke};
    let label = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "x", "id": id, "text": text, "x": x, "y": y, "size": size, "c": -14935012
        }))
        .unwrap()
    };
    let stroke = |id: String, pen: &str, w: f64, p: Vec<f64>| {
        Element::Stroke(Stroke {
            id,
            pen: pen.into(),
            c: -16777216,
            w,
            p,
            d: None,
            extra: Default::default(),
        })
    };
    let mut elements = vec![
        label(
            "t",
            "Stift-Effekte: Einstellungen › Stifteffekte (Aus / Dezent / Kräftig)",
            40.0,
            40.0,
            14.0,
        ),
        label(
            "h",
            "Füller: langsam breiter, schnell schlanker. Bleistift: Körnung, bei leichtem Druck stärker.",
            40.0,
            62.0,
            10.0,
        ),
    ];
    for (row, (pen, name, w)) in [
        ("BALLPOINT", "Kugelschreiber (bleibt glatt)", 2.0),
        ("FOUNTAIN", "Füller", 3.0),
        ("PENCIL", "Bleistift", 3.0),
        ("HIGHLIGHTER", "Textmarker (bleibt glatt)", 14.0),
    ]
    .into_iter()
    .enumerate()
    {
        let y0 = 130.0 + row as f64 * 170.0;
        elements.push(label(&format!("n{row}"), name, 40.0, y0 - 40.0, 11.0));
        // Wavy line: slow and light on the left, fast in the middle, slow and firm on the right.
        let mut p = Vec::new();
        let mut x = 40.0;
        for i in 0..260 {
            let t = f64::from(i) / 259.0;
            let step = if t < 0.35 {
                0.9
            } else if t < 0.65 {
                4.5
            } else {
                0.9
            };
            x += step;
            let pressure = if t < 0.35 {
                0.25
            } else if t < 0.65 {
                0.5
            } else {
                0.9
            };
            p.extend([x, y0 + (f64::from(i) * 0.09).sin() * 28.0, pressure]);
        }
        elements.push(stroke(format!("w{row}"), pen, w, p));
        // Loops like cursive handwriting.
        let mut p = Vec::new();
        for i in 0..200 {
            let t = f64::from(i) * 0.16;
            p.extend([
                60.0 + t * 12.0 + t.cos() * 12.0,
                y0 + 70.0 + t.sin() * 14.0,
                0.5 + 0.4 * (t * 0.5).sin(),
            ]);
        }
        elements.push(stroke(format!("l{row}"), pen, w, p));
    }
    let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "beispielstifteffekte", "title": "Beispiel Stift-Effekte", "created": 1, "modified": 1,
        "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
    }))
    .unwrap();
    let mut file = KritzelFile::new(meta);
    file.pages.get_mut("p1").unwrap().elements = elements;
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/stift-effekte");
    std::fs::create_dir_all(&dir).unwrap();
    crate::host::save_notebook(&file, &dir.join("Beispiel Stift-Effekte.kritzel")).unwrap();
}

/// Windowless visual check: thick cursive in fountain pen, Aus and Dezent (set `KRITZEL_MARKER_QA_DIR`).
#[test]
#[ignore = "schreibt Bilder in KRITZEL_MARKER_QA_DIR"]
fn hand_writing_snapshot() {
    // "mm" with a loop, pressure noisy like a real pen (deterministic).
    let mut pts = Vec::new();
    let mut noise = 12345u32;
    for i in 0..220 {
        let t = i as f64 * 0.11;
        noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let jitter = (noise >> 24) as f64 / 255.0 - 0.5;
        let p = (0.55 + 0.25 * (t * 0.8).sin() + 0.35 * jitter).clamp(0.02, 1.0);
        pts.extend_from_slice(&[
            10. + t * 9. + (t * 3.).sin() * 6.,
            40. + (t * 3.).cos() * 14.,
            p,
        ]);
    }
    for pen in ["FOUNTAIN", "PENCIL"] {
        for style in ["off", "subtle", "strong"] {
            kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::from_setting(
                style,
            ));
            let mesh = stroke_mesh(&pts, pen, -16777216, 3., 3., |x, y| pos2(x * 3., y * 3.));
            picture(
                &mesh,
                &format!("{}-{style}", pen.to_lowercase()),
                pos2(0., 0.),
                (700, 240),
            );
        }
    }
    kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::Subtle);
    // Additional pens: the shape belongs to the pen, one version is enough.
    for pen in ["BRUSH", "CALLIGRAPHY", "CRAYON", "REAL_BALLPOINT"] {
        let mesh = stroke_mesh(&pts, pen, -16777216, 3., 3., |x, y| pos2(x * 3., y * 3.));
        picture(&mesh, &pen.to_lowercase(), pos2(0., 0.), (700, 240));
    }
}

/// Example notebook `claude/beispiele/echter-kugelschreiber/Beispiel Echter Kugelschreiber.kritzel`:
/// direct comparison of classic smooth ballpoint vs. true ballpoint (`REAL_BALLPOINT`) with light/firm pressure,
/// fast underlines, sharp corners, and cursive loops.
/// Generate: `cargo test -p kritzel-desktop --lib example_notebook_real_ballpoint -- --ignored`.
#[test]
#[ignore = "writes the example notebook into the repository"]
fn example_notebook_real_ballpoint() {
    use kritzel_core::archive::KritzelFile;
    use kritzel_core::model::{Element, Stroke};
    let label = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "x", "id": id, "text": text, "x": x, "y": y, "size": size, "c": -14935012
        }))
        .unwrap()
    };
    let stroke = |id: String, pen: &str, c: i64, w: f64, p: Vec<f64>| {
        Element::Stroke(Stroke {
            id,
            pen: pen.into(),
            c,
            w,
            p,
            d: None,
            extra: Default::default(),
        })
    };
    let red = i64::from(0xffd3_2f2fu32 as i32);
    let blue = i64::from(0xff15_65c0u32 as i32);
    let mut elements = vec![
        label(
            "t",
            "Echter Kugelschreiber: Vergleich mit glattem Kugelschreiber",
            40.0,
            40.0,
            14.0,
        ),
        label(
            "h",
            "Oben: Kugelschreiber (unverändert glatt). Unten: Kugelschreiber (echt) mit Druckgefühl, feinem Ansatz/Auslauf und Mikro-Aussetzern.",
            40.0,
            62.0,
            10.0,
        ),
    ];
    for (row, (pen, name, color)) in [
        ("BALLPOINT", "Kugelschreiber (bisher, bleibt glatt)", red),
        (
            "REAL_BALLPOINT",
            "Kugelschreiber (echt): fein, Druckdynamik, Ansatz/Auslauf, Mikro-Aussetzer",
            red,
        ),
        (
            "REAL_BALLPOINT",
            "Kugelschreiber (echt) in Blau: schnelle Striche und scharfe Ecken",
            blue,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y0 = 135.0 + row as f64 * 225.0;
        elements.push(label(&format!("n{row}"), name, 40.0, y0 - 38.0, 11.0));
        // 1) Cursive-like loops with natural pressure swells and light upstrokes.
        let mut p = Vec::new();
        for i in 0..240 {
            let t = f64::from(i) * 0.14;
            let end_ramp = (f64::from(i) / 14.0).min(1.0) * (f64::from(239 - i) / 14.0).min(1.0);
            let pressure =
                (0.18 + 0.72 * ((t * 0.85).sin() * 0.5 + 0.5) * end_ramp).clamp(0.05, 1.0);
            p.extend([
                44.0 + t * 14.0 + (t * 1.9).cos() * 7.0,
                y0 + 18.0 + (t * 1.9).sin() * 14.0,
                pressure,
            ]);
        }
        elements.push(stroke(format!("c{row}"), pen, color, 1.5, p));
        // 2) Fast underline flick with light pressure (shows micro-skips & exit taper).
        let mut u = Vec::new();
        for i in 0..90 {
            let t = f64::from(i) / 89.0;
            let pressure = (0.55 * (1.0 - 0.65 * t) + 0.1 * (t * 10.0).sin()).clamp(0.08, 0.8);
            u.extend([
                44.0 + t * 390.0,
                y0 + 58.0 - t * 10.0 + (t * 5.0).sin() * 1.8,
                pressure,
            ]);
        }
        elements.push(stroke(format!("u{row}"), pen, color, 1.5, u));
        // 3) Sharp zigzag / checkmark corners with deliberate downstrokes and quick lifts.
        let mut z = Vec::new();
        let corners = [
            (44.0, y0 + 100.0),
            (92.0, y0 + 132.0),
            (156.0, y0 + 86.0),
            (215.0, y0 + 132.0),
            (295.0, y0 + 88.0),
            (370.0, y0 + 122.0),
            (455.0, y0 + 84.0),
        ];
        for seg in corners.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let steps = 22;
            for k in 0..steps {
                let t = f64::from(k) / f64::from(steps);
                let pressure = if b.1 > a.1 { 0.78 } else { 0.28 };
                z.extend([a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, pressure]);
            }
        }
        let last = *corners.last().unwrap();
        z.extend([last.0, last.1, 0.08]);
        elements.push(stroke(format!("z{row}"), pen, color, 1.5, z));
    }
    let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "beispielevkuli", "title": "Beispiel Echter Kugelschreiber", "created": 1, "modified": 1,
        "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
    }))
    .unwrap();
    let mut file = KritzelFile::new(meta);
    file.pages.get_mut("p1").unwrap().elements = elements;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../claude/beispiele/echter-kugelschreiber");
    std::fs::create_dir_all(&dir).unwrap();
    crate::host::save_notebook(&file, &dir.join("Beispiel Echter Kugelschreiber.kritzel")).unwrap();
}

/// Visual comparison PNG (`real-ballpoint-compare.png` in `KRITZEL_MARKER_QA_DIR`):
/// top = classic smooth BALLPOINT, middle = REAL_BALLPOINT (Subtle), bottom = REAL_BALLPOINT (Strong).
#[test]
#[ignore = "writes comparison PNG into KRITZEL_MARKER_QA_DIR"]
fn real_ballpoint_visual_check() {
    let red = i64::from(0xffd3_2f2fu32 as i32);
    let mut combined = Mesh::default();
    let push_mesh = |dst: &mut Mesh, m: Mesh| {
        let offset = dst.vertices.len() as u32;
        dst.vertices.extend(m.vertices);
        dst.indices.extend(m.indices.iter().map(|i| i + offset));
    };
    let zoom = 2.0f32;
    for (row, (pen, level)) in [
        ("BALLPOINT", kritzel_core::ink_style::StyleLevel::Subtle),
        (
            "REAL_BALLPOINT",
            kritzel_core::ink_style::StyleLevel::Subtle,
        ),
        (
            "REAL_BALLPOINT",
            kritzel_core::ink_style::StyleLevel::Strong,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        kritzel_core::ink_style::set_level(level);
        let y0 = 28.0 + row as f64 * 82.0;
        let mut p = Vec::new();
        for i in 0..180 {
            let t = f64::from(i) * 0.14;
            let ramp = (f64::from(i) / 10.0).min(1.0) * (f64::from(179 - i) / 10.0).min(1.0);
            let pressure = (0.14 + 0.78 * ((t * 0.9).sin() * 0.5 + 0.5) * ramp).clamp(0.04, 1.0);
            p.extend([
                18.0 + t * 11.5 + (t * 2.0).cos() * 5.0,
                y0 + (t * 2.0).sin() * 10.0,
                pressure,
            ]);
        }
        push_mesh(
            &mut combined,
            stroke_mesh(&p, pen, red, 1.4, zoom, |x, y| pos2(x * zoom, y * zoom)),
        );
        let mut u = Vec::new();
        for i in 0..65 {
            let t = f64::from(i) / 64.0;
            let pressure = (0.52 * (1.0 - 0.72 * t)).clamp(0.06, 0.7);
            u.extend([18.0 + t * 290.0, y0 + 24.0 - t * 7.0, pressure]);
        }
        push_mesh(
            &mut combined,
            stroke_mesh(&u, pen, red, 1.4, zoom, |x, y| pos2(x * zoom, y * zoom)),
        );
        let mut z = Vec::new();
        let pts_c = [
            (18.0, y0 + 42.0),
            (60.0, y0 + 56.0),
            (115.0, y0 + 36.0),
            (170.0, y0 + 58.0),
            (245.0, y0 + 35.0),
            (310.0, y0 + 50.0),
        ];
        for w in pts_c.windows(2) {
            for k in 0..16 {
                let t = f64::from(k) / 16.0;
                let pressure = if w[1].1 > w[0].1 { 0.80 } else { 0.24 };
                z.extend([
                    w[0].0 + (w[1].0 - w[0].0) * t,
                    w[0].1 + (w[1].1 - w[0].1) * t,
                    pressure,
                ]);
            }
        }
        let last = *pts_c.last().unwrap();
        z.extend([last.0, last.1, 0.05]);
        push_mesh(
            &mut combined,
            stroke_mesh(&z, pen, red, 1.4, zoom, |x, y| pos2(x * zoom, y * zoom)),
        );
    }
    kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::Subtle);
    picture(
        &combined,
        "real-ballpoint-compare",
        pos2(0.0, 0.0),
        (680, 560),
    );
}

/// Real strokes of a notebook (`KRITZEL_QA_FILE`) with metrics and an image per level in `KRITZEL_MARKER_QA_DIR`.
#[test]
#[ignore = "liest ein echtes Heft"]
fn real_notebook_snapshot() {
    use kritzel_core::archive::KritzelFile;
    use kritzel_core::model::Element;
    let path = std::env::var("KRITZEL_QA_FILE").unwrap();
    let file = KritzelFile::read(&std::fs::read(path).unwrap()).unwrap();
    for (id, page) in &file.pages {
        let strokes: Vec<_> = page
            .elements
            .iter()
            .filter_map(|e| {
                if let Element::Stroke(s) = e {
                    Some(s)
                } else {
                    None
                }
            })
            .collect();
        if strokes.is_empty() {
            continue;
        }
        let mut pens = std::collections::BTreeMap::<String, usize>::new();
        for s in &strokes {
            *pens.entry(s.pen.clone()).or_default() += 1;
        }
        eprintln!("Seite {id}: {} Striche, Stifte {pens:?}", strokes.len());
        let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let mut all = Vec::new();
        for s in strokes.iter().filter(|s| s.p.len() >= 30).take(60) {
            let raw = s.p.as_chunks::<3>().0;
            let ps: Vec<f64> = raw.iter().map(|p| p[2]).collect();
            let gaps: Vec<f64> = raw
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .collect();
            let jump: f64 =
                ps.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / ps.len() as f64;
            eprintln!(
                "  {} n={} w={} Druck min {:.2} max {:.2} Sprung/Punkt {:.3} Abstand mittel {:.2} max {:.1}",
                s.pen,
                raw.len(),
                s.w,
                ps.iter().cloned().fold(9., f64::min),
                ps.iter().cloned().fold(0., f64::max),
                jump,
                gaps.iter().sum::<f64>() / gaps.len() as f64,
                gaps.iter().cloned().fold(0., f64::max)
            );
            for p in raw {
                minx = minx.min(p[0]);
                miny = miny.min(p[1]);
                maxx = maxx.max(p[0]);
                maxy = maxy.max(p[1]);
            }
            all.push(*s);
        }
        if all.is_empty() {
            continue;
        }
        let zoom = (900.0 / (maxx - minx).max(1.0)).min(4.0) as f32;
        let size = (
            ((maxx - minx) as f32 * zoom) as u32 + 40,
            ((maxy - miny) as f32 * zoom) as u32 + 40,
        );
        for style in ["off", "subtle"] {
            kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::from_setting(
                style,
            ));
            let mut mesh = Mesh::default();
            for s in &all {
                let wide: f64 = std::env::var("KRITZEL_QA_WIDTH")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(s.w);
                let m = stroke_mesh(&s.p, &s.pen, s.c, wide, zoom, |x, y| {
                    pos2(
                        (x - minx as f32) * zoom + 20.,
                        (y - miny as f32) * zoom + 20.,
                    )
                });
                let o = mesh.vertices.len() as u32;
                mesh.vertices.extend(m.vertices);
                mesh.indices.extend(m.indices.iter().map(|i| i + o));
            }
            picture(
                &mesh,
                &format!(
                    "echt-{id}-{style}-w{}",
                    std::env::var("KRITZEL_QA_WIDTH").unwrap_or_default()
                ),
                pos2(0., 0.),
                size,
            );
        }
        break;
    }
    kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::Subtle);
}
