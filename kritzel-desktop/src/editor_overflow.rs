//! Ink that runs over the edge of its page onto a neighbouring page (continuous view, comment pages beside a page).
//! It stays on the page it was drawn on, but the eraser, the lasso and a selecting tap reach it from the page it lies
//! over (user report 2026-12-11: such a stroke could only be erased or selected from its own page). The gesture then
//! switches to the stroke's page and erases or selects there, with that page's undo.
//!
//! - Press with the eraser or the lasso: ink of another drawn page right under it wins over the page under the press.
//! - Eraser swept from empty paper: while it has erased nothing yet, it moves to the page whose ink it reaches.
//! - Lasso that encloses nothing of its page: it selects the enclosed ink of another drawn page.
//! - A selection is dragged from wherever it lies, also over another page.
//! - A text box works the same (user report 2026-12-15): a tap that opens or selects (text tool, mouse, hand, finger)
//!   on a box running over from another page goes to that page, and a selection rectangle reaches it like the lasso.
//!   The open box and its bar belong to their page wherever they lie.
//!
//! Speed: nothing in the pen path (the pen writes on the page under it as before). Only eraser and lasso presses in a
//! view with several pages look at the other drawn pages, and only at their elements that leave their page. Those are
//! found once per page and cached; the entry of a page is dropped when it stops being the current one (only the
//! current page is edited), and the current page itself is never cached.

use super::*;
use kritzel_core::geom::Bounds;
use kritzel_core::selection::{Scene, SelectionOptions};
use std::sync::Arc;

/// The elements of one page that leave the page, as a scene for hit tests (page points of that page).
#[derive(Clone)]
pub(super) struct PageOverflow {
    /// Address and length of the page's element list when it was computed.
    key: (usize, usize),
    /// Everything that leaves the page together; `None` when nothing does.
    area: Option<Bounds>,
    scene: Option<Arc<Scene>>,
}

/// Another page the running eraser may still move to: its index, its origin relative to the current page (page
/// points) and the area of its ink that leaves the page.
#[derive(Clone, Copy)]
pub(super) struct Reach {
    page: usize,
    shift: (f64, f64),
    area: Bounds,
}

impl Editor {
    /// Overflowing elements of page `j` (cached for every page but the current one).
    fn overflow_of(&mut self, j: usize) -> Option<PageOverflow> {
        let page = self.file.meta.pages.get(j)?;
        let (w, h) = (page.w, page.h);
        let elements = &self.file.pages.get(&page.id)?.elements;
        let key = (elements.as_ptr() as usize, elements.len());
        if j != self.page
            && let Some(cached) = self.overflow_cache.get(&page.id)
            && cached.key == key
        {
            return Some(cached.clone());
        }
        // A point beyond the edge counts; ink that only touches it does not.
        let margin = 1.0;
        let outside: Vec<(Element, Bounds)> = elements
            .iter()
            .filter(|e| !matches!(e, Element::Comment(_)))
            .filter_map(|e| Some((e, kritzel_core::geom::element_bounds(e)?)))
            .filter(|(_, b)| b.l < -margin || b.t < -margin || b.r > w + margin || b.b > h + margin)
            .map(|(e, b)| (e.clone(), b))
            .collect();
        let area = outside.iter().map(|(_, b)| *b).reduce(Bounds::union);
        let scene =
            area.map(|_| Arc::new(Scene::new(outside.into_iter().map(|(e, _)| e).collect())));
        let overflow = PageOverflow { key, area, scene };
        if j != self.page {
            let id = page.id.clone();
            self.overflow_cache.insert(id, overflow.clone());
        }
        Some(overflow)
    }

    /// A page stops being the current one: its cached overflow may be outdated (it could be edited meanwhile).
    pub(super) fn overflow_page_left(&mut self) {
        if let Some(page) = self.file.meta.pages.get(self.page) {
            self.overflow_cache.remove(&page.id);
        }
    }

    /// The other drawn pages (not `except`) with their origin relative to the current page (page points). Pages just
    /// outside the window count too: their ink may reach into it.
    fn overflow_pages(&self, rect: Rect, view: View, except: usize) -> Vec<(usize, (f64, f64))> {
        if !self.multi_view() {
            return Vec::new();
        }
        let zoom = view.zoom.max(0.01);
        self.drawn_pages(rect, view, rect.height())
            .into_iter()
            .filter(|(j, _)| *j != except)
            .map(|(j, v)| {
                let d = (v.origin - view.origin) / zoom;
                (j, (d.x as f64, d.y as f64))
            })
            .collect()
    }

    /// Page whose overflowing ink lies at the point (current page's points) within `reach`, other than `except`.
    /// With `text_only` only a text box counts.
    fn overflow_owner_at(
        &mut self,
        rect: Rect,
        view: View,
        (x, y): (f64, f64),
        reach: f64,
        except: usize,
        text_only: bool,
    ) -> Option<usize> {
        let options = SelectionOptions {
            comments_visible: self.show_comments,
            stroke_tolerance: reach,
            shape_tolerance: reach + 2.0,
            text_tolerance: reach,
            lasso: self.lasso_mode,
            min_target: 0.0,
        };
        // Later pages are drawn on top: their ink wins.
        for (j, (dx, dy)) in self.overflow_pages(rect, view, except).into_iter().rev() {
            let (px, py) = (x - dx, y - dy);
            let Some(overflow) = self.overflow_of(j) else {
                continue;
            };
            if !overflow
                .area
                .is_some_and(|area| area.expanded(reach).contains(px, py))
            {
                continue;
            }
            let Some(id) = overflow
                .scene
                .as_ref()
                .and_then(|scene| scene.tap(px, py, options).map(str::to_owned))
            else {
                continue;
            };
            let text = || {
                self.file
                    .pages
                    .get(&self.file.meta.pages[j].id)
                    .is_some_and(|page| {
                        page.elements
                            .iter()
                            .any(|e| matches!(e, Element::Text(t) if t.id == id))
                    })
            };
            if !text_only || text() {
                return Some(j);
            }
        }
        None
    }

    /// Page a press acts on in a view with several pages: the page under it, unless the current page's open text box
    /// or selection lies there (they are used from anywhere) or, for the eraser and the lasso, ink of another page
    /// lies right there; a press that opens or selects a text box (text tool, selecting mouse) goes to the page of a
    /// box running over to it.
    pub(super) fn page_for_press(
        &mut self,
        rect: Rect,
        view: View,
        pos: Pos2,
        eraser: bool,
        src: crate::pen::Source,
    ) -> usize {
        if self
            .text_edit
            .as_ref()
            .is_some_and(|draft| draft.covers(pos))
        {
            return self.page;
        }
        let under = self.page_at_screen(rect, pos);
        let picks_text = !eraser && (self.tool == Tool::Text || self.mouse_selects(src));
        if under == self.page && !(eraser || self.tool == Tool::Lasso || picks_text) {
            return under;
        }
        let (x, y) = view.to_page(pos);
        let (x, y) = (x as f64, y as f64);
        let zoom = view.zoom.max(0.01) as f64;
        if under != self.page
            && self
                .sel_bounds()
                .is_some_and(|b| b.expanded(8.0 / zoom).contains(x, y))
        {
            return self.page;
        }
        if picks_text {
            return self
                .overflow_owner_at(rect, view, (x, y), 6.0 / zoom, under, true)
                .unwrap_or(under);
        }
        if !(eraser || self.tool == Tool::Lasso) {
            return under;
        }
        let reach = if eraser {
            self.eraser_radius * self.page_scale()
        } else {
            6.0 / zoom
        };
        self.overflow_owner_at(rect, view, (x, y), reach, under, false)
            .unwrap_or(under)
    }

    /// Page of a text box running over from another page under a press of the hand or a finger (they select a box
    /// with a tap), if it is not the page under the press.
    pub(super) fn text_owner_for_tap(
        &mut self,
        rect: Rect,
        view: View,
        pos: Pos2,
    ) -> Option<usize> {
        let under = self.page_at_screen(rect, pos);
        let (x, y) = view.to_page(pos);
        let zoom = view.zoom.max(0.01) as f64;
        self.overflow_owner_at(rect, view, (x as f64, y as f64), 6.0 / zoom, under, true)
    }

    /// Eraser pressed: the other drawn pages with ink beyond their edge, which the sweep may still move to.
    pub(super) fn begin_overflow_reach(&mut self, rect: Rect, view: View) {
        self.erase_reach.clear();
        for (page, shift) in self.overflow_pages(rect, view, self.page) {
            if let Some(area) = self.overflow_of(page).and_then(|o| o.area) {
                self.erase_reach.push(Reach { page, shift, area });
            }
        }
    }

    /// Running eraser that has erased nothing yet at a point (current page's points): the page whose overflowing ink
    /// it reaches there, if it is another one.
    pub(super) fn eraser_reach_page(&mut self, x: f64, y: f64) -> Option<usize> {
        if self.erase_reach.is_empty() || self.erase_session.as_ref().is_none_or(|s| s.changed()) {
            return None;
        }
        let reach = self.eraser_radius * self.page_scale();
        let options = SelectionOptions {
            comments_visible: self.show_comments,
            stroke_tolerance: reach,
            shape_tolerance: reach + 2.0,
            text_tolerance: reach,
            lasso: self.lasso_mode,
            min_target: 0.0,
        };
        for target in self.erase_reach.clone().into_iter().rev() {
            let (px, py) = (x - target.shift.0, y - target.shift.1);
            if !target.area.expanded(reach).contains(px, py) {
                continue;
            }
            let hit = self.overflow_of(target.page).is_some_and(|o| {
                o.scene
                    .as_ref()
                    .is_some_and(|scene| scene.tap(px, py, options).is_some())
            });
            if hit {
                return Some(target.page);
            }
        }
        None
    }

    /// What a lasso (or, with `tap`, a lasso tap) at `poly` (current page's points) catches of the ink that other drawn
    /// pages run over their edge: per page its index, its origin relative to the current page and the ids, without
    /// the kinds switched off for the lasso. Later pages (drawn on top) first.
    fn overflow_lasso_hits(
        &mut self,
        poly: &[f64],
        tap: Option<SelectionOptions>,
    ) -> Vec<(usize, (f64, f64), Vec<String>)> {
        let Some(rect) = self.canvas_rect else {
            return Vec::new();
        };
        let view = self.view(rect);
        let Some(bounds) = poly
            .as_chunks::<2>()
            .0
            .iter()
            .map(|q| Bounds {
                l: q[0],
                t: q[1],
                r: q[0],
                b: q[1],
            })
            .reduce(Bounds::union)
        else {
            return Vec::new();
        };
        let lasso = SelectionOptions {
            comments_visible: self.show_comments,
            lasso: self.lasso_mode,
            ..Default::default()
        };
        let mut hits = Vec::new();
        for (j, (dx, dy)) in self.overflow_pages(rect, view, self.page).into_iter().rev() {
            let Some(overflow) = self.overflow_of(j) else {
                continue;
            };
            let (Some(area), Some(scene)) = (overflow.area, overflow.scene.as_ref()) else {
                continue;
            };
            let moved = Bounds {
                l: bounds.l - dx,
                t: bounds.t - dy,
                r: bounds.r - dx,
                b: bounds.b - dy,
            };
            let reach = tap.map_or(0.0, |o| o.stroke_tolerance + o.min_target);
            if !area.expanded(reach).intersects(&moved) {
                continue;
            }
            let ids: Vec<String> = match tap {
                Some(options) => scene
                    .tap(poly[0] - dx, poly[1] - dy, options)
                    .map(|id| vec![id.to_owned()])
                    .unwrap_or_default(),
                None => {
                    let shifted: Vec<f64> = poly
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .flat_map(|q| [q[0] - dx, q[1] - dy])
                        .collect();
                    scene
                        .lasso(&shifted, lasso)
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                }
            };
            // What the lasso selects (tool row): kinds switched off are left out, as on its own page.
            let page_id = &self.file.meta.pages[j].id;
            let Some(page) = self.file.pages.get(page_id) else {
                continue;
            };
            let ids = self.select_filter.keep(&page.elements, ids);
            if !ids.is_empty() {
                hits.push((j, (dx, dy), ids));
            }
        }
        hits
    }

    /// What a selection rectangle (`area`, current page's points) touches of the ink and boxes other drawn pages run
    /// over their edge, like [`Self::overflow_lasso_hits`].
    fn overflow_rect_hits(&mut self, area: Bounds) -> Vec<(usize, (f64, f64), Vec<String>)> {
        let Some(rect) = self.canvas_rect else {
            return Vec::new();
        };
        let view = self.view(rect);
        let comments_visible = self.show_comments;
        let mut hits = Vec::new();
        for (j, (dx, dy)) in self.overflow_pages(rect, view, self.page).into_iter().rev() {
            let Some(overflow) = self.overflow_of(j) else {
                continue;
            };
            let moved = Bounds {
                l: area.l - dx,
                t: area.t - dy,
                r: area.r - dx,
                b: area.b - dy,
            };
            if !overflow.area.is_some_and(|a| a.intersects(&moved)) {
                continue;
            }
            let page_id = &self.file.meta.pages[j].id;
            let Some(page) = self.file.pages.get(page_id) else {
                continue;
            };
            let (w, h) = (self.file.meta.pages[j].w, self.file.meta.pages[j].h);
            // Only what leaves its page and lies in the rectangle where it is over the other page.
            let ids: Vec<String> = page
                .elements
                .iter()
                .filter(|e| kritzel_core::selection::kind_selectable(e, comments_visible))
                .filter_map(|e| Some((e.id()?, kritzel_core::selection::bounds(e)?)))
                .filter(|(_, b)| b.l < -1.0 || b.t < -1.0 || b.r > w + 1.0 || b.b > h + 1.0)
                .filter(|(_, b)| b.intersects(&moved))
                .map(|(id, _)| id.to_owned())
                .collect();
            if !ids.is_empty() {
                hits.push((j, (dx, dy), ids));
            }
        }
        hits
    }

    /// Selection rectangle that selected nothing on its page: what it touches of another drawn page that runs over to
    /// it (a text box, ink), selected on that page. `true` if it did.
    pub(super) fn rect_overflow(&mut self, area: Bounds) -> bool {
        let hits = self.overflow_rect_hits(area);
        self.select_overflow(hits)
    }

    /// Selection rectangle that selected something of its page and also touches what runs over from other pages:
    /// that joins the page and the selection, as with the lasso.
    pub(super) fn rect_take_over(&mut self, area: Bounds) -> Vec<String> {
        let hits = self.overflow_rect_hits(area);
        self.take_over(hits)
    }

    /// Lasso that selected nothing on its page: the enclosed (or tapped) ink of another drawn page, which then becomes
    /// the current page with that selection (the ink stays on its page). `true` if it did.
    pub(super) fn lasso_overflow(&mut self, poly: &[f64], tap: Option<SelectionOptions>) -> bool {
        let hits = self.overflow_lasso_hits(poly, tap);
        self.select_overflow(hits)
    }

    /// The first page of `hits` becomes current with its ids selected.
    fn select_overflow(&mut self, hits: Vec<(usize, (f64, f64), Vec<String>)>) -> bool {
        let Some((j, _, ids)) = hits.into_iter().next() else {
            return false;
        };
        self.go_aligned(j, super::scroll::Align::Keep);
        self.sel = ids;
        self.grow_selection();
        self.pinch_selection.clone_from(&self.sel);
        true
    }

    /// Lasso that selected ink of its page and also encloses ink running over from other pages (user report
    /// 2026-12-11: only the current page's lines were selected). A selection lives on one page, so that ink moves onto
    /// the current page, at the same place on screen, as one undo step that also puts it back on its page. Returns
    /// the ids taken over, to add to the selection.
    pub(super) fn lasso_take_over(&mut self, poly: &[f64]) -> Vec<String> {
        let hits = self.overflow_lasso_hits(poly, None);
        self.take_over(hits)
    }

    /// A text box (`w` × `h`) dragged in a view with several pages was dropped. It belongs to the page under its
    /// centre (user report 2026-12-15: a box could no longer be dragged onto another page): moved into that page's
    /// points and kept on it, together with the comments on it, as one undo step; the box stays selected there.
    /// Dropped on its own page or beside every page, it is kept on its own page.
    pub(super) fn drop_text_box(&mut self, w: f64, h: f64) {
        let (Some(rect), Some(draft)) = (self.canvas_rect, self.text_edit.as_ref()) else {
            return;
        };
        let view = self.view(rect);
        let (x, y) = (draft.value.x, draft.value.y);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let inside = |page: &kritzel_core::model::PageRef, x: f64, y: f64| {
            page.endless != Some(true) && x >= 0.0 && y >= 0.0 && x <= page.w && y <= page.h
        };
        let target = (!inside(self.page_ref(), cx, cy))
            .then(|| {
                self.overflow_pages(rect, view, self.page)
                    .into_iter()
                    .find(|&(j, (dx, dy))| inside(&self.file.meta.pages[j], cx - dx, cy - dy))
            })
            .flatten();
        let Some((j, (dx, dy))) = target else {
            // Its own page: back onto it.
            if !self.is_endless_page() {
                let page = self.page_ref();
                let (px, py) =
                    kritzel_core::text::geometry::keep_on_page(x, y, w, h, page.w, page.h);
                if let Some(draft) = &mut self.text_edit {
                    draft.value.x = round2(px);
                    draft.value.y = round2(py);
                }
            }
            return;
        };
        // Commit the box where it was dropped, then move it with its comments; both as one step.
        let before = self.elements().to_vec();
        let steps = self.undo.len();
        let existing = draft.existing.as_ref().map(|t| t.id.clone());
        let count = self.elements().len();
        self.finish_text();
        self.undo.truncate(steps);
        let id = existing.or_else(|| {
            (self.elements().len() > count)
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
        let Some((bx, by)) = self.elements().iter().find_map(|e| match e {
            Element::Text(t) if t.id == id => Some((t.x, t.y)),
            _ => None,
        }) else {
            return;
        };
        let target = &self.file.meta.pages[j];
        let (nx, ny) =
            kritzel_core::text::geometry::keep_on_page(bx - dx, by - dy, w, h, target.w, target.h);
        let target_id = target.id.clone();
        let goes = |e: &Element| match e {
            Element::Text(t) => t.id == id,
            Element::Comment(c) => match kritzel_core::comments::anchor(c) {
                Some(kritzel_core::comments::Anchor::Text { id: of, .. }) => of == id,
                Some(kritzel_core::comments::Anchor::Elements { ids }) => ids == [id.clone()],
                _ => false,
            },
            _ => false,
        };
        let (moving, rest): (Vec<Element>, Vec<Element>) =
            self.elements().iter().cloned().partition(|e| goes(e));
        let ids: Vec<String> = moving
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        let shift = kritzel_core::selection::Command::Transform {
            transform: kritzel_core::selection::Transform {
                dx: round2(nx) - bx,
                dy: round2(ny) - by,
                ..Default::default()
            },
        };
        let Ok(moved) = kritzel_core::selection::apply(&moving, &ids, &shift) else {
            return;
        };
        let before_target = self
            .file
            .pages
            .get(&target_id)
            .map(|p| p.elements.clone())
            .unwrap_or_default();
        *self.elements_mut() = rest;
        self.other_page_elements_mut(&target_id).extend(moved);
        self.undo.push(PageEdit::Group(vec![
            PageEdit::Other(
                target_id,
                kritzel_core::history::ElementEdit::Replace(before_target),
            ),
            kritzel_core::history::ElementEdit::Replace(before).into(),
        ]));
        self.redo.clear();
        self.page_redo.clear();
        self.dirty = true;
        self.invalidate_shapes();
        self.go_aligned(j, super::scroll::Align::Keep);
        // Still selected, now on its new page (`adopt_text_selection`).
        self.sel = vec![id];
    }

    /// Moves the `hits` of other pages onto the current page at the same place on screen, one undo step; returns
    /// their ids.
    fn take_over(&mut self, hits: Vec<(usize, (f64, f64), Vec<String>)>) -> Vec<String> {
        if hits.is_empty() {
            return Vec::new();
        }
        let mut edits = Vec::new();
        let mut taken: Vec<Element> = Vec::new();
        for (j, (dx, dy), ids) in hits {
            let page_id = self.file.meta.pages[j].id.clone();
            let Some(before) = self.file.pages.get(&page_id).map(|p| p.elements.clone()) else {
                continue;
            };
            // Into the current page's points: shifted by the distance between the two page origins.
            let shift = kritzel_core::selection::Command::Transform {
                transform: kritzel_core::selection::Transform {
                    dx,
                    dy,
                    ..Default::default()
                },
            };
            let Ok(shifted) = kritzel_core::selection::apply(&before, &ids, &shift) else {
                continue;
            };
            let chosen = |e: &Element| e.id().is_some_and(|id| ids.iter().any(|s| s == id));
            taken.extend(shifted.into_iter().filter(|e| chosen(e)));
            let rest: Vec<Element> = before.iter().filter(|e| !chosen(e)).cloned().collect();
            *self.other_page_elements_mut(&page_id) = rest;
            edits.push(PageEdit::Other(
                page_id,
                kritzel_core::history::ElementEdit::Replace(before),
            ));
        }
        if taken.is_empty() {
            return Vec::new();
        }
        let ids: Vec<String> = taken
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        let len = self.elements().len();
        self.elements_mut().extend(taken);
        edits.push(kritzel_core::history::ElementEdit::RemoveSuffix(len).into());
        self.undo.push(PageEdit::Group(edits));
        self.redo.clear();
        self.dirty = true;
        self.invalidate_shapes();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_pages, frame_with, pen, touch};
    use super::*;
    use crate::pen::Phase;

    fn frame(ed: &mut Editor, ctx: &egui::Context, samples: Vec<crate::pen::Sample>) {
        frame_with(ed, ctx, vec![], samples);
    }

    /// Continuous view over three pages with a stroke on page 2 that runs up over the gap onto page 1 (user report
    /// 2026-12-11). The view shows the bottom of page 1 and the top of page 2; page 1 is current.
    fn overflowing_stroke(tool: Tool) -> (Editor, egui::Context) {
        let mut ed = editor_pages(3, tool);
        ed.scroll_pages = true;
        // Page points of page 2: three of four points lie above it, beyond the gap, over page 1.
        let stroke = serde_json::json!({
            "t": "s", "id": "over", "pen": "BALLPOINT", "c": -16776961, "w": 3.0,
            "p": [100.0, 40.0, 0.5, 150.0, -60.0, 0.5, 200.0, -160.0, 0.5, 250.0, -260.0, 0.5]
        });
        ed.file.pages.get_mut("p2").unwrap().elements =
            vec![serde_json::from_value(stroke).unwrap()];
        let ctx = egui::Context::default();
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        // Top of page 2 a little below the window center, so page 1 is current (it is under the center).
        let lay = ed.doc_layout();
        let rect = ed.canvas_rect.unwrap();
        let (_, y0) = lay.origin(ed.page);
        let (_, y1) = lay.origin(1);
        ed.offset.y = rect.height() * 0.5 + 120.0 - (y1 - y0) as f32 * ed.zoom;
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 0, "page 1 is current");
        (ed, ctx)
    }

    /// Screen position of a point of page `j`.
    fn screen(ed: &Editor, j: usize, x: f32, y: f32) -> egui::Pos2 {
        let rect = ed.canvas_rect.unwrap();
        let (_, view) = ed
            .drawn_pages(rect, ed.view(rect), 4000.0)
            .into_iter()
            .find(|(i, _)| *i == j)
            .expect("page drawn");
        view.to_screen(x, y)
    }

    fn stroke_left(ed: &Editor) -> bool {
        ed.file.pages["p2"]
            .elements
            .iter()
            .any(|e| e.id() == Some("over"))
    }

    #[test]
    fn the_eraser_erases_ink_that_runs_over_from_another_page() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Eraser);
        let rect = ed.canvas_rect.unwrap();
        let at = screen(&ed, 1, 200.0, -160.0);
        assert_eq!(ed.page_at_screen(rect, at), 0, "the press lies on page 1");
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, at + vec2(2.0, 0.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at + vec2(2.0, 0.0))]);
        assert!(!stroke_left(&ed), "erased from page 1");
        assert_eq!(ed.page, 1, "its own page became current");
        // One undo brings it back.
        ed.do_undo();
        assert!(stroke_left(&ed));
    }

    #[test]
    fn an_eraser_swept_from_empty_paper_moves_to_the_page_of_the_ink() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Eraser);
        let rect = ed.canvas_rect.unwrap();
        // From empty paper on page 1, left of the stroke, sideways across it.
        let from = screen(&ed, 1, 20.0, -160.0);
        let to = screen(&ed, 1, 380.0, -160.0);
        assert_eq!(ed.page_at_screen(rect, from), 0);
        frame(&mut ed, &ctx, vec![pen(Phase::Down, from)]);
        for k in 1..=12 {
            let p = from + (to - from) * (k as f32 / 12.0);
            frame(&mut ed, &ctx, vec![pen(Phase::Move, p)]);
        }
        frame(&mut ed, &ctx, vec![pen(Phase::Up, to)]);
        assert!(!stroke_left(&ed), "the sweep reached it");
    }

    #[test]
    fn the_lasso_selects_ink_that_runs_over_from_another_page() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Lasso);
        let rect = ed.canvas_rect.unwrap();
        // Around the part over page 1 only.
        let corners = [
            (120.0, -300.0),
            (300.0, -300.0),
            (300.0, -40.0),
            (120.0, -40.0),
        ];
        let points: Vec<egui::Pos2> = corners.iter().map(|&(x, y)| screen(&ed, 1, x, y)).collect();
        assert_eq!(ed.page_at_screen(rect, points[0]), 0);
        frame(&mut ed, &ctx, vec![pen(Phase::Down, points[0])]);
        for p in points.iter().skip(1).chain(std::iter::once(&points[0])) {
            frame(&mut ed, &ctx, vec![pen(Phase::Move, *p)]);
        }
        frame(&mut ed, &ctx, vec![pen(Phase::Up, points[0])]);
        assert_eq!(ed.page, 1, "the stroke's page became current");
        assert_eq!(ed.sel, vec!["over".to_string()]);
        // The selection is dragged from where it lies over page 1, the page stays.
        let at = screen(&ed, 1, 200.0, -160.0);
        assert_eq!(ed.page_at_screen(rect, at), 0);
        ed.select_tool(Tool::Pen("BALLPOINT"));
        ed.sel = vec!["over".to_string()];
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, at + vec2(0.0, 30.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at + vec2(0.0, 30.0))]);
        assert_eq!(ed.page, 1, "no switch to page 1");
        assert!(
            ed.file.pages["p1"].elements.is_empty(),
            "the pen did not write on page 1"
        );
    }

    /// User report 2026-12-11: a lasso around lines of the current page and lines running over from the next page
    /// selected only the current page's lines.
    #[test]
    fn a_lasso_over_ink_of_two_pages_selects_all_of_it_in_one_undo_step() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Lasso);
        let own = serde_json::json!({
            "t": "s", "id": "own", "pen": "BALLPOINT", "c": -16776961, "w": 3.0,
            "p": [130.0, 700.0, 0.5, 150.0, 720.0, 0.5, 170.0, 740.0, 0.5]
        });
        ed.file.pages.get_mut("p1").unwrap().elements = vec![serde_json::from_value(own).unwrap()];
        let before_p2 = ed.file.pages["p2"].elements.clone();
        let rect = ed.canvas_rect.unwrap();
        // Around both, in page 1's points (page 2 starts 824 points further down).
        let corners = [
            (100.0, 520.0),
            (320.0, 520.0),
            (320.0, 790.0),
            (100.0, 790.0),
        ];
        let points: Vec<egui::Pos2> = corners.iter().map(|&(x, y)| screen(&ed, 0, x, y)).collect();
        assert_eq!(ed.page_at_screen(rect, points[0]), 0);
        frame(&mut ed, &ctx, vec![pen(Phase::Down, points[0])]);
        for p in points.iter().skip(1).chain(std::iter::once(&points[0])) {
            frame(&mut ed, &ctx, vec![pen(Phase::Move, *p)]);
        }
        frame(&mut ed, &ctx, vec![pen(Phase::Up, points[0])]);
        assert_eq!(ed.page, 0, "the lasso's page stays current");
        let mut sel = ed.sel.clone();
        sel.sort();
        assert_eq!(sel, vec!["over".to_string(), "own".to_string()]);
        // The stroke joined page 1 at the same place: its point at the top of page 2 is 824 points lower on page 1.
        assert!(ed.file.pages["p2"].elements.is_empty());
        let Some(Element::Stroke(moved)) = ed.file.pages["p1"]
            .elements
            .iter()
            .find(|e| e.id() == Some("over"))
        else {
            panic!("stroke on page 1");
        };
        assert_eq!((moved.p[0], moved.p[1]), (100.0, 864.0));
        // One undo puts it back on page 2, unchanged.
        ed.do_undo();
        assert_eq!(ed.file.pages["p2"].elements, before_p2);
        assert_eq!(ed.file.pages["p1"].elements.len(), 1);
        ed.do_redo();
        assert!(ed.file.pages["p2"].elements.is_empty());
        assert_eq!(ed.file.pages["p1"].elements.len(), 2);
    }

    /// Same beside a page: ink of a page that runs over onto its comment page (flipping, the row side by side).
    #[test]
    fn the_eraser_reaches_ink_that_runs_onto_the_comment_page() {
        let mut ed = editor_pages(2, Tool::Eraser);
        ed.file.meta.pages[1]
            .extra
            .insert(kritzel_core::page_attach::ATTACHED_TO.into(), "p1".into());
        let stroke = serde_json::json!({
            "t": "s", "id": "over", "pen": "BALLPOINT", "c": -16776961, "w": 3.0,
            "p": [560.0, 300.0, 0.5, 660.0, 300.0, 0.5, 760.0, 300.0, 0.5]
        });
        ed.file.pages.get_mut("p1").unwrap().elements =
            vec![serde_json::from_value(stroke).unwrap()];
        let ctx = egui::Context::default();
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        assert!(ed.row_view() && ed.page == 0);
        let rect = ed.canvas_rect.unwrap();
        let at = screen(&ed, 0, 720.0, 300.0);
        assert_eq!(
            ed.page_at_screen(rect, at),
            1,
            "the press lies on the comment page"
        );
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, at + vec2(2.0, 0.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at + vec2(2.0, 0.0))]);
        assert!(
            ed.file.pages["p1"].elements.is_empty(),
            "erased from the comment page"
        );
        assert_eq!(ed.page, 0);
    }

    #[test]
    fn the_pen_still_writes_on_the_page_under_it_over_foreign_ink() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Pen("BALLPOINT"));
        let at = screen(&ed, 1, 200.0, -160.0);
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Move, at + vec2(30.0, 5.0))]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at + vec2(30.0, 5.0))]);
        assert_eq!(ed.page, 0);
        assert_eq!(ed.file.pages["p1"].elements.len(), 1, "written on page 1");
        assert!(stroke_left(&ed));
    }

    /// Continuous view as in [`overflowing_stroke`], with a text box of page 2 whose upper lines lie over page 1
    /// (user report 2026-12-15).
    fn overflowing_text(tool: Tool) -> (Editor, egui::Context) {
        let (mut ed, ctx) = overflowing_stroke(tool);
        let text = serde_json::json!({
            "t": "x", "id": "tb", "text": "Eins Zwei\nDrei Vier\nFuenf\nSechs", "x": 100.0, "y": -90.0,
            "size": 20.0, "c": -16777216
        });
        ed.file.pages.get_mut("p2").unwrap().elements = vec![serde_json::from_value(text).unwrap()];
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 0, "page 1 is current");
        (ed, ctx)
    }

    fn mouse(phase: Phase, pos: egui::Pos2) -> crate::pen::Sample {
        crate::pen::Sample {
            src: crate::pen::Source::Maus,
            ..pen(phase, pos)
        }
    }

    #[test]
    fn the_text_tool_opens_a_box_where_it_runs_over_onto_another_page() {
        let (mut ed, ctx) = overflowing_text(Tool::Text);
        let rect = ed.canvas_rect.unwrap();
        let at = screen(&ed, 1, 130.0, -70.0);
        assert_eq!(ed.page_at_screen(rect, at), 0, "the tap lies on page 1");
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at)]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 1, "the box's page became current");
        let draft = ed.text_edit.as_ref().expect("the box is open");
        assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("tb"));
        // Its bar lies over page 1: pressing it keeps the box and its page (the bar's buttons work).
        let bar = draft.toolbar_rect.expect("bar shown");
        assert_eq!(
            ed.page_at_screen(rect, bar.center()),
            0,
            "the bar lies over page 1"
        );
        frame(&mut ed, &ctx, vec![pen(Phase::Down, bar.center())]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, bar.center())]);
        assert_eq!(ed.page, 1);
        assert!(ed.text_edit.is_some(), "the box stays open");
        // So does a press on its upper part with the mouse.
        frame(&mut ed, &ctx, vec![mouse(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![mouse(Phase::Up, at)]);
        assert_eq!(ed.page, 1);
        assert!(ed.text_edit.is_some(), "the box stays open");
    }

    #[test]
    fn a_mouse_click_selects_a_box_where_it_runs_over_onto_another_page() {
        let (mut ed, ctx) = overflowing_text(Tool::Pen("BALLPOINT"));
        let at = screen(&ed, 1, 130.0, -70.0);
        frame(&mut ed, &ctx, vec![mouse(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![mouse(Phase::Up, at)]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 1);
        let draft = ed.text_edit.as_ref().expect("the box is selected");
        assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("tb"));
    }

    #[test]
    fn a_finger_tap_selects_a_box_where_it_runs_over_onto_another_page() {
        let (mut ed, ctx) = overflowing_text(Tool::Hand);
        let at = screen(&ed, 1, 130.0, -70.0);
        frame(&mut ed, &ctx, vec![touch(Phase::Down, at, 0.0)]);
        frame(&mut ed, &ctx, vec![touch(Phase::Up, at, 60.0)]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 1);
        let draft = ed.text_edit.as_ref().expect("the box is selected");
        assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("tb"));
    }

    #[test]
    fn a_selection_rectangle_selects_a_box_where_it_runs_over_onto_another_page() {
        let (mut ed, ctx) = overflowing_text(Tool::Pen("BALLPOINT"));
        let from = screen(&ed, 1, 60.0, -120.0);
        let to = screen(&ed, 1, 300.0, -40.0);
        frame(&mut ed, &ctx, vec![mouse(Phase::Down, from)]);
        for k in 1..=4 {
            let p = from + (to - from) * (k as f32 / 4.0);
            frame(&mut ed, &ctx, vec![mouse(Phase::Move, p)]);
        }
        frame(&mut ed, &ctx, vec![mouse(Phase::Up, to)]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 1, "the box's page became current");
        let draft = ed.text_edit.as_ref().expect("the box is selected");
        assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("tb"));
    }

    #[test]
    fn the_lasso_selects_a_box_where_it_runs_over_onto_another_page() {
        let (mut ed, ctx) = overflowing_text(Tool::Lasso);
        let at = screen(&ed, 1, 130.0, -70.0);
        frame(&mut ed, &ctx, vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![pen(Phase::Up, at)]);
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 1);
        let draft = ed.text_edit.as_ref().expect("the box is selected");
        assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("tb"));
    }

    fn mouse_drag(ed: &mut Editor, ctx: &egui::Context, from: egui::Pos2, to: egui::Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame_with(ed, ctx, vec![egui::Event::PointerMoved(from)], vec![]);
        frame_with(ed, ctx, vec![button(from, true)], vec![]);
        for i in 1..=6 {
            let p = from + (to - from) * (i as f32 / 6.0);
            frame_with(ed, ctx, vec![egui::Event::PointerMoved(p)], vec![]);
        }
        frame_with(ed, ctx, vec![button(to, false)], vec![]);
        frame_with(ed, ctx, vec![], vec![]);
        frame_with(ed, ctx, vec![], vec![]);
    }

    /// User report 2026-12-15: with the box kept on its page, it could no longer be dragged onto another page. Where
    /// several pages are shown it can, and then belongs to the page it was dropped on, with its comment.
    #[test]
    fn a_text_box_dragged_onto_the_next_page_moves_there_with_its_comment() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Text);
        let elements = serde_json::json!([
            {"t": "x", "id": "tb", "text": "Hallo Welt", "x": 100.0, "y": 700.0, "size": 20.0, "c": -16777216},
            {"t": "c", "id": "c1", "x": 0.0, "y": 0.0, "n": 1.0,
             "anchor": {"k": "text", "id": "tb", "from": 0, "to": 5, "r": [[2.0, 0.0, 50.0, 25.0]]}},
            {"t": "c", "id": "free", "x": 40.0, "y": 40.0, "n": 2.0}
        ]);
        ed.file.pages.get_mut("p1").unwrap().elements = serde_json::from_value(elements).unwrap();
        ed.file.pages.get_mut("p2").unwrap().elements.clear();
        frame(&mut ed, &ctx, vec![]);
        assert_eq!(ed.page, 0);
        ed.open_text(110.0, 705.0);
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        let field = ed
            .text_edit
            .as_ref()
            .expect("box selected")
            .screen_rect
            .unwrap();
        // Its centre to a point 100 points into page 2.
        let to = screen(&ed, 1, 160.0, 100.0);
        mouse_drag(&mut ed, &ctx, field.center(), to);
        assert_eq!(ed.page, 1, "page 2 became current");
        let p1: Vec<_> = ed.file.pages["p1"]
            .elements
            .iter()
            .filter_map(|e| e.id())
            .collect();
        assert_eq!(p1, ["free"], "box and its comment left page 1");
        let Some(Element::Text(t)) = ed.file.pages["p2"]
            .elements
            .iter()
            .find(|e| e.id() == Some("tb"))
        else {
            panic!("box on page 2");
        };
        assert!(t.y > 50.0 && t.y < 150.0, "in page 2's points: {}", t.y);
        assert!(
            ed.file.pages["p2"]
                .elements
                .iter()
                .any(|e| e.id() == Some("c1"))
        );
        // Its words are still highlighted there.
        let Some(Element::Comment(c)) = ed.file.pages["p2"]
            .elements
            .iter()
            .find(|e| e.id() == Some("c1"))
        else {
            panic!()
        };
        let areas = kritzel_core::comments::anchor_rects(c, &ed.file.pages["p2"].elements);
        assert!(!areas.is_empty() && areas[0].t >= t.y);
        frame(&mut ed, &ctx, vec![]);
        let draft = ed.text_edit.as_ref().expect("still selected");
        assert_eq!(draft.existing.as_ref().map(|t| t.id.as_str()), Some("tb"));
        // One undo puts it back on page 1.
        ed.text_edit = None;
        ed.do_undo();
        assert!(ed.file.pages["p2"].elements.is_empty());
        assert_eq!(ed.file.pages["p1"].elements.len(), 3);
    }

    /// Dropped in the gap between pages or beside them it stays on its page, inside it.
    #[test]
    fn a_text_box_dropped_beside_the_pages_stays_on_its_page() {
        let (mut ed, ctx) = overflowing_stroke(Tool::Text);
        let text = serde_json::json!({"t": "x", "id": "tb", "text": "Hallo", "x": 100.0, "y": 600.0,
            "size": 20.0, "c": -16777216});
        ed.file.pages.get_mut("p1").unwrap().elements = vec![serde_json::from_value(text).unwrap()];
        ed.file.pages.get_mut("p2").unwrap().elements.clear();
        frame(&mut ed, &ctx, vec![]);
        ed.open_text(110.0, 605.0);
        frame(&mut ed, &ctx, vec![]);
        frame(&mut ed, &ctx, vec![]);
        let field = ed.text_edit.as_ref().unwrap().screen_rect.unwrap();
        let to = screen(&ed, 0, -150.0, 600.0);
        mouse_drag(&mut ed, &ctx, field.center(), to);
        assert_eq!(ed.page, 0);
        let draft = ed.text_edit.as_ref().expect("still selected");
        assert!(draft.value.x >= 0.0, "back on the page: {}", draft.value.x);
    }
}
