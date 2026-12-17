//! Search in typed notes, comments and (with the PDF feature) embedded sources.
use crate::{Element, KritzelFile};
use serde::Serialize;
#[cfg(feature = "pdf")]
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TextKind {
    Note,
    Comment,
    Pdf,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub page_id: String,
    pub page_number: usize,
    pub kind: TextKind,
    pub excerpt: String,
    /// The text box or comment that holds the hit (`None` for PDF text): the search marks it on the page and steps
    /// to it (user wish 2026-12-01).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    pub unreadable_pdf_pages: usize,
}

struct PageText {
    id: String,
    text: Vec<(TextKind, Option<String>, String)>,
}

#[cfg(feature = "pdf")]
struct PdfTarget {
    notebook_page: usize,
    pdf_page: usize,
    element: Option<String>,
}

#[cfg(feature = "pdf")]
struct PdfSource {
    bytes: Option<Arc<Vec<u8>>>,
    targets: Vec<PdfTarget>,
}

/// Unique PDF source IDs referenced by page backgrounds or inserted PDF page images in `file`.
pub fn pdf_source_names(file: &KritzelFile) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for page in &file.meta.pages {
        if let Some(source) = page.extra.get("src").and_then(|value| value.as_str()) {
            names.insert(source.to_owned());
        }
        if let Some(content) = file.pages.get(&page.id) {
            for element in &content.elements {
                if let Some((source, _)) = crate::assets::pdf_image_source(element) {
                    names.insert(source);
                }
            }
        }
    }
    names.into_iter().collect()
}

/// Small search job without ink points and without a copy of the other attachments.
pub struct BookText {
    pages: Vec<PageText>,
    #[cfg(feature = "pdf")]
    sources: Vec<PdfSource>,
}

impl BookText {
    #[cfg(feature = "pdf")]
    pub fn with_pdf(file: &KritzelFile) -> Self {
        Self {
            sources: pdf_sources(file),
            ..Self::notes(file)
        }
    }

    /// A text without pages (Markdown note).
    pub fn plain(text: String) -> Self {
        Self {
            pages: vec![PageText {
                id: String::new(),
                text: vec![(TextKind::Note, None, text)],
            }],
            #[cfg(feature = "pdf")]
            sources: Vec::new(),
        }
    }

    pub fn notes(file: &KritzelFile) -> Self {
        let pages =
            file.meta
                .pages
                .iter()
                .map(|page| {
                    let text =
                        file.pages
                            .get(&page.id)
                            .into_iter()
                            .flat_map(|page| &page.elements)
                            .filter_map(|element| match element {
                                Element::Text(text) => {
                                    Some((TextKind::Note, Some(text.id.clone()), text.text.clone()))
                                }
                                Element::Comment(comment) => comment.text.clone().map(|text| {
                                    (TextKind::Comment, Some(comment.id.clone()), text)
                                }),
                                Element::Image(image) => crate::clip_text::decode(image)
                                    .map(|clip| (TextKind::Pdf, Some(image.id.clone()), clip.text)),
                                _ => None,
                            })
                            .collect();
                    PageText {
                        id: page.id.clone(),
                        text,
                    }
                })
                .collect();
        Self {
            pages,
            #[cfg(feature = "pdf")]
            sources: Vec::new(),
        }
    }

    pub fn search(&self, raw: &str, cancelled: impl Fn() -> bool) -> SearchResult {
        let query = normalize_query(raw);
        let mut result = SearchResult::default();
        if query.is_empty() {
            return result;
        }
        for (index, page) in self.pages.iter().enumerate() {
            if cancelled() {
                return result;
            }
            for (kind, element, text) in &page.text {
                self.add_match(&mut result, index, *kind, element.clone(), text, &query);
            }
        }
        #[cfg(feature = "pdf")]
        for source in &self.sources {
            if cancelled() {
                return result;
            }
            let Some(bytes) = &source.bytes else {
                result.unreadable_pdf_pages += source.targets.len();
                continue;
            };
            let pairs: Vec<(usize, usize)> = source
                .targets
                .iter()
                .enumerate()
                .map(|(target_index, target)| (target_index, target.pdf_page))
                .collect();
            let search =
                crate::pdf::visit_page_texts(bytes.clone(), &pairs, |target_index, text| {
                    let target = &source.targets[target_index];
                    match text {
                        Ok(text) => self.add_match(
                            &mut result,
                            target.notebook_page,
                            TextKind::Pdf,
                            target.element.clone(),
                            &text,
                            &query,
                        ),
                        Err(_) => result.unreadable_pdf_pages += 1,
                    }
                    !cancelled()
                });
            if search.is_err() {
                result.unreadable_pdf_pages += source.targets.len();
            }
        }
        result.hits.sort_by_key(|hit| (hit.page_number, hit.kind));
        result
    }

    fn add_match(
        &self,
        result: &mut SearchResult,
        index: usize,
        kind: TextKind,
        element: Option<String>,
        text: &str,
        query: &str,
    ) {
        if let Some(excerpt) = excerpt(text, query) {
            result.hits.push(Hit {
                page_id: self.pages[index].id.clone(),
                page_number: index + 1,
                kind,
                excerpt,
                element,
            });
        }
    }
}

/// Hits of one notebook in a search across the whole library.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryHit {
    pub doc_id: String,
    pub hits: Vec<Hit>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySearch {
    pub docs: Vec<LibraryHit>,
    /// Notebooks that could not be loaded.
    pub unreadable_docs: usize,
    pub unreadable_pdf_pages: usize,
    /// The search stopped when memory ran low (legacy Android `MemoryGuard`) and only shows the hits so far.
    pub stopped_for_memory: bool,
    /// The search was cancelled.
    pub cancelled: bool,
}

/// Search across several notebooks like the legacy Android `PdfSearch.searchPages` in the library: queries shorter than
/// two characters search nothing. Each notebook is loaded individually and freed afterwards (`load` returns the search
/// job, `None` = not loadable). Before each notebook `memory_tight` is asked; if memory is low, the search stops with
/// the hits so far. `cancelled` aborts at any time.
pub fn search_library<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    raw: &str,
    mut load: impl FnMut(&str) -> Option<BookText>,
    memory_tight: impl Fn() -> bool,
    cancelled: impl Fn() -> bool,
) -> LibrarySearch {
    let mut out = LibrarySearch::default();
    if raw.trim().chars().count() < 2 {
        return out;
    }
    for id in ids {
        if cancelled() {
            out.cancelled = true;
            return out;
        }
        if memory_tight() {
            out.stopped_for_memory = true;
            return out;
        }
        let Some(book) = load(id) else {
            out.unreadable_docs += 1;
            continue;
        };
        let result = book.search(raw, &cancelled);
        out.unreadable_pdf_pages += result.unreadable_pdf_pages;
        if cancelled() {
            out.cancelled = true;
            return out;
        }
        if !result.hits.is_empty() {
            out.docs.push(LibraryHit {
                doc_id: id.to_string(),
                hits: result.hits,
            });
        }
    }
    out
}

#[cfg(feature = "pdf")]
fn pdf_sources(file: &KritzelFile) -> Vec<PdfSource> {
    let mut sources: BTreeMap<String, Vec<PdfTarget>> = BTreeMap::new();
    for (index, page) in file.meta.pages.iter().enumerate() {
        if let Some(source) = page.extra.get("src").and_then(|value| value.as_str()) {
            let pdf_index = page
                .extra
                .get("idx")
                .and_then(|value| value.as_u64())
                .unwrap_or(0);
            let pdf_index = usize::try_from(pdf_index).unwrap_or(usize::MAX);
            sources
                .entry(source.to_owned())
                .or_default()
                .push(PdfTarget {
                    notebook_page: index,
                    pdf_page: pdf_index,
                    element: None,
                });
        }
        if let Some(content) = file.pages.get(&page.id) {
            for element in &content.elements {
                if let Element::Image(image) = element {
                    if let Some((source, pdf_index)) = crate::assets::pdf_image_source(element) {
                        sources.entry(source).or_default().push(PdfTarget {
                            notebook_page: index,
                            pdf_page: pdf_index,
                            element: Some(image.id.clone()),
                        });
                    }
                }
            }
        }
    }
    sources
        .into_iter()
        .map(|(source, targets)| PdfSource {
            bytes: file
                .entry(&format!("sources/{source}.pdf"))
                .map(|bytes| Arc::new(bytes.to_vec())),
            targets,
        })
        .collect()
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn normalize_query(text: &str) -> String {
    normalize(text)
        .chars()
        .flat_map(char::to_lowercase)
        .collect()
}

fn excerpt(text: &str, query: &str) -> Option<String> {
    let display = normalize(text);
    let folded: String = display.chars().flat_map(char::to_lowercase).collect();
    let at = folded.find(query)?;
    let mut folded_byte = 0;
    let mut offsets: Vec<_> = display
        .char_indices()
        .map(|(byte, ch)| {
            let pair = (byte, folded_byte);
            folded_byte += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
            pair
        })
        .collect();
    offsets.push((display.len(), folded.len()));
    let first = offsets.partition_point(|&(_, byte)| byte <= at) - 1;
    let last = offsets.partition_point(|&(_, byte)| byte < at + query.len());
    let start = first.saturating_sub(48);
    let end = (last + 48).min(offsets.len() - 1);
    let prefix = if start == 0 { "" } else { "…" };
    let suffix = if end + 1 == offsets.len() { "" } else { "…" };
    Some(format!(
        "{prefix}{}{suffix}",
        &display[offsets[start].0..offsets[end].0]
    ))
}

#[cfg(test)]
mod library_tests {
    use super::*;
    use crate::model::DocMeta;
    use std::cell::Cell;

    fn book(id: &str, text: &str) -> KritzelFile {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": id, "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.insert(
            "p1".into(),
            serde_json::from_value(serde_json::json!({"elements": [
                {"t": "x", "id": "t1", "text": text, "x": 0, "y": 0, "size": 12, "c": 0}
            ]}))
            .unwrap(),
        );
        file
    }

    fn load<'a>(books: &'a [KritzelFile]) -> impl FnMut(&str) -> Option<BookText> + 'a {
        move |id| books.iter().find(|b| b.meta.id == id).map(BookText::notes)
    }

    #[test]
    fn library_search_collects_hits_per_notebook() {
        let books = [
            book("a", "Der Hebel wirkt"),
            book("b", "Nichts hier"),
            book("c", "Hebel und Last"),
        ];
        let r = search_library(
            ["a", "b", "c", "weg"],
            "hebel",
            load(&books),
            || false,
            || false,
        );
        assert_eq!(
            r.docs.iter().map(|d| d.doc_id.as_str()).collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert_eq!(r.unreadable_docs, 1);
        assert!(!r.stopped_for_memory && !r.cancelled);
        assert_eq!(r.docs[0].hits[0].page_number, 1);
        assert!(
            search_library(["a"], " h ", load(&books), || false, || false)
                .docs
                .is_empty()
        );
    }

    #[test]
    fn library_search_stops_on_tight_memory_or_cancel_and_keeps_earlier_hits() {
        let books = [book("a", "Hebel"), book("b", "Hebel"), book("c", "Hebel")];
        let loaded = Cell::new(0);
        let tight = || loaded.get() >= 2;
        let counting = |id: &str| {
            loaded.set(loaded.get() + 1);
            books.iter().find(|b| b.meta.id == id).map(BookText::notes)
        };
        let r = search_library(["a", "b", "c"], "hebel", counting, tight, || false);
        assert_eq!(r.docs.len(), 2);
        assert!(r.stopped_for_memory);
        let seen = Cell::new(0);
        let cancel = || {
            seen.set(seen.get() + 1);
            seen.get() > 3
        };
        let r = search_library(["a", "b", "c"], "hebel", load(&books), || false, cancel);
        assert!(r.cancelled);
        assert!(r.docs.len() < 3);
    }
}
