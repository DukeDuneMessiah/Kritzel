use super::super::format::{
    Companions, Content, ExportOptions, Exporter, Handling, ImportContext, ImportInput, Importer,
    NoCompanions,
};
use super::super::units;
use super::*;
use crate::model::{Element, Extra, Shape};
use std::collections::HashMap;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000IHDR";
const PDF: &[u8] = b"%PDF-1.4 test";

struct Files(HashMap<String, Vec<u8>>);

impl Companions for Files {
    fn read(&self, reference: &str) -> Option<Vec<u8>> {
        self.0.get(reference).cloned()
    }
}

fn context() -> ImportContext {
    ImportContext {
        id: "doc".into(),
        title: "Test".into(),
        now: 1,
    }
}

fn sample() -> String {
    format!(
        r##"<?xml version="1.0" standalone="no"?>
<xournal creator="Xournal++ 1.2.3" fileversion="4">
<title>Xournal++ document</title>
<page width="595.27" height="841.89">
<background type="solid" color="#fff8e0ff" style="lined"/>
<layer>
<stroke tool="pen" color="#ff0000ff" width="2 1 2 3">10 10 20 20 30 30 40 40</stroke>
<stroke tool="highlighter" color="#ffff007f" width="8">0 100 200 100</stroke>
<stroke tool="eraser" color="white" width="5">1 1 2 2</stroke>
</layer>
<layer>
<text font="Sans" size="14" x="50" y="60" color="blue">Hallo &amp; Welt</text>
<image left="100" top="100" right="200" bottom="150">{}</image>
</layer>
</page>
<page width="595" height="842">
<background type="pdf" domain="attach" filename="bg.pdf" pageno="2"/>
<layer/>
</page>
<page width="595" height="842">
<background type="pdf" pageno="3ll"/>
<layer/>
</page>
</xournal>"##,
        units::base64_encode(PNG)
    )
}

fn import(bytes: Vec<u8>, name: &str, companions: &dyn Companions) -> crate::KritzelFile {
    XOURNAL
        .import(
            ImportInput {
                name,
                bytes,
                companions,
            },
            context(),
        )
        .unwrap()
        .file
}

#[test]
fn reads_pages_backgrounds_strokes_text_and_images() {
    let files = Files(HashMap::from([("Notiz.xopp.bg.pdf".into(), PDF.to_vec())]));
    let file = import(units::gzip(sample().as_bytes()), "Notiz.xopp", &files);
    let pages = &file.meta.pages;
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[0].tpl, "LINED");
    assert_eq!(crate::page_template::paper(&pages[0]), Some(0xfff8e0));
    assert_eq!(pages[1].extra["idx"], 1);
    assert_eq!(pages[2].extra["idx"], 2);
    assert_eq!(pages[1].extra["src"], pages[2].extra["src"]);
    assert_eq!(file.meta.sources.len(), 1);

    let elements = &file.pages[&pages[0].id].elements;
    assert_eq!(elements.len(), 5);
    let Element::Stroke(pen) = &elements[0] else {
        panic!()
    };
    assert_eq!(pen.pen, "FOUNTAIN");
    assert_eq!(units::rgba(pen.c), [255, 0, 0, 255]);
    // Widths 1, 2, 3 for the first three points, the last repeats 3.
    let widths = super::super::flatten::stroke_widths(&pen.pen, pen.w, &pen.p);
    for (got, want) in widths.iter().zip([1.0, 2.0, 3.0, 3.0]) {
        assert!((got - want).abs() < 0.01, "{got} {want}");
    }
    let Element::Stroke(marker) = &elements[1] else {
        panic!()
    };
    assert_eq!(marker.pen, "HIGHLIGHTER");
    assert_eq!(units::rgba(marker.c), [255, 255, 0, 255]);
    let Element::Stroke(eraser) = &elements[2] else {
        panic!()
    };
    assert_eq!(units::rgba(eraser.c), [255, 255, 255, 255]);
    let Element::Text(text) = &elements[3] else {
        panic!()
    };
    assert_eq!(text.text, "Hallo & Welt");
    assert_eq!(units::rgba(text.c), [0x33, 0x33, 0xcc, 255]);
    let Element::Image(image) = &elements[4] else {
        panic!()
    };
    assert_eq!((image.w, image.h), (100.0, 50.0));
    assert_eq!(file.entry(&format!("images/{}", image.file)), Some(PNG));
}

#[test]
fn missing_background_pdf_is_reported_not_fatal() {
    let imported = XOURNAL
        .import(
            ImportInput {
                name: "Notiz.xopp",
                bytes: sample().into_bytes(),
                companions: &NoCompanions,
            },
            context(),
        )
        .unwrap();
    assert_eq!(imported.file.meta.pages.len(), 3);
    assert!(imported.file.meta.sources.is_empty());
    assert!(imported.report.notes.iter().any(|n| n.contains("bg.pdf")));
    assert_eq!(
        imported.report.missing,
        ["bg.pdf"],
        "the UI can ask for it by name"
    );
}

#[test]
fn absolute_pdf_path_falls_back_to_the_file_beside_it() {
    let xml = sample().replace(
        r#"domain="attach" filename="bg.pdf""#,
        r#"domain="absolute" filename="/home/someone/Skript.pdf""#,
    );
    let files = Files(HashMap::from([("Skript.pdf".into(), PDF.to_vec())]));
    let file = import(xml.into_bytes(), "Notiz.xoj", &files);
    assert_eq!(file.meta.sources.len(), 1);
}

#[test]
fn reads_the_zip_container() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("content.xml", options).unwrap();
    std::io::Write::write_all(&mut zip, sample().as_bytes()).unwrap();
    zip.start_file("bg.pdf", options).unwrap();
    std::io::Write::write_all(&mut zip, PDF).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert_eq!(XOURNAL.sniff("a.xopp", &bytes), Confidence::Content);
    let file = import(bytes, "a.xopp", &NoCompanions);
    assert_eq!(file.meta.sources.len(), 1);
}

#[test]
fn detection_prefers_content() {
    let gz = units::gzip(sample().as_bytes());
    assert_eq!(XOURNAL.sniff("x.xopp", &gz), Confidence::Content);
    assert_eq!(
        XOURNAL.sniff("x.bin", sample().as_bytes()),
        Confidence::Content
    );
    assert_eq!(XOURNAL.sniff("x.pdf", PDF), Confidence::No);
    assert_eq!(
        super::super::detect("x.xopp", &gz).map(|i| i.info().id),
        Some("xournalpp")
    );
}

#[test]
fn rejects_other_xml() {
    let result = XOURNAL.import(
        ImportInput {
            name: "a.xopp",
            bytes: b"<?xml version=\"1.0\"?><svg/>".to_vec(),
            companions: &NoCompanions,
        },
        context(),
    );
    assert!(result.is_err());
}

fn gunzip_text(bytes: &[u8]) -> String {
    String::from_utf8(units::gunzip(bytes).unwrap()).unwrap()
}

#[test]
fn export_round_trips_through_import() {
    let files = Files(HashMap::from([("Notiz.xopp.bg.pdf".into(), PDF.to_vec())]));
    let original = import(units::gzip(sample().as_bytes()), "Notiz.xopp", &files);
    let exported = XOURNAL
        .export(&original, &ExportOptions::default())
        .unwrap();
    assert_eq!(exported.files.len(), 2);
    assert_eq!(exported.files[1].suffix, BG_SUFFIX);
    assert_eq!(exported.files[1].bytes, PDF);
    let xml = gunzip_text(&exported.files[0].bytes);
    assert!(
        xml.contains(r#"domain="attach" filename="bg.pdf" pageno="2""#),
        "{xml}"
    );
    assert!(
        xml.contains(r##"tool="highlighter" color="#ffff007f""##),
        "{xml}"
    );

    let back = Files(HashMap::from([(
        format!("Kopie.xopp{BG_SUFFIX}"),
        exported.files[1].bytes.clone(),
    )]));
    let again = import(exported.files[0].bytes.clone(), "Kopie.xopp", &back);
    assert_eq!(again.meta.pages.len(), 3);
    assert_eq!(again.meta.pages[0].tpl, "LINED");
    assert_eq!(again.meta.sources.len(), 1);
    assert_eq!(again.meta.pages[2].extra["idx"], 2);
    let before = &original.pages[&original.meta.pages[0].id].elements;
    let after = &again.pages[&again.meta.pages[0].id].elements;
    assert_eq!(before.len(), after.len());
    let (Element::Stroke(a), Element::Stroke(b)) = (&before[0], &after[0]) else {
        panic!()
    };
    let wa = super::super::flatten::stroke_widths(&a.pen, a.w, &a.p);
    let wb = super::super::flatten::stroke_widths(&b.pen, b.w, &b.p);
    for (x, y) in wa.iter().zip(&wb) {
        assert!((x - y).abs() < 0.01);
    }
    assert_eq!(a.c, b.c);
}

#[test]
fn content_the_format_holds_can_be_left_out_too() {
    let files = Files(HashMap::from([("Notiz.xopp.bg.pdf".into(), PDF.to_vec())]));
    let original = import(units::gzip(sample().as_bytes()), "Notiz.xopp", &files);
    let present = super::super::flatten::present(&original, &[]);
    assert!(present.contains(&Content::Handwriting));
    let mut options = ExportOptions::default();
    for content in [
        Content::Handwriting,
        Content::Texts,
        Content::Images,
        Content::PdfBackgrounds,
    ] {
        options.handling.insert(content, Handling::Drop);
    }
    let exported = XOURNAL.export(&original, &options).unwrap();
    assert_eq!(exported.files.len(), 1, "no background PDF beside it");
    let xml = gunzip_text(&exported.files[0].bytes);
    for tag in ["<stroke", "<text", "<image", r#"type="pdf""#] {
        assert!(!xml.contains(tag), "{tag} in {xml}");
    }
    assert!(exported
        .report
        .notes
        .iter()
        .any(|n| n == "Handschrift: weggelassen"));
}

fn shape_notebook() -> crate::KritzelFile {
    let mut file = crate::KritzelFile::new(
        serde_json::from_str(
            r#"{"id":"d","title":"S","pages":[{"id":"p","w":600,"h":800,"tpl":"CORNELL"}]}"#,
        )
        .unwrap(),
    );
    file.pages
        .get_mut("p")
        .unwrap()
        .elements
        .push(Element::Shape(Shape {
            id: "r".into(),
            k: "RECT".into(),
            pen: "BALLPOINT".into(),
            c: units::argb(0, 0, 255, 255),
            w: 2.0,
            p: vec![10.0, 10.0, 110.0, 60.0],
            d: None,
            f: None,
            extra: Extra::new(),
        }));
    file
}

#[test]
fn shapes_become_strokes_or_are_dropped_as_chosen() {
    let file = shape_notebook();
    let exported = XOURNAL.export(&file, &ExportOptions::default()).unwrap();
    let xml = gunzip_text(&exported.files[0].bytes);
    assert!(xml.contains("<stroke"), "{xml}");
    assert!(xml.contains(r#"style="lined""#));
    assert!(exported
        .report
        .notes
        .iter()
        .any(|n| n.starts_with("Formen")));
    assert!(exported
        .report
        .notes
        .iter()
        .any(|n| n.starts_with("Papiervorlagen")));

    let mut options = ExportOptions::default();
    options.handling.insert(Content::Shapes, Handling::Drop);
    options
        .handling
        .insert(Content::PaperTemplates, Handling::Drop);
    let exported = XOURNAL.export(&file, &options).unwrap();
    let xml = gunzip_text(&exported.files[0].bytes);
    assert!(!xml.contains("<stroke"));
    assert!(xml.contains(r#"style="plain""#));
}

#[test]
fn endless_page_becomes_a_page_around_its_content() {
    let mut file = crate::KritzelFile::new(
        serde_json::from_str(r#"{"id":"d","title":"E","pages":[{"id":"p","w":595,"h":842,"tpl":"GRID","endless":true}]}"#)
            .unwrap(),
    );
    file.pages
        .get_mut("p")
        .unwrap()
        .elements
        .push(Element::Stroke(crate::model::Stroke {
            id: "s".into(),
            pen: "BALLPOINT".into(),
            c: units::argb(0, 0, 0, 255),
            w: 2.0,
            p: vec![-500.0, -300.0, 0.5, 1500.0, 2000.0, 0.5],
            d: None,
            extra: Extra::new(),
        }));
    let exported = XOURNAL.export(&file, &ExportOptions::default()).unwrap();
    let again = import(exported.files[0].bytes.clone(), "e.xopp", &NoCompanions);
    let page = &again.meta.pages[0];
    assert!(page.w > 2000.0 && page.h > 2300.0, "{} {}", page.w, page.h);
    let Element::Stroke(s) = &again.pages[&page.id].elements[0] else {
        panic!()
    };
    // Moved so the content starts at the margin.
    assert!(s.p[0] > 0.0 && s.p[1] > 0.0);
}

/// Synthetic Xournal++ file for `claude/beispiele/xournal/`: handwriting with pressure, highlighter, text, a lined
/// and a graph page with a paper color.
fn example_xml() -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" standalone=\"no\"?>\n<xournal creator=\"Xournal++ 1.2.3\" fileversion=\"4\">\n\
         <title>Xournal++ document</title>\n<page width=\"595.28\" height=\"841.89\">\n\
         <background type=\"solid\" color=\"#ffffffff\" style=\"lined\"/>\n<layer>\n",
    );
    // A wave whose width follows a pressure curve, as a pressure-sensitive Xournal++ pen stores it.
    let points: Vec<(f64, f64)> = (0..=80)
        .map(|i| {
            let t = i as f64 / 80.0;
            (
                80.0 + 420.0 * t,
                200.0 + 30.0 * (t * std::f64::consts::TAU * 2.0).sin(),
            )
        })
        .collect();
    let mut width = String::from("1.41");
    for i in 0..points.len() - 1 {
        let t = i as f64 / 80.0;
        width.push_str(&format!(
            " {:.3}",
            0.6 + 2.2 * (t * std::f64::consts::PI).sin()
        ));
    }
    let coords: Vec<String> = points
        .iter()
        .map(|(x, y)| format!("{x:.2} {y:.2}"))
        .collect();
    out.push_str(&format!(
        "<stroke tool=\"pen\" color=\"#1a3fb0ff\" width=\"{width}\">{}</stroke>\n",
        coords.join(" ")
    ));
    // A circle with a uniform pen, and a highlighter under the text.
    let circle: Vec<String> = (0..=48)
        .map(|i| {
            let a = i as f64 / 48.0 * std::f64::consts::TAU;
            format!(
                "{:.2} {:.2}",
                300.0 + 60.0 * a.cos(),
                380.0 + 60.0 * a.sin()
            )
        })
        .collect();
    out.push_str(&format!(
        "<stroke tool=\"pen\" color=\"#c62828ff\" width=\"2.26\">{}</stroke>\n",
        circle.join(" ")
    ));
    out.push_str(
        "<stroke tool=\"highlighter\" color=\"#ffeb3b7f\" width=\"14\">72 112 330 112</stroke>\n\
         <text font=\"Sans\" size=\"16\" x=\"72\" y=\"100\" color=\"#000000ff\">Aus Xournal++ importiert</text>\n\
         <text font=\"Sans\" size=\"11\" x=\"72\" y=\"480\" color=\"#555555ff\">Druckempfindliche Linie, Kreis, Textmarker und Text sind in Kritzel editierbar.</text>\n\
         </layer>\n</page>\n<page width=\"595.28\" height=\"841.89\">\n\
         <background type=\"solid\" color=\"#fff8e0ff\" style=\"graph\"/>\n<layer>\n",
    );
    out.push_str(
        "<stroke tool=\"pen\" color=\"#2e7d32ff\" width=\"1.41\">100 600 200 500 300 600 400 500</stroke>\n\
         <text font=\"Sans\" size=\"14\" x=\"100\" y=\"440\" color=\"#2e7d32ff\">Seite 2: Karopapier mit Papierfarbe</text>\n\
         </layer>\n</page>\n</xournal>\n",
    );
    out
}

/// Writes `claude/beispiele/xournal/`: the Xournal++ file, its import and the import exported again.
#[test]
#[ignore = "writes the example files"]
fn example_files_xournal() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/xournal");
    std::fs::create_dir_all(&dir).unwrap();
    let xopp = units::gzip(example_xml().as_bytes());
    std::fs::write(dir.join("Beispiel Xournal.xopp"), &xopp).unwrap();
    let mut file = XOURNAL
        .import(
            ImportInput {
                name: "Beispiel Xournal.xopp",
                bytes: xopp,
                companions: &NoCompanions,
            },
            ImportContext {
                id: "beispielxournal".into(),
                title: "Beispiel Xournal-Import".into(),
                now: 1_765_324_800_000,
            },
        )
        .unwrap()
        .file;
    file.meta.title = "Beispiel Xournal-Import".into();
    std::fs::write(
        dir.join("Beispiel Xournal-Import.kritzel"),
        file.write().unwrap(),
    )
    .unwrap();
    let exported = XOURNAL.export(&file, &ExportOptions::default()).unwrap();
    std::fs::write(
        dir.join("Beispiel Kritzel-Export.xopp"),
        &exported.files[0].bytes,
    )
    .unwrap();
}

#[test]
fn example_file_imports_completely() {
    let imported = XOURNAL
        .import(
            ImportInput {
                name: "x.xopp",
                bytes: example_xml().into_bytes(),
                companions: &NoCompanions,
            },
            context(),
        )
        .unwrap();
    assert_eq!(imported.report.counts["Seiten"], 2);
    assert_eq!(imported.report.counts["Striche"], 4);
    assert_eq!(imported.report.counts["Textfelder"], 3);
    assert!(
        imported.report.notes.is_empty(),
        "{:?}",
        imported.report.notes
    );
}

/// Local check against real files (never committed): `KRITZEL_XOURNAL_DIR=<folder> cargo test -p kritzel-core
/// --features pdf,xournal real_xournal_files -- --nocapture` imports every `.xopp`/`.xoj` there, with background
/// PDFs and pictures read from disk like the desktop app does, and prints what arrived.
#[test]
fn real_xournal_files() {
    let Ok(dir) = std::env::var("KRITZEL_XOURNAL_DIR") else {
        return;
    };
    struct Disk(std::path::PathBuf);
    impl Companions for Disk {
        fn read(&self, reference: &str) -> Option<Vec<u8>> {
            let path = std::path::Path::new(reference);
            std::fs::read(if path.is_absolute() {
                path.to_path_buf()
            } else {
                self.0.join(path)
            })
            .ok()
        }
    }
    let dir = std::path::PathBuf::from(dir);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xopp" || e == "xoj"))
        .collect();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let imported = XOURNAL
            .import(
                ImportInput {
                    name: &name,
                    bytes: std::fs::read(&path).unwrap(),
                    companions: &Disk(dir.clone()),
                },
                context(),
            )
            .unwrap();
        let file = &imported.file;
        let pdf_pages = file
            .meta
            .pages
            .iter()
            .filter(|p| p.extra.contains_key("src"))
            .count();
        println!(
            "{name}: {} pages ({pdf_pages} on PDF), {:?}, notes {:?}",
            file.meta.pages.len(),
            imported.report.counts,
            imported.report.notes
        );
    }
}

/// Xournal++ marks highlighters with `fill` by default; a straight highlighter line has no area, so only a stroke
/// that encloses one is reported as a lost fill.
#[test]
fn only_strokes_with_an_area_report_a_lost_fill() {
    let notes = |strokes: &str| {
        let xml = format!(
            r##"<?xml version="1.0"?><xournal creator="xournalpp 1.3.8" fileversion="4"><page width="595" height="842">
<background type="solid" color="#ffffffff" style="plain"/><layer>{strokes}</layer></page></xournal>"##
        );
        XOURNAL
            .import(
                ImportInput {
                    name: "Notiz.xopp",
                    bytes: xml.into_bytes(),
                    companions: &NoCompanions,
                },
                context(),
            )
            .unwrap()
            .report
            .notes
    };
    let line = r##"<stroke tool="highlighter" color="#ffff007f" width="8" fill="255">10 10 200 10</stroke>"##;
    let dot = r##"<stroke tool="highlighter" color="#ffff007f" width="8" fill="255">10 10 10 10</stroke>"##;
    let triangle = r##"<stroke tool="pen" color="#000000ff" width="1" fill="128">0 0 50 0 25 40 0 0</stroke>"##;
    assert!(notes(&format!("{line}{dot}")).is_empty());
    assert!(notes(triangle).iter().any(|n| n.contains("Füllungen")));
}
