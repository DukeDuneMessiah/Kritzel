use super::tests::{areas, chart_axes, editor_with_chart, formula_input, zigzag};

use super::*;
use crate::pen::{Phase, Sample};
use egui::{Event, PointerButton};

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
}

impl Scene {
    fn new(w: f32, h: f32) -> Self {
        let (mut ed, chart) = editor_with_chart();
        ed.chart_formulas = true;
        ed.selection_bar_top = true;
        ed.fit_pending = false;
        ed.zoom = 1.;
        ed.offset = vec2(8., 8.);
        ed.edit_chart_quietly(&chart, |s| {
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
                !self.ed.chart_question_open(),
            );
            self.ed.selection_bar_ui(ui, &self.theme);
            self.ed.chart_question_ui(ui, &self.theme, &mut self.icons);
        });
        out.textures_delta.clear();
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

    fn press(&mut self, label: &str) {
        self.settle();
        let name = if label == "✓" { "/" } else { label };
        let pos = self
            .labels
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .unwrap_or_else(|| {
                panic!(
                    "Missing {label} in {:?}: {:?}",
                    self.size,
                    self.labels.iter().map(|(name, _)| name).collect::<Vec<_>>()
                )
            })
            .1
            .center();
        // The checkmark uses two painted strokes next to division.
        self.tap(if label == "✓" {
            pos + vec2(crate::widgets::keypad_key() + 5., 0.)
        } else {
            pos
        });
    }

    fn tap(&mut self, pos: Pos2) {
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
        assert!(
            !self
                .ed
                .elements()
                .iter()
                .any(|e| matches!(e, Element::Stroke(_)))
        );
    }
}

#[test]
fn intent_panel_add_constant_through_pen_keypad() {
    for (w, h) in [(1152., 800.), (640., 560.), (390., 720.)] {
        let mut scene = Scene::new(w, h);
        scene.press("+ f(t) = …");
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
fn intent_pen_modal_choice_does_not_hit_the_canvas() {
    let mut scene = Scene::new(960., 680.);
    assert!(formula_input(&mut scene.ed, "1"));
    let axes = chart_axes(&scene.ed, &scene.chart);
    assert!(scene.ed.try_signal(&zigzag(&axes, 0.2, 0.8, 0.2, 0.7)));
    scene.press("Gesamte Konstante");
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
            scene.ed.edit_chart_quietly(&id, |s| {
                s.formulas_at = Some([10., f64::from(h * anchor) - 80.])
            });
            scene.settle();
            let pad = scene.ed.signal.pad.unwrap();
            let field = scene.ed.signal.field.unwrap().1;
            let panel = scene.ed.signal.panels[0].1;
            let canvas = scene.ed.canvas_rect.unwrap().expand(1.);
            if !canvas.contains_rect(pad) || pad.intersects(field) || !canvas.contains_rect(panel) {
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
    // a second tap through the digit 5 in the other.
    for seed in [5, 116] {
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
    scene.ed.edit_chart_quietly(&chart, |s| {
        s.formulas_at = Some([next(240) as f64 - 60., next(330) as f64 - 65.]);
        s.formulas_size = Some([225. + next(280) as f64, 80. + next(190) as f64]);
    });
    scene.settle();
    eprintln!(
        "Case {seed} window {:?}, zoom {}, panel {:?}, bar {:?}",
        scene.size, scene.ed.zoom, scene.ed.signal.panels, scene.ed.sel_bar
    );
    scene.press("+ f(t) = …");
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
    scene.press("Gesamte Konstante");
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
fn legend_drag_resize_and_reopen_preserve_the_graph() {
    let mut scene = Scene::new(1300., 850.);
    assert!(formula_input(&mut scene.ed, "5"));
    scene.settle();
    let before = scene.ed.chart_cache()[0].signals.clone();
    let panel = scene.ed.signal.panels[0].1;
    let drag = |scene: &mut Scene, from: Pos2, delta: Vec2| {
        scene.render(vec![Event::PointerMoved(from)], vec![]);
        for i in 0..=6 {
            let pos = from + delta * ((i as f32 / 5.).min(1.));
            let phase = if i == 0 {
                Phase::Down
            } else if i == 6 {
                Phase::Up
            } else {
                Phase::Move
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
            scene.render(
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
        scene.settle();
    };
    drag(
        &mut scene,
        panel.right_bottom() - vec2(19., 17.),
        vec2(110., 45.),
    );
    let larger = scene.ed.signal.panels[0].1;
    assert!(
        larger.width() > panel.width() + 80.,
        "{panel:?} -> {larger:?}"
    );
    drag(&mut scene, larger.min + vec2(26., 24.), vec2(90., 70.));
    let moved = scene.ed.signal.panels[0].1;
    assert!(
        moved.min.x > larger.min.x + 60. && moved.min.y > larger.min.y + 50.,
        "{larger:?} -> {moved:?}"
    );
    scene.tap(moved.right_top() + vec2(-24., 24.));
    scene.settle();
    assert!(!chart_axes(&scene.ed, &scene.chart).geo().spec.formulas);
    let tab = scene.ed.signal.panels[0].1;
    scene.tap(tab.center());
    scene.settle();
    assert_eq!(scene.ed.signal.panels[0].1, moved);
    assert_eq!(scene.ed.chart_cache()[0].signals, before);
}
