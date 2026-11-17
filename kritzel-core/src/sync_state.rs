//! Sync notes, ported from the legacy Android `SyncStateStore.kt`: per notebook, what was last synced with the
//! provider, plus pending delete jobs and linked folders. The format (`sync_state.json`) is unchanged so one
//! device can read the other's state. File access stays with the host: `read` and `write` work on text.
//! Unknown fields are kept.

use crate::sync_decision::Remote;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// State of a notebook at the last sync.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncInfo {
    pub kritzel_id: Option<String>,
    pub pdf_id: Option<String>,
    pub pdf_path: Option<String>,
    pub remote_modified: Option<String>,
    pub synced_local_modified: i64,
    /// Original PDFs (source IDs) stored individually at the provider.
    pub src_done: BTreeSet<String>,
    /// Content hash of the remote version (kind:value); `None` for old entries.
    pub remote_hash: Option<String>,
    /// Size of the remote version (0 = unknown), only for the error log.
    pub remote_size: i64,
}

/// Entry of the folder listing at the provider.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteItem {
    pub id: String,
    pub name: String,
    pub size: i64,
    pub modified: String,
    pub is_folder: bool,
    pub hash: Option<String>,
    pub etag: Option<String>,
}

impl SyncInfo {
    /// The same info with the state of the remote version from the folder listing.
    pub fn with_remote(&self, item: &RemoteItem) -> SyncInfo {
        SyncInfo {
            remote_modified: Some(item.modified.clone()),
            remote_hash: item.hash.clone(),
            remote_size: item.size,
            ..self.clone()
        }
    }

    /// State of the remote version compared with this state (decision by content instead of timestamp).
    pub fn remote_state(&self, item: &RemoteItem) -> Remote {
        crate::sync_decision::remote(
            item.hash.as_deref(),
            &item.modified,
            self.remote_hash.as_deref(),
            self.remote_modified.as_deref(),
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncState {
    pub docs: BTreeMap<String, SyncInfo>,
    pub ignored: BTreeSet<String>,
    pub delete_remote: BTreeSet<String>,
    pub delete_folders: BTreeSet<String>,
    /// PDFs (provider IDs) left over from renaming that still need to be deleted.
    pub delete_pdfs: BTreeSet<String>,
    /// App folder → provider folder from which PDFs are taken over as notes.
    pub links: BTreeMap<String, String>,
    /// Files from linked folders that have already been taken over.
    pub linked_seen: BTreeSet<String>,
    extra: Map<String, Value>,
}

fn set(v: Option<&Value>) -> BTreeSet<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn opt(o: &Value, k: &str) -> Option<String> {
    o.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl SyncState {
    /// Reads the sync notes. Unreadable is an error: the host then keeps the file as evidence (legacy Android:
    /// `.defekt-<time>`) and starts without sync notes instead of silently overwriting it.
    pub fn read(text: &str) -> Result<SyncState, String> {
        let Value::Object(mut root) =
            serde_json::from_str::<Value>(text).map_err(|e| e.to_string())?
        else {
            return Err("sync_state.json ist kein Objekt.".into());
        };
        let mut state = SyncState::default();
        if let Some(Value::Object(docs)) = root.remove("docs") {
            for (key, o) in docs {
                state.docs.insert(
                    key,
                    SyncInfo {
                        kritzel_id: opt(&o, "k"),
                        pdf_id: opt(&o, "p"),
                        pdf_path: opt(&o, "pp"),
                        remote_modified: opt(&o, "rm"),
                        synced_local_modified: o.get("lm").and_then(Value::as_i64).unwrap_or(0),
                        src_done: set(o.get("sd")),
                        remote_hash: opt(&o, "rh"),
                        remote_size: o.get("rz").and_then(Value::as_i64).unwrap_or(0),
                    },
                );
            }
        }
        state.ignored = set(root.remove("ignored").as_ref());
        state.delete_remote = set(root.remove("deleteRemote").as_ref());
        state.delete_folders = set(root.remove("deleteFolders").as_ref());
        state.delete_pdfs = set(root.remove("deletePdfs").as_ref());
        state.linked_seen = set(root.remove("linkedSeen").as_ref());
        if let Some(Value::Object(links)) = root.remove("links") {
            state.links = links
                .into_iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k, v.to_string())))
                .collect();
        }
        state.extra = root;
        Ok(state)
    }

    pub fn write(&self) -> String {
        let docs: Map<String, Value> = self
            .docs
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    json!({
                        "k": v.kritzel_id.clone().unwrap_or_default(),
                        "p": v.pdf_id.clone().unwrap_or_default(),
                        "pp": v.pdf_path.clone().unwrap_or_default(),
                        "rm": v.remote_modified.clone().unwrap_or_default(),
                        "lm": v.synced_local_modified,
                        "sd": v.src_done,
                        "rh": v.remote_hash.clone().unwrap_or_default(),
                        "rz": v.remote_size,
                    }),
                )
            })
            .collect();
        let mut root = self.extra.clone();
        root.insert("docs".into(), docs.into());
        root.insert("ignored".into(), json!(self.ignored));
        root.insert("deleteRemote".into(), json!(self.delete_remote));
        root.insert("deleteFolders".into(), json!(self.delete_folders));
        root.insert("deletePdfs".into(), json!(self.delete_pdfs));
        root.insert("links".into(), json!(self.links));
        root.insert("linkedSeen".into(), json!(self.linked_seen));
        Value::Object(root).to_string()
    }

    pub fn knows_pdf(&self, remote_id: &str) -> bool {
        self.docs
            .values()
            .any(|i| i.pdf_id.as_deref() == Some(remote_id))
    }

    /// Forget everything about the notebook (legacy Android `forget`).
    pub fn forget(&mut self, doc_id: &str) {
        self.docs.remove(doc_id);
    }

    /// Sets or (`None`) removes the link between an app folder and a provider folder.
    pub fn set_link(&mut self, folder: &str, remote: Option<&str>) {
        match remote {
            Some(r) => self.links.insert(folder.to_string(), r.to_string()),
            None => self.links.remove(folder),
        };
    }

    /// Folder renamed or moved: links of the folder and its subfolders move along.
    pub fn rename_links(&mut self, from: &str, to: &str) {
        let old = std::mem::take(&mut self.links);
        for (k, v) in old {
            let nk = if k == from {
                to.to_string()
            } else if let Some(rest) = k.strip_prefix(&format!("{from}/")) {
                format!("{to}/{rest}")
            } else {
                k
            };
            self.links.insert(nk, v);
        }
    }

    /// Folder deleted: its links and those of its subfolders are dropped.
    pub fn remove_links(&mut self, folder: &str) {
        let prefix = format!("{folder}/");
        self.links
            .retain(|k, _| k != folder && !k.starts_with(&prefix));
    }

    /// Resets everything except links, PDF delete jobs and the takeover list (legacy Android `clearAll`).
    pub fn clear_all(&mut self) {
        self.docs.clear();
        self.ignored.clear();
        self.delete_remote.clear();
        self.delete_folders.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(modified: &str, hash: Option<&str>) -> RemoteItem {
        RemoteItem {
            id: "r1".into(),
            name: "a.kritzel".into(),
            size: 42,
            modified: modified.into(),
            hash: hash.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn state_roundtrips_and_keeps_unknown_fields() {
        let mut s = SyncState::default();
        s.docs.insert(
            "d1".into(),
            SyncInfo {
                kritzel_id: Some("k1".into()),
                remote_modified: Some("t1".into()),
                synced_local_modified: 99,
                src_done: ["s1".to_string()].into(),
                remote_hash: Some("sha1Hash:AB".into()),
                remote_size: 7,
                ..Default::default()
            },
        );
        s.ignored.insert("x".into());
        s.delete_remote.insert("gone".into());
        s.set_link("Mathe", Some("OneDrive/Mathe"));
        s.linked_seen.insert("r9".into());
        let text = s.write();
        let mut with_future: Map<String, Value> = serde_json::from_str(&text).unwrap();
        with_future.insert("zukunft".into(), 5.into());
        let back = SyncState::read(&Value::Object(with_future).to_string()).unwrap();
        assert_eq!(back.docs, s.docs);
        assert_eq!(back.links["Mathe"], "OneDrive/Mathe");
        assert!(back.write().contains("\"zukunft\":5"));
        assert!(SyncState::read("[]").is_err());
        assert!(SyncState::read("kaputt").is_err());
        assert_eq!(SyncState::read("{}").unwrap(), SyncState::default());
        // Empty strings count as not set, like in the legacy Android app.
        let empty = SyncState::read(r#"{"docs":{"a":{"k":"","rm":""}}}"#).unwrap();
        assert_eq!(empty.docs["a"].kritzel_id, None);
    }

    #[test]
    fn remote_state_compares_by_hash_and_with_remote_updates() {
        let info = SyncInfo {
            remote_modified: Some("t1".into()),
            remote_hash: Some("sha1Hash:AB".into()),
            ..Default::default()
        };
        assert_eq!(
            info.remote_state(&item("t2", Some("sha1Hash:AB"))),
            Remote::SameNewStamp
        );
        assert_eq!(
            info.remote_state(&item("t1", Some("sha1Hash:CD"))),
            Remote::Changed
        );
        let upd = info.with_remote(&item("t3", Some("sha1Hash:CD")));
        assert_eq!(
            (upd.remote_modified.as_deref(), upd.remote_size),
            (Some("t3"), 42)
        );
    }

    #[test]
    fn links_follow_folder_changes() {
        let mut s = SyncState::default();
        s.set_link("Mathe", Some("A"));
        s.set_link("Mathe/Analysis", Some("B"));
        s.set_link("Mathematik", Some("C"));
        s.rename_links("Mathe", "Math");
        assert_eq!(
            s.links.keys().map(String::as_str).collect::<Vec<_>>(),
            ["Math", "Math/Analysis", "Mathematik"]
        );
        s.remove_links("Math");
        assert_eq!(
            s.links.keys().map(String::as_str).collect::<Vec<_>>(),
            ["Mathematik"]
        );
        s.set_link("Mathematik", None);
        assert!(s.links.is_empty());
        let mut t = SyncState::default();
        t.docs.insert(
            "a".into(),
            SyncInfo {
                pdf_id: Some("p9".into()),
                ..Default::default()
            },
        );
        assert!(t.knows_pdf("p9") && !t.knows_pdf("p1"));
        t.delete_pdfs.insert("p".into());
        t.ignored.insert("i".into());
        t.clear_all();
        assert!(t.docs.is_empty() && t.ignored.is_empty());
        assert!(!t.delete_pdfs.is_empty());
    }
}
