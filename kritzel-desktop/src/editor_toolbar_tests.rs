//! Classic view: bars float above the canvas, header bar on one row with an expandable part.
use super::test_util::editor_pages;
use super::*;
use crate::pen::{Phase, Sample, Source};

fn frame(
    ed: &mut Editor,
    ctx: &egui::Context,
    width: f32,
    samples: Vec<Sample>,
) -> Option<EdAction> {
    let mut action = None;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 860.))),
            ..Default::default()
        },
        |ui| {
            action = ed.editor_ui(
                ui,
                &Theme::LIGHT,
                &mut Icons::default(),
                &PenFrame {
                    samples: samples.clone(),
                    near: false,
                },
                false,
            );
        },
    );
    output.textures_delta.clear();
    action
}

/// User report 2026-11-26: "+" of the favorites bar did nothing, because the current pen usually is a favorite
/// already. It now opens the "new pen" window; a changed pen goes into the set.
#[test]
fn the_favorites_plus_always_leads_to_a_new_pen() {
    let ctx = context();
    let mut ed = editor_pages(1, Tool::Pen("FOUNTAIN"));
    ed.sync_favorites(&kritzel_core::settings::Settings::default());
    ed.apply_preset(ed.presets[0].clone());
    let count = ed.presets.len();
    let anchor = Rect::from_min_size(pos2(40., 500.), vec2(44., 42.));
    ed.add_favorite(anchor);
    assert_eq!(ed.presets.len(), count);
    // The window is drawn in the classic view, on a low tablet-sized screen too.
    for _ in 0..3 {
        frame(&mut ed, &ctx, 1000., vec![]);
    }
    assert!(ed.pen_window_open());
    // A pen that is not in the set yet is still saved with one tap.
    ed.pen_w = 3.3;
    ed.add_favorite(anchor);
    assert_eq!(ed.presets.len(), count + 1);
}

fn sample(phase: Phase, x: f32, y: f32) -> Sample {
    Sample {
        time_ms: None,
        captured_at: Some(web_time::Instant::now()),
        phase,
        src: Source::Stift,
        pos: pos2(x, y),
        pressure: 0.5,
    }
}

fn stroke(ed: &mut Editor, ctx: &egui::Context, x: f32, y: f32) {
    frame(
        ed,
        ctx,
        1400.,
        vec![
            sample(Phase::Down, x, y),
            sample(Phase::Move, x + 30., y + 20.),
            sample(Phase::Move, x + 60., y + 40.),
            sample(Phase::Up, x + 60., y + 40.),
        ],
    );
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    ctx
}

#[test]
fn the_page_runs_under_the_floating_bars_and_fits_beside_them() {
    let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
    ed.show_pages = false;
    let ctx = context();
    frame(&mut ed, &ctx, 1400., vec![]);
    frame(&mut ed, &ctx, 1400., vec![]);
    let canvas = ed.canvas_rect.unwrap();
    // Canvas across the full width directly below the single header bar; favorites float above it.
    assert_eq!(canvas.left(), 0.0);
    assert_eq!(canvas.top(), 56.0);
    assert_eq!(ed.inset_left, 84.0);
    assert_eq!(ed.float_rects.len(), 1);
    // When fitted, the page starts next to the bar and fills the free part.
    let view = ed.view(canvas);
    assert_eq!(view.to_screen(0.0, 0.0).x, 84.0 + 16.0);
    assert!((view.to_screen(600.0, 0.0).x - (1400.0 - 16.0)).abs() < 0.5);
    // Page bar open: the page moves along, the canvas stays the same.
    ed.show_pages = true;
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.canvas_rect.unwrap(), canvas);
    assert_eq!(ed.inset_left, 84.0 + 108.0);
    assert_eq!(ed.view(canvas).to_screen(0.0, 0.0).x, 84.0 + 108.0 + 16.0);
    assert_eq!(ed.float_rects.len(), 2);
    ed.show_pages = false;
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.view(canvas).to_screen(0.0, 0.0).x, 84.0 + 16.0);
    // The page can be pushed under the bar, but no stroke starts there.
    ed.offset.x = 0.0;
    stroke(&mut ed, &ctx, 30., 400.);
    assert!(
        ed.elements().is_empty(),
        "kein Strich auf der Favoritenleiste"
    );
    stroke(&mut ed, &ctx, 300., 400.);
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.elements().len(), 1);
}

#[test]
fn the_favorites_column_on_the_right_leaves_the_left_free_and_fits_the_page_beside_it() {
    use kritzel_core::toolbar::FavSide;
    let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
    ed.show_pages = false;
    ed.fav_side = FavSide::Right;
    let ctx = context();
    frame(&mut ed, &ctx, 1400., vec![]);
    frame(&mut ed, &ctx, 1400., vec![]);
    let canvas = ed.canvas_rect.unwrap();
    assert_eq!(
        (ed.inset_left, ed.inset_right, ed.inset_bottom),
        (0.0, 84.0, 0.0)
    );
    assert_eq!(ed.float_rects.len(), 1);
    let bar = ed.float_rects[0];
    assert_eq!(bar.right(), 1400.0 - 12.0, "bar hugs the right edge");
    assert_eq!(bar.width(), 60.0);
    // The fitted page starts at the left margin and ends before the bar.
    let view = ed.view(canvas);
    assert_eq!(view.to_screen(0.0, 0.0).x, 16.0);
    assert!((view.to_screen(600.0, 0.0).x - (1400.0 - 84.0 - 16.0)).abs() < 0.5);
    // No stroke starts on the bar, but one beside it does.
    stroke(&mut ed, &ctx, bar.center().x, 400.);
    assert!(
        ed.elements().is_empty(),
        "kein Strich auf der Leiste rechts"
    );
    stroke(&mut ed, &ctx, 300., 400.);
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.elements().len(), 1);
}

#[test]
fn the_favorites_row_at_the_bottom_takes_height_and_the_page_bar_stays_left() {
    use kritzel_core::toolbar::FavSide;
    let mut ed = editor_pages(2, Tool::Pen("BALLPOINT"));
    ed.show_pages = true;
    ed.fav_side = FavSide::Bottom;
    let ctx = context();
    frame(&mut ed, &ctx, 1400., vec![]);
    frame(&mut ed, &ctx, 1400., vec![]);
    let canvas = ed.canvas_rect.unwrap();
    // The page bar alone sits on the left now (120 = 12 + 96 wide + 12), nothing is taken at the right.
    assert_eq!(
        (ed.inset_left, ed.inset_right, ed.inset_bottom),
        (12.0 + 96.0 + 12.0, 0.0, 86.0)
    );
    assert_eq!(ed.float_rects.len(), 2);
    let row = ed.float_rects[0];
    assert_eq!(row.height(), 66.0);
    assert!(
        row.width() <= 760.0 && row.left() >= 120.0 - 0.5,
        "row starts beside the page bar"
    );
    assert!(
        row.bottom() <= canvas.bottom() - 12.0 + 0.5,
        "row stays inside the window"
    );
    // The free part for the page (and the zoom pill) ends above the row.
    assert!(canvas.bottom() - ed.inset_bottom <= row.top() + 0.5);
    // Hiding the bar gives the room back.
    ed.show_favs = false;
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.inset_bottom, 0.0);
}

#[test]
fn changing_the_side_fits_the_page_again_and_is_stored() {
    use kritzel_core::toolbar::FavSide;
    let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
    ed.show_pages = false;
    let ctx = context();
    frame(&mut ed, &ctx, 1400., vec![]);
    frame(&mut ed, &ctx, 1400., vec![]);
    let zoom_left = ed.zoom;
    ed.choose_fav_side(FavSide::Right);
    assert!(
        ed.fit_pending && ed.favs_changed,
        "refit and write to the settings"
    );
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.inset_left, 0.0);
    assert!(
        (ed.zoom - zoom_left).abs() < 1e-3,
        "same width is free on either side: {} {}",
        ed.zoom,
        zoom_left
    );
    let mut settings = kritzel_core::settings::Settings::default();
    assert_eq!(ed.store_preferences(&mut settings), Ok(true));
    assert_eq!(settings.favorites_side, FavSide::Right);
    // The same side again changes nothing.
    ed.fit_pending = false;
    ed.set_fav_side(FavSide::Right);
    assert!(!ed.fit_pending);
}

#[test]
fn scrolling_view_centres_beside_the_bars_and_endless_keeps_the_fixed_edge() {
    let mut ed = editor_pages(3, Tool::Hand);
    ed.scroll_pages = true;
    ed.show_pages = false;
    let ctx = context();
    frame(&mut ed, &ctx, 1400., vec![]);
    frame(&mut ed, &ctx, 1400., vec![]);
    let canvas = ed.canvas_rect.unwrap();
    assert_eq!(canvas.left(), 0.0);
    let view = ed.view(canvas);
    let (left, right) = (view.to_screen(0.0, 0.0).x, view.to_screen(600.0, 0.0).x);
    assert!(left >= 84.0, "Seite beginnt neben der Leiste: {left}");
    assert!(
        ((left - 84.0) - (1400.0 - right)).abs() < 1.0,
        "zentriert im freien Teil"
    );
    // OneNote view: nothing floats, the canvas starts flush.
    let mut ed = editor_pages(1, Tool::Hand);
    ed.one_note_layout = true;
    frame(&mut ed, &ctx, 1400., vec![]);
    assert_eq!(ed.inset_left, 0.0);
    assert!(ed.float_rects.is_empty());
}

#[test]
fn the_header_is_one_row_and_the_rest_sits_behind_the_arrow() {
    let ctx = context();
    // Wide: everything in the row, no expanded part.
    let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
    frame(&mut ed, &ctx, 2000., vec![]);
    assert!(ed.tools_extra.is_empty());
    assert_eq!(ed.canvas_rect.unwrap().top(), 56.0);
    // Narrow: the rest is behind the arrow, the canvas keeps its height (no second row).
    frame(&mut ed, &ctx, 1100., vec![]);
    assert!(!ed.tools_extra.is_empty());
    let closed = ed.canvas_rect.unwrap();
    assert_eq!(closed.top(), 56.0);
    assert!(ed.tools_panel_rect.is_none());
    ed.tools_open = true;
    frame(&mut ed, &ctx, 1100., vec![]);
    assert_eq!(ed.canvas_rect.unwrap(), closed);
    let panel = ed.tools_panel_rect.unwrap();
    assert!(panel.top() >= 56.0 && panel.right() <= 1100.0);
    // No stroke starts on the expanded part.
    assert!(ed.float_rects.contains(&panel));
    // Moved out: only in the expanded part even with room; the blocks (9) are then no longer in the row.
    let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
    ed.toolbar_more = vec!["blocks".into()];
    frame(&mut ed, &ctx, 2000., vec![]);
    assert_eq!(ed.tools_extra, vec![9]);
    // Everything back in the row: the part collapses.
    ed.tools_open = true;
    ed.toolbar_more.clear();
    frame(&mut ed, &ctx, 2000., vec![]);
    assert!(!ed.tools_open);
}

#[test]
fn dropping_a_dragged_tool_moves_it_between_row_and_folded_part() {
    let ctx = context();
    let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
    ed.toolbar_more = vec!["blocks".into()];
    ed.tools_open = true;
    frame(&mut ed, &ctx, 2000., vec![]);
    let (panel, row) = (ed.tools_panel_rect.unwrap(), ed.tools_bar_rect.unwrap());
    let drop = |ed: &mut Editor, id: u8, at: Pos2| {
        ed.tool_drag = Some(id);
        let mut action = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(2000., 860.))),
                events: vec![egui::Event::PointerMoved(at)],
                ..Default::default()
            },
            |ui| {
                action = ed.editor_ui(
                    ui,
                    &Theme::LIGHT,
                    &mut Icons::default(),
                    &PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            },
        );
        output.textures_delta.clear();
        assert!(ed.tool_drag.is_none());
        action
    };
    // Lasso (1) into the expanded part.
    match drop(&mut ed, 1, panel.center()) {
        Some(EdAction::ToolbarMore(list)) => assert_eq!(list, ["lasso", "blocks"]),
        _ => panic!("Lasso wurde nicht ausgelagert"),
    }
    // The blocks (9) back into the row.
    match drop(&mut ed, 9, row.center()) {
        Some(EdAction::ToolbarMore(list)) => assert!(list.is_empty()),
        _ => panic!("blocks were not put back"),
    }
    // Released outside: nothing changes.
    assert!(drop(&mut ed, 1, pos2(900., 700.)).is_none());
}

/// Visual check of the classic view: page under the floating favorites bar, blue field with the bar's
/// rounding, expanded part. `cargo test -p kritzel-desktop --lib classic_floating_snapshot -- --ignored`
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
fn classic_floating_snapshot() {
    use crate::qa_render;
    for (theme, name) in [
        (Theme::DARK, "klassisch-dunkel"),
        (Theme::LIGHT, "klassisch-hell"),
    ] {
        let mut ed = editor_pages(2, Tool::Pen("FOUNTAIN"));
        ed.sync_favorites(&kritzel_core::settings::Settings::default());
        ed.show_pages = false;
        ed.toolbar_more = vec!["cover".into(), "blocks".into()];
        ed.tools_open = true;
        let ctx = context();
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..5 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            if i == 3 {
                // Push the page to the left under the bar.
                ed.offset.x = 20.0;
            }
            output = Some(ctx.run_ui(qa_render::input(1088.0, 704.0, i), |ui| {
                ed.editor_ui(
                    ui,
                    &theme,
                    &mut icons,
                    &PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1088.0, 704.0, name);
    }
}

/// Visual check of the one tape/study button in the header bar and of both bars (user wish 2026-12-11): tape bar,
/// study bar with the page closed, then with the page open.
/// `cargo test -p kritzel-desktop --lib study_bars_snapshot -- --ignored` (pictures in `target/onenote-qa`).
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
fn study_bars_snapshot() {
    use crate::qa_render;
    use kritzel_core::study::Cover;
    for (step, name) in [
        (0, "abdeckband"),
        (1, "lernmodus-seite-zu"),
        (2, "lernmodus-seite-auf"),
        (3, "abdeckband-gepunktet"),
        (4, "lernmodus-gepunktet"),
    ] {
        let mut ed = editor_pages(2, Tool::Pen("FOUNTAIN"));
        ed.sync_favorites(&kritzel_core::settings::Settings::default());
        ed.show_pages = false;
        // Steps 3 and 4: the dotted tape in pastel colors, while editing and covered in study mode.
        let dotted = step >= 3;
        for (id, y, pastel) in [("a", 160.0, 0xFFF8_BBD0_u32), ("b", 220.0, 0xFFD1_C4E9)] {
            let color = if dotted { pastel as i64 } else { 0xFF00_66FF };
            ed.add_cover(Cover::from_drag(id.into(), (80.0, y), (380.0, y + 36.0), color).unwrap());
        }
        if dotted {
            ed.study.style = 3;
        }
        ed.toggle_cover_tool();
        // The tape tool with a chosen tape shows the bar at it (duplicate, copy, cut, delete).
        ed.study.selected = Some("b".into());
        if matches!(step, 1 | 2 | 4) {
            ed.study_action(super::study::Action::Start);
        }
        if step == 2 {
            ed.study_action(super::study::Action::RevealPage(true));
        }
        let ctx = context();
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1760.0, 1000.0, i), |ui| {
                ed.editor_ui(
                    ui,
                    &Theme::DARK,
                    &mut icons,
                    &PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1760.0, 1000.0, name);
    }
}

/// User report 2026-11-30: in the classic view the shape menu vanished as soon as the mouse moved into it, so no
/// shape could be chosen with the mouse.
#[test]
fn the_shape_menu_stays_open_while_the_mouse_moves_into_it() {
    let ctx = context();
    let mut ed = editor_pages(1, Tool::Pen("FOUNTAIN"));
    ed.select_tool(Tool::Shape);
    ed.shape_menu = true;
    let clock = std::cell::Cell::new(0.0_f64);
    let run = |ed: &mut Editor, events: Vec<egui::Event>| {
        // Time passes (0.25 s per frame), so tooltips can appear as in the app.
        clock.set(clock.get() + 0.25);
        // The app's pointer backend also reports mouse moves without a button as samples.
        let samples: Vec<Sample> = events
            .iter()
            .filter_map(|e| match e {
                egui::Event::PointerMoved(at) => Some(Sample {
                    time_ms: None,
                    captured_at: Some(web_time::Instant::now()),
                    phase: Phase::Move,
                    src: Source::Maus,
                    pos: *at,
                    pressure: 0.0,
                }),
                _ => None,
            })
            .collect();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 860.))),
                events,
                time: Some(clock.get()),
                ..Default::default()
            },
            |ui| {
                ed.editor_ui(
                    ui,
                    &Theme::LIGHT,
                    &mut Icons::default(),
                    &PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                );
            },
        );
        output.textures_delta.clear();
    };
    run(&mut ed, vec![]);
    run(&mut ed, vec![]);
    // The menu's area: the largest foreground layer below the header.
    let menu = ctx.memory(|m| {
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Foreground)
            .filter_map(|l| m.area_rect(l.id))
            .filter(|r| r.top() > 30.0 && r.height() > 200.0)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
    });
    let menu = menu.expect("the shape menu is open");
    // Closed again, then opened with a mouse click on the shape button (just above the menu), as the user does.
    let button = pos2(menu.left() + 12.0, menu.top() - 18.0);
    ed.shape_menu = false;
    ed.select_tool(Tool::Pen("FOUNTAIN"));
    run(&mut ed, vec![egui::Event::PointerMoved(button)]);
    let press = |pressed| egui::Event::PointerButton {
        pos: button,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    run(&mut ed, vec![press(true)]);
    run(&mut ed, vec![press(false)]);
    assert!(ed.shape_menu, "the click opens the menu");
    run(&mut ed, vec![]);
    for step in 0..=6 {
        let at =
            button + (pos2(menu.left() + 40.0, menu.center().y) - button) * (step as f32 / 6.0);
        run(&mut ed, vec![egui::Event::PointerMoved(at)]);
        assert!(ed.shape_menu, "still open at {at:?} (step {step})");
    }
    // Resting on a row: its tooltip appears, the menu stays.
    for rest in 0..6 {
        run(&mut ed, vec![]);
        assert!(ed.shape_menu, "still open while resting ({rest})");
    }
}
