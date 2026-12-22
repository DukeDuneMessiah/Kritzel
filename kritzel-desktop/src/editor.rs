//! Editor, 1:1 after the Android app (`EditorScreen.kt`, `EditorToolbar.kt`: TopAppBar with PenBar, ToolRail, FavPanel,
//! PageStrip). Drawing, erasing, hand, colors, widths, undo, pages. More tools follow per the port list.

use crate::icons::Icons;
use crate::ink;
use crate::library::now_ms;
use crate::pen::{PenFrame, PenInput, Phase, Source};
use crate::render;
use crate::theme::AppMenu;
use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};
use kritzel_core::KritzelFile;
use kritzel_core::eraser::EraserMode;
use kritzel_core::geom;
use kritzel_core::model::{Element, PageRef};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use web_time::Instant;

pub(crate) const ERASER_MODES: [EraserMode; 3] =
    [EraserMode::Standard, EraserMode::Pixel, EraserMode::Stroke];

fn eraser_mode_label(mode: EraserMode) -> &'static str {
    match mode {
        EraserMode::Standard => "Standardradierer",
        EraserMode::Pixel => "Präzisionsradierer",
        EraserMode::Stroke => "Strichradierer",
    }
}

pub(crate) fn eraser_mode_short_label(mode: EraserMode) -> &'static str {
    match mode {
        EraserMode::Standard => "Standard",
        EraserMode::Pixel => "Präzision",
        EraserMode::Stroke => "Strich",
    }
}

/// Look of the marker under the hovering pen tip (setting `hoverStyle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverStyle {
    /// Ring in the width the stroke will get, with a dot in the middle (default).
    Ring,
    /// Only a small dot where the stroke begins.
    Dot,
    /// Thin crosshair centered on the tip.
    Cross,
}

impl HoverStyle {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "dot" => Self::Dot,
            "cross" => Self::Cross,
            _ => Self::Ring,
        }
    }
}

#[path = "editor_table.rs"]
mod table;

/// Draw a table or chart from the core, for flows outside the editor (OneNote import).
pub(crate) fn rasterize_core(
    rendered: kritzel_core::linked_table::Rendered,
) -> Result<kritzel_core::onenote::Drawn, String> {
    table::rasterize(rendered)
}

/// Windowless visual check from other modules (OneNote import): set the view and paint the canvas.
#[cfg(test)]
impl Editor {
    pub(crate) fn qa_view(&mut self, zoom: f32, offset: Vec2) {
        self.zoom = zoom;
        self.offset = offset;
    }

    /// Are images still being decoded in the background?
    pub(crate) fn qa_images_busy(&self) -> bool {
        self.images.busy()
    }

    pub(crate) fn qa_canvas(&mut self, ui: &mut egui::Ui, th: &Theme) {
        self.canvas(
            ui,
            th,
            &crate::pen::PenFrame {
                samples: vec![],
                near: false,
            },
            false,
            true,
        );
    }
}
#[path = "editor_note_card.rs"]
mod note_card;
#[path = "editor_table_inline.rs"]
mod table_inline;
#[path = "editor_tools.rs"]
mod tools;
use tools::{ShapeChoice, ShapeDraft};
#[path = "editor_links.rs"]
mod links;
#[path = "editor_overflow.rs"]
mod overflow;
#[path = "editor_scroll.rs"]
mod scroll;
#[path = "editor_sel_bar.rs"]
mod sel_bar;
#[cfg(test)]
#[path = "editor_test_util.rs"]
mod test_util;
#[path = "editor_text.rs"]
mod text;
#[path = "editor_text_clipboard.rs"]
mod text_clipboard;
#[path = "editor_text_frame.rs"]
mod text_frame;
#[path = "editor_text_history.rs"]
mod text_history;
#[path = "editor_text_input.rs"]
mod text_input;
#[path = "editor_text_toolbar.rs"]
mod text_toolbar;
#[cfg(test)]
#[path = "editor_toolbar_tests.rs"]
mod toolbar_tests;
#[cfg(test)]
#[path = "editor_zoomed_out_tests.rs"]
mod zoomed_out_tests;
use text::{TextEdit, TextTap};
#[path = "editor_alignment.rs"]
mod alignment;
#[path = "editor_blocks.rs"]
mod blocks_ui;
#[path = "editor_chart_menus.rs"]
mod chart_menus;
#[path = "editor_chart.rs"]
mod chart_ui;
#[path = "editor_clip_bg.rs"]
mod clip_bg;
#[path = "editor_clipboard.rs"]
mod clipboard;
#[path = "editor_comment_list.rs"]
mod comment_list;
#[path = "editor_comment_margin.rs"]
mod comment_margin;
#[path = "editor_comment_numbers.rs"]
mod comment_numbers;
#[path = "editor_comment_page.rs"]
mod comment_page;
#[path = "editor_comment_tool.rs"]
mod comment_tool;
#[path = "editor_comments.rs"]
mod comments;
#[path = "editor_diagram.rs"]
mod diagram_ui;
#[cfg(not(target_arch = "wasm32"))]
#[path = "editor_export.rs"]
mod export;
#[path = "editor_geometry.rs"]
mod geometry_ui;
#[path = "editor_gestures.rs"]
mod gestures;
#[path = "editor_header_dialogs.rs"]
mod header_dialogs;
#[path = "editor_input.rs"]
mod input;
#[path = "editor_media.rs"]
mod media;
#[path = "editor_modes.rs"]
mod modes;
#[path = "editor_object_touch.rs"]
mod object_touch;
#[path = "editor_page_history.rs"]
mod page_history;
#[path = "editor_page_list.rs"]
mod page_list;
#[path = "editor_page_panel.rs"]
mod page_panel;
#[path = "editor_paint.rs"]
mod paint;
#[path = "editor_pdf_clip.rs"]
mod pdf_clip;
#[path = "editor_pdf_select.rs"]
mod pdf_select;
#[path = "editor_pen_actions.rs"]
mod pen_actions;
#[path = "editor_pen_sets.rs"]
mod pen_sets;
#[path = "editor_pointer.rs"]
mod pointer;
#[path = "editor_signal.rs"]
mod signal_ui;
/// The app menu rows, also for menus outside the editor (header bar, library); see docs/UI_STYLE.md.
pub(crate) use pointer::{
    menu_caption, menu_choice, menu_frame, menu_row, menu_row_marked, menu_separator, menu_width,
};
#[path = "editor_changes.rs"]
mod changes;
#[path = "editor_presets.rs"]
mod presets;
#[path = "editor_quick_clip.rs"]
mod quick_clip;
#[path = "editor_read_only.rs"]
mod read_only;
pub use changes::{ChangeMarks, ChangeStep};
#[path = "editor_ribbon.rs"]
mod ribbon;
#[path = "editor_task_picker.rs"]
mod task_picker;
#[path = "editor_zoom.rs"]
mod zoom;
pub(crate) use math::math_demo;
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use page_list::{PAGE_MENU_WIDTH, PageKind, PageListChoice, PagePlace};
pub use ribbon::Ribbon;
pub(crate) use ribbon::draw_toolbar_settings;
#[path = "editor_bookmarks.rs"]
mod bookmarks;
#[path = "editor_bucket.rs"]
mod bucket;
#[path = "editor_print_frames.rs"]
mod frame_edit;
#[path = "editor_handwriting.rs"]
pub(crate) mod handwriting;
#[path = "editor_laser.rs"]
mod laser;
#[path = "editor_math.rs"]
mod math;
#[path = "editor_page_templates.rs"]
mod page_templates;
#[path = "editor_pen_wheel.rs"]
mod pen_wheel;
#[path = "editor_presentation.rs"]
mod presentation;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "editor_readme_media.rs"]
mod readme_media;
#[path = "editor_search.rs"]
mod search;
#[path = "editor_shape_hold.rs"]
mod shape_hold;
#[path = "editor_split.rs"]
mod split;
#[path = "editor_teach.rs"]
mod teach;
pub(crate) use split::Split as AlongsidePdf;
#[path = "editor_study.rs"]
mod study;
#[path = "editor_tool_row.rs"]
mod tool_row;
#[path = "editor_view.rs"]
mod view;
#[path = "editor_wires.rs"]
mod wires;
use view::{CanvasFrame, View};

/// Highest tool identifier in [`Editor::rail`].
/// Tools of the classic header bar in their order; same order as `kritzel_core::toolbar::TOOLS`.
/// Saved pens and the page sidebar are in the "Ansicht" (view) menu, the modes behind one button (17), tape and study
/// mode behind one button (6; it shows the study mode while that is on).
const RAIL_ORDER: [u8; 12] = [11, 0, 1, 2, 3, 14, 5, 18, 19, 17, 6, 9];

/// Highlight of an anchored comment: area, color and the text box it follows.
/// Highlight of a comment: area, color, the text box it follows and the comment's id.
type CommentMark = (geom::Bounds, Color32, Option<String>, String);

/// Key of a header bar tool in the settings (`toolbarMore`).
fn rail_key(id: u8) -> &'static str {
    RAIL_ORDER
        .iter()
        .position(|i| *i == id)
        .map_or("", |i| kritzel_core::toolbar::TOOLS[i].0)
}
/// Icon of a header bar tool by its settings key (for the header bar editor in the settings).
pub(crate) fn header_tool_icon(key: &str) -> &'static str {
    kritzel_core::toolbar::TOOLS
        .iter()
        .position(|(k, _)| *k == key)
        .map_or("m_more", |i| Editor::rail_icon(RAIL_ORDER[i]))
}

/// Colors of the pen bar like `PEN_PALETTE` in the web app.
const PALETTE: [u32; 9] = kritzel_core::palette::STANDARD;
/// Margin above a page fitted to the width (as in the app); none in the full view.
const PAGE_TOP_MARGIN: f32 = 16.0;
/// egui memory key of the desktop stylus hover position (`PenInput::hover_pos`), set once per frame.
const STYLUS_HOVER_ID: &str = "kritzel_stylus_hover";
/// Page bar: hold still this long, then the finger or mouse drags the page (like an Android long press).
const STRIP_HOLD_S: f64 = 0.4;
/// Reorder a favorite: hold still this long, then drag; before that, dragging scrolls the list.
const FAV_LIFT_S: f64 = 0.4;
const FAV_LIFT_SLOP: f32 = 8.0;
/// Movement beyond which a press in the page bar scrolls instead of holding.
const STRIP_SLOP: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StripMode {
    Pending,
    Scroll,
    Reorder,
}

/// Press in the page bar.
#[derive(Clone, Copy, Debug)]
struct StripPress {
    /// Press with the finger: after the swipe the bar keeps going with momentum.
    touch: bool,
    /// Preview under the press (none: gap in between, only scroll).
    index: Option<usize>,
    origin: Pos2,
    time: f64,
    scroll_start: f32,
    mode: StripMode,
}

const PEN_STEPS: [f64; 10] = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0];
/// Marker widths of the slider. 14 is the default marker width (`hl_w`, pen presets): without it the slider stood at
/// the left end for a 14 marker and only reached 12 or 16 again (user report 2026-11-30).
/// Very thin markers (1.5 to 4) for underlining and fine marking (user wish 2026-12-02).
const MARKER_STEPS: [f64; 13] = [
    1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 14.0, 16.0, 20.0, 24.0, 30.0, 36.0,
];

/// Slider position of a width: the step it equals, otherwise the nearest one (preset widths outside the list), never
/// silently the first step.
fn step_index(steps: &[f64], width: f64) -> usize {
    steps
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - width).abs().total_cmp(&(*b - width).abs()))
        .map_or(0, |(i, _)| i)
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Hand,
    Pen(&'static str),
    Eraser,
    Lasso,
    Text,
    Shape,
    /// Laser pointer: a fading line or a dot, nothing is written (`editor_laser.rs`).
    Laser,
    /// Paint bucket: a tap fills the closed area around it with the pen color (`editor_bucket.rs`).
    Bucket,
}

struct Cached {
    view: (f32, f32, f32),
    shape: Shape,
    revision: u64,
    /// Number a comment marker was drawn with (bits of the `f64`), 0 for everything else.
    number: u64,
}

enum PageEdit {
    Elements(kritzel_core::history::ElementEdit),
    Study(Option<Vec<u8>>),
    /// Edit of another page (by id), e.g. ink a lasso took over from it (`editor_overflow`).
    Other(String, kritzel_core::history::ElementEdit),
    /// Several edits as one step (undone in reverse order).
    Group(Vec<PageEdit>),
}

impl From<kritzel_core::history::ElementEdit> for PageEdit {
    fn from(edit: kritzel_core::history::ElementEdit) -> Self {
        Self::Elements(edit)
    }
}

impl PageEdit {
    /// The step with the page it belongs to named: a step of "the current page" keeps reaching its page after the
    /// user moved on (undo history across page switches).
    fn on_page(self, page: &str) -> Self {
        match self {
            Self::Elements(edit) => Self::Other(page.to_owned(), edit),
            Self::Group(edits) => {
                Self::Group(edits.into_iter().map(|edit| edit.on_page(page)).collect())
            }
            named => named,
        }
    }

    /// The one named page this step changes; `None` for steps of the current page, of several pages or of the
    /// study data.
    fn page(&self) -> Option<&str> {
        match self {
            Self::Other(page, _) => Some(page),
            Self::Group(edits) => {
                let first = edits.first()?.page()?;
                edits[1..]
                    .iter()
                    .all(|edit| edit.page() == Some(first))
                    .then_some(first)
            }
            _ => None,
        }
    }

    fn apply(self, editor: &mut Editor) -> Self {
        match self {
            Self::Elements(edit) => Self::Elements(edit.apply(editor.elements_mut())),
            Self::Study(bytes) => Self::Study(editor.swap_study_data(bytes)),
            Self::Other(page, edit) => {
                let inverse = edit.apply(editor.other_page_elements_mut(&page));
                Self::Other(page, inverse)
            }
            // The inverses in reverse order: applying the result again redoes the steps in their order.
            Self::Group(edits) => {
                Self::Group(edits.into_iter().rev().map(|e| e.apply(editor)).collect())
            }
        }
    }
}

pub enum EdAction {
    Back,
    Settings,
    /// "Farbpalette bearbeiten" at a palette color of the tool row: the settings on the colors page.
    EditPalette,
    Split,
    /// Show the files of the subject folder on the right, to open a PDF alongside.
    SplitPdf,
    /// Choose a PDF via the system file picker (other location).
    SplitBrowse,
    /// Take a PDF into the storage location as a standalone Kritzel notebook and open it on the right.
    SplitPdfImport(PathBuf),
    /// Save the PDF opened directly on the right, including notes, as a Kritzel notebook in the storage location.
    SplitPdfToNotebook,
    BlockGallery,
    Toast(String),
    /// Pages in the notebook toggled: `true` = scrolling, `false` = flipping (the app saves the setting).
    PageView(bool),
    /// Reading options of the notebook or PDF alongside changed.
    SplitView(kritzel_core::settings::SplitView),
    /// Setting "Nur der Stift zeichnet" (only the pen draws) from the ribbon.
    StylusOnly(bool),
    /// The bar of the change view (`editor_changes.rs`).
    Changes(changes::ChangeStep),
    /// "Verlauf": the versions of this notebook from Git (the app opens `versions_ui.rs`).
    GitHistory,
    /// "Neu von anderen" › "Ansehen" (`true`) or dismissed with × (`false`).
    GitIncoming(bool),
    /// Tools pinned in the Draw ribbon (`ribbonDrawTools`), changed by dragging between the bar and its menu.
    RibbonDrawTools(u16),
    /// Setting "Zeichnen und Halten" (draw and hold) from the ribbon.
    ShapeRecognition(bool),
    /// Setting "Kritzeln zum Radieren" (scribble to erase) from the modes or the ribbon.
    ScribbleErase(bool),
    /// Setting "Mathe-Modus" (math mode) from the ribbon.
    MathMode(bool),
    /// The user's taught examples of math signs, as the settings text (dialog "Zeichen anlernen").
    MathTemplates(String),
    /// Setting "Schaltplan-Modus" (schematic mode) from the modes or the ribbon.
    SchematicMode(bool),
    /// Setting "Einrasten" (snapping) from the ribbon.
    Snap(bool),
    /// Part of the magnet: "Winkel (45°)" from the modes or the ribbon.
    SnapAngle(bool),
    /// Part of the magnet: "Objekte" (points, edges, guide lines) from the modes or the ribbon.
    SnapObjects(bool),
    /// "Beim Vergrössern einrasten": resizing with the handles snaps to the grid.
    SnapResize(bool),
    /// Guide lines when moving a selection: 0 all, 1 only centers, 2 none.
    Guides(u8),
    /// Grid from the modes or the ribbon: 0 = off, `snap::GRID_LIKE_PAPER` or a step in page points.
    Grid(f64),
    /// Import (`true`) or export the pen looks of the active set via the file dialog.
    PenLooks(bool),
    /// Classic header bar: new list of tools that only appear in the expanded part (`toolbarMore`).
    ToolbarMore(Vec<String>),
    /// Export the notebook as PDF (the app chooses the location).
    ExportPdf,
    /// "Exportieren als …" (export as): another app's format (`export_as_dialog`).
    ExportAs,
    /// Setting "Kommentare anzeigen" (show comments) from the ⋮ menu (view).
    ShowComments(bool),
    /// "Aufgabe einfügen" (insert task): the app passes along the library's PDF notebooks and the last used task sheet.
    TaskPicker,
    /// Last used task sheet, page and "Ohne Hintergrund" (without background) (the app stores them in the settings).
    TaskMemory(String, i32, bool),
    /// "Seiten auswählen" (select pages): create a new notebook from these pages (identifiers).
    ExtractPages(Vec<String>),
    /// Current page as an image to the clipboard (share menu).
    SharePageImage,
    /// Full view on (`true`) or off: the app hides the header bar and switches the window to full screen.
    FullView(bool),
    /// Screen clip from another program (system screenshot tool); the app inserts the result.
    ScreenClip,
    /// "Notiz aus der Bibliothek": the app passes the Markdown notes along.
    NoteList,
    /// Open this Markdown note as a page of its own.
    OpenNote(PathBuf),
}

pub(crate) struct NotebookView {
    page: String,
    zoom: f32,
    offset: Vec2,
    fit_pending: bool,
}

impl NotebookView {
    /// As stored in `reading-views.json`.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "page": self.page,
            "zoom": round2(self.zoom as f64),
            "x": round2(self.offset.x as f64),
            "y": round2(self.offset.y as f64),
            "fit": self.fit_pending,
        })
    }

    pub(crate) fn from_json(value: &serde_json::Value) -> Option<Self> {
        let number = |key: &str| value.get(key)?.as_f64().filter(|v| v.is_finite());
        let zoom = number("zoom")? as f32;
        Some(Self {
            page: value.get("page")?.as_str()?.to_owned(),
            // The same bounds as pinch zoom, so a damaged file cannot show an empty screen.
            zoom: zoom.clamp(0.1, 8.0),
            offset: vec2(number("x")? as f32, number("y")? as f32),
            fit_pending: value
                .get("fit")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        })
    }
}

pub(crate) struct CanvasOptions {
    pub endless: bool,
    pub can_scroll_pages: bool,
    pub can_convert: bool,
    pub override_mode: Option<kritzel_core::endless::CanvasMode>,
}

/// Progress of a gesture with several fingers (see `Editor::finger_gestures`).
#[derive(Clone, Copy)]
pub(super) struct FingerTrack {
    start: f64,
    fingers: usize,
    center: Pos2,
    travel: f32,
    delta: Vec2,
    /// View at the start: if it moved or zoomed, the gesture was a pan, never a tap (bug 2026-11-19: a short
    /// nudge with two fingers undid the last stroke).
    offset: Vec2,
    zoom: f32,
    /// Fewer than two fingers since this time, with fingers still down (one lifted earlier).
    ended: Option<f64>,
}

#[derive(Default)]
struct StripPreview {
    layer: render::ShapeLayer,
    append_from: Option<usize>,
}

impl StripPreview {
    fn invalidate(&mut self) {
        self.layer.invalidate();
        self.append_from = None;
    }
}

pub struct Editor {
    tip_gestures: kritzel_core::tip_gestures::TipGestures,
    pending_dot: Option<gestures::PendingDot>,
    /// Text tool via double tap: a tap only opens the box if no second tap follows (x, y, deadline).
    pending_text: Option<(f64, f64, u64)>,
    pending_pen_action: Option<String>,
    pub double_tip: bool,
    /// Icon of the tool for the hovering pen (setting `hoverToolIcon`; off by default on the PC).
    pub hover_marker: bool,
    /// Ring under the hovering pen tip (setting `hoverDot`).
    pub hover_dot: bool,
    /// Look of that marker: ring, dot only or crosshair (setting `hoverStyle`).
    pub hover_style: HoverStyle,
    /// Opacity of the hovering pen indicator in percent (15–100, setting `hoverOpacity`).
    pub hover_opacity: u8,
    /// Progress ring at the pen tip while holding (setting `holdAnimation`).
    pub hold_animation: bool,
    /// Held shapes in a color of their own (setting `shapeColors`).
    pub shape_colors: kritzel_core::shape_colors::ShapeColors,
    /// Look of new shapes: 0 clean, 1 hand-drawn, 2 sketchy (setting `shapeSketch`).
    pub shape_sketch: u8,
    /// The look was changed in the shape menu: written back into the settings.
    shape_sketch_changed: bool,
    /// Show compact text labels under icon-only ribbon buttons (setting `showIconLabels`).
    pub show_icon_labels: bool,
    pub ribbon_draw_tools: u16,
    pub triple_tip: bool,
    pub tap_action: String,
    /// Clip mode stays on until it is triggered again (setting `clipStays`).
    pub clip_stays: bool,
    /// Read-only: no drawing or editing; viewing, text selection and clips still work.
    read_only: bool,
    /// State when read-only was switched on: undo depth (elements, pages) and `dirty`.
    read_only_mark: (usize, usize, bool),
    /// PDFs opened alongside start read-only (setting `pdfReadOnly`).
    pub pdf_read_only: bool,
    /// The marker highlights PDF text it is drawn over (setting `markerPdfText`, `editor_pdf_select.rs`).
    pub marker_pdf_text: bool,
    /// New markers merge where they overlap ("gleich") instead of intensifying (setting `markerMerge`, flag per stroke).
    pub marker_merge: bool,
    /// Mouse on PDF text with a pen selects text (setting `mouseSelectsPdfText`, `editor_pdf_select.rs`).
    pub mouse_selects_pdf_text: bool,
    palette: Vec<u32>,
    palette_index: i32,
    custom_palette: Vec<i64>,
    /// All selectable palettes (built-in, custom) for the palette choice in the pen menu and the ribbon.
    palette_choices: Vec<(i32, String, Vec<u32>)>,
    /// Custom palettes from which `palette_choices` derives (to detect changes in the settings).
    palette_source: Vec<kritzel_core::palette::CustomPalette>,
    /// Palette of the marker (setting `markerPalette`, user wish 2026-12-10): its own number or `None` for the pens'
    /// palette; `hl_palette` holds its colors (the pens' when it follows them).
    hl_palette_index: Option<i32>,
    hl_palette: Vec<u32>,
    /// Palette of the text boxes (setting `textPalette`, user wish 2026-12-11), like the marker's: its own number or
    /// `None` for the pens'; `text_palette` holds its colors.
    text_palette_index: Option<i32>,
    text_palette: Vec<u32>,
    /// Palette of the cover tape (setting `tapePalette`, user wish 2026-12-11), like the text boxes': its own number
    /// or `None` for the pens'; `tape_palette` holds its colors. Chosen with the tape bar's color button.
    tape_palette_index: Option<i32>,
    tape_palette: Vec<u32>,
    pending_tape_palette: Option<Option<i32>>,
    /// Palette of the comment colors (setting `commentPalette`, user wish 2026-12-12): its own number or `None` for
    /// the built-in comment colors; `comment_palette` holds the colors the comment's color menu offers.
    comment_palette_index: Option<i32>,
    comment_palette: Vec<u32>,
    /// Palette or mixed color chosen in the pen menu; they go into the settings with `store_preferences`.
    pending_palette: Option<i32>,
    pending_hl_palette: Option<Option<i32>>,
    /// Mixed color and whether it was mixed for the marker (then into the marker's palette).
    pending_custom_color: Option<(u32, bool)>,
    /// Pen menu (classic): palette choice open, color picker open, area of these submenus in the last frame.
    pen_palette_menu: bool,
    pen_mixer: Option<crate::color_picker::ColorPicker>,
    pen_sub_rect: Option<Rect>,
    /// Favorite of the favorites column currently being dragged (reordering).
    fav_drag: Option<usize>,
    /// Where the dragged favorite lands, as last shown by the marker. Pen and finger end the pointer in the release
    /// frame, so releasing uses this instead of the (missing) pointer position.
    fav_drop: Option<usize>,
    /// Favorite being held still: dragging it away lifts it for reordering.
    fav_armed: Option<usize>,
    /// Open menu of a page in the page bar (page, preview as anchor): right-click or long hold.
    strip_menu: Option<(usize, Rect)>,
    /// "Als PDF exportieren …" from the page menu: these pages (indices) preselected in the export dialog. The app
    /// takes them with the `ExportPdf` action.
    pub(crate) export_pages: Option<Vec<usize>>,
    /// Comment marker currently being dragged.
    comment_drag: Option<comments::CommentDrag>,
    /// Highlights of commented places per page (key: state of the page), recomputed only on changes.
    /// Highlights per page: area, color and the text box it follows (moved along while that box is edited).
    comment_anchor_cache: HashMap<String, (u64, Vec<CommentMark>)>,
    /// Cards left/right of the page (`editor_comment_margin`), cached with the key of the notebook state.
    margin_cache: std::cell::Cell<Option<(u64, (bool, bool))>>,
    /// Comment pages: who belongs to whom (`editor_comment_page`), per state of the page list.
    attach_cache: comment_page::AttachCache,
    /// Screen area of the open search card (`editor_search`); the pen starts nothing there.
    search_card: Option<Rect>,
    /// Margin card being dragged to the other page edge.
    card_drag: Option<comment_margin::CardDrag>,
    /// Number badges of anchored comments per page (comment, place, anchored), renewed with the highlights.
    comment_badge_cache: HashMap<String, Vec<(kritzel_core::model::Comment, [f64; 2], bool)>>,
    /// "Kommentieren" (comment) on the PDF selection was pressed.
    pdf_comment_request: bool,
    /// Button "Kommentieren" (comment) above the PDF selection in the last frame (screen); no stroke starts there.
    pdf_comment_pill: Option<Rect>,
    /// "Markieren" (highlight) above a PDF text selection was tapped: highlight it in the marker color.
    pdf_mark_request: bool,
    /// "Kopieren" (copy) above a PDF text selection was tapped: put the text on the clipboard.
    pdf_copy_request: bool,
    /// Tests: position of the favorites in the last frame.
    #[cfg(test)]
    fav_rects: Vec<Rect>,
    presets: Vec<kritzel_core::pen_presets::Preset>,
    preset_set: usize,
    preset_source: String,
    /// The active favorite set could not be read: no editing, so the stored data stays.
    presets_damaged: bool,
    presets_changed: bool,
    /// Pen sets (`kritzel_core::pen_sets`): count, summaries for the menu (name, count, colors), open menu at the
    /// star, dialog (rename, delete) and the command that `store_preferences` executes.
    set_count: usize,
    set_summaries: Vec<(String, usize, Vec<i32>)>,
    sets_menu: bool,
    set_dialog: Option<pen_sets::SetDialog>,
    pending_set_command: Option<kritzel_core::pen_sets::Command>,
    pub stylus_only: bool,
    /// Selection bar at the top center (Android) instead of above the element.
    pub selection_bar_top: bool,
    /// Lasso whole, half or touching (setting `lassoMode`).
    pub lasso_mode: kritzel_core::selection::LassoMode,
    /// Size handle for several text boxes is being dragged (one undo step for the movement).
    sel_text_drag: bool,
    /// The running lasso was started by a finger.
    lasso_touch: bool,
    shortcut_eraser: bool,
    /// Tool before a held lasso or shape tool (pen button "only while pressed").
    held_tool: Option<Tool>,
    /// After release with an open selection: this tool comes back as soon as the selection is gone.
    held_tool_return: Option<Tool>,
    previous_tool: Tool,
    pub file: KritzelFile,
    pub path: Option<PathBuf>,
    /// Directly opened PDF: changes go into this file, without a copy in the storage location.
    pub pdf_direct: Option<PathBuf>,
    page: usize,
    pub dirty: bool,
    /// Changes were saved since the notebook was opened (`dirty` alone resets with every save). Only looking at it
    /// (scrolling, flipping pages) is no change: see [`Self::changed_since_open`].
    saved_changes: bool,
    /// If a save is running in the background ([`Self::save_in_background`]), its result arrives here.
    background_save: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    tool: Tool,
    pen_color: u32,
    hl_color: u32,
    pen_w: f64,
    hl_w: f64,
    text_size: f64,
    text_color: u32,
    /// Font of new text boxes from the settings (`None` = sans serif).
    pub(super) text_font: Option<kritzel_core::text::format::FontKey>,
    text_edit: Option<TextEdit>,
    text_tap: Option<TextTap>,
    shape_choice: ShapeChoice,
    /// Repetitions of the next sine shape (1 to `shapes::SINE_MAX_PERIODS`).
    sine_periods: u32,
    shape_pen: &'static str,
    shape_menu: bool,
    shape_draft: Option<ShapeDraft>,
    /// Other lines of the page for snapping, while a line is being dragged.
    shape_scene: Option<kritzel_core::snap::Scene>,
    /// What the dragged shape is currently snapped to (snap point, guide lines); display only.
    snap_hint: Option<kritzel_core::snap::SnapHint>,
    /// Other objects of the page for alignment while a selection is moved (built once per gesture).
    move_scene: Option<kritzel_core::snap::Scene>,
    shape_hold: kritzel_core::shape_hold::ShapeHold,
    held_shapes: Vec<Element>,
    /// Connection targets for held lines, built once when the shape is recognized.
    hold_scene: Option<kritzel_core::snap::Scene>,
    hold_point: Option<(f64, f64)>,
    /// Hold time in ms before a resting stroke becomes a shape (setting "Haltezeit").
    pub hold_delay: u64,
    /// Pen wheel on/off and its dwell time in ms (settings "Stiftrad", `editor_pen_wheel.rs`).
    pub pen_wheel: bool,
    pub pen_wheel_delay: u64,
    /// Progress ring while waiting for the hold: page position and progress 0..1.
    hold_ring: Option<(f64, f64, f32)>,
    /// Offer to turn the last held shape back into handwriting.
    keep_ink: Option<shape_hold::KeepInk>,
    /// Offer to show the annotation of the angle that was just drawn.
    angle_confirmation: Option<shape_hold::AngleConfirmation>,
    /// Active Pomodoro / focus countdown timer shown on the canvas.
    focus_timer: Option<tools::FocusTimer>,
    /// Open settings dialog of the focus timer (cycle lengths, connection to the to-do app).
    focus_settings: Option<tools::FocusSettingsDraft>,
    hold_adjustment: Option<(kritzel_core::shape_hold::Adjustment, Vec<Element>)>,
    pub chart_suggestions: bool,
    pub angle_suggestions: bool,
    /// Formula boxes open by themselves (setting `chartFormulas`).
    pub chart_formulas: bool,
    pub shape_recognition: bool,
    pub scribble_erase: bool,
    pub scribble_erase_turns: u8,
    /// Math mode: fraction bars, roots and underlines are adjusted after the stroke (session only).
    pub math_mode: bool,
    /// The user's own examples of math signs (`kritzel_core::stroke_template`), read from the settings text
    /// `templates_src` by [`Editor::sync_templates`].
    pub templates: std::sync::Arc<kritzel_core::stroke_template::TemplateSet>,
    pub templates_src: String,
    /// Strokes from a connection become wires; wires follow moved components.
    pub schematic_mode: bool,
    /// While dragging a middle wire: the axis it must not move along (computed once on grab).
    move_locked_axis: Option<usize>,
    /// Wires shown live while their component is dragged, with the current picture of them.
    live_wires: Option<(
        kritzel_core::schematic::LiveWires,
        std::collections::HashSet<String>,
        Vec<Element>,
    )>,
    /// While handwriting is restored it must stay ink.
    no_wire: bool,
    /// Snapping (settings `snapEnabled`, `snapRadius`, `snapGrid`).
    pub snap_enabled: bool,
    pub snap_radius: f64,
    pub snap_grid: f64,
    pub snap_line_grid: bool,
    /// Parts of the magnet (settings `snapAngle`, `snapObjects`); both only count while `snap_enabled`.
    pub snap_angle: bool,
    pub snap_objects: bool,
    /// Resizing with the selection handles snaps to the grid (settings `snapResize`); counts while `snap_enabled`.
    pub snap_resize: bool,
    /// Guide lines when moving a selection (settings `snapGuides`): 0 all, 1 only centers, 2 none.
    pub snap_guides: u8,
    math: math::MathState,
    zoom: f32,
    offset: Vec2,
    fit_pending: bool,
    live: Option<Vec<f64>>,
    /// Who draws the running stroke (`live`): a cancel of another source must not discard it.
    live_src: Option<Source>,
    /// Start time of a running finger stroke: a second finger soon after turns it into a pinch (`finger_pinch`).
    finger_stroke_at: Option<f64>,
    wet_mesh: ink::LiveMeshCache,
    wet_layer: render::WetLayer,
    /// Running highlighter as an opaque GPU layer (see `render::MarkerLayer`).
    marker_layer: render::MarkerLayer,
    predictor: Option<kritzel_core::predict::PenPredictor>,
    predict_clock: Instant,
    predict_origin: Option<(f64, f64)>,
    predict_time_ms: Option<f64>,
    predict_received: Option<Instant>,
    predict_sync: kritzel_core::ink_input::ClockSync,
    pub(crate) pending_hover: Vec<crate::pen::HoverPoint>,
    predict_hover_ms: Option<f64>,
    /// This stroke comes from the pen (not from mouse or touchpad): only then is it predicted.
    predict_ok: bool,
    erasing: bool,
    erase_session: Option<kritzel_core::eraser::EraserSession>,
    /// Ink of other pages that leaves its page, per page id (`editor_overflow`): reached by eraser and lasso.
    overflow_cache: HashMap<String, overflow::PageOverflow>,
    /// Numbers of the comments as shown, through the notebook (`editor_comment_numbers`).
    comment_numbers: std::cell::RefCell<comment_numbers::CommentNumbers>,
    /// Other pages with ink over the edge that the running eraser may still move to (`editor_overflow`).
    erase_reach: Vec<overflow::Reach>,
    /// Page the current press acts on, decided in the input loop (`Editor::page_for_press`), for `pen_down`.
    press_page: Option<usize>,
    eraser_mode: EraserMode,
    eraser_radius: f64,
    pub eraser_speed_grow: bool,
    /// The eraser deletes text boxes (setting `eraserErasesText`).
    pub eraser_erases_text: bool,
    eraser_dynamics: kritzel_core::eraser_dynamics::EraserDynamics,
    fit_zoom: f32,
    pan_from: Option<Pos2>,
    pan_touch: bool,
    /// Page, view offset and zoom when the last touch contact went down. A contact that turns out to be the palm
    /// (the pen comes into hover only after the hand landed) puts the view back, so the page does not jump.
    touch_down_view: Option<(usize, Vec2, f32)>,
    /// Lasso: outline in page points, selection, dragging the selection (last point), selection bar.
    lasso: Option<Vec<f64>>,
    sel: Vec<String>,
    drag_sel: Option<object_touch::SelectionDrag>,
    sel_bar: Option<Rect>,
    /// Measured size of the selection bar in the last frame (for its position).
    sel_bar_size: Vec2,
    /// Bars open by default, as in the app.
    pub show_favs: bool,
    /// `show_favs` or `fav_side` was changed; `store_preferences` writes both into the settings.
    favs_changed: bool,
    /// Side of the favorites bar in the classic view: left or right column, or a row at the bottom.
    pub fav_side: kritzel_core::toolbar::FavSide,
    /// `show_pages` as last taken from the settings: any toggle (view menu, ribbon, page bar) that differs from it
    /// is written back by `store_preferences`.
    pages_synced: Option<bool>,
    /// Classic header bar: tools that only appear in the expanded part (setting `toolbarMore`).
    pub toolbar_more: Vec<String>,
    /// Own order of the header bar tools (setting `toolbarOrder`, empty = standard order).
    pub toolbar_order: Vec<String>,
    /// The hint "Halten: ändern" (hold: change) in the favorites bar is done (setting `favHintSeen`).
    fav_hint_seen: bool,
    /// Fifth pen slot of the classic header bar: last chosen of the additional pens (brush,
    /// calligraphy nib, colored pencil) and its choice menu.
    extra_pen: &'static str,
    /// Goodnotes style of the classic view (setting `goodnotesStyle`): Pen and Marker buttons, no color/width pill,
    /// a tool row below the header (`editor_tool_row.rs`).
    pub goodnotes: bool,
    /// Presets of the tool row (setting `toolBar`); `tool_bar_changed` asks the app to store them.
    pub tool_bar: kritzel_core::tool_bar::ToolBarPresets,
    tool_bar_changed: bool,
    /// Last pen that is not the marker (the header's Pen button in Goodnotes style).
    last_ink_pen: &'static str,
    row_menu: Option<tool_row::RowMenu>,
    row_menu_anchor: Pos2,
    row_menu_rect: Option<Rect>,
    tool_row_rect: Option<Rect>,
    /// Right edge of the side columns (favorites, page bar): the tool row stays right of it.
    row_left: f32,
    /// How far the tool row is folded for the space: 0 all, 1 pens/marker mode/shapes, 2 also the colors.
    row_fold: u8,
    /// Eraser filter (settings `eraserErases*`), tape, back to the previous tool after erasing.
    pub erase_filter: kritzel_core::eraser::EraseFilter,
    pub eraser_erases_tape: bool,
    pub eraser_auto_deselect: bool,
    eraser_prefs_changed: bool,
    /// Study tape touched by the running erase gesture (removed when it ends).
    erased_covers: Vec<String>,
    clear_page_confirm: bool,
    /// Laser pointer: line (setting `laserLine`) or dot, and its trail.
    pub laser_line: bool,
    /// Laser pointer color, 0xRRGGBB (setting `laserColor`).
    pub laser_color: u32,
    laser: laser::LaserTrail,
    /// Look of the tool row (setting `toolRowModern`) and the labels under its buttons in that look.
    pub row_modern: bool,
    row_labels: Vec<(Pos2, String)>,
    /// Lasso as a rectangle (setting `lassoRect`) and what it selects (settings `select*`).
    pub lasso_rect: bool,
    pub select_filter: kritzel_core::selection::SelectFilter,
    /// The lasso also takes study tape (setting `selectTape`).
    pub select_tape: bool,
    lasso_prefs_changed: bool,
    /// Defaults for new text boxes besides size, color and font (settings `textBold`, `textItalic`, `textAlign`).
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_underline: bool,
    pub text_strike: bool,
    pub text_align: kritzel_core::text::format::Align,
    text_prefs_changed: bool,
    extra_pen_menu: bool,
    /// Tools of the expanded part in this frame (whatever does not fit the row or was moved out).
    tools_extra: Vec<u8>,
    /// Expanded part of the header bar is open.
    tools_open: bool,
    /// Bottom left corner of the "Weitere Werkzeuge" (more tools) button: the expanded part hangs there.
    tools_anchor: Pos2,
    /// Tool area of the header bar and expanded part in the last frame (targets when dragging a tool).
    tools_bar_rect: Option<Rect>,
    tools_panel_rect: Option<Rect>,
    /// Tool currently being dragged between the row and the expanded part.
    tool_drag: Option<u8>,
    /// Floating bars above the canvas in this frame: no stroke starts there.
    pub(super) float_rects: Vec<Rect>,
    /// Margin cards of the last frame: a press there drags or opens the card, it starts no tool.
    pub(super) card_rects: Vec<Rect>,
    /// Names of comment colors from the settings (`comments::color_name`).
    pub(super) color_names: kritzel_core::comments::ColorNames,
    /// The names were changed here; the app stores them (`take_color_names`).
    color_names_changed: bool,
    /// Width that floating bars take on the left above the canvas; fitting and centering leave it free.
    pub(super) inset_left: f32,
    /// The same on the right (favorites column on the right) and at the bottom (favorites row).
    pub(super) inset_right: f32,
    pub(super) inset_bottom: f32,
    inset_seen: bool,
    show_pages: bool,
    pub(super) navigation_pages: bool,
    /// Undo and redo sit in the app header (navigation layout), so the ribbon leaves them out.
    pub(crate) history_in_head: bool,
    /// Page bar: scroll position of the previews and the running press (scroll, reorder or tap).
    strip_scroll: f32,
    strip_press: Option<StripPress>,
    /// Momentum after a finger swipe in the page bar (core `scroll_view`).
    strip_tracker: kritzel_core::scroll_view::FlingTracker,
    strip_fling: Option<kritzel_core::scroll_view::Fling>,
    /// The page bar's scrollbar is being dragged: distance of the pointer from the start of the thumb.
    strip_bar_grab: Option<f32>,
    pub one_note_layout: bool,
    /// The notebook lies in a Git repository: "Verlauf" shows (set by the app, desktop).
    pub git_tracked: bool,
    /// The last Git sync brought changes from others into this notebook: a green hint offers to show them.
    pub git_incoming: bool,
    /// Full view (OneNote view): no header bar and ribbon, the pens float at the top edge (`editor_full_view.rs`).
    pub full_view: bool,
    /// Full view as last laid out: the page then starts flush at the top edge instead of 16 pt below it.
    full_view_flush: bool,
    /// Chosen section of the OneNote ribbon; the app keeps it across tab switches.
    pub ribbon: Ribbon,
    /// Color of the active tab for the line above the ribbon.
    pub tab_color: Option<Color32>,
    ribbon_state: ribbon::RibbonState,
    /// Confirmation "Seite löschen?" (delete page?) open for the active half.
    delete_page_prompt: bool,
    /// Mouse and finger: selection rectangle, insertion caret, menu, scaling (`editor_pointer.rs`).
    pointer: pointer::Pointer,
    /// "Einfügen" (paste) from the canvas menu: at this position (page points).
    pending_paste_at: Option<(f64, f64)>,
    /// Preview image per page for the page bar, redrawn only after the page changes.
    strip_cache: HashMap<String, StripPreview>,
    /// Flipping: accumulated overscroll past the page edge (negative: bottom, positive: top) and "show the bottom
    /// after fitting" after switching back; start of the hold for "Neue Seite" (new page) at the end of the notebook.
    flip_over: f32,
    flip_bottom: bool,
    add_hold: Option<f64>,
    /// Area of the "Neue Seite" (new page) button (so that a press on it does not move the page).
    add_hold_rect: Option<Rect>,
    /// Space to keep free at the top for bars above the page (second notebook on Android).
    overlay_top: f32,
    /// Finger gestures like the legacy Android app: two-finger tap = undo, three = redo; three-finger swipe =
    /// copy/paste. Line style of new pens: 0 solid, 1 dashed, 2 dotted, 3 dash-dot (like Android `DashPicker`).
    pen_dash: i64,
    /// Running presentation (page in full screen), see `editor_presentation.rs`.
    presentation: Option<presentation::Presentation>,
    /// Change view (Git history, conflict copy): marks and bar, `editor_changes.rs`.
    changes: Option<Box<changes::ChangeMarks>>,
    /// Preview of the output frames of the endless canvas (`editor_print_frames.rs`).
    frame_edit: Option<frame_edit::FrameEdit>,
    /// "Exportieren …" in the frame preview: the next export request goes straight to the dialog.
    export_confirmed: bool,
    /// Hovering pen (screen point) while it is over the screen (Android); pasted content lands here.
    pen_hover: Option<Pos2>,
    /// Where the hover marker (ring and tool icon) is drawn this frame: `pen_hover` on Android, the hovering
    /// stylus on the desktop. Kept apart from `pen_hover` so desktop hover changes neither palm rejection nor pasting.
    hover_tip: Option<Pos2>,
    /// The hover ring under the pen tip was drawn this frame; the stylus cursor dot then stays away.
    hover_ring_shown: bool,
    pub finger_undo: bool,
    pub finger_clipboard: bool,
    finger_track: Option<FingerTrack>,
    strip_repaint: bool,
    /// Finished elements of the current page, see `render::ShapeLayer`.
    page_layer: render::ShapeLayer,
    /// Finished highlighters in their own layer below PDF text and ink (`paint_finished`), the number of their shapes
    /// and the slots in this frame's draw list: finished markers, running marker (`paint_page`).
    under_layer: render::ShapeLayer,
    under_layer_count: usize,
    /// Markers set to "gleich" (merge): drawn opaque into their own layer, laid over with the marker opacity, so
    /// overlapping ones look like one area. Redrawn completely when something changes (no per-frame work).
    under_merge_layer: render::ShapeLayer,
    under_merge_count: usize,
    /// Opaque shapes of those markers by id, valid for one revision of the normal cache entry.
    merge_cache: std::collections::HashMap<String, (u64, Shape)>,
    under_slots: Option<(egui::layers::ShapeIdx, egui::layers::ShapeIdx)>,
    /// Assigns new revisions to prepared elements.
    page_layer_gen: u64,
    page_layer_count: usize,
    finished_page: Option<paint::FinishedPage>,
    width_menu: bool,
    width_anchor: Pos2,
    /// Favorite (index in the set) that the classic color and width picker is currently editing.
    fav_edit: Option<usize>,
    cache: HashMap<String, Cached>,
    textures: render::Textures,
    /// Images being decoded in the background (see [`render::ImageLoader`]).
    images: render::ImageLoader,
    undo: Vec<PageEdit>,
    redo: Vec<PageEdit>,
    /// Id of the page whose steps in `undo`/`redo` are still unnamed (`PageEdit::Elements`); `None`: the current
    /// page. On a page switch they get its name, so undo goes on across pages (`editor_page_history.rs`).
    history_page: Option<String>,
    /// Page operations (add, delete, move …), see `editor_page_history.rs`.
    page_undo: Vec<page_history::PageSnap>,
    /// Open table editor.
    table: Option<Box<table::TableEdit>>,
    /// Markdown cards: dialog, note list, background refresh.
    cards: note_card::Cards,
    /// Table being edited directly on the canvas.
    inline_table: Option<Box<table_inline::InlineTable>>,
    /// The location of a new table is being chosen.
    new_table_dialog: Option<table_inline::NewTableDialog>,
    /// Frame clip via pen button or command.
    clip_mode: quick_clip::ClipMode,
    /// Tool "PDF-Text markieren" (select PDF text) active, running/finished selection and page texts read.
    pdf_text_mode: bool,
    /// The mode applies only to this one selection (long press with the finger on PDF text).
    pdf_text_temp: bool,
    pdf_text: Option<pdf_select::PdfTextSelect>,
    pdf_text_cache: HashMap<String, kritzel_core::pdf_select::PageText>,
    quick_clip: Option<quick_clip::QuickClip>,
    clip_job: Option<quick_clip::ClipJob>,
    /// The background of a clip is being removed in the background thread.
    clip_bg_job: Option<clip_bg::Job>,
    page_redo: Vec<page_history::PageSnap>,
    study: study::StudyEditor,
    alignment: Option<alignment::AlignmentDraft>,
    comment: Option<comments::CommentDraft>,
    show_comments: bool,
    /// Comments as cards to the right of the page (setting `commentMargin`).
    comment_margin: bool,
    /// Tablet: lock on all locked objects, faded (setting `lockBadge`).
    pub lock_badge: bool,
    /// Writing sheet in a comment: fitted by the comment window, zoom only between 100 % and `SHEET_MAX_ZOOM`.
    view_locked: bool,
    /// Notebook or PDF alongside: pinching and Ctrl + wheel do not zoom, the page only moves up and down.
    lock_zoom: bool,
    lock_sideways: bool,
    /// Dark reading view of the document alongside: paper, PDF pages and ink with turned-over lightness.
    pub(super) night: bool,
    /// `night` as the caches were built (a change throws away PDF images and laid-out ink).
    night_drawn: bool,
    /// Canvas width in the last frame, for [`Self::keep_sideways_framing`].
    sideways_width: Option<f32>,
    /// Unconstrained zoom to restore when a pane limited by both reading locks grows again.
    sideways_locked_zoom: Option<f32>,
    /// Writing sheet in a comment: zoom at which the sheet fills its box (100 %), set by the comment window.
    locked_view: Option<f32>,
    comment_color: i32,
    object_touch: Option<object_touch::TouchDraft>,
    shape_touch: Option<object_touch::ShapeTouch>,
    image_touch: Option<object_touch::ImageTouch>,
    pinch_target: Option<object_touch::PinchTarget>,
    /// Deliberately selected by tap, click or lasso, even if inserting already shows handles.
    pinch_selection: Vec<String>,
    object_context: Option<Pos2>,
    object_context_locked: Option<String>,
    next_id: u64,
    selection_scene: Option<kritzel_core::selection::Scene>,
    media: media::Media,
    pdf_clip: Option<pdf_clip::PdfClip>,
    task_picker: Option<task_picker::TaskPicker>,
    header_dialog: Option<header_dialogs::HeaderDialog>,
    search_window: Option<search::SearchWindow>,
    /// Marks of the notebook search (page, bounds in page coordinates, chosen); see `paint_search_marks`.
    search_marks: Vec<(String, kritzel_core::geom::Bounds, bool)>,
    block_gallery: Option<blocks_ui::BlockGallery>,
    /// "Grösse …" dialog of the selection menu: scale the selection by an exact factor.
    size_dialog: Option<sel_bar::SizeDialog>,
    /// Dialog "Zeichen anlernen" (`editor_teach.rs`).
    teach: Option<teach::TeachDialog>,
    /// Open "Winkel" or "Welle" dialog (`editor_geometry`).
    geometry_dialog: Option<geometry_ui::GeometryDialog>,
    /// Pen or mouse pressed on the value of an angle (the angle's id): a tap opens its dialog.
    angle_tap: Option<(TextTap, String)>,
    /// Whether the one selected curve is a wave (`editor_geometry::selected_wave`).
    wave_cache: geometry_ui::WaveCache,
    /// Options of the paint bucket (`editor_bucket.rs`).
    bucket: bucket::BucketOptions,
    ruler: Option<kritzel_core::ruler::Ruler>,
    ruler_edge: Option<f64>,
    ruler_drag: Option<(bool, f64, f64)>,
    ruler_center_pending: bool,
    pub input_to_paint_ms: f32,
    pub prediction_ms: f64,
    pub prediction_context: &'static str,
    pub prediction_tip: Pos2,
    split: split::Split,
    pub input_blocked: bool,
    pub smoothing: u8,
    smoother: kritzel_core::stroke_tools::LiveSmoother,
    clipboard: Option<kritzel_core::clipboard::Clipboard>,
    pending_clipboard: Option<clipboard::ClipboardAction>,
    /// Identifier of our last own copy on the system clipboard.
    clipboard_id: String,
    /// Plain text of a single copied text box, to recognize it when pasting.
    clipboard_plain: Option<String>,
    /// Size of a single copied image on the system clipboard, to recognize it.
    clipboard_image: Option<[usize; 2]>,
    /// The copy still has to go to the system clipboard.
    os_copy_pending: bool,
    /// Tablet: a copied drawing stays inside the app (no system clipboard, so no "copied" pop-up). Holds the time stamp
    /// the system clipboard had then; as long as it is unchanged, pasting takes the app's own copy.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    internal_clip_stamp: Option<Option<i64>>,
    /// Requested paste from the system clipboard.
    paste_wait: Option<clipboard::PasteWait>,
    /// Message for the next notice (clipboard, open link).
    pending_toast: Option<String>,
    /// Action for the app from a submenu (e.g. snippet gallery from the selection bar).
    pending_action: Option<EdAction>,
    /// When a paper page was last added by "Neue Seite": the pill "Seiten untereinander scrollen" shows for a few
    /// seconds after that (flip view only).
    scroll_hint_since: Option<Instant>,
    canvas_rect: Option<Rect>,
    /// Setting "Seiten im Heft: Scrollen" (pages in notebook: scroll) (`editor_scroll.rs`); the app sets it from the
    /// settings.
    pub scroll_pages: bool,
    pub endless_canvas_mode: kritzel_core::endless::CanvasMode,
    endless_config: Option<kritzel_core::endless::Config>,
    endless_edge: Option<kritzel_core::endless::CanvasEdge>,
    endless_menu_open: bool,
    /// Momentum after a finger swipe in the continuous view.
    fling: Option<kritzel_core::scroll_view::Fling>,
    /// Mouse wheel notches still gliding in the continuous view and on an endless canvas (`wheel_glide_step`).
    wheel_glide: Option<kritzel_core::scroll_view::WheelGlide>,
    /// Touchpad steps in the continuous view, for momentum after the fingers lift (`wheel_glide_step`).
    touchpad: kritzel_core::scroll_view::TouchpadScroll,
    /// Wheel movement of this frame for the scroll trace (`take_scroll_trace`).
    scroll_probe: view::ScrollProbe,
    /// Running two-finger pan, for momentum once both fingers lift (`wheel_glide_step`).
    two_finger: Option<view::TwoFingerPan>,
    fling_tracker: kritzel_core::scroll_view::FlingTracker,
    /// Last seen view and pointer position (follow-ups only on change).
    follow_seen: Option<(Vec2, f32, Option<Pos2>)>,
    /// Tap with the hand (for links, `editor_links.rs`): running, evaluated, confirmation.
    hand_tap: Option<TextTap>,
    link_tap: Option<(f32, f32)>,
    /// Mouse press on a link that started a PDF text selection: released without moving it follows the link.
    link_click: Option<TextTap>,
    /// Comment tool on: the next tap or drag makes a comment (`editor_comment_tool.rs`).
    comment_tool: bool,
    comment_tool_drag: Option<comment_tool::CommentToolDrag>,
    /// Open overview of all comments (`editor_comment_list.rs`).
    comment_list: Option<comment_list::CommentList>,
    /// Open menu of a web link (open, copy, comment), `editor_links`.
    link_prompt: Option<links::LinkMenu>,
    /// Links of the PDF sources and the way back after a jump, `editor_links`.
    pdf_links: links::PdfLinks,
    /// Running zoom/pan: only move the page texture along (`editor_view.rs`).
    gesture: view::ViewGesture,
    /// Icons of the text bar (own small cache; `canvas` has no access to the app icons).
    text_icons: Icons,
    /// Pen icons of the classic view (only the tip carries the pen color), rasterized per kind and color.
    symbol_art: crate::pen_art::PenArt,
    diagram: diagram_ui::DiagramState,
    /// Coordinate systems and their signals (`editor_signal`).
    signal: signal_ui::SignalState,
    /// Counts every change of the page's elements (`invalidate_shapes`), for caches keyed on it.
    shapes_gen: u64,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn argb(c: u32) -> Color32 {
    ink::color(c as i32 as i64, "")
}

/// Where a background save writes to.
enum SaveTarget {
    Archive(PathBuf),
    Pdf(PathBuf),
}

use split::write_into_pdf;

impl Drop for Editor {
    /// A background save runs to completion before the notebook goes away. Otherwise, after the file is deleted or
    /// moved, it could write an old state back to the old location.
    fn drop(&mut self) {
        if let Some(rx) = self.background_save.take() {
            let _ = rx.recv();
        }
    }
}

impl Editor {
    pub(crate) fn notebook_view(&self) -> NotebookView {
        NotebookView {
            page: self.page_ref().id.clone(),
            zoom: self.zoom,
            // Without the space of the floating bars: on reopening, the then valid space is added.
            offset: self.offset - vec2(self.inset_left, 0.0),
            fit_pending: self.fit_pending,
        }
    }

    /// On open: jump to the last open page (field `lastPage` in `doc.json`, page number from 0; the legacy Android app
    /// already wrote the same field). If it is missing or out of range, the first page stays.
    pub(crate) fn restore_last_page(&mut self) {
        let Some(index) = self
            .file
            .meta
            .extra
            .get("lastPage")
            .and_then(serde_json::Value::as_u64)
            .map(|i| i as usize)
            .filter(|i| *i > 0 && *i < self.file.meta.pages.len())
        else {
            return;
        };
        self.go(index);
    }

    /// Remember the open page for the next save. Returns whether the value changed. Runs only when
    /// saving (close, notebook switch, exit), never while flipping or drawing.
    fn remember_last_page(&mut self) -> bool {
        let page = serde_json::Value::from(self.page as u64);
        let known = self
            .file
            .meta
            .extra
            .get("lastPage")
            .and_then(serde_json::Value::as_u64);
        if known == Some(self.page as u64) || (known.is_none() && self.page == 0) {
            return false;
        }
        self.file.meta.extra.insert("lastPage".into(), page);
        true
    }

    /// Whether `view` was taken on the page open now (`ReadingViews`).
    pub(crate) fn is_on_page(&self, view: &NotebookView) -> bool {
        self.page_ref().id == view.page
    }

    pub(crate) fn restore_notebook_view(&mut self, view: &NotebookView) {
        if let Some(index) = self
            .file
            .meta
            .pages
            .iter()
            .position(|page| page.id == view.page)
        {
            self.go(index);
            self.zoom = view.zoom;
            self.offset = view.offset;
            self.fit_pending = view.fit_pending;
            // The position applies without bars; the first frame adds their space (`editor_ui`).
            self.inset_left = 0.0;
            self.inset_seen = true;
        }
    }

    pub fn new(file: KritzelFile, path: Option<PathBuf>) -> Self {
        Editor {
            study: study::StudyEditor::new(&file),
            alignment: None,
            comment: None,
            show_comments: true,
            comment_margin: true,
            lock_badge: true,
            view_locked: false,
            lock_zoom: false,
            lock_sideways: false,
            night: false,
            night_drawn: false,
            sideways_width: None,
            sideways_locked_zoom: None,
            locked_view: None,
            comment_color: kritzel_core::comments::DEFAULT_COLOR as i32,
            object_touch: None,
            shape_touch: None,
            image_touch: None,
            pinch_target: None,
            pinch_selection: Vec::new(),
            object_context: None,
            object_context_locked: None,
            file,
            path,
            page: 0,
            dirty: false,
            saved_changes: false,
            tip_gestures: Default::default(),
            pending_dot: None,
            pending_text: None,
            pending_pen_action: None,
            double_tip: true,
            hover_marker: cfg!(target_os = "android"),
            hover_dot: true,
            hover_style: HoverStyle::Ring,
            hover_opacity: 100,
            hold_animation: true,
            shape_colors: Default::default(),
            shape_sketch: 0,
            shape_sketch_changed: false,
            show_icon_labels: false,
            ribbon_draw_tools: kritzel_core::settings::DEFAULT_RIBBON_DRAW_TOOLS,
            triple_tip: true,
            tap_action: "ERASER".into(),
            clip_stays: true,
            read_only: false,
            read_only_mark: (0, 0, false),
            pdf_read_only: false,
            mouse_selects_pdf_text: true,
            marker_pdf_text: false,
            marker_merge: false,
            palette: PALETTE.to_vec(),
            palette_index: 0,
            custom_palette: Vec::new(),
            palette_choices: crate::color_picker::palette_choices(
                &kritzel_core::settings::Settings::default(),
            ),
            palette_source: Vec::new(),
            hl_palette_index: None,
            hl_palette: PALETTE.to_vec(),
            text_palette_index: None,
            text_palette: PALETTE.to_vec(),
            tape_palette_index: None,
            tape_palette: PALETTE.to_vec(),
            pending_tape_palette: None,
            comment_palette_index: None,
            comment_palette: kritzel_core::comments::PALETTE.to_vec(),
            pending_palette: None,
            pending_hl_palette: None,
            pending_custom_color: None,
            pen_palette_menu: false,
            pen_mixer: None,
            pen_sub_rect: None,
            fav_drag: None,
            fav_drop: None,
            fav_armed: None,
            strip_menu: None,
            export_pages: None,
            comment_drag: None,
            comment_anchor_cache: HashMap::new(),
            margin_cache: std::cell::Cell::new(None),
            attach_cache: Default::default(),
            search_card: None,
            card_drag: None,
            comment_badge_cache: HashMap::new(),
            pdf_comment_request: false,
            pdf_comment_pill: None,
            pdf_mark_request: false,
            pdf_copy_request: false,
            #[cfg(test)]
            fav_rects: Vec::new(),
            presets: kritzel_core::pen_presets::defaults(),
            preset_set: 0,
            preset_source: String::new(),
            presets_damaged: false,
            presets_changed: false,
            set_count: 3,
            set_summaries: vec![],
            sets_menu: false,
            set_dialog: None,
            pending_set_command: None,
            stylus_only: true,
            selection_bar_top: true,
            lasso_mode: Default::default(),
            sel_text_drag: false,
            lasso_touch: false,
            shortcut_eraser: false,
            held_tool: None,
            held_tool_return: None,
            previous_tool: Tool::Pen("BALLPOINT"),
            tool: Tool::Pen("BALLPOINT"),
            pen_color: PALETTE[0],
            hl_color: 0xFFFFE600,
            pen_w: 2.0,
            hl_w: 14.0,
            text_size: 16.0,
            text_color: 0xFF1A1A1A,
            text_font: None,
            text_edit: None,
            text_tap: None,
            shape_choice: ShapeChoice::Rect,
            sine_periods: kritzel_core::shapes::SINE_PERIODS,
            shape_pen: "BALLPOINT",
            shape_menu: false,
            shape_draft: None,
            shape_scene: None,
            snap_hint: None,
            move_scene: None,
            shape_hold: Default::default(),
            held_shapes: Vec::new(),
            hold_scene: None,
            hold_point: None,
            hold_delay: kritzel_core::shape_hold::DEFAULT_HOLD_MS,
            pen_wheel: false,
            pen_wheel_delay: 800,
            hold_ring: None,
            keep_ink: None,
            angle_confirmation: None,
            focus_timer: None,
            focus_settings: None,
            hold_adjustment: None,
            chart_suggestions: true,
            angle_suggestions: true,
            chart_formulas: true,
            shape_recognition: true,
            scribble_erase: true,
            scribble_erase_turns: kritzel_core::scribble_erase::DEFAULT_TURNS,
            math_mode: false,
            templates: Default::default(),
            templates_src: String::new(),
            schematic_mode: false,
            move_locked_axis: None,
            live_wires: None,
            no_wire: false,
            snap_enabled: true,
            snap_radius: 16.0,
            snap_grid: 0.0,
            snap_line_grid: true,
            snap_angle: true,
            snap_objects: true,
            snap_resize: true,
            snap_guides: 0,
            math: Default::default(),
            zoom: 1.0,
            offset: Vec2::ZERO,
            fit_pending: true,
            live: None,
            live_src: None,
            finger_stroke_at: None,
            wet_mesh: ink::LiveMeshCache::default(),
            wet_layer: render::WetLayer::default(),
            marker_layer: render::MarkerLayer::default(),
            predictor: None,
            predict_clock: Instant::now(),
            predict_origin: None,
            predict_time_ms: None,
            predict_received: None,
            predict_sync: Default::default(),
            pending_hover: Vec::new(),
            predict_hover_ms: None,
            predict_ok: false,
            erasing: false,
            erase_session: None,
            overflow_cache: HashMap::new(),
            comment_numbers: Default::default(),
            erase_reach: Vec::new(),
            press_page: None,
            eraser_mode: EraserMode::default(),
            eraser_radius: 12.0,
            eraser_speed_grow: true,
            eraser_erases_text: false,
            eraser_dynamics: Default::default(),
            fit_zoom: 1.0,
            pan_from: None,
            pan_touch: false,
            touch_down_view: None,
            lasso: None,
            sel: vec![],
            drag_sel: None,
            sel_bar: None,
            sel_bar_size: vec2(360.0, 52.0),
            show_favs: true,
            favs_changed: false,
            fav_side: Default::default(),
            pages_synced: None,
            toolbar_more: vec![],
            toolbar_order: vec![],
            fav_hint_seen: false,
            extra_pen: "BRUSH",
            goodnotes: false,
            tool_bar: Default::default(),
            tool_bar_changed: false,
            last_ink_pen: "BALLPOINT",
            row_menu: None,
            row_menu_anchor: Pos2::ZERO,
            row_menu_rect: None,
            tool_row_rect: None,
            row_left: 0.0,
            row_fold: 0,
            erase_filter: Default::default(),
            eraser_erases_tape: true,
            eraser_auto_deselect: false,
            eraser_prefs_changed: false,
            erased_covers: Vec::new(),
            clear_page_confirm: false,
            laser_line: true,
            laser_color: kritzel_core::settings::LASER_RED,
            laser: Default::default(),
            row_modern: false,
            row_labels: Vec::new(),
            lasso_rect: false,
            select_filter: Default::default(),
            select_tape: true,
            lasso_prefs_changed: false,
            text_bold: false,
            text_italic: false,
            text_underline: false,
            text_strike: false,
            text_align: Default::default(),
            text_prefs_changed: false,
            extra_pen_menu: false,
            tools_extra: vec![],
            tools_open: false,
            tools_anchor: Pos2::ZERO,
            tools_bar_rect: None,
            tools_panel_rect: None,
            tool_drag: None,
            float_rects: vec![],
            card_rects: vec![],
            color_names: Default::default(),
            color_names_changed: false,
            inset_left: 0.0,
            inset_right: 0.0,
            inset_bottom: 0.0,
            inset_seen: false,
            show_pages: true,
            navigation_pages: false,
            history_in_head: false,
            strip_scroll: 0.0,
            strip_press: None,
            strip_tracker: Default::default(),
            strip_fling: None,
            strip_bar_grab: None,
            one_note_layout: false,
            full_view: false,
            full_view_flush: false,
            ribbon: Ribbon::Draw,
            tab_color: None,
            ribbon_state: Default::default(),
            delete_page_prompt: false,
            pointer: Default::default(),
            pending_paste_at: None,
            strip_cache: Default::default(),
            flip_over: 0.0,
            flip_bottom: false,
            add_hold: None,
            add_hold_rect: None,
            overlay_top: 0.0,
            pen_dash: 0,
            presentation: None,
            git_tracked: false,
            git_incoming: false,
            changes: None,
            frame_edit: None,
            export_confirmed: false,
            pen_hover: None,
            hover_tip: None,
            hover_ring_shown: false,
            finger_undo: true,
            finger_clipboard: false,
            finger_track: None,
            strip_repaint: false,
            page_layer: Default::default(),
            under_layer: Default::default(),
            under_layer_count: 0,
            under_merge_layer: Default::default(),
            under_merge_count: 0,
            merge_cache: Default::default(),
            under_slots: None,
            page_layer_gen: 0,
            page_layer_count: 0,
            finished_page: None,
            width_menu: false,
            width_anchor: Pos2::ZERO,
            fav_edit: None,
            cache: HashMap::new(),
            textures: HashMap::new(),
            images: Default::default(),
            undo: vec![],
            redo: vec![],
            history_page: None,
            page_undo: vec![],
            table: None,
            cards: Default::default(),
            inline_table: None,
            new_table_dialog: None,
            clip_mode: Default::default(),
            quick_clip: None,
            pdf_text_mode: false,
            pdf_text_temp: false,
            pdf_text: None,
            pdf_text_cache: HashMap::new(),
            clip_job: None,
            clip_bg_job: None,
            page_redo: vec![],
            next_id: 0,
            selection_scene: None,
            media: Default::default(),
            pdf_clip: None,
            task_picker: None,
            header_dialog: None,
            search_window: None,
            search_marks: Vec::new(),
            block_gallery: None,
            size_dialog: None,
            teach: None,
            geometry_dialog: None,
            angle_tap: None,
            wave_cache: None,
            bucket: bucket::BucketOptions::default(),
            ruler: None,
            ruler_edge: None,
            ruler_drag: None,
            ruler_center_pending: false,
            input_to_paint_ms: 0.0,
            prediction_ms: 0.,
            prediction_context: "none",
            prediction_tip: pos2(f32::NAN, f32::NAN),
            split: Default::default(),
            pdf_direct: None,
            background_save: None,
            input_blocked: false,
            smoothing: 1,
            smoother: kritzel_core::stroke_tools::LiveSmoother::new(1),
            clipboard: None,
            pending_clipboard: None,
            clipboard_id: String::new(),
            clipboard_plain: None,
            clipboard_image: None,
            os_copy_pending: false,
            internal_clip_stamp: None,
            paste_wait: None,
            pending_toast: None,
            pending_action: None,
            scroll_hint_since: None,
            canvas_rect: None,
            text_icons: Icons::default(),
            symbol_art: Default::default(),
            diagram: Default::default(),
            signal: Default::default(),
            shapes_gen: 0,
            gesture: Default::default(),
            scroll_pages: false,
            endless_canvas_mode: Default::default(),
            endless_config: None,
            endless_edge: None,
            endless_menu_open: false,
            fling: None,
            wheel_glide: None,
            touchpad: Default::default(),
            scroll_probe: Default::default(),
            two_finger: None,
            fling_tracker: Default::default(),
            follow_seen: None,
            hand_tap: None,
            link_tap: None,
            link_click: None,
            comment_tool: false,
            comment_tool_drag: None,
            comment_list: None,
            link_prompt: None,
            pdf_links: Default::default(),
        }
    }

    fn page_ref(&self) -> &PageRef {
        &self.file.meta.pages[self.page]
    }
    fn elements(&self) -> &[Element] {
        if let Some(session) = &self.erase_session {
            return &session.page().elements;
        }
        self.file
            .pages
            .get(&self.page_ref().id)
            .map_or(&[], |p| &p.elements)
    }
    fn elements_mut(&mut self) -> &mut Vec<Element> {
        self.selection_scene = None;
        self.endless_edge = None;
        self.finished_page = None;
        let id = self.page_ref().id.clone();
        if let Some(preview) = self.strip_cache.get_mut(&id) {
            preview.invalidate();
            self.strip_repaint = true;
        }
        &mut self.file.pages.entry(id).or_default().elements
    }
    /// Elements of the page with this id, for an edit that is not on the current page (its preview is redrawn).
    fn other_page_elements_mut(&mut self, page: &str) -> &mut Vec<Element> {
        if page == self.page_ref().id {
            return self.elements_mut();
        }
        if let Some(preview) = self.strip_cache.get_mut(page) {
            preview.invalidate();
            self.strip_repaint = true;
        }
        self.comment_numbers.get_mut().forget(page);
        &mut self.file.pages.entry(page.to_owned()).or_default().elements
    }
    fn invalidate_shapes(&mut self) {
        self.cache.clear();
        self.finished_page = None;
        self.shapes_gen = self.shapes_gen.wrapping_add(1);
    }
    fn snapshot(&mut self) {
        let s = self.elements().to_vec();
        self.undo
            .push(kritzel_core::history::ElementEdit::Replace(s).into());
        self.redo.clear();
        // A new step: no page operation can be redone after it either.
        self.page_redo.clear();
        self.dirty = true;
    }

    fn append_element(&mut self, element: Element) {
        if let Some(edge) = &mut self.endless_edge {
            edge.include_element(&element);
        }
        let ink = matches!(element, Element::Stroke(_));
        let saved = self.finished_page.take().filter(|_| ink);
        self.selection_scene = None;
        let id = self.page_ref().id.clone();
        let elements = &mut self.file.pages.entry(id.clone()).or_default().elements;
        let len = elements.len();
        elements.push(element);
        self.finished_page = saved.and_then(|page| page.after_append(len));
        if let Some(preview) = self.strip_cache.get_mut(&id) {
            if ink {
                preview.append_from.get_or_insert(len);
            } else {
                preview.invalidate();
            }
            self.strip_repaint = true;
        }
        self.undo
            .push(kritzel_core::history::ElementEdit::RemoveSuffix(len).into());
        self.redo.clear();
        self.page_redo.clear();
        self.dirty = true;
    }
    fn hl(&self) -> bool {
        self.tool == Tool::Pen("HIGHLIGHTER")
            || (self.tool == Tool::Shape && self.shape_pen == "HIGHLIGHTER")
    }
    fn color(&self) -> u32 {
        if self.tool == Tool::Text {
            self.text_edit
                .as_ref()
                .map_or(self.text_color, |draft| draft.value.c as u32)
        } else if self.hl() {
            self.hl_color
        } else {
            self.pen_color
        }
    }
    pub(super) fn pen_cursor_color(
        &self,
        pos: Pos2,
        tip_eraser: bool,
        fallback: Color32,
    ) -> Option<Color32> {
        let over_canvas =
            (self.canvas_rect.is_some_and(|rect| rect.contains(pos))
                || self.split.editor.as_ref().is_some_and(|editor| {
                    editor.canvas_rect.is_some_and(|rect| rect.contains(pos))
                }))
                && !self.float_rects.iter().any(|r| r.contains(pos));
        if over_canvas && (tip_eraser || self.shortcut_eraser || self.tool == Tool::Eraser) {
            return None;
        }
        // Over the sheet the dot belongs to the "ink dot under the pen" setting (`hoverDot`): switched off it is
        // not drawn, and where the hover ring already marks the tip a second dot would only cover it.
        if over_canvas
            && (!self.hover_dot
                || self.hover_ring_shown
                || self
                    .split
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.hover_ring_shown))
        {
            return None;
        }
        Some(if over_canvas {
            argb(self.color())
        } else {
            fallback
        })
    }
    fn width(&self) -> f64 {
        if self.tool == Tool::Text {
            self.text_edit
                .as_ref()
                .map_or(self.text_size, |draft| draft.value.size / self.page_scale())
        } else if self.hl() {
            self.hl_w
        } else {
            self.pen_w
        }
    }
    fn pen_name(&self) -> &'static str {
        match self.tool {
            Tool::Pen(p) => p,
            Tool::Shape => self.shape_pen,
            _ => "BALLPOINT",
        }
    }

    /// Android EditorController.pageScale and InkPageView.rulerScale.
    fn page_scale(&self) -> f64 {
        (self.page_ref().w / 842.0).max(1.0)
    }

    /// Android back button: is there anything open (dialog, menu, selection, text input) that should be closed first?
    #[cfg_attr(not(target_os = "android"), allow(dead_code))] // only the Android back button
    pub fn back_pending(&self) -> bool {
        self.task_picker.is_some()
            || self.pdf_clip.is_some()
            || self.width_menu
            || self.shape_menu
            || self.media.menu
            || self.endless_menu_open
            || self.media.has_dialog()
            || self.alignment.is_some()
            || self.comment.is_some()
            || self.link_prompt.is_some()
            || self.comment_list.is_some()
            || self.delete_page_prompt
            || self.presentation.is_some()
            || self.pointer.menu.is_some()
            || self.text_edit.is_some()
            || self.cards.writing()
            || !self.sel.is_empty()
            || self
                .split
                .editor
                .as_ref()
                .is_some_and(|right| right.back_pending())
    }

    /// Saves if there are changes. Errors are returned as text.
    /// A running background save is awaited first, so that an older state never lands last.
    /// Was anything changed since the notebook was opened, saved or not? Scrolling and flipping pages are no change.
    pub fn changed_since_open(&self) -> bool {
        self.dirty || self.saved_changes
    }

    pub fn save(&mut self) -> Result<(), String> {
        // An error there sets `dirty` again; the save here then rewrites the whole state.
        let _ = self.wait_for_background_save();
        self.finish_pending_dot();
        self.finish_inline_table();
        self.finish_open_comment()?;
        if let Some(right) = &mut self.split.editor {
            right.save()?;
        }
        self.finish_erase();
        self.finish_text();
        // Only the page changed: write into the notebook, but do not touch `modified` (otherwise the
        // sync would sync a notebook just because someone flipped through it).
        let page_only = !self.dirty
            && self.pdf_direct.is_none()
            && self.path.is_some()
            && !self.read_only
            && self.remember_last_page();
        if !self.dirty && !page_only {
            return Ok(());
        }
        if let Some(pdf) = self.pdf_direct.clone() {
            return self.save_into_pdf(&pdf);
        }
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        if !page_only {
            self.remember_last_page();
            self.file.meta.modified = now_ms();
            self.saved_changes = true;
        }
        crate::host::save_notebook(&self.file, &path)
            .map_err(|e| format!("Speichern fehlgeschlagen: {e}"))?;
        self.dirty = false;
        Ok(())
    }

    /// Like [`Self::save`], but writes a copy of the notebook in its own thread. Packing the archive, a
    /// large PDF and `fsync` otherwise cost tens to hundreds of milliseconds in the UI thread depending on the
    /// notebook, exactly when the next stroke begins. If a save is already running, `dirty` stays set and it follows
    /// later. Only for intermediate states (idle pause, flipping); close and exit use [`Self::save`].
    pub fn save_in_background(&mut self) -> Result<(), String> {
        if let Some(error) = self.poll_background_save() {
            return Err(error);
        }
        self.finish_pending_dot();
        self.finish_inline_table();
        // An open comment stays open until it is saved or cancelled (otherwise e.g. switching to another
        // window closed it). Its marker stays unchanged in the notebook; [`Self::save`] closes it.
        if let Some(right) = &mut self.split.editor {
            right.save_in_background()?;
        }
        self.finish_erase();
        self.finish_text();
        if !self.dirty || self.background_save.is_some() {
            return Ok(());
        }
        let target = match (&self.pdf_direct, &self.path) {
            (Some(pdf), _) => SaveTarget::Pdf(pdf.clone()),
            (None, Some(path)) => SaveTarget::Archive(path.clone()),
            (None, None) => return Ok(()),
        };
        if matches!(target, SaveTarget::Archive(_)) {
            self.file.meta.modified = now_ms();
        }
        self.remember_last_page();
        let file = self.file.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.background_save = Some(rx);
        self.saved_changes = true;
        self.dirty = false;
        crate::host::spawn_job(move || {
            let result = match &target {
                SaveTarget::Pdf(pdf) => write_into_pdf(pdf, &file),
                SaveTarget::Archive(path) => crate::host::save_notebook(&file, path)
                    .map_err(|e| format!("Speichern fehlgeschlagen: {e}")),
            };
            let _ = tx.send(result);
        });
        Ok(())
    }

    /// Has a background save finished? An error is returned once and sets `dirty` again.
    pub fn poll_background_save(&mut self) -> Option<String> {
        let right = self
            .split
            .editor
            .as_mut()
            .and_then(|right| right.poll_background_save());
        let Some(rx) = self.background_save.as_ref() else {
            return right;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return right,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Speichern im Hintergrund abgebrochen.".into())
            }
        };
        self.background_save = None;
        result.err().inspect(|_| self.dirty = true).or(right)
    }

    /// Save an intermediate state in the background while flipping; an error appears as a notice.
    pub(super) fn save_or_toast_in_background(&mut self) {
        if let Err(error) = self.save_in_background() {
            self.pending_toast = Some(error);
        }
    }

    /// Is anything currently open for input (text box, comment, table cell, erasing), also in the notebook alongside?
    /// Autosave then waits: it would close the box.
    pub fn editing_open(&self) -> bool {
        self.text_edit.is_some()
            || self.comment.is_some()
            || self.inline_table.is_some()
            || self.note_dialog_open()
            || self.erase_session.is_some()
            || self
                .split
                .editor
                .as_ref()
                .is_some_and(|right| right.editing_open())
    }

    /// Is a background save currently running (also in the notebook alongside)?
    pub fn saving_in_background(&self) -> bool {
        self.background_save.is_some()
            || self
                .split
                .editor
                .as_ref()
                .is_some_and(|right| right.saving_in_background())
    }

    /// Waits for a running background save (also in the notebook alongside).
    pub fn wait_for_background_save(&mut self) -> Result<(), String> {
        if let Some(right) = &mut self.split.editor {
            right.wait_for_background_save()?;
        }
        let Some(rx) = self.background_save.take() else {
            return Ok(());
        };
        rx.recv()
            .unwrap_or_else(|_| Err("Speichern im Hintergrund abgebrochen.".into()))
            .inspect_err(|_| self.dirty = true)
    }

    pub(super) fn navigation_visible(&self) -> bool {
        self.presentation.is_none()
    }

    pub(super) fn open_navigation_page(&mut self, index: usize) {
        self.split.active = false;
        self.go_aligned(index, scroll::Align::Top);
    }

    /// New page like the current one, after it and its subpages (the plain "Seite hinzufügen" click).
    pub(super) fn add_navigation_page(&mut self) -> Option<usize> {
        self.add_page_at(self.page, PagePlace::After, PageKind::Like)
    }

    /// Inserts a new navigation page (paper or endless) with a chosen background template.
    #[cfg(test)]
    pub(super) fn add_navigation_page_with_template(
        &mut self,
        template: &'static str,
    ) -> Option<usize> {
        let endless = self.page_ref().endless == Some(true);
        self.add_navigation_page_kind(endless, template)
    }

    /// Inserts a new navigation page of an explicitly chosen kind (`endless` = infinite canvas vs bounded paper page,
    /// defaulting to A4 when the current page is endless) and background template.
    #[cfg(test)]
    pub(super) fn add_navigation_page_kind(
        &mut self,
        endless: bool,
        template: &'static str,
    ) -> Option<usize> {
        self.add_page_at(
            self.page,
            PagePlace::After,
            PageKind::Template { endless, template },
        )
    }

    /// Inserts a new navigation page nested one level deeper under the current page (or under `under`).
    #[cfg(test)]
    pub(super) fn add_navigation_subpage(&mut self, under: Option<usize>) -> Option<usize> {
        self.add_page_at(under.unwrap_or(self.page), PagePlace::Sub, PageKind::Like)
    }

    pub(super) fn rename_navigation_page(&mut self, id: &str, title: &str) {
        if let Some(page) = self.file.meta.pages.iter().position(|page| page.id == id)
            && self.file.meta.pages[page].title().unwrap_or_default() != title.trim()
        {
            self.record_pages(&[]);
            self.file.meta.pages[page].set_title(title);
            self.dirty = true;
        }
    }

    pub(super) fn set_navigation_page_depth(&mut self, id: &str, depth: usize) {
        if let Some(page) = self.file.meta.pages.iter().position(|page| page.id == id)
            && self.file.meta.pages[page].navigation_depth() != depth.min(8)
        {
            self.record_pages(&[]);
            self.file.meta.pages[page].set_navigation_depth(depth);
            self.dirty = true;
        }
    }

    /// Moves page `from` right after `under` and nests it one level deeper as a subpage (single undo step).
    pub(super) fn nest_navigation_page(&mut self, from: usize, under: usize) {
        let n = self.file.meta.pages.len();
        if from == under || from >= n || under >= n {
            return;
        }
        let current = self.file.meta.pages[self.page.min(n - 1)].id.clone();
        let moved_id = self.file.meta.pages[from].id.clone();
        let target_depth = (self.file.meta.pages[under].navigation_depth() + 1).min(8);
        let dest = if from < under {
            under
        } else {
            (under + 1).min(n - 1)
        };
        if from == dest && self.file.meta.pages[from].navigation_depth() == target_depth {
            return;
        }
        self.record_pages(&[]);
        if from != dest && self.file.move_paper_page(from, dest).is_err() {
            self.page_undo.pop();
            return;
        }
        if let Some(page) = self.file.meta.pages.iter_mut().find(|p| p.id == moved_id) {
            page.set_navigation_depth(target_depth);
        }
        self.page = self
            .file
            .meta
            .pages
            .iter()
            .position(|p| p.id == current)
            .unwrap_or(dest);
        self.attach_changed();
        self.finished_page = None;
        self.dirty = true;
    }

    fn go(&mut self, i: usize) {
        self.finish_pending_dot();
        self.cancel_object_touch();
        if let Err(error) = self.finish_open_comment() {
            self.pending_toast = Some(error);
        }
        self.tip_gestures.cancel();
        self.finish_erase();
        self.selection_scene = None;
        let n = self.file.meta.pages.len();
        if n == 0 {
            return;
        }
        self.finish_text();
        // The page left may have been edited: its overflowing ink and its comments' order are found again when needed.
        self.overflow_page_left();
        if let Some(page) = self.file.meta.pages.get(self.page) {
            self.comment_numbers.get_mut().forget(&page.id);
        }
        // Its steps stay in the history under its name (GitHub #2: undo stopped at every page switch, in the
        // continuous view already while scrolling past a page).
        self.name_history_page();
        self.page = i.min(n - 1);
        self.alignment = None;
        self.study.clear_selection();
        self.endless_config = None;
        self.endless_edge = None;
        self.endless_menu_open = false;
        self.history_page = Some(self.page_ref().id.clone());
        self.trim_history();
        self.live = None;
        self.cancel_shape_hold();
        self.shape_draft = None;
        self.shape_menu = false;
        self.text_edit = None;
        self.text_tap = None;
        self.sel.clear();
        self.pinch_selection.clear();
        self.lasso = None;
        self.drag_sel = None;
        self.sel_bar = None;
        self.erasing = false;
        self.pan_from = None;
        self.flip_over = 0.0;
        self.invalidate_shapes();
        self.fit_pending = true;
    }

    /// New page below the current one (like the legacy Android app's `addPage`: position `pageIndex + 1`).
    fn add_page(&mut self) {
        if self.insert_page_at(self.after_row()).is_some() && !self.scroll_pages {
            self.scroll_hint_since = Some(Instant::now());
        }
    }

    /// New blank page at position `index` (0 = at the very front), format and paper like the current page (core
    /// `insert_blank_page`); then flip there. Returns the position or `None` if it failed.
    fn insert_page_at(&mut self, index: usize) -> Option<usize> {
        let like = self.page_ref().clone();
        self.insert_page_like(index, &like)
    }

    /// New paper page at `index` modeled on `like` (format, template, spacing, paper color), with undo.
    pub(super) fn insert_page_like(&mut self, index: usize, like: &PageRef) -> Option<usize> {
        self.insert_page(index, like, false)
    }

    fn insert_page(&mut self, index: usize, like: &PageRef, canvas: bool) -> Option<usize> {
        self.insert_page_with_template(index, like, canvas, None)
    }

    fn insert_page_with_template(
        &mut self,
        index: usize,
        like: &PageRef,
        canvas: bool,
        template: Option<&str>,
    ) -> Option<usize> {
        if !canvas && !self.can_add_paper_pages() && !self.mixes_pages() {
            return None;
        }
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        if let Err(error) = self.finish_open_comment() {
            self.pending_toast = Some(error);
            return None;
        }
        self.next_id += 1;
        let id = format!("p{}-{}", now_ms(), self.next_id);
        self.record_pages(&[]);
        let inserted = if canvas {
            self.file
                .insert_canvas_page_with_template(index, &id, like, template)
        } else {
            self.file.insert_blank_page(index, &id, like)
        };
        match inserted {
            Ok(at) => {
                if !canvas
                    && let Some(tpl) = template
                    && let Err(error) =
                        kritzel_core::page_template::set(&mut self.file.meta, &id, tpl)
                {
                    self.pending_toast = Some(error);
                }
                self.dirty = true;
                self.invalidate_shapes();
                self.strip_cache.clear();
                self.go_aligned(at, scroll::Align::Top);
                Some(at)
            }
            Err(error) => {
                self.page_undo.pop();
                self.pending_toast = Some(error);
                None
            }
        }
    }

    // ------------------------------------------------------------ UI

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        pen: &PenFrame,
        peninput: &PenInput,
    ) -> Option<EdAction> {
        // Desktop stylus hover for the hover marker of every pane (split view included); Android uses `pen_hover`.
        let stylus_hover = peninput.hover_pos();
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique(STYLUS_HOVER_ID), stylus_hover));
        let act = self.editor_ui(ui, th, icons, pen, peninput.eraser || self.shortcut_eraser);
        self.route_export(act)
    }

    fn editor_ui(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        pen: &PenFrame,
        pen_eraser: bool,
    ) -> Option<EdAction> {
        // Raw tablet input bypasses egui's popup input capture.
        let overlay_open = self.input_blocked
            || egui::Popup::is_any_open(ui.ctx())
            || self.width_menu
            || self.shape_menu
            || self.media.menu
            || self.endless_menu_open
            || self.media.has_dialog()
            || self
                .block_gallery
                .as_ref()
                .is_some_and(blocks_ui::BlockGallery::has_dialog)
            || self.chart_question_open()
            || self.size_dialog.is_some()
            || self.teach.is_some()
            // "Eigene Ziffern" and the coordinate system dialog: the pen writes into the dialog, not on the page
            // behind it (user report 2026-12-17: recorded digits landed on the page).
            || self.diagram.setup.is_some()
            || self.diagram.dialog.is_some()
            || self.geometry_dialog.is_some()
            || self.alignment.is_some()
            // An open comment leaves the page behind to pan and scroll (`canvas`, `pan_only`).
            || self.split.editor.as_ref().is_some_and(|right| {
                right.alignment.is_some()
                    || right.comment.is_some()
                    || right.media.has_dialog()
                    || right.chart_question_open()
                    || right.size_dialog.is_some()
                    || right.geometry_dialog.is_some()
            })
            || self.link_prompt.is_some()
            || self.delete_page_prompt
            || self.presentation.as_ref().is_some_and(|p| p.asking)
            || self.pointer.menu.is_some();
        // The change view shows the page without bars, like a presentation.
        let present = self.presentation.is_some() || self.changes.is_some();
        let mut act = None;
        self.settle_held_tool();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, CornerRadius::ZERO, th.bg);
        // Top bar (TopAppBar 56 dp): back, title/page, pen bar, actions.
        // In the OneNote view, the ribbon with its sections instead (`editor_ribbon.rs`).
        let full_view = self.full_view && self.one_note_layout && !present;
        // Full view: the page goes flush to the top edge. The 16 pt fit margin showed as a strip of background color
        // above the page and next to the floating pens (user report 2026-11-20). Leaving restores the margin.
        if full_view != self.full_view_flush {
            self.full_view_flush = full_view;
            if !self.is_endless_page() && !self.scroll_mode() {
                if full_view && (0.0..=PAGE_TOP_MARGIN + 0.5).contains(&self.offset.y) {
                    self.offset.y = 0.0;
                } else if !full_view && self.offset.y.abs() < 0.5 {
                    self.offset.y = PAGE_TOP_MARGIN;
                }
            }
        }
        let bar_height = if present || full_view {
            0.0
        } else if self.one_note_layout {
            ribbon::BAR_HEIGHT
        } else {
            56.0
        };
        let bar = Rect::from_min_size(full.min, vec2(full.width(), bar_height));
        let bar_action = if present || full_view {
            None
        } else if self.one_note_layout {
            self.ribbon_bar(ui, bar, th, icons)
        } else {
            self.top_bar(ui, bar, th, icons)
        };
        if let Some(a) = bar_action {
            act = Some(a);
        }
        // Below: favorites and page bar (12 dp left, 8 dp top, 12 dp bottom each) and the canvas.
        // Classic view (user request, 2026-11-16): the bars float above the canvas, the page runs
        // underneath instead of ending at an edge next to them. The endless canvas keeps the fixed margin because it
        // cannot be panned to the left beyond its start.
        let below = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
        let col_top = below.top() + 8.0;
        let col_bottom = below.bottom() - 12.0;
        let classic = !self.one_note_layout && !present;
        let floating = classic && !self.is_endless_page();
        // OneNote view: sheet flush below the ribbon, unless the page bar is open.
        let strip_open = self.show_pages
            && !self.navigation_pages
            && !self.is_endless_page()
            && !present
            && !full_view;
        let full_bar = full_view.then(|| self.full_view_rect(ui, full));
        // Document alongside on the left: the floating bars stay with the notebook.
        let notebook_left = below.left()
            + if floating {
                self.notebook_start(below)
            } else {
                0.0
            };
        let mut x = notebook_left
            + if present || (self.one_note_layout && !strip_open) {
                0.0
            } else {
                12.0
            };
        // Favorites bar: a column at the left (before the page bar), or, further down, at the right or as a row at the
        // bottom (after the page bar, so the row starts next to it).
        use kritzel_core::toolbar::{FAV_COLUMN, FAV_ROW, FavSide};
        let fav_side = self.fav_side;
        let favs_wanted = classic && self.show_favs;
        let favs_left = (favs_wanted && fav_side == FavSide::Left).then(|| {
            let r = Rect::from_min_max(pos2(x, col_top), pos2(x + FAV_COLUMN, col_bottom));
            x = r.right() + 12.0;
            r
        });
        let strip = strip_open.then(|| {
            // Tab "Inhalt": titles need room, the bar widens (previews stay 96 wide).
            let width = if self.media.contents_tab && !self.media.page_select {
                (full.width() * 0.4).clamp(96.0, 280.0)
            } else {
                96.0
            };
            let r = Rect::from_min_max(pos2(x, col_top), pos2(x + width, col_bottom));
            x = r.right() + 12.0;
            r
        });
        // The snippet bar at the bottom lifts the favorites at the right and the row at the bottom above it.
        let lift = if self.block_gallery.is_some() {
            236.0 + 16.0
        } else {
            0.0
        };
        let favs_other = (favs_wanted && fav_side != FavSide::Left).then(|| {
            if fav_side == FavSide::Right {
                Rect::from_min_max(
                    pos2(below.right() - 12.0 - FAV_COLUMN, col_top),
                    pos2(
                        below.right() - 12.0,
                        (col_bottom - lift).max(col_top + 120.0),
                    ),
                )
            } else {
                // Row: as wide as it needs (at most 760), centered in the free width right of the page bar.
                let (from, to) = (x, below.right() - 12.0);
                let width = (to - from).clamp(0.0, 760.0);
                let left = from + (to - from - width) / 2.0;
                let bottom = below.bottom() - 12.0 - lift;
                Rect::from_min_max(pos2(left, bottom - FAV_ROW), pos2(left + width, bottom))
            }
        });
        let favs = favs_left.or(favs_other);
        if !floating {
            if let Some(r) = favs {
                self.favorites(ui, r, th, icons, fav_side.horizontal());
            }
            if let Some(r) = strip {
                self.strip(ui, r, th, icons);
            }
        }
        // The Goodnotes tool row must not reach over the side columns (user report 2026-12-01).
        self.row_left = if favs_left.is_some() || strip.is_some() {
            x
        } else {
            0.0
        };
        let inset = if floating && (favs_left.is_some() || strip.is_some()) {
            x - notebook_left
        } else {
            0.0
        };
        // Right column and bottom row only take space from the page where they float over it; on an endless canvas the
        // canvas itself gets smaller (below).
        let (_, inset_right, inset_bottom) =
            kritzel_core::toolbar::fav_insets(fav_side, floating && favs_other.is_some());
        self.inset_right = inset_right;
        self.inset_bottom = inset_bottom;
        let canvas_left = if floating { below.left() } else { x };
        // Bar expanded or collapsed: the page moves along, as it used to with the edge of the canvas.
        if self.inset_seen && !self.fit_pending {
            self.offset.x += inset - self.inset_left;
        }
        self.inset_left = inset;
        self.inset_seen = true;
        // Expanded part of the header bar: floats below the button, also as a target when dragging a tool.
        let tools_panel = (classic && (self.tools_open || self.tool_drag.is_some())).then(|| {
            let count = self.tools_extra.len().max(1);
            let avail = (full.width() - 24.0).max(64.0);
            let columns = Self::tool_columns(avail).min(count).max(1);
            let rows = count.div_ceil(columns);
            let size = vec2(columns as f32 * 48.0 + 16.0, rows as f32 * 48.0 + 8.0);
            let left = (self.tools_anchor.x - 8.0)
                .min(full.right() - 12.0 - size.x)
                .max(full.left() + 12.0);
            Rect::from_min_size(pos2(left, bar.bottom() + 4.0), size)
        });
        self.tools_panel_rect = tools_panel;
        self.float_rects.clear();
        if floating {
            self.float_rects.extend(favs.into_iter().chain(strip));
        }
        self.float_rects.extend(tools_panel);
        self.float_rects.extend(full_bar);
        self.float_rects
            .extend(self.frame_edit.as_ref().and_then(|edit| edit.panel));
        // The search card of the last frame (`editor_search`): it is drawn after the canvas.
        self.float_rects.extend(self.search_card);
        self.float_rects.extend(self.cards.rects());
        // Tool row of the Goodnotes style and its open menu (last frame).
        if classic {
            self.float_rects.extend(self.tool_row_block());
            self.float_rects.extend(self.row_menu_rect);
        }
        if let Some(right) = &mut self.split.editor {
            right.float_rects.clone_from(&self.float_rects);
            right.float_rects.extend(right.cards.rects());
        }
        // Snippet bar: at the bottom edge; it only takes space from the canvas and blocks nothing.
        let gallery_height = if self.block_gallery.is_some() {
            236.0
        } else {
            0.0
        };
        let gallery_full = self.block_gallery.as_ref().is_some_and(|g| g.expanded);
        let gallery_rect = if gallery_full {
            // Full screen below the header bar; the canvas underneath keeps its size.
            Rect::from_min_max(
                pos2(x, below.top() + 8.0),
                pos2(below.right() - 12.0, below.bottom() - 8.0),
            )
        } else {
            Rect::from_min_max(
                pos2(x, below.bottom() - gallery_height - 8.0),
                pos2(below.right() - 12.0, below.bottom() - 8.0),
            )
        };
        // On an endless canvas the favorites at the right or bottom shrink the canvas itself (it cannot run underneath).
        let docked = (!floating).then_some(favs_other).flatten();
        let canvas = Rect::from_min_max(
            pos2(canvas_left, below.top()),
            pos2(
                docked
                    .filter(|_| fav_side == FavSide::Right)
                    .map_or(below.right(), |r| r.left() - 12.0),
                (below.bottom()
                    - if gallery_height > 0.0 {
                        gallery_height + 16.0
                    } else {
                        0.0
                    })
                .min(
                    docked
                        .filter(|_| fav_side == FavSide::Bottom)
                        .map_or(f32::MAX, |r| r.top() - 12.0),
                ),
            ),
        );
        let allow_start = !overlay_open
            && !gallery_full
            && self.pdf_clip.is_none()
            && !self.width_menu
            && !self.shape_menu;
        let mut split = std::mem::take(&mut self.split);
        match split.ui(self, ui, canvas, th, icons, pen, pen_eraser, allow_start) {
            Ok(Some(action)) => act = Some(action),
            Ok(None) => {}
            Err(error) => act = Some(EdAction::Toast(error)),
        }
        self.split = split;
        // Preview of the output frames: panel over the canvas.
        if self.frame_edit.is_some()
            && let Some(a) = self.frame_panel_ui(ui, canvas, th)
        {
            act = Some(a);
        }
        // Full view: the floating bar lies on top of the page.
        if let Some(r) = full_bar {
            Self::float_block(ui, r, "full_view");
            if let Some(a) = self.full_view_bar(ui, r, th, icons) {
                act = Some(a);
            }
        }
        // Floating bars after the canvas: they lie on top and receive taps and drags first.
        if floating {
            if let Some(r) = favs {
                Self::float_block(ui, r, "favs");
                self.favorites(ui, r, th, icons, fav_side.horizontal());
            }
            if let Some(r) = strip {
                Self::float_block(ui, r, "strip");
                self.strip(ui, r, th, icons);
            }
        }
        if let Some(r) = tools_panel {
            // Own layer in the foreground: otherwise the selection and study bars lie on top and hide it.
            let ids = std::mem::take(&mut self.tools_extra);
            let shown = egui::Area::new(ui.scope_id().with("tools_more"))
                .order(egui::Order::Foreground)
                .fixed_pos(r.min)
                .constrain(false)
                .show(ui.ctx(), |ui| {
                    ui.allocate_rect(r, Sense::hover());
                    Self::float_block(ui, r, "tools");
                    let action = self.rail(ui, r, th, icons, true, &ids, true);
                    if ids.is_empty() {
                        // Empty target while dragging: an arrow shows that the tool can be dropped here.
                        icons.paint(
                            ui.painter(),
                            r.center(),
                            24.0,
                            "a_keyboardArrowDown",
                            th.line2,
                        );
                    }
                    action
                });
            if let Some(a) = shown.inner {
                act = Some(a);
            }
            self.tools_extra = ids;
        }
        if let Some(a) = self.tool_drag_ui(ui, th, icons) {
            act = Some(a);
        }
        let pen_action = self.pending_pen_action.take().or_else(|| {
            self.split
                .editor
                .as_mut()
                .and_then(|ed| ed.pending_pen_action.take())
        });
        if let Some(action) = pen_action {
            if let Err(error) = self.pen_action(&action, None) {
                act = Some(EdAction::Toast(error));
            }
        }
        self.collect_quick_clips(ui.ctx());
        let pending = self.pending_clipboard.take().or_else(|| {
            self.split
                .editor
                .as_mut()
                .and_then(|ed| ed.pending_clipboard.take())
        });
        if let Some(action) = pending {
            if matches!(action, clipboard::ClipboardAction::Paste) {
                self.begin_paste(None);
            } else if let Err(error) = self.clipboard_action(action) {
                act = Some(EdAction::Toast(error));
            }
        }
        let paste_at = self.pending_paste_at.take().or_else(|| {
            self.split
                .editor
                .as_mut()
                .and_then(|ed| ed.pending_paste_at.take())
        });
        if let Some(at) = paste_at {
            self.begin_paste(Some(at));
        }
        // Read-only half: revert changes made via menu, paste or page commands.
        if self.revert_read_only()
            || self
                .split
                .editor
                .as_mut()
                .is_some_and(|right| right.revert_read_only())
        {
            self.pending_toast = Some(read_only::READ_ONLY_HINT.into());
        }
        if let Some(error) = self.pending_toast.take().or_else(|| {
            self.split
                .editor
                .as_mut()
                .and_then(|right| right.pending_toast.take())
        }) {
            act = Some(EdAction::Toast(error));
        }
        if let Some(action) = self.pending_action.take().or_else(|| {
            self.split
                .editor
                .as_mut()
                .and_then(|right| right.pending_action.take())
        }) {
            act = Some(action);
        }
        if self.width_menu {
            self.width_popup(ui, th, icons);
        }
        // Goodnotes style: the tool row below the header bar and the "Seite leeren" confirmation. With a document
        // alongside it stays over the notebook's half (and folds there when that half gets narrow).
        if !self.one_note_layout && !present && !full_view {
            let span = self.notebook_span(canvas);
            self.tool_row(ui, th, icons, span);
        } else {
            self.tool_row_rect = None;
        }
        self.clear_page_dialog(ui, th);
        // Classic view: the ribbon and the full view bar show this window themselves.
        if !self.one_note_layout && !self.full_view {
            self.classic_pen_props(ui, th, icons);
        }
        if let Some(action) = self.media_dialogs(ui, th) {
            act = Some(action);
        }
        // The page menu of the sidebar and the overview (`editor_page_panel`), once per frame.
        self.strip_page_menu(ui, th, icons);
        if let Some(right) = &mut self.split.editor {
            if let Some(action) = right.media_dialogs(ui, th) {
                act = Some(action);
            }
        }
        self.table_editor_ui(ui, th);
        if let Some(right) = &mut self.split.editor {
            right.table_editor_ui(ui, th);
        }
        if let Some(action) = self.note_card_ui(ui, th) {
            act = Some(action);
        }
        if let Some(right) = &mut self.split.editor
            && let Some(action) = right.note_card_ui(ui, th)
        {
            act = Some(action);
        }
        if let Err(error) = self.pdf_clip_dialog(ui, th) {
            act = Some(EdAction::Toast(error));
        }
        if let Some(action) = self.task_picker_dialog(ui, th) {
            act = Some(action);
        }
        if let Some(action) = self.header_dialog_ui(ui) {
            act = Some(action);
        }
        self.pen_set_dialog_ui(ui);
        if let Some(canvas) = self.canvas_rect
            && self.task_add_button(ui, canvas, th)
        {
            act = Some(EdAction::TaskPicker);
        }
        self.search_dialog(ui, th, icons);
        self.block_gallery_ui(ui, th, gallery_rect);
        self.chart_question_ui(ui, th, icons);
        if let Some(right) = &mut self.split.editor {
            right.chart_question_ui(ui, th, icons);
        }
        self.size_dialog_ui(ui, th);
        if let Some(taught) = self.teach_dialog_ui(ui, th) {
            act = Some(taught);
        }
        self.geometry_dialog_ui(ui, th);
        if let Some(error) = self.delete_page_dialog(ui, th) {
            act = Some(EdAction::Toast(error));
        }
        // Page menu "Als PDF exportieren …" (sidebar or overview): the dialog with these pages.
        if self.export_pages.is_some() && act.is_none() {
            act = Some(EdAction::ExportPdf);
        }
        if std::mem::take(&mut self.strip_repaint) && strip_open {
            // Canvas input runs after the sidebar. Give its previews one pass
            // after a completed edit, including on an otherwise idle display.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_nanos(1));
        }
        // Dialogs of this frame (table, PDF clip, snippets) must not change the protected half.
        if self
            .split
            .editor
            .as_mut()
            .is_some_and(|right| right.revert_read_only())
        {
            act = Some(EdAction::Toast(read_only::READ_ONLY_HINT.into()));
        }
        act
    }

    fn canvas_ui(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        th: &Theme,
        icons: &mut Icons,
        pen: &PenFrame,
        pen_eraser: bool,
        allow_start: bool,
    ) {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("canvas", &self.file.meta.id))
                .max_rect(canvas),
        );
        self.canvas(&mut child, th, pen, pen_eraser, allow_start);
        self.note_edit_ui(ui, canvas, th, icons);
        // Per notebook (also the right one): put a finished cut-out clip in place; free without a job.
        self.poll_clip_background(ui.ctx());
        self.selection_bar_ui(ui, th);
        if self.has_page_navigation() {
            self.nav(ui, canvas, th, icons);
            // Zoom and "Seite einpassen" next to the page numbers (`editor_zoom`).
            self.zoom_pill(ui, canvas, th, icons);
        }
        self.flip_hint(ui, canvas);
        self.add_page_hold(ui, canvas, th, icons);
        self.presentation_ui(ui, canvas, th, icons);
        self.changes_ui(ui, canvas, th, icons);
        self.incoming_ui(ui, canvas, th, icons);
    }

    /// IconButton 38 dp (top bar).
    fn icon_btn(
        ui: &mut Ui,
        c: Pos2,
        icon: &'static str,
        title: &str,
        disabled: bool,
        th: &Theme,
        icons: &mut Icons,
    ) -> egui::Response {
        let r = Rect::from_center_size(c, vec2(38.0, 38.0));
        let resp = ui.interact(
            r,
            ui.scope_id().with((icon, title, c.x as i32, c.y as i32)),
            Sense::click(),
        );
        let resp = Self::toolbar_tooltip(resp, || crate::i18n::tx(title));
        if resp.hovered() && !disabled {
            ui.painter().circle_filled(c, 19.0, th.surface2);
        }
        icons.paint(
            ui.painter(),
            c,
            24.0,
            icon,
            if disabled {
                th.ink.gamma_multiply(0.38)
            } else {
                th.ink
            },
        );
        resp
    }

    fn toolbar_tooltip(resp: egui::Response, label: impl FnOnce() -> String) -> egui::Response {
        if cfg!(target_os = "android") {
            // A stylus hovering near the tablet toolbar can keep a tooltip over an adjacent tool.
            resp
        } else {
            resp.on_hover_text(label())
        }
    }

    /// SymbolButton 44 dp, radius 12, selected = primaryContainer.
    fn symbol_btn(
        ui: &mut Ui,
        c: Pos2,
        icon: &'static str,
        title: &str,
        on: bool,
        th: &Theme,
        icons: &mut Icons,
        accent: Color32,
    ) -> egui::Response {
        let r = Rect::from_center_size(c, vec2(44.0, 44.0));
        let resp = ui
            .interact(
                r,
                ui.scope_id().with((icon, title, c.y as i32)),
                Sense::click_and_drag(),
            )
            .on_hover_text(crate::i18n::tx(title));
        let p = ui.painter();
        if on {
            p.rect_filled(r, CornerRadius::same(12), th.accc);
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(12), th.surface2);
        }
        icons.paint(p, c, 24.0, icon, if on { accent } else { th.ink });
        resp
    }

    fn top_bar(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let mut act = None;
        let p = ui.painter().clone();
        let cy = bar.top() + 28.0;
        let stacked = bar.height() > 56.0;
        if Self::icon_btn(
            ui,
            pos2(bar.left() + 28.0, cy),
            "m_back",
            "Zurück",
            false,
            th,
            icons,
        )
        .clicked()
        {
            act = Some(EdAction::Back);
        }
        let tx = bar.left() + 56.0;
        let show_title = !stacked || bar.width() >= 500.0;
        let mut title_w = 150.0;
        if show_title {
            let title = format!(
                "{}{}",
                self.file.meta.title,
                // The legacy Android app shows no dot for unsaved changes (the notebook saves itself).
                if self.dirty && !cfg!(target_os = "android") {
                    " •"
                } else {
                    ""
                }
            );
            // Width after the title: at least 150 dp like the legacy Android app, on wide windows up to one fifth.
            let title_max = (bar.width() * 0.2).clamp(150.0, 320.0);
            let g = p.layout(title, font(17.0, W::Semi), th.ink, title_max);
            let shown = if g.rows.len() > 1 {
                format!("{}…", g.rows[0].text().trim_end())
            } else {
                g.text().to_string()
            };
            title_w = g.rows.first().map_or(0.0, |row| row.rect().width()) + 12.0;
            title_w = title_w.clamp(150.0, title_max + 12.0);
            p.text(
                pos2(tx, cy - 8.0),
                Align2::LEFT_CENTER,
                shown,
                font(17.0, W::Semi),
                th.ink,
            );
            let page_label = if kritzel_core::endless::single_canvas(&self.file.meta) {
                "Endlosfläche".into()
            } else {
                {
                    // Comment pages do not count (`editor_comment_page`).
                    let (n, of) = self.page_numbers();
                    format!("Seite {n} von {of}")
                }
            };
            // Tablet like the legacy Android app: tap the title = rename, tap "Seite x von y" = go to page.
            if cfg!(target_os = "android") {
                let title_hit = Rect::from_min_size(pos2(tx, cy - 22.0), vec2(title_w, 28.0));
                let page_hit = Rect::from_min_size(pos2(tx, cy + 2.0), vec2(130.0, 24.0));
                if ui
                    .interact(title_hit, ui.scope_id().with("title_tap"), Sense::click())
                    .clicked()
                {
                    self.open_rename_dialog();
                }
                if !kritzel_core::endless::single_canvas(&self.file.meta)
                    && ui
                        .interact(page_hit, ui.scope_id().with("page_tap"), Sense::click())
                        .clicked()
                {
                    self.open_jump_dialog();
                }
            }
            p.text(
                pos2(tx, cy + 12.0),
                Align2::LEFT_CENTER,
                crate::i18n::tx(&page_label),
                font(11.0, W::Medium),
                th.acc,
            );
        }
        // Pen bar. Classic: Kugelschreiber, Füller, Bleistift (tapping it again: the further pens behind it) and the
        // marker, then color/width as a pill. Goodnotes style: Pen (the pen in use; the kinds are in the tool row)
        // and Marker (user requests 2026-11-30).
        let mut x = if show_title {
            tx + title_w + 16.0 + 19.0
        } else {
            bar.left() + 70.0
        };
        if let Tool::Pen(k) = self.tool {
            if k != "HIGHLIGHTER" {
                self.last_ink_pen = k;
            }
            if k == "PENCIL" || kritzel_core::pen_presets::EXTRA_KINDS.contains(&k) {
                self.extra_pen = k;
            }
        }
        if !matches!(
            self.extra_pen,
            "PENCIL" | "BRUSH" | "CALLIGRAPHY" | "CRAYON" | "REAL_BALLPOINT"
        ) {
            self.extra_pen = "PENCIL";
        }
        // (pen kind shown, has a menu behind it)
        let buttons: Vec<(&'static str, bool)> = if self.goodnotes {
            vec![(self.last_ink_pen, false), ("HIGHLIGHTER", false)]
        } else {
            vec![
                ("BALLPOINT", false),
                ("FOUNTAIN", false),
                (self.extra_pen, true),
                ("HIGHLIGHTER", false),
            ]
        };
        let (hl_color, pen_color) = (self.hl_color, self.pen_color);
        let tip = move |kind: &str| {
            argb(if kind == "HIGHLIGHTER" {
                hl_color
            } else {
                pen_color
            })
        };
        for (k, menu) in buttons {
            let on = self.tool == Tool::Pen(k);
            let r = Rect::from_center_size(pos2(x, cy), vec2(38.0, 38.0));
            let label = crate::i18n::tx(kritzel_core::pen_presets::kind_label(k)).to_string();
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("pen", if menu { "extra" } else { k })),
                    Sense::click(),
                )
                .on_hover_text(if menu {
                    crate::i18n::trs(format!(
                        "{label} (nochmal tippen: Pinsel, Kalligrafiefeder, Buntstift, Kugelschreiber (echt))"
                    ))
                } else {
                    label
                });
            if on {
                p.rect_filled(r, CornerRadius::same(12), th.accc);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(12), th.surface2);
            }
            if !self
                .symbol_art
                .paint_symbol(&p, r.center(), 26.0, k, tip(k), th.dark)
            {
                icons.paint(
                    &p,
                    r.center(),
                    22.0,
                    "g_FOUNTAIN",
                    if on { th.acc } else { th.ink },
                );
            }
            if menu {
                // Small triangle at the bottom right: there is a choice behind this.
                icons.paint(
                    &p,
                    r.right_bottom() - vec2(7.0, 7.0),
                    12.0,
                    "a_arrowDropDown",
                    th.muted,
                );
            }
            if resp.clicked() {
                if menu && on {
                    self.extra_pen_menu = !self.extra_pen_menu;
                } else {
                    self.select_tool(Tool::Pen(k));
                }
            }
            if menu {
                let mut chosen = None;
                let current = k;
                egui::Popup::from_response(&resp)
                    .open_bool(&mut self.extra_pen_menu)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .app_menu()
                    .show(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for kind in
                            std::iter::once("PENCIL").chain(kritzel_core::pen_presets::EXTRA_KINDS)
                        {
                            let (row, hit) =
                                ui.allocate_exact_size(vec2(236.0, 44.0), Sense::click());
                            if kind == current {
                                ui.painter()
                                    .rect_filled(row, CornerRadius::same(10), th.accc);
                            } else if hit.hovered() {
                                ui.painter()
                                    .rect_filled(row, CornerRadius::same(10), th.surface2);
                            }
                            self.symbol_art.paint_symbol(
                                ui.painter(),
                                pos2(row.left() + 26.0, row.center().y),
                                28.0,
                                kind,
                                tip(kind),
                                th.dark,
                            );
                            ui.painter().text(
                                pos2(row.left() + 52.0, row.center().y),
                                Align2::LEFT_CENTER,
                                crate::i18n::tx(kritzel_core::pen_presets::kind_label(kind)),
                                font(15.0, W::Medium),
                                th.ink,
                            );
                            if hit.clicked() {
                                chosen = Some(kind);
                                ui.close();
                            }
                        }
                    });
                if let Some(kind) = chosen {
                    self.extra_pen = kind;
                    self.select_tool(Tool::Pen(kind));
                }
            }
            x += 38.0;
        }
        x += 6.0 - 19.0;
        let goodnotes = self.goodnotes;
        let eraser = self.tool == Tool::Eraser;
        let wtxt = if eraser {
            fmt_w(self.eraser_radius)
        } else {
            fmt_w(self.width())
        };
        let tw = p
            .layout_no_wrap(wtxt.clone(), font(15.0, W::Semi), th.ink)
            .size()
            .x;
        let pill = Rect::from_min_size(
            pos2(x, cy - 17.0),
            vec2(
                if goodnotes {
                    0.0
                } else {
                    10.0 + 16.0 + 8.0 + tw + 8.0 + 18.0 + 10.0
                },
                34.0,
            ),
        );
        let presp = ui
            .interact(pill, ui.scope_id().with("widthpill"), Sense::click())
            .on_hover_text(crate::i18n::t("Farbe und Dicke"));
        let pill_painter = if goodnotes {
            p.with_clip_rect(Rect::NOTHING)
        } else {
            p.clone()
        };
        let p = pill_painter;
        p.rect_filled(
            pill,
            CornerRadius::same(12),
            if presp.hovered() {
                th.line2
            } else {
                th.surface2
            },
        );
        let dot = pos2(pill.left() + 18.0, cy);
        if eraser {
            // Eraser: ring instead of a color dot; the number is the eraser size.
            p.circle_stroke(dot, 7.0, Stroke::new(2.0, th.ink));
        } else {
            p.circle_filled(dot, 8.0, argb(self.color()));
            p.circle_stroke(dot, 8.0, Stroke::new(1.0, th.line2));
        }
        p.text(
            pos2(dot.x + 16.0, cy),
            Align2::LEFT_CENTER,
            wtxt,
            font(15.0, W::Semi),
            th.ink,
        );
        icons.paint(
            &p,
            pos2(pill.right() - 19.0, cy),
            18.0,
            "a_arrowDropDown",
            th.ink,
        );
        if presp.clicked() && !goodnotes {
            self.width_menu = !self.width_menu;
            self.width_anchor = pill.left_bottom();
        }
        // Actions on the right (38 dp each): undo … more
        // Pages in the notebook: the icon shows the current view (like the web app, left of "Seite einpassen" / fit
        // page).
        let endless = self.active().is_endless_page();
        let scroll_possible = self.active().scroll_possible();
        let (view_icon, view_title) = if endless {
            ("r_endless", "Endlosblatt – Ansicht und Inhalt")
        } else if self.active().scroll_mode() {
            ("r_scroll", "Seiten: Scrollen (zu Blättern wechseln)")
        } else {
            ("r_flip", "Seiten: Blättern (zu Scrollen wechseln)")
        };
        // Icons in outline style like the tools on the left, listed from the right. Page overview is in the ⋮ menu,
        // "Zweites Heft daneben" (second notebook alongside) and the presentation in the view menu (project decisions
        // 2026-11-16 and 2026-12-12): the row was too crowded.
        let actions: [(&'static str, &str); 10] = [
            ("r_more", "Mehr"),
            // Settings are important enough for their own button (user request 2026-11-24), right next to ⋮
            // (2026-12-12); "Seite einpassen" moved to the zoom at the bottom right.
            ("r_gear", "Einstellungen"),
            ("r_side", "Ansicht"),
            ("r_share", "Teilen und exportieren"),
            ("r_image", "Bild einfügen"),
            (view_icon, view_title),
            ("r_comment", "Kommentar einfügen"),
            ("r_search", "Suchen"),
            ("r_redo", "Wiederholen"),
            ("r_undo", "Rückgängig"),
        ];
        // Tablet: 48 dp per action (touch target), PC 38 dp.
        let step = if cfg!(target_os = "android") {
            48.0
        } else {
            38.0
        };
        let columns = Self::header_columns(bar.width());
        let mut index = 0;
        for (icon, title) in actions {
            // On the tablet, flip/scroll is in the ⋮ menu; "Bild einfügen" (insert image) is in the header bar as in
            // the legacy Android app. "Teilen und exportieren" (share and export, PDF) is only in the ⋮ menu there.
            if (cfg!(target_os = "android") && matches!(icon, "r_flip" | "r_scroll" | "r_share"))
                || (!scroll_possible && matches!(icon, "r_flip" | "r_scroll"))
            {
                continue;
            }
            let disabled = (icon == "r_undo" && !self.active().can_undo())
                || (icon == "r_redo" && !self.active().can_redo());
            let center = if stacked {
                pos2(
                    bar.right() - 27.0 - (index % columns) as f32 * 38.0,
                    bar.top() + 77.0 + (index / columns) as f32 * 42.0,
                )
            } else {
                pos2(bar.right() - 27.0 - index as f32 * step, cy)
            };
            let response = Self::icon_btn(ui, center, icon, title, disabled, th, icons);
            if response.clicked() && !disabled {
                match icon {
                    "r_undo" => self.active_mut().do_undo(),
                    "r_redo" => self.active_mut().do_redo(),
                    "r_gear" => act = Some(EdAction::Settings),
                    "r_comment" => self.active_mut().toggle_comment_tool(),
                    "r_flip" | "r_scroll" => {
                        let scroll = icon == "r_flip";
                        // Switch immediately (page, zoom and position stay); the app saves the setting.
                        self.set_scroll_pages(scroll);
                        act = Some(EdAction::PageView(scroll));
                    }
                    "r_more" => self.media.menu = !self.media.menu,
                    "r_endless" => self.endless_menu_open = !self.endless_menu_open,
                    "r_image" => {
                        if let Err(error) = self.active_mut().pick_image(ui.ctx()) {
                            act = Some(EdAction::Toast(error));
                        }
                    }
                    "r_search" => self.begin_search(),
                    // Menu below (like share in the OneNote view).
                    "r_share" => {}
                    _ => {
                        act = Some(EdAction::Toast(format!(
                            "{title}: wird nach der Port-Liste aus der Android-App übernommen."
                        )))
                    }
                }
            }
            if icon == "r_side"
                && let Some(action) = self.view_popup(ui, &response, th, icons)
            {
                act = Some(action);
            }
            if icon == "r_share" {
                egui::Popup::menu(&response).app_menu().show(|ui| {
                    ui.set_width(pointer::menu_width(
                        ui,
                        [
                            ("Als PDF exportieren …", ""),
                            ("Exportieren als …", ""),
                            ("Seite als Bild teilen", ""),
                        ],
                    ));
                    if pointer::menu_row(
                        ui,
                        icons,
                        th,
                        "a_pictureAsPdf",
                        "Als PDF exportieren …",
                        "",
                        true,
                    )
                    .clicked()
                    {
                        act = Some(EdAction::ExportPdf);
                        ui.close();
                    }
                    // Other apps' formats (`export_as_dialog`, core `interchange`), e.g. Xournal++.
                    if pointer::menu_row(ui, icons, th, "mi_SaveAlt", "Exportieren als …", "", true)
                        .on_hover_text(crate::i18n::t(
                            "Im Format einer anderen App speichern, z. B. Xournal++ oder Excalidraw",
                        ))
                        .clicked()
                    {
                        act = Some(EdAction::ExportAs);
                        ui.close();
                    }
                    if pointer::menu_row(
                        ui,
                        icons,
                        th,
                        "mi_Share",
                        "Seite als Bild teilen",
                        "",
                        true,
                    )
                    .on_hover_text(crate::i18n::t(
                        "Kopiert die Seite als Bild in die Zwischenablage",
                    ))
                    .clicked()
                    {
                        act = Some(EdAction::SharePageImage);
                        ui.close();
                    }
                });
            }
            if icon == "r_more" {
                if let Some(action) = self.media_menu(&response, th, icons) {
                    act = Some(action);
                }
            }
            if icon == "r_endless" {
                self.endless_menu(&response, th, icons);
            }
            index += 1;
        }
        // Tools directly after the color/width pill, as far as they fit before the actions. The rest and everything
        // the user moved out (`toolbarMore`) is in the expandable part behind the arrow.
        let mut shown = [0u8; RAIL_ORDER.len()];
        let mut keys = [""; RAIL_ORDER.len()];
        let mut count = 0;
        // In the user's order (`toolbarOrder`); `RAIL_ORDER[i]` belongs to `TOOLS[i]`.
        let ordered = kritzel_core::toolbar::order(&self.toolbar_order)
            .into_iter()
            .filter_map(|key| {
                kritzel_core::toolbar::TOOLS
                    .iter()
                    .position(|(k, _)| *k == key)
                    .map(|i| RAIL_ORDER[i])
            });
        for id in ordered {
            if self.show_tool(id) {
                shown[count] = id;
                keys[count] = rail_key(id);
                count += 1;
            }
        }
        let actions_left = bar.right() - 27.0 - (index.max(1) - 1) as f32 * step - 19.0;
        let start = pill.right() + 12.0;
        let slots = ((actions_left - 12.0 - start) / 48.0).floor().max(0.0) as usize;
        let (row, extra) = kritzel_core::toolbar::layout(&keys[..count], &self.toolbar_more, slots);
        let row: Vec<u8> = row.into_iter().map(|i| shown[i]).collect();
        self.tools_extra.clear();
        self.tools_extra.extend(extra.into_iter().map(|i| shown[i]));
        let r = Rect::from_min_size(
            pos2(start - 8.0, bar.top()),
            vec2(row.len() as f32 * 48.0 + 16.0, bar.height()),
        );
        self.tools_bar_rect = Some(Rect::from_min_max(
            r.min,
            pos2(actions_left.max(r.right()), r.bottom()),
        ));
        // The icon center is at +28 dp; the header bar has its center at +28 dp.
        if let Some(a) = self.rail(ui, r, th, icons, true, &row, false) {
            act = Some(a);
        }
        let more = pos2(r.right() + 16.0, cy);
        self.tools_anchor = pos2(more.x - 24.0, bar.bottom());
        if self.tools_extra.is_empty() {
            self.tools_open = false;
        } else {
            let (icon, title) = if self.tools_open {
                ("a_keyboardArrowUp", "Weitere Werkzeuge einklappen")
            } else {
                ("a_keyboardArrowDown", "Weitere Werkzeuge ausklappen")
            };
            if Self::symbol_btn(ui, more, icon, title, self.tools_open, th, icons, th.acc).clicked()
            {
                self.tools_open = !self.tools_open;
            }
        }
        act
    }

    /// Area of a floating bar: catches pointers so that the canvas underneath gets none of them.
    fn float_block(ui: &Ui, r: Rect, name: &str) {
        ui.interact(
            r,
            ui.scope_id().with(("float", name)),
            Sense::click_and_drag(),
        );
    }

    /// Show the dragged tool at the pointer and sort it in on release: in the expanded part = only there,
    /// in the header bar = always visible.
    fn tool_drag_ui(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons) -> Option<EdAction> {
        let id = self.tool_drag?;
        let (pos, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        if down {
            if let Some(pos) = pos {
                let p = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("tool_drag"),
                ));
                let r = Rect::from_center_size(pos, vec2(44.0, 44.0));
                p.rect_filled(r, CornerRadius::same(12), th.accc);
                icons.paint(&p, pos, 24.0, Self::rail_icon(id), th.acc);
            }
            return None;
        }
        self.tool_drag = None;
        let pos = pos?;
        let more = if self.tools_panel_rect.is_some_and(|r| r.contains(pos)) {
            true
        } else if self.tools_bar_rect.is_some_and(|r| r.contains(pos)) {
            false
        } else {
            return None;
        };
        let next = kritzel_core::toolbar::set_more(&self.toolbar_more, rail_key(id), more);
        (next != self.toolbar_more).then_some(EdAction::ToolbarMore(next))
    }

    /// Move the favorites bar to another side. The page is fitted again, because the free width or height changes
    /// (a plain hide/show keeps the zoom). Takes the stored setting too: nothing happens if the side is the same.
    pub fn set_fav_side(&mut self, side: kritzel_core::toolbar::FavSide) {
        if self.fav_side != side {
            self.fav_side = side;
            self.fit_pending = true;
        }
    }

    /// The menu choice "Stifteleiste": remember it in the settings as well.
    pub(super) fn choose_fav_side(&mut self, side: kritzel_core::toolbar::FavSide) {
        if self.fav_side != side {
            self.set_fav_side(side);
            self.favs_changed = true;
        }
    }

    fn header_columns(width: f32) -> usize {
        ((width - 16.0) / 38.0).floor().max(1.0) as usize
    }

    fn set_width(&mut self, w: f64) {
        if self.tool == Tool::Text {
            self.text_size = w.clamp(8.0, 64.0);
            let size = self.text_size * self.page_scale();
            if let Some(draft) = &mut self.text_edit {
                draft.value.size = size;
            }
        } else if self.hl() {
            self.hl_w = w
        } else {
            self.pen_w = w
        }
    }

    fn do_undo(&mut self) {
        self.angle_confirmation = None;
        // An open comment takes undo and redo of the main toolbar (its sheet has its own history).
        if self.comment_history(false) {
            return;
        }
        if self.read_only {
            self.pending_toast = Some(read_only::READ_ONLY_HINT.into());
            return;
        }
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        self.shape_draft = None;
        self.text_tap = None;
        self.sel.clear();
        self.sel_bar = None;
        self.drag_sel = None;
        // Page operations and element steps in the order they happened.
        let page_first = self
            .page_undo
            .last()
            .is_some_and(|snap| snap.at >= self.undo.len());
        if !page_first && let Some(s) = self.undo.pop() {
            let s = self.show_history_page(s);
            let cur = s.apply(self);
            self.redo.push(cur);
            self.invalidate_shapes();
            self.dirty = true;
        } else {
            self.undo_pages();
        }
    }
    fn do_redo(&mut self) {
        self.angle_confirmation = None;
        if self.comment_history(true) {
            return;
        }
        if self.read_only {
            self.pending_toast = Some(read_only::READ_ONLY_HINT.into());
            return;
        }
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        self.shape_draft = None;
        self.text_tap = None;
        self.sel.clear();
        self.sel_bar = None;
        self.drag_sel = None;
        let page_first = self
            .page_redo
            .last()
            .is_some_and(|snap| snap.at >= self.redo.len());
        if !page_first && let Some(s) = self.redo.pop() {
            let s = self.show_history_page(s);
            let cur = s.apply(self);
            self.undo.push(cur);
            self.invalidate_shapes();
            self.dirty = true;
        } else {
            self.redo_pages();
        }
    }

    /// Outline with its own rounding at top and bottom. `rect_filled` limits every corner to half the height; here the
    /// top corners may be larger, as long as top and bottom together fit the height.
    fn tab_outline(r: Rect, top: f32, bottom: f32) -> Vec<Pos2> {
        let fit = (r.height() / (top + bottom))
            .min(r.width() / (2.0 * top.max(bottom)))
            .min(1.0);
        let (top, bottom) = (top * fit, bottom * fit);
        let corners = [
            (pos2(r.right() - bottom, r.bottom() - bottom), bottom, 0.0),
            (pos2(r.left() + bottom, r.bottom() - bottom), bottom, 1.0),
            (pos2(r.left() + top, r.top() + top), top, 2.0),
            (pos2(r.right() - top, r.top() + top), top, 3.0),
        ];
        let mut points = Vec::with_capacity(36);
        for (center, radius, quadrant) in corners {
            for step in 0..=8 {
                let angle = (quadrant + step as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
                points.push(center + radius * vec2(angle.cos(), angle.sin()));
            }
        }
        points
    }

    /// Soft shadow under floating surfaces. A hard, offset shadow looked like a second border over a light
    /// page.
    fn soft_shadow(p: &egui::Painter, r: Rect, radius: u8, th: &Theme) {
        p.add(
            egui::epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: Color32::from_black_alpha(if th.dark { 70 } else { 24 }),
            }
            .as_shape(r, CornerRadius::same(radius)),
        );
    }

    /// GlassSurface: surface with radius 24 and shadow.
    /// Like Android `GlassSurface`: frosted glass (dark #1E1F24 at 74 %, light white at 76 %), 1 dp border, soft
    /// shadow.
    pub(super) fn panel(ui: &Ui, r: Rect, th: &Theme, alpha: f32) {
        let p = ui.painter();
        Self::soft_shadow(p, r, 24, th);
        let a = if th.dark { 0.74 } else { 0.76 } * alpha;
        let glass = th.glass_surface(a);
        p.rect(
            r,
            CornerRadius::same(24),
            glass,
            Stroke::new(1.0, th.line),
            StrokeKind::Inside,
        );
    }

    /// Like Android `visiblePenColor`: lighten or darken the pen color if it would be poorly visible on the button
    /// background.
    fn visible_pen_color(c: Color32, bg: Color32) -> Color32 {
        fn lum(c: Color32) -> f32 {
            let l = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
        }
        let (lc, lb) = (lum(c), lum(bg));
        if (lc - lb).abs() >= 0.22 {
            return c;
        }
        let mix = |t: Color32, k: f32| {
            let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
            Color32::from_rgb(f(c.r(), t.r()), f(c.g(), t.g()), f(c.b(), t.b()))
        };
        if lb < 0.5 {
            mix(Color32::WHITE, 0.40)
        } else {
            mix(Color32::BLACK, 0.60)
        }
    }

    fn show_tool(&self, id: u8) -> bool {
        (id != 10 || !self.is_endless_page())
            && (id != 14 || self.active().has_pdf_pages())
            && (id != 11 || self.one_note_layout)
            // On the tablet the pen draws anyway and the finger pans: "Nur der Stift" (only the pen, 13) and "Zeichnen
            // und Halten" (draw and hold, 12) stay in the settings there and take no room in the toolbar.
            && (!cfg!(target_os = "android") || (id != 12 && id != 13 && id != 5))
            // Tablet: "PDF-Text markieren" (select PDF text) is dropped (a long finger press on PDF text selects it),
            // as is the "Lieblingsstifte" (favourite pens) button (the favorites bar stays visible).
            && (!cfg!(target_os = "android") || (id != 14 && id != 8))
    }

    fn tool_columns(width: f32) -> usize {
        ((width - 16.0) / 48.0).floor().max(1.0) as usize
    }

    /// Tools of the classic header bar: icon, tooltip text, number.
    const RAIL_ITEMS: [(&'static str, &'static str, u8); 12] = [
        ("m_pan", "Handwerkzeug", 11),
        (
            "g_erase",
            "Radierer (nochmal tippen: Pixel / ganzer Strich)",
            0,
        ),
        ("g_lasso", "Lasso", 1),
        ("g_text", "Text", 2),
        ("ag_shape", "Formen (nochmal tippen: Auswahl)", 3),
        ("m_ibeam", "PDF-Text markieren und kopieren", 14),
        ("ag_ruler", "Lineal", 5),
        (
            "r_laser",
            "Laserpointer: Linie, die wieder verschwindet",
            18,
        ),
        // Paint bucket (GitHub #2); a long press opens its options.
        (
            "mi_FormatColorFill",
            "Farbeimer: Fläche antippen und füllen (lange drücken: Optionen)",
            19,
        ),
        // The modes (shape on hold, math, magnet, only the pen) behind one button (user request 2026-11-24).
        (
            "mi_Tune",
            "Modi: Form beim Halten, Mathe, Magnet, nur der Stift zeichnet",
            17,
        ),
        // Tape and study mode share this button; in study mode it shows `a_school` (`Editor::rail`).
        ("ag_cover", "Abdecken (Klebeband): Bereich aufziehen", 6),
        ("a_extension", "Bausteine (eigene Symbole)", 9),
    ];

    fn rail_icon(id: u8) -> &'static str {
        Self::RAIL_ITEMS
            .iter()
            .find(|item| item.2 == id)
            .map_or("m_more", |item| item.0)
    }

    /// The given tools as a row in the header bar or as the expanded part below it.
    fn rail(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        th: &Theme,
        icons: &mut Icons,
        horizontal: bool,
        ids: &[u8],
        panel: bool,
    ) -> Option<EdAction> {
        let mut act = None;
        if panel {
            Self::panel(ui, r, th, 1.0);
        }
        let cx = r.center().x;
        let mut y = r.top() + 8.0 + 22.0;
        let items = Self::RAIL_ITEMS;
        let columns = Self::tool_columns(r.width());
        let mut index = 0;
        // In the order of `ids` (the user's header bar order).
        for &want in ids {
            let Some(&(mut icon, mut title, id)) = items.iter().find(|item| item.2 == want) else {
                continue;
            };
            // Tape and study mode share one button: in study mode it shows the study mode and ends it.
            let studying = id == 6 && self.active().study.state.active;
            if studying {
                (icon, title) = ("a_school", "Lernmodus beenden");
            }
            if !horizontal && (id == 3 || id == 9) {
                ui.painter().line_segment(
                    [pos2(cx - 16.0, y - 24.0), pos2(cx + 16.0, y - 24.0)],
                    Stroke::new(1.0, th.line2),
                );
                y += 8.0;
            }
            let on = match id {
                0 => self.tool == Tool::Eraser,
                1 => self.tool == Tool::Lasso,
                2 => self.tool == Tool::Text,
                18 => self.tool == Tool::Laser,
                19 => self.tool == Tool::Bucket,
                3 => self.tool == Tool::Shape,
                5 => self.active().ruler.is_some(),
                6 => self.active().study.covering || studying,
                8 => self.show_favs,
                9 => self.block_gallery.is_some(),
                10 => self.show_pages,
                11 => self.tool == Tool::Hand,
                12 => self.shape_recognition,
                15 => self.math_mode,
                16 => self.snap_enabled,
                13 => self.stylus_only,
                14 => self.active().pdf_text_mode,
                17 => self.modes_on() > 0,
                _ => false,
            };
            let center = if horizontal {
                r.min
                    + vec2(
                        32.0 + (index % columns) as f32 * 48.0,
                        28.0 + (index / columns) as f32 * 48.0,
                    )
            } else {
                pos2(cx, y)
            };
            let response = Self::symbol_btn(ui, center, icon, title, on, th, icons, th.acc);
            // Right-click or long press: decide whether the tool always stays in the row. Dragging works too.
            let in_more = self.toolbar_more.iter().any(|k| k == rail_key(id));
            if id == 19 {
                // Paint bucket: a tap opens its options right away (the pin option stays with dragging).
                egui::Popup::menu(&response)
                    .app_menu()
                    .show(|ui| self.bucket_menu_items(ui, th));
            } else {
                egui::Popup::context_menu(&response).app_menu().show(|ui| {
                    if id == 15 {
                        self.math_menu_items(ui, th);
                        ui.separator();
                    }
                    let label = if in_more {
                        "Immer in der Kopfzeile anzeigen"
                    } else {
                        "Nur ausgeklappt anzeigen"
                    };
                    if ui.button(crate::i18n::tx(label)).clicked() {
                        act = Some(EdAction::ToolbarMore(kritzel_core::toolbar::set_more(
                            &self.toolbar_more,
                            rail_key(id),
                            !in_more,
                        )));
                        ui.close();
                    }
                });
            }
            if response.drag_started() {
                self.tool_drag = Some(id);
            }
            if id == 0 && self.tool == Tool::Eraser {
                ui.painter().text(
                    center + vec2(14.0, 14.0),
                    Align2::CENTER_CENTER,
                    match self.eraser_mode {
                        EraserMode::Pixel => "Px",
                        EraserMode::Standard => "Std",
                        EraserMode::Stroke => "—",
                    },
                    font(11.0, W::Semi),
                    th.acc,
                );
            }
            if response.clicked() {
                match id {
                    0 => {
                        if self.tool == Tool::Eraser {
                            self.choose_eraser_mode(match self.eraser_mode {
                                EraserMode::Stroke => EraserMode::Pixel,
                                EraserMode::Pixel => EraserMode::Standard,
                                EraserMode::Standard => EraserMode::Stroke,
                            });
                            act = Some(EdAction::Toast(eraser_mode_label(self.eraser_mode).into()));
                        }
                        self.select_tool(Tool::Eraser);
                    }
                    1 => self.select_tool(Tool::Lasso),
                    2 => self.select_tool(Tool::Text),
                    18 => self.toggle_tool(Tool::Laser),
                    19 => {
                        if self.tool != Tool::Bucket {
                            self.select_tool(Tool::Bucket);
                        }
                    }
                    3 => {
                        // Goodnotes style: the shapes are in the tool row; tapping the header button again
                        // returns to the previous pen (user report 2026-12-10).
                        if self.goodnotes {
                            self.toggle_tool(Tool::Shape);
                        } else {
                            let open = !self.shape_menu;
                            self.select_tool(Tool::Shape);
                            self.shape_menu = open;
                        }
                    }
                    5 => self.active_mut().toggle_ruler(),
                    6 => self.cover_button(),
                    8 => {
                        self.show_favs = !self.show_favs;
                        self.favs_changed = true;
                    }
                    9 => act = Some(EdAction::BlockGallery),
                    10 => self.show_pages = !self.show_pages,
                    11 => self.select_tool(Tool::Hand),
                    12 => act = Some(EdAction::ShapeRecognition(!self.shape_recognition)),
                    15 => act = Some(EdAction::MathMode(!self.math_mode)),
                    16 => act = Some(EdAction::Snap(!self.snap_enabled)),
                    13 => act = Some(EdAction::StylusOnly(!self.stylus_only)),
                    14 => self.active_mut().toggle_pdf_text_mode(),
                    _ => {
                        act = Some(EdAction::Toast(format!(
                            "{}: wird nach der Port-Liste aus der Android-App übernommen.",
                            title.split(" (").next().unwrap_or(title)
                        )))
                    }
                }
            }
            if id == 3 && !self.goodnotes {
                self.shape_popup(&response, th);
            }
            if id == 17 {
                // How many modes are on: a small number on the button.
                let n = self.modes_on();
                if n > 0 {
                    let at = center + vec2(13.0, -13.0);
                    ui.painter().circle_filled(at, 8.0, th.acc);
                    ui.painter().text(
                        at,
                        Align2::CENTER_CENTER,
                        n.to_string(),
                        font(10.5, W::Semi),
                        th.onacc,
                    );
                }
                if let Some(a) = self.modes_popup(ui, &response, th, icons) {
                    act = Some(a);
                }
            }
            y += 48.0;
            index += 1;
        }
        act
    }

    /// Android favorites: three sets, scrollable, long press/right-click to edit.
    fn favorites(&mut self, ui: &mut Ui, r: Rect, th: &Theme, icons: &mut Icons, horizontal: bool) {
        // Favorite edited in the picker: write color and width changes straight into the favorites.
        if let Some(index) = self.fav_edit {
            let current = self.current_preset();
            match self.presets.get(index) {
                Some(saved) if self.width_menu && matches!(self.tool, Tool::Pen(_)) => {
                    if saved.color != current.color || (saved.width - current.width).abs() > 1e-9 {
                        self.edit_presets(kritzel_core::pen_presets::Command::Replace(
                            index,
                            current.clone(),
                        ));
                        // Rejected (already in the set): do not retry every frame.
                        if self
                            .presets
                            .get(index)
                            .is_some_and(|p| p.color != current.color)
                        {
                            self.fav_edit = None;
                        }
                    }
                }
                _ => self.fav_edit = None,
            }
        }
        Self::panel(ui, r, th, 1.0);
        let set = Rect::from_min_size(
            r.min + vec2(4., 4.),
            vec2(if horizontal { 60.0 } else { r.width() - 8. }, 30.),
        );
        // At the top the same rounding as the bar behind it (radius 24 minus 4 dp gap), at the bottom like the buttons.
        ui.painter().add(Shape::convex_polygon(
            Self::tab_outline(set, 20.0, 10.0),
            th.accc,
            Stroke::NONE,
        ));
        // Android: star 16 dp, 3 dp gap, digit (the star comes from the icon set, not from the font).
        let num = (self.preset_set + 1).to_string();
        let galley = ui.painter().layout_no_wrap(num, font(15., W::Semi), th.acc);
        let total = 16.0 + 3.0 + galley.size().x;
        let x0 = set.center().x - total / 2.0;
        icons.paint(
            ui.painter(),
            pos2(x0 + 8.0, set.center().y),
            16.0,
            "m_star",
            th.acc,
        );
        ui.painter().galley(
            pos2(x0 + 19.0, set.center().y - galley.size().y / 2.0),
            galley,
            th.acc,
        );
        // Pen sets (any number): PC – click opens the menu, right-click switches to the next set. Tablet –
        // tapping switches as before, a long press opens the menu.
        let tablet = cfg!(target_os = "android");
        let star = ui
            .interact(set, ui.scope_id().with("preset_set"), Sense::click())
            .on_hover_text(crate::i18n::t(if tablet {
                "Nächstes Stift-Set (lange drücken: alle Sets)"
            } else {
                "Stift-Sets (Rechtsklick: nächstes Set)"
            }));
        let (primary, secondary) = (star.clicked(), star.secondary_clicked());
        if (tablet && primary) || (!tablet && secondary) {
            self.switch_preset_set(self.preset_set + 1);
        } else if primary || secondary {
            self.sets_menu = !self.sets_menu;
        }
        let mut sets_open = self.sets_menu;
        egui::Popup::from_response(&star)
            .open_bool(&mut sets_open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .app_menu()
            .show(|ui| {
                if let Some(action) = self.pen_sets_menu(ui, th) {
                    self.pending_action = Some(action);
                }
            });
        // A menu item can close the menu itself; otherwise the popup's state applies.
        self.sets_menu = sets_open;
        // Up to five sets one dot per set, beyond that "3/8".
        let dots = self.set_count.clamp(1, 5);
        if self.set_count > 5 {
            ui.painter().text(
                pos2(set.center().x, set.bottom() + 12.),
                Align2::CENTER_CENTER,
                format!("{}/{}", self.preset_set + 1, self.set_count),
                font(11., W::Medium),
                th.muted,
            );
        }
        for i in 0..if self.set_count > 5 { 0 } else { dots } {
            // Five dots move closer together so that they stay in the bar.
            let gap = if dots > 4 { 11. } else { 14. };
            let c = pos2(
                set.center().x - gap / 2. * (dots as f32 - 1.) + i as f32 * gap,
                set.bottom() + 12.,
            );
            ui.painter().circle_filled(
                c,
                4.,
                if self.preset_set == i {
                    th.acc
                } else {
                    th.line2
                },
            );
            if ui
                .interact(
                    Rect::from_center_size(c, vec2(gap, 20.)),
                    ui.scope_id().with(("preset_dot", i)),
                    Sense::click(),
                )
                .clicked()
            {
                self.switch_preset_set(i);
            }
        }
        let list = if horizontal {
            Rect::from_min_max(r.min + vec2(72.0, 4.0), r.max - vec2(60.0, 4.0))
        } else {
            Rect::from_min_max(
                pos2(r.left() + 4., set.bottom() + 26.),
                pos2(
                    r.right() - 4.,
                    r.bottom() - if self.fav_hint_seen { 50. } else { 72. },
                ),
            )
        };
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("favorites_list")
                .max_rect(list),
        );
        child.set_clip_rect(list);
        let mut selected = None;
        let mut command = None;
        let mut edit_fav: Option<(usize, Rect)> = None;
        let current = self.current_preset();
        // Dragging reorders like the custom colors in the settings (`drag_order`): the favorite hangs above the
        // pointer, its slot stays faded, a marker shows the gap, releasing drops it.
        let dragging = self.fav_drag;
        let mut lifted = None;
        let mut armed = None;
        let armed_before = self.fav_armed;
        let mut rects = Vec::with_capacity(self.presets.len());
        let draw_presets = |ui: &mut Ui| {
            for (index, preset) in self.presets.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(
                    vec2(if horizontal { 52. } else { list.width() }, 54.),
                    // Only tapping: dragging scrolls the list. Reordering only starts after a short hold (below).
                    Sense::click(),
                );
                rects.push(rect);
                let ctr = rect.center();
                let pale = dragging == Some(index);
                // Android `PresetChip`: 38 dp, radius 16, always surfaceVariant; active primaryContainer with a 2 dp
                // border.
                let chip = Rect::from_center_size(ctr, vec2(46., 46.));
                let active = self.tool == Tool::Pen(preset.pen().unwrap_or("BALLPOINT"))
                    && current.matches(preset);
                let fade = |c: Color32| if pale { c.gamma_multiply(0.3) } else { c };
                ui.painter().rect_filled(
                    chip,
                    CornerRadius::same(16),
                    fade(if active { th.accc } else { th.surface2 }),
                );
                if active && !pale {
                    ui.painter().rect_stroke(
                        chip,
                        CornerRadius::same(16),
                        Stroke::new(2.0, th.acc),
                        StrokeKind::Inside,
                    );
                }
                let icon = Self::favorite_icon(&preset.kind);
                let shown = Self::visible_pen_color(argb(preset.color as u32), th.surface2);
                if !self.symbol_art.paint_symbol(
                    ui.painter(),
                    ctr,
                    34.,
                    &preset.kind,
                    fade(argb(preset.color as u32)),
                    th.dark,
                ) {
                    icons.paint(ui.painter(), ctr, 34., icon, fade(shown));
                }
                if dragging.is_none() && response.is_pointer_button_down_on() {
                    let (held, moved) = ui.input(|i| {
                        (
                            i.pointer.press_start_time().map_or(0.0, |t| i.time - t),
                            i.pointer
                                .press_origin()
                                .zip(i.pointer.latest_pos())
                                .map_or(0.0, |(a, b)| a.distance(b)),
                        )
                    });
                    if moved <= FAV_LIFT_SLOP {
                        // Held still: "ready". Holding longer opens the menu (edit); only dragging away
                        // from the ready state lifts the favorite; before that, dragging scrolls the list.
                        if held >= FAV_LIFT_S {
                            armed = Some(index);
                        } else {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_secs_f64(
                                    (FAV_LIFT_S - held).max(0.0),
                                ));
                        }
                    }
                }
                if dragging.is_some() {
                    continue;
                }
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if response.clicked() {
                    selected = Some(preset.clone());
                }
                let kind = ribbon::KINDS
                    .iter()
                    .find(|(k, _)| *k == preset.kind)
                    .map_or(preset.kind.as_str(), |(_, l)| l);
                let response = response.on_hover_text(crate::i18n::trs(format!(
                    "{} · {} pt · ziehen: umordnen",
                    kind,
                    fmt_w(preset.width)
                )));
                egui::Popup::context_menu(&response).app_menu().show(|ui| {
                    if ui.button(crate::i18n::t("Bearbeiten …")).clicked() {
                        edit_fav = Some((index, rect));
                        ui.close();
                    }
                    if ui
                        .button(crate::i18n::t("Mit aktuellem Stift ersetzen"))
                        .clicked()
                    {
                        command = Some(kritzel_core::pen_presets::Command::Replace(
                            index,
                            current.clone(),
                        ));
                        ui.close();
                    }
                    if ui.button(crate::i18n::t("Entfernen")).clicked() {
                        command = Some(kritzel_core::pen_presets::Command::Remove(index));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            index > 0,
                            egui::Button::new(crate::i18n::t(if horizontal {
                                "Nach links"
                            } else {
                                "Nach oben"
                            })),
                        )
                        .clicked()
                    {
                        command = Some(kritzel_core::pen_presets::Command::Move(index, index - 1));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            index + 1 < self.presets.len(),
                            egui::Button::new(crate::i18n::t(if horizontal {
                                "Nach rechts"
                            } else {
                                "Nach unten"
                            })),
                        )
                        .clicked()
                    {
                        command = Some(kritzel_core::pen_presets::Command::Move(index, index + 1));
                        ui.close();
                    }
                });
            }
        };
        if horizontal {
            child.spacing_mut().item_spacing = vec2(4.0, 4.0);
            child.horizontal_wrapped(draw_presets);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("favorite_scroll")
                .scroll_source({
                    // While a favorite is being reordered, dragging does not scroll along.
                    let mut source = egui::scroll_area::ScrollSource::default();
                    if self.fav_drag.is_some() {
                        source.drag = egui::scroll_area::DragScroll::Never;
                    }
                    source
                })
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_height(list.height())
                .show(&mut child, draw_presets);
        }
        // Held ready and then dragged away: lift the favorite. A click widget no longer counts as pressed when
        // dragged away, so the pointer itself is checked here.
        if lifted.is_none()
            && let Some(index) = armed_before
            && ui.input(|i| {
                i.pointer.primary_down()
                    && i.pointer
                        .press_origin()
                        .zip(i.pointer.latest_pos())
                        .is_some_and(|(a, b)| a.distance(b) > FAV_LIFT_SLOP)
            })
        {
            lifted = Some(index);
        }
        if let Some(index) = lifted {
            self.fav_drag = Some(index);
            self.fav_drop = None;
            self.fav_armed = None;
        } else if armed.is_some() {
            self.fav_armed = armed;
        } else if !ui.input(|i| i.pointer.any_down()) {
            self.fav_armed = None;
        }
        #[cfg(test)]
        {
            self.fav_rects.clone_from(&rects);
        }
        if let Some(from) = self.fav_drag {
            let pointer = ui.ctx().pointer_latest_pos();
            let target = pointer
                .and_then(|p| {
                    crate::drag_order::drop_in_line(&rects, list.expand(12.), p, !horizontal)
                })
                .and_then(|(gap, bar)| crate::drag_order::moved_to(from, gap).map(|to| (to, bar)));
            if let Some((_, bar)) = target {
                ui.painter().rect_filled(bar, 2., th.acc);
            }
            // With a pointer the current target counts (also "none" outside the list, which cancels); without one
            // (pen or finger lifted) the last target shown.
            if pointer.is_some() {
                self.fav_drop = target.map(|(to, _)| to);
            }
            if let (Some(p), Some(preset)) = (pointer, self.presets.get(from)) {
                let ghost = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("favorite_drag_ghost"),
                ));
                // Next to the pointer (column at the left edge: to its right), so that marker and finger do not cover
                // it.
                let at = p + if horizontal {
                    vec2(0., -40.)
                } else {
                    vec2(40., 0.)
                };
                let chip = Rect::from_center_size(at, vec2(46., 46.));
                ghost.rect_filled(
                    chip.translate(vec2(0., 3.)),
                    CornerRadius::same(16),
                    Color32::from_black_alpha(50),
                );
                ghost.rect(
                    chip,
                    CornerRadius::same(16),
                    th.surface2,
                    Stroke::new(1.5, th.acc),
                    StrokeKind::Inside,
                );
                let shown = Self::visible_pen_color(argb(preset.color as u32), th.surface2);
                if !self.symbol_art.paint_symbol(
                    &ghost,
                    at,
                    34.,
                    &preset.kind,
                    argb(preset.color as u32),
                    th.dark,
                ) {
                    icons.paint(&ghost, at, 34., Self::favorite_icon(&preset.kind), shown);
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if !ui.input(|i| i.pointer.primary_down()) {
                self.fav_drag = None;
                if let Some(to) = self.fav_drop.take() {
                    command = Some(kritzel_core::pen_presets::Command::Move(from, to));
                }
            }
        }
        if let Some(preset) = selected {
            self.apply_preset(preset);
        }
        if let Some(command) = command {
            self.edit_presets(command);
        }
        if let Some((index, anchor)) = edit_fav
            && let Some(preset) = self.presets.get(index).cloned()
        {
            // Classic view: the same color and width picker as for the current pen, here for the favorite.
            self.apply_preset(preset);
            self.fav_edit = Some(index);
            self.fav_hint_seen = true;
            self.width_menu = true;
            self.width_anchor = anchor.right_top() + vec2(8.0, -8.0);
        }
        if !horizontal && !self.fav_hint_seen {
            ui.painter().text(
                pos2(r.center().x, r.bottom() - 56.),
                Align2::CENTER_CENTER,
                crate::i18n::t("Halten:\nändern"),
                font(11., W::Medium),
                th.muted,
            );
        }
        let add_center = if horizontal {
            r.right_center() - vec2(28.0, 0.0)
        } else {
            pos2(r.center().x, r.bottom() - 25.)
        };
        let add = Rect::from_center_size(add_center, vec2(44., 42.));
        icons.paint(ui.painter(), add.center(), 24., "m_add", th.ink);
        if ui
            .interact(add, ui.scope_id().with("preset_add"), Sense::click())
            .on_hover_text(crate::i18n::t("Aktuellen Stift speichern"))
            .clicked()
        {
            self.add_favorite(add);
        }
    }

    /// Hovering pen (user request, 2026-11-11): small, semi-transparent icon of the tool next to the
    /// pen tip, only while the pen hovers (tablet and PC stylus; a mouse keeps its own pointer).
    pub(super) fn paint_hover_marker(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        _th: &Theme,
        pen_eraser: bool,
    ) {
        self.hover_ring_shown = false;
        let Some(pos) = self
            .hover_tip
            .filter(|_| self.hover_marker || self.hover_dot)
        else {
            return;
        };
        if ui.input(|i| i.pointer.any_down()) {
            return;
        }
        // Tuned to the paper, not to the UI theme: in the dark theme `th.ink` is white, but the sheet
        // is white too, and the ring would be invisible.
        let paper = paint::paper_fill(kritzel_core::page_template::paper(self.page_ref()));
        let light_paper =
            u32::from(paper.r()) + u32::from(paper.g()) + u32::from(paper.b()) > 3 * 128;
        let dark = if light_paper {
            Color32::from_rgb(0x20, 0x24, 0x2c)
        } else {
            Color32::from_rgb(0xf0, 0xf2, 0xf6)
        };
        let (icon, color) = if self.tool == Tool::Eraser || pen_eraser {
            (
                match self.eraser_mode {
                    EraserMode::Pixel => "g_erase_pixel",
                    EraserMode::Standard => "g_erase",
                    EraserMode::Stroke => "g_erase_stroke",
                },
                dark,
            )
        } else {
            match self.tool {
                Tool::Lasso => ("g_lasso", dark),
                Tool::Pen(kind) => (
                    Self::favorite_icon(kind),
                    Self::visible_pen_color(argb(self.current_preset().color as u32), paper),
                ),
                _ => return,
            }
        };
        // Marker exactly where the stroke will begin, at the size it gets with medium pressure.
        let erasing = self.tool == Tool::Eraser || pen_eraser;
        let ring = match self.tool {
            Tool::Pen(kind) if !erasing => (0.5
                * self.width() as f32
                * kritzel_core::ink_geometry::width_factor(kind, 0.5)
                * self.zoom)
                .max(1.5),
            _ => 3.0,
        };
        let op = (self.hover_opacity.clamp(15, 100) as f32) / 100.0;
        if !erasing && self.hover_dot {
            let outline = if self.tool == Tool::Lasso {
                dark
            } else {
                color
            };
            match self.hover_style {
                HoverStyle::Ring => {
                    painter.circle_stroke(
                        pos,
                        ring + 0.5,
                        Stroke::new(2.0, paper.gamma_multiply(0.8 * op)),
                    );
                    painter.circle_stroke(
                        pos,
                        ring,
                        Stroke::new(1.2, outline.gamma_multiply(0.9 * op)),
                    );
                    painter.circle_filled(pos, 1.0, outline.gamma_multiply(op));
                }
                HoverStyle::Dot => {
                    // A plain dot with a thin paper halo so it stays visible on ink of the same color.
                    painter.circle_filled(pos, 2.6, paper.gamma_multiply(0.8 * op));
                    painter.circle_filled(pos, 1.8, outline.gamma_multiply(op));
                }
                HoverStyle::Cross => {
                    // Four arms with a gap around the tip (the ink under it stays visible) and a center dot; a
                    // paper halo keeps them readable on dark ink.
                    let gap = (ring + 1.5).max(3.0);
                    let arm = gap + 8.0;
                    let arms = [
                        vec2(1.0, 0.0),
                        vec2(-1.0, 0.0),
                        vec2(0.0, 1.0),
                        vec2(0.0, -1.0),
                    ];
                    for halo in [true, false] {
                        let stroke = if halo {
                            Stroke::new(3.2, paper.gamma_multiply(0.9 * op))
                        } else {
                            Stroke::new(1.3, outline.gamma_multiply(op))
                        };
                        for dir in arms {
                            painter.line_segment([pos + dir * gap, pos + dir * arm], stroke);
                        }
                    }
                    painter.circle_filled(pos, 1.9, paper.gamma_multiply(0.9 * op));
                    painter.circle_filled(pos, 1.1, outline.gamma_multiply(op));
                }
            }
            self.hover_ring_shown = true;
        }
        if !self.hover_marker {
            return;
        }
        self.text_icons.paint(
            painter,
            pos + vec2(ring + 14.0, -(ring + 14.0)),
            24.0,
            icon,
            color.gamma_multiply(0.6 * op),
        );
    }

    /// Icon of a favorite by pen kind.
    fn favorite_icon(kind: &str) -> &'static str {
        match kind {
            "BALLPOINT" => "g_BALLPOINT",
            "PENCIL" => "g_PENCIL",
            "HIGHLIGHTER" => "g_HIGHLIGHTER",
            _ => "g_FOUNTAIN",
        }
    }

    /// Page bar (PageStrip, 96 dp, semi-transparent): add, overview, duplicate | collapse, up, down | previews.
    fn strip(&mut self, ui: &mut Ui, r: Rect, th: &Theme, icons: &mut Icons) {
        let defer = self.strip_repaint;
        Self::panel(ui, r, th, 1.0);
        let p = ui.painter().with_clip_rect(r.shrink(2.0));
        let row1 = r.top() + 8.0 + 17.0;
        let row2 = row1 + 34.0;
        let xs = [r.left() + 23.0, r.left() + 48.0, r.left() + 73.0];
        let mut clicked = None;
        let mut add_anchor = None;
        let mut menu_anchor = None;
        // Tablet (user request, 2026-11-11): only add and collapse; overview, duplicate and
        // up/down are in the toolbar. On the PC the full bar stays.
        let tablet = cfg!(target_os = "android");
        let row1_items: &[(usize, &str, &str)] = if tablet {
            &[
                (0, "m_add", "Seite hinzufügen"),
                (3, "r_more", "Seiten-Menü"),
                (10, "a_chevronLeft", "Seitenleiste einklappen"),
            ]
        } else {
            // "⋯": the page menu for the selection or the current page (`editor_page_panel`); duplicating is there.
            &[
                (0, "m_add", "Seite hinzufügen"),
                (1, "a_gridView", "Seitenübersicht"),
                (3, "r_more", "Seiten-Menü"),
            ]
        };
        let row2_items: &[(usize, &str, &str)] = if tablet {
            &[]
        } else {
            &[
                (10, "a_chevronLeft", "Seitenleiste einklappen"),
                (11, "a_arrowUpward", "Nach oben"),
                (12, "a_arrowDownward", "Nach unten"),
            ]
        };
        for (slot, &(code, icon, title)) in row1_items.iter().enumerate() {
            let c = pos2(xs[slot], row1);
            if code == 0 {
                add_anchor = Some(Rect::from_center_size(c, vec2(34.0, 34.0)));
            }
            if code == 3 {
                menu_anchor = Some(Rect::from_center_size(c, vec2(34.0, 34.0)));
            }
            if ui
                .interact(
                    Rect::from_center_size(c, vec2(34.0, 34.0)),
                    ui.scope_id().with(("s1", slot)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::tx(title))
                .clicked()
            {
                clicked = Some(code);
            }
            icons.paint(&p, c, 22.0, icon, th.ink);
        }
        for (slot, &(code, icon, title)) in row2_items.iter().enumerate() {
            let c = pos2(xs[slot], row2);
            if ui
                .interact(
                    Rect::from_center_size(c, vec2(34.0, 34.0)),
                    ui.scope_id().with(("s2", slot)),
                    Sense::click(),
                )
                .on_hover_text(crate::i18n::tx(title))
                .clicked()
            {
                clicked = Some(code);
            }
            icons.paint(&p, c, 22.0, icon, th.ink);
        }
        match clicked {
            Some(0) => {
                // Menu like Android: blank page, ruled, grid, dotted and the custom templates.
                self.media.add_menu = if self.media.add_menu.is_some() {
                    None
                } else {
                    add_anchor
                };
            }
            Some(10) => self.show_pages = false,
            Some(11) => self.move_page(-1),
            Some(12) => self.move_page(1),
            Some(1) => self.media.overview = true,
            Some(3) => {
                if let Some(anchor) = menu_anchor {
                    self.strip_menu = Some((self.page, anchor));
                }
            }
            _ => {}
        }
        self.add_menu_ui(ui, th);
        // Tabs "Seiten" / "Inhalt" (table of contents, if the notebook can have one), or the selection bar.
        let mut top = if tablet { row1 } else { row2 } + 17.0 + 8.0;
        let selecting = self.media.page_select;
        if selecting || self.may_have_contents() {
            let bar = Rect::from_min_size(pos2(r.left() + 8.0, top), vec2(r.width() - 16.0, 26.0));
            top = bar.bottom() + 6.0;
            if selecting {
                let n = self.media.page_sel.len();
                p.text(
                    pos2(bar.left() + 4.0, bar.center().y),
                    Align2::LEFT_CENTER,
                    crate::i18n::trs(format!("{n} ausgewählt")),
                    font(12.0, W::Semi),
                    th.ink,
                );
                let done = Rect::from_min_max(pos2(bar.right() - 52.0, bar.top()), bar.max);
                let resp = ui.interact(done, ui.scope_id().with("strip_sel_done"), Sense::click());
                p.text(
                    done.center(),
                    Align2::CENTER_CENTER,
                    crate::i18n::t("Fertig"),
                    font(12.0, W::Semi),
                    th.acc,
                );
                if resp.clicked() {
                    self.media.page_select = false;
                    self.media.page_sel.clear();
                }
            } else {
                let half = bar.width() / 2.0;
                for (k, label) in ["Seiten", "Inhalt"].into_iter().enumerate() {
                    let tab = Rect::from_min_size(
                        bar.min + vec2(k as f32 * half, 0.0),
                        vec2(half, bar.height()),
                    );
                    let on = self.media.contents_tab == (k == 1);
                    if on {
                        p.rect_filled(tab, CornerRadius::same(8), th.accc);
                    }
                    p.text(
                        tab.center(),
                        Align2::CENTER_CENTER,
                        crate::i18n::t(label),
                        font(
                            if half < 56.0 { 11.0 } else { 12.0 },
                            if on { W::Semi } else { W::Medium },
                        ),
                        if on { th.acc } else { th.muted },
                    );
                    if ui
                        .interact(tab, ui.scope_id().with(("strip_tab", k)), Sense::click())
                        .clicked()
                    {
                        self.media.contents_tab = k == 1;
                        // Read again on opening: pages or bookmarks may have changed.
                        self.media.toc = None;
                    }
                }
            }
        } else {
            self.media.contents_tab = false;
        }
        if self.media.contents_tab && !selecting {
            let list = Rect::from_min_max(pos2(r.left(), top), r.max);
            self.strip_contents(ui, list, th);
            return;
        }
        // Previews: scroll with the wheel or by dragging, hold and drag to reorder, tap to open the page.
        let list = Rect::from_min_max(pos2(r.left(), top), r.max);
        let p = ui.painter().with_clip_rect(list.intersect(r.shrink(2.0)));
        let tw = r.width() - 16.0;
        let heights: Vec<f32> = self
            .file
            .meta
            .pages
            .iter()
            .map(|pg| (tw * pg.h as f32 / pg.w.max(1.0) as f32).min(150.0))
            .collect();
        let content: f32 = heights.iter().map(|h| h + 28.0).sum();
        let max_scroll = (content - list.height()).max(0.0);
        let input = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.time,
                i.smooth_scroll_delta().y,
                i.pointer.hover_pos(),
                i.any_touches(),
                i.stable_dt,
            )
        });
        let (pos, down, pressed, released, now, wheel, hover, touch, dt) = input;
        // The strip reads raw events for scrolling and long-press reordering.
        // A floating formula keypad, menu or dialog can cover these coordinates.
        // Gate the initial press only so a captured drag can still leave the list.
        let exposed = |p| {
            ui.ctx()
                .layer_id_at(p)
                .is_none_or(|layer| layer == ui.layer_id())
        };
        let pressed = pressed && pos.is_some_and(exposed);
        // The list area belongs to the bar (not to the window or the canvas).
        let _ = ui.interact(
            list,
            ui.scope_id().with("strip_list"),
            Sense::click_and_drag(),
        );
        if wheel != 0.0 && hover.is_some_and(|h| list.contains(h) && exposed(h)) {
            self.strip_scroll -= wheel;
            self.strip_fling = None;
        }
        // Scrollbar like GoodNotes: length = visible share of the notebook, the thumb can be dragged.
        let track = Rect::from_min_max(
            pos2(r.right() - 9.0, list.top() + 4.0),
            pos2(r.right() - 3.0, list.bottom() - 4.0),
        );
        let thumb_h =
            // A very low window has a shorter track than the minimum thumb: then the thumb fills it.
            (track.height() * list.height() / content.max(1.0)).clamp(28.0, track.height().max(28.0));
        let thumb_at = |scroll: f32| {
            let top = track.top()
                + if max_scroll > 0.0 {
                    (track.height() - thumb_h) * scroll / max_scroll
                } else {
                    0.0
                };
            Rect::from_min_size(pos2(track.left(), top), vec2(track.width(), thumb_h))
        };
        let thumb = thumb_at(self.strip_scroll.clamp(0.0, max_scroll));
        if pressed
            && max_scroll > 0.0
            && let Some(at) = pos.filter(|p| track.expand2(vec2(6.0, 4.0)).contains(*p))
        {
            // On the thumb: drag from there. Elsewhere in the bar: jump there, thumb centered under the pointer.
            self.strip_bar_grab = Some(if thumb.expand2(vec2(6.0, 4.0)).contains(at) {
                at.y - thumb.top()
            } else {
                thumb_h / 2.0
            });
            self.strip_fling = None;
        }
        if let Some(grab) = self.strip_bar_grab {
            if let Some(at) = pos.filter(|_| down) {
                let room = (track.height() - thumb_h).max(1.0);
                self.strip_scroll = (at.y - grab - track.top()) / room * max_scroll;
            } else {
                self.strip_bar_grab = None;
            }
        }
        let rects = |scroll: f32| -> Vec<Rect> {
            let mut y = list.top() - scroll;
            heights
                .iter()
                .map(|&h| {
                    let tr = Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(tw, h));
                    y = tr.bottom() + 28.0;
                    tr
                })
                .collect()
        };
        if pressed
            && self.strip_bar_grab.is_none()
            && let Some(at) = pos.filter(|p| list.contains(*p))
        {
            self.strip_fling = None;
            self.strip_tracker.clear();
            let index = rects(self.strip_scroll)
                .iter()
                .position(|tr| tr.expand2(vec2(8.0, 14.0)).contains(at));
            self.strip_press = Some(StripPress {
                touch,
                index,
                origin: at,
                time: now,
                scroll_start: self.strip_scroll,
                mode: StripMode::Pending,
            });
        }
        let mut open = None;
        let mut tapped = None;
        let mut drop = None;
        let mut page_menu = None;
        // Right-click on a preview: the page menu.
        if ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
            && let Some(at) = pos.filter(|p| list.contains(*p) && exposed(*p))
            && let Some(index) = rects(self.strip_scroll)
                .iter()
                .position(|tr| tr.expand2(vec2(8.0, 14.0)).contains(at))
        {
            self.strip_press = None;
            page_menu = Some(index);
        }
        if let Some(press) = &mut self.strip_press {
            let at = pos.unwrap_or(press.origin);
            if press.mode == StripMode::Pending {
                if (at - press.origin).length() > STRIP_SLOP {
                    press.mode = StripMode::Scroll;
                } else if press.index.is_some() && now - press.time >= STRIP_HOLD_S {
                    press.mode = StripMode::Reorder;
                } else if down {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(40));
                }
            }
            match press.mode {
                StripMode::Scroll => {
                    self.strip_scroll = press.scroll_start - (at.y - press.origin.y);
                    if press.touch {
                        self.strip_tracker.push(now * 1000.0, 0.0, at.y as f64);
                    }
                }
                StripMode::Reorder if down => {
                    // Keep scrolling at the edge, so that every position can be reached.
                    let edge = 28.0;
                    if at.y < list.top() + edge {
                        self.strip_scroll -= 8.0;
                    } else if at.y > list.bottom() - edge {
                        self.strip_scroll += 8.0;
                    }
                    ui.ctx().request_repaint();
                }
                _ => {}
            }
            if released || !down {
                // Held and not moved: page menu instead of reordering.
                let held_still = (at - press.origin).length() <= STRIP_SLOP;
                match (press.mode, press.index) {
                    (StripMode::Pending, Some(i)) => tapped = Some(i),
                    (StripMode::Reorder, Some(i)) if held_still => page_menu = Some(i),
                    (StripMode::Reorder, Some(i)) => drop = Some((i, at.y)),
                    (StripMode::Scroll, _) if press.touch => {
                        self.strip_fling = self.strip_tracker.release(now * 1000.0);
                    }
                    _ => {}
                }
                self.strip_tracker.clear();
                self.strip_press = None;
            }
        }
        if let Some(i) = tapped {
            let mods = ui.input(|i| i.modifiers);
            if self.strip_click(i, mods) {
                open = Some(i);
            }
        }
        // Momentum: finger moving down means scrolling back; it stops at the end.
        if let Some(mut fling) = self.strip_fling.filter(|_| self.strip_press.is_none()) {
            let dt = dt as f64;
            let want = fling.step(dt);
            let before = self.strip_scroll;
            self.strip_scroll = (before - want.1 as f32).clamp(0.0, max_scroll);
            let moved = (before - self.strip_scroll) as f64;
            self.strip_fling = fling
                .after_step(dt, (0.0, want.1), (0.0, moved))
                .then_some(fling);
            if self.strip_fling.is_some() {
                ui.ctx().request_repaint();
            }
        }
        self.strip_scroll = self.strip_scroll.clamp(0.0, max_scroll);
        let rs = rects(self.strip_scroll);
        // Target position when reordering: as many other pages as lie above the pointer.
        let slot = |from: usize, y: f32| {
            rs.iter()
                .enumerate()
                .filter(|(i, tr)| *i != from && tr.center().y < y)
                .count()
        };
        let dragging = self
            .strip_press
            .as_ref()
            .filter(|p| p.mode == StripMode::Reorder)
            .and_then(|p| p.index.map(|i| (i, pos.map_or(p.origin.y, |q| q.y))));
        for (i, &tr) in rs.iter().enumerate() {
            if tr.bottom() + 20.0 < list.top() || tr.top() > list.bottom() {
                continue;
            }
            let pg = self.file.meta.pages[i].clone();
            let th_h = tr.height();
            p.rect_filled(
                tr,
                CornerRadius::same(4),
                paint::paper_fill(kritzel_core::page_template::paper(&pg)),
            );
            let z = tw / pg.w.max(1.0) as f32;
            let o = tr.min;
            let to_s = move |x: f32, yy: f32| pos2(o.x + x * z, o.y + yy * z);
            let clip = p.with_clip_rect(tr.intersect(list.shrink(2.0)));
            let to_p = move |q: Pos2| ((q.x - o.x) / z, (q.y - o.y) / z);
            render::background(
                &clip,
                &render::Background::of(&pg),
                tr,
                z,
                false,
                &to_s,
                &to_p,
            );
            self.pdf_background(ui.ctx(), &clip, &pg, tr, false);
            if let Some(page) = self.file.pages.get(&pg.id) {
                // Double resolution so that thin strokes do not break into gaps and beads; the texture is
                // averaged linearly down to half size when drawn.
                let ppp = ui.ctx().pixels_per_point() * 2.0;
                // Comment markers with the numbers shown through the notebook (`editor_comment_numbers`); they can
                // change without this page changing (a comment added on an earlier page), so they key the preview.
                let numbers = if self.show_comments {
                    self.comment_numbers_of(i)
                } else {
                    Vec::new()
                };
                let drawn = |e: &Element| comment_numbers::with_number(e, &numbers);
                if render::GPU.get().is_some() {
                    let size = [(tw * ppp).round() as u32, (th_h * ppp).round() as u32];
                    let mut key = DefaultHasher::new();
                    (
                        z.to_bits(),
                        size,
                        ppp.to_bits(),
                        self.textures.len(),
                        &numbers,
                    )
                        .hash(&mut key);
                    let key = key.finish();
                    let preview = self.strip_cache.entry(pg.id.clone()).or_default();
                    let to_t = move |x: f32, yy: f32| pos2(x * z, yy * z);
                    let area = Rect::from_min_size(Pos2::ZERO, tr.size());
                    let shapes = |elements: &[Element]| -> Vec<Shape> {
                        elements
                            .iter()
                            .filter(|e| self.show_comments || !matches!(e, Element::Comment(_)))
                            .map(|e| {
                                let renumbered = drawn(e);
                                let e = renumbered.as_ref().unwrap_or(e);
                                render::element_thumb(e, z, &to_t, &clip, &self.textures)
                            })
                            .collect()
                    };
                    // Floating bar: it is drawn after the canvas. A change from this frame only reaches the
                    // preview in the next frame (as before), not the lift-off frame (`strip_repaint`).
                    if !defer
                        && let Some(from) = preview.append_from.take()
                        && !preview.layer.append_ink(
                            key,
                            key,
                            ui.ctx(),
                            size,
                            ppp,
                            area,
                            &shapes(page.elements.get(from..).unwrap_or_default()),
                            Some(tr.intersect(list.shrink(2.0))),
                        )
                    {
                        preview.invalidate();
                    }
                    if !defer && preview.layer.stale(key) {
                        preview.layer.draw(
                            ui.ctx(),
                            size,
                            ppp,
                            area,
                            &shapes(&page.elements),
                            eframe::wgpu::FilterMode::Linear,
                        );
                        if preview.layer.redraw_pending() {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_nanos(1));
                        }
                    }
                    if let Some(tex) = preview.layer.texture() {
                        clip.image(
                            tex,
                            tr,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                } else {
                    let shapes: Vec<Shape> = page
                        .elements
                        .iter()
                        .filter(|e| self.show_comments || !matches!(e, Element::Comment(_)))
                        .map(|e| {
                            let renumbered = drawn(e);
                            let e = renumbered.as_ref().unwrap_or(e);
                            render::element_thumb(e, z, &to_s, &clip, &self.textures)
                        })
                        .collect();
                    clip.extend(shapes);
                }
            }
            // Selected (several, or tapping to select): tinted with a check mark.
            if self.media.page_sel.contains(&i)
                && (self.media.page_sel.len() > 1 || self.media.page_select)
            {
                p.rect_filled(tr, CornerRadius::same(4), th.acc.gamma_multiply(0.18));
                let check = tr.right_top() + vec2(-12.0, 12.0);
                p.circle_filled(check, 9.0, th.acc);
                icons.paint(&p, check, 14.0, "m_check", th.onacc);
            }
            let cur = i == self.page;
            p.rect_stroke(
                tr,
                CornerRadius::same(4),
                if cur {
                    Stroke::new(3.0, th.acc)
                } else {
                    Stroke::new(1.0, Color32::GRAY)
                },
                StrokeKind::Inside,
            );
            let info = self.attach_info();
            p.text(
                pos2(tr.center().x, tr.bottom() + 10.0),
                Align2::CENTER_CENTER,
                match info.parents.get(i).copied().flatten() {
                    Some(main) => {
                        crate::i18n::trs(format!("Kommentar zu {}", self.attach_info_number(main)))
                    }
                    None => self.attach_info_number(i).to_string(),
                },
                font(11.0, W::Medium),
                th.ink,
            );
            if let Some((from, _)) = dragging
                && from == i
            {
                p.rect_filled(tr, CornerRadius::same(4), th.acc.gamma_multiply(0.25));
            }
        }
        if let Some((from, y)) = dragging {
            let others: Vec<Rect> = rs
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != from)
                .map(|(_, tr)| *tr)
                .collect();
            let to = slot(from, y);
            let line_y = match (others.get(to), others.last()) {
                (Some(next), _) => next.top() - 14.0,
                (None, Some(last)) => last.bottom() + 22.0,
                _ => rs[from].top(),
            };
            p.line_segment(
                [pos2(r.left() + 6.0, line_y), pos2(r.right() - 6.0, line_y)],
                Stroke::new(3.0, th.acc),
            );
        }
        if let Some((from, y)) = drop {
            let to = slot(from, y);
            self.move_page_to(from, to);
        }
        if max_scroll > 0.0 {
            let thumb = thumb_at(self.strip_scroll);
            let active = self.strip_bar_grab.is_some();
            let bar = ui.painter().with_clip_rect(r);
            bar.rect_filled(
                thumb,
                CornerRadius::same(3),
                if active {
                    th.acc
                } else {
                    th.muted.gamma_multiply(0.55)
                },
            );
            // While dragging, show the page at the middle of the bar (like GoodNotes).
            if active {
                let middle = list.center().y;
                let page = rs
                    .iter()
                    .position(|tr| tr.bottom() + 14.0 >= middle)
                    .unwrap_or(rs.len().saturating_sub(1));
                let label = format!("{} / {}", page + 1, rs.len());
                let galley =
                    bar.layout_no_wrap(crate::i18n::tx(&label), font(12.0, W::Semi), th.onacc);
                let pill = Rect::from_center_size(
                    pos2(
                        thumb.left() - 8.0 - galley.size().x / 2.0 - 8.0,
                        thumb.center().y,
                    ),
                    galley.size() + vec2(16.0, 8.0),
                );
                bar.rect_filled(pill, CornerRadius::same(10), th.acc);
                bar.galley(pill.center() - galley.size() / 2.0, galley, th.onacc);
                ui.ctx().request_repaint();
            }
        }
        if let Some(i) = open {
            self.save_or_toast_in_background();
            self.go_aligned(i, scroll::Align::Top);
        }
        if let Some(i) = page_menu
            && let Some(&tr) = rs.get(i)
        {
            self.menu_on_page(i);
            self.strip_menu = Some((i, tr));
        }
    }

    /// Menu of the page bar (`editor_page_panel::page_menu_items`) for the selected pages, at the preview or the
    /// "⋯" button.
    pub(super) fn strip_page_menu(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons) {
        let Some((index, anchor)) = self.strip_menu else {
            return;
        };
        if index >= self.file.meta.pages.len() {
            self.strip_menu = None;
            return;
        }
        let mut choice = None;
        let mut open = true;
        egui::Popup::new(
            egui::Id::unique("strip_page_menu"),
            ui.ctx().clone(),
            anchor,
            ui.layer_id(),
        )
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::RIGHT_START)
        .frame(pointer::menu_frame(ui, th))
        .app_menu()
        .show(|ui| choice = self.page_menu_items(ui, th, icons));
        if !open || choice.is_some() {
            self.strip_menu = None;
        }
        if let Some(choice) = choice {
            self.run_page_cmd(choice, ui.ctx());
        }
    }

    /// At the end of the notebook ("Blättern" and "Scrollen" / flip and scroll): button "Neue Seite" (new page), hold
    /// for one second (like the legacy Android app).
    fn add_page_hold(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme, icons: &mut Icons) {
        let at_end = self.step_page(true).is_none();
        let page_bottom = self.offset.y + self.page_ref().h as f32 * self.zoom;
        let visible = at_end
            && self.can_add_paper_pages()
            && !self.is_endless_page()
            && page_bottom <= canvas.height() + 24.0
            && self.live.is_none()
            && !self.drawing();
        if !visible {
            self.add_hold = None;
            self.add_hold_rect = None;
            return;
        }
        // Like the legacy Android app: pill at the height of the page number pill, centered, as wide as its content.
        let label = "Neue Seite · 1 s halten";
        let text_w = ui
            .painter()
            .layout_no_wrap(crate::i18n::tx(label), font(16.0, W::Semi), th.ink)
            .size()
            .x;
        let mut r = Rect::from_center_size(
            pos2(
                canvas.center().x + (self.inset_left - self.inset_right) / 2.0,
                canvas.bottom() - self.inset_bottom - 16.0 - 23.0,
            ),
            vec2(18.0 + 22.0 + 8.0 + text_w + 18.0, 46.0),
        );
        // Narrow canvas (two halves, tablet upright): above the zoom pill instead of on top of it.
        if self.has_page_navigation() && r.right() + 8.0 > Self::zoom_rect(canvas).left() {
            r = r.translate(vec2(0.0, -54.0));
        }
        self.add_hold_rect = Some(r);
        let resp = ui.interact(r, ui.scope_id().with("addpagehold"), Sense::drag());
        let now = ui.input(|i| i.time);
        let mut progress = 0.0;
        if resp.is_pointer_button_down_on() {
            let start = *self.add_hold.get_or_insert(now);
            progress = ((now - start) / 1.0).min(1.0) as f32;
            ui.ctx().request_repaint();
            if now - start >= 1.0 {
                self.add_hold = None;
                self.add_page();
                return;
            }
        } else {
            self.add_hold = None;
        }
        let (bg, fg) = if th.dark {
            (Color32::from_rgb(0x3A, 0x3C, 0x42), Color32::WHITE)
        } else {
            (th.surface, th.ink)
        };
        let p = ui.painter();
        p.rect_filled(
            r.translate(vec2(0.0, 3.0)),
            CornerRadius::same(24),
            Color32::from_black_alpha(40),
        );
        p.rect_filled(r, CornerRadius::same(24), bg);
        p.rect_stroke(
            r,
            CornerRadius::same(23),
            Stroke::new(1.0, th.line2),
            StrokeKind::Inside,
        );
        icons.paint(
            p,
            pos2(r.left() + 18.0 + 11.0, r.center().y),
            22.0,
            "m_add",
            th.acc,
        );
        p.text(
            pos2(r.left() + 18.0 + 22.0 + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tx(label),
            font(16.0, W::Semi),
            fg,
        );
        if progress > 0.0 {
            let bar = Rect::from_min_size(
                pos2(r.left() + 12.0, r.bottom() - 5.0),
                vec2((r.width() - 24.0) * progress, 3.0),
            );
            p.rect_filled(bar, CornerRadius::same(2), th.acc);
        }
        self.scroll_view_hint(ui, r, th, icons);
    }

    /// Feedback 2026-12-12 (GitHub #2): the continuous page view was hard to find when adding paper pages. While
    /// flipping through a notebook with several pages, a small pill above "Neue Seite" switches to scrolling (the
    /// same switch as Ansicht › "Blättern oder Scrollen"; the app stores it). Only for a few seconds after a page
    /// was added there, so it never nags someone who flips on purpose.
    fn scroll_view_hint(&mut self, ui: &mut Ui, add: Rect, th: &Theme, icons: &mut Icons) {
        const SHOWN_FOR: f32 = 8.0;
        let Some(since) = self.scroll_hint_since else {
            return;
        };
        let age = since.elapsed().as_secs_f32();
        if self.scroll_pages || self.file.meta.pages.len() < 2 || age > SHOWN_FOR {
            self.scroll_hint_since = None;
            return;
        }
        // One repaint when it is due to go, no frames in between.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(SHOWN_FOR - age + 0.05));
        let label = "Seiten untereinander scrollen";
        let h = if cfg!(target_os = "android") {
            48.0
        } else {
            34.0
        };
        let text_w = ui
            .painter()
            .layout_no_wrap(crate::i18n::tx(label), font(13.0, W::Medium), th.ink)
            .size()
            .x;
        let r = Rect::from_center_size(
            pos2(add.center().x, add.top() - 10.0 - h / 2.0),
            vec2(14.0 + 18.0 + 6.0 + text_w + 14.0, h),
        );
        let resp = ui.interact(r, ui.scope_id().with("scrollviewhint"), Sense::click());
        let resp = Self::toolbar_tooltip(resp, || {
            crate::i18n::tx("Ansicht: Blättern oder Scrollen").to_string()
        });
        let p = ui.painter();
        let fill = if resp.hovered() {
            th.surface2
        } else {
            th.surface
        };
        let radius = CornerRadius::same((h / 2.0) as u8);
        p.rect_filled(r, radius, fill.gamma_multiply(0.94));
        p.rect_stroke(r, radius, Stroke::new(1.0, th.line2), StrokeKind::Inside);
        icons.paint(
            p,
            pos2(r.left() + 14.0 + 9.0, r.center().y),
            18.0,
            "r_scroll",
            th.muted,
        );
        p.text(
            pos2(r.left() + 14.0 + 18.0 + 6.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tx(label),
            font(13.0, W::Medium),
            th.ink,
        );
        if resp.clicked() {
            self.scroll_hint_since = None;
            self.set_scroll_pages(true);
            self.pending_action = Some(EdAction::PageView(true));
        }
    }

    /// Hint when dragging past the page end: "Nächste Seite – weiterziehen / loslassen" (next page – keep dragging /
    /// release), like the legacy Android app.
    fn flip_hint(&mut self, ui: &mut Ui, canvas: Rect) {
        let o = self.flip_over;
        if o.abs() < 24.0 || self.scroll_mode() {
            return;
        }
        // At the end of the notebook there is no next page; the "Neue Seite" (new page) button is there.
        if self.step_page(o > 0.0).is_none() {
            return;
        }
        let ready = o.abs() > 110.0;
        let text = format!(
            "{}{}",
            if o > 0.0 {
                "Nächste Seite"
            } else {
                "Vorherige Seite"
            },
            if ready {
                " – loslassen"
            } else {
                " – weiterziehen"
            }
        );
        let p = ui.painter();
        let w =
            p.layout_no_wrap(
                crate::i18n::tx(&text),
                font(14.0, W::Medium),
                Color32::WHITE,
            )
            .size()
            .x + 28.0;
        let h = 34.0;
        let top = if o > 0.0 {
            canvas.bottom() - h - 24.0
        } else {
            canvas.top() + 24.0
        };
        let r = Rect::from_min_size(pos2(canvas.center().x - w / 2.0, top), vec2(w, h));
        p.rect_filled(
            r,
            CornerRadius::same(17),
            if ready {
                Color32::from_rgba_unmultiplied(10, 96, 238, 235)
            } else {
                Color32::from_rgba_unmultiplied(20, 22, 26, 190)
            },
        );
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            crate::i18n::tx(&text),
            font(14.0, W::Medium),
            Color32::WHITE,
        );
        ui.ctx().request_repaint();
    }

    /// Page navigation at the bottom right (pill with arrows and "1 / 3").
    fn nav(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme, icons: &mut Icons) {
        let r = Self::nav_rect(canvas);
        let p = ui.painter();
        // Light: white pill with dark text; dark: gray pill with white text (as in the app)
        let (bg, fg) = if th.dark {
            (Color32::from_rgb(0x3A, 0x3C, 0x42), Color32::WHITE)
        } else {
            (th.surface, th.ink)
        };
        Self::soft_shadow(p, r, 23, th);
        p.rect_filled(r, CornerRadius::same(23), bg);
        // The number opens the page list (user wish 2026-12-17: in the Ribbon view the pill was the only sign of
        // further pages on an endless canvas).
        let number = Rect::from_min_max(
            pos2(r.left() + 40.0, r.top() + 4.0),
            pos2(r.right() - 40.0, r.bottom() - 4.0),
        );
        let list = ui.interact(number, ui.scope_id().with("navlist"), Sense::click());
        let label = crate::i18n::t("Seitenliste");
        list.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let list = list.on_hover_text(label);
        let list_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&list));
        if list.hovered() || list_open {
            p.rect_filled(number, CornerRadius::same(15), th.hover());
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            {
                let (n, of) = self.page_numbers();
                format!("{n} / {of}")
            },
            font(16.0, W::Semi),
            fg,
        );
        let up = pos2(r.left() + 22.0, r.center().y);
        let down = pos2(r.right() - 22.0, r.center().y);
        let (prev, next) = (self.step_page(false), self.step_page(true));
        icons.paint(
            p,
            up,
            22.0,
            "a_keyboardArrowUp",
            if prev.is_some() {
                fg
            } else {
                fg.gamma_multiply(0.35)
            },
        );
        icons.paint(
            p,
            down,
            22.0,
            "a_keyboardArrowDown",
            if next.is_some() {
                fg
            } else {
                fg.gamma_multiply(0.35)
            },
        );
        if ui
            .interact(
                Rect::from_center_size(up, vec2(36.0, 36.0)),
                ui.scope_id().with("navup"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Vorherige Seite"))
            .clicked()
            && let Some(prev) = prev
        {
            self.save_or_toast_in_background();
            self.go_aligned(prev, scroll::Align::Top);
        }
        if ui
            .interact(
                Rect::from_center_size(down, vec2(36.0, 36.0)),
                ui.scope_id().with("navdown"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Nächste Seite"))
            .clicked()
            && let Some(next) = next
        {
            self.save_or_toast_in_background();
            self.go_aligned(next, scroll::Align::Top);
        }
        self.page_list_popup(&list, th, icons, egui::RectAlign::TOP_END);
    }

    /// Dropdown of the pill: colors and width (like ToolOptions in the app).
    fn width_popup(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        if self.tool == Tool::Eraser {
            let mut open = self.width_menu;
            egui::Popup::new(
                egui::Id::unique("eraser_options"),
                ui.ctx().clone(),
                Rect::from_min_size(self.width_anchor, vec2(1.0, 1.0)),
                ui.layer_id(),
            )
            .open_bool(&mut open)
            .show(|ui| {
                // Large hit areas for finger and pen.
                ui.spacing_mut().interact_size.y = 44.0;
                ui.spacing_mut().button_padding = vec2(16.0, 10.0);
                ui.spacing_mut().slider_width = 260.0;
                for mode in ERASER_MODES {
                    if pointer::menu_choice(
                        ui,
                        icons,
                        th,
                        eraser_mode_label(mode),
                        self.eraser_mode == mode,
                    )
                    .clicked()
                    {
                        self.choose_eraser_mode(mode);
                    }
                }
                if ui
                    .add(
                        egui::Slider::new(&mut self.eraser_radius, 3.0..=40.0)
                            .text(crate::i18n::t("Grösse")),
                    )
                    .changed()
                {
                    self.remember_eraser_size();
                }
            });
            self.width_menu = open;
            return;
        }
        if self.tool == Tool::Text {
            self.text_options_popup(ui, th, icons);
            return;
        }
        // Layout like Android `StackedOptions`: palette and colors, below them −, step slider, +, number.
        // After the colors, "+" for a custom color (color picker with hex value), like the legacy Android app.
        let pitch = 40.0;
        // Pens and marker each have their palette (the marker can have its own, user wish 2026-12-10).
        let palette = self.tool_palette(self.hl()).to_vec();
        let colors = (palette.len() + 1) as f32;
        let r = Rect::from_min_size(
            self.width_anchor + vec2(0.0, 8.0),
            vec2(
                (24.0 + 44.0 + colors * pitch).max(380.0),
                // The marker has one more row: how overlapping markers look.
                if self.hl() { 236.0 } else { 190.0 },
            ),
        );
        let p = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("widthpop"),
        ));
        p.rect_filled(
            r.translate(vec2(0.0, 4.0)).expand(1.0),
            CornerRadius::same(14),
            Color32::from_black_alpha(if th.dark { 90 } else { 40 }),
        );
        p.rect_filled(r, CornerRadius::same(12), th.surface2);
        let row1 = r.top() + 12.0 + 24.0;
        let palette_at = pos2(r.left() + 12.0 + 22.0, row1);
        icons.paint(&p, palette_at, 24.0, "mi_Palette", th.acc);
        if ui
            .interact(
                Rect::from_center_size(palette_at, vec2(44.0, 44.0)),
                ui.scope_id().with("palette_pick"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Palette wählen"))
            .clicked()
        {
            self.pen_palette_menu = !self.pen_palette_menu;
            self.pen_mixer = None;
        }
        for (index, &c) in palette.iter().enumerate() {
            let ctr = pos2(r.left() + 12.0 + 44.0 + 20.0 + index as f32 * pitch, row1);
            let resp = ui.interact(
                Rect::from_center_size(ctr, vec2(pitch - 2.0, 40.0)),
                ui.scope_id().with(("pc", c)),
                Sense::click(),
            );
            let sel = (self.color() | 0xFF000000) == c;
            p.circle_filled(ctr, 14.5, argb(c));
            p.circle_stroke(ctr, 14.5, Stroke::new(0.5, th.line2));
            if sel {
                p.circle_stroke(ctr, 18.0, Stroke::new(2.5, th.acc));
            }
            if resp.clicked() {
                if self.hl() {
                    self.hl_color = c
                } else {
                    self.pen_color = c
                }
            }
        }
        let plus_at = pos2(
            r.left() + 12.0 + 44.0 + 20.0 + palette.len() as f32 * pitch,
            row1,
        );
        let plus = ui
            .interact(
                Rect::from_center_size(plus_at, vec2(pitch - 2.0, 40.0)),
                ui.scope_id().with("pc_mix"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Eigene Farbe mischen (mit Hex-Wert)"));
        p.circle_stroke(
            plus_at,
            14.5,
            Stroke::new(
                1.0,
                if self.pen_mixer.is_some() {
                    th.acc
                } else {
                    th.line2
                },
            ),
        );
        icons.paint(&p, plus_at, 18.0, "m_add", th.ink);
        if plus.clicked() {
            self.pen_mixer = match self.pen_mixer {
                Some(_) => None,
                None => Some(crate::color_picker::ColorPicker::new(self.color())),
            };
            self.pen_palette_menu = false;
        }
        let steps: &[f64] = if self.hl() { &MARKER_STEPS } else { &PEN_STEPS };
        let cur = self.width();
        let idx = step_index(steps, cur);
        let cy = r.top() + 104.0;
        // Line style: solid, dashed, dotted, dash-dot (not for the marker).
        if !self.hl() {
            let kinds = ["Durchgezogen", "Gestrichelt", "Gepunktet", "Strich-Punkt"];
            for (k, name) in kinds.iter().enumerate() {
                let rect = Rect::from_center_size(
                    pos2(r.left() + 12.0 + 30.0 + k as f32 * 62.0, r.top() + 158.0),
                    vec2(56.0, 38.0),
                );
                let resp = ui
                    .interact(rect, ui.scope_id().with(("dash", k)), Sense::click())
                    .on_hover_text(*name);
                let on = self.pen_dash == k as i64;
                if on {
                    p.rect_filled(rect, CornerRadius::same(10), th.accc);
                } else if resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(10), th.surface);
                }
                let ink = if on { th.acc } else { th.ink };
                let y = rect.center().y;
                let (x0, x1) = (rect.left() + 10.0, rect.right() - 10.0);
                match k {
                    0 => {
                        p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(2.5, ink));
                    }
                    1 => {
                        for i in 0..3 {
                            let a = x0 + i as f32 * 12.0;
                            p.line_segment([pos2(a, y), pos2(a + 7.0, y)], Stroke::new(2.5, ink));
                        }
                    }
                    2 => {
                        for i in 0..5 {
                            p.circle_filled(pos2(x0 + 2.0 + i as f32 * 9.0, y), 1.6, ink);
                        }
                    }
                    _ => {
                        p.line_segment([pos2(x0, y), pos2(x0 + 12.0, y)], Stroke::new(2.5, ink));
                        p.circle_filled(pos2(x0 + 19.0, y), 1.6, ink);
                        p.line_segment([pos2(x0 + 26.0, y), pos2(x1, y)], Stroke::new(2.5, ink));
                    }
                }
                if resp.clicked() {
                    self.pen_dash = k as i64;
                }
            }
        }
        // Marker: in the place of the line styles, the switch that makes it highlight PDF text.
        if self.hl() {
            let row = Rect::from_min_max(
                pos2(r.left() + 12.0, r.top() + 158.0 - 19.0),
                pos2(r.right() - 12.0, r.top() + 158.0 + 19.0),
            );
            let resp = ui
                .interact(row, ui.scope_id().with("marker_pdf_text"), Sense::click())
                .on_hover_text(crate::i18n::t(
                    "Über PDF-Text gezogen, markiert der Textmarker den Text Zeile für Zeile",
                ));
            if resp.hovered() {
                p.rect_filled(row, CornerRadius::same(10), th.surface);
            }
            p.text(
                pos2(row.left() + 10.0, row.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::t("PDF-Text markieren, wenn vorhanden"),
                font(13.5, W::Medium),
                th.ink,
            );
            let on = self.marker_pdf_text;
            let track =
                Rect::from_center_size(pos2(row.right() - 26.0, row.center().y), vec2(34.0, 20.0));
            p.rect_filled(
                track,
                CornerRadius::same(10),
                if on { th.acc } else { th.line2 },
            );
            let knob = if on {
                track.right() - 10.0
            } else {
                track.left() + 10.0
            };
            p.circle_filled(pos2(knob, track.center().y), 8.0, Color32::WHITE);
            if resp.clicked() {
                self.set_marker_pdf_text(!on);
            }
            // Where two markers overlap: intensify (as before) or look like one area. Stored per stroke.
            let y = r.top() + 158.0 + 46.0;
            p.text(
                pos2(r.left() + 22.0, y),
                Align2::LEFT_CENTER,
                crate::i18n::t("Überlagern"),
                font(13.5, W::Medium),
                th.ink,
            );
            for (k, (merge, name)) in [(false, "verstärken"), (true, "gleich")]
                .into_iter()
                .enumerate()
            {
                let rect = Rect::from_center_size(
                    pos2(r.right() - 12.0 - 42.0 - (1 - k) as f32 * 92.0, y),
                    vec2(84.0, 34.0),
                );
                let resp = ui
                    .interact(
                        rect,
                        ui.scope_id().with(("marker_merge", k)),
                        Sense::click(),
                    )
                    .on_hover_text(crate::i18n::t(if merge {
                        "Überlappende Marker sehen wie eine Fläche aus"
                    } else {
                        "Überlappende Marker werden dunkler"
                    }));
                let on = self.marker_merge == merge;
                if on {
                    p.rect_filled(rect, CornerRadius::same(10), th.accc);
                } else if resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(10), th.surface);
                }
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    crate::i18n::t(name),
                    font(13.5, W::Medium),
                    if on { th.acc } else { th.ink },
                );
                if resp.clicked() {
                    self.set_marker_merge(merge);
                }
            }
        }
        let minus = pos2(r.left() + 12.0 + 22.0, cy);
        let value = pos2(r.right() - 12.0 - 18.0, cy);
        let plus = pos2(value.x - 18.0 - 24.0, cy);
        icons.paint(&p, minus, 22.0, "m_minus", th.ink);
        icons.paint(&p, plus, 22.0, "m_add", th.ink);
        p.text(
            value,
            Align2::CENTER_CENTER,
            fmt_w(cur),
            font(15.0, W::Semi),
            th.ink,
        );
        // Step slider: filled part with dark dots, handle as a vertical bar, the rest with accent dots.
        let track = Rect::from_min_max(
            pos2(minus.x + 30.0, cy - 15.0),
            pos2(plus.x - 30.0, cy + 15.0),
        );
        let n = steps.len().max(2);
        let x_of =
            |i: usize| track.left() + 15.0 + (track.width() - 30.0) * i as f32 / (n - 1) as f32;
        let track_col = if th.dark {
            Color32::from_rgb(0x4A, 0x44, 0x58)
        } else {
            Color32::from_rgb(0xDD, 0xDF, 0xE8)
        };
        p.rect_filled(track, CornerRadius::same(15), track_col);
        let thumb_x = x_of(idx);
        p.rect_filled(
            Rect::from_min_max(track.min, pos2(thumb_x - 4.0, track.bottom())),
            CornerRadius {
                nw: 15,
                sw: 15,
                ne: 4,
                se: 4,
            },
            th.acc,
        );
        for i in 0..n {
            let x = x_of(i);
            if (x - thumb_x).abs() < 6.0 {
                continue;
            }
            p.circle_filled(
                pos2(x, cy),
                2.5,
                if x < thumb_x {
                    th.onacc.gamma_multiply(0.7)
                } else {
                    th.acc
                },
            );
        }
        p.rect_filled(
            Rect::from_center_size(pos2(thumb_x, cy), vec2(4.0, 48.0)),
            CornerRadius::same(2),
            th.acc,
        );
        let slider = ui.interact(
            track.expand2(vec2(10.0, 8.0)),
            ui.scope_id().with("wslider"),
            Sense::click_and_drag(),
        );
        if (slider.dragged() || slider.clicked())
            && let Some(q) = slider.interact_pointer_pos()
        {
            let t = ((q.x - track.left() - 15.0) / (track.width() - 30.0)).clamp(0.0, 1.0);
            let k = (t * (n - 1) as f32).round() as usize;
            if k != idx {
                self.set_width(steps[k.min(steps.len() - 1)]);
            }
        }
        if ui
            .interact(
                Rect::from_center_size(minus, vec2(40.0, 40.0)),
                ui.scope_id().with("wminus"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Dünner"))
            .clicked()
            && idx > 0
        {
            self.set_width(steps[idx - 1]);
        }
        if ui
            .interact(
                Rect::from_center_size(plus, vec2(40.0, 40.0)),
                ui.scope_id().with("wplus"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Dicker"))
            .clicked()
            && idx + 1 < steps.len()
        {
            self.set_width(steps[idx + 1]);
        }
        self.pen_palette_ui(ui, th, r);
        let sub = self.pen_sub_rect;
        if ui.input(|i| i.pointer.any_pressed())
            && !ui.input(|i| {
                i.pointer.interact_pos().is_some_and(|q| {
                    r.contains(q) || q.y < 56.0 || sub.is_some_and(|s| s.contains(q))
                })
            })
        {
            self.width_menu = false;
            self.pen_palette_menu = false;
            self.pen_mixer = None;
        }
    }

    /// Submenus of the pen menu below `menu`: palette choice or color picker with hex value.
    fn pen_palette_ui(&mut self, ui: &Ui, th: &Theme, menu: Rect) {
        self.pen_sub_rect = None;
        if !self.pen_palette_menu && self.pen_mixer.is_none() {
            return;
        }
        let mut chosen = None;
        let mut add = None;
        let mut close = false;
        let marker = self.hl();
        let choices = &self.palette_choices;
        let pens = &self.palette;
        let current = self.tool_palette_index(marker);
        let mixer = &mut self.pen_mixer;
        let area = egui::Area::new(egui::Id::unique("pen_palette_sub"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.left_bottom() + vec2(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .fill(th.surface2)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(menu.width().max(300.0) - 24.0);
                        if let Some(picker) = mixer {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("EIGENE FARBE"))
                                    .font(font(10.5, W::Semi))
                                    .color(th.muted),
                            );
                            ui.add_space(4.0);
                            picker.ui_on(ui, th, th.surface2);
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let primary = egui::Button::new(
                                    egui::RichText::new(crate::i18n::t("Verwenden und merken"))
                                        .color(th.onacc)
                                        .strong(),
                                )
                                .fill(th.acc);
                                if ui
                                    .add(primary)
                                    .on_hover_text(crate::i18n::t(
                                        "Als Stiftfarbe nehmen und in die eigene Palette legen",
                                    ))
                                    .clicked()
                                {
                                    add = Some(picker.color());
                                }
                                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                                    close = true;
                                }
                            });
                        } else {
                            ui.label(
                                egui::RichText::new(crate::i18n::t(if marker {
                                    "PALETTE FÜR MARKER"
                                } else {
                                    "PALETTE"
                                }))
                                .font(font(10.5, W::Semi))
                                .color(th.muted),
                            );
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical()
                                .max_height(360.0)
                                .show(ui, |ui| {
                                    // The marker can also follow the pens' palette.
                                    if marker
                                        && crate::color_picker::palette_row(
                                            ui,
                                            th,
                                            "Wie Stift",
                                            pens,
                                            current.is_none(),
                                        )
                                        .clicked()
                                    {
                                        chosen = Some(None);
                                    }
                                    for (index, name, colors) in choices {
                                        if crate::color_picker::palette_row(
                                            ui,
                                            th,
                                            name,
                                            colors,
                                            current == Some(*index),
                                        )
                                        .clicked()
                                        {
                                            chosen = Some(Some(*index));
                                        }
                                    }
                                });
                            ui.label(
                                egui::RichText::new(crate::i18n::t(
                                    "Eigene Paletten, Import und Export: Einstellungen → Farben.",
                                ))
                                .font(font(11.5, W::Regular))
                                .color(th.muted),
                            );
                        }
                    });
            });
        self.pen_sub_rect = Some(area.response.rect);
        if let Some(index) = chosen {
            self.choose_tool_palette(marker, index);
            self.pen_palette_menu = false;
        }
        if let Some(color) = add {
            self.add_mixed_color(color);
            self.pen_mixer = None;
        }
        if close {
            self.pen_mixer = None;
        }
    }

    /// Current page (for "Aktuelle Seite" / current page in the export dialog).
    pub fn current_page_index(&self) -> usize {
        self.page
    }

    /// Kind of tape of the study covers (for the export copy).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn cover_style(&self) -> i32 {
        self.study.style
    }

    fn move_page(&mut self, d: i32) {
        let to = self.page as i64 + d as i64;
        if to >= 0 {
            self.move_page_to(self.page, to as usize);
        }
    }

    /// Move page `from` to position `to` (core `move_paper_page`), one undo step. The current page stays
    /// the same page, even if its number changes.
    pub(super) fn move_page_to(&mut self, from: usize, to: usize) {
        let n = self.file.meta.pages.len();
        if from == to || from >= n || to >= n {
            return;
        }
        let current = self.file.meta.pages[self.page.min(n - 1)].id.clone();
        self.record_pages(&[]);
        if self.file.move_paper_page(from, to).is_err() {
            return;
        }
        self.page = self
            .file
            .meta
            .pages
            .iter()
            .position(|p| p.id == current)
            .unwrap_or(to);
        self.attach_changed();
        self.finished_page = None;
        self.dirty = true;
    }

    /// Confirmation before deleting the current page of the active half.
    fn delete_page_dialog(&mut self, ui: &Ui, th: &Theme) -> Option<String> {
        if !self.delete_page_prompt {
            return None;
        }
        let (number, total) = {
            let a = self.active();
            (a.page + 1, a.file.meta.pages.len())
        };
        let modal = crate::material::card(
            ui.ctx(),
            th,
            egui::Id::unique("kritzel_delete_page"),
            360.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    &crate::i18n::trs(format!("Seite {number} von {total} löschen?")),
                    Some(
                        "Der Inhalt bleibt als Sicherung im Heft, lässt sich hier aber nicht rückgängig machen.",
                    ),
                );
                crate::material::card_buttons(ui, th, Some("Abbrechen"), "Löschen", true)
            },
        );
        let confirm = modal.inner == Some(true);
        if modal.inner == Some(false) || modal.should_close() {
            self.delete_page_prompt = false;
        }
        if confirm {
            self.delete_page_prompt = false;
            return self.active_mut().delete_current_page().err();
        }
        None
    }

    pub(super) fn delete_current_page(&mut self) -> Result<(), String> {
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        self.finish_open_comment()?;
        let id = self.page_ref().id.clone();
        // A page goes together with its comment pages (one undo step); a comment page alone goes by itself.
        let attached: Vec<String> = if self.attach_info().parents[self.page].is_none() {
            self.row_of(self.page)[1..]
                .iter()
                .map(|&i| self.file.meta.pages[i].id.clone())
                .collect()
        } else {
            Vec::new()
        };
        if self.file.meta.pages.len() <= attached.len() + 1 {
            return Err("Die letzte Seite eines Hefts bleibt bestehen.".into());
        }
        let removed: Vec<&str> = std::iter::once(id.as_str())
            .chain(attached.iter().map(String::as_str))
            .collect();
        self.record_pages(&removed);
        for page in &attached {
            if let Err(error) = self.file.delete_paper_page(page) {
                self.page_undo.pop();
                return Err(error);
            }
            self.strip_cache.remove(page);
        }
        self.attach_changed();
        // The current page's index may have moved when a comment page before it went.
        self.page = self
            .file
            .meta
            .pages
            .iter()
            .position(|p| p.id == id)
            .unwrap_or(0);
        let next = match self.file.delete_page(&id) {
            Ok(next) => next,
            Err(error) => {
                self.page_undo.pop();
                return Err(error);
            }
        };
        self.attach_changed();
        self.strip_cache.remove(&id);
        self.study.reload(&self.file);
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        self.sel_bar = None;
        self.dirty = true;
        self.finished_page = None;
        self.page = next.min(self.file.meta.pages.len() - 1);
        self.go_aligned(self.page, scroll::Align::Top);
        self.invalidate_shapes();
        Ok(())
    }

    pub(super) fn duplicate_page(&mut self) {
        if !self.can_add_paper_pages() && !self.mixes_pages() {
            return;
        }
        self.finish_pending_dot();
        self.finish_erase();
        self.finish_text();
        if let Err(error) = self.finish_open_comment() {
            self.pending_toast = Some(error);
            return;
        }
        let stamp = now_ms();
        let mut next_id = self.next_id;
        self.record_pages(&[]);
        // The page with its comment pages (`page_attach::duplicate_row`); the copy comes after the row.
        let copied = kritzel_core::page_attach::duplicate_row(&mut self.file, self.page, || {
            next_id += 1;
            format!("p{stamp}-{next_id}")
        });
        self.next_id = next_id;
        self.attach_changed();
        let next = match copied {
            Ok(next) => next,
            Err(error) => {
                // Back to the state before (a row may be half copied).
                self.undo_pages();
                self.page_redo.clear();
                self.pending_toast = Some(error);
                return;
            }
        };
        self.study.reload(&self.file);
        self.dirty = true;
        self.go_aligned(next, scroll::Align::Top);
    }

    // ------------------------------------------------------------ Canvas

    fn canvas(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        pen: &PenFrame,
        pen_eraser: bool,
        allow_start: bool,
    ) {
        let rect = ui.max_rect();
        self.canvas_rect = Some(rect);
        // Idle for background work like the sharp PDF clip: pen near or writing, finger or mouse pressed.
        let input_busy = pen.near
            || !pen.samples.is_empty()
            || ui.input(|i| i.pointer.any_down() || i.any_touches());
        self.note_input(input_busy);
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        self.study_toolbar(ui, th, rect, ui.is_enabled() && !self.input_blocked);
        self.tape_bar(ui, rect, ui.is_enabled() && !self.input_blocked);
        let popup_open = self.has_open_popup(ui.ctx());
        let free = allow_start
            && self.alignment.is_none()
            && self.object_context.is_none()
            && self.pointer.menu.is_none()
            && !popup_open;
        let allow_start = free && self.comment.is_none();
        // An open comment (user wish 2026-12-12): the page behind can still be panned, zoomed and scrolled and a clip
        // frame drawn on it; nothing else starts there. Not while the sheet shows a dialog or menu of its own.
        let pan_only = free
            && self
                .comment
                .as_ref()
                .is_some_and(|draft| draft.allows_page_panning());
        if !allow_start && !pan_only {
            self.pan_from = None;
        }
        if !allow_start
            && !pan_only
            && (self.drawing()
                || self.erasing
                || self.lasso.is_some()
                || self.drag_sel.is_some()
                || self.ruler_drag.is_some()
                || self.pending_dot.is_some()
                || self.tip_gestures.has_sequence())
        {
            self.cancel_canvas_input();
        }
        self.tip_timer(ui.ctx());
        let tip_time = (ui.input(|i| i.time) * 1000.) as u64;
        let pw = self.row_width();
        let endless = self.page_ref().endless == Some(true);
        let fitting = self.fit_pending;
        self.fit_if_pending(rect, pw, endless);
        self.present_camera(ui, rect);
        if fitting && std::mem::take(&mut self.flip_bottom) && !self.scroll_mode() && !endless {
            // Back to the previous page: show its bottom end (like the legacy Android app's `showPageBottom`).
            let ph = self.page_ref().h as f32 * self.zoom;
            if ph > rect.height() - 48.0 {
                self.offset.y = rect.height() - ph - 8.0;
            }
        }
        // Read the time first, then the memory: `input` inside `data` would block itself.
        let now = ui.input(|i| i.time);
        self.pen_hover = ui.ctx().data(|d| {
            d.get_temp::<(Pos2, f64)>(egui::Id::unique("kritzel_pen_hover"))
                .filter(|(pos, time)| {
                    rect.contains(*pos)
                        && now - time < 60.0
                        && !self.float_rects.iter().any(|r| r.contains(*pos))
                })
                .map(|(pos, _)| pos)
        });
        self.hover_tip = self.pen_hover.or_else(|| {
            ui.ctx()
                .data(|d| d.get_temp::<Option<Pos2>>(egui::Id::unique(STYLUS_HOVER_ID)))
                .flatten()
                .filter(|pos| {
                    rect.contains(*pos) && !self.float_rects.iter().any(|r| r.contains(*pos))
                })
        });
        let stylus_active = Self::stylus_touch_active(ui, pen);
        if self.pen_hover.is_some() || stylus_active {
            self.note_pen_sample(ui);
        }
        self.keep_sideways_framing(rect);
        let (multi, touching) = ui.input(|input| (input.multi_touch(), input.any_touches()));
        let pen_owns_canvas = stylus_active
            || self.pen_hover.is_some()
            || (self.live.is_some() && self.live_src == Some(Source::Stift));
        let palm_blocked = self.pointer.block_palm_touch(
            touching,
            pen_owns_canvas
                || (cfg!(target_os = "android") && touching && self.palm_likely_within(ui, 0.25)),
        );
        if palm_blocked {
            if self.pan_touch {
                if self.pan_from.is_some() {
                    // The hand landed before the pen came into hover and moved the view a little: put it back and
                    // forget the swipe towards the next page (otherwise the next finger swipe flips the page).
                    if let Some((page, offset, zoom)) = self.touch_down_view.take()
                        && page == self.page
                    {
                        self.offset = offset;
                        self.zoom = zoom;
                    }
                    self.flip_over = 0.0;
                }
                self.pan_from = None;
                self.pan_touch = false;
                self.hand_tap = None;
                self.fling_tracker.clear();
            }
            self.fling = None;
            self.stop_wheel_motion();
        } else {
            self.finger_pinch(multi, now);
        }
        self.finger_gestures(
            ui,
            rect,
            allow_start,
            palm_blocked || self.live.is_some() || self.erasing,
            multi,
        );
        let pinch = self.route_pinch(ui, rect, pen, allow_start && !palm_blocked, multi);
        if pinch != Some(object_touch::PinchTarget::Selection)
            && !popup_open
            && (multi.is_none()
                || !palm_blocked
                    && (allow_start || pan_only)
                    && ui.is_enabled()
                    && !self.input_blocked)
        {
            self.wheel_navigation(ui, &resp, rect, pen, multi);
        }
        // A press catches a running momentum before it moves on in this frame (like a finger on a phone's list).
        if pen.samples.iter().any(|s| s.phase == Phase::Down) {
            self.fling = None;
        }
        self.wheel_glide_step(ui.ctx(), rect);
        self.enforce_locked_view(rect);
        if self.scroll_mode() {
            if fitting {
                self.scroll_after_fit(rect);
            }
            self.scroll_clamp(rect);
            self.fling_step(ui.ctx(), rect);
            // Page under the hovering pointer (without a pressed button), otherwise the window center.
            let hover = ui.input(|i| {
                (!i.pointer.any_down())
                    .then(|| i.pointer.hover_pos())
                    .flatten()
            });
            if !palm_blocked || !touching {
                self.follow_scroll(rect, hover);
            }
        } else {
            self.fling_step(ui.ctx(), rect);
        }
        let (pw, ph) = (self.page_ref().w as f32, self.page_ref().h as f32);
        let view = self.view(rect);
        if self.ruler_center_pending {
            let (x, y) = view.to_page(rect.center());
            if let Some(ruler) = &mut self.ruler {
                ruler.x = x as f64;
                ruler.y = y as f64;
            }
            self.ruler_center_pending = false;
        }
        let mut cx = CanvasFrame {
            rect,
            view,
            page_w: pw,
            page_h: ph,
            endless,
            allow_start,
            pan_only,
            pen_eraser,
            tip_time,
        };

        self.show_keep_ink(ui, rect, th);
        self.show_angle_confirmation(ui, th, &cx);
        self.show_chart_offer(ui, th, &cx);
        self.show_tick_edit(ui, th, &cx);
        self.formula_panels_ui(ui, th, &cx);
        self.show_area_offer(ui, th, &cx);
        self.show_line_offer(ui, th, &cx);
        self.show_pair_offer(ui, th, &cx);
        let newest = self.handle_pen_samples(ui, pen, &cx, pinch.is_some() || palm_blocked);
        self.tick_press_hold(ui);
        self.tick_pen_wheel(ui);
        self.paint_pen_wheel(ui);
        // Only a real right-click: egui also counts every still hold on the touchscreen as a right-click, and thus
        // the resting hand while writing. Long holds are handled by `tick_press_hold` (pen only on a dot).
        if allow_start
            && resp.clicked_by(egui::PointerButton::Secondary)
            && !resp.long_touched()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let (x, y) = view.to_page(pos);
            self.secondary_click(pos, x, y, view.zoom);
        }
        if endless {
            self.settle_endless_view(ui);
        }
        self.tick_shape_hold(ui.ctx(), tip_time);
        self.tick_object_touch(ui.ctx(), tip_time);
        self.enforce_locked_view(rect);
        let view = self.view(rect);
        cx.view = view;

        let painter = ui.painter_at(rect);
        self.paint_page(ui, &painter, th, &cx);
        // Highlight commented places below the ink.
        self.paint_comment_anchors(&painter, rect, view);
        let mut shapes = self.paint_finished(ui, &painter, rect, view, th.bg);
        self.push_live_shapes(&painter, th, view, &mut shapes);
        painter.extend(shapes);
        if endless {
            let page_id = self.page_ref().id.clone();
            self.paint_pdf_element_matches(&painter, &page_id, view);
        } else {
            for (j, page_view) in self.drawn_pages(rect, view, 0.0) {
                let page_id = self.file.meta.pages[j].id.clone();
                self.paint_pdf_element_matches(&painter, &page_id, page_view);
            }
        }
        self.paint_changes(ui, &painter, rect, view);
        self.paint_pinned_task(&painter, rect, view);
        self.show_focus_timer(ui, rect, th);
        self.paint_study_covers(&painter, &cx, th);
        if endless {
            self.paint_endless_frames(&painter, &cx);
        }
        let to_screen = move |x, y| view.to_screen(x, y);
        self.paint_ruler(&painter, view.zoom, &to_screen);
        self.paint_selection(&painter, th, rect, view);
        self.follow_links(ui.ctx());
        self.update_signal_focus(ui, view);
        self.paint_signal_ui(&painter, th, view);
        self.paint_comment_drag(&painter, view);
        self.paint_comment_tool(&painter, th, view);
        self.paint_diagram_marker(ui, &painter, view);
        self.update_grip_cursor(ui, &cx);
        self.paint_pointer(ui, &painter, th, view);
        self.paint_quick_clip(ui, &painter, th, view);
        self.paint_pdf_text(ui, &painter, th, view);
        self.paint_laser(ui, &painter, view);
        if std::mem::take(&mut self.pdf_comment_request) {
            let rects = self.pdf_text_rects();
            self.comment_pdf_text(rects);
        }
        if std::mem::take(&mut self.pdf_mark_request) {
            self.mark_pdf_selection();
        }
        if std::mem::take(&mut self.pdf_copy_request) {
            self.copy_pdf_selection(ui.ctx());
        }
        self.paint_comment_margin(ui, &painter, rect, view);
        if let Some(t) = newest {
            self.input_to_paint_ms = t.elapsed().as_secs_f32() * 1000.0;
        }
        self.paint_eraser_cursor(ui, &painter, th, &cx);
        self.paint_hover_marker(ui, &painter, th, cx.pen_eraser);
        self.text_history_keys(ui.ctx());
        if allow_start {
            self.type_at_caret(ui);
        }
        self.adopt_text_selection();
        self.inline_text_editor(ui, rect, th, view.zoom, &to_screen);
        self.text_frame(ui, th, rect, view);
        if let Some(draft) = &mut self.text_edit {
            draft.follow_anchors(ui.painter());
        }
        self.inline_table_ui(ui, th, view);
        self.text_toolbar(ui, rect, th);
        self.text_history_observe(ui.ctx());
        self.changes_tap();
        self.link_ui(ui, rect, th, view);
        self.alignment_ui(ui, th);
        self.diagram_ui(ui, th);
        self.comment_ui(ui, th, pen, pen_eraser);
        self.comment_list_ui(ui, th);
        self.object_context_ui(ui, th);
        // Every action of the canvas menu goes to the app; screen clip used to be dropped here and did nothing.
        match self.canvas_menu_ui(ui, th) {
            Some(EdAction::Toast(error)) => self.pending_toast = Some(error),
            Some(action) => {
                self.pending_action = Some(action);
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }

    fn sel_bounds(&self) -> Option<geom::Bounds> {
        if self.sel.is_empty() {
            return None;
        }
        self.elements()
            .iter()
            .filter(|e| e.id().is_some_and(|id| self.sel.iter().any(|s| s == id)))
            .filter_map(kritzel_core::selection::bounds)
            .chain(self.sel_cover_bounds())
            .reduce(geom::Bounds::union)
    }

    fn query_scene(&mut self) -> &kritzel_core::selection::Scene {
        if self.selection_scene.is_none() {
            self.selection_scene = Some(kritzel_core::selection::Scene::new(
                self.elements().to_vec(),
            ));
        }
        self.selection_scene
            .as_ref()
            .expect("Auswahl-Szene wurde erstellt")
    }

    fn delete_sel(&mut self) {
        let mark = self.undo.len();
        let command = kritzel_core::selection::Command::Delete;
        let Ok(mut next) = kritzel_core::selection::apply(self.elements(), &self.sel, &command)
        else {
            return;
        };
        // A deleted automatic junction dot stays away (the wires remember it).
        kritzel_core::schematic::forbid_dots(self.elements(), &mut next);
        if next != self.elements() {
            self.snapshot();
            *self.elements_mut() = next;
            self.invalidate_shapes();
            self.tidy_schematic();
        }
        // Selected tape goes along, in the same undo step.
        self.covers_follow(&command, mark);
        self.sel.clear();
        self.sel_bar = None;
    }

    fn duplicate_sel(&mut self) {
        let Some(bounds) = self.sel_bounds() else {
            return;
        };
        let result =
            kritzel_core::clipboard::Clipboard::capture(&self.file, &self.page_ref().id, &self.sel)
                .and_then(|clipboard| {
                    self.paste_clipboard(
                        &clipboard,
                        Some((
                            (bounds.l + bounds.r) / 2. + 20.,
                            (bounds.t + bounds.b) / 2. + 20.,
                        )),
                    )
                });
        if let Err(error) = result {
            self.pending_toast = Some(error);
        }
    }

    #[cfg(test)]
    fn erase_at(&mut self, x: f32, y: f32) {
        self.erase_at_timed(x, y, 0.);
    }
    fn erase_at_timed(&mut self, x: f32, y: f32, time_ms: f64) {
        if self.erase_session.is_none() {
            self.eraser_dynamics = Default::default();
            let page = self
                .file
                .pages
                .get(&self.page_ref().id)
                .cloned()
                .unwrap_or_default();
            self.next_id += 1;
            let namespace = format!("erase{}-{}", now_ms(), self.next_id);
            self.erase_session = kritzel_core::eraser::EraserSession::new(
                page,
                self.eraser_mode,
                self.eraser_radius * self.page_scale(),
                namespace,
            )
            .ok();
            if let Some(session) = &mut self.erase_session {
                session.set_filter(kritzel_core::eraser::EraseFilter {
                    text: self.eraser_erases_text,
                    ..self.erase_filter
                });
            }
            self.erased_covers.clear();
            self.sel.clear();
            self.selection_scene = None;
        }
        self.eraser_dynamics.update(
            time_ms,
            x as f64,
            y as f64,
            self.zoom as f64,
            self.eraser_speed_grow,
        );
        let radius = self.eraser_dynamics.radius(
            self.eraser_radius,
            self.page_scale(),
            self.zoom as f64,
            self.fit_zoom as f64,
        );
        if let Some(session) = &mut self.erase_session {
            if session.set_radius(radius).is_err() {
                return;
            }
            match session.sample(x as f64, y as f64) {
                Ok(true) => {
                    // Partial cuts keep the shape's ID. Refresh the vector preview and its layer key now.
                    for id in session.changed_shapes() {
                        self.cache.remove(id);
                    }
                }
                Ok(false) => {}
                Err(_) => {
                    self.erase_session = None;
                    self.erasing = false;
                    self.invalidate_shapes();
                }
            }
        }
        // Study tape the eraser touches (filter "Abdeckband"): removed when the gesture ends.
        if self.eraser_erases_tape && self.erase_session.is_some() {
            let page = self.page_ref().id.clone();
            let (x, y) = (x as f64, y as f64);
            let hit: Vec<String> = self
                .study
                .covers(&page)
                .iter()
                .filter(|c| {
                    let nx = x.clamp(c.x, c.x + c.w);
                    let ny = y.clamp(c.y, c.y + c.h);
                    (x - nx).hypot(y - ny) <= radius
                })
                .map(|c| c.id.clone())
                .collect();
            for id in hit {
                if !self.erased_covers.contains(&id) {
                    self.erased_covers.push(id);
                }
            }
        }
    }
    fn finish_erase(&mut self) {
        let Some(session) = self.erase_session.take() else {
            return;
        };
        if session.changed() {
            let named = self.named_tips();
            self.snapshot();
            *self.elements_mut() = session.into_page().elements;
            self.invalidate_shapes();
            self.settle_erased_signals();
            self.restore_tip_names(named);
        }
        let covers = std::mem::take(&mut self.erased_covers);
        if !covers.is_empty() {
            self.remove_covers(covers);
        }
        // "Automatisch zurück" (Goodnotes auto-deselect): after an eraser stroke, the tool used before.
        if self.eraser_auto_deselect
            && self.tool == Tool::Eraser
            && self.previous_tool != Tool::Eraser
        {
            let back = self.previous_tool;
            self.select_tool(back);
        }
    }

    pub fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.pdf_clip.is_some()
            || self.search_window.is_some()
            || self.media.has_dialog()
            || self.active().media.has_dialog()
            || self.alignment.is_some()
            || self.active().alignment.is_some()
        {
            return;
        }
        // An open comment: keys and clipboard act on its sheet (`editor_comments`).
        if self.active().comment.is_some() {
            self.comment_sheet_shortcuts(ctx);
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.begin_search();
            return;
        }
        // Ctrl+Alt+M like Word: comment the selection, otherwise a new comment at the pointer (or in the middle).
        if ctx.input_mut(|input| {
            input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                egui::Key::M,
            )
        }) {
            self.comment_shortcut();
            return;
        }
        self.clipboard_shortcuts(ctx);
        if self.split.active {
            if let Some(right) = &mut self.split.editor {
                right.shortcuts(ctx);
                return;
            }
        }
        if self.inline_table.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.finish_inline_table();
            }
            return;
        }
        if self.cards.writing() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.finish_note_card();
            }
            return;
        }
        if self.text_edit.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.finish_text();
            }
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        // The open snippet bar closes itself on Escape; everything else (copy, cut, paste, undo) keeps working.
        if self.block_gallery.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if self.cancel_comment_tool() || self.clear_pdf_text() || self.clear_pdf_matches() {
                return;
            }
            if self.object_context.is_some()
                || self.object_touch.is_some()
                || self.shape_touch.is_some()
            {
                self.cancel_object_touch();
                return;
            }
            if self.study.state.active {
                self.set_study_mode(false);
                return;
            }
            if self.study.covering {
                self.toggle_cover_tool();
                return;
            }
            if self.live.is_some() {
                self.cancel_canvas_input();
                return;
            }
            if self.shape_menu
                || self.width_menu
                || self.shape_draft.is_some()
                || self.text_tap.is_some()
            {
                self.shape_menu = false;
                self.width_menu = false;
                self.shape_draft = None;
                self.text_tap = None;
                return;
            }
            // Escape leaves what is going on, never the notebook (user report 2026-12-15: it went back to the
            // library, while Escape usually means leaving the current tool): first a selection, then a tool other
            // than a pen goes back to the pen.
            if !self.sel.is_empty() || self.sel_bar.is_some() {
                self.sel.clear();
                self.pinch_selection.clear();
                self.sel_bar = None;
            } else if !matches!(self.tool, Tool::Pen(_)) {
                self.select_tool(Tool::Pen(self.shape_pen));
            }
            return;
        }
        if ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
        }) {
            // A chosen tape goes like the tape bar's "Löschen" (user wish 2026-12-12).
            if self.study.covering && self.study.selected.is_some() {
                self.study_action(study::Action::Delete);
            } else {
                self.delete_sel();
            }
        }
        let (redo, undo, fit) = ctx.input_mut(|i| {
            (
                // egui ignores extra Shift modifiers: consume the specific redo first.
                i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    egui::Key::Z,
                ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Num0)
                    || (self.is_endless_page()
                        && i.consume_key(egui::Modifiers::NONE, egui::Key::Home)),
            )
        });
        if undo {
            self.do_undo();
        }
        if redo {
            self.do_redo();
        }
        if fit {
            self.fit_pending = true;
        }
    }

    /// A pen stroke is being drawn. The UI itself then does not need its intermediate points.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn inking(&self) -> bool {
        self.live.is_some()
    }

    pub fn drawing(&self) -> bool {
        self.live.is_some()
            || self.pan_from.is_some()
            || self.drag_sel.is_some()
            || self.lasso.is_some()
            || self.object_touch.is_some()
            || self.shape_touch.is_some()
            || self.image_touch.is_some()
            || self.study.drag.is_some()
            || self.shape_draft.is_some()
            || self.text_tap.is_some()
            || self
                .split
                .editor
                .as_ref()
                .is_some_and(|right| right.drawing())
    }
}

fn fmt_w(w: f64) -> String {
    if w.fract() == 0.0 {
        format!("{w:.0}")
    } else {
        format!("{w}")
    }
}

/// Model millimeters per egui point: 30160 digitizer units over 1920 pixels, training scale 97 units per mm.
fn predict_mm_per_point(pixels_per_point: f32) -> f64 {
    0.162 * pixels_per_point.max(0.1) as f64
}

/// Upper bound of the time until photon output in ms (0 = off), adjustable at runtime with F7/F8 in 10 ms steps;
/// initial value from `KRITZEL_PREDICT_MS`, otherwise 60 ms. The effective time follows the measured
/// latency, the speed and the uncertainty expected by the model.
pub static PREDICT_MS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(60);

fn predict_ahead_ms() -> f64 {
    f64::from(PREDICT_MS.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(test)]
mod width_step_tests {
    use super::*;

    #[test]
    fn the_default_marker_width_has_its_own_slider_step() {
        let ed = Editor::new(
            KritzelFile::new(
                serde_json::from_value(serde_json::json!({"id": "w", "title": "W", "pages": []}))
                    .unwrap(),
            ),
            None,
        );
        assert_eq!(MARKER_STEPS[step_index(&MARKER_STEPS, ed.hl_w)], ed.hl_w);
        // A width between two steps shows at the nearest one, not at the left end.
        assert_eq!(MARKER_STEPS[step_index(&MARKER_STEPS, 25.0)], 24.0);
        assert_eq!(PEN_STEPS[step_index(&PEN_STEPS, 5.0)], 4.0);
        assert_eq!(step_index(&MARKER_STEPS, 99.0), MARKER_STEPS.len() - 1);
    }
}

#[cfg(test)]
mod toolbar_layout_tests {
    use super::*;

    /// Draw the page bar windowless: time in seconds, events of this frame.
    fn strip_frame(ed: &mut Editor, ctx: &egui::Context, t: f64, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(t),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                let r = Rect::from_min_max(pos2(10.0, 10.0), pos2(106.0, 590.0));
                ed.strip(ui, r, &Theme::LIGHT, &mut Icons::default());
            },
        );
        out.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn finger(id: u64, phase: egui::TouchPhase, pos: Pos2) -> egui::Event {
        egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        }
    }

    /// User request, 2026-11-09: a finger swipe coasts with momentum; the scrollbar shows the share and can be dragged.
    #[test]
    fn page_strip_flings_after_a_finger_swipe_and_its_bar_drags() {
        let mut ed = test_util::editor_pages(30, Tool::Hand);
        let ctx = egui::Context::default();
        strip_frame(&mut ed, &ctx, 0.0, vec![]);
        // Fast swipe up with the finger (touch and pointer as from the window system).
        let start = pos2(58.0, 500.0);
        strip_frame(
            &mut ed,
            &ctx,
            1.0,
            vec![
                finger(1, egui::TouchPhase::Start, start),
                egui::Event::PointerMoved(start),
                button(start, true),
            ],
        );
        let mut t = 1.0;
        let mut at = start;
        for _ in 0..5 {
            t += 0.016;
            at -= vec2(0.0, 40.0);
            strip_frame(
                &mut ed,
                &ctx,
                t,
                vec![
                    finger(1, egui::TouchPhase::Move, at),
                    egui::Event::PointerMoved(at),
                ],
            );
        }
        let released_at = ed.strip_scroll;
        t += 0.016;
        strip_frame(
            &mut ed,
            &ctx,
            t,
            vec![finger(1, egui::TouchPhase::End, at), button(at, false)],
        );
        assert!(ed.strip_fling.is_some(), "Schwung nach schnellem Wisch");
        for _ in 0..20 {
            t += 0.016;
            strip_frame(&mut ed, &ctx, t, vec![]);
        }
        assert!(
            ed.strip_scroll > released_at + 50.0,
            "läuft weiter: {released_at} → {}",
            ed.strip_scroll
        );
        // Drag the bar's thumb all the way down: the end of the notebook.
        ed.strip_fling = None;
        ed.strip_scroll = 0.0;
        strip_frame(&mut ed, &ctx, 5.0, vec![]);
        let grip = pos2(100.0, 140.0);
        strip_frame(
            &mut ed,
            &ctx,
            5.1,
            vec![egui::Event::PointerMoved(grip), button(grip, true)],
        );
        assert!(ed.strip_bar_grab.is_some(), "Griff gefasst");
        let bottom = pos2(100.0, 600.0);
        strip_frame(&mut ed, &ctx, 5.2, vec![egui::Event::PointerMoved(bottom)]);
        strip_frame(&mut ed, &ctx, 5.3, vec![button(bottom, false)]);
        let content: f32 = ed
            .file
            .meta
            .pages
            .iter()
            .map(|_| (80.0_f32 * 800.0 / 600.0).min(150.0) + 28.0)
            .sum();
        assert!(
            ed.strip_scroll > content * 0.7,
            "unten: {}",
            ed.strip_scroll
        );
        assert!(ed.strip_bar_grab.is_none());
        assert_eq!(ed.page, 0, "Ziehen am Griff öffnet keine Seite");
        // Tapping higher up in the bar jumps there.
        let high = pos2(100.0, 200.0);
        strip_frame(
            &mut ed,
            &ctx,
            6.0,
            vec![egui::Event::PointerMoved(high), button(high, true)],
        );
        strip_frame(&mut ed, &ctx, 6.1, vec![button(high, false)]);
        assert!(
            ed.strip_scroll < content * 0.4,
            "gesprungen: {}",
            ed.strip_scroll
        );
        assert_eq!(ed.page, 0, "der Sprung öffnet keine Seite");
    }

    /// User finding, 2026-11-09: more pages than the bar shows could not be reached; hold and drag
    /// should change the order.
    #[test]
    fn page_strip_menu_opens_by_right_click_or_holding_still_and_its_commands_place_pages() {
        let mut ed = test_util::editor_pages(3, Tool::Hand);
        let ctx = egui::Context::default();
        let ids = |ed: &Editor| -> Vec<String> {
            ed.file.meta.pages.iter().map(|p| p.id.clone()).collect()
        };
        strip_frame(&mut ed, &ctx, 0.0, vec![]);
        // Right-click on the second preview.
        let second = pos2(58.0, 100.0 + 178.0);
        strip_frame(
            &mut ed,
            &ctx,
            0.1,
            vec![
                egui::Event::PointerMoved(second),
                egui::Event::PointerButton {
                    pos: second,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(
            ed.strip_menu.map(|(i, _)| i),
            Some(1),
            "Rechtsklick öffnet das Menü"
        );
        ed.strip_menu = None;
        // Hold the first preview still and release: menu instead of reordering.
        let first = pos2(58.0, 100.0);
        strip_frame(
            &mut ed,
            &ctx,
            1.0,
            vec![egui::Event::PointerMoved(first), button(first, true)],
        );
        for k in 1..=10 {
            strip_frame(&mut ed, &ctx, 1.0 + k as f64 * 0.05, vec![]);
        }
        strip_frame(&mut ed, &ctx, 1.6, vec![button(first, false)]);
        assert_eq!(
            ed.strip_menu.map(|(i, _)| i),
            Some(0),
            "langes Halten öffnet das Menü"
        );
        assert_eq!(ids(&ed), ["p1", "p2", "p3"], "nichts umgeordnet");
        // Commands: below, above, duplicate; delete asks first.
        ed.strip_menu = None;
        {
            ed.menu_on_page(1);
            ed.run_page_cmd(
                page_panel::PageCmd::Add(PagePlace::After, PageKind::Like),
                &egui::Context::default(),
            );
        }
        assert_eq!(ed.page, 2, "neue Seite unter p2 ist die aktuelle");
        let below = ids(&ed)[2].clone();
        assert!(!["p1", "p2", "p3"].contains(&below.as_str()));
        {
            ed.menu_on_page(0);
            ed.run_page_cmd(
                page_panel::PageCmd::Add(PagePlace::Before, PageKind::Like),
                &egui::Context::default(),
            );
        }
        assert_eq!(ed.page, 0);
        assert_eq!(
            ids(&ed)[1..],
            ["p1".to_string(), "p2".into(), below.clone(), "p3".into()]
        );
        {
            ed.menu_on_page(4);
            ed.run_page_cmd(page_panel::PageCmd::Duplicate, &egui::Context::default());
        }
        assert_eq!(ids(&ed).len(), 6);
        assert_eq!(ed.page, 5, "Kopie von p3 liegt dahinter");
        {
            ed.menu_on_page(2);
            ed.run_page_cmd(page_panel::PageCmd::Delete, &egui::Context::default());
        }
        assert!(ed.delete_page_prompt, "Löschen fragt erst nach");
        assert_eq!(ed.page, 2);
        // Undo takes an inserted page out again.
        ed.delete_page_prompt = false;
        let before = ids(&ed).len();
        {
            ed.menu_on_page(0);
            ed.run_page_cmd(
                page_panel::PageCmd::Add(PagePlace::After, PageKind::Like),
                &egui::Context::default(),
            );
        }
        ed.do_undo();
        assert_eq!(ids(&ed).len(), before);
    }

    /// Visual check: `cargo test -p kritzel-desktop --lib page_menu_snapshot -- --ignored`,
    /// image `target/onenote-qa/seitenmenue.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn page_menu_snapshot() {
        use crate::qa_render;
        let mut ed = test_util::editor_pages(4, Tool::Hand);
        ed.one_note_layout = false;
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut icons = Icons::default();
        let mut output = None;
        for frame in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            let mut input = qa_render::input(1024.0, 640.0, frame);
            if frame == 2 {
                // Right-click on the second preview of the page bar.
                let at = pos2(180.0, 520.0);
                input.events.push(egui::Event::PointerMoved(at));
                input.events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            output = Some(ctx.run_ui(input, |ui| {
                ed.editor_ui(
                    ui,
                    &th,
                    &mut icons,
                    &PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
        }
        assert!(ed.strip_menu.is_some(), "Menü offen");
        qa_render::save(&ctx, output.unwrap(), 1024.0, 640.0, "seitenmenue");
    }

    #[test]
    fn plus_inserts_a_page_below_the_current_one() {
        let mut ed = test_util::editor_pages(3, Tool::Pen("BALLPOINT"));
        ed.go(0);
        ed.add_page();
        assert_eq!(ed.page, 1);
        let order: Vec<&str> = ed.file.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(order[0], "p1");
        assert_eq!(order[2..], ["p2", "p3"]);
        // With a template, also below the current one.
        ed.add_page_with_template("GRID");
        assert_eq!(ed.page, 2);
        assert_eq!(ed.page_ref().tpl, "GRID");
        assert_eq!(ed.file.meta.pages[3].id, "p2");
    }

    #[test]
    fn page_strip_scrolls_and_reorders_by_hold_and_drag() {
        let mut ed = test_util::editor_pages(12, Tool::Hand);
        let ctx = egui::Context::default();
        let ids = |ed: &Editor| {
            ed.file
                .meta
                .pages
                .iter()
                .map(|p| p.id.clone())
                .collect::<Vec<_>>()
        };
        strip_frame(&mut ed, &ctx, 0.0, vec![]);
        // The wheel over the bar scrolls the previews.
        let over = pos2(58.0, 300.0);
        strip_frame(
            &mut ed,
            &ctx,
            0.1,
            vec![
                egui::Event::PointerMoved(over),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -400.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
        );
        for k in 0..20 {
            strip_frame(&mut ed, &ctx, 0.2 + k as f64 * 0.05, vec![]);
        }
        assert!(ed.strip_scroll > 100.0, "gescrollt: {}", ed.strip_scroll);
        // Dragging without holding scrolls back, without opening or reordering the page.
        let before = ed.strip_scroll;
        strip_frame(
            &mut ed,
            &ctx,
            2.0,
            vec![egui::Event::PointerMoved(over), button(over, true)],
        );
        strip_frame(
            &mut ed,
            &ctx,
            2.05,
            vec![egui::Event::PointerMoved(over + vec2(0.0, 60.0))],
        );
        strip_frame(
            &mut ed,
            &ctx,
            2.1,
            vec![button(over + vec2(0.0, 60.0), false)],
        );
        assert!(
            ed.strip_scroll < before - 40.0,
            "Ziehen scrollt: {before} → {}",
            ed.strip_scroll
        );
        assert_eq!(ids(&ed)[0], "p1");
        assert_eq!(ed.page, 0);
        // All the way up, then hold the first preview and drag it behind the third.
        ed.strip_scroll = 0.0;
        strip_frame(&mut ed, &ctx, 3.0, vec![]);
        let first = pos2(58.0, 100.0);
        strip_frame(
            &mut ed,
            &ctx,
            3.1,
            vec![egui::Event::PointerMoved(first), button(first, true)],
        );
        for k in 1..=10 {
            strip_frame(&mut ed, &ctx, 3.1 + k as f64 * 0.05, vec![]);
        }
        assert_eq!(
            ed.strip_press.map(|p| p.mode),
            Some(StripMode::Reorder),
            "nach dem Halten wird umgeordnet"
        );
        let target = pos2(58.0, 470.0);
        strip_frame(&mut ed, &ctx, 3.7, vec![egui::Event::PointerMoved(target)]);
        strip_frame(&mut ed, &ctx, 3.75, vec![button(target, false)]);
        let order = ids(&ed);
        assert_ne!(
            order[0], "p1",
            "die erste Seite ist weitergewandert: {order:?}"
        );
        let moved = order.iter().position(|id| id == "p1").unwrap();
        assert!(moved >= 2, "p1 steht weiter unten: {order:?}");
        assert_eq!(ed.page, moved, "die aktuelle Seite bleibt dieselbe Seite");
        assert_eq!(ed.page_undo.len(), 1, "ein Rückgängig-Schritt");
        // A short tap opens a page.
        let tap = pos2(58.0, 100.0);
        strip_frame(
            &mut ed,
            &ctx,
            5.0,
            vec![egui::Event::PointerMoved(tap), button(tap, true)],
        );
        strip_frame(&mut ed, &ctx, 5.05, vec![button(tap, false)]);
        assert_eq!(ed.page, 0);
    }

    #[test]
    fn selected_ink_shows_and_changes_its_color_and_width_in_one_undo_step() {
        let mut ed = test_util::editor_with(
            serde_json::json!([
                {"t": "s", "id": "a", "pen": "BALLPOINT", "c": -16777216, "w": 2, "p": [10, 10, 0.5, 90, 90, 0.5]},
                {"t": "f", "id": "m", "k": "LINE", "pen": "HIGHLIGHTER", "c": -256, "w": 12, "p": [0, 0, 50, 50]}
            ]),
            Tool::Hand,
        );
        assert_eq!(ed.sel_ink(), None, "ohne Auswahl keine Knöpfe");
        ed.sel = vec!["a".into()];
        assert_eq!(ed.sel_ink(), Some((-16777216, 2.0, false)));
        ed.apply_touch_command(kritzel_core::selection::Command::Width { width: 6.0 });
        ed.apply_touch_command(kritzel_core::selection::Command::Recolor { color: -65536 });
        assert_eq!(ed.sel_ink(), Some((-65536, 6.0, false)));
        ed.do_undo();
        assert!(
            matches!(&ed.elements()[0], Element::Stroke(s) if s.c == -16777216 && s.w == 6.0),
            "Rückgängig nimmt nur die Farbe zurück"
        );
        ed.sel = vec!["m".into()];
        assert_eq!(
            ed.sel_ink(),
            Some((-256, 12.0, true)),
            "Marker zeigt Marker-Stufen"
        );
    }

    #[test]
    fn deleting_a_page_needs_confirmation_and_keeps_a_backup() {
        let mut ed = test_util::editor_pages(3, Tool::Hand);
        ed.go(1);
        let id = ed.page_ref().id.clone();
        ed.delete_current_page().unwrap();
        assert_eq!(ed.file.meta.pages.len(), 2);
        assert_eq!(ed.page, 0);
        assert!(
            ed.file
                .entry(&format!("pages/{id}.json.geloescht"))
                .is_some()
        );
        assert!(ed.dirty);
        ed.delete_current_page().unwrap();
        assert!(ed.delete_current_page().is_err(), "letzte Seite bleibt");
        assert_eq!(ed.file.meta.pages.len(), 1);
    }

    #[test]
    fn top_toolbar_reflows_in_narrow_windows_and_reuses_the_same_editor() {
        for width in [390.0, 800.0, 1400.0] {
            let mut ed = test_util::editor_pages(2, Tool::Pen("BALLPOINT"));
            ed.sync_favorites(&kritzel_core::settings::Settings::default());
            ed.show_pages = false;
            let before = ed.file.clone();
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut icons = Icons::default();
            let mut frames = Vec::new();
            for top in [false, true, false] {
                ed.one_note_layout = top;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 680.0))),
                        ..Default::default()
                    },
                    |ui| {
                        ed.editor_ui(
                            ui,
                            &Theme::LIGHT,
                            &mut icons,
                            &PenFrame {
                                samples: vec![],
                                near: false,
                            },
                            false,
                        );
                    },
                );
                out.textures_delta.clear();
                frames.push(ed.canvas_rect.unwrap());
            }
            assert_eq!(frames[0], frames[2]);
            // In the classic view the bars float above the canvas: as wide as in the OneNote view, whose row
            // above is flatter.
            assert_eq!(frames[1].left(), frames[0].left());
            assert_eq!(frames[1].top(), ribbon::BAR_HEIGHT);
            assert_eq!(frames[1].width(), frames[0].width());
            assert_eq!(frames[0].top(), 56.0);
            assert!(frames[1].height() > frames[0].height());
            assert_eq!(ed.file, before);
        }
    }

    #[test]
    fn tab_bookmark_restores_page_by_id_even_after_reordering() {
        let mut original = test_util::editor_pages(3, Tool::Hand);
        original.go(1);
        original.zoom = 1.8;
        original.offset = vec2(-220.0, 38.0);
        original.fit_pending = false;
        let view = original.notebook_view();
        let mut reopened = test_util::editor_pages(3, Tool::Hand);
        reopened.file.meta.pages.swap(1, 2);
        reopened.restore_notebook_view(&view);
        assert_eq!(reopened.page, 2);
        assert_eq!(reopened.zoom, 1.8);
        assert_eq!(reopened.offset, vec2(-220.0, 38.0));
        assert!(!reopened.fit_pending);
    }
}

#[cfg(test)]
mod background_save_tests {
    use super::*;

    fn stroke(id: &str) -> Element {
        Element::Stroke(kritzel_core::model::Stroke {
            id: id.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: vec![10., 10., 0.5, 40., 40., 0.5],
            d: None,
            extra: Default::default(),
        })
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "kritzel-bg-{name}-{}-{}.kritzel",
            std::process::id(),
            now_ms()
        ))
    }

    fn ids(path: &std::path::Path) -> Vec<String> {
        crate::host::read_notebook(path).unwrap().pages["p1"]
            .elements
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect()
    }

    #[test]
    fn background_save_writes_a_snapshot_and_a_later_save_waits_for_it() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        let path = temp_path("snapshot");
        ed.path = Some(path.clone());
        ed.append_element(stroke("a"));
        ed.save_in_background().unwrap();
        // The UI thread counts as saved immediately and may keep drawing.
        assert!(!ed.dirty);
        ed.append_element(stroke("b"));
        assert!(ed.dirty);
        // The synchronous save waits for the background one and then writes the newer state.
        ed.save().unwrap();
        assert!(!ed.saving_in_background());
        assert_eq!(ids(&path), ["a", "b"]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_second_background_save_waits_until_the_first_is_done() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        let path = temp_path("twice");
        ed.path = Some(path.clone());
        ed.append_element(stroke("a"));
        ed.save_in_background().unwrap();
        ed.append_element(stroke("b"));
        // If one is still running, the new change stays pending instead of a second concurrent writer;
        // if it is already done, the next one starts. Two never run at the same time.
        ed.save_in_background().unwrap();
        assert!(ed.dirty || ed.saving_in_background());
        ed.wait_for_background_save().unwrap();
        ed.save_in_background().unwrap();
        ed.wait_for_background_save().unwrap();
        assert!(!ed.dirty);
        assert_eq!(ids(&path), ["a", "b"]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_failed_background_save_reports_once_and_keeps_the_changes_unsaved() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        // A folder that does not exist: writing must fail.
        ed.path = Some(std::env::temp_dir().join("kritzel-gibt-es-nicht/x/heft.kritzel"));
        ed.append_element(stroke("a"));
        ed.save_in_background().unwrap();
        let error = ed.wait_for_background_save();
        assert!(error.is_err());
        assert!(ed.dirty, "die Änderung gilt wieder als ungespeichert");
        assert!(
            ed.poll_background_save().is_none(),
            "der Fehler kommt nur einmal"
        );
    }
}

#[cfg(test)]
mod favorite_drag_tests {
    use super::*;
    use kritzel_core::pen_presets::Preset;

    fn preset(color: u32) -> Preset {
        Preset {
            kind: "BALLPOINT".into(),
            color: color as i32,
            width: 1.0,
            extra: Default::default(),
        }
    }

    /// Classic view with the favorites column; frames with pointer events.
    fn frames(ed: &mut Editor, ctx: &egui::Context, steps: Vec<Vec<egui::Event>>) {
        let mut icons = Icons::default();
        for events in steps {
            // Each frame 0.3 s after the previous one: reordering only starts after a short hold.
            let time = ctx.input(|i| i.time) + 0.3;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                },
            );
            output.textures_delta.clear();
        }
    }

    fn drag(from: Pos2, to: Pos2) -> Vec<Vec<egui::Event>> {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![
            vec![egui::Event::PointerMoved(from)],
            vec![button(from, true)],
            // Hold first, then drag: otherwise the list scrolls (bug list 2026-11-12).
            vec![],
            vec![],
            vec![egui::Event::PointerMoved(from + vec2(0.0, 12.0))],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false)],
            vec![],
        ]
    }

    #[test]
    fn dragging_a_favorite_moves_it_between_others_and_outside_cancels() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.one_note_layout = false;
        ed.show_favs = true;
        ed.presets = vec![preset(0xff000001), preset(0xff000002), preset(0xff000003)];
        let ctx = egui::Context::default();
        frames(&mut ed, &ctx, vec![vec![], vec![]]);
        let rects = ed.fav_rects.clone();
        assert_eq!(rects.len(), 3, "Favoritenspalte sichtbar");
        // Drag the first favorite below the third.
        let below = rects[2].center_bottom() + vec2(0.0, 6.0);
        frames(&mut ed, &ctx, drag(rects[0].center(), below));
        let colors: Vec<u32> = ed.presets.iter().map(|p| p.color as u32).collect();
        assert_eq!(colors, [0xff000002, 0xff000003, 0xff000001]);
        assert_eq!(ed.fav_drag, None);
        assert!(
            ed.presets_changed,
            "Die Reihenfolge wird in den Einstellungen gesichert"
        );
        // Releasing far to the right on the page changes nothing.
        let rects = ed.fav_rects.clone();
        frames(&mut ed, &ctx, drag(rects[1].center(), pos2(900.0, 400.0)));
        let colors: Vec<u32> = ed.presets.iter().map(|p| p.color as u32).collect();
        assert_eq!(colors, [0xff000002, 0xff000003, 0xff000001]);
        assert_eq!(ed.fav_drag, None);
    }

    /// Pen and finger: lifting off ends the pointer in the same frame (`PointerGone`), so the drop position must
    /// come from the last frame of the drag (bug report 2026-11-23: the marker showed the gap, but the favorite
    /// jumped back).
    #[test]
    fn a_favorite_dropped_by_lifting_the_pen_stays_where_the_marker_was() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.one_note_layout = false;
        ed.show_favs = true;
        ed.presets = vec![preset(0xff000001), preset(0xff000002), preset(0xff000003)];
        let ctx = egui::Context::default();
        frames(&mut ed, &ctx, vec![vec![], vec![]]);
        let rects = ed.fav_rects.clone();
        let below = rects[2].center_bottom() + vec2(0.0, 6.0);
        let mut steps = drag(rects[0].center(), below);
        // Release frame of a pen: button up and pointer gone together.
        steps[6].push(egui::Event::PointerGone);
        frames(&mut ed, &ctx, steps);
        let colors: Vec<u32> = ed.presets.iter().map(|p| p.color as u32).collect();
        assert_eq!(colors, [0xff000002, 0xff000003, 0xff000001]);
        assert_eq!(ed.fav_drag, None);
    }

    #[test]
    fn dragging_a_favorite_at_once_does_not_reorder_so_the_list_can_scroll() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.one_note_layout = false;
        ed.show_favs = true;
        ed.presets = vec![preset(0xff000001), preset(0xff000002), preset(0xff000003)];
        let ctx = egui::Context::default();
        frames(&mut ed, &ctx, vec![vec![], vec![]]);
        let rects = ed.fav_rects.clone();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let from = rects[0].center();
        let below = rects[2].center_bottom() + vec2(0.0, 6.0);
        frames(
            &mut ed,
            &ctx,
            vec![
                vec![egui::Event::PointerMoved(from)],
                vec![button(from, true)],
                vec![egui::Event::PointerMoved(from + vec2(0.0, 20.0))],
                vec![egui::Event::PointerMoved(below)],
                vec![button(below, false)],
            ],
        );
        assert_eq!(ed.fav_drag, None);
        let colors: Vec<u32> = ed.presets.iter().map(|p| p.color as u32).collect();
        assert_eq!(colors, [0xff000001, 0xff000002, 0xff000003]);
    }

    /// Visual check in the middle of a drag: `cargo test -p kritzel-desktop --lib favorite_drag_snapshot -- --ignored`,
    /// image `target/onenote-qa/favoriten-ziehen.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn favorite_drag_snapshot() {
        use crate::qa_render;
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.one_note_layout = false;
        ed.show_favs = true;
        ed.presets = vec![
            preset(0xff14161a),
            preset(0xffe5384d),
            preset(0xff2f6bff),
            preset(0xff1fb36b),
        ];
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut icons = Icons::default();
        let mut output = None;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for frame in 0..8 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            let mut input = qa_render::input(1024.0, 640.0, frame);
            if frame >= 3 {
                let rects = &ed.fav_rects;
                let from = rects[3].center();
                let gap = pos2(rects[0].center().x, rects[1].bottom() + 2.0);
                input.events.push(match frame {
                    3 => egui::Event::PointerMoved(from),
                    4 => button(from, true),
                    5 => egui::Event::PointerMoved(from + vec2(0.0, -12.0)),
                    _ => egui::Event::PointerMoved(gap),
                });
            }
            output = Some(ctx.run_ui(input, |ui| {
                ed.editor_ui(
                    ui,
                    &th,
                    &mut icons,
                    &PenFrame {
                        samples: vec![],
                        near: false,
                    },
                    false,
                );
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1024.0, 640.0, "favoriten-ziehen");
    }
}

#[cfg(test)]
mod last_page_tests {
    use super::*;

    /// Zoom and scroll per notebook on this device (`ReadingViews`) come back after a restart, but only while the
    /// notebook opens on the page they were taken on.
    #[test]
    fn zoom_and_scroll_come_back_only_on_the_page_they_were_taken() {
        let mut views = crate::reading_views::ReadingViews::default();
        let mut ed = test_util::editor_pages(3, Tool::Hand);
        ed.path = Some(PathBuf::from("Heft.kritzel"));
        ed.file.meta.id = "heft".into();
        ed.go(2);
        ed.zoom = 2.5;
        ed.offset = vec2(-120.0, -840.0);
        ed.fit_pending = false;
        views.remember(&ed, false);
        let reopen = |page: usize| {
            let mut again = Editor::new(ed.file.clone(), Some(PathBuf::from("Heft.kritzel")));
            again.go(page);
            let before = (again.zoom, again.offset);
            views.restore(&mut again);
            (before, (again.zoom, again.offset))
        };
        // The next app start opens page 3 (`lastPage`): the view comes back.
        assert_eq!(reopen(2).1, (2.5, vec2(-120.0, -840.0)));
        // Another device moved on to page 1: its page wins, the view stays as it opens.
        let (before, after) = reopen(0);
        assert_eq!(before, after);
        // A notebook without a file (unsaved) is not remembered.
        let mut loose = test_util::editor_pages(1, Tool::Hand);
        loose.file.meta.id = "lose".into();
        views.remember(&loose, false);
        assert!(!views.knows("lose"));
        assert!(NotebookView::from_json(&serde_json::json!({"page": "p", "zoom": "x"})).is_none());
    }

    #[test]
    fn the_last_open_page_is_saved_and_restored_without_touching_modified() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-lastpage-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Heft.kritzel");
        let mut ed = test_util::editor_pages(3, Tool::Hand);
        ed.path = Some(path.clone());
        ed.dirty = true;
        ed.save().unwrap();
        let modified = ed.file.meta.modified;
        // Only flipped: recorded on save, without changing `modified`.
        ed.go(2);
        assert!(!ed.dirty);
        ed.save().unwrap();
        assert_eq!(ed.file.meta.modified, modified);
        let file = crate::host::read_notebook(&path).unwrap();
        assert_eq!(
            file.meta.extra.get("lastPage").and_then(|v| v.as_u64()),
            Some(2)
        );
        let mut reopened = Editor::new(file, Some(path.clone()));
        assert_eq!(reopened.page, 0);
        reopened.restore_last_page();
        assert_eq!(reopened.page, 2);
        // Back to page 1: the value follows.
        reopened.go(0);
        reopened.save().unwrap();
        let again = crate::host::read_notebook(&path).unwrap();
        assert_eq!(
            again.meta.extra.get("lastPage").and_then(|v| v.as_u64()),
            Some(0)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
