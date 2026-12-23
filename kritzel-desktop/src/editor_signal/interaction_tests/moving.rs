//! A curve with filled areas while it is dragged: every step in between is a clean picture too.
use super::*;

/// A pulse train under a constant, one pulse and the band between both filled.
fn drawn(gpu: bool) -> Scene {
    let mut scene = look(1216., 800.);
    scene.gpu = gpu;
    scene.formula("rect(t-0.5), T = 2", BLUE);
    scene.formula("1.7", RED);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 2.1, 2.9, 0.1, 0.9)));
    assert!(scene.ed.try_signal(&zigzag(&axes, 1.1, 1.9, 0.2, 1.5)));
    scene.settle();
    assert_eq!(areas(&scene.ed).len(), 2);
    scene
}

/// What is dragged from where to where (axis units).
const PULLS: [(&str, [f64; 2], [f64; 2]); 5] = [
    ("period-longer", [2., 0.5], [3.1, 0.5]),
    ("period-shorter", [2., 0.5], [1.3, 0.5]),
    ("wider", [1., 0.5], [1.7, 0.5]),
    ("higher", [0.5, 1.], [0.5, 1.5]),
    ("aside", [2.7, 1.], [3.3, 1.]),
];

/// Drags in ten small steps and calls `look` after each of them.
fn pull(scene: &mut Scene, from: [f64; 2], to: [f64; 2], look: &mut dyn FnMut(&mut Scene, usize)) {
    let train = scene.curves()[0].id.clone();
    scene.ed.sel = vec![train];
    scene.settle();
    let axes = chart_axes(&scene.ed, &scene.chart);
    let at = |u: f64| {
        let p = [0, 1].map(|i| from[i] + (to[i] - from[i]) * u);
        axes.page(p).map(|v| v as f32)
    };
    let [x, y] = at(0.);
    assert!(scene.ed.begin_signal_drag(Source::Stift, x, y));
    for i in 1..=10 {
        let [x, y] = at(f64::from(i) / 10.);
        scene.ed.move_signal_drag(Source::Stift, x, y);
        scene.settle();
        look(scene, i as usize);
    }
    let [x, y] = at(1.);
    scene.ed.finish_signal_drag(Source::Stift, x, y);
    scene.settle();
    look(scene, 11);
}

#[test]
fn a_dragged_pulse_train_stays_one_and_its_areas_stay_in_their_faces() {
    for (what, from, to) in PULLS {
        let mut scene = drawn(false);
        let before = scene.ed.elements().to_vec();
        let steps = scene.ed.undo.len();
        pull(&mut scene, from, to, &mut |scene, step| {
            let curve = scene.curves()[0].clone();
            let signal = Signal::of(&curve).unwrap();
            assert_eq!(signal.form, Form::Rect, "{what} {step}");
            assert!(
                signal.period.is_some_and(|t| t > signal.width),
                "{what} {step}"
            );
            let axes = chart_axes(&scene.ed, &scene.chart);
            let all = areas(&scene.ed);
            assert_eq!(all.len(), 2, "{what} {step}");
            for area in &all {
                let info = &area.extra["area"];
                let under = info["lo"].as_str() == Some("");
                // The outline of a face runs upright or level: no ramp, no corner cut off.
                let ring: Vec<[f64; 2]> = area.p.as_chunks::<2>().0.to_vec();
                for w in ring.windows(2) {
                    let (dx, dy) = ((w[1][0] - w[0][0]).abs(), (w[1][1] - w[0][1]).abs());
                    assert!(dx < 0.6 || dy < 0.6, "{what} {step}: {w:?}");
                }
                if under {
                    let (a, b) = (info["a"].as_f64().unwrap(), info["b"].as_f64().unwrap());
                    assert!(
                        (b - a - signal.width).abs() < 0.02,
                        "{what} {step}: {a}..{b}"
                    );
                    let size = info["A"].as_f64().unwrap();
                    let whole = signal.width * signal.height;
                    assert!((size - whole).abs() < 0.03, "{what} {step}: {size} {whole}");
                } else {
                    let (x0, x1) = axes.x_range();
                    assert_eq!(info["a"].as_f64().unwrap().round(), x0, "{what} {step}");
                    assert_eq!(info["b"].as_f64().unwrap().round(), x1, "{what} {step}");
                }
            }
        });
        assert_eq!(scene.ed.undo.len(), steps + 1, "{what}: one step");
        scene.ed.do_undo();
        scene.settle();
        assert_eq!(scene.ed.elements(), before, "{what}");
    }
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_moving() {
    const NAMES: [[&str; 2]; 5] = [
        ["chart-102-a", "chart-102-b"],
        ["chart-103-a", "chart-103-b"],
        ["chart-104-a", "chart-104-b"],
        ["chart-105-a", "chart-105-b"],
        ["chart-106-a", "chart-106-b"],
    ];
    for ((_, from, to), names) in PULLS.into_iter().zip(NAMES) {
        let mut scene = drawn(true);
        pull(&mut scene, from, to, &mut |scene, step| match step {
            4 => scene.shot(names[0]),
            10 => scene.shot(names[1]),
            _ => {}
        });
    }
}
