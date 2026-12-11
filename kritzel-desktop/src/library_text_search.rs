//! Text search across all notebooks as in the legacy Android app: typed text, comments and PDF text (handwriting
//! recognition needs a recognizer and comes later). The rules live in the core (`kritzel_core::search`); here the
//! notebooks run one after another in a background thread so the library stays usable.

use super::*;
use kritzel_core::search::{BookText, LibrarySearch, TextKind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

/// How long the input must stay idle before searching (seconds).
const QUIET: f64 = 0.4;

/// Hits per notebook: path, title, folder and matches (page, kind, text).
type TextHitDoc = (PathBuf, String, String, Vec<(usize, TextKind, String)>);

pub(super) struct TextSearch {
    /// Query currently being searched or last searched.
    query: String,
    /// Last input and its time; searching starts only after `QUIET`.
    typed: String,
    typed_at: f64,
    cancel: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<LibrarySearch>>,
    result: Option<LibrarySearch>,
}

impl Default for TextSearch {
    fn default() -> Self {
        Self {
            query: String::new(),
            typed: String::new(),
            typed_at: 0.0,
            cancel: Arc::new(AtomicBool::new(false)),
            rx: None,
            result: None,
        }
    }
}

impl Library {
    /// Watch the query, start a search when idle, take over finished results.
    pub(super) fn drive_text_search(&mut self, ctx: &egui::Context, raw: &str) {
        let now = ctx.input(|i| i.time);
        let state = self.text_search.get_or_insert_with(TextSearch::default);
        if state.typed != raw {
            state.typed = raw.to_owned();
            state.typed_at = now;
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(QUIET + 0.05));
        }
        if let Some(rx) = &state.rx
            && let Ok(result) = rx.try_recv()
        {
            state.result = Some(result);
            state.rx = None;
        }
        let wanted = raw.trim().chars().count() >= 2;
        if !wanted {
            state.cancel.store(true, Ordering::Relaxed);
            state.query.clear();
            state.result = None;
            state.rx = None;
            return;
        }
        if state.query != state.typed && now - state.typed_at >= QUIET {
            state.cancel.store(true, Ordering::Relaxed);
            let cancel = Arc::new(AtomicBool::new(false));
            state.cancel = cancel.clone();
            state.query = state.typed.clone();
            state.result = None;
            let (tx, rx) = mpsc::channel();
            state.rx = Some(rx);
            let docs: Vec<(String, PathBuf)> = self
                .entries
                .iter()
                .map(|e| (e.meta.id.clone(), e.path.clone()))
                .collect();
            let query = state.query.clone();
            let ctx = ctx.clone();
            crate::host::spawn_job(move || {
                let _ = tx.send(run(&docs, &query, &cancel));
                ctx.request_repaint();
            });
        }
    }

    /// Hits in the text below the title hits: notebook, folder and the first matches. Tapping opens the notebook.
    pub(super) fn text_results(&mut self, ui: &mut Ui, th: &Theme) -> Option<Action> {
        let state = self.text_search.as_ref()?;
        let running = state.rx.is_some() || state.query != state.typed;
        let mut act = None;
        header(ui, th, "Im Text gefunden", 12.0);
        let note = |ui: &mut Ui, text: &str| {
            let r = ui.allocate_space(vec2(ui.available_width(), 26.0)).1;
            ui.painter().text(
                pos2(r.left() + PAD, r.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tx(text),
                font(14.0, W::Regular),
                th.muted,
            );
        };
        let Some(result) = state.result.as_ref() else {
            note(ui, if running { "Suche läuft …" } else { "" });
            return None;
        };
        let docs: Vec<TextHitDoc> = result
            .docs
            .iter()
            .filter_map(|hit| {
                let entry = self.entries.iter().find(|e| e.meta.id == hit.doc_id)?;
                Some((
                    entry.path.clone(),
                    entry.meta.title.clone(),
                    entry.meta.folder.clone(),
                    hit.hits
                        .iter()
                        .take(3)
                        .map(|h| (h.page_number, h.kind, h.excerpt.clone()))
                        .collect(),
                ))
            })
            .collect();
        if docs.is_empty() {
            note(
                ui,
                if running {
                    "Suche läuft …"
                } else {
                    "Keine Treffer im Text."
                },
            );
        }
        let notes = [
            result.unreadable_docs > 0,
            result.unreadable_pdf_pages > 0,
            result.stopped_for_memory,
        ];
        for (path, title, folder, hits) in docs.into_iter().take(60) {
            let height = 40.0 + hits.len() as f32 * 20.0 + 8.0;
            let (r, resp) = ui.allocate_exact_size(
                vec2(ui.available_width() - 2.0 * PAD, height),
                Sense::click(),
            );
            let r = r.translate(vec2(PAD, 0.0));
            let p = ui.painter();
            p.rect_filled(
                r,
                CornerRadius::same(14),
                if resp.hovered() {
                    th.surface2
                } else {
                    th.surface
                },
            );
            p.text(
                pos2(r.left() + 14.0, r.top() + 20.0),
                Align2::LEFT_CENTER,
                &title,
                font(16.0, W::Semi),
                th.ink,
            );
            if !folder.is_empty() {
                p.text(
                    pos2(r.right() - 14.0, r.top() + 20.0),
                    Align2::RIGHT_CENTER,
                    &folder,
                    font(12.5, W::Regular),
                    th.muted,
                );
            }
            for (i, (page, kind, excerpt)) in hits.iter().enumerate() {
                let label = match kind {
                    TextKind::Note => "Notiz",
                    TextKind::Comment => "Kommentar",
                    TextKind::Pdf => "PDF",
                };
                let line = if crate::markdown::is_markdown(&path) {
                    excerpt.clone()
                } else {
                    crate::i18n::trs(format!("Seite {page} · {label}: {excerpt}"))
                };
                p.text(
                    pos2(r.left() + 14.0, r.top() + 44.0 + i as f32 * 20.0),
                    Align2::LEFT_CENTER,
                    line,
                    font(13.0, W::Regular),
                    th.muted,
                );
            }
            ui.add_space(8.0);
            if resp.clicked() {
                act = Some(Action::Open(path));
            }
        }
        if notes[0] || notes[1] || notes[2] {
            let mut parts = Vec::new();
            if notes[0] {
                parts.push("einige Hefte nicht lesbar");
            }
            if notes[1] {
                parts.push("einige PDF-Seiten ohne Text");
            }
            if notes[2] {
                parts.push("Suche wegen knappem Speicher angehalten");
            }
            note(ui, &parts.join(" · "));
        }
        act
    }
}

/// Search all notebooks one after another; PDF sources next to the archive (`<heft>.src/`) are included.
fn run(docs: &[(String, PathBuf)], query: &str, cancel: &AtomicBool) -> LibrarySearch {
    let paths: HashMap<&str, &PathBuf> =
        docs.iter().map(|(id, path)| (id.as_str(), path)).collect();
    kritzel_core::search::search_library(
        docs.iter().map(|(id, _)| id.as_str()),
        query,
        |id| {
            let path = paths.get(id)?;
            if kritzel_core::markdown_files::is_note(id) {
                let bytes = std::fs::read(path).ok()?;
                return Some(BookText::plain(
                    String::from_utf8_lossy(&bytes).into_owned(),
                ));
            }
            let mut file = kritzel_core::storage::read_archive(path).ok()?;
            let sources: Vec<String> = file
                .meta
                .pages
                .iter()
                .filter_map(|p| {
                    p.extra
                        .get("src")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                })
                .collect();
            for source in sources {
                let entry = format!("sources/{source}.pdf");
                if file.entry(&entry).is_none()
                    && let Ok(bytes) =
                        std::fs::read(path.with_extension("src").join(format!("{source}.pdf")))
                {
                    file.set_entry(&entry, bytes);
                }
            }
            Some(BookText::with_pdf(&file))
        },
        || false,
        || cancel.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_typed_text_in_notebooks_and_skips_the_others() {
        let dir = std::env::temp_dir().join(format!("kritzel-textsearch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut docs = Vec::new();
        for (id, text) in [("a", "Der Dreisatz im Alltag"), ("b", "Etwas ganz anderes")] {
            let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}]
            }))
            .unwrap();
            let mut file = kritzel_core::archive::KritzelFile::new(meta);
            let page: kritzel_core::model::Page = serde_json::from_value(serde_json::json!({
                "elements": [{"t": "x", "id": "t1", "text": text, "x": 10, "y": 10, "size": 14, "c": 0}]
            }))
            .unwrap();
            file.pages.insert("p1".into(), page);
            let path = dir.join(format!("{id}.kritzel"));
            kritzel_core::storage::save_archive(&file, &path).unwrap();
            docs.push((id.to_owned(), path));
        }
        let result = run(&docs, "dreisatz", &AtomicBool::new(false));
        assert_eq!(result.docs.len(), 1);
        assert_eq!(result.docs[0].doc_id, "a");
        assert_eq!(result.docs[0].hits[0].page_number, 1);
        let none = run(&docs, "x", &AtomicBool::new(false));
        assert!(
            none.docs.is_empty(),
            "unter zwei Zeichen wird nichts gesucht"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
