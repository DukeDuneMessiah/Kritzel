//! [`NotebookBuilder`]: the only way importers write a notebook. It hides archive details (ids, `doc.json`, PDF
//! sources, images, endless data, pen names and their pressure curves) so a format folder only maps its own model.

use super::format::{ImportContext, Imported, Report};
use super::units;
use crate::model::{DocMeta, Element, Extra, Image, Page, PageRef, Stroke, Text};
use crate::KritzelFile;

/// Which tool drew a stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Pencil,
    Highlighter,
}

/// Stroke width in page points.
#[derive(Clone, Debug, PartialEq)]
pub enum Widths {
    /// Same width along the whole stroke.
    Uniform(f64),
    /// One width per point (pressure-sensitive pens). Missing values repeat the last one.
    PerPoint(Vec<f64>),
}

/// A stroke as a foreign format describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    /// Points in page points (x, y).
    pub points: Vec<[f64; 2]>,
    pub widths: Widths,
    /// RGBA.
    pub color: [u8; 4],
    pub tool: Tool,
}

/// Paper of a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    /// Kritzel template id (`paper::STYLES`, e.g. `"LINED"`); unknown ids become blank paper.
    pub template: String,
    /// Line or grid spacing in page points, `0.0` for the template's default.
    pub spacing: f64,
    /// Paper color 0xRRGGBB, `None` for white.
    pub color: Option<u32>,
}

impl Paper {
    pub fn blank() -> Self {
        Paper {
            template: "BLANK".into(),
            spacing: 0.0,
            color: None,
        }
    }
}

/// Formatting of an imported text box beyond size and color.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub font: Option<crate::text::FontKey>,
    pub align: Option<crate::text::Align>,
    /// Box width in points (wraps the text); `None` grows with the text.
    pub width: Option<f64>,
}

/// Size limits of a page in points (`page_template::paper_page`).
const MIN_PAGE: f64 = 20.0;
const MAX_PAGE: f64 = 14_400.0;

/// Builds a new notebook page by page. Elements go onto the page added last.
pub struct NotebookBuilder {
    file: KritzelFile,
    page: Option<String>,
    next_page: usize,
    next_element: usize,
    sources: Vec<(String, Vec<u8>)>,
    /// Settings of the endless pages (background, paper, print frames), written into `endless.json` at the end.
    endless: Vec<(String, crate::endless::Config)>,
    report: Report,
}

impl NotebookBuilder {
    pub fn new(context: &ImportContext) -> Self {
        let meta = DocMeta {
            id: context.id.clone(),
            title: context.title.clone(),
            folder: String::new(),
            created: context.now,
            modified: context.now,
            sources: vec![],
            pages: vec![],
            extra: [("version".into(), 1.into())].into_iter().collect(),
        };
        NotebookBuilder {
            file: KritzelFile::new(meta),
            page: None,
            next_page: 1,
            next_element: 1,
            sources: Vec::new(),
            endless: Vec::new(),
            report: Report::default(),
        }
    }

    /// Notices and counts that end up in the import summary.
    pub fn report(&mut self) -> &mut Report {
        &mut self.report
    }

    /// Id of the page added last.
    pub fn current_page(&self) -> Option<&str> {
        self.page.as_deref()
    }

    fn page_id(&mut self) -> String {
        let id = format!("p{}", self.next_page);
        self.next_page += 1;
        id
    }

    fn element_id(&mut self) -> String {
        let id = format!("im{}", self.next_element);
        self.next_element += 1;
        id
    }

    fn clamp_size(&mut self, w: f64, h: f64) -> (f64, f64) {
        let clamp = |v: f64| {
            if v.is_finite() {
                v.clamp(MIN_PAGE, MAX_PAGE)
            } else {
                595.0
            }
        };
        let (cw, ch) = (clamp(w), clamp(h));
        if (cw, ch) != (w, h) {
            self.report
                .note("Eine Seite hatte eine ungültige Grösse und wurde angepasst.");
        }
        (cw, ch)
    }

    fn push_page(&mut self, page: PageRef) -> String {
        let id = page.id.clone();
        self.file.meta.pages.push(page);
        self.file.pages.insert(id.clone(), Page::default());
        self.page = Some(id.clone());
        self.report.count("Seiten");
        id
    }

    /// New paper page of `w` × `h` points.
    pub fn paper_page(&mut self, w: f64, h: f64, paper: &Paper) -> String {
        let (w, h) = self.clamp_size(w, h);
        let id = self.page_id();
        let template = if crate::paper::known(&paper.template) {
            paper.template.as_str()
        } else {
            self.report.note(format!(
                "Die Papiervorlage „{}“ gibt es in Kritzel nicht; die Seite ist leer.",
                paper.template
            ));
            "BLANK"
        };
        let spacing = if paper.spacing.is_finite() && (0.0..=200.0).contains(&paper.spacing) {
            paper.spacing
        } else {
            0.0
        };
        let page = crate::page_template::paper_page(
            &id,
            w,
            h,
            template,
            spacing,
            paper.color.filter(|&c| c <= 0xFF_FFFF),
        )
        .unwrap_or_else(|_| PageRef {
            id: id.clone(),
            w,
            h,
            tpl: "BLANK".into(),
            endless: None,
            extra: Extra::new(),
        });
        self.push_page(page)
    }

    /// New endless page (unbounded canvas) with the given paper.
    pub fn endless_page(&mut self, paper: &Paper) -> String {
        let id = self.page_id();
        let mut page = crate::endless::new_page(id.clone());
        let bg = if crate::paper::known(&paper.template) {
            paper.template.clone()
        } else {
            "BLANK".into()
        };
        page.tpl = bg.clone();
        self.endless.push((
            id.clone(),
            crate::endless::Config {
                bg,
                paper: paper.color.filter(|&c| c < 0xFF_FFFF),
                ..Default::default()
            },
        ));
        self.push_page(page)
    }

    /// Adds a print frame (a region printed and exported as one page) to the current endless page. On a paper page
    /// it is reported and skipped.
    pub fn print_frame(&mut self, rect: [f64; 4]) {
        let [x, y, w, h] = rect;
        let current = self.page.clone();
        let Some((_, config)) = self
            .endless
            .iter_mut()
            .find(|(id, _)| Some(id) == current.as_ref())
        else {
            self.report
                .note("Rahmen gibt es nur auf Endlosseiten; sie wurden übersprungen.");
            return;
        };
        let frame = crate::endless::Frame {
            id: format!("fr{}", config.frames.len() + 1),
            x,
            y,
            w,
            h,
            fmt: None,
            n: (config.frames.len() + 1) as f64,
            extra: Extra::new(),
        };
        if frame.valid() {
            config.frames.push(frame);
            config.show = true;
            self.report.count("Rahmen");
        }
    }

    /// Stores a PDF once (identical bytes are shared) and returns its source id for [`Self::pdf_page`].
    pub fn pdf_source(&mut self, bytes: Vec<u8>) -> Result<String, String> {
        if !bytes.starts_with(b"%PDF-") {
            return Err("Die Datei ist keine PDF.".into());
        }
        if let Some((id, _)) = self.sources.iter().find(|(_, b)| *b == bytes) {
            return Ok(id.clone());
        }
        let id = format!("src{}", self.sources.len() + 1);
        self.file
            .set_entry(&format!("sources/{id}.pdf"), bytes.clone());
        self.file.meta.sources.push(id.clone());
        self.sources.push((id.clone(), bytes));
        Ok(id)
    }

    /// New page showing page `index` (from 0) of a PDF stored with [`Self::pdf_source`].
    pub fn pdf_page(&mut self, w: f64, h: f64, source: &str, index: usize) -> String {
        let (w, h) = self.clamp_size(w, h);
        let id = self.page_id();
        let mut extra = Extra::new();
        extra.insert("src".into(), source.into());
        extra.insert("idx".into(), index.into());
        self.push_page(PageRef {
            id,
            w,
            h,
            tpl: "BLANK".into(),
            endless: None,
            extra,
        })
    }

    fn push(&mut self, element: Element, kind: &'static str) {
        let Some(page) = self.page.clone() else {
            // Importers add a page first; elements before any page have nowhere to go.
            self.report
                .note("Inhalt ausserhalb einer Seite wurde übersprungen.");
            return;
        };
        if let Some(p) = self.file.pages.get_mut(&page) {
            p.elements.push(element);
            self.report.count(kind);
        }
    }

    /// Adds any Kritzel element with a fresh id (for formats that map onto shapes, charts, …).
    pub fn element(&mut self, mut element: Element) {
        let id = self.element_id();
        element.set_id(id);
        let kind = match &element {
            Element::Stroke(_) => "Striche",
            Element::Shape(_) => "Formen",
            Element::Text(_) => "Textfelder",
            Element::Image(_) => "Bilder",
            Element::Comment(_) => "Kommentare",
            Element::Diagram(_) => "Diagramme",
            Element::Unknown(_) => "Andere",
        };
        self.push(element, kind);
    }

    /// Adds a stroke. Pressure is mapped onto a Kritzel pen whose width curve can reproduce it.
    pub fn stroke(&mut self, ink: &Ink) {
        let points: Vec<[f64; 2]> = ink
            .points
            .iter()
            .copied()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .collect();
        if points.is_empty() {
            return;
        }
        let (pen, w, pressures) = pen_for(ink.tool, &ink.widths, points.len());
        let [r, g, b, a] = ink.color;
        // The highlighter's transparency comes from Kritzel's marker (`marker::ALPHA`), not from the color.
        let a = if ink.tool == Tool::Highlighter {
            255
        } else {
            a
        };
        let mut p = Vec::with_capacity(points.len() * 3);
        for (point, pressure) in points.iter().zip(pressures) {
            p.extend([point[0], point[1], pressure]);
        }
        let id = self.element_id();
        self.push(
            Element::Stroke(Stroke {
                id,
                pen: pen.into(),
                c: units::argb(r, g, b, a),
                w,
                p,
                d: None,
                extra: Extra::new(),
            }),
            "Striche",
        );
    }

    /// Adds a plain text box; `x`, `y` is its top left corner, `size` the font size in points.
    pub fn text(&mut self, x: f64, y: f64, size: f64, color: [u8; 4], text: &str) {
        self.text_styled(x, y, size, color, text, TextStyle::default());
    }

    /// Like [`Self::text`], with a font kind, alignment and box width.
    pub fn text_styled(
        &mut self,
        x: f64,
        y: f64,
        size: f64,
        color: [u8; 4],
        text: &str,
        style: TextStyle,
    ) {
        if text.trim().is_empty() || !x.is_finite() || !y.is_finite() {
            return;
        }
        let size = if size.is_finite() && size > 0.0 {
            size.clamp(2.0, 400.0)
        } else {
            12.0
        };
        let [r, g, b, a] = color;
        let id = self.element_id();
        let mut element = Text {
            id,
            text: text.into(),
            x,
            y,
            size,
            c: units::argb(r, g, b, a),
            extra: Extra::new(),
        };
        if style != TextStyle::default() {
            let mut format = crate::text::TextFormat::read(&element);
            format.font = style.font;
            format.align = style.align;
            format.width = style.width.filter(|w| w.is_finite() && *w > 0.0);
            format.write(&mut element);
        }
        self.push(Element::Text(element), "Textfelder");
    }

    /// Adds a picture (PNG, JPEG, GIF or WebP) in the rectangle `x`, `y`, `w`, `h`. `locked` pins it in place, for
    /// backgrounds. Other picture types are reported and skipped.
    pub fn image(&mut self, bytes: Vec<u8>, rect: [f64; 4], locked: bool) {
        self.image_rotated(bytes, rect, locked, 0.0);
    }

    /// Like [`Self::image`], turned by `rotation` radians around its center.
    pub fn image_rotated(&mut self, bytes: Vec<u8>, rect: [f64; 4], locked: bool, rotation: f64) {
        let [x, y, w, h] = rect;
        if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let Some(ext) = units::image_extension(&bytes) else {
            self.report
                .note("Ein Bild in einem unbekannten Format wurde übersprungen.");
            return;
        };
        let id = self.element_id();
        let name = format!("{id}.{ext}");
        self.file.set_entry(&format!("images/{name}"), bytes);
        let mut image = Image {
            id,
            file: name,
            x,
            y,
            w,
            h,
            lk: locked.then_some(true),
            extra: Extra::new(),
        };
        if rotation.is_finite() {
            image.set_rotation(rotation);
        }
        self.push(Element::Image(image), "Bilder");
    }

    /// The finished notebook. A file without any page gets one blank page, so it opens.
    pub fn finish(mut self) -> Result<Imported, String> {
        if self.file.meta.pages.is_empty() {
            self.paper_page(595.0, 842.0, &Paper::blank());
            self.report.note("Die Datei enthielt keine Seiten.");
        }
        if !self.endless.is_empty() {
            let mut data = crate::endless::EndlessData::default();
            for (page, config) in std::mem::take(&mut self.endless) {
                data.set_config(&page, config)?;
            }
            self.file.set_entry("endless.json", data.write()?);
        }
        Ok(Imported {
            file: self.file,
            report: self.report,
        })
    }
}

/// Chooses the Kritzel pen, its base width and one pressure per point so that `w * width_factor(pen, pressure)`
/// reproduces the foreign widths.
fn pen_for(tool: Tool, widths: &Widths, count: usize) -> (&'static str, f64, Vec<f64>) {
    let valid = |w: f64| w.is_finite() && w > 0.0;
    let per_point: Vec<f64> = match widths {
        Widths::Uniform(w) => vec![*w; count],
        Widths::PerPoint(list) => {
            let mut last = list.iter().copied().find(|&w| valid(w)).unwrap_or(1.0);
            (0..count)
                .map(|i| {
                    if let Some(&w) = list.get(i).filter(|&&w| valid(w)) {
                        last = w;
                    }
                    last
                })
                .collect()
        }
    };
    let max = per_point.iter().copied().fold(0.0, f64::max);
    let min = per_point.iter().copied().fold(f64::INFINITY, f64::min);
    let max = if valid(max) { max } else { 1.0 };
    match tool {
        // Kritzel's highlighter has no pressure: the widest point decides.
        Tool::Highlighter => ("HIGHLIGHTER", max, vec![0.5; count]),
        // Uniform: the ballpoint is 1.0 × w at pressure 0.5.
        _ if min >= max * 0.95 => (
            if tool == Tool::Pencil {
                "PENCIL"
            } else {
                "BALLPOINT"
            },
            if tool == Tool::Pencil {
                max / f64::from(crate::ink_geometry::width_factor("PENCIL", 0.5))
            } else {
                max
            },
            vec![0.5; count],
        ),
        // Varying: the fountain pen spans 0.3–1.5 × w, so its widest point is 1.5 × w.
        _ => {
            let w = max / 1.5;
            let pressures = per_point
                .iter()
                .map(|&width| fountain_pressure(width / w))
                .collect();
            ("FOUNTAIN", w, pressures)
        }
    }
}

/// Inverse of the fountain pen's width curve `0.3 + 1.2 · p^0.85` (`ink_geometry::width_factor`).
fn fountain_pressure(factor: f64) -> f64 {
    ((factor - 0.3) / 1.2).clamp(0.0, 1.0).powf(1.0 / 0.85)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> ImportContext {
        ImportContext {
            id: "doc".into(),
            title: "Test".into(),
            now: 1,
        }
    }

    #[test]
    fn pressure_widths_survive_the_pen_curve() {
        let widths = vec![0.5, 1.0, 2.0, 1.5];
        let (pen, w, pressures) = pen_for(Tool::Pen, &Widths::PerPoint(widths.clone()), 4);
        assert_eq!(pen, "FOUNTAIN");
        for (want, p) in widths.iter().zip(pressures) {
            let got = w * f64::from(crate::ink_geometry::width_factor(pen, p as f32));
            assert!((got - want).abs() < 0.01, "{got} != {want}");
        }
        let (pen, w, _) = pen_for(Tool::Pen, &Widths::Uniform(1.4), 3);
        assert_eq!((pen, w), ("BALLPOINT", 1.4));
    }

    #[test]
    fn builds_a_readable_notebook() {
        let mut b = NotebookBuilder::new(&context());
        b.stroke(&Ink {
            points: vec![[0.0, 0.0]],
            widths: Widths::Uniform(1.0),
            color: [0, 0, 0, 255],
            tool: Tool::Pen,
        });
        assert_eq!(b.report().notes.len(), 1, "no page yet");
        b.paper_page(595.0, 842.0, &Paper::blank());
        b.stroke(&Ink {
            points: vec![[1.0, 2.0], [3.0, 4.0]],
            widths: Widths::Uniform(1.0),
            color: [255, 0, 0, 255],
            tool: Tool::Highlighter,
        });
        b.text(10.0, 10.0, 12.0, [0, 0, 0, 255], "Hallo");
        b.image(vec![1, 2, 3], [0.0, 0.0, 10.0, 10.0], false);
        let imported = b.finish().unwrap();
        let file = KritzelFile::read(&imported.file.write().unwrap()).unwrap();
        let elements = &file.pages["p1"].elements;
        assert_eq!(elements.len(), 2, "unknown picture skipped");
        let Element::Stroke(s) = &elements[0] else {
            panic!()
        };
        assert_eq!(s.pen, "HIGHLIGHTER");
        assert_eq!(imported.report.counts["Striche"], 1);
    }

    #[test]
    fn pdf_sources_are_shared() {
        let mut b = NotebookBuilder::new(&context());
        let a = b.pdf_source(b"%PDF-1.4 a".to_vec()).unwrap();
        let again = b.pdf_source(b"%PDF-1.4 a".to_vec()).unwrap();
        assert_eq!(a, again);
        assert!(b.pdf_source(b"nope".to_vec()).is_err());
        b.pdf_page(595.0, 842.0, &a, 2);
        let file = b.finish().unwrap().file;
        assert_eq!(file.meta.sources, vec![a.clone()]);
        assert_eq!(file.meta.pages[0].extra["idx"], 2);
        assert!(file.entry(&format!("sources/{a}.pdf")).is_some());
    }
}
