//! The integral of a filled area is changed on its own row: a tap on the limits or on the integrand, or the pen.
use super::*;

/// A pulse train and a level in one chart, one pulse filled and selected.
fn filled(scene: &mut Scene) -> String {
    scene.formula("rect(t-0.5), T = 2", BLUE);
    scene.formula("1.7", RED);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 2.1, 2.9, 0.1, 0.9)));
    scene.ed.answer_chart(intent::Answer::Face);
    let area = areas(&scene.ed)[0].id.clone();
    scene.ed.sel = vec![area.clone()];
    scene.settle();
    area
}

/// A place on the row of the integral: 0 on its limits, 1 on what is integrated.
fn on_row(scene: &mut Scene, area: &str, part: usize) -> Pos2 {
    scene.settle();
    let spec = chart_spec(scene);
    let axes = chart_axes(&scene.ed, &scene.chart);
    let glyphs = scene.ed.diagram.glyphs.clone();
    let glyphs = glyphs.for_chart(&spec);
    let block = chart_legend::layout(axes.geo(), glyphs, true);
    let mut rows = block.rows.iter();
    let placed = rows.find(|r| spec.legend[r.row].owner == area).unwrap();
    let row = &spec.legend[placed.row];
    let parts = chart_legend::integral_parts(&row.text).unwrap();
    let [l, r] = chart_legend::part_span(glyphs, row, placed, &parts[part]);
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    let y = (placed.bounds.t + placed.bounds.b) / 2.;
    view.to_screen(((l + r) / 2.) as f32, y as f32)
}

fn typed(scene: &mut Scene, text: &str) {
    scene.ed.signal.entry.as_mut().unwrap().text = text.into();
    scene.settle();
    scene.press("✓");
}

fn integral(scene: &mut Scene) -> String {
    scene.settle();
    let rows = scene.formulas();
    (rows.into_iter().rfind(|t| t.contains('∫'))).expect("an integral")
}

#[test]
fn the_limits_and_the_integrand_are_changed_where_they_stand() {
    let mut scene = Scene::new(1280., 860.);
    let area = filled(&mut scene);
    assert_eq!(integral(&mut scene), "∫_{2}^{3} x₁ dt = 1");
    let undo = scene.ed.undo.len();
    // The integrand: the energy of the pulse in twice the height.
    let at = on_row(&mut scene, &area, 1);
    scene.tap(at);
    let entry = scene.ed.signal.entry.as_ref().unwrap();
    assert!(
        entry.kind == Field::Integrand && entry.text == "x₁",
        "{}",
        entry.text
    );
    scene.settle();
    scene.press("x₂");
    assert_eq!(scene.ed.signal.entry.as_ref().unwrap().text, "x₂");
    scene.press("²");
    scene.press("✓");
    assert_eq!(integral(&mut scene), "∫_{2}^{3} x₂² dt = 2,89");
    assert_eq!(scene.ed.undo.len(), undo + 1);
    // The limits, a tap further left; the integrand stays.
    let at = on_row(&mut scene, &area, 0);
    scene.tap(at);
    assert!(scene.ed.signal.entry.as_ref().unwrap().kind == Field::Limits);
    typed(&mut scene, "2 ; 2,5");
    assert_eq!(integral(&mut scene), "∫_{2}^{2,5} x₂² dt = 1,445");
    // A difference of two curves moves the filling between them.
    let at = on_row(&mut scene, &area, 1);
    scene.tap(at);
    typed(&mut scene, "x2 - x1");
    assert_eq!(integral(&mut scene), "∫_{2}^{2,5} (x₂ − x₁) dt = 0,35");
    let info = areas(&scene.ed)[0].extra["area"].clone();
    assert!(
        info.get("expr").is_none() && info["A"].as_f64().is_some_and(|a| (a - 0.35).abs() < 1e-6)
    );
    // Nonsense and a pole are refused with a word about it, and nothing changes.
    let before = scene.ed.elements().to_vec();
    for text in ["x2 +", "x7", "1/(t-2.2)^2"] {
        let at = on_row(&mut scene, &area, 1);
        scene.tap(at);
        typed(&mut scene, text);
        assert!(
            scene.ed.signal.entry.as_ref().is_some_and(|e| e.error),
            "{text}"
        );
        scene.ed.signal.entry = None;
        scene.ed.sel = vec![area.clone()];
    }
    assert_eq!(scene.ed.elements(), before);
    // Nothing typed: the area itself again, here between the curves.
    for _ in 0..3 {
        scene.ed.do_undo();
    }
    assert_eq!(integral(&mut scene), "∫_{2}^{3} x₁ dt = 1");
}

#[test]
fn the_pen_writes_a_new_integrand_over_the_old_one() {
    let mut scene = Scene::new(1280., 860.);
    let area = filled(&mut scene);
    scene.write_at(&area);
    // t², in place of x₁.
    for path in [
        &[[14., 12.], [14., 40.]][..],
        &[[6., 21.], [23., 21.]],
        &[
            [30., 10.],
            [33., 6.],
            [39., 6.],
            [41., 10.],
            [30., 21.],
            [42., 21.],
        ],
    ] {
        scene.write_path(path, Source::Stift, Phase::Up);
    }
    scene.await_ink();
    assert_eq!(integral(&mut scene), "∫_{2}^{3} t^2 dt = 6,333");
    assert_eq!(scene.ed.sel, vec![area.clone()]);
    // The pulse moves away by one: the area goes with it, the integrand stays.
    let id = scene.curves()[0].id.clone();
    scene.ed.sel = vec![id];
    scene.ed.change_signal(|s, _| Signal {
        t0: s.t0 + 0.5,
        ..s
    });
    assert_eq!(integral(&mut scene), "∫_{2,5}^{3,5} t^2 dt = 9,083");
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_integral_edit() {
    let mut scene = look(1216., 760.);
    let area = filled(&mut scene);
    scene.shot("chart-90-integral-gewaehlt");
    let at = on_row(&mut scene, &area, 1);
    scene.tap(at);
    scene.shot("chart-91-integral-tippen");
    typed(&mut scene, "x1^2 +");
    scene.shot("chart-92-integral-fehler");
    typed(&mut scene, "x1^2 + t/2");
    scene.shot("chart-93-integral-neu");
    let at = on_row(&mut scene, &area, 0);
    scene.tap(at);
    scene.shot("chart-94-grenzen-tippen");
    scene.ed.signal.entry = None;
    scene.write_at(&area);
    for path in [&[[14., 12.], [14., 40.]][..], &[[6., 21.], [23., 21.]]] {
        scene.write_path(path, Source::Stift, Phase::Up);
    }
    scene.snapshot = Some("chart-95-integral-schreiben");
    scene.render(vec![], vec![]);
}

#[test]
fn the_question_stands_under_the_chart_and_names_the_shape() {
    let mut scene = look(1216., 800.);
    scene.gpu = false;
    let pulses = scene.formula("rect(t-0.5), T = 2", BLUE);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 2.1, 2.9, 0.1, 0.9)));
    scene.settle();
    let strip = scene.ed.signal.strip.unwrap();
    let geo = axes.geo();
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    let bottom = view.to_screen(geo.x as f32, (geo.y + geo.h) as f32).y;
    let middle = view.to_screen(axes.page([2.5, 0.])[0] as f32, 0.).x;
    assert!(
        (0. ..34.).contains(&(strip.top() - bottom)),
        "{strip:?} under {bottom}"
    );
    assert!(
        (strip.center().x - middle).abs() < 2.,
        "{strip:?} at {middle}"
    );
    // One tap fills them all, one undo takes that back.
    scene.press("Alle Rechtecke");
    scene.settle();
    let shape = scene.curves()[0].clone();
    assert!(shape.id == pulses && signal::shade(&shape) != Shade::None);
    assert!(areas(&scene.ed).is_empty() && scene.ed.signal.strip.is_none());
    // A single pulse is filled already: nothing more to ask, only how it looks.
    let mut scene = Scene::new(1216., 800.);
    scene.formula("rect(t-0.5)", BLUE);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.1, 0.9, 0.1, 0.9)));
    scene.settle();
    for word in ["Alle Rechtecke", "Ganze Kurve", "Nur diese"] {
        assert!(!scene.labels.iter().any(|(l, _)| l == word), "{word}");
    }
    assert!(scene.labels.iter().any(|(l, _)| l == "Strich behalten"));
}

#[test]
fn a_tap_selects_an_area_and_it_stays_under_its_curve() {
    let mut scene = Scene::new(1216., 800.);
    let area = filled(&mut scene);
    let axes = chart_axes(&scene.ed, &scene.chart);
    let before = scene.ed.elements().to_vec();
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    let p = axes.page([2.5, 0.5]);
    let inside = view.to_screen(p[0] as f32, p[1] as f32);
    // First the whole, then the part; no dot is left (the tap helper checks that).
    scene.ed.sel.clear();
    scene.settle();
    scene.tap(inside);
    assert_eq!(scene.ed.sel, vec![scene.chart.clone()]);
    scene.tap(inside);
    assert_eq!(scene.ed.sel, vec![area.clone()]);
    assert_eq!(scene.ed.elements(), before);
    // No grips to pull it out of shape, no turning, and a drag does not take it off its curve.
    assert!(scene.ed.rot_handle().is_none());
    let shape = areas(&scene.ed)[0].clone();
    assert!(kritzel_core::object_touch::shape_grips(&shape).is_empty());
    assert!(
        !scene
            .ed
            .start_selection_drag(Source::Stift, p[0] as f32, p[1] as f32, view.zoom)
    );
    // Its bar changes the look and how far it goes.
    scene.settle();
    assert!(
        scene.ed.signal.strip.is_none(),
        "the bar says it, not a second strip"
    );
    scene.press("Alle Rechtecke");
    assert!(areas(&scene.ed).is_empty());
    scene.ed.do_undo();
    assert_eq!(areas(&scene.ed)[0].id, area);
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_question() {
    let mut scene = look(1216., 800.);
    scene.formula("rect(t-0.5), T = 2", BLUE);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 2.1, 2.9, 0.1, 0.9)));
    scene.shot("chart-96-frage-am-diagramm");
    scene.press("Alle Rechtecke");
    scene.shot("chart-97-alle-rechtecke");
    let mut scene = look(1216., 800.);
    filled(&mut scene);
    scene.shot("chart-98-flaeche-gewaehlt");
}

/// The formulas of a chart nobody works on: a tap anywhere among them selects the chart, no dot is left between rows.
#[test]
fn a_tap_between_the_formulas_selects_the_chart() {
    let mut scene = Scene::new(1216., 800.);
    filled(&mut scene);
    scene.ed.sel.clear();
    scene.settle();
    let (_, block) = &scene.ed.signal.blocks[0];
    let rows: Vec<geom::Bounds> = block.rows.iter().map(|r| r.bounds).collect();
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    let x = (rows[0].l + 4.) as f32;
    for pair in rows.windows(2) {
        scene.ed.sel.clear();
        scene.settle();
        let gap = ((pair[0].b + pair[1].t) * 0.5) as f32;
        // The tap helper checks that nothing is drawn.
        scene.tap(view.to_screen(x, gap));
        assert_eq!(scene.ed.sel, vec![scene.chart.clone()]);
    }
}

/// The letter of a flat area below the axis stands beside the axis numbers, not on them.
#[test]
fn area_letters_keep_clear_of_the_axis_numbers() {
    for height in [0.75, 1., 1.5] {
        let mut scene = Scene::new(1216., 800.);
        scene.formula(&format!("{height}*sin(pi*t/2)"), BLUE);
        let axes = chart_axes(&scene.ed, &scene.chart);
        for (from, to, sign) in [(0.6, 1.4, 1.), (2.6, 3.4, -1.)] {
            let hatching = zigzag(&axes, from, to, 0.05 * sign, 0.75 * height * sign);
            assert!(scene.ed.try_signal(&hatching), "{height} {from}");
        }
        scene.settle();
        let axes = chart_axes(&scene.ed, &scene.chart);
        let marks = axes.geo().spec.legend.iter().filter_map(|r| r.mark.clone());
        let below: Vec<[f64; 2]> = marks.map(|m| m.1).filter(|at| at[1] < 0.).collect();
        let [at] = below[..] else {
            panic!("{height}: {below:?}")
        };
        let ([x, y], [n, axis]) = (axes.page(at), axes.page([3., 0.]));
        let size = chart_legend::font_size(axes.geo());
        let aside = (x - n).abs() > size * 0.7;
        assert!(
            aside || y - axis > size * 1.3,
            "{height}: {at:?} size {size}"
        );
        assert!((2.1..3.9).contains(&at[0]), "{height}: {at:?}");
    }
}
