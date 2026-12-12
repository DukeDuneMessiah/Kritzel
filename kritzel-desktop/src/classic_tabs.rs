//! Tabs of the classic view (user decision 2026-11-23, "like in Goodnotes"): only the notebooks opened, in the order
//! they were opened, each with × to close, `+` goes to the library to open another one. They sit in the title bar
//! (`title_bar`), with "Systemrahmen verwenden" in their own row below the system's bar. The OneNote view shows all
//! notebooks of a folder instead (`notebook_tabs`); both share the look and the colors.
//!
//! The open tabs are kept in the settings (`openTabs`, file paths) and come back after a restart; tabs of another
//! storage location are kept but only shown while it is active. Switching tabs saves the left notebook in the
//! background like the OneNote tabs (`App::poll_opening`).
//!
//! Tabs can be dragged to another place; dropped onto another tab they form a group (like Firefox). A group has a
//! colored label before its tabs: tapping it collapses or expands the group, its menu renames, recolors, ungroups or
//! closes all its tabs. Right-click on a tab or the empty strip also groups all tabs by folder. Ctrl+Tab and
//! Ctrl+Shift+Tab switch tabs, Ctrl+W closes one. The rules are in the core (`tab_groups`), stored as `tabGroups`.
//! The tab menu also renames the notebook and sets its tab color (the dot, `tabColor` in the notebook, shared with
//! the OneNote view), and closes all tabs of the notebook's folder.
//!
//! A tab that a notebook got only by being opened now closes again when it is left with the Kritzel logo or the back
//! arrow without any change (only looked at): opening the wrong notebook leaves no tab behind. Switching to another
//! tab keeps it (`App::leave_document`).
//!
//! Speed: per frame one look-up per visible tab in the library list (title, color) and a few comparisons per tab for
//! the groups, nothing that grows with a notebook; the settings are written only when tabs or groups change.
use super::*;
use crate::notebook_tabs::{notebook_color, truncate};
use crate::theme::AppMenu;
use kritzel_core::tab_groups::{self, FolderDepth, TabGroup};

const TAB_MAX: f32 = 220.0;
const TAB_MIN: f32 = 110.0;
const PLUS_W: f32 = 36.0;
const MORE_W: f32 = 30.0;
/// Space for the close button at the right end of a tab.
const CLOSE_W: f32 = 26.0;

/// What a click or a drop in the tab strip wants.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ClassicTabAction {
    Open(PathBuf),
    Close(PathBuf),
    /// Several tabs at once (the others, those to the right, a group).
    CloseMany(Vec<PathBuf>),
    /// `+`: to the library, to open or create a notebook.
    Library,
    /// Chosen in the menu of the `+`.
    New(crate::new_menu::New),
    /// Dragged into the gap before `before` (`None` = after the last tab).
    Move {
        tab: PathBuf,
        before: Option<PathBuf>,
    },
    /// A whole group dragged by its label into the gap before `before` (`None` = after the last tab).
    MoveGroup {
        group: String,
        before: Option<PathBuf>,
    },
    /// Dropped onto another tab: both in one group.
    GroupOnto {
        tab: PathBuf,
        onto: PathBuf,
    },
    NewGroup(PathBuf),
    AddToGroup(PathBuf, String),
    RemoveFromGroup(PathBuf),
    /// Group label tapped: collapse or expand.
    ToggleGroup(String),
    RenameGroup(String, String),
    ColorGroup(String, u32),
    /// Keep the tabs, remove the group.
    Ungroup(String),
    CloseGroup(String),
    GroupByFolder(FolderDepth),
    UngroupAll,
    /// The library at the notebook's folder.
    ShowInFolder(PathBuf),
    /// Pin or unpin a tab (pinned tabs stay first and resist accidental closing).
    TogglePin(PathBuf),
    /// New title of the notebook (and, in subject storage locations, of its file).
    Rename(PathBuf, String),
    /// Color of the tab's dot, `None` = automatic from the notebook's ID.
    Color(PathBuf, Option<u32>),
}

/// Which tabs fit into `room` points: all, or as many as fit with the active one always among them. Returns the
/// indices of the visible tabs and the width of one tab.
fn visible(count: usize, active: Option<usize>, room: f32) -> (Vec<usize>, f32) {
    if count == 0 {
        return (vec![], TAB_MAX);
    }
    let fit_all = (room - PLUS_W) / count as f32;
    if fit_all >= TAB_MIN {
        return ((0..count).collect(), fit_all.min(TAB_MAX));
    }
    let slots = (((room - PLUS_W - MORE_W) / TAB_MIN).floor() as usize).max(1);
    let mut shown: Vec<usize> = (0..slots.min(count)).collect();
    if let Some(active) = active
        && !shown.contains(&active)
    {
        // The active tab always stays visible and takes the place of the last one.
        *shown.last_mut().expect("at least one slot") = active;
        shown.sort_unstable();
    }
    (shown, TAB_MIN)
}

/// A small chip hanging below-right of the pointer while a tab or a group is dragged, so the gap or the target tab
/// stays visible.
fn drag_ghost(ui: &egui::Ui, th: &Theme, p: egui::Pos2, label: &str, color: Color32) {
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font(12.5, W::Medium), th.ink)
        .size()
        .x;
    let ghost = Rect::from_min_size(p + vec2(12.0, 10.0), vec2((text_w + 34.0).min(260.0), 28.0));
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("classic_tab_ghost"),
    ));
    painter.rect_filled(
        ghost.translate(vec2(0.0, 2.0)),
        CornerRadius::same(8),
        Color32::from_black_alpha(40),
    );
    painter.rect_filled(ghost, CornerRadius::same(8), th.surface);
    painter.rect_stroke(
        ghost,
        CornerRadius::same(8),
        Stroke::new(1.0, th.line2),
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(pos2(ghost.left() + 14.0, ghost.center().y), 4.0, color);
    let (text, _) = truncate(ui, label, ghost.width() - 30.0, 12.5);
    painter.text(
        pos2(ghost.left() + 24.0, ghost.center().y),
        Align2::LEFT_CENTER,
        text,
        font(12.5, W::Medium),
        th.ink,
    );
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}

/// Where a dragged tab would land.
#[derive(Clone, Debug, PartialEq)]
enum TabDrop {
    /// In the gap before this tab (`None` = after the last).
    Before(Option<PathBuf>),
    /// Onto this tab: a group.
    Onto(PathBuf),
}

/// Element of the strip after the layout.
enum Slot {
    /// Label of group `index` (in the settings' groups).
    Label(usize),
    /// Tab `index` (in the visible tabs).
    Tab(usize),
}

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn group_label(group: &TabGroup, members: usize) -> String {
    let name = if group.name.trim().is_empty() {
        crate::i18n::t("Gruppe").to_string()
    } else {
        group.name.clone()
    };
    if group.collapsed {
        format!("{name} · {members}")
    } else {
        name
    }
}

impl App {
    /// With "Systemrahmen verwenden" the classic tabs get their own row below the system's title bar. Android and the
    /// browser do not show the tabs yet (tablet layout still to be adapted, docs/PLATFORM_DIFFERENCES.md).
    pub(super) fn classic_tab_row(&self, ctx: &egui::Context) -> bool {
        cfg!(any(windows, target_os = "linux"))
            && !self.cfg.settings.one_note_layout
            && !crate::title_bar::custom_frame(&self.cfg.settings)
            && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
    }

    fn is_classic_tab_pinned(&self, path: &Path) -> bool {
        is_pinned(&self.cfg.settings.pinned_tabs, path)
    }

    /// Open tabs of the current storage location (notebooks in its folder), with pinned tabs first.
    pub(super) fn classic_tab_paths(&self) -> Vec<PathBuf> {
        let dir = self.lib.data_dir();
        let mut paths: Vec<PathBuf> = self
            .cfg
            .settings
            .open_tabs
            .iter()
            .map(PathBuf::from)
            .filter(|path| dir.is_none() || path.parent() == dir)
            .collect();
        tab_groups::sort_pinned(&mut paths, |p| self.is_classic_tab_pinned(p));
        paths
    }

    /// A notebook was opened in the classic view: it gets a tab (at the end) if it has none yet. Such a new tab is
    /// remembered as fresh until another document opens (`leave_document`).
    pub(super) fn classic_tab_opened(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        if self.cfg.settings.open_tabs.contains(&text) {
            self.fresh_classic_tab = None;
        } else {
            self.cfg.settings.open_tabs.push(text);
            self.fresh_classic_tab = Some(path.to_path_buf());
            self.save_classic_tabs();
        }
    }

    /// Kritzel logo or back arrow: closes the document like `close_editor`. If its tab was opened only now, is not
    /// pinned and nothing in the document changed (only scrolled or flipped through), the tab closes too, so a
    /// notebook opened by mistake leaves no tab behind. Switching tabs never goes through here and keeps the tab.
    pub(super) fn leave_document(&mut self) {
        let unused = self.fresh_classic_tab.take().filter(|fresh| {
            let changed = match (&self.note, &self.editor) {
                (Some(note), _) => note.changed_since_open(),
                (None, Some(editor)) => editor.changed_since_open(),
                (None, None) => true,
            };
            !self.cfg.settings.one_note_layout
                && self.open_path() == Some(fresh.as_path())
                && !self.is_classic_tab_pinned(fresh)
                && !changed
        });
        self.close_editor();
        if let Some(path) = unused
            && !self.document_open()
        {
            self.classic_tab_forget(&path);
        }
    }

    /// The file of a notebook was renamed: its tab and its place in a group follow.
    pub(super) fn classic_tab_moved(&mut self, from: &Path, to: &Path) {
        let (from, to) = (from.to_string_lossy(), to.to_string_lossy().into_owned());
        let settings = &mut self.cfg.settings;
        let mut changed = false;
        for tab in settings
            .open_tabs
            .iter_mut()
            .chain(settings.pinned_tabs.iter_mut())
            .chain(
                settings
                    .tab_groups
                    .iter_mut()
                    .flat_map(|g| g.tabs.iter_mut()),
            )
            .filter(|t| **t == from)
        {
            *tab = to.clone();
            changed = true;
        }
        if changed {
            self.save_classic_tabs();
        }
    }

    /// The notebook is gone (trash): its tab too.
    pub(super) fn classic_tab_forget(&mut self, path: &Path) {
        let text = path.to_string_lossy();
        let before = self.cfg.settings.open_tabs.len() + self.cfg.settings.pinned_tabs.len();
        self.cfg.settings.open_tabs.retain(|t| *t != text);
        self.cfg.settings.pinned_tabs.retain(|t| *t != text);
        if self.cfg.settings.open_tabs.len() + self.cfg.settings.pinned_tabs.len() != before {
            self.save_classic_tabs();
        }
    }

    /// Writes the tabs (after making tabs and groups consistent).
    fn save_classic_tabs(&mut self) {
        let settings = &mut self.cfg.settings;
        tab_groups::normalize(&mut settings.open_tabs, &mut settings.tab_groups);
        if let Err(error) = self.cfg.save() {
            self.toast(error);
        }
    }

    /// At start: forget tabs whose notebook no longer exists (once, not per frame: it touches the disk).
    pub(super) fn prune_classic_tabs(&mut self) {
        let before = self.cfg.settings.open_tabs.len();
        self.cfg
            .settings
            .open_tabs
            .retain(|t| Path::new(t).is_file());
        if self.cfg.settings.open_tabs.len() != before {
            self.save_classic_tabs();
        }
    }

    /// Closes tabs; if the active one is among them, like a browser the next remaining tab to the right takes over,
    /// otherwise the one to the left, without any the library.
    fn close_classic_tabs(&mut self, closing: &[PathBuf]) {
        let tabs = self.classic_tab_paths();
        let current = self.open_path().map(Path::to_path_buf);
        for path in closing {
            let text = path.to_string_lossy();
            self.cfg.settings.open_tabs.retain(|t| *t != text);
        }
        self.save_classic_tabs();
        let Some(current) = current.filter(|c| closing.contains(c)) else {
            return;
        };
        let at = tabs.iter().position(|t| *t == current).unwrap_or(0);
        let next = tabs[at..]
            .iter()
            .chain(tabs[..at].iter().rev())
            .find(|t| !closing.contains(t))
            .cloned();
        match next {
            Some(next) => self.open(&next),
            None => self.close_editor(),
        }
    }

    fn group_index(&self, id: &str) -> Option<usize> {
        self.cfg.settings.tab_groups.iter().position(|g| g.id == id)
    }

    /// Name for a new group of these tabs: their common folder, if they share one.
    fn group_name_for(&self, tabs: &[&Path]) -> String {
        let folders: Vec<String> = tabs
            .iter()
            .filter_map(|t| self.lib.meta_of(t).map(|m| m.folder.clone()))
            .collect();
        match folders.first() {
            Some(first) if !first.is_empty() && folders.iter().all(|f| f == first) => {
                first.rsplit('/').next().unwrap_or(first).to_owned()
            }
            _ => String::new(),
        }
    }

    pub(super) fn apply_classic_tab_action(
        &mut self,
        ctx: &egui::Context,
        action: ClassicTabAction,
    ) {
        let index_of = |settings: &kritzel_core::settings::Settings, path: &Path| {
            let text = path.to_string_lossy();
            settings.open_tabs.iter().position(|t| *t == text)
        };
        let new_id = || format!("g{}", now_ms());
        match action {
            ClassicTabAction::Open(path) => self.open(&path),
            ClassicTabAction::Library => self.close_editor(),
            ClassicTabAction::New(new) => {
                let folder = self.document_folder();
                self.create(ctx, new, &folder, true);
            }
            ClassicTabAction::Close(path) => self.close_classic_tabs(&[path]),
            ClassicTabAction::CloseMany(paths) => self.close_classic_tabs(&paths),
            ClassicTabAction::Move { tab, before } => {
                let settings = &mut self.cfg.settings;
                let Some(from) = index_of(settings, &tab) else {
                    return;
                };
                let gap = before
                    .and_then(|b| index_of(settings, &b))
                    .unwrap_or(settings.open_tabs.len());
                if tab_groups::move_tab(
                    &mut settings.open_tabs,
                    &mut settings.tab_groups,
                    from,
                    gap,
                ) {
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::MoveGroup { group, before } => {
                let Some(g) = self.group_index(&group) else {
                    return;
                };
                let settings = &mut self.cfg.settings;
                let gap = before
                    .and_then(|b| index_of(settings, &b))
                    .unwrap_or(settings.open_tabs.len());
                if tab_groups::move_group(&mut settings.open_tabs, &mut settings.tab_groups, g, gap)
                {
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::GroupOnto { tab, onto } => {
                let name = self.group_name_for(&[&tab, &onto]);
                let settings = &mut self.cfg.settings;
                let (Some(from), Some(target)) =
                    (index_of(settings, &tab), index_of(settings, &onto))
                else {
                    return;
                };
                let color = tab_groups::next_color(&settings.tab_groups);
                tab_groups::group_onto(
                    &mut settings.open_tabs,
                    &mut settings.tab_groups,
                    from,
                    target,
                    &new_id(),
                    &name,
                    color,
                );
                self.save_classic_tabs();
            }
            ClassicTabAction::NewGroup(tab) => {
                let name = self.group_name_for(&[&tab]);
                let settings = &mut self.cfg.settings;
                let color = tab_groups::next_color(&settings.tab_groups);
                tab_groups::new_group(
                    &mut settings.tab_groups,
                    &tab.to_string_lossy(),
                    &new_id(),
                    &name,
                    color,
                );
                self.save_classic_tabs();
            }
            ClassicTabAction::AddToGroup(tab, id) => {
                if let Some(group) = self.group_index(&id) {
                    let settings = &mut self.cfg.settings;
                    tab_groups::add_to_group(
                        &mut settings.open_tabs,
                        &mut settings.tab_groups,
                        &tab.to_string_lossy(),
                        group,
                    );
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::RemoveFromGroup(tab) => {
                let settings = &mut self.cfg.settings;
                tab_groups::remove_from_group(
                    &mut settings.open_tabs,
                    &mut settings.tab_groups,
                    &tab.to_string_lossy(),
                );
                self.save_classic_tabs();
            }
            ClassicTabAction::ToggleGroup(id) => {
                if let Some(group) = self.group_index(&id) {
                    let collapsed = &mut self.cfg.settings.tab_groups[group].collapsed;
                    *collapsed = !*collapsed;
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::RenameGroup(id, name) => {
                if let Some(group) = self.group_index(&id) {
                    self.cfg.settings.tab_groups[group].name = name.trim().to_owned();
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::ColorGroup(id, color) => {
                if let Some(group) = self.group_index(&id) {
                    self.cfg.settings.tab_groups[group].color = color;
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::Ungroup(id) => {
                if let Some(group) = self.group_index(&id) {
                    self.cfg.settings.tab_groups.remove(group);
                    self.save_classic_tabs();
                }
            }
            ClassicTabAction::CloseGroup(id) => {
                if let Some(group) = self.group_index(&id) {
                    let closing: Vec<PathBuf> = self.cfg.settings.tab_groups[group]
                        .tabs
                        .iter()
                        .map(PathBuf::from)
                        .collect();
                    self.cfg.settings.tab_groups.remove(group);
                    self.close_classic_tabs(&closing);
                }
            }
            ClassicTabAction::GroupByFolder(depth) => {
                let folders: std::collections::HashMap<String, String> = self
                    .cfg
                    .settings
                    .open_tabs
                    .iter()
                    .filter_map(|t| {
                        let meta = self.lib.meta_of(Path::new(t))?;
                        Some((t.clone(), meta.folder.clone()))
                    })
                    .collect();
                let colors: std::collections::HashMap<String, u32> = folders
                    .values()
                    .flat_map(|f| {
                        let top = f.split('/').next().unwrap_or(f).to_owned();
                        [f.clone(), top]
                    })
                    .map(|f| {
                        let color = self.lib.folder_base_rgb(&f);
                        (f, color)
                    })
                    .collect();
                let settings = &mut self.cfg.settings;
                tab_groups::group_by_folder(
                    &mut settings.open_tabs,
                    &mut settings.tab_groups,
                    depth,
                    |t| folders.get(t).cloned(),
                    |f| {
                        colors
                            .get(f)
                            .copied()
                            .unwrap_or(kritzel_core::folders::base_rgb(
                                0,
                                self.lib.folder_palette.as_deref(),
                            ))
                    },
                );
                self.save_classic_tabs();
            }
            ClassicTabAction::UngroupAll => {
                self.cfg.settings.tab_groups.clear();
                self.save_classic_tabs();
            }
            ClassicTabAction::ShowInFolder(path) => {
                let folder = self
                    .lib
                    .meta_of(&path)
                    .map(|m| m.folder.clone())
                    .unwrap_or_default();
                self.close_editor();
                self.lib.show_folder(&folder);
            }
            ClassicTabAction::Rename(path, title) => {
                self.rename_notebook(&path, &title);
                self.tab_edit = None;
            }
            ClassicTabAction::Color(path, color) => {
                self.edit_notebook_meta(&path, |meta, now| {
                    Ok(kritzel_core::library::set_tab_color(meta, color, now))
                });
            }
            ClassicTabAction::TogglePin(path) => {
                let key = path.to_string_lossy().into_owned();
                let settings = &mut self.cfg.settings;
                tab_groups::toggle_pinned(&mut settings.pinned_tabs, &key);
                let pinned = settings.pinned_tabs.clone();
                tab_groups::sort_pinned(&mut settings.open_tabs, |t| pinned.iter().any(|p| p == t));
                self.save_classic_tabs();
            }
        }
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab switch to the next / previous tab (round), Ctrl+W closes the current one, like a
    /// browser.
    fn classic_tab_keys(
        &self,
        ui: &egui::Ui,
        tabs: &[PathBuf],
        active: Option<usize>,
    ) -> Option<ClassicTabAction> {
        let active = active?;
        let n = tabs.len();
        let (back, forward, close) = ui.input_mut(|i| {
            let back = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Tab,
            );
            let forward = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Tab);
            let close = i.consume_key(egui::Modifiers::COMMAND, egui::Key::W);
            (back, forward, close)
        });
        if close {
            if self.is_classic_tab_pinned(&tabs[active]) {
                None
            } else {
                Some(ClassicTabAction::Close(tabs[active].clone()))
            }
        } else if (back || forward) && n > 1 {
            let next = if forward {
                (active + 1) % n
            } else {
                (active + n - 1) % n
            };
            Some(ClassicTabAction::Open(tabs[next].clone()))
        } else {
            None
        }
    }

    /// Draws the tab strip into `rect` (between logo and window buttons): group labels, tabs (drag to move, drop on
    /// a tab to group), the menu of tabs that do not fit and `+`.
    pub(super) fn classic_tab_strip(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        th: &Theme,
    ) -> Option<ClassicTabAction> {
        let tabs = self.classic_tab_paths();
        let groups = self.cfg.settings.tab_groups.clone();
        let current = self.open_path().map(Path::to_path_buf);
        let active = current
            .as_ref()
            .and_then(|c| tabs.iter().position(|t| t == c));
        let mut act = self.classic_tab_keys(ui, &tabs, active);
        let group_of = |i: usize| tab_groups::group_of(&groups, &tabs[i].to_string_lossy());
        // Empty part of the strip: right-click for grouping all tabs. Registered first, so the tabs win their clicks;
        // it only takes clicks, so dragging there still moves the window.
        let background = ui.interact(
            rect,
            ui.scope_id().with("classic_tab_bg"),
            egui::Sense::click(),
        );
        // Layout: a label before the first tab of each group, collapsed groups hide their tabs (not the active one).
        let label_w = |g: usize, members: usize| {
            ui.painter()
                .layout_no_wrap(
                    group_label(&groups[g], members),
                    font(12.0, W::Semi),
                    th.ink,
                )
                .size()
                .x
                .min(140.0)
                + 30.0
        };
        let members = |g: usize| (0..tabs.len()).filter(|&i| group_of(i) == Some(g)).count();
        let mut labels = Vec::new();
        let mut candidates = Vec::new();
        for i in 0..tabs.len() {
            let g = group_of(i);
            if let Some(g) = g
                && !labels.iter().any(|(l, _)| *l == g)
            {
                labels.push((g, i));
            }
            if g.is_none_or(|g| !groups[g].collapsed) || Some(i) == active {
                candidates.push(i);
            }
        }
        let labels_w: f32 = labels
            .iter()
            .map(|(g, _)| label_w(*g, members(*g)) + 4.0)
            .sum();
        let active_candidate = active.and_then(|a| candidates.iter().position(|c| *c == a));
        let (shown, tab_w) = visible(candidates.len(), active_candidate, rect.width() - labels_w);
        let shown: Vec<usize> = shown.into_iter().map(|c| candidates[c]).collect();
        let top = rect.top() + 6.0;
        let mut x = rect.left() + 4.0;
        let mut slots: Vec<(Slot, Rect)> = Vec::new();
        for i in 0..tabs.len() {
            if let Some(&(g, _)) = labels.iter().find(|(_, first)| *first == i) {
                let w = label_w(g, members(g));
                slots.push((
                    Slot::Label(g),
                    Rect::from_min_max(
                        pos2(x + 2.0, top + 3.0),
                        pos2(x + 2.0 + w, rect.bottom() - 3.0),
                    ),
                ));
                x += w + 4.0;
            }
            if shown.contains(&i) {
                slots.push((
                    Slot::Tab(i),
                    Rect::from_min_max(pos2(x, top), pos2(x + tab_w - 2.0, rect.bottom())),
                ));
                x += tab_w;
            }
        }
        // Dragging a tab: where it would land (gap marker, or the tab it would group with).
        let pointer = ui.ctx().pointer_latest_pos();
        let tab_rects: Vec<(usize, Rect)> = slots
            .iter()
            .filter_map(|(s, r)| match s {
                Slot::Tab(i) => Some((*i, *r)),
                Slot::Label(_) => None,
            })
            .collect();
        let drop_at = |from: usize, p: egui::Pos2| -> Option<TabDrop> {
            if let Some(&(target, r)) = tab_rects
                .iter()
                .find(|(i, r)| *i != from && r.expand2(vec2(0.0, 8.0)).contains(p))
                && (p.x - r.center().x).abs() < r.width() * 0.22
            {
                return Some(TabDrop::Onto(tabs[target].clone()));
            }
            let rects: Vec<Rect> = tab_rects.iter().map(|(_, r)| *r).collect();
            let (gap, _) =
                crate::drag_order::drop_in_line(&rects, rect.expand2(vec2(40.0, 16.0)), p, false)?;
            let from_slot = tab_rects.iter().position(|(i, _)| *i == from)?;
            crate::drag_order::moved_to(from_slot, gap)?;
            Some(TabDrop::Before(
                tab_rects.get(gap).map(|(i, _)| tabs[*i].clone()),
            ))
        };
        // A group dragged by its label: the gap between tabs it would move to (tabs of its own are skipped).
        let group_gap = |g: usize, p: egui::Pos2| -> Option<Option<PathBuf>> {
            let rects: Vec<Rect> = tab_rects.iter().map(|(_, r)| *r).collect();
            let (gap, _) =
                crate::drag_order::drop_in_line(&rects, rect.expand2(vec2(40.0, 16.0)), p, false)?;
            Some(
                tab_rects[gap.min(tab_rects.len())..]
                    .iter()
                    .find(|(i, _)| group_of(*i) != Some(g))
                    .map(|(i, _)| tabs[*i].clone()),
            )
        };
        let mut dragging = None;
        let mut dragging_group = None;
        for (slot, r) in &slots {
            match slot {
                Slot::Label(g) => {
                    let group = &groups[*g];
                    let id = ui.scope_id().with(("classic_tab_group", &group.id));
                    let count = members(*g);
                    // Click: collapse or expand; drag: move the whole group (user wish 2026-11-30).
                    let response = ui
                        .interact(*r, id, egui::Sense::click_and_drag())
                        .on_hover_text(crate::i18n::t(if group.collapsed {
                            "Gruppe aufklappen · ziehen verschiebt sie"
                        } else {
                            "Gruppe zuklappen · ziehen verschiebt sie"
                        }));
                    let color = rgb(group.color);
                    if response.dragged() {
                        dragging_group = Some((*g, group_label(group, count), color));
                    }
                    if response.drag_stopped()
                        && let Some(p) = pointer
                        && let Some(before) = group_gap(*g, p)
                    {
                        act = Some(ClassicTabAction::MoveGroup {
                            group: group.id.clone(),
                            before,
                        });
                    }
                    ui.painter().rect_filled(
                        *r,
                        CornerRadius::same(7),
                        color.gamma_multiply(if response.hovered() { 0.34 } else { 0.22 }),
                    );
                    ui.painter()
                        .circle_filled(pos2(r.left() + 11.0, r.center().y), 4.0, color);
                    let (text, _) =
                        truncate(ui, &group_label(group, count), r.width() - 26.0, 12.0);
                    ui.painter().text(
                        pos2(r.left() + 20.0, r.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        font(12.0, W::Semi),
                        th.ink,
                    );
                    if response.clicked() {
                        act = Some(ClassicTabAction::ToggleGroup(group.id.clone()));
                    }
                    if let Some(a) = self.classic_group_menu(&response, group, id) {
                        act = Some(a);
                    }
                }
                Slot::Tab(index) => {
                    let index = *index;
                    let path = &tabs[index];
                    let on = Some(index) == active;
                    // Title and color: of the open notebook directly, of the others from the library list.
                    let (title, color) = match (&self.editor, self.lib.meta_of(path)) {
                        (Some(ed), _) if on => {
                            (ed.file.meta.title.clone(), notebook_color(&ed.file.meta))
                        }
                        (_, Some(meta)) => (meta.title.clone(), notebook_color(meta)),
                        _ => (
                            path.file_stem()
                                .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
                            th.muted,
                        ),
                    };
                    let r = *r;
                    let id = ui.scope_id().with(("classic_tab", path));
                    let response = ui
                        .interact(r, id, egui::Sense::click_and_drag())
                        .on_hover_text(title.clone());
                    let pinned = self.is_classic_tab_pinned(path);
                    let close_r = Rect::from_center_size(
                        pos2(r.right() - CLOSE_W / 2.0 - 2.0, r.center().y),
                        vec2(22.0, 22.0),
                    );
                    let close = if pinned {
                        None
                    } else {
                        Some(ui.interact(close_r, id.with("close"), egui::Sense::click()))
                    };
                    let hot = response.hovered() || close.as_ref().is_some_and(|c| c.hovered());
                    let dragged = response.dragged();
                    if dragged {
                        dragging = Some((index, title.clone(), color));
                    }
                    // Active tab like the system's tabs: rounded on top, in the color of the area below.
                    if on {
                        ui.painter().rect_filled(
                            r,
                            CornerRadius {
                                nw: 8,
                                ne: 8,
                                sw: 0,
                                se: 0,
                            },
                            th.bg,
                        );
                    } else if hot {
                        ui.painter().rect_filled(
                            r.shrink2(vec2(0.0, 2.0)),
                            CornerRadius::same(8),
                            th.hover(),
                        );
                    }
                    let fade = if dragged { 0.35 } else { 1.0 };
                    let cy = r.center().y;
                    ui.painter().circle_filled(
                        pos2(r.left() + 14.0, cy),
                        4.0,
                        color.gamma_multiply(fade),
                    );
                    let (text, _) = truncate(ui, &title, r.width() - 24.0 - CLOSE_W - 6.0, 12.5);
                    ui.painter().text(
                        pos2(r.left() + 24.0, cy),
                        Align2::LEFT_CENTER,
                        text,
                        font(12.5, if on { W::Semi } else { W::Medium }),
                        (if on { th.ink } else { th.muted }).gamma_multiply(fade),
                    );
                    // Tabs of a group: a line in its color along the bottom.
                    if let Some(g) = group_of(index) {
                        ui.painter().rect_filled(
                            Rect::from_min_max(
                                pos2(r.left() + 6.0, r.bottom() - 3.0),
                                pos2(r.right() - 6.0, r.bottom() - 1.0),
                            ),
                            CornerRadius::same(1),
                            rgb(groups[g].color),
                        );
                    }
                    // The cross on unpinned tabs, or a subtle pin indicator on pinned tabs.
                    if pinned {
                        if !dragged {
                            let c = close_r.center();
                            ui.painter().circle_stroke(
                                c,
                                3.8,
                                Stroke::new(
                                    1.4,
                                    (if on { th.acc } else { th.muted }).gamma_multiply(fade),
                                ),
                            );
                            ui.painter().circle_filled(
                                c,
                                1.6,
                                (if on { th.acc } else { th.muted }).gamma_multiply(fade),
                            );
                        }
                    } else if (on || hot) && !dragged {
                        if close.as_ref().is_some_and(|c| c.hovered()) {
                            ui.painter()
                                .rect_filled(close_r, CornerRadius::same(5), th.hover());
                        }
                        let c = close_r.center();
                        let s = 4.5;
                        let stroke = Stroke::new(1.3, if on { th.ink } else { th.muted });
                        ui.painter()
                            .line_segment([pos2(c.x - s, c.y - s), pos2(c.x + s, c.y + s)], stroke);
                        ui.painter()
                            .line_segment([pos2(c.x - s, c.y + s), pos2(c.x + s, c.y - s)], stroke);
                    }
                    if response.drag_stopped()
                        && let Some(p) = pointer
                        && let Some(drop) = drop_at(index, p)
                    {
                        act = Some(match drop {
                            TabDrop::Before(before) => ClassicTabAction::Move {
                                tab: path.clone(),
                                before,
                            },
                            TabDrop::Onto(onto) => ClassicTabAction::GroupOnto {
                                tab: path.clone(),
                                onto,
                            },
                        });
                    } else if !pinned
                        && (close.as_ref().is_some_and(|c| c.clicked())
                            || response.middle_clicked())
                    {
                        act = Some(ClassicTabAction::Close(path.clone()));
                    } else if response.clicked() && !on {
                        act = Some(ClassicTabAction::Open(path.clone()));
                    }
                    if let Some(a) =
                        self.classic_tab_menu(&response, th, &tabs, index, &title, &groups)
                    {
                        act = Some(a);
                    }
                }
            }
        }
        // The dragged tab hangs at the pointer; a bar marks the gap, a frame the tab it would group with.
        if let (Some((index, title, color)), Some(p)) = (dragging, pointer) {
            match drop_at(index, p) {
                Some(TabDrop::Before(before)) => {
                    let marker = match before.and_then(|b| {
                        tab_rects
                            .iter()
                            .find(|(i, _)| tabs[*i] == b)
                            .map(|(_, r)| *r)
                    }) {
                        Some(r) => r.left() - 1.0,
                        None => tab_rects
                            .last()
                            .map_or(rect.left(), |(_, r)| r.right() + 1.0),
                    };
                    ui.painter().rect_filled(
                        Rect::from_center_size(
                            pos2(marker, rect.center().y + 3.0),
                            vec2(3.0, rect.height() - 14.0),
                        ),
                        CornerRadius::same(2),
                        th.acc,
                    );
                }
                Some(TabDrop::Onto(onto)) => {
                    if let Some((_, r)) = tab_rects.iter().find(|(i, _)| tabs[*i] == onto) {
                        ui.painter().rect_stroke(
                            r.shrink(1.0),
                            CornerRadius::same(8),
                            Stroke::new(2.0, th.acc),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                None => {}
            }
            let grouping = matches!(drop_at(index, p), Some(TabDrop::Onto(_)));
            // A small chip hanging below-right of the pointer, so the gap or the target tab stays visible; over a tab
            // it says that releasing makes a group.
            let label = if grouping {
                format!("{title} · {}", crate::i18n::t("Gruppe bilden"))
            } else {
                title.clone()
            };
            drag_ghost(ui, th, p, &label, color);
        }
        if let (Some((g, label, color)), Some(p)) = (dragging_group, pointer) {
            if let Some(before) = group_gap(g, p) {
                let marker = match before.and_then(|b| {
                    tab_rects
                        .iter()
                        .find(|(i, _)| tabs[*i] == b)
                        .map(|(_, r)| *r)
                }) {
                    Some(r) => r.left() - 1.0,
                    None => tab_rects
                        .last()
                        .map_or(rect.left(), |(_, r)| r.right() + 1.0),
                };
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(marker, rect.center().y + 3.0),
                        vec2(3.0, rect.height() - 14.0),
                    ),
                    CornerRadius::same(2),
                    th.acc,
                );
            }
            drag_ghost(ui, th, p, &label, color);
        }
        // The rest in a menu, if not all fit (tabs of a collapsed group come back with its label).
        if shown.len() < candidates.len() {
            let r =
                Rect::from_center_size(pos2(x + MORE_W / 2.0, rect.center().y), vec2(26.0, 26.0));
            let response = ui
                .interact(
                    r,
                    ui.scope_id().with("classic_tab_more"),
                    egui::Sense::click(),
                )
                .on_hover_text(crate::i18n::t("Weitere Tabs"));
            if response.hovered() {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(6), th.hover());
            }
            self.icons
                .paint(ui.painter(), r.center(), 13.0, "r_chev", th.muted);
            egui::Popup::menu(&response).app_menu().show(|ui| {
                for &index in &candidates {
                    if shown.contains(&index) {
                        continue;
                    }
                    let path = &tabs[index];
                    let title = self
                        .lib
                        .title_of(path)
                        .map(str::to_owned)
                        .unwrap_or_else(|| {
                            path.file_stem()
                                .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
                        });
                    // Tabs of a group show its name in front.
                    let label = match group_of(index) {
                        Some(g) => format!("{} › {title}", group_label(&groups[g], 0)),
                        None => title,
                    };
                    if ui.button(crate::i18n::trs(label)).clicked() {
                        act = Some(ClassicTabAction::Open(path.clone()));
                        ui.close();
                    }
                }
            });
            x += MORE_W;
        }
        let plus =
            Rect::from_center_size(pos2(x + PLUS_W / 2.0, rect.center().y), vec2(30.0, 30.0));
        let response = ui.interact(
            plus,
            ui.scope_id().with("classic_tab_plus"),
            egui::Sense::click(),
        );
        let label = crate::i18n::t("Heft öffnen oder neu anlegen");
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        if response.hovered() {
            ui.painter()
                .rect_filled(plus, CornerRadius::same(8), th.hover());
        }
        self.icons
            .paint(ui.painter(), plus.center(), 16.0, "r_plus", th.ink);
        if response.clicked() {
            act = Some(ClassicTabAction::Library);
        }
        let place = self.document_folder();
        let menu = crate::new_menu::NewMenu {
            folder: &place,
            new_folder: Some("Neuer Ordner"),
            ..self.new_menu(true)
        };
        if let Some(new) = crate::new_menu::plus_menu(&response, th, &mut self.icons, menu) {
            act = Some(ClassicTabAction::New(new));
        }
        let empty_left = x + PLUS_W;
        if crate::title_bar::shown(ui.ctx(), &self.cfg.settings) && empty_left < rect.right() {
            crate::title_bar::add_caption_rect(Rect::from_min_max(
                pos2(empty_left, rect.top()),
                rect.max,
            ));
        }
        egui::Popup::context_menu(&background)
            .app_menu()
            .show(|ui| {
                ui.set_width(crate::editor::menu_width(ui, GROUPING_ROWS));
                if let Some(a) = grouping_items(ui, th, &mut self.icons, !groups.is_empty()) {
                    act = Some(a);
                }
            });
        act
    }

    /// Right-click menu of a tab: name and color of the notebook, pinning, closing (also all tabs of its folder),
    /// groups, grouping by folder, showing its folder. App menu rows (docs/UI_STYLE.md); what it lists is worked out
    /// only while the menu is open.
    fn classic_tab_menu(
        &mut self,
        response: &egui::Response,
        th: &Theme,
        tabs: &[PathBuf],
        index: usize,
        title: &str,
        groups: &[TabGroup],
    ) -> Option<ClassicTabAction> {
        use crate::editor::{menu_row, menu_separator};
        let mut act = None;
        let path = &tabs[index];
        let own = tab_groups::group_of(groups, &path.to_string_lossy());
        egui::Popup::context_menu(response).app_menu().show(|ui| {
            let pinned_tabs = &self.cfg.settings.pinned_tabs;
            let icons = &mut self.icons;
            // Of the open notebook from the editor (just renamed or recolored), of the others from the library.
            let meta = match &self.editor {
                Some(ed) if ed.path.as_deref() == Some(path.as_path()) => Some(&ed.file.meta),
                _ => self.lib.meta_of(path),
            };
            let color = meta.and_then(kritzel_core::library::tab_color);
            let folder = meta.map(|m| m.folder.clone());
            let folder_name = match folder.as_deref() {
                Some("") | None => crate::i18n::t("Oberste Ebene").to_owned(),
                Some(f) => f.rsplit('/').next().unwrap_or(f).to_owned(),
            };
            // One width for all rows (and separators): the widest row, at least room for the name field.
            ui.set_width(
                crate::editor::menu_width(
                    ui,
                    [
                        ("Tabs dieses Ordners schliessen", folder_name.as_str()),
                        ("Neue Gruppe mit diesem Tab", ""),
                    ],
                )
                .max(280.0),
            );
            ui.spacing_mut().item_spacing.y = 0.0;
            let edit = crate::notebook_tabs::TabEdit::of(&mut self.tab_edit, path, title);
            match crate::notebook_tabs::name_and_color_rows(
                ui,
                th,
                icons,
                edit.name_mut(),
                title,
                color,
            ) {
                Some(crate::notebook_tabs::NameOrColor::Rename(name)) => {
                    act = Some(ClassicTabAction::Rename(path.clone(), name));
                    ui.close();
                }
                Some(crate::notebook_tabs::NameOrColor::Color(color)) => {
                    act = Some(ClassicTabAction::Color(path.clone(), color));
                }
                None => {}
            }
            menu_separator(ui, th);
            let mut item = |ui: &mut egui::Ui,
                            icons: &mut crate::icons::Icons,
                            icon: &'static str,
                            label: &str,
                            hint: &str,
                            action: Option<ClassicTabAction>| {
                if menu_row(ui, icons, th, icon, label, hint, action.is_some()).clicked() {
                    act = action;
                    ui.close();
                }
            };
            let pinned = is_pinned(pinned_tabs, path);
            let (pin_icon, pin_label) = if pinned {
                ("mi_LockOpen", "Tab lösen")
            } else {
                ("mi_Lock", "Tab anheften")
            };
            item(
                ui,
                icons,
                pin_icon,
                pin_label,
                "",
                Some(ClassicTabAction::TogglePin(path.clone())),
            );
            menu_separator(ui, th);
            let closable = |list: Vec<PathBuf>| -> Option<ClassicTabAction> {
                (!list.is_empty()).then_some(ClassicTabAction::CloseMany(list))
            };
            let unpinned = |t: &&PathBuf| !is_pinned(pinned_tabs, t);
            item(
                ui,
                icons,
                "r_close",
                "Tab schliessen",
                crate::theme::key_hint("Strg+W"),
                (!pinned).then(|| ClassicTabAction::Close(path.clone())),
            );
            item(
                ui,
                icons,
                "r_close",
                "Andere Tabs schliessen",
                "",
                closable(
                    tabs.iter()
                        .filter(|t| *t != path)
                        .filter(unpinned)
                        .cloned()
                        .collect(),
                ),
            );
            item(
                ui,
                icons,
                "r_close",
                "Tabs rechts schliessen",
                "",
                closable(tabs[index + 1..].iter().filter(unpinned).cloned().collect()),
            );
            // All tabs of the notebook's own folder (exactly that folder, not its subfolders), this one included.
            let same_folder: Vec<PathBuf> = match &folder {
                Some(folder) => tabs
                    .iter()
                    .filter(unpinned)
                    .filter(|t| self.lib.meta_of(t).is_some_and(|m| m.folder == *folder))
                    .cloned()
                    .collect(),
                None => Vec::new(),
            };
            item(
                ui,
                icons,
                "r_folder",
                "Tabs dieses Ordners schliessen",
                &folder_name,
                closable(same_folder),
            );
            menu_separator(ui, th);
            match own {
                Some(_) => item(
                    ui,
                    icons,
                    "r_group",
                    "Aus der Gruppe nehmen",
                    "",
                    Some(ClassicTabAction::RemoveFromGroup(path.clone())),
                ),
                None => item(
                    ui,
                    icons,
                    "r_group",
                    "Neue Gruppe mit diesem Tab",
                    "",
                    Some(ClassicTabAction::NewGroup(path.clone())),
                ),
            }
            let targets: Vec<&TabGroup> = groups
                .iter()
                .enumerate()
                .filter(|(g, _)| Some(*g) != own)
                .map(|(_, g)| g)
                .collect();
            if !targets.is_empty() {
                let trigger = submenu_row(ui, th, icons, "r_group", "Zur Gruppe hinzufügen");
                egui::containers::menu::SubMenu::new().show(ui, &trigger, |ui| {
                    let labels: Vec<String> = targets.iter().map(|g| group_label(g, 0)).collect();
                    ui.set_width(crate::editor::menu_width(
                        ui,
                        labels.iter().map(|l| (l.as_str(), "")),
                    ));
                    for (group, label) in targets.iter().zip(&labels) {
                        item(
                            ui,
                            icons,
                            "r_group",
                            label,
                            "",
                            Some(ClassicTabAction::AddToGroup(path.clone(), group.id.clone())),
                        );
                    }
                });
            }
            menu_separator(ui, th);
            if let Some(a) = grouping_items(ui, th, icons, !groups.is_empty()) {
                act = Some(a);
            }
            menu_separator(ui, th);
            if menu_row(ui, icons, th, "r_folder", "Im Ordner zeigen", "", true).clicked() {
                act = Some(ClassicTabAction::ShowInFolder(path.clone()));
                ui.close();
            }
        });
        act
    }

    /// Right-click menu of a group label: name, color, collapse, ungroup, close all its tabs.
    fn classic_group_menu(
        &self,
        response: &egui::Response,
        group: &TabGroup,
        id: egui::Id,
    ) -> Option<ClassicTabAction> {
        let mut act = None;
        egui::Popup::context_menu(response).app_menu().show(|ui| {
            ui.set_min_width(220.0);
            // The name is edited in a draft and taken over with Enter or when leaving the field.
            let draft_id = id.with("name");
            let mut name = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(draft_id, || group.name.clone())
                    .clone()
            });
            let field = ui.add(
                egui::TextEdit::singleline(&mut name)
                    .hint_text(crate::i18n::t("Name der Gruppe"))
                    .desired_width(f32::INFINITY),
            );
            ui.data_mut(|d| d.insert_temp(draft_id, name.clone()));
            if field.lost_focus() && name.trim() != group.name {
                act = Some(ClassicTabAction::RenameGroup(
                    group.id.clone(),
                    name.clone(),
                ));
                ui.data_mut(|d| d.remove::<String>(draft_id));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for color in tab_groups::COLORS {
                    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
                    if group.color == color {
                        ui.painter().circle_stroke(
                            r.center(),
                            11.0,
                            Stroke::new(2.0, ui.visuals().selection.stroke.color),
                        );
                    }
                    ui.painter().circle_filled(r.center(), 8.0, rgb(color));
                    if resp.clicked() {
                        act = Some(ClassicTabAction::ColorGroup(group.id.clone(), color));
                    }
                }
            });
            ui.separator();
            let toggle = if group.collapsed {
                "Gruppe aufklappen"
            } else {
                "Gruppe zuklappen"
            };
            if ui.button(crate::i18n::tx(toggle)).clicked() {
                act = Some(ClassicTabAction::ToggleGroup(group.id.clone()));
                ui.close();
            }
            if ui.button(crate::i18n::t("Gruppierung aufheben")).clicked() {
                act = Some(ClassicTabAction::Ungroup(group.id.clone()));
                ui.close();
            }
            if ui
                .button(crate::i18n::t("Gruppe schliessen"))
                .on_hover_text(crate::i18n::t("Schliesst alle Tabs der Gruppe"))
                .clicked()
            {
                act = Some(ClassicTabAction::CloseGroup(group.id.clone()));
                ui.close();
            }
        });
        act
    }
}

fn is_pinned(pinned_tabs: &[String], path: &Path) -> bool {
    let text = path.to_string_lossy();
    pinned_tabs.iter().any(|p| *p == text)
}

/// Menu row that unfolds a submenu (shown with `SubMenu` on it), like the rows of the "Neu" menu.
fn submenu_row(
    ui: &mut egui::Ui,
    th: &Theme,
    icons: &mut crate::icons::Icons,
    icon: &'static str,
    label: &'static str,
) -> egui::Response {
    crate::new_menu::row(
        ui,
        th,
        icons,
        icon,
        crate::i18n::t(label),
        crate::new_menu::Extra {
            unfolded: Some(false),
            ..Default::default()
        },
    )
}

/// Rows of [`grouping_items`], for the width of the strip's menu.
const GROUPING_ROWS: [(&str, &str); 3] = [
    ("Nach Ordner gruppieren", ""),
    ("Nach genauem Ordner", ""),
    ("Alle Gruppen aufheben", ""),
];

/// "Nach Ordner gruppieren" (top folder or exact folder) and "Alle Gruppen aufheben", in the tab menu and the
/// strip's menu.
fn grouping_items(
    ui: &mut egui::Ui,
    th: &Theme,
    icons: &mut crate::icons::Icons,
    any_groups: bool,
) -> Option<ClassicTabAction> {
    use crate::editor::menu_row;
    let mut act = None;
    let trigger = submenu_row(ui, th, icons, "r_folder", "Nach Ordner gruppieren");
    egui::containers::menu::SubMenu::new().show(ui, &trigger, |ui| {
        ui.set_width(crate::editor::menu_width(ui, GROUPING_ROWS));
        if menu_row(ui, icons, th, "r_folder", "Nach oberstem Ordner", "", true)
            .on_hover_text(crate::i18n::t(
                "Mathe/Analysis und Mathe/Algebra kommen zusammen in Mathe",
            ))
            .clicked()
        {
            act = Some(ClassicTabAction::GroupByFolder(FolderDepth::Top));
            ui.close();
        }
        if menu_row(ui, icons, th, "r_folder", "Nach genauem Ordner", "", true)
            .on_hover_text(crate::i18n::t("Jeder Unterordner wird eine eigene Gruppe"))
            .clicked()
        {
            act = Some(ClassicTabAction::GroupByFolder(FolderDepth::Exact));
            ui.close();
        }
    });
    if menu_row(
        ui,
        icons,
        th,
        "r_group",
        "Alle Gruppen aufheben",
        "",
        any_groups,
    )
    .clicked()
    {
        act = Some(ClassicTabAction::UngroupAll);
        ui.close();
    }
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Classic view with four notebooks in a fresh storage location.
    fn classic_app(name: &str) -> (App, PathBuf, Vec<PathBuf>) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-classic-tabs")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let paths: Vec<PathBuf> = (1..=4)
            .map(|n| {
                let file = kritzel_core::notebook_new::create(
                    &kritzel_core::notebook_new::NewNotebook {
                        title: &format!("Blatt {n}"),
                        folder: ["Mathe/Analysis", "Physik", "Mathe/Algebra", ""][n as usize - 1],
                        ..Default::default()
                    },
                    &format!("nb{n}"),
                    n,
                )
                .unwrap();
                let path = data.join(format!("nb{n}.kritzel"));
                crate::host::save_notebook(&file, &path).unwrap();
                path
            })
            .collect();
        let mut cfg = crate::Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        cfg.settings.one_note_layout = false;
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data), None);
        (app, root, paths)
    }

    fn open_path(app: &App) -> Option<PathBuf> {
        app.editor.as_ref().and_then(|ed| ed.path.clone())
    }

    #[test]
    fn opened_notebooks_become_tabs_closing_moves_to_the_neighbor_and_they_survive_a_restart() {
        let (mut app, root, paths) = classic_app("open-close");
        for path in &paths[..3] {
            app.open_wait(path);
        }
        assert_eq!(app.classic_tab_paths(), paths[..3].to_vec());
        // Opening one again adds no second tab.
        app.open_wait(&paths[0]);
        assert_eq!(app.classic_tab_paths().len(), 3);
        // Switching directly saves the left notebook in the background (not lost, not replaced).
        assert!(app.retiring.len() <= 3);
        // × on the active middle tab: the right neighbor takes over.
        app.open_wait(&paths[1]);
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Close(paths[1].clone()),
        );
        app.poll_opening_wait();
        assert_eq!(open_path(&app).as_ref(), Some(&paths[2]));
        // × on an inactive tab changes nothing else.
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Close(paths[0].clone()),
        );
        assert_eq!(open_path(&app).as_ref(), Some(&paths[2]));
        assert_eq!(app.classic_tab_paths(), vec![paths[2].clone()]);
        // The last tab closed: the library.
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Close(paths[2].clone()),
        );
        assert!(app.editor.is_none());
        assert!(app.classic_tab_paths().is_empty());
        // After a restart the tabs come back; a deleted notebook loses its tab.
        app.open_wait(&paths[0]);
        app.open_wait(&paths[3]);
        std::fs::remove_file(&paths[0]).unwrap();
        let settings = app.cfg.settings.clone();
        let mut cfg = crate::Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        cfg.settings = settings;
        let again = App::build(cfg, crate::pen::PenInput::empty(), None);
        assert_eq!(
            again.cfg.settings.open_tabs,
            vec![paths[3].to_string_lossy().into_owned()]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn tab_lines(app: &App) -> Vec<String> {
        app.classic_tab_paths()
            .iter()
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn group_lines(app: &App) -> Vec<(String, Vec<String>)> {
        app.cfg
            .settings
            .tab_groups
            .iter()
            .map(|g| {
                let tabs = g
                    .tabs
                    .iter()
                    .map(|t| {
                        Path::new(t)
                            .file_stem()
                            .unwrap()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .collect();
                (g.name.clone(), tabs)
            })
            .collect()
    }

    /// A group dragged by its label moves with all its tabs and is saved like a tab move.
    #[test]
    fn a_group_dragged_by_its_label_moves_with_all_its_tabs() {
        let (mut app, root, paths) = classic_app("drag-whole-group");
        for path in &paths {
            app.open_wait(path);
        }
        let ctx = egui::Context::default();
        app.apply_classic_tab_action(
            &ctx,
            ClassicTabAction::GroupOnto {
                tab: paths[1].clone(),
                onto: paths[0].clone(),
            },
        );
        assert_eq!(tab_lines(&app), ["nb1", "nb2", "nb3", "nb4"]);
        let id = app.cfg.settings.tab_groups[0].id.clone();
        app.apply_classic_tab_action(
            &ctx,
            ClassicTabAction::MoveGroup {
                group: id.clone(),
                before: None,
            },
        );
        assert_eq!(tab_lines(&app), ["nb3", "nb4", "nb1", "nb2"]);
        app.apply_classic_tab_action(
            &ctx,
            ClassicTabAction::MoveGroup {
                group: id,
                before: Some(paths[3].clone()),
            },
        );
        assert_eq!(tab_lines(&app), ["nb3", "nb1", "nb2", "nb4"]);
        assert_eq!(group_lines(&app)[0].1, ["nb1", "nb2"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn dragging_moves_tabs_dropping_onto_one_groups_and_a_group_closes_at_once() {
        let (mut app, root, paths) = classic_app("drag-groups");
        for path in &paths {
            app.open_wait(path);
        }
        assert_eq!(tab_lines(&app), ["nb1", "nb2", "nb3", "nb4"]);
        // Dropped between: it stays at the new place.
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Move {
                tab: paths[3].clone(),
                before: Some(paths[0].clone()),
            },
        );
        assert_eq!(tab_lines(&app), ["nb4", "nb1", "nb2", "nb3"]);
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Move {
                tab: paths[3].clone(),
                before: None,
            },
        );
        assert_eq!(tab_lines(&app), ["nb1", "nb2", "nb3", "nb4"]);
        // Dropped onto a tab: a group, named after the folder both share (Analysis and Algebra share none).
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::GroupOnto {
                tab: paths[2].clone(),
                onto: paths[0].clone(),
            },
        );
        assert_eq!(tab_lines(&app), ["nb1", "nb3", "nb2", "nb4"]);
        assert_eq!(
            group_lines(&app),
            [(String::new(), vec!["nb1".into(), "nb3".into()])]
        );
        // Collapse and rename; the active tab stays open meanwhile.
        let id = app.cfg.settings.tab_groups[0].id.clone();
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::ToggleGroup(id.clone()),
        );
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::RenameGroup(id.clone(), " Mathe ".into()),
        );
        assert!(app.cfg.settings.tab_groups[0].collapsed);
        assert_eq!(app.cfg.settings.tab_groups[0].name, "Mathe");
        // Groups survive a restart (stored in the settings).
        let saved = crate::Config::from_json(app.cfg.json()).settings;
        assert_eq!(saved.tab_groups, app.cfg.settings.tab_groups);
        // Closing the group closes both its tabs; the open notebook (nb4) stays.
        assert_eq!(open_path(&app).as_ref(), Some(&paths[3]));
        app.apply_classic_tab_action(&egui::Context::default(), ClassicTabAction::CloseGroup(id));
        assert_eq!(tab_lines(&app), ["nb2", "nb4"]);
        assert!(app.cfg.settings.tab_groups.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn tabs_group_by_their_top_or_exact_folder_and_close_others_or_to_the_right() {
        let (mut app, root, paths) = classic_app("by-folder");
        for path in &paths {
            app.open_wait(path);
        }
        app.lib.scan();
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::GroupByFolder(FolderDepth::Top),
        );
        assert_eq!(tab_lines(&app), ["nb1", "nb3", "nb2", "nb4"]);
        assert_eq!(
            group_lines(&app),
            [
                ("Mathe".into(), vec!["nb1".into(), "nb3".into()]),
                ("Physik".into(), vec!["nb2".into()]),
            ],
            "the notebook at the top level stays without a group"
        );
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::GroupByFolder(FolderDepth::Exact),
        );
        assert_eq!(
            group_lines(&app)
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            ["Analysis", "Algebra", "Physik"]
        );
        app.apply_classic_tab_action(&egui::Context::default(), ClassicTabAction::UngroupAll);
        assert!(app.cfg.settings.tab_groups.is_empty());
        assert_eq!(tab_lines(&app).len(), 4, "ungrouping keeps the tabs");
        // Close the tabs to the right of nb3, then all others: the active one (nb4) closed moves to a neighbor.
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::CloseMany(vec![paths[1].clone(), paths[3].clone()]),
        );
        app.poll_opening_wait();
        assert_eq!(tab_lines(&app), ["nb1", "nb3"]);
        assert!(open_path(&app).is_some_and(|p| p == paths[0] || p == paths[2]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_tab_only_looked_at_closes_when_leaving_but_not_when_switching_or_after_a_change() {
        let (mut app, root, paths) = classic_app("leave-unused");
        let tabs = |app: &App| app.classic_tab_paths();
        // Opened, drawn and scrolled through, left with the logo without any change: the tab is gone again.
        app.open_wait(&paths[0]);
        assert_eq!(tabs(&app), vec![paths[0].clone()]);
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        for n in 0..6 {
            let mut input = crate::qa_render::input(1200.0, 800.0, n);
            if n > 1 {
                input.events = vec![
                    egui::Event::PointerMoved(pos2(600.0, 400.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -400.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    },
                ];
            }
            let mut out = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut frame));
            out.textures_delta.clear();
        }
        assert!(!app.editor.as_ref().unwrap().changed_since_open());
        app.go_home();
        assert!(app.editor.is_none());
        assert!(
            tabs(&app).is_empty(),
            "a notebook only looked at leaves no tab"
        );
        // Changed (even if already saved in the background since): the tab stays.
        app.open_wait(&paths[0]);
        let ed = app.editor.as_mut().unwrap();
        ed.dirty = true;
        ed.save_in_background().unwrap();
        assert!(!ed.dirty);
        app.leave_document();
        assert_eq!(tabs(&app), vec![paths[0].clone()]);
        // A tab that existed before stays even unchanged.
        app.open_wait(&paths[0]);
        app.leave_document();
        assert_eq!(tabs(&app), vec![paths[0].clone()]);
        // A new tab left by switching to another tab stays, also when that one is then left unchanged.
        app.open_wait(&paths[1]);
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Open(paths[0].clone()),
        );
        app.poll_opening_wait();
        app.go_home();
        assert_eq!(tabs(&app), vec![paths[0].clone(), paths[1].clone()]);
        // A pinned new tab stays.
        app.open_wait(&paths[2]);
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::TogglePin(paths[2].clone()),
        );
        app.go_home();
        assert!(tabs(&app).contains(&paths[2]));
        // Opened again while it is still being put away: it gets its tab back.
        app.open_wait(&paths[3]);
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Open(paths[0].clone()),
        );
        app.poll_opening_wait();
        app.apply_classic_tab_action(
            &egui::Context::default(),
            ClassicTabAction::Close(paths[3].clone()),
        );
        app.open_wait(&paths[3]);
        assert!(tabs(&app).contains(&paths[3]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_tab_menu_renames_the_notebook_and_sets_the_color_of_its_dot() {
        let (mut app, root, paths) = classic_app("rename-color");
        app.open_wait(&paths[0]);
        app.open_wait(&paths[1]);
        let ctx = egui::Context::default();
        // The open notebook and one in another tab.
        for path in [&paths[1], &paths[0]] {
            app.apply_classic_tab_action(
                &ctx,
                ClassicTabAction::Rename(path.clone(), "Neuer Name".into()),
            );
            app.apply_classic_tab_action(
                &ctx,
                ClassicTabAction::Color(path.clone(), Some(0x1B57A5)),
            );
        }
        let meta = &app.editor.as_ref().unwrap().file.meta;
        assert_eq!(meta.title, "Neuer Name");
        assert_eq!(kritzel_core::library::tab_color(meta), Some(0x1B57A5));
        let other = crate::host::read_notebook(&paths[0]).unwrap();
        assert_eq!(other.meta.title, "Neuer Name");
        assert_eq!(
            kritzel_core::library::tab_color(&other.meta),
            Some(0x1B57A5)
        );
        // Back to the automatic color.
        app.apply_classic_tab_action(&ctx, ClassicTabAction::Color(paths[1].clone(), None));
        let meta = &app.editor.as_ref().unwrap().file.meta;
        assert_eq!(kritzel_core::library::tab_color(meta), None);
        // Renaming counts as a change: leaving keeps the tab.
        app.go_home();
        assert_eq!(app.classic_tab_paths().len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ctrl_tab_switches_round_and_ctrl_w_closes() {
        let (app, root, paths) = classic_app("keys");
        let ctx = egui::Context::default();
        let key = |key, modifiers: egui::Modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut result = None;
        let tabs = paths[..3].to_vec();
        let mut press = |event: egui::Event| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ui| result = app.classic_tab_keys(ui, &tabs, Some(2)),
            );
            out.textures_delta.clear();
            result.clone()
        };
        assert_eq!(
            press(key(egui::Key::Tab, egui::Modifiers::COMMAND)),
            Some(ClassicTabAction::Open(paths[0].clone())),
            "after the last tab comes the first"
        );
        assert_eq!(
            press(key(
                egui::Key::Tab,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT
            )),
            Some(ClassicTabAction::Open(paths[1].clone()))
        );
        assert_eq!(
            press(key(egui::Key::W, egui::Modifiers::COMMAND)),
            Some(ClassicTabAction::Close(paths[2].clone()))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Visual check of the tab strip with groups (and, with `drag_to`, a tab being dragged there):
    /// `cargo test -p kritzel-desktop --lib classic_tab_snapshot -- --ignored`, images in `qa_render::dir()`.
    #[test]
    #[ignore]
    fn classic_tab_snapshot() {
        use crate::qa_render;
        // The last one right-clicks a tab: its menu with name, color and the closing rows.
        for (name, drag, menu) in [
            ("klassische-tabs", None, None),
            (
                "klassische-tabs-ziehen",
                Some((pos2(560.0, 22.0), pos2(1030.0, 22.0))),
                None,
            ),
            (
                "klassische-tabs-gruppe",
                Some((pos2(300.0, 22.0), pos2(800.0, 22.0))),
                None,
            ),
            ("klassische-tabs-menue", None, Some(pos2(300.0, 22.0))),
            // The label "Mathe" dragged behind the last tab: the whole group moves (marker and chip).
            (
                "klassische-tabs-gruppe-ziehen",
                Some((pos2(128.0, 22.0), pos2(895.0, 22.0))),
                None,
            ),
        ] {
            let height = if menu.is_some() { 760.0 } else { 160.0 };
            let (mut app, root, paths) = classic_app(name);
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            for path in &paths {
                app.open_wait(path);
            }
            app.lib.scan();
            app.apply_classic_tab_action(
                &egui::Context::default(),
                ClassicTabAction::GroupByFolder(FolderDepth::Top),
            );
            let physik = app.cfg.settings.tab_groups[1].id.clone();
            app.apply_classic_tab_action(
                &egui::Context::default(),
                ClassicTabAction::ToggleGroup(physik),
            );
            let mut frame = eframe::Frame::_new_kittest();
            let mut output = None;
            for i in 0..8 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                let mut input = qa_render::input(1280.0, height, i);
                if let Some(at) = menu
                    && i == 2
                {
                    input.events.push(egui::Event::PointerMoved(at));
                    for pressed in [true, false] {
                        input.events.push(egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Secondary,
                            pressed,
                            modifiers: Default::default(),
                        });
                    }
                }
                // Press on a tab, then drag it along the strip (egui needs a few frames to call it a drag).
                if let Some((from, to)) = drag {
                    let at = match i {
                        0..=2 => from,
                        3 => from + (to - from) * 0.3,
                        _ => to,
                    };
                    input.events.push(egui::Event::PointerMoved(at));
                    if i == 2 {
                        input.events.push(egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: Default::default(),
                        });
                    }
                }
                output = Some(ctx.run_ui(input, |ui| {
                    eframe::App::ui(&mut app, ui, &mut frame);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1280.0, height, name);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn all_tabs_fit_until_they_reach_their_minimum_width_then_the_active_one_stays() {
        // Plenty of room: all, at most the full width.
        assert_eq!(visible(3, Some(1), 1000.0), (vec![0, 1, 2], TAB_MAX));
        // Narrower: all, shrunk.
        let (shown, w) = visible(5, Some(0), 700.0);
        assert_eq!(shown.len(), 5);
        assert!((TAB_MIN..TAB_MAX).contains(&w));
        // Too narrow: as many as fit, the active one replaces the last one.
        let (shown, w) = visible(10, Some(8), 600.0);
        assert_eq!(w, TAB_MIN);
        assert!(shown.contains(&8));
        assert_eq!(shown.len(), ((600.0 - PLUS_W - MORE_W) / TAB_MIN) as usize);
        assert_eq!(visible(0, None, 600.0).0, Vec::<usize>::new());
    }
}
