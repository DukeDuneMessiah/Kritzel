//! Picker for the right half: Kritzel notebooks of the storage location or the files of the subject folder, like a
//! file explorer. A PDF from the subject folder opens directly, without a copy; on request it is taken over as a
//! notebook.
use super::*;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{FontId, Galley};
use kritzel_core::file_browser::{self as fb, EntryKind as Kind};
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

    fn go(&mut self, dir: PathBuf) {
        self.dir = Some(dir);
        self.listed = None;
        self.filter.clear();
    }

    /// Reads the current folder once per change; selection, names and order are handled by the core.
    fn list(&mut self) {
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
            }
            Err(error) => self.error = Some(format!("Ordner nicht lesbar: {error}")),
        }
        #[cfg(target_arch = "wasm32")]
        {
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
            labels.push(crate::i18n::trs(format!("Ordner „{}“", self.label)));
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
            self.files_ui(ui, body, th, icons, busy, &mut pick);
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
                    let mut detail =
                        crate::i18n::plural(doc.meta.pages.len() as u64, "{} Seite", "{} Seiten");
                    if !doc.meta.folder.is_empty() {
                        detail.push_str(&format!(" · {}", doc.meta.folder));
                    }
                    if doc.meta.modified > 0 {
                        detail.push_str(&format!(
                            " · {}",
                            kritzel_core::locale::date(doc.meta.modified)
                        ));
                    }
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

    fn files_ui(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        th: &Theme,
        icons: &mut Icons,
        busy: bool,
        pick: &mut Option<Pick>,
    ) {
        self.list();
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
