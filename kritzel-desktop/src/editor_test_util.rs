//! Shared helpers for editor tests with real egui events and pen points (tests only).

use super::{Editor, Tool};
use crate::pen::{Phase, Sample, Source};
use crate::theme::Theme;
use eframe::egui::{self, Rect, vec2};
use kritzel_core::{DocMeta, KritzelFile};
use serde_json::json;

/// Notebook with `pages` pages (600 × 800), without elements; tool chosen, with fitting on the first frame.
pub(super) fn editor_pages(pages: usize, tool: Tool) -> Editor {
    let pages: Vec<_> = (1..=pages)
        .map(|i| json!({"id": format!("p{i}"), "w": 600, "h": 800, "tpl": "BLANK"}))
        .collect();
    let meta: DocMeta =
        serde_json::from_value(json!({ "id": "test", "title": "Test", "pages": pages })).unwrap();
    let mut ed = Editor::new(KritzelFile::new(meta), None);
    ed.select_tool(tool);
    ed
}

/// Notebook with one page (600 × 800) and these elements; tool chosen, without fitting.
pub(super) fn editor_with(elements: serde_json::Value, tool: Tool) -> Editor {
    let meta: DocMeta = serde_json::from_value(json!({
        "id": "test", "title": "Test", "pages": [{"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"}]
    }))
    .unwrap();
    let mut file = KritzelFile::new(meta);
    file.pages.get_mut("p1").unwrap().elements = serde_json::from_value(elements).unwrap();
    let mut ed = Editor::new(file, None);
    ed.select_tool(tool);
    ed.fit_pending = false;
    ed
}

/// One frame: keyboard shortcut, then the canvas with these events and pen points.
pub(super) fn frame_with(
    ed: &mut Editor,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    samples: Vec<Sample>,
) -> egui::FullOutput {
    frame_at(ed, ctx, None, events, samples)
}

/// Like [`frame_with`] at a given time in milliseconds (timers such as shape on hold).
pub(super) fn frame_at(
    ed: &mut Editor,
    ctx: &egui::Context,
    now_ms: Option<u64>,
    events: Vec<egui::Event>,
    samples: Vec<Sample>,
) -> egui::FullOutput {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
            time: now_ms.map(|t| t as f64 / 1000.0),
            events,
            ..Default::default()
        },
        |ui| {
            ed.shortcuts(ui.ctx());
            ed.canvas(
                ui,
                &Theme::LIGHT,
                &crate::pen::PenFrame {
                    samples: samples.clone(),
                    near: false,
                },
                false,
                true,
            );
        },
    );
    out.textures_delta.clear();
    out
}

pub(super) fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Finger point (touch) with device time in ms.
pub(super) fn touch(phase: Phase, pos: egui::Pos2, t_ms: f64) -> Sample {
    Sample {
        time_ms: Some(t_ms),
        src: Source::Touch,
        phase,
        pos,
        pressure: 0.5,
        captured_at: None,
    }
}

/// Pen point at a screen position.
pub(super) fn pen(phase: Phase, pos: egui::Pos2) -> Sample {
    Sample {
        time_ms: None,
        src: Source::Stift,
        phase,
        pos,
        pressure: 0.5,
        captured_at: None,
    }
}
