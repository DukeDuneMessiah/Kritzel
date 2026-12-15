//! Numbers of the comments as the app shows them (user request 2026-12-15): through the whole notebook, page by page
//! and on each page from top to bottom, 1, 2, 3 … without gaps (`kritzel_core::kritzel_core::comments::page_order`). A new comment
//! above others or a deleted one renumbers the rest at once. The numbers are only shown: the stored `n` of a comment
//! stays, so adding or deleting one never changes comments on other pages (sync and merge stay per element).
//!
//! Speed: nothing per frame and nothing in the pen path. The order of a page is cached by the address and length of
//! its element list, like the overflow (`editor_overflow`); the current page, which is edited in place, is ordered
//! again only when the notebook state key changes (an edit, undo, a page switch), and only when a number is shown.

use super::*;
use std::rc::Rc;

type Order = Rc<Vec<(String, [f64; 2])>>;

#[derive(Default)]
pub(super) struct CommentNumbers {
    /// Order per page id (not the current page): address and length of its element list when it was ordered.
    pages: HashMap<String, ((usize, usize), Order)>,
    /// Notebook state key, then per page (by index) its order and how many comments come before it.
    state: Option<(u64, Vec<(Order, u32)>)>,
}

impl CommentNumbers {
    /// A page stops being the current one: its cached order may be outdated (it was edited in place).
    pub(super) fn forget(&mut self, page: &str) {
        self.pages.remove(page);
        self.state = None;
    }
}

impl Editor {
    /// Key of the notebook state the numbers belong to.
    fn numbers_key(&self) -> u64 {
        let mut key = DefaultHasher::new();
        (
            self.file.meta.pages.len(),
            self.undo.len(),
            self.redo.len(),
            self.page,
            self.elements().len(),
            self.elements().as_ptr() as usize,
            self.shapes_gen,
        )
            .hash(&mut key);
        key.finish()
    }

    /// Orders of all pages with the count of comments before each, renewed when the notebook state changed.
    fn number_state(&self) -> std::cell::Ref<'_, [(Order, u32)]> {
        let key = self.numbers_key();
        let fresh = self
            .comment_numbers
            .borrow()
            .state
            .as_ref()
            .is_some_and(|(k, _)| *k == key);
        if !fresh {
            let mut numbers = self.comment_numbers.borrow_mut();
            let mut before = 0;
            let mut list = Vec::with_capacity(self.file.meta.pages.len());
            for (index, page) in self.file.meta.pages.iter().enumerate() {
                let order: Order = if index == self.page {
                    Rc::new(kritzel_core::comments::page_order(self.elements()))
                } else {
                    let elements = self
                        .file
                        .pages
                        .get(&page.id)
                        .map_or(&[][..], |p| &p.elements);
                    let at = (elements.as_ptr() as usize, elements.len());
                    match numbers.pages.get(&page.id) {
                        Some((k, order)) if *k == at => order.clone(),
                        _ => {
                            let order = Rc::new(kritzel_core::comments::page_order(elements));
                            numbers.pages.insert(page.id.clone(), (at, order.clone()));
                            order
                        }
                    }
                };
                let count = order.len() as u32;
                list.push((order, before));
                before += count;
            }
            numbers.state = Some((key, list));
        }
        std::cell::Ref::map(self.comment_numbers.borrow(), |n| {
            n.state
                .as_ref()
                .map_or(&[][..], |(_, list)| list.as_slice())
        })
    }

    /// Number shown for comment `c` of page `index`: its place in the notebook. A comment not on the page yet (a new
    /// one whose sheet is open) gets the place it will take.
    pub(super) fn comment_number(&self, index: usize, c: &kritzel_core::model::Comment) -> u32 {
        let state = self.number_state();
        let Some((order, before)) = state.get(index) else {
            return c.n.max(1.0) as u32;
        };
        let point = if order.iter().any(|(id, _)| *id == c.id) {
            [0.0, 0.0]
        } else {
            let elements: &[Element] = if index == self.page {
                self.elements()
            } else {
                self.file
                    .meta
                    .pages
                    .get(index)
                    .and_then(|p| self.file.pages.get(&p.id))
                    .map_or(&[], |p| &p.elements)
            };
            kritzel_core::comments::badge_point(c, elements).0
        };
        before + kritzel_core::comments::rank(order, &c.id, point) as u32 + 1
    }

    /// Shown numbers of the comments of page `index` (empty without comments, then nothing is allocated). For the
    /// page previews, which draw without borrowing the editor and are redrawn when these numbers change.
    pub(super) fn comment_numbers_of(&self, index: usize) -> Vec<(String, u32)> {
        let state = self.number_state();
        let Some((order, before)) = state.get(index) else {
            return Vec::new();
        };
        order
            .iter()
            .enumerate()
            .map(|(k, (id, _))| (id.clone(), before + k as u32 + 1))
            .collect()
    }

    /// A free comment marker of page `index` as it is drawn: with its shown number in `n` (`None` when that is the
    /// stored one, or for anything else). Every path that draws page elements goes through this, also the one used
    /// while scrolling or zooming (user report 2026-12-15: the stored numbers showed while scrolling).
    pub(super) fn numbered(&self, index: usize, e: &Element) -> Option<Element> {
        let Element::Comment(c) = e else {
            return None;
        };
        if kritzel_core::comments::anchor(c).is_some() {
            return None;
        }
        let n = self.comment_number(index, c) as f64;
        (n != c.n).then(|| {
            let mut c = c.clone();
            c.n = n;
            Element::Comment(c)
        })
    }

    /// Index of the page with this id.
    pub(super) fn page_index_of(&self, id: &str) -> Option<usize> {
        self.file.meta.pages.iter().position(|p| p.id == id)
    }
}

/// A free comment marker with its shown number from `numbers` (`Editor::comment_numbers_of`), `None` when nothing changes.
pub(super) fn with_number(e: &Element, numbers: &[(String, u32)]) -> Option<Element> {
    let Element::Comment(c) = e else {
        return None;
    };
    let n = numbers.iter().find(|(id, _)| *id == c.id)?.1 as f64;
    (n != c.n && kritzel_core::comments::anchor(c).is_none()).then(|| {
        let mut c = c.clone();
        c.n = n;
        Element::Comment(c)
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;

    fn comment(id: &str, x: f64, y: f64, n: f64) -> Element {
        serde_json::from_value(serde_json::json!({"t": "c", "id": id, "x": x, "y": y, "n": n}))
            .unwrap()
    }

    fn shown(ed: &Editor) -> Vec<(String, u32)> {
        let mut out = Vec::new();
        for (index, page) in ed.file.meta.pages.iter().enumerate() {
            for e in &ed.file.pages[&page.id].elements {
                if let Element::Comment(c) = e {
                    out.push((c.id.clone(), ed.comment_number(index, c)));
                }
            }
        }
        out.sort_by_key(|(_, n)| *n);
        out
    }

    /// User report 2026-12-15: numbers were not in order from top to bottom, and a deleted comment left a gap. They
    /// count through the whole notebook.
    #[test]
    fn comments_are_numbered_through_the_notebook_without_gaps() {
        let mut ed = editor_pages(2, Tool::Hand);
        ed.file.pages.get_mut("p1").unwrap().elements = vec![
            comment("low", 100.0, 600.0, 1.0),
            comment("high", 100.0, 100.0, 2.0),
        ];
        ed.file.pages.get_mut("p2").unwrap().elements = vec![comment("next", 50.0, 50.0, 1.0)];
        let ids = |list: Vec<(String, u32)>| {
            list.into_iter()
                .map(|(id, n)| format!("{id}{n}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(shown(&ed)), ["high1", "low2", "next3"]);
        // A new comment above the others (as when one is added): the rest is numbered on.
        ed.snapshot();
        ed.elements_mut().push(comment("top", 300.0, 20.0, 3.0));
        assert_eq!(ids(shown(&ed)), ["top1", "high2", "low3", "next4"]);
        // Deleted: no gap.
        ed.snapshot();
        ed.elements_mut().retain(|e| e.id() != Some("high"));
        assert_eq!(ids(shown(&ed)), ["top1", "low2", "next3"]);
        // The stored numbers stay as they were (nothing changes on other pages).
        let Element::Comment(next) = &ed.file.pages["p2"].elements[0] else {
            panic!()
        };
        assert_eq!(next.n, 1.0);
        // Every drawing path (also the one used while scrolling) draws a marker through `numbered`.
        let Some(Element::Comment(drawn)) = ed.numbered(1, &ed.file.pages["p2"].elements[0]) else {
            panic!("drawn with its shown number")
        };
        assert_eq!(drawn.n, 3.0);
        let low = ed.elements()[0].clone();
        assert!(
            matches!(ed.numbered(0, &low), Some(Element::Comment(c)) if c.id == "low" && c.n == 2.0)
        );
        // The page previews get the same numbers (user report 2026-12-15: they still showed the stored ones).
        let numbers = ed.comment_numbers_of(1);
        assert_eq!(numbers, [("next".to_string(), 3)]);
        assert!(matches!(
            with_number(&ed.file.pages["p2"].elements[0], &numbers),
            Some(Element::Comment(c)) if c.n == 3.0
        ));
        // A new comment whose sheet is still open shows the number it will get.
        let Element::Comment(draft) = comment("new", 10.0, 400.0, 9.0) else {
            panic!()
        };
        assert_eq!(ed.comment_number(0, &draft), 2);
    }
}
