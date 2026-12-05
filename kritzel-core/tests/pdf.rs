#![cfg(feature = "pdf")]
use kritzel_core::pdf;
use std::sync::Arc;
fn bytes() -> Arc<Vec<u8>> {
    Arc::new(include_bytes!("fixtures/media.pdf").to_vec())
}
#[test]
fn native_pdf_reads_sizes_renders_color_and_extracts_text() {
    assert_eq!(
        pdf::page_sizes(bytes()).unwrap(),
        vec![(300.0, 400.0), (400.0, 300.0)]
    );
    let raster = pdf::render_page(bytes(), 0, 400).unwrap();
    assert_eq!((raster.width, raster.height), (300, 400));
    assert!(raster
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] > 200 && p[1] < 50 && p[2] < 50));
    let text = pdf::page_text(bytes(), 0).unwrap();
    assert!(text.contains("Kritzel PDF Test"), "{text:?}");
    assert!(text.contains("Mathe: 2 + 2 = 4"), "{text:?}");
    assert!(pdf::page_text(bytes(), 1).unwrap().contains("Zweite Seite"));
}
#[test]
fn invalid_pdf_or_page_is_an_error() {
    assert!(pdf::page_sizes(Arc::new(vec![1, 2, 3])).is_err());
    assert!(pdf::render_page(bytes(), 99, 400).is_err());
    assert!(pdf::page_text(bytes(), 99).is_err());
}

#[test]
fn finds_pdf_text_rectangles_at_rendered_page_coordinates() {
    let bounds = pdf::page_matches(bytes(), 0, "mathe: 2   + 2").unwrap();
    assert!(!bounds.is_empty());
    assert!(
        bounds.iter().all(|b| b.l * 300.0 >= 25.0
            && b.r * 300.0 <= 180.0
            && b.t * 400.0 >= 60.0
            && b.b * 400.0 <= 88.0),
        "{bounds:?}"
    );
    assert!(pdf::page_matches(bytes(), 1, "mathe").unwrap().is_empty());
}

#[test]
fn crop_preserves_pdf_scale_and_frees_only_the_selected_background() {
    let bounds = [0.06, 0.35, 0.4, 0.54];
    let transparent = pdf::clip_page(bytes(), 0, bounds, true).unwrap();
    let white = pdf::clip_page(bytes(), 0, bounds, false).unwrap();
    assert_eq!(transparent.bounds, white.bounds);
    assert!((transparent.w - 82.0).abs() < 1.0);
    assert!((transparent.h - 62.0).abs() < 1.0);
    assert_eq!(&transparent.rgba[..4], &[0, 0, 0, 0]);
    assert_eq!(&white.rgba[..4], &[255, 255, 255, 255]);
    assert!(transparent
        .rgba
        .as_chunks::<4>()
        .0
        .contains(&[255, 0, 0, 255]));
    assert!(!transparent
        .rgba
        .as_chunks::<4>()
        .0
        .contains(&[0, 0, 0, 255]));
    assert!(pdf::clip_page(bytes(), 0, [0.0, 0.0, 0.001, 0.01], true).is_err());
    assert!(pdf::clip_page(bytes(), 0, [0.5, 0.5, 1.0, 1.0], true).is_err());
    assert!(pdf::clip_page(bytes(), 0, [f64::NAN, 0.0, 1.0, 1.0], true).is_err());
}

#[test]
fn pdf_pages_land_as_stacked_images_on_a_canvas_and_keep_their_source() {
    use kritzel_core::{assets, model::Element, KritzelFile};
    let meta = serde_json::from_value(serde_json::json!({
        "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
    }))
    .unwrap();
    let mut file = KritzelFile::new(meta);
    let ids = assets::place_pdf_pages(
        &mut file,
        "ep",
        "blatt1",
        bytes().as_ref().clone(),
        (40.0, 60.0),
        24.0,
    )
    .unwrap();
    assert_eq!(ids, vec!["blatt1-p0", "blatt1-p1"]);
    let reopened = KritzelFile::read(&file.write().unwrap()).unwrap();
    let images: Vec<_> = reopened.pages["ep"]
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::Image(i) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    assert_eq!(
        (images[0].x, images[0].y, images[0].w, images[0].h),
        (40.0, 60.0, 300.0, 400.0)
    );
    assert_eq!((images[1].y, images[1].w), (60.0 + 400.0 + 24.0, 400.0));
    assert_eq!(
        assets::pdf_image_source(&reopened.pages["ep"].elements[1]),
        Some(("blatt1".to_string(), 1))
    );
    assert!(reopened.entry("sources/blatt1.pdf").is_some());
    let png = reopened.entry("images/blatt1-p0.png").unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(reopened.meta.sources, vec!["blatt1"]);
    // The same source a second time changes nothing.
    let before = file.write().unwrap();
    assert!(assets::place_pdf_pages(
        &mut file,
        "ep",
        "blatt1",
        bytes().as_ref().clone(),
        (0.0, 0.0),
        0.0
    )
    .is_err());
    assert!(
        assets::place_pdf_pages(&mut file, "ep", "anders", vec![1, 2, 3], (0.0, 0.0), 0.0).is_err()
    );
    assert_eq!(file.write().unwrap(), before);
}

/// RGBA pixels of a PNG (comparison independent of the compression).
fn pixels(png: &[u8]) -> (Vec<u8>, u32, u32) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (buf, info.width, info.height)
}

fn image_of(file: &kritzel_core::KritzelFile, id: &str) -> kritzel_core::model::Image {
    file.pages["p"]
        .elements
        .iter()
        .find_map(|e| match e {
            kritzel_core::model::Element::Image(image) if image.id == id => Some(image.clone()),
            _ => None,
        })
        .unwrap()
}

fn shown_pixels(file: &kritzel_core::KritzelFile, id: &str) -> (Vec<u8>, u32, u32) {
    pixels(
        file.entry(&format!("images/{}", image_of(file, id).file))
            .unwrap(),
    )
}

fn notebook() -> kritzel_core::KritzelFile {
    let mut file = kritzel_core::KritzelFile::new(
        serde_json::from_str(r#"{"id":"d","pages":[{"id":"p","w":600,"h":800,"tpl":"BLANK"}]}"#)
            .unwrap(),
    );
    file.pages.insert("p".into(), Default::default());
    file
}

#[test]
fn a_pdf_clip_keeps_its_original_and_switches_the_background_back_and_forth() {
    use kritzel_core::clip::{
        background, background_cleared, plan_switch, toggle_background, Background, Switch, CLEAR,
        FREE, ORIGINAL,
    };
    use kritzel_core::model::Element;
    let bytes = std::sync::Arc::new(include_bytes!("fixtures/media.pdf").to_vec());
    let clipboard =
        kritzel_core::pdf::clip_page_choice(bytes, 0, [0.06, 0.35, 0.4, 0.54], true).unwrap();
    let Element::Image(image) = &clipboard.elements[0] else {
        panic!("Bild erwartet")
    };
    assert_eq!(background_cleared(image), Some(true));
    let original_name = image.extra[ORIGINAL].as_str().unwrap().to_string();
    assert_ne!(
        clipboard.images[&image.file],
        clipboard.images[&original_name]
    );

    // Insert: image and original end up renamed in the notebook, the reference points to the new original.
    let mut file = notebook();
    clipboard
        .paste(&mut file, "p", (300.0, 400.0), "x1")
        .unwrap();
    let pasted = image_of(&file, "x1-e0");
    let original = pasted.extra[ORIGINAL].as_str().unwrap().to_string();
    assert!(file.entry(&format!("images/{original}")).is_some());
    assert_ne!(original, pasted.file);
    let has = |file: &kritzel_core::KritzelFile| {
        let names: Vec<String> = file.other.iter().map(|(n, _)| n.clone()).collect();
        move |name: &str| names.iter().any(|n| *n == format!("images/{name}"))
    };
    assert_eq!(background(&pasted, has(&file)), Background::Cleared);
    let cleared_pixels = shown_pixels(&file, "x1-e0");
    let original_pixels = pixels(file.entry(&format!("images/{original}")).unwrap());
    assert!(
        cleared_pixels.0.chunks(4).any(|p| p[3] == 0),
        "freigestellt ist teilweise durchsichtig"
    );
    assert!(
        original_pixels.0.chunks(4).all(|p| p[3] == 255),
        "das Original hat seinen Hintergrund"
    );

    // Show background: the original is displayed, no new file, the cut-out one stays remembered.
    let files_before = file.other.len();
    assert!(!toggle_background(&mut file, "p", "x1-e0").unwrap());
    let shown = image_of(&file, "x1-e0");
    assert_eq!(shown.file, original);
    assert_eq!(shown.extra[CLEAR], false);
    assert_eq!(shown.extra[FREE], pasted.file.as_str());
    assert_eq!(shown_pixels(&file, "x1-e0"), original_pixels);
    // Remove again: immediately (remembered file), the same pixels as on insert, no new file.
    assert!(matches!(
        plan_switch(&shown, has(&file)).unwrap(),
        Switch::Ready(_)
    ));
    assert!(toggle_background(&mut file, "p", "x1-e0").unwrap());
    assert_eq!(image_of(&file, "x1-e0").file, pasted.file);
    assert_eq!(shown_pixels(&file, "x1-e0"), cleared_pixels);
    assert_eq!(file.other.len(), files_before);

    // Save, "restart", load: both versions and the fields are still there, switching keeps working.
    let reread = kritzel_core::KritzelFile::read(&file.write().unwrap()).unwrap();
    let mut file = reread;
    let loaded = image_of(&file, "x1-e0");
    assert_eq!(background(&loaded, has(&file)), Background::Cleared);
    assert_eq!(shown_pixels(&file, "x1-e0"), cleared_pixels);
    assert!(!toggle_background(&mut file, "p", "x1-e0").unwrap());
    assert_eq!(shown_pixels(&file, "x1-e0"), original_pixels);
    let reread = kritzel_core::KritzelFile::read(&file.write().unwrap()).unwrap();
    let mut file = reread;
    assert_eq!(
        background(&image_of(&file, "x1-e0"), has(&file)),
        Background::Shown
    );
    assert!(toggle_background(&mut file, "p", "x1-e0").unwrap());
    assert_eq!(shown_pixels(&file, "x1-e0"), cleared_pixels);

    // Copying takes the original and the cut-out version along; pasting renames both.
    let copy =
        kritzel_core::clipboard::Clipboard::capture(&file, "p", &["x1-e0".to_string()]).unwrap();
    assert!(copy.images.contains_key(&original));
    assert!(!toggle_background(&mut file, "p", "x1-e0").unwrap());
    let copy_shown =
        kritzel_core::clipboard::Clipboard::capture(&file, "p", &["x1-e0".to_string()]).unwrap();
    assert_eq!(
        copy_shown.images.len(),
        2,
        "Original und freigestellte Fassung"
    );
    copy_shown
        .paste(&mut file, "p", (100.0, 100.0), "x2")
        .unwrap();
    let pasted_copy = image_of(&file, "x2-e0");
    let free = pasted_copy.extra[FREE].as_str().unwrap();
    assert!(free.starts_with("x2-") && file.entry(&format!("images/{free}")).is_some());
    assert!(toggle_background(&mut file, "p", "x2-e0").unwrap());
    assert_eq!(shown_pixels(&file, "x2-e0"), cleared_pixels);
}

#[test]
fn a_clip_pasted_with_background_computes_the_cleared_version_once() {
    use kritzel_core::clip::{
        background, cleared_name, plan_switch, toggle_background, Background, Switch, ORIGINAL,
    };
    let bytes = std::sync::Arc::new(include_bytes!("fixtures/media.pdf").to_vec());
    let with_bg =
        kritzel_core::pdf::clip_page_choice(bytes.clone(), 0, [0.06, 0.35, 0.4, 0.54], false)
            .unwrap();
    let without_bg =
        kritzel_core::pdf::clip_page_choice(bytes, 0, [0.06, 0.35, 0.4, 0.54], true).unwrap();
    let mut file = notebook();
    with_bg.paste(&mut file, "p", (300.0, 400.0), "x1").unwrap();
    let image = image_of(&file, "x1-e0");
    let original = image.extra[ORIGINAL].as_str().unwrap().to_string();
    let has = |file: &kritzel_core::KritzelFile| {
        let names: Vec<String> = file.other.iter().map(|(n, _)| n.clone()).collect();
        move |name: &str| names.iter().any(|n| *n == format!("images/{name}"))
    };
    assert_eq!(background(&image, has(&file)), Background::Shown);
    // The original is the displayed file (no duplicate copy in the notebook needed, but allowed).
    assert_eq!(
        pixels(file.entry(&format!("images/{}", image.file)).unwrap()),
        pixels(file.entry(&format!("images/{original}")).unwrap())
    );
    // The first removal has to compute (the UI does this in the background), into a fixed file.
    assert_eq!(
        plan_switch(&image, has(&file)).unwrap(),
        Switch::Compute {
            original: original.clone(),
            name: cleared_name(&original)
        }
    );
    assert!(toggle_background(&mut file, "p", "x1-e0").unwrap());
    let Some(kritzel_core::model::Element::Image(expected)) = without_bg.elements.first() else {
        panic!()
    };
    assert_eq!(
        shown_pixels(&file, "x1-e0"),
        pixels(&without_bg.images[&expected.file]),
        "gleiche Pixel wie beim Einfügen ohne Hintergrund"
    );
    // Back and forth (also after undo, which resets the fields) creates no further files.
    let count = file.other.len();
    for _ in 0..3 {
        toggle_background(&mut file, "p", "x1-e0").unwrap();
    }
    file.pages.get_mut("p").unwrap().elements[0] =
        kritzel_core::model::Element::Image(image.clone());
    assert!(toggle_background(&mut file, "p", "x1-e0").unwrap());
    assert_eq!(file.other.len(), count);
}

#[test]
fn an_image_without_original_cannot_switch_its_background() {
    use kritzel_core::clip::{
        background, plan_switch, unavailable_reason, Background, CLEAR, ORIGINAL,
    };
    let mut image: kritzel_core::model::Image =
        serde_json::from_str(r#"{"id":"alt","file":"aufgabe.png","x":0,"y":0,"w":10,"h":10}"#)
            .unwrap();
    assert_eq!(background(&image, |_| true), Background::NoOriginal);
    assert!(plan_switch(&image, |_| true).is_err());
    assert!(unavailable_reason(Background::NoOriginal).is_some());
    // Original recorded, file missing (e.g. deleted by hand).
    image.extra.insert(ORIGINAL.into(), "weg.png".into());
    image.extra.insert(CLEAR.into(), true.into());
    assert_eq!(
        background(&image, |name| name != "weg.png"),
        Background::OriginalMissing
    );
    assert_eq!(
        plan_switch(&image, |name| name != "weg.png").unwrap_err(),
        "Das Original des Ausschnitts fehlt im Heft."
    );
}

#[test]
fn pdf_text_can_be_selected_by_dragging_over_it() {
    let bytes = std::sync::Arc::new(include_bytes!("fixtures/media.pdf").to_vec());
    let page = kritzel_core::pdf::page_text_layout(bytes.clone(), 0).unwrap();
    assert!(!page.glyphs.is_empty(), "Testseite hat Text");
    assert!(page.glyphs.iter().all(|g| g.bounds.l >= -0.01
        && g.bounds.r <= 1.01
        && page.text.get(g.range.clone()).is_some()));
    // Dragging over the whole page gives the page text (without double spaces).
    let sel = page.select((0.0, 0.0), (1.0, 1.0), 2.0).unwrap();
    let all = page.text_of(sel);
    let expected = kritzel_core::pdf::page_text(bytes, 0).unwrap();
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(squash(&all), squash(&expected));
    assert!(!page.rects_of(sel).is_empty());
}

#[test]
fn a_rendered_section_matches_the_same_spot_of_the_whole_page() {
    let bytes = std::sync::Arc::new(include_bytes!("fixtures/media.pdf").to_vec());
    let full = kritzel_core::pdf::render_page(bytes.clone(), 0, 800).unwrap();
    // Lower right half at the same resolution as the whole image.
    let (w, h) = (full.width as u16 / 2, full.height as u16 / 2);
    let part =
        kritzel_core::pdf::render_region(bytes.clone(), 0, [0.5, 0.5, 1.0, 1.0], w, h).unwrap();
    assert_eq!((part.width, part.height), (w as usize, h as usize));
    let px = |r: &kritzel_core::pdf::Raster, x: usize, y: usize| {
        let i = (y * r.width + x) * 4;
        r.rgba[i..i + 3].to_vec()
    };
    let mut differ = 0;
    for (x, y) in [
        (10, 10),
        (w as usize / 2, h as usize / 2),
        (w as usize - 5, h as usize - 5),
    ] {
        let a = px(&full, x + full.width / 2, y + full.height / 2);
        let b = px(&part, x, y);
        if a.iter().zip(&b).any(|(a, b)| a.abs_diff(*b) > 40) {
            differ += 1;
        }
    }
    assert_eq!(differ, 0, "Ausschnitt liegt an derselben Stelle");
    // Twice as fine: the clip has more pixels than the same spot in the whole image.
    let sharp =
        kritzel_core::pdf::render_region(bytes, 0, [0.0, 0.0, 0.5, 0.5], w * 2, h * 2).unwrap();
    assert_eq!(sharp.width, w as usize * 2);
    assert!(kritzel_core::pdf::render_region(
        std::sync::Arc::new(vec![]),
        0,
        [0.5, 0.5, 0.2, 1.0],
        10,
        10
    )
    .is_err());
}

/// Inserted tasks keep the text of their area, so the text marker works on the picture.
#[test]
fn a_pdf_clip_carries_the_text_of_its_area() {
    use kritzel_core::model::Element;
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let page = bytes();
    let clipboard = pdf::clip_page_choice(page.clone(), 0, [0.0, 0.0, 1.0, 1.0], false).unwrap();
    let Some(Element::Image(image)) = clipboard.elements.first() else {
        panic!("image");
    };
    let text = kritzel_core::clip_text::decode(image).expect("text layer");
    assert!(
        text.glyphs
            .iter()
            .all(|g| g.bounds.l >= -0.05 && g.bounds.r <= 1.05),
        "frames are fractions of the image"
    );
    let sel = text.select((0.0, 0.0), (1.0, 1.0), 2.0).unwrap();
    assert_eq!(
        squash(&text.text_of(sel)),
        squash(&pdf::page_text(page, 0).unwrap())
    );
}
