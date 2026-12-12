//! Reading position per notebook on this device (wish "reading position", 2026-12-12): zoom and scroll position of
//! the page last open, kept across restarts in `reading-views.json` beside the configuration.
//!
//! The page itself travels inside the notebook (`lastPage`, see `Editor::restore_last_page`) and so reaches every
//! device. Zoom and scroll belong to a screen, so they stay on the device, and they apply only while the notebook
//! still opens on the same page: when another device has moved on, its page wins and the view starts fitted.
//! Written in a background job and only when a notebook is left or the app ends, never while drawing.
use crate::editor::{Editor, NotebookView};
use std::path::PathBuf;

/// Most notebooks remembered; the least recently left go first.
const KEEP: usize = 300;

#[derive(Default)]
pub(crate) struct ReadingViews {
    /// Notebook ID → view, most recently left last.
    views: serde_json::Map<String, serde_json::Value>,
}

fn file() -> Option<PathBuf> {
    Some(crate::config_path()?.with_file_name("reading-views.json"))
}

impl ReadingViews {
    /// Reads the file once at start (a few kilobytes).
    pub(crate) fn load() -> Self {
        let views = file()
            .and_then(|path| crate::host::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        Self { views }
    }

    /// The saved view of a notebook, if it was left on the page it opens on now.
    pub(crate) fn restore(&self, editor: &mut Editor) {
        if let Some(view) = self
            .views
            .get(&editor.file.meta.id)
            .and_then(NotebookView::from_json)
            .filter(|view| editor.is_on_page(view))
        {
            editor.restore_notebook_view(&view);
        }
    }

    /// Remembers the view of a notebook being left; writes the file in the background when it changed (`wait`: in
    /// this thread, for the end of the app, when a background job might not finish).
    pub(crate) fn remember(&mut self, editor: &Editor, wait: bool) {
        if editor.path.is_none() || editor.file.meta.id.is_empty() {
            return;
        }
        let value = editor.notebook_view().to_json();
        let id = editor.file.meta.id.clone();
        if self.views.get(&id) == Some(&value) {
            return;
        }
        // Moved to the end: the order says which notebook was left last (serde_json keeps the order here).
        self.views.shift_remove(&id);
        self.views.insert(id, value);
        while self.views.len() > KEEP {
            let Some(oldest) = self.views.keys().next().cloned() else {
                break;
            };
            self.views.shift_remove(&oldest);
        }
        self.write(wait);
    }

    fn write(&self, wait: bool) {
        // Tests never write beside the configuration.
        if cfg!(test) {
            return;
        }
        let Some(path) = file() else { return };
        let text = serde_json::Value::Object(self.views.clone()).to_string();
        let job = move || {
            let tmp = path.with_extension("tmp");
            let _ = crate::host::fs::write(&tmp, text)
                .and_then(|()| crate::host::fs::rename(tmp, path));
        };
        if wait {
            job();
        } else {
            crate::host::spawn_job(job);
        }
    }

    #[cfg(test)]
    pub(crate) fn knows(&self, id: &str) -> bool {
        self.views.contains_key(id)
    }
}
