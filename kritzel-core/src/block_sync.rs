//! Snippet sync, ported from the legacy Android `BlockSync.kt` (`BlockSyncRunner`, sync notes): per snippet the newer
//! version wins, deleting = tombstone, uploading only with `If-Match`, conflict copies are merged in and deleted.
//! Unreadable files (local or at the provider) are never overwritten. The version rules are in `blocks`.
//! The host provides the provider ([`BlockRemote`]) and storage ([`BlockStore`]); the result is in [`BlockSyncResult`].

use crate::blocks::{hash_of, id_of_conflict, id_of_main, Version};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// File in the provider's snippet folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
    pub etag: Option<String>,
}

/// Provider error.
#[derive(Debug, PartialEq, Eq)]
pub enum RemoteError {
    /// The provider has changed since reading (HTTP 412) or the file exists by now (409): reload and
    /// merge again.
    Precondition,
    Other(String),
}

/// Access to `Kritzel/_data/_blocks` at the provider.
pub trait BlockRemote {
    /// Files in the folder; `None` if the folder is missing.
    fn list(&mut self) -> Result<Option<Vec<RemoteFile>>, RemoteError>;
    fn ensure_folder(&mut self) -> Result<(), RemoteError>;
    fn download(&mut self, id: &str) -> Result<String, RemoteError>;
    /// Uploads `<name>`. `if_match`: only replace if the eTag still matches; `fail_if_exists`: only create new.
    fn upload(
        &mut self,
        name: &str,
        text: &str,
        if_match: Option<&str>,
        fail_if_exists: bool,
    ) -> Result<RemoteFile, RemoteError>;
    fn delete(&mut self, id: &str) -> Result<(), RemoteError>;
}

/// The snippets on the device (one file `<id>.json` per snippet).
pub trait BlockStore {
    /// All IDs (including tombstones).
    fn ids(&self) -> Vec<String>;
    fn read(&self, id: &str) -> Option<String>;
    /// Takes over a version only if the local file still looks as it did at comparison (`expected`, `None` = it did not
    /// exist). Otherwise `false`.
    fn apply_remote(&mut self, id: &str, expected: Option<&str>, text: &str) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockSyncResult {
    pub uploaded: u32,
    pub downloaded: u32,
    pub removed: u32,
    pub unreadable: u32,
    pub errors: Vec<String>,
}

// ---------- Merkzettel ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    pub etag: String,
    pub hash: String,
}

pub type Cache = BTreeMap<String, CacheEntry>;

/// Nothing to do: the provider still has the same eTag and the local text is unchanged since the last sync.
pub fn skip(
    entry: Option<&CacheEntry>,
    remote_etag: Option<&str>,
    local_text: Option<&str>,
) -> bool {
    matches!((entry, remote_etag), (Some(e), Some(t)) if e.etag == t && e.hash == hash_of(local_text))
}

/// Reads the sync notes; unreadable gives empty ones (they are only an acceleration).
pub fn parse_cache(text: &str) -> Cache {
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(text) else {
        return Cache::new();
    };
    let Some(blocks) = root.get("blocks").and_then(Value::as_object) else {
        return Cache::new();
    };
    blocks
        .iter()
        .filter_map(|(k, v)| {
            Some((
                k.clone(),
                CacheEntry {
                    etag: v.get("e")?.as_str()?.into(),
                    hash: v.get("h")?.as_str()?.into(),
                },
            ))
        })
        .collect()
}

pub fn serialize_cache(cache: &Cache) -> String {
    let blocks: BTreeMap<&String, Value> = cache
        .iter()
        .map(|(k, v)| (k, json!({"e": v.etag, "h": v.hash})))
        .collect();
    json!({"v": 1, "blocks": blocks}).to_string()
}

/// Tombstone without previous readable text.
pub fn blank_tombstone(now: i64) -> String {
    json!({"created": now, "modified": now, "name": "Baustein", "w": 0, "h": 0, "gone": true, "elements": []}).to_string()
}

/// How often a pass is repeated if the provider changes in between.
pub const PASSES: u32 = 3;

/// The sync. `cache` is kept up to date continuously; the host saves it after every pass (`save_cache`).
pub fn run(
    remote: &mut dyn BlockRemote,
    store: &mut dyn BlockStore,
    cache: &mut Cache,
    mut save_cache: impl FnMut(&Cache),
) -> BlockSyncResult {
    let mut res = BlockSyncResult::default();
    let mut retry = false;
    for _ in 0..PASSES {
        retry = pass(remote, store, cache, &mut res);
        save_cache(cache);
        if !retry {
            break;
        }
    }
    if retry {
        res.errors.push("OneDrive hat sich während des Abgleichs mehrmals geändert, der Rest folgt beim nächsten Mal".into());
    }
    res
}

fn pass(
    remote: &mut dyn BlockRemote,
    store: &mut dyn BlockStore,
    cache: &mut Cache,
    res: &mut BlockSyncResult,
) -> bool {
    let listing = match remote.list() {
        Ok(l) => l,
        Err(RemoteError::Precondition) => return true,
        Err(RemoteError::Other(m)) => {
            res.errors.push(m);
            return false;
        }
    };
    let mut folder_ready = listing.is_some();
    let mut mains: BTreeMap<String, RemoteFile> = BTreeMap::new();
    let mut variants: BTreeMap<String, Vec<RemoteFile>> = BTreeMap::new();
    for f in listing.unwrap_or_default() {
        if let Some(m) = id_of_main(&f.name) {
            mains.insert(m, f);
        } else if let Some(c) = id_of_conflict(&f.name) {
            variants.entry(c).or_default().push(f);
        }
    }
    let mut ids: BTreeSet<String> = store.ids().into_iter().collect();
    ids.extend(mains.keys().cloned());
    ids.extend(variants.keys().cloned());
    let mut retry = false;
    for id in &ids {
        match one(
            id,
            remote,
            store,
            cache,
            res,
            &mains,
            &variants,
            &mut folder_ready,
        ) {
            Ok(()) => {}
            Err(RemoteError::Precondition) => {
                retry = true;
                cache.remove(id);
            }
            Err(RemoteError::Other(m)) => res.errors.push(format!("{id}: {m}")),
        }
    }
    cache.retain(|k, _| ids.contains(k));
    retry
}

#[allow(clippy::too_many_arguments)]
fn one(
    id: &str,
    remote: &mut dyn BlockRemote,
    store: &mut dyn BlockStore,
    cache: &mut Cache,
    res: &mut BlockSyncResult,
    mains: &BTreeMap<String, RemoteFile>,
    variants: &BTreeMap<String, Vec<RemoteFile>>,
    folder_ready: &mut bool,
) -> Result<(), RemoteError> {
    let rm = mains.get(id);
    let vs: &[RemoteFile] = variants.get(id).map_or(&[], Vec::as_slice);
    let local_text = store.read(id);
    if vs.is_empty()
        && rm.is_some_and(|r| skip(cache.get(id), r.etag.as_deref(), local_text.as_deref()))
    {
        return Ok(());
    }
    // Read the provider: main file and conflict copies
    let mut remote_main: Option<Version> = None;
    if let Some(rm) = rm {
        match Version::read(id, &remote.download(&rm.id)?) {
            Ok(v) => remote_main = Some(v),
            Err(_) => {
                res.unreadable += 1; // never overwrite
                return Ok(());
            }
        }
    }
    let (mut ok_variants, mut variant_vers) = (Vec::new(), Vec::new());
    for v in vs {
        match Version::read(id, &remote.download(&v.id)?) {
            Ok(p) => {
                ok_variants.push(v);
                variant_vers.push(p);
            }
            Err(_) => res.unreadable += 1,
        }
    }
    let local_ver = match &local_text {
        Some(t) => match Version::read(id, t) {
            Ok(v) => Some(v),
            Err(_) => {
                res.unreadable += 1; // locally unreadable: touch nothing
                return Ok(());
            }
        },
        None => None,
    };
    // The valid version: local first, so on a complete tie the local one wins.
    let mut win: Option<Version> = local_ver.clone();
    for x in remote_main.iter().chain(variant_vers.iter()) {
        win = Some(match win {
            None => x.clone(),
            Some(w) => Version::better(&w, x).clone(),
        });
    }
    let Some(w) = win else {
        return Ok(());
    };
    // 1. take over locally (a tombstone deletes the local snippet by replacing it)
    match &local_ver {
        None => {
            if !w.gone {
                if !store.apply_remote(id, None, &w.text) {
                    return Ok(());
                }
                res.downloaded += 1;
            }
        }
        Some(l) if w.text != l.text => {
            if !store.apply_remote(id, Some(&l.text), &w.text) {
                return Ok(());
            }
            if w.gone {
                res.removed += 1;
            } else {
                res.downloaded += 1;
            }
        }
        _ => {}
    }
    // 2. provider: upload if the main file is missing or older
    let mut etag = rm.and_then(|r| r.etag.clone());
    if remote_main.as_ref().is_none_or(|m| m.text != w.text) {
        if !*folder_ready {
            remote.ensure_folder()?;
            *folder_ready = true;
        }
        let up = remote.upload(
            &format!("{id}.json"),
            &w.text,
            rm.and_then(|r| r.etag.as_deref()),
            rm.is_none(),
        )?;
        etag = up.etag;
        res.uploaded += 1;
    }
    // 3. conflict copies are merged in: delete them
    let mut all_deleted = true;
    for v in &ok_variants {
        if remote.delete(&v.id).is_err() {
            all_deleted = false; // next time
        }
    }
    match etag {
        Some(etag) if all_deleted && vs.len() == ok_variants.len() => {
            cache.insert(
                id.to_string(),
                CacheEntry {
                    etag,
                    hash: hash_of(store.read(id).as_deref()),
                },
            );
        }
        _ => {
            cache.remove(id);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &str, created: i64, modified: Option<i64>, gone: bool) -> String {
        let mut v = json!({"name": name, "w": 10, "h": 10, "created": created, "elements": [], "zukunft": 1});
        if let Some(m) = modified {
            v["modified"] = m.into();
        }
        if gone {
            v["gone"] = true.into();
        }
        v.to_string()
    }

    #[derive(Default)]
    struct Remote {
        files: BTreeMap<String, (String, String, u32)>, // name → (ID, text, eTag counter)
        folder: bool,
        calls: Vec<String>,
        precondition_once: bool,
        next: u32,
    }

    impl Remote {
        fn put(&mut self, name: &str, text: &str) {
            self.next += 1;
            self.files
                .insert(name.into(), (format!("id-{name}"), text.into(), self.next));
            self.folder = true;
        }
    }

    impl BlockRemote for Remote {
        fn list(&mut self) -> Result<Option<Vec<RemoteFile>>, RemoteError> {
            self.calls.push("list".into());
            Ok(self.folder.then(|| {
                self.files
                    .iter()
                    .map(|(n, (id, _, e))| RemoteFile {
                        id: id.clone(),
                        name: n.clone(),
                        etag: Some(format!("e{e}")),
                    })
                    .collect()
            }))
        }
        fn ensure_folder(&mut self) -> Result<(), RemoteError> {
            self.calls.push("folder".into());
            self.folder = true;
            Ok(())
        }
        fn download(&mut self, id: &str) -> Result<String, RemoteError> {
            self.calls.push(format!("down {id}"));
            self.files
                .values()
                .find(|f| f.0 == id)
                .map(|f| f.1.clone())
                .ok_or(RemoteError::Other("weg".into()))
        }
        fn upload(
            &mut self,
            name: &str,
            text: &str,
            if_match: Option<&str>,
            fail_if_exists: bool,
        ) -> Result<RemoteFile, RemoteError> {
            self.calls.push(format!("up {name}"));
            if std::mem::take(&mut self.precondition_once) {
                return Err(RemoteError::Precondition);
            }
            let exists = self.files.get(name).map(|f| format!("e{}", f.2));
            if fail_if_exists && exists.is_some()
                || if_match.is_some() && if_match != exists.as_deref()
            {
                return Err(RemoteError::Precondition);
            }
            self.put(name, text);
            let f = &self.files[name];
            Ok(RemoteFile {
                id: f.0.clone(),
                name: name.into(),
                etag: Some(format!("e{}", f.2)),
            })
        }
        fn delete(&mut self, id: &str) -> Result<(), RemoteError> {
            self.calls.push(format!("del {id}"));
            self.files.retain(|_, f| f.0 != id);
            Ok(())
        }
    }

    #[derive(Default)]
    struct Store(BTreeMap<String, String>);

    impl BlockStore for Store {
        fn ids(&self) -> Vec<String> {
            self.0.keys().cloned().collect()
        }
        fn read(&self, id: &str) -> Option<String> {
            self.0.get(id).cloned()
        }
        fn apply_remote(&mut self, id: &str, expected: Option<&str>, text: &str) -> bool {
            if self.0.get(id).map(String::as_str) != expected {
                return false;
            }
            self.0.insert(id.into(), text.into());
            true
        }
    }

    fn sync(remote: &mut Remote, store: &mut Store, cache: &mut Cache) -> BlockSyncResult {
        run(remote, store, cache, |_| {})
    }

    #[test]
    fn new_blocks_travel_in_both_directions() {
        let (mut r, mut s, mut c) = (Remote::default(), Store::default(), Cache::new());
        s.0.insert("lokal".into(), block("Nur hier", 5, None, false));
        r.put("fern.json", &block("Nur dort", 6, None, false));
        let res = sync(&mut r, &mut s, &mut c);
        assert_eq!((res.uploaded, res.downloaded, res.errors.len()), (1, 1, 0));
        assert!(r.files.contains_key("lokal.json") && s.0.contains_key("fern"));
        assert_eq!(c.len(), 2);
        // Second run: everything skipped, no downloads.
        r.calls.clear();
        let again = sync(&mut r, &mut s, &mut c);
        assert_eq!(again, BlockSyncResult::default());
        assert_eq!(r.calls, ["list"]);
    }

    #[test]
    fn the_newer_version_wins_and_unknown_fields_survive() {
        let (mut r, mut s, mut c) = (Remote::default(), Store::default(), Cache::new());
        s.0.insert("b".into(), block("Alt", 5, Some(10), false));
        r.put("b.json", &block("Neu", 5, Some(20), false));
        let res = sync(&mut r, &mut s, &mut c);
        assert_eq!((res.downloaded, res.uploaded), (1, 0));
        assert!(s.0["b"].contains("\"Neu\"") && s.0["b"].contains("zukunft"));
        // Locally newer: upload.
        s.0.insert("b".into(), block("Neuer", 5, Some(30), false));
        let res = sync(&mut r, &mut s, &mut c);
        assert_eq!((res.downloaded, res.uploaded), (0, 1));
        assert!(r.files["b.json"].1.contains("Neuer"));
    }

    #[test]
    fn a_tombstone_deletes_everywhere() {
        let (mut r, mut s, mut c) = (Remote::default(), Store::default(), Cache::new());
        s.0.insert("b".into(), block("B", 5, None, false));
        r.put("b.json", &block("B", 5, Some(50), true));
        let res = sync(&mut r, &mut s, &mut c);
        assert_eq!((res.removed, res.uploaded), (1, 0));
        assert!(s.0["b"].contains("\"gone\":true"));
        // A tombstone at the provider without a local snippet is not created locally.
        let (mut r2, mut s2, mut c2) = (Remote::default(), Store::default(), Cache::new());
        r2.put("x.json", &block("X", 5, Some(9), true));
        let res = sync(&mut r2, &mut s2, &mut c2);
        assert_eq!((res.downloaded, s2.0.len()), (0, 0));
        assert!(
            blank_tombstone(7).contains("\"gone\":true")
                && Version::read("x", &blank_tombstone(7)).unwrap().gone
        );
    }

    #[test]
    fn conflict_copies_are_merged_in_and_deleted() {
        let (mut r, mut s, mut c) = (Remote::default(), Store::default(), Cache::new());
        r.put("b.json", &block("Haupt", 5, Some(10), false));
        r.put("b-PC.json", &block("Kopie", 5, Some(40), false));
        r.put("b (1).json", "kaputt");
        let res = sync(&mut r, &mut s, &mut c);
        assert_eq!(res.unreadable, 1);
        assert!(s.0["b"].contains("Kopie"), "die neuere Kopie gilt");
        assert!(r.files["b.json"].1.contains("Kopie") && !r.files.contains_key("b-PC.json"));
        assert!(r.files.contains_key("b (1).json"), "unlesbare Kopie bleibt");
        assert!(
            !c.contains_key("b"),
            "nicht alle Kopien gelöscht: kein Merkzettel"
        );
    }

    #[test]
    fn unreadable_files_are_never_overwritten() {
        let (mut r, mut s, mut c) = (Remote::default(), Store::default(), Cache::new());
        r.put("a.json", "kaputt");
        s.0.insert("a".into(), block("Lokal", 5, None, false));
        s.0.insert("b".into(), "auch kaputt".into());
        let res = sync(&mut r, &mut s, &mut c);
        assert_eq!((res.unreadable, res.uploaded, res.downloaded), (2, 0, 0));
        assert_eq!(r.files["a.json"].1, "kaputt");
        assert_eq!(s.0["b"], "auch kaputt");
    }

    #[test]
    fn a_changed_provider_triggers_another_pass() {
        let (mut r, mut s, mut c) = (Remote::default(), Store::default(), Cache::new());
        s.0.insert("a".into(), block("A", 5, None, false));
        r.precondition_once = true;
        let saved = std::cell::Cell::new(0);
        let res = run(&mut r, &mut s, &mut c, |_| saved.set(saved.get() + 1));
        assert_eq!(res.uploaded, 1, "zweiter Durchgang klappt");
        assert_eq!(saved.get(), 2);
        assert!(res.errors.is_empty());
        // Permanently changing: give up after three passes and report.
        struct Busy;
        impl BlockRemote for Busy {
            fn list(&mut self) -> Result<Option<Vec<RemoteFile>>, RemoteError> {
                Ok(Some(vec![]))
            }
            fn ensure_folder(&mut self) -> Result<(), RemoteError> {
                Ok(())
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
        let mut s2 = Store::default();
        s2.0.insert("a".into(), block("A", 5, None, false));
        let res = run(&mut Busy, &mut s2, &mut Cache::new(), |_| {});
        assert!(res.errors[0].contains("mehrmals geändert"));
    }

    #[test]
    fn the_local_file_changed_meanwhile_is_not_overwritten() {
        struct Racing(Store);
        impl BlockStore for Racing {
            fn ids(&self) -> Vec<String> {
                self.0.ids()
            }
            fn read(&self, id: &str) -> Option<String> {
                self.0.read(id)
            }
            fn apply_remote(&mut self, id: &str, _: Option<&str>, text: &str) -> bool {
                self.0.apply_remote(id, Some("ganz anders"), text)
            }
        }
        let (mut r, mut c) = (Remote::default(), Cache::new());
        r.put("a.json", &block("Fern", 5, Some(99), false));
        let mut s = Racing(Store::default());
        s.0 .0.insert("a".into(), block("Lokal", 5, Some(1), false));
        let res = run(&mut r, &mut s, &mut c, |_| {});
        assert_eq!(res.downloaded, 0);
        assert!(s.0 .0["a"].contains("Lokal"));
    }

    #[test]
    fn the_cache_roundtrips_and_skips_only_when_nothing_changed() {
        let mut c = Cache::new();
        c.insert(
            "a".into(),
            CacheEntry {
                etag: "e1".into(),
                hash: hash_of(Some("text")),
            },
        );
        let back = parse_cache(&serialize_cache(&c));
        assert_eq!(back, c);
        assert!(skip(back.get("a"), Some("e1"), Some("text")));
        assert!(
            !skip(back.get("a"), Some("e2"), Some("text"))
                && !skip(back.get("a"), Some("e1"), Some("anderer"))
        );
        assert!(!skip(None, Some("e1"), Some("text")) && !skip(back.get("a"), None, Some("text")));
        assert!(
            parse_cache("kaputt").is_empty()
                && parse_cache(r#"{"blocks":{"a":{"e":1}}}"#).is_empty()
        );
    }
}
