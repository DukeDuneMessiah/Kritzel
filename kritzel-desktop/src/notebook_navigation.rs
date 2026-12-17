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
    /// Colors of open ancestor groups, painted as vertical rails to the left of child rows.
    rails: Vec<Color32>,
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
    /// Collapsed parent pages in the page list (by page ID).
    collapsed_pages: HashSet<String>,
    folder: Option<String>,
    rows: Vec<Row>,
    collapsed: bool,
    selection: Option<(String, usize)>,
    /// Row being renamed, the text typed so far and whether the field still has to get the focus.
    rename: Option<(Rename, String, bool)>,
    /// Last click on a row, for instant double-click inline rename without delaying the first click.
    last_click: Option<(Rename, Instant)>,
    /// Row of a notebook being dragged to another place.
    drag: Option<usize>,
    /// Visible row index of a page being dragged.
    drag_page: Option<usize>,
}

/// True if `target` was clicked again within 300 ms; the first click still acts immediately without delay.
fn double_clicked(last_click: &mut Option<(Rename, Instant)>, target: Rename) -> bool {
    if cfg!(target_os = "android") {
        return false;
    }
    let now = Instant::now();
    let hit = last_click
        .as_ref()
        .is_some_and(|(prev, at)| *prev == target && now.duration_since(*at).as_millis() < 300);
    *last_click = if hit { None } else { Some((target, now)) };
    hit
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
        self.last_click = None;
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
            self.collect(lib, "", 0, &[], order, pinned);
            if lib.has_quick_notes() {
                self.group(
                    lib,
                    QUICK_FOLDER.into(),
                    t("Schnelle Notizen").into(),
                    Color32::GOLD,
                    "",
                    0,
                    &[],
                    order,
                    pinned,
                );
            }
            self.revision = Some(lib.navigation_revision);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect(
        &mut self,
        lib: &Library,
        folder: &str,
        depth: usize,
        rails: &[Color32],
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
                rails: rails.to_vec(),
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
                rails,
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
        rails: &[Color32],
        order: &[String],
        pinned: &[String],
    ) {
        let open = self.expanded.contains(&path);
        self.rows.push(Row {
            depth,
            title,
            color,
            rails: rails.to_vec(),
            folder: parent.to_owned(),
            section: Section::Group(path.clone()),
        });
        if open {
            let mut next_rails = rails.to_vec();
            next_rails.push(color);
            self.collect(lib, &path, depth + 1, &next_rails, order, pinned);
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

/// Drop zone for dragging a page row: top/bottom 25 % reorder, middle 50 % nests as a subpage.
fn drop_at_page(rects: &[(usize, Rect)], y: f32, count: usize) -> Drop {
    for &(i, rect) in rects {
        if y < rect.top() + rect.height() * 0.25 {
            return Drop::Before(i);
        }
        if y <= rect.top() + rect.height() * 0.75 {
            return Drop::Into(i);
        }
        if y < rect.bottom() {
            return Drop::Before(i + 1);
        }
    }
    Drop::Before(rects.last().map_or(count, |(i, _)| i + 1))
}

#[derive(Clone, Copy)]
struct VisiblePage {
    /// Position in `pages` (the unfiltered navigation page slice).
    row: usize,
    /// Index in `ed.file.meta.pages`.
    index: usize,
    depth: usize,
    has_children: bool,
    collapsed: bool,
}

fn visible_pages(
    meta: &[kritzel_core::model::PageRef],
    pages: &[usize],
    collapsed: &HashSet<String>,
) -> Vec<VisiblePage> {
    let mut out = Vec::with_capacity(pages.len());
    let mut skip_above: Option<usize> = None;
    for (row, &index) in pages.iter().enumerate() {
        let page = &meta[index];
        let depth = page.navigation_depth();
        if let Some(limit) = skip_above {
            if depth > limit {
                continue;
            }
            skip_above = None;
        }
        let has_children = pages
            .get(row + 1)
            .is_some_and(|&next| meta[next].navigation_depth() > depth);
        let is_collapsed = has_children && collapsed.contains(&page.id);
        out.push(VisiblePage {
            row,
            index,
            depth,
            has_children,
            collapsed: is_collapsed,
        });
        if is_collapsed {
            skip_above = Some(depth);
        }
    }
    out
}

/// Unfolds any collapsed ancestor of `active_row` so the active page is never hidden in the list.
fn unfold_ancestors(
    meta: &[kritzel_core::model::PageRef],
    pages: &[usize],
    active_row: usize,
    collapsed: &mut HashSet<String>,
) {
    let Some(&active_idx) = pages.get(active_row) else {
        return;
    };
    let mut depth = meta[active_idx].navigation_depth();
    for &idx in pages[..active_row].iter().rev() {
        if depth == 0 {
            break;
        }
        let d = meta[idx].navigation_depth();
        if d < depth {
            collapsed.remove(&meta[idx].id);
            depth = d;
        }
    }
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
                        &row.rails,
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
                            Section::Notebook(entry) => {
                                let target = Rename::Section(entry.path.clone());
                                if double_clicked(&mut self.last_click, target.clone())
                                    && !entry.placeholder
                                {
                                    self.rename = Some((target, row.title.clone(), true));
                                } else if !selected {
                                    action = Some(SectionAction::Open(entry.path.clone()));
                                }
                            }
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
        let mut action = add_page_split_button(ui, th, height, ed, icons);
        ui.add_space(4.0);
        let (active_row, pages) = ed.navigation_page_indices();
        let selection = (&ed.file.meta.id, active_row);
        let selection_changed =
            self.selection.as_ref().map(|(id, row)| (id, *row)) != Some(selection);
        if selection_changed {
            unfold_ancestors(
                &ed.file.meta.pages,
                &pages,
                active_row,
                &mut self.collapsed_pages,
            );
        }
        let visible_list = visible_pages(&ed.file.meta.pages, &pages, &self.collapsed_pages);
        let active_vis = visible_list
            .iter()
            .position(|v| v.row == active_row)
            .unwrap_or(0);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("navigation_pages", &ed.file.meta.id))
            .max_height(ui.available_height());
        if selection_changed {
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
                (active_vis as f32 * stride - ui.available_height() * 0.5).max(0.0),
            );
            self.selection = Some((selection.0.clone(), active_row));
        }
        let mut rects: Vec<(usize, Rect)> = Vec::new();
        let mut toggle_collapse: Option<String> = None;
        crate::wheel_scroll::vertical_rows(
            ui,
            "navigation_pages",
            scroll,
            height,
            visible_list.len(),
            |ui, visible| {
                for vis in visible {
                    let entry = visible_list[vis];
                    let row = entry.row;
                    let index = entry.index;
                    let page = &ed.file.meta.pages[index];
                    let number = trs(format!("Seite {}", row + 1));
                    let title = page.title().unwrap_or(&number).to_owned();
                    let renaming =
                        matches!(&self.rename, Some((Rename::Page(id), ..)) if *id == page.id);
                    let prefix = if entry.has_children {
                        if entry.collapsed { "▸" } else { "▾" }
                    } else if entry.depth > 0 {
                        "↳"
                    } else {
                        ""
                    };
                    let response = ui
                        .push_id(&page.id, |ui| {
                            let shown = if renaming { "" } else { title.as_str() };
                            nav_row(
                                ui,
                                th,
                                shown,
                                height,
                                entry.depth,
                                prefix,
                                None,
                                &[],
                                active_row == row,
                            )
                        })
                        .inner;
                    rects.push((vis, response.rect));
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
                    if response.clicked() {
                        let caret_x = response.rect.left()
                            + 10.0
                            + (entry.depth as f32 * 14.0).min(response.rect.width() * 0.34);
                        let hit_caret = entry.has_children
                            && response
                                .interact_pointer_pos()
                                .is_some_and(|p| p.x <= caret_x + 16.0);
                        if hit_caret {
                            toggle_collapse = Some(page.id.clone());
                        } else {
                            let target = Rename::Page(page.id.clone());
                            if double_clicked(&mut self.last_click, target.clone()) {
                                let existing = page.title().unwrap_or_default().to_owned();
                                self.rename = Some((target, existing, true));
                            } else if ed.current_page_index() != index {
                                action = Some(PageAction::Open(index));
                            }
                        }
                    }
                    if response.drag_started() {
                        self.drag_page = Some(vis);
                    }
                    if !menu_wanted(&response) {
                        continue;
                    }
                    let prev_depth = row
                        .checked_sub(1)
                        .map(|p| ed.file.meta.pages[pages[p]].navigation_depth());
                    egui::Popup::context_menu(&response)
                        .app_menu()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            new_menu::scrolling(ui, 240.0, |ui| {
                                if let Some(chosen) =
                                    page_menu(ui, th, icons, &pages, row, page, prev_depth)
                                {
                                    action = Some(chosen);
                                    ui.close();
                                }
                            });
                        });
                }
            },
        );
        if let Some(id) = toggle_collapse
            && !self.collapsed_pages.remove(&id)
        {
            self.collapsed_pages.insert(id);
        }
        if let Some(from) = self.drag_page.filter(|from| *from < visible_list.len()) {
            let (pointer, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_down()));
            let target = pointer.map(|p| drop_at_page(&rects, p.y, visible_list.len()));
            if down {
                match target {
                    Some(Drop::Before(i)) => {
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
                    Some(Drop::Into(i)) if i != from => {
                        if let Some((_, rect)) = rects.iter().find(|(r, _)| *r == i) {
                            let painter = ui.painter();
                            painter.rect_stroke(
                                rect.shrink2(vec2(3.0, 1.0)),
                                6.0,
                                Stroke::new(1.5, th.acc),
                                StrokeKind::Inside,
                            );
                            let badge = painter.layout_no_wrap(
                                t("Als Unterseite").to_owned(),
                                font(11.0, W::Semi),
                                th.onacc,
                            );
                            let pill = Rect::from_min_max(
                                pos2(rect.right() - badge.size().x - 16.0, rect.center().y - 9.0),
                                pos2(rect.right() - 4.0, rect.center().y + 9.0),
                            );
                            painter.rect_filled(pill, 9.0, th.acc);
                            painter.galley(pill.center() - badge.size() * 0.5, badge, th.onacc);
                        }
                    }
                    _ => {}
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                self.drag_page = None;
                match target {
                    Some(Drop::Into(i)) if i != from => {
                        let from_idx = visible_list[from].index;
                        let under_idx = visible_list[i].index;
                        self.collapsed_pages
                            .remove(&ed.file.meta.pages[under_idx].id);
                        action = Some(PageAction::Nest(from_idx, under_idx));
                    }
                    Some(Drop::Before(i)) if i != from && i != from + 1 => {
                        let from_idx = visible_list[from].index;
                        let to_idx = if i > from {
                            visible_list[i - 1].index
                        } else {
                            visible_list[i].index
                        };
                        action = Some(PageAction::Move(from_idx, to_idx));
                    }
                    _ => {}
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
            Some(PageAction::AddKind { endless, template }) => {
                if let Some(index) = ed.add_navigation_page_kind(endless, template) {
                    let id = ed.file.meta.pages[index].id.clone();
                    self.rename = Some((Rename::Page(id), String::new(), true));
                }
            }
            Some(PageAction::AddSavedTemplate(tpl_id)) => {
                if let Some(index) = ed.add_page_from_template(&tpl_id) {
                    let id = ed.file.meta.pages[index].id.clone();
                    self.rename = Some((Rename::Page(id), String::new(), true));
                }
            }
            Some(PageAction::OpenInsertDialog) => ed.open_insert_dialog(),
            Some(PageAction::AddSubpage(under)) => {
                let parent_idx = under.unwrap_or_else(|| ed.current_page_index());
                if let Some(parent) = ed.file.meta.pages.get(parent_idx) {
                    self.collapsed_pages.remove(&parent.id);
                }
                if let Some(index) = ed.add_navigation_subpage(under) {
                    let id = ed.file.meta.pages[index].id.clone();
                    self.rename = Some((Rename::Page(id), String::new(), true));
                }
            }
            Some(PageAction::Rename(id, title)) => ed.rename_navigation_page(&id, &title),
            Some(PageAction::StartRename(id, title)) => {
                self.rename = Some((Rename::Page(id), title, true));
            }
            Some(PageAction::SetDepth(id, depth)) => ed.set_navigation_page_depth(&id, depth),
            Some(PageAction::Nest(from, under)) => ed.nest_navigation_page(from, under),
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
    AddKind {
        endless: bool,
        template: &'static str,
    },
    AddSavedTemplate(String),
    OpenInsertDialog,
    AddSubpage(Option<usize>),
    StartRename(String, String),
    Rename(String, String),
    SetDepth(String, usize),
    Nest(usize, usize),
    Move(usize, usize),
    Duplicate(usize),
    Delete(usize),
}

/// Split button at the top of the page list: left clicks add a page immediately, the chevron (or right-click /
/// long-press) opens the menu to pick the page kind (template, more templates, saved templates, subpage, duplicate).
fn add_page_split_button(
    ui: &mut Ui,
    th: &Theme,
    height: f32,
    ed: &Editor,
    icons: &mut icons::Icons,
) -> Option<PageAction> {
    let total_w = ui.available_width().max(height * 2.0);
    let chev_w = height.min(total_w * 0.4);
    let main_w = (total_w - chev_w).max(0.0);
    let (full, _) = ui.allocate_exact_size(vec2(total_w, height), egui::Sense::hover());
    let main_rect = Rect::from_min_size(full.min, vec2(main_w, height));
    let chev_rect = Rect::from_min_max(pos2(main_rect.right(), full.top()), full.max);

    let main_resp = ui.interact(
        main_rect,
        ui.scope_id().with("nav_add_page_main"),
        egui::Sense::click(),
    );
    let chev_resp = ui.interact(
        chev_rect,
        ui.scope_id().with("nav_add_page_kind"),
        egui::Sense::click(),
    );
    let add_label = t("Seite hinzufügen");
    let kind_label = t("Seitenart wählen");
    main_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), add_label));
    chev_resp
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), kind_label));

    let popup_id = egui::Popup::default_response_id(&chev_resp);
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);

    let p = ui.painter();
    let radius = CornerRadius::same(8);
    p.rect_filled(full, radius, th.surface);
    if main_resp.hovered() || main_resp.is_pointer_button_down_on() {
        p.rect_filled(
            main_rect,
            CornerRadius {
                nw: 8,
                sw: 8,
                ne: 0,
                se: 0,
            },
            th.hover(),
        );
    }
    if open || chev_resp.hovered() || chev_resp.is_pointer_button_down_on() {
        p.rect_filled(
            chev_rect,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 8,
                se: 8,
            },
            if open { th.accc } else { th.hover() },
        );
    }
    p.rect_stroke(
        full,
        radius,
        Stroke::new(1.0, if open { th.acc } else { th.line2 }),
        StrokeKind::Inside,
    );
    p.vline(
        main_rect.right(),
        (full.top() + 4.0)..=(full.bottom() - 4.0),
        Stroke::new(1.0, th.line),
    );
    let cy = full.center().y;
    icons.paint(p, pos2(main_rect.left() + 14.0, cy), 15.0, "r_plus", th.ink);
    let text_clip = Rect::from_min_max(
        pos2(main_rect.left() + 25.0, main_rect.top()),
        pos2(main_rect.right() - 4.0, main_rect.bottom()),
    );
    let galley = egui::WidgetText::from(add_label).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        text_clip.width().max(0.0),
        font(13.0, W::Medium),
    );
    p.with_clip_rect(text_clip.intersect(ui.clip_rect()))
        .galley(
            pos2(text_clip.left(), cy - galley.size().y * 0.5),
            galley,
            th.ink,
        );
    icons.paint(
        p,
        chev_rect.center(),
        14.0,
        "r_chev",
        if open { th.acc } else { th.muted },
    );

    let main_resp = if cfg!(target_os = "android") {
        main_resp
    } else {
        main_resp.on_hover_text(t("Neue Seite (Rechtsklick für Auswahl)"))
    };
    let chev_resp = if cfg!(target_os = "android") {
        chev_resp
    } else {
        chev_resp.on_hover_text(kind_label)
    };

    let mut action = None;
    let want_menu =
        chev_resp.clicked() || main_resp.secondary_clicked() || main_resp.long_touched();
    if main_resp.clicked() {
        action = Some(PageAction::Add);
    }
    if want_menu || open {
        let open_cmd = if main_resp.secondary_clicked() || main_resp.long_touched() {
            Some(egui::SetOpenCommand::Bool(true))
        } else if chev_resp.clicked() {
            Some(egui::SetOpenCommand::Toggle)
        } else {
            None
        };
        egui::Popup::menu(&chev_resp)
            .open_memory(open_cmd)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                new_menu::scrolling(ui, 260.0, |ui| {
                    if let Some(chosen) = add_page_menu(ui, th, icons, ed) {
                        action = Some(chosen);
                        ui.close();
                    }
                });
            });
    }
    action
}

fn add_page_menu(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    ed: &Editor,
) -> Option<PageAction> {
    let mut chosen = None;
    let plain = Extra::default;
    let current_endless = ed
        .file
        .meta
        .pages
        .get(ed.current_page_index())
        .is_some_and(|p| p.endless == Some(true));
    let templates = [
        ("BLANK", "a_description", "Leer"),
        ("LINED", "r_format", "Liniert"),
        ("GRID", "r_grid", "Kariert"),
        ("DOTS", "r_linegrid", "Gepunktet"),
    ];
    let sections = if current_endless {
        [(true, t("Endlosseite")), (false, t("Papierseite (A4)"))]
    } else {
        [(false, t("Papierseite")), (true, t("Endlosseite"))]
    };
    for (idx, (endless, heading)) in sections.into_iter().enumerate() {
        if idx > 0 {
            ui.separator();
        }
        caption(ui, th, heading);
        for (tpl, icon, label) in templates {
            if menu_row(ui, th, icons, icon, t(label), plain()).clicked() {
                chosen = Some(PageAction::AddKind {
                    endless,
                    template: tpl,
                });
            }
        }
        if !endless {
            let more = Extra {
                hint: Some(t("A4, A5, 16:9, Cornell, Noten …")),
                ..Default::default()
            };
            if menu_row(
                ui,
                th,
                icons,
                "r_palette",
                t("Weitere Formate & Vorlagen …"),
                more,
            )
            .clicked()
            {
                chosen = Some(PageAction::OpenInsertDialog);
            }
            let own = crate::page_templates_host::list();
            if !own.is_empty() {
                caption(ui, th, t("Eigene Vorlagen"));
                for info in own {
                    if menu_row(ui, th, icons, "mi_Bookmarks", &info.name, plain()).clicked() {
                        chosen = Some(PageAction::AddSavedTemplate(info.id));
                    }
                }
            }
        }
    }
    ui.separator();
    let sub = Extra {
        hint: Some(t("Eingerückt unter aktueller Seite")),
        ..Default::default()
    };
    if menu_row(ui, th, icons, "r_addpage", t("Unterseite hinzufügen"), sub).clicked() {
        chosen = Some(PageAction::AddSubpage(None));
    }
    if menu_row(
        ui,
        th,
        icons,
        "r_dup",
        t("Aktuelle Seite duplizieren"),
        plain(),
    )
    .clicked()
    {
        chosen = Some(PageAction::Duplicate(ed.current_page_index()));
    }
    chosen
}

fn page_menu(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    pages: &[usize],
    row: usize,
    page: &kritzel_core::model::PageRef,
    prev_depth: Option<usize>,
) -> Option<PageAction> {
    let index = pages[row];
    let depth = page.navigation_depth();
    let mut chosen = None;
    let plain = Extra::default;
    if menu_row(ui, th, icons, "mi_Edit", t("Umbenennen"), plain()).clicked() {
        let title = page.title().unwrap_or_default().to_owned();
        chosen = Some(PageAction::StartRename(page.id.clone(), title));
    }
    if menu_row(
        ui,
        th,
        icons,
        "r_addpage",
        t("Unterseite hinzufügen"),
        plain(),
    )
    .clicked()
    {
        chosen = Some(PageAction::AddSubpage(Some(index)));
    }
    let can_indent = prev_depth.is_some_and(|prev| depth <= prev) && depth < 8;
    let indent = ui
        .add_enabled_ui(can_indent, |ui| {
            menu_row(
                ui,
                th,
                icons,
                "r_chevr",
                t("Als Unterseite einrücken"),
                plain(),
            )
        })
        .inner;
    if indent.clicked() {
        chosen = Some(PageAction::SetDepth(page.id.clone(), depth + 1));
    }
    let outdent = ui
        .add_enabled_ui(depth > 0, |ui| {
            menu_row(ui, th, icons, "r_chevl", t("Eine Ebene höher"), plain())
        })
        .inner;
    if outdent.clicked() {
        chosen = Some(PageAction::SetDepth(page.id.clone(), depth - 1));
    }
    ui.separator();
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
    rails: &[Color32],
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
    // Colored vertical rails for each open ancestor group make nested group boundaries unmistakable.
    for (level, &rail) in rails.iter().enumerate() {
        let rx = rect.left() + 14.0 + (level as f32 * 12.0).min(rect.width() * 0.28);
        painter.vline(
            rx,
            (rect.top() - 1.0)..=(rect.bottom() + 1.0),
            Stroke::new(2.0, rail.gamma_multiply(0.55)),
        );
    }
    let step = if color.is_some() { 12.0 } else { 14.0 };
    let max_indent = rect.width() * if color.is_some() { 0.28 } else { 0.34 };
    let x = rect.left() + 10.0 + (depth as f32 * step).min(max_indent);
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
    } else if !prefix.is_empty() {
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            prefix,
            font(12.5, W::Medium),
            th.muted,
        );
    }
    let start = x + if color.is_some() {
        25.0
    } else if !prefix.is_empty() {
        15.0
    } else {
        0.0
    };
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
    if title.is_empty() || cfg!(target_os = "android") {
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

/// Vertical column divider with a subtle desktop resize handle; returns `(delta_x, drag_finished)`.
fn column_divider(
    ui: &mut Ui,
    th: &Theme,
    x: f32,
    y_range: std::ops::RangeInclusive<f32>,
    id: &'static str,
) -> (f32, bool) {
    ui.painter()
        .vline(x, y_range.clone(), Stroke::new(1.0, th.line));
    if cfg!(target_os = "android") {
        return (0.0, false);
    }
    let handle = Rect::from_x_y_ranges((x - 3.0)..=(x + 3.0), y_range.clone());
    let resp = ui.interact(handle, egui::Id::unique(id), egui::Sense::drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        ui.painter()
            .vline(x, y_range, Stroke::new(2.0, th.acc.gamma_multiply(0.55)));
    }
    let dx = if resp.dragged() {
        resp.drag_delta().x
    } else {
        0.0
    };
    (dx, resp.drag_stopped())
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
    if cfg!(target_os = "android") {
        response
    } else {
        response.on_hover_text(hint)
    }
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
        let mut sec_w = if self.cfg.settings.navigation_sections_width > 0.0 {
            self.cfg.settings.navigation_sections_width
        } else if pages {
            (full.width() * 0.18).clamp(150.0, 200.0)
        } else {
            (full.width() * 0.2).clamp(170.0, 220.0)
        }
        .clamp(120.0, 320.0);
        let mut pag_w = if self.cfg.settings.navigation_pages_width > 0.0 {
            self.cfg.settings.navigation_pages_width
        } else {
            (full.width() * 0.16).clamp(140.0, 190.0)
        }
        .clamp(130.0, 320.0);
        if compact {
            area.max.y = area.top() + area.height() * 0.36;
            body.min.y = area.bottom();
        } else {
            let max_total = (full.width() * 0.55).max(260.0);
            let width = if pages {
                if sec_w + pag_w > max_total {
                    let scale = max_total / (sec_w + pag_w);
                    sec_w *= scale;
                    pag_w *= scale;
                }
                sec_w + pag_w
            } else {
                sec_w.min(max_total)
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
        let mut save_widths = false;
        {
            let division = if pages {
                if compact {
                    area.left() + area.width() * 0.53
                } else {
                    area.left() + sec_w
                }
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
            if !compact {
                let y = area.top()..=area.bottom();
                if pages {
                    let (dx, done) = column_divider(ui, th, division, y.clone(), "nav_split_sec");
                    if dx != 0.0 {
                        self.cfg.settings.navigation_sections_width =
                            (sec_w + dx).clamp(120.0, 320.0);
                    }
                    save_widths |= done;
                }
                let (dx, done) = column_divider(ui, th, area.right(), y, "nav_split_right");
                if dx != 0.0 {
                    if pages {
                        self.cfg.settings.navigation_pages_width = (pag_w + dx).clamp(130.0, 320.0);
                    } else {
                        self.cfg.settings.navigation_sections_width =
                            (sec_w + dx).clamp(120.0, 320.0);
                    }
                }
                save_widths |= done;
            }
            if self.editor.as_ref().is_some_and(Editor::drawing) {
                action = None;
                head = None;
            }
        }
        if save_widths && let Err(error) = self.cfg.save() {
            self.toast(error);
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
        ed.navigation_pages = true;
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

    #[test]
    fn add_page_templates_subpages_and_folding_work() {
        let root = std::env::temp_dir().join(format!(
            "kritzel-nav-sub-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("endless.kritzel");
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "endless", "title": "Analysis", "folder": "",
            "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "BLANK", "endless": true, "title": "Kapitel 1"},
            ]
        }))
        .unwrap();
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
        let ed = app.editor.as_mut().unwrap();
        ed.navigation_pages = true;

        // Add a grid endless page directly via the page-kind helper.
        let grid_idx = ed.add_navigation_page_with_template("GRID").unwrap();
        assert_eq!(ed.file.meta.pages[grid_idx].tpl, "GRID");
        assert_eq!(ed.file.meta.pages[grid_idx].endless, Some(true));
        let cfg = ed.file.endless_data().unwrap();
        assert_eq!(
            cfg.stored_config(&ed.file.meta.pages[grid_idx].id)
                .unwrap()
                .bg,
            "GRID"
        );

        // Add a subpage nested under page 0.
        let sub_idx = ed.add_navigation_subpage(Some(0)).unwrap();
        assert_eq!(sub_idx, 1);
        assert_eq!(ed.file.meta.pages[sub_idx].navigation_depth(), 1);

        // Folding hides subpages; unfolding an active child reveals its parent.
        let pages: Vec<usize> = (0..ed.file.meta.pages.len()).collect();
        let mut collapsed = HashSet::new();
        collapsed.insert("p1".to_owned());
        let vis = visible_pages(&ed.file.meta.pages, &pages, &collapsed);
        assert_eq!(vis.len(), 2);
        assert!(vis[0].has_children && vis[0].collapsed);
        unfold_ancestors(&ed.file.meta.pages, &pages, 1, &mut collapsed);
        assert!(!collapsed.contains("p1"));

        // Nesting page 2 under page 0 moves it right after page 0 with depth 1.
        let moved_id = ed.file.meta.pages[2].id.clone();
        ed.nest_navigation_page(2, 0);
        assert_eq!(ed.file.meta.pages[1].id, moved_id);
        assert_eq!(ed.file.meta.pages[1].navigation_depth(), 1);

        // Complete freedom: add an A4 paper page right inside an endless notebook, and add an endless page from it.
        let paper_idx = ed.add_navigation_page_kind(false, "LINED").unwrap();
        assert_eq!(ed.file.meta.pages[paper_idx].endless, None);
        assert_eq!(ed.file.meta.pages[paper_idx].w, 595.0);
        assert_eq!(ed.file.meta.pages[paper_idx].h, 842.0);
        assert_eq!(ed.file.meta.pages[paper_idx].tpl, "LINED");

        let back_endless_idx = ed.add_navigation_page_kind(true, "DOTS").unwrap();
        assert_eq!(ed.file.meta.pages[back_endless_idx].endless, Some(true));
        assert_eq!(ed.file.meta.pages[back_endless_idx].tpl, "DOTS");

        // Opening the full insert-page dialog works on an endless page too (defaults to A4 portrait).
        ed.open_insert_dialog();
        assert!(ed.insert_dialog_open());

        let _ = std::fs::remove_dir_all(root);
    }
}
