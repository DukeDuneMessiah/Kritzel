//! Library notebook actions like the legacy Android app (`LibraryController.duplicateSelected`, `mergeSelected`).
//! Copying pages, images, sources and covers happens in the core (`notebook_copy`); here only reading and saving.
use super::*;

/// File being handed out: pending target choice, its content and the extension for a name typed without one.
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct FileExport {
    picker: std::sync::mpsc::Receiver<Option<PathBuf>>,
    bytes: Vec<u8>,
    extension: &'static str,
}

impl App {
    /// New notebook ID as when creating one, never the same twice in a session.
    pub(super) fn fresh_notebook_id(&mut self) -> String {
        let now = now_ms();
        let id = now.max(self.last_new_id + 1);
        self.last_new_id = id;
        format!("{id:x}")
    }

    /// Read a notebook; save an open notebook first so the copy has the current state.
    pub(super) fn read_current_notebook(&mut self, path: &Path) -> Result<KritzelFile, String> {
        if let Some(ed) = self
            .editor
            .as_mut()
            .filter(|ed| ed.path.as_deref() == Some(path))
        {
            ed.save()?;
            return Ok(ed.file.clone());
        }
        host::read_notebook(path)
    }

    /// Save a new notebook and add it to the library.
    pub(super) fn store_new_notebook(&mut self, file: &KritzelFile) -> Result<PathBuf, String> {
        let data = self.cfg.prepare_data_directory()?;
        let path = self.new_notebook_path(&data, &file.meta);
        host::save_notebook(file, &path)?;
        self.lib.scan();
        Ok(path)
    }

    /// "Als Datei speichern (.kritzel)" (save as file): copy the notebook as it lies on disk to a chosen location.
    /// Same archive as in the legacy Android app and on PC; a file with the same ID does not silently replace another
    /// notebook there when opened (the ID stays the same, import creates a copy on collision).
    pub(super) fn start_archive_export(&mut self, ctx: &egui::Context, path: &Path) {
        if markdown::is_markdown(path) {
            self.start_note_export(ctx, path);
            return;
        }
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.toast(format!("Heft konnte nicht gelesen werden: {error}"));
                return;
            }
        };
        let title = host::read_notebook_meta(path)
            .map(|meta| kritzel_core::library::clean_name(&meta.title))
            .ok()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Kritzel".into());
        self.export_bytes(
            ctx,
            bytes,
            format!("{title}.kritzel"),
            "Heft speichern",
            ("Kritzel-Heft", &["kritzel"]),
            path.parent(),
        );
    }

    /// Hands `bytes` out as a file: at a chosen place, in the browser as a download.
    pub(super) fn export_bytes(
        &mut self,
        ctx: &egui::Context,
        bytes: Vec<u8>,
        name: String,
        title: &'static str,
        filter: (&'static str, &'static [&'static str]),
        directory: Option<&Path>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.archive_export = Some(FileExport {
                picker: host::pick_save_path(
                    ctx,
                    title,
                    name,
                    filter,
                    directory.map(Path::to_path_buf),
                ),
                bytes,
                extension: filter.1[0],
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (ctx, title, filter, directory);
            match web::download(&bytes, &name) {
                Ok(()) => self.toast("Datei heruntergeladen."),
                Err(error) => self.toast(format!("Download fehlgeschlagen: {error:?}")),
            }
        }
    }

    /// Wait for the "save as file" target and write the file (on Android then copied to the target).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn poll_archive_export(&mut self) {
        let Some(export) = &self.archive_export else {
            return;
        };
        let Ok(chosen) = export.picker.try_recv() else {
            return;
        };
        let Some(FileExport {
            bytes, extension, ..
        }) = self.archive_export.take()
        else {
            return;
        };
        let Some(mut target) = chosen else {
            return;
        };
        if target.extension().is_none() {
            target.set_extension(extension);
        }
        match host::write_linked(&target, &bytes) {
            Ok(()) => self.toast(format!(
                "Datei gespeichert: {}",
                target.file_name().unwrap_or_default().to_string_lossy()
            )),
            Err(error) => self.toast(format!("Speichern fehlgeschlagen: {error}")),
        }
    }

    pub(super) fn duplicate_notebook(&mut self, path: &Path) {
        let result = if markdown::is_markdown(path) {
            self.duplicate_note(path)
        } else {
            self.copy_notebook(path)
        };
        match result {
            Ok(title) => self.toast(format!("„{title}“ angelegt.")),
            Err(error) => self.toast(format!("Duplizieren fehlgeschlagen: {error}")),
        }
    }

    fn copy_notebook(&mut self, path: &Path) -> Result<String, String> {
        self.read_current_notebook(path).and_then(|file| {
            let id = self.fresh_notebook_id();
            let copy = kritzel_core::notebook_copy::duplicate(&file, &id, now_ms())?;
            self.store_new_notebook(&copy)?;
            Ok(copy.meta.title)
        })
    }
}

impl App {
    /// Android `createSolutionNotebook` / `createCorrected`: an empty solution notebook for the task `path` or, with
    /// `corrected`, the corrected copy of the solved notebook `path`.
    pub(super) fn create_task_notebook(&mut self, path: &Path, corrected: bool) {
        // Background and spacing as in the legacy Android app's "Aufgaben lösen" (solve tasks) dialog (last chosen,
        // here from the settings).
        let template = self.cfg.settings.solve_template.clone();
        let spacing = if template == "BLANK" {
            0.0
        } else {
            self.cfg.settings.solve_spacing_mm * 72.0 / 25.4
        };
        let result = (|| {
            let id = self.fresh_notebook_id();
            let file = if corrected {
                let solved = self.read_current_notebook(path)?;
                kritzel_core::notebook_new::corrected(&solved, &id, now_ms())?
            } else {
                let meta = host::read_notebook_meta(path)?;
                kritzel_core::notebook_new::solution_notebook(
                    &meta,
                    &template,
                    spacing,
                    &id,
                    now_ms(),
                )?
            };
            let stored = self.store_new_notebook(&file)?;
            Ok::<_, String>((file.meta.title, stored))
        })();
        match result {
            Ok((title, stored)) => {
                self.toast(format!("„{title}“ angelegt."));
                // A new solution notebook opens immediately and asks for the first task (legacy Android app
                // `pendingTaskPicker`).
                if !corrected {
                    self.open(&stored);
                    let s = self.cfg.settings.clone();
                    if let Some(ed) = self.editor.as_mut() {
                        let docs = self.lib.split_candidates(&ed.file.meta.id);
                        let _ = ed.begin_task_picker(
                            docs,
                            &s.task_doc_id,
                            s.task_page,
                            s.task_remove_bg,
                        );
                    }
                }
            }
            Err(error) => self.toast(format!("Nicht angelegt: {error}")),
        }
    }

    /// Android `appendToNotebook`: the quick note's pages go to the end of the notebook, the note goes to the trash.
    pub(super) fn append_quick_note(&mut self, note: &Path, target: &Path) {
        let result = (|| {
            let source = self.read_current_notebook(note)?;
            let book = self.read_current_notebook(target)?;
            let joined = kritzel_core::notebook_copy::append_pages(&book, &source, now_ms())?;
            host::save_notebook(&joined, target)?;
            self.lib.scan();
            self.lib.set_trashed(&source.meta.id, true)?;
            Ok::<_, String>((joined.meta.title.clone(), joined.meta.pages.len()))
        })();
        match result {
            Ok((title, pages)) => self.toast(format!(
                "An „{title}“ angehängt (jetzt {pages} Seiten). Die Notiz liegt im Papierkorb."
            )),
            Err(error) => self.toast(format!("Anhängen nicht möglich: {error}")),
        }
    }
}

impl App {
    /// Run a bulk action of the selection bar; afterwards the selection ends as on Android.
    pub(super) fn selection_action(&mut self, action: library::SelectionAction) {
        use kritzel_core::library::{FolderFlag, move_to_folder, set_favorite};
        use library::SelectionAction as S;
        let mut failed = 0usize;
        let mut message = None;
        match action {
            S::Favorite(paths, folders, on) => {
                for path in paths {
                    failed += self
                        .change_notebook_meta(&path, |meta, _| Ok(set_favorite(meta, on)))
                        .is_err() as usize;
                }
                for folder in folders {
                    failed += self
                        .lib
                        .edit_library_file(|t| {
                            kritzel_core::library::set_folder_flag(
                                t,
                                FolderFlag::Favorite,
                                &folder,
                                on,
                            )
                        })
                        .is_err() as usize;
                }
            }
            S::Duplicate(paths) => {
                for path in paths {
                    self.duplicate_notebook(&path);
                }
            }
            S::Move(paths, folder) => {
                for path in paths {
                    failed += self
                        .change_notebook_meta(&path, |meta, now| {
                            Ok(move_to_folder(meta, &folder, now))
                        })
                        .is_err() as usize;
                }
            }
            S::Trash(ids) => {
                let n = ids.len();
                let (notes, ids): (Vec<String>, Vec<String>) = ids
                    .into_iter()
                    .partition(|id| kritzel_core::markdown_files::is_note(id));
                for id in &notes {
                    failed += self.lib.set_trashed(id, true).is_err() as usize;
                }
                let result = if ids.is_empty() {
                    Ok(())
                } else {
                    self.lib.edit_library_file(|text| {
                        let mut out = text.map(str::to_string);
                        for id in &ids {
                            out = Some(kritzel_core::library::set_trashed(
                                out.as_deref(),
                                id,
                                true,
                            )?);
                        }
                        out.ok_or_else(|| "Nichts ausgewählt.".to_string())
                    })
                };
                match result {
                    Ok(()) => {
                        #[cfg(not(target_arch = "wasm32"))]
                        self.queue_auto_sync(&ids, true);
                        message = Some(format!(
                            "{n} Heft(e) im Papierkorb. Dort lassen sie sich wiederherstellen."
                        ))
                    }
                    Err(error) => message = Some(error),
                }
            }
            S::Archive(folders, on) => {
                for folder in folders {
                    let all = self.lib.every_folder();
                    failed += self
                        .lib
                        .edit_library_file(|t| {
                            if on {
                                kritzel_core::library::set_folder_flag(
                                    t,
                                    FolderFlag::Archived,
                                    &folder,
                                    true,
                                )
                            } else {
                                // Also from within an archived folder tree (the flag applies to the whole tree).
                                kritzel_core::library::unarchive_folder(t, &folder, &all)
                            }
                        })
                        .is_err() as usize;
                }
            }
            S::Merge(paths, title) => message = Some(self.merge_notebooks(&paths, &title)),
        }
        self.lib.clear_selection();
        self.lib.scan();
        if failed > 0 {
            self.toast(format!(
                "{failed} Eintrag/Einträge konnten nicht geändert werden."
            ));
        } else if let Some(message) = message {
            self.toast(message);
        }
    }

    /// Merge notebooks into a new one (core `notebook_copy::merge`), ordered by creation.
    fn merge_notebooks(&mut self, paths: &[PathBuf], title: &str) -> String {
        let result = (|| {
            let mut files = vec![];
            for path in paths {
                files.push(self.read_current_notebook(path)?);
            }
            files.sort_by_key(|f| f.meta.created);
            let id = self.fresh_notebook_id();
            let parts: Vec<&KritzelFile> = files.iter().collect();
            let merged = kritzel_core::notebook_copy::merge(&parts, &id, title, now_ms())?;
            self.store_new_notebook(&merged)?;
            Ok::<_, String>(merged)
        })();
        match result {
            Ok(m) => format!(
                "„{}“ mit {} Seiten erstellt",
                m.meta.title,
                m.meta.pages.len()
            ),
            Err(error) => format!("Zusammenfügen nicht möglich: {error}"),
        }
    }
}

impl App {
    /// "PDF öffnen …" (open PDF) in the library: start the file picker (also in the browser), several files at once
    /// possible. Starts in the folder of the last selection; without a remembered (or no longer existing) folder the
    /// system chooses.
    pub(super) fn start_pdf_import(&mut self, ctx: &egui::Context) {
        self.pick_for_import(
            ctx,
            "PDF oder Heft (.kritzel) öffnen",
            ("PDF oder Kritzel-Heft", &["pdf", "kritzel"]),
            None,
        );
    }

    /// "Andere Dateitypen importieren" (import other file types): start the chosen importer.
    pub(super) fn start_other_import(&mut self, kind: library::OtherImport, ctx: &egui::Context) {
        match kind {
            library::OtherImport::OneNote => self.open_onenote_import(),
            library::OtherImport::PdfFolder => self.open_pdf_folder_import(),
            // Greyed out in the menus; nothing to start.
            library::OtherImport::Planned(_) => {}
            // Goodnotes notebooks come as whole folder trees: the folder dialog (shared with OneNote) takes files and
            // folders and keeps the Goodnotes folders.
            library::OtherImport::Format("goodnotes") => self.open_goodnotes_import(),
            // Formats of the core registry (`kritzel_core::interchange`), e.g. Xournal++ or the editable PDF export
            // of Goodnotes. The chosen format is tried first; a file of another known format is still recognized.
            library::OtherImport::Format(id) => {
                if let Some(info) = kritzel_core::interchange::importer(id).map(|i| i.info()) {
                    self.pick_for_import(
                        ctx,
                        "Datei importieren",
                        (info.name, info.extensions),
                        Some(id),
                    );
                }
            }
        }
    }

    /// File picker whose files the library import takes over ([`Self::poll_pdf_import`]).
    fn pick_for_import(
        &mut self,
        ctx: &egui::Context,
        title: &'static str,
        filter: (&'static str, &'static [&'static str]),
        format: Option<&'static str>,
    ) {
        if self.pdf_import.is_some() || self.pdf_import_job.is_some() {
            return;
        }
        self.import_format = format;
        let directory = self.cfg.last_import_dir.clone().filter(|dir| dir.is_dir());
        self.pdf_import = Some(host::pick_files(ctx, title, filter, directory));
    }

    /// Create notebooks from the chosen PDFs (core `assets::pdf_notebook`). One file opens immediately, several end up
    /// side by side in the library's current folder, and a notice says how many.
    ///
    /// Converting a PDF (pages, handwriting from ink annotations, `kritzel_core::pdf_ink`) runs as a background job:
    /// a Goodnotes export with 18,000 strokes takes most of a second. Only saving the finished notebooks happens
    /// here, as before.
    pub(super) fn poll_pdf_import(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pdf_import_job {
            match rx.try_recv() {
                Ok((mut prepared, folder)) => {
                    self.pdf_import_job = None;
                    if let [file] = &mut prepared[..]
                        && let Some((names, source)) = file.missing.take()
                        && let Prepared::Imported(Ok((notebook, _))) = &file.what
                    {
                        self.missing_companion = Some(MissingCompanion {
                            id: notebook.meta.id.clone(),
                            now: notebook.meta.created,
                            prepared,
                            folder,
                            name: names.into_iter().next().unwrap_or_default(),
                            source,
                            pick: None,
                        });
                        return;
                    }
                    let (opened, message) = self.finish_picked(prepared, &folder);
                    if let Some(path) = opened {
                        self.open(&path);
                    }
                    if let Some(message) = message {
                        self.toast(message);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pdf_import_job = None,
            }
            return;
        }
        let Some(result) = host::poll_files(&mut self.pdf_import) else {
            return;
        };
        let picked = match result {
            Ok(picked) if !picked.is_empty() => picked,
            Ok(_) => return,
            Err(error) => {
                self.toast(error);
                return;
            }
        };
        // The next file picker starts here.
        if let Some(dir) = picked
            .iter()
            .find_map(|file| file.path.as_ref()?.parent().map(Path::to_path_buf))
            && self.cfg.last_import_dir.as_ref() != Some(&dir)
        {
            self.cfg.last_import_dir = Some(dir);
            if let Err(error) = self.cfg.save() {
                self.toast(error);
            }
        }
        let picked = sorted_picks(picked);
        let ids = self.fresh_notebook_ids(picked.len());
        let folder = self.lib.current_folder().to_string();
        let now = now_ms();
        let format = self.import_format.take();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pdf_import_job = Some(rx);
        let repaint = ctx.clone();
        host::spawn_job(move || {
            let _ = tx.send((prepare_picked(picked, ids, now, format), folder));
            repaint.request_repaint();
        });
    }

    /// IDs like [`Self::fresh_notebook_id`], reserved in advance for a background job.
    fn fresh_notebook_ids(&mut self, count: usize) -> Vec<String> {
        (0..count).map(|_| self.fresh_notebook_id()).collect()
    }

    /// Take over the chosen files: `.kritzel` as a notebook, everything else as a PDF notebook, all in the library's
    /// current folder, ordered by file name. Returns the notebook to open (only for exactly one file) and a notice.
    /// Synchronous variant of [`Self::poll_pdf_import`].
    #[cfg(test)]
    pub(super) fn import_picked(
        &mut self,
        picked: Vec<host::PickedFile>,
    ) -> (Option<PathBuf>, Option<String>) {
        let picked = sorted_picks(picked);
        let ids = self.fresh_notebook_ids(picked.len());
        let folder = self.lib.current_folder().to_string();
        let prepared = prepare_picked(picked, ids, now_ms(), None);
        self.finish_picked(prepared, &folder)
    }

    /// Saves the prepared files into `folder` and builds the notice.
    fn finish_picked(
        &mut self,
        prepared: Vec<PreparedFile>,
        folder: &str,
    ) -> (Option<PathBuf>, Option<String>) {
        let single = prepared.len() == 1;
        let total = prepared.len();
        let mut imported = Vec::with_capacity(total);
        let mut failed = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for file in prepared {
            let result = match file.what {
                Prepared::Archive(bytes) => self.store_archive_notebook(&bytes, folder),
                Prepared::Imported(notebook) => notebook.and_then(|(notebook, report)| {
                    for note in report {
                        if !notes.contains(&note) {
                            notes.push(note);
                        }
                    }
                    self.store_pdf_notebook(*notebook, folder)
                }),
            };
            match result {
                Ok(path) => imported.push(path),
                Err(error) => failed.push(format!("{}: {error}", file.name)),
            }
        }
        // What the importers converted or could not take over (e.g. a missing background PDF).
        let notes = (!notes.is_empty()).then(|| {
            notes
                .iter()
                .map(|n| crate::translate_note(n))
                .collect::<Vec<_>>()
                .join(" ")
        });
        if single {
            return match (imported.pop(), failed.pop()) {
                (Some(path), _) => (Some(path), notes),
                (None, Some(error)) => (None, Some(format!("Nicht geöffnet: {error}"))),
                (None, None) => (None, None),
            };
        }
        self.lib.scan();
        let folder = match folder {
            "" => "Bibliothek".to_owned(),
            folder => format!("„{folder}“"),
        };
        let mut message = format!(
            "{} von {total} Dateien in {folder} übernommen.",
            imported.len()
        );
        if !failed.is_empty() {
            message.push_str(&format!(" Nicht übernommen: {}", failed.join("; ")));
        }
        if let Some(notes) = notes {
            message.push(' ');
            message.push_str(&notes);
        }
        (None, Some(message))
    }

    /// Takes over a `.kritzel` archive. With its own ID, so the OneDrive sync recognizes it; if the ID already
    /// exists here, a copy is created instead (never replace an existing notebook).
    ///
    /// Folder: whoever "opens" in a subject folder gets the notebook there (as with PDFs). From the top level the
    /// folder the archive brings along stays (so the import restores a backup in its place).
    #[cfg(test)]
    pub(super) fn import_archive_notebook(&mut self, bytes: &[u8]) -> Result<PathBuf, String> {
        let folder = self.lib.current_folder().to_string();
        self.store_archive_notebook(bytes, &folder)
    }

    /// [`Self::import_archive_notebook`] into the library folder `folder`.
    fn store_archive_notebook(&mut self, bytes: &[u8], folder: &str) -> Result<PathBuf, String> {
        let file = KritzelFile::read(bytes).map_err(|e| e.to_string())?;
        let data = self.cfg.prepare_data_directory()?;
        let mut file = if data.join(format!("{}.kritzel", file.meta.id)).exists() {
            let id = self.fresh_notebook_id();
            kritzel_core::notebook_copy::duplicate(&file, &id, now_ms())?
        } else {
            file
        };
        if !folder.is_empty() && folder != library::QUICK_FOLDER {
            file.meta.folder = folder.to_string();
        }
        self.store_new_notebook(&file)
    }

    #[cfg(test)]
    pub(super) fn import_pdf_notebook(
        &mut self,
        picked: host::PickedFile,
    ) -> Result<PathBuf, String> {
        let id = self.fresh_notebook_id();
        let (file, _, _) = import_file(picked, id, now_ms(), Some("pdf"), None)?;
        let folder = self.lib.current_folder().to_string();
        self.store_pdf_notebook(file, &folder)
    }

    fn store_pdf_notebook(
        &mut self,
        mut file: KritzelFile,
        folder: &str,
    ) -> Result<PathBuf, String> {
        if folder != library::QUICK_FOLDER {
            file.meta.folder = folder.to_string();
        }
        self.store_new_notebook(&file)
    }
}

/// A chosen file after the background part of the import.
pub(super) struct PreparedFile {
    name: String,
    what: Prepared,
    /// Companion files the import did not find (e.g. the background PDF of a Xournal++ file), with the chosen file
    /// kept so the import can run again once the user points at them.
    missing: Option<(Vec<String>, host::PickedFile)>,
}

/// Dialog after importing one file whose companion was not found ("Hintergrund-PDF fehlt"): choose it, or take the
/// notebook without it.
pub(super) struct MissingCompanion {
    /// The import as it is, used when the user goes on without the file.
    prepared: Vec<PreparedFile>,
    folder: String,
    /// Name of the missing file, as the document names it.
    name: String,
    source: host::PickedFile,
    id: String,
    now: i64,
    pick: Option<host::FilePicker>,
}

enum Prepared {
    /// A Kritzel notebook (archive from the legacy Android app, PC or tablet): read when saving, because whether it
    /// needs a new ID depends on the library.
    Archive(Vec<u8>),
    /// Everything else, already converted by an importer of the core registry (`kritzel_core::interchange`) into a
    /// notebook with the importer's notices, or the reason why not.
    Imported(Result<(Box<KritzelFile>, Vec<String>), String>),
}

fn sorted_picks(mut picked: Vec<host::PickedFile>) -> Vec<host::PickedFile> {
    picked.sort_by_key(|file| file.name.to_lowercase());
    picked
}

/// Background part of the import: no access to the app, only computation. `ids` has one ID per file.
/// `format`: the importer chosen in the menu (`FormatInfo::id`), tried before detection.
fn prepare_picked(
    picked: Vec<host::PickedFile>,
    ids: Vec<String>,
    now: i64,
    format: Option<&'static str>,
) -> Vec<PreparedFile> {
    picked
        .into_iter()
        .zip(ids)
        .enumerate()
        .map(|(index, (file, id))| {
            let name = file.name.clone();
            if name.to_ascii_lowercase().ends_with(".kritzel") {
                return PreparedFile {
                    name,
                    what: Prepared::Archive(file.bytes),
                    missing: None,
                };
            }
            // Only importers that read companion files can miss one; keep a copy of the chosen file for those so
            // the import can run again with the file the user points at.
            let keep = reads_companions(&file).then(|| host::PickedFile {
                name: file.name.clone(),
                bytes: file.bytes.clone(),
                path: file.path.clone(),
            });
            // One millisecond apart, so the creation order follows the file names.
            let result = import_file(file, id, now + index as i64, format, None);
            let missing = match (&result, keep) {
                (Ok((_, _, missing)), Some(source)) if !missing.is_empty() => {
                    Some((missing.clone(), source))
                }
                _ => None,
            };
            PreparedFile {
                name,
                what: Prepared::Imported(result.map(|(file, notes, _)| (Box::new(file), notes))),
                missing,
            }
        })
        .collect()
}

/// Notebook from a file of another app, titled after the file name: the importer chosen in the menu if it can read
/// the file, otherwise the one the core detects (`kritzel_core::interchange::detect`). Runs in the background job.
fn import_file(
    picked: host::PickedFile,
    id: String,
    now: i64,
    format: Option<&'static str>,
    extra: Option<(&str, &[u8])>,
) -> Result<(KritzelFile, Vec<String>, Vec<String>), String> {
    use kritzel_core::interchange::{self as formats, Confidence};
    let importer = format
        .and_then(formats::importer)
        .filter(|i| i.sniff(&picked.name, &picked.bytes) > Confidence::No)
        .or_else(|| formats::detect(&picked.name, &picked.bytes))
        .ok_or_else(|| "Dieses Dateiformat kann Kritzel nicht lesen.".to_string())?;
    let title = formats::title_from_name(&picked.name, importer);
    let disk = DiskCompanions(
        picked
            .path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf),
    );
    let companions = ChosenCompanion { disk, extra };
    let imported = importer.import(
        formats::ImportInput {
            name: &picked.name,
            bytes: picked.bytes,
            companions: &companions,
        },
        formats::ImportContext { id, title, now },
    )?;
    Ok((
        imported.file,
        imported.report.notes,
        imported.report.missing,
    ))
}

/// Whether the importer for this file reads companion files (today only Xournal++ with its background PDF).
fn reads_companions(picked: &host::PickedFile) -> bool {
    let lower = picked.name.to_ascii_lowercase();
    lower.ends_with(".xopp") || lower.ends_with(".xoj")
}

/// The disk companions plus one file the user chose for a missing one: it answers every reference with the same
/// file name, whatever folder the document wrote before it.
struct ChosenCompanion<'a> {
    disk: DiskCompanions,
    extra: Option<(&'a str, &'a [u8])>,
}

impl kritzel_core::interchange::Companions for ChosenCompanion<'_> {
    fn read(&self, reference: &str) -> Option<Vec<u8>> {
        if let Some((name, bytes)) = self.extra {
            let base = reference.rsplit(['/', '\\']).next().unwrap_or(reference);
            if base.eq_ignore_ascii_case(name) {
                return Some(bytes.to_vec());
            }
        }
        self.disk.read(reference)
    }
}

/// Files an imported file refers to, e.g. the background PDF of a Xournal++ file: an absolute path or a name next to
/// the imported file. Only PDFs and pictures up to 256 MiB are read; the browser has no paths.
// The browser reads no companions, so it never looks at the folder.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct DiskCompanions(Option<PathBuf>);

impl kritzel_core::interchange::Companions for DiskCompanions {
    #[cfg(target_arch = "wasm32")]
    fn read(&self, _reference: &str) -> Option<Vec<u8>> {
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read(&self, reference: &str) -> Option<Vec<u8>> {
        let lower = reference.to_ascii_lowercase();
        let allowed = [".pdf", ".png", ".jpg", ".jpeg", ".gif", ".webp"];
        if !allowed.iter().any(|ext| lower.ends_with(ext)) {
            return None;
        }
        let path = Path::new(reference);
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.0.as_ref()?.join(path)
        };
        let meta = std::fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > 256 << 20 {
            return None;
        }
        std::fs::read(&path).ok()
    }
}

impl App {
    /// "Hintergrund-PDF fehlt": the imported file names a companion (Xournal++ background PDF) that is neither inside
    /// it nor beside it. Choosing the file runs the import again in the background with it; "Ohne Hintergrund" keeps
    /// the notebook as it was imported. Only for a single file; several files keep the notice in the summary.
    pub(super) fn missing_companion_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut dialog) = self.missing_companion.take() else {
            return;
        };
        if let Some(result) = host::poll_file(&mut dialog.pick) {
            match result {
                Ok(Some(chosen)) => {
                    let MissingCompanion {
                        folder,
                        name,
                        source,
                        id,
                        now,
                        ..
                    } = dialog;
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.pdf_import_job = Some(rx);
                    let repaint = ctx.clone();
                    host::spawn_job(move || {
                        let file_name = source.name.clone();
                        let keep = host::PickedFile {
                            name: source.name.clone(),
                            bytes: source.bytes.clone(),
                            path: source.path.clone(),
                        };
                        let result = import_file(
                            source,
                            id,
                            now,
                            None,
                            Some((name.as_str(), chosen.bytes.as_slice())),
                        );
                        // Still missing (another companion, or a file that is no PDF): ask again.
                        let missing = match &result {
                            Ok((_, _, missing)) if !missing.is_empty() => {
                                Some((missing.clone(), keep))
                            }
                            _ => None,
                        };
                        let prepared = vec![PreparedFile {
                            name: file_name,
                            what: Prepared::Imported(
                                result.map(|(file, notes, _)| (Box::new(file), notes)),
                            ),
                            missing,
                        }];
                        let _ = tx.send((prepared, folder));
                        repaint.request_repaint();
                    });
                    return;
                }
                Ok(None) => {}
                Err(error) => self.toast(error),
            }
        }
        let mut choice = None;
        let modal = material::card(
            ctx,
            th,
            egui::Id::unique("missing_companion"),
            400.0,
            |ui| {
                material::card_title(
                    ui,
                    th,
                    "Hintergrund-PDF fehlt",
                    Some(&crate::i18n::trs(format!(
                        "„{}“ nennt die PDF „{}“ als Hintergrund, sie liegt aber nicht daneben. Wähle die PDF, dann kommen die Seiten mit Hintergrund.",
                        dialog.source.name, dialog.name
                    ))),
                );
                ui.add_space(6.0);
                if dialog.pick.is_some() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("PDF wird ausgewählt …"))
                            .font(theme::font(12.5, theme::W::Medium))
                            .color(th.muted),
                    );
                }
                choice =
                    material::card_buttons(ui, th, Some("Ohne Hintergrund"), "PDF wählen …", false);
            },
        );
        match choice {
            Some(true) if dialog.pick.is_none() => {
                let directory = dialog
                    .source
                    .path
                    .as_ref()
                    .and_then(|path| path.parent())
                    .map(Path::to_path_buf);
                dialog.pick = Some(host::pick_file(
                    ctx,
                    "Hintergrund-PDF wählen",
                    ("PDF", &["pdf"]),
                    directory,
                ));
            }
            Some(false) => {
                self.finish_missing_without(dialog);
                return;
            }
            _ if modal.should_close() && dialog.pick.is_none() => {
                self.finish_missing_without(dialog);
                return;
            }
            _ => {}
        }
        self.missing_companion = Some(dialog);
    }

    /// Takes the import as it was, without the missing file (its notice says what is missing).
    fn finish_missing_without(&mut self, dialog: MissingCompanion) {
        let (opened, message) = self.finish_picked(dialog.prepared, &dialog.folder);
        if let Some(path) = opened {
            self.open(&path);
        }
        if let Some(message) = message {
            self.toast(message);
        }
    }
}

/// "Lösungsheft erstellen" (create solution notebook) dialog like the legacy Android app: notebook background and line
/// spacing.
pub(super) struct SolveDialog {
    pub path: PathBuf,
    template: String,
    mm: f64,
}

impl App {
    pub(super) fn open_solve_dialog(&mut self, path: PathBuf) {
        let s = &self.cfg.settings;
        let template =
            if kritzel_core::page_template::TEMPLATES.contains(&s.solve_template.as_str()) {
                s.solve_template.clone()
            } else {
                "GRID".into()
            };
        self.solve_dialog = Some(SolveDialog {
            path,
            template,
            mm: s.solve_spacing_mm.clamp(3.0, 12.0),
        });
    }

    pub(super) fn solve_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut dialog) = self.solve_dialog.take() else {
            return;
        };
        let mut choice = None;
        let modal = material::dialog(ctx, th, egui::Id::unique("solve_dialog"), 312.0, |ui| {
            material::title(ui, th, "Lösungsheft erstellen");
            ui.label(
                egui::RichText::new(crate::i18n::t("Hintergrund des Hefts"))
                    .font(font(14.0, W::Semi))
                    .color(th.ink),
            );
            ui.add_space(4.0);
            for (tpl, label) in [
                ("BLANK", "Leer"),
                ("LINED", "Liniert"),
                ("GRID", "Kariert"),
                ("DOTS", "Gepunktet"),
            ] {
                if material::radio_row(ui, th, dialog.template == tpl, label) {
                    dialog.template = tpl.to_owned();
                }
            }
            if dialog.template != "BLANK" {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(crate::i18n::trs(format!("Abstand: {:.1} mm", dialog.mm)))
                        .font(font(15.0, W::Regular))
                        .color(th.muted),
                );
                material::slider(ui, th, &mut dialog.mm, (3.0, 12.0), 0.5);
            }
            ui.add_space(24.0);
            choice = material::buttons(ui, th, &["Abbrechen", "Erstellen"]);
        });
        if choice == Some(1) {
            self.cfg.settings.solve_template = dialog.template.clone();
            self.cfg.settings.solve_spacing_mm = dialog.mm;
            let _ = self.cfg.save();
            let path = dialog.path.clone();
            self.create_task_notebook(&path, false);
        } else if choice.is_none() && !modal.should_close() {
            self.solve_dialog = Some(dialog);
        }
    }
}

/// "Neues Notizbuch" (new notebook) dialog like the legacy Android app (name, page format) with the template picker
/// after GoodNotes (template, paper color, spacing). On the desktop "Neu" creates the notebook immediately and
/// "Notizbuch mit Vorlage …" opens the dialog; on the tablet it asks first.
pub(super) struct NewNotebookDialog {
    name: String,
    /// Template, spacing and paper color (picker after GoodNotes, `paper_picker`).
    paper: crate::paper_picker::Choice,
    format: usize,
}

use crate::paper_picker::FORMATS;

impl App {
    pub(super) fn open_new_notebook_dialog(&mut self) {
        self.new_notebook_dialog = Some(NewNotebookDialog {
            name: String::new(),
            paper: crate::paper_picker::Choice {
                tpl: "LINED".into(),
                mm: 0.0,
                paper: None,
            },
            format: 0,
        });
    }

    pub(super) fn new_notebook_dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut dialog) = self.new_notebook_dialog.take() else {
            return;
        };
        let mut choice = None;
        let modal = material::dialog(
            ctx,
            th,
            egui::Id::unique("new_notebook_dialog"),
            512.0,
            |ui| {
                material::title(ui, th, "Neues Notizbuch");
                material::text_field(ui, th, &mut dialog.name, "Name");
                ui.add_space(12.0);
                let (_, fw, fh) = FORMATS[dialog.format.min(FORMATS.len() - 1)];
                let screen = ui.ctx().content_rect().height();
                crate::paper_picker::show(
                    ui,
                    th,
                    &mut dialog.paper,
                    [fw as f32, fh as f32],
                    (screen - 480.0).clamp(180.0, 420.0),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(crate::i18n::t("Seitenformat"))
                        .font(font(14.0, W::Semi))
                        .color(th.ink),
                );
                ui.add_space(6.0);
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for (i, (label, _, _)) in FORMATS.iter().enumerate() {
                            if material::chip(ui, th, dialog.format == i, label) {
                                dialog.format = i;
                            }
                        }
                    });
                });
                ui.add_space(24.0);
                choice = material::buttons(ui, th, &["Abbrechen", "Erstellen"]);
            },
        );
        if choice == Some(1) {
            self.create_notebook_from(&dialog);
        } else if choice.is_none() && !modal.should_close() {
            self.new_notebook_dialog = Some(dialog);
        }
    }

    fn create_notebook_from(&mut self, dialog: &NewNotebookDialog) {
        let (_, width, height) = FORMATS[dialog.format.min(FORMATS.len() - 1)];
        let title = dialog.name.trim();
        let title = if title.is_empty() {
            crate::i18n::t("Neues Notizbuch")
        } else {
            title
        };
        let folder = self.lib.current_folder().to_string();
        let result = (|| {
            let id = self.fresh_notebook_id();
            let mut file = kritzel_core::notebook_new::create(
                &kritzel_core::notebook_new::NewNotebook {
                    title,
                    folder: &folder,
                    template: &dialog.paper.tpl,
                    page_count: 1,
                    spacing: dialog.paper.spacing_pt(),
                    width,
                    height,
                },
                &id,
                now_ms(),
            )?;
            kritzel_core::page_template::set_range_paper(
                &mut file.meta,
                0,
                usize::MAX,
                dialog.paper.paper,
            )?;
            self.store_new_notebook(&file)
        })();
        match result {
            Ok(path) => self.open(&path),
            Err(error) => self.toast(format!("Anlegen fehlgeschlagen: {error}")),
        }
    }
}

impl App {
    /// Legacy Android app "Schnelle Notiz behalten?" (keep quick note?): keep puts it in the inbox, discard in the
    /// trash, closing the dialog returns to the page (it asks again later).
    pub(super) fn quick_leave_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(id) = self.quick_leave.clone() else {
            return;
        };
        let mut choice = None;
        let modal = material::dialog(ctx, th, egui::Id::unique("quick_leave"), 340.0, |ui| {
            material::title(ui, th, "Schnelle Notiz behalten?");
            ui.label(
                egui::RichText::new(
                    crate::i18n::t("Behalten: Sie liegt im Eingangskorb „Schnelle Notizen“, bis du sie sortierst. Verwerfen: Sie kommt in den Papierkorb (30 Tage wiederherstellbar)."),
                )
                .font(font(15.0, W::Regular))
                .color(th.muted),
            );
            ui.add_space(24.0);
            choice = material::buttons(ui, th, &["Verwerfen", "Behalten"]);
        });
        match choice {
            Some(1) => {
                self.fresh_quick.remove(&id);
                self.quick_leave = None;
                self.close_editor();
            }
            Some(0) => {
                self.fresh_quick.remove(&id);
                self.quick_leave = None;
                self.close_editor();
                if let Err(error) = self.lib.set_trashed(&id, true) {
                    self.toast(error);
                }
                self.lib.scan();
            }
            _ if modal.should_close() => self.quick_leave = None,
            _ => {}
        }
    }
}

impl App {
    /// Android `extractPagesToNewDoc`: chosen pages as a new notebook "<Titel> (Auszug)" in the same storage location.
    pub(super) fn extract_pages_to_notebook(&mut self, path: &Path, page_ids: &[String]) {
        let result = (|| {
            let source = self.read_current_notebook(path)?;
            let id = self.fresh_notebook_id();
            let title = format!("{} (Auszug)", source.meta.title);
            let part = kritzel_core::notebook_copy::extract_pages(
                &source,
                page_ids,
                &id,
                &title,
                now_ms(),
            )?;
            self.store_new_notebook(&part)?;
            Ok::<_, String>(part.meta.title)
        })();
        match result {
            Ok(title) => self.toast(format!("„{title}“ angelegt.")),
            Err(error) => self.toast(format!("Auszug nicht möglich: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked_pdf(name: &str) -> host::PickedFile {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../kritzel-core/tests/fixtures/media.pdf");
        host::PickedFile {
            name: name.into(),
            bytes: std::fs::read(&fixture).unwrap(),
            path: Some(PathBuf::from("/irgendwo/Skripte").join(name)),
        }
    }

    /// An editable Goodnotes export (handwriting as PDF ink annotations) arrives with editable strokes, prepared in
    /// the background part of the import.
    /// A Xournal++ file whose background PDF is not beside it keeps itself for a second import, and that import
    /// takes the PDF the user chose for the missing name (FORMATS.md open item, 2026-12-12).
    #[test]
    fn a_missing_xournal_background_pdf_can_be_chosen_afterwards() {
        let xml = r#"<?xml version="1.0"?><xournal version="0.4.8"><page width="595" height="842"><background type="pdf" domain="absolute" filename="/nowhere/Skript.pdf" pageno="1"/><layer/></page></xournal>"#;
        let picked = host::PickedFile {
            name: "Notiz.xopp".into(),
            bytes: xml.as_bytes().to_vec(),
            path: None,
        };
        let prepared = prepare_picked(vec![picked], vec!["n1".into()], 1, None);
        let [
            PreparedFile {
                what: Prepared::Imported(Ok((file, _))),
                missing: Some((names, source)),
                ..
            },
        ] = &prepared[..]
        else {
            panic!("the missing PDF is not reported");
        };
        assert_eq!(names, &["Skript.pdf"]);
        assert!(file.meta.sources.is_empty());
        let pdf = kritzel_core::pdf_ink::sample_pdf();
        let source = host::PickedFile {
            name: source.name.clone(),
            bytes: source.bytes.clone(),
            path: None,
        };
        let (again, _, missing) =
            import_file(source, "n1".into(), 1, None, Some(("Skript.pdf", &pdf))).unwrap();
        assert!(missing.is_empty());
        assert_eq!(
            again.meta.sources.len(),
            1,
            "the chosen PDF is the background"
        );
        assert_eq!(again.meta.id, "n1");
    }

    /// The dialog "Hintergrund-PDF fehlt": `cargo test -p kritzel-desktop --lib missing_companion_snapshot --
    /// --ignored`, image `target/onenote-qa/hintergrund-pdf-fehlt.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn missing_companion_snapshot() {
        use crate::qa_render;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/missing-companion")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("_data")).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        let xml = r#"<?xml version="1.0"?><xournal version="0.4.8"><page width="595" height="842"><background type="pdf" domain="absolute" filename="/nowhere/Skript.pdf" pageno="1"/><layer/></page></xournal>"#;
        let source = host::PickedFile {
            name: "Vorlesung 3.xopp".into(),
            bytes: xml.as_bytes().to_vec(),
            path: None,
        };
        app.missing_companion = Some(MissingCompanion {
            prepared: vec![],
            folder: String::new(),
            name: "Skript.pdf".into(),
            source,
            id: "n1".into(),
            now: 1,
            pick: None,
        });
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut output = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(800.0, 500.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                app.missing_companion_ui(ui.ctx(), &th);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 800.0, 500.0, "hintergrund-pdf-fehlt");
        assert!(
            app.missing_companion.is_some(),
            "the dialog stays until a choice"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn handwriting_of_an_editable_pdf_export_becomes_strokes() {
        let picked = host::PickedFile {
            name: "Aufgabe.pdf".into(),
            bytes: kritzel_core::pdf_ink::sample_pdf(),
            path: None,
        };
        let prepared = prepare_picked(vec![picked], vec!["n1".into()], 1, None);
        let [
            PreparedFile {
                what: Prepared::Imported(Ok((file, _))),
                ..
            },
        ] = &prepared[..]
        else {
            panic!("not converted");
        };
        assert_eq!(file.meta.title, "Aufgabe");
        let elements = &file.pages["p0"].elements;
        // Ten strokes, plus the sample's sticky note as a comment (`pdf_notes`).
        assert_eq!(elements.len(), 11);
        assert!(
            elements[..10]
                .iter()
                .all(|e| matches!(e, kritzel_core::model::Element::Stroke(_)))
        );
        assert!(matches!(
            &elements[10],
            kritzel_core::model::Element::Comment(_)
        ));
    }

    /// Example notebook `claude/beispiele/pdf-handschrift/`: the synthetic export and the notebook the import makes
    /// of it. `cargo test -p kritzel-desktop --lib example_notebook_pdf_handwriting -- --ignored`
    #[test]
    #[ignore]
    fn example_notebook_pdf_handwriting() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/pdf-handschrift");
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = kritzel_core::pdf_ink::sample_pdf();
        std::fs::write(dir.join("Beispiel PDF-Tintenexport.pdf"), &pdf).unwrap();
        let file = kritzel_core::assets::pdf_notebook(
            "beispiel-pdf-handschrift".into(),
            "Beispiel PDF-Handschrift".into(),
            now_ms(),
            pdf,
        )
        .unwrap();
        host::save_notebook(&file, &dir.join("Beispiel PDF-Handschrift.kritzel")).unwrap();
        // A canvas export (one large page, like Goodnotes "Infinite Space") becomes an endless notebook.
        let canvas = kritzel_core::pdf_ink::sample_pdf_sized(2400.0, 1800.0);
        std::fs::write(dir.join("Beispiel Unendliche Fläche.pdf"), &canvas).unwrap();
        let file = kritzel_core::assets::pdf_notebook(
            "beispiel-unendliche-flaeche".into(),
            "Beispiel Unendliche Fläche".into(),
            now_ms(),
            canvas,
        )
        .unwrap();
        assert!(kritzel_core::endless::single_canvas(&file.meta));
        host::save_notebook(&file, &dir.join("Beispiel Unendliche Fläche.kritzel")).unwrap();
    }

    /// Example notebook `claude/beispiele/pdf-kommentare/`: a PDF with notes as Acrobat writes them and the notebook
    /// the import makes of it. `cargo test -p kritzel-desktop --lib example_notebook_pdf_comments -- --ignored`
    #[test]
    #[ignore]
    fn example_notebook_pdf_comments() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/pdf-kommentare");
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = kritzel_core::pdf_notes::sample_pdf();
        std::fs::write(dir.join("Beispiel PDF mit Notizen.pdf"), &pdf).unwrap();
        let file = kritzel_core::assets::pdf_notebook(
            "beispiel-pdf-kommentare".into(),
            "Beispiel PDF-Kommentare".into(),
            now_ms(),
            pdf,
        )
        .unwrap();
        let comments = file.pages["p0"]
            .elements
            .iter()
            .filter(|e| matches!(e, kritzel_core::model::Element::Comment(_)))
            .count();
        assert_eq!(comments, 2);
        host::save_notebook(&file, &dir.join("Beispiel PDF-Kommentare.kritzel")).unwrap();
    }

    /// Example notebook `claude/beispiele/kommentarseite/`: page 1 has an A5 comment page beside it.
    /// `cargo test -p kritzel-desktop --lib example_notebook_comment_page -- --ignored`
    #[test]
    #[ignore]
    fn example_notebook_comment_page() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/kommentarseite");
        std::fs::create_dir_all(&dir).unwrap();
        let meta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-kommentarseite",
            "title": "Beispiel Kommentarseite",
            "pages": [
                {"id": "s1", "w": 595, "h": 842, "tpl": "LINED"},
                {"id": "s2", "w": 595, "h": 842, "tpl": "LINED"},
                {"id": "s3", "w": 595, "h": 842, "tpl": "LINED"}
            ]
        }))
        .unwrap();
        let mut file = kritzel_core::archive::KritzelFile::new(meta);
        let text = |id: &str, text: &str, y: f64, size: f64| -> kritzel_core::model::Element {
            serde_json::from_value(serde_json::json!(
                {"t": "x", "id": id, "text": text, "x": 48, "y": y, "size": size, "c": -16777216}
            ))
            .unwrap()
        };
        file.pages.insert(
            "s1".into(),
            serde_json::from_value(serde_json::json!({"elements": []})).unwrap(),
        );
        let page = file.pages.get_mut("s1").unwrap();
        page.elements
            .push(text("t1", "Satz von Pythagoras", 60.0, 22.0));
        page.elements.push(text("t2", "a² + b² = c²", 110.0, 18.0));
        let a5 =
            kritzel_core::page_template::paper_page("k1", 420.0, 595.0, "GRID", 0.0, None).unwrap();
        let at = kritzel_core::page_attach::attach(&mut file, 0, a5).unwrap();
        assert_eq!(at, 1);
        let note = file.pages.get_mut("k1").unwrap();
        note.elements
            .push(text("k1t", "Kommentarseite zu Seite 1", 40.0, 16.0));
        note.elements.push(text(
            "k1u",
            "Herleitung mit ähnlichen Dreiecken: …",
            80.0,
            13.0,
        ));
        assert_eq!(kritzel_core::page_attach::main_count(&file.meta.pages), 3);
        host::save_notebook(&file, &dir.join("Beispiel Kommentarseite.kritzel")).unwrap();
    }

    #[test]
    fn several_pdfs_land_next_to_each_other_and_one_opens_directly() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-multi-import")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        // Three PDFs in any order: all become notebooks in the same folder, none opens.
        let (opened, message) = app.import_picked(vec![
            picked_pdf("Woche 3.pdf"),
            picked_pdf("Woche 1.pdf"),
            picked_pdf("Woche 2.pdf"),
        ]);
        assert_eq!(opened, None);
        assert!(message.unwrap().starts_with("3 von 3 Dateien"));
        let mut metas: Vec<DocMeta> = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .map(|e| host::read_notebook_meta(&e.path()).unwrap())
            .collect();
        assert_eq!(metas.len(), 3);
        assert!(metas.iter().all(|m| m.folder == metas[0].folder));
        // Created by file name: "Woche 1" first.
        metas.sort_by_key(|m| m.created);
        let titles: Vec<&str> = metas.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(titles, ["Woche 1", "Woche 2", "Woche 3"]);
        // A single PDF opens as before.
        let (opened, message) = app.import_picked(vec![picked_pdf("Einzeln.pdf")]);
        assert!(opened.is_some_and(|p| p.exists()));
        assert_eq!(message, None);
        // Broken file: reported, the others still come in.
        let mut broken = picked_pdf("Kaputt.pdf");
        broken.bytes = b"keine PDF".to_vec();
        let (_, message) = app.import_picked(vec![broken, picked_pdf("Gut.pdf")]);
        let message = message.unwrap();
        assert!(
            message.starts_with("1 von 2 Dateien") && message.contains("Kaputt.pdf"),
            "{message}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_last_import_folder_is_remembered_in_the_config() {
        let cfg = Config {
            last_import_dir: Some(PathBuf::from("C:/Users/x/Downloads/Skripte")),
            ..Default::default()
        };
        let back = Config::from_json(cfg.json());
        assert_eq!(back.last_import_dir, cfg.last_import_dir);
        // Without a remembered folder, no old value remains in the file.
        let mut cleared = Config::from_json(cfg.json());
        cleared.last_import_dir = None;
        assert!(cleared.json().get("lastImportDir").is_none());
    }

    #[test]
    fn duplicating_a_notebook_adds_a_copy_next_to_it() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-duplicate")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "a", "title": "Woche", "folder": "Mathe", "fav": true,
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let original = data.join("a.kritzel");
        host::save_notebook(&KritzelFile::new(meta), &original).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        app.duplicate_notebook(&original);
        app.duplicate_notebook(&original);
        let mut titles: Vec<(String, String, bool)> = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .map(|e| host::read_notebook_meta(&e.path()).unwrap())
            .map(|m| (m.title, m.folder, m.extra.contains_key("fav")))
            .collect();
        titles.sort();
        assert_eq!(
            titles,
            [
                ("Woche".into(), "Mathe".into(), true),
                ("Woche (Kopie)".into(), "Mathe".into(), false),
                ("Woche (Kopie)".into(), "Mathe".into(), false),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn selection_merges_moves_and_trashes_notebooks() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-selection")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let mut paths = vec![];
        for (id, created) in [("b", 2), ("a", 1)] {
            let meta: DocMeta = serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "created": created,
                "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
            }))
            .unwrap();
            let path = data.join(format!("{id}.kritzel"));
            host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
            paths.push(path);
        }
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        app.selection_action(library::SelectionAction::Merge(
            paths.clone(),
            "Beide".into(),
        ));
        let merged: Vec<DocMeta> = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".kritzel"))
            .map(|e| host::read_notebook_meta(&e.path()).unwrap())
            .filter(|m| m.title == "Beide")
            .collect();
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].pages.len(), 2);

        app.selection_action(library::SelectionAction::Move(
            paths.clone(),
            "Mathe".into(),
        ));
        assert!(
            paths
                .iter()
                .all(|p| host::read_notebook_meta(p).unwrap().folder == "Mathe")
        );
        app.selection_action(library::SelectionAction::Trash(vec![
            "a".into(),
            "b".into(),
        ]));
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(data.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert!(info.trashed.contains("a") && info.trashed.contains("b"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn solution_and_corrected_notebooks_link_to_the_task() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-task-notebooks")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "aufgabe", "title": "Serie 3", "folder": "Mathe", "created": 1,
            "pages": [{"id": "p", "w": 400, "h": 300, "tpl": "LINED"}]
        }))
        .unwrap();
        let task = data.join("aufgabe.kritzel");
        host::save_notebook(&KritzelFile::new(meta), &task).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        app.create_task_notebook(&task, false);
        let metas = || -> Vec<DocMeta> {
            std::fs::read_dir(&data)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".kritzel"))
                .map(|e| host::read_notebook_meta(&e.path()).unwrap())
                .collect()
        };
        let solved = metas()
            .into_iter()
            .find(|m| m.title == "Serie 3 – gelöst")
            .expect("Lösungsheft");
        assert_eq!(solved.extra["task"], "aufgabe");
        assert_eq!(
            (solved.pages[0].w, solved.folder.as_str()),
            (400.0, "Mathe")
        );
        let solved_path = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| host::read_notebook_meta(p).is_ok_and(|m| m.id == solved.id))
            .unwrap();
        app.create_task_notebook(&solved_path, true);
        let corrected = metas()
            .into_iter()
            .find(|m| m.title == "Serie 3 – korrigiert")
            .expect("Korrigiert");
        assert_eq!(corrected.extra["task"], "aufgabe");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_quick_note_is_appended_to_a_notebook_and_trashed() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-quick-append")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let mk = |id: &str, folder: &str, extra: serde_json::Value| {
            let mut v = serde_json::json!({
                "id": id, "title": id, "folder": folder, "created": 1, "modified": 2,
                "pages": [{"id": format!("{id}-p"), "w": 595, "h": 842, "tpl": "LINED"}]
            });
            v.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let path = data.join(format!("{id}.kritzel"));
            host::save_notebook(&KritzelFile::new(serde_json::from_value(v).unwrap()), &path)
                .unwrap();
            path
        };
        let book = mk("heft", "Mathe", serde_json::json!({}));
        let note = mk(
            "notiz",
            library::QUICK_FOLDER,
            serde_json::json!({"quick": 5}),
        );
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        let targets = app.lib.append_targets("notiz");
        assert_eq!(targets.len(), 1, "nur das normale Heft ist Ziel");
        app.append_quick_note(&note, &book);
        assert_eq!(host::read_notebook_meta(&book).unwrap().pages.len(), 2);
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(data.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert!(info.trashed.contains("notiz"));
        assert!(note.exists(), "die Notiz bleibt im Papierkorb erhalten");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pdf_from_the_library_becomes_a_notebook_in_the_open_folder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-pdf-import")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../kritzel-core/tests/fixtures/media.pdf"),
        )
        .unwrap();
        let path = app
            .import_pdf_notebook(host::PickedFile {
                name: "Skript Kapitel 4.pdf".into(),
                bytes,
                path: None,
            })
            .unwrap();
        let meta = host::read_notebook_meta(&path).unwrap();
        assert_eq!(meta.title, "Skript Kapitel 4");
        assert!(!meta.pages.is_empty());
        assert!(meta.pages.iter().all(|p| p.extra.contains_key("src")));
        let preview = host::read_notebook_preview(&path).unwrap().unwrap();
        let (pdf, index) = preview
            .pdf
            .expect("Bibliotheksvorschau braucht den PDF-Hintergrund");
        let raster = kritzel_core::pdf::render_page(std::sync::Arc::new(pdf), index, 480).unwrap();
        assert!((480..=481).contains(&raster.width.max(raster.height)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn importing_an_archive_keeps_its_id_and_copies_on_collision() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-import-archive")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "fremd1", "title": "Von Alt", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let bytes = KritzelFile::new(meta).write().unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        let first = app.import_archive_notebook(&bytes).unwrap();
        assert!(data.join("fremd1.kritzel").exists());
        assert!(first.exists());
        // Second import of the same ID: a copy, the first notebook stays untouched.
        app.import_archive_notebook(&bytes).unwrap();
        let metas: Vec<DocMeta> = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .map(|e| host::read_notebook_meta(&e.path()).unwrap())
            .collect();
        assert_eq!(metas.len(), 2);
        assert!(
            metas
                .iter()
                .any(|m| m.id == "fremd1" && m.title == "Von Alt")
        );
        assert!(metas.iter().any(|m| m.id != "fremd1"));
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn exported_archive_can_be_imported_again() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-export-archive")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "ex1", "title": "Woche 1", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let original = data.join("ex1.kritzel");
        host::save_notebook(&KritzelFile::new(meta), &original).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        // Simulated target choice: the user picks "Woche.kritzel" in another folder.
        let target = root.join("aussen").join("Woche");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        app.archive_export = Some(FileExport {
            picker: rx,
            bytes: std::fs::read(&original).unwrap(),
            extension: "kritzel",
        });
        tx.send(Some(target.clone())).unwrap();
        app.poll_archive_export();
        // Without an extension ".kritzel" is appended, the archive is readable and has the same ID.
        let saved = target.with_extension("kritzel");
        let back = KritzelFile::read(&std::fs::read(&saved).unwrap()).unwrap();
        assert_eq!(back.meta.id, "ex1");
        assert!(app.archive_export.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn the_shipped_example_notebooks_import_and_show_up_in_the_library() {
        // Example notebooks from claude/beispiele: import must bring them into the library (title visible, not in the
        // trash).
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele");
        for relative in [
            "linien-einrasten/Beispiel Linien einrasten.kritzel",
            "mathe-formeln/Beispiel Mathe-Formen und Formeln.kritzel",
        ] {
            let bytes = std::fs::read(examples.join(relative)).unwrap();
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../target/test-import-examples")
                .join(format!("{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let data = root.join("_data");
            std::fs::create_dir_all(&data).unwrap();
            let cfg = Config {
                root: Some(root.clone()),
                ..Default::default()
            };
            let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
            app.lib.set_location(Some(data.clone()), None);
            let path = app.import_archive_notebook(&bytes).unwrap();
            let meta =
                host::read_notebook_meta(&path).unwrap_or_else(|e| panic!("{relative}: {e}"));
            app.lib.scan();
            assert!(
                app.lib.has_notebook(&meta.id),
                "{relative}: Heft „{}“ fehlt nach dem Import in der Bibliothek",
                meta.title
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
    #[test]
    fn an_imported_notebook_lands_in_the_open_folder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-import-folder")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "fo1", "title": "Mit Ordner", "folder": "Alt/Original",
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let bytes = KritzelFile::new(meta).write().unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        // Top level: the folder from the archive stays.
        let first = app.import_archive_notebook(&bytes).unwrap();
        assert_eq!(
            host::read_notebook_meta(&first).unwrap().folder,
            "Alt/Original"
        );
        // Opened in a subject folder: the notebook lands there (here as a copy, the ID already exists).
        app.lib.set_current_folder("Mathe 3");
        let second = app.import_archive_notebook(&bytes).unwrap();
        assert_eq!(host::read_notebook_meta(&second).unwrap().folder, "Mathe 3");
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn a_new_notebook_is_created_in_the_open_folder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-new-in-folder")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        app.lib.set_current_folder("Mathe 3");
        app.new_note(false, Some(false));
        app.new_note(false, Some(true));
        let folders: Vec<String> = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .filter_map(|e| host::read_notebook_meta(&e.path()).ok())
            .map(|m| m.folder)
            .collect();
        assert_eq!(
            folders,
            ["Mathe 3", "Mathe 3"],
            "Papier- und Endlosheft gehören in den offenen Ordner"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
