//! Library, 1:1 after the legacy Android app (`LibraryScreen.kt`: `LibraryScreen`, `FolderCard`, `DocCard`; reference:
//! Android screenshot catalog). Data and rules (conflict copies, trash, folder colors) come from `kritzel-core`.

use crate::icons::Icons;
use crate::new_menu::{self, New, NewMenu};
use crate::theme::AppMenu;
use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2,
    vec2,
};
use kritzel_core::folders;
use kritzel_core::library::{FileEntry, LibraryInfo, conflict_kinds, dedupe, parse_library};
use kritzel_core::library_sort::SortOrder;
use kritzel_core::markdown_files;
use kritzel_core::model::DocMeta;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
#[path = "library_text_search.rs"]
mod text_search;

pub const QUICK_FOLDER: &str = "Schnelle Notizen";
#[path = "library_select.rs"]
mod select;
const RECENT_MAX: usize = 12;
/// Green of "Neu von anderen" (as the new marks of the change view).
const INCOMING: Color32 = Color32::from_rgb(0x1F, 0xA2, 0x5E);
/// Grid like `GridCells.Adaptive(190.dp)` with a 24 dp margin and 20 dp spacing.
const CELL_MIN: f32 = 190.0;
const PAD: f32 = 24.0;
const GAP: f32 = 20.0;
/// Card: 12 dp margin, preview 222 dp, title and date below.
const CARD_H: f32 = 300.0;
const THUMB_H: f32 = 222.0;
const COVER_INSET: f32 = 12.0;
/// 1 = synced, 2 = waiting for sync (no entry, or changed locally after the sync).
fn sync_status(sync: &kritzel_core::sync_state::SyncState, meta: &DocMeta) -> u8 {
    match sync.docs.get(&meta.id) {
        Some(info) if info.kritzel_id.is_some() && info.synced_local_modified >= meta.modified => 1,
        _ => 2,
    }
}

/// Card for an on-demand file: title from the file name, date from the file, without pages (nothing read).
#[cfg(not(target_arch = "wasm32"))]
fn placeholder_entry(path: PathBuf, name: &str) -> Entry {
    let modified = std::fs::symlink_metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    let title = name
        .trim_end_matches(kritzel_core::nextcloud_client::PLACEHOLDER_SUFFIX)
        .trim_end_matches(".kritzel");
    let title = markdown_files::title(title).to_owned();
    Entry {
        path,
        meta: DocMeta {
            id: format!("abruf:{name}"),
            title,
            folder: String::new(),
            created: modified,
            modified,
            sources: vec![],
            pages: vec![],
            extra: Default::default(),
        },
        copies: vec![],
        placeholder: true,
    }
}

/// Extra height for the folder row below the date.
const FOLDER_LINE: f32 = 14.0;
/// Cards in "Zuletzt geöffnet" (recently opened): 176 dp wide.
const RECENT_W: f32 = 176.0;

/// Size of the notebook cards (setting `libraryCardSize`); `Large` is the size of the legacy Android cards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CardSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn parse(key: &str) -> Self {
        match key {
            "small" => Self::Small,
            "large" => Self::Large,
            _ => Self::Medium,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Klein",
            Self::Medium => "Mittel",
            Self::Large => "Gross",
        }
    }

    /// Narrowest card: the grid fills the width with as many cards as fit.
    fn cell_min(self) -> f32 {
        match self {
            Self::Small => 140.0,
            Self::Medium => 165.0,
            Self::Large => CELL_MIN,
        }
    }

    /// Preview height of a card with the same size for all.
    fn thumb_h(self) -> f32 {
        match self {
            Self::Small => 150.0,
            Self::Medium => 186.0,
            Self::Large => THUMB_H,
        }
    }

    /// Card height without the folder row: the preview and the title and date below it.
    fn card_h(self) -> f32 {
        CARD_H - THUMB_H + self.thumb_h()
    }

    /// Width of a card in the "Zuletzt" (recent) row.
    fn recent_w(self) -> f32 {
        (RECENT_W * self.cell_min() / CELL_MIN).round()
    }
}

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub meta: DocMeta,
    /// Further files with the same notebook ID (OneDrive conflict copies).
    pub copies: Vec<String>,
    /// On-demand file of the Nextcloud client: lives only in the cloud, header and preview are not read (reading would
    /// download it within the frame). Tapping downloads it in the background.
    pub placeholder: bool,
}

/// Nextcloud client in the library: status per notebook (socket thread) and on-demand files.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct ClientView {
    watch: crate::nextcloud_client_host::ClientWatch,
    /// Copy of the thread's table, only refetched when it changed.
    states: HashMap<String, kritzel_core::nextcloud_client::ClientStatus>,
    seen: u64,
    /// After loading: restart watching in the next frame (that is where the context for repainting is).
    due: bool,
    /// Ongoing download of an on-demand file.
    hydrating: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    /// Checksum of the last watched file list: same list, no new connection.
    watched: u64,
}

/// One subject/storage location shown as a folder on the library start page when multiple locations exist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubjectItem {
    /// `None` = default Kritzel folder (`cfg.root`), `Some(id)` = linked subject location.
    pub id: Option<String>,
    pub name: String,
    /// Subtitle in compact view or tooltip (e.g. Nextcloud folder or local parent folder).
    pub detail: String,
    /// Data directory counted in the background for the folder badge (`None` if unreachable).
    pub data_dir: Option<PathBuf>,
    /// Synced Nextcloud storage location.
    pub nextcloud: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Chip {
    All,
    Fav,
    Quick,
}

pub enum Action {
    Open(PathBuf),
    /// Switch to a subject/storage location from the start-page subject folder overview.
    SelectLocation(Option<String>),
    /// The cloud icon: open the OneDrive window.
    OneDrive,
    /// Rename a notebook, move it into a folder, move it to the trash or restore it.
    Rename(PathBuf, String),
    Move(PathBuf, String),
    /// Rename a folder (path, new name), move it (path, new parent folder) or delete it.
    FolderRename(String, String),
    FolderMove(String, String),
    FolderDelete(String),
    /// Mark a folder as favorite or archived.
    FolderFlag(String, kritzel_core::library::FolderFlag, bool),
    /// Base color (-1 = like the parent folder) and accent level (-1 = automatic).
    FolderColor(String, i64, i64),
    Trash(String, bool),
    /// Delete permanently from the trash: one notebook (ID) or, without one, the whole trash.
    Purge(Option<String>),
    /// Create an empty solution notebook for a task (Android "Aufgaben lösen", solve tasks).
    Solve(PathBuf),
    /// Create a corrected copy of a solved notebook (Android "Korrigieren", correct).
    Correct(PathBuf),
    /// Append a quick note (path) to the end of a notebook (path); the note then goes to the trash.
    AppendQuick(PathBuf, PathBuf),
    /// Resolve a conflict copy (choice, path of the copy, ID of the copy).
    Conflict(ConflictChoice, PathBuf, String),
    /// Mark a notebook as favorite or remove the mark.
    Favorite(PathBuf, bool),
    /// Create a copy of the notebook ("<Titel> (Kopie)").
    Duplicate(PathBuf),
    /// "Frühere Fassungen …": the Git history of a notebook or note.
    GitHistory(PathBuf),
    /// "Neu von anderen": show what the last Git syncs brought into this file.
    GitIncoming(PathBuf),
    /// Save a notebook as a `.kritzel` file ("Save as", exchange with the legacy Android app, PC and other tablets).
    ExportArchive(PathBuf),
    /// Bulk action on the selection (Android selection bar).
    Selection(SelectionAction),
    /// Create, open or import something in the current level (menu "Neu").
    New(New),
    PickRoot,
    Locations,
    Refresh,
    Settings,
    /// The logo in the title bar: back to the library's top level.
    Home,
    /// Another order was chosen in the sort menu (the app stores it in the settings).
    Sort(SortOrder),
    /// Library shown as a list (`true`) or as cards of this size (button beside the sort order).
    View(bool, CardSize),
}

/// Answer to "conflict copy" as in the Android library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    /// "Diese Fassung behalten" (keep this version): the copy replaces the original, whose old version goes to the
    /// trash.
    KeepCopy,
    /// "Original behalten" (keep original): the copy goes to the trash.
    DropCopy,
    /// "Beide behalten" (keep both): only the mark is removed.
    KeepBoth,
    /// "Zusammenführen" (merge): everything from the copy joins the original, the copy goes to the trash.
    Merge,
    /// "Im Heft vergleichen …" (desktop): the change view of the copy against the original (`versions_ui.rs`).
    Compare,
}

/// What the selection bar does with the selected notebooks (paths) and folders.
pub enum SelectionAction {
    Favorite(Vec<PathBuf>, Vec<String>, bool),
    Duplicate(Vec<PathBuf>),
    Move(Vec<PathBuf>, String),
    Trash(Vec<String>),
    Archive(Vec<String>, bool),
    /// Merge notebooks in order of creation into a new one (title).
    Merge(Vec<PathBuf>, String),
}

#[derive(Clone)]
struct ScanOutput {
    entries: Vec<Entry>,
    trashed: Vec<Entry>,
    info: LibraryInfo,
    colors: folders::Entries,
    notes: markdown_files::Index,
    trash_since: HashMap<String, i64>,
    unreadable: Vec<String>,
}

type NoteThumbResult = (String, Vec<kritzel_core::markdown::PreviewLine>);

pub struct Library {
    #[cfg(not(target_arch = "wasm32"))]
    release_update: crate::release_update::Update,
    directory: Option<PathBuf>,
    location: Option<String>,
    /// All linked subjects/locations (plus default folder if set). Empty or len <= 1 keeps the single-folder view.
    subjects: Vec<SubjectItem>,
    active_subject: Option<String>,
    /// Start-page overview listing all subjects as folders (only active when `subjects.len() > 1`).
    in_subjects: bool,
    /// Background-counted `.kritzel` files per subject ID (never blocks the UI thread).
    subject_counts: HashMap<Option<String>, usize>,
    #[cfg(not(target_arch = "wasm32"))]
    subject_counts_rx: Option<std::sync::mpsc::Receiver<HashMap<Option<String>, usize>>>,
    entries: Vec<Entry>,
    /// Precomputed IDs with conflict badges (recomputed on scan/add instead of per card per frame).
    conflict_ids: BTreeSet<String>,
    pub(super) navigation_revision: u64,
    trashed: Vec<Entry>,
    info: LibraryInfo,
    colors: folders::Entries,
    /// Generation counter for background directory scans so stale results are ignored.
    scan_gen: u64,
    /// A background directory scan is currently running for `directory`.
    scanning: bool,
    #[cfg(not(target_arch = "wasm32"))]
    scan_rx: Option<std::sync::mpsc::Receiver<(u64, PathBuf, ScanOutput)>>,
    /// Per-directory metadata cache so switching back to a visited subject is instant while refreshing in background.
    scan_cache: HashMap<PathBuf, ScanOutput>,
    chip: Chip,
    folder: String,
    in_archive: bool,
    in_trash: bool,
    /// The "empty trash" confirmation is open.
    confirm_purge: bool,
    query: String,
    search_open: bool,
    /// The search was just opened: its field takes the keyboard focus in the next frame.
    search_focus: bool,
    /// Background notebook card previews (reads ZIP/PDF/images off the UI thread and caches strokes on GPU).
    previews: crate::card_preview::Previews,
    /// Folders, marks and trash of the Markdown notes (`_markdown.json`).
    notes: markdown_files::Index,
    /// Beginning of each note shown as a card (loaded asynchronously off the UI thread).
    note_thumbs: HashMap<String, Vec<kritzel_core::markdown::PreviewLine>>,
    note_pending: HashSet<String>,
    note_tx: std::sync::mpsc::Sender<NoteThumbResult>,
    note_rx: std::sync::mpsc::Receiver<NoteThumbResult>,
    /// State of the cloud icon (OneDrive sign-in).
    #[cfg(not(target_arch = "wasm32"))]
    cloud: crate::onedrive_ui::CloudState,
    /// Connected provider (`None`: none).
    #[cfg(not(target_arch = "wasm32"))]
    cloud_name: Option<&'static str>,
    #[cfg(not(target_arch = "wasm32"))]
    client: ClientView,
    /// State of each file in a Git storage location (`git_ablage`), by absolute path; empty without Git.
    git_states: std::collections::HashMap<PathBuf, kritzel_core::git_store::GitState>,
    /// "Neu von anderen": files the last Git syncs brought from others, with this device's commit before the first
    /// of them and when it came (until the change view showed them or the mark was dismissed).
    git_incoming: std::collections::HashMap<PathBuf, (String, i64)>,
    /// OneDrive sync status per notebook (`None`: not connected), for the clouds on cards and the header bar.
    sync: Option<std::sync::Arc<kritzel_core::sync_state::SyncState>>,
    /// Notebooks this device has opened (ID → ms), for "Zuletzt geöffnet" (recently opened) (`recent.json`).
    opened_local: HashMap<String, i64>,
    /// Unreadable files already reported in this session (reported only once per file).
    reported_unreadable: BTreeSet<String>,
    /// Running OneDrive sync: (done, total, paused), for the bar next to the cloud.
    sync_status: Option<(usize, usize, bool)>,
    /// The last sync failed on the connection: cloud with two bars as in the legacy Android app.
    cloud_offline: bool,
    /// Since when each notebook has been in the trash (ID → ms, `trash_since.json` next to the configuration), for the
    /// remaining time on the cards in the trash.
    trash_since: HashMap<String, i64>,
    /// Text search across all notebooks (typed text, comments, PDF text).
    #[cfg(not(target_arch = "wasm32"))]
    text_search: Option<text_search::TextSearch>,
    /// Name field in the card menu: notebook ID (for folders `ordner:<Pfad>`) and text.
    rename: Option<(String, String)>,
    /// "Delete folder?" confirmation for this path.
    confirm_delete: Option<String>,
    /// Opened stack (task sheet with its solution notebooks): all notebooks selectable side by side.
    stack_popup: Option<Vec<Entry>>,
    /// Dialog for a selection bar action (tablet only).
    sel_dialog: Option<select::SelDialog>,
    /// Further actions emitted in the next frames (e.g. color for several folders).
    queued: Vec<Action>,
    /// Setting `stackNotebookFront`: solution notebooks are at the front of the stack (the app sets it before each
    /// frame).
    pub stack_front: bool,
    /// Folder palette (setting `folderPalette`, user wish 2026-12-10): colors the stored base colors 0–7 are shown
    /// in; `None` = the built-in ones. Kept current by `sync_folder_palette`.
    pub(crate) folder_palette: Option<Vec<u32>>,
    /// What `folder_palette` was built from (choice, custom palettes), to rebuild it only on a change.
    folder_palette_index: Option<i32>,
    folder_palette_source: (Vec<kritzel_core::palette::CustomPalette>, Vec<i64>),
    /// Selected notebooks (paths) and folders; non-empty = selection mode as in Android.
    selected: BTreeSet<PathBuf>,
    selected_folders: BTreeSet<String>,
    /// Open "Hefte zusammenfügen" (merge notebooks) dialog with title.
    merge_title: Option<String>,
    pub status: String,
    /// Preview in document format instead of equally sized cards (setting `libraryPreview`).
    pub preview_format: bool,
    /// Size of the notebook cards (setting `libraryCardSize`).
    pub card_size: CardSize,
    /// The start page shows the row "Zuletzt geöffnet" at the top (setting `libraryShowRecent`).
    pub show_recent: bool,
    /// The plain "new notebook" is an endless one (setting), marked in the menu "Neu".
    pub new_endless: bool,
    /// Kritzel draws the window frame and nothing else needs its title bar: the library's header is the title bar
    /// (the app sets it before each frame).
    pub own_frame: bool,
    /// Order of notebooks and folders (setting `librarySort`).
    pub sort: SortOrder,
    /// Custom tab order and pinned tabs from the Ribbon view (used by `SortKey::Tabs`).
    tab_order: Vec<String>,
    pinned_tabs: Vec<String>,
}

/// Date in the UI language (`03.11.2025`, `3 Nov 2025`).
pub(crate) fn date_shown(ms: i64) -> String {
    kritzel_core::locale::date(ms)
}

fn parts(f: &str) -> Vec<&str> {
    f.split('/').filter(|s| !s.is_empty()).collect()
}

/// Notebook as a tab of the OneNote view.
pub struct TabEntry {
    pub path: PathBuf,
    pub id: String,
    pub title: String,
    /// Custom tab color from `doc.json`, otherwise automatic.
    pub color: Option<u32>,
    pub placeholder: bool,
}

/// Folder as a tab group of the OneNote view.
pub struct TabGroup {
    pub folder: String,
    pub name: String,
    pub color: Color32,
}

impl Library {
    /// Tests and screenshots: open the search field of the library.
    #[cfg(test)]
    pub(crate) fn open_search(&mut self, query: &str) {
        self.search_open = true;
        self.search_focus = true;
        self.query = query.to_owned();
    }

    /// Notebooks and subfolders of one level for the tabs: notebooks by creation date, folders alphabetically.
    /// Archived folders stay out, quick notes appear only in their own folder.
    pub fn tab_model(&self, folder: &str) -> (Vec<TabEntry>, Vec<TabGroup>) {
        let mut docs: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.meta.folder == folder && !self.is_arch(&e.meta.folder))
            .collect();
        docs.sort_by(|a, b| {
            (a.meta.created, a.meta.title.to_lowercase())
                .cmp(&(b.meta.created, b.meta.title.to_lowercase()))
        });
        let tabs = docs
            .into_iter()
            .map(|e| TabEntry {
                path: e.path.clone(),
                id: e.meta.id.clone(),
                title: e.meta.title.clone(),
                color: kritzel_core::library::tab_color(&e.meta),
                placeholder: e.placeholder,
            })
            .collect();
        let pool: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| !self.is_arch(&e.meta.folder))
            .collect();
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let depth = parts(folder).len() + 1;
        let mut groups: Vec<TabGroup> = self
            .counts(&pool, false)
            .into_keys()
            .filter(|k| {
                k.starts_with(&prefix) && parts(k).len() == depth && k.as_str() != QUICK_FOLDER
            })
            .map(|k| TabGroup {
                name: parts(&k)
                    .last()
                    .map_or_else(String::new, |n| (*n).to_string()),
                color: self.folder_rgb(&k),
                folder: k,
            })
            .collect();
        groups.sort_by(|a, b| a.name.encode_utf16().cmp(b.name.encode_utf16())); // like the legacy Android app
        (tabs, groups)
    }

    pub(super) fn has_quick_notes(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.meta.folder == QUICK_FOLDER)
    }

    /// All folders of the storage location (without archive and quick notes), alphabetically, for "In Gruppe
    /// verschieben" (move to group).
    pub fn all_folders(&self) -> Vec<String> {
        let pool: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| !self.is_arch(&e.meta.folder))
            .collect();
        let mut folders: Vec<String> = self
            .counts(&pool, false)
            .into_keys()
            .filter(|k| k.as_str() != QUICK_FOLDER)
            .collect();
        folders.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16())); // like the legacy Android app (sortedSet)
        folders
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn location_name(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// Folders with the colors the library shows them in, for the cards of "Daneben öffnen". Archive and quick notes
    /// stay out like in the home view's folder tiles (user report 2026-12-15); their notebooks are found by search.
    pub fn folder_colors(&self) -> Vec<(String, Color32)> {
        self.all_folders()
            .into_iter()
            .map(|folder| {
                let color = self.folder_rgb(&folder);
                (folder, color)
            })
            .collect()
    }

    pub fn split_candidates(&self, exclude: &str) -> Vec<Entry> {
        let mut docs: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.meta.id != exclude && !markdown_files::is_note(&e.meta.id))
            .cloned()
            .collect();
        docs.sort_by_key(|e| std::cmp::Reverse(self.used(&e.meta)));
        docs
    }
    /// Recently opened notebooks, newest first. Counts what the legacy Android app recorded in the notebook (`opened`)
    /// and what this device opened itself (`recent.json`).
    fn recent_entries(&self) -> Vec<Entry> {
        let mut recent: Vec<Entry> = self
            .visible()
            .into_iter()
            .filter(|e| {
                e.meta
                    .extra
                    .get("opened")
                    .and_then(|v| v.as_i64())
                    .is_some()
                    || self.opened_local.contains_key(&e.meta.id)
            })
            .cloned()
            .collect();
        recent.sort_by_key(|e| std::cmp::Reverse(self.used(&e.meta)));
        recent.truncate(RECENT_MAX);
        recent
    }

    fn used(&self, meta: &DocMeta) -> i64 {
        used_at(meta).max(self.opened_local.get(&meta.id).copied().unwrap_or(0))
    }

    /// This device just opened the notebook: record it in "Zuletzt geöffnet" (recently opened). Only in `recent.json`
    /// next to the configuration (not in the notebook): no rewrite of the notebook on open, no new change state for
    /// sync. Written in the background.
    pub fn mark_opened(&mut self, id: &str) {
        self.opened_local.insert(id.to_owned(), now_ms());
        if self.opened_local.len() > 300 {
            let mut all: Vec<(String, i64)> = self.opened_local.drain().collect();
            all.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
            all.truncate(200);
            self.opened_local = all.into_iter().collect();
        }
        #[cfg(target_os = "android")]
        self.write_widget_snapshot();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(file) = recent_file() {
            let text = serde_json::to_string(&self.opened_local).unwrap_or_default();
            crate::host::spawn_job(move || {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let tmp = file.with_extension("json.tmp");
                if std::fs::write(&tmp, text).is_ok() {
                    let _ = std::fs::rename(&tmp, &file);
                }
            });
        }
    }

    /// Updates the Ribbon tab order and pinned tab IDs used by `SortKey::Tabs` (allocates only on change).
    pub fn set_tab_order(&mut self, order: &[String], pinned: &[String]) {
        if self.tab_order != order {
            self.tab_order.clear();
            self.tab_order.extend_from_slice(order);
        }
        if self.pinned_tabs != pinned {
            self.pinned_tabs.clear();
            self.pinned_tabs.extend_from_slice(pinned);
        }
    }

    /// Most recently opened non-placeholder, non-archived notebook or note in the current storage location.
    pub fn most_recent_openable(&self) -> Option<Entry> {
        let mut recent: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| {
                !e.placeholder
                    && !self.is_arch(&e.meta.folder)
                    && (e
                        .meta
                        .extra
                        .get("opened")
                        .and_then(|v| v.as_i64())
                        .is_some()
                        || self.opened_local.contains_key(&e.meta.id))
            })
            .collect();
        recent.sort_by_key(|e| std::cmp::Reverse(self.used(&e.meta)));
        recent.into_iter().next().cloned()
    }

    /// First openable (non-placeholder, non-archived) notebook or note in Ribbon tab order (root level first, then
    /// subfolders alphabetically). Used as fallback when switching to a subject whose notebooks were never opened.
    pub fn first_openable_in_tab_order(
        &self,
        tab_order: &[String],
        pinned_tabs: &[String],
    ) -> Option<Entry> {
        let mut folders = vec![String::new()];
        folders.extend(self.all_folders());
        let tabs_order = SortOrder {
            key: kritzel_core::library_sort::SortKey::Tabs,
            ascending: true,
        };
        for folder in folders {
            let mut docs: Vec<Entry> = self
                .entries
                .iter()
                .filter(|e| {
                    !e.placeholder && e.meta.folder == folder && !self.is_arch(&e.meta.folder)
                })
                .cloned()
                .collect();
            if docs.is_empty() {
                continue;
            }
            kritzel_core::library_sort::sort_notebooks_with_tabs(
                &mut docs,
                tabs_order,
                tab_order,
                pinned_tabs,
                |e| (&e.meta, !e.placeholder),
            );
            if let Some(first) = docs.into_iter().next() {
                return Some(first);
            }
        }
        None
    }

    pub fn new() -> Self {
        let (note_tx, note_rx) = std::sync::mpsc::channel();
        Library {
            #[cfg(not(target_arch = "wasm32"))]
            release_update: Default::default(),
            directory: None,
            location: None,
            subjects: Vec::new(),
            active_subject: None,
            in_subjects: false,
            subject_counts: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            subject_counts_rx: None,
            entries: vec![],
            conflict_ids: BTreeSet::new(),
            navigation_revision: 0,
            trashed: vec![],
            info: LibraryInfo::default(),
            colors: Default::default(),
            scan_gen: 0,
            scanning: false,
            #[cfg(not(target_arch = "wasm32"))]
            scan_rx: None,
            scan_cache: HashMap::new(),
            chip: Chip::All,
            folder: String::new(),
            in_archive: false,
            in_trash: false,
            confirm_purge: false,
            query: String::new(),
            search_open: false,
            search_focus: false,
            previews: crate::card_preview::Previews::with_workers(2),
            notes: Default::default(),
            note_thumbs: HashMap::new(),
            note_pending: HashSet::new(),
            note_tx,
            note_rx,
            #[cfg(not(target_arch = "wasm32"))]
            cloud: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            cloud_name: None,
            #[cfg(not(target_arch = "wasm32"))]
            client: ClientView::default(),
            git_states: Default::default(),
            git_incoming: Default::default(),
            sync: None,
            opened_local: load_recent(),
            sync_status: None,
            reported_unreadable: BTreeSet::new(),
            cloud_offline: false,
            trash_since: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            text_search: None,
            rename: None,
            confirm_delete: None,
            stack_popup: None,
            sel_dialog: None,
            queued: Vec::new(),
            stack_front: true,
            folder_palette: None,
            folder_palette_index: None,
            folder_palette_source: Default::default(),
            selected: BTreeSet::new(),
            selected_folders: BTreeSet::new(),
            merge_title: None,
            status: String::new(),
            preview_format: false,
            card_size: CardSize::Medium,
            show_recent: true,
            new_endless: false,
            own_frame: false,
            sort: SortOrder::default(),
            tab_order: Vec::new(),
            pinned_tabs: Vec::new(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_cloud(&mut self, state: crate::onedrive_ui::CloudState) {
        self.cloud = state;
    }

    /// Nextcloud client: start watching after loading, take over changed states, finish downloads.
    /// Cheap per frame: compare two counters, copy the table only on change.
    #[cfg(not(target_arch = "wasm32"))]
    fn client_tick(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.client.due) {
            let files: Vec<PathBuf> = self
                .entries
                .iter()
                .chain(self.trashed.iter())
                .map(|e| e.path.clone())
                .collect();
            let sum = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                files.hash(&mut h);
                h.finish()
            };
            // Same notebooks as last time (e.g. after closing a notebook): watching is already running.
            if sum != self.client.watched {
                self.client.watched = sum;
                self.client.watch.watch(ctx, files);
            }
        }
        let version = self.client.watch.version();
        if version != self.client.seen {
            self.client.seen = version;
            self.client.states = self.client.watch.snapshot();
        }
        let done = match &self.client.hydrating {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(String::new())),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        if let Some(result) = done {
            self.client.hydrating = None;
            match result {
                Ok(_) => self.scan(),
                Err(error) => self.status = error,
            }
        }
    }

    /// State of a notebook according to the Nextcloud client (`None`: no client or unknown).
    #[cfg(not(target_arch = "wasm32"))]
    fn client_state(
        &self,
        path: &std::path::Path,
    ) -> Option<kritzel_core::nextcloud_client::ClientStatus> {
        if self.client.states.is_empty() {
            return None;
        }
        self.client
            .states
            .get(&crate::nextcloud_client_host::state_key(path))
            .copied()
            .filter(|s| s.state != kritzel_core::nextcloud_client::FileState::None)
    }

    /// Have an on-demand file downloaded in the background; the library then reloads.
    #[cfg(not(target_arch = "wasm32"))]
    fn start_hydrate(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.client.hydrating.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::nextcloud_client_host::hydrate(&path));
            ctx.request_repaint();
        });
        self.client.hydrating = Some(rx);
        self.status = "Wird aus der Nextcloud geladen …".into();
    }

    /// Take over conflict files of the Nextcloud client ("… (conflicted copy …).kritzel", same notebook ID as the
    /// original) as Kritzel conflict copies: own ID, title "… (Konflikt …)", reference to the original. They are then
    /// resolved like any conflict copy (keep this version, the original or both). Nothing is lost: the file only gets
    /// a new name and header, and the client syncs it afterwards by itself.
    #[cfg(not(target_arch = "wasm32"))]
    fn adopt_client_conflicts(&mut self, original_id: &str, files: Vec<PathBuf>) {
        let mut errors = Vec::new();
        for path in files {
            let result = (|| -> Result<(), String> {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let mut file =
                    kritzel_core::archive::KritzelFile::read(&bytes).map_err(|e| e.to_string())?;
                let dir = path.parent().ok_or("Ordner fehlt")?;
                let mut now = now_ms();
                while self.entries.iter().any(|e| e.meta.id == format!("{now:x}"))
                    || dir.join(format!("{now:x}.kritzel")).exists()
                {
                    now += 1;
                }
                let new_id = format!("{now:x}");
                // In the Kritzel folder files are named by their ID, in subject storage locations by their title.
                let by_id = self.entries.iter().any(|e| {
                    e.meta.id == original_id
                        && e.path
                            .file_name()
                            .is_some_and(|n| n == format!("{original_id}.kritzel").as_str())
                });
                file.meta.id = new_id.clone();
                file.meta.title = format!(
                    "{} (Konflikt {})",
                    file.meta.title,
                    crate::onedrive_host::local_label(now)
                );
                file.meta.modified = now;
                file.meta.extra.insert(
                    "conflict".into(),
                    serde_json::json!({
                        "of": original_id,
                        "at": now,
                        "reason": "Konfliktdatei des Nextcloud-Clients: beide Geräte hatten das Heft geändert.",
                    }),
                );
                let name = if by_id {
                    format!("{new_id}.kritzel")
                } else {
                    crate::notebook_tabs::free_notebook_name(dir, &file.meta.title, None)
                };
                kritzel_core::storage::save_archive(&file, &dir.join(name))
                    .map_err(|e| e.to_string())?;
                std::fs::remove_file(&path).map_err(|e| e.to_string())
            })();
            if let Err(error) = result {
                errors.push(format!("{}: {error}", path.display()));
            }
        }
        self.scan();
        if !errors.is_empty() {
            self.status = format!("Konfliktdatei nicht übernommen: {}", errors.join("; "));
        }
    }

    /// For the settings: the connected cloud provider, `None` when no provider is connected (always in the browser,
    /// which has no cloud sync).
    pub fn cloud_provider(&self) -> Option<&'static str> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            (self.cloud != crate::onedrive_ui::CloudState::Off)
                .then_some(self.cloud_name.unwrap_or("OneDrive"))
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// Name of the connected provider (OneDrive, Nextcloud) for the hints at the cloud.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_cloud_name(&mut self, name: Option<&'static str>) {
        self.cloud_name = name;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_cloud_offline(&mut self, offline: bool) {
        self.cloud_offline = offline;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_sync_status(&mut self, status: Option<(usize, usize, bool)>) {
        self.sync_status = status;
    }

    /// A notebook just arrived in the storage location (sync): add it to the list without reloading everything.
    /// Notebooks in the trash land there. If the ID already exists, the entry is replaced.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn add_file(&mut self, path: &std::path::Path) {
        let Ok(meta) = crate::host::read_notebook_meta(path) else {
            return;
        };
        let id = meta.id.clone();
        let entry = Entry {
            path: path.to_path_buf(),
            meta,
            copies: vec![],
            placeholder: false,
        };
        self.previews.invalidate(&id);
        let list = if self.info.trashed.contains(&id) {
            &mut self.trashed
        } else {
            &mut self.entries
        };
        match list.iter_mut().find(|e| e.meta.id == id) {
            Some(existing) => {
                existing.path = entry.path;
                existing.meta = entry.meta;
            }
            None => list.push(entry),
        }
        self.recompute_conflicts();
        if let Some(dir) = &self.directory {
            self.scan_cache.remove(dir);
        }
    }

    /// Marks `paths` as "Neu von anderen" since commit `before`. A file already marked keeps its earlier commit, so
    /// the view shows everything new since it was last looked at.
    pub fn add_git_incoming(&mut self, paths: Vec<PathBuf>, before: &str, time: i64) {
        for path in paths {
            self.git_incoming
                .entry(path)
                .and_modify(|(_, at)| *at = time)
                .or_insert_with(|| (before.to_string(), time));
        }
    }

    pub fn has_git_incoming(&self, path: &std::path::Path) -> bool {
        self.git_incoming.contains_key(path)
    }

    /// The mark of `path` (commit before, when), removed: it was looked at or dismissed.
    pub fn take_git_incoming(&mut self, path: &std::path::Path) -> Option<(String, i64)> {
        self.git_incoming.remove(path)
    }

    /// States of the files of a Git storage location after its sync.
    pub fn set_git_states(
        &mut self,
        states: std::collections::HashMap<PathBuf, kritzel_core::git_store::GitState>,
    ) {
        self.git_states = states;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_sync(&mut self, sync: Option<std::sync::Arc<kritzel_core::sync_state::SyncState>>) {
        self.sync = sync;
    }

    /// Is this notebook waiting for the OneDrive sync? (Only when connected; otherwise `false`.)
    #[cfg(not(target_arch = "wasm32"))]
    pub fn needs_sync(&self, meta: &DocMeta) -> bool {
        self.doc_status(meta) == 2
    }

    /// Like `SyncManager.docStatus` in the legacy Android app: 0 = OneDrive off, 1 = synced, 2 = waiting for sync.
    fn doc_status(&self, meta: &DocMeta) -> u8 {
        // The OneDrive sync only knows notebooks.
        if markdown_files::is_note(&meta.id) {
            return 0;
        }
        self.sync
            .as_deref()
            .map_or(0, |sync| sync_status(sync, meta))
    }

    /// Where the notebook's file stands (user wish 2026-12-12: see at a glance what is only in the cloud and what is
    /// on this device): icon, color and the explanation for its tooltip. Kritzel's own sync (OneDrive, Nextcloud)
    /// first, otherwise the state reported by the Nextcloud desktop client; `None` without any sync.
    fn file_badge(&self, e: &Entry, th: &Theme) -> Option<(&'static str, Color32, &'static str)> {
        const SYNCED: Color32 = Color32::from_rgb(0x17, 0x87, 0x5A);
        match self.doc_status(&e.meta) {
            1 => {
                return Some((
                    "a_cloudDone",
                    SYNCED,
                    "Abgeglichen: auf diesem Gerät und in der Cloud",
                ));
            }
            2 => {
                return Some((
                    "a_cloudUpload",
                    th.muted,
                    "Auf diesem Gerät, wartet auf den Abgleich",
                ));
            }
            _ => {}
        }
        if self.git_incoming.contains_key(&e.path) {
            return Some((
                "r_history",
                INCOMING,
                "Neu von anderen: im Menü „Neues von anderen ansehen“",
            ));
        }
        if let Some(state) = self.git_states.get(&e.path) {
            use kritzel_core::git_store::GitState;
            return Some(match state {
                GitState::Clean => ("a_cloudDone", SYNCED, "In Git gespeichert"),
                GitState::Unpushed => (
                    "a_cloudUpload",
                    th.acc,
                    "In Git gespeichert, noch nicht hochgeladen",
                ),
                GitState::Changed => (
                    "a_cloudUpload",
                    th.muted,
                    "Geändert, wird beim Schließen in Git gespeichert",
                ),
                GitState::Conflict => (
                    "lib_warn",
                    th.err,
                    "Konflikt in Git: bitte im Repository lösen",
                ),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if e.placeholder {
                return Some((
                    "a_cloud",
                    th.muted,
                    "Nur in der Cloud: wird beim Öffnen heruntergeladen",
                ));
            }
            use kritzel_core::nextcloud_client::FileState;
            self.client_state(&e.path).and_then(|s| match s.state {
                FileState::Ok => Some((
                    "a_cloudDone",
                    SYNCED,
                    "Auf diesem Gerät, vom Nextcloud-Client abgeglichen",
                )),
                FileState::Sync => Some((
                    "a_cloudUpload",
                    th.acc,
                    "Der Nextcloud-Client gleicht gerade ab",
                )),
                FileState::Warning => Some((
                    "a_cloudOff",
                    th.muted,
                    "Der Nextcloud-Client meldet einen Hinweis",
                )),
                FileState::Error => Some((
                    "lib_warn",
                    th.err,
                    "Der Nextcloud-Client meldet einen Fehler",
                )),
                FileState::None => None,
            })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (e, th);
            None
        }
    }

    /// Notebooks waiting for sync (not in archived folders).
    #[cfg(not(target_arch = "wasm32"))]
    fn pending_docs(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| self.doc_status(&e.meta) == 2 && !self.is_archived_folder(&e.meta.folder))
            .count()
    }

    /// Title of the notebook at `path`, if the library knows it.
    /// Header of a notebook in the current storage location.
    pub fn meta_of(&self, path: &std::path::Path) -> Option<&DocMeta> {
        self.entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| &e.meta)
    }

    pub fn title_of(&self, path: &std::path::Path) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.meta.title.as_str())
    }

    pub fn browse_folder(&mut self, folder: &str) {
        self.folder = folder.into();
        self.chip = Chip::All;
        self.in_trash = false;
        self.in_archive = self.is_arch(folder);
        self.search_open = false;
        self.query.clear();
        self.selected.clear();
        self.selected_folders.clear();
    }

    /// Set the folder level for tests.
    #[cfg(test)]
    pub(crate) fn set_current_folder(&mut self, folder: &str) {
        self.folder = folder.to_string();
    }

    /// Days until a notebook in the trash is permanently deleted (30 days from moving it there, never below 0).
    fn trash_days_left(&self, id: &str) -> i64 {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let since = self.trash_since.get(id).copied().unwrap_or_else(now_ms);
        (30 - (now_ms() - since).max(0) / DAY).clamp(0, 30)
    }

    /// Does the library show this notebook (not in the trash)? For import tests.
    #[cfg(test)]
    pub(crate) fn has_notebook(&self, id: &str) -> bool {
        self.entries.iter().any(|e| e.meta.id == id)
    }

    pub fn data_dir(&self) -> Option<&std::path::Path> {
        self.directory.as_deref()
    }

    /// File of the visible notebook with this ID (for opening from the Android widget).
    #[cfg(target_os = "android")]
    pub fn path_of_id(&self, id: &str) -> Option<PathBuf> {
        self.entries
            .iter()
            .find(|e| e.meta.id == id && !e.placeholder)
            .map(|e| e.path.clone())
    }

    /// Android widget "Zuletzt geöffnet": the last notebooks as JSON next to `recent.json`, read by the Java widget
    /// (`RecentWidgetProvider`). Written in the background, only on open and once after the first scan: no cost per
    /// frame and no work on the pen path.
    #[cfg(target_os = "android")]
    pub fn write_widget_snapshot(&self) {
        let Some(file) =
            crate::config_path().and_then(|p| p.parent().map(|d| d.join("widget_recent.json")))
        else {
            return;
        };
        let items: Vec<serde_json::Value> = self
            .recent_entries()
            .into_iter()
            .map(|e| {
                let c = self.folder_rgb(&e.meta.folder);
                let color = ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32;
                serde_json::json!({
                    "id": e.meta.id,
                    "title": e.meta.title,
                    "folder": e.meta.folder.replace('/', " › "),
                    "ms": self.used(&e.meta),
                    "color": color,
                })
            })
            .collect();
        let text = serde_json::to_string(&items).unwrap_or_default();
        crate::host::spawn_job(move || {
            let tmp = file.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
        });
    }

    /// Whether multiple subjects/storage locations exist and the start-page subject folder overview is available.
    pub fn has_subjects(&self) -> bool {
        self.subjects.len() > 1
    }

    /// Whether the library is currently showing the top-level subjects overview.
    pub fn in_subjects(&self) -> bool {
        self.in_subjects && self.has_subjects()
    }

    /// Show the top-level subjects folder overview (when more than one subject exists).
    pub fn open_subjects(&mut self) {
        if self.has_subjects() {
            self.in_subjects = true;
            self.folder.clear();
            self.in_trash = false;
            self.in_archive = false;
            self.search_open = false;
            self.query.clear();
            self.chip = Chip::All;
            self.clear_selection();
        }
    }

    /// Leave the subjects overview into the active subject's library.
    pub fn close_subjects(&mut self) {
        self.in_subjects = false;
    }

    /// Updates the list of available subjects/locations and refreshes notebook counts in the background.
    pub fn set_subjects(&mut self, subjects: Vec<SubjectItem>, active: Option<String>) {
        let changed = self.subjects != subjects;
        self.subjects = subjects;
        self.active_subject = active;
        if !self.has_subjects() {
            self.in_subjects = false;
            self.subject_counts.clear();
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.subject_counts_rx = None;
            }
            return;
        }
        if changed {
            self.refresh_subject_counts();
        }
    }

    /// Counts `.kritzel` notebooks per subject on a background thread (zero blocking I/O on the UI thread).
    pub fn refresh_subject_counts(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.has_subjects() {
                return;
            }
            let jobs: Vec<(Option<String>, Option<PathBuf>)> = self
                .subjects
                .iter()
                .map(|s| (s.id.clone(), s.data_dir.clone()))
                .collect();
            let (tx, rx) = std::sync::mpsc::channel();
            crate::host::spawn_job(move || {
                let mut counts = HashMap::new();
                for (id, dir) in jobs {
                    let Some(dir) = dir else {
                        continue;
                    };
                    if let Ok(rd) = std::fs::read_dir(&dir) {
                        let trashed: BTreeSet<String> =
                            std::fs::read_to_string(dir.join("_library.json"))
                                .ok()
                                .and_then(|text| parse_library(&text))
                                .map(|info| info.trashed)
                                .unwrap_or_default();
                        let notes = read_notes(&dir);
                        let count = rd
                            .flatten()
                            .filter(|entry| {
                                let name = entry.file_name();
                                let Some(name) = name.to_str() else {
                                    return false;
                                };
                                if let Some(stem) = name.strip_suffix(".kritzel") {
                                    !name.starts_with('.') && !trashed.contains(stem)
                                } else if markdown_files::is_note(name) {
                                    notes.trashed(name).is_none()
                                } else {
                                    name.ends_with(".kritzel.nextcloud")
                                }
                            })
                            .count();
                        counts.insert(id, count);
                    }
                }
                let _ = tx.send(counts);
            });
            self.subject_counts_rx = Some(rx);
        }
    }

    fn poll_subject_counts(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rx) = &self.subject_counts_rx {
            match rx.try_recv() {
                Ok(counts) => {
                    self.subject_counts = counts;
                    self.subject_counts_rx = None;
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.subject_counts_rx = None;
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
    }

    fn reset_location_state(&mut self, directory: Option<PathBuf>, name: Option<String>) {
        if self.directory != directory || self.location != name {
            self.git_states.clear();
            self.directory = directory;
            self.location = name;
            self.folder.clear();
            self.query.clear();
            self.search_open = false;
            self.chip = Chip::All;
            self.in_archive = false;
            self.in_trash = false;
            self.info = LibraryInfo::default();
            self.colors.clear();
            self.previews.clear_queue();
            self.note_thumbs.clear();
            self.note_pending.clear();
        }
    }

    pub fn set_location(&mut self, directory: Option<PathBuf>, name: Option<String>) {
        self.reset_location_state(directory, name);
        self.scan();
    }

    /// Switches to `directory` without blocking the UI thread: immediately shows cached entries if visited earlier in
    /// this session, and refreshes the directory metadata on a background thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_location_async(
        &mut self,
        ctx: &egui::Context,
        directory: Option<PathBuf>,
        name: Option<String>,
    ) {
        self.reset_location_state(directory, name);
        self.scan_gen += 1;
        let Some(dir) = self.directory.clone() else {
            self.scanning = false;
            self.scan_rx = None;
            self.entries.clear();
            self.conflict_ids.clear();
            self.trashed.clear();
            self.status.clear();
            self.navigation_revision += 1;
            return;
        };
        if let Some(cached) = self.scan_cache.get(&dir).cloned() {
            self.apply_scan(&dir, cached, false);
        } else {
            self.entries.clear();
            self.conflict_ids.clear();
            self.trashed.clear();
            self.status.clear();
            self.navigation_revision += 1;
        }
        self.scan_async(ctx);
    }

    /// Scans the active directory on a background thread so opening a subject folder never blocks the UI thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn scan_async(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.directory.clone() else {
            self.scanning = false;
            self.scan_rx = None;
            return;
        };
        self.scan_gen += 1;
        let generation = self.scan_gen;
        self.scanning = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.scan_rx = Some(rx);
        let ctx = ctx.clone();
        crate::host::spawn_job(move || {
            let out = scan_directory(&dir);
            let _ = tx.send((generation, dir, out));
            ctx.request_repaint();
        });
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning
    }

    /// Returns `true` when the active location already has cached metadata from an earlier scan in this session.
    pub fn has_cached_scan(&self) -> bool {
        self.directory
            .as_ref()
            .is_some_and(|dir| self.scan_cache.contains_key(dir))
    }

    /// Takes over a finished background scan. Returns `true` if a fresh scan completed on this frame.
    pub fn poll_scan(&mut self, ctx: &egui::Context) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let result = match &self.scan_rx {
                Some(rx) => match rx.try_recv() {
                    Ok(item) => Some(Ok(item)),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(())),
                },
                None => None,
            };
            if let Some(result) = result {
                self.scan_rx = None;
                self.scanning = false;
                if let Ok((generation, dir, out)) = result
                    && generation == self.scan_gen
                    && self.directory.as_ref() == Some(&dir)
                {
                    self.apply_scan(&dir, out, true);
                    ctx.request_repaint();
                    return true;
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
        false
    }

    fn recompute_conflicts(&mut self) {
        let all: Vec<&DocMeta> = self.entries.iter().map(|x| &x.meta).collect();
        self.conflict_ids = conflict_kinds(&all).into_keys().collect();
    }

    fn apply_scan(&mut self, dir: &std::path::Path, out: ScanOutput, update_cache: bool) {
        if update_cache {
            self.scan_cache.insert(dir.to_path_buf(), out.clone());
        }
        self.navigation_revision += 1;
        self.entries = out.entries;
        self.trashed = out.trashed;
        self.info = out.info;
        self.colors = out.colors;
        self.notes = out.notes;
        self.trash_since = out.trash_since;
        self.note_thumbs.clear();
        self.note_pending.clear();
        self.recompute_conflicts();
        // Android widget: fill once per start, so it is not empty before the first open.
        #[cfg(target_os = "android")]
        {
            static WIDGET_FIRST: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(true);
            if WIDGET_FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) {
                self.write_widget_snapshot();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.client.due = true;
        }
        let mut unreadable = out.unreadable;
        // Unreadable files (for example an empty archive from the legacy Android app): the notice skips notebooks in
        // the trash, reports the others once per file and session (not every time a notebook is left).
        unreadable.retain(|name| {
            let id = name.trim_end_matches(".kritzel");
            !self.info.trashed.contains(id)
        });
        let new: Vec<&String> = unreadable
            .iter()
            .filter(|name| !self.reported_unreadable.contains(*name))
            .collect();
        self.status = if new.is_empty() {
            String::new()
        } else {
            let names = new
                .iter()
                .take(3)
                .map(|n| n.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} Datei(en) nicht lesbar: {names}", new.len())
        };
        self.reported_unreadable.extend(unreadable);
    }

    /// Reload the folder synchronously (only `doc.json` of each file, like the web app).
    pub fn scan(&mut self) {
        self.scan_gen += 1;
        self.scanning = false;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.scan_rx = None;
        }
        let Some(dir) = self.directory.clone() else {
            self.navigation_revision += 1;
            self.entries.clear();
            self.conflict_ids.clear();
            self.trashed.clear();
            self.note_thumbs.clear();
            self.note_pending.clear();
            self.status.clear();
            return;
        };
        let out = scan_directory(&dir);
        self.apply_scan(&dir, out, true);
    }

    /// Like [`Self::is_arch`], but also counts a folder that is in the archive only because of archived subfolders:
    /// for it the button reads "Aus dem Archiv holen" (restore from archive) (otherwise "Archivieren" would put away
    /// the whole folder).
    fn restores_from_archive(&self, folder: &str) -> bool {
        let inside = format!("{folder}/");
        self.is_arch(folder)
            || (self.in_archive
                && self
                    .info
                    .archived_folders
                    .iter()
                    .any(|a| a.starts_with(&inside)))
    }

    fn is_arch(&self, folder: &str) -> bool {
        let p = parts(folder);
        (1..=p.len()).any(|i| self.info.archived_folders.contains(&p[..i].join("/")))
    }

    /// Shows the library at `folder` ("" = top level), e.g. "Im Ordner zeigen" from a classic tab.
    pub fn show_folder(&mut self, folder: &str) {
        self.in_trash = false;
        self.in_archive = !folder.is_empty() && self.is_arch(folder);
        self.chip = Chip::All;
        self.folder = folder.to_owned();
    }

    /// Base color (0–7) a folder shows: its own, otherwise inherited; the default color for the top level.
    pub(crate) fn folder_base(&self, path: &str) -> usize {
        if path.is_empty() {
            return 0;
        }
        let all: Vec<&str> = self.colors.keys().map(String::as_str).collect();
        folders::tint(path, &self.colors, Some(&all)).base.max(0) as usize
    }

    /// Base color of a folder as 0xRRGGBB in the folder palette (classic tabs grouped by folder).
    pub(crate) fn folder_base_rgb(&self, path: &str) -> u32 {
        folders::base_rgb(self.folder_base(path), self.folder_palette.as_deref())
    }

    fn folder_rgb(&self, path: &str) -> Color32 {
        let all: Vec<&str> = self.colors.keys().map(String::as_str).collect();
        let t = folders::tint(path, &self.colors, Some(&all));
        let palette = self.folder_palette.as_deref();
        let v = folders::rgb_or_null_in(t, palette).unwrap_or(folders::base_rgb(0, palette));
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Takes the folder palette from the settings. Runs every frame, so it only compares: the colors are rebuilt
    /// when the choice changes or, for a custom palette, the custom palettes.
    pub fn sync_folder_palette(&mut self, s: &kritzel_core::settings::Settings) {
        let index = s.folder_palette_index.filter(|_| s.separate_palettes());
        let custom = index.is_some_and(|i| i >= kritzel_core::palette::CUSTOM_INDEX);
        if index == self.folder_palette_index
            && (!custom
                || (self.folder_palette_source.0 == s.custom_palettes
                    && self.folder_palette_source.1 == s.custom_colors))
        {
            return;
        }
        self.folder_palette_index = index;
        self.folder_palette_source = if custom {
            (s.custom_palettes.clone(), s.custom_colors.clone())
        } else {
            Default::default()
        };
        self.folder_palette = s.folder_palette();
    }

    /// Number of notebooks per folder path (including parent folders), plus empty folders from `_library.json`.
    fn counts(&self, list: &[&Entry], arch: bool) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for e in list {
            let p = parts(&e.meta.folder);
            for i in 1..=p.len() {
                *m.entry(p[..i].join("/")).or_insert(0) += 1;
            }
        }
        for f in &self.info.folders {
            if self.is_arch(f) != arch {
                continue;
            }
            let p = parts(f);
            for i in 1..=p.len() {
                m.entry(p[..i].join("/")).or_insert(0);
            }
        }
        m
    }

    /// Requests a Markdown note preview on a background thread (never touches disk on the UI thread).
    fn request_note_thumb(&mut self, ctx: &egui::Context, e: &Entry) {
        if self.note_thumbs.contains_key(&e.meta.id) || !self.note_pending.insert(e.meta.id.clone())
        {
            return;
        }
        let (id, path, tx, ctx) = (
            e.meta.id.clone(),
            e.path.clone(),
            self.note_tx.clone(),
            ctx.clone(),
        );
        crate::host::spawn_job(move || {
            let start = crate::host::read_start(&path, 4096).unwrap_or_default();
            let lines = kritzel_core::markdown::preview(&String::from_utf8_lossy(&start), 14);
            let _ = tx.send((id, lines));
            ctx.request_repaint();
        });
    }

    /// Takes over finished Markdown note previews from the background thread.
    fn poll_note_thumbs(&mut self) {
        while let Ok((id, lines)) = self.note_rx.try_recv() {
            self.note_pending.remove(&id);
            self.note_thumbs.insert(id, lines);
        }
    }

    // ------------------------------------------------------------ UI

    fn visible(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| self.in_archive == self.is_arch(&e.meta.folder))
            .collect()
    }

    /// Subfolders of the current level with their number of notebooks (including subfolders).
    fn subfolders(&self) -> Vec<(String, usize)> {
        let pool = self.visible();
        let counts = self.counts(&pool, self.in_archive);
        let prefix = if self.folder.is_empty() {
            String::new()
        } else {
            format!("{}/", self.folder)
        };
        let depth = parts(&self.folder).len() + 1;
        let mut v: Vec<(String, usize)> = counts
            .into_iter()
            .filter(|(k, _)| {
                k.starts_with(&prefix) && parts(k).len() == depth && k.as_str() != QUICK_FOLDER
            })
            .collect();
        v.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16())); // like the legacy Android app (folders by UTF-16, not by lowercase)
        v
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        compact: bool,
    ) -> Option<Action> {
        let mut act = None;
        self.poll_scan(ui.ctx());
        self.poll_note_thumbs();
        self.previews.pump(ui.ctx());
        #[cfg(not(target_arch = "wasm32"))]
        self.client_tick(ui.ctx());
        self.poll_subject_counts(ui.ctx());
        let subjects_overview = self.in_subjects();
        let full = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(full, CornerRadius::ZERO, th.bg);

        // One header row: where you are on the left, the library's tools on the right. With the own window frame it is
        // the title bar as well (user report 2026-12-23: a title bar and a header below it both said "Kritzel").
        let bar_h = if TOUCH {
            64.0
        } else if self.own_frame {
            crate::notebook_tabs::HEAD_HEIGHT
        } else {
            48.0
        };
        let bar = Rect::from_min_size(full.min, vec2(full.width(), bar_h));
        if self.own_frame || th.is_expressive() {
            p.rect_filled(bar, CornerRadius::ZERO, th.head);
            p.hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, th.line));
        }
        let cy = bar.center().y;
        let mut tx = full.left() + 16.0;
        let mut tools_right = full.right() - 16.0;
        if self.own_frame {
            crate::title_bar::drag_area(ui, bar);
            tools_right = crate::title_bar::caption_buttons(ui, bar, th) - 8.0;
            let (width, home) = crate::title_bar::logo(ui, bar, th, false);
            if home.is_some() {
                act = Some(Action::Home);
            }
            tx = bar.left() + width + 4.0;
        }
        let show_back =
            !subjects_overview && (!self.folder.is_empty() || self.in_trash || self.has_subjects());
        if show_back {
            let tip = if self.folder.is_empty() && !self.in_trash && self.has_subjects() {
                "Zurück zu allen Fächern"
            } else {
                "Eine Ebene höher"
            };
            if icon_button(
                ui,
                &p,
                pos2(tx + ICON_CELL / 2.0 - 4.0, cy),
                "m_back",
                tip,
                th,
                icons,
                th.ink,
            )
            .clicked()
            {
                if self.in_trash {
                    self.in_trash = false;
                } else if !self.folder.is_empty() {
                    self.folder = self
                        .folder
                        .rsplit_once('/')
                        .map_or(String::new(), |(a, _)| a.to_string());
                } else if self.has_subjects() {
                    self.open_subjects();
                }
            }
            tx += ICON_CELL + 4.0;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let pending = self.pending_docs();
        #[cfg(not(target_arch = "wasm32"))]
        let pending_tip = format!("{pending} Heft(e) warten auf Abgleich");
        #[cfg(not(target_arch = "wasm32"))]
        let cloud_name = self.cloud_name.unwrap_or("Cloud");
        #[cfg(not(target_arch = "wasm32"))]
        let (done_tip, busy_tip) = (
            format!("Alles mit {cloud_name} abgeglichen"),
            format!("{cloud_name}: arbeitet …"),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let (cloud_icon, cloud_tip, cloud_color) = match self.cloud {
            crate::onedrive_ui::CloudState::Off => (
                "r_cloudoff",
                "Nicht angemeldet (OneDrive oder Nextcloud)",
                th.muted,
            ),
            // Like the legacy Android app: no connection, cloud with two bars (the header bar paints the bars on top).
            crate::onedrive_ui::CloudState::Connected if self.cloud_offline => (
                "a_cloud",
                "Keine Internetverbindung, Abgleich pausiert",
                th.muted,
            ),
            // Like the legacy Android app: changes waiting, orange `CloudUpload` (0xE08A00).
            crate::onedrive_ui::CloudState::Connected if pending > 0 => (
                "a_cloudUpload",
                pending_tip.as_str(),
                Color32::from_rgb(0xE0, 0x8A, 0x00),
            ),
            crate::onedrive_ui::CloudState::Connected => (
                "a_cloudDone",
                done_tip.as_str(),
                // `StatusOk` from the legacy Android app (Theme.kt).
                Color32::from_rgb(0x17, 0x87, 0x5A),
            ),
            // Like the legacy Android app: cloud in accent color, with a small progress ring in surface color above it.
            crate::onedrive_ui::CloudState::Busy => ("a_cloud", busy_tip.as_str(), th.acc),
        };
        #[cfg(target_arch = "wasm32")]
        let (cloud_icon, cloud_tip, cloud_color) = (
            "r_cloudoff",
            "Kein Cloud-Anbieter verbunden (Sync über den Ordner)",
            th.muted,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let (refresh_tip, cloud_busy) = (
            match self.cloud_name {
                _ if self.cloud == crate::onedrive_ui::CloudState::Off => {
                    "Mit dem Sync-Ordner abgleichen"
                }
                Some("Nextcloud") => "Mit Nextcloud abgleichen",
                _ => "Mit OneDrive abgleichen",
            },
            self.cloud == crate::onedrive_ui::CloudState::Busy,
        );
        // The browser has no cloud provider (sync via the folder).
        #[cfg(target_arch = "wasm32")]
        let (refresh_tip, cloud_busy) = ("Mit dem Sync-Ordner abgleichen", false);
        let actions: [(&'static str, &str); 6] = [
            ("r_gear", "Einstellungen"),
            ("r_del", "Papierkorb"),
            ("r_search", "In allen Heften suchen"),
            ("r_sync", refresh_tip),
            ("r_folder", "Ablagen wechseln und verknüpfen"),
            (cloud_icon, cloud_tip),
        ];
        let mut x = tools_right - ICON_CELL / 2.0;
        for (icon, tip) in actions {
            if icon == "r_folder" && cfg!(target_arch = "wasm32") {
                continue;
            }
            if subjects_overview && matches!(icon, "r_del" | "r_search") {
                continue;
            }
            let col = if icon == cloud_icon {
                cloud_color
            } else {
                th.ink
            };
            let resp = icon_button(ui, &p, pos2(x, cy), icon, tip, th, icons, col);
            if icon == cloud_icon && cloud_busy {
                cloud_spinner(ui, &p, pos2(x, cy + 1.0), th.surface);
            }
            #[cfg(not(target_arch = "wasm32"))]
            if icon == cloud_icon && self.cloud == crate::onedrive_ui::CloudState::Connected {
                if self.cloud_offline {
                    // Two vertical bars in surface color on the cloud (legacy Android app `CloudOff` substitute
                    // "pause").
                    for dx in [-2.2_f32, 2.2] {
                        let bar = Rect::from_center_size(pos2(x + dx, cy + 1.0), vec2(2.8, 9.0));
                        p.rect_filled(bar, CornerRadius::same(1), th.surface);
                    }
                } else if pending > 0 {
                    // Number of waiting notebooks as a small badge at the top right.
                    let text = if pending > 99 {
                        "99+".to_owned()
                    } else {
                        pending.to_string()
                    };
                    let width = if text.len() > 1 { 20.0 } else { 15.0 };
                    let badge =
                        Rect::from_center_size(pos2(x + 11.0, cy - 10.0), vec2(width, 15.0));
                    p.rect_filled(
                        badge,
                        CornerRadius::same(8),
                        Color32::from_rgb(0xE0, 0x8A, 0x00),
                    );
                    p.text(
                        badge.center(),
                        Align2::CENTER_CENTER,
                        crate::i18n::tx(&text),
                        font(10.0, W::Semi),
                        Color32::WHITE,
                    );
                }
            }
            if resp.clicked() {
                match icon {
                    "r_gear" => act = Some(Action::Settings),
                    "r_del" => self.in_trash = !self.in_trash,
                    "r_search" => {
                        self.search_open = !self.search_open;
                        self.search_focus = self.search_open;
                        if !self.search_open {
                            self.query.clear();
                        }
                    }
                    "r_sync" => act = Some(Action::Refresh),
                    "r_folder" => act = Some(Action::Locations),
                    _ => act = Some(Action::OneDrive),
                }
            }
            x -= ICON_CELL;
        }
        // The open search sits right before the buttons and the title ends before it, shortened with "…" (user
        // report 2026-12-12: the field lay over long subject names).
        let buttons_left = x + ICON_CELL / 2.0;
        let search_rect = (self.search_open && !(TOUCH && self.selecting())).then(|| {
            let width = (buttons_left - 12.0 - tx - 140.0).clamp(160.0, 420.0);
            let height = crate::widgets::row_height();
            Rect::from_min_size(
                pos2(buttons_left - 12.0 - width, cy - height / 2.0),
                vec2(width, height),
            )
        });
        let sync_w = if self.sync_status.is_some() {
            84.0
        } else {
            0.0
        };
        let title_end = search_rect.map_or(buttons_left - sync_w, |r| r.left()) - 16.0;
        let title_end = self.trail_ui(ui, th, tx, title_end, cy);
        if self.own_frame && search_rect.is_none() && buttons_left - title_end > 24.0 {
            crate::title_bar::add_caption_rect(Rect::from_min_max(
                pos2(title_end + 8.0, bar.top()),
                pos2(buttons_left - sync_w, bar.bottom()),
            ));
        }
        // Running sync: small bar with "done/total" to the left of the cloud (the legacy Android app shows text there).
        if let Some((done, total, paused)) = self.sync_status {
            let right = buttons_left - 8.0;
            let label = if paused {
                "pausiert".to_owned()
            } else if total == 0 {
                "…".to_owned()
            } else {
                format!("{}/{}", (done + 1).min(total), total)
            };
            p.text(
                pos2(right, cy - 7.0),
                Align2::RIGHT_CENTER,
                crate::i18n::tx(&label),
                font(12.0, W::Medium),
                th.muted,
            );
            let bar = Rect::from_min_size(pos2(right - 72.0, cy + 6.0), vec2(72.0, 4.0));
            p.rect_filled(bar, CornerRadius::same(2), th.line2);
            if total > 0 {
                let fill = Rect::from_min_size(
                    bar.min,
                    vec2(
                        bar.width() * (done as f32 / total as f32).clamp(0.0, 1.0),
                        4.0,
                    ),
                );
                let color = if paused {
                    Color32::from_rgb(0xE0, 0x8A, 0x00)
                } else {
                    th.acc
                };
                p.rect_filled(fill, CornerRadius::same(2), color);
            }
        }
        if TOUCH && self.selecting() {
            if let Some(a) = self.selection_bar(ui, bar, th, icons) {
                act = Some(a);
            }
        }
        if let Some(r) = search_rect {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            let field = crate::widgets::text_field(
                &mut child,
                th,
                &mut self.query,
                "In allen Heften suchen …",
                r.width(),
            );
            if std::mem::take(&mut self.search_focus) {
                field.request_focus();
            }
            // Esc closes the search like a second click on the magnifier.
            if field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.search_open = false;
                self.query.clear();
            }
        }
        let mut y = bar.bottom();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let update_area = Rect::from_min_max(pos2(full.left() + 16.0, y), full.max);
            y += self.release_update.show(ui, update_area);
        }

        // Touch screens and narrow windows keep the main buttons in reach of the thumb, floating at the bottom right.
        // Everywhere else they stand in the tool row with the filters, so nothing lies over the notebooks (user
        // report 2026-12-23).
        let floating = TOUCH || full.width() < 720.0;
        use crate::widgets::Kind::{Primary, Secondary};
        let tool_row = |ui: &mut Ui, left: f32, y: f32| {
            ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("library_tools")
                    .max_rect(Rect::from_min_max(
                        pos2(left, y + 7.0),
                        pos2(full.right() - PAD, y + 41.0),
                    ))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            )
        };
        if subjects_overview {
            if !floating {
                p.text(
                    pos2(full.left() + PAD, y + 24.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::plural(self.subjects.len() as u64, "{} Fach", "{} Fächer"),
                    font(13.0, W::Medium),
                    th.muted,
                );
                let mut tools = tool_row(ui, full.left() + PAD, y);
                let label = "Fach verknüpfen";
                if crate::widgets::button(
                    &mut tools,
                    th,
                    icons,
                    Primary,
                    Some("m_add"),
                    label,
                    true,
                )
                .clicked()
                {
                    act = Some(Action::Locations);
                }
                y += TOOL_ROW;
            }
            let body = Rect::from_min_max(pos2(full.left(), y), full.max);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
            crate::wheel_scroll::vertical(
                &mut child,
                "library_subjects",
                egui::ScrollArea::vertical().auto_shrink([false, false]),
                |ui| {
                    if let Some(a) = self.subjects_body(ui, th, icons, compact) {
                        act = Some(a);
                    }
                    ui.add_space(if floating { 112.0 } else { 24.0 });
                },
            );
            if floating {
                let at = full.right_bottom() - vec2(16.0, FLOAT_BOTTOM);
                let (link, _) =
                    floating_button(ui, th, icons, at, "m_add", "Fach verknüpfen", true);
                if link.clicked() {
                    act = Some(Action::Locations);
                }
            }
            return act;
        }

        if self.directory.is_none() {
            let c = full.center();
            let linked = self.location.is_some();
            p.text(
                c - vec2(0.0, 24.0),
                Align2::CENTER_CENTER,
                crate::i18n::t(if linked {
                    "Die gewählte Ablage ist gerade nicht erreichbar."
                } else {
                    "Wähle den Kritzel-Ordner oder verknüpfe einen Fachordner."
                }),
                font(15.0, W::Regular),
                th.muted,
            );
            let r = Rect::from_center_size(c + vec2(0.0, 24.0), vec2(170.0, 40.0));
            if pill(
                ui,
                &p,
                r,
                if linked {
                    "Ablagen öffnen"
                } else {
                    "Ordner wählen"
                },
                true,
                th,
                "pick-empty",
            )
            .clicked()
            {
                act = Some(if linked {
                    Action::Locations
                } else {
                    Action::PickRoot
                });
            }
            return act;
        }

        // Filter (FilterChip: filled blue = selected, otherwise surfaceVariant without border)
        let mut new_button = None;
        if !TOUCH && self.selecting() {
            // The selection's actions take the place of the filters.
            let row = Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), TOOL_ROW));
            if let Some(a) = self.selection_bar(ui, row, th, icons) {
                act = Some(a);
            }
            y += TOOL_ROW;
        } else if !self.in_trash {
            let nq = self
                .entries
                .iter()
                .filter(|e| e.meta.folder == QUICK_FOLDER)
                .count();
            let mut chips = vec![
                (Chip::All, "Alle".to_string()),
                (Chip::Fav, "Favoriten".into()),
                (
                    Chip::Quick,
                    if nq > 0 {
                        format!("Schnelle Notizen · {nq}")
                    } else {
                        "Schnelle Notizen".into()
                    },
                ),
            ];
            // The archive shows only folders with notebooks: an empty folder disappears from it.
            let has_arch = self.entries.iter().any(|e| self.is_arch(&e.meta.folder));
            if has_arch {
                chips.push((Chip::All, "Archiv".into()));
            }
            let chip_y = y + (TOOL_ROW - CHIP_H) / 2.0;
            let mut cx = full.left() + PAD;
            for (i, (c, label)) in chips.iter().enumerate() {
                let w = p
                    .layout_no_wrap(crate::i18n::tx(label), chip_font(), th.ink)
                    .size()
                    .x
                    + CHIP_H;
                let r = Rect::from_min_size(pos2(cx, chip_y), vec2(w, CHIP_H));
                let is_arch_chip = i == 3;
                let on = if is_arch_chip {
                    self.in_archive
                } else {
                    self.chip == *c && !self.in_archive
                };
                if chip(ui, &p, r, label, on, th).clicked() {
                    self.chip = *c;
                    self.in_archive = is_arch_chip;
                    self.folder.clear();
                }
                cx += w + 8.0;
            }
            let mut right = full.right() - PAD;
            if !floating {
                let mut tools = tool_row(ui, cx, y);
                tools.spacing_mut().item_spacing.x = 8.0;
                let new = crate::widgets::button(
                    &mut tools,
                    th,
                    icons,
                    Primary,
                    Some("m_add"),
                    "Neu",
                    true,
                );
                let label = "Schnelle Notiz";
                let text = p.layout_no_wrap(crate::i18n::tx(label), font(13.0, W::Medium), th.ink);
                // Room for the two round buttons beside it, otherwise only its icon.
                let quick = if new.rect.left() - cx > text.size().x + 56.0 + 2.0 * 36.0 + 32.0 {
                    crate::widgets::button(
                        &mut tools,
                        th,
                        icons,
                        Secondary,
                        Some("g_quick"),
                        label,
                        true,
                    )
                } else {
                    crate::widgets::icon_button(&mut tools, th, icons, "g_quick", false, label)
                };
                if quick
                    .on_hover_text(crate::i18n::t("Sofort losschreiben, später einsortieren"))
                    .clicked()
                {
                    act = Some(Action::New(New::Quick));
                }
                right = tools.min_rect().left() - 16.0;
                new_button = Some(new);
            }
            // List or cards, and the card size, right beside the sort order (user wish 2026-12-12).
            let view_left = right - 36.0;
            if view_left > cx {
                if let Some(view) = self.view_button(ui, &p, th, icons, view_left, chip_y, compact)
                {
                    act = Some(view);
                }
            }
            if let Some(order) = self.sort_button(ui, &p, th, icons, cx, view_left - 8.0, chip_y) {
                act = Some(Action::Sort(order));
            }
            y += TOOL_ROW;
        }

        // Content (scrollable)
        let body = Rect::from_min_max(pos2(full.left(), y), full.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        crate::wheel_scroll::vertical(
            &mut child,
            "library_body",
            egui::ScrollArea::vertical().auto_shrink([false, false]),
            |ui| {
                if let Some(a) = self.body(ui, th, icons, compact) {
                    act = Some(a);
                }
                ui.add_space(if floating { 112.0 } else { 24.0 });
            },
        );

        if floating && !self.in_trash {
            let at = full.right_bottom() - vec2(16.0, FLOAT_BOTTOM);
            let (new, left) = floating_button(ui, th, icons, at, "m_add", "Neu", true);
            let at = pos2(left - 12.0, at.y);
            let (quick, _) = floating_button(ui, th, icons, at, "g_quick", "Schnelle Notiz", false);
            if quick.clicked() {
                act = Some(Action::New(New::Quick));
            }
            new_button = Some(new);
        }
        let Some(new) = new_button else {
            return act;
        };
        let folder = !self.in_trash && !self.in_archive && self.folder != QUICK_FOLDER;
        let place = if folder {
            self.folder.clone()
        } else {
            String::new()
        };
        let menu = NewMenu {
            endless: self.new_endless,
            folder: &place,
            new_folder: folder.then_some(if self.folder.is_empty() {
                "Neuer Ordner"
            } else {
                "Neuer Unterordner"
            }),
            hints: true,
            quick: false,
        };
        egui::Popup::menu(&new)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                new_menu::scrolling(ui, NewMenu::WIDTH, |ui| {
                    if let Some(new) = menu.show(ui, th, icons) {
                        act = Some(Action::New(new));
                    }
                });
            });
        act
    }

    /// Where the library stands, from the top level down (`None`: all subjects, `Some(folder)`: a level of this
    /// storage location). The last one is what is shown.
    fn trail(&self) -> Vec<(String, Option<String>)> {
        use crate::i18n::t;
        let mut trail = Vec::new();
        if self.has_subjects() {
            trail.push((t("Fächer").to_owned(), None));
        }
        if self.in_subjects() {
            return trail;
        }
        let root = match &self.location {
            _ if self.in_archive => t("Archiv").to_owned(),
            Some(name) => name.clone(),
            None if self.has_subjects() => t("Kritzel-Ordner").to_owned(),
            None => t("Bibliothek").to_owned(),
        };
        trail.push((root, Some(String::new())));
        if self.in_trash {
            trail.push((t("Papierkorb").to_owned(), Some(self.folder.clone())));
            return trail;
        }
        let levels = parts(&self.folder);
        for i in 0..levels.len() {
            let path = levels[..=i].join("/");
            trail.push((folder_label(&path), Some(path)));
        }
        trail
    }

    /// The title of the header: the shown level, with the levels above it in front to go back to. Returns its right
    /// end.
    fn trail_ui(&mut self, ui: &Ui, th: &Theme, left: f32, right: f32, cy: f32) -> f32 {
        let trail = self.trail();
        let size = if TOUCH { 22.0 } else { 16.0 };
        let p = ui.painter();
        let last = trail.len() - 1;
        let galleys: Vec<_> = trail
            .iter()
            .enumerate()
            .map(|(i, (label, _))| {
                let (weight, ink) = if i == last {
                    (W::Semi, th.ink)
                } else {
                    (W::Medium, th.muted)
                };
                let mut job = egui::text::LayoutJob::simple_singleline(
                    label.clone(),
                    font(size, weight),
                    ink,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(0.0));
                p.layout_job(job)
            })
            .collect();
        let quiet =
            |text: &str| p.layout_no_wrap(text.to_owned(), font(size, W::Regular), th.muted);
        let (sep, gap) = (quiet("›"), quiet("…"));
        let sep_w = sep.size().x + 16.0;
        let widths: Vec<f32> = galleys.iter().map(|g| g.size().x).collect();
        let mut x = left;
        for (k, level) in crumb_levels(&widths, sep_w, gap.size().x, right - left)
            .into_iter()
            .enumerate()
        {
            if k > 0 {
                p.galley(
                    pos2(x + 8.0, cy - sep.size().y / 2.0),
                    sep.clone(),
                    th.muted,
                );
                x += sep_w;
            }
            let Some(i) = level else {
                p.galley(pos2(x, cy - gap.size().y / 2.0), gap.clone(), th.muted);
                x += gap.size().x;
                continue;
            };
            let galley = galleys[i].clone();
            let rect = Rect::from_min_size(
                pos2(x, cy - galley.size().y / 2.0),
                vec2(galley.size().x, galley.size().y),
            );
            if i < last {
                let hit = rect.expand2(vec2(6.0, 6.0));
                let resp = ui.interact(hit, ui.scope_id().with(("crumb", i)), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &trail[i].0)
                });
                if resp.hovered() {
                    p.rect_filled(hit, CornerRadius::same(8), th.hover());
                }
                if resp.clicked() {
                    self.in_trash = false;
                    match &trail[i].1 {
                        None => self.open_subjects(),
                        Some(folder) => self.folder.clone_from(folder),
                    }
                }
            }
            p.galley(rect.min, galley, th.ink);
            x = rect.right();
        }
        x
    }

    /// Start page of an empty library or folder: what can be created, as tiles, and at the top level the two ways to
    /// notebooks that already exist somewhere else. It fills the window a new user sees first (user report
    /// 2026-12-23: only one line of text stood there).
    fn start_page(
        &self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        below_recent: bool,
    ) -> Option<Action> {
        const TILE: egui::Vec2 = vec2(204.0, 132.0);
        const TILES: [(New, &str, &str, &str); 4] = [
            (
                New::Template,
                "r_addpage",
                "Notizbuch",
                "Papierseiten, liniert, kariert oder leer",
            ),
            (
                New::Endless,
                "r_endless",
                "Endlosheft",
                "Unbegrenzt, wächst beim Schreiben mit",
            ),
            (
                New::OpenPdf,
                "r_pdf",
                "PDF öffnen",
                "Direkt darauf schreiben und markieren",
            ),
            (
                New::Quick,
                "g_quick",
                "Schnelle Notiz",
                "Sofort losschreiben, später einsortieren",
            ),
        ];
        let mut act = None;
        let top = self.folder.is_empty();
        let room = ui.available_width() - 2.0 * PAD;
        let fit = ((room + GAP) / (TILE.x + GAP)).floor() as usize;
        let cols = match fit {
            0 | 1 => 1,
            2 | 3 => 2,
            _ => 4,
        };
        let rows = TILES.len().div_ceil(cols);
        let width = (cols as f32 * (TILE.x + GAP) - GAP).min(room);
        let tile = vec2((width + GAP) / cols as f32 - GAP, TILE.y);
        let left = ui.max_rect().left() + PAD + (room - width) / 2.0;
        let height = 72.0 + rows as f32 * (TILE.y + GAP) + if top { 84.0 } else { 0.0 };
        // A little above the middle; below "Zuletzt geöffnet" right after it.
        let free = ui.clip_rect().bottom() - ui.cursor().top() - height;
        ui.add_space(if below_recent {
            24.0
        } else {
            (free * 0.42).max(20.0)
        });
        let line = |ui: &mut Ui, height: f32, text: &str, size: f32, weight: W, ink: Color32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let g = ui
                .painter()
                .layout(crate::i18n::tx(text), font(size, weight), ink, room);
            ui.painter()
                .galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, ink);
        };
        let (title, hint) = if top {
            (
                "Womit möchtest du anfangen?",
                "Alles Weitere, auch Importe aus anderen Apps, findest du unter „Neu“.",
            )
        } else {
            (
                "Dieser Ordner ist noch leer",
                "Was du hier anlegst, liegt gleich in diesem Ordner.",
            )
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        line(ui, 30.0, title, 20.0, W::Semi, th.ink);
        line(ui, 42.0, hint, 13.0, W::Regular, th.muted);
        // Quick notes always go to their own inbox, so a folder does not offer them.
        let tiles: Vec<_> = TILES
            .into_iter()
            .filter(|(new, ..)| top || *new != New::Quick)
            .collect();
        for row in tiles.chunks(cols) {
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), TILE.y + GAP), Sense::hover());
            let row_w = row.len() as f32 * (tile.x + GAP) - GAP;
            let start = if rows == 1 {
                left + (width - row_w) / 2.0
            } else {
                left
            };
            for (i, (new, icon, title, hint)) in row.iter().enumerate() {
                let at = pos2(start + i as f32 * (tile.x + GAP), r.top());
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("start_tile", *icon))
                        .max_rect(Rect::from_min_size(at, tile)),
                );
                if crate::widgets::action_tile(&mut child, th, icons, tile, icon, title, hint)
                    .clicked()
                {
                    act = Some(Action::New(*new));
                }
            }
        }
        if top && cfg!(not(target_arch = "wasm32")) {
            use crate::widgets::Kind::Secondary;
            ui.add_space(12.0);
            line(
                ui,
                22.0,
                "Du hast schon Hefte auf einem anderen Gerät?",
                13.0,
                W::Medium,
                th.muted,
            );
            let mut ways = vec![(
                "r_folder",
                "Vorhandenen Ordner verknüpfen",
                Action::Locations,
            )];
            #[cfg(not(target_arch = "wasm32"))]
            if self.cloud == crate::onedrive_ui::CloudState::Off {
                ways.insert(0, ("r_cloud", "Cloud verbinden", Action::OneDrive));
            }
            let text_w = |text: &str| {
                let font = font(13.0, W::Medium);
                let text = crate::i18n::tx(text);
                ui.painter().layout_no_wrap(text, font, th.ink).size().x + 56.0
            };
            let total = ways.iter().map(|(_, label, _)| text_w(label)).sum::<f32>()
                + 8.0 * (ways.len() - 1) as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                for (icon, label, action) in ways {
                    if crate::widgets::button(ui, th, icons, Secondary, Some(icon), label, true)
                        .clicked()
                    {
                        act = Some(action);
                    }
                }
            });
        }
        act
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        compact: bool,
    ) -> Option<Action> {
        let mut act = None;
        let left = ui.max_rect().left() + PAD;
        let width = ui.available_width() - 2.0 * PAD;
        let cell_min = self.card_size.cell_min();
        let cols = ((width + GAP) / (cell_min + GAP)).floor().max(1.0) as usize;
        let cell = (width - GAP * (cols as f32 - 1.0)) / cols as f32;
        let q = self.query.to_lowercase();
        let search_on = q.trim().chars().count() >= 2 && !self.in_trash;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let raw = self.query.clone();
            self.drive_text_search(ui.ctx(), if search_on { &raw } else { "" });
        }

        if self.in_trash {
            let list = self.trashed.clone();
            if list.is_empty() {
                empty(ui, th, "Der Papierkorb ist leer.");
            } else if let Some(a) = self.trash_header(ui, th, list.len()) {
                act = Some(a);
            } else if compact {
                act = self.notebook_list(ui, th, icons, &list);
            } else {
                act = self.doc_grid(ui, th, icons, &list, left, cell, cols);
            }
            return act;
        }

        // List like `visibleDocs`: filter, folder (only this folder), search
        let mut list: Vec<Entry> = self
            .visible()
            .into_iter()
            .filter(|e| match self.chip {
                Chip::All => q.is_empty() && e.meta.folder == self.folder || !q.is_empty(),
                Chip::Fav => e.meta.extra.get("fav").and_then(|v| v.as_bool()) == Some(true),
                Chip::Quick => e.meta.folder == QUICK_FOLDER,
            })
            .filter(|e| q.is_empty() || e.meta.title.to_lowercase().contains(&q))
            .cloned()
            .collect();
        kritzel_core::library_sort::sort_notebooks_with_tabs(
            &mut list,
            self.sort,
            &self.tab_order,
            &self.pinned_tabs,
            |e| (&e.meta, !e.placeholder),
        );
        let mut folders = if self.chip == Chip::All && q.is_empty() {
            self.subfolders()
        } else if self.chip == Chip::Fav
            && q.is_empty()
            && !self.in_archive
            && self.folder.is_empty()
        {
            // Favorite folders appear in the "Favoriten" tab (non-archived ones), with their notebook count.
            let counts: Vec<(String, usize)> =
                self.counts(&self.visible(), false).into_iter().collect();
            let mut v: Vec<(String, usize)> = self
                .info
                .fav_folders
                .iter()
                .filter(|k| !self.is_arch(k) && k.as_str() != QUICK_FOLDER)
                .map(|k| {
                    let n = counts.iter().find(|(c, _)| c == k).map_or(0, |(_, n)| *n);
                    (k.clone(), n)
                })
                .collect();
            v.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            v
        } else {
            vec![]
        };
        kritzel_core::library_sort::sort_folders(&mut folders, self.sort, |(path, _)| path);
        if list.is_empty() && folders.is_empty() && !search_on {
            if self.scanning {
                empty(ui, th, "Wird geladen …");
                return act;
            }
            if self.chip == Chip::All && !self.in_archive {
                // Quick notes lie in their own inbox: opened lately, they still show here.
                let mut recent = false;
                if self.show_recent && !compact && self.folder.is_empty() {
                    let (shown, recent_act) = self.recent_row(ui, th, icons);
                    recent = shown;
                    act = recent_act;
                }
                return self.start_page(ui, th, icons, recent).or(act);
            }
            let msg = match self.chip {
                Chip::Fav => {
                    "Keine Favoriten. Wähle ein Heft und tippe auf den Stern, oder halte einen Ordner gedrückt und wähle „Zu Favoriten“."
                }
                Chip::Quick => {
                    "Hier liegen deine schnellen Notizen, bis du sie sortierst. Tippe auf „Schnelle Notiz“, schreib los und räume später auf."
                }
                Chip::All => {
                    "Das Archiv ist leer. Halte einen Ordner gedrückt und wähle „Archivieren“."
                }
            };
            empty(ui, th, msg);
            return act;
        }

        // Recently opened at the very top of the start page (only notebooks really opened; can be switched off).
        let mut showed_recent = false;
        if self.show_recent
            && !compact
            && self.folder.is_empty()
            && self.chip == Chip::All
            && q.is_empty()
            && !self.in_archive
        {
            let (shown, recent_act) = self.recent_row(ui, th, icons);
            showed_recent = shown;
            if recent_act.is_some() {
                act = recent_act;
            }
        }

        if compact {
            ui.add_space(8.0);
            for (path, _) in &folders {
                let (row, hit) = compact_row(ui, ("folder", path), true, th);
                let name = path.rsplit('/').next().unwrap_or(path);
                icons.paint(
                    ui.painter(),
                    row.left_center() + vec2(24.0, 0.0),
                    22.0,
                    "m_folderOpen",
                    self.folder_rgb(path),
                );
                compact_text(ui, th, row, name, "Ordner");
                if self.selecting() {
                    selection_mark(ui, row, self.selected_folders.contains(path), th);
                }
                if hit.clicked() {
                    if self.selecting() || ui.input(|i| i.modifiers.command) {
                        toggle(&mut self.selected_folders, path.clone());
                    } else {
                        self.folder = path.clone();
                        self.chip = Chip::All;
                    }
                }
                if let Some(action) = self.folder_menu(&hit, path, th) {
                    act = Some(action);
                }
            }
        } else if !folders.is_empty() {
            if showed_recent {
                // The number also tells "Folder" from "Folders", which German does not.
                let title = crate::i18n::plural(folders.len() as u64, "{} Ordner", "{} Ordner");
                header(ui, th, &title, 12.0);
            } else {
                // Without "Zuletzt geöffnet" above, the folders sit directly under the filter row.
                ui.add_space(8.0);
            }
            for row in folders.chunks(cols) {
                let (r, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), cell / 1.2 + GAP),
                    Sense::hover(),
                );
                for (i, (k, n)) in row.iter().enumerate() {
                    let tr = Rect::from_min_size(
                        pos2(left + i as f32 * (cell + GAP), r.top()),
                        vec2(cell, cell / 1.2),
                    );
                    let name = k.rsplit('/').next().unwrap_or(k).to_string();
                    let fav = self.info.fav_folders.contains(k);
                    let tile = folder_tile(ui, tr, &name, Some(*n), self.folder_rgb(k), fav, th, k);
                    let chosen = self.selected_folders.contains(k);
                    if chosen || self.selecting() {
                        selection_mark(ui, tr, chosen, th);
                    }
                    if tile.clicked() {
                        if self.selecting() || ui.input(|i| i.modifiers.command) {
                            toggle(&mut self.selected_folders, k.clone());
                        } else {
                            self.folder = k.clone();
                            // From the favorites tab into the folder: there all of the folder's notebooks apply again.
                            self.chip = Chip::All;
                        }
                    }
                    if let Some(a) = self.folder_menu(&tile, k, th) {
                        act = Some(a);
                    }
                }
            }
        }

        if !list.is_empty() {
            if !folders.is_empty() || showed_recent {
                let title = crate::i18n::plural(list.len() as u64, "{} Heft", "{} Hefte");
                header(ui, th, &title, 12.0);
            }
            let action = if compact {
                self.notebook_list(ui, th, icons, &list)
            } else {
                self.doc_grid(ui, th, icons, &list, left, cell, cols)
            };
            if action.is_some() {
                act = action;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if search_on && let Some(a) = self.text_results(ui, th) {
            act = Some(a);
        }
        if let Some(a) = self.sel_dialog_ui(ui.ctx(), th) {
            act = Some(a);
        }
        if act.is_none() && !self.queued.is_empty() {
            act = Some(self.queued.remove(0));
        }
        if let Some(a) = self.stack_popup_ui(ui.ctx(), th, icons) {
            act = Some(a);
        }
        if let Some(a) = self.confirm_folder_delete(ui.ctx(), th) {
            act = Some(a);
        }
        if let Some(a) = self.merge_dialog(ui.ctx()) {
            act = Some(a);
        }
        act
    }

    /// Is the notebook in an archived folder? Archived notebooks can only be viewed, as in the legacy Android app.
    pub fn is_archived_folder(&self, folder: &str) -> bool {
        !folder.is_empty() && self.is_arch(folder)
    }

    /// A library dialog is open (stack, delete, merge).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))] // only the Android back key
    pub fn dialog_open(&self) -> bool {
        self.stack_popup.is_some() || self.confirm_delete.is_some() || self.merge_title.is_some()
    }

    /// Android back key: one level back (selection, trash, search, folder, filter). `false`: start page, nothing left
    /// to do.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))] // only the Android back key
    pub fn back(&mut self) -> bool {
        if self.selecting() {
            self.clear_selection();
        } else if self.in_trash {
            self.in_trash = false;
        } else if !self.query.is_empty() {
            self.query.clear();
        } else if !self.folder.is_empty() {
            self.folder = self
                .folder
                .rsplit_once('/')
                .map_or(String::new(), |(parent, _)| parent.to_string());
        } else if self.chip != Chip::All {
            self.chip = Chip::All;
        } else if self.in_archive {
            self.in_archive = false;
        } else if !self.in_subjects && self.has_subjects() {
            self.open_subjects();
        } else {
            return false;
        }
        true
    }

    /// Start-page overview showing every subject/storage location like a folder (grid of folder tiles in classic
    /// view, compact folder rows in OneNote view).
    fn subjects_body(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        compact: bool,
    ) -> Option<Action> {
        let mut act = None;
        let left = ui.max_rect().left() + PAD;
        let width = ui.available_width() - 2.0 * PAD;
        let cols = ((width + GAP) / (CELL_MIN + GAP)).floor().max(1.0) as usize;
        let cell = (width - GAP * (cols as f32 - 1.0)) / cols as f32;
        let subjects = self.subjects.clone();
        ui.add_space(8.0);
        if compact {
            for (index, subject) in subjects.iter().enumerate() {
                let key = subject.id.as_deref().unwrap_or("__default__");
                let (row, hit) = compact_row(ui, ("subject", key), true, th);
                let col = subject_rgb(index, self.folder_palette.as_deref());
                icons.paint(
                    ui.painter(),
                    row.left_center() + vec2(24.0, 0.0),
                    22.0,
                    if subject.nextcloud {
                        "a_cloud"
                    } else {
                        "m_folderOpen"
                    },
                    col,
                );
                let display_name = if subject.id.is_none() {
                    crate::i18n::tx(&subject.name)
                } else {
                    subject.name.clone()
                };
                let count_text = self
                    .subject_counts
                    .get(&subject.id)
                    .map(|&n| crate::i18n::plural(n as u64, "{} Heft", "{} Hefte"));
                let detail = match (count_text, subject.detail.is_empty()) {
                    (Some(c), false) => format!("{c} · {}", crate::i18n::tx(&subject.detail)),
                    (Some(c), true) => c,
                    (None, false) => crate::i18n::tx(&subject.detail),
                    (None, true) => crate::i18n::t("Fach").to_string(),
                };
                compact_text(ui, th, row, &display_name, &detail);
                if self.active_subject == subject.id {
                    ui.painter()
                        .circle_filled(row.right_center() - vec2(18.0, 0.0), 4.5, th.acc);
                }
                if hit.clicked() {
                    act = Some(Action::SelectLocation(subject.id.clone()));
                }
                egui::Popup::context_menu(&hit).app_menu().show(|ui| {
                    if ui.button(crate::i18n::t("Öffnen")).clicked() {
                        act = Some(Action::SelectLocation(subject.id.clone()));
                        ui.close();
                    }
                    if ui.button(crate::i18n::t("Fächer verwalten …")).clicked() {
                        act = Some(Action::Locations);
                        ui.close();
                    }
                });
            }
            return act;
        }
        let tile_height = cell / 1.2;
        for (row_idx, row) in subjects.chunks(cols).enumerate() {
            let (r, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), tile_height + GAP),
                Sense::hover(),
            );
            for (i, subject) in row.iter().enumerate() {
                let idx = row_idx * cols + i;
                let tr = Rect::from_min_size(
                    pos2(left + i as f32 * (cell + GAP), r.top()),
                    vec2(cell, tile_height),
                );
                let key = format!("subject:{}", subject.id.as_deref().unwrap_or("__default__"));
                let display_name = if subject.id.is_none() {
                    crate::i18n::tx(&subject.name)
                } else {
                    subject.name.clone()
                };
                let count = self.subject_counts.get(&subject.id).copied();
                let tile = folder_tile(
                    ui,
                    tr,
                    &display_name,
                    count,
                    subject_rgb(idx, self.folder_palette.as_deref()),
                    false,
                    th,
                    &key,
                );
                if subject.nextcloud {
                    icons.paint(
                        ui.painter(),
                        pos2(tr.left() + 0.12 * tr.width(), tr.top() + 0.11 * tr.height()),
                        (0.095 * tr.height()).clamp(13.0, 18.0),
                        "a_cloud",
                        Color32::WHITE.gamma_multiply(0.92),
                    );
                }
                if self.active_subject == subject.id {
                    ui.painter().circle_filled(
                        pos2(tr.right() - 18.0, tr.top() + 0.42 * tr.height()),
                        5.0,
                        Color32::WHITE.gamma_multiply(0.92),
                    );
                }
                let tile = if subject.detail.is_empty() {
                    tile
                } else {
                    tile.on_hover_text(crate::i18n::tx(&subject.detail))
                };
                if tile.clicked() {
                    act = Some(Action::SelectLocation(subject.id.clone()));
                }
                egui::Popup::context_menu(&tile).app_menu().show(|ui| {
                    if ui.button(crate::i18n::t("Öffnen")).clicked() {
                        act = Some(Action::SelectLocation(subject.id.clone()));
                        ui.close();
                    }
                    if ui.button(crate::i18n::t("Fächer verwalten …")).clicked() {
                        act = Some(Action::Locations);
                        ui.close();
                    }
                });
            }
        }
        act
    }

    /// Selection mode active (at least one notebook or folder selected).
    pub fn selecting(&self) -> bool {
        !self.selected.is_empty() || !self.selected_folders.is_empty()
    }

    /// Selects the notebook with this title, as a tap on its mark does.
    #[cfg(test)]
    pub(crate) fn select_for_test(&mut self, title: &str) {
        let entry = self.entries.iter().find(|e| e.meta.title == title);
        self.selected.insert(entry.expect(title).path.clone());
    }

    #[cfg(test)]
    pub(crate) fn show_trash_for_test(&mut self) {
        self.in_trash = true;
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.selected_folders.clear();
        self.merge_title = None;
    }

    /// Selected notebooks in order of creation (like Android when merging).
    fn selected_entries(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| self.selected.contains(&e.path))
            .collect();
        list.sort_by_key(|e| e.meta.created);
        list
    }

    /// Selection bar like Android's TopAppBar in selection mode: close, count and actions.
    fn selection_bar(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<Action> {
        if cfg!(target_os = "android") {
            return self.selection_bar_touch(ui, bar, th, icons);
        }
        // Selected notebooks that no longer exist (moved, deleted) are dropped.
        let known: BTreeSet<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        self.selected.retain(|p| known.contains(p));
        if !self.selecting() {
            return None;
        }
        ui.painter()
            .rect_filled(bar, CornerRadius::ZERO, th.surface2);
        let docs = self.selected_entries();
        let paths: Vec<PathBuf> = docs.iter().map(|e| e.path.clone()).collect();
        let ids: Vec<String> = docs.iter().map(|e| e.meta.id.clone()).collect();
        let all_fav = docs
            .iter()
            .all(|e| e.meta.extra.get("fav").and_then(|v| v.as_bool()) == Some(true))
            && self
                .selected_folders
                .iter()
                .all(|f| self.info.fav_folders.contains(f));
        let folders: Vec<String> = self.selected_folders.iter().cloned().collect();
        let only_docs = folders.is_empty();
        let only_folders = docs.is_empty();
        let notes = docs.iter().any(|e| markdown_files::is_note(&e.meta.id));
        let all_archived = folders.iter().all(|f| self.restores_from_archive(f));
        let targets = self.all_folders();
        let count = docs.len() + folders.len();
        let mut act = None;
        let mut close = false;
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(PAD - 8.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 8.0;
        if crate::widgets::icon_button(ui, th, icons, "r_close", false, "Auswahl beenden").clicked()
        {
            close = true;
        }
        ui.label(
            egui::RichText::new(crate::i18n::trs(format!("{count} ausgewählt")))
                .font(font(15.0, W::Semi))
                .color(th.ink),
        );
        ui.add_space(8.0);
        // Too narrow for the names: the same actions as icons with their name as a tooltip.
        let named = bar.width() >= 760.0;
        let tool = |ui: &mut Ui, icons: &mut Icons, icon: &'static str, label: &str| {
            if named {
                let kind = crate::widgets::Kind::Secondary;
                crate::widgets::button(ui, th, icons, kind, Some(icon), label, true)
            } else {
                crate::widgets::icon_button(ui, th, icons, icon, false, label)
            }
        };
        if only_docs
            && !notes
            && docs.len() >= 2
            && tool(ui, icons, "r_group", "Zusammenfügen …").clicked()
        {
            self.merge_title = Some(String::new());
        }
        let fav_label = if all_fav {
            "Aus Favoriten entfernen"
        } else {
            "Zu Favoriten"
        };
        if tool(ui, icons, "m_star", fav_label).clicked() {
            act = Some(SelectionAction::Favorite(
                paths.clone(),
                folders.clone(),
                !all_fav,
            ));
        }
        if only_docs {
            if tool(ui, icons, "r_dup", "Duplizieren").clicked() {
                act = Some(SelectionAction::Duplicate(paths.clone()));
            }
            let to = tool(ui, icons, "r_folder", "In Ordner verschieben");
            if tool(ui, icons, "r_del", "In den Papierkorb").clicked() {
                act = Some(SelectionAction::Trash(ids.clone()));
            }
            let frame = egui::Frame::popup(ui.style())
                .fill(th.surface)
                .stroke(Stroke::new(1.0, th.line2))
                .corner_radius(12)
                .inner_margin(6);
            egui::Popup::menu(&to).app_menu().frame(frame).show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(260.0);
                let top = crate::i18n::t("Oberste Ebene").to_owned();
                let rows = std::iter::once((top, String::new()))
                    .chain(targets.iter().map(|f| (f.replace('/', " › "), f.clone())));
                let area = egui::ScrollArea::vertical().max_height(320.0);
                crate::wheel_scroll::vertical(ui, "selection_move", area, |ui| {
                    for (label, folder) in rows {
                        if crate::new_menu::row(
                            ui,
                            th,
                            icons,
                            "r_folder",
                            &label,
                            crate::new_menu::Extra::default(),
                        )
                        .clicked()
                        {
                            act = Some(SelectionAction::Move(paths.clone(), folder));
                            ui.close();
                        }
                    }
                });
            });
        }
        if only_folders {
            let label = if all_archived {
                "Aus dem Archiv holen"
            } else {
                "Archivieren"
            };
            if tool(ui, icons, "lib_arch", label).clicked() {
                act = Some(SelectionAction::Archive(folders.clone(), !all_archived));
            }
        }
        if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.merge_title.is_none() {
            self.clear_selection();
        }
        act.map(Action::Selection)
    }

    /// "Hefte zusammenfügen" (merge notebooks) dialog like Android: name, hint about the order, originals stay.
    fn merge_dialog(&mut self, ctx: &egui::Context) -> Option<Action> {
        let count = self.selected_entries().len();
        let paths: Vec<PathBuf> = self
            .selected_entries()
            .iter()
            .map(|e| e.path.clone())
            .collect();
        let title = self.merge_title.as_mut()?;
        let mut act = None;
        let mut close = false;
        let modal = crate::material::modal(ctx, egui::Id::unique("kritzel_merge"), |ui| {
            ui.set_width(400.0);
            ui.heading(crate::i18n::t("Hefte zusammenfügen"));
            ui.add_space(6.0);
            ui.label(crate::i18n::trs(format!(
                "Die {count} Hefte werden in der Reihenfolge ihrer Erstellung zu einem neuen Heft verbunden. Die Originale bleiben erhalten."
            )));
            ui.add_space(8.0);
            let field = ui.add(
                egui::TextEdit::singleline(title)
                    .hint_text(crate::i18n::t("Zusammengefügt"))
                    .desired_width(f32::INFINITY),
            );
            field.request_focus();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::t("Zusammenfügen")).clicked() || enter {
                    act = Some(Action::Selection(SelectionAction::Merge(
                        paths.clone(),
                        title.clone(),
                    )));
                    close = true;
                }
                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.merge_title = None;
        }
        act
    }

    /// Folder context menu like Android's selection bar for folders: rename, move, color,
    /// favorite, archive and delete. The rules live in the core (`library::relocate_folder` etc.).
    fn folder_menu(&mut self, resp: &egui::Response, path: &str, th: &Theme) -> Option<Action> {
        let key = format!("ordner:{path}");
        let leaf = path.rsplit('/').next().unwrap_or(path).to_string();
        // Tablet like the legacy Android app: a long press selects the folder, the bar at the top offers the actions.
        if cfg!(target_os = "android") {
            if resp.long_touched() {
                toggle(&mut self.selected_folders, path.to_string());
            }
            return None;
        }
        if resp.secondary_clicked() || resp.long_touched() {
            self.rename = Some((key.clone(), leaf.clone()));
        }
        let mut act = None;
        let fav = self.info.fav_folders.contains(path);
        let archived = self.restores_from_archive(path);
        let parent = path.rsplit_once('/').map_or("", |(p, _)| p).to_string();
        let targets: Vec<String> = self
            .every_folder()
            .into_iter()
            .filter(|f| !kritzel_core::library::in_folder_tree(f, path) && *f != parent)
            .collect();
        let own = self.colors.get(path).filter(|e| !e.gone).cloned();
        let all: Vec<String> = self.every_folder();
        let all_refs: Vec<&str> = all.iter().map(String::as_str).collect();
        let tint = folders::tint(path, &self.colors, Some(&all_refs));
        egui::Popup::context_menu(resp)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(240.0);
                if ui.button(crate::i18n::t("Öffnen")).clicked() {
                    self.folder = path.to_string();
                    ui.close();
                }
                if ui
                    .button(crate::i18n::t("Auswählen"))
                    .on_hover_text(crate::i18n::t("Auch mit Strg-Klick"))
                    .clicked()
                {
                    self.selected_folders.insert(path.to_string());
                    ui.close();
                }
                ui.separator();
                let rename = self
                    .rename
                    .get_or_insert_with(|| (key.clone(), leaf.clone()));
                if rename.0 != key {
                    *rename = (key.clone(), leaf.clone());
                }
                ui.horizontal(|ui| {
                    let field =
                        ui.add(egui::TextEdit::singleline(&mut rename.1).desired_width(160.0));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(crate::i18n::t("Umbenennen")).clicked() || enter {
                        act = Some(Action::FolderRename(path.to_string(), rename.1.clone()));
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::t("Verschieben nach"), |ui| {
                    if ui
                        .add_enabled(
                            !parent.is_empty(),
                            egui::Button::new(crate::i18n::t("Oberste Ebene")),
                        )
                        .clicked()
                    {
                        act = Some(Action::FolderMove(path.to_string(), String::new()));
                        ui.close();
                    }
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for target in &targets {
                                if ui.button(target).clicked() {
                                    act =
                                        Some(Action::FolderMove(path.to_string(), target.clone()));
                                    ui.close();
                                }
                            }
                        });
                });
                let palette = self.folder_palette.clone();
                let palette = palette.as_deref();
                ui.menu_button(crate::i18n::t("Ordnerfarbe"), |ui| {
                    let accent = own.as_ref().map_or(-1, |e| e.accent);
                    let color = own.as_ref().map_or(-1, |e| e.color);
                    ui.label(egui::RichText::new(crate::i18n::t("Farbe")).color(th.muted));
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(color < 0, crate::i18n::t("Wie Oberordner"))
                            .on_hover_text(crate::i18n::t(
                                "Ohne eigene Farbe: wie der Oberordner, sonst Standardfarbe",
                            ))
                            .clicked()
                        {
                            act = Some(Action::FolderColor(path.to_string(), -1, accent));
                        }
                    });
                    ui.horizontal(|ui| {
                        for i in 0..folders::base_count(palette) {
                            if swatch(ui, folders::base_rgb(i, palette), color == i as i64, th)
                                .on_hover_text(crate::i18n::tx(&folders::base_name(i, palette)))
                                .clicked()
                            {
                                act = Some(Action::FolderColor(path.to_string(), i as i64, accent));
                            }
                        }
                    });
                    ui.label(egui::RichText::new(crate::i18n::t("Stufe")).color(th.muted));
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(accent < 0, crate::i18n::t("Auto"))
                            .clicked()
                        {
                            act = Some(Action::FolderColor(path.to_string(), color, -1));
                        }
                        let base = tint.base.max(0) as usize;
                        for (step, name) in folders::STEP_NAMES.iter().enumerate() {
                            if swatch(
                                ui,
                                folders::shade_in(base, step, palette),
                                accent == step as i64,
                                th,
                            )
                            .on_hover_text(*name)
                            .clicked()
                            {
                                act =
                                    Some(Action::FolderColor(path.to_string(), color, step as i64));
                            }
                        }
                    });
                });
                let fav_label = if fav {
                    "Aus Favoriten entfernen"
                } else {
                    "Zu Favoriten"
                };
                if ui.button(crate::i18n::tx(fav_label)).clicked() {
                    act = Some(Action::FolderFlag(
                        path.to_string(),
                        kritzel_core::library::FolderFlag::Favorite,
                        !fav,
                    ));
                    ui.close();
                }
                let arch_label = if archived {
                    "Aus dem Archiv holen"
                } else {
                    "Archivieren"
                };
                if ui.button(crate::i18n::tx(arch_label)).clicked() {
                    act = Some(Action::FolderFlag(
                        path.to_string(),
                        kritzel_core::library::FolderFlag::Archived,
                        !archived,
                    ));
                    ui.close();
                }
                ui.separator();
                if ui
                    .button(egui::RichText::new(crate::i18n::t("Ordner löschen …")).color(th.err))
                    .clicked()
                {
                    self.confirm_delete = Some(path.to_string());
                    ui.close();
                }
            });
        act
    }

    /// Stack opened (legacy Android app `stackPopup`): the task's title at the top, below it all notebooks side by side
    /// with labels (tasks, solved, corrected); a click opens the notebook.
    fn stack_popup_ui(
        &mut self,
        ctx: &egui::Context,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<Action> {
        let members = self.stack_popup.clone()?;
        let metas: Vec<&kritzel_core::DocMeta> = members.iter().map(|e| &e.meta).collect();
        let head = members
            .iter()
            .find(|e| {
                kritzel_core::notebook_new::role(&e.meta) == kritzel_core::notebook_new::Role::Task
            })
            .unwrap_or(&members[0])
            .meta
            .title
            .clone();
        let mut act = None;
        let mut close = false;
        let width = (ctx.content_rect().width() * 0.92).min(1000.0);
        let modal = crate::material::modal(ctx, egui::Id::unique("kritzel_stack"), |ui| {
            ui.set_width(width);
            ui.heading(crate::i18n::tx(&head));
            ui.add_space(8.0);
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for (i, e) in members.iter().enumerate() {
                        let (r, _) = ui.allocate_exact_size(
                            vec2(210.0, CARD_H + FOLDER_LINE + 30.0),
                            Sense::hover(),
                        );
                        ui.painter().text(
                            r.left_top() + vec2(8.0, 2.0),
                            egui::Align2::LEFT_TOP,
                            kritzel_core::notebook_new::caption(&metas, i),
                            font(15.0, W::Semi),
                            th.muted,
                        );
                        let card = Rect::from_min_size(
                            r.left_top() + vec2(0.0, 28.0),
                            vec2(210.0, CARD_H + FOLDER_LINE),
                        );
                        if let Some(a) = self.card(ui, th, icons, e, card) {
                            act = Some(a);
                        }
                        ui.add_space(16.0);
                    }
                });
            });
            ui.add_space(8.0);
            if ui.button(crate::i18n::t("Schliessen")).clicked() {
                close = true;
            }
        });
        if act.is_some() || close || modal.should_close() {
            self.stack_popup = None;
        }
        act
    }

    /// Confirmation like Android: the notebooks stay and end up in the parent folder.
    fn confirm_folder_delete(&mut self, ctx: &egui::Context, th: &Theme) -> Option<Action> {
        let path = self.confirm_delete.clone()?;
        let leaf = path.rsplit('/').next().unwrap_or(&path).to_string();
        let mut act = None;
        let mut close = false;
        let modal = crate::material::modal(ctx, egui::Id::unique("kritzel_delete_folder"), |ui| {
            ui.set_width(380.0);
            ui.heading(crate::i18n::trs(format!("Ordner „{leaf}“ löschen?")));
            ui.add_space(6.0);
            ui.label(crate::i18n::t(
                "Die Hefte darin werden nicht gelöscht. Sie landen im übergeordneten Ordner.",
            ));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui
                    .button(egui::RichText::new(crate::i18n::t("Ordner löschen")).color(th.err))
                    .clicked()
                {
                    act = Some(Action::FolderDelete(path.clone()));
                    close = true;
                }
                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.confirm_delete = None;
        }
        act
    }

    /// Preview height of a card with width `width`. Same size: always 222. Document format: aspect ratio
    /// of the first page, limited to 0.45 to 1.5 of the width (very long or wide pages do not break the grid).
    fn thumb_height(&self, e: &Entry, width: f32) -> f32 {
        let w = width - 2.0 * COVER_INSET;
        let same = self.card_size.thumb_h();
        match e.meta.pages.first() {
            Some(p)
                if self.preview_format
                    && p.endless != Some(true)
                    && p.w.is_finite()
                    && p.h.is_finite()
                    && p.w > 0.0
                    && p.h > 0.0 =>
            {
                (w * (p.h / p.w) as f32).clamp(w * 0.45, w * 1.5)
            }
            _ => same,
        }
    }

    /// Card height without the folder row.
    fn card_height(&self, e: &Entry, width: f32) -> f32 {
        self.card_size.card_h() - self.card_size.thumb_h() + self.thumb_height(e, width)
    }

    #[allow(clippy::too_many_arguments)]
    fn doc_grid(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        list: &[Entry],
        left: f32,
        cell: f32,
        cols: usize,
    ) -> Option<Action> {
        let mut act = None;
        // A task sheet and its solution notebooks lie together as a stack (core `notebook_new::stacks`).
        let metas: Vec<&kritzel_core::DocMeta> = list.iter().map(|e| &e.meta).collect();
        let groups: Vec<Vec<Entry>> = kritzel_core::notebook_new::stacks(&metas, self.stack_front)
            .into_iter()
            .map(|g| g.into_iter().map(|i| list[i].clone()).collect())
            .collect();
        for row in groups.chunks(cols) {
            let folder_line = if row.iter().any(|g| !g[0].meta.folder.is_empty()) {
                FOLDER_LINE
            } else {
                0.0
            };
            // In document format each card is as tall as its preview; the row as tall as the tallest.
            let h = row
                .iter()
                .map(|g| self.card_height(&g[0], cell))
                .fold(0.0, f32::max)
                + folder_line;
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), h + GAP), Sense::hover());
            for (i, g) in row.iter().enumerate() {
                let cr = Rect::from_min_size(
                    pos2(left + i as f32 * (cell + GAP), r.top()),
                    vec2(cell, self.card_height(&g[0], cell) + folder_line),
                );
                // Cards behind: 7 dp to the right and 4 dp up per depth (in the app additionally rotated by 2.5°)
                for depth in (1..=g.len().saturating_sub(1).min(2)).rev() {
                    let br = cr.translate(vec2(7.0 * depth as f32, -4.0 * depth as f32));
                    ui.painter().rect(
                        br,
                        CornerRadius::same(24),
                        th.surface,
                        Stroke::new(0.5, th.line),
                        StrokeKind::Inside,
                    );
                }
                match self.card(ui, th, icons, &g[0], cr) {
                    // A click on a stack shows all its notebooks instead of only the front one.
                    Some(Action::Open(_)) if g.len() > 1 => self.stack_popup = Some(g.clone()),
                    Some(a) => act = Some(a),
                    None => {}
                }
            }
        }
        act
    }

    /// Notebook card like `DocCard`: radius 24, border 0.5 dp, preview 222 dp (radius 12), badges, title and date.
    fn card(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        e: &Entry,
        r: Rect,
    ) -> Option<Action> {
        self.card_with(ui, th, icons, e, r, true)
    }

    /// Row "Zuletzt geöffnet" (recently opened) at the top of the start page: the notebooks this device
    /// really opened, newest first, each with its folder path. Returns `(shown, action)`.
    fn recent_row(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) -> (bool, Option<Action>) {
        let mut act = None;
        let recent = self.recent_entries();
        let (card_h, recent_w) = (self.card_size.card_h(), self.card_size.recent_w());
        if recent.is_empty() {
            return (false, None);
        }
        {
            header(ui, th, "Zuletzt geöffnet", 4.0);
            // Tablet: the row scrolls only on a horizontal swipe. A vertical swipe over the cards
            // scrolls the page as in the legacy Android app (otherwise the row swallows every drag).
            let mut area = egui::ScrollArea::horizontal().id_salt("recent");
            let swipe_id = ui.scope_id().with("recent_swipe");
            let row = Rect::from_min_size(
                ui.cursor().min,
                vec2(ui.available_width(), card_h + RECENT_BELOW),
            );
            if cfg!(target_os = "android") {
                use egui::scroll_area::ScrollSource;
                let (mut offset, mut start, mut horizontal): (f32, Option<Pos2>, Option<bool>) = ui
                    .data(|d| d.get_temp(swipe_id))
                    .unwrap_or((0.0, None, None));
                let (down, pos, delta) = ui.input(|i| {
                    (
                        i.pointer.any_down(),
                        i.pointer.latest_pos(),
                        i.pointer.delta(),
                    )
                });
                if down {
                    if start.is_none()
                        && let Some(p) = pos.filter(|p| row.contains(*p))
                    {
                        start = Some(p);
                        horizontal = None;
                    }
                    if let (Some(s), Some(p)) = (start, pos) {
                        let total = p - s;
                        if horizontal.is_none() && total.length() > 10.0 {
                            horizontal = Some(total.x.abs() > total.y.abs());
                        }
                        if horizontal == Some(true) {
                            offset = (offset - delta.x).max(0.0);
                        }
                    }
                } else {
                    start = None;
                    horizontal = None;
                }
                ui.data_mut(|d| d.insert_temp(swipe_id, (offset, start, horizontal)));
                area = area
                    .scroll_source(ScrollSource::MOUSE_WHEEL | ScrollSource::SCROLL_BAR)
                    .horizontal_scroll_offset(offset);
            }
            // Thin bar in a muted color below the folder paths instead of egui's 10 point bar in the text color
            // (almost white in the dark mode), only while the pointer is over the row.
            let output = ui
                .scope(|ui| {
                    ui.spacing_mut().scroll = egui::style::ScrollStyle {
                        bar_width: 6.0,
                        floating_width: 3.0,
                        foreground_color: false,
                        dormant_background_opacity: 0.0,
                        active_background_opacity: 0.0,
                        interact_background_opacity: 0.0,
                        ..egui::style::ScrollStyle::floating()
                    };
                    let w = &mut ui.visuals_mut().widgets;
                    w.inactive.bg_fill = th.muted.gamma_multiply(0.45);
                    w.hovered.bg_fill = th.muted.gamma_multiply(0.8);
                    w.active.bg_fill = th.muted;
                    let row = |ui: &mut Ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(PAD);
                            for e in &recent {
                                let (r, _) = ui.allocate_exact_size(
                                    vec2(recent_w, card_h + RECENT_BELOW),
                                    Sense::hover(),
                                );
                                let card = Rect::from_min_size(r.min, vec2(recent_w, card_h));
                                if let Some(a) = self.card_with(ui, th, icons, e, card, false) {
                                    act = Some(a);
                                }
                                if !e.meta.folder.is_empty() {
                                    self.folder_crumbs(
                                        ui,
                                        th,
                                        &e.meta.folder,
                                        pos2(r.left(), card.bottom() + 12.0),
                                        recent_w,
                                    );
                                }
                                ui.add_space(18.0 - ui.spacing().item_spacing.x);
                            }
                        });
                    };
                    // Desktop: wheel and touchpad like everywhere else (`wheel_scroll`); the tablet keeps its own
                    // swipe handling above.
                    if cfg!(target_os = "android") {
                        area.show(ui, row)
                    } else {
                        crate::wheel_scroll::horizontal(ui, "recent", area, row)
                    }
                })
                .inner;
            if cfg!(target_os = "android") {
                // The row's extent (end of the cards) limits the offset.
                let max = (output.content_size.x - output.inner_rect.width()).max(0.0);
                ui.data_mut(|d| {
                    if let Some((offset, s, h)) =
                        d.get_temp::<(f32, Option<Pos2>, Option<bool>)>(swipe_id)
                    {
                        d.insert_temp(swipe_id, (offset.min(max), s, h));
                    }
                });
            }
        }
        (true, act)
    }

    /// Folder path below a card in "Zuletzt geöffnet" like the legacy Android app: the levels with a color dot,
    /// separated by ›. Never wider than the card: a long path keeps its first and last level (see
    /// [`crumb_levels`]), a name that still does not fit ends in "…".
    fn folder_crumbs(&self, ui: &Ui, th: &Theme, folder: &str, at: Pos2, max_w: f32) {
        const DOT: f32 = 9.0 + 5.0;
        let parts: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return;
        }
        let f = font(11.0, W::Medium);
        let end = at.x + max_w;
        let p = ui.painter().with_clip_rect(
            Rect::from_min_max(pos2(at.x, at.y - 10.0), pos2(end, at.y + 10.0))
                .intersect(ui.clip_rect()),
        );
        let galley = |s: &str| p.layout_no_wrap(s.to_owned(), f.clone(), th.muted);
        let sep = galley(" › ");
        let gap = galley("…");
        let names: Vec<String> = parts.iter().map(|s| folder_label(s)).collect();
        let widths: Vec<f32> = names.iter().map(|s| DOT + galley(s).size().x).collect();
        let mut x = at.x + 2.0;
        for (k, level) in crumb_levels(&widths, sep.size().x, gap.size().x, end - x)
            .into_iter()
            .enumerate()
        {
            if k > 0 {
                p.galley(pos2(x, at.y - sep.size().y / 2.0), sep.clone(), th.muted);
                x += sep.size().x;
            }
            let Some(i) = level else {
                p.galley(pos2(x, at.y - gap.size().y / 2.0), gap.clone(), th.muted);
                x += gap.size().x;
                continue;
            };
            p.circle_filled(
                pos2(x + 4.5, at.y),
                4.5,
                self.folder_rgb(&parts[..=i].join("/")),
            );
            x += DOT;
            let mut job =
                egui::text::LayoutJob::simple_singleline(names[i].clone(), f.clone(), th.muted);
            job.wrap = egui::text::TextWrapping::truncate_at_width((end - x).max(0.0));
            let g = p.layout_job(job);
            p.galley(pos2(x, at.y - g.size().y / 2.0), g.clone(), th.muted);
            x += g.size().x;
        }
    }

    fn card_with(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        e: &Entry,
        r: Rect,
        show_folder: bool,
    ) -> Option<Action> {
        let resp = ui.interact(r, ui.scope_id().with(("card", &e.meta.id)), Sense::click());
        if !ui.is_rect_visible(r) {
            return None;
        }
        let note = markdown_files::is_note(&e.meta.id);
        let r = if resp.is_pointer_button_down_on() {
            r.shrink2(r.size() * 0.02)
        } else {
            r
        };
        if th.is_expressive() {
            ui.painter().add(
                egui::epaint::Shadow {
                    offset: [0, 3],
                    blur: 12,
                    spread: 0,
                    color: Color32::from_black_alpha(if th.dark { 42 } else { 18 }),
                }
                .as_shape(r, CornerRadius::same(24)),
            );
        }
        let card_stroke = if th.is_expressive() && resp.hovered() {
            Stroke::new(1.5, th.acc.gamma_multiply(0.55))
        } else if th.is_expressive() {
            Stroke::new(1.0, th.line)
        } else {
            Stroke::new(0.5, th.line)
        };
        ui.painter().rect(
            r,
            CornerRadius::same(24),
            th.surface,
            card_stroke,
            StrokeKind::Inside,
        );
        // Preview: fixed box, or (document format) in aspect ratio; never taller than the card allows.
        let thumb_h = self
            .thumb_height(e, r.width())
            .min(r.height() - (CARD_H - THUMB_H));
        let thumb = Rect::from_min_size(
            r.min + vec2(COVER_INSET, COVER_INSET),
            vec2(r.width() - 2.0 * COVER_INSET, thumb_h),
        );
        ui.painter()
            .rect_filled(thumb, CornerRadius::same(12), Color32::WHITE);
        if e.placeholder {
            let p = ui.painter();
            icons.paint(
                p,
                thumb.center() - vec2(0.0, 12.0),
                40.0,
                "a_cloud",
                th.muted,
            );
            p.text(
                thumb.center() + vec2(0.0, 22.0),
                Align2::CENTER_CENTER,
                crate::i18n::t("Nur in der Nextcloud · antippen lädt"),
                font(12.0, W::Regular),
                th.muted,
            );
        } else if note {
            self.request_note_thumb(ui.ctx(), e);
            if let Some(lines) = self.note_thumbs.get(&e.meta.id) {
                paint_note(
                    &ui.painter().with_clip_rect(thumb.intersect(ui.clip_rect())),
                    thumb,
                    lines,
                );
            }
        } else {
            // Asynchronous preview: reads ZIP, PDF and images off the UI thread and caches strokes on GPU.
            let _ = self
                .previews
                .paint(ui, &e.meta, &e.path, thumb, self.preview_format);
        }
        let p = ui.painter();
        let badge_bg = th.surface.gamma_multiply(0.92);
        // top left: star, conflict, quick note
        let fav = e.meta.extra.get("fav").and_then(|v| v.as_bool()) == Some(true);
        let mut bx = thumb.left() + 6.0;
        if fav {
            icons.paint(
                p,
                pos2(thumb.left() + 20.0, thumb.top() + 20.0),
                24.0,
                "lib_star",
                th.star,
            );
            bx += 32.0;
        }
        if self.conflict_ids.contains(&e.meta.id) || !e.copies.is_empty() {
            let c = pos2(bx + 13.0, thumb.top() + 19.0);
            p.circle_filled(
                c,
                13.0,
                Color32::from_rgba_unmultiplied(0xFF, 0xF3, 0xE0, 242),
            );
            icons.paint(p, c, 16.0, "lib_warn", Color32::from_rgb(0xE6, 0x51, 0x00));
            bx += 32.0;
        }
        if e.meta.extra.get("quick").is_some() && e.meta.folder == QUICK_FOLDER {
            let c = pos2(bx + 13.0, thumb.top() + 19.0);
            p.circle_filled(c, 13.0, badge_bg);
            icons.paint(p, c, 18.0, "g_quick", th.muted);
            bx += 32.0;
        }
        // "Neu von anderen" (Git): a green pill that opens the change view.
        let mut incoming_clicked = false;
        if self.git_incoming.contains_key(&e.path) && !self.in_trash && !self.selecting() {
            let label = crate::i18n::t("Neu von anderen");
            let tw = p
                .layout_no_wrap(label.into(), font(12.0, W::Semi), Color32::WHITE)
                .size()
                .x;
            let pill = Rect::from_min_size(
                pos2(bx, thumb.top() + 6.0),
                vec2(8.0 + 16.0 + 4.0 + tw + 10.0, 26.0),
            )
            .intersect(thumb);
            let hit = ui
                .interact(
                    pill,
                    ui.scope_id().with(("incoming", &e.path)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::t("Im Heft zeigen, was andere geändert haben"));
            let fill = if hit.hovered() {
                INCOMING.gamma_multiply(0.85)
            } else {
                INCOMING
            };
            p.rect_filled(pill, CornerRadius::same(13), fill);
            icons.paint(
                p,
                pill.left_center() + vec2(16.0, 0.0),
                15.0,
                "r_history",
                Color32::WHITE,
            );
            p.text(
                pill.left_center() + vec2(28.0, 0.0),
                Align2::LEFT_CENTER,
                label,
                font(12.0, W::Semi),
                Color32::WHITE,
            );
            incoming_clicked = hit.clicked();
        }
        // bottom left: page count as a light pill
        let n = if note {
            "Markdown".to_owned()
        } else {
            e.meta.pages.len().to_string()
        };
        let tw = p
            .layout_no_wrap(n.clone(), font(13.0, W::Medium), th.muted)
            .size()
            .x;
        let pill = Rect::from_min_size(
            thumb.left_bottom() + vec2(6.0, -32.0),
            vec2(9.0 + 14.0 + 4.0 + tw + 9.0, 26.0),
        );
        p.rect_filled(pill, CornerRadius::same(13), badge_bg);
        icons.paint(
            p,
            pill.left_center() + vec2(16.0, 0.0),
            14.0,
            "a_description",
            th.muted,
        );
        p.text(
            pill.left_center() + vec2(27.0, 0.0),
            Align2::LEFT_CENTER,
            n,
            font(13.0, W::Medium),
            th.muted,
        );
        // top right: task sheet with solutions / solution notebook
        let has_task = e
            .meta
            .extra
            .get("task")
            .and_then(|v| v.as_str())
            .is_some_and(|t| self.entries.iter().any(|x| x.meta.id == t));
        let sols = self
            .entries
            .iter()
            .filter(|x| {
                x.meta.extra.get("task").and_then(|v| v.as_str()) == Some(e.meta.id.as_str())
            })
            .count();
        if has_task || sols > 0 {
            let c = pos2(thumb.right() - 19.0, thumb.top() + 19.0);
            p.circle_filled(c, 13.0, badge_bg);
            icons.paint(
                p,
                c,
                18.0,
                if has_task { "lib_edit" } else { "a_checklist" },
                th.acc,
            );
        }
        // bottom right: where the file stands (legacy Android app `docStatus`, Nextcloud client like Explorer).
        let badge = self.file_badge(e, th);
        if self.in_trash {
            // In the trash instead of the cloud: icon and days until permanent deletion.
            let label = format!("{} T", self.trash_days_left(&e.meta.id));
            let tw = p
                .layout_no_wrap(crate::i18n::tx(&label), font(12.0, W::Medium), th.muted)
                .size()
                .x;
            let pill = Rect::from_min_size(
                thumb.right_bottom() - vec2(tw + 38.0, 32.0),
                vec2(tw + 32.0, 26.0),
            );
            p.rect_filled(pill, CornerRadius::same(13), badge_bg);
            icons.paint(
                p,
                pill.left_center() + vec2(15.0, 0.0),
                16.0,
                "mi_Delete",
                th.muted,
            );
            p.text(
                pill.left_center() + vec2(26.0, 0.0),
                Align2::LEFT_CENTER,
                crate::i18n::tx(&label),
                font(12.0, W::Medium),
                th.muted,
            );
        } else if let Some((icon, color, tip)) = badge
            && !self.selecting()
        {
            let c = thumb.right_bottom() - vec2(19.0, 19.0);
            p.circle_filled(c, 13.0, badge_bg);
            icons.paint(p, c, 16.0, icon, color);
            let _ = ui
                .interact(
                    Rect::from_center_size(c, vec2(26.0, 26.0)),
                    ui.scope_id().with(("file_badge", &e.path)),
                    Sense::hover(),
                )
                .on_hover_text(crate::i18n::t(tip));
        }
        // Title and date
        let ty = thumb.bottom() + 12.0 + 4.0;
        let g = p.layout(
            e.meta.title.clone(),
            font(15.0, W::Semi),
            th.ink,
            r.width() - 32.0,
        );
        let shown = if g.rows.len() > 1 {
            format!("{}…", g.rows[0].text().trim_end())
        } else {
            e.meta.title.clone()
        };
        let (label_x, align) = (r.left() + 16.0, Align2::LEFT_TOP);
        p.text(pos2(label_x, ty), align, shown, font(15.0, W::Semi), th.ink);
        p.text(
            pos2(label_x, ty + 20.0),
            align,
            date_shown(e.meta.modified),
            font(11.0, W::Medium),
            th.muted,
        );
        if show_folder && !e.meta.folder.is_empty() {
            p.text(
                pos2(r.left() + 16.0, ty + 34.0),
                Align2::LEFT_TOP,
                &e.meta.folder,
                font(11.0, W::Medium),
                th.muted,
            );
        }
        let chosen = self.selected.contains(&e.path);
        if chosen || self.selecting() {
            selection_mark(ui, r, chosen, th);
        }
        // Tablet like the legacy Android app: cards in the "Schnelle Notizen" (quick notes) inbox have a ⋮ menu at the
        // top right.
        if cfg!(target_os = "android")
            && self.chip == Chip::Quick
            && !self.in_trash
            && !self.selecting()
            && e.meta.extra.contains_key("quick")
        {
            let c = pos2(thumb.right() - 22.0, thumb.top() + 22.0);
            let dots = Rect::from_center_size(c, vec2(44.0, 44.0));
            let painter = ui.painter();
            painter.circle_filled(c, 16.0, th.surface.gamma_multiply(0.92));
            icons.paint(painter, c, 20.0, "m_more", th.muted);
            let menu = ui.interact(
                dots,
                ui.scope_id().with(("quick_menu", &e.meta.id)),
                Sense::click(),
            );
            let (path, id) = (e.path.clone(), e.meta.id.clone());
            let mut chosen_dialog = None;
            egui::Popup::menu(&menu).app_menu().show(|ui| {
                ui.set_width(180.0);
                if fab_row(ui, icons, th, "lib_folder", "Verschieben").clicked() {
                    chosen_dialog = Some(select::SelDialog::MoveDocs {
                        paths: vec![path.clone()],
                        target: String::new(),
                        new_name: String::new(),
                    });
                    ui.close();
                }
                if fab_row(ui, icons, th, "mi_AttachFile", "An Heft anhängen").clicked() {
                    chosen_dialog = Some(select::SelDialog::Append {
                        note: path.clone(),
                        targets: self.append_targets(&id),
                    });
                    ui.close();
                }
                if fab_row(ui, icons, th, "mi_Delete", "Löschen").clicked() {
                    chosen_dialog = Some(select::SelDialog::Trash {
                        ids: vec![id.clone()],
                    });
                    ui.close();
                }
            });
            if chosen_dialog.is_some() {
                self.sel_dialog = chosen_dialog;
            }
        }
        if incoming_clicked {
            return Some(Action::GitIncoming(e.path.clone()));
        }
        self.notebook_row_action(ui, th, icons, e, &resp, None)
    }

    fn notebook_list(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        list: &[Entry],
    ) -> Option<Action> {
        let mut action = None;
        for e in list {
            let (row, resp) = compact_row(ui, ("notebook", &e.path), false, th);
            if !ui.is_rect_visible(row) {
                continue;
            }
            let color = crate::notebook_tabs::notebook_color(&e.meta);
            icons.paint(
                ui.painter(),
                row.left_center() + vec2(24.0, 0.0),
                20.0,
                if markdown_files::is_note(&e.meta.id) {
                    "a_description"
                } else {
                    "g_bookClosed"
                },
                color,
            );
            let detail = if self.in_trash {
                format!(
                    "Noch {} Tage im Papierkorb",
                    self.trash_days_left(&e.meta.id)
                )
            } else if e.meta.folder == QUICK_FOLDER && self.folder.is_empty() {
                folder_label(QUICK_FOLDER)
            } else if e.meta.folder != self.folder {
                e.meta.folder.clone()
            } else {
                date_shown(e.meta.modified)
            };
            compact_text(ui, th, row, &e.meta.title, &detail);
            // Where the file stands, as on the cards (the list showed nothing of it).
            if let Some((icon, color, tip)) = self.file_badge(e, th).filter(|_| !self.in_trash) {
                let at = row.right_center() - vec2(64.0, 0.0);
                icons.paint(ui.painter(), at, 18.0, icon, color);
                let _ = ui
                    .interact(
                        Rect::from_center_size(at, vec2(28.0, 28.0)),
                        ui.scope_id().with(("file_badge_row", &e.path)),
                        Sense::hover(),
                    )
                    .on_hover_text(crate::i18n::t(tip));
            }
            let more =
                Rect::from_center_size(row.right_center() - vec2(24.0, 0.0), vec2(48.0, 48.0));
            let button = ui
                .interact(
                    more,
                    ui.scope_id().with(("notebook_more", &e.path)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::t("Heft verwalten"));
            icons.paint(
                ui.painter(),
                more.center(),
                20.0,
                "m_more",
                if button.hovered() { th.ink } else { th.muted },
            );
            if self.selecting() {
                selection_mark(
                    ui,
                    row.translate(vec2(-48.0, 0.0)),
                    self.selected.contains(&e.path),
                    th,
                );
            }
            if let Some(a) = self.notebook_row_action(ui, th, icons, e, &resp, Some(&button)) {
                action = Some(a);
            }
        }
        action
    }

    fn notebook_row_action(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        e: &Entry,
        resp: &egui::Response,
        more: Option<&egui::Response>,
    ) -> Option<Action> {
        if resp.clicked() {
            if !self.in_trash && (self.selecting() || ui.input(|i| i.modifiers.command)) {
                toggle(&mut self.selected, e.path.clone());
                return None;
            }
            if !self.in_trash || more.is_none() {
                #[cfg(not(target_arch = "wasm32"))]
                if e.placeholder {
                    self.start_hydrate(ui.ctx(), e.path.clone());
                    return None;
                }
                return Some(Action::Open(e.path.clone()));
            }
        }
        // New Android app: a long press selects a notebook. A dedicated more-menu stays directly usable.
        if cfg!(target_os = "android") && !self.in_trash {
            if resp.long_touched() {
                toggle(&mut self.selected, e.path.clone());
            }
            more?;
        }
        let popup = match more {
            Some(button) if !resp.secondary_clicked() && !resp.context_menu_opened() => {
                egui::Popup::menu(button)
            }
            _ => egui::Popup::context_menu(resp),
        }
        .app_menu()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        if !popup.is_open()
            && !resp.secondary_clicked()
            && !more.is_some_and(egui::Response::clicked)
        {
            return None;
        }
        if resp.secondary_clicked() || resp.long_touched() {
            self.rename = Some((e.meta.id.clone(), e.meta.title.clone()));
        }
        let mut act = None;
        let is_note = markdown_files::is_note(&e.meta.id);
        // Nextcloud client: conflict files in this group, sharing via the client, on-demand download.
        #[cfg(not(target_arch = "wasm32"))]
        let (client_conflicts, shareable): (Vec<PathBuf>, bool) = {
            let dir = e.path.parent();
            let conflicts = std::iter::once(e.path.clone())
                .chain(e.copies.iter().filter_map(|n| dir.map(|d| d.join(n))))
                .filter(|p| {
                    !is_note
                        && p.file_name().is_some_and(|n| {
                            kritzel_core::nextcloud_client::is_conflict_file(&n.to_string_lossy())
                        })
                })
                .collect();
            (conflicts, self.client_state(&e.path).is_some())
        };
        #[cfg(target_arch = "wasm32")]
        let (client_conflicts, shareable): (Vec<PathBuf>, bool) = (vec![], false);
        let (mut hydrate, mut adopt, mut share) = (false, false, false);
        let folders = self.all_folders();
        let in_trash = self.in_trash;
        let is_copy = self.is_conflict_copy(&e.meta.id);
        let is_quick = e.meta.extra.contains_key("quick") && e.meta.folder == QUICK_FOLDER;
        let targets = if is_quick {
            self.append_targets(&e.meta.id)
        } else {
            vec![]
        };
        popup.show(|ui| {
                ui.set_min_width(240.0);
                if in_trash {
                    if ui.button(crate::i18n::t("Wiederherstellen")).clicked() {
                        act = Some(Action::Trash(e.meta.id.clone(), false));
                        ui.close();
                    }
                    if ui
                        .button(egui::RichText::new(crate::i18n::t("Endgültig löschen")).color(th.err))
                        .clicked()
                    {
                        act = Some(Action::Purge(Some(e.meta.id.clone())));
                        ui.close();
                    }
                    return;
                }
                if e.placeholder {
                    if ui
                        .button(crate::i18n::t("Aus der Nextcloud laden"))
                        .on_hover_text(crate::i18n::t("Die Datei liegt nur in der Cloud (Dateien auf Abruf des Nextcloud-Clients)."))
                        .clicked()
                    {
                        hydrate = true;
                        ui.close();
                    }
                    return;
                }
                if ui.button(crate::i18n::t("Öffnen")).clicked() {
                    act = Some(Action::Open(e.path.clone()));
                    ui.close();
                }
                let role = kritzel_core::notebook_new::role(&e.meta);
                // Like the legacy Android app only for PDF notebooks (with source and PDF pages).
                if role == kritzel_core::notebook_new::Role::Task
                    && e.meta.pages.iter().any(|p| p.extra.contains_key("src"))
                    && !is_quick
                    && !is_copy
                    && ui.button(crate::i18n::t("Aufgaben lösen …")).clicked()
                {
                    act = Some(Action::Solve(e.path.clone()));
                    ui.close();
                }
                if role == kritzel_core::notebook_new::Role::Solved
                    && ui.button(crate::i18n::t("Korrigierte Kopie anlegen")).clicked()
                {
                    act = Some(Action::Correct(e.path.clone()));
                    ui.close();
                }
                if is_quick {
                    ui.separator();
                    ui.menu_button(crate::i18n::t("An Heft anhängen"), |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(280.0)
                            .show(ui, |ui| {
                                if targets.is_empty() {
                                    ui.label(
                                        egui::RichText::new(crate::i18n::t("Kein Heft vorhanden")).color(th.muted),
                                    );
                                }
                                for (path, title) in &targets {
                                    if ui.button(title).clicked() {
                                        act =
                                            Some(Action::AppendQuick(e.path.clone(), path.clone()));
                                        ui.close();
                                    }
                                }
                            });
                    });
                    if ui
                        .button(egui::RichText::new(crate::i18n::t("Verwerfen")).color(th.err))
                        .on_hover_text(crate::i18n::t("Legt die Notiz in den Papierkorb"))
                        .clicked()
                    {
                        act = Some(Action::Trash(e.meta.id.clone(), true));
                        ui.close();
                    }
                    ui.separator();
                }
                if is_copy {
                    ui.separator();
                    ui.label(egui::RichText::new(crate::i18n::t("Konfliktkopie")).color(th.muted).small());
                    for (label, choice) in [
                        ("Im Heft vergleichen …", ConflictChoice::Compare),
                        ("Zusammenführen", ConflictChoice::Merge),
                        ("Diese Fassung behalten", ConflictChoice::KeepCopy),
                        ("Original behalten", ConflictChoice::DropCopy),
                        ("Beide behalten", ConflictChoice::KeepBoth),
                    ] {
                        // The change view is desktop only (like Git); the tablet merges in one tap.
                        if choice == ConflictChoice::Compare && cfg!(any(target_arch = "wasm32", target_os = "android")) {
                            continue;
                        }
                        if ui.button(crate::i18n::tx(label)).clicked() {
                            act = Some(Action::Conflict(choice, e.path.clone(), e.meta.id.clone()));
                            ui.close();
                        }
                    }
                    ui.separator();
                }
                if !client_conflicts.is_empty() {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Konfliktdatei vom Nextcloud-Client"))
                            .color(th.muted)
                            .small(),
                    );
                    if ui
                        .button(crate::i18n::t("Als Konfliktkopie übernehmen"))
                        .on_hover_text(
                            crate::i18n::t("Die Datei „… (conflicted copy …)“ wird ein eigenes Heft „… (Konflikt …)“. Danach wählst du wie bei jeder Konfliktkopie, welche Fassung bleibt."),
                        )
                        .clicked()
                    {
                        adopt = true;
                        ui.close();
                    }
                    ui.separator();
                }
                if shareable
                    && ui
                        .button(crate::i18n::t("In Nextcloud teilen …"))
                        .on_hover_text(crate::i18n::t("Öffnet das Teilen-Fenster des Nextcloud-Clients."))
                        .clicked()
                {
                    share = true;
                    ui.close();
                }
                if ui
                    .button(crate::i18n::t("Auswählen"))
                    .on_hover_text(crate::i18n::t("Auch mit Strg-Klick"))
                    .clicked()
                {
                    self.selected.insert(e.path.clone());
                    ui.close();
                }
                ui.separator();
                let rename = self
                    .rename
                    .get_or_insert_with(|| (e.meta.id.clone(), e.meta.title.clone()));
                if rename.0 != e.meta.id {
                    *rename = (e.meta.id.clone(), e.meta.title.clone());
                }
                ui.horizontal(|ui| {
                    let field =
                        ui.add(egui::TextEdit::singleline(&mut rename.1).desired_width(160.0));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(crate::i18n::t("Umbenennen")).clicked() || enter {
                        act = Some(Action::Rename(e.path.clone(), rename.1.clone()));
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::t("In Ordner verschieben"), |ui| {
                    if ui
                        .add_enabled(
                            !e.meta.folder.is_empty(),
                            egui::Button::new(crate::i18n::t("Oberste Ebene")),
                        )
                        .clicked()
                    {
                        act = Some(Action::Move(e.path.clone(), String::new()));
                        ui.close();
                    }
                    for folder in &folders {
                        if ui
                            .add_enabled(*folder != e.meta.folder, egui::Button::new(folder))
                            .clicked()
                        {
                            act = Some(Action::Move(e.path.clone(), folder.clone()));
                            ui.close();
                        }
                    }
                });
                let fav = e.meta.extra.get("fav").and_then(|v| v.as_bool()) == Some(true);
                let fav_label = if fav {
                    "Aus Favoriten entfernen"
                } else {
                    "Zu Favoriten"
                };
                if ui.button(crate::i18n::tx(fav_label)).clicked() {
                    act = Some(Action::Favorite(e.path.clone(), !fav));
                    ui.close();
                }
                if ui.button(crate::i18n::t("Duplizieren")).clicked() {
                    act = Some(Action::Duplicate(e.path.clone()));
                    ui.close();
                }
                if self.git_incoming.contains_key(&e.path)
                    && crate::editor::menu_row(
                        ui,
                        icons,
                        th,
                        "r_history",
                        "Neues von anderen ansehen",
                        "",
                        true,
                    )
                    .clicked()
                {
                    act = Some(Action::GitIncoming(e.path.clone()));
                    ui.close();
                }
                if self.git_states.contains_key(&e.path)
                    && crate::editor::menu_row(
                        ui,
                        icons,
                        th,
                        "r_undo",
                        "Frühere Fassungen …",
                        "",
                        true,
                    )
                    .on_hover_text(crate::i18n::t("Aus dem Git-Verlauf als Kopie neben das Heft holen"))
                    .clicked()
                {
                    act = Some(Action::GitHistory(e.path.clone()));
                    ui.close();
                }
                let save_as = if is_note {
                    "Als Datei speichern (.md)"
                } else {
                    "Als Datei speichern (.kritzel) …"
                };
                if ui.button(crate::i18n::tx(save_as)).clicked() {
                    act = Some(Action::ExportArchive(e.path.clone()));
                    ui.close();
                }
                ui.separator();
                if ui
                    .button(egui::RichText::new(crate::i18n::t("In den Papierkorb")).color(th.err))
                    .clicked()
                {
                    act = Some(Action::Trash(e.meta.id.clone(), true));
                    ui.close();
                }
            });
        #[cfg(not(target_arch = "wasm32"))]
        {
            if hydrate {
                self.start_hydrate(ui.ctx(), e.path.clone());
            }
            if adopt {
                self.adopt_client_conflicts(&e.meta.id, client_conflicts);
            }
            if share && !crate::nextcloud_client_host::share(&e.path) {
                self.status = "Der Nextcloud-Client läuft nicht.".into();
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (hydrate, adopt, share, client_conflicts);
        act
    }

    /// Notebooks a quick note can be appended to: all except notes and the note itself, newest first.
    pub fn append_targets(&self, note_id: &str) -> Vec<(PathBuf, String)> {
        let mut list: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.meta.id != note_id && e.meta.folder != QUICK_FOLDER)
            .filter(|e| !e.meta.pages.iter().any(|p| p.endless == Some(true)))
            .filter(|e| !markdown_files::is_note(&e.meta.id))
            .collect();
        list.sort_by_key(|e| std::cmp::Reverse(e.meta.modified));
        list.into_iter()
            .map(|e| (e.path.clone(), e.meta.title.clone()))
            .collect()
    }

    /// Header in the trash: hint and "Papierkorb leeren" (empty trash) with confirmation.
    fn trash_header(&mut self, ui: &mut egui::Ui, th: &Theme, count: usize) -> Option<Action> {
        let mut act = None;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            if self.confirm_purge {
                ui.label(
                    egui::RichText::new(crate::i18n::plural(
                        count as u64,
                        "{} Heft endgültig löschen?",
                        "{} Hefte endgültig löschen?",
                    ))
                    .color(th.err),
                );
                if ui.button(crate::i18n::t("Ja, endgültig löschen")).clicked() {
                    self.confirm_purge = false;
                    act = Some(Action::Purge(None));
                }
                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                    self.confirm_purge = false;
                }
            } else {
                ui.label(
                    egui::RichText::new(crate::i18n::t(if cfg!(target_os = "android") {
                        "Heft lange drücken: Wiederherstellen oder endgültig löschen."
                    } else {
                        "Rechtsklick auf ein Heft: Wiederherstellen oder endgültig löschen."
                    }))
                    .color(th.muted),
                );
                if ui.button(crate::i18n::t("Papierkorb leeren")).clicked() {
                    self.confirm_purge = true;
                }
            }
        });
        ui.add_space(4.0);
        act
    }

    /// Delete notebooks permanently (Android `purgeFromTrash` / `emptyTrash`): remove files, remove IDs from
    /// `_library.json`. `None` = everything in the trash. Returns the number of deleted notebooks.
    pub fn purge_trashed(&mut self, id: Option<&str>) -> Result<usize, String> {
        let victims: Vec<Entry> = self
            .trashed
            .iter()
            .filter(|e| id.is_none_or(|id| e.meta.id == id))
            .cloned()
            .collect();
        for e in &victims {
            crate::host::fs::remove_file(&e.path)
                .map_err(|error| format!("„{}“ nicht gelöscht: {error}", e.meta.title))?;
        }
        self.edit_notes(|index| {
            for e in &victims {
                index.forget(&e.meta.id);
            }
        })?;
        let ids: Vec<&str> = victims
            .iter()
            .map(|e| e.meta.id.as_str())
            .filter(|id| !markdown_files::is_note(id))
            .collect();
        self.edit_library_file(|t| kritzel_core::library::forget_trashed(t, &ids))?;
        // The next OneDrive sync deletes them there too and tells the other devices (otherwise they would come back).
        #[cfg(not(target_arch = "wasm32"))]
        crate::onedrive_host::record_purged(&ids.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        self.scan();
        Ok(victims.len())
    }

    fn conflict_map(&self) -> std::collections::HashMap<String, String> {
        let all: Vec<&DocMeta> = self.entries.iter().map(|x| &x.meta).collect();
        kritzel_core::conflict::conflict_originals(&all)
    }

    /// Is the notebook a conflict copy (field `conflict` or old title "… (lokal, Konflikt …)")?
    pub fn is_conflict_copy(&self, id: &str) -> bool {
        self.conflict_map().contains_key(id)
    }

    /// The original of a conflict copy: `Some(Some(path))` if present, `Some(None)` if missing, `None` without a copy.
    pub fn conflict_original(&self, copy_id: &str) -> Option<(String, Option<PathBuf>)> {
        let original = self.conflict_map().remove(copy_id)?;
        let path = self
            .entries
            .iter()
            .find(|e| e.meta.id == original)
            .map(|e| e.path.clone());
        Some((original, path))
    }

    pub fn update_cached_notebook_meta(&mut self, meta: &DocMeta) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.meta.id == meta.id)
        {
            self.navigation_revision += 1;
            entry.meta.clone_from(meta);
            self.previews.invalidate(&meta.id);
            if let Some(dir) = &self.directory {
                self.scan_cache.remove(dir);
            }
        }
    }

    /// Move a notebook to the trash or restore it (`_library.json`, format shared with web and Android).
    pub fn set_trashed(&mut self, id: &str, trashed: bool) -> Result<(), String> {
        if markdown_files::is_note(id) {
            self.edit_notes(|index| index.set_trashed(id, trashed, now_ms()))?;
        } else {
            let dir = self.directory.as_ref().ok_or("Keine Ablage gewählt.")?;
            let path = dir.join("_library.json");
            let old = match crate::host::fs::read_to_string(&path) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.to_string()),
            };
            let text = kritzel_core::library::set_trashed(old.as_deref(), id, trashed)?;
            let info = parse_library(&text).ok_or("Papierkorb konnte nicht gelesen werden.")?;
            write_atomic(&path, text)?;
            self.info.trashed = info.trashed;
        }
        self.navigation_revision += 1;
        let entries = std::mem::take(&mut self.entries);
        let removed = std::mem::take(&mut self.trashed);
        for entry in entries.into_iter().chain(removed) {
            if self.info.trashed.contains(&entry.meta.id)
                || self.notes.trashed(&entry.meta.id).is_some()
            {
                self.trashed.push(entry);
            } else {
                self.entries.push(entry);
            }
        }
        self.selected
            .retain(|path| self.entries.iter().any(|entry| entry.path == *path));
        self.recompute_conflicts();
        if let Some(dir) = &self.directory {
            self.scan_cache.remove(dir);
        }
        if trashed {
            self.trash_since.entry(id.into()).or_insert_with(now_ms);
        } else {
            self.trash_since.remove(id);
        }
        Ok(())
    }

    /// All Markdown notes outside of the trash for a list: title, folder, file.
    pub fn note_list(&self) -> Vec<(String, String, PathBuf)> {
        let mut notes: Vec<_> = self
            .entries
            .iter()
            .filter(|e| markdown_files::is_note(&e.meta.id) && !e.placeholder)
            .map(|e| (e.meta.title.clone(), e.meta.folder.clone(), e.path.clone()))
            .collect();
        notes.sort_by_key(|(title, ..)| title.to_lowercase());
        notes
    }

    /// Changes what the library knows about its Markdown notes (`_markdown.json`).
    pub fn edit_notes(
        &mut self,
        edit: impl FnOnce(&mut markdown_files::Index),
    ) -> Result<(), String> {
        let dir = self.directory.clone().ok_or("Keine Ablage gewählt.")?;
        let old = read_notes(&dir);
        let mut index = old.clone();
        edit(&mut index);
        if index != old {
            write_atomic(&dir.join(markdown_files::INDEX), index.to_text()?)?;
        }
        self.notes = index;
        Ok(())
    }

    /// The file of a note was just written: new date and new card, without reading the folder again.
    pub fn note_written(&mut self, path: &std::path::Path) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.path == path) {
            let modified = crate::host::modified_ms(path);
            entry.meta = self.notes.meta(&entry.meta.id, modified);
            self.note_thumbs.remove(&entry.meta.id);
            self.note_pending.remove(&entry.meta.id);
            self.navigation_revision += 1;
            if let Some(dir) = &self.directory {
                self.scan_cache.remove(dir);
            }
        }
    }

    /// A renamed note keeps its place in "Zuletzt geöffnet".
    pub fn renamed_note(&mut self, from: &str, to: &str) {
        if let Some(at) = self.opened_local.remove(from) {
            self.opened_local.insert(to.to_owned(), at);
        }
    }

    /// Deletes notes whose 30 days in the trash are over. Returns their number.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn expire_notes(&mut self) -> usize {
        let expired = self.notes.expired(now_ms());
        let Some(dir) = self.directory.clone().filter(|_| !expired.is_empty()) else {
            return 0;
        };
        let gone: Vec<&String> = expired
            .iter()
            .filter(|name| {
                let path = dir.join(name);
                std::fs::remove_file(&path).is_ok() || !path.exists()
            })
            .collect();
        let _ = self.edit_notes(|index| {
            for name in &gone {
                index.forget(name);
            }
        });
        gone.len()
    }

    /// All folders of the storage location, including archived and empty ones, alphabetically.
    pub fn every_folder(&self) -> Vec<String> {
        let all: Vec<&Entry> = self.entries.iter().collect();
        let mut out: Vec<String> = self.counts(&all, false).into_keys().collect();
        out.extend(self.counts(&all, true).into_keys());
        out.retain(|k| k.as_str() != QUICK_FOLDER);
        out.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        out.dedup();
        out
    }

    /// Notebooks (including in the trash) whose folder lies within `root`: path and folder.
    pub fn notebooks_in_folder(&self, root: &str) -> Vec<(PathBuf, String)> {
        self.entries
            .iter()
            .chain(&self.trashed)
            .filter(|e| kritzel_core::library::in_folder_tree(&e.meta.folder, root))
            .map(|e| (e.path.clone(), e.meta.folder.clone()))
            .collect()
    }

    /// Change `_library.json` with a core rule (format shared with web and Android).
    pub fn edit_library_file(
        &self,
        edit: impl FnOnce(Option<&str>) -> Result<String, String>,
    ) -> Result<(), String> {
        let dir = self.directory.clone().ok_or("Keine Ablage gewählt.")?;
        let path = dir.join("_library.json");
        let old = crate::host::fs::read_to_string(&path).ok();
        write_atomic(&path, edit(old.as_deref())?)
    }

    /// Change `_folders.json` (folder colors) with a core rule.
    pub fn edit_folders_file(
        &self,
        edit: impl FnOnce(Option<&str>) -> Result<String, String>,
    ) -> Result<(), String> {
        let dir = self.directory.clone().ok_or("Keine Ablage gewählt.")?;
        let path = dir.join("_folders.json");
        let old = crate::host::fs::read_to_string(&path).ok();
        write_atomic(&path, edit(old.as_deref())?)
    }

    /// After rename/move carry the open level along, or after deletion go up.
    pub fn follow_folder(&mut self, from: &str, to: Option<&str>) {
        match to {
            Some(to) => {
                if let Some(next) = kritzel_core::library::remap_folder(&self.folder, from, to) {
                    self.folder = next;
                }
            }
            None => {
                if kritzel_core::library::in_folder_tree(&self.folder, from) {
                    self.folder = from
                        .rsplit_once('/')
                        .map_or(String::new(), |(p, _)| p.into());
                }
            }
        }
    }

    /// Number of notebooks in the "Schnelle Notizen" (quick notes) folder (without trash) and whether its tab is open.
    pub fn quick_notes(&self) -> (usize, bool) {
        let n = self
            .entries
            .iter()
            .filter(|e| e.meta.folder == QUICK_FOLDER)
            .count();
        (n, self.chip == Chip::Quick)
    }

    /// Current folder level of the library ("" = top level).
    pub fn current_folder(&self) -> &str {
        &self.folder
    }

    /// Whether the folder already exists (created or through notebooks in it).
    pub fn has_folder(&self, path: &str) -> bool {
        let inside = |f: &str| f == path || f.starts_with(&format!("{path}/"));
        self.info.folders.iter().any(|f| inside(f))
            || self.entries.iter().any(|e| inside(&e.meta.folder))
    }

    /// New (possibly empty) folder under `parent` like Android "Neuer Ordner": path in `_library.json`, optionally
    /// right away with a base color in `_folders.json`. Rules in the core (`library::create_folder`,
    /// `folders::set_style_text`).
    pub fn create_folder(
        &mut self,
        parent: &str,
        name: &str,
        color: Option<i64>,
        accent: Option<i64>,
    ) -> Result<String, String> {
        let dir = self.directory.clone().ok_or("Keine Ablage gewählt.")?;
        let path = dir.join("_library.json");
        let old = crate::host::fs::read_to_string(&path).ok();
        let created =
            kritzel_core::library::create_folder(old.as_deref(), parent, name, QUICK_FOLDER)?;
        write_atomic(&path, created.text)?;
        if color.is_some() || accent.is_some() {
            let colors = dir.join("_folders.json");
            let old = crate::host::fs::read_to_string(&colors).ok();
            let text = folders::set_style_text(
                old.as_deref(),
                &created.path,
                color.unwrap_or(-1),
                accent.unwrap_or(-1),
                now_ms(),
            );
            match text {
                Ok(text) => write_atomic(&colors, text)?,
                Err(error) => {
                    self.scan();
                    return Err(format!("Ordner angelegt, Farbe nicht gespeichert: {error}"));
                }
            }
        }
        self.scan();
        Ok(created.path)
    }
}

/// Write to a side file first, then rename, so an abort does not leave the file half empty.
fn scan_directory(dir: &std::path::Path) -> ScanOutput {
    let notes_index = read_notes(dir);
    let mut notes: Vec<(PathBuf, String)> = vec![];
    let mut files: Vec<(PathBuf, FileEntry)> = vec![];
    let mut unreadable: Vec<String> = vec![];
    #[allow(unused_mut)]
    let mut placeholders: Vec<Entry> = vec![];
    if let Ok(rd) = crate::host::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            // Do not read on-demand files of the Nextcloud client: that would download them here within the frame.
            #[cfg(not(target_arch = "wasm32"))]
            if (name.ends_with(".kritzel")
                || markdown_files::is_note(name.trim_end_matches(".nextcloud"))
                || name.ends_with(".kritzel.nextcloud"))
                && crate::nextcloud_client_host::is_dehydrated(&p, &name)
            {
                placeholders.push(placeholder_entry(p, &name));
                continue;
            }
            if markdown_files::is_note(&name) {
                notes.push((p, name));
                continue;
            }
            if !name.ends_with(".kritzel") {
                continue;
            }
            match crate::host::read_notebook_meta(&p) {
                Ok(meta) => files.push((p, FileEntry { name, meta })),
                Err(_) => unreadable.push(name),
            }
        }
    }
    let info = crate::host::fs::read_to_string(dir.join("_library.json"))
        .ok()
        .and_then(|t| parse_library(&t))
        .unwrap_or_default();
    let legacy: folders::Entries = info
        .folder_colors
        .iter()
        .map(|(k, c)| (k.clone(), folders::FolderEntry::new(*c, 0, 0)))
        .collect();
    let file_colors = crate::host::fs::read_to_string(dir.join("_folders.json"))
        .ok()
        .and_then(|t| folders::parse(&t))
        .unwrap_or_default();
    let colors = folders::merge(&legacy, &file_colors, now_ms());
    let list: Vec<FileEntry> = files.iter().map(|(_, f)| f.clone()).collect();
    let d = dedupe(&list);
    let mut entries = Vec::new();
    let mut trashed = Vec::new();
    for i in d.shown {
        let e = Entry {
            path: files[i].0.clone(),
            meta: files[i].1.meta.clone(),
            copies: d.conflict.get(&i).cloned().unwrap_or_default(),
            placeholder: false,
        };
        if info.trashed.contains(&e.meta.id) {
            trashed.push(e);
        } else {
            entries.push(e);
        }
    }
    for (path, name) in notes {
        let entry = Entry {
            meta: notes_index.meta(&name, crate::host::modified_ms(&path)),
            path,
            copies: vec![],
            placeholder: false,
        };
        if notes_index.trashed(&name).is_some() {
            trashed.push(entry);
        } else {
            entries.push(entry);
        }
    }
    entries.extend(placeholders);
    #[allow(unused_mut)]
    let mut trash_since: HashMap<String, i64> = HashMap::new();
    #[cfg(not(target_arch = "wasm32"))]
    if !trashed.is_empty() {
        trash_since = crate::config_path()
            .and_then(|p| p.parent().map(|d| d.join("trash_since.json")))
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
    }
    for entry in &trashed {
        if let Some(at) = notes_index.trashed(&entry.meta.id) {
            trash_since.insert(entry.meta.id.clone(), at);
        }
    }
    ScanOutput {
        entries,
        trashed,
        info,
        colors,
        notes: notes_index,
        trash_since,
        unreadable,
    }
}

fn read_notes(dir: &std::path::Path) -> markdown_files::Index {
    crate::host::fs::read_to_string(dir.join(markdown_files::INDEX))
        .map(|text| markdown_files::Index::parse(&text))
        .unwrap_or_default()
}

/// Beginning of a note on its card: dark text on the white sheet, like the pages of the notebooks.
fn paint_note(p: &egui::Painter, sheet: Rect, lines: &[kritzel_core::markdown::PreviewLine]) {
    use kritzel_core::markdown::PreviewKind as K;
    let (ink, muted) = (
        Color32::from_rgb(0x1F, 0x23, 0x28),
        Color32::from_rgb(0x59, 0x63, 0x6E),
    );
    let left = sheet.left() + 12.0;
    let mut y = sheet.top() + 12.0;
    for line in lines {
        // The pill in the lower corner stays free.
        let room = sheet.bottom() - 38.0 - y;
        if room < 10.0 {
            break;
        }
        let (size, weight, color, indent) = match line.kind {
            K::Heading(_) => (13.0, W::Semi, ink, 0.0),
            K::Bullet | K::Number(_) | K::Task(_) => (10.5, W::Regular, ink, 11.0),
            K::Quote => (10.5, W::Regular, muted, 8.0),
            K::Code => (9.5, W::Regular, muted, 4.0),
            K::Text => (10.5, W::Regular, ink, 0.0),
            K::Rule => {
                p.hline(
                    left..=sheet.right() - 12.0,
                    y + 4.0,
                    Stroke::new(1.0, Color32::from_gray(210)),
                );
                y += 9.0;
                continue;
            }
        };
        let font_id = if line.kind == K::Code {
            egui::FontId::monospace(size)
        } else {
            font(size, weight)
        };
        let mut job = egui::text::LayoutJob::simple(
            line.text.clone(),
            font_id,
            color,
            sheet.right() - left - indent - 12.0,
        );
        job.wrap.max_rows = ((room / (size * 1.25)) as usize).max(1);
        let galley = p.layout_job(job);
        let center = pos2(left + 4.0, y + size * 0.65);
        match line.kind {
            K::Bullet => {
                p.circle_filled(center, 1.6, muted);
            }
            K::Number(n) => {
                p.text(
                    pos2(left, y),
                    Align2::LEFT_TOP,
                    format!("{n}."),
                    font(size, weight),
                    muted,
                );
            }
            K::Task(done) => {
                let sign = Rect::from_center_size(center, vec2(7.0, 7.0));
                let round = CornerRadius::same(2);
                if done {
                    p.rect_filled(sign, round, muted);
                } else {
                    let line = Stroke::new(1.0, muted);
                    p.rect_stroke(sign, round, line, StrokeKind::Inside);
                }
            }
            K::Quote => {
                let bar = Rect::from_min_size(pos2(left, y), vec2(2.0, galley.size().y));
                p.rect_filled(bar, CornerRadius::same(1), Color32::from_gray(200));
            }
            _ => {}
        }
        let height = galley.size().y;
        p.galley(pos2(left + indent, y), galley, color);
        y += height
            + if matches!(line.kind, K::Heading(_)) {
                5.0
            } else {
                3.0
            };
    }
}

fn write_atomic(path: &std::path::Path, text: String) -> Result<(), String> {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let tmp = path.with_extension("json.tmp");
    crate::host::fs::write(&tmp, text)
        .and_then(|()| crate::host::fs::rename(&tmp, path))
        .map_err(|e| format!("{name} konnte nicht gespeichert werden: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn recent_file() -> Option<PathBuf> {
    crate::config_path().and_then(|p| p.parent().map(|d| d.join("recent.json")))
}

fn load_recent() -> HashMap<String, i64> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        recent_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
    #[cfg(target_arch = "wasm32")]
    HashMap::new()
}

fn used_at(m: &DocMeta) -> i64 {
    m.extra
        .get("opened")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(m.modified)
}

pub fn now_ms() -> i64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Space below a card in "Zuletzt geöffnet": the folder path and, under it, the thin scroll bar.
const RECENT_BELOW: f32 = 34.0;

/// Levels of a folder path that fit under a card (`widths` per level with its dot, `sep` for " › ", `gap` for "…"):
/// all of them, else the first and the last with "…" (`None`) between, else "…" and the last, else only the last
/// (its name is then cut). The last level is the folder the notebook is in, so it always stays.
fn crumb_levels(widths: &[f32], sep: f32, gap: f32, max_w: f32) -> Vec<Option<usize>> {
    let n = widths.len();
    if n == 0 {
        return vec![];
    }
    let last = widths[n - 1];
    let all = widths.iter().sum::<f32>() + sep * (n - 1) as f32;
    if all <= max_w {
        return (0..n).map(Some).collect();
    }
    if n > 2 && widths[0] + sep + gap + sep + last <= max_w {
        return vec![Some(0), None, Some(n - 1)];
    }
    if n > 1 && gap + sep + last <= max_w {
        return vec![None, Some(n - 1)];
    }
    vec![Some(n - 1)]
}

/// Touch screens: larger targets, floating main buttons.
const TOUCH: bool = cfg!(any(target_os = "android", target_os = "ios"));
/// Square an icon button of the header takes.
const ICON_CELL: f32 = if TOUCH { 48.0 } else { 36.0 };
/// Row with the filters and the main buttons, and the height of a chip in it (as `widgets::chip`).
const TOOL_ROW: f32 = 48.0;
const CHIP_H: f32 = if TOUCH { 32.0 } else { 30.0 };
/// Floating buttons end this far above the lower edge (on the tablet above the gesture bar).
const FLOAT_BOTTOM: f32 = if TOUCH { 31.0 } else { 24.0 };

fn chip_font() -> egui::FontId {
    font(if TOUCH { 14.0 } else { 13.0 }, W::Medium)
}

/// Name of a folder as shown (its last level): the inbox for quick notes has the same folder name in every language.
pub(crate) fn folder_label(path: &str) -> String {
    match path.rsplit('/').next().unwrap_or_default() {
        QUICK_FOLDER => crate::i18n::t("Schnelle Notizen").to_owned(),
        name => name.to_owned(),
    }
}

/// Floating button whose lower right corner is `corner`; the main one is filled. Returns its left edge too.
fn floating_button(
    ui: &Ui,
    th: &Theme,
    icons: &mut Icons,
    corner: Pos2,
    icon: &'static str,
    label: &str,
    main: bool,
) -> (egui::Response, f32) {
    let (fill, ink) = if main {
        (th.acc, th.onacc)
    } else {
        (th.surface, th.ink)
    };
    let text = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(15.0, W::Semi), ink);
    let size = vec2(18.0 + 22.0 + 10.0 + text.size().x + 22.0, 52.0);
    let r = Rect::from_min_size(corner - size, size);
    let resp = ui.interact(r, ui.scope_id().with(("floating", icon)), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text.text())
    });
    let radius = CornerRadius::same(26);
    let p = ui.painter();
    p.rect_filled(
        r.translate(vec2(0.0, 3.0)).expand(1.0),
        CornerRadius::same(27),
        Color32::from_black_alpha(36),
    );
    p.rect_filled(r, radius, fill);
    if !main {
        p.rect_stroke(r, radius, Stroke::new(1.0, th.line2), StrokeKind::Inside);
    }
    if resp.hovered() {
        p.rect_filled(r, radius, th.hover());
    }
    icons.paint(p, r.left_center() + vec2(29.0, 0.0), 22.0, icon, ink);
    let at = pos2(r.left() + 50.0, r.center().y - text.size().y / 2.0);
    p.galley(at, text, ink);
    (resp, r.left())
}

/// Section title like `Text(…, style = titleSmall, color = onSurfaceVariant)`.
fn header(ui: &mut Ui, th: &Theme, title: &str, top: f32) {
    ui.add_space(top);
    let r = ui.allocate_space(vec2(ui.available_width(), 20.0 + 8.0)).1;
    ui.painter().text(
        pos2(r.left() + PAD, r.top() + 10.0),
        Align2::LEFT_CENTER,
        crate::i18n::tx(title),
        font(15.0, W::Semi),
        th.muted,
    );
}

fn empty(ui: &mut Ui, th: &Theme, msg: &str) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| {
        ui.set_max_width(520.0);
        ui.label(
            egui::RichText::new(crate::i18n::tx(msg))
                .font(font(15.0, W::Regular))
                .color(th.muted),
        );
    });
}

#[allow(clippy::too_many_arguments)]
/// Small spinning ring above the cloud (legacy Android app: `CircularProgressIndicator`, 10 dp, stroke 1.6 dp).
fn cloud_spinner(ui: &Ui, p: &egui::Painter, c: Pos2, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let start = t * 4.5;
    let points: Vec<Pos2> = (0..=14)
        .map(|k| {
            let a = start + (k as f32 / 14.0) * std::f32::consts::PI * 1.5;
            c + vec2(a.cos(), a.sin()) * 4.2
        })
        .collect();
    p.add(egui::Shape::line(points, egui::Stroke::new(1.6, color)));
    ui.ctx().request_repaint();
}

fn icon_button(
    ui: &mut Ui,
    p: &egui::Painter,
    c: Pos2,
    icon: &'static str,
    tip: &str,
    th: &Theme,
    icons: &mut Icons,
    col: Color32,
) -> egui::Response {
    let tip = crate::i18n::tx(tip);
    let r = Rect::from_center_size(c, vec2(ICON_CELL, ICON_CELL));
    let resp = ui.interact(r, ui.scope_id().with(icon), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &tip));
    if resp.hovered() {
        p.circle_filled(c, ICON_CELL / 2.0 - 2.0, th.hover());
    }
    icons.paint(p, c, if TOUCH { 24.0 } else { 20.0 }, icon, col);
    resp.on_hover_text(tip)
}

pub fn pill(
    ui: &mut Ui,
    p: &egui::Painter,
    r: Rect,
    label: &str,
    primary: bool,
    th: &Theme,
    id: &str,
) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    let (bg, fg) = if primary {
        (th.acc, th.onacc)
    } else {
        (
            if resp.hovered() {
                th.surface2
            } else {
                th.surface
            },
            th.ink,
        )
    };
    p.rect(
        r,
        CornerRadius::same((r.height() / 2.0) as u8),
        bg,
        if primary { Stroke::NONE } else { th.hair() },
        StrokeKind::Inside,
    );
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tx(label),
        font(14.0, W::Semi),
        fg,
    );
    resp
}

impl Library {
    /// Round button with the current way of showing the notebooks; its menu switches between cards and list and
    /// sets the card size.
    #[allow(clippy::too_many_arguments)]
    fn view_button(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        left: f32,
        top: f32,
        list: bool,
    ) -> Option<Action> {
        let r = Rect::from_min_size(pos2(left, top), vec2(36.0, CHIP_H));
        let resp = ui
            .interact(r, ui.scope_id().with("library_view"), Sense::click())
            .on_hover_text(crate::i18n::t("Ansicht der Bibliothek"));
        let fill = if resp.hovered() {
            th.hover()
        } else {
            th.surface2
        };
        p.rect_filled(r, CornerRadius::same(16), fill);
        icons.paint(
            p,
            r.center(),
            18.0,
            if list { "lib_list" } else { "m_grid" },
            th.ink,
        );
        let mut chosen = None;
        let size = self.card_size;
        let frame = egui::Frame::popup(ui.style())
            .fill(th.surface)
            .stroke(Stroke::new(1.0, th.line2))
            .corner_radius(12)
            .inner_margin(6);
        egui::Popup::menu(&resp).app_menu().frame(frame).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_width(if cfg!(target_os = "android") {
                240.0
            } else {
                200.0
            });
            sort_caption(ui, th, "Ansicht");
            for (as_list, label) in [(false, "Karten mit Vorschau"), (true, "Liste")] {
                if sort_choice(ui, icons, th, label, list == as_list).clicked() {
                    chosen = Some((as_list, size));
                    ui.close();
                }
            }
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().line_segment(
                [
                    pos2(line.left() + 8.0, line.center().y),
                    pos2(line.right() - 8.0, line.center().y),
                ],
                Stroke::new(1.0, th.line),
            );
            sort_caption(ui, th, "Grösse der Karten");
            for choice in CardSize::ALL {
                // Choosing a size shows the cards (a size means nothing for the list).
                if sort_choice(ui, icons, th, choice.label(), !list && size == choice).clicked() {
                    chosen = Some((false, choice));
                    ui.close();
                }
            }
        });
        let (as_list, size) = chosen.filter(|&(l, s)| l != list || s != self.card_size)?;
        self.card_size = size;
        Some(Action::View(as_list, size))
    }

    /// Sort button at the right end of the filter chips: current order with an arrow for the direction; opens the
    /// menu with the four orders (choosing the current one again flips the direction) and both directions. Only the
    /// arrow when the chips leave no room for the label. Returns the newly chosen order.
    #[allow(clippy::too_many_arguments)]
    fn sort_button(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        th: &Theme,
        icons: &mut Icons,
        min_left: f32,
        right: f32,
        top: f32,
    ) -> Option<SortOrder> {
        let label = crate::i18n::tx(self.sort.key.label()).to_string();
        let direction = if self.sort.ascending {
            "Aufsteigend"
        } else {
            "Absteigend"
        };
        let arrow = if self.sort.ascending {
            "a_arrowUpward"
        } else {
            "a_arrowDownward"
        };
        let text = p.layout_no_wrap(label.clone(), chip_font(), th.ink);
        let full_w = 12.0 + 18.0 + 6.0 + text.size().x + 14.0;
        let with_label = right - full_w >= min_left + 8.0;
        let w = if with_label { full_w } else { 36.0 };
        if right - w < min_left {
            return None;
        }
        let r = Rect::from_min_size(pos2(right - w, top), vec2(w, CHIP_H));
        let resp = ui
            .interact(r, ui.scope_id().with("library_sort"), Sense::click())
            .on_hover_text(format!(
                "{}: {label} · {}",
                crate::i18n::t("Sortieren"),
                crate::i18n::tx(direction)
            ));
        let fill = if resp.hovered() {
            th.hover()
        } else {
            th.surface2
        };
        p.rect_filled(r, CornerRadius::same(16), fill);
        if with_label {
            icons.paint(p, pos2(r.left() + 21.0, r.center().y), 18.0, arrow, th.ink);
            p.galley(
                pos2(r.left() + 36.0, r.center().y - text.size().y / 2.0),
                text,
                th.ink,
            );
        } else {
            icons.paint(p, r.center(), 18.0, arrow, th.ink);
        }
        let mut chosen = None;
        let current = self.sort;
        let frame = egui::Frame::popup(ui.style())
            .fill(th.surface)
            .stroke(Stroke::new(1.0, th.line2))
            .corner_radius(12)
            .inner_margin(6);
        egui::Popup::menu(&resp).app_menu().frame(frame).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_width(if cfg!(target_os = "android") {
                240.0
            } else {
                200.0
            });
            sort_caption(ui, th, "Sortieren nach");
            for key in kritzel_core::library_sort::SortKey::ALL {
                if sort_choice(ui, icons, th, key.label(), current.key == key).clicked() {
                    chosen = Some(current.choose(key));
                    ui.close();
                }
            }
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().line_segment(
                [
                    pos2(line.left() + 8.0, line.center().y),
                    pos2(line.right() - 8.0, line.center().y),
                ],
                Stroke::new(1.0, th.line),
            );
            sort_caption(ui, th, "Reihenfolge");
            for (ascending, label) in [(true, "Aufsteigend"), (false, "Absteigend")] {
                if sort_choice(ui, icons, th, label, current.ascending == ascending).clicked() {
                    chosen = Some(SortOrder {
                        key: current.key,
                        ascending,
                    });
                    ui.close();
                }
            }
        });
        let chosen = chosen.filter(|order| *order != current)?;
        self.sort = chosen;
        Some(chosen)
    }
}

/// Small muted caption above a group of rows in the sort menu (like the canvas menus).
fn sort_caption(ui: &mut Ui, th: &Theme, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 10.0, r.center().y + 1.0),
        Align2::LEFT_CENTER,
        crate::i18n::tx(text),
        font(11.0, W::Medium),
        th.muted,
    );
}

/// Choice row in the sort menu: check mark and accent color when chosen; 44 points high on the tablet.
fn sort_choice(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    label: &str,
    on: bool,
) -> egui::Response {
    let height = if cfg!(target_os = "android") {
        44.0
    } else {
        32.0
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    let fg = if on { th.acc } else { th.ink };
    if on {
        icons.paint(
            ui.painter(),
            pos2(r.left() + 20.0, r.center().y),
            18.0,
            "m_check",
            fg,
        );
    }
    ui.painter().text(
        pos2(r.left() + 40.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(13.0, if on { W::Semi } else { W::Medium }),
        fg,
    );
    resp
}

/// FilterChip: round, selected = primary with onPrimary, otherwise surfaceVariant without border.
fn chip(
    ui: &mut Ui,
    p: &egui::Painter,
    r: Rect,
    label: &str,
    on: bool,
    th: &Theme,
) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("chip", label)), Sense::click());
    let (bg, fg) = if on {
        (th.acc, th.onacc)
    } else if th.is_expressive() {
        (
            if resp.hovered() {
                th.surface2
            } else {
                th.surface
            },
            th.ink,
        )
    } else {
        (th.surface2, th.muted)
    };
    p.rect_filled(r, CornerRadius::same(16), bg);
    if th.is_expressive() && !on {
        p.rect_stroke(
            r,
            CornerRadius::same(16),
            Stroke::new(1.0, th.line),
            StrokeKind::Inside,
        );
    }
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tx(label),
        chip_font(),
        fg,
    );
    resp
}

/// Folder tile like `FolderCard` (aspect ratio 1.2; dimensions as fractions of the tile, line by line from
/// LibraryScreen.kt).
#[allow(clippy::too_many_arguments)]
fn toggle<T: Ord>(set: &mut BTreeSet<T>, item: T) {
    if !set.remove(&item) {
        set.insert(item);
    }
}

/// Selection circle at the top right of a card or folder (Android: check mark in selection mode).
fn selection_mark(ui: &Ui, r: Rect, chosen: bool, th: &Theme) {
    let p = ui.painter();
    let c = pos2(r.right() - 22.0, r.top() + 22.0);
    if chosen {
        p.rect_stroke(
            r,
            CornerRadius::same(24),
            Stroke::new(3.0, th.acc),
            StrokeKind::Inside,
        );
        p.circle_filled(c, 12.0, th.acc);
        // Check mark drawn by hand: the glyph ✓ is missing from the font and would otherwise appear as a box.
        p.add(egui::Shape::line(
            vec![
                c + vec2(-5.5, 0.5),
                c + vec2(-1.8, 4.2),
                c + vec2(5.5, -4.0),
            ],
            Stroke::new(2.2, th.onacc),
        ));
    } else {
        p.circle_filled(c, 12.0, th.surface);
        p.circle_stroke(c, 12.0, Stroke::new(1.5, th.muted));
    }
}

/// Round color button for folder color and level.
fn swatch(ui: &mut Ui, rgb: u32, selected: bool, th: &Theme) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    if selected {
        ui.painter()
            .circle_stroke(rect.center(), 12.0, egui::Stroke::new(2.0, th.acc));
    }
    let c = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    ui.painter().circle_filled(rect.center(), 9.0, c);
    resp
}

fn compact_row(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    folder: bool,
    th: &Theme,
) -> (Rect, egui::Response) {
    let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let row = space.shrink2(vec2(PAD, 0.0));
    let hit = ui.interact(row, ui.scope_id().with(id), Sense::click());
    if th.is_expressive() {
        let card = row.shrink2(vec2(0.0, 2.0));
        let fill = if hit.hovered() {
            th.surface2
        } else {
            th.surface
        };
        let stroke = if hit.hovered() {
            Stroke::new(1.0, th.acc.gamma_multiply(0.45))
        } else {
            Stroke::new(1.0, th.line)
        };
        ui.painter().rect(
            card,
            CornerRadius::same(12),
            fill,
            stroke,
            StrokeKind::Inside,
        );
    } else {
        ui.painter().rect_filled(
            row,
            7.0,
            if hit.hovered() {
                th.hover()
            } else if folder {
                th.surface
            } else {
                th.bg
            },
        );
        ui.painter().hline(
            row.x_range().shrink(8.0),
            row.bottom(),
            Stroke::new(1.0, th.line),
        );
    }
    (row, hit)
}

fn compact_text(ui: &Ui, th: &Theme, row: Rect, title: &str, detail: &str) {
    let left = row.left() + 46.0;
    let right = row.right() - 90.0;
    let clip = Rect::from_min_max(pos2(left, row.top()), pos2(right.max(left), row.bottom()));
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(clip));
    for (text, size, y, color, weight) in [
        (title, 14., 14., th.ink, W::Semi),
        (detail, 11., 33., th.muted, W::Regular),
    ] {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.into(), font(size, weight), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(clip.width());
        let galley = painter.layout_job(job);
        let top = row.top() + y - galley.size().y * 0.5;
        painter.galley(pos2(left, top), galley, color);
    }
}

fn subject_rgb(index: usize, palette: Option<&[u32]>) -> Color32 {
    let rgb = folders::base_rgb(index, palette);
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Folder tile of the library, also used by the cards of "Daneben öffnen".
#[allow(clippy::too_many_arguments)]
pub(crate) fn folder_tile(
    ui: &mut Ui,
    r: Rect,
    name: &str,
    n: Option<usize>,
    col: Color32,
    fav: bool,
    th: &Theme,
    id: &str,
) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("tile", id)), Sense::click());
    let r = if resp.is_pointer_button_down_on() {
        r.shrink2(r.size() * 0.02)
    } else {
        r
    };
    let p = ui.painter();
    let (w, h) = (r.width(), r.height());
    let rr = |l: f32, t: f32, rt: f32, b: f32, rad: f32, c: Color32| {
        p.rect_filled(
            Rect::from_min_max(
                pos2(r.left() + l * w, r.top() + t * h),
                pos2(r.left() + rt * w, r.top() + b * h),
            ),
            CornerRadius::same((rad * h).round() as u8),
            c,
        );
    };
    let back = col.lerp_to_gamma(Color32::BLACK, 0.2);
    rr(0.03, 0.02, 0.42, 0.24, 0.035, back);
    rr(0.03, 0.12, 0.97, 0.96, 0.045, back);
    // back sheet (rotated by −1.6° in the app; straight here)
    rr(
        0.1,
        0.165,
        0.9,
        0.6,
        0.012,
        Color32::from_rgb(0xD5, 0xD8, 0xDE),
    );
    rr(
        0.09,
        0.215,
        0.91,
        0.62,
        0.012,
        Color32::from_rgb(0xF8, 0xF8, 0xFA),
    );
    for (i, len) in [0.68f32, 0.62, 0.5].iter().enumerate() {
        let y = r.top() + (0.255 + i as f32 * 0.065) * h;
        p.line_segment(
            [
                pos2(r.left() + 0.15 * w, y),
                pos2(r.left() + (0.15 + len * 0.7) * w, y),
            ],
            Stroke::new(0.011 * h, Color32::from_rgb(0xC8, 0xCC, 0xD4)),
        );
    }
    // Shadow of the flap on the paper
    let sh = Rect::from_min_size(
        pos2(r.left() + 0.09 * w, r.top() + 0.22 * h),
        vec2(0.82 * w, 0.11 * h),
    );
    let mut mesh = egui::Mesh::default();
    let (t, b) = (Color32::TRANSPARENT, Color32::from_black_alpha(41));
    mesh.colored_vertex(sh.left_top(), t);
    mesh.colored_vertex(sh.right_top(), t);
    mesh.colored_vertex(sh.right_bottom(), b);
    mesh.colored_vertex(sh.left_bottom(), b);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
    rr(0.03, 0.32, 0.97, 0.97, 0.05, col);
    // As in the legacy Android app: folder names on the tiles are always white, not black or white depending on tile
    // color.
    let on = Color32::WHITE;
    if fav {
        let (cx, cy, ro) = (r.left() + 0.115 * w, r.top() + 0.098 * h, 0.043 * h);
        let pts: Vec<Pos2> = (0..10)
            .map(|k| {
                let rad = if k % 2 == 0 { ro } else { ro * 0.5 };
                let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
                pos2(cx + rad * a.cos(), cy + rad * a.sin())
            })
            .collect();
        p.add(Shape::closed_line(
            pts.clone(),
            Stroke::new(0.026 * h, Color32::WHITE),
        ));
        for k in 0..10 {
            p.add(Shape::convex_polygon(
                vec![pos2(cx, cy), pts[k], pts[(k + 1) % 10]],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
    }
    // Content: 12 dp margin, name in the middle (fraction 0.34-0.80), counter at the bottom right
    let inner = Rect::from_min_max(r.min + vec2(12.0, 0.0), r.max - vec2(12.0, 10.0));
    let ih = inner.height();
    let name_c = pos2(inner.center().x, inner.top() + ih * (0.34 + 0.23));
    // The legacy Android app loads Inter only in 400-700; "ExtraBold" appears there as 700.
    let g = p.layout(name.to_string(), font(22.0, W::Bold), on, inner.width());
    p.galley(
        pos2(name_c.x - g.size().x / 2.0, name_c.y - g.size().y / 2.0),
        g,
        on,
    );
    if let Some(n) = n {
        let ns = n.to_string();
        let nw = p
            .layout_no_wrap(ns.clone(), font(15.0, W::Semi), on)
            .size()
            .x;
        let br = Rect::from_min_size(
            pos2(inner.right() - nw - 20.0, inner.top() + ih * 0.9 - 12.0),
            vec2(nw + 20.0, 24.0),
        );
        p.rect_filled(br, CornerRadius::same(12), on.gamma_multiply(0.18));
        p.text(
            br.center(),
            Align2::CENTER_CENTER,
            ns,
            font(15.0, W::Semi),
            on,
        );
    }
    let _ = th;
    resp
}

#[cfg(test)]
mod crumb_tests {
    use super::crumb_levels;

    /// The folder path under a "Zuletzt geöffnet" card never runs into the next card (seen with
    /// `Tests › Semester 3 › Elo`): it shortens, and the folder the notebook is in always stays.
    #[test]
    fn a_long_folder_path_shortens_and_keeps_the_last_level() {
        let w = [40.0, 60.0, 30.0];
        let (sep, gap) = (10.0, 8.0);
        assert_eq!(
            crumb_levels(&w, sep, gap, 200.0),
            vec![Some(0), Some(1), Some(2)]
        );
        assert_eq!(
            crumb_levels(&w, sep, gap, 110.0),
            vec![Some(0), None, Some(2)]
        );
        assert_eq!(crumb_levels(&w, sep, gap, 60.0), vec![None, Some(2)]);
        assert_eq!(crumb_levels(&w, sep, gap, 20.0), vec![Some(2)]);
        assert_eq!(
            crumb_levels(&[40.0, 60.0], sep, gap, 90.0),
            vec![None, Some(1)]
        );
        assert_eq!(crumb_levels(&[300.0], sep, gap, 100.0), vec![Some(0)]);
        assert!(crumb_levels(&[], sep, gap, 100.0).is_empty());
    }
}

#[cfg(test)]
mod trash_tests {
    use super::*;

    #[test]
    fn trashing_and_restoring_a_notebook_moves_it_between_views() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-trash")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_library.json"), r#"{"favFolders":["Mathe"]}"#).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "w1", "title": "Woche 1", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        crate::host::save_notebook(
            &kritzel_core::KritzelFile::new(meta),
            &dir.join("w1.kritzel"),
        )
        .unwrap();
        let mut lib = Library::new();
        lib.set_location(Some(dir.clone()), None);
        assert_eq!(lib.entries.len(), 1);
        lib.set_trashed("w1", true).unwrap();
        assert!(lib.entries.is_empty() && lib.trashed.len() == 1);
        assert!(
            lib.info.fav_folders.contains("Mathe"),
            "andere Felder bleiben"
        );
        lib.set_trashed("w1", false).unwrap();
        assert_eq!(lib.entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn purging_deletes_files_and_forgets_the_ids() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-purge")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_library.json"), r#"{"favFolders":["Mathe"]}"#).unwrap();
        for id in ["a", "b", "c"] {
            let meta: DocMeta = serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
            }))
            .unwrap();
            crate::host::save_notebook(
                &kritzel_core::KritzelFile::new(meta),
                &dir.join(format!("{id}.kritzel")),
            )
            .unwrap();
        }
        let mut lib = Library::new();
        lib.set_location(Some(dir.clone()), None);
        for id in ["a", "b"] {
            lib.set_trashed(id, true).unwrap();
        }
        assert_eq!(lib.purge_trashed(Some("a")).unwrap(), 1);
        assert!(!dir.join("a.kritzel").exists() && dir.join("b.kritzel").exists());
        assert_eq!(lib.trashed.len(), 1);
        assert_eq!(lib.purge_trashed(None).unwrap(), 1);
        assert!(!dir.join("b.kritzel").exists() && dir.join("c.kritzel").exists());
        assert!(lib.trashed.is_empty() && lib.entries.len() == 1);
        let text = std::fs::read_to_string(dir.join("_library.json")).unwrap();
        assert!(text.contains("favFolders") && !text.contains("\"a\""));
        assert_eq!(lib.purge_trashed(None).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_folders_appear_empty_and_keep_their_color() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-new-folder")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("_library.json"), r#"{"trashed":["x"]}"#).unwrap();
        let mut lib = Library::new();
        lib.set_location(Some(dir.clone()), None);
        assert_eq!(
            lib.create_folder("", "Mathe", Some(2), None).unwrap(),
            "Mathe"
        );
        assert!(lib.has_folder("Mathe") && lib.all_folders() == ["Mathe"]);
        assert!(lib.info.trashed.contains("x"), "andere Felder bleiben");
        assert_eq!(lib.colors["Mathe"].color, 2);
        assert_eq!(lib.colors["Mathe"].accent, -1, "level automatic");
        assert_eq!(
            lib.create_folder("Mathe", "Analysis", None, None).unwrap(),
            "Mathe/Analysis"
        );
        assert!(lib.has_folder("Mathe/Analysis"));
        // A level without an own color: the shade of the inherited color.
        assert_eq!(
            lib.create_folder("Mathe", "Algebra", None, Some(3))
                .unwrap(),
            "Mathe/Algebra"
        );
        assert_eq!(
            (
                lib.colors["Mathe/Algebra"].color,
                lib.colors["Mathe/Algebra"].accent
            ),
            (-1, 3)
        );
        assert_eq!(
            lib.folder_base("Mathe/Algebra"),
            2,
            "inherits the base color"
        );
        // Folder palette (setting `folderPalette`): the same stored color shows in the chosen palette, only while
        // "Verschiedene Paletten" is on; the stored number stays.
        let built_in = lib.folder_rgb("Mathe");
        let mut settings = kritzel_core::settings::Settings {
            folder_palette_index: Some(5),
            separate_palettes_on: Some(true),
            ..Default::default()
        };
        lib.sync_folder_palette(&settings);
        let pastel = kritzel_core::palette::ALL[5].colors[2];
        let c = lib.folder_rgb("Mathe");
        assert_eq!(
            ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32,
            pastel & 0xFF_FFFF
        );
        assert_eq!(lib.folder_base_rgb("Mathe/Algebra"), pastel & 0xFF_FFFF);
        assert_eq!(lib.colors["Mathe"].color, 2, "stored color unchanged");
        settings.separate_palettes_on = Some(false);
        lib.sync_folder_palette(&settings);
        assert_eq!(
            lib.folder_rgb("Mathe"),
            built_in,
            "switched off: built-in again"
        );
        assert!(lib.create_folder("", QUICK_FOLDER, None, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Importers for files from other apps, shown together as "Andere Dateitypen importieren" (import other file types)
/// in the library's "Neu" (new) menu and in the subject menu of the header bar. Apart from OneNote, which has its own
/// dialog, the entries come from the core's format registry (`kritzel_core::interchange::importers`): a new format
/// registered there appears in every import menu without a change here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherImport {
    OneNote,
    /// A format that is planned but not readable yet: shown greyed out (name as in the menu).
    Planned(&'static str),
    /// Whole folder trees of PDFs, keeping the subfolders (the OneNote dialog's PDF kind).
    PdfFolder,
    /// A format of the core registry, by its id (`FormatInfo::id`).
    Format(&'static str),
}

pub const OTHER_IMPORTS: &str = "Andere Dateitypen importieren";

/// Hover text of "PDF öffnen": every PDF goes through it, also the editable exports of note apps and browsers.
pub const PDF_HINT: &str = "PDF als neues Heft anlegen; Handschrift, Notizen und Textfelder aus Goodnotes, Firefox, \
                            Edge und anderen werden bearbeitbar";

/// Formats on the list in `docs/FORMATS.md` that are not readable yet; greyed out in the import menus.
const PLANNED: [&str; 5] = ["Rnote", "Saber", "Supernote", "Notability", "reMarkable"];

impl OtherImport {
    /// All entries in menu order, the planned ones last. Plain PDF is left out: "PDF öffnen" already stands in the
    /// menu.
    pub fn all() -> Vec<Self> {
        let mut list = vec![Self::OneNote];
        // Folders need the folder picker of the PC; single PDFs go through "PDF öffnen" everywhere.
        if !cfg!(any(target_arch = "wasm32", target_os = "android")) {
            list.push(Self::PdfFolder);
        }
        list.extend(
            kritzel_core::interchange::importers()
                .into_iter()
                .map(|importer| importer.info().id)
                .filter(|id| *id != "pdf")
                .map(Self::Format),
        );
        list.extend(PLANNED.map(Self::Planned));
        list
    }

    /// Can be chosen (planned formats are shown greyed out).
    pub fn ready(self) -> bool {
        !matches!(self, Self::Planned(_))
    }

    fn info(self) -> Option<&'static kritzel_core::interchange::FormatInfo> {
        match self {
            Self::OneNote | Self::PdfFolder | Self::Planned(_) => None,
            Self::Format(id) => kritzel_core::interchange::importer(id).map(|i| i.info()),
        }
    }

    /// German label (translated where shown).
    pub fn label(self) -> String {
        match (self, self.info()) {
            (Self::PdfFolder, _) => "PDF-Ordner importieren".into(),
            (Self::Planned(name), _) => format!("{name} importieren"),
            (_, None) => "OneNote importieren".into(),
            (_, Some(info)) => format!("{} importieren", info.name),
        }
    }

    pub fn hint(self) -> &'static str {
        match (self, self.info()) {
            (Self::PdfFolder, _) => {
                "Ganze Ordner mit PDFs übernehmen; Unterordner werden Kritzel-Ordner, Handschrift und Textfelder \
                 aus Anmerkungen werden bearbeitbar"
            }
            (Self::Planned(_), _) => "Kommt bald",
            (_, None) => "OneNote-Abschnitte (.one) oder ganze Notizbücher als Hefte übernehmen",
            (_, Some(info)) => info.hint,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::OneNote | Self::Planned(_) => "lib_folder",
            Self::PdfFolder => "a_pictureAsPdf",
            Self::Format(id) if id.ends_with("pdf") => "a_pictureAsPdf",
            Self::Format(_) => "lib_folder",
        }
    }
}

/// Row of a menu like the legacy Android app's `DropdownMenuItem`: icon (24 dp), text 17 sp, 48 dp high.
fn fab_row(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    icon: &'static str,
    label: &str,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(180.0, 48.0), Sense::click());
    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    icons.paint(
        ui.painter(),
        pos2(r.left() + 28.0, r.center().y),
        24.0,
        icon,
        th.muted,
    );
    ui.painter().text(
        pos2(r.left() + 52.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(15.0, W::Medium),
        th.ink,
    );
    resp
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    fn entry(id: &str, w: f64, h: f64) -> Entry {
        Entry {
            path: PathBuf::from(format!("{id}.kritzel")),
            meta: serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "pages": [{"id": "p", "w": w, "h": h, "tpl": "BLANK"}]
            }))
            .unwrap(),
            copies: vec![],
            placeholder: false,
        }
    }

    /// Setting `libraryPreview` (user request, 2026-11-10): same size or document format.
    #[test]
    fn preview_heights_follow_the_setting_and_the_page_format() {
        let mut lib = Library::new();
        let a4 = entry("a4", 595.0, 842.0);
        let slide = entry("folie", 960.0, 540.0);
        let strip = entry("streifen", 100.0, 2000.0);
        let width = 224.0;
        for e in [&a4, &slide, &strip] {
            assert_eq!(
                lib.card_height(e, width),
                lib.card_size.card_h(),
                "gleiche Grösse für alle"
            );
        }
        // Card sizes (user wish 2026-12-12): large is the size before, medium the new default.
        assert_eq!(lib.card_size, CardSize::Medium);
        assert_eq!(CardSize::Large.card_h(), CARD_H);
        assert!(CardSize::Small.card_h() < CardSize::Medium.card_h());
        assert!(CardSize::Medium.card_h() < CardSize::Large.card_h());
        lib.preview_format = true;
        let w = width - 24.0;
        assert!(
            (lib.thumb_height(&a4, width) - w * 842.0 / 595.0).abs() < 0.01,
            "A4 hoch"
        );
        assert!(
            (lib.thumb_height(&slide, width) - w * 540.0 / 960.0).abs() < 0.01,
            "Folie breit"
        );
        assert_eq!(
            lib.thumb_height(&strip, width),
            w * 1.5,
            "sehr lange Seiten begrenzt"
        );
        assert!(lib.card_height(&slide, width) < lib.card_height(&a4, width));
        let settings: kritzel_core::settings::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.library_preview, "same", "Standard wie bisher");
    }

    /// Windowless as an image: `cargo test -p kritzel-desktop --lib library_preview_render -- --ignored`,
    /// result `target/onenote-qa/bibliothek-dokumentformat.png`.
    #[test]
    #[ignore]
    fn library_preview_render() {
        use crate::qa_render;
        let data = qa_render::dir().join("bibliothek-format/_data");
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        for (id, title, w, h, tpl) in [
            ("a4", "A4 Hochformat", 595.0, 842.0, "LINED"),
            ("folie", "Präsentation 16:9", 960.0, 540.0, "BLANK"),
            ("a5q", "A5 quer", 595.0, 420.0, "GRID"),
        ] {
            let mut file = kritzel_core::KritzelFile::new(
                serde_json::from_value(serde_json::json!({
                    "id": id, "title": title, "pages": [{"id": "p", "w": w, "h": h, "tpl": tpl}]
                }))
                .unwrap(),
            );
            file.pages.entry("p".into()).or_default().elements = serde_json::from_value(serde_json::json!([
                {"t":"s","id":"s","pen":"BALLPOINT","c":-14575885,"w":4,"p":[40,40,0.5,w - 40.0,h - 40.0,0.5]},
                {"t":"s","id":"z","pen":"BALLPOINT","c":-65536,"w":4,"p":[40,h - 40.0,0.5,w - 40.0,40,0.5]}
            ]))
            .unwrap();
            kritzel_core::storage::save_archive(&file, &data.join(format!("{id}.kritzel")))
                .unwrap();
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut lib = Library::new();
        lib.set_location(Some(data), None);
        lib.preview_format = true;
        let mut icons = Icons::default();
        let mut output = None;
        for frame in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(960.0, 800.0, frame), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = lib.ui(ui, &Theme::LIGHT, &mut icons, false);
                });
            }));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            960.0,
            800.0,
            "bibliothek-dokumentformat",
        );
    }

    /// Sort button and order by name, windowless as an image: `cargo test -p kritzel-desktop --lib
    /// library_sort_render -- --ignored`, image in `qa_render::dir()` as `bibliothek-sortierung.png`.
    #[test]
    #[ignore]
    fn library_sort_render() {
        use crate::qa_render;
        use kritzel_core::library_sort::SortKey;
        let data = qa_render::dir().join("bibliothek-sortierung/_data");
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        for (id, title, created, endless) in [
            ("z", "Zitrone", 3, false),
            ("a", "Ärger", 1, true),
            ("b", "banane", 2, false),
        ] {
            let page = if endless {
                serde_json::json!({"id": "p", "w": 800, "h": 600, "tpl": "BLANK", "endless": true})
            } else {
                serde_json::json!({"id": "p", "w": 595, "h": 842, "tpl": "LINED"})
            };
            let file = kritzel_core::KritzelFile::new(
                serde_json::from_value(serde_json::json!({
                    "id": id, "title": title, "created": created, "modified": created, "pages": [page]
                }))
                .unwrap(),
            );
            kritzel_core::storage::save_archive(&file, &data.join(format!("{id}.kritzel")))
                .unwrap();
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut lib = Library::new();
        lib.set_location(Some(data), None);
        lib.sort = SortOrder {
            key: SortKey::Name,
            ascending: true,
        };
        let mut icons = Icons::default();
        let mut output = None;
        for frame in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(960.0, 700.0, frame), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = lib.ui(ui, &Theme::LIGHT, &mut icons, false);
                });
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 960.0, 700.0, "bibliothek-sortierung");
    }
}

#[cfg(test)]
mod sync_status_tests {
    use super::*;

    fn meta(modified: i64) -> DocMeta {
        let mut meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "w1", "title": "Woche 1", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        meta.modified = modified;
        meta
    }

    #[test]
    fn status_follows_the_last_sync_like_android_alt() {
        let mut sync = kritzel_core::sync_state::SyncState::default();
        // No entry: waiting.
        assert_eq!(sync_status(&sync, &meta(10)), 2);
        let info = kritzel_core::sync_state::SyncInfo {
            kritzel_id: Some("remote".into()),
            synced_local_modified: 10,
            ..Default::default()
        };
        sync.docs.insert("w1".into(), info);
        assert_eq!(sync_status(&sync, &meta(10)), 1);
        // Changed locally afterwards: waiting again.
        assert_eq!(sync_status(&sync, &meta(11)), 2);
        // An entry without a remote ID does not count as synced.
        sync.docs.get_mut("w1").unwrap().kritzel_id = None;
        assert_eq!(sync_status(&sync, &meta(10)), 2);
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    #[test]
    fn a_notebook_opened_on_this_device_shows_up_in_recent() {
        let mut lib = Library::new();
        lib.opened_local.clear();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "neu1", "title": "Neu", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        lib.entries.push(Entry {
            path: PathBuf::from("neu1.kritzel"),
            meta,
            copies: vec![],
            placeholder: false,
        });
        assert!(
            lib.recent_entries().is_empty(),
            "ungeöffnet: nicht in der Liste"
        );
        lib.opened_local.insert("neu1".into(), 5);
        let ids: Vec<_> = lib
            .recent_entries()
            .into_iter()
            .map(|e| e.meta.id)
            .collect();
        assert_eq!(ids, ["neu1"]);
    }
}

#[cfg(test)]
mod trash_days_tests {
    use super::*;

    #[test]
    fn days_left_in_the_trash_count_down_from_thirty() {
        let mut lib = Library::new();
        let day = 24 * 60 * 60 * 1000;
        lib.trash_since.insert("neu".into(), now_ms());
        lib.trash_since
            .insert("zehn".into(), now_ms() - 10 * day - 1000);
        lib.trash_since.insert("alt".into(), now_ms() - 90 * day);
        assert_eq!(lib.trash_days_left("neu"), 30);
        assert_eq!(lib.trash_days_left("zehn"), 20);
        assert_eq!(lib.trash_days_left("alt"), 0);
        // Without an entry, today counts.
        assert_eq!(lib.trash_days_left("unbekannt"), 30);
    }
}

#[cfg(test)]
mod unreadable_tests {
    use super::*;

    #[test]
    fn unreadable_files_are_reported_once_and_not_for_the_trash() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-unreadable")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Empty archive (only a ZIP end marker), like the file from the legacy Android app: unreadable.
        let empty_zip = b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        std::fs::write(root.join("kaputt1.kritzel"), empty_zip).unwrap();
        std::fs::write(root.join("kaputt2.kritzel"), empty_zip).unwrap();
        // kaputt2 is in the trash.
        std::fs::write(root.join("_library.json"), r#"{"trashed":["kaputt2"]}"#).unwrap();
        let mut lib = Library::new();
        // `set_location` loads the storage location for the first time.
        lib.set_location(Some(root.clone()), None);
        assert!(
            lib.status.contains("1 Datei") && lib.status.contains("kaputt1.kritzel"),
            "{}",
            lib.status
        );
        assert!(
            !lib.status.contains("kaputt2"),
            "Papierkorb wird nicht gemeldet"
        );
        // Second load (notebook left): no repetition.
        lib.scan();
        assert!(lib.status.is_empty(), "{}", lib.status);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod subjects_overview_tests {
    use super::*;

    fn subject(id: Option<&str>, name: &str) -> SubjectItem {
        SubjectItem {
            id: id.map(str::to_owned),
            name: name.into(),
            detail: String::new(),
            data_dir: None,
            nextcloud: false,
        }
    }

    fn find_text(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<Pos2> {
        fn walk(shape: &egui::Shape, label: &str, found: &mut Option<Pos2>) {
            match shape {
                egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, label, found)),
                egui::Shape::Text(t) if t.galley.text() == label => {
                    *found = Some(t.pos + t.galley.size() / 2.0);
                }
                _ => {}
            }
        }
        let mut found = None;
        for c in shapes {
            walk(&c.shape, label, &mut found);
        }
        found
    }

    #[test]
    fn single_folder_stays_unchanged_and_multiple_subjects_show_folder_overview_in_both_views() {
        let mut lib = Library::new();
        // Single folder only: no subjects overview.
        lib.set_subjects(vec![subject(None, "Kritzel-Ordner")], None);
        assert!(!lib.has_subjects());
        lib.open_subjects();
        assert!(!lib.in_subjects());

        // Multiple subjects: overview is available and renders every subject as a folder in both views.
        lib.set_subjects(
            vec![
                subject(None, "Kritzel-Ordner"),
                subject(Some("mathe"), "Mathe"),
                subject(Some("physik"), "Physik"),
            ],
            Some("mathe".into()),
        );
        assert!(lib.has_subjects());
        lib.open_subjects();
        assert!(lib.in_subjects());

        for compact in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut icons = Icons::default();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
            let mut run =
                |events: Vec<egui::Event>| -> (Option<Action>, Vec<egui::epaint::ClippedShape>) {
                    let mut action = None;
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            action = lib.ui(ui, &Theme::LIGHT, &mut icons, compact);
                        },
                    );
                    out.textures_delta.clear();
                    (action, out.shapes)
                };
            let (_, shapes) = run(vec![]);
            assert!(
                find_text(&shapes, "Mathe").is_some(),
                "Mathe must be shown (compact={compact})"
            );
            let physik_pos = find_text(&shapes, "Physik")
                .expect("Physik must be shown as a folder on the start page");
            let click = vec![
                egui::Event::PointerMoved(physik_pos),
                egui::Event::PointerButton {
                    pos: physik_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = run(click);
            let (act, _) = run(vec![egui::Event::PointerButton {
                pos: physik_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            assert!(
                matches!(act, Some(Action::SelectLocation(Some(ref id))) if id == "physik"),
                "clicking Physik folder must select it (compact={compact})"
            );
        }

        // Stepping back from inside a subject returns to the subjects overview; back again returns false.
        lib.close_subjects();
        assert!(!lib.in_subjects());
        assert!(lib.back());
        assert!(lib.in_subjects());
        assert!(!lib.back());

        // Dropping back to a single location exits the subjects overview automatically.
        lib.set_subjects(vec![], None);
        assert!(!lib.has_subjects());
        assert!(!lib.in_subjects());
    }

    #[test]
    fn recently_opened_row_appears_above_notebooks_and_async_scan_loads_without_blocking() {
        let root = std::env::temp_dir().join(format!(
            "kritzel-lib-recent-top-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("alpha.kritzel");
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "alpha", "title": "Alpha", "folder": "", "created": 10, "modified": 10,
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        crate::host::save_notebook(&kritzel_core::KritzelFile::new(meta), &path).unwrap();

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut lib = Library::new();
        lib.mark_opened("alpha");
        lib.set_location_async(&ctx, Some(root.clone()), Some("Mathe".into()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while lib.is_scanning() && std::time::Instant::now() < deadline {
            if lib.poll_scan(&ctx) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!lib.is_scanning());
        assert!(lib.has_notebook("alpha"));

        let mut icons = Icons::default();
        let mut shapes = Vec::new();
        for frame in 0..3 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(frame as f64 * 0.05),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 900.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = lib.ui(ui, &Theme::LIGHT, &mut icons, false);
                    });
                },
            );
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        let recent_y = find_text(&shapes, "Zuletzt geöffnet")
            .expect("Zuletzt geöffnet heading must be rendered")
            .y;
        let hefte_y = find_text(&shapes, "1 Heft")
            .expect("Hefte heading must be rendered below Zuletzt geöffnet")
            .y;
        assert!(
            recent_y < hefte_y,
            "Zuletzt geöffnet ({recent_y}) must appear above Hefte ({hefte_y})"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
