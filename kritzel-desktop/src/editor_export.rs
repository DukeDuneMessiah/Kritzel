//! Draw pages for PDF output: the same shapes as in the view (paper, PDF background, template,
//! elements), collected on a separate layer and taken out again before the screen.

use super::*;
use kritzel_core::pdf_export::Slice;

impl Editor {
    /// View for an export copy: comments as chosen in the dialog, tape as in the app.
    pub fn export_view(&mut self, comments: bool, cover_style: i32) {
        self.show_comments = comments;
        self.study.style = cover_style;
    }

    /// Regions that become PDF pages (rule in the core).
    pub fn export_slices(&self) -> Vec<Slice> {
        let endless = self.file.endless_data().ok();
        kritzel_core::pdf_export::slices(
            &self.file.meta,
            |id| {
                self.file
                    .pages
                    .get(id)
                    .map_or(&[], |p| p.elements.as_slice())
            },
            |id| {
                endless
                    .as_ref()
                    .map(|data| data.export_frames(id))
                    .unwrap_or_default()
            },
        )
    }

    /// Shapes of a region at scale `k` (pixels per page unit), origin at the top left. `false` while
    /// PDF backgrounds or images are still loading; then ask again in the next frame.
    /// `covers`: draw study covers closed (export dialog, default no).
    pub fn export_shapes(
        &mut self,
        ctx: &egui::Context,
        slice: &Slice,
        k: f32,
        covers: bool,
    ) -> (Vec<egui::epaint::ClippedShape>, bool) {
        let layer = egui::LayerId::new(
            egui::Order::Background,
            egui::Id::NULL.with("kritzel-pdf-export"),
        );
        let rect = slice.rect;
        let size = vec2((rect.r - rect.l) as f32, (rect.b - rect.t) as f32) * k;
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        let painter = egui::Painter::new(ctx.clone(), layer, clip);
        let (ox, oy) = (rect.l as f32, rect.t as f32);
        let to_screen = move |x: f32, y: f32| pos2((x - ox) * k, (y - oy) * k);
        let to_page = move |p: Pos2| (p.x / k + ox, p.y / k + oy);
        let Some(page) = self.file.meta.pages.get(slice.page).cloned() else {
            return (Vec::new(), true);
        };
        let mut ready = true;
        let endless = page.endless == Some(true);
        let (paper, tpl) = if endless {
            let config = self
                .file
                .endless_data()
                .ok()
                .and_then(|data| data.stored_config(&page.id));
            (
                config.as_ref().and_then(|c| c.paper),
                config.map_or_else(|| page.tpl.clone(), |c| c.bg),
            )
        } else {
            (kritzel_core::page_template::paper(&page), page.tpl.clone())
        };
        painter.rect_filled(clip, CornerRadius::ZERO, paint::paper_fill(paper));
        let page_rect = if endless {
            clip
        } else {
            Rect::from_min_max(to_screen(0.0, 0.0), to_screen(page.w as f32, page.h as f32))
        };
        if !endless {
            self.pdf_background(ctx, &painter, &page, page_rect, false);
            if let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) {
                let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0);
                ready &= self.textures.contains_key(&format!("pdf:{source}:{index}"));
            }
        }
        let bg = if endless {
            render::Background::endless(&tpl, paper)
        } else {
            render::Background::of(&page)
        };
        render::background(&painter, &bg, page_rect, k, endless, &to_screen, &to_page);
        let elements = self
            .file
            .pages
            .get(&page.id)
            .map(|p| p.elements.clone())
            .unwrap_or_default();
        render::load_images(ctx, &self.file, &elements, &mut self.textures);
        // Output frame: only its content, the rest of the paper page stays empty.
        let painter = match slice.clip {
            Some(b) => painter.with_clip_rect(
                Rect::from_two_pos(
                    to_screen(b.l as f32, b.t as f32),
                    to_screen(b.r as f32, b.b as f32),
                )
                .intersect(clip),
            ),
            None => painter,
        };
        for element in &elements {
            if !self.show_comments && matches!(element, Element::Comment(_)) {
                continue;
            }
            if let Element::Image(image) = element {
                ready &= self.textures.contains_key(&image.file);
            }
            // Comment markers with the numbers the app shows (`editor_comment_numbers`).
            let renumbered = self.numbered(slice.page, element);
            let element = renumbered.as_ref().unwrap_or(element);
            painter.add(render::element(
                element,
                k,
                &to_screen,
                &painter,
                &self.textures,
            ));
        }
        if covers && let Ok(study) = self.file.study_data() {
            let view = View {
                origin: pos2(-ox * k, -oy * k),
                zoom: k,
            };
            for cover in study.covers(&page.id) {
                study::paint_cover(
                    &painter,
                    view,
                    &cover,
                    study::Look::Closed,
                    self.study.style,
                    false,
                    &crate::theme::Theme::LIGHT,
                );
            }
        }
        let shapes = ctx.graphics_mut(|graphics| {
            let list = std::mem::take(graphics.entry(layer));
            list.all_entries().cloned().collect()
        });
        (shapes, ready)
    }
}
