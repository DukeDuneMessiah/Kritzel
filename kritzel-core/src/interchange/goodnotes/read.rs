//! Reading a `.goodnotes` file into a notebook. The format is documented in `mod.rs`.

use super::super::builder::{Ink, NotebookBuilder, Paper, Tool, Widths};
use super::super::format::{ImportContext, ImportInput, Imported};
use super::super::units;
use super::wire::{self, Message, Tpl};
use crate::model::{Element, Extra, Shape};
use std::collections::HashMap;
use std::io::{Cursor, Read};

/// Goodnotes measures at 132 units per inch (the iPad's density): a Letter page is 1122 × 1452 units.
pub const PT_PER_UNIT: f64 = 72.0 / 132.0;

/// Margin around the content of an infinite page, in points.
const BOARD_MARGIN: f64 = 40.0;

fn damaged(error: impl std::fmt::Display) -> String {
    format!("Die Goodnotes-Datei ist beschädigt: {error}")
}

/// The ZIP archive, read entry by entry.
struct Archive<'a> {
    zip: zip::ZipArchive<Cursor<&'a [u8]>>,
    read: u64,
}

impl<'a> Archive<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self, String> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?;
        Ok(Archive { zip, read: 0 })
    }

    /// An entry's content; `None` if it is missing. The total stays below [`units::MAX_INFLATED`].
    fn entry(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let mut entry = match self.zip.by_name(name) {
            Ok(entry) => entry,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(damaged(e)),
        };
        let mut data = Vec::new();
        (&mut entry)
            .take(units::MAX_INFLATED - self.read + 1)
            .read_to_end(&mut data)
            .map_err(damaged)?;
        self.read += data.len() as u64;
        if self.read > units::MAX_INFLATED {
            return Err("Die Datei ist zu gross.".into());
        }
        Ok(Some(data))
    }
}

/// A background: page `index` (from 1) of a PDF attachment, and the page size in Goodnotes units.
#[derive(Clone, Debug, Default)]
struct Background {
    attachment: String,
    index: usize,
    size: Option<[f64; 2]>,
}

/// A page of the document.
#[derive(Clone, Debug, Default)]
struct PageInfo {
    id: String,
    background: String,
    /// Fractional index: pages sort by these bytes.
    order: Vec<u8>,
    deleted: bool,
    /// An infinite canvas ("Board").
    board: bool,
}

/// What the event log describes.
#[derive(Default)]
struct Document {
    /// Attachment id → file id (`attachments/<path>` via [`Document::paths`]).
    attachments: HashMap<String, String>,
    /// File id → path in the archive.
    paths: HashMap<String, String>,
    backgrounds: HashMap<String, Background>,
    pages: Vec<PageInfo>,
}

impl Document {
    fn read(events: &[u8], attachments: &[u8]) -> Self {
        let mut doc = Document::default();
        for record in wire::records(attachments) {
            let m = Message::parse_or_empty(Some(record));
            if let (Some(id), Some(path)) = (m.string(1), m.string(2)) {
                doc.paths.insert(id.into(), path.into());
            }
        }
        let mut index: HashMap<String, usize> = HashMap::new();
        for record in wire::records(events) {
            let Some(event) = Message::parse(record) else {
                continue;
            };
            // Field 1 is the key of the record; the event itself is the next field.
            for (kind, value) in event.fields().filter(|(n, _)| *n != 1) {
                let wire::Value::Bytes(body) = value else {
                    continue;
                };
                let m = Message::parse_or_empty(Some(body));
                let id = m.string(2).unwrap_or_default().to_string();
                // Later events of the same object overwrite the fields they carry (last writer wins).
                let mut page = |doc: &mut Document| -> usize {
                    *index.entry(id.clone()).or_insert_with(|| {
                        doc.pages.push(PageInfo {
                            id: id.clone(),
                            ..Default::default()
                        });
                        doc.pages.len() - 1
                    })
                };
                match kind {
                    // Attachment: its file.
                    6 => {
                        if let (Some(id), Some(file)) = (m.string(1), m.string(2)) {
                            doc.attachments.insert(id.into(), file.into());
                        }
                    }
                    // Background page of a PDF attachment (also the paper templates are PDFs).
                    2 => {
                        let size = m.message(8);
                        let (w, h) = (f64::from(size.float(1)), f64::from(size.float(2)));
                        doc.backgrounds.insert(
                            id.clone(),
                            Background {
                                attachment: m.string(4).unwrap_or_default().into(),
                                index: m.uint(5).map_or(1, |i| i.max(1) as usize),
                                size: (w > 0.0 && h > 0.0).then_some([w, h]),
                            },
                        );
                    }
                    // Page: background and place in the order.
                    54 => {
                        let i = page(&mut doc);
                        if let Some(bg) = m.message(3).string(1) {
                            doc.pages[i].background = bg.into();
                        }
                        if let Some(order) = m.message(4).bytes(1) {
                            doc.pages[i].order = order.to_vec();
                        }
                    }
                    // Page deleted (1) or restored.
                    56 => {
                        let i = page(&mut doc);
                        doc.pages[i].deleted = m.message(3).uint(1) == Some(1);
                    }
                    // Infinite canvas.
                    64 => {
                        let i = page(&mut doc);
                        doc.pages[i].board = true;
                    }
                    _ => {}
                }
            }
        }
        doc.pages.retain(|p| !p.deleted && !p.order.is_empty());
        doc.pages
            .sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        doc
    }

    /// Archive path of an attachment: through `index.attachments.pb` if listed there, else `attachments/<file id>`
    /// (the index does not list every file).
    fn path(&self, attachment: &str) -> Option<String> {
        let file = self
            .attachments
            .get(attachment)
            .map_or(attachment, String::as_str);
        if file.is_empty() {
            return None;
        }
        Some(
            self.paths
                .get(file)
                .cloned()
                .unwrap_or_else(|| format!("attachments/{file}")),
        )
    }
}

/// The page's element file: the page id with its last byte increased by one (wrapping, without carry), as Goodnotes
/// names the layer of a page.
fn notes_name(page: &str) -> Option<String> {
    let (head, last) = page.split_at(page.len().checked_sub(2)?);
    let byte = u8::from_str_radix(last, 16).ok()?.wrapping_add(1);
    Some(format!("notes/{head}{byte:02X}"))
}

/// An element of a page, in Goodnotes units, before scaling.
#[derive(Clone, Debug)]
enum Item {
    Ink {
        points: Vec<[f64; 2]>,
        widths: Vec<f64>,
        color: [u8; 4],
        tool: Tool,
    },
    Shape {
        kind: &'static str,
        points: Vec<f64>,
        width: f64,
        color: [u8; 4],
        tool: Tool,
        /// Fill from a separate fill record (body `9`) that names this shape.
        fill: Option<[u8; 4]>,
    },
    Image {
        attachment: String,
        rect: [f64; 4],
    },
    Text {
        text: String,
        at: [f64; 2],
        width: Option<f64>,
        size: f64,
        color: [u8; 4],
    },
}

impl Item {
    /// Calls `f` for every point (for the extent of an infinite page and for scaling).
    fn points_mut(&mut self, mut f: impl FnMut(&mut f64, &mut f64)) {
        match self {
            Item::Ink { points, .. } => points.iter_mut().for_each(|[x, y]| f(x, y)),
            Item::Shape { points, .. } => points
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .for_each(|[x, y]| f(x, y)),
            Item::Image { rect, .. } => {
                let [x, y, w, h] = rect;
                let (mut x2, mut y2) = (*x + *w, *y + *h);
                f(x, y);
                f(&mut x2, &mut y2);
                *w = x2 - *x;
                *h = y2 - *y;
            }
            Item::Text { at: [x, y], .. } => f(x, y),
        }
    }
}

/// RGBA from a color message (float channels 1–4; protobuf leaves out zeros). A missing color is opaque black.
fn color(m: Option<Message<'_>>) -> [u8; 4] {
    let Some(m) = m else {
        return [0, 0, 0, 255];
    };
    let channel = |n| (f64::from(m.float(n)).clamp(0.0, 1.0) * 255.0).round() as u8;
    [channel(1), channel(2), channel(3), channel(4)]
}

/// Points of a quadratic Bézier from `p0` (exclusive) to `p2`, with widths.
fn quad(out: &mut Vec<[f64; 3]>, c: [f64; 3], p: [f64; 3]) {
    let Some(&p0) = out.last() else {
        out.push(p);
        return;
    };
    // Segments are short (a few units); longer ones get more samples so curves stay round.
    let length = (c[0] - p0[0]).hypot(c[1] - p0[1]) + (p[0] - c[0]).hypot(p[1] - c[1]);
    let steps = (length / 6.0).ceil().clamp(1.0, 16.0) as usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let u = 1.0 - t;
        out.push(std::array::from_fn(|k| {
            u * u * p0[k] + 2.0 * u * t * c[k] + t * t * p[k]
        }));
    }
}

/// Paths of a stroke's geometry blob. Two layouts exist:
/// - `vA(v)A(u)A(u)…` (pens with varying width): commands 0/4 start a path (x, y, width, [angle]) from the first
///   float array, commands 1/5 add a quadratic segment (control and end point with widths, [angles, …]) from the
///   second one;
/// - `vuA(v)A(S(uu))A(S(uuuu))…` (one width): the width, then commands 0 (move to x, y) and 1 (quadratic segment).
fn stroke_paths(values: &[Tpl]) -> Vec<Vec<[f64; 3]>> {
    let mut paths: Vec<Vec<[f64; 3]>> = Vec::new();
    let f = |v: f32| f64::from(v);
    match values {
        [Tpl::U16(_), Tpl::U16s(cmds), Tpl::F32s(a), Tpl::F32s(b), ..] => {
            let (mut ia, mut ib) = (0, 0);
            for &cmd in cmds {
                let (start, size) = match cmd {
                    0 => (true, 3),
                    4 => (true, 4),
                    1 => (false, 6),
                    5 => (false, 9),
                    _ => return paths,
                };
                if start {
                    let Some(v) = a.get(ia..ia + size) else {
                        return paths;
                    };
                    ia += size;
                    paths.push(vec![[f(v[0]), f(v[1]), f(v[2])]]);
                } else {
                    let Some(v) = b.get(ib..ib + size) else {
                        return paths;
                    };
                    ib += size;
                    if paths.is_empty() {
                        paths.push(Vec::new());
                    }
                    let path = paths.last_mut().expect("pushed above");
                    quad(
                        path,
                        [f(v[0]), f(v[1]), f(v[2])],
                        [f(v[3]), f(v[4]), f(v[5])],
                    );
                }
            }
        }
        [Tpl::U16(_), Tpl::F32(width), Tpl::U16s(cmds), Tpl::F32s(moves), Tpl::F32s(quads), ..] => {
            let w = f(*width);
            let (mut im, mut iq) = (0, 0);
            for &cmd in cmds {
                match cmd {
                    0 => {
                        let Some(v) = moves.get(im..im + 2) else {
                            return paths;
                        };
                        im += 2;
                        paths.push(vec![[f(v[0]), f(v[1]), w]]);
                    }
                    1 => {
                        let Some(v) = quads.get(iq..iq + 4) else {
                            return paths;
                        };
                        iq += 4;
                        if paths.is_empty() {
                            paths.push(Vec::new());
                        }
                        let path = paths.last_mut().expect("pushed above");
                        quad(path, [f(v[0]), f(v[1]), w], [f(v[2]), f(v[3]), w]);
                    }
                    _ => return paths,
                }
            }
        }
        _ => {}
    }
    paths.retain(|p| !p.is_empty());
    paths
}

/// A shape (field 9 of a stroke): line or polyline (1), quadratic arc with start, control and end point (2),
/// rectangle by center and size (3), ellipse by center, radii and rotation (4).
fn shape(
    m: &Message<'_>,
    color: [u8; 4],
    tool: Tool,
    offset: [f64; 2],
    fill: Option<[u8; 4]>,
) -> Vec<Item> {
    let width = f64::from(m.float(15)).max(0.1);
    let [dx, dy] = offset;
    let mut items = Vec::new();
    let made = |kind: &'static str, points: Vec<[f64; 2]>| {
        let points: Vec<f64> = points.iter().flat_map(|[x, y]| [x + dx, y + dy]).collect();
        (points.iter().all(|v| v.is_finite()) && points.len() >= 4).then_some(Item::Shape {
            kind,
            points,
            width,
            color,
            tool,
            fill,
        })
    };
    let add = |items: &mut Vec<Item>, kind, points| items.extend(made(kind, points));
    if let Some(line) = m.bytes(1) {
        let line = Message::parse_or_empty(Some(line));
        let points: Vec<[f64; 2]> = line.all_bytes(1).map(wire::point).collect();
        let closed = points.len() > 3 && points.first() == points.last();
        if closed {
            add(&mut items, "POLY", points[..points.len() - 1].to_vec());
        } else {
            add(&mut items, "LINE", points);
        }
    }
    if let Some(arc) = m.bytes(2) {
        let arc = Message::parse_or_empty(Some(arc));
        if let (Some(a), Some(c), Some(e)) = (arc.point(1), arc.point(2), arc.point(3)) {
            let mut path = vec![[a[0] + dx, a[1] + dy, width]];
            quad(
                &mut path,
                [c[0] + dx, c[1] + dy, width],
                [e[0] + dx, e[1] + dy, width],
            );
            items.push(Item::Ink {
                points: path.iter().map(|p| [p[0], p[1]]).collect(),
                widths: vec![width; path.len()],
                color,
                tool,
            });
        }
    }
    if let Some(rect) = m.bytes(3) {
        let rect = Message::parse_or_empty(Some(rect));
        if let (Some([cx, cy]), Some([w, h])) = (rect.point(1), rect.point(2)) {
            add(
                &mut items,
                "RECT",
                vec![[cx - w / 2.0, cy - h / 2.0], [cx + w / 2.0, cy + h / 2.0]],
            );
        }
    }
    if let Some(ellipse) = m.bytes(4) {
        let ellipse = Message::parse_or_empty(Some(ellipse));
        if let (Some([cx, cy]), Some([rx, ry])) = (ellipse.point(1), ellipse.point(2)) {
            let (sin, cos) = f64::from(ellipse.float(3)).sin_cos();
            add(
                &mut items,
                "ELLIPSE",
                vec![
                    [cx, cy],
                    [cx + rx * cos, cy + rx * sin],
                    [cx - ry * sin, cy + ry * cos],
                ],
            );
        }
    }
    items
}

/// A stroke record (field 7): ink paths, or a shape when the paths are empty. `fills` are the fill colors of
/// shapes by their id.
fn stroke(m: &Message<'_>, fills: &HashMap<&str, [u8; 4]>) -> Vec<Item> {
    let color = color(m.bytes(4).and_then(Message::parse));
    let tool = if m.uint(5) == Some(1) {
        Tool::Highlighter
    } else {
        Tool::Pen
    };
    let offset = m.point(6).unwrap_or([0.0, 0.0]);
    let values = m
        .bytes(2)
        .and_then(wire::apple_lz4)
        .and_then(|raw| wire::tpl(&raw));
    let paths = values.as_deref().map(stroke_paths).unwrap_or_default();
    if paths.is_empty() {
        return m
            .bytes(9)
            .and_then(Message::parse)
            .map(|s| {
                let fill = m.string(1).and_then(|id| fills.get(id)).copied();
                shape(&s, color, tool, offset, fill)
            })
            .unwrap_or_default();
    }
    paths
        .into_iter()
        .map(|path| Item::Ink {
            points: path
                .iter()
                .map(|p| [p[0] + offset[0], p[1] + offset[1]])
                .collect(),
            widths: path.iter().map(|p| p[2]).collect(),
            color,
            tool,
        })
        .collect()
}

/// A picture record (field 1): frame (origin, size) and the attachment with the picture.
fn image(m: &Message<'_>) -> Option<Item> {
    let frame = m.message(2);
    let ([x, y], [w, h]) = (frame.point(1)?, frame.point(2)?);
    Some(Item::Image {
        attachment: m.string(4)?.into(),
        rect: [x, y, w, h],
    })
}

/// A text box (field 21): origin, size and the text with its style. The text sits LZ4-compressed in a protobuf
/// (field 1 → 1); font size and color in the style (field 5 → 1, fields 40 and 3).
fn text(m: &Message<'_>) -> Option<Item> {
    let at = m.message(20).point(1)?;
    let width = f64::from(m.message(21).message(2).float(1));
    let content = m.message(32);
    let raw = wire::apple_lz4(content.message(1).bytes(2)?)?;
    let body = Message::parse(&raw)?;
    let text = body.message(1).string(1)?.to_string();
    let style = content.message(5).message(1);
    let size = match f64::from(style.float(40)) {
        s if s > 0.0 => s,
        _ => 24.0,
    };
    Some(Item::Text {
        text,
        at,
        width: (width.is_finite() && width > 0.0).then_some(width),
        size,
        color: color(style.bytes(3).and_then(Message::parse)),
    })
}

/// Elements of a page file in drawing order. Each element is a header (id, erased flag 3, attachment 4, sequence
/// number 9) followed by its body. Erased elements stay in the file and are skipped here.
fn page_items(bytes: &[u8], skipped: &mut HashMap<&'static str, usize>) -> Vec<Item> {
    // Fills of shapes (body 9: shape id in field 5, color in 7) are separate records; collect them first.
    let mut fills: HashMap<&str, [u8; 4]> = HashMap::new();
    for record in wire::records(bytes) {
        let Some(m) = Message::parse(record) else {
            continue;
        };
        if m.first() == Some(9) {
            let body = m.message(9);
            if let Some(id) = body.string(5) {
                fills.insert(id, color(body.bytes(7).and_then(Message::parse)));
            }
        }
    }
    let mut items: Vec<(u64, Item)> = Vec::new();
    let mut header: Option<(bool, u64)> = None;
    for record in wire::records(bytes) {
        let Some(m) = Message::parse(record) else {
            continue;
        };
        // A header starts with the element id as text; a picture body starts with a nested message instead.
        if m.first() == Some(1) && m.string(1).is_some_and(|s| s.len() == 36) {
            header = Some((m.uint(3) == Some(1), m.uint(9).unwrap_or(0)));
            continue;
        }
        let Some((erased, z)) = header.take() else {
            continue;
        };
        if erased {
            continue;
        }
        let Some(kind) = m.first() else {
            continue;
        };
        let body = m.message(kind);
        let found = match kind {
            7 => stroke(&body, &fills),
            1 => image(&body).into_iter().collect(),
            21 => text(&body).into_iter().collect(),
            // Shape fill, applied to its shape above.
            9 => vec![],
            20 => {
                *skipped.entry("Kommentare").or_default() += 1;
                vec![]
            }
            _ => {
                *skipped.entry("Andere Elemente").or_default() += 1;
                vec![]
            }
        };
        items.extend(found.into_iter().map(|item| (z, item)));
    }
    // Stable: parts of one stroke keep their order.
    items.sort_by_key(|(z, _)| *z);
    items.into_iter().map(|(_, item)| item).collect()
}

pub(super) fn import(input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
    let mut archive = Archive::open(&input.bytes)?;
    let events = archive
        .entry("index.events.pb")?
        .ok_or("Die Datei ist kein Goodnotes-Notizbuch (index.events.pb fehlt).")?;
    let attachments = archive.entry("index.attachments.pb")?.unwrap_or_default();
    let doc = Document::read(&events, &attachments);
    drop(events);

    let mut builder = NotebookBuilder::new(&context);
    let mut skipped: HashMap<&'static str, usize> = HashMap::new();
    let mut pdfs: HashMap<String, Option<String>> = HashMap::new();
    let mut missing_background = 0;
    for page in &doc.pages {
        let mut items = match notes_name(&page.id) {
            Some(name) => match archive.entry(&name)? {
                Some(bytes) => page_items(&bytes, &mut skipped),
                None => match archive.entry(&format!("notes/{}", page.id))? {
                    Some(bytes) => page_items(&bytes, &mut skipped),
                    None => Vec::new(),
                },
            },
            None => Vec::new(),
        };
        let background = doc.backgrounds.get(&page.background);
        if page.board {
            // Infinite canvas: the content sits far from the origin; move it to the top left.
            let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
            for item in &mut items {
                item.points_mut(|x, y| {
                    min_x = min_x.min(*x);
                    min_y = min_y.min(*y);
                });
            }
            let (dx, dy) = if min_x.is_finite() && min_y.is_finite() {
                (
                    min_x - BOARD_MARGIN / PT_PER_UNIT,
                    min_y - BOARD_MARGIN / PT_PER_UNIT,
                )
            } else {
                (0.0, 0.0)
            };
            for item in &mut items {
                item.points_mut(|x, y| {
                    *x -= dx;
                    *y -= dy;
                });
            }
            builder.endless_page(&Paper::blank());
        } else if let Some(bg) = background {
            let [w, h] = bg.size.unwrap_or([1122.0, 1452.0]);
            let (w, h) = (w * PT_PER_UNIT, h * PT_PER_UNIT);
            let source = match pdfs.get(&bg.attachment) {
                Some(source) => source.clone(),
                None => {
                    let bytes = match doc.path(&bg.attachment) {
                        Some(path) => archive.entry(&path)?,
                        None => None,
                    };
                    let source = bytes
                        .filter(|b| b.starts_with(b"%PDF-"))
                        .and_then(|b| builder.pdf_source(b).ok());
                    pdfs.insert(bg.attachment.clone(), source.clone());
                    source
                }
            };
            match source {
                Some(source) => {
                    builder.pdf_page(w, h, &source, bg.index - 1);
                }
                None => {
                    missing_background += 1;
                    builder.paper_page(w, h, &Paper::blank());
                }
            }
        } else {
            // No background record: a blank Letter-sized page, as Goodnotes creates by default.
            missing_background += 1;
            builder.paper_page(1122.0 * PT_PER_UNIT, 1452.0 * PT_PER_UNIT, &Paper::blank());
        }
        for mut item in items {
            item.points_mut(|x, y| {
                *x *= PT_PER_UNIT;
                *y *= PT_PER_UNIT;
            });
            add(&mut builder, &mut archive, &doc, item)?;
        }
    }
    if missing_background > 0 {
        builder.report().note(format!(
            "{missing_background} Seite(n) ohne lesbaren Hintergrund wurden als leere Seiten übernommen."
        ));
    }
    let mut skipped: Vec<_> = skipped.into_iter().collect();
    skipped.sort();
    for (kind, count) in skipped {
        builder
            .report()
            .note(format!("{kind} ({count}) werden noch nicht übernommen."));
    }
    builder.finish()
}

/// Adds one element (already in points) to the current page.
fn add(
    builder: &mut NotebookBuilder,
    archive: &mut Archive<'_>,
    doc: &Document,
    item: Item,
) -> Result<(), String> {
    match item {
        Item::Ink {
            points,
            widths,
            color,
            tool,
        } => builder.stroke(&Ink {
            points,
            widths: Widths::PerPoint(widths.iter().map(|w| w * PT_PER_UNIT).collect()),
            color,
            tool,
        }),
        Item::Shape {
            kind,
            points,
            width,
            color,
            tool,
            fill,
        } => {
            let [r, g, b, a] = color;
            let highlighter = tool == Tool::Highlighter;
            builder.element(Element::Shape(Shape {
                id: String::new(),
                k: kind.into(),
                pen: if highlighter {
                    "HIGHLIGHTER"
                } else {
                    "BALLPOINT"
                }
                .into(),
                c: units::argb(r, g, b, if highlighter { 255 } else { a }),
                w: width * PT_PER_UNIT,
                p: points,
                d: None,
                f: fill.map(|[r, g, b, a]| units::argb(r, g, b, a)),
                extra: Extra::new(),
            }));
        }
        Item::Image { attachment, rect } => {
            let bytes = match doc.path(&attachment) {
                Some(path) => archive.entry(&path)?,
                None => None,
            };
            match bytes {
                Some(bytes) => builder.image(bytes, rect, false),
                None => builder
                    .report()
                    .note("Ein Bild fehlt in der Datei und wurde übersprungen."),
            }
        }
        Item::Text {
            text,
            at,
            width,
            size,
            color,
        } => builder.text_styled(
            at[0],
            at[1],
            size * PT_PER_UNIT,
            color,
            &text,
            super::super::builder::TextStyle {
                width: width.map(|w| w * PT_PER_UNIT),
                ..Default::default()
            },
        ),
    }
    Ok(())
}
