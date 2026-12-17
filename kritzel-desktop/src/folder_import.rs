//! "OneNote importieren" (import OneNote, user request 2026-11-16), "Goodnotes importieren" (import Goodnotes) and
//! "PDF-Ordner importieren" (import a PDF folder, both 2026-12-11): one dialog for moving whole folder trees. Rules and conversion live in the core
//! (`kritzel_core::onenote`, `kritzel_core::interchange::goodnotes`); here only selection, file access, background
//! work and display. [`Kind`] holds what differs between the two apps.
//!
//! Flow: choose files (OneNote sections `.one`, Goodnotes notebooks `.goodnotes`), a OneNote notebook (`.onetoc2`)
//! or whole folder trees, drag them in or add them by button → check mark per file → choose the library target
//! folder (also a new subfolder) → keep the folder structure or put everything in one folder → import. The work runs
//! in its own thread (reading, drawing PDF pages, saving); the UI only polls the channel and draws the progress.
use super::*;
use kritzel_core::onenote::{self, Structure};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// The app whose files the dialog imports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// OneNote sections (`.one`): each page becomes an endless notebook.
    OneNote,
    /// Goodnotes notebooks (`.goodnotes`): each becomes one notebook, Goodnotes folders become Kritzel folders.
    Goodnotes,
    /// PDFs (`.pdf`), e.g. a semester of lecture scripts: each becomes one notebook like "PDF öffnen …", subfolders
    /// become Kritzel folders.
    Pdf,
}

impl Kind {
    /// The files this dialog lists (by name).
    fn accepts(self, name: &str) -> bool {
        match self {
            Kind::OneNote => onenote::is_section_file(name),
            Kind::Goodnotes => name.to_ascii_lowercase().ends_with(".goodnotes"),
            Kind::Pdf => name.to_ascii_lowercase().ends_with(".pdf"),
        }
    }

    /// File name without the extension.
    fn stem(self, name: &str) -> String {
        let ext = match self {
            Kind::OneNote => ".one".len(),
            Kind::Goodnotes => ".goodnotes".len(),
            Kind::Pdf => ".pdf".len(),
        };
        name[..name.len().saturating_sub(ext)].to_string()
    }

    /// The kind a dropped or picked file belongs to. PDFs are left out: dropped into the library they open as
    /// before ("PDF öffnen"); only an open PDF folder dialog takes them.
    fn of(name: &str) -> Option<Kind> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".one") || lower.ends_with(".onetoc2") {
            Some(Kind::OneNote)
        } else if lower.ends_with(".goodnotes") {
            Some(Kind::Goodnotes)
        } else {
            None
        }
    }

    fn title(self) -> &'static str {
        match self {
            Kind::OneNote => "OneNote importieren",
            Kind::Goodnotes => "Goodnotes importieren",
            Kind::Pdf => "PDF-Ordner importieren",
        }
    }

    fn intro(self) -> &'static str {
        match self {
            Kind::OneNote => {
                "Handschrift, PDF-Ausdrucke, Bilder, Text, Links und Excel-Tabellen werden zu normalen, bearbeitbaren \
                 Kritzel-Inhalten. Die OneNote-Dateien bleiben unverändert."
            }
            Kind::Goodnotes => {
                "Handschrift, Formen, Textmarker, Bilder, Text und die PDF-Seiten werden zu normalen, bearbeitbaren \
                 Kritzel-Inhalten. Ganze Ordner aus Goodnotes (Teilen › Exportieren › Goodnotes) behalten ihre \
                 Struktur. Die Goodnotes-Dateien bleiben unverändert."
            }
            Kind::Pdf => {
                "Jede PDF wird ein Heft wie mit „PDF öffnen“: Handschrift, Notizen und Textfelder aus Anmerkungen \
                 werden bearbeitbar. Unterordner bleiben erhalten. Die PDF-Dateien bleiben unverändert."
            }
        }
    }

    /// Labels of the two pick buttons (files, folder).
    fn pick_labels(self) -> [&'static str; 2] {
        match self {
            Kind::OneNote => ["Abschnitte wählen …", "Ganzen Ordner wählen …"],
            Kind::Goodnotes => ["Notizbücher wählen …", "Ganzen Ordner wählen …"],
            Kind::Pdf => ["PDFs wählen …", "Ganzen Ordner wählen …"],
        }
    }

    fn drop_hint(self, folders: bool) -> &'static str {
        match (self, folders) {
            (Kind::OneNote, true) => {
                "OneNote-Abschnitte (.one) oder ganzen Notizbuch-Ordner hierher ziehen"
            }
            (Kind::OneNote, false) => "OneNote-Abschnitte (.one) hierher ziehen",
            (Kind::Goodnotes, true) => {
                "Goodnotes-Notizbücher (.goodnotes) oder ganzen Ordner hierher ziehen"
            }
            (Kind::Goodnotes, false) => "Goodnotes-Notizbücher (.goodnotes) hierher ziehen",
            (Kind::Pdf, true) => "PDFs oder ganzen Ordner hierher ziehen",
            (Kind::Pdf, false) => "PDFs hierher ziehen",
        }
    }

    /// "1 Abschnitt" / "3 Notizbücher".
    fn count(self, n: usize) -> String {
        match (self, n) {
            (Kind::OneNote, 1) => "1 Abschnitt".into(),
            (Kind::OneNote, n) => format!("{n} Abschnitte"),
            (Kind::Goodnotes, 1) => "1 Notizbuch".into(),
            (Kind::Goodnotes, n) => format!("{n} Notizbücher"),
            (Kind::Pdf, 1) => "1 PDF".into(),
            (Kind::Pdf, n) => format!("{n} PDFs"),
        }
    }

    fn none_found(self, folder: &str) -> String {
        match self {
            Kind::OneNote => format!("In „{folder}“ gibt es keine OneNote-Abschnitte (.one)."),
            Kind::Goodnotes => {
                format!("In „{folder}“ gibt es keine Goodnotes-Notizbücher (.goodnotes).")
            }
            Kind::Pdf => format!("In „{folder}“ gibt es keine PDFs."),
        }
    }

    /// Name of the list entry for files chosen one by one.
    fn single(self) -> &'static str {
        match self {
            Kind::OneNote => "Einzelne Abschnitte",
            Kind::Goodnotes => "Einzelne Notizbücher",
            Kind::Pdf => "Einzelne PDFs",
        }
    }

    fn keep_structure(self, store: Store) -> &'static str {
        match (self, store) {
            (Kind::OneNote, Store::Library) => {
                "Ordnerstruktur übernehmen (Notizbuch und Abschnittsgruppen werden Kritzel-Ordner)"
            }
            (Kind::OneNote, Store::Files) => {
                "Ordnerstruktur übernehmen (Notizbuch und Abschnittsgruppen werden Unterordner)"
            }
            (Kind::Goodnotes, Store::Library) => {
                "Ordnerstruktur übernehmen (Goodnotes-Ordner werden Kritzel-Ordner)"
            }
            (Kind::Goodnotes, Store::Files) => {
                "Ordnerstruktur übernehmen (Goodnotes-Ordner werden Unterordner)"
            }
            (Kind::Pdf, Store::Library) => {
                "Ordnerstruktur übernehmen (Ordner werden Kritzel-Ordner)"
            }
            (Kind::Pdf, Store::Files) => "Ordnerstruktur übernehmen (Ordner werden Unterordner)",
        }
    }

    fn preview_hint(self) -> &'static str {
        match self {
            Kind::OneNote => {
                "Jeder Abschnitt wird ein Kritzel-Heft. Die OneNote-Seiten bleiben darin als eigene Endlosseiten erhalten."
            }
            Kind::Goodnotes => {
                "Jedes Notizbuch wird ein Heft mit seinen Seiten; ein unendliches Whiteboard wird eine Endlosseite."
            }
            Kind::Pdf => "Jede PDF wird ein Heft mit ihren Seiten als Hintergrund.",
        }
    }

    fn running(self) -> &'static str {
        match self {
            Kind::OneNote => "OneNote wird importiert …",
            Kind::Goodnotes => "Goodnotes wird importiert …",
            Kind::Pdf => "PDFs werden importiert …",
        }
    }

    /// "Abschnitt 3 von 12" / "Notizbuch 3 von 12".
    fn progress(self, index: usize, total: usize) -> String {
        match self {
            Kind::OneNote => format!("Abschnitt {index} von {total}"),
            Kind::Goodnotes => format!("Notizbuch {index} von {total}"),
            Kind::Pdf => format!("PDF {index} von {total}"),
        }
    }

    fn pick_files_title(self) -> &'static str {
        match self {
            Kind::OneNote => "OneNote-Abschnitte oder Notizbuch wählen",
            Kind::Goodnotes => "Goodnotes-Notizbücher wählen",
            Kind::Pdf => "PDFs wählen",
        }
    }

    fn pick_folder_title(self) -> &'static str {
        match self {
            Kind::OneNote => "OneNote-Notizbuch oder Ordner wählen",
            Kind::Goodnotes => "Goodnotes-Ordner wählen",
            Kind::Pdf => "Ordner mit PDFs wählen",
        }
    }

    fn filter(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Kind::OneNote => ("OneNote (.one, .onetoc2)", &["one", "onetoc2"]),
            Kind::Goodnotes => ("Goodnotes (.goodnotes)", &["goodnotes"]),
            Kind::Pdf => ("PDF (.pdf)", &["pdf"]),
        }
    }
}

/// A chosen file (OneNote section or Goodnotes notebook).
struct SectionPick {
    /// Subfolder relative to the chosen folder (empty for individually chosen files).
    dirs: Vec<String>,
    /// File name without `.one`.
    name: String,
    /// Path (desktop) or content (browser, without paths).
    path: Option<PathBuf>,
    bytes: Option<Arc<Vec<u8>>>,
    size: u64,
    on: bool,
    /// Lies in OneNote's recycle bin (`OneNote_RecycleBin`).
    recycle: bool,
}

/// A file or a folder in the list.
struct SourcePick {
    /// Display name: folder name or "Einzelne Abschnitte" (individual sections).
    name: String,
    /// A folder (notebook): can arrive in the library as its own folder.
    folder: bool,
    sections: Vec<SectionPick>,
}

/// Storage location to import into: a linked subject (notebooks under `<Fach>/00_Kritzel`) or the existing
/// Kritzel folder (`_data`). Library folders are Kritzel folders (`folder` in the notebook), not file folders.
#[derive(Clone)]
struct Place {
    /// ID of the subject; `None` = existing Kritzel folder or browser.
    id: Option<String>,
    name: String,
    /// Where the notebook files end up (for display).
    dir: Option<PathBuf>,
    /// The library currently shows this storage location.
    active: bool,
    /// Existing folders (known only for the active storage location).
    folders: Vec<String>,
    /// Subject folder (or Kritzel folder), suggestion for "Als Dateien in einen Ordner" (as files into a folder).
    parent: Option<PathBuf>,
}

/// How the notebooks are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Store {
    /// In the subject's Kritzel library (`<Fach>/00_Kritzel`); folders are Kritzel folders.
    Library,
    /// As files in a freely chosen folder (suggestion: the subject folder) with real subfolders. Visible under
    /// "Daneben öffnen › Dateien" (open alongside › files) and in Explorer, not in the library.
    Files,
}

/// Selection step of the dialog.
struct Choice {
    kind: Kind,
    sources: Vec<SourcePick>,
    places: Vec<Place>,
    place: usize,
    store: Store,
    /// Target folder on disk for [`Store::Files`].
    files_dir: Option<PathBuf>,
    /// Folder picker for [`Store::Files`] is running.
    dir_picking: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// Library target folder ("" = top level).
    target: String,
    /// Optional: new subfolder in the target.
    new_folder: String,
    structure: Structure,
    sharp: bool,
    recycle: bool,
    /// Running file or folder picker, with the kind of files found (a dropped folder decides it).
    picking: Option<mpsc::Receiver<(Kind, Vec<SourcePick>)>>,
    error: Option<String>,
}

/// Messages from the import thread.
enum Msg {
    Section {
        index: usize,
        total: usize,
        name: String,
    },
    Pages {
        done: usize,
        total: usize,
    },
    Saved {
        title: String,
        path: PathBuf,
        folder: String,
        summary: String,
    },
    Failed {
        name: String,
        error: String,
    },
    Done(onenote::Stats),
}

struct Running {
    kind: Kind,
    rx: mpsc::Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    section: (usize, usize, String),
    pages: Option<(usize, usize)>,
    saved: Vec<(String, PathBuf, String, String)>,
    failed: Vec<(String, String)>,
    target: String,
    place: Place,
    /// File folder of the import ([`Store::Files`]).
    root_dir: Option<PathBuf>,
    started: web_time::Instant,
}

struct Finished {
    saved: Vec<(String, PathBuf, String, String)>,
    failed: Vec<(String, String)>,
    stats: onenote::Stats,
    place: Place,
    root_dir: Option<PathBuf>,
    cancelled: bool,
    seconds: f64,
}

enum Stage {
    Choose(Choice),
    Running(Running),
    Done(Finished),
}

pub(super) struct OneNoteImport {
    stage: Stage,
}

/// Size for display ("31,8 MB").
fn size_label(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / f64::from(1 << 20)).replace('.', ",")
    } else {
        format!("{} kB", (bytes / 1024).max(1))
    }
}

/// Files of `kind` in a folder including subfolders (section groups, Goodnotes folders), in natural order. Runs in
/// the folder picker's thread, never within the frame.
#[cfg(not(target_arch = "wasm32"))]
fn scan_folder(root: &Path, kind: Kind) -> SourcePick {
    fn walk(
        dir: &Path,
        kind: Kind,
        dirs: &mut Vec<String>,
        out: &mut Vec<SectionPick>,
        depth: usize,
    ) {
        if depth > 8 || out.len() > 5000 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<(String, PathBuf, bool, u64)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let meta = e.metadata().ok()?;
                (!name.starts_with('.')).then(|| (name, e.path(), meta.is_dir(), meta.len()))
            })
            .collect();
        // First the sections of this level, then the groups, each in natural order (like Explorer).
        entries.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| onenote::natural_cmp(&a.0, &b.0)));
        for (name, path, is_dir, size) in entries {
            if is_dir {
                dirs.push(name);
                walk(&path, kind, dirs, out, depth + 1);
                dirs.pop();
            } else if kind.accepts(&name) {
                let recycle =
                    kind == Kind::OneNote && dirs.iter().any(|d| d == onenote::RECYCLE_BIN);
                out.push(SectionPick {
                    dirs: dirs.clone(),
                    name: kind.stem(&name),
                    path: Some(path),
                    bytes: None,
                    size,
                    on: !recycle,
                    recycle,
                });
            }
        }
    }
    let mut sections = Vec::new();
    walk(root, kind, &mut Vec::new(), &mut sections, 0);
    SourcePick {
        name: root
            .file_name()
            .map_or_else(|| "Ordner".into(), |n| n.to_string_lossy().into_owned()),
        folder: true,
        sections,
    }
}

/// Chosen paths into list entries: folders and `.onetoc2` (= notebook, whole folder) as folders, files of `kind` as
/// individual entries. `kind` `None` (dropped into the library) takes the kind of the dropped files, or for folders
/// the kind they contain (OneNote if both or neither).
#[cfg(not(target_arch = "wasm32"))]
fn sources_from_paths(paths: Vec<PathBuf>, kind: Option<Kind>) -> (Kind, Vec<SourcePick>) {
    let kind = kind.unwrap_or_else(|| {
        let named = paths
            .iter()
            .find_map(|p| Kind::of(&p.file_name()?.to_string_lossy()));
        named.unwrap_or_else(|| {
            let has = |kind: Kind| {
                paths
                    .iter()
                    .filter(|p| p.is_dir())
                    .any(|p| !scan_folder(p, kind).sections.is_empty())
            };
            if !has(Kind::OneNote) && has(Kind::Goodnotes) {
                Kind::Goodnotes
            } else {
                Kind::OneNote
            }
        })
    });
    let mut out = Vec::new();
    let mut single = SourcePick {
        name: kind.single().into(),
        folder: false,
        sections: vec![],
    };
    for path in paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        if path.is_dir() {
            out.push(scan_folder(&path, kind));
        } else if lower.ends_with(".onetoc2") && kind == Kind::OneNote {
            if let Some(dir) = path.parent() {
                out.push(scan_folder(dir, kind));
            }
        } else if kind.accepts(&name) {
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            single.sections.push(SectionPick {
                dirs: vec![],
                name: kind.stem(&name),
                path: Some(path),
                bytes: None,
                size,
                on: true,
                recycle: false,
            });
        }
    }
    if !single.sections.is_empty() {
        out.push(single);
    }
    (kind, out)
}

impl Choice {
    fn new(target: String, kind: Kind) -> Self {
        Choice {
            kind,
            sources: vec![],
            places: vec![Place {
                id: None,
                name: "Bibliothek".into(),
                dir: None,
                active: true,
                folders: vec![],
                parent: None,
            }],
            place: 0,
            store: Store::Library,
            files_dir: None,
            dir_picking: None,
            target,
            new_folder: String::new(),
            structure: Structure::Keep,
            sharp: true,
            recycle: false,
            picking: None,
            error: None,
        }
    }

    fn add(&mut self, mut picked: Vec<SourcePick>) {
        for source in picked.drain(..) {
            if source.sections.is_empty() {
                self.error = Some(self.kind.none_found(&source.name));
                continue;
            }
            // Not the same file twice.
            let known: Vec<PathBuf> = self
                .sources
                .iter()
                .flat_map(|s| s.sections.iter().filter_map(|x| x.path.clone()))
                .collect();
            let mut source = source;
            source
                .sections
                .retain(|s| s.path.as_ref().is_none_or(|p| !known.contains(p)));
            if source.sections.is_empty() {
                continue;
            }
            match self
                .sources
                .iter_mut()
                .find(|s| !s.folder && !source.folder)
            {
                Some(single) => single.sections.extend(source.sections),
                None => self.sources.push(source),
            }
            self.error = None;
        }
    }

    fn chosen(&self) -> impl Iterator<Item = (&SourcePick, &SectionPick)> {
        self.sources.iter().flat_map(move |src| {
            src.sections
                .iter()
                .filter(move |s| s.on && (self.recycle || !s.recycle))
                .map(move |s| (src, s))
        })
    }

    fn place(&self) -> &Place {
        &self.places[self.place.min(self.places.len() - 1)]
    }

    /// Target folder including the new subfolder (Kritzel folder or path under the chosen file folder).
    fn base(&self) -> String {
        match self.store {
            Store::Library => kritzel_core::library::normalize_folder(&format!(
                "{}/{}",
                self.target, self.new_folder
            )),
            Store::Files => kritzel_core::library::normalize_folder(&self.new_folder),
        }
    }

    /// Folder on disk for a section ([`Store::Files`]).
    fn files_target(&self, src: &SourcePick, s: &SectionPick) -> Option<PathBuf> {
        let dir = self.files_dir.clone()?;
        Some(
            self.folder_for(src, s)
                .split('/')
                .filter(|p| !p.is_empty())
                .fold(dir, |d, part| d.join(part)),
        )
    }

    /// Subject changed: folders belong to the subject, the file folder follows the subject folder.
    fn place_changed(&mut self) {
        self.target.clear();
        self.files_dir = self.place().parent.clone();
    }

    fn folder_for(&self, src: &SourcePick, s: &SectionPick) -> String {
        let dirs: Vec<&str> = s.dirs.iter().map(String::as_str).collect();
        let base = self.base();
        // If the chosen folder has the same name as the subject or the target folder, do not create a same-named folder
        // inside it.
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let dir_name = self
            .files_dir
            .as_ref()
            .filter(|_| self.store == Store::Files)
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let root = src.folder.then_some(src.name.as_str()).filter(|name| {
            !same(name, &self.place().name)
                && !same(name, base.rsplit('/').next().unwrap_or(""))
                && !same(name, &dir_name)
        });
        onenote::target_folder(&base, root, &dirs, self.structure)
    }
}

/// Common parent folder and the direct subfolders below it, for the preview "→ … (Unterordner Labor, Theorie)".
fn common_folder(folders: &[&str]) -> (String, Vec<String>) {
    let Some(first) = folders.first() else {
        return (String::new(), vec![]);
    };
    let mut common: Vec<&str> = first.split('/').filter(|s| !s.is_empty()).collect();
    for f in folders {
        let parts: Vec<&str> = f.split('/').filter(|s| !s.is_empty()).collect();
        let n = common
            .iter()
            .zip(&parts)
            .take_while(|(a, b)| a == b)
            .count();
        common.truncate(n);
    }
    let mut subs: Vec<String> = folders
        .iter()
        .filter_map(|f| f.split('/').filter(|s| !s.is_empty()).nth(common.len()))
        .map(Into::into)
        .collect();
    subs.sort_by(|a, b| onenote::natural_cmp(a, b));
    subs.dedup();
    (common.join("/"), subs)
}

/// Converts one file with the core importer `format` (`interchange::goodnotes`, `interchange::pdf`) and saves it:
/// into the Kritzel folder `folder` of the library, or with [`Store::Files`] as a file in `dir`. Runs in the import
/// thread.
#[allow(clippy::too_many_arguments)]
fn import_file(
    format: &str,
    ext: &str,
    bytes: &[u8],
    id: &str,
    title: &str,
    folder: &str,
    files: bool,
    dir: &Path,
    by_title: bool,
) -> Result<(PathBuf, onenote::Stats, String), String> {
    use kritzel_core::interchange::{ImportContext, ImportInput, NoCompanions};
    let importer = kritzel_core::interchange::importer(format)
        .ok_or("Dieser Import fehlt in dieser Version.")?;
    let mut imported = importer.import(
        ImportInput {
            name: &format!("{title}.{ext}"),
            bytes: bytes.to_vec(),
            companions: &NoCompanions,
        },
        ImportContext {
            id: id.into(),
            title: title.into(),
            now: now_ms(),
        },
    )?;
    if !files {
        imported.file.meta.folder = folder.into();
    }
    // Counted from the notebook itself: every importer reports differently.
    let elements = || imported.file.pages.values().flat_map(|p| &p.elements);
    let count =
        |pick: fn(&kritzel_core::model::Element) -> bool| elements().filter(|e| pick(e)).count();
    use kritzel_core::model::Element;
    let stats = onenote::Stats {
        strokes: count(|e| matches!(e, Element::Stroke(_))),
        shapes: count(|e| matches!(e, Element::Shape(_))),
        pictures: count(|e| matches!(e, Element::Image(_))),
        texts: count(|e| matches!(e, Element::Text(_))),
        pdf_pages: imported
            .file
            .meta
            .pages
            .iter()
            .filter(|p| p.extra.contains_key("src"))
            .count(),
        ..Default::default()
    };
    // The summary per notebook: what arrived, then what the import could not take over (German, translated where
    // it is shown, like the OneNote summaries).
    let mut summary = stats.summary();
    for note in &imported.report.notes {
        summary.push_str(" · ");
        summary.push_str(note);
    }
    if files {
        host::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let path = if by_title {
        dir.join(crate::notebook_tabs::free_notebook_name(dir, title, None))
    } else {
        dir.join(format!("{id}.kritzel"))
    };
    host::save_notebook(&imported.file, &path)?;
    Ok((path, stats, summary))
}

/// "01_Physik2 › Labor": storage location and the Kritzel folder inside it.
fn folder_label(place: &str, folder: &str) -> String {
    if folder.is_empty() {
        place.to_string()
    } else {
        format!("{place} › {}", folder.replace('/', " › "))
    }
}

impl App {
    pub(super) fn open_onenote_import(&mut self) {
        self.open_folder_import(Kind::OneNote);
    }

    pub(super) fn open_goodnotes_import(&mut self) {
        self.open_folder_import(Kind::Goodnotes);
    }

    pub(super) fn open_pdf_folder_import(&mut self) {
        self.open_folder_import(Kind::Pdf);
    }

    /// Opens the dialog for `kind`; one that is already open stays as it is.
    fn open_folder_import(&mut self, kind: Kind) {
        if self.lib.data_dir().is_none() {
            self.toast("Zuerst eine Ablage wählen.");
            return;
        }
        if self.onenote_import.is_none() {
            let target = if self.editor.is_some() {
                self.tab_group.clone()
            } else {
                self.lib.current_folder().to_string()
            };
            let target = if target == library::QUICK_FOLDER {
                String::new()
            } else {
                target
            };
            let mut choice = Choice::new(target, kind);
            choice.places = self.import_places();
            choice.place = choice.places.iter().position(|p| p.active).unwrap_or(0);
            choice.files_dir = choice.place().parent.clone();
            self.onenote_import = Some(OneNoteImport {
                stage: Stage::Choose(choice),
            });
        }
    }

    /// Possible targets: the existing Kritzel folder and all linked subjects, the active storage location with its
    /// folders.
    fn import_places(&self) -> Vec<Place> {
        let folders = self.lib.all_folders();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let active = self.cfg.locations.active.clone();
            let mut places = Vec::new();
            if let Some(root) = &self.cfg.root {
                places.push(Place {
                    id: None,
                    name: "Bisheriger Kritzel-Ordner".into(),
                    dir: Some(root.join("_data")),
                    active: active.is_none(),
                    folders: vec![],
                    parent: Some(root.clone()),
                });
            }
            for location in &self.cfg.locations.entries {
                places.push(Place {
                    id: Some(location.id.clone()),
                    name: location.name.clone(),
                    dir: location.data_path().ok(),
                    active: active.as_deref() == Some(location.id.as_str()),
                    folders: vec![],
                    parent: Some(location.parent.clone()),
                });
            }
            if let Some(p) = places.iter_mut().find(|p| p.active) {
                p.folders = folders;
            } else {
                places.push(Place {
                    id: None,
                    name: "Bibliothek".into(),
                    dir: self.lib.data_dir().map(Path::to_path_buf),
                    active: true,
                    folders,
                    parent: None,
                });
            }
            places
        }
        #[cfg(target_arch = "wasm32")]
        vec![Place {
            id: None,
            name: "Kritzel".into(),
            dir: None,
            active: true,
            folders,
            parent: None,
        }]
    }

    /// Storage folder and file naming rule for the chosen target; another subject is not opened for this.
    fn import_directory(&self, place: &Place) -> Result<(PathBuf, bool), String> {
        if place.active {
            return Ok((
                self.cfg.prepare_data_directory()?,
                self.names_files_by_title(),
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(id) = &place.id {
                let location = self
                    .cfg
                    .locations
                    .entries
                    .iter()
                    .find(|l| &l.id == id)
                    .ok_or("Das Fach gibt es nicht mehr.")?;
                let dir = locations_ui::location_directory(location, true)?;
                return Ok((dir, self.cfg.settings.file_names_from_titles));
            }
            if let Some(root) = &self.cfg.root {
                let dir = root.join("_data");
                host::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                return Ok((dir, false));
            }
        }
        Err("Zuerst eine Ablage wählen.".into())
    }

    /// Dragged-in files and folders: in the library `.one`, `.onetoc2`, `.goodnotes` or a folder with such files
    /// opens the dialog; with the dialog open they are added to the list.
    fn onenote_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let open_kind = match &self.onenote_import {
            Some(OneNoteImport {
                stage: Stage::Choose(choice),
            }) => Some(choice.kind),
            _ => None,
        };
        let named = dropped.iter().find_map(|f| {
            let name = f.path().file_name()?.to_string_lossy().into_owned();
            // PDFs only count for an open PDF folder dialog; in the library they keep opening as notebooks.
            Kind::of(&name)
                .or((open_kind == Some(Kind::Pdf) && Kind::Pdf.accepts(&name)).then_some(Kind::Pdf))
        });
        let relevant = named.is_some()
            || dropped
                .iter()
                .any(|f| !cfg!(target_arch = "wasm32") && f.path().is_dir());
        // In an open notebook drops belong to the editor; only the library or an open selection step accept them.
        let choosing = matches!(
            self.onenote_import,
            Some(OneNoteImport {
                stage: Stage::Choose(_)
            })
        );
        if !relevant || (!choosing && (self.editor.is_some() || self.onenote_import.is_some())) {
            return;
        }
        // A folder dropped into the library: its content decides the kind (in the thread, see below).
        self.open_folder_import(named.unwrap_or(Kind::OneNote));
        let Some(OneNoteImport {
            stage: Stage::Choose(choice),
        }) = &mut self.onenote_import
        else {
            return;
        };
        if choice.picking.is_some() {
            return;
        }
        // An open dialog with entries keeps its kind; an empty one takes the kind of what is dropped.
        let kind = (!choice.sources.is_empty())
            .then_some(choice.kind)
            .or(named);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        #[cfg(not(target_arch = "wasm32"))]
        {
            // Scanning folders can take a while (network drive): in the thread.
            let paths: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_path_buf()).collect();
            std::thread::spawn(move || {
                let _ = tx.send(sources_from_paths(paths, kind));
                ctx.request_repaint();
            });
        }
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            // Browser: files only, read the content asynchronously.
            let kind = kind.unwrap_or(Kind::OneNote);
            let mut sections = Vec::new();
            for file in dropped {
                let name = file.path().to_string_lossy().into_owned();
                if !kind.accepts(&name) {
                    continue;
                }
                if let Ok(bytes) = file.bytes_async().await {
                    sections.push(SectionPick {
                        dirs: vec![],
                        name: kind.stem(&name),
                        path: None,
                        size: bytes.len() as u64,
                        bytes: Some(Arc::new(bytes)),
                        on: true,
                        recycle: false,
                    });
                }
            }
            let _ = tx.send((
                kind,
                vec![SourcePick {
                    name: kind.single().into(),
                    folder: false,
                    sections,
                }],
            ));
            ctx.request_repaint();
        });
        choice.picking = Some(rx);
    }

    fn start_onenote_pick(&mut self, ctx: &egui::Context, folder: bool) {
        let Some(OneNoteImport {
            stage: Stage::Choose(choice),
        }) = &mut self.onenote_import
        else {
            return;
        };
        if choice.picking.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let directory = self.cfg.last_import_dir.clone().filter(|d| d.is_dir());
        let kind = choice.kind;
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let paths = if folder {
                crate::dialoge::pick_folder(kind.pick_folder_title())
                    .into_iter()
                    .collect()
            } else {
                crate::dialoge::pick_files(kind.pick_files_title(), kind.filter(), directory)
            };
            let _ = tx.send(sources_from_paths(paths, Some(kind)));
            ctx.request_repaint();
        });
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (folder, directory);
            wasm_bindgen_futures::spawn_local(async move {
                let (filter, extensions) = kind.filter();
                let picked = rfd::AsyncFileDialog::new()
                    .set_title(kind.pick_files_title())
                    .add_filter(filter, extensions)
                    .pick_files()
                    .await
                    .unwrap_or_default();
                let mut sections = Vec::new();
                for file in picked {
                    let name = file.file_name();
                    let bytes = file.read().await;
                    if kind.accepts(&name) {
                        sections.push(SectionPick {
                            dirs: vec![],
                            name: kind.stem(&name),
                            path: None,
                            size: bytes.len() as u64,
                            bytes: Some(Arc::new(bytes)),
                            on: true,
                            recycle: false,
                        });
                    }
                }
                let _ = tx.send((
                    kind,
                    vec![SourcePick {
                        name: kind.single().into(),
                        folder: false,
                        sections,
                    }],
                ));
                ctx.request_repaint();
            });
        }
        choice.picking = Some(rx);
    }

    fn start_onenote_job(&mut self, ctx: &egui::Context) {
        let Some(OneNoteImport {
            stage: Stage::Choose(choice),
        }) = &self.onenote_import
        else {
            return;
        };
        let place = choice.place().clone();
        let files = choice.store == Store::Files;
        let found = if files {
            choice
                .files_dir
                .clone()
                .ok_or_else(|| "Zuerst einen Ordner wählen.".to_string())
                .map(|dir| (dir, true))
        } else {
            self.import_directory(&place)
        };
        let (data, by_title) = match found {
            Ok(found) => found,
            Err(error) => {
                if let Some(OneNoteImport {
                    stage: Stage::Choose(choice),
                }) = &mut self.onenote_import
                {
                    choice.error = Some(error);
                }
                return;
            }
        };
        let Some(OneNoteImport {
            stage: Stage::Choose(choice),
        }) = &self.onenote_import
        else {
            return;
        };
        struct Job {
            name: String,
            path: Option<PathBuf>,
            bytes: Option<Arc<Vec<u8>>>,
            /// Kritzel folder (library) or empty (files).
            folder: String,
            /// Folder of the notebook file.
            dir: PathBuf,
        }
        let jobs: Vec<Job> = choice
            .chosen()
            .map(|(src, s)| Job {
                name: if s.dirs.is_empty() {
                    s.name.clone()
                } else {
                    format!("{}/{}", s.dirs.join("/"), s.name)
                },
                path: s.path.clone(),
                bytes: s.bytes.clone(),
                folder: if files {
                    String::new()
                } else {
                    choice.folder_for(src, s)
                },
                dir: if files {
                    choice.files_target(src, s).unwrap_or_else(|| data.clone())
                } else {
                    data.clone()
                },
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        // The first chosen file remembers the folder for the next file picker (like "PDF öffnen").
        if let Some(dir) = jobs
            .iter()
            .find_map(|j| j.path.as_ref()?.parent().map(Path::to_path_buf))
        {
            self.cfg.last_import_dir = Some(dir);
            let _ = self.cfg.save();
        }
        let target = choice.base();
        let root_dir = files.then(|| {
            target
                .split('/')
                .filter(|p| !p.is_empty())
                .fold(data.clone(), |d, part| d.join(part))
        });
        let sharp = choice.sharp;
        let kind = choice.kind;
        // IDs like `fresh_notebook_id`, reserved in advance for all notebooks of the import.
        let first_id = now_ms().max(self.last_new_id + 1);
        self.last_new_id = first_id + jobs.len() as i64 - 1;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let repaint = ctx.clone();
        host::spawn_job(move || {
            let send = |msg: Msg| {
                let _ = tx.send(msg);
                repaint.request_repaint();
            };
            let mut stats = onenote::Stats::default();
            let total = jobs.len();
            for (index, job) in jobs.into_iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                send(Msg::Section {
                    index,
                    total,
                    name: job.name.clone(),
                });
                let short = job.name.rsplit('/').next().unwrap_or(&job.name).to_string();
                let bytes = match (&job.bytes, &job.path) {
                    (Some(bytes), _) => Ok(bytes.clone()),
                    (None, Some(path)) => host::read_linked(path).map(Arc::new),
                    (None, None) => Err("Keine Daten.".into()),
                };
                if kind != Kind::OneNote {
                    // One Goodnotes notebook or PDF → one Kritzel notebook in the folder of its source folder.
                    // One reserved ID per file, like the OneNote sections below.
                    let id = format!("{:x}", first_id + index as i64);
                    let (format, ext) = match kind {
                        Kind::Pdf => ("pdf", "pdf"),
                        _ => ("goodnotes", "goodnotes"),
                    };
                    match bytes.and_then(|b| {
                        import_file(
                            format,
                            ext,
                            &b,
                            &id,
                            &short,
                            &job.folder,
                            files,
                            &job.dir,
                            by_title,
                        )
                    }) {
                        Ok((path, notebook_stats, summary)) => {
                            stats.add(&notebook_stats);
                            send(Msg::Saved {
                                title: short,
                                path,
                                folder: job.folder.clone(),
                                summary,
                            });
                        }
                        Err(error) => send(Msg::Failed {
                            name: job.name,
                            error,
                        }),
                    }
                    continue;
                }
                let section = bytes.and_then(|b| onenote::read::read_section(&b, &short));
                let section = match section {
                    Ok(section) => section,
                    Err(error) => {
                        send(Msg::Failed {
                            name: job.name,
                            error,
                        });
                        continue;
                    }
                };
                let title = section.name.clone();
                let id = format!("{:x}", first_id + index as i64);
                let progress = |done: usize, total: usize| {
                    send(Msg::Pages { done, total });
                };
                let built = onenote::build_section(
                    &section,
                    now_ms(),
                    &onenote::BuildOptions {
                        id: id.clone(),
                        title: title.clone(),
                        folder: job.folder.clone(),
                        draw: &crate::editor::rasterize_core,
                        sharp_pdf: sharp,
                        progress: &progress,
                    },
                    &|| stop.load(Ordering::Relaxed),
                );
                let result = built.and_then(|built| {
                    let Some(built) = built else {
                        return Ok(None);
                    };
                    if files {
                        host::fs::create_dir_all(&job.dir)
                            .map_err(|e| format!("{}: {e}", job.dir.display()))?;
                    }
                    let path = if by_title {
                        job.dir.join(crate::notebook_tabs::free_notebook_name(
                            &job.dir, &title, None,
                        ))
                    } else {
                        job.dir.join(format!("{id}.kritzel"))
                    };
                    host::save_notebook(&built.file, &path)?;
                    Ok(Some((path, built.stats)))
                });
                match result {
                    Ok(Some((path, section_stats))) => {
                        stats.add(&section_stats);
                        send(Msg::Saved {
                            title,
                            path,
                            folder: job.folder,
                            summary: section_stats.summary(),
                        });
                    }
                    Ok(None) => break,
                    Err(error) => send(Msg::Failed {
                        name: job.name,
                        error,
                    }),
                }
            }
            send(Msg::Done(stats));
        });
        self.onenote_import = Some(OneNoteImport {
            stage: Stage::Running(Running {
                kind,
                rx,
                cancel,
                section: (0, 1, String::new()),
                pages: None,
                saved: vec![],
                failed: vec![],
                target,
                place,
                root_dir,
                started: web_time::Instant::now(),
            }),
        });
    }

    /// Take over messages from the import thread (only while an import is running; no continuous frames).
    fn poll_onenote_job(&mut self) {
        let Some(OneNoteImport {
            stage: Stage::Running(run),
        }) = &mut self.onenote_import
        else {
            return;
        };
        let mut done = None;
        loop {
            match run.rx.try_recv() {
                Ok(Msg::Section { index, total, name }) => {
                    run.section = (index, total, name);
                    run.pages = None;
                }
                Ok(Msg::Pages { done, total }) => run.pages = Some((done, total)),
                Ok(Msg::Saved {
                    title,
                    path,
                    folder,
                    summary,
                }) => run.saved.push((title, path, folder, summary)),
                Ok(Msg::Failed { name, error }) => run.failed.push((name, error)),
                Ok(Msg::Done(stats)) => {
                    done = Some(stats);
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    done = Some(onenote::Stats::default());
                    break;
                }
            }
        }
        let Some(stats) = done else {
            return;
        };
        let finished = Finished {
            saved: std::mem::take(&mut run.saved),
            failed: std::mem::take(&mut run.failed),
            stats,
            place: run.place.clone(),
            root_dir: run.root_dir.clone(),
            cancelled: run.cancel.load(Ordering::Relaxed),
            seconds: run.started.elapsed().as_secs_f64(),
        };
        self.onenote_import = Some(OneNoteImport {
            stage: Stage::Done(finished),
        });
        self.lib.scan();
    }

    pub(super) fn onenote_import_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        self.onenote_drops(ctx);
        self.poll_onenote_job();
        let Some(import) = &mut self.onenote_import else {
            return;
        };
        let mut action = None;
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let width = 600.0_f32.min(ctx.content_rect().width() - 48.0);
        let body = |ui: &mut egui::Ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 6.0;
            match &mut import.stage {
                Stage::Choose(choice) => choose_ui(ui, th, choice, hovering, &mut action),
                Stage::Running(run) => running_ui(ui, th, run, &mut action),
                Stage::Done(done) => done_ui(ui, th, done, &mut action),
            }
        };
        let id = egui::Id::unique("kritzel_onenote_import");
        // Tablet: legacy Android app style; PC: own calm surface with a border.
        let modal = if cfg!(target_os = "android") {
            crate::material::modal(ctx, id, body)
        } else {
            egui::Modal::new(id)
                .frame(
                    egui::Frame::new()
                        .fill(th.surface)
                        .stroke(Stroke::new(1.0, th.line2))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(egui::Margin::same(24)),
                )
                .show(ctx, body)
        };
        // Close via Esc/click outside only while nothing is running.
        if modal.should_close() && !matches!(import.stage, Stage::Running(_)) {
            action = Some(UiAction::Close);
        }
        if let Some(OneNoteImport {
            stage: Stage::Choose(choice),
        }) = &mut self.onenote_import
            && let Some(rx) = &choice.picking
        {
            match rx.try_recv() {
                Ok((kind, picked)) => {
                    choice.picking = None;
                    // A folder dropped into an empty dialog may hold the other app's files.
                    if choice.sources.is_empty() {
                        choice.kind = kind;
                    }
                    choice.add(picked);
                }
                Err(mpsc::TryRecvError::Disconnected) => choice.picking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(OneNoteImport {
            stage: Stage::Choose(choice),
        }) = &mut self.onenote_import
            && let Some(rx) = &choice.dir_picking
        {
            match rx.try_recv() {
                Ok(dir) => {
                    choice.dir_picking = None;
                    if dir.is_some() {
                        choice.files_dir = dir;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => choice.dir_picking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        match action {
            Some(UiAction::PickFiles) => self.start_onenote_pick(ctx, false),
            Some(UiAction::PickFolder) => self.start_onenote_pick(ctx, true),
            Some(UiAction::Start) => self.start_onenote_job(ctx),
            Some(UiAction::Cancel) => {
                if let Some(OneNoteImport {
                    stage: Stage::Running(run),
                }) = &self.onenote_import
                {
                    run.cancel.store(true, Ordering::Relaxed);
                }
            }
            Some(UiAction::Close) => self.onenote_import = None,
            Some(UiAction::ShowFolder(place, folder)) => {
                self.onenote_import = None;
                if self.editor.is_some() {
                    self.close_editor();
                }
                // Imported into another subject: switch there.
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(id) = place {
                    self.select_location(ctx, id);
                }
                #[cfg(target_arch = "wasm32")]
                let _ = place;
                self.lib.browse_folder(&folder);
            }
            Some(UiAction::Open(path)) => {
                self.onenote_import = None;
                self.open(&path);
            }
            Some(UiAction::PickTargetDir) => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(OneNoteImport {
                    stage: Stage::Choose(choice),
                }) = &mut self.onenote_import
                    && choice.dir_picking.is_none()
                {
                    let (tx, rx) = mpsc::channel();
                    let repaint = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::dialoge::pick_folder(
                            "Zielordner für die Hefte wählen",
                        ));
                        repaint.request_repaint();
                    });
                    choice.dir_picking = Some(rx);
                }
            }
            Some(UiAction::Reveal(dir)) => {
                if let Err(error) = host::open_path(ctx, &dir) {
                    self.toast(error);
                }
            }
            None => {}
        }
    }
}

enum UiAction {
    PickFiles,
    PickFolder,
    Start,
    Cancel,
    Close,
    /// Show the folder; `Some(fach)` if the subject has to be switched first.
    ShowFolder(Option<Option<String>>, String),
    Open(PathBuf),
    /// Choose the target folder on disk ([`Store::Files`]).
    PickTargetDir,
    /// Show the folder in Explorer.
    Reveal(PathBuf),
}

fn hint(ui: &mut egui::Ui, th: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(crate::i18n::tx(text))
            .font(font(12.5, W::Regular))
            .color(th.muted),
    );
}

/// Heading of a step: number in a circle and title.
fn step(ui: &mut egui::Ui, th: &Theme, n: u8, title: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 11.0, th.acc);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            n.to_string(),
            font(12.5, W::Semi),
            th.onacc,
        );
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(crate::i18n::tx(title))
                .font(font(15.5, W::Semi))
                .color(th.ink),
        );
    });
}

fn card<R>(ui: &mut egui::Ui, th: &Theme, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(th.surface2)
        .stroke(Stroke::new(1.0, th.line))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Main button: filled in accent color; grayed out while there is nothing to do.
fn primary(ui: &mut egui::Ui, th: &Theme, label: &str, enabled: bool) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(14.0, W::Semi), th.onacc);
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        38.0
    };
    let (r, resp) =
        ui.allocate_exact_size(vec2(galley.size().x + 36.0, height), egui::Sense::click());
    let fill = if !enabled {
        th.line2
    } else if resp.hovered() {
        th.acc.gamma_multiply(0.88)
    } else {
        th.acc
    };
    ui.painter()
        .rect_filled(r, CornerRadius::same((height / 2.0) as u8), fill);
    let color = if enabled { th.onacc } else { th.muted };
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, color);
    enabled && resp.clicked()
}

/// Second button: text in accent color, highlighted on hover.
fn secondary(ui: &mut egui::Ui, th: &Theme, label: &str) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(14.0, W::Semi), th.acc);
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        38.0
    };
    let (r, resp) =
        ui.allocate_exact_size(vec2(galley.size().x + 28.0, height), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same((height / 2.0) as u8), th.accc);
    }
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, th.acc);
    resp.clicked()
}

/// Outlined button for the file picker.
fn outlined(ui: &mut egui::Ui, th: &Theme, label: &str, enabled: bool) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(13.5, W::Medium), th.ink);
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        34.0
    };
    let (r, resp) =
        ui.allocate_exact_size(vec2(galley.size().x + 28.0, height), egui::Sense::click());
    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same((height / 2.0) as u8), th.hover());
    }
    ui.painter().rect_stroke(
        r,
        CornerRadius::same((height / 2.0) as u8),
        Stroke::new(1.0, th.line2),
        StrokeKind::Inside,
    );
    let color = if enabled { th.ink } else { th.muted };
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, color);
    enabled && resp.clicked()
}

/// Buttons side by side, centered in the row.
fn centered_buttons(
    ui: &mut egui::Ui,
    th: &Theme,
    labels: &[&str],
    enabled: bool,
) -> Option<usize> {
    let widths: f32 = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font(13.5, W::Medium), th.ink)
                .size()
                .x
                + 28.0
        })
        .sum::<f32>()
        + 10.0 * labels.len().saturating_sub(1) as f32;
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - widths) / 2.0).max(0.0));
        ui.spacing_mut().item_spacing.x = 10.0;
        for (i, label) in labels.iter().enumerate() {
            if outlined(ui, th, label, enabled) {
                hit = Some(i);
            }
        }
    });
    hit
}

/// Choice area for the save location: circle, title and explanation with path; the whole area is clickable.
fn store_option(ui: &mut egui::Ui, th: &Theme, selected: bool, title: &str, detail: &str) -> bool {
    let rect = egui::Frame::new()
        .fill(if selected {
            th.accc
        } else {
            egui::Color32::TRANSPARENT
        })
        .stroke(Stroke::new(1.0, if selected { th.acc } else { th.line2 }))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                let color = if selected { th.acc } else { th.muted };
                ui.painter()
                    .circle_stroke(r.center(), 7.5, Stroke::new(1.5, color));
                if selected {
                    ui.painter().circle_filled(r.center(), 4.0, th.acc);
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::tx(title))
                            .font(font(14.0, W::Semi))
                            .color(th.ink),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::tx(detail))
                                .font(font(12.0, W::Regular))
                                .color(th.muted),
                        )
                        .wrap(),
                    );
                });
            });
        })
        .response
        .rect;
    let click = ui.interact(
        rect,
        ui.scope_id().with(("onenote_store", title)),
        egui::Sense::click(),
    );
    if click.hovered() && !selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), th.hover());
    }
    ui.add_space(4.0);
    click.clicked()
}

fn label_cell(ui: &mut egui::Ui, th: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(crate::i18n::tx(text))
            .font(font(13.5, W::Medium))
            .color(th.muted),
    );
}

fn choose_ui(
    ui: &mut egui::Ui,
    th: &Theme,
    choice: &mut Choice,
    hovering: bool,
    action: &mut Option<UiAction>,
) {
    let kind = choice.kind;
    ui.label(
        egui::RichText::new(crate::i18n::t(kind.title()))
            .font(font(21.0, W::Semi))
            .color(th.ink),
    );
    hint(ui, th, kind.intro());
    ui.add_space(12.0);

    // 1. Source
    step(ui, th, 1, "Was importieren?");
    ui.add_space(4.0);
    let busy = choice.picking.is_some();
    let folders_allowed = !cfg!(any(target_arch = "wasm32", target_os = "android"));
    let labels = kind.pick_labels();
    let buttons: &[&str] = if folders_allowed {
        &labels
    } else {
        &labels[..1]
    };
    let pick = |i: usize| {
        if i == 0 {
            UiAction::PickFiles
        } else {
            UiAction::PickFolder
        }
    };
    if choice.sources.is_empty() {
        // Large drop area, lights up when dragging over it.
        egui::Frame::new()
            .fill(if hovering { th.accc } else { th.surface2 })
            .stroke(Stroke::new(
                if hovering { 2.0 } else { 1.0 },
                if hovering { th.acc } else { th.line2 },
            ))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(16, 22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(kind.drop_hint(folders_allowed)))
                            .font(font(14.5, W::Medium))
                            .color(if hovering { th.acc } else { th.ink }),
                    );
                    hint(ui, th, "oder");
                });
                if let Some(i) = centered_buttons(ui, th, buttons, !busy) {
                    *action = Some(pick(i));
                }
                if busy {
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                    });
                }
            });
    } else {
        sources_ui(ui, th, choice);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, label) in buttons.iter().enumerate() {
                if outlined(ui, th, &format!("+ {label}"), !busy) {
                    *action = Some(pick(i));
                }
            }
            if busy {
                ui.spinner();
            } else if !cfg!(target_os = "android") {
                hint(ui, th, "oder hineinziehen");
            }
        });
    }
    if let Some(error) = &choice.error {
        ui.colored_label(th.err, error);
    }
    ui.add_space(14.0);

    // 2. Target
    step(ui, th, 2, "Wohin?");
    ui.add_space(4.0);
    // Files into a folder only exist on the PC (browser without file paths, tablet without a folder picker).
    let files_allowed = !cfg!(any(target_arch = "wasm32", target_os = "android"));
    card(ui, th, |ui| {
        egui::Grid::new("onenote_target")
            .num_columns(2)
            .spacing([14.0, 10.0])
            .show(ui, |ui| {
                label_cell(ui, th, "Fach");
                let before = choice.place;
                egui::ComboBox::from_id_salt("onenote_place")
                    .selected_text(crate::i18n::tx(&choice.place().name))
                    .width(320.0)
                    .show_ui(ui, |ui| {
                        for (i, p) in choice.places.iter().enumerate() {
                            let label = if p.active {
                                format!("{} (geöffnet)", p.name)
                            } else {
                                p.name.clone()
                            };
                            ui.selectable_value(&mut choice.place, i, crate::i18n::tx(&label));
                        }
                    });
                if choice.place != before {
                    choice.place_changed();
                }
                ui.end_row();
            });
        if files_allowed {
            ui.add_space(8.0);
            let library_dir = choice
                .place()
                .dir
                .as_ref()
                .map_or_else(String::new, |d| d.display().to_string());
            if store_option(
                ui,
                th,
                choice.store == Store::Library,
                "In die Kritzel-Bibliothek des Fachs",
                &format!(
                    "{library_dir} · erscheinen in Bibliothek und Tabs, Ordner sind Kritzel-Ordner"
                ),
            ) {
                choice.store = Store::Library;
            }
            let files_dir = choice.files_dir.as_ref().map_or_else(
                || "noch kein Ordner gewählt".into(),
                |d| d.display().to_string(),
            );
            if store_option(
                ui,
                th,
                choice.store == Store::Files,
                "Als Dateien in einen Ordner",
                &format!(
                    "{files_dir} · echte Unterordner, sichtbar im Explorer und unter „Daneben öffnen › Dateien“, \
                     nicht in der Bibliothek"
                ),
            ) {
                choice.store = Store::Files;
            }
        }
        ui.add_space(8.0);
        egui::Grid::new("onenote_target_where")
            .num_columns(2)
            .spacing([14.0, 10.0])
            .show(ui, |ui| {
                match choice.store {
                    Store::Library => {
                        label_cell(ui, th, "Kritzel-Ordner");
                        let folders = choice.place().folders.clone();
                        let top = "Kein Ordner (direkt im Fach)";
                        egui::ComboBox::from_id_salt("onenote_target_folder")
                            .selected_text(if choice.target.is_empty() {
                                crate::i18n::t(top).to_string()
                            } else {
                                choice.target.replace('/', " › ")
                            })
                            .width(320.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut choice.target,
                                    String::new(),
                                    crate::i18n::tx(top),
                                );
                                for f in &folders {
                                    ui.selectable_value(
                                        &mut choice.target,
                                        f.clone(),
                                        f.replace('/', " › "),
                                    );
                                }
                            });
                        ui.end_row();
                    }
                    Store::Files => {
                        label_cell(ui, th, "Ordner");
                        ui.horizontal(|ui| {
                            let name = choice
                                .files_dir
                                .as_ref()
                                .and_then(|d| d.file_name())
                                .map_or_else(|| "–".into(), |n| n.to_string_lossy().into_owned());
                            ui.label(
                                egui::RichText::new(name)
                                    .font(font(14.0, W::Semi))
                                    .color(th.ink),
                            );
                            if outlined(ui, th, "Ändern …", choice.dir_picking.is_none()) {
                                *action = Some(UiAction::PickTargetDir);
                            }
                            if let Some(parent) = choice.place().parent.clone()
                                && choice.files_dir.as_ref() != Some(&parent)
                                && outlined(ui, th, "Fachordner", true)
                            {
                                choice.files_dir = Some(parent);
                            }
                        });
                        ui.end_row();
                    }
                }
                label_cell(ui, th, "Neuer Unterordner");
                ui.add(
                    egui::TextEdit::singleline(&mut choice.new_folder)
                        .hint_text(crate::i18n::t("optional, z. B. Physik 2"))
                        .desired_width(320.0),
                );
                ui.end_row();
            });
        if choice.sources.iter().any(|s| s.folder) {
            ui.add_space(8.0);
            let keep = kind.keep_structure(choice.store);
            if ui
                .radio(choice.structure == Structure::Keep, crate::i18n::t(keep))
                .clicked()
            {
                choice.structure = Structure::Keep;
            }
            if ui
                .radio(
                    choice.structure == Structure::Flat,
                    crate::i18n::t("Alle Hefte direkt in diesen Ordner"),
                )
                .clicked()
            {
                choice.structure = Structure::Flat;
            }
        }
        // Goodnotes keeps its PDFs as they are: nothing to redraw.
        if kind == Kind::OneNote {
            ui.add_space(4.0);
            ui.checkbox(
                &mut choice.sharp,
                crate::i18n::t("PDF-Seiten scharf aus der Original-PDF neu zeichnen (empfohlen)"),
            )
            .on_hover_text(
                crate::i18n::t("OneNote speichert Ausdrucke nur mit 96 dpi. Liegt die PDF im Abschnitt, zeichnet Kritzel die Seiten neu, \
                 so scharf wie beim PDF-Import. Ohne Häkchen geht es schneller, die Seiten sind aber unscharf."),
            );
        }
    });

    // Preview: where the notebooks go.
    let chosen: Vec<String> = choice
        .chosen()
        .map(|(src, s)| choice.folder_for(src, s))
        .collect();
    if !chosen.is_empty() {
        ui.add_space(8.0);
        let targets: Vec<&str> = chosen.iter().map(String::as_str).collect();
        let (common, subs) = common_folder(&targets);
        let place = match choice.store {
            Store::Library => format!("Bibliothek {}", choice.place().name),
            Store::Files => choice
                .files_dir
                .as_ref()
                .map_or_else(|| "?".into(), |d| d.display().to_string()),
        };
        let separator = if choice.store == Store::Files {
            std::path::MAIN_SEPARATOR_STR
        } else {
            " › "
        };
        let main = if common.is_empty() {
            place
        } else {
            format!("{place}{separator}{}", common.replace('/', separator))
        };
        egui::Frame::new()
            .fill(th.accc)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new(crate::i18n::trs(format!(
                        "{} → {main}{}",
                        crate::i18n::trs(kind.count(chosen.len())),
                        if subs.is_empty() {
                            String::new()
                        } else {
                            format!(", Unterordner {}", subs.join(", "))
                        }
                    )))
                    .font(font(13.5, W::Medium))
                    .color(th.ink),
                );
                hint(ui, th, kind.preview_hint());
            });
    }
    ui.add_space(16.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // Whole sentences, translated by the button ("{} Abschnitte importieren").
            let label = match chosen.len() {
                0 => "Importieren".to_string(),
                n => format!("{} importieren", kind.count(n)),
            };
            if primary(ui, th, &label, !chosen.is_empty()) {
                *action = Some(UiAction::Start);
            }
            if secondary(ui, th, "Abbrechen") {
                *action = Some(UiAction::Close);
            }
        },
    );
}

/// Chosen folders and files with a check mark per file.
fn sources_ui(ui: &mut egui::Ui, th: &Theme, choice: &mut Choice) {
    let kind = choice.kind;
    let recycle = choice.recycle;
    let any_recycle = choice
        .sources
        .iter()
        .any(|s| s.sections.iter().any(|x| x.recycle));
    let mut remove = None;
    card(ui, th, |ui| {
        egui::ScrollArea::vertical()
            .max_height(230.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (k, src) in choice.sources.iter_mut().enumerate() {
                    if k > 0 {
                        ui.separator();
                    }
                    let visible: Vec<usize> = (0..src.sections.len())
                        .filter(|&i| recycle || !src.sections[i].recycle)
                        .collect();
                    let on = visible.iter().filter(|&&i| src.sections[i].on).count();
                    let size: u64 = visible
                        .iter()
                        .filter(|&&i| src.sections[i].on)
                        .map(|&i| src.sections[i].size)
                        .sum();
                    ui.horizontal(|ui| {
                        let mut all = on == visible.len() && on > 0;
                        if ui.checkbox(&mut all, "").changed() {
                            for &i in &visible {
                                src.sections[i].on = all;
                            }
                        }
                        ui.label(
                            egui::RichText::new(&src.name)
                                .font(font(14.0, W::Semi))
                                .color(th.ink),
                        );
                        hint(
                            ui,
                            th,
                            &match kind {
                                Kind::OneNote => format!(
                                    "{on} von {} Abschnitten · {}",
                                    visible.len(),
                                    size_label(size)
                                ),
                                Kind::Goodnotes => format!(
                                    "{on} von {} Notizbüchern · {}",
                                    visible.len(),
                                    size_label(size)
                                ),
                                Kind::Pdf => format!(
                                    "{on} von {} PDFs · {}",
                                    visible.len(),
                                    size_label(size)
                                ),
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(crate::i18n::t("Entfernen"))
                                            .font(font(12.5, W::Medium))
                                            .color(th.muted),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text(crate::i18n::t("Aus der Liste nehmen"))
                                .clicked()
                            {
                                remove = Some(k);
                            }
                        });
                    });
                    egui::CollapsingHeader::new(
                        egui::RichText::new(crate::i18n::t(match kind {
                            Kind::OneNote => "Abschnitte einzeln wählen",
                            Kind::Goodnotes => "Notizbücher einzeln wählen",
                            Kind::Pdf => "PDFs einzeln wählen",
                        }))
                        .font(font(12.5, W::Medium))
                        .color(th.muted),
                    )
                    .id_salt(("onenote_src", k))
                    .default_open(visible.len() <= 8)
                    .show(ui, |ui| {
                        let mut last_dir: Option<String> = None;
                        for &i in &visible {
                            let s = &mut src.sections[i];
                            let dir = s.dirs.join(" › ");
                            if !dir.is_empty() && last_dir.as_deref() != Some(&dir) {
                                ui.label(
                                    egui::RichText::new(&dir)
                                        .font(font(12.5, W::Semi))
                                        .color(th.muted),
                                );
                            }
                            last_dir = Some(dir);
                            ui.horizontal(|ui| {
                                ui.add_space(if s.dirs.is_empty() { 0.0 } else { 14.0 });
                                ui.checkbox(&mut s.on, &s.name);
                                hint(ui, th, &size_label(s.size));
                            });
                        }
                    });
                }
            });
        if any_recycle {
            ui.add_space(4.0);
            ui.checkbox(
                &mut choice.recycle,
                crate::i18n::t("Auch den Papierkorb von OneNote importieren"),
            );
        }
    });
    if let Some(k) = remove {
        choice.sources.remove(k);
    }
}

fn running_ui(ui: &mut egui::Ui, th: &Theme, run: &Running, action: &mut Option<UiAction>) {
    ui.label(
        egui::RichText::new(crate::i18n::t(run.kind.running()))
            .font(font(21.0, W::Semi))
            .color(th.ink),
    );
    ui.add_space(10.0);
    let (index, total, name) = &run.section;
    let within = run.pages.map_or(0.0, |(d, t)| d as f32 / t.max(1) as f32);
    let fraction = (*index as f32 + within) / (*total).max(1) as f32;
    card(ui, th, |ui| {
        ui.label(
            egui::RichText::new(crate::i18n::trs(run.kind.progress(index + 1, *total)))
                .font(font(14.0, W::Semi))
                .color(th.ink),
        );
        hint(ui, th, name);
        ui.add_space(6.0);
        ui.add(
            egui::ProgressBar::new(fraction)
                .fill(th.acc)
                .desired_height(8.0)
                .corner_radius(CornerRadius::same(4)),
        );
        ui.add_space(4.0);
        // Translated piece by piece (no German plural endings as placeholders).
        let pages = run
            .pages
            .map(|(done, all)| crate::i18n::trs(format!("PDF-Seiten {done} von {all} · ")))
            .unwrap_or_default();
        let failed = if run.failed.is_empty() {
            String::new()
        } else {
            crate::i18n::trs(format!(", {} nicht lesbar", run.failed.len()))
        };
        let status = crate::i18n::trs(format!(
            "{} Heft(e) fertig{failed} · nach {}",
            run.saved.len(),
            folder_label(&run.place.name, &run.target)
        ));
        hint(ui, th, &format!("{pages}{status}"));
    });
    ui.add_space(14.0);
    let stopping = run.cancel.load(Ordering::Relaxed);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if stopping {
                hint(ui, th, "Wird nach diesem Heft angehalten …");
            } else if secondary(ui, th, "Anhalten") {
                *action = Some(UiAction::Cancel);
            }
        },
    );
}

fn done_ui(ui: &mut egui::Ui, th: &Theme, done: &Finished, action: &mut Option<UiAction>) {
    ui.label(
        egui::RichText::new(crate::i18n::t(if done.cancelled {
            "Import angehalten"
        } else {
            "Import fertig"
        }))
        .font(font(21.0, W::Semi))
        .color(th.ink),
    );
    hint(
        ui,
        th,
        &crate::i18n::trs(format!(
            "{} Heft(e) in {:.0} s angelegt{}",
            done.saved.len(),
            done.seconds.max(1.0),
            if done.saved.is_empty() {
                String::new()
            } else {
                format!(": {}", done.stats.summary())
            }
        )),
    );
    ui.add_space(10.0);
    card(ui, th, |ui| {
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (title, path, folder, summary) in &done.saved {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .link(egui::RichText::new(title).font(font(13.5, W::Semi)))
                            .on_hover_text(crate::i18n::trs(match &done.root_dir {
                                Some(_) => format!("{} · öffnen", path.display()),
                                None => {
                                    format!("{} · öffnen", folder_label(&done.place.name, folder))
                                }
                            }))
                            .clicked()
                        {
                            *action = Some(UiAction::Open(path.clone()));
                        }
                        hint(ui, th, summary);
                    });
                }
                for (name, error) in &done.failed {
                    ui.colored_label(th.err, format!("{name}: {}", crate::i18n::tr(error)));
                }
            });
    });
    ui.add_space(16.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let (Some(dir), false) = (&done.root_dir, done.saved.is_empty()) {
                if primary(ui, th, "Im Explorer zeigen", true) {
                    *action = Some(UiAction::Reveal(dir.clone()));
                }
            } else if !done.saved.is_empty() {
                let folders: Vec<&str> = done.saved.iter().map(|(_, _, f, _)| f.as_str()).collect();
                let (common, _) = common_folder(&folders);
                let switch = (!done.place.active).then(|| done.place.id.clone());
                let label = if done.place.active {
                    "Im Ordner anzeigen".to_string()
                } else {
                    format!("Zu „{}“ wechseln", done.place.name)
                };
                if primary(ui, th, &label, true) {
                    *action = Some(UiAction::ShowFolder(switch, common));
                }
            }
            if secondary(ui, th, "Schliessen") {
                *action = Some(UiAction::Close);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Example notebook from the core's synthetic OneNote page:
    /// `cargo test -p kritzel-desktop --lib example_notebook_onenote -- --ignored`,
    /// stored under `claude/beispiele/section-import/`.
    #[test]
    #[ignore]
    fn example_notebook_onenote() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/section-import");
        std::fs::create_dir_all(&dir).unwrap();
        let built = onenote::build_page(
            &onenote::sample_page(),
            now_ms(),
            &onenote::BuildOptions {
                id: "beispiel-onenote-import".into(),
                title: "Beispiel Abschnittsimport".into(),
                folder: String::new(),
                draw: &|r| crate::editor::rasterize_core(r),
                sharp_pdf: true,
                progress: &|_, _| {},
            },
        )
        .unwrap();
        let path = dir.join("Beispiel Abschnittsimport.kritzel");
        host::save_notebook(&built.file, &path).unwrap();
        eprintln!("{}: {}", path.display(), built.stats.summary());
    }

    /// Generates a notebook with multiple named, independently editable canvases.
    #[test]
    #[ignore]
    fn example_notebook_navigation() {
        let mut overview = onenote::sample_page();
        overview.title = "Übersicht".into();
        let mut exercises = onenote::sample_page();
        exercises.title = "Übungen".into();
        exercises.level = 2;
        let review = onenote::OnePage {
            title: "Zusammenfassung".into(),
            ..Default::default()
        };
        let section = onenote::Section {
            name: "Beispiel Abschnittsnavigation".into(),
            pages: vec![overview, exercises, review],
            ..Default::default()
        };
        let built = onenote::build_section(
            &section,
            1_763_200_000_000,
            &onenote::BuildOptions {
                id: "beispiel-abschnittsnavigation".into(),
                title: section.name.clone(),
                folder: "Beispielnotizbuch/Grundlagen".into(),
                draw: &crate::editor::rasterize_core,
                sharp_pdf: true,
                progress: &|_, _| {},
            },
            &|| false,
        )
        .unwrap()
        .unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/section-import");
        host::save_notebook(&built.file, &dir.join(format!("{}.kritzel", section.name))).unwrap();
    }

    /// Convert a real section with the desktop services (tables and charts drawn):
    /// `KRITZEL_ONENOTE_FILE=<abschnitt.one> cargo test -p kritzel-desktop --release --lib onenote_real_import --
    /// --ignored`, result under `target/onenote-lab/out-desktop/`.
    #[test]
    #[ignore]
    fn onenote_real_import() {
        let Ok(file) = std::env::var("KRITZEL_ONENOTE_FILE") else {
            return;
        };
        let path = PathBuf::from(file);
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let section = onenote::read::read_section(&std::fs::read(&path).unwrap(), &name).unwrap();
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/onenote-lab/out-desktop");
        std::fs::create_dir_all(&out).unwrap();
        let built = onenote::build_section(
            &section,
            now_ms(),
            &onenote::BuildOptions {
                id: "qa-section".into(),
                title: section.name.clone(),
                folder: String::new(),
                draw: &crate::editor::rasterize_core,
                sharp_pdf: true,
                progress: &|_, _| {},
            },
            &|| false,
        )
        .unwrap()
        .unwrap();
        let target = out.join(format!("{name}.kritzel"));
        host::save_notebook(&built.file, &target).unwrap();
        eprintln!("{}: {}", target.display(), built.stats.summary());
    }

    /// Measure tab switching (UI thread): read the notebook, build the editor, draw the first frames.
    /// `KRITZEL_BENCH_NOTEBOOK=<heft> cargo test -p kritzel-desktop --release --lib tab_switch_bench -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn tab_switch_bench() {
        let Ok(path) = std::env::var("KRITZEL_BENCH_NOTEBOOK") else {
            return;
        };
        let path = PathBuf::from(path);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let t = web_time::Instant::now();
        let file = host::read_notebook(&path).unwrap();
        let read = t.elapsed();
        let t = web_time::Instant::now();
        let mut ed = Editor::new(file, Some(path.clone()));
        let build = t.elapsed();
        let mut frames = Vec::new();
        let started = web_time::Instant::now();
        let mut all_images = None;
        for frame in 0..400 {
            if frame >= 30 && all_images.is_some() {
                break;
            }
            let t = web_time::Instant::now();
            let _ = ctx.run_ui(crate::qa_render::input(1280.0, 800.0, frame), |ui| {
                ed.qa_canvas(ui, &Theme::LIGHT);
            });
            frames.push(t.elapsed());
            if all_images.is_none() && frame > 0 && !ed.qa_images_busy() {
                all_images = Some(started.elapsed());
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        let worst = frames.iter().max().unwrap();
        eprintln!(
            "Tabwechsel {}: lesen {read:.0?}, Editor {build:.0?}, 1. Bild {:.0?}, 2. Bild {:.0?}, grösstes {worst:.0?},              alle Bilder da nach {all_images:.0?}",
            path.file_name().unwrap().to_string_lossy(),
            frames[0],
            frames[1]
        );
    }

    /// Draw a notebook windowlessly: `KRITZEL_QA_NOTEBOOK=<heft> [KRITZEL_QA_ZOOM=0.5] [KRITZEL_QA_AT=x,y]
    /// cargo test -p kritzel-desktop --lib onenote_snapshot -- --ignored`, image under `target/onenote-qa/`.
    #[test]
    #[ignore]
    fn onenote_snapshot() {
        use crate::qa_render;
        let Ok(path) = std::env::var("KRITZEL_QA_NOTEBOOK") else {
            return;
        };
        let path = PathBuf::from(path);
        let zoom: f32 = std::env::var("KRITZEL_QA_ZOOM")
            .ok()
            .and_then(|z| z.parse().ok())
            .unwrap_or(0.45);
        let at: Vec<f32> = std::env::var("KRITZEL_QA_AT")
            .unwrap_or_else(|_| "0,0".into())
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        let file = host::read_notebook(&path).unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut ed = Editor::new(file, Some(path.clone()));
        let (w, h) = (1280.0, 800.0);
        let mut output = None;
        for frame in 0..40 {
            ed.qa_view(
                zoom,
                vec2(
                    10.0 - at.first().copied().unwrap_or(0.0) * zoom,
                    10.0 - at.get(1).copied().unwrap_or(0.0) * zoom,
                ),
            );
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                ed.qa_canvas(ui, &Theme::LIGHT);
            }));
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let name = std::env::var("KRITZEL_QA_NAME").unwrap_or_else(|_| "onenote".into());
        qa_render::save(&ctx, output.unwrap(), w, h, &name);
    }

    /// Draw the dialog windowlessly (selection step with one notebook): `cargo test -p kritzel-desktop --lib
    /// onenote_dialog_snapshot -- --ignored`, image `target/onenote-qa/onenote-dialog.png`.
    #[test]
    #[ignore]
    fn onenote_dialog_snapshot() {
        use crate::qa_render;
        let section = |dirs: &[&str], name: &str, size: u64, recycle: bool| SectionPick {
            dirs: dirs.iter().map(|d| (*d).into()).collect(),
            name: name.into(),
            path: Some(PathBuf::from(format!("/x/{name}.one"))),
            bytes: None,
            size,
            on: !recycle,
            recycle,
        };
        let make = |with_sources: bool| {
            let mut choice = Choice::new(String::new(), Kind::OneNote);
            choice.places = vec![
                Place {
                    id: None,
                    name: "Bisheriger Kritzel-Ordner".into(),
                    dir: Some(PathBuf::from("C:/Kritzel/_data")),
                    active: false,
                    folders: vec![],
                    parent: Some(PathBuf::from("C:/Kritzel")),
                },
                Place {
                    id: Some("elo".into()),
                    name: "01_Physik2".into(),
                    dir: Some(PathBuf::from("C:/Studium/01_Physik2/00_Kritzel")),
                    active: true,
                    folders: vec!["Labor".into(), "Theorie".into()],
                    parent: Some(PathBuf::from("C:/Studium/01_Physik2")),
                },
            ];
            choice.place = 1;
            choice.files_dir = choice.place().parent.clone();
            if with_sources {
                choice.add(vec![SourcePick {
                    name: "01_Physik2".into(),
                    folder: true,
                    sections: vec![
                        section(&[], "Import Test", 34_647_360, false),
                        section(&[], "Vorbereitung", 3_369_048, false),
                        section(&["Labor"], "01", 95_254_168, false),
                        section(&["Labor"], "02", 2_983_160, false),
                        section(&["Theorie"], "01", 10_792, false),
                        section(&["Theorie"], "02", 31_759_232, false),
                        section(&["Theorie"], "03", 34_132_560, false),
                        section(&[onenote::RECYCLE_BIN], "01", 1000, true),
                    ],
                }]);
            }
            choice
        };
        for (name, with_sources, th, store) in [
            ("onenote-dialog-leer", false, &Theme::DARK, Store::Library),
            ("onenote-dialog", true, &Theme::DARK, Store::Library),
            ("onenote-dialog-dateien", true, &Theme::DARK, Store::Files),
            ("onenote-dialog-hell", true, &Theme::LIGHT, Store::Library),
        ] {
            let mut choice = make(with_sources);
            choice.store = store;
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let (w, h) = (704.0, 1180.0);
            let mut output = None;
            for frame in 0..4 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    egui::Modal::new(egui::Id::unique("qa_onenote"))
                        .frame(
                            egui::Frame::new()
                                .fill(th.surface)
                                .stroke(Stroke::new(1.0, th.line2))
                                .corner_radius(CornerRadius::same(16))
                                .inner_margin(egui::Margin::same(24)),
                        )
                        .show(ui.ctx(), |ui| {
                            ui.set_width(600.0);
                            ui.spacing_mut().item_spacing.y = 6.0;
                            let mut action = None;
                            choose_ui(ui, th, &mut choice, false, &mut action);
                        });
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        }
    }

    #[test]
    fn groessen_und_ordnernamen() {
        assert_eq!(size_label(33_336_000), "31,8 MB");
        assert_eq!(size_label(10_792), "10 kB");
        assert_eq!(folder_label("01_Physik2", ""), "01_Physik2");
        assert_eq!(
            folder_label("01_Physik2", "Studium/PHY"),
            "01_Physik2 › Studium › PHY"
        );
        assert_eq!(
            common_folder(&["S/E", "S/E/Labor", "S/E/Theorie", "S/E/Labor"]),
            (
                "S/E".to_string(),
                vec!["Labor".to_string(), "Theorie".to_string()]
            )
        );
    }

    #[test]
    fn auswahl_bestimmt_ordner_und_papierkorb() {
        let section = |dirs: &[&str], name: &str, recycle: bool| SectionPick {
            dirs: dirs.iter().map(|d| (*d).into()).collect(),
            name: name.into(),
            path: Some(PathBuf::from(format!("/x/{}/{name}.one", dirs.join("/")))),
            bytes: None,
            size: 1,
            on: !recycle,
            recycle,
        };
        let mut choice = Choice::new("Studium".into(), Kind::OneNote);
        choice.add(vec![SourcePick {
            name: "Physik2".into(),
            folder: true,
            sections: vec![
                section(&[], "Vorbereitung", false),
                section(&["Theorie"], "01", false),
                section(&[onenote::RECYCLE_BIN], "Alt", true),
            ],
        }]);
        let folders: Vec<String> = choice
            .chosen()
            .map(|(src, s)| choice.folder_for(src, s))
            .collect();
        assert_eq!(folders, ["Studium/Physik2", "Studium/Physik2/Theorie"]);
        choice.structure = Structure::Flat;
        choice.new_folder = "PHY 2".into();
        let (src, s) = choice.chosen().nth(1).unwrap();
        assert_eq!(choice.folder_for(src, s), "Studium/PHY 2");
        choice.recycle = true;
        assert_eq!(
            choice.chosen().count(),
            2,
            "Papierkorb bleibt abgewählt, bis man ihn anhakt"
        );
        // A folder named like the subject is not created again.
        choice.structure = Structure::Keep;
        choice.new_folder.clear();
        choice.target.clear();
        choice.places[0].name = "Physik2".into();
        let (src, s) = choice.chosen().nth(1).unwrap();
        assert_eq!(choice.folder_for(src, s), "Theorie");
        // As files into the subject folder: real subfolders below it; the Kritzel folder does not count then.
        choice.places[0].name = "Bibliothek".into();
        choice.target = "Studium".into();
        choice.store = Store::Files;
        choice.files_dir = Some(PathBuf::from("/fach/01_Physik2"));
        choice.new_folder = "Import".into();
        let (src, s) = choice.chosen().nth(1).unwrap();
        assert_eq!(
            choice.files_target(src, s),
            Some(PathBuf::from("/fach/01_Physik2/Import/Physik2/Theorie"))
        );
        choice.store = Store::Library;
        // Not the same file twice.
        choice.add(vec![SourcePick {
            name: "Einzelne Abschnitte".into(),
            folder: false,
            sections: vec![section(&[], "Vorbereitung", false)],
        }]);
        assert_eq!(choice.sources.len(), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ordner_wird_mit_gruppen_durchsucht() {
        let dir = std::env::temp_dir().join(format!("kritzel-onenote-scan-{}", now_ms()));
        std::fs::create_dir_all(dir.join("Theorie")).unwrap();
        std::fs::create_dir_all(dir.join(onenote::RECYCLE_BIN)).unwrap();
        for f in [
            "Theorie/10.one",
            "Theorie/2.one",
            "A.one",
            "Notizbuch öffnen.onetoc2",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        std::fs::write(dir.join(onenote::RECYCLE_BIN).join("Weg.one"), b"x").unwrap();
        let src = scan_folder(&dir, Kind::OneNote);
        let names: Vec<String> = src
            .sections
            .iter()
            .map(|s| {
                format!(
                    "{}{}{}",
                    s.dirs.join("/"),
                    if s.dirs.is_empty() { "" } else { "/" },
                    s.name
                )
            })
            .collect();
        assert_eq!(
            names,
            ["A", "OneNote_RecycleBin/Weg", "Theorie/2", "Theorie/10"]
        );
        assert!(src.sections[1].recycle && !src.sections[1].on);
        // `.onetoc2` stands for the whole folder.
        let (kind, from_toc) = sources_from_paths(vec![dir.join("Notizbuch öffnen.onetoc2")], None);
        assert_eq!(kind, Kind::OneNote);
        assert_eq!(from_toc.len(), 1);
        assert!(from_toc[0].folder);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Goodnotes folder export: nested folders with `.goodnotes` files and the `.goodnotesmeta` file Goodnotes
    /// writes. A dropped folder is recognized as Goodnotes by its content; each notebook keeps its folder.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn goodnotes_folders_keep_their_structure() {
        let dir = std::env::temp_dir().join(format!("kritzel-goodnotes-scan-{}", now_ms()));
        std::fs::create_dir_all(dir.join("Kurs/Kapitel 1/Woche 2")).unwrap();
        for f in [
            "Kurs/Kapitel 1/Woche 2/Folien.goodnotes",
            "Kurs/Kapitel 1/Zusammenfassung.goodnotes",
            "Kurs/Kapitel 1/Folien.pdf",
            ".goodnotesmeta",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let (kind, sources) = sources_from_paths(vec![dir.clone()], None);
        assert_eq!(kind, Kind::Goodnotes);
        assert_eq!(sources.len(), 1);
        let names: Vec<String> = sources[0]
            .sections
            .iter()
            .map(|s| format!("{}/{}", s.dirs.join("/"), s.name))
            .collect();
        assert_eq!(
            names,
            [
                "Kurs/Kapitel 1/Zusammenfassung",
                "Kurs/Kapitel 1/Woche 2/Folien"
            ]
        );
        // Kept structure: the dropped folder and the Goodnotes folders become Kritzel folders under the target.
        let mut choice = Choice::new("Studium".into(), Kind::Goodnotes);
        choice.add(sources);
        let folders: Vec<String> = choice
            .chosen()
            .map(|(src, s)| choice.folder_for(src, s))
            .collect();
        let root = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(
            folders,
            [
                format!("Studium/{root}/Kurs/Kapitel 1"),
                format!("Studium/{root}/Kurs/Kapitel 1/Woche 2")
            ]
        );
        // The same folder as a PDF folder: only the PDF, the Goodnotes files are left alone, and vice versa.
        let (kind, pdfs) = sources_from_paths(vec![dir.clone()], Some(Kind::Pdf));
        assert_eq!(kind, Kind::Pdf);
        let names: Vec<&str> = pdfs[0].sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Folien"]);
        assert_eq!(pdfs[0].sections[0].dirs, ["Kurs", "Kapitel 1"]);
        // A dropped folder never turns into a PDF import by itself (PDFs dropped into the library open as before).
        assert_eq!(Kind::of("Skript.pdf"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
