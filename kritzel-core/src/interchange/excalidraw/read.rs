//! Reading `.excalidraw` scenes (and the drawing inside an Obsidian `.excalidraw.md` note) into one endless page.

use super::super::builder::{Ink, NotebookBuilder, Paper, TextStyle, Tool, Widths};
use super::super::format::{ImportContext, ImportInput, Imported};
use super::super::units;
use super::{FREEDRAW_SIZE, PAPER_MARK};
use crate::model::{Element, Extra, Shape};
use crate::text::{Align, FontKey};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The scene JSON: the file itself, or the drawing block of an Obsidian note.
fn scene_text(bytes: &[u8]) -> Result<String, String> {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with('{') {
        return Ok(trimmed.to_string());
    }
    // Obsidian Excalidraw plugin: "## Drawing" with a "```compressed-json" or "```json" block.
    let block = |fence: &str| {
        let start = text.find(fence)? + fence.len();
        let end = text[start..].find("```")? + start;
        Some(&text[start..end])
    };
    if let Some(packed) = block("```compressed-json") {
        return super::lz::decompress_from_base64(packed)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Die Zeichnung in der Obsidian-Notiz ist beschädigt.".to_string());
    }
    if let Some(json) = block("```json") {
        return Ok(json.trim().to_string());
    }
    Err("In der Obsidian-Notiz fehlt die Excalidraw-Zeichnung.".into())
}

fn num(e: &Map<String, Value>, key: &str) -> Option<f64> {
    e.get(key)?.as_f64().filter(|v| v.is_finite())
}

fn text_of<'a>(e: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    e.get(key)?.as_str()
}

/// CSS color as Excalidraw writes it (`#rrggbb`, `#rgb`, `#rrggbbaa`, `transparent`).
fn color(text: Option<&str>) -> Option<[u8; 4]> {
    let text = text?.trim();
    if text.eq_ignore_ascii_case("transparent") {
        return None;
    }
    units::parse_hex_color(text).or_else(|| {
        Some(match text.to_ascii_lowercase().as_str() {
            "black" => [0, 0, 0, 255],
            "white" => [255, 255, 255, 255],
            "red" => [255, 0, 0, 255],
            "green" => [0, 128, 0, 255],
            "blue" => [0, 0, 255, 255],
            _ => return None,
        })
    })
}

/// Color with the element's opacity (0–100) applied.
fn with_opacity(c: [u8; 4], e: &Map<String, Value>) -> [u8; 4] {
    let opacity = num(e, "opacity").unwrap_or(100.0).clamp(0.0, 100.0) / 100.0;
    [c[0], c[1], c[2], (c[3] as f64 * opacity).round() as u8]
}

fn argb(c: [u8; 4]) -> i64 {
    units::argb(c[0], c[1], c[2], c[3])
}

/// Position, size and rotation of an element; linear elements turn around the center of their points.
struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    angle: f64,
    center: [f64; 2],
}

impl Frame {
    fn of(e: &Map<String, Value>, points: Option<&[[f64; 2]]>) -> Frame {
        let x = num(e, "x").unwrap_or(0.0);
        let y = num(e, "y").unwrap_or(0.0);
        let w = num(e, "width").unwrap_or(0.0).abs();
        let h = num(e, "height").unwrap_or(0.0).abs();
        let angle = num(e, "angle").unwrap_or(0.0);
        let center = match points.filter(|p| !p.is_empty()) {
            Some(p) => {
                let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for q in p {
                    (l, t, r, b) = (l.min(q[0]), t.min(q[1]), r.max(q[0]), b.max(q[1]));
                }
                [x + (l + r) / 2.0, y + (t + b) / 2.0]
            }
            None => [x + w / 2.0, y + h / 2.0],
        };
        Frame {
            x,
            y,
            w,
            h,
            angle,
            center,
        }
    }

    fn turned(&self) -> bool {
        self.angle.abs() > 1e-6
    }

    /// A point in scene coordinates, turned with the element.
    fn turn(&self, p: [f64; 2]) -> [f64; 2] {
        if !self.turned() {
            return p;
        }
        let (sin, cos) = self.angle.sin_cos();
        let (dx, dy) = (p[0] - self.center[0], p[1] - self.center[1]);
        [
            self.center[0] + dx * cos - dy * sin,
            self.center[1] + dx * sin + dy * cos,
        ]
    }
}

/// Points of a linear or free-hand element, relative to its `x`, `y`.
fn points(e: &Map<String, Value>) -> Vec<[f64; 2]> {
    e.get("points")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|p| {
                    let p = p.as_array()?;
                    Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])
                })
                .filter(|p| p[0].is_finite() && p[1].is_finite())
                .collect()
        })
        .unwrap_or_default()
}

/// Catmull-Rom curve through the points, for Excalidraw's rounded lines and arrows.
fn smooth(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    const STEPS: usize = 8;
    let mut out = Vec::with_capacity(points.len() * STEPS);
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let (p1, p2) = (points[i], points[i + 1]);
        let p3 = points[(i + 2).min(points.len() - 1)];
        for step in 0..STEPS {
            let t = step as f64 / STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            let at = |k: usize| {
                0.5 * (2.0 * p1[k]
                    + (-p0[k] + p2[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3)
            };
            out.push([at(0), at(1)]);
        }
    }
    out.push(*points.last().unwrap_or(&[0.0, 0.0]));
    out
}

struct Reader {
    b: NotebookBuilder,
    files: HashMap<String, Vec<u8>>,
}

impl Reader {
    fn shape(&mut self, e: &Map<String, Value>, k: &str, p: Vec<f64>, fill: bool) -> Shape {
        let stroke = color(text_of(e, "strokeColor")).unwrap_or([0x1e, 0x1e, 0x1e, 255]);
        let f = if fill {
            color(text_of(e, "backgroundColor")).map(|c| argb(with_opacity(c, e)))
        } else {
            None
        };
        if f.is_some() && text_of(e, "fillStyle").is_some_and(|s| s != "solid") {
            self.b
                .report()
                .note("Schraffuren und Muster wurden als flächige Füllung übernommen.");
        }
        if num(e, "roughness").unwrap_or(0.0) > 0.0 {
            self.b
                .report()
                .note("Der Skizzenstil von Excalidraw wird glatt dargestellt.");
        }
        let d = match text_of(e, "strokeStyle") {
            Some("dashed") => Some(1),
            Some("dotted") => Some(2),
            _ => None,
        };
        Shape {
            id: String::new(),
            k: k.into(),
            pen: "BALLPOINT".into(),
            c: argb(with_opacity(stroke, e)),
            w: num(e, "strokeWidth").unwrap_or(2.0).clamp(0.1, 100.0),
            p,
            d,
            f,
            extra: Extra::new(),
        }
    }

    fn push_shape(&mut self, shape: Shape) {
        if shape.p.iter().all(|v| v.is_finite()) {
            self.b.element(Element::Shape(shape));
        }
    }

    /// Rectangle or diamond: kept as such when straight, otherwise a turned polygon.
    fn box_shape(&mut self, e: &Map<String, Value>, diamond: bool) {
        let f = Frame::of(e, None);
        if f.w <= 0.0 || f.h <= 0.0 {
            return;
        }
        let round = e.get("roundness").is_some_and(|r| !r.is_null());
        let (l, t, r, b) = (f.x, f.y, f.x + f.w, f.y + f.h);
        let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        let mut shape = if !f.turned() {
            let k = if diamond { "DIAMOND" } else { "RECT" };
            self.shape(e, k, vec![l, t, r, b], true)
        } else {
            let corners = if diamond {
                [[cx, t], [r, cy], [cx, b], [l, cy]]
            } else {
                [[l, t], [r, t], [r, b], [l, b]]
            };
            let p = corners.iter().flat_map(|&c| f.turn(c)).collect();
            self.shape(e, "POLY", p, true)
        };
        if !diamond {
            shape.extra.insert("roundCorners".into(), round.into());
        }
        self.push_shape(shape);
    }

    fn ellipse(&mut self, e: &Map<String, Value>) {
        let f = Frame::of(e, None);
        if f.w <= 0.0 || f.h <= 0.0 {
            return;
        }
        let (rx, ry) = (f.w / 2.0, f.h / 2.0);
        let (sin, cos) = f.angle.sin_cos();
        let [cx, cy] = f.center;
        let p = vec![
            cx,
            cy,
            cx + rx * cos,
            cy + rx * sin,
            cx - ry * sin,
            cy + ry * cos,
        ];
        let shape = self.shape(e, "ELLIPSE", p, true);
        self.push_shape(shape);
    }

    fn linear(&mut self, e: &Map<String, Value>, arrow: bool) {
        let local = points(e);
        if local.len() < 2 {
            return;
        }
        let f = Frame::of(e, Some(&local));
        let mut pts: Vec<[f64; 2]> = local
            .iter()
            .map(|p| f.turn([f.x + p[0], f.y + p[1]]))
            .collect();
        let round = e.get("roundness").is_some_and(|r| !r.is_null())
            && !e.get("elbowed").and_then(Value::as_bool).unwrap_or(false);
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.5;
        let closed = !arrow
            && pts.len() >= 3
            && (e.get("polygon").and_then(Value::as_bool).unwrap_or(false)
                || near(pts[0], pts[pts.len() - 1]));
        if closed {
            if near(pts[0], pts[pts.len() - 1]) {
                pts.pop();
            }
            let pts = if round { smooth(&pts) } else { pts };
            let shape = self.shape(e, "POLY", pts.into_iter().flatten().collect(), true);
            self.push_shape(shape);
            return;
        }
        let head = |key: &str| e.get(key).is_some_and(|v| !v.is_null());
        let (mut start, mut end) = if arrow {
            (head("startArrowhead"), head("endArrowhead"))
        } else {
            (false, false)
        };
        if start && !end {
            pts.reverse();
            (start, end) = (false, true);
        }
        let straight = pts.len() == 2;
        let pts = if round { smooth(&pts) } else { pts };
        let k = match (straight, start, end) {
            (true, true, true) => "DOUBLE_ARROW",
            (true, _, true) => "ARROW",
            (true, _, _) => "LINE",
            (false, _, true) => {
                if start {
                    self.b.report().note(
                        "Bei geknickten Pfeilen mit zwei Spitzen fehlt die Spitze am Anfang.",
                    );
                }
                "CURVE_ARROW"
            }
            (false, _, _) if round => "CURVE",
            _ => "LINE",
        };
        let shape = self.shape(e, k, pts.into_iter().flatten().collect(), false);
        self.push_shape(shape);
    }

    fn freedraw(&mut self, e: &Map<String, Value>) {
        let local = points(e);
        if local.is_empty() {
            return;
        }
        let f = Frame::of(e, Some(&local));
        let pts: Vec<[f64; 2]> = local
            .iter()
            .map(|p| f.turn([f.x + p[0], f.y + p[1]]))
            .collect();
        let size = num(e, "strokeWidth").unwrap_or(2.0).clamp(0.1, 100.0) * FREEDRAW_SIZE;
        let pressures: Vec<f64> = e
            .get("pressures")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        let simulated = e
            .get("simulatePressure")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        // Width along the stroke like Excalidraw's free-hand outline (thinning 0.6).
        let widths = if !simulated && pressures.len() == pts.len() {
            Widths::PerPoint(
                pressures
                    .iter()
                    .map(|p| size * (0.4 + 1.2 * p.clamp(0.0, 1.0)))
                    .collect(),
            )
        } else {
            Widths::Uniform(size)
        };
        let c = color(text_of(e, "strokeColor")).unwrap_or([0x1e, 0x1e, 0x1e, 255]);
        self.b.stroke(&Ink {
            points: pts,
            widths,
            color: with_opacity(c, e),
            tool: Tool::Pen,
        });
    }

    fn text(&mut self, e: &Map<String, Value>) {
        let f = Frame::of(e, None);
        let text = text_of(e, "text").unwrap_or("");
        let size = num(e, "fontSize").unwrap_or(20.0);
        let c = color(text_of(e, "strokeColor")).unwrap_or([0x1e, 0x1e, 0x1e, 255]);
        let font = match e.get("fontFamily").and_then(Value::as_i64) {
            Some(1 | 5) => FontKey::Hand,
            Some(3 | 8) => FontKey::Mono,
            _ => FontKey::Sans,
        };
        let align = match text_of(e, "textAlign") {
            Some("center") => Some(Align::Center),
            Some("right") => Some(Align::Right),
            _ => None,
        };
        // A fixed width (wrapped or bound inside a shape) stays; otherwise the box grows with the text.
        let fixed = e.get("autoResize").and_then(Value::as_bool) == Some(false)
            || e.get("containerId").is_some_and(|c| !c.is_null());
        if f.turned() {
            self.b
                .report()
                .note("Gedrehter Text wurde gerade übernommen.");
        }
        self.b.text_styled(
            f.x,
            f.y,
            size,
            with_opacity(c, e),
            text,
            TextStyle {
                font: Some(font),
                align,
                width: fixed.then_some(f.w),
            },
        );
    }

    fn image(&mut self, e: &Map<String, Value>) {
        let f = Frame::of(e, None);
        let bytes = text_of(e, "fileId").and_then(|id| self.files.get(id).cloned());
        let Some(bytes) = bytes else {
            self.b
                .report()
                .note("Ein Bild fehlt in der Excalidraw-Datei und wurde übersprungen.");
            return;
        };
        let flipped = e
            .get("scale")
            .and_then(Value::as_array)
            .is_some_and(|s| s.iter().any(|v| v.as_f64().is_some_and(|v| v < 0.0)));
        if flipped {
            self.b
                .report()
                .note("Gespiegelte Bilder wurden ungespiegelt übernommen.");
        }
        self.b
            .image_rotated(bytes, [f.x, f.y, f.w, f.h], false, f.angle);
    }

    fn element(&mut self, e: &Map<String, Value>) {
        if e.get("isDeleted").and_then(Value::as_bool) == Some(true) {
            return;
        }
        // The paper Kritzel draws behind an exported page comes back as the page, not as a rectangle.
        if e.get("customData")
            .and_then(|d| d.get(PAPER_MARK))
            .is_some()
        {
            return;
        }
        match text_of(e, "type").unwrap_or("") {
            "rectangle" => self.box_shape(e, false),
            "diamond" => self.box_shape(e, true),
            "ellipse" => self.ellipse(e),
            "line" => self.linear(e, false),
            "arrow" => self.linear(e, true),
            "freedraw" => self.freedraw(e),
            "text" => self.text(e),
            "image" => self.image(e),
            "frame" | "magicframe" => {
                let f = Frame::of(e, None);
                self.b.print_frame([f.x, f.y, f.w, f.h]);
            }
            "embeddable" | "iframe" => self
                .b
                .report()
                .note("Eingebettete Webseiten und Videos wurden übersprungen."),
            "selection" => {}
            other => self.b.report().note(format!(
                "Unbekannte Excalidraw-Elemente („{other}“) wurden übersprungen."
            )),
        }
    }
}

/// Pictures of the scene by file id (`files` with data URLs).
fn files(scene: &Map<String, Value>) -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    if let Some(files) = scene.get("files").and_then(Value::as_object) {
        for (id, file) in files {
            let data = file.get("dataURL").and_then(Value::as_str).unwrap_or("");
            if let Some((_, base64)) = data.split_once(";base64,") {
                if let Some(bytes) = units::base64_decode(base64) {
                    out.insert(id.clone(), bytes);
                }
            }
        }
    }
    out
}

pub fn import(input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
    let text = scene_text(&input.bytes)?;
    let scene: Value = serde_json::from_str(&text)
        .map_err(|e| format!("Die Excalidraw-Datei ist beschädigt: {e}"))?;
    let scene = scene
        .as_object()
        .filter(|s| s.get("elements").is_some_and(Value::is_array))
        .ok_or("Das ist keine Excalidraw-Zeichnung.")?;
    let app = scene.get("appState").and_then(Value::as_object);
    let background = app
        .and_then(|a| color(a.get("viewBackgroundColor").and_then(Value::as_str)))
        .map(|[r, g, b, _]| u32::from_be_bytes([0, r, g, b]))
        .filter(|&c| c != 0xFF_FFFF);
    let grid = app.is_some_and(|a| {
        a.get("gridModeEnabled")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                // Older files: a grid size means the grid is on.
                a.get("gridSize").is_some_and(|g| !g.is_null())
            })
    });
    let mut reader = Reader {
        b: NotebookBuilder::new(&context),
        files: files(scene),
    };
    reader.b.endless_page(&Paper {
        template: if grid { "GRID" } else { "BLANK" }.into(),
        spacing: 0.0,
        color: background,
    });
    for element in scene["elements"].as_array().into_iter().flatten() {
        if let Some(e) = element.as_object() {
            reader.element(e);
        }
    }
    reader.b.finish()
}
