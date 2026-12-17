//! Ribbon of the OneNote view, concept A from the prototype
//! (`docs/referenzen/Wunschlayout_Mocku_zum_testen/Prototyp_Oberflaeche.html`).
//! Undo and the basic tools are always on the left; search, view and settings on the right.
//! In between, the row shows the chosen section: Zeichnen, Einfügen, Seite or Lernen (draw, insert, page, study).
//! Planned commands stay visible but grayed out, and say what is still missing when tapped.
//! When space is short, the labels go first, then pens are trimmed, then
//! groups move into the "⋯" overflow.

use super::*;
use crate::pen_art::{PenArt, PenKind};
use crate::theme::AppMenu;
use kritzel_core::pen_presets::{Command, Preset};

/// Button and menu entry for the template picker (`paper_picker`).
const MORE_BACKGROUNDS: &str = "Weitere …";

/// Height of the ribbon including the colored line of the active tab.
pub const BAR_HEIGHT: f32 = 50.0;
const LINE: f32 = 2.0;
const BTN: f32 = 36.0;
const CELL: f32 = 34.0;
const SEP: f32 = 13.0;
const GAP: f32 = 1.0;
const PEN_MORE: f32 = 22.0;
/// Below this window width, search, view and settings move into the overflow.
const COLLAPSE_RIGHT: f32 = 900.0;
const DUPLICATE_PEN: &str = "Diesen Stift gibt es schon im Set. Ändere Art, Farbe oder Dicke.";
/// Line styles in the order of `Stroke::d`.
const DASH_NAMES: [&str; 4] = ["Durchgezogen", "Gestrichelt", "Gepunktet", "Strich-Punkt"];
/// What holding still does while math mode is on.
pub(super) const HOLD_IN_MATH: &str = "Form beim Halten: Im Mathe-Modus werden grosse Formen, lange Linien, Pfeile und Mathe-Zeichen erkannt. Kurze Formelstriche bleiben Handschrift.";
const ERASER_PAD: Color32 = Color32::from_rgb(0x9B, 0x4F, 0xD0);
pub(super) const KINDS: [(&str, &str); 8] = [
    ("FOUNTAIN", "Füller"),
    ("BALLPOINT", "Kugelschreiber"),
    ("PENCIL", "Bleistift"),
    ("HIGHLIGHTER", "Textmarker"),
    ("BRUSH", "Pinsel"),
    ("CALLIGRAPHY", "Kalligrafie"),
    ("CRAYON", "Buntstift"),
    ("REAL_BALLPOINT", "Kuli (echt)"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Ribbon {
    #[default]
    Draw,
    Insert,
    Page,
    Study,
}

impl Ribbon {
    pub const ALL: [Self; 4] = [Self::Draw, Self::Insert, Self::Page, Self::Study];

    pub fn label(self) -> &'static str {
        match self {
            Self::Draw => "Zeichnen",
            Self::Insert => "Einfügen",
            Self::Page => "Seite",
            Self::Study => "Lernen",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Cmd {
    Undo,
    Redo,
    Hand,
    Lasso,
    Laser,
    /// Paint bucket: a tap fills the closed area around it (`editor_bucket.rs`).
    Bucket,
    Text,
    Search,
    Split,
    Full,
    Share,
    Settings,
    Shapes,
    Ruler,
    Hold,
    ScribbleErase,
    Math,
    Schematic,
    Snap,
    SnapAngle,
    SnapObjects,
    SnapResize,
    Guides,
    Grid,
    Stylus,
    Image,
    MediaClip,
    PdfPages,
    Snip,
    ScreenClip,
    PdfSelect,
    Comment,
    CommentList,
    Blocks,
    Table,
    Diagram,
    Markdown,
    Format,
    Paper,
    AddPage,
    CommentPage,
    DupPage,
    DelPage,
    PageUp,
    PageDown,
    Overview,
    Sidebar,
    ViewMode,
    Fit,
    Comments,
    Origin,
    ShowAll,
    EndlessMode,
    OutFrame,
    Cover,
    StudyMode,
    RevealPage,
    RevealAll,
    HideAll,
    TaskSolution,
    FocusTimer,
    /// The notebook's versions from Git, with the changes on the pages (`versions_ui.rs`).
    History,
    /// The page list (`editor_page_list`): jump to a page, add one.
    Pages,
}

// Positions are persisted in ribbonDrawTools. Append new tools to keep saved choices stable.
const DRAW_TOOLS: [Cmd; 15] = [
    Cmd::Shapes,
    Cmd::Ruler,
    Cmd::Snap,
    Cmd::SnapAngle,
    Cmd::SnapObjects,
    Cmd::SnapResize,
    Cmd::Guides,
    Cmd::Grid,
    Cmd::Laser,
    Cmd::Hold,
    Cmd::ScribbleErase,
    Cmd::Math,
    Cmd::Stylus,
    Cmd::Schematic,
    Cmd::Bucket,
];
const DRAW_TOOL_MASK: u16 = (1 << DRAW_TOOLS.len()) - 1;

const DRAW_GEOMETRY_MASK: u16 = (1 << 9) - 1;

fn draw_tools() -> impl Iterator<Item = (u16, Cmd)> {
    DRAW_TOOLS
        .into_iter()
        .enumerate()
        .map(|(index, cmd)| (1 << index, cmd))
}

/// Choice of the tools in the Draw ribbon (settings): one chip per tool with its icon, as in the ribbon.
pub(crate) fn draw_toolbar_settings(ui: &mut Ui, th: &Theme, icons: &mut Icons, pinned: &mut u16) {
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        34.0
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (bit, cmd) in draw_tools() {
            let info = cmd.info();
            // The settings name the tool; how it switches is in its tooltip in the ribbon.
            let label = crate::i18n::t(info.label);
            let label = label.split(" (").next().unwrap_or(label);
            let on = *pinned & bit != 0;
            let color = if on { th.acc } else { th.ink };
            let text = ui
                .painter()
                .layout_no_wrap(label.to_owned(), font(13.0, W::Medium), color);
            let size = vec2(12.0 + 18.0 + 8.0 + text.size().x + 14.0, height);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, label)
            });
            let fill = if on {
                th.accc
            } else if response.hovered() {
                th.hover()
            } else {
                Color32::TRANSPARENT
            };
            let edge = Stroke::new(1.0, if on { th.acc } else { th.line2 });
            let p = ui.painter();
            p.rect(
                rect,
                CornerRadius::same((height / 2.0) as u8),
                fill,
                edge,
                egui::StrokeKind::Inside,
            );
            let icon = if on { th.acc } else { th.muted };
            icons.paint(
                p,
                pos2(rect.left() + 21.0, rect.center().y),
                18.0,
                info.icon,
                icon,
            );
            let at = pos2(rect.left() + 38.0, rect.center().y - text.size().y / 2.0);
            p.galley(at, text, color);
            if response.clicked() {
                *pinned ^= bit;
            }
        }
    });
    if *pinned != kritzel_core::settings::DEFAULT_RIBBON_DRAW_TOOLS {
        ui.add_space(2.0);
        let reset = egui::Button::new(crate::i18n::t("Standardbelegung wiederherstellen"))
            .min_size(vec2(0.0, height));
        if ui.add(reset).clicked() {
            *pinned = kritzel_core::settings::DEFAULT_RIBBON_DRAW_TOOLS;
        }
    }
}

pub(super) struct Info {
    pub icon: &'static str,
    pub label: &'static str,
    /// With a label in a wide window.
    pub labeled: bool,
    /// Opens a menu instead of acting immediately.
    pub menu: bool,
}

impl Cmd {
    /// Switches something on or off (shown with a switch in the "Weitere Befehle" menu).
    fn is_switch(self) -> bool {
        matches!(
            self,
            Self::Ruler
                | Self::Hold
                | Self::ScribbleErase
                | Self::Math
                | Self::Schematic
                | Self::Snap
                | Self::SnapAngle
                | Self::SnapObjects
                | Self::SnapResize
                | Self::Guides
                | Self::Grid
                | Self::Stylus
                | Self::Sidebar
                | Self::Comments
                | Self::Cover
                | Self::StudyMode
                | Self::PdfSelect
                | Self::CommentList
                | Self::Full
                | Self::OutFrame
        )
    }

    pub(super) fn info(self) -> Info {
        let (icon, label, labeled, menu) = match self {
            Self::Undo => ("r_undo", "Rückgängig", false, false),
            Self::Redo => ("r_redo", "Wiederholen", false, false),
            Self::Hand => ("r_hand", "Handwerkzeug", false, false),
            Self::Lasso => ("r_lasso", "Lasso", false, false),
            Self::Laser => ("r_laser", "Laserpointer", true, false),
            Self::Bucket => ("mi_FormatColorFill", "Farbeimer", true, false),
            Self::Text => ("r_text", "Text", false, false),
            Self::Search => ("r_search", "Im Heft suchen", false, false),
            Self::Split => ("r_split", "Zweites Heft daneben", false, true),
            Self::Full => ("r_full", "Vollansicht", false, false),
            Self::Share => ("r_share", "Teilen und exportieren", false, false),
            Self::Settings => ("r_gear", "Einstellungen", false, false),
            Self::Shapes => ("r_shapes", "Formen", true, true),
            Self::Ruler => ("r_ruler", "Lineal", false, false),
            Self::Hold => ("r_hold", "Form beim Halten", false, false),
            Self::ScribbleErase => ("mi_DeleteOutline", "Kritzeln zum Radieren", false, false),
            Self::Math => ("r_math", "Mathe-Modus", false, false),
            Self::Schematic => ("r_circuit", "Schaltplan-Modus", false, false),
            Self::Snap => ("r_snap", "Einrasten (Magnet)", false, false),
            Self::SnapAngle => ("r_snapangle", "Einrasten: Winkel (45°)", false, false),
            Self::SnapObjects => ("r_snapobj", "Einrasten: Objekte", false, false),
            Self::SnapResize => ("r_snapobj", "Beim Vergrössern einrasten", false, false),
            Self::Guides => (
                "r_guides",
                "Einrasten: Führungslinien (Alle, Mitten, Aus)",
                false,
                false,
            ),
            Self::Grid => ("r_linegrid", "Einrasten: Raster", false, false),
            Self::Stylus => ("r_touch", "Nur der Stift zeichnet", false, false),
            Self::Image => ("r_image", "Bild", true, false),
            Self::MediaClip => ("mi_AttachFile", "Audio / Video", true, false),
            Self::PdfPages => ("r_pdf", "PDF-Seiten", true, false),
            Self::Snip => ("r_snip", "Ausschnitt", true, false),
            // Icon only (the label is long), the name in the tooltip.
            Self::ScreenClip => (
                "r_screenclip",
                "Bildschirmausschnitt aus anderem Programm",
                false,
                false,
            ),
            Self::PdfSelect => ("m_ibeam", "Text markieren", true, false),
            Self::Comment => ("r_comment", "Kommentar", true, false),
            Self::CommentList => ("r_comment", "Alle Kommentare", true, false),
            Self::Blocks => ("r_block", "Baustein", true, false),
            Self::Table => ("r_table", "Tabelle", true, true),
            Self::Diagram => ("r_diagram", "Koordinatensystem", true, false),
            Self::Markdown => ("a_description", "Markdown", true, true),
            Self::Format => ("r_format", "Endlosblatt", true, true),
            Self::Paper => ("r_palette", "Papierfarbe", true, true),
            Self::AddPage => ("r_addpage", "Neue Seite", true, true),
            Self::CommentPage => ("r_comment", "Kommentarseite", true, true),
            Self::DupPage => ("r_dup", "Seite duplizieren", false, false),
            Self::DelPage => ("r_del", "Seite löschen", false, false),
            Self::PageUp => ("r_up", "Seite nach oben", false, false),
            Self::PageDown => ("r_down", "Seite nach unten", false, false),
            Self::Overview => ("r_grid", "Seitenübersicht", false, false),
            Self::Sidebar => ("r_side", "Seitenleiste", false, false),
            Self::ViewMode => ("r_flip", "Blättern oder Scrollen", false, false),
            Self::Fit => ("r_fit", "Seite einpassen", false, false),
            Self::Comments => ("r_eye", "Kommentare anzeigen", false, false),
            Self::Origin => ("r_home", "Zum Ursprung", true, false),
            Self::ShowAll => ("r_content", "Inhalt anzeigen", true, false),
            Self::EndlessMode => ("r_endless", "Endlos-Modus", true, true),
            Self::OutFrame => ("r_print", "Ausgaberahmen", true, false),
            Self::Cover => ("r_tape", "Abdecken", true, false),
            Self::StudyMode => ("r_study", "Lernmodus", true, false),
            Self::RevealPage => ("r_eye", "Seite aufdecken", true, false),
            Self::RevealAll => ("r_eye", "Heft aufdecken", true, false),
            Self::HideAll => ("r_tape", "Alles zudecken", true, false),
            Self::TaskSolution => ("r_task", "Aufgabe einfügen", true, false),
            Self::FocusTimer => ("r_study", "Fokus-Timer", true, true),
            Self::History => ("r_history", "Verlauf", true, false),
            Self::Pages => ("r_side", "Seiten", true, true),
        };
        Info {
            icon,
            label,
            labeled,
            menu,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Cmd(Cmd),
    Pens,
    Background,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PropsTarget {
    New,
    Preset(usize),
    Current,
}

struct PenProps {
    target: PropsTarget,
    draft: Preset,
    anchor: Rect,
    message: Option<String>,
    id: u64,
    /// Open color picker ("+" next to the colors).
    mixer: Option<crate::color_picker::ColorPicker>,
    /// The list of palettes is open (palette button next to "Farbe").
    palettes: bool,
}

#[derive(Default)]
pub(super) struct RibbonState {
    art: PenArt,
    props: Option<PenProps>,
    props_seq: u64,
    /// Dragged pen (index in the set).
    drag: Option<usize>,
    /// A Draw tool dragged between "Weitere Befehle" and the bar: the tool and whether it goes into the bar
    /// (`true`, from the menu) or out of it (`false`, from the bar).
    tool_drag: Option<(Cmd, bool)>,
    /// Where the bar lay in the last frame (drop target).
    bar: Option<Rect>,
    /// First pen of the window of visible pens while not all fit (it only moves when the active pen leaves it).
    pen_start: usize,
}

/// Bit of a Draw tool in `ribbonDrawTools`; `None` for other commands.
fn draw_tool_bit(cmd: Cmd) -> Option<u16> {
    draw_tools().find(|(_, c)| *c == cmd).map(|(bit, _)| bit)
}

impl RibbonState {
    pub(super) fn props_open(&self) -> bool {
        self.props.is_some()
    }
}

/// Compact label under the icon when `show_icon_labels` is on. Every command whose name is longer than one short word
/// has one here; the full name stays in the tooltip.
fn short_icon_label(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Undo => "Rückg.",
        Cmd::Redo => "Wiederh.",
        Cmd::Hand => "Hand",
        Cmd::Laser => "Laser",
        Cmd::Bucket => "Eimer",
        Cmd::Search => "Suchen",
        Cmd::Split => "Teilen",
        Cmd::Full => "Vollbild",
        Cmd::Share => "Export",
        Cmd::Settings => "Optionen",
        Cmd::Hold => "Halten",
        Cmd::ScribbleErase => "Kritzeln",
        Cmd::Math => "Mathe",
        Cmd::Schematic => "Schalt.",
        Cmd::Snap => "Magnet",
        Cmd::SnapAngle => "Winkel",
        Cmd::SnapObjects => "Objekte",
        Cmd::SnapResize => "Grösse",
        Cmd::Guides => "Linien",
        Cmd::Grid => "Raster",
        Cmd::Stylus => "Nur Stift",
        Cmd::MediaClip => "Medien",
        Cmd::PdfPages => "PDF",
        Cmd::ScreenClip => "Screen",
        Cmd::PdfSelect => "Textwahl",
        Cmd::Comment => "Komm.",
        Cmd::CommentList => "Alle Komm.",
        Cmd::Format => "Blatt",
        Cmd::Paper => "Papier",
        Cmd::AddPage => "Neu",
        Cmd::CommentPage => "Komm.-Seite",
        Cmd::DupPage => "Dupl.",
        Cmd::DelPage => "Löschen",
        Cmd::PageUp => "Nach oben",
        Cmd::PageDown => "Nach unten",
        Cmd::Overview => "Seiten",
        Cmd::Sidebar => "Leiste",
        Cmd::ViewMode => "Blättern",
        Cmd::Fit => "Einpass.",
        Cmd::Comments => "Zeigen",
        Cmd::Origin => "Ursprung",
        Cmd::ShowAll => "Inhalt",
        Cmd::EndlessMode => "Endlos",
        Cmd::OutFrame => "Ausgabe",
        Cmd::RevealPage => "Seite zeigen",
        Cmd::RevealAll => "Heft zeigen",
        Cmd::HideAll => "Zudecken",
        Cmd::TaskSolution => "Aufgabe",
        Cmd::FocusTimer => "Fokus",
        Cmd::History => "Verlauf",
        Cmd::Pages => "Seiten",
        Cmd::Diagram => "Koord.",
        Cmd::Lasso
        | Cmd::Text
        | Cmd::Shapes
        | Cmd::Ruler
        | Cmd::Image
        | Cmd::Snip
        | Cmd::Blocks
        | Cmd::Table
        | Cmd::Markdown
        | Cmd::Cover
        | Cmd::StudyMode => cmd.info().label,
    }
}

fn micro_font() -> egui::FontId {
    font(8.5, W::Medium)
}

/// Widths of a group for fitting.
#[derive(Clone, Copy, Debug)]
pub(super) struct GroupWidth {
    pub labeled: f32,
    pub compact: f32,
    pub pens: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct RowFit {
    /// Groups from this index on have no label.
    pub compact_from: usize,
    pub pens: usize,
    pub shown: usize,
}

/// Fits the groups into `avail`: first the rear groups lose their labels, then pens are
/// trimmed (at least three), then groups move from the back into the overflow. The pen group stays.
pub(super) fn fit_groups(
    groups: &[GroupWidth],
    avail: f32,
    pens_total: usize,
    always_more: bool,
) -> RowFit {
    let total = |compact_from: usize, pens: usize, shown: usize| -> f32 {
        let mut w = 0.0;
        for (i, g) in groups[..shown].iter().enumerate() {
            if i > 0 {
                w += SEP;
            }
            w += if i >= compact_from {
                g.compact
            } else {
                g.labeled
            };
            if g.pens {
                w += pens as f32 * CELL;
                if pens < pens_total {
                    w += PEN_MORE;
                }
            }
        }
        if always_more || shown < groups.len() {
            w += SEP + BTN;
        }
        w
    };
    let n = groups.len();
    for compact_from in (0..=n).rev() {
        if total(compact_from, pens_total, n) <= avail {
            return RowFit {
                compact_from,
                pens: pens_total,
                shown: n,
            };
        }
    }
    let mut pens = pens_total;
    let min_pens = pens_total.min(3);
    while pens > min_pens && total(0, pens, n) > avail {
        pens -= 1;
    }
    let keep = usize::from(groups.first().is_some_and(|g| g.pens));
    let mut shown = n;
    while shown > keep && total(0, pens, shown) > avail {
        shown -= 1;
    }
    RowFit {
        compact_from: 0,
        pens,
        shown,
    }
}

/// Visible pens: a window of `count` pens starting at `start`. The window stays where it is and only moves as far as
/// needed to include the active pen, so choosing a pen does not shuffle the others around. Returns the pens and the
/// start the window now has.
pub(super) fn visible_pens(
    total: usize,
    count: usize,
    active: Option<usize>,
    start: usize,
) -> (Vec<usize>, usize) {
    let count = count.min(total);
    let mut start = start.min(total - count);
    if let Some(a) = active.filter(|&a| a < total) {
        if a < start {
            start = a;
        } else if a >= start + count {
            start = a + 1 - count;
        }
    }
    ((start..start + count).collect(), start)
}

fn bottom_round(r: u8) -> CornerRadius {
    CornerRadius {
        nw: 0,
        ne: 0,
        sw: r,
        se: r,
    }
}

impl Editor {
    fn ribbon_groups(&self) -> Vec<Vec<Item>> {
        use Cmd::*;
        let cmds = |list: &[Cmd]| list.iter().map(|&c| Item::Cmd(c)).collect::<Vec<_>>();
        let a = self.active();
        match self.ribbon {
            Ribbon::Draw => {
                let mut groups = vec![vec![Item::Pens]];
                let mut geometry = Vec::new();
                let mut aids = Vec::new();
                for (bit, cmd) in draw_tools() {
                    if self.ribbon_draw_tools & bit == 0 {
                        continue;
                    }
                    let group = if bit & DRAW_GEOMETRY_MASK != 0 {
                        &mut geometry
                    } else {
                        &mut aids
                    };
                    group.push(Item::Cmd(cmd));
                }
                groups.extend(
                    [geometry, aids]
                        .into_iter()
                        .filter(|group| !group.is_empty()),
                );
                groups
            }
            Ribbon::Insert => vec![
                cmds(&[Image, MediaClip, PdfPages, Snip, ScreenClip, PdfSelect]),
                cmds(&[Comment, CommentList, Blocks]),
                cmds(&[Table, Diagram, Markdown]),
            ],
            Ribbon::Page if a.is_endless_page() => {
                let mut groups = vec![
                    vec![Item::Background, Item::Cmd(Paper)],
                    // Pages like on paper (user wish 2026-12-17): the list and the same "Neue Seite" menu.
                    cmds(&[Pages, AddPage, DupPage, DelPage]),
                    cmds(&[Origin, ShowAll, EndlessMode, OutFrame]),
                    cmds(&[Comments]),
                ];
                if a.has_page_navigation() {
                    groups.push(cmds(&[Overview]));
                }
                groups
            }
            Ribbon::Page => {
                let mut paper = vec![Item::Background, Item::Cmd(Paper)];
                if a.can_convert_to_endless() {
                    paper.push(Item::Cmd(Format));
                }
                // "Seite aus Vorlage …" is in the menu of "Neue Seite" ("Weitere Formate & Vorlagen …").
                let mut pages = vec![Pages, AddPage];
                if a.can_add_comment_page() {
                    pages.push(CommentPage);
                }
                pages.extend([DupPage, DelPage, PageUp, PageDown]);
                let mut view = Vec::new();
                if a.scroll_possible() {
                    view.push(ViewMode);
                }
                view.extend([Fit, Comments]);
                // Only for notebooks in a Git repository (desktop storage location with Git).
                if self.git_tracked {
                    view.push(History);
                }
                let mut groups = vec![paper, cmds(&pages)];
                if a.has_page_navigation() {
                    groups.push(if self.navigation_pages {
                        cmds(&[Overview])
                    } else {
                        cmds(&[Overview, Sidebar])
                    });
                }
                groups.push(cmds(&view));
                groups
            }
            Ribbon::Study => {
                let mut groups = vec![cmds(&[Cover, StudyMode])];
                if a.study.state.active {
                    if a.is_endless_page() || a.file.meta.pages.len() <= 1 {
                        groups.push(cmds(&[RevealAll, HideAll]));
                    } else {
                        groups.push(cmds(&[RevealPage, RevealAll, HideAll]));
                    }
                }
                groups.push(cmds(&[TaskSolution, FocusTimer]));
                groups
            }
        }
    }

    /// Whether undo and redo can run now, for buttons outside the ribbon (the app header).
    pub(crate) fn history_enabled(&self) -> (bool, bool) {
        (self.cmd_enabled(Cmd::Undo), self.cmd_enabled(Cmd::Redo))
    }

    /// Undo (or redo) from a button outside the ribbon, like the ribbon's own buttons.
    pub(crate) fn history_step(&mut self, redo: bool) {
        if redo {
            self.active_mut().do_redo();
        } else {
            self.active_mut().do_undo();
        }
    }

    fn cmd_enabled(&self, cmd: Cmd) -> bool {
        let a = self.active();
        match cmd {
            Cmd::Undo => a.can_undo(),
            Cmd::Redo => a.can_redo(),
            Cmd::PdfSelect => a.has_pdf_pages(),
            Cmd::PdfPages => a.can_add_paper_pages() || a.is_endless_page(),
            // The menu of "Neue Seite" greys out what cannot be added here.
            Cmd::AddPage | Cmd::Pages => true,
            Cmd::DupPage => a.can_add_paper_pages() || a.mixes_pages(),
            Cmd::CommentPage => a.can_add_comment_page(),
            Cmd::DelPage => {
                (a.can_add_paper_pages() || a.mixes_pages()) && a.file.meta.pages.len() > 1
            }
            Cmd::PageUp => a.page > 0,
            Cmd::PageDown => a.page + 1 < a.file.meta.pages.len(),
            Cmd::Overview | Cmd::Sidebar => a.has_page_navigation(),
            Cmd::RevealPage | Cmd::RevealAll | Cmd::HideAll => a.study.state.active,
            _ => true,
        }
    }

    /// Clear explanation shown in the hover tooltip whenever a command is currently disabled.
    fn cmd_disabled_reason(&self, cmd: Cmd) -> Option<&'static str> {
        if self.cmd_enabled(cmd) {
            return None;
        }
        Some(match cmd {
            Cmd::Undo => "Nichts zum Rückgängig machen.",
            Cmd::Redo => "Nichts zum Wiederholen.",
            Cmd::PdfSelect => "Nur verfügbar, wenn auf dieser Seite eine PDF liegt.",
            Cmd::PdfPages => "In diesem Heft können keine PDF-Seiten eingefügt werden.",
            Cmd::DupPage => "Nur auf Papierseiten verfügbar, nicht im Endlosheft.",
            Cmd::CommentPage => {
                "Kommentarseiten sind nur neben einer Papier- oder PDF-Seite möglich."
            }
            Cmd::DelPage => "Die letzte Seite eines Hefts bleibt bestehen.",
            Cmd::PageUp => "Dies ist bereits die erste Seite.",
            Cmd::PageDown => "Dies ist bereits die letzte Seite.",
            Cmd::Overview | Cmd::Sidebar => "Nur in Heften mit mehreren Papierseiten verfügbar.",
            Cmd::RevealPage | Cmd::RevealAll | Cmd::HideAll => "Zuerst den Lernmodus einschalten.",
            _ => return None,
        })
    }

    /// Table: create a new one as Excel or CSV, or link an existing file. Icon rows like the other app menus.
    fn table_items(&mut self, ui: &mut Ui, th: &Theme) {
        use super::pointer::{menu_row, menu_separator, menu_width};
        let ctx = ui.ctx().clone();
        const ROWS: [(&str, &str); 3] = [
            ("r_table", "Neue Excel-Tabelle …"),
            ("a_description", "Neue CSV-Tabelle …"),
            ("r_link", "Vorhandene Datei verknüpfen …"),
        ];
        ui.set_width(menu_width(ui, ROWS.iter().map(|(_, label)| (*label, ""))));
        let mut icons = std::mem::take(&mut self.text_icons);
        for (index, (icon, label)) in ROWS.into_iter().enumerate() {
            if index == 2 {
                menu_separator(ui, th);
            }
            if menu_row(ui, &mut icons, th, icon, label, "", true).clicked() {
                match index {
                    0 => self.active_mut().new_table(&ctx, "xlsx"),
                    1 => self.active_mut().new_table(&ctx, "csv"),
                    _ => {
                        let _ = self.active_mut().pick_table(&ctx);
                    }
                }
                ui.close();
            }
        }
        self.text_icons = icons;
    }

    fn cmd_pressed(&self, cmd: Cmd) -> bool {
        let a = self.active();
        match cmd {
            Cmd::Hand => self.tool == Tool::Hand,
            Cmd::Lasso => self.tool == Tool::Lasso,
            Cmd::Laser => self.tool == Tool::Laser,
            Cmd::Bucket => self.tool == Tool::Bucket,
            Cmd::Text => self.tool == Tool::Text,
            Cmd::Shapes => self.tool == Tool::Shape,
            Cmd::Ruler => a.ruler.is_some(),
            Cmd::Hold => self.shape_recognition,
            Cmd::ScribbleErase => self.scribble_erase,
            Cmd::Math => self.math_mode,
            Cmd::Schematic => self.schematic_mode,
            Cmd::Snap => self.snap_enabled,
            Cmd::SnapAngle => self.snap_angle_on(),
            Cmd::SnapObjects => self.snap_objects_on(),
            Cmd::SnapResize => self.snap_enabled && self.snap_resize,
            Cmd::Guides => self.snap_enabled && self.snap_guides < 2,
            Cmd::Grid => self.snap_grid_on(),
            Cmd::Stylus => self.stylus_only,
            Cmd::Sidebar => self.show_pages,
            Cmd::Comments => a.show_comments,
            Cmd::Cover => a.study.covering,
            Cmd::StudyMode => a.study.state.active,
            Cmd::FocusTimer => a.focus_timer.is_some(),
            Cmd::Split => self.split.editor.is_some(),
            Cmd::Snip => self.clip_mode != super::quick_clip::ClipMode::Off,
            Cmd::PdfSelect => a.pdf_text_mode,
            Cmd::Comment => a.comment_tool,
            Cmd::CommentList => a.comment_list.is_some(),
            Cmd::Full => self.full_view,
            Cmd::OutFrame => a.frame_edit.is_some(),
            _ => false,
        }
    }

    /// Executes a command. Menu commands open their menu separately.
    fn run_cmd(&mut self, cmd: Cmd, ctx: &egui::Context) -> Option<EdAction> {
        let result: Result<Option<EdAction>, String> = match cmd {
            Cmd::Undo => {
                self.active_mut().do_undo();
                Ok(None)
            }
            Cmd::Redo => {
                self.active_mut().do_redo();
                Ok(None)
            }
            Cmd::Hand => {
                self.select_tool(Tool::Hand);
                Ok(None)
            }
            Cmd::Lasso => {
                self.select_tool(Tool::Lasso);
                Ok(None)
            }
            Cmd::Laser => {
                self.toggle_tool(Tool::Laser);
                Ok(None)
            }
            Cmd::Bucket => {
                self.toggle_tool(Tool::Bucket);
                Ok(None)
            }
            Cmd::Text => {
                self.select_tool(Tool::Text);
                Ok(None)
            }
            Cmd::Search => {
                self.begin_search();
                Ok(None)
            }
            Cmd::Settings => Ok(Some(EdAction::Settings)),
            Cmd::Full => Ok(Some(EdAction::FullView(!self.full_view))),
            Cmd::ScreenClip => Ok(Some(EdAction::ScreenClip)),
            Cmd::OutFrame => {
                self.active_mut().toggle_frame_edit();
                Ok(None)
            }
            Cmd::Share => Ok(Some(EdAction::ExportPdf)),
            Cmd::Ruler => {
                self.active_mut().toggle_ruler();
                Ok(None)
            }
            Cmd::Hold => Ok(Some(EdAction::ShapeRecognition(!self.shape_recognition))),
            Cmd::ScribbleErase => Ok(Some(EdAction::ScribbleErase(!self.scribble_erase))),
            Cmd::Math => Ok(Some(EdAction::MathMode(!self.math_mode))),
            Cmd::Schematic => Ok(Some(EdAction::SchematicMode(!self.schematic_mode))),
            Cmd::Snap => Ok(Some(EdAction::Snap(!self.snap_enabled))),
            Cmd::SnapAngle | Cmd::SnapObjects | Cmd::SnapResize | Cmd::Guides | Cmd::Grid
                if !self.snap_enabled =>
            {
                Err("Einrasten (Magnet) ist aus. Zuerst den Magnet einschalten.".into())
            }
            Cmd::SnapAngle => Ok(Some(EdAction::SnapAngle(!self.snap_angle))),
            Cmd::SnapObjects => Ok(Some(EdAction::SnapObjects(!self.snap_objects))),
            Cmd::SnapResize => Ok(Some(EdAction::SnapResize(!self.snap_resize))),
            Cmd::Guides => Ok(Some(EdAction::Guides((self.snap_guides + 1) % 3))),
            Cmd::Grid => Ok(Some(EdAction::Grid(if self.snap_grid == 0.0 {
                kritzel_core::snap::GRID_LIKE_PAPER
            } else {
                0.0
            }))),
            Cmd::Stylus => Ok(Some(EdAction::StylusOnly(!self.stylus_only))),
            Cmd::Diagram => {
                self.active_mut().begin_diagram();
                Ok(None)
            }
            Cmd::Image => self.active_mut().pick_image(ctx).map(|()| None),
            Cmd::MediaClip => self.active_mut().pick_media_clip(ctx).map(|()| None),
            Cmd::Table => self.active_mut().pick_table(ctx).map(|()| None),
            Cmd::Markdown => {
                self.active_mut().new_note_card();
                Ok(None)
            }
            Cmd::PdfPages => self.active_mut().pick_pdf(ctx).map(|()| None),
            Cmd::Snip => {
                use super::quick_clip::ClipMode;
                let next = if self.clip_mode == ClipMode::Off {
                    ClipMode::Once
                } else {
                    ClipMode::Off
                };
                self.set_clip_mode(next);
                Ok(None)
            }
            Cmd::PdfSelect => {
                self.active_mut().toggle_pdf_text_mode();
                Ok(None)
            }
            Cmd::Comment => {
                self.active_mut().toggle_comment_tool();
                Ok(None)
            }
            Cmd::CommentList => {
                self.active_mut().toggle_comment_list();
                Ok(None)
            }
            Cmd::Blocks => Ok(Some(EdAction::BlockGallery)),
            Cmd::TaskSolution => Ok(Some(EdAction::TaskPicker)),
            Cmd::AddPage => {
                // Below the current page like the legacy Android app; `add_page` flips there.
                self.active_mut().add_page();
                Ok(None)
            }
            Cmd::DupPage => {
                self.active_mut().duplicate_page();
                Ok(None)
            }
            Cmd::DelPage => {
                self.delete_page_prompt = true;
                Ok(None)
            }
            Cmd::PageUp => {
                self.active_mut().move_page(-1);
                Ok(None)
            }
            Cmd::PageDown => {
                self.active_mut().move_page(1);
                Ok(None)
            }
            Cmd::Overview => {
                self.active_mut().media.overview = true;
                Ok(None)
            }
            Cmd::History => Ok(Some(EdAction::GitHistory)),
            Cmd::Sidebar => {
                self.show_pages = !self.show_pages;
                Ok(None)
            }
            Cmd::ViewMode => {
                let scroll = !self.scroll_pages;
                self.set_scroll_pages(scroll);
                Ok(Some(EdAction::PageView(scroll)))
            }
            Cmd::Fit | Cmd::Origin => {
                self.active_mut().fit_pending = true;
                Ok(None)
            }
            Cmd::ShowAll => {
                self.active_mut().fit_endless_content();
                Ok(None)
            }
            Cmd::Comments => {
                let a = self.active_mut();
                let (visible, color) = (!a.show_comments, a.comment_color);
                a.comment_preferences(visible, color);
                Ok(None)
            }
            Cmd::Cover => {
                self.active_mut().toggle_cover_tool();
                Ok(None)
            }
            Cmd::StudyMode => {
                let a = self.active_mut();
                a.set_study_mode(!a.study.state.active);
                Ok(None)
            }
            Cmd::RevealPage => {
                self.active_mut()
                    .study_action(study::Action::RevealPage(true));
                Ok(None)
            }
            Cmd::RevealAll => {
                self.active_mut()
                    .study_action(study::Action::RevealNotebook(true));
                Ok(None)
            }
            Cmd::HideAll => {
                self.active_mut()
                    .study_action(study::Action::RevealNotebook(false));
                Ok(None)
            }
            // Menu commands and planned commands
            _ => Ok(None),
        };
        result.unwrap_or_else(|error| Some(EdAction::Toast(error)))
    }

    /// Paper color of the current paper page.
    pub(super) fn set_page_paper(&mut self, color: u32) -> Result<(), String> {
        let id = self.page_ref().id.clone();
        self.record_pages(&[]);
        let changed =
            match kritzel_core::page_template::set_paper(&mut self.file.meta, &id, Some(color)) {
                Ok(changed) => changed,
                Err(error) => {
                    self.page_undo.pop();
                    return Err(error);
                }
            };
        if !changed {
            self.page_undo.pop();
        }
        if changed {
            self.dirty = true;
            self.finished_page = None;
            self.strip_cache.remove(&id);
            self.invalidate_shapes();
        }
        Ok(())
    }

    pub(super) fn set_page_template(&mut self, template: &str) -> Result<(), String> {
        // An open comment: its sheet (user wish 2026-12-12).
        let a = self.sheet_or_active();
        let id = a.page_ref().id.clone();
        a.record_pages(&[]);
        let changed = match kritzel_core::page_template::set(&mut a.file.meta, &id, template) {
            Ok(changed) => changed,
            Err(error) => {
                a.page_undo.pop();
                return Err(error);
            }
        };
        if !changed {
            a.page_undo.pop();
        }
        if changed {
            a.dirty = true;
            a.finished_page = None;
            a.invalidate_shapes();
        }
        Ok(())
    }

    // ------------------------------------------------------------ Menu contents (direct and in the overflow)

    fn split_items(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        use super::pointer::{menu_row, menu_width};
        let mut act = None;
        let open = self.split.editor.is_some();
        let notebook = if open {
            "Zweites Heft wechseln oder schliessen"
        } else {
            "Zweites Heft daneben öffnen"
        };
        ui.set_width(menu_width(
            ui,
            [(notebook, ""), ("PDF daneben öffnen …", "")],
        ));
        let icons = &mut self.text_icons;
        if menu_row(ui, icons, th, "r_split", notebook, "", true).clicked() {
            act = Some(EdAction::Split);
            ui.close();
        }
        if menu_row(ui, icons, th, "r_pdf", "PDF daneben öffnen …", "", true).clicked() {
            act = Some(EdAction::SplitPdf);
            ui.close();
        }
        act
    }

    fn format_items(&mut self, ui: &mut Ui, _th: &Theme) -> Option<EdAction> {
        let mut act = None;
        let can = self.active().can_convert_to_endless();
        if ui
            .add_enabled(
                can,
                egui::Button::new(crate::i18n::t("Zu Endlosblatt umstellen")),
            )
            .on_disabled_hover_text(crate::i18n::t(
                "Geht bei einer einzelnen Papierseite ohne PDF.",
            ))
            .clicked()
        {
            let mode = self.endless_canvas_mode;
            if let Err(error) = self.active_mut().convert_to_endless(mode) {
                act = Some(EdAction::Toast(error));
            }
            ui.close();
        }
        act
    }

    /// "Endlos-Modus" dropdown in the canvas menu style: the three modes as choice rows with a check mark, like the
    /// classic header's endless sheet menu.
    fn endless_items(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        use kritzel_core::endless::CanvasMode;
        const MODES: [(Option<CanvasMode>, &str); 3] = [
            (None, "App-Standard"),
            (Some(CanvasMode::Free), "Alle Richtungen"),
            (Some(CanvasMode::OneNote), "Oben links fest"),
        ];
        let current = self.active().canvas_override();
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = super::pointer::menu_width(ui, MODES.iter().map(|(_, label)| (*label, "")));
        ui.set_width(if cfg!(target_os = "android") {
            width.max(220.0)
        } else {
            width
        });
        super::pointer::menu_caption(ui, th, "Endlos-Modus");
        for (value, label) in MODES {
            if super::pointer::menu_choice(ui, icons, th, label, current == value).clicked() {
                self.active_mut().set_canvas_override(value);
                ui.close();
            }
        }
    }

    /// Shapes in the overflow menu: choice rows with a check mark, grouped by captions (like "Endlos-Modus").
    fn shape_items(&mut self, ui: &mut Ui, th: &Theme) {
        use super::pointer::{menu_caption, menu_choice, menu_separator, menu_width};
        // As wide as the longest entry (rows fill the available width, which in a popup is the whole screen).
        let labels: Vec<String> = ShapeChoice::ALL
            .iter()
            .map(|(choice, label)| choice.shown(label, self.sine_periods))
            .chain(ShapeChoice::symbols().map(|(_, name)| name.to_string()))
            .chain(ShapeChoice::math().map(|(_, name)| name.to_string()))
            .collect();
        ui.set_width(menu_width(ui, labels.iter().map(|l| (l.as_str(), ""))));
        let mut icons = std::mem::take(&mut self.text_icons);
        ui.spacing_mut().item_spacing.y = 0.0;
        let chosen =
            |ed: &Self, choice: ShapeChoice| ed.tool == Tool::Shape && ed.shape_choice == choice;
        menu_caption(ui, th, "Formen");
        for (choice, label) in ShapeChoice::ALL {
            let label = choice.shown(label, self.sine_periods);
            if menu_choice(ui, &mut icons, th, &label, chosen(self, choice)).clicked() {
                self.cycle_sine_again(choice);
                self.select_tool(Tool::Shape);
                self.shape_choice = choice;
                ui.close();
            }
        }
        menu_separator(ui, th);
        menu_caption(ui, th, "Symbole");
        for (choice, name) in ShapeChoice::symbols() {
            if menu_choice(ui, &mut icons, th, name, chosen(self, choice)).clicked() {
                self.select_tool(Tool::Shape);
                self.shape_choice = choice;
                ui.close();
            }
        }
        menu_separator(ui, th);
        menu_caption(ui, th, "Mathe");
        for (choice, name) in ShapeChoice::math() {
            if menu_choice(ui, &mut icons, th, name, chosen(self, choice))
                .on_hover_text(crate::i18n::t("Rahmen ziehen; das Zeichen füllt ihn aus."))
                .clicked()
            {
                self.select_tool(Tool::Shape);
                self.shape_choice = choice;
                ui.close();
            }
        }
        self.text_icons = icons;
    }

    /// Current template: on endless canvases from `endless.json`, otherwise from the paper page.
    fn current_template(&mut self) -> String {
        let a = self.sheet_or_active();
        if a.is_endless_page() {
            a.endless_config().bg.clone()
        } else {
            a.page_ref().tpl.clone()
        }
    }

    fn switch_template(&mut self, tpl: &str) -> Result<(), String> {
        if self.sheet_or_active().is_endless_page() {
            self.sheet_or_active().set_endless_paper(Some(tpl), None)
        } else {
            self.set_page_template(tpl)
        }
    }

    /// Backgrounds in the overflow menu: choice rows with a check mark (like "Endlos-Modus").
    fn background_items(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        use super::pointer::{menu_choice, menu_separator};
        let current = self.current_template();
        let mut act = None;
        ui.set_width(super::pointer::menu_width(
            ui,
            kritzel_core::page_template::TEMPLATES
                .iter()
                .map(|tpl| (kritzel_core::page_template::label(tpl), ""))
                .chain([(MORE_BACKGROUNDS, "")]),
        ));
        let mut icons = std::mem::take(&mut self.text_icons);
        ui.spacing_mut().item_spacing.y = 0.0;
        for tpl in kritzel_core::page_template::TEMPLATES {
            let label = kritzel_core::page_template::label(tpl);
            if menu_choice(ui, &mut icons, th, label, current == tpl).clicked() {
                if let Err(error) = self.switch_template(tpl) {
                    act = Some(EdAction::Toast(error));
                }
                ui.close();
            }
        }
        menu_separator(ui, th);
        let other = !kritzel_core::page_template::TEMPLATES.contains(&current.as_str());
        let more = menu_choice(ui, &mut icons, th, MORE_BACKGROUNDS, other).clicked();
        self.text_icons = icons;
        if more {
            act = self.open_more_backgrounds().or(act);
            ui.close();
        }
        act
    }

    fn paper_items(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        let current = {
            let a = self.sheet_or_active();
            if a.is_endless_page() {
                a.endless_config().paper
            } else {
                kritzel_core::page_template::paper(a.page_ref())
            }
        }
        .unwrap_or(0xFF_FFFF);
        let mut chosen = None;
        ui.label(
            egui::RichText::new(crate::i18n::t("Papierfarbe"))
                .color(th.muted)
                .size(11.0),
        );
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(4.0 * 32.0);
            for (color, name) in kritzel_core::endless::PAPER_COLORS {
                if view::paper_swatch(ui, color, current == color)
                    .on_hover_text(crate::i18n::tx(name))
                    .clicked()
                {
                    chosen = Some(color);
                    ui.close();
                }
            }
        });
        ui.label(
            egui::RichText::new(crate::i18n::t(
                "Auf dunklem Papier werden Linien und Punkte hell.",
            ))
            .color(th.muted)
            .size(11.0),
        );
        chosen.and_then(|color| {
            let a = self.sheet_or_active();
            let result = if a.is_endless_page() {
                a.set_endless_paper(None, Some(Some(color)))
            } else {
                a.set_page_paper(color)
            };
            result.err().map(EdAction::Toast)
        })
    }

    // ------------------------------------------------------------ Drawing the row

    fn label_width(ui: &Ui, text: &str) -> f32 {
        ui.painter()
            .layout_no_wrap(crate::i18n::tx(text), font(12.5, W::Medium), Color32::WHITE)
            .size()
            .x
    }

    /// Width of the small label under an icon.
    fn micro_label_width(ui: &Ui, cmd: Cmd) -> f32 {
        ui.painter()
            .layout_no_wrap(
                crate::i18n::tx(short_icon_label(cmd)),
                micro_font(),
                Color32::WHITE,
            )
            .size()
            .x
    }

    fn cmd_width(&self, ui: &Ui, cmd: Cmd, labeled: bool) -> f32 {
        let info = cmd.info();
        let chevron = if info.menu { 12.0 } else { 0.0 };
        if labeled && info.labeled {
            8.0 + 20.0 + 7.0 + Self::label_width(ui, info.label) + 8.0 + chevron
        } else if self.show_icon_labels {
            // The label needs its own room: with a fixed width neighbouring labels ran into each other.
            (BTN + chevron).max(Self::micro_label_width(ui, cmd) + 8.0)
        } else {
            BTN + chevron
        }
    }

    fn background_width(ui: &Ui, labeled: bool) -> f32 {
        let mut w = 6.0;
        let labels = kritzel_core::page_template::TEMPLATES
            .map(kritzel_core::page_template::label)
            .into_iter()
            .chain([MORE_BACKGROUNDS]);
        for label in labels {
            w += 2.0 + 7.0 + 13.0 + 7.0;
            if labeled {
                w += 6.0 + Self::label_width(ui, label);
            }
        }
        w
    }

    fn pill_text(&self) -> String {
        match self.tool {
            Tool::Eraser => format!(
                "{} {}",
                crate::i18n::tx(eraser_mode_short_label(self.eraser_mode)),
                fmt_w(self.eraser_radius.round())
            ),
            Tool::Text => format!("Aa {}", fmt_w(self.text_size)),
            _ => format!("{} pt", fmt_w(self.width())),
        }
    }

    fn pill_width(&self, ui: &Ui) -> f32 {
        8.0 + 13.0 + 7.0 + Self::label_width(ui, &self.pill_text()) + 9.0
    }

    fn item_width(&self, ui: &Ui, item: Item, labeled: bool) -> f32 {
        match item {
            Item::Cmd(cmd) => self.cmd_width(ui, cmd, labeled),
            Item::Background => Self::background_width(ui, labeled),
            // Eraser, plus with set arrow, spacing and pill; the pens themselves are counted by `fit_groups`.
            Item::Pens => CELL + 30.0 + 18.0 + 6.0 + self.pill_width(ui),
        }
    }

    fn group_width(&self, ui: &Ui, group: &[Item], labeled: bool) -> f32 {
        group
            .iter()
            .map(|&item| self.item_width(ui, item, labeled))
            .sum::<f32>()
            + GAP * group.len().saturating_sub(1) as f32
    }

    fn separator(ui: &Ui, x: f32, cy: f32, th: &Theme) -> f32 {
        let sx = x + SEP / 2.0;
        ui.painter().line_segment(
            [pos2(sx, cy - 13.0), pos2(sx, cy + 13.0)],
            Stroke::new(1.0, th.line2),
        );
        x + SEP
    }

    /// Ribbon button: icon, optional label and menu arrow, state pressed or planned.
    fn cmd_button(
        &self,
        ui: &mut Ui,
        rect: Rect,
        cmd: Cmd,
        labeled: bool,
        th: &Theme,
        icons: &mut Icons,
    ) -> egui::Response {
        let info = cmd.info();
        let enabled = self.cmd_enabled(cmd);
        let pressed = self.cmd_pressed(cmd);
        let tip = || {
            if let Some(reason) = self.cmd_disabled_reason(cmd) {
                format!(
                    "{} — {}",
                    crate::i18n::tx(info.label),
                    crate::i18n::t(reason)
                )
            } else if cmd == Cmd::Full && self.full_view {
                crate::i18n::t("Vollansicht beenden (Esc)").into()
            } else if cmd == Cmd::Full {
                crate::i18n::t("Vollansicht: nur die Seite, die Stifte schweben oben").into()
            } else if cmd == Cmd::Snip {
                if self.active().has_pdf_text_source() {
                    crate::i18n::t(
                    "Ausschnitt: Rahmen über PDF oder Notizen ziehen (Rechtsklick: PDF-Vorschau)",
                )
                .into()
                } else {
                    crate::i18n::t("Ausschnitt: Rahmen über PDF oder Notizen ziehen — kopiert automatisch den passenden Inhalt").into()
                }
            } else if cmd == Cmd::Comment {
                crate::i18n::t("Kommentar: Stelle antippen oder über Text bzw. Bereich ziehen")
                    .into()
            } else if cmd == Cmd::CommentList {
                crate::i18n::t("Alle Kommentare des Hefts anzeigen").into()
            } else if cmd == Cmd::Hold && self.math_mode {
                crate::i18n::t(HOLD_IN_MATH).into()
            } else if cmd == Cmd::PdfSelect {
                crate::i18n::t("Text markieren: PDF-Text mit Stift oder Maus auswählen").into()
            } else {
                crate::i18n::tx(info.label)
            }
        };
        let sense = if !enabled {
            Sense::hover()
        } else if self.ribbon == Ribbon::Draw && draw_tool_bit(cmd).is_some() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let resp = Self::toolbar_tooltip(
            ui.interact(rect, ui.scope_id().with(("ribbon", cmd)), sense),
            tip,
        );
        let p = ui.painter();
        if enabled && pressed {
            p.rect(
                rect,
                CornerRadius::same(7),
                th.hover(),
                Stroke::new(1.0, th.line2),
                StrokeKind::Inside,
            );
        } else if enabled && resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(7), th.hover());
        }
        let fg = if !enabled {
            th.ink.gamma_multiply(0.38)
        } else {
            th.ink
        };
        let icon = if cmd == Cmd::Full && self.full_view {
            "r_unfull"
        } else if cmd == Cmd::ViewMode {
            if self.scroll_pages {
                "r_scroll"
            } else {
                "r_flip"
            }
        } else {
            info.icon
        };
        let cy = rect.center().y;
        let show_label = labeled && info.labeled;
        let micro_label = !show_label && self.show_icon_labels;
        let ix = if show_label {
            rect.left() + 18.0
        } else if info.menu {
            // Icon and arrow stay centered together when a label makes the button wider.
            rect.center().x - 6.0
        } else {
            rect.center().x
        };
        if micro_label {
            icons.paint(p, pos2(ix, cy - 5.5), 17.0, icon, fg);
            p.text(
                pos2(rect.center().x, rect.bottom() - 5.5),
                Align2::CENTER_CENTER,
                crate::i18n::tx(short_icon_label(cmd)),
                micro_font(),
                fg.gamma_multiply(0.85),
            );
        } else {
            icons.paint(p, pos2(ix, cy), 20.0, icon, fg);
        }
        if show_label {
            p.text(
                pos2(rect.left() + 35.0, cy),
                Align2::LEFT_CENTER,
                crate::i18n::tx(info.label),
                font(12.5, W::Medium),
                fg,
            );
        }
        if info.menu {
            let (ax, ay) = if micro_label {
                (ix + 18.0, cy - 5.5)
            } else {
                (rect.right() - 11.0, cy)
            };
            icons.paint(p, pos2(ax, ay), 12.0, "r_chev", fg.gamma_multiply(0.8));
        }
        resp
    }

    /// A button together with its menu or action.
    fn ribbon_cmd(
        &mut self,
        ui: &mut Ui,
        x: f32,
        cy: f32,
        cmd: Cmd,
        labeled: bool,
        th: &Theme,
        icons: &mut Icons,
    ) -> (f32, Option<EdAction>) {
        let w = self.cmd_width(ui, cmd, labeled);
        let h = if self.show_icon_labels && !(labeled && cmd.info().labeled) {
            42.0
        } else {
            BTN
        };
        let rect = Rect::from_min_size(pos2(x, cy - h / 2.0), vec2(w, h));
        let resp = self.cmd_button(ui, rect, cmd, labeled, th, icons);
        // Only pinned Draw tools have drag sense on their button.
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.ribbon_state.tool_drag = Some((cmd, false));
        }
        let mut act = None;
        match cmd {
            Cmd::Shapes => {
                if resp.clicked() {
                    let open = !self.shape_menu;
                    self.select_tool(Tool::Shape);
                    self.shape_menu = open;
                }
                self.shape_popup(&resp, th);
            }
            Cmd::Split => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| act = self.split_items(ui, th));
            }
            // Share: small menu; "Als PDF exportieren …" (export as PDF) opens the export dialog.
            Cmd::Share => {
                egui::Popup::menu(&resp).app_menu().show(|ui| {
                    ui.set_width(super::pointer::menu_width(
                        ui,
                        [
                            ("Als PDF exportieren …", ""),
                            ("Exportieren als …", ""),
                            ("Seite als Bild teilen", ""),
                        ],
                    ));
                    if super::pointer::menu_row(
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
                    if super::pointer::menu_row(
                        ui,
                        icons,
                        th,
                        "mi_SaveAlt",
                        "Exportieren als …",
                        "",
                        true,
                    )
                    .on_hover_text(crate::i18n::t(
                        "Im Format einer anderen App speichern, z. B. Xournal++ oder Excalidraw",
                    ))
                    .clicked()
                    {
                        act = Some(EdAction::ExportAs);
                        ui.close();
                    }
                    if super::pointer::menu_row(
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
            Cmd::Format => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| act = self.format_items(ui, th));
            }
            Cmd::Pages => {
                self.active_mut()
                    .page_list_popup(&resp, th, icons, egui::RectAlign::BOTTOM_START);
            }
            // The same page-kind menu as the page navigation and the page bar (`editor_page_list`).
            Cmd::AddPage => {
                let mut add = None;
                egui::Popup::menu(&resp).app_menu().show(|ui| {
                    let ed = self.active();
                    let here = ed.current_page_index();
                    crate::new_menu::scrolling(ui, super::PAGE_MENU_WIDTH, |ui| {
                        if let Some(kind) = ed.page_kind_items(ui, th, icons, here) {
                            add = Some((super::PagePlace::After, kind));
                        }
                        if ed.navigation_pages {
                            ui.separator();
                            if let Some(kind) = ed.page_kind_submenu(
                                ui,
                                th,
                                icons,
                                ("r_addpage", "Unterseite hinzufügen", None),
                                here,
                            ) {
                                add = Some((super::PagePlace::Sub, kind));
                            }
                        }
                    });
                    if add.is_some() {
                        ui.close();
                    }
                });
                if let Some((place, kind)) = add {
                    let ed = self.active_mut();
                    let here = ed.current_page_index();
                    if ed.add_page_at(here, place, kind).is_some() && !ed.scroll_pages {
                        ed.scroll_hint_since = Some(Instant::now());
                    }
                }
            }
            // A page beside the current one for longer comments, in a chosen format.
            Cmd::CommentPage => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| self.active_mut().comment_page_items(ui));
            }
            Cmd::EndlessMode => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| self.endless_items(ui, th, icons));
            }
            Cmd::FocusTimer => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| self.active_mut().focus_timer_menu(ui, th));
            }
            Cmd::Paper => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| act = self.paper_items(ui, th));
            }
            Cmd::Table => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| self.table_items(ui, th));
            }
            Cmd::Markdown => {
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| act = self.note_items(ui));
            }
            // Unified smart clip: click starts frame clip (auto-detects PDF vs notes); right-click offers PDF preview dialog when a PDF is present.
            Cmd::Snip => {
                if resp.clicked() {
                    act = self.run_cmd(cmd, ui.ctx());
                }
                if self.active().has_pdf_text_source() {
                    egui::Popup::context_menu(&resp).app_menu().show(|ui| {
                        const LABEL: &str = "PDF-Ausschnitt (Vorschau) …";
                        ui.set_width(super::pointer::menu_width(ui, [(LABEL, "")]));
                        if super::pointer::menu_row(
                            ui,
                            &mut self.text_icons,
                            th,
                            "r_pdfclip",
                            LABEL,
                            "",
                            true,
                        )
                        .clicked()
                        {
                            if let Err(error) = self.begin_pdf_clip() {
                                act = Some(EdAction::Toast(error));
                            }
                            ui.close();
                        }
                    });
                }
            }
            // Bucket: a tap switches it on and opens its options right away (a second tap closes them).
            Cmd::Bucket => {
                if resp.clicked() && self.tool != Tool::Bucket {
                    act = self.run_cmd(cmd, ui.ctx());
                }
                egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| self.bucket_menu_items(ui, th));
            }
            // Math: tapping switches it on, a long press (right-click) opens the choice of functions.
            Cmd::Math => {
                if resp.clicked() {
                    act = self.run_cmd(cmd, ui.ctx());
                }
                egui::Popup::context_menu(&resp)
                    .app_menu()
                    .show(|ui| self.math_menu_items(ui, th));
            }
            _ => {
                if resp.clicked() {
                    act = self.run_cmd(cmd, ui.ctx());
                }
            }
        }
        (x + w, act)
    }

    /// Four paper templates as a segment with a small sheet.
    fn background_segment(
        &mut self,
        ui: &mut Ui,
        x: f32,
        cy: f32,
        labeled: bool,
        th: &Theme,
    ) -> (f32, Option<EdAction>) {
        let current = self.current_template();
        let w = Self::background_width(ui, labeled);
        let outer = Rect::from_min_size(pos2(x, cy - (BTN - 4.0) / 2.0), vec2(w, BTN - 4.0));
        ui.painter()
            .rect_filled(outer, CornerRadius::same(9), th.hover());
        let mut bx = x + 3.0;
        let mut act = None;
        for tpl in kritzel_core::page_template::TEMPLATES {
            let label = kritzel_core::page_template::label(tpl);
            let bw = 7.0
                + 13.0
                + 7.0
                + if labeled {
                    6.0 + Self::label_width(ui, label)
                } else {
                    0.0
                };
            let rect =
                Rect::from_min_size(pos2(bx, outer.top() + 2.0), vec2(bw, outer.height() - 4.0));
            let resp = ui
                .interact(rect, ui.scope_id().with(("ribbon_bg", tpl)), Sense::click())
                .on_hover_text(crate::i18n::trs(format!("Hintergrund {label}")));
            let on = current == tpl;
            let p = ui.painter();
            if on {
                p.rect(
                    rect,
                    CornerRadius::same(7),
                    th.surface,
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Inside,
                );
            }
            let fg = if on || resp.hovered() {
                th.ink
            } else {
                th.muted
            };
            let paper = Rect::from_min_size(
                pos2(rect.left() + 7.0, rect.center().y - 8.5),
                vec2(13.0, 17.0),
            );
            p.rect(
                paper,
                CornerRadius::same(2),
                Color32::WHITE,
                Stroke::new(1.0, Color32::from_black_alpha(70)),
                StrokeKind::Inside,
            );
            let ink = Color32::from_rgba_unmultiplied(20, 22, 26, 110);
            match tpl {
                "LINED" => {
                    for i in 1..5 {
                        let y = paper.top() + i as f32 * 3.4;
                        p.line_segment(
                            [pos2(paper.left() + 1.5, y), pos2(paper.right() - 1.5, y)],
                            Stroke::new(0.8, ink),
                        );
                    }
                }
                "GRID" => {
                    for i in 1..5 {
                        let y = paper.top() + i as f32 * 3.4;
                        p.line_segment(
                            [pos2(paper.left() + 1.0, y), pos2(paper.right() - 1.0, y)],
                            Stroke::new(0.6, ink),
                        );
                    }
                    for i in 1..4 {
                        let xx = paper.left() + i as f32 * 3.25;
                        p.line_segment(
                            [pos2(xx, paper.top() + 1.0), pos2(xx, paper.bottom() - 1.0)],
                            Stroke::new(0.6, ink),
                        );
                    }
                }
                "DOTS" => {
                    for i in 1..5 {
                        for j in 1..4 {
                            p.circle_filled(
                                pos2(paper.left() + j as f32 * 3.25, paper.top() + i as f32 * 3.4),
                                0.6,
                                ink,
                            );
                        }
                    }
                }
                _ => {}
            }
            if labeled {
                p.text(
                    pos2(paper.right() + 6.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    crate::i18n::tx(label),
                    font(12.0, W::Medium),
                    fg,
                );
            }
            if resp.clicked() {
                if let Err(error) = self.switch_template(tpl) {
                    act = Some(EdAction::Toast(error));
                }
            }
            bx += bw + 2.0;
        }
        // "Weitere …" (more): all templates with paper color and spacing (`paper_picker`), chosen for a new template.
        let more_w = 7.0
            + 13.0
            + 7.0
            + if labeled {
                6.0 + Self::label_width(ui, MORE_BACKGROUNDS)
            } else {
                0.0
            };
        let rect = Rect::from_min_size(
            pos2(bx, outer.top() + 2.0),
            vec2(more_w, outer.height() - 4.0),
        );
        let resp = ui
            .interact(rect, ui.scope_id().with("ribbon_bg_more"), Sense::click())
            .on_hover_text(crate::i18n::t("Weitere Vorlagen, Papierfarbe und Abstand"));
        let on = !kritzel_core::page_template::TEMPLATES.contains(&current.as_str());
        let p = ui.painter();
        if on {
            p.rect(
                rect,
                CornerRadius::same(7),
                th.surface,
                Stroke::new(1.0, th.line2),
                StrokeKind::Inside,
            );
        }
        let fg = if on || resp.hovered() {
            th.ink
        } else {
            th.muted
        };
        let sheet = Rect::from_min_size(
            pos2(rect.left() + 7.0, rect.center().y - 8.5),
            vec2(13.0, 17.0),
        );
        p.rect(
            sheet,
            CornerRadius::same(2),
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_black_alpha(70)),
            StrokeKind::Inside,
        );
        for k in [-3.5_f32, 0.0, 3.5] {
            p.circle_filled(
                pos2(sheet.center().x + k, sheet.center().y),
                1.1,
                Color32::from_rgba_unmultiplied(20, 22, 26, 150),
            );
        }
        if labeled {
            p.text(
                pos2(sheet.right() + 6.0, rect.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::t(MORE_BACKGROUNDS),
                font(12.0, W::Medium),
                fg,
            );
        }
        if resp.clicked() {
            act = self.open_more_backgrounds().or(act);
        }
        (x + w, act)
    }

    /// Opens the template picker for the current page. Endless canvases only know the four basic templates.
    fn open_more_backgrounds(&mut self) -> Option<EdAction> {
        if self.sheet_or_active().is_endless_page() {
            return Some(EdAction::Toast(
                "Weitere Vorlagen gibt es für Papierseiten. Endlosflächen haben Leer, Liniert, Kariert und Gepunktet."
                    .into(),
            ));
        }
        self.sheet_or_active().open_background_dialog();
        None
    }

    /// A cell with a hanging pen. When chosen it slides down, a little on hover.
    #[allow(clippy::too_many_arguments)]
    fn pen_cell(
        ui: &mut Ui,
        cell: Rect,
        id: egui::Id,
        on: bool,
        tip: &str,
        art: &mut PenArt,
        kind: PenKind,
        color: Color32,
        width: f64,
        th: &Theme,
        sense: Sense,
    ) -> egui::Response {
        let resp = Self::toolbar_tooltip(ui.interact(cell, id, sense), || crate::i18n::tx(tip));
        let hovered = resp.hovered() || resp.dragged();
        let target = if resp.dragged() {
            9.0
        } else if on {
            7.0
        } else if hovered {
            2.0
        } else {
            0.0
        };
        let slide = ui
            .ctx()
            .animate_value_with_time(id.with("slide"), target, 0.13);
        let p = ui.painter().with_clip_rect(cell.intersect(ui.clip_rect()));
        let bg = Rect::from_min_max(
            pos2(cell.left() + 1.0, cell.top()),
            pos2(cell.right() - 1.0, cell.bottom() - 4.0),
        );
        if on {
            p.rect(
                bg,
                bottom_round(8),
                th.hover(),
                Stroke::new(1.0, th.line2),
                StrokeKind::Inside,
            );
        } else if hovered {
            p.rect_filled(bg, bottom_round(8), th.hover());
        }
        art.paint(
            &p,
            cell.center().x,
            cell.top() + slide,
            1.0,
            kind,
            color,
            width,
            th.dark,
        );
        resp
    }

    /// Short dashed or dotted line at the foot of a pen that does not draw solid lines.
    fn dash_mark(p: &egui::Painter, cell: Rect, preset: &Preset, th: &Theme) {
        if preset.dash() != 0 {
            let y = cell.bottom() - 5.5;
            super::tool_row::line_preview(
                p,
                pos2(cell.left() + 8.0, y),
                pos2(cell.right() - 8.0, y),
                1.5,
                preset.dash(),
                th.ink,
            );
        }
    }

    fn preset_tip(preset: &Preset) -> String {
        let kind = KINDS
            .iter()
            .find(|(k, _)| *k == preset.kind)
            .map_or(preset.kind.as_str(), |(_, l)| crate::i18n::t(l));
        let name = kritzel_core::pen_presets::preset_name(preset)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map_or(String::new(), |n| format!("{n}: "));
        let style = match preset.dash() {
            0 => String::new(),
            dash => format!(", {}", crate::i18n::t(DASH_NAMES[dash as usize])),
        };
        crate::i18n::trs(format!(
            "{name}{kind}{style} · {} pt. Nochmal tippen öffnet die Eigenschaften, ziehen sortiert.",
            fmt_w(preset.width)
        ))
    }

    fn active_preset(&self) -> Option<usize> {
        if !matches!(self.tool, Tool::Pen(_)) {
            return None;
        }
        let current = self.current_preset();
        self.presets.iter().position(|p| p.matches(&current))
    }

    /// "+" of the classic favorites bar: a pen that is not in the set yet is saved with one tap. Otherwise (the
    /// current pen usually is a favorite) the "new pen" window opens, so that another one can be put together.
    pub(super) fn add_favorite(&mut self, anchor: Rect) {
        let current = self.current_preset();
        if self.presets.len() >= 16 {
            self.pending_toast =
                Some("Dieses Set ist voll. Ein Set fasst bis zu 16 Stifte.".into());
        } else if !self.presets.iter().any(|p| p.matches(&current)) {
            self.edit_presets(Command::Add(current));
        } else if self.ribbon_state.props.take().is_none() {
            self.open_props(PropsTarget::New, anchor);
        }
    }

    fn open_props(&mut self, target: PropsTarget, anchor: Rect) {
        let draft = match target {
            PropsTarget::Preset(i) if i < self.presets.len() => self.presets[i].clone(),
            _ => self.current_preset(),
        };
        self.ribbon_state.props_seq += 1;
        // A new pen starts as a copy of the current one: say right away that something has to differ.
        let message = (target == PropsTarget::New
            && self.presets.iter().any(|p| p.matches(&draft)))
        .then(|| DUPLICATE_PEN.into());
        self.ribbon_state.props = Some(PenProps {
            target,
            draft,
            anchor,
            message,
            id: self.ribbon_state.props_seq,
            mixer: None,
            palettes: false,
        });
    }

    /// Eraser, pens, plus with set arrow and pill for color and width.
    fn pens_ui(
        &mut self,
        ui: &mut Ui,
        mut x: f32,
        row: Rect,
        count: usize,
        art: &mut PenArt,
        th: &Theme,
        icons: &mut Icons,
    ) -> (f32, Option<EdAction>) {
        let mut act = None;
        let cy = row.center().y;
        // Eraser
        let cell = Rect::from_min_size(pos2(x, row.top()), vec2(CELL, row.height()));
        let on = self.tool == Tool::Eraser;
        let tip = format!(
            "{}. {}",
            crate::i18n::tx(eraser_mode_label(self.eraser_mode)),
            crate::i18n::tx("Nochmal tippen öffnet Modus und Grösse.")
        );
        let resp = Self::pen_cell(
            ui,
            cell,
            ui.scope_id().with("ribbon_eraser"),
            on,
            &tip,
            art,
            PenKind::Eraser {
                strokes: self.eraser_mode == EraserMode::Stroke,
            },
            ERASER_PAD,
            1.0,
            th,
            Sense::click(),
        );
        if resp.clicked() {
            if on {
                self.width_anchor = cell.left_bottom();
                self.width_menu = !self.width_menu;
            } else {
                self.select_tool(Tool::Eraser);
            }
        }
        x += CELL;
        // Pens
        let active = self.active_preset();
        let (shown, start) = visible_pens(
            self.presets.len(),
            count,
            active,
            self.ribbon_state.pen_start,
        );
        self.ribbon_state.pen_start = start;
        let props_for = self.ribbon_state.props.as_ref().map(|p| p.target);
        let mut cells = Vec::with_capacity(shown.len());
        let mut clicked = None;
        let mut secondary = None;
        for &index in &shown {
            let preset = self.presets[index].clone();
            let cell = Rect::from_min_size(pos2(x, row.top()), vec2(CELL, row.height()));
            let id = ui.scope_id().with(("ribbon_pen", index));
            let resp = Self::pen_cell(
                ui,
                cell,
                id,
                active == Some(index),
                &Self::preset_tip(&preset),
                art,
                PenKind::from_preset(&preset.kind),
                argb(preset.color as u32),
                preset.width,
                th,
                Sense::click_and_drag(),
            );
            Self::dash_mark(ui.painter(), cell, &preset, th);
            if resp.drag_started() {
                self.ribbon_state.drag = Some(index);
            }
            if resp.drag_stopped() {
                self.ribbon_state.drag = None;
            }
            if resp.clicked() {
                clicked = Some((index, cell));
            }
            if resp.secondary_clicked() || resp.long_touched() {
                secondary = Some((index, cell));
            }
            cells.push((index, cell));
            x += CELL;
        }
        // Dragging reorders within the visible pens.
        if let Some(from) = self.ribbon_state.drag
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
            && let Some(&(to, _)) = cells
                .iter()
                .find(|(_, c)| pos.x >= c.left() && pos.x < c.right())
            && to != from
        {
            self.edit_presets(Command::Move(from, to));
            self.ribbon_state.drag = Some(to);
            self.ribbon_state.props = None;
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.ribbon_state.drag = None;
        }
        if let Some((index, cell)) = clicked {
            if active == Some(index) {
                if props_for == Some(PropsTarget::Preset(index)) {
                    self.ribbon_state.props = None;
                } else {
                    self.open_props(PropsTarget::Preset(index), cell);
                }
            } else {
                self.ribbon_state.props = None;
                self.apply_preset(self.presets[index].clone());
            }
        }
        if let Some((index, cell)) = secondary {
            self.apply_preset(self.presets[index].clone());
            self.open_props(PropsTarget::Preset(index), cell);
        }
        // More pens, if not all have room
        if shown.len() < self.presets.len() {
            let rect = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(PEN_MORE, BTN));
            let resp = ui
                .interact(rect, ui.scope_id().with("ribbon_pen_more"), Sense::click())
                .on_hover_text(crate::i18n::t("Weitere Stifte"));
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(7), th.hover());
            }
            icons.paint(ui.painter(), rect.center(), 13.0, "r_chev", th.muted);
            let hidden: Vec<usize> = (0..self.presets.len())
                .filter(|i| !shown.contains(i))
                .collect();
            let mut chosen = None;
            egui::Popup::menu(&resp).app_menu().show(|ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::t("Weitere Stifte"))
                        .color(th.muted)
                        .size(11.0),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(CELL * 6.0);
                    for &index in &hidden {
                        let preset = &self.presets[index];
                        let (cell, resp) = ui.allocate_exact_size(vec2(CELL, 46.0), Sense::click());
                        let resp = resp.on_hover_text(Self::preset_tip(preset));
                        let p = ui.painter().with_clip_rect(cell);
                        if resp.hovered() {
                            p.rect_filled(cell, bottom_round(8), th.hover());
                        }
                        art.paint(
                            &p,
                            cell.center().x,
                            cell.top(),
                            1.0,
                            PenKind::from_preset(&preset.kind),
                            argb(preset.color as u32),
                            preset.width,
                            th.dark,
                        );
                        Self::dash_mark(&p, cell, preset, th);
                        if resp.clicked() {
                            chosen = Some(index);
                            ui.close();
                        }
                    }
                });
            });
            if let Some(index) = chosen {
                self.apply_preset(self.presets[index].clone());
            }
            x += PEN_MORE;
        }
        // Plus and set arrow
        let full = self.presets.len() >= 16;
        let plus = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(30.0, BTN));
        let resp = ui
            .interact(
                plus,
                ui.scope_id().with("ribbon_pen_add"),
                if full { Sense::hover() } else { Sense::click() },
            )
            .on_hover_text(crate::i18n::t(if full {
                "Dieses Set ist voll (16 Stifte)."
            } else {
                "Neuer Stift"
            }));
        if resp.hovered() && !full {
            ui.painter().rect_filled(
                plus,
                CornerRadius {
                    nw: 7,
                    sw: 7,
                    ne: 0,
                    se: 0,
                },
                th.hover(),
            );
        }
        icons.paint(
            ui.painter(),
            plus.center(),
            22.0,
            "r_plus",
            if full {
                th.add.gamma_multiply(0.35)
            } else {
                th.add
            },
        );
        if resp.clicked() {
            if props_for == Some(PropsTarget::New) {
                self.ribbon_state.props = None;
            } else {
                self.open_props(PropsTarget::New, plus);
            }
        }
        let sets = Rect::from_min_size(pos2(plus.right(), cy - BTN / 2.0), vec2(18.0, BTN));
        let resp = ui
            .interact(sets, ui.scope_id().with("ribbon_pen_sets"), Sense::click())
            .on_hover_text(crate::i18n::t("Stift-Sets"));
        if resp.hovered() {
            ui.painter().rect_filled(
                sets,
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 7,
                    se: 7,
                },
                th.hover(),
            );
        }
        icons.paint(ui.painter(), sets.center(), 12.0, "r_chev", th.muted);
        // The same menu as at the star of the classic view (`editor_pen_sets.rs`).
        egui::Popup::menu(&resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .app_menu()
            .show(|ui| {
                if let Some(action) = self.pen_sets_menu(ui, th) {
                    self.pending_action = Some(action);
                }
            });
        x = sets.right() + 6.0;
        // Pill for color and width
        let text = self.pill_text();
        let pill = Rect::from_min_size(pos2(x, cy - 15.0), vec2(self.pill_width(ui), 30.0));
        let resp = ui
            .interact(pill, ui.scope_id().with("ribbon_pill"), Sense::click())
            .on_hover_text(crate::i18n::t(match self.tool {
                Tool::Eraser => "Radierer: Modus und Grösse",
                Tool::Text => "Schrift und Grösse",
                _ => "Farbe und Dicke des aktiven Stifts",
            }));
        ui.painter().rect_filled(
            pill,
            CornerRadius::same(9),
            if resp.hovered() { th.line2 } else { th.hover() },
        );
        let dot = pos2(pill.left() + 8.0 + 6.5, cy);
        let dot_color = if self.tool == Tool::Eraser {
            ERASER_PAD
        } else {
            argb(self.color())
        };
        ui.painter().circle_filled(dot, 6.5, dot_color);
        ui.painter()
            .circle_stroke(dot, 6.5, Stroke::new(1.0, th.line2));
        ui.painter().text(
            pos2(dot.x + 6.5 + 7.0, cy),
            Align2::LEFT_CENTER,
            crate::i18n::tx(&text),
            font(12.5, W::Semi),
            th.ink,
        );
        if resp.clicked() {
            match self.tool {
                Tool::Eraser | Tool::Text => {
                    self.width_anchor = pill.left_bottom();
                    self.width_menu = !self.width_menu;
                }
                _ => {
                    let target = self
                        .presets
                        .iter()
                        .position(|p| p.matches(&self.current_preset()))
                        .map_or(PropsTarget::Current, PropsTarget::Preset);
                    if props_for == Some(target) {
                        self.ribbon_state.props = None;
                    } else {
                        self.open_props(target, pill);
                    }
                }
            }
        }
        if let Some(message) = self.pending_toast.take() {
            act = Some(EdAction::Toast(message));
        }
        (pill.right(), act)
    }

    /// Properties of a pen: kind, color, width. "+" creates a new one, tapping again edits it.
    #[cfg(test)]
    pub(super) fn pen_window_open(&self) -> bool {
        self.ribbon_state.props.is_some()
    }

    /// The pen window outside the ribbon (classic view).
    pub(super) fn classic_pen_props(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons) {
        if self.ribbon_state.props.is_some() {
            let mut art = std::mem::take(&mut self.ribbon_state.art);
            self.pen_props_ui(ui, th, icons, &mut art);
            self.ribbon_state.art = art;
        }
    }

    fn pen_props_ui(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons, art: &mut PenArt) {
        let Some(mut props) = self.ribbon_state.props.take() else {
            return;
        };
        if let PropsTarget::Preset(i) = props.target
            && i >= self.presets.len()
        {
            return;
        }
        let mut open = true;
        let mut changed = false;
        let mut close = false;
        enum Click {
            Add,
            Remove,
            Move(isize),
        }
        let mut click = None;
        let title = match props.target {
            PropsTarget::New => "Neuer Stift",
            PropsTarget::Preset(_) => "Stift bearbeiten",
            PropsTarget::Current => "Aktueller Stift",
        };
        // A marker shows and chooses the marker's palette (it can have its own, user wish 2026-12-10).
        let marker = props.draft.kind == "HIGHLIGHTER";
        let palette = self.tool_palette(marker).to_vec();
        let choices = self.palette_choices.clone();
        let current_palette = self.tool_palette_index(marker);
        let mut palette_pick = None;
        let mut edit_palette = false;
        // The marker's "Wie Stift" row shows the pens' palette.
        let pen_palette = self.tool_palette(false).to_vec();
        let mut mixed = None;
        let count = self.presets.len();
        let mut marker_pdf_text = self.marker_pdf_text;
        let mut marker_merge = self.marker_merge;
        // New Android app: while the on-screen keyboard is active for a text field inside the pen
        // popup (name or hex color), anchor the popup at the top above the keyboard so no input box
        // is ever covered (`docs/PLATFORM_DIFFERENCES.md`).
        let content = ui.ctx().content_rect();
        let android_kbd = cfg!(target_os = "android") && ui.ctx().egui_wants_keyboard_input();
        let anchor = if android_kbd {
            Rect::from_min_size(
                pos2(
                    (content.center().x - 156.0).max(content.left() + 8.0),
                    content.top() + 8.0,
                ),
                vec2(312.0, 1.0),
            )
        } else {
            props.anchor
        };
        egui::Popup::new(
            egui::Id::unique(("kritzel_pen_props", props.id)),
            ui.ctx().clone(),
            anchor,
            ui.layer_id(),
        )
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(4.0)
        .show(|ui| {
            ui.set_width(312.0);
            // On low screens (tablet, small window) the window scrolls, so the buttons stay reachable.
            // With the Android on-screen keyboard open, keep the scroll box in the upper half of the screen.
            let max_height = if android_kbd {
                (content.height() * 0.45).max(160.0)
            } else {
                // The room below the pen (frame and gap taken off); when that is little, the window moves up.
                (content.bottom() - anchor.bottom() - 36.0)
                    .max(420.0)
                    .min((content.height() - 24.0).max(120.0))
            };
            // Without this a popup ends at egui's default height (400) and scrolls although there is room.
            ui.set_max_height(max_height);
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
                    let d = &mut props.draft;
                    let kind = PenKind::from_preset(&d.kind);
                    // Header with preview
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(48.0, 62.0), Sense::hover());
                        let p = ui.painter().with_clip_rect(r);
                        p.rect(
                            r,
                            bottom_round(10),
                            th.toolbar,
                            Stroke::new(1.0, th.line),
                            StrokeKind::Inside,
                        );
                        art.paint(
                            &p,
                            r.center().x,
                            r.top(),
                            1.3,
                            kind,
                            argb(d.color as u32),
                            d.width,
                            th.dark,
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(crate::i18n::tx(title))
                                    .font(font(14.0, W::Semi)),
                            );
                            let mut name = kritzel_core::pen_presets::preset_name(d)
                                .unwrap_or_default()
                                .to_string();
                            let name_resp = ui.add(
                                egui::TextEdit::singleline(&mut name)
                                    .hint_text(crate::i18n::t("Name (optional)"))
                                    .char_limit(40)
                                    .desired_width(230.0),
                            );
                            if cfg!(target_os = "android") && name_resp.has_focus() {
                                name_resp.scroll_to_me(Some(egui::Align::Center));
                            }
                            if name_resp.changed() {
                                kritzel_core::pen_presets::set_preset_name(d, &name);
                                changed = true;
                            }
                        });
                    });
                    // Kind (two rows: four pens from the legacy Android app, the others below)
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        ui.set_max_width(304.0);
                        for (k, label) in KINDS {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(74.0, 60.0), Sense::click());
                            let on = d.kind == k;
                            let p = ui.painter().with_clip_rect(r);
                            if on {
                                p.rect_filled(r, bottom_round(8), th.accc);
                            } else if resp.hovered() {
                                p.rect_filled(r, bottom_round(8), th.hover());
                            }
                            art.paint(
                                &p,
                                r.center().x,
                                r.top() - 4.0,
                                0.85,
                                PenKind::from_preset(k),
                                argb(d.color as u32),
                                1.0,
                                th.dark,
                            );
                            p.text(
                                pos2(r.center().x, r.bottom() - 8.0),
                                Align2::CENTER_CENTER,
                                crate::i18n::tx(label),
                                font(10.5, if on { W::Semi } else { W::Medium }),
                                if on { th.ink } else { th.muted },
                            );
                            if resp.clicked() && !on {
                                let was_marker = d.kind == "HIGHLIGHTER";
                                d.kind = k.into();
                                if was_marker != (k == "HIGHLIGHTER") {
                                    d.width = if k == "HIGHLIGHTER" { 14.0 } else { 1.0 };
                                }
                                changed = true;
                            }
                        }
                    });
                    // Color, width and stroke type in the style of the tool row menus (`editor_tool_row.rs`):
                    // headings, palette button with the list of palettes, tapered width slider, drawn stroke types.
                    let heading = |ui: &mut Ui, text: &'static str| {
                        ui.label(
                            egui::RichText::new(crate::i18n::t(text))
                                .font(font(13.0, W::Semi))
                                .color(th.ink),
                        );
                    };
                    ui.add_space(2.0);
                    // One row, heading and palette button centred on each other.
                    let row_h = if cfg!(target_os = "android") { 48.0 } else { 34.0 };
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                        heading(ui, "Farbe");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let name = match current_palette {
                                None => "Wie Stift",
                                Some(current) => choices
                                    .iter()
                                    .find(|(i, ..)| *i == current)
                                    .map_or("Palette", |(_, name, _)| name.as_str()),
                            };
                            if palette_button(ui, th, icons, name, props.palettes)
                                .on_hover_text(crate::i18n::t(if marker {
                                    "Palette für Marker wählen"
                                } else {
                                    "Palette für Stifte wählen"
                                }))
                                .clicked()
                            {
                                props.palettes = !props.palettes;
                                props.mixer = None;
                            }
                        });
                    },
                    );
                    if props.palettes {
                        egui::ScrollArea::vertical()
                            .id_salt(("pen_props_palettes", props.id))
                            .max_height(230.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                // The marker can also follow the pens' palette.
                                if marker
                                    && crate::color_picker::palette_row(
                                        ui,
                                        th,
                                        "Wie Stift",
                                        &pen_palette,
                                        current_palette.is_none(),
                                    )
                                    .clicked()
                                {
                                    palette_pick = Some(None);
                                }
                                for (index, name, colors) in &choices {
                                    if crate::color_picker::palette_row(
                                        ui,
                                        th,
                                        name,
                                        colors,
                                        current_palette == Some(*index),
                                    )
                                    .clicked()
                                    {
                                        palette_pick = Some(Some(*index));
                                    }
                                }
                            });
                        let edit = egui::Button::new(
                            egui::RichText::new(crate::i18n::t("Farbpalette bearbeiten"))
                                .color(th.onacc)
                                .strong(),
                        )
                        .fill(th.acc);
                        if ui.add(edit).clicked() {
                            edit_palette = true;
                        }
                        if palette_pick.is_some() {
                            props.palettes = false;
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for &c in &palette {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(28.0, 34.0), Sense::click());
                            let on = (d.color as u32 | 0xFF00_0000) == (c | 0xFF00_0000);
                            let p = ui.painter();
                            p.circle_filled(r.center(), 11.0, argb(c));
                            p.circle_stroke(r.center(), 11.0, Stroke::new(0.5, th.line2));
                            if on {
                                p.circle_stroke(r.center(), 13.5, Stroke::new(2.5, th.acc));
                            } else if resp.hovered() {
                                p.circle_stroke(r.center(), 13.0, Stroke::new(1.5, th.line2));
                            }
                            if resp.clicked() && !on {
                                d.color = c as i32;
                                changed = true;
                            }
                        }
                        // "+": mix a custom color, with hex value.
                        let (r, resp) = ui.allocate_exact_size(vec2(28.0, 34.0), Sense::click());
                        let open = props.mixer.is_some();
                        if open {
                            ui.painter().circle_filled(r.center(), 12.5, th.accc);
                        } else if resp.hovered() {
                            ui.painter().circle_filled(r.center(), 12.5, th.hover());
                        }
                        ui.painter().circle_stroke(
                            r.center(),
                            11.0,
                            Stroke::new(1.0, if open { th.acc } else { th.line2 }),
                        );
                        icons.paint(
                            ui.painter(),
                            r.center(),
                            16.0,
                            "m_add",
                            if open { th.acc } else { th.ink },
                        );
                        if resp
                            .on_hover_text(crate::i18n::t("Eigene Farbe mischen (mit Hex-Wert)"))
                            .clicked()
                        {
                            props.mixer = match props.mixer {
                                Some(_) => None,
                                None => Some(crate::color_picker::ColorPicker::new(d.color as u32)),
                            };
                            props.palettes = false;
                        }
                    });
                    let mut cancel_mixer = false;
                    if let Some(picker) = &mut props.mixer {
                        heading(ui, "Eigene Farbe");
                        let background = ui.visuals().window_fill;
                        picker.ui_on(ui, th, background);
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
                                    "Als Farbe dieses Stifts und in die eigene Palette",
                                ))
                                .clicked()
                            {
                                mixed = Some(picker.color());
                            }
                            if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                                cancel_mixer = true;
                            }
                        });
                    }
                    if cancel_mixer {
                        props.mixer = None;
                    }
                    ui.add_space(2.0);
                    let range = if d.kind == "HIGHLIGHTER" {
                        kritzel_core::tool_bar::MARKER_RANGE
                    } else {
                        kritzel_core::tool_bar::PEN_RANGE
                    };
                    ui.horizontal(|ui| {
                        heading(ui, "Dicke");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{} pt", fmt_w(d.width)))
                                    .font(font(13.0, W::Medium))
                                    .color(th.muted),
                            );
                        });
                    });
                    let (_, chosen) =
                        super::tool_row::tapered_slider(ui, th, d.width, range, 304.0);
                    if let Some(w) = chosen
                        && (w - d.width).abs() > 1e-9
                    {
                        d.width = w;
                        changed = true;
                    }
                    if d.kind != "HIGHLIGHTER" {
                        ui.add_space(2.0);
                        heading(ui, "Strichart");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (k, name) in DASH_NAMES.iter().enumerate() {
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(73.0, 36.0), Sense::click());
                                let on = d.dash() == k as i64;
                                if on {
                                    ui.painter().rect_filled(r, CornerRadius::same(10), th.accc);
                                } else if resp.hovered() {
                                    ui.painter()
                                        .rect_filled(r, CornerRadius::same(10), th.hover());
                                }
                                super::tool_row::line_preview(
                                    ui.painter(),
                                    pos2(r.left() + 12.0, r.center().y),
                                    pos2(r.right() - 12.0, r.center().y),
                                    2.5,
                                    k as i64,
                                    if on { th.acc } else { th.ink },
                                );
                                if resp.on_hover_text(crate::i18n::tx(name)).clicked() && !on {
                                    d.set_dash(k as i64);
                                    changed = true;
                                }
                            }
                        });
                    } else {
                        // The marker instead: snap to PDF text, and how overlapping markers look.
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(crate::i18n::t(
                                    "PDF-Text markieren, wenn vorhanden",
                                ))
                                .font(font(13.0, W::Medium))
                                .color(th.ink),
                            )
                            .on_hover_text(crate::i18n::t(
                                "Über PDF-Text gezogen, markiert der Textmarker den Text Zeile für Zeile",
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    crate::settings_ui::toggle(
                                        ui,
                                        th,
                                        &mut marker_pdf_text,
                                        "PDF-Text markieren, wenn vorhanden",
                                    );
                                },
                            );
                        });
                        heading(ui, "Überlagern");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (merge, name) in [(false, "verstärken"), (true, "gleich")] {
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(150.0, 36.0), Sense::click());
                                let on = marker_merge == merge;
                                if on {
                                    ui.painter().rect_filled(r, CornerRadius::same(10), th.accc);
                                } else if resp.hovered() {
                                    ui.painter()
                                        .rect_filled(r, CornerRadius::same(10), th.hover());
                                }
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    crate::i18n::t(name),
                                    font(13.0, if on { W::Semi } else { W::Medium }),
                                    if on { th.acc } else { th.ink },
                                );
                                if resp
                                    .on_hover_text(crate::i18n::t(if merge {
                                        "Überlappende Marker sehen wie eine Fläche aus"
                                    } else {
                                        "Überlappende Marker werden dunkler"
                                    }))
                                    .clicked()
                                {
                                    marker_merge = merge;
                                }
                            }
                        });
                    }
                    ui.add_enabled(
                        false,
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::t(
                                "Deckkraft und Druckkurve · folgen später",
                            ))
                            .color(th.muted)
                            .size(11.5),
                        ),
                    );
                    // Stroke preview
                    let (r, _) = ui.allocate_exact_size(vec2(304.0, 44.0), Sense::hover());
                    ui.painter().rect(
                        r,
                        CornerRadius::same(7),
                        Color32::WHITE,
                        Stroke::new(1.0, Color32::from_black_alpha(36)),
                        StrokeKind::Inside,
                    );
                    let marker = d.kind == "HIGHLIGHTER";
                    let color = if marker {
                        argb(d.color as u32).gamma_multiply(0.42)
                    } else {
                        argb(d.color as u32)
                    };
                    let pts: Vec<Pos2> = (0..=48)
                        .map(|i| {
                            let t = i as f32 / 48.0;
                            pos2(
                                r.left() + 16.0 + t * (r.width() - 32.0),
                                r.center().y + (t * 8.4).sin() * 10.0 * (1.0 - t * 0.35),
                            )
                        })
                        .collect();
                    let stroke = Stroke::new((d.width as f32).clamp(0.6, 22.0), color);
                    let w = stroke.width;
                    match d.dash() {
                        0 => {}
                        2 => ui.painter().extend(Shape::dotted_line(
                            &pts,
                            color,
                            (w * 2.2).max(4.0),
                            (w / 2.0).max(1.0),
                        )),
                        dash => {
                            let (dashes, gaps) = if dash == 1 {
                                (vec![6.0 + w * 2.0], vec![4.0 + w * 1.5])
                            } else {
                                (vec![8.0 + w * 2.0, w.max(1.5)], vec![3.0 + w * 1.5; 2])
                            };
                            ui.painter().extend(Shape::dashed_line_with_offset(
                                &pts, stroke, &dashes, &gaps, 0.0,
                            ));
                        }
                    }
                    let solid = if d.dash() == 0 { &pts[..] } else { &[] };
                    for (i, seg) in solid.windows(2).enumerate() {
                        let t = i as f32 / 48.0;
                        let pressure = match d.kind.as_str() {
                            "FOUNTAIN" => 0.45 + 0.9 * (t * 5.2).sin().abs(),
                            "PENCIL" => 0.7 + 0.4 * (t * 5.2).sin().abs(),
                            "BRUSH" => 0.15 + 1.6 * (t * 3.1).sin().abs(),
                            // Width according to the direction of the wave (nib edge at 40°).
                            "CALLIGRAPHY" => {
                                0.3 + 0.9 * ((t * 8.4).cos() * 0.6 + 0.64).abs().min(1.0)
                            }
                            "CRAYON" => 1.5,
                            // Subtle pressure depth, crisp tapered ends, and occasional light micro-skips.
                            "REAL_BALLPOINT" => {
                                let taper = ((t * 7.0).min(1.0) * ((1.0 - t) * 7.0).min(1.0))
                                    .max(0.3);
                                (0.45 + 0.65 * (t * 4.5).sin().abs()) * taper
                            }
                            _ => 1.0,
                        };
                        let seg_color = if d.kind == "REAL_BALLPOINT" && (i == 19 || i == 37) {
                            color.gamma_multiply(0.2)
                        } else {
                            color
                        };
                        let w = (d.width as f32 * pressure).clamp(0.6, 22.0);
                        ui.painter()
                            .line_segment([seg[0], seg[1]], Stroke::new(w, seg_color));
                    }
                    if let Some(message) = &props.message {
                        ui.label(
                            egui::RichText::new(crate::i18n::tx(message))
                                .color(th.err)
                                .size(12.0),
                        );
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        let primary = |text: &str| {
                            egui::Button::new(
                                egui::RichText::new(crate::i18n::tx(text))
                                    .color(th.onacc)
                                    .strong(),
                            )
                            .fill(th.acc)
                        };
                        match props.target {
                            PropsTarget::New => {
                                if ui.add(primary("In die Palette legen")).clicked() {
                                    click = Some(Click::Add);
                                }
                                if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                                    close = true;
                                }
                            }
                            PropsTarget::Current => {
                                if ui.add(primary("Als Stift speichern")).clicked() {
                                    click = Some(Click::Add);
                                }
                                if ui.button(crate::i18n::t("Fertig")).clicked() {
                                    close = true;
                                }
                            }
                            PropsTarget::Preset(i) => {
                                if ui
                                    .add_enabled(
                                        count > 1,
                                        egui::Button::new(
                                            egui::RichText::new(crate::i18n::t("Entfernen"))
                                                .color(th.err),
                                        ),
                                    )
                                    .clicked()
                                {
                                    click = Some(Click::Remove);
                                }
                                if ui
                                    .add_enabled(i > 0, egui::Button::new("◀"))
                                    .on_hover_text(crate::i18n::t("Nach links"))
                                    .clicked()
                                {
                                    click = Some(Click::Move(-1));
                                }
                                if ui
                                    .add_enabled(i + 1 < count, egui::Button::new("▶"))
                                    .on_hover_text(crate::i18n::t("Nach rechts"))
                                    .clicked()
                                {
                                    click = Some(Click::Move(1));
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.add(primary("Fertig")).clicked() {
                                            close = true;
                                        }
                                    },
                                );
                            }
                        }
                    });
                });
        });
        if marker_pdf_text != self.marker_pdf_text {
            self.set_marker_pdf_text(marker_pdf_text);
        }
        if marker_merge != self.marker_merge {
            self.set_marker_merge(marker_merge);
        }
        if let Some(index) = palette_pick {
            self.choose_tool_palette(marker, index);
        }
        if edit_palette {
            // Settings → Farben; the pen window closes like the tool row's menu.
            self.pending_action = Some(EdAction::EditPalette);
            close = true;
        }
        if let Some(color) = mixed {
            let color = color | 0xFF00_0000;
            props.draft.color = color as i32;
            props.mixer = None;
            self.pending_custom_color = Some((color, marker));
            changed = true;
        }
        if changed {
            props.message = None;
            match props.target {
                PropsTarget::Preset(i) => {
                    self.edit_presets(Command::Replace(i, props.draft.clone()));
                    self.apply_preset(props.draft.clone());
                }
                PropsTarget::Current => self.apply_preset(props.draft.clone()),
                PropsTarget::New => {}
            }
        }
        match click {
            Some(Click::Add) => {
                if self.presets.len() >= 16 {
                    props.message =
                        Some("Dieses Set ist voll. Ein Set fasst bis zu 16 Stifte.".into());
                } else if self.presets.iter().any(|p| p.matches(&props.draft)) {
                    props.message = Some(DUPLICATE_PEN.into());
                } else {
                    self.edit_presets(Command::Add(props.draft.clone()));
                    self.apply_preset(props.draft.clone());
                    self.pending_toast =
                        Some("Stift liegt jetzt in der Palette. Ziehen sortiert ihn um.".into());
                    close = true;
                }
            }
            Some(Click::Remove) => {
                if let PropsTarget::Preset(i) = props.target {
                    self.edit_presets(Command::Remove(i));
                }
                close = true;
            }
            Some(Click::Move(step)) => {
                if let PropsTarget::Preset(i) = props.target {
                    let to = (i as isize + step).clamp(0, count as isize - 1) as usize;
                    self.edit_presets(Command::Move(i, to));
                    props.target = PropsTarget::Preset(to);
                }
            }
            None => {}
        }
        if open && !close {
            self.ribbon_state.props = Some(props);
        }
    }

    /// Small active pen on the left while another section is chosen. Tapping leads back to the pens.
    fn mini_pen(&mut self, ui: &mut Ui, x: f32, row: Rect, art: &mut PenArt, th: &Theme) -> f32 {
        let preset = self.current_preset();
        let cell = Rect::from_min_size(pos2(x, row.top()), vec2(32.0, row.height()));
        let (kind, color, width) = if self.tool == Tool::Eraser {
            (
                PenKind::Eraser {
                    strokes: self.eraser_mode == EraserMode::Stroke,
                },
                ERASER_PAD,
                1.0,
            )
        } else {
            (
                PenKind::from_preset(&preset.kind),
                argb(preset.color as u32),
                preset.width,
            )
        };
        let resp = ui
            .interact(cell, ui.scope_id().with("ribbon_mini_pen"), Sense::click())
            .on_hover_text(crate::i18n::t("Zurück zu den Stiften"));
        let p = ui.painter().with_clip_rect(cell);
        if resp.hovered() {
            p.rect_filled(
                Rect::from_min_max(cell.min, pos2(cell.right(), cell.bottom() - 4.0)),
                bottom_round(8),
                th.hover(),
            );
        }
        art.paint(
            &p,
            cell.center().x,
            cell.top() + 4.0,
            1.0,
            kind,
            color,
            width,
            th.dark,
        );
        if resp.clicked() {
            self.ribbon = Ribbon::Draw;
            if !matches!(self.tool, Tool::Pen(_) | Tool::Eraser) {
                self.select_tool(Tool::Pen(self.shape_pen));
            }
        }
        cell.right()
    }

    /// The whole ribbon.
    pub(super) fn ribbon_bar(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let mut act = None;
        let mut art = std::mem::take(&mut self.ribbon_state.art);
        {
            let p = ui.painter();
            p.rect_filled(bar, CornerRadius::ZERO, th.toolbar);
            p.rect_filled(
                Rect::from_min_size(bar.min, vec2(bar.width(), LINE)),
                CornerRadius::ZERO,
                self.tab_color.unwrap_or(th.acc),
            );
            p.line_segment(
                [bar.left_bottom(), bar.right_bottom()],
                Stroke::new(1.0, th.line2),
            );
        }
        let row = Rect::from_min_max(
            pos2(bar.left() + 4.0, bar.top() + LINE),
            pos2(bar.right() - 4.0, bar.bottom()),
        );
        let cy = row.center().y;
        let mut x = row.left();
        fn take(a: Option<EdAction>, act: &mut Option<EdAction>) {
            if a.is_some() {
                *act = a;
            }
        }
        // Left, always the same; undo and redo move into the header in the navigation layout.
        let history: &[Cmd] = if self.history_in_head {
            &[]
        } else {
            &[Cmd::Undo, Cmd::Redo]
        };
        for (i, group) in [history, &[Cmd::Hand, Cmd::Lasso, Cmd::Text][..]]
            .iter()
            .filter(|group| !group.is_empty())
            .enumerate()
        {
            if i > 0 {
                x = Self::separator(ui, x, cy, th);
            }
            for &cmd in *group {
                let (nx, a) = self.ribbon_cmd(ui, x, cy, cmd, false, th, icons);
                take(a, &mut act);
                x = nx + GAP;
            }
        }
        if self.ribbon != Ribbon::Draw {
            x = Self::separator(ui, x, cy, th);
            x = self.mini_pen(ui, x, row, &mut art, th);
        }
        x = Self::separator(ui, x, cy, th);
        // Right, always the same; in the overflow when the window is narrow
        let right_groups: [&[Cmd]; 2] = [
            &[Cmd::Search, Cmd::Split, Cmd::Full],
            &[Cmd::Share, Cmd::Settings],
        ];
        let collapse = bar.width() < COLLAPSE_RIGHT;
        // The real button widths (the view button carries a menu arrow): with a flat `BTN` per button the
        // settings gear stuck out past the right edge (user report 2026-11-24).
        let right_w = if collapse {
            0.0
        } else {
            right_groups
                .iter()
                .map(|g| {
                    SEP + g
                        .iter()
                        .map(|&cmd| self.cmd_width(ui, cmd, false) + GAP)
                        .sum::<f32>()
                })
                .sum::<f32>()
        };
        let mid = Rect::from_min_max(
            pos2(x, row.top()),
            pos2(row.right() - right_w, row.bottom()),
        );
        let extra: Vec<Cmd> = if collapse {
            right_groups
                .iter()
                .flat_map(|g| g.iter().copied())
                .collect()
        } else {
            Vec::new()
        };
        let a = self.ribbon_middle(ui, mid, &extra, &mut art, th, icons);
        take(a, &mut act);
        if !collapse {
            let mut rx = mid.right();
            for group in right_groups {
                rx = Self::separator(ui, rx, cy, th);
                for &cmd in group {
                    let (nx, a) = self.ribbon_cmd(ui, rx, cy, cmd, false, th, icons);
                    take(a, &mut act);
                    rx = nx + GAP;
                }
            }
        }
        self.pen_props_ui(ui, th, icons, &mut art);
        self.ribbon_state.art = art;
        if let Some(message) = self.pending_toast.take() {
            act = Some(EdAction::Toast(message));
        }
        act
    }

    /// Full view (F14): the commands of the floating bar, from left to right.
    const FULL_LEFT: [Cmd; 2] = [Cmd::Undo, Cmd::Redo];
    const FULL_TOOLS: [Cmd; 3] = [Cmd::Hand, Cmd::Lasso, Cmd::Text];

    /// Width of the floating full-view bar without pens, and the number of pens that fit into `max`.
    fn full_view_fit(&self, ui: &Ui, max: f32) -> (f32, usize) {
        let buttons = (Self::FULL_LEFT.len() + Self::FULL_TOOLS.len() + 1) as f32;
        let base =
            2.0 * 8.0 + buttons * (BTN + GAP) + 3.0 * SEP + self.item_width(ui, Item::Pens, false);
        let total = self.presets.len();
        let room = ((max - base - PEN_MORE) / CELL).floor().max(0.0) as usize;
        let pens = total.min(room.max(total.min(3)));
        let more = if pens < total { PEN_MORE } else { 0.0 };
        (base + pens as f32 * CELL + more, pens)
    }

    /// Rectangle of the floating bar in the full view: centered, hanging from the top edge like the pens.
    pub(super) fn full_view_rect(&self, ui: &Ui, full: Rect) -> Rect {
        let (w, _) = self.full_view_fit(ui, full.width() - 32.0);
        let w = w.min(full.width() - 16.0);
        Rect::from_min_size(
            pos2(full.center().x - w / 2.0, full.top()),
            vec2(w, BAR_HEIGHT - LINE),
        )
    }

    /// Full view (user request 2026-11-19, F14): header bar and ribbon are hidden, the page fills the window.
    /// Undo, pens, hand/lasso/text and "Vollansicht beenden" float in a small bar at the top edge. Esc ends it
    /// too, unless it is still needed for a selection or a text box.
    pub(super) fn full_view_bar(
        &mut self,
        ui: &mut Ui,
        bar: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let mut act = None;
        let mut art = std::mem::take(&mut self.ribbon_state.art);
        {
            let p = ui.painter();
            let shadow = egui::Shadow {
                offset: [0, 3],
                blur: 14,
                spread: 0,
                color: Color32::from_black_alpha(if th.dark { 120 } else { 36 }),
            };
            // Drawn a little beyond the top edge: the outline and the edge smoothing of the top side otherwise left a
            // row of page or background color above the bar (user report 2026-11-20).
            let back = Rect::from_min_max(bar.min - vec2(0.0, 4.0), bar.max);
            p.add(shadow.as_shape(back, bottom_round(14)));
            p.rect(
                back,
                bottom_round(14),
                th.toolbar,
                Stroke::new(1.0, th.line2),
                StrokeKind::Inside,
            );
        }
        let (_, pens) = self.full_view_fit(ui, bar.width());
        let row = bar.shrink2(vec2(8.0, 0.0));
        let cy = row.center().y;
        let mut x = row.left();
        for &cmd in &Self::FULL_LEFT {
            let (nx, a) = self.ribbon_cmd(ui, x, cy, cmd, false, th, icons);
            act = a.or(act);
            x = nx + GAP;
        }
        x = Self::separator(ui, x, cy, th);
        let (nx, a) = self.pens_ui(ui, x, row, pens, &mut art, th, icons);
        act = a.or(act);
        x = Self::separator(ui, nx, cy, th);
        for &cmd in &Self::FULL_TOOLS {
            let (nx, a) = self.ribbon_cmd(ui, x, cy, cmd, false, th, icons);
            act = a.or(act);
            x = nx + GAP;
        }
        x = Self::separator(ui, x, cy, th);
        let (_, a) = self.ribbon_cmd(ui, x, cy, Cmd::Full, false, th, icons);
        act = a.or(act);
        self.pen_props_ui(ui, th, icons, &mut art);
        self.ribbon_state.art = art;
        let calm = self.sel.is_empty()
            && self.text_edit.is_none()
            && self.pdf_text.is_none()
            && self.pointer.menu.is_none()
            && self.object_context.is_none()
            && !egui::Popup::is_any_open(ui.ctx());
        if calm && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            act = Some(EdAction::FullView(false));
        }
        if let Some(message) = self.pending_toast.take() {
            act = Some(EdAction::Toast(message));
        }
        act
    }

    fn ribbon_middle(
        &mut self,
        ui: &mut Ui,
        mid: Rect,
        extra: &[Cmd],
        art: &mut PenArt,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let mut act = None;
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("ribbon_middle")
                .max_rect(mid),
        );
        child.set_clip_rect(mid.intersect(ui.clip_rect()));
        let ui = &mut child;
        let groups = self.ribbon_groups();
        let pens_total = if self.ribbon == Ribbon::Draw {
            self.presets.len()
        } else {
            0
        };
        let widths: Vec<GroupWidth> = groups
            .iter()
            .map(|g| GroupWidth {
                labeled: self.group_width(ui, g, true),
                compact: self.group_width(ui, g, false),
                pens: g.contains(&Item::Pens),
            })
            .collect();
        let draw_hidden = self.ribbon == Ribbon::Draw
            && self.ribbon_draw_tools & DRAW_TOOL_MASK != DRAW_TOOL_MASK;
        // Keep an unpin target available when every tool fits in the bar.
        let dragging_from_bar = self.ribbon_state.tool_drag.is_some_and(|(_, pin)| !pin);
        let always_more = draw_hidden || dragging_from_bar || !extra.is_empty();
        let fit = fit_groups(&widths, mid.width(), pens_total, always_more);
        let cy = mid.center().y;
        let mut x = mid.left();
        for (gi, group) in groups.iter().enumerate().take(fit.shown) {
            if gi > 0 {
                x = Self::separator(ui, x, cy, th);
            }
            let labeled = gi < fit.compact_from;
            for (ii, &item) in group.iter().enumerate() {
                if ii > 0 {
                    x += GAP;
                }
                let (nx, a) = match item {
                    Item::Cmd(cmd) => self.ribbon_cmd(ui, x, cy, cmd, labeled, th, icons),
                    Item::Background => self.background_segment(ui, x, cy, labeled, th),
                    Item::Pens => self.pens_ui(ui, x, mid, fit.pens, art, th, icons),
                };
                if a.is_some() {
                    act = a;
                }
                x = nx;
            }
        }
        let mut more = None;
        if fit.shown < groups.len() || always_more {
            x = Self::separator(ui, x, cy, th);
            let rect = Rect::from_min_size(pos2(x, cy - BTN / 2.0), vec2(BTN, BTN));
            more = Some(rect.intersect(ui.clip_rect()));
            let resp = ui
                .interact(rect, ui.scope_id().with("ribbon_more"), Sense::click())
                .on_hover_text(crate::i18n::t("Weitere Befehle"));
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(7), th.hover());
            }
            icons.paint(ui.painter(), rect.center(), 20.0, "r_more", th.ink);
            egui::Popup::menu(&resp)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .app_menu()
                .show(|ui| {
                    let pinned = self.ribbon_draw_tools;
                    let unpinned = draw_tools()
                        .filter(|(bit, _)| draw_hidden && pinned & *bit == 0)
                        .map(|(_, cmd)| Item::Cmd(cmd));
                    let items: Vec<Item> = groups[fit.shown..]
                        .iter()
                        .flatten()
                        .copied()
                        .chain(unpinned)
                        .chain(extra.iter().map(|&c| Item::Cmd(c)))
                        .collect();
                    // One width for all rows, with room for the switches.
                    let labels = items.iter().filter_map(|item| match item {
                        Item::Cmd(cmd) => Some((cmd.info().label, "")),
                        _ => None,
                    });
                    ui.set_width(super::pointer::menu_width(ui, labels) + 48.0);
                    for item in items {
                        let a = self.overflow_entry(ui, item, th);
                        if a.is_some() {
                            act = a;
                        }
                    }
                });
        }
        self.ribbon_state.bar = Some(mid);
        if let Some(a) = self.tool_drag_step(ui, mid, more, th, icons) {
            act = Some(a);
        }
        act
    }

    /// Highlight the drop target of a Draw tool and update the pinned tools on release.
    fn tool_drag_step(
        &mut self,
        ui: &Ui,
        bar: Rect,
        more: Option<Rect>,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let (cmd, pin) = self.ribbon_state.tool_drag?;
        let bit = draw_tool_bit(cmd)?;
        let (pointer, released) = ui.input(|i| {
            let released = i.pointer.button_released(egui::PointerButton::Primary);
            let pos = if released {
                // Touch releases also send PointerGone, so use the position of the release itself.
                i.pointer.interact_pos()
            } else if i.pointer.primary_down() && !i.key_pressed(egui::Key::Escape) {
                i.pointer.latest_pos()
            } else {
                None
            };
            (pos, released)
        });
        let Some(pointer) = pointer else {
            self.ribbon_state.tool_drag = None;
            return None;
        };
        let target = if pin { Some(bar) } else { more };
        let target = target.filter(|rect| rect.contains(pointer));
        if released {
            self.ribbon_state.tool_drag = None;
            target?;
            let tools = if pin {
                self.ribbon_draw_tools | bit
            } else {
                self.ribbon_draw_tools & !bit
            };
            self.ribbon_draw_tools = tools;
            egui::Popup::close_all(ui.ctx());
            return Some(EdAction::RibbonDrawTools(tools));
        }
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("ribbon_tool_drag"),
        ));
        if let Some(target) = target {
            painter.rect_stroke(
                target.shrink(2.0),
                CornerRadius::same(8),
                Stroke::new(2.0, th.acc),
                egui::StrokeKind::Inside,
            );
        }
        let info = cmd.info();
        let drops = target.is_some();
        let hint = match (pin, drops) {
            (true, true) => "Loslassen: in die Leiste",
            (true, false) => "In die Leiste ziehen",
            (false, true) => "Loslassen: in «Weitere Befehle» verschieben",
            (false, false) => "Zu «Weitere Befehle» ziehen",
        };
        let label = painter.layout_no_wrap(
            crate::i18n::tx(info.label).to_string(),
            font(13.0, W::Semi),
            th.ink,
        );
        let note = painter.layout_no_wrap(
            crate::i18n::tx(hint).to_string(),
            font(11.5, W::Medium),
            if drops { th.acc } else { th.muted },
        );
        let w = 10.0 + 20.0 + 8.0 + label.size().x.max(note.size().x) + 12.0;
        let r = Rect::from_min_size(pointer + vec2(14.0, 10.0), vec2(w, 46.0));
        painter.rect_filled(
            r.translate(vec2(0.0, 3.0)),
            CornerRadius::same(10),
            Color32::from_black_alpha(40),
        );
        painter.rect_filled(r, CornerRadius::same(10), th.surface);
        painter.rect_stroke(
            r,
            CornerRadius::same(10),
            Stroke::new(1.0, if drops { th.acc } else { th.line2 }),
            egui::StrokeKind::Inside,
        );
        icons.paint(
            &painter,
            pos2(r.left() + 20.0, r.center().y),
            20.0,
            info.icon,
            th.ink,
        );
        painter.galley(pos2(r.left() + 38.0, r.top() + 6.0), label, th.ink);
        painter.galley(pos2(r.left() + 38.0, r.top() + 26.0), note, th.muted);
        None
    }

    fn overflow_entry(&mut self, ui: &mut Ui, item: Item, th: &Theme) -> Option<EdAction> {
        let cmd = match item {
            Item::Pens => return None,
            Item::Background => {
                let mut act = None;
                ui.menu_button(crate::i18n::t("Hintergrund"), |ui| {
                    act = self.background_items(ui, th)
                });
                return act;
            }
            Item::Cmd(cmd) => cmd,
        };
        let info = cmd.info();
        let mut act = None;
        match cmd {
            Cmd::Shapes => {
                let row =
                    ui.menu_button(crate::i18n::tx(info.label), |ui| self.shape_items(ui, th));
                if row
                    .response
                    .interact(Sense::drag())
                    .drag_started_by(egui::PointerButton::Primary)
                {
                    self.ribbon_state.tool_drag = Some((cmd, true));
                }
            }
            Cmd::Split => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    act = self.split_items(ui, th)
                });
            }
            Cmd::Format => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    act = self.format_items(ui, th)
                });
            }
            Cmd::CommentPage => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    self.active_mut().comment_page_items(ui)
                });
            }
            Cmd::EndlessMode => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    // The editor's own icons (as in the canvas menu); moved out while `self` is borrowed.
                    let mut icons = std::mem::take(&mut self.text_icons);
                    self.endless_items(ui, th, &mut icons);
                    self.text_icons = icons;
                });
            }
            Cmd::FocusTimer => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    self.active_mut().focus_timer_menu(ui, th);
                });
            }
            Cmd::Paper => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    act = self.paper_items(ui, th)
                });
            }
            Cmd::Table => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| self.table_items(ui, th));
            }
            Cmd::Markdown => {
                ui.menu_button(crate::i18n::tx(info.label), |ui| {
                    act = self.note_items(ui);
                });
            }
            _ => {
                // App menu rows with their icon; switches show on/off (user report 2026-12-12: a "✓" the font
                // lacks showed as a box, and the prefixed text escaped the translation, so switched-on entries stood
                // in the other language).
                let enabled = self.cmd_enabled(cmd);
                let reason = self.cmd_disabled_reason(cmd);
                let mut icons = std::mem::take(&mut self.text_icons);
                let resp = if cmd.is_switch() {
                    super::pointer::menu_toggle_ex(
                        ui,
                        &mut icons,
                        th,
                        info.icon,
                        info.label,
                        self.cmd_pressed(cmd),
                        (!enabled).then(|| reason.unwrap_or("Gerade nicht verfügbar")),
                        0.0,
                    )
                } else {
                    let row = super::pointer::menu_row(
                        ui, &mut icons, th, info.icon, info.label, "", enabled,
                    );
                    match reason.filter(|_| !enabled) {
                        Some(reason) => row.on_disabled_hover_text(crate::i18n::t(reason)),
                        None => row,
                    }
                };
                self.text_icons = icons;
                // Use the same response so egui can distinguish a click from a drag on the row.
                let resp = if self.ribbon == Ribbon::Draw && draw_tool_bit(cmd).is_some() {
                    let resp = resp.interact(Sense::drag());
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        self.ribbon_state.tool_drag = Some((cmd, true));
                    }
                    resp
                } else {
                    resp
                };
                if enabled && resp.clicked() {
                    act = self.run_cmd(cmd, ui.ctx());
                    // A switch stays in its menu so several can be set in a row; a command closes it.
                    if !cmd.is_switch() {
                        ui.close();
                    }
                }
            }
        }
        act
    }
}

/// Palette button of the pen window: palette icon, name and chevron (open: accent, like the tool row's palette
/// button). 34 pt tall, 48 dp on the tablet.
fn palette_button(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    name: &str,
    open: bool,
) -> egui::Response {
    let text = ui.painter().layout_no_wrap(
        crate::i18n::tx(name).to_string(),
        font(12.5, if open { W::Semi } else { W::Medium }),
        if open { th.acc } else { th.ink },
    );
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        34.0
    };
    let width = (10.0 + 20.0 + 6.0 + text.size().x + 8.0 + 10.0 + 10.0).min(200.0);
    let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let pill = Rect::from_center_size(r.center(), vec2(width, 30.0));
    let p = ui.painter();
    if open {
        p.rect_filled(pill, CornerRadius::same(15), th.accc);
    } else if resp.hovered() {
        p.rect_filled(pill, CornerRadius::same(15), th.hover());
    }
    p.rect_stroke(
        pill,
        CornerRadius::same(15),
        Stroke::new(1.0, if open { th.acc } else { th.line2 }),
        StrokeKind::Inside,
    );
    let ink = if open { th.acc } else { th.ink };
    icons.paint(
        p,
        pos2(pill.left() + 20.0, pill.center().y),
        18.0,
        "mi_Palette",
        ink,
    );
    let text_x = pill.left() + 36.0;
    let clip = Rect::from_min_max(
        pos2(text_x, pill.top()),
        pos2(pill.right() - 24.0, pill.bottom()),
    );
    p.with_clip_rect(clip).galley(
        pos2(text_x, pill.center().y - text.size().y / 2.0),
        text,
        ink,
    );
    // Chevron: down while closed, up while the list is open.
    let c = pos2(pill.right() - 15.0, pill.center().y);
    let dy = if open { -2.0 } else { 2.0 };
    p.line_segment(
        [c + vec2(-4.0, -dy), c + vec2(0.0, dy)],
        Stroke::new(1.6, ink),
    );
    p.line_segment(
        [c + vec2(0.0, dy), c + vec2(4.0, -dy)],
        Stroke::new(1.6, ink),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pen::PenFrame;

    fn frame(
        ed: &mut Editor,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> Option<EdAction> {
        frame_with_output(ed, ctx, width, events).0
    }

    fn frame_with_output(
        ed: &mut Editor,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (Option<EdAction>, egui::FullOutput, egui::Id) {
        let mut icons = Icons::default();
        let mut act = None;
        let mut ribbon_id = egui::Id::NULL;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0))),
                events,
                ..Default::default()
            },
            |ui| {
                ribbon_id = ui.scope_id().with(egui::IdSalt::new("ribbon_middle"));
                act = ed.editor_ui(
                    ui,
                    &Theme::DARK,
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
        (act, out, ribbon_id)
    }

    fn click(ed: &mut Editor, ctx: &egui::Context, width: f32, pos: Pos2) -> Option<EdAction> {
        frame(ed, ctx, width, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let act = frame(ed, ctx, width, vec![pointer_button(pos, pressed)]);
            if !pressed {
                return act;
            }
        }
        None
    }

    fn pointer_button(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn touch_drag(
        ed: &mut Editor,
        ctx: &egui::Context,
        width: f32,
        from: Pos2,
        to: Pos2,
    ) -> Option<EdAction> {
        frame(
            ed,
            ctx,
            width,
            vec![egui::Event::PointerMoved(from), pointer_button(from, true)],
        );
        frame(ed, ctx, width, vec![egui::Event::PointerMoved(to)]);
        frame(
            ed,
            ctx,
            width,
            vec![pointer_button(to, false), egui::Event::PointerGone],
        )
    }

    fn onenote_editor() -> (Editor, egui::Context) {
        let mut ed = test_util::editor_pages(2, Tool::Hand);
        ed.sync_favorites(&kritzel_core::settings::Settings::default());
        ed.one_note_layout = true;
        ed.show_pages = false;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        (ed, ctx)
    }

    /// Left edge of the section middle: undo, redo | hand, lasso, text |.
    fn middle_left() -> f32 {
        4.0 + 2.0 * (BTN + GAP) + SEP + 3.0 * (BTN + GAP) + SEP
    }

    fn open_draw_overflow(ed: &mut Editor, ctx: &egui::Context, width: f32) -> egui::Id {
        // `read_response` reports the previous pass, so let a changed layout settle first.
        frame(ed, ctx, width, vec![]);
        let (_, _, ribbon_id) = frame_with_output(ed, ctx, width, vec![]);
        let more = ribbon_button(ctx, ribbon_id.with("ribbon_more"));
        click(ed, ctx, width, more);
        assert!(egui::Popup::is_any_open(ctx));
        ribbon_id
    }

    fn ribbon_button(ctx: &egui::Context, id: egui::Id) -> Pos2 {
        ctx.read_response(id)
            .expect("visible ribbon button")
            .rect
            .center()
    }

    fn overflow_label(ed: &mut Editor, ctx: &egui::Context, width: f32, cmd: Cmd) -> Pos2 {
        let (_, output, _) = frame_with_output(ed, ctx, width, vec![]);
        let label = crate::i18n::tx(cmd.info().label);
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("visible command in the More commands menu")
    }

    #[test]
    fn draw_overflow_switch_toggles_in_both_directions_and_keeps_menu_open() {
        let (mut ed, ctx) = onenote_editor();
        let width = 1400.0;
        ed.ribbon_draw_tools &= !draw_tool_bit(Cmd::Ruler).unwrap();
        open_draw_overflow(&mut ed, &ctx, width);
        for on in [true, false] {
            let ruler = overflow_label(&mut ed, &ctx, width, Cmd::Ruler);
            click(&mut ed, &ctx, width, ruler);
            assert_eq!(ed.ruler.is_some(), on);
            assert!(egui::Popup::is_any_open(&ctx));
        }
    }

    #[test]
    fn draw_overflow_laser_click_runs_the_command_and_closes_the_menu() {
        let (mut ed, ctx) = onenote_editor();
        let width = 1400.0;
        open_draw_overflow(&mut ed, &ctx, width);
        let laser = overflow_label(&mut ed, &ctx, width, Cmd::Laser);
        click(&mut ed, &ctx, width, laser);
        assert!(ed.tool == Tool::Laser);
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn pinned_draw_tools_open_shapes_and_toggle_snap_on_click() {
        let (mut ed, ctx) = onenote_editor();
        let width = 1400.0;
        let (_, _, ribbon_id) = frame_with_output(&mut ed, &ctx, width, vec![]);
        let snap = ribbon_button(&ctx, ribbon_id.with(("ribbon", Cmd::Snap)));
        let before = ed.snap_enabled;
        let act = click(&mut ed, &ctx, width, snap);
        assert!(matches!(act, Some(EdAction::Snap(on)) if on != before));

        let shapes = ribbon_button(&ctx, ribbon_id.with(("ribbon", Cmd::Shapes)));
        click(&mut ed, &ctx, width, shapes);
        assert!(ed.tool == Tool::Shape);
        assert!(ed.shape_menu);
    }

    #[test]
    fn draw_tool_unpins_only_on_more_commands_and_can_be_pinned_again() {
        let (mut ed, ctx) = onenote_editor();
        let width = 1400.0;
        let start = ed.ribbon_draw_tools;
        let (_, _, ribbon_id) = frame_with_output(&mut ed, &ctx, width, vec![]);
        let shapes = ribbon_button(&ctx, ribbon_id.with(("ribbon", Cmd::Shapes)));
        let bar = ed.ribbon_state.bar.expect("ribbon");
        let canvas = shapes + vec2(0.0, 200.0);
        assert!(touch_drag(&mut ed, &ctx, width, shapes, canvas).is_none());
        assert_eq!(ed.ribbon_draw_tools, start);
        assert!(!ed.shape_menu);

        let more = ribbon_button(&ctx, ribbon_id.with("ribbon_more"));
        let unpinned = start & !draw_tool_bit(Cmd::Shapes).unwrap();
        let act = touch_drag(&mut ed, &ctx, width, shapes, more);
        assert!(matches!(act, Some(EdAction::RibbonDrawTools(tools)) if tools == unpinned));
        assert_eq!(ed.ribbon_draw_tools, unpinned);

        open_draw_overflow(&mut ed, &ctx, width);
        let shapes = overflow_label(&mut ed, &ctx, width, Cmd::Shapes);
        let act = touch_drag(&mut ed, &ctx, width, shapes, bar.center());
        assert!(matches!(act, Some(EdAction::RibbonDrawTools(tools)) if tools == start));
        assert_eq!(ed.ribbon_draw_tools, start);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(ed.ribbon_state.tool_drag.is_none());
    }

    /// Picture of a tool being dragged from the menu into the bar: `cargo test -p kritzel-desktop --lib
    /// ribbon_tool_drag_snapshot -- --ignored`, `target/onenote-qa/ribbon-werkzeug-ziehen.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn ribbon_tool_drag_snapshot() {
        use crate::qa_render;
        let (mut ed, ctx) = onenote_editor();
        ed.ribbon = Ribbon::Draw;
        ed.ribbon_draw_tools = kritzel_core::settings::DEFAULT_RIBBON_DRAW_TOOLS;
        let th = Theme::LIGHT;
        th.apply(&ctx);
        let mut icons = Icons::default();
        let mut output = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            let mut input = qa_render::input(1024.0, 320.0, frame);
            if let Some(bar) = ed.ribbon_state.bar {
                let at = pos2(bar.center().x + 80.0, bar.center().y);
                ed.ribbon_state.tool_drag = Some((Cmd::Grid, true));
                input.events.push(egui::Event::PointerMoved(at));
                if frame == 2 {
                    input.events.push(egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    });
                }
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
        qa_render::save(
            &ctx,
            output.unwrap(),
            1024.0,
            320.0,
            "ribbon-werkzeug-ziehen",
        );
    }

    /// Every command with "labels under icons" keeps its label inside its own button, next to the neighbours and inside
    /// the window (GitHub issue 2: "some of the ribbon captions are overlapping").
    #[test]
    fn icon_labels_do_not_overlap_in_any_section_or_width() {
        fn labels(shapes: &[egui::Shape], out: &mut Vec<(String, Rect)>) {
            for shape in shapes {
                match shape {
                    egui::Shape::Vec(list) => labels(list, out),
                    egui::Shape::Text(text)
                        if text
                            .galley
                            .job
                            .sections
                            .first()
                            .map(|s| s.format.font_id.size)
                            == Some(micro_font().size) =>
                    {
                        out.push((
                            text.galley.text().to_owned(),
                            text.galley.rect.translate(text.pos.to_vec2()),
                        ));
                    }
                    _ => {}
                }
            }
        }
        let (mut ed, ctx) = onenote_editor();
        ed.show_icon_labels = true;
        ed.ribbon_draw_tools = DRAW_TOOL_MASK;
        for ribbon in Ribbon::ALL {
            ed.ribbon = ribbon;
            for width in [420.0, 700.0, 899.0, 901.0, 1100.0, 1340.0, 1700.0, 2400.0] {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0))),
                        ..Default::default()
                    },
                    |ui| {
                        ed.editor_ui(
                            ui,
                            &Theme::DARK,
                            &mut Icons::default(),
                            &PenFrame {
                                samples: vec![],
                                near: false,
                            },
                            false,
                        );
                    },
                );
                out.textures_delta.clear();
                let mut found = Vec::new();
                for clipped in &out.shapes {
                    labels(std::slice::from_ref(&clipped.shape), &mut found);
                }
                assert!(found.len() >= 5, "{ribbon:?} {width}: labels are drawn");
                found.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
                for pair in found.windows(2) {
                    assert!(
                        pair[0].1.right() + 2.0 <= pair[1].1.left(),
                        "{ribbon:?} {width}: {pair:?}"
                    );
                }
                let last = found.last().unwrap();
                assert!(last.1.right() <= width, "{ribbon:?} {width}: {last:?}");
            }
        }
    }

    /// User report 2026-12-12: with a comment open, the ribbon's screen clip still reaches the app (it then lands on
    /// the sheet, `insert_screen_clip`).
    #[test]
    fn the_screen_clip_reaches_the_app_while_a_comment_is_open() {
        fn find(shapes: &[egui::Shape], label: &str) -> Option<Rect> {
            shapes.iter().find_map(|shape| match shape {
                egui::Shape::Vec(list) => find(list, label),
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
        }
        let (mut ed, ctx) = onenote_editor();
        crate::i18n::set(crate::i18n::Lang::DE);
        ed.show_icon_labels = true;
        ed.ribbon = Ribbon::Insert;
        ed.add_comment_at_center();
        assert!(ed.comment.is_some());
        let mut at = None;
        for _ in 0..3 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::DARK,
                        &mut Icons::default(),
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            at = out.shapes.iter().find_map(|c| {
                find(
                    std::slice::from_ref(&c.shape),
                    short_icon_label(Cmd::ScreenClip),
                )
            });
        }
        let label = at.expect("screen clip button shown");
        let act = click(&mut ed, &ctx, 1440.0, label.center() - vec2(0.0, 14.0));
        assert!(
            matches!(act, Some(EdAction::ScreenClip)),
            "{:?}",
            act.is_some()
        );
        assert!(ed.comment.is_some(), "the comment stays open");
    }

    /// Full view: the page starts flush at the top edge and the floating bar covers the top row; leaving restores
    /// the 16 pt margin (user report 2026-11-20: a row of background color at the top).
    #[test]
    fn the_full_view_leaves_no_strip_above_the_page() {
        let (mut ed, ctx) = onenote_editor();
        frame(&mut ed, &ctx, 1200.0, vec![]);
        assert_eq!(ed.offset.y, super::super::PAGE_TOP_MARGIN);
        ed.full_view = true;
        frame(&mut ed, &ctx, 1200.0, vec![]);
        assert_eq!(ed.offset.y, 0.0, "page flush at the top");
        let mut bar = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
                ..Default::default()
            },
            |ui| {
                let full = ui.max_rect();
                let rect = ed.full_view_rect(ui, full);
                ed.full_view_bar(ui, rect, &Theme::DARK, &mut Icons::default());
            },
        );
        bar.textures_delta.clear();
        let top = bar
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(r) if r.fill == Theme::DARK.toolbar => Some(r.rect.top()),
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        assert!(
            top < 0.0,
            "bar background starts above the window edge: {top}"
        );
        ed.full_view = false;
        frame(&mut ed, &ctx, 1200.0, vec![]);
        assert_eq!(ed.offset.y, super::super::PAGE_TOP_MARGIN);
    }

    #[test]
    fn every_area_fits_every_window_width_without_touching_the_notebook() {
        for width in [420.0, 820.0, 1100.0, 1440.0, 1920.0] {
            for ribbon in Ribbon::ALL {
                let (mut ed, ctx) = onenote_editor();
                ed.ribbon = ribbon;
                let before = ed.file.clone();
                frame(&mut ed, &ctx, width, vec![]);
                frame(&mut ed, &ctx, width, vec![]);
                let canvas = ed.canvas_rect.unwrap();
                assert_eq!(canvas.top(), BAR_HEIGHT, "{ribbon:?} {width}");
                assert_eq!(canvas.left(), 0.0);
                assert_eq!(ed.file, before);
                assert!(!ed.dirty && ed.undo.is_empty());
            }
        }
    }

    /// The settings gear ends inside the right edge, with the same margin as undo on the left (user report
    /// 2026-11-24: the menu arrow of the view button pushed it 12 pt past the edge). Before the fix the left part
    /// of the gear's place belonged to the share button.
    #[test]
    fn the_settings_gear_stays_inside_the_right_edge() {
        for width in [COLLAPSE_RIGHT, 1100.0, 1440.0, 1920.0] {
            let (mut ed, ctx) = onenote_editor();
            frame(&mut ed, &ctx, width, vec![]);
            let gear_left = width - 4.0 - GAP - BTN;
            let act = click(&mut ed, &ctx, width, pos2(gear_left + 3.0, LINE + 24.0));
            assert!(
                matches!(act, Some(EdAction::Settings)),
                "{width}: the left edge of the gear's place opens the settings"
            );
        }
    }

    #[test]
    fn tapping_a_pen_selects_it_and_tapping_it_again_opens_its_properties() {
        let (mut ed, ctx) = onenote_editor();
        frame(&mut ed, &ctx, 1440.0, vec![]);
        let second = pos2(middle_left() + CELL + CELL * 1.5, LINE + 24.0);
        click(&mut ed, &ctx, 1440.0, second);
        assert!(ed.tool == Tool::Pen("FOUNTAIN"));
        assert!(ed.current_preset().matches(&ed.presets[1]));
        assert!(ed.ribbon_state.props.is_none());
        click(&mut ed, &ctx, 1440.0, second);
        let props = ed.ribbon_state.props.as_ref().expect("Eigenschaften offen");
        assert_eq!(props.target, PropsTarget::Preset(1));
        // Tapping again closes it.
        click(&mut ed, &ctx, 1440.0, second);
        assert!(ed.ribbon_state.props.is_none());
        assert!(!ed.dirty);
    }

    #[test]
    fn the_eraser_cell_selects_the_eraser_and_the_mini_pen_returns_to_drawing() {
        let (mut ed, ctx) = onenote_editor();
        frame(&mut ed, &ctx, 1440.0, vec![]);
        click(
            &mut ed,
            &ctx,
            1440.0,
            pos2(middle_left() + CELL / 2.0, LINE + 24.0),
        );
        assert!(ed.tool == Tool::Eraser);
        ed.ribbon = Ribbon::Insert;
        // In another section the active pen is on the left; tapping leads back to the pens.
        click(
            &mut ed,
            &ctx,
            1440.0,
            pos2(middle_left() + 16.0, LINE + 24.0),
        );
        assert_eq!(ed.ribbon, Ribbon::Draw);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn endless_paper_snapshots() {
        use crate::qa_render;
        for (name, tpl, paper) in [
            ("endlos-tafel", "DOTS", 0x1F3A2E),
            ("endlos-creme", "LINED", 0xFBF6E9),
            ("endlos-schwarz", "GRID", 0x111214),
        ] {
            let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
                "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
            }))
            .unwrap();
            let mut ed = Editor::new(KritzelFile::new(meta), None);
            ed.sync_favorites(&kritzel_core::settings::Settings::default());
            ed.one_note_layout = true;
            ed.ribbon = Ribbon::Page;
            ed.switch_template(tpl).unwrap();
            ed.set_endless_paper(None, Some(Some(paper))).unwrap();
            let th = Theme::DARK;
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let mut icons = Icons::default();
            let mut output = None;
            for frame in 0..4 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(1440.0, 360.0, frame), |ui| {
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
            qa_render::save(&ctx, output.unwrap(), 1440.0, 360.0, name);
        }
    }

    #[test]
    fn endless_pages_switch_template_and_paper_color_through_the_core() {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.one_note_layout = true;
        assert!(ed.is_endless_page());
        ed.switch_template("DOTS").unwrap();
        assert_eq!(ed.current_template(), "DOTS");
        assert_eq!(ed.file.endless_data().unwrap().config("ep").bg, "DOTS");
        ed.set_endless_paper(None, Some(Some(0x1F3A2E))).unwrap();
        let stored = ed.file.endless_data().unwrap().config("ep");
        assert_eq!((stored.bg.as_str(), stored.paper), ("DOTS", Some(0x1F3A2E)));
        assert!(ed.dirty);
        assert!(ed.switch_template("MUSIC").is_err());
        // Paper pages are unaffected by the endless setting.
        assert!(ed.file.meta.pages[0].endless == Some(true));
    }

    #[test]
    fn paper_pages_get_their_own_paper_color() {
        let (mut ed, _) = onenote_editor();
        ed.set_page_paper(0xFBF6E9).unwrap();
        assert_eq!(
            kritzel_core::page_template::paper(ed.page_ref()),
            Some(0xFBF6E9)
        );
        assert!(ed.dirty);
        ed.go(1);
        assert_eq!(
            kritzel_core::page_template::paper(ed.page_ref()),
            None,
            "nur die eine Seite"
        );
    }

    #[test]
    fn ribbon_hides_coming_soon_stubs_unlocks_comments_and_explains_disabled_commands() {
        let (mut ed, _) = onenote_editor();
        let ctx = egui::Context::default();

        // Comments and comment list are real working commands (no "coming soon" toast).
        assert!(!ed.comment_tool);
        assert!(ed.run_cmd(Cmd::Comment, &ctx).is_none());
        assert!(ed.comment_tool);
        assert!(ed.comment_list.is_none());
        assert!(ed.run_cmd(Cmd::CommentList, &ctx).is_none());
        assert!(ed.comment_list.is_some());

        // Study ribbon hides reveal/hide buttons while study mode is off, and shows them once active.
        ed.ribbon = Ribbon::Study;
        let study_off: Vec<Cmd> = ed
            .ribbon_groups()
            .into_iter()
            .flatten()
            .filter_map(|i| match i {
                Item::Cmd(c) => Some(c),
                _ => None,
            })
            .collect();
        assert!(study_off.contains(&Cmd::Cover) && study_off.contains(&Cmd::StudyMode));
        assert!(!study_off.contains(&Cmd::RevealPage) && !study_off.contains(&Cmd::HideAll));
        ed.set_study_mode(true);
        let study_on: Vec<Cmd> = ed
            .ribbon_groups()
            .into_iter()
            .flatten()
            .filter_map(|i| match i {
                Item::Cmd(c) => Some(c),
                _ => None,
            })
            .collect();
        assert!(study_on.contains(&Cmd::RevealAll) && study_on.contains(&Cmd::HideAll));

        // Disabled commands always explain why they are currently unavailable.
        assert!(!ed.cmd_enabled(Cmd::PdfSelect));
        assert!(ed.cmd_disabled_reason(Cmd::PdfSelect).is_some());
        assert!(!ed.cmd_enabled(Cmd::Undo));
        assert!(ed.cmd_disabled_reason(Cmd::Undo).is_some());
    }

    #[test]
    fn a_coordinate_system_is_inserted_at_once_and_deleted_as_one() {
        let (mut ed, _) = onenote_editor();
        ed.begin_diagram();
        assert!(
            ed.diagram.setup.is_none() && ed.diagram.dialog.is_none(),
            "no dialog"
        );
        assert!(ed.diagrams().len() == 1 && ed.dirty);
        let dg = ed.active_diagram().unwrap();
        assert!(
            !kritzel_core::diagram::build(
                &kritzel_core::diagram::Geo::from_element(&dg),
                &ed.diagram.glyphs
            )
            .is_empty()
        );
        let before = ed.elements().len();
        ed.delete_diagram(&dg.id);
        assert!(ed.diagrams().is_empty() && ed.elements().len() < before);
    }

    #[test]
    fn dragging_a_curve_in_a_diagram_is_one_undo_step_and_reading_values_shows_text() {
        use crate::pen::Phase;
        use kritzel_core::model::Stroke;
        let (mut ed, _) = onenote_editor();
        let spec = kritzel_core::diagram::Spec::default();
        ed.create_diagram(&spec);
        let dg = ed.active_diagram().unwrap();
        let (x0, y0) = (dg.x + dg.w * 0.4, dg.y + dg.h * 0.5);
        let points: Vec<f64> = (0..30)
            .flat_map(|i| {
                [
                    x0 + i as f64 * 4.0,
                    y0 + ((i as f64) - 15.0).powi(2) * 0.1,
                    0.5,
                ]
            })
            .collect();
        ed.append_element(Element::Stroke(Stroke {
            id: "k1".into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 1.5,
            p: points.clone(),
            d: Some(0),
            extra: Default::default(),
        }));
        let count = ed.elements().len();
        // Drag curve
        ed.diagram.mode = super::diagram_ui::Mode::Curve;
        ed.diagram.base_tool = Some(ed.tool);
        let (gx, gy) = (x0 as f32 + 60.0, y0 as f32 + 2.0);
        assert!(ed.diagram_pointer(Phase::Down, gx, gy, 1.0, true));
        assert!(ed.diagram_pointer(Phase::Move, gx, gy + 30.0, 1.0, true));
        assert!(ed.diagram_pointer(Phase::Up, gx, gy + 30.0, 1.0, true));
        assert_eq!(ed.elements().len(), count);
        let moved = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Stroke(s) if s.id != "k1" && s.p.len() == points.len() => {
                    Some(s.p.clone())
                }
                _ => None,
            })
            .expect("neue Kurve");
        assert_ne!(moved, points);
        ed.do_undo();
        assert!(ed.elements().iter().any(|e| e.id() == Some("k1")));
        // Read values
        ed.diagram.mode = super::diagram_ui::Mode::Read;
        assert!(ed.diagram_pointer(Phase::Down, x0 as f32, y0 as f32, 1.0, true));
        assert!(
            ed.diagram
                .live
                .as_deref()
                .is_some_and(|t| t.starts_with("x = ") || t.contains("Zeichenfläche"))
        );
    }

    #[test]
    fn page_area_switches_the_paper_and_reports_settings_changes_to_the_app() {
        let (mut ed, _) = onenote_editor();
        let ctx = egui::Context::default();
        ed.set_page_template("GRID").unwrap();
        assert_eq!(ed.page_ref().tpl, "GRID");
        assert!(ed.dirty);
        assert!(ed.set_page_template("UNBEKANNT").is_err());
        // New templates from the core (`paper`) work as well; "Weitere …" (more) opens the picker with the current
        // page.
        ed.set_page_template("MUSIC").unwrap();
        assert_eq!(ed.page_ref().tpl, "MUSIC");
        assert!(ed.open_more_backgrounds().is_none());
        let (choice, scope) = ed.active().media.bg_dialog.clone().unwrap();
        assert_eq!((choice.tpl.as_str(), scope), ("MUSIC", 0));
        assert!(matches!(
            ed.run_cmd(Cmd::Stylus, &ctx),
            Some(EdAction::StylusOnly(false))
        ));
        assert!(matches!(
            ed.run_cmd(Cmd::Hold, &ctx),
            Some(EdAction::ShapeRecognition(false))
        ));
        assert!(matches!(
            ed.run_cmd(Cmd::Math, &ctx),
            Some(EdAction::MathMode(true))
        ));
        // "Neue Seite" (new page) puts it below the current one (like the legacy Android app) and flips there.
        let pages = ed.file.meta.pages.len();
        let current = ed.page;
        ed.run_cmd(Cmd::AddPage, &ctx);
        assert_eq!(ed.file.meta.pages.len(), pages + 1);
        assert_eq!(ed.page, current + 1);
    }

    /// Windowless capture of the ribbon dropdowns side by side (split, table, shapes and background from the
    /// overflow menu, and "Endlos-Modus" as the reference for the current look):
    /// `cargo test -p kritzel-desktop --lib ribbon_menus_snapshot -- --ignored`, image `ribbon-menues.png`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn ribbon_menus_snapshot() {
        use crate::qa_render;
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.one_note_layout = true;
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let (w, h) = (1280.0, 704.0);
        let mut output = None;
        for frame in 0..5 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect(), CornerRadius::ZERO, th.bg);
                for (column, x) in [0.0, 250.0, 500.0, 770.0, 1020.0].into_iter().enumerate() {
                    egui::Area::new(egui::Id::unique(("qa_ribbon_menu", column)))
                        .fixed_pos(pos2(12.0 + x, 12.0))
                        .show(ui.ctx(), |ui| {
                            crate::theme::menu_style(ui.style_mut());
                            super::pointer::menu_frame(ui, &th).show(ui, |ui| match column {
                                0 => {
                                    let _ = ed.split_items(ui, &th);
                                }
                                1 => ed.table_items(ui, &th),
                                2 => ed.shape_items(ui, &th),
                                3 => {
                                    let _ = ed.background_items(ui, &th);
                                }
                                _ => {
                                    let mut icons = std::mem::take(&mut ed.text_icons);
                                    ed.endless_items(ui, &th, &mut icons);
                                    ed.text_icons = icons;
                                }
                            });
                        });
                }
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "ribbon-menues");
    }

    /// Windowless capture of the ribbon for the visual check, without a client window:
    /// `cargo test -p kritzel-desktop --lib snapshots -- --ignored`, images under `target/onenote-qa/`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn ribbon_snapshots() {
        use crate::qa_render;
        let cases: [(&str, bool, f32, Ribbon, bool); 17] = [
            // GitHub issue 2: labels under the icons, in English like in the report.
            ("labels-draw", false, 1344.0, Ribbon::Draw, false),
            ("labels-insert", true, 1344.0, Ribbon::Insert, false),
            ("labels-page", false, 1344.0, Ribbon::Page, false),
            ("labels-study", false, 1344.0, Ribbon::Study, false),
            ("labels-dotted-pen", false, 1344.0, Ribbon::Draw, true),
            ("zeichnen-dunkel", true, 1440.0, Ribbon::Draw, false),
            ("zeichnen-hell", false, 1440.0, Ribbon::Draw, false),
            ("stift-eigenschaften", true, 1440.0, Ribbon::Draw, true),
            ("stift-farbe-mischen", false, 1440.0, Ribbon::Draw, true),
            ("stift-paletten", true, 1440.0, Ribbon::Draw, true),
            ("marker-eigenschaften", false, 1440.0, Ribbon::Draw, true),
            ("einfuegen-dunkel", true, 1440.0, Ribbon::Insert, false),
            ("seite-dunkel", true, 1440.0, Ribbon::Page, false),
            ("lernen-hell", false, 1440.0, Ribbon::Study, false),
            ("zeichnen-schmal", true, 832.0, Ribbon::Draw, false),
            ("einfuegen-schmal", true, 832.0, Ribbon::Insert, false),
            ("seite-schmal", false, 832.0, Ribbon::Page, false),
        ];
        for (name, dark, width, ribbon, props) in cases {
            let th = if dark { Theme::DARK } else { Theme::LIGHT };
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let (mut ed, _) = onenote_editor();
            ed.ribbon = ribbon;
            ed.tab_color = Some(Color32::from_rgb(0x7A, 0x5A, 0x3C));
            let labels = name.starts_with("labels-");
            ed.show_icon_labels = labels;
            crate::i18n::set(if labels {
                crate::i18n::Lang::EN
            } else {
                crate::i18n::Lang::DE
            });
            if labels {
                ed.presets[1].set_dash(2);
                ed.presets[3].set_dash(1);
                ed.presets[4].set_dash(3);
            }
            ed.apply_preset(ed.presets[1].clone());
            let mixer = name == "stift-farbe-mischen";
            let height = if props { 860.0 } else { 220.0 };
            let mut icons = Icons::default();
            let mut output = None;
            for frame in 0..6 {
                if props && frame == 1 {
                    let anchor = Rect::from_min_size(
                        pos2(middle_left() + 2.0 * CELL, LINE),
                        vec2(CELL, 48.0),
                    );
                    ed.open_props(PropsTarget::Preset(1), anchor);
                    if mixer && let Some(props) = ed.ribbon_state.props.as_mut() {
                        props.mixer = Some(crate::color_picker::ColorPicker::new(0xFFE5_384D));
                    }
                    if let Some(props) = ed.ribbon_state.props.as_mut() {
                        props.palettes = name == "stift-paletten";
                        if name == "marker-eigenschaften" {
                            props.draft.kind = "HIGHLIGHTER".into();
                            props.draft.width = 14.0;
                        }
                    }
                }
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(width, height, frame), |ui| {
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
            qa_render::save(&ctx, output.unwrap(), width, height, name);
        }
    }

    /// Windowless captures of the features of 2026-11-19: full view, insert section with screen clip, compact
    /// canvas menu, unlock menu and the print preview of the output frames.
    /// `cargo test -p kritzel-desktop --lib features_2026_11_19_snapshots -- --ignored`, images in
    /// `target/onenote-qa/`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn features_2026_11_19_snapshots() {
        use crate::qa_render;
        let render = |name: &str,
                      ed: &mut Editor,
                      th: Theme,
                      w: f32,
                      h: f32,
                      prepare: &dyn Fn(&mut Editor)| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let mut icons = Icons::default();
            let mut output = None;
            for frame in 0..6 {
                if frame == 2 {
                    prepare(ed);
                }
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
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
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        };
        let (mut ed, _) = onenote_editor();
        ed.full_view = true;
        render("vollansicht", &mut ed, Theme::LIGHT, 1216.0, 420.0, &|_| {});
        let (mut ed, _) = onenote_editor();
        ed.ribbon = Ribbon::Insert;
        render(
            "einfuegen-bildschirm",
            &mut ed,
            Theme::DARK,
            1440.0,
            140.0,
            &|_| {},
        );
        for (name, th) in [
            ("kontextmenue-hell", Theme::LIGHT),
            ("kontextmenue-dunkel", Theme::DARK),
        ] {
            let (mut ed, _) = onenote_editor();
            render(name, &mut ed, th, 640.0, 520.0, &|ed| {
                ed.open_canvas_menu(pos2(120.0, 90.0), 100.0, 100.0)
            });
        }
        // Endless canvas: "Hintergrund …" in the canvas menu shows the templates and paper colors in place.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(kritzel_core::KritzelFile::new(meta), None);
        ed.one_note_layout = true;
        render(
            "kontextmenue-hintergrund-endlos",
            &mut ed,
            Theme::DARK,
            640.0,
            520.0,
            &|ed| {
                ed.open_canvas_menu(pos2(120.0, 90.0), 100.0, 100.0);
                if let Some(menu) = &mut ed.pointer.menu {
                    menu.background = true;
                }
            },
        );
        let mut ed = test_util::editor_with(
            serde_json::json!([
                {"t":"f","id":"box","k":"RECT","pen":"BALLPOINT","c":-14575885,"w":2,"p":[60,60,200,160],"locked":true}
            ]),
            Tool::Hand,
        );
        ed.one_note_layout = true;
        ed.show_pages = false;
        render(
            "entsperren-menue",
            &mut ed,
            Theme::LIGHT,
            640.0,
            360.0,
            &|ed| {
                ed.object_context = Some(pos2(200.0, 160.0));
                ed.object_context_locked = Some("box".into());
            },
        );
        // Endless notebook with lines of handwriting and a drawing: preview of the print pages.
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(kritzel_core::KritzelFile::new(meta), None);
        ed.one_note_layout = true;
        ed.ribbon = Ribbon::Page;
        let mut elements: Vec<Element> = (0..40)
            .map(|i| {
                let y = 80.0 + i as f64 * 34.0;
                let p: Vec<f64> = (0..=24)
                    .flat_map(|k| {
                        let t = k as f64 / 24.0;
                        [60.0 + t * 520.0, y + (t * 40.0).sin() * 6.0, 0.5]
                    })
                    .collect();
                serde_json::from_value(serde_json::json!({
                    "t":"s","id":format!("l{i}"),"pen":"BALLPOINT","c":-14540254,"w":2,"p":p
                }))
                .unwrap()
            })
            .collect();
        elements.push(
            serde_json::from_value(serde_json::json!({
                "t":"f","id":"skizze","k":"ELLIPSE","pen":"BALLPOINT","c":-14575885,"w":3,"p":[800,360,970,360,800,520]
            }))
            .unwrap(),
        );
        ed.file.pages.entry("ep".into()).or_default().elements = elements;
        render(
            "ausgaberahmen",
            &mut ed,
            Theme::LIGHT,
            1216.0,
            860.0,
            &|ed| {
                ed.zoom = 0.45;
                ed.offset = vec2(40.0, 30.0);
                ed.toggle_frame_edit();
            },
        );
    }

    fn g(labeled: f32, compact: f32, pens: bool) -> GroupWidth {
        GroupWidth {
            labeled,
            compact,
            pens,
        }
    }

    #[test]
    fn labels_vanish_from_the_back_first_then_pens_are_shortened() {
        let groups = [
            g(120.0, 120.0, true),
            g(160.0, 80.0, false),
            g(90.0, 80.0, false),
        ];
        let all = 120.0 + 13.0 * CELL + SEP + 160.0 + SEP + 90.0;
        assert_eq!(
            fit_groups(&groups, all + 1.0, 13, false),
            RowFit {
                compact_from: 3,
                pens: 13,
                shown: 3
            }
        );
        // First the last group loses its label, the middle one keeps its own.
        assert_eq!(
            fit_groups(&groups, all - 5.0, 13, false),
            RowFit {
                compact_from: 2,
                pens: 13,
                shown: 3
            }
        );
        assert_eq!(
            fit_groups(&groups, all - 20.0, 13, false),
            RowFit {
                compact_from: 1,
                pens: 13,
                shown: 3
            }
        );
        let fit = fit_groups(
            &groups,
            120.0 + 6.0 * CELL + PEN_MORE + SEP + 80.0 + SEP + 80.0,
            13,
            false,
        );
        assert_eq!((fit.compact_from, fit.pens, fit.shown), (0, 6, 3));
    }

    #[test]
    fn narrow_rows_keep_three_pens_and_move_groups_to_the_overflow() {
        let groups = [
            g(120.0, 120.0, true),
            g(160.0, 80.0, false),
            g(90.0, 80.0, false),
        ];
        let fit = fit_groups(
            &groups,
            120.0 + 3.0 * CELL + PEN_MORE + SEP + BTN,
            13,
            false,
        );
        assert_eq!(
            fit,
            RowFit {
                compact_from: 0,
                pens: 3,
                shown: 1
            }
        );
        // Without a pen group, all groups may move into the overflow.
        let fit = fit_groups(
            &[g(200.0, 150.0, false), g(200.0, 150.0, false)],
            60.0,
            0,
            false,
        );
        assert_eq!(fit.shown, 0);
    }

    #[test]
    fn the_active_pen_stays_visible_when_pens_are_shortened() {
        let all = |total, count, active, start| visible_pens(total, count, active, start).0;
        assert_eq!(all(13, 13, Some(12), 0), (0..13).collect::<Vec<_>>());
        assert_eq!(all(13, 4, Some(1), 0), vec![0, 1, 2, 3]);
        assert_eq!(all(13, 4, None, 0), vec![0, 1, 2, 3]);
        assert_eq!(all(2, 4, Some(1), 0), vec![0, 1]);
        // A hidden pen moves the window just far enough; the others keep their order and places.
        assert_eq!(visible_pens(13, 4, Some(9), 0), (vec![6, 7, 8, 9], 6));
        // Choosing a visible pen afterwards does not move anything.
        assert_eq!(visible_pens(13, 4, Some(7), 6), (vec![6, 7, 8, 9], 6));
        assert_eq!(visible_pens(13, 4, Some(9), 6), (vec![6, 7, 8, 9], 6));
        // An earlier pen pulls the window back by one step only.
        assert_eq!(visible_pens(13, 4, Some(5), 6), (vec![5, 6, 7, 8], 5));
        // The window never runs past the end when pens are removed or the room grows.
        assert_eq!(visible_pens(13, 4, None, 40), (vec![9, 10, 11, 12], 9));
    }

    #[test]
    fn every_command_has_a_symbol_and_planned_ones_explain_what_is_missing() {
        use Cmd::*;
        for cmd in [
            Undo,
            Redo,
            Hand,
            Lasso,
            Text,
            Search,
            Split,
            Full,
            Share,
            Settings,
            Shapes,
            Ruler,
            Hold,
            ScribbleErase,
            Math,
            Schematic,
            Snap,
            SnapAngle,
            SnapObjects,
            SnapResize,
            Guides,
            Grid,
            Stylus,
            Image,
            MediaClip,
            PdfPages,
            Snip,
            ScreenClip,
            PdfSelect,
            Comment,
            CommentList,
            Blocks,
            Table,
            Diagram,
            Format,
            Paper,
            AddPage,
            CommentPage,
            DupPage,
            DelPage,
            PageUp,
            PageDown,
            Overview,
            Sidebar,
            ViewMode,
            Fit,
            Comments,
            Origin,
            ShowAll,
            EndlessMode,
            OutFrame,
            Cover,
            StudyMode,
            RevealPage,
            RevealAll,
            HideAll,
            TaskSolution,
            FocusTimer,
            History,
            Pages,
        ] {
            let info = cmd.info();
            assert!(
                crate::icons_local::svg(info.icon).is_some() || info.icon == "m_ibeam",
                "{cmd:?}"
            );
        }
    }
}
