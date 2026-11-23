//! Comments as cards to the right of the page with a line to the marker (legacy Android app
//! `InkPageView.drawSideNotes`, setting `commentMargin`). The page is fitted narrower for this; tapping a card opens
//! the comment. The endless notebook has no right page edge: there the cards of the comments visible in the window
//! sit at the right window edge (user feedback 2026-11-19: comments could not be read there at all).
use super::*;
use kritzel_core::model::Comment;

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

    /// Width to the right of the page for the cards (0 without comments). In the continuous view the space applies
    /// to the whole notebook as soon as any page has a comment (otherwise the width jumps while scrolling).
    pub(super) fn margin_reserve(&self, width: f32) -> f32 {
        // The endless canvas is not fitted; its cards lie over the canvas.
        if self.is_endless_page() {
            return 0.0;
        }
        let any = if self.scroll_mode() {
            (0..self.file.meta.pages.len()).any(|i| !self.margin_comments_of(i).is_empty())
        } else {
            !self.margin_comments_of(self.page).is_empty()
        };
        if any { (width * 0.32).min(260.0) } else { 0.0 }
    }

    /// Draw cards and connecting lines; `true` if a comment was tapped (it then opens).
    pub(super) fn paint_comment_margin(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
    ) {
        let mut open = None;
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
            let page_w = (!endless).then(|| self.file.meta.pages[index].w as f32);
            if let Some(c) = self.paint_margin_page(ui, painter, rect, page_view, page_w, &comments)
            {
                open = Some((index, c));
            }
        }
        if let Some((index, c)) = open {
            // Card of another page tapped: first make that page current, then open the comment.
            if index != self.page {
                self.go_aligned(index, super::scroll::Align::Keep);
            }
            self.open_comment(c, true);
        }
    }

    /// Cards of one page (`page_w` `None`: endless canvas, cards at the window edge); returns the tapped comment.
    fn paint_margin_page(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
        page_w: Option<f32>,
        comments: &[Comment],
    ) -> Option<Comment> {
        let mut x0 = page_w.map_or(rect.right(), |w| view.to_screen(w, 0.0).x + 16.0);
        // No room left on the right (e.g. first comment on a fitted page): refit.
        if page_w.is_some()
            && rect.right() - x0 < 110.0
            && (self.zoom - self.fit_zoom).abs() < 0.02 * self.fit_zoom
        {
            self.fit_pending = true;
            ui.ctx().request_repaint();
        }
        let mut card_w = (rect.right() - x0 - 8.0).min(240.0);
        if card_w < 110.0 {
            // Page zoomed in or moved: the cards stay visible and sit at the window edge over the page.
            card_w = (rect.width() * 0.28)
                .clamp(110.0, 200.0)
                .min(rect.width() - 16.0);
            if card_w < 90.0 {
                return None;
            }
            x0 = rect.right() - card_w - 8.0;
        }
        let pad = 8.0;
        let inner_w = card_w - 2.0 * pad;
        let mut min_y = rect.top() + 8.0;
        let mut open = None;
        for c in comments {
            let sy = view.to_screen(c.x as f32, c.y as f32).y;
            let text = c.text.clone().unwrap_or_default();
            let galley = (!text.trim().is_empty()).then(|| {
                let mut job = egui::text::LayoutJob::simple(
                    text,
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(0x22, 0x22, 0x22),
                    inner_w,
                );
                job.wrap.max_rows = 6;
                job.wrap.overflow_character = Some('…');
                painter.layout_job(job)
            });
            let head = 22.0;
            let text_h = galley.as_ref().map_or(0.0, |g| g.size().y);
            let has_ink = c.ink.as_ref().is_some_and(|i| !i.is_empty());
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
            let color =
                crate::ink::color(c.col.unwrap_or(kritzel_core::comments::DEFAULT_COLOR), "");
            let dark = color.gamma_multiply(0.75);
            let marker = view.to_screen(c.x as f32, c.y as f32)
                + vec2(
                    kritzel_core::comments::MARKER_RADIUS as f32
                        * render::comment_marker_scale(view.zoom),
                    0.0,
                );
            painter.line_segment(
                [marker, pos2(x0, top + 14.0)],
                Stroke::new(1.2, dark.gamma_multiply(0.6)),
            );
            let card = Rect::from_min_size(pos2(x0, top), vec2(card_w, h));
            let fill = Color32::from_rgb(
                (color.r() as f32 * 0.12 + 255.0 * 0.88) as u8,
                (color.g() as f32 * 0.12 + 255.0 * 0.88) as u8,
                (color.b() as f32 * 0.12 + 255.0 * 0.88) as u8,
            );
            painter.rect_filled(card, CornerRadius::same(10), fill);
            painter.rect_stroke(
                card,
                CornerRadius::same(10),
                Stroke::new(1.0, dark),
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
                format!("{}", c.n as i64),
                egui::FontId::proportional(11.0),
                on,
            );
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
            let response = ui.interact(
                card,
                ui.scope_id().with(("comment_card", &c.id)),
                Sense::click(),
            );
            if response.clicked() {
                open = Some(c.clone());
            }
        }
        open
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
