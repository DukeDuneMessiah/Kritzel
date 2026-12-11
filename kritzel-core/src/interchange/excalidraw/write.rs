//! Writing a notebook as an `.excalidraw` scene. Paper pages are laid out one below the other, each as a frame with
//! a locked sheet in its paper color; an endless page keeps its coordinates and its print frames become frames.

use super::super::builder::Tool;
use super::super::flatten::{self, Background, FlatPage, FlatStroke, FlatText, Item};
use super::super::format::{ExportOptions, Exported, ExportedFile, Exporter, Report};
use super::super::units;
use super::{EXCALIDRAW, FREEDRAW_SIZE, PAPER_MARK};
use crate::model::Shape;
use crate::text::{Align, FontKey};
use crate::KritzelFile;
use serde_json::{json, Map, Value};

/// Space between pages laid out one below the other (scene pixels = page points).
const PAGE_GAP: f64 = 80.0;

fn r2(v: f64) -> f64 {
    if v.is_finite() {
        (v * 100.0).round() / 100.0
    } else {
        0.0
    }
}

fn hex([r, g, b, _]: [u8; 4]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn opacity(a: u8) -> i64 {
    (a as f64 * 100.0 / 255.0).round() as i64
}

struct Writer {
    elements: Vec<Value>,
    files: Map<String, Value>,
    next: u64,
    updated: i64,
    report: Report,
}

impl Writer {
    fn id(&mut self) -> String {
        self.next += 1;
        format!("k{}", self.next)
    }

    /// Fields every element carries.
    fn base(
        &mut self,
        kind: &str,
        rect: [f64; 4],
        stroke: [u8; 4],
        frame: Option<&str>,
    ) -> Map<String, Value> {
        let [x, y, w, h] = rect;
        let id = self.id();
        // Deterministic seeds keep exports reproducible.
        let seed = (self.next.wrapping_mul(2_654_435_761) % 2_000_000_000) as i64 + 1;
        let Value::Object(map) = json!({
            "id": id,
            "type": kind,
            "x": r2(x),
            "y": r2(y),
            "width": r2(w.abs()),
            "height": r2(h.abs()),
            "angle": 0,
            "strokeColor": hex(stroke),
            "backgroundColor": "transparent",
            "fillStyle": "solid",
            "strokeWidth": 2,
            "strokeStyle": "solid",
            "roughness": 0,
            "opacity": opacity(stroke[3]),
            "groupIds": [],
            "frameId": frame,
            "roundness": null,
            "seed": seed,
            "version": 1,
            "versionNonce": seed / 2 + 7,
            "isDeleted": false,
            "boundElements": null,
            "updated": self.updated,
            "link": null,
            "locked": false,
        }) else {
            unreachable!()
        };
        map
    }

    /// Bounding box and points relative to the first point.
    fn relative(points: &[[f64; 2]]) -> ([f64; 4], Vec<Value>) {
        let first = points.first().copied().unwrap_or([0.0, 0.0]);
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in points {
            (l, t, r, b) = (l.min(p[0]), t.min(p[1]), r.max(p[0]), b.max(p[1]));
        }
        let rel = points
            .iter()
            .map(|p| json!([r2(p[0] - first[0]), r2(p[1] - first[1])]))
            .collect();
        ([first[0], first[1], r - l, b - t], rel)
    }

    fn stroke(&mut self, s: &FlatStroke, frame: Option<&str>) {
        if s.points.is_empty() {
            return;
        }
        let ([x, y, w, h], points) = Self::relative(&s.points);
        let mut color = s.color;
        if s.tool == Tool::Highlighter {
            // Excalidraw has no highlighter: a translucent stroke.
            color[3] = (crate::marker::ALPHA * 255.0) as u8;
        }
        let mut e = self.base("freedraw", [x, y, w, h], color, frame);
        // Inverse of the width curve used on import: width = size · (0.4 + 1.2 · pressure).
        let (size, pressures): (f64, Vec<f64>) = if s.uniform() {
            (s.max_width() / FREEDRAW_SIZE, vec![0.5; s.points.len()])
        } else {
            let size = s.max_width() / (FREEDRAW_SIZE * 1.6);
            let pressures = s
                .widths
                .iter()
                .map(|w| r2(((w / (size * FREEDRAW_SIZE) - 0.4) / 1.2).clamp(0.0, 1.0)))
                .collect();
            (size, pressures)
        };
        e.insert("strokeWidth".into(), json!(r2(size.max(0.1))));
        e.insert("points".into(), Value::Array(points));
        e.insert("pressures".into(), json!(pressures));
        e.insert("simulatePressure".into(), json!(false));
        e.insert("lastCommittedPoint".into(), Value::Null);
        self.elements.push(Value::Object(e));
    }

    fn text(&mut self, t: &FlatText, frame: Option<&str>) {
        if t.text.trim().is_empty() {
            return;
        }
        let lines: Vec<&str> = t.text.split('\n').collect();
        let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
        let width = t.width.unwrap_or(longest * t.size * 0.55);
        let height = lines.len() as f64 * t.size * 1.25;
        let mut e = self.base("text", [t.x, t.y, width, height], t.color, frame);
        let family = match t.font {
            FontKey::Hand => 5,
            FontKey::Mono => 3,
            _ => 2,
        };
        let align = match t.align {
            Align::Center => "center",
            Align::Right => "right",
            Align::Left => "left",
        };
        e.insert("text".into(), json!(t.text));
        e.insert("originalText".into(), json!(t.text));
        e.insert("fontSize".into(), json!(r2(t.size)));
        e.insert("fontFamily".into(), json!(family));
        e.insert("textAlign".into(), json!(align));
        e.insert("verticalAlign".into(), json!("top"));
        e.insert("containerId".into(), Value::Null);
        e.insert("lineHeight".into(), json!(1.25));
        e.insert("autoResize".into(), json!(t.width.is_none()));
        self.elements.push(Value::Object(e));
    }

    fn image(
        &mut self,
        rect: [f64; 4],
        rotation: f64,
        bytes: &[u8],
        ext: &str,
        frame: Option<&str>,
    ) {
        let mime = match ext {
            "jpg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "image/png",
        };
        let file_id = format!("kritzel-image-{}", self.files.len() + 1);
        self.files.insert(
            file_id.clone(),
            json!({
                "mimeType": mime,
                "id": file_id,
                "dataURL": format!("data:{mime};base64,{}", units::base64_encode(bytes)),
                "created": self.updated,
            }),
        );
        let mut e = self.base("image", rect, [0, 0, 0, 255], frame);
        e.insert("strokeColor".into(), json!("transparent"));
        e.insert("angle".into(), json!(rotation));
        e.insert("fileId".into(), json!(file_id));
        e.insert("status".into(), json!("saved"));
        e.insert("scale".into(), json!([1, 1]));
        self.elements.push(Value::Object(e));
    }

    /// Linear element (`line` or `arrow`) through absolute points.
    fn linear(
        &mut self,
        s: &Shape,
        kind: &str,
        points: &[[f64; 2]],
        heads: (bool, bool),
        fill: bool,
        frame: Option<&str>,
    ) {
        if points.len() < 2 {
            return;
        }
        let (rect, rel) = Self::relative(points);
        let mut e = self.shape_base(s, kind, rect, frame);
        if !fill {
            e.insert("backgroundColor".into(), json!("transparent"));
        }
        e.insert("points".into(), Value::Array(rel));
        e.insert("lastCommittedPoint".into(), Value::Null);
        e.insert("startBinding".into(), Value::Null);
        e.insert("endBinding".into(), Value::Null);
        let head = |on: bool| if on { json!("arrow") } else { Value::Null };
        e.insert("startArrowhead".into(), head(heads.0));
        e.insert("endArrowhead".into(), head(heads.1));
        if fill {
            e.insert("polygon".into(), json!(true));
        }
        self.elements.push(Value::Object(e));
    }

    /// Base of a shape element: color, width, dash and fill of the Kritzel shape.
    fn shape_base(
        &mut self,
        s: &Shape,
        kind: &str,
        rect: [f64; 4],
        frame: Option<&str>,
    ) -> Map<String, Value> {
        let mut color = units::rgba(s.c);
        if s.pen == "HIGHLIGHTER" {
            color[3] = (crate::marker::ALPHA * 255.0) as u8;
        }
        let mut e = self.base(kind, rect, color, frame);
        let width = s.w * f64::from(crate::ink_geometry::width_factor(&s.pen, 0.5));
        e.insert("strokeWidth".into(), json!(r2(width.max(0.1))));
        let style = match s.d.unwrap_or(0) & 0xF {
            1 | 3 => "dashed",
            2 => "dotted",
            _ => "solid",
        };
        e.insert("strokeStyle".into(), json!(style));
        if let Some(f) = s.f {
            e.insert("backgroundColor".into(), json!(hex(units::rgba(f))));
        }
        e
    }

    fn shape(&mut self, s: &Shape, offset: [f64; 2], frame: Option<&str>) {
        let pairs: Vec<[f64; 2]> =
            s.p.as_chunks::<2>()
                .0
                .iter()
                .map(|p| [p[0] + offset[0], p[1] + offset[1]])
                .collect();
        let at = |i: usize| pairs.get(i).copied().unwrap_or([0.0, 0.0]);
        match s.k.as_str() {
            "RECT" | "DIAMOND" if pairs.len() >= 2 => {
                let (a, b) = (at(0), at(1));
                let rect = [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    (b[0] - a[0]).abs(),
                    (b[1] - a[1]).abs(),
                ];
                let kind = if s.k == "RECT" {
                    "rectangle"
                } else {
                    "diamond"
                };
                let mut e = self.shape_base(s, kind, rect, frame);
                let round = s
                    .extra
                    .get("roundCorners")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if round {
                    e.insert("roundness".into(), json!({"type": 3}));
                }
                self.elements.push(Value::Object(e));
            }
            "ELLIPSE" if pairs.len() >= 3 => {
                let (c, u, v) = (at(0), at(1), at(2));
                let (ux, uy) = (u[0] - c[0], u[1] - c[1]);
                let (rx, ry) = (ux.hypot(uy), (v[0] - c[0]).hypot(v[1] - c[1]));
                let angle = uy.atan2(ux);
                let rect = [c[0] - rx, c[1] - ry, 2.0 * rx, 2.0 * ry];
                let mut e = self.shape_base(s, "ellipse", rect, frame);
                e.insert("angle".into(), json!(angle));
                self.elements.push(Value::Object(e));
            }
            "POLY" if pairs.len() >= 3 => {
                let mut closed = pairs.clone();
                closed.push(pairs[0]);
                self.linear(s, "line", &closed, (false, false), true, frame);
            }
            "LINE" | "CURVE" => self.linear(s, "line", &pairs, (false, false), false, frame),
            "ARROW" | "CURVE_ARROW" => self.linear(s, "arrow", &pairs, (false, true), false, frame),
            "DOUBLE_ARROW" => self.linear(s, "arrow", &pairs, (true, true), false, frame),
            // Stars, arcs, math shapes and anything else: their drawn outline as lines.
            _ => {
                for path in crate::geom::base_paths(s) {
                    let moved: Vec<[f64; 2]> = path
                        .iter()
                        .map(|p| [p[0] + offset[0], p[1] + offset[1]])
                        .collect();
                    let closed = moved.len() > 2
                        && moved.first().zip(moved.last()).is_some_and(|(a, b)| {
                            (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
                        });
                    self.linear(
                        s,
                        "line",
                        &moved,
                        (false, false),
                        closed && s.f.is_some(),
                        frame,
                    );
                }
            }
        }
    }

    /// A frame element; its children must name it in `frameId`.
    fn frame(&mut self, rect: [f64; 4], name: &str) -> (String, Value) {
        let mut e = self.base("frame", rect, [0xbb, 0xbb, 0xbb, 255], None);
        e.insert("name".into(), json!(name));
        let id = e["id"].as_str().unwrap_or_default().to_string();
        (id, Value::Object(e))
    }

    fn items(&mut self, page: &FlatPage<'_>, offset: [f64; 2], frame: Option<&str>) {
        let moved = |x: f64, y: f64| [x + offset[0], y + offset[1]];
        for item in &page.items {
            match item {
                Item::Stroke(s) => {
                    let mut s = s.clone();
                    for p in &mut s.points {
                        *p = moved(p[0], p[1]);
                    }
                    self.stroke(&s, frame);
                }
                Item::Text(t) => {
                    let mut t = t.clone();
                    [t.x, t.y] = moved(t.x, t.y);
                    self.text(&t, frame);
                }
                Item::Image(i) => {
                    let [x, y, w, h] = i.rect;
                    let [x, y] = moved(x, y);
                    self.image([x, y, w, h], i.rotation, &i.bytes, i.ext, frame);
                }
                Item::Shape(s) => self.shape(s, offset, frame),
                // Comments and charts are converted by `flatten`; nothing native reaches here.
                Item::Native(_) => {}
            }
        }
    }
}

pub fn export(file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
    let mut report = Report::default();
    let flat = flatten::flatten(file, options, |c| EXCALIDRAW.support(c), &mut report)?;
    let mut w = Writer {
        elements: Vec::new(),
        files: Map::new(),
        next: 0,
        updated: file.meta.modified.max(1),
        report,
    };
    let mut top = 0.0;
    let mut paper_background = None;
    let mut lines_dropped = false;
    for (number, page) in flat.pages.iter().enumerate() {
        if let Background::Paper(p) = &page.background {
            lines_dropped |= p.template != "BLANK";
        }
        if page.endless {
            // The first page keeps its coordinates exactly; later ones move below what came before.
            let offset = if number == 0 {
                [0.0, 0.0]
            } else {
                [-page.origin[0], top - page.origin[1]]
            };
            w.items(page, offset, None);
            for (i, f) in page.frames.iter().enumerate() {
                let rect = [f[0] + offset[0], f[1] + offset[1], f[2], f[3]];
                let (_, frame) = w.frame(rect, &format!("Rahmen {}", i + 1));
                w.elements.push(frame);
            }
            if let Background::Paper(p) = &page.background {
                paper_background.get_or_insert(p.color);
            }
            top = page.origin[1] + offset[1] + page.h + PAGE_GAP;
            continue;
        } else {
            let rect = [0.0, top, page.w, page.h];
            let (frame_id, frame) = w.frame(rect, &format!("Seite {}", number + 1));
            // The sheet: locked, in the paper color, marked so a re-import does not turn it into a rectangle.
            let paper = match &page.background {
                Background::Paper(p) => p.color.unwrap_or(0xFF_FFFF),
                Background::Pdf { .. } => 0xFF_FFFF,
            };
            let [_, r, g, b] = paper.to_be_bytes();
            let mut sheet = w.base("rectangle", rect, [0xce, 0xd4, 0xda, 255], Some(&frame_id));
            sheet.insert("backgroundColor".into(), json!(hex([r, g, b, 255])));
            sheet.insert("strokeWidth".into(), json!(1));
            sheet.insert("locked".into(), json!(true));
            sheet.insert("customData".into(), json!({ PAPER_MARK: true }));
            w.elements.push(Value::Object(sheet));
            w.items(page, [0.0, top], Some(&frame_id));
            w.elements.push(frame);
        }
        top += page.h + PAGE_GAP;
    }
    if lines_dropped {
        w.report
            .note("Papiervorlagen: als Blatt in der Papierfarbe, ohne Linien");
    }
    let background = paper_background
        .flatten()
        .map(|c| {
            let [_, r, g, b] = c.to_be_bytes();
            hex([r, g, b, 255])
        })
        .unwrap_or_else(|| "#ffffff".into());
    let scene = json!({
        "type": "excalidraw",
        "version": 2,
        "source": "Kritzel",
        "elements": w.elements,
        "appState": { "viewBackgroundColor": background, "gridSize": null },
        "files": w.files,
    });
    let bytes = serde_json::to_vec_pretty(&scene).map_err(|e| e.to_string())?;
    Ok(Exported {
        files: vec![ExportedFile {
            suffix: String::new(),
            bytes,
        }],
        report: w.report,
    })
}
