//! Input field with real egui events: formatting survives typing, lists, arrows, Ctrl+B.

use super::super::test_util::{editor_with as editor_for, frame_with, key};
use super::super::text::TextMode;
use super::super::{Editor, Tool};
use eframe::egui::{self, vec2};
use kritzel_core::model::{Element, Text};
use kritzel_core::text::format::{FontKey, TextFormat};
use serde_json::json;

fn editor_with(elements: serde_json::Value) -> Editor {
    editor_for(elements, Tool::Text)
}

fn frame(ed: &mut Editor, ctx: &egui::Context, events: Vec<egui::Event>) {
    frame_with(ed, ctx, events, vec![]);
}

/// Type like on the keyboard: one frame per character, `\n` = Enter key.
fn type_text(ed: &mut Editor, ctx: &egui::Context, s: &str) {
    for ch in s.chars() {
        let event = if ch == '\n' {
            key(egui::Key::Enter, egui::Modifiers::NONE)
        } else {
            egui::Event::Text(ch.to_string())
        };
        frame(ed, ctx, vec![event]);
    }
}

/// Open a box (existing: select, then typing = write), set focus and put the caret at the end.
fn open(ed: &mut Editor, ctx: &egui::Context, x: f64, y: f64) {
    ed.open_text(x, y);
    frame(ed, ctx, vec![]);
    if ed.text_edit.as_ref().unwrap().mode == TextMode::Selected {
        frame(ed, ctx, vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
    }
    frame(ed, ctx, vec![]);
    let draft = ed.text_edit.as_mut().unwrap();
    let n = draft.value.text.chars().count();
    let st = kritzel_core::text::edit::EditState::new(draft.runs.clone(), n, n);
    draft.apply(ctx, st);
    frame(ed, ctx, vec![]);
}

fn close(ed: &mut Editor, ctx: &egui::Context) -> Text {
    frame(ed, ctx, vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert!(ed.text_edit.is_none());
    let Some(Element::Text(t)) = ed.elements().last() else {
        panic!("Textfeld erwartet")
    };
    t.clone()
}

/// Defaults of the text tool row (user request 2026-11-30): a new box starts bold, italic and centered as chosen.
#[test]
fn new_text_boxes_take_the_default_style_and_alignment() {
    let mut ed = editor_with(json!([]));
    ed.text_bold = true;
    ed.text_italic = true;
    ed.text_align = kritzel_core::text::format::Align::Center;
    ed.text_size = 22.0;
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 60.0);
    type_text(&mut ed, &ctx, "Hallo");
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "Hallo");
    assert_eq!(t.extra["rt"], json!([{ "s": "Hallo", "b": 1, "i": 1 }]));
    assert_eq!(t.extra["al"], json!("c"));
    assert_eq!(t.size, 22.0 * ed.page_scale());
}

#[test]
fn formatierung_bleibt_beim_tippen_erhalten() {
    let mut ed = editor_with(json!([{
        "t": "x", "id": "t1", "text": "Hallo Welt", "x": 20, "y": 30, "size": 20, "c": -16777216,
        "rt": [{ "s": "Hallo", "b": 1 }, { "s": " Welt" }], "al": "c", "fremd": 7
    }]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 25.0, 35.0);
    type_text(&mut ed, &ctx, "!");
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "Hallo Welt!");
    assert_eq!(
        t.extra["rt"],
        json!([{ "s": "Hallo", "b": 1 }, { "s": " Welt!" }])
    );
    assert_eq!(
        (t.extra["al"].clone(), t.extra["fremd"].clone()),
        (json!("c"), json!(7))
    );
}

#[test]
fn unformatiertes_feld_bleibt_ohne_zusatzfelder() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 50.0);
    type_text(&mut ed, &ctx, "Neu");
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "Neu");
    assert!(t.extra.is_empty(), "kein rt für reinen Text: {:?}", t.extra);
}

#[test]
fn listen_beim_tippen_und_tab() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 50.0);
    type_text(&mut ed, &ctx, "- eins\nzwei\n\n1. a\nb");
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
    );
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "• eins\n• zwei\n1. a\n   a. b");
}

#[test]
fn pfeil_und_ruecktaste_direkt_danach() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 50.0);
    type_text(&mut ed, &ctx, "a -> b =>");
    assert_eq!(ed.text_edit.as_ref().unwrap().value.text, "a → b ⇒");
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::Backspace, egui::Modifiers::NONE)],
    );
    assert_eq!(ed.text_edit.as_ref().unwrap().value.text, "a → b =>");
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::Backspace, egui::Modifiers::NONE)],
    );
    assert_eq!(
        ed.text_edit.as_ref().unwrap().value.text,
        "a → b =",
        "danach normal löschen"
    );
}

#[test]
fn strg_b_ohne_markierung_fuer_das_ganze_feld() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 50.0);
    type_text(&mut ed, &ctx, "fett");
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::B, egui::Modifiers::COMMAND)],
    );
    let t = close(&mut ed, &ctx);
    assert_eq!(t.extra["rt"], json!([{ "s": "fett", "b": 1 }]));
}

#[test]
fn leiste_erscheint_ueber_dem_feld_und_gehoert_zum_feld() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 300.0);
    let draft = ed.text_edit.as_ref().unwrap();
    let (bar, field) = (draft.toolbar_rect.unwrap(), draft.screen_rect.unwrap());
    assert!(
        bar.bottom() <= field.top(),
        "Leiste über dem Feld: {bar:?} / {field:?}"
    );
    assert!(
        ed.text_input_contains(bar.center(), &|x, y| {
            let v = ed.view(ed.canvas_rect.unwrap());
            v.to_screen(x, y)
        }),
        "Antippen der Leiste beendet das Feld nicht"
    );
}

#[test]
fn befehle_der_leiste_werden_gespeichert() {
    use kritzel_core::text::command::TextCommand;
    use kritzel_core::text::{Align, Border, BorderStyle, FontKey};
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 300.0);
    type_text(&mut ed, &ctx, "Notiz");
    let draft = ed.text_edit.as_mut().unwrap();
    for cmd in [
        TextCommand::Align(Align::Center),
        TextCommand::Background(Some(-1376)),
        TextCommand::Shadow(true),
        TextCommand::Font(Some(FontKey::Hand)),
        TextCommand::Border(Some(Border {
            w: 2.0,
            c: -16777216,
            s: BorderStyle::Dot,
        })),
    ] {
        draft.command(&ctx, cmd);
    }
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "Notiz");
    assert_eq!(t.extra["al"], json!("c"));
    assert_eq!(
        (t.extra["bg"].clone(), t.extra["sh"].clone()),
        (json!(-1376), json!(1))
    );
    assert_eq!(t.extra["f"], json!("hand"));
    assert_eq!(t.extra["bd"], json!({ "w": 2, "c": -16777216, "s": "dot" }));
    assert!(
        !t.extra.contains_key("rt"),
        "keine Stücke nötig: {:?}",
        t.extra
    );
}

fn one_field() -> Editor {
    editor_with(json!([{
        "t": "x", "id": "t1", "text": "Feld", "x": 100, "y": 200, "size": 20, "c": -16777216
    }]))
}

fn pointer(events: &mut Vec<egui::Event>, pos: egui::Pos2, pressed: Option<bool>) {
    events.push(egui::Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
}

#[test]
fn vorhandenes_feld_wird_ausgewaehlt_pfeile_schieben_entf_loescht() {
    let mut ed = one_field();
    let ctx = egui::Context::default();
    ed.open_text(105.0, 205.0);
    frame(&mut ed, &ctx, vec![]);
    assert_eq!(ed.text_edit.as_ref().unwrap().mode, TextMode::Selected);
    assert!(
        ed.text_edit.as_ref().unwrap().toolbar_rect.is_some(),
        "Leiste auch im ausgewählten Zustand"
    );
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::ArrowRight, egui::Modifiers::NONE)],
    );
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::ArrowDown, egui::Modifiers::SHIFT)],
    );
    let t = close(&mut ed, &ctx);
    assert_eq!((t.x, t.y, t.text.as_str()), (101.0, 210.0, "Feld"));
    assert_eq!(ed.undo.len(), 1, "ein Rückgängig-Schritt");

    ed.open_text(105.0, 215.0);
    frame(&mut ed, &ctx, vec![]);
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::Delete, egui::Modifiers::NONE)],
    );
    assert!(ed.text_edit.is_none());
    assert!(ed.elements().is_empty(), "Entf löscht das ausgewählte Feld");
}

#[test]
fn nochmals_antippen_schreibt_an_der_stelle() {
    let mut ed = one_field();
    let ctx = egui::Context::default();
    ed.open_text(105.0, 205.0);
    frame(&mut ed, &ctx, vec![]);
    let field = ed.text_edit.as_ref().unwrap().screen_rect.unwrap();
    // Tap at the far left of the box: caret before the first character.
    let at = field.left_center() + vec2(1.0, 0.0);
    let mut ev = Vec::new();
    pointer(&mut ev, at, Some(true));
    frame(&mut ed, &ctx, ev);
    let mut ev = Vec::new();
    pointer(&mut ev, at, Some(false));
    frame(&mut ed, &ctx, ev);
    assert_eq!(ed.text_edit.as_ref().unwrap().mode, TextMode::Writing);
    frame(&mut ed, &ctx, vec![]);
    frame(&mut ed, &ctx, vec![]);
    type_text(&mut ed, &ctx, "X");
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "XFeld");
}

#[test]
fn rechter_griff_zieht_die_breite() {
    let mut ed = one_field();
    let ctx = egui::Context::default();
    ed.open_text(105.0, 205.0);
    frame(&mut ed, &ctx, vec![]);
    let field = ed.text_edit.as_ref().unwrap().screen_rect.unwrap();
    let grip = field.right_center() + vec2(5.0, 0.0);
    let mut ev = Vec::new();
    pointer(&mut ev, grip, Some(true));
    frame(&mut ed, &ctx, ev);
    for k in 1..=10 {
        let mut ev = Vec::new();
        pointer(&mut ev, grip + vec2(10.0 * k as f32, 0.0), None);
        frame(&mut ed, &ctx, ev);
    }
    let mut ev = Vec::new();
    pointer(&mut ev, grip + vec2(100.0, 0.0), Some(false));
    frame(&mut ed, &ctx, ev);
    let zoom = ed.zoom as f64;
    let t = close(&mut ed, &ctx);
    let w = t.extra["w"].as_f64().expect("Breite gesetzt");
    let before = field.width() as f64 / zoom;
    assert!(
        (w - (before + 100.0 / zoom)).abs() < 1.0,
        "w={w}, vorher={before}"
    );
    assert_eq!((t.x, t.y), (100.0, 200.0), "Lage bleibt");
}

fn undo_key(ed: &mut Editor, ctx: &egui::Context, redo: bool) {
    let m = if redo {
        egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT)
    } else {
        egui::Modifiers::COMMAND
    };
    frame(ed, ctx, vec![key(egui::Key::Z, m)]);
}

fn runs_text(ed: &Editor) -> (String, bool) {
    let d = ed.text_edit.as_ref().unwrap();
    (
        d.value.text.clone(),
        d.runs.iter().all(|r| r.style.b) && !d.runs.is_empty(),
    )
}

#[test]
fn rueckgaengig_im_feld_tippen_ein_schritt_formatieren_eigener_schritt() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 50.0);
    type_text(&mut ed, &ctx, "ab");
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::B, egui::Modifiers::COMMAND)],
    );
    assert_eq!(runs_text(&ed), ("ab".into(), true));
    undo_key(&mut ed, &ctx, false);
    assert_eq!(
        runs_text(&ed),
        ("ab".into(), false),
        "Fett zurück, Text bleibt"
    );
    undo_key(&mut ed, &ctx, false);
    assert_eq!(runs_text(&ed).0, "", "schnelles Tippen = ein Schritt");
    undo_key(&mut ed, &ctx, true);
    assert_eq!(runs_text(&ed), ("ab".into(), false));
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::Y, egui::Modifiers::COMMAND)],
    );
    assert_eq!(
        runs_text(&ed),
        ("ab".into(), true),
        "Strg+Y wiederholt auch"
    );
    // Keep typing after undo: formatting is preserved.
    type_text(&mut ed, &ctx, "c");
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "abc");
    assert_eq!(t.extra["rt"], json!([{ "s": "abc", "b": 1 }]));
    assert_eq!(ed.undo.len(), 1, "auf der Seite ein Schritt");
}

#[test]
fn rueckgaengig_im_ausgewaehlten_zustand_und_breite_automatisch() {
    use kritzel_core::text::command::TextCommand;
    let mut ed = editor_with(json!([{
        "t": "x", "id": "t1", "text": "Feld", "x": 100, "y": 200, "size": 20, "c": -16777216, "w": 150
    }]));
    let ctx = egui::Context::default();
    ed.open_text(105.0, 205.0);
    frame(&mut ed, &ctx, vec![]);
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::ArrowRight, egui::Modifiers::SHIFT)],
    );
    assert_eq!(ed.text_edit.as_ref().unwrap().value.x, 110.0);
    undo_key(&mut ed, &ctx, false);
    assert_eq!(ed.text_edit.as_ref().unwrap().value.x, 100.0);
    ed.text_edit
        .as_mut()
        .unwrap()
        .command(&ctx, TextCommand::Width(None));
    frame(&mut ed, &ctx, vec![]);
    let t = close(&mut ed, &ctx);
    assert_eq!((t.x, t.text.as_str()), (100.0, "Feld"));
    assert!(
        !t.extra.contains_key("w"),
        "Breite automatisch: {:?}",
        t.extra
    );
}

#[test]
fn kopieren_und_einfuegen_im_feld_behaelt_formatierung() {
    use kritzel_core::text::edit::EditState;
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 50.0);
    type_text(&mut ed, &ctx, "ab ");
    // Select "ab" and make it bold, then copy.
    let draft = ed.text_edit.as_mut().unwrap();
    let st = EditState::new(draft.runs.clone(), 0, 2);
    draft.apply(&ctx, st);
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::B, egui::Modifiers::COMMAND)],
    );
    frame(&mut ed, &ctx, vec![egui::Event::Copy]);
    // Caret to the end, paste our own text: with formatting.
    let draft = ed.text_edit.as_mut().unwrap();
    let st = EditState::new(draft.runs.clone(), 3, 3);
    draft.apply(&ctx, st);
    frame(&mut ed, &ctx, vec![]);
    frame(&mut ed, &ctx, vec![egui::Event::Paste("ab".into())]);
    // Foreign text: plain, in the style at that position (egui pastes it itself).
    frame(&mut ed, &ctx, vec![egui::Event::Paste("!".into())]);
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "ab ab!");
    assert_eq!(
        t.extra["rt"],
        json!([{ "s": "ab", "b": 1 }, { "s": " " }, { "s": "ab!", "b": 1 }])
    );
}

#[test]
fn ausgewaehltes_feld_kopieren_ausschneiden_und_in_neues_feld_einfuegen() {
    let mut ed = editor_with(json!([{
        "t": "x", "id": "t1", "text": "Feld", "x": 100, "y": 200, "size": 20, "c": -16777216,
        "rt": [{ "s": "Fe", "i": 1 }, { "s": "ld" }]
    }]));
    let ctx = egui::Context::default();
    ed.open_text(105.0, 205.0);
    frame(&mut ed, &ctx, vec![]);
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::ArrowRight, egui::Modifiers::NONE)],
    );
    frame(&mut ed, &ctx, vec![egui::Event::Cut]);
    assert!(ed.text_edit.is_none(), "Feld übernommen und geschlossen");
    assert!(ed.elements().is_empty(), "ausgeschnitten");
    let clip = ed.clipboard.as_ref().expect("Seiten-Zwischenablage");
    let [Element::Text(copied)] = clip.elements.as_slice() else {
        panic!("ein Textfeld erwartet")
    };
    assert_eq!(copied.x, 101.0, "mit der Änderung aus dem Entwurf");
    // Paste as text into a new box: with formatting.
    open(&mut ed, &ctx, 40.0, 400.0);
    frame(&mut ed, &ctx, vec![egui::Event::Paste("Feld".into())]);
    let t = close(&mut ed, &ctx);
    assert_eq!(t.text, "Feld");
    assert_eq!(t.extra["rt"], json!([{ "s": "Fe", "i": 1 }, { "s": "ld" }]));
}

#[test]
fn leiste_ist_ausgeblendet_solange_einstellungen_offen_sind() {
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 300.0);
    assert!(ed.text_edit.as_ref().unwrap().toolbar_rect.is_some());
    ed.input_blocked = true;
    frame(&mut ed, &ctx, vec![]);
    let draft = ed.text_edit.as_ref().expect("Textfeld bleibt offen");
    assert_eq!(draft.toolbar_rect, None, "Leiste nicht gezeichnet");
    ed.input_blocked = false;
    frame(&mut ed, &ctx, vec![]);
    assert!(
        ed.text_edit.as_ref().unwrap().toolbar_rect.is_some(),
        "danach wieder da"
    );
}

#[test]
fn new_text_fields_use_the_font_from_the_settings() {
    let mut ed = editor_with(serde_json::json!([]));
    ed.text_font = Some(FontKey::Hand);
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 50.0, 60.0);
    type_text(&mut ed, &ctx, "Hallo");
    let text = close(&mut ed, &ctx);
    assert_eq!(text.text, "Hallo");
    assert_eq!(TextFormat::read(&text).font, Some(FontKey::Hand));
    // Without an explicit choice: default font, no field `f`.
    ed.text_font = None;
    open(&mut ed, &ctx, 50.0, 300.0);
    type_text(&mut ed, &ctx, "Zwei");
    let plain = close(&mut ed, &ctx);
    assert!(!plain.extra.contains_key("f"));
}

/// User request, 2026-11-09: selecting and writing are the same selection. A text box selected with the hand
/// is selected as with the text tool (same frame, same bar); tapping next to it ends it.
#[test]
fn a_text_box_selected_with_the_hand_is_the_same_selection_as_with_the_text_tool() {
    let mut ed = editor_for(
        json!([{"t": "x", "id": "t1", "text": "Hallo", "x": 20, "y": 30, "size": 20, "c": -16777216}]),
        Tool::Hand,
    );
    let ctx = egui::Context::default();
    ed.sel = vec!["t1".into()];
    frame(&mut ed, &ctx, vec![]);
    let draft = ed.text_edit.as_ref().expect("Textfeld ausgewählt");
    assert_eq!(draft.mode, TextMode::Selected);
    assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("t1"));
    assert!(ed.sel.is_empty(), "keine zweite Objektauswahl daneben");
    frame(&mut ed, &ctx, vec![]);
    assert!(
        ed.text_edit.as_ref().unwrap().toolbar_rect.is_some(),
        "die Text-Leiste erscheint"
    );
    // Press far away: the selection ends, the box stays unchanged.
    let far = egui::pos2(420.0, 420.0);
    for phase in [crate::pen::Phase::Down, crate::pen::Phase::Up] {
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![super::super::test_util::pen(phase, far)],
        );
    }
    assert!(ed.text_edit.is_none());
    assert!(matches!(&ed.elements()[0], Element::Text(t) if t.text == "Hallo" && t.x == 20.0));
    // Locked boxes stay an ordinary object selection.
    ed.elements_mut()[0] = serde_json::from_value(
        json!({"t": "x", "id": "t1", "text": "Hallo", "x": 20, "y": 30, "size": 20, "c": -16777216, "lk": true}),
    )
    .unwrap();
    ed.sel = vec!["t1".into()];
    frame(&mut ed, &ctx, vec![]);
    assert!(ed.text_edit.is_none());
}

/// Drag the mouse from `from` to `to`, with real egui events over several frames.
fn mouse_drag(ed: &mut Editor, ctx: &egui::Context, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(ed, ctx, vec![egui::Event::PointerMoved(from)]);
    frame(ed, ctx, vec![button(from, true)]);
    for i in 1..=4 {
        let p = from + (to - from) * (i as f32 / 4.0);
        frame(ed, ctx, vec![egui::Event::PointerMoved(p)]);
    }
    frame(ed, ctx, vec![button(to, false)]);
    frame(ed, ctx, vec![]);
}

/// User report 2026-12-15: a text box could be dragged off the page, out of the canvas and over the app's bars.
/// Dragging, the side handles and the arrow keys stop at the page edge.
#[test]
fn a_text_box_stays_on_its_page() {
    let mut ed = editor_with(json!([{
        "t": "x", "id": "t1", "text": "Hallo", "x": 20, "y": 30, "size": 20, "c": -16777216
    }]));
    let ctx = egui::Context::default();
    ed.open_text(25.0, 35.0);
    frame(&mut ed, &ctx, vec![]);
    frame(&mut ed, &ctx, vec![]);
    let field = ed.text_edit.as_ref().unwrap().screen_rect.unwrap();
    // Up and to the left, far beyond the page: it stops at the top left corner.
    mouse_drag(
        &mut ed,
        &ctx,
        field.center(),
        field.center() - vec2(400.0, 400.0),
    );
    let draft = ed.text_edit.as_ref().unwrap();
    assert_eq!((draft.value.x, draft.value.y), (0.0, 0.0));
    // The arrow keys do not push it out either.
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::ArrowLeft, egui::Modifiers::SHIFT)],
    );
    frame(
        &mut ed,
        &ctx,
        vec![key(egui::Key::ArrowUp, egui::Modifiers::NONE)],
    );
    let draft = ed.text_edit.as_ref().unwrap();
    assert_eq!((draft.value.x, draft.value.y), (0.0, 0.0));
    // To the right: its right edge stops at the page edge (600).
    let field = draft.screen_rect.unwrap();
    mouse_drag(
        &mut ed,
        &ctx,
        field.center(),
        field.center() + vec2(2000.0, 0.0),
    );
    let draft = ed.text_edit.as_ref().unwrap();
    let zoom = ed.zoom as f64;
    let w = draft.screen_rect.unwrap().width() as f64 / zoom;
    assert!(
        (draft.value.x + w - 600.0).abs() < 1.0,
        "right edge at the page edge: {} + {w}",
        draft.value.x
    );
    // The left handle cannot widen it past the left page edge.
    let field = draft.screen_rect.unwrap();
    let left = field.left_center() - vec2(5.0, 0.0);
    mouse_drag(&mut ed, &ctx, left, left - vec2(3000.0, 0.0));
    let draft = ed.text_edit.as_ref().unwrap();
    assert!(draft.value.x >= 0.0, "{}", draft.value.x);
    let width = draft.format.width.expect("fixed width");
    assert!(
        draft.value.x + width <= 600.5,
        "{} + {width}",
        draft.value.x
    );
    let t = close(&mut ed, &ctx);
    assert!(t.x >= 0.0 && t.y >= 0.0);
}

/// User request, 2026-11-09: enlarge the whole box at the corner, only make room at the sides.
#[test]
fn corner_scales_the_whole_text_box_sides_only_make_room() {
    let mut ed = editor_with(json!([{
        "t": "x", "id": "t1", "text": "Hallo", "x": 20, "y": 30, "size": 20, "c": -16777216,
        "rt": [{ "s": "Hal" }, { "s": "lo", "sz": 30 }]
    }]));
    let ctx = egui::Context::default();
    ed.open_text(25.0, 35.0);
    frame(&mut ed, &ctx, vec![]);
    frame(&mut ed, &ctx, vec![]);
    let field = ed.text_edit.as_ref().unwrap().screen_rect.unwrap();
    // Bottom right corner diagonally outward: everything gets larger, top left stays.
    let corner = field.right_bottom() + vec2(5.0, 5.0);
    mouse_drag(&mut ed, &ctx, corner, corner + field.size());
    let draft = ed.text_edit.as_ref().unwrap();
    assert!(
        draft.value.size > 30.0,
        "Feldgrösse wächst: {}",
        draft.value.size
    );
    let big = draft.runs.iter().find_map(|r| r.style.sz).unwrap();
    assert!(big > 45.0, "eigene Zeichengrösse wächst mit: {big}");
    assert_eq!((draft.value.x, draft.value.y), (20.0, 30.0));
    let size = draft.value.size;
    // Drag right: only wider, the font stays.
    let field = draft.screen_rect.unwrap();
    let right = field.right_center() + vec2(5.0, 0.0);
    mouse_drag(&mut ed, &ctx, right, right + vec2(120.0, 0.0));
    let draft = ed.text_edit.as_ref().unwrap();
    assert_eq!(draft.value.size, size);
    assert!(draft.format.width.is_some());
    // Drag down: space below the text, the font stays.
    let field = draft.screen_rect.unwrap();
    let bottom = field.center_bottom() + vec2(0.0, 5.0);
    mouse_drag(&mut ed, &ctx, bottom, bottom + vec2(0.0, 80.0));
    let draft = ed.text_edit.as_ref().unwrap();
    assert_eq!(draft.value.size, size);
    let height = draft.format.height.expect("Mindesthöhe gesetzt");
    assert!(height > field.height() as f64, "höher als vorher: {height}");
    let t = close(&mut ed, &ctx);
    assert_eq!(t.extra["mh"], height);
}

/// User finding, 2026-11-09: a bar button takes focus away from the box, and egui clears the selection.
/// The command must still format only the selected word, and the selection must remain afterwards.
#[test]
fn toolbar_buttons_format_only_the_marked_word_after_focus_moves_to_the_button() {
    use kritzel_core::text::command::{StyleFlag, TextCommand};
    let mut ed = editor_with(json!([]));
    let ctx = egui::Context::default();
    open(&mut ed, &ctx, 40.0, 300.0);
    type_text(&mut ed, &ctx, "Hallo Welt");
    // Select "Welt" while the box has focus.
    let draft = ed.text_edit.as_mut().unwrap();
    let runs = draft.runs.clone();
    draft.apply(&ctx, kritzel_core::text::edit::EditState::new(runs, 6, 10));
    frame(&mut ed, &ctx, vec![]);
    // Press a button: the box loses focus, egui clears the selection.
    let id = ed.text_edit.as_ref().unwrap().input_id;
    ctx.memory_mut(|m| m.surrender_focus(id));
    frame(&mut ed, &ctx, vec![]);
    frame(&mut ed, &ctx, vec![]);
    let collapsed = egui::TextEdit::load_state(&ctx, id)
        .and_then(|s| s.cursor.char_range())
        .is_none_or(|r| r.is_empty());
    assert!(
        collapsed,
        "Voraussetzung: egui hat die Markierung aufgehoben"
    );
    ed.text_edit
        .as_mut()
        .unwrap()
        .command(&ctx, TextCommand::Toggle(StyleFlag::Bold));
    let draft = ed.text_edit.as_ref().unwrap();
    let bold: String = draft
        .runs
        .iter()
        .filter(|r| r.style.b)
        .map(|r| r.s.as_str())
        .collect();
    assert_eq!(
        bold, "Welt",
        "nur das markierte Wort ist fett: {:?}",
        draft.runs
    );
    assert_eq!(
        draft.marking,
        Some((6, 10)),
        "Markierung bleibt für den nächsten Knopf"
    );
    // Like the bar: focus back to the box, a few frames, then the next button.
    ed.text_edit.as_mut().unwrap().focus = true;
    for _ in 0..3 {
        frame(&mut ed, &ctx, vec![]);
    }
    ctx.memory_mut(|m| m.surrender_focus(id));
    frame(&mut ed, &ctx, vec![]);
    frame(&mut ed, &ctx, vec![]);
    ed.text_edit
        .as_mut()
        .unwrap()
        .command(&ctx, TextCommand::Toggle(StyleFlag::Italic));
    let draft = ed.text_edit.as_ref().unwrap();
    let styled = |f: fn(&kritzel_core::text::Run) -> bool| -> String {
        draft
            .runs
            .iter()
            .filter(|r| f(r))
            .map(|r| r.s.as_str())
            .collect()
    };
    assert_eq!(
        styled(|r| r.style.i),
        "Welt",
        "zweiter Knopf: nur das Wort kursiv: {:?}",
        draft.runs
    );
    assert_eq!(styled(|r| r.style.b), "Welt", "fett bleibt nur beim Wort");
}

/// User finding, 2026-11-09: in the text tool the mouse dragged a selection rectangle around a text box while
/// another one was still open. Afterwards there were two bars and the old frame. Now the open box ends on the press,
/// and the framed one becomes the same text selection as when tapped.
#[test]
fn mouse_rectangle_in_the_text_tool_leaves_one_text_selection() {
    let mut ed = editor_with(json!([
        {"t": "x", "id": "a", "text": "Erstes", "x": 20, "y": 30, "size": 20, "c": -16777216},
        {"t": "x", "id": "b", "text": "Zweites", "x": 20, "y": 300, "size": 20, "c": -16777216}
    ]));
    ed.stylus_only = true;
    let ctx = egui::Context::default();
    ed.open_text(25.0, 35.0);
    frame(&mut ed, &ctx, vec![]);
    assert_eq!(
        ed.text_edit.as_ref().unwrap().existing.as_ref().unwrap().id,
        "a"
    );
    // Rectangle around the second box, with the mouse.
    let mouse = |phase, pos| crate::pen::Sample {
        time_ms: None,
        captured_at: None,
        src: crate::pen::Source::Maus,
        phase,
        pos,
        pressure: 0.5,
    };
    let b = ed
        .elements()
        .iter()
        .find_map(|e| match e {
            Element::Text(t) if t.id == "b" => Some(t.clone()),
            _ => None,
        })
        .unwrap();
    let to_screen = |x: f64, y: f64| {
        egui::pos2(
            ed.offset.x + x as f32 * ed.zoom,
            ed.offset.y + y as f32 * ed.zoom,
        )
    };
    let (from, to) = (
        to_screen(b.x - 15.0, b.y - 15.0),
        to_screen(b.x + 200.0, b.y + 60.0),
    );
    let mid = from + (to - from) * 0.5;
    for (phase, pos) in [
        (crate::pen::Phase::Down, from),
        (crate::pen::Phase::Move, mid),
        (crate::pen::Phase::Move, to),
        (crate::pen::Phase::Up, to),
    ] {
        frame_with(&mut ed, &ctx, vec![], vec![mouse(phase, pos)]);
    }
    frame(&mut ed, &ctx, vec![]);
    let draft = ed
        .text_edit
        .as_ref()
        .expect("das umrahmte Feld ist ausgewählt");
    assert_eq!(draft.existing.as_ref().unwrap().id, "b");
    assert_eq!(draft.mode, TextMode::Selected);
    assert!(
        ed.sel.is_empty(),
        "keine zweite Objektauswahl mit eigener Leiste"
    );
}

/// User request, 2026-11-10: duplicate also applies to text boxes (previously grayed out in the text bar).
#[test]
fn duplicating_a_text_box_selects_an_offset_copy() {
    let mut ed = editor_for(
        json!([{"t": "x", "id": "t1", "text": "Hallo", "x": 20, "y": 30, "size": 20, "c": -16777216, "fremd": 7}]),
        Tool::Hand,
    );
    let ctx = egui::Context::default();
    ed.sel = vec!["t1".into()];
    frame(&mut ed, &ctx, vec![]);
    assert!(ed.text_edit.is_some(), "Textauswahl offen");
    ed.duplicate_text();
    frame(&mut ed, &ctx, vec![]);
    let texts: Vec<Text> = ed
        .elements()
        .iter()
        .filter_map(|e| match e {
            Element::Text(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 2, "Original und Kopie");
    let copy = texts.iter().find(|t| t.id != "t1").unwrap();
    assert_eq!(copy.text, "Hallo");
    assert_eq!(copy.extra["fremd"], 7, "Zusatzfelder kommen mit");
    assert!(copy.x > 20.0 && copy.y > 30.0, "versetzt daneben");
    let draft = ed.text_edit.as_ref().expect("die Kopie ist ausgewählt");
    assert_eq!(draft.existing.as_ref().unwrap().id, copy.id);
    assert_eq!(draft.mode, TextMode::Selected);
}
