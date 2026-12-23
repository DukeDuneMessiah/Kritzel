//! Shared settings: keys and default values from the legacy Android AppSettings.kt.
//! Access tokens, intermediate OAuth state and relay keys stay with the platform adapter.
use crate::eraser::EraserMode;
use crate::model::{Extra, PageRef};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
pub fn normalize_json(json: &str) -> Result<String, String> {
    let mut settings: Settings = serde_json::from_str(json).map_err(|e| e.to_string())?;
    settings.pen_bindings = Some(settings.effective_bindings());
    serde_json::to_string(&settings).map_err(|e| e.to_string())
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PenBinding {
    #[serde(rename = "s")]
    pub signal: String,
    #[serde(rename = "a")]
    pub action: String,
    #[serde(rename = "h", default)]
    pub hold: bool,
    #[serde(flatten)]
    pub extra: Extra,
}
pub(crate) fn custom_colors<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<i64>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(match value {
        Value::String(s) => s
            .split(',')
            .filter_map(|v| v.parse::<i64>().ok())
            .map(|v| v as i32 as i64)
            .collect(),
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_i64)
            .map(|v| v as i32 as i64)
            .collect(),
        _ => vec![],
    })
}
fn pen_bindings<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<PenBinding>>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(match value {
        Value::String(s) => serde_json::from_str(&s).unwrap_or_default(),
        v => serde_json::from_value(v).unwrap_or_default(),
    }))
}
/// Shapes, ruler and the main magnet control are pinned by default.
pub const DEFAULT_RIBBON_DRAW_TOOLS: u16 = 0b111;

/// How the notebook or PDF alongside is read, independent of the main notebook (menu in its header bar).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SplitView {
    /// Pages below each other (`Some(true)`) or one at a time; `None` follows the main notebook.
    pub scroll: Option<bool>,
    /// Pinching and Ctrl + wheel only move the page.
    pub lock_zoom: bool,
    /// Moves up and down only.
    pub lock_sideways: bool,
    /// Alongside on the left instead of on the right.
    pub on_left: bool,
    /// Dark reading view: paper, PDF pages and ink with their lightness turned over (`paper::night`).
    pub dark: bool,
}

/// Default laser pointer color (0xRRGGBB).
pub const LASER_RED: u32 = 0xFF2D2D;

/// Laser pointer colors offered in the tool row and the settings: red, green, blue, orange, violet, pink.
pub const LASER_COLORS: [u32; 6] = [LASER_RED, 0x22C55E, 0x3B82F6, 0xFF8A00, 0xA855F7, 0xEC4899];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "showPerf")]
    pub show_perf: bool,
    /// Pages in the notebook: `"flip"` (page through, default) or `"scroll"` (continuous, see `scroll_view`).
    #[serde(rename = "pageView")]
    pub page_view: String,
    #[serde(rename = "endlessCanvasMode")]
    pub endless_canvas_mode: crate::endless::CanvasMode,
    #[serde(rename = "newNotesEndless")]
    pub new_notes_endless: bool,
    #[serde(rename = "stylusOnly")]
    pub stylus_only: bool,
    /// Selection bar (copy, delete …) like the legacy Android app at the top center of the surface (`true`, default)
    /// or directly above the selected element (`false`).
    #[serde(rename = "selectionBarTop")]
    pub selection_bar_top: bool,
    /// Preview of the notebook cards in the library: `same` (all the same size, page fit to width, default) or `format`
    /// (aspect ratio of the first page, the whole page is visible, cards of different heights).
    #[serde(rename = "libraryPreview")]
    pub library_preview: String,
    /// How the library shows the notebooks: `auto` (default: cards with a preview, a list for those who move
    /// through their notebooks with the notebook navigation of the Ribbon view), `cards` or `list` (user wish
    /// 2026-12-12: one library for both views, the way of showing it a choice). See [`Settings::library_list`].
    #[serde(rename = "libraryLayout")]
    pub library_layout: String,
    /// Size of the library cards and their preview: `small`, `medium` (default) or `large` (the size before).
    #[serde(rename = "libraryCardSize")]
    pub library_card_size: String,
    /// The start page in cards mode shows the row "Zuletzt geöffnet" (recently opened) at the top
    /// (default `true`); off, the start page shows only folders and notebooks.
    #[serde(rename = "libraryShowRecent")]
    pub library_show_recent: bool,
    /// Order of notebooks and folders in the library: `auto` (Ribbon view: same order as tabs, classic view:
    /// `modified-desc`) or an explicit choice like `tabs-asc`, `name-asc`, `modified-desc`.
    /// See [`Settings::effective_library_sort`] and [`crate::library_sort::SortOrder::parse`].
    #[serde(rename = "librarySort")]
    pub library_sort: String,
    /// Whether the user explicitly chose a library sort order in the sort menu. When `false`, the old serialized
    /// default `"modified-desc"` upgrades to the Ribbon tab order in Ribbon view.
    #[serde(rename = "librarySortChosen", default)]
    pub library_sort_chosen: bool,
    /// Lasso: `whole` (enclose fully), `half` (at least half, default like the legacy Android app) or `partly`
    /// (touching is enough). See [`crate::selection::LassoMode`].
    #[serde(rename = "lassoMode")]
    pub lasso_mode: String,
    /// Pen prediction (drawn piece ahead of the real tip). Off by default for new installations (`None` = off;
    /// existing desktop configs without this key keep it on via `Config::from_json`). See [`Settings::prediction_ms`].
    #[serde(rename = "penPrediction", skip_serializing_if = "Option::is_none")]
    pub pen_prediction: Option<bool>,
    /// Highest prediction time in milliseconds (10–80), default 60.
    #[serde(rename = "penPredictionMs")]
    pub pen_prediction_ms: u32,
    /// Frame presentation on the desktop (applies after a restart): `""` = without frame sync, lowest latency
    /// (default), `"mailbox"` = without tearing, the newest finished frame wins, `"vsync"` = every frame waits for the
    /// frame flip (calmest display, but up to one frame more lag). Extra field of the shared UI.
    #[serde(rename = "presentMode", skip_serializing_if = "String::is_empty")]
    pub present_mode: String,
    #[serde(rename = "shapeRecog")]
    pub shape_recognition: bool,
    /// Held shapes in a color of their own, for all or per family (GitHub #2, `shape_colors`).
    #[serde(rename = "shapeColors")]
    pub shape_colors: crate::shape_colors::ShapeColors,
    /// Look of new shapes from holding and the shape tool (user wish 2026-12-13, like Excalidraw): 0 clean, 1
    /// hand-drawn, 2 sketchy (`sketch`).
    #[serde(rename = "shapeSketch")]
    pub shape_sketch: u8,
    /// Brief, optional actions for sketches on empty paper and held angles.
    #[serde(rename = "chartSuggestions")]
    pub chart_suggestions: bool,
    #[serde(rename = "angleSuggestions")]
    pub angle_suggestions: bool,
    /// Formulas in coordinate systems show by themselves (2026-12-17): a filled area opens the chart's formula box
    /// with its integral, a chart in focus shows its "ƒ(x)" tab. Off: just drawing, formulas only on request.
    #[serde(rename = "chartFormulas")]
    pub chart_formulas: bool,
    /// New coordinate systems are lettered in print instead of handwriting; follows the "Aa" switch of a chart.
    #[serde(rename = "chartPrint")]
    pub chart_print: bool,
    /// Scribble back-and-forth over ink or shapes to erase them (GitHub #2(3)).
    #[serde(rename = "scribbleErase")]
    pub scribble_erase: bool,
    /// Minimum direction reversals (2..=5, default 4) before scribble-to-erase triggers.
    #[serde(rename = "scribbleEraseTurns")]
    pub scribble_erase_turns: u8,
    /// Math mode: adjust fraction bars, roots and underlines after the stroke (extra field of the shared UI;
    /// the legacy Android app does not know it and keeps it as an unknown field).
    #[serde(rename = "mathMode")]
    pub math_mode: bool,
    /// The user's own examples of math signs, as written by `stroke_template::TemplateSet::to_json` (empty: none
    /// taught). Local to the device; "Transfer settings" carries them along.
    #[serde(rename = "mathTemplates")]
    pub math_templates: String,
    /// Schematic mode: pen strokes from a connection become wires, wires follow moved components.
    #[serde(rename = "schematicMode")]
    pub schematic_mode: bool,
    #[serde(rename = "sideButtonEraser")]
    pub side_button_eraser: bool,
    /// Hovering pen: small, semi-transparent symbol of the tool (pen, eraser, lasso) next to the
    /// pen tip (extra field of the shared UI; the legacy Android app keeps it as an unknown field).
    /// Stored as `hoverToolIcon` since 2026-12-12: on the PC it is off by default (user wish: only the dot while
    /// hovering, as before the icon came to the PC stylus); the old key `hoverMarker` defaulted to on everywhere and
    /// is no longer read, so existing PC installations start without the icon again. The tablet keeps it on.
    #[serde(rename = "hoverToolIcon")]
    pub hover_marker: bool,
    /// Hovering pen: the small ring (ink dot) under the pen tip where the stroke will begin (user wish 2026-12-01:
    /// can be turned off).
    #[serde(rename = "hoverDot")]
    pub hover_dot: bool,
    /// Hovering pen: look of the marker under the tip (user wish 2026-12-10, "custom hover pointer styles"):
    /// `ring` (ring in stroke width with a center dot, the default), `dot` (only a small dot) or `cross`
    /// (thin crosshair). Unknown values count as `ring`.
    #[serde(rename = "hoverStyle")]
    pub hover_style: String,
    /// Hovering pen: opacity of the hover dot and tool icon in percent (15–100, default 100).
    #[serde(rename = "hoverOpacity")]
    pub hover_opacity: u8,
    /// Progress ring at the pen tip while holding (shape recognition, pen wheel). Off: holding works the same,
    /// only the ring is not drawn (user wish 2026-12-11).
    #[serde(rename = "holdAnimation")]
    pub hold_animation: bool,
    /// Show compact text labels under ribbon/toolbar icons to help learn what each icon does (GitHub #2(11)).
    #[serde(rename = "showIconLabels")]
    pub show_icon_labels: bool,
    #[serde(rename = "ribbonDrawTools")]
    pub ribbon_draw_tools: u16,
    /// Pen effects (`ink_style`): `"off"`, `"subtle"` (default) or `"strong"`. Extra field of the shared
    /// UI; the legacy Android app shows the smooth stroke and keeps the field.
    #[serde(rename = "inkStyle")]
    pub ink_style: String,
    /// Fountain pen: ink dot at the stroke end too, only visible on lift-off (`ink_style::set_end_dot`).
    #[serde(rename = "inkEndDot")]
    pub ink_end_dot: bool,
    #[serde(rename = "doubleTip")]
    pub double_tip_toggle: bool,
    #[serde(rename = "tripleTipNextPen")]
    pub triple_tip_next_pen: bool,
    #[serde(rename = "fingerUndo")]
    pub finger_undo: bool,
    #[serde(rename = "smoothing")]
    pub smoothing: i32,
    #[serde(rename = "autoBackup")]
    pub auto_backup: bool,
    #[serde(rename = "backupToCloud")]
    pub backup_to_cloud: bool,
    #[serde(rename = "lastCloudBackup")]
    pub last_cloud_backup: i64,
    /// Folder of the weekly cloud backup, from the top of the cloud (empty: `Kritzel/_backup`).
    #[serde(rename = "cloudBackupFolder")]
    pub cloud_backup_folder: String,
    #[serde(rename = "lastBackup")]
    pub last_backup: i64,
    #[serde(rename = "penAction")]
    pub pen_action: String,
    #[serde(rename = "palette")]
    pub palette_index: i32,
    #[serde(rename = "eraserSpeedGrow")]
    pub eraser_speed_grow: bool,
    /// The eraser deletes touched text boxes. Off (default since 2026-11-30, user wish): text boxes stay; they are
    /// then deleted via the selection. Extra field of the shared UI.
    #[serde(rename = "eraserErasesText")]
    pub eraser_erases_text: bool,
    /// Eraser filter (user request 2026-11-30, like Goodnotes): the eraser ignores ink of pens, pencil or marker, or
    /// study tape, when switched off. All on by default.
    #[serde(rename = "eraserErasesPens")]
    pub eraser_erases_pens: bool,
    #[serde(rename = "eraserErasesPencil")]
    pub eraser_erases_pencil: bool,
    #[serde(rename = "eraserErasesMarker")]
    pub eraser_erases_marker: bool,
    #[serde(rename = "eraserErasesTape")]
    pub eraser_erases_tape: bool,
    /// After an eraser stroke, back to the tool used before (Goodnotes "Auto-Deselect"). Off by default.
    #[serde(rename = "eraserAutoDeselect")]
    pub eraser_auto_deselect: bool,
    /// Classic view with the tool row at the top ("Werkzeugzeile oben", user request 2026-11-30; the third tile under
    /// Settings › Darstellung › Anordnung): pen, marker and eraser get a second row with three presets and the colors;
    /// the selection bar then always sits at the selection. The key keeps its old name for existing settings.
    #[serde(rename = "goodnotesStyle")]
    pub goodnotes_style: bool,
    /// Presets of that row (`tool_bar`).
    #[serde(rename = "toolBar")]
    pub tool_bar: crate::tool_bar::ToolBarPresets,
    /// Favorites column ("Gespeicherte Stifte") shown in the classic view; remembered across tabs and restarts.
    #[serde(rename = "showFavorites")]
    pub show_favorites: bool,
    /// Side of the favorites bar in the classic view: left, right or bottom (`toolbar::FavSide`).
    #[serde(rename = "favoritesSide")]
    pub favorites_side: crate::toolbar::FavSide,
    /// Page sidebar (page bar) shown; remembered across tabs and restarts (user wish 2026-12-01).
    #[serde(rename = "showPageBar")]
    pub show_page_bar: bool,
    /// Lasso as a rectangle instead of a free outline (tool row of the lasso).
    #[serde(rename = "lassoRect")]
    pub lasso_rect: bool,
    /// What the lasso selects (`selection::SelectFilter`); all on by default.
    #[serde(rename = "selectHandwriting")]
    pub select_handwriting: bool,
    #[serde(rename = "selectMarker")]
    pub select_marker: bool,
    #[serde(rename = "selectShapes")]
    pub select_shapes: bool,
    #[serde(rename = "selectText")]
    pub select_text: bool,
    #[serde(rename = "selectImages")]
    pub select_images: bool,
    #[serde(rename = "selectOther")]
    pub select_other: bool,
    /// The lasso also takes study tape (user wish 2026-12-12, like the eraser's "Abdeckband").
    #[serde(rename = "selectTape")]
    pub select_tape: bool,
    /// Defaults for new text boxes (tool row of the text tool): size in points, color (ARGB), bold, italic,
    /// alignment ("left", "center", "right"). The font is `textFont`.
    #[serde(rename = "textSize")]
    pub text_size: f64,
    #[serde(rename = "textColor")]
    pub text_color: i64,
    #[serde(rename = "textBold")]
    pub text_bold: bool,
    #[serde(rename = "textItalic")]
    pub text_italic: bool,
    #[serde(rename = "textUnderline")]
    pub text_underline: bool,
    #[serde(rename = "textStrike")]
    pub text_strike: bool,
    #[serde(rename = "textAlign")]
    pub text_align: String,
    /// Laser pointer: a fading line (default) or only a dot.
    #[serde(rename = "laserLine")]
    pub laser_line: bool,
    /// Laser pointer color (0xRRGGBB, default red), e.g. green or blue for online teaching (GitHub #2).
    #[serde(rename = "laserColor")]
    pub laser_color: u32,
    /// Look of the Goodnotes tool row: classic (light row) or modern (translucent bar with labels like the study
    /// bar).
    #[serde(rename = "toolRowModern")]
    pub tool_row_modern: bool,
    /// Snapping when drawing shapes and lines and when moving (user request, 2026-11-14). Off: everything free,
    /// also without guide lines and without the 0°/45°/90° lock. Extra field of the shared UI.
    #[serde(rename = "snapEnabled")]
    pub snap_enabled: bool,
    /// Snap radius in screen points (4 to 40, default 16): the larger, the stronger the pull.
    #[serde(rename = "snapRadius")]
    pub snap_radius: f64,
    /// Grid in page points to which shapes, line ends and moved objects snap where they snap to nothing
    /// else; 0 = no grid, -1 = the lines or dots of the page template (`snap::GRID_LIKE_PAPER`).
    #[serde(rename = "snapGrid")]
    pub snap_grid: f64,
    /// A line end attaching to another line also keeps to the grid (user request, 2026-11-26).
    #[serde(rename = "snapLineGrid")]
    pub snap_line_grid: bool,
    /// Part of the magnet: lines lock to 0°/45°/90°, held lines to 45°, the ruler to 15° steps.
    #[serde(rename = "snapAngle")]
    pub snap_angle: bool,
    /// Part of the magnet: snapping to connection points, corners, edges and line bodies of other objects, with
    /// guide lines and equal spacing. The grid stays its own setting (`snapGrid`).
    #[serde(rename = "snapObjects")]
    pub snap_objects: bool,
    /// Resizing with the selection handles keeps the opposite corner and snaps the dragged one to the grid (only counts
    /// while the magnet is on).
    #[serde(rename = "snapResize")]
    pub snap_resize: bool,
    /// Alignment guide lines (dashed, pink) when moving a selection: 0 = edges and centers, 1 = only centers (easy
    /// to hit), 2 = none.
    #[serde(rename = "snapGuides")]
    pub snap_guides: u8,
    /// Hold time in ms before "draw and hold" turns the stroke into a shape (150 to 1200, default 380 = Android).
    #[serde(rename = "holdDelay")]
    pub hold_delay: u64,
    /// Pen wheel: holding the pen still on one spot opens a ring of the favorite pens (extra field of the shared UI).
    #[serde(rename = "penWheel")]
    pub pen_wheel: bool,
    /// Dwell time in ms before the pen wheel opens (500 to 1500, default 800).
    #[serde(rename = "penWheelDelay")]
    pub pen_wheel_delay: u64,
    /// Classic header bar: tools that only sit in the expanded part (keys from [`crate::toolbar::TOOLS`]).
    /// Everything else always sits in the bar as far as space allows. Extra field of the shared UI.
    #[serde(rename = "toolbarMore", skip_serializing_if = "Vec::is_empty")]
    pub toolbar_more: Vec<String>,
    /// Own order of the classic header bar tools (keys of `toolbar::TOOLS`); empty = the standard order.
    #[serde(rename = "toolbarOrder", skip_serializing_if = "Vec::is_empty")]
    pub toolbar_order: Vec<String>,
    /// "Eigene Kopfzeile" (user wish 2026-12-01): only when on do `toolbarMore` and `toolbarOrder` apply and the
    /// settings show the header bar editor. Missing in older files: on if tools were already moved out.
    #[serde(rename = "customHeaderBar", skip_serializing_if = "Option::is_none")]
    pub custom_header_bar: Option<bool>,
    /// Pen sets as a JSON list (`pen_sets::PenSet`). Empty: the three old keys `presetsJson`,
    /// `presets1`, `presets2` apply. `presetSet` is the number of the active set.
    #[serde(rename = "penSets", skip_serializing_if = "String::is_empty")]
    pub pen_sets: String,
    /// Favorites bar: the hint "Halten: ändern" (hold: change) was followed (a favorite edited by holding) and is
    /// dropped.
    #[serde(rename = "favHintSeen", skip_serializing_if = "std::ops::Not::not")]
    pub fav_hint_seen: bool,
    /// Last chosen settings of the PDF export.
    #[serde(rename = "pdfExport")]
    pub pdf_export: crate::pdf_export::ExportOptions,
    #[serde(rename = "fingerClipboard")]
    pub finger_clipboard: bool,
    #[serde(rename = "tapAction")]
    pub tap_action: String,
    /// Clip via double tap or pen button: `true` stays on until triggered again (toggle),
    /// `false` ends after one frame (desktop, user request, 2026-11-09).
    #[serde(rename = "clipStays")]
    pub clip_stays: bool,
    /// Windows: the shortcut Ctrl+Alt+K starts a screen clip from every program while Kritzel runs. Linux binds
    /// `kritzel-desktop --screen-clip` to a system shortcut instead (`screen_clip.rs` in the desktop crate).
    #[serde(rename = "screenClipHotkey")]
    pub screen_clip_hotkey: bool,
    /// PDFs that are opened directly alongside start read-only (only view, highlight, clip).
    #[serde(rename = "pdfReadOnly")]
    pub pdf_read_only: bool,
    /// Reading options of the notebook or PDF alongside.
    #[serde(rename = "splitView")]
    pub split_view: SplitView,
    /// Page of a Markdown note: "edit", "read" or "both" next to each other.
    #[serde(rename = "markdownView")]
    pub markdown_view: String,
    /// Pressing the mouse on PDF text with a pen selects the text instead of drawing (like a PDF viewer; the
    /// pen still draws). User request 2026-11-19.
    #[serde(rename = "mouseSelectsPdfText")]
    pub mouse_selects_pdf_text: bool,
    /// The marker snaps to PDF text: drawn over text, the text is highlighted line by line in the marker color
    /// (switch in the marker menu, user request 2026-11-30). Off by default.
    #[serde(rename = "markerPdfText")]
    pub marker_pdf_text: bool,
    /// New markers merge where they overlap ("gleich") instead of intensifying (intensify); stored per stroke.
    #[serde(rename = "markerMerge")]
    pub marker_merge: bool,
    /// Language of the interface: "de", "en" or empty for the language of the system (2026-11-19).
    pub language: String,
    /// Own order of the notebook tabs (notebook IDs, `library::tab_order`).
    #[serde(rename = "tabOrder")]
    pub tab_order: Vec<String>,
    #[serde(rename = "darkMode")]
    pub dark_mode: i32,
    /// Visual theme style (`"atelier"` default for new installs, `"paper"` classic, `"sage"`, `"sunset"`), paired with
    /// `dark_mode`.
    #[serde(rename = "uiTheme", skip_serializing_if = "String::is_empty")]
    pub ui_theme: String,
    /// Ribbon view (header bar with pill tabs and ribbon) instead of the classic view. On by default for new
    /// installations; saved configs keep their stored `oneNoteLayout` value.
    #[serde(rename = "oneNoteLayout")]
    pub one_note_layout: bool,
    #[serde(rename = "showNotebookNavigation")]
    pub show_notebook_navigation: bool,
    /// The list of pages beside the sections of the navigation.
    #[serde(rename = "navigationPages")]
    pub navigation_pages: bool,
    /// User-chosen width of the section column in points (`0.0` = automatic).
    #[serde(rename = "navigationSectionsWidth", default)]
    pub navigation_sections_width: f32,
    /// User-chosen width of the page column in points (`0.0` = automatic).
    #[serde(rename = "navigationPagesWidth", default)]
    pub navigation_pages_width: f32,
    /// Window with the system's title bar instead of Kritzel's own (tabs in the title bar). Only for desktops
    /// where the own frame causes trouble; off by default (user decision 2026-11-23).
    #[serde(rename = "systemFrame")]
    pub system_frame: bool,
    /// Open notebooks of the classic view as tabs, in their order (file paths, local to this device).
    #[serde(rename = "openTabs")]
    pub open_tabs: Vec<String>,
    /// Groups of those tabs (`tab_groups`): name, color, collapsed and their tabs.
    #[serde(rename = "tabGroups")]
    pub tab_groups: Vec<crate::tab_groups::TabGroup>,
    /// Pinned tabs (notebook IDs in Ribbon view, file paths in Classic view); pinned tabs stay first and resist closing.
    #[serde(rename = "pinnedTabs")]
    pub pinned_tabs: Vec<String>,
    #[serde(rename = "penSignal")]
    pub pen_signal: String,
    #[serde(rename = "penSwipeUp")]
    pub pen_swipe_up: String,
    #[serde(rename = "penSwipeDown")]
    pub pen_swipe_down: String,
    #[serde(rename = "penSignalMode")]
    pub pen_signal_mode: String,
    #[serde(rename = "lastPen")]
    pub last_pen: String,
    #[serde(rename = "lastColor")]
    pub last_color: i32,
    #[serde(rename = "quickFolder")]
    pub quick_folder: String,
    #[serde(rename = "quickTemplate")]
    pub quick_template: String,
    /// Font of new text boxes: `sans`, `serif`, `mono` or `hand` (see `text::format::FontKey`).
    #[serde(rename = "textFont")]
    pub text_font: String,
    #[serde(rename = "quickFormat")]
    pub quick_format: String,
    #[serde(rename = "quickPenButton")]
    pub quick_pen_button: bool,
    #[serde(rename = "quickHint")]
    pub quick_hint: bool,
    #[serde(rename = "inkSearch")]
    pub ink_search: bool,
    #[serde(rename = "inkLangs")]
    pub ink_langs: String,
    #[serde(rename = "inkScanOnSearch")]
    pub ink_scan_on_search: bool,
    #[serde(rename = "inkFakeTime")]
    pub ink_fake_time: bool,
    #[serde(rename = "quickHintDay")]
    pub quick_hint_day: i64,
    #[serde(rename = "markerSquare")]
    pub marker_square: bool,
    #[serde(rename = "lastWidth")]
    pub last_width: f64,
    /// Line style of the last pen (0 solid … 3 dash-dot), so a dotted pen is still the chosen one after a restart.
    #[serde(rename = "lastDash")]
    pub last_dash: i64,
    #[serde(rename = "lastCoverColor")]
    pub last_cover_color: i32,
    /// Look of the tape: 0 washi, 1 plain, 2 marker tape, 3 dotted (2026-12-12). Older apps draw 3 like a marker tape.
    #[serde(rename = "coverStyle")]
    pub cover_style: i32,
    #[serde(rename = "lastEraserPixel")]
    pub last_eraser_pixel: bool,
    #[serde(rename = "lastEraserMode", skip_serializing_if = "Option::is_none")]
    pub last_eraser_mode: Option<EraserMode>,
    #[serde(rename = "presets")]
    pub presets_json: String,
    #[serde(rename = "presetSet")]
    pub preset_set: i32,
    #[serde(rename = "eraserRadius")]
    pub eraser_radius: f64,
    #[serde(rename = "odClientId")]
    pub one_drive_client_id: String,
    #[serde(rename = "odAccount")]
    pub one_drive_account: String,
    #[serde(rename = "odAutoSync")]
    pub auto_sync: bool,
    /// New Android app and PC: store finished PDFs of the notebooks in OneDrive: `tree` (the app's folder structure
    /// like the legacy Android app), `flat` (all directly in "Kritzel") or `off`.
    #[serde(rename = "odPdfMode")]
    pub one_drive_pdf_mode: String,
    /// Regenerate PDFs on every upload of a notebook (otherwise only if there is none yet).
    #[serde(rename = "odPdfAlways")]
    pub one_drive_pdf_always: bool,
    #[serde(rename = "odLastSync")]
    pub last_sync_time: i64,
    #[serde(rename = "taskDocId")]
    pub task_doc_id: String,
    #[serde(rename = "taskPage")]
    pub task_page: i32,
    #[serde(rename = "relayUrl")]
    pub relay_url: String,
    #[serde(rename = "pendingOpen")]
    pub pending_open: String,
    #[serde(rename = "insertedClips")]
    pub inserted_clips: String,
    #[serde(rename = "solveTemplate")]
    pub solve_template: String,
    #[serde(rename = "solveSpacing")]
    pub solve_spacing_mm: f64,
    #[serde(rename = "taskRemoveBg")]
    pub task_remove_bg: bool,
    #[serde(rename = "stackNotebookFront")]
    pub stack_notebook_front: bool,
    #[serde(rename = "glyphSkipped")]
    pub glyph_skipped: bool,
    #[serde(rename = "glyphJson")]
    pub glyph_json: String,
    #[serde(rename = "presetsVersion")]
    pub presets_version: i32,
    #[serde(rename = "showComments")]
    pub show_comments: bool,
    #[serde(rename = "commentColor")]
    pub comment_color: i32,
    /// Names for comment colors ("RRGGBB" -> "Frage"): colors stay free, a named color is a category
    /// (`comments::color_name`, user decision 2026-11-23). For all notebooks.
    #[serde(rename = "commentColorNames")]
    pub comment_color_names: std::collections::BTreeMap<String, String>,
    #[serde(rename = "commentMargin")]
    pub comment_margin: bool,
    /// Small, faint lock on every locked object; otherwise it only appears when pointing and selecting.
    #[serde(rename = "lockBadge")]
    pub lock_badge: bool,
    #[serde(rename = "exportComments")]
    pub export_comments: bool,
    #[serde(rename = "bugReports")]
    pub bug_reports: bool,
    #[serde(rename = "bugSeq")]
    pub bug_seq: i32,
    #[serde(rename = "presets1")]
    pub presets1: String,
    #[serde(rename = "presets2")]
    pub presets2: String,
    /// Colors of the first custom palette ("Eigene", custom), as the legacy Android app knows them. With several custom
    /// palettes a mirror of `custom_palettes[0]`, so older versions and the legacy Android app still see the same
    /// colors.
    #[serde(rename = "customColors", deserialize_with = "custom_colors")]
    pub custom_colors: Vec<i64>,
    /// Former own pen colors of the Goodnotes tool row, apart from the palette (2026-12-01 to 2026-12-10). Only read:
    /// [`Settings::migrate_extra_colors`] moves them into a custom palette and empties the list. Signed ARGB.
    #[serde(rename = "extraColors")]
    pub extra_colors: Vec<i64>,
    /// Palette of the marker (user wish 2026-12-10: other colors for markers than for pens), numbered like
    /// `palette_index`. `None` = the pens' palette. Extra field of the shared UI. See [`crate::palette`].
    #[serde(rename = "markerPalette", skip_serializing_if = "Option::is_none")]
    pub marker_palette_index: Option<i32>,
    /// Palette of the text boxes (user wish 2026-12-11), numbered like `palette_index`. `None` = the pens' palette.
    /// Extra field of the shared UI. See [`crate::palette`].
    #[serde(rename = "textPalette", skip_serializing_if = "Option::is_none")]
    pub text_palette_index: Option<i32>,
    /// Palette of the cover tape (user wish 2026-12-11), numbered like `palette_index`. `None` = the pens' palette.
    /// Extra field of the shared UI. See [`crate::palette`].
    #[serde(rename = "tapePalette", skip_serializing_if = "Option::is_none")]
    pub tape_palette_index: Option<i32>,
    /// Palette of the folder colors (user wish 2026-12-10), numbered like `palette_index`. `None` = the built-in
    /// folder colors. Only the display changes, the stored folder colors stay. See [`crate::folders::base_rgb`].
    #[serde(rename = "folderPalette", skip_serializing_if = "Option::is_none")]
    pub folder_palette_index: Option<i32>,
    /// Palette of the comment colors (user wish 2026-12-12), numbered like `palette_index`. `None` = the built-in
    /// comment colors ([`crate::comments::PALETTE`]). Stored comment colors stay as they are. See [`crate::palette`].
    #[serde(rename = "commentPalette", skip_serializing_if = "Option::is_none")]
    pub comment_palette_index: Option<i32>,
    /// "Verschiedene Paletten": marker, text boxes, tape, folders and comments use their own palettes. Off: marker,
    /// text boxes and tape use the pens' palette, folders and comments their built-in colors; the choices stay stored
    /// for the next time. `None` (never
    /// switched) = on if the marker already has its own palette. See [`Settings::separate_palettes`].
    #[serde(rename = "separatePalettes", skip_serializing_if = "Option::is_none")]
    pub separate_palettes_on: Option<bool>,
    /// All custom palettes with names (extra field of the shared UI). Empty = only `custom_colors` as "Eigene".
    /// Selection via `palette_index` = `palette::CUSTOM_INDEX` + number. See [`crate::palette`].
    #[serde(rename = "customPalettes", skip_serializing_if = "Vec::is_empty")]
    pub custom_palettes: Vec<crate::palette::CustomPalette>,
    #[serde(rename = "penBindings", deserialize_with = "pen_bindings")]
    pub pen_bindings: Option<Vec<PenBinding>>,
    /// How quickly the second press of a double click must follow (ms); the single press waits this long too.
    #[serde(rename = "penDoubleClickMs")]
    pub pen_double_click_ms: u32,
    /// Subfolder for notebooks that newly linked subject folders get (desktop), e.g. `00_Kritzel`.
    #[serde(rename = "notebookSubfolder")]
    pub notebook_subfolder: String,
    /// Notebooks in subject storage locations are named after their title (`Serie 3.kritzel`) instead of their ID
    /// (desktop).
    #[serde(rename = "fileNamesFromTitles")]
    pub file_names_from_titles: bool,
    #[serde(flatten)]
    pub extra: Extra,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            show_perf: false,
            page_view: "flip".into(),
            endless_canvas_mode: Default::default(),
            new_notes_endless: false,
            pen_prediction: None,
            pen_prediction_ms: 60,
            present_mode: String::new(),
            stylus_only: true,
            selection_bar_top: true,
            library_preview: "same".into(),
            library_layout: "auto".into(),
            library_card_size: "medium".into(),
            library_show_recent: true,
            library_sort: "auto".into(),
            library_sort_chosen: false,
            lasso_mode: "half".into(),
            shape_recognition: true,
            shape_colors: Default::default(),
            shape_sketch: 0,
            chart_suggestions: true,
            angle_suggestions: true,
            chart_formulas: true,
            chart_print: false,
            scribble_erase: false,
            scribble_erase_turns: crate::scribble_erase::DEFAULT_TURNS,
            math_mode: false,
            math_templates: String::new(),
            schematic_mode: false,
            side_button_eraser: true,
            hover_marker: cfg!(target_os = "android"),
            hover_dot: true,
            hover_style: "ring".into(),
            hover_opacity: 100,
            hold_animation: true,
            show_icon_labels: false,
            ribbon_draw_tools: DEFAULT_RIBBON_DRAW_TOOLS,
            ink_style: "subtle".into(),
            ink_end_dot: true,
            double_tip_toggle: false,
            triple_tip_next_pen: false,
            finger_undo: false,
            smoothing: 1,
            auto_backup: true,
            backup_to_cloud: true,
            last_cloud_backup: 0,
            cloud_backup_folder: String::new(),
            last_backup: 0,
            pen_action: "ERASER".into(),
            palette_index: 0,
            eraser_speed_grow: true,
            eraser_erases_text: false,
            eraser_erases_pens: true,
            eraser_erases_pencil: true,
            eraser_erases_marker: true,
            eraser_erases_tape: true,
            eraser_auto_deselect: false,
            goodnotes_style: false,
            tool_bar: Default::default(),
            show_favorites: true,
            favorites_side: Default::default(),
            show_page_bar: true,
            lasso_rect: false,
            select_handwriting: true,
            select_marker: true,
            select_shapes: true,
            select_text: true,
            select_images: true,
            select_other: true,
            select_tape: true,
            text_size: 16.0,
            text_color: 0xFF1A_1A1A_u32 as i32 as i64,
            text_bold: false,
            text_italic: false,
            text_underline: false,
            text_strike: false,
            text_align: "left".into(),
            laser_line: true,
            laser_color: LASER_RED,
            tool_row_modern: false,
            snap_enabled: true,
            snap_radius: 16.0,
            snap_grid: 0.0,
            snap_line_grid: true,
            snap_angle: true,
            snap_objects: true,
            snap_resize: true,
            snap_guides: 0,
            hold_delay: crate::shape_hold::DEFAULT_HOLD_MS,
            pen_wheel: false,
            pen_wheel_delay: 800,
            toolbar_more: vec![],
            toolbar_order: vec![],
            custom_header_bar: None,
            pen_sets: String::new(),
            fav_hint_seen: false,
            pdf_export: Default::default(),
            finger_clipboard: false,
            tap_action: "ERASER".into(),
            clip_stays: true,
            screen_clip_hotkey: true,
            pdf_read_only: false,
            split_view: SplitView::default(),
            markdown_view: "both".into(),
            mouse_selects_pdf_text: true,
            marker_pdf_text: false,
            marker_merge: false,
            language: String::new(),
            tab_order: Vec::new(),
            dark_mode: 0,
            ui_theme: "atelier".into(),
            // The Ribbon view is the default for new installations.
            one_note_layout: true,
            show_notebook_navigation: false,
            navigation_pages: true,
            navigation_sections_width: 0.0,
            navigation_pages_width: 0.0,
            system_frame: false,
            open_tabs: Vec::new(),
            tab_groups: Vec::new(),
            pinned_tabs: Vec::new(),
            pen_signal: "".into(),
            pen_swipe_up: "".into(),
            pen_swipe_down: "".into(),
            pen_signal_mode: "TOGGLE".into(),
            last_pen: "BALLPOINT".into(),
            last_color: 0xFF14161Au32 as i32,
            quick_folder: "Schnelle Notizen".into(),
            quick_template: "BLANK".into(),
            text_font: "sans".into(),
            quick_format: "A4_P".into(),
            quick_pen_button: true,
            quick_hint: true,
            ink_search: false,
            ink_langs: "de".into(),
            ink_scan_on_search: true,
            ink_fake_time: false,
            quick_hint_day: 0,
            marker_square: false,
            last_width: 2.0,
            last_dash: 0,
            last_cover_color: 0xFF2F6BFFu32 as i32,
            cover_style: 2,
            last_eraser_pixel: false,
            last_eraser_mode: None,
            presets_json: "".into(),
            preset_set: 0,
            eraser_radius: 10.,
            one_drive_client_id: "".into(),
            one_drive_account: "".into(),
            auto_sync: true,
            one_drive_pdf_mode: "tree".into(),
            one_drive_pdf_always: true,
            last_sync_time: 0,
            task_doc_id: "".into(),
            task_page: 0,
            relay_url: "https://planerov.duckdns.org/relay".into(),
            pending_open: "".into(),
            inserted_clips: "".into(),
            solve_template: "GRID".into(),
            solve_spacing_mm: 5.,
            task_remove_bg: true,
            stack_notebook_front: true,
            glyph_skipped: false,
            glyph_json: "".into(),
            presets_version: 0,
            show_comments: true,
            comment_color: crate::comments::DEFAULT_COLOR as i32,
            comment_color_names: Default::default(),
            comment_margin: true,
            // Tablet: on (no pointer to point with); PC: off, there the lock appears when pointing and selecting.
            lock_badge: cfg!(target_os = "android"),
            export_comments: true,
            bug_reports: false,
            bug_seq: 0,
            presets1: String::new(),
            presets2: String::new(),
            custom_colors: vec![],
            extra_colors: vec![],
            marker_palette_index: None,
            text_palette_index: None,
            tape_palette_index: None,
            folder_palette_index: None,
            comment_palette_index: None,
            separate_palettes_on: None,
            custom_palettes: vec![],
            pen_bindings: None,
            pen_double_click_ms: crate::pen_shortcuts::DOUBLE_CLICK_MS as u32,
            notebook_subfolder: "00_Kritzel".into(),
            file_names_from_titles: true,
            extra: Default::default(),
        }
    }
}
/// Kind marker of a settings file ([`Settings::export_json`]).
pub const SETTINGS_FILE_KIND: &str = "kritzel-settings";

/// Settings that belong to this device, its accounts or its open state: never written to a settings file and never
/// taken over from one (open tabs are file paths of this device, the account and sync times belong to its sign-in).
const DEVICE_KEYS: &[&str] = &[
    "openTabs",
    "tabGroups",
    "pinnedTabs",
    "presentMode",
    // The own or the system title bar is chosen against trouble with one desktop (Wayland, Windows): it belongs to
    // this machine, not to the person (review 2026-12-12).
    "systemFrame",
    "odClientId",
    "odAccount",
    "odLastSync",
    "lastCloudBackup",
    "lastBackup",
    "relayUrl",
    "pendingOpen",
    "taskDocId",
    "taskPage",
    "quickFolder",
    "insertedClips",
    "bugReports",
    "bugSeq",
    "inkFakeTime",
    "quickHintDay",
];

impl Settings {
    /// Settings from the short-lived separate Workspace view (`goodnotesView`, 2026-12-17) open in the classic view
    /// with the top tool row, which replaced it; its stored copy of the other view's settings is dropped.
    pub fn migrate_removed_views(&mut self) {
        let workspace = self.extra.remove("goodnotesView");
        self.extra.remove("inactiveViewOptions");
        if workspace.and_then(|v| v.as_bool()) == Some(true) && !self.one_note_layout {
            self.goodnotes_style = true;
        }
    }

    pub fn eraser_mode(&self) -> EraserMode {
        self.last_eraser_mode.unwrap_or(if self.last_eraser_pixel {
            EraserMode::Pixel
        } else {
            EraserMode::Stroke
        })
    }

    pub fn set_eraser_mode(&mut self, mode: EraserMode) {
        self.last_eraser_mode = Some(mode);
        // Older versions can still open these settings and use their closest mode.
        self.last_eraser_pixel = mode != EraserMode::Stroke;
    }

    /// Whether the library lists the notebooks in rows instead of cards with a preview ([`Self::library_layout`]).
    pub fn library_list(&self) -> bool {
        match self.library_layout.as_str() {
            "list" => true,
            "cards" => false,
            _ => self.one_note_layout && self.show_notebook_navigation,
        }
    }

    /// Effective notebook order in the library. In Ribbon view, follows the Ribbon tab order (`SortKey::Tabs`) by
    /// default — also for existing configs that only persisted the old `"modified-desc"` default — until the user
    /// explicitly chooses another order in the library sort menu (`library_sort_chosen`).
    pub fn effective_library_sort(&self) -> crate::library_sort::SortOrder {
        use crate::library_sort::{SortKey, SortOrder};
        if !self.library_sort_chosen
            && self.one_note_layout
            && (self.library_sort.is_empty()
                || self.library_sort == "auto"
                || self.library_sort == "modified-desc")
        {
            return SortOrder {
                key: SortKey::Tabs,
                ascending: true,
            };
        }
        if self.library_sort.is_empty() || self.library_sort == "auto" {
            return SortOrder::default();
        }
        SortOrder::parse(&self.library_sort)
    }

    /// All settings as a small file to keep or to move to another device (GitHub #2: "Can my custom settings be
    /// imported too in data backup?"). Without the entries of this device ([`DEVICE_KEYS`]).
    pub fn export_json(&self) -> Result<String, String> {
        let mut settings = serde_json::to_value(self).map_err(|e| e.to_string())?;
        if let Some(map) = settings.as_object_mut() {
            for key in DEVICE_KEYS {
                map.remove(*key);
            }
        }
        serde_json::to_string_pretty(&serde_json::json!({
            "kind": SETTINGS_FILE_KIND,
            "version": 1,
            "settings": settings,
        }))
        .map_err(|e| e.to_string())
    }

    /// Takes over the settings of a file from [`Self::export_json`]; the entries of this device stay. Returns the
    /// number of settings read. Nothing changes if the file is not a settings file or a value does not fit.
    pub fn import_json(&mut self, text: &str) -> Result<usize, String> {
        const NOT_SETTINGS: &str = "Das ist keine Kritzel-Einstellungsdatei.";
        let file: Value = serde_json::from_str(text).map_err(|_| NOT_SETTINGS.to_string())?;
        let incoming = file
            .get("settings")
            .and_then(Value::as_object)
            .filter(|_| file.get("kind").and_then(Value::as_str) == Some(SETTINGS_FILE_KIND))
            .ok_or_else(|| NOT_SETTINGS.to_string())?;
        let mut merged = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        let map = merged
            .as_object_mut()
            .ok_or_else(|| NOT_SETTINGS.to_string())?;
        let mut taken = 0;
        for (key, value) in incoming {
            if !DEVICE_KEYS.contains(&key.as_str()) {
                map.insert(key.clone(), value.clone());
                taken += 1;
            }
        }
        *self = serde_json::from_value(merged).map_err(|_| {
            "Die Einstellungsdatei passt nicht zu dieser Kritzel-Version.".to_string()
        })?;
        Ok(taken)
    }

    /// Whether the own header bar (`toolbarMore`, `toolbarOrder`) applies; see `custom_header_bar`.
    pub fn custom_header(&self) -> bool {
        self.custom_header_bar
            .unwrap_or(!self.toolbar_more.is_empty())
    }

    /// Font for new text boxes; `None` = default font (sans serif), anything unknown likewise.
    pub fn text_font(&self) -> Option<crate::text::format::FontKey> {
        crate::text::format::FontKey::parse(&self.text_font)
            .filter(|f| *f != crate::text::format::FontKey::Sans)
    }

    /// Time window of a pen button double click in milliseconds (150 to 1000).
    pub fn double_click_ms(&self) -> u64 {
        u64::from(self.pen_double_click_ms.clamp(
            crate::pen_shortcuts::DOUBLE_CLICK_MIN_MS as u32,
            crate::pen_shortcuts::DOUBLE_CLICK_MAX_MS as u32,
        ))
    }

    /// Whether pen prediction is enabled (`false` by default for new installations).
    pub fn pen_prediction_enabled(&self) -> bool {
        self.pen_prediction.unwrap_or(false)
    }

    /// Effective prediction time in milliseconds, 0 = off.
    pub fn prediction_ms(&self, _browser: bool) -> u32 {
        if self.pen_prediction_enabled() {
            self.pen_prediction_ms.clamp(10, 80)
        } else {
            0
        }
    }

    pub fn patch(&mut self, patch: Value) -> Result<(), String> {
        let patch = patch
            .as_object()
            .ok_or("Einstellungsänderung ist kein Objekt.")?;
        let mut value = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        value
            .as_object_mut()
            .ok_or("Ungültige Einstellungen.")?
            .extend(patch.clone());
        let next =
            serde_json::from_value(value).map_err(|e| format!("Ungültige Einstellung: {e}"))?;
        *self = next;
        Ok(())
    }
    pub fn effective_bindings(&self) -> Vec<PenBinding> {
        if let Some(bindings) = &self.pen_bindings {
            return bindings.clone();
        }
        let mut bindings = vec![];
        let mut add = |signal: &str, action: &str, hold: bool| {
            if !signal.is_empty() {
                bindings.push(PenBinding {
                    signal: signal.into(),
                    action: action.into(),
                    hold,
                    extra: Default::default(),
                })
            }
        };
        add(
            &self.pen_signal,
            &self.pen_action,
            self.pen_signal_mode == "HOLD",
        );
        add(&self.pen_swipe_up, "COPY", false);
        add(&self.pen_swipe_down, "PASTE", false);
        bindings
    }
    pub fn last_ink_color(&self) -> i32 {
        if self.last_color == 0xff1a1a1au32 as i32 {
            0xff14161au32 as i32
        } else {
            self.last_color
        }
    }
    pub fn preset_set_index(&self) -> usize {
        self.preset_set.clamp(0, self.pen_set_count() as i32 - 1) as usize
    }
    /// Source text of the active set, only for detecting changes.
    pub fn preset_json(&self) -> &str {
        if self.has_pen_sets() {
            return &self.pen_sets;
        }
        match self.preset_set_index() {
            1 => &self.presets1,
            2 => &self.presets2,
            _ => &self.presets_json,
        }
    }

    pub fn theme(&self) -> &'static str {
        match self.dark_mode {
            1 => "light",
            2 => "dark",
            _ => "system",
        }
    }

    pub fn ui_theme(&self) -> &'static str {
        match self.ui_theme.as_str() {
            "paper" => "paper",
            "sage" => "sage",
            "sunset" => "sunset",
            _ => "atelier",
        }
    }
    pub fn smoothing_level(&self) -> u8 {
        self.smoothing.clamp(0, 3) as u8
    }
    pub fn quick_page(&self, id: String) -> PageRef {
        let (w, h) = match self.quick_format.as_str() {
            "A4_L" => (842., 595.),
            "A5_P" => (420., 595.),
            "A5_L" => (595., 420.),
            _ => (595., 842.),
        };
        PageRef {
            id,
            w,
            h,
            tpl: self.quick_template.clone(),
            endless: None,
            extra: Default::default(),
        }
    }
}
