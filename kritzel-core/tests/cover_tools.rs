use kritzel_core::{
    cover_tools::{cover_selection, CoverEdit, CoverGesture},
    study::{Cover, StudyData, StudyState},
};
use serde_json::json;
fn cover(id: &str, x: f64, y: f64, w: f64, h: f64) -> Cover {
    serde_json::from_value(json!({"id":id,"x":x,"y":y,"w":w,"h":h,"future":17})).unwrap()
}
#[test]
fn new_cover_drag_is_clamped_and_tiny_gestures_do_not_commit() {
    let mut gesture = CoverGesture::begin(&[], None, 90., 70., 100., 80., 30., -1).unwrap();
    gesture.update(-20., -10.).unwrap();
    let edit = gesture.finish("new", false).unwrap();
    let mut expected = cover("new", 0., 0., 90., 70.);
    expected.c = -1;
    expected.extra.clear();
    assert!(edit.removed.is_empty());
    assert_eq!(edit.added, vec![expected]);
    let mut tiny = CoverGesture::begin(&[], None, 10., 10., 100., 80., 30., -1).unwrap();
    tiny.update(21., 50.).unwrap();
    assert!(tiny.finish("tiny", false).is_none());
}
#[test]
fn topmost_cover_moves_without_losing_extras_and_tap_does_not_edit() {
    let covers = vec![
        cover("bottom", 10., 20., 50., 30.),
        cover("top", 10., 20., 50., 30.),
    ];
    let mut gesture = CoverGesture::begin(&covers, None, 30., 30., 100., 80., 4., -1).unwrap();
    assert_eq!(gesture.selected_id(), Some("top"));
    gesture.update(200., -30.).unwrap();
    let edit = gesture.clone().finish("unused", false).unwrap();
    assert_eq!(edit.removed, vec!["top"]);
    assert_eq!(edit.added[0].x, 50.);
    assert_eq!(edit.added[0].y, 0.);
    assert_eq!(edit.added[0].extra["future"], 17);
    assert!(gesture.finish("unused", true).is_none());
}
#[test]
fn corner_handle_precedes_overlapping_cover_and_resize_keeps_minimum() {
    let covers = vec![
        cover("selected", 20., 20., 60., 50.),
        cover("top", 10., 10., 90., 70.),
    ];
    let mut gesture =
        CoverGesture::begin(&covers, Some("selected"), 80., 70., 100., 80., 8., -1).unwrap();
    gesture.update(23., 24.).unwrap();
    let next = gesture.finish("unused", false).unwrap().added.remove(0);
    assert_eq!((next.x, next.y, next.w, next.h), (20., 20., 12., 12.));
    assert_eq!(next.id, "selected");
    assert_eq!(next.extra["future"], 17);
}
#[test]
fn replacement_keeps_z_order_and_unknown_records_and_rejects_duplicate_ids_atomically() {
    let mut data=StudyData::read(br#"{"v":1,"future":true,"pages":{"p":[{"id":"a","x":0,"y":0,"w":50,"h":20},{"futureRecord":1},{"id":"b","x":5,"y":10,"w":50,"h":20}]}}"#).unwrap();
    data.apply(
        "p",
        CoverEdit {
            removed: vec!["a".into()],
            added: vec![cover("a", 20., 20., 50., 20.)],
        },
    )
    .unwrap();
    assert_eq!(
        data.covers("p")
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    let bytes = data.write().unwrap();
    assert!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["pages"]["p"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["futureRecord"] == 1)
    );
    assert!(data
        .apply(
            "p",
            CoverEdit {
                removed: vec![],
                added: vec![cover("x", 0., 0., 50., 20.), cover("x", 1., 1., 50., 20.)]
            }
        )
        .is_err());
    assert_eq!(data.write().unwrap(), bytes);
}
#[test]
fn cover_selection_uses_padding_page_edges_and_minimum_like_android() {
    let elements: Vec<kritzel_core::Element> = serde_json::from_value(
        json!([{"t":"x","id":"text","text":"x","x":1,"y":2,"size":12,"c":-1}]),
    )
    .unwrap();
    let result = cover_selection(&elements, &["text".into()], "new", 100., 100., -123).unwrap();
    assert_eq!((result.x, result.y), (0., 0.));
    assert!(result.w >= 12. && result.h >= 12.);
    assert_eq!(result.c, -123);
    assert!(cover_selection(&elements, &["missing".into()], "new", 100., 100., -1).is_none());
}
#[test]
fn learning_taps_and_input_permissions_do_not_change_document_data() {
    let mut data = StudyData::default();
    data.put("p", cover("cover", 10., 20., 50., 30.)).unwrap();
    let bytes = data.write().unwrap();
    let mut state = StudyState::default();
    state.set_active(true);
    assert!(!state.may_write(true));
    assert!(!state.may_write(false));
    state.writing = true;
    assert!(state.may_write(true));
    assert!(!state.may_write(false));
    assert!(state.tap(&data, "p", 20., 30., 6.));
    assert!(state.revealed.contains("cover"));
    assert!(!state.tap(&data, "p", 90., 70., 0.));
    state.writing = false;
    assert!(state.tap(&data, "p", 90., 70., 0.));
    state.set_active(false);
    assert!(state.may_write(false));
    assert_eq!(data.write().unwrap(), bytes);
    assert!(CoverGesture::begin(&[], None, f64::NAN, 0., 100., 100., 30., -1).is_err());
}
#[test]
fn endless_browser_cover_geometry_keeps_unbounded_coordinates() {
    use kritzel_core::cover_tools::CoverOptions;
    let mut gesture = CoverGesture::begin_options(
        &[],
        None,
        -100.,
        900.,
        CoverOptions {
            w: 100.,
            h: 100.,
            handle_radius: 12.,
            hit_slop: 3.,
            endless: true,
        },
        -1,
    )
    .unwrap();
    gesture.update(300., 2000.).unwrap();
    let cover = gesture.finish("endless", false).unwrap().added.remove(0);
    assert_eq!(
        (cover.x, cover.y, cover.w, cover.h),
        (-100., 900., 400., 1100.)
    );
}

/// User wish 2026-12-12: the lasso takes tape like any object frame, and a selection transform carries it along
/// (moving and scaling; tape stays upright, a rotation only turns its center).
#[test]
fn the_lasso_takes_tape_and_its_transform_carries_it_upright() {
    use kritzel_core::selection::{LassoMode, Transform};
    let tape = cover("t", 100., 100., 100., 40.);
    let around = [80., 80., 220., 80., 220., 160., 80., 160.];
    let half = [140., 60., 260., 60., 260., 180., 140., 180.];
    let beside = [300., 300., 400., 300., 400., 400.];
    assert!(tape.in_lasso(&around, LassoMode::Whole));
    assert!(!tape.in_lasso(&half, LassoMode::Whole));
    assert!(
        tape.in_lasso(&half, LassoMode::Half),
        "the center lies inside"
    );
    assert!(tape.in_lasso(&half, LassoMode::Partly));
    assert!(!tape.in_lasso(&beside, LassoMode::Partly));
    let moved = tape
        .transformed(Transform {
            dx: 10.,
            dy: -20.,
            ..Default::default()
        })
        .unwrap();
    assert_eq!((moved.x, moved.y, moved.w, moved.h), (110., 80., 100., 40.));
    assert_eq!(moved.extra, tape.extra, "unknown fields stay");
    let grown = tape
        .transformed(Transform {
            scale: 2.,
            anchor_x: 100.,
            anchor_y: 100.,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        (grown.x, grown.y, grown.w, grown.h),
        (100., 100., 200., 80.)
    );
    let turned = tape
        .transformed(Transform {
            degrees: 180.,
            anchor_x: 0.,
            anchor_y: 0.,
            ..Default::default()
        })
        .unwrap();
    assert!((turned.x + 200.).abs() < 1e-9 && (turned.y + 140.).abs() < 1e-9);
    assert_eq!((turned.w, turned.h), (100., 40.), "still upright");
}
