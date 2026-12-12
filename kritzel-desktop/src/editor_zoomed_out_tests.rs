//! Visual check of pages far zoomed out and of the page sidebar: dense handwriting must not turn into dark blobs, and
//! the dots of a dot paper must not form a pattern of clusters (bug report 2026-12-11).
//!
//! `cargo test -p kritzel-desktop --lib zoomed_out_snapshot -- --ignored`, images `target/onenote-qa/weit-weg-*.png`.

use super::{Editor, Tool};
use crate::icons::Icons;
use crate::pen::PenFrame;
use crate::theme::Theme;
use eframe::egui;
use kritzel_core::{DocMeta, KritzelFile};
use serde_json::json;

/// Synthetic handwriting: lines of small loopy letters in three colors, plus boxes around blocks, like a dense
/// summary sheet. Deterministic, no recordings.
fn handwriting(width: f64, height: f64) -> serde_json::Value {
    let mut elements = Vec::new();
    let colors = [
        0xFF_10_10_10_u32 as i32,
        0xFF_1E_4F_D8_u32 as i32,
        0xFF_D8_2A_1E_u32 as i32,
    ];
    let mut y = 40.0;
    let mut line = 0;
    while y < height - 40.0 {
        let mut x = 30.0;
        let mut word = 0;
        while x < width - 60.0 {
            let letters = 3 + (word * 7 + line * 3) % 6;
            let mut p = Vec::new();
            for k in 0..letters * 12 {
                let t = k as f64 / 12.0;
                let phase = t * std::f64::consts::TAU;
                p.extend([
                    x + t * 6.0 + 2.5 * phase.cos(),
                    y - 4.0 - 4.0 * phase.sin() + ((k % 5) as f64 - 2.0) * 0.3,
                    0.5 + 0.3 * (phase * 0.5).sin().abs(),
                ]);
            }
            elements.push(json!({
                "t": "s", "id": format!("w{line}-{word}"), "pen": "BALLPOINT",
                "c": colors[(word + line) % 7 / 5], "w": 1.5, "p": p,
            }));
            x += letters as f64 * 6.0 + 9.0;
            word += 1;
        }
        y += 16.0;
        line += 1;
        if line % 9 == 0 {
            // A box around the last block, drawn by hand.
            let top = y - 9.0 * 16.0 - 6.0;
            let corners = [
                [24.0, top],
                [width - 24.0, top],
                [width - 24.0, y - 10.0],
                [24.0, y - 10.0],
                [24.0, top],
            ];
            let mut p = Vec::new();
            for c in corners {
                p.extend([c[0], c[1], 0.6]);
            }
            elements.push(json!({
                "t": "s", "id": format!("box{line}"), "pen": "BALLPOINT", "c": colors[0], "w": 1.5, "p": p,
            }));
            y += 8.0;
        }
    }
    serde_json::Value::Array(elements)
}

fn notebook() -> Editor {
    let (w, h) = (595.0, 842.0);
    let pages: Vec<_> = (1..=3)
        .map(|i| json!({"id": format!("p{i}"), "w": w, "h": h, "tpl": "DOTS", "sp": 17.0}))
        .collect();
    let meta: DocMeta =
        serde_json::from_value(json!({ "id": "test", "title": "Test", "pages": pages })).unwrap();
    let mut file = KritzelFile::new(meta);
    for id in ["p1", "p2"] {
        file.pages.get_mut(id).unwrap().elements =
            serde_json::from_value(handwriting(w, h)).unwrap();
    }
    let mut ed = Editor::new(file, None);
    ed.select_tool(Tool::Hand);
    ed
}

fn snapshot(zoom: f32, name: &str) {
    use crate::qa_render;
    let mut ed = notebook();
    ed.one_note_layout = false;
    let th = Theme::LIGHT;
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    th.apply(&ctx);
    let mut icons = Icons::default();
    let mut output = None;
    for frame in 0..4 {
        if let Some(out) = output.as_mut() {
            qa_render::upload(out);
        }
        if frame == 1 {
            ed.fit_pending = false;
            ed.zoom = zoom;
            ed.offset = egui::vec2(260.0, 20.0);
        }
        output = Some(ctx.run_ui(qa_render::input(1024.0, 640.0, frame), |ui| {
            ed.editor_ui(
                ui,
                &th,
                &mut icons,
                &PenFrame {
                    samples: vec![],
                    near: false,
                },
                false,
            );
        }));
    }
    qa_render::save(&ctx, output.unwrap(), 1024.0, 640.0, name);
    // Close-ups at full pixel size: the page and the sidebar.
    let path = qa_render::dir().join(format!("{name}.png"));
    let image = image::open(&path).unwrap();
    image
        .crop_imm(520, 150, 420, 460)
        .save(qa_render::dir().join(format!("{name}-seite.png")))
        .unwrap();
    image
        .crop_imm(180, 290, 170, 820)
        .save(qa_render::dir().join(format!("{name}-leiste.png")))
        .unwrap();
}

#[test]
#[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
fn zoomed_out_snapshot() {
    snapshot(0.26, "weit-weg-26");
    snapshot(0.5, "weit-weg-50");
    snapshot(1.0, "weit-weg-100");
}

/// Hovering pen over handwriting in each marker style, with and without the tool icon (user wish 2026-12-12: only
/// the dot). `cargo test -p kritzel-desktop --lib hover_style_snapshots -- --ignored`, images
/// `target/onenote-qa/schweben-*.png`.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
fn hover_style_snapshots() {
    use super::HoverStyle;
    use crate::qa_render;
    for (style, icon, name) in [
        (HoverStyle::Ring, false, "schweben-ring"),
        (HoverStyle::Dot, false, "schweben-punkt"),
        (HoverStyle::Cross, false, "schweben-fadenkreuz"),
        (HoverStyle::Ring, true, "schweben-ring-symbol"),
    ] {
        let mut ed = notebook();
        ed.one_note_layout = false;
        ed.select_tool(Tool::Pen("FOUNTAIN"));
        ed.hover_style = style;
        ed.hover_marker = icon;
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut icons = Icons::default();
        let mut output = None;
        let tip = egui::pos2(520.0, 300.0);
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            if frame == 1 {
                ed.fit_pending = false;
                ed.zoom = 1.5;
                ed.offset = egui::vec2(220.0, -40.0);
            }
            ctx.data_mut(|d| {
                d.insert_temp(
                    egui::Id::unique("kritzel_pen_hover"),
                    (tip, f64::from(frame) * 0.25),
                )
            });
            output = Some(ctx.run_ui(qa_render::input(1024.0, 640.0, frame), |ui| {
                ed.editor_ui(
                    ui,
                    &th,
                    &mut icons,
                    &PenFrame {
                        samples: vec![],
                        near: true,
                    },
                    false,
                );
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1024.0, 640.0, name);
        let path = qa_render::dir().join(format!("{name}.png"));
        image::open(&path)
            .unwrap()
            .crop_imm(840, 400, 400, 400)
            .save(qa_render::dir().join(format!("{name}-nah.png")))
            .unwrap();
    }
}

/// The pill "Seiten untereinander scrollen" above "Neue Seite" right after adding a page in the flip view.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
fn scroll_hint_snapshot() {
    use crate::qa_render;
    let mut ed = notebook();
    ed.one_note_layout = false;
    ed.scroll_pages = false;
    ed.page = ed.file.meta.pages.len() - 1;
    ed.scroll_hint_since = Some(web_time::Instant::now());
    let th = Theme::LIGHT;
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    th.apply(&ctx);
    let mut icons = Icons::default();
    let mut output = None;
    for frame in 0..4 {
        if let Some(out) = output.as_mut() {
            qa_render::upload(out);
        }
        if frame == 1 {
            ed.fit_pending = false;
            ed.zoom = 0.6;
            ed.offset = egui::vec2(300.0, 20.0);
        }
        output = Some(ctx.run_ui(qa_render::input(1024.0, 640.0, frame), |ui| {
            ed.editor_ui(
                ui,
                &th,
                &mut icons,
                &PenFrame {
                    samples: vec![],
                    near: false,
                },
                false,
            );
        }));
    }
    qa_render::save(&ctx, output.unwrap(), 1024.0, 640.0, "scroll-hinweis");
}
