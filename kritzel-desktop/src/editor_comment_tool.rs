//! Comment tool (user request 2026-11-23, comment phase 1): switched on in the ribbon (Insert › Kommentar) or the
//! classic header, it makes the next gesture a comment:
//!
//! - **tap** a spot: comment there (a marker);
//! - **drag over PDF text**: the text is highlighted and commented (anchor `Area` with one rectangle per line, like
//!   "Text markieren" › "Kommentieren");
//! - **drag anywhere else**: the dragged rectangle is commented (a figure, a formula, a part of a drawing).
//!
//! Pen, mouse and finger work alike. The tool switches itself off after one comment (like the text tool); Esc or the
//! button again cancel it. The new comment opens as its sheet next to the marker.
use super::*;
use kritzel_core::comments::Anchor;
use kritzel_core::geom::Bounds;

/// Below this distance (screen points) a gesture is a tap.
const TAP: f32 = 6.0;

/// A running gesture of the comment tool.
pub(super) struct CommentToolDrag {
    /// Start and current point in page points.
    from: (f64, f64),
    to: (f64, f64),
    start: Pos2,
    /// Started on PDF text: the PDF text selection follows the pointer.
    text: bool,
}

impl Editor {
    /// Ribbon/header button: switch the comment tool on or off.
    pub(super) fn toggle_comment_tool(&mut self) {
        // Something is selected: comment it right away (user report 2026-11-23), PDF text first.
        if !self.comment_tool && self.comment.is_none() {
            let rects = self.take_pdf_text_rects();
            if !rects.is_empty() {
                self.comment_pdf_text(rects);
                return;
            }
            if !self.sel.is_empty() {
                self.comment_selection();
                return;
            }
        }
        self.comment_tool = !self.comment_tool;
        self.comment_tool_drag = None;
        if self.comment_tool {
            self.finish_text();
            self.sel.clear();
            self.sel_bar = None;
            if !self.show_comments {
                self.comment_preferences(true, self.comment_color);
            }
            self.pending_toast = Some(
                "Kommentar: eine Stelle antippen oder über PDF-Text oder einen Bereich ziehen."
                    .into(),
            );
        }
    }

    /// Ctrl+Alt+M: comment the selection (PDF text, objects), otherwise a new comment at the pointer or in the middle
    /// of the window.
    pub(super) fn comment_shortcut(&mut self) {
        if self.comment.is_some() || self.read_only {
            return;
        }
        let rects = self.take_pdf_text_rects();
        if !rects.is_empty() {
            self.comment_pdf_text(rects);
        } else if !self.sel.is_empty() {
            self.comment_selection();
        } else if let Some((x, y)) = self.hover_page_point() {
            self.add_comment_at([x, y]);
        } else {
            self.add_comment_at_center();
        }
    }

    /// Press with the comment tool on. `false` if the tool is off (the press goes on as usual).
    pub(super) fn begin_comment_tool(&mut self, pos: Pos2, x: f32, y: f32) -> bool {
        if !self.comment_tool || self.comment.is_some() || self.read_only {
            return false;
        }
        // On PDF text the selection of "Text markieren" follows the pointer; it is commented on release.
        let text = self.begin_pdf_text_mouse(x, y);
        self.comment_tool_drag = Some(CommentToolDrag {
            from: (x as f64, y as f64),
            to: (x as f64, y as f64),
            start: pos,
            text,
        });
        true
    }

    /// Movement during the gesture; `false` if none is running.
    pub(super) fn move_comment_tool(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = &mut self.comment_tool_drag else {
            return false;
        };
        drag.to = (x as f64, y as f64);
        if drag.text {
            self.move_pdf_text(x, y);
        }
        true
    }

    /// Release: create the comment and switch the tool off. `false` if no gesture was running.
    pub(super) fn finish_comment_tool(&mut self, pos: Pos2, x: f32, y: f32) -> bool {
        let Some(drag) = self.comment_tool_drag.take() else {
            return false;
        };
        let tap = (pos - drag.start).length() < TAP;
        let mut rects = Vec::new();
        if drag.text {
            self.move_pdf_text(x, y);
            // The selection was only the way to the comment: nothing is copied.
            let taken = self.take_pdf_text_rects();
            if !tap {
                rects = taken;
            }
        }
        self.comment_tool = false;
        if !rects.is_empty() {
            self.comment_pdf_text(rects);
        } else if tap {
            self.add_comment_at([drag.from.0, drag.from.1]);
        } else {
            let (a, b) = (drag.from, (x as f64, y as f64));
            let area = Bounds {
                l: a.0.min(b.0),
                t: a.1.min(b.1),
                r: a.0.max(b.0),
                b: a.1.max(b.1),
            };
            self.add_anchored_comment(Anchor::Area {
                r: vec![[area.l, area.t, area.r, area.b]],
            });
        }
        true
    }

    /// Esc: cancel the tool (and a running gesture). `true` if it was on.
    pub(super) fn cancel_comment_tool(&mut self) -> bool {
        if !self.comment_tool {
            return false;
        }
        self.comment_tool = false;
        if self.comment_tool_drag.take().is_some_and(|d| d.text) {
            self.take_pdf_text_rects();
        }
        true
    }

    /// The rectangle being dragged (not over PDF text: that shows its own selection).
    pub(super) fn paint_comment_tool(&self, painter: &egui::Painter, th: &Theme, view: View) {
        let Some(drag) = &self.comment_tool_drag else {
            return;
        };
        if drag.text {
            return;
        }
        let r = Rect::from_two_pos(
            view.to_screen(drag.from.0 as f32, drag.from.1 as f32),
            view.to_screen(drag.to.0 as f32, drag.to.1 as f32),
        );
        if r.width() < TAP && r.height() < TAP {
            return;
        }
        let color = argb(self.comment_color as u32);
        painter.rect_filled(r, CornerRadius::same(3), color.gamma_multiply(0.18));
        painter.rect_stroke(
            r,
            CornerRadius::same(3),
            Stroke::new(1.5, th.acc),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, pen, touch};
    use super::*;

    fn tool_on() -> (Editor, egui::Context) {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.toggle_comment_tool();
        assert!(ed.comment_tool);
        (ed, ctx)
    }

    fn screen(ed: &Editor, x: f32, y: f32) -> Pos2 {
        ed.view(ed.canvas_rect.unwrap()).to_screen(x, y)
    }

    #[test]
    fn a_tap_places_a_comment_there_and_the_tool_switches_off() {
        let (mut ed, ctx) = tool_on();
        let at = screen(&ed, 150.0, 120.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Down, at), pen(Phase::Up, at)],
        );
        assert!(!ed.comment_tool, "one comment, then off");
        assert!(ed.comment.is_some(), "the new comment is open");
        ed.set_open_comment_text("hier");
        ed.finish_open_comment().unwrap();
        let [Element::Comment(c)] = ed.elements() else {
            panic!("only the comment, the pen did not write");
        };
        assert_eq!((c.x, c.y), (150.0, 120.0));
        assert_eq!(kritzel_core::comments::anchor(c), None);
    }

    #[test]
    fn dragging_a_rectangle_comments_that_area() {
        let (mut ed, ctx) = tool_on();
        let a = screen(&ed, 100.0, 100.0);
        let b = screen(&ed, 260.0, 180.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                touch(Phase::Down, a, 0.0),
                touch(Phase::Move, b, 40.0),
                touch(Phase::Up, b, 60.0),
            ],
        );
        assert!(ed.comment.is_some(), "open after the drag");
        // An empty new comment is discarded on saving; this one gets a text.
        ed.set_open_comment_text("Diese Abbildung");
        ed.finish_open_comment().unwrap();
        let [Element::Comment(c)] = ed.elements() else {
            panic!("comment missing");
        };
        assert_eq!(
            kritzel_core::comments::anchor(c),
            Some(Anchor::Area {
                r: vec![[100.0, 100.0, 260.0, 180.0]]
            })
        );
    }

    #[test]
    fn dragging_over_pdf_text_highlights_and_comments_the_text() {
        let file = kritzel_core::assets::pdf_notebook(
            "skript".into(),
            "Skript".into(),
            1,
            kritzel_core::pdf_nav::sample_toc_pdf(),
        )
        .unwrap();
        let mut ed = Editor::new(file, None);
        ed.select_tool(Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.toggle_comment_tool();
        // Over "1  Signale" (baseline 842 - 720 = 122 from the top).
        let a = screen(&ed, 62.0, 117.0);
        let b = screen(&ed, 140.0, 117.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Down, a), pen(Phase::Move, b), pen(Phase::Up, b)],
        );
        // While the comment is open, its text stays selected with handles (to adjust it); afterwards it is gone.
        assert!(
            ed.has_pdf_text_selection(),
            "the commented text is shown while writing"
        );
        ed.set_open_comment_text("Definition?");
        ed.finish_open_comment().unwrap();
        assert!(!ed.has_pdf_text_selection());
        let comment = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Comment(c) => Some(c.clone()),
                _ => None,
            })
            .expect("comment");
        let Some(Anchor::Area { r }) = kritzel_core::comments::anchor(&comment) else {
            panic!("anchored to the text");
        };
        // One line, around the letters, inside the dragged stretch.
        assert_eq!(r.len(), 1);
        let [l, t, rr, bottom] = r[0];
        assert!(
            l >= 55.0 && rr <= 150.0 && t > 100.0 && bottom < 130.0,
            "{r:?}"
        );
        assert!(
            !ed.elements()
                .iter()
                .any(|e| matches!(e, Element::Stroke(_))),
            "the pen did not write"
        );
    }

    /// Bug report 2026-11-23: a marker on PDF text could not be dragged with the mouse, the text selection took it.
    #[test]
    fn a_marker_on_pdf_text_is_dragged_by_the_mouse_not_the_text() {
        let file = kritzel_core::assets::pdf_notebook(
            "skript".into(),
            "Skript".into(),
            1,
            kritzel_core::pdf_nav::sample_toc_pdf(),
        )
        .unwrap();
        let mut ed = Editor::new(file, None);
        ed.select_tool(Tool::Pen("BALLPOINT"));
        ed.mouse_selects_pdf_text = true;
        // "Nur der Stift zeichnet": there the mouse selects (user report 2026-11-23: still not draggable there).
        ed.stylus_only = true;
        ed.comment_preferences(true, kritzel_core::comments::DEFAULT_COLOR as i32);
        // A marker right on the letters of "1  Signale".
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!(
                {"t":"c","id":"note","x":100,"y":118,"n":1,"text":"Hier"}
            ))
            .unwrap(),
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let mouse = |phase, pos| crate::pen::Sample {
            src: crate::pen::Source::Maus,
            ..pen(phase, pos)
        };
        let a = screen(&ed, 100.0, 118.0);
        let b = screen(&ed, 100.0, 300.0);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, a)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Move, b)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Up, b)]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.pdf_text.is_none(), "no text selection");
        let marker = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Comment(c) => Some((c.x, c.y)),
                _ => None,
            })
            .unwrap();
        assert!((marker.1 - 300.0).abs() < 1.0, "moved: {marker:?}");
    }

    /// Editor on the sample script (PDF text), pen tool.
    fn script() -> (Editor, egui::Context) {
        let file = kritzel_core::assets::pdf_notebook(
            "skript".into(),
            "Skript".into(),
            1,
            kritzel_core::pdf_nav::sample_toc_pdf(),
        )
        .unwrap();
        let mut ed = Editor::new(file, None);
        ed.select_tool(Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        (ed, ctx)
    }

    fn anchor_of(ed: &Editor) -> Vec<[f64; 4]> {
        ed.elements()
            .iter()
            .find_map(|e| match e {
                Element::Comment(c) => match kritzel_core::comments::anchor(c) {
                    Some(Anchor::Area { r }) => Some(r),
                    _ => None,
                },
                _ => None,
            })
            .expect("anchored comment")
    }

    /// User report 2026-11-23 (points 1, 2, 5): with PDF text selected the comment button comments it, the text
    /// stays selected while writing, and its handles change the commented text before "Fertig".
    #[test]
    fn a_selected_text_is_commented_and_its_range_can_be_adjusted_while_writing() {
        let (mut ed, ctx) = script();
        // "1  Signale" selected, then the comment button.
        assert!(ed.select_pdf_text_between((62.0, 117.0), (100.0, 117.0)));
        ed.toggle_comment_tool();
        assert!(
            !ed.comment_tool,
            "no tool: the selection is commented at once"
        );
        assert!(ed.comment.is_some());
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(
            ed.has_pdf_text_selection(),
            "the text stays selected while writing"
        );
        // Drag the end handle further to the right, then "Fertig".
        let (_, end) = ed.pdf_handles().expect("handles");
        let reach = 28.0 / ed.zoom as f64;
        let grab = screen(&ed, end.0 as f32, (end.1 + reach * 0.3) as f32);
        let to = screen(&ed, 160.0, 117.0);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, grab)]);
        assert!(
            ed.comment.is_some(),
            "grabbing a handle keeps the comment open"
        );
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Move, to)]);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Up, to)]);
        assert!(ed.comment.is_some());
        ed.set_open_comment_text("Begriff");
        ed.finish_open_comment().unwrap();
        let r = anchor_of(&ed);
        assert_eq!(r.len(), 1);
        assert!(
            r[0][2] > 140.0,
            "the commented text grew to the right: {r:?}"
        );
        assert!(!ed.has_pdf_text_selection());
        assert!(
            !ed.elements()
                .iter()
                .any(|e| matches!(e, Element::Stroke(_))),
            "dragging the handle did not write"
        );
    }

    /// Screen point of a page point on page `index` (continuous view).
    fn on_page(ed: &Editor, index: usize, x: f32, y: f32) -> Pos2 {
        let rect = ed.canvas_rect.unwrap();
        let view = ed.view(rect);
        ed.drawn_pages(rect, view, 0.0)
            .into_iter()
            .find(|(i, _)| *i == index)
            .map(|(_, v)| v.to_screen(x, y))
            .expect("page visible")
    }

    /// Continuous view with small zoom, so that pages 1 and 2 are both visible.
    fn scrolling_script() -> (Editor, egui::Context) {
        let (mut ed, ctx) = script();
        ed.scroll_pages = true;
        ed.zoom = 0.4;
        ed.fit_pending = false;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.page, 0);
        (ed, ctx)
    }

    /// User report 2026-11-23 (point 6): hovering over another page cleared the PDF text selection.
    #[test]
    fn a_pdf_selection_stays_while_the_pointer_hovers_over_another_page() {
        let (mut ed, ctx) = scrolling_script();
        assert!(ed.select_pdf_text_between((62.0, 117.0), (140.0, 117.0)));
        let over_page_two = on_page(&ed, 1, 300.0, 400.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(over_page_two)],
            vec![],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.page, 0);
        assert!(ed.has_pdf_text_selection());
    }

    /// User report 2026-11-23 (points 4 and 7): on another page the mouse could not drag a marker and the pen
    /// could not write; that page becomes current and the press acts there.
    #[test]
    fn mouse_and_pen_act_on_another_page_at_once() {
        let (mut ed, ctx) = scrolling_script();
        ed.comment_preferences(true, kritzel_core::comments::DEFAULT_COLOR as i32);
        let page_two = ed.file.meta.pages[1].id.clone();
        ed.file.pages.get_mut(&page_two).unwrap().elements.push(
            serde_json::from_value(serde_json::json!(
                {"t":"c","id":"note","x":100,"y":60,"n":1,"text":"Leer"}
            ))
            .unwrap(),
        );
        // Changed directly (not through the editor): tell the cached margin.
        ed.margin_changed();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let mouse = |phase, pos| crate::pen::Sample {
            src: crate::pen::Source::Maus,
            ..pen(phase, pos)
        };
        let a = on_page(&ed, 1, 100.0, 60.0);
        let b = on_page(&ed, 1, 100.0, 300.0);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, a)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Move, b)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Up, b)]);
        assert_eq!(ed.page, 1, "the page under the mouse became current");
        let moved = ed.elements().iter().find_map(|e| match e {
            Element::Comment(c) => Some(c.y),
            _ => None,
        });
        assert!(
            moved.is_some_and(|y| (y - 300.0).abs() < 2.0),
            "marker dragged: {moved:?}"
        );
        // The pen writes on page 1 from page 2 without a first "empty" press.
        let p = on_page(&ed, 0, 200.0, 400.0);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, p)]);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Move, p + vec2(30.0, 5.0))],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Up, p + vec2(30.0, 5.0))],
        );
        assert_eq!(ed.page, 0);
        assert!(
            ed.elements()
                .iter()
                .any(|e| matches!(e, Element::Stroke(_)))
        );
    }

    /// User report 2026-11-23 (second round): zoomed in, in "only the pen draws", the mouse could not drag a marker
    /// on text (the hit test gave up when zoomed in), and the mouse's selection rectangle took an anchored comment.
    #[test]
    fn zoomed_in_the_mouse_drags_a_marker_and_its_rectangle_skips_anchored_comments() {
        let (mut ed, ctx) = script();
        ed.stylus_only = true;
        ed.mouse_selects_pdf_text = true;
        ed.comment_preferences(true, kritzel_core::comments::DEFAULT_COLOR as i32);
        ed.elements_mut().extend(
            serde_json::from_value::<Vec<Element>>(serde_json::json!([
                {"t":"c","id":"free","x":100,"y":118,"n":1,"text":"frei"},
                {"t":"c","id":"anch","x":0,"y":0,"n":2,"text":"am Text",
                 "anchor":{"k":"area","r":[[60,140,150,150]]}}
            ]))
            .unwrap(),
        );
        // 3x zoom, the marker in the window.
        ed.zoom = 3.0;
        ed.fit_pending = false;
        ed.offset = vec2(100.0 - 100.0 * 3.0, 150.0 - 118.0 * 3.0);
        ed.invalidate_shapes();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let mouse = |phase, pos| crate::pen::Sample {
            src: crate::pen::Source::Maus,
            ..pen(phase, pos)
        };
        let a = screen(&ed, 100.0, 118.0);
        let b = screen(&ed, 100.0, 125.0);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, a)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Move, b)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Up, b)]);
        let free = ed.elements().iter().find_map(|e| match e {
            Element::Comment(c) if c.id == "free" => Some(c.y),
            _ => None,
        });
        assert!(
            free.is_some_and(|y| (y - 125.0).abs() < 0.5),
            "dragged: {free:?}"
        );
        assert!(ed.sel.is_empty(), "the marker was dragged, not selected");
        // The selection rectangle over both: the free marker yes, the anchored comment no.
        let from = screen(&ed, 50.0, 110.0);
        let to = screen(&ed, 160.0, 155.0);
        ed.begin_rect_select(from, 50.0, 110.0);
        ed.finish_rect_select(to, 160.0, 155.0);
        assert!(ed.sel.iter().any(|s| s == "free"));
        assert!(!ed.sel.iter().any(|s| s == "anch"), "{:?}", ed.sel);
    }

    #[test]
    fn a_ticked_off_text_comment_turns_grey_on_the_page() {
        let (mut ed, ctx) = script();
        assert!(ed.select_pdf_text_between((62.0, 117.0), (140.0, 117.0)));
        ed.toggle_comment_tool();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.set_open_comment_text("Begriff");
        ed.comment.as_mut().unwrap().set_done_for_test(true);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.finish_open_comment().unwrap();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let grey = render::comment_color(match &ed.elements()[ed.elements().len() - 1] {
            Element::Comment(c) => c,
            _ => panic!("comment missing"),
        });
        assert_eq!(grey, Color32::from_rgb(0xA8, 0xA8, 0xA8));
        let id = ed.page_ref().id.clone();
        let (_, marks) = &ed.comment_anchor_cache[&id];
        assert!(!marks.is_empty());
        assert!(
            marks
                .iter()
                .all(|(_, c, ..)| *c == grey.gamma_multiply(0.5)),
            "{marks:?}"
        );
        let badges = &ed.comment_badge_cache[&id];
        assert!(
            badges
                .iter()
                .all(|(c, _, _)| kritzel_core::comments::is_done(c))
        );
    }

    /// User report 2026-11-24: a comment on PDF text opened from its card beside the page could not be saved after
    /// changing its color ("Dieser Kommentar hat sich geändert"): the card's copy has a moved position.
    #[test]
    fn a_text_comment_opened_from_its_card_saves_a_new_color() {
        use super::super::test_util::pen;
        use crate::pen::Phase;
        let (mut ed, ctx) = script();
        ed.comment_margin(true);
        assert!(ed.select_pdf_text_between((62.0, 117.0), (140.0, 117.0)));
        ed.toggle_comment_tool();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.set_open_comment_text("Begriff");
        ed.finish_open_comment().unwrap();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Clicks like a user, with the pen (Windows reports it as a mouse as well).
        let click = |ed: &mut Editor, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame_with(ed, &ctx, vec![egui::Event::PointerMoved(pos)], vec![]);
            frame_with(ed, &ctx, vec![button(true)], vec![pen(Phase::Down, pos)]);
            frame_with(ed, &ctx, vec![button(false)], vec![pen(Phase::Up, pos)]);
            frame_with(ed, &ctx, vec![], vec![]);
        };
        let card = ed
            .card_rects
            .first()
            .expect("a card beside the page")
            .center();
        click(&mut ed, card);
        assert!(ed.comment.is_some(), "the card opens its comment");
        let at = |name: &str| super::super::comments::PROBE.with(|p| p.borrow()[name].center());
        click(&mut ed, at("color"));
        click(&mut ed, at("palette E53935"));
        click(&mut ed, at("done"));
        assert!(ed.comment.is_none(), "Fertig closes the sheet");
        assert_eq!(ed.pending_toast, None);
        let comments: Vec<_> = ed
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Comment(c) => Some(c),
                _ => None,
            })
            .collect();
        assert!(
            matches!(comments.as_slice(), [c] if c.col.map(|c| c as u32 & 0xFF_FFFF) == Some(0xE53935)),
            "{comments:?}"
        );
    }

    /// User report 2026-11-24: with "Nur der Stift zeichnet" off the mouse did not draw on PDF pages (it selected
    /// the text instead).
    #[test]
    fn the_mouse_draws_on_pdf_text_unless_only_the_pen_draws() {
        let mouse = |phase, pos| crate::pen::Sample {
            src: crate::pen::Source::Maus,
            ..pen(phase, pos)
        };
        for stylus_only in [false, true] {
            let (mut ed, ctx) = script();
            ed.stylus_only = stylus_only;
            assert!(ed.mouse_selects_pdf_text);
            let a = screen(&ed, 62.0, 117.0);
            let b = screen(&ed, 140.0, 117.0);
            frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, a)]);
            frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Move, b)]);
            frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Up, b)]);
            frame_with(&mut ed, &ctx, vec![], vec![]);
            let strokes = ed
                .elements()
                .iter()
                .filter(|e| matches!(e, Element::Stroke(_)))
                .count();
            if stylus_only {
                assert_eq!(strokes, 0, "the mouse selects the PDF text");
                assert!(ed.has_pdf_text_selection());
            } else {
                assert_eq!(strokes, 1, "the mouse draws");
            }
        }
    }

    #[test]
    fn ctrl_alt_m_comments_the_selection_or_places_a_new_comment() {
        let (mut ed, ctx) = script();
        let key = egui::Event::Key {
            key: egui::Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        };
        // Selected PDF text: an anchored comment.
        assert!(ed.select_pdf_text_between((62.0, 117.0), (140.0, 117.0)));
        frame_with(&mut ed, &ctx, vec![key.clone()], vec![]);
        assert!(ed.comment.is_some());
        ed.set_open_comment_text("Begriff");
        ed.finish_open_comment().unwrap();
        assert_eq!(anchor_of(&ed).len(), 1);
        // Nothing selected: a new free comment opens.
        frame_with(&mut ed, &ctx, vec![key], vec![]);
        assert!(ed.comment.is_some());
    }

    #[test]
    fn esc_cancels_the_tool_without_a_comment() {
        let (mut ed, _) = tool_on();
        assert!(ed.cancel_comment_tool());
        assert!(!ed.comment_tool && ed.comment.is_none());
        assert!(!ed.cancel_comment_tool());
    }
}
