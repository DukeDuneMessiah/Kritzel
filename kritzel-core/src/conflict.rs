//! Resolves conflict copies like the legacy Android `LibraryController.keepConflictCopy` / `dropConflictCopy` /
//! `keepBothConflict` and `ConflictMarks` (`SyncDecision.kt`).
//!
//! A conflict copy carries the field `conflict` in `doc.json` (`of` = ID of the original, `at`, `reason`).
//! Old copies without the field are recognized by the title "… (lokal, Konflikt 30.10. 14:41)". The functions here
//! work on whole archives and lose no unknown entries; the host manages files and the trash.

use crate::archive::KritzelFile;
use crate::model::DocMeta;
use serde_json::Value;
use std::collections::HashMap;

const MARKS: [&str; 2] = ["lokal", "PC"];

/// Splits "Titel (lokal, Konflikt 30.10. 14:41)" into the original title and the timestamp.
fn split_legacy(title: &str) -> Option<(&str, &str)> {
    let body = title.strip_suffix(')')?;
    let at = body.rfind(" (")?;
    let (base, tail) = (&body[..at], &body[at + 2..]);
    let (mark, rest) = tail.split_once(", Konflikt ")?;
    (MARKS.contains(&mark) && !rest.contains(')')).then_some((base, rest))
}

/// Original title of an old conflict copy; `None` if the title does not look like one.
pub fn legacy_base_title(title: &str) -> Option<&str> {
    split_legacy(title).map(|(base, _)| base)
}

/// When resolving: "(lokal, Konflikt 30.10. 14:41)" becomes "(Kopie 30.10. 14:41)" so title detection does not
/// trigger again.
pub fn cleared_title(title: &str) -> String {
    match split_legacy(title) {
        Some((base, when)) => format!("{base} (Kopie {when})"),
        None => title.to_string(),
    }
}

/// ID of the original according to the field `conflict.of`, empty without the field.
pub fn conflict_of(meta: &DocMeta) -> &str {
    meta.extra
        .get("conflict")
        .and_then(|c| c.get("of"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Copy ID → ID of the original (empty if it no longer exists). Notebooks without the field whose title ends in
/// "(lokal, Konflikt …)" count as a copy of the notebook with the title before it (same folder preferred).
pub fn conflict_originals(list: &[&DocMeta]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for m in list {
        let mut of = conflict_of(m).to_string();
        if of.is_empty() {
            let Some(base) = legacy_base_title(&m.title) else {
                continue;
            };
            let cands: Vec<&&DocMeta> = list
                .iter()
                .filter(|o| o.id != m.id && o.title == base)
                .collect();
            of = cands
                .iter()
                .find(|o| o.folder == m.folder)
                .or(cands.first())
                .map_or(String::new(), |o| o.id.clone());
        }
        out.insert(m.id.clone(), of);
    }
    out
}

/// "Keep both": removes the mark, the title loses the conflict suffix, the modification date increases.
pub fn keep_both(file: &mut KritzelFile, now: i64) {
    keep_both_meta(&mut file.meta, now);
}

/// Like [`keep_both`], only on the notebook header (for hosts that change the header without the whole archive).
/// `true` if something changes.
pub fn keep_both_meta(meta: &mut DocMeta, now: i64) -> bool {
    let had = meta.extra.remove("conflict").is_some();
    let title = cleared_title(&meta.title);
    let changed = had || title != meta.title;
    meta.title = title;
    meta.modified = now.max(meta.modified);
    changed
}

/// Result of [`keep_copy`].
pub struct Kept {
    /// The copy as the valid version under the original's ID.
    pub current: KritzelFile,
    /// The previous version under `previous_id` for the trash, `None` if the original is missing.
    pub previous: Option<KritzelFile>,
}

/// "Keep this version": the copy takes over ID, title, folder, creation time, favorite and task reference of the
/// original. Its previous version gets `previous_id` and the title "… (vorherige Fassung)" (previous version) without
/// conflict mark, favorite and task, so restoring never overwrites the valid version.
pub fn keep_copy(
    copy: &KritzelFile,
    original: Option<&KritzelFile>,
    previous_id: &str,
    now: i64,
) -> Result<Kept, String> {
    let original_id = match original {
        Some(o) => o.meta.id.clone(),
        None => {
            let of = conflict_of(&copy.meta);
            if of.is_empty() {
                return Err("Das Original der Konfliktkopie ist unbekannt.".into());
            }
            of.to_string()
        }
    };
    for id in [original_id.as_str(), previous_id] {
        if !crate::model::valid_archive_id(id) {
            return Err("Ungültige Heftkennung.".into());
        }
    }
    if original.is_some() && (previous_id == original_id || previous_id == copy.meta.id) {
        return Err("Die Kennung der vorherigen Fassung ist schon vergeben.".into());
    }
    let previous = original.map(|o| {
        let mut p = o.clone();
        p.meta.id = previous_id.to_string();
        p.meta.title = format!("{} (vorherige Fassung)", o.meta.title);
        for key in ["conflict", "fav", "task"] {
            p.meta.extra.remove(key);
        }
        p
    });
    let mut current = copy.clone();
    current.meta.id = original_id;
    current.meta.title = match original {
        Some(o) => o.meta.title.clone(),
        None => legacy_base_title(&copy.meta.title)
            .unwrap_or(&copy.meta.title)
            .to_string(),
    };
    current.meta.extra.remove("conflict");
    if let Some(o) = original {
        current.meta.folder = o.meta.folder.clone();
        current.meta.created = o.meta.created;
        for key in ["fav", "task"] {
            match o.meta.extra.get(key) {
                Some(v) if key != "fav" || v.as_bool() == Some(true) => {
                    current.meta.extra.insert(key.into(), v.clone());
                }
                _ => {
                    current.meta.extra.remove(key);
                }
            }
        }
    }
    current.meta.modified = now.max(copy.meta.modified);
    Ok(Kept { current, previous })
}

/// Result of [`merge_copy`].
pub struct MergedCopy {
    /// The original with everything the copy adds, under the original's ID, title and folder.
    pub file: KritzelFile,
    /// Elements both versions hold under the same ID with different content: the original's stays in place, the
    /// copy's comes beside it under a new ID (page, new ID), so nothing is lost.
    pub twins: Vec<(String, String)>,
}

/// "Zusammenführen" (merge): keeps everything from both versions. There is no merge base for a conflict copy, so
/// what both hold alike counts as the base: an element or page only one side has is kept (the other side never had
/// it or deleted it; keeping is the safe choice), different content under one ID keeps both. Title, folder, favorite
/// and the page order come from the original, pages only the copy has follow their predecessor; unknown archive
/// entries are united (the original wins on equal names).
pub fn merge_copy(original: &KritzelFile, copy: &KritzelFile, now: i64) -> MergedCopy {
    let mut base = KritzelFile::new(copy.meta.clone());
    base.meta
        .pages
        .retain(|p| original.meta.pages.iter().any(|o| o.id == p.id));
    for r in &base.meta.pages {
        let (Some(o), Some(c)) = (original.pages.get(&r.id), copy.pages.get(&r.id)) else {
            continue;
        };
        let mut page = c.clone();
        page.elements.retain(|e| o.elements.contains(e));
        base.pages.insert(r.id.clone(), page);
    }
    let merged = crate::merge::merge_files(&base, original, copy);
    let mut file = merged.file;
    let mut twins = Vec::new();
    for conflict in &merged.conflicts {
        let (Some(theirs), Some(page)) = (&conflict.theirs, file.pages.get_mut(&conflict.page))
        else {
            continue;
        };
        if conflict.ours.is_none() {
            continue;
        }
        let mut twin = theirs.clone();
        let mut n = 1;
        let id = loop {
            let id = format!("{}-k{n}", conflict.id);
            if !page.elements.iter().any(|e| e.id() == Some(id.as_str())) {
                break id;
            }
            n += 1;
        };
        twin.set_id(id.clone());
        let at = page
            .elements
            .iter()
            .position(|e| e.id() == Some(conflict.id.as_str()))
            .map_or(page.elements.len(), |i| i + 1);
        page.elements.insert(at, twin);
        twins.push((conflict.page.clone(), id));
    }
    file.meta.id.clone_from(&original.meta.id);
    file.meta.title.clone_from(&original.meta.title);
    file.meta.folder.clone_from(&original.meta.folder);
    file.meta.extra.remove("conflict");
    file.meta.modified = now.max(file.meta.modified);
    MergedCopy { file, twins }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(id: &str, x: f64) -> crate::model::Element {
        serde_json::from_value(serde_json::json!({
            "type": "stroke", "id": id, "tool": "PEN", "color": -16777216, "width": 2.0,
            "pts": [[x, 1.0, 0.5], [x + 5.0, 2.0, 0.5]]
        }))
        .unwrap()
    }

    fn paged(id: &str, title: &str, pages: &[(&str, Vec<crate::model::Element>)]) -> KritzelFile {
        let refs: Vec<_> = pages
            .iter()
            .map(|(p, _)| serde_json::json!({"id": p, "w": 595, "h": 842, "tpl": "BLANK"}))
            .collect();
        let mut f = KritzelFile::new(
            serde_json::from_value(serde_json::json!({
                "id": id, "title": title, "folder": "Mathe", "created": 1, "modified": 5, "pages": refs
            }))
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
    fn merging_a_copy_keeps_everything_from_both_versions() {
        let original = paged(
            "o",
            "Serie 3",
            &[(
                "p1",
                vec![stroke("a", 1.0), stroke("b", 2.0), stroke("same", 3.0)],
            )],
        );
        let mut copy = paged(
            "c",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            &[
                (
                    "p1",
                    vec![stroke("a", 1.0), stroke("c", 4.0), stroke("same", 9.0)],
                ),
                ("p2", vec![stroke("d", 5.0)]),
            ],
        );
        copy.meta
            .extra
            .insert("conflict".into(), serde_json::json!({"of": "o"}));
        let merged = merge_copy(&original, &copy, 99);
        let f = &merged.file;
        assert_eq!(f.meta.id, "o");
        assert_eq!(f.meta.title, "Serie 3");
        assert!(f.meta.extra.get("conflict").is_none());
        assert_eq!(f.meta.modified, 99);
        let ids = |page: &str| -> Vec<String> {
            f.pages[page]
                .elements
                .iter()
                .map(|e| e.id().unwrap().to_string())
                .collect()
        };
        // New elements follow their predecessor in the copy.
        assert_eq!(ids("p1"), ["a", "c", "b", "same", "same-k1"]);
        assert_eq!(ids("p2"), ["d"]);
        assert_eq!(f.pages["p1"].elements[3], stroke("same", 3.0));
        assert_eq!(merged.twins, [("p1".to_string(), "same-k1".to_string())]);
        let pages: Vec<&str> = f.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(pages, ["p1", "p2"]);
    }

    fn book(id: &str, title: &str, extra: serde_json::Value) -> KritzelFile {
        let mut v = serde_json::json!({
            "id": id, "title": title, "folder": "Mathe", "created": 1, "modified": 5, "pages": []
        });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let mut f = KritzelFile::new(serde_json::from_value(v).unwrap());
        f.set_entry("future.bin", vec![7]);
        f
    }

    #[test]
    fn legacy_titles_are_read_and_cleared() {
        let t = "Serie 3 (lokal, Konflikt 30.10. 14:41)";
        assert_eq!(legacy_base_title(t), Some("Serie 3"));
        assert_eq!(legacy_base_title("A (PC, Konflikt 1.1. 9:00)"), Some("A"));
        assert_eq!(legacy_base_title("Serie 3 (Kopie)"), None);
        assert_eq!(cleared_title(t), "Serie 3 (Kopie 30.10. 14:41)");
        assert_eq!(cleared_title("Normal"), "Normal");
    }

    #[test]
    fn originals_come_from_the_field_or_the_old_title() {
        let orig = book("o", "Serie 3", serde_json::json!({}));
        let field = book("c1", "Egal", serde_json::json!({"conflict": {"of": "o"}}));
        let old = book(
            "c2",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({}),
        );
        let lost = book(
            "c3",
            "Weg (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({}),
        );
        let all = [&orig.meta, &field.meta, &old.meta, &lost.meta];
        let map = conflict_originals(&all);
        assert_eq!(map["c1"], "o");
        assert_eq!(map["c2"], "o");
        assert_eq!(map["c3"], "");
        assert!(!map.contains_key("o"));
    }

    #[test]
    fn keep_both_clears_the_mark_and_keeps_the_rest() {
        let mut c = book(
            "c",
            "S (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "o", "at": 3, "reason": "x"}}),
        );
        keep_both(&mut c, 50);
        assert!(!c.meta.extra.contains_key("conflict"));
        assert_eq!(c.meta.title, "S (Kopie 1.1. 9:00)");
        assert_eq!(c.meta.modified, 50);
        assert_eq!(c.entry("future.bin"), Some(&[7u8][..]));
    }

    #[test]
    fn keep_copy_replaces_the_original_and_parks_the_old_version() {
        let orig = book(
            "o",
            "Serie 3",
            serde_json::json!({"fav": true, "task": "t1", "folder": "Mathe/A"}),
        );
        let copy = book(
            "c",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "o"}, "folder": "Anderswo", "created": 9}),
        );
        let kept = keep_copy(&copy, Some(&orig), "old1", 100).unwrap();
        let cur = &kept.current.meta;
        assert_eq!((cur.id.as_str(), cur.title.as_str()), ("o", "Serie 3"));
        assert_eq!(
            (cur.folder.as_str(), cur.created, cur.modified),
            ("Mathe/A", 1, 100)
        );
        assert_eq!(cur.extra["fav"], true);
        assert_eq!(cur.extra["task"], "t1");
        assert!(!cur.extra.contains_key("conflict"));
        assert_eq!(kept.current.entry("future.bin"), Some(&[7u8][..]));
        let prev = kept.previous.unwrap();
        assert_eq!(prev.meta.id, "old1");
        assert_eq!(prev.meta.title, "Serie 3 (vorherige Fassung)");
        assert!(!prev.meta.extra.contains_key("fav") && !prev.meta.extra.contains_key("task"));
        // Rundlauf
        let reread = KritzelFile::read(&kept.current.write().unwrap()).unwrap();
        assert_eq!(reread.meta.id, "o");
    }

    #[test]
    fn keep_copy_without_original_uses_the_old_title_or_refuses() {
        let legacy = book(
            "c",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "gone"}}),
        );
        let kept = keep_copy(&legacy, None, "old1", 7).unwrap();
        assert_eq!(kept.current.meta.id, "gone");
        assert_eq!(kept.current.meta.title, "Serie 3");
        assert!(kept.previous.is_none());
        let unknown = book(
            "c",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({}),
        );
        assert!(keep_copy(&unknown, None, "old1", 7).is_err());
        let orig = book("o", "S", serde_json::json!({}));
        assert!(keep_copy(&legacy, Some(&orig), "o", 7).is_err());
    }
}
