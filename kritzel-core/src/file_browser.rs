//! File view of a subject folder ("Daneben öffnen", open alongside): which entries appear, what they are called, in
//! which order, the second line and the breadcrumbs. The host only reads the folder and draws; the rules therefore
//! apply the same to desktop, browser and later Android/iOS.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    Pdf,
    Notebook,
}

/// A displayed entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// Display name (files without extension).
    pub label: String,
    pub kind: EntryKind,
    /// Second line, e.g. `PDF · 1,2 MB · 08.11.2026`.
    pub detail: String,
}

/// Raw data of a folder entry from the host.
pub struct RawEntry {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    /// Modification time in milliseconds since 1970, if known.
    pub modified: Option<i64>,
}

/// Kind of an entry; `None` hides it (hidden, system and other files).
pub fn classify(name: &str, is_dir: bool) -> Option<EntryKind> {
    if name.is_empty() || name.starts_with(['.', '$', '~']) {
        return None;
    }
    let lower = name.to_lowercase();
    if is_dir {
        return (!matches!(lower.as_str(), "_blocks" | "system volume information"))
            .then_some(EntryKind::Folder);
    }
    if lower.ends_with(".pdf") {
        Some(EntryKind::Pdf)
    } else if lower.ends_with(".kritzel") {
        Some(EntryKind::Notebook)
    } else {
        None
    }
}

/// Size as in Explorer: `820 KB`, `1,2 MB`.
pub fn size_text(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        format!("{} KB", kb.ceil().max(1.0) as u64)
    } else {
        crate::locale::decimal(&format!("{:.1} MB", kb / 1024.0))
    }
}

/// Entries of a folder: filtered, named and sorted (folders first, then alphabetically, case-insensitive).
/// `data` is the subject's Kritzel storage folder and gets its own second line. Inside it the folders `<ID>.src`
/// (originals of PDF notebooks, kept for sync) stay hidden: they belong to their notebook.
pub fn entries(raw: Vec<RawEntry>, data: Option<&Path>) -> Vec<Entry> {
    let mut out: Vec<Entry> = raw
        .into_iter()
        .filter_map(|e| {
            let name = e.path.file_name()?.to_string_lossy().into_owned();
            let kind = classify(&name, e.is_dir)?;
            if e.is_dir
                && data.is_some()
                && e.path.parent() == data
                && name
                    .strip_suffix(".src")
                    .is_some_and(crate::sync_all::is_doc_file_id)
            {
                return None;
            }
            let date = e.modified.map(crate::locale::date).unwrap_or_default();
            let with_date = |text: String| {
                if date.is_empty() {
                    text
                } else {
                    format!("{text} · {date}")
                }
            };
            let detail = match kind {
                EntryKind::Folder if Some(e.path.as_path()) == data => {
                    "Kritzel-Ablage dieses Fachs".into()
                }
                EntryKind::Folder => "Ordner".into(),
                EntryKind::Pdf => with_date(format!("PDF · {}", size_text(e.size))),
                EntryKind::Notebook => with_date("Kritzel-Heft".into()),
            };
            let label = match kind {
                EntryKind::Folder => name,
                _ => Path::new(&name)
                    .file_stem()
                    .map_or(name.clone(), |s| s.to_string_lossy().into_owned()),
            };
            Some(Entry {
                path: e.path,
                label,
                kind,
                detail,
            })
        })
        .collect();
    sort(&mut out);
    out
}

/// Order of the list: folders first, then alphabetically (case-insensitive). Also after the host renamed entries,
/// e.g. notebooks stored under their ID shown with their title.
pub fn sort(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|e| (e.kind != EntryKind::Folder, e.label.to_lowercase()));
}

/// Search in the list: every word must occur in the name (case-insensitive).
pub fn matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    query
        .split_whitespace()
        .all(|word| label.contains(&word.to_lowercase()))
}

/// Breadcrumbs: inside the subject folder starting at its name, otherwise the whole path (without `\\?\`).
pub fn crumbs(root: Option<&Path>, root_label: &str, dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some((root, rest)) = root.and_then(|r| dir.strip_prefix(r).ok().map(|rest| (r, rest))) {
        out.push((root_label.to_string(), root.to_path_buf()));
        let mut at = root.to_path_buf();
        for part in rest.components() {
            at.push(part);
            out.push((part.as_os_str().to_string_lossy().into_owned(), at.clone()));
        }
        return out;
    }
    let mut at = PathBuf::new();
    for part in dir.components() {
        at.push(part);
        let name = part.as_os_str().to_string_lossy();
        let name = name
            .trim_start_matches(r"\\?\")
            .trim_end_matches(['\\', '/']);
        if !name.is_empty() {
            out.push((name.to_string(), at.clone()));
        }
    }
    out
}

/// Path for display, without the Windows prefix `\\?\` of long paths.
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.trim_start_matches(r"\\?\").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(path: &str, is_dir: bool, size: u64) -> RawEntry {
        RawEntry {
            path: PathBuf::from(path),
            is_dir,
            size,
            modified: Some(1_762_560_000_000),
        }
    }

    #[test]
    fn folders_first_then_pdfs_and_notebooks_without_hidden_or_other_files() {
        let list = entries(
            vec![
                raw("/m/serie 2.pdf", false, 1_300_000),
                raw("/m/Übungen", true, 0),
                raw("/m/00_Kritzel", true, 0),
                raw("/m/.git", true, 0),
                raw("/m/~$lock.pdf", false, 1),
                raw("/m/notizen.txt", false, 1),
                raw("/m/Analysis.kritzel", false, 2000),
                raw("/m/_blocks", true, 0),
                raw("/m/Serie 1.PDF", false, 800_000),
            ],
            Some(Path::new("/m/00_Kritzel")),
        );
        let labels: Vec<&str> = list.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(
            labels,
            ["00_Kritzel", "Übungen", "Analysis", "Serie 1", "serie 2"]
        );
        assert_eq!(list[0].detail, "Kritzel-Ablage dieses Fachs");
        assert_eq!(list[1].detail, "Ordner");
        assert_eq!(list[3].kind, EntryKind::Pdf);
        assert_eq!(list[3].detail, "PDF · 782 KB · 08.11.2025");
        assert_eq!(list[4].detail, "PDF · 1,2 MB · 08.11.2025");
        assert_eq!(list[2].kind, EntryKind::Notebook);
    }

    /// User report 2026-12-15: the storage folder showed the internal `<ID>.src` folders of PDF notebooks.
    #[test]
    fn the_storage_folder_hides_the_source_folders_of_its_notebooks() {
        let data = Path::new("/m/_data");
        let list = entries(
            vec![
                raw("/m/_data/7109347bacb7b829.src", true, 0),
                raw("/m/_data/1a1c01eee28.kritzel", false, 2000),
                raw("/m/_data/Serie 1.src", true, 0),
            ],
            Some(data),
        );
        let labels: Vec<&str> = list.iter().map(|e| e.label.as_str()).collect();
        // "Serie 1.src" is no notebook ID: a folder of the user's own, shown.
        assert_eq!(labels, ["Serie 1.src", "1a1c01eee28"]);
        let elsewhere = entries(vec![raw("/m/7109347bacb7b829.src", true, 0)], Some(data));
        assert_eq!(elsewhere.len(), 1, "outside the storage folder it stays");
    }

    #[test]
    fn search_and_breadcrumbs() {
        assert!(matches("Serie 3 Lösungen", "lös serie"));
        assert!(!matches("Serie 3", "serie 4"));
        let root = Path::new("/home/k/Mathe");
        let crumbs = crumbs(
            Some(root),
            "Mathe",
            Path::new("/home/k/Mathe/Serien/Woche 3"),
        );
        let labels: Vec<&str> = crumbs.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(labels, ["Mathe", "Serien", "Woche 3"]);
        assert_eq!(crumbs[1].1, Path::new("/home/k/Mathe/Serien"));
        let outside = super::crumbs(Some(root), "Mathe", Path::new("/home/k"));
        assert_eq!(outside.last().unwrap().0, "k");
        assert_eq!(
            display_path(Path::new(r"\\?\C:\Users\K\Mathe")),
            r"C:\Users\K\Mathe"
        );
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\server\share")),
            r"\\server\share"
        );
    }
}
