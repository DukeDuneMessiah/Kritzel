//! The change view of the app (desktop, user wish 2026-12-13): a notebook's versions from the Git history, or a
//! conflict copy against its original, shown on the pages instead of the notebook or library.
//!
//! History: ‹ › steps from version to version (newest first; the state not yet in Git leads when it differs), each
//! showing what changed against the version before it. Notebooks show the change marks of `editor_changes.rs`,
//! notes (Markdown and other text) a line comparison. Versions load in a background thread, the shown one stays
//! until the next is there. Conflict: the original with everything the copy adds; a tap leaves something out,
//! "Übernehmen" writes the result into the original and puts the copy into the trash.

use super::*;
use crate::editor::{ChangeMarks, ChangeStep, Editor};
use crate::icons::Icons;
use egui::{Sense, Ui};
use kritzel_core::changes::{self, Line};
use std::sync::mpsc;

/// One version: `rev` is `None` for the state not yet in Git.
#[derive(Clone)]
struct Entry {
    rev: Option<String>,
    time: i64,
    subject: String,
}

enum Content {
    Notebook(Box<KritzelFile>),
    Text(String),
}

struct Loaded {
    entries: Vec<Entry>,
    index: usize,
    newer: Content,
    older: Option<Content>,
}

/// Which version to show once the list is known.
#[derive(Clone)]
pub(super) enum Target {
    Index(usize),
    Rev(String),
}

enum Mode {
    History {
        entries: Vec<Entry>,
        index: usize,
    },
    Conflict {
        original: PathBuf,
        copy_id: String,
        merged: Box<KritzelFile>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Same,
    Added,
    Removed,
}

enum Shown {
    Nothing,
    Notebook(Box<Editor>),
    Text {
        lines: Vec<(LineKind, String)>,
        when: String,
        subject: String,
    },
}

pub(super) struct VersionView {
    path: PathBuf,
    mode: Mode,
    shown: Shown,
    job: Option<mpsc::Receiver<Result<Loaded, String>>>,
    restoring: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    error: Option<String>,
    /// The open editor's state of this notebook: the state not yet in Git, without waiting for its save.
    current: Option<Box<KritzelFile>>,
    /// "Neu von anderen": one comparison (the state after the sync against this device's before it), no stepping.
    incoming: bool,
}

fn is_notebook(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "kritzel")
}

fn content(notebook: bool, bytes: &[u8]) -> Result<Content, String> {
    if notebook {
        KritzelFile::read(bytes)
            .map(|f| Content::Notebook(Box::new(f)))
            .map_err(|e| e.to_string())
    } else {
        Ok(Content::Text(String::from_utf8_lossy(bytes).into_owned()))
    }
}

fn same(a: &Content, b: &Content) -> bool {
    match (a, b) {
        (Content::Notebook(a), Content::Notebook(b)) => changes::diff(a, b).is_empty(),
        (Content::Text(a), Content::Text(b)) => a == b,
        _ => false,
    }
}

fn modified_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(crate::library::now_ms, |d| d.as_millis() as i64)
}

/// Background work: the list of versions (if not known yet) and the shown version with the one before it.
fn load(
    path: &Path,
    entries: Option<Vec<Entry>>,
    target: &Target,
    current: Option<&KritzelFile>,
) -> Result<Loaded, String> {
    let notebook = is_notebook(path);
    let read = |entry: &Entry| -> Result<Content, String> {
        match (&entry.rev, current) {
            (Some(rev), _) => content(notebook, &crate::git_ablage::version_bytes(path, rev)?),
            (None, Some(file)) => Ok(Content::Notebook(Box::new(file.clone()))),
            (None, None) => content(
                notebook,
                &std::fs::read(path).map_err(|e| format!("Datei nicht lesbar: {e}"))?,
            ),
        }
    };
    let entries = match entries {
        Some(entries) => entries,
        None => {
            let mut list: Vec<Entry> = crate::git_ablage::history(path)?
                .into_iter()
                .map(|v| Entry {
                    rev: Some(v.rev),
                    time: v.time,
                    subject: v.subject,
                })
                .collect();
            let now = Entry {
                rev: None,
                time: modified_ms(path),
                subject: "Noch nicht in Git gespeichert".into(),
            };
            let differs = match list.first() {
                None => true,
                Some(first) => !same(&read(&now)?, &read(first)?),
            };
            if differs {
                list.insert(0, now);
            }
            list
        }
    };
    let index = match target {
        Target::Index(i) => (*i).min(entries.len().saturating_sub(1)),
        Target::Rev(rev) => entries
            .iter()
            .position(|e| e.rev.as_deref() == Some(rev.as_str()))
            .unwrap_or(0),
    };
    let entry = entries
        .get(index)
        .ok_or("Noch keine Fassung in Git gespeichert.")?;
    let newer = read(entry)?;
    let older = entries.get(index + 1).map(read).transpose()?;
    Ok(Loaded {
        entries,
        index,
        newer,
        older,
    })
}

impl VersionView {
    fn start(&mut self, ctx: &egui::Context, entries: Option<Vec<Entry>>, target: Target) {
        let (tx, rx) = mpsc::channel();
        let (path, current, repaint) = (self.path.clone(), self.current.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(load(&path, entries, &target, current.as_deref()));
            repaint.request_repaint();
        });
        self.job = Some(rx);
        if let Shown::Notebook(ed) = &mut self.shown
            && let Some(marks) = ed.change_marks_mut()
        {
            marks.loading = true;
        }
    }

    fn when(entry: &Entry, index: usize, count: usize) -> String {
        let label = match entry.rev {
            Some(_) => crate::onedrive_host::local_label(entry.time),
            None => crate::i18n::t("Aktueller Stand").to_string(),
        };
        format!("{label}  ·  {} / {count}", index + 1)
    }

    fn show(&mut self, loaded: Loaded, settings: &kritzel_core::settings::Settings) {
        let entry = &loaded.entries[loaded.index];
        let incoming = self.incoming;
        let when = if incoming {
            crate::i18n::trs(format!(
                "Neu von anderen  ·  {}",
                crate::onedrive_host::local_label(entry.time)
            ))
        } else {
            Self::when(entry, loaded.index, loaded.entries.len())
        };
        let subject = crate::i18n::tx(&entry.subject);
        self.shown = match (loaded.newer, loaded.older) {
            (Content::Notebook(newer), older) => {
                let older = match older {
                    Some(Content::Notebook(older)) => *older,
                    _ => {
                        let mut empty = KritzelFile::new(newer.meta.clone());
                        empty.meta.pages.clear();
                        empty
                    }
                };
                let mut marks = ChangeMarks::new(changes::diff(&older, &newer));
                marks.when = when;
                marks.subject = subject;
                marks.older = !incoming && loaded.index + 1 < loaded.entries.len();
                marks.newer = !incoming && loaded.index > 0;
                marks.primary = (!incoming && entry.rev.is_some()).then_some("Als Kopie holen");
                Shown::Notebook(Box::new(viewer(*newer, marks, settings)))
            }
            (Content::Text(newer), older) => {
                let older = match older {
                    Some(Content::Text(t)) => t,
                    _ => String::new(),
                };
                let lines = changes::line_diff(&older, &newer)
                    .into_iter()
                    .map(|l| match l {
                        Line::Same(t) => (LineKind::Same, t.to_string()),
                        Line::Added(t) => (LineKind::Added, t.to_string()),
                        Line::Removed(t) => (LineKind::Removed, t.to_string()),
                    })
                    .collect();
                Shown::Text {
                    lines,
                    when,
                    subject,
                }
            }
        };
        self.mode = Mode::History {
            entries: loaded.entries,
            index: loaded.index,
        };
    }
}

/// The change view of a conflict copy: the original with everything the copy adds.
fn conflict_view(
    base: &KritzelFile,
    copy: &KritzelFile,
    original: PathBuf,
    copy_id: &str,
    settings: &kritzel_core::settings::Settings,
) -> VersionView {
    let merged = kritzel_core::conflict::merge_copy(base, copy, now_ms());
    let mut marks = ChangeMarks::new(changes::diff(base, &merged.file));
    marks.conflict = true;
    marks.twins = merged.twins.iter().cloned().collect();
    marks.when = crate::i18n::trs(format!("Konflikt in „{}“", base.meta.title));
    marks.primary = Some("Übernehmen");
    marks.secondary = Some("Original behalten");
    let editor = viewer(merged.file.clone(), marks, settings);
    VersionView {
        path: original.clone(),
        mode: Mode::Conflict {
            original,
            copy_id: copy_id.to_string(),
            merged: Box::new(merged.file),
        },
        shown: Shown::Notebook(Box::new(editor)),
        job: None,
        restoring: None,
        error: None,
        current: None,
        incoming: false,
    }
}

/// A read-only editor for the change view, with the reading settings of the app.
fn viewer(
    file: KritzelFile,
    marks: ChangeMarks,
    settings: &kritzel_core::settings::Settings,
) -> Editor {
    let mut ed = Editor::new(file, None);
    ed.one_note_layout = settings.one_note_layout;
    ed.scroll_pages = settings.page_view == "scroll";
    ed.comment_preferences(settings.show_comments, settings.comment_color);
    ed.show_changes(marks);
    ed
}

impl App {
    /// Opens the history of `path` at `target`; `current` is the open editor's state of it.
    pub(super) fn open_versions(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        target: Target,
        current: Option<KritzelFile>,
    ) {
        let mut view = VersionView {
            path,
            mode: Mode::History {
                entries: Vec::new(),
                index: 0,
            },
            shown: Shown::Nothing,
            job: None,
            restoring: None,
            error: None,
            current: current.map(Box::new),
            incoming: false,
        };
        view.start(ctx, None, target);
        self.versions = Some(view);
    }

    /// "Neu von anderen": what the Git syncs brought into `path` since this device's commit `before`, marked on the
    /// pages (or lines). Takes the mark off the file.
    pub(super) fn open_incoming(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some((before, time)) = self.lib.take_git_incoming(&path) else {
            return;
        };
        let entries = vec![
            Entry {
                rev: Some("HEAD".into()),
                time,
                subject: "Verglichen mit deinem Stand vor dem Abgleich".into(),
            },
            Entry {
                rev: Some(before),
                time,
                subject: String::new(),
            },
        ];
        let mut view = VersionView {
            path,
            mode: Mode::History {
                entries: Vec::new(),
                index: 0,
            },
            shown: Shown::Nothing,
            job: None,
            restoring: None,
            error: None,
            current: None,
            incoming: true,
        };
        view.start(ctx, Some(entries), Target::Index(0));
        self.versions = Some(view);
    }

    /// Opens a conflict copy against its original: everything the copy adds is marked on the original's pages.
    pub(super) fn open_conflict_view(&mut self, copy_path: &Path, copy_id: &str) {
        let result = (|| -> Result<VersionView, String> {
            let (_, original) = self
                .lib
                .conflict_original(copy_id)
                .ok_or("Das Heft ist keine Konfliktkopie.")?;
            let original = original.ok_or("Das Original der Konfliktkopie fehlt.")?;
            let copy = self.read_current_notebook(copy_path)?;
            let base = self.read_current_notebook(&original)?;
            Ok(conflict_view(
                &base,
                &copy,
                original,
                copy_id,
                &self.cfg.settings,
            ))
        })();
        match result {
            Ok(view) => self.versions = Some(view),
            Err(error) => self.toast(format!("Vergleich nicht möglich: {error}")),
        }
    }

    /// The conflict result without what was left out, into the original; the copy goes to the trash.
    fn take_conflict(
        &mut self,
        original: &Path,
        copy_id: &str,
        merged: &KritzelFile,
        rejected: &std::collections::HashSet<(String, String)>,
    ) -> Result<String, String> {
        let mut file = merged.clone();
        for (page, id) in rejected {
            if let Some(p) = file.pages.get_mut(page) {
                p.elements.retain(|e| e.id() != Some(id.as_str()));
            }
        }
        host::save_notebook(&file, original)?;
        self.lib.scan();
        self.lib.set_trashed(copy_id, true)?;
        Ok("Übernommen. Die Kopie liegt im Papierkorb.".into())
    }

    /// Draws the change view in place of the notebook or library.
    pub(super) fn versions_ui(&mut self, ui: &mut Ui, th: &Theme, pen: &crate::pen::PenFrame) {
        let Some(mut view) = self.versions.take() else {
            return;
        };
        let ctx = ui.ctx().clone();
        if let Some(rx) = &view.job
            && let Ok(result) = rx.try_recv()
        {
            view.job = None;
            match result {
                Ok(loaded) => {
                    view.error = None;
                    view.show(loaded, &self.cfg.settings);
                }
                Err(error) => {
                    view.error = Some(error);
                    if let Shown::Notebook(ed) = &mut view.shown
                        && let Some(marks) = ed.change_marks_mut()
                    {
                        marks.loading = false;
                    }
                }
            }
        }
        if let Some(rx) = &view.restoring
            && let Ok(result) = rx.try_recv()
        {
            view.restoring = None;
            match result {
                Ok(copy) => {
                    self.lib.scan();
                    let name = copy
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    self.toast(format!("„{name}“ liegt neben dem Heft"));
                }
                Err(error) => self.toast(error),
            }
        }
        if let Some(error) = view.error.take() {
            self.toast(error);
            if matches!(view.shown, Shown::Nothing) {
                return;
            }
        }
        let step = match &mut view.shown {
            Shown::Nothing => {
                let r = ui.max_rect();
                ui.painter().rect_filled(r, CornerRadius::ZERO, th.bg);
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    crate::i18n::t("Verlauf wird gelesen …"),
                    theme::font(15.0, theme::W::Medium),
                    th.muted,
                );
                ui.input(|i| i.key_pressed(egui::Key::Escape))
                    .then_some(ChangeStep::Close)
            }
            Shown::Notebook(ed) => match ed.ui(ui, th, &mut self.icons, pen, &self.pen) {
                Some(EdAction::Changes(step)) => Some(step),
                Some(EdAction::Toast(message)) => {
                    self.toast(message);
                    None
                }
                _ => None,
            },
            Shown::Text {
                lines,
                when,
                subject,
            } => {
                let (older, newer) = match &view.mode {
                    Mode::History { .. } if view.incoming => (false, false),
                    Mode::History { entries, index } => (*index + 1 < entries.len(), *index > 0),
                    Mode::Conflict { .. } => (false, false),
                };
                let busy = view.job.is_some();
                text_view(
                    ui,
                    th,
                    &mut self.icons,
                    lines,
                    when,
                    subject,
                    older && !busy,
                    newer && !busy,
                )
            }
        };
        let rejected = match &view.shown {
            Shown::Notebook(ed) => ed
                .change_marks()
                .map(|m| m.rejected.clone())
                .unwrap_or_default(),
            _ => Default::default(),
        };
        let mut close = false;
        match (step, &view.mode) {
            (Some(ChangeStep::Close), _) => close = true,
            (Some(ChangeStep::Older), Mode::History { entries, index }) => {
                let (entries, target) = (entries.clone(), Target::Index(index + 1));
                view.start(&ctx, Some(entries), target);
            }
            (Some(ChangeStep::Newer), Mode::History { entries, index }) if *index > 0 => {
                let (entries, target) = (entries.clone(), Target::Index(index - 1));
                view.start(&ctx, Some(entries), target);
            }
            (Some(ChangeStep::Primary), Mode::History { entries, index }) => {
                if let Some(Entry {
                    rev: Some(rev),
                    time,
                    subject,
                }) = entries.get(*index).cloned()
                    && view.restoring.is_none()
                {
                    let version = kritzel_core::git_store::Version { rev, time, subject };
                    let (tx, rx) = mpsc::channel();
                    let (path, repaint) = (view.path.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::git_ablage::restore_copy(&path, &version));
                        repaint.request_repaint();
                    });
                    view.restoring = Some(rx);
                }
            }
            (
                Some(ChangeStep::Primary),
                Mode::Conflict {
                    original,
                    copy_id,
                    merged,
                },
            ) => {
                let (original, copy_id, merged) =
                    (original.clone(), copy_id.clone(), merged.clone());
                match self.take_conflict(&original, &copy_id, &merged, &rejected) {
                    Ok(message) => {
                        self.toast(message);
                        close = true;
                    }
                    Err(error) => self.toast(format!("Konflikt nicht geklärt: {error}")),
                }
            }
            (Some(ChangeStep::Secondary), Mode::Conflict { copy_id, .. }) => {
                let copy_id = copy_id.clone();
                self.resolve_conflict(library::ConflictChoice::DropCopy, &view.path, &copy_id);
                close = true;
            }
            _ => {}
        }
        if !close {
            self.versions = Some(view);
        }
    }
}

/// A note's version: a bar on top (‹ when ›, counts, actions) and the lines, new ones green, removed ones red.
#[allow(clippy::too_many_arguments)]
fn text_view(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    lines: &[(LineKind, String)],
    when: &str,
    subject: &str,
    older: bool,
    newer: bool,
) -> Option<ChangeStep> {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, CornerRadius::ZERO, th.bg);
    let bar = Rect::from_min_size(full.min, vec2(full.width(), 60.0));
    ui.painter()
        .rect_filled(bar, CornerRadius::ZERO, th.surface);
    ui.painter()
        .hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, th.line2));
    let mut step = None;
    let mut top = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(vec2(12.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if top
        .add_enabled_ui(older, |ui| {
            crate::widgets::icon_button(ui, th, icons, "r_chevl", false, "Ältere Fassung")
        })
        .inner
        .clicked()
    {
        step = Some(ChangeStep::Older);
    }
    top.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add_space(11.0);
        ui.label(
            egui::RichText::new(when)
                .font(theme::font(14.0, theme::W::Semi))
                .color(th.ink),
        );
        ui.label(
            egui::RichText::new(subject)
                .font(theme::font(12.0, theme::W::Regular))
                .color(th.muted),
        );
    });
    if top
        .add_enabled_ui(newer, |ui| {
            crate::widgets::icon_button(ui, th, icons, "r_chevr", false, "Neuere Fassung")
        })
        .inner
        .clicked()
    {
        step = Some(ChangeStep::Newer);
    }
    let added = lines.iter().filter(|(k, _)| *k == LineKind::Added).count();
    let removed = lines
        .iter()
        .filter(|(k, _)| *k == LineKind::Removed)
        .count();
    for (n, color, label) in [
        (added, Color32::from_rgb(0x1F, 0xA2, 0x5E), "{} Zeilen neu"),
        (
            removed,
            Color32::from_rgb(0xDE, 0x46, 0x3C),
            "{} Zeilen entfernt",
        ),
    ] {
        if n > 0 {
            top.add_space(8.0);
            let (dot, _) = top.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            top.painter().circle_filled(dot.center(), 4.5, color);
            top.label(
                egui::RichText::new(crate::i18n::trs(label.replace("{}", &n.to_string())))
                    .font(theme::font(13.0, theme::W::Medium))
                    .color(th.ink),
            );
        }
    }
    top.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if crate::widgets::icon_button(ui, th, icons, "r_close", false, "Schließen").clicked() {
            step = Some(ChangeStep::Close);
        }
        if subject != crate::i18n::tx("Noch nicht in Git gespeichert")
            && crate::widgets::button(
                ui,
                th,
                icons,
                crate::widgets::Kind::Primary,
                None,
                "Als Kopie holen",
                true,
            )
            .clicked()
        {
            step = Some(ChangeStep::Primary);
        }
    });
    let body = Rect::from_min_max(pos2(full.left(), bar.bottom() + 1.0), full.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink2(vec2(0.0, 8.0))));
    let mono = egui::FontId::monospace(13.5);
    crate::wheel_scroll::vertical(
        &mut child,
        "versions_list",
        egui::ScrollArea::vertical().auto_shrink([false, false]),
        |ui| {
            let width = ui.available_width().min(980.0);
            let left = ui.max_rect().center().x - width / 2.0;
            for (kind, text) in lines {
                let (sign, bg, fg) = match kind {
                    LineKind::Same => (" ", Color32::TRANSPARENT, th.ink),
                    LineKind::Added => (
                        "+",
                        Color32::from_rgba_unmultiplied(0x1F, 0xA2, 0x5E, 38),
                        th.ink,
                    ),
                    LineKind::Removed => (
                        "−",
                        Color32::from_rgba_unmultiplied(0xDE, 0x46, 0x3C, 34),
                        th.muted,
                    ),
                };
                let galley = ui
                    .painter()
                    .layout(text.clone(), mono.clone(), fg, width - 40.0);
                let h = galley.size().y.max(20.0) + 2.0;
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                let r = Rect::from_min_size(pos2(left, row.top()), vec2(width, h));
                ui.painter().rect_filled(r, CornerRadius::same(3), bg);
                ui.painter().text(
                    pos2(r.left() + 12.0, r.top() + 1.0),
                    egui::Align2::LEFT_TOP,
                    sign,
                    mono.clone(),
                    th.muted,
                );
                ui.painter()
                    .galley(pos2(r.left() + 32.0, r.top() + 1.0), galley, fg);
            }
        },
    );
    let keys = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::ArrowLeft),
            i.key_pressed(egui::Key::ArrowRight),
        )
    });
    if keys.0 {
        step = Some(ChangeStep::Close);
    } else if keys.1 && older {
        step = Some(ChangeStep::Older);
    } else if keys.2 && newer {
        step = Some(ChangeStep::Newer);
    }
    step
}

#[cfg(test)]
mod tests {
    use super::*;
    use kritzel_core::model::Element;

    /// A handwritten-looking word: a wavy stroke from `x` over `len` points at the baseline `y`.
    fn word(id: &str, x: f64, y: f64, len: f64) -> Element {
        let mut p = Vec::new();
        let steps = (len / 2.5) as usize;
        for i in 0..=steps {
            let t = i as f64 * 2.5;
            let wave = (t / 4.2).sin() * 7.0 + (t / 11.0).cos() * 2.0;
            p.extend([x + t, y - 8.0 + wave, 0.55]);
        }
        serde_json::from_value(serde_json::json!({
            "t": "s", "id": id, "pen": "BALLPOINT", "c": -14671840, "w": 1.8, "p": p
        }))
        .unwrap()
    }

    fn notebook(title: &str, words: Vec<Element>) -> KritzelFile {
        let mut f = KritzelFile::new(
            serde_json::from_value(serde_json::json!({
                "id": "physik", "title": title, "created": 1, "modified": 2,
                "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "LINED"}]
            }))
            .unwrap(),
        );
        f.pages.insert(
            "p1".into(),
            kritzel_core::model::Page {
                elements: words,
                ..Default::default()
            },
        );
        f
    }

    /// Lines of words: (line, words as (x, length)).
    fn text(lines: &[(usize, &[(f64, f64)])], skip: &[&str]) -> Vec<Element> {
        let mut out = Vec::new();
        for (line, words) in lines {
            for (i, (x, len)) in words.iter().enumerate() {
                let id = format!("w{line}-{i}");
                if !skip.contains(&id.as_str()) {
                    out.push(word(&id, *x, 120.0 + *line as f64 * 34.0, *len));
                }
            }
        }
        out
    }

    const LINES: [(usize, &[(f64, f64)]); 6] = [
        (0, &[(60.0, 70.0), (145.0, 40.0), (200.0, 95.0)]),
        (
            1,
            &[(60.0, 55.0), (130.0, 80.0), (225.0, 45.0), (285.0, 60.0)],
        ),
        (2, &[(60.0, 90.0), (165.0, 50.0)]),
        (3, &[(60.0, 40.0), (115.0, 75.0), (205.0, 65.0)]),
        (4, &[(60.0, 85.0), (160.0, 55.0), (230.0, 70.0)]),
        (5, &[(60.0, 50.0), (125.0, 95.0)]),
    ];

    fn render(app: &mut App, name: &str) {
        use crate::qa_render;
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let pen = crate::pen::PenFrame {
            samples: vec![],
            near: false,
        };
        let mut output = None;
        for frame in 0..8 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1184.0, 820.0, frame), |ui| {
                app.versions_ui(ui, &th, &pen);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1184.0, 820.0, name);
    }

    fn app(name: &str) -> (App, PathBuf) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(name)
            .join(format!("{}", std::process::id()));
        std::fs::create_dir_all(root.join("_data")).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        (App::build(cfg, crate::pen::PenInput::empty(), None), root)
    }

    fn entries() -> Vec<Entry> {
        vec![
            Entry {
                rev: Some("b2".into()),
                time: 1_765_600_000_000,
                subject: "Kritzel: Physik.kritzel".into(),
            },
            Entry {
                rev: Some("a1".into()),
                time: 1_765_500_000_000,
                subject: "Kritzel: Physik.kritzel, Mathe.kritzel".into(),
            },
        ]
    }

    fn history_view(
        root: &Path,
        loaded: Loaded,
        settings: &kritzel_core::settings::Settings,
    ) -> VersionView {
        let mut view = VersionView {
            path: root.join("_data/Physik.kritzel"),
            mode: Mode::History {
                entries: Vec::new(),
                index: 0,
            },
            shown: Shown::Nothing,
            job: None,
            restoring: None,
            error: None,
            current: None,
            incoming: false,
        };
        view.show(loaded, settings);
        view
    }

    /// The newer version: one word gone, one rewritten, a new line and an underline.
    fn versions() -> (KritzelFile, KritzelFile) {
        let older = notebook("Physik", text(&LINES, &[]));
        let mut words = text(&LINES, &["w1-2", "w3-1"]);
        words.push(word("w3-1", 115.0, 120.0 + 3.0 * 34.0 + 3.0, 92.0));
        words.push(word("n1", 60.0, 120.0 + 7.0 * 34.0, 80.0));
        words.push(word("n2", 150.0, 120.0 + 7.0 * 34.0, 60.0));
        words.push(word("n3", 220.0, 120.0 + 7.0 * 34.0, 85.0));
        (older, notebook("Physik", words))
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@localhost",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .env("LC_ALL", "C")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// The history of a note: the state not yet in Git leads, each step compares with the version before it.
    #[test]
    fn the_history_lists_the_state_not_in_git_first_and_loads_each_step() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/versions-git")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        let note = dir.join("Physik.md");
        for (text, message) in [("# Physik\nalt\n", "eins"), ("# Physik\nneu\n", "zwei")] {
            std::fs::write(&note, text).unwrap();
            git(&dir, &["add", "Physik.md"]);
            git(&dir, &["commit", "-q", "-m", message]);
        }
        std::fs::write(&note, "# Physik\nneu\nmehr\n").unwrap();
        let loaded = load(&note, None, &Target::Index(0), None).unwrap();
        let subjects: Vec<&str> = loaded.entries.iter().map(|e| e.subject.as_str()).collect();
        assert_eq!(subjects, ["Noch nicht in Git gespeichert", "zwei", "eins"]);
        assert!(matches!(&loaded.newer, Content::Text(t) if t.ends_with("mehr\n")));
        assert!(matches!(&loaded.older, Some(Content::Text(t)) if t == "# Physik\nneu\n"));
        // The oldest version has nothing before it.
        let rev = loaded.entries[2].rev.clone().unwrap();
        let first = load(&note, Some(loaded.entries.clone()), &Target::Rev(rev), None).unwrap();
        assert_eq!(first.index, 2);
        assert!(first.older.is_none());
        // Without uncommitted changes, the newest commit leads.
        git(&dir, &["commit", "-q", "-am", "drei"]);
        let clean = load(&note, None, &Target::Index(0), None).unwrap();
        assert_eq!(clean.entries[0].subject, "drei");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Neu von anderen": a sync marks the file, "Ansehen" compares the state after the sync with this device's
    /// commit before it, and the mark is gone afterwards.
    #[test]
    fn new_changes_from_others_compare_with_the_state_before_the_sync() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/versions-incoming")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        let note = dir.join("Physik.md");
        std::fs::write(&note, "# Physik\nmeins\n").unwrap();
        git(&dir, &["add", "Physik.md"]);
        git(&dir, &["commit", "-q", "-m", "meins"]);
        let before = String::from_utf8(
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(&dir)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string();
        std::fs::write(&note, "# Physik\nmeins\nvon Anna\n").unwrap();
        git(&dir, &["commit", "-q", "-am", "von anderen"]);
        let (mut app, root) = app("versions-incoming-app");
        app.lib.add_git_incoming(vec![note.clone()], &before, 5);
        // A later sync keeps the earlier commit: everything since the last look stays marked.
        app.lib.add_git_incoming(vec![note.clone()], "later", 9);
        assert!(app.lib.has_git_incoming(&note));
        let ctx = egui::Context::default();
        app.open_incoming(&ctx, note.clone());
        assert!(
            !app.lib.has_git_incoming(&note),
            "looked at: the mark is gone"
        );
        let view = app.versions.as_mut().expect("change view open");
        assert!(view.incoming);
        let loaded = view
            .job
            .take()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap();
        assert!(matches!(&loaded.newer, Content::Text(t) if t.ends_with("von Anna\n")));
        assert!(matches!(&loaded.older, Some(Content::Text(t)) if t == "# Physik\nmeins\n"));
        assert_eq!(loaded.entries[0].time, 9);
        view.show(loaded, &kritzel_core::settings::Settings::default());
        assert!(
            matches!(&view.shown, Shown::Text { lines, .. } if lines.iter().any(|(k, t)| *k == LineKind::Added && t == "von Anna"))
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pictures of "Neu von anderen": the library card and the hint in the open notebook. `cargo test -p
    /// kritzel-desktop --lib incoming_snapshots -- --ignored`, `target/onenote-qa/neu-von-anderen-*.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn incoming_snapshots() {
        use crate::qa_render;
        let (mut app, root) = app("versions-incoming-snapshot");
        let data = root.join("_data");
        let (_, newer) = versions();
        let mut paths = Vec::new();
        for (id, title) in [
            ("physik", "Physik"),
            ("mathe", "Mathe"),
            ("chemie", "Chemie"),
        ] {
            let mut file = newer.clone();
            file.meta.id = id.into();
            file.meta.title = title.into();
            let path = data.join(format!("{title}.kritzel"));
            host::save_notebook(&file, &path).unwrap();
            paths.push(path);
        }
        app.lib.scan();
        app.lib.add_git_incoming(vec![paths[0].clone()], "abc", 1);
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut output = None;
        for frame in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(960.0, 480.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                let _ = app.lib.ui(ui, &th, &mut app.icons, false);
            }));
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            960.0,
            480.0,
            "neu-von-anderen-bibliothek",
        );

        let mut ed = Editor::new(newer, None);
        ed.one_note_layout = true;
        ed.git_incoming = true;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let pen = crate::pen::PenFrame {
            samples: vec![],
            near: false,
        };
        let mut output = None;
        let mut act = None;
        for frame in 0..4 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1024.0, 560.0, frame), |ui| {
                act = ed
                    .ui(ui, &th, &mut app.icons, &pen, &app.pen)
                    .or(act.take());
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 1024.0, 560.0, "neu-von-anderen-heft");
        assert!(act.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_step_in_the_history_marks_new_changed_and_removed_words() {
        let (older, newer) = versions();
        let changes = changes::diff(&older, &newer);
        assert_eq!(changes.count(changes::Kind::Added), 3);
        assert_eq!(changes.count(changes::Kind::Changed), 1);
        assert_eq!(changes.count(changes::Kind::Removed), 1);
    }

    /// Pictures of the change view: `cargo test -p kritzel-desktop --lib versions_snapshots -- --ignored
    /// --test-threads=1`, `target/onenote-qa/verlauf-*.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn versions_snapshots() {
        let (mut app, root) = app("versions-snapshot");
        let settings = app.cfg.settings.clone();
        let (older, newer) = versions();
        let loaded = Loaded {
            entries: entries(),
            index: 0,
            newer: Content::Notebook(Box::new(newer.clone())),
            older: Some(Content::Notebook(Box::new(older.clone()))),
        };
        app.versions = Some(history_view(&root, loaded, &settings));
        render(&mut app, "verlauf-heft");

        // Conflict: the copy wrote a new line and changed one word the original changed too.
        let mut copy = older.clone();
        copy.meta.id = "kopie".into();
        let page = copy.pages.get_mut("p1").unwrap();
        page.elements
            .push(word("k1", 60.0, 120.0 + 6.0 * 34.0, 65.0));
        page.elements
            .push(word("k2", 135.0, 120.0 + 6.0 * 34.0, 90.0));
        let at = page
            .elements
            .iter()
            .position(|e| e.id() == Some("w4-1"))
            .unwrap();
        page.elements[at] = word("w4-1", 160.0, 120.0 + 4.0 * 34.0 + 4.0, 75.0);
        let mut base = older.clone();
        let bp = base.pages.get_mut("p1").unwrap();
        let at = bp
            .elements
            .iter()
            .position(|e| e.id() == Some("w4-1"))
            .unwrap();
        bp.elements[at] = word("w4-1", 160.0, 120.0 + 4.0 * 34.0 - 3.0, 50.0);
        let mut view = conflict_view(
            &base,
            &copy,
            root.join("_data/Physik.kritzel"),
            "kopie",
            &settings,
        );
        if let Shown::Notebook(ed) = &mut view.shown {
            ed.change_marks_mut()
                .unwrap()
                .rejected
                .insert(("p1".into(), "k2".into()));
        }
        app.versions = Some(view);
        render(&mut app, "verlauf-konflikt");

        // A note: lines.
        let loaded = Loaded {
            entries: entries(),
            index: 0,
            newer: Content::Text(
                "# Physik\n\n## Mechanik\n- Kraft ist Masse mal Beschleunigung\n- Impuls bleibt erhalten\n\n## Optik\n- Brechung an Grenzflächen\n- Linsen: Sammel- und Zerstreuungslinsen\n".into(),
            ),
            older: Some(Content::Text(
                "# Physik\n\n## Mechanik\n- Kraft = m · a\n- Impuls bleibt erhalten\n\n## Optik\n- Brechung\n".into(),
            )),
        };
        app.versions = Some(history_view(&root, loaded, &settings));
        render(&mut app, "verlauf-notiz");
        let _ = std::fs::remove_dir_all(&root);
    }
}
