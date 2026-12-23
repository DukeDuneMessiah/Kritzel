//! [`FlatNotebook`]: a Kritzel notebook reduced to what foreign formats commonly hold (pages with a background,
//! strokes with one width per point, plain text, pictures), according to what the target format supports
//! ([`Exporter::support`](super::Exporter::support)) and what the user chose for the rest ([`Handling`]).
//!
//! The conversions live here once, so every exporter gets the same result: shapes become strokes along their
//! outline, charts become their strokes, endless pages become one page per print frame (or one page around the
//! content), formatted text becomes plain text. Everything converted or left out is noted in the [`Report`].

use super::builder::{Paper, Tool};
use super::format::{Content, ExportOptions, Handling, Report, Support};
use super::units;
use crate::geom::Bounds;
use crate::ink_geometry::width_factor;
use crate::model::{Element, Shape, Text};
use crate::KritzelFile;
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Margin around the content when an endless page becomes one page (points).
pub const ENDLESS_MARGIN: f64 = 36.0;

/// What happens to a kind of content in this export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Native,
    Convert,
    Drop,
}

/// Decides per kind of content: left out if the user chose so or the format cannot hold it, otherwise native if the
/// format supports it, else converted.
pub fn mode(support: Support, handling: Handling) -> Mode {
    match (support, handling) {
        (_, Handling::Drop) | (Support::Unsupported, _) => Mode::Drop,
        (Support::Native, _) => Mode::Native,
        (Support::Convert(_), Handling::Convert) => Mode::Convert,
    }
}

/// Background of a flat page.
#[derive(Clone, Debug, PartialEq)]
pub enum Background {
    Paper(Paper),
    /// Page `index` (from 0) of the notebook's PDF source `source` (`FlatNotebook::pdf`).
    Pdf {
        source: String,
        index: usize,
    },
}

/// A stroke with one width per point (page points), already including the pen's pressure curve.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatStroke {
    pub points: Vec<[f64; 2]>,
    pub widths: Vec<f64>,
    /// RGBA. A highlighter's color is opaque; the target format applies its own transparency.
    pub color: [u8; 4],
    pub tool: Tool,
    /// Line style like [`crate::model::Stroke::d`] (the unit circle of a z-plane is dashed).
    pub dash: Option<i64>,
}

impl FlatStroke {
    /// Do all points have (almost) the same width?
    pub fn uniform(&self) -> bool {
        let max = self.widths.iter().copied().fold(0.0, f64::max);
        let min = self.widths.iter().copied().fold(f64::INFINITY, f64::min);
        min >= max * 0.98
    }
    /// Largest width.
    pub fn max_width(&self) -> f64 {
        self.widths.iter().copied().fold(0.0, f64::max)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlatText {
    /// Top left corner.
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub color: [u8; 4],
    pub text: String,
    /// Font kind, alignment and box width (`None`: grows with the text), kept even when the formatting inside is
    /// converted to plain text.
    pub font: crate::text::FontKey,
    pub align: crate::text::Align,
    pub width: Option<f64>,
    /// The original text box, when the format keeps formatting natively ([`Content::TextFormatting`]).
    pub rich: Option<Text>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlatImage<'a> {
    /// x, y, w, h before rotation.
    pub rect: [f64; 4],
    /// Rotation around the center in radians.
    pub rotation: f64,
    /// Borrowed from the notebook, owned for pictures made during the export (rendered PDF backgrounds).
    pub bytes: Cow<'a, [u8]>,
    /// `png`, `jpg`, `gif` or `webp`.
    pub ext: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item<'a> {
    Stroke(FlatStroke),
    Text(FlatText),
    Image(FlatImage<'a>),
    /// A shape, kept because the format supports shapes ([`Content::Shapes`] native).
    Shape(Shape),
    /// Any other element the format declared native (comments, charts), moved like the page.
    Native(Element),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlatPage<'a> {
    /// Index of the notebook page it comes from.
    pub source_page: usize,
    pub w: f64,
    pub h: f64,
    /// An endless page kept as a canvas ([`Content::EndlessPages`] native): coordinates are the canvas', and `w`,
    /// `h` only frame the content.
    pub endless: bool,
    /// Top left corner of the region in item coordinates: `(0, 0)` unless the page is a kept canvas.
    pub origin: [f64; 2],
    /// Print frames of a kept canvas (x, y, w, h in item coordinates), in their order.
    pub frames: Vec<[f64; 4]>,
    pub background: Background,
    /// Bottom to top.
    pub items: Vec<Item<'a>>,
}

pub struct FlatNotebook<'a> {
    pub title: &'a str,
    pub pages: Vec<FlatPage<'a>>,
    file: &'a KritzelFile,
}

impl<'a> FlatNotebook<'a> {
    /// Bytes of a PDF source referenced by [`Background::Pdf`].
    pub fn pdf(&self, source: &str) -> Option<&'a [u8]> {
        self.file.entry(&format!("sources/{source}.pdf"))
    }
}

/// Kinds of content present on the chosen pages (empty `pages`: all), for the export dialog.
pub fn present(file: &KritzelFile, pages: &[usize]) -> BTreeSet<Content> {
    let mut found = BTreeSet::new();
    for (index, page) in file.meta.pages.iter().enumerate() {
        if !pages.is_empty() && !pages.contains(&index) {
            continue;
        }
        if page.endless == Some(true) {
            found.insert(Content::EndlessPages);
        }
        if page.extra.contains_key("src") {
            found.insert(Content::PdfBackgrounds);
        }
        if page.tpl != "BLANK" || crate::page_template::paper(page).is_some() {
            found.insert(Content::PaperTemplates);
        }
        for element in file.pages.get(&page.id).map_or(&[][..], |p| &p.elements) {
            match element {
                Element::Stroke(_) => {
                    found.insert(Content::Handwriting);
                }
                Element::Shape(_) => {
                    found.insert(Content::Shapes);
                }
                Element::Text(t) => {
                    found.insert(Content::Texts);
                    if t.extra.contains_key("rt") {
                        found.insert(Content::TextFormatting);
                    }
                }
                Element::Comment(_) => {
                    found.insert(Content::Comments);
                }
                Element::Diagram(_) => {
                    found.insert(Content::Charts);
                }
                Element::Image(i) => {
                    found.insert(if linked(i) {
                        Content::LinkedTables
                    } else {
                        Content::Images
                    });
                }
                _ => {}
            }
        }
    }
    found
}

fn linked(image: &crate::model::Image) -> bool {
    crate::chart::link_of(image).is_some()
        || crate::linked_table::link_of(image).is_some()
        || crate::markdown_card::is_note(image)
}

/// Flattens the chosen pages for a format with the given `support`.
pub fn flatten<'a>(
    file: &'a KritzelFile,
    options: &ExportOptions,
    support: impl Fn(Content) -> Support,
    report: &mut Report,
) -> Result<FlatNotebook<'a>, String> {
    let decide = |content: Content| mode(support(content), options.handling(content));
    // Comments can become text boxes wherever the format holds text, even if the user leaves the text boxes out.
    let text_possible = support(Content::Texts) == Support::Native;
    let mut used: BTreeSet<(Content, bool)> = BTreeSet::new();
    let endless = file.endless_data().unwrap_or_default();
    let glyphs = options.glyphs.clone().unwrap_or_default();
    // Comments keep the numbers the app shows: through the notebook, from top to bottom (`comments::document_numbers`).
    let numbers = crate::comments::document_numbers(file.meta.pages.iter().map(|p| {
        file.pages
            .get(&p.id)
            .map_or(&[][..], |p| p.elements.as_slice())
    }));
    let mut pages = Vec::new();
    for (index, page) in file.meta.pages.iter().enumerate() {
        if !options.pages.is_empty() && !options.pages.contains(&index) {
            continue;
        }
        let elements = file.pages.get(&page.id).map_or(&[][..], |p| &p.elements);
        let is_endless = page.endless == Some(true);
        let config = endless.config(&page.id);
        let paper = if decide(Content::PaperTemplates) == Mode::Drop {
            if page.tpl != "BLANK" {
                used.insert((Content::PaperTemplates, false));
            }
            Paper::blank()
        } else if is_endless {
            Paper {
                template: config.bg.clone(),
                spacing: 0.0,
                color: config.paper,
            }
        } else {
            Paper {
                template: page.tpl.clone(),
                spacing: crate::page_template::spacing(page),
                color: crate::page_template::paper(page),
            }
        };
        let mut background = Background::Paper(paper.clone());
        let mut items_below = Vec::new();
        if let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) {
            let pdf_index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            match decide(Content::PdfBackgrounds) {
                Mode::Native => {
                    background = Background::Pdf {
                        source: source.into(),
                        index: pdf_index,
                    }
                }
                Mode::Convert => {
                    used.insert((Content::PdfBackgrounds, true));
                    match pdf_page_image(file, source, pdf_index) {
                        Some(bytes) => items_below.push((bytes, [0.0, 0.0, page.w, page.h])),
                        None => report.note(
                            "Ein PDF-Hintergrund konnte nicht als Bild ausgegeben werden und fehlt.",
                        ),
                    }
                }
                Mode::Drop => {
                    used.insert((Content::PdfBackgrounds, false));
                }
            }
        }
        // Regions this page becomes, each with its offset.
        let regions: Vec<(f64, f64, f64, f64)> = if is_endless {
            match decide(Content::EndlessPages) {
                Mode::Drop => {
                    used.insert((Content::EndlessPages, false));
                    continue;
                }
                Mode::Native => {
                    let b = crate::endless::content_bounds(elements, &[]).unwrap_or(Bounds {
                        l: 0.0,
                        t: 0.0,
                        r: page.w,
                        b: page.h,
                    });
                    vec![(b.l, b.t, b.r - b.l, b.b - b.t)]
                }
                Mode::Convert => {
                    used.insert((Content::EndlessPages, true));
                    let frames = endless.export_frames(&page.id);
                    if frames.is_empty() {
                        let b = crate::endless::content_bounds(elements, &[])
                            .filter(Bounds::is_valid)
                            .unwrap_or(Bounds {
                                l: 0.0,
                                t: 0.0,
                                r: 595.0 - 2.0 * ENDLESS_MARGIN,
                                b: 842.0 - 2.0 * ENDLESS_MARGIN,
                            });
                        vec![(
                            b.l - ENDLESS_MARGIN,
                            b.t - ENDLESS_MARGIN,
                            b.r - b.l + 2.0 * ENDLESS_MARGIN,
                            b.b - b.t + 2.0 * ENDLESS_MARGIN,
                        )]
                    } else {
                        frames.iter().map(|f| (f.x, f.y, f.w, f.h)).collect()
                    }
                }
            }
        } else {
            vec![(0.0, 0.0, page.w, page.h)]
        };
        let keep_canvas = is_endless && decide(Content::EndlessPages) == Mode::Native;
        for (x0, y0, w, h) in regions {
            // A kept canvas keeps its coordinates; everything else moves to the region's top left corner.
            let (dx, dy) = if keep_canvas { (0.0, 0.0) } else { (-x0, -y0) };
            let mut items = Vec::new();
            for (bytes, rect) in &items_below {
                items.push(Item::Image(FlatImage {
                    rect: *rect,
                    rotation: 0.0,
                    bytes: Cow::Owned(bytes.clone()),
                    ext: "png",
                }));
            }
            for element in elements {
                flatten_element(
                    element,
                    file,
                    &numbers[index],
                    (dx, dy),
                    &decide,
                    text_possible,
                    &glyphs,
                    &mut items,
                    &mut used,
                    report,
                );
            }
            let frames = if keep_canvas {
                endless
                    .export_frames(&page.id)
                    .iter()
                    .map(|f| [f.x, f.y, f.w, f.h])
                    .collect()
            } else {
                Vec::new()
            };
            pages.push(FlatPage {
                source_page: index,
                w,
                h,
                endless: keep_canvas,
                origin: if keep_canvas { [x0, y0] } else { [0.0, 0.0] },
                frames,
                background: background.clone(),
                items,
            });
            report.count("Seiten");
        }
    }
    for (content, converted) in used {
        let what = match (converted, support(content)) {
            (true, Support::Convert(how)) => how,
            (true, _) => "umgewandelt",
            (false, Support::Unsupported) => "nicht möglich, weggelassen",
            (false, _) => "weggelassen",
        };
        report.note(format!("{}: {what}", content.label()));
    }
    if pages.is_empty() {
        return Err("Keine Seite zum Exportieren.".into());
    }
    Ok(FlatNotebook {
        title: &file.meta.title,
        pages,
        file,
    })
}

/// PNG of a PDF page (needs the `pdf` feature).
#[allow(unused_variables)]
fn pdf_page_image(file: &KritzelFile, source: &str, index: usize) -> Option<Vec<u8>> {
    #[cfg(feature = "pdf")]
    {
        let bytes = file.entry(&format!("sources/{source}.pdf"))?.to_vec();
        let raster = crate::pdf::render_page(std::sync::Arc::new(bytes), index, 2000).ok()?;
        crate::pdf::raster_png(&raster).ok()
    }
    #[cfg(not(feature = "pdf"))]
    None
}

/// Per-point widths of a Kritzel stroke (page points).
pub fn stroke_widths(pen: &str, w: f64, p: &[f64]) -> Vec<f64> {
    p.as_chunks::<3>()
        .0
        .iter()
        .map(|c| w * f64::from(width_factor(pen, c[2] as f32)))
        .collect()
}

fn tool_of(pen: &str) -> Tool {
    match pen {
        "HIGHLIGHTER" => Tool::Highlighter,
        "PENCIL" => Tool::Pencil,
        _ => Tool::Pen,
    }
}

fn opaque_if_marker(color: [u8; 4], tool: Tool) -> [u8; 4] {
    if tool == Tool::Highlighter {
        [color[0], color[1], color[2], 255]
    } else {
        color
    }
}

fn flat_stroke(s: &crate::model::Stroke, (dx, dy): (f64, f64)) -> Option<FlatStroke> {
    let points: Vec<[f64; 2]> =
        s.p.as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0] + dx, c[1] + dy])
            .collect();
    if points.is_empty() || points.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let tool = tool_of(&s.pen);
    Some(FlatStroke {
        widths: stroke_widths(&s.pen, s.w, &s.p),
        points,
        color: opaque_if_marker(units::rgba(s.c), tool),
        tool,
        dash: s.d,
    })
}

#[allow(clippy::too_many_arguments)]
fn flatten_element<'a>(
    element: &'a Element,
    file: &'a KritzelFile,
    comment_numbers: &[(String, u32)],
    offset: (f64, f64),
    decide: &dyn Fn(Content) -> Mode,
    text_possible: bool,
    glyphs: &crate::diagram::Glyphs,
    items: &mut Vec<Item<'a>>,
    used: &mut BTreeSet<(Content, bool)>,
    report: &mut Report,
) {
    let (dx, dy) = offset;
    match element {
        Element::Stroke(s) => {
            if decide(Content::Handwriting) == Mode::Drop {
                used.insert((Content::Handwriting, false));
            } else if let Some(stroke) = flat_stroke(s, offset) {
                items.push(Item::Stroke(stroke));
            }
        }
        Element::Shape(s) => match decide(Content::Shapes) {
            Mode::Native => items.push(Item::Shape(moved_shape(s, offset))),
            Mode::Convert => {
                used.insert((Content::Shapes, true));
                let tool = tool_of(&s.pen);
                let width = s.w * f64::from(width_factor(&s.pen, 0.5));
                // Hand-drawn shapes go out as drawn (`sketch`).
                let clean =
                    crate::geom::visible_paths(s).unwrap_or_else(|| crate::geom::base_paths(s));
                for path in crate::sketch::drawn_paths(s, clean) {
                    if path.is_empty() {
                        continue;
                    }
                    items.push(Item::Stroke(FlatStroke {
                        widths: vec![width; path.len()],
                        points: path.iter().map(|p| [p[0] + dx, p[1] + dy]).collect(),
                        color: opaque_if_marker(units::rgba(s.c), tool),
                        tool,
                        dash: s.d,
                    }));
                }
            }
            Mode::Drop => {
                used.insert((Content::Shapes, false));
            }
        },
        Element::Text(t) => {
            if decide(Content::Texts) != Mode::Native {
                used.insert((Content::Texts, false));
                return;
            }
            let rich = t.extra.contains_key("rt");
            let mode = if rich {
                decide(Content::TextFormatting)
            } else {
                Mode::Native
            };
            if rich && mode != Mode::Native {
                used.insert((Content::TextFormatting, mode == Mode::Convert));
            }
            if mode == Mode::Drop {
                return;
            }
            let format = crate::text::TextFormat::read(t);
            items.push(Item::Text(FlatText {
                x: t.x + dx,
                y: t.y + dy,
                size: t.size,
                color: units::rgba(t.c),
                text: t.text.clone(),
                font: format.font(),
                align: format.align.unwrap_or_default(),
                width: format.width,
                rich: (rich && mode == Mode::Native).then(|| {
                    let mut moved = t.clone();
                    moved.x += dx;
                    moved.y += dy;
                    moved
                }),
            }));
        }
        Element::Image(i) => {
            if !linked(i) && decide(Content::Images) != Mode::Native {
                used.insert((Content::Images, false));
                return;
            }
            if linked(i) {
                match decide(Content::LinkedTables) {
                    Mode::Drop => {
                        used.insert((Content::LinkedTables, false));
                        return;
                    }
                    Mode::Convert => {
                        used.insert((Content::LinkedTables, true));
                    }
                    Mode::Native => {}
                }
            }
            let Some(bytes) = file.entry(&format!("images/{}", i.file)) else {
                report.note("Ein Bild fehlt im Heft und wurde übersprungen.");
                return;
            };
            let Some(ext) = units::image_extension(bytes) else {
                report.note("Ein Bild in einem unbekannten Format wurde übersprungen.");
                return;
            };
            items.push(Item::Image(FlatImage {
                rect: [i.x + dx, i.y + dy, i.w, i.h],
                rotation: i.rotation(),
                bytes: Cow::Borrowed(bytes),
                ext,
            }));
        }
        Element::Comment(c) => match decide(Content::Comments) {
            Mode::Native => items.push(Item::Native(moved(element, offset))),
            Mode::Convert if text_possible => {
                used.insert((Content::Comments, true));
                let n = comment_numbers
                    .iter()
                    .find(|(id, _)| *id == c.id)
                    .map_or(c.n, |(_, n)| *n as f64);
                let text = match c.text.as_deref().map(str::trim) {
                    Some(text) if !text.is_empty() => format!("[{n}] {text}"),
                    _ => format!("[{n}]"),
                };
                items.push(Item::Text(FlatText {
                    x: c.x + dx,
                    y: c.y + dy,
                    size: 10.0,
                    color: c.col.map_or([0xE0, 0x8A, 0x00, 255], units::rgba),
                    text,
                    font: Default::default(),
                    align: Default::default(),
                    width: None,
                    rich: None,
                }));
            }
            _ => {
                used.insert((Content::Comments, false));
            }
        },
        Element::Diagram(d) => match decide(Content::Charts) {
            Mode::Native => items.push(Item::Native(moved(element, offset))),
            Mode::Convert => {
                used.insert((Content::Charts, true));
                let geo = crate::diagram::Geo::from_element(d);
                // Printed letters are areas; a format without shapes gets them as handwriting.
                let drawing = if decide(Content::Shapes) == Mode::Native {
                    crate::diagram::draw(&geo, glyphs)
                } else {
                    crate::diagram::build(&geo, glyphs).into()
                };
                for s in &drawing.strokes {
                    if let Some(stroke) = flat_stroke(s, offset) {
                        items.push(Item::Stroke(stroke));
                    }
                }
                for text in &drawing.print {
                    items.push(Item::Shape(moved_shape(
                        &text.shape(geo.id.clone()),
                        offset,
                    )));
                }
            }
            Mode::Drop => {
                used.insert((Content::Charts, false));
            }
        },
        Element::Unknown(_) => {
            report.note("Unbekannte Elemente aus neueren Kritzel-Versionen wurden weggelassen.")
        }
    }
}

fn moved_shape(s: &Shape, (dx, dy): (f64, f64)) -> Shape {
    let mut s = s.clone();
    for pair in s.p.as_chunks_mut::<2>().0 {
        pair[0] += dx;
        pair[1] += dy;
    }
    s
}

/// The element moved by `offset` (comments and charts: their anchor).
fn moved(element: &Element, (dx, dy): (f64, f64)) -> Element {
    let mut element = element.clone();
    match &mut element {
        Element::Comment(c) => {
            c.x += dx;
            c.y += dy;
        }
        Element::Diagram(d) => {
            d.x += dx;
            d.y += dy;
        }
        _ => {}
    }
    element
}
