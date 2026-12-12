//! What changed between two versions of a notebook or a note, for the change view (Git history, conflicts).
//!
//! Notebooks are compared element by element through their stable IDs: an element only the newer version has is
//! new, one only the older version has is gone, one both hold with different content was changed. Nearby marks on
//! a page form a cluster, so stepping through the changes goes word by word instead of stroke by stroke. Notes
//! (Markdown) are compared line by line.

use crate::archive::KritzelFile;
use crate::geom::Bounds;
use crate::model::Element;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Only in the newer version.
    Added,
    /// In both versions with different content.
    Changed,
    /// Only in the older version.
    Removed,
}

/// One changed element.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub page: String,
    pub id: String,
    pub kind: Kind,
    /// Where it is on the page now (for `Removed`: where it was).
    pub bounds: Option<Bounds>,
    /// The older state of a changed or removed element, drawn as a ghost.
    pub before: Option<Element>,
}

/// Nearby marks on one page: one step when going through the changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    pub page: String,
    pub bounds: Bounds,
    /// Indexes into [`Changes::marks`].
    pub marks: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    /// In page order of the newer version, on a page in reading order (top to bottom, left to right).
    pub marks: Vec<Mark>,
    /// Pages only the newer version has.
    pub new_pages: Vec<String>,
    /// Pages only the older version has (their elements are not marked: the page is not there to show them).
    pub removed_pages: Vec<String>,
    /// The title changed (older, newer).
    pub title: Option<(String, String)>,
}

/// Marks closer than this (page units, 1/72 inch) belong to one cluster.
const CLUSTER_GAP: f64 = 36.0;

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
            && self.new_pages.is_empty()
            && self.removed_pages.is_empty()
            && self.title.is_none()
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.marks.iter().filter(|m| m.kind == kind).count()
    }

    /// Marks of one page.
    pub fn on_page<'a>(&'a self, page: &'a str) -> impl Iterator<Item = (usize, &'a Mark)> + 'a {
        self.marks
            .iter()
            .enumerate()
            .filter(move |(_, m)| m.page == page)
    }

    /// Nearby marks grouped per page, in the order of the marks.
    pub fn clusters(&self) -> Vec<Cluster> {
        let mut out: Vec<Cluster> = Vec::new();
        for (i, mark) in self.marks.iter().enumerate() {
            let Some(b) = mark.bounds else { continue };
            let near = out.iter().rposition(|c| {
                c.page == mark.page && c.bounds.expanded(CLUSTER_GAP).intersects(&b)
            });
            match near {
                Some(j) => {
                    let c = &mut out[j];
                    c.bounds = c.bounds.union(b);
                    c.marks.push(i);
                }
                None => out.push(Cluster {
                    page: mark.page.clone(),
                    bounds: b,
                    marks: vec![i],
                }),
            }
        }
        // A grown cluster can now reach an earlier one: join until nothing touches.
        let mut joined = true;
        while joined {
            joined = false;
            'outer: for a in 0..out.len() {
                for b in a + 1..out.len() {
                    if out[a].page == out[b].page
                        && out[a]
                            .bounds
                            .expanded(CLUSTER_GAP)
                            .intersects(&out[b].bounds)
                    {
                        let other = out.remove(b);
                        out[a].bounds = out[a].bounds.union(other.bounds);
                        out[a].marks.extend(other.marks);
                        joined = true;
                        break 'outer;
                    }
                }
            }
        }
        out
    }
}

fn index(elements: &[Element]) -> HashMap<&str, &Element> {
    elements
        .iter()
        .filter_map(|e| e.id().map(|id| (id, e)))
        .collect()
}

/// What changed from `older` to `newer`.
pub fn diff(older: &KritzelFile, newer: &KritzelFile) -> Changes {
    let empty = Vec::new();
    let elements = |f: &'_ KritzelFile, page: &str| -> Vec<Element> {
        f.pages
            .get(page)
            .map_or_else(|| empty.clone(), |p| p.elements.clone())
    };
    let has = |f: &KritzelFile, id: &str| f.meta.pages.iter().any(|p| p.id == id);
    let mut out = Changes::default();
    for page in &newer.meta.pages {
        if !has(older, &page.id) {
            out.new_pages.push(page.id.clone());
        }
        let (old, new) = (elements(older, &page.id), elements(newer, &page.id));
        let (o, n) = (index(&old), index(&new));
        let mut marks = Vec::new();
        for e in &new {
            let Some(id) = e.id() else { continue };
            let kind = match o.get(id) {
                None => Kind::Added,
                Some(before) if *before != e => Kind::Changed,
                Some(_) => continue,
            };
            marks.push(Mark {
                page: page.id.clone(),
                id: id.to_string(),
                kind,
                bounds: crate::selection::bounds(e),
                before: (kind == Kind::Changed).then(|| (*o[id]).clone()),
            });
        }
        for e in &old {
            let Some(id) = e.id() else { continue };
            if !n.contains_key(id) {
                marks.push(Mark {
                    page: page.id.clone(),
                    id: id.to_string(),
                    kind: Kind::Removed,
                    bounds: crate::selection::bounds(e),
                    before: Some(e.clone()),
                });
            }
        }
        // Reading order: in rows of about a line height, then from the left.
        marks.sort_by(|a, b| {
            let key = |m: &Mark| {
                m.bounds
                    .map_or((f64::MAX, 0.0), |b| ((b.t / 24.0).floor(), b.l))
            };
            let (ka, kb) = (key(a), key(b));
            ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        });
        out.marks.extend(marks);
    }
    out.removed_pages = older
        .meta
        .pages
        .iter()
        .filter(|p| !has(newer, &p.id))
        .map(|p| p.id.clone())
        .collect();
    if older.meta.title != newer.meta.title {
        out.title = Some((older.meta.title.clone(), newer.meta.title.clone()));
    }
    out
}

/// One line of a text comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Same(&'a str),
    Added(&'a str),
    Removed(&'a str),
}

/// Above this many cells the middle part is shown as removed and added instead of compared (memory stays small).
const LCS_LIMIT: usize = 4_000_000;

/// Line by line comparison of two texts (longest common subsequence after the common start and end).
pub fn line_diff<'a>(older: &'a str, newer: &'a str) -> Vec<Line<'a>> {
    let a: Vec<&str> = older.lines().collect();
    let b: Vec<&str> = newer.lines().collect();
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let mut out: Vec<Line> = a[..start].iter().map(|l| Line::Same(l)).collect();
    if (ma.len() + 1) * (mb.len() + 1) > LCS_LIMIT {
        out.extend(ma.iter().map(|l| Line::Removed(l)));
        out.extend(mb.iter().map(|l| Line::Added(l)));
    } else {
        let w = mb.len() + 1;
        let mut lcs = vec![0u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                lcs[i * w + j] = if ma[i] == mb[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() || j < mb.len() {
            if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
                out.push(Line::Same(ma[i]));
                i += 1;
                j += 1;
            } else if i < ma.len() && (j == mb.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1])
            {
                // The old line before the new one, as diffs read.
                out.push(Line::Removed(ma[i]));
                i += 1;
            } else {
                out.push(Line::Added(mb[j]));
                j += 1;
            }
        }
    }
    out.extend(a[a.len() - end..].iter().map(|l| Line::Same(l)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(id: &str, x: f64, y: f64) -> Element {
        serde_json::from_value(serde_json::json!({
            "t": "s", "id": id, "pen": "BALLPOINT", "c": -16777216, "w": 2.0,
            "p": [x, y, 0.5, x + 10.0, y + 4.0, 0.5]
        }))
        .unwrap()
    }

    fn book(pages: &[(&str, Vec<Element>)]) -> KritzelFile {
        let refs: Vec<_> = pages
            .iter()
            .map(|(p, _)| serde_json::json!({"id": p, "w": 595, "h": 842, "tpl": "BLANK"}))
            .collect();
        let mut f = KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id": "b", "title": "Heft", "pages": refs}))
                .unwrap(),
        );
        for (p, els) in pages {
            f.pages.insert(
                (*p).to_string(),
                crate::model::Page {
                    elements: els.clone(),
                    ..Default::default()
                },
            );
        }
        f
    }

    #[test]
    fn new_changed_and_removed_elements_are_marked_in_reading_order() {
        let older = book(&[
            (
                "p1",
                vec![stroke("a", 10.0, 10.0), stroke("b", 10.0, 300.0)],
            ),
            ("gone", vec![stroke("x", 0.0, 0.0)]),
        ]);
        let newer = book(&[
            (
                "p1",
                vec![
                    stroke("a", 50.0, 10.0),
                    stroke("c", 400.0, 500.0),
                    stroke("d", 30.0, 12.0),
                ],
            ),
            ("p2", vec![stroke("e", 0.0, 0.0)]),
        ]);
        let changes = diff(&older, &newer);
        let marks: Vec<(&str, Kind)> = changes
            .marks
            .iter()
            .map(|m| (m.id.as_str(), m.kind))
            .collect();
        assert_eq!(
            marks,
            [
                ("d", Kind::Added),
                ("a", Kind::Changed),
                ("b", Kind::Removed),
                ("c", Kind::Added),
                ("e", Kind::Added),
            ]
        );
        assert_eq!(changes.marks[1].before, Some(stroke("a", 10.0, 10.0)));
        assert_eq!(changes.new_pages, ["p2"]);
        assert_eq!(changes.removed_pages, ["gone"]);
        assert_eq!(changes.count(Kind::Added), 3);
        // "d" and "a" lie close together: one step.
        let clusters = changes.clusters();
        assert_eq!(clusters.len(), 4);
        assert_eq!(clusters[0].marks, [0, 1]);
        assert!(diff(&newer, &newer).is_empty());
    }

    #[test]
    fn lines_are_compared_with_common_parts_kept() {
        let older = "# Titel\nalt\nbleibt\nende";
        let newer = "# Titel\nneu\nbleibt\nmehr\nende";
        assert_eq!(
            line_diff(older, newer),
            [
                Line::Same("# Titel"),
                Line::Removed("alt"),
                Line::Added("neu"),
                Line::Same("bleibt"),
                Line::Added("mehr"),
                Line::Same("ende"),
            ]
        );
        assert_eq!(line_diff("a", "a"), [Line::Same("a")]);
        assert_eq!(line_diff("", "x"), [Line::Added("x")]);
    }
}
