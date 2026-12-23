use super::super::format::{Content, ExportOptions, ExportedFile, Exporter, Handling};
use super::*;
use crate::model::Element;

fn notebook() -> KritzelFile {
    let mut file = KritzelFile::new(
        serde_json::from_str(
            r##"{"id":"d","title":"Mathe & Co","pages":[
                {"id":"a","w":595,"h":842,"tpl":"LINED","paper":"#fbf6e9"},
                {"id":"b","w":400,"h":300,"tpl":"DOTTED"}]}"##,
        )
        .unwrap(),
    );
    let elements: Vec<Element> = serde_json::from_str(
        r#"[
          {"t":"s","id":"s1","pen":"FOUNTAIN","c":-16776961,"w":2,"p":[10,10,0.1,30,20,0.5,50,40,0.9,70,45,0.6]},
          {"t":"s","id":"s2","pen":"HIGHLIGHTER","c":-256,"w":12,"p":[10,100,0.5,200,100,0.5]},
          {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,200,200,260],"f":-5592406,"d":1},
          {"t":"x","id":"t","text":"Hallo <Welt> & fett","x":50,"y":300,"size":14,"c":-16777216,
           "rt":[{"s":"Hallo <Welt> & "},{"s":"fett","b":1}]},
          {"t":"c","id":"c","x":300,"y":300,"n":1,"text":"Frage"}
        ]"#,
    )
    .unwrap();
    file.pages.get_mut("a").unwrap().elements = elements;
    file
}

#[test]
fn one_file_per_page_with_paper_strokes_shapes_and_text() {
    let file = notebook();
    let exported = SVG.export(&file, &ExportOptions::default()).unwrap();
    assert_eq!(exported.files.len(), 2);
    assert_eq!(exported.files[0].name_for("Heft.svg"), "Heft.svg");
    assert_eq!(exported.files[1].name_for("Heft.svg"), "Heft-2.svg");
    let first = String::from_utf8(exported.files[0].bytes.clone()).unwrap();
    // Valid XML with the page size in points.
    let doc = roxmltree::Document::parse(&first).unwrap();
    assert_eq!(doc.root_element().attribute("width"), Some("595pt"));
    assert!(first.contains("<title>Mathe &amp; Co – 1</title>"));
    assert!(first.contains("fill=\"#fbf6e9\""), "paper color");
    assert!(first.matches("<line ").count() > 20, "lined template");
    // Pressure gives several widths, the highlighter is translucent, the shape filled and dashed.
    let pressure = doc
        .descendants()
        .filter(|n| n.has_tag_name("path") && n.attribute("stroke-width").is_some())
        .filter_map(|n| n.attribute("stroke-width"))
        .collect::<std::collections::BTreeSet<_>>();
    assert!(pressure.len() > 3, "{pressure:?}");
    assert!(first.contains("stroke-opacity=\"0.35\""));
    assert!(first.contains("fill=\"#aaaaaa\""));
    assert!(first.contains("stroke-dasharray"));
    // Rich text: escaped, the bold fragment as its own text.
    assert!(first.contains("Hallo &lt;Welt&gt; &amp;"));
    assert!(first.contains("font-weight=\"bold\""));
    // The comment as a numbered text box.
    assert!(first.contains("[1] Frage"));
    let second = String::from_utf8(exported.files[1].bytes.clone()).unwrap();
    assert!(second.contains("<circle"), "dotted template");
}

/// Exported comments carry the numbers the app shows: through the notebook, from top to bottom (user request
/// 2026-12-15), not the stored ones.
#[test]
fn comments_keep_their_numbers_through_the_notebook() {
    let mut file = notebook();
    let second: Vec<Element> = serde_json::from_str(
        r#"[{"t":"c","id":"low","x":50,"y":250,"n":1,"text":"Unten"},
            {"t":"c","id":"high","x":50,"y":20,"n":7,"text":"Oben"}]"#,
    )
    .unwrap();
    file.pages.get_mut("b").unwrap().elements = second;
    let options = ExportOptions {
        pages: vec![1],
        ..Default::default()
    };
    let exported = SVG.export(&file, &options).unwrap();
    let svg = String::from_utf8(exported.files[0].bytes.clone()).unwrap();
    assert!(
        svg.contains("[2] Oben") && svg.contains("[3] Unten"),
        "{svg}"
    );
}

#[test]
fn comments_can_be_left_out() {
    let file = notebook();
    let mut options = ExportOptions {
        pages: vec![0],
        ..Default::default()
    };
    options.handling.insert(Content::Comments, Handling::Drop);
    let exported = SVG.export(&file, &options).unwrap();
    assert_eq!(exported.files.len(), 1);
    assert_eq!(exported.files[0].suffix, "");
    let svg = String::from_utf8(exported.files[0].bytes.clone()).unwrap();
    assert!(!svg.contains("[1]"));
    assert!(exported
        .report
        .notes
        .iter()
        .any(|n| n == "Kommentare: weggelassen"));
}

#[test]
fn file_names_for_companions_and_pages() {
    let part = |suffix: &str| ExportedFile {
        suffix: suffix.into(),
        bytes: vec![],
    };
    assert_eq!(part("").name_for("a.svg"), "a.svg");
    assert_eq!(part(".bg.pdf").name_for("a.xopp"), "a.xopp.bg.pdf");
    assert_eq!(part("-3").name_for("Serie 1.2.svg"), "Serie 1.2-3.svg");
    assert_eq!(part("-3").name_for("ohne"), "ohne-3");
}

/// Writes `claude/beispiele/svg-inkml/` (SVG part): the two pages as SVG.
#[test]
#[ignore = "writes the example files"]
fn example_files_svg() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/svg-inkml");
    std::fs::create_dir_all(&dir).unwrap();
    let exported = SVG.export(&notebook(), &ExportOptions::default()).unwrap();
    for part in &exported.files {
        std::fs::write(
            dir.join(part.name_for("Beispiel SVG-Export.svg")),
            &part.bytes,
        )
        .unwrap();
    }
}

#[test]
fn a_bucket_fill_keeps_its_hole() {
    let mut file = notebook();
    let page = file.pages.get_mut("a").unwrap();
    page.elements = serde_json::from_str(
        r#"[{"t":"f","id":"b","k":"POLY","pen":"BALLPOINT","c":0,"w":1,"f":-16711936,
             "p":[0,0,100,0,100,100,0,100],"region":true,"holes":[[40,40,60,40,60,60,40,60]]}]"#,
    )
    .unwrap();
    let exported = SVG.export(&file, &ExportOptions::default()).unwrap();
    let svg = String::from_utf8(exported.files[0].bytes.clone()).unwrap();
    assert!(svg.contains("fill-rule=\"evenodd\""), "{svg}");
    let d = svg.split("fill-rule=\"evenodd\"").next().unwrap();
    assert_eq!(
        d.rsplit("<path d=\"").next().unwrap().matches('Z').count(),
        2
    );
}

#[test]
fn the_unit_circle_of_a_chart_stays_dashed() {
    let mut file = notebook();
    let page = file.pages.get_mut("a").unwrap();
    let svg = |file: &KritzelFile| {
        let exported = SVG.export(file, &ExportOptions::default()).unwrap();
        String::from_utf8(exported.files[0].bytes.clone()).unwrap()
    };
    let stroke = r#"[{"t":"s","id":"c","pen":"BALLPOINT","c":-16777216,"w":1,
        "p":[0,0,0.5,30,10,0.9,60,0,0.5],"d":1}]"#;
    page.elements = serde_json::from_str(stroke).unwrap();
    let dashed = svg(&file).matches("stroke-dasharray").count();
    let page = file.pages.get_mut("a").unwrap();
    page.elements = serde_json::from_str(&stroke.replace(",\"d\":1", "")).unwrap();
    let solid = svg(&file).matches("stroke-dasharray").count();
    assert_eq!(dashed, solid + 1);
}
