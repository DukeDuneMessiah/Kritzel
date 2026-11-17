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
use kritzel_core::text::layout::LINK_COLOR;
use kritzel_core::text::{BorderStyle, FontKey, Layout, Measure, RunFont, TextFormat, layout_text};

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
