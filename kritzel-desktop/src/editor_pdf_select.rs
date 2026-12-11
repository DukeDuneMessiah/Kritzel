//! Select and copy PDF text like in the Android app and the legacy web app (W-5): tool "PDF-Text
//! markieren" (select PDF text), drag over the text with pen, finger or mouse; on release the text stays selected
//! (nothing is copied on its own). "Kopieren" above the selection or Ctrl+C copies it, Esc or a tap clears it. Works on
//! PDF backgrounds and on PDF pages in the endless notebook. The rules live in the core (`pdf_select`).

use super::*;
use kritzel_core::geom::Bounds;
use kritzel_core::pdf_select::{PageText, Selection};
use std::sync::Arc;

/// Running or finished selection on the current page, coordinates in page points.
pub(super) struct PdfTextSelect {
    page: String,
    text: PageText,
    from: (f64, f64),
    to: (f64, f64),
    pub(super) selection: Option<Selection>,
    dragging: bool,
    /// Started by the mouse with a pen on text (`begin_pdf_text_mouse`): a click without dragging selects nothing
    /// and says nothing.
    mouse: bool,
}

impl Editor {
    /// Is there PDF text to select on the current page (PDF background or PDF pages in the endless notebook)?
    pub(super) fn has_pdf_pages(&self) -> bool {
        self.page_ref().extra.contains_key("src")
            || self
                .elements()
                .iter()
                .any(|e| kritzel_core::assets::pdf_image_source(e).is_some())
            // Inserted tasks keep the text of their PDF area.
            || self.elements().iter().any(kritzel_core::clip_text::has)
    }

    /// Text layer of an inserted PDF clip (a task) under a page point, frames in page points. The picture carries its
    /// text (`clip_text`), the PDF itself stays in the task sheet.
    fn clip_text_at(&self, x: f64, y: f64) -> Option<PageText> {
        self.elements().iter().rev().find_map(|element| {
            let Element::Image(image) = element else {
                return None;
            };
            let inside =
                x >= image.x && x <= image.x + image.w && y >= image.y && y <= image.y + image.h;
            let text = kritzel_core::clip_text::decode(image).filter(|_| inside)?;
            Some(text.mapped(|b| Bounds {
                l: image.x + b.l * image.w,
                t: image.y + b.t * image.h,
                r: image.x + b.r * image.w,
                b: image.y + b.b * image.h,
            }))
        })
    }

    /// Switch the tool on or off.
    pub(super) fn toggle_pdf_text_mode(&mut self) {
        self.pdf_text_mode = !self.pdf_text_mode;
        if !self.pdf_text_mode {
            self.pdf_text = None;
        } else {
            self.pending_toast = Some("Über den PDF-Text ziehen, um ihn auszuwählen.".into());
        }
    }

    /// PDF under a point of the page: source, page index and position of the PDF page in page points.
    fn pdf_page_at(&mut self, x: f64, y: f64) -> Option<(String, usize, Arc<Vec<u8>>, Bounds)> {
        let page = self.page_ref().clone();
        if let Some((source, index, bytes)) = self.pdf_source(&page) {
            return Some((
                source,
                index,
                bytes,
                Bounds {
                    l: 0.0,
                    t: 0.0,
                    r: page.w,
                    b: page.h,
                },
            ));
        }
        // Endless notebook: PDF page as an image (with `src`/`idx`).
        let (source, index, image) = self.elements().iter().rev().find_map(|element| {
            let (source, index) = kritzel_core::assets::pdf_image_source(element)?;
            let Element::Image(image) = element else {
                return None;
            };
            let b = Bounds {
                l: image.x,
                t: image.y,
                r: image.x + image.w,
                b: image.y + image.h,
            };
            (x >= b.l && x <= b.r && y >= b.t && y <= b.b).then_some((source, index, b))
        })?;
        let mut extra = kritzel_core::model::Extra::new();
        extra.insert("src".into(), source.into());
        extra.insert("idx".into(), index.into());
        let fake = PageRef {
            id: String::new(),
            w: image.r - image.l,
            h: image.b - image.t,
            tpl: "BLANK".into(),
            endless: None,
            extra,
        };
        let (source, index, bytes) = self.pdf_source(&fake)?;
        Some((source, index, bytes, image))
    }

    /// Text of a PDF page, read once and then cached.
    fn pdf_text_layout(
        &mut self,
        source: &str,
        index: usize,
        bytes: Arc<Vec<u8>>,
    ) -> Result<PageText, String> {
        let key = format!("{source}#{index}");
        if let Some(text) = self.pdf_text_cache.get(&key) {
            return Ok(text.clone());
        }
        let text = kritzel_core::pdf::page_text_layout(bytes, index)?;
        self.pdf_text_cache.insert(key, text.clone());
        Ok(text)
    }

    /// Touch-down in the tool: start the selection. `true` if the tool takes the input.
    pub(super) fn begin_pdf_text(&mut self, x: f32, y: f32) -> bool {
        if !self.pdf_text_mode {
            // Selection handles from a long press drag the extent; any other touch clears it.
            if self.grab_pdf_handle(x as f64, y as f64) {
                return true;
            }
            self.pdf_text = None;
            return false;
        }
        let (x, y) = (x as f64, y as f64);
        if let Some(text) = self.clip_text_at(x, y) {
            self.pdf_text = Some(PdfTextSelect {
                page: self.page_ref().id.clone(),
                text,
                from: (x, y),
                to: (x, y),
                selection: None,
                dragging: true,
                mouse: false,
            });
            return true;
        }
        let Some((source, index, bytes, place)) = self.pdf_page_at(x, y) else {
            self.pdf_text = None;
            self.pending_toast = Some("Hier liegt keine PDF-Seite.".into());
            return true;
        };
        let text = match self.pdf_text_layout(&source, index, bytes) {
            Ok(text) => text,
            Err(error) => {
                self.pending_toast = Some(error);
                return true;
            }
        };
        let (w, h) = (place.r - place.l, place.b - place.t);
        let text = text.mapped(|b| Bounds {
            l: place.l + b.l * w,
            t: place.t + b.t * h,
            r: place.l + b.r * w,
            b: place.t + b.b * h,
        });
        self.pdf_text = Some(PdfTextSelect {
            page: self.page_ref().id.clone(),
            text,
            from: (x, y),
            to: (x, y),
            selection: None,
            dragging: true,
            mouse: false,
        });
        true
    }

    /// Mouse pressed with a pen: if there is PDF text right under it, a temporary text selection starts (as with
    /// the tool "Text markieren"); otherwise `false` and the pen draws as usual. Reads the page's text layout once
    /// (cached), only on a mouse press, never in the pen path.
    /// Text of the PDF page under a page point, with the characters in page points (read once per page, cached).
    fn placed_pdf_text(&mut self, x: f64, y: f64) -> Option<PageText> {
        if let Some(text) = self.clip_text_at(x, y) {
            return Some(text);
        }
        let (source, index, bytes, place) = self.pdf_page_at(x, y)?;
        let text = self.pdf_text_layout(&source, index, bytes).ok()?;
        let (w, h) = (place.r - place.l, place.b - place.t);
        Some(text.mapped(|b| Bounds {
            l: place.l + b.l * w,
            t: place.t + b.t * h,
            r: place.l + b.r * w,
            b: place.t + b.b * h,
        }))
    }

    pub(super) fn begin_pdf_text_mouse(&mut self, x: f32, y: f32) -> bool {
        if self.pdf_text_mode || !self.has_pdf_pages() {
            return false;
        }
        let (x, y) = (x as f64, y as f64);
        let Some(text) = self.placed_pdf_text(x, y) else {
            return false;
        };
        let reach = 3.0 / self.zoom.max(0.01) as f64;
        if text.nearest(x, y, reach).is_none() {
            return false;
        }
        self.pdf_text_mode = true;
        self.pdf_text_temp = true;
        self.pdf_text = Some(PdfTextSelect {
            page: self.page_ref().id.clone(),
            text,
            from: (x, y),
            to: (x, y),
            selection: None,
            dragging: true,
            mouse: true,
        });
        true
    }

    /// Position of the two handles (start at the bottom left of the first, end at the bottom right of the last selected
    /// character).
    pub(super) fn pdf_handles(&self) -> Option<((f64, f64), (f64, f64))> {
        let select = self.pdf_text.as_ref().filter(|s| !s.dragging)?;
        let sel = select.selection?;
        let first = select.text.glyphs.get(sel.start)?.bounds;
        let last = select.text.glyphs.get(sel.end)?.bounds;
        Some(((first.l, first.b), (last.r, last.b)))
    }

    /// Touch on a handle: the selection is dragged again, the other handle stays as the fixed point.
    fn grab_pdf_handle(&mut self, x: f64, y: f64) -> bool {
        let Some((start, end)) = self.pdf_handles() else {
            return false;
        };
        let reach = 28.0 / self.zoom.max(0.01) as f64;
        let near =
            |h: (f64, f64)| ((h.0 - x).powi(2) + (h.1 + reach * 0.3 - y).powi(2)).sqrt() <= reach;
        let (grabbed_start, grabbed_end) = (near(start), near(end));
        if !grabbed_start && !grabbed_end {
            return false;
        }
        let select = self.pdf_text.as_mut().expect("Markierung");
        let sel = select.selection.expect("Auswahl");
        // Fixed point: the opposite side, so that the first or last character stays included.
        let first = select.text.glyphs[sel.start].bounds;
        let last = select.text.glyphs[sel.end].bounds;
        let anchor_end = (last.r - 0.1, (last.t + last.b) / 2.0);
        let anchor_start = (first.l + 0.1, (first.t + first.b) / 2.0);
        // The nearer handle wins if both are in reach (a one-character word).
        let d = |h: (f64, f64)| (h.0 - x).hypot(h.1 - y);
        let start_wins = grabbed_start && (!grabbed_end || d(start) <= d(end));
        select.from = if start_wins { anchor_end } else { anchor_start };
        select.to = (x, y);
        select.dragging = true;
        self.pdf_text_mode = true;
        self.pdf_text_temp = true;
        true
    }

    /// Long press with the finger: if there is PDF text there, the word is selected and the selection follows the
    /// finger. `false`: no PDF text at this position (then the page menu applies).
    pub(super) fn begin_pdf_text_hold(&mut self, x: f64, y: f64) -> bool {
        if !self.has_pdf_pages()
            || (self.clip_text_at(x, y).is_none() && self.pdf_page_at(x, y).is_none())
        {
            return false;
        }
        let was = self.pdf_text_mode;
        self.pdf_text_mode = true;
        self.begin_pdf_text(x as f32, y as f32);
        let reach = 12.0 / self.zoom.max(0.01) as f64;
        let hit = self
            .pdf_text
            .as_mut()
            .filter(|s| s.dragging)
            .and_then(|s| {
                let i = s.text.nearest(s.from.0, s.from.1, reach)?;
                s.selection = Some(
                    s.text
                        .word_around(kritzel_core::pdf_select::Selection { start: i, end: i }),
                );
                Some(())
            })
            .is_some();
        if hit {
            self.pdf_text_temp = true;
        } else {
            self.pdf_text = None;
            self.pdf_text_mode = was;
        }
        hit
    }

    pub(super) fn move_pdf_text(&mut self, x: f32, y: f32) -> bool {
        let reach = 12.0 / self.zoom.max(0.01) as f64;
        let keep_word = self.pdf_text_temp;
        let Some(select) = self.pdf_text.as_mut().filter(|s| s.dragging) else {
            return false;
        };
        select.to = (x as f64, y as f64);
        let sel = select.text.select(select.from, select.to, reach);
        // Long press without dragging: the selected word stays.
        if sel.is_some() || !keep_word {
            select.selection = sel;
        }
        true
    }

    /// Release: the selected text (return value), which stays selected; it is copied only with "Kopieren" or
    /// Ctrl+C. A tap clears the selection.
    pub(super) fn finish_pdf_text(&mut self, x: f32, y: f32) -> Option<Option<String>> {
        let result = self.finish_pdf_text_inner(x, y);
        if std::mem::take(&mut self.pdf_text_temp) {
            self.pdf_text_mode = false;
        }
        result
    }

    fn finish_pdf_text_inner(&mut self, x: f32, y: f32) -> Option<Option<String>> {
        if !self.pdf_text_mode {
            return None;
        }
        // The highlighted text of an open comment is being adjusted: keep it.
        if self.comment.is_some() {
            self.move_pdf_text(x, y);
            if let Some(select) = &mut self.pdf_text {
                select.dragging = false;
            }
            return Some(None);
        }
        if !self.move_pdf_text(x, y) {
            return Some(None);
        }
        let zoom = self.zoom.max(0.01) as f64;
        let select = self.pdf_text.as_mut()?;
        select.dragging = false;
        let moved = (select.to.0 - select.from.0).hypot(select.to.1 - select.from.1) * zoom;
        if moved < 4.0 && (!self.pdf_text_temp || select.mouse) {
            self.pdf_text = None;
            return Some(None);
        }
        let Some(sel) = select.selection else {
            self.pending_toast = Some(if select.text.glyphs.is_empty() {
                "Kein Text im PDF an dieser Stelle (vermutlich ein Scan oder ein Bild).".into()
            } else {
                "Hier liegt kein Text.".into()
            });
            return Some(None);
        };
        let text = select.text.text_of(sel);
        if text.is_empty() {
            return Some(None);
        }
        Some(Some(text))
    }

    /// Selected text for Ctrl+C, if a selection exists.
    pub(super) fn pdf_text_selected(&self) -> Option<String> {
        let select = self.pdf_text.as_ref()?;
        let sel = select.selection?;
        (select.page == self.page_ref().id).then(|| select.text.text_of(sel))
    }

    /// Areas of the finished selection (page points), for a comment on it.
    pub(super) fn pdf_text_rects(&self) -> Vec<Bounds> {
        let Some(select) = self.pdf_text.as_ref() else {
            return Vec::new();
        };
        match select.selection {
            Some(sel) if select.page == self.page_ref().id && !select.dragging => {
                select.text.rects_of(sel)
            }
            _ => Vec::new(),
        }
    }

    /// A PDF text selection is shown (with its handles).
    pub(super) fn has_pdf_text_selection(&self) -> bool {
        self.pdf_text.is_some()
    }

    /// A handle of the selection is being dragged.
    pub(super) fn pdf_text_dragging(&self) -> bool {
        self.pdf_text.as_ref().is_some_and(|s| s.dragging)
    }

    /// A handle of the selection lies at the page point (same reach as grabbing it).
    pub(super) fn pdf_handle_near(&self, x: f64, y: f64) -> bool {
        let Some((start, end)) = self.pdf_handles() else {
            return false;
        };
        let reach = 28.0 / self.zoom.max(0.01) as f64;
        let near = |h: (f64, f64)| (h.0 - x).hypot(h.1 + reach * 0.3 - y) <= reach;
        near(start) || near(end)
    }

    /// Select the PDF text between two page points (as if dragged) and show it with its handles, without the text
    /// selection mode. `false` if there is no PDF text there. Used to edit the text a comment highlights.
    pub(super) fn select_pdf_text_between(&mut self, from: (f64, f64), to: (f64, f64)) -> bool {
        self.pdf_text = None;
        self.pdf_text_mode = false;
        if !self.begin_pdf_text_mouse(from.0 as f32, from.1 as f32) {
            self.pdf_text_mode = false;
            self.pdf_text_temp = false;
            return false;
        }
        self.move_pdf_text(to.0 as f32, to.1 as f32);
        if let Some(select) = &mut self.pdf_text {
            select.dragging = false;
        }
        self.pdf_text_mode = false;
        self.pdf_text_temp = false;
        if self
            .pdf_text
            .as_ref()
            .is_some_and(|s| s.selection.is_some())
        {
            true
        } else {
            self.pdf_text = None;
            false
        }
    }

    /// End a running selection without copying: its areas (one per line), then the selection and a temporary
    /// selection mode are gone. Used by the comment tool, which comments the text instead.
    pub(super) fn take_pdf_text_rects(&mut self) -> Vec<Bounds> {
        if let Some(select) = &mut self.pdf_text {
            select.dragging = false;
        }
        let rects = self.pdf_text_rects();
        self.pdf_text = None;
        if std::mem::take(&mut self.pdf_text_temp) {
            self.pdf_text_mode = false;
        }
        rects
    }

    /// "Kopieren" above the selection or Ctrl+C: put the selected text on the clipboard. `false` without a selection.
    pub(super) fn copy_pdf_selection(&mut self, ctx: &egui::Context) -> bool {
        let Some(text) = self.pdf_text_selected().filter(|t| !t.is_empty()) else {
            return false;
        };
        self.pending_toast = Some(format!("Text kopiert ({} Zeichen).", text.chars().count()));
        ctx.copy_text(text);
        true
    }

    /// Esc: clear the selection. `true` if there was one.
    pub(super) fn clear_pdf_text(&mut self) -> bool {
        self.pdf_text.take().is_some()
    }

    /// Highlight text lines (page points) with straight marker strokes in `color`, one per line, as one undo step.
    /// `false` if there was nothing to highlight.
    pub(super) fn add_text_highlights(&mut self, lines: &[Bounds], color: i64) -> bool {
        let strokes = kritzel_core::marker::text_highlights(lines);
        if strokes.is_empty() {
            return false;
        }
        self.finish_text();
        let mark = self.undo.len();
        for (p, w) in strokes {
            self.next_id += 1;
            self.append_element(Element::Stroke(kritzel_core::model::Stroke {
                id: format!("hl{}-{}", now_ms(), self.next_id),
                pen: "HIGHLIGHTER".into(),
                c: color,
                w,
                p,
                d: None,
                extra: Default::default(),
            }));
        }
        // Each append records "remove from here on"; the first one alone undoes all lines together.
        self.undo.truncate(mark + 1);
        self.invalidate_shapes();
        true
    }

    /// Marker with "PDF-Text markieren" switched on, drawn over PDF text: the text from where the stroke starts to
    /// where it ends is highlighted line by line instead of keeping the free stroke. `false` (the stroke stays as
    /// drawn) when the switch is off, for a mere dot or where there is no PDF text.
    pub(super) fn try_mark_pdf_text(&mut self, el: &Element) -> bool {
        let Element::Stroke(stroke) = el else {
            return false;
        };
        let n = stroke.p.len();
        if !self.marker_pdf_text || stroke.pen != "HIGHLIGHTER" || n < 6 || !self.has_pdf_pages() {
            return false;
        }
        let (mut from, mut to) = (
            (stroke.p[0], stroke.p[1]),
            (stroke.p[n - 3], stroke.p[n - 2]),
        );
        if (to.0 - from.0).hypot(to.1 - from.1) < 2.0 {
            return false;
        }
        // The marker covers half its width beyond its ends: a letter it touches counts (started in the middle of
        // the first letter, the selection would otherwise begin with the second one).
        let reach = if to.0 >= from.0 { 1.0 } else { -1.0 } * stroke.w / 2.0;
        from.0 -= reach;
        to.0 += reach;
        // The page's text is read once and cached (like the selection tool), only when the pen lifts. A stroke that
        // starts or ends a little beside the text still snaps (up to the marker's width); the selection tool's own
        // state stays untouched.
        let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        let Some(text) = self.placed_pdf_text(mid.0, mid.1) else {
            return false;
        };
        let Some(selection) = text.select(from, to, stroke.w.max(4.0)) else {
            return false;
        };
        let lines = text.rects_of(selection);
        self.add_text_highlights(&lines, stroke.c)
    }

    /// Switch "PDF-Text markieren, wenn vorhanden" of the marker, for both halves of a split view.
    pub(super) fn set_marker_pdf_text(&mut self, on: bool) {
        self.marker_pdf_text = on;
        if let Some(right) = &mut self.split.editor {
            right.marker_pdf_text = on;
        }
        if on {
            self.pending_toast =
                Some("Textmarker: über PDF-Text ziehen markiert den Text Zeile für Zeile.".into());
        }
    }

    /// Marker overlap mode for new markers: merge where they overlap ("gleich") or intensify ("verstärken"), for both
    /// halves of a split view.
    pub(super) fn set_marker_merge(&mut self, on: bool) {
        self.marker_merge = on;
        if let Some(right) = &mut self.split.editor {
            right.marker_merge = on;
        }
    }

    /// "Markieren" above a PDF text selection: highlight it in the current marker color, then the selection is gone.
    pub(super) fn mark_pdf_selection(&mut self) {
        let lines = self.pdf_text_rects();
        if self.add_text_highlights(&lines, self.hl_color as i32 as i64) {
            self.pdf_text = None;
        }
    }

    /// Draw the selection over the PDF page.
    pub(super) fn paint_pdf_text(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        th: &Theme,
        view: View,
    ) {
        if self.pdf_text_mode {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        self.pdf_comment_pill = None;
        let page = self.page_ref().id.clone();
        let Some(select) = self.pdf_text.as_ref() else {
            return;
        };
        if select.page != page {
            self.pdf_text = None;
            return;
        }
        let Some(sel) = select.selection else {
            return;
        };
        for b in select.text.rects_of(sel) {
            let r = Rect::from_two_pos(
                view.to_screen(b.l as f32, b.t as f32),
                view.to_screen(b.r as f32, b.b as f32),
            );
            painter.rect_filled(r, CornerRadius::same(2), th.acc.gamma_multiply(0.28));
        }
        // Handles for dragging (only after release): stem at the edge of the first/last character, circle below.
        if !select.dragging
            && let (Some(first), Some(last)) = (
                select.text.glyphs.get(sel.start).map(|g| g.bounds),
                select.text.glyphs.get(sel.end).map(|g| g.bounds),
            )
        {
            for (x, top, bottom) in [(first.l, first.t, first.b), (last.r, last.t, last.b)] {
                let a = view.to_screen(x as f32, top as f32);
                let b = view.to_screen(x as f32, bottom as f32);
                let stroke = Stroke::new(2.0, th.acc);
                painter.line_segment([a, b], stroke);
                painter.circle_filled(b + vec2(0.0, 10.0), 10.0, th.acc);
                painter.circle_stroke(b + vec2(0.0, 10.0), 10.0, Stroke::new(1.5, Color32::WHITE));
            }
            // Like in Word: "Kommentieren" (comment) above the selection; not while its comment is open (the
            // selection then shows the text the open comment highlights).
            if self.comment.is_some() {
                return;
            }
            let anchor = view.to_screen(first.l as f32, first.t as f32);
            let label = "Kommentieren";
            let galley =
                painter.layout_no_wrap(crate::i18n::tx(label), font(13.0, W::Semi), th.onacc);
            let pill = Rect::from_min_size(
                anchor - vec2(0.0, galley.size().y + 22.0),
                galley.size() + vec2(28.0, 12.0),
            );
            let response = ui
                .interact(pill, ui.scope_id().with("pdf_text_comment"), Sense::click())
                .on_hover_text(crate::i18n::t("Kommentar zum markierten Text"));
            painter.rect_filled(
                pill.translate(vec2(0.0, 2.0)),
                CornerRadius::same(14),
                Color32::from_black_alpha(40),
            );
            painter.rect_filled(
                pill,
                CornerRadius::same(14),
                if response.hovered() {
                    th.acc.gamma_multiply(0.85)
                } else {
                    th.acc
                },
            );
            painter.galley(pill.center() - galley.size() / 2.0, galley, th.onacc);
            if response.clicked() {
                self.pdf_comment_request = true;
            }
            // Next to it "Markieren" (highlight) with a dot in the marker color it uses.
            let mark_label = "Markieren";
            let mark_galley =
                painter.layout_no_wrap(crate::i18n::tx(mark_label), font(13.0, W::Semi), th.ink);
            let mark = Rect::from_min_size(
                pill.right_top() + vec2(8.0, 0.0),
                vec2(mark_galley.size().x + 28.0 + 18.0, pill.height()),
            );
            let mark_response = ui
                .interact(mark, ui.scope_id().with("pdf_text_mark"), Sense::click())
                .on_hover_text(crate::i18n::t(
                    "Markierten Text in der Farbe des Textmarkers hervorheben",
                ));
            painter.rect_filled(
                mark.translate(vec2(0.0, 2.0)),
                CornerRadius::same(14),
                Color32::from_black_alpha(40),
            );
            painter.rect_filled(
                mark,
                CornerRadius::same(14),
                if mark_response.hovered() {
                    th.surface2
                } else {
                    th.surface
                },
            );
            let dot = pos2(mark.left() + 18.0, mark.center().y);
            let marker = self.hl_color;
            painter.circle_filled(
                dot,
                6.5,
                Color32::from_rgb((marker >> 16) as u8, (marker >> 8) as u8, marker as u8),
            );
            painter.circle_stroke(dot, 6.5, Stroke::new(1.0, th.line2));
            painter.galley(
                pos2(
                    mark.left() + 31.0,
                    mark.center().y - mark_galley.size().y / 2.0,
                ),
                mark_galley,
                th.ink,
            );
            if mark_response.clicked() {
                self.pdf_mark_request = true;
            }
            // Then "Kopieren" (copy): selecting alone copies nothing.
            let copy_galley =
                painter.layout_no_wrap(crate::i18n::tx("Kopieren"), font(13.0, W::Semi), th.ink);
            let copy = Rect::from_min_size(
                mark.right_top() + vec2(8.0, 0.0),
                vec2(copy_galley.size().x + 28.0, pill.height()),
            );
            let copy_response = ui
                .interact(copy, ui.scope_id().with("pdf_text_copy"), Sense::click())
                .on_hover_text(crate::i18n::t("Markierten Text kopieren (Strg+C)"));
            painter.rect_filled(
                copy.translate(vec2(0.0, 2.0)),
                CornerRadius::same(14),
                Color32::from_black_alpha(40),
            );
            painter.rect_filled(
                copy,
                CornerRadius::same(14),
                if copy_response.hovered() {
                    th.surface2
                } else {
                    th.surface
                },
            );
            painter.galley(
                copy.center() - copy_galley.size() / 2.0,
                copy_galley,
                th.ink,
            );
            if copy_response.clicked() {
                self.pdf_copy_request = true;
            }
            // The buttons block the canvas below them.
            self.pdf_comment_pill = Some(pill.union(mark).union(copy));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_press_on_pdf_text_marks_the_word_and_keeps_it_selected_on_release() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        // Query the position of the first character.
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(0.0, 0.0));
        let first = ed.pdf_text.as_ref().unwrap().text.glyphs[0].bounds;
        let (x, y) = ((first.l + first.r) / 2.0, (first.t + first.b) / 2.0);
        ed.toggle_pdf_text_mode();
        ed.pdf_text = None;
        assert!(!ed.pdf_text_mode);
        assert!(
            ed.begin_pdf_text_hold(x, y),
            "Text unter dem Finger: {:?}",
            ed.pending_toast
        );
        assert!(ed.pdf_text.as_ref().unwrap().selection.is_some());
        ed.pending_toast = None;
        let selected = ed
            .finish_pdf_text(x as f32, y as f32)
            .expect("Markierung")
            .expect("Text markiert");
        assert!(!selected.is_empty());
        assert!(ed.pending_toast.is_none(), "releasing copies nothing");
        assert!(!ed.pdf_text_mode, "der Modus gilt nur für diese Markierung");
        assert!(ed.pdf_text.is_some(), "die Markierung bleibt sichtbar");
        // The next touch clears it.
        assert!(!ed.begin_pdf_text(1.0, 1.0));
        assert!(ed.pdf_text.is_none());
    }

    #[test]
    fn dragging_the_end_handle_lengthens_the_marked_text() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(0.0, 0.0));
        let glyphs = ed.pdf_text.as_ref().unwrap().text.glyphs.clone();
        ed.toggle_pdf_text_mode();
        ed.pdf_text = None;
        let first = glyphs[0].bounds;
        let (x, y) = ((first.l + first.r) / 2.0, (first.t + first.b) / 2.0);
        assert!(ed.begin_pdf_text_hold(x, y));
        ed.finish_pdf_text(x as f32, y as f32).unwrap();
        let before = ed.pdf_text_selected().unwrap().chars().count();
        let (_, end) = ed.pdf_handles().expect("Griffe nach dem Loslassen");
        // Touch down on the end handle, drag to the last character of the page, release.
        assert!(
            ed.begin_pdf_text(end.0 as f32, end.1 as f32),
            "Griff gegriffen"
        );
        let last = glyphs[glyphs.len() - 1].bounds;
        let (lx, ly) = (last.r as f32 - 0.2, ((last.t + last.b) / 2.0) as f32);
        assert!(ed.move_pdf_text(lx, ly));
        let copied = ed.finish_pdf_text(lx, ly).unwrap().expect("Text");
        assert!(
            copied.chars().count() > before,
            "{before} -> {}",
            copied.chars().count()
        );
        assert!(!ed.pdf_text_mode && ed.pdf_text.is_some());
    }

    #[test]
    fn dragging_over_pdf_text_selects_it_and_only_the_copy_button_copies() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        assert!(
            !ed.begin_pdf_text(10.0, 10.0),
            "ohne Werkzeug zeichnet der Stift"
        );
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(0.0, 0.0));
        // Drag from the first to the last character of the page.
        let glyphs = &ed.pdf_text.as_ref().unwrap().text.glyphs;
        let center = |b: Bounds| (((b.l + b.r) / 2.0) as f32, ((b.t + b.b) / 2.0) as f32);
        let (first, last) = (
            center(glyphs[0].bounds),
            center(glyphs[glyphs.len() - 1].bounds),
        );
        assert!(ed.begin_pdf_text(first.0 - 0.5, first.1));
        let copied = ed
            .finish_pdf_text(last.0 + 0.5, last.1)
            .expect("Werkzeug aktiv")
            .unwrap_or_else(|| panic!("Text markiert: {:?}", ed.pending_toast));
        assert!(!copied.is_empty());
        assert_eq!(ed.pdf_text_selected().as_deref(), Some(copied.as_str()));
        // User wish 2026-12-11: selecting copies nothing; "Kopieren" (or Ctrl+C) does.
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            assert!(ed.copy_pdf_selection(ui.ctx()));
        });
        out.textures_delta.clear();
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if *t == copied)),
            "the selected text is on the clipboard"
        );
        assert!(ed.pdf_text.is_some(), "the selection stays after copying");
        // A tap clears the selection.
        assert!(ed.begin_pdf_text(5.0, 5.0));
        assert_eq!(ed.finish_pdf_text(5.0, 5.0), Some(None));
        assert!(ed.pdf_text_selected().is_none());
        ed.toggle_pdf_text_mode();
        assert!(!ed.begin_pdf_text(5.0, 5.0));
    }

    /// Editor on the test PDF and the centers of the first line's first and last character (page points).
    fn first_line() -> (Editor, (f64, f64), (f64, f64)) {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(0.0, 0.0));
        let glyphs = ed.pdf_text.as_ref().unwrap().text.glyphs.clone();
        ed.pdf_text = None;
        ed.toggle_pdf_text_mode();
        let center = |b: Bounds| ((b.l + b.r) / 2.0, (b.t + b.b) / 2.0);
        let first = center(glyphs[0].bounds);
        let last = glyphs
            .iter()
            .map(|g| center(g.bounds))
            .rfind(|c| (c.1 - first.1).abs() < 2.0)
            .unwrap();
        (ed, first, last)
    }

    fn marker_stroke(from: (f64, f64), to: (f64, f64)) -> Element {
        let mid = ((from.0 + to.0) / 2.0, from.1 + 3.0);
        Element::Stroke(kritzel_core::model::Stroke {
            id: "m".into(),
            pen: "HIGHLIGHTER".into(),
            c: 0xFFFF_E600_u32 as i32 as i64,
            w: 14.0,
            p: vec![from.0, from.1, 0.5, mid.0, mid.1, 0.5, to.0, to.1, 0.5],
            d: None,
            extra: Default::default(),
        })
    }

    fn highlights(ed: &Editor) -> Vec<kritzel_core::model::Stroke> {
        ed.elements()
            .iter()
            .filter_map(|e| match e {
                Element::Stroke(s) if s.pen == "HIGHLIGHTER" => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_marker_highlights_pdf_text_line_by_line_only_when_switched_on() {
        let (mut ed, first, last) = first_line();
        let stroke = marker_stroke(first, last);
        assert!(
            !ed.try_mark_pdf_text(&stroke),
            "switched off: the free stroke stays"
        );
        assert!(ed.elements().is_empty());
        ed.set_marker_pdf_text(true);
        assert!(ed.try_mark_pdf_text(&stroke));
        let lines = highlights(&ed);
        assert_eq!(lines.len(), 1, "one line of text, one straight stroke");
        let line = &lines[0];
        assert_eq!(line.c, 0xFFFF_E600_u32 as i32 as i64, "in the marker color");
        assert_eq!(line.p.len(), 6, "straight: two points");
        assert_eq!(line.p[1], line.p[4], "horizontal");
        assert!(
            (line.p[1] - first.1).abs() < line.w / 2.0,
            "on the line of text"
        );
        assert!(ed.pdf_text.is_none(), "no selection is left behind");
        // A dot or a stroke where there is no text stays a normal stroke.
        assert!(!ed.try_mark_pdf_text(&marker_stroke(first, (first.0 + 0.5, first.1))));
        assert!(!ed.try_mark_pdf_text(&marker_stroke((5.0, 820.0), (60.0, 820.0))));
        // One undo step removes the highlight.
        ed.do_undo();
        assert!(highlights(&ed).is_empty());
        // Started a little before the text (as one highlights), with the text selection tool on: it still snaps,
        // the first letter is included and the tool stays on.
        ed.toggle_pdf_text_mode();
        let before = (first.0 - 10.0, first.1);
        assert!(ed.try_mark_pdf_text(&marker_stroke(before, last)));
        let line = &highlights(&ed)[0];
        assert!(
            line.p[0] - line.w / 2.0 <= first.0,
            "the first letter is covered"
        );
        assert!(ed.pdf_text_mode, "the selection tool stays on");
    }

    /// User wish 2026-12-05: the PDF text marker and the marker also work on inserted tasks (pictures of a PDF area).
    #[test]
    fn the_text_marker_and_the_selection_work_on_an_inserted_task() {
        let pdf = std::sync::Arc::new(
            include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec(),
        );
        let clip =
            kritzel_core::pdf::clip_page_choice(pdf, 0, [0.0, 0.0, 1.0, 1.0], false).unwrap();
        // A solution notebook without any PDF of its own.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "l", "title": "Lösung",
            "pages": [{"id": "p1", "w": 595.0, "h": 842.0, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.insert("p1".into(), Default::default());
        let mut ed = Editor::new(file, None);
        assert!(!ed.has_pdf_pages());
        ed.insert_task_clip(&clip, 300.0, "aufgabe").unwrap();
        assert!(ed.has_pdf_pages(), "the task brings its text along");
        // First line of the task text, in page points.
        ed.toggle_pdf_text_mode();
        let Element::Image(image) = ed.elements()[0].clone() else {
            panic!("task image");
        };
        let at = (image.x + image.w / 2.0, image.y + image.h / 2.0);
        assert!(ed.begin_pdf_text(at.0 as f32, at.1 as f32));
        let glyphs = ed.pdf_text.as_ref().unwrap().text.glyphs.clone();
        assert!(!glyphs.is_empty(), "text of the task");
        ed.pdf_text = None;
        ed.toggle_pdf_text_mode();
        let center = |b: Bounds| ((b.l + b.r) / 2.0, (b.t + b.b) / 2.0);
        assert!(glyphs.iter().all(|g| {
            let (x, y) = center(g.bounds);
            x >= image.x - 1.0
                && x <= image.x + image.w + 1.0
                && y >= image.y - 1.0
                && y <= image.y + image.h + 1.0
        }));
        let first = center(glyphs[0].bounds);
        let last = glyphs
            .iter()
            .map(|g| center(g.bounds))
            .rfind(|c| (c.1 - first.1).abs() < 2.0)
            .unwrap();
        // The marker with "PDF-Text markieren" highlights the line.
        ed.set_marker_pdf_text(true);
        assert!(ed.try_mark_pdf_text(&marker_stroke(first, last)));
        assert_eq!(highlights(&ed).len(), 1);
        // A long press selects a word of the task text.
        assert!(ed.begin_pdf_text_hold(first.0, first.1));
        assert!(ed.pdf_text.as_ref().unwrap().selection.is_some());
    }

    #[test]
    fn the_mark_button_highlights_the_selection_in_the_marker_color() {
        let (mut ed, first, last) = first_line();
        ed.hl_color = 0xFF66_E07A;
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(first.0 as f32 - 0.5, first.1 as f32));
        ed.finish_pdf_text(last.0 as f32 + 0.5, last.1 as f32)
            .expect("tool active")
            .expect("text selected");
        ed.mark_pdf_selection();
        let lines = highlights(&ed);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].c, 0xFF66_E07A_u32 as i32 as i64);
        assert!(
            ed.pdf_text.is_none(),
            "the selection is replaced by the highlight"
        );
        ed.do_undo();
        assert!(highlights(&ed).is_empty());
    }

    /// Synthetic one-page PDF (A4, Helvetica) for the example notebook: instructions, lines to highlight and to
    /// comment, and a line whose words are spaced only by position (no space characters), as LaTeX writes them.
    fn highlight_sample_pdf() -> Vec<u8> {
        let content = [
            "BT /F1 22 Tf 60 770 Td (PDF-Text markieren) Tj ET",
            "BT /F1 12 Tf 60 735 Td (1. Textmarker mit dem Schalter \"PDF-Text markieren, wenn vorhanden\":) Tj ET",
            "BT /F1 14 Tf 60 705 Td (Diese Zeile wurde mit dem Textmarker markiert.) Tj ET",
            "BT /F1 12 Tf 60 665 Td (2. Text mit PDF-Text markieren auswaehlen, dann \"Markieren\":) Tj ET",
            "BT /F1 14 Tf 60 635 Td (Diese Zeile wurde ueber den Knopf Markieren hervorgehoben.) Tj ET",
            "BT /F1 12 Tf 60 595 Td (3. Text auswaehlen, dann \"Kommentieren\":) Tj ET",
            "BT /F1 14 Tf 60 565 Td (Zu dieser Zeile gibt es einen Kommentar.) Tj ET",
            "BT /F1 12 Tf 60 525 Td (4. Zum Ausprobieren: markieren, hervorheben, kommentieren, kopieren.) Tj ET",
            "BT /F1 14 Tf 60 495 Td [(Diese) -300 (Woerter) -300 (stehen) -300 (ohne) -300 (Leerzeichen,) -300 (nur) -300 (mit) -300 (Abstand.)] TJ ET",
            "BT /F1 14 Tf 60 470 Td (Beim Kopieren kommen die Abstaende trotzdem als Leerzeichen mit.) Tj ET",
            "BT /F1 14 Tf 60 420 Td (Platz zum Ueben: Ein Textmarker rastet auf ganze Zeilen ein.) Tj ET",
            "BT /F1 14 Tf 60 395 Td (Er darf etwas vor dem ersten Buchstaben beginnen.) Tj ET",
        ]
        .join("\n");
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_string(),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![];
        for (i, o) in objs.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for off in offsets {
            pdf.extend(format!("{off:010} 00000 n \n").bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    /// Example `claude/beispiele/pdf-markieren/`: `cargo test -p kritzel-desktop --lib example_notebook_pdf_highlight
    /// -- --ignored`.
    #[test]
    #[ignore]
    fn example_notebook_pdf_highlight() {
        let bytes = highlight_sample_pdf();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook(
                "beispiel-pdf-markieren".into(),
                "Beispiel PDF markieren".into(),
                1_764_500_000_000,
                bytes.clone(),
            )
            .unwrap(),
            None,
        );
        let page = ed.page_ref().clone();
        let text = ed.placed_pdf_text(page.w / 2.0, page.h / 2.0).unwrap();
        // First and last character center of a line, found by its text.
        let line = |needle: &str| {
            let at = text
                .text
                .find(needle)
                .unwrap_or_else(|| panic!("{needle} in the PDF"));
            let end = at + needle.len();
            let glyphs: Vec<Bounds> = text
                .glyphs
                .iter()
                .filter(|g| g.range.start >= at && g.range.end <= end)
                .map(|g| g.bounds)
                .collect();
            let center = |b: &Bounds| ((b.l + b.r) / 2.0, (b.t + b.b) / 2.0);
            (center(&glyphs[0]), center(glyphs.last().unwrap()))
        };
        // 1. The marker (yellow), started a little before the text.
        ed.set_marker_pdf_text(true);
        let (a, b) = line("Diese Zeile wurde mit dem Textmarker markiert.");
        assert!(ed.try_mark_pdf_text(&marker_stroke((a.0 - 6.0, a.1), b)));
        // 2. Selected text and "Markieren" in green.
        let (a, b) = line("Diese Zeile wurde ueber den Knopf Markieren hervorgehoben.");
        ed.hl_color = 0xFF66_E07A;
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(a.0 as f32 - 2.0, a.1 as f32));
        ed.finish_pdf_text(b.0 as f32 + 2.0, b.1 as f32)
            .expect("tool active")
            .expect("text selected");
        ed.mark_pdf_selection();
        ed.toggle_pdf_text_mode();
        // 3. A comment anchored to a line.
        let (a, b) = line("Zu dieser Zeile gibt es einen Kommentar.");
        let selection = text
            .select((a.0 - 2.0, a.1), (b.0 + 2.0, b.1), 4.0)
            .unwrap();
        let r = text
            .rects_of(selection)
            .iter()
            .map(|b| [b.l, b.t, b.r, b.b])
            .collect();
        let mut comment = kritzel_core::comments::new_anchored(
            ed.elements(),
            "beispiel-kommentar".into(),
            kritzel_core::comments::Anchor::Area { r },
            Some([page.w, page.h]),
            0xFF42_85F4_u32 as i32 as i64,
        )
        .unwrap();
        comment.text =
            Some("Kommentar zu markiertem PDF-Text: Text auswählen, dann \"Kommentieren\".".into());
        ed.append_element(Element::Comment(comment));
        // The copied text of the spaced line has its spaces.
        let spaced = text
            .text
            .contains("Diese Woerter stehen ohne Leerzeichen, nur mit Abstand.");
        assert!(spaced, "word gaps become spaces: {}", text.text);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/pdf-markieren");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Beispiel PDF zum Markieren.pdf"), &bytes).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel PDF markieren.kritzel")).unwrap();
        let back =
            KritzelFile::read(&std::fs::read(dir.join("Beispiel PDF markieren.kritzel")).unwrap())
                .unwrap();
        let elements = &back.pages[&page.id].elements;
        let marks = elements
            .iter()
            .filter(|e| matches!(e, Element::Stroke(s) if s.pen == "HIGHLIGHTER"))
            .count();
        assert_eq!(marks, 2, "one highlighted line each");
        assert_eq!(
            elements
                .iter()
                .filter(|e| matches!(e, Element::Comment(_)))
                .count(),
            1
        );
        // Picture for checking: target/onenote-qa/beispiel-pdf-markieren.png.
        use crate::qa_render;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::Theme::LIGHT.apply(&ctx);
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..10 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1280.0, 900.0, i), |ui| {
                ed.editor_ui(
                    ui,
                    &crate::theme::Theme::LIGHT,
                    &mut icons,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            1280.0,
            900.0,
            "beispiel-pdf-markieren",
        );
    }

    #[test]
    fn the_mouse_selects_pdf_text_with_a_pen_but_draws_next_to_the_text() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        ed.toggle_pdf_text_mode();
        assert!(ed.begin_pdf_text(0.0, 0.0));
        let glyphs = ed.pdf_text.as_ref().unwrap().text.glyphs.clone();
        ed.toggle_pdf_text_mode();
        ed.pdf_text = None;
        ed.tool = Tool::Pen("BALLPOINT");
        let center = |b: Bounds| (((b.l + b.r) / 2.0) as f32, ((b.t + b.b) / 2.0) as f32);
        let (first, last) = (
            center(glyphs[0].bounds),
            center(glyphs[glyphs.len() - 1].bounds),
        );
        // Mouse on the text: selection instead of ink, no tool switch needed.
        assert!(ed.begin_pdf_text_mouse(first.0, first.1));
        assert!(ed.pdf_text_mode, "temporär im Markiermodus");
        let copied = ed
            .finish_pdf_text(last.0, last.1)
            .expect("Markierung")
            .expect("Text kopiert");
        assert!(!copied.is_empty());
        assert!(!ed.pdf_text_mode, "danach wieder der Stift");
        assert!(matches!(ed.tool, Tool::Pen(_)));
        // A click on the text without dragging selects nothing and says nothing.
        ed.pdf_text = None;
        ed.pending_toast = None;
        assert!(ed.begin_pdf_text_mouse(first.0, first.1));
        assert_eq!(ed.finish_pdf_text(first.0, first.1), Some(None));
        assert!(ed.pdf_text.is_none() && ed.pending_toast.is_none());
        // Next to the text the mouse draws as before.
        let page = ed.page_ref().clone();
        let empty = (page.w as f32 - 3.0, page.h as f32 - 3.0);
        assert!(!ed.begin_pdf_text_mouse(empty.0, empty.1));
        assert!(ed.pdf_text.is_none() && !ed.pdf_text_mode);
    }

    /// Visual check: selected PDF text. `cargo test -p kritzel-desktop --lib pdf_text_snapshot -- --ignored`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn pdf_text_snapshot() {
        use crate::qa_render;
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        ed.toggle_pdf_text_mode();
        ed.pending_toast = None;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::Theme::LIGHT.apply(&ctx);
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..12 {
            if i == 6 {
                // The first line highlighted with the marker (snapping to the text), then a selection with its
                // "Kommentieren", "Markieren" and "Kopieren" buttons.
                assert!(ed.begin_pdf_text(0.0, 0.0));
                let glyphs = ed.pdf_text.as_ref().unwrap().text.glyphs.clone();
                ed.pdf_text = None;
                let center = |b: Bounds| ((b.l + b.r) / 2.0, (b.t + b.b) / 2.0);
                let first = center(glyphs[0].bounds);
                let last = glyphs
                    .iter()
                    .map(|g| center(g.bounds))
                    .rfind(|c| (c.1 - first.1).abs() < 2.0)
                    .unwrap();
                ed.set_marker_pdf_text(true);
                assert!(ed.try_mark_pdf_text(&marker_stroke(first, last)));
                ed.pending_toast = None;
                assert!(ed.begin_pdf_text(0.0, 0.0));
                let glyphs = &ed.pdf_text.as_ref().unwrap().text.glyphs;
                let c = |b: Bounds| (((b.l + b.r) / 2.0) as f32, ((b.t + b.b) / 2.0) as f32);
                let (a, b) = (c(glyphs[2].bounds), c(glyphs[glyphs.len() * 2 / 3].bounds));
                ed.begin_pdf_text(a.0, a.1);
                let _ = ed.finish_pdf_text(b.0, b.1);
            }
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1408.0, 860.0, i), |ui| {
                ed.editor_ui(
                    ui,
                    &crate::theme::Theme::LIGHT,
                    &mut icons,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        qa_render::save(&ctx, output.unwrap(), 1408.0, 860.0, "pdf-text-markiert");
    }

    /// PDF image with a transparent background: unchanged over white, over a marker black stays black.
    #[test]
    fn white_becomes_transparent_and_composites_back_exactly_over_white() {
        let colors: [[u8; 3]; 7] = [
            [255, 255, 255],
            [0, 0, 0],
            [128, 128, 128],
            [255, 0, 0],
            [200, 220, 240],
            [13, 97, 251],
            [254, 255, 255],
        ];
        let mut rgba: Vec<u8> = colors
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect();
        crate::editor::media::white_to_alpha(&mut rgba);
        for (px, original) in rgba.as_chunks::<4>().0.iter().zip(colors) {
            let a = f32::from(px[3]) / 255.0;
            for k in 0..3 {
                let over_white = f32::from(px[k]) * a + 255.0 * (1.0 - a);
                assert!(
                    (over_white - f32::from(original[k])).abs() <= 1.5,
                    "{original:?} -> {px:?}"
                );
            }
        }
        assert_eq!(&rgba[..4], [0, 0, 0, 0], "Weiss ist ganz durchsichtig");
        assert_eq!(&rgba[4..8], [0, 0, 0, 255], "Schwarz bleibt deckend");
    }

    /// Highlighters lie below the ink, unless they were placed on an image (there they would otherwise stay invisible).
    #[test]
    fn markers_go_under_the_ink_unless_they_sit_on_an_earlier_image() {
        use crate::editor::paint::UnderInk;
        let elements: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"s","id":"m0","pen":"HIGHLIGHTER","c":-256,"w":14,"p":[10,10,0.5,90,10,0.5]},
            {"t":"s","id":"p","pen":"BALLPOINT","c":-1,"w":2,"p":[10,10,0.5,90,10,0.5]},
            {"t":"i","id":"img","file":"a.png","x":100,"y":100,"w":200,"h":100},
            {"t":"s","id":"m1","pen":"HIGHLIGHTER","c":-256,"w":14,"p":[120,150,0.5,250,150,0.5]},
            {"t":"s","id":"m2","pen":"HIGHLIGHTER","c":-256,"w":14,"p":[10,400,0.5,90,400,0.5]},
            {"t":"f","id":"f","k":"RECT","pen":"HIGHLIGHTER","c":-256,"w":14,"p":[400,10,480,60]}
        ]))
        .unwrap();
        let mut under = UnderInk::default();
        let result: Vec<bool> = elements.iter().map(|e| under.is_under(e)).collect();
        assert_eq!(result, [true, false, false, false, true, true]);
    }

    /// Visual check (user request, 2026-11-16): highlighter lies behind PDF text and pen strokes.
    /// `cargo test -p kritzel-desktop --lib marker_behind_text_snapshot -- --ignored --test-threads=1`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn marker_behind_text_snapshot() {
        use crate::qa_render;
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        ed.one_note_layout = true;
        let page = ed.page_ref().clone();
        let (w, h) = (page.w, page.h);
        let stroke = |id: &str, pen: &str, color: u32, width: f64, p: Vec<f64>| {
            Element::Stroke(kritzel_core::model::Stroke {
                id: id.into(),
                pen: pen.into(),
                c: i64::from(color as i32),
                w: width,
                p,
                d: None,
                extra: Default::default(),
            })
        };
        let band = |id: &str, color: u32, y: f64| {
            let p = vec![w * 0.05, y, 0.5, w * 0.5, y, 0.5, w * 0.95, y, 0.5];
            stroke(id, "HIGHLIGHTER", color, h * 0.05, p)
        };
        let cross = |id: &str, pen: &str, color: u32, from: f64, to: f64| {
            let p = vec![
                w * from,
                h * 0.05,
                0.5,
                w * 0.5,
                h * 0.5,
                0.5,
                w * to,
                h * 0.95,
                0.5,
            ];
            stroke(id, pen, color, h * 0.006, p)
        };
        // First a pen stroke, then a marker over it (the pen stays in front), then another pen stroke.
        let elements = vec![
            cross("pen1", "BALLPOINT", 0xffd3_2f2f, 0.1, 0.9),
            band("m1", 0xffff_e600, h * 0.12),
            band("m2", 0xff66_e07a, h * 0.3),
            band("m3", 0xffff_e600, h * 0.5),
            band("m4", 0xff66_e07a, h * 0.75),
            cross("pen2", "FOUNTAIN", 0xff15_65c0, 0.9, 0.1),
        ];
        ed.file.pages.entry(page.id.clone()).or_default().elements = elements;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::Theme::LIGHT.apply(&ctx);
        let mut icons = Icons::default();
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..14 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1408.0, 864.0, i), |ui| {
                ed.editor_ui(
                    ui,
                    &crate::theme::Theme::LIGHT,
                    &mut icons,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            1408.0,
            864.0,
            "marker-hinter-schrift",
        );
    }

    /// Sharp PDF clip only when idle: while the pen is near (hovering or writing), nothing is rendered
    /// and the large texture is not uploaded (that redrew the whole window, right between two strokes). Once the
    /// pen is away, the clip arrives.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_sharp_pdf_region_waits_until_the_pen_is_away() {
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        let ctx = egui::Context::default();
        let run = |ed: &mut Editor, frame: u32, near: bool| {
            ed.fit_pending = false;
            ed.zoom = 14.0;
            ed.offset = vec2(-400.0, -600.0);
            let mut out = ctx.run_ui(crate::qa_render::input(960.0, 576.0, frame), |ui| {
                ed.canvas(
                    ui,
                    &crate::theme::Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near,
                    },
                    false,
                    true,
                );
            });
            out.textures_delta.clear();
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        // The pen hovers over the page for a good second: nothing.
        for frame in 0..40 {
            run(&mut ed, frame, true);
        }
        assert!(
            ed.media_details_empty(),
            "kein Ausschnitt, solange der Stift nah ist"
        );
        // Pen away: after the idle time, rendering and putting in place happen.
        let mut frame = 40;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while ed.media_details_empty() && std::time::Instant::now() < deadline {
            run(&mut ed, frame, false);
            frame += 1;
        }
        assert!(
            !ed.media_details_empty(),
            "scharfer Ausschnitt nach der Ruhe"
        );
    }

    /// Visual check of sharp PDF text when zooming in: before (base image only) and after (clip).
    /// `cargo test -p kritzel-desktop --lib pdf_zoom_snapshot -- --ignored`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn pdf_zoom_snapshot() {
        use crate::qa_render;
        let bytes = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec();
        let mut ed = Editor::new(
            kritzel_core::assets::pdf_notebook("d".into(), "PDF".into(), 0, bytes).unwrap(),
            None,
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::Theme::LIGHT.apply(&ctx);
        let mut output: Option<egui::FullOutput> = None;
        for frame in 0..40u32 {
            ed.fit_pending = false;
            ed.zoom = 14.0;
            ed.offset = vec2(-400.0, -600.0);
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(960.0, 576.0, frame), |ui| {
                ed.canvas(
                    ui,
                    &crate::theme::Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                    true,
                );
            }));
            if frame == 3 {
                qa_render::save(
                    &ctx,
                    output.take().unwrap(),
                    960.0,
                    576.0,
                    "pdf-zoom-vorher",
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        assert!(
            !ed.media_details_empty(),
            "scharfer Ausschnitt wurde gerendert"
        );
        qa_render::save(&ctx, output.unwrap(), 960.0, 576.0, "pdf-zoom-nachher");
    }
}
