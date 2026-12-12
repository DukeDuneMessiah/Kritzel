//! Reading `.xopp` / `.xoj` into a notebook.

use super::super::builder::{Ink, NotebookBuilder, Paper, Tool, Widths};
use super::super::format::{ImportContext, ImportInput, Imported};
use super::super::units::{self, PT_PER_MM};
use roxmltree::Node;
use std::io::{Cursor, Read};

/// Spacings Xournal++ uses by default for its backgrounds (points).
const RULING: f64 = 24.0;
const GRAPH: f64 = 5.0 * PT_PER_MM;

/// Content of a file: the XML and, for the ZIP container, its other entries.
struct Unpacked {
    xml: String,
    entries: Vec<(String, Vec<u8>)>,
}

fn unpack(bytes: &[u8]) -> Result<Unpacked, String> {
    if bytes.starts_with(b"PK\x03\x04") {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| format!("Die Xournal++-Datei ist beschädigt: {e}"))?;
        let mut entries = Vec::new();
        let mut total = 0u64;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| format!("Die Xournal++-Datei ist beschädigt: {e}"))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|e| format!("Die Xournal++-Datei ist beschädigt: {e}"))?
                .into_owned();
            let mut data = Vec::new();
            (&mut entry)
                .take(units::MAX_INFLATED - total + 1)
                .read_to_end(&mut data)
                .map_err(|e| format!("Die Xournal++-Datei ist beschädigt: {e}"))?;
            total += data.len() as u64;
            if total > units::MAX_INFLATED {
                return Err("Die Datei ist zu gross.".into());
            }
            entries.push((name, data));
        }
        let index = entries
            .iter()
            .position(|(name, data)| {
                name.ends_with(".xml")
                    || data.starts_with(b"<?xml")
                    || data.starts_with(b"<xournal")
            })
            .ok_or("In der Xournal++-Datei fehlt der Inhalt.")?;
        let (_, xml) = entries.remove(index);
        return Ok(Unpacked {
            xml: text(xml),
            entries,
        });
    }
    let raw = if units::is_gzip(bytes) {
        units::gunzip(bytes)?
    } else {
        bytes.to_vec()
    };
    Ok(Unpacked {
        xml: text(raw),
        entries: Vec::new(),
    })
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Colors of old Xournal files, which store names instead of `#rrggbbaa`.
fn named_color(name: &str) -> Option<[u8; 4]> {
    let rgb: u32 = match name {
        "black" => 0x000000,
        "blue" => 0x3333cc,
        "red" => 0xff0000,
        "green" => 0x008000,
        "gray" => 0x808080,
        "lightblue" => 0x00c0ff,
        "lightgreen" => 0x00ff00,
        "magenta" => 0xff00ff,
        "orange" => 0xff8000,
        "yellow" => 0xffff00,
        "white" => 0xffffff,
        _ => return None,
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    Some([r, g, b, 255])
}

fn color(node: Node, fallback: [u8; 4]) -> [u8; 4] {
    node.attribute("color")
        .and_then(|c| units::parse_hex_color(c).or_else(|| named_color(c.trim())))
        .unwrap_or(fallback)
}

fn number(node: Node, name: &str) -> Option<f64> {
    node.attribute(name)?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn numbers(text: &str) -> Vec<f64> {
    text.split_ascii_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

/// Leading digits of `pageno` (1-based); some writers append a suffix.
fn page_number(text: &str) -> Option<usize> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Kritzel template and spacing for a Xournal++ background style.
fn paper_style(style: &str) -> Option<(&'static str, f64)> {
    Some(match style {
        "plain" | "" => ("BLANK", 0.0),
        "lined" | "ruled" => ("LINED", RULING),
        "graph" => ("GRID", GRAPH),
        "dotted" => ("DOTS", GRAPH),
        "isodotted" | "isograph" => ("ISOMETRIC", GRAPH),
        "staves" => ("MUSIC", 0.0),
        _ => return None,
    })
}

struct Reader<'a, 'i> {
    input: &'a ImportInput<'i>,
    entries: &'a [(String, Vec<u8>)],
    b: NotebookBuilder,
    /// Background PDF currently in use: (reference as in the file, source id or `None` if missing).
    pdf: Option<(String, Option<String>)>,
    /// Pixmap backgrounds by page index, for `domain="clone"`.
    pixmaps: Vec<Option<Vec<u8>>>,
}

impl Reader<'_, '_> {
    /// A file the document refers to: inside the ZIP container, next to the imported file, or at its path.
    fn attachment(&self, domain: &str, filename: &str) -> Option<Vec<u8>> {
        if filename.is_empty() {
            return None;
        }
        if let Some((_, data)) = self.entries.iter().find(|(name, _)| name == filename) {
            return Some(data.clone());
        }
        let companions = self.input.companions;
        let base = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
        let attempts: Vec<String> = if domain == "attach" {
            vec![format!("{}.{filename}", self.input.name), filename.into()]
        } else {
            // Absolute path first; a file moved together with its PDF still finds it next to itself.
            vec![filename.into(), base.into()]
        };
        attempts
            .iter()
            .find_map(|reference| companions.read(reference))
    }

    fn page(&mut self, page: Node) {
        let w = number(page, "width").unwrap_or(595.0);
        let h = number(page, "height").unwrap_or(842.0);
        let index = self.pixmaps.len();
        self.pixmaps.push(None);
        let background = page.children().find(|n| n.has_tag_name("background"));
        let kind = background
            .and_then(|b| b.attribute("type"))
            .unwrap_or("solid");
        match (kind, background) {
            ("pdf", Some(bg)) => self.pdf_page(bg, w, h),
            ("pixmap", Some(bg)) => {
                self.b.paper_page(w, h, &Paper::blank());
                let domain = bg.attribute("domain").unwrap_or("absolute");
                let filename = bg.attribute("filename").unwrap_or("");
                let picture = if domain == "clone" {
                    page_number(filename).and_then(|i| self.pixmaps.get(i).cloned().flatten())
                } else {
                    self.attachment(domain, filename)
                };
                match picture {
                    Some(bytes) => {
                        self.pixmaps[index] = Some(bytes.clone());
                        self.b.image(bytes, [0.0, 0.0, w, h], true);
                    }
                    None => self
                        .b
                        .report()
                        .note("Ein Bild-Hintergrund wurde nicht gefunden; die Seite ist leer."),
                }
            }
            (_, bg) => {
                let style = bg.and_then(|b| b.attribute("style")).unwrap_or("plain");
                let (template, spacing) = paper_style(style).unwrap_or_else(|| {
                    self.b.report().note(format!(
                        "Den Xournal++-Hintergrund „{style}“ gibt es in Kritzel nicht; die Seite ist leer."
                    ));
                    ("BLANK", 0.0)
                });
                let [r, g, b, _] = bg.map_or([255; 4], |bg| color(bg, [255; 4]));
                let paper = u32::from_be_bytes([0, r, g, b]);
                self.b.paper_page(
                    w,
                    h,
                    &Paper {
                        template: template.into(),
                        spacing,
                        color: (paper != 0xFF_FFFF).then_some(paper),
                    },
                );
            }
        }
        for layer in page.children().filter(|n| n.has_tag_name("layer")) {
            for element in layer.children().filter(Node::is_element) {
                match element.tag_name().name() {
                    "stroke" => self.stroke(element),
                    "text" => self.text(element),
                    "image" => self.image(element, false),
                    "teximage" => self.image(element, true),
                    "audio" | "timestamp" => {}
                    other => self.b.report().note(format!(
                        "Unbekannte Xournal++-Elemente („{other}“) wurden übersprungen."
                    )),
                }
            }
        }
    }

    fn pdf_page(&mut self, bg: Node, w: f64, h: f64) {
        let filename = bg.attribute("filename").unwrap_or("");
        let domain = bg.attribute("domain").unwrap_or("absolute");
        // Only the first PDF page names the file; later ones keep using it.
        let changes =
            !filename.is_empty() && self.pdf.as_ref().is_none_or(|(name, _)| name != filename);
        if changes {
            let source = self
                .attachment(domain, filename)
                .and_then(|bytes| self.b.pdf_source(bytes).ok());
            if source.is_none() {
                let shown = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
                self.b.report().missing_file(shown);
                self.b.report().note(format!(
                    "Die Hintergrund-PDF „{shown}“ wurde nicht gefunden; die Seiten sind ohne Hintergrund. \
                     Lege sie neben die Xournal++-Datei und importiere nochmals."
                ));
            }
            self.pdf = Some((filename.into(), source));
        }
        let index = bg
            .attribute("pageno")
            .and_then(page_number)
            .unwrap_or(1)
            .max(1)
            - 1;
        match self.pdf.as_ref().and_then(|(_, source)| source.clone()) {
            Some(source) => {
                self.b.pdf_page(w, h, &source, index);
            }
            None => {
                self.b.paper_page(w, h, &Paper::blank());
            }
        }
    }

    fn stroke(&mut self, node: Node) {
        let coords = numbers(node.text().unwrap_or(""));
        let points: Vec<[f64; 2]> = coords.as_chunks::<2>().0.to_vec();
        if points.is_empty() {
            return;
        }
        let tool = node.attribute("tool").unwrap_or("pen");
        let widths = numbers(node.attribute("width").unwrap_or("1"));
        let nominal = widths.first().copied().filter(|w| *w > 0.0).unwrap_or(1.0);
        // After the nominal width: one width per point except the last (Xournal and Xournal++). MrWriter stores
        // pressures (factors) in their own attribute instead.
        let per_point: Option<Vec<f64>> = if widths.len() > 1 {
            Some(widths[1..].to_vec())
        } else {
            node.attribute("pressures")
                .map(|p| numbers(p).into_iter().map(|f| f * nominal).collect())
        };
        let widths = match per_point {
            Some(list) if !list.is_empty() => Widths::PerPoint(list),
            _ => Widths::Uniform(nominal),
        };
        let (tool, color) = match tool {
            "highlighter" => (Tool::Highlighter, color(node, [255, 255, 0, 255])),
            // Old Xournal stored erased areas as white strokes.
            "eraser" => (Tool::Pen, [255, 255, 255, 255]),
            _ => (Tool::Pen, color(node, [0, 0, 0, 255])),
        };
        // Xournal++ sets `fill` on highlighter strokes by default; only a stroke that encloses an area (three
        // distinct points or more, not a straight highlighter line) actually shows a fill.
        let mut distinct: Vec<[f64; 2]> = Vec::new();
        for p in &points {
            if !distinct.contains(p) && distinct.len() < 3 {
                distinct.push(*p);
            }
        }
        if distinct.len() >= 3
            && node
                .attribute("fill")
                .and_then(|f| f.trim().parse::<i64>().ok())
                .is_some_and(|f| f > 0)
        {
            self.b
                .report()
                .note("Füllungen von Xournal++-Formen wurden nicht übernommen.");
        }
        self.b.stroke(&Ink {
            points,
            widths,
            color,
            tool,
        });
    }

    fn text(&mut self, node: Node) {
        let content = node.text().unwrap_or("");
        let x = number(node, "x").unwrap_or(0.0);
        let y = number(node, "y").unwrap_or(0.0);
        let size = number(node, "size").unwrap_or(12.0);
        let c = color(node, [0, 0, 0, 255]);
        self.b.text(x, y, size, c, content);
    }

    fn image(&mut self, node: Node, tex: bool) {
        let left = number(node, "left").unwrap_or(0.0);
        let top = number(node, "top").unwrap_or(0.0);
        let right = number(node, "right").unwrap_or(left);
        let bottom = number(node, "bottom").unwrap_or(top);
        let inline = node.text().map(str::trim).unwrap_or("");
        let bytes = if inline.is_empty() {
            ["path", "filename", "fn"]
                .iter()
                .find_map(|a| node.attribute(*a))
                .and_then(|name| self.attachment("attach", name))
        } else {
            units::base64_decode(inline)
        };
        let Some(bytes) = bytes else {
            self.b
                .report()
                .note("Ein Bild konnte nicht gelesen werden und wurde übersprungen.");
            return;
        };
        if tex {
            self.b
                .report()
                .note("LaTeX-Formeln wurden als Bilder übernommen.");
        }
        self.b.image(
            bytes,
            [left, top, (right - left).abs(), (bottom - top).abs()],
            false,
        );
    }
}

pub fn import(input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
    let unpacked = unpack(&input.bytes)?;
    let doc = roxmltree::Document::parse(&unpacked.xml)
        .map_err(|e| format!("Die Xournal++-Datei ist beschädigt: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("xournal") {
        return Err("Das ist keine Xournal++-Datei.".into());
    }
    let mut reader = Reader {
        input: &input,
        entries: &unpacked.entries,
        b: NotebookBuilder::new(&context),
        pdf: None,
        pixmaps: Vec::new(),
    };
    for page in root.children().filter(|n| n.has_tag_name("page")) {
        reader.page(page);
    }
    reader.b.finish()
}
