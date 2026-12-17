//! Picker for the right half: Kritzel notebooks of the storage location or the files of the subject folder, like a
//! file explorer. A PDF from the subject folder opens directly, without a copy; on request it is taken over as a
//! notebook.
use super::*;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{FontId, Galley};
use kritzel_core::file_browser::{self as fb, EntryKind as Kind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ROW: f32 = 52.0;
const GAP: f32 = 4.0;
const MAX_W: f32 = 760.0;
const PDF_RED: Color32 = Color32::from_rgb(0xE5, 0x48, 0x4D);
const FOLDER: Color32 = Color32::from_rgb(0xE8, 0xA9, 0x3B);

#[derive(Default)]
pub(super) struct Picker {
    /// `true`: files of the subject folder, otherwise Kritzel notebooks.
    pub files: bool,
    root: Option<PathBuf>,
    label: String,
    data: Option<PathBuf>,
    dir: Option<PathBuf>,
    listed: Option<PathBuf>,
    items: Vec<fb::Entry>,
    error: Option<String>,
    filter: String,
    /// The home view shows cards (setting `libraryLayout`): the notebooks come in folders like there (user wish
    /// 2026-12-15); otherwise one list of all notebooks.
    pub cards: bool,
    /// Previews in the proportions of the first page instead of all the same size (setting `libraryPreview`).
    pub format: bool,
    /// First pages of the cards, read in the background.
    previews: crate::card_preview::Previews,
    /// Open library folder of the cards ("" = top level).
    pub(super) folder: String,
    /// Folder colors of the library (archive left out), filled in by the app once per list of notebooks.
    colors: Option<HashMap<String, Color32>>,
    /// Folders of the notebooks (with their parents) and how many notebooks lie in each, subfolders included.
    /// Built once per list of notebooks, not every frame.
    tree: Option<Vec<(String, usize)>>,
}

/// Width a card at least gets in the grid (the home view uses 190; the half alongside is narrower).
const CELL_MIN: f32 = 150.0;
const CELL_GAP: f32 = 14.0;
/// Card around its preview: margin above, title and second line below.
const CARD_TEXT_H: f32 = 62.0;

/// Preview height of a card `cell` wide, as in the library: all the same size (a portrait box, the page fitted to its
/// width), or with `format` in the proportions of the first page, limited to 0.45–1.5 of the width.
fn thumb_height(doc: &Entry, cell: f32, format: bool) -> f32 {
    let w = cell - 20.0;
    match doc.meta.pages.first() {
        Some(p)
            if format
                && p.endless != Some(true)
                && p.w.is_finite()
                && p.h.is_finite()
                && p.w > 0.0
                && p.h > 0.0 =>
        {
            (w * (p.h / p.w) as f32).clamp(w * 0.45, w * 1.5)
        }
        _ => w * 1.25,
    }
}

fn parts(folder: &str) -> Vec<&str> {
    folder.split('/').filter(|s| !s.is_empty()).collect()
}

/// Parent folder of a library folder ("" for the top level).
fn parent(folder: &str) -> String {
    let p = parts(folder);
    p[..p.len().saturating_sub(1)].join("/")
}

/// Second line of a notebook: pages, folder, last change.
fn doc_detail(doc: &Entry, with_folder: bool) -> String {
    let mut detail = crate::i18n::plural(doc.meta.pages.len() as u64, "{} Seite", "{} Seiten");
    if with_folder && !doc.meta.folder.is_empty() {
        detail.push_str(&format!(" · {}", doc.meta.folder));
    }
    if doc.meta.modified > 0 {
        detail.push_str(&format!(
            " · {}",
            kritzel_core::locale::date(doc.meta.modified)
        ));
    }
    detail
}

pub(super) enum Pick {
    Notebook(PathBuf),
    Pdf(PathBuf),
    Import(PathBuf),
    Browse,
    Close,
}

/// Single-line label, shortened with "…" when space is short.
fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = TextWrapping {
        max_width: width.max(10.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

impl Picker {
    /// Subject folder (start of the file view), its display name and the Kritzel storage location inside it.
    pub fn places(&mut self, root: Option<PathBuf>, label: String, data: Option<PathBuf>) {
        if self.root != root {
            self.dir.clone_from(&root);
            self.listed = None;
            self.filter.clear();
        }
        self.root = root;
        self.label = label;
        self.data = data;
        if self.root.is_none() {
            self.files = false;
        }
    }

    pub fn has_files(&self) -> bool {
        self.root.is_some()
    }

    /// The list of notebooks changed: folders, counts and titles in the file view are built again.
    pub fn docs_changed(&mut self) {
        self.colors = None;
        self.tree = None;
        self.listed = None;
    }

    /// Opening: the cards start in the folder of the notebook on the left, so its neighbours are one tap away
    /// (user wish 2026-12-15, also for the Ribbon view without a library at hand).
    pub fn start_in(&mut self, folder: &str) {
        folder.clone_into(&mut self.folder);
    }

    /// The cards wait for the library's folder colors.
    pub fn wants_colors(&self) -> bool {
        self.cards && !self.files && self.colors.is_none()
    }

    pub fn set_colors(&mut self, colors: Vec<(String, Color32)>) {
        self.colors = Some(colors.into_iter().collect());
    }

    /// Folders with their notebook counts (subfolders included), from the notebooks' folders and their parents.
    fn tree(&mut self, docs: &[Entry]) -> &[(String, usize)] {
        self.tree.get_or_insert_with(|| {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for doc in docs {
                let p = parts(&doc.meta.folder);
                for depth in 1..=p.len() {
                    *counts.entry(p[..depth].join("/")).or_default() += 1;
                }
            }
            let mut tree: Vec<(String, usize)> = counts.into_iter().collect();
            // Like the library (and the legacy Android app): by UTF-16, not by lowercase.
            tree.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            tree
        })
    }

    fn go(&mut self, dir: PathBuf) {
        self.dir = Some(dir);
        self.listed = None;
        self.filter.clear();
    }

    /// Reads the current folder once per change; selection, names and order are handled by the core. Notebooks
    /// of the library are stored under their ID (`1a1c01eee28.kritzel`): they show their title and pages instead
    /// (user report 2026-12-15).
    fn list(&mut self, docs: &[Entry]) {
        let Some(dir) = self.dir.clone() else { return };
        if self.listed.as_ref() == Some(&dir) {
            return;
        }
        self.listed = Some(dir.clone());
        self.items.clear();
        self.error = None;
        #[cfg(not(target_arch = "wasm32"))]
        match std::fs::read_dir(&dir) {
            Ok(entries) => {
                let raw = entries
                    .flatten()
                    .filter_map(|entry| {
                        let meta = entry.metadata().ok()?;
                        Some(fb::RawEntry {
                            path: entry.path(),
                            is_dir: meta.is_dir(),
                            size: meta.len(),
                            modified: meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_millis() as i64),
                        })
                    })
                    .collect();
                self.items = fb::entries(raw, self.data.as_deref());
                let by_name: HashMap<&std::ffi::OsStr, &Entry> = docs
                    .iter()
                    .filter_map(|doc| Some((doc.path.file_name()?, doc)))
                    .collect();
                for item in &mut self.items {
                    if item.kind == Kind::Notebook
                        && let Some(doc) = item.path.file_name().and_then(|n| by_name.get(n))
                    {
                        item.label.clone_from(&doc.meta.title);
                        item.detail = doc_detail(doc, true);
                    }
                }
                fb::sort(&mut self.items);
            }
            Err(error) => self.error = Some(format!("Ordner nicht lesbar: {error}")),
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = docs;
            self.error = Some("Ordner gibt es im Browser nicht.".into());
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        docs: &[Entry],
        th: &Theme,
        icons: &mut Icons,
        busy: bool,
    ) -> Option<Pick> {
        let mut pick = None;
        ui.painter().rect_filled(rect, 0.0, th.bg);
        let width = rect.width().min(MAX_W) - 32.0;
        let left = rect.center().x - width / 2.0;
        let area = Rect::from_min_max(
            pos2(left, rect.top() + 12.0),
            pos2(left + width, rect.bottom() - 12.0),
        );

        // ---------------- Header
        ui.painter().text(
            pos2(area.left(), area.top() + 14.0),
            Align2::LEFT_CENTER,
            crate::i18n::t("Daneben öffnen"),
            font(19.0, W::Semi),
            th.ink,
        );
        ui.painter().text(
            pos2(area.left(), area.top() + 36.0),
            Align2::LEFT_CENTER,
            crate::i18n::t("Ein Heft oder eine Datei neben diesem Heft"),
            font(12.5, W::Regular),
            th.muted,
        );
        if Editor::icon_btn(
            ui,
            pos2(area.right() - 19.0, area.top() + 22.0),
            "m_close",
            "Schliessen",
            false,
            th,
            icons,
        )
        .clicked()
        {
            pick = Some(Pick::Close);
        }

        // ---------------- Toggle notebooks / folders
        let seg_top = area.top() + 58.0;
        let seg = Rect::from_min_size(pos2(area.left(), seg_top), vec2(width.min(460.0), 38.0));
        ui.painter()
            .rect_filled(seg, CornerRadius::same(19), th.surface2);
        let mut labels = vec![crate::i18n::t("Kritzel-Hefte").to_owned()];
        if self.has_files() {
            // "Dateien", not the folder's name (user wish 2026-12-15: "Ordner „Kritzel“" read like a part of the
            // library); the breadcrumbs show where the view is.
            labels.push(crate::i18n::t("Dateien").to_owned());
        }
        let part = seg.width() / labels.len() as f32;
        for (i, label) in labels.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(seg.left() + part * i as f32, seg.top()),
                vec2(part, seg.height()),
            )
            .shrink(3.0);
            let active = (i == 1) == self.files;
            let resp = ui.interact(r, ui.scope_id().with(("split_seg", i)), Sense::click());
            if active {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(16), th.surface);
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(16),
                    Stroke::new(1.0, th.line2),
                    StrokeKind::Inside,
                );
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(16), th.line);
            }
            let g = one_line(
                ui,
                label,
                font(13.5, if active { W::Semi } else { W::Medium }),
                if active { th.ink } else { th.muted },
                r.width() - 20.0,
            );
            ui.painter().galley(r.center() - g.size() / 2.0, g, th.ink);
            if resp.clicked() {
                self.files = i == 1;
                self.filter.clear();
            }
        }

        let body = Rect::from_min_max(pos2(area.left(), seg.bottom() + 14.0), area.max);
        if self.files {
            self.files_ui(ui, body, docs, th, icons, busy, &mut pick);
        } else {
            self.notebooks_ui(ui, body, docs, th, icons, &mut pick);
        }
        pick
    }

    fn search(&mut self, ui: &mut Ui, r: Rect, hint: &str, th: &Theme, icons: &mut Icons) {
        ui.painter()
            .rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), th.surface);
        ui.painter().rect_stroke(
            r,
            CornerRadius::same((r.height() / 2.0) as u8),
            Stroke::new(1.0, th.line),
            StrokeKind::Inside,
        );
        icons.paint(
            ui.painter(),
            pos2(r.left() + 18.0, r.center().y),
            18.0,
            "m_search",
            th.muted,
        );
        let field = Rect::from_min_max(
            pos2(r.left() + 34.0, r.top() + 4.0),
            pos2(r.right() - 12.0, r.bottom() - 4.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
        child.add_sized(
            field.size(),
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text(crate::i18n::tx(hint))
                .frame(egui::Frame::NONE)
                .align(egui::Align2::LEFT_CENTER),
        );
    }

    /// Row with icon, name and an extra line. Returns the response to clicks.
    #[allow(clippy::too_many_arguments)]
    fn row(
        ui: &mut Ui,
        width: f32,
        icon: &'static str,
        tint: Color32,
        name: &str,
        detail: &str,
        chevron: bool,
        th: &Theme,
        icons: &mut Icons,
    ) -> (Rect, egui::Response) {
        let (r, resp) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(12), th.surface2);
        }
        let badge = Rect::from_center_size(pos2(r.left() + 26.0, r.center().y), vec2(36.0, 36.0));
        ui.painter()
            .rect_filled(badge, CornerRadius::same(10), tint.gamma_multiply(0.16));
        icons.paint(ui.painter(), badge.center(), 22.0, icon, tint);
        let text_w = r.width() - 64.0 - if chevron { 30.0 } else { 0.0 };
        let title = one_line(ui, name, font(14.5, W::Medium), th.ink, text_w);
        ui.painter()
            .galley(pos2(r.left() + 54.0, r.top() + 8.0), title, th.ink);
        let sub = one_line(ui, detail, font(12.0, W::Regular), th.muted, text_w);
        ui.painter()
            .galley(pos2(r.left() + 54.0, r.top() + 29.0), sub, th.muted);
        if chevron {
            icons.paint(
                ui.painter(),
                pos2(r.right() - 18.0, r.center().y),
                18.0,
                "lib_chev",
                th.muted,
            );
        }
        (r, resp)
    }

    fn notebooks_ui(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        docs: &[Entry],
        th: &Theme,
        icons: &mut Icons,
        pick: &mut Option<Pick>,
    ) {
        let search = Rect::from_min_size(body.min, vec2(body.width(), 38.0));
        self.search(ui, search, "Hefte durchsuchen …", th, icons);
        let list = Rect::from_min_max(pos2(body.left(), search.bottom() + 10.0), body.max);
        // Cards like the home view; a search looks through all folders and shows the hits as a list.
        if self.cards && self.filter.trim().is_empty() {
            self.cards_ui(ui, list, docs, th, icons, pick);
            return;
        }
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let shown: Vec<&Entry> = docs
            .iter()
            .filter(|d| {
                fb::matches(&d.meta.title, &self.filter)
                    || fb::matches(&d.meta.folder, &self.filter)
            })
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("split_notebooks")
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                ui.spacing_mut().item_spacing.y = GAP;
                if shown.is_empty() {
                    ui.add_space(24.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::t(if docs.is_empty() {
                            "In dieser Ablage gibt es kein weiteres Heft."
                        } else {
                            "Kein Heft passt zur Suche."
                        }))
                        .color(th.muted),
                    );
                }
                for doc in shown {
                    let detail = doc_detail(doc, true);
                    let tint = crate::notebook_tabs::notebook_color(&doc.meta);
                    let (_, resp) = Self::row(
                        ui,
                        list.width() - 8.0,
                        "lib_doc",
                        tint,
                        &doc.meta.title,
                        &detail,
                        false,
                        th,
                        icons,
                    );
                    if resp.clicked() {
                        *pick = Some(Pick::Notebook(doc.path.clone()));
                    }
                }
            });
    }

    /// Notebooks as in the home view's cards: the folders of the open level as folder tiles (same tiles as the
    /// library), then its notebooks as cards; breadcrumbs lead back up. No page previews: they would have to read
    /// every notebook while the pen writes on the left.
    fn cards_ui(
        &mut self,
        ui: &mut Ui,
        list: Rect,
        docs: &[Entry],
        th: &Theme,
        icons: &mut Icons,
        pick: &mut Option<Pick>,
    ) {
        // A folder without other notebooks (the left notebook alone in it, or moved meanwhile): the nearest parent
        // that has some.
        let level = loop {
            let level = self.folder.clone();
            if level.is_empty() || self.tree(docs).iter().any(|(k, _)| *k == level) {
                break level;
            }
            self.folder = parent(&level);
        };
        let mut list = list;
        if !level.is_empty() {
            let bar = Rect::from_min_size(list.min, vec2(list.width(), 34.0));
            if let Some(target) = self.folder_crumbs(ui, bar, th, icons) {
                self.folder = target;
                return;
            }
            list.min.y = bar.bottom() + 8.0;
        }
        let folders: Vec<(String, usize, Color32)> = {
            let colors = self.colors.clone();
            self.tree(docs)
                .iter()
                .filter(|(k, _)| parent(k) == level)
                // Quick notes have no folder tile in the home view either (user report 2026-12-15).
                .filter(|(k, _)| k != crate::library::QUICK_FOLDER)
                .filter(|(k, _)| colors.as_ref().is_none_or(|c| c.contains_key(k)))
                .map(|(k, n)| {
                    let color = colors
                        .as_ref()
                        .and_then(|c| c.get(k).copied())
                        .unwrap_or(FOLDER);
                    (k.clone(), *n, color)
                })
                .collect()
        };
        let notebooks: Vec<&Entry> = docs.iter().filter(|d| d.meta.folder == level).collect();
        let width = list.width() - 8.0;
        let cols = (((width + CELL_GAP) / (CELL_MIN + CELL_GAP)).floor() as usize).max(1);
        let cell = (width - (cols - 1) as f32 * CELL_GAP) / cols as f32;
        let height = cell / 1.2;
        let format = self.format;
        let previews = &mut self.previews;
        let mut open_folder = None;
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt(("split_cards", level.clone()))
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                ui.spacing_mut().item_spacing.y = CELL_GAP;
                if folders.is_empty() && notebooks.is_empty() {
                    ui.add_space(24.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::t(if docs.is_empty() {
                            "In dieser Ablage gibt es kein weiteres Heft."
                        } else {
                            "In diesem Ordner liegt kein weiteres Heft."
                        }))
                        .color(th.muted),
                    );
                }
                for row in folders.chunks(cols) {
                    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    for (i, (path, n, color)) in row.iter().enumerate() {
                        let tile = Rect::from_min_size(
                            pos2(r.left() + i as f32 * (cell + CELL_GAP), r.top()),
                            vec2(cell, height),
                        );
                        let name = path.rsplit('/').next().unwrap_or(path);
                        let id = format!("split:{path}");
                        let resp = crate::library::folder_tile(
                            ui,
                            tile,
                            name,
                            Some(*n),
                            *color,
                            false,
                            th,
                            &id,
                        );
                        if resp.clicked() {
                            open_folder = Some(path.clone());
                        }
                    }
                }
                for row in notebooks.chunks(cols) {
                    // In document format each card is as tall as its preview, the row as the tallest.
                    let row_h = row
                        .iter()
                        .map(|doc| thumb_height(doc, cell, format))
                        .fold(0.0, f32::max)
                        + CARD_TEXT_H;
                    let (r, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
                    for (i, doc) in row.iter().enumerate() {
                        let card = Rect::from_min_size(
                            pos2(r.left() + i as f32 * (cell + CELL_GAP), r.top()),
                            vec2(cell, thumb_height(doc, cell, format) + CARD_TEXT_H),
                        );
                        if Self::notebook_card(ui, card, doc, th, icons, previews, format).clicked()
                        {
                            *pick = Some(Pick::Notebook(doc.path.clone()));
                        }
                    }
                }
            });
        if let Some(folder) = open_folder {
            self.folder = folder;
        }
    }

    /// Path of the open folder: back arrow, then "Kritzel-Hefte › Fach › Ordner"; returns the folder clicked.
    fn folder_crumbs(
        &self,
        ui: &mut Ui,
        bar: Rect,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<String> {
        let mut target = None;
        if Editor::icon_btn(
            ui,
            pos2(bar.left() + 19.0, bar.center().y),
            "m_back",
            "Übergeordneter Ordner",
            false,
            th,
            icons,
        )
        .clicked()
        {
            target = Some(parent(&self.folder));
        }
        let p = parts(&self.folder);
        let mut crumbs = vec![(crate::i18n::t("Kritzel-Hefte").to_owned(), String::new())];
        for depth in 1..=p.len() {
            crumbs.push((p[depth - 1].to_owned(), p[..depth].join("/")));
        }
        let painter = ui.painter().with_clip_rect(bar.intersect(ui.clip_rect()));
        let mut x = bar.left() + 44.0;
        for (i, (name, path)) in crumbs.iter().enumerate() {
            let last = i + 1 == crumbs.len();
            let g = one_line(
                ui,
                name,
                font(13.5, if last { W::Semi } else { W::Medium }),
                if last { th.ink } else { th.muted },
                160.0,
            );
            let r = Rect::from_min_size(
                pos2(x - 4.0, bar.center().y - 14.0),
                vec2(g.size().x + 8.0, 28.0),
            );
            if !last {
                let resp = ui.interact(r, ui.scope_id().with(("split_crumb", i)), Sense::click());
                if resp.hovered() {
                    painter.rect_filled(r, CornerRadius::same(8), th.surface2);
                }
                if resp.clicked() {
                    target = Some(path.clone());
                }
            }
            painter.galley(
                pos2(x, bar.center().y - g.size().y / 2.0),
                g.clone(),
                th.ink,
            );
            x += g.size().x;
            if !last {
                painter.text(
                    pos2(x + 7.0, bar.center().y),
                    Align2::CENTER_CENTER,
                    "›",
                    font(14.0, W::Medium),
                    th.muted,
                );
                x += 14.0;
            }
        }
        target
    }

    /// A notebook as a card: its first page (read in the background), title, pages and date.
    #[allow(clippy::too_many_arguments)]
    fn notebook_card(
        ui: &mut Ui,
        r: Rect,
        doc: &Entry,
        th: &Theme,
        icons: &mut Icons,
        previews: &mut crate::card_preview::Previews,
        format: bool,
    ) -> egui::Response {
        let resp = ui.interact(
            r,
            ui.scope_id().with(("split_card", &doc.meta.id)),
            Sense::click(),
        );
        if !ui.is_rect_visible(r) {
            return resp;
        }
        let r = if resp.is_pointer_button_down_on() {
            r.shrink2(r.size() * 0.02)
        } else {
            r
        };
        let p = ui.painter();
        p.rect(
            r,
            CornerRadius::same(18),
            if resp.hovered() {
                th.surface2
            } else {
                th.surface
            },
            Stroke::new(0.5, th.line),
            StrokeKind::Inside,
        );
        let cover = Rect::from_min_max(
            r.min + vec2(10.0, 10.0),
            pos2(r.right() - 10.0, r.bottom() - 52.0),
        );
        // The first page as in the home view; until it is read (and for files only in the cloud, which are not
        // read at all) the notebook's color with its icon.
        let shown = !doc.placeholder && previews.paint(ui, &doc.meta, &doc.path, cover, format);
        if !shown {
            let tint = crate::notebook_tabs::notebook_color(&doc.meta);
            p.rect_filled(cover, CornerRadius::same(12), tint.gamma_multiply(0.18));
            icons.paint(p, cover.center(), 34.0, "lib_doc", tint);
        }
        let text_w = r.width() - 24.0;
        let title = one_line(ui, &doc.meta.title, font(14.0, W::Semi), th.ink, text_w);
        p.galley(pos2(r.left() + 12.0, cover.bottom() + 8.0), title, th.ink);
        let sub = one_line(
            ui,
            &doc_detail(doc, false),
            font(11.5, W::Regular),
            th.muted,
            text_w,
        );
        p.galley(pos2(r.left() + 12.0, cover.bottom() + 27.0), sub, th.muted);
        resp
    }

    #[allow(clippy::too_many_arguments)]
    fn files_ui(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        docs: &[Entry],
        th: &Theme,
        icons: &mut Icons,
        busy: bool,
        pick: &mut Option<Pick>,
    ) {
        self.list(docs);
        let Some(dir) = self.dir.clone() else { return };
        // ---------------- Path: back, breadcrumbs, other location
        let bar = Rect::from_min_size(body.min, vec2(body.width(), 38.0));
        let parent = dir.parent().map(Path::to_path_buf);
        if Editor::icon_btn(
            ui,
            pos2(bar.left() + 19.0, bar.center().y),
            "m_back",
            "Übergeordneter Ordner",
            parent.is_none(),
            th,
            icons,
        )
        .clicked()
            && let Some(parent) = parent
        {
            self.go(parent);
            return;
        }
        let browse_w = 128.0;
        let browse = Rect::from_min_size(
            pos2(bar.right() - browse_w, bar.top() + 3.0),
            vec2(browse_w, 32.0),
        );
        let browse_resp = ui
            .interact(browse, ui.scope_id().with("split_browse"), Sense::click())
            .on_hover_text(crate::i18n::t(
                "PDF über die Dateiauswahl des Systems wählen",
            ));
        ui.painter().rect(
            browse,
            CornerRadius::same(16),
            if browse_resp.hovered() {
                th.surface2
            } else {
                th.surface
            },
            Stroke::new(1.0, th.line2),
            StrokeKind::Inside,
        );
        ui.painter().text(
            browse.center(),
            Align2::CENTER_CENTER,
            crate::i18n::t("Anderer Ort …"),
            font(13.0, W::Medium),
            if busy { th.muted } else { th.ink },
        );
        if browse_resp.clicked() && !busy {
            *pick = Some(Pick::Browse);
        }
        let crumbs = fb::crumbs(self.root.as_deref(), &self.label, &dir);
        let mut x = bar.left() + 44.0;
        let limit = browse.left() - 12.0;
        // Start from the back so that the current folder is always visible.
        let mut shown = Vec::new();
        let mut used = 0.0;
        for (i, (name, _)) in crumbs.iter().enumerate().rev() {
            let last = i + 1 == crumbs.len();
            let g = one_line(
                ui,
                name,
                font(13.5, if last { W::Semi } else { W::Medium }),
                if last { th.ink } else { th.muted },
                160.0,
            );
            let w = g.size().x + 22.0;
            if used + w > limit - x && !shown.is_empty() {
                break;
            }
            used += w;
            shown.push((i, g));
        }
        if shown.len() < crumbs.len() {
            ui.painter().text(
                pos2(x, bar.center().y),
                Align2::LEFT_CENTER,
                "… ›",
                font(13.5, W::Medium),
                th.muted,
            );
            x += 26.0;
        }
        for (i, g) in shown.into_iter().rev() {
            let r =
                Rect::from_min_size(pos2(x - 4.0, bar.top() + 5.0), vec2(g.size().x + 8.0, 28.0));
            let resp = ui.interact(r, ui.scope_id().with(("crumb", i)), Sense::click());
            if resp.hovered() && i + 1 < crumbs.len() {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(8), th.surface2);
            }
            ui.painter().galley(
                pos2(x, bar.center().y - g.size().y / 2.0),
                g.clone(),
                th.ink,
            );
            x += g.size().x;
            if i + 1 < crumbs.len() {
                ui.painter().text(
                    pos2(x + 7.0, bar.center().y),
                    Align2::CENTER_CENTER,
                    "›",
                    font(14.0, W::Medium),
                    th.muted,
                );
                x += 14.0;
                if resp.clicked() {
                    let target = crumbs[i].1.clone();
                    self.go(target);
                    return;
                }
            }
        }

        let search = Rect::from_min_size(
            pos2(body.left(), bar.bottom() + 8.0),
            vec2(body.width(), 38.0),
        );
        self.search(ui, search, "In diesem Ordner suchen …", th, icons);
        let list = Rect::from_min_max(pos2(body.left(), search.bottom() + 10.0), body.max);
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let mut go = None;
        egui::ScrollArea::vertical()
            .id_salt(("split_files", dir.clone()))
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                ui.spacing_mut().item_spacing.y = GAP;
                if let Some(error) = &self.error {
                    ui.add_space(24.0);
                    ui.label(egui::RichText::new(crate::i18n::tx(error)).color(th.err));
                    return;
                }
                let items: Vec<&fb::Entry> = self
                    .items
                    .iter()
                    .filter(|i| fb::matches(&i.label, &self.filter))
                    .collect();
                if items.is_empty() {
                    ui.add_space(24.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::t(if self.items.is_empty() {
                            "Hier liegen keine PDFs, Hefte oder Ordner."
                        } else {
                            "Nichts passt zur Suche."
                        }))
                        .color(th.muted),
                    );
                }
                for item in items {
                    let (icon, tint) = match item.kind {
                        Kind::Folder => ("lib_folder", FOLDER),
                        Kind::Pdf => ("m_file", PDF_RED),
                        Kind::Notebook => ("lib_doc", th.acc),
                    };
                    let (r, resp) = Self::row(
                        ui,
                        list.width() - 8.0,
                        icon,
                        tint,
                        &item.label,
                        &crate::i18n::tr(&item.detail),
                        item.kind == Kind::Folder,
                        th,
                        icons,
                    );
                    let mut import_hit = false;
                    if item.kind == Kind::Pdf && (resp.hovered() || resp.contains_pointer()) {
                        let b = Rect::from_min_size(
                            pos2(r.right() - 156.0, r.center().y - 15.0),
                            vec2(146.0, 30.0),
                        );
                        let br = ui
                            .interact(b, ui.scope_id().with(("import", &item.path)), Sense::click())
                            .on_hover_text(
                                crate::i18n::t("Legt ein eigenständiges Kritzel-Heft mit allen Seiten in der Ablage an."),
                            );
                        ui.painter().rect(
                            b,
                            CornerRadius::same(15),
                            if br.hovered() { th.accc } else { th.surface },
                            Stroke::new(1.0, th.line2),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            b.center(),
                            Align2::CENTER_CENTER,
                            crate::i18n::t("Als Heft übernehmen"),
                            font(12.5, W::Medium),
                            th.ink,
                        );
                        if br.clicked() && !busy {
                            *pick = Some(Pick::Import(item.path.clone()));
                            import_hit = true;
                        }
                    }
                    if resp.clicked() && !import_hit && pick.is_none() {
                        match item.kind {
                            Kind::Folder => go = Some(item.path.clone()),
                            Kind::Pdf if !busy => *pick = Some(Pick::Pdf(item.path.clone())),
                            Kind::Notebook => *pick = Some(Pick::Notebook(item.path.clone())),
                            Kind::Pdf => {}
                        }
                    }
                }
            });
        if let Some(dir) = go {
            self.go(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, title: &str, folder: &str, path: PathBuf) -> Entry {
        Entry {
            path,
            meta: serde_json::from_value(serde_json::json!({
                "id": id, "title": title, "folder": folder,
                "pages": [{"id": "p", "w": 600, "h": 800, "tpl": "BLANK"}]
            }))
            .unwrap(),
            copies: Vec::new(),
            placeholder: false,
        }
    }

    fn docs() -> Vec<Entry> {
        vec![
            doc("a", "Analysis", "Mathe", "/d/a.kritzel".into()),
            doc("b", "Serie 1", "Mathe/Serien", "/d/b.kritzel".into()),
            doc("c", "Serie 2", "Mathe/Serien", "/d/c.kritzel".into()),
            doc("d", "Loose", "", "/d/d.kritzel".into()),
            doc("e", "Old", "Archiv", "/d/e.kritzel".into()),
        ]
    }

    /// Frames of the picker on an 800 × 900 pane: one without input (egui hit-tests against the last frame's
    /// layout), then a click at `at` when given.
    fn frame(
        picker: &mut Picker,
        ctx: &egui::Context,
        docs: &[Entry],
        at: Option<Pos2>,
    ) -> Option<Pick> {
        let mut pick = None;
        let events = |pressed: Option<bool>| {
            at.zip(pressed).map_or_else(Vec::new, |(pos, pressed)| {
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            })
        };
        for pressed in [None, Some(true), Some(false)] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 900.0))),
                    events: events(pressed),
                    ..Default::default()
                },
                |ui| {
                    let rect = ui.max_rect();
                    if let Some(p) =
                        picker.ui(ui, rect, docs, &Theme::LIGHT, &mut Icons::default(), false)
                    {
                        pick = Some(p);
                    }
                },
            );
            out.textures_delta.clear();
        }
        pick
    }

    #[test]
    fn folders_count_their_notebooks_with_subfolders() {
        let mut picker = Picker::default();
        let tree = picker.tree(&docs()).to_vec();
        assert_eq!(
            tree,
            [
                ("Archiv".to_owned(), 1),
                ("Mathe".to_owned(), 3),
                ("Mathe/Serien".to_owned(), 2)
            ]
        );
        assert_eq!(parent("Mathe/Serien"), "Mathe");
        assert_eq!(parent("Mathe"), "");
    }

    /// User wish 2026-12-15: the cards show the real first page, read without blocking the frame.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_cards_read_their_previews_in_the_background() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-split-previews-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("n1.kritzel");
        let meta = serde_json::from_value(serde_json::json!({
            "id": "n1", "title": "Analysis",
            "pages": [{"id": "p", "w": 600, "h": 800, "tpl": "LINED"}]
        }))
        .unwrap();
        crate::host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
        let docs = vec![doc("n1", "Analysis", "", path)];
        let mut picker = Picker {
            cards: true,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        // The frame only asks; a background job reads the first page, a later frame takes it over.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            frame(&mut picker, &ctx, &docs, None);
            let (waiting, ready) = picker.previews.counts();
            if ready == 1 {
                assert_eq!(waiting, 0);
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "preview not read ({waiting} waiting)"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// User wish 2026-12-15: with the home view in cards, the picker shows folders like there and leads into them.
    #[test]
    fn the_cards_lead_through_the_folders_to_a_notebook() {
        let docs = docs();
        let mut picker = Picker {
            cards: true,
            ..Default::default()
        };
        assert!(picker.wants_colors());
        // The archive is not among the library's folder colors: it stays out like in the home view.
        let blue = Color32::from_rgb(0x30, 0x60, 0xE0);
        picker.set_colors(vec![("Mathe".into(), blue), ("Mathe/Serien".into(), blue)]);
        assert!(!picker.wants_colors());
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        frame(&mut picker, &ctx, &docs, None);
        // Pane 800 wide: content 728 wide from x 36, list from y 170; four columns of 169.5 × 141.
        let first = pos2(36.0 + 85.0, 170.0 + 70.0);
        assert!(frame(&mut picker, &ctx, &docs, Some(first)).is_none());
        assert_eq!(
            picker.folder, "Mathe",
            "the first tile is the only visible folder"
        );
        // In "Mathe": the path bar (42), the tile "Serien", then the notebook "Analysis" in the next row.
        let notebook = pos2(36.0 + 85.0, 170.0 + 42.0 + 141.0 + 14.0 + 70.0);
        let pick = frame(&mut picker, &ctx, &docs, Some(notebook));
        assert!(
            matches!(&pick, Some(Pick::Notebook(path)) if path == Path::new("/d/a.kritzel")),
            "the card opens the notebook"
        );
        // The back arrow returns to the top level.
        frame(
            &mut picker,
            &ctx,
            &docs,
            Some(pos2(36.0 + 19.0, 170.0 + 17.0)),
        );
        assert_eq!(picker.folder, "");
        // A folder that disappeared with a new list of notebooks: its nearest parent that still has notebooks.
        picker.folder = "Mathe/Serien".into();
        picker.docs_changed();
        frame(&mut picker, &ctx, &docs[..1], None);
        assert_eq!(picker.folder, "Mathe");
        // Opening from a notebook alone in "Mathe/Serien/Woche 9": its parent with the neighbours.
        picker.docs_changed();
        picker.start_in("Mathe/Serien/Woche 9");
        frame(&mut picker, &ctx, &docs, None);
        assert_eq!(picker.folder, "Mathe/Serien");
        // Nothing left of the path: the top level.
        picker.start_in("Physik/Optik");
        frame(&mut picker, &ctx, &docs, None);
        assert_eq!(picker.folder, "");
    }

    /// Visual check of the cards: `cargo test -p kritzel-desktop --lib picker_cards_snapshot -- --ignored`, images
    /// `target/onenote-qa/daneben-karten-*.png`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn picker_cards_snapshot() {
        use crate::qa_render;
        let (w, h) = (704.0, 760.0);
        for (name, th, folder) in [
            ("daneben-karten-oben", Theme::DARK, ""),
            ("daneben-karten-ordner", Theme::LIGHT, "Mathe"),
        ] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let mut picker = Picker {
                cards: true,
                folder: folder.into(),
                ..Default::default()
            };
            picker.set_colors(vec![
                ("Mathe".into(), Color32::from_rgb(0x3D, 0x7B, 0xF0)),
                ("Mathe/Serien".into(), Color32::from_rgb(0x2E, 0xA0, 0x6B)),
            ]);
            let mut icons = Icons::default();
            let docs = docs();
            let mut output: Option<egui::FullOutput> = None;
            for frame in 0..4 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    let rect = ui.max_rect();
                    picker.ui(ui, rect, &docs, &th, &mut icons, false);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        }
        // Real first pages of example notebooks, the same size and in the page's proportions.
        let _ = crate::render::GPU.set(qa_render::gpu().clone());
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele");
        let docs: Vec<Entry> = [
            (
                "a",
                "PDF-Handschrift",
                "pdf-handschrift/Beispiel PDF-Handschrift.kritzel",
            ),
            (
                "b",
                "Formerkennung",
                "formerkennung/Beispiel Formerkennung.kritzel",
            ),
            (
                "c",
                "Papiervorlagen",
                "papiervorlagen/Beispiel Papiervorlagen.kritzel",
            ),
            (
                "d",
                "Kugelschreiber",
                "echter-kugelschreiber/Beispiel Echter Kugelschreiber.kritzel",
            ),
            (
                "e",
                "Mathe-Formeln",
                "mathe-formeln/Beispiel Mathe-Formen und Formeln.kritzel",
            ),
            (
                "f",
                "Goodnotes",
                "notebook-archive/Beispiel Archivimport.kritzel",
            ),
        ]
        .into_iter()
        .map(|(id, title, file)| {
            let path = examples.join(file);
            let mut entry = doc(id, title, "", path.clone());
            // The page sizes of the real notebook, for the document format.
            if let Ok(file) = crate::host::read_notebook(&path) {
                entry.meta.pages = file.meta.pages;
            }
            entry
        })
        .collect();
        for (name, format) in [
            ("daneben-karten-vorschau", false),
            ("daneben-karten-format", true),
        ] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::DARK.apply(&ctx);
            let mut picker = Picker {
                cards: true,
                format,
                ..Default::default()
            };
            let mut icons = Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            let mut frame = 0;
            let mut settled = 0;
            while settled < 4 && frame < 600 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    let rect = ui.max_rect();
                    picker.ui(ui, rect, &docs, &Theme::DARK, &mut icons, false);
                }));
                frame += 1;
                if picker.previews.counts().0 == 0 {
                    settled += 1;
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        }
    }

    /// User report 2026-12-15: the storage folder listed the notebooks by their ID file names.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_file_view_shows_notebooks_by_their_title() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-split-titles-{}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(dir.join("1a1c01eee28.src")).unwrap();
        std::fs::write(dir.join("1a1c01eee28.kritzel"), b"").unwrap();
        std::fs::write(dir.join("ffff.kritzel"), b"").unwrap();
        let docs = vec![doc(
            "1a1c01eee28",
            "Analysis",
            "Mathe",
            dir.join("1a1c01eee28.kritzel"),
        )];
        let mut picker = Picker::default();
        picker.places(Some(dir.clone()), "Kritzel".into(), Some(dir.clone()));
        picker.list(&docs);
        let shown: Vec<(&str, &str)> = picker
            .items
            .iter()
            .map(|i| (i.label.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(shown.len(), 2, "the .src folder stays hidden: {shown:?}");
        assert_eq!(shown[0].0, "Analysis");
        assert!(shown[0].1.contains("Mathe"), "{shown:?}");
        assert_eq!(
            shown[1].0, "ffff",
            "a file unknown to the library keeps its name"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
