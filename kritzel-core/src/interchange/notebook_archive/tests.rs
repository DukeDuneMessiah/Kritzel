//! Tests build small `.goodnotes` files in code: real Goodnotes files are personal notes and stay local
//! (`import-samples/goodnotes/`, see [`local_samples`]).

use super::super::format::{ImportContext, ImportInput, Importer, NoCompanions};
use super::super::units;
use super::read::PT_PER_UNIT;
use super::wire::{self, Tpl};
use super::*;
use crate::model::Element;
use std::io::Write;

// ---- Writers for the test files -------------------------------------------------------------------------------

fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// A protobuf message under construction.
#[derive(Default, Clone)]
struct Pb(Vec<u8>);

impl Pb {
    fn uint(mut self, n: u32, v: u64) -> Self {
        varint(&mut self.0, u64::from(n) << 3);
        varint(&mut self.0, v);
        self
    }
    fn float(mut self, n: u32, v: f32) -> Self {
        varint(&mut self.0, u64::from(n) << 3 | 5);
        self.0.extend(v.to_le_bytes());
        self
    }
    fn bytes(mut self, n: u32, v: &[u8]) -> Self {
        varint(&mut self.0, u64::from(n) << 3 | 2);
        varint(&mut self.0, v.len() as u64);
        self.0.extend(v);
        self
    }
    fn str(self, n: u32, v: &str) -> Self {
        self.bytes(n, v.as_bytes())
    }
    fn msg(self, n: u32, m: Pb) -> Self {
        self.bytes(n, &m.0)
    }
    fn point(self, n: u32, x: f32, y: f32) -> Self {
        self.msg(n, Pb::default().float(1, x).float(2, y))
    }
}

/// Length-prefixed records.
fn records(list: &[Pb]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in list {
        varint(&mut out, r.0.len() as u64);
        out.extend(&r.0);
    }
    out
}

/// Apple LZ4 container with one stored block (`bv4-`).
fn stored_lz4(data: &[u8]) -> Vec<u8> {
    let mut out = b"bv4-".to_vec();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out.extend(b"bv4$");
    out
}

/// `tpl` container with the given signature and packed values.
fn tpl(signature: &str, body: &[u8]) -> Vec<u8> {
    let mut out = b"tpl\0".to_vec();
    out.extend(((8 + signature.len() + 1 + body.len()) as u32).to_le_bytes());
    out.extend(signature.as_bytes());
    out.push(0);
    out.extend(body);
    out
}

fn u16s(list: &[u16]) -> Vec<u8> {
    let mut out = (list.len() as u32).to_le_bytes().to_vec();
    out.extend(list.iter().flat_map(|v| v.to_le_bytes()));
    out
}

fn f32s(list: &[f32], per_element: usize) -> Vec<u8> {
    let mut out = ((list.len() / per_element) as u32).to_le_bytes().to_vec();
    out.extend(list.iter().flat_map(|v| v.to_le_bytes()));
    out
}

/// Geometry of a pen stroke with varying width: start (x, y, width, angle), then quadratic segments.
fn pen_geometry(start: [f32; 3], segments: &[[f32; 6]]) -> Vec<u8> {
    let mut cmds = vec![4u16];
    cmds.extend(std::iter::repeat_n(5u16, segments.len()));
    let a = [start[0], start[1], start[2], 0.0];
    let b: Vec<f32> = segments
        .iter()
        .flat_map(|s| [s[0], s[1], s[2], s[3], s[4], s[5], 0.0, 0.0, 0.6])
        .collect();
    let mut body = 2u16.to_le_bytes().to_vec();
    body.extend(u16s(&cmds));
    body.extend(f32s(&a, 1));
    body.extend(f32s(&b, 1));
    // The seven remaining arrays (outline and indices) are not read; empty here.
    for _ in 0..7 {
        body.extend(0u32.to_le_bytes());
    }
    tpl("vA(v)A(u)A(u)A(v)A(v)A(u)A(u)A(u)A(u)A(v)", &body)
}

/// Geometry of a stroke with one width: move to, then quadratic segments (control, end). Without a start the
/// geometry is empty, as for shapes.
fn fixed_geometry(width: f32, start: Option<[f32; 2]>, segments: &[[f32; 4]]) -> Vec<u8> {
    let mut cmds: Vec<u16> = start.iter().map(|_| 0).collect();
    cmds.extend(std::iter::repeat_n(1u16, segments.len()));
    let mut body = 2u16.to_le_bytes().to_vec();
    body.extend(width.to_le_bytes());
    body.extend(u16s(&cmds));
    body.extend(f32s(start.as_ref().map_or(&[][..], |s| &s[..]), 2));
    let quads: Vec<f32> = segments.iter().flatten().copied().collect();
    body.extend(f32s(&quads, 4));
    body.extend(1u16.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    tpl("vuA(v)A(S(uu))A(S(uuuu))vA(f)", &body)
}

fn header(id: &str, z: u64, erased: bool) -> Pb {
    let h = Pb::default().str(1, id).uint(9, z);
    if erased {
        h.uint(3, 1)
    } else {
        h
    }
}

fn uuid(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000000{n:02X}")
}

const PDF: &[u8] = b"%PDF-1.4 test";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000IHDR";

/// A notebook with two live pages (stored in reverse order), one deleted page, a pen stroke, an erased stroke, a
/// highlighter, a rectangle, a line, an ellipse, an arc, a picture and a text box.
fn sample() -> Vec<u8> {
    let doc = "D0C";
    let (page_a, page_b, page_c) = (uuid(0x10), uuid(0x20), uuid(0xFF));
    let (bg_a, bg_b) = (uuid(0x31), uuid(0x32));
    let (pdf_att, img_att) = (uuid(0x41), uuid(0x42));
    let events = records(&[
        Pb::default()
            .str(1, &pdf_att)
            .msg(6, Pb::default().str(1, &pdf_att).str(2, "F1")),
        Pb::default()
            .str(1, &img_att)
            .msg(6, Pb::default().str(1, &img_att).str(2, "F2")),
        Pb::default().str(1, &bg_a).msg(
            2,
            Pb::default()
                .str(1, doc)
                .str(2, &bg_a)
                .str(4, &pdf_att)
                .uint(5, 1)
                .point(8, 1122.0, 1452.0),
        ),
        Pb::default().str(1, &bg_b).msg(
            2,
            Pb::default()
                .str(1, doc)
                .str(2, &bg_b)
                .str(4, &pdf_att)
                .uint(5, 2)
                .point(8, 1122.0, 1452.0),
        ),
        // Stored order: B, C, A; the order keys put A first.
        Pb::default().str(1, &page_b).msg(
            54,
            Pb::default()
                .str(1, doc)
                .str(2, &page_b)
                .msg(3, Pb::default().str(1, &bg_b))
                .msg(4, Pb::default().str(1, "a2")),
        ),
        Pb::default().str(1, &page_c).msg(
            54,
            Pb::default()
                .str(1, doc)
                .str(2, &page_c)
                .msg(3, Pb::default().str(1, &bg_b))
                .msg(4, Pb::default().str(1, "a3")),
        ),
        Pb::default().str(1, &page_a).msg(
            54,
            Pb::default()
                .str(1, doc)
                .str(2, &page_a)
                .msg(3, Pb::default().str(1, &bg_a))
                .msg(4, Pb::default().str(1, "a1")),
        ),
        Pb::default().str(1, &page_c).msg(
            56,
            Pb::default()
                .str(1, doc)
                .str(2, &page_c)
                .msg(3, Pb::default().uint(1, 1)),
        ),
    ]);
    let attachments = records(&[
        Pb::default().str(1, "F1").str(2, "attachments/F1"),
        Pb::default().str(1, "F2").str(2, "attachments/F2"),
    ]);
    let black = Pb::default().float(4, 1.0);
    let pen = Pb::default()
        .str(1, &uuid(1))
        .bytes(
            2,
            &stored_lz4(&pen_geometry(
                [110.0, 220.0, 2.0],
                &[[121.0, 220.0, 3.0, 132.0, 220.0, 4.0]],
            )),
        )
        .uint(3, 1)
        .msg(4, black.clone())
        .point(6, 0.0, 0.0);
    let erased = pen.clone();
    let highlighter = Pb::default()
        .str(1, &uuid(3))
        .bytes(
            2,
            &stored_lz4(&fixed_geometry(
                12.0,
                Some([0.0, 0.0]),
                &[[50.0, 0.0, 100.0, 0.0]],
            )),
        )
        .msg(4, Pb::default().float(1, 1.0).float(2, 1.0).float(4, 0.5))
        .uint(5, 1)
        .point(6, 11.0, 22.0);
    let empty = stored_lz4(&fixed_geometry(1.5, None, &[]));
    let empty = &empty[..];
    let shape = |n: u8, body: Pb| {
        Pb::default()
            .str(1, &uuid(n))
            .bytes(2, empty)
            .msg(4, black.clone())
            .msg(9, body.msg(5, Pb::default().uint(2, 1)).float(15, 1.1))
    };
    let rect = shape(
        4,
        Pb::default().msg(
            3,
            Pb::default().point(1, 300.0, 200.0).point(2, 200.0, 100.0),
        ),
    );
    let line = shape(
        5,
        Pb::default().msg(
            1,
            Pb::default()
                .point(1, 0.0, 0.0)
                .point(1, 110.0, 0.0)
                .point(1, 110.0, 220.0),
        ),
    );
    let ellipse = shape(
        6,
        Pb::default().msg(
            4,
            Pb::default()
                .point(1, 500.0, 500.0)
                .point(2, 100.0, 50.0)
                .float(3, 0.0),
        ),
    );
    let arc = shape(
        7,
        Pb::default().msg(
            2,
            Pb::default()
                .point(1, 0.0, 0.0)
                .point(2, 50.0, 100.0)
                .point(3, 100.0, 0.0),
        ),
    );
    let picture = Pb::default()
        .str(1, &uuid(8))
        .msg(2, Pb::default().point(1, 11.0, 22.0).point(2, 110.0, 55.0))
        .str(4, &img_att);
    let content = Pb::default().msg(1, Pb::default().str(1, "Hallo Welt"));
    let textbox = Pb::default()
        .str(1, &uuid(9))
        .msg(20, Pb::default().point(1, 220.0, 330.0))
        .msg(
            21,
            Pb::default().msg(2, Pb::default().float(1, 440.0).float(2, 66.0)),
        )
        .msg(
            32,
            Pb::default()
                .msg(1, Pb::default().bytes(2, &stored_lz4(&content.0)))
                .msg(
                    5,
                    Pb::default().msg(1, Pb::default().float(40, 22.0).msg(3, black.clone())),
                ),
        );
    let page_a_notes = records(&[
        header(&uuid(1), 10, false),
        Pb::default().msg(7, pen),
        header(&uuid(2), 11, true),
        Pb::default().msg(7, erased),
        // Highlighter drawn first (lower sequence number), although stored later.
        header(&uuid(3), 5, false),
        Pb::default().msg(7, highlighter),
        header(&uuid(4), 12, false),
        Pb::default().msg(7, rect),
        // Fill of the rectangle: a record of its own that names the shape.
        header(&uuid(10), 12, false),
        Pb::default().msg(
            9,
            Pb::default()
                .str(1, &uuid(10))
                .str(5, &uuid(4))
                .msg(7, Pb::default().float(3, 1.0).float(4, 0.2)),
        ),
        header(&uuid(5), 13, false),
        Pb::default().msg(7, line),
        header(&uuid(6), 14, false),
        Pb::default().msg(7, ellipse),
        header(&uuid(7), 15, false),
        Pb::default().msg(7, arc),
        header(&uuid(8), 16, false).str(4, &img_att),
        Pb::default().msg(1, picture),
        header(&uuid(9), 17, false),
        Pb::default().msg(21, textbox),
    ]);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, data: &[u8]| {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    };
    put("schema.pb", &[8, 26]);
    put("index.events.pb", &events);
    put("index.attachments.pb", &attachments);
    // Page files: page id with the last byte plus one (A: …10 → …11).
    put(&format!("notes/{}", uuid(0x11)), &page_a_notes);
    put(&format!("notes/{}", uuid(0x21)), &[]);
    put("attachments/F1", PDF);
    put("attachments/F2", PNG);
    zip.finish().unwrap().into_inner()
}

fn import(bytes: Vec<u8>) -> super::super::format::Imported {
    GOODNOTES
        .import(
            ImportInput {
                name: "Heft.goodnotes",
                bytes,
                companions: &NoCompanions,
            },
            ImportContext {
                id: "doc".into(),
                title: "Heft".into(),
                now: 1,
            },
        )
        .unwrap()
}

// ---- Tests ------------------------------------------------------------------------------------------------------

#[test]
fn lz4_blocks_with_overlapping_matches() {
    // "abc" as literals, then a match of 9 bytes at offset 3 (copies its own output).
    let block = [0x35, b'a', b'b', b'c', 3, 0];
    let mut container = b"bv41".to_vec();
    container.extend(12u32.to_le_bytes());
    container.extend((block.len() as u32).to_le_bytes());
    container.extend(block);
    container.extend(stored_lz4(b"!")[..9].iter());
    container.extend(b"bv4$");
    assert_eq!(wire::apple_lz4(&container).unwrap(), b"abcabcabcabc!");
    // A match before the start of the output is rejected, not read out of bounds.
    let mut bad = b"bv41".to_vec();
    bad.extend(12u32.to_le_bytes());
    bad.extend(6u32.to_le_bytes());
    bad.extend([0x35, b'a', b'b', b'c', 9, 0]);
    assert!(wire::apple_lz4(&bad).is_none());
}

#[test]
fn tpl_containers_are_read_packed() {
    let raw = fixed_geometry(1.5, Some([1.0, 2.0]), &[[3.0, 4.0, 5.0, 6.0]]);
    let values = wire::tpl(&raw).unwrap();
    assert_eq!(values[0], Tpl::U16(2));
    assert_eq!(values[1], Tpl::F32(1.5));
    assert_eq!(values[2], Tpl::U16s(vec![0, 1]));
    assert_eq!(values[3], Tpl::F32s(vec![1.0, 2.0]));
    assert_eq!(values[4], Tpl::F32s(vec![3.0, 4.0, 5.0, 6.0]));
    // Truncated input gives None instead of a panic.
    assert!(wire::tpl(&raw[..raw.len() - 3]).is_none());
}

#[test]
fn detects_goodnotes_archives() {
    let bytes = sample();
    assert_eq!(GOODNOTES.sniff("x.zip", &bytes), Confidence::Content);
    assert_eq!(
        GOODNOTES.sniff("x.goodnotes", b"junk"),
        Confidence::Extension
    );
    assert_eq!(GOODNOTES.sniff("x.pdf", PDF), Confidence::No);
    assert_eq!(
        super::super::detect("Heft.goodnotes", &bytes).map(|i| i.info().id),
        Some("goodnotes")
    );
}

#[test]
fn imports_pages_in_order_without_deleted_ones() {
    let imported = import(sample());
    let file = imported.file;
    assert_eq!(file.meta.pages.len(), 2, "page C is deleted");
    // Both pages show the same PDF (stored once), pages 1 and 2 of it, at 1122 × 1452 units.
    assert_eq!(file.meta.sources.len(), 1);
    let first = &file.meta.pages[0];
    assert_eq!(first.extra.get("idx").and_then(|v| v.as_u64()), Some(0));
    assert_eq!(
        file.meta.pages[1].extra.get("idx").and_then(|v| v.as_u64()),
        Some(1)
    );
    assert!((first.w - 1122.0 * PT_PER_UNIT).abs() < 1e-6);
    assert!((first.w - 612.0).abs() < 0.01, "Letter width in points");
}

#[test]
fn imports_strokes_shapes_pictures_and_text() {
    let imported = import(sample());
    let file = imported.file;
    let page = &file.pages[&file.meta.pages[0].id];
    let kinds: Vec<&str> = page
        .elements
        .iter()
        .map(|e| match e {
            Element::Stroke(s) => s.pen.as_str(),
            Element::Shape(s) => s.k.as_str(),
            Element::Image(_) => "image",
            Element::Text(_) => "text",
            _ => "other",
        })
        .collect();
    // Drawing order: highlighter (5), pen (10), erased pen skipped (11), rect, line, ellipse, arc, picture, text.
    assert_eq!(
        kinds,
        [
            "HIGHLIGHTER",
            "FOUNTAIN",
            "RECT",
            "LINE",
            "ELLIPSE",
            "BALLPOINT",
            "image",
            "text"
        ]
    );
    let Element::Stroke(highlighter) = &page.elements[0] else {
        unreachable!()
    };
    // Offset (11, 22) applied, then scaled to points.
    assert!((highlighter.p[0] - 11.0 * PT_PER_UNIT).abs() < 1e-6);
    assert!((highlighter.p[1] - 22.0 * PT_PER_UNIT).abs() < 1e-6);
    assert!((highlighter.w - 12.0 * PT_PER_UNIT).abs() < 1e-6);
    let Element::Stroke(pen) = &page.elements[1] else {
        unreachable!()
    };
    assert!((pen.p[0] - 110.0 * PT_PER_UNIT).abs() < 1e-6);
    // Widths 2 → 4 units: the fountain pen's widest point is 1.5 × w.
    assert!((pen.w * 1.5 - 4.0 * PT_PER_UNIT).abs() < 1e-6);
    assert_eq!(pen.c, units::argb(0, 0, 0, 255));
    let Element::Shape(rect) = &page.elements[2] else {
        unreachable!()
    };
    let expect = [200.0, 150.0, 400.0, 250.0].map(|v| v * PT_PER_UNIT);
    assert!(
        rect.p.iter().zip(expect).all(|(a, b)| (a - b).abs() < 1e-6),
        "{:?}",
        rect.p
    );
    let Element::Shape(line) = &page.elements[3] else {
        unreachable!()
    };
    assert_eq!(line.p.len(), 6, "polyline of three points");
    let Element::Shape(ellipse) = &page.elements[4] else {
        unreachable!()
    };
    let expect = [500.0, 500.0, 600.0, 500.0, 500.0, 550.0].map(|v| v * PT_PER_UNIT);
    assert!(
        ellipse
            .p
            .iter()
            .zip(expect)
            .all(|(a, b)| (a - b).abs() < 1e-6),
        "{:?}",
        ellipse.p
    );
    let Element::Image(image) = &page.elements[6] else {
        unreachable!()
    };
    assert!((image.w - 110.0 * PT_PER_UNIT).abs() < 1e-6);
    assert!(file.entry(&format!("images/{}", image.file)).is_some());
    let Element::Text(text) = &page.elements[7] else {
        unreachable!()
    };
    assert_eq!(text.text, "Hallo Welt");
    assert!((text.size - 22.0 * PT_PER_UNIT).abs() < 1e-6);
    assert!((text.x - 220.0 * PT_PER_UNIT).abs() < 1e-6);
}

#[test]
fn damaged_files_give_errors_not_panics() {
    let bytes = sample();
    for cut in [10, bytes.len() / 3, bytes.len() / 2, bytes.len() - 10] {
        let _ = GOODNOTES.import(
            ImportInput {
                name: "x.goodnotes",
                bytes: bytes[..cut].to_vec(),
                companions: &NoCompanions,
            },
            ImportContext {
                id: "doc".into(),
                title: "x".into(),
                now: 1,
            },
        );
    }
    // Random bytes inside the stroke blobs and records.
    let mut noisy = bytes.clone();
    for i in (200..noisy.len()).step_by(97) {
        noisy[i] ^= 0x5A;
    }
    let _ = GOODNOTES.import(
        ImportInput {
            name: "x.goodnotes",
            bytes: noisy,
            companions: &NoCompanions,
        },
        ImportContext {
            id: "doc".into(),
            title: "x".into(),
            now: 1,
        },
    );
}

/// Imports every `.goodnotes` file under `import-samples/goodnotes/` (local-only, gitignored) and prints what
/// arrived. Run with `cargo test -p kritzel-core --release goodnotes::tests::local_samples -- --ignored --nocapture`.
#[test]
#[ignore = "needs local sample files"]
fn local_samples() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../import-samples/goodnotes");
    let mut files = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "goodnotes") {
                files.push(path);
            }
        }
    }
    files.sort();
    let (mut pages, mut elements, mut failed) = (0, 0, 0);
    let started = std::time::Instant::now();
    for path in &files {
        let bytes = std::fs::read(path).unwrap();
        let result = GOODNOTES.import(
            ImportInput {
                name: "x.goodnotes",
                bytes,
                companions: &NoCompanions,
            },
            ImportContext {
                id: "doc".into(),
                title: "x".into(),
                now: 1,
            },
        );
        match result {
            Ok(imported) => {
                pages += imported.file.meta.pages.len();
                elements += imported
                    .file
                    .pages
                    .values()
                    .map(|p| p.elements.len())
                    .sum::<usize>();
                if !imported.report.notes.is_empty() {
                    println!("{}: {:?}", path.display(), imported.report.notes);
                }
            }
            Err(error) => {
                failed += 1;
                println!("FAILED {}: {error}", path.display());
            }
        }
    }
    println!(
        "{} files, {pages} pages, {elements} elements, {failed} failed, {:.1} s",
        files.len(),
        started.elapsed().as_secs_f64()
    );
    assert_eq!(failed, 0);
}

/// Imports the file named by `KRITZEL_GOODNOTES` and writes it as a vector PDF to `target/goodnotes-check.pdf`, for
/// comparing with Goodnotes' own PDF export by eye. Local-only like [`local_samples`].
#[test]
#[ignore = "needs a local sample file"]
fn local_sample_as_pdf() {
    let Ok(path) = std::env::var("KRITZEL_GOODNOTES") else {
        return;
    };
    let imported = import(std::fs::read(path).unwrap());
    println!("{:?} {:?}", imported.report.counts, imported.report.notes);
    // Vector export takes paper pages only: drop the PDF backgrounds of a copy, the ink is what gets compared.
    let mut file = imported.file;
    for page in &mut file.meta.pages {
        page.extra.remove("src");
        page.extra.remove("idx");
        page.endless = None;
    }
    let pdf = crate::pdf_overlay::export_vector(&file).unwrap();
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/goodnotes-check.pdf");
    std::fs::write(&out, pdf).unwrap();
    println!("{}", out.display());
}

/// A small real PNG (a blue square) for the example.
fn example_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 8, 8);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[40, 110, 230].repeat(64)).unwrap();
    }
    out
}

/// A synthetic Goodnotes notebook for `claude/beispiele/notebook-archive/`: a Letter page with a pressure wave, a
/// highlighter, a filled rectangle, an ellipse, an arc, a line, a picture and a text box, and an infinite board.
fn example_goodnotes() -> Vec<u8> {
    let doc = "BEISPIEL";
    let (page, board) = (uuid(0x50), uuid(0x60));
    let picture_att = uuid(0x70);
    let events = records(&[
        Pb::default()
            .str(1, &picture_att)
            .msg(6, Pb::default().str(1, &picture_att).str(2, "BILD")),
        // Page 1 names a background that is not in the file: blank Letter paper.
        Pb::default().str(1, &page).msg(
            54,
            Pb::default()
                .str(1, doc)
                .str(2, &page)
                .msg(3, Pb::default().str(1, "KEIN-HINTERGRUND"))
                .msg(4, Pb::default().str(1, "a1")),
        ),
        Pb::default().str(1, &board).msg(
            54,
            Pb::default()
                .str(1, doc)
                .str(2, &board)
                .msg(3, Pb::default().str(1, "KEIN-HINTERGRUND"))
                .msg(4, Pb::default().str(1, "a2")),
        ),
        Pb::default().str(1, &board).msg(
            64,
            Pb::default()
                .str(1, doc)
                .str(2, &board)
                .msg(3, Pb::default().str(1, "Board 1")),
        ),
    ]);
    let attachments = records(&[Pb::default().str(1, "BILD").str(2, "attachments/BILD")]);
    // A wave with growing pressure, as quadratic segments.
    let wave = |x0: f32, y0: f32| {
        let segments: Vec<[f32; 6]> = (0..24)
            .map(|i| {
                let x = x0 + 30.0 * (i + 1) as f32;
                let w = 1.5 + 0.12 * i as f32;
                let up = if i % 2 == 0 { -40.0 } else { 40.0 };
                [x - 15.0, y0 + up, w, x, y0, w]
            })
            .collect();
        pen_geometry([x0, y0, 1.5], &segments)
    };
    let blue = Pb::default()
        .float(1, 0.05)
        .float(2, 0.3)
        .float(3, 0.8)
        .float(4, 1.0);
    let black = Pb::default().float(4, 1.0);
    let empty = stored_lz4(&fixed_geometry(2.0, None, &[]));
    let shape = |n: u8, color: &Pb, body: Pb| {
        Pb::default()
            .str(1, &uuid(n))
            .bytes(2, &empty)
            .msg(4, color.clone())
            .msg(9, body.msg(5, Pb::default().uint(2, 1)).float(15, 2.0))
    };
    let content = Pb::default().msg(1, Pb::default().str(1, "Aus Goodnotes übernommen"));
    let page_notes = records(&[
        header(&uuid(1), 1, false),
        Pb::default().msg(
            7,
            Pb::default()
                .str(1, &uuid(1))
                .bytes(
                    2,
                    &stored_lz4(&fixed_geometry(
                        14.0,
                        Some([100.0, 120.0]),
                        &[[300.0, 120.0, 520.0, 120.0]],
                    )),
                )
                .msg(4, Pb::default().float(1, 1.0).float(2, 0.9).float(4, 0.5))
                .uint(5, 1),
        ),
        header(&uuid(2), 2, false),
        Pb::default().msg(
            9,
            Pb::default()
                .str(1, &uuid(2))
                .str(5, &uuid(3))
                .msg(7, Pb::default().float(2, 0.7).float(3, 0.4).float(4, 0.25)),
        ),
        header(&uuid(3), 3, false),
        Pb::default().msg(
            7,
            shape(
                3,
                &black,
                Pb::default().msg(
                    3,
                    Pb::default().point(1, 300.0, 420.0).point(2, 400.0, 160.0),
                ),
            ),
        ),
        header(&uuid(4), 4, false),
        Pb::default().msg(
            7,
            shape(
                4,
                &blue,
                Pb::default().msg(
                    4,
                    Pb::default()
                        .point(1, 800.0, 420.0)
                        .point(2, 160.0, 90.0)
                        .float(3, 0.3),
                ),
            ),
        ),
        header(&uuid(5), 5, false),
        Pb::default().msg(
            7,
            shape(
                5,
                &black,
                Pb::default().msg(
                    2,
                    Pb::default()
                        .point(1, 100.0, 700.0)
                        .point(2, 300.0, 560.0)
                        .point(3, 500.0, 700.0),
                ),
            ),
        ),
        header(&uuid(6), 6, false),
        Pb::default().msg(
            7,
            shape(
                6,
                &black,
                Pb::default().msg(
                    1,
                    Pb::default().point(1, 600.0, 560.0).point(1, 1000.0, 700.0),
                ),
            ),
        ),
        header(&uuid(7), 7, false),
        Pb::default().msg(
            7,
            Pb::default()
                .str(1, &uuid(7))
                .bytes(2, &stored_lz4(&wave(100.0, 900.0)))
                .uint(3, 1)
                .msg(4, blue.clone()),
        ),
        header(&uuid(8), 8, false).str(4, &picture_att),
        Pb::default().msg(
            1,
            Pb::default()
                .str(1, &uuid(8))
                .msg(
                    2,
                    Pb::default().point(1, 850.0, 1050.0).point(2, 150.0, 150.0),
                )
                .str(4, &picture_att),
        ),
        header(&uuid(9), 9, false),
        Pb::default().msg(
            21,
            Pb::default()
                .str(1, &uuid(9))
                .msg(20, Pb::default().point(1, 100.0, 1100.0))
                .msg(
                    21,
                    Pb::default().msg(2, Pb::default().float(1, 600.0).float(2, 60.0)),
                )
                .msg(
                    32,
                    Pb::default()
                        .msg(1, Pb::default().bytes(2, &stored_lz4(&content.0)))
                        .msg(
                            5,
                            Pb::default()
                                .msg(1, Pb::default().float(40, 36.0).msg(3, black.clone())),
                        ),
                ),
        ),
    ]);
    // The board: content far from the origin, as Goodnotes stores it.
    let board_notes = records(&[
        header(&uuid(10), 1, false),
        Pb::default().msg(
            7,
            Pb::default()
                .str(1, &uuid(10))
                .bytes(2, &stored_lz4(&wave(250_000.0, 248_000.0)))
                .uint(3, 1)
                .msg(4, black.clone()),
        ),
    ]);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, data: &[u8]| {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    };
    put("schema.pb", &[8, 26]);
    put("index.events.pb", &events);
    put("index.attachments.pb", &attachments);
    put(&format!("notes/{}", uuid(0x51)), &page_notes);
    put(&format!("notes/{}", uuid(0x61)), &board_notes);
    put("attachments/BILD", &example_png());
    zip.finish().unwrap().into_inner()
}

/// Writes `claude/beispiele/notebook-archive/`: a synthetic Goodnotes notebook and the notebook its import gives.
#[test]
#[ignore = "writes the example files"]
fn example_files_goodnotes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../claude/beispiele/notebook-archive");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = example_goodnotes();
    std::fs::write(dir.join("Beispiel Notizbucharchiv.zip"), &bytes).unwrap();
    let imported = GOODNOTES
        .import(
            ImportInput {
                name: "Beispiel Notizbucharchiv.zip",
                bytes,
                companions: &NoCompanions,
            },
            ImportContext {
                id: "beispielgoodnotes".into(),
                title: "Beispiel Archivimport".into(),
                now: 1_765_324_800_000,
            },
        )
        .unwrap();
    let file = imported.file;
    assert_eq!(file.meta.pages.len(), 2);
    assert_eq!(
        file.meta.pages[1].endless,
        Some(true),
        "the board is an endless page"
    );
    std::fs::write(
        dir.join("Beispiel Archivimport.kritzel"),
        file.write().unwrap(),
    )
    .unwrap();
}
