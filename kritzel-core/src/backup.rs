//! Automatic backup like the legacy Android `BackupManager.kt`: a ZIP of all notebooks (`<id>/<file>`) plus
//! `folders.json` and `folder_colors.json`; the last three are kept. The host provides files and time;
//! the rules, the packing and the safe reading are here.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// How many backups are kept.
pub const KEEP: usize = 3;
/// Minimum interval between automatic backups.
pub const INTERVAL_MS: i64 = 24 * 3600 * 1000;
/// Extra files next to the notebooks.
pub const EXTRA_FILES: [&str; 2] = ["folders.json", "folder_colors.json"];

/// Does the automatic backup run now? (Switched on and the last one is older than a day.)
pub fn due(enabled: bool, last_backup_ms: i64, now_ms: i64) -> bool {
    enabled && now_ms.saturating_sub(last_backup_ms) >= INTERVAL_MS
}

/// Does the file belong in the backup? Left out: temporary files, broken copies and deleted pages.
pub fn includes(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    !(name.ends_with(".tmp") || name.contains(".defekt-") || name.ends_with(".geloescht"))
}

/// File name `kritzel-<stamp>.zip`; the stamp (e.g. `2026-11-09_1430`) comes from the host.
pub fn file_name(stamp: &str) -> String {
    format!("kritzel-{stamp}.zip")
}

/// Which backups (name, time) should be deleted? The `keep` newest stay.
pub fn to_delete(list: &[(String, i64)], keep: usize) -> Vec<String> {
    let mut sorted: Vec<&(String, i64)> = list.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    sorted
        .into_iter()
        .skip(keep)
        .map(|(n, _)| n.clone())
        .collect()
}

/// Files of a notebook: (relative path, content).
pub type Files = Vec<(String, Vec<u8>)>;

/// A relative path without `..`, drive, leading slash or backslash.
pub fn safe_path(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.contains(':')
        && name
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// Packs notebook files (`<id>/<relative>`, already filtered via [`includes`]) and extra files into a ZIP.
/// Empty backups (no notebook) return `None`, like the legacy Android app.
pub fn create(
    docs: &[(String, Files)],
    extras: &[(String, Vec<u8>)],
) -> Result<Option<Vec<u8>>, String> {
    if docs.is_empty() {
        return Ok(None);
    }
    let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |name: &str, data: &[u8]| -> Result<(), String> {
        zip.start_file(name, opt).map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())
    };
    for (id, files) in docs {
        if !safe_path(id) || id.contains('/') {
            return Err(format!("Ungültige Heftkennung: {id}"));
        }
        for (rel, data) in files.iter().filter(|(rel, _)| includes(rel)) {
            if !safe_path(rel) {
                return Err(format!("Ungültiger Pfad: {rel}"));
            }
            put(&format!("{id}/{rel}"), data)?;
        }
    }
    for (name, data) in extras
        .iter()
        .filter(|(n, _)| EXTRA_FILES.contains(&n.as_str()))
    {
        put(name, data)?;
    }
    zip.finish()
        .map(|c| Some(c.into_inner()))
        .map_err(|e| e.to_string())
}

/// Content of a backup, organized by notebook.
#[derive(Debug, Default, PartialEq)]
pub struct Restore {
    /// Notebook ID → (relative path → content). Only folders with `doc.json`.
    pub docs: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    /// `folders.json` / `folder_colors.json`; the host only takes them over if there are none locally.
    pub extras: BTreeMap<String, Vec<u8>>,
}

/// Maximum uncompressed size of a single file inside a backup (256 MiB, defeats ZIP bombs).
const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum total uncompressed size across an entire backup (1 GiB).
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

/// Reads a backup. Entries with an unsafe path make reading fail (legacy Android: `SecurityException`).
pub fn read(bytes: &[u8]) -> Result<Restore, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut out = Restore::default();
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry
            .name()
            .map_err(|e| e.to_string())?
            .trim_end_matches('/')
            .to_string();
        if !safe_path(&name) {
            return Err("Ungültiger Pfad in der Sicherung".into());
        }
        if entry.is_dir() {
            continue;
        }
        let budget = MAX_ENTRY_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
        let mut data = Vec::new();
        entry
            .take(budget + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > budget {
            return Err("Die Sicherung ist zu gross.".into());
        }
        total += data.len() as u64;
        match name.split_once('/') {
            None if EXTRA_FILES.contains(&name.as_str()) => {
                out.extras.insert(name, data);
            }
            None => {}
            Some((id, rel)) => {
                out.docs
                    .entry(id.to_string())
                    .or_default()
                    .insert(rel.to_string(), data);
            }
        }
    }
    out.docs.retain(|_, files| files.contains_key("doc.json"));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, data: &[u8]) -> (String, Vec<u8>) {
        (name.to_string(), data.to_vec())
    }

    #[test]
    fn due_needs_the_switch_and_a_day() {
        assert!(!due(false, 0, INTERVAL_MS * 5));
        assert!(!due(true, 100, 100 + INTERVAL_MS - 1));
        assert!(due(true, 100, 100 + INTERVAL_MS));
        assert!(due(true, i64::MIN, i64::MAX));
    }

    #[test]
    fn only_the_three_newest_backups_stay() {
        let list: Vec<(String, i64)> = [("a", 1), ("d", 4), ("b", 2), ("c", 3), ("e", 5)]
            .iter()
            .map(|(n, t)| (n.to_string(), *t))
            .collect();
        assert_eq!(to_delete(&list, KEEP), ["b", "a"]);
        assert!(to_delete(&list[..2], KEEP).is_empty());
        assert_eq!(file_name("2026-11-09_1430"), "kritzel-2026-11-09_1430.zip");
    }

    #[test]
    fn roundtrip_skips_temporary_files_and_keeps_extras() {
        let docs = vec![
            (
                "abc".to_string(),
                vec![
                    file("doc.json", b"{}"),
                    file("pages/p1.json", b"1"),
                    file("pages/p1.json.tmp", b"x"),
                    file("pages/p2.json.defekt-1", b"x"),
                    file("pages/p3.geloescht", b"x"),
                ],
            ),
            ("leer".to_string(), vec![file("images/a.png", b"png")]),
        ];
        let extras = vec![file("folders.json", b"[]"), file("fremd.json", b"x")];
        let zip = create(&docs, &extras).unwrap().unwrap();
        let r = read(&zip).unwrap();
        assert_eq!(r.docs.len(), 1, "Ordner ohne doc.json fehlt");
        let abc = &r.docs["abc"];
        assert_eq!(
            abc.keys().map(String::as_str).collect::<Vec<_>>(),
            ["doc.json", "pages/p1.json"]
        );
        assert_eq!(
            r.extras.keys().map(String::as_str).collect::<Vec<_>>(),
            ["folders.json"]
        );
        assert_eq!(create(&[], &extras).unwrap(), None);
    }

    #[test]
    fn unsafe_paths_are_refused_both_ways() {
        for bad in ["../x", "/x", "a/../b", "a\\b", "C:/x", "a//b", ""] {
            assert!(!safe_path(bad), "{bad}");
        }
        assert!(safe_path("a/b.json"));
        assert!(create(&[("a/b".into(), vec![file("doc.json", b"")])], &[]).is_err());
        assert!(create(&[("a".into(), vec![file("../doc.json", b"")])], &[]).is_err());
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("../evil/doc.json", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"{}").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        assert!(read(&bytes).is_err());
        assert!(read(b"kein zip").is_err());
    }
}
