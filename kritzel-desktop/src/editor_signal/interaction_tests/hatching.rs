//! Hatchings as they are really drawn: coarse, flat, in several goes. Made-up strokes.
use super::*;

/// A pulse train under a constant: an open band above, closed pulses below.
fn band(gpu: bool) -> (Scene, Axes) {
    let mut scene = look(1216., 800.);
    scene.gpu = gpu;
    scene.formula("rect(t-0.5), T = 2", BLUE);
    scene.formula("1.7", RED);
    scene.ed.scribble_erase = true;
    let axes = chart_axes(&scene.ed, &scene.chart);
    (scene, axes)
}

/// Draws through the corners (axis units) as the pen does it, everything on lifting included.
fn draw(scene: &mut Scene, axes: &Axes, corners: &[[f64; 2]]) {
    let mut path = vec![axes.page(corners[0])];
    for w in corners.windows(2) {
        let (a, b) = (axes.page(w[0]), axes.page(w[1]));
        path.extend((1..=8).map(|i| {
            let u = f64::from(i) / 8.;
            [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]
        }));
    }
    let Element::Stroke(s) = super::super::tests::ink_through("ink", &path) else {
        unreachable!()
    };
    (scene.ed).finish_live_stroke(s.p, kritzel_core::tip_gestures::TapResult::None);
}

fn ink(scene: &Scene) -> usize {
    let strokes = |e: &&Element| matches!(e, Element::Stroke(_));
    scene.ed.elements().iter().filter(strokes).count()
}

fn faces(scene: &Scene) -> Vec<[f64; 2]> {
    (areas(&scene.ed).iter())
        .map(|a| ["a", "b"].map(|k| (a.extra["area"][k].as_f64().unwrap() * 10.).round() / 10.))
        .collect()
}

/// To and fro in one flat place of a wide band.
const FLAT: [[f64; 2]; 9] = [
    [3.15, 1.42],
    [3.75, 1.4],
    [3.12, 1.33],
    [3.8, 1.34],
    [3.2, 1.27],
    [3.7, 1.27],
    [3.15, 1.2],
    [3.72, 1.2],
    [4.0, 1.36],
];

/// A few coarse waves that move on to the right.
const COARSE: [[f64; 2]; 9] = [
    [1.0, 1.6],
    [1.02, 1.28],
    [1.28, 1.5],
    [1.25, 1.12],
    [1.52, 1.42],
    [1.5, 1.1],
    [1.8, 1.42],
    [1.78, 1.12],
    [2.1, 1.45],
];

/// A first loose go inside a pulse: too little on its own.
const LOOSE: [[f64; 2]; 6] = [
    [2.35, 0.68],
    [2.3, 0.45],
    [2.88, 0.5],
    [2.6, 0.32],
    [2.8, 0.3],
    [2.42, 0.22],
];

const DENSE: [[f64; 2]; 9] = [
    [2.35, 0.6],
    [2.55, 0.75],
    [2.36, 0.25],
    [2.62, 0.78],
    [2.42, 0.22],
    [2.68, 0.75],
    [2.5, 0.2],
    [2.72, 0.7],
    [2.6, 0.25],
];

#[test]
fn a_small_hatching_fills_its_wide_face() {
    for (name, corners) in [("flat", &FLAT), ("coarse", &COARSE)] {
        let (mut scene, axes) = band(false);
        scene.ed.zoom = 2.4;
        scene.ed.chart_cache();
        let page = scene.ed.elements().to_vec();
        draw(&mut scene, &axes, corners);
        assert_eq!((ink(&scene), faces(&scene)), (0, vec![[-1., 6.]]), "{name}");
        scene.ed.do_undo();
        assert_eq!((ink(&scene), faces(&scene)), (1, vec![]), "{name}");
        scene.ed.do_undo();
        scene.ed.chart_cache();
        assert_eq!(scene.ed.elements(), page, "{name}");
    }
}

#[test]
fn a_second_go_completes_the_hatching_instead_of_scratching_out_the_first() {
    let (mut scene, axes) = band(false);
    scene.ed.zoom = 1.6;
    draw(&mut scene, &axes, &LOOSE);
    assert_eq!((ink(&scene), faces(&scene).len()), (1, 0));
    draw(&mut scene, &axes, &DENSE);
    assert_eq!((ink(&scene), faces(&scene)), (0, vec![[2., 3.]]));
    // Undo gives both strokes back at once.
    scene.ed.do_undo();
    assert_eq!((ink(&scene), faces(&scene).len()), (2, 0));
    scene.ed.do_redo();
    // Hatched once more: still one area, not two on top of each other.
    draw(&mut scene, &axes, &DENSE);
    assert_eq!((ink(&scene), faces(&scene)), (0, vec![[2., 3.]]));

    // What has been standing there for a while is scratched out as before.
    let (mut scene, axes) = band(false);
    scene.ed.zoom = 1.6;
    draw(&mut scene, &axes, &LOOSE);
    scene.ed.signal.waiting.clear();
    draw(&mut scene, &axes, &DENSE);
    assert_eq!((ink(&scene), faces(&scene).len()), (0, 0));
}

#[test]
fn what_is_not_clear_stays_ink_and_one_tap_fills_the_face() {
    let (mut scene, axes) = band(false);
    scene.ed.zoom = 1.6;
    draw(&mut scene, &axes, &LOOSE);
    scene.settle();
    assert_eq!((ink(&scene), faces(&scene).len()), (1, 0));
    scene.press("Fläche ausmalen");
    assert_eq!((ink(&scene), faces(&scene)), (0, vec![[2., 3.]]));
    scene.ed.do_undo();
    assert_eq!((ink(&scene), faces(&scene).len()), (1, 0));
    // A letter of ordinary size is no question at all.
    let (mut scene, axes) = band(false);
    let [n, o] = [0.12, 0.25];
    let letter = [[0., 0.], [0., o], [n, 0.], [n, o]].map(|p| [2.4 + p[0], 0.4 + p[1]]);
    draw(&mut scene, &axes, &letter);
    scene.settle();
    assert!(ink(&scene) == 1 && scene.ed.signal.strip.is_none());
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_hatching() {
    let (mut scene, axes) = band(true);
    draw(&mut scene, &axes, &LOOSE);
    scene.shot("chart-99-flaeche-anbieten");
}
