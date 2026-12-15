//! Optional section tree and page list replacing the Ribbon layout’s notebook tabs. Everything is done in place:
//! a right click (long press on the tablet) opens the menu of a row, dragging sorts, names are typed into the row.

use super::*;
use crate::i18n::{t, trs};
use crate::library::{QUICK_FOLDER, TabEntry};
use crate::new_menu::{self, Extra, New, NewMenu, caption, row as menu_row};
use crate::theme::AppMenu;
use egui::Ui;
use std::collections::HashSet;

enum Section {
    Group(String),
    Notebook(TabEntry),
}

struct Row {
    depth: usize,
    title: String,
    color: Color32,
    /// Folder the row lies in.
    folder: String,
    section: Section,
}

/// A name being typed into a row.
#[derive(Clone, PartialEq)]
enum Rename {
    Section(PathBuf),
    Group(String),
    Page(String),
}

#[derive(Default)]
pub(super) struct Navigation {
    revision: Option<u64>,
    expanded: HashSet<String>,
    folder: Option<String>,
    rows: Vec<Row>,
    collapsed: bool,
    selection: Option<(String, usize)>,
    /// Row being renamed, the text typed so far and whether the field still has to get the focus.
    rename: Option<(Rename, String, bool)>,
    /// Row of a notebook being dragged to another place.
    drag: Option<usize>,
    /// Row of a page being dragged.
    drag_page: Option<usize>,
}

/// Height of the colored line at the top, as above the ribbon.
const LINE: f32 = 2.0;

impl Navigation {
    pub(super) fn is_expanded(&self) -> bool {
        !self.collapsed
    }

    pub(super) fn toggle(&mut self) {
        self.collapsed = !self.collapsed;
    }

    /// Something is typed into a row: pen strokes on the page wait.
    pub(super) fn modal_open(&self) -> bool {
        false
    }

    /// The order of the notebooks changed: the rows are built anew.
    pub(super) fn reorder(&mut self) {
        self.revision = None;
    }

    pub(super) fn dismiss_modal(&mut self) {
        self.rename = None;
        self.drag = None;
        self.drag_page = None;
    }

    fn sync(&mut self, lib: &Library, folder: &str, order: &[String], pinned: &[String]) {
        if self.folder.as_deref() != Some(folder) {
            self.folder = Some(folder.to_owned());
            let mut prefix = String::new();
            for part in folder.split('/').filter(|part| !part.is_empty()) {
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                if self.expanded.insert(prefix.clone()) {
                    self.revision = None;
                }
            }
        }
        // A changed order of the notebooks resets `revision` where it is changed (`reorder`); comparing the whole
        // list in every frame would cost time that grows with the library.
        if self.revision != Some(lib.navigation_revision) {
            self.rows.clear();
            self.collect(lib, "", 0, order, pinned);
            if lib.has_quick_notes() {
                self.group(
                    lib,
                    QUICK_FOLDER.into(),
                    t("Schnelle Notizen").into(),
                    Color32::GOLD,
                    "",
                    0,
                    order,
                    pinned,
                );
            }
            self.revision = Some(lib.navigation_revision);
        }
    }

    fn collect(
        &mut self,
        lib: &Library,
        folder: &str,
        depth: usize,
        order: &[String],
        pinned: &[String],
    ) {
        let (notebooks, groups) = lib.tab_model(folder);
        for entry in ordered(notebooks, order, pinned) {
            self.rows.push(Row {
                depth,
                title: entry.title.clone(),
                color: entry.color.map_or_else(
                    || notebook_tabs::tab_color(&entry.id),
                    |rgb| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
                ),
                folder: folder.to_owned(),
                section: Section::Notebook(entry),
            });
        }
        for group in groups {
            self.group(
                lib,
                group.folder,
                group.name,
                group.color,
                folder,
                depth,
                order,
                pinned,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn group(
        &mut self,
        lib: &Library,
        path: String,
        title: String,
        color: Color32,
        parent: &str,
        depth: usize,
        order: &[String],
        pinned: &[String],
    ) {
        let open = self.expanded.contains(&path);
        self.rows.push(Row {
            depth,
            title,
            color,
            folder: parent.to_owned(),
            section: Section::Group(path.clone()),
        });
        if open {
            self.collect(lib, &path, depth + 1, order, pinned);
        }
    }
}

/// Notebooks in their own order (dragged in the tabs or here), pinned ones first.
pub(super) fn ordered(tabs: Vec<TabEntry>, order: &[String], pinned: &[String]) -> Vec<TabEntry> {
    let ids: Vec<&str> = tabs.iter().map(|t| t.id.as_str()).collect();
    let order = kritzel_core::library::tab_order(&ids, order);
    let mut slots: Vec<Option<TabEntry>> = tabs.into_iter().map(Some).collect();
    let mut ordered: Vec<_> = order.into_iter().filter_map(|i| slots[i].take()).collect();
    kritzel_core::tab_groups::sort_pinned(&mut ordered, |t| pinned.iter().any(|p| p == &t.id));
    ordered
}

/// Where a dragged row lands: before row `index`, or into the group of row `index`.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drop {
    Before(usize),
    Into(usize),
}

fn drop_at(rects: &[(usize, Rect)], y: f32, groups: &[bool], count: usize) -> Drop {
    for &(i, rect) in rects {
        if y < rect.top() + rect.height() * 0.3 {
            return Drop::Before(i);
        }
        if groups[i] && y < rect.top() + rect.height() * 0.7 {
            return Drop::Into(i);
        }
        if y < rect.bottom() {
            return Drop::Before(i + 1);
        }
    }
    Drop::Before(rects.last().map_or(count, |(i, _)| i + 1))
}

/// Is the context menu of this row asked for or open? Only then it is built: a closed egui popup still writes to the
/// memory every frame, and the list has a row per notebook.
fn menu_wanted(response: &egui::Response) -> bool {
    response.secondary_clicked()
        || response.long_touched()
        || egui::Popup::is_id_open(&response.ctx, egui::Popup::default_response_id(response))
}

/// Text field in place of a row's title. Returns the name when typing is done (Enter or a click elsewhere), and
/// `Some("")` when it was cancelled.
fn rename_field(
    ui: &mut Ui,
    rect: Rect,
    text: &mut String,
    focus: &mut bool,
    hint: &str,
) -> Option<String> {
    let field = ui.put(
        rect.shrink2(vec2(6.0, 2.0)),
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .font(font(13.0, W::Regular))
            .margin(egui::Margin::symmetric(6, 3)),
    );
    if std::mem::take(focus) {
        // The old name is selected: typing replaces it.
        let mut state =
            egui::text_edit::TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
        let all = egui::text::CCursorRange::select_all_str(text);
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), field.id);
        field.request_focus();
    }
    if !field.lost_focus() {
        return None;
    }
    let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
    Some(if cancelled {
        String::new()
    } else {
        text.trim().to_owned()
    })
}

impl Navigation {
    #[allow(clippy::too_many_arguments)]
    fn sections(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        height: f32,
        active: Option<&Path>,
        icons: &mut icons::Icons,
        menu: NewMenu<'_>,
        lib: &Library,
    ) -> Option<SectionAction> {
        let mut action = None;
        let mut rects: Vec<(usize, Rect)> = Vec::new();
        let area = egui::ScrollArea::vertical()
            .id_salt("sections")
            .max_height(ui.available_height() - 24.0);
        crate::wheel_scroll::vertical_rows(
            ui,
            "sections",
            area,
            height,
            self.rows.len(),
            |ui, visible| {
                for i in visible {
                    let row = &self.rows[i];
                    let (prefix, selected) = match &row.section {
                        Section::Group(path) => (
                            if self.expanded.contains(path) {
                                "▾"
                            } else {
                                "▸"
                            },
                            false,
                        ),
                        Section::Notebook(entry) => ("", active == Some(entry.path.as_path())),
                    };
                    let renaming = match (&self.rename, &row.section) {
                        (Some((Rename::Section(path), ..)), Section::Notebook(entry)) => {
                            *path == entry.path
                        }
                        (Some((Rename::Group(path), ..)), Section::Group(group)) => path == group,
                        _ => false,
                    };
                    let shown = if renaming { "" } else { row.title.as_str() };
                    let response = nav_row(
                        ui,
                        th,
                        shown,
                        height,
                        row.depth,
                        prefix,
                        Some(row.color),
                        selected,
                    );
                    rects.push((i, response.rect));
                    if renaming && let Some((what, text, focus)) = &mut self.rename {
                        let indent =
                            35.0 + (row.depth as f32 * 12.0).min(response.rect.width() * 0.28);
                        let field = response
                            .rect
                            .with_min_x(response.rect.left() + indent - 6.0);
                        if let Some(name) = rename_field(ui, field, text, focus, &row.title) {
                            if !name.is_empty() && name != row.title {
                                action = match (what.clone(), &row.section) {
                                    (Rename::Group(path), _) => {
                                        Some(SectionAction::RenameGroup(path, name))
                                    }
                                    (_, Section::Notebook(entry)) => {
                                        Some(SectionAction::Rename(entry.path.clone(), name))
                                    }
                                    _ => None,
                                };
                            }
                            self.rename = None;
                        }
                        continue;
                    }
                    if response.clicked() {
                        match &row.section {
                            Section::Group(path) => {
                                if !self.expanded.remove(path) {
                                    self.expanded.insert(path.clone());
                                }
                                self.revision = None;
                            }
                            Section::Notebook(entry) if !selected => {
                                action = Some(SectionAction::Open(entry.path.clone()));
                            }
                            Section::Notebook(_) => {}
                        }
                    }
                    if response.drag_started() && matches!(row.section, Section::Notebook(_)) {
                        self.drag = Some(i);
                    }
                    if !menu_wanted(&response) {
                        continue;
                    }
                    egui::Popup::context_menu(&response)
                        .app_menu()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            new_menu::scrolling(ui, 270.0, |ui| {
                                let chosen = match &row.section {
                                    Section::Notebook(entry) => {
                                        let near = neighbors(&self.rows, i);
                                        section_menu(ui, th, icons, entry, &row.folder, lib, near)
                                    }
                                    Section::Group(path) if path == QUICK_FOLDER => None,
                                    Section::Group(path) => group_menu(ui, th, icons, path, menu),
                                };
                                if let Some(chosen) = chosen {
                                    if let SectionAction::StartRename(what) = &chosen {
                                        self.rename = Some((what.clone(), row.title.clone(), true));
                                    } else {
                                        action = Some(chosen);
                                    }
                                    ui.close();
                                }
                            });
                        });
                }
            },
        );
        // Below the rows: a right click (long press) offers everything new.
        let rest = ui.available_rect_before_wrap();
        let free = ui.allocate_rect(rest, egui::Sense::click());
        if menu_wanted(&free) {
            egui::Popup::context_menu(&free)
                .app_menu()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    new_menu::scrolling(ui, NewMenu::WIDTH, |ui| {
                        if let Some(new) = menu.show(ui, th, icons) {
                            action = Some(SectionAction::New(new, menu.folder.to_owned()));
                        }
                    });
                });
        }
        if let Some(from) = self.drag {
            let groups: Vec<bool> = self
                .rows
                .iter()
                .map(|row| matches!(row.section, Section::Group(_)))
                .collect();
            let (pointer, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_down()));
            let target = pointer.map(|p| drop_at(&rects, p.y, &groups, self.rows.len()));
            if down {
                let painter = ui.painter();
                match target {
                    Some(Drop::Before(i)) => {
                        let y = rects
                            .iter()
                            .find(|(r, _)| *r == i)
                            .map(|(_, rect)| rect.top())
                            .or_else(|| rects.last().map(|(_, rect)| rect.bottom()));
                        if let Some(y) = y {
                            let x = ui.max_rect().x_range();
                            painter.hline(x, y, Stroke::new(2.0, th.acc));
                        }
                    }
                    Some(Drop::Into(i)) => {
                        if let Some((_, rect)) = rects.iter().find(|(r, _)| *r == i) {
                            let stroke = Stroke::new(1.5, th.acc);
                            painter.rect_stroke(rect.shrink(1.0), 6.0, stroke, StrokeKind::Inside);
                        }
                    }
                    None => {}
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                self.drag = None;
                if let Some(target) = target {
                    action = self.dropped(from, target).or(action);
                }
            }
        }
        action
    }

    /// The notebook of row `from` was let go at `target`.
    fn dropped(&self, from: usize, target: Drop) -> Option<SectionAction> {
        let Section::Notebook(entry) = &self.rows.get(from)?.section else {
            return None;
        };
        let (folder, before) = match target {
            Drop::Into(i) => match &self.rows[i].section {
                Section::Group(path) => (path.clone(), None),
                Section::Notebook(_) => return None,
            },
            Drop::Before(i) if i == from || i == from + 1 => return None,
            Drop::Before(i) => match self.rows.get(i) {
                Some(row) => match &row.section {
                    Section::Notebook(next) => (row.folder.clone(), Some(next.id.clone())),
                    Section::Group(_) => (row.folder.clone(), None),
                },
                None => (self.rows.last()?.folder.clone(), None),
            },
        };
        (folder != QUICK_FOLDER).then(|| SectionAction::Order {
            path: entry.path.clone(),
            id: entry.id.clone(),
            folder,
            before,
        })
    }

    fn pages(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        height: f32,
        ed: &mut Editor,
        icons: &mut icons::Icons,
    ) -> Option<String> {
        let mut action = None;
        let add = egui::Button::new(t("Seite hinzufügen"));
        if ui.add_sized([ui.available_width(), height], add).clicked() {
            action = Some(PageAction::Add);
        }
        let (active_row, pages) = ed.navigation_page_indices();
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("navigation_pages", &ed.file.meta.id))
            .max_height(ui.available_height());
        let selection = (&ed.file.meta.id, active_row);
        if self.selection.as_ref().map(|(id, row)| (id, *row)) != Some(selection) {
            if self
                .selection
                .as_ref()
                .is_some_and(|(id, _)| id != selection.0)
                && matches!(self.rename, Some((Rename::Page(_), ..)))
            {
                self.rename = None;
            }
            let stride = height + ui.spacing().item_spacing.y;
            scroll = scroll.vertical_scroll_offset(
                (active_row as f32 * stride - ui.available_height() * 0.5).max(0.0),
            );
            self.selection = Some((selection.0.clone(), active_row));
        }
        let mut rects: Vec<(usize, Rect)> = Vec::new();
        crate::wheel_scroll::vertical_rows(
            ui,
            "navigation_pages",
            scroll,
            height,
            pages.len(),
            |ui, visible| {
                for row in visible {
                    let index = pages[row];
                    let page = &ed.file.meta.pages[index];
                    let number = trs(format!("Seite {}", row + 1));
                    let title = page.title().unwrap_or(&number).to_owned();
                    let renaming =
                        matches!(&self.rename, Some((Rename::Page(id), ..)) if *id == page.id);
                    let response = ui
                        .push_id(&page.id, |ui| {
                            let shown = if renaming { "" } else { title.as_str() };
                            let depth = page.navigation_depth();
                            nav_row(ui, th, shown, height, depth, "", None, active_row == row)
                        })
                        .inner;
                    rects.push((row, response.rect));
                    if renaming && let Some((_, text, focus)) = &mut self.rename {
                        if let Some(name) = rename_field(ui, response.rect, text, focus, &number) {
                            let old = page.title().unwrap_or_default();
                            if name != old && !(name.is_empty() && old.is_empty()) {
                                action = Some(PageAction::Rename(page.id.clone(), name));
                            }
                            self.rename = None;
                        }
                        continue;
                    }
                    if response.clicked() && ed.current_page_index() != index {
                        action = Some(PageAction::Open(index));
                    }
                    if response.drag_started() {
                        self.drag_page = Some(row);
                    }
                    if !menu_wanted(&response) {
                        continue;
                    }
                    egui::Popup::context_menu(&response)
                        .app_menu()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            new_menu::scrolling(ui, 220.0, |ui| {
                                if let Some(chosen) = page_menu(ui, th, icons, &pages, row, page) {
                                    action = Some(chosen);
                                    ui.close();
                                }
                            });
                        });
                }
            },
        );
        if let Some(from) = self.drag_page.filter(|from| *from < pages.len()) {
            let (pointer, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_down()));
            let no_groups = vec![false; pages.len()];
            let target = pointer.map(|p| drop_at(&rects, p.y, &no_groups, pages.len()));
            if down {
                if let Some(Drop::Before(i)) = target {
                    let y = rects
                        .iter()
                        .find(|(r, _)| *r == i)
                        .map(|(_, rect)| rect.top())
                        .or_else(|| rects.last().map(|(_, rect)| rect.bottom()));
                    if let Some(y) = y {
                        let x = ui.max_rect().x_range();
                        ui.painter().hline(x, y, Stroke::new(2.0, th.acc));
                    }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                self.drag_page = None;
                if let Some(Drop::Before(i)) = target
                    && i != from
                    && i != from + 1
                {
                    let to = if i > from { pages[i - 1] } else { pages[i] };
                    action = Some(PageAction::Move(pages[from], to));
                }
            }
        }
        let mut toast = None;
        match action.filter(|_| !ed.drawing()) {
            Some(PageAction::Open(index)) => ed.open_navigation_page(index),
            Some(PageAction::Add) => {
                if let Some(index) = ed.add_navigation_page() {
                    let id = ed.file.meta.pages[index].id.clone();
                    self.rename = Some((Rename::Page(id), String::new(), true));
                }
            }
            Some(PageAction::Rename(id, title)) => ed.rename_navigation_page(&id, &title),
            Some(PageAction::StartRename(id, title)) => {
                self.rename = Some((Rename::Page(id), title, true));
            }
            Some(PageAction::Move(from, to)) => ed.move_page_to(from, to),
            Some(PageAction::Duplicate(index)) => {
                ed.open_navigation_page(index);
                ed.duplicate_page();
            }
            Some(PageAction::Delete(index)) => {
                ed.open_navigation_page(index);
                toast = Some(match ed.delete_current_page() {
                    Ok(()) => t("Seite gelöscht. Strg+Z holt sie zurück.").to_owned(),
                    Err(error) => error,
                });
            }
            None => {}
        }
        toast
    }
}

/// For the notebook in row `i`, where "up" and "down" put it: before the previous one, or before the one after
/// the next (`Some(None)`: at the end). `None` where it cannot go further.
fn neighbors(rows: &[Row], i: usize) -> [Option<Option<String>>; 2] {
    let folder = &rows[i].folder;
    let siblings: Vec<&str> = rows
        .iter()
        .filter(|row| row.folder == *folder)
        .filter_map(|row| match &row.section {
            Section::Notebook(entry) => Some(entry.id.as_str()),
            Section::Group(_) => None,
        })
        .collect();
    let Section::Notebook(entry) = &rows[i].section else {
        return [None, None];
    };
    let Some(at) = siblings.iter().position(|id| *id == entry.id) else {
        return [None, None];
    };
    let up = at.checked_sub(1).map(|k| Some(siblings[k].to_owned()));
    let down = (at + 1 < siblings.len()).then(|| siblings.get(at + 2).map(|id| (*id).to_owned()));
    [up, down]
}

enum SectionAction {
    Open(PathBuf),
    Library,
    New(New, String),
    StartRename(Rename),
    Rename(PathBuf, String),
    RenameGroup(String, String),
    Color(PathBuf, Option<u32>),
    Move(PathBuf, String),
    /// Put a notebook into `folder`, before the one with the ID `before` (at the end without).
    Order {
        path: PathBuf,
        id: String,
        folder: String,
        before: Option<String>,
    },
    Duplicate(PathBuf),
    Trash(PathBuf, String),
    DissolveGroup(String),
    TogglePages,
}

/// Menu of a notebook or note in the list.
fn section_menu(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    entry: &TabEntry,
    folder: &str,
    lib: &Library,
    near: [Option<Option<String>>; 2],
) -> Option<SectionAction> {
    if entry.placeholder {
        ui.label(t("Das Heft wird beim Öffnen geladen."));
        return None;
    }
    let mut chosen = None;
    let plain = Extra::default;
    if menu_row(ui, th, icons, "mi_Edit", t("Umbenennen"), plain()).clicked() {
        chosen = Some(SectionAction::StartRename(Rename::Section(
            entry.path.clone(),
        )));
    }
    if menu_row(ui, th, icons, "r_dup", t("Duplizieren"), plain()).clicked() {
        chosen = Some(SectionAction::Duplicate(entry.path.clone()));
    }
    for (place, icon, label) in near
        .into_iter()
        .zip([("r_up", "Nach oben"), ("r_down", "Nach unten")])
        .map(|(p, (i, l))| (p, i, l))
    {
        let row = ui
            .add_enabled_ui(place.is_some(), |ui| {
                menu_row(ui, th, icons, icon, t(label), plain())
            })
            .inner;
        if row.clicked()
            && let Some(before) = place
        {
            chosen = Some(SectionAction::Order {
                path: entry.path.clone(),
                id: entry.id.clone(),
                folder: folder.to_owned(),
                before,
            });
        }
    }
    caption(ui, th, t("Farbe"));
    ui.horizontal_wrapped(|ui| {
        ui.add_space(8.0);
        let auto = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::click());
        let ring = if entry.color.is_none() {
            th.acc
        } else {
            th.line2
        };
        ui.painter()
            .circle_stroke(auto.0.center(), 9.0, Stroke::new(1.5, ring));
        ui.painter().text(
            auto.0.center(),
            Align2::CENTER_CENTER,
            "A",
            font(10.5, W::Semi),
            th.muted,
        );
        if auto.1.on_hover_text(t("Automatische Farbe")).clicked() {
            chosen = Some(SectionAction::Color(entry.path.clone(), None));
        }
        for value in notebook_tabs::TAB_COLORS {
            let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::click());
            let color = Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8);
            ui.painter().circle_filled(rect.center(), 9.0, color);
            if entry.color == Some(value) {
                ui.painter()
                    .circle_stroke(rect.center(), 12.0, Stroke::new(2.0, th.acc));
            }
            if response.clicked() {
                chosen = Some(SectionAction::Color(entry.path.clone(), Some(value)));
            }
        }
    });
    caption(ui, th, t("Verschieben nach"));
    let unfold = ui.scope_id().with("move");
    let open = ui.data(|d| d.get_temp::<bool>(unfold).unwrap_or(false));
    let here = if folder.is_empty() {
        t("Oberste Ebene").to_owned()
    } else {
        folder.rsplit('/').next().unwrap_or(folder).to_owned()
    };
    let extra = Extra {
        unfolded: Some(open),
        hint: Some(&here),
        ..Default::default()
    };
    if menu_row(ui, th, icons, "lib_folder", t("Andere Gruppe"), extra).clicked() {
        ui.data_mut(|d| d.insert_temp(unfold, !open));
    }
    if open {
        // Only read while the list is open: it walks the whole library.
        let folders = lib.all_folders();
        let top = String::new();
        for target in std::iter::once(&top).chain(&folders) {
            if target == folder || target == QUICK_FOLDER {
                continue;
            }
            let label = if target.is_empty() {
                t("Oberste Ebene").to_owned()
            } else {
                target.replace('/', " › ")
            };
            let extra = Extra {
                indent: 18.0,
                ..Default::default()
            };
            if menu_row(ui, th, icons, "r_group", &label, extra).clicked() {
                chosen = Some(SectionAction::Move(entry.path.clone(), target.clone()));
            }
        }
    }
    ui.separator();
    let extra = Extra {
        danger: true,
        ..Default::default()
    };
    let trash = menu_row(ui, th, icons, "mi_Delete", t("In den Papierkorb"), extra);
    if trash.clicked() {
        chosen = Some(SectionAction::Trash(entry.path.clone(), entry.id.clone()));
    }
    chosen
}

/// Menu of a group: rename, everything new inside it, dissolve.
fn group_menu(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    path: &str,
    menu: NewMenu<'_>,
) -> Option<SectionAction> {
    let mut chosen = None;
    if menu_row(ui, th, icons, "mi_Edit", t("Umbenennen"), Extra::default()).clicked() {
        chosen = Some(SectionAction::StartRename(Rename::Group(path.to_owned())));
    }
    let menu = NewMenu {
        folder: path,
        ..menu
    };
    if let Some(new) = menu.show(ui, th, icons) {
        chosen = Some(SectionAction::New(new, path.to_owned()));
    }
    ui.separator();
    let extra = Extra {
        hint: Some(t("Die Hefte kommen eine Ebene höher")),
        ..Default::default()
    };
    if menu_row(ui, th, icons, "r_group", t("Gruppe auflösen"), extra).clicked() {
        chosen = Some(SectionAction::DissolveGroup(path.to_owned()));
    }
    chosen
}

enum PageAction {
    Open(usize),
    Add,
    StartRename(String, String),
    Rename(String, String),
    Move(usize, usize),
    Duplicate(usize),
    Delete(usize),
}

fn page_menu(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    pages: &[usize],
    row: usize,
    page: &kritzel_core::model::PageRef,
) -> Option<PageAction> {
    let index = pages[row];
    let mut chosen = None;
    let plain = Extra::default;
    if menu_row(ui, th, icons, "mi_Edit", t("Umbenennen"), plain()).clicked() {
        let title = page.title().unwrap_or_default().to_owned();
        chosen = Some(PageAction::StartRename(page.id.clone(), title));
    }
    if menu_row(ui, th, icons, "r_dup", t("Duplizieren"), plain()).clicked() {
        chosen = Some(PageAction::Duplicate(index));
    }
    let up = ui
        .add_enabled_ui(row > 0, |ui| {
            menu_row(ui, th, icons, "r_up", t("Nach oben"), plain())
        })
        .inner;
    if up.clicked() {
        chosen = Some(PageAction::Move(index, pages[row - 1]));
    }
    let down = ui
        .add_enabled_ui(row + 1 < pages.len(), |ui| {
            menu_row(ui, th, icons, "r_down", t("Nach unten"), plain())
        })
        .inner;
    if down.clicked() {
        chosen = Some(PageAction::Move(index, pages[row + 1]));
    }
    ui.separator();
    let extra = Extra {
        hint: Some(t("Strg+Z holt sie zurück")),
        danger: true,
        ..Default::default()
    };
    let delete = ui
        .add_enabled_ui(pages.len() > 1, |ui| {
            menu_row(ui, th, icons, "mi_Delete", t("Seite löschen"), extra)
        })
        .inner;
    if delete.clicked() {
        chosen = Some(PageAction::Delete(index));
    }
    chosen
}

#[allow(clippy::too_many_arguments)]
fn nav_row(
    ui: &mut Ui,
    th: &Theme,
    title: &str,
    height: f32,
    depth: usize,
    prefix: &str,
    color: Option<Color32>,
    selected: bool,
) -> egui::Response {
    // On the tablet a finger drag scrolls the list; sorting is in the menu of the row there.
    let sense = if cfg!(target_os = "android") {
        egui::Sense::click()
    } else {
        egui::Sense::click_and_drag()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, title)
    });
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(
            rect.shrink2(vec2(3.0, 1.0)),
            6.0,
            if selected { th.accc } else { th.hover() },
        );
    }
    let x = rect.left() + 10.0 + (depth as f32 * 12.0).min(rect.width() * 0.28);
    if let Some(color) = color {
        painter.rect_filled(
            Rect::from_center_size(pos2(x + 16.0, rect.center().y), vec2(4.0, 16.0)),
            2.0,
            color,
        );
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            prefix,
            font(13.0, W::Medium),
            th.muted,
        );
    }
    let start = x + if color.is_some() { 25.0 } else { 0.0 };
    let text = egui::WidgetText::from(title).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.right() - start - 8.0).max(0.0),
        font(13.0, if selected { W::Semi } else { W::Regular }),
    );
    painter.galley(
        pos2(start, rect.center().y - text.size().y * 0.5),
        text,
        th.ink,
    );
    if title.is_empty() {
        response
    } else {
        response.on_hover_text(title)
    }
}

fn region(ui: &mut Ui, rect: Rect, fill: Color32, id: &'static str) -> Ui {
    ui.painter().rect_filled(rect, 0.0, fill);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect.shrink(6.0)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child
}

/// Small square button with an icon.
fn icon_button(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    size: f32,
    icon: &'static str,
    hint: &str,
    on: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, hint));
    let fill = if on {
        th.accc
    } else if response.hovered() {
        th.hover()
    } else {
        th.hover().gamma_multiply(0.6)
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    let color = if on { th.acc } else { th.ink };
    icons.paint(ui.painter(), rect.center(), 16.0, icon, color);
    response.on_hover_text(hint)
}

impl App {
    pub(super) fn notebook_navigation_ui(&mut self, ui: &mut Ui, th: &Theme) -> Ui {
        let full = ui.max_rect();
        let compact = full.width() < 640.0;
        // Keep 48 dp touch targets on the tablet.
        let row = if cfg!(target_os = "android") {
            48.0
        } else {
            28.0
        };
        // A note has no pages; a notebook shows them unless they were put away.
        let pages = self.editor.is_some() && self.cfg.settings.navigation_pages;
        let mut body = full;
        let mut area = full;
        if compact {
            area.max.y = area.top() + area.height() * 0.36;
            body.min.y = area.bottom();
        } else {
            let width = if pages {
                (full.width() * 0.34).min(340.0)
            } else {
                (full.width() * 0.2).clamp(170.0, 220.0)
            };
            area.max.x = area.left() + width;
            body.min.x = area.right();
        }
        // The line in the color of the open notebook runs on above the ribbon or the note.
        let color = match (&self.editor, &self.note) {
            (Some(ed), _) if ed.path.is_some() => notebook_tabs::notebook_color(&ed.file.meta),
            (None, Some(note)) => self
                .lib
                .meta_of(&note.path)
                .map_or(th.acc, notebook_tabs::notebook_color),
            _ => th.acc,
        };
        let line = Rect::from_min_size(area.min, vec2(area.width(), LINE));
        ui.painter().rect_filled(line, 0.0, color);
        area.min.y = line.bottom();
        let mut action = None;
        let mut head = None;
        let mut toast = None;
        {
            let division = if pages {
                area.left() + area.width() * 0.53
            } else {
                area.right()
            };
            let sections = Rect::from_min_max(area.min, pos2(division, area.bottom()));
            let folder = self.document_folder();
            let active = self.open_path().map(Path::to_path_buf);
            let menu = self.new_menu(true);
            let settings = &self.cfg.settings;
            self.navigation.sync(
                &self.lib,
                &folder,
                &settings.tab_order,
                &settings.pinned_tabs,
            );
            let mut section_ui = region(ui, sections, th.surface, "navigation_sections");
            section_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let buttons = if self.editor.is_some() { 2.0 } else { 1.0 };
                let width = ui.available_width() - buttons * (row + 4.0);
                // The subject picker leads to the library and to other subjects (user wish 2026-12-13: it moved here
                // from the header). New notebooks come from the "+" beside it.
                let name = self.fach_name();
                let picker = crate::widgets::dropdown(ui, th, &mut self.icons, &name, false, width);
                let picker = if cfg!(target_os = "android") {
                    picker
                } else {
                    picker.on_hover_text(t("Bibliothek öffnen, Fach wechseln"))
                };
                ui.add_space((width - picker.rect.width()).max(0.0));
                egui::Popup::menu(&picker)
                    .app_menu()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        if let Some(chosen) = self.subject_menu(ui, th, None) {
                            head = Some(chosen);
                            ui.close();
                        }
                    });
                let menu = NewMenu {
                    folder: &folder,
                    ..menu
                };
                let size = vec2(row, row);
                if let Some(new) = new_menu::plus_button(ui, size, th, &mut self.icons, menu) {
                    action = Some(SectionAction::New(new, folder.clone()));
                }
                if self.editor.is_some() {
                    let hint = t(if pages {
                        "Seitenliste ausblenden"
                    } else {
                        "Seitenliste einblenden"
                    });
                    let toggle = icon_button(ui, th, &mut self.icons, row, "r_side", hint, pages);
                    if toggle.clicked() {
                        action = Some(SectionAction::TogglePages);
                    }
                }
            });
            let menu = NewMenu {
                folder: &folder,
                ..menu
            };
            if let Some(chosen) = self.navigation.sections(
                &mut section_ui,
                th,
                row,
                active.as_deref(),
                &mut self.icons,
                menu,
                &self.lib,
            ) {
                action = Some(chosen);
            }
            if pages {
                let rect = Rect::from_min_max(pos2(division, area.top()), area.max);
                let mut page_ui = region(ui, rect, th.surface2, "navigation_page_list");
                page_ui.add_enabled_ui(self.opening.is_none(), |ui| {
                    if let Some(ed) = &mut self.editor {
                        toast = self.navigation.pages(ui, th, row, ed, &mut self.icons);
                    }
                });
            }
            if self.editor.as_ref().is_some_and(Editor::drawing) {
                action = None;
                head = None;
            }
        }
        match head {
            Some(notebook_tabs::HeadAction::Library) => action = Some(SectionAction::Library),
            #[cfg(not(target_arch = "wasm32"))]
            Some(notebook_tabs::HeadAction::Locations) => self.locations_ui.open = true,
            #[cfg(not(target_arch = "wasm32"))]
            Some(notebook_tabs::HeadAction::SelectLocation(id)) => {
                let ctx = ui.ctx().clone();
                self.select_location(&ctx, id);
            }
            _ => {}
        }
        if let Some(ed) = &mut self.editor {
            ed.navigation_pages = true;
        }
        if let Some(message) = toast {
            self.toast(message);
        }
        if let Some(action) = action {
            let ctx = ui.ctx().clone();
            self.section_action(&ctx, action);
        }
        ui.new_child(
            egui::UiBuilder::new()
                .id_salt("navigation_body")
                .max_rect(body),
        )
    }

    fn section_action(&mut self, ctx: &egui::Context, action: SectionAction) {
        match action {
            SectionAction::Open(path) => self.open(&path),
            SectionAction::Library => self.go_home(),
            SectionAction::New(New::Folder, parent) => self.new_group(&parent),
            SectionAction::New(new, folder) => {
                self.create(ctx, new, &folder, true);
                // A new notebook gets its name right in the list; a note in its own title.
                if matches!(new, New::Default | New::Endless) {
                    let path = self
                        .opening
                        .as_ref()
                        .map(|opening| opening.path.clone())
                        .or_else(|| self.open_path().map(Path::to_path_buf));
                    if let Some(path) = path {
                        let title = self.lib.title_of(&path).unwrap_or_default().to_owned();
                        self.navigation.rename = Some((Rename::Section(path), title, true));
                    }
                }
            }
            SectionAction::StartRename(what) => {
                self.navigation.rename = Some((what, String::new(), true));
            }
            SectionAction::Rename(path, name) => self.rename_notebook(&path, &name),
            SectionAction::RenameGroup(path, name) => {
                self.folder_action(library::Action::FolderRename(path, name));
                self.navigation.revision = None;
            }
            SectionAction::Color(path, color) => {
                self.edit_notebook_meta(&path, |meta, now| {
                    Ok(kritzel_core::library::set_tab_color(meta, color, now))
                });
            }
            SectionAction::Move(path, folder) => self.move_section(&path, &folder),
            SectionAction::Order {
                path,
                id,
                folder,
                before,
            } => {
                let from = self.lib.meta_of(&path).map(|meta| meta.folder.clone());
                if from.as_deref() != Some(folder.as_str()) {
                    self.move_section(&path, &folder);
                }
                let settings = &self.cfg.settings;
                let (tabs, _) = self.lib.tab_model(&folder);
                let mut ids: Vec<String> =
                    ordered(tabs, &settings.tab_order, &settings.pinned_tabs)
                        .into_iter()
                        .map(|tab| tab.id)
                        .collect();
                if !ids.contains(&id) {
                    ids.push(id.clone());
                }
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                let order = kritzel_core::library::move_tab(
                    &settings.tab_order,
                    &ids,
                    &id,
                    before.as_deref(),
                );
                if order != self.cfg.settings.tab_order {
                    self.cfg.settings.tab_order = order;
                    self.navigation.reorder();
                    if let Err(error) = self.cfg.save() {
                        self.toast(error);
                    }
                }
            }
            SectionAction::Duplicate(path) => self.duplicate_notebook(&path),
            SectionAction::Trash(path, id) => {
                if let Err(error) = self.trash_tab(&path, &id) {
                    self.toast(error);
                }
            }
            SectionAction::DissolveGroup(path) => {
                self.folder_action(library::Action::FolderDelete(path));
                self.navigation.revision = None;
            }
            SectionAction::TogglePages => {
                self.cfg.settings.navigation_pages = !self.cfg.settings.navigation_pages;
                if let Err(error) = self.cfg.save() {
                    self.toast(error);
                }
            }
        }
    }

    fn move_section(&mut self, path: &Path, folder: &str) {
        let folder = kritzel_core::library::normalize_folder(folder);
        let changed = self.edit_notebook_meta(path, |meta, now| {
            Ok(kritzel_core::library::move_to_folder(meta, &folder, now))
        });
        if changed && self.open_path() == Some(path) {
            self.tab_group = folder.clone();
        }
        self.navigation.expanded.insert(folder);
        self.navigation.revision = None;
    }

    /// A new group with a free name, named right in the list.
    fn new_group(&mut self, parent: &str) {
        let parent = if parent == QUICK_FOLDER { "" } else { parent };
        let base = t("Neue Gruppe");
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    base.to_owned()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|name| {
                let path = kritzel_core::library::normalize_folder(&format!("{parent}/{name}"));
                !self.lib.has_folder(&path)
            })
            .unwrap_or_else(|| base.to_owned());
        match self.lib.create_folder(parent, &name, None, None) {
            Ok(path) => {
                if !parent.is_empty() {
                    self.navigation.expanded.insert(parent.to_owned());
                }
                self.navigation.revision = None;
                self.navigation.rename = Some((Rename::Group(path), name, true));
            }
            Err(error) => self.toast(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label_position(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Pos2> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                let center = text.pos + text.galley.size() / 2.0;
                shape.clip_rect.contains(center).then_some(center)
            }
            _ => None,
        })
    }

    #[test]
    fn navigation_replaces_only_ribbon_tabs_and_opens_named_pages() {
        let root =
            std::env::temp_dir().join(format!("kritzel-nav-{}-{}", std::process::id(), now_ms()));
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("section.kritzel");
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "section", "title": "Workshop", "folder": "Example/Exercises",
            "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "BLANK", "endless": true, "title": "Introduction"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "BLANK", "endless": true, "title": "Practice questions"},
            ]
        })).unwrap();
        host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut app = App::build(
            Config {
                root: Some(root.clone()),
                ..Default::default()
            },
            PenInput::empty(),
            None,
        );
        app.open_wait(&path);
        assert!(!app.uses_notebook_navigation());
        app.cfg.settings.show_notebook_navigation = true;
        app.cfg.settings.one_note_layout = false;
        assert!(!app.uses_notebook_navigation());
        app.cfg.settings.one_note_layout = true;

        let mut frame = eframe::Frame::_new_kittest();
        let mut draw = |app: &mut App, pass, events| {
            let mut raw = crate::qa_render::input(1200.0, 800.0, pass);
            raw.events = events;
            let mut output = ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut frame));
            output.textures_delta.clear();
            output
        };
        let _ = draw(&mut app, 0, vec![]);
        let out = draw(&mut app, 1, vec![]);
        let title = label_position(&out.shapes, "Practice questions")
            .expect("page label should be visible");
        assert!(title.x < 450.0);
        for (pass, pressed) in [(2, true), (3, false)] {
            let _ = draw(
                &mut app,
                pass,
                vec![
                    egui::Event::PointerMoved(title),
                    egui::Event::PointerButton {
                        pos: title,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.editor.as_ref().unwrap().current_page_index(), 1);
        let ed = app.editor.as_mut().unwrap();
        let new_page = ed.add_navigation_page().unwrap();
        assert_eq!(ed.file.meta.pages[new_page].endless, Some(true));
        let new_id = ed.file.meta.pages[new_page].id.clone();
        ed.rename_navigation_page(&new_id, "Summary");
        ed.move_page_to(new_page, 1);
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert_eq!(reopened.meta.pages[1].title(), Some("Summary"));
        assert_eq!(reopened.meta.pages[2].title(), Some("Practice questions"));
        let _ = std::fs::remove_dir_all(root);
    }
}
