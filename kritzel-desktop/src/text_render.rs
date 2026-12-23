//! Draw formatted text fields (egui). Layout and rules come from `kritzel_core::text`; here only measuring
//! with the real fonts and painting: background, shadow, border, highlight, text, underline/strikethrough,
//! links. Dimensions like `drawTextEl` in the web app (`kritzel-web/src/render.ts`).
//!
//! Fonts: "ohne Serifen" (sans serif) = Inter (like existing text fields), "mit Serifen" (serif) = Noto Serif,
//! "Handschrift" (handwriting) = Caveat (like the web app), "Schreibmaschine" (typewriter) = built-in monospace font
//! (without a bold face).

use crate::ink;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Shape, Stroke};
use egui::text::{LayoutJob, TextFormat as EguiFormat};
use kritzel_core::model::Text;
use kritzel_core::pdf_text::{FontFace, TextFonts};
use kritzel_core::text::layout::LINK_COLOR;
use kritzel_core::text::{BorderStyle, FontKey, Layout, Measure, RunFont, TextFormat, layout_text};
use std::sync::{Arc, OnceLock};

/// egui font for a run's font, in `size × scale` points. Families see `theme::install_fonts`.
pub fn font_id(f: &RunFont, scale: f32) -> FontId {
    let size = (f.size as f32 * scale).max(0.5);
    let named = |name: &str| FontId::new(size, FontFamily::Name(name.into()));
    match (f.key, f.bold) {
        // The built-in monospace font has no bold face.
        (FontKey::Mono, _) => FontId::monospace(size),
        (FontKey::Hand, false) => named("hand"),
        (FontKey::Hand, true) => named("hand700"),
        (FontKey::Serif, false) => named("serif"),
        (FontKey::Serif, true) => named("serif700"),
        (FontKey::Sans, true) => named("inter700"),
        (FontKey::Sans, false) => FontId::proportional(size),
    }
}

/// The fonts of the text fields for the PDF export, with the same fallbacks as on screen. Needs no egui context, so
/// saving in the background can use them too.
pub fn pdf_fonts() -> Arc<TextFonts> {
    static FONTS: OnceLock<Arc<TextFonts>> = OnceLock::new();
    let load = || {
        let defs = crate::theme::font_definitions();
        let faces = defs.font_data.iter().map(|(name, data)| FontFace {
            name: name.clone(),
            bytes: data.font.clone(),
            scale: f64::from(data.tweak.scale),
        });
        let chain = |key, bold| {
            let font = RunFont {
                key,
                size: 1.0,
                bold,
                italic: false,
            };
            defs.families[&font_id(&font, 1.0).family].clone()
        };
        Arc::new(TextFonts::new(faces, chain).expect("built-in fonts"))
    };
    FONTS.get_or_init(load).clone()
}

/// Measures with the painter's fonts, in page points (independent of zoom, so line breaking stays the same when
/// zooming).
pub struct EguiMeasure<'a>(pub &'a egui::Painter);

impl Measure for EguiMeasure<'_> {
    fn width(&self, font: &RunFont, s: &str) -> f64 {
        if s.is_empty() {
            return 0.0;
        }
        let g = self
            .0
            .layout_no_wrap(s.to_string(), font_id(font, 1.0), Color32::WHITE);
        g.size().x as f64
    }
}

/// Layout of a field with the real fonts.
pub fn layout(t: &Text, format: &TextFormat, painter: &egui::Painter) -> Layout {
    layout_text(t, format, &EguiMeasure(painter))
}

fn rgba(c: i64) -> Color32 {
    ink::color(c, "")
}

/// Dash pattern of the border in page points (dash, gap), like the web app's `borderDash`.
fn dash(style: BorderStyle, w: f64) -> Option<(f32, f32)> {
    let u = w.max(0.5) as f32;
    match style {
        BorderStyle::Solid => None,
        BorderStyle::Dash => Some((4.0 * u, 3.0 * u)),
        BorderStyle::Long => Some((10.0 * u, 5.0 * u)),
        BorderStyle::Dot => Some((0.0, 2.2 * u)),
    }
}

fn outline(r: Rect) -> Vec<Pos2> {
    vec![
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ]
}

/// Border line in screen points.
fn border_shapes(r: Rect, style: BorderStyle, w: f64, zoom: f32, color: Color32) -> Vec<Shape> {
    let width = (w as f32 * zoom).max(0.5);
    match dash(style, w) {
        None => vec![Shape::rect_stroke(
            r,
            CornerRadius::ZERO,
            Stroke::new(width, color),
            egui::StrokeKind::Middle,
        )],
        Some((0.0, gap)) => Shape::dotted_line(&outline(r), color, gap * zoom, width / 2.0),
        Some((on, off)) => Shape::dashed_line(
            &outline(r),
            Stroke::new(width, color),
            on * zoom,
            off * zoom,
        ),
    }
}

/// Background, shadow and border of a field (screen rectangle `field`), in drawing order.
/// Shadow on the background if there is one, otherwise only on the border line. Also for the open input field.
pub fn box_shapes(field: Rect, format: &TextFormat, zoom: f32) -> Vec<Shape> {
    let mut out = Vec::new();
    if let Some(bg) = format.bg {
        if format.shadow {
            let shadow = egui::epaint::Shadow {
                offset: [(2.0 * zoom).round() as i8, (3.0 * zoom).round() as i8],
                blur: (8.0 * zoom).round().clamp(0.0, 255.0) as u8,
                spread: 0,
                color: Color32::from_black_alpha(71),
            };
            out.push(shadow.as_shape(field, CornerRadius::ZERO).into());
        }
        out.push(Shape::rect_filled(field, CornerRadius::ZERO, rgba(bg)));
    }
    if let Some(bd) = format.border.filter(|b| b.w > 0.0) {
        if format.shadow && format.bg.is_none() {
            let offset = egui::vec2(2.0, 3.0) * zoom;
            out.extend(border_shapes(
                field.translate(offset),
                bd.s,
                bd.w,
                zoom,
                Color32::from_black_alpha(50),
            ));
        }
        out.extend(border_shapes(field, bd.s, bd.w, zoom, rgba(bd.c)));
    }
    out
}

/// A formatted text field as shapes in screen coordinates.
pub fn shape(
    t: &Text,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    painter: &egui::Painter,
) -> Shape {
    let format = TextFormat::read(t);
    let lay = layout(t, &format, painter);
    let mut out = Vec::new();
    let page = |x: f64, y: f64| to_screen(x as f32, y as f32);
    let field = Rect::from_min_max(page(t.x, t.y), page(t.x + lay.w, t.y + lay.h));

    out.extend(box_shapes(field, &format, zoom));

    let (ox, oy) = (t.x + lay.pad, t.y + lay.pad);
    // Highlight behind the text (rounded).
    for l in &lay.lines {
        for f in l.frags.iter().filter(|f| f.style.hl.is_some()) {
            let sz = f.font.size;
            let trimmed = f.s.trim_end();
            let tw = if trimmed == f.s {
                f.w
            } else {
                f.w * trimmed.chars().count() as f64 / f.s.chars().count().max(1) as f64
            };
            let (x, y, h) = (
                ox + l.dx + f.x - sz * 0.08,
                oy + l.base - sz * 0.92,
                sz * 1.18,
            );
            let r = Rect::from_min_max(page(x, y), page(x + tw + sz * 0.16, y + h));
            let radius = ((sz * 0.3).min(h / 2.0) as f32 * zoom)
                .round()
                .clamp(0.0, 255.0) as u8;
            out.push(Shape::rect_filled(
                r,
                CornerRadius::same(radius),
                rgba(f.style.hl.unwrap_or_default()),
            ));
        }
    }
    // Text, then underline/strikethrough.
    for l in &lay.lines {
        for f in &l.frags {
            let color = rgba(f.style.c.unwrap_or(if f.style.href.is_some() {
                LINK_COLOR
            } else {
                t.c
            }));
            let mut job = LayoutJob::single_section(
                f.s.clone(),
                EguiFormat {
                    font_id: font_id(&f.font, zoom),
                    color,
                    italics: f.font.italic,
                    ..Default::default()
                },
            );
            job.wrap.max_width = f32::INFINITY;
            let galley = painter.layout_job(job);
            let (x, base) = (ox + l.dx + f.x, oy + l.base);
            // Place the galley at the top left so its baseline lies on the row's baseline.
            let ascent = galley
                .rows
                .first()
                .and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y))
                .unwrap_or(f.font.size as f32 * zoom * 0.8);
            let at = page(x, base) - egui::vec2(0.0, ascent);
            out.push(Shape::galley(at, galley, color));
            if f.style.u || f.style.st || f.style.href.is_some() {
                let sz = f.font.size;
                let tw = EguiMeasure(painter).width(&f.font, f.s.trim_end());
                let th = (sz / 14.0).max(0.8);
                if f.style.u || f.style.href.is_some() {
                    let y = base + sz * 0.12;
                    out.push(Shape::rect_filled(
                        Rect::from_min_max(page(x, y), page(x + tw, y + th)),
                        CornerRadius::ZERO,
                        color,
                    ));
                }
                if f.style.st {
                    let y = base - sz * 0.3;
                    out.push(Shape::rect_filled(
                        Rect::from_min_max(page(x, y), page(x + tw, y + th)),
                        CornerRadius::ZERO,
                        color,
                    ));
                }
            }
        }
    }
    Shape::Vec(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PDF export measures with [`pdf_fonts`] instead of the painter: the lines must break at the same words.
    #[test]
    fn exported_text_breaks_its_lines_like_the_screen() {
        const TEXT: &str = "Umwandeln › Fourier-Reihe: die Teilsummen S₁ und S₉ über dem Rechtecksignal (an den Sprüngen \
             bleibt das Überschwingen von Gibbs), die Koeffizienten als Brüche von π (2/(nπ), nur ungerade n) → AVATAR \
             Typ To 3x4, „Definition“ fließt ⇒ x² − √2 ≤ ωt\t☑ Łódź, V. T. Wäre 10\u{202F}000 ok?\n\
             1. Verschiebungen gegen x₁ als Bögen, X₁₂ = X₁ − X₂ = √3·X₁·e^(j30°) von Spitze zu Spitze";
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let fonts = pdf_fonts();
        let mut compared = 0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for key in FontKey::ALL {
                for bold in [false, true] {
                    for (width, size) in (0..8).map(|i| (90 + 41 * i, 9.0 + f64::from(i % 5))) {
                        let t: Text = serde_json::from_value(serde_json::json!({
                            "id": "t", "text": TEXT, "x": 0, "y": 0, "size": size, "c": -16777216,
                            "w": width, "f": key.key(), "rt": [{"s": TEXT, "b": bold}]
                        }))
                        .unwrap();
                        let format = TextFormat::read(&t);
                        assert_eq!((format.font(), format.runs[0].style.b), (key, bold));
                        let lines = |l: Layout| -> Vec<String> {
                            l.lines
                                .iter()
                                .map(|l| l.frags.iter().map(|f| f.s.as_str()).collect())
                                .collect()
                        };
                        let screen = lines(layout(&t, &format, ui.painter()));
                        assert_eq!(
                            lines(layout_text(&t, &format, &*fonts)),
                            screen,
                            "{key:?} bold={bold} width={width} size={size}"
                        );
                        compared += screen.len();
                    }
                }
            }
        });
        output.textures_delta.clear();
        assert!(compared > 400, "{compared} lines");
    }

    /// Every word typed in the example notebook arrives in its PDF, with π, ω, ₛ and arrows as the app shows them.
    /// `KRITZEL_PDF_OUT` names a file to look at the result.
    #[test]
    fn the_example_notebook_keeps_every_sign_in_its_pdf() {
        use kritzel_core::{model::Element, pdf_export, pdf_overlay};
        let bytes = include_bytes!("../../claude/beispiele/signale/Beispiel Signale.kritzel");
        let file = kritzel_core::archive::KritzelFile::read(bytes).unwrap();
        let pages: Vec<usize> = (0..file.meta.pages.len()).collect();
        let options = pdf_export::ExportOptions {
            vector: true,
            ..Default::default()
        };
        let file = pdf_export::prepare(&file, &pages, &options);
        let pdf = pdf_overlay::export_vector_with(
            &file,
            &pdf_overlay::VectorOptions {
                fonts: Some(pdf_fonts()),
                glyphs: Some(Default::default()),
                ..Default::default()
            },
        )
        .unwrap();
        if let Ok(path) = std::env::var("KRITZEL_PDF_OUT") {
            std::fs::write(path, &pdf).unwrap();
        }
        let pdf = Arc::new(pdf);
        let mut signs = std::collections::BTreeSet::new();
        for (i, page) in file.meta.pages.iter().enumerate() {
            let read = kritzel_core::pdf::page_text(pdf.clone(), i).unwrap();
            for e in &file.pages[&page.id].elements {
                let Element::Text(t) = e else { continue };
                for word in t.text.split_whitespace() {
                    assert!(read.contains(word), "page {}: {word:?} is missing", i + 1);
                }
                signs.extend(t.text.chars().filter(|c| *c > '\u{ff}'));
            }
        }
        assert!(signs.contains(&'π') && signs.contains(&'→'), "{signs:?}");
    }
}
