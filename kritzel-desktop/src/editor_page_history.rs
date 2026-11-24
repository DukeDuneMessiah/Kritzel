//! Undo for page operations like Android's `PageOp` (`EditorController.undoPageOp`): add, duplicate, delete
//! and move pages, background and paper color. The element history is per page and is cleared on
//! page switch; this history stays and takes effect as soon as the page's element history is empty.

use super::*;
use kritzel_core::model::Page;

const LIMIT: usize = 50;

/// Page list, contents of pages that would be missing after the switch, covers and the current page.
pub(super) struct PageSnap {
    pages: Vec<PageRef>,
    contents: Vec<(String, Page)>,
    study: Option<Vec<u8>>,
    current: String,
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
        }
    }

    /// Call before a page operation. `removed` are pages that the operation removes.
    pub(super) fn record_pages(&mut self, removed: &[&str]) {
        let snap = self.page_snap(removed);
        self.page_undo.push(snap);
        if self.page_undo.len() > LIMIT {
            self.page_undo.remove(0);
        }
        self.page_redo.clear();
        self.attach_changed();
        // Page indices change: the sidebar's selection would point at other pages.
        self.media.page_sel.clear();
    }

    /// Restores `target` and returns the previous state for the opposite direction.
    fn swap_pages(&mut self, target: PageSnap) -> PageSnap {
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
        let now = self.swap_pages(snap);
        self.page_redo.push(now);
        true
    }

    pub(super) fn redo_pages(&mut self) -> bool {
        let Some(snap) = self.page_redo.pop() else {
            return false;
        };
        let now = self.swap_pages(snap);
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
}
