//! Comment pages (`kritzel_core::page_attach`): a real page attached to a page, shown to the right of it at the same
//! zoom and not counted as a page of its own (numbers, flipping, the page count skip it).
//!
//! - Flipping: the current page's row (its page and its comment pages) is shown side by side; a press on another page
//!   of the row makes it current (as in the continuous view), fitting fits the whole row.
//! - Scrolling: the rows lie below each other ([`kritzel_core::scroll_view::DocLayout::with_parents`]).
//!
//! Speed: who belongs to whom is computed once per change of the page list ([`AttachInfo`], keyed by the list's
//! address and length) and not per frame; without comment pages nothing extra happens.

use super::*;
use kritzel_core::page_attach;
use kritzel_core::scroll_view::GAP;
use std::sync::Arc;

/// Formats offered for a new comment page: name and size in points (`None`: like its page).
pub(super) const COMMENT_PAGE_FORMATS: [(&str, Option<(f64, f64)>); 4] = [
    ("Wie die Seite", None),
    ("A4 hoch", Some((595.0, 842.0))),
    ("A5 hoch", Some((420.0, 595.0))),
    ("A5 quer", Some((595.0, 420.0))),
];

/// Who belongs to whom in the page list (see the module comment).
#[derive(Default)]
pub(super) struct AttachInfo {
    pub parents: Vec<Option<usize>>,
    /// Row of each page: its page first, then the comment pages in page order.
    rows: Vec<Arc<[usize]>>,
    row_of: Vec<usize>,
    /// Shown page number per page (1-based) and the pages of their own in order.
    number: Vec<usize>,
    mains: Arc<[usize]>,
    /// Any comment page in the notebook.
    pub any: bool,
    /// PDF pages or own bookmarks: the page sidebar offers a table of contents.
    pub contents: bool,
}

pub(super) type AttachCache = std::cell::RefCell<Option<((usize, usize), Arc<AttachInfo>)>>;

impl AttachInfo {
    fn new(pages: &[PageRef]) -> AttachInfo {
        let parents = page_attach::parents(pages);
        let any = parents.iter().any(Option::is_some);
        let rows: Vec<Vec<usize>> = if any {
            page_attach::rows(pages)
        } else {
            (0..pages.len()).map(|i| vec![i]).collect()
        };
        let mut row_of = vec![0; pages.len()];
        let mut number = vec![1; pages.len()];
        for (r, row) in rows.iter().enumerate() {
            for &i in row {
                row_of[i] = r;
                number[i] = r + 1;
            }
        }
        AttachInfo {
            contents: pages
                .iter()
                .any(|p| p.extra.contains_key("src") || p.extra.contains_key("mark")),
            mains: rows.iter().map(|r| r[0]).collect(),
            rows: rows.into_iter().map(Arc::from).collect(),
            parents,
            row_of,
            number,
            any,
        }
    }
}

impl Editor {
    /// Who belongs to whom, cached per state of the page list.
    pub(super) fn attach_info(&self) -> Arc<AttachInfo> {
        let pages = &self.file.meta.pages;
        let key = (pages.as_ptr() as usize, pages.len());
        if let Some((k, info)) = &*self.attach_cache.borrow()
            && *k == key
        {
            return info.clone();
        }
        let info = Arc::new(AttachInfo::new(pages));
        *self.attach_cache.borrow_mut() = Some((key, info.clone()));
        info
    }

    /// Forget [`Editor::attach_info`] (after changing `attachedTo` in place).
    pub(super) fn attach_changed(&self) {
        *self.attach_cache.borrow_mut() = None;
    }

    /// Row of page `i`: its page first, then its comment pages.
    pub(super) fn row_of(&self, i: usize) -> Arc<[usize]> {
        let info = self.attach_info();
        info.row_of
            .get(i)
            .and_then(|&r| info.rows.get(r).cloned())
            .unwrap_or_else(|| Arc::from([i]))
    }

    /// Flipping with the current page's row side by side (it has comment pages).
    pub(super) fn row_view(&self) -> bool {
        !self.scroll_mode() && self.attach_info().any && self.row_of(self.page).len() > 1
    }

    /// Several pages on screen (continuous view or a row): a press picks the page under it.
    pub(super) fn multi_view(&self) -> bool {
        self.scroll_mode() || self.row_view()
    }

    /// Pages of the current row with their left edge relative to the current page (page points).
    pub(super) fn row_offsets(&self) -> Vec<(usize, f32)> {
        let pages = &self.file.meta.pages;
        let mut x = 0.0;
        let mut out: Vec<(usize, f32)> = self
            .row_of(self.page)
            .iter()
            .map(|&i| {
                let at = x;
                x += pages[i].w as f32 + GAP as f32;
                (i, at)
            })
            .collect();
        let here = out
            .iter()
            .find(|(i, _)| *i == self.page)
            .map_or(0.0, |(_, x)| *x);
        for (_, x) in &mut out {
            *x -= here;
        }
        out
    }

    /// Left and right edge of page `i`'s row in that page's own coordinates (page points; `w` its width): the
    /// comment cards go beside the whole row.
    pub(super) fn row_span(&self, i: usize, w: f32) -> (f32, f32) {
        let row = self.row_of(i);
        if row.len() < 2 {
            return (0.0, w);
        }
        let pages = &self.file.meta.pages;
        let width = |j: usize| pages[j].w as f32 + GAP as f32;
        let at = row.iter().position(|&j| j == i).unwrap_or(0);
        let before: f32 = row[..at].iter().map(|&j| width(j)).sum();
        let after: f32 = row[at + 1..].iter().map(|&j| width(j)).sum();
        (-before, w + after)
    }

    /// Width of the current row (page points): what fitting fits.
    pub(super) fn row_width(&self) -> f32 {
        let pages = &self.file.meta.pages;
        let row = self.row_of(self.page);
        row.iter().map(|&i| pages[i].w as f32).sum::<f32>() + GAP as f32 * (row.len() - 1) as f32
    }

    /// Left edge of the current page within its row (page points), for fitting.
    pub(super) fn row_left(&self) -> f32 {
        -self.row_offsets().first().map_or(0.0, |(_, x)| *x)
    }

    /// Page of the current row at a screen point (flipping), by the middle of the gaps.
    pub(super) fn row_page_at(&self, rect: Rect, pos: Pos2) -> usize {
        let x = (pos.x - rect.min.x - self.offset.x) / self.zoom;
        let mut page = self.page;
        for (n, (i, left)) in self.row_offsets().into_iter().enumerate() {
            if n == 0 || x > left - GAP as f32 / 2.0 {
                page = i;
            }
        }
        page
    }

    /// Page number shown for the current page and the number of pages of their own.
    pub(super) fn page_numbers(&self) -> (usize, usize) {
        let info = self.attach_info();
        (
            info.number.get(self.page).copied().unwrap_or(1),
            info.mains.len().max(1),
        )
    }

    pub(crate) fn navigation_page_indices(&self) -> (usize, Arc<[usize]>) {
        let info = self.attach_info();
        (info.row_of[self.page], Arc::clone(&info.mains))
    }

    /// Shown page number of page `i` (1-based).
    pub(super) fn attach_info_number(&self, i: usize) -> usize {
        self.attach_info().number.get(i).copied().unwrap_or(i + 1)
    }

    /// The next page of its own after (`forward`) or before the current row.
    pub(super) fn step_page(&self, forward: bool) -> Option<usize> {
        let info = self.attach_info();
        let n = *info.number.get(self.page)?;
        if forward {
            info.mains.get(n).copied()
        } else {
            n.checked_sub(2).and_then(|k| info.mains.get(k).copied())
        }
    }

    /// Index after the current row's last page (a new page goes there, after the comment pages).
    pub(super) fn after_row(&self) -> usize {
        self.row_of(self.page)
            .iter()
            .copied()
            .max()
            .unwrap_or(self.page)
            + 1
    }

    /// Index of the page with the shown number `n` (1-based).
    pub(super) fn index_of_number(&self, n: usize) -> Option<usize> {
        self.attach_info().mains.get(n.checked_sub(1)?).copied()
    }

    /// Whether the current page can get a comment page (its page, if it is one itself).
    pub(super) fn can_add_comment_page(&self) -> bool {
        let main = self.row_of(self.page)[0];
        self.can_add_paper_pages() && page_attach::can_attach(&self.file.meta, main)
    }

    /// A blank comment page for the current page (format `size`, or like its page), with undo; it becomes current.
    pub(super) fn add_comment_page(&mut self, size: Option<(f64, f64)>) {
        if !self.can_add_comment_page() {
            return;
        }
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        if let Err(error) = self.finish_open_comment() {
            self.pending_toast = Some(error);
            return;
        }
        let main = self.row_of(self.page)[0];
        let like = self.file.meta.pages[main].clone();
        let (w, h) = size.unwrap_or((like.w, like.h));
        // A PDF page has no paper of its own: a comment page beside it is blank.
        let pdf = like.extra.contains_key("src");
        let template = if pdf || !kritzel_core::page_template::known(&like.tpl) {
            "BLANK"
        } else {
            like.tpl.as_str()
        };
        let spacing = if pdf {
            0.0
        } else {
            like.extra.get("sp").and_then(|v| v.as_f64()).unwrap_or(0.0)
        };
        let paper = if pdf {
            None
        } else {
            like.extra
                .get("paper")
                .and_then(|v| v.as_u64())
                .and_then(|c| u32::try_from(c).ok())
        };
        self.next_id += 1;
        let id = format!("k{}-{}", now_ms(), self.next_id);
        let page =
            match kritzel_core::page_template::paper_page(&id, w, h, template, spacing, paper) {
                Ok(page) => page,
                Err(error) => {
                    self.pending_toast = Some(error);
                    return;
                }
            };
        self.record_pages(&[]);
        match page_attach::attach(&mut self.file, main, page) {
            Ok(at) => {
                self.attach_changed();
                self.dirty = true;
                self.strip_repaint = true;
                if self.scroll_mode() {
                    self.go_aligned(at, scroll::Align::Keep);
                } else {
                    // The row got wider: fit it again, the new page is current.
                    self.go(at);
                }
            }
            Err(error) => {
                self.page_undo.pop();
                self.pending_toast = Some(error);
            }
        }
    }

    /// Menu items "Kommentarseite" (ribbon): the formats.
    pub(super) fn comment_page_items(&mut self, ui: &mut Ui) {
        let enabled = self.can_add_comment_page();
        for (name, size) in COMMENT_PAGE_FORMATS {
            if ui
                .add_enabled(enabled, egui::Button::new(crate::i18n::tx(name)))
                .clicked()
            {
                self.add_comment_page(size);
                ui.close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_pages, frame_with, pen};
    use super::*;
    use crate::pen::Phase;

    fn with_comment_page(scroll: bool) -> (Editor, egui::Context) {
        let mut ed = editor_pages(3, Tool::Pen("BALLPOINT"));
        ed.scroll_pages = scroll;
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.add_comment_page(Some((420.0, 595.0)));
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        (ed, ctx)
    }

    #[test]
    fn a_comment_page_lies_beside_its_page_and_is_not_counted() {
        let (mut ed, ctx) = with_comment_page(false);
        let pages = &ed.file.meta.pages;
        assert_eq!(pages.len(), 4);
        assert_eq!(
            page_attach::attached_to(&pages[1]),
            Some(pages[0].id.as_str())
        );
        assert_eq!((pages[1].w, pages[1].h), (420.0, 595.0));
        assert_eq!(ed.page, 1, "the new comment page is current");
        assert!(ed.row_view());
        assert_eq!(ed.page_numbers(), (1, 3), "shown as page 1 of 3");
        // Fitted to the whole row: both pages are in the window, the comment page right of its page.
        let rect = ed.canvas_rect.unwrap();
        let views = ed.drawn_pages(rect, ed.view(rect), 0.0);
        assert_eq!(views.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1]);
        let (main, note) = (views[0].1, views[1].1);
        assert!((main.zoom - note.zoom).abs() < 1e-6, "same zoom");
        assert!(note.origin.x > main.origin.x + 595.0 * main.zoom);
        assert_eq!(main.origin.y, note.origin.y);
        assert!(note.origin.x + 420.0 * note.zoom <= rect.right());
        // Flipping skips the comment page.
        assert_eq!(ed.step_page(true), Some(2));
        assert_eq!(ed.step_page(false), None);
        // Writing on the page beside it makes that page current and draws there.
        let on_main = main.to_screen(200.0, 300.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, on_main),
                pen(Phase::Move, on_main + vec2(40.0, 10.0)),
                pen(Phase::Up, on_main + vec2(80.0, 20.0)),
            ],
        );
        assert_eq!(ed.page, 0);
        let note = ed.drawn_pages(rect, ed.view(rect), 0.0)[1].1;
        assert!(
            (note.origin.x - views[1].1.origin.x).abs() < 0.5,
            "the view stays put"
        );
        let on_note = note.to_screen(100.0, 100.0);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![
                pen(Phase::Down, on_note),
                pen(Phase::Move, on_note + vec2(40.0, 10.0)),
                pen(Phase::Up, on_note + vec2(80.0, 20.0)),
            ],
        );
        assert_eq!(ed.page, 1);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        let count = |ed: &Editor, i: usize| ed.file.pages[&ed.file.meta.pages[i].id].elements.len();
        assert_eq!((count(&ed, 0), count(&ed, 1)), (1, 1), "one stroke on each");
    }

    #[test]
    fn deleting_a_page_deletes_its_comment_pages_and_undo_brings_both_back() {
        let (mut ed, _) = with_comment_page(false);
        let ids = |ed: &Editor| -> Vec<String> {
            ed.file.meta.pages.iter().map(|p| p.id.clone()).collect()
        };
        let before = ids(&ed);
        ed.go(0);
        ed.delete_current_page().unwrap();
        assert_eq!(ids(&ed), before[2..], "the page and its comment page");
        assert!(!ed.attach_info().any);
        assert!(ed.undo_pages());
        assert_eq!(ids(&ed), before);
        assert!(ed.attach_info().any);
        // A comment page alone.
        ed.go(1);
        ed.delete_current_page().unwrap();
        assert_eq!(
            ids(&ed),
            [before[0].clone(), before[2].clone(), before[3].clone()]
        );
    }
    #[test]
    fn duplicating_a_page_copies_its_comment_page_and_shows_the_copy_as_a_row() {
        let (mut ed, _) = with_comment_page(false);
        ed.go(0);
        ed.duplicate_page();
        let pages = &ed.file.meta.pages;
        assert_eq!(pages.len(), 6);
        assert_eq!(ed.page, 2, "the copy is current");
        assert_eq!(
            page_attach::attached_to(&pages[3]),
            Some(pages[2].id.as_str())
        );
        assert_eq!(ed.row_of(2).len(), 2);
        assert_eq!(ed.page_numbers(), (2, 4));
        assert!(ed.undo_pages());
        assert_eq!(ed.file.meta.pages.len(), 4);
    }

    #[test]
    fn in_the_continuous_view_the_comment_page_is_beside_its_page_too() {
        let (ed, _) = with_comment_page(true);
        let lay = ed.doc_layout();
        assert_eq!(lay.origin(1).1, lay.origin(0).1, "same row");
        let main = &ed.file.meta.pages[0];
        assert!(lay.origin(1).0 >= lay.origin(0).0 + main.w);
        assert!(
            lay.origin(2).1 >= main.h.max(595.0),
            "the next page below the row"
        );
        assert_eq!(ed.page_numbers(), (1, 3));
    }

    #[test]
    fn a_new_page_goes_after_the_comment_pages_and_undo_removes_a_comment_page() {
        let (mut ed, _) = with_comment_page(false);
        ed.go(0);
        ed.add_page();
        assert_eq!(ed.page, 2, "after the comment page");
        assert_eq!(ed.page_numbers(), (2, 4));
        ed.go(1);
        assert!(ed.undo_pages());
        assert!(ed.undo_pages());
        assert_eq!(ed.file.meta.pages.len(), 3);
        assert!(!ed.attach_info().any);
    }
}
