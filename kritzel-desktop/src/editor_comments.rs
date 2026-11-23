//! Comments consist of a marker and an embedded small note sheet.
use super::*;
use kritzel_core::{comments, model::Comment};

pub(super) struct CommentDraft {
    page: String,
    original: Option<Comment>,
    marker: Comment,
    text: String,
    color: Color32,
    ink: Box<Editor>,
    /// Width of the writing sheet in the last frame (refit when it changes).
    sheet_width: f32,
}

/// Dragged comment marker: tapping opens the comment, dragging moves the marker anywhere.
pub(super) struct CommentDrag {
    id: String,
    /// Offset marker − press point (page points), so that the marker does not jump under the pointer.
    offset: (f64, f64),
    start: Pos2,
    /// Position of the marker while dragging (page points).
    at: (f64, f64),
    moved: bool,
    src: Source,
}

/// Position of the characters `from..to` in an egui text layout (relative to it), one rectangle per line.
pub(super) fn galley_range_rects(galley: &egui::Galley, from: usize, to: usize) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut start = 0;
    for row in &galley.rows {
        let count = row.char_count_including_newline().0;
        let visible = row.row.char_count_excluding_newline().0;
        let (a, b) = (from.max(start), to.min(start + visible));
        if a < b {
            let left = row.pos.x + row.row.x_offset(egui::text::CharIndex(a - start));
            let right = row.pos.x + row.row.x_offset(egui::text::CharIndex(b - start));
            if right > left {
                out.push(Rect::from_min_max(
                    pos2(left, row.pos.y),
                    pos2(right, row.pos.y + row.row.height()),
                ));
            }
        }
        start += count;
        if start >= to {
            break;
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Finish {
    Save,
    Cancel,
    Delete,
    Move,
}

impl Editor {
    pub fn comment_preferences(&mut self, visible: bool, color: i32) {
        if visible != self.show_comments {
            self.show_comments = visible;
            self.sel.clear();
            self.invalidate_shapes();
            self.strip_cache.clear();
            self.strip_repaint = true;
        }
        self.comment_color = color;
    }

    pub(super) fn add_comment_at_center(&mut self) {
        let page = self.page_ref();
        let position = self
            .canvas_rect
            .map_or([page.w / 2.0, page.h / 3.0], |rect| {
                let (x, y) = self.view(rect).to_page(rect.center());
                [x as f64, y as f64]
            });
        self.add_comment_at(position);
    }

    /// Typed text of the open comment (e.g. the address of a link, `editor_links`).
    pub(super) fn set_open_comment_text(&mut self, text: &str) {
        if let Some(draft) = &mut self.comment {
            draft.text = text.to_owned();
        }
    }

    /// Android `addCommentAt`: comment at this position (page points), e.g. from the menu on the page.
    pub(super) fn add_comment_at(&mut self, position: [f64; 2]) {
        if self.comment.is_some() {
            return;
        }
        let page = self.page_ref();
        let size = (page.endless != Some(true)).then_some([page.w, page.h]);
        self.next_id += 1;
        let id = format!("comment{}-{}", now_ms(), self.next_id);
        match comments::new_comment(
            self.elements(),
            id,
            position,
            size,
            self.comment_color as i64,
        ) {
            Ok(marker) => self.open_comment(marker, false),
            Err(error) => self.pending_toast = Some(error),
        }
    }

    /// Create an anchored comment (selection, selected text, PDF text) and open it.
    fn add_anchored_comment(&mut self, anchor: comments::Anchor) {
        if self.comment.is_some() {
            return;
        }
        let page = self.page_ref();
        let size = (page.endless != Some(true)).then_some([page.w, page.h]);
        self.next_id += 1;
        let id = format!("comment{}-{}", now_ms(), self.next_id);
        match comments::new_anchored(self.elements(), id, anchor, size, self.comment_color as i64) {
            Ok(marker) => self.open_comment(marker, false),
            Err(error) => self.pending_toast = Some(error),
        }
    }

    /// "Kommentieren" (comment) in the selection bar: comment on the selected elements (without comment markers).
    pub(super) fn comment_selection(&mut self) {
        let ids: Vec<String> = self
            .elements()
            .iter()
            .filter(|e| !matches!(e, Element::Comment(_)))
            .filter_map(|e| e.id())
            .filter(|id| self.sel.iter().any(|s| s == id))
            .map(str::to_owned)
            .collect();
        if ids.is_empty() {
            self.pending_toast = Some("Zuerst etwas auswählen, das kein Kommentar ist.".into());
            return;
        }
        self.add_anchored_comment(comments::Anchor::Elements { ids });
    }

    /// "Kommentieren" (comment) in the text bar: selected characters (like Word), without a selection the whole box.
    /// The box is committed for this; the areas are relative to the box and move with it.
    pub(super) fn comment_text_marking(&mut self) {
        let Some(draft) = &self.text_edit else {
            return;
        };
        let marking = draft.marking.filter(|(a, b)| a != b);
        let rects = draft.marking_rects.clone();
        let existing = draft.existing.as_ref().map(|t| t.id.clone());
        let view = self.canvas_rect.map(|rect| self.view(rect));
        let before = self.elements().len();
        self.finish_text();
        // A new box only gets its identifier when committed; an empty one is dropped.
        let id = existing.or_else(|| {
            (self.elements().len() > before)
                .then(|| {
                    self.elements()
                        .last()
                        .and_then(|e| e.id())
                        .map(str::to_owned)
                })
                .flatten()
        });
        let Some(id) = id else {
            return;
        };
        let origin = self.elements().iter().find_map(|e| match e {
            Element::Text(t) if t.id == id => Some((t.x, t.y)),
            _ => None,
        });
        let anchor = match (marking, view, origin) {
            (Some((a, b)), Some(view), Some((x, y))) if !rects.is_empty() => {
                let r = rects
                    .iter()
                    .map(|r| {
                        let (l, t) = view.to_page(r.min);
                        let (rr, bb) = view.to_page(r.max);
                        [l as f64 - x, t as f64 - y, rr as f64 - x, bb as f64 - y]
                    })
                    .collect();
                comments::Anchor::Text {
                    id,
                    from: a.min(b),
                    to: a.max(b),
                    r,
                }
            }
            _ => comments::Anchor::Elements { ids: vec![id] },
        };
        self.add_anchored_comment(anchor);
    }

    /// "Kommentieren" (comment) on selected PDF text: the areas of the selection, fixed on the page.
    pub(super) fn comment_pdf_text(&mut self, rects: Vec<kritzel_core::geom::Bounds>) {
        if rects.is_empty() {
            return;
        }
        self.pdf_text = None;
        let r = rects.iter().map(|b| [b.l, b.t, b.r, b.b]).collect();
        self.add_anchored_comment(comments::Anchor::Area { r });
    }

    /// Press on a comment marker: dragging moves it, tapping opens the comment. `true` if the marker
    /// takes the press. The pen only hits the drawn marker, finger and mouse get a bit more margin.
    pub(super) fn begin_comment_drag(&mut self, s: &crate::pen::Sample, x: f32, y: f32) -> bool {
        if !self.show_comments || self.comment.is_some() || self.read_only {
            return false;
        }
        let zoom = self.zoom.max(0.01) as f64;
        let drawn = comments::MARKER_RADIUS * render::comment_marker_scale(self.zoom) as f64 / zoom;
        let slop = if s.src == Source::Stift {
            drawn - comments::MARKER_RADIUS
        } else {
            self.comment_hit_slop()
        };
        let Some(marker) = comments::hit(self.elements(), x as f64, y as f64, slop) else {
            return false;
        };
        self.comment_drag = Some(CommentDrag {
            id: marker.id.clone(),
            offset: (marker.x - x as f64, marker.y - y as f64),
            start: s.pos,
            at: (marker.x, marker.y),
            moved: false,
            src: s.src,
        });
        true
    }

    /// Dragging the marker; `true` while a marker is being dragged.
    pub(super) fn move_comment_drag(&mut self, s: &crate::pen::Sample, x: f32, y: f32) -> bool {
        let Some(drag) = &mut self.comment_drag else {
            return false;
        };
        if s.src != drag.src {
            return true;
        }
        if (s.pos - drag.start).length() > 6.0 {
            drag.moved = true;
        }
        if drag.moved {
            drag.at = (x as f64 + drag.offset.0, y as f64 + drag.offset.1);
        }
        true
    }

    /// Release: drop a moved marker (one undo step), otherwise open the comment.
    pub(super) fn finish_comment_drag(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.comment_drag.take() else {
            return false;
        };
        let marker = self.elements().iter().find_map(|e| match e {
            Element::Comment(c) if c.id == drag.id => Some(c.clone()),
            _ => None,
        });
        let Some(marker) = marker else {
            return true;
        };
        if !drag.moved {
            self.open_comment(marker, true);
            return true;
        }
        let page = self.page_ref();
        let size = (page.endless != Some(true)).then_some([page.w, page.h]);
        let to = [x as f64 + drag.offset.0, y as f64 + drag.offset.1];
        match comments::move_marker(self.elements(), &drag.id, to, size) {
            Ok(next) => {
                self.snapshot();
                *self.elements_mut() = next;
                self.selection_scene = None;
                self.invalidate_shapes();
            }
            Err(error) => self.pending_toast = Some(error),
        }
        true
    }

    /// Draw the dragged marker at the pointer (the finished page stays unchanged until release).
    pub(super) fn paint_comment_drag(&self, painter: &egui::Painter, view: View) {
        let Some(drag) = self.comment_drag.as_ref().filter(|d| d.moved) else {
            return;
        };
        let Some(mut marker) = self.elements().iter().find_map(|e| match e {
            Element::Comment(c) if c.id == drag.id => Some(c.clone()),
            _ => None,
        }) else {
            return;
        };
        let from = view.to_screen(marker.x as f32, marker.y as f32);
        (marker.x, marker.y) = drag.at;
        let to = view.to_screen(marker.x as f32, marker.y as f32);
        let color = crate::ink::color(marker.col.unwrap_or(comments::DEFAULT_COLOR), "");
        painter.line_segment([from, to], Stroke::new(1.5, color.gamma_multiply(0.6)));
        let to_screen = move |x: f32, y: f32| view.to_screen(x, y);
        painter.add(render::element(
            &Element::Comment(marker),
            view.zoom,
            &to_screen,
            painter,
            &self.textures,
        ));
    }

    /// Highlight of the commented places (selected text, PDF text, selection) in the comment's color, below
    /// the ink. The areas are recomputed only when the page changes, not every frame.
    pub(super) fn paint_comment_anchors(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
    ) {
        if !self.show_comments {
            return;
        }
        for (index, page_view) in self.drawn_pages(rect, view, 0.0) {
            let Some(page) = self.file.meta.pages.get(index) else {
                continue;
            };
            let id = page.id.clone();
            let current = index == self.page;
            let elements: &[Element] = if current {
                self.elements()
            } else {
                self.file.pages.get(&id).map_or(&[], |p| &p.elements)
            };
            let mut key = DefaultHasher::new();
            (
                elements.len(),
                current.then_some((self.undo.len(), self.redo.len())),
            )
                .hash(&mut key);
            let key = key.finish();
            let fresh = self
                .comment_anchor_cache
                .get(&id)
                .is_none_or(|(k, _)| *k != key);
            if fresh {
                let marks: Vec<(kritzel_core::geom::Bounds, Color32)> = elements
                    .iter()
                    .filter_map(|e| match e {
                        Element::Comment(c) => Some(c),
                        _ => None,
                    })
                    .flat_map(|c| {
                        let color = crate::ink::color(c.col.unwrap_or(comments::DEFAULT_COLOR), "");
                        comments::anchor_rects(c, elements)
                            .into_iter()
                            .map(move |b| (b, color))
                    })
                    .collect();
                self.comment_anchor_cache.insert(id.clone(), (key, marks));
            }
            let Some((_, marks)) = self.comment_anchor_cache.get(&id) else {
                continue;
            };
            for (b, color) in marks {
                let r = Rect::from_two_pos(
                    page_view.to_screen(b.l as f32, b.t as f32),
                    page_view.to_screen(b.r as f32, b.b as f32),
                );
                painter.rect_filled(r, CornerRadius::same(3), color.gamma_multiply(0.28));
                painter.line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1.5, color.gamma_multiply(0.85)),
                );
            }
        }
    }

    /// Extra hit radius for the marker (page points): it is drawn smaller than `MARKER_RADIUS`,
    /// plus 6 screen points of slack for the finger.
    fn comment_hit_slop(&self) -> f64 {
        let zoom = self.zoom.max(0.01) as f64;
        let drawn = comments::MARKER_RADIUS * render::comment_marker_scale(self.zoom) as f64 / zoom;
        drawn + 6.0 / zoom - comments::MARKER_RADIUS
    }

    /// Writing sheet in the comment: zoom and position stay as after fitting (the legacy Android app has no zooming
    /// here).
    pub(super) fn enforce_locked_view(&mut self, just_fitted: bool) {
        if !self.view_locked {
            return;
        }
        if just_fitted || self.locked_view.is_none() {
            if !self.fit_pending {
                self.locked_view = Some((self.zoom, self.offset));
            }
        } else if let Some((zoom, offset)) = self.locked_view {
            self.zoom = zoom;
            self.offset = offset;
        }
    }

    pub(super) fn open_comment_at(&mut self, x: f64, y: f64) -> bool {
        if !self.show_comments || self.comment.is_some() {
            return false;
        }
        let Some(marker) = comments::hit(self.elements(), x, y, self.comment_hit_slop()).cloned()
        else {
            return false;
        };
        self.open_comment(marker, true);
        true
    }

    pub(super) fn open_comment(&mut self, marker: Comment, existing: bool) {
        self.finish_text();
        self.cancel_canvas_input();
        self.sel.clear();
        self.sel_bar = None;
        let page = "comment";
        let meta = kritzel_core::DocMeta {
            id: format!("{}-{}", self.file.meta.id, marker.id),
            title: "Kommentar".into(),
            folder: String::new(),
            created: 0,
            modified: 0,
            sources: Vec::new(),
            pages: vec![PageRef {
                id: page.into(),
                w: comments::WIDTH,
                h: comments::HEIGHT,
                tpl: "LINED".into(),
                endless: None,
                extra: Default::default(),
            }],
            extra: Default::default(),
        };
        let mut file = KritzelFile::new(meta);
        if let Some(page) = file.pages.get_mut(page) {
            page.elements = marker.ink.clone().unwrap_or_default();
        }
        let mut ink = Box::new(Editor::new(file, None));
        ink.view_locked = true;
        ink.select_tool(Tool::Pen(self.pen_name()));
        ink.pen_color = self.pen_color;
        ink.pen_w = self.pen_w;
        ink.hl_color = self.hl_color;
        ink.hl_w = self.hl_w;
        ink.eraser_radius = self.eraser_radius;
        ink.eraser_pixel = self.eraser_pixel;
        ink.eraser_speed_grow = self.eraser_speed_grow;
        ink.eraser_erases_text = self.eraser_erases_text;
        ink.stylus_only = self.stylus_only;
        ink.smoothing = self.smoothing;
        ink.shape_recognition = false;
        ink.double_tip = self.double_tip;
        ink.triple_tip = self.triple_tip;
        ink.tap_action.clone_from(&self.tap_action);
        ink.presets.clone_from(&self.presets);
        self.comment = Some(CommentDraft {
            page: self.page_ref().id.clone(),
            original: existing.then(|| marker.clone()),
            text: marker.text.clone().unwrap_or_default(),
            color: argb(marker.col.unwrap_or(comments::DEFAULT_COLOR) as u32),
            marker,
            ink,
            sheet_width: 0.0,
        });
    }

    pub(super) fn finish_open_comment(&mut self) -> Result<(), String> {
        self.finish_comment(Finish::Save)
    }

    fn finish_comment(&mut self, action: Finish) -> Result<(), String> {
        let Some(mut draft) = self.comment.take() else {
            return Ok(());
        };
        if action == Finish::Cancel {
            return Ok(());
        }
        if self.page_ref().id != draft.page {
            return Err("Die Kommentarseite hat sich geändert.".into());
        }
        draft.ink.finish_pending_dot();
        draft.ink.finish_erase();
        let ink = draft.ink.elements();
        if draft.marker.ink.as_deref().unwrap_or_default() != ink {
            draft.marker.ink = (!ink.is_empty()).then(|| ink.to_vec());
        }
        if draft.marker.text.as_deref().unwrap_or_default() != draft.text {
            draft.marker.text = (!draft.text.is_empty()).then_some(draft.text);
        }
        let [r, g, b, a] = draft.color.to_srgba_unmultiplied();
        let color = i32::from_be_bytes([a, r, g, b]);
        if draft.marker.col.unwrap_or(comments::DEFAULT_COLOR) as i32 != color {
            draft.marker.col = Some(color as i64);
        }
        let id = draft.marker.id.clone();
        let next = comments::finish(
            self.elements(),
            draft.original.as_ref(),
            draft.marker,
            action == Finish::Delete,
        )?;
        if let Some(next) = next {
            self.snapshot();
            *self.elements_mut() = next;
            self.invalidate_shapes();
            self.comment_color = color;
            if draft.original.is_none() {
                self.comment_preferences(true, color);
            }
        }
        if action == Finish::Move && self.elements().iter().any(|e| e.id() == Some(id.as_str())) {
            self.select_tool(Tool::Lasso);
            self.sel = vec![id];
        }
        Ok(())
    }

    pub(super) fn comment_ui(&mut self, ui: &Ui, th: &Theme, pen: &PenFrame, pen_eraser: bool) {
        if self.input_blocked {
            return;
        }
        let Some(draft) = &mut self.comment else {
            return;
        };
        let id = ui.scope_id().with(("comment", &self.file.meta.id));
        let presets = self.presets.clone();
        let icons = &mut self.text_icons;
        // Like Android `CommentSheetDialog`: surface with radius 24 and 16 dp margin.
        let frame = egui::Frame::new()
            .fill(th.surface)
            .stroke(Stroke::new(1.0, th.line))
            .corner_radius(CornerRadius::same(24))
            .inner_margin(egui::Margin::same(16));
        let modal = egui::Modal::new(id).frame(frame).show(ui.ctx(), |ui| {
            let screen = ui.ctx().content_rect();
            let width = (screen.width() - 52.0).clamp(160.0, 640.0);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 10.0;
            let mut result = None;
            // Header: number circle, title, undo, trash, done
            ui.horizontal(|ui| {
                let (circle, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                ui.painter().circle_filled(circle.center(), 15.0, draft.color);
                let on_color = {
                    let l = 0.299 * draft.color.r() as f32
                        + 0.587 * draft.color.g() as f32
                        + 0.114 * draft.color.b() as f32;
                    if l > 150.0 {
                        Color32::from_rgb(0x1A, 0x1A, 0x1A)
                    } else {
                        Color32::WHITE
                    }
                };
                ui.painter().text(
                    circle.center(),
                    Align2::CENTER_CENTER,
                    draft.marker.n.to_string(),
                    font(15.0, W::Semi),
                    on_color,
                );
                ui.label(
                    egui::RichText::new(crate::i18n::trs(format!("Kommentar {}", draft.marker.n)))
                        .font(font(17.0, W::Semi))
                        .color(th.ink),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let done = ui.add(
                        egui::Button::new(
                            egui::RichText::new(crate::i18n::t("Fertig"))
                                .font(font(15.0, W::Semi))
                                .color(th.onacc),
                        )
                        .fill(th.acc)
                        .corner_radius(CornerRadius::same(20))
                        .min_size(vec2(88.0, 40.0)),
                    );
                    if done.clicked() {
                        result = Some(Finish::Save);
                    }
                    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                    icons.paint(ui.painter(), r.center(), 24.0, "mi_Delete", th.ink);
                    if resp
                        .on_hover_text(crate::i18n::t("Kommentar löschen"))
                        .clicked()
                    {
                        result = Some(if draft.original.is_some() {
                            Finish::Delete
                        } else {
                            Finish::Cancel
                        });
                    }
                    let can_undo = !draft.ink.undo.is_empty();
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(40.0, 40.0),
                        if can_undo { Sense::click() } else { Sense::hover() },
                    );
                    icons.paint(
                        ui.painter(),
                        r.center(),
                        24.0,
                        "m_undo",
                        if can_undo { th.ink } else { th.ink.gamma_multiply(0.35) },
                    );
                    if can_undo && resp.on_hover_text(crate::i18n::t("Rückgängig")).clicked() {
                        draft.ink.do_undo();
                    }
                });
            });
            // Text field with outline (Android `OutlinedTextField`)
            egui::Frame::new()
                .stroke(Stroke::new(1.0, th.line2))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.text)
                            .hint_text(crate::i18n::t("Text (optional)"))
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .frame(egui::Frame::NONE)
                            .font(font(17.0, W::Regular)),
                    );
                });
            // Color of the marker
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::t("Farbe"))
                        .font(font(15.0, W::Semi))
                        .color(th.ink),
                );
                ui.spacing_mut().item_spacing.x = 8.0;
                for rgb in [
                    0xFFB300u32, 0xFB8C00, 0xE53935, 0xEC407A, 0x8E24AA, 0x1E88E5, 0x43A047,
                    0x757575,
                ] {
                    let col = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                    let (r, resp) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
                    if draft.color == col {
                        ui.painter()
                            .circle_stroke(r.center(), 18.0, Stroke::new(2.5, th.acc));
                    }
                    ui.painter().circle_filled(r.center(), 14.5, col);
                    if resp.clicked() {
                        draft.color = col;
                    }
                }
            });
            // Pens: saved pens, plus the eraser
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let current = draft.ink.current_preset();
                for preset in &presets {
                    let kind = preset.pen().unwrap_or("BALLPOINT");
                    let active = draft.ink.tool == Tool::Pen(kind) && current.matches(preset);
                    let (r, resp) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::click());
                    let chip = Rect::from_center_size(r.center(), vec2(42.0, 42.0));
                    if active {
                        ui.painter()
                            .rect_filled(chip, CornerRadius::same(14), th.acc.gamma_multiply(0.18));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(chip, CornerRadius::same(14), th.hover());
                    }
                    let icon = match preset.kind.as_str() {
                        "BALLPOINT" => "g_BALLPOINT",
                        "PENCIL" => "g_PENCIL",
                        "HIGHLIGHTER" => "g_HIGHLIGHTER",
                        _ => "g_FOUNTAIN",
                    };
                    let shown = Self::visible_pen_color(argb(preset.color as u32), th.surface);
                    icons.paint(ui.painter(), r.center(), 26.0, icon, shown);
                    if resp.clicked() {
                        draft.ink.apply_preset(preset.clone());
                    }
                }
                let on = draft.ink.tool == Tool::Eraser;
                let (r, resp) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::click());
                let chip = Rect::from_center_size(r.center(), vec2(42.0, 42.0));
                if on {
                    ui.painter()
                        .rect_filled(chip, CornerRadius::same(14), th.acc.gamma_multiply(0.18));
                } else if resp.hovered() {
                    ui.painter().rect_filled(chip, CornerRadius::same(14), th.hover());
                }
                icons.paint(ui.painter(), r.center(), 26.0, "g_erase", if on { th.acc } else { th.ink });
                if resp.on_hover_text(crate::i18n::t("Radierer")).clicked() {
                    draft.ink.select_tool(Tool::Eraser);
                }
            });
            // Writing sheet: white, ruled with a red margin line like a school exercise book
            let height = (width * comments::HEIGHT as f32 / comments::WIDTH as f32)
                .min(screen.height() * 0.5);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let mut sheet = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("comment_sheet")
                    .max_rect(rect),
            );
            sheet.set_clip_rect(rect);
            {
                let p = sheet.painter();
                p.rect_filled(rect, CornerRadius::same(12), Color32::WHITE);
                let scale = rect.width() / comments::WIDTH as f32;
                let mut y = 56.0;
                while y < comments::HEIGHT as f32 {
                    p.line_segment(
                        [
                            pos2(rect.left(), rect.top() + y * scale),
                            pos2(rect.right(), rect.top() + y * scale),
                        ],
                        Stroke::new(1.0, Color32::from_rgb(0xC9, 0xD2, 0xE0)),
                    );
                    y += 24.0;
                }
                p.line_segment(
                    [
                        pos2(rect.left() + 63.0 * scale, rect.top()),
                        pos2(rect.left() + 63.0 * scale, rect.bottom()),
                    ],
                    Stroke::new(1.0, Color32::from_rgb(0xE8, 0xA0, 0xA8)),
                );
            }
            if (draft.sheet_width - rect.width()).abs() > 1.0 {
                draft.sheet_width = rect.width();
                draft.ink.locked_view = None;
                draft.ink.fit_pending = true;
            }
            let eraser = pen_eraser || draft.ink.shortcut_eraser;
            draft.ink.canvas(&mut sheet, th, pen, eraser, true);
            if let Some(action) = draft.ink.pending_pen_action.take() {
                let _ = draft.ink.pen_action(&action, None);
            }
            ui.label(
                egui::RichText::new(
                    crate::i18n::t("Schreibe mit dem Stift auf das Blatt. Das Symbol bleibt auf der Seite, ein Tipp darauf öffnet den Kommentar wieder."),
                )
                .font(font(13.0, W::Regular))
                .color(th.muted),
            );
            // Desktop: cancel (without saving) and moving the marker. The legacy Android app has neither
            // (back/swipe closes and saves, moving is done with the lasso).
            if !cfg!(target_os = "android") {
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                        result = Some(Finish::Cancel);
                    }
                    if ui
                        .add_enabled(draft.original.is_some(), egui::Button::new(crate::i18n::t("Verschieben")))
                        .clicked()
                    {
                        result = Some(Finish::Move);
                    }
                });
            }
            result
        });
        if let Some(action) = modal
            .inner
            .or_else(|| modal.should_close().then_some(Finish::Save))
            && let Err(error) = self.finish_comment(action)
        {
            self.pending_toast = Some(error);
        }
    }

    pub(super) fn comment_pen_action(
        &mut self,
        id: &str,
        held: Option<bool>,
    ) -> Option<Result<(), String>> {
        let draft = self.active_mut().comment.as_mut()?;
        Some(
            if matches!(
                id,
                "ERASER" | "LAST_TOOL" | "UNDO" | "REDO" | "PRESET_NEXT" | "PRESET_PREV"
            ) {
                draft.ink.pen_action(id, held)
            } else {
                Ok(())
            },
        )
    }

    pub(super) fn release_comment_pen_hold(&mut self) {
        if let Some(draft) = &mut self.comment {
            draft.ink.shortcut_eraser = false;
        }
        if let Some(right) = &mut self.split.editor
            && let Some(draft) = &mut right.comment
        {
            draft.ink.shortcut_eraser = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, pen, touch};
    use super::*;

    #[test]
    fn comment_modal_routes_ink_to_its_own_sheet_and_roundtrips_as_one_undo() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Hand);
        let ctx = egui::Context::default();
        ed.add_comment_at_center();
        ed.comment.as_mut().unwrap().text = "Randnotiz".into();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let start = sheet.left_top() + vec2(40.0, 55.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, start),
                pen(Phase::Move, start + vec2(62.0, 32.0)),
                pen(Phase::Up, start + vec2(66.0, 33.0)),
            ],
        );
        assert!(ed.elements().is_empty());
        assert_eq!(ed.comment.as_ref().unwrap().ink.elements().len(), 1);
        ed.finish_open_comment().unwrap();
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        let [Element::Comment(marker)] = reopened.pages["p1"].elements.as_slice() else {
            panic!("Kommentar fehlt");
        };
        assert_eq!(marker.text.as_deref(), Some("Randnotiz"));
        assert!(matches!(marker.ink.as_deref(), Some([Element::Stroke(_)])));
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert!(ed.elements().is_empty());
    }

    #[test]
    fn finger_opens_visible_marker_and_cancel_keeps_the_old_text() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"c","id":"note","x":220,"y":170,"n":1,"text":"Alt"}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let pos = ed.view(ed.canvas_rect.unwrap()).to_screen(220.0, 170.0);
        let tap = |ed: &mut Editor| {
            frame_with(
                ed,
                &ctx,
                vec![],
                vec![touch(Phase::Down, pos, 0.0), touch(Phase::Up, pos, 30.0)],
            )
        };
        tap(&mut ed);
        ed.comment.as_mut().unwrap().text = "Entwurf".into();
        ed.finish_comment(Finish::Cancel).unwrap();
        assert!(matches!(ed.elements(), [Element::Comment(c)] if c.text.as_deref() == Some("Alt")));
        assert!(ed.undo.is_empty());
        ed.comment_preferences(false, comments::DEFAULT_COLOR as i32);
        tap(&mut ed);
        assert!(ed.comment.is_none());
    }

    /// Saving in the background (idle pause, window switch) leaves an open comment open.
    #[test]
    fn background_save_keeps_an_open_comment_open() {
        let mut ed = editor_with(
            serde_json::json!([{"t":"c","id":"note","x":220,"y":170,"n":1,"text":"Alt"}]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.open_comment_at(220.0, 170.0));
        ed.comment.as_mut().unwrap().text = "Neu".into();
        ed.dirty = true;
        ed.save_in_background().unwrap();
        assert_eq!(ed.comment.as_ref().map(|c| c.text.as_str()), Some("Neu"));
        assert!(matches!(ed.elements(), [Element::Comment(c)] if c.text.as_deref() == Some("Alt")));
        ed.wait_for_background_save().unwrap();
        ed.finish_open_comment().unwrap();
        assert!(matches!(ed.elements(), [Element::Comment(c)] if c.text.as_deref() == Some("Neu")));
    }

    #[test]
    fn dragging_a_marker_moves_it_anywhere_and_a_tap_opens_it() {
        let mut ed = editor_with(
            serde_json::json!([{"t":"c","id":"note","x":220,"y":170,"n":1,"text":"Alt"}]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let view = ed.view(ed.canvas_rect.unwrap());
        let at = view.to_screen(220.0, 170.0);
        let to = at + vec2(90.0, 60.0);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, at)]);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Move, at + vec2(30.0, 20.0))],
        );
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Move, to)]);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Up, to)]);
        let [Element::Comment(moved)] = ed.elements() else {
            panic!("nur die Marke, kein Strich: {:?}", ed.elements());
        };
        let (x, y) = view.to_page(to);
        assert!((moved.x - x as f64).abs() < 0.5 && (moved.y - y as f64).abs() < 0.5);
        assert!(ed.comment.is_none(), "Ziehen öffnet nichts");
        ed.do_undo();
        assert!(matches!(ed.elements(), [Element::Comment(c)] if c.x == 220.0));
        // Tapping opens the comment (also with the pen).
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Down, at), pen(Phase::Up, at)],
        );
        assert!(ed.comment.is_some());
    }

    #[test]
    fn a_selection_pdf_text_and_marked_text_get_anchored_comments() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"s","id":"s1","pen":"BALLPOINT","c":-16777216,"w":2,"p":[100,100,0.5,160,130,0.5]}
            ]),
            Tool::Lasso,
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Comment on a selection.
        ed.sel = vec!["s1".into()];
        ed.comment_selection();
        ed.comment.as_mut().unwrap().text = "Zu diesem Strich".into();
        ed.finish_open_comment().unwrap();
        let comment = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Comment(c) => Some(c.clone()),
                _ => None,
            })
            .unwrap();
        assert!(
            matches!(comments::anchor(&comment), Some(comments::Anchor::Elements { ids }) if ids == ["s1"])
        );
        // The highlight appears after one frame (and is computed only once).
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let page = ed.page_ref().id.clone();
        assert_eq!(ed.comment_anchor_cache[&page].1.len(), 1);
        // Selected PDF text: fixed areas.
        ed.comment_pdf_text(vec![kritzel_core::geom::Bounds {
            l: 300.0,
            t: 400.0,
            r: 380.0,
            b: 412.0,
        }]);
        let draft = ed.comment.as_ref().unwrap();
        assert!(
            matches!(comments::anchor(&draft.marker), Some(comments::Anchor::Area { r }) if r == [[300.0, 400.0, 380.0, 412.0]])
        );
        assert!(
            draft.marker.x > 380.0,
            "Marke rechts oben an der Markierung"
        );
        ed.finish_comment(Finish::Cancel).unwrap();
    }

    #[test]
    fn marked_characters_of_a_text_field_are_commented_relative_to_the_field() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"x","id":"t1","text":"Hallo Welt","x":120,"y":200,"size":16,"c":-16777216}
            ]),
            Tool::Text,
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.open_text(130.0, 205.0);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let view = ed.view(ed.canvas_rect.unwrap());
        let draft = ed.text_edit.as_mut().expect("Feld offen");
        draft.marking = Some((0, 5));
        // "Hallo" lies in the box at 2..42 × 0..20 page points.
        draft.marking_rects = vec![Rect::from_two_pos(
            view.to_screen(122.0, 200.0),
            view.to_screen(162.0, 220.0),
        )];
        ed.comment_text_marking();
        let marker = &ed.comment.as_ref().expect("Kommentar offen").marker;
        let Some(comments::Anchor::Text { id, from, to, r }) = comments::anchor(marker) else {
            panic!("Bezug auf den Text fehlt");
        };
        assert_eq!((id.as_str(), from, to), ("t1", 0, 5));
        assert!(
            (r[0][0] - 2.0).abs() < 0.5 && (r[0][2] - 42.0).abs() < 0.5,
            "{r:?}"
        );
    }

    #[test]
    fn character_ranges_become_one_rectangle_per_line() {
        let ctx = egui::Context::default();
        let mut galley = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            galley = Some(ui.painter().layout_no_wrap(
                "Hallo Welt\nZweite Zeile".into(),
                egui::FontId::proportional(16.0),
                Color32::BLACK,
            ));
        });
        output.textures_delta.clear();
        let galley = galley.unwrap();
        let one = galley_range_rects(&galley, 0, 5);
        assert_eq!(one.len(), 1);
        assert!(one[0].left() <= 0.5 && one[0].width() > 20.0);
        // "Welt\nZweite": end of the first line and start of the second.
        let two = galley_range_rects(&galley, 6, 17);
        assert_eq!(two.len(), 2, "{two:?}");
        assert!(
            two[0].left() > one[0].right(),
            "„Welt“ beginnt hinter „Hallo“"
        );
        assert!(two[1].top() >= two[0].bottom() - 0.5 && two[1].left() <= 0.5);
        assert!(galley_range_rects(&galley, 3, 3).is_empty());
    }

    /// Visual check: comment on selected text, on a selection and a freely placed marker, with margin cards.
    /// `cargo test -p kritzel-desktop --lib anchored_comments_snapshot -- --ignored`, image
    /// `target/onenote-qa/kommentar-bezug.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn anchored_comments_snapshot() {
        use crate::qa_render;
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"x","id":"t1","text":"Die Ableitung von x² ist 2x.","x":60,"y":80,"size":18,"c":-16777216},
                {"t":"s","id":"s1","pen":"BALLPOINT","c":-16777216,"w":2,
                 "p":[80,300,0.5,120,260,0.6,160,320,0.6,200,270,0.6,240,310,0.5]},
                {"t":"c","id":"c1","x":340,"y":96,"n":1,"col":-19712,"text":"Warum 2x? Potenzregel.",
                 "anchor":{"k":"text","id":"t1","from":25,"to":27,"r":[[201,2,225,26]]}},
                {"t":"c","id":"c2","x":262,"y":250,"n":2,"col":-14575885,"text":"Schöne Kurve",
                 "anchor":{"k":"elements","ids":["s1"]}},
                {"t":"c","id":"c3","x":420,"y":560,"n":3,"text":"Frei gesetzte Marke"}
            ]),
            Tool::Hand,
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut output = None;
        for frame in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1024.0, 704.0, frame), |ui| {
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
        qa_render::save(&ctx, output.unwrap(), 1024.0, 704.0, "kommentar-bezug");
    }

    /// Example notebook `claude/beispiele/kommentare/Beispiel Kommentare.kritzel`:
    /// `cargo test -p kritzel-desktop --lib example_notebook_comments -- --ignored`.
    #[test]
    #[ignore = "Schreibt das Beispielheft ins Repo"]
    fn example_notebook_comments() {
        use kritzel_core::model::{DocMeta, Page};
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/kommentare");
        std::fs::create_dir_all(&dir).unwrap();
        let ink = -14540254;
        let note = |id: &str, text: &str, y: f64| serde_json::json!({"t":"x","id":id,"text":text,"x":40,"y":y,"size":13,"c":-9079435});
        let wave: Vec<f64> = (0..=24)
            .flat_map(|i| {
                let t = i as f64 / 24.0;
                [
                    60.0 + t * 160.0,
                    300.0 - (t * std::f64::consts::TAU).sin() * 24.0,
                    0.5,
                ]
            })
            .collect();
        let elements = serde_json::json!([
            note("n1", "1. Marke ziehen: Kommentar 3 unten lässt sich mit Stift, Finger oder Maus an jede Stelle ziehen. Antippen öffnet ihn.", 30.0),
            {"t":"x","id":"t1","text":"Die Ableitung von x² ist 2x.","x":40,"y":90,"size":18,"c":ink},
            note("n2", "2. Text kommentieren: Textfeld antippen, Zeichen markieren, Mehr › Kommentieren (hier „2x“).", 140.0),
            {"t":"s","id":"s1","pen":"BALLPOINT","c":ink,"w":2,"p":wave},
            note("n3", "3. Auswahl kommentieren: mit dem Lasso auswählen, Mehr › Kommentieren (hier die Welle).", 360.0),
            note("n4", "4. PDF-Text: Text markieren (Werkzeug „PDF-Text markieren“ oder langes Drücken), dann „Kommentieren“ über der Markierung.", 400.0),
            {"t":"c","id":"c1","x":300,"y":100,"n":1,"col":-19712,"text":"Warum 2x? Potenzregel.",
             "anchor":{"k":"text","id":"t1","from":25,"to":27,"r":[[201,2,225,26]]}},
            {"t":"c","id":"c2","x":242,"y":262,"n":2,"col":-14575885,"text":"Schöne Kurve",
             "anchor":{"k":"elements","ids":["s1"]}},
            {"t":"c","id":"c3","x":300,"y":520,"n":3,"text":"Mich verschieben"}
        ]);
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-kommentare",
            "title": "Beispiel: Kommentare",
            "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.insert(
            "p1".into(),
            Page {
                elements: serde_json::from_value(elements).unwrap(),
                ..Default::default()
            },
        );
        let path = dir.join("Beispiel Kommentare.kritzel");
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        let anchored = back.pages["p1"]
            .elements
            .iter()
            .filter(|e| matches!(e, Element::Comment(c) if comments::anchor(c).is_some()))
            .count();
        assert_eq!(anchored, 2);
    }
}
