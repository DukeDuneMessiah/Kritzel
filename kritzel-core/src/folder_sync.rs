//! Folder sync of a Nextcloud storage location: a local folder and a folder in Nextcloud with the same subfolders
//! and file names, file by file, without a Nextcloud client (new Android app, later iPad; optional on the PC). Pure
//! rules: the host reads both sides, calls [`plan`] and executes the steps (`nextcloud_ablage.rs`).
//!
//! Three-way comparison per path between the local file (size, modification time), the file in Nextcloud (ETag) and
//! the state after the last sync ([`Known`]). Rules as in Kritzel's notebook sync: never overwrite silently. If both
//! sides changed a file, the local version stays and the one from Nextcloud is placed next to it as a conflict copy.
//! Only what is unchanged on the other side since the last sync is deleted; otherwise the file comes
//! back.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// State of a path after the last sync.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// ETag in Nextcloud (for folders: changes with every content below).
    #[serde(default)]
    pub etag: String,
    #[serde(default)]
    pub size: u64,
    /// Local modification time (ms) after the sync.
    #[serde(default)]
    pub mtime: i64,
    #[serde(default)]
    pub folder: bool,
    /// ID in Nextcloud (`oc:fileid`), for hints and later renames.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
}

/// Sync notes of a storage location: path (with `/`, from the storage folder) → state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub entries: BTreeMap<String, Known>,
}

impl Snapshot {
    pub fn read(text: &str) -> Snapshot {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn write(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalFile {
    pub size: u64,
    pub mtime: i64,
    pub folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    pub etag: String,
    pub size: u64,
    pub folder: bool,
    pub id: String,
}

/// One step of the sync. Paths as in [`Snapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    MakeLocalDir(String),
    MakeRemoteDir(String),
    /// Download from Nextcloud (missing locally or unchanged).
    Download(String),
    /// Upload; `if_match` = ETag the file in Nextcloud must still have (`None`: only create new).
    Upload {
        path: String,
        if_match: Option<String>,
    },
    /// Both sides changed: download the Nextcloud version next to it as a conflict copy, then upload the local one.
    Conflict {
        path: String,
        remote_etag: String,
    },
    /// Both sides new, same size: compare content (equal → only remember, otherwise like a conflict).
    Compare {
        path: String,
        remote_etag: String,
    },
    DeleteLocal(String),
    DeleteRemote {
        path: String,
        if_match: String,
    },
    RemoveLocalDir(String),
    RemoveRemoteDir(String),
    /// Both sides agree (e.g. both deleted or both new as folders): only update the sync notes.
    Record(String),
    Forget(String),
}

impl Step {
    pub fn path(&self) -> &str {
        match self {
            Step::MakeLocalDir(p)
            | Step::MakeRemoteDir(p)
            | Step::Download(p)
            | Step::DeleteLocal(p)
            | Step::RemoveLocalDir(p)
            | Step::RemoveRemoteDir(p)
            | Step::Record(p)
            | Step::Forget(p) => p,
            Step::Upload { path, .. }
            | Step::Conflict { path, .. }
            | Step::Compare { path, .. }
            | Step::DeleteRemote { path, .. } => path,
        }
    }

    /// Order: create folders (shallow first), files, delete files, remove folders (deep first).
    fn rank(&self) -> (u8, i64) {
        let depth = self.path().matches('/').count() as i64;
        match self {
            Step::MakeLocalDir(_) | Step::MakeRemoteDir(_) | Step::Record(_) | Step::Forget(_) => {
                (0, depth)
            }
            Step::Download(_)
            | Step::Upload { .. }
            | Step::Conflict { .. }
            | Step::Compare { .. } => (1, depth),
            Step::DeleteLocal(_) | Step::DeleteRemote { .. } => (2, depth),
            Step::RemoveLocalDir(_) | Step::RemoveRemoteDir(_) => (3, -depth),
        }
    }
}

/// Names that are never synced: hidden and temporary files, placeholders and conflict files of the
/// Nextcloud client, system files.
pub fn ignored(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || name.starts_with("~$")
        || lower.ends_with(".part")
        || lower.ends_with(".tmp")
        || lower.ends_with(".bak~")
        || lower.ends_with(crate::nextcloud_client::PLACEHOLDER_SUFFIX)
        || matches!(lower.as_str(), "desktop.ini" | "thumbs.db" | ".ds_store")
        || lower.contains(".defekt-")
}

/// Is a path (or one of its parent folders) excluded?
pub fn path_ignored(path: &str) -> bool {
    path.split('/').any(ignored)
}

fn changed_local(l: &LocalFile, k: &Known) -> bool {
    !l.folder && (l.size != k.size || l.mtime != k.mtime)
}

fn changed_remote(r: &RemoteFile, k: &Known) -> bool {
    !r.folder && r.etag != k.etag
}

fn parent(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(p, _)| p)
}

/// Plans the sync. `skip`: paths that must not be touched right now (e.g. the open notebook); they keep
/// their state in the sync notes.
pub fn plan(
    local: &BTreeMap<String, LocalFile>,
    remote: &BTreeMap<String, RemoteFile>,
    known: &Snapshot,
    skip: &dyn Fn(&str) -> bool,
) -> Vec<Step> {
    let paths: BTreeSet<&String> = local
        .keys()
        .chain(remote.keys())
        .chain(known.entries.keys())
        .collect();
    let mut steps = Vec::new();
    for path in paths {
        if path_ignored(path) || skip(path) {
            continue;
        }
        let (l, r, k) = (local.get(path), remote.get(path), known.entries.get(path));
        let p = path.clone();
        match (l, r) {
            (Some(l), Some(r)) => {
                if l.folder != r.folder {
                    // File here, folder there: touch nothing (rare, needs manual handling).
                    continue;
                }
                if l.folder {
                    if k.is_none_or(|k| !k.folder || k.etag != r.etag) {
                        steps.push(Step::Record(p));
                    }
                    continue;
                }
                match k {
                    Some(k) => match (changed_local(l, k), changed_remote(r, k)) {
                        (false, false) => {}
                        (true, false) => steps.push(Step::Upload {
                            path: p,
                            if_match: Some(r.etag.clone()),
                        }),
                        (false, true) => steps.push(Step::Download(p)),
                        (true, true) => steps.push(Step::Conflict {
                            path: p,
                            remote_etag: r.etag.clone(),
                        }),
                    },
                    None if l.size == r.size => steps.push(Step::Compare {
                        path: p,
                        remote_etag: r.etag.clone(),
                    }),
                    None => steps.push(Step::Conflict {
                        path: p,
                        remote_etag: r.etag.clone(),
                    }),
                }
            }
            (Some(l), None) => match k {
                None if l.folder => steps.push(Step::MakeRemoteDir(p)),
                None => steps.push(Step::Upload {
                    path: p,
                    if_match: None,
                }),
                // Deleted in Nextcloud.
                Some(_) if l.folder => steps.push(Step::RemoveLocalDir(p)),
                Some(k) if !changed_local(l, k) => steps.push(Step::DeleteLocal(p)),
                // Changed here: upload again instead of losing work.
                Some(_) => steps.push(Step::Upload {
                    path: p,
                    if_match: None,
                }),
            },
            (None, Some(r)) => match k {
                None if r.folder => steps.push(Step::MakeLocalDir(p)),
                None => steps.push(Step::Download(p)),
                // Deleted here.
                Some(_) if r.folder => steps.push(Step::RemoveRemoteDir(p)),
                Some(k) if !changed_remote(r, k) => steps.push(Step::DeleteRemote {
                    path: p,
                    if_match: r.etag.clone(),
                }),
                // Changed in Nextcloud: bring it back.
                Some(_) => steps.push(Step::Download(p)),
            },
            (None, None) => steps.push(Step::Forget(p)),
        }
    }
    keep_needed_dirs(&mut steps, local, remote);
    steps.sort_by(|a, b| a.rank().cmp(&b.rank()).then_with(|| a.path().cmp(b.path())));
    steps
}

/// A folder is only removed if nothing remains below it: if something new arrives in it (download, upload,
/// bring back), it stays and is created again on the other side.
fn keep_needed_dirs(
    steps: &mut Vec<Step>,
    local: &BTreeMap<String, LocalFile>,
    remote: &BTreeMap<String, RemoteFile>,
) {
    let deleted: BTreeSet<String> = steps
        .iter()
        .filter_map(|s| match s {
            Step::DeleteLocal(p) | Step::DeleteRemote { path: p, .. } => Some(p.clone()),
            Step::RemoveLocalDir(p) | Step::RemoveRemoteDir(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    let keeps = |dir: &str, side: &dyn Fn(&str) -> bool| {
        let prefix = format!("{dir}/");
        steps.iter().any(|s| {
            matches!(
                s,
                Step::Download(_)
                    | Step::Upload { .. }
                    | Step::Conflict { .. }
                    | Step::Compare { .. }
            ) && s.path().starts_with(&prefix)
        }) || side(&prefix)
    };
    // Does something remain locally below the folder that is not deleted?
    let local_left = |prefix: &str| {
        local
            .keys()
            .any(|p| p.starts_with(prefix) && !deleted.contains(p) && !path_ignored(p))
    };
    let remote_left = |prefix: &str| {
        remote
            .keys()
            .any(|p| p.starts_with(prefix) && !deleted.contains(p) && !path_ignored(p))
    };
    let replace: Vec<(Step, Step)> = steps
        .iter()
        .filter_map(|s| match s {
            Step::RemoveLocalDir(p) if keeps(p, &local_left) => {
                Some((s.clone(), Step::MakeRemoteDir(p.clone())))
            }
            Step::RemoveRemoteDir(p) if keeps(p, &remote_left) => {
                Some((s.clone(), Step::MakeLocalDir(p.clone())))
            }
            _ => None,
        })
        .collect();
    for (old, new) in replace {
        steps.retain(|s| *s != old);
        steps.push(new);
    }
    // Create parent folders for new files if they are missing on the target side.
    let mut needed: Vec<Step> = Vec::new();
    for s in steps.iter() {
        // Target side: local (download) or in Nextcloud (upload).
        let to_local = match s {
            Step::Download(_) | Step::Conflict { .. } => true,
            Step::Upload { .. } => false,
            _ => continue,
        };
        let mut dir = parent(s.path());
        while let Some(d) = dir {
            if to_local && !local.contains_key(d) {
                needed.push(Step::MakeLocalDir(d.to_owned()));
            } else if !to_local && !remote.contains_key(d) {
                needed.push(Step::MakeRemoteDir(d.to_owned()));
            }
            dir = parent(d);
        }
    }
    for s in needed {
        if !steps.contains(&s) {
            steps.push(s);
        }
    }
}

/// Name of the conflict copy: `Serie 3.kritzel` → `Serie 3 (Konflikt 11.11. 14.32).kritzel` (without `:` for Windows).
pub fn conflict_name(name: &str, stamp: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} (Konflikt {stamp}).{ext}"),
        _ => format!("{name} (Konflikt {stamp})"),
    }
}

/// Nextcloud state for a folder whose ETag has not changed since the last sync: everything below it
/// is unchanged, the host does not need to list it again.
pub fn unchanged_subtree(known: &Snapshot, folder: &str) -> BTreeMap<String, RemoteFile> {
    let prefix = format!("{}/", folder.trim_matches('/'));
    known
        .entries
        .range(prefix.clone()..)
        .take_while(|(p, _)| p.starts_with(&prefix))
        .map(|(p, k)| {
            (
                p.clone(),
                RemoteFile {
                    etag: k.etag.clone(),
                    size: k.size,
                    folder: k.folder,
                    id: k.id.clone(),
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lf(size: u64, mtime: i64) -> LocalFile {
        LocalFile {
            size,
            mtime,
            folder: false,
        }
    }
    fn ld() -> LocalFile {
        LocalFile {
            size: 0,
            mtime: 0,
            folder: true,
        }
    }
    fn rf(etag: &str, size: u64) -> RemoteFile {
        RemoteFile {
            etag: etag.into(),
            size,
            folder: false,
            id: String::new(),
        }
    }
    fn rd(etag: &str) -> RemoteFile {
        RemoteFile {
            etag: etag.into(),
            size: 0,
            folder: true,
            id: String::new(),
        }
    }
    fn kn(etag: &str, size: u64, mtime: i64) -> Known {
        Known {
            etag: etag.into(),
            size,
            mtime,
            folder: false,
            id: String::new(),
        }
    }
    fn map<V: Clone>(items: &[(&str, V)]) -> BTreeMap<String, V> {
        items
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }
    fn snap(items: &[(&str, Known)]) -> Snapshot {
        Snapshot {
            entries: map(items),
        }
    }
    const NONE: &dyn Fn(&str) -> bool = &|_| false;

    #[test]
    fn first_link_downloads_everything_with_its_folders() {
        let remote = map(&[
            ("Mathe", rd("d1")),
            ("Mathe/a.kritzel", rf("e1", 10)),
            ("Skript.pdf", rf("e2", 99)),
        ]);
        let steps = plan(&BTreeMap::new(), &remote, &Snapshot::default(), NONE);
        assert_eq!(
            steps,
            vec![
                Step::MakeLocalDir("Mathe".into()),
                Step::Download("Skript.pdf".into()),
                Step::Download("Mathe/a.kritzel".into()),
            ]
        );
    }

    #[test]
    fn one_sided_changes_travel_and_nothing_else_happens() {
        let known = snap(&[
            ("a.kritzel", kn("e1", 10, 100)),
            ("b.kritzel", kn("e2", 20, 200)),
            ("c.pdf", kn("e3", 5, 5)),
        ]);
        let local = map(&[
            ("a.kritzel", lf(11, 150)),
            ("b.kritzel", lf(20, 200)),
            ("c.pdf", lf(5, 5)),
        ]);
        let remote = map(&[
            ("a.kritzel", rf("e1", 10)),
            ("b.kritzel", rf("e2b", 21)),
            ("c.pdf", rf("e3", 5)),
        ]);
        let steps = plan(&local, &remote, &known, NONE);
        assert_eq!(
            steps,
            vec![
                Step::Upload {
                    path: "a.kritzel".into(),
                    if_match: Some("e1".into())
                },
                Step::Download("b.kritzel".into()),
            ]
        );
    }

    #[test]
    fn changes_on_both_sides_become_a_conflict_copy_never_an_overwrite() {
        let known = snap(&[("a.kritzel", kn("e1", 10, 100))]);
        let steps = plan(
            &map(&[("a.kritzel", lf(12, 300))]),
            &map(&[("a.kritzel", rf("e9", 13))]),
            &known,
            NONE,
        );
        assert_eq!(
            steps,
            vec![Step::Conflict {
                path: "a.kritzel".into(),
                remote_etag: "e9".into()
            }]
        );
    }

    #[test]
    fn deletions_only_win_over_unchanged_files() {
        let known = snap(&[
            ("gone-here.pdf", kn("e1", 1, 1)),
            ("gone-there.pdf", kn("e2", 2, 2)),
            ("edited-there.pdf", kn("e3", 3, 3)),
            ("edited-here.pdf", kn("e4", 4, 4)),
            ("gone-both.pdf", kn("e5", 5, 5)),
        ]);
        let local = map(&[
            ("gone-there.pdf", lf(2, 2)),
            ("edited-here.pdf", lf(40, 44)),
        ]);
        let remote = map(&[
            ("gone-here.pdf", rf("e1", 1)),
            ("edited-there.pdf", rf("e3b", 30)),
        ]);
        let steps = plan(&local, &remote, &known, NONE);
        assert!(steps.contains(&Step::DeleteRemote {
            path: "gone-here.pdf".into(),
            if_match: "e1".into()
        }));
        assert!(steps.contains(&Step::DeleteLocal("gone-there.pdf".into())));
        assert!(steps.contains(&Step::Download("edited-there.pdf".into())));
        assert!(steps.contains(&Step::Upload {
            path: "edited-here.pdf".into(),
            if_match: None
        }));
        assert!(steps.contains(&Step::Forget("gone-both.pdf".into())));
    }

    #[test]
    fn a_folder_is_removed_only_when_nothing_stays_in_it() {
        let mut known = snap(&[
            (
                "Alt",
                Known {
                    folder: true,
                    etag: "d".into(),
                    ..Default::default()
                },
            ),
            ("Alt/x.pdf", kn("e1", 1, 1)),
        ]);
        // Deleted here, unchanged in Nextcloud: file and folder gone.
        let steps = plan(
            &BTreeMap::new(),
            &map(&[("Alt", rd("d")), ("Alt/x.pdf", rf("e1", 1))]),
            &known,
            NONE,
        );
        assert_eq!(
            steps,
            vec![
                Step::DeleteRemote {
                    path: "Alt/x.pdf".into(),
                    if_match: "e1".into()
                },
                Step::RemoveRemoteDir("Alt".into()),
            ]
        );
        // Deleted here, a new file was added in Nextcloud: the folder stays and comes back.
        known.entries.remove("Alt/x.pdf");
        let steps = plan(
            &BTreeMap::new(),
            &map(&[("Alt", rd("d2")), ("Alt/neu.pdf", rf("n", 1))]),
            &known,
            NONE,
        );
        assert!(steps.contains(&Step::MakeLocalDir("Alt".into())));
        assert!(steps.contains(&Step::Download("Alt/neu.pdf".into())));
        assert!(!steps.iter().any(|s| matches!(s, Step::RemoveRemoteDir(_))));
    }

    #[test]
    fn new_files_bring_their_folders_and_new_twins_are_compared() {
        let steps = plan(
            &map(&[("Neu", ld()), ("Neu/a.kritzel", lf(5, 1))]),
            &BTreeMap::new(),
            &Snapshot::default(),
            NONE,
        );
        assert_eq!(
            steps,
            vec![
                Step::MakeRemoteDir("Neu".into()),
                Step::Upload {
                    path: "Neu/a.kritzel".into(),
                    if_match: None
                },
            ]
        );
        let steps = plan(
            &map(&[("a.pdf", lf(5, 1))]),
            &map(&[("a.pdf", rf("e", 5))]),
            &Snapshot::default(),
            NONE,
        );
        assert_eq!(
            steps,
            vec![Step::Compare {
                path: "a.pdf".into(),
                remote_etag: "e".into()
            }]
        );
    }

    #[test]
    fn open_files_and_temporary_files_are_left_alone() {
        let remote = map(&[
            ("offen.kritzel", rf("e2", 9)),
            ("x.kritzel.tmp", rf("t", 1)),
            (".hidden", rf("h", 1)),
        ]);
        let known = snap(&[("offen.kritzel", kn("e1", 9, 1))]);
        let local = map(&[
            ("offen.kritzel", lf(9, 1)),
            ("a.kritzel.nextcloud", lf(1, 1)),
        ]);
        let steps = plan(&local, &remote, &known, &|p| p == "offen.kritzel");
        assert!(steps.is_empty(), "{steps:?}");
    }

    #[test]
    fn unchanged_folders_are_taken_from_the_snapshot() {
        let known = snap(&[
            (
                "Mathe",
                Known {
                    folder: true,
                    etag: "d".into(),
                    ..Default::default()
                },
            ),
            ("Mathe/a.pdf", kn("e1", 3, 3)),
            ("Mathe/Sub/b.pdf", kn("e2", 4, 4)),
            ("Mathematik/c.pdf", kn("e3", 5, 5)),
        ]);
        let sub = unchanged_subtree(&known, "Mathe");
        assert_eq!(
            sub.keys().cloned().collect::<Vec<_>>(),
            vec!["Mathe/Sub/b.pdf", "Mathe/a.pdf"]
        );
        assert_eq!(
            conflict_name("Serie 3.kritzel", "11.11. 14.32"),
            "Serie 3 (Konflikt 11.11. 14.32).kritzel"
        );
        assert_eq!(conflict_name("README", "x"), "README (Konflikt x)");
        let text = known.write();
        assert_eq!(Snapshot::read(&text), known);
        assert_eq!(Snapshot::read("kaputt"), Snapshot::default());
    }
}
