//! Math mode in the editor: after every finished pen stroke the core (`kritzel_core::math_mode`) checks whether it
//! becomes a fraction bar, a root or a double underline, and the UI applies the plan as one undo step. Adjusted
//! characters carry a mark in the notebook (`math`); the flags are derived from it and thus survive restart, moving
//! and undo.
use super::*;
use kritzel_core::math_mode::{self as math, Ink};
use std::collections::HashSet;

/// Neighbors within this distance (page points) are included in the check.
const WINDOW: f64 = 150.0;

#[derive(Default)]
pub(super) struct MathState {
    /// Reason why nothing was adjusted last time (for debugging).
    pub(super) note: Option<String>,
    /// Individual math mode functions switched off (menu on long press on "Mathe"). Default: all on.
    pub(super) no_root: bool,
    pub(super) no_bar: bool,
    pub(super) no_underline: bool,
    pub(super) no_equals: bool,
    pub(super) no_compare: bool,
    pub(super) no_implies: bool,
    pub(super) no_brackets: bool,
}

fn pts_f32(p: &[f64]) -> Vec<f32> {
    p.iter().map(|v| *v as f32).collect()
}

/// Handwritten example for the math mode preview in the settings (user feedback 2026-11-19: the old picture was no
/// real demonstration): a fraction with a slanted, too long bar, an equals sign of two crooked strokes, a root over
/// "x" and a double underline. Returns the raw strokes in writing order and the page after math mode, computed once
/// with the real rules of the core (`try_math`).
pub(crate) fn math_demo() -> &'static (Vec<Element>, Vec<Element>) {
    static DEMO: std::sync::OnceLock<(Vec<Element>, Vec<Element>)> = std::sync::OnceLock::new();
    DEMO.get_or_init(|| {
        const BLUE: u32 = 0xff4c95ff;
        let stroke = |id: &str, pts: &[(f64, f64)]| -> Element {
            // Hand-drawn: 10 points per segment with a slight tremor.
            let mut p = Vec::new();
            for (i, w) in pts.windows(2).enumerate() {
                for j in 0..10 {
                    let f = f64::from(j) / 10.0;
                    p.extend([
                        w[0].0 + (w[1].0 - w[0].0) * f,
                        w[0].1
                            + (w[1].1 - w[0].1) * f
                            + 0.25 * f64::from((i + j as usize) as i32 % 3 - 1),
                        0.55,
                    ]);
                }
            }
            let last = pts[pts.len() - 1];
            p.extend([last.0, last.1, 0.55]);
            serde_json::from_value(serde_json::json!({
                "t":"s","id":id,"pen":"FOUNTAIN","c":BLUE as i32,"w":1.4,"p":p
            }))
            .expect("Strich")
        };
        let ink = super::handwriting::ink;
        // Order as a hand writes it, so that every rule shows: numerator "x²", a crooked bar, denominator "2x" (the
        // bar straightens), "+1" after the numerator (the bar grows with it), equals sign, "x" with a root sign around
        // it (the root wraps it), double underline below.
        // Spacing as on paper: numerator and denominator a few points above and below the bar.
        let numerator = ink("zaehler", "x²+1", 100.0, 238.0, 22.0, BLUE);
        let first = super::handwriting::script("x²", 100.0, 238.0, 22.0).len();
        let mut strokes: Vec<Element> = numerator[..first].to_vec();
        strokes.push(stroke(
            "bruch",
            &[(92.0, 248.0), (112.0, 246.5), (136.0, 244.5)],
        ));
        strokes.extend(ink("nenner", "2x", 104.0, 270.0, 22.0, BLUE));
        strokes.extend(numerator[first..].iter().cloned().map(|mut e| {
            if let Element::Stroke(s) = &mut e {
                s.id = s.id.replace("zaehler", "zaehler2");
            }
            e
        }));
        strokes.push(stroke("gleich1", &[(206.0, 243.0), (228.0, 241.5)]));
        strokes.push(stroke("gleich2", &[(207.0, 253.0), (230.0, 252.0)]));
        // "x" first, then the root sign around it in one stroke: short tick, down into the V, up to the overbar,
        // along it and a small drop at the end.
        strokes.extend(ink("radikand", "x", 266.0, 254.0, 22.0, BLUE));
        strokes.push(stroke(
            "wurzel",
            &[
                (250.0, 248.5),
                (253.5, 246.0),
                (258.5, 256.0),
                (263.5, 236.5),
                (278.0, 237.5),
                (293.0, 236.5),
                (293.5, 240.5),
            ],
        ));
        // Result double underlined: two crooked lines directly below the root.
        strokes.push(stroke(
            "unter1",
            &[(250.0, 261.0), (266.0, 263.0), (283.0, 260.5)],
        ));
        strokes.push(stroke(
            "unter2",
            &[(251.0, 267.5), (268.0, 269.5), (285.0, 268.0)],
        ));
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "mathe-vorschau", "pages": [{"id": "p", "w": 600, "h": 800, "tpl": "BLANK"}]
        }))
        .expect("Seite");
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.math_mode = true;
        for st in &strokes {
            if !ed.try_math(st) {
                ed.append_element(st.clone());
            }
        }
        (strokes, ed.elements().to_vec())
    })
}

/// Automatic cleanup works with handwritten ink. A patterned pen is an explicit visual choice.
fn math_ink(stroke: &kritzel_core::model::Stroke) -> bool {
    stroke.pen != "HIGHLIGHTER" && crate::ink::dash_kind(stroke.d) == 0
}

impl Editor {
    /// Takes over the taught examples from the settings text. Reads only when the text changed (cheap per frame).
    pub fn sync_templates(&mut self, text: &str) {
        if self.templates_src != text {
            self.templates_src = text.to_string();
            self.templates =
                std::sync::Arc::new(kritzel_core::stroke_template::TemplateSet::from_json(text));
        }
    }

    /// Does the stroke go through math mode? Then it has been taken over and the caller does nothing more.
    pub(super) fn try_math(&mut self, element: &Element) -> bool {
        let Element::Stroke(s) = element else {
            return false;
        };
        if !self.math_mode || !math_ink(s) || s.p.len() < 6 {
            return false;
        }
        let new = Ink::new(&s.id, pts_f32(&s.p));
        let (pad_l, pad_t, pad_r, pad_b) = (
            f64::from(new.l) - WINDOW,
            f64::from(new.t) - WINDOW,
            f64::from(new.r) + WINDOW,
            f64::from(new.b) + WINDOW,
        );
        // Filter by extent first, then copy: on full pages, otherwise every lift-off converted all
        // strokes of the page into new point lists.
        let near = |p: &[f64]| {
            let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for q in p.as_chunks::<3>().0 {
                l = l.min(q[0]);
                r = r.max(q[0]);
                t = t.min(q[1]);
                b = b.max(q[1]);
            }
            r >= pad_l && l <= pad_r && b >= pad_t && t <= pad_b
        };
        let mut ink: Vec<Ink> = self
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Stroke(o) if math_ink(o) && o.p.len() >= 3 && near(&o.p) => Some(o),
                _ => None,
            })
            .map(|o| Ink::new(&o.id, pts_f32(&o.p)))
            .filter(|i| {
                f64::from(i.r) >= pad_l
                    && f64::from(i.l) <= pad_r
                    && f64::from(i.b) >= pad_t
                    && f64::from(i.t) <= pad_b
            })
            .collect();
        ink.push(new.clone());
        let session = math::session_of(self.elements());
        let (plan, note) = math::process_with(
            &new,
            &ink,
            &session.bars,
            &session.roots,
            &session.locked,
            &self.templates,
        );
        self.math.note = note;
        let Some(plan) = plan else {
            return false;
        };
        // Switched-off functions: the stroke stays ordinary writing.
        use math::CompareSign;
        let off = match plan.sign {
            CompareSign::Equals => self.math.no_equals,
            CompareSign::Compare => self.math.no_compare,
            CompareSign::Implies => self.math.no_implies,
            CompareSign::None => plan.outs.iter().any(|out| {
                (out.is_root && self.math.no_root)
                    || (out.is_stroke && !out.is_root && self.math.no_underline)
                    || (!out.is_root && !out.is_stroke && self.math.no_bar)
            }),
        };
        if off {
            return false;
        }
        self.apply_math_plan(s, plan);
        true
    }

    /// Menu on long press (or right-click) on "Mathe": switch functions on and off individually.
    pub(super) fn math_menu_items(&mut self, ui: &mut Ui, th: &Theme) {
        ui.label(crate::i18n::t("Mathe-Modus: Das wird angepasst"));
        let (mut root, mut bar, mut under) = (
            !self.math.no_root,
            !self.math.no_bar,
            !self.math.no_underline,
        );
        ui.checkbox(&mut bar, crate::i18n::t("Bruchstriche"));
        ui.checkbox(&mut root, crate::i18n::t("Wurzeln"));
        ui.checkbox(&mut under, crate::i18n::t("Doppelte Unterstreichung"));
        self.math.no_root = !root;
        self.math.no_bar = !bar;
        self.math.no_underline = !under;
        ui.separator();
        let (mut eq, mut cmp, mut imp, mut br) = (
            !self.math.no_equals,
            !self.math.no_compare,
            !self.math.no_implies,
            !self.math.no_brackets,
        );
        ui.checkbox(&mut eq, crate::i18n::t("Gleich (=): zwei Striche untereinander"))
            .on_hover_text(crate::i18n::t("Zwei kurze Striche ohne Schrift darüber und darunter werden ein sauberes Gleichheitszeichen"));
        ui.checkbox(&mut cmp, crate::i18n::t("Grösser/Kleiner gleich (≥ ≤)"))
            .on_hover_text(crate::i18n::t(
                "Ein Winkel („>“ oder „<“) mit einem Strich darunter, in beliebiger Reihenfolge",
            ));
        ui.checkbox(&mut imp, crate::i18n::t("Gleichpfeil (⇒)"))
            .on_hover_text(crate::i18n::t(
                "Ein „>“ direkt hinter einem Gleichheitszeichen",
            ));
        ui.checkbox(&mut br, crate::i18n::t("Klammern (Zeichnen und Halten)"))
            .on_hover_text(crate::i18n::t(
                "Klammern, eckige und geschweifte Klammern, Betragsstriche per Halten erkennen",
            ));
        self.math.no_equals = !eq;
        self.math.no_compare = !cmp;
        self.math.no_implies = !imp;
        self.math.no_brackets = !br;
        pointer::menu_separator(ui, th);
        if pointer::menu_row(
            ui,
            &mut self.text_icons,
            th,
            "mi_Edit",
            "Zeichen anlernen …",
            "",
            true,
        )
        .on_hover_text(crate::i18n::t(
            "Schreibe Wurzel, Summe oder Klammern ein paar Mal, damit die App deine Handschrift erkennt",
        ))
        .clicked()
        {
            self.open_teach();
            ui.close();
        }
    }

    fn apply_math_plan(&mut self, s: &kritzel_core::model::Stroke, plan: math::Plan) {
        use kritzel_core::model::{Shape, Stroke};
        self.snapshot();
        self.selection_scene = None;
        // Pen, color and width from the replaced stroke, otherwise from the new one.
        let style_of = |elements: &[Element], id: &str| -> (String, i64, f64) {
            elements
                .iter()
                .find_map(|e| match e {
                    Element::Stroke(o) if o.id == id => Some((o.pen.clone(), o.c, o.w)),
                    _ => None,
                })
                .unwrap_or_else(|| (s.pen.clone(), s.c, s.w))
        };
        let mut remove: HashSet<String> = plan.remove.iter().cloned().collect();
        let mut added: Vec<Element> = Vec::new();
        if plan.keep_new {
            added.push(Element::Stroke(s.clone()));
        }
        for out in &plan.outs {
            let (pen, c, w) = match &out.replaces {
                Some(id) => {
                    remove.insert(id.clone());
                    style_of(self.elements(), id)
                }
                None => (s.pen.clone(), s.c, s.w),
            };
            self.next_id += 1;
            let id = format!("m{}-{}", now_ms(), self.next_id);
            if out.is_root || out.is_stroke {
                let p: Vec<f64> = out.pts.iter().map(|v| f64::from(*v)).collect();
                let mut extra = kritzel_core::model::Extra::default();
                math::set_mark(&mut extra, math::mark_of(out));
                added.push(Element::Stroke(Stroke {
                    id,
                    pen,
                    c,
                    w,
                    p,
                    d: None,
                    extra,
                }));
            } else {
                let p: Vec<f64> = out.pts.iter().map(|v| f64::from(*v)).collect();
                let mut extra = kritzel_core::model::Extra::default();
                math::set_mark(&mut extra, math::mark_of(out));
                added.push(Element::Shape(Shape {
                    id,
                    k: "LINE".into(),
                    pen,
                    c,
                    w,
                    p,
                    d: None,
                    f: None,
                    extra,
                }));
            }
        }
        if let Some(edge) = &mut self.endless_edge {
            added.iter().for_each(|e| edge.include_element(e));
        }
        let elements = self.elements_mut();
        elements.retain(|e| e.id().is_none_or(|id| !remove.contains(id)));
        elements.extend(added);
        let page = self.page_ref().id.clone();
        if let Some(preview) = self.strip_cache.get_mut(&page) {
            preview.invalidate();
        }
        self.strip_repaint = true;
        self.invalidate_shapes();
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_demo_is_tidied_by_the_real_math_mode() {
        let (before, after) = super::math_demo();
        for e in after {
            let mark = match e {
                Element::Stroke(s) => kritzel_core::math_mode::mark_in(&s.extra),
                Element::Shape(s) => kritzel_core::math_mode::mark_in(&s.extra),
                _ => None,
            };
            eprintln!("{:?} {:?}", e.id(), mark);
        }
        let ids: Vec<&str> = after.iter().filter_map(|e| e.id()).collect();
        assert!(!ids.contains(&"bruch"), "hand bar replaced: {ids:?}");
        assert!(!ids.contains(&"wurzel"), "hand root replaced: {ids:?}");
        let marks: Vec<_> = after
            .iter()
            .filter_map(|e| match e {
                Element::Stroke(s) => kritzel_core::math_mode::mark_in(&s.extra),
                Element::Shape(s) => kritzel_core::math_mode::mark_in(&s.extra),
                _ => None,
            })
            .collect();
        assert!(
            marks.len() >= 6,
            "bar, equals, root, two underlines: {marks:?}"
        );
        assert!(after.len() < before.len() + 3);
    }

    fn editor() -> Editor {
        let mut ed = Editor::new(
            KritzelFile::new(
                serde_json::from_value(serde_json::json!({
                    "id": "m", "title": "M", "pages": [{"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"}]
                }))
                .unwrap(),
            ),
            None,
        );
        ed.math_mode = true;
        ed
    }

    fn stroke(id: &str, pts: &[(f64, f64)]) -> Element {
        Element::Stroke(kritzel_core::model::Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: pts.iter().flat_map(|(x, y)| [*x, *y, 0.5]).collect(),
            d: None,
            extra: Default::default(),
        })
    }

    /// Digit as a zigzag in a frame.
    fn digit(id: &str, l: f64, t: f64, r: f64, b: f64) -> Element {
        let mut pts = Vec::new();
        let corners = [
            (l, t),
            (r, t + (b - t) / 3.0),
            (l, t + 2.0 * (b - t) / 3.0),
            (r, b),
        ];
        for w in corners.windows(2) {
            for k in 0..8 {
                let f = f64::from(k) / 8.0;
                pts.push((
                    w[0].0 + (w[1].0 - w[0].0) * f,
                    w[0].1 + (w[1].1 - w[0].1) * f,
                ));
            }
        }
        pts.push((r, b));
        stroke(id, &pts)
    }

    fn bar(id: &str, l: f64, r: f64, y: f64) -> Element {
        let pts: Vec<(f64, f64)> = (0..=40)
            .map(|k| {
                (
                    l + (r - l) * f64::from(k) / 40.0,
                    y + f64::from(k % 3) * 0.3,
                )
            })
            .collect();
        stroke(id, &pts)
    }

    #[test]
    fn a_fraction_bar_becomes_an_exact_line_in_one_undo_step() {
        let mut ed = editor();
        ed.append_element(digit("z1", 100.0, 100.0, 118.0, 130.0));
        ed.append_element(digit("z2", 124.0, 100.0, 142.0, 130.0));
        ed.append_element(digit("n1", 108.0, 160.0, 126.0, 190.0));
        let before = ed.elements().len();
        let b = bar("b", 80.0, 170.0, 145.0);
        assert!(ed.try_math(&b), "{:?}", ed.math.note);
        let lines: Vec<&Element> = ed
            .elements()
            .iter()
            .filter(|e| matches!(e, Element::Shape(s) if s.k == "LINE"))
            .collect();
        assert_eq!(lines.len(), 1);
        let Element::Shape(line) = lines[0] else {
            unreachable!()
        };
        assert_eq!(line.p[1], line.p[3], "exakt waagrecht");
        assert!(
            line.p[0] < 108.0 && line.p[2] > 142.0 && line.p[0] > 80.0,
            "{:?}",
            line.p
        );
        assert_eq!(
            ed.elements().len(),
            before + 1,
            "Zähler, Nenner und der neue Strich als Linie"
        );
        assert!(
            !ed.elements().iter().any(|e| e.id() == Some("b")),
            "der Handstrich ist ersetzt"
        );
        // One undo step restores the state before the stroke.
        ed.do_undo();
        assert_eq!(ed.elements().len(), before);
        assert!(!ed.elements().iter().any(|e| matches!(e, Element::Shape(_))));
    }

    #[test]
    fn later_solid_and_patterned_strokes_leave_the_previous_patterned_ink_intact() {
        for old_dash in 1..=3 {
            for new_dash in 0..=3 {
                let mut ed = editor();
                let mut first = bar("patterned", 100.0, 125.0, 100.0);
                if let Element::Stroke(stroke) = &mut first {
                    stroke.d = Some(old_dash);
                    stroke.c = 0xff2166c2_u32 as i32 as i64;
                }
                ed.append_element(first.clone());
                let mut later = bar("later", 101.0, 126.0, 108.0);
                if let Element::Stroke(stroke) = &mut later {
                    stroke.d = (new_dash != 0).then_some(new_dash);
                    stroke.c = 0xfff08d26_u32 as i32 as i64;
                }
                assert!(!ed.try_math(&later), "pattern {old_dash}, then {new_dash}");
                assert_eq!(ed.elements(), &[first]);
            }
        }

        // The same strokes, both solid, remain eligible for the equals-sign cleanup.
        let mut ed = editor();
        ed.append_element(bar("first", 100.0, 125.0, 100.0));
        assert!(ed.try_math(&bar("second", 101.0, 126.0, 108.0)));
    }

    #[test]
    fn patterned_strokes_keep_the_drawn_points_across_smoothing_and_math_settings() {
        let points: Vec<f64> = (0..12)
            .flat_map(|i| [f64::from(i) * 5.0, 120.0 + f64::from(i % 3), 0.5])
            .collect();
        for smoothing in 0..=3 {
            for dash in 1..=3 {
                for math_mode in [false, true] {
                    let mut ed = editor();
                    ed.smoothing = smoothing;
                    ed.math_mode = math_mode;
                    ed.pen_dash = dash;
                    ed.finish_live_stroke(
                        points.clone(),
                        kritzel_core::tip_gestures::TapResult::None,
                    );
                    let [Element::Stroke(saved)] = ed.elements() else {
                        panic!("one stroke expected");
                    };
                    assert_eq!(saved.d, Some(dash));
                    assert_eq!(saved.p, points);
                }
            }
        }
    }

    #[test]
    fn math_mode_off_or_highlighters_leave_strokes_alone() {
        let mut ed = editor();
        ed.append_element(digit("z1", 100.0, 100.0, 118.0, 130.0));
        ed.append_element(digit("n1", 100.0, 160.0, 118.0, 190.0));
        let b = bar("b", 80.0, 140.0, 145.0);
        ed.math_mode = false;
        assert!(!ed.try_math(&b));
        ed.math_mode = true;
        let Element::Stroke(mut hl) = b.clone() else {
            unreachable!()
        };
        hl.pen = "HIGHLIGHTER".into();
        assert!(!ed.try_math(&Element::Stroke(hl)));
        let dot = stroke("dot", &[(1.0, 1.0), (2.0, 2.0)]);
        assert!(!ed.try_math(&dot));
        assert!(
            ed.try_math(&b),
            "mit Mathe-Modus wird derselbe Strich zum Bruchstrich"
        );
    }

    #[test]
    fn two_short_lines_become_an_equals_sign_unless_switched_off() {
        let mut ed = editor();
        ed.math_mode = true;
        let first = bar("a", 100.0, 125.0, 100.0);
        ed.append_element(first);
        let second = bar("b", 101.0, 126.0, 108.0);
        ed.math.no_equals = true;
        assert!(!ed.try_math(&second), "aus: bleibt Schrift");
        ed.math.no_equals = false;
        assert!(ed.try_math(&second));
        let strokes = ed
            .elements()
            .iter()
            .filter(|e| matches!(e, Element::Stroke(_)))
            .count();
        assert_eq!(strokes, 2, "zwei saubere Striche");
        let ys: Vec<f64> = ed
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Stroke(s) => Some(s.p[1]),
                _ => None,
            })
            .collect();
        assert!((ys[1] - ys[0]).abs() > 2.0, "Abstand bleibt");
    }

    #[test]
    fn single_math_functions_can_be_switched_off_from_the_menu() {
        let mut ed = editor();
        ed.append_element(digit("z1", 100.0, 100.0, 118.0, 130.0));
        ed.append_element(digit("n1", 100.0, 160.0, 118.0, 190.0));
        let b = bar("b", 80.0, 140.0, 145.0);
        ed.math_mode = true;
        ed.math.no_bar = true;
        assert!(!ed.try_math(&b), "Bruchstriche aus: Strich bleibt Schrift");
        ed.math.no_bar = false;
        assert!(ed.try_math(&b));
    }

    #[test]
    fn writing_more_numerator_text_stretches_the_existing_bar() {
        let mut ed = editor();
        ed.append_element(digit("z1", 100.0, 100.0, 118.0, 130.0));
        ed.append_element(digit("n1", 100.0, 160.0, 118.0, 190.0));
        assert!(ed.try_math(&bar("b", 90.0, 128.0, 145.0)));
        let width = |ed: &Editor| match ed
            .elements()
            .iter()
            .find(|e| matches!(e, Element::Shape(_)))
        {
            Some(Element::Shape(s)) => s.p[2] - s.p[0],
            _ => 0.0,
        };
        let w0 = width(&ed);
        // Another digit to the right in the numerator: the bar is extended (a plan with `keep_new`).
        let more = digit("z2", 140.0, 100.0, 158.0, 130.0);
        ed.append_element(more.clone());
        assert!(ed.try_math(&more));
        assert!(width(&ed) > w0, "Strich länger: {} → {}", w0, width(&ed));
        assert!(
            ed.elements().iter().any(|e| e.id() == Some("z2")),
            "die Ziffer bleibt"
        );
        assert_eq!(
            ed.elements()
                .iter()
                .filter(|e| matches!(e, Element::Shape(_)))
                .count(),
            1
        );
    }

    #[test]
    fn adjusted_signs_keep_following_new_text_after_a_restart() {
        let mut ed = editor();
        ed.append_element(digit("z1", 100.0, 100.0, 118.0, 130.0));
        ed.append_element(digit("n1", 100.0, 160.0, 118.0, 190.0));
        assert!(ed.try_math(&bar("b", 90.0, 128.0, 145.0)));
        // "Restart": the same notebook is loaded into a new editor, without session state.
        let bytes = ed.file.write().unwrap();
        let mut again = Editor::new(KritzelFile::read(&bytes).unwrap(), None);
        again.math_mode = true;
        let width = |ed: &Editor| match ed
            .elements()
            .iter()
            .find(|e| matches!(e, Element::Shape(_)))
        {
            Some(Element::Shape(s)) => s.p[2] - s.p[0],
            _ => 0.0,
        };
        let w0 = width(&again);
        assert!(w0 > 0.0, "die Linie hat ihre Markierung behalten");
        let more = digit("z2", 140.0, 100.0, 158.0, 130.0);
        again.append_element(more.clone());
        assert!(again.try_math(&more));
        assert!(
            width(&again) > w0,
            "auch nach dem Neustart wächst der Strich mit"
        );
    }

    #[test]
    fn a_double_underline_stays_locked_after_a_restart() {
        let mut ed = editor();
        for i in 0..4 {
            ed.append_element(digit(
                &format!("w{i}"),
                100.0 + 34.0 * f64::from(i),
                100.0,
                120.0 + 34.0 * f64::from(i),
                130.0,
            ));
        }
        ed.append_element(bar("u1", 94.0, 240.0, 144.0));
        assert!(ed.try_math(&bar("u2", 98.0, 238.0, 154.0)));
        let locked = math::session_of(ed.elements()).locked.len();
        assert_eq!(locked, 2, "beide Linien sind gesperrt");
        let bytes = ed.file.write().unwrap();
        let again = Editor::new(KritzelFile::read(&bytes).unwrap(), None);
        assert_eq!(math::session_of(again.elements()).locked.len(), 2);
    }

    /// Taught examples reach the real pen-up path: a crooked root the rules refuse is cleaned only after the user
    /// taught it, and the examples travel through the settings text.
    #[test]
    fn a_taught_crooked_root_is_cleaned_in_the_editor() {
        use kritzel_core::stroke_template::{Sample, TemplateSet};
        let crooked = |id: &str, dy: f64, seed: u64| {
            hand(
                id,
                &[0.0, 3.0, 14.0, 40.0, 26.0, 0.0, 70.0, 0.0],
                100.0,
                dy,
                seed,
            )
        };
        let roots = |ed: &Editor| math::session_of(ed.elements()).roots.len();

        let mut ed = editor();
        assert!(
            !ed.try_math(&crooked("a", 300.0, 1)),
            "premise: untaught, the stroke stays ink"
        );
        assert_eq!(roots(&ed), 0);

        let mut set = TemplateSet::new();
        for (i, dy) in [100.0, 150.0, 200.0].into_iter().enumerate() {
            let Element::Stroke(s) = crooked("t", dy, 30 + i as u64) else {
                unreachable!()
            };
            assert!(set.add("ROOT", &Sample::from_xyp_f64(&s.p).unwrap(), false));
        }
        ed.sync_templates(&set.to_json());
        assert!(
            ed.try_math(&crooked("b", 300.0, 2)),
            "taught: the stroke becomes a root"
        );
        assert_eq!(roots(&ed), 1);
        // Same text again: nothing is read twice; a changed (emptied) text forgets the examples.
        let before = std::sync::Arc::as_ptr(&ed.templates);
        ed.sync_templates(&set.to_json());
        assert_eq!(std::sync::Arc::as_ptr(&ed.templates), before);
        ed.sync_templates("");
        assert!(ed.templates.is_empty());
    }

    /// Hand stroke along pixel points (5 mm squares = 47 px = 14.2 points), with slight jitter.
    fn hand(id: &str, px: &[f64], dx: f64, dy: f64, seed: u64) -> Element {
        let u = 14.2 / 47.0;
        let mut state = seed;
        let mut rnd = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as f64) / f64::from(1u32 << 31) - 0.5
        };
        let mut pts = Vec::new();
        for w in px.windows(4).step_by(2) {
            let (x0, y0, x1, y1) = (w[0] * u, w[1] * u, w[2] * u, w[3] * u);
            let n = 2.max(((x1 - x0).hypot(y1 - y0) / 0.8) as usize);
            for j in 0..n {
                let f = j as f64 / n as f64;
                pts.push((
                    dx + x0 + (x1 - x0) * f + rnd() * 0.25,
                    dy + y0 + (y1 - y0) * f + rnd() * 0.25,
                ));
            }
        }
        pts.push((dx + px[px.len() - 2] * u, dy + px[px.len() - 1] * u));
        stroke(id, &pts)
    }

    fn label(id: &str, text: &str, x: f64, y: f64, size: f64) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "x", "id": id, "text": text, "x": x, "y": y, "size": size, "c": -14935012
        }))
        .unwrap()
    }

    /// Example notebook `claude/beispiele/mathe-modus/Beispiel Mathe-Modus.kritzel`: page 1 with raw hand strokes to
    /// try out, page 2 with the result the core makes of them.
    /// Generate: `cargo test -p kritzel-desktop --lib example_notebook_math -- --ignored`.
    #[test]
    #[ignore = "schreibt das Beispielheft ins Repository"]
    fn example_notebook_math() {
        let content = |ed: &mut Editor, dx: f64| {
            ed.append_element(digit("z1", dx, 200.0, dx + 18.0, 230.0));
            ed.append_element(digit("z2", dx + 24.0, 200.0, dx + 42.0, 230.0));
            ed.append_element(digit("n1", dx + 12.0, 262.0, dx + 30.0, 292.0));
        };
        let root_px = [
            463., 138., 490., 132., 485., 157., 500., 105., 512., 106., 570., 110., 567., 130.,
        ];
        let mut pages: Vec<(String, Vec<Element>)> = Vec::new();
        for (page, after) in [("p1", false), ("p2", true)] {
            let mut ed = editor();
            ed.math_mode = after;
            ed.elements_mut().push(label(
                &format!("{page}-t"),
                if after {
                    "Mathe-Modus: so sieht es aus, nachdem der Strich gesetzt wurde"
                } else {
                    "Mathe-Modus ausprobieren: Schalter in der Werkzeugzeile (Wurzelzeichen), dann die Striche selbst zeichnen"
                },
                40.0,
                40.0,
                16.0,
            ));
            ed.elements_mut().push(label(
                &format!("{page}-h"),
                "Bruchstrich: wird waagrecht und so lang wie Zähler/Nenner",
                40.0,
                150.0,
                12.0,
            ));
            ed.elements_mut().push(label(
                &format!("{page}-w"),
                "Wurzel: der eigene Strich wird sauber ausgerichtet",
                40.0,
                360.0,
                12.0,
            ));
            ed.elements_mut().push(label(
                &format!("{page}-u"),
                "Doppelte Unterstreichung: zwei parallele Linien",
                40.0,
                520.0,
                12.0,
            ));
            content(&mut ed, 100.0);
            let b = bar(&format!("{page}-bar"), 78.0, 168.0, 246.0);
            let sign = hand(&format!("{page}-sign"), &root_px, -30.0, 400.0, 11);
            let ziffer = digit(&format!("{page}-w1"), 127.0, 435.5, 137.0, 447.0);
            let word: Vec<Element> = (0..4)
                .map(|i| {
                    digit(
                        &format!("{page}-u{i}"),
                        100.0 + 34.0 * f64::from(i),
                        560.0,
                        120.0 + 34.0 * f64::from(i),
                        590.0,
                    )
                })
                .collect();
            let (l1, l2) = (
                bar(&format!("{page}-l1"), 94.0, 240.0, 604.0),
                bar(&format!("{page}-l2"), 98.0, 238.0, 614.0),
            );
            let mut strokes = vec![b, ziffer, sign];
            strokes.extend(word);
            strokes.extend([l1, l2]);
            for st in strokes {
                // As when writing: math mode first, otherwise the hand stroke stays.
                if !(after && ed.try_math(&st)) {
                    ed.append_element(st);
                }
            }
            pages.push((page.to_string(), ed.elements().to_vec()));
        }
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispielmathe", "title": "Beispiel Mathe-Modus", "created": 1, "modified": 1,
            "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "BLANK"}
            ]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        for (id, elements) in pages {
            file.pages.get_mut(&id).unwrap().elements = elements;
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/mathe-modus");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&file, &dir.join("Beispiel Mathe-Modus.kritzel")).unwrap();
        // Check: page 2 contains adjusted elements (lines), page 1 does not.
        let shapes = |id: &str| {
            file.pages[id]
                .elements
                .iter()
                .filter(|e| matches!(e, Element::Shape(_)))
                .count()
        };
        assert_eq!((shapes("p1"), shapes("p2") >= 1), (0, true));
    }

    /// Straight segments as a hand stroke (slight jitter), page points.
    fn segments(id: &str, pts: &[(f64, f64)]) -> Element {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for w in pts.windows(2) {
            for j in 0..10 {
                let f = f64::from(j) / 10.0;
                out.push((
                    w[0].0 + (w[1].0 - w[0].0) * f,
                    w[0].1 + (w[1].1 - w[0].1) * f + 0.15 * f64::from(j % 3 - 1),
                ));
            }
        }
        out.push(*pts.last().unwrap());
        stroke(id, &out)
    }

    /// Example notebook `claude/beispiele/mathe-modus/Beispiel Mathe-Zeichen.kritzel`: page 1 with raw strokes for
    /// =, ≥, ≤ and ⇒ (to write over), page 2 with the result, page 3 with the Gaussian complex plane (y axis with j)
    /// and a straight line to grab in the diagram menu "Ziehen" (drag; shows the angle).
    /// Generate: `cargo test -p kritzel-desktop --lib example_notebook_math_signs -- --ignored`.
    #[test]
    #[ignore = "schreibt das Beispielheft ins Repository"]
    fn example_notebook_math_signs() {
        let mut pages: Vec<(String, Vec<Element>)> = Vec::new();
        for (page, after) in [("p1", false), ("p2", true)] {
            let mut ed = editor();
            ed.math_mode = after;
            ed.elements_mut().push(label(
                &format!("{page}-t"),
                if after {
                    "Vergleichszeichen: so sieht es aus, nachdem die Striche gesetzt wurden"
                } else {
                    "Vergleichszeichen ausprobieren: Mathe-Modus einschalten, dann die Striche selbst zeichnen"
                },
                40.0,
                40.0,
                16.0,
            ));
            let notes = [
                (
                    110.0,
                    "Gleich: zwei kurze Striche untereinander (dürfen schief sein)",
                ),
                (
                    230.0,
                    "Grösser gleich: > mit einem Strich darunter, in beliebiger Reihenfolge",
                ),
                (350.0, "Kleiner gleich: < mit einem Strich darunter"),
                (
                    470.0,
                    "Gleichpfeil: ein > (auch wie eine 7 geschrieben) direkt hinter dem Gleichheitszeichen",
                ),
            ];
            for (i, (y, text)) in notes.iter().enumerate() {
                ed.elements_mut()
                    .push(label(&format!("{page}-n{i}"), text, 40.0, *y, 12.0));
            }
            let strokes = vec![
                segments(
                    &format!("{page}-e1"),
                    &[(100.0, 150.0), (112.0, 149.0), (126.0, 147.5)],
                ),
                segments(
                    &format!("{page}-e2"),
                    &[(101.0, 158.0), (113.0, 158.5), (127.0, 159.5)],
                ),
                segments(
                    &format!("{page}-g1"),
                    &[(100.0, 270.0), (112.0, 280.0), (101.0, 291.0)],
                ),
                segments(
                    &format!("{page}-g2"),
                    &[(97.0, 297.0), (106.0, 296.5), (114.0, 297.5)],
                ),
                segments(
                    &format!("{page}-k1"),
                    &[(112.0, 390.0), (100.0, 400.0), (111.0, 411.0)],
                ),
                segments(
                    &format!("{page}-k2"),
                    &[(96.0, 417.0), (105.0, 416.5), (114.0, 416.0)],
                ),
                segments(&format!("{page}-p1"), &[(100.0, 512.0), (126.0, 512.0)]),
                segments(&format!("{page}-p2"), &[(100.0, 520.0), (126.0, 520.5)]),
                segments(
                    &format!("{page}-p3"),
                    &[(130.0, 504.0), (141.0, 506.0), (129.0, 527.0)],
                ),
            ];
            for st in strokes {
                if !(after && ed.try_math(&st)) {
                    ed.append_element(st);
                }
            }
            pages.push((page.to_string(), ed.elements().to_vec()));
        }
        // Page 3: Gaussian complex plane with a straight line.
        let mut ed = editor();
        ed.elements_mut().push(label(
            "p3-t",
            "Gaußsche Zahlenebene: Diagramm-Menü › Ziehen, die Gerade anfassen: unten stehen Wert und Winkel",
            40.0,
            40.0,
            14.0,
        ));
        let mut spec = serde_json::Map::new();
        kritzel_core::diagram::Spec::gauss_plane().write_into(&mut spec);
        ed.append_element(Element::Diagram(kritzel_core::model::Diagram {
            id: "p3-d".into(),
            x: 60.0,
            y: 100.0,
            w: 460.0,
            h: 400.0,
            rot: None,
            s: spec,
            extra: Default::default(),
        }));
        ed.append_element(segments(
            "p3-g",
            &[(180.0, 400.0), (300.0, 330.0), (420.0, 260.0)],
        ));
        pages.push(("p3".to_string(), ed.elements().to_vec()));
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispielmathezeichen", "title": "Beispiel Mathe-Zeichen", "created": 1, "modified": 1,
            "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "BLANK"},
                {"id": "p3", "w": 595, "h": 842, "tpl": "BLANK"}
            ]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        for (id, elements) in pages {
            file.pages.get_mut(&id).unwrap().elements = elements;
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/mathe-modus");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&file, &dir.join("Beispiel Mathe-Zeichen.kritzel")).unwrap();
        // Page 2: at least the four signs are set (locked strokes with a mark).
        let locked = file.pages["p2"]
            .elements
            .iter()
            .filter(|e| matches!(e, Element::Stroke(s) if s.extra.contains_key("math")))
            .count();
        assert!(
            locked >= 8,
            "Gleich, ≥, ≤ und ⇒ sind gesetzt: {locked} gesperrte Striche"
        );
    }
}
