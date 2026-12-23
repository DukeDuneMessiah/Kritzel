//! Shared Kritzel UI for native desktop and browser hosts (egui + wgpu).
//! (ARCHITECTURE.md, section 5). Notebooks, library and rules via `kritzel-core`.
//! Start: `cargo run --release -- [heft.kritzel | kritzel-ordner] [--vsync | --mailbox]`, F12 shows the metrics.
//! Default everywhere is without frame synchronization (lowest latency), see docs/stift-latenz/PERFORMANCE_RULES.md.

// UI drawing functions need many parameters; nested if-let stays more readable than let chains.
#![allow(clippy::too_many_arguments, clippy::collapsible_if)]

mod card_preview;
mod classic_tabs;
mod color_picker;
#[cfg(target_os = "linux")]
mod cursor_tip_linux;
mod dialoge;
mod drag_order;
mod editor;
mod export_as_dialog;
mod export_dialog;
mod folder_dialog;
mod folder_mirror;
#[cfg(not(target_arch = "wasm32"))]
mod gpu_capture;
mod host;
pub mod i18n;
mod icons;
mod icons_gen;
mod icons_local;
mod ink;
#[cfg(windows)]
mod ink_trail;
#[cfg(any(target_os = "ios", test))]
mod ios;
mod library;
mod library_conflicts;
mod library_folders;
mod library_notebooks;
#[cfg(not(target_arch = "wasm32"))]
mod locations_ui;
mod markdown;
mod markdown_app;
mod markdown_view;
mod material;
#[cfg(windows)]
mod native_adapter;
#[cfg(target_os = "linux")]
mod native_gestures_linux;
#[cfg(not(target_arch = "wasm32"))]
mod native_latency;
#[cfg(target_os = "linux")]
mod native_present_linux;
#[cfg(any(windows, target_os = "linux"))]
mod native_wet;
mod widgets;
// Nextcloud sync (WebDAV): not in the browser, where CORS blocks the calls (`docs/NEXTCLOUD.md`).
mod folder_import;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod git_ablage;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod git_ui;
mod new_menu;
#[cfg(not(target_arch = "wasm32"))]
mod nextcloud_ablage;
#[cfg(not(target_arch = "wasm32"))]
mod nextcloud_client_host;
#[cfg(not(target_arch = "wasm32"))]
mod nextcloud_host;
mod notebook_navigation;
mod notebook_tabs;
#[cfg(not(target_arch = "wasm32"))]
mod onedrive_host;
#[cfg(not(target_arch = "wasm32"))]
mod onedrive_ui;
mod reading_views;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod versions_ui;
// In the browser `std::fs` returns nothing: the list of custom templates stays empty there.
mod page_templates_host;
mod paper_picker;
#[cfg(not(target_arch = "wasm32"))]
mod pdf_export;
mod pen;
mod pen_actions;
mod pen_art;
#[cfg(windows)]
mod pen_button_diag;
#[cfg(any(windows, target_os = "linux"))]
mod pen_direct;
#[cfg(any(windows, target_os = "linux"))]
mod pen_log;
#[cfg(any(target_os = "linux", test))]
mod pen_tablet;
#[cfg(windows)]
mod pen_windows;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod qa_render;
#[cfg(not(target_arch = "wasm32"))]
mod qa_screenshot;
#[cfg(not(target_arch = "wasm32"))]
mod release_update;
mod render;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod screen_clip;
mod settings_preview;
mod settings_ui;
mod setup;
mod tasks_host;
mod text_render;
mod theme;
mod title_bar;
#[cfg(not(target_arch = "wasm32"))]
mod trace;
#[cfg(target_arch = "wasm32")]
mod web;
mod wheel_scroll;

use editor::{EdAction, Editor};
use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Stroke, StrokeKind, pos2, vec2};
use kritzel_core::KritzelFile;
use kritzel_core::model::{DocMeta, PageRef};
use library::{Action, Library, now_ms};
use markdown_app::Opened;
use pen::PenInput;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;
use theme::{Theme, W, font};
use web_time::Instant;

/// Desktop app settings (file `config.json` in the system's configuration folder).
#[derive(Default)]
struct Config {
    setup_completed: bool,
    root: Option<PathBuf>,
    locations: kritzel_core::notebook_locations::NotebookLocations,
    settings: kritzel_core::settings::Settings,
    /// Folder of the last imported PDF (`lastImportDir`): the next "PDF öffnen …" (open PDF) file picker starts there.
    last_import_dir: Option<PathBuf>,
    extra: serde_json::Map<String, serde_json::Value>,
}

pub(crate) fn config_path() -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(PathBuf::from("browser/config.json"))
    }
    // Tests never see the user's configuration: it holds the cloud sign-in and the sync notes, so a test app would
    // sync its temporary folder with the real account (restoring deleted notebooks, moving folders).
    #[cfg(all(test, not(target_arch = "wasm32")))]
    {
        let dir = std::env::temp_dir().join(format!("kritzel-test-config-{}", std::process::id()));
        Some(dir.join("config.json"))
    }
    #[cfg(all(not(test), target_os = "ios"))]
    {
        Some(
            PathBuf::from(std::env::var_os("HOME")?)
                .join("Library/Application Support/Kritzel/config.json"),
        )
    }
    #[cfg(not(any(test, target_arch = "wasm32", target_os = "ios")))]
    {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("kritzel-desktop").join("config.json"))
    }
}

/// Diagnostics to the Android log (`adb logcat -s Kritzel`); no effect on other systems.
pub fn android_log(message: &str) {
    #[cfg(target_os = "android")]
    {
        unsafe extern "C" {
            fn __android_log_write(prio: i32, tag: *const u8, text: *const u8) -> i32;
        }
        let text: String = message.chars().filter(|c| *c != '\0').collect();
        let text = format!("{text}\0");
        unsafe { __android_log_write(5, b"Kritzel\0".as_ptr(), text.as_ptr()) };
    }
    #[cfg(not(target_os = "android"))]
    let _ = message;
}

/// Even without a console window, a local diagnosis is kept on an error.
#[cfg(not(target_arch = "wasm32"))]
fn log_crash(message: &str) {
    use std::io::Write;
    android_log(message);
    let Some(path) = config_path().map(|p| p.with_file_name("crash.log")) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = crate::host::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            file,
            "\n{:?} Kritzel {} ({})\n{message}",
            std::time::SystemTime::now(),
            env!("KRITZEL_VERSION"),
            std::env::consts::OS
        );
    }
}

impl Config {
    fn load() -> Self {
        let v: serde_json::Value = config_path()
            .and_then(|p| crate::host::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        #[allow(unused_mut)]
        let mut config = Self::from_json(v);
        // Android: the Lenovo pen's buttons are preassigned once as in the legacy Android app (button 601 holds the
        // eraser, the copy and paste buttons cut and paste). Missing entries are added; whatever the user
        // changes or deletes afterwards stays (marker file `penkeys.v1`).
        #[cfg(target_os = "android")]
        if let Some(flag) = config_path().and_then(|p| p.parent().map(|d| d.join("penkeys.v1")))
            && !flag.exists()
        {
            let mut all = config.settings.effective_bindings();
            for (signal, action, hold) in [
                ("KEY:601", "ERASER", true),
                ("KEY:278", "CUT", false),
                ("KEY:279", "PASTE", false),
            ] {
                if !all.iter().any(|b| b.signal == signal) {
                    all.push(kritzel_core::settings::PenBinding {
                        signal: signal.into(),
                        action: action.into(),
                        hold,
                        extra: Default::default(),
                    });
                }
            }
            config.settings.pen_bindings = Some(all);
            if let Some(dir) = flag.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&flag, "1");
            let _ = config.save();
        }
        config
    }
    fn from_json(v: serde_json::Value) -> Self {
        let mut settings: kritzel_core::settings::Settings = v
            .get("settings")
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        settings.migrate_removed_views();
        // Existing configs without an explicit `oneNoteLayout` key also use the Ribbon view default.
        if v.get("settings")
            .is_some_and(|s| s.get("oneNoteLayout").is_none())
        {
            settings.one_note_layout = true;
        }
        // Existing configs without `uiTheme` keep the Classic look; new installations start in Atelier.
        if v.get("settings")
            .is_some_and(|s| s.get("uiTheme").is_none())
        {
            settings.ui_theme = "paper".into();
        }
        // Existing desktop configs that never saved `penPrediction` relied on the previous desktop-on default;
        // brand-new installations (`v.get("settings").is_none()`) start with prediction off.
        if !cfg!(target_arch = "wasm32")
            && v.get("settings")
                .is_some_and(|s| s.get("penPrediction").is_none())
        {
            settings.pen_prediction = Some(true);
        }
        if v.get("settings").and_then(|s| s.get("darkMode")).is_none() {
            settings.dark_mode = match v.get("theme").and_then(|t| t.as_str()) {
                Some("light") => 1,
                Some("dark") => 2,
                _ => 0,
            };
        }
        Config {
            // Existing installations keep their preferences. Only a genuinely
            // absent configuration starts the first-run guide automatically.
            setup_completed: v
                .get("quickSetupCompleted")
                .and_then(|v| v.as_bool())
                .unwrap_or(v.is_object()),
            root: v.get("root").and_then(|r| r.as_str()).map(PathBuf::from),
            locations: v
                .get("notebookLocations")
                .cloned()
                .and_then(|value| serde_json::from_value(value).ok())
                .unwrap_or_default(),
            settings,
            last_import_dir: v
                .get("lastImportDir")
                .and_then(|d| d.as_str())
                .map(PathBuf::from),
            extra: v.as_object().cloned().unwrap_or_default(),
        }
    }
    fn json(&self) -> serde_json::Value {
        let mut value = self.extra.clone();
        value.insert("quickSetupCompleted".into(), self.setup_completed.into());
        value.insert("root".into(), serde_json::json!(self.root));
        value.insert(
            "notebookLocations".into(),
            serde_json::json!(self.locations),
        );
        value.insert("theme".into(), self.settings.theme().into());
        value.insert("settings".into(), serde_json::json!(self.settings));
        value.remove("lastImportDir");
        if let Some(dir) = &self.last_import_dir {
            value.insert("lastImportDir".into(), serde_json::json!(dir));
        }
        value.into()
    }
    fn save(&self) -> Result<(), String> {
        // Tests never write to the user's real configuration.
        if cfg!(test) {
            return Ok(());
        }
        let p = config_path().ok_or("Kein Konfigurationsordner verfügbar.")?;
        crate::host::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")))
            .map_err(|e| e.to_string())?;
        let tmp = p.with_extension("tmp");
        crate::host::fs::write(&tmp, self.json().to_string())
            .and_then(|()| crate::host::fs::rename(tmp, p))
            .map_err(|e| format!("Einstellungen konnten nicht gespeichert werden: {e}"))
    }

    fn data_directory(&self) -> Result<Option<PathBuf>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(location) = self.locations.active()? {
            return locations_ui::location_directory(location, false).map(Some);
        }
        Ok(self.root.as_ref().map(|root| root.join("_data")))
    }

    fn prepare_data_directory(&self) -> Result<PathBuf, String> {
        let data = self.data_directory()?.ok_or("Zuerst eine Ablage wählen.")?;
        if self.locations.active.is_none() || cfg!(target_arch = "wasm32") {
            host::fs::create_dir_all(&data).map_err(|error| error.to_string())?;
        }
        Ok(data)
    }

    fn source_directory(&self) -> Result<Option<PathBuf>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(location) = self.locations.active()? {
            return Ok(Some(location.parent.clone()));
        }
        Ok(self.root.clone())
    }
}

/// Subject folder, its display name and the Kritzel storage location inside it (for "Daneben öffnen", open alongside).
fn split_places(cfg: &Config) -> (Option<PathBuf>, String, Option<PathBuf>) {
    let root = cfg.source_directory().ok().flatten();
    #[cfg(not(target_arch = "wasm32"))]
    let named = cfg
        .locations
        .active()
        .ok()
        .flatten()
        .map(|location| location.name.clone());
    #[cfg(target_arch = "wasm32")]
    let named = crate::host::fs::mounted_name();
    let label = named.unwrap_or_else(|| {
        root.as_ref()
            .and_then(|r| r.file_name())
            .map_or_else(|| "Ordner".into(), |n| n.to_string_lossy().into_owned())
    });
    #[cfg(target_arch = "wasm32")]
    let root = None;
    (root, label, cfg.data_directory().ok().flatten())
}

/// `KRITZEL_PREDICT_MS` takes precedence over the setting (measurements).
static PREDICT_FROM_ENV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Pending partial sync after deleting or leaving a notebook (with a short delay, so several changes
/// in a row result in one run).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct AutoSync {
    at: Option<Instant>,
    ids: std::collections::BTreeSet<String>,
    /// Sync the trash too (delete, restore, empty).
    library: bool,
    /// Full sync instead of a partial sync (after folder moves).
    full: bool,
}

struct App {
    setup: Option<setup::Setup>,
    #[cfg(target_os = "ios")]
    pencil_pointer: ios::PencilPointer,
    cfg: Config,
    lib: Library,
    /// OneDrive window and sign-in (not in the browser).
    #[cfg(not(target_arch = "wasm32"))]
    onedrive: onedrive_ui::OneDrive,
    /// Sync of the active Nextcloud storage location (subject directly in Nextcloud) and whether it should start next
    /// frame.
    #[cfg(not(target_arch = "wasm32"))]
    ablage: nextcloud_ablage::AblageSync,
    /// Sync of a notebook folder that lies in a Git repository (desktop only).
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    git: git_ablage::GitSync,
    /// A Git sync is wanted as soon as no notebook or note is open.
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    git_due: bool,
    /// Dialog "Git-Repository klonen".
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    git_clone: Option<git_ui::GitClone>,
    /// Dialog "Frühere Fassungen".
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    git_history: Option<git_ui::GitHistory>,
    /// Change view: versions from Git or a conflict copy on the pages (`versions_ui.rs`).
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    versions: Option<versions_ui::VersionView>,
    /// Notebook folder and the Git repository it lies in (looked up once per folder).
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    git_root_for: Option<(PathBuf, Option<PathBuf>)>,
    #[cfg(not(target_arch = "wasm32"))]
    ablage_due: bool,
    /// The trash has already been checked for expired notebooks (30 days) in this session.
    #[cfg(not(target_arch = "wasm32"))]
    trash_checked: bool,
    /// Sync was paused in the last frame (for the notice when opening a notebook).
    #[cfg(not(target_arch = "wasm32"))]
    sync_was_paused: bool,
    /// Since when sync has been paused (for the time-limited display).
    sync_paused_at: Option<std::time::Instant>,
    #[cfg(not(target_arch = "wasm32"))]
    auto_sync: AutoSync,
    /// The sync at app start has already been triggered.
    #[cfg(not(target_arch = "wasm32"))]
    startup_sync_done: bool,
    editor: Option<Editor>,
    /// Open export dialog (pages, format, contents).
    export_dialog: Option<export_dialog::ExportDialog>,
    /// "Exportieren als …" (export as, `export_as_dialog`): the open dialog, the choices made in this session (format,
    /// contents, PNG options), the pending save location and the job writing the files.
    export_as: Option<export_as_dialog::ExportAsDialog>,
    export_as_choice: export_as_dialog::Remembered,
    #[cfg(not(target_arch = "wasm32"))]
    export_as_target: Option<(
        std::sync::mpsc::Receiver<Option<std::path::PathBuf>>,
        export_as_dialog::ExportAsRequest,
    )>,
    export_as_job: Option<std::sync::mpsc::Receiver<String>>,
    /// Chosen export settings, until the save location is settled.
    #[cfg(not(target_arch = "wasm32"))]
    export_request: Option<export_dialog::ExportRequest>,
    /// The save location for the PDF output is being chosen.
    #[cfg(not(target_arch = "wasm32"))]
    pdf_dialog: Option<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>,
    /// Running PDF output.
    #[cfg(not(target_arch = "wasm32"))]
    pdf_export: Option<pdf_export::PdfExport>,
    notebook_tabs: notebook_tabs::NotebookTabs,
    /// Zoom and scroll position per notebook on this device, across restarts.
    reading_views: reading_views::ReadingViews,
    /// Last assigned notebook ID (milliseconds), so quick successive actions never get the same one.
    last_new_id: i64,
    /// Quick notes created in this session: when leaving, the tablet asks "Behalten?" (keep?) (like the legacy Android
    /// app).
    fresh_quick: std::collections::HashSet<String>,
    quick_leave: Option<String>,
    /// "Seiten auswählen › Neues Heft" (select pages › new notebook), executed after the editor part of the frame.
    pending_extract: Option<(PathBuf, Vec<String>)>,
    /// Running file picker for "PDF öffnen …" (open PDF) in the library.
    pdf_import: Option<host::FilesPicker>,
    /// Importer chosen in "Andere Dateitypen importieren" for the running file picker (`FormatInfo::id`).
    import_format: Option<&'static str>,
    /// Window currently has the system frame (`title_bar`); a change of the setting is passed to the window.
    frame_decorated: bool,
    /// Running conversion of the chosen files (`poll_pdf_import`) and the library folder they go into.
    pdf_import_job:
        Option<std::sync::mpsc::Receiver<(Vec<library_notebooks::PreparedFile>, String)>>,
    /// "Hintergrund-PDF fehlt" after importing one file (`missing_companion_ui`).
    missing_companion: Option<library_notebooks::MissingCompanion>,
    /// "Als Datei speichern (.kritzel)" (save as file): pending target choice and the notebook's bytes.
    #[cfg(not(target_arch = "wasm32"))]
    archive_export: Option<library_notebooks::FileExport>,
    /// Section of the OneNote ribbon, kept across tab switches.
    ribbon: editor::Ribbon,
    /// Full view of the OneNote view (`EdAction::FullView`): no header bar; `Some` holds whether the window was
    /// already in full screen before, so that leaving restores it.
    full_view: Option<bool>,
    /// Screen clip from another program (`screen_clip.rs`).
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    screen_clip: screen_clip::ScreenClip,
    /// Folder whose notebooks the tabs show ("" = top level of the storage location).
    tab_group: String,
    /// Notebook `tab_group` was last aligned to.
    tab_synced: Option<PathBuf>,
    /// Waiting for the newly selected subject's background scan to finish so its most recently opened notebook opens
    /// directly without bouncing back to the library view.
    pending_subject_open: bool,
    /// Keeps the Ribbon header and section navigation visible while transitioning to another notebook (after switching
    /// subjects or trashing the open notebook) so the library never flashes in between.
    opening_in_ribbon: bool,
    /// When the current subject switch started (for the loading bar delay).
    subject_switch_since: Option<Instant>,
    navigation: notebook_navigation::Navigation,
    /// Open Markdown note. Either this or `editor` is set, or neither (library).
    note: Option<markdown::Note>,
    /// Left notes still saving in the background.
    retiring_notes: Vec<markdown::Note>,
    /// A note just created: its page starts with the cursor in the name.
    new_note_title: Option<PathBuf>,
    /// Running file picker for "Markdown öffnen".
    markdown_pick: Option<host::FilePicker>,
    /// Focus of the window in the last frame, for notes.
    note_focus: bool,
    /// Fingers on the screen (tablet), see [`forget_lifted_fingers`].
    touches: std::collections::HashSet<u64>,
    /// Inputs in a tab's menu.
    tab_edit: Option<notebook_tabs::TabEdit>,
    /// Classic tab that the open document got only now (it had none before), see `App::leave_document`.
    fresh_classic_tab: Option<PathBuf>,
    /// Notebook tab being dragged to a new place (ID), see `notebook_tabs::head_row`.
    tab_drag: Option<String>,
    icons: icons::Icons,
    pen: PenInput,
    toast: Option<(String, Instant)>,
    settings_open: bool,
    settings_section: usize,
    /// "Farben" (colors) page: color picker and edited custom palette.
    settings_palette: settings_ui::PaletteUi,
    /// "Palette importieren" (import palette) file picker.
    palette_import: Option<host::FilePicker>,
    /// "Stiftlooks importieren" (import pen looks) file picker and "Stiftlooks exportieren" (export pen looks) save
    /// location.
    look_import: Option<host::FilePicker>,
    #[cfg(not(target_arch = "wasm32"))]
    look_export: Option<(std::sync::mpsc::Receiver<Option<PathBuf>>, String)>,
    /// "Einstellungen importieren" (import settings) file picker and the save location of an export.
    settings_import: Option<host::FilePicker>,
    #[cfg(not(target_arch = "wasm32"))]
    settings_export: Option<(std::sync::mpsc::Receiver<Option<PathBuf>>, String)>,
    /// "Palette exportieren" (export palette) save location and the content to write.
    #[cfg(not(target_arch = "wasm32"))]
    palette_export: Option<(std::sync::mpsc::Receiver<Option<PathBuf>>, String)>,
    learn_pen: bool,
    last_pen_signal: Option<String>,
    /// Last press of a pen button (signal, time in ms) and the gap between the last two presses of the same button
    /// (for trying out the double click time in the settings).
    last_pen_press: Option<(String, u64)>,
    pen_press_gap: Option<(String, u64)>,
    #[cfg(windows)]
    confirmed_ink_seq: u64,
    pen_router: kritzel_core::pen_shortcuts::SignalRouter,
    input_clock: Instant,
    /// Since the last input with unsaved changes (auto-save after a pause).
    dirty_since: Option<Instant>,
    /// Since when the open notebook has had any unsaved changes at all (upper bound without a pause).
    dirty_first: Option<Instant>,
    /// The window had focus in the last frame (a switch to "lost" saves immediately).
    was_focused: bool,
    show_stats: bool,
    applied_theme: Option<(egui::Theme, crate::theme::ThemeStyle, bool)>,
    frames: VecDeque<Instant>,
    frame_ms: f32,
    /// Trace log for the latency hunt (`KRITZEL_TRACE=datei.csv`): one line per frame.
    #[cfg(not(target_arch = "wasm32"))]
    trace: Option<trace::Trace>,
    /// Reused buffer for the wheel messages drained into the trace each frame.
    #[cfg(windows)]
    trace_wheels: Vec<winit::platform::windows::WheelMessage>,
    /// Open folder dialog. It runs in its own thread: if it blocks the UI,
    /// the window stops responding and the compositor treats it as hung.
    root_dialog: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    /// Open "Neuer Ordner" (new folder) dialog (library or OneNote header bar).
    folder_dialog: Option<folder_dialog::FolderDialog>,
    solve_dialog: Option<library_notebooks::SolveDialog>,
    /// "OneNote importieren" (import OneNote) dialog with a running import.
    onenote_import: Option<folder_import::OneNoteImport>,
    /// Notebook currently being read in the background (tab switch without a hang, 2026-11-16).
    opening: Option<Opening>,
    /// Left notebooks still saving in the background.
    retiring: Vec<Editor>,
    /// Open PDFs of inactive notebooks; the key is the owning notebook's path.
    alongside_pdfs: std::collections::HashMap<PathBuf, editor::AlongsidePdf>,
    /// Only panes with pending saves need to be polled while another notebook is open.
    alongside_saving: std::collections::HashSet<PathBuf>,
    new_notebook_dialog: Option<library_notebooks::NewNotebookDialog>,
    #[cfg(not(target_arch = "wasm32"))]
    locations_ui: locations_ui::LocationsUi,
    /// Visual check without interaction (`KRITZEL_SCREENSHOT=bild.png`).
    #[cfg(not(target_arch = "wasm32"))]
    qa_screenshot: Option<qa_screenshot::Screenshot>,
}

impl App {
    /// Android back key like in the legacy Android app: first closes menus and dialogs (as Esc), then leaves the
    /// editor, goes up one level in the library and exits the app only on the start page.
    #[cfg(target_os = "android")]
    fn on_back(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let overlay = egui::Popup::is_any_open(ctx)
            || self.settings_open
            || self.folder_dialog.is_some()
            || self.solve_dialog.is_some()
            || self.onenote_import.is_some()
            || self.new_notebook_dialog.is_some()
            || self.quick_leave.is_some()
            || self.export_dialog.is_some()
            || self.location_dialog_open()
            || self.lib.dialog_open()
            || self.navigation.modal_open()
            || self.editor.as_ref().is_some_and(Editor::back_pending);
        if overlay {
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        } else if self.document_open() {
            self.close_editor();
        } else if !self.lib.back() {
            // Start page: exit the app (the editor is closed, everything saved). `Close` does not finish the Activity.
            std::process::exit(0);
        }
    }

    /// Saves the open notebook on focus loss (Android: an app in the background can be killed without `on_exit`)
    /// and otherwise after a 5 s pause without input. Never in the middle of a stroke and never while the pen is
    /// nearby (`busy`): saving between two strokes stalled the UI thread exactly when the next one touched down.
    /// Written in the background ([`Editor::save_in_background`]); only Android saves directly on focus loss.
    #[cfg(not(target_arch = "wasm32"))]
    fn autosave(&mut self, ctx: &egui::Context, busy: bool) {
        const IDLE: std::time::Duration = std::time::Duration::from_secs(5);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let lost_focus = self.was_focused && !focused;
        self.was_focused = focused;
        // Without a pause (pen keeps reporting "near"), after one minute at the latest, never in the middle of a
        // stroke.
        const LONGEST: std::time::Duration = std::time::Duration::from_secs(60);
        let Some(ed) = self.editor.as_mut() else {
            self.dirty_since = None;
            self.dirty_first = None;
            return;
        };
        let mut failed = ed.poll_background_save();
        let first = if ed.dirty {
            *self.dirty_first.get_or_insert_with(Instant::now)
        } else {
            self.dirty_first = None;
            Instant::now()
        };
        if !ed.dirty {
            self.dirty_since = None;
        } else if !ed.drawing() && !ed.editing_open() && first.elapsed() >= LONGEST {
            failed = ed.save_in_background().err();
            self.dirty_since = None;
            self.dirty_first = None;
        } else if lost_focus && !ed.inking() {
            failed = if cfg!(target_os = "android") {
                ed.save().err()
            } else {
                ed.save_in_background().err()
            };
            self.dirty_since = None;
        } else if busy || ed.drawing() || ed.editing_open() {
            // The pause starts only after the last input.
            self.dirty_since = Some(Instant::now());
            ctx.request_repaint_after(IDLE);
        } else {
            let since = *self.dirty_since.get_or_insert_with(Instant::now);
            let quiet = since.elapsed();
            if quiet >= IDLE {
                failed = ed.save_in_background().err();
                self.dirty_since = None;
            } else {
                ctx.request_repaint_after(IDLE - quiet);
            }
        }
        if ed.saving_in_background() {
            // Fetch the result even if nothing else happens (an error should appear as a notice).
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(error) = failed {
            self.dirty_since = Some(Instant::now());
            self.toast(error);
        }
    }

    fn ribbon_transitioning(&self) -> bool {
        self.cfg.settings.one_note_layout
            && (self.pending_subject_open || (self.opening_in_ribbon && self.opening.is_some()))
    }

    fn uses_notebook_navigation(&self) -> bool {
        self.cfg.settings.one_note_layout
            && self.cfg.settings.show_notebook_navigation
            && self.full_view.is_none()
            && match &self.editor {
                Some(ed) => ed.navigation_visible(),
                None => self.note.is_some() || self.ribbon_transitioning(),
            }
    }

    /// Is a PDF output running or its save location being chosen?
    fn exporting(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.pdf_export.is_some() || self.pdf_dialog.is_some();
        #[cfg(target_arch = "wasm32")]
        false
    }

    fn new(cc: &eframe::CreationContext<'_>, arg: Option<PathBuf>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        if let Some(gpu) = &cc.wgpu_render_state {
            let _ = render::GPU.set(gpu.clone());
        }
        #[cfg(any(windows, target_os = "linux"))]
        if pen_direct::requested_drawing() {
            native_wet::warm();
        }
        Self::build(Config::load(), PenInput::new(cc), arg)
    }

    fn build(mut cfg: Config, pen: PenInput, arg: Option<PathBuf>) -> Self {
        let frame_decorated = !title_bar::custom_frame(&cfg.settings);
        // Tests run in parallel and read German texts: there only an explicitly chosen language applies.
        if !cfg!(test) || !cfg.settings.language.is_empty() {
            i18n::set(i18n::from_setting(&cfg.settings.language));
        }
        #[cfg(target_arch = "wasm32")]
        {
            cfg.root = Some(PathBuf::from("browser"));
        }
        let mut open_file = None;
        // Tests run in parallel and share the process-global `PREDICT_MS` (e.g. `native_wet` tests).
        if !cfg!(test) && !PREDICT_FROM_ENV.load(std::sync::atomic::Ordering::Relaxed) {
            editor::PREDICT_MS.store(
                cfg.settings.prediction_ms(cfg!(target_arch = "wasm32")),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        if let Some(a) = arg {
            if a.is_dir() {
                cfg.root = Some(a);
                #[cfg(not(target_os = "ios"))]
                {
                    cfg.locations.active = None;
                }
            } else {
                open_file = Some(a);
            }
        }
        let show_stats = cfg.settings.show_perf;
        let mut app = App {
            setup: (!cfg.setup_completed && !cfg!(test)).then(|| setup::Setup::new(&cfg.settings)),
            #[cfg(target_os = "ios")]
            pencil_pointer: Default::default(),
            root_dialog: None,
            folder_dialog: None,
            solve_dialog: None,
            onenote_import: None,
            opening: None,
            retiring: Vec::new(),
            alongside_pdfs: Default::default(),
            alongside_saving: Default::default(),
            new_notebook_dialog: None,
            #[cfg(not(target_arch = "wasm32"))]
            locations_ui: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            qa_screenshot: qa_screenshot::Screenshot::from_env(),
            lib: Library::new(),
            #[cfg(not(target_arch = "wasm32"))]
            onedrive: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            ablage: Default::default(),
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            git: Default::default(),
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            git_due: false,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            git_clone: None,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            git_history: None,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            versions: None,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            git_root_for: None,
            #[cfg(not(target_arch = "wasm32"))]
            ablage_due: false,
            #[cfg(not(target_arch = "wasm32"))]
            trash_checked: false,
            #[cfg(not(target_arch = "wasm32"))]
            sync_was_paused: false,
            sync_paused_at: None,
            #[cfg(not(target_arch = "wasm32"))]
            auto_sync: AutoSync::default(),
            #[cfg(not(target_arch = "wasm32"))]
            startup_sync_done: false,
            cfg,
            editor: None,
            export_dialog: None,
            #[cfg(not(target_arch = "wasm32"))]
            export_request: None,
            #[cfg(not(target_arch = "wasm32"))]
            pdf_dialog: None,
            export_as: None,
            export_as_choice: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            export_as_target: None,
            export_as_job: None,
            #[cfg(not(target_arch = "wasm32"))]
            pdf_export: None,
            notebook_tabs: Default::default(),
            reading_views: reading_views::ReadingViews::load(),
            last_new_id: 0,
            fresh_quick: Default::default(),
            quick_leave: None,
            pending_extract: None,
            pdf_import: None,
            import_format: None,
            frame_decorated,
            pdf_import_job: None,
            missing_companion: None,
            #[cfg(not(target_arch = "wasm32"))]
            archive_export: None,
            ribbon: editor::Ribbon::Draw,
            full_view: None,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            screen_clip: Default::default(),
            tab_group: String::new(),
            tab_synced: None,
            pending_subject_open: false,
            opening_in_ribbon: false,
            subject_switch_since: None,
            navigation: Default::default(),
            note: None,
            retiring_notes: Vec::new(),
            new_note_title: None,
            markdown_pick: None,
            note_focus: true,
            touches: Default::default(),
            tab_edit: None,
            fresh_classic_tab: None,
            tab_drag: None,
            icons: Default::default(),
            pen,
            toast: None,
            settings_open: false,
            settings_section: 0,
            settings_palette: Default::default(),
            palette_import: None,
            look_import: None,
            #[cfg(not(target_arch = "wasm32"))]
            look_export: None,
            settings_import: None,
            #[cfg(not(target_arch = "wasm32"))]
            settings_export: None,
            #[cfg(not(target_arch = "wasm32"))]
            palette_export: None,
            learn_pen: false,
            last_pen_signal: None,
            last_pen_press: None,
            pen_press_gap: None,
            #[cfg(windows)]
            confirmed_ink_seq: 0,
            pen_router: Default::default(),
            input_clock: Instant::now(),
            dirty_since: None,
            dirty_first: None,
            was_focused: true,
            show_stats,
            applied_theme: None,
            frames: VecDeque::new(),
            frame_ms: 0.0,
            #[cfg(not(target_arch = "wasm32"))]
            trace: trace::Trace::from_env(),
            #[cfg(windows)]
            trace_wheels: Vec::new(),
        };
        // The scroll trace also logs each wheel message from Windows (only while tracing).
        #[cfg(windows)]
        if app.trace.is_some() {
            winit::platform::windows::enable_wheel_log();
        }
        app.refresh_library_location();
        app.prune_classic_tabs();
        if let Some(f) = open_file {
            app.open(&f);
        } else if app.lib.has_subjects() {
            // Start on the subject folder overview whenever multiple subjects/locations are linked.
            app.lib.open_subjects();
        }
        app
    }

    fn theme(&self, ctx: &egui::Context) -> Theme {
        let dark = match self.cfg.settings.theme() {
            "dark" => true,
            "light" => false,
            _ => ctx.system_theme() == Some(egui::Theme::Dark),
        };
        let style = crate::theme::ThemeStyle::parse(self.cfg.settings.ui_theme());
        style.theme(dark)
    }

    fn toast(&mut self, s: impl Into<String>) {
        // Every message of the app (also errors from the core) goes through here: translate once.
        self.toast = Some((i18n::trs(s.into()), Instant::now()));
    }

    fn refresh_library_location(&mut self) {
        self.refresh_library_location_with(None);
    }

    fn refresh_library_location_with(&mut self, ctx: Option<&egui::Context>) {
        #[cfg(not(target_arch = "wasm32"))]
        let label = self.cfg.locations.active.as_ref().map(|id| {
            self.cfg
                .locations
                .entries
                .iter()
                .find(|entry| &entry.id == id)
                .map_or_else(|| "Unbekannte Ablage".into(), |entry| entry.name.clone())
        });
        #[cfg(target_arch = "wasm32")]
        let label = crate::host::fs::mounted_name();
        // Nextcloud storage location: sync on open and on the circle icon (in the next frame, where the context is
        // available).
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.ablage_due = true;
        }
        match self.cfg.data_directory() {
            Ok(directory) => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(ctx) = ctx {
                    self.lib.set_location_async(ctx, directory, label);
                } else {
                    self.lib.set_location(directory, label);
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = ctx;
                    self.lib.set_location(directory, label);
                }
            }
            Err(error) => {
                self.lib.set_location(None, label);
                self.toast(error);
            }
        }
        self.sync_library_subjects();
    }

    /// Opens the most recently opened notebook or note in the current storage location (falling back to the first
    /// openable entry in Ribbon tab order). Returns `false` if the location has no openable entries.
    pub(crate) fn try_open_recent_in_location(&mut self) -> bool {
        let target = self.lib.most_recent_openable().or_else(|| {
            self.lib.first_openable_in_tab_order(
                &self.cfg.settings.tab_order,
                &self.cfg.settings.pinned_tabs,
            )
        });
        let Some(entry) = target else {
            return false;
        };
        self.tab_group = entry.meta.folder.clone();
        self.opening_in_ribbon = true;
        self.open(&entry.path);
        true
    }

    pub(crate) fn sync_library_subjects(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut items = Vec::new();
            if !self.cfg.locations.entries.is_empty() {
                if let Some(root) = &self.cfg.root {
                    items.push(library::SubjectItem {
                        id: None,
                        name: "Kritzel-Ordner".into(),
                        detail: root.display().to_string(),
                        data_dir: Some(root.join("_data")),
                        nextcloud: false,
                    });
                }
                for loc in &self.cfg.locations.entries {
                    let remote = loc.remote();
                    let detail = match &remote {
                        Some(r) => {
                            let host = r
                                .server
                                .split_once("://")
                                .map_or(r.server.as_str(), |(_, h)| h);
                            if r.path.trim_matches('/').is_empty() {
                                host.to_owned()
                            } else {
                                format!("{host} › {}", r.path.trim_matches('/'))
                            }
                        }
                        None => loc.parent.display().to_string(),
                    };
                    items.push(library::SubjectItem {
                        id: Some(loc.id.clone()),
                        name: loc.name.clone(),
                        detail,
                        data_dir: loc.data_path().ok(),
                        nextcloud: remote.is_some(),
                    });
                }
            }
            self.lib
                .set_subjects(items, self.cfg.locations.active.clone());
        }
    }

    /// Starts the sync of the active storage location if it is a Nextcloud one. If one is already running, this one
    /// follows.
    #[cfg(not(target_arch = "wasm32"))]
    fn start_ablage_sync(&mut self, ctx: &egui::Context) {
        let Ok(Some(location)) = self.cfg.locations.active() else {
            return;
        };
        if location.remote().is_none() {
            return;
        }
        let location = location.clone();
        match self.onedrive.nextcloud_account() {
            Some(account) => {
                if !self.ablage.start(ctx, account, location) {
                    self.ablage_due = true;
                }
            }
            None => self.toast(format!(
                "„{}“ liegt in der Nextcloud: bitte anmelden (Wolkensymbol › Nextcloud).",
                location.name
            )),
        }
    }

    /// Git storage location: sync once no notebook or note is open (never touches an open file), then show the result.
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn git_sync_step(&mut self, ctx: &egui::Context) {
        if self.git_due && self.editor.is_none() && self.note.is_none() && !self.git.running() {
            self.git_due = false;
            if let Some(dir) = self.lib.data_dir()
                && git_ablage::repo_root(dir).is_some()
            {
                self.git.start(ctx, dir.to_path_buf());
            }
        }
        let Some((dir, result)) = self.git.poll() else {
            return;
        };
        let name = dir
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        match result {
            Ok(report) => {
                if self.lib.data_dir() == Some(dir.as_path()) {
                    self.lib
                        .set_git_states(git_ablage::absolute_states(&dir, &report));
                    if report.changed_local() {
                        self.lib.scan();
                    }
                }
                let incoming = git_ablage::absolute_incoming(&dir, &report);
                let new_from_others = !incoming.is_empty();
                if let Some(before) = &report.before {
                    self.lib.add_git_incoming(incoming, before, now_ms());
                }
                if let Some(text) = report.summary(&name) {
                    self.toast(if new_from_others {
                        format!(
                            "{text} · {}",
                            crate::i18n::t("Neues von anderen ist grün markiert")
                        )
                    } else {
                        text
                    });
                }
            }
            Err(error) => self.toast(format!("Git „{name}“: {error}")),
        }
    }

    /// Take over the result of a storage location sync: show changed files, notice on changes or errors.
    #[cfg(not(target_arch = "wasm32"))]
    fn poll_ablage_sync(&mut self) {
        let Some((location, result)) = self.ablage.poll() else {
            return;
        };
        match result {
            Ok(report) => {
                if report.changed_local()
                    && self.cfg.locations.active.as_deref() == Some(location.id.as_str())
                {
                    self.lib.scan();
                }
                if let Some(text) = report.summary(&location.name) {
                    self.toast(text);
                }
            }
            Err(error) => self.toast(format!("Nextcloud-Ablage „{}“: {error}", location.name)),
        }
    }

    /// With the own window frame the library's header is the title bar. Only open tabs of the classic view need a bar
    /// of their own above it.
    fn library_is_title_bar(&self, ctx: &egui::Context) -> bool {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        let versions = self.versions.is_some();
        #[cfg(any(target_arch = "wasm32", target_os = "android"))]
        let versions = false;
        !versions
            && !self.document_open()
            && !self.ribbon_transitioning()
            && title_bar::shown(ctx, &self.cfg.settings)
            && (self.cfg.settings.one_note_layout || self.classic_tab_paths().is_empty())
    }

    fn location_dialog_open(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.locations_ui.open
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Writes the open notebook and all notes and waits for it.
    fn save_documents(&mut self) -> Result<(), String> {
        if let Some(ed) = &mut self.editor {
            ed.save()?;
        }
        for pdf in self.alongside_pdfs.values_mut() {
            pdf.save()?;
        }
        self.alongside_saving.clear();
        self.save_notes_now()
    }

    /// Open a notebook without stalling the UI: the file is read in the background ([`Self::poll_opening`]),
    /// the tab is active immediately, and a loading bar runs over the page. Previously a tab switch read the whole
    /// archive on the UI thread (notebooks with PDF pages 20-70 MB, 0.2-0.4 s), and the first frame also decoded all
    /// images (3 s).
    fn open(&mut self, path: &Path) {
        if self.open_path() == Some(path) {
            self.opening = None;
            return;
        }
        if self.opening.as_ref().is_some_and(|o| o.path == path) {
            return;
        }
        // Back to a notebook still saving in the background: take the in-memory state, not the file
        // (which would still be the old state).
        if let Some(i) = self
            .retiring
            .iter()
            .position(|ed| ed.path.as_deref() == Some(path))
        {
            self.opening = None;
            let mut ed = self.retiring.remove(i);
            ed.look_at_notes_again();
            self.retire_current();
            self.pen_router.cancel();
            self.restore_alongside_pdf(&mut ed);
            self.lib.mark_opened(&ed.file.meta.id);
            self.opening_in_ribbon = false;
            self.subject_switch_since = None;
            self.editor = Some(ed);
            // Its tab may have been closed meanwhile (closed with ×, or left unused): it gets one again.
            if !self.cfg.settings.one_note_layout {
                self.classic_tab_opened(path);
            }
            return;
        }
        if self.resume_note(path) {
            self.opening = None;
            self.opening_in_ribbon = false;
            self.subject_switch_since = None;
            self.pen_router.cancel();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                self.lib.mark_opened(name);
            }
            if !self.cfg.settings.one_note_layout && path.parent() == self.lib.data_dir() {
                self.classic_tab_opened(path);
            }
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let target = path.to_path_buf();
        crate::host::spawn_job(move || {
            let _ = tx.send(markdown_app::read(&target));
        });
        let title = self
            .lib
            .title_of(path)
            .filter(|t| !t.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| path.file_stem().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        self.opening = Some(Opening {
            path: path.to_path_buf(),
            title,
            rx,
            since: Instant::now(),
        });
    }

    /// Puts the open notebook or note away; it keeps saving in the background.
    fn retire_current(&mut self) {
        if let Some(mut current) = self.editor.take() {
            current.release_pen_hold();
            self.notebook_tabs.remember(self.lib.data_dir(), &current);
            self.reading_views.remember(&current, false);
            if let Err(error) = current.save_in_background() {
                self.toast(error);
            }
            self.park_alongside_pdf(&mut current);
            self.retiring.push(current);
        }
        self.retire_note();
    }

    fn park_alongside_pdf(&mut self, editor: &mut Editor) {
        let Some(path) = editor.path.clone() else {
            return;
        };
        if let Some(pdf) = editor.take_alongside_pdf() {
            if pdf.needs_save() {
                self.alongside_saving.insert(path.clone());
            }
            self.alongside_pdfs.insert(path, pdf);
        }
    }

    fn restore_alongside_pdf(&mut self, editor: &mut Editor) {
        if let Some(path) = editor.path.as_deref()
            && let Some(pdf) = self.alongside_pdfs.remove(path)
        {
            self.alongside_saving.remove(path);
            editor.attach_alongside_pdf(pdf);
        }
    }

    /// For tests: open and wait until the notebook has been read and taken over.
    #[cfg(test)]
    pub(crate) fn open_wait(&mut self, path: &Path) {
        self.open(path);
        self.poll_opening_wait();
    }

    /// For tests: wait for a notebook being opened (e.g. by closing a tab) and take it over.
    #[cfg(test)]
    pub(crate) fn poll_opening_wait(&mut self) {
        if let Some(opening) = &mut self.opening
            && let Ok(result) = opening.rx.recv()
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = tx.send(result);
            opening.rx = rx;
        }
        self.poll_opening(&egui::Context::default());
    }

    /// Android: a tap on the home screen widget opens a notebook (ID) or creates a new one (`"NEW"`). At most every
    /// 250 ms one static JNI call, nothing that grows with the notebook (a frame is drawn on resume anyway).
    #[cfg(target_os = "android")]
    fn poll_widget_request(&mut self) {
        static LAST_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
        let now = now_ms();
        if now - LAST_MS.load(std::sync::atomic::Ordering::Relaxed) < 250 {
            return;
        }
        LAST_MS.store(now, std::sync::atomic::Ordering::Relaxed);
        let Some(request) = dialoge::take_open_request() else {
            return;
        };
        if request == "QUICK" {
            self.new_note_in(true, None, "");
        } else if request == "NEW" {
            self.new_note_in(false, None, "");
        } else if let Some(path) = self.lib.path_of_id(&request) {
            self.open(&path);
        } else {
            self.toast("Notizbuch nicht gefunden.");
        }
    }

    /// Take over the read notebook as soon as it is there. The previous notebook keeps saving in the background.
    fn poll_opening(&mut self, ctx: &egui::Context) {
        let Some(opening) = &self.opening else {
            return;
        };
        let result = match opening.rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Das Heft konnte nicht gelesen werden.".into())
            }
        };
        let path = opening.path.clone();
        self.opening = None;
        self.opening_in_ribbon = false;
        self.subject_switch_since = None;
        // Switching directly from one notebook to another (OneNote tabs, classic tabs): the left one keeps saving in
        // the background.
        if match &result {
            Ok(Opened::Notebook(f)) => !f.meta.pages.is_empty(),
            Ok(Opened::Note(_)) => true,
            Err(_) => false,
        } {
            self.retire_current();
        }
        self.pen_router.cancel();
        match result {
            Ok(Opened::Note(loaded)) => self.show_note(path, loaded),
            Ok(Opened::Notebook(f)) if !f.meta.pages.is_empty() => {
                let path = path.as_path();
                let archived = self.lib.is_archived_folder(&f.meta.folder);
                let mut ed = Editor::new(*f, Some(path.to_path_buf()));
                ed.restore_preferences(&self.cfg.settings);
                ed.restore_last_page();
                if archived {
                    ed.set_read_only(true);
                    self.toast("Archiviert · nur ansehen");
                }
                let refreshed = ed.refresh_linked_tables();
                if refreshed > 0 {
                    self.toast(format!(
                        "{refreshed} verknüpfte Tabelle(n) aus ihren Dateien aktualisiert."
                    ));
                }
                // Page and view of a notebook come back when returning to its tab, in both views.
                if let Some(view) = self.notebook_tabs.view(self.lib.data_dir(), path) {
                    ed.restore_notebook_view(view);
                } else {
                    // After a restart: zoom and scroll of this device, if the notebook opens on that page.
                    self.reading_views.restore(&mut ed);
                }
                self.notebook_tabs.remember(self.lib.data_dir(), &ed);
                if !self.cfg.settings.one_note_layout {
                    self.classic_tab_opened(path);
                }
                // "Zuletzt geöffnet" (recently opened) on this device (the new app does not write `opened` into the
                // notebook, see
                // `Library::mark_opened`).
                self.lib.mark_opened(&ed.file.meta.id);
                self.restore_alongside_pdf(&mut ed);
                self.editor = Some(ed);
            }
            Ok(_) => self.toast("Das Heft hat keine Seiten."),
            Err(e) => self.toast(format!("Öffnen fehlgeschlagen: {e}")),
        }
    }

    /// Finish saving left notebooks (in the background); release them afterwards.
    fn poll_retiring(&mut self, ctx: &egui::Context) {
        let mut errors = Vec::new();
        self.alongside_saving.retain(|path| {
            let Some(pdf) = self.alongside_pdfs.get_mut(path) else {
                return false;
            };
            if let Some(error) = pdf.poll_save(ctx) {
                errors.push(error);
                return false;
            }
            pdf.needs_save()
        });
        self.retiring.retain_mut(|ed| {
            if let Some(error) = ed.poll_background_save() {
                errors.push(error);
            }
            if ed.saving_in_background() {
                return true;
            }
            if ed.dirty {
                // If a save was already running at the switch: push the rest now.
                if let Err(error) = ed.save_in_background() {
                    errors.push(error);
                    return false;
                }
                return true;
            }
            false
        });
        if !self.retiring.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if let Some(error) = errors.pop() {
            self.toast(error);
        }
    }

    /// Queues notebooks (and the trash) for a partial sync in 5 seconds. Only with a OneDrive connection and
    /// "Automatisch abgleichen" (sync automatically) enabled. Every further change postpones the start by another 5
    /// seconds.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn queue_auto_sync(&mut self, ids: &[String], library: bool) {
        if !self.cfg.settings.auto_sync || !self.onedrive.is_connected() {
            return;
        }
        self.auto_sync.ids.extend(ids.iter().cloned());
        self.auto_sync.library |= library;
        self.auto_sync.at = Some(Instant::now() + std::time::Duration::from_secs(5));
    }

    /// Like [`Self::queue_auto_sync`], but as a full sync (folder renamed, moved or deleted).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn queue_full_sync(&mut self) {
        if !self.cfg.settings.auto_sync || !self.onedrive.is_connected() {
            return;
        }
        self.auto_sync.full = true;
        self.auto_sync.at = Some(Instant::now() + std::time::Duration::from_secs(5));
    }

    /// Starts the queued partial sync when the delay is over and no sync is running.
    #[cfg(not(target_arch = "wasm32"))]
    fn run_auto_sync(&mut self, ctx: &egui::Context) {
        let Some(at) = self.auto_sync.at else {
            return;
        };
        let now = Instant::now();
        if now < at {
            ctx.request_repaint_after(at - now);
            return;
        }
        let Some(data) = self.lib.data_dir().map(std::path::Path::to_path_buf) else {
            self.auto_sync = AutoSync::default();
            return;
        };
        let pdf = onedrive_host::PdfSync::from_settings(&self.cfg.settings);
        let ids = self.auto_sync.ids.clone();
        let library = self.auto_sync.library;
        let started = if self.auto_sync.full {
            self.onedrive.sync_now(ctx, data, pdf)
        } else {
            self.onedrive.sync_ids(ctx, data, pdf, ids, library)
        };
        if started {
            self.auto_sync = AutoSync::default();
        } else {
            // A sync is already running: try again in one second.
            let retry = std::time::Duration::from_secs(1);
            self.auto_sync.at = Some(now + retry);
            ctx.request_repaint_after(retry);
        }
    }

    fn set_notebook_trashed(&mut self, id: &str, trashed: bool) -> Result<(), String> {
        self.lib.set_trashed(id, trashed)?;
        if trashed {
            self.toast("Im Papierkorb. Dort lässt es sich wiederherstellen.");
        }
        // The trash of notes is not part of the OneDrive sync (`markdown_files`).
        if kritzel_core::markdown_files::is_note(id) {
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.queue_auto_sync(&[id.to_owned()], true);
        Ok(())
    }

    /// Full view on or off (OneNote view, F14): hides the header bar and ribbon and switches the window to full
    /// screen (also less latency, the frame can bypass the compositor). Leaving restores the earlier window state.
    fn set_full_view(&mut self, ctx: &egui::Context, on: bool) {
        match (on, self.full_view) {
            (true, None) => {
                let was = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                self.full_view = Some(was);
                if !was && !cfg!(target_os = "android") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                }
                self.toast("Vollansicht: Esc oder das Symbol oben rechts beendet sie.");
            }
            (false, Some(was)) => {
                self.full_view = None;
                if !was && !cfg!(target_os = "android") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
            _ => {}
        }
        if let Some(ed) = &mut self.editor {
            ed.full_view = self.full_view.is_some();
        }
    }

    fn close_editor(&mut self) {
        // A notebook still loading should not open after all after "Bibliothek" (library).
        self.opening = None;
        // Tablet: a new quick note is confirmed first when leaving (keep or discard).
        if cfg!(target_os = "android")
            && self.quick_leave.is_none()
            && let Some(ed) = &self.editor
            && self.fresh_quick.contains(&ed.file.meta.id)
            && ed.file.meta.folder == library::QUICK_FOLDER
        {
            self.quick_leave = Some(ed.file.meta.id.clone());
            return;
        }
        self.pen_router.cancel();
        if let Some(folder) = self.note_folder() {
            if self.cfg.settings.one_note_layout {
                self.lib.browse_folder(&folder);
            }
            self.retire_note();
        }
        if let Some(ed) = &mut self.editor {
            ed.release_pen_hold();
        }
        if let Some(mut ed) = self.editor.take() {
            if let Err(e) = ed.save() {
                self.toast(e);
                self.editor = Some(ed);
                return;
            }
            self.park_alongside_pdf(&mut ed);
            self.reading_views.remember(&ed, false);
            if self.cfg.settings.one_note_layout {
                self.notebook_tabs.remember(self.lib.data_dir(), &ed);
                self.lib.browse_folder(&ed.file.meta.folder);
            }
            // Leaving a notebook: sync only this notebook if it is not yet synced.
            #[cfg(not(target_arch = "wasm32"))]
            if self.lib.needs_sync(&ed.file.meta) {
                let id = ed.file.meta.id.clone();
                self.queue_auto_sync(&[id], false);
            }
            // Nextcloud storage location: upload the notebook just edited.
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.ablage_due = true;
            }
        }
        self.lib.scan();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn retire_location_editor(&mut self) {
        self.retire_note();
        if let Some(mut editor) = self.editor.take() {
            self.pen_router.cancel();
            editor.release_pen_hold();
            self.reading_views.remember(&editor, false);
            if self.cfg.settings.one_note_layout {
                self.notebook_tabs.remember(self.lib.data_dir(), &editor);
            }
            self.park_alongside_pdf(&mut editor);
        }
    }

    /// New notebook in the active storage location.
    fn new_note(&mut self, quick: bool, endless: Option<bool>) {
        // Create in the library's open folder (quick notes always go into their own folder).
        let folder = self.lib.current_folder().to_string();
        self.new_note_in(quick, endless, &folder);
    }

    /// Creates, opens or imports what was chosen in the menu "Neu", in `folder`. `tabs`: from the tab bar, the
    /// subject menu or the section navigation instead of the library.
    fn create(&mut self, ctx: &egui::Context, new: new_menu::New, folder: &str, tabs: bool) {
        use new_menu::New;
        // Dialogs and imports put their result into the open level of the library.
        if tabs
            && matches!(
                new,
                New::Template | New::OpenPdf | New::OpenMarkdown | New::Import(_)
            )
        {
            self.lib.browse_folder(folder);
        }
        match new {
            New::Default | New::Endless => {
                let endless = new == New::Endless || self.cfg.settings.new_notes_endless;
                // Tablet: the dialog first, like in the legacy Android app; endless notebook and desktop create
                // immediately.
                if cfg!(target_os = "android") && !endless && !tabs {
                    self.open_new_notebook_dialog();
                } else {
                    self.new_note_in(false, Some(endless), folder);
                }
            }
            New::Template => self.open_new_notebook_dialog(),
            New::Markdown => self.new_markdown(folder),
            New::Quick => self.new_note(true, None),
            New::OpenPdf => self.start_pdf_import(ctx),
            New::OpenMarkdown => self.pick_markdown(ctx),
            New::Import(kind) => self.start_other_import(kind, ctx),
            New::Folder => self.open_folder_dialog(folder, tabs),
        }
    }

    /// New notebook in folder `folder` of the active storage location (quick notes always in their folder).
    /// File path for a new notebook: in subject storage locations by title, otherwise `<id>.kritzel`.
    fn new_notebook_path(&self, data: &Path, meta: &DocMeta) -> PathBuf {
        if self.names_files_by_title() {
            data.join(notebook_tabs::free_notebook_name(data, &meta.title, None))
        } else {
            data.join(format!("{}.kritzel", meta.id))
        }
    }

    fn new_note_in(&mut self, quick: bool, endless: Option<bool>, folder: &str) {
        self.pen_router.cancel();
        let data = match self.cfg.prepare_data_directory() {
            Ok(directory) => directory,
            Err(error) => {
                self.toast(error);
                return;
            }
        };
        let id = self.fresh_notebook_id();
        let mut extra = serde_json::Map::new();
        extra.insert("version".into(), 1.into());
        if quick {
            extra.insert("quick".into(), now_ms().into());
        }
        let endless = !quick && endless.unwrap_or(self.cfg.settings.new_notes_endless);
        let meta = DocMeta {
            id: id.clone(),
            title: if quick {
                i18n::t("Schnelle Notiz").into()
            } else if endless {
                i18n::t("Endlosheft").into()
            } else {
                i18n::t("Neues Notizbuch").into()
            },
            folder: if quick {
                library::QUICK_FOLDER.into()
            } else {
                folder.into()
            },
            created: now_ms(),
            modified: now_ms(),
            sources: vec![],
            pages: vec![if quick {
                self.cfg.settings.quick_page(format!("{id}p1"))
            } else if endless {
                kritzel_core::endless::new_page(format!("{id}p1"))
            } else {
                PageRef {
                    id: format!("{id}p1"),
                    w: 595.0,
                    h: 842.0,
                    tpl: "LINED".into(),
                    endless: None,
                    extra: Default::default(),
                }
            }],
            extra,
        };
        let path = self.new_notebook_path(&data, &meta);
        let f = KritzelFile::new(meta);
        match host::save_notebook(&f, &path) {
            Ok(()) => {
                if quick {
                    self.fresh_quick.insert(id.clone());
                }
                self.lib.scan();
                self.open(&path);
            }
            Err(e) => self.toast(format!("Anlegen fehlgeschlagen: {e}")),
        }
    }

    /// Screen clip: a request from outside starts it, a finished clip goes into the open notebook (at the
    /// insertion mark) or, without a notebook, onto the clipboard. Kritzel comes back to the front.
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn poll_screen_clip(&mut self, ctx: &egui::Context) {
        // Not in tests that drive the whole app: they would take the request of the test in `screen_clip.rs` and
        // start the real screenshot tool.
        if !cfg!(test) && screen_clip::take_request() && !self.screen_clip.running() {
            // Started from another program: Kritzel is not in front, nothing to hide.
            if let Err(error) = self.screen_clip.start(ctx, false) {
                self.toast(error);
            }
        }
        let Some((result, hidden)) = self.screen_clip.poll(ctx, &self.cfg.settings) else {
            return;
        };
        if hidden {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        match result {
            Ok(screen_clip::Outcome::Image { png, scale }) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                match self.editor.as_mut() {
                    Some(ed) => match ed.insert_screen_clip(png, scale) {
                        Ok(()) => self.toast("Bildschirmausschnitt eingefügt."),
                        Err(error) => self.toast(error),
                    },
                    None => match image::load_from_memory(&png) {
                        Ok(image) => {
                            let rgba = image.to_rgba8();
                            ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            ));
                            self.toast(
                                "Ausschnitt in der Zwischenablage. Im Heft mit Strg+V einfügen.",
                            );
                        }
                        Err(error) => self.toast(format!("Ausschnitt unlesbar: {error}")),
                    },
                }
            }
            Ok(screen_clip::Outcome::OnClipboard) => {
                self.toast("Ausschnitt ziehen; danach im Heft mit Strg+V einfügen.")
            }
            Err(error) => self.toast(error),
        }
    }

    fn poll_split_pdf(&mut self) {
        let Some(ed) = &mut self.editor else { return };
        let Some(result) = ed.poll_split_pdf() else {
            return;
        };
        let imported = result.and_then(|picked| {
            let Some(picked) = picked else {
                return Ok(false);
            };
            // With a path (desktop) open directly, without a copy; in the browser take it over as a notebook.
            if let Some(path) = picked.path.clone() {
                ed.open_split_pdf_direct(path, picked.bytes)?;
                return Ok(false);
            }
            let data = self.cfg.prepare_data_directory()?;
            ed.open_split_pdf(&data, picked)?;
            Ok(true)
        });
        match imported {
            Ok(true) => {
                self.lib.scan();
                ed.update_split_candidates(self.lib.split_candidates(&ed.file.meta.id));
            }
            Ok(false) => {}
            Err(error) => self.toast(format!("PDF konnte nicht geöffnet werden: {error}")),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn pick_root(&mut self, ctx: &egui::Context) {
        if self.root_dialog.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let picked = crate::dialoge::pick_folder("Kritzel-Ordner wählen (enthält _data)");
            let _ = tx.send(picked);
            ctx.request_repaint();
        });
        self.root_dialog = Some(rx);
    }

    /// In the browser: connect the Kritzel folder via the Edge/Chrome folder picker (see `web.rs`).
    #[cfg(target_arch = "wasm32")]
    fn pick_root(&mut self, _ctx: &egui::Context) {
        crate::web::pick_folder();
    }

    /// Takes over the result of a finished folder dialog.
    fn poll_root_dialog(&mut self) {
        let Some(rx) = &self.root_dialog else { return };
        let picked = match rx.try_recv() {
            Ok(p) => p,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        self.root_dialog = None;
        let Some(p) = picked else { return };
        let root = if p.file_name().is_some_and(|n| n == "_data") {
            p.parent().map(Path::to_path_buf).unwrap_or(p)
        } else {
            p
        };
        let data = root.join("_data");
        #[cfg(not(target_arch = "wasm32"))]
        let switching =
            self.cfg.locations.active.is_some() || self.cfg.root.as_ref() != Some(&root);
        #[cfg(not(target_arch = "wasm32"))]
        if switching && let Err(error) = self.save_documents() {
            self.toast(error);
            return;
        }
        if !data.is_dir() {
            // A newly chosen folder gets its data folder so notebooks can be created.
            match crate::host::fs::create_dir_all(&data) {
                Ok(()) => self.toast("Ordner „_data“ wurde angelegt."),
                Err(e) => {
                    self.toast(format!("„_data“ konnte nicht angelegt werden: {e}"));
                    return;
                }
            }
        }
        let previous_root = self.cfg.root.replace(root);
        let previous_location = self.cfg.locations.active.take();
        if let Err(e) = self.cfg.save() {
            self.cfg.root = previous_root;
            self.cfg.locations.active = previous_location;
            self.toast(e);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if switching {
            self.retire_location_editor();
        }
        self.refresh_library_location();
    }
}

/// Put copied content (`OutputCommand::CopyText`) into the Android clipboard at the end of the frame.
#[cfg(target_os = "android")]
mod android_clipboard {
    pub(super) struct CopyOut(pub(super) eframe::egui::Context);

    impl Drop for CopyOut {
        fn drop(&mut self) {
            let texts: Vec<String> = self.0.output(|o| {
                o.commands
                    .iter()
                    .filter_map(|c| match c {
                        eframe::egui::OutputCommand::CopyText(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect()
            });
            // Several copies in one frame: only the last counts.
            if let Some(text) = texts.last() {
                crate::dialoge::clipboard_set(text);
            }
        }
    }
}

/// After PDF export: open and, new Android app only, pass on via the share menu (replaces opening).
#[cfg(not(target_arch = "wasm32"))]
fn after_export(ctx: &egui::Context, path: &std::path::Path, open_after: bool, share_after: bool) {
    #[cfg(target_os = "android")]
    if share_after {
        let _ = crate::dialoge::share_saved(path);
        return;
    }
    #[cfg(not(target_os = "android"))]
    let _ = share_after;
    if open_after {
        let _ = crate::host::open_path(ctx, path);
    }
}

/// Lab: hide the mouse pointer in the window so KWin needs no cursor plane (tearing experiment).
#[cfg(all(target_os = "linux", feature = "ink-lab"))]
fn lab_hide_cursor() -> bool {
    static HIDE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HIDE.get_or_init(|| std::env::var("KRITZEL_INK_LAB_HIDE_CURSOR").as_deref() == Ok("1"))
}

#[cfg(all(target_os = "linux", feature = "ink-lab"))]
struct LabHideCursor(egui::Context);

#[cfg(all(target_os = "linux", feature = "ink-lab"))]
impl Drop for LabHideCursor {
    fn drop(&mut self) {
        self.0.set_cursor_icon(egui::CursorIcon::None);
    }
}

/// Android: umlauts and other characters without a key of their own from the on-screen keyboard. winit only sees that
/// such an event happened; the Java activity receives the text a moment later, so it is fetched over the next frames.
#[cfg(target_os = "android")]
mod android_typed_text {
    use eframe::egui;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// How long the text is awaited after the last such event. Outside of this nothing runs (no JNI call, no repaint).
    const WAIT: Duration = Duration::from_millis(300);
    static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

    pub fn feed(ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Ok(mut until) = UNTIL.lock() else {
            return;
        };
        if winit::platform::android::take_typed_text_pending() {
            *until = Some(Instant::now() + WAIT);
        }
        let Some(end) = *until else {
            return;
        };
        if let Some(mut text) = crate::dialoge::take_typed_text() {
            text.retain(|c| !c.is_control());
            if !text.is_empty() {
                raw.events.push(egui::Event::Text(text));
                ctx.request_repaint();
            }
        }
        // Keep waiting until the end: a second event may still be on its way.
        if Instant::now() < end {
            ctx.request_repaint_after(Duration::from_millis(10));
        } else {
            *until = None;
        }
    }
}

/// Tablet: a finger leaves no pointer behind. Without this egui keeps the place of the last touch as a hovering
/// mouse, and the widget there shows its tooltip over the tools (GitHub #2: a popup covering the eraser).
pub(crate) fn forget_lifted_fingers(
    touches: &mut std::collections::HashSet<u64>,
    raw: &mut egui::RawInput,
) {
    let mut lifted = false;
    for event in &raw.events {
        if let egui::Event::Touch { id, phase, .. } = event {
            match phase {
                egui::TouchPhase::Start | egui::TouchPhase::Move => {
                    touches.insert(id.0);
                }
                egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                    lifted |= touches.remove(&id.0);
                }
            }
        }
    }
    if lifted && touches.is_empty() {
        raw.events.push(egui::Event::PointerGone);
    }
}

impl eframe::App for App {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(target_os = "ios")]
        ios::update_safe_area(raw, ctx.zoom_factor());
        #[cfg(target_os = "ios")]
        self.pencil_pointer
            .promote(raw, ctx.input(|i| i.pointer.any_down()));
        // New Android app: "Einfügen" (paste) next to a text field stores the text; here it becomes the paste event
        // that the focused field handles like Ctrl+V (the on-screen keyboard does not deliver it).
        #[cfg(target_os = "android")]
        if let Some(text) =
            ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::unique(material::PASTE_PENDING)))
        {
            eprintln!(
                "Kritzel: Einfüge-Ereignis mit {} Zeichen",
                text.chars().count()
            );
            raw.events.push(egui::Event::Paste(text));
        }
        #[cfg(target_os = "android")]
        android_typed_text::feed(ctx, raw);
        self.pen.prepare_raw(ctx, raw);
        if cfg!(target_os = "android") {
            forget_lifted_fingers(&mut self.touches, raw);
        }
        #[cfg(target_os = "android")]
        if winit::platform::android::take_back_pressed() {
            self.on_back(ctx, raw);
        }
        // Touchpad zoom under Wayland (winit has no pinch gestures there).
        #[cfg(target_os = "linux")]
        if let Some(factor) = native_gestures_linux::take_pinch() {
            raw.events.push(egui::Event::Zoom(factor));
        }
        // Keys assigned to pen actions stay letters while writing a note.
        if self.note.is_some() && !self.settings_open {
            return;
        }
        let bindings = kritzel_core::pen_shortcuts::SignalRouter::bindings(&self.cfg.settings);
        let mut suppress_text = false;
        raw.events.retain(|event| {
            if let egui::Event::Key {
                key,
                pressed,
                repeat,
                ..
            } = event
            {
                if *key == egui::Key::Escape {
                    return true;
                }
                let signal = format!("KEY:DESKTOP:{key:?}");
                if self.settings_open && self.learn_pen
                    || bindings
                        .iter()
                        .any(|b| b.signal.split('>').any(|s| s == signal))
                {
                    if !repeat {
                        self.pen.signals.push((signal, *pressed));
                    }
                    suppress_text |= *pressed;
                    return false;
                }
            }
            true
        });
        if suppress_text {
            raw.events.retain(|e| !matches!(e, egui::Event::Text(_)));
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(target_os = "ios")]
        let mut content_ui = ios::content_ui(ui);
        #[cfg(target_os = "ios")]
        let ui = &mut content_ui;
        #[cfg(target_arch = "wasm32")]
        let _ = &frame;
        let start = Instant::now();
        let ctx = ui.ctx().clone();
        // New Android app: egui does not pass copied content to the system. At the end of the frame (also on early
        // return) put everything this frame copied into the Android clipboard.
        #[cfg(target_os = "android")]
        let _copy_out = android_clipboard::CopyOut(ctx.clone());
        #[cfg(all(target_os = "linux", feature = "ink-lab"))]
        let _hide_cursor = lab_hide_cursor().then(|| LabHideCursor(ctx.clone()));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(qa) = &mut self.qa_screenshot {
            qa.tick(&ctx);
        }
        let th = self.theme(&ctx);
        if self.setup.is_some() {
            let theme = (ctx.theme(), th.style, th.dark);
            if self.applied_theme != Some(theme) {
                th.apply(&ctx);
                self.applied_theme = Some(theme);
            }
            #[cfg(not(target_arch = "wasm32"))]
            self.autosave(&ctx, false);
            self.setup_ui(&ctx, &th);
            #[cfg(target_arch = "wasm32")]
            crate::web::end_frame(self);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            // Once per session: permanently delete notebooks that have been in the trash for more than 30 days (also
            // without OneDrive).
            if !self.trash_checked
                && let Some(data) = self.lib.data_dir().map(std::path::Path::to_path_buf)
            {
                self.trash_checked = true;
                if onedrive_host::expire_trash_locally(&data) + self.lib.expire_notes() > 0 {
                    self.lib.scan();
                }
            }
            self.run_auto_sync(&ctx);
            // Sync once at startup (like the legacy Android app "on opening the app") when connected and enabled.
            if !self.startup_sync_done
                && self.cfg.settings.auto_sync
                && self.onedrive.is_connected()
                && let Some(data) = self.lib.data_dir().map(std::path::Path::to_path_buf)
            {
                self.startup_sync_done = true;
                let pdf = onedrive_host::PdfSync::from_settings(&self.cfg.settings);
                self.onedrive.sync_now(&ctx, data, pdf);
            }
            // Folder palette (setting `folderPalette`): only a comparison per frame, rebuilt on a change.
            self.lib.sync_folder_palette(&self.cfg.settings);
            let state = self.onedrive.state();
            self.lib.set_cloud(state);
            self.lib.set_cloud_name(self.onedrive.provider_name());
            self.lib.set_cloud_offline(self.onedrive.offline());
            let sync = self.onedrive.sync_state();
            self.lib.set_sync(sync);
            let data = self.lib.data_dir().map(std::path::Path::to_path_buf);
            let mut client = self.cfg.settings.one_drive_client_id.clone();
            let pdf = onedrive_host::PdfSync::from_settings(&self.cfg.settings);
            // Sync rests while a notebook is open and does not touch it.
            self.onedrive
                .set_open_doc(self.editor.as_ref().map(|ed| ed.file.meta.id.as_str()));
            self.ablage.set_editing(match &self.note {
                Some(note) => Some(&note.path),
                None => self.editor.as_ref().and_then(|ed| ed.path.as_deref()),
            });
            if std::mem::take(&mut self.ablage_due) {
                #[cfg(not(target_os = "android"))]
                {
                    self.git_due = true;
                }
                self.start_ablage_sync(&ctx);
            }
            self.poll_ablage_sync();
            #[cfg(not(target_os = "android"))]
            self.git_sync_step(&ctx);
            let sync_status = self.onedrive.status().or(self.ablage.status());
            self.lib.set_sync_status(sync_status);
            // Notebook opened while sync is running: say briefly that it is paused (otherwise one wonders).
            let paused = sync_status.is_some_and(|s| s.2);
            if paused && !self.sync_was_paused {
                self.toast("Abgleich pausiert, solange das Heft offen ist.");
                self.sync_paused_at = Some(std::time::Instant::now());
            }
            self.sync_was_paused = paused;
            // Show "paused" only briefly (bug list 11-11): afterwards the display disappears by itself.
            const PAUSED_PILL_SECS: f32 = 4.0;
            let pill_hidden = paused
                && self
                    .sync_paused_at
                    .is_some_and(|t| t.elapsed().as_secs_f32() >= PAUSED_PILL_SECS);
            if paused
                && !pill_hidden
                && let Some(t) = self.sync_paused_at
            {
                // Repaint once to hide it, no continuous loop.
                ctx.request_repaint_after(std::time::Duration::from_secs_f32(
                    (PAUSED_PILL_SECS - t.elapsed().as_secs_f32()).max(0.05),
                ));
            }
            // The editor has no library header bar: small display at the bottom right.
            if self.document_open()
                && !pill_hidden
                && let Some((done, total, paused)) = sync_status
            {
                let label = if paused {
                    "Abgleich pausiert".to_owned()
                } else if total == 0 {
                    "Abgleich …".to_owned()
                } else {
                    format!("Abgleich {}/{}", (done + 1).min(total), total)
                };
                egui::Area::new(egui::Id::unique("sync_pill"))
                    .order(egui::Order::Foreground)
                    .anchor(Align2::RIGHT_BOTTOM, vec2(-14.0, -14.0))
                    .interactable(false)
                    .show(&ctx, |ui| {
                        egui::Frame::new()
                            .fill(th.surface.gamma_multiply(0.92))
                            .stroke(egui::Stroke::new(1.0, th.line))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(egui::Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(crate::i18n::tx(&label))
                                        .font(theme::font(12.0, theme::W::Medium))
                                        .color(if paused {
                                            Color32::from_rgb(0xE0, 0x8A, 0x00)
                                        } else {
                                            th.muted
                                        }),
                                );
                            });
                    });
            }
            let updates = self
                .onedrive
                .ui(&ctx, &th, &mut self.icons, &mut client, data, pdf);
            for path in &updates.files {
                self.lib.add_file(path);
            }
            if updates.rescan {
                self.lib.scan();
            }
            if let Some(at) = updates.backup_at {
                self.cfg.settings.last_cloud_backup = at;
                let _ = self.cfg.save();
            }
            if updates.save_client_id {
                self.cfg.settings.one_drive_client_id = client;
                let _ = self.cfg.save();
            }
            if let Some(text) = updates.toast {
                self.toast(text);
            }
        }
        let theme = (ctx.theme(), th.style, th.dark);
        if self.applied_theme != Some(theme) {
            th.apply(&ctx);
            self.applied_theme = Some(theme);
        }
        #[cfg(target_arch = "wasm32")]
        let mut browser_body = {
            let rect = ui.max_rect();
            let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 36.));
            ui.painter()
                .rect_filled(bar, CornerRadius::ZERO, th.surface);
            let mut toolbar = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("browser_files")
                    .max_rect(bar),
            );
            toolbar.horizontal(|ui| {
                ui.label(crate::i18n::t("Kritzel · Rust-Webvorschau"));
                let (supported, stored, pending, busy) = crate::web::folder_status();
                let mounted = crate::host::fs::mounted_name();
                if supported {
                    if ui
                        .add_enabled(!busy, egui::Button::new(crate::i18n::t("Ordner wählen …")))
                        .on_hover_text(crate::i18n::t(
                            "Kritzel-Ordner mit _data verbinden, wie am Desktop",
                        ))
                        .clicked()
                    {
                        crate::web::pick_folder();
                    }
                    if let Some(name) = stored.filter(|n| mounted.as_ref() != Some(n)) {
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(crate::i18n::trs(format!(
                                    "„{name}“ wieder verbinden"
                                ))),
                            )
                            .clicked()
                        {
                            crate::web::reconnect_folder();
                        }
                    }
                }
                if ui.button(crate::i18n::t("Heft öffnen …")).clicked() {
                    crate::web::open_dialog();
                }
                if ui.button(crate::i18n::t("Heft exportieren")).clicked() {
                    crate::web::export_notebook();
                }
                let status = match (&mounted, busy) {
                    (_, true) => "Ordner wird eingelesen …".to_string(),
                    (Some(name), _) if pending > 0 => format!("Ordner „{name}“ · speichert …"),
                    (Some(name), _) => format!("Ordner „{name}“"),
                    (None, _) if supported => {
                        "Lokal im Browser · Ordner wählen für Dateien auf dem Gerät".into()
                    }
                    (None, _) => "Lokal im Browser · Ordner nur mit Edge oder Chrome".into(),
                };
                ui.label(crate::i18n::tx(&status));
            });
            ui.new_child(egui::UiBuilder::new().id_salt("browser_body").max_rect(
                Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max),
            ))
        };
        #[cfg(target_arch = "wasm32")]
        let ui = &mut browser_body;
        self.poll_root_dialog();
        if self.lib.poll_scan(&ctx) && self.pending_subject_open {
            self.pending_subject_open = false;
            if !self.try_open_recent_in_location() {
                self.opening_in_ribbon = false;
                self.subject_switch_since = None;
            }
        }
        self.poll_opening(&ctx);
        #[cfg(target_os = "android")]
        self.poll_widget_request();
        self.poll_retiring(&ctx);
        self.poll_notes(&ctx);
        self.poll_markdown_pick();
        self.markdown_drops(&ctx);
        self.poll_pdf_import(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_archive_export();
        #[cfg(target_arch = "wasm32")]
        crate::web::handle_requests(self);
        self.poll_split_pdf();
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        self.poll_screen_clip(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        let t_poll = Instant::now();
        let pen = self.pen.poll(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        native_latency::set_ink_active(pen.near);
        #[cfg(any(windows, target_os = "linux"))]
        native_wet::begin_frame(if self.settings_open {
            None
        } else {
            self.pen.overlay_scope()
        });
        #[cfg(windows)]
        {
            // Up to the previous frame the UI drew everything itself.
            ink_trail::confirm(self.confirmed_ink_seq);
            ink_trail::begin_frame();
            self.confirmed_ink_seq = self
                .pen
                .direct_last
                .map_or(self.confirmed_ink_seq, |reading| reading.seq);
        }
        if let Some(ed) = &mut self.editor {
            ed.sync_favorites(&self.cfg.settings);
        }
        self.handle_pen_signals(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        let poll_ms = t_poll.elapsed().as_secs_f32() * 1000.0;
        #[cfg(not(target_arch = "wasm32"))]
        let mut ed_ms = 0.0f32;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F12)) {
            self.show_stats = !self.show_stats;
            self.cfg.settings.show_perf = self.show_stats;
            if let Err(e) = self.cfg.save() {
                self.toast(e);
            }
        }
        // F11: fullscreen. Here the frame can bypass the compositor, which saves most of the latency.
        #[cfg(not(target_arch = "wasm32"))]
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
        }
        // F7/F8: change the pen's prediction time in 10 ms steps (0 = off) until the tip lies under the pen.
        for (key, delta) in [(egui::Key::F7, -10i32), (egui::Key::F8, 10)] {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                use std::sync::atomic::Ordering::Relaxed;
                let v = (editor::PREDICT_MS.load(Relaxed) as i32 + delta).clamp(0, 80) as u32;
                editor::PREDICT_MS.store(v, Relaxed);
                // The setting follows the keys so it applies after a restart.
                self.cfg.settings.pen_prediction = Some(v > 0);
                if v > 0 {
                    self.cfg.settings.pen_prediction_ms = v.max(10);
                }
                if let Err(error) = self.cfg.save() {
                    self.toast(error);
                }
                self.toast(format!(
                    "Adaptive Vorhersage bis {v} ms (F7 weniger, F8 mehr)"
                ));
            }
        }

        let mut back = false;
        let mut preferences_changed = false;
        let custom_bar = title_bar::shown(&ctx, &self.cfg.settings);
        // Only suppress edge resizing while actively mid-stroke on the canvas, so mouse, touch,
        // AND stylus can all resize the window from its edges/corners on Wayland/Linux.
        let writing = self.editor.as_ref().is_some_and(Editor::drawing);
        let resize_edge = if custom_bar {
            title_bar::begin_resize_edges(&ctx, writing)
        } else {
            title_bar::clear_resize_edges();
            false
        };
        title_bar::begin_frame();
        if self.note.is_some() && self.full_view.is_some() {
            // A note has no full view with its own way out.
            self.set_full_view(&ctx, false);
        }
        let mut tabbed_body;
        let ui = if self.cfg.settings.one_note_layout
            && (self.document_open() || self.ribbon_transitioning())
            && self.full_view.is_none()
        {
            tabbed_body = self.notebook_tabs_ui(ui, &th);
            &mut tabbed_body
        } else if self.library_is_title_bar(&ctx) {
            // The library draws its header into the title bar.
            ui
        } else if title_bar::shown(&ctx, &self.cfg.settings) || self.classic_tab_row(&ctx) {
            // Own window frame: library and classic view get the title bar with logo and window buttons too; the
            // classic view shows its tabs there. With the system frame the classic tabs get their own row.
            let frame = title_bar::shown(&ctx, &self.cfg.settings);
            let classic = !self.cfg.settings.one_note_layout;
            let mut tab_action = None;
            let tab_theme = th;
            let (body, action) = title_bar::plain_bar(
                ui,
                &tab_theme,
                notebook_tabs::HEAD_HEIGHT,
                frame,
                |row, rect| {
                    if classic {
                        tab_action = self.classic_tab_strip(row, rect, &tab_theme);
                    } else if frame {
                        title_bar::add_caption_rect(rect);
                    }
                },
            );
            tabbed_body = body;
            if action == Some(title_bar::BarAction::Home) {
                self.go_home();
            }
            if let Some(tab_action) =
                tab_action.filter(|_| !self.editor.as_ref().is_some_and(Editor::drawing))
            {
                self.apply_classic_tab_action(&ctx, tab_action);
            }
            &mut tabbed_body
        } else {
            ui
        };
        if self.settings_open || self.location_dialog_open() {
            ui.disable();
        }
        let navigation_was_modal = self.navigation.modal_open();
        let history_in_head = self.uses_notebook_navigation();
        if let Some(ed) = &mut self.editor {
            ed.history_in_head = history_in_head;
        }
        let mut navigation_body;
        let ui = if self.uses_notebook_navigation() && self.navigation.is_expanded() {
            navigation_body = self.notebook_navigation_ui(ui, &th);
            &mut navigation_body
        } else {
            if let Some(ed) = &mut self.editor {
                ed.navigation_pages = false;
            }
            self.navigation.dismiss_modal();
            ui
        };
        let navigation_modal = navigation_was_modal || self.navigation.modal_open();
        let exporting = self.exporting();
        let mut full_view_request = None;
        // "Verlauf" in the notebook: only for notebooks in the Git repository of the storage location.
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        let git_tracked = match (
            self.git_root(),
            self.editor.as_ref().and_then(|ed| ed.path.as_ref()),
        ) {
            (Some(root), Some(path)) => path.starts_with(&root),
            _ => false,
        };
        #[cfg(any(target_arch = "wasm32", target_os = "android"))]
        let git_tracked = false;
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        let versions_open = self.versions.is_some();
        #[cfg(any(target_arch = "wasm32", target_os = "android"))]
        let versions_open = false;
        if versions_open {
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            self.versions_ui(ui, &th, &pen);
        } else if let Some(ed) = self.editor.as_mut() {
            ed.smoothing = self.cfg.settings.smoothing_level();
            // "Daneben öffnen" follows the home view: cards with folders or one list (user wish 2026-12-15). The
            // folder colors are fetched once per opening, not every frame.
            ed.set_split_cards(
                !self.cfg.settings.library_list(),
                self.cfg.settings.library_preview == "format",
            );
            if ed.split_wants_folder_colors() {
                ed.set_split_folder_colors(self.lib.folder_colors());
            }
            ed.stylus_only = self.cfg.settings.stylus_only;
            ed.finger_undo = self.cfg.settings.finger_undo;
            ed.finger_clipboard = self.cfg.settings.finger_clipboard;
            ed.scroll_pages = self.cfg.settings.page_view == "scroll";
            ed.endless_canvas_mode = self.cfg.settings.endless_canvas_mode;
            ed.shape_recognition = self.cfg.settings.shape_recognition;
            // Compared first: this runs every frame and should not clone the setting each time.
            ed.shape_sketch = self.cfg.settings.shape_sketch;
            if ed.shape_colors != self.cfg.settings.shape_colors {
                ed.shape_colors.clone_from(&self.cfg.settings.shape_colors);
            }
            ed.chart_suggestions = self.cfg.settings.chart_suggestions;
            ed.angle_suggestions = self.cfg.settings.angle_suggestions;
            ed.chart_formulas = self.cfg.settings.chart_formulas;
            if let Some(print) = ed.take_chart_print() {
                self.cfg.settings.chart_print = print;
                let _ = self.cfg.save();
            }
            ed.chart_print = self.cfg.settings.chart_print;
            ed.scribble_erase = self.cfg.settings.scribble_erase;
            ed.scribble_erase_turns = self.cfg.settings.scribble_erase_turns;
            ed.math_mode = self.cfg.settings.math_mode;
            ed.sync_templates(&self.cfg.settings.math_templates);
            ed.schematic_mode = self.cfg.settings.schematic_mode;
            // Top tool row (classic view): the tool row takes the top, so the selection bar sits at the selection.
            let goodnotes = self.cfg.settings.goodnotes_style && !self.cfg.settings.one_note_layout;
            if goodnotes && !ed.goodnotes {
                ed.apply_tool_bar();
                ed.sync_eraser_from_bar();
            }
            ed.goodnotes = goodnotes;
            ed.selection_bar_top = self.cfg.settings.selection_bar_top && !goodnotes;
            ed.lasso_mode =
                kritzel_core::selection::LassoMode::parse(&self.cfg.settings.lasso_mode);
            ed.sync_glyphs(&self.cfg.settings.glyph_json);
            ed.sync_color_names(&self.cfg.settings.comment_color_names);
            if let Some(names) = ed.take_color_names() {
                self.cfg.settings.comment_color_names = names;
                let _ = self.cfg.save();
            }
            if let Some(json) = ed.take_saved_glyphs() {
                self.cfg.settings.glyph_json = json;
                let _ = self.cfg.save();
            }
            ed.one_note_layout = self.cfg.settings.one_note_layout;
            ed.full_view = self.full_view.is_some();
            ed.ribbon = self.ribbon;
            ed.tab_color = ed
                .path
                .is_some()
                .then(|| notebook_tabs::notebook_color(&ed.file.meta));
            ed.comment_preferences(
                self.cfg.settings.show_comments,
                self.cfg.settings.comment_color,
            );
            ed.comment_margin(self.cfg.settings.comment_margin);
            ed.lock_badge = self.cfg.settings.lock_badge;
            ed.study_preferences(
                self.cfg.settings.last_cover_color,
                self.cfg.settings.cover_style,
            );
            ed.eraser_speed_grow = self.cfg.settings.eraser_speed_grow;
            ed.eraser_erases_text = self.cfg.settings.eraser_erases_text;
            ed.snap_enabled = self.cfg.settings.snap_enabled;
            // Own header bar only when switched on (setting "Eigene Kopfzeile"); otherwise the standard bar.
            if self.cfg.settings.custom_header() {
                ed.toolbar_more.clone_from(&self.cfg.settings.toolbar_more);
                ed.toolbar_order
                    .clone_from(&self.cfg.settings.toolbar_order);
            } else {
                ed.toolbar_more.clear();
                ed.toolbar_order.clear();
            }
            ed.snap_radius = self.cfg.settings.snap_radius;
            ed.snap_grid = self.cfg.settings.snap_grid;
            ed.snap_line_grid = self.cfg.settings.snap_line_grid;
            ed.snap_angle = self.cfg.settings.snap_angle;
            ed.snap_objects = self.cfg.settings.snap_objects;
            ed.snap_resize = self.cfg.settings.snap_resize;
            ed.snap_guides = self.cfg.settings.snap_guides;
            ed.hold_delay = self.cfg.settings.hold_delay;
            ed.pen_wheel = self.cfg.settings.pen_wheel;
            ed.pen_wheel_delay = self.cfg.settings.pen_wheel_delay;
            ed.double_tip = self.cfg.settings.double_tip_toggle;
            ed.hover_marker = self.cfg.settings.hover_marker;
            ed.hover_dot = self.cfg.settings.hover_dot;
            ed.hover_style = editor::HoverStyle::from_setting(&self.cfg.settings.hover_style);
            ed.hover_opacity = self.cfg.settings.hover_opacity;
            ed.hold_animation = self.cfg.settings.hold_animation;
            ed.show_icon_labels = self.cfg.settings.show_icon_labels;
            ed.ribbon_draw_tools = self.cfg.settings.ribbon_draw_tools;
            ed.git_tracked = git_tracked;
            ed.git_incoming = ed
                .path
                .as_deref()
                .is_some_and(|p| self.lib.has_git_incoming(p));
            kritzel_core::ink_style::set_level(kritzel_core::ink_style::StyleLevel::from_setting(
                &self.cfg.settings.ink_style,
            ));
            kritzel_core::ink_style::set_end_dot(self.cfg.settings.ink_end_dot);
            ed.text_font = self.cfg.settings.text_font();
            ed.triple_tip = self.cfg.settings.triple_tip_next_pen;
            ed.tap_action.clone_from(&self.cfg.settings.tap_action);
            ed.clip_stays = self.cfg.settings.clip_stays;
            ed.pdf_read_only = self.cfg.settings.pdf_read_only;
            ed.set_split_view_defaults(self.cfg.settings.split_view);
            ed.mouse_selects_pdf_text = self.cfg.settings.mouse_selects_pdf_text;
            // Eraser filter (the tool row's eraser menu writes back through `store_preferences`).
            ed.erase_filter = kritzel_core::eraser::EraseFilter {
                pens: self.cfg.settings.eraser_erases_pens,
                pencil: self.cfg.settings.eraser_erases_pencil,
                marker: self.cfg.settings.eraser_erases_marker,
                text: self.cfg.settings.eraser_erases_text,
            };
            ed.eraser_erases_tape = self.cfg.settings.eraser_erases_tape;
            ed.lasso_rect = self.cfg.settings.lasso_rect;
            ed.show_favs = self.cfg.settings.show_favorites;
            ed.set_fav_side(self.cfg.settings.favorites_side);
            ed.sync_page_bar(self.cfg.settings.show_page_bar);
            ed.select_filter = kritzel_core::selection::SelectFilter {
                handwriting: self.cfg.settings.select_handwriting,
                marker: self.cfg.settings.select_marker,
                shapes: self.cfg.settings.select_shapes,
                text: self.cfg.settings.select_text,
                images: self.cfg.settings.select_images,
                other: self.cfg.settings.select_other,
            };
            ed.select_tape = self.cfg.settings.select_tape;
            ed.laser_line = self.cfg.settings.laser_line;
            ed.laser_color = self.cfg.settings.laser_color;
            ed.row_modern = self.cfg.settings.tool_row_modern;
            ed.eraser_auto_deselect = self.cfg.settings.eraser_auto_deselect;
            // Raw pen input bypasses egui: block it while a dialog is open, while another notebook is loading,
            // or while a mouse/touch press on the custom frame's resize edge is active.
            ed.input_blocked = self.settings_open
                || navigation_modal
                || self.opening.is_some()
                || self.onenote_import.is_some()
                || (resize_edge
                    && ctx.input(|i| i.pointer.primary_pressed() || i.pointer.primary_down()));
            if !self.settings_open && !navigation_modal {
                ed.shortcuts(&ctx);
            }
            #[cfg(not(target_arch = "wasm32"))]
            let t_ed = Instant::now();
            ed.pending_hover.append(&mut self.pen.hover);
            let editor_rect = ui.max_rect();
            let act = ed.ui(ui, &th, &mut self.icons, &pen, &self.pen);
            if let Some(opening) = &self.opening {
                loading_overlay(ui, &th, editor_rect, opening);
            }
            self.ribbon = ed.ribbon;
            let preference_result = ed.store_preferences(&mut self.cfg.settings);
            #[cfg(not(target_arch = "wasm32"))]
            {
                ed_ms = t_ed.elapsed().as_secs_f32() * 1000.0;
            }
            let mut msg = None;
            // Pen looks export from the sets menu: the file dialog starts after the editor section.
            let mut pen_looks_export: Option<String> = None;
            let mut open_note: Option<PathBuf> = None;
            let mut open_history: Option<(PathBuf, KritzelFile)> = None;
            let mut open_incoming: Option<PathBuf> = None;
            match preference_result {
                Ok(changed) => preferences_changed = changed,
                Err(error) => msg = Some(error),
            }
            match act {
                Some(EdAction::Back) => back = true,
                Some(EdAction::Settings) => self.settings_open = true,
                Some(EdAction::EditPalette) => {
                    // Straight to "Farben" (index in `settings_ui::SECTIONS`).
                    self.settings_section = 4;
                    self.settings_open = true;
                }
                Some(EdAction::Split) => {
                    let docs = self.lib.split_candidates(&ed.file.meta.id);
                    let (root, label, data) = split_places(&self.cfg);
                    ed.split_places(root, label, data);
                    if let Err(e) = ed.toggle_split(docs) {
                        msg = Some(e);
                    }
                }
                Some(EdAction::SplitPdf) => {
                    let docs = self.lib.split_candidates(&ed.file.meta.id);
                    let (root, label, data) = split_places(&self.cfg);
                    let browse_now = root.is_none();
                    ed.split_places(root, label, data);
                    if let Err(e) = ed.show_split_files(docs) {
                        msg = Some(e);
                    } else if browse_now {
                        // Without a subject folder (e.g. in the browser) go straight to the file picker.
                        ed.pick_split_pdf(&ctx, None);
                    }
                }
                Some(EdAction::SplitBrowse) => {
                    let directory = self.cfg.source_directory().ok().flatten();
                    ed.pick_split_pdf(&ctx, directory);
                }
                Some(EdAction::SplitPdfImport(path)) => {
                    let imported = crate::host::read_linked(&path).and_then(|bytes| {
                        let data = self.cfg.prepare_data_directory()?;
                        let name = path
                            .file_name()
                            .map_or_else(|| "PDF".into(), |n| n.to_string_lossy().into_owned());
                        let title = path
                            .file_stem()
                            .map_or_else(|| "PDF".into(), |n| n.to_string_lossy().into_owned());
                        ed.set_split_import_name(
                            notebook_tabs::names_files_by_title(&self.cfg)
                                .then(|| notebook_tabs::free_notebook_name(&data, &title, None)),
                        );
                        ed.open_split_pdf(
                            &data,
                            crate::host::PickedFile {
                                name,
                                bytes,
                                path: Some(path.clone()),
                            },
                        )
                    });
                    match imported {
                        Ok(()) => {
                            self.lib.scan();
                            ed.update_split_candidates(self.lib.split_candidates(&ed.file.meta.id));
                            msg = Some("PDF als Heft in der Ablage angelegt.".into());
                        }
                        Err(error) => {
                            msg = Some(format!("PDF konnte nicht übernommen werden: {error}"))
                        }
                    }
                }
                Some(EdAction::SplitPdfToNotebook) => {
                    let saved = self.cfg.prepare_data_directory().and_then(|data| {
                        let title = ed.split_pdf_title().unwrap_or_else(|| "PDF".into());
                        let name = if notebook_tabs::names_files_by_title(&self.cfg) {
                            notebook_tabs::free_notebook_name(&data, &title, None)
                        } else {
                            format!("pdf-{:x}.kritzel", now_ms())
                        };
                        ed.split_pdf_to_notebook(data.join(name))
                    });
                    match saved {
                        Ok(()) => {
                            self.lib.scan();
                            ed.update_split_candidates(self.lib.split_candidates(&ed.file.meta.id));
                            msg = Some("Als Kritzel-Heft in der Ablage gespeichert; die PDF bleibt unverändert.".into());
                        }
                        Err(error) => msg = Some(error),
                    }
                }
                Some(EdAction::BlockGallery) => {
                    if let Err(error) = self
                        .cfg
                        .prepare_data_directory()
                        .and_then(|data| ed.toggle_block_gallery(&data))
                    {
                        msg = Some(error);
                    }
                }
                Some(EdAction::Toast(s)) => msg = Some(s),
                Some(EdAction::ExtractPages(ids)) => {
                    let path = ed.path.clone();
                    if let Some(path) = path {
                        self.pending_extract = Some((path, ids));
                    } else {
                        msg = Some("Das Heft ist noch nicht gespeichert.".into());
                    }
                }
                Some(EdAction::TaskPicker) => {
                    let docs = self.lib.split_candidates(&ed.file.meta.id);
                    let s = &self.cfg.settings;
                    if let Err(e) =
                        ed.begin_task_picker(docs, &s.task_doc_id, s.task_page, s.task_remove_bg)
                    {
                        msg = Some(e);
                    }
                }
                Some(EdAction::TaskMemory(id, page, remove_bg)) => {
                    let s = &mut self.cfg.settings;
                    (s.task_doc_id, s.task_page, s.task_remove_bg) = (id, page, remove_bg);
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::ShowComments(on)) => {
                    self.cfg.settings.show_comments = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::RibbonDrawTools(tools)) => {
                    self.cfg.settings.ribbon_draw_tools = tools;
                    ed.ribbon_draw_tools = tools;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                // Only the change view's own editor shows its bar (`versions_ui.rs`).
                Some(EdAction::Changes(_)) => {}
                Some(EdAction::GitIncoming(look)) => {
                    if look {
                        open_incoming = ed.path.clone();
                    } else if let Some(path) = &ed.path {
                        self.lib.take_git_incoming(path);
                    }
                }
                Some(EdAction::GitHistory) => {
                    if let Err(e) = ed.save_in_background() {
                        msg = Some(e);
                    }
                    open_history = ed.path.clone().map(|path| (path, ed.file.clone()));
                }
                Some(EdAction::StylusOnly(on)) => {
                    self.cfg.settings.stylus_only = on;
                    ed.stylus_only = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::ShapeRecognition(on)) => {
                    self.cfg.settings.shape_recognition = on;
                    ed.shape_recognition = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::ScribbleErase(on)) => {
                    self.cfg.settings.scribble_erase = on;
                    ed.scribble_erase = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::ToolbarMore(list)) => {
                    ed.toolbar_more.clone_from(&list);
                    self.cfg.settings.toolbar_more = list;
                    // Moving a tool in the notebook is customizing: the own header bar is on from then on.
                    self.cfg.settings.custom_header_bar = Some(true);
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::PenLooks(import)) => {
                    if import {
                        if self.look_import.is_none() {
                            self.look_import = Some(crate::host::pick_file(
                                ui.ctx(),
                                "Stiftlooks importieren",
                                ("Stiftlooks", &["kritzel-pens", "json"]),
                                None,
                            ));
                        }
                    } else {
                        match self.cfg.settings.export_looks() {
                            Ok(json) => pen_looks_export = Some(json),
                            Err(error) => msg = Some(error),
                        }
                    }
                }
                Some(EdAction::Snap(on)) => {
                    self.cfg.settings.snap_enabled = on;
                    ed.snap_enabled = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::SnapAngle(on)) => {
                    self.cfg.settings.snap_angle = on;
                    ed.snap_angle = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::SnapObjects(on)) => {
                    self.cfg.settings.snap_objects = on;
                    ed.snap_objects = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::SnapResize(on)) => {
                    self.cfg.settings.snap_resize = on;
                    ed.snap_resize = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::Guides(mode)) => {
                    self.cfg.settings.snap_guides = mode;
                    ed.snap_guides = mode;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::Grid(grid)) => {
                    // Only the grid changes; the menu shows it greyed while the magnet is off.
                    self.cfg.settings.snap_grid = grid;
                    ed.snap_grid = grid;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::SchematicMode(on)) => {
                    // The mode stands on its own: wires connect without the magnet and without a grid, and
                    // switching it never rewrites other settings.
                    self.cfg.settings.schematic_mode = on;
                    ed.schematic_mode = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::MathMode(on)) => {
                    self.cfg.settings.math_mode = on;
                    ed.math_mode = on;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::MathTemplates(json)) => {
                    ed.sync_templates(&json);
                    self.cfg.settings.math_templates = json;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::SplitView(view)) => {
                    self.cfg.settings.split_view = view;
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::NoteList) => {
                    ed.show_note_list(self.lib.note_list(), self.lib.current_folder())
                }
                Some(EdAction::OpenNote(path)) => open_note = Some(path),
                Some(EdAction::PageView(scroll)) => {
                    self.cfg.settings.page_view = if scroll { "scroll" } else { "flip" }.into();
                    // The general switch applies to both halves again.
                    self.cfg.settings.split_view.scroll = None;
                    ed.clear_split_scroll_override();
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                }
                Some(EdAction::ExportAs) if self.export_as.is_none() => {
                    self.export_as = export_as_dialog::ExportAsDialog::new(
                        &ed.file,
                        ed.current_page_index(),
                        &self.export_as_choice,
                        &self.cfg.settings.pdf_export,
                    );
                    if self.export_as.is_none() {
                        msg = Some("Kein Exportformat verfügbar.".into());
                    }
                }
                Some(EdAction::ExportAs) => {}
                Some(EdAction::ExportPdf) if self.export_dialog.is_none() && !exporting => {
                    // From the page menu: those pages as "Bereich".
                    let chosen = ed.export_pages.take().unwrap_or_default();
                    // Page numbers as shown: comment pages belong to their page.
                    let mut dialog = export_dialog::ExportDialog::new(
                        self.cfg.settings.pdf_export.clone(),
                        &ed.file.meta.title,
                        ed.current_page_index(),
                        ed.file.meta.pages.len(),
                    )
                    .with_rows(
                        kritzel_core::page_attach::rows(&ed.file.meta.pages),
                        ed.current_page_index(),
                    )
                    .with_pages(&chosen);
                    dialog.fits_original = kritzel_core::pdf_overlay::fits_original(&ed.file);
                    self.export_dialog = Some(dialog);
                }
                Some(EdAction::ExportPdf) => ed.export_pages = None,
                #[cfg(not(target_arch = "wasm32"))]
                Some(EdAction::SharePageImage) if !exporting => {
                    let options = kritzel_core::pdf_export::ExportOptions {
                        vector: false,
                        dpi: 200,
                        ..self.cfg.settings.pdf_export.clone()
                    };
                    let file = ed.export_copy(&[ed.current_page_index()], &options);
                    let mut job = pdf_export::PdfExport::new(
                        std::path::PathBuf::new(),
                        ed.file.meta.title.clone(),
                        file,
                        &options,
                        ed.cover_style(),
                    );
                    job.clipboard = true;
                    self.pdf_export = Some(job);
                }
                #[cfg(target_arch = "wasm32")]
                Some(EdAction::SharePageImage) => {
                    msg = Some("„Seite als Bild teilen“ gibt es im Browser noch nicht.".into());
                }
                #[cfg(not(target_arch = "wasm32"))]
                Some(EdAction::SharePageImage) => {}
                Some(EdAction::FullView(on)) => full_view_request = Some(on),
                Some(EdAction::ScreenClip) => {
                    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                    if let Err(error) = self.screen_clip.start(&ctx, true) {
                        msg = Some(error);
                    }
                    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
                    {
                        msg = Some(
                            "Bildschirmausschnitt gibt es hier nicht: mit dem Ausschneide-Werkzeug des Systems kopieren und mit Einfügen einsetzen.".into(),
                        );
                    }
                }
                None => {}
            }
            // Export dialog: remember the settings, then choose the save location (browser: download).
            let outcome = self
                .export_dialog
                .as_mut()
                .and_then(|dialog| dialog.ui(&ctx, &ed.file.meta, &th));
            match outcome {
                Some(export_dialog::Outcome::Export(request)) => {
                    self.export_dialog = None;
                    self.cfg.settings.pdf_export = request.options.clone();
                    if let Err(e) = self.cfg.save() {
                        msg = Some(e);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.pdf_dialog = Some(crate::host::pick_save_path(
                            &ctx,
                            "Als PDF exportieren",
                            format!("{}.pdf", request.name),
                            ("PDF", &["pdf"]),
                            ed.path.as_ref().and_then(|p| p.parent()).map(Into::into),
                        ));
                        self.export_request = Some(request);
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let text = match export_vector(ed, &request, &self.cfg.settings.glyph_json)
                        {
                            Ok(bytes) => web::download(&bytes, &format!("{}.pdf", request.name))
                                .map(|()| "PDF heruntergeladen.".to_string())
                                .unwrap_or_else(|e| format!("Download fehlgeschlagen: {e:?}")),
                            Err(error) => error,
                        };
                        // An error while remembering the settings stays visible.
                        msg = Some(match msg.take() {
                            Some(saving) => format!("{text} ({saving})"),
                            None => text,
                        });
                    }
                }
                Some(export_dialog::Outcome::Cancel) => self.export_dialog = None,
                None => {}
            }
            // "Exportieren als …": remember the choices, then the save location (browser: download). The export
            // itself runs in a background job, never in a frame.
            let outcome = self
                .export_as
                .as_mut()
                .and_then(|dialog| dialog.ui(&ctx, &th));
            match outcome {
                Some(export_as_dialog::Outcome::Export(mut request)) => {
                    self.export_as = None;
                    self.export_as_choice = request.remembered();
                    request.options.glyphs = Some(kritzel_core::diagram::Glyphs::from_json(
                        &self.cfg.settings.glyph_json,
                    ));
                    // PNG: drawn by the app's renderer after the save location is chosen (below).
                    #[cfg(not(target_arch = "wasm32"))]
                    if request.format == export_as_dialog::PNG {
                        self.export_as_target = Some((
                            crate::host::pick_save_path(
                                &ctx,
                                "Exportieren als",
                                format!("{}.png", request.name),
                                ("PNG", &["png"]),
                                ed.path.as_ref().and_then(|p| p.parent()).map(Into::into),
                            ),
                            request.clone(),
                        ));
                    }
                    if let Some(exporter) = kritzel_core::interchange::exporter(request.format) {
                        let info = exporter.info();
                        let name = format!("{}.{}", request.name, info.extensions[0]);
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            self.export_as_target = Some((
                                crate::host::pick_save_path(
                                    &ctx,
                                    "Exportieren als",
                                    name,
                                    (info.name, info.extensions),
                                    ed.path.as_ref().and_then(|p| p.parent()).map(Into::into),
                                ),
                                request,
                            ));
                        }
                        #[cfg(target_arch = "wasm32")]
                        {
                            msg = Some(match exporter.export(&ed.file, &request.options) {
                                Ok(exported) => {
                                    let mut text = crate::i18n::trs(format!(
                                        "{} heruntergeladen: {name}",
                                        info.name
                                    ));
                                    for part in &exported.files {
                                        if let Err(e) =
                                            web::download(&part.bytes, &part.name_for(&name))
                                        {
                                            text = format!("Download fehlgeschlagen: {e:?}");
                                        }
                                    }
                                    with_notes(text, &exported.report.notes)
                                }
                                Err(error) => error,
                            });
                        }
                    }
                }
                Some(export_as_dialog::Outcome::Cancel) => self.export_as = None,
                None => {}
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some((dialog, pending)) = &self.export_as_target
                && pending.format == export_as_dialog::PNG
                && let Ok(path) = dialog.try_recv()
                && let Some((_, request)) = self.export_as_target.take()
                && let Some(mut path) = path
            {
                // One picture per page, exactly as on screen (the PDF raster job in PNG mode).
                if self.pdf_export.is_some() {
                    msg = Some("Es läuft bereits ein Export.".into());
                } else {
                    if path.extension().is_none() {
                        path.set_extension("png");
                    }
                    let options = request.png.clone();
                    let pages: Vec<usize> = if request.options.pages.is_empty() {
                        (0..ed.file.meta.pages.len()).collect()
                    } else {
                        request.options.pages.clone()
                    };
                    let file = ed.export_copy(&pages, &options);
                    let mut job = pdf_export::PdfExport::new(
                        path,
                        ed.file.meta.title.clone(),
                        file,
                        &options,
                        ed.cover_style(),
                    );
                    job.png = true;
                    self.pdf_export = Some(job);
                }
            } else if let Some((dialog, _)) = &self.export_as_target
                && let Ok(path) = dialog.try_recv()
                && let Some((_, request)) = self.export_as_target.take()
                && let Some(path) = path
                && let Some(exporter) = kritzel_core::interchange::exporter(request.format)
            {
                let file = ed.file.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                self.export_as_job = Some(rx);
                let repaint = ctx.clone();
                crate::host::spawn_job(move || {
                    let _ = tx.send(export_to_disk(exporter, &file, &request.options, path));
                    repaint.request_repaint();
                });
            }
            if let Some(job) = &self.export_as_job
                && let Ok(text) = job.try_recv()
            {
                self.export_as_job = None;
                msg = Some(text);
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                if let Some(dialog) = &self.pdf_dialog
                    && let Ok(path) = dialog.try_recv()
                {
                    self.pdf_dialog = None;
                    let request = self.export_request.take();
                    if let (Some(mut path), Some(request)) = (path, request) {
                        if path.extension().is_none() {
                            path.set_extension("pdf");
                        }
                        let o = &request.options;
                        let blocker = kritzel_core::pdf_export::vector_blocker_for(
                            &ed.file.meta,
                            &request.pages,
                            o,
                        );
                        // A notebook that is exactly one PDF: onto the original, the background stays vector.
                        let original =
                            (o.vector && o.pdf_backgrounds && !o.covers && blocker.is_some())
                                .then(|| {
                                    let file = ed.export_copy(&request.pages, o);
                                    kritzel_core::pdf_overlay::export_on_original(
                                        &file,
                                        Some(&text_render::pdf_fonts()),
                                    )
                                })
                                .flatten();
                        if let Some(result) = original {
                            let result =
                                result.and_then(|bytes| crate::host::write_linked(&path, &bytes));
                            msg = Some(match result {
                                Ok(()) => {
                                    after_export(&ctx, &path, o.open_after, request.share);
                                    format!(
                                        "PDF gespeichert (Original-PDF, alles Vektor): {}",
                                        path.file_name().unwrap_or_default().to_string_lossy()
                                    )
                                }
                                Err(error) => error,
                            });
                        } else if o.vector && blocker.is_none() {
                            // Vector: in the core, without drawing, done immediately.
                            let result = export_vector(ed, &request, &self.cfg.settings.glyph_json)
                                .and_then(|bytes| crate::host::write_linked(&path, &bytes));
                            msg = Some(match result {
                                Ok(()) => {
                                    after_export(&ctx, &path, o.open_after, request.share);
                                    format!(
                                        "PDF gespeichert (Vektor): {}",
                                        path.file_name().unwrap_or_default().to_string_lossy()
                                    )
                                }
                                Err(error) => error,
                            });
                        } else {
                            let file = ed.export_copy(&request.pages, o);
                            let mut job = pdf_export::PdfExport::new(
                                path,
                                ed.file.meta.title.clone(),
                                file,
                                o,
                                ed.cover_style(),
                            );
                            if o.vector {
                                // Mixed: paper pages as vector, only the rest as images.
                                job = job.mixed(kritzel_core::pdf_overlay::VectorOptions {
                                    fonts: Some(text_render::pdf_fonts()),
                                    covers: o.covers,
                                    comments: o.comments,
                                    glyphs: Some(kritzel_core::diagram::Glyphs::from_json(
                                        &self.cfg.settings.glyph_json,
                                    )),
                                });
                                job.note = blocker;
                            }
                            job.open_after = o.open_after;
                            job.share_after = request.share;
                            self.pdf_export = Some(job);
                        }
                    }
                }
                if let Some(job) = &mut self.pdf_export {
                    match job.step(&ctx, frame.wgpu_render_state()) {
                        pdf_export::Step::Working(done, total) => {
                            let mut cancel = false;
                            egui::Area::new(egui::Id::NULL.with("pdf_export_progress"))
                                .order(egui::Order::Foreground)
                                .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0))
                                .show(&ctx, |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label(if job.clipboard {
                                                crate::i18n::t("Bild wird erstellt …").to_string()
                                            } else if job.png {
                                                crate::i18n::trs(format!(
                                                    "Bilder werden erstellt … Seite {} von {total}",
                                                    (done + 1).min(total)
                                                ))
                                            } else {
                                                crate::i18n::trs(format!(
                                                    "PDF wird erstellt … Seite {} von {total}",
                                                    (done + 1).min(total)
                                                ))
                                            });
                                            cancel =
                                                ui.button(crate::i18n::t("Abbrechen")).clicked();
                                        });
                                    });
                                });
                            if cancel {
                                self.pdf_export = None;
                            }
                        }
                        pdf_export::Step::Done(result) => {
                            let (open_after, share_after, note, clipboard, png) = (
                                job.open_after,
                                job.share_after,
                                job.note,
                                job.clipboard,
                                job.png,
                            );
                            self.pdf_export = None;
                            msg = Some(match result {
                                Ok(_) if clipboard => {
                                    if cfg!(target_os = "android") {
                                        "Seite als Bild geteilt (Download/Kritzel).".to_string()
                                    } else {
                                        "Seite als Bild in der Zwischenablage.".to_string()
                                    }
                                }
                                Ok(path) if png => format!(
                                    "PNG gespeichert: {}{}",
                                    path.file_name().unwrap_or_default().to_string_lossy(),
                                    note.map(|n| format!(" ({n})")).unwrap_or_default()
                                ),
                                Ok(path) => {
                                    after_export(&ctx, &path, open_after, share_after);
                                    format!(
                                        "PDF gespeichert: {}{}",
                                        path.file_name().unwrap_or_default().to_string_lossy(),
                                        note.map(|n| format!(" ({n})")).unwrap_or_default()
                                    )
                                }
                                Err(error) => error,
                            });
                        }
                    }
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
                if let Err(e) = ed.save() {
                    msg = Some(e);
                }
            }
            if let Some(m) = msg {
                self.toast(m);
            }
            if let Some(json) = pen_looks_export {
                self.export_looks(
                    ui.ctx(),
                    crate::i18n::t("Stiftlooks.kritzel-pens").into(),
                    json,
                );
            }
            if let Some(path) = open_note {
                self.open(&path);
            }
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            if let Some((path, file)) = open_history {
                self.open_versions(&ctx, path, versions_ui::Target::Index(0), Some(file));
            }
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            if let Some(path) = open_incoming {
                self.open_incoming(&ctx, path);
            }
            #[cfg(any(target_arch = "wasm32", target_os = "android"))]
            let _ = (open_history, open_incoming);
        } else if self.note.is_some() {
            let page = ui.max_rect();
            self.note_ui(ui, &th);
            if let Some(opening) = &self.opening {
                loading_overlay(ui, &th, page, opening);
            }
        } else if self.ribbon_transitioning() {
            let page = ui.max_rect();
            ui.painter().rect_filled(page, CornerRadius::ZERO, th.bg);
            if let Some(opening) = &self.opening {
                loading_overlay(ui, &th, page, opening);
            } else if let Some(since) = self.subject_switch_since {
                let name = self.fach_name();
                loading_overlay_named(ui, &th, page, &name, since);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            // Quiet hint like Android: more than 5 unsorted quick notes, at most once a day.
            let (quick, in_quick) = self.lib.quick_notes();
            let day = now_ms() / 86_400_000;
            if quick > 5
                && self.cfg.settings.quick_hint
                && !in_quick
                && self.cfg.settings.quick_hint_day != day
            {
                self.cfg.settings.quick_hint_day = day;
                let _ = self.cfg.save();
                self.toast(format!("{quick} schnelle Notizen warten auf Sortierung"));
            }
            self.lib.stack_front = self.cfg.settings.stack_notebook_front;
            self.lib.preview_format = self.cfg.settings.library_preview == "format";
            self.lib.own_frame = self.library_is_title_bar(&ctx);
            self.lib.new_endless = self.cfg.settings.new_notes_endless;
            self.lib.sort = self.cfg.settings.effective_library_sort();
            self.lib
                .set_tab_order(&self.cfg.settings.tab_order, &self.cfg.settings.pinned_tabs);
            self.lib.card_size = library::CardSize::parse(&self.cfg.settings.library_card_size);
            self.lib.show_recent = self.cfg.settings.library_show_recent;
            // One library for both views: cards or list is a choice of its own (`libraryLayout`).
            match self
                .lib
                .ui(ui, &th, &mut self.icons, self.cfg.settings.library_list())
            {
                Some(Action::Open(p)) => self.open(&p),
                Some(Action::SelectLocation(id)) => {
                    self.lib.close_subjects();
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.cfg.locations.active != id {
                        self.select_location(&ctx, id);
                    }
                    #[cfg(target_arch = "wasm32")]
                    let _ = id;
                }
                Some(Action::New(new)) => {
                    let folder = self.lib.current_folder().to_owned();
                    self.create(&ctx, new, &folder, false);
                }
                Some(
                    a @ (Action::FolderRename(..)
                    | Action::FolderMove(..)
                    | Action::FolderDelete(_)
                    | Action::FolderFlag(..)
                    | Action::FolderColor(..)),
                ) => self.folder_action(a),
                Some(Action::Favorite(path, on)) => {
                    self.edit_notebook_meta(&path, |meta, _| {
                        Ok(kritzel_core::library::set_favorite(meta, on))
                    });
                }
                Some(Action::Duplicate(path)) => self.duplicate_notebook(&path),
                #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                Some(Action::GitHistory(path)) => self.open_git_history(&ctx, path),
                #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                Some(Action::GitIncoming(path)) => self.open_incoming(&ctx, path),
                #[cfg(any(target_arch = "wasm32", target_os = "android"))]
                Some(Action::GitIncoming(_)) => {}
                #[cfg(any(target_arch = "wasm32", target_os = "android"))]
                Some(Action::GitHistory(_)) => {}
                Some(Action::ExportArchive(path)) => self.start_archive_export(&ctx, &path),
                Some(Action::Solve(path)) => self.open_solve_dialog(path),
                Some(Action::Correct(path)) => self.create_task_notebook(&path, true),
                Some(Action::AppendQuick(note, target)) => self.append_quick_note(&note, &target),
                #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                Some(Action::Conflict(library::ConflictChoice::Compare, path, id)) => {
                    self.open_conflict_view(&path, &id)
                }
                Some(Action::Conflict(choice, path, id)) => {
                    self.resolve_conflict(choice, &path, &id)
                }
                Some(Action::Selection(action)) => self.selection_action(action),
                Some(Action::PickRoot) => self.pick_root(&ctx),
                Some(Action::Refresh) => {
                    // Like in the legacy Android app: the circle icon syncs with OneDrive when connected (otherwise
                    // reload the storage location).
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.onedrive.is_connected()
                        && let Some(data) = self.lib.data_dir().map(std::path::Path::to_path_buf)
                    {
                        let pdf = onedrive_host::PdfSync::from_settings(&self.cfg.settings);
                        self.onedrive.sync_now(&ctx, data, pdf);
                    }
                    self.refresh_library_location();
                    self.lib.refresh_subject_counts();
                }
                Some(Action::Locations) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.locations_ui.open = true;
                    }
                    #[cfg(target_arch = "wasm32")]
                    self.pick_root(&ctx);
                }
                Some(Action::Settings) => self.settings_open = true,
                Some(Action::Home) => self.go_home(),
                Some(Action::View(list, size)) => {
                    self.cfg.settings.library_layout = if list { "list" } else { "cards" }.into();
                    self.cfg.settings.library_card_size = size.key().into();
                    if let Err(error) = self.cfg.save() {
                        self.toast(error);
                    }
                }
                Some(Action::Sort(order)) => {
                    self.cfg.settings.library_sort = order.to_setting();
                    self.cfg.settings.library_sort_chosen = true;
                    if let Err(e) = self.cfg.save() {
                        self.toast(e);
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                Some(Action::OneDrive) => self.onedrive.open = true,
                #[cfg(target_arch = "wasm32")]
                Some(Action::OneDrive) => {}
                Some(Action::Rename(path, title)) => self.rename_notebook(&path, &title),
                Some(Action::Move(path, folder)) => {
                    self.edit_notebook_meta(&path, |meta, now| {
                        Ok(kritzel_core::library::move_to_folder(meta, &folder, now))
                    });
                }
                Some(Action::Purge(id)) => match self.lib.purge_trashed(id.as_deref()) {
                    Ok(n) => {
                        self.toast(format!("{n} Heft(e) endgültig gelöscht."));
                        // Also delete in OneDrive and tell the other devices.
                        #[cfg(not(target_arch = "wasm32"))]
                        self.queue_auto_sync(&[], true);
                    }
                    Err(error) => self.toast(error),
                },
                Some(Action::Trash(id, trashed)) => {
                    if let Err(error) = self.set_notebook_trashed(&id, trashed) {
                        self.toast(error);
                    }
                }
                None => {}
            }
            if !self.lib.status.is_empty() && self.toast.is_none() {
                let s = std::mem::take(&mut self.lib.status);
                self.toast(s);
            }
        }
        if let Some(on) = full_view_request {
            self.set_full_view(&ctx, on);
        }
        if back {
            self.set_full_view(&ctx, false);
            self.leave_document();
        }
        if preferences_changed {
            if let Err(error) = self.cfg.save() {
                self.toast(error);
            }
        }
        if self.settings_open {
            self.settings(&ctx, &th);
        }
        self.poll_palette_files();
        self.folder_dialog_ui(&ctx, &th);
        self.missing_companion_ui(&ctx, &th);
        self.solve_dialog_ui(&ctx, &th);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        self.git_clone_ui(&ctx, &th);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        self.git_history_ui(&ctx, &th);
        self.onenote_import_ui(&ctx, &th);
        self.new_notebook_dialog_ui(&ctx, &th);
        self.quick_leave_ui(&ctx, &th);
        if let Some((path, ids)) = self.pending_extract.take() {
            self.extract_pages_to_notebook(&path, &ids);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.locations_ui(&ctx, &th);
        #[cfg(target_arch = "wasm32")]
        crate::web::end_frame(self);
        let allow_caption = title_bar::shown(&ctx, &self.cfg.settings)
            && !self.location_dialog_open()
            && !egui::Popup::is_any_open(&ctx);
        title_bar::commit_caption_rects(allow_caption);
        // "Systemrahmen verwenden" (use system frame) applies immediately.
        let decorated = !title_bar::custom_frame(&self.cfg.settings);
        if cfg!(any(windows, target_os = "linux")) && self.frame_decorated != decorated {
            self.frame_decorated = decorated;
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(decorated));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let busy = pen.near
                || ctx.input(|i| !i.events.is_empty() || i.pointer.any_down() || i.any_touches());
            self.autosave(&ctx, busy);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && let Err(error) = self.save_documents()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.toast(error);
        }

        // Notice at the bottom center (like #toast)
        if let Some((msg, t)) = &self.toast {
            if t.elapsed() > Duration::from_secs(5) {
                self.toast = None;
            } else {
                let p = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("toast"),
                ));
                let screen = ctx.content_rect();
                let g = p.layout(msg.clone(), font(14.0, W::Medium), th.bg, 620.0);
                let r = Rect::from_center_size(
                    pos2(
                        screen.center().x,
                        screen.bottom() - 24.0 - g.size().y / 2.0 - 10.0,
                    ),
                    g.size() + vec2(36.0, 20.0),
                );
                p.rect_filled(
                    r,
                    CornerRadius::same((r.height() / 2.0).min(22.0) as u8),
                    th.ink.gamma_multiply(0.92),
                );
                p.galley(r.min + vec2(18.0, 10.0), g, th.bg);
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        let cursor_editor = if self.settings_open || self.location_dialog_open() {
            None
        } else {
            self.editor.as_ref()
        };
        let tip_eraser = self.pen.eraser;
        // "Tintenpunkt unter dem Stift" off: no stylus dot anywhere, also over the settings and the bars.
        let hover_dot = self.cfg.settings.hover_dot;
        self.pen.paint_cursor(&ctx, |pos| {
            if !hover_dot {
                return None;
            }
            cursor_editor.map_or(Some(th.ink), |editor| {
                editor.pen_cursor_color(pos, tip_eraser, th.ink)
            })
        });
        // Apply resize cursor AFTER `pen.paint_cursor` so stylus hover on a window edge shows the resize arrow.
        if custom_bar {
            title_bar::paint_resize_cursor(&ctx, writing);
        }

        // Metrics (F12)
        let now = Instant::now();
        self.frames.push_back(now);
        while self
            .frames
            .front()
            .is_some_and(|t| now - *t > Duration::from_secs(1))
        {
            self.frames.pop_front();
        }
        self.frame_ms = start.elapsed().as_secs_f32() * 1000.0;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(trace) = self.trace.as_mut() {
            let last = pen.samples.last();
            let hover = ctx.input(|i| i.pointer.latest_pos());
            let (gpu_calls_ms, presents) = native_latency::recent();
            #[cfg(windows)]
            let windows_clock =
                self.pen
                    .windows_timing
                    .filter(|_| last.is_some())
                    .map_or([f64::NAN; 4], |t| {
                        [
                            t.qpc_age_ms,
                            t.pointer_tick_age_ms,
                            t.message_tick_age_ms,
                            f64::from(t.history_count),
                        ]
                    });
            #[cfg(not(windows))]
            let windows_clock = [f64::NAN; 4];
            #[cfg(any(windows, target_os = "linux"))]
            let raw_pen = self.pen.direct_last.map_or([f64::NAN; 7], |p| {
                [
                    p.seq as f64,
                    p.time_ms,
                    p.received.elapsed().as_secs_f64() * 1000.,
                    p.captured.elapsed().as_secs_f64() * 1000.,
                    f64::from(p.unit[0]),
                    f64::from(p.unit[1]),
                    if p.down { 1. } else { 0. },
                ]
            });
            #[cfg(not(any(windows, target_os = "linux")))]
            let raw_pen = [f64::NAN; 7];
            #[cfg(windows)]
            let native_pen = self
                .pen
                .direct_reference
                .map_or([f64::NAN; 3], |p| p.trace());
            #[cfg(not(windows))]
            let native_pen = [f64::NAN; 3];
            // Scroll trace: the wheel messages Windows delivered since the last frame (own file), and the view state.
            #[cfg(windows)]
            {
                let mut wheels = std::mem::take(&mut self.trace_wheels);
                winit::platform::windows::drain_wheel_log(&mut wheels);
                for w in wheels.drain(..) {
                    trace.record_wheel(w.arrived, w.queued_ms, w.delta, w.horizontal);
                }
                self.trace_wheels = wheels;
            }
            let mut scroll = self
                .editor
                .as_mut()
                .map(Editor::take_scroll_trace)
                .unwrap_or_default();
            ctx.input(|i| {
                scroll.wheel_events = i
                    .events
                    .iter()
                    .filter(|e| matches!(e, egui::Event::MouseWheel { .. }))
                    .count() as u32;
                scroll.step_dt_ms = i.stable_dt * 1000.;
            });
            trace.record(trace::Record {
                frame_ms: self.frame_ms,
                samples: pen.samples.len(),
                phase: last.map_or(-1, |s| s.phase as i32),
                pos: last.map_or([f32::NAN; 2], |s| [s.pos.x, s.pos.y]),
                hover: hover.map_or([f32::NAN; 2], |p| [p.x, p.y]),
                pressure: last.map_or(0., |s| s.pressure),
                poll_ms,
                editor_ms: ed_ms,
                dt_ms: ctx.input(|i| i.unstable_dt) * 1000.,
                predict_ms: self.editor.as_ref().map_or(0., |e| e.prediction_ms),
                context: self
                    .editor
                    .as_ref()
                    .map_or("none", |e| e.prediction_context),
                predict_pos: self
                    .editor
                    .as_ref()
                    .map_or([f32::NAN; 2], |e| [e.prediction_tip.x, e.prediction_tip.y]),
                input_age_ms: last
                    .and_then(|s| s.captured_at)
                    .map_or(f64::NAN, |t| t.elapsed().as_secs_f64() * 1000.),
                windows_clock,
                gpu_calls_ms,
                presents,
                raw_pen,
                native_pen,
                direct_active: self.pen.uses_direct_input(),
                photon_ms: native_latency::photon_in_ms(0.5),
                expected_ms: native_latency::expected_ms(),
                deadline_ms: native_latency::present_deadline_ms(),
                #[cfg(any(windows, target_os = "linux"))]
                direct_scanout: native_latency::direct_scanout(),
                #[cfg(not(any(windows, target_os = "linux")))]
                direct_scanout: false,
                #[cfg(any(windows, target_os = "linux"))]
                late_points: native_wet::count(),
                #[cfg(any(windows, target_os = "linux"))]
                ink_replays: native_wet::replay_count(),
                scroll,
                ..Default::default()
            });
        }
        if self.show_stats {
            if self.frames.len() > 1 {
                // Let the last measured frames age out when input stops.
                // The settling frame alone does not schedule another one.
                ctx.request_repaint_after(Duration::from_millis(1001));
            }
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("stats"),
            ));
            let mut txt = format!(
                "{} UI/s · UI-CPU {:.2} ms · Geometrie-CPU {:.2} ms · Punkte/Bild {} · {} · Druck {:.2} · {} {:.0} ms",
                self.frames.len(),
                self.frame_ms,
                self.editor.as_ref().map_or(0.0, |e| e.input_to_paint_ms),
                pen.samples.len(),
                self.pen.source.label(),
                self.pen.pressure,
                self.editor
                    .as_ref()
                    .map_or("none", |e| e.prediction_context),
                self.editor.as_ref().map_or(0., |e| e.prediction_ms),
            );
            if let Some(time) = pen.samples.last().and_then(|sample| sample.captured_at) {
                txt.push_str(&format!(
                    " · Eingabealter {:.1} ms",
                    time.elapsed().as_secs_f64() * 1000.
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            txt.push_str(&format!(
                " · {:.0} Bilder/s · Licht in {:.0} ms, im Mittel {:.0}, Stichtag {:.0} ({})",
                native_latency::images_per_second(),
                native_latency::photon_in_ms(0.5),
                native_latency::expected_ms(),
                native_latency::present_deadline_ms(),
                native_latency::describe_present()
            ));
            #[cfg(not(target_arch = "wasm32"))]
            if self.pen.uses_direct_input() {
                txt.push_str(" · Rohpfad");
            }
            #[cfg(target_os = "linux")]
            if crate::cursor_tip_linux::active() {
                let (deadline, measured) = native_latency::cursor_deadline_ms();
                txt.push_str(&format!(
                    " · Spitze auf Cursor-Ebene, Stichtag {deadline:.1}{}",
                    if measured { "" } else { " (angenommen)" }
                ));
            }
            if self.pen.discontinuities > 0 {
                txt.push_str(&format!(" · Eingabeabbrüche {}", self.pen.discontinuities));
            }
            if self.pen.silent_releases > 0 {
                txt.push_str(&format!(
                    " · stummer Stift gelöst {}",
                    self.pen.silent_releases
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(trace) = &self.trace {
                let (dropped, failed) = trace.status();
                if dropped > 0 || failed {
                    txt.push_str(&format!(
                        " · Trace: {dropped} ausgelassen{}",
                        if failed { ", Schreibfehler" } else { "" }
                    ));
                }
            }
            let r = Rect::from_min_size(
                pos2(8.0, ctx.content_rect().bottom() - 30.0),
                vec2((ctx.content_rect().width() - 16.).clamp(620., 980.), 24.0),
            );
            p.rect(
                r,
                CornerRadius::same(6),
                Color32::from_black_alpha(190),
                Stroke::NONE,
                StrokeKind::Inside,
            );
            p.text(
                r.left_center() + vec2(8.0, 0.0),
                Align2::LEFT_CENTER,
                crate::i18n::tx(&txt),
                egui::FontId::monospace(12.0),
                Color32::WHITE,
            );
        }

        // KRITZEL_BUSY: repaint continuously to measure the frame rate without a pen (latency hunt).
        static FORCE_BUSY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let force = *FORCE_BUSY.get_or_init(|| std::env::var_os("KRITZEL_BUSY").is_some());
        // Device events and due editor timers wake the UI. Pen proximity alone
        // is no reason to draw unchanged frames between hardware scans.
        if force {
            ctx.request_repaint();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            native_latency::set_quiet_pass(!force && self.pen.quiet_pass(&ctx));
            self.pen.inking = self.editor.as_ref().is_some_and(Editor::inking);
        }
        #[cfg(windows)]
        ink_trail::end_frame();
        self.pen.recycle(pen);
    }

    fn on_exit(&mut self) {
        if let Some(ed) = &self.editor {
            self.reading_views.remember(ed, true);
        }
        let _ = self.save_documents();
        // Left notebooks: wait for the running save, write the rest.
        for ed in &mut self.retiring {
            let _ = ed.save();
        }
        self.pen.shutdown();
    }
}

/// Notebook being read in the background.
struct Opening {
    path: PathBuf,
    /// Display name for the loading notice.
    title: String,
    rx: std::sync::mpsc::Receiver<Result<Opened, String>>,
    since: Instant,
}

/// Above the page area while another notebook loads: a thin running bar at the top, after a short
/// while a notice with the name. The header bar with the tabs stays freely usable.
fn loading_overlay(ui: &egui::Ui, th: &Theme, rect: Rect, opening: &Opening) {
    loading_overlay_named(ui, th, rect, &opening.title, opening.since);
}

fn loading_overlay_named(ui: &egui::Ui, th: &Theme, rect: Rect, title: &str, since: Instant) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("kritzel_opening"),
    ));
    let t = since.elapsed().as_secs_f32();
    // Moving (indeterminate) bar: 3 px below the header bar.
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 3.0));
    painter.rect_filled(bar, CornerRadius::ZERO, th.accc);
    let w = rect.width() * 0.3;
    let x = rect.left() + ((t * 0.9).fract() * (rect.width() + w)) - w;
    painter.rect_filled(
        Rect::from_min_max(
            pos2(x.max(rect.left()), bar.top()),
            pos2((x + w).min(rect.right()), bar.bottom()),
        ),
        CornerRadius::ZERO,
        th.acc,
    );
    // Dim and name only after 150 ms, so quick switches do not flicker.
    if t > 0.15 {
        let fade = ((t - 0.15) / 0.2).clamp(0.0, 1.0);
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max),
            CornerRadius::ZERO,
            th.surface.gamma_multiply(0.28 * fade),
        );
        // Notice as a pill so it is readable on light and dark paper.
        let galley = painter.layout_no_wrap(
            crate::i18n::trs(format!("„{title}“ wird geladen …")),
            theme::font(14.0, theme::W::Medium),
            th.ink.gamma_multiply(fade),
        );
        let pill = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 48.0),
            galley.size() + vec2(32.0, 16.0),
        );
        painter.rect(
            pill,
            CornerRadius::same((pill.height() / 2.0) as u8),
            th.surface.gamma_multiply(fade),
            Stroke::new(1.0, th.line2.gamma_multiply(fade)),
            egui::StrokeKind::Inside,
        );
        painter.galley(pill.center() - galley.size() / 2.0, galley, th.ink);
    }
}

// winit starts UIKit from the main thread. Resolve the sandbox again on each launch.
#[cfg(target_os = "ios")]
pub fn run_native() -> eframe::Result {
    eframe::run_native(
        "Kritzel",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            let home = std::env::var_os("HOME")
                .ok_or_else(|| std::io::Error::other("Missing iOS app container"))?;
            let root = PathBuf::from(home).join("Documents/Kritzel");
            std::fs::create_dir_all(root.join("_data"))?;
            Ok(Box::new(App::new(cc, Some(root))))
        }),
    )
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub fn run_native() -> eframe::Result {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_crash(&format!(
            "{info}\n{}",
            std::backtrace::Backtrace::force_capture()
        ));
        previous_hook(info);
    }));
    if let Some(v) = std::env::var("KRITZEL_PREDICT_MS")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
    {
        editor::PREDICT_MS.store(v.min(80), std::sync::atomic::Ordering::Relaxed);
        PREDICT_FROM_ENV.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // Without waiting for the frame flip (tearing in fullscreen), Intel only flips images without render compression.
    // Mesa
    // otherwise always picks it. The variable applies only to this process and must be set before Vulkan.
    #[cfg(target_os = "linux")]
    if std::env::var("KRITZEL_LINUX_TEARING").as_deref() == Ok("1")
        && std::env::var_os("INTEL_DEBUG").is_none()
    {
        // SAFETY: No other thread that reads the environment is running yet.
        unsafe { std::env::set_var("INTEL_DEBUG", "noccs") };
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Present mode: default everywhere is without frame synchronization (Immediate, otherwise Mailbox). With FIFO
    // (`--vsync`) every frame waits for the next flip, and finished frames queue up: the display shows an older
    // frame, and the stroke visibly lags further behind (user finding, 2026-11-10). The "Vsync on Windows" default from
    // 2026-11-09 was therefore reverted, see docs/stift-latenz/PERFORMANCE_RULES.md.
    // If a device briefly shows black frames in fullscreen without vsync (tearing mode), `--mailbox` helps: no tearing,
    // no queue, the newest frame wins. `KRITZEL_PRESENT=vsync|mailbox|immediate` selects the same without an argument.
    // Order: argument, environment variable, setting "Bildwechsel" (present mode) (Schreiben und Radieren → Anzeige,
    // after restart).
    let flag = |name: &str| args.iter().any(|a| a == name);
    let chosen = if flag("--vsync") {
        "vsync".to_owned()
    } else if flag("--mailbox") {
        "mailbox".to_owned()
    } else if flag("--no-vsync") {
        String::new()
    } else if let Ok(mode) = std::env::var("KRITZEL_PRESENT") {
        mode
    } else {
        Config::load().settings.present_mode
    };
    let present_mode = match chosen.as_str() {
        "vsync" => eframe::wgpu::PresentMode::AutoVsync,
        "mailbox" => eframe::wgpu::PresentMode::Mailbox,
        _ => eframe::wgpu::PresentMode::AutoNoVsync,
    };
    let arg = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from);
    // Screen clip from another program (`--bildschirmausschnitt`, e.g. on a pen button): a running Kritzel takes
    // it over, otherwise this start clips right after opening.
    #[cfg(all(unix, not(target_os = "android")))]
    let clip_socket = screen_clip::socket_path();
    #[cfg(not(target_os = "android"))]
    if screen_clip::ARGS.iter().any(|name| flag(name)) {
        #[cfg(unix)]
        if screen_clip::forward(&clip_socket) {
            return Ok(());
        }
        #[cfg(windows)]
        if screen_clip::forward() {
            return Ok(());
        }
        screen_clip::request();
    }
    // GPU: the library's default is the fastest one (on laptops the NVIDIA), which then has to copy the frame via
    // the Intel GPU to the screen. Measured (docs/stift-latenz/WINDOWS_FINDINGS.md), the frame interval while drawing
    // then reaches 33-43 ms instead of 10 ms. Hence the default LowPower; WGPU_POWER_PREF=high
    // switches back.
    let mut gpu = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    if std::env::var_os("WGPU_POWER_PREF").is_none() {
        gpu.power_preference = eframe::wgpu::PowerPreference::LowPower;
    }
    // DXGI flip model instead of Vulkan: measured display times, eligibility for direct flips without a compositor
    // copy. WGPU_BACKEND still selects freely.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        let preference = gpu.power_preference;
        gpu.native_adapter_selector = Some(std::sync::Arc::new(move |adapters, surface| {
            native_adapter::select(adapters, surface, preference)
        }));
    }
    native_latency::configure();
    #[cfg(any(windows, target_os = "linux"))]
    pen_log::init();
    native_latency::boost_process();
    native_latency::boost_ui();
    #[cfg(any(windows, target_os = "linux"))]
    let direct_drawing = pen_direct::requested_drawing();
    #[cfg(not(any(windows, target_os = "linux")))]
    #[allow(unused_variables)]
    let direct_drawing = false;
    #[cfg(all(target_os = "linux", not(feature = "ink-lab")))]
    let start_fullscreen = pen_direct::explicit_linux_device();
    // Lab: fullscreen without a key press, so the windowed run and the fullscreen run replay the same input.
    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
    let start_fullscreen = pen_direct::explicit_linux_device()
        || std::env::var("KRITZEL_INK_LAB_FULLSCREEN").as_deref() == Ok("1");
    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
    let surface_latency = std::env::var("KRITZEL_INK_LAB_SWAPCHAIN")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| (1..=8).contains(value))
        .unwrap_or(4);
    #[cfg(all(target_os = "linux", not(feature = "ink-lab")))]
    let surface_latency = 4;
    #[cfg(not(target_os = "linux"))]
    let start_fullscreen = false;
    #[cfg(any(windows, target_os = "linux"))]
    let replay_requested = match std::env::var("KRITZEL_INK_REPLAY").as_deref() {
        Ok("1") => true,
        #[cfg(target_os = "linux")]
        Err(_) => native_present_linux::fast_window_requested(),
        _ => false,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kritzel")
            // Own title bar with the tabs (`title_bar`), unless "Systemrahmen verwenden" is on.
            .with_decorations(!title_bar::custom_frame(&Config::load().settings))
            .with_fullscreen(start_fullscreen)
            .with_app_id("io.github.DukeDuneMessiah.Kritzel")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("Kritzel-Symbol (assets/icon.png) ist kein gültiges PNG"),
            )
            .with_inner_size([1400.0, 820.0])
            .with_min_inner_size([800.0, 560.0]),
        wgpu_options: eframe::WgpuConfiguration {
            native_surface: eframe::egui_wgpu::NativeSurfaceOptions {
                worker: cfg!(any(windows, target_os = "linux"))
                    && std::env::var_os("KRITZEL_SYNC_PRESENT").is_none(),
                init_thread: Some(std::sync::Arc::new(native_latency::boost_thread)),
                timing: std::env::var_os("KRITZEL_TRACE").map(|_| {
                    std::sync::Arc::new(native_latency::record)
                        as std::sync::Arc<dyn Fn(_) + Send + Sync>
                }),
                #[cfg(any(windows, target_os = "linux"))]
                take_overlay: direct_drawing.then(|| {
                    std::sync::Arc::new(native_wet::take) as eframe::egui_wgpu::CaptureOverlay
                }),
                #[cfg(not(any(windows, target_os = "linux")))]
                take_overlay: None,
                #[cfg(any(windows, target_os = "linux"))]
                // The present thread's own frames only on request: they cost a full-frame copy per UI frame and
                // additional presents. Late drawing into the UI frame is unaffected by this.
                set_overlay_waker: (direct_drawing && replay_requested).then(|| {
                    std::sync::Arc::new(native_wet::set_waker) as eframe::egui_wgpu::SetOverlayWaker
                }),
                #[cfg(not(any(windows, target_os = "linux")))]
                set_overlay_waker: None,
                overlay_delay: {
                    #[cfg(all(target_os = "linux", feature = "ink-lab"))]
                    {
                        (std::env::var("KRITZEL_INK_LAB_DEADLINE").as_deref() == Ok("1")).then(
                            || std::sync::Arc::new(native_latency::lab_overlay_delay) as _,
                        )
                    }
                    #[cfg(not(all(target_os = "linux", feature = "ink-lab")))]
                    {
                        None
                    }
                },
                present_delay: cfg!(target_os = "linux")
                    .then(|| std::sync::Arc::new(native_latency::present_delay) as _),
                #[cfg(target_os = "linux")]
                before_present: Some(std::sync::Arc::new(native_present_linux::before_present)),
                #[cfg(not(target_os = "linux"))]
                before_present: None,
                #[cfg(windows)]
                after_present: Some(std::sync::Arc::new(native_latency::after_present)),
                #[cfg(all(target_os = "linux", feature = "ink-lab"))]
                after_present: native_present_linux::lab_surface::stroke_requested().then(|| {
                    std::sync::Arc::new(native_present_linux::lab_surface::after_parent) as _
                }),
                #[cfg(not(any(windows, all(target_os = "linux", feature = "ink-lab"))))]
                after_present: None,
                #[cfg(target_os = "linux")]
                paced_by_compositor: Some(std::sync::Arc::new(native_latency::paced_by_compositor)),
                #[cfg(not(target_os = "linux"))]
                paced_by_compositor: None,
                wants_image: Some(std::sync::Arc::new(native_latency::wants_image)),
                retained: std::env::var_os("KRITZEL_FULL_FRAMES").is_none(),
            },
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(gpu),
            surface: eframe::SurfaceConfig {
                // Requests Immediate/Mailbox with FIFO fallback. Compositor and scanout
                // can still wait; no proof of immediately visible pixels.
                present_mode,
                // Under Wayland the compositor holds several images, one waits at the present thread. If no free one is
                // left, acquiring the next blocks: with four images measured 1.8 ms in every tenth frame. More images
                // do not lengthen anything here: a commit goes out immediately, the count only limits the pool.
                #[cfg(target_os = "linux")]
                desired_maximum_frame_latency: Some(surface_latency),
                #[cfg(not(target_os = "linux"))]
                desired_maximum_frame_latency: Some(1),
            },
            ..Default::default()
        },
        ..Default::default()
    };
    let result = eframe::run_native(
        "Kritzel",
        options,
        Box::new(move |cc| {
            #[cfg(all(unix, not(target_os = "android")))]
            screen_clip::listen(clip_socket, cc.egui_ctx.clone());
            #[cfg(windows)]
            screen_clip::listen(cc.egui_ctx.clone());
            Ok(Box::new(App::new(cc, arg)))
        }),
    );
    if let Err(error) = &result {
        log_crash(&error.to_string());
    }
    result
}

/// Entry point for Android ("Kritzel Neu", crate `kritzel-android`). The same UI as on the desktop;
/// the desktop's window selection, pen paths and file dialogs are left out. Phase 0 of the Android plan:
/// pen via egui pointer events; file picker (SAF) and `MotionEvent` history follow in phase 1/2.
#[cfg(target_os = "android")]
pub fn run_android(app: android_activity::AndroidApp) -> eframe::Result {
    // Configuration in app-internal storage (no HOME/APPDATA on Android).
    if let Some(dir) = app.internal_data_path() {
        // Set before startup, before any other threads run.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", dir) };
    }
    if let Some(dir) = app.external_data_path() {
        let _ = crate::dialoge::ANDROID_ROOT.set(dir.join("Kritzel"));
    }
    // Java helper for the system file picker (SAF), see kritzel-android/java.
    crate::dialoge::init_android_helper(app.vm_as_ptr(), app.activity_as_ptr());
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_crash(&format!(
            "{info}\n{}",
            std::backtrace::Backtrace::force_capture()
        ));
        previous_hook(info);
    }));
    let options = eframe::NativeOptions {
        android_app: Some(app),
        wgpu_options: eframe::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(
                eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle(),
            ),
            ..Default::default()
        },
        ..Default::default()
    };
    let result = eframe::run_native(
        "Kritzel Neu",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, None)))),
    );
    if let Err(error) = &result {
        log_crash(&error.to_string());
    }
    result
}

/// A notice followed by the exporter's notes (what was converted or left out), each translated.
fn with_notes(text: String, notes: &[String]) -> String {
    let mut text = text;
    for note in notes {
        text.push_str(if text.ends_with('.') { " " } else { ". " });
        text.push_str(&translate_note(note));
    }
    text
}

/// An exporter's or importer's note. Notes like "Formen: als Striche" (kind: what happened) are translated part by
/// part, so the catalog needs no line per combination.
fn translate_note(note: &str) -> String {
    let whole = crate::i18n::tx(note);
    match note.split_once(": ") {
        Some((kind, what)) if whole == note => {
            format!("{}: {}", crate::i18n::tr(kind), crate::i18n::tr(what))
        }
        _ => whole,
    }
}

/// "Exportieren als …": writes the chosen format to `path` and its companion files (e.g. the background PDF of a
/// Xournal++ file) beside it. Runs in a background job. Returns the notice for the user.
#[cfg(not(target_arch = "wasm32"))]
fn export_to_disk(
    exporter: &dyn kritzel_core::interchange::Exporter,
    file: &KritzelFile,
    options: &kritzel_core::interchange::ExportOptions,
    mut path: PathBuf,
) -> String {
    let info = exporter.info();
    if path.extension().is_none() {
        path.set_extension(info.extensions[0]);
    }
    let exported = match exporter.export(file, options) {
        Ok(exported) => exported,
        Err(error) => return error,
    };
    let mut notes = exported.report.notes.clone();
    let main = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for part in &exported.files {
        let name = part.name_for(&main);
        let target = if part.suffix.is_empty() {
            path.clone()
        } else if cfg!(target_os = "android") {
            // Tablet: the system's save dialog grants exactly one file; companions and further pages cannot go
            // beside it.
            notes.push(format!(
                "Die Zusatzdatei „{name}“ konnte auf dem Tablet nicht mitgespeichert werden."
            ));
            continue;
        } else {
            path.with_file_name(name)
        };
        if let Err(error) = crate::host::write_linked(&target, &part.bytes) {
            return error;
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    with_notes(
        crate::i18n::trs(format!("{} gespeichert: {name}", info.name)),
        &notes,
    )
}

/// Vector PDF of the chosen pages and contents (core `pdf_export::prepare`, `pdf_overlay::export_vector_with`).
fn export_vector(
    ed: &Editor,
    request: &export_dialog::ExportRequest,
    glyph_json: &str,
) -> Result<Vec<u8>, String> {
    let o = &request.options;
    // A notebook that is exactly one PDF also works in the browser: Kritzel's content onto the original.
    if o.pdf_backgrounds && !o.covers {
        let file = ed.export_copy(&request.pages, o);
        if let Some(result) =
            kritzel_core::pdf_overlay::export_on_original(&file, Some(&text_render::pdf_fonts()))
        {
            return result;
        }
    }
    if let Some(reason) =
        kritzel_core::pdf_export::vector_blocker_for(&ed.file.meta, &request.pages, o)
    {
        // Image output does not exist in the browser yet.
        return Err(format!(
            "{reason} Im Browser geht die Bild-Ausgabe noch nicht; „PDF-Hintergründe“ ausschalten oder am Desktop exportieren."
        ));
    }
    let file = ed.export_copy(&request.pages, o);
    kritzel_core::pdf_overlay::export_vector_with(
        &file,
        &kritzel_core::pdf_overlay::VectorOptions {
            fonts: Some(text_render::pdf_fonts()),
            covers: o.covers,
            comments: o.comments,
            glyphs: Some(kritzel_core::diagram::Glyphs::from_json(glyph_json)),
        },
    )
}

#[cfg(test)]
mod config_tests {
    use super::Config;
    use serde_json::json;

    #[test]
    fn fresh_install_disables_prediction_scribble_and_tap_gestures_while_existing_configs_keep_them()
     {
        let fresh = Config::from_json(serde_json::Value::Null);
        assert!(!fresh.settings.pen_prediction_enabled());
        assert_eq!(fresh.settings.prediction_ms(false), 0);
        assert!(!fresh.settings.scribble_erase);
        assert!(!fresh.settings.finger_undo);
        assert!(!fresh.settings.finger_clipboard);
        assert!(!fresh.settings.double_tip_toggle);
        assert!(!fresh.settings.triple_tip_next_pen);
        assert_eq!(fresh.settings.ui_theme(), "atelier");

        let existing_classic = Config::from_json(json!({
            "settings": {
                "scribbleErase": true,
                "fingerUndo": true,
                "doubleTip": true,
                "tripleTipNextPen": true
            }
        }));
        assert!(existing_classic.settings.pen_prediction_enabled());
        assert_eq!(existing_classic.settings.prediction_ms(false), 60);
        assert!(existing_classic.settings.scribble_erase);
        assert!(existing_classic.settings.finger_undo);
        assert!(existing_classic.settings.double_tip_toggle);
        assert!(existing_classic.settings.triple_tip_next_pen);
        assert_eq!(existing_classic.settings.ui_theme(), "paper");

        let existing_explicit = Config::from_json(json!({
            "settings": { "penPrediction": false, "uiTheme": "sage" }
        }));
        assert!(!existing_explicit.settings.pen_prediction_enabled());
        assert_eq!(existing_explicit.settings.ui_theme(), "sage");
    }
}
