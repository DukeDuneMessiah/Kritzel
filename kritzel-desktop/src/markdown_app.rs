//! Markdown notes in the app: opening, leaving and creating them, and everything the library does with notebooks
//! (name, folder, favorite, trash, copy) for `.md` files. The page itself is in `markdown`.
use super::markdown::{Act, Loaded, Mode, Note, is_markdown};
use super::*;
use kritzel_core::markdown_files as files;

/// A document read in the background.
pub(super) enum Opened {
    Notebook(Box<KritzelFile>),
    Note(Loaded),
}

/// Blocking: call in the background.
pub(super) fn read(path: &Path) -> Result<Opened, String> {
    if is_markdown(path) {
        markdown::read(path).map(Opened::Note)
    } else {
        host::read_notebook(path).map(|file| Opened::Notebook(Box::new(file)))
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

impl App {
    /// File of the notebook or note on screen.
    pub(super) fn open_path(&self) -> Option<&Path> {
        match &self.note {
            Some(note) => Some(&note.path),
            None => self.editor.as_ref().and_then(|ed| ed.path.as_deref()),
        }
    }

    /// Is a notebook or a note open (otherwise the library shows)?
    pub(super) fn document_open(&self) -> bool {
        self.editor.is_some() || self.note.is_some()
    }

    /// Does the file belong to the open library?
    fn in_library(&self, path: &Path) -> bool {
        path.parent().is_some() && path.parent() == self.lib.data_dir()
    }

    /// Folder of the open note in the library.
    pub(super) fn note_folder(&self) -> Option<String> {
        let note = self.note.as_ref()?;
        Some(
            self.lib
                .meta_of(&note.path)
                .map_or_else(String::new, |meta| meta.folder.clone()),
        )
    }

    /// Folder of the open document, of the library's open level without one.
    pub(super) fn document_folder(&self) -> String {
        match &self.editor {
            Some(ed) => ed.file.meta.folder.clone(),
            None => self
                .note_folder()
                .unwrap_or_else(|| self.lib.current_folder().to_owned()),
        }
    }

    /// The open document as an entry of the tabs.
    pub(super) fn open_entry(&self) -> Option<library::TabEntry> {
        let path = self.open_path().map(Path::to_path_buf).unwrap_or_default();
        let (id, title, color) = match (&self.editor, &self.note) {
            (Some(ed), _) => {
                let meta = &ed.file.meta;
                let color = kritzel_core::library::tab_color(meta);
                (meta.id.clone(), meta.title.clone(), color)
            }
            (None, Some(note)) => match self.lib.meta_of(&note.path) {
                Some(meta) => {
                    let color = kritzel_core::library::tab_color(meta);
                    (meta.id.clone(), meta.title.clone(), color)
                }
                None => {
                    let name = note.name();
                    (name.clone(), files::title(&name).to_owned(), None)
                }
            },
            (None, None) => return None,
        };
        Some(library::TabEntry {
            path,
            id,
            title,
            color,
            placeholder: false,
        })
    }

    /// Shows a note that was just read. The previous document is already put away.
    pub(super) fn show_note(&mut self, path: PathBuf, loaded: Loaded) {
        let mut note = Note::new(path, loaded);
        let name = note.name();
        if self.in_library(&note.path) {
            if let Some(meta) = self.lib.meta_of(&note.path).cloned() {
                note.read_only = self.lib.is_archived_folder(&meta.folder);
                // From now on the note keeps its place among the tabs, however often the file is written.
                if let Err(error) = self.lib.edit_notes(|index| {
                    if !index.notes.contains_key(&meta.id) {
                        index.set(&meta);
                    }
                }) {
                    self.toast(error);
                }
            }
            if !self.cfg.settings.one_note_layout {
                self.classic_tab_opened(&note.path);
            }
            self.lib.mark_opened(&name);
        }
        if note.read_only {
            self.toast("Archiviert · nur ansehen");
        }
        if self.new_note_title.take().as_deref() == Some(note.path.as_path()) {
            note.start_with_title();
        }
        self.note = Some(note);
    }

    /// Puts the open note away; it finishes saving in the background.
    pub(super) fn retire_note(&mut self) {
        if let Some(note) = self.note.take() {
            self.retiring_notes.push(note);
        }
    }

    /// Takes a note that is still saving back instead of reading its file.
    pub(super) fn resume_note(&mut self, path: &Path) -> bool {
        let Some(i) = self.retiring_notes.iter().position(|n| n.path == path) else {
            return false;
        };
        let note = self.retiring_notes.remove(i);
        self.retire_current();
        self.note = Some(note);
        true
    }

    pub(super) fn poll_notes(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let (lost, got) = (self.note_focus && !focused, !self.note_focus && focused);
        self.note_focus = focused;
        // Cards in the open notebook follow their files, but only once a note left just now is on the disk.
        if let Some(ed) = &mut self.editor
            && self.retiring_notes.is_empty()
        {
            if got {
                ed.look_at_notes_again();
            }
            ed.refresh_note_cards(ctx);
        }
        let mut written = Vec::new();
        if let Some(note) = &mut self.note
            && note.tick(ctx, lost, got)
        {
            written.push(note.path.clone());
        }
        let mut failed = None;
        for mut note in std::mem::take(&mut self.retiring_notes) {
            match note.leave(ctx) {
                markdown::Leaving::Saving => self.retiring_notes.push(note),
                markdown::Leaving::Done => written.push(note.path.clone()),
                markdown::Leaving::Failed(error) => {
                    failed = Some(error);
                    // Unsaved text is never dropped: back on screen if there is room, otherwise it keeps trying.
                    if self.document_open() || self.opening.is_some() {
                        self.retiring_notes.push(note);
                    } else {
                        self.note = Some(note);
                    }
                }
            }
        }
        if let Some(error) = failed {
            self.toast(format!("Notiz nicht gespeichert: {error}"));
        }
        for path in written {
            #[cfg(target_arch = "wasm32")]
            let _ = self
                .lib
                .edit_notes(|index| index.touch(&name_of(&path), now_ms()));
            self.lib.note_written(&path);
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.ablage_due |= !self.document_open();
            }
        }
    }

    /// Writes all notes and waits (window closes, storage location changes).
    pub(super) fn save_notes_now(&mut self) -> Result<(), String> {
        let mut result = Ok(());
        for note in self.note.iter_mut().chain(&mut self.retiring_notes) {
            if let Err(error) = note.save_now() {
                result = Err(format!("Notiz nicht gespeichert: {error}"));
            }
        }
        result
    }

    /// The page of the open note.
    pub(super) fn note_ui(&mut self, ui: &mut egui::Ui, th: &Theme) {
        let Some(mut note) = self.note.take() else {
            return;
        };
        let inside = self.in_library(&note.path);
        let mode = Mode::parse(&self.cfg.settings.markdown_view);
        let back = !self.cfg.settings.one_note_layout;
        // The line in the color of the tab, as above the tools of a notebook.
        let line = self.cfg.settings.one_note_layout.then(|| {
            let entry = self.lib.meta_of(&note.path);
            entry.map_or(th.acc, notebook_tabs::notebook_color)
        });
        let act = note.ui(ui, th, &mut self.icons, mode, back, inside, line);
        let path = note.path.clone();
        self.note = Some(note);
        match act {
            None | Some(Act::Store) => {}
            Some(Act::Back) => self.close_editor(),
            Some(Act::Settings) => self.settings_open = true,
            Some(Act::Rename(title)) => self.rename_notebook(&path, &title),
            Some(Act::Link(target)) => self.open_note_link(ui.ctx(), &path, &target),
            Some(Act::SaveAs) => self.start_note_export(ui.ctx(), &path),
            Some(Act::Import) => {
                let bytes = self.note.as_ref().map(Note::bytes).unwrap_or_default();
                let folder = self.lib.current_folder().to_owned();
                self.add_note(files::title(&name_of(&path)), &folder, &bytes);
            }
            Some(Act::Mode(mode)) => {
                self.cfg.settings.markdown_view = mode.name().into();
                if let Err(error) = self.cfg.save() {
                    self.toast(error);
                }
            }
        }
    }

    /// A clicked link: web and mail addresses in the browser, other notes here. Anything else stays closed, a note
    /// from someone else must not start programs.
    fn open_note_link(&mut self, ctx: &egui::Context, from: &Path, target: &str) {
        let Some(local) = kritzel_core::markdown_doc::local_path(target) else {
            if let Err(error) = host::open_url(ctx, target) {
                self.toast(error);
            }
            return;
        };
        let path = from.parent().unwrap_or(Path::new("")).join(local);
        if is_markdown(&path) {
            self.open(&path);
        } else {
            self.toast("Aus einer Notiz öffnen sich nur Webadressen und Markdown-Dateien.");
        }
    }

    /// "Markdown-Notiz": creates the file and opens it with the cursor in its name.
    pub(super) fn new_markdown(&mut self, folder: &str) {
        self.pen_router.cancel();
        if let Some(path) = self.add_note(crate::i18n::t("Neue Notiz"), folder, b"") {
            self.new_note_title = Some(path);
        }
    }

    /// Puts a note into the library and opens it.
    fn add_note(&mut self, title: &str, folder: &str, bytes: &[u8]) -> Option<PathBuf> {
        let result = (|| {
            let data = self.cfg.prepare_data_directory()?;
            let taken = notebook_tabs::taken_names(&data, None);
            let name = files::file_name(title, |n| taken.contains(&n.to_lowercase()));
            let path = data.join(&name);
            host::replace_file(&path, bytes)?;
            let folder = if folder == library::QUICK_FOLDER {
                ""
            } else {
                folder
            };
            self.lib.edit_notes(|index| {
                // Nothing of an earlier note with this name.
                index.forget(&name);
                let mut meta = index.meta(&name, now_ms());
                meta.folder = folder.to_owned();
                index.set(&meta);
            })?;
            Ok::<_, String>(path)
        })();
        match result {
            Ok(path) => {
                self.lib.scan();
                self.open(&path);
                Some(path)
            }
            Err(error) => {
                self.toast(format!("Anlegen fehlgeschlagen: {error}"));
                None
            }
        }
    }

    /// "Markdown öffnen …"
    pub(super) fn pick_markdown(&mut self, ctx: &egui::Context) {
        self.markdown_pick = Some(host::pick_file(
            ctx,
            crate::i18n::t("Markdown öffnen …"),
            markdown::FILTER,
            None,
        ));
    }

    pub(super) fn poll_markdown_pick(&mut self) {
        let Some(result) = self
            .markdown_pick
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        else {
            return;
        };
        self.markdown_pick = None;
        match result {
            Ok(Some(file)) => match file.path {
                // On the PC the file stays where it is. Tablet and browser only hand out a copy: that goes into the
                // library.
                Some(path) if !cfg!(target_os = "android") => self.open(&path),
                _ => match files::decode(&file.bytes) {
                    Ok(_) => {
                        let folder = self.lib.current_folder().to_owned();
                        self.add_note(files::title(&file.name), &folder, &file.bytes);
                    }
                    Err(error) => self.toast(error),
                },
            },
            Ok(None) => {}
            Err(error) => self.toast(error),
        }
    }

    /// Markdown files dropped on the window: a card in an open notebook, otherwise the page of the note.
    pub(super) fn markdown_drops(&mut self, ctx: &egui::Context) {
        let file = ctx.input(|i| {
            let files = &i.raw.dropped_files;
            files.iter().find(|f| is_markdown(f.path())).cloned()
        });
        let Some(file) = file.filter(|_| self.onenote_import.is_none() && !self.settings_open)
        else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let name = name_of(file.path());
        #[cfg(not(target_arch = "wasm32"))]
        host::spawn_job(move || {
            let path = file.path().to_path_buf();
            let _ = tx.send(match std::fs::read(&path) {
                Ok(bytes) => Ok(Some(host::PickedFile {
                    name,
                    bytes,
                    path: Some(path),
                })),
                Err(error) => Err(error.to_string()),
            });
            ctx.request_repaint();
        });
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let _ = tx.send(match file.bytes_async().await {
                Ok(bytes) => Ok(Some(host::PickedFile {
                    name,
                    bytes: bytes.to_vec(),
                    path: None,
                })),
                Err(_) => Err("Datei konnte nicht gelesen werden.".into()),
            });
            ctx.request_repaint();
        });
        match &mut self.editor {
            Some(ed) => ed.drop_note(rx),
            None => self.markdown_pick = Some(rx),
        }
    }

    /// [`App::change_notebook_meta`] for a note: folder, favorite and color stand in the index of the library.
    pub(super) fn change_note_meta(
        &mut self,
        path: &Path,
        edit: impl FnOnce(&mut DocMeta, i64) -> Result<bool, String>,
    ) -> Result<bool, String> {
        if !self.in_library(path) {
            return Err("Die Notiz liegt nicht in der Bibliothek.".into());
        }
        let name = name_of(path);
        let modified = host::modified_ms(path);
        let mut result = Ok(false);
        self.lib.edit_notes(|index| {
            let mut meta = index.meta(&name, modified);
            result = edit(&mut meta, now_ms());
            if result == Ok(true) {
                index.set(&meta);
            }
        })?;
        result
    }

    /// Renames a note: its name is its file name. Open page, tabs and marks follow.
    pub(super) fn rename_note(&mut self, path: &Path, title: &str) {
        let result = (|| {
            let title = title.trim();
            if title.is_empty() {
                return Err("Der Name darf nicht leer sein.".to_owned());
            }
            let old = name_of(path);
            if files::title(&old) == title {
                return Ok(None);
            }
            let dir = path.parent().ok_or("Ungültiger Pfad.")?;
            let taken = notebook_tabs::taken_names(dir, Some(path));
            let name = files::file_name(title, |n| taken.contains(&n.to_lowercase()));
            let target = dir.join(&name);
            // A running save must not bring the old file back.
            for note in self.note.iter_mut().chain(&mut self.retiring_notes) {
                if note.path == path {
                    note.settle();
                }
            }
            host::fs::rename(path, &target)
                .map_err(|e| format!("Datei konnte nicht umbenannt werden: {e}"))?;
            for note in self.note.iter_mut().chain(&mut self.retiring_notes) {
                if note.path == path {
                    note.moved(target.clone());
                }
            }
            if self.in_library(path) {
                self.lib.edit_notes(|index| index.rename(&old, &name))?;
                self.lib.renamed_note(&old, &name);
            }
            Ok(Some((old, name, target)))
        })();
        match result {
            Ok(Some((old, name, target))) => {
                let settings = &mut self.cfg.settings;
                let mut moved = false;
                for id in settings
                    .pinned_tabs
                    .iter_mut()
                    .chain(settings.tab_order.iter_mut())
                    .filter(|id| **id == old)
                {
                    id.clone_from(&name);
                    moved = true;
                }
                if moved && let Err(error) = self.cfg.save() {
                    self.toast(error);
                }
                self.classic_tab_moved(path, &target);
                if self.tab_synced.as_deref() == Some(path) {
                    self.tab_synced = Some(target);
                }
                self.lib.scan();
            }
            Ok(None) => {}
            Err(error) => {
                if let Some(note) = self.note.as_mut().filter(|note| note.path == path) {
                    // The field shows the valid name again.
                    note.moved(path.to_path_buf());
                }
                self.toast(error);
            }
        }
    }

    pub(super) fn duplicate_note(&mut self, path: &Path) -> Result<String, String> {
        let open = self
            .note
            .iter()
            .chain(&self.retiring_notes)
            .find(|note| note.path == path);
        let bytes = match open {
            Some(note) => note.bytes(),
            None => host::fs::read(path).map_err(|e| e.to_string())?,
        };
        let dir = path.parent().ok_or("Ungültiger Pfad.")?;
        let taken = notebook_tabs::taken_names(dir, None);
        let old = name_of(path);
        let name = files::file_name(files::title(&old), |n| taken.contains(&n.to_lowercase()));
        host::replace_file(&dir.join(&name), &bytes)?;
        self.lib.edit_notes(|index| {
            let mut meta = index.meta(&old, now_ms());
            meta.id.clone_from(&name);
            meta.created = now_ms();
            index.set(&meta);
        })?;
        self.lib.scan();
        Ok(files::title(&name).to_owned())
    }

    /// "Als Datei speichern (.md)": the text as it is on screen.
    pub(super) fn start_note_export(&mut self, ctx: &egui::Context, path: &Path) {
        let open = self.note.as_ref().filter(|note| note.path == path);
        let bytes = match open {
            Some(note) => Ok(note.bytes()),
            None => host::fs::read(path).map_err(|e| e.to_string()),
        };
        match bytes {
            Ok(bytes) => {
                let name = format!("{}.md", files::title(&name_of(path)));
                self.export_bytes(
                    ctx,
                    bytes,
                    name,
                    "Markdown-Datei speichern",
                    markdown::FILTER,
                    path.parent(),
                );
            }
            Err(error) => self.toast(format!("Notiz konnte nicht gelesen werden: {error}")),
        }
    }
}
