//! Taking things away: with a curve goes what belongs to it, an area goes alone, one undo step brings it all back.
use super::*;

/// The area under the second pulse of a train below a constant.
fn drawn(gpu: bool) -> (Scene, String, String, String) {
    let mut scene = look(1216., 800.);
    scene.gpu = gpu;
    let train = scene.formula("rect(t-0.5), T = 2", BLUE);
    let line = scene.formula("1.7", RED);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 2.1, 2.9, 0.1, 0.9)));
    scene.settle();
    scene.ed.sel.clear();
    scene.settle();
    let area = areas(&scene.ed)[0].id.clone();
    (scene, train, line, area)
}

fn at(scene: &Scene, p: [f64; 2]) -> Pos2 {
    let axes = chart_axes(&scene.ed, &scene.chart);
    let p = axes.page(p);
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    view.to_screen(p[0] as f32, p[1] as f32)
}

fn owners(scene: &mut Scene) -> Vec<String> {
    let axes = chart_axes(&scene.ed, &scene.chart);
    let rows = axes.geo().spec.legend.iter();
    rows.map(|r| r.owner.clone()).collect()
}

fn erase(scene: &mut Scene, mode: EraserMode, from: [f64; 2], to: [f64; 2]) {
    scene.ed.select_tool(Tool::Eraser);
    scene.ed.eraser_mode = mode;
    scene.ed.eraser_radius = 4.;
    let (a, b) = (at(scene, from), at(scene, to));
    scene.drag(a, b - a);
    scene.settle();
}

const MODES: [EraserMode; 3] = [EraserMode::Stroke, EraserMode::Standard, EraserMode::Pixel];

#[test]
fn erasing_inside_an_area_takes_the_area_and_leaves_the_curves() {
    for mode in MODES {
        let (mut scene, train, line, area) = drawn(false);
        let before = scene.ed.elements().to_vec();
        let (steps, curves) = (scene.ed.undo.len(), scene.curves());
        erase(&mut scene, mode, [2.3, 0.4], [2.6, 0.6]);
        assert!(areas(&scene.ed).is_empty(), "{mode:?}");
        assert_eq!(scene.curves(), curves, "{mode:?}");
        assert_eq!(
            owners(&mut scene),
            [train.clone(), line.clone()],
            "{mode:?}"
        );
        assert_eq!(scene.ed.undo.len(), steps + 1, "{mode:?}");
        scene.ed.do_undo();
        scene.settle();
        assert_eq!(scene.ed.elements(), before, "{mode:?}");
        assert_eq!(areas(&scene.ed)[0].id, area);
    }
}

#[test]
fn a_filled_curve_loses_only_its_filling() {
    for mode in MODES {
        let (mut scene, ..) = drawn(false);
        let area = areas(&scene.ed)[0].id.clone();
        scene.ed.sel = vec![area];
        scene.settle();
        scene.press("Alle Rechtecke");
        scene.settle();
        let filled = |scene: &Scene| signal::shade(&scene.curves()[0]) != Shade::None;
        assert!(filled(&scene));
        erase(&mut scene, mode, [2.4, 0.5], [2.5, 0.5]);
        assert!(!filled(&scene), "{mode:?}");
        assert_eq!(scene.curves().len(), 2, "{mode:?}");
        assert_eq!(owners(&mut scene).len(), 2, "{mode:?}");
        scene.ed.do_undo();
        scene.settle();
        assert!(filled(&scene), "{mode:?}");
    }
}

/// Every way to delete a curve: its area, its formula, the integral and the letters go in the same step.
#[test]
fn what_belongs_to_a_curve_goes_with_it_in_one_step() {
    for way in ["eraser", "bar", "key", "scratch"] {
        let (mut scene, train, line, _) = drawn(false);
        let before = scene.ed.elements().to_vec();
        let steps = scene.ed.undo.len();
        match way {
            // Over the top of the first pulse, clear of the area.
            "eraser" => erase(&mut scene, EraserMode::Stroke, [0.5, 1.15], [0.5, 0.9]),
            "scratch" => {
                scene.ed.scribble_erase = true;
                let axes = chart_axes(&scene.ed, &scene.chart);
                let corners: Vec<[f64; 2]> = (0..40)
                    .map(|i| {
                        let t = -0.95 + 6.8 * f64::from(i) / 39.;
                        axes.page([t, if i % 2 == 0 { -0.25 } else { 1.25 }])
                    })
                    .collect();
                let mut path = Vec::new();
                for w in corners.windows(2) {
                    path.extend((0..8).map(|i| {
                        let u = f64::from(i) / 8.;
                        [
                            w[0][0] + (w[1][0] - w[0][0]) * u,
                            w[0][1] + (w[1][1] - w[0][1]) * u,
                        ]
                    }));
                }
                let Element::Stroke(s) = super::super::tests::ink_through("ink", &path) else {
                    unreachable!()
                };
                (scene.ed).finish_live_stroke(s.p, kritzel_core::tip_gestures::TapResult::None);
            }
            _ => {
                scene.ed.sel = vec![train.clone()];
                scene.settle();
                if way == "bar" {
                    scene.ed.delete_sel();
                } else {
                    let key = |pressed| Event::Key {
                        key: egui::Key::Delete,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    };
                    // The app hands the keys on, not the editor's own window.
                    scene.whole = false;
                    scene.render(vec![key(true), key(false)], vec![]);
                    scene.whole = true;
                }
            }
        }
        scene.settle();
        let left = scene.curves();
        assert_eq!(left.len(), 1, "{way}: {left:?}");
        assert_eq!(left[0].id, line, "{way}");
        assert!(areas(&scene.ed).is_empty(), "{way}");
        assert_eq!(owners(&mut scene), std::slice::from_ref(&line), "{way}");
        assert_eq!(scene.ed.undo.len(), steps + 1, "{way}: one step");
        scene.ed.do_undo();
        scene.settle();
        assert_eq!(scene.ed.elements(), before, "{way}");
    }
}

#[test]
fn a_deleted_chart_leaves_nothing_behind() {
    let (mut scene, ..) = drawn(false);
    let before = scene.ed.elements().to_vec();
    scene.ed.sel = vec![scene.chart.clone()];
    scene.settle();
    scene.ed.delete_sel();
    scene.settle();
    assert_eq!(scene.ed.elements(), []);
    scene.ed.do_undo();
    scene.settle();
    assert_eq!(scene.ed.elements(), before);
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_removal() {
    let (mut scene, ..) = drawn(true);
    erase(&mut scene, EraserMode::Standard, [2.3, 0.4], [2.6, 0.6]);
    scene.shot("chart-100-flaeche-radiert");
    let (mut scene, ..) = drawn(true);
    erase(&mut scene, EraserMode::Stroke, [0.5, 1.15], [0.5, 0.9]);
    scene.shot("chart-101-kurve-radiert");
}
