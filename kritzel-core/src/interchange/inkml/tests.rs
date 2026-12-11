use super::super::format::{
    Confidence, ExportOptions, Exporter, ImportContext, ImportInput, Importer, NoCompanions,
};
use super::super::units;
use super::*;
use crate::model::Element;

fn context() -> ImportContext {
    ImportContext {
        id: "doc".into(),
        title: "Test".into(),
        now: 1,
    }
}

fn import(text: &str) -> super::super::format::Imported {
    INKML
        .import(
            ImportInput {
                name: "a.inkml",
                bytes: text.as_bytes().to_vec(),
                companions: &NoCompanions,
            },
            context(),
        )
        .unwrap()
}

fn strokes(file: &KritzelFile, page: usize) -> Vec<&crate::model::Stroke> {
    file.pages[&file.meta.pages[page].id]
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::Stroke(s) => Some(s),
            _ => None,
        })
        .collect()
}

#[test]
fn decodes_explicit_and_difference_values() {
    // Explicit, then first differences, then second differences; a prefix holds for its channel.
    let points = read::decode_for_test("10 0 , '1 '2, \"0 \"1, \"0 0, !20 !5", 2);
    let xy: Vec<(f64, f64)> = points.iter().map(|p| (p[0], p[1])).collect();
    assert_eq!(
        xy,
        [
            (10.0, 0.0),
            (11.0, 2.0),
            (12.0, 5.0),
            (13.0, 8.0),
            (20.0, 5.0)
        ]
    );
    // Values without spaces when a sign separates them.
    let glued = read::decode_for_test("1-2,3.5+4e1", 2);
    assert_eq!(glued, [vec![1.0, -2.0], vec![3.5, 40.0]]);
}

#[test]
fn reads_a_plain_file_onto_a_canvas() {
    let imported = import(
        r#"<ink xmlns="http://www.w3.org/2003/InkML">
             <trace>10 0, 9 14, 8 28, 7 42, 6 56</trace>
             <trace>130 155, 144 159, 158 163</trace>
           </ink>"#,
    );
    let file = &imported.file;
    assert_eq!(file.meta.pages.len(), 1);
    assert_eq!(file.meta.pages[0].endless, Some(true));
    let list = strokes(file, 0);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].p[..3], [10.0, 0.0, 0.5]);
}

#[test]
fn reads_units_force_and_brushes() {
    let imported = import(
        r##"<ink xmlns="http://www.w3.org/2003/InkML">
          <definitions>
            <context xml:id="c1">
              <inkSource xml:id="s1"><traceFormat>
                <channel name="X" type="decimal" units="cm"/>
                <channel name="Y" type="decimal" units="cm"/>
                <channel name="F" type="integer" max="1024"/>
              </traceFormat></inkSource>
            </context>
            <brush xml:id="red">
              <brushProperty name="width" value="1" units="mm"/>
              <brushProperty name="color" value="#FF0000"/>
            </brush>
            <brush xml:id="marker">
              <brushProperty name="width" value="5" units="mm"/>
              <brushProperty name="color" value="#FFFF00"/>
              <brushProperty name="rasterOp" value="maskPen"/>
              <brushProperty name="transparency" value="128"/>
            </brush>
          </definitions>
          <traceGroup contextRef="#c1">
            <trace brushRef="#red">1 1 512, 2 1 1024</trace>
            <trace brushRef="#marker">1 2 1024, 3 2 1024</trace>
          </traceGroup>
        </ink>"##,
    );
    let file = &imported.file;
    let list = strokes(file, 0);
    assert_eq!(list.len(), 2);
    let red = list[0];
    assert!((red.p[0] - 10.0 * units::PT_PER_MM).abs() < 1e-9, "cm");
    assert_eq!(units::rgba(red.c), [255, 0, 0, 255]);
    let widths = super::super::flatten::stroke_widths(&red.pen, red.w, &red.p);
    assert!(
        (widths[0] - 0.5 * units::PT_PER_MM).abs() < 0.02,
        "{widths:?}"
    );
    assert!((widths[1] - units::PT_PER_MM).abs() < 0.02, "{widths:?}");
    assert_eq!(list[1].pen, "HIGHLIGHTER");
}

fn notebook() -> KritzelFile {
    let mut file = KritzelFile::new(
        serde_json::from_str(
            r#"{"id":"d","title":"Ink","pages":[
                {"id":"a","w":595,"h":842,"tpl":"LINED"},
                {"id":"b","w":420,"h":595,"tpl":"BLANK"}]}"#,
        )
        .unwrap(),
    );
    let a: Vec<Element> = serde_json::from_str(
        r#"[
          {"t":"s","id":"s1","pen":"FOUNTAIN","c":-16776961,"w":2,"p":[10,10,0.1,30,20,0.5,50,40,0.9]},
          {"t":"s","id":"s2","pen":"HIGHLIGHTER","c":-256,"w":12,"p":[10,100,0.5,200,100,0.5]},
          {"t":"x","id":"t","text":"Text","x":50,"y":300,"size":14,"c":-16777216},
          {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,200,200,260]}
        ]"#,
    )
    .unwrap();
    let b: Vec<Element> = serde_json::from_str(
        r#"[{"t":"s","id":"s3","pen":"BALLPOINT","c":-65536,"w":1.5,"p":[5,5,0.5,60,60,0.5]}]"#,
    )
    .unwrap();
    file.pages.get_mut("a").unwrap().elements = a;
    file.pages.get_mut("b").unwrap().elements = b;
    file
}

#[test]
fn export_round_trips_pages_strokes_and_pressure() {
    let file = notebook();
    let exported = INKML.export(&file, &ExportOptions::default()).unwrap();
    let text = String::from_utf8(exported.files[0].bytes.clone()).unwrap();
    assert_eq!(INKML.sniff("x.xml", text.as_bytes()), Confidence::Content);
    assert!(text.contains("rasterOp"));
    let notes = exported.report.notes.join(" | ");
    assert!(notes.contains("Textfelder: nicht möglich"), "{notes}");
    assert!(notes.contains("Formen: als Striche"), "{notes}");

    let again = import(&text).file;
    assert_eq!(again.meta.pages.len(), 2);
    assert_eq!(
        (again.meta.pages[1].w, again.meta.pages[1].h),
        (420.0, 595.0)
    );
    let (before, after) = (strokes(&file, 0), strokes(&again, 0));
    // Two strokes plus the rectangle's outline.
    assert_eq!(after.len(), 3);
    for (x, y) in before.iter().zip(&after) {
        assert_eq!(x.pen, y.pen);
        assert_eq!(x.c, y.c);
        let wx = super::super::flatten::stroke_widths(&x.pen, x.w, &x.p);
        let wy = super::super::flatten::stroke_widths(&y.pen, y.w, &y.p);
        for (p, q) in wx.iter().zip(&wy) {
            assert!((p - q).abs() < 0.02, "{p} {q}");
        }
        for (p, q) in x.p.chunks(3).zip(y.p.chunks(3)) {
            assert!((p[0] - q[0]).abs() < 0.01 && (p[1] - q[1]).abs() < 0.01);
        }
    }
    assert_eq!(strokes(&again, 1).len(), 1);
}

/// Writes `claude/beispiele/svg-inkml/` (InkML part).
#[test]
#[ignore = "writes the example files"]
fn example_files_inkml() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/svg-inkml");
    std::fs::create_dir_all(&dir).unwrap();
    let exported = INKML
        .export(&notebook(), &ExportOptions::default())
        .unwrap();
    std::fs::write(
        dir.join("Beispiel InkML-Export.inkml"),
        &exported.files[0].bytes,
    )
    .unwrap();
}
