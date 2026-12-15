//! Comments consist of a marker and an embedded small note sheet. An open comment is a sheet next to its marker
//! (since 2026-11-23 no dialog): the main toolbar's pens write on it, its size and background can be changed.
use super::*;
use kritzel_core::{comments, model::Comment};

pub(super) struct CommentDraft {
    page: String,
    original: Option<Comment>,
    marker: Comment,
    text: String,
    color: Color32,
    ink: Box<Editor>,
    /// Zoom of the writing sheet (user wish 2026-12-12): 1 = the whole sheet fills its box (100 %), up to
    /// [`SHEET_MAX_ZOOM`]. Pinch or Ctrl + wheel on the sheet zoom it, the badge at the bottom right goes back.
    zoom: f32,
    /// Top left page point shown in the box while zoomed.
    pan: Vec2,
    /// Size of the box in page points at 100 % while zoomed; `None` at 100 %, then the box is the sheet's `size`.
    /// Resizing a zoomed sheet changes the box (more of the sheet shows); the sheet itself only grows where the view
    /// would pass its right or bottom edge. Back at 100 % the box takes the sheet's size again.
    view: Option<[f64; 2]>,
    /// Screen rectangle of the sheet window in the last frame: a pinch there zooms the sheet, not the page.
    sheet_rect: Option<Rect>,
    /// The toolbar's tool and pen last handed to the sheet: handed over again only when they change, so a tool held
    /// with the pen button stays on the sheet until it is released.
    seen_tool: Option<(Tool, kritzel_core::pen_presets::Preset)>,
    /// The clip mode last seen on the page and the sheet: whichever changes it (pen button, ribbon, the sheet's menu)
    /// sets it for both, so a frame can be drawn on the sheet or on the page behind.
    seen_clip: super::quick_clip::ClipMode,
    /// The marker was on screen since opening: once the page is scrolled so that it is gone, the comment closes.
    marker_seen: bool,
    /// Size of the writing sheet in page points (`comments::sheet_size`), changed with the handle.
    size: [f64; 2],
    /// Number of this opening: the sheet starts next to its marker each time and can then be dragged anywhere.
    opening: u64,
    /// New comment: the text field takes the keyboard at once (desktop).
    focus_text: bool,
    /// Name field in the color menu and the color it belongs to.
    name_edit: String,
    name_for: Option<Color32>,
    /// The comment highlights PDF text: it is shown as a selection with handles while the sheet is open, and
    /// dragging them changes the highlighted text (user report 2026-11-23).
    anchor_text: bool,
    /// Ticked off ("Erledigt").
    done: bool,
}

// Screen rectangles of the sheet's controls in the last frame (tests click them like a user).
#[cfg(test)]
thread_local! {
    pub(super) static PROBE: std::cell::RefCell<HashMap<String, Rect>> = Default::default();
}

#[inline]
fn probe(_name: impl FnOnce() -> String, _rect: Rect) {
    #[cfg(test)]
    PROBE.with(|p| p.borrow_mut().insert(_name(), _rect));
}

/// Removes a plain Enter press (no Shift, Ctrl, Alt) from this frame's input; `true` if there was one.
fn take_plain_enter(input: &mut egui::InputState) -> bool {
    let before = input.events.len();
    input.events.retain(|e| {
        !matches!(
            e,
            egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                if !modifiers.shift && !modifiers.ctrl && !modifiers.alt && !modifiers.command
        )
    });
    input.events.len() != before
}

/// Highest zoom of a comment's writing sheet, relative to the sheet filling its box.
pub(super) const SHEET_MAX_ZOOM: f32 = 8.0;

impl CommentDraft {
    /// Size of the sheet's box in page points at 100 %: the sheet itself, or while zoomed the box chosen with the
    /// handle.
    fn box_size(&self) -> [f64; 2] {
        self.view.unwrap_or(self.size)
    }

    /// Screen rectangle of the open sheet window (last frame).
    pub(super) fn sheet_rect(&self) -> Option<Rect> {
        self.sheet_rect
    }

    /// The sheet window or one of its bars lies at this screen point (a press there is not for the page behind).
    pub(super) fn covers(&self, pos: Pos2) -> bool {
        self.sheet_rect.is_some_and(|r| r.contains(pos))
            || self.ink.sel_bar.is_some_and(|r| r.contains(pos))
            || self
                .ink
                .text_edit
                .as_ref()
                .and_then(|d| d.toolbar_rect)
                .is_some_and(|r| r.contains(pos))
    }

    /// The page behind may be panned: the sheet shows no dialog or menu of its own.
    pub(super) fn allows_page_panning(&self) -> bool {
        !self.ink.media.has_dialog()
            && self.ink.pointer.menu.is_none()
            && self.ink.size_dialog.is_none()
            && self.ink.geometry_dialog.is_none()
    }

    /// Id of the open comment (tests).
    #[cfg(test)]
    pub(super) fn marker_id(&self) -> &str {
        &self.marker.id
    }

    #[cfg(test)]
    pub(super) fn set_done_for_test(&mut self, done: bool) {
        self.done = done;
    }
}

/// The page's clipboard state, lent to the open comment's sheet while it handles keys and its selection bar (a few
/// moves, no copies).
struct SharedClipboard {
    clipboard: Option<kritzel_core::clipboard::Clipboard>,
    clipboard_id: String,
    clipboard_plain: Option<String>,
    clipboard_image: Option<[usize; 2]>,
    os_copy_pending: bool,
    internal_clip_stamp: Option<Option<i64>>,
    paste_wait: Option<super::clipboard::PasteWait>,
}

impl SharedClipboard {
    fn take(ed: &mut Editor) -> Self {
        Self {
            clipboard: ed.clipboard.take(),
            clipboard_id: std::mem::take(&mut ed.clipboard_id),
            clipboard_plain: ed.clipboard_plain.take(),
            clipboard_image: ed.clipboard_image.take(),
            os_copy_pending: std::mem::take(&mut ed.os_copy_pending),
            internal_clip_stamp: ed.internal_clip_stamp.take(),
            paste_wait: ed.paste_wait.take(),
        }
    }

    fn put(self, ed: &mut Editor) {
        ed.clipboard = self.clipboard;
        ed.clipboard_id = self.clipboard_id;
        ed.clipboard_plain = self.clipboard_plain;
        ed.clipboard_image = self.clipboard_image;
        ed.os_copy_pending = self.os_copy_pending;
        ed.internal_clip_stamp = self.internal_clip_stamp;
        ed.paste_wait = self.paste_wait;
    }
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
    /// Anchored comment (badge or highlight): a tap opens it, it cannot be dragged away from its text.
    fixed: bool,
}

/// Id of the floating sheet of one opening of a comment (its dragged position lives in egui's memory).
fn comment_sheet_id(notebook: &str, opening: u64) -> egui::Id {
    egui::Id::unique(("comment_sheet", notebook, opening))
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
}

impl Editor {
    /// Color names from the settings (called every frame; copies only when they changed elsewhere).
    pub fn sync_color_names(&mut self, names: &comments::ColorNames) {
        if !self.color_names_changed && self.color_names != *names {
            self.color_names.clone_from(names);
        }
        if let Some(right) = &mut self.split.editor {
            right.sync_color_names(names);
        }
    }

    /// New color names to store in the settings: only once the sheet is closed, not on every key in the name field.
    pub fn take_color_names(&mut self) -> Option<comments::ColorNames> {
        if let Some(names) = self
            .split
            .editor
            .as_mut()
            .and_then(|r| r.take_color_names())
        {
            return Some(names);
        }
        (self.color_names_changed && self.comment.is_none()).then(|| {
            self.color_names_changed = false;
            self.color_names.clone()
        })
    }

    /// Name a comment color (empty removes the name).
    pub(super) fn name_comment_color(&mut self, rgb: u32, name: &str) {
        if comments::set_color_name(&mut self.color_names, rgb, name) {
            self.color_names_changed = true;
        }
    }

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
    pub(super) fn add_anchored_comment(&mut self, anchor: comments::Anchor) {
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
        // Already commented (the highlighted words, or the box without a highlight): open that comment instead of a
        // second one. That is how a text box's comment is reached besides its badge.
        if let Some(box_id) = draft.existing.as_ref().map(|t| t.id.clone()) {
            let existing = self.elements().iter().find_map(|e| match e {
                Element::Comment(c) => {
                    let hit = match (comments::anchor(c), marking) {
                        (Some(comments::Anchor::Text { id, from, to, .. }), Some((a, b))) => {
                            id == box_id && from < a.max(b) && a.min(b) < to
                        }
                        (Some(comments::Anchor::Text { id, .. }), None) => id == box_id,
                        (Some(comments::Anchor::Elements { ids }), None) => ids == [box_id.clone()],
                        _ => false,
                    };
                    hit.then(|| c.clone())
                }
                _ => None,
            });
            if let Some(marker) = existing {
                self.finish_text();
                self.open_comment(marker, true);
                return;
            }
        }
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
        let slop = if s.src == Source::Stift {
            0.0
        } else {
            self.comment_hit_slop()
        };
        let scale = self.comment_marker_page_scale();
        let (x, y) = (x as f64, y as f64);
        let elements = self.elements();
        // The pen writes over highlighted text; only the badge itself opens the comment with it.
        let marker = comments::hit(elements, x, y, scale, slop).or_else(|| {
            (s.src != Source::Stift)
                .then(|| comments::hit_area(elements, x, y, 0.0))
                .flatten()
        });
        let Some(marker) = marker else {
            return false;
        };
        let (_, fixed) = comments::badge_point(marker, elements);
        self.comment_drag = Some(CommentDrag {
            id: marker.id.clone(),
            offset: (marker.x - x, marker.y - y),
            start: s.pos,
            at: (marker.x, marker.y),
            moved: false,
            src: s.src,
            fixed,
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
        if drag.moved && !drag.fixed {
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
        // An anchored comment stays at its text: dragging it does nothing.
        if drag.fixed {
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
        let Some(drag) = self.comment_drag.as_ref().filter(|d| d.moved && !d.fixed) else {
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
            // A new comment is not on the page until its sheet closes: its highlight shows already while it is open.
            let open_marks: Vec<(kritzel_core::geom::Bounds, Color32)> = match &self.comment {
                Some(draft) if draft.original.is_none() && draft.page == id => {
                    comments::anchor_rects(&draft.marker, elements)
                        .into_iter()
                        .map(|b| (b, draft.color))
                        .collect()
                }
                _ => Vec::new(),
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
                let badges: Vec<(Comment, [f64; 2], bool)> = elements
                    .iter()
                    .filter_map(|e| match e {
                        Element::Comment(c) if comments::anchor(c).is_some() => {
                            let (point, anchored) = comments::badge_point(c, elements);
                            Some((c.clone(), point, anchored))
                        }
                        _ => None,
                    })
                    .collect();
                let marks: Vec<CommentMark> = elements
                    .iter()
                    .filter_map(|e| match e {
                        Element::Comment(c) => Some(c),
                        _ => None,
                    })
                    .flat_map(|c| {
                        // A ticked-off comment's highlight fades.
                        let color = if comments::is_done(c) {
                            render::comment_color(c).gamma_multiply(0.5)
                        } else {
                            render::comment_color(c)
                        };
                        // The text box the highlight sits on (its words, or the box alone as the selection).
                        let follows = match comments::anchor(c) {
                            Some(comments::Anchor::Text { id, .. }) => Some(id),
                            Some(comments::Anchor::Elements { ids }) if ids.len() == 1 => {
                                ids.into_iter().next()
                            }
                            _ => None,
                        };
                        let id = c.id.clone();
                        comments::anchor_rects(c, elements)
                            .into_iter()
                            .map(move |b| (b, color, follows.clone(), id.clone()))
                    })
                    .collect();
                self.comment_anchor_cache.insert(id.clone(), (key, marks));
                self.comment_badge_cache.insert(id.clone(), badges);
            }
            let Some((_, marks)) = self.comment_anchor_cache.get(&id) else {
                continue;
            };
            // A text box being edited or moved: its highlights move with it right away, not only after "Fertig"
            // (user report 2026-11-30).
            let moved = self.text_edit.as_ref().and_then(|draft| {
                let old = draft.existing.as_ref()?;
                (draft.page_id == id)
                    .then(|| (old.id.clone(), draft.value.x - old.x, draft.value.y - old.y))
            });
            let mark = |b: kritzel_core::geom::Bounds, color: Color32| {
                let r = Rect::from_two_pos(
                    page_view.to_screen(b.l as f32, b.t as f32),
                    page_view.to_screen(b.r as f32, b.b as f32),
                );
                painter.rect_filled(r, CornerRadius::same(3), color.gamma_multiply(0.28));
                painter.line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1.5, color.gamma_multiply(0.85)),
                );
            };
            // Comments on words of the box being edited: their areas as the box is now (they follow inserted lines
            // right away, `TextEdit::follow_anchors`).
            let live = |comment: &str| {
                let draft = self.text_edit.as_ref().filter(|d| d.page_id == id)?;
                let anchor = draft.anchors.iter().find(|a| a.comment == comment)?;
                let (x, y) = (draft.value.x, draft.value.y);
                Some(
                    anchor
                        .r
                        .iter()
                        .map(|[l, t, r, b]| kritzel_core::geom::Bounds {
                            l: l + x,
                            t: t + y,
                            r: r + x,
                            b: b + y,
                        })
                        .collect::<Vec<_>>(),
                )
            };
            let mut drawn_live: Vec<&str> = Vec::new();
            for (b, color, follows, comment) in marks {
                if let Some(areas) = live(comment) {
                    if !drawn_live.contains(&comment.as_str()) {
                        drawn_live.push(comment);
                        for area in areas {
                            mark(area, *color);
                        }
                    }
                    continue;
                }
                let b = match (&moved, follows) {
                    (Some((box_id, dx, dy)), Some(f)) if f == box_id => {
                        kritzel_core::geom::Bounds {
                            l: b.l + dx,
                            t: b.t + dy,
                            r: b.r + dx,
                            b: b.b + dy,
                        }
                    }
                    _ => *b,
                };
                mark(b, *color);
            }
            for (b, color) in open_marks {
                mark(b, color);
            }
            // Numbers of anchored comments at the end of their highlight (a smaller, fixed badge); without their
            // content the free marker at its place (`comments::badge_point`).
            for (c, [x, y], anchored) in self.comment_badge_cache.get(&id).into_iter().flatten() {
                let radius = if *anchored {
                    comments::BADGE_RADIUS
                } else {
                    comments::MARKER_RADIUS
                };
                // The badge of a comment on the box being moved moves with it (the anchor is read only then); on
                // words of the box being edited it sits at the end of their area as it is now.
                let first = live(&c.id).and_then(|areas| areas.into_iter().next());
                let (x, y) = match (&moved, first) {
                    (_, Some(b)) => (b.r, b.t),
                    (Some((box_id, dx, dy)), None)
                        if *anchored
                            && match comments::anchor(c) {
                                Some(comments::Anchor::Text { id, .. }) => id == *box_id,
                                Some(comments::Anchor::Elements { ids }) => ids == [box_id.clone()],
                                _ => false,
                            } =>
                    {
                        (x + dx, y + dy)
                    }
                    _ => (*x, *y),
                };
                painter.add(render::comment_marker(
                    c,
                    self.comment_number(index, c),
                    page_view.to_screen(x as f32, y as f32),
                    radius as f32,
                    page_view.zoom,
                    painter,
                ));
            }
        }
    }

    /// Extra hit radius for the marker (page points): it is drawn smaller than `MARKER_RADIUS`,
    /// plus 6 screen points of slack for the finger.
    fn comment_hit_slop(&self) -> f64 {
        6.0 / self.zoom.max(0.01) as f64
    }

    /// Size of the drawn marker in page points relative to its nominal radius (`render::comment_marker_scale`:
    /// markers do not grow when zooming in).
    fn comment_marker_page_scale(&self) -> f64 {
        render::comment_marker_scale(self.zoom) as f64 / self.zoom.max(0.01) as f64
    }

    /// Writing sheet in the comment: zoom between `locked_view` (the sheet fills its box, 100 %) and
    /// [`SHEET_MAX_ZOOM`] times that (user wish 2026-12-12), and the sheet always covers its box (no desk around it).
    /// The comment window sets `locked_view` (`comment_ui`); a few comparisons per frame.
    pub(super) fn enforce_locked_view(&mut self, rect: Rect) {
        if !self.view_locked {
            return;
        }
        let Some(base) = self.locked_view else {
            return;
        };
        self.zoom = self.zoom.clamp(base, base * SHEET_MAX_ZOOM);
        let page = self.page_ref();
        let (w, h) = (page.w as f32 * self.zoom, page.h as f32 * self.zoom);
        self.offset.x = self.offset.x.clamp((rect.width() - w).min(0.0), 0.0);
        self.offset.y = self.offset.y.clamp((rect.height() - h).min(0.0), 0.0);
    }

    pub(super) fn open_comment_at(&mut self, x: f64, y: f64) -> bool {
        if !self.show_comments || self.comment.is_some() {
            return false;
        }
        let elements = self.elements();
        let Some(marker) = comments::hit(
            elements,
            x,
            y,
            self.comment_marker_page_scale(),
            self.comment_hit_slop(),
        )
        .or_else(|| comments::hit_area(elements, x, y, 0.0))
        .cloned() else {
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
        let mut meta = kritzel_core::DocMeta {
            id: format!("{}-{}", self.file.meta.id, marker.id),
            title: "Kommentar".into(),
            folder: String::new(),
            created: 0,
            modified: 0,
            sources: Vec::new(),
            pages: vec![PageRef {
                id: page.into(),
                w: comments::sheet_size(&marker)[0],
                h: comments::sheet_size(&marker)[1],
                tpl: comments::sheet_template(&marker).into(),
                endless: None,
                extra: Default::default(),
            }],
            extra: Default::default(),
        };
        // Template, spacing and paper color as chosen in the page background dialog.
        comments::sheet_background_to_page(&marker, &mut meta.pages[0]);
        let mut file = KritzelFile::new(meta);
        if let Some(page) = file.pages.get_mut(page) {
            page.elements = marker.ink.clone().unwrap_or_default();
        }
        // Images on the sheet (pasted, screen clip) keep their files in the notebook.
        for element in marker.ink.as_deref().unwrap_or_default() {
            if let Element::Image(image) = element {
                let name = format!("images/{}", image.file);
                if let Some(bytes) = self.file.entry(&name) {
                    file.set_entry(&name, bytes.to_vec());
                }
            }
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
        ink.double_tip = self.double_tip;
        ink.triple_tip = self.triple_tip;
        ink.tap_action.clone_from(&self.tap_action);
        ink.presets.clone_from(&self.presets);
        // The page's palettes and selection bar position, for the selection and text bars on the sheet.
        ink.palette.clone_from(&self.palette);
        ink.palette_index = self.palette_index;
        ink.hl_palette.clone_from(&self.hl_palette);
        ink.text_palette.clone_from(&self.text_palette);
        ink.palette_choices.clone_from(&self.palette_choices);
        ink.selection_bar_top = self.selection_bar_top;
        self.comment = Some(CommentDraft {
            page: self.page_ref().id.clone(),
            original: existing.then(|| marker.clone()),
            text: marker.text.clone().unwrap_or_default(),
            color: argb(marker.col.unwrap_or(comments::DEFAULT_COLOR) as u32),
            opening: {
                self.next_id += 1;
                self.next_id
            },
            // Not on the tablet: the on-screen keyboard would cover the sheet one wants to write on by hand.
            focus_text: !existing && !cfg!(target_os = "android"),
            name_edit: String::new(),
            name_for: None,
            anchor_text: false,
            done: comments::is_done(&marker),
            size: comments::sheet_size(&marker),
            marker,
            ink,
            zoom: 1.0,
            pan: Vec2::ZERO,
            view: None,
            sheet_rect: None,
            seen_tool: None,
            seen_clip: super::quick_clip::ClipMode::Off,
            marker_seen: false,
        });
        self.select_comment_anchor();
    }

    /// After opening: a comment on PDF text shows that text as an adjustable selection.
    fn select_comment_anchor(&mut self) {
        let Some(draft) = &self.comment else {
            return;
        };
        let Some(comments::Anchor::Area { r }) = comments::anchor(&draft.marker) else {
            return;
        };
        let (Some(first), Some(last)) = (r.first().copied(), r.last().copied()) else {
            return;
        };
        let from = (first[0] + 0.5, (first[1] + first[3]) / 2.0);
        let to = (last[2] - 0.5, (last[1] + last[3]) / 2.0);
        let selected = self.select_pdf_text_between(from, to);
        if let Some(draft) = &mut self.comment {
            draft.anchor_text = selected;
        }
    }

    /// A press on a handle of the open comment's highlighted text (it may start although the page is otherwise
    /// closed for input while the sheet is open).
    pub(super) fn comment_anchor_handle_at(&self, pos: Pos2, cx: &CanvasFrame) -> bool {
        if !self.comment.as_ref().is_some_and(|d| d.anchor_text) {
            return false;
        }
        let (x, y) = cx.view.to_page(pos);
        self.pdf_handle_near(x as f64, y as f64)
    }

    pub(super) fn finish_open_comment(&mut self) -> Result<(), String> {
        self.finish_comment(Finish::Save)
    }

    fn finish_comment(&mut self, action: Finish) -> Result<(), String> {
        let Some(mut draft) = self.comment.take() else {
            return Ok(());
        };
        // The highlighted text as adjusted with the handles.
        let anchor = if draft.anchor_text {
            self.take_pdf_text_rects()
        } else {
            Vec::new()
        };
        if action == Finish::Cancel {
            return Ok(());
        }
        if !anchor.is_empty() {
            let r = anchor.iter().map(|b| [b.l, b.t, b.r, b.b]).collect();
            comments::set_anchor(&mut draft.marker, Some(&comments::Anchor::Area { r }));
        }
        if self.page_ref().id != draft.page {
            return Err("Die Kommentarseite hat sich geändert.".into());
        }
        draft.ink.finish_pending_dot();
        draft.ink.finish_erase();
        draft.ink.finish_text();
        // Images added on the sheet: their files go into the notebook (names are unique ids).
        for (name, bytes) in &draft.ink.file.other {
            if name.starts_with("images/") && self.file.entry(name).is_none() {
                self.file.set_entry(name, bytes.clone());
            }
        }
        let ink = draft.ink.elements();
        if draft.marker.ink.as_deref().unwrap_or_default() != ink {
            draft.marker.ink = (!ink.is_empty()).then(|| ink.to_vec());
        }
        if draft.marker.text.as_deref().unwrap_or_default() != draft.text {
            draft.marker.text = (!draft.text.is_empty()).then_some(draft.text);
        }
        comments::set_sheet_size(&mut draft.marker, draft.size);
        if let Some(page) = draft.ink.file.meta.pages.first() {
            comments::set_sheet_background(&mut draft.marker, page);
        }
        comments::set_done(&mut draft.marker, draft.done);
        let [r, g, b, a] = draft.color.to_srgba_unmultiplied();
        let color = i32::from_be_bytes([a, r, g, b]);
        if draft.marker.col.unwrap_or(comments::DEFAULT_COLOR) as i32 != color {
            draft.marker.col = Some(color as i64);
        }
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
        Ok(())
    }

    /// The main toolbar's tools work on the open comment (user request 2026-11-23: no second pen menu): the current
    /// pen is taken over when it changes, and since 2026-12-12 every other tool too (lasso, text, shapes, hand,
    /// eraser, laser), so the sheet works like a small page. A few comparisons per frame, nothing that grows with
    /// the notebook.
    fn sync_comment_tools(&mut self) {
        let tool = self.tool;
        let clip = self.clip_mode;
        let preset = self.current_preset();
        let eraser = (
            self.eraser_radius,
            self.eraser_pixel,
            self.eraser_speed_grow,
            self.eraser_erases_text,
        );
        // Drawing works on the sheet as on the page (user report 2026-11-24: shape on hold, math mode): the same
        // settings every frame, a few copies of plain values.
        let drawing = (
            self.shape_recognition,
            self.hold_delay,
            self.math_mode,
            self.schematic_mode,
            self.snap_enabled,
            self.snap_radius,
            self.snap_grid,
            self.snap_line_grid,
            self.snap_angle,
            self.snap_objects,
            self.snap_guides,
            self.smoothing,
            self.stylus_only,
            self.lasso_mode,
            self.double_tip,
            self.triple_tip,
            self.text_font,
            // Hover dot and tool preview follow the settings (user report 2026-12-12: the sheet always showed both).
            self.hover_marker,
            self.hover_dot,
            self.hover_opacity,
        );
        let math_off = [
            self.math.no_root,
            self.math.no_bar,
            self.math.no_underline,
            self.math.no_equals,
            self.math.no_compare,
            self.math.no_implies,
            self.math.no_brackets,
        ];
        let Some(draft) = &mut self.comment else {
            return;
        };
        let ink = &mut draft.ink;
        (
            ink.shape_recognition,
            ink.hold_delay,
            ink.math_mode,
            ink.schematic_mode,
            ink.snap_enabled,
            ink.snap_radius,
            ink.snap_grid,
            ink.snap_line_grid,
            ink.snap_angle,
            ink.snap_objects,
            ink.snap_guides,
            ink.smoothing,
            ink.stylus_only,
            ink.lasso_mode,
            ink.double_tip,
            ink.triple_tip,
            ink.text_font,
            ink.hover_marker,
            ink.hover_dot,
            ink.hover_opacity,
        ) = drawing;
        [
            ink.math.no_root,
            ink.math.no_bar,
            ink.math.no_underline,
            ink.math.no_equals,
            ink.math.no_compare,
            ink.math.no_implies,
            ink.math.no_brackets,
        ] = math_off;
        if draft.seen_tool.as_ref() != Some(&(tool, preset.clone())) {
            draft.seen_tool = Some((tool, preset.clone()));
            draft.ink.held_tool = None;
            draft.ink.held_tool_return = None;
            match tool {
                Tool::Pen(_) => draft.ink.apply_preset(preset),
                other => draft.ink.select_tool(other),
            }
        }
        // A lasso held with the pen button goes back once its selection is gone.
        draft.ink.settle_held_tool();
        // Clip mode both ways (page toolbar or pen button → sheet, the sheet's menu or a finished clip → page).
        let mut page_clip = None;
        if clip != draft.seen_clip {
            draft.ink.clip_mode = clip;
            draft.seen_clip = clip;
        } else if draft.ink.clip_mode != clip {
            draft.seen_clip = draft.ink.clip_mode;
            page_clip = Some(draft.ink.clip_mode);
        }
        (
            draft.ink.eraser_radius,
            draft.ink.eraser_pixel,
            draft.ink.eraser_speed_grow,
            draft.ink.eraser_erases_text,
        ) = eraser;
        if let Some(mode) = page_clip {
            self.clip_mode = mode;
            if let Some(right) = &mut self.split.editor {
                right.clip_mode = mode;
            }
        }
    }

    /// Keys and clipboard on the open comment's sheet, as on the page (user wish 2026-12-12: the sheet works like a
    /// small page): Ctrl+C/X/V and the selection bar's copy, cut and paste, Delete, Ctrl+Z/Y. The clipboard is the
    /// page's (handed to the sheet for this call), so copying on one and pasting on the other works. Runs on the
    /// main editor; the comment may be open in the right half.
    pub(super) fn comment_sheet_shortcuts(&mut self, ctx: &egui::Context) {
        let mut clip = SharedClipboard::take(self);
        let mut toast = None;
        if let Some(draft) = self.active_mut().comment.as_mut() {
            let ink = &mut draft.ink;
            clip.put(ink);
            if let Some(action) = ink.pending_clipboard.take() {
                if matches!(action, super::clipboard::ClipboardAction::Paste) {
                    ink.begin_paste(None);
                } else if let Err(error) = ink.clipboard_action(action) {
                    ink.pending_toast = Some(error);
                }
            }
            ink.clipboard_shortcuts(ctx);
            // A clip frame drawn on the sheet: onto the shared clipboard.
            ink.collect_quick_clips(ctx);
            if !ctx.egui_wants_keyboard_input() && ink.text_edit.is_none() {
                let (delete, redo, undo) = ctx.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                            || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace),
                        i.consume_key(
                            egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                            egui::Key::Z,
                        ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y),
                        i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z),
                    )
                });
                if delete {
                    ink.delete_sel();
                }
                if undo {
                    ink.do_undo();
                }
                if redo {
                    ink.do_redo();
                }
            }
            clip = SharedClipboard::take(ink);
            toast = ink.pending_toast.take();
        }
        clip.put(self);
        if toast.is_some() {
            self.pending_toast = toast;
        }
    }

    /// Where page commands act that also make sense on a comment (ribbon "Hintergrund" and "Papier", the page
    /// background dialog, the screen clip): the open comment's sheet, otherwise the active page (user wish
    /// 2026-12-12: the sheet works like a small page).
    pub(super) fn sheet_or_active(&mut self) -> &mut Editor {
        let active = self.active_mut();
        match active.comment {
            Some(ref mut draft) => &mut draft.ink,
            None => active,
        }
    }

    /// Undo (or with `redo` redo) on the open comment's sheet; `false` if no comment is open.
    pub(super) fn comment_history(&mut self, redo: bool) -> bool {
        let Some(draft) = &mut self.comment else {
            return false;
        };
        if redo {
            draft.ink.do_redo();
        } else {
            draft.ink.do_undo();
        }
        true
    }

    /// Size of the open comment's sheet changed (resize handle): the sheet page grows, its content stays where it
    /// is (more room to the right and below).
    fn resize_comment_sheet(draft: &mut CommentDraft, size: [f64; 2]) {
        let size = comments::clamp_size(size);
        if size == draft.size {
            return;
        }
        draft.size = size;
        if let Some(page) = draft.ink.file.meta.pages.first_mut() {
            page.w = size[0];
            page.h = size[1];
        }
        // The strokes do not change: keep their laid-out shapes. Clearing them here left the sheet blank while
        // resizing (user report 2026-12-12): the window moving with the handle counts as a view change, and during
        // one the sheet only moves its laid-out shapes, of which there were none. The page picture is redrawn.
        draft.ink.finished_page = None;
    }

    /// The handle changed the sheet's box to `size` (page points at 100 %). At 100 % the sheet takes that size.
    /// Zoomed, more (or less) of the sheet shows at the same zoom; the sheet only grows where the view would pass its
    /// right or bottom edge (user wish 2026-12-12).
    fn resize_comment_box(draft: &mut CommentDraft, size: [f64; 2]) {
        let size = comments::clamp_size(size);
        if draft.view.is_none() {
            Self::resize_comment_sheet(draft, size);
            return;
        }
        let z = f64::from(draft.zoom);
        let needed = [
            f64::from(draft.pan.x) + size[0] / z,
            f64::from(draft.pan.y) + size[1] / z,
        ];
        let grown = [draft.size[0].max(needed[0]), draft.size[1].max(needed[1])];
        Self::resize_comment_sheet(draft, grown);
        draft.view = Some(size);
        // Beyond the largest sheet the view moves back instead.
        draft.pan.x = draft
            .pan
            .x
            .min((draft.size[0] - size[0] / z) as f32)
            .max(0.0);
        draft.pan.y = draft
            .pan
            .y
            .min((draft.size[1] - size[1] / z) as f32)
            .max(0.0);
    }

    /// The open comment as a sheet next to its marker (no dialog: the page and the toolbars stay usable). Header with
    /// number, color, background and the actions, a text field, the writing sheet with a handle to resize it.
    /// "Fertig", Enter, Esc and the back button save it; a press beside it keeps it open (user wish 2026-12-12).
    pub(super) fn comment_ui(&mut self, ui: &Ui, th: &Theme, pen: &PenFrame, pen_eraser: bool) {
        if self.input_blocked || self.comment.is_none() {
            return;
        }
        self.sync_comment_tools();
        let Some(canvas) = self.canvas_rect else {
            return;
        };
        let view = self.view(canvas);
        // Where the sheet starts: next to the marker, for an anchored comment next to the end of its highlight.
        let marker_point = self
            .comment
            .as_ref()
            .map(|d| comments::badge_point(&d.marker, self.elements()).0)
            .unwrap_or_default();
        // Its number as on the page (through the notebook, `editor_comment_numbers`).
        let number = self
            .comment
            .as_ref()
            .map(|d| match self.page_index_of(&d.page) {
                Some(index) => self.comment_number(index, &d.marker),
                None => d.marker.n.max(1.0) as u32,
            })
            .unwrap_or(1);
        let ctx = ui.ctx().clone();
        let icons = &mut self.text_icons;
        let named = comments::named_colors(&self.color_names);
        let names = &self.color_names;
        // Built-in comment colors or the palette chosen for comments in the settings.
        let palette = &self.comment_palette;
        let mut rename: Option<(u32, String)> = None;
        let Some(draft) = &mut self.comment else {
            return;
        };
        // Esc closes what is open on the sheet first (its menu, a dialog, a text box being written), then the comment.
        let sheet_busy = !draft.allows_page_panning() || draft.ink.text_edit.is_some();
        let id = comment_sheet_id(&self.file.meta.id, draft.opening);
        // Tablet: 48 dp targets.
        let touch = cfg!(target_os = "android");
        let button = if touch { 48.0 } else { 34.0 };
        let pad = 10.0;
        // The sheet at its real size, smaller only if the window is too small for it.
        let fit = |[w, h]: [f64; 2]| {
            1.0f32
                .min((canvas.width() - 2.0 * pad - 32.0) / w as f32)
                .min((canvas.height() - button - 64.0 - 2.0 * pad - 24.0) / h as f32)
                .max(0.2)
        };
        // The writing area is never narrower than the header above it (user report 2026-11-23: a narrow sheet
        // left an empty strip next to it); a too narrow sheet grows to the header's width.
        let header_w = if touch { 400.0 } else { 330.0 };
        let mut scale = fit(draft.box_size());
        if (draft.box_size()[0] as f32) * scale < header_w {
            let size = [(header_w / scale) as f64, draft.box_size()[1]];
            Self::resize_comment_box(draft, size);
            scale = fit(draft.box_size());
        }
        let [box_w, box_h] = draft.box_size();
        let (sheet_w, sheet_h) = (box_w as f32 * scale, box_h as f32 * scale);
        // The sheet's view: at 100 % it fills the box; zoomed (pinch or Ctrl + wheel on the sheet, handled by the
        // sheet's own editor and clamped in `enforce_locked_view`) it shows the part from `pan` on. Written into the
        // sheet only when it differs, so its finished strokes are not laid out again every frame.
        let want = scale * draft.zoom;
        let at = -draft.pan * want;
        if draft.ink.locked_view != Some(scale)
            || (draft.ink.zoom - want).abs() > want * 1e-4
            || (draft.ink.offset - at).length() > 0.5
        {
            draft.ink.locked_view = Some(scale);
            draft.ink.zoom = want;
            draft.ink.offset = at;
        }
        draft.ink.fit_pending = false;
        let card = vec2(
            sheet_w + 2.0 * pad,
            button + 52.0 + sheet_h + 2.0 * pad + 8.0,
        );
        // Next to the marker, on the side with room, inside the canvas.
        let marker = view.to_screen(marker_point[0] as f32, marker_point[1] as f32);
        // Scrolled away from the comment (user wish 2026-12-12): once its marker has left the window, it closes.
        let marker_visible = canvas.contains(marker);
        let mut at = pos2(marker.x + 28.0, marker.y - 24.0);
        if at.x + card.x > canvas.right() - 8.0 {
            at.x = marker.x - 28.0 - card.x;
        }
        at.x = at.x.clamp(
            canvas.left() + 8.0,
            (canvas.right() - card.x - 8.0).max(canvas.left() + 8.0),
        );
        at.y = at.y.clamp(
            canvas.top() + 8.0,
            (canvas.bottom() - card.y - 8.0).max(canvas.top() + 8.0),
        );
        let mut result = None;
        let mut resize = None;
        let mut zoom_reset = false;
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            // Starts next to the marker; dragging the header or any empty part moves it like a window, inside
            // the canvas. The writing sheet, the text field, the buttons and the resize handle keep their input.
            .default_pos(at)
            .movable(true)
            .constrain_to(canvas)
            .show(&ctx, |ui| {
                egui::Frame::new()
                    .fill(th.surface)
                    .stroke(Stroke::new(1.0, th.line))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(pad as i8))
                    .shadow(egui::Shadow {
                        offset: [0, 4],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(40),
                    })
                    .show(ui, |ui| {
                        ui.set_width(card.x - 2.0 * pad);
                        ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                        // Header: number, color, background, more, delete, done.
                        ui.horizontal(|ui| {
                            let (circle, _) =
                                ui.allocate_exact_size(vec2(28.0, button), Sense::hover());
                            // Ticked off: grey at once, as it will look on the page.
                            let badge_color = if draft.done {
                                Color32::from_rgb(0xA8, 0xA8, 0xA8)
                            } else {
                                draft.color
                            };
                            ui.painter()
                                .circle_filled(circle.center(), 13.0, badge_color);
                            let l = 0.299 * badge_color.r() as f32
                                + 0.587 * badge_color.g() as f32
                                + 0.114 * badge_color.b() as f32;
                            ui.painter().text(
                                circle.center(),
                                Align2::CENTER_CENTER,
                                number.to_string(),
                                font(13.0, W::Semi),
                                if l > 150.0 {
                                    Color32::from_rgb(0x1A, 0x1A, 0x1A)
                                } else {
                                    Color32::WHITE
                                },
                            );
                            // Color of the marker, with its name if it has one (named colors are categories).
                            let rgb_of = |c: Color32| {
                                (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32
                            };
                            let name = comments::color_name(names, rgb_of(draft.color));
                            let color = ui
                                .add(
                                    egui::Button::new(egui::RichText::new(match name {
                                        Some(name) => format!("● {name}"),
                                        None => "●".to_owned(),
                                    })
                                    .color(draft.color))
                                    .min_size(vec2(button, button)),
                                )
                                .on_hover_text(crate::i18n::t("Farbe"));
                            probe(|| "color".into(), color.rect);
                            egui::Popup::menu(&color)
                                .app_menu()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                // Named colors first.
                                for (rgb, name) in &named {
                                    let col = Color32::from_rgb(
                                        (rgb >> 16) as u8,
                                        (rgb >> 8) as u8,
                                        *rgb as u8,
                                    );
                                    let (r, resp) = ui.allocate_exact_size(
                                        vec2(220.0, button),
                                        Sense::click(),
                                    );
                                    if resp.hovered() || draft.color == col {
                                        ui.painter().rect_filled(r, CornerRadius::same(8), th.hover());
                                    }
                                    ui.painter().circle_filled(
                                        pos2(r.left() + button / 2.0, r.center().y),
                                        11.0,
                                        col,
                                    );
                                    ui.painter().text(
                                        pos2(r.left() + button + 4.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        name,
                                        font(14.0, W::Medium),
                                        th.ink,
                                    );
                                    if resp.clicked() {
                                        draft.color = col;
                                    }
                                }
                                if !named.is_empty() {
                                    ui.separator();
                                }
                                // The palette's colors, at most 8 in a row (a custom palette holds up to 16).
                                for row in palette.chunks(8) {
                                ui.horizontal(|ui| {
                                    for &argb in row {
                                        let rgb = argb & 0xFF_FFFF;
                                        let col = Color32::from_rgb(
                                            (rgb >> 16) as u8,
                                            (rgb >> 8) as u8,
                                            rgb as u8,
                                        );
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(button, button),
                                            Sense::click(),
                                        );
                                        if draft.color == col {
                                            ui.painter().circle_stroke(
                                                r.center(),
                                                14.0,
                                                Stroke::new(2.5, th.acc),
                                            );
                                        }
                                        ui.painter().circle_filled(r.center(), 11.0, col);
                                        probe(|| format!("palette {rgb:06X}"), r);
                                        if resp.clicked() {
                                            draft.color = col;
                                        }
                                    }
                                });
                                }
                                // Name of the chosen color: it then counts as a category in every notebook.
                                ui.separator();
                                if draft.name_for != Some(draft.color) {
                                    draft.name_for = Some(draft.color);
                                    draft.name_edit = comments::color_name(names, rgb_of(draft.color))
                                        .unwrap_or_default()
                                        .to_owned();
                                }
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("●").color(draft.color).size(18.0),
                                    );
                                    let field = ui.add(
                                        egui::TextEdit::singleline(&mut draft.name_edit)
                                            .hint_text(crate::i18n::t("Name dieser Farbe, z. B. Frage"))
                                            .char_limit(comments::COLOR_NAME_MAX)
                                            .desired_width(190.0),
                                    );
                                    if field.changed() {
                                        rename = Some((rgb_of(draft.color), draft.name_edit.clone()));
                                    }
                                });
                            });
                            // Background of the sheet: the page background dialog with every template, paper
                            // color and spacing (user wish 2026-12-12), drawn by the sheet's editor below.
                            let tpl = draft.ink.page_ref().tpl.clone();
                            let paper = crate::widgets::button(
                                ui,
                                th,
                                icons,
                                crate::widgets::Kind::Secondary,
                                None,
                                "Hintergrund",
                                true,
                            )
                            .on_hover_text(crate::i18n::tx(kritzel_core::page_template::label(&tpl)));
                            probe(|| "background".into(), paper.rect);
                            if paper.clicked() {
                                draft.ink.open_background_dialog();
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let done = ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(crate::i18n::t("Fertig"))
                                                .font(font(14.0, W::Semi))
                                                .color(th.onacc),
                                        )
                                        .fill(th.acc)
                                        .corner_radius(CornerRadius::same(18))
                                        .min_size(vec2(72.0, button)),
                                    );
                                    probe(|| "done".into(), done.rect);
                                    if done.clicked() {
                                        result = Some(Finish::Save);
                                    }
                                    // Close without the changes of this edit (user wish 2026-12-12: instead of the
                                    // "⋯" menu with "Änderungen verwerfen").
                                    let discard = crate::widgets::icon_button(
                                        ui,
                                        th,
                                        icons,
                                        "mi_Close",
                                        false,
                                        "Änderungen verwerfen",
                                    );
                                    probe(|| "discard".into(), discard.rect);
                                    if discard.clicked() {
                                        result = Some(Finish::Cancel);
                                    }
                                    let (r, resp) = ui
                                        .allocate_exact_size(vec2(button, button), Sense::click());
                                    icons.paint(
                                        ui.painter(),
                                        r.center(),
                                        22.0,
                                        "mi_Delete",
                                        th.ink,
                                    );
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
                                    // Tick off, left of the trash (user wish 2026-12-12: a small toggle instead of
                                    // a long checkbox): the comment turns grey and its card folds away.
                                    let tick = crate::widgets::icon_button(
                                        ui,
                                        th,
                                        icons,
                                        "mi_Check",
                                        draft.done,
                                        "Als erledigt abhaken: der Kommentar wird grau und seine Karte klappt zu",
                                    );
                                    probe(|| "resolved".into(), tick.rect);
                                    if tick.clicked() {
                                        draft.done = !draft.done;
                                    }
                                },
                            );
                        });
                        // Typed text (optional).
                        egui::Frame::new()
                            .stroke(Stroke::new(1.0, th.line2))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                let text_id = egui::Id::unique(("comment_text", draft.opening));
                                // Enter saves and closes like "Fertig", Shift+Enter makes a new line (as in chats).
                                if ui.memory(|m| m.has_focus(text_id))
                                    && ui.input_mut(take_plain_enter)
                                {
                                    result = Some(Finish::Save);
                                }
                                let field = ui.add(
                                    egui::TextEdit::multiline(&mut draft.text)
                                        .id(text_id)
                                        .hint_text(crate::i18n::t("Text (optional)"))
                                        .desired_rows(1)
                                        .desired_width(f32::INFINITY)
                                        .frame(egui::Frame::NONE)
                                        .font(font(15.0, W::Regular)),
                                );
                                if std::mem::take(&mut draft.focus_text) {
                                    field.request_focus();
                                }
                            });
                        // Writing sheet: its background is the sheet page's template (drawn once, by the sheet).
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(sheet_w, sheet_h), Sense::hover());
                        let mut sheet = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("comment_sheet")
                                .max_rect(rect),
                        );
                        sheet.set_clip_rect(rect);
                        // Handle at the bottom right corner: drag to give the comment more (or less) room. A press
                        // there starts no tool on the sheet (user report 2026-11-24).
                        let grip = Rect::from_center_size(
                            rect.right_bottom() - vec2(10.0, 10.0),
                            vec2(button.min(28.0), button.min(28.0)),
                        );
                        // Zoomed: the zoom and a button back to 100 % at the bottom right, left of the handle.
                        let zoom_badge = (draft.zoom > 1.0).then(|| {
                            Rect::from_min_max(
                                pos2(rect.right() - 34.0 - 64.0 - button, rect.bottom() - 6.0 - button),
                                pos2(rect.right() - 30.0, rect.bottom() - 6.0),
                            )
                        });
                        draft.ink.float_rects.clear();
                        draft.ink.float_rects.push(grip);
                        draft.ink.float_rects.extend(zoom_badge);
                        let eraser = pen_eraser || draft.ink.shortcut_eraser;
                        draft.ink.canvas(&mut sheet, th, pen, eraser, true);
                        if let Some(action) = draft.ink.pending_pen_action.take() {
                            let _ = draft.ink.pen_action(&action, None);
                        }
                        // A lasso selection on the sheet gets its bar as on the page (user wish 2026-12-12).
                        draft.ink.selection_bar_ui(ui, th);
                        // The sheet's own canvas menu (long press, right click): paste, clip, screen clip, … Not
                        // drawn, its open state used to block every input on the sheet.
                        match draft.ink.canvas_menu_ui(ui, th) {
                            Some(EdAction::Toast(error)) => draft.ink.pending_toast = Some(error),
                            Some(action) => draft.ink.pending_action = Some(action),
                            None => {}
                        }
                        // The sheet's background dialog (header button, ribbon "Hintergrund" / "Papier").
                        if let Some(EdAction::Toast(error)) = draft.ink.media_dialogs(ui, th) {
                            draft.ink.pending_toast = Some(error);
                        }
                        if let Some(badge) = zoom_badge {
                            let p = ui.painter();
                            p.rect_filled(badge, CornerRadius::same(255), th.surface);
                            p.rect_stroke(
                                badge,
                                CornerRadius::same(255),
                                Stroke::new(1.0, th.line),
                                egui::StrokeKind::Inside,
                            );
                            p.text(
                                pos2(badge.left() + 14.0, badge.center().y),
                                Align2::LEFT_CENTER,
                                format!("{} %", (draft.zoom * 100.0).round()),
                                font(13.0, W::Semi),
                                th.ink,
                            );
                            let back = Rect::from_min_size(
                                pos2(badge.right() - button, badge.top()),
                                vec2(button, button),
                            );
                            let resp = ui
                                .interact(back, ui.scope_id().with("comment_zoom_out"), Sense::click())
                                .on_hover_text(crate::i18n::t("Zurück auf 100 %"));
                            if resp.hovered() {
                                p.circle_filled(back.center(), button * 0.4, th.hover());
                            }
                            icons.paint(p, back.center(), 20.0, "mi_ZoomOut", th.ink);
                            probe(|| "zoom out".into(), back);
                            if resp.clicked() {
                                zoom_reset = true;
                            } else {
                                probe(|| "zoom badge".into(), badge);
                            }
                        }
                        let drag = ui
                            .interact(grip, ui.scope_id().with("comment_resize"), Sense::drag())
                            .on_hover_text(crate::i18n::t("Ziehen ändert die Grösse"));
                        if drag.hovered() || drag.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                        }
                        let p = ui.painter();
                        for k in 0..3 {
                            let o = 4.0 + 4.0 * k as f32;
                            p.line_segment(
                                [
                                    rect.right_bottom() - vec2(o, 3.0),
                                    rect.right_bottom() - vec2(3.0, o),
                                ],
                                Stroke::new(1.4, th.muted),
                            );
                        }
                        if drag.dragged() {
                            let d = drag.drag_delta() / scale;
                            let [w, h] = draft.box_size();
                            resize = Some([w + d.x as f64, h + d.y as f64]);
                        }
                    });
            });
        // The zoom the sheet's editor ended with (pinch, Ctrl + wheel, panning). Back at 100 % the box takes the
        // sheet's size again (it may have grown while zoomed).
        if zoom_reset || draft.zoom > 1.0 || draft.view.is_some() || draft.ink.zoom > scale * 1.001
        {
            let z = draft.ink.zoom / scale;
            if zoom_reset || z <= 1.001 {
                draft.zoom = 1.0;
                draft.pan = Vec2::ZERO;
                draft.view = None;
            } else {
                draft.zoom = z.min(SHEET_MAX_ZOOM);
                draft.pan = -draft.ink.offset / draft.ink.zoom;
                draft.view.get_or_insert([box_w, box_h]);
            }
        }
        if let Some(size) = resize {
            Self::resize_comment_box(draft, size);
        }
        // A press outside the sheet no longer closes it (user wish 2026-12-12): picking another pen or color in a
        // bar or menu over the page, scrolling or tapping the other pane kept closing it. Only "Fertig", Enter,
        // Esc and the back button do.
        draft.sheet_rect = Some(area.response.rect);
        if let Some(error) = draft.ink.pending_toast.take() {
            self.pending_toast = Some(error);
        }
        // App actions from the sheet's menus (screen clip, …) go to the app like the page's.
        if let Some(action) = draft.ink.pending_action.take() {
            self.pending_action = Some(action);
        }
        if let Some((rgb, name)) = rename.take() {
            self.name_comment_color(rgb, &name);
        }
        if result.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !egui::Popup::is_any_open(&ctx)
        {
            if sheet_busy {
                if let Some(draft) = &mut self.comment {
                    draft.ink.pointer.menu = None;
                    draft.ink.finish_text();
                }
            } else {
                result = Some(Finish::Save);
            }
        }
        if let Some(draft) = &mut self.comment {
            if marker_visible {
                draft.marker_seen = true;
            } else if draft.marker_seen && result.is_none() {
                result = Some(Finish::Save);
            }
        }
        if let Some(action) = result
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
        let ink = &mut draft.ink;
        match (id, held) {
            // Held (pen button down and up): the tool works on the sheet while held (user report 2026-12-12: the
            // lasso on the pen button did nothing in a comment).
            ("LASSO" | "SHAPE" | "ERASER", Some(_)) => Some(ink.pen_action(id, held)),
            ("UNDO" | "REDO", None) => Some(ink.pen_action(id, held)),
            // Copy, cut and paste on the sheet, with the page's clipboard (`comment_sheet_shortcuts`).
            ("COPY", None) => {
                ink.pending_clipboard = Some(super::clipboard::ClipboardAction::Copy);
                Some(Ok(()))
            }
            ("CUT", None) => {
                ink.pending_clipboard = Some(super::clipboard::ClipboardAction::Cut);
                Some(Ok(()))
            }
            ("PASTE", None) => {
                ink.pending_clipboard = Some(super::clipboard::ClipboardAction::Paste);
                Some(Ok(()))
            }
            // Switching tools, the clip mode and paging act on the page's toolbar as usual; the sheet takes the
            // tool over (`sync_comment_tools`).
            _ => None,
        }
    }

    pub(super) fn release_comment_pen_hold(&mut self) {
        if let Some(draft) = &mut self.comment {
            draft.ink.release_pen_hold();
        }
        if let Some(right) = &mut self.split.editor
            && let Some(draft) = &mut right.comment
        {
            draft.ink.release_pen_hold();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, pen, touch};
    use super::*;

    #[test]
    fn comment_modal_routes_ink_to_its_own_sheet_and_roundtrips_as_one_undo() {
        // The pen: the sheet takes the page's tool (with the hand it would pan, as on the page).
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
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

    /// Open comment as a sheet next to the marker, a few frames so that it is laid out.
    fn open_sheet() -> (Editor, egui::Context) {
        let mut ed = editor_with(
            serde_json::json!([{"t":"c","id":"note","x":120,"y":140,"n":1,"text":"Alt"}]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.open_comment_at(120.0, 140.0));
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        (ed, ctx)
    }

    #[test]
    fn a_color_picked_by_clicks_is_saved_in_every_tool() {
        for (i, tool) in [Tool::Pen("BALLPOINT"), Tool::Text, Tool::Lasso, Tool::Hand]
            .into_iter()
            .enumerate()
        {
            let mut ed = editor_with(
                serde_json::json!([{"t":"c","id":"note","x":120,"y":140,"n":1,"text":"Alt"}]),
                tool,
            );
            let ctx = egui::Context::default();
            frame_with(&mut ed, &ctx, vec![], vec![]);
            assert!(ed.open_comment_at(120.0, 140.0));
            frame_with(&mut ed, &ctx, vec![], vec![]);
            frame_with(&mut ed, &ctx, vec![], vec![]);
            let at = |name: &str| PROBE.with(|p| p.borrow()[name].center());
            let click = |ed: &mut Editor, pos| {
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame_with(ed, &ctx, vec![egui::Event::PointerMoved(pos)], vec![]);
                frame_with(ed, &ctx, vec![button(true)], vec![]);
                frame_with(ed, &ctx, vec![button(false)], vec![]);
                frame_with(ed, &ctx, vec![], vec![]);
            };
            click(&mut ed, at("color"));
            click(&mut ed, at("palette E53935"));
            assert!(ed.comment.is_some(), "tool {i}");
            assert_eq!(
                ed.comment.as_ref().unwrap().color,
                Color32::from_rgb(0xE5, 0x39, 0x35),
                "tool {i}"
            );
            click(&mut ed, at("done"));
            assert!(ed.comment.is_none(), "tool {i}");
            let col = match ed.elements() {
                [Element::Comment(c)] => c.col,
                other => panic!("{other:?}"),
            };
            assert_eq!(
                col.map(|c| c as u32 & 0xFF_FFFF),
                Some(0xE53935),
                "tool {i}"
            );
        }
    }

    /// User wish 2026-12-12: with "Verschiedene Paletten" the color menu offers the palette chosen for comments;
    /// without a choice (or with the switch off) the built-in comment colors.
    #[test]
    fn the_color_menu_offers_the_comment_palette_from_the_settings() {
        use kritzel_core::palette::CUSTOM_INDEX;
        let mut settings = kritzel_core::settings::Settings::default();
        let slot = settings
            .new_custom_palette("Kategorien", &[0xFF12_3456, 0xFF00_A0FF])
            .unwrap();
        settings.palette_index = 0;
        settings.separate_palettes_on = Some(true);
        let offered = |settings: &kritzel_core::settings::Settings| {
            let (mut ed, ctx) = open_sheet();
            ed.sync_favorites(settings);
            PROBE.with(|p| p.borrow_mut().clear());
            frame_with(&mut ed, &ctx, vec![], vec![]);
            let at = PROBE.with(|p| p.borrow()["color"].center());
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(at)], vec![]);
            frame_with(&mut ed, &ctx, vec![button(true)], vec![]);
            frame_with(&mut ed, &ctx, vec![button(false)], vec![]);
            frame_with(&mut ed, &ctx, vec![], vec![]);
            let mut keys: Vec<String> = PROBE.with(|p| {
                p.borrow()
                    .keys()
                    .filter_map(|k| k.strip_prefix("palette ").map(str::to_owned))
                    .collect()
            });
            keys.sort();
            keys
        };
        let built_in: Vec<String> = {
            let mut v: Vec<String> = comments::PALETTE
                .iter()
                .map(|c| format!("{:06X}", c & 0xFF_FFFF))
                .collect();
            v.sort();
            v
        };
        assert_eq!(offered(&settings), built_in, "everyone starts with these");
        settings.comment_palette_index = Some(CUSTOM_INDEX + slot as i32);
        assert_eq!(offered(&settings), ["00A0FF", "123456"]);
        settings.separate_palettes_on = Some(false);
        assert_eq!(offered(&settings), built_in, "switch off");
    }

    #[test]
    fn the_main_pens_write_on_the_open_sheet_and_undo_acts_there() {
        let (mut ed, ctx) = open_sheet();
        // The main toolbar picks the highlighter: the sheet writes with it, without a second pen menu.
        ed.apply_preset(kritzel_core::pen_presets::Preset {
            kind: "HIGHLIGHTER".into(),
            color: 0xff00ff00_u32 as i32,
            width: 9.0,
            extra: Default::default(),
        });
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let draft = ed.comment.as_ref().unwrap();
        assert!(draft.ink.tool == Tool::Pen("HIGHLIGHTER"));
        assert_eq!(draft.ink.current_preset(), ed.current_preset());
        // The eraser too.
        ed.select_tool(Tool::Eraser);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.comment.as_ref().unwrap().ink.tool == Tool::Eraser);
        // A stroke on the sheet, then undo from the main toolbar removes it there.
        ed.apply_preset(ed.presets[0].clone());
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let a = sheet.left_top() + vec2(40.0, 40.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, a),
                pen(Phase::Move, a + vec2(50.0, 20.0)),
                pen(Phase::Up, a + vec2(52.0, 21.0)),
            ],
        );
        assert_eq!(ed.comment.as_ref().unwrap().ink.elements().len(), 1);
        assert!(ed.comment.is_some(), "writing on the sheet keeps it open");
        ed.do_undo();
        assert!(ed.comment.as_ref().unwrap().ink.elements().is_empty());
        ed.do_redo();
        assert_eq!(ed.comment.as_ref().unwrap().ink.elements().len(), 1);
    }

    #[test]
    fn the_sheet_moves_like_a_window_when_its_header_is_dragged() {
        let (mut ed, ctx) = open_sheet();
        let id = comment_sheet_id(&ed.file.meta.id, ed.comment.as_ref().unwrap().opening);
        let before = ctx.memory(|m| m.area_rect(id)).expect("sheet laid out");
        // An empty spot in the header, between the background button and the actions.
        let grab = before.left_top() + vec2(before.width() * 0.55, 26.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let to = grab + vec2(-120.0, 60.0);
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(grab)], vec![]);
        frame_with(&mut ed, &ctx, vec![button(grab, true)], vec![]);
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(grab + vec2(-60.0, 30.0))],
            vec![],
        );
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(to)], vec![]);
        frame_with(&mut ed, &ctx, vec![button(to, false)], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let after = ctx.memory(|m| m.area_rect(id)).unwrap();
        assert!(ed.comment.is_some(), "moving keeps it open");
        assert!(
            (after.min - before.min - vec2(-120.0, 60.0)).length() < 2.0,
            "{before:?} -> {after:?}"
        );
        // Writing on the sheet does not move it.
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let a = sheet.left_top() + vec2(30.0, 30.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, a),
                pen(Phase::Move, a + vec2(60.0, 10.0)),
                pen(Phase::Up, a + vec2(62.0, 10.0)),
            ],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ctx.memory(|m| m.area_rect(id)).unwrap().min, after.min);
        assert_eq!(ed.comment.as_ref().unwrap().ink.elements().len(), 1);
    }

    /// User wish 2026-12-12: a press beside the sheet (another pen or color in a bar over the page, scrolling, the
    /// other half) keeps it open; only "Fertig", Enter, Esc and the back button close it.
    #[test]
    fn a_press_on_the_page_outside_the_sheet_keeps_it_open() {
        let (mut ed, ctx) = open_sheet();
        ed.comment.as_mut().unwrap().text = "Neu".into();
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        // A visible point on the page far away from the sheet (lower left of the window).
        let canvas = ed.canvas_rect.unwrap();
        let view = ed.view(canvas);
        let page = Rect::from_min_max(view.to_screen(0.0, 0.0), view.to_screen(600.0, 800.0));
        let page_point = canvas.intersect(page).left_bottom() + vec2(30.0, -30.0);
        assert!(canvas.contains(page_point) && page.contains(page_point));
        assert!(!sheet.expand(40.0).contains(page_point));
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, page_point)]);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Up, page_point)]);
        let button = |pressed| egui::Event::PointerButton {
            pos: page_point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(page_point)],
            vec![],
        );
        frame_with(&mut ed, &ctx, vec![button(true)], vec![]);
        frame_with(&mut ed, &ctx, vec![button(false)], vec![]);
        assert!(ed.comment.is_some(), "still open");
        assert!(
            ed.comment.as_ref().unwrap().ink.elements().is_empty(),
            "the press did not write into the comment"
        );
        // Esc still saves and closes it.
        frame_with(
            &mut ed,
            &ctx,
            vec![super::super::test_util::key(
                egui::Key::Escape,
                Default::default(),
            )],
            vec![],
        );
        assert!(ed.comment.is_none(), "Esc closes");
        assert!(
            matches!(ed.elements(), [Element::Comment(c)] if c.text.as_deref() == Some("Neu")),
            "saved"
        );
    }

    #[test]
    fn the_writing_sheet_is_never_narrower_than_its_header() {
        let (mut ed, ctx) = open_sheet();
        Editor::resize_comment_sheet(ed.comment.as_mut().unwrap(), [200.0, 300.0]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let draft = ed.comment.as_ref().unwrap();
        assert!(draft.size[0] >= 330.0, "{:?}", draft.size);
        let sheet = draft.ink.canvas_rect.unwrap();
        let card = ctx
            .memory(|m| m.area_rect(comment_sheet_id(&ed.file.meta.id, draft.opening)))
            .unwrap();
        // The sheet fills the box (only the inner margin left and right).
        assert!(card.width() - sheet.width() < 24.0, "{card:?} {sheet:?}");
    }

    #[test]
    fn a_ticked_off_comment_is_stored_and_its_card_folds() {
        let (mut ed, ctx) = open_sheet();
        ed.comment.as_mut().unwrap().done = true;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.finish_open_comment().unwrap();
        let [Element::Comment(c)] = ed.elements() else {
            panic!("comment missing");
        };
        assert!(comments::is_done(c));
        assert_eq!(
            render::comment_color(c),
            Color32::from_rgb(0xA8, 0xA8, 0xA8)
        );
        // Open again and untick: open again.
        assert!(ed.open_comment_at(120.0, 140.0));
        assert!(ed.comment.as_ref().unwrap().done);
        ed.comment.as_mut().unwrap().done = false;
        ed.finish_open_comment().unwrap();
        let [Element::Comment(c)] = ed.elements() else {
            panic!("comment missing");
        };
        assert!(!comments::is_done(c));
    }

    fn key(key: egui::Key, shift: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: if shift {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            },
        }
    }

    #[test]
    fn a_new_comment_takes_the_keyboard_and_enter_saves_it() {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.add_comment_at([120.0, 140.0]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Typing goes straight into the text field, without a click.
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::Text("Eins".into())],
            vec![],
        );
        // Shift+Enter: a new line; Enter: saved and closed.
        frame_with(&mut ed, &ctx, vec![key(egui::Key::Enter, true)], vec![]);
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::Text("Zwei".into())],
            vec![],
        );
        assert_eq!(
            ed.comment.as_ref().map(|d| d.text.as_str()),
            Some(
                "Eins
Zwei"
            )
        );
        frame_with(&mut ed, &ctx, vec![key(egui::Key::Enter, false)], vec![]);
        assert!(ed.comment.is_none(), "Enter closes the sheet");
        let [Element::Comment(c)] = ed.elements() else {
            panic!("comment missing");
        };
        assert_eq!(
            c.text.as_deref(),
            Some(
                "Eins
Zwei"
            )
        );
    }

    #[test]
    fn a_color_name_is_handed_to_the_settings_once_the_sheet_closes() {
        let (mut ed, ctx) = open_sheet();
        ed.sync_color_names(&Default::default());
        ed.name_comment_color(0xFB8C00, "Frage");
        assert_eq!(
            comments::color_name(&ed.color_names, 0xFB8C00),
            Some("Frage")
        );
        // The app's copy (still without the name) does not overwrite it while it waits to be stored.
        ed.sync_color_names(&Default::default());
        assert!(
            ed.take_color_names().is_none(),
            "not on every key while the sheet is open"
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.finish_open_comment().unwrap();
        let names = ed.take_color_names().expect("stored after closing");
        assert_eq!(comments::color_name(&names, 0xFB8C00), Some("Frage"));
        assert!(ed.take_color_names().is_none());
        assert_eq!(
            comments::color_name(&ed.color_names, 0xFB8C00),
            Some("Frage")
        );
    }

    /// Screen rectangle of the open comment's writing sheet.
    fn sheet_rect(ed: &Editor) -> Rect {
        ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap()
    }

    #[test]
    fn dragging_the_size_handle_starts_no_tool_on_the_sheet() {
        use super::super::test_util::pen;
        use crate::pen::Phase;
        let (mut ed, ctx) = open_sheet();
        let before = ed.comment.as_ref().unwrap().size;
        let grip = sheet_rect(&ed).right_bottom() - vec2(10.0, 10.0);
        let to = grip + vec2(60.0, 50.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // The pen is reported as a mouse too (Windows): the handle gets the drag, the sheet's pen must start nothing.
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(grip)], vec![]);
        frame_with(
            &mut ed,
            &ctx,
            vec![button(grip, true)],
            vec![pen(Phase::Down, grip)],
        );
        let mid = grip + vec2(30.0, 25.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(mid)],
            vec![pen(Phase::Move, mid)],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerMoved(to)],
            vec![pen(Phase::Move, to)],
        );
        let ink = &ed.comment.as_ref().unwrap().ink;
        assert!(!ink.drawing() && ink.pointer.rect.is_none() && ink.lasso.is_none());
        frame_with(
            &mut ed,
            &ctx,
            vec![button(to, false)],
            vec![pen(Phase::Up, to)],
        );
        let draft = ed.comment.as_ref().unwrap();
        assert!(draft.ink.elements().is_empty(), "no line while resizing");
        assert!(
            draft.size[0] > before[0] && draft.size[1] > before[1],
            "{:?}",
            draft.size
        );
    }

    #[test]
    fn shape_on_hold_and_math_mode_work_on_the_sheet_too() {
        use super::super::test_util::frame_at;
        use crate::pen::{Phase, Sample, Source};
        let (mut ed, ctx) = open_sheet();
        ed.math_mode = true;
        ed.hold_delay = 380;
        frame_at(&mut ed, &ctx, Some(0), vec![], vec![]);
        let ink = &ed.comment.as_ref().unwrap().ink;
        assert!(ink.math_mode && ink.shape_recognition && ink.hold_delay == 380);
        // Math mode keeps held lines as ink (only math signs come from holding): off for the line.
        ed.math_mode = false;
        // A straight stroke on the sheet, then the pen rests: it becomes a line like on the page.
        let r = sheet_rect(&ed);
        let at = |x: f32| r.left_top() + vec2(x, r.height() / 2.0);
        let sample = |phase, pos| Sample {
            time_ms: None,
            captured_at: None,
            src: Source::Stift,
            phase,
            pos,
            pressure: 0.5,
        };
        frame_at(
            &mut ed,
            &ctx,
            Some(1000),
            vec![],
            vec![sample(Phase::Down, at(20.0))],
        );
        for i in 1..=10u64 {
            let x = 20.0 + i as f32 * 12.0;
            frame_at(
                &mut ed,
                &ctx,
                Some(1000 + i * 10),
                vec![],
                vec![sample(Phase::Move, at(x))],
            );
        }
        frame_at(&mut ed, &ctx, Some(1500), vec![], vec![]);
        let held = &ed.comment.as_ref().unwrap().ink.held_shapes;
        assert!(
            matches!(held.as_slice(), [Element::Shape(s)] if s.k == "LINE"),
            "{held:?}"
        );
    }

    #[test]
    fn size_and_background_of_a_sheet_are_kept() {
        let (mut ed, ctx) = open_sheet();
        {
            let draft = ed.comment.as_mut().unwrap();
            Editor::resize_comment_sheet(draft, [600.0, 520.0]);
            draft.ink.file.meta.pages[0].tpl = "GRID".into();
        }
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.finish_open_comment().unwrap();
        let [Element::Comment(c)] = ed.elements() else {
            panic!("comment missing");
        };
        assert_eq!(comments::sheet_size(c), [600.0, 520.0]);
        assert_eq!(comments::sheet_template(c), "GRID");
        // Reopened: the sheet page has that size and background.
        assert!(ed.open_comment_at(120.0, 140.0));
        let page = &ed.comment.as_ref().unwrap().ink.file.meta.pages[0];
        assert_eq!((page.w, page.h, page.tpl.as_str()), (600.0, 520.0, "GRID"));
    }

    /// User report 2026-11-23: a commented text had a dot that could be dragged away from it.
    #[test]
    fn an_anchored_comment_stays_at_its_text_finger_opens_it_pen_writes_over_it() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"c","id":"note","x":400,"y":500,"n":2,"text":"Darstellungen?",
                 "anchor":{"k":"area","r":[[100,200,220,214]]}}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        ed.stylus_only = true;
        ed.comment_preferences(true, comments::DEFAULT_COLOR as i32);
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let screen = |ed: &Editor, x: f32, y: f32| ed.view(ed.canvas_rect.unwrap()).to_screen(x, y);
        // The badge at the end of the highlight (220/200) cannot be dragged away.
        let badge = screen(&ed, 220.0, 200.0);
        let away = screen(&ed, 320.0, 420.0);
        frame_with(&mut ed, &ctx, vec![], vec![touch(Phase::Down, badge, 0.0)]);
        frame_with(&mut ed, &ctx, vec![], vec![touch(Phase::Move, away, 40.0)]);
        frame_with(&mut ed, &ctx, vec![], vec![touch(Phase::Up, away, 80.0)]);
        assert!(ed.comment.is_none(), "a drag does not open it");
        assert!(matches!(ed.elements(), [Element::Comment(c)] if (c.x, c.y) == (400.0, 500.0)));
        // A finger tap on the highlighted text opens the comment.
        let text = screen(&ed, 150.0, 207.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                touch(Phase::Down, text, 100.0),
                touch(Phase::Up, text, 130.0),
            ],
        );
        assert!(ed.comment.is_some(), "the highlight opens its comment");
        ed.finish_comment(Finish::Cancel).unwrap();
        // The pen writes over the highlighted text.
        let a = screen(&ed, 110.0, 207.0);
        let b = screen(&ed, 200.0, 209.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Down, a), pen(Phase::Move, b), pen(Phase::Up, b)],
        );
        assert!(ed.comment.is_none());
        assert!(
            ed.elements()
                .iter()
                .any(|e| matches!(e, Element::Stroke(_))),
            "it wrote"
        );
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

    fn commented_text_box() -> Editor {
        editor_with(
            serde_json::json!([
                {"t":"x","id":"t1","text":"Hallo World","x":120,"y":200,"size":16,"c":-16777216},
                {"t":"c","id":"c1","x":0,"y":0,"n":1,"col":-6543440,
                 "anchor":{"k":"text","id":"t1","from":0,"to":5,"r":[[2,0,42,20]]}}
            ]),
            Tool::Pen("BALLPOINT"),
        )
    }

    /// User report 2026-12-15: a line inserted at the top of a box left the comment on its words behind.
    #[test]
    fn a_comment_on_words_follows_them_when_a_line_is_inserted_above() {
        use super::super::test_util::key;
        let mut ed = commented_text_box();
        ed.select_tool(Tool::Text);
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.open_text(150.0, 205.0);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(
            &mut ed,
            &ctx,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
            vec![],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Caret at the very start, then a new first line.
        let draft = ed.text_edit.as_mut().unwrap();
        let st = kritzel_core::text::edit::EditState::new(draft.runs.clone(), 0, 0);
        draft.apply(&ctx, st);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        for event in [
            egui::Event::Text("Neu".into()),
            key(egui::Key::Enter, egui::Modifiers::NONE),
        ] {
            frame_with(&mut ed, &ctx, vec![event], vec![]);
        }
        let draft = ed.text_edit.as_ref().unwrap();
        assert_eq!(draft.value.text, "Neu\nHallo World");
        // While writing the highlight already sits on the second line.
        assert_eq!(draft.anchors[0].range, Some((4, 9)));
        let top = draft.anchors[0].r[0][1];
        assert!(top > 15.0, "one line lower: {top}");
        frame_with(
            &mut ed,
            &ctx,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
            vec![],
        );
        assert!(ed.text_edit.is_none());
        let Some(Element::Comment(c)) = ed.elements().iter().find(|e| e.id() == Some("c1")) else {
            panic!("comment")
        };
        let Some(comments::Anchor::Text { from, to, r, .. }) = comments::anchor(c) else {
            panic!("still on the words: {:?}", comments::anchor(c));
        };
        assert_eq!((from, to), (4, 9));
        assert!(r[0][1] > 15.0, "{r:?}");
        // The badge follows: at the end of "Hallo" on the second line.
        let ([_, by], anchored) = comments::badge_point(c, ed.elements());
        assert!(anchored && by > 215.0, "{by}");
        // One undo puts box and comment back together.
        ed.do_undo();
        let Some(Element::Comment(c)) = ed.elements().iter().find(|e| e.id() == Some("c1")) else {
            panic!("comment")
        };
        assert!(matches!(
            comments::anchor(c),
            Some(comments::Anchor::Text { from: 0, to: 5, .. })
        ));
    }

    #[test]
    fn tapping_commented_words_selects_the_box_and_the_text_bar_opens_the_comment() {
        let mut ed = commented_text_box();
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Finger or mouse on the commented words: no comment, the box gets the tap.
        let tap = crate::editor::test_util::touch(crate::pen::Phase::Down, pos2(0.0, 0.0), 0.0);
        assert!(!ed.begin_comment_drag(&tap, 140.0, 210.0));
        assert!(!ed.open_comment_at(140.0, 210.0));
        // The badge still opens it.
        let Some(Element::Comment(c)) = ed.elements().iter().find(|e| e.id() == Some("c1")) else {
            panic!("comment")
        };
        let ([bx, by], _) = comments::badge_point(c, ed.elements());
        assert!(ed.open_comment_at(bx, by));
        ed.finish_comment(Finish::Cancel).unwrap();
        // Selected box, "Kommentieren" in the text bar: the comment that is already there opens, no second one.
        ed.select_tool(Tool::Text);
        ed.open_text(150.0, 205.0);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.text_edit.is_some(), "the box is selected");
        ed.comment_text_marking();
        let draft = ed.comment.as_ref().expect("comment open");
        assert_eq!(draft.marker.id, "c1");
        assert!(
            draft.original.is_some(),
            "the existing comment, not a new one"
        );
    }

    /// Visual check: a commented box moved while selected keeps its highlight on the words, and a new comment shows
    /// its highlight while its sheet is open. `cargo test -p kritzel-desktop --lib comment_highlight_snapshot --
    /// --ignored`, image `target/onenote-qa/kommentar-markierung-*.png`.
    #[test]
    #[ignore]
    fn comment_highlight_snapshot() {
        use crate::qa_render;
        for name in ["verschoben", "neu"] {
            let mut ed = commented_text_box();
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::Theme::LIGHT.apply(&ctx);
            frame_with(&mut ed, &ctx, vec![], vec![]);
            ed.select_tool(Tool::Text);
            ed.open_text(150.0, 205.0);
            frame_with(&mut ed, &ctx, vec![], vec![]);
            if name == "verschoben" {
                let draft = ed.text_edit.as_mut().unwrap();
                draft.value.x += 160.0;
                draft.value.y += 40.0;
            } else {
                let view = ed.view(ed.canvas_rect.unwrap());
                let draft = ed.text_edit.as_mut().unwrap();
                draft.marking = Some((6, 11));
                draft.marking_rects = vec![Rect::from_two_pos(
                    view.to_screen(170.0, 200.0),
                    view.to_screen(216.0, 220.0),
                )];
                ed.comment_color = 0xFF34_A853_u32 as i32;
                ed.comment_text_marking();
                assert!(ed.comment.as_ref().unwrap().original.is_none());
            }
            // A fresh context for the picture: the setup frames above did not upload their textures.
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::Theme::LIGHT.apply(&ctx);
            let mut icons = crate::icons::Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(896.0, 600.0, i), |ui| {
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
            }
            qa_render::save(
                &ctx,
                output.unwrap(),
                896.0,
                600.0,
                &format!("kommentar-markierung-{name}"),
            );
        }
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
            {"t":"c","id":"c2","x":242,"y":262,"n":2,"col":-14575885,"text":"Schöne Kurve","side":"left",
             "anchor":{"k":"elements","ids":["s1"]}},
            {"t":"c","id":"c3","x":300,"y":520,"n":3,"text":"Mich verschieben"},
            note("n5", "5. Grosses Blatt: Kommentar 4 hat ein kariertes Blatt, an der Ecke grösser gezogen. Die Stifte oben schreiben darauf, das Blatt lässt sich am Kopf verschieben.", 600.0),
            {"t":"c","id":"c4","x":300,"y":680,"n":4,"col":-12417548,"text":"Rechnung","size":[640.0,460.0],"tpl":"GRID",
             "ink":[{"t":"s","id":"k1","pen":"BALLPOINT","c":ink,"w":2,"p":[40,60,0.5,120,60,0.5,200,60,0.5]}]}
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

    /// Clicks at a screen point with the mouse (move, press, release, one more frame).
    fn click_at(ed: &mut Editor, ctx: &egui::Context, pos: Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame_with(ed, ctx, vec![egui::Event::PointerMoved(pos)], vec![]);
        frame_with(ed, ctx, vec![button(true)], vec![]);
        frame_with(ed, ctx, vec![button(false)], vec![]);
        frame_with(ed, ctx, vec![], vec![]);
    }

    /// Ctrl + wheel (or a pinch) on the sheet by `factor`.
    fn zoom_sheet(ed: &mut Editor, ctx: &egui::Context, factor: f32) {
        let at = ed
            .comment
            .as_ref()
            .unwrap()
            .ink
            .canvas_rect
            .unwrap()
            .center();
        frame_with(ed, ctx, vec![egui::Event::PointerMoved(at)], vec![]);
        frame_with(ed, ctx, vec![egui::Event::Zoom(factor)], vec![]);
        frame_with(ed, ctx, vec![], vec![]);
    }

    /// User wish 2026-12-12: zoom into the sheet, never below 100 %; the badge goes back; the page behind stays.
    #[test]
    fn the_sheet_zooms_between_100_percent_and_its_maximum_and_the_badge_goes_back() {
        let (mut ed, ctx) = open_sheet();
        let page_zoom = ed.zoom;
        zoom_sheet(&mut ed, &ctx, 0.5);
        assert_eq!(ed.comment.as_ref().unwrap().zoom, 1.0, "not below 100 %");
        zoom_sheet(&mut ed, &ctx, 2.0);
        let draft = ed.comment.as_ref().unwrap();
        assert!((draft.zoom - 2.0).abs() < 0.01, "{}", draft.zoom);
        assert_eq!(ed.zoom, page_zoom, "the page behind does not zoom");
        // The sheet still covers its box: nothing beside the paper shows.
        let ink = &draft.ink;
        let rect = ink.canvas_rect.unwrap();
        let view = ink.view(rect);
        assert!(view.to_screen(0.0, 0.0).x <= rect.left() + 0.5);
        assert!(view.to_screen(0.0, 0.0).y <= rect.top() + 0.5);
        for _ in 0..4 {
            zoom_sheet(&mut ed, &ctx, 4.0);
        }
        assert!((ed.comment.as_ref().unwrap().zoom - SHEET_MAX_ZOOM).abs() < 0.01);
        let back = PROBE
            .with(|p| p.borrow().get("zoom out").copied())
            .expect("badge shown");
        click_at(&mut ed, &ctx, back.center());
        let draft = ed.comment.as_ref().unwrap();
        assert_eq!((draft.zoom, draft.view), (1.0, None));
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let ink = &ed.comment.as_ref().unwrap().ink;
        assert!(
            (ink.zoom - ink.locked_view.unwrap()).abs() < 1e-3,
            "100 % again"
        );
    }

    /// User wish 2026-12-12: resizing a zoomed sheet shows more of it at the same zoom; at its bottom right the sheet
    /// itself grows, and back at 100 % the box takes that size. Reopening is always at 100 %.
    #[test]
    fn resizing_a_zoomed_sheet_shows_more_and_grows_it_at_its_edge() {
        let (mut ed, ctx) = open_sheet();
        zoom_sheet(&mut ed, &ctx, 2.0);
        let size = ed.comment.as_ref().unwrap().size;
        let draft = ed.comment.as_mut().unwrap();
        // Top left view, the box a bit larger: the visible part grows, the sheet not (it still reaches).
        draft.pan = Vec2::ZERO;
        Editor::resize_comment_box(draft, [size[0] + 40.0, size[1]]);
        assert_eq!(draft.size, size, "the sheet keeps its size");
        assert_eq!(draft.view, Some([size[0] + 40.0, size[1]]));
        assert_eq!(draft.zoom, 2.0);
        // At the bottom right of the sheet: the sheet grows with the box.
        draft.pan = vec2((size[0] / 2.0) as f32, (size[1] / 2.0) as f32);
        Editor::resize_comment_box(draft, [size[0] + 100.0, size[1] + 60.0]);
        assert_eq!(draft.size, [size[0] + 50.0, size[1] + 30.0]);
        assert_eq!(draft.ink.page_ref().w, size[0] + 50.0);
        // Back to 100 %: the box is the grown sheet.
        let back = PROBE.with(|p| p.borrow().get("zoom out").copied());
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let back = PROBE
            .with(|p| p.borrow().get("zoom out").copied())
            .or(back)
            .unwrap();
        click_at(&mut ed, &ctx, back.center());
        let draft = ed.comment.as_ref().unwrap();
        assert_eq!(draft.view, None);
        assert_eq!(draft.box_size(), [size[0] + 50.0, size[1] + 30.0]);
        // Closed zoomed and reopened: 100 %, with the grown size kept.
        zoom_sheet(&mut ed, &ctx, 3.0);
        assert!(ed.comment.as_ref().unwrap().zoom > 1.0);
        ed.finish_open_comment().unwrap();
        assert!(ed.open_comment_at(120.0, 140.0));
        let draft = ed.comment.as_ref().unwrap();
        assert_eq!((draft.zoom, draft.view), (1.0, None));
        assert_eq!(draft.size, [size[0] + 50.0, size[1] + 30.0]);
    }

    /// User report 2026-12-12: while resizing, the sheet showed only blank paper (its laid-out strokes were thrown
    /// away every frame, and a moving window only moves laid-out strokes).
    #[test]
    fn resizing_keeps_the_laid_out_strokes() {
        let (mut ed, ctx) = open_sheet();
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let a = sheet.left_top() + vec2(40.0, 60.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, a),
                pen(Phase::Move, a + vec2(50.0, 20.0)),
                pen(Phase::Up, a + vec2(52.0, 21.0)),
            ],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(!ed.comment.as_ref().unwrap().ink.cache.is_empty());
        let draft = ed.comment.as_mut().unwrap();
        let size = draft.size;
        Editor::resize_comment_box(draft, [size[0] + 30.0, size[1] + 30.0]);
        assert!(!draft.ink.cache.is_empty(), "strokes stay laid out");
    }

    /// User wish 2026-12-12: the lasso works on the sheet like on the page, with its bar, Delete and Ctrl+Z.
    #[test]
    fn the_lasso_selects_on_the_sheet_and_delete_and_undo_act_there() {
        let (mut ed, ctx) = open_sheet();
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let a = sheet.left_top() + vec2(60.0, 60.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, a),
                pen(Phase::Move, a + vec2(40.0, 10.0)),
                pen(Phase::Up, a + vec2(42.0, 11.0)),
            ],
        );
        assert_eq!(ed.comment.as_ref().unwrap().ink.elements().len(), 1);
        ed.select_tool(Tool::Lasso);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.comment.as_ref().unwrap().ink.tool == Tool::Lasso);
        // A loop around the stroke.
        let (l, t) = (a.x - 25.0, a.y - 25.0);
        let (r, b) = (a.x + 70.0, a.y + 40.0);
        let lasso = [
            pos2(l, t),
            pos2(r, t),
            pos2(r, b),
            pos2(l, b),
            pos2(l, t + 2.0),
        ];
        let mut samples = vec![pen(Phase::Down, lasso[0])];
        for p in &lasso[1..lasso.len() - 1] {
            samples.push(pen(Phase::Move, *p));
        }
        samples.push(pen(Phase::Up, lasso[lasso.len() - 1]));
        frame_with(&mut ed, &ctx, vec![], samples);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let ink = &ed.comment.as_ref().unwrap().ink;
        assert_eq!(ink.sel.len(), 1, "the stroke is selected");
        assert!(ink.sel_bar.is_some(), "with its bar");
        assert!(ed.sel.is_empty(), "nothing on the page");
        let delete = super::super::test_util::key(egui::Key::Delete, Default::default());
        frame_with(&mut ed, &ctx, vec![delete], vec![]);
        assert!(
            ed.comment.as_ref().unwrap().ink.elements().is_empty(),
            "Delete on the sheet"
        );
        let undo = super::super::test_util::key(egui::Key::Z, egui::Modifiers::COMMAND);
        frame_with(&mut ed, &ctx, vec![undo], vec![]);
        assert_eq!(
            ed.comment.as_ref().unwrap().ink.elements().len(),
            1,
            "Ctrl+Z on the sheet"
        );
        assert!(ed.comment.is_some());
    }

    /// User wish 2026-12-12: the sheet's background button and the ribbon open the page background dialog for the
    /// sheet; template, spacing and paper color are kept with the comment.
    #[test]
    fn the_page_background_dialog_sets_the_sheets_background() {
        let (mut ed, ctx) = open_sheet();
        let button = PROBE.with(|p| p.borrow()["background"]);
        click_at(&mut ed, &ctx, button.center());
        assert!(
            ed.comment.as_ref().unwrap().ink.media.bg_dialog.is_some(),
            "dialog for the sheet"
        );
        assert!(ed.media.bg_dialog.is_none(), "not for the page");
        // What "Übernehmen" applies: dotted, 7 mm, a paper color.
        {
            let ink = &mut ed.comment.as_mut().unwrap().ink;
            ink.media.bg_dialog = None;
            kritzel_core::page_template::set_range_spaced(
                &mut ink.file.meta,
                0,
                0,
                "DOTS",
                Some(19.84),
            )
            .unwrap();
            kritzel_core::page_template::set_range_paper(&mut ink.file.meta, 0, 0, Some(0xfff8dc))
                .unwrap();
        }
        // The ribbon's paper color and templates act on the sheet too.
        assert!(std::ptr::eq(
            ed.sheet_or_active(),
            &*ed.comment.as_ref().unwrap().ink
        ));
        ed.finish_open_comment().unwrap();
        let [Element::Comment(c)] = ed.elements() else {
            panic!("comment missing");
        };
        assert_eq!(comments::sheet_template(c), "DOTS");
        assert!(ed.open_comment_at(120.0, 140.0));
        let page = ed.comment.as_ref().unwrap().ink.page_ref().clone();
        assert_eq!(page.tpl, "DOTS");
        assert_eq!(kritzel_core::page_template::spacing(&page), 19.84);
        assert_eq!(kritzel_core::page_template::paper(&page), Some(0xfff8dc));
        ed.finish_open_comment().unwrap();
        assert!(
            std::ptr::eq(ed.sheet_or_active(), &ed),
            "without a comment: the page"
        );
    }

    /// User report 2026-12-12: hover dot and tool preview on the sheet follow the settings.
    #[test]
    fn hover_dot_and_tool_preview_on_the_sheet_follow_the_settings() {
        let (mut ed, ctx) = open_sheet();
        ed.hover_marker = false;
        ed.hover_dot = false;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let ink = &ed.comment.as_ref().unwrap().ink;
        assert!(!ink.hover_marker && !ink.hover_dot);
        ed.hover_dot = true;
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.comment.as_ref().unwrap().ink.hover_dot);
    }

    /// User wish 2026-12-12: a screen clip lands on the open sheet, and its picture is saved with the notebook.
    #[test]
    fn a_screen_clip_goes_on_the_open_sheet_and_its_picture_is_kept() {
        let (mut ed, ctx) = open_sheet();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(8, 6, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        ed.insert_screen_clip(png.clone(), 1.0).unwrap();
        let ink = &ed.comment.as_ref().unwrap().ink;
        let [Element::Image(image)] = ink.elements() else {
            panic!("{:?}", ink.elements());
        };
        let name = format!("images/{}", image.file);
        assert!(ed.file.entry(&name).is_none(), "only on the sheet so far");
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.finish_open_comment().unwrap();
        assert_eq!(
            ed.file.entry(&name),
            Some(png.as_slice()),
            "kept with the notebook"
        );
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert!(reopened.entry(&name).is_some());
        // Reopened, the sheet has the picture again.
        assert!(ed.open_comment_at(120.0, 140.0));
        assert!(ed.comment.as_ref().unwrap().ink.file.entry(&name).is_some());
    }

    /// User report 2026-12-12: the lasso held on the pen button works on the sheet and returns to the pen.
    #[test]
    fn the_lasso_held_on_the_pen_button_works_on_the_sheet() {
        let (mut ed, ctx) = open_sheet();
        ed.pen_action("LASSO", Some(true)).unwrap();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(
            ed.comment.as_ref().unwrap().ink.tool == Tool::Lasso,
            "held: lasso on the sheet"
        );
        assert!(ed.tool == Tool::Pen("BALLPOINT"), "the page keeps its pen");
        ed.pen_action("LASSO", Some(false)).unwrap();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.comment.as_ref().unwrap().ink.tool == Tool::Pen("BALLPOINT"));
        // A tool chosen on the toolbar still reaches the sheet.
        ed.select_tool(Tool::Text);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.comment.as_ref().unwrap().ink.tool == Tool::Text);
    }

    /// User wish 2026-12-12: with a comment open the page behind can be panned; once the comment's marker has left
    /// the window, the comment is saved and closed.
    #[test]
    fn the_page_behind_pans_and_the_comment_closes_when_its_marker_is_gone() {
        let (mut ed, ctx) = open_sheet();
        ed.comment.as_mut().unwrap().text = "Neu".into();
        let canvas = ed.canvas_rect.unwrap();
        let start = canvas.left_bottom() + vec2(30.0, -40.0);
        assert!(!ed.comment.as_ref().unwrap().covers(start));
        let drag = |ed: &mut Editor, dy: f32| {
            frame_with(ed, &ctx, vec![], vec![pen(Phase::Down, start)]);
            for k in 1..=4 {
                frame_with(
                    ed,
                    &ctx,
                    vec![],
                    vec![pen(Phase::Move, start + vec2(0.0, dy * k as f32 / 4.0))],
                );
            }
            frame_with(
                ed,
                &ctx,
                vec![],
                vec![pen(Phase::Up, start + vec2(0.0, dy))],
            );
            frame_with(ed, &ctx, vec![], vec![]);
        };
        let before = ed.offset;
        drag(&mut ed, -40.0);
        assert!(
            ed.offset.y < before.y - 20.0,
            "panned: {:?} -> {:?}",
            before,
            ed.offset
        );
        assert!(ed.comment.is_some(), "still open while its marker shows");
        assert!(
            ed.elements()
                .iter()
                .all(|e| !matches!(e, Element::Stroke(_))),
            "no ink on the page"
        );
        drag(&mut ed, -400.0);
        assert!(
            ed.comment.is_none(),
            "closed once the marker left the window"
        );
        assert!(
            matches!(ed.elements(), [Element::Comment(c)] if c.text.as_deref() == Some("Neu")),
            "and saved"
        );
    }

    /// User wish 2026-12-12: the "⋯" menu is gone; the cross beside "Fertig" closes without the changes.
    #[test]
    fn the_cross_discards_the_changes_of_this_edit() {
        let (mut ed, ctx) = open_sheet();
        ed.comment.as_mut().unwrap().text = "Verworfen".into();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let cross = PROBE.with(|p| p.borrow()["discard"]);
        click_at(&mut ed, &ctx, cross.center());
        assert!(ed.comment.is_none());
        assert!(matches!(ed.elements(), [Element::Comment(c)] if c.text.as_deref() == Some("Alt")));
    }

    /// User wish 2026-12-12: the clip frame works on the sheet and on the page behind; either clip lands on the
    /// shared clipboard, ready to paste into the comment.
    #[test]
    fn the_clip_frame_works_on_the_sheet_and_on_the_page_behind() {
        use super::super::quick_clip::ClipMode;
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"c","id":"note","x":40,"y":30,"n":1,"text":"Alt"},
                {"t":"s","id":"page-ink","c":-16777216,"w":2,"pen":"BALLPOINT","p":[480,470,1,540,490,1]}
            ]),
            Tool::Pen("BALLPOINT"),
        );
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.open_comment_at(40.0, 30.0));
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // A stroke on the sheet.
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let a = sheet.left_top() + vec2(60.0, 60.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, a),
                pen(Phase::Move, a + vec2(30.0, 8.0)),
                pen(Phase::Up, a + vec2(31.0, 8.0)),
            ],
        );
        let frame_drag = |ed: &mut Editor, from: Pos2, to: Pos2| {
            frame_with(ed, &ctx, vec![], vec![pen(Phase::Down, from)]);
            frame_with(
                ed,
                &ctx,
                vec![],
                vec![pen(Phase::Move, (from + to.to_vec2()) / 2.0)],
            );
            frame_with(ed, &ctx, vec![], vec![pen(Phase::Up, to)]);
            for _ in 0..3 {
                frame_with(ed, &ctx, vec![], vec![]);
            }
        };
        // On the sheet: the clip mode chosen on the page reaches it.
        ed.set_clip_mode(ClipMode::Once);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.comment.as_ref().unwrap().ink.clip_mode, ClipMode::Once);
        frame_drag(&mut ed, a - vec2(20.0, 20.0), a + vec2(60.0, 40.0));
        assert_eq!(
            ed.comment.as_ref().unwrap().ink.elements().len(),
            1,
            "no ink drawn"
        );
        let copied = ed.clipboard.as_ref().expect("clip on the clipboard");
        assert_eq!(copied.elements.len(), 1);
        assert_eq!(
            ed.clip_mode,
            ClipMode::Off,
            "once: off again on the page too"
        );
        // On the page behind, beside the sheet.
        ed.set_clip_mode(ClipMode::Once);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let view = ed.view(ed.canvas_rect.unwrap());
        let (l, t) = (view.to_screen(460.0, 455.0), view.to_screen(560.0, 505.0));
        let canvas = ed.canvas_rect.unwrap();
        assert!(
            canvas.contains(l) && canvas.contains(t),
            "{canvas:?} {l:?} {t:?}"
        );
        let draft = ed.comment.as_ref().unwrap();
        assert!(
            !draft.covers(l) && !draft.covers(t),
            "{:?}",
            draft.sheet_rect()
        );
        frame_drag(&mut ed, l, t);
        // The page's clips are collected in `editor_ui` (not run by these test frames).
        ed.collect_quick_clips(&ctx);
        assert!(ed.comment.is_some(), "the comment stays open");
        let copied = ed.clipboard.as_ref().unwrap();
        assert!(
            matches!(copied.elements.as_slice(), [Element::Stroke(s)] if s.id == "page-ink"),
            "{:?}",
            copied.elements
        );
        // Pasted into the comment (Ctrl+V with the pointer over the sheet).
        let over = sheet.center();
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(over)], vec![]);
        ed.comment.as_mut().unwrap().ink.pending_clipboard =
            Some(super::super::clipboard::ClipboardAction::Paste);
        for _ in 0..4 {
            frame_with(&mut ed, &ctx, vec![], vec![]);
        }
        frame_with(
            &mut ed,
            &ctx,
            vec![egui::Event::Paste(String::new())],
            vec![],
        );
        for _ in 0..3 {
            frame_with(&mut ed, &ctx, vec![], vec![]);
        }
        assert_eq!(
            ed.comment.as_ref().unwrap().ink.elements().len(),
            2,
            "pasted on the sheet"
        );
    }

    /// User wish 2026-12-12: no comment inside a comment; the sheet's own menu (right click) shows.
    #[test]
    fn the_sheet_offers_no_comment_and_its_menu_opens() {
        let (mut ed, ctx) = open_sheet();
        let sheet = ed.comment.as_ref().unwrap().ink.canvas_rect.unwrap();
        let a = sheet.left_top() + vec2(60.0, 60.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, a),
                pen(Phase::Move, a + vec2(30.0, 8.0)),
                pen(Phase::Up, a + vec2(31.0, 8.0)),
            ],
        );
        {
            let ink = &mut ed.comment.as_mut().unwrap().ink;
            ink.sel = vec![ink.elements()[0].id().unwrap().to_owned()];
            let layout = ink.sel_layout();
            assert!(
                layout
                    .more
                    .iter()
                    .all(|e| e.item != kritzel_core::selection_bar::MoreItem::Comment)
            );
        }
        assert!(ed.sel.is_empty(), "the page is untouched");
        // Right click on the sheet: its canvas menu opens (it used to stay invisible and block the sheet).
        let at = sheet.center() + vec2(0.0, 40.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        frame_with(&mut ed, &ctx, vec![egui::Event::PointerMoved(at)], vec![]);
        frame_with(&mut ed, &ctx, vec![button(true)], vec![]);
        frame_with(&mut ed, &ctx, vec![button(false)], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(
            ed.comment.as_ref().unwrap().ink.pointer.menu.is_some(),
            "menu state on the sheet"
        );
        fn has_text(shapes: &[egui::Shape], text: &str) -> bool {
            shapes.iter().any(|shape| match shape {
                egui::Shape::Vec(list) => has_text(list, text),
                egui::Shape::Text(t) => t.galley.text() == text,
                _ => false,
            })
        }
        let out = frame_with(&mut ed, &ctx, vec![], vec![]);
        let paste = crate::i18n::tx("Text schreiben");
        let shown = out
            .shapes
            .iter()
            .any(|c| has_text(std::slice::from_ref(&c.shape), &paste));
        assert!(shown, "and shown");
        // Esc closes the menu, not the comment.
        frame_with(
            &mut ed,
            &ctx,
            vec![super::super::test_util::key(
                egui::Key::Escape,
                Default::default(),
            )],
            vec![],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert!(ed.comment.is_some());
    }
}
