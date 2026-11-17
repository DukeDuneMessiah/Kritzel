//! In-memory copy of a Kritzel folder connected in the browser (platform I/O only, no domain rules).
//!
//! The shared UI reads and writes synchronously as on the desktop. The browser's folder API is
//! asynchronous. Therefore the browser host keeps `_data` here in memory, and after every frame the changed
//! files go back to the real folder as [`FolderOp`]. Whatever is created and renamed or deleted again in the
//! same frame (temporary files for atomic saving) never reaches the disk.
//! Platform-independent, so that the rules are also tested without a browser.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// A connected folder appears under this path (`ordner/<Name>`), with `_data` inside as on the desktop.
pub const FOLDER_ROOT: &str = "ordner";
pub const DATA: &str = "_data";

/// One step in the real folder. Paths are relative to `_data`.
#[derive(Debug, PartialEq, Eq)]
pub enum FolderOp {
    Write(u32, String, Vec<u8>),
    Remove(u32, String),
}

pub struct Mirror {
    pub id: u32,
    pub name: String,
    /// `ordner/<Name>`
    pub root: String,
    /// Path relative to `root` (always `_data/…`) → content.
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    /// Files that exist in the real folder.
    on_disk: BTreeSet<String>,
    /// Changed or removed since the last write-back.
    dirty: BTreeSet<String>,
}

fn not_found() -> io::Error {
    io::Error::from(io::ErrorKind::NotFound)
}

impl Mirror {
    /// `files`: paths relative to `_data` with content, as they exist in the folder.
    pub fn new(id: u32, name: &str, files: Vec<(String, Vec<u8>)>) -> Self {
        let clean: String = name
            .chars()
            .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
            .collect();
        let mut mirror = Mirror {
            id,
            name: name.to_string(),
            root: format!("{FOLDER_ROOT}/{clean}"),
            files: BTreeMap::new(),
            dirs: BTreeSet::new(),
            on_disk: BTreeSet::new(),
            dirty: BTreeSet::new(),
        };
        mirror.add_dirs(DATA);
        for (path, bytes) in files {
            let rel = format!("{DATA}/{}", path.trim_matches('/'));
            if let Some((parent, _)) = rel.rsplit_once('/') {
                mirror.add_dirs(parent);
            }
            mirror.on_disk.insert(rel.clone());
            mirror.files.insert(rel, bytes);
        }
        mirror
    }

    /// Path relative to the connected folder, if `path` (with `/`) lies inside it.
    pub fn rel(&self, path: &str) -> Option<String> {
        if path == self.root {
            return Some(String::new());
        }
        path.strip_prefix(&self.root)?
            .strip_prefix('/')
            .map(str::to_string)
    }

    fn writable(rel: &str) -> io::Result<()> {
        if rel.starts_with(&format!("{DATA}/")) {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Im Browser lässt sich nur im Ordner _data schreiben.",
            ))
        }
    }

    fn add_dirs(&mut self, rel: &str) {
        let mut cur = String::new();
        for part in rel.split('/').filter(|p| !p.is_empty()) {
            if !cur.is_empty() {
                cur.push('/');
            }
            cur.push_str(part);
            self.dirs.insert(cur.clone());
        }
    }

    fn put(&mut self, rel: String, bytes: Vec<u8>) {
        if let Some((parent, _)) = rel.rsplit_once('/') {
            self.add_dirs(parent);
        }
        self.dirty.insert(rel.clone());
        self.files.insert(rel, bytes);
    }

    pub fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
        self.files.get(rel).cloned().ok_or_else(not_found)
    }

    pub fn write(&mut self, rel: &str, bytes: &[u8]) -> io::Result<()> {
        Self::writable(rel)?;
        if self.dirs.contains(rel) {
            return Err(io::Error::other("An dieser Stelle liegt ein Ordner."));
        }
        self.put(rel.to_string(), bytes.to_vec());
        Ok(())
    }

    pub fn create_dir_all(&mut self, rel: &str) -> io::Result<()> {
        if !rel.is_empty() && rel != DATA {
            Self::writable(rel)?;
        }
        self.add_dirs(rel);
        Ok(())
    }

    pub fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        Self::writable(from)?;
        Self::writable(to)?;
        let bytes = self.files.remove(from).ok_or_else(not_found)?;
        self.dirty.insert(from.to_string());
        self.put(to.to_string(), bytes);
        Ok(())
    }

    // Counterpart to `std::fs::remove_file`; the shared UI does not delete files yet.
    #[allow(dead_code)]
    pub fn remove_file(&mut self, rel: &str) -> io::Result<()> {
        Self::writable(rel)?;
        self.files.remove(rel).ok_or_else(not_found)?;
        self.dirty.insert(rel.to_string());
        Ok(())
    }

    /// Names of the direct entries (files and folders), alphabetical.
    pub fn list(&self, rel: &str) -> io::Result<Vec<String>> {
        if !rel.is_empty() && !self.dirs.contains(rel) {
            return Err(not_found());
        }
        let prefix = if rel.is_empty() {
            String::new()
        } else {
            format!("{rel}/")
        };
        let names: BTreeSet<&str> = self
            .files
            .keys()
            .chain(self.dirs.iter())
            .filter_map(|k| k.strip_prefix(&prefix))
            .filter_map(|rest| rest.split('/').next())
            .filter(|name| !name.is_empty())
            .collect();
        Ok(names.into_iter().map(str::to_string).collect())
    }

    /// Changes since the last call as steps for the real folder.
    pub fn take_ops(&mut self) -> Vec<FolderOp> {
        let mut ops = vec![];
        let prefix = format!("{DATA}/");
        for rel in std::mem::take(&mut self.dirty) {
            let Some(inner) = rel.strip_prefix(&prefix).map(str::to_string) else {
                continue;
            };
            if let Some(bytes) = self.files.get(&rel) {
                ops.push(FolderOp::Write(self.id, inner, bytes.clone()));
                self.on_disk.insert(rel);
            } else if self.on_disk.remove(&rel) {
                ops.push(FolderOp::Remove(self.id, inner));
            }
        }
        ops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mirror() -> Mirror {
        Mirror::new(
            7,
            "Schule",
            vec![
                ("a.kritzel".into(), b"A".to_vec()),
                ("_library.json".into(), b"{}".to_vec()),
                ("_blocks/b1.json".into(), b"B".to_vec()),
            ],
        )
    }

    #[test]
    fn folder_appears_under_its_own_root_with_data_inside() {
        let m = mirror();
        assert_eq!(m.root, "ordner/Schule");
        assert_eq!(
            m.rel("ordner/Schule/_data/a.kritzel").as_deref(),
            Some("_data/a.kritzel")
        );
        assert_eq!(m.rel("ordner/Schulen/_data"), None);
        assert_eq!(m.rel("browser/_data/a.kritzel"), None);
        assert_eq!(m.list("").unwrap(), ["_data"]);
        assert_eq!(
            m.list("_data").unwrap(),
            ["_blocks", "_library.json", "a.kritzel"]
        );
        assert_eq!(m.list("_data/_blocks").unwrap(), ["b1.json"]);
        assert_eq!(
            m.list("_data/fehlt").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(m.read("_data/a.kritzel").unwrap(), b"A");
        assert_eq!(Mirror::new(1, "a/b", vec![]).root, "ordner/a_b");
    }

    #[test]
    fn atomic_saves_reach_the_folder_as_one_write() {
        let mut m = mirror();
        assert!(m.take_ops().is_empty(), "Laden schreibt nichts zurück");
        m.write("_data/_library.json.tmp", b"{\"x\":1}").unwrap();
        m.rename("_data/_library.json.tmp", "_data/_library.json")
            .unwrap();
        assert_eq!(
            m.take_ops(),
            [FolderOp::Write(
                7,
                "_library.json".into(),
                b"{\"x\":1}".to_vec()
            )]
        );
        assert_eq!(m.read("_data/_library.json").unwrap(), b"{\"x\":1}");
        assert!(m.take_ops().is_empty());
    }

    #[test]
    fn renames_and_removals_of_files_on_disk_remove_them_there() {
        let mut m = mirror();
        m.rename("_data/a.kritzel", "_data/b.kritzel").unwrap();
        let ops = m.take_ops();
        assert!(ops.contains(&FolderOp::Remove(7, "a.kritzel".into())));
        assert!(ops.contains(&FolderOp::Write(7, "b.kritzel".into(), b"A".to_vec())));
        m.remove_file("_data/b.kritzel").unwrap();
        assert_eq!(m.take_ops(), [FolderOp::Remove(7, "b.kritzel".into())]);
        // Created and deleted again in the same frame: nothing on disk.
        m.write("_data/kurz.json", b"1").unwrap();
        m.remove_file("_data/kurz.json").unwrap();
        assert!(m.take_ops().is_empty());
        assert_eq!(
            m.remove_file("_data/fehlt").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn new_subfolders_and_files_outside_data() {
        let mut m = mirror();
        m.create_dir_all(
            "ordner/Schule/_data"
                .strip_prefix("ordner/Schule/")
                .unwrap(),
        )
        .unwrap();
        m.create_dir_all("_data/_blocks/neu").unwrap();
        assert!(m.list("_data/_blocks/neu").unwrap().is_empty());
        m.write("_data/_blocks/neu/x.json", b"X").unwrap();
        assert_eq!(
            m.take_ops(),
            [FolderOp::Write(
                7,
                "_blocks/neu/x.json".into(),
                b"X".to_vec()
            )]
        );
        assert_eq!(
            m.write("notiz.txt", b"x").unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(m.create_dir_all("anderes").is_err());
        assert!(
            m.write("_data/_blocks", b"x").is_err(),
            "Ordner nicht überschreiben"
        );
    }
}
