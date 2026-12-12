//! Git repository as a storage location (user wish 2026-12-12, plan in `docs/FEATURE_WISHES.md`): the rules, without
//! running Git. The host (`kritzel-desktop/src/git_ablage.rs`) calls the `git` program of the system in a background
//! thread and asks this module what the output means and how a conflict is resolved.
//!
//! - [`parse_status`] reads `git status --porcelain=v1 -z` into a state per file.
//! - [`parse_ahead_behind`] reads `git rev-list --left-right --count HEAD...@{u}`.
//! - [`commit_message`] names the changed files.
//! - [`resolve`] settles a file that both sides changed: notebooks are merged element by element
//!   (`merge::merge_files` with the merge base); what cannot be merged cleanly stays as "ours" in place and "theirs"
//!   comes along as a conflict copy, the same kind the library already resolves. Nothing is ever lost and no text
//!   conflict markers end up inside a `.kritzel` ZIP.

use crate::archive::KritzelFile;
use std::collections::BTreeMap;

/// State of a file in the repository, as shown on its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GitState {
    /// Committed and, if there is an upstream, pushed.
    Clean,
    /// Committed here but not yet pushed.
    Unpushed,
    /// Changed or new, not yet committed.
    Changed,
    /// Both sides changed it and Kritzel could not settle it.
    Conflict,
}

/// Changes in the working tree from `git status --porcelain=v1 -z`: path (relative to the repository root, with
/// `/`) → `Changed` or `Conflict`. Renames count for their new path.
pub fn parse_status(output: &str) -> BTreeMap<String, GitState> {
    let mut states = BTreeMap::new();
    let mut fields = output.split('\0').filter(|f| !f.is_empty());
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        let (xy, path) = entry.split_at(2);
        let path = path.trim_start_matches(' ');
        let conflict = matches!(xy, "UU" | "AA" | "DD" | "AU" | "UA" | "DU" | "UD");
        if xy.starts_with('R') || xy.starts_with('C') {
            // The original path follows as its own field.
            fields.next();
        }
        states.insert(
            path.to_string(),
            if conflict {
                GitState::Conflict
            } else {
                GitState::Changed
            },
        );
    }
    states
}

/// `"3\t1"` → (3 ahead, 1 behind). `None` for anything else (for example without an upstream).
pub fn parse_ahead_behind(output: &str) -> Option<(usize, usize)> {
    let mut parts = output.split_whitespace();
    let ahead = parts.next()?.parse().ok()?;
    let behind = parts.next()?.parse().ok()?;
    Some((ahead, behind))
}

/// Paths in `-z` output (`git diff --name-only -z`, `git ls-files -z`).
pub fn parse_paths(output: &str) -> Vec<String> {
    output
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Commit message for the files of one sync: their names, at most three, then how many more.
pub fn commit_message(paths: &[String]) -> String {
    let names: Vec<&str> = paths
        .iter()
        .map(|p| p.rsplit('/').next().unwrap_or(p))
        .collect();
    let shown = names.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    match names.len() {
        0 => "Kritzel".into(),
        1..=3 => format!("Kritzel: {shown}"),
        n => format!("Kritzel: {shown} (+{})", n - 3),
    }
}

/// How a file both sides touched is settled.
#[derive(Debug, PartialEq)]
pub struct Resolution {
    /// New content at the path; `None`: the file stays deleted.
    pub keep: Option<Vec<u8>>,
    /// The other version as a conflict copy next to it: file name and content.
    pub copy: Option<(String, Vec<u8>)>,
    /// The notebook was merged without any conflict.
    pub merged: bool,
}

/// `Datei (Konflikt 13.12. 10.41).kritzel`
pub fn conflict_name(name: &str, stamp: &str) -> String {
    crate::folder_sync::conflict_name(name, stamp)
}

/// Turns "their" version of a notebook into a conflict copy of `original_id`: own ID, the title marked, the
/// reference to the original (`conflict.of`), so the library offers to resolve it.
pub fn mark_copy(
    theirs: &[u8],
    original_id: &str,
    now: i64,
    stamp: &str,
) -> Result<Vec<u8>, String> {
    mark(
        theirs,
        original_id,
        now,
        &format!("Konflikt {stamp}"),
        "Git-Ablage: Beide Seiten hatten das Heft geändert. Dies ist die Fassung aus dem anderen Stand.",
    )
}

/// An older version of a notebook from the history, marked like a conflict copy of `original_id`: the library then
/// offers "keep this version" (it takes the original's place) or dropping it.
pub fn mark_version(
    old: &[u8],
    original_id: &str,
    now: i64,
    label: &str,
) -> Result<Vec<u8>, String> {
    mark(
        old,
        original_id,
        now,
        &format!("Fassung {label}"),
        &format!("Frühere Fassung aus Git vom {label}."),
    )
}

fn mark(
    bytes: &[u8],
    original_id: &str,
    now: i64,
    suffix: &str,
    reason: &str,
) -> Result<Vec<u8>, String> {
    let mut file = KritzelFile::read(bytes).map_err(|e| e.to_string())?;
    if original_id.is_empty() || file.meta.id == original_id {
        file.meta.id = format!("{now:x}");
    }
    file.meta.title = format!("{} ({suffix})", file.meta.title);
    if !original_id.is_empty() {
        file.meta.extra.insert(
            "conflict".into(),
            serde_json::json!({ "of": original_id, "at": now, "reason": reason }),
        );
    }
    file.write().map_err(|e| e.to_string())
}

/// `git log` format read by [`parse_log`]: hash, commit time (s), subject; fields and entries with separators that
/// never occur in a message.
pub const LOG_FORMAT: &str = "%H%x1f%ct%x1f%s%x1e";

/// One version of a file in the history.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub rev: String,
    /// Commit time in ms.
    pub time: i64,
    pub subject: String,
}

/// Versions from `git log --format=LOG_FORMAT`, newest first.
pub fn parse_log(output: &str) -> Vec<Version> {
    output
        .split('\x1e')
        .filter_map(|entry| {
            let mut fields = entry.trim_start_matches('\n').split('\x1f');
            let rev = fields.next()?.trim();
            let time: i64 = fields.next()?.trim().parse().ok()?;
            let subject = fields.next().unwrap_or("").trim().to_string();
            (rev.len() >= 7).then(|| Version {
                rev: rev.to_string(),
                time: time * 1000,
                subject,
            })
        })
        .collect()
}

/// Settles a conflicted file from its three stages: `base` (`:1:`), `ours` (`:2:`, this device) and `theirs`
/// (`:3:`, the pulled state). `now` and `stamp` name a conflict copy.
pub fn resolve(
    path: &str,
    base: Option<&[u8]>,
    ours: Option<&[u8]>,
    theirs: Option<&[u8]>,
    now: i64,
    stamp: &str,
) -> Resolution {
    let name = path.rsplit('/').next().unwrap_or(path);
    let notebook = name.ends_with(".kritzel");
    let (ours, theirs) = match (ours, theirs) {
        // Deleted on one side, changed on the other: the changed version stays.
        (None, Some(theirs)) => {
            return Resolution {
                keep: Some(theirs.to_vec()),
                copy: None,
                merged: false,
            };
        }
        (Some(ours), None) => {
            return Resolution {
                keep: Some(ours.to_vec()),
                copy: None,
                merged: false,
            };
        }
        (None, None) => {
            return Resolution {
                keep: None,
                copy: None,
                merged: true,
            };
        }
        (Some(ours), Some(theirs)) => (ours, theirs),
    };
    if ours == theirs {
        return Resolution {
            keep: Some(ours.to_vec()),
            copy: None,
            merged: true,
        };
    }
    let copy_of = |original: &[u8]| {
        let content = if notebook {
            let id = KritzelFile::read(original)
                .map(|f| f.meta.id)
                .unwrap_or_default();
            mark_copy(theirs, &id, now, stamp).unwrap_or_else(|_| theirs.to_vec())
        } else {
            theirs.to_vec()
        };
        (conflict_name(name, stamp), content)
    };
    let three = base.filter(|_| notebook).and_then(|base| {
        Some((
            KritzelFile::read(base).ok()?,
            KritzelFile::read(ours).ok()?,
            KritzelFile::read(theirs).ok()?,
        ))
    });
    if let Some((b, o, t)) = three {
        let merge = crate::merge::merge_files(&b, &o, &t);
        let clean = merge.is_clean();
        if let Ok(bytes) = merge.file.write() {
            return Resolution {
                keep: Some(bytes),
                // Whatever could not be merged survives in the copy.
                copy: (!clean).then(|| copy_of(ours)),
                merged: clean,
            };
        }
    }
    Resolution {
        keep: Some(ours.to_vec()),
        copy: Some(copy_of(ours)),
        merged: false,
    }
}

/// Result of one sync of a Git storage location.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Files committed here.
    pub committed: usize,
    /// Files that came in with the pull.
    pub pulled: usize,
    /// Files from others that are here after the pull (paths relative to the repository root), and this device's
    /// commit before it: the change view compares the two to show what the others added.
    pub incoming: Vec<String>,
    pub before: Option<String>,
    pub pushed: bool,
    /// Notebooks merged element by element without a conflict.
    pub merged: Vec<String>,
    /// Files with a conflict copy next to them.
    pub conflicts: Vec<String>,
    /// The repository has no upstream: only local commits.
    pub local_only: bool,
    /// State of every file below the storage location, path relative to the repository root.
    pub states: BTreeMap<String, GitState>,
}

impl Report {
    /// Files on disk changed by the sync (the library reads them again).
    pub fn changed_local(&self) -> bool {
        self.pulled > 0 || !self.conflicts.is_empty() || !self.merged.is_empty()
    }

    /// Short notice; `None` if nothing happened.
    pub fn summary(&self, name: &str) -> Option<String> {
        let mut parts = Vec::new();
        if self.committed > 0 {
            parts.push(format!("{} gespeichert", self.committed));
        }
        if self.pulled > 0 {
            parts.push(format!("{} geholt", self.pulled));
        }
        if self.pushed {
            parts.push("hochgeladen".to_string());
        }
        if !self.merged.is_empty() {
            parts.push(format!("{} zusammengeführt", self.merged.len()));
        }
        if !self.conflicts.is_empty() {
            parts.push(format!(
                "{} Konflikt(e) als Kopie: {}",
                self.conflicts.len(),
                self.conflicts.join(", ")
            ));
        }
        (!parts.is_empty()).then(|| format!("Git „{name}“: {}", parts.join(", ")))
    }
}

/// States of all files below `dir` (relative to the repository root, `/`-separated, empty = the whole repository):
/// `tracked` from `git ls-files`, `changes` from [`parse_status`], `unpushed` from `git diff --name-only @{u}..HEAD`.
pub fn file_states(
    dir: &str,
    tracked: &[String],
    changes: &BTreeMap<String, GitState>,
    unpushed: &[String],
) -> BTreeMap<String, GitState> {
    let inside = |p: &str| dir.is_empty() || p == dir || p.starts_with(&format!("{dir}/"));
    let mut states: BTreeMap<String, GitState> = tracked
        .iter()
        .filter(|p| inside(p))
        .map(|p| (p.clone(), GitState::Clean))
        .collect();
    for p in unpushed.iter().filter(|p| inside(p)) {
        states.insert(p.clone(), GitState::Unpushed);
    }
    for (p, s) in changes.iter().filter(|(p, _)| inside(p)) {
        states.insert(p.clone(), *s);
    }
    states
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DocMeta;

    fn notebook(id: &str, strokes: &[&str]) -> Vec<u8> {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": "Physik", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.entry("p".into()).or_default().elements = strokes
            .iter()
            .map(|s| {
                serde_json::from_value(serde_json::json!({
                    "t":"s","id":s,"pen":"BALLPOINT","c":-16777216,"w":2,"p":[0.0,0.0,0.5,10.0,10.0,0.5]
                }))
                .unwrap()
            })
            .collect();
        file.write().unwrap()
    }

    fn ids(bytes: &[u8]) -> Vec<String> {
        let file = KritzelFile::read(bytes).unwrap();
        file.pages["p"]
            .elements
            .iter()
            .filter_map(|e| e.id().map(str::to_string))
            .collect()
    }

    #[test]
    fn status_and_counts_are_read_from_git_output() {
        let out = " M Physik/a.kritzel\0?? Physik/neu.md\0UU Physik/b.kritzel\0R  Physik/c.kritzel\0Physik/alt.kritzel\0";
        let states = parse_status(out);
        assert_eq!(states["Physik/a.kritzel"], GitState::Changed);
        assert_eq!(states["Physik/neu.md"], GitState::Changed);
        assert_eq!(states["Physik/b.kritzel"], GitState::Conflict);
        assert_eq!(states["Physik/c.kritzel"], GitState::Changed);
        assert!(!states.contains_key("Physik/alt.kritzel"));
        assert_eq!(parse_ahead_behind("3\t1\n"), Some((3, 1)));
        assert_eq!(parse_ahead_behind("fatal: no upstream"), None);
        let all = file_states(
            "Physik",
            &[
                "Physik/a.kritzel".into(),
                "Physik/d.kritzel".into(),
                "Mathe/x.kritzel".into(),
            ],
            &states,
            &["Physik/d.kritzel".into()],
        );
        assert_eq!(all["Physik/d.kritzel"], GitState::Unpushed);
        assert_eq!(all["Physik/a.kritzel"], GitState::Changed);
        assert!(!all.contains_key("Mathe/x.kritzel"));
        assert_eq!(
            commit_message(&["a/1.kritzel".into(), "2.md".into(), "3".into(), "4".into()]),
            "Kritzel: 1.kritzel, 2.md, 3 (+1)"
        );
    }

    #[test]
    fn the_history_is_read_and_an_old_version_becomes_a_marked_copy() {
        let log = "abcdef1234\x1f1700000000\x1fKritzel: n.kritzel\x1e\n1234567abc\x1f1600000000\x1fStart\x1e\n";
        let versions = parse_log(log);
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].time, 1_700_000_000_000);
        assert_eq!(versions[1].subject, "Start");
        let old = mark_version(&notebook("n1", &["a"]), "n1", 16, "12.12. 10.41").unwrap();
        let file = KritzelFile::read(&old).unwrap();
        assert_eq!(file.meta.title, "Physik (Fassung 12.12. 10.41)");
        assert_eq!(crate::conflict::conflict_of(&file.meta), "n1");
        assert_eq!(file.meta.id, "10");
    }

    #[test]
    fn notebooks_changed_on_both_sides_merge_element_by_element() {
        let base = notebook("n1", &["a"]);
        let ours = notebook("n1", &["a", "here"]);
        let theirs = notebook("n1", &["a", "there"]);
        let r = resolve(
            "Physik/n.kritzel",
            Some(&base),
            Some(&ours),
            Some(&theirs),
            1,
            "13.12. 10.41",
        );
        assert!(r.merged && r.copy.is_none());
        let merged = ids(&r.keep.unwrap());
        assert!(merged.contains(&"here".to_string()) && merged.contains(&"there".to_string()));
    }

    #[test]
    fn what_cannot_be_merged_survives_as_a_conflict_copy() {
        // No common base (added on both sides): ours stays, theirs becomes a marked copy.
        let ours = notebook("n1", &["here"]);
        let theirs = notebook("n1", &["there"]);
        let r = resolve(
            "Physik/n.kritzel",
            None,
            Some(&ours),
            Some(&theirs),
            255,
            "13.12. 10.41",
        );
        assert!(!r.merged);
        assert_eq!(ids(&r.keep.unwrap()), ["here"]);
        let (name, copy) = r.copy.unwrap();
        assert_eq!(name, "n (Konflikt 13.12. 10.41).kritzel");
        let copy = KritzelFile::read(&copy).unwrap();
        assert_eq!(copy.meta.id, "ff");
        assert_eq!(crate::conflict::conflict_of(&copy.meta), "n1");
        // Other files: ours in place, theirs next to it.
        let r = resolve("Physik/n.md", Some(b"a"), Some(b"b"), Some(b"c"), 1, "x");
        assert_eq!(r.keep.as_deref(), Some(&b"b"[..]));
        assert_eq!(r.copy, Some(("n (Konflikt x).md".into(), b"c".to_vec())));
        // Deleted here, changed there: the changed one stays.
        let r = resolve("n.md", Some(b"a"), None, Some(b"c"), 1, "x");
        assert_eq!(r.keep.as_deref(), Some(&b"c"[..]));
    }
}
