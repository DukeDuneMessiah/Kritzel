//! Tabs of the classic view (user decision 2026-11-23, "like in Goodnotes"): only the notebooks opened, in the order
//! they were opened, each with × to close, `+` goes to the library to open another one. They sit in the title bar
//! (`title_bar`), with "Systemrahmen verwenden" in their own row below the system's bar. The OneNote view shows all
//! notebooks of a folder instead (`notebook_tabs`); both share the look and the colors.
//!
//! The open tabs are kept in the settings (`openTabs`, file paths) and come back after a restart; tabs of another
//! storage location are kept but only shown while it is active. Switching tabs saves the left notebook in the
//! background like the OneNote tabs (`App::poll_opening`).
//!
//! Speed: per frame one look-up per visible tab in the library list (title, color), nothing that grows with a
//! notebook; the settings are written only when a tab is opened, closed or renamed.
use super::*;
use crate::notebook_tabs::{notebook_color, truncate};
use crate::theme::AppMenu;

const TAB_MAX: f32 = 220.0;
const TAB_MIN: f32 = 110.0;
const PLUS_W: f32 = 36.0;
const MORE_W: f32 = 30.0;
/// Space for the close button at the right end of a tab.
const CLOSE_W: f32 = 26.0;

/// What a click in the tab strip wants.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ClassicTabAction {
    Open(PathBuf),
    Close(PathBuf),
    /// `+`: to the library, to open or create a notebook.
    Library,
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
    }
    (shown, TAB_MIN)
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

    /// Open tabs of the current storage location (notebooks in its folder).
    fn classic_tab_paths(&self) -> Vec<PathBuf> {
        let dir = self.lib.data_dir();
        self.cfg
            .settings
            .open_tabs
            .iter()
            .map(PathBuf::from)
            .filter(|path| dir.is_none() || path.parent() == dir)
            .collect()
    }

    /// A notebook was opened in the classic view: it gets a tab (at the end) if it has none yet.
    pub(super) fn classic_tab_opened(&mut self, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        if !self.cfg.settings.open_tabs.contains(&text) {
            self.cfg.settings.open_tabs.push(text);
            self.save_classic_tabs();
        }
    }

    /// The file of a notebook was renamed.
    pub(super) fn classic_tab_moved(&mut self, from: &Path, to: &Path) {
        let from = from.to_string_lossy();
        if let Some(tab) = self.cfg.settings.open_tabs.iter_mut().find(|t| **t == from) {
            *tab = to.to_string_lossy().into_owned();
            self.save_classic_tabs();
        }
    }

    /// The notebook is gone (trash): its tab too.
    pub(super) fn classic_tab_forget(&mut self, path: &Path) {
        let text = path.to_string_lossy();
        let before = self.cfg.settings.open_tabs.len();
        self.cfg.settings.open_tabs.retain(|t| *t != text);
        if self.cfg.settings.open_tabs.len() != before {
            self.save_classic_tabs();
        }
    }

    fn save_classic_tabs(&mut self) {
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

    pub(super) fn apply_classic_tab_action(&mut self, action: ClassicTabAction) {
        match action {
            ClassicTabAction::Open(path) => self.open(&path),
            ClassicTabAction::Library => self.close_editor(),
            ClassicTabAction::Close(path) => {
                let tabs = self.classic_tab_paths();
                let active = self.editor.as_ref().and_then(|ed| ed.path.as_deref()) == Some(&path);
                self.classic_tab_forget(&path);
                if !active {
                    return;
                }
                // Like a browser: the neighbor to the right takes over, otherwise the one to the left; without
                // any the library.
                let at = tabs.iter().position(|t| *t == path).unwrap_or(0);
                let next = tabs
                    .get(at + 1)
                    .or_else(|| at.checked_sub(1).and_then(|i| tabs.get(i)));
                match next.cloned() {
                    Some(next) => self.open(&next),
                    None => self.close_editor(),
                }
            }
        }
    }

    /// Draws the tab strip into `rect` (between logo and window buttons).
    pub(super) fn classic_tab_strip(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        th: &Theme,
    ) -> Option<ClassicTabAction> {
        let tabs = self.classic_tab_paths();
        let current = self.editor.as_ref().and_then(|ed| ed.path.clone());
        let active = current
            .as_ref()
            .and_then(|c| tabs.iter().position(|t| t == c));
        let (shown, tab_w) = visible(tabs.len(), active, rect.width());
        let mut act = None;
        let top = rect.top() + 6.0;
        let mut x = rect.left() + 4.0;
        for &index in &shown {
            let path = &tabs[index];
            let on = Some(index) == active;
            // Title and color: of the open notebook directly, of the others from the library list.
            let (title, color) = match (&self.editor, self.lib.meta_of(path)) {
                (Some(ed), _) if on => (ed.file.meta.title.clone(), notebook_color(&ed.file.meta)),
                (_, Some(meta)) => (meta.title.clone(), notebook_color(meta)),
                _ => (
                    path.file_stem()
                        .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
                    th.muted,
                ),
            };
            let r = Rect::from_min_max(pos2(x, top), pos2(x + tab_w - 2.0, rect.bottom()));
            let id = ui.scope_id().with(("classic_tab", index));
            let response = ui
                .interact(r, id, egui::Sense::click())
                .on_hover_text(title.clone());
            let close_r = Rect::from_center_size(
                pos2(r.right() - CLOSE_W / 2.0 - 2.0, r.center().y),
                vec2(22.0, 22.0),
            );
            let close = ui.interact(close_r, id.with("close"), egui::Sense::click());
            let hot = response.hovered() || close.hovered();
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
            let cy = r.center().y;
            ui.painter()
                .circle_filled(pos2(r.left() + 14.0, cy), 4.0, color);
            let (text, _) = truncate(ui, &title, r.width() - 24.0 - CLOSE_W - 6.0, 12.5);
            ui.painter().text(
                pos2(r.left() + 24.0, cy),
                Align2::LEFT_CENTER,
                text,
                font(12.5, if on { W::Semi } else { W::Medium }),
                if on { th.ink } else { th.muted },
            );
            // The cross on the active tab and under the pointer, like in a browser.
            if on || hot {
                if close.hovered() {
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
            if close.clicked() || response.middle_clicked() {
                act = Some(ClassicTabAction::Close(path.clone()));
            } else if response.clicked() && !on {
                act = Some(ClassicTabAction::Open(path.clone()));
            }
            x += tab_w;
        }
        // The rest in a menu, if not all fit.
        if shown.len() < tabs.len() {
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
                for (index, path) in tabs.iter().enumerate() {
                    if shown.contains(&index) {
                        continue;
                    }
                    let title = self
                        .lib
                        .title_of(path)
                        .map(str::to_owned)
                        .unwrap_or_else(|| {
                            path.file_stem()
                                .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
                        });
                    if ui.button(crate::i18n::trs(title)).clicked() {
                        act = Some(ClassicTabAction::Open(path.clone()));
                        ui.close();
                    }
                }
            });
            x += MORE_W;
        }
        let plus =
            Rect::from_center_size(pos2(x + PLUS_W / 2.0, rect.center().y), vec2(30.0, 30.0));
        let response = ui
            .interact(
                plus,
                ui.scope_id().with("classic_tab_plus"),
                egui::Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Heft öffnen oder neu anlegen"));
        if response.hovered() {
            ui.painter()
                .rect_filled(plus, CornerRadius::same(8), th.hover());
        }
        self.icons
            .paint(ui.painter(), plus.center(), 16.0, "r_plus", th.ink);
        if response.clicked() {
            act = Some(ClassicTabAction::Library);
        }
        act
    }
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
        app.apply_classic_tab_action(ClassicTabAction::Close(paths[1].clone()));
        app.poll_opening_wait();
        assert_eq!(open_path(&app).as_ref(), Some(&paths[2]));
        // × on an inactive tab changes nothing else.
        app.apply_classic_tab_action(ClassicTabAction::Close(paths[0].clone()));
        assert_eq!(open_path(&app).as_ref(), Some(&paths[2]));
        assert_eq!(app.classic_tab_paths(), vec![paths[2].clone()]);
        // The last tab closed: the library.
        app.apply_classic_tab_action(ClassicTabAction::Close(paths[2].clone()));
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
