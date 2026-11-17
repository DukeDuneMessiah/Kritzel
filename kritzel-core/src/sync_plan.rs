//! Per-notebook sync procedure without network, ported from the legacy Android `SyncManager.syncDoc`,
//! `checkBeforeOpenBlocking` and the conflict handling when uploading (`uploadWinning`). The host executes the steps
//! (download, save a copy, upload) and reports intermediate results back. Planning has two stages because a conflict
//! can only be decided after loading the remote version: [`plan_doc`] → if needed [`resolve_peek`].

use crate::sync_decision::{self, Action, Conflict, Remote};
use crate::sync_state::{RemoteItem, SyncInfo};

/// Message when an open notebook cannot be synced because the PC has changed it too.
pub const CONFLICT_OPEN_MSG: &str =
    "Das Heft wurde inzwischen auch auf dem PC geändert. Bitte das Heft schliessen und abgleichen (Konflikt-Kopie wird gesichert).";

/// How often uploading is retried on "file changed in the meantime" (HTTP 412).
pub const UPLOAD_ATTEMPTS: u32 = 3;

/// Notebook header of the remote version (`doc.json`): ID and modification state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteStand {
    pub id: String,
    pub modified: i64,
}

/// Reads `id` and `modified` from the `doc.json` of a downloaded remote version (legacy Android `peekRemote`).
/// `None` if one is missing or the text is not JSON.
pub fn peek_stand(doc_json: &str) -> Option<RemoteStand> {
    let v: serde_json::Value = serde_json::from_str(doc_json).ok()?;
    Some(RemoteStand {
        id: v.get("id")?.as_str()?.to_string(),
        modified: v.get("modified")?.as_i64()?,
    })
}

/// Inputs for one notebook.
#[derive(Clone, Debug)]
pub struct DocInput<'a> {
    pub id: &'a str,
    /// Current local state (`doc.modified`).
    pub modified: i64,
    pub info: &'a SyncInfo,
    pub remote: Option<&'a RemoteItem>,
    /// Desired PDF path at the provider.
    pub pdf_path: &'a str,
    /// The notebook is open in the editor: never download or replace, only upload.
    pub keep_local: bool,
    /// "Load the newer one, save mine as a copy": on a real conflict the remote version wins.
    pub prefer_remote: bool,
}

/// Why the remote version must be loaded before the decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peek {
    /// The notebook is open and the remote version has changed.
    OpenDoc,
    /// Both sides reported changes.
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing to do.
    Nothing,
    /// Upload the local version (with `If-Match`, see [`UploadRetry`]).
    UploadWinning,
    /// Load and take over the remote version (not replaced if the notebook was opened in the meantime).
    Download,
    /// Load the remote version and decide with [`resolve_peek`].
    FetchAndPeek(Peek),
    /// Only the PDF name has changed: rename, otherwise upload again.
    RenamePdfOrUpload,
}

/// Result of [`plan_doc`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPlan {
    /// Timestamp/hash changed, the content did not: update the sync notes (`info.with_remote(remote)`).
    pub refresh_state: bool,
    pub local_changed: bool,
    pub remote_state: Option<Remote>,
    /// Hint for the error log ("Abgleich-Diagnose", sync diagnostics), otherwise `None`.
    pub diag: Option<&'static str>,
    pub step: Step,
}

/// First stage: decides what to do based on the sync notes and the remote state.
pub fn plan_doc(i: &DocInput) -> DocPlan {
    let local_changed = i.modified > i.info.synced_local_modified;
    let remote_state = i.remote.map(|r| i.info.remote_state(r));
    let action = sync_decision::decide(i.info.kritzel_id.is_some(), local_changed, remote_state);
    let refresh_state = i.remote.is_some_and(|r| {
        sync_decision::needs_refresh(
            remote_state,
            r.hash.as_deref(),
            i.info.remote_hash.as_deref(),
        )
    });
    let diag = match remote_state {
        Some(Remote::SameNewStamp) => {
            Some("Fernfassung: nur Zeitstempel anders, Inhalt gleich (kein Konflikt)")
        }
        Some(Remote::Unsure) => {
            Some("Fernfassung geändert, alter Eintrag ohne Hash (Inhalt unklar)")
        }
        _ => None,
    };
    let step = if i.keep_local && sync_decision::is_changed(remote_state) {
        Step::FetchAndPeek(Peek::OpenDoc)
    } else {
        match action {
            Action::Upload => Step::UploadWinning,
            Action::Download => Step::Download,
            Action::Conflict => Step::FetchAndPeek(Peek::Conflict),
            Action::Nothing => {
                let renamed = i.info.pdf_path.as_deref().is_some_and(|p| p != i.pdf_path);
                if renamed {
                    Step::RenamePdfOrUpload
                } else {
                    Step::Nothing
                }
            }
        }
    };
    DocPlan {
        refresh_state,
        local_changed,
        remote_state,
        diag,
        step,
    }
}

/// Decision after loading the remote version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Upload the local version (no real conflict).
    UploadWinning,
    /// Save the remote version as the copy "… (PC, Konflikt …)", then upload the local one (the tablet wins).
    SaveRemoteCopyThenUpload,
    /// Save the local version as the copy "… (lokal, Konflikt …)", then take over the remote version.
    SaveLocalCopyThenTakeRemote,
    /// Notebook open, but only the PC changed it (or the file is unreadable): do nothing, report [`CONFLICT_OPEN_MSG`].
    ReportOpenConflict,
    /// Notebook open, no real conflict, nothing changed locally: only update the sync notes with the remote state.
    StateWithRemote,
    /// The file at the provider belongs to another notebook: take over nothing, report an error.
    OtherDocument,
}

/// Second stage: `stand` is the header of the loaded remote version (`None` = unreadable).
pub fn resolve_peek(
    purpose: Peek,
    i: &DocInput,
    local_changed: bool,
    stand: Option<&RemoteStand>,
) -> (Resolution, Conflict) {
    let own = stand.filter(|s| s.id == i.id);
    match purpose {
        Peek::OpenDoc => {
            let verdict = sync_decision::conflict(
                own.map(|s| s.modified),
                i.modified,
                i.info.synced_local_modified,
            );
            let res = if verdict == Conflict::Real {
                if !local_changed || own.is_none() {
                    Resolution::ReportOpenConflict
                } else {
                    Resolution::SaveRemoteCopyThenUpload
                }
            } else if local_changed {
                Resolution::UploadWinning
            } else {
                Resolution::StateWithRemote
            };
            (res, verdict)
        }
        Peek::Conflict => {
            if stand.is_some_and(|s| s.id != i.id) {
                return (Resolution::OtherDocument, Conflict::Real);
            }
            let verdict = sync_decision::conflict(
                stand.map(|s| s.modified),
                i.modified,
                i.info.synced_local_modified,
            );
            let res = match (verdict, i.prefer_remote) {
                (Conflict::Real, false) => Resolution::SaveRemoteCopyThenUpload,
                (Conflict::Real, true) => Resolution::SaveLocalCopyThenTakeRemote,
                _ => Resolution::UploadWinning,
            };
            (res, verdict)
        }
    }
}

/// After "file changed in the meantime" (HTTP 412) when uploading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadRetry {
    /// The file was deleted in the meantime: create it new without `If-Match`.
    CreateAgain,
    /// The remote version has a real state of its own: save it as a copy, then upload again.
    SaveCopyThenRetry,
    /// No real conflict: just upload again (with the new eTag).
    Retry,
    /// The file belongs to another notebook: abort.
    OtherDocument,
}

/// Decision after 412. `now_exists`: does the file still exist? `stand`: header of the newly loaded version.
/// `local_now`: current local state.
pub fn after_precondition_failed(
    doc_id: &str,
    now_exists: bool,
    stand: Option<&RemoteStand>,
    local_now: i64,
    synced_local_modified: i64,
) -> UploadRetry {
    if !now_exists {
        return UploadRetry::CreateAgain;
    }
    if stand.is_some_and(|s| s.id != doc_id) {
        return UploadRetry::OtherDocument;
    }
    match sync_decision::conflict(stand.map(|s| s.modified), local_now, synced_local_modified) {
        Conflict::Real => UploadRetry::SaveCopyThenRetry,
        _ => UploadRetry::Retry,
    }
}

// ---------- Check before opening ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenVerdict {
    /// Open without asking.
    Open,
    /// The provider has a newer version and nothing is unsaved locally: load first, then open.
    LoadNewer,
    /// Both sides have their own new states: ask.
    Ask,
}

/// What the check before opening knows.
#[derive(Clone, Debug)]
pub struct OpenCheck<'a> {
    pub connected: bool,
    pub internet: bool,
    /// A sync is currently running.
    pub sync_running: bool,
    pub info: Option<&'a SyncInfo>,
    pub ignored: bool,
    pub local_modified: Option<i64>,
    /// Entry of the file at the provider (a single request).
    pub remote: Option<&'a RemoteItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenStep {
    Done(OpenVerdict),
    /// Both sides seem changed: load the remote version and decide with [`open_verdict_after_peek`].
    FetchAndPeek,
}

/// First stage of the check before opening. It must never prevent opening: when in doubt, `Open`.
pub fn check_before_open(c: &OpenCheck) -> OpenStep {
    use OpenStep::Done;
    if !c.connected || !c.internet || c.sync_running {
        return Done(OpenVerdict::Open);
    }
    let Some(info) = c.info.filter(|i| i.kritzel_id.is_some() && !c.ignored) else {
        return Done(OpenVerdict::Open);
    };
    let (Some(local), Some(remote)) = (c.local_modified, c.remote) else {
        return Done(OpenVerdict::Open);
    };
    if !sync_decision::is_changed(Some(info.remote_state(remote))) {
        return Done(OpenVerdict::Open);
    }
    if local <= info.synced_local_modified {
        return Done(OpenVerdict::LoadNewer);
    }
    OpenStep::FetchAndPeek
}

/// Second stage: `Ask` only on a real conflict.
pub fn open_verdict_after_peek(
    doc_id: &str,
    stand: Option<&RemoteStand>,
    local_modified: i64,
    synced_local_modified: i64,
) -> (OpenVerdict, Conflict) {
    let own = stand.filter(|s| s.id == doc_id).map(|s| s.modified);
    let verdict = sync_decision::conflict(own, local_modified, synced_local_modified);
    (
        if verdict == Conflict::Real {
            OpenVerdict::Ask
        } else {
            OpenVerdict::Open
        },
        verdict,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> SyncInfo {
        SyncInfo {
            kritzel_id: Some("k".into()),
            remote_modified: Some("t1".into()),
            remote_hash: Some("sha1Hash:A".into()),
            synced_local_modified: 100,
            pdf_path: Some("K/a.pdf".into()),
            ..Default::default()
        }
    }

    fn remote(modified: &str, hash: &str) -> RemoteItem {
        RemoteItem {
            id: "r".into(),
            modified: modified.into(),
            hash: Some(hash.into()),
            ..Default::default()
        }
    }

    fn input<'a>(
        info: &'a SyncInfo,
        remote: Option<&'a RemoteItem>,
        modified: i64,
    ) -> DocInput<'a> {
        DocInput {
            id: "d",
            modified,
            info,
            remote,
            pdf_path: "K/a.pdf",
            keep_local: false,
            prefer_remote: false,
        }
    }

    #[test]
    fn peek_reads_id_and_modified_only_when_both_exist() {
        assert_eq!(
            peek_stand(r#"{"id":"d","modified":5,"x":1}"#),
            Some(RemoteStand {
                id: "d".into(),
                modified: 5
            })
        );
        assert_eq!(peek_stand(r#"{"id":"d"}"#), None);
        assert_eq!(peek_stand("kaputt"), None);
    }

    #[test]
    fn plain_decisions_follow_the_table() {
        let i = info();
        let same = remote("t1", "sha1Hash:A");
        assert_eq!(plan_doc(&input(&i, Some(&same), 100)).step, Step::Nothing);
        assert_eq!(
            plan_doc(&input(&i, Some(&same), 200)).step,
            Step::UploadWinning
        );
        let newer = remote("t2", "sha1Hash:B");
        assert_eq!(plan_doc(&input(&i, Some(&newer), 100)).step, Step::Download);
        assert_eq!(
            plan_doc(&input(&i, Some(&newer), 200)).step,
            Step::FetchAndPeek(Peek::Conflict)
        );
        assert_eq!(
            plan_doc(&input(&i, None, 200)).step,
            Step::UploadWinning,
            "keine Fernfassung, lokal geändert"
        );
        assert_eq!(plan_doc(&input(&i, None, 100)).step, Step::Nothing);
        let fresh = SyncInfo::default();
        assert_eq!(
            plan_doc(&input(&fresh, None, 0)).step,
            Step::UploadWinning,
            "nie hochgeladen"
        );
    }

    #[test]
    fn a_new_stamp_with_same_content_only_refreshes_the_state() {
        let i = info();
        let stamped = remote("t9", "sha1Hash:A");
        let p = plan_doc(&input(&i, Some(&stamped), 100));
        assert!(p.refresh_state && p.step == Step::Nothing);
        assert!(p.diag.unwrap().contains("nur Zeitstempel"));
        let old = SyncInfo {
            remote_hash: None,
            ..info()
        };
        let p = plan_doc(&input(&old, Some(&remote("t2", "sha1Hash:A")), 100));
        assert_eq!(p.remote_state, Some(Remote::Unsure));
        assert!(p.diag.unwrap().contains("ohne Hash") && p.step == Step::Download);
    }

    #[test]
    fn a_renamed_pdf_is_noticed_when_nothing_else_changed() {
        let i = info();
        let same = remote("t1", "sha1Hash:A");
        let mut inp = input(&i, Some(&same), 100);
        inp.pdf_path = "K/neu.pdf";
        assert_eq!(plan_doc(&inp).step, Step::RenamePdfOrUpload);
        let none = SyncInfo {
            pdf_path: None,
            ..info()
        };
        let mut inp2 = input(&none, Some(&same), 100);
        inp2.pdf_path = "K/neu.pdf";
        assert_eq!(plan_doc(&inp2).step, Step::Nothing);
    }

    #[test]
    fn an_open_notebook_is_never_replaced() {
        let i = info();
        let newer = remote("t2", "sha1Hash:B");
        let mut inp = input(&i, Some(&newer), 100);
        inp.keep_local = true;
        assert_eq!(
            plan_doc(&inp).step,
            Step::FetchAndPeek(Peek::OpenDoc),
            "auch ohne lokale Änderung"
        );
        // Only the PC changed it: upload nothing, report an error.
        let stand = RemoteStand {
            id: "d".into(),
            modified: 150,
        };
        assert_eq!(
            resolve_peek(Peek::OpenDoc, &inp, false, Some(&stand)).0,
            Resolution::ReportOpenConflict
        );
        // Both sides changed: the tablet wins, the PC version as a copy.
        assert_eq!(
            resolve_peek(Peek::OpenDoc, &inp, true, Some(&stand)).0,
            Resolution::SaveRemoteCopyThenUpload
        );
        // The remote version has the remembered state: no conflict.
        let old = RemoteStand {
            id: "d".into(),
            modified: 100,
        };
        assert_eq!(
            resolve_peek(Peek::OpenDoc, &inp, true, Some(&old)).0,
            Resolution::UploadWinning
        );
        assert_eq!(
            resolve_peek(Peek::OpenDoc, &inp, false, Some(&old)).0,
            Resolution::StateWithRemote
        );
        // Unreadable or foreign notebook: like a conflict, without uploading.
        assert_eq!(
            resolve_peek(Peek::OpenDoc, &inp, true, None).0,
            Resolution::ReportOpenConflict
        );
        let other = RemoteStand {
            id: "x".into(),
            modified: 150,
        };
        assert_eq!(
            resolve_peek(Peek::OpenDoc, &inp, true, Some(&other)).0,
            Resolution::ReportOpenConflict
        );
    }

    #[test]
    fn a_real_conflict_keeps_both_sides_and_the_choice_decides_the_winner() {
        let i = info();
        let newer = remote("t2", "sha1Hash:B");
        let mut inp = input(&i, Some(&newer), 200);
        let stand = RemoteStand {
            id: "d".into(),
            modified: 150,
        };
        assert_eq!(
            resolve_peek(Peek::Conflict, &inp, true, Some(&stand)),
            (Resolution::SaveRemoteCopyThenUpload, Conflict::Real)
        );
        inp.prefer_remote = true;
        assert_eq!(
            resolve_peek(Peek::Conflict, &inp, true, Some(&stand)).0,
            Resolution::SaveLocalCopyThenTakeRemote
        );
        // Remote version = today's local state (the response was lost) or the remembered state: no conflict.
        let same_local = RemoteStand {
            id: "d".into(),
            modified: 200,
        };
        assert_eq!(
            resolve_peek(Peek::Conflict, &inp, true, Some(&same_local)),
            (Resolution::UploadWinning, Conflict::SameAsLocal)
        );
        let synced = RemoteStand {
            id: "d".into(),
            modified: 100,
        };
        assert_eq!(
            resolve_peek(Peek::Conflict, &inp, true, Some(&synced)).1,
            Conflict::SameAsSynced
        );
        // Unreadable counts as a real conflict, never overwrite silently.
        assert_eq!(
            resolve_peek(Peek::Conflict, &inp, true, None).1,
            Conflict::Real
        );
        let other = RemoteStand {
            id: "x".into(),
            modified: 1,
        };
        assert_eq!(
            resolve_peek(Peek::Conflict, &inp, true, Some(&other)).0,
            Resolution::OtherDocument
        );
    }

    #[test]
    fn a_failed_precondition_on_upload_is_checked_again() {
        assert_eq!(
            after_precondition_failed("d", false, None, 200, 100),
            UploadRetry::CreateAgain
        );
        let own = RemoteStand {
            id: "d".into(),
            modified: 150,
        };
        assert_eq!(
            after_precondition_failed("d", true, Some(&own), 200, 100),
            UploadRetry::SaveCopyThenRetry
        );
        let synced = RemoteStand {
            id: "d".into(),
            modified: 100,
        };
        assert_eq!(
            after_precondition_failed("d", true, Some(&synced), 200, 100),
            UploadRetry::Retry
        );
        let other = RemoteStand {
            id: "x".into(),
            modified: 1,
        };
        assert_eq!(
            after_precondition_failed("d", true, Some(&other), 200, 100),
            UploadRetry::OtherDocument
        );
        assert_eq!(
            after_precondition_failed("d", true, None, 200, 100),
            UploadRetry::SaveCopyThenRetry
        );
        assert_eq!(UPLOAD_ATTEMPTS, 3);
    }

    #[test]
    fn opening_never_gets_blocked_by_the_check() {
        let i = info();
        let newer = remote("t2", "sha1Hash:B");
        let base = OpenCheck {
            connected: true,
            internet: true,
            sync_running: false,
            info: Some(&i),
            ignored: false,
            local_modified: Some(100),
            remote: Some(&newer),
        };
        assert_eq!(
            check_before_open(&base),
            OpenStep::Done(OpenVerdict::LoadNewer)
        );
        let both = OpenCheck {
            local_modified: Some(200),
            ..base.clone()
        };
        assert_eq!(check_before_open(&both), OpenStep::FetchAndPeek);
        for off in [
            OpenCheck {
                connected: false,
                ..both.clone()
            },
            OpenCheck {
                internet: false,
                ..both.clone()
            },
            OpenCheck {
                sync_running: true,
                ..both.clone()
            },
            OpenCheck {
                info: None,
                ..both.clone()
            },
            OpenCheck {
                ignored: true,
                ..both.clone()
            },
            OpenCheck {
                local_modified: None,
                ..both.clone()
            },
            OpenCheck {
                remote: None,
                ..both.clone()
            },
        ] {
            assert_eq!(check_before_open(&off), OpenStep::Done(OpenVerdict::Open));
        }
        let never = SyncInfo {
            kritzel_id: None,
            ..info()
        };
        assert_eq!(
            check_before_open(&OpenCheck {
                info: Some(&never),
                ..both.clone()
            }),
            OpenStep::Done(OpenVerdict::Open)
        );
        let same = remote("t1", "sha1Hash:A");
        assert_eq!(
            check_before_open(&OpenCheck {
                remote: Some(&same),
                ..both
            }),
            OpenStep::Done(OpenVerdict::Open)
        );
        let stand = RemoteStand {
            id: "d".into(),
            modified: 150,
        };
        assert_eq!(
            open_verdict_after_peek("d", Some(&stand), 200, 100).0,
            OpenVerdict::Ask
        );
        let old = RemoteStand {
            id: "d".into(),
            modified: 100,
        };
        assert_eq!(
            open_verdict_after_peek("d", Some(&old), 200, 100).0,
            OpenVerdict::Open
        );
        assert_eq!(
            open_verdict_after_peek("d", None, 200, 100).0,
            OpenVerdict::Ask,
            "unlesbar: nachfragen, nie still überschreiben"
        );
    }
}
