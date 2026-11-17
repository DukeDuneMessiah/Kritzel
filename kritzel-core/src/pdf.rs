//! Native PDF pages and text without a browser or external programs.
use crate::geom::Bounds;
use hayro::{
    hayro_interpret::{
        self as hi,
        util::{RectExt, TransformExt},
    },
    hayro_syntax::{page::Page, Pdf},
    RenderSettings,
};
use kurbo::Shape as _;
use std::ops::Range;
use std::sync::Arc;

pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn page_sizes(bytes: Arc<Vec<u8>>) -> Result<Vec<(f64, f64)>, String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let sizes: Vec<_> = pdf
        .pages()
        .iter()
        .map(|p| {
            let (w, h) = p.render_dimensions();
            (w as f64, h as f64)
        })
        .collect();
    if sizes.is_empty()
        || sizes
            .iter()
            .any(|(w, h)| !w.is_finite() || !h.is_finite() || *w <= 0.0 || *h <= 0.0)
    {
        return Err("PDF enthält keine gültigen Seiten.".into());
    }
    Ok(sizes)
}

pub fn render_page(bytes: Arc<Vec<u8>>, index: usize, edge: u16) -> Result<Raster, String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let page = pdf.pages().get(index).ok_or("PDF-Seite nicht gefunden.")?;
    let (w, h) = dimensions(page)?;
    let scale = edge.clamp(64, 4096) as f32 / w.max(h);
    Ok(render_at(page, w, h, scale))
}

/// Renders only a part of a page, for sharp text when zooming in. `region` = left, top, right, bottom as fractions of
/// the visible page (0…1); the result has `px_w × px_h` pixels (at most 4096 each).
pub fn render_region(
    bytes: Arc<Vec<u8>>,
    index: usize,
    region: [f64; 4],
    px_w: u16,
    px_h: u16,
) -> Result<Raster, String> {
    let [l, t, r, b] = region;
    if !region.iter().all(|v| v.is_finite()) || r <= l || b <= t || px_w == 0 || px_h == 0 {
        return Err("Ungültiger Ausschnitt.".into());
    }
    let (px_w, px_h) = (px_w.min(4096), px_h.min(4096));
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let page = pdf.pages().get(index).ok_or("PDF-Seite nicht gefunden.")?;
    let (w, h) = dimensions(page)?;
    let x_scale = f64::from(px_w) / ((r - l) * f64::from(w));
    let y_scale = f64::from(px_h) / ((b - t) * f64::from(h));
    let pix = hayro::render(
        page,
        &Default::default(),
        &Default::default(),
        &RenderSettings {
            x_scale: x_scale as f32,
            y_scale: y_scale as f32,
            width: Some(px_w),
            height: Some(px_h),
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            origin: (
                (l * f64::from(w) * x_scale) as f32,
                (t * f64::from(h) * y_scale) as f32,
            ),
        },
    );
    Ok(Raster {
        width: pix.width() as usize,
        height: pix.height() as usize,
        rgba: pix.data_as_u8_slice().to_vec(),
    })
}

/// Rendered page as PNG (RGBA, white background).
pub fn raster_png(raster: &Raster) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, raster.width as u32, raster.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&raster.rgba))
            .map_err(|error| {
                format!("PDF-Seite konnte nicht als Bild gespeichert werden: {error}")
            })?;
    }
    Ok(png)
}

fn dimensions(page: &Page<'_>) -> Result<(f32, f32), String> {
    let (w, h) = page.render_dimensions();
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return Err("Ungültige PDF-Seitengrösse.".into());
    }
    Ok((w, h))
}

fn render_at(page: &Page<'_>, w: f32, h: f32, scale: f32) -> Raster {
    let pix = hayro::render(
        page,
        &Default::default(),
        &Default::default(),
        &RenderSettings {
            x_scale: scale,
            y_scale: scale,
            width: Some((w * scale).ceil().max(1.0) as u16),
            height: Some((h * scale).ceil().max(1.0) as u16),
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            origin: (0.0, 0.0),
        },
    );
    Raster {
        width: pix.width() as usize,
        height: pix.height() as usize,
        rgba: pix.data_as_u8_slice().to_vec(),
    }
}

/// Coordinates from the top left corner, as fractions of the visible PDF page.
pub fn clip_page(
    bytes: Arc<Vec<u8>>,
    index: usize,
    bounds: [f64; 4],
    remove_bg: bool,
) -> Result<crate::clip::Clip, String> {
    if !bounds.iter().all(|value| value.is_finite()) {
        return Err("Ungültiger PDF-Ausschnitt.".into());
    }
    let [left, top, right, bottom] = bounds.map(|value| value.clamp(0.0, 1.0));
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let page = pdf.pages().get(index).ok_or("PDF-Seite nicht gefunden.")?;
    let (w, h) = dimensions(page)?;
    if (right - left) * f64::from(w) < 8.0 || (bottom - top) * f64::from(h) < 8.0 {
        return Err("Der PDF-Ausschnitt ist zu klein.".into());
    }
    let scale = crate::clip::scale_for(f64::from(w), f64::from(h), 4.0)
        .min(4096.0 / f64::from(w.max(h))) as f32;
    let raster = render_at(page, w, h, scale);
    let x0 = (left * f64::from(w * scale)).floor() as usize;
    let y0 = (top * f64::from(h * scale)).floor() as usize;
    let x1 = ((right * f64::from(w * scale)).ceil() as usize).min(raster.width);
    let y1 = ((bottom * f64::from(h * scale)).ceil() as usize).min(raster.height);
    let (width, height) = (x1 - x0, y1 - y0);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in y0..y1 {
        let row = y * raster.width;
        rgba.extend_from_slice(&raster.rgba[(row + x0) * 4..(row + x1) * 4]);
    }
    let scale = f64::from(scale);
    let clip = crate::clip::trim(
        &rgba,
        width,
        height,
        scale,
        x0 as f64 / scale,
        y0 as f64 / scale,
        remove_bg,
    )
    .ok_or("Der PDF-Ausschnitt konnte nicht gerendert werden.")?;
    if remove_bg
        && !clip
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0)
    {
        return Err("Im PDF-Ausschnitt ist kein sichtbarer Inhalt.".into());
    }
    Ok(clip)
}

/// PDF clip with a switchable background: the original stays in the notebook (see `clip::toggle_background`).
pub fn clip_page_choice(
    bytes: Arc<Vec<u8>>,
    index: usize,
    bounds: [f64; 4],
    remove_bg: bool,
) -> Result<crate::clipboard::Clipboard, String> {
    clip_page(bytes, index, bounds, false)?.png_clipboard_choice(remove_bg)
}

/// Text in character order with simple line breaks; scanned PDFs will need OCR later.
pub fn page_text(bytes: Arc<Vec<u8>>, index: usize) -> Result<String, String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    text_at(&pdf, index, &hi::InterpreterCache::new())
}

pub(crate) fn visit_page_texts(
    bytes: Arc<Vec<u8>>,
    pages: &[(usize, usize)],
    mut visit: impl FnMut(usize, Result<String, String>) -> bool,
) -> Result<(), String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let cache = hi::InterpreterCache::new();
    for &(notebook_page, pdf_page) in pages {
        if !visit(notebook_page, text_at(&pdf, pdf_page, &cache)) {
            break;
        }
    }
    Ok(())
}

fn text_at<'a>(
    pdf: &'a Pdf,
    index: usize,
    cache: &'a hi::InterpreterCache<'a>,
) -> Result<String, String> {
    Ok(collect_text(pdf, index, cache, false)?
        .text
        .trim()
        .to_string())
}

fn collect_text<'a>(
    pdf: &'a Pdf,
    index: usize,
    cache: &'a hi::InterpreterCache<'a>,
    locate: bool,
) -> Result<TextCollector, String> {
    let page = pdf.pages().get(index).ok_or("PDF-Seite nicht gefunden.")?;
    let mut context = hi::Context::new(
        page.initial_transform(true).to_kurbo(),
        page.intersected_crop_box().to_kurbo(),
        cache,
        page.xref(),
        Default::default(),
    );
    let mut collector = TextCollector {
        text: String::new(),
        last_y: None,
        glyphs: locate.then(Vec::new),
    };
    hi::interpret_page(page, &mut context, &mut collector);
    Ok(collector)
}

/// Text of a page with the position of every character, relative to the visible page (0…1), for highlighting and
/// copying (`pdf_select`).
pub fn page_text_layout(
    bytes: Arc<Vec<u8>>,
    index: usize,
) -> Result<crate::pdf_select::PageText, String> {
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let page = pdf.pages().get(index).ok_or("PDF-Seite nicht gefunden.")?;
    let (w, h) = dimensions(page)?;
    let (w, h) = (f64::from(w), f64::from(h));
    let collected = collect_text(&pdf, index, &hi::InterpreterCache::new(), true)?;
    let glyphs = collected
        .glyphs
        .unwrap_or_default()
        .into_iter()
        .map(|g| crate::pdf_select::TextGlyph {
            range: g.text,
            bounds: Bounds {
                l: g.bounds.l / w,
                t: g.bounds.t / h,
                r: g.bounds.r / w,
                b: g.bounds.b / h,
            },
        })
        .collect();
    Ok(crate::pdf_select::PageText {
        text: collected.text,
        glyphs,
    })
}

/// Highlight rectangles relative to the visible page width and height.
pub fn page_matches(bytes: Arc<Vec<u8>>, index: usize, query: &str) -> Result<Vec<Bounds>, String> {
    let query = crate::search::normalize_query(query);
    if query.is_empty() {
        return Ok(vec![]);
    }
    let pdf = Pdf::new(bytes).map_err(|e| format!("PDF kann nicht gelesen werden: {e:?}"))?;
    let page = pdf.pages().get(index).ok_or("PDF-Seite nicht gefunden.")?;
    let (w, h) = dimensions(page)?;
    let (w, h) = (f64::from(w), f64::from(h));
    let text = collect_text(&pdf, index, &hi::InterpreterCache::new(), true)?;
    let glyphs = text.glyphs.unwrap_or_default();
    let (folded, offsets) = folded_offsets(&text.text);
    let mut matches = Vec::new();
    for (at, _) in folded.match_indices(&query) {
        let start = offsets
            .partition_point(|(folded, _)| *folded <= at)
            .saturating_sub(1);
        let end = offsets.partition_point(|(folded, _)| *folded < at + query.len());
        let source = offsets[start].1..offsets[end].1;
        let start = glyphs.partition_point(|glyph| glyph.text.end <= source.start);
        let mut line: Option<Bounds> = None;
        for glyph in glyphs[start..]
            .iter()
            .take_while(|glyph| glyph.text.start < source.end)
        {
            let b = glyph.bounds;
            if let Some(current) = line {
                let overlap = current.b.min(b.b) - current.t.max(b.t);
                let height = (current.b - current.t).max(b.b - b.t);
                let gap = (b.l - current.r).max(current.l - b.r);
                if overlap > 0.25 * (current.b - current.t).min(b.b - b.t) && gap < height {
                    line = Some(current.union(b));
                    continue;
                }
                matches.push(current.expanded(1.0));
            }
            line = Some(b);
        }
        matches.extend(line.map(|line| line.expanded(1.0)));
    }
    Ok(matches
        .into_iter()
        .map(|bounds| Bounds {
            l: bounds.l / w,
            t: bounds.t / h,
            r: bounds.r / w,
            b: bounds.b / h,
        })
        .collect())
}

fn folded_offsets(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::new();
    let mut offsets = Vec::new();
    for (source, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if folded.is_empty() || folded.ends_with(' ') {
                continue;
            }
            offsets.push((folded.len(), source));
            folded.push(' ');
        } else {
            offsets.push((folded.len(), source));
            folded.extend(ch.to_lowercase());
        }
    }
    offsets.push((folded.len(), text.len()));
    (folded, offsets)
}

struct LocatedGlyph {
    text: Range<usize>,
    bounds: Bounds,
}

struct TextCollector {
    text: String,
    last_y: Option<f64>,
    glyphs: Option<Vec<LocatedGlyph>>,
}
impl<'a> hi::Device<'a> for TextCollector {
    fn set_soft_mask(&mut self, _: Option<hi::SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: hi::BlendMode) {}
    fn draw_path(
        &mut self,
        _: &kurbo::BezPath,
        _: kurbo::Affine,
        _: &hi::Paint<'a>,
        _: &hi::PathDrawMode,
    ) {
    }
    fn push_clip_path(&mut self, _: &hi::ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<hi::SoftMask<'a>>, _: hi::BlendMode) {}
    fn draw_image(&mut self, _: hi::Image<'a, '_>, _: kurbo::Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_glyph(
        &mut self,
        glyph: &hi::font::Glyph<'a>,
        transform: kurbo::Affine,
        glyph_transform: kurbo::Affine,
        _: &hi::Paint<'a>,
        _: &hi::GlyphDrawMode,
    ) {
        let transform = transform * glyph_transform;
        let y = (transform * kurbo::Point::ZERO).y;
        if self.last_y.is_some_and(|last| (last - y).abs() > 3.0) && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        if let Some(unicode) = glyph.as_unicode() {
            let start = self.text.len();
            match unicode {
                hi::hayro_cmap::BfString::Char(c) => self.text.push(c),
                hi::hayro_cmap::BfString::String(s) => self.text.push_str(&s),
            }
            self.last_y = Some(y);
            if let Some(glyphs) = &mut self.glyphs {
                if let hi::font::Glyph::Outline(glyph) = glyph {
                    let bounds = transform.transform_rect_bbox(glyph.outline().bounding_box());
                    if bounds.is_finite() && bounds.width() > 0.0 && bounds.height() > 0.0 {
                        glyphs.push(LocatedGlyph {
                            text: start..self.text.len(),
                            bounds: Bounds {
                                l: bounds.x0,
                                t: bounds.y0,
                                r: bounds.x1,
                                b: bounds.y1,
                            },
                        });
                    }
                }
            }
        }
    }
}
