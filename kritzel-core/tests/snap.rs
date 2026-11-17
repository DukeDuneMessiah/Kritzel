use kritzel_core::snap::{anchors, lock, Scene};
use serde_json::json;
#[test]
fn android_line_square_and_circle_locks_keep_the_fixed_anchor() {
    let line = lock("LINE", &[10., 20., 110., 23.], 1).unwrap();
    assert_eq!(&line[..2], &[10., 20.]);
    assert!((line[3] - 20.).abs() < 1e-9);
    let square = lock("RECT", &[0., 0., 100., 95.], 1).unwrap();
    assert_eq!(square, vec![2.5, -2.5, 100., 95.]);
    let circle = lock("ELLIPSE", &[50., 50., 100., 50., 50., 98.], 1).unwrap();
    assert_eq!(circle, vec![50., 50., 99., 50., 50., 99.]);
    assert!(lock("LINE", &[0., 0., 10., 10.], 2).is_err());
    assert!(anchors("ELLIPSE", &[0., 0.]).is_none());
}
#[test]
fn refine_snaps_to_shapes_and_straight_strokes_but_not_to_handwriting() {
    // Since 2026-11-10 (line snapping): straight strokes from length 30 on attract, handwriting does not.
    let elements: Vec<kritzel_core::Element> = serde_json::from_value(
        json!([{"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","w":1,"c":-1,"p":[20,20,60,60]},
        {"t":"s","id":"ink","pen":"BALLPOINT","w":1,"c":-1,"p":[100,100,0.5,125,150,0.5,150,100,0.5]},
        {"t":"s","id":"rule","pen":"BALLPOINT","w":1,"c":-1,"p":[300,300,0.5,340,300,0.5,380,300,0.5]}]),
    )
    .unwrap();
    let scene = Scene::new(&elements);
    let line = scene
        .refine("LINE", &[0., 0., 19., 21.], 4., None, 1, true)
        .unwrap();
    assert_eq!(&line[2..], &[20., 20.]);
    let independent = scene
        .refine("LINE", &[80., 80., 99., 101.], 4., None, 1, true)
        .unwrap();
    assert_ne!(&independent[2..], &[100., 100.]);
    let to_rule = scene
        .refine("LINE", &[250., 250., 299., 301.], 4., None, 1, true)
        .unwrap();
    assert_eq!(&to_rule[2..], &[300., 300.]);
    let own = scene
        .refine("LINE", &[0., 0., 19., 21.], 4., Some("box"), 1, true)
        .unwrap();
    assert_ne!(&own[2..], &[20., 20.]);
}
