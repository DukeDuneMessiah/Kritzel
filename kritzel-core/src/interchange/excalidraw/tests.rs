use super::super::format::{
    Confidence, ExportOptions, Exporter, ImportContext, ImportInput, Importer, NoCompanions,
};
use super::super::units;
use super::*;
use crate::model::Element;
use serde_json::{json, Value};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000IHDR";

fn context() -> ImportContext {
    ImportContext {
        id: "doc".into(),
        title: "Test".into(),
        now: 1,
    }
}

fn base(id: &str, kind: &str, x: f64, y: f64, w: f64, h: f64) -> serde_json::Map<String, Value> {
    let Value::Object(map) = json!({
        "id": id, "type": kind, "x": x, "y": y, "width": w, "height": h, "angle": 0,
        "strokeColor": "#1e1e1e", "backgroundColor": "transparent", "fillStyle": "solid",
        "strokeWidth": 2, "strokeStyle": "solid", "roughness": 0, "opacity": 100,
        "groupIds": [], "frameId": null, "roundness": null, "isDeleted": false,
    }) else {
        unreachable!()
    };
    map
}

fn with(mut map: serde_json::Map<String, Value>, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        map.insert(k.clone(), v.clone());
    }
    Value::Object(map)
}

fn scene() -> Value {
    json!({
        "type": "excalidraw",
        "version": 2,
        "source": "https://excalidraw.com",
        "elements": [
            with(base("fd", "freedraw", 10.0, 10.0, 40.0, 20.0), json!({
                "points": [[0, 0], [20, 10], [40, 20]], "pressures": [0.2, 0.5, 1.0],
                "simulatePressure": false, "strokeColor": "#e03131"
            })),
            with(base("r", "rectangle", 100.0, 100.0, 80.0, 40.0), json!({
                "roundness": {"type": 3}, "backgroundColor": "#a5d8ff", "fillStyle": "hachure",
                "strokeStyle": "dashed"
            })),
            with(base("rt", "rectangle", 300.0, 100.0, 80.0, 40.0), json!({"angle": 0.5})),
            Value::Object(base("d", "diamond", 100.0, 200.0, 60.0, 60.0)),
            with(base("e", "ellipse", 200.0, 200.0, 100.0, 50.0), json!({"angle": 1.0})),
            with(base("poly", "line", 0.0, 300.0, 50.0, 50.0), json!({
                "points": [[0, 0], [50, 0], [25, 50], [0, 0]], "backgroundColor": "#ffc9c9"
            })),
            with(base("a", "arrow", 0.0, 400.0, 100.0, 0.0), json!({
                "points": [[0, 0], [100, 0]], "startArrowhead": null, "endArrowhead": "arrow"
            })),
            with(base("aa", "arrow", 0.0, 450.0, 100.0, 0.0), json!({
                "points": [[0, 0], [100, 0]], "startArrowhead": "arrow", "endArrowhead": "triangle"
            })),
            with(base("ac", "arrow", 0.0, 500.0, 100.0, 50.0), json!({
                "points": [[0, 0], [50, 50], [100, 0]], "roundness": {"type": 2},
                "startArrowhead": null, "endArrowhead": "arrow"
            })),
            with(base("t", "text", 50.0, 600.0, 120.0, 25.0), json!({
                "text": "Hallo\nWelt", "fontSize": 20, "fontFamily": 5, "textAlign": "center",
                "autoResize": false
            })),
            with(base("img", "image", 400.0, 400.0, 64.0, 32.0), json!({
                "fileId": "file1", "angle": 0.25, "status": "saved", "scale": [1, 1]
            })),
            with(base("fr", "frame", -50.0, -50.0, 600.0, 800.0), json!({"name": "Frame 1"})),
            with(base("gone", "rectangle", 0.0, 0.0, 10.0, 10.0), json!({"isDeleted": true})),
            Value::Object(base("web", "embeddable", 0.0, 0.0, 10.0, 10.0)),
        ],
        "appState": { "viewBackgroundColor": "#fff9db", "gridSize": 20 },
        "files": {
            "file1": {
                "mimeType": "image/png", "id": "file1",
                "dataURL": format!("data:image/png;base64,{}", units::base64_encode(PNG)),
                "created": 1
            }
        }
    })
}

fn import(bytes: Vec<u8>, name: &str) -> super::super::format::Imported {
    EXCALIDRAW
        .import(
            ImportInput {
                name,
                bytes,
                companions: &NoCompanions,
            },
            context(),
        )
        .unwrap()
}

fn elements(file: &crate::KritzelFile) -> &[Element] {
    &file.pages[&file.meta.pages[0].id].elements
}

fn shape(e: &Element) -> &crate::model::Shape {
    match e {
        Element::Shape(s) => s,
        other => panic!("not a shape: {other:?}"),
    }
}

#[test]
fn reads_every_element_kind() {
    let imported = import(serde_json::to_vec(&scene()).unwrap(), "Skizze.excalidraw");
    let file = &imported.file;
    let page = &file.meta.pages[0];
    assert_eq!(page.endless, Some(true));
    let endless = file.endless_data().unwrap().config(&page.id);
    assert_eq!(endless.bg, "GRID");
    assert_eq!(endless.paper, Some(0xfff9db));
    assert_eq!(endless.frames.len(), 1);
    let list = elements(file);
    assert_eq!(list.len(), 11, "deleted and embedded elements skipped");

    let Element::Stroke(fd) = &list[0] else {
        panic!()
    };
    assert_eq!(fd.pen, "FOUNTAIN");
    let widths = super::super::flatten::stroke_widths(&fd.pen, fd.w, &fd.p);
    for (got, p) in widths.iter().zip([0.2, 0.5, 1.0]) {
        let want = 2.0 * FREEDRAW_SIZE * (0.4 + 1.2 * p);
        assert!((got - want).abs() < 0.05, "{got} {want}");
    }
    assert_eq!(units::rgba(fd.c), [0xe0, 0x31, 0x31, 255]);

    let r = shape(&list[1]);
    assert_eq!(
        (r.k.as_str(), &r.p[..]),
        ("RECT", &[100.0, 100.0, 180.0, 140.0][..])
    );
    assert_eq!(r.extra["roundCorners"], true);
    assert_eq!(r.d, Some(1));
    assert_eq!(r.f.map(units::rgba), Some([0xa5, 0xd8, 0xff, 255]));
    let turned = shape(&list[2]);
    assert_eq!((turned.k.as_str(), turned.p.len()), ("POLY", 8));
    assert_eq!(turned.extra["roundCorners"], false);
    assert_eq!(shape(&list[3]).k, "DIAMOND");
    let e = shape(&list[4]);
    assert_eq!(e.k, "ELLIPSE");
    assert!((e.p[0] - 250.0).abs() < 1e-9 && (e.p[1] - 225.0).abs() < 1e-9);
    let poly = shape(&list[5]);
    assert_eq!((poly.k.as_str(), poly.p.len()), ("POLY", 6));
    assert!(poly.f.is_some());
    assert_eq!(shape(&list[6]).k, "ARROW");
    assert_eq!(shape(&list[7]).k, "DOUBLE_ARROW");
    let curved = shape(&list[8]);
    assert_eq!(curved.k, "CURVE_ARROW");
    assert!(curved.p.len() > 6, "rounded arrow sampled");

    let Element::Text(t) = &list[9] else { panic!() };
    assert_eq!(t.text, "Hallo\nWelt");
    let format = crate::text::TextFormat::read(t);
    assert_eq!(format.font, Some(crate::text::FontKey::Hand));
    assert_eq!(format.align, Some(crate::text::Align::Center));
    assert_eq!(format.width, Some(120.0));
    let Element::Image(i) = &list[10] else {
        panic!()
    };
    assert!((i.rotation() - 0.25).abs() < 1e-6);
    assert_eq!(file.entry(&format!("images/{}", i.file)), Some(PNG));

    let notes = imported.report.notes.join(" ");
    assert!(notes.contains("Schraffuren"), "{notes}");
    assert!(notes.contains("Eingebettete"), "{notes}");
}

#[test]
fn reads_obsidian_notes() {
    let json = serde_json::to_string(&scene()).unwrap();
    let packed = lz::compress_to_base64(&json);
    // The plugin wraps the packed text in lines.
    let wrapped: String = packed
        .as_bytes()
        .chunks(64)
        .map(|c| String::from_utf8_lossy(c).into_owned() + "\n")
        .collect();
    let note = format!(
        "---\nexcalidraw-plugin: parsed\n---\n# Text Elements\nHallo ^abc\n\n%%\n## Drawing\n```compressed-json\n{wrapped}```\n%%"
    );
    assert_eq!(
        EXCALIDRAW.sniff("Skizze.excalidraw.md", note.as_bytes()),
        Confidence::Content
    );
    let file = import(note.into_bytes(), "Skizze.excalidraw.md").file;
    assert_eq!(elements(&file).len(), 11);

    let plain = format!("---\nexcalidraw-plugin: raw\n---\n## Drawing\n```json\n{json}\n```\n");
    let file = import(plain.into_bytes(), "Skizze.excalidraw.md").file;
    assert_eq!(elements(&file).len(), 11);
}

#[test]
fn detection_and_bad_files() {
    let bytes = serde_json::to_vec(&scene()).unwrap();
    assert_eq!(EXCALIDRAW.sniff("x.json", &bytes), Confidence::Content);
    assert_eq!(
        EXCALIDRAW.sniff("x.excalidraw", b"[]"),
        Confidence::Extension
    );
    assert_eq!(EXCALIDRAW.sniff("x.pdf", b"%PDF-1.4"), Confidence::No);
    assert_eq!(
        super::super::detect("Skizze.excalidraw", &bytes).map(|i| i.info().id),
        Some("excalidraw")
    );
    assert_eq!(
        Importer::info(&EXCALIDRAW).stem("Skizze 1.2.excalidraw.md"),
        "Skizze 1.2"
    );
    for bad in [
        &b"{\"type\":\"excalidraw\"}"[..],
        b"not json",
        b"---\nno drawing\n",
    ] {
        let result = EXCALIDRAW.import(
            ImportInput {
                name: "x.excalidraw",
                bytes: bad.to_vec(),
                companions: &NoCompanions,
            },
            context(),
        );
        assert!(result.is_err());
    }
}

fn export_scene(file: &crate::KritzelFile) -> (Value, super::super::format::Exported) {
    let exported = EXCALIDRAW.export(file, &ExportOptions::default()).unwrap();
    assert_eq!(exported.files.len(), 1);
    let value = serde_json::from_slice(&exported.files[0].bytes).unwrap();
    (value, exported)
}

#[test]
fn canvas_round_trips() {
    let original = import(serde_json::to_vec(&scene()).unwrap(), "a.excalidraw").file;
    let (value, _) = export_scene(&original);
    assert_eq!(value["type"], "excalidraw");
    assert_eq!(value["appState"]["viewBackgroundColor"], "#fff9db");
    let kinds: Vec<&str> = value["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "freedraw",
            "rectangle",
            "line",
            "diamond",
            "ellipse",
            "line",
            "arrow",
            "arrow",
            "arrow",
            "text",
            "image",
            "frame"
        ]
    );
    assert_eq!(value["files"].as_object().unwrap().len(), 1);

    let again = import(serde_json::to_vec(&value).unwrap(), "b.excalidraw").file;
    let (a, b) = (elements(&original), elements(&again));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        match (x, y) {
            (Element::Stroke(x), Element::Stroke(y)) => {
                let wx = super::super::flatten::stroke_widths(&x.pen, x.w, &x.p);
                let wy = super::super::flatten::stroke_widths(&y.pen, y.w, &y.p);
                for (p, q) in wx.iter().zip(&wy) {
                    assert!((p - q).abs() < 0.1, "{p} {q}");
                }
            }
            (Element::Shape(x), Element::Shape(y)) => {
                assert_eq!(x.k, y.k);
                assert_eq!(x.p.len(), y.p.len(), "{}", x.k);
                for (p, q) in x.p.iter().zip(&y.p) {
                    assert!((p - q).abs() < 0.05, "{} {p} {q}", x.k);
                }
                assert_eq!(x.f, y.f);
                assert_eq!(x.d, y.d);
            }
            (Element::Text(x), Element::Text(y)) => {
                assert_eq!((x.text.as_str(), x.x, x.y), (y.text.as_str(), y.x, y.y));
                assert_eq!(x.extra.get("f"), y.extra.get("f"));
                assert_eq!(x.extra.get("al"), y.extra.get("al"));
            }
            (Element::Image(x), Element::Image(y)) => {
                assert!((x.rotation() - y.rotation()).abs() < 1e-6);
            }
            _ => panic!("{x:?} became {y:?}"),
        }
    }
    let frames = |f: &crate::KritzelFile| {
        f.endless_data()
            .unwrap()
            .config(&f.meta.pages[0].id)
            .frames
            .len()
    };
    assert_eq!(frames(&original), frames(&again));
}

#[test]
fn paper_pages_become_frames_with_a_sheet() {
    let mut file = crate::KritzelFile::new(
        serde_json::from_str(
            r##"{"id":"d","title":"P","pages":[
                {"id":"a","w":595,"h":842,"tpl":"LINED","paper":"#fbf6e9"},
                {"id":"b","w":595,"h":842,"tpl":"BLANK"}]}"##,
        )
        .unwrap(),
    );
    let stroke: Element = serde_json::from_str(
        r#"{"t":"s","id":"s","pen":"BALLPOINT","c":-16777216,"w":2,"p":[10,10,0.5,50,50,0.5]}"#,
    )
    .unwrap();
    file.pages.get_mut("b").unwrap().elements.push(stroke);
    let (value, exported) = export_scene(&file);
    let list = value["elements"].as_array().unwrap();
    let frames: Vec<&Value> = list.iter().filter(|e| e["type"] == "frame").collect();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[1]["name"], "Seite 2");
    let sheets: Vec<&Value> = list
        .iter()
        .filter(|e| e["customData"][PAPER_MARK] == true)
        .collect();
    assert_eq!(sheets[0]["backgroundColor"], "#fbf6e9");
    // Page 2 starts below page 1; its stroke moved with it and belongs to its frame.
    let stroke = list.iter().find(|e| e["type"] == "freedraw").unwrap();
    assert_eq!(stroke["y"], 842.0 + 80.0 + 10.0);
    assert_eq!(stroke["frameId"], frames[1]["id"]);
    assert!(exported
        .report
        .notes
        .iter()
        .any(|n| n.starts_with("Papiervorlagen")));

    let again = import(serde_json::to_vec(&value).unwrap(), "p.excalidraw").file;
    assert_eq!(elements(&again).len(), 1, "sheets do not come back");
    assert_eq!(
        again
            .endless_data()
            .unwrap()
            .config(&again.meta.pages[0].id)
            .frames
            .len(),
        2
    );
}

/// Synthetic scene for `claude/beispiele/excalidraw/`: a small sketch with every kind Kritzel reads.
fn example_scene() -> Value {
    let wave: Vec<Value> = (0..=40)
        .map(|i| {
            let t = i as f64 / 40.0;
            json!([t * 260.0, (t * std::f64::consts::TAU * 1.5).sin() * 18.0])
        })
        .collect();
    let pressures: Vec<f64> = (0..=40)
        .map(|i| 0.15 + 0.8 * (i as f64 / 40.0 * std::f64::consts::PI).sin())
        .collect();
    json!({
        "type": "excalidraw",
        "version": 2,
        "source": "https://excalidraw.com",
        "elements": [
            with(base("title", "text", 40.0, 30.0, 300.0, 35.0), json!({
                "text": "Aus Excalidraw importiert", "fontSize": 28, "fontFamily": 5,
                "textAlign": "left", "autoResize": true
            })),
            with(base("box1", "rectangle", 40.0, 100.0, 180.0, 80.0), json!({
                "roundness": {"type": 3}, "backgroundColor": "#a5d8ff", "strokeColor": "#1971c2"
            })),
            with(base("box1text", "text", 50.0, 128.0, 160.0, 25.0), json!({
                "text": "Idee", "fontSize": 20, "fontFamily": 5, "textAlign": "center",
                "containerId": "box1", "autoResize": true
            })),
            with(base("box2", "diamond", 340.0, 90.0, 140.0, 100.0), json!({
                "backgroundColor": "#b2f2bb", "strokeColor": "#2f9e44"
            })),
            with(base("arrow", "arrow", 225.0, 140.0, 110.0, 0.0), json!({
                "points": [[0, 0], [110, 0]], "startArrowhead": null, "endArrowhead": "arrow"
            })),
            with(base("curve", "arrow", 130.0, 190.0, 280.0, 90.0), json!({
                "points": [[0, 0], [120, 90], [280, 10]], "roundness": {"type": 2},
                "startArrowhead": null, "endArrowhead": "arrow", "strokeStyle": "dashed",
                "strokeColor": "#9c36b5"
            })),
            with(base("circle", "ellipse", 60.0, 320.0, 120.0, 70.0), json!({
                "angle": 0.3, "strokeColor": "#e8590c"
            })),
            with(base("wave", "freedraw", 220.0, 360.0, 260.0, 36.0), json!({
                "points": wave, "pressures": pressures, "simulatePressure": false,
                "strokeColor": "#e03131"
            })),
            with(base("note", "text", 40.0, 450.0, 440.0, 50.0), json!({
                "text": "Formen, Pfeile, Freihand und Text sind in Kritzel editierbar.\nDer Rahmen ist ein Druckrahmen.",
                "fontSize": 14, "fontFamily": 2, "textAlign": "left", "strokeColor": "#495057"
            })),
            with(base("frame", "frame", 20.0, 10.0, 480.0, 510.0), json!({"name": "Skizze"})),
        ],
        "appState": { "viewBackgroundColor": "#ffffff", "gridSize": null },
        "files": {}
    })
}

#[test]
fn example_scene_imports_completely() {
    let imported = import(
        serde_json::to_vec(&example_scene()).unwrap(),
        "x.excalidraw",
    );
    assert_eq!(elements(&imported.file).len(), 9);
    assert_eq!(imported.report.counts["Rahmen"], 1);
    assert!(
        imported.report.notes.is_empty(),
        "{:?}",
        imported.report.notes
    );
}

/// Writes `claude/beispiele/excalidraw/`: the scene, its import and the import exported again.
#[test]
#[ignore = "writes the example files"]
fn example_files_excalidraw() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/excalidraw");
    std::fs::create_dir_all(&dir).unwrap();
    let scene = serde_json::to_vec_pretty(&example_scene()).unwrap();
    std::fs::write(dir.join("Beispiel Excalidraw.excalidraw"), &scene).unwrap();
    let mut file = EXCALIDRAW
        .import(
            ImportInput {
                name: "Beispiel Excalidraw.excalidraw",
                bytes: scene,
                companions: &NoCompanions,
            },
            ImportContext {
                id: "beispielexcalidraw".into(),
                title: "Beispiel Excalidraw-Import".into(),
                now: 1_765_324_800_000,
            },
        )
        .unwrap()
        .file;
    file.meta.title = "Beispiel Excalidraw-Import".into();
    std::fs::write(
        dir.join("Beispiel Excalidraw-Import.kritzel"),
        file.write().unwrap(),
    )
    .unwrap();
    let exported = EXCALIDRAW.export(&file, &ExportOptions::default()).unwrap();
    std::fs::write(
        dir.join("Beispiel Kritzel-Export.excalidraw"),
        &exported.files[0].bytes,
    )
    .unwrap();
}
