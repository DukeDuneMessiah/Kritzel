//! Reading InkML traces into strokes.

use super::super::builder::{Ink, NotebookBuilder, Paper, Tool, Widths};
use super::super::format::{ImportContext, ImportInput, Imported};
use super::super::units::{self, PT_PER_MM, PT_PER_PX};
use super::PAGE_ANNOTATION;
use roxmltree::Node;
use std::collections::HashMap;

/// Channels of a trace format: names in order, and points per unit of each.
#[derive(Clone, Debug)]
struct Format {
    names: Vec<String>,
    scale: Vec<f64>,
    /// Upper bound of the force channel, if declared.
    force_max: Option<f64>,
}

impl Default for Format {
    /// Without a declared format, InkML traces are X and Y.
    fn default() -> Self {
        Format {
            names: vec!["X".into(), "Y".into()],
            scale: vec![1.0, 1.0],
            force_max: None,
        }
    }
}

#[derive(Clone, Debug)]
struct Brush {
    /// Width in points.
    width: f64,
    color: [u8; 4],
    highlighter: bool,
}

impl Default for Brush {
    fn default() -> Self {
        Brush {
            width: 1.5,
            color: [0, 0, 0, 255],
            highlighter: false,
        }
    }
}

/// Points per unit for an InkML unit name; unknown or missing units count as points.
fn unit_scale(unit: Option<&str>) -> f64 {
    match unit.map(str::trim) {
        Some("mm") => PT_PER_MM,
        Some("cm") => PT_PER_MM * 10.0,
        Some("m") => PT_PER_MM * 1000.0,
        Some("in") => 72.0,
        Some("pc") => 12.0,
        Some("px") => PT_PER_PX,
        Some("himetric") => PT_PER_MM / 100.0,
        _ => 1.0,
    }
}

fn local(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

fn xml_id<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == "id")
        .map(|a| a.value())
}

/// `#id` or `id`.
fn reference(value: &str) -> &str {
    value.rsplit('#').next().unwrap_or(value)
}

fn trace_format(node: Node) -> Format {
    let mut format = Format {
        names: Vec::new(),
        scale: Vec::new(),
        force_max: None,
    };
    for channel in node.descendants().filter(|n| local(*n, "channel")) {
        let name = channel.attribute("name").unwrap_or("").to_string();
        if name == "F" {
            format.force_max = channel
                .attribute("max")
                .and_then(|m| m.parse::<f64>().ok())
                .filter(|m| *m > 0.0);
        }
        format.scale.push(unit_scale(channel.attribute("units")));
        format.names.push(name);
    }
    if format.names.is_empty() {
        Format::default()
    } else {
        format
    }
}

fn brush(node: Node) -> Brush {
    let mut brush = Brush::default();
    for p in node.children().filter(|n| local(*n, "brushProperty")) {
        let value = p.attribute("value").unwrap_or("").trim();
        match p.attribute("name").unwrap_or("") {
            "width" => {
                if let Ok(w) = value.parse::<f64>() {
                    brush.width = (w * unit_scale(p.attribute("units"))).clamp(0.05, 200.0);
                }
            }
            "color" => {
                if let Some([r, g, b, _]) = units::parse_hex_color(value) {
                    brush.color = [r, g, b, brush.color[3]];
                }
            }
            "transparency" => {
                if let Ok(t) = value.parse::<f64>() {
                    // 0–1 in the recommendation; Windows writes 0–255.
                    let t = if t > 1.0 { t / 255.0 } else { t };
                    brush.color[3] = ((1.0 - t.clamp(0.0, 1.0)) * 255.0).round() as u8;
                }
            }
            "rasterOp" if value.eq_ignore_ascii_case("maskPen") => brush.highlighter = true,
            "tip" if value.eq_ignore_ascii_case("rectangle") => brush.highlighter = true,
            _ => {}
        }
    }
    brush
}

/// How a value relates to the previous ones in its channel.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Explicit,
    First,
    Second,
}

/// Decodes the text of a trace into points (one value per channel each). Values may be explicit (`!`), first
/// differences (`'`) or second differences (`"`); the mode holds for the channel until changed. Numbers may follow
/// each other without spaces when a sign or prefix separates them.
fn decode(text: &str, channels: usize) -> Vec<Vec<f64>> {
    let channels = channels.max(1);
    let mut points = Vec::new();
    let mut modes = vec![Mode::Explicit; channels];
    let mut last = vec![0.0; channels];
    let mut velocity = vec![0.0; channels];
    for raw in text.split(',') {
        let mut values = Vec::with_capacity(channels);
        let mut chars = raw.chars().peekable();
        let mut channel = 0;
        while let Some(&c) = chars.peek() {
            let mode = match c {
                '!' => Some(Mode::Explicit),
                '\'' => Some(Mode::First),
                '"' => Some(Mode::Second),
                _ => None,
            };
            if let Some(mode) = mode {
                if channel < channels {
                    modes[channel] = mode;
                }
                chars.next();
                continue;
            }
            if c.is_whitespace() {
                chars.next();
                continue;
            }
            if !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+') {
                // `?`, `*` and other markers: skipped.
                chars.next();
                continue;
            }
            let mut number = String::new();
            number.push(c);
            chars.next();
            while let Some(&d) = chars.peek() {
                let exponent_sign = (d == '-' || d == '+') && number.ends_with(['e', 'E']);
                if d.is_ascii_digit() || d == '.' || d == 'e' || d == 'E' || exponent_sign {
                    number.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            let Ok(v) = number.parse::<f64>() else {
                continue;
            };
            if channel < channels {
                let value = match modes[channel] {
                    Mode::Explicit => {
                        velocity[channel] = v - last[channel];
                        v
                    }
                    Mode::First => {
                        velocity[channel] = v;
                        last[channel] + v
                    }
                    Mode::Second => {
                        velocity[channel] += v;
                        last[channel] + velocity[channel]
                    }
                };
                last[channel] = value;
                values.push(value);
            }
            channel += 1;
        }
        if values.len() >= 2 {
            points.push(values);
        }
    }
    points
}

struct Reader {
    b: NotebookBuilder,
    formats: HashMap<String, Format>,
    contexts: HashMap<String, (Option<String>, Option<String>)>,
    brushes: HashMap<String, Brush>,
    default_format: Format,
    /// An endless page for traces outside page groups, created on first use.
    canvas: Option<String>,
    on_page: bool,
}

impl Reader {
    fn definitions(&mut self, root: Node) {
        for node in root.descendants() {
            if local(node, "traceFormat") {
                let format = trace_format(node);
                match xml_id(node) {
                    Some(id) => {
                        self.formats.insert(id.into(), format.clone());
                    }
                    // A trace format without an id directly in the document is the default.
                    None if node
                        .parent()
                        .is_some_and(|p| local(p, "ink") || local(p, "definitions")) =>
                    {
                        self.default_format = format.clone();
                    }
                    None => {}
                }
                if let Some(id) = node
                    .ancestors()
                    .find(|a| local(*a, "inkSource"))
                    .and_then(xml_id)
                {
                    self.formats.insert(id.into(), format);
                }
            } else if local(node, "brush") {
                if let Some(id) = xml_id(node) {
                    self.brushes.insert(id.into(), brush(node));
                }
            }
        }
        for node in root.descendants().filter(|n| local(*n, "context")) {
            let Some(id) = xml_id(node) else {
                continue;
            };
            let format = node
                .attribute("traceFormatRef")
                .or_else(|| node.attribute("inkSourceRef"))
                .map(|r| reference(r).to_string())
                .or_else(|| {
                    node.descendants()
                        .find(|n| local(*n, "inkSource") || local(*n, "traceFormat"))
                        .and_then(xml_id)
                        .map(String::from)
                });
            let brush = node
                .attribute("brushRef")
                .map(|r| reference(r).to_string())
                .or_else(|| {
                    node.children()
                        .find(|n| local(*n, "brush"))
                        .and_then(xml_id)
                        .map(String::from)
                });
            self.contexts.insert(id.into(), (format, brush));
        }
    }

    fn ensure_page(&mut self) {
        if !self.on_page && self.canvas.is_none() {
            self.canvas = Some(self.b.endless_page(&Paper::blank()));
        }
    }

    /// Walks groups and traces in document order; `context` and `brush` are inherited from enclosing groups.
    fn walk(&mut self, node: Node, context: Option<&str>, brush: Option<&str>) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "traceGroup" => {
                    let page = child.children().find(|n| {
                        local(*n, "annotation") && n.attribute("type") == Some(PAGE_ANNOTATION)
                    });
                    let size: Option<Vec<f64>> = page.and_then(|a| a.text()).map(|t| {
                        t.split_whitespace()
                            .filter_map(|v| v.parse().ok())
                            .collect()
                    });
                    let was = self.on_page;
                    if let Some([w, h]) = size.as_deref() {
                        self.b.paper_page(*w, *h, &Paper::blank());
                        self.on_page = true;
                    } else if page.is_none() && !self.on_page {
                        // Traces outside pages go onto the shared canvas.
                        self.ensure_page();
                    }
                    let context = child.attribute("contextRef").map(reference).or(context);
                    let brush = child.attribute("brushRef").map(reference).or(brush);
                    self.walk(child, context, brush);
                    self.on_page = was;
                    if !was && size.is_some() {
                        // After a page group, loose traces start a canvas again.
                        self.canvas = None;
                    }
                }
                "trace" => {
                    let context = child.attribute("contextRef").map(reference).or(context);
                    let brush = child.attribute("brushRef").map(reference).or(brush);
                    self.trace(child, context, brush);
                }
                "definitions" | "annotation" | "annotationXML" | "context" | "brush"
                | "traceFormat" => {}
                _ => self.walk(child, context, brush),
            }
        }
    }

    fn trace(&mut self, node: Node, context: Option<&str>, brush_id: Option<&str>) {
        let (format_id, context_brush) = context
            .and_then(|c| self.contexts.get(c))
            .cloned()
            .unwrap_or_default();
        let format = format_id
            .as_deref()
            .and_then(|f| self.formats.get(f))
            .cloned()
            .unwrap_or_else(|| self.default_format.clone());
        let brush = brush_id
            .map(String::from)
            .or(context_brush)
            .and_then(|b| self.brushes.get(&b))
            .cloned()
            .unwrap_or_default();
        let index = |name: &str| format.names.iter().position(|n| n == name);
        let (Some(x), Some(y)) = (index("X"), index("Y")) else {
            self.b
                .report()
                .note("InkML-Striche ohne X- und Y-Kanal wurden übersprungen.");
            return;
        };
        let force = index("F");
        let values = decode(node.text().unwrap_or(""), format.names.len());
        let points: Vec<[f64; 2]> = values
            .iter()
            .filter_map(|v| Some([v.get(x)? * format.scale[x], v.get(y)? * format.scale[y]]))
            .collect();
        if points.is_empty() {
            return;
        }
        let widths = match force {
            Some(f) => {
                let forces: Vec<f64> = values
                    .iter()
                    .map(|v| v.get(f).copied().unwrap_or(0.0))
                    .collect();
                let max = format.force_max.unwrap_or_else(|| {
                    let seen = forces.iter().copied().fold(0.0, f64::max);
                    if seen <= 1.0 {
                        1.0
                    } else {
                        seen
                    }
                });
                Widths::PerPoint(
                    forces
                        .iter()
                        .map(|f| brush.width * (f / max).clamp(0.05, 1.0))
                        .collect(),
                )
            }
            None => Widths::Uniform(brush.width),
        };
        self.ensure_page();
        self.b.stroke(&Ink {
            points,
            widths,
            color: brush.color,
            tool: if brush.highlighter {
                Tool::Highlighter
            } else {
                Tool::Pen
            },
        });
    }
}

pub fn import(input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
    let text = String::from_utf8_lossy(&input.bytes);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Die InkML-Datei ist beschädigt: {e}"))?;
    let root = doc.root_element();
    if !local(root, "ink") {
        return Err("Das ist keine InkML-Datei.".into());
    }
    let mut reader = Reader {
        b: NotebookBuilder::new(&context),
        formats: HashMap::new(),
        contexts: HashMap::new(),
        brushes: HashMap::new(),
        default_format: Format::default(),
        canvas: None,
        on_page: false,
    };
    reader.definitions(root);
    reader.walk(root, None, None);
    reader.b.finish()
}

#[cfg(test)]
pub(super) fn decode_for_test(text: &str, channels: usize) -> Vec<Vec<f64>> {
    decode(text, channels)
}
