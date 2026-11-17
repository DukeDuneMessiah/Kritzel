use super::*;
fn editor(id: &str) -> Editor {
    let meta = serde_json::from_value(
        serde_json::json!({"id":id,"title":id,"pages":[{"id":"p","w":600,"h":800,"tpl":"BLANK"}]}),
    )
    .unwrap();
    Editor::new(KritzelFile::new(meta), None)
}
fn draw(
    split: &mut Split,
    main: &mut Editor,
    ctx: &egui::Context,
    samples: Vec<crate::pen::Sample>,
    allow: bool,
) {
    let mut output = ctx.run_ui(Default::default(), |ui| {
        split
            .ui(
                main,
                ui,
                Rect::from_min_max(pos2(0., 0.), pos2(1000., 800.)),
                &Theme::LIGHT,
                &mut Icons::default(),
                &PenFrame {
                    samples: samples.clone(),
                    near: false,
                },
                false,
                allow,
            )
            .unwrap();
    });
    output.textures_delta.clear();
}
#[test]
fn split_routes_a_crossing_stroke_to_one_notebook_and_uses_shared_tools() {
    use crate::pen::Sample;
    let mut main = editor("left");
    main.pen_color = 0xff12b8d8;
    main.pen_w = 4.0;
    let mut split = Split {
        open: true,
        editor: Some(Box::new(editor("right"))),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    draw(
        &mut split,
        &mut main,
        &ctx,
        vec![
            Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                src: crate::pen::Source::Stift,
                phase: Phase::Down,
                pos: pos2(600., 100.),
                pressure: 0.3,
            },
            Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                src: crate::pen::Source::Stift,
                phase: Phase::Move,
                pos: pos2(300., 200.),
                pressure: 0.7,
            },
            Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                src: crate::pen::Source::Stift,
                phase: Phase::Up,
                pos: pos2(300., 200.),
                pressure: 0.7,
            },
        ],
        true,
    );
    assert!(main.elements().is_empty());
    let right = split.editor.as_ref().unwrap();
    let Element::Stroke(stroke) = &right.elements()[0] else {
        panic!("Strich fehlt")
    };
    assert_eq!(stroke.c, 0xff12b8d8u32 as i32 as i64);
    assert_eq!(stroke.w, 4.0);
    assert_eq!(right.undo.len(), 1);
    assert!(split.active);
    main.split = split;
    main.active_mut().do_undo();
    assert!(main.split.editor.as_ref().unwrap().elements().is_empty());
    assert!(main.undo.is_empty());
}
#[test]
fn global_modal_blocks_both_canvases() {
    let mut main = editor("left");
    let mut split = Split {
        open: true,
        editor: Some(Box::new(editor("right"))),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    for x in [100., 600., 900.] {
        draw(
            &mut split,
            &mut main,
            &ctx,
            vec![
                crate::pen::Sample {
                    time_ms: None,
                    captured_at: Some(web_time::Instant::now()),
                    src: crate::pen::Source::Stift,
                    phase: Phase::Down,
                    pos: pos2(x, 100.),
                    pressure: 0.5,
                },
                crate::pen::Sample {
                    time_ms: None,
                    captured_at: Some(web_time::Instant::now()),
                    src: crate::pen::Source::Stift,
                    phase: Phase::Up,
                    pos: pos2(x, 100.),
                    pressure: 0.5,
                },
            ],
            false,
        );
    }
    assert!(main.elements().is_empty());
    assert!(split.editor.as_ref().unwrap().elements().is_empty());
}
#[test]
fn both_notebooks_save_and_a_failed_close_keeps_the_right_notebook() {
    let dir =
        std::env::temp_dir().join(format!("kritzel-split-{}-{}", std::process::id(), now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut main = editor("left");
    main.path = Some(dir.join("left.kritzel"));
    let mut right = editor("right");
    right.path = Some(dir.join("right.kritzel"));
    for ed in [&mut main, &mut right] {
        ed.select_tool(Tool::Shape);
        ed.begin_shape(20., 20.);
        ed.finish_shape(100., 100.);
    }
    main.split = Split {
        open: true,
        editor: Some(Box::new(right)),
        ..Default::default()
    };
    main.save().unwrap();
    for id in ["left", "right"] {
        let file =
            KritzelFile::read(&std::fs::read(dir.join(format!("{id}.kritzel"))).unwrap()).unwrap();
        assert_eq!(file.meta.id, id);
        assert_eq!(file.pages["p"].elements.len(), 1);
    }
    let right = main.split.editor.as_mut().unwrap();
    right.path = Some(dir.join("missing").join("right.kritzel"));
    right.dirty = true;
    assert!(main.close_split().is_err());
    assert!(main.split.open);
    assert!(main.split.editor.as_ref().unwrap().dirty);
    assert!(
        main.split
            .load(&editor("left"), &dir.join("left.kritzel"))
            .is_err()
    );
    assert_eq!(main.split.editor.as_ref().unwrap().file.meta.id, "right");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn parallel_pdf_keeps_the_original_and_saves_the_editable_copy_in_the_linked_child() {
    let dir = std::env::temp_dir().join(format!(
        "kritzel-parallel-pdf-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let data = dir.join("01 Kritzel");
    std::fs::create_dir_all(&data).unwrap();
    let original = dir.join("Übung 5.pdf");
    let pdf = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf");
    std::fs::write(&original, pdf).unwrap();

    let mut cfg = crate::Config::default();
    cfg.locations
        .insert(kritzel_core::notebook_locations::NotebookLocation {
            id: "math".into(),
            name: "Mathe".into(),
            parent: dir.clone(),
            subdirectory: "01 Kritzel".into(),
            extra: Default::default(),
        })
        .unwrap();
    assert_eq!(cfg.source_directory().unwrap(), Some(dir.clone()));
    let destination = cfg.prepare_data_directory().unwrap();
    assert_eq!(destination, data.canonicalize().unwrap());

    let mut main = editor("left");
    let before = main.file.clone();
    main.toggle_split(vec![]).unwrap();
    assert!(
        main.open_split_pdf(
            &destination,
            host::PickedFile {
                name: "invalid.pdf".into(),
                bytes: b"invalid".to_vec(),
                path: None,
            }
        )
        .is_err()
    );
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
    main.open_split_pdf(
        &destination,
        host::PickedFile {
            name: "Übung 5.pdf".into(),
            bytes: std::fs::read(&original).unwrap(),
            path: None,
        },
    )
    .unwrap();
    let right = main.active_mut();
    let copy = right.path.clone().unwrap();
    assert_eq!(copy.parent(), Some(destination.as_path()));
    assert_eq!(right.file.meta.title, "Übung 5");
    assert_eq!(right.file.meta.pages.len(), 2);
    right.select_tool(Tool::Shape);
    right.begin_shape(20., 20.);
    right.finish_shape(100., 100.);
    main.close_split().unwrap();

    // Even without an open column and with a notebook already open on the right, a PDF can be opened alongside.
    for _ in 0..2 {
        main.open_split_pdf(
            &destination,
            host::PickedFile {
                name: "Übung 5.pdf".into(),
                bytes: pdf.to_vec(),
                path: None,
            },
        )
        .unwrap();
        assert!(main.split.open && main.split.editor.is_some());
    }
    main.close_split().unwrap();

    let reopened = host::read_notebook(&copy).unwrap();
    assert_eq!(reopened.entry("sources/pdf.pdf"), Some(pdf.as_slice()));
    assert_eq!(reopened.pages["p0"].elements.len(), 1);
    assert_eq!(std::fs::read(original).unwrap(), pdf.as_slice());
    assert_eq!(main.file, before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stylus_mode_fingers_pan_without_ink_and_can_draw_when_disabled() {
    let mut main = editor("finger");
    let mut split = Split::default();
    let ctx = egui::Context::default();
    let samples = || {
        [Phase::Down, Phase::Move, Phase::Up]
            .into_iter()
            .enumerate()
            .map(|(i, phase)| crate::pen::Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                src: crate::pen::Source::Touch,
                phase,
                pos: pos2(100. + i as f32 * 30., 150.),
                pressure: 0.5,
            })
            .collect()
    };
    draw(&mut split, &mut main, &ctx, samples(), true);
    assert!(main.elements().is_empty());
    assert!(main.undo.is_empty());
    assert!(!main.dirty);
    assert_eq!(main.offset.x, 46.);
    main.stylus_only = false;
    draw(&mut split, &mut main, &ctx, samples(), true);
    assert_eq!(main.elements().len(), 1);
    assert_eq!(main.undo.len(), 1);
}

#[test]
fn pdf_opened_beside_stays_in_place_and_only_changes_when_written_on() {
    let dir = std::env::temp_dir().join(format!(
        "kritzel-direct-{}-{}",
        std::process::id(),
        now_ms()
    ));
    let mathe = dir.join("Mathe");
    std::fs::create_dir_all(&mathe).unwrap();
    let pdf: &[u8] = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf");
    let original = mathe.join("Serie 1.pdf");
    std::fs::write(&original, pdf).unwrap();
    let files = || std::fs::read_dir(&mathe).unwrap().count();
    let mut main = editor("left");

    // View only: no copy, the PDF stays byte-for-byte identical.
    main.toggle_split(vec![]).unwrap();
    main.open_split_pdf_direct(original.clone(), pdf.to_vec())
        .unwrap();
    let right = main.split.editor.as_deref().unwrap();
    assert_eq!(right.pdf_direct.as_deref(), Some(original.as_path()));
    assert!(right.path.is_none());
    main.close_split().unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), pdf);
    assert_eq!(files(), 1);

    // Writing on it: the note lands in the same PDF, not in a storage location.
    main.toggle_split(vec![]).unwrap();
    main.open_split_pdf_direct(original.clone(), std::fs::read(&original).unwrap())
        .unwrap();
    {
        let right = main.split.editor.as_deref_mut().unwrap();
        right.select_tool(Tool::Shape);
        right.begin_shape(20., 20.);
        right.finish_shape(100., 100.);
        assert!(right.dirty);
    }
    main.close_split().unwrap();
    let written = std::fs::read(&original).unwrap();
    assert!(written.starts_with(pdf) && written.len() > pdf.len());
    assert_eq!(files(), 1, "keine Kopie und keine Hilfsdatei");

    // Reopen: the shape comes back editable; deleting everything restores the original.
    main.toggle_split(vec![]).unwrap();
    main.open_split_pdf_direct(original.clone(), written)
        .unwrap();
    {
        let right = main.split.editor.as_deref_mut().unwrap();
        assert_eq!(right.file.pages["p0"].elements.len(), 1);
        right.file.pages.get_mut("p0").unwrap().elements.clear();
        right.dirty = true;
    }
    main.close_split().unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), pdf);

    // On request as a Kritzel notebook in the storage location: the PDF stays unchanged.
    let data = dir.join("00_Kritzel");
    std::fs::create_dir_all(&data).unwrap();
    main.toggle_split(vec![]).unwrap();
    main.open_split_pdf_direct(original.clone(), pdf.to_vec())
        .unwrap();
    {
        let right = main.split.editor.as_deref_mut().unwrap();
        right.select_tool(Tool::Shape);
        right.begin_shape(20., 20.);
        right.finish_shape(80., 80.);
    }
    assert_eq!(main.split_pdf_title().as_deref(), Some("Serie 1"));
    main.split_pdf_to_notebook(data.join("Serie 1.kritzel"))
        .unwrap();
    main.close_split().unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), pdf);
    let notebook = host::read_notebook(&data.join("Serie 1.kritzel")).unwrap();
    assert_eq!(notebook.pages["p0"].elements.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn divider_ratio_stays_between_a_fifth_and_four_fifths() {
    use super::split_ratio;
    assert_eq!(split_ratio(100.0, 1000.0, 600.0), 0.5);
    assert_eq!(split_ratio(100.0, 1000.0, 300.0), 0.2);
    assert_eq!(split_ratio(100.0, 1000.0, 1050.0), 0.8);
    assert!((split_ratio(0.0, 1000.0, 350.0) - 0.35).abs() < 1e-6);
    assert_eq!(split_ratio(0.0, 0.0, 10.0), 0.5);
}

#[test]
fn hidden_right_pane_comes_back_with_the_split_button_instead_of_closing() {
    let mut ed = editor("links");
    ed.split.open = true;
    ed.split.editor = Some(Box::new(editor("rechts")));
    ed.split.hidden = true;
    ed.toggle_split(vec![]).unwrap();
    assert!(ed.split.open && !ed.split.hidden);
    assert_eq!(ed.split.editor.as_ref().unwrap().file.meta.id, "rechts");
    ed.split.ratio = 0.3;
    ed.close_split().unwrap();
    assert!(!ed.split.open && ed.split.editor.is_none());
    assert_eq!(ed.split.ratio, 0.3, "Breite bleibt für das nächste Öffnen");
}
