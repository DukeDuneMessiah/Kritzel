//! Sync of the snippet categories (`_data/_blockcats.json`), ported from the legacy Android `BlockCats.kt`
//! (`BlockCatStore`, `BlockCatSyncRunner`). Same pattern as the folder colors: read and merge the main file and
//! conflict copies, merge into the local mirror, upload with `If-Match` only on change (on 412/409 reload, at most
//! three passes), then delete the conflict copies that were read. A main file that cannot be read is never
//! overwritten. The merge rules are in `block_categories`.

use crate::block_categories::Categories;
use crate::block_sync::{RemoteError, RemoteFile};

pub const FILE: &str = "_blockcats.json";
/// How often merging is retried on "file changed in the meantime".
pub const ATTEMPTS: u32 = 3;

/// Is `name` the categories file or a conflict copy of it (`_blockcats*.json`)?
pub fn is_cats_file(name: &str) -> bool {
    name.starts_with("_blockcats") && name.ends_with(".json")
}

/// Access to `Kritzel/_data`, only the files `_blockcats*.json`.
pub trait CatRemote {
    /// Only files for which [`is_cats_file`] holds (main file and conflict copies).
    fn list(&mut self) -> Result<Vec<RemoteFile>, RemoteError>;
    fn download(&mut self, id: &str) -> Result<String, RemoteError>;
    /// `Err(Precondition)` on 412/409.
    fn upload(
        &mut self,
        name: &str,
        text: &str,
        if_match: Option<&str>,
        fail_if_exists: bool,
    ) -> Result<RemoteFile, RemoteError>;
    fn delete(&mut self, id: &str) -> Result<(), RemoteError>;
}

/// Local mirror of the file (`files/blockcats.json`).
pub trait CatStore {
    /// Content; `None` if the file does not exist.
    fn read_text(&self) -> Option<String>;
    /// Writes atomically. `backup_old`: first set the previous unreadable file aside as `….bad`.
    fn write_text(&mut self, text: &str, backup_old: bool);
}

/// Current mirror (empty if the file is missing or unreadable).
pub fn read_store(store: &dyn CatStore) -> Categories {
    store
        .read_text()
        .and_then(|t| Categories::read(&t).ok())
        .unwrap_or_default()
}

/// Same content (ignoring order and the cleanup of old tombstones)?
pub fn same(a: &Categories, b: &Categories) -> bool {
    a.write(0, true) == b.write(0, true)
}

/// Merges `delta` into the mirror and writes it only on change. An unreadable mirror is set aside.
/// Returns the new state.
pub fn apply(store: &mut dyn CatStore, delta: &Categories, now: i64) -> Result<Categories, String> {
    let text = store.read_text();
    let current = match &text {
        None => Some(Categories::default()),
        Some(t) => Categories::read(t).ok(),
    };
    let base = current.clone().unwrap_or_default();
    let out = base.merged(delta, now)?;
    let changed =
        current.is_none() || !same(&out, &base) || out.write(now, false) != base.write(now, false);
    if changed {
        store.write_text(&out.write(now, false)?, current.is_none());
    }
    Ok(out)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatSyncResult {
    pub uploaded: bool,
    pub downloaded: bool,
    /// Main file at the provider not readable: nothing changed.
    pub unreadable: bool,
    pub errors: Vec<String>,
}

/// The sync. `now` returns the host's clock time (ms).
pub fn run(
    remote: &mut dyn CatRemote,
    store: &mut dyn CatStore,
    mut now: impl FnMut() -> i64,
) -> CatSyncResult {
    let mut res = CatSyncResult::default();
    for _ in 0..ATTEMPTS {
        match attempt(remote, store, now(), &mut res) {
            Ok(true) => return res,
            Ok(false) => continue, // provider has changed in the meantime: reload
            Err(RemoteError::Precondition) => continue,
            Err(RemoteError::Other(m)) => {
                res.errors.push(m);
                return res;
            }
        }
    }
    res.errors.push("OneDrive hat sich während des Abgleichs der Kategorien mehrmals geändert, der Rest folgt beim nächsten Mal".into());
    res
}

/// One pass: `Ok(true)` done, `Ok(false)` again.
fn attempt(
    remote: &mut dyn CatRemote,
    store: &mut dyn CatStore,
    t: i64,
    res: &mut CatSyncResult,
) -> Result<bool, RemoteError> {
    let items = remote.list()?;
    let main = items.iter().find(|i| i.name == FILE);
    let variants = items.iter().filter(|i| i.name != FILE);
    let mut remote_merged = Categories::default();
    let mut main_parsed: Option<Categories> = None;
    let mut read_variants: Vec<&RemoteFile> = Vec::new();
    for item in main.into_iter().chain(variants) {
        let is_main = Some(item) == main;
        match Categories::read(&remote.download(&item.id)?) {
            Err(_) if is_main => {
                res.unreadable = true; // never overwrite
                return Ok(true);
            }
            Err(_) => continue,
            Ok(parsed) => {
                remote_merged = remote_merged
                    .merged(&parsed, t)
                    .map_err(RemoteError::Other)?;
                if is_main {
                    main_parsed = Some(parsed);
                } else {
                    read_variants.push(item);
                }
            }
        }
    }
    let before = read_store(store);
    let merged = apply(store, &remote_merged, t).map_err(RemoteError::Other)?;
    if !same(&merged, &before) {
        res.downloaded = true;
    }
    let unchanged = main.is_some()
        && read_variants.is_empty()
        && main_parsed.as_ref().is_some_and(|m| same(&merged, m));
    let empty = same(&merged, &Categories::default());
    if !unchanged && !(main.is_none() && empty) {
        let text = merged.write(t, false).map_err(RemoteError::Other)?;
        match remote.upload(
            FILE,
            &text,
            main.and_then(|m| m.etag.as_deref()),
            main.is_none(),
        ) {
            Ok(_) => res.uploaded = true,
            Err(RemoteError::Precondition) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    for v in read_variants {
        let _ = remote.delete(&v.id); // next time
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn cats(entries: &[(&str, &str, i64, i64, bool)]) -> String {
        let map: BTreeMap<&str, serde_json::Value> = entries
            .iter()
            .map(|(k, n, pos, t, gone)| {
                let mut v = serde_json::json!({"name": n, "pos": pos, "t": t});
                if *gone {
                    v["gone"] = true.into();
                }
                (*k, v)
            })
            .collect();
        serde_json::json!({"v": 1, "cats": map}).to_string()
    }

    #[derive(Default)]
    struct Remote {
        files: BTreeMap<String, (String, u32)>,
        precondition_once: bool,
        next: u32,
        deleted: Vec<String>,
    }

    impl Remote {
        fn put(&mut self, name: &str, text: &str) {
            self.next += 1;
            self.files.insert(name.into(), (text.into(), self.next));
        }
    }

    impl CatRemote for Remote {
        fn list(&mut self) -> Result<Vec<RemoteFile>, RemoteError> {
            Ok(self
                .files
                .iter()
                .map(|(n, (_, e))| RemoteFile {
                    id: n.clone(),
                    name: n.clone(),
                    etag: Some(format!("e{e}")),
                })
                .collect())
        }
        fn download(&mut self, id: &str) -> Result<String, RemoteError> {
            self.files
                .get(id)
                .map(|f| f.0.clone())
                .ok_or(RemoteError::Other("weg".into()))
        }
        fn upload(
            &mut self,
            name: &str,
            text: &str,
            if_match: Option<&str>,
            fail_if_exists: bool,
        ) -> Result<RemoteFile, RemoteError> {
            if std::mem::take(&mut self.precondition_once) {
                return Err(RemoteError::Precondition);
            }
            let cur = self.files.get(name).map(|f| format!("e{}", f.1));
            if (fail_if_exists && cur.is_some())
                || (if_match.is_some() && if_match != cur.as_deref())
            {
                return Err(RemoteError::Precondition);
            }
            self.put(name, text);
            Ok(RemoteFile {
                id: name.into(),
                name: name.into(),
                etag: Some(format!("e{}", self.files[name].1)),
            })
        }
        fn delete(&mut self, id: &str) -> Result<(), RemoteError> {
            self.deleted.push(id.into());
            self.files.remove(id);
            Ok(())
        }
    }

    #[derive(Default)]
    struct Store {
        text: Option<String>,
        bad: Option<String>,
        writes: u32,
    }

    impl CatStore for Store {
        fn read_text(&self) -> Option<String> {
            self.text.clone()
        }
        fn write_text(&mut self, text: &str, backup_old: bool) {
            if backup_old {
                self.bad = self.text.take();
            }
            self.text = Some(text.into());
            self.writes += 1;
        }
    }

    fn names(c: &Categories) -> Vec<String> {
        c.list(&[]).into_iter().map(|i| i.name).collect()
    }

    #[test]
    fn local_and_remote_categories_are_merged_both_ways() {
        let mut r = Remote::default();
        r.put(FILE, &cats(&[("elektrik", "Elektrik", 1, 100, false)]));
        let mut s = Store {
            text: Some(cats(&[("mathe", "Mathe", 1, 200, false)])),
            ..Default::default()
        };
        let res = run(&mut r, &mut s, || 1_000);
        assert!(res.uploaded && res.downloaded && res.errors.is_empty() && !res.unreadable);
        let local = read_store(&s);
        assert_eq!(names(&local).len(), 2);
        let up = Categories::read(&r.files[FILE].0).unwrap();
        assert_eq!(names(&up).len(), 2);
        // Second run: nothing left to do.
        let again = run(&mut r, &mut s, || 2_000);
        assert!(!again.uploaded && !again.downloaded);
    }

    #[test]
    fn conflict_copies_are_merged_in_and_deleted() {
        let mut r = Remote::default();
        r.put(FILE, &cats(&[("a", "A", 1, 100, false)]));
        r.put("_blockcats-PC.json", &cats(&[("b", "B", 2, 150, false)]));
        r.put("_blockcats (1).json", "kaputt");
        let mut s = Store::default();
        let res = run(&mut r, &mut s, || 1_000);
        assert!(res.uploaded && res.errors.is_empty());
        assert_eq!(names(&read_store(&s)).len(), 2);
        assert_eq!(
            r.deleted,
            ["_blockcats-PC.json"],
            "nur gelesene Kopien werden gelöscht"
        );
        assert!(r.files.contains_key("_blockcats (1).json"));
        assert!(is_cats_file("_blockcats-PC.json") && !is_cats_file("blockcats.json"));
    }

    #[test]
    fn an_unreadable_main_file_is_never_overwritten() {
        let mut r = Remote::default();
        r.put(FILE, "kaputt");
        let mut s = Store {
            text: Some(cats(&[("a", "A", 1, 100, false)])),
            ..Default::default()
        };
        let res = run(&mut r, &mut s, || 1_000);
        assert!(res.unreadable && !res.uploaded && !res.downloaded);
        assert_eq!(r.files[FILE].0, "kaputt");
    }

    #[test]
    fn a_tombstone_removes_the_category_everywhere() {
        let mut r = Remote::default();
        r.put(FILE, &cats(&[("a", "A", 1, 500, true)]));
        let mut s = Store {
            text: Some(cats(&[("a", "A", 1, 100, false)])),
            ..Default::default()
        };
        let res = run(&mut r, &mut s, || 1_000);
        assert!(res.errors.is_empty());
        assert!(
            names(&read_store(&s)).is_empty(),
            "gelöscht, lebende Fassung ist älter"
        );
    }

    #[test]
    fn a_changed_provider_is_reloaded_up_to_three_times() {
        let mut r = Remote {
            precondition_once: true,
            ..Default::default()
        };
        let mut s = Store {
            text: Some(cats(&[("a", "A", 1, 100, false)])),
            ..Default::default()
        };
        let res = run(&mut r, &mut s, || 1_000);
        assert!(
            res.uploaded && res.errors.is_empty(),
            "zweiter Durchgang klappt"
        );
        struct Busy;
        impl CatRemote for Busy {
            fn list(&mut self) -> Result<Vec<RemoteFile>, RemoteError> {
                Ok(vec![])
            }
            fn download(&mut self, _: &str) -> Result<String, RemoteError> {
                Err(RemoteError::Precondition)
            }
            fn upload(
                &mut self,
                _: &str,
                _: &str,
                _: Option<&str>,
                _: bool,
            ) -> Result<RemoteFile, RemoteError> {
                Err(RemoteError::Precondition)
            }
            fn delete(&mut self, _: &str) -> Result<(), RemoteError> {
                Ok(())
            }
        }
        let mut s2 = Store {
            text: Some(cats(&[("a", "A", 1, 100, false)])),
            ..Default::default()
        };
        let res = run(&mut Busy, &mut s2, || 1);
        assert!(res.errors[0].contains("mehrmals geändert"));
    }

    #[test]
    fn nothing_is_uploaded_when_both_sides_are_empty_and_a_bad_mirror_is_set_aside() {
        let mut r = Remote::default();
        let mut s = Store::default();
        let res = run(&mut r, &mut s, || 1);
        assert!(!res.uploaded && r.files.is_empty());
        let mut broken = Store {
            text: Some("kaputt".into()),
            ..Default::default()
        };
        let mut r2 = Remote::default();
        r2.put(FILE, &cats(&[("a", "A", 1, 100, false)]));
        run(&mut r2, &mut broken, || 5);
        assert_eq!(broken.bad.as_deref(), Some("kaputt"));
        assert_eq!(names(&read_store(&broken)).len(), 1);
    }
}
