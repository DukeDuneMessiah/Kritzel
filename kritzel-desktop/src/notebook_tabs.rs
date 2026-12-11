//! Header bar of the OneNote view, concept A from the prototype
//! (`docs/referenzen/Wunschlayout_Mocku_zum_testen/Prototyp_Oberflaeche.html`):
//! the subject on the left, next to it the storage location's notebooks as pills, subfolders as tab groups,
//! the ribbon sections on the right. If not all tabs fit, `▾` collects the rest as in OneNote;
//! the active tab always stays visible and replaces the last one.
//! Inactive notebooks remember page and view (`NotebookTabs`).
use super::*;
use crate::editor::{NotebookView, Ribbon};
use crate::theme::AppMenu;

/// Inputs in a tab's menu: new name and name of a new group.
pub(super) struct TabEdit {
    path: PathBuf,
    name: String,
    group: String,
}
use eframe::egui::Pos2;

/// Height of the header bar (also of the own title bar, `title_bar`).
pub(crate) const HEAD_HEIGHT: f32 = if cfg!(target_os = "android") {
    48.0
} else {
    40.0
};
const PILL_H: f32 = 28.0;
const TAB_TEXT_MAX: f32 = 150.0;
const UTIL_W: f32 = 30.0;
/// Below this width the header shrinks: subject only as an icon, sections as a dropdown.
const TINY: f32 = 640.0;
/// Muted tab colors, fixed per notebook from its ID.
const TAB_COLORS: [u32; 12] = [
    0x6A3FA0, 0x7A5A3C, 0x5B7A2E, 0x46695F, 0x0E5C4A, 0xA22B2F, 0x1B57A5, 0x8F6A00, 0x2F7D33,
    0x7C1FA8, 0x0F6E78, 0xB4478A,
];

#[derive(Default)]
pub(super) struct NotebookTabs {
    tabs: Vec<Tab>,
}

struct Tab {
    location: Option<PathBuf>,
    path: PathBuf,
    view: NotebookView,
}

impl NotebookTabs {
    pub fn remember(&mut self, location: Option<&Path>, editor: &Editor) {
        let Some(path) = &editor.path else { return };
        let next = Tab {
            location: location.map(Path::to_path_buf),
            path: path.clone(),
            view: editor.notebook_view(),
        };
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.location.as_deref() == location && &tab.path == path)
        {
            *tab = next;
        } else {
            self.tabs.push(next);
        }
    }

    /// A renamed file keeps its remembered view.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        for tab in &mut self.tabs {
            if tab.path == from {
                tab.path = to.to_path_buf();
            }
        }
    }

    pub fn forget(&mut self, path: &Path) {
        self.tabs.retain(|tab| tab.path != path);
    }

    pub fn view(&self, location: Option<&Path>, path: &Path) -> Option<&NotebookView> {
        self.tabs
            .iter()
            .find(|tab| tab.location.as_deref() == location && tab.path == path)
            .map(|tab| &tab.view)
    }
}

/// Tab color of a notebook: custom color from `doc.json`, otherwise fixed from the ID.
/// Free file name for a notebook titled `title` in folder `dir` (rule in the core). `current` is the
/// notebook's own file when renaming and does not count as taken.
pub(super) fn free_notebook_name(dir: &Path, title: &str, current: Option<&Path>) -> String {
    let own = current
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().to_lowercase());
    let taken: std::collections::HashSet<String> = crate::host::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .filter(|n| Some(n) != own.as_ref())
                .collect()
        })
        .unwrap_or_default();
    kritzel_core::library::notebook_file_name(title, |name| taken.contains(&name.to_lowercase()))
}

/// See [`App::names_files_by_title`].
pub(super) fn names_files_by_title(cfg: &Config) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        cfg.settings.file_names_from_titles && cfg.locations.active.is_some()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = cfg;
        false
    }
}

pub(super) fn notebook_color(meta: &DocMeta) -> Color32 {
    kritzel_core::library::tab_color(meta).map_or_else(|| tab_color(&meta.id), rgb)
}

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Fixed color of a notebook from its ID.
pub(super) fn tab_color(id: &str) -> Color32 {
    let hash = id.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    let v = TAB_COLORS[hash as usize % TAB_COLORS.len()];
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn on_color(c: Color32) -> Color32 {
    let l = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if l < 158.0 {
        Color32::WHITE
    } else {
        Color32::from_rgb(20, 22, 26)
    }
}

/// Visible tabs: as many as fit in `avail`. The active tab replaces the last one if it would otherwise be missing.
pub(super) fn fit_tabs(widths: &[f32], active: Option<usize>, avail: f32) -> Vec<usize> {
    let mut used = 0.0;
    let mut shown = Vec::new();
    for (i, w) in widths.iter().enumerate() {
        if used + w > avail {
            break;
        }
        used += w;
        shown.push(i);
    }
    if shown.is_empty() && !widths.is_empty() {
        shown.push(active.unwrap_or(0));
        return shown;
    }
    if let Some(a) = active
        && a < widths.len()
        && !shown.contains(&a)
    {
        while !shown.is_empty() && shown.iter().map(|&i| widths[i]).sum::<f32>() + widths[a] > avail
        {
            shown.pop();
        }
        shown.push(a);
    }
    shown
}

enum HeadAction {
    Open(PathBuf),
    Rename(PathBuf, String),
    Color(PathBuf, Option<u32>),
    Move(PathBuf, String),
    Trash(PathBuf, String),
    TogglePin(String),
    Group(String),
    Library,
    NewNote(Option<bool>),
    NewGroup,
    ImportPdf,
    ImportOther(crate::library::OtherImport),
    QuickNote,
    Ribbon(Ribbon),
    #[cfg(not(target_arch = "wasm32"))]
    Locations,
    #[cfg(not(target_arch = "wasm32"))]
    SelectLocation(Option<String>),
}

/// Row of the subject list in the header bar menu: as tall as the other menu entries (tablet 48 dp), name left-aligned
/// like them, the active subject semibold in accent color with a dot on the right.
#[cfg(not(target_arch = "wasm32"))]
fn fach_row(ui: &mut egui::Ui, th: &Theme, active: bool, name: &str) -> egui::Response {
    let height = if cfg!(target_os = "android") {
        48.0
    } else {
        32.0
    };
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(6), th.hover());
    }
    if active {
        ui.painter()
            .circle_filled(pos2(r.right() - 12.0, r.center().y), 3.5, th.acc);
    }
    // Aligned with the other menu entries (inner padding 12 like `theme::menu_style`).
    let (text, _) = truncate(ui, name, r.width() - 36.0, 14.0);
    ui.painter().text(
        pos2(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        font(14.0, if active { W::Semi } else { W::Regular }),
        if active { th.acc } else { th.ink },
    );
    resp
}

pub(super) fn truncate(ui: &egui::Ui, text: &str, max: f32, size: f32) -> (String, f32) {
    let width = |t: &str| {
        ui.painter()
            .layout_no_wrap(crate::i18n::tx(t), font(size, W::Semi), Color32::WHITE)
            .size()
            .x
    };
    let full = width(text);
    if full <= max {
        return (text.into(), full);
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 1 {
        chars.pop();
        let t: String = chars.iter().collect::<String>() + "…";
        let w = width(&t);
        if w <= max {
            return (t, w);
        }
    }
    ("…".into(), width("…"))
}

/// Small notebook as in the concept image: colored cover with rings.
pub(crate) fn paint_notebook(p: &egui::Painter, center: Pos2, color: Color32) {
    let r = Rect::from_center_size(center + vec2(1.0, 0.0), vec2(14.0, 19.0));
    p.rect_filled(r, CornerRadius::same(3), color);
    p.rect_filled(
        Rect::from_min_max(
            pos2(r.right() - 4.0, r.top()),
            pos2(r.right() - 2.5, r.bottom()),
        ),
        CornerRadius::ZERO,
        Color32::from_black_alpha(45),
    );
    p.rect_filled(
        Rect::from_min_size(r.min + vec2(3.0, 3.5), vec2(5.0, 3.5)),
        CornerRadius::same(1),
        Color32::from_white_alpha(190),
    );
    for i in 0..4 {
        let y = r.top() + 3.5 + i as f32 * 4.0;
        p.line_segment(
            [pos2(r.left() - 2.0, y), pos2(r.left() + 1.5, y)],
            Stroke::new(1.4, Color32::from_rgb(20, 22, 26)),
        );
    }
}

impl App {
    pub(super) fn notebook_tabs_ui(&mut self, ui: &mut egui::Ui, th: &Theme) -> egui::Ui {
        if let Some(ed) = &self.editor
            && let Some(path) = &ed.path
        {
            if self.notebook_tabs.view(self.lib.data_dir(), path).is_none() {
                self.notebook_tabs.remember(self.lib.data_dir(), ed);
            }
            // The tabs follow the folder of the open notebook as soon as another notebook is open.
            if self.tab_synced.as_deref() != Some(path.as_path()) {
                self.tab_synced = Some(path.clone());
                self.tab_group = ed.file.meta.folder.clone();
            }
        }
        let rect = ui.max_rect();
        let full = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_HEIGHT));
        ui.painter().rect_filled(full, 0.0, th.head);
        // Own window frame: the header is the title bar (window buttons on the right, empty space moves the window);
        // subject and tabs get the rest. No Kritzel logo here (user request 2026-11-24): the subject picker sits at
        // the left edge, and its menu leads back to the library.
        let mut bar = full;
        if crate::title_bar::shown(ui.ctx(), &self.cfg.settings) {
            crate::title_bar::drag_area(ui, full);
            let right = crate::title_bar::caption_buttons(ui, full, th);
            bar = Rect::from_min_max(full.min, pos2(right, full.bottom()));
        }
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("notebook_head")
                .max_rect(bar),
        );
        row.set_clip_rect(ui.clip_rect().intersect(bar));
        if self.settings_open || self.location_dialog_open() {
            row.disable();
        }
        // While drawing and moving, the header accepts nothing but stays equally bright (no graying out).
        let drawing = self.editor.as_ref().is_some_and(Editor::drawing);
        let action = self.head_row(&mut row, bar, th).filter(|_| !drawing);
        match action {
            Some(HeadAction::Open(path)) => self.open(&path),
            Some(HeadAction::Group(folder)) => {
                let (tabs, _) = self.lib.tab_model(&folder);
                // Opening a group shows its first notebook; an empty group shows its library list.
                if let Some(first) = tabs.first() {
                    self.open(&first.path);
                } else {
                    self.close_editor();
                    if self.editor.is_none() {
                        self.lib.browse_folder(&folder);
                    }
                }
            }
            Some(HeadAction::Rename(path, title)) => self.rename_notebook(&path, &title),
            Some(HeadAction::Color(path, color)) => {
                self.edit_notebook_meta(&path, |meta, now| {
                    Ok(kritzel_core::library::set_tab_color(meta, color, now))
                });
            }
            Some(HeadAction::Trash(path, id)) => {
                if let Err(error) = self.trash_tab(&path, &id) {
                    self.toast(error);
                }
            }
            Some(HeadAction::TogglePin(id)) => {
                kritzel_core::tab_groups::toggle_pinned(&mut self.cfg.settings.pinned_tabs, &id);
                if let Err(error) = self.cfg.save() {
                    self.toast(error);
                }
            }
            Some(HeadAction::Move(path, folder)) => {
                let folder = kritzel_core::library::normalize_folder(&folder);
                let changed = self.edit_notebook_meta(&path, |meta, now| {
                    Ok(kritzel_core::library::move_to_folder(meta, &folder, now))
                });
                if changed
                    && self.editor.as_ref().and_then(|ed| ed.path.as_deref())
                        == Some(path.as_path())
                {
                    self.tab_group = folder;
                }
            }
            Some(HeadAction::Library) => self.close_editor(),
            Some(HeadAction::NewNote(endless)) => {
                let folder = self.tab_group.clone();
                self.new_note_in(false, endless, &folder);
            }
            Some(HeadAction::ImportPdf) => {
                let ctx = ui.ctx().clone();
                self.start_pdf_import(&ctx);
            }
            Some(HeadAction::ImportOther(kind)) => {
                let ctx = ui.ctx().clone();
                self.start_other_import(kind, &ctx);
            }
            Some(HeadAction::NewGroup) => {
                let parent = self.tab_group.clone();
                self.open_folder_dialog(&parent, true);
            }
            Some(HeadAction::QuickNote) => self.new_note(true, None),
            Some(HeadAction::Ribbon(ribbon)) => {
                self.ribbon = ribbon;
                if let Some(ed) = &mut self.editor {
                    ed.ribbon = ribbon;
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(HeadAction::Locations) => self.locations_ui.open = true,
            #[cfg(not(target_arch = "wasm32"))]
            Some(HeadAction::SelectLocation(id)) => {
                let ctx = ui.ctx().clone();
                self.select_location(&ctx, id);
            }
            None => {}
        }
        ui.new_child(
            egui::UiBuilder::new()
                .id_salt("notebook_tab_body")
                .max_rect(Rect::from_min_max(
                    pos2(rect.left(), full.bottom()),
                    rect.max,
                )),
        )
    }

    /// The Kritzel logo in the title bar: close the notebook and show the library at its top level.
    pub(super) fn go_home(&mut self) {
        self.close_editor();
        if self.editor.is_none() {
            self.lib.browse_folder("");
        }
    }

    /// Section picker of a narrow header (the sections do not fit as tabs): one choice row per ribbon section, like
    /// the other app menus (docs/UI_STYLE.md).
    fn ribbon_pick_items(&mut self, ui: &mut egui::Ui, th: &Theme) -> Option<HeadAction> {
        let mut act = None;
        ui.set_width(crate::editor::menu_width(
            ui,
            Ribbon::ALL.iter().map(|r| (r.label(), "")),
        ));
        for ribbon in Ribbon::ALL {
            if crate::editor::menu_choice(
                ui,
                &mut self.icons,
                th,
                ribbon.label(),
                self.ribbon == ribbon,
            )
            .clicked()
            {
                act = Some(HeadAction::Ribbon(ribbon));
                ui.close();
            }
        }
        act
    }

    /// Tab menu: rename, color, move into a group (subfolder), new group, pin, trash. App menu rows, the text field
    /// and pill buttons of `widgets.rs`, swatches like the tool row (docs/UI_STYLE.md).
    fn tab_menu(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        tab: &crate::library::TabEntry,
    ) -> Option<HeadAction> {
        use crate::editor::{menu_caption, menu_choice, menu_row, menu_separator};
        use crate::widgets;
        if tab.placeholder {
            ui.label(
                egui::RichText::new(crate::i18n::t("Das Heft wird beim Öffnen geladen."))
                    .font(font(13.0, W::Medium))
                    .color(th.muted),
            );
            return None;
        }
        let folders = self.lib.all_folders();
        let edit = self.tab_edit.get_or_insert_with(|| TabEdit {
            path: tab.path.clone(),
            name: tab.title.clone(),
            group: String::new(),
        });
        if edit.path != tab.path {
            *edit = TabEdit {
                path: tab.path.clone(),
                name: tab.title.clone(),
                group: String::new(),
            };
        }
        let icons = &mut self.icons;
        let mut act = None;
        ui.set_width(280.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        menu_caption(ui, th, "Name");
        widgets::row(ui, |ui| {
            ui.add_space(4.0);
            let renamed = edit.name.trim() != tab.title && !edit.name.trim().is_empty();
            let field = widgets::text_field(ui, th, &mut edit.name, "Name", 160.0);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (widgets::button(
                ui,
                th,
                icons,
                widgets::Kind::Secondary,
                None,
                "Übernehmen",
                renamed,
            )
            .clicked()
                || enter)
                && renamed
            {
                act = Some(HeadAction::Rename(tab.path.clone(), edit.name.clone()));
            }
        });
        ui.add_space(4.0);
        menu_caption(ui, th, "Farbe");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(4.0);
            for value in TAB_COLORS {
                let (r, response) = ui.allocate_exact_size(vec2(34.0, 34.0), egui::Sense::click());
                let p = ui.painter();
                p.circle_filled(r.center(), 11.0, rgb(value));
                p.circle_stroke(r.center(), 11.0, Stroke::new(0.5, th.line2));
                if tab.color == Some(value) {
                    p.circle_stroke(r.center(), 13.5, Stroke::new(2.5, th.acc));
                } else if response.hovered() {
                    p.circle_stroke(r.center(), 13.0, Stroke::new(1.5, th.line2));
                }
                if response.clicked() {
                    act = Some(HeadAction::Color(tab.path.clone(), Some(value)));
                }
            }
        });
        if menu_choice(ui, icons, th, "Automatische Farbe", tab.color.is_none()).clicked()
            && tab.color.is_some()
        {
            act = Some(HeadAction::Color(tab.path.clone(), None));
        }
        menu_separator(ui, th);
        menu_caption(ui, th, "In Gruppe verschieben");
        let current = self.tab_group.clone();
        if menu_choice(ui, icons, th, "Oberste Ebene", current.is_empty()).clicked()
            && !current.is_empty()
        {
            act = Some(HeadAction::Move(tab.path.clone(), String::new()));
        }
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                for folder in &folders {
                    if menu_choice(ui, icons, th, folder, *folder == current).clicked()
                        && *folder != current
                    {
                        act = Some(HeadAction::Move(tab.path.clone(), folder.clone()));
                    }
                }
            });
        widgets::row(ui, |ui| {
            ui.add_space(4.0);
            let field = widgets::text_field(ui, th, &mut edit.group, "Neue Gruppe", 160.0);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let name = kritzel_core::library::normalize_folder(&edit.group);
            if widgets::button(
                ui,
                th,
                icons,
                widgets::Kind::Secondary,
                Some("m_add"),
                "Anlegen",
                !name.is_empty(),
            )
            .on_hover_text(crate::i18n::t(
                "Legt einen Unterordner an und verschiebt das Heft hinein",
            ))
            .clicked()
                || enter && !name.is_empty()
            {
                let folder = if current.is_empty() {
                    name
                } else {
                    format!("{current}/{name}")
                };
                act = Some(HeadAction::Move(tab.path.clone(), folder));
            }
        });
        menu_separator(ui, th);
        let pinned = self.cfg.settings.pinned_tabs.iter().any(|p| p == &tab.id);
        let (pin_icon, pin_label) = if pinned {
            ("mi_LockOpen", "Tab lösen")
        } else {
            ("mi_Lock", "Tab anheften")
        };
        if menu_row(ui, icons, th, pin_icon, pin_label, "", true).clicked() {
            act = Some(HeadAction::TogglePin(tab.id.clone()));
        }
        if menu_row(ui, icons, th, "r_del", "In den Papierkorb", "", true).clicked() {
            act = Some(HeadAction::Trash(tab.path.clone(), tab.id.clone()));
        }
        if act.is_some() {
            self.tab_edit = None;
        }
        act
    }

    fn trash_tab(&mut self, path: &Path, id: &str) -> Result<(), String> {
        let open = self
            .editor
            .as_mut()
            .filter(|editor| editor.path.as_deref() == Some(path));
        let was_open = open.is_some();
        if let Some(editor) = open {
            editor.release_pen_hold();
            editor.save()?;
            self.lib.update_cached_notebook_meta(&editor.file.meta);
        }
        self.set_notebook_trashed(id, true)?;
        self.notebook_tabs.forget(path);
        self.classic_tab_forget(path);
        self.fresh_quick.remove(id);
        if was_open {
            self.pen_router.cancel();
            self.editor = None;
            self.tab_synced = None;
            self.lib.browse_folder(&self.tab_group);
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.ablage_due = true;
            }
        }
        Ok(())
    }

    /// Renames a notebook. In a subject storage location the file is then named like the notebook too.
    pub(super) fn rename_notebook(&mut self, path: &Path, title: &str) {
        let changed = self.edit_notebook_meta(path, |meta, now| {
            kritzel_core::library::rename(meta, title, now)
        });
        if !changed || !self.names_files_by_title() {
            return;
        }
        let Some(dir) = path.parent() else { return };
        let target = dir.join(free_notebook_name(dir, title, Some(path)));
        if target == path {
            return;
        }
        if let Err(error) = crate::host::fs::rename(path, &target) {
            self.toast(format!("Datei konnte nicht umbenannt werden: {error}"));
            return;
        }
        if let Some(ed) = &mut self.editor {
            ed.moved(path, &target);
        }
        self.notebook_tabs.moved(path, &target);
        self.classic_tab_moved(path, &target);
        if self.tab_synced.as_deref() == Some(path) {
            self.tab_synced = Some(target);
        }
        self.lib.scan();
    }

    /// Notebooks in linked subject storage locations are named by their title. The existing `_data` folder keeps
    /// `<id>.kritzel`, because the Android sync recognizes notebooks there by that name.
    pub(super) fn names_files_by_title(&self) -> bool {
        names_files_by_title(&self.cfg)
    }

    /// Changes a notebook's metadata: directly in the open editor, otherwise in the file. Returns whether anything
    /// changed.
    pub(super) fn edit_notebook_meta(
        &mut self,
        path: &Path,
        edit: impl FnOnce(&mut DocMeta, i64) -> Result<bool, String>,
    ) -> bool {
        match self.change_notebook_meta(path, edit) {
            Ok(true) => {
                self.lib.scan();
                true
            }
            Ok(false) => false,
            Err(error) => {
                self.toast(error);
                false
            }
        }
    }

    /// Change and save a notebook's header even if it is currently open; without reloading the library.
    pub(super) fn change_notebook_meta(
        &mut self,
        path: &Path,
        edit: impl FnOnce(&mut DocMeta, i64) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let now = now_ms();
        match self
            .editor
            .as_mut()
            .filter(|ed| ed.path.as_deref() == Some(path))
        {
            Some(ed) => edit(&mut ed.file.meta, now).and_then(|changed| {
                if changed {
                    ed.dirty = true;
                    ed.save()?;
                }
                Ok(changed)
            }),
            None => crate::host::read_notebook(path).and_then(|mut file| {
                let changed = edit(&mut file.meta, now)?;
                if changed {
                    crate::host::save_notebook(&file, path)?;
                }
                Ok(changed)
            }),
        }
    }

    fn head_row(&mut self, ui: &mut egui::Ui, bar: Rect, th: &Theme) -> Option<HeadAction> {
        let mut act = None;
        let tiny = bar.width() < TINY;
        let cy = bar.center().y;
        // ---------------- Subject
        // Name of the storage location, otherwise the name of the existing Kritzel folder.
        let root_name = self
            .cfg
            .root
            .as_ref()
            .and_then(|root| root.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        #[cfg(not(target_arch = "wasm32"))]
        let fach_name = self
            .lib
            .location_name()
            .map(str::to_string)
            .or(root_name)
            .unwrap_or_else(|| "Kritzel".into());
        // In the browser the folder is named "browser" only internally.
        #[cfg(target_arch = "wasm32")]
        let fach_name = {
            let _ = root_name;
            String::from("Kritzel")
        };
        let (name, name_w) = truncate(ui, &fach_name, 150.0, 13.0);
        let fach_w = if tiny {
            12.0 + 18.0 + 6.0 + 14.0 + 8.0
        } else {
            12.0 + 18.0 + 8.0 + name_w + 6.0 + 14.0 + 10.0
        };
        let fach = Rect::from_min_size(bar.min, vec2(fach_w, bar.height()));
        let resp = ui
            .interact(fach, ui.scope_id().with("head_fach"), egui::Sense::click())
            .on_hover_text(crate::i18n::t("Fach wechseln, Bibliothek, neues Heft"));
        if resp.hovered() {
            ui.painter()
                .rect_filled(fach, CornerRadius::ZERO, th.hover());
        }
        // With the own title bar the subject shows a folder (as in the library), otherwise the drawn notebook.
        if crate::title_bar::shown(ui.ctx(), &self.cfg.settings) {
            self.icons.paint(
                ui.painter(),
                pos2(fach.left() + 21.0, cy),
                18.0,
                "lib_folder",
                th.muted,
            );
        } else {
            paint_notebook(ui.painter(), pos2(fach.left() + 21.0, cy), th.star);
        }
        if !tiny {
            ui.painter().text(
                pos2(fach.left() + 38.0, cy),
                Align2::LEFT_CENTER,
                name,
                font(13.0, W::Semi),
                th.ink,
            );
        }
        self.icons.paint(
            ui.painter(),
            pos2(fach.right() - 17.0, cy),
            14.0,
            "r_chev",
            th.ink.gamma_multiply(0.8),
        );
        egui::Popup::menu(&resp).app_menu().show(|ui| {
            ui.set_min_width(230.0);
            #[cfg(not(target_arch = "wasm32"))]
            {
                ui.label(
                    egui::RichText::new(crate::i18n::t("FÄCHER"))
                        .color(th.muted)
                        .font(font(10.5, W::Semi)),
                );
                let active = self.cfg.locations.active.as_deref();
                // Compact list at menu height, active subject with a dot; sorting only under "Fächer verwalten …"
                // (manage subjects).
                if self.cfg.root.is_some()
                    && fach_row(ui, th, active.is_none(), "Bisheriger Kritzel-Ordner").clicked()
                {
                    act = Some(HeadAction::SelectLocation(None));
                    ui.close();
                }
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for location in &self.cfg.locations.entries {
                            if fach_row(
                                ui,
                                th,
                                active == Some(location.id.as_str()),
                                &location.name,
                            )
                            .clicked()
                            {
                                act = Some(HeadAction::SelectLocation(Some(location.id.clone())));
                                ui.close();
                            }
                        }
                    });
                if ui.button(crate::i18n::t("Fächer verwalten …")).clicked() {
                    act = Some(HeadAction::Locations);
                    ui.close();
                }
                ui.separator();
            }
            if ui.button(crate::i18n::t("Bibliothek öffnen")).clicked() {
                act = Some(HeadAction::Library);
                ui.close();
            }
            ui.separator();
            if ui.button(crate::i18n::t("Neues Heft")).clicked() {
                act = Some(HeadAction::NewNote(Some(false)));
                ui.close();
            }
            if ui.button(crate::i18n::t("Neues Endlosheft")).clicked() {
                act = Some(HeadAction::NewNote(Some(true)));
                ui.close();
            }
            if ui.button(crate::i18n::t("Schnelle Notiz")).clicked() {
                act = Some(HeadAction::QuickNote);
                ui.close();
            }
            if ui
                .button(crate::i18n::t("PDF öffnen"))
                .on_hover_text(crate::i18n::t(crate::library::PDF_HINT))
                .clicked()
            {
                act = Some(HeadAction::ImportPdf);
                ui.close();
            }
            if let Some(kind) = crate::library::other_imports_menu(ui) {
                act = Some(HeadAction::ImportOther(kind));
            }
            if ui.button(crate::i18n::t("Neue Gruppe")).clicked() {
                act = Some(HeadAction::NewGroup);
                ui.close();
            }
        });
        // ---------------- Sections on the right
        let editor_open = self.editor.is_some();
        let mut right = bar.right() - 6.0;
        if editor_open {
            if tiny {
                let label = self.ribbon.label();
                let w = 16.0
                    + ui.painter()
                        .layout_no_wrap(crate::i18n::tx(label), font(13.0, W::Semi), th.ink)
                        .size()
                        .x
                    + 20.0;
                let r = Rect::from_min_max(pos2(right - w, bar.top()), pos2(right, bar.bottom()));
                let resp = ui
                    .interact(
                        r,
                        ui.scope_id().with("head_ribbon_pick"),
                        egui::Sense::click(),
                    )
                    .on_hover_text(crate::i18n::t("Bereich wählen"));
                ui.painter().text(
                    pos2(r.left() + 8.0, cy),
                    Align2::LEFT_CENTER,
                    crate::i18n::tx(label),
                    font(13.0, W::Semi),
                    th.ink,
                );
                self.icons.paint(
                    ui.painter(),
                    pos2(r.right() - 12.0, cy),
                    12.0,
                    "r_chev",
                    th.ink,
                );
                if let Some(inner) = egui::Popup::menu(&resp)
                    .app_menu()
                    .show(|ui| self.ribbon_pick_items(ui, th))
                    && let Some(pick) = inner.inner
                {
                    act = Some(pick);
                }
                right = r.left() - 4.0;
            } else {
                for ribbon in Ribbon::ALL.iter().rev() {
                    let on = self.ribbon == *ribbon;
                    let galley = ui.painter().layout_no_wrap(
                        crate::i18n::tx(ribbon.label()),
                        font(13.0, if on { W::Bold } else { W::Medium }),
                        th.ink,
                    );
                    let w = galley.size().x + 22.0;
                    let r =
                        Rect::from_min_max(pos2(right - w, bar.top()), pos2(right, bar.bottom()));
                    let resp = ui.interact(
                        r,
                        ui.scope_id().with(("head_ribbon", *ribbon)),
                        egui::Sense::click(),
                    );
                    let color = if on || resp.hovered() {
                        th.ink
                    } else {
                        th.muted
                    };
                    ui.painter().galley(
                        pos2(r.left() + 11.0, cy - galley.size().y / 2.0),
                        galley,
                        color,
                    );
                    if on {
                        ui.painter().rect_filled(
                            Rect::from_min_max(
                                pos2(r.left() + 11.0, bar.bottom() - 7.0),
                                pos2(r.right() - 11.0, bar.bottom() - 5.0),
                            ),
                            CornerRadius::same(1),
                            th.ink,
                        );
                    }
                    if resp.clicked() {
                        act = Some(HeadAction::Ribbon(*ribbon));
                    }
                    right = r.left();
                }
                right -= 6.0;
            }
        }
        // ---------------- Tabs in between
        let left = fach.right() + 8.0;
        if self.uses_notebook_navigation() {
            // Match the header height on Android so the toggle has a 48 dp touch target.
            let width = if cfg!(target_os = "android") {
                HEAD_HEIGHT
            } else {
                30.0
            };
            let toggle = Rect::from_min_size(pos2(left, bar.top()), vec2(width, bar.height()));
            let expanded = self.navigation.is_expanded();
            let label = crate::i18n::t(if expanded {
                "Navigation ausblenden"
            } else {
                "Navigation anzeigen"
            });
            let response = ui.interact(
                toggle,
                ui.scope_id().with("notebook_navigation_toggle"),
                egui::Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), expanded, label)
            });
            let response = response.on_hover_text(label);
            if expanded || response.hovered() || response.has_focus() {
                ui.painter().rect_filled(
                    toggle.shrink2(vec2(2.0, 4.0)),
                    6.0,
                    if expanded { th.accc } else { th.hover() },
                );
            }
            let center = toggle.center();
            let panel = Rect::from_center_size(center, vec2(16.0, 14.0));
            let stroke = Stroke::new(1.25, if expanded { th.acc } else { th.ink });
            ui.painter()
                .rect_stroke(panel, 3.0, stroke, egui::StrokeKind::Inside);
            ui.painter().line_segment(
                [
                    pos2(panel.left() + 5.5, panel.top() + 1.0),
                    pos2(panel.left() + 5.5, panel.bottom() - 1.0),
                ],
                stroke,
            );
            if response.clicked() && !self.editor.as_ref().is_some_and(Editor::drawing) {
                self.navigation.toggle();
            }
            let left = toggle.right() + 6.0;
            let avail = right - left;
            if let Some(ed) = &self.editor
                && avail > 48.0
            {
                let meta = &ed.file.meta;
                let path = ed
                    .path
                    .as_ref()
                    .filter(|path| path.parent() == self.lib.data_dir());
                let icon_width = if path.is_some() { 24.0 } else { 0.0 };
                let text = egui::WidgetText::from(meta.title.as_str()).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    avail - icon_width - 8.0,
                    font(13.0, W::Semi),
                );
                let end = left + text.size().x + 8.0;
                ui.painter()
                    .galley(pos2(left, cy - text.size().y / 2.0), text, th.ink);
                if let Some(path) = path {
                    let manage =
                        Rect::from_min_size(pos2(end, bar.top()), vec2(icon_width, bar.height()));
                    let response = ui
                        .interact(
                            manage,
                            ui.scope_id().with("navigation_section_menu"),
                            egui::Sense::click(),
                        )
                        .on_hover_text(crate::i18n::t("Heft verwalten"));
                    self.icons
                        .paint(ui.painter(), manage.center(), 16.0, "r_more", th.muted);
                    let tab = egui::Popup::menu(&response).app_menu();
                    if tab.is_open() || response.clicked() {
                        let entry = crate::library::TabEntry {
                            path: path.clone(),
                            id: meta.id.clone(),
                            title: meta.title.clone(),
                            color: kritzel_core::library::tab_color(meta),
                            placeholder: false,
                        };
                        tab.show(|ui| {
                            if let Some(action) = self.tab_menu(ui, th, &entry) {
                                act = Some(action);
                                ui.close();
                            }
                        });
                    }
                }
                crate::title_bar::add_caption_rect(Rect::from_min_max(
                    pos2(end + icon_width, bar.top()),
                    pos2(right, bar.bottom()),
                ));
            }
            return act;
        }
        let avail = (right - left).max(0.0);
        let (tabs, groups) = self.lib.tab_model(&self.tab_group);
        // Own order from dragging (`tabOrder`), pinned tabs always stay first, new notebooks at the end.
        let tabs = {
            let ids: Vec<&str> = tabs.iter().map(|t| t.id.as_str()).collect();
            let order = kritzel_core::library::tab_order(&ids, &self.cfg.settings.tab_order);
            let mut slots: Vec<Option<crate::library::TabEntry>> =
                tabs.into_iter().map(Some).collect();
            let mut ordered: Vec<_> = order.into_iter().filter_map(|i| slots[i].take()).collect();
            kritzel_core::tab_groups::sort_pinned(&mut ordered, |t| {
                self.cfg.settings.pinned_tabs.iter().any(|p| p == &t.id)
            });
            ordered
        };
        // A clicked tab is active immediately, even if its notebook is still loading in the background.
        let current = self
            .opening
            .as_ref()
            .map(|o| o.path.clone())
            .or_else(|| self.editor.as_ref().and_then(|ed| ed.path.clone()));
        let active = tabs.iter().position(|t| Some(&t.path) == current.as_ref());
        let measured: Vec<(String, f32)> = tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (text, w) = truncate(ui, &t.title, TAB_TEXT_MAX, 12.5);
                let menu = if active == Some(i) {
                    HEAD_HEIGHT - 4.0
                } else {
                    0.0
                };
                (text, 10.0 + 8.0 + 7.0 + w + 12.0 + 3.0 + menu)
            })
            .collect();
        let back_w = if self.tab_group.is_empty() {
            0.0
        } else {
            let name = self.tab_group.rsplit('/').next().unwrap_or("").to_string();
            truncate(ui, &name, 110.0, 12.5).1 + 8.0 + 16.0 + 6.0 + 12.0 + 3.0
        };
        let group_ws: Vec<f32> = groups
            .iter()
            .map(|g| truncate(ui, &g.name, 110.0, 12.5).1 + 10.0 + 16.0 + 6.0 + 10.0 + 3.0)
            .collect();
        let widths: Vec<f32> = measured.iter().map(|m| m.1).collect();
        let all = back_w + widths.iter().sum::<f32>() + UTIL_W + 3.0 + group_ws.iter().sum::<f32>();
        let (shown, overflow) = if all <= avail {
            ((0..tabs.len()).collect::<Vec<_>>(), false)
        } else {
            let room = avail - back_w - 2.0 * (UTIL_W + 3.0);
            (fit_tabs(&widths, active, room), true)
        };
        let mut x = left;
        let pill_rect =
            |x: f32, w: f32| Rect::from_min_size(pos2(x, cy - PILL_H / 2.0), vec2(w - 3.0, PILL_H));
        if !self.tab_group.is_empty() {
            let name = self.tab_group.rsplit('/').next().unwrap_or("").to_string();
            let (text, _) = truncate(ui, &name, 110.0, 12.5);
            let r = pill_rect(x, back_w);
            let resp = ui
                .interact(r, ui.scope_id().with("head_back"), egui::Sense::click())
                .on_hover_text(crate::i18n::t("Zurück zur übergeordneten Ebene"));
            ui.painter().rect_filled(
                r,
                CornerRadius::same(14),
                if resp.hovered() { th.line2 } else { th.hover() },
            );
            self.icons.paint(
                ui.painter(),
                pos2(r.left() + 16.0, cy),
                16.0,
                "r_chevl",
                th.ink,
            );
            ui.painter().text(
                pos2(r.left() + 28.0, cy),
                Align2::LEFT_CENTER,
                text,
                font(12.5, W::Semi),
                th.ink,
            );
            if resp.clicked() {
                let parent = self
                    .tab_group
                    .rsplit_once('/')
                    .map_or(String::new(), |(p, _)| p.to_string());
                act = Some(HeadAction::Group(parent));
            }
            x += back_w;
        }
        let mut visible_tabs = 0;
        // Shown tabs with their pill, for dropping a dragged tab.
        let mut tab_rects: Vec<(usize, Rect)> = Vec::new();
        for &i in &shown {
            let tab = &tabs[i];
            let (text, w) = &measured[i];
            let reserved = if overflow {
                2.0 * (UTIL_W + 3.0)
            } else {
                UTIL_W + 3.0
            };
            let width = w.min((right - x - reserved).max(0.0));
            let min_width = if active == Some(i) {
                HEAD_HEIGHT + 4.0
            } else {
                30.0
            };
            if width < min_width {
                break;
            }
            visible_tabs += 1;
            let r = pill_rect(x, width);
            let color = tab.color.map_or_else(|| tab_color(&tab.id), rgb);
            let on = active == Some(i);
            tab_rects.push((i, r));
            // Press and drag moves the tab (user request 2026-11-19); a click still opens it.
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("head_tab", &tab.path)),
                    egui::Sense::click_and_drag(),
                )
                .on_hover_text(&tab.title);
            if resp.drag_started() {
                self.tab_drag = Some(tab.id.clone());
                self.tab_edit = None;
            }
            let dragged = self.tab_drag.as_deref() == Some(tab.id.as_str());
            let p = ui.painter();
            let fg = if on {
                on_color(color)
            } else if resp.hovered() {
                th.ink
            } else {
                th.muted
            };
            if dragged {
                // Its place stays as a faint outline while it hangs on the pointer.
                p.rect_stroke(
                    r,
                    CornerRadius::same(14),
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Inside,
                );
                x += width;
                continue;
            }
            if on {
                p.rect_filled(r, CornerRadius::same(14), color);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(14), th.hover());
            }
            let pinned = self.cfg.settings.pinned_tabs.iter().any(|id| id == &tab.id);
            if pinned {
                // Pinned tabs show a double-ring dot so they stand out cleanly.
                let dot = pos2(r.left() + 14.0, cy);
                let c = if on { fg.gamma_multiply(0.9) } else { color };
                p.circle_stroke(dot, 5.2, Stroke::new(1.4, c));
                p.circle_filled(dot, 2.4, c);
            } else {
                p.circle_filled(
                    pos2(r.left() + 14.0, cy),
                    4.0,
                    if on { fg.gamma_multiply(0.85) } else { color },
                );
            }
            let text_right = r.right() - if on { HEAD_HEIGHT } else { 3.0 };
            let title_rect = r.with_max_x(text_right.max(r.left()));
            p.with_clip_rect(p.clip_rect().intersect(title_rect)).text(
                pos2(r.left() + 25.0, cy),
                Align2::LEFT_CENTER,
                text,
                font(12.5, if on { W::Semi } else { W::Medium }),
                fg,
            );
            if resp.clicked() && !on {
                act = Some(HeadAction::Open(tab.path.clone()));
            }
            let manage = on && r.width() >= HEAD_HEIGHT && {
                let button = Rect::from_center_size(
                    pos2(r.right() - HEAD_HEIGHT / 2.0, cy),
                    vec2(HEAD_HEIGHT, bar.height()),
                );
                let more = ui
                    .interact(button, resp.id.with("more"), egui::Sense::click())
                    .on_hover_text(crate::i18n::t("Heft verwalten"));
                self.icons.paint(p, button.center(), 16.0, "m_more", fg);
                more.clicked()
            };
            let opens = manage || resp.secondary_clicked() || resp.long_touched();
            if opens {
                self.tab_edit = Some(TabEdit {
                    path: tab.path.clone(),
                    name: tab.title.clone(),
                    group: String::new(),
                });
            }
            egui::Popup::menu(&resp)
                .open_memory(opens.then_some(egui::SetOpenCommand::Bool(true)))
                .app_menu()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    if let Some(a) = self.tab_menu(ui, th, tab) {
                        act = Some(a);
                        ui.close();
                    }
                });
            x += width;
        }
        // Dragged tab: hangs on the pointer, a marker shows where it lands; releasing outside the bar cancels.
        if let Some(id) = self.tab_drag.clone() {
            let (pointer, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_down()));
            let rects: Vec<Rect> = tab_rects.iter().map(|(_, r)| *r).collect();
            let drop = pointer.and_then(|p| crate::drag_order::drop_in_line(&rects, bar, p, false));
            if let Some(tab) = tabs.iter().find(|t| t.id == id) {
                if down {
                    if let Some((_, marker)) = drop {
                        ui.painter()
                            .rect_filled(marker, CornerRadius::same(2), th.acc);
                    }
                    if let Some(p) = pointer {
                        let w = tab_rects
                            .iter()
                            .find(|(i, _)| tabs[*i].id == id)
                            .map_or(120.0, |(_, r)| r.width());
                        let ghost = Rect::from_center_size(pos2(p.x, cy), vec2(w, PILL_H));
                        let layer = ui.ctx().layer_painter(egui::LayerId::new(
                            egui::Order::Tooltip,
                            egui::Id::unique("tab_drag"),
                        ));
                        let color = tab.color.map_or_else(|| tab_color(&tab.id), rgb);
                        layer.rect_filled(ghost, CornerRadius::same(14), color);
                        let (text, _) = truncate(ui, &tab.title, TAB_TEXT_MAX, 12.5);
                        layer.text(
                            pos2(ghost.left() + 14.0, cy),
                            Align2::LEFT_CENTER,
                            text,
                            font(12.5, W::Semi),
                            on_color(color),
                        );
                    }
                } else {
                    if let Some((at, _)) = drop {
                        let ids: Vec<&str> = tabs.iter().map(|t| t.id.as_str()).collect();
                        let before = tab_rects.get(at).map(|(i, _)| tabs[*i].id.as_str());
                        let order = kritzel_core::library::move_tab(
                            &self.cfg.settings.tab_order,
                            &ids,
                            &id,
                            before,
                        );
                        if order != self.cfg.settings.tab_order {
                            self.cfg.settings.tab_order = order;
                            if let Err(error) = self.cfg.save() {
                                self.toast(error);
                            }
                        }
                    }
                    self.tab_drag = None;
                }
            } else {
                self.tab_drag = None;
            }
        }
        // Overflow and plus
        let util = |ui: &mut egui::Ui,
                    x: f32,
                    id: &str,
                    icon: &'static str,
                    tip: &str,
                    icons: &mut crate::icons::Icons| {
            let r = Rect::from_min_size(pos2(x, cy - PILL_H / 2.0), vec2(UTIL_W, PILL_H));
            let resp = ui
                .interact(r, ui.scope_id().with(id), egui::Sense::click())
                .on_hover_text(crate::i18n::tx(tip));
            ui.painter().rect_filled(
                r,
                CornerRadius::same(14),
                if resp.hovered() { th.line2 } else { th.hover() },
            );
            icons.paint(ui.painter(), r.center(), 16.0, icon, th.ink);
            resp
        };
        if overflow {
            let resp = util(
                ui,
                x,
                "head_more",
                "r_chev",
                "Weitere Tabs und Gruppen",
                &mut self.icons,
            );
            egui::Popup::menu(&resp).app_menu().show(|ui| {
                ui.set_min_width(220.0);
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for (i, tab) in tabs
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| !shown[..visible_tabs].contains(i))
                        {
                            ui.push_id(&tab.path, |ui| {
                                ui.horizontal(|ui| {
                                    let title = egui::RichText::new(&tab.title).color(th.ink);
                                    if ui
                                        .add_sized(
                                            vec2((ui.available_width() - 56.0).max(100.0), 48.0),
                                            egui::Button::selectable(active == Some(i), title)
                                                .truncate(),
                                        )
                                        .clicked()
                                    {
                                        act = Some(HeadAction::Open(tab.path.clone()));
                                        ui.close();
                                    }
                                    ui.spacing_mut().interact_size = vec2(48.0, 48.0);
                                    ui.menu_button("⋯", |ui| {
                                        if let Some(a) = self.tab_menu(ui, th, tab) {
                                            act = Some(a);
                                            ui.close_kind(egui::UiKind::Menu);
                                        }
                                    })
                                    .response
                                    .on_hover_text(crate::i18n::t("Heft verwalten"));
                                });
                            });
                        }
                    });
                if !groups.is_empty() {
                    ui.separator();
                    for g in &groups {
                        if ui
                            .button(crate::i18n::trs(format!("▸ {}", g.name)))
                            .clicked()
                        {
                            act = Some(HeadAction::Group(g.folder.clone()));
                            ui.close();
                        }
                    }
                }
            });
            x += UTIL_W + 3.0;
        }
        let resp = util(
            ui,
            x,
            "head_add",
            "r_plus",
            "Neues Heft in dieser Ebene",
            &mut self.icons,
        );
        if resp.clicked() {
            act = Some(HeadAction::NewNote(None));
        }
        x += UTIL_W + 3.0;
        if !overflow {
            for (g, w) in groups.iter().zip(&group_ws) {
                let r = pill_rect(x, *w);
                let resp = ui
                    .interact(
                        r,
                        ui.scope_id().with(("head_group", &g.folder)),
                        egui::Sense::click(),
                    )
                    .on_hover_text(crate::i18n::trs(format!("Gruppe {} (Unterordner)", g.name)));
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(r, CornerRadius::same(14), th.hover());
                }
                self.icons.paint(
                    ui.painter(),
                    pos2(r.left() + 18.0, cy),
                    16.0,
                    "r_group",
                    g.color,
                );
                let (text, _) = truncate(ui, &g.name, 110.0, 12.5);
                ui.painter().text(
                    pos2(r.left() + 32.0, cy),
                    Align2::LEFT_CENTER,
                    text,
                    font(12.5, W::Medium),
                    if resp.hovered() { th.ink } else { th.muted },
                );
                if resp.clicked() {
                    act = Some(HeadAction::Group(g.folder.clone()));
                }
                x += w;
            }
        }
        // Empty space between tabs/groups and the right-hand section buttons moves the window natively on Windows.
        if crate::title_bar::shown(ui.ctx(), &self.cfg.settings) && x < right {
            crate::title_bar::add_caption_rect(Rect::from_min_max(
                pos2(x, bar.top()),
                pos2(right, bar.bottom()),
            ));
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tab menu (right-click on a tab or "Heft verwalten") and the section picker of a narrow header, drawn
    /// windowlessly in the app menu style: `cargo test -p kritzel-desktop --lib tab_menu_snapshot -- --ignored`,
    /// image `kopf-tab-menue.png` in `qa_render::dir()`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn tab_menu_snapshot() {
        use crate::qa_render;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-tab-menu")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let mut paths = Vec::new();
        for (n, folder) in ["Mathe/Analysis", "Physik", "Mathe/Algebra"]
            .iter()
            .enumerate()
        {
            let file = kritzel_core::notebook_new::create(
                &kritzel_core::notebook_new::NewNotebook {
                    title: &format!("Blatt {}", n + 1),
                    folder,
                    ..Default::default()
                },
                &format!("nb{n}"),
                n as i64,
            )
            .unwrap();
            let path = data.join(format!("nb{n}.kritzel"));
            crate::host::save_notebook(&file, &path).unwrap();
            paths.push(path);
        }
        let cfg = crate::Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data), None);
        app.lib.scan();
        let entry = crate::library::TabEntry {
            path: paths[0].clone(),
            id: "nb0".into(),
            title: "Blatt 1".into(),
            color: None,
            placeholder: false,
        };
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let (w, h) = (768.0, 704.0);
        let mut output = None;
        for frame in 0..5 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect(), CornerRadius::ZERO, th.bg);
                egui::Area::new(egui::Id::unique("qa_tab_menu"))
                    .fixed_pos(pos2(12.0, 12.0))
                    .show(ui.ctx(), |ui| {
                        crate::theme::menu_style(ui.style_mut());
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            let _ = app.tab_menu(ui, &th, &entry);
                        });
                    });
                egui::Area::new(egui::Id::unique("qa_ribbon_pick"))
                    .fixed_pos(pos2(420.0, 12.0))
                    .show(ui.ctx(), |ui| {
                        crate::theme::menu_style(ui.style_mut());
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            let _ = app.ribbon_pick_items(ui, &th);
                        });
                    });
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "kopf-tab-menue");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Draw the subject list in the header bar menu windowlessly: `cargo test -p kritzel-desktop --lib
    /// fach_menu_snapshot -- --ignored`, image `target/onenote-qa/faecher-menue.png`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore]
    fn fach_menu_snapshot() {
        use crate::qa_render;
        let th = &Theme::DARK;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let (w, h) = (320.0, 480.0);
        let mut output = None;
        for frame in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                egui::Area::new(egui::Id::unique("qa_fach_menu"))
                    .fixed_pos(pos2(12.0, 12.0))
                    .show(ui.ctx(), |ui| {
                        crate::theme::menu_style(ui.style_mut());
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            ui.set_min_width(230.0);
                            ui.label(
                                egui::RichText::new("FÄCHER")
                                    .color(th.muted)
                                    .font(font(10.5, W::Semi)),
                            );
                            fach_row(ui, th, false, "Bisheriger Kritzel-Ordner");
                            for (i, name) in [
                                "01_Physik2",
                                "02_Mathe3b",
                                "03_Advanced_Programming",
                                "05_Statistical_Data_Analysis",
                                "08_PREN",
                            ]
                            .iter()
                            .enumerate()
                            {
                                fach_row(ui, th, i == 0, name);
                            }
                            let _ = ui.button("Fächer verwalten …");
                            ui.separator();
                            let _ = ui.button("Bibliothek öffnen");
                            ui.separator();
                            let _ = ui.button("Neues Heft");
                            let _ = ui.button("OneNote importieren");
                        });
                    });
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "faecher-menue");
    }

    #[test]
    fn same_document_id_and_filename_in_two_locations_do_not_share_views() {
        let mut tabs = NotebookTabs::default();
        let book = |directory: &Path| {
            let meta = serde_json::from_value(serde_json::json!({
                "id": "week", "title": "Woche 1",
                "pages": [{"id":"p","w":595,"h":842,"tpl":"BLANK"}]
            }))
            .unwrap();
            Editor::new(KritzelFile::new(meta), Some(directory.join("week.kritzel")))
        };
        let math = Path::new("mathe");
        let physics = Path::new("physik");
        let mathe = book(math);
        let physik = book(physics);
        tabs.remember(Some(math), &mathe);
        tabs.remember(Some(physics), &physik);
        tabs.remember(Some(math), &mathe);
        assert_eq!(tabs.tabs.len(), 2);
        assert!(
            tabs.view(Some(math), mathe.path.as_deref().unwrap())
                .is_some()
        );
        assert!(
            tabs.view(Some(math), physik.path.as_deref().unwrap())
                .is_none()
        );
    }

    #[test]
    fn overflow_keeps_the_order_and_the_active_tab_replaces_the_last_visible_one() {
        let widths = [80.0; 10];
        assert_eq!(
            fit_tabs(&widths, Some(2), 1000.0),
            (0..10).collect::<Vec<_>>()
        );
        assert_eq!(fit_tabs(&widths, Some(1), 330.0), vec![0, 1, 2, 3]);
        assert_eq!(fit_tabs(&widths, Some(8), 330.0), vec![0, 1, 2, 8]);
        // A wide active tab pushes out as many as necessary.
        let mut wide = [80.0; 10];
        wide[9] = 200.0;
        assert_eq!(fit_tabs(&wide, Some(9), 330.0), vec![0, 9]);
        // Without room at least the active tab stays.
        assert_eq!(fit_tabs(&widths, Some(5), 20.0), vec![5]);
        assert!(fit_tabs(&[], None, 100.0).is_empty());
    }

    /// Windowless capture of the whole OneNote view with a test storage location, without a client window:
    /// `cargo test -p kritzel-desktop --lib snapshots -- --ignored`, images under `target/onenote-qa/`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn head_snapshots() {
        use crate::qa_render;
        let root = qa_render::dir().join("ablage");
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let mut opamp = None;
        let books: Vec<(&str, &str)> = [
            "01 Grundlagen",
            "02 Dioden",
            "03 OpAmp",
            "04 Filter",
            "05 Transistoren",
            "06 Regelung",
            "Übung 3 (PDF)",
            "07 ADC und DAC",
            "08 Leistung",
            "Formeln",
            "Mindmap",
            "Prüfung 2024",
            "Prüfung 2025",
            "Fragen",
        ]
        .into_iter()
        .map(|t| (t, ""))
        .chain([
            ("Versuch 1", "Labor"),
            ("Versuch 2", "Labor"),
            ("Kapitel 1", "Theorie"),
        ])
        .collect();
        for (i, (title, folder)) in books.into_iter().enumerate() {
            let meta: DocMeta = serde_json::from_value(serde_json::json!({
                "id": format!("heft{i:02}"), "title": title, "folder": folder, "created": 1000 + i,
                "modified": 1000 + i, "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "LINED"}]
            }))
            .unwrap();
            let path = data.join(format!("heft{i:02}.kritzel"));
            crate::host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
            if title == "03 OpAmp" {
                opamp = Some(path);
            }
        }
        for (name, dark, width) in [
            ("kopf-dunkel", true, 1440.0),
            ("kopf-hell", false, 1440.0),
            ("kopf-ueberlauf", true, 1024.0),
            ("kopf-schmal", true, 608.0),
        ] {
            let ctx = egui::Context::default();
            let mut cfg = Config {
                root: Some(root.clone()),
                ..Default::default()
            };
            cfg.settings.one_note_layout = true;
            cfg.settings.dark_mode = if dark { 2 } else { 1 };
            crate::theme::install_fonts(&ctx);
            let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
            app.open_wait(opamp.as_ref().unwrap());
            let mut frame = eframe::Frame::_new_kittest();
            let mut output = None;
            for i in 0..5 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(width, 200.0, i), |ui| {
                    eframe::App::ui(&mut app, ui, &mut frame);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), width, 200.0, name);
        }
    }

    /// Visual check of the split view (header bar on the right, divider, hidden with a tab):
    /// `cargo test -p kritzel-desktop --lib split_snapshots -- --ignored`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn split_snapshots() {
        use crate::qa_render;
        let root = qa_render::dir().join("ablage-split");
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "links", "title": "Mitschrift", "created": 1, "modified": 1,
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let path = data.join("links.kritzel");
        crate::host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
        for (name, hidden, ratio) in [
            ("split-mitte", false, 0.5),
            ("split-schmal", false, 0.7),
            ("split-ausgeblendet", true, 0.5),
        ] {
            let ctx = egui::Context::default();
            let cfg = Config {
                root: Some(root.clone()),
                ..Default::default()
            };
            crate::theme::install_fonts(&ctx);
            let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
            app.open_wait(&path);
            {
                let ed = app.editor.as_mut().unwrap();
                let right_meta: DocMeta = serde_json::from_value(serde_json::json!({
                    "id": "rechts", "title": "Skript", "pages": [{"id": "q", "w": 595, "h": 842, "tpl": "GRID"}]
                }))
                .unwrap();
                ed.open_split_for_test(
                    KritzelFile::new(right_meta),
                    PathBuf::from("/Fach/Analysis/Skript Analysis II – Kapitel 4.pdf"),
                    hidden,
                    ratio,
                );
            }
            let mut frame = eframe::Frame::_new_kittest();
            let mut output = None;
            for i in 0..5 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(1280.0, 720.0, i), |ui| {
                    eframe::App::ui(&mut app, ui, &mut frame);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1280.0, 720.0, name);
        }
    }

    #[test]
    fn renaming_coloring_and_moving_a_closed_notebook_writes_its_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-tabs")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "w1", "title": "Woche 1", "created": 1, "modified": 1,
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let path = data.join("w1.kritzel");
        crate::host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.edit_notebook_meta(&path, |meta, now| {
            kritzel_core::library::rename(meta, "Woche 2", now)
        });
        app.edit_notebook_meta(&path, |meta, now| {
            Ok(kritzel_core::library::set_tab_color(
                meta,
                Some(0x1B57A5),
                now,
            ))
        });
        app.edit_notebook_meta(&path, |meta, now| {
            Ok(kritzel_core::library::move_to_folder(meta, "Labor", now))
        });
        let meta = crate::host::read_notebook_meta(&path).unwrap();
        assert_eq!(
            (meta.title.as_str(), meta.folder.as_str()),
            ("Woche 2", "Labor")
        );
        assert_eq!(kritzel_core::library::tab_color(&meta), Some(0x1B57A5));
        let (top, groups) = app.lib.tab_model("");
        assert!(top.is_empty());
        assert_eq!(groups[0].name, "Labor");
        assert_eq!(app.lib.tab_model("Labor").0[0].color, Some(0x1B57A5));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Draw the loading bar over the page area windowlessly: `cargo test -p kritzel-desktop --lib
    /// loading_overlay_snapshot -- --ignored`, image `target/onenote-qa/laden.png`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore]
    fn loading_overlay_snapshot() {
        use crate::qa_render;
        let th = &Theme::DARK;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let (_tx, rx) = std::sync::mpsc::channel();
        let opening = crate::Opening {
            path: PathBuf::from("C:/Fach/00_Kritzel/02.kritzel"),
            title: "02".into(),
            rx,
            since: Instant::now() - std::time::Duration::from_millis(600),
        };
        let (w, h) = (640.0, 360.0);
        let mut output = None;
        for frame in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                let rect = Rect::from_min_max(pos2(0.0, 40.0), pos2(w, h));
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(w, 40.0)),
                    CornerRadius::ZERO,
                    th.head,
                );
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_rgb(250, 250, 250),
                );
                crate::loading_overlay(ui, th, rect, &opening);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "laden");
    }

    #[test]
    fn tab_switch_is_instant_and_keeps_unsaved_edits() {
        let root = std::env::temp_dir().join(format!(
            "kritzel-tab-switch-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let book = |id: &str| {
            let meta: DocMeta = serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "folder": "",
                "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "BLANK"}]
            }))
            .unwrap();
            let path = data.join(format!("{id}.kritzel"));
            crate::host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
            path
        };
        let (a, b) = (book("a"), book("b"));
        let mut app = App::build(
            Config {
                root: Some(root.clone()),
                ..Default::default()
            },
            crate::pen::PenInput::empty(),
            None,
        );
        app.cfg.settings.one_note_layout = true;
        app.open_wait(&a);
        let ed = app.editor.as_mut().unwrap();
        ed.file.meta.title = "A geändert".into();
        ed.dirty = true;
        // Click on tab B: returns immediately, B loads in the background, A stays in place until then and is locked.
        app.open(&b);
        assert!(app.opening.as_ref().is_some_and(|o| o.path == b));
        assert_eq!(
            app.editor.as_ref().unwrap().path.as_deref(),
            Some(a.as_path())
        );
        app.open_wait(&b);
        assert_eq!(
            app.editor.as_ref().unwrap().path.as_deref(),
            Some(b.as_path())
        );
        assert_eq!(app.retiring.len(), 1, "A speichert im Hintergrund");
        // Straight back to A: the in-memory state, not the (possibly still old) file.
        app.open(&a);
        assert!(app.opening.is_none());
        let ed = app.editor.as_mut().unwrap();
        assert_eq!(ed.file.meta.title, "A geändert");
        ed.save().unwrap();
        assert_eq!(
            crate::host::read_notebook_meta(&a).unwrap().title,
            "A geändert"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trashing_an_open_tab_saves_its_edits_and_restores_the_notebook() {
        let root = std::env::temp_dir().join(format!(
            "kritzel-trash-tab-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("gesten.kritzel");
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "gesten", "title": "Gesten", "folder": "Mathe",
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        crate::host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
        let mut app = App::build(
            Config {
                root: Some(root.clone()),
                ..Default::default()
            },
            crate::pen::PenInput::empty(),
            None,
        );
        app.cfg.settings.one_note_layout = true;
        app.open_wait(&path);
        let editor = app.editor.as_mut().unwrap();
        editor.file.meta.title = "Geändert".into();
        editor.dirty = true;
        app.tab_group = "Mathe".into();
        app.trash_tab(&path, "gesten").unwrap();
        assert!(app.editor.is_none());
        assert_eq!(app.lib.current_folder(), "Mathe");
        assert!(app.lib.tab_model("Mathe").0.is_empty());
        assert!(app.notebook_tabs.view(Some(&data), &path).is_none());
        assert_eq!(
            crate::host::read_notebook_meta(&path).unwrap().title,
            "Geändert"
        );
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        for (i, width) in [380.0, 1040.0].into_iter().enumerate() {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(i as f64),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    let editor_head = ui.scope_id().with("notebook_head").with("head_fach");
                    eframe::App::ui(&mut app, ui, &mut frame);
                    assert!(ctx.read_response(editor_head).is_none());
                },
            );
            output.textures_delta.clear();
        }
        app.lib.scan();
        assert!(!app.lib.has_notebook("gesten"));
        app.set_notebook_trashed("gesten", false).unwrap();
        assert_eq!(app.lib.tab_model("Mathe").0[0].title, "Geändert");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tab_colors_are_stable_and_readable() {
        assert_eq!(tab_color("woche-1"), tab_color("woche-1"));
        for id in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            assert_eq!(on_color(tab_color(id)), Color32::WHITE, "{id}");
        }
    }

    #[test]
    fn free_notebook_names_follow_the_title_and_skip_taken_files() {
        let dir =
            std::env::temp_dir().join(format!("kritzel-names-{}-{}", std::process::id(), now_ms()));
        crate::host::fs::create_dir_all(&dir).unwrap();
        crate::host::fs::write(dir.join("Serie 1.kritzel"), b"x").unwrap();
        assert_eq!(free_notebook_name(&dir, "Serie 2", None), "Serie 2.kritzel");
        assert_eq!(
            free_notebook_name(&dir, "serie 1", None),
            "serie 1 (2).kritzel"
        );
        // The notebook's own file does not count as taken when renaming.
        let own = dir.join("Serie 1.kritzel");
        assert_eq!(
            free_notebook_name(&dir, "Serie 1", Some(&own)),
            "Serie 1.kritzel"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
