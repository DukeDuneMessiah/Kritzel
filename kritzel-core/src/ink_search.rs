//! Search in recognized handwriting, ported from the legacy Android `InkIndex.kt` (`InkSearchCore`, index rules).
//! Data storage (SQLite on Android, a file on the desktop) is the host's business; `InkIndex` holds the same state in
//! memory and knows the rules for updating, adding further languages and cleaning up.

use crate::ink_grouping::word_rect;
use crate::ink_text::{self, QWord};
use std::collections::{BTreeMap, BTreeSet};

/// A recognized text line with its position on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedLine {
    pub lang: String,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Mittellinie `y = a * x + b`.
    pub a: f32,
    pub b: f32,
    pub lh: f32,
    pub text: String,
}

/// Page in the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Page without recognizable handwriting.
    Empty,
    /// Erkannt.
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRow {
    pub stamp: i64,
    pub fp: String,
    pub state: State,
    pub langs: BTreeSet<String>,
}

/// Rectangle (left, top, right, bottom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

/// Hit: one line of a page with the rectangles of the found words.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub doc: String,
    pub page: String,
    pub rects: Vec<Rect>,
    pub snippet: String,
}

/// One line from the index (for the fast search).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub doc: String,
    pub page: String,
    pub line: IndexedLine,
    pub norm: Vec<char>,
}

impl Row {
    pub fn new(doc: &str, page: &str, line: IndexedLine) -> Row {
        let norm = ink_text::norm(&line.text).chars().collect();
        Row {
            doc: doc.into(),
            page: page.into(),
            line,
            norm,
        }
    }
}

/// Two lines of the same page lie at the same place (same block, different recognition language).
fn same_spot(a: &IndexedLine, b: &IndexedLine) -> bool {
    let tol = a.lh.max(b.lh).max(1.0) * 0.3;
    (a.x0 - b.x0).abs() <= tol
        && (a.x1 - b.x1).abs() <= tol
        && (a.y0 - b.y0).abs() <= tol
        && (a.y1 - b.y1).abs() <= tol
}

/// The new rectangle covers an existing one by more than half (the same word, computed slightly differently).
fn overlaps_mostly(a: &Rect, b: &Rect) -> bool {
    let w = a.r.min(b.r) - a.l.max(b.l);
    let h = a.b.min(b.b) - a.t.max(b.t);
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    let small = ((a.r - a.l) * (a.b - a.t)).min((b.r - b.l) * (b.b - b.t));
    small > 0.0 && w * h > 0.5 * small
}

struct Cand<'a> {
    y: f32,
    row: &'a Row,
    rects: Vec<Rect>,
    snippet: String,
}

/// All search words must occur on the same page. Hits are the lines that contain a search word, per page from top
/// to bottom. `rows` must be sorted by notebook and page (lines of one page consecutive).
pub fn search(rows: &[Row], query: &str, only_doc: Option<&str>) -> Vec<Hit> {
    let words = ink_text::parse_query(query);
    if words.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let mut j = i;
        while j < rows.len() && rows[j].doc == rows[i].doc && rows[j].page == rows[i].page {
            j += 1;
        }
        if only_doc.is_none_or(|d| d == rows[i].doc) {
            page(&rows[i..j], &words, &mut out);
        }
        i = j;
    }
    out
}

fn page(rows: &[Row], words: &[QWord], out: &mut Vec<Hit>) {
    let mut matched = vec![false; words.len()];
    let mut cands: Vec<Cand> = Vec::new();
    for r in rows {
        let toks = ink_text::tokens(&r.norm);
        let mut rects = Vec::new();
        let mut first: Option<usize> = None;
        let n = r.norm.len().max(1) as f32;
        for (wi, w) in words.iter().enumerate() {
            let found = ink_text::find(&r.norm, &toks, w);
            if found.is_empty() {
                continue;
            }
            matched[wi] = true;
            for (start, len) in found {
                first = Some(first.map_or(start, |f| f.min(start)));
                let q = word_rect(
                    r.line.x0,
                    r.line.x1,
                    r.line.a,
                    r.line.b,
                    r.line.lh,
                    start as f32 / n,
                    (start + len) as f32 / n,
                );
                rects.push(Rect {
                    l: q[0],
                    t: q[1],
                    r: q[2],
                    b: q[3],
                });
            }
        }
        if rects.is_empty() {
            continue;
        }
        // The same place stored in several languages: count only once.
        if let Some(twin) = cands.iter_mut().find(|c| same_spot(&c.row.line, &r.line)) {
            for q in rects {
                if !twin.rects.iter().any(|o| overlaps_mostly(o, &q)) {
                    twin.rects.push(q);
                }
            }
            continue;
        }
        let chars: Vec<char> = r.line.text.chars().collect();
        let first = first.unwrap_or(0);
        let a = first.saturating_sub(20).min(chars.len());
        let b = (first + 50).clamp(a, chars.len());
        cands.push(Cand {
            y: r.line.y0,
            row: r,
            rects,
            snippet: chars[a..b].iter().collect(),
        });
    }
    if !cands.is_empty() && matched.iter().all(|m| *m) {
        cands.sort_by(|a, b| a.y.total_cmp(&b.y));
        out.extend(cands.into_iter().map(|c| Hit {
            doc: c.row.doc.clone(),
            page: c.row.page.clone(),
            rects: c.rects,
            snippet: c.snippet,
        }));
    }
}

/// Page without handwriting, for batch entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyPage {
    pub doc: String,
    pub page: String,
    pub stamp: i64,
    pub langs: BTreeSet<String>,
}

/// Local text index in memory. It is not stored in the `.kritzel` files, is not synced and can be discarded and
/// rebuilt at any time.
#[derive(Clone, Debug, Default)]
pub struct InkIndex {
    pages: BTreeMap<(String, String), PageRow>,
    lines: BTreeMap<(String, String), Vec<Row>>,
}

impl InkIndex {
    /// All pages in the index (key "notebook/page").
    pub fn all_pages(&self) -> BTreeMap<String, PageRow> {
        self.pages
            .iter()
            .map(|((d, p), r)| (format!("{d}/{p}"), r.clone()))
            .collect()
    }

    /// The page file has changed but the strokes have not: only update the change marker.
    pub fn set_stamp(&mut self, doc: &str, page: &str, stamp: i64) {
        if let Some(r) = self.pages.get_mut(&(doc.into(), page.into())) {
            r.stamp = stamp;
        }
    }

    /// Enters many pages without handwriting; existing lines of these pages are dropped.
    pub fn put_empty(&mut self, items: &[EmptyPage]) {
        for e in items {
            let key = (e.doc.clone(), e.page.clone());
            self.lines.remove(&key);
            self.pages.insert(
                key,
                PageRow {
                    stamp: e.stamp,
                    fp: String::new(),
                    state: State::Empty,
                    langs: e.langs.clone(),
                },
            );
        }
    }

    /// Writes a page. `replace`: delete old lines (newly recognized); otherwise lines of a further language are added.
    #[allow(clippy::too_many_arguments)]
    pub fn put_page(
        &mut self,
        doc: &str,
        page: &str,
        stamp: i64,
        fp: &str,
        state: State,
        langs: BTreeSet<String>,
        lines: Vec<IndexedLine>,
        replace: bool,
    ) {
        let key = (doc.to_string(), page.to_string());
        let entry = self.lines.entry(key.clone()).or_default();
        if replace {
            entry.clear();
        }
        entry.extend(lines.into_iter().map(|l| Row::new(doc, page, l)));
        self.pages.insert(
            key,
            PageRow {
                stamp,
                fp: fp.into(),
                state,
                langs,
            },
        );
    }

    /// Removes everything that no longer belongs to an existing notebook and an existing page.
    pub fn prune(&mut self, keep: &BTreeMap<String, BTreeSet<String>>) {
        let alive = |(d, p): &(String, String)| keep.get(d).is_some_and(|s| s.contains(p));
        self.pages.retain(|k, _| alive(k));
        self.lines.retain(|k, _| alive(k));
    }

    pub fn clear(&mut self) {
        self.pages.clear();
        self.lines.clear();
    }

    /// All lines, sorted by notebook and page (input for [`search`]).
    pub fn rows(&self) -> Vec<Row> {
        self.lines.values().flatten().cloned().collect()
    }

    /// Searches the recognized handwriting. All search words must occur on the same page.
    pub fn search(&self, query: &str, only_doc: Option<&str>) -> Vec<Hit> {
        search(&self.rows(), query, only_doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(y: f32, text: &str, lang: &str) -> IndexedLine {
        IndexedLine {
            lang: lang.into(),
            x0: 100.0,
            y0: y,
            x1: 400.0,
            y1: y + 20.0,
            a: 0.0,
            b: y + 10.0,
            lh: 20.0,
            text: text.into(),
        }
    }

    fn langs(l: &[&str]) -> BTreeSet<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn index() -> InkIndex {
        let mut i = InkIndex::default();
        i.put_page(
            "d1",
            "p1",
            5,
            "fp1",
            State::Done,
            langs(&["de"]),
            vec![
                line(300.0, "Die Kraft wirkt am Hebel", "de"),
                line(100.0, "Mechanik Uebung 3", "de"),
            ],
            true,
        );
        i.put_page(
            "d1",
            "p2",
            6,
            "fp2",
            State::Done,
            langs(&["de"]),
            vec![line(100.0, "Kraft allein", "de")],
            true,
        );
        i.put_page(
            "d2",
            "p1",
            7,
            "fp3",
            State::Done,
            langs(&["de"]),
            vec![line(50.0, "Hebel und Kraft", "de")],
            true,
        );
        i
    }

    #[test]
    fn all_words_must_appear_on_the_same_page_and_hits_go_top_down() {
        let i = index();
        let hits = i.search("kraft hebel", None);
        let places: Vec<(&str, &str, &str)> = hits
            .iter()
            .map(|h| (h.doc.as_str(), h.page.as_str(), h.snippet.as_str()))
            .collect();
        assert_eq!(
            places,
            [
                ("d1", "p1", "Die Kraft wirkt am Hebel"),
                ("d2", "p1", "Hebel und Kraft")
            ]
        );
        let one = i.search("Kraft", Some("d1"));
        assert_eq!(one.len(), 2);
        assert!(i.search("kraft zwiebel", None).is_empty());
        assert!(i.search("  ", None).is_empty());
        // Umlauts are found: "Übung" is stored as "Uebung".
        assert_eq!(i.search("übung", None).len(), 1);
        // Hits of one page from top to bottom.
        let mut j = InkIndex::default();
        j.put_page(
            "d",
            "p",
            1,
            "",
            State::Done,
            langs(&["de"]),
            vec![
                line(300.0, "Ziel unten", "de"),
                line(10.0, "Ziel oben", "de"),
            ],
            true,
        );
        let ys: Vec<&str> = j
            .search("ziel", None)
            .iter()
            .map(|h| {
                if h.rects[0].t < 100.0 {
                    "oben"
                } else {
                    "unten"
                }
            })
            .collect::<Vec<_>>()
            .into_iter()
            .collect();
        assert_eq!(ys, ["oben", "unten"]);
    }

    #[test]
    fn word_boxes_sit_on_the_line() {
        let i = index();
        let h = &i.search("hebel", Some("d2"))[0];
        assert_eq!(h.rects.len(), 1);
        let r = h.rects[0];
        assert!(r.l >= 100.0 - 4.0 && r.r < 400.0, "{r:?}");
        assert!(
            (r.t - (60.0 - 17.0)).abs() < 0.01 && (r.b - (60.0 + 17.0)).abs() < 0.01,
            "{r:?}"
        );
    }

    #[test]
    fn the_same_spot_in_two_languages_counts_once() {
        let mut i = InkIndex::default();
        i.put_page(
            "d",
            "p",
            1,
            "f",
            State::Done,
            langs(&["de"]),
            vec![line(100.0, "Hebel", "de")],
            true,
        );
        i.put_page(
            "d",
            "p",
            1,
            "f",
            State::Done,
            langs(&["de", "en"]),
            vec![line(101.0, "Hebel", "en")],
            false,
        );
        let hits = i.search("hebel", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].rects.len(),
            1,
            "gleiches Wort, mehr als zur Hälfte überdeckt"
        );
        assert_eq!(i.all_pages()["d/p"].langs, langs(&["de", "en"]));
    }

    #[test]
    fn index_bookkeeping_follows_android() {
        let mut i = index();
        i.set_stamp("d1", "p1", 99);
        assert_eq!(i.all_pages()["d1/p1"].stamp, 99);
        i.set_stamp("nix", "p", 1);
        i.put_empty(&[EmptyPage {
            doc: "d1".into(),
            page: "p2".into(),
            stamp: 8,
            langs: langs(&["de"]),
        }]);
        assert_eq!(i.all_pages()["d1/p2"].state, State::Empty);
        assert!(
            i.search("kraft allein", None).is_empty(),
            "Zeilen der leeren Seite sind weg"
        );
        let keep: BTreeMap<String, BTreeSet<String>> = [("d1".to_string(), langs(&["p1"]))].into();
        i.prune(&keep);
        assert_eq!(i.all_pages().keys().collect::<Vec<_>>(), ["d1/p1"]);
        assert_eq!(i.rows().len(), 2);
        // Newly recognized (replace) replaces the lines.
        i.put_page(
            "d1",
            "p1",
            100,
            "neu",
            State::Done,
            langs(&["de"]),
            vec![line(10.0, "Anderes", "de")],
            true,
        );
        assert_eq!(i.rows().len(), 1);
        i.clear();
        assert!(i.all_pages().is_empty() && i.rows().is_empty());
    }
}
