use kritzel_core::{
    eraser::{EraserMode, EraserSession},
    model::{Element, Page, Stroke},
    stroke_tools,
};
use serde_json::json;
fn stroke(points: &[f64]) -> Stroke {
    serde_json::from_value(
        json!({"id":"s","pen":"FOUNTAIN","c":-1,"w":2,"p":points,"d":18,"future":{"x":1}}),
    )
    .unwrap()
}
#[test]
fn pixel_erase_interpolates_edges_and_pressure_without_losing_style() {
    let s = stroke(&[
        0., 0., 0.2, 10., 0., 0.4, 20., 0., 0.6, 30., 0., 0.8, 40., 0., 1.,
    ]);
    let pieces = stroke_tools::erase_stroke(&s, 20., 0., 4.).unwrap();
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].p[pieces[0].p.len() - 3], 15.);
    assert_eq!(pieces[1].p[0], 25.);
    assert!((pieces[0].p.last().unwrap() - 0.5).abs() < 1e-12);
    for p in pieces {
        assert_eq!(p.extra, s.extra);
        assert_eq!(p.d, Some(18));
        assert_eq!(p.pen, "FOUNTAIN");
    }
}
#[test]
fn densify_length_and_rdp_match_android_rules() {
    let points = stroke_tools::densify(&[0., 0., 0.2, 10., 0., 0.8], 3.).unwrap();
    assert_eq!(points.len() / 3, 5);
    assert_eq!(points[3], 2.5);
    assert!((points[5] - 0.35).abs() < 1e-12);
    assert_eq!(stroke_tools::path_length(&points).unwrap(), 10.);
    assert_eq!(
        stroke_tools::simplify_indices(&[0., 0., 5., 0.1, 10., 0.], 0.2).unwrap(),
        vec![0, 2]
    );
    assert!(stroke_tools::densify(&[0., 0., 0.2, 10., 0., 0.8], 0.).is_err());
}
#[test]
fn whole_eraser_affects_all_ink_and_text_but_protects_assets() {
    let mut elements = vec![Element::Stroke(stroke(&[0., 0., 0.5, 50., 0., 0.5]))];
    for e in [
        json!({"t":"x","id":"text","text":"A","x":0,"y":0,"size":12,"c":-1}),
        json!({"t":"i","id":"img","file":"a","x":0,"y":0,"w":50,"h":50}),
        json!({"t":"g","id":"g","x":0,"y":0,"w":50,"h":50,"s":{}}),
    ] {
        elements.push(serde_json::from_value(e).unwrap());
    }
    let mut session = EraserSession::new(
        Page {
            elements,
            extra: Default::default(),
        },
        EraserMode::Stroke,
        4.,
        "erase".into(),
    )
    .unwrap();
    // Text boxes only with the switch on (off by default since 2026-11-30).
    session.set_erase_text(true);
    session.sample(10., 0.).unwrap();
    assert_eq!(
        session
            .page()
            .elements
            .iter()
            .filter_map(Element::id)
            .collect::<Vec<_>>(),
        vec!["img", "g"]
    );
}
#[test]
fn sparse_stroke_is_split_with_unique_ids_and_gesture_interpolation() {
    let s = stroke(&[0., 0., 0.2, 100., 0., 0.8]);
    let mut session = EraserSession::new(
        Page {
            elements: vec![Element::Stroke(s)],
            extra: Default::default(),
        },
        EraserMode::Pixel,
        4.,
        "erase".into(),
    )
    .unwrap();
    session.sample(50., -10.).unwrap();
    session.sample(50., 10.).unwrap();
    assert!(session.changed());
    assert_eq!(session.page().elements.len(), 2);
    assert_ne!(
        session.page().elements[0].id(),
        session.page().elements[1].id()
    );
    for e in &session.page().elements {
        let Element::Stroke(s) = e else { panic!() };
        assert!(!stroke_tools::hits_circle(s, 50., 0., 1.));
    }
}
#[test]
fn android_smoothing_preserves_endpoints_pressure_and_unsmoothed_mode() {
    use kritzel_core::stroke_tools::{post_smooth, LiveSmoother};
    let mut live = LiveSmoother::new(1);
    assert_eq!(live.push(0., 0., 0.2), Some([0., 0., 0.2]));
    let next = live.push(10., 20., 0.8).unwrap();
    assert!((next[0] - 5.5).abs() < 1e-10);
    assert!((next[1] - 11.).abs() < 1e-10);
    assert_eq!(next[2], 0.8);
    assert_eq!(live.finish(), Some([10., 20., 0.8]));
    assert!(live.finish().is_none());
    assert!(live.push(f64::NAN, 1., 0.5).is_none());
    // Zigzag made of nothing but sharp changes of direction: since 2026-11-12 it stays as is (corners are not pulled in,
    // "handwriting looks choppy", see `post_smooth`).
    let zigzag = vec![
        0., 0., 0.1, 10., 20., 0.3, 20., 0., 0.5, 30., 20., 0.7, 40., 0., 0.9,
    ];
    let mut points = zigzag.clone();
    post_smooth(&mut points, 1).unwrap();
    assert_eq!(points, zigzag);
    // Gentle curve without a corner: gets smoothed, ends and pressure stay.
    let original = vec![
        0., 0., 0.1, 10., 0., 0.3, 20., 0., 0.5, 30., 10., 0.7, 40., 20., 0.9,
    ];
    let mut points = original.clone();
    post_smooth(&mut points, 0).unwrap();
    assert_eq!(points, original);
    post_smooth(&mut points, 1).unwrap();
    assert_eq!(&points[..3], &original[..3]);
    assert_eq!(&points[12..], &original[12..]);
    assert_eq!(
        points
            .iter()
            .skip(2)
            .step_by(3)
            .copied()
            .collect::<Vec<_>>(),
        vec![0.1, 0.3, 0.5, 0.7, 0.9]
    );
    assert_eq!(points[4], 0.625);
    assert_eq!(points[7], 3.75);
    assert_eq!(points[10], 10.625);
    let mut invalid = vec![0., 1.];
    assert!(post_smooth(&mut invalid, 1).is_err());
    assert_eq!(invalid, vec![0., 1.]);
}
