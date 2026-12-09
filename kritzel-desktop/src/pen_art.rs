//! Hanging pens of the OneNote view. Own vector drawing after the prototype
//! (`docs/referenzen/Wunschlayout_Mocku_zum_testen/Prototyp_Oberflaeche.html`): the pen hangs from the
//! top edge of the ribbon, color cap at the top, body in the middle, colored tip at the bottom.
//! The tip grows with the thickness. Rasterized with resvg and cached per color, thickness and theme.

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};
use std::collections::HashMap;

/// Width of the drawing in points at scale 1.
pub const WIDTH: f32 = 28.0;
/// The drawing extends 12 points above its top edge, so a pen sliding down does not get cut off at the top.
const ABOVE: f32 = 12.0;
const HEIGHT: f32 = 56.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PenKind {
    Fountain,
    Ballpoint,
    Pencil,
    Highlighter,
    /// Additional pens (2026-11-16): brush, calligraphy nib, colored pencil, true ballpoint.
    Brush,
    Calligraphy,
    Crayon,
    RealBallpoint,
    /// Eraser; `strokes` shows the "whole stroke" mode as a wave on the pad.
    Eraser {
        strokes: bool,
    },
}

impl PenKind {
    pub fn from_preset(kind: &str) -> Self {
        match kind {
            "BALLPOINT" => Self::Ballpoint,
            "PENCIL" => Self::Pencil,
            "HIGHLIGHTER" => Self::Highlighter,
            "BRUSH" => Self::Brush,
            "CALLIGRAPHY" => Self::Calligraphy,
            "CRAYON" => Self::Crayon,
            "REAL_BALLPOINT" => Self::RealBallpoint,
            _ => Self::Fountain,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    kind: PenKind,
    color: [u8; 4],
    width: u32,
    dark: bool,
    px: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SymbolKey {
    kind: kritzel_core::pen_symbol::SymbolKind,
    tip: [u8; 3],
    dark: bool,
    small: bool,
    px: u32,
}

#[derive(Default)]
pub struct PenArt {
    cache: HashMap<Key, Option<TextureHandle>>,
    /// Pen icons of the tiles (`kritzel_core::pen_symbol`), rasterized once per kind, color, outline and size.
    symbols: HashMap<SymbolKey, Option<TextureHandle>>,
}

impl PenArt {
    /// Pen icon of the classic view (draft `Notizapp-Stift-Symbole.zip`): only the tip carries the pen color.
    /// `size` points large, centered at `center`; up to 28 points the simplified version. Returns `false` if
    /// there is no icon for the pen kind (highlighter): the caller then draws its previous icon.
    pub fn paint_symbol(
        &mut self,
        painter: &egui::Painter,
        center: egui::Pos2,
        size: f32,
        pen: &str,
        tip: Color32,
        dark_ui: bool,
    ) -> bool {
        use kritzel_core::pen_symbol::{SymbolKind, symbol_svg};
        let kind = SymbolKind::from_pen(pen);
        let small = size <= 28.0;
        let ppp = painter.ctx().pixels_per_point();
        let px = (size * ppp).round().max(16.0) as u32;
        let key = SymbolKey {
            kind,
            tip: [tip.r(), tip.g(), tip.b()],
            dark: dark_ui,
            small,
            px,
        };
        if self.symbols.len() > 256 {
            self.symbols.clear();
        }
        let texture = self
            .symbols
            .entry(key)
            .or_insert_with(|| {
                let svg = symbol_svg(kind, key.tip, dark_ui, small)?;
                let tree =
                    resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
                let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
                let scale = px as f32 / tree.size().width();
                resvg::render(
                    &tree,
                    resvg::tiny_skia::Transform::from_scale(scale, scale),
                    &mut pixmap.as_mut(),
                );
                let image =
                    ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data());
                Some(painter.ctx().load_texture(
                    format!("pen-symbol-{kind:?}-{:?}-{dark_ui}-{px}", key.tip),
                    image,
                    TextureOptions::LINEAR,
                ))
            })
            .clone();
        if let Some(texture) = texture {
            painter.image(
                texture.id(),
                Rect::from_center_size(center, vec2(size, size)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        true
    }

    /// Draws the pen centered at `cx`; the top edge of the drawing is at `top`, the overhanging
    /// part above it is shown only if the painter does not clip it.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        cx: f32,
        top: f32,
        scale: f32,
        kind: PenKind,
        color: Color32,
        width: f64,
        dark: bool,
    ) {
        let ppp = painter.ctx().pixels_per_point();
        let px = (WIDTH * scale * ppp).round().max(8.0) as u32;
        let key = Key {
            kind,
            color: color.to_array(),
            width: (width.clamp(0.0, 99.0) * 100.0).round() as u32,
            dark,
            px,
        };
        if self.cache.len() > 512 {
            self.cache.clear();
        }
        let texture = self
            .cache
            .entry(key)
            .or_insert_with(|| rasterize(painter.ctx(), &key))
            .clone();
        if let Some(texture) = texture {
            let rect = Rect::from_min_size(
                pos2(cx - WIDTH * scale / 2.0, top - ABOVE * scale),
                vec2(WIDTH * scale, HEIGHT * scale),
            );
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}

fn rasterize(ctx: &egui::Context, key: &Key) -> Option<TextureHandle> {
    let [r, g, b, a] = key.color;
    let color = format!("#{r:02x}{g:02x}{b:02x}");
    let svg = svg(
        key.kind,
        &color,
        f32::from(a) / 255.0,
        key.width as f64 / 100.0,
        key.dark,
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let w = key.px;
    let h = (key.px as f32 * HEIGHT / WIDTH).round() as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    let s = w as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(s, s),
        &mut pixmap.as_mut(),
    );
    let image = ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data());
    Some(ctx.load_texture(
        format!("pen-{:?}-{color}-{}-{}", key.kind, key.width, key.px),
        image,
        TextureOptions::LINEAR,
    ))
}

fn luminance(hex: &str) -> f32 {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    (0.299 * ((n >> 16) & 255) as f32 + 0.587 * ((n >> 8) & 255) as f32 + 0.114 * (n & 255) as f32)
        / 255.0
}

/// SVG with viewBox `0 -12 28 56`. Outline and body colors follow the theme.
pub fn svg(kind: PenKind, color: &str, alpha: f32, width: f64, dark: bool) -> String {
    let (line, body) = if dark {
        ("#D2D5DB", "#17181C")
    } else {
        ("#6F7582", "#FFFFFF")
    };
    let sw = 1.15;
    let stroke = format!(
        r#"stroke="{line}" stroke-width="{sw}" stroke-linejoin="round" stroke-linecap="round""#
    );
    let op = alpha.clamp(0.0, 1.0);
    let w = width.max(0.0) as f32;
    let inner = match kind {
        PenKind::Fountain => {
            let k = ((w - 0.5) / 7.5).clamp(0.0, 1.0);
            let ty = 24.2 - k * 3.2;
            let tx = 3.75 + (24.2 - ty) * 0.44;
            let slit = if luminance(color) > 0.5 {
                "#14161A"
            } else {
                "#FFFFFF"
            };
            format!(
                r#"<path d="M5-12 5.3 9.3C5.6 12.3 6.5 15 8 18l4.5 10.4c.7 1.7 2.3 1.7 3 0L20 18c1.5-3 2.4-5.7 2.7-8.7L23-12Z" fill="{body}" {stroke}/>
<path d="M5-12 5.25 7.5h17.5L23-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}" stroke-linejoin="round"/>
<path d="M{x0} {ty}Q14 {qy} {x1} {ty}L15.2 28.2c-.5 1.2-1.9 1.2-2.4 0Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".9" stroke-linejoin="round"/>
<path d="M14 {sy}V27.5" stroke="{slit}" stroke-width=".7" stroke-linecap="round" opacity=".55"/>"#,
                x0 = 14.0 - tx,
                x1 = 14.0 + tx,
                qy = ty - 1.7,
                sy = ty + 1.5,
            )
        }
        PenKind::Ballpoint => {
            let r = 1.3 + (w / 8.0).min(1.0) * 0.9;
            format!(
                r#"<path d="M6.2-12 6.4 9.5C6.6 12 7.4 14.8 8.7 18l3.3 8 .3 2c.8 1.7 2.6 1.7 3.4 0l.3-2 3.3-8c1.3-3.2 2.1-6 2.3-8.5L21.8-12Z" fill="{body}" {stroke}/>
<path d="M6.2-12 6.35 6.8H21.65L21.8-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}" stroke-linejoin="round"/>
<path d="M8.7 18Q14 20.2 19.3 18" fill="none" stroke="{line}" stroke-width=".9"/>
<circle cx="14" cy="28.3" r="{r}" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".9"/>"#
            )
        }
        PenKind::Pencil => {
            let ly = 25.6 - (w / 8.0).min(1.0) * 2.5;
            let lx = (31.0 - ly) * 0.44;
            format!(
                r##"<path d="M6-12V15.8L12.9 29.8c.5 1.1 1.7 1.1 2.2 0L22 15.8V-12Z" fill="{body}" {stroke}/>
<path d="M6-12V3.3H22V-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}"/>
<path d="M6 3.3H22V5.6H6Z" fill="#FFFFFF" fill-opacity=".92" stroke="{line}" stroke-width=".7"/>
<path d="M6 5.6H22V8.3H6Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".7"/>
<path d="M11.3 8.3V15.8M16.7 8.3V15.8" stroke="{line}" stroke-width=".7" stroke-opacity=".55"/>
<path d="M6 15.8Q8.7 18.3 11.3 15.8 14 18.3 16.7 15.8 19.3 18.3 22 15.8" fill="none" stroke="{line}" stroke-width=".85"/>
<path d="M{x0} {ly}Q14 {qy} {x1} {ly}L15.1 29.8c-.5 1.1-1.7 1.1-2.2 0Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".8" stroke-linejoin="round"/>"##,
                x0 = 14.0 - lx,
                x1 = 14.0 + lx,
                qy = ly - 1.2,
            )
        }
        PenKind::Highlighter => format!(
            r#"<path d="M2.5-12V12.4C2.5 13.5 3 14.3 3.7 15L8.6 20.5V31C8.6 31.6 9 31.7 9.3 31.5L19 27.6C19.4 27.4 19.6 27.2 19.6 26.7V20.5L24.3 15C25 14.3 25.5 13.5 25.5 12.4V-12Z" fill="{body}" {stroke}/>
<path d="M2.5-12V7.5H25.5V-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}"/>
<path d="M8.6 22.2H19.6V26.7C19.6 27.2 19.4 27.4 19 27.6L9.3 31.5C9 31.7 8.6 31.6 8.6 31Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".9" stroke-linejoin="round"/>"#
        ),
        // Brush: slim handle with a color cap, ferrule, tuft of hair in the pen color (grows with thickness).
        PenKind::Brush => {
            let k = (w / 8.0).clamp(0.0, 1.0);
            let half = 4.2 + k * 2.3;
            format!(
                r##"<path d="M9.5-12V9H18.5V-12Z" fill="{body}" {stroke}/>
<path d="M9.5-12V5.5H18.5V-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}"/>
<path d="M8.3 9H19.7V15.5H8.3Z" fill="#8C8F96" stroke="{line}" stroke-width=".9" stroke-linejoin="round"/>
<path d="M{x0} 15.5Q{q0} 23 14 31Q{q1} 23 {x1} 15.5Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".9" stroke-linejoin="round"/>"##,
                x0 = 14.0 - half,
                x1 = 14.0 + half,
                q0 = 14.0 - half - 1.2,
                q1 = 14.0 + half + 1.2,
            )
        }
        // Calligraphy nib: body like the fountain pen, nib with a straight, wide edge.
        PenKind::Calligraphy => {
            let k = (w / 8.0).clamp(0.0, 1.0);
            let half = 2.6 + k * 2.0;
            let slit = if luminance(color) > 0.5 {
                "#14161A"
            } else {
                "#FFFFFF"
            };
            format!(
                r#"<path d="M5-12 5.3 9.3C5.6 12.3 6.5 15 8 18l.7 1.8H19.3L20 18c1.5-3 2.4-5.7 2.7-8.7L23-12Z" fill="{body}" {stroke}/>
<path d="M5-12 5.25 7.5h17.5L23-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}" stroke-linejoin="round"/>
<path d="M8.7 19.8H19.3L{x1} 29.2H{x0}Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".9" stroke-linejoin="round"/>
<path d="M14 22V29" stroke="{slit}" stroke-width=".7" stroke-linecap="round" opacity=".55"/>"#,
                x0 = 14.0 - half,
                x1 = 14.0 + half,
            )
        }
        // Colored pencil: entirely in the pen color, with a paper band and a blunt tip.
        PenKind::Crayon => format!(
            r##"<path d="M6-12V16H22V-12Z" fill="{color}" fill-opacity="{op}" {stroke}/>
<path d="M6-1H22V9H6Z" fill="{body}" stroke="{line}" stroke-width=".8"/>
<path d="M7.3 16H20.7L17.6 27Q14 31 10.4 27Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".9" stroke-linejoin="round"/>"##
        ),
        // True ballpoint: slimmer barrel with twin grip lines, stepped metal cone, fine crisp ballpoint nib.
        PenKind::RealBallpoint => {
            let r = 0.95 + (w / 8.0).min(1.0) * 0.7;
            format!(
                r#"<path d="M7.2-12 7.4 10C7.6 12.6 8.3 15.2 9.4 18l2.7 6.8.7 3.6c.5 1.3 1.9 1.3 2.4 0l.7-3.6 2.7-6.8c1.1-2.8 1.8-5.4 2-8L20.8-12Z" fill="{body}" {stroke}/>
<path d="M7.2-12 7.35 6.4H20.65L20.8-12Z" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width="{sw}" stroke-linejoin="round"/>
<path d="M7.5 10.5H20.5M7.9 13.5H20.1" fill="none" stroke="{line}" stroke-width=".75" stroke-opacity=".7"/>
<path d="M9.4 18Q14 19.8 18.6 18" fill="none" stroke="{line}" stroke-width=".85"/>
<circle cx="14" cy="29.0" r="{r}" fill="{color}" fill-opacity="{op}" stroke="{line}" stroke-width=".8"/>"#
            )
        }
        PenKind::Eraser { strokes } => {
            let wave = if strokes {
                r##"<path d="M9.5 21.5c1.5-2 2.8-2 4 0s2.8 2 5 0" fill="none" stroke="#FFFFFF" stroke-width="1.3" stroke-linecap="round"/>"##
            } else {
                ""
            };
            format!(
                r##"<path d="M4.5-12V15H23.5V-12Z" fill="{body}" {stroke}/>
<path d="M4.5-12V7H23.5V-12Z" fill="#8C8F96" stroke="{line}" stroke-width="{sw}"/>
<path d="M6.3 15V23.3C6.3 26 8 27.7 10.7 27.7H17.3C20 27.7 21.7 26 21.7 23.3V15Z" fill="{color}" stroke="{line}" stroke-width="{sw}" stroke-linejoin="round"/>
{wave}"##
            )
        }
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 -{ABOVE} {WIDTH} {HEIGHT}">{inner}</svg>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pen_is_valid_svg_in_both_themes() {
        for kind in [
            PenKind::Fountain,
            PenKind::Ballpoint,
            PenKind::Pencil,
            PenKind::Highlighter,
            PenKind::Brush,
            PenKind::Calligraphy,
            PenKind::Crayon,
            PenKind::RealBallpoint,
            PenKind::Eraser { strokes: false },
            PenKind::Eraser { strokes: true },
        ] {
            for dark in [false, true] {
                for width in [0.5, 1.0, 12.0, 36.0] {
                    let text = svg(kind, "#d32f2f", 1.0, width, dark);
                    let tree = resvg::usvg::Tree::from_str(&text, &resvg::usvg::Options::default())
                        .unwrap_or_else(|e| panic!("{kind:?}: {e}"));
                    assert_eq!(tree.size().width(), WIDTH);
                    assert_eq!(tree.size().height(), HEIGHT);
                }
            }
        }
    }

    #[test]
    fn rasterized_pen_shows_its_color_at_cap_and_tip() {
        let text = svg(PenKind::Fountain, "#1565c0", 1.0, 1.0, true);
        let tree = resvg::usvg::Tree::from_str(&text, &resvg::usvg::Options::default()).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(56, 112).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(2.0, 2.0),
            &mut pixmap.as_mut(),
        );
        let at = |x: f32, y: f32| {
            let p = pixmap
                .pixel((x * 2.0) as u32, ((y + ABOVE) * 2.0) as u32)
                .unwrap();
            (p.red(), p.green(), p.blue())
        };
        // Cap just below the top edge, tip shortly before the end.
        assert_eq!(at(14.0, 2.0), (0x15, 0x65, 0xc0));
        let tip = at(13.4, 26.5);
        assert!(tip.2 > 150 && tip.0 < 60, "{tip:?}");
        // The body is dark in the dark theme.
        let body = at(14.0, 13.0);
        assert!(body.0 < 40 && body.1 < 40, "{body:?}");
    }

    #[test]
    fn thicker_fountain_pens_get_a_longer_colored_tip() {
        let fill_rows = |width: f64| {
            let text = svg(PenKind::Fountain, "#ff0000", 1.0, width, false);
            let tree =
                resvg::usvg::Tree::from_str(&text, &resvg::usvg::Options::default()).unwrap();
            let mut pixmap = resvg::tiny_skia::Pixmap::new(28, 56).unwrap();
            resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
            (24..44)
                .filter(|&y| {
                    let p = pixmap.pixel(14, y).unwrap();
                    p.red() > 200 && p.green() < 80
                })
                .count()
        };
        assert!(fill_rows(8.0) > fill_rows(0.5));
    }

    /// Windowless visual check: the icons in light and dark, large and small, with several pen colors
    /// (set `KRITZEL_MARKER_QA_DIR`, image `stiftsymbole.png`).
    #[test]
    #[ignore = "schreibt ein Bild in KRITZEL_MARKER_QA_DIR"]
    fn symbol_snapshot() {
        use kritzel_core::pen_symbol::{SymbolKind, symbol_svg};
        let Some(dir) = std::env::var_os("KRITZEL_MARKER_QA_DIR") else {
            return;
        };
        let kinds = [
            SymbolKind::Fountain,
            SymbolKind::Ballpoint,
            SymbolKind::Pencil,
            SymbolKind::Highlighter,
        ];
        let colors: [[u8; 3]; 5] = [
            [0x3b, 0x82, 0xf6],
            [0x22, 0xc5, 0x5e],
            [0xef, 0x44, 0x44],
            [0x11, 0x11, 0x11],
            [0xff, 0xff, 0xff],
        ];
        let cell = 96u32;
        let mut canvas = resvg::tiny_skia::Pixmap::new(cell * 20, cell * 4).unwrap();
        for (row, (dark, small, ground)) in [
            (true, false, [0x16u8, 0x16, 0x1a]),
            (true, true, [0x16, 0x16, 0x1a]),
            (false, false, [0xff, 0xff, 0xff]),
            (false, true, [0xff, 0xff, 0xff]),
        ]
        .into_iter()
        .enumerate()
        {
            let mut paint = resvg::tiny_skia::Paint::default();
            paint.set_color_rgba8(ground[0], ground[1], ground[2], 255);
            let rect = resvg::tiny_skia::Rect::from_xywh(
                0.0,
                (row as u32 * cell) as f32,
                canvas.width() as f32,
                cell as f32,
            )
            .unwrap();
            canvas.fill_rect(rect, &paint, Default::default(), None);
            for (i, kind) in kinds.iter().enumerate() {
                for (j, tip) in colors.iter().enumerate() {
                    let svg = symbol_svg(*kind, *tip, dark, small).unwrap();
                    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
                        .unwrap();
                    let scale = (cell as f32 - 8.0) / 64.0;
                    let x = (i * colors.len() + j) as u32 * cell + 4;
                    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale)
                        .post_translate(x as f32, (row as u32 * cell + 4) as f32);
                    resvg::render(&tree, transform, &mut canvas.as_mut());
                }
            }
        }
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        canvas.save_png(dir.join("stiftsymbole.png")).unwrap();
    }

    /// Design aid: rasterizes the SVG file `KRITZEL_SVG_IN` to `KRITZEL_PNG_OUT`.
    #[test]
    #[ignore = "Hilfsprogramm für Entwürfe"]
    fn svg_to_png_helper() {
        let (Some(input), Some(output)) = (
            std::env::var_os("KRITZEL_SVG_IN"),
            std::env::var_os("KRITZEL_PNG_OUT"),
        ) else {
            return;
        };
        let mut options = resvg::usvg::Options::default();
        options.fontdb_mut().load_system_fonts();
        let tree = resvg::usvg::Tree::from_data(&std::fs::read(input).unwrap(), &options).unwrap();
        let size = tree.size().to_int_size();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
        pixmap.save_png(output).unwrap();
    }
}
