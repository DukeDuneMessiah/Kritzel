//! Per-notebook sync decision logic, ported from the legacy Android `SyncDecision.kt` (and `PdfNames`).
//! Pure rules without network and file system: providers (OneDrive, WebDAV) and the state store stay in the host.

use std::collections::{HashMap, HashSet};

/// State of the remote version compared with the last sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remote {
    /// Nothing new: timestamp (and hash) as remembered.
    Same,
    /// Same content (same hash), only the timestamp differs: update the timestamp.
    SameNewStamp,
    /// Different content (different hash; without a hash from the provider: different timestamp).
    Changed,
    /// Old entry without a hash and a different timestamp: counts as changed, check when in doubt.
    Unsure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Upload,
    Download,
    Conflict,
}

/// Kind of hash ("sha1Hash" from "sha1Hash:ABC").
pub fn hash_kind(hash: Option<&str>) -> Option<&str> {
    hash.map(|h| h.split(':').next().unwrap_or(h))
}

/// Compares the remote version with the remembered state by content (hash) instead of timestamp.
pub fn remote(
    remote_hash: Option<&str>,
    remote_modified: &str,
    known_hash: Option<&str>,
    known_modified: Option<&str>,
) -> Remote {
    let same_stamp = Some(remote_modified) == known_modified;
    match (remote_hash, known_hash) {
        (Some(r), Some(k)) if hash_kind(Some(r)) == hash_kind(Some(k)) => {
            if r != k {
                Remote::Changed
            } else if same_stamp {
                Remote::Same
            } else {
                Remote::SameNewStamp
            }
        }
        (Some(_), _) => {
            if same_stamp {
                Remote::Same
            } else {
                Remote::Unsure
            }
        }
        (None, _) => {
            if same_stamp {
                Remote::Same
            } else {
                Remote::Changed
            }
        }
    }
}

pub fn is_changed(r: Option<Remote>) -> bool {
    matches!(r, Some(Remote::Changed | Remote::Unsure))
}

/// `local_changed`: local change since the last sync. `remote == None`: no remote version.
pub fn decide(ever_uploaded: bool, local_changed: bool, remote: Option<Remote>) -> Action {
    if remote.is_none() {
        return if !ever_uploaded || local_changed {
            Action::Upload
        } else {
            Action::Nothing
        };
    }
    match (local_changed, is_changed(remote)) {
        (true, false) => Action::Upload,
        (false, true) => Action::Download,
        (true, true) => Action::Conflict,
        _ => Action::Nothing,
    }
}

/// Does the entry only need to be updated (add timestamp/hash)?
pub fn needs_refresh(
    r: Option<Remote>,
    remote_hash: Option<&str>,
    known_hash: Option<&str>,
) -> bool {
    r == Some(Remote::SameNewStamp)
        || (r == Some(Remote::Same)
            && remote_hash.is_some()
            && hash_kind(remote_hash) != hash_kind(known_hash))
}

/// Result of the check when changes are reported both locally and at the provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// The remote version has the state of the last sync: no real conflict, upload the local version.
    SameAsSynced,
    /// The remote version already has today's local state: no conflict.
    SameAsLocal,
    /// Both sides have their own (or an unknown) state: conflict copy, never overwrite silently.
    Real,
}

pub fn conflict(
    remote_doc_modified: Option<i64>,
    local_modified: i64,
    synced_local_modified: i64,
) -> Conflict {
    match remote_doc_modified {
        None => Conflict::Real,
        Some(r) if r == local_modified => Conflict::SameAsLocal,
        Some(r) if synced_local_modified > 0 && r == synced_local_modified => {
            Conflict::SameAsSynced
        }
        Some(_) => Conflict::Real,
    }
}

/// Symbol at the start of the PDF file name for notebooks in an unresolved conflict.
pub const PDF_MARK: &str = "\u{26A0} ";

pub struct PdfDoc<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub folder: &'a str,
    pub created: i64,
}

pub fn sanitize_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|#%~&{}".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    if s.chars().count() > 80 {
        s.chars()
            .take(80)
            .collect::<String>()
            .trim_end_matches(['.', ' '])
            .to_string()
    } else {
        s.to_string()
    }
}

/// Unique PDF paths per notebook; equal names get a number. `marked` = notebooks in conflict (symbol in front).
pub fn pdf_paths(docs: &[PdfDoc], marked: &HashSet<String>, root: &str) -> HashMap<String, String> {
    let mut sorted: Vec<&PdfDoc> = docs.iter().collect();
    sorted.sort_by_key(|d| d.created);
    let mut used = HashSet::new();
    let mut result = HashMap::new();
    for d in sorted {
        let folder: Vec<String> = d
            .folder
            .split('/')
            .map(sanitize_name)
            .filter(|p| !p.is_empty())
            .collect();
        let dir = if folder.is_empty() {
            root.to_string()
        } else {
            format!("{root}/{}", folder.join("/"))
        };
        let title = match sanitize_name(d.title) {
            t if t.is_empty() => "Ohne Titel".to_string(),
            t => t,
        };
        let mut base = title.clone();
        let mut n = 2;
        while !used.insert(format!("{dir}/{base}").to_lowercase()) {
            base = format!("{title} ({n})");
            n += 1;
        }
        let shown = if marked.contains(d.id) && !base.starts_with(PDF_MARK.trim()) {
            format!("{PDF_MARK}{base}")
        } else {
            base
        };
        result.insert(d.id.to_string(), format!("{dir}/{shown}.pdf"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_compares_by_hash_when_possible() {
        let r = |rh, rm, kh, km| remote(rh, rm, kh, km);
        assert_eq!(
            r(Some("sha1Hash:A"), "t2", Some("sha1Hash:A"), Some("t1")),
            Remote::SameNewStamp
        );
        assert_eq!(
            r(Some("sha1Hash:A"), "t1", Some("sha1Hash:A"), Some("t1")),
            Remote::Same
        );
        assert_eq!(
            r(Some("sha1Hash:B"), "t1", Some("sha1Hash:A"), Some("t1")),
            Remote::Changed
        );
        assert_eq!(
            r(Some("sha1Hash:A"), "t2", None, Some("t1")),
            Remote::Unsure
        );
        assert_eq!(r(Some("sha1Hash:A"), "t1", None, Some("t1")), Remote::Same);
        assert_eq!(
            r(Some("quickXor:A"), "t2", Some("sha1Hash:A"), Some("t1")),
            Remote::Unsure
        );
        assert_eq!(r(None, "t2", None, Some("t1")), Remote::Changed);
        assert_eq!(r(None, "t1", Some("sha1Hash:A"), Some("t1")), Remote::Same);
    }

    #[test]
    fn decisions_follow_the_table() {
        use Action::*;
        assert_eq!(decide(false, false, None), Upload);
        assert_eq!(decide(true, false, None), Nothing);
        assert_eq!(decide(true, true, None), Upload);
        assert_eq!(decide(true, true, Some(Remote::Same)), Upload);
        assert_eq!(decide(true, false, Some(Remote::Changed)), Download);
        assert_eq!(decide(true, false, Some(Remote::Unsure)), Download);
        assert_eq!(decide(true, true, Some(Remote::Changed)), Conflict);
        assert_eq!(decide(true, false, Some(Remote::SameNewStamp)), Nothing);
        assert!(needs_refresh(Some(Remote::SameNewStamp), None, None));
        assert!(needs_refresh(Some(Remote::Same), Some("sha1Hash:A"), None));
        assert!(!needs_refresh(
            Some(Remote::Same),
            Some("sha1Hash:A"),
            Some("sha1Hash:B")
        ));
    }

    #[test]
    fn conflict_is_real_unless_a_side_is_known_old() {
        assert_eq!(conflict(None, 5, 3), Conflict::Real);
        assert_eq!(conflict(Some(5), 5, 3), Conflict::SameAsLocal);
        assert_eq!(conflict(Some(3), 5, 3), Conflict::SameAsSynced);
        assert_eq!(conflict(Some(0), 5, 0), Conflict::Real);
        assert_eq!(conflict(Some(4), 5, 3), Conflict::Real);
    }

    #[test]
    fn pdf_paths_are_unique_and_mark_conflicts() {
        let docs = [
            PdfDoc {
                id: "b",
                title: "Serie: 1",
                folder: "Mathe/A?",
                created: 2,
            },
            PdfDoc {
                id: "a",
                title: "Serie_ 1",
                folder: "Mathe/A_",
                created: 1,
            },
            PdfDoc {
                id: "c",
                title: "  ",
                folder: "",
                created: 3,
            },
        ];
        let marked: HashSet<String> = ["b".to_string()].into();
        let p = pdf_paths(&docs, &marked, "Kritzel");
        assert_eq!(p["a"], "Kritzel/Mathe/A_/Serie_ 1.pdf");
        assert_eq!(p["b"], "Kritzel/Mathe/A_/\u{26A0} Serie_ 1 (2).pdf");
        assert_eq!(p["c"], "Kritzel/Ohne Titel.pdf");
    }
}
