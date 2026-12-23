use super::tests::{areas, chart_axes, editor_with_chart, formula_input, zigzag};

use super::*;
use crate::pen::{Phase, Sample};
use egui::{Event, PointerButton};

#[path = "interaction_tests/hatching.rs"]
mod hatching;
#[path = "interaction_tests/integral.rs"]
mod integral;
#[path = "interaction_tests/moving.rs"]
mod moving;
#[path = "interaction_tests/removal.rs"]
mod removal;

/// Textures of the frames so far. Only a picture needs them on the GPU, so the other tests run on machines without one
/// (the CI runners).
#[derive(Default)]
struct Textures(egui::TexturesDelta);

impl Drop for Textures {
    fn drop(&mut self) {
        self.0.clear();
    }
}

/// Send both native samples and the pointer events that operate egui controls.
/// A working button must not also draw, deselect, move a chart or pan behind it.
struct Scene {
    ed: Editor,
    ctx: egui::Context,
    theme: Theme,
    chart: String,
    size: egui::Vec2,
    frame: u32,
    labels: Vec<(String, Rect)>,
    icons: crate::icons::Icons,
    whole: bool,
    textures: Textures,
    snapshot: Option<&'static str>,
    /// Where [`Scene::write_path`] writes.
    origin: Pos2,
}

impl Scene {
    fn new(w: f32, h: f32) -> Self {
        let (mut ed, chart) = editor_with_chart();
        ed.chart_formulas = true;
        ed.selection_bar_top = true;
        ed.fit_pending = false;
        ed.zoom = 1.;
        ed.offset = vec2(8., 8.);
        ed.edit_chart(&chart, false, |s| {
            s.formulas = true;
            s.formulas_at = Some([18., 130.]);
        });
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        Self {
            ed,
            ctx,
            theme: Theme::LIGHT,
            chart,
            size: vec2(w, h),
            frame: 0,
            labels: vec![],
            icons: Default::default(),
            whole: false,
            textures: Textures::default(),
            snapshot: None,
            origin: Pos2::ZERO,
        }
    }

    fn render(&mut self, events: Vec<Event>, samples: Vec<Sample>) {
        let mut input = crate::qa_render::input(self.size.x, self.size.y, self.frame);
        self.frame += 1;
        input.events = events;
        let mut out = self.ctx.run_ui(input, |ui| {
            if self.whole {
                self.ed.editor_ui(
                    ui,
                    &self.theme,
                    &mut self.icons,
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                );
                return;
            }
            self.ed.shortcuts(ui.ctx());
            self.ed.canvas(
                ui,
                &self.theme,
                &PenFrame {
                    samples: samples.clone(),
                    near: false,
                },
                false,
                true,
            );
            self.ed.selection_bar_ui(ui, &self.theme);
        });
        self.textures
            .0
            .append(std::mem::take(&mut out.textures_delta));
        if let Some(name) = self.snapshot.take() {
            out.textures_delta = std::mem::take(&mut self.textures.0);
            crate::qa_render::save(&self.ctx, out, self.size.x, self.size.y, name);
            return;
        }
        self.labels.clear();
        fn visit(shape: &egui::Shape, clip: Rect, items: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| visit(s, clip, items)),
                egui::Shape::Text(t) => {
                    let r = Rect::from_min_size(t.pos, t.galley.size());
                    if clip.contains(r.center()) {
                        items.push((t.galley.text().to_owned(), r));
                    }
                }
                _ => {}
            }
        }
        for s in out.shapes {
            visit(&s.shape, s.clip_rect, &mut self.labels);
        }
    }

    fn settle(&mut self) {
        for _ in 0..5 {
            self.render(vec![], vec![]);
        }
    }

    /// The line that takes the pen for `target`: a curve, or the chart for a new one.
    fn line(&self, target: &str) -> Rect {
        let zones = &self.ed.signal.zones;
        let zone = zones.iter().find(|z| z.target == target);
        zone.expect("a line to write on").rect
    }

    /// Taps the empty line below the formulas.
    fn open_new_line(&mut self) {
        self.settle();
        let at = self.line(&self.chart.clone()).center();
        self.tap(at);
    }

    fn drag(&mut self, from: Pos2, delta: Vec2) {
        self.render(vec![Event::PointerMoved(from)], vec![]);
        for i in 0..=6 {
            let pos = from + delta * ((i as f32 / 5.).min(1.));
            let phase = match i {
                0 => Phase::Down,
                6 => Phase::Up,
                _ => Phase::Move,
            };
            let mut events = vec![Event::PointerMoved(pos)];
            if i == 0 || i == 6 {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: i == 0,
                    modifiers: Default::default(),
                });
            }
            self.render(
                events,
                vec![Sample {
                    pos,
                    src: Source::Stift,
                    phase,
                    time_ms: None,
                    captured_at: None,
                    pressure: 0.5,
                }],
            );
        }
        self.settle();
    }

    fn press(&mut self, label: &str) {
        self.settle();
        if label == "✓" {
            // Painted, not a label: the last key of the keypad.
            let at = self.ed.signal.check;
            return self.tap(at);
        }
        let pos = self
            .labels
            .iter()
            .rev()
            .find(|(key, r)| {
                key == label && self.ed.signal.pad.is_none_or(|p| p.contains(r.center()))
            })
            .unwrap_or_else(|| {
                panic!(
                    "Missing {label} in {:?}: {:?}",
                    self.size,
                    self.labels.iter().map(|(name, _)| name).collect::<Vec<_>>()
                )
            })
            .1
            .center();
        self.tap(pos);
    }

    fn tap(&mut self, pos: Pos2) {
        let strokes = |ed: &Editor| {
            let all = ed.elements().iter();
            all.filter(|e| matches!(e, Element::Stroke(_))).count()
        };
        let drawn = strokes(&self.ed);
        self.render(vec![Event::PointerMoved(pos)], vec![]);
        for pressed in [true, false] {
            self.render(
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
                vec![Sample {
                    pos,
                    src: Source::Stift,
                    phase: if pressed { Phase::Down } else { Phase::Up },
                    time_ms: None,
                    captured_at: None,
                    pressure: 0.5,
                }],
            );
        }
        assert!(self.ed.live.is_none());
        assert!(strokes(&self.ed) <= drawn, "a tap draws nothing");
    }
}

#[test]
fn intent_panel_add_constant_through_pen_keypad() {
    for (w, h) in [(1152., 800.), (640., 560.), (390., 720.)] {
        let mut scene = Scene::new(w, h);
        if w > 400. {
            scene.open_new_line();
        } else {
            // The formulas are outside the view: the button of the bar opens the line inside it.
            let chart = scene.chart.clone();
            scene
                .ed
                .type_formula(&chart, Field::Equation, String::new());
        }
        assert!(scene.ed.signal.entry.is_some(), "{w}×{h}");
        scene.press("5");
        assert_eq!(scene.ed.signal.entry.as_ref().unwrap().text, "5");
        scene.press("✓");
        assert!(scene.ed.signal.entry.is_none());
        let (_, signal, _) = scene.ed.selected_signal().unwrap();
        assert_eq!((signal.form, signal.base), (Form::Line, 5.));
    }
}

#[test]
fn intent_keypad_edits_the_selected_value_in_place() {
    let mut scene = Scene::new(1100., 740.);
    assert!(formula_input(&mut scene.ed, "2"));
    let id = scene.ed.sel[0].clone();
    scene.ed.enter_value(&id, Field::Equation, "2".into());
    scene.ed.signal.entry.as_mut().unwrap().panel = Some(scene.chart.clone());
    scene.press("5");
    assert_eq!(scene.ed.signal.entry.as_ref().unwrap().text, "5");
    scene.press("✓");
    let (_, signal, _) = scene.ed.selected_signal().unwrap();
    assert_eq!(signal.base, 5.);
}

#[test]
fn intent_inline_fill_choice_does_not_hit_the_canvas() {
    let mut scene = Scene::new(960., 680.);
    assert!(formula_input(&mut scene.ed, "1"));
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
    scene.press("Ganze Kurve");
    assert!(!scene.ed.chart_question_open());
    assert!(areas(&scene.ed).is_empty());
    assert_eq!(
        signal::shade(&scene.ed.chart_cache()[0].signals[0]),
        Shade::Solid
    );
}
#[test]
fn intent_keypad_leaves_the_graph_visible_when_the_side_is_free() {
    let mut scene = Scene::new(1216., 620.);
    scene.whole = true;
    scene.ed.selection_bar_top = false;
    assert!(formula_input(&mut scene.ed, "5"));
    let (shape, _, axes) = scene.ed.selected_signal().unwrap();
    scene.ed.enter_value(&shape.id, Field::Height, "5".into());
    scene.settle();
    let geo = axes.geo();
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    let graph = Rect::from_min_size(
        view.to_screen(geo.x as f32, geo.y as f32),
        vec2(geo.w as f32, geo.h as f32) * view.zoom,
    );
    let pad = scene.ed.signal.pad.unwrap();
    assert!(!pad.intersects(graph), "pad {pad:?} covers chart {graph:?}");
    scene.press("2");
    scene.press("✓");
    assert!(scene.ed.signal.entry.is_none());
}

#[test]
fn intent_panel_keyboard_fits_the_canvas_and_keeps_input_visible() {
    let mut scene = Scene::new(800., 600.);
    let id = scene.chart.clone();
    scene.ed.enter_value(&id, Field::Equation, String::new());
    scene.ed.signal.entry.as_mut().unwrap().panel = Some(id.clone());
    let mut failures = Vec::new();
    for (w, h) in [
        (320., 600.),
        (390., 720.),
        (512., 420.),
        (800., 410.),
        (1024., 530.),
        (1220., 850.),
    ] {
        for anchor in [0.12, 0.4, 0.66, 0.85] {
            scene.size = vec2(w, h);
            scene.ed.edit_chart(&id, false, |s| {
                s.formulas_at = Some([10., f64::from(h * anchor) - 80.])
            });
            scene.settle();
            let pad = scene.ed.signal.pad.unwrap();
            let field = scene.ed.signal.field.unwrap().1;
            let panel = scene.ed.signal.panels.last().unwrap().1;
            let canvas = scene.ed.canvas_rect.unwrap().expand(1.);
            if !Rect::from_min_size(Pos2::ZERO, scene.size).contains_rect(pad)
                || pad.intersects(canvas)
                || pad.intersects(field)
                || !canvas.contains_rect(panel)
            {
                failures.push(format!(
                    "{w}x{h}@{anchor} panel={panel:?} field={field:?} keypad={pad:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn intent_edit_formula_in_middle_and_correct_an_error() {
    let mut scene = Scene::new(1110., 780.);
    let id = scene.chart.clone();
    scene
        .ed
        .enter_value(&id, Field::Equation, "sin(π·t)".into());
    scene.ed.signal.entry.as_mut().unwrap().panel = Some(id.clone());
    scene.press("sin");
    scene.press("π");
    scene.press("·");
    scene.press("t");
    scene.press("✓");
    assert!(scene.ed.signal.entry.as_ref().is_some_and(|e| e.error));
    scene.press(")");
    assert_eq!(scene.ed.signal.entry.as_ref().unwrap().text, "sin(π·t)");
    use egui::text::CCursor;
    let (field, _, _) = scene.ed.signal.field.unwrap();
    let mut state = egui::text_edit::TextEditState::load(&scene.ctx, field).unwrap();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            CCursor::new(4),
            CCursor::new(5),
        )));
    state.store(&scene.ctx, field);
    scene.ctx.memory_mut(|m| m.request_focus(field));
    scene.press("2");
    assert_eq!(scene.ed.signal.entry.as_ref().unwrap().text, "sin(2·t)");
    scene.press("✓");
    assert!(scene.ed.signal.entry.is_none());
    assert_eq!(scene.ed.chart_cache()[0].signals.len(), 1);
}

/// Replay interactions across viewport sizes, both toolbars, zoom levels
/// and paper colors. Use the same seed to reproduce a layout failure.
#[test]
#[ignore = "exercises many full editor frames"]
fn chart_pen_layout_matrix() {
    let env = |key: &str, default: usize| {
        std::env::var(key)
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(default)
    };
    let start = env("KRITZEL_CHART_FIRST", 0);
    let count = env("KRITZEL_CHART_ROUNDS", 32);
    for seed in start..start.saturating_add(count) {
        run_layout(seed);
    }
}

#[test]
fn toolbar_and_page_strip_do_not_take_formula_taps() {
    // The floating toolbar covered Add in one layout. The strip received
    // a second tap through the digit 5. In a short view the selection bar covered Add.
    for seed in [5, 116, 1902] {
        run_layout(seed);
    }
}

fn run_layout(seed: usize) {
    use crate::theme::ThemeStyle;
    let mut v = seed as u64 + 1;
    let mut next = |n: u64| {
        v = v.wrapping_mul(6364136223846793005).wrapping_add(1);
        (v >> 23) % n
    };
    let width = 690. + next(1024) as f32;
    let height = 490. + next(700) as f32;
    let mut scene = Scene::new(width, height);
    scene.whole = true;
    scene.theme = ThemeStyle::ALL[seed % 4].theme((seed / 4) % 2 == 1);
    scene.theme.apply(&scene.ctx);
    scene.ed.one_note_layout = seed % 2 == 1;
    scene.ed.selection_bar_top = next(2) == 1;
    scene.ed.zoom = 0.45 + next(175) as f32 / 100.;
    let page = scene.ed.page_ref().id.clone();
    kritzel_core::page_template::set_paper(
        &mut scene.ed.file.meta,
        &page,
        Some(next(1 << 24) as u32),
    )
    .unwrap();
    let chart = scene.chart.clone();
    scene.ed.edit_chart(&chart, false, |s| {
        s.formulas_at = Some([next(240) as f64 - 60., next(330) as f64 - 65.]);
        s.formulas_size = Some(8. + next(280) as f64 / 10.);
        s.print = next(2) == 1;
    });
    scene.settle();
    eprintln!(
        "Case {seed} window {:?}, zoom {}, panel {:?}, bar {:?}",
        scene.size, scene.ed.zoom, scene.ed.signal.panels, scene.ed.sel_bar
    );
    let chart = scene.chart.clone();
    // Where a person sees the line: inside the canvas, not under a panel or the bar.
    let canvas = scene.ed.canvas_rect.unwrap().shrink(4.);
    let shown = (scene.ed.signal.zones.iter())
        .find(|z| z.target == chart)
        .map(|z| z.rect.intersect(canvas))
        .filter(|r| r.width() > 24. && r.height() > 12.)
        .and_then(|r| {
            let free = |p: &Pos2| {
                let whole = scene.ed.canvas_rect.unwrap();
                let pills = Editor::zoom_rect(whole).union(Editor::nav_rect(whole));
                (scene.ed.float_rects.iter().chain(&scene.ed.sel_bar))
                    .chain([&pills])
                    .all(|cover| !cover.expand(4.).contains(*p))
            };
            [0.5, 0.15, 0.85]
                .map(|u| pos2(r.left() + u * r.width(), r.center().y))
                .into_iter()
                .find(free)
        });
    if let Some(at) = shown {
        scene.tap(at);
    } else {
        // Out of the view: "Gleichung …" in the bar opens the line where it is seen.
        eprintln!("Case {seed}: line out of view");
        scene
            .ed
            .type_formula(&chart, Field::Equation, String::new());
    }
    assert!(scene.ed.signal.entry.is_some(), "Case {seed}: add blocked");
    scene.settle();
    let pad = scene.ed.signal.pad.unwrap();
    let field = scene.ed.signal.field.unwrap().1;
    assert!(
        !pad.intersects(field),
        "Case {seed}: keypad {pad:?} covers field {field:?}"
    );
    scene.press("5");
    assert_eq!(
        scene.ed.signal.entry.as_ref().unwrap().text,
        "5",
        "case {seed}"
    );
    scene.press("✓");
    let (shape, line, axes) = scene.ed.selected_signal().unwrap();
    assert_eq!((line.form, line.base), (Form::Line, 5.));
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.75, 1.5, 0.3, 4.)));
    scene.press("Ganze Kurve");
    assert!(!scene.ed.chart_question_open());
    assert_eq!(
        signal::shade(&scene.ed.chart_cache()[0].signals[0]),
        Shade::Solid
    );
    scene.ed.sel = vec![shape.id];
    scene.ed.delete_sel();
    assert!(scene.ed.chart_cache()[0].signals.is_empty());
    scene.ed.do_undo();
    assert_eq!(
        signal::shade(&scene.ed.chart_cache()[0].signals[0]),
        Shade::Solid
    );
}

#[test]
fn the_formulas_move_and_scale_with_their_grips_in_one_undo_step_each() {
    let mut scene = Scene::new(1300., 850.);
    assert!(formula_input(&mut scene.ed, "5"));
    scene.settle();
    let signals = scene.ed.chart_cache()[0].signals.clone();
    let start = chart_axes(&scene.ed, &scene.chart).geo().spec.clone();
    let undo = scene.ed.undo.len();
    let frame = scene.ed.signal.legend_frame.unwrap();
    scene.drag(frame.left_top(), vec2(90., 70.));
    let moved = scene.ed.signal.legend_frame.unwrap();
    assert!(
        (moved.min - frame.min - vec2(90., 70.)).length() < 1.5,
        "{frame:?} -> {moved:?}"
    );
    assert_eq!(scene.ed.undo.len(), undo + 1);
    scene.drag(moved.right_bottom(), vec2(130., 60.));
    let spec = chart_axes(&scene.ed, &scene.chart).geo().spec.clone();
    assert!(
        spec.formulas_size.unwrap() > 18.,
        "{:?}",
        spec.formulas_size
    );
    assert_eq!(scene.ed.undo.len(), undo + 2);
    let larger = scene.ed.signal.legend_frame.unwrap();
    assert!((larger.min - moved.min).length() < 8., "keeps its corner");
    scene.ed.do_undo();
    scene.ed.do_undo();
    assert_eq!(chart_axes(&scene.ed, &scene.chart).geo().spec, start);
    // Taken away and shown again they stand where they were.
    let chart = scene.chart.clone();
    scene.settle();
    let before = scene.ed.signal.legend_frame;
    scene.ed.set_formula_panel(&chart, false);
    scene.settle();
    assert!(scene.ed.signal.legend_frame.is_none());
    scene.ed.set_formula_panel(&chart, true);
    scene.settle();
    assert_eq!(scene.ed.signal.legend_frame, before);
    assert_eq!(scene.ed.chart_cache()[0].signals, signals);
}

impl Scene {
    /// Writes on the empty line (`new`) or on the selected formula. Paths are in screen points from its corner.
    fn write_path(&mut self, path: &[[f32; 2]], src: Source, end: Phase) {
        let origin = self.origin;
        let samples = path
            .iter()
            .enumerate()
            .map(|(i, [x, y])| Sample {
                src,
                phase: if i == 0 {
                    Phase::Down
                } else if i + 1 == path.len() {
                    end
                } else {
                    Phase::Move
                },
                pos: origin + vec2(*x, *y),
                time_ms: None,
                captured_at: None,
                pressure: 0.6,
            })
            .collect();
        self.render(vec![], samples);
    }

    fn write_at(&mut self, target: &str) {
        self.settle();
        let line = self.line(target);
        // Behind the name on the empty line, over the old formula otherwise.
        let name = if target == self.chart { 0.32 } else { 0. };
        self.origin = line.min + vec2(line.width() * name, 0.);
    }

    fn await_ink(&mut self) {
        for _ in 0..75 {
            self.render(vec![], vec![]);
            if self
                .ed
                .signal
                .writing
                .as_ref()
                .is_none_or(|d| d.finished_for_test())
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        panic!("ink job timed out")
    }
}

#[test]
fn ink_updates_one_signal_and_undo_restores_it() {
    for whole in [true, false] {
        let mut scene = Scene::new(1180., 840.);
        scene.whole = whole;
        scene.write_at(&scene.chart.clone());
        let before = scene.ed.undo.len();
        scene.write_path(&[[22., 15.], [23., 53.]], Source::Stift, Phase::Up);
        scene.await_ink();
        assert_eq!(scene.ed.undo.len(), before + 1);
        let (old, s, _) = scene.ed.selected_signal().unwrap();
        assert_eq!(s.base, 1.);
        scene.write_path(&[[41., 15.], [68., 51.]], Source::Stift, Phase::Up);
        scene.write_path(&[[69., 16.], [42., 50.]], Source::Stift, Phase::Up);
        scene.await_ink();
        let (new, s, _) = scene.ed.selected_signal().unwrap();
        assert_eq!(old.id, new.id);
        assert_eq!(s.form, Form::Equation);
        assert_eq!(signal::equation(&new), Some("1x"));
        assert_eq!(scene.ed.chart_cache()[0].signals.len(), 1);
        assert!(scene.ed.signal.pad.is_none());
        assert!(!scene.ed.chart_question_open());
        let last = scene.ed.elements().to_vec();
        scene.write_path(&[[80., 34.], [102., 34.]], Source::Stift, Phase::Up);
        scene.await_ink();
        assert_eq!(scene.ed.elements(), last);
        scene.ed.do_undo();
        scene.settle();
        assert_eq!(
            Signal::of(&scene.ed.chart_cache()[0].signals[0])
                .unwrap()
                .base,
            1.
        );
        assert!(scene.ed.signal.writing.is_none());
    }
}

#[test]
fn ink_cancellation_palm_and_stale_results_never_commit() {
    let mut scene = Scene::new(1100., 800.);
    scene.write_at(&scene.chart.clone());
    let before = scene.ed.elements().to_vec();
    let one = [[18., 14.], [18., 51.]];
    scene.write_path(&one, Source::Touch, Phase::Up);
    scene.settle();
    assert_eq!(scene.ed.elements(), before);
    scene.write_path(&one, Source::Stift, Phase::Cancel);
    scene.settle();
    assert_eq!(scene.ed.elements(), before);
    scene.write_path(&one, Source::Stift, Phase::Up);
    scene.ed.sel.clear();
    scene.settle();
    assert_eq!(scene.ed.elements(), before);
    assert!(scene.ed.signal.writing.is_none());
}

#[test]
fn ink_edits_a_filled_constant_in_place() {
    let mut scene = Scene::new(1200., 840.);
    assert!(formula_input(&mut scene.ed, "2"));
    let (old, _, axes) = scene.ed.selected_signal().unwrap();
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.4, 0.9, 0.3, 1.4)));
    scene
        .ed
        .answer_chart(intent::Answer::Shade(old.id.clone(), None));
    scene.write_at(&old.id);
    scene.write_path(&[[17., 3.], [18., 43.]], Source::Stift, Phase::Up);
    scene.await_ink();
    let (shape, s, ax) = scene.ed.selected_signal().unwrap();
    assert_eq!(old.id, shape.id);
    assert_eq!(signal::shade(&shape), Shade::Solid);
    assert_eq!(s.base, 1.);
    let (a, b) = ax.x_range();
    assert!((s.integral_area(&ax, Some(&shape), None).unwrap() - (b - a)).abs() < 1e-6);
    assert!(
        !scene
            .ed
            .elements()
            .iter()
            .any(|e| matches!(e, Element::Stroke(_)))
    );
}

#[test]
fn ink_chart_offer_uses_readable_labels_and_keeps_original_ink_until_choice() {
    let mut scene = Scene::new(1380., 870.);
    let axes = chart_axes(&scene.ed, &scene.chart);
    scene.whole = true;
    scene.ed.elements_mut().clear();
    scene.ed.sel.clear();
    scene.ed.invalidate_shapes();
    let wave = super::tests::hand_curve(
        &axes,
        |t| (t * std::f64::consts::PI).sin(),
        0.,
        4.,
        "wave",
        -1,
    );
    scene.ed.append_element(wave);
    assert!(scene.ed.after_sketch(0));
    scene.settle();
    // One question with a picture of every result, no second one.
    let find = |scene: &Scene, label: &str| {
        let found = scene.labels.iter().find(|(s, _)| s == label);
        found.unwrap_or_else(|| panic!("{label}")).1.center()
    };
    for reading in signal_domain::Reading::WAVE {
        let at = find(&scene, reading.label());
        // The question lies over the page: the page keeps its size.
        assert!(scene.ed.canvas_rect.unwrap().contains(at));
    }
    assert!(matches!(scene.ed.elements(), [Element::Stroke(_)]));
    let ink = scene.ed.elements().to_vec();
    scene.tap(find(&scene, "Sekunden"));
    scene.settle();
    let (_, sig, axes) = scene.ed.selected_signal().unwrap();
    assert_eq!(axes.geo().spec.x_name, "t/s");
    assert!((sig.period.unwrap() - 1.).abs() < 1e-6);
    // The others are still there: another tap changes the chart instead of adding one.
    scene.tap(find(&scene, "Folge x[k]"));
    scene.settle();
    let (shape, sig, axes) = scene.ed.selected_signal().unwrap();
    assert_eq!(sig.form, Form::Discrete);
    assert_eq!(Kind::of(&axes.geo().spec), Kind::Sequence);
    assert_eq!(kritzel_core::impulses::rule(&shape), Some("sin(π/4·k)"));
    scene.tap(find(&scene, "ohne Zahlen"));
    scene.settle();
    let spec = chart_axes(&scene.ed, scene.ed.elements()[0].id().unwrap());
    let spec = &spec.geo().spec;
    assert!(spec.hide_x_nums && spec.hide_y_nums && !spec.formulas);
    assert_eq!(scene.ed.elements().len(), 2);
    // One step back is the ink as drawn.
    scene.ed.do_undo();
    assert_eq!(scene.ed.elements(), ink);
    scene.settle();
    assert!(scene.ed.signal.strip.is_none());
}

/// A hand-drawn sine on an empty sheet: the offer, and what its tiles make of it.
#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_offer() {
    let mut scene = look(1216., 760.);
    let axes = chart_axes(&scene.ed, &scene.chart);
    scene.ed.elements_mut().clear();
    scene.ed.sel.clear();
    scene.ed.invalidate_shapes();
    let wave = super::tests::hand_curve(
        &axes,
        |t| 1.2 * (t * std::f64::consts::PI).sin(),
        0.,
        4.,
        "wave",
        i64::from(BLUE as i32),
    );
    scene.ed.append_element(wave);
    assert!(scene.ed.after_sketch(0));
    scene.shot("chart-70-angebot");
    for (i, reading) in signal_domain::Reading::WAVE.into_iter().enumerate() {
        // The time of the pictures runs on; here every tile is tapped in time.
        scene.ed.signal.offer.as_mut().unwrap().until = u64::MAX;
        scene.ed.accept_chart_offer(i as u64, reading);
        scene.ed.signal.offer.as_mut().unwrap().until = u64::MAX;
        scene.shot(
            [
                "chart-71-sekunden",
                "chart-72-winkel",
                "chart-73-netz",
                "chart-74-funktion",
                "chart-75-folge",
                "chart-76-ohne-zahlen",
            ][i],
        );
    }
}

/// The tiles on a phone and on a narrow split screen: nothing cut off, every tile in reach.
#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_narrow_offer() {
    for (name, taken, w) in [
        ("chart-77-telefon", "chart-77-telefon-gewaehlt", 416.),
        ("chart-78-geteilt", "chart-78-geteilt-gewaehlt", 640.),
    ] {
        let mut scene = look(w, 780.);
        let axes = chart_axes(&scene.ed, &scene.chart);
        scene.ed.elements_mut().clear();
        scene.ed.sel.clear();
        scene.ed.invalidate_shapes();
        scene.ed.append_element(super::tests::hand_curve(
            &axes,
            |t| 1.2 * (t * std::f64::consts::PI).sin(),
            0.,
            4.,
            "wave",
            i64::from(BLUE as i32),
        ));
        assert!(scene.ed.after_sketch(0));
        scene.shot(name);
        scene.ed.signal.offer.as_mut().unwrap().until = u64::MAX;
        let first = signal_domain::Reading::WAVE[0];
        scene.ed.accept_chart_offer(0, first);
        scene.ed.signal.offer.as_mut().unwrap().until = u64::MAX;
        scene.shot(taken);
    }
}

#[test]
fn the_formulas_lie_on_the_page_and_scale_with_it() {
    let mut scene = Scene::new(1380., 920.);
    assert!(formula_input(&mut scene.ed, "sin(π·t)"));
    scene.settle();
    let before = scene.ed.elements().to_vec();
    let block = scene.ed.signal.blocks[0].1.clone();
    for zoom in [1.75, 3., 0.45, 1.] {
        scene.ed.zoom = zoom;
        scene.settle();
        let row = block.rows[0].bounds;
        let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
        let at = view.to_screen(row.l as f32, row.t as f32);
        let frame = scene.ed.signal.legend_frame.unwrap();
        assert!(
            (frame.left() - at.x).abs() < 14.,
            "{zoom}: {frame:?} {at:?}"
        );
        assert!((frame.top() - at.y).abs() < 14., "{zoom}: {frame:?} {at:?}");
        assert!(frame.width() >= (row.r - row.l) as f32 * zoom);
    }
    assert_eq!(scene.ed.elements(), before, "zooming changes nothing");
}

#[test]
fn the_duration_is_typed_on_the_bracket_and_is_undoable() {
    let mut scene = Scene::new(1250., 880.);
    scene.whole = true;
    scene
        .ed
        .change_coordinate_system(|s, _| s.study.bracket = Some([1., 3.]));
    let bracket = |scene: &Scene| chart_axes(&scene.ed, &scene.chart).geo().spec.study.bracket;
    let chart = scene.chart.clone();
    assert!(scene.ed.edit_bracket(chart.clone()));
    scene.settle();
    let field = scene.ed.signal.field.unwrap().1;
    let handles = chart_axes(&scene.ed, &chart);
    let [x, y] = handles.page([2., handles.geo().spec.bracket_handles().unwrap()[0][1]]);
    let view = scene.ed.view(scene.ed.canvas_rect.unwrap());
    assert!(
        (field.center() - view.to_screen(x as f32, y as f32)).length() < 90.,
        "stands at the bracket"
    );
    for wrong in ["0", "99"] {
        scene.ed.signal.entry.as_mut().unwrap().text = wrong.into();
        scene.ed.submit_entry();
        assert!(scene.ed.signal.entry.as_ref().unwrap().error);
        assert_eq!(bracket(&scene), Some([1., 3.]));
    }
    scene.ed.signal.entry.as_mut().unwrap().text = "1".into();
    scene.ed.submit_entry();
    assert!(scene.ed.signal.entry.is_none());
    assert_eq!(bracket(&scene), Some([1., 2.]));
    scene.ed.do_undo();
    assert_eq!(bracket(&scene), Some([1., 3.]));
}

/// Repeatable chance.
struct Dice(u64);

impl Dice {
    fn within(&mut self, a: f64, b: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        a + (b - a) * ((self.0 >> 11) as f64 / (1u64 << 53) as f64)
    }
}

/// The lines with which people hatch the face `inside` (axis units, `t` from–to): parallel at some angle, not quite
/// reaching or overshooting the edge.
fn hatch_lines(
    axes: &Axes,
    dice: &mut Dice,
    angle: f64,
    step: f64,
    [t0, t1]: [f64; 2],
    inside: &dyn Fn(f64, f64) -> bool,
) -> Vec<[[f64; 2]; 2]> {
    let (y0, y1) = axes.y_range();
    let mut cells = Vec::new();
    for i in 0..60 {
        for j in 0..60 {
            let t = t0 + (t1 - t0) * (f64::from(i) + 0.5) / 60.;
            let y = y0 + (y1 - y0) * (f64::from(j) + 0.5) / 60.;
            if inside(t, y) {
                cells.push(axes.page([t, y]));
            }
        }
    }
    let angle = angle.to_radians();
    let (along, across) = ([angle.cos(), -angle.sin()], [angle.sin(), angle.cos()]);
    let dot = |p: &[f64; 2], d: [f64; 2]| p[0] * d[0] + p[1] * d[1];
    let span = |v: Vec<f64>| {
        v.into_iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    };
    let (lo, hi) = span(cells.iter().map(|p| dot(p, across)).collect());
    let mut lines = Vec::new();
    let mut at = lo + step * 0.7;
    while at < hi - step * 0.3 {
        let (a, b) = span(
            (cells.iter())
                .filter(|p| (dot(p, across) - at).abs() < 3.5)
                .map(|p| dot(p, along))
                .collect(),
        );
        let (a, b) = (a + dice.within(-3., 7.), b + dice.within(-7., 3.));
        if b - a >= 4. {
            lines.push(
                [a, b].map(|v| [at * across[0] + v * along[0], at * across[1] + v * along[1]]),
            );
        }
        at += step * dice.within(0.8, 1.2);
    }
    lines
}

/// A stroke through the corners with a slightly unsteady hand, `bulge` px round on the way.
fn by_hand(axes: &Axes, dice: &mut Dice, id: &str, corners: &[[f64; 2]], bulge: f64) -> Element {
    let mut path: Vec<f64> = Vec::new();
    for w in corners.windows(2) {
        let n = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / 3.)
            .ceil()
            .max(2.) as usize;
        for i in 0..=n {
            let u = i as f64 / n as f64;
            path.extend([
                w[0][0]
                    + (w[1][0] - w[0][0]) * u
                    + (u * std::f64::consts::PI).sin() * bulge
                    + dice.within(-0.5, 0.5),
                w[0][1] + (w[1][1] - w[0][1]) * u + dice.within(-0.5, 0.5),
                0.5,
            ]);
        }
    }
    let mut e = zigzag(axes, 0., 1., 0., 1.);
    if let Element::Stroke(s) = &mut e {
        s.id = id.into();
        s.p = path;
    }
    e
}

/// The strokes of a hatching: one zigzag, one in loops, or each line on its own.
fn hatch_strokes(
    axes: &Axes,
    dice: &mut Dice,
    way: &str,
    span: [f64; 2],
    inside: &dyn Fn(f64, f64) -> bool,
) -> Vec<Element> {
    let angle = if way == "lines" {
        dice.within(30., 75.)
    } else {
        dice.within(30., 100.)
    };
    let step = dice.within(5., 11.);
    let lines = hatch_lines(axes, dice, angle, step, span, inside);
    if way == "lines" {
        return (lines.iter().enumerate())
            .map(|(i, l)| by_hand(axes, dice, &format!("line{i}"), l, 0.))
            .collect();
    }
    let corners: Vec<[f64; 2]> = (lines.iter().enumerate())
        .flat_map(|(i, &[a, b])| if i % 2 == 0 { [a, b] } else { [b, a] })
        .collect();
    let bulge = if way == "loops" { step * 0.6 } else { 0. };
    vec![by_hand(axes, dice, "ink", &corners, bulge)]
}

#[test]
fn letters_beside_a_curve_are_not_a_hatching() {
    let letters: [(&str, &[&[[f64; 2]]]); 9] = [
        // Joined writing: "mmm" and a flat "www".
        (
            "mmm",
            &[&[
                [0., 14.],
                [2., 0.],
                [5., 14.],
                [9., 0.],
                [12., 14.],
                [16., 0.],
                [19., 14.],
                [23., 0.],
                [26., 14.],
                [30., 0.],
                [33., 14.],
            ]],
        ),
        (
            "www",
            &[&[
                [0., 0.],
                [5., 10.],
                [10., 0.],
                [15., 10.],
                [20., 0.],
                [25., 10.],
                [30., 0.],
                [35., 10.],
                [40., 0.],
            ]],
        ),
        ("N", &[&[[0., 20.], [0., 0.], [12., 20.], [12., 0.]]]),
        ("Z", &[&[[0., 0.], [13., 0.], [0., 20.], [13., 20.]]]),
        (
            "M",
            &[&[[0., 20.], [2., 0.], [8., 14.], [14., 0.], [16., 20.]]],
        ),
        ("x", &[&[[0., 0.], [12., 14.]], &[[12., 0.], [0., 14.]]]),
        ("//", &[&[[0., 20.], [9., 0.]], &[[8., 20.], [17., 0.]]]),
        ("V", &[&[[0., 0.], [7., 20.], [14., 0.]]]),
        (
            "k",
            &[&[[0., 0.], [0., 22.]], &[[10., 8.], [1., 15.], [11., 22.]]],
        ),
    ];
    let mut scene = Scene::new(1216., 760.);
    scene.ed.sel = vec![scene.chart.clone()];
    assert!(formula_input(&mut scene.ed, "tri((t-3)/2)*2"));
    let axes = chart_axes(&scene.ed, &scene.chart);
    let clean = scene.ed.elements().to_vec();
    for (name, strokes) in letters {
        for at in [[2.6, 1.2], [3., 0.8], [0.3, 1.5], [4.6, 1.8]] {
            let o = axes.page(at);
            for path in strokes {
                let mut mark = zigzag(&axes, 0., 1., 0., 1.);
                if let Element::Stroke(s) = &mut mark {
                    s.p = (path.windows(2))
                        .flat_map(|w| {
                            (0..8).flat_map(move |i| {
                                let u = f64::from(i) / 7.;
                                [
                                    o[0] + w[0][0] + u * (w[1][0] - w[0][0]),
                                    o[1] + w[0][1] + u * (w[1][1] - w[0][1]),
                                    0.5,
                                ]
                            })
                        })
                        .collect();
                }
                assert!(!scene.ed.try_signal(&mark), "{name} at {at:?}");
                scene.ed.append_element(mark);
            }
            *scene.ed.elements_mut() = clean.clone();
            scene.ed.invalidate_shapes();
        }
    }
}

#[test]
fn a_scribble_fills_the_face_it_was_drawn_in() {
    let wave = |t: f64| 1.5 * (std::f64::consts::PI * t).sin();
    type Face = Box<dyn Fn(f64, f64) -> bool>;
    let cases: Vec<(&str, Vec<&str>, [f64; 2], Face)> = vec![
        (
            "first arch",
            vec!["1.5*sin(pi*t)"],
            [0., 1.],
            Box::new(move |t, y| y > 0. && y < wave(t)),
        ),
        (
            "arch below the axis",
            vec!["1.5*sin(pi*t)"],
            [1., 2.],
            Box::new(move |t, y| y < 0. && y > wave(t)),
        ),
        (
            "between wave and constant",
            vec!["1.5*sin(pi*t)", "0.5"],
            [0.1081, 0.8919],
            Box::new(move |t, y| y > 0.5 && y < wave(t)),
        ),
        (
            "below both",
            vec!["1.5*sin(pi*t)", "0.5"],
            [0., 1.],
            Box::new(move |t, y| y > 0. && y < wave(t).min(0.5)),
        ),
        (
            "under a triangle",
            vec!["tri((t-3)/2)*2"],
            [1., 5.],
            Box::new(|t, y| y > 0. && y < 2. - (t - 3.).abs()),
        ),
    ];
    let mut report = String::new();
    let mut bad = 0;
    for (name, formulas, [t0, t1], inside) in &cases {
        let mut scene = Scene::new(1216., 760.);
        for f in formulas {
            scene.ed.sel = vec![scene.chart.clone()];
            assert!(formula_input(&mut scene.ed, f), "{f}");
        }
        let axes = chart_axes(&scene.ed, &scene.chart);
        let clean = scene.ed.elements().to_vec();
        for way in ["zigzag", "loops", "lines"] {
            let (mut right, mut other, mut ink) = (0, 0, 0);
            for seed in 1..=60u64 {
                let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                // What is not taken stays on the page like any ink.
                let mut taken = false;
                for mark in hatch_strokes(&axes, &mut dice, way, [*t0, *t1], inside) {
                    let now = scene.ed.try_signal(&mark);
                    taken |= now;
                    if !now {
                        scene.ed.append_element(mark);
                    }
                }
                let left = (scene.ed.elements().iter())
                    .filter(|e| matches!(e, Element::Stroke(_)))
                    .count();
                if taken && left > 0 {
                    println!("  {name} {way} {seed}: {left} strokes left over");
                    other += 1;
                } else if !taken {
                    println!("  {name} {way} {seed}: ink {left}");
                    ink += 1;
                } else if let [a] = areas(&scene.ed).as_slice() {
                    let info = &a.extra["area"];
                    let (a, b) = (info["a"].as_f64().unwrap(), info["b"].as_f64().unwrap());
                    if (a - t0).abs() < 0.12 && (b - t1).abs() < 0.12 {
                        right += 1;
                    } else {
                        println!("  {name} {way} {seed}: {info}");
                        other += 1;
                    }
                } else {
                    let forms: Vec<_> = (scene.ed.elements().iter())
                        .filter_map(|e| match e {
                            Element::Shape(s) => Signal::of(s).map(|g| (g, signal::shade(s))),
                            _ => None,
                        })
                        .collect();
                    println!("  {name} {way} {seed}: {forms:?}");
                    other += 1;
                }
                *scene.ed.elements_mut() = clean.clone();
                scene.ed.signal.question = None;
                scene.ed.invalidate_shapes();
            }
            report += &format!("{name} ({way}): right {right}, other {other}, ink {ink}\n");
            bad += other + ink;
        }
    }
    println!("{report}");
    // 900 hatchings; what is not certain stays ink.
    assert!(bad <= 36, "{bad}\n{report}");
}

/// Time from lifting the pen in a chart to the finished page, in ms: recognition, filled face and formulas.
#[test]
#[ignore = "benchmark, run with --release -- --ignored --nocapture"]
fn chart_lift_bench() {
    let wave = |t: f64| 1.5 * (std::f64::consts::PI * t).sin();
    let mut scene = Scene::new(1216., 760.);
    for f in ["1.5*sin(pi*t)", "0.5", "0.25*t+0.2"] {
        scene.ed.sel = vec![scene.chart.clone()];
        assert!(formula_input(&mut scene.ed, f), "{f}");
    }
    let axes = chart_axes(&scene.ed, &scene.chart);
    let clean = scene.ed.elements().to_vec();
    let o = axes.page([2.6, 1.8]);
    let word: Vec<[f64; 2]> = (0..12)
        .map(|i| [o[0] + 3. * f64::from(i), o[1] + 12. * f64::from(i % 2)])
        .collect();
    for way in ["zigzag", "lines", "line", "word"] {
        let mut ms = Vec::new();
        for seed in 1..=150u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let strokes = match way {
                "line" => vec![by_hand(
                    &axes,
                    &mut dice,
                    "ink",
                    &[axes.page([-0.8, -1.2]), axes.page([5.5, 1.1])],
                    0.,
                )],
                "word" => vec![by_hand(&axes, &mut dice, "ink", &word, 0.)],
                _ => hatch_strokes(&axes, &mut dice, way, [0.2, 0.8], &|t, y| {
                    y > 0.5 && y < wave(t)
                }),
            };
            for mark in strokes {
                let start = std::time::Instant::now();
                if !scene.ed.try_signal(&mark) {
                    scene.ed.append_element(mark);
                }
                scene.ed.chart_cache();
                ms.push(start.elapsed().as_secs_f64() * 1000.);
            }
            *scene.ed.elements_mut() = clean.clone();
            scene.ed.signal.question = None;
            scene.ed.invalidate_shapes();
            scene.ed.chart_cache();
        }
        ms.sort_by(f64::total_cmp);
        let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
        println!(
            "chart lift {way:7} n {:4}  p50 {:.3}  p99 {:.3}  max {:.3} ms",
            ms.len(),
            at(0.5),
            at(0.99),
            at(1.)
        );
    }
    // One frame of dragging a chart by its corner, on a page full of handwriting.
    let mut scene = resized_scene();
    let mut dice = Dice(5);
    for i in 0..3000 {
        let o = [f64::from(i % 60) * 9., 400. + f64::from(i / 60) * 8.];
        let word: Vec<[f64; 2]> = word
            .iter()
            .map(|p| [p[0] - word[0][0] + o[0], o[1]])
            .collect();
        let mark = by_hand(&axes, &mut dice, &format!("w{i}"), &word, 0.);
        scene.ed.elements_mut().push(mark);
    }
    scene.hold_corner(vec2(50., 40.));
    let tf = scene.ed.selection_preview().unwrap();
    let start = std::time::Instant::now();
    for _ in 0..200 {
        std::hint::black_box(scene.ed.live_charts(tf));
    }
    let ms = start.elapsed().as_secs_f64() * 1000. / 200.;
    println!("chart resize, per frame  {ms:.3} ms");
}

#[test]
fn undo_after_hatching_gives_the_own_strokes_back() {
    let mut scene = Scene::new(1216., 760.);
    scene.ed.sel = vec![scene.chart.clone()];
    assert!(formula_input(&mut scene.ed, "tri((t-3)/2)*2"));
    let axes = chart_axes(&scene.ed, &scene.chart);
    let ink = |ed: &Editor| {
        (ed.elements().iter())
            .filter_map(|e| match e {
                Element::Stroke(s) => Some(s.id.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut dice = Dice(77);
    let mut drawn = Vec::new();
    for i in 0..3 {
        let x = 2.5 + 0.2 * f64::from(i);
        let line = by_hand(
            &axes,
            &mut dice,
            &format!("own{i}"),
            &[axes.page([x, 0.1]), axes.page([x + 0.6, 1.2])],
            0.,
        );
        drawn.push(format!("own{i}"));
        if !scene.ed.try_signal(&line) {
            scene.ed.snapshot();
            scene.ed.append_element(line);
        }
    }
    assert_eq!(areas(&scene.ed).len(), 1);
    assert!(ink(&scene.ed).is_empty());
    scene.ed.do_undo();
    assert_eq!(areas(&scene.ed).len(), 0);
    assert_eq!(ink(&scene.ed), drawn, "the first undo returns every stroke");
    scene.ed.do_undo();
    assert_eq!(
        ink(&scene.ed),
        drawn[..2],
        "the second one removes the last"
    );
}

/// Pictures of the whole editor to judge by eye (`target/onenote-qa/chart-*.png`), one test per group so they run side
/// by side: `cargo test -p kritzel-desktop --lib chart_look -- --ignored`.
fn look(w: f32, h: f32) -> Scene {
    let mut scene = Scene::new(w, h);
    scene.whole = true;
    scene.ed.selection_bar_top = false;
    scene.ed.zoom = 1.25;
    scene.ed.offset = vec2(230., 60.);
    let chart = scene.chart.clone();
    scene.ed.edit_chart(&chart, false, |s| s.formulas_at = None);
    scene
}

impl Scene {
    fn shot(&mut self, name: &'static str) {
        self.settle();
        self.snapshot = Some(name);
        self.render(vec![], vec![]);
    }

    fn formula(&mut self, text: &str, color: u32) -> String {
        self.ed.sel = vec![self.chart.clone()];
        assert!(formula_input(&mut self.ed, text), "{text}");
        let id = self.ed.sel[0].clone();
        for e in self.ed.elements_mut() {
            if let Element::Shape(s) = e
                && s.id == id
            {
                s.c = i64::from(color as i32);
            }
        }
        self.ed.invalidate_shapes();
        id
    }

    fn paper(&mut self, color: u32) {
        let page = self.ed.page_ref().id.clone();
        kritzel_core::page_template::set_paper(&mut self.ed.file.meta, &page, Some(color)).unwrap();
    }
}

#[test]
fn an_export_writes_the_formulas_of_a_page_nobody_opened() {
    let mut scene = Scene::new(1216., 760.);
    scene.formula("1.5*sin(pi*t)", BLUE);
    // As saved by an older version: formulas on, nothing written yet.
    for e in scene.ed.elements_mut() {
        if let Element::Diagram(d) = e {
            d.s.shift_remove("fpr");
        }
    }
    let copy = scene.ed.export_copy(&[0], &Default::default());
    let rows = (copy.pages.values().flat_map(|p| &p.elements)).find_map(|e| match e {
        Element::Diagram(d) => Some(diagram::Spec::from_map(&d.s).legend.len()),
        _ => None,
    });
    assert_eq!(rows, Some(1));
}

#[test]
fn a_typed_wave_keeps_the_numbers_of_the_axes_readable() {
    let mut scene = Scene::new(1216., 760.);
    for text in ["0.25*t+0.2", "1.5*sin(pi*t)"] {
        scene.ed.sel = vec![scene.chart.clone()];
        assert!(formula_input(&mut scene.ed, text));
        scene.settle();
    }
    let spec = scene.ed.chart_cache()[0].axes.geo().spec.clone();
    assert_eq!((spec.y.min, spec.y.max), (-2., 2.));
    for v in 1..=5 {
        let by = spec.nudge(true, f64::from(v));
        let side = if v % 2 == 1 { -1. } else { 1. };
        assert!(by[0] * side > 0., "{v}: {:?}", spec.nudged);
    }
}

const BLUE: u32 = 0xFF1F_5FBF;
const RED: u32 = 0xFFC6_2828;

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_selected() {
    let mut scene = look(1216., 760.);
    let sine = scene.formula("1.5*sin(pi*t)", BLUE);
    scene.formula("0.25*t+0.2", RED);
    let axes = chart_axes(&scene.ed, &scene.chart);
    scene.ed.sel = vec![sine.clone()];
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.1, 1.1)));
    scene.ed.answer_chart(intent::Answer::Face);
    scene.ed.sel.clear();
    scene.shot("chart-1-hand");
    scene.ed.sel = vec![scene.chart.clone()];
    scene.shot("chart-2-hand-gewaehlt");
    let chart = scene.chart.clone();
    scene.ed.set_chart_print(&chart, true);
    scene.shot("chart-3-druck-gewaehlt");
    scene.ed.sel.clear();
    scene.shot("chart-4-druck");
    scene.ed.sel = vec![sine];
    scene.shot("chart-5-kurve-gewaehlt");
}

/// The recording of 2026-12-22: a chart with a filled sine dragged by its corner, bigger, flatter and narrower. Every
/// frame of the drag shows what letting go there leaves.
#[test]
fn resizing_a_filled_chart_shows_its_result_all_the_time() {
    let mut scene = resized_scene();
    let chart = scene.chart.clone();
    for (dx, dy) in [(60., 50.), (-90., -60.), (120., -70.), (-60., 110.)] {
        scene.ed.sel = vec![chart.clone()];
        scene.settle();
        let before = scene.ed.elements().to_vec();
        let live = scene.hold_corner(vec2(dx, dy));
        assert!(live.len() >= 2, "the chart and its curve");
        let b = scene.ed.sel_bounds().expect("a selected chart");
        assert!((scene.ed).finish_sel_scale(b.r as f32 + dx, b.b as f32 + dy));
        let after = scene.ed.elements().to_vec();
        assert_ne!(before, after);
        for e in &live {
            let done = after.iter().find(|a| a.id() == e.id()).unwrap();
            match (e, done) {
                (Element::Shape(a), Element::Shape(b)) => assert_eq!(a, b, "{dx} {dy}"),
                (Element::Diagram(a), Element::Diagram(b)) => {
                    assert_eq!((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h));
                }
                _ => unreachable!(),
            }
        }
        // The numbers do not hop when the pen lifts.
        scene.settle();
        let nudged = |list: &[Element]| {
            list.iter().find_map(|e| match e {
                Element::Diagram(d) if d.id == chart => Some(Spec::from_map(&d.s).nudged),
                _ => None,
            })
        };
        assert_eq!(nudged(&live), nudged(scene.ed.elements()));
    }
}

/// A chart with a sine filled over its whole length, selected as in the recording.
fn resized_scene() -> Scene {
    let mut scene = look(1216., 760.);
    let sine = scene.formula("sin(pi*t)", BLUE);
    scene.formula("1.75", RED);
    let axes = chart_axes(&scene.ed, &scene.chart);
    scene.ed.sel = vec![sine.clone()];
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.1, 0.8)));
    scene.ed.answer_chart(intent::Answer::Shade(sine, None));
    scene.ed.sel = vec![scene.chart.clone()];
    scene.settle();
    scene
}

impl Scene {
    /// Takes the corner of the chart and holds it `by` page points away. The elements as they are drawn meanwhile.
    fn hold_corner(&mut self, by: egui::Vec2) -> Vec<Element> {
        let b = self.ed.sel_bounds().expect("a selected chart");
        let (x, y) = (b.r as f32, b.b as f32);
        assert!(
            self.ed
                .start_chart_resize(x, y, false, (CHART_MIN_W, CHART_MIN_H))
        );
        assert!(self.ed.move_sel_scale(x + by.x, y + by.y));
        self.render(vec![], vec![]);
        let tf = self.ed.selection_preview().expect("a running resize");
        self.ed.live_charts(tf)
    }
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_resizing() {
    for (by, name) in [
        (vec2(70., 60.), "chart-30-gross"),
        (vec2(-130., -70.), "chart-31-klein"),
        (vec2(60., -80.), "chart-32-flach"),
    ] {
        let mut scene = resized_scene();
        scene.hold_corner(by);
        scene.shot(name);
    }
}

/// The menus of the bar, open.
#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_menus() {
    let mut scene = look(1216., 900.);
    scene.formula("1.5*sin(pi*t)", BLUE);
    scene.formula("0.25*t+0.2", RED);
    for (label, name) in [
        ("Einfügen ▾", "chart-20-menue-einfuegen"),
        ("Umwandeln ▾", "chart-21-menue-umwandeln"),
        ("Ansicht ▾", "chart-22-menue-ansicht"),
        ("x(t) ▾", "chart-23-menue-art"),
    ] {
        scene.ed.sel = vec![scene.chart.clone()];
        scene.press(label);
        scene.shot(name);
        scene.press(label);
    }
}

/// Two curves in a window of its own size and view.
fn look_small(w: f32, h: f32, ribbon: bool, name: &'static str) {
    let mut scene = look(w, h);
    scene.ed.goodnotes = ribbon;
    if w < 1000. {
        scene.ed.zoom = 0.8;
        scene.ed.offset = vec2(10., 40.);
    }
    let sine = scene.formula("1.5*sin(pi*t)", BLUE);
    scene.formula("0.25*t+0.2", RED);
    scene.ed.sel = vec![if ribbon { sine } else { scene.chart.clone() }];
    scene.shot(name);
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_window() {
    look_small(832., 620., false, "chart-24-klein");
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_phone() {
    look_small(416., 760., false, "chart-25-telefon");
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_ribbon() {
    look_small(1216., 760., true, "chart-26-ribbon");
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_typing() {
    let mut scene = look(1216., 760.);
    let sine = scene.formula("1.5*sin(pi*t)", BLUE);
    scene.formula("0.25*t+0.2", RED);
    scene.ed.sel = vec![sine];
    scene.settle();
    let row = scene.ed.signal.zones[0].rect.center();
    scene.tap(row);
    assert!(scene.ed.signal.entry.is_some());
    scene.shot("chart-6-tippen");
    scene.ed.signal.entry.as_mut().unwrap().text = "sin(".into();
    scene.ed.submit_entry();
    scene.shot("chart-7-tippfehler");
    scene.ed.signal.entry = None;
    scene.ed.sel = vec![scene.chart.clone()];
    scene
        .ed
        .change_coordinate_system(|s, _| s.study.bracket = Some([1., 3.]));
    assert!(scene.ed.edit_bracket(scene.chart.clone()));
    scene.shot("chart-8-dauer");
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_writing() {
    let mut scene = look(1216., 660.);
    scene.write_at(&scene.chart.clone());
    for path in [
        &[
            [26., 15.],
            [32., 7.],
            [43., 6.],
            [48., 14.],
            [46., 21.],
            [25., 45.],
            [51., 44.],
        ][..],
        &[[71., 6.], [70., 45.]],
        &[[59., 16.], [84., 16.]],
        &[[99., 26.], [123., 26.]],
        &[[111., 14.], [111., 38.]],
        &[[141., 5.], [141., 45.]],
    ] {
        scene.write_path(path, Source::Stift, Phase::Up);
    }
    scene.snapshot = Some("chart-9-schreiben");
    scene.render(vec![], vec![]);
    scene.await_ink();
    scene.snapshot = Some("chart-10-gelesen");
    scene.render(vec![], vec![]);
    assert_eq!(
        signal::equation(&scene.ed.selected_signal().unwrap().0),
        Some("2t+1")
    );
    scene.ed.signal.writing = None;
    scene.shot("chart-11-ergebnis");
    let id = scene.ed.sel[0].clone();
    scene.write_at(&id);
    scene.write_path(
        &[[10., 5.], [70., 30.], [12., 28.], [66., 4.], [30., 40.]],
        Source::Stift,
        Phase::Up,
    );
    scene.await_ink();
    scene.shot("chart-12-unlesbar");
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_paper() {
    let mut scene = look(1216., 700.);
    scene.formula("1.5*sin(pi*t)", BLUE);
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.1, 1.1)));
    scene.shot("chart-13-frage");
    let sine = scene.ed.chart_cache()[0].signals[0].id.clone();
    scene.ed.answer_chart(intent::Answer::Shade(sine, None));
    scene.paper(0x1B1D22);
    scene.ed.sel.clear();
    scene.shot("chart-14-dunkel");
    scene.ed.sel = vec![scene.chart.clone()];
    scene.shot("chart-15-dunkel-gewaehlt");
    let chart = scene.chart.clone();
    scene
        .ed
        .edit_chart(&chart, false, |s| s.transparent = false);
    scene.shot("chart-16-dunkel-weisser-grund");
    scene.ed.set_chart_print(&chart, true);
    scene.shot("chart-17-dunkel-weisser-grund-druck");
}

#[test]
fn named_time_functions_keep_their_label_when_edited_as_levels() {
    let mut scene = Scene::new(1000., 780.);
    assert!(formula_input(&mut scene.ed, "P(t)=2t"));
    let (shape, _, _) = scene.ed.selected_signal().unwrap();
    assert_eq!(
        chart_legend::names(std::slice::from_ref(&shape), "t")[0],
        "P"
    );
    for (text, name) in [
        ("J(t)=5", "J"),
        ("1", "J"),
        ("y(t)=2", "y"),
        ("x(t)=1", "x"),
    ] {
        scene
            .ed
            .enter_value(&shape.id, Field::Equation, text.to_owned());
        let entry = scene.ed.signal.entry.take().unwrap();
        assert!(scene.ed.save_entry(&entry));
        let (updated, s, _) = scene.ed.selected_signal().unwrap();
        assert_eq!(updated.id, shape.id);
        assert_eq!(s.form, Form::Line);
        assert_eq!(
            chart_legend::names(std::slice::from_ref(&updated), "t")[0],
            name
        );
    }
}

/// Several areas hatched with the pen the page is written with: every integral belongs to one area at a glance.
#[test]
fn hatched_areas_share_color_and_letter_with_their_integrals() {
    let mut scene = look(1216., 760.);
    scene.formula("1.5*sin(pi*t)", BLUE);
    let axes = chart_axes(&scene.ed, &scene.chart);
    for (a, b, lo, hi) in [
        (0.2, 0.8, 0.1, 1.1),
        (1.2, 1.8, -1., -0.1),
        (2.2, 2.8, 0.1, 1.1),
    ] {
        assert!(scene.ed.try_signal(&zigzag(&axes, a, b, lo, hi)));
        scene.ed.answer_chart(intent::Answer::Face);
        scene.settle();
    }
    let rows = chart_spec(&scene).legend;
    let letters: Vec<_> = rows.iter().filter_map(|r| r.mark.clone()).collect();
    assert_eq!(
        letters.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
        ["A₁", "A₂", "A₃"]
    );
    // Each letter stands in its own half wave.
    for (k, (_, [x, y])) in letters.iter().enumerate() {
        assert!(
            (x - 0.5 - k as f64).abs() < 0.2 && (*y > 0.) == (k % 2 == 0),
            "{x} {y}"
        );
    }
    let mut colors: Vec<i64> = rows.iter().map(|r| r.color).collect();
    colors.sort_unstable();
    colors.dedup();
    assert_eq!(colors.len(), 4, "the curve and three areas: {rows:?}");
    // Printed, the curves are drawn with a ruler too.
    let chart = scene.chart.clone();
    for print in [true, false] {
        scene.ed.set_chart_print(&chart, print);
        scene.settle();
        let by_hand = scene.ed.elements().iter().filter(
            |e| matches!(e, Element::Shape(s) if kritzel_core::hand_line::Hand::of(s).is_some()),
        );
        assert_eq!(by_hand.count(), if print { 0 } else { 4 });
    }
}

fn chart_spec(scene: &Scene) -> Spec {
    let chart = scene.ed.elements().iter().find_map(|e| match e {
        Element::Diagram(d) if d.id == scene.chart => Some(Spec::from_map(&d.s)),
        _ => None,
    });
    chart.expect("a chart")
}

#[test]
#[ignore = "writes pictures"]
fn chart_look_areas() {
    let mut scene = look(1216., 760.);
    scene.formula("1.5*sin(pi*t)", BLUE);
    scene.formula("0.25*t+0.2", RED);
    let axes = chart_axes(&scene.ed, &scene.chart);
    for (a, b, lo, hi) in [
        (0.2, 0.8, 0.4, 1.1),
        (1.2, 1.8, -1., -0.1),
        (3.2, 3.8, -1.2, -0.1),
    ] {
        assert!(scene.ed.try_signal(&zigzag(&axes, a, b, lo, hi)));
        scene.shot("chart-40-flaeche-frage");
        scene.ed.answer_chart(intent::Answer::Face);
        scene.settle();
    }
    scene.ed.sel.clear();
    scene.shot("chart-41-flaechen");
    scene.paper(0x1B1D22);
    scene.shot("chart-42-flaechen-dunkel");
    scene.paper(0xFFFFFF);
    let chart = scene.chart.clone();
    scene.ed.set_chart_print(&chart, true);
    scene.shot("chart-43-flaechen-druck");
}

impl Scene {
    /// Draws an impulse as a pen does: from the axis to its tip, a little unsteady.
    fn draw_impulse(&mut self, [at, weight]: [f64; 2], color: u32) -> bool {
        let axes = chart_axes(&self.ed, &self.chart);
        let mut dice = Dice((at * 97. + weight * 31.) as u64 + 5);
        let mut p = Vec::new();
        for i in 0..=24 {
            let u = f64::from(i) / 24.;
            let [x, y] = axes.page([at, weight * u]);
            p.extend([x + dice.within(-0.6, 0.6), y + dice.within(-0.4, 0.4), 0.5]);
        }
        let stroke = kritzel_core::model::Stroke {
            id: format!("ink{at}{weight}{color}"),
            pen: "BALLPOINT".into(),
            c: i64::from(color as i32),
            w: 2.,
            d: None,
            p,
            extra: Default::default(),
        };
        let done = self.ed.try_signal(&Element::Stroke(stroke));
        self.settle();
        done
    }

    fn chart_as(kind: Kind) -> Scene {
        let mut scene = look(1216., 760.);
        let chart = scene.chart.clone();
        scene
            .ed
            .edit_chart(&chart, false, |s| *s = signal_domain::switched(s, kind));
        scene.settle();
        scene
    }

    fn curves(&self) -> Vec<DocShape> {
        let shapes = self.ed.elements().iter().filter_map(|e| match e {
            Element::Shape(s) if s.k == signal::KIND => Some(s.clone()),
            _ => None,
        });
        shapes.collect()
    }

    fn formulas(&self) -> Vec<String> {
        chart_spec(self)
            .legend
            .into_iter()
            .map(|r| r.text)
            .collect()
    }
}

#[test]
fn drawn_impulses_make_one_signal_with_one_equation() {
    for (kind, first, all) in [
        (
            Kind::Sequence,
            "x[k] = 2δ[k]",
            "x[k] = 2δ[k] + δ[k−1] − δ[k−3]",
        ),
        (Kind::Time, "x(t) = 2δ(t)", "x(t) = 2δ(t) + δ(t−1) − δ(t−3)"),
    ] {
        let mut scene = Scene::chart_as(kind);
        assert!(scene.draw_impulse([0., 2.], BLUE));
        assert_eq!(scene.formulas(), [first]);
        assert!(scene.draw_impulse([1., 1.], BLUE));
        assert!(scene.draw_impulse([3., -1.], BLUE));
        assert_eq!(scene.formulas(), [all]);
        assert_eq!(scene.curves().len(), 1);
        // Another color is another signal, and now they need numbers.
        assert!(scene.draw_impulse([2., 1.], RED));
        let second = if kind == Kind::Sequence {
            "x₂[k] = δ[k−2]"
        } else {
            "x₂(t) = δ(t−2)"
        };
        let all = all.replacen('x', "x₁", 1);
        assert_eq!(scene.formulas(), [all.as_str(), second]);
        // Drawn again, taller: the weight is corrected.
        assert!(scene.draw_impulse([1., 2.], BLUE));
        assert!(scene.formulas()[0].contains("2δ[k−1]") || scene.formulas()[0].contains("2δ(t−1)"));
        scene.ed.do_undo();
        scene.settle();
        assert_eq!(scene.formulas()[0], all, "one step back, the stroke as ink");
        assert_eq!(scene.curves().len(), 2);
    }
}

#[test]
fn an_impulse_is_dragged_by_its_tip_and_pushed_away_onto_the_axis() {
    let mut scene = Scene::chart_as(Kind::Sequence);
    for p in [[0., 2.], [1., 1.], [2., 1.]] {
        assert!(scene.draw_impulse(p, BLUE));
    }
    let axes = chart_axes(&scene.ed, &scene.chart);
    scene.ed.sel = vec![scene.curves()[0].id.clone()];
    scene.settle();
    let pull = |scene: &mut Scene, from: [f64; 2], to: [f64; 2]| {
        let [a, b] = [axes.page(from), axes.page(to)].map(|p| p.map(|v| v as f32));
        assert!(scene.ed.begin_signal_drag(Source::Stift, a[0], a[1]));
        scene
            .ed
            .move_signal_drag(Source::Stift, (a[0] + b[0]) / 2., (a[1] + b[1]) / 2.);
        scene.ed.finish_signal_drag(Source::Stift, b[0], b[1]);
        scene.settle();
    };
    pull(&mut scene, [1., 1.], [1.1, 2.]);
    assert_eq!(scene.formulas(), ["x[k] = 2δ[k] + 2δ[k−1] + δ[k−2]"]);
    pull(&mut scene, [2., 1.], [4., 1.]);
    assert_eq!(scene.formulas(), ["x[k] = 2δ[k] + 2δ[k−1] + δ[k−4]"]);
    pull(&mut scene, [4., 1.], [4., 0.]);
    assert_eq!(scene.formulas(), ["x[k] = 2δ[k] + 2δ[k−1]"]);
    scene.ed.do_undo();
    scene.settle();
    assert_eq!(scene.formulas(), ["x[k] = 2δ[k] + 2δ[k−1] + δ[k−4]"]);
}

#[test]
fn a_sequence_is_typed_as_impulses_values_or_a_rule() {
    let mut scene = Scene::chart_as(Kind::Sequence);
    let put = |scene: &mut Scene, target: String, text: &str| {
        scene.ed.sel = vec![target];
        assert!(formula_input(&mut scene.ed, text), "{text}");
        scene.settle();
    };
    let chart = scene.chart.clone();
    put(&mut scene, chart.clone(), "x[k] = 2δ[k] + 5δ[k-1] − δ[k-9]");
    assert_eq!(scene.formulas(), ["x[k] = 2δ[k] + 5δ[k−1] − δ[k−9]"]);
    let axes = chart_axes(&scene.ed, &chart);
    assert!(
        axes.x_range().1 >= 9. && axes.y_range().1 >= 5.,
        "all in view"
    );
    let id = scene.curves()[0].id.clone();
    put(&mut scene, id.clone(), "{1; 2; 1}");
    assert_eq!(scene.formulas(), ["x[k] = δ[k] + 2δ[k−1] + δ[k−2]"]);
    put(&mut scene, id, "0,5^k·step(k)");
    assert_eq!(scene.formulas(), ["x[k] = 0,5^k·step(k)"]);
    assert!(
        kritzel_core::impulses::of(&scene.curves()[0])
            .unwrap()
            .len()
            >= 9
    );
    put(&mut scene, chart, "h[k] = 3δ[k] − 2δ[k-1]");
    assert_eq!(scene.formulas()[1], "h[k] = 3δ[k] − 2δ[k−1]");
}

#[test]
#[ignore = "writes pictures"]
fn chart_look_impulses() {
    for (kind, names) in [
        (
            Kind::Sequence,
            ["chart-50-folge", "chart-51-folge-gewaehlt"],
        ),
        (
            Kind::Time,
            ["chart-52-impulse", "chart-53-impulse-gewaehlt"],
        ),
    ] {
        let mut scene = Scene::chart_as(kind);
        for p in [[0., 2.], [1., 1.], [2., -1.], [4., 1.5]] {
            assert!(scene.draw_impulse(p, BLUE));
        }
        scene.shot(names[0]);
        scene.ed.sel = vec![scene.curves()[0].id.clone()];
        scene.shot(names[1]);
    }
}

#[test]
fn a_second_sequence_over_the_first_stands_beside_it() {
    let mut scene = Scene::chart_as(Kind::Sequence);
    for (color, list) in [(BLUE, [[0., 1.], [1., 2.]]), (RED, [[0., 1.], [1., -1.]])] {
        for p in list {
            assert!(scene.draw_impulse(p, color));
        }
    }
    let curves = scene.curves();
    assert_eq!(curves.len(), 2);
    assert_eq!(
        scene.formulas(),
        ["x₁[k] = δ[k] + 2δ[k−1]", "x₂[k] = δ[k] − δ[k−1]"]
    );
    let axes = chart_axes(&scene.ed, &scene.chart);
    let tip = |s: &DocShape| kritzel_core::impulses::tips(s, &axes)[0].2;
    let (a, b) = (tip(&curves[0]), tip(&curves[1]));
    assert!(
        (b[0] - a[0] - 5.).abs() < 0.01 && b[1] == a[1],
        "{a:?} {b:?}"
    );
    // Its handle is where it is drawn.
    let hit = signal::hit(&curves[1], &axes, b[0], b[1], 2.);
    assert_eq!(hit.map(|h| h.0), Some(Role::Stem(0)));
    // Alone again it stands on its places.
    let first = curves[0].id.clone();
    scene.ed.elements_mut().retain(|e| e.id() != Some(&first));
    scene.ed.invalidate_shapes();
    scene.settle();
    assert_eq!(tip(&scene.curves()[0]), axes.page([0., 1.]));
}

impl Scene {
    /// A sequence of these impulses, and what `mode` makes of its first curves (picked by id).
    fn transformed(
        kind: Kind,
        curves: &[(u32, &[[f64; 2]])],
        mode: impl Fn(&[String]) -> TransformMode,
    ) -> Scene {
        let mut scene = Scene::chart_as(kind);
        for (color, list) in curves {
            for p in *list {
                assert!(scene.draw_impulse(*p, *color));
            }
        }
        let ids: Vec<String> = scene.curves().iter().map(|s| s.id.clone()).collect();
        let chart = scene.chart.clone();
        scene.ed.transform_chart(&chart, mode(&ids), None);
        scene.settle();
        scene
    }

    /// The chart made by the last transform.
    fn result(&self) -> (String, Spec) {
        let mut charts = self.ed.elements().iter().filter_map(|e| match e {
            Element::Diagram(d) => Some((d.id.clone(), Spec::from_map(&d.s))),
            _ => None,
        });
        charts.next_back().unwrap()
    }
}

#[test]
fn a_z_transform_asks_for_a_moment_whether_to_write_the_way() {
    let first = |ids: &[String]| TransformMode::ZTransform { id: ids[0].clone() };
    let mut scene = Scene::transformed(
        Kind::Sequence,
        &[(BLUE, &[[0., 1.], [1., 3.], [2., 2.]])],
        first,
    );
    let (id, spec) = scene.result();
    assert!(spec.unit_circle);
    assert_eq!(spec.zeros, [[-2., 0.], [-1., 0.]]);
    assert_eq!(spec.poles, [[0., 0.], [0., 0.]]);
    assert!(!spec.way_on && !spec.way.is_empty());
    let steps = scene.ed.undo.len();
    scene.press("Rechenweg dazu schreiben");
    let (_, spec) = scene.result();
    assert!(spec.way_on && spec.formulas);
    let has = |spec: &Spec, text: &str| spec.legend.iter().any(|r| r.text == text);
    assert!(has(&spec, "X(z) = 1 + 3z⁻¹ + 2z⁻²"), "{:?}", spec.legend);
    assert!(scene.ed.signal.way_offer.is_none());

    // The steps follow the drawing.
    let curve = scene.curves()[0].id.clone();
    let source = scene.chart.clone();
    scene.ed.sel = vec![source];
    let axes = chart_axes(&scene.ed, &scene.chart);
    for e in scene.ed.elements_mut() {
        if let Element::Shape(s) = e
            && s.id == curve
        {
            kritzel_core::impulses::set(s, &axes, &[[0., 1.], [1., 5.], [2., 2.]]);
        }
    }
    scene.ed.invalidate_shapes();
    scene.settle();
    let (_, spec) = scene.result();
    assert!(has(&spec, "X(z) = 1 + 5z⁻¹ + 2z⁻²"), "{:?}", spec.legend);

    // One step back takes only the writing away.
    scene.ed.do_undo();
    scene.settle();
    assert_eq!(scene.ed.undo.len(), steps);
    let (same, spec) = scene.result();
    assert!(same == id && !spec.way_on);
}

#[test]
#[ignore = "draws pictures"]
fn chart_look_solution() {
    type Make = fn(&[String]) -> TransformMode;
    type Curves = &'static [(u32, &'static [[f64; 2]])];
    let sets: [(&'static str, Kind, Curves, Make); 6] = [
        (
            "chart-60-z",
            Kind::Sequence,
            &[(BLUE, &[[0., 2.], [1., 3.], [2., -1.]])],
            |ids| TransformMode::ZTransform { id: ids[0].clone() },
        ),
        (
            "chart-61-faltung",
            Kind::Sequence,
            &[
                (BLUE, &[[0., 1.], [1., 2.], [2., 1.]]),
                (RED, &[[0., 1.], [1., -1.]]),
            ],
            |ids| TransformMode::Convolve {
                a: ids[0].clone(),
                b: ids[1].clone(),
            },
        ),
        (
            "chart-62-spektrum",
            Kind::Sequence,
            &[(BLUE, &[[0., 1.], [1., 2.], [2., 1.]])],
            |_| TransformMode::TimeToSpectrum,
        ),
        (
            "chart-63-korrelation",
            Kind::Sequence,
            &[(BLUE, &[[0., 1.], [1., 2.], [2., -1.]])],
            |ids| TransformMode::Correlate {
                a: ids[0].clone(),
                b: ids[0].clone(),
            },
        ),
        (
            "chart-64-impulse-zeit",
            Kind::Time,
            &[(BLUE, &[[0., 1.], [1., 2.]])],
            |_| TransformMode::TimeToSpectrum,
        ),
        (
            "chart-65-system",
            Kind::Sequence,
            &[
                (BLUE, &[[0., 1.], [1., -1.]]),
                (RED, &[[0., 1.], [1., 1.], [2., -2.]]),
            ],
            |ids| TransformMode::System {
                input: ids[0].clone(),
                output: ids[1].clone(),
            },
        ),
    ];
    for (name, kind, curves, make) in sets {
        let mut scene = Scene::transformed(kind, curves, make);
        if name == "chart-60-z" {
            scene.shot("chart-59-angebot");
        }
        let (id, spec) = scene.result();
        println!("{name}: {} steps", spec.way.len());
        scene.ed.write_way(&id, true);
        scene.shot(name);
        if name == "chart-65-system" {
            scene.ed.sel.clear();
            scene.paper(0x1B1D22);
            scene.shot("chart-65-system-dunkel");
            scene.paper(0xFFFFFF);
            scene.ed.set_chart_print(&id, true);
            scene.shot("chart-65-system-druck");
        }
    }
}

/// The steps from formulas: Laplace of an exponential, the integral over a pulse, `h[k]` from `H(z)`.
#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_integrals() {
    for (name, formula, laplace) in [
        ("chart-66-laplace", "2*exp(-t)*u(t)", true),
        ("chart-67-rechteck", "rect((t-1)/2)", false),
        ("chart-68-sinus", "2*sin(2*pi*t)", false),
    ] {
        let mut scene = look(1216., 900.);
        let id = scene.formula(formula, BLUE);
        let chart = scene.chart.clone();
        let mode = if laplace {
            TransformMode::Laplace { id }
        } else {
            TransformMode::TimeToSpectrum
        };
        scene.ed.transform_chart(&chart, mode, None);
        scene.settle();
        let (id, spec) = scene.result();
        println!("{name}: {} steps, {}", spec.way.len(), spec.tf);
        scene.ed.write_way(&id, true);
        scene.shot(name);
    }
    let mut scene = look(1216., 900.);
    let chart = scene.chart.clone();
    scene.ed.sel = vec![chart.clone()];
    scene.ed.change_coordinate_system(|s, d| {
        *s = Spec::unit_circle();
        d.w = 200.;
        d.h = diagram::equal_scale_height(s, d.w).unwrap();
    });
    scene.ed.sel = vec![chart.clone()];
    assert!(scene.ed.save_transfer("(z+1)/(z-0.5)"));
    scene
        .ed
        .transform_chart(&chart, TransformMode::ZPlaneToImpulse, None);
    scene.settle();
    let (id, spec) = scene.result();
    println!("h[k]: {} steps", spec.way.len());
    scene.ed.write_way(&id, true);
    scene.shot("chart-69-impulsantwort");
}

/// Hatched from 1,5 on under a bell: the probability from there, not the whole bell. Its limits can be typed.
#[test]
fn a_hatching_under_an_open_curve_ends_where_it_was_drawn() {
    let mut scene = Scene::new(1216., 860.);
    let chart = scene.chart.clone();
    scene.ed.sel = vec![chart.clone()];
    scene
        .ed
        .change_coordinate_system(|s, _| *s = Kind::Function.spec());
    scene.ed.insert_normal(&chart);
    scene.settle();
    let axes = chart_axes(&scene.ed, &chart);
    let text = |scene: &mut Scene| {
        scene.settle();
        let spec = chart_axes(&scene.ed, &scene.chart).geo().spec.clone();
        spec.legend.last().unwrap().text.clone()
    };
    assert!(scene.ed.try_signal(&zigzag(&axes, 1.55, 2.6, 0.005, 0.09)));
    assert_eq!(text(&mut scene), "P(X ≥ 1,5) = 0,0668");
    let area = scene.ed.elements().iter().find_map(|e| match e {
        Element::Shape(s) if s.extra.contains_key("area") => Some(s.id.clone()),
        _ => None,
    });
    let area = area.unwrap();
    // The usual limits of a test are not on the ticks.
    let steps = scene.ed.undo.len();
    scene.ed.sel = vec![area.clone()];
    assert!(scene.ed.save_area_limits(&area, "1,96"));
    assert_eq!(text(&mut scene), "P(X ≥ 1,96) = 0,0250");
    assert_eq!(scene.ed.undo.len(), steps + 1);
    assert!(scene.ed.save_area_limits(&area, "−1 ; 1"));
    assert_eq!(text(&mut scene), "P(−1 ≤ X ≤ 1) = 0,6827");
    for wrong in ["2 ; 1", "1 ; 9", "a ; b", "1 ; 2 ; 3"] {
        assert!(!scene.ed.save_area_limits(&area, wrong), "{wrong}");
    }
    // "Alle" is still one tap away right after hatching.
    scene.ed.do_undo();
    scene.ed.do_undo();
    assert_eq!(text(&mut scene), "P(X ≥ 1,5) = 0,0668");

    // Under a ramp a little hatching fills the rest; "Nur hier" keeps it where it was drawn.
    let mut scene = Scene::new(1216., 860.);
    let id = scene.formula("0.5*t*u(t)", BLUE);
    let chart = scene.chart.clone();
    let axes = chart_axes(&scene.ed, &chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 2.05, 2.95, 0.2, 0.9)));
    let limits = |scene: &Scene| {
        scene.ed.elements().iter().find_map(|e| match e {
            Element::Shape(s) => {
                let area = s.extra.get("area")?;
                Some((s.id.clone(), area["a"].as_f64()?, area["b"].as_f64()?))
            }
            _ => None,
        })
    };
    let (area, a, b) = limits(&scene).unwrap();
    assert!(a.abs() < 0.01 && b == 6., "{a} {b}");
    let steps = scene.ed.undo.len();
    scene.press("Nur hier");
    assert_eq!(scene.ed.undo.len(), steps);
    let (_, a, b) = limits(&scene).unwrap();
    assert_eq!((a, b), (2., 3.));
    // A steeper ramp keeps them.
    scene.ed.sel = vec![id.clone()];
    assert!(scene.ed.insert_formula(&id, "0.6*t*u(t)", true));
    let (_, a, b) = limits(&scene).unwrap();
    assert_eq!((a, b), (2., 3.));
    // Typed further than the face goes: across the zero, with its sign, as the fill of the curve.
    scene.ed.sel = vec![id.clone()];
    assert!(scene.ed.insert_formula(&id, "sin(pi*t)", true));
    scene.settle();
    scene.ed.sel = vec![area.clone()];
    assert!(scene.ed.save_area_limits(&area, "0 ; 2"));
    assert_eq!(text(&mut scene), "∫_{0}^{2} x dt = 0");
    assert_eq!(scene.ed.sel, [id]);
}

/// Statistics by pen: dots become a line of best fit with its calculation, the area under a normal density a
/// probability.
#[test]
fn drawn_points_get_their_line_and_a_density_its_probability() {
    let mut scene = Scene::new(1216., 860.);
    let chart = scene.chart.clone();
    let id = chart.as_str();
    scene.ed.sel = vec![chart.clone()];
    scene
        .ed
        .change_coordinate_system(|s, _| *s = Kind::Function.spec());
    dots(&mut scene, &[[0., 0.4], [1., 1.1], [2., 1.4], [3., 2.1]]);
    let ink = scene.ed.elements().len();
    scene.ed.insert_regression(id);
    scene.settle();
    let (line, _, axes) = scene.ed.selected_signal().unwrap();
    let formula = signal::formula_of(&line, "x").unwrap();
    assert_eq!(formula, "0,54·x + 0,44");
    assert!(scene.ed.signal.way_offer.is_some());
    let way = &axes.geo().spec.way;
    assert_eq!(way.last().unwrap().text, "y = 0,54·x + 0,44");
    // Another point: the same line again, not a second one.
    dots(&mut scene, &[[4., 2.6]]);
    scene.ed.insert_regression(id);
    scene.settle();
    assert_eq!(scene.ed.elements().len(), ink + 2);
    // A changed line takes its steps along.
    let line = scene.ed.sel[0].clone();
    assert!(scene.ed.insert_formula(&line, "x + 1", true));
    scene.settle();
    assert!(chart_axes(&scene.ed, id).geo().spec.way.is_empty());

    let mut scene = Scene::new(1216., 860.);
    let chart = scene.chart.clone();
    scene.ed.sel = vec![chart.clone()];
    scene
        .ed
        .change_coordinate_system(|s, _| *s = Kind::Function.spec());
    let before = scene.ed.elements().to_vec();
    let steps = scene.ed.undo.len();
    scene.ed.insert_normal(&chart);
    assert_eq!(scene.ed.undo.len(), steps + 1, "one step");
    let (bell, _, axes) = scene.ed.selected_signal().unwrap();
    assert_eq!(axes.y_range(), (0., 0.5));
    let mut filled = bell.clone();
    signal::set_shade(&mut filled, &axes, Shade::Solid, Some((1.5, 4.)));
    scene.ed.replace_signal(filled);
    scene.settle();
    let legend = chart_axes(&scene.ed, &chart).geo().spec.legend.clone();
    assert!(
        legend.iter().any(|r| r.text == "P(X ≥ 1,5) = 0,0668"),
        "{legend:?}"
    );
    scene.ed.do_undo();
    scene.ed.do_undo();
    assert_eq!(scene.ed.elements(), before);
}

/// Dots drawn with the pen at places of the chart.
fn dots(scene: &mut Scene, places: &[[f64; 2]]) {
    let axes = chart_axes(&scene.ed, &scene.chart);
    for (i, p) in places.iter().enumerate() {
        let [x, y] = axes.page(*p);
        let mut dot = super::tests::ink_through(
            &format!("dot{i}-{}", scene.ed.elements().len()),
            &[[x - 1.2, y], [x, y + 1.2], [x + 1.2, y], [x, y - 1.2]],
        );
        if let Element::Stroke(s) = &mut dot {
            s.w = 3.;
        }
        scene.ed.append_element(dot);
    }
}

#[test]
#[ignore = "renders PNGs with the GPU"]
fn chart_look_statistics() {
    let mut scene = look(1216., 900.);
    let chart = scene.chart.clone();
    scene.ed.sel = vec![chart.clone()];
    scene.ed.change_coordinate_system(|s, _| {
        *s = Kind::Function.spec();
        (s.x.min, s.x.max) = (0., 6.);
        (s.y.min, s.y.max) = (0., 4.);
    });
    dots(
        &mut scene,
        &[[0.5, 0.7], [1.5, 1.1], [2.5, 1.9], [3.5, 2.2], [4.5, 3.1]],
    );
    scene.ed.sel = vec![chart.clone()];
    scene.press("Einfügen ▾");
    scene.shot("chart-80-menue");
    scene.press("Einfügen ▾");
    scene.ed.insert_regression(&chart);
    scene.shot("chart-81-gerade");
    scene.ed.write_way(&chart, true);
    scene.shot("chart-82-gerade-weg");

    let mut scene = look(1216., 900.);
    let chart = scene.chart.clone();
    scene.ed.sel = vec![chart.clone()];
    scene
        .ed
        .change_coordinate_system(|s, _| *s = Kind::Function.spec());
    scene.ed.insert_normal(&chart);
    let (mut bell, _, axes) = scene.ed.selected_signal().unwrap();
    signal::set_shade(&mut bell, &axes, Shade::Solid, Some((1.5, 4.)));
    scene.ed.replace_signal(bell);
    scene.ed.sel.clear();
    scene.shot("chart-83-normal");
}

/// A hatching wider than high turns back as regularly as a wave, but it stays in one face and its lines are long for
/// the gaps between them. At any zoom; waves that go through a face or have room in it stay waves.
#[test]
fn a_wide_dense_hatching_is_a_face_and_a_wave_stays_a_wave() {
    let mut scene = look(1216., 760.);
    scene.formula("1.5*sin(pi*t/2)", BLUE);
    let axes = chart_axes(&scene.ed, &scene.chart);
    let curve = |t: f64| 1.5 * (std::f64::consts::PI * t / 2.).sin();
    for zoom in [0.8, 1.25, 2.] {
        scene.ed.zoom = zoom;
        for (lines, half) in [5, 7, 9, 14].into_iter().flat_map(|n| [(n, 0), (n, 1)]) {
            let (from, side) = (0.4 + 2. * f64::from(half), [0.15, -0.15][half as usize]);
            let pts: Vec<[f64; 2]> = (0..=lines * 8)
                .map(|i| {
                    let u = f64::from(i) / f64::from(lines * 8);
                    let t = from + 1.15 * u;
                    // Round turns, as a hand makes them.
                    let up = 0.5 - 0.5 * (std::f64::consts::PI * u * f64::from(lines)).cos();
                    axes.page([t, side + up * (0.8 * curve(t) - side)])
                })
                .collect();
            let before = scene.ed.undo.len();
            assert!(
                scene
                    .ed
                    .try_signal(&super::tests::ink_through("mark", &pts))
            );
            let what = format!("{lines} lines in half wave {half} at zoom {zoom}");
            assert_eq!(areas(&scene.ed).len(), 1, "{what}");
            assert_eq!(scene.ed.chart_cache()[0].signals.len(), 1, "{what}");
            while scene.ed.undo.len() > before {
                scene.ed.do_undo();
            }
        }
    }

    // Through the half waves of the first curve, and under a constant with room to swing.
    for (first, base, height, period) in [
        ("1.5*sin(pi*t/2)", 0., 1., 1.),
        ("1.5*sin(pi*t/2)", 0., 0.5, 1.),
        ("1.5", 0.7, 0.6, 1.6),
        ("1.5", 0.7, 0.6, 1.),
    ] {
        let mut scene = look(1216., 760.);
        scene.formula(first, BLUE);
        let axes = chart_axes(&scene.ed, &scene.chart);
        let wave: Vec<_> = (0..=400)
            .map(|i| {
                let t = f64::from(i) / 80.;
                axes.page([
                    t,
                    base + height * (std::f64::consts::TAU * t / period).sin(),
                ])
            })
            .collect();
        let what = format!("{base} + {height}, period {period} with {first}");
        assert!(
            scene
                .ed
                .try_signal(&super::tests::ink_through("wave", &wave)),
            "{what}"
        );
        assert!(areas(&scene.ed).is_empty(), "{what}");
        assert_eq!(scene.ed.chart_cache()[0].signals.len(), 2, "{what}");
    }
}
