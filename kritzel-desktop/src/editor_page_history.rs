//! Undo for page operations like Android's `PageOp` (`EditorController.undoPageOp`): add, duplicate, delete
//! and move pages, background and paper color, and the element history across page switches.
//!
//! The element history (`undo`/`redo`) keeps its steps when the page changes: the steps of the page left get its
//! id (`PageEdit::Other`), and undoing one of them shows that page first (GitHub #2: "there's a limit on how much
//! undo we can" – the history was cleared on every page switch, in the continuous view already while scrolling
//! past a page). Page operations have a history of their own; each one remembers how long the element history was
//! at that moment (`PageSnap::at`), so both are undone and redone in the order they happened.

use super::*;
use kritzel_core::model::Page;

const LIMIT: usize = 50;
/// Element steps kept across pages. A pen stroke costs a few bytes, a step of the eraser a copy of its page.
const HISTORY_STEPS: usize = 1000;

/// Page list, contents of pages that would be missing after the switch, covers and the current page.
pub(super) struct PageSnap {
    pages: Vec<PageRef>,
    contents: Vec<(String, Page)>,
    study: Option<Vec<u8>>,
    current: String,
    /// Length of the element history (`undo` for `page_undo`, `redo` for `page_redo`) when it was recorded.
    pub(super) at: usize,
}

impl Editor {
    fn page_snap(&self, keep: &[&str]) -> PageSnap {
        PageSnap {
            pages: self.file.meta.pages.clone(),
            contents: keep
                .iter()
                .filter_map(|id| {
                    self.file
                        .pages
                        .get(*id)
                        .map(|p| ((*id).to_owned(), p.clone()))
                })
                .collect(),
            study: self.file.entry("study.json").map(<[u8]>::to_vec),
            current: self.page_ref().id.clone(),
            at: 0,
        }
    }

    /// Give the unnamed steps of the history the id of their page. Call before the current page or the page list
    /// changes; afterwards every step reaches its page whatever is current.
    pub(super) fn name_history_page(&mut self) {
        let page = match self.history_page.take() {
            Some(page) => page,
            None => match self.file.meta.pages.get(self.page) {
                Some(page) => page.id.clone(),
                None => return,
            },
        };
        for steps in [&mut self.undo, &mut self.redo] {
            if steps.iter().any(|step| step.page().is_none()) {
                *steps = std::mem::take(steps)
                    .into_iter()
                    .map(|step| step.on_page(&page))
                    .collect();
            }
        }
    }

    /// Keep the history to [`HISTORY_STEPS`] steps (the oldest go), with the marks that count its steps.
    pub(super) fn trim_history(&mut self) {
        let extra = self.undo.len().saturating_sub(HISTORY_STEPS);
        if extra > 0 {
            self.undo.drain(..extra);
            for snap in &mut self.page_undo {
                snap.at = snap.at.saturating_sub(extra);
            }
            self.read_only_mark.0 = self.read_only_mark.0.saturating_sub(extra);
        }
        let extra = self.redo.len().saturating_sub(HISTORY_STEPS);
        if extra > 0 {
            self.redo.drain(..extra);
            for snap in &mut self.page_redo {
                snap.at = snap.at.saturating_sub(extra);
            }
        }
    }

    /// Undo or redo of a step on another page: that page comes into view first, so nothing changes unseen.
    pub(super) fn show_history_page(&mut self, step: PageEdit) -> PageEdit {
        let Some(page) = step.page() else {
            return step;
        };
        let index = self.file.meta.pages.iter().position(|p| p.id == page);
        if let Some(index) = index
            && !self.page_shown(index)
        {
            self.go_aligned(index, scroll::Align::Top);
        }
        step
    }

    /// Call before a page operation. `removed` are pages that the operation removes.
    pub(super) fn record_pages(&mut self, removed: &[&str]) {
        self.name_history_page();
        let mut snap = self.page_snap(removed);
        snap.at = self.undo.len();
        self.page_undo.push(snap);
        if self.page_undo.len() > LIMIT {
            self.page_undo.remove(0);
        }
        self.page_redo.clear();
        // A new step: no ink step can be redone after it either.
        self.redo.clear();
        self.attach_changed();
        // Page indices change: the sidebar's selection would point at other pages.
        self.media.page_sel.clear();
    }

    /// Restores `target` and returns the previous state for the opposite direction.
    fn swap_pages(&mut self, target: PageSnap) -> PageSnap {
        self.name_history_page();
        let keep: Vec<String> = self
            .file
            .meta
            .pages
            .iter()
            .filter(|p| !target.pages.iter().any(|t| t.id == p.id))
            .map(|p| p.id.clone())
            .collect();
        let refs: Vec<&str> = keep.iter().map(String::as_str).collect();
        let now = self.page_snap(&refs);
        for (id, content) in target.contents {
            self.file.pages.insert(id, content);
        }
        for id in &keep {
            self.file.remove_page(id);
        }
        self.file.meta.pages = target.pages;
        self.attach_changed();
        match target.study {
            Some(bytes) => self.file.set_entry("study.json", bytes),
            None => self.file.remove_entry("study.json"),
        }
        self.study.reload(&self.file);
        self.strip_cache.clear();
        self.finished_page = None;
        self.dirty = true;
        let index = self
            .file
            .meta
            .pages
            .iter()
            .position(|p| p.id == target.current)
            .unwrap_or(0);
        self.go_aligned(index, scroll::Align::Top);
        self.invalidate_shapes();
        now
    }

    pub(super) fn undo_pages(&mut self) -> bool {
        let Some(snap) = self.page_undo.pop() else {
            return false;
        };
        let mut now = self.swap_pages(snap);
        now.at = self.redo.len();
        self.page_redo.push(now);
        true
    }

    pub(super) fn redo_pages(&mut self) -> bool {
        let Some(snap) = self.page_redo.pop() else {
            return false;
        };
        let mut now = self.swap_pages(snap);
        now.at = self.undo.len();
        self.page_undo.push(now);
        true
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty() || !self.page_undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty() || !self.page_redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(ed: &Editor) -> Vec<String> {
        ed.file.meta.pages.iter().map(|p| p.id.clone()).collect()
    }

    #[test]
    fn adding_moving_and_deleting_pages_can_be_undone_and_redone() {
        let mut ed = test_util::editor_pages(3, Tool::Hand);
        ed.file
            .pages
            .get_mut("p2")
            .unwrap()
            .extra
            .insert("inhalt".into(), 7.into());
        let start = ids(&ed);
        ed.go(1);
        ed.delete_current_page().unwrap();
        assert_eq!(ids(&ed), ["p1", "p3"]);
        assert!(ed.can_undo());
        ed.do_undo();
        assert_eq!(ids(&ed), start);
        assert_eq!(
            ed.file.pages["p2"].extra["inhalt"], 7,
            "Inhalt kommt zurück"
        );
        assert_eq!(ed.page_ref().id, "p2");
        ed.do_redo();
        assert_eq!(ids(&ed), ["p1", "p3"]);
        ed.do_undo();
        ed.go(0);
        ed.move_page(1);
        assert_eq!(ids(&ed), ["p2", "p1", "p3"]);
        ed.add_page();
        assert_eq!(ed.file.meta.pages.len(), 4);
        ed.do_undo();
        assert_eq!(ids(&ed), ["p2", "p1", "p3"]);
        ed.do_undo();
        assert_eq!(ids(&ed), start);
        ed.set_page_template("DOTS").unwrap();
        ed.do_undo();
        assert_eq!(ed.page_ref().tpl, "BLANK");
    }

    #[test]
    fn drawing_after_a_page_change_is_undone_first() {
        let mut ed = test_util::editor_pages(1, Tool::Hand);
        ed.add_page();
        let page = ed.page_ref().id.clone();
        ed.undo
            .push(kritzel_core::history::ElementEdit::Replace(vec![]).into());
        ed.do_undo();
        assert_eq!(ed.file.meta.pages.len(), 2, "erst der Strich");
        assert_eq!(ed.page_ref().id, page);
        ed.do_undo();
        assert_eq!(ed.file.meta.pages.len(), 1, "dann die Seite");
    }

    fn stroke(id: &str) -> Element {
        Element::Stroke(kritzel_core::model::Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: vec![0.0, 0.0, 0.5, 10.0, 10.0, 0.5],
            d: None,
            extra: Default::default(),
        })
    }

    fn ink(ed: &Editor, page: &str) -> Vec<String> {
        ed.file.pages[page]
            .elements
            .iter()
            .filter_map(|e| match e {
                Element::Stroke(s) => Some(s.id.clone()),
                _ => None,
            })
            .collect()
    }

    /// GitHub #2: "there's a limit on how much undo we can". The history was cleared on every page switch; now undo
    /// goes on across pages and shows the page it changes.
    #[test]
    fn undo_and_redo_go_on_across_page_switches_and_show_the_page() {
        let mut ed = test_util::editor_pages(3, Tool::Hand);
        ed.append_element(stroke("a"));
        ed.go(1);
        ed.append_element(stroke("b"));
        ed.append_element(stroke("c"));
        ed.go(2);
        assert!(ed.can_undo());
        ed.do_undo();
        assert_eq!(
            ed.page_ref().id,
            "p2",
            "the page of the step comes into view"
        );
        assert_eq!(ink(&ed, "p2"), ["b"]);
        ed.do_undo();
        ed.do_undo();
        assert_eq!(ed.page_ref().id, "p1");
        assert!(ink(&ed, "p1").is_empty() && ink(&ed, "p2").is_empty());
        assert!(!ed.can_undo());
        ed.do_redo();
        assert_eq!(ink(&ed, "p1"), ["a"]);
        ed.do_redo();
        assert_eq!(ed.page_ref().id, "p2");
        ed.do_redo();
        assert_eq!(ink(&ed, "p2"), ["b", "c"]);
        assert!(!ed.can_redo());
    }

    #[test]
    fn page_operations_and_ink_on_several_pages_are_undone_and_redone_in_their_order() {
        let mut ed = test_util::editor_pages(1, Tool::Hand);
        ed.append_element(stroke("a"));
        ed.add_page();
        let added = ed.page_ref().id.clone();
        ed.append_element(stroke("b"));
        ed.go(0);
        ed.append_element(stroke("c"));
        ed.do_undo();
        assert_eq!(ink(&ed, "p1"), ["a"], "the last stroke first");
        ed.do_undo();
        assert_eq!(ed.page_ref().id, added);
        assert!(ink(&ed, &added).is_empty());
        assert_eq!(ed.file.meta.pages.len(), 2);
        ed.do_undo();
        assert_eq!(ed.file.meta.pages.len(), 1, "then the added page");
        ed.do_undo();
        assert!(ink(&ed, "p1").is_empty(), "then the first stroke");
        for _ in 0..4 {
            ed.do_redo();
        }
        assert_eq!(ed.file.meta.pages.len(), 2);
        assert_eq!(ink(&ed, "p1"), ["a", "c"]);
        assert_eq!(ink(&ed, &added), ["b"]);
        assert!(!ed.can_redo());
    }

    #[test]
    fn a_new_step_ends_what_could_be_redone_of_pages_and_ink() {
        let mut ed = test_util::editor_pages(1, Tool::Hand);
        ed.append_element(stroke("a"));
        ed.add_page();
        ed.do_undo();
        assert_eq!(ed.file.meta.pages.len(), 1);
        ed.append_element(stroke("b"));
        assert!(
            !ed.can_redo(),
            "the removed page does not come back after new ink"
        );
        ed.do_undo();
        ed.do_undo();
        assert!(ink(&ed, "p1").is_empty());
        ed.do_redo();
        ed.add_page();
        assert!(
            !ed.can_redo(),
            "the undone stroke does not come back after a new page"
        );
    }
}
