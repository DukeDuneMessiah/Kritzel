//! Draws typeset formulas (`kritzel_core::formula_text`) in the app font: the one place where the formula boxes
//! put fractions, scripts, roots, integrals and sums on screen (2026-12-20).
//!
//! The layout comes from the core and is cached per text and size. A cache hit costs no work per frame beyond the
//! painting; the core never runs inside a pen stroke.
//!
//! Text runs are painted as egui text on their baseline. Fraction bars are lines. ∫, Σ, √ and tall brackets are the
//! core's default strokes, scaled into their boxes. A recorded handwriting would draw its own glyphs into the same
//! boxes instead.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, Stroke, pos2};
use kritzel_core::formula_text::{self, Item, Layout, Metrics};

use crate::theme::{W, font};

/// The app font as the typesetting sees it: widths of text runs.
struct AppFont<'a, 'b>(&'a mut egui::epaint::FontsView<'b>);

impl Metrics for AppFont<'_, '_> {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        self.0
            .layout_no_wrap(text.to_owned(), font(size, W::Medium), Color32::WHITE)
            .size()
            .x
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<(String, u32), Arc<Layout>>> = RefCell::new(HashMap::new());
}

/// The layout of `text` at font size `size` (points), from the cache when it was set before.
pub fn layout(ctx: &egui::Context, text: &str, size: f32) -> Arc<Layout> {
    let key = (text.to_owned(), size.to_bits());
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let laid = Arc::new(ctx.fonts_mut(|f| formula_text::typeset(text, size, &mut AppFont(f))));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        // Formulas change with zoom and edits; a bounded cache never grows with the notebook.
        if c.len() > 600 {
            c.clear();
        }
        c.insert(key, laid.clone());
    });
    laid
}

/// Paints `layout` with its baseline starting at `origin`, scaled by `scale` (1 = as laid out).
pub fn paint(painter: &egui::Painter, origin: Pos2, layout: &Layout, scale: f32, color: Color32) {
    let at = |x: f32, y: f32| pos2(origin.x + x * scale, origin.y + y * scale);
    for item in &layout.items {
        match item {
            Item::Text { text, x, y, size } => {
                let galley = painter.ctx().fonts_mut(|f| {
                    f.layout_no_wrap(text.clone(), font(size * scale, W::Medium), color)
                });
                // Where the baseline lies in the galley: the first glyph's.
                let base = galley
                    .rows
                    .first()
                    .and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y))
                    .unwrap_or(size * scale * 0.8);
                let p = at(*x, *y);
                painter.galley(pos2(p.x, p.y - base), galley, color);
            }
            Item::Rule { x0, x1, y, width } => {
                painter.line_segment(
                    [at(*x0, *y), at(*x1, *y)],
                    Stroke::new((width * scale).max(1.0), color),
                );
            }
            Item::Symbol {
                c,
                x,
                top,
                w,
                h,
                width,
            } => {
                let stroke = Stroke::new((width * scale).max(1.0), color);
                for line in formula_text::strokes(*c) {
                    let pts: Vec<Pos2> = line
                        .iter()
                        .map(|p| at(x + p[0] * w, top + p[1] * h))
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
            }
        }
    }
}
