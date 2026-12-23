use super::*;

const MEDIA: &[u8] = include_bytes!("../tests/fixtures/media.pdf");

fn notebook(pdf: &[u8]) -> KritzelFile {
    open(pdf.to_vec(), "n1".into(), "Serie".into(), 1).unwrap()
}

fn add(file: &mut KritzelFile, page: &str, element: serde_json::Value) {
    let element: Element = serde_json::from_value(element).unwrap();
    file.pages.get_mut(page).unwrap().elements.push(element);
}

fn line(id: &str, x1: f64, y1: f64, x2: f64, y2: f64) -> serde_json::Value {
    serde_json::json!({"t":"s","id":id,"pen":"BALLPOINT","c":-16777216,"w":6,"p":[x1,y1,0.5,(x1+x2)/2.0,(y1+y2)/2.0,0.5,x2,y2,0.5]})
}

/// Average brightness around a pixel of the rendered page (0 = black, 255 = white).
fn brightness(pdf: &[u8], page: usize, edge: u16, x: usize, y: usize) -> u32 {
    let raster = crate::pdf::render_page(Arc::new(pdf.to_vec()), page, edge).unwrap();
    let mut sum = 0;
    for dy in 0..3 {
        for dx in 0..3 {
            let i = ((y + dy - 1) * raster.width + x + dx - 1) * 4;
            sum += raster.rgba[i] as u32;
        }
    }
    sum / 9
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// Small PDF with one page (200 × 300 pt), optionally rotated and with the cross-reference as a stream.
fn simple_pdf(rotate: i32, xref_stream: bool) -> Vec<u8> {
    let mut out = b"%PDF-1.5\n".to_vec();
    let mut offsets = vec![];
    let bodies = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Rotate {rotate} /Contents 4 0 R \
             /Annots [<< /Type /Annot /Subtype /Text /Rect [5 5 20 20] /Contents (fremd (x)) >>] >>"
        ),
        "<< /Length 0 >>\nstream\n\nendstream".to_string(),
    ];
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    if xref_stream {
        let at = out.len();
        let mut rows = vec![0u8, 0, 0, 255];
        for o in offsets.iter().chain([&at]) {
            rows.push(1);
            rows.extend_from_slice(&(*o as u16).to_be_bytes());
            rows.push(0);
        }
        out.extend_from_slice(
            format!(
                "5 0 obj\n<< /Type /XRef /Size 6 /W [1 2 1] /Root 1 0 R /Length {} >>\nstream\n",
                rows.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(&rows);
        out.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{at}\n%%EOF\n").as_bytes());
    } else {
        let at = out.len();
        let mut table = String::from("xref\n0 5\n0000000000 65535 f \n");
        for o in &offsets {
            table.push_str(&format!("{o:010} 00000 n \n"));
        }
        table.push_str(&format!(
            "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n"
        ));
        out.extend_from_slice(table.as_bytes());
    }
    out
}

#[test]
fn writing_keeps_the_original_bytes_and_shows_the_ink_in_every_viewer() {
    let mut file = notebook(MEDIA);
    assert_eq!(file.meta.pages.len(), 2);
    add(&mut file, "p0", line("s1", 40.0, 40.0, 120.0, 40.0));
    let saved = save(MEDIA, &file).unwrap();
    assert!(
        saved.starts_with(MEDIA),
        "Original bleibt unverändert davor"
    );
    assert_eq!(
        crate::pdf::page_sizes(Arc::new(saved.clone()))
            .unwrap()
            .len(),
        2
    );
    // Page 1 is 300 × 400 pt; at 400 pixels edge length one pixel is one point.
    assert!(
        brightness(&saved, 0, 400, 80, 40) < 80,
        "Strich ist sichtbar"
    );
    assert!(
        brightness(&saved, 0, 400, 80, 120) > 200,
        "Rest bleibt weiss"
    );
    assert!(brightness(MEDIA, 0, 400, 80, 40) > 200);
    assert_eq!(
        count(&saved, b"/KritzelOverlay true"),
        1,
        "nur die beschriebene Seite"
    );
}

#[test]
fn reopening_restores_editable_ink_and_hides_the_own_layer_from_the_background() {
    let mut file = notebook(MEDIA);
    add(&mut file, "p1", line("s1", 30.0, 30.0, 90.0, 60.0));
    let saved = save(MEDIA, &file).unwrap();
    let (display, payload) = split(saved.clone()).unwrap();
    assert_eq!(display, MEDIA, "Hintergrund ohne Kritzel-Ebene");
    assert!(payload.is_some());
    let reopened = open(saved, "neu".into(), "Serie".into(), 2).unwrap();
    assert_eq!(reopened.meta.id, "n1", "gespeichertes Heft kommt zurück");
    assert_eq!(reopened.pages["p1"].elements.len(), 1);
    assert_eq!(
        reopened.entry("sources/pdf.pdf"),
        Some(MEDIA),
        "Quelle ist die PDF ohne Kritzel-Ebene"
    );
}

#[test]
fn saving_again_replaces_the_own_update_and_an_empty_notebook_restores_the_file() {
    let mut file = notebook(MEDIA);
    add(&mut file, "p0", line("s1", 40.0, 40.0, 120.0, 40.0));
    let first = save(MEDIA, &file).unwrap();
    add(&mut file, "p1", line("s2", 30.0, 30.0, 90.0, 30.0));
    let second = save(&first, &file).unwrap();
    assert_eq!(count(&second, MARKER), 1, "kein zweiter Anhang");
    assert_eq!(count(&second, b"/KritzelOverlay true"), 2);
    for page in file.pages.values_mut() {
        page.elements.clear();
    }
    assert_eq!(save(&second, &file).unwrap(), MEDIA, "byte-genau zurück");
    // Opened and closed without writing: nothing changes.
    assert_eq!(save(MEDIA, &notebook(MEDIA)).unwrap(), MEDIA);
}

#[test]
fn changes_from_other_programs_after_kritzel_are_kept() {
    let mut file = notebook(MEDIA);
    add(&mut file, "p0", line("s1", 40.0, 40.0, 120.0, 40.0));
    let saved = save(MEDIA, &file).unwrap();
    // Another program appends its own update (here: catalog rewritten unchanged).
    let prev = trailer(&saved).unwrap().startxref;
    let mut foreign = saved.clone();
    let at = foreign.len();
    foreign.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R /KritzelDoc ");
    let doc_ref = {
        let text = String::from_utf8_lossy(&saved);
        let start = text.rfind("/KritzelDoc ").unwrap() + 12;
        text[start..].split(" R").next().unwrap().to_string()
    };
    foreign.extend_from_slice(format!("{doc_ref} R /Lang (de) >>\nendobj\n").as_bytes());
    let xref = foreign.len();
    foreign.extend_from_slice(
        format!(
            "xref\n1 1\n{at:010} 00000 n \ntrailer\n<< /Size 40 /Root 1 0 R /Prev {prev} >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .as_bytes(),
    );
    assert!(own_base(&foreign).is_none());
    let (display, payload) = split(foreign.clone()).unwrap();
    assert!(payload.is_some(), "Heft bleibt auffindbar");
    assert!(display.starts_with(&foreign));
    assert!(
        brightness(&display, 0, 400, 80, 40) > 200,
        "eigene Ebene ausgeblendet"
    );
    let reopened = open(foreign.clone(), "x".into(), "Serie".into(), 3).unwrap();
    assert_eq!(reopened.pages["p0"].elements.len(), 1);
    let again = save(&foreign, &reopened).unwrap();
    assert!(again.starts_with(&foreign), "fremder Teil bleibt");
    assert!(brightness(&again, 0, 400, 80, 40) < 80);
    let text = String::from_utf8_lossy(&again);
    assert!(
        text.contains("/Lang (de)"),
        "Katalogänderung des anderen Programms bleibt"
    );
    // Afterwards only one Kritzel annotation hangs on the page.
    let last_page = text.rfind("/Type /Page ").unwrap();
    let annots = &text[last_page..];
    let annots = &annots[annots.find("/Annots [").unwrap()..];
    let annots = &annots[..annots.find(']').unwrap()];
    assert_eq!(annots.matches(" R").count(), 1, "{annots}");
}

#[test]
fn rotated_pages_and_cross_reference_streams_get_the_ink_where_it_was_drawn() {
    for (rotate, stream) in [
        (0, true),
        (90, false),
        (90, true),
        (180, false),
        (270, true),
    ] {
        let pdf = simple_pdf(rotate, stream);
        let mut file = notebook(&pdf);
        let (w, h) = (file.meta.pages[0].w, file.meta.pages[0].h);
        assert_eq!(
            (w, h),
            if rotate % 180 == 0 {
                (200.0, 300.0)
            } else {
                (300.0, 200.0)
            }
        );
        add(&mut file, "p0", line("s", 20.0, 30.0, 70.0, 30.0));
        let saved = save(&pdf, &file).unwrap();
        assert!(saved.starts_with(&pdf));
        let ours = &saved[pdf.len()..];
        assert_eq!(
            find(ours, b"/Type /XRef").is_some(),
            stream,
            "Art des Querverweises bleibt"
        );
        assert!(
            brightness(&saved, 0, 300, 45, 30) < 80,
            "Drehung {rotate}, Stream {stream}"
        );
        assert!(
            brightness(&saved, 0, 300, 45, 150) > 200,
            "Drehung {rotate}"
        );
        // The foreign, directly embedded annotation is kept.
        assert!(find(ours, b"(fremd (x))").is_some());
        let reopened = open(saved, "x".into(), "t".into(), 1).unwrap();
        assert_eq!(reopened.pages["p0"].elements.len(), 1);
    }
}

#[test]
fn highlighter_shapes_text_and_images_are_drawn() {
    let mut file = notebook(MEDIA);
    add(
        &mut file,
        "p0",
        serde_json::json!({"t":"s","id":"m","pen":"HIGHLIGHTER","c":-256,"w":14,"p":[20,100,0.5,200,100,0.5]}),
    );
    add(
        &mut file,
        "p0",
        serde_json::json!({"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16776961,"w":2,"p":[20,150,120,220],"f":-16711936}),
    );
    add(
        &mut file,
        "p0",
        serde_json::json!({"t":"x","id":"t","text":"Lösung: (a)","x":20,"y":250,"size":20,"c":-16777216}),
    );
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 0, 255, 0, 0, 255])
            .unwrap();
    }
    file.set_entry("images/a.png", png);
    add(
        &mut file,
        "p0",
        serde_json::json!({"t":"i","id":"i","file":"a.png","x":200,"y":300,"w":60,"h":60}),
    );
    let saved = save(MEDIA, &file).unwrap();
    let text = String::from_utf8_lossy(&saved[MEDIA.len()..]);
    assert!(text.contains("/SMask"), "Transparenz des Bilds");
    assert!(text.contains("/Helvetica"));
    let raster = crate::pdf::render_page(Arc::new(saved.clone()), 0, 400).unwrap();
    let px = |x: usize, y: usize| {
        let i = (y * raster.width + x) * 4;
        [raster.rgba[i], raster.rgba[i + 1], raster.rgba[i + 2]]
    };
    let marker = px(110, 100);
    assert!(
        marker[2] < 200 && marker[0] > 200,
        "gelber Marker: {marker:?}"
    );
    assert!(
        px(70, 185)[1] > 150 && px(70, 185)[0] < 100,
        "grüne Füllung"
    );
    assert!(px(205, 305)[0] > 200 && px(205, 305)[1] < 80, "rotes Bild");
    assert!(px(204, 356)[1] > 200, "durchsichtige Bildecke links unten");
    // Text: dark pixels somewhere in the line.
    let dark = (20..140)
        .flat_map(|x| (250..275).map(move |y| (x, y)))
        .filter(|&(x, y)| px(x, y)[0] < 100)
        .count();
    assert!(dark > 30, "Text sichtbar: {dark}");
}

#[test]
fn dictionaries_are_rewritten_without_losing_nested_values() {
    let dict = b"<< /Type /Page /Annots [1 0 R 2 0 R] /Parent 3 0 R /Res << /F << /A (x\\) [<<) >> >> /N 12 >>";
    let out = rewrite_dict(dict, b"Annots", b" /Annots [9 0 R]").unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out),
        "<< /Type /Page /Parent 3 0 R /Res << /F << /A (x\\) [<<) >> >> /N 12 /Annots [9 0 R] >>"
    );
    assert_eq!(
        win_ansi("Grösse (a) – 5 €"),
        "(Gr\\366sse \\(a\\) \\226 5 \\200)"
    );
}

#[test]
fn encrypted_pdfs_are_reported_instead_of_written() {
    let mut pdf = MEDIA.to_vec();
    let at = rfind(&pdf, b"/Size 8").unwrap();
    pdf.splice(at..at + 7, b"/Size 8 /Encrypt 99 0 R".iter().copied());
    assert!(writable(&pdf).is_err());
    assert!(writable(MEDIA).is_ok());
}

fn paper_notebook(tpl: &str, paper: Option<&str>) -> KritzelFile {
    let mut meta: crate::model::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "v1", "title": "Vektor äö", "pages": [
            {"id": "a", "w": 200, "h": 300, "tpl": tpl},
            {"id": "b", "w": 300, "h": 200, "tpl": "BLANK"}
        ]
    }))
    .unwrap();
    if let Some(p) = paper {
        meta.pages[0].extra.insert("paper".into(), p.into());
    }
    KritzelFile::new(meta)
}

#[test]
fn vector_export_draws_strokes_text_and_templates_as_commands() {
    let mut file = paper_notebook("GRID", Some("#ffeedd"));
    add(&mut file, "a", line("s1", 20.0, 100.0, 180.0, 100.0));
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"x","id":"t1","text":"Hallo Welt","x":20,"y":200,"size":16,"c":-16777216}),
    );
    add(&mut file, "b", line("s2", 10.0, 10.0, 290.0, 190.0));
    let pdf = export_vector(&file).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(pdf.windows(5).any(|w| w == b"%%EOF"));
    // Two pages in the given size.
    let sizes = crate::pdf::page_sizes(Arc::new(pdf.clone())).unwrap();
    assert_eq!(sizes, vec![(200.0, 300.0), (300.0, 200.0)]);
    // Rendered: the stroke is dark, next to it is the paper color (not white), the grid is light.
    let raster = crate::pdf::render_page(Arc::new(pdf.clone()), 0, 400).unwrap();
    let scale = raster.width as f64 / 200.0;
    let px = |x: f64, y: f64| {
        let i = ((y * scale) as usize * raster.width + (x * scale) as usize) * 4;
        [raster.rgba[i], raster.rgba[i + 1], raster.rgba[i + 2]]
    };
    let ink = px(100.0, 100.0);
    assert!(ink.iter().all(|c| *c < 80), "{ink:?}");
    let sheet = px(30.0, 250.0);
    assert!(
        sheet[0] > 230 && sheet[2] < 235,
        "Papierfarbe #ffeedd, war {sheet:?}"
    );
    // Text is selectable.
    assert!(crate::pdf::page_text(Arc::new(pdf.clone()), 0)
        .unwrap()
        .contains("Hallo Welt"));
    // A title with umlauts is stored as UTF-16 in the info dictionary.
    assert!(pdf.windows(5).any(|w| w == b"<FEFF"));
}

#[test]
fn vector_export_templates_and_refusals() {
    for tpl in ["LINED", "DOTS", "BLANK"] {
        let pdf = export_vector(&paper_notebook(tpl, None)).unwrap();
        assert_eq!(
            crate::pdf::page_sizes(Arc::new(pdf)).unwrap().len(),
            2,
            "{tpl}"
        );
    }
    let lined = export_vector(&paper_notebook("LINED", None)).unwrap();
    let blank = export_vector(&paper_notebook("BLANK", None)).unwrap();
    assert!(lined.len() > blank.len(), "Linien brauchen Zeichenbefehle");
    // PDF backgrounds and endless surfaces take the raster path.
    let book = notebook(MEDIA);
    assert!(export_vector(&book).is_err());
    let mut canvas = paper_notebook("BLANK", None);
    canvas.meta.pages[0].endless = Some(true);
    assert!(export_vector(&canvas).is_err());
    let mut empty = paper_notebook("BLANK", None);
    empty.meta.pages.clear();
    assert!(export_vector(&empty).is_err());
}

#[test]
fn vector_export_draws_paper_styles_from_the_top_like_the_screen() {
    // Lined: first line 2 · 28 + 8 = 64 pt below the top edge (until 2026-11-12 it was mirrored 64 pt above the bottom
    // edge).
    let lined = export_vector(&paper_notebook("LINED", None)).unwrap();
    let dark = |c: [u8; 3]| c.iter().map(|v| *v as u32).sum::<u32>();
    let on = (63..=65)
        .map(|y| dark(px(&lined, 0, 200.0, 100.0, y as f64)))
        .min()
        .unwrap();
    assert!(on < dark(px(&lined, 0, 200.0, 100.0, 50.0)), "Linie oben");
    assert_eq!(
        dark(px(&lined, 0, 200.0, 100.0, 236.0)),
        765,
        "keine gespiegelte Linie unten"
    );
    // New template: Cornell with a vertical cue column at 30 % of the width, color from the paper color.
    let cornell = export_vector(&paper_notebook("CORNELL", Some("#26272b"))).unwrap();
    let cue = (58..=62)
        .map(|x| px(&cornell, 0, 200.0, x as f64, 150.0))
        .max_by_key(|c| c[0])
        .unwrap();
    let sheet = px(&cornell, 0, 200.0, 30.0, 150.0);
    assert!(
        cue[0] > sheet[0],
        "helle Linie auf dunklem Papier: {cue:?} {sheet:?}"
    );
    // All new templates produce a valid PDF.
    for style in kritzel_core_styles() {
        let pdf = export_vector(&paper_notebook(style, None)).unwrap();
        assert_eq!(
            crate::pdf::page_sizes(Arc::new(pdf)).unwrap().len(),
            2,
            "{style}"
        );
    }
}

fn kritzel_core_styles() -> Vec<&'static str> {
    crate::paper::styles().map(|s| s.id).collect()
}

fn px(pdf: &[u8], page: usize, w_pt: f64, x: f64, y: f64) -> [u8; 3] {
    let raster = crate::pdf::render_page(Arc::new(pdf.to_vec()), page, 400).unwrap();
    let scale = raster.width as f64 / w_pt;
    let i = ((y * scale) as usize * raster.width + (x * scale) as usize) * 4;
    [raster.rgba[i], raster.rgba[i + 1], raster.rgba[i + 2]]
}

#[test]
fn vector_export_draws_covers_comment_badges_and_diagrams_on_request() {
    let mut file = paper_notebook("BLANK", None);
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"c1","x":150,"y":40,"n":3,"col":-1754827,"text":"Hinweis"}),
    );
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"g","id":"g1","x":10,"y":120,"w":180,"h":120,"s":{}}),
    );
    let mut study = crate::study::StudyData::default();
    let cover: crate::study::Cover = serde_json::from_value(
        serde_json::json!({"id":"v1","x":20,"y":20,"w":60,"h":40,"c": -16776961}),
    )
    .unwrap();
    study.set_covers("a", vec![cover]).unwrap();
    file.set_entry("study.json", study.write().unwrap());

    // The default chart already labels its axes with built-in handwriting.
    let plain = export_vector(&file).unwrap();
    assert_eq!(px(&plain, 0, 200.0, 50.0, 40.0), [255, 255, 255]);
    assert_eq!(px(&plain, 0, 200.0, 150.0, 40.0), [255, 255, 255]);
    // With options: blue cover (ARGB −16776961 = 0xFF0000FF), marker with number 3.
    let full = export_vector_with(
        &file,
        &VectorOptions {
            covers: true,
            comments: true,
            glyphs: None,
            fonts: None,
        },
    )
    .unwrap();
    let cov = px(&full, 0, 200.0, 50.0, 45.0);
    assert!(cov[2] > 200 && cov[0] < 60, "Abdeckung blau, war {cov:?}");
    let badge = px(&full, 0, 200.0, 150.0, 44.0);
    assert!(badge != [255, 255, 255], "Marke gezeichnet, war {badge:?}");
    assert!(crate::pdf::page_text(Arc::new(full.clone()), 0)
        .unwrap()
        .contains('3'));
    // The chart draws at least its x axis (dark pixels near the bottom edge of the plot area).
    let size = 10f64.min((120.0f64 / 9.0).min(180.0 / 12.0));
    let axis_y = 120.0 + 120.0 - size * 2.3;
    let dark = (0..180)
        .map(|dx| px(&full, 0, 200.0, 10.0 + dx as f64, axis_y))
        .any(|p| p[0] < 100);
    assert!(dark, "x-Achse sichtbar");
    // A single vertical line replaces each built-in character. Compare the rendered result:
    // custom glyphs may need fewer drawing commands than the built-in ones.
    let one = r#"{"w":0.5,"s":[[0.25,0,0.25,1]]}"#;
    let body: Vec<String> = "0123456789-,"
        .chars()
        .map(|c| format!("\"{c}\":{one}"))
        .collect();
    let glyphs = crate::diagram::Glyphs::from_json(&format!("{{{}}}", body.join(",")));
    let with_digits = export_vector_with(
        &file,
        &VectorOptions {
            covers: false,
            comments: false,
            glyphs: Some(glyphs),
            fonts: None,
        },
    )
    .unwrap();
    let original = crate::pdf::render_page(Arc::new(plain), 0, 600).unwrap();
    let custom = crate::pdf::render_page(Arc::new(with_digits), 0, 600).unwrap();
    let scale = original.width as f64 / 200.;
    let row = |y: f64| (y * scale) as usize * original.width * 4;
    let chart = row(120.)..row(240.);
    assert_eq!(&original.rgba[..chart.start], &custom.rgba[..chart.start]);
    let changed = original.rgba[chart.clone()]
        .iter()
        .zip(&custom.rgba[chart])
        .filter(|(a, b)| a.abs_diff(**b) > 32)
        .count();
    assert!(
        changed > 50,
        "custom digits must change visible ink on the chart"
    );
}

#[test]
fn vector_export_adds_a_comment_page_after_a_slide_with_comments() {
    let mut file = paper_notebook("BLANK", None);
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"c2","x":100,"y":60,"n":2,"text":"Zweiter Kommentar mit Umlauten äöü"}),
    );
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"c1","x":50,"y":60,"n":1,"col":-14575885,"text":"Erster Kommentar",
            "ink":[{"t":"s","id":"i1","pen":"BALLPOINT","c":-16777216,"w":3,"p":[10,10,0.5,200,120,0.5,400,280,0.5]}]}),
    );
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"leer","x":10,"y":10,"n":3}),
    );
    // No comment page without the option.
    let plain = export_vector(&file).unwrap();
    assert_eq!(crate::pdf::page_sizes(Arc::new(plain)).unwrap().len(), 2);
    let pdf = export_vector_with(
        &file,
        &VectorOptions {
            covers: false,
            comments: true,
            glyphs: None,
            fonts: None,
        },
    )
    .unwrap();
    let sizes = crate::pdf::page_sizes(Arc::new(pdf.clone())).unwrap();
    assert_eq!(
        sizes,
        vec![(200.0, 300.0), (595.0, 842.0), (300.0, 200.0)],
        "Kommentarseite direkt nach der Folie"
    );
    let text = crate::pdf::page_text(Arc::new(pdf.clone()), 1).unwrap();
    assert!(
        text.contains("Erster Kommentar") && text.contains("Zweiter Kommentar"),
        "{text}"
    );
    assert!(text.contains("Kommentare"), "Fusszeile");
    // The handwriting of the first comment lies as a path in the left column (dark pixels below the text).
    let raster = crate::pdf::render_page(Arc::new(pdf), 1, 595).unwrap();
    let dark = (0..raster.height * raster.width)
        .filter(|i| raster.rgba[i * 4] < 80 && raster.rgba[i * 4 + 1] < 80)
        .count();
    assert!(dark > 50, "Handschrift gezeichnet: {dark}");
}

#[test]
fn text_wrapping_uses_helvetica_widths() {
    assert!(
        (text_width("Hallo", 10.0) - (722.0 + 556.0 + 222.0 + 222.0 + 556.0) / 100.0).abs() < 1e-9
    );
    let at_11 = |s: &str| text_width(s, 11.0);
    let lines = wrap("eins zwei drei vier fünf sechs sieben acht", 80.0, at_11);
    assert!(
        lines.len() > 2
            && lines
                .iter()
                .all(|l| text_width(l, 11.0) <= 80.0 || !l.contains(' '))
    );
    assert_eq!(wrap("a\n\nb", 80.0, at_11), ["a", "", "b"]);
    assert_eq!(
        wrap("Superlangeswortohneleerzeichen", 50.0, at_11).len(),
        1,
        "zu langes Wort steht allein"
    );
}

#[test]
fn comments_go_out_as_pdf_notes_and_come_back_as_comments() {
    let mut file = paper_notebook("BLANK", None);
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"c1","x":150,"y":40,"n":1,"col":-1754827,"text":"Hinweis"}),
    );
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"c2","x":60,"y":100,"n":2,"text":"Begriff","anchor":{"k":"area","r":[[20,90,60,104]]}}),
    );
    // Empty marker: no note.
    add(
        &mut file,
        "a",
        serde_json::json!({"t":"c","id":"c3","x":10,"y":10,"n":3}),
    );
    let options = VectorOptions {
        comments: true,
        ..Default::default()
    };
    let pdf = export_vector_with(&file, &options).unwrap();
    let notes = crate::pdf_notes::read(&pdf).unwrap();
    let texts: Vec<&str> = notes[0].iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["Hinweis", "Begriff"]);
    assert_eq!(notes[0][0].at, [150.0, 40.0]);
    assert_eq!(notes[0][0].color, Some(0xE53935));
    assert_eq!(notes[0][1].rects, [[20.0, 90.0, 60.0, 104.0]]);
    // Without the option no notes.
    let plain = export_vector(&file).unwrap();
    assert!(crate::pdf_notes::read(&plain).unwrap()[0].is_empty());
}

#[test]
fn saving_into_a_pdf_twice_keeps_one_note_per_comment() {
    let original = simple_pdf(0, false);
    let mut file = notebook(&original);
    add(
        &mut file,
        "p0",
        serde_json::json!({"t":"c","id":"c1","x":50,"y":60,"n":1,"text":"Frage"}),
    );
    let once = save(&original, &file).unwrap();
    let twice = save(&once, &file).unwrap();
    for pdf in [&once, &twice] {
        let notes = crate::pdf_notes::read(pdf).unwrap();
        // The PDF's own note stays, Kritzel's is replaced, not added again.
        let texts: Vec<&str> = notes[0].iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["fremd (x)", "Frage"]);
        assert_eq!(notes[0][1].at, [50.0, 60.0]);
    }
}

#[test]
fn a_comment_page_survives_saving_into_an_opened_pdf_and_is_not_drawn_there() {
    let pdf = simple_pdf(0, false);
    let mut file = notebook(&pdf);
    let first = file.meta.pages[0].id.clone();
    let page = crate::page_template::paper_page("k1", 420.0, 595.0, "GRID", 0.0, None).unwrap();
    let at = crate::page_attach::attach(&mut file, 0, page).unwrap();
    add(&mut file, "k1", line("s1", 10.0, 10.0, 200.0, 200.0));
    let saved = save(&pdf, &file).unwrap();
    // Other readers: still the PDF's own pages.
    let sizes = crate::pdf::page_sizes(Arc::new(saved.clone())).unwrap();
    assert_eq!(
        sizes.len(),
        crate::pdf::page_sizes(Arc::new(pdf.clone())).unwrap().len()
    );
    // Kritzel: the comment page comes back beside its page with its stroke.
    let reopened = open(saved, "x".into(), "Serie".into(), 2).unwrap();
    let p = &reopened.meta.pages[at];
    assert_eq!(p.id, "k1");
    assert_eq!(crate::page_attach::attached_to(p), Some(first.as_str()));
    assert_eq!(reopened.pages["k1"].elements.len(), 1);
}

fn marker(id: &str, y: f64, merge: bool) -> serde_json::Value {
    let mut v = serde_json::json!({"t":"s","id":id,"pen":"HIGHLIGHTER","c":-16776961,"w":20,"p":[20.0,y,0.5,100.0,y,0.5,180.0,y,0.5]});
    if merge {
        v["merge"] = true.into();
    }
    v
}

/// Red channel of one pixel of the rendered page (a blue marker on white lowers it).
fn red_at(pdf: &[u8], x: f64, y: f64) -> u8 {
    let raster = crate::pdf::render_page(Arc::new(pdf.to_vec()), 0, 400).unwrap();
    let scale = raster.width as f64 / 200.0;
    raster.rgba[((y * scale) as usize * raster.width + (x * scale) as usize) * 4]
}

#[test]
fn an_exported_marker_lies_below_the_ink_even_if_it_was_drawn_later() {
    let mut file = paper_notebook("BLANK", None);
    add(&mut file, "a", line("ink", 20.0, 100.0, 180.0, 100.0));
    add(&mut file, "a", marker("m1", 100.0, false));
    let pdf = export_vector(&file).unwrap();
    // Ink over the marker stays black; a marker drawn over it would tint it blue.
    let raster = crate::pdf::render_page(Arc::new(pdf), 0, 400).unwrap();
    let scale = raster.width as f64 / 200.0;
    let i = ((100.0 * scale) as usize * raster.width + (100.0 * scale) as usize) * 4;
    assert!(
        raster.rgba[i] < 12 && raster.rgba[i + 1] < 12 && raster.rgba[i + 2] < 12,
        "{:?}",
        &raster.rgba[i..i + 3]
    );
}

#[test]
fn markers_set_to_merge_do_not_get_darker_where_they_overlap() {
    let overlap = |merge: bool| {
        let mut file = paper_notebook("BLANK", None);
        add(&mut file, "a", marker("m1", 100.0, merge));
        add(&mut file, "a", marker("m2", 104.0, merge));
        red_at(&export_vector(&file).unwrap(), 100.0, 102.0)
    };
    let (intensified, merged) = (overlap(false), overlap(true));
    // One layer of 35 % blue on white leaves red at about 166, two layers at about 108.
    assert!(intensified < 125, "intensify: {intensified}");
    assert!(merged > 150, "merge: {merged}");
}

#[test]
fn a_bucket_fill_is_exported_with_its_hole() {
    let mut file = crate::archive::KritzelFile::new(
        serde_json::from_str(
            r#"{"id":"d","title":"t","pages":[{"id":"p0","w":200,"h":200,"tpl":"BLANK"}]}"#,
        )
        .unwrap(),
    );
    add(
        &mut file,
        "p0",
        serde_json::json!({"t":"f","id":"b","k":"POLY","pen":"BALLPOINT","c":0,"w":1,"f":-16711936,
            "p":[20,20,180,20,180,180,20,180],"region":true,"holes":[[80,80,120,80,120,120,80,120]]}),
    );
    let mut o = Overlay::default();
    for e in &file.pages["p0"].elements {
        if let Element::Shape(s) = e {
            shape(&mut o, s);
        }
    }
    assert!(o.content.contains("f*"), "{}", o.content);
    assert_eq!(o.content.matches("h\n").count(), 2);
}
