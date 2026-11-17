use kritzel_core::{
    model::Element,
    selection::{Scene, SelectionOptions},
};
use serde_json::json;
fn el(value: serde_json::Value) -> Element {
    serde_json::from_value(value).unwrap()
}
#[test]
fn android_locked_images_comments_and_diagram_priority() {
    let els = vec![
        el(json!({"t":"s","id":"ink","pen":"BALLPOINT","w":2,"c":-1,"p":[10,50,0.5,90,50,0.5]})),
        el(json!({"t":"g","id":"diagram","x":0,"y":0,"w":100,"h":100,"s":{}})),
        el(json!({"t":"i","id":"locked","file":"a.png","x":0,"y":0,"w":100,"h":100,"lk":true})),
        el(json!({"t":"c","id":"comment","x":150,"y":50,"n":1})),
    ];
    let scene = Scene::new(els);
    assert_eq!(
        scene.tap(50.0, 50.0, SelectionOptions::default()),
        Some("ink")
    );
    assert_eq!(
        scene.tap(150.0, 50.0, SelectionOptions::default()),
        Some("comment")
    );
    assert_eq!(
        scene.tap(
            150.0,
            50.0,
            SelectionOptions {
                comments_visible: false,
                ..Default::default()
            }
        ),
        None
    );
    assert!(scene
        .lasso(
            &[-10., -10., 110., -10., 110., 110., -10., 110.],
            SelectionOptions::default()
        )
        .contains(&"diagram"));
    assert!(!scene
        .lasso(
            &[20., 20., 80., 20., 80., 80., 20., 80.],
            SelectionOptions::default()
        )
        .contains(&"diagram"));
}
#[test]
fn android_rotated_diagram_bounds_and_hit_are_exact() {
    let scene = Scene::new(vec![el(
        json!({"t":"g","id":"d","x":0,"y":0,"w":100,"h":20,"rot":std::f64::consts::FRAC_PI_2,"s":{}}),
    )]);
    let b = scene.bounds(&["d".into()]).unwrap();
    assert!((b.l - 40.0).abs() < 1e-9);
    assert!((b.r - 60.0).abs() < 1e-9);
    assert_eq!(scene.tap(50., -30., SelectionOptions::default()), Some("d"));
    assert_eq!(scene.tap(10., 10., SelectionOptions::default()), None);
}
#[test]
fn malformed_geometry_and_queries_never_select_elements() {
    let scene = Scene::new(vec![el(
        json!({"t":"x","id":"t","text":"A😀\nB","x":0,"y":0,"size":10,"c":-1}),
    )]);
    let b = scene.bounds(&["t".into()]).unwrap();
    assert_eq!(b.r, 15.600000000000001);
    assert_eq!(b.b, 25.0);
    assert_eq!(scene.tap(f64::NAN, 0., SelectionOptions::default()), None);
    assert!(scene
        .lasso(
            &[0., 0., f64::INFINITY, 0., 10., 10.],
            SelectionOptions::default()
        )
        .is_empty());
    assert!(scene
        .lasso(&[0., 0., 10., 10.], SelectionOptions::default())
        .is_empty());
}

#[test]
fn commands_preserve_ids_unknown_data_and_android_style_limits() {
    use kritzel_core::selection::{self, Command, Transform};
    let elements = vec![
        el(
            json!({"t":"s","id":"s","pen":"BALLPOINT","w":200,"c":-1,"p":[0.123,0.234,0.5,100,0,0.8],"future":true}),
        ),
        el(
            json!({"t":"f","id":"f","k":"RECT","pen":"BALLPOINT","w":2,"c":-1,"p":[0,0,20,20],"d":16}),
        ),
        el(json!({"t":"g","id":"g","x":0,"y":0,"w":100,"h":20,"s":{"c":-1,"ls":10,"future":true}})),
    ];
    let ids = vec!["s".into(), "f".into(), "g".into()];
    assert_eq!(
        selection::apply(
            &elements,
            &ids,
            &Command::Transform {
                transform: Transform::default()
            }
        )
        .unwrap(),
        elements
    );
    let moved = selection::apply(
        &elements,
        &ids,
        &Command::Transform {
            transform: Transform {
                dx: 10.,
                ..Default::default()
            },
        },
    )
    .unwrap();
    let Element::Stroke(s) = &moved[0] else {
        panic!()
    };
    assert_eq!(s.w, 200.);
    assert_eq!(s.id, "s");
    assert_eq!(s.extra["future"], true);
    let recolored = selection::apply(&elements, &ids, &Command::Recolor { color: -123 }).unwrap();
    let Element::Diagram(g) = &recolored[2] else {
        panic!()
    };
    assert_eq!(g.s["c"], -123);
    assert_eq!(g.s["future"], true);
    let dashed = selection::apply(&elements, &ids, &Command::Dash { kind: 2 }).unwrap();
    let Element::Shape(s) = &dashed[1] else {
        panic!()
    };
    assert_eq!(s.d, Some(18));
    let filled = selection::apply(&elements, &ids, &Command::ToggleFill).unwrap();
    let Element::Shape(s) = &filled[1] else {
        panic!()
    };
    assert_eq!(s.f, Some(0x59ff_ffff));
    let cleared = selection::apply(&filled, &ids, &Command::ToggleFill).unwrap();
    let Element::Shape(s) = &cleared[1] else {
        panic!()
    };
    assert_eq!(s.f, Some(0));
}

#[test]
fn rotating_images_and_text_moves_the_center_without_rotating_content() {
    use kritzel_core::selection::{transform, Transform};
    let image = el(json!({"t":"i","id":"i","file":"a","x":10,"y":0,"w":20,"h":10}));
    let Element::Image(rotated) = transform(
        &image,
        Transform {
            degrees: 90.,
            ..Default::default()
        },
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(
        (rotated.x, rotated.y, rotated.w, rotated.h),
        (-15., 15., 20., 10.)
    );
    assert!(transform(
        &image,
        Transform {
            scale: f64::NAN,
            ..Default::default()
        }
    )
    .is_err());
}

#[test]
fn rotate_handle_snaps_the_heading_of_a_single_image() {
    use kritzel_core::selection::{own_rotation, snap_turn};
    // Image at 7°: an 81° change gives 88° and snaps to 90° (83° change).
    assert!((snap_turn(7.0, 81.0, false) - 83.0).abs() < 1e-9);
    // 77° snaps to 75°; 72° is too far from it, but snaps with Shift anyway.
    assert!((snap_turn(7.0, 70.0, false) - 68.0).abs() < 1e-9);
    assert!((snap_turn(7.0, 65.0, false) - 65.0).abs() < 1e-9);
    assert!((snap_turn(7.0, 65.0, true) - 68.0).abs() < 1e-9);
    assert!((snap_turn(0.0, 14.0, false) - 15.0).abs() < 1e-9);
    let mut image: kritzel_core::model::Element = serde_json::from_value(serde_json::json!({
        "t": "i", "id": "i", "file": "a.png", "x": 0, "y": 0, "w": 10, "h": 10
    }))
    .unwrap();
    if let kritzel_core::model::Element::Image(i) = &mut image {
        i.set_rotation(0.5);
    }
    let one: std::collections::HashSet<String> = ["i".to_string()].into();
    assert!((own_rotation(std::slice::from_ref(&image), &one).unwrap() - 0.5).abs() < 1e-6);
    let two: std::collections::HashSet<String> = ["i".to_string(), "x".to_string()].into();
    assert_eq!(own_rotation(&[image], &two), None);
}

#[test]
fn width_sets_strokes_and_shapes_exactly_and_leaves_text() {
    use kritzel_core::model::Element;
    use kritzel_core::selection::{apply, Command};
    let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
        {"t": "s", "id": "a", "pen": "BALLPOINT", "c": -16777216, "w": 2, "p": [0, 0, 0.5, 10, 10, 0.5]},
        {"t": "f", "id": "b", "k": "LINE", "pen": "HIGHLIGHTER", "c": -256, "w": 12, "p": [0, 0, 10, 10]},
        {"t": "x", "id": "c", "x": 0, "y": 0, "text": "Hallo", "size": 16, "c": -16777216}
    ]))
    .unwrap();
    let ids = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    let out = apply(&elements, &ids, &Command::Width { width: 4.0 }).unwrap();
    assert!(matches!(&out[0], Element::Stroke(s) if s.w == 4.0));
    assert!(matches!(&out[1], Element::Shape(s) if s.w == 4.0));
    assert_eq!(out[2], elements[2]);
    assert!(apply(&elements, &ids, &Command::Width { width: 0.0 }).is_err());
}

/// Setting `lassoMode` (requested 2026-11-09): fully, half (default, as on Android) or touched.
#[test]
fn lasso_modes_whole_half_and_partly() {
    use kritzel_core::selection::LassoMode;
    let elements: Vec<kritzel_core::model::Element> = serde_json::from_value(serde_json::json!([
        {"t":"s","id":"inside","pen":"BALLPOINT","c":0,"w":2,"p":[10,10,0.5,50,50,0.5,90,90,0.5]},
        {"t":"s","id":"most","pen":"BALLPOINT","c":0,"w":2,"p":[10,10,0.5,50,50,0.5,90,90,0.5,150,150,0.5]},
        {"t":"s","id":"few","pen":"BALLPOINT","c":0,"w":2,"p":[90,50,0.5,150,50,0.5,200,50,0.5,250,50,0.5]},
        {"t":"s","id":"crossing","pen":"BALLPOINT","c":0,"w":2,"p":[-50,50,0.5,150,50,0.5]},
        {"t":"s","id":"outside","pen":"BALLPOINT","c":0,"w":2,"p":[200,200,0.5,300,300,0.5]},
        {"t":"i","id":"img_in","file":"a.png","x":10,"y":10,"w":30,"h":30},
        {"t":"i","id":"img_center","file":"a.png","x":50,"y":60,"w":80,"h":30},
        {"t":"i","id":"img_edge","file":"a.png","x":90,"y":10,"w":100,"h":30},
        {"t":"i","id":"img_around","file":"a.png","x":-50,"y":-50,"w":250,"h":250}
    ]))
    .unwrap();
    let scene = Scene::new(elements);
    let square = [0., 0., 100., 0., 100., 100., 0., 100.];
    let pick = |mode| {
        let mut ids = scene.lasso(
            &square,
            SelectionOptions {
                lasso: mode,
                ..Default::default()
            },
        );
        ids.sort();
        ids
    };
    assert_eq!(pick(LassoMode::Whole), ["img_in", "inside"]);
    assert_eq!(
        pick(LassoMode::Half),
        ["img_around", "img_center", "img_in", "inside", "most"]
    );
    assert_eq!(
        pick(LassoMode::Partly),
        [
            "crossing",
            "few",
            "img_around",
            "img_center",
            "img_edge",
            "img_in",
            "inside",
            "most"
        ]
    );
    assert_eq!(SelectionOptions::default().lasso, LassoMode::Half);
    for mode in LassoMode::ALL {
        assert_eq!(LassoMode::parse(mode.key()), mode);
    }
    assert_eq!(LassoMode::parse("unbekannt"), LassoMode::Half);
    let settings: kritzel_core::settings::Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.lasso_mode, "half");
}
