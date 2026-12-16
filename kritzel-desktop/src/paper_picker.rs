//! Paper picker like in GoodNotes: thumbnails of all templates in groups, paper color and spacing. The thumbnails
//! are drawn by the same code as the page (`render::background`), the pattern comes from `kritzel_core::paper`.
//! Shared by "Seitenhintergrund" (page background) (classic and OneNote view) and "Neues Notizbuch" (new notebook).

use crate::render;
use crate::theme::{Theme, W, font};
use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use kritzel_core::paper::{self, PT_PER_MM};

/// Page formats in points, as in the legacy Android app's "Neues Notizbuch" dialog.
pub const FORMATS: [(&str, f64, f64); 6] = [
    ("A4 hoch", 595.0, 842.0),
    ("A4 quer", 842.0, 595.0),
    ("A5 hoch", 420.0, 595.0),
    ("A5 quer", 595.0, 420.0),
    ("Letter hoch", 612.0, 792.0),
    ("Letter quer", 792.0, 612.0),
];

/// Name of a format: from [`FORMATS`] (to within 2 pt), otherwise width × height in mm.
pub fn format_name(w: f64, h: f64) -> String {
    FORMATS
        .iter()
        .find(|(_, fw, fh)| (fw - w).abs() < 2.0 && (fh - h).abs() < 2.0)
        .map_or_else(
            || format!("{:.0} × {:.0} mm", w / PT_PER_MM, h / PT_PER_MM),
            |(name, _, _)| (*name).to_owned(),
        )
}

/// What is chosen: template, spacing in mm (0 = template default) and paper color (`None` = white).
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub tpl: String,
    pub mm: f64,
    pub paper: Option<u32>,
}

impl Choice {
    /// Spacing in points for `sp` (0 = default).
    pub fn spacing_pt(&self) -> f64 {
        if self.mm > 0.0 && self.tpl != "BLANK" {
            self.mm * PT_PER_MM
        } else {
            0.0
        }
    }

    /// Selection for an existing page.
    pub fn of(page: &kritzel_core::model::PageRef) -> Self {
        let sp = kritzel_core::page_template::spacing(page);
        Choice {
            tpl: if paper::known(&page.tpl) {
                page.tpl.clone()
            } else {
                "BLANK".into()
            },
            mm: if sp > 0.0 { sp / PT_PER_MM } else { 0.0 },
            paper: kritzel_core::page_template::paper(page),
        }
    }
}

/// Thumbnail size: larger on the tablet (finger target well above 48 dp).
fn tile_width() -> f32 {
    if cfg!(target_os = "android") {
        104.0
    } else {
        84.0
    }
}

/// Draw the picker. `size` is the page size in points (for preview and page-dependent templates).
/// Returns `true` if something changed.
pub fn show(ui: &mut Ui, th: &Theme, choice: &mut Choice, size: [f32; 2], max_height: f32) -> bool {
    let before = choice.clone();
    section(ui, th, "Papierfarbe");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (color, name) in kritzel_core::endless::PAPER_COLORS {
            let on = choice.paper.unwrap_or(0xFF_FFFF) == color;
            if swatch(ui, th, color, on)
                .on_hover_text(crate::i18n::tx(name))
                .clicked()
            {
                choice.paper = (color != 0xFF_FFFF).then_some(color);
            }
        }
    });
    ui.add_space(10.0);
    crate::wheel_scroll::vertical(
        ui,
        "paper_picker",
        egui::ScrollArea::vertical()
            .id_salt("paper_picker_tiles")
            .max_height(max_height)
            .auto_shrink([false, true]),
        |ui| {
            for group in paper::GROUPS {
                section(ui, th, group);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                    for style in paper::styles().filter(|s| s.group == group) {
                        if tile(ui, th, choice, style, size) {
                            if choice.tpl != style.id {
                                choice.mm = 0.0;
                                // The blueprint brings its blue paper onto white; the picked color is kept
                                // when leaving it, as the swatches above and the tiles show.
                                choice.paper = picked_paper(style.id, &choice.tpl, choice.paper);
                            }
                            choice.tpl = style.id.to_owned();
                        }
                    }
                });
                ui.add_space(8.0);
            }
        },
    );
    spacing_row(ui, th, choice, size);
    *choice != before
}

fn section(ui: &mut Ui, th: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(crate::i18n::tx(text))
            .font(font(13.0, W::Semi))
            .color(th.muted),
    );
    ui.add_space(4.0);
}

fn swatch(ui: &mut Ui, th: &Theme, color: u32, on: bool) -> egui::Response {
    let d = if cfg!(target_os = "android") {
        40.0
    } else {
        28.0
    };
    let (rect, response) = ui.allocate_exact_size(vec2(d, d), Sense::click());
    let p = ui.painter();
    let fill = Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
    p.circle_filled(rect.center(), d / 2.0 - 3.0, fill);
    p.circle_stroke(
        rect.center(),
        d / 2.0 - 3.0,
        Stroke::new(1.0, Color32::from_gray(128).gamma_multiply(0.7)),
    );
    if on {
        p.circle_stroke(rect.center(), d / 2.0 - 0.5, Stroke::new(2.0, th.acc));
    }
    response
}

/// Paper after picking `tpl` in the picker: the blueprint brings its blue onto white paper, every other choice keeps
/// the color shown in the swatches (leaving the blueprint does not turn the paper white behind the user's back).
fn picked_paper(tpl: &str, before: &str, paper: Option<u32>) -> Option<u32> {
    if tpl == "BLUEPRINT" {
        paper::paper_for_template(tpl, before, paper)
    } else {
        paper
    }
}

/// A thumbnail with a name. The chosen template shows the chosen spacing, the others their default.
fn tile(ui: &mut Ui, th: &Theme, choice: &Choice, style: &paper::Style, size: [f32; 2]) -> bool {
    let on = choice.tpl == style.id;
    let bg = render::Background {
        tpl: style.id,
        spacing: if on { choice.spacing_pt() as f32 } else { 0.0 },
        size,
        // The blueprint's tile shows the paper it would bring; the others show the picked color.
        paper: if on {
            choice.paper
        } else {
            picked_paper(style.id, &choice.tpl, choice.paper)
        },
    };
    sheet(ui, th, &bg, style.label, on, tile_width(), 12.0)
        .on_hover_text(crate::i18n::tx(style.label))
        .clicked()
}

/// Sheet with a preview of background `bg` and the name below, `width` wide, aspect ratio like `bg.size`.
/// Shared by the template picker and the sidebar's "+" menu.
pub fn sheet(
    ui: &mut Ui,
    th: &Theme,
    bg: &render::Background,
    label: &str,
    on: bool,
    width: f32,
    text_size: f32,
) -> egui::Response {
    let w = width;
    let aspect = (bg.size[1] / bg.size[0].max(1.0)).clamp(0.5, 1.6);
    let h = w * aspect;
    let (rect, response) = ui.allocate_exact_size(vec2(w, h + text_size + 10.0), Sense::click());
    let sheet = egui::Rect::from_min_size(rect.min, vec2(w, h));
    let p = ui.painter().with_clip_rect(sheet.intersect(ui.clip_rect()));
    let fill = bg.paper.map_or(Color32::WHITE, |c| {
        Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
    });
    p.rect_filled(sheet, CornerRadius::same(4), fill);
    let z = w / bg.size[0].max(1.0);
    let o = sheet.min;
    let to_s = move |x: f32, y: f32| pos2(o.x + x * z, o.y + y * z);
    let to_p = move |q: egui::Pos2| ((q.x - o.x) / z, (q.y - o.y) / z);
    render::background_sample(&p, bg, sheet, z, &to_s, &to_p);
    let frame = if on {
        Stroke::new(2.5, th.acc)
    } else if response.hovered() {
        Stroke::new(1.0, th.muted)
    } else {
        Stroke::new(1.0, th.line2)
    };
    ui.painter()
        .rect_stroke(sheet, CornerRadius::same(4), frame, StrokeKind::Outside);
    ui.painter().text(
        pos2(rect.center().x, sheet.bottom() + (text_size + 10.0) / 2.0),
        egui::Align2::CENTER_CENTER,
        crate::i18n::tx(label),
        font(text_size, if on { W::Semi } else { W::Regular }),
        if on { th.ink } else { th.muted },
    );
    response
}

/// Spacing of the chosen template with a slider and "Standard" (default).
fn spacing_row(ui: &mut Ui, th: &Theme, choice: &mut Choice, size: [f32; 2]) {
    let Some(spacing) = paper::style(&choice.tpl).and_then(|s| s.spacing) else {
        return;
    };
    let mut value = paper::spacing_mm(
        &choice.tpl,
        choice.spacing_pt(),
        f64::from(size[0]),
        f64::from(size[1]),
    )
    .unwrap_or(spacing.default_mm);
    ui.add_space(6.0);
    let row = vec2(ui.available_width(), 40.0);
    ui.allocate_ui_with_layout(
        row,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::trs(format!(
                    "{}: {} mm",
                    spacing.label,
                    kritzel_core::locale::decimal(&format!("{value:.1}"))
                )))
                .font(font(14.0, W::Regular))
                .color(th.ink),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::material::chip(ui, th, choice.mm == 0.0, "Standard") {
                    choice.mm = 0.0;
                }
            });
        },
    );
    if crate::material::slider(ui, th, &mut value, (spacing.min_mm, spacing.max_mm), 0.1) {
        choice.mm = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_round_trips_a_page_and_converts_spacing() {
        let page: kritzel_core::model::PageRef = serde_json::from_value(serde_json::json!({
            "id": "p", "w": 595, "h": 842, "tpl": "CORNELL", "sp": 7.0 * PT_PER_MM, "paper": "#26272b"
        }))
        .unwrap();
        let c = Choice::of(&page);
        assert_eq!((c.tpl.as_str(), c.paper), ("CORNELL", Some(0x26272B)));
        assert!((c.mm - 7.0).abs() < 1e-9);
        assert!((c.spacing_pt() - 7.0 * PT_PER_MM).abs() < 1e-9);
        let blank = Choice {
            tpl: "BLANK".into(),
            mm: 5.0,
            paper: None,
        };
        assert_eq!(blank.spacing_pt(), 0.0);
        let unknown: kritzel_core::model::PageRef = serde_json::from_value(
            serde_json::json!({"id": "p", "w": 595, "h": 842, "tpl": "ETWAS"}),
        )
        .unwrap();
        assert_eq!(Choice::of(&unknown).tpl, "BLANK");
    }

    #[test]
    fn a_click_on_a_tile_selects_its_style_and_resets_the_spacing() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let th = Theme::LIGHT;
        let mut choice = Choice {
            tpl: "LINED".into(),
            mm: 6.0,
            paper: Some(0x26272B),
        };
        let frame = |choice: &mut Choice, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(700.0, 2000.0),
                )),
                events,
                ..Default::default()
            };
            let mut changed = false;
            let mut out = ctx.run_ui(input, |ui| {
                changed = show(ui, &th, choice, [595.0, 842.0], 1800.0);
            });
            out.textures_delta.clear();
            (changed, out.shapes.len())
        };
        let (changed, shapes) = frame(&mut choice, vec![]);
        assert!(!changed && shapes > 50, "alle Kacheln gezeichnet: {shapes}");
        let press = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // In the first column below the color buttons, tap downward until a tile is hit.
        let mut y = 80.0;
        while choice.tpl == "LINED" && y < 1500.0 {
            let at = pos2(40.0, y);
            frame(
                &mut choice,
                vec![egui::Event::PointerMoved(at), press(at, true)],
            );
            frame(&mut choice, vec![press(at, false)]);
            y += 15.0;
        }
        assert_ne!(choice.tpl, "LINED", "keine Kachel getroffen");
        assert!(paper::known(&choice.tpl));
        assert_eq!(
            choice.mm, 0.0,
            "neue Vorlage beginnt mit ihrem Standardabstand"
        );
        assert_eq!(choice.paper, Some(0x26272B), "Papierfarbe bleibt");
    }

    /// Windowless visual check without a client window: `cargo test -p kritzel-desktop --lib paper_snapshots --
    /// --ignored`, images under `target/onenote-qa/papier-*.png` (picker light/dark, pages at screen size).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn paper_snapshots() {
        use crate::qa_render;
        let shoot = |name: &str, w: f32, h: f32, dark: bool, draw: &dyn Fn(&mut Ui, &Theme)| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let th = if dark { Theme::DARK } else { Theme::LIGHT };
            th.apply(&ctx);
            let mut output: Option<egui::FullOutput> = None;
            for frame in 0..3 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    egui::Frame::new()
                        .fill(th.surface)
                        .inner_margin(16.0)
                        .show(ui, |ui| draw(ui, &th));
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        };
        for (name, dark, paper) in [
            ("papier-auswahl-hell", false, None),
            ("papier-auswahl-dunkel", true, Some(0x26272B)),
        ] {
            shoot(name, 544.0, 1000.0, dark, &|ui, th| {
                let mut choice = Choice {
                    tpl: "CORNELL".into(),
                    mm: 0.0,
                    paper,
                };
                show(ui, th, &mut choice, [595.0, 842.0], 900.0);
            });
        }
        // Pages at writing size (zoom 1.6 as on the laptop), one clip each at the top left.
        for (tpl, paper) in [
            ("DOTS", None),
            ("DOTTED", None),
            ("ISOMETRIC", None),
            ("CORNELL", None),
            ("GRAPH_MM", None),
            ("HANDWRITING", None),
            ("MUSIC", Some(0xFBF6E9)),
            ("LEGAL", None),
            ("CHECKLIST", Some(0x26272B)),
        ] {
            shoot(
                &format!("papier-seite-{}", tpl.to_lowercase()),
                640.0,
                400.0,
                false,
                &|ui, _| {
                    let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                    let z = 1.6;
                    let o = rect.min;
                    let fill = paper.map_or(Color32::WHITE, |c: u32| {
                        Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
                    });
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
                    let to_s = move |x: f32, y: f32| pos2(o.x + x * z, o.y + y * z);
                    let to_p = move |q: egui::Pos2| ((q.x - o.x) / z, (q.y - o.y) / z);
                    let page = egui::Rect::from_min_size(o, vec2(595.0 * z, 842.0 * z));
                    let bg = render::Background {
                        tpl,
                        spacing: 0.0,
                        size: [595.0, 842.0],
                        paper,
                    };
                    render::background(
                        &ui.painter().with_clip_rect(rect),
                        &bg,
                        page,
                        z,
                        false,
                        &to_s,
                        &to_p,
                    );
                },
            );
        }
    }

    /// Example notebook `claude/beispiele/papiervorlagen/Beispiel Papiervorlagen.kritzel`: each template on a page with
    /// its name, plus variants (custom spacing, paper color, landscape, A5). Regenerate:
    /// `cargo test -p kritzel-desktop --lib example_notebook_paper -- --ignored`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "schreibt das Beispielheft"]
    fn example_notebook_paper() {
        use kritzel_core::model::{DocMeta, Element, Page};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/papiervorlagen");
        std::fs::create_dir_all(&dir).unwrap();
        let mm = |v: f64| v * PT_PER_MM;
        /// Template, width, height, spacing in points, paper color, name suffix.
        type Variant = (
            &'static str,
            f64,
            f64,
            f64,
            Option<&'static str>,
            &'static str,
        );
        // The blueprint on its own blue paper, as the picker gives it.
        let mut pages: Vec<Variant> = paper::styles()
            .map(|s| {
                let paper = (s.id == "BLUEPRINT").then_some("#1d4e89");
                (s.id, 595.0, 842.0, 0.0, paper, "")
            })
            .collect();
        pages.extend([
            ("DOTS", 595.0, 842.0, mm(5.0), None, " · 5 mm"),
            (
                "DOTTED",
                595.0,
                842.0,
                mm(8.0),
                Some("#fbf6e9"),
                " · 8 mm auf Creme",
            ),
            ("CORNELL", 595.0, 842.0, 0.0, Some("#2b2f36"), " · Schiefer"),
            (
                "HANDWRITING",
                595.0,
                842.0,
                mm(6.0),
                None,
                " · Mittellänge 6 mm",
            ),
            ("MUSIC", 842.0, 595.0, 0.0, None, " · A4 quer"),
            (
                "GRAPH_MM",
                420.0,
                595.0,
                0.0,
                Some("#e7f0fb"),
                " · A5 Himmelblau",
            ),
            (
                "CHECKLIST",
                420.0,
                595.0,
                mm(7.0),
                Some("#111214"),
                " · A5 Schwarz, 7 mm",
            ),
        ]);
        let mut page_refs = Vec::new();
        let mut contents = std::collections::BTreeMap::new();
        for (i, (tpl, w, h, sp, color, extra)) in pages.iter().enumerate() {
            let id = format!("p{}", i + 1);
            let mut page = serde_json::json!({"id": id, "w": w, "h": h, "tpl": tpl});
            if *sp > 0.0 {
                page["sp"] = (*sp).into();
            }
            if let Some(c) = color {
                page["paper"] = (*c).into();
            }
            page_refs.push(page);
            let dark = color.is_some_and(|c| {
                kritzel_core::endless::dark_paper(u32::from_str_radix(&c[1..], 16).ok())
            });
            let ink: i64 = if dark { -1 } else { -14_540_254 };
            let title = format!("{}{extra}", kritzel_core::page_template::label(tpl));
            let label: Element = serde_json::from_value(serde_json::json!(
                {"t":"x","id":format!("{id}-name"),"text":title,"x":w - 220.0,"y":14.0,"size":13.0,"c":ink}
            ))
            .unwrap();
            contents.insert(
                id,
                Page {
                    elements: vec![label],
                    ..Default::default()
                },
            );
        }
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-papiervorlagen",
            "title": "Beispiel: Papiervorlagen",
            "folder": "",
            "pages": page_refs,
        }))
        .unwrap();
        let mut file = kritzel_core::KritzelFile::new(meta);
        file.pages = contents;
        crate::host::save_notebook(&file, &dir.join("Beispiel Papiervorlagen.kritzel")).unwrap();
    }

    /// Background cost per frame: `cargo test -p kritzel-desktop --release --lib paper_frame_bench -- --ignored
    /// --nocapture`. Whole A4 page at zoom 1.4 and 2 pixels per point, as in the write benchmark.
    #[test]
    #[ignore = "Messung"]
    fn paper_frame_bench() {
        let ctx = egui::Context::default();
        for tpl in [
            "LINED",
            "DOTS",
            "DOTTED",
            "ISOMETRIC",
            "GRAPH_MM",
            "CORNELL",
        ] {
            let mut draw_ms = Vec::new();
            let mut tess_ms = Vec::new();
            for frame in 0..60 {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(960.0, 1200.0),
                    )),
                    ..Default::default()
                };
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(2.0);
                let mut took = 0.0;
                let mut out = ctx.run_ui(input, |ui| {
                    let z = 1.4;
                    let o = pos2(20.0, 20.0);
                    let page = egui::Rect::from_min_size(o, vec2(595.0 * z, 842.0 * z));
                    let to_s = move |x: f32, y: f32| pos2(o.x + x * z, o.y + y * z);
                    let to_p = move |q: egui::Pos2| ((q.x - o.x) / z, (q.y - o.y) / z);
                    let bg = render::Background {
                        tpl,
                        spacing: 0.0,
                        size: [595.0, 842.0],
                        paper: None,
                    };
                    let t = std::time::Instant::now();
                    render::background(ui.painter(), &bg, page, z, false, &to_s, &to_p);
                    took = t.elapsed().as_secs_f64() * 1000.0;
                });
                out.textures_delta.clear();
                let t = std::time::Instant::now();
                let jobs = ctx.tessellate(out.shapes, 2.0);
                let tess = t.elapsed().as_secs_f64() * 1000.0;
                std::hint::black_box(jobs);
                if frame >= 10 {
                    draw_ms.push(took);
                    tess_ms.push(tess);
                }
            }
            draw_ms.sort_by(f64::total_cmp);
            tess_ms.sort_by(f64::total_cmp);
            println!(
                "{tpl:10} zeichnen p50 {:.3} ms  tessellieren p50 {:.3} ms",
                draw_ms[draw_ms.len() / 2],
                tess_ms[tess_ms.len() / 2]
            );
        }
    }
}
