//! SVG export: one vector file per page (`Heft.svg`, `Heft-2.svg`, …), for web pages, LaTeX, Inkscape or slides.
//!
//! | Kritzel | SVG |
//! |---|---|
//! | paper page | `svg` of the page size in `pt`, the paper color as a rectangle, the template's lines and dots |
//! | endless page | one file per print frame, or one around the content (36 pt margin) |
//! | stroke | `path`s with round caps; pressure as sections of equal width along the smoothed center line |
//! | highlighter | translucent `path` (`marker::ALPHA`) |
//! | shape | its outline (`geom::base_paths`), fill, dashes; math symbols as filled areas |
//! | text box | `text` per laid-out fragment (`text::layout_text`): font, size, bold, italic, color, highlight, underline, strike-through, box background and border |
//! | picture, linked table | `image` with a data URL, turned |
//! | PDF page | picture of the page (needs the `pdf` feature) |
//! | comment, chart | text box with its number, strokes — or left out, as chosen |

#[cfg(test)]
mod tests;

use super::flatten::{self, Background, FlatPage, FlatStroke, FlatText, Item};
use super::format::{
    Content, ExportOptions, Exported, ExportedFile, Exporter, FormatInfo, Report, Support,
};
use super::units::{self, num, xml_escape};
use crate::ink_geometry::{centerline, width_factor, Point};
use crate::model::{Shape, Text};
use crate::text::{layout_text, EstimateMeasure, FontKey, TextFormat};
use crate::KritzelFile;
use std::fmt::Write;

pub struct Svg;
pub static SVG: Svg = Svg;

static INFO: FormatInfo = FormatInfo {
    id: "svg",
    name: "SVG",
    extensions: &["svg"],
    hint: "Vektorgrafik, eine Datei pro Seite, z. B. für Webseiten, LaTeX oder Inkscape",
};

impl Exporter for Svg {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn support(&self, content: Content) -> Support {
        match content {
            Content::Handwriting
            | Content::Texts
            | Content::Images
            | Content::Shapes
            | Content::TextFormatting
            | Content::LinkedTables
            | Content::PaperTemplates => Support::Native,
            Content::Comments => Support::Convert("als Textfeld mit Nummer"),
            Content::Charts => Support::Convert("als Striche"),
            Content::PdfBackgrounds => Support::Convert("als Bild"),
            Content::EndlessPages => {
                Support::Convert("als Seiten pro Druckrahmen bzw. um den Inhalt")
            }
        }
    }

    fn export(&self, file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
        let mut report = Report::default();
        let flat = flatten::flatten(file, options, |c| self.support(c), &mut report)?;
        let single = flat.pages.len() == 1;
        let files = flat
            .pages
            .iter()
            .enumerate()
            .map(|(i, page)| ExportedFile {
                // The first page keeps the chosen name, the others get their number.
                suffix: if single || i == 0 {
                    String::new()
                } else {
                    format!("-{}", i + 1)
                },
                bytes: page_svg(page, flat.title, i + 1).into_bytes(),
            })
            .collect();
        Ok(Exported { files, report })
    }
}

/// `#rrggbb` and the opacity of a Kritzel RGBA color.
fn paint([r, g, b, a]: [u8; 4]) -> (String, f64) {
    (format!("#{r:02x}{g:02x}{b:02x}"), a as f64 / 255.0)
}

fn opacity_attr(name: &str, alpha: f64) -> String {
    if alpha >= 0.999 {
        String::new()
    } else {
        format!(" {name}=\"{}\"", num(alpha))
    }
}

fn path_data(points: &[[f64; 2]]) -> String {
    let mut d = String::new();
    for (i, p) in points.iter().enumerate() {
        let _ = write!(
            d,
            "{}{} {}",
            if i == 0 { "M" } else { " L" },
            num(p[0]),
            num(p[1])
        );
    }
    if points.len() == 1 {
        // A dot: a zero-length line drawn with round caps.
        d.push_str(" h 0.01");
    }
    d
}

/// Page as an SVG document.
pub fn page_svg(page: &FlatPage<'_>, title: &str, number: usize) -> String {
    let (w, h) = (page.w, page.h);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\">",
        w = num(w),
        h = num(h)
    );
    let _ = writeln!(out, "<title>{} – {number}</title>", xml_escape(title));
    let paper = match &page.background {
        Background::Paper(p) => Some(p),
        Background::Pdf { .. } => None,
    };
    let paper_color = paper.and_then(|p| p.color).unwrap_or(0xFF_FFFF);
    let _ = writeln!(
        out,
        "<rect width=\"{}\" height=\"{}\" fill=\"#{paper_color:06x}\"/>",
        num(w),
        num(h)
    );
    if let Some(p) = paper {
        pattern(&mut out, &p.template, w, h, p.spacing, paper_color);
    }
    for item in &page.items {
        match item {
            Item::Stroke(s) => stroke(&mut out, s),
            Item::Text(t) => text(&mut out, t),
            Item::Image(i) => {
                let [x, y, iw, ih] = i.rect;
                let mime = match i.ext {
                    "jpg" => "image/jpeg",
                    "gif" => "image/gif",
                    "webp" => "image/webp",
                    _ => "image/png",
                };
                let turn = if i.rotation.abs() > 1e-6 {
                    format!(
                        " transform=\"rotate({} {} {})\"",
                        num(i.rotation.to_degrees()),
                        num(x + iw / 2.0),
                        num(y + ih / 2.0)
                    )
                } else {
                    String::new()
                };
                let _ = writeln!(
                    out,
                    "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\"{turn} \
                     xlink:href=\"data:{mime};base64,{}\"/>",
                    num(x),
                    num(y),
                    num(iw),
                    num(ih),
                    units::base64_encode(&i.bytes)
                );
            }
            Item::Shape(s) => shape(&mut out, s),
            // Comments and charts are converted by `flatten`.
            Item::Native(_) => {}
        }
    }
    out.push_str("</svg>\n");
    out
}

/// Lines and dots of the paper template, in the colors the app derives from the paper color.
fn pattern(out: &mut String, tpl: &str, w: f64, h: f64, spacing: f64, paper: u32) {
    let marks = crate::paper::pattern(tpl, w, h, spacing);
    if marks.is_empty() {
        return;
    }
    let colors = crate::paper::colors_for(tpl, paper);
    out.push_str("<g fill=\"none\" stroke-linecap=\"butt\">\n");
    for mark in marks {
        match mark {
            crate::paper::Mark::Line {
                a,
                b,
                role,
                width,
                dash,
                ..
            } => {
                let dash = dash
                    .map(|[on, off]| format!(" stroke-dasharray=\"{} {}\"", num(on), num(off)))
                    .unwrap_or_default();
                let _ = writeln!(
                    out,
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#{:06x}\" stroke-width=\"{}\"{dash}/>",
                    num(a[0]),
                    num(a[1]),
                    num(b[0]),
                    num(b[1]),
                    colors.of(role),
                    num(width)
                );
            }
            crate::paper::Mark::Dot { at, r, role } => {
                let _ = writeln!(
                    out,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#{:06x}\"/>",
                    num(at[0]),
                    num(at[1]),
                    num(r),
                    colors.of(role)
                );
            }
            crate::paper::Mark::Rect {
                min,
                size,
                role,
                width,
            } => {
                let _ = writeln!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" stroke=\"#{:06x}\" stroke-width=\"{}\"/>",
                    num(min[0]),
                    num(min[1]),
                    num(size[0]),
                    num(size[1]),
                    colors.of(role),
                    num(width)
                );
            }
        }
    }
    out.push_str("</g>\n");
}

/// `stroke-dasharray` of a line style, empty for a solid line.
fn dash_attr(kind: Option<i64>, width: f64) -> String {
    match kind.unwrap_or(0) & 0xF {
        1 => format!(
            " stroke-dasharray=\"{} {}\"",
            num(width * 3.0),
            num(width * 2.0)
        ),
        2 => format!(" stroke-dasharray=\"0 {}\"", num(width * 2.0)),
        3 => format!(
            " stroke-dasharray=\"{} {} 0 {}\"",
            num(width * 3.0),
            num(width * 2.0),
            num(width * 2.0)
        ),
        _ => String::new(),
    }
}

fn stroke(out: &mut String, s: &FlatStroke) {
    let (color, mut alpha) = paint(s.color);
    let marker = s.tool == super::builder::Tool::Highlighter;
    if marker {
        alpha *= crate::marker::ALPHA as f64;
    }
    if s.points.is_empty() || alpha <= 0.0 {
        return;
    }
    let width = s.max_width().max(0.1);
    // A dashed line has one width: a new one would start the pattern again.
    let dash = dash_attr(s.dash, width);
    if marker || s.uniform() || s.points.len() < 3 || !dash.is_empty() {
        let _ = writeln!(
            out,
            "<path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\" stroke-linecap=\"round\" \
             stroke-linejoin=\"round\"{dash}{}/>",
            path_data(&s.points),
            num(width),
            opacity_attr("stroke-opacity", alpha)
        );
        return;
    }
    // Pressure: the smoothed center line in sections of equal width (0.05 pt steps), like the vector PDF.
    const SCALE: f32 = 4.0;
    let points: Vec<Point> = s
        .points
        .iter()
        .zip(&s.widths)
        .map(|(p, w)| {
            Point::new(
                p[0] as f32 * SCALE,
                p[1] as f32 * SCALE,
                (*w as f32 / 2.0).max(0.15) * SCALE,
            )
        })
        .collect();
    let line = centerline(&points);
    let _ = writeln!(
        out,
        "<g fill=\"none\" stroke=\"{color}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}>",
        opacity_attr("stroke-opacity", alpha)
    );
    let at = |p: &Point| [(p.x / SCALE) as f64, (p.y / SCALE) as f64];
    let mut section: Vec<[f64; 2]> = Vec::new();
    let mut current: Option<f64> = None;
    let flush = |out: &mut String, section: &[[f64; 2]], width: Option<f64>| {
        if let (Some(width), true) = (width, section.len() >= 2) {
            let _ = writeln!(
                out,
                "<path d=\"{}\" stroke-width=\"{}\"/>",
                path_data(section),
                num(width)
            );
        }
    };
    for pair in line.windows(2) {
        let width =
            (((pair[0].radius + pair[1].radius) / SCALE * 20.0).round() / 20.0).max(0.2) as f64;
        if current != Some(width) {
            flush(out, &section, current);
            section = vec![at(&pair[0])];
            current = Some(width);
        }
        section.push(at(&pair[1]));
    }
    flush(out, &section, current);
    out.push_str("</g>\n");
}

fn shape(out: &mut String, s: &Shape) {
    let (color, mut alpha) = paint(units::rgba(s.c));
    if s.pen == "HIGHLIGHTER" {
        alpha *= crate::marker::ALPHA as f64;
    }
    let width = (s.w * f64::from(width_factor(&s.pen, 0.5))).max(0.2);
    // A paint bucket fill: one area with its holes (even-odd), no outline.
    if let Some(rings) = crate::region_fill::rings_of(s) {
        if let Some((lines, color, line_width)) = crate::sketch::pattern_fill(s) {
            let (stroke, stroke_alpha) = paint(units::rgba(color));
            for line in lines.iter().filter(|l| l.len() >= 2) {
                let _ = writeln!(
                    out,
                    "<path d=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\"{}/>",
                    path_data(line),
                    num(line_width),
                    opacity_attr("stroke-opacity", stroke_alpha)
                );
            }
            return;
        }
        if let Some(fill) = s.f {
            let (fill, fill_alpha) = paint(units::rgba(fill));
            let d: Vec<String> = rings
                .iter()
                .map(|r| format!("{} Z", path_data(r)))
                .collect();
            if fill_alpha > 0.0 {
                let _ = writeln!(
                    out,
                    "<path d=\"{}\" fill=\"{fill}\" fill-rule=\"evenodd\"{}/>",
                    d.join(" "),
                    opacity_attr("fill-opacity", fill_alpha)
                );
            }
        }
        return;
    }
    // Math symbols as typeset: filled areas.
    if s.pen != "HIGHLIGHTER" {
        if let Some(path) = crate::math_shapes::operator_outline(&s.k, &s.p) {
            use crate::math_shapes::OperatorPath;
            let mut d = String::new();
            for command in path {
                match command {
                    OperatorPath::Move([x, y]) => {
                        let _ = write!(d, "M{} {}", num(x), num(y));
                    }
                    OperatorPath::Line([x, y]) => {
                        let _ = write!(d, "L{} {}", num(x), num(y));
                    }
                    OperatorPath::Cubic([ax, ay], [bx, by], [x, y]) => {
                        let _ = write!(
                            d,
                            "C{} {} {} {} {} {}",
                            num(ax),
                            num(ay),
                            num(bx),
                            num(by),
                            num(x),
                            num(y)
                        );
                    }
                    OperatorPath::Close => d.push('Z'),
                }
            }
            let _ = writeln!(
                out,
                r#"<path d="{d}" fill="{color}"{}/>"#,
                opacity_attr("fill-opacity", alpha)
            );
            return;
        }
        if let Some(polygons) = crate::geom::math_fill(&s.k, &s.p, s.w) {
            for poly in polygons.iter().filter(|p| p.len() >= 3) {
                let _ = writeln!(
                    out,
                    "<path d=\"{} Z\" fill=\"{color}\"{}/>",
                    path_data(poly),
                    opacity_attr("fill-opacity", alpha)
                );
            }
            return;
        }
    }
    let paths = crate::geom::base_paths(s);
    // The filled area under a curve of a coordinate system.
    let (polygons, area_color) = crate::signal::drawn_fill(s);
    let (area_fill, area_alpha) = paint(units::rgba(area_color));
    for poly in polygons.iter().filter(|p| p.len() >= 3) {
        let _ = writeln!(
            out,
            "<path d=\"{} Z\" fill=\"{area_fill}\"{}/>",
            path_data(poly),
            opacity_attr("fill-opacity", area_alpha)
        );
    }
    // A hand-drawn shape with a pattern fill: hatch lines instead of a filled area (`sketch`).
    let pattern = crate::sketch::pattern_fill(s);
    if let Some((lines, color, line_width)) = &pattern {
        let (stroke, stroke_alpha) = paint(units::rgba(*color));
        for line in lines.iter().filter(|l| l.len() >= 2) {
            let _ = writeln!(
                out,
                "<path d=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\"{}/>",
                path_data(line),
                num(*line_width),
                opacity_attr("stroke-opacity", stroke_alpha)
            );
        }
    }
    if let (Some(fill), Some(first), None) = (s.f, paths.first(), &pattern) {
        let closed = first.len() > 2
            && first
                .first()
                .zip(first.last())
                .is_some_and(|(a, b)| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01);
        let (fill, fill_alpha) = paint(units::rgba(fill));
        if closed && fill_alpha > 0.0 {
            let _ = writeln!(
                out,
                "<path d=\"{} Z\" fill=\"{fill}\"{}/>",
                path_data(first),
                opacity_attr("fill-opacity", fill_alpha)
            );
        }
    }
    if alpha <= 0.0 {
        return;
    }
    let dash = dash_attr(s.d, width);
    let drawn = crate::sketch::drawn_paths(s, crate::geom::visible_paths(s).unwrap_or(paths));
    for path in drawn.iter().filter(|p| p.len() >= 2) {
        let _ = writeln!(
            out,
            "<path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\" stroke-linecap=\"round\" \
             stroke-linejoin=\"round\"{dash}{}/>",
            path_data(path),
            num(width),
            opacity_attr("stroke-opacity", alpha)
        );
    }
}

fn family(key: FontKey) -> &'static str {
    match key {
        FontKey::Sans => "Inter, Helvetica, Arial, sans-serif",
        FontKey::Serif => "'Noto Serif', Georgia, serif",
        FontKey::Mono => "'DejaVu Sans Mono', Consolas, monospace",
        FontKey::Hand => "Caveat, 'Comic Sans MS', cursive",
    }
}

/// The text box as Kritzel lays it out: one `text` per fragment, at its baseline.
fn text(out: &mut String, t: &FlatText) {
    let element = match &t.rich {
        Some(rich) => rich.clone(),
        None => {
            let mut element = Text {
                id: String::new(),
                text: t.text.clone(),
                x: t.x,
                y: t.y,
                size: t.size,
                c: units::argb(t.color[0], t.color[1], t.color[2], t.color[3]),
                extra: Default::default(),
            };
            let mut format = TextFormat::read(&element);
            format.font = Some(t.font);
            format.align = Some(t.align);
            format.width = t.width;
            format.write(&mut element);
            element
        }
    };
    let format = TextFormat::read(&element);
    let layout = layout_text(&element, &format, &EstimateMeasure);
    if let Some(bg) = format.bg {
        let (fill, alpha) = paint(units::rgba(bg));
        let _ = writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\"{}/>",
            num(element.x),
            num(element.y),
            num(layout.w),
            num(layout.h),
            opacity_attr("fill-opacity", alpha)
        );
    }
    if let Some(border) = format.border {
        let (stroke, alpha) = paint(units::rgba(border.c));
        let _ = writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{}\"{}/>",
            num(element.x),
            num(element.y),
            num(layout.w),
            num(layout.h),
            num(border.w),
            opacity_attr("stroke-opacity", alpha)
        );
    }
    let (ox, oy) = (element.x + layout.pad, element.y + layout.pad);
    for line in &layout.lines {
        for frag in &line.frags {
            if frag.s.trim().is_empty() {
                continue;
            }
            let size = frag.font.size;
            let (x, base) = (ox + line.dx + frag.x, oy + line.base);
            if let Some(hl) = frag.style.hl {
                let (fill, alpha) = paint(units::rgba(hl));
                let _ = writeln!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\"{}/>",
                    num(x),
                    num(base - size * 0.92),
                    num(frag.w),
                    num(size * 1.15),
                    opacity_attr("fill-opacity", alpha)
                );
            }
            let (fill, alpha) = paint(units::rgba(frag.style.c.unwrap_or(element.c)));
            let mut decoration = Vec::new();
            if frag.style.u {
                decoration.push("underline");
            }
            if frag.style.st {
                decoration.push("line-through");
            }
            let _ = writeln!(
                out,
                "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\"{}{}{} fill=\"{fill}\"{} xml:space=\"preserve\">{}</text>",
                num(x),
                num(base),
                family(frag.font.key),
                num(size),
                if frag.font.bold { " font-weight=\"bold\"" } else { "" },
                if frag.font.italic { " font-style=\"italic\"" } else { "" },
                if decoration.is_empty() {
                    String::new()
                } else {
                    format!(" text-decoration=\"{}\"", decoration.join(" "))
                },
                opacity_attr("fill-opacity", alpha),
                xml_escape(&frag.s)
            );
        }
    }
}
