use kritzel_core::{clipboard::Clipboard, model::DocMeta, KritzelFile};
use serde_json::json;
fn file(id: &str) -> KritzelFile {
    KritzelFile::new(
        serde_json::from_value::<DocMeta>(
            json!({"id":id,"pages":[{"id":"p","w":300,"h":400,"tpl":"BLANK"}]}),
        )
        .unwrap(),
    )
}
#[test]
fn cross_document_paste_copies_assets_renames_ids_and_preserves_extras() {
    let mut source = file("source");
    source.pages.get_mut("p").unwrap().elements.push(serde_json::from_value(json!({"t":"i","id":"old","file":"image.png","x":0,"y":0,"w":1000,"h":500,"future":"keep"})).unwrap());
    source.set_entry("images/image.png", vec![1, 2, 3]);
    let clip = Clipboard::capture(&source, "p", &["old".into()]).unwrap();
    let mut target = file("target");
    let ids = clip
        .paste(&mut target, "p", (150., 200.), "paste1")
        .unwrap();
    let kritzel_core::model::Element::Image(image) = &target.pages["p"].elements[0] else {
        panic!()
    };
    assert_eq!(ids, vec!["paste1-e0"]);
    assert_eq!((image.w, image.h), (270., 135.));
    assert_eq!(image.extra["future"], "keep");
    assert_eq!(
        target.entry(&format!("images/{}", image.file)),
        Some(&[1, 2, 3][..])
    );
    let before = target.clone();
    assert!(clip
        .paste(&mut target, "p", (150., 200.), "paste1")
        .is_err());
    assert_eq!(before, target);
    assert_eq!(KritzelFile::read(&target.write().unwrap()).unwrap(), target);
}
#[test]
fn missing_assets_or_invalid_destinations_cannot_partially_paste() {
    let mut source = file("s");
    source.pages.get_mut("p").unwrap().elements.push(
        serde_json::from_value(
            json!({"t":"i","id":"i","file":"missing","x":0,"y":0,"w":20,"h":20}),
        )
        .unwrap(),
    );
    assert!(Clipboard::capture(&source, "p", &["i".into()]).is_err());
    let clip = Clipboard {
        elements: source.pages["p"].elements.clone(),
        ..Default::default()
    };
    let mut target = file("t");
    let before = target.clone();
    assert!(clip.paste(&mut target, "p", (0., 0.), "valid").is_err());
    assert_eq!(target, before);
}
