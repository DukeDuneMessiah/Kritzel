use kritzel_core::{
    block_categories::{cat_key, cat_name, Categories},
    blocks::{hash_of, id_of_conflict, id_of_main, Block, Version},
};
use serde_json::json;
#[test]
fn browser_block_adapter_preserves_tolerant_reads_rounding_and_timestamps() {
    use kritzel_core::block_commands::block_operation;
    let raw = r#"{"name":"Alt","w":"bad","h":12,"elements":null,"future":17}"#;
    let parsed: serde_json::Value = serde_json::from_str(
        &block_operation(&json!({"op":"parse","text":raw}).to_string()).unwrap(),
    )
    .unwrap();
    assert_eq!(parsed["w"].as_f64(), Some(0.0));
    assert_eq!(parsed["h"].as_f64(), Some(12.0));
    assert_eq!(parsed["elements"], json!([]));
    assert_eq!(parsed["future"], 17);
    assert_eq!(
        block_operation(&json!({"op":"stamp","text":raw}).to_string()).unwrap(),
        "0"
    );
    let capture: serde_json::Value = serde_json::from_str(&block_operation(&json!({"op":"capture","name":"Web","now":4,"round_dimensions":true,"page":{"elements":[{"t":"s","id":"s","pen":"BALLPOINT","c":-1,"w":2,"p":[0,0,0.5,10.1234,5.6789,0.5]}]}}).to_string()).unwrap()).unwrap();
    let captured: serde_json::Value = serde_json::from_str(capture.as_str().unwrap()).unwrap();
    assert_eq!(captured["w"], 12.12);
    assert_eq!(captured["h"], 7.68);
}
#[test]
fn android_block_golden_files_load_without_changing_the_winning_text() {
    let files = [
        (
            "b1",
            include_str!("golden/bloecke-kotlin/00000000000000b1.json"),
        ),
        (
            "b2",
            include_str!("golden/bloecke-kotlin/00000000000000b2.json"),
        ),
        (
            "b3",
            include_str!("golden/bloecke-kotlin/00000000000000b3.json"),
        ),
        (
            "b4",
            include_str!("golden/bloecke-kotlin/00000000000000b4.json"),
        ),
    ];
    for (id, text) in files {
        let version = Version::read(id, text).unwrap();
        assert_eq!(version.text, text);
        if version.gone {
            assert!(Block::read(text).is_err());
        } else {
            let block = Block::read(text).unwrap();
            assert!(!block.elements.is_empty());
            assert!(block.w > 0. && block.h > 0.);
        }
    }
}
#[test]
fn rename_category_and_tombstone_preserve_unknown_fields_and_advance_time() {
    let raw = r#" {"name":"Original","created":30,"modified":20,"w":100,"h":40,"future":{"keep":true},"elements":[]} "#;
    let version = Version::read("id", raw).unwrap();
    assert_eq!(version.stamp(), 30);
    let renamed = version.renamed(" New ", 10).unwrap();
    let v = Version::read("id", &renamed).unwrap();
    assert_eq!(v.name, "New");
    assert_eq!(v.stamp(), 31);
    let categorized = v.categorized("  Mathe / Uni ", 5).unwrap();
    let v = Version::read("id", &categorized).unwrap();
    assert_eq!(v.cat, "Mathe - Uni");
    assert_eq!(v.stamp(), 32);
    let tomb = v.tombstone(1).unwrap();
    let value: serde_json::Value = serde_json::from_str(&tomb).unwrap();
    assert_eq!(value["future"], json!({"keep":true}));
    assert_eq!(value["gone"], true);
    assert_eq!(value["elements"], json!([]));
    let dead = Version::read("id", &tomb).unwrap();
    assert_eq!(dead.stamp(), 33);
    assert!(dead.renamed("x", 100).is_err());
    assert_eq!(Version::better(&version, &dead).text, tomb);
    let live = Version::read("id", r#"{"name":"live","created":33}"#).unwrap();
    assert!(!Version::better(&dead, &live).gone);
}
#[test]
fn file_names_and_android_string_hash_match_the_sync_contract() {
    assert_eq!(id_of_main("abc_12.json"), Some("abc_12".into()));
    assert!(id_of_main("../bad.json").is_none());
    assert_eq!(id_of_conflict("abc_12-PC.json"), Some("abc_12".into()));
    assert_eq!(id_of_conflict("abc (1).json"), Some("abc".into()));
    assert!(id_of_conflict("abc.json").is_none());
    assert_eq!(hash_of(None), "-");
    assert_eq!(hash_of(Some("abc")), "3:96354");
    assert_eq!(hash_of(Some("😀")), "2:1772899");
}
#[test]
fn capturing_a_block_excludes_images_normalizes_ink_and_keeps_unknowns() {
    let elements=serde_json::from_value(json!([{"t":"s","id":"ink","pen":"BALLPOINT","w":2,"c":-1,"p":[20,30,0.3,80,50,0.7],"future":17},{"t":"i","id":"image","file":"a.png","x":0,"y":0,"w":500,"h":500}])).unwrap();
    let block = Block::capture("  Symbol  ", elements, 42).unwrap();
    assert_eq!(block.name, "Symbol");
    assert_eq!(block.elements.len(), 1);
    let kritzel_core::Element::Stroke(stroke) = &block.elements[0] else {
        panic!("Strich fehlt")
    };
    assert_eq!(stroke.extra["future"], 17);
    assert_eq!(&stroke.p[..3], &[1., 1., 0.3]);
    assert_eq!((block.w, block.h), (62., 22.));
    assert!(Block::capture("x", vec![], 42).is_err());
}
#[test]
fn category_operations_preserve_empty_groups_unknowns_and_block_counts() {
    assert_eq!(cat_name("\u{feff}  Mathe\u{a0}/  Uni  "), "Mathe - Uni");
    assert_eq!(cat_key("  MATHE "), "mathe");
    let mut cats=Categories::read(r#"{"v":1,"futureRoot":true,"cats":{"leer":{"name":"Leer","pos":1,"t":5,"futureEntry":17}}}"#).unwrap();
    cats.add("Elektrik", 10).unwrap();
    cats.rename("leer", "Mechanik", 11).unwrap();
    let list = cats.list(&[
        "Elektrik".into(),
        "Elektrik".into(),
        "Nur im Baustein".into(),
    ]);
    assert_eq!(
        list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        vec!["Mechanik", "Elektrik", "Nur im Baustein"]
    );
    assert_eq!(list[0].n, 0);
    assert_eq!(list[1].n, 2);
    cats.remove("elektrik", 12).unwrap();
    let json: serde_json::Value = serde_json::from_str(&cats.write(12, false).unwrap()).unwrap();
    assert_eq!(json["futureRoot"], true);
    assert_eq!(json["cats"]["leer"]["futureEntry"], 17);
    assert_eq!(json["cats"]["elektrik"]["gone"], true);
}
#[test]
fn category_merge_is_symmetric_and_damaged_or_future_files_are_never_overwritten() {
    let a = Categories::read(r#"{"v":1,"cats":{"x":{"name":"X","pos":1,"t":10,"gone":true}}}"#)
        .unwrap();
    let b = Categories::read(
        r#"{"v":1,"cats":{"x":{"name":"X","pos":2,"t":10},"y":{"name":"Y","pos":3,"t":11}}}"#,
    )
    .unwrap();
    let left = a.merged(&b, 100).unwrap();
    let right = b.merged(&a, 100).unwrap();
    assert_eq!(
        left.write(100, true).unwrap(),
        right.write(100, true).unwrap()
    );
    assert_eq!(left.list(&[]).len(), 2);
    let mut future = Categories::read(r#"{"v":2,"cats":{}}"#).unwrap();
    assert!(future.add("x", 1).is_err());
    assert!(Categories::read("broken").is_err());
    assert!(Categories::read(r#"{"cats":[]}"#).is_err());
}
#[test]
fn placing_a_block_uses_new_ids_and_snaps_anchors_without_rescaling() {
    let elements = serde_json::from_value(
        json!([{"t":"f","id":"line","k":"LINE","pen":"BALLPOINT","c":-1,"w":2,"p":[10,10,50,10]}]),
    )
    .unwrap();
    let block = Block::capture("Line", elements, 1).unwrap();
    let placed = block.placed(100., 100., "copy").unwrap();
    assert_eq!(placed[0].id(), Some("copy-0"));
    let other:Vec<kritzel_core::Element>=serde_json::from_value(json!([{"t":"f","id":"other","k":"LINE","pen":"BALLPOINT","c":-1,"w":2,"p":[122,100,160,100]}])).unwrap();
    let delta = kritzel_core::snap::snap_group(&placed, &other, 4.).unwrap();
    assert!((delta.0 - 2.).abs() < 1e-9);
    assert!(delta.1.abs() < 1e-9);
}
#[test]
fn client_commands_return_deltas_without_rewriting_other_blocks_or_categories() {
    use kritzel_core::block_commands::{block_operation, category_operation};
    let raw = include_str!("golden/bloecke-kotlin/00000000000000b1.json");
    let result: serde_json::Value = serde_json::from_str(
        &block_operation(&json!({"op":"rename","text":raw,"name":"Neu","now":1}).to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        Version::read("x", result.as_str().unwrap()).unwrap().name,
        "Neu"
    );
    let result: serde_json::Value = serde_json::from_str(
        &category_operation(
            r#"{"v":1,"future":17,"cats":{}}"#,
            r#"{"op":"add","name":"Elektrik","now":20}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(result["delta"]["elektrik"]["name"], "Elektrik");
    assert_eq!(result["delta"].as_object().unwrap().len(), 1);
    let file: serde_json::Value = serde_json::from_str(result["file"].as_str().unwrap()).unwrap();
    assert_eq!(file["future"], 17);
    assert!(block_operation(r#"{"op":"rename","text":"bad","name":"x","now":1}"#).is_err());
}
