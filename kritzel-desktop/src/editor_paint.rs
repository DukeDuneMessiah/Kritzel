//! Painting the canvas: sheet with template/PDF, finished elements (cached as a texture),
//! the running stroke with prediction, shape draft and overlays (ruler, lasso, selection, eraser).
use super::*;

#[derive(Clone, Copy, PartialEq)]
struct FinishedView {
    outside: Color32,
    page: usize,
    scrolling: bool,
    origin: Pos2,
    zoom: f32,
    clip: Rect,
    size: [u32; 2],
    pixels_per_point: f32,
    textures: usize,
}

impl FinishedView {
    fn layer_key(self, mut elements: DefaultHasher) -> u64 {
        (
            self.size,
            self.pixels_per_point.to_bits(),
            self.clip.min.x.to_bits(),
            self.clip.min.y.to_bits(),
            self.clip.max.x.to_bits(),
            self.clip.max.y.to_bits(),
            self.textures,
        )
            .hash(&mut elements);
        elements.finish()
    }

    fn image(self, texture: egui::TextureId) -> Shape {
        self.image_tinted(texture, Color32::WHITE)
    }

    fn image_tinted(self, texture: egui::TextureId, tint: Color32) -> Shape {
        let [width, height] = self.size;
        Shape::image(
            texture,
            Rect::from_min_size(
                Pos2::ZERO,
                vec2(width as f32, height as f32) / self.pixels_per_point,
            ),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            tint,
        )
    }

    fn paint(self, painter: &egui::Painter, texture: egui::TextureId) {
        painter.add(self.image(texture));
    }
}

/// Which elements lie below PDF text and ink: highlighters (strokes and shapes), unless they lie on an
/// image inserted before them (PDF page in the endless notebook, photo). There they stay visible above the image.
#[derive(Default)]
pub(super) struct UnderInk {
    images: Vec<kritzel_core::geom::Bounds>,
}

impl UnderInk {
    pub(super) fn marker(e: &Element) -> bool {
        match e {
            Element::Stroke(s) => s.pen == "HIGHLIGHTER",
            Element::Shape(s) => s.pen == "HIGHLIGHTER",
            _ => false,
        }
    }

    /// Call in page order.
    pub(super) fn is_under(&mut self, e: &Element) -> bool {
        if matches!(e, Element::Image(_)) {
            if let Some(bounds) = kritzel_core::selection::bounds(e) {
                self.images.push(bounds);
            }
            return false;
        }
        if !Self::marker(e) {
            return false;
        }
        if self.images.is_empty() {
            return true;
        }
        let Some(b) = kritzel_core::selection::bounds(e) else {
            return true;
        };
        !self
            .images
            .iter()
            .any(|i| i.l < b.r && b.l < i.r && i.t < b.b && b.t < i.b)
    }
}

pub(super) struct FinishedPage {
    view: FinishedView,
    prefix: DefaultHasher,
    append_from: Option<usize>,
}

impl FinishedPage {
    pub(super) fn after_append(mut self, index: usize) -> Option<Self> {
        // Scrolling may insert the new stroke in the middle of the visible layer.
        if self.view.scrolling {
            return None;
        }
        self.append_from.get_or_insert(index);
        Some(self)
    }
}

impl Editor {
    /// Sheet, shadow, PDF background and template; in the continuous view for every visible page.
    pub(super) fn paint_page(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        th: &Theme,
        cx: &CanvasFrame,
    ) {
        self.under_slots = None;
        if self.night != self.night_drawn {
            self.night_drawn = self.night;
            self.textures.retain(|key, _| !key.starts_with("pdf:"));
            self.media.forget_details();
            self.strip_cache.clear();
            self.invalidate_shapes();
        }
        if cx.endless {
            let view = cx.view;
            let to_screen = move |x, y| view.to_screen(x, y);
            let to_page = move |p| view.to_page(p);
            let paper = self.endless_paper_rect(cx.rect);
            if paper != cx.rect {
                painter.rect_filled(cx.rect, CornerRadius::ZERO, th.bg);
            }
            if paper.is_positive() {
                let painter = painter.with_clip_rect(paper);
                let color = self.endless_config().paper;
                let fill = self.paper_shown(paper_fill(color));
                painter.rect_filled(paper, CornerRadius::ZERO, fill);
                self.pdf_background(ui.ctx(), &painter, &self.page_ref().clone(), cx.rect, false);
                // Endless canvas: markers above the paper, below template and ink.
                self.under_slots = Some((painter.add(Shape::Noop), painter.add(Shape::Noop)));
                let tpl = self.endless_config().bg.clone();
                render::background(
                    &painter,
                    &render::Background::endless(&tpl, color),
                    paper,
                    view.zoom,
                    true,
                    &to_screen,
                    &to_page,
                );
                if !self.search_marks.is_empty() {
                    let page_id = self.page_ref().id.clone();
                    self.paint_search_marks(&painter, &page_id, view);
                }
            }
            return;
        }
        // Order from bottom to top (user request, 2026-11-16): paper, highlighter, PDF text and template, then
        // the remaining ink (`paint_finished`). This keeps highlighted text sharp and legible. First all sheets, then
        // the slots for the marker layer and the running marker, then the PDF images (transparent background).
        let pages = self.drawn_pages(cx.rect, cx.view, 0.0);
        for (j, view) in &pages {
            let page = &self.file.meta.pages[*j];
            let page_rect = Rect::from_min_size(
                view.to_screen(0.0, 0.0),
                vec2(page.w as f32, page.h as f32) * view.zoom,
            );
            painter.rect_filled(
                page_rect.translate(vec2(0.0, 4.0)).expand(3.0),
                CornerRadius::same(4),
                Color32::from_black_alpha(if th.dark { 90 } else { 28 }),
            );
            let color = kritzel_core::page_template::paper(page);
            painter.rect_filled(
                page_rect,
                CornerRadius::ZERO,
                self.paper_shown(paper_fill(color)),
            );
            // PDF pages: white background under the transparent PDF image, also on colored paper.
            if page.extra.contains_key("src") && color.is_some() {
                painter.rect_filled(
                    page_rect,
                    CornerRadius::ZERO,
                    self.paper_shown(Color32::WHITE),
                );
            }
        }
        self.under_slots = Some((painter.add(Shape::Noop), painter.add(Shape::Noop)));
        for (j, view) in pages {
            let page = self.file.meta.pages[j].clone();
            let to_screen = move |x, y| view.to_screen(x, y);
            let to_page = move |p| view.to_page(p);
            let page_rect = Rect::from_min_size(
                to_screen(0.0, 0.0),
                vec2(page.w as f32, page.h as f32) * view.zoom,
            );
            self.pdf_background(ui.ctx(), painter, &page, page_rect, true);
            self.pdf_detail(ui.ctx(), painter, &page, page_rect);
            render::background(
                painter,
                &render::Background::of(&page),
                page_rect,
                view.zoom,
                false,
                &to_screen,
                &to_page,
            );
            self.paint_pdf_matches(painter, &page, page_rect);
            if !self.search_marks.is_empty() {
                self.paint_search_marks(painter, &page.id, view);
            }
        }
    }

    /// An inserted task sticks to the top of the screen as soon as it has scrolled up out of view (as in the
    /// earlier versions of the legacy Android app). Rule in the core (`task_clip::pinned`); only the frontmost
    /// elements are searched, so that the per-frame work does not grow with the notebook. Display only, catches no
    /// input.
    pub(super) fn paint_pinned_task(&self, painter: &egui::Painter, rect: Rect, view: View) {
        use kritzel_core::task_clip::{self, TaskBox};
        for (j, page_view) in self.drawn_pages(rect, view, 0.0) {
            let page = &self.file.meta.pages[j];
            let Some(content) = self.file.pages.get(&page.id) else {
                continue;
            };
            let mut tasks: Vec<(TaskBox, &kritzel_core::model::Image)> = content
                .elements
                .iter()
                .take(task_clip::SCAN_LIMIT)
                .filter(|e| task_clip::is_task_image(e))
                .filter_map(|e| match e {
                    Element::Image(i) => Some((TaskBox { y: i.y, h: i.h }, i)),
                    _ => None,
                })
                .collect();
            if tasks.is_empty() {
                continue;
            }
            tasks.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
            let top = f64::from((rect.top() - page_view.origin.y) / page_view.zoom);
            let page_h = if self.is_endless_page() { 1e9 } else { page.h };
            let boxes: Vec<TaskBox> = tasks.iter().map(|t| t.0).collect();
            let Some((i, y)) = task_clip::pinned(&boxes, top, page_h) else {
                continue;
            };
            let image = tasks[i].1;
            let r = Rect::from_min_max(
                page_view.to_screen(image.x as f32, y as f32),
                page_view.to_screen((image.x + image.w) as f32, (y + image.h) as f32),
            );
            let Some(Some(texture)) = self.textures.get(&image.file) else {
                continue;
            };
            painter.add(Shape::image(
                texture.id(),
                r,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            ));
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                egui::Stroke::new(1.5, Color32::from_rgb(0x3b, 0x82, 0xf6)),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// Finished elements of the page. With a GPU they are painted as one texture and the return value is empty;
    /// without a GPU the shapes are returned and drawn with the rest.
    pub(super) fn paint_finished(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
        outside: Color32,
    ) -> Vec<Shape> {
        let ppp = ui.ctx().pixels_per_point();
        let content = ui.ctx().content_rect().size() * ppp;
        let size = [content.x.round() as u32, content.y.round() as u32];
        let mut finished_view = FinishedView {
            outside,
            page: self.page,
            scrolling: self.scroll_mode(),
            origin: view.origin,
            zoom: view.zoom,
            clip: rect,
            size,
            pixels_per_point: ppp,
            textures: self.textures.len(),
        };
        // Editing and eraser previews can hide or replace elements without
        // modifying the document. Cache only a complete, stable page texture.
        // Selection preview: a pure move translates the finished shapes; otherwise the content is redrawn
        // transformed (scaling, rotating, two fingers), so the result is visible immediately.
        let preview = self.selection_preview();
        let drag = preview
            .filter(|tf| !tf.reshapes())
            .map(|tf| vec2(tf.dx as f32, tf.dy as f32) * view.zoom);
        // Coordinate systems with their curves and areas look during the gesture as they will when it ends.
        let live = preview.map_or_else(Vec::new, |tf| self.live_charts(tf));
        let editing_shape = self.shape_touch.is_some() || self.image_touch.is_some();
        let stable = self.erase_session.is_none()
            && self.text_edit.is_none()
            && preview.is_none()
            && !editing_shape;
        // Take over finished decoded images, but not while writing (every new texture redraws the
        // window, PERFORMANCE_RULES rule 1). Their placeholder shapes are set anew.
        let quiet = self.media_quiet();
        let budget = if quiet { 2 } else { 0 };
        let mut arrived = self.images.poll(ui.ctx(), &mut self.textures, budget);
        let page_id = self.page_ref().id.clone();
        let gif_changed = if let Some(page) = self.file.pages.get(&page_id) {
            self.images
                .advance_gifs(ui.ctx(), &mut self.textures, &page.elements, !quiet)
        } else {
            Vec::new()
        };
        let gifs_advanced = !gif_changed.is_empty();
        arrived.extend(gif_changed);
        if !arrived.is_empty() {
            for page in self.file.pages.values() {
                for e in &page.elements {
                    if let Element::Image(i) = e
                        && arrived.contains(&i.file)
                    {
                        self.cache.remove(&i.id);
                    }
                }
            }
            if gifs_advanced {
                self.finished_page = None;
            }
            finished_view.textures = self.textures.len();
        }
        if self.images.busy() {
            // Only while images are missing; afterwards no further frames.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        let saved = self.finished_page.take();
        if stable
            && !self.page_layer.redraw_pending()
            && !self.under_layer.redraw_pending()
            && !self.under_merge_layer.redraw_pending()
            && let Some(texture) = self.page_layer.texture()
            && let Some(mut cached) = saved
            && cached.view == finished_view
            && cached
                .append_from
                .take()
                .is_none_or(|from| self.append_dry_ink(ui, painter, &mut cached, from))
        {
            self.finished_page = Some(cached);
            self.paint_under(painter, finished_view, Vec::new());
            finished_view.paint(painter, texture);
            return Vec::new();
        }
        // While zooming/panning: only transform the finished vector shapes of all elements instead of re-laying them
        // out (smooth, no gaps when zooming out). Only while the cache shows the same page in the same state (not on
        // page switch, undo, erasing).
        let stamp = self.layer_stamp();
        if self.erase_session.is_none() && drag.is_none() && !editing_shape {
            if let Some(layer) = self.gesture.moving(ui.ctx(), view, stamp) {
                let (under, over) = self.moved_shapes(layer, view, painter);
                self.set_under(painter, Shape::Vec(under));
                return over;
            }
        }
        let zoom = view.zoom;
        let mut finished = Vec::new();
        let mut key = DefaultHasher::new();
        let previous_count = self.page_layer_count;
        let mut previous_prefix = None;
        let mut ink_suffix = true;
        // Highlighters separate: their own layer below PDF text and ink, with their own key.
        let mut under = Vec::new();
        let mut under_key = DefaultHasher::new();
        // Markers that merge where they overlap: their own opaque layer (only with a GPU and a settled page).
        let use_merge = render::GPU.get().is_some() && preview.is_none() && !editing_shape;
        let mut under_merge = Vec::new();
        let mut merge_key = DefaultHasher::new();
        let under_previous = self.under_layer_count;
        let mut under_prefix = None;
        // Keep shapes ready for one window height above and below the window (continuous; no gaps when
        // zooming out). When flipping pages, only the current page.
        let endless = self
            .is_endless_page()
            .then(|| (self.endless_paper_rect(rect), self.endless_config().paper));
        for (j, page_view) in self.drawn_pages(rect, view, rect.height()) {
            let to_screen = move |x, y| page_view.to_screen(x, y);
            let page_id = self.file.meta.pages[j].id.clone();
            let els: &[Element] = match &self.erase_session {
                Some(session) if j == self.page => &session.page().elements,
                _ => self
                    .file
                    .pages
                    .get(&page_id)
                    .map_or(&[], |page| &page.elements),
            };
            // Visible images first; decoding happens in the background, until then a placeholder is shown.
            render::request_images(&mut self.images, &self.file, els, &mut self.textures, |i| {
                Rect::from_min_max(
                    to_screen(i.x as f32, i.y as f32),
                    to_screen((i.x + i.w) as f32, (i.y + i.h) as f32),
                )
                .intersects(rect)
            });
            let page = &self.file.meta.pages[j];
            let (sheet, paper) = endless.unwrap_or_else(|| {
                (
                    Rect::from_min_size(
                        to_screen(0., 0.),
                        vec2(page.w as f32, page.h as f32) * zoom,
                    ),
                    kritzel_core::page_template::paper(page),
                )
            });
            let pdf = page.extra.contains_key("src");
            let mut backdrop = render::chart::Backdrop {
                sheet,
                paper: self.paper_shown(if pdf {
                    Color32::WHITE
                } else {
                    paper_fill(paper)
                }),
                outside: finished_view.outside,
                textured: pdf,
            };
            let cache_view = (page_view.origin.x, page_view.origin.y, zoom);
            let mut under_ink = UnderInk::default();
            let mut opaque_plots = Vec::new();
            for e in els {
                if let Element::Diagram(d) = e
                    && !d
                        .s
                        .get("tr")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false)
                {
                    opaque_plots.push(Rect::from_min_size(
                        to_screen(d.x as f32, d.y as f32),
                        vec2(d.w as f32, d.h as f32) * zoom,
                    ));
                }
                if matches!(e, Element::Image(_)) {
                    backdrop.textured = true;
                }
                let draw = |element: &Element| {
                    backdrop.adapt(
                        element,
                        &opaque_plots,
                        render::element(element, zoom, &to_screen, painter, &self.textures),
                    )
                };
                // Also for skipped elements, so that images count for the following markers.
                let below = under_ink.is_under(e);
                if !self.show_comments && matches!(e, Element::Comment(_)) {
                    continue;
                }
                let Some(id) = e.id() else { continue };
                // Wires of a dragged component are drawn where they are going (below).
                if j == self.page
                    && drag.is_some()
                    && self
                        .live_wires
                        .as_ref()
                        .is_some_and(|(_, hidden, _)| hidden.contains(id))
                {
                    continue;
                }
                if j == self.page
                    && let Some(element) = live.iter().find(|e| e.id() == Some(id))
                {
                    finished.push(draw(element));
                    continue;
                }
                if j == self.page
                    && let Some(tf) = preview.filter(|_| drag.is_none())
                    && self.preview_moves(id)
                {
                    if let Ok(element) = kritzel_core::selection::transform(e, tf) {
                        finished.push(draw(&element));
                    }
                    continue;
                }
                if j == self.page
                    && let Some(touch) = &self.image_touch
                    && touch.preview.id == id
                {
                    let element = Element::Image(touch.preview.clone());
                    finished.push(render::element(
                        &element,
                        zoom,
                        &to_screen,
                        painter,
                        &self.textures,
                    ));
                    continue;
                }
                if j == self.page
                    && let Some(touch) = &self.shape_touch
                    && touch.preview.id == id
                {
                    let element = Element::Shape(touch.preview.clone());
                    finished.push(render::element(
                        &element,
                        zoom,
                        &to_screen,
                        painter,
                        &self.textures,
                    ));
                    continue;
                }
                if self
                    .text_edit
                    .as_ref()
                    .and_then(|draft| draft.existing.as_ref())
                    .is_some_and(|text| text.id == id)
                {
                    continue;
                }
                // Table being edited: drawn live on the canvas (`editor_table_inline.rs`).
                if j == self.page && self.inline_table.as_ref().is_some_and(|t| t.id == id) {
                    continue;
                }
                // Card being written: its editor draws it (`editor_note_card.rs`).
                if j == self.page && self.cards.hides(id) {
                    continue;
                }
                if below {
                    if under.len() == under_previous {
                        under_prefix = Some(under_key.clone());
                    }
                } else {
                    if finished.len() == previous_count {
                        previous_prefix = Some(key.clone());
                    }
                    if finished.len() >= previous_count {
                        ink_suffix &= matches!(e, Element::Stroke(_));
                    }
                }
                // A free comment marker shows its number through the notebook (`editor_comment_numbers`); it is
                // drawn again when that number changes. Anchored comments draw their badge elsewhere.
                let renumbered = self.numbered(j, e);
                let e = renumbered.as_ref().unwrap_or(e);
                let number = match e {
                    Element::Comment(c) => c.n.to_bits(),
                    Element::Diagram(_) => backdrop.key(),
                    Element::Shape(s)
                        if s.k == kritzel_core::signal::KIND || s.extra.contains_key("area") =>
                    {
                        backdrop.key()
                    }
                    _ => 0,
                };
                if !self
                    .cache
                    .get(id)
                    .is_some_and(|c| c.view == cache_view && c.number == number)
                {
                    let shape = draw(e);
                    self.page_layer_gen += 1;
                    self.cache.insert(
                        id.to_string(),
                        Cached {
                            view: cache_view,
                            shape,
                            revision: self.page_layer_gen,
                            number,
                        },
                    );
                } else if render::has_galleys(e) {
                    // Text galleys point into egui's font atlas, which can be cleared at any time
                    // (scaling, atlas 80 % full). Therefore re-lay them out every frame (egui caches the galleys
                    // itself); unchanged = no new generation, the page texture is not redrawn.
                    let shape = draw(e);
                    if let Some(c) = self.cache.get_mut(id) {
                        c.shape = shape;
                    }
                }
                let revision = self.cache[id].revision;
                if below && use_merge && render::is_merge_marker(e) {
                    let opaque = match self.merge_cache.get(id) {
                        Some((r, shape)) if *r == revision => Some(shape.clone()),
                        _ => render::opaque_marker(e, zoom, &to_screen).inspect(|shape| {
                            self.merge_cache
                                .insert(id.to_string(), (revision, shape.clone()));
                        }),
                    };
                    if let Some(mut shape) = opaque {
                        (id, revision).hash(&mut merge_key);
                        if j == self.page
                            && let Some(delta) = drag
                            && self.preview_moves(id)
                        {
                            shape.translate(delta);
                        }
                        under_merge.push(shape);
                        continue;
                    }
                }
                let cached = &self.cache[id];
                (id, cached.revision).hash(if below { &mut under_key } else { &mut key });
                let mut shape = cached.shape.clone();
                if j == self.page
                    && let Some(delta) = drag
                    && self.preview_moves(id)
                {
                    shape.translate(delta);
                }
                if below {
                    under.push(shape);
                } else {
                    finished.push(shape);
                }
            }
            if j == self.page
                && drag.is_some()
                && let Some((_, _, drawn)) = &self.live_wires
            {
                finished.extend(
                    drawn
                        .iter()
                        .map(|e| render::element(e, zoom, &to_screen, painter, &self.textures)),
                );
            }
        }
        // Finished elements as one texture; every frame then only costs the running stroke.
        if render::GPU.get().is_none() || preview.is_some() || editing_shape {
            self.set_under(painter, Shape::Vec(under));
            return finished;
        }
        finished_view.textures = self.textures.len();
        let layer_key = finished_view.layer_key(key.clone());
        let appended = ink_suffix
            && previous_prefix.is_some_and(|prefix| {
                self.page_layer.append_ink(
                    finished_view.layer_key(prefix),
                    layer_key,
                    ui.ctx(),
                    size,
                    ppp,
                    rect,
                    &finished[previous_count..],
                    None,
                )
            });
        // Marker layer: a new marker is appended (only its area is redrawn), otherwise redrawn on change.
        let under_layer_key = finished_view.layer_key(under_key);
        let mut under_changed = false;
        if under.is_empty() {
            self.under_layer.invalidate();
        } else {
            under_changed = under_prefix.is_some_and(|prefix| {
                self.under_layer.append_ink(
                    finished_view.layer_key(prefix),
                    under_layer_key,
                    ui.ctx(),
                    size,
                    ppp,
                    rect,
                    &under[under_previous..],
                    None,
                )
            });
            if !under_changed && self.under_layer.stale(under_layer_key) {
                self.under_layer.draw(
                    ui.ctx(),
                    size,
                    ppp,
                    rect,
                    &under,
                    eframe::wgpu::FilterMode::Nearest,
                );
                under_changed = true;
            }
            if self.under_layer.redraw_pending() {
                ui.ctx().request_repaint();
            }
        }
        self.under_layer_count = under.len();
        // Merging markers: opaque into their own layer, drawn again completely when something changes.
        self.under_merge_count = under_merge.len();
        if under_merge.is_empty() {
            self.under_merge_layer.invalidate();
            self.merge_cache.clear();
        } else {
            let merge_layer_key = finished_view.layer_key(merge_key);
            if self.under_merge_layer.stale(merge_layer_key) {
                self.under_merge_layer.draw(
                    ui.ctx(),
                    size,
                    ppp,
                    rect,
                    &under_merge,
                    eframe::wgpu::FilterMode::Nearest,
                );
                under_changed = true;
            }
            if self.under_merge_layer.redraw_pending() {
                ui.ctx().request_repaint();
            }
        }
        let ink_stale = !appended && self.page_layer.stale(layer_key);
        if ink_stale {
            self.page_layer.draw(
                ui.ctx(),
                size,
                ppp,
                rect,
                &finished,
                eframe::wgpu::FilterMode::Nearest,
            );
        }
        if appended || ink_stale || under_changed {
            self.gesture.layer = Some(super::view::LayerView {
                origin: view.origin,
                zoom: view.zoom,
                stamp,
            });
        }
        // New font sizes only reach the GPU font atlas at the end of the frame: draw the texture again in the next
        // frame (`stale` remembers that) and request that frame right away, otherwise text stays empty
        // until some other input happens to arrive.
        if self.page_layer.redraw_pending() {
            ui.ctx().request_repaint();
        }
        let Some(tex) = self.page_layer.texture() else {
            self.set_under(painter, Shape::Vec(under));
            return finished;
        };
        self.paint_under(painter, finished_view, under);
        self.page_layer_count = finished.len();
        self.finished_page = stable.then_some(FinishedPage {
            view: finished_view,
            prefix: key,
            append_from: None,
        });
        finished_view.paint(painter, tex);
        Vec::new()
    }

    fn append_dry_ink(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        cached: &mut FinishedPage,
        from: usize,
    ) -> bool {
        let Some(suffix) = self
            .file
            .pages
            .get(&self.page_ref().id)
            .and_then(|page| page.elements.get(from..))
        else {
            return false;
        };
        let finished = cached.view;
        let view = View {
            origin: finished.origin,
            zoom: finished.zoom,
        };
        let to_screen = |x, y| view.to_screen(x, y);
        let mut prefix = cached.prefix.clone();
        let mut shapes = Vec::with_capacity(suffix.len());
        for element in suffix {
            let Element::Stroke(stroke) = element else {
                return false;
            };
            // Highlighters belong to the layer below: full pass (`paint_finished`), which appends them there.
            if stroke.pen == "HIGHLIGHTER" || self.cache.contains_key(&stroke.id) {
                return false;
            }
            let shape = render::element(element, view.zoom, &to_screen, painter, &self.textures);
            self.page_layer_gen += 1;
            (&stroke.id, self.page_layer_gen).hash(&mut prefix);
            self.cache.insert(
                stroke.id.clone(),
                Cached {
                    view: (view.origin.x, view.origin.y, view.zoom),
                    shape: shape.clone(),
                    revision: self.page_layer_gen,
                    number: 0,
                },
            );
            shapes.push(shape);
        }
        if !self.page_layer.append_ink(
            finished.layer_key(cached.prefix.clone()),
            finished.layer_key(prefix.clone()),
            ui.ctx(),
            finished.size,
            finished.pixels_per_point,
            finished.clip,
            &shapes,
            None,
        ) {
            return false;
        }
        self.page_layer_count += suffix.len();
        cached.prefix = prefix;
        self.gesture.layer = Some(super::view::LayerView {
            origin: view.origin,
            zoom: view.zoom,
            stamp: self.layer_stamp(),
        });
        true
    }

    /// Shapes from the cache (laid out in view `layer`) transformed into the current view; in the
    /// continuous view for all pages whose shapes are ready.
    fn moved_shapes(
        &self,
        layer: super::view::LayerView,
        view: View,
        painter: &egui::Painter,
    ) -> (Vec<Shape>, Vec<Shape>) {
        let tf = super::view::ViewGesture::transform(layer, view);
        let editing = self
            .text_edit
            .as_ref()
            .and_then(|d| d.existing.as_ref())
            .map(|t| t.id.as_str());
        let pages: Vec<(usize, Pos2)> = if self.row_view() {
            self.row_offsets()
                .into_iter()
                .map(|(j, x)| (j, layer.origin + vec2(x * layer.zoom, 0.0)))
                .collect()
        } else if self.scroll_mode() {
            let lay = self.doc_layout();
            let (cx, cy) = lay.origin(self.page);
            (0..lay.origins.len())
                .map(|j| {
                    let (x, y) = lay.origin(j);
                    (
                        j,
                        layer.origin + vec2((x - cx) as f32, (y - cy) as f32) * layer.zoom,
                    )
                })
                .collect()
        } else {
            vec![(self.page, layer.origin)]
        };
        let (mut under, mut out) = (Vec::new(), Vec::new());
        for (j, origin) in pages {
            let set_in = (origin.x, origin.y, layer.zoom);
            let Some(page) = self.file.pages.get(&self.file.meta.pages[j].id) else {
                continue;
            };
            let mut under_ink = UnderInk::default();
            for element in &page.elements {
                let below = under_ink.is_under(element);
                let Some(id) = element.id().filter(|id| Some(*id) != editing) else {
                    continue;
                };
                let Some(cached) = self.cache.get(id).filter(|c| c.view == set_in) else {
                    continue;
                };
                let renumbered = self.numbered(j, element);
                let element = renumbered.as_ref().unwrap_or(element);
                let mut shape = if render::has_galleys(element) {
                    // The rasterized dry layer can outlive a font-atlas rebuild.
                    // Refresh glyphs only when using the vector gesture path.
                    let old_view = View {
                        origin,
                        zoom: layer.zoom,
                    };
                    render::element(
                        element,
                        layer.zoom,
                        &|x, y| old_view.to_screen(x, y),
                        painter,
                        &self.textures,
                    )
                } else {
                    cached.shape.clone()
                };
                shape.transform(tf);
                if below {
                    under.push(shape);
                } else {
                    out.push(shape);
                }
            }
        }
        (under, out)
    }

    /// Put finished markers in their slot below PDF text and ink (without a slot: draw at this position).
    fn set_under(&mut self, painter: &egui::Painter, shape: Shape) {
        match self.under_slots {
            Some((slot, _)) => painter.set(slot, shape),
            None => {
                painter.add(shape);
            }
        }
    }

    /// Marker layer as a texture in its slot; without a GPU texture, the shapes themselves.
    fn paint_under(&mut self, painter: &egui::Painter, view: FinishedView, shapes: Vec<Shape>) {
        if self.under_layer_count == 0 && self.under_merge_count == 0 {
            return;
        }
        let mut layers = Vec::new();
        match self.under_layer.texture() {
            Some(texture) if self.under_layer_count > 0 => layers.push(view.image(texture)),
            Some(_) => {}
            None => layers.extend(shapes),
        }
        if self.under_merge_count > 0
            && let Some(texture) = self.under_merge_layer.texture()
        {
            // Opaque layer, laid over with the marker opacity: overlapping markers look like one area.
            let alpha = ink::color(0xFF00_0000_u32 as i64, "HIGHLIGHTER").a();
            layers.push(view.image_tinted(texture, Color32::from_white_alpha(alpha)));
        }
        self.set_under(painter, Shape::Vec(layers));
    }

    /// Page and content state (undo steps, element count), for the page texture while moving along.
    fn layer_stamp(&self) -> u64 {
        let mut h = DefaultHasher::new();
        (
            &self.page_ref().id,
            self.undo.len(),
            self.redo.len(),
            self.show_comments,
            self.elements().len(),
        )
            .hash(&mut h);
        h.finish()
    }

    /// Everything that is currently changing: pending point, running stroke with prediction, shape draft.
    pub(super) fn push_live_shapes(
        &mut self,
        painter: &egui::Painter,
        th: &Theme,
        view: View,
        shapes: &mut Vec<Shape>,
    ) {
        let to_screen = move |x, y| view.to_screen(x, y);
        let zoom = view.zoom;
        self.paint_hold_ring(painter, &to_screen);
        if let Some(dot) = &self.pending_dot {
            shapes.push(render::element(
                &dot.element,
                zoom,
                &to_screen,
                painter,
                &self.textures,
            ));
        }
        if !self.held_shapes.is_empty() {
            for element in &self.held_shapes {
                shapes.push(render::element(
                    element,
                    zoom,
                    &to_screen,
                    painter,
                    &self.textures,
                ));
            }
            // Only the held preview draws an annotation before the user has accepted it.
            if let [Element::Shape(line)] = self.held_shapes.as_slice()
                && let Some(angle) = kritzel_core::angle_shape::Angle::of(line)
            {
                Self::paint_held_angle(painter, &to_screen, angle, line, zoom);
            } else if let [Element::Shape(line)] = self.held_shapes.as_slice()
                && matches!(line.k.as_str(), "LINE" | "ARROW" | "DOUBLE_ARROW")
                && line.p.len() >= 4
            {
                Self::paint_angle_badge(
                    painter,
                    th,
                    &to_screen,
                    (line.p[0], line.p[1]),
                    (line.p[2], line.p[3]),
                    zoom,
                );
            } else if let [Element::Shape(first), Element::Shape(second)] =
                self.held_shapes.as_slice()
                && first.k == "LINE"
                && second.k == "LINE"
                && let ([ax, ay, bx, by], [_, _, cx, cy]) = (&first.p[..], &second.p[..])
            {
                let degrees =
                    kritzel_core::shape_recognition::angle([*ax, *ay], [*bx, *by], [*cx, *cy]);
                Self::paint_degree_badge(painter, th, to_screen(*bx as f32, *by as f32), degrees);
            }
            return;
        }
        // A patterned mesh draws only real samples. It has no prediction tail to repaint or expire.
        let predicted = if self.hl() || self.pen_dash == 0 {
            self.prediction_tail(view)
        } else {
            None
        };
        let tail = predicted
            .as_ref()
            .map_or(&[][..], |(points, count)| &points[..*count]);
        if !tail.is_empty()
            && let (Some(pr), Some(last)) = (&self.predictor, self.predict_received)
        {
            let expiry = std::time::Duration::from_secs_f64(pr.expiry_ms() / 1000.);
            // Even when idle, no speculative tip stays on the last frame.
            painter
                .ctx()
                .request_repaint_after(expiry.saturating_sub(last.elapsed()));
        }
        #[cfg(target_os = "linux")]
        crate::cursor_tip_linux::offer_style(
            (!self.input_blocked
                && self.ruler.is_none()
                && self.text_edit.is_none()
                && matches!(self.tool, Tool::Pen(_))
                && !self.shortcut_eraser
                && self.pen_dash == 0)
                .then(|| crate::cursor_tip_linux::Style {
                    clip: painter.clip_rect(),
                    pen: self.pen_name(),
                    width: self.width() as f32 * zoom,
                    color: ink::color(self.color() as i32 as i64, self.pen_name()),
                }),
        );
        #[cfg(windows)]
        if !self.input_blocked
            && self.ruler.is_none()
            && self.text_edit.is_none()
            && matches!(self.tool, Tool::Pen(_))
            && !self.shortcut_eraser
            // A dashed line is drawn by the dashed mesh below; the solid native trail would fill the gaps.
            && self.pen_dash == 0
        {
            crate::ink_trail::offer_style(
                painter.clip_rect(),
                self.pen_name(),
                self.width() as f32 * zoom,
                ink::color(self.color() as i32 as i64, self.pen_name()),
            );
        }
        if let Some(l) = &self.live {
            #[cfg(any(windows, target_os = "linux"))]
            if !self.input_blocked
                && self.ruler.is_none()
                && self.text_edit.is_none()
                && self.pen_dash == 0
                && let Some([x, y, p]) = l.as_chunks::<3>().0.last()
            {
                crate::native_wet::offer(
                    painter.clip_rect(),
                    painter.ctx().pixels_per_point(),
                    to_screen(*x as f32, *y as f32),
                    *p as f32,
                    self.pen_name(),
                    self.width() as f32 * zoom,
                    ink::color(self.color() as i32 as i64, self.pen_name()),
                );
            }
            if self.pen_name() == "HIGHLIGHTER" {
                // Opaque into its own layer, with the marker opacity on top: as strong as the merged
                // area of the finished stroke, but without its compute time every frame. Without a GPU as before.
                let color = self.color() as i32 as i64;
                let (mesh, alpha) =
                    ink::marker_mesh_opaque(l, color, self.width(), zoom, to_screen, tail);
                let live = self
                    .marker_layer
                    .update(painter.ctx(), painter.clip_rect(), mesh, alpha)
                    .unwrap_or_else(|| {
                        Shape::mesh(ink::marker_mesh(
                            l,
                            color,
                            self.width(),
                            zoom,
                            to_screen,
                            tail,
                        ))
                    });
                // Like the finished marker below PDF text and ink: nothing jumps on lift-off.
                match self.under_slots {
                    Some((_, slot)) => painter.set(slot, live),
                    None => shapes.push(live),
                }
            } else if self.pen_dash != 0 {
                // Dashed, dotted or dash-dot: same mesh as the finished stroke, so nothing changes on lift-off.
                // Only while drawing a dashed line; the solid pen path above stays untouched.
                shapes.push(Shape::mesh(ink::dashed_stroke_mesh(
                    l,
                    self.pen_name(),
                    self.color() as i32 as i64,
                    self.width(),
                    self.pen_dash & 0xF,
                    zoom,
                    to_screen,
                    0.35,
                    kritzel_core::ink_geometry::FEATHER,
                )));
            } else {
                let mut wet_key = DefaultHasher::new();
                let pen = self.pen_name();
                let color = self.color() as i32 as i64;
                let width = self.width();
                (
                    pen,
                    color,
                    width.to_bits(),
                    zoom.to_bits(),
                    self.smoothing,
                    view.origin.x.to_bits(),
                    view.origin.y.to_bits(),
                )
                    .hash(&mut wet_key);
                let key = wet_key.finish();
                // The same post-smoothing as the finished stroke, so small writing does not change on lift-off.
                let meshes = if self.smoothing > 0 {
                    self.wet_mesh.get_smoothed_stroke(
                        key,
                        l,
                        pen,
                        color,
                        width,
                        zoom,
                        to_screen,
                        self.smoothing,
                    )
                } else {
                    self.wet_mesh
                        .get_stroke(key, l, pen, color, width, zoom, to_screen)
                };
                if let Some((tail, prefix)) = meshes.split_last() {
                    if let Some(image) =
                        self.wet_layer
                            .update(painter.ctx(), painter.clip_rect(), key, prefix)
                    {
                        shapes.push(image);
                    } else {
                        shapes.extend(prefix.iter().cloned().map(Shape::Mesh));
                    }
                    shapes.push(Shape::Mesh(tail.clone()));
                }
                if !tail.is_empty() {
                    // Same width as the last real point, otherwise the stroke width jumps at the tip.
                    let pressure = l.last().map_or(0.5, |p| *p as f32);
                    let hw = (self.width() as f32 * ink::width_factor(pen, pressure) * zoom / 2.)
                        .max(0.35);
                    let prediction = ink::tail_mesh(
                        tail,
                        hw,
                        ink::color(self.color() as i32 as i64, self.pen_name()),
                    );
                    #[cfg(any(windows, target_os = "linux"))]
                    if let Err(prediction) = crate::native_wet::offer_prediction(prediction) {
                        shapes.push(Shape::mesh(prediction));
                    }
                    #[cfg(not(any(windows, target_os = "linux")))]
                    shapes.push(Shape::mesh(prediction));
                }
            }
        }
        if let Some(draft) = &self.shape_draft {
            if let Some(mut element) = draft.element(String::new()) {
                self.apply_pen_dash(&mut element);
                self.apply_shape_look(&mut element, draft.seed);
                shapes.push(render::element(
                    &element,
                    zoom,
                    &to_screen,
                    painter,
                    &self.textures,
                ));
            }
            // Straight line in the diagram (bug list 2026-11-12): also show the angle to the x axis, mathematically
            // counterclockwise. Only while dragging, only over a diagram; no work otherwise.
            if draft.choice.is_line() && self.diagram_at(draft.start.0, draft.start.1).is_some() {
                let (a, b) = match draft.snapped {
                    Some(c) => ((c[0], c[1]), (c[2], c[3])),
                    None => (draft.start, draft.end),
                };
                Self::paint_angle_badge(painter, th, &to_screen, a, b, zoom);
            }
            self.paint_snap_hint(painter, &to_screen);
        }
    }

    /// Snap point (ring) and guide lines (dashed) of snapping, only while something is snapped.
    pub(super) fn paint_snap_hint(
        &self,
        painter: &egui::Painter,
        to_screen: &impl Fn(f32, f32) -> Pos2,
    ) {
        self.paint_pins(painter, to_screen);
        let Some(hint) = self.snap_hint else { return };
        let color = Color32::from_rgb(255, 64, 129);
        let clip = painter.clip_rect();
        if let Some(x) = hint.guide_x {
            let sx = to_screen(x as f32, 0.0).x;
            let line = [Pos2::new(sx, clip.top()), Pos2::new(sx, clip.bottom())];
            painter.extend(Shape::dashed_line(&line, Stroke::new(1.0, color), 5.0, 4.0));
        }
        if let Some(y) = hint.guide_y {
            let sy = to_screen(0.0, y as f32).y;
            let line = [Pos2::new(clip.left(), sy), Pos2::new(clip.right(), sy)];
            painter.extend(Shape::dashed_line(&line, Stroke::new(1.0, color), 5.0, 4.0));
        }
        if let Some((x, y)) = hint.point {
            let at = to_screen(x as f32, y as f32);
            painter.circle_stroke(at, 7.0, Stroke::new(2.0, color));
            painter.circle_filled(at, 2.0, color);
        }
    }

    /// Connection points while moving or drawing lines: the targets, and those of the moved components.
    fn paint_pins(&self, painter: &egui::Painter, to_screen: &impl Fn(f32, f32) -> Pos2) {
        let Some(scene) = self.move_scene.as_ref().or(self.shape_scene.as_ref()) else {
            return;
        };
        let color = Color32::from_rgb(255, 64, 129);
        let clip = painter.clip_rect().expand(8.0);
        let delta = self.selection_drag_delta().unwrap_or_default();
        let moved = scene
            .moving_pins()
            .map(|(x, y)| (x as f32 + delta.x, y as f32 + delta.y));
        for (x, y) in scene
            .pin_targets()
            .map(|(x, y)| (x as f32, y as f32))
            .chain(moved)
        {
            let at = to_screen(x, y);
            if clip.contains(at) {
                painter.circle_stroke(at, 3.5, Stroke::new(1.5, color));
            }
        }
    }

    /// Angle of a straight line to the x axis as a label at the end (mathematical, counterclockwise), e.g. "37,5°".
    fn paint_angle_badge(
        painter: &egui::Painter,
        th: &Theme,
        to_screen: &impl Fn(f32, f32) -> Pos2,
        a: (f64, f64),
        b: (f64, f64),
        zoom: f32,
    ) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if dx.hypot(dy) * zoom as f64 <= 12.0 {
            return;
        }
        let mut deg = (-dy).atan2(dx).to_degrees();
        if deg.abs() < 0.05 {
            deg = 0.0;
        }
        Self::paint_degree_badge(painter, th, to_screen(b.0 as f32, b.1 as f32), deg);
    }

    fn paint_degree_badge(painter: &egui::Painter, th: &Theme, end: Pos2, degrees: f64) {
        let label = kritzel_core::locale::decimal(&kritzel_core::angle_shape::label_text(degrees));
        let at = end + vec2(12.0, -16.0);
        let galley = painter.layout_no_wrap(label, font(11.0, W::Medium), th.muted);
        let rect = Rect::from_min_size(at, galley.size()).expand2(vec2(5.0, 2.0));
        painter.rect_filled(rect, 5.0, th.surface);
        painter.rect_stroke(
            rect,
            5.0,
            Stroke::new(1.0, th.line2),
            egui::StrokeKind::Inside,
        );
        painter.galley(at, galley, th.muted);
    }

    fn paint_held_angle(
        painter: &egui::Painter,
        to_screen: &impl Fn(f32, f32) -> Pos2,
        angle: kritzel_core::angle_shape::Angle,
        shape: &kritzel_core::model::Shape,
        zoom: f32,
    ) {
        use kritzel_core::angle_shape::{self, Mark};
        let zoom = f64::from(zoom);
        let radius = angle.compact_mark_radius().min(26.0 / zoom);
        let color = ink::color(shape.c, &shape.pen).gamma_multiply(0.72);
        for path in angle.mark_paths(Mark::Auto, radius, Some(6.0 / zoom)) {
            painter.add(Shape::line(
                path.iter()
                    .map(|[x, y]| to_screen(*x as f32, *y as f32))
                    .collect(),
                Stroke::new(1.25, color),
            ));
        }
        let label = kritzel_core::locale::decimal(&angle_shape::label_text(angle.degrees()));
        let galley = painter.layout_no_wrap(label, font(11.0, W::Medium), color);
        let half = galley.size() / 2.0;
        let [x, y] = angle
            .label_center_at_radius([f64::from(half.x) / zoom, f64::from(half.y) / zoom], radius);
        painter.galley(to_screen(x as f32, y as f32) - half, galley, color);
    }

    /// Predicted piece ahead of the real tip (screen point, opacity), with the number of points.
    /// Also sets the display `prediction_ms`/`prediction_context`/`prediction_tip`.
    fn prediction_tail(
        &mut self,
        view: View,
    ) -> Option<([(Pos2, f32); ink::TAIL_POINTS + 1], usize)> {
        self.prediction_ms = 0.;
        self.prediction_context = "none";
        self.prediction_tip = pos2(f32::NAN, f32::NAN);
        let l = self.live.as_ref()?;
        let (Some(pr), Some(last), true) = (&self.predictor, l.rchunks(3).next(), self.predict_ok)
        else {
            return None;
        };
        let h = predict_ahead_ms();
        if h <= 0.0 || last.len() != 3 {
            return None;
        }
        // The system draws the tip itself. A second one would get in its way.
        #[cfg(windows)]
        if crate::ink_trail::active() {
            return None;
        }
        let age = self
            .predict_received
            .map(|t| t.elapsed().as_secs_f64() * 1000.)
            .unwrap_or(f64::INFINITY);
        #[cfg(not(target_arch = "wasm32"))]
        let latency = crate::native_latency::photon_in_ms(0.5);
        #[cfg(target_arch = "wasm32")]
        let latency = 26_f64;
        self.prediction_context = match pr.motion_context().kind {
            kritzel_core::predict::MotionKind::Writing => "writing",
            kritzel_core::predict::MotionKind::Straight => "line",
            kritzel_core::predict::MotionKind::Wave => "wave",
            kritzel_core::predict::MotionKind::Drawing => "drawing",
        };
        let raw = self.predict_origin.unwrap_or((last[0], last[1]));
        let start = view.to_screen(raw.0 as f32, raw.1 as f32);
        let (points, count, lead) =
            ink::fill_tail(&pr.trajectory(), age, latency.min(h), start, |(dx, dy)| {
                Some(view.to_screen((raw.0 + dx) as f32, (raw.1 + dy) as f32))
            })?;
        self.prediction_ms = lead;
        let tip = points[count - 1].0;
        if tip.distance(start) <= 0.5 {
            return None;
        }
        self.prediction_tip = tip;
        // The smoothed last stroke point may differ from the raw point: it stays the start.
        let mut tail = [(start, ink::TAIL_ALPHA.0); ink::TAIL_POINTS + 1];
        tail[0] = (
            view.to_screen(last[0] as f32, last[1] as f32),
            ink::TAIL_ALPHA.0,
        );
        tail[1..=count].copy_from_slice(&points[..count]);
        Some((tail, count + 1))
    }

    /// Lasso outline, selection frame and selection bar (sets `sel_bar` for the next frame's input).
    pub(super) fn paint_selection(
        &mut self,
        painter: &egui::Painter,
        th: &Theme,
        rect: Rect,
        view: View,
    ) {
        if let Some(poly) = &self.lasso {
            let pts: Vec<Pos2> = poly
                .as_chunks::<2>()
                .0
                .iter()
                .map(|q| view.to_screen(q[0] as f32, q[1] as f32))
                .collect();
            painter.extend(Shape::dashed_line(&pts, Stroke::new(1.5, th.acc), 6.0, 4.0));
        }
        self.sel_bar = None;
        if self.shape_touch.is_some() || self.selection_drag_delta().is_some() {
            self.paint_snap_hint(painter, &|x, y| view.to_screen(x, y));
        }
        let preview = self.shape_touch.as_ref().map(|touch| &touch.preview);
        let image_preview = self.image_touch.as_ref().map(|touch| &touch.preview);
        let bounds = if let Some(preview) = preview {
            kritzel_core::selection::bounds(&Element::Shape(preview.clone()))
        } else if let Some(image) = image_preview {
            kritzel_core::selection::bounds(&Element::Image(image.clone()))
        } else {
            self.sel_bounds()
        };
        let Some(b) = bounds else { return };
        let transform = self.selection_preview();
        let drag = transform.map(|tf| vec2(tf.dx as f32, tf.dy as f32));
        let r = Rect::from_min_max(
            view.to_screen(b.l as f32, b.t as f32),
            view.to_screen(b.r as f32, b.b as f32),
        )
        .expand(6.0);
        // The frame follows the preview, also rotated and scaled; a single image has it along its edges.
        let frame: Vec<Pos2> = match image_preview.or_else(|| self.selected_touch_image()) {
            Some(image) if image.rotation() != 0.0 => {
                let pad = 6.0 / view.zoom.max(0.01) as f64;
                let mut outline = image.clone();
                outline.x -= pad;
                outline.y -= pad;
                outline.w += 2.0 * pad;
                outline.h += 2.0 * pad;
                let mut points: Vec<Pos2> = outline
                    .corners()
                    .into_iter()
                    .map(|(x, y)| view.to_screen(x as f32, y as f32))
                    .collect();
                points.push(points[0]);
                points
            }
            _ => vec![
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ],
        };
        let c: Vec<Pos2> = frame
            .into_iter()
            .map(|p| match transform {
                Some(tf) => {
                    let (x, y) = view.to_page(p);
                    let (x, y) = tf.point(x as f64, y as f64);
                    view.to_screen(x as f32, y as f32)
                }
                None => p,
            })
            .collect();
        // A curve of a coordinate system glows itself; a frame around it would only cross the numbers of the axes.
        let curve = transform.is_none()
            && (self.selected_touch_shape())
                .is_some_and(|s| kritzel_core::signal::Signal::of(s).is_some());
        // A filled area shows its own outline; it has no frame to pull at.
        let area = (self.selected_touch_shape())
            .filter(|s| transform.is_none() && s.extra.contains_key("area"));
        if let Some(area) = area {
            let mut outline: Vec<Pos2> = (area.p.as_chunks::<2>().0.iter())
                .map(|p| view.to_screen(p[0] as f32, p[1] as f32))
                .collect();
            outline.extend(outline.first().copied());
            painter.line(outline, Stroke::new(2.0, th.acc.gamma_multiply(0.75)));
        } else if !curve {
            painter.extend(Shape::dashed_line(&c, Stroke::new(1.5, th.acc), 6.0, 4.0));
        }
        let turned = transform.is_some_and(|tf| tf.reshapes());
        if let Some(shape) = preview
            .or_else(|| self.selected_touch_shape())
            .filter(|_| !turned)
        {
            for grip in kritzel_core::object_touch::shape_grips(shape) {
                let center = view.to_screen(grip.point[0] as f32, grip.point[1] as f32)
                    + drag.unwrap_or_default() * view.zoom;
                let tip = match grip.role() {
                    kritzel_core::object_touch::GripRole::Head { tip } => Some(
                        view.to_screen(tip[0] as f32, tip[1] as f32)
                            + drag.unwrap_or_default() * view.zoom,
                    ),
                    _ => None,
                };
                paint_grip(painter, th, center, grip.role(), tip);
            }
        }
        // Image: the same handles as for shapes, on the (rotated) image.
        if let Some(image) = image_preview.or_else(|| self.selected_touch_image())
            && !turned
        {
            for grip in kritzel_core::object_touch::image_grips(image) {
                let center = view.to_screen(grip.point[0] as f32, grip.point[1] as f32)
                    + drag.unwrap_or_default() * view.zoom;
                paint_grip(
                    painter,
                    th,
                    center,
                    kritzel_core::object_touch::GripRole::Frame,
                    None,
                );
            }
        }
        if transform.is_some()
            || preview.is_some()
            || image_preview.is_some()
            || self.object_context.is_some()
        {
            return;
        }
        // Clear of the chart a curve or area belongs to, and of the formulas beside it.
        let chart = self.chart_around_selection(view);
        let r = chart.map_or(r, |c| r.union(c));
        let r = self.legend_frame().map_or(r, |f| {
            Rect::from_x_y_ranges(r.x_range(), r.union(f).y_range())
        });
        // Above the rotation handle, not on it. The size comes from the last frame (`selection_bar_ui` measures it).
        let size = self.sel_bar_size;
        let above = r.top()
            - size.y
            - 10.0
            - if let Some((_, y)) = self.rot_handle() {
                let handle = view.to_screen(0.0, y as f32).y;
                (r.top() - handle + 8.0).max(34.0)
            } else if self.part_buttons().is_some() {
                34.0
            } else if chart.is_some() || self.selected_coordinate_system().is_some() {
                // Room for the move handle on the frame's corner.
                14.0
            } else {
                0.0
            };
        let below = r.bottom() + 16.0;
        // Not under the tool row or the side panels that float over the page.
        let rect = self.free_canvas(rect, size);
        let top = if above >= rect.top() + 8.0 {
            above
        } else if below + size.y <= rect.bottom() - 8.0 {
            below
        } else {
            rect.top() + 8.0
        };
        let (left, top) = if self.selection_bar_top {
            // Like Android: always at the top center of the canvas.
            (
                (rect.center().x - size.x / 2.0).max(rect.left()),
                rect.top() + 10.0 + self.diagram_bar_offset(),
            )
        } else {
            (
                r.left()
                    .clamp(rect.left(), (rect.right() - size.x).max(rect.left())),
                top,
            )
        };
        // Beside the formulas rather than on them where it is too low to stand above.
        let left = (self.legend_frame())
            .map(|f| f.expand(14.0))
            .filter(|f| Rect::from_min_size(pos2(left, top), size).intersects(*f))
            .map(|f| f.left() - size.x)
            .filter(|beside| *beside >= rect.left())
            .unwrap_or(left);
        // It is drawn afterwards in `selection_bar_ui` (core `selection_bar` determines the buttons).
        self.sel_bar = self.bar_beside_legend(Rect::from_min_size(pos2(left, top), size));
    }

    /// The part of the canvas that no floating panel covers, as far as a bar of this size still fits in.
    fn free_canvas(&self, canvas: Rect, size: Vec2) -> Rect {
        let mut free = canvas;
        for r in self.float_rects.iter().filter(|r| r.intersects(canvas)) {
            if r.width() > r.height() {
                if r.bottom() < canvas.top() + canvas.height() * 0.25 {
                    free.min.y = free.min.y.max(r.bottom());
                }
            } else if r.height() > canvas.height() * 0.4 {
                if r.center().x < canvas.center().x {
                    free.min.x = free.min.x.max(r.right() + 6.0);
                } else {
                    free.max.x = free.max.x.min(r.left() - 6.0);
                }
            }
        }
        if free.width() < size.x {
            free.min.x = canvas.min.x;
            free.max.x = canvas.max.x;
        }
        free
    }

    /// Eraser circle at the pointer with the effective radius.
    pub(super) fn paint_eraser_cursor(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        th: &Theme,
        cx: &CanvasFrame,
    ) {
        if !((self.tool == Tool::Eraser || cx.pen_eraser) && cx.allow_start) {
            return;
        }
        let zoom = cx.view.zoom;
        // On the tablet the hovering pen does not arrive as a pointer but via `pen_hover`.
        if let Some(pos) = ui
            .input(|i| i.pointer.hover_pos())
            .or(self.pen_hover)
            .filter(|pos| cx.rect.contains(*pos))
        {
            let radius = self.eraser_dynamics.radius(
                self.eraser_radius,
                self.page_scale(),
                zoom as f64,
                self.fit_zoom as f64,
            ) as f32
                * zoom;
            painter.circle_stroke(pos, radius, Stroke::new(1.5, th.acc));
        }
    }
}

impl Editor {
    /// Paper as shown: in the dark reading view with turned-over lightness.
    pub(super) fn paper_shown(&self, fill: Color32) -> Color32 {
        if self.night {
            let [r, g, b] = kritzel_core::paper::night([fill.r(), fill.g(), fill.b()]);
            Color32::from_rgb(r, g, b)
        } else {
            fill
        }
    }
}

/// Fill color of the paper; white if not set.
pub(super) fn paper_fill(color: Option<u32>) -> Color32 {
    color.map_or(Color32::WHITE, |c| {
        Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
    })
}

/// A handle of the selected shape, drawn by what it does so they cannot be mixed up:
/// a filled disc moves the start or the end of a line or arrow (the end has a ring around it),
/// an orange diamond with a thin line to the arrow's point sets the head size,
/// a small hollow square on the frame scales the whole shape.
fn paint_grip(
    painter: &egui::Painter,
    th: &Theme,
    center: Pos2,
    role: kritzel_core::object_touch::GripRole,
    tip: Option<Pos2>,
) {
    use kritzel_core::object_touch::GripRole;
    let head = Color32::from_rgb(255, 143, 0);
    match role {
        GripRole::Start => {
            painter.circle_filled(center, 6.0, th.acc);
            painter.circle_stroke(center, 6.0, Stroke::new(1.5, th.surface));
        }
        GripRole::End => {
            painter.circle_filled(center, 6.0, th.acc);
            painter.circle_stroke(center, 8.5, Stroke::new(1.5, th.acc));
        }
        GripRole::Head { .. } => {
            if let Some(tip) = tip {
                painter.line_segment([tip, center], Stroke::new(1.0, head));
            }
            let r = 6.0;
            let diamond = vec![
                center + vec2(0.0, -r),
                center + vec2(r, 0.0),
                center + vec2(0.0, r),
                center + vec2(-r, 0.0),
            ];
            painter.add(Shape::convex_polygon(
                diamond,
                head,
                Stroke::new(1.5, th.surface),
            ));
        }
        GripRole::Frame => {
            let square = Rect::from_center_size(center, vec2(8.0, 8.0));
            painter.rect_filled(square, 1.5, th.surface);
            painter.rect_stroke(
                square,
                1.5,
                Stroke::new(1.5, th.acc),
                egui::StrokeKind::Middle,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Fensterloser GPU-Test mit Messung des Seitencaches"]
    fn unchanged_page_texture_skips_element_scan_and_append_invalidates_it() {
        let config = eframe::egui_wgpu::WgpuConfiguration::default();
        render::GPU.get_or_init(|| {
            pollster::block_on(async {
                let instance = config.wgpu_setup.new_instance().await;
                eframe::egui_wgpu::RenderState::create(&config, &instance, None, Default::default())
                    .await
                    .unwrap()
            })
        });
        let mut editor = super::super::test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        let element = |i: usize| {
            Element::Stroke(kritzel_core::model::Stroke {
                id: format!("s{i}"),
                pen: "BALLPOINT".into(),
                c: -16777216,
                w: 2.0,
                p: vec![30., (i % 128) as f64, 0.5, 100., (i % 128) as f64 + 4., 0.7],
                d: None,
                extra: Default::default(),
            })
        };
        editor.elements_mut().extend((0..2400).map(element));
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(256., 256.));
        let view = View {
            origin: Pos2::ZERO,
            zoom: 1.0,
        };
        let frame = |editor: &mut Editor| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    let painter = ui.painter().clone();
                    assert!(
                        editor
                            .paint_finished(ui, &painter, rect, view, Theme::LIGHT.bg)
                            .is_empty()
                    );
                },
            );
            let gpu = render::GPU.get().unwrap();
            for (id, changes) in output.textures_delta.set.drain() {
                for change in changes {
                    gpu.renderer
                        .write()
                        .update_texture(&gpu.device, &gpu.queue, id, &change);
                }
            }
            output.textures_delta.clear();
            std::hint::black_box(output);
        };
        frame(&mut editor);
        frame(&mut editor);
        assert_eq!(editor.page_layer_count, 2400);
        assert!(!editor.page_layer.redraw_pending());
        let texture = editor.page_layer.texture();
        let mut timings = [0.; 2];
        for (i, time) in timings.iter_mut().enumerate() {
            let start = std::time::Instant::now();
            for _ in 0..400 {
                if i == 1 {
                    editor.finished_page = None;
                }
                frame(&mut editor);
            }
            *time = start.elapsed().as_secs_f64() * 1e6 / 400.;
        }
        eprintln!(
            "dry page 2400 strokes: cache {:.2} us/frame; scan {:.2} us/frame",
            timings[0], timings[1]
        );
        assert_eq!(editor.page_layer.texture(), texture);
        let before = render::wet_gpu_tests::read_pixels(&editor.page_layer);
        let mut added = element(2400);
        if let Element::Stroke(stroke) = &mut added {
            stroke.p = vec![170., 200., 0.5, 220., 208., 0.6];
        }
        editor.append_element(added);
        assert_eq!(
            editor.finished_page.as_ref().unwrap().append_from,
            Some(2400)
        );
        frame(&mut editor);
        assert_eq!(editor.page_layer_count, 2401);
        let after = render::wet_gpu_tests::read_pixels(&editor.page_layer);
        assert_ne!(before, after);
        editor.do_undo();
        frame(&mut editor);
        assert_eq!(editor.page_layer_count, 2400);
        assert_eq!(
            render::wet_gpu_tests::read_pixels(&editor.page_layer),
            before
        );
        editor.do_redo();
        frame(&mut editor);
        assert_eq!(editor.page_layer_count, 2401);
        assert_eq!(
            render::wet_gpu_tests::read_pixels(&editor.page_layer),
            after
        );

        frame(&mut editor);
        let mut elapsed = [std::time::Duration::ZERO; 2];
        for i in 0..100 {
            for path in [i % 2, 1 - i % 2] {
                let start = std::time::Instant::now();
                editor.append_element(element(2401 + i * 2 + path));
                if path == 1 {
                    editor.finished_page = None;
                }
                frame(&mut editor);
                elapsed[path] += start.elapsed();
            }
        }
        assert_eq!(editor.page_layer_count, 2601);
        assert_eq!(editor.page_layer.texture(), texture);
        eprintln!(
            "pen up: append {:.2} us; scan and append {:.2} us",
            elapsed[0].as_secs_f64() * 1e4,
            elapsed[1].as_secs_f64() * 1e4,
        );
    }
}
