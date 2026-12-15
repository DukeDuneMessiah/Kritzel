//! Comments as cards beside the page with a line to the marker (legacy Android app `InkPageView.drawSideNotes`,
//! setting `commentMargin`). Cards sit on the right by default; dragging a card across the page puts it on the left
//! (field `side`, user request 2026-11-23: clean up a crowded right side). The page is fitted narrower only on the
//! sides that have cards; tapping a card opens the comment. The endless notebook has no page edges: there the cards of
//! the comments visible in the window sit at the window edges (user feedback 2026-11-19).
//!
//! Speed: whether there are cards left or right (fitting, the continuous view's scroll limits, every frame while
//! panning) is cached and recomputed only when the notebook changes (pages, undo history, the current page's
//! elements, the display settings), not per frame over all pages.
use super::*;
use kritzel_core::comments::Side;
use kritzel_core::model::Comment;

/// A card being dragged to the other page edge.
pub(super) struct CardDrag {
    page: usize,
    id: String,
    /// Pointer minus the card's top left corner, so the ghost does not jump.
    grab: Vec2,
    size: Vec2,
    color: Color32,
}

/// What happened to a card in this frame.
enum CardEvent {
    Open(Comment),
    /// Dropped at this screen point (the side is decided by the page's middle).
    Drop(Comment, Pos2),
}

impl Editor {
    /// Comments of page `index` with content (text or handwriting), from top to bottom.
    fn margin_comments_of(&self, index: usize) -> Vec<Comment> {
        if !self.comment_margin || !self.show_comments {
            return Vec::new();
        }
        let Some(page) = self.file.meta.pages.get(index) else {
            return Vec::new();
        };
        // The current page may currently be in the eraser's intermediate state.
        let elements: &[Element] = if index == self.page {
            self.elements()
        } else {
            self.file.pages.get(&page.id).map_or(&[], |p| &p.elements)
        };
        let mut list: Vec<Comment> = elements
            .iter()
            .filter_map(|e| match e {
                Element::Comment(c)
                    if c.text.as_deref().is_some_and(|t| !t.trim().is_empty())
                        || c.ink.as_ref().is_some_and(|i| !i.is_empty()) =>
                {
                    // Anchored comments: card and line start at the end of the highlight, not at an old marker.
                    let ([x, y], _) = kritzel_core::comments::badge_point(c, elements);
                    Some(Comment { x, y, ..c.clone() })
                }
                _ => None,
            })
            .collect();
        list.sort_by(|a, b| a.y.total_cmp(&b.y));
        list
    }

    /// Key of everything the card sides depend on; changes with every edit through the editor.
    pub(super) fn margin_key(&self) -> u64 {
        let mut key = DefaultHasher::new();
        (
            self.file.meta.pages.len(),
            self.undo.len(),
            self.redo.len(),
            self.page,
            self.elements().len(),
            self.comment_margin,
            self.show_comments,
            self.scroll_mode(),
        )
            .hash(&mut key);
        key.finish()
    }

    /// Forget the cached card sides (after changing elements directly, e.g. in tests or when reloading).
    #[cfg(test)]
    pub(super) fn margin_changed(&self) {
        self.margin_cache.set(None);
    }

    /// Whether there are cards on the left and on the right: in the continuous view in the whole notebook (otherwise
    /// the width jumps while scrolling), otherwise on the current page. Cached (see the module comment).
    fn margin_sides(&self) -> (bool, bool) {
        // The endless canvas is not fitted; its cards lie over the canvas.
        if !self.comment_margin || !self.show_comments || self.is_endless_page() {
            return (false, false);
        }
        let key = self.margin_key();
        if let Some((k, sides)) = self.margin_cache.get()
            && k == key
        {
            return sides;
        }
        let pages: Vec<usize> = if self.scroll_mode() {
            (0..self.file.meta.pages.len()).collect()
        } else {
            // The whole row: the cards of a page also need room while its comment page is current.
            self.row_of(self.page).to_vec()
        };
        let mut sides = (false, false);
        for index in pages {
            for c in self.margin_comments_of(index) {
                match kritzel_core::comments::card_side(&c) {
                    Side::Left => sides.0 = true,
                    Side::Right => sides.1 = true,
                }
            }
            if sides == (true, true) {
                break;
            }
        }
        self.margin_cache.set(Some((key, sides)));
        sides
    }

    /// Width beside the page for the cards, left and right (0 without cards there). With cards on both sides each
    /// side gets a little less.
    pub(super) fn margin_reserves(&self, width: f32) -> (f32, f32) {
        let (left, right) = self.margin_sides();
        let share = if left && right { 0.24 } else { 0.32 };
        let w = (width * share).min(260.0);
        (if left { w } else { 0.0 }, if right { w } else { 0.0 })
    }

    /// Width of both card columns together.
    #[cfg(test)]
    pub(super) fn margin_reserve(&self, width: f32) -> f32 {
        let (left, right) = self.margin_reserves(width);
        left + right
    }

    /// Draw cards and connecting lines; tapping a card opens its comment, dragging it across the page puts it on the
    /// other side.
    pub(super) fn paint_comment_margin(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
    ) {
        let mut event = None;
        self.card_rects.clear();
        let endless = self.is_endless_page();
        for (index, page_view) in self.drawn_pages(rect, view, 0.0) {
            let mut comments = self.margin_comments_of(index);
            if endless {
                // Only the comments whose marker is in the window.
                comments.retain(|c| rect.contains(page_view.to_screen(c.x as f32, c.y as f32)));
            }
            if comments.is_empty() {
                continue;
            }
            let page = (!endless).then(|| {
                let p = &self.file.meta.pages[index];
                (p.w as f32, p.h as f32)
            });
            let (left, right): (Vec<Comment>, Vec<Comment>) = comments
                .into_iter()
                .partition(|c| kritzel_core::comments::card_side(c) == Side::Left);
            for (side, list) in [(Side::Right, right), (Side::Left, left)] {
                if list.is_empty() {
                    continue;
                }
                if let Some(e) =
                    self.paint_margin_side(ui, painter, rect, page_view, page, side, &list, index)
                {
                    event = Some((index, page_view, e));
                }
            }
        }
        self.paint_card_drag(ui);
        match event {
            Some((index, _, CardEvent::Open(c))) => {
                // Card of another page tapped: first make that page current, then open the comment.
                if index != self.page {
                    self.go_aligned(index, super::scroll::Align::Keep);
                }
                // The card's copy has its position moved to the end of the highlight (anchored comments): open the
                // comment as it is on the page, or saving reports it as changed (user report 2026-11-24).
                let on_page = self.elements().iter().find_map(|e| match e {
                    Element::Comment(p) if p.id == c.id => Some(p.clone()),
                    _ => None,
                });
                if let Some(c) = on_page {
                    self.open_comment(c, true);
                }
            }
            Some((index, page_view, CardEvent::Drop(c, at))) => {
                // Which half of the page the card was dropped on (the window's on the endless canvas).
                let middle = if endless {
                    rect.center().x
                } else {
                    let w = self.file.meta.pages[index].w as f32;
                    page_view.to_screen(w / 2.0, 0.0).x
                };
                let side = if at.x < middle {
                    Side::Left
                } else {
                    Side::Right
                };
                self.move_card(index, &c.id, side);
            }
            None => {}
        }
    }

    /// Put a card on the other page edge (one undo step); the page is refitted if it was fitted.
    fn move_card(&mut self, index: usize, id: &str, side: Side) {
        if index != self.page {
            self.go_aligned(index, super::scroll::Align::Keep);
        }
        let Some(next) = kritzel_core::comments::move_card(self.elements(), id, side) else {
            return;
        };
        self.snapshot();
        *self.elements_mut() = next;
        self.invalidate_shapes();
        if (self.zoom - self.fit_zoom).abs() < 0.02 * self.fit_zoom {
            self.fit_pending = true;
        }
    }

    /// The card being dragged follows the pointer, half transparent.
    fn paint_card_drag(&self, ui: &Ui) {
        let Some(drag) = &self.card_drag else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let ghost = Rect::from_min_size(pos - drag.grab, drag.size);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("comment_card_drag"),
        ));
        painter.rect_filled(
            ghost,
            CornerRadius::same(10),
            drag.color.gamma_multiply(0.25),
        );
        painter.rect_stroke(
            ghost,
            CornerRadius::same(10),
            Stroke::new(1.5, drag.color),
            StrokeKind::Inside,
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    /// Cards of one page edge (`page` `None`: endless canvas, cards at the window edge).
    #[allow(clippy::too_many_arguments)]
    fn paint_margin_side(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
        page: Option<(f32, f32)>,
        side: Side,
        comments: &[Comment],
        index: usize,
    ) -> Option<CardEvent> {
        let left = side == Side::Left;
        // A page with comment pages: the cards go beside the whole row, not over a comment page.
        let span = page.map(|(w, _)| self.row_span(index, w));
        // Room between the page edge and the window edge.
        let room = match span {
            Some((l, _)) if left => view.to_screen(l, 0.0).x - 16.0 - (rect.left() + 8.0),
            Some((_, r)) => rect.right() - 8.0 - (view.to_screen(r, 0.0).x + 16.0),
            None => 0.0,
        };
        // No room left (e.g. first card on a fitted page): refit.
        if page.is_some()
            && room < 110.0
            && (self.zoom - self.fit_zoom).abs() < 0.02 * self.fit_zoom
        {
            self.fit_pending = true;
            ui.ctx().request_repaint();
        }
        let mut card_w = room.min(240.0);
        let mut x0 = match span {
            Some((l, _)) if left => view.to_screen(l, 0.0).x - 16.0 - card_w,
            Some((_, r)) => view.to_screen(r, 0.0).x + 16.0,
            None => 0.0,
        };
        if card_w < 110.0 {
            // Page zoomed in or moved: the cards stay visible and sit at the window edge over the page.
            card_w = (rect.width() * 0.28)
                .clamp(110.0, 200.0)
                .min(rect.width() - 16.0);
            if card_w < 90.0 {
                return None;
            }
            x0 = if left {
                rect.left() + 8.0
            } else {
                rect.right() - card_w - 8.0
            };
        }
        let pad = 8.0;
        let inner_w = card_w - 2.0 * pad;
        let mut min_y = rect.top() + 8.0;
        let mut event = None;
        for c in comments {
            let done = kritzel_core::comments::is_done(c);
            let sy = view.to_screen(c.x as f32, c.y as f32).y;
            let text = c.text.clone().unwrap_or_default();
            let galley = (!text.trim().is_empty()).then(|| {
                let mut job = egui::text::LayoutJob::simple(
                    text,
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(0x22, 0x22, 0x22),
                    inner_w,
                );
                // A ticked-off comment folds to one line.
                job.wrap.max_rows = if done { 1 } else { 6 };
                job.wrap.overflow_character = Some('…');
                painter.layout_job(job)
            });
            let head = 22.0;
            let text_h = galley.as_ref().map_or(0.0, |g| g.size().y);
            let has_ink = !done && c.ink.as_ref().is_some_and(|i| !i.is_empty());
            // The sheet at its own aspect ratio (it can be dragged larger).
            let [sheet_w, sheet_h] = kritzel_core::comments::sheet_size(c);
            let ink_h = if has_ink {
                inner_w * (sheet_h / sheet_w) as f32
            } else {
                0.0
            };
            let gap = if text_h > 0.0 && ink_h > 0.0 {
                6.0
            } else {
                0.0
            };
            let h = pad + head + text_h + gap + ink_h + pad;
            let top = (sy - 14.0).max(min_y);
            min_y = top + h + 8.0;
            if top > rect.bottom() {
                break;
            }
            if top + h < rect.top() {
                continue;
            }
            let color = render::comment_color(c);
            let dark = color.gamma_multiply(0.75);
            let reach = kritzel_core::comments::MARKER_RADIUS as f32
                * render::comment_marker_scale(view.zoom);
            let marker = view.to_screen(c.x as f32, c.y as f32)
                + vec2(if left { -reach } else { reach }, 0.0);
            let card = Rect::from_min_size(pos2(x0, top), vec2(card_w, h));
            self.card_rects.push(card);
            let dragged = self
                .card_drag
                .as_ref()
                .is_some_and(|d| d.id == c.id && d.page == index);
            let line_end = pos2(if left { card.right() } else { card.left() }, top + 14.0);
            painter.line_segment(
                [marker, line_end],
                Stroke::new(1.2, dark.gamma_multiply(0.6)),
            );
            let fade = |col: Color32| {
                if dragged {
                    col.gamma_multiply(0.4)
                } else {
                    col
                }
            };
            let fill = Color32::from_rgb(
                (color.r() as f32 * 0.12 + 255.0 * 0.88) as u8,
                (color.g() as f32 * 0.12 + 255.0 * 0.88) as u8,
                (color.b() as f32 * 0.12 + 255.0 * 0.88) as u8,
            );
            painter.rect_filled(card, CornerRadius::same(10), fade(fill));
            painter.rect_stroke(
                card,
                CornerRadius::same(10),
                Stroke::new(1.0, fade(dark)),
                StrokeKind::Inside,
            );
            let badge = pos2(x0 + pad + 9.0, top + pad + 9.0);
            painter.circle_filled(badge, 9.0, color);
            let luminance = 3 * color.r() as u32 + 6 * color.g() as u32 + color.b() as u32;
            let on = if luminance >= 1350 {
                Color32::from_rgb(0x3a, 0x2a, 0x00)
            } else {
                Color32::WHITE
            };
            painter.text(
                badge,
                Align2::CENTER_CENTER,
                format!("{}", self.comment_number(index, c)),
                egui::FontId::proportional(11.0),
                on,
            );
            // A named color is a category: its name next to the number.
            let rgb = (c.col.unwrap_or(kritzel_core::comments::DEFAULT_COLOR) as u32) & 0xFF_FFFF;
            if let Some(name) = kritzel_core::comments::color_name(&self.color_names, rgb) {
                painter.text(
                    badge + vec2(15.0, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    egui::FontId::proportional(11.0),
                    fade(dark),
                );
            }
            let mut cy = top + pad + head;
            if let Some(g) = galley {
                painter.galley(pos2(x0 + pad, cy), g, Color32::BLACK);
                cy += text_h + gap;
            }
            if has_ink && let Some(strokes) = &c.ink {
                let origin = pos2(x0 + pad, cy);
                let k = inner_w / sheet_w as f32;
                let clip =
                    painter.with_clip_rect(Rect::from_min_size(origin, vec2(inner_w, ink_h)));
                let to_screen = move |x: f32, y: f32| origin + vec2(x, y) * k;
                for e in strokes {
                    clip.add(render::element(e, k, &to_screen, &clip, &self.textures));
                }
            }
            // Tap: open. Drag: put the card on the other page edge (released over the other half of the page).
            let response = ui
                .interact(
                    card,
                    ui.scope_id().with(("comment_card", index, &c.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(crate::i18n::t(
                    "Antippen öffnet den Kommentar. Über die Seite ziehen legt die Karte auf die andere Seite.",
                ));
            if response.drag_started()
                && let Some(p) = response.interact_pointer_pos()
            {
                self.card_drag = Some(CardDrag {
                    page: index,
                    id: c.id.clone(),
                    grab: p - card.min,
                    size: card.size(),
                    color,
                });
            }
            if response.drag_stopped() {
                self.card_drag = None;
                if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                    event = Some(CardEvent::Drop(c.clone(), p));
                }
            } else if response.clicked() {
                event = Some(CardEvent::Open(c.clone()));
            }
        }
        event
    }

    pub fn comment_margin(&mut self, on: bool) {
        if self.comment_margin != on {
            self.comment_margin = on;
            self.fit_pending = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_leaves_room_for_filled_comments_only_when_the_margin_is_on() {
        let mut ed = super::super::test_util::editor_pages(1, Tool::Hand);
        assert_eq!(ed.margin_reserve(1000.0), 0.0, "ohne Kommentare kein Platz");
        let page = ed.page_ref().id.clone();
        ed.file
            .pages
            .get_mut(&page)
            .unwrap()
            .elements
            .push(Element::Comment(Comment {
                id: "c1".into(),
                x: 100.0,
                y: 100.0,
                n: 1.0,
                col: None,
                text: Some("Das ist ein Kommentar".into()),
                ink: None,
                extra: Default::default(),
            }));
        ed.margin_changed();
        assert_eq!(ed.margin_reserve(1000.0), 260.0, "höchstens 260");
        assert_eq!(ed.margin_reserve(500.0), 160.0, "32 % der Breite");
        ed.comment_margin(false);
        assert_eq!(ed.margin_reserve(1000.0), 0.0);
        ed.comment_margin(true);
        ed.show_comments = false;
        assert_eq!(
            ed.margin_reserve(1000.0),
            0.0,
            "ausgeblendete Kommentare brauchen keinen Platz"
        );
    }

    #[test]
    fn the_endless_notebook_shows_its_comments_at_the_window_edge_and_opens_them() {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(kritzel_core::KritzelFile::new(meta), None);
        assert!(ed.is_endless_page());
        ed.file
            .pages
            .entry("ep".into())
            .or_default()
            .elements
            .push(Element::Comment(Comment {
                id: "c1".into(),
                x: 300.0,
                y: 200.0,
                n: 1.0,
                col: None,
                text: Some("Im Endlosheft lesbar".into()),
                ink: None,
                extra: Default::default(),
            }));
        assert_eq!(ed.margin_comments_of(0).len(), 1, "Karte am Fensterrand");
        assert_eq!(
            ed.margin_reserve(1000.0),
            0.0,
            "die Fläche wird nicht schmaler"
        );
        assert!(
            ed.open_comment_at(300.0, 200.0),
            "Antippen des Markers öffnet"
        );
        assert!(ed.comment.is_some());
    }

    #[test]
    fn scrolling_reserves_the_margin_for_comments_on_any_page() {
        let mut ed = super::super::test_util::editor_pages(2, Tool::Hand);
        ed.scroll_pages = true;
        assert!(ed.scroll_mode());
        let second = ed.file.meta.pages[1].id.clone();
        ed.file
            .pages
            .get_mut(&second)
            .unwrap()
            .elements
            .push(Element::Comment(Comment {
                id: "c2".into(),
                x: 50.0,
                y: 80.0,
                n: 1.0,
                col: None,
                text: Some("Auf Seite 2".into()),
                ink: None,
                extra: Default::default(),
            }));
        ed.margin_changed();
        assert_eq!(ed.page, 0);
        assert!(ed.margin_comments_of(0).is_empty());
        assert_eq!(ed.margin_comments_of(1).len(), 1);
        assert_eq!(ed.margin_reserve(1000.0), 260.0, "Platz für das ganze Heft");
        ed.scroll_pages = false;
        assert_eq!(
            ed.margin_reserve(1000.0),
            0.0,
            "ohne Scrollen nur die aktuelle Seite"
        );
    }

    fn with_comments(json: serde_json::Value) -> Editor {
        let mut ed = super::super::test_util::editor_with(json, Tool::Pen("BALLPOINT"));
        ed.comment_preferences(true, kritzel_core::comments::DEFAULT_COLOR as i32);
        ed.comment_margin(true);
        ed.margin_changed();
        ed
    }

    #[test]
    fn cards_take_room_on_the_side_they_sit_on() {
        let ed = with_comments(serde_json::json!([
            {"t":"c","id":"r","x":100,"y":100,"n":1,"text":"rechts"}
        ]));
        assert_eq!(ed.margin_reserves(1000.0), (0.0, 260.0));
        let ed = with_comments(serde_json::json!([
            {"t":"c","id":"l","x":100,"y":100,"n":1,"text":"links","side":"left"}
        ]));
        assert_eq!(ed.margin_reserves(1000.0), (260.0, 0.0));
        // Both sides: each a little narrower.
        let ed = with_comments(serde_json::json!([
            {"t":"c","id":"l","x":100,"y":100,"n":1,"text":"links","side":"left"},
            {"t":"c","id":"r","x":100,"y":300,"n":2,"text":"rechts"}
        ]));
        assert_eq!(ed.margin_reserves(1000.0), (240.0, 240.0));
    }

    #[test]
    fn a_left_card_column_moves_the_fitted_page_to_the_right() {
        let mut ed = with_comments(serde_json::json!([
            {"t":"c","id":"l","x":100,"y":100,"n":1,"text":"links","side":"left"}
        ]));
        ed.fit_pending = true;
        let ctx = egui::Context::default();
        super::super::test_util::frame_with(&mut ed, &ctx, vec![], vec![]);
        let rect = ed.canvas_rect.unwrap();
        let (left, _) = ed.margin_reserves(rect.width() - ed.inset_left);
        let page_left = ed.view(rect).to_screen(0.0, 0.0).x;
        assert!(page_left - rect.left() >= left, "{page_left} {left}");
    }

    #[test]
    fn dragging_a_card_over_the_page_puts_it_on_the_left_and_undo_brings_it_back() {
        let mut ed = with_comments(serde_json::json!([
            {"t":"c","id":"note","x":200,"y":120,"n":1,"text":"Nach links"}
        ]));
        // With the selection tool a press on free space would start a selection rectangle.
        ed.select_tool(Tool::Lasso);
        ed.fit_pending = true;
        let ctx = egui::Context::default();
        let frame = |ed: &mut Editor, events| {
            super::super::test_util::frame_with(ed, &ctx, events, vec![]);
        };
        frame(&mut ed, vec![]);
        frame(&mut ed, vec![]);
        let rect = ed.canvas_rect.unwrap();
        let view = ed.view(rect);
        // The card sits right of the page, at the marker's height.
        let grab = egui::pos2(
            view.to_screen(600.0, 0.0).x + 16.0 + 30.0,
            view.to_screen(0.0, 120.0).y - 14.0 + 10.0,
        );
        let drop = view.to_screen(80.0, 300.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut ed, vec![egui::Event::PointerMoved(grab)]);
        frame(&mut ed, vec![button(grab, true)]);
        frame(
            &mut ed,
            vec![egui::Event::PointerMoved(grab + vec2(-40.0, 10.0))],
        );
        frame(&mut ed, vec![egui::Event::PointerMoved(drop)]);
        // The press on the card starts no tool: no selection rectangle, no lasso, no stroke (user report 2026-11-24).
        assert!(ed.card_drag.is_some());
        assert!(ed.pointer.rect.is_none() && ed.lasso.is_none() && !ed.drawing());
        frame(&mut ed, vec![button(drop, false)]);
        frame(&mut ed, vec![]);
        let side = |ed: &Editor| match ed.elements() {
            [Element::Comment(c)] => kritzel_core::comments::card_side(c),
            _ => panic!("comment missing"),
        };
        assert_eq!(side(&ed), Side::Left);
        assert!(ed.comment.is_none(), "dragging does not open it");
        assert_eq!(ed.margin_reserves(1000.0).0, 260.0, "room on the left now");
        ed.do_undo();
        assert_eq!(side(&ed), Side::Right);
    }

    #[test]
    fn dragging_a_card_with_the_pen_starts_no_selection() {
        use super::super::test_util::pen;
        use crate::pen::Phase;
        let mut ed = with_comments(serde_json::json!([
            {"t":"c","id":"note","x":200,"y":120,"n":1,"text":"Nach links"}
        ]));
        ed.select_tool(Tool::Lasso);
        ed.fit_pending = true;
        let ctx = egui::Context::default();
        let frame = |ed: &mut Editor, events, samples| {
            super::super::test_util::frame_with(ed, &ctx, events, samples);
        };
        frame(&mut ed, vec![], vec![]);
        frame(&mut ed, vec![], vec![]);
        let view = ed.view(ed.canvas_rect.unwrap());
        let grab = egui::pos2(
            view.to_screen(600.0, 0.0).x + 16.0 + 30.0,
            view.to_screen(0.0, 120.0).y - 14.0 + 10.0,
        );
        let drop = view.to_screen(80.0, 300.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // Windows also reports the pen as a mouse: the card gets the drag, the pen samples must start nothing.
        frame(&mut ed, vec![egui::Event::PointerMoved(grab)], vec![]);
        frame(
            &mut ed,
            vec![button(grab, true)],
            vec![pen(Phase::Down, grab)],
        );
        let mid = grab + vec2(-40.0, 10.0);
        frame(
            &mut ed,
            vec![egui::Event::PointerMoved(mid)],
            vec![pen(Phase::Move, mid)],
        );
        frame(
            &mut ed,
            vec![egui::Event::PointerMoved(drop)],
            vec![pen(Phase::Move, drop)],
        );
        assert!(ed.card_drag.is_some());
        assert!(
            ed.lasso.is_none() && ed.pointer.rect.is_none(),
            "no selection under the card drag"
        );
        frame(
            &mut ed,
            vec![button(drop, false)],
            vec![pen(Phase::Up, drop)],
        );
        assert!(ed.sel.is_empty());
    }

    /// Visual check without a window: `cargo test -p kritzel-desktop --lib comment_margin_snapshot -- --ignored`,
    /// image under `target/onenote-qa/randkommentar.png`.
    #[test]
    #[ignore]
    fn comment_margin_snapshot() {
        use crate::qa_render;
        let mut ed = super::super::test_util::editor_pages(1, Tool::Hand);
        {
            let id = ed.file.meta.pages[0].id.clone();
            ed.file.meta.pages[0].w = 960.0;
            ed.file.meta.pages[0].h = 540.0;
            ed.file
                .pages
                .get_mut(&id)
                .unwrap()
                .elements
                .push(Element::Comment(Comment {
                    id: "c1".into(),
                    x: 400.0,
                    y: 200.0,
                    n: 1.0,
                    col: None,
                    text: Some("Das ist ein Kommentar".into()),
                    ink: None,
                    extra: Default::default(),
                }));
            // A card dragged to the left edge.
            let mut left = Comment {
                id: "c2".into(),
                x: 150.0,
                y: 320.0,
                n: 2.0,
                col: Some(0xff1e88e5_u32 as i32 as i64),
                text: Some("Links abgelegt".into()),
                ink: None,
                extra: Default::default(),
            };
            kritzel_core::comments::set_card_side(&mut left, Side::Left);
            ed.file
                .pages
                .get_mut(&id)
                .unwrap()
                .elements
                .push(Element::Comment(left));
            ed.margin_changed();
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        for (name, zoom) in [
            ("randkommentar", None),
            ("randkommentar_klein", Some(0.5)),
            ("randkommentar_gross", Some(2.5)),
        ] {
            let mut output = None;
            for frame in 0..6 {
                if let (Some(z), true) = (zoom, frame >= 3) {
                    ed.zoom = z;
                    ed.offset = vec2(40.0, 40.0);
                }
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(1408.0, 864.0, frame), |ui| {
                    ed.canvas(
                        ui,
                        &Theme::LIGHT,
                        &crate::pen::PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                        true,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1408.0, 864.0, name);
            ed.fit_pending = true;
        }
    }
}
