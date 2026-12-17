//! One page-kind menu for every place that adds pages, and one page list for every place that jumps to a page (user
//! wish 2026-12-17: adding pages looked different in each place, "Unterseite hinzufügen" offered no choice at all,
//! and in the Ribbon view only the "1 / 4" pill showed that a notebook had more pages).
//!
//! - [`Editor::page_kind_items`]: "Wie diese Seite", paper page (four templates, more formats, own templates) and
//!   endless page (four templates). Shown by the "Seite hinzufügen" button and "Unterseite hinzufügen" of the page
//!   navigation, the ribbon's "Neue Seite", "Neue Seite darüber/darunter" of the classic page bar and the page list.
//! - [`Editor::add_page_at`]: puts the chosen kind before, after (behind its subpages) or under a page.
//! - [`Editor::page_list_items`]: all pages with their titles, subpages indented, a click opens one. Opens from the
//!   "1 / 4" pill, the ribbon's "Seiten" button and the menu of the open notebook's tab.

use super::*;
use crate::new_menu::{Extra, caption, row};

/// Kind of a new page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PageKind {
    /// Like the reference page: format, template, spacing and paper color; an endless page stays endless.
    Like,
    /// Paper or endless page with one of the four backgrounds.
    Template {
        endless: bool,
        template: &'static str,
    },
    /// One of the user's saved page templates (`page_templates_host`).
    Saved(String),
    /// "Weitere Formate & Vorlagen …": the insert dialog with format, template and paper color.
    More,
}

/// Where a new page goes, relative to the reference page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PagePlace {
    Before,
    /// After the page and its subpages, on the same level.
    After,
    /// First subpage of the page, one level deeper.
    Sub,
}

/// What was chosen in the page list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PageListChoice {
    Open(usize),
    Add(PagePlace, PageKind),
    Overview,
}

/// The four backgrounds of a new page: template, icon, label.
const BACKGROUNDS: [(&str, &str, &str); 4] = [
    ("BLANK", "a_description", "Leer"),
    ("LINED", "r_format", "Liniert"),
    ("GRID", "r_grid", "Kariert"),
    ("DOTS", "r_linegrid", "Gepunktet"),
];

/// Width of the page menus.
pub(crate) const PAGE_MENU_WIDTH: f32 = 290.0;

impl Editor {
    /// Whether paper and endless pages mix in one notebook: in the Ribbon view (with or without the page navigation).
    /// The classic view keeps a notebook all paper or all endless.
    pub(crate) fn mixes_pages(&self) -> bool {
        self.navigation_pages || self.one_note_layout
    }

    /// Whether a page of this kind can be added here (see [`Self::mixes_pages`]).
    pub(crate) fn can_add_page_kind(&self, endless: bool) -> bool {
        self.mixes_pages() || endless != self.can_add_paper_pages()
    }

    /// Rows of the page-kind menu for a new page placed at `reference`. The kind of the reference page comes first.
    pub(crate) fn page_kind_items(
        &self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        reference: usize,
    ) -> Option<PageKind> {
        let mut chosen = None;
        let reference_endless = self
            .file
            .meta
            .pages
            .get(reference)
            .is_some_and(|page| page.endless == Some(true));
        let like = Extra {
            hint: Some(crate::i18n::t("Gleiche Art, Vorlage und Farbe")),
            ..Default::default()
        };
        let enabled = self.can_add_page_kind(reference_endless);
        if ui
            .add_enabled_ui(enabled, |ui| {
                row(
                    ui,
                    th,
                    icons,
                    "r_addpage",
                    crate::i18n::t("Wie diese Seite"),
                    like,
                )
            })
            .inner
            .clicked()
        {
            chosen = Some(PageKind::Like);
        }
        let sections = if reference_endless {
            [true, false]
        } else {
            [false, true]
        };
        for endless in sections {
            ui.separator();
            caption(
                ui,
                th,
                crate::i18n::t(if endless {
                    "Endlosseite"
                } else {
                    "Papierseite"
                }),
            );
            let enabled = self.can_add_page_kind(endless);
            let missing =
                crate::i18n::t("Papier- und Endlosseiten mischen geht in der Ribbon-Ansicht");
            ui.add_enabled_ui(enabled, |ui| {
                for (template, icon, label) in BACKGROUNDS {
                    let response =
                        row(ui, th, icons, icon, crate::i18n::t(label), Extra::default())
                            .on_disabled_hover_text(missing);
                    if response.clicked() {
                        chosen = Some(PageKind::Template { endless, template });
                    }
                }
                if endless {
                    return;
                }
                let more = Extra {
                    hint: Some(crate::i18n::t("A4, A5, 16:9, Cornell, Noten …")),
                    ..Default::default()
                };
                if row(
                    ui,
                    th,
                    icons,
                    "r_palette",
                    crate::i18n::t("Weitere Formate & Vorlagen …"),
                    more,
                )
                .on_disabled_hover_text(missing)
                .clicked()
                {
                    chosen = Some(PageKind::More);
                }
                let own = crate::page_templates_host::list();
                if !own.is_empty() {
                    caption(ui, th, crate::i18n::t("Eigene Vorlagen"));
                    for info in own {
                        if row(ui, th, icons, "mi_Bookmarks", &info.name, Extra::default())
                            .clicked()
                        {
                            chosen = Some(PageKind::Saved(info.id));
                        }
                    }
                }
            });
        }
        chosen
    }

    /// A row that unfolds the page-kind menu to the side. Returns the chosen kind.
    pub(crate) fn page_kind_submenu(
        &self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
        (icon, label, hint): (&'static str, &'static str, Option<&str>),
        reference: usize,
    ) -> Option<PageKind> {
        let extra = Extra {
            hint,
            unfolded: Some(false),
            ..Default::default()
        };
        let trigger = row(ui, th, icons, icon, crate::i18n::t(label), extra);
        egui::containers::menu::SubMenu::new()
            .show(ui, &trigger, |ui| {
                crate::new_menu::scrolling(ui, PAGE_MENU_WIDTH, |ui| {
                    self.page_kind_items(ui, th, icons, reference)
                })
            })
            .and_then(|menu| menu.inner)
    }

    /// Where a page placed at `reference` goes: (page index, navigation depth).
    fn page_slot(&self, reference: usize, place: PagePlace) -> (usize, usize) {
        let pages = &self.file.meta.pages;
        let depth = pages
            .get(reference)
            .map_or(0, |page| page.navigation_depth());
        // `add_page_at` has gone to the reference page, so its row is the current one.
        debug_assert_eq!(self.page, reference);
        let (row, mains) = self.navigation_page_indices();
        let row_start = mains.get(row).copied().unwrap_or(reference);
        match place {
            PagePlace::Before => (row_start, depth),
            // Right after the page's own row (its comment pages): the first child.
            PagePlace::Sub => (
                mains.get(row + 1).copied().unwrap_or(pages.len()),
                (depth + 1).min(8),
            ),
            // Behind the subpages: before the next page on this level or above.
            PagePlace::After => {
                let next = mains[(row + 1).min(mains.len())..]
                    .iter()
                    .copied()
                    .find(|&i| pages[i].navigation_depth() <= depth)
                    .unwrap_or(pages.len());
                (next, depth)
            }
        }
    }

    /// Adds a page of `kind` at `place` relative to page `reference` and opens it. Returns its index; `More` opens
    /// the insert dialog instead (the page is placed when it is confirmed).
    pub(crate) fn add_page_at(
        &mut self,
        reference: usize,
        place: PagePlace,
        kind: PageKind,
    ) -> Option<usize> {
        self.split.active = false;
        let reference = reference.min(self.file.meta.pages.len().checked_sub(1)?);
        if self.page != reference {
            self.save_or_toast_in_background();
            self.go_aligned(reference, scroll::Align::Top);
        }
        let (index, depth) = self.page_slot(reference, place);
        let mut like = self.page_ref().clone();
        let at = match kind {
            PageKind::Like => {
                let endless = like.endless == Some(true);
                if !self.can_add_page_kind(endless) {
                    return None;
                }
                self.insert_page(index, &like, endless)?
            }
            PageKind::Template { endless, template } => {
                if !self.can_add_page_kind(endless) {
                    return None;
                }
                if !endless && like.endless == Some(true) {
                    // From an endless page to a bounded paper page: A4 portrait, keeping the paper color.
                    like.w = 595.0;
                    like.h = 842.0;
                    like.endless = None;
                    if let Some(paper) = self.endless_config.as_ref().and_then(|c| c.paper) {
                        like.extra.insert("paper".into(), paper.into());
                    }
                }
                self.insert_page_with_template(index, &like, endless, Some(template))?
            }
            PageKind::Saved(id) => {
                self.media.insert_place = Some((index, depth));
                return self.add_page_from_template(&id);
            }
            PageKind::More => {
                self.media.insert_place = Some((index, depth));
                self.open_insert_dialog();
                return None;
            }
        };
        self.place_depth(at, depth);
        Some(at)
    }

    /// Where the insert dialog or a saved template puts its page: the slot chosen in a page menu, otherwise right
    /// after the current page.
    pub(super) fn take_insert_place(&mut self) -> (usize, Option<usize>) {
        match self.media.insert_place.take() {
            Some((index, depth)) => (index.min(self.file.meta.pages.len()), Some(depth)),
            None => (self.page + 1, None),
        }
    }

    /// Gives a new page the navigation depth of its slot (part of the insertion's undo step).
    pub(super) fn place_depth(&mut self, at: usize, depth: usize) {
        if let Some(page) = self.file.meta.pages.get_mut(at)
            && page.navigation_depth() != depth
        {
            page.set_navigation_depth(depth);
        }
    }

    /// Rows of the page list: every page (comment pages stay with theirs), subpages indented, the current one marked;
    /// below them adding pages and the overview.
    pub(crate) fn page_list_items(
        &self,
        ui: &mut Ui,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<PageListChoice> {
        let mut chosen = None;
        let (current_row, mains) = self.navigation_page_indices();
        let height = if cfg!(target_os = "android") {
            48.0
        } else {
            34.0
        };
        ui.set_width(PAGE_MENU_WIDTH);
        ui.spacing_mut().item_spacing.y = 1.0;
        caption(
            ui,
            th,
            &crate::i18n::trs(format!("Seiten ({})", mains.len())),
        );
        // Opened anew: show the current page in the middle of the list.
        let shown_id = egui::Id::unique("kritzel_page_list_shown");
        let pass = ui.ctx().cumulative_pass_nr();
        let fresh = ui
            .ctx()
            .data(|d| d.get_temp::<u64>(shown_id))
            .is_none_or(|last| last + 1 < pass);
        ui.ctx().data_mut(|d| d.insert_temp(shown_id, pass));
        // A fixed height from the first frame: the menu is anchored above the pill, so a list that settles its height
        // a frame later would shift every row under the pointer.
        let stride = height + ui.spacing().item_spacing.y;
        let max_height = (ui.ctx().content_rect().height() * 0.5).clamp(160.0, 420.0);
        let list_height = (mains.len() as f32 * stride).min(max_height);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("page_list")
            .max_height(list_height)
            .min_scrolled_height(list_height);
        if fresh {
            area = area
                .vertical_scroll_offset((current_row as f32 * stride - max_height * 0.4).max(0.0));
        }
        crate::wheel_scroll::vertical_rows(
            ui,
            "page_list",
            area,
            height,
            mains.len(),
            |ui, rows| {
                for row_index in rows {
                    let index = mains[row_index];
                    let page = &self.file.meta.pages[index];
                    let number = crate::i18n::trs(format!("Seite {}", row_index + 1));
                    let title = page.title().unwrap_or(&number);
                    let extra = Extra {
                        on: row_index == current_row,
                        indent: 16.0 * page.navigation_depth().min(6) as f32,
                        ..Default::default()
                    };
                    let icon = if page.endless == Some(true) {
                        "r_endless"
                    } else {
                        "a_description"
                    };
                    if ui
                        .push_id(&page.id, |ui| row(ui, th, icons, icon, title, extra))
                        .inner
                        .clicked()
                    {
                        chosen = Some(PageListChoice::Open(index));
                    }
                }
            },
        );
        ui.separator();
        let here = self.page;
        if let Some(kind) =
            self.page_kind_submenu(ui, th, icons, ("r_plus", "Seite hinzufügen", None), here)
        {
            chosen = Some(PageListChoice::Add(PagePlace::After, kind));
        }
        if self.navigation_pages
            && let Some(kind) = self.page_kind_submenu(
                ui,
                th,
                icons,
                ("r_addpage", "Unterseite hinzufügen", None),
                here,
            )
        {
            chosen = Some(PageListChoice::Add(PagePlace::Sub, kind));
        }
        if self.has_page_navigation()
            && row(
                ui,
                th,
                icons,
                "r_grid",
                crate::i18n::t("Seitenübersicht"),
                Extra::default(),
            )
            .clicked()
        {
            chosen = Some(PageListChoice::Overview);
        }
        chosen
    }

    /// Carries out a choice of the page list.
    pub(crate) fn run_page_list_choice(&mut self, choice: PageListChoice) {
        match choice {
            PageListChoice::Open(index) => {
                if index != self.page {
                    self.split.active = false;
                    self.save_or_toast_in_background();
                    self.go_aligned(index, scroll::Align::Top);
                }
            }
            PageListChoice::Add(place, kind) => {
                self.add_page_at(self.page, place, kind);
            }
            PageListChoice::Overview => self.media.overview = true,
        }
    }

    /// The page list as a menu below or above `anchor` (the "1 / 4" pill, the ribbon button).
    pub(crate) fn page_list_popup(
        &mut self,
        anchor: &egui::Response,
        th: &Theme,
        icons: &mut Icons,
        align: egui::RectAlign,
    ) {
        let mut choice = None;
        egui::Popup::menu(anchor)
            .app_menu()
            .align(align)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                choice = self.page_list_items(ui, th, icons);
                if choice.is_some() {
                    ui.close();
                }
            });
        if let Some(choice) = choice {
            self.run_page_list_choice(choice);
        }
    }
}
