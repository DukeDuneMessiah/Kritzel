//! 3-way merge per element (see ARCHITECTURE.md, section 4).
//!
//! Base = last common state, "ours" = this device, "theirs" = the other device.
//! Result: merged state plus a conflict list so the UI can mark the affected elements
//! on the page and let the user choose. A conflict never loses anything:
//! the result provisionally holds "ours" (or the changed version), "theirs" is attached to the conflict.

use crate::archive::KritzelFile;
use crate::model::{Element, Page, PageRef};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictKind {
    /// Both sides changed the element differently.
    BothModified,
    /// Both sides created a new element with the same ID but different content.
    BothAdded,
    /// Deleted here, changed over there (the changed one stays in the result).
    DeletedHere,
    /// Changed here, deleted over there (the changed one stays in the result).
    DeletedThere,
}

/// Conflict on one element.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub page: String,
    pub id: String,
    pub kind: ConflictKind,
    pub base: Option<Element>,
    pub ours: Option<Element>,
    pub theirs: Option<Element>,
}

/// Conflict on the notebook level (page deleted/changed, title …).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DocConflict {
    /// Page deleted on one side, changed on the other: the page is kept.
    PageDeleted { page: String, here: bool },
    /// Field in the header (title, folder) changed differently on both sides: "ours" wins.
    Field {
        name: &'static str,
        ours: String,
        theirs: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PageMerge {
    pub elements: Vec<Element>,
    pub conflicts: Vec<Conflict>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocMerge {
    pub file: KritzelFile,
    pub conflicts: Vec<Conflict>,
    pub doc_conflicts: Vec<DocConflict>,
}

impl DocMerge {
    pub fn is_clean(&self) -> bool {
        self.conflicts.is_empty() && self.doc_conflicts.is_empty()
    }
}

fn index(els: &[Element]) -> HashMap<&str, &Element> {
    els.iter()
        .filter_map(|e| e.id().map(|id| (id, e)))
        .collect()
}

/// Merges the elements of a page.
///
/// Order (drawing order): as in "ours", new elements from "theirs" after their predecessor in "theirs".
/// Elements without an ID are taken from "ours".
pub fn merge_elements(
    page: &str,
    base: &[Element],
    ours: &[Element],
    theirs: &[Element],
) -> PageMerge {
    let (b, o, t) = (index(base), index(ours), index(theirs));
    let mut conflicts = Vec::new();
    let mut out: Vec<Element> = Vec::with_capacity(ours.len().max(theirs.len()));
    let conflict = |id: &str, kind, conflicts: &mut Vec<Conflict>| {
        conflicts.push(Conflict {
            page: page.to_string(),
            id: id.to_string(),
            kind,
            base: b.get(id).map(|e| (*e).clone()),
            ours: o.get(id).map(|e| (*e).clone()),
            theirs: t.get(id).map(|e| (*e).clone()),
        });
    };

    // 1. Everything from "ours" in its order
    for e in ours {
        let Some(id) = e.id() else {
            out.push(e.clone());
            continue;
        };
        match (b.get(id), t.get(id)) {
            (None, None) => out.push(e.clone()),
            (None, Some(te)) => {
                if *te != e {
                    conflict(id, ConflictKind::BothAdded, &mut conflicts);
                }
                out.push(e.clone());
            }
            (Some(be), None) => {
                if *be != e {
                    conflict(id, ConflictKind::DeletedThere, &mut conflicts);
                    out.push(e.clone());
                } // otherwise deleted over there and unchanged here: gone
            }
            (Some(be), Some(te)) => {
                let (our_change, their_change) = (*be != e, *be != *te);
                if our_change && their_change && *te != e {
                    conflict(id, ConflictKind::BothModified, &mut conflicts);
                    out.push(e.clone());
                } else if their_change {
                    out.push((*te).clone());
                } else {
                    out.push(e.clone());
                }
            }
        }
    }

    // 2. What only "theirs" has: newly created, or deleted here
    let mut prev: Option<&str> = None;
    for e in theirs {
        let Some(id) = e.id() else { continue };
        if !o.contains_key(id) {
            let keep = match b.get(id) {
                None => true,
                Some(be) if *be != e => {
                    conflict(id, ConflictKind::DeletedHere, &mut conflicts);
                    true
                }
                Some(_) => false, // deleted here, unchanged over there
            };
            if keep {
                let at = prev
                    .and_then(|p| out.iter().position(|x| x.id() == Some(p)))
                    .map_or(if prev.is_none() { 0 } else { out.len() }, |i| i + 1);
                out.insert(at, e.clone());
            }
        }
        prev = Some(id);
    }
    PageMerge {
        elements: out,
        conflicts,
    }
}

fn merge_field(
    name: &'static str,
    base: &str,
    ours: &str,
    theirs: &str,
    out: &mut Vec<DocConflict>,
) -> String {
    if ours == base {
        theirs.to_string()
    } else {
        if theirs != base && theirs != ours {
            out.push(DocConflict::Field {
                name,
                ours: ours.to_string(),
                theirs: theirs.to_string(),
            });
        }
        ours.to_string()
    }
}

/// Merges two states of a notebook (pages, elements, title, folder).
///
/// Remaining entries (images, `study.json`, …): union; with the same name "ours" wins.
pub fn merge_files(base: &KritzelFile, ours: &KritzelFile, theirs: &KritzelFile) -> DocMerge {
    let mut doc_conflicts = Vec::new();
    let mut conflicts = Vec::new();
    let page = |f: &KritzelFile, id: &str| f.pages.get(id).cloned().unwrap_or_default();
    let has = |f: &KritzelFile, id: &str| f.meta.pages.iter().any(|p| p.id == id);

    let mut meta = ours.meta.clone();
    meta.title = merge_field(
        "title",
        &base.meta.title,
        &ours.meta.title,
        &theirs.meta.title,
        &mut doc_conflicts,
    );
    meta.folder = merge_field(
        "folder",
        &base.meta.folder,
        &ours.meta.folder,
        &theirs.meta.folder,
        &mut doc_conflicts,
    );
    meta.modified = ours.meta.modified.max(theirs.meta.modified);

    // Page list: order of "ours", new pages from "theirs" after their predecessor
    let mut refs: Vec<PageRef> = Vec::new();
    let mut prev: Option<String> = None;
    let mut order: Vec<&PageRef> = ours.meta.pages.iter().collect();
    for p in &theirs.meta.pages {
        if !has(ours, &p.id) && !has(base, &p.id) {
            let at = prev
                .as_deref()
                .and_then(|q| order.iter().position(|r| r.id == q))
                .map_or(if prev.is_none() { 0 } else { order.len() }, |i| i + 1);
            order.insert(at, p);
        }
        prev = Some(p.id.clone());
    }
    let mut seen = HashSet::new();
    let mut pages = std::collections::BTreeMap::new();
    for p in order {
        if !seen.insert(p.id.clone()) {
            continue;
        }
        let (in_b, in_t) = (has(base, &p.id), has(theirs, &p.id));
        let (bp, op, tp) = (page(base, &p.id), page(ours, &p.id), page(theirs, &p.id));
        if in_b && !in_t {
            if op == bp {
                continue; // deleted over there, unchanged here
            }
            doc_conflicts.push(DocConflict::PageDeleted {
                page: p.id.clone(),
                here: false,
            });
        }
        let m = merge_elements(&p.id, &bp.elements, &op.elements, &tp.elements);
        conflicts.extend(m.conflicts);
        let extra = if op.extra == bp.extra {
            tp.extra
        } else {
            op.extra
        };
        pages.insert(
            p.id.clone(),
            Page {
                elements: m.elements,
                extra,
            },
        );
        refs.push(p.clone());
    }
    // Pages deleted here that were changed over there are kept
    for p in &theirs.meta.pages {
        if has(base, &p.id) && !has(ours, &p.id) && page(theirs, &p.id) != page(base, &p.id) {
            doc_conflicts.push(DocConflict::PageDeleted {
                page: p.id.clone(),
                here: true,
            });
            pages.insert(p.id.clone(), page(theirs, &p.id));
            refs.push(p.clone());
        }
    }
    meta.pages = refs;

    let mut other = ours.other.clone();
    for (n, d) in &theirs.other {
        if !other.iter().any(|(m, _)| m == n) {
            other.push((n.clone(), d.clone()));
        }
    }
    DocMerge {
        file: KritzelFile { meta, pages, other },
        conflicts,
        doc_conflicts,
    }
}
