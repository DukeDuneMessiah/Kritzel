//! Duplicates and merges notebooks like the legacy Android `DocStore.duplicate` / `merge` (`copyPages`).
//!
//! Duplicating takes over the whole archive losslessly (including unknown entries) under a new ID and with
//! "(Kopie)" (copy) in the title. Merging appends the pages of several notebooks in the given order to a new
//! notebook: pages get new IDs, images and PDF sources come along, PDF sources with the same name but different
//! content are renamed, study covers move along. The originals stay unchanged.

use crate::archive::KritzelFile;
use crate::model::{DocMeta, Element};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Fields that only apply to the original (favorite, last opened, conflict, task, quick note).
const PER_NOTEBOOK: [&str; 10] = [
    "fav",
    "opened",
    "lastPage",
    "conflict",
    "conflictOf",
    "conflictAt",
    "conflictReason",
    "task",
    "quick",
    "lastOpened",
];

fn fresh_meta(meta: &mut DocMeta, id: &str, title: String, now: i64) {
    meta.id = id.to_string();
    meta.title = title;
    meta.created = now;
    meta.modified = now;
    for key in PER_NOTEBOOK {
        meta.extra.remove(key);
    }
}

/// Copy of a whole notebook under the new ID `id`, title "<Titel> (Kopie)" (<title> (copy)).
pub fn duplicate(file: &KritzelFile, id: &str, now: i64) -> Result<KritzelFile, String> {
    check_id(id)?;
    let mut copy = file.clone();
    let title = format!("{} (Kopie)", file.meta.title);
    fresh_meta(&mut copy.meta, id, title, now);
    Ok(copy)
}

fn check_id(id: &str) -> Result<(), String> {
    if crate::model::valid_archive_id(id) {
        Ok(())
    } else {
        Err("Ungültige Heftkennung.".into())
    }
}

/// Entries that belong to pages and the header and are created anew when merging.
fn structural(name: &str) -> bool {
    name == "doc.json"
        || name == "doc.json.bak"
        || name == "study.json"
        || name == "endless.json"
        || name.starts_with("pages/")
}

fn source_entry(id: &str) -> String {
    format!("sources/{id}.pdf")
}

/// Points the `src` reference of an object (page or image) to a renamed PDF source.
fn remap_src(extra: &mut crate::model::Extra, map: &BTreeMap<String, String>) {
    if let Some(Value::String(src)) = extra.get("src") {
        if let Some(next) = map.get(src) {
            extra.insert("src".into(), next.clone().into());
        }
    }
}

/// New notebook `id` from only the pages `page_ids` (in notebook order), legacy Android `extractPagesToNewDoc`.
/// Pages, images and PDF sources are taken over as when merging; the original stays unchanged.
pub fn extract_pages(
    file: &KritzelFile,
    page_ids: &[String],
    id: &str,
    title: &str,
    now: i64,
) -> Result<KritzelFile, String> {
    let keep: HashSet<&str> = page_ids.iter().map(String::as_str).collect();
    let mut part = file.clone();
    part.meta.pages.retain(|p| keep.contains(p.id.as_str()));
    part.pages.retain(|id, _| keep.contains(id.as_str()));
    if part.meta.pages.is_empty() {
        return Err("Keine Seiten gewählt.".into());
    }
    merge(&[&part], id, title, now)
}

/// New notebook `id` from all pages of `parts` (in this order), folder like the first notebook.
/// Endless surfaces cannot be merged.
pub fn merge(
    parts: &[&KritzelFile],
    id: &str,
    title: &str,
    now: i64,
) -> Result<KritzelFile, String> {
    check_id(id)?;
    let first = parts.first().ok_or("Keine Hefte zum Zusammenfügen.")?;
    if parts
        .iter()
        .any(|p| p.meta.pages.iter().any(|page| page.endless == Some(true)))
    {
        return Err("Endloshefte lassen sich nicht zusammenfügen.".into());
    }
    let title = match title.trim() {
        "" => "Zusammengefügt",
        t => t,
    };
    let mut meta = DocMeta {
        id: String::new(),
        title: String::new(),
        folder: first.meta.folder.clone(),
        created: now,
        modified: now,
        sources: vec![],
        pages: vec![],
        extra: Default::default(),
    };
    fresh_meta(&mut meta, id, title.to_string(), now);
    let mut out = KritzelFile::new(meta);
    let mut state = AppendState::new(id, crate::study::StudyData::default(), &out);
    for (part_index, part) in parts.iter().enumerate() {
        append_part(&mut out, part, part_index, &mut state)?;
    }
    if out.meta.pages.is_empty() {
        return Err("Die Hefte haben keine Seiten.".into());
    }
    state.finish(&mut out)?;
    Ok(out)
}

/// Running state while appending pages (page counter, assigned IDs, study covers).
struct AppendState {
    prefix: String,
    page_number: usize,
    used_pages: HashSet<String>,
    study: crate::study::StudyData,
    has_study: bool,
}

impl AppendState {
    fn new(prefix: &str, study: crate::study::StudyData, target: &KritzelFile) -> Self {
        AppendState {
            prefix: prefix.to_string(),
            page_number: target.meta.pages.len(),
            used_pages: target.meta.pages.iter().map(|p| p.id.clone()).collect(),
            study,
            has_study: false,
        }
    }

    fn finish(self, out: &mut KritzelFile) -> Result<(), String> {
        if self.has_study {
            out.set_entry("study.json", self.study.write()?);
        }
        Ok(())
    }
}

/// Appends all pages of `part` with new IDs to `out` (images, PDF sources, covers come along).
fn append_part(
    out: &mut KritzelFile,
    part: &KritzelFile,
    part_index: usize,
    state: &mut AppendState,
) -> Result<(), String> {
    let id = state.prefix.clone();
    let id = id.as_str();
    {
        // PDF sources: the same ID and the same content share one file, otherwise a new ID.
        let mut sources = BTreeMap::new();
        for source in &part.meta.sources {
            let bytes = part.entry(&source_entry(source)).map(<[u8]>::to_vec);
            let mut target = source.clone();
            if out.meta.sources.contains(&target) {
                let same = out.entry(&source_entry(&target)).map(<[u8]>::to_vec) == bytes;
                if same {
                    sources.insert(source.clone(), target);
                    continue;
                }
                let mut n = part_index;
                loop {
                    target = format!("{source}-{n}");
                    if !out.meta.sources.contains(&target) {
                        break;
                    }
                    n += 1;
                }
            }
            if let Some(bytes) = bytes {
                out.set_entry(&source_entry(&target), bytes);
            }
            out.meta.sources.push(target.clone());
            sources.insert(source.clone(), target);
        }
        let renamed: BTreeMap<String, String> = sources
            .iter()
            .filter(|(a, b)| a != b)
            .map(|(a, b)| (a.clone(), b.clone()))
            .collect();
        // Remaining entries (images, tables, comment areas …): existing ones with the same name stay, as in the legacy
        // Android app.
        for (name, bytes) in &part.other {
            if structural(name) || name.starts_with("sources/") || out.entry(name).is_some() {
                continue;
            }
            out.set_entry(name, bytes.clone());
        }
        let part_study = part.study_data()?;
        for page_ref in &part.meta.pages {
            let mut page_ref = page_ref.clone();
            let old_id = page_ref.id.clone();
            let new_id = loop {
                state.page_number += 1;
                let candidate = format!("{id}-p{}", state.page_number);
                if state.used_pages.insert(candidate.clone()) {
                    break candidate;
                }
            };
            page_ref.id = new_id.clone();
            remap_src(&mut page_ref.extra, &renamed);
            let mut page = part.pages.get(&old_id).cloned().unwrap_or_default();
            for element in &mut page.elements {
                if let Element::Image(image) = element {
                    remap_src(&mut image.extra, &renamed);
                }
            }
            let covers = part_study.covers(&old_id);
            if !covers.is_empty() {
                let mut covers = covers;
                for (n, cover) in covers.iter_mut().enumerate() {
                    cover.id = format!("{new_id}-cover-{}", n + 1);
                }
                state.study.set_covers(&new_id, covers)?;
                state.has_study = true;
            }
            out.pages.insert(new_id, page);
            out.meta.pages.push(page_ref);
        }
    }
    Ok(())
}

/// Legacy Android `DocStore.appendPages`: the pages of `source` (e.g. a quick note) go to the end of
/// `target`. Existing pages, header and unknown entries of `target` stay unchanged, and so does `source`.
/// The caller then moves the source to the trash. Endless surfaces cannot be appended.
pub fn append_pages(
    target: &KritzelFile,
    source: &KritzelFile,
    now: i64,
) -> Result<KritzelFile, String> {
    if target.meta.id == source.meta.id {
        return Err("Ein Heft lässt sich nicht an sich selbst anhängen.".into());
    }
    if target
        .meta
        .pages
        .iter()
        .chain(&source.meta.pages)
        .any(|page| page.endless == Some(true))
    {
        return Err("Endloshefte lassen sich nicht zusammenfügen.".into());
    }
    if source.meta.pages.is_empty() {
        return Err("Die Notiz hat keine Seiten.".into());
    }
    let mut out = target.clone();
    let mut state = AppendState::new(&target.meta.id, target.study_data()?, target);
    // Do not confuse the target's source IDs with renamed sources: the counter starts after the existing ones.
    append_part(&mut out, source, target.meta.sources.len(), &mut state)?;
    state.finish(&mut out)?;
    out.meta.modified = now.max(target.meta.modified);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Page;

    fn notebook(id: &str, pages: &[&str], source: Option<(&str, &[u8])>) -> KritzelFile {
        let mut meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": id.to_uppercase(), "folder": "Mathe", "created": 1, "modified": 2,
            "fav": true, "opened": 5, "task": "t1", "paper": "#fff", "pages": []
        }))
        .unwrap();
        for page in pages {
            let mut page_ref: crate::model::PageRef = serde_json::from_value(serde_json::json!({
                "id": page, "w": 595, "h": 842, "tpl": "LINED"
            }))
            .unwrap();
            if let Some((src, _)) = source {
                page_ref.extra.insert("src".into(), src.into());
                page_ref.extra.insert("idx".into(), 0.into());
            }
            meta.pages.push(page_ref);
        }
        let mut file = KritzelFile::new(meta);
        if let Some((src, bytes)) = source {
            file.meta.sources.push(src.into());
            file.set_entry(&source_entry(src), bytes.to_vec());
        }
        for page in pages {
            let content: Page = serde_json::from_value(serde_json::json!({
                "elements": [{"t": "i", "id": format!("i-{page}"), "file": format!("{page}.png"),
                    "x": 0, "y": 0, "w": 10, "h": 10}]
            }))
            .unwrap();
            file.pages.insert((*page).into(), content);
            file.set_entry(&format!("images/{page}.png"), vec![1, 2, 3]);
        }
        file.set_entry("future.bin", vec![9]);
        file
    }

    #[test]
    fn extracting_pages_makes_a_new_notebook_with_only_those_pages() {
        let file = notebook("a", &["p1", "p2", "p3"], Some(("s", b"PDF")));
        let part = extract_pages(&file, &["p3".into(), "p1".into()], "n", "Auszug", 50).unwrap();
        assert_eq!(part.meta.id, "n");
        assert_eq!(part.meta.title, "Auszug");
        assert_eq!(
            part.meta.pages.len(),
            2,
            "Reihenfolge des Originals, nur gewählte Seiten"
        );
        assert_eq!(file.meta.pages.len(), 3, "das Original bleibt");
        assert!(extract_pages(&file, &[], "n", "x", 1).is_err());
    }

    #[test]
    fn duplicate_keeps_everything_but_the_per_notebook_marks() {
        let file = notebook("a", &["p1", "p2"], Some(("s", b"PDF")));
        let copy = duplicate(&file, "b", 100).unwrap();
        assert_eq!(copy.meta.id, "b");
        assert_eq!(copy.meta.title, "A (Kopie)");
        assert_eq!((copy.meta.created, copy.meta.modified), (100, 100));
        assert!(!copy.meta.extra.contains_key("fav") && !copy.meta.extra.contains_key("task"));
        assert_eq!(copy.meta.extra["paper"], "#fff");
        assert_eq!(copy.pages, file.pages);
        assert_eq!(copy.entry("future.bin"), Some(&[9u8][..]));
        assert_eq!(copy.entry("sources/s.pdf"), Some(&b"PDF"[..]));
        let reread = KritzelFile::read(&copy.write().unwrap()).unwrap();
        assert_eq!(reread.meta.title, "A (Kopie)");
        assert!(duplicate(&file, "a/b", 1).is_err());
    }

    #[test]
    fn merge_appends_pages_in_order_with_new_ids_and_keeps_sources_apart() {
        let a = notebook("a", &["p1"], Some(("s", b"PDF-A")));
        let b = notebook("b", &["p1", "p2"], Some(("s", b"PDF-B")));
        let merged = merge(&[&a, &b], "m", " Alles ", 50).unwrap();
        assert_eq!(merged.meta.title, "Alles");
        assert_eq!(merged.meta.folder, "Mathe");
        assert!(!merged.meta.extra.contains_key("fav"));
        let ids: Vec<&str> = merged.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["m-p1", "m-p2", "m-p3"]);
        assert_eq!(merged.meta.sources, ["s", "s-1"]);
        assert_eq!(merged.meta.pages[0].extra["src"], "s");
        assert_eq!(merged.meta.pages[1].extra["src"], "s-1");
        assert_eq!(merged.entry("sources/s-1.pdf"), Some(&b"PDF-B"[..]));
        // Content and images of the pages come along.
        assert_eq!(merged.pages["m-p2"], b.pages["p1"]);
        assert!(merged.entry("images/p2.png").is_some());
        assert_eq!(merged.entry("future.bin"), Some(&[9u8][..]));
        let reread = KritzelFile::read(&merged.write().unwrap()).unwrap();
        assert_eq!(reread.meta.pages.len(), 3);
        // The same source with the same content is shared.
        let same = merge(&[&a, &a], "n", "", 1).unwrap();
        assert_eq!(same.meta.sources, ["s"]);
        assert_eq!(same.meta.title, "Zusammengefügt");
        assert!(merge(&[], "x", "", 1).is_err());
    }

    #[test]
    fn merge_carries_study_covers_and_refuses_endless_surfaces() {
        let mut a = notebook("a", &["p1"], None);
        let mut study = crate::study::StudyData::default();
        let cover: crate::study::Cover = serde_json::from_value(serde_json::json!({
            "id": "c1", "x": 1, "y": 2, "w": 3, "h": 4
        }))
        .unwrap();
        study.set_covers("p1", vec![cover]).unwrap();
        a.set_entry("study.json", study.write().unwrap());
        let merged = merge(&[&a], "m", "M", 1).unwrap();
        let covers = merged.study_data().unwrap().covers("m-p1");
        assert_eq!(covers.len(), 1);
        assert_eq!(covers[0].id, "m-p1-cover-1");
        let mut endless = notebook("e", &["p1"], None);
        endless.meta.pages[0].endless = Some(true);
        assert!(merge(&[&a, &endless], "m", "M", 1).is_err());
    }

    #[test]
    fn append_adds_pages_at_the_end_and_leaves_both_inputs_alone() {
        let target = notebook("t", &["p1", "p2"], Some(("s", b"PDF-T")));
        let quick = notebook("q", &["p1"], Some(("s", b"PDF-Q")));
        let (t0, q0) = (target.clone(), quick.clone());
        let out = append_pages(&target, &quick, 99).unwrap();
        assert_eq!(
            (target.meta.clone(), quick.meta.clone()),
            (t0.meta, q0.meta)
        );
        assert_eq!(out.meta.id, "t");
        let ids: Vec<&str> = out.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["p1", "p2", "t-p3"]);
        assert_eq!(out.meta.sources, ["s", "s-1"]);
        assert_eq!(out.meta.pages[2].extra["src"], "s-1");
        assert_eq!(out.entry("sources/s-1.pdf"), Some(&b"PDF-Q"[..]));
        assert_eq!(out.pages["t-p3"], quick.pages["p1"]);
        assert_eq!(out.pages["p1"], target.pages["p1"]);
        assert_eq!(out.meta.extra["fav"], true);
        assert_eq!(out.meta.modified, 99);
        assert_eq!(out.entry("future.bin"), Some(&[9u8][..]));
        assert!(append_pages(&target, &target, 1).is_err());
        let mut endless = quick.clone();
        endless.meta.id = "e".into();
        endless.meta.pages[0].endless = Some(true);
        assert!(append_pages(&target, &endless, 1).is_err());
        assert!(KritzelFile::read(&out.write().unwrap()).is_ok());
    }
}
