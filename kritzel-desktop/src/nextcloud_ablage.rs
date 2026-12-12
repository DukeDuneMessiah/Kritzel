//! Nextcloud storage location (host part): a subject that lives directly in Nextcloud. Kritzel keeps a local copy of
//! the Nextcloud folder (with the same subfolders and file names as on the PC) and syncs it file by file, without the
//! Nextcloud client. Meant for the new Android app and later the iPad; on the PC it also works without a client.
//!
//! Rules in the core (`kritzel_core::folder_sync`), WebDAV in `nextcloud_host.rs`, flow in `docs/NEXTCLOUD.md`.
//! Everything
//! runs in its own thread; within a frame the app only checks the channel. While a notebook is open, sync rests like
//! the OneDrive sync (spares the pen path) and never touches the open file.

use crate::nextcloud_host as nch;
use crate::onedrive_host::{UploadError, debug_log};
use kritzel_core::folder_sync::{self as plan_rules, Known, LocalFile, RemoteFile, Snapshot, Step};
use kritzel_core::notebook_locations::{NotebookLocation, RemoteFolder};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Bookmark key for the ETag of the whole folder (starts with ".", so never a synced path).
const ROOT_KEY: &str = ".";
/// Files stored here that were deleted in Nextcloud (instead of deleting them right away).
const DELETED_DIR: &str = ".geloescht";
/// Files in `.geloescht/` are removed for good after this many days (counted from when the sync put them there).
const DELETED_KEEP_DAYS: u64 = 30;

fn base_dir() -> Option<PathBuf> {
    crate::config_path().and_then(|p| p.parent().map(|d| d.join("nextcloud-ablagen")))
}

/// Local copy of a Nextcloud storage location: `<Konfiguration>/nextcloud-ablagen/<Kennung>/<Name>`.
pub fn mirror_dir(location_id: &str, name: &str) -> Option<PathBuf> {
    let name = kritzel_core::sync_decision::sanitize_name(name);
    Some(
        base_dir()?
            .join(location_id)
            .join(if name.is_empty() { "Fach".into() } else { name }),
    )
}

fn state_file(location_id: &str) -> Option<PathBuf> {
    base_dir().map(|d| d.join(format!("{location_id}.json")))
}

fn load_snapshot(location_id: &str) -> Snapshot {
    state_file(location_id)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| Snapshot::read(&t))
        .unwrap_or_default()
}

fn save_snapshot(location_id: &str, snapshot: &Snapshot) {
    let Some(file) = state_file(location_id) else {
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("json.tmp");
    if std::fs::write(&tmp, snapshot.write()).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
}

/// Result of a sync.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub downloaded: usize,
    pub uploaded: usize,
    pub deleted_local: usize,
    pub deleted_remote: usize,
    pub conflicts: Vec<String>,
    pub failed: Vec<String>,
}

impl Report {
    /// Did anything change locally (reload the library)?
    pub fn changed_local(&self) -> bool {
        self.downloaded + self.deleted_local > 0 || !self.conflicts.is_empty()
    }

    /// Short message, `None` if nothing happened.
    pub fn summary(&self, name: &str) -> Option<String> {
        let mut parts = Vec::new();
        if self.downloaded > 0 {
            parts.push(format!("{} geladen", self.downloaded));
        }
        if self.uploaded > 0 {
            parts.push(format!("{} hochgeladen", self.uploaded));
        }
        if self.deleted_local + self.deleted_remote > 0 {
            parts.push(format!(
                "{} gelöscht",
                self.deleted_local + self.deleted_remote
            ));
        }
        let mut text = if parts.is_empty() {
            String::new()
        } else {
            format!("Nextcloud-Ablage „{name}“: {}.", parts.join(", "))
        };
        if !self.conflicts.is_empty() {
            text += &format!(
                " {} Datei(en) auf beiden Seiten geändert, die Fassung aus der Nextcloud liegt als „… (Konflikt …)“ daneben: {}.",
                self.conflicts.len(),
                self.conflicts.join(", ")
            );
        }
        if !self.failed.is_empty() {
            text += &format!(" Fehler: {}", self.failed.join("; "));
        }
        let text = text.trim().to_owned();
        (!text.is_empty()).then_some(text)
    }
}

/// Feedback and control (the app sets them, the sync thread calls them).
pub struct Hooks<'a> {
    pub progress: &'a dyn Fn(usize, usize, &str),
    pub cancelled: &'a dyn Fn() -> bool,
    /// Path of the notebook currently open in the editor.
    pub editing: &'a dyn Fn() -> Option<PathBuf>,
    pub paused: &'a dyn Fn(bool),
}

fn wait_while_editing(hooks: &Hooks) {
    let mut announced = false;
    while (hooks.editing)().is_some() && !(hooks.cancelled)() {
        if !announced {
            (hooks.paused)(true);
            announced = true;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    if announced {
        (hooks.paused)(false);
    }
}

fn local_path(root: &Path, rel: &str) -> Result<PathBuf, String> {
    if !kritzel_core::backup::safe_path(rel) {
        return Err("Ungültiger Pfad aus der Cloud".into());
    }
    Ok(rel
        .split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part)))
}

fn dav_path(remote: &RemoteFolder, rel: &str) -> String {
    let base = remote.path.trim_matches('/');
    match (base.is_empty(), rel.is_empty()) {
        (true, _) => rel.to_owned(),
        (false, true) => base.to_owned(),
        (false, false) => format!("{base}/{rel}"),
    }
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

/// Reads the local folder (without excluded names, without following links).
fn scan_local(root: &Path) -> BTreeMap<String, LocalFile> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeMap<String, LocalFile>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if plan_rules::ignored(&name) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let child = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            if meta.is_dir() {
                out.insert(
                    child.clone(),
                    LocalFile {
                        size: 0,
                        mtime: 0,
                        folder: true,
                    },
                );
                walk(&entry.path(), &child, out);
            } else {
                out.insert(
                    child,
                    LocalFile {
                        size: meta.len(),
                        mtime: mtime_ms(&meta),
                        folder: false,
                    },
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

/// Reads the Nextcloud folder. Subfolders whose ETag has not changed since the last sync come from the
/// bookmarks (no call). Also returns the ETag of the whole folder.
fn scan_remote(
    account: &nch::Account,
    remote: &RemoteFolder,
    known: &Snapshot,
) -> Result<(BTreeMap<String, RemoteFile>, String), String> {
    let root = nch::dav_stat(account, &remote.path)?
        .ok_or_else(|| format!("Der Ordner „{}“ fehlt in der Nextcloud.", remote.path))?;
    let root_etag = root.etag.unwrap_or_default();
    // Nothing changed since the last sync: a single request.
    if !root_etag.is_empty()
        && known
            .entries
            .get(ROOT_KEY)
            .is_some_and(|k| k.etag == root_etag)
    {
        let all = known
            .entries
            .iter()
            .filter(|(p, _)| p.as_str() != ROOT_KEY)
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
            .collect();
        return Ok((all, root_etag));
    }
    fn walk(
        account: &nch::Account,
        remote: &RemoteFolder,
        rel: &str,
        known: &Snapshot,
        out: &mut BTreeMap<String, RemoteFile>,
    ) -> Result<(), String> {
        let Some(children) = nch::dav_children(account, &dav_path(remote, rel))? else {
            return Ok(());
        };
        for child in children {
            let name = child.item.name.clone();
            if plan_rules::ignored(&name)
                || !kritzel_core::backup::safe_path(&name)
                || name.contains('/')
            {
                continue;
            }
            let path = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            let file = RemoteFile {
                etag: child.item.etag.clone().unwrap_or_default(),
                size: child.item.size.max(0) as u64,
                folder: child.item.is_folder,
                id: child.item.id.clone(),
            };
            if file.folder {
                let unchanged = !file.etag.is_empty()
                    && known
                        .entries
                        .get(&path)
                        .is_some_and(|k| k.folder && k.etag == file.etag);
                if unchanged {
                    out.extend(plan_rules::unchanged_subtree(known, &path));
                } else {
                    walk(account, remote, &path, known, out)?;
                }
            }
            out.insert(path, file);
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(account, remote, "", known, &mut out)?;
    Ok((out, root_etag))
}

fn stamp() -> String {
    crate::onedrive_host::local_label(crate::library::now_ms()).replace(':', ".")
}

/// Store the Nextcloud version as a conflict copy next to `local`. Notebooks get their own ID and the
/// reference to the original, so the library lets them be resolved like any conflict copy.
fn save_conflict_copy(account: &nch::Account, dav: &str, local: &Path) -> Result<PathBuf, String> {
    let name = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = stamp();
    let mut copy = local.with_file_name(plan_rules::conflict_name(&name, &stamp));
    let mut n = 2;
    while copy.exists() {
        copy = local.with_file_name(plan_rules::conflict_name(&name, &format!("{stamp} {n}")));
        n += 1;
    }
    nch::dav_download(account, dav, &copy)?;
    if name.ends_with(".kritzel") {
        mark_conflict(&copy, local, &stamp)?;
    }
    Ok(copy)
}

/// Turns the downloaded version of a notebook into a Kritzel conflict copy (new ID, `conflict.of`).
fn mark_conflict(copy: &Path, original: &Path, stamp: &str) -> Result<(), String> {
    let original_id = kritzel_core::storage::read_archive_meta(original)
        .map(|m| m.id)
        .unwrap_or_default();
    let bytes = std::fs::read(copy).map_err(|e| e.to_string())?;
    let mut file = kritzel_core::archive::KritzelFile::read(&bytes).map_err(|e| e.to_string())?;
    let now = crate::library::now_ms();
    if original_id.is_empty() || file.meta.id == original_id {
        file.meta.id = format!("{now:x}");
    }
    file.meta.title = format!("{} (Konflikt {stamp})", file.meta.title);
    if !original_id.is_empty() {
        file.meta.extra.insert(
            "conflict".into(),
            serde_json::json!({
                "of": original_id,
                "at": now,
                "reason": "Nextcloud-Ablage: Beide Seiten hatten das Heft geändert. Dies ist die Fassung aus der Nextcloud.",
            }),
        );
    }
    kritzel_core::storage::save_archive(&file, copy).map_err(|e| e.to_string())
}

fn known_local(path: &Path, etag: String, id: String) -> Known {
    let meta = std::fs::metadata(path).ok();
    Known {
        etag,
        size: meta.as_ref().map_or(0, |m| m.len()),
        mtime: meta.as_ref().map_or(0, mtime_ms),
        folder: false,
        id,
    }
}

/// Syncs a Nextcloud storage location. Errors of single files are in the report; an overall error (no connection,
/// folder missing) aborts without changing anything locally.
pub fn sync(
    account: &nch::Account,
    location: &NotebookLocation,
    remote: &RemoteFolder,
    hooks: &Hooks,
) -> Result<Report, String> {
    if remote.server.trim_end_matches('/') != account.server || remote.user != account.user_id {
        return Err(format!(
            "Die Ablage „{}“ gehört zu einem anderen Nextcloud-Konto ({}). Bitte dort anmelden.",
            location.name, remote.server
        ));
    }
    wait_while_editing(hooks);
    let root = location.parent.clone();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let mut known = load_snapshot(&location.id);
    (hooks.progress)(0, 0, "Nextcloud-Ordner lesen …");
    let (remote_files, root_etag) = scan_remote(account, remote, &known)?;
    let local_files = scan_local(&root);
    let editing_rel = |hooks: &Hooks| {
        (hooks.editing)().and_then(|p| {
            p.strip_prefix(&root)
                .ok()
                .map(|r| r.to_string_lossy().replace('\\', "/"))
        })
    };
    let open = editing_rel(hooks);
    let steps = plan_rules::plan(&local_files, &remote_files, &known, &|p| {
        Some(p) == open.as_deref()
    });
    let mut report = Report::default();
    let mut remote_touched = false;
    let total = steps.len();
    for (index, step) in steps.iter().enumerate() {
        wait_while_editing(hooks);
        if (hooks.cancelled)() {
            report.failed.push("abgebrochen".into());
            break;
        }
        let rel = step.path().to_owned();
        // Opened in the meantime: do not touch, next sync.
        if editing_rel(hooks).as_deref() == Some(rel.as_str()) {
            continue;
        }
        (hooks.progress)(index, total, &rel);
        let Ok(local) = local_path(&root, &rel) else {
            report
                .failed
                .push(format!("{rel}: Ungültiger Pfad aus der Cloud"));
            continue;
        };
        let dav = dav_path(remote, &rel);
        let r = remote_files.get(&rel);
        let result: Result<(), String> = (|| {
            match step {
                Step::MakeLocalDir(_) => {
                    std::fs::create_dir_all(&local).map_err(|e| e.to_string())?;
                    known.entries.insert(
                        rel.clone(),
                        Known {
                            folder: true,
                            etag: r.map(|r| r.etag.clone()).unwrap_or_default(),
                            ..Default::default()
                        },
                    );
                }
                Step::MakeRemoteDir(_) => {
                    nch::dav_mkdir(account, &dav)?;
                    remote_touched = true;
                    known.entries.insert(
                        rel.clone(),
                        Known {
                            folder: true,
                            ..Default::default()
                        },
                    );
                }
                Step::Record(_) => {
                    known.entries.insert(
                        rel.clone(),
                        Known {
                            folder: true,
                            etag: r.map(|r| r.etag.clone()).unwrap_or_default(),
                            ..Default::default()
                        },
                    );
                }
                Step::Forget(_) => {
                    known.entries.remove(&rel);
                }
                Step::Download(_) => {
                    let r = r.ok_or("in der Nextcloud nicht mehr da")?;
                    nch::dav_download(account, &dav, &local)?;
                    known.entries.insert(
                        rel.clone(),
                        known_local(&local, r.etag.clone(), r.id.clone()),
                    );
                    report.downloaded += 1;
                }
                Step::Upload { if_match, .. } => {
                    match nch::upload_local_file(
                        account,
                        &dav,
                        &local,
                        if_match.as_deref(),
                        if_match.is_none(),
                    ) {
                        Ok(item) => {
                            remote_touched = true;
                            known.entries.insert(
                                rel.clone(),
                                known_local(&local, item.etag.unwrap_or_default(), item.id),
                            );
                            report.uploaded += 1;
                        }
                        // Changed in Nextcloud in the meantime: next sync (then as a conflict).
                        Err(UploadError::Changed) => {}
                        Err(UploadError::Other(error)) => return Err(error),
                    }
                }
                Step::Conflict { remote_etag, .. } => {
                    save_conflict_copy(account, &dav, &local)?;
                    report.conflicts.push(rel.clone());
                    match nch::upload_local_file(account, &dav, &local, Some(remote_etag), false) {
                        Ok(item) => {
                            remote_touched = true;
                            known.entries.insert(
                                rel.clone(),
                                known_local(&local, item.etag.unwrap_or_default(), item.id),
                            );
                        }
                        Err(UploadError::Changed) => {}
                        Err(UploadError::Other(error)) => return Err(error),
                    }
                }
                Step::Compare { remote_etag, .. } => {
                    let name = local
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let tmp = local.with_file_name(format!(".{name}.vergleich"));
                    nch::dav_download(account, &dav, &tmp)?;
                    let same = std::fs::read(&tmp).ok() == std::fs::read(&local).ok();
                    let _ = std::fs::remove_file(&tmp);
                    if same {
                        let id = r.map(|r| r.id.clone()).unwrap_or_default();
                        known
                            .entries
                            .insert(rel.clone(), known_local(&local, remote_etag.clone(), id));
                    } else {
                        save_conflict_copy(account, &dav, &local)?;
                        report.conflicts.push(rel.clone());
                        if let Ok(item) =
                            nch::upload_local_file(account, &dav, &local, Some(remote_etag), false)
                        {
                            remote_touched = true;
                            known.entries.insert(
                                rel.clone(),
                                known_local(&local, item.etag.unwrap_or_default(), item.id),
                            );
                        }
                    }
                }
                Step::DeleteLocal(_) => {
                    // Do not delete permanently: put it in `.geloescht/` (never synced).
                    let target = local_path(&root.join(DELETED_DIR), &rel)?;
                    if let Some(dir) = target.parent() {
                        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                    }
                    let _ = std::fs::remove_file(&target);
                    std::fs::rename(&local, &target).map_err(|e| e.to_string())?;
                    // The file keeps its old modification time; stamp the moment of deletion so that the clean-up
                    // counts the 30 days from here.
                    if let Ok(file) = std::fs::File::options().write(true).open(&target) {
                        let _ = file.set_modified(std::time::SystemTime::now());
                    }
                    known.entries.remove(&rel);
                    report.deleted_local += 1;
                }
                Step::DeleteRemote { if_match, .. } => {
                    if nch::dav_delete(account, &dav, Some(if_match))? {
                        remote_touched = true;
                        known.entries.remove(&rel);
                        report.deleted_remote += 1;
                    }
                }
                Step::RemoveLocalDir(_) => {
                    // Remove only when empty; if something remains (e.g. excluded items), the folder stays.
                    if std::fs::remove_dir(&local).is_ok() || !local.exists() {
                        known.entries.remove(&rel);
                    }
                }
                Step::RemoveRemoteDir(_) => {
                    nch::dav_delete(account, &dav, None)?;
                    remote_touched = true;
                    known.entries.remove(&rel);
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            report.failed.push(format!("{rel}: {error}"));
        }
        if index % 20 == 19 {
            save_snapshot(&location.id, &known);
        }
    }
    // The ETag of the whole folder only counts if this run changed nothing there and everything succeeded; otherwise
    // the next run reads again (unchanged subfolders still from the bookmarks).
    if !remote_touched && report.failed.is_empty() && open.is_none() {
        known.entries.insert(
            ROOT_KEY.into(),
            Known {
                folder: true,
                etag: root_etag,
                ..Default::default()
            },
        );
    } else {
        known.entries.remove(ROOT_KEY);
    }
    save_snapshot(&location.id, &known);
    purge_deleted(&root.join(DELETED_DIR), DELETED_KEEP_DAYS);
    (hooks.progress)(total, total, "");
    debug_log(&format!(
        "Nextcloud-Ablage {}: {} Schritte, {} Fehler",
        location.id,
        total,
        report.failed.len()
    ));
    Ok(report)
}

/// Removes what has been in `.geloescht/` for longer than `days` (by modification time, which the sync sets when it
/// moves a file there), then empty folders. Runs in the sync thread, never in a frame.
fn purge_deleted(dir: &Path, days: u64) {
    let Some(limit) =
        std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(days * 24 * 3600))
    else {
        return;
    };
    fn walk(dir: &Path, limit: std::time::SystemTime) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, limit);
                let _ = std::fs::remove_dir(&path);
            } else if meta.modified().is_ok_and(|m| m < limit) && moved_before(&meta, limit) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    walk(dir, limit);
}

/// Unix: moving a file into `.geloescht/` sets its status change time, even where stamping the modification time
/// failed (a read-only file). Such a file only goes once that move is old enough as well.
#[cfg(unix)]
fn moved_before(meta: &std::fs::Metadata, limit: std::time::SystemTime) -> bool {
    use std::os::unix::fs::MetadataExt;
    let limit = limit
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    meta.ctime() < limit
}

#[cfg(not(unix))]
fn moved_before(_meta: &std::fs::Metadata, _limit: std::time::SystemTime) -> bool {
    true
}

/// Remove the bookmarks of an unlinked storage location (the local copy stays).
pub fn forget(location_id: &str) {
    if let Some(file) = state_file(location_id) {
        let _ = std::fs::remove_file(file);
    }
}

// ---------- Job for the app ----------

struct Job {
    rx: mpsc::Receiver<Result<Report, String>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<(usize, usize, bool)>>,
    location: NotebookLocation,
}

/// At most one sync of a Nextcloud storage location runs at a time.
#[derive(Default)]
pub struct AblageSync {
    job: Option<Job>,
    editing: Arc<Mutex<Option<PathBuf>>>,
}

impl AblageSync {
    /// Starts the sync in the background. `false` if one is already running or the location is not a Nextcloud one.
    pub fn start(
        &mut self,
        ctx: &eframe::egui::Context,
        account: nch::Account,
        location: NotebookLocation,
    ) -> bool {
        if self.job.is_some() {
            return false;
        }
        let Some(remote) = location.remote() else {
            return false;
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new((0, 0, false)));
        let (flag, shared, editing, ctx2, loc) = (
            cancel.clone(),
            progress.clone(),
            self.editing.clone(),
            ctx.clone(),
            location.clone(),
        );
        std::thread::spawn(move || {
            let update = |change: &dyn Fn(&mut (usize, usize, bool))| {
                if let Ok(mut p) = shared.lock() {
                    change(&mut p);
                }
                ctx2.request_repaint();
            };
            let hooks = Hooks {
                progress: &|done, total, _| {
                    update(&|p| {
                        p.0 = done;
                        p.1 = total;
                    })
                },
                cancelled: &|| flag.load(Ordering::Relaxed),
                editing: &|| editing.lock().ok().and_then(|e| e.clone()),
                paused: &|paused| update(&|p| p.2 = paused),
            };
            let _ = tx.send(sync(&account, &loc, &remote, &hooks));
            ctx2.request_repaint();
        });
        self.job = Some(Job {
            rx,
            cancel,
            progress,
            location,
        });
        true
    }

    /// Finished sync: (storage location, result).
    pub fn poll(&mut self) -> Option<(NotebookLocation, Result<Report, String>)> {
        let job = self.job.as_ref()?;
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("Abgleich unerwartet beendet".into()),
        };
        let job = self.job.take()?;
        Some((job.location, result))
    }

    /// (done, total, paused) for the display.
    pub fn status(&self) -> Option<(usize, usize, bool)> {
        self.job
            .as_ref()
            .and_then(|j| j.progress.lock().ok().map(|p| *p))
    }

    /// Aborts this storage location's sync (for example because it is being unlinked). Already synced files stay.
    pub fn cancel_for(&self, location_id: &str) {
        if let Some(job) = &self.job
            && job.location.id == location_id
        {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Reports the open notebook (every frame; copies only on change).
    pub fn set_editing(&self, path: Option<&Path>) {
        if let Ok(mut open) = self.editing.lock()
            && open.as_deref() != path
        {
            *open = path.map(Path::to_path_buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_paths_join_the_linked_folder() {
        let remote = RemoteFolder {
            server: "s".into(),
            user: "u".into(),
            path: "/01_Uni/E2/".into(),
        };
        assert_eq!(
            dav_path(&remote, "00_Kritzel/a.kritzel"),
            "01_Uni/E2/00_Kritzel/a.kritzel"
        );
        assert_eq!(dav_path(&remote, ""), "01_Uni/E2");
        let whole = RemoteFolder {
            path: String::new(),
            ..remote
        };
        assert_eq!(dav_path(&whole, "a.pdf"), "a.pdf");
    }

    #[test]
    fn the_local_scan_skips_hidden_temporary_and_deleted_files() {
        let dir = std::env::temp_dir().join(format!("kritzel-ablage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("00_Kritzel")).unwrap();
        std::fs::create_dir_all(dir.join(DELETED_DIR)).unwrap();
        std::fs::write(dir.join("00_Kritzel/a.kritzel"), b"abc").unwrap();
        std::fs::write(dir.join("Skript.pdf"), b"pdf").unwrap();
        std::fs::write(dir.join("x.kritzel.tmp"), b"t").unwrap();
        std::fs::write(dir.join(DELETED_DIR).join("alt.pdf"), b"o").unwrap();
        let files = scan_local(&dir);
        let names: Vec<&str> = files.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            vec!["00_Kritzel", "00_Kritzel/a.kritzel", "Skript.pdf"]
        );
        assert_eq!(files["00_Kritzel/a.kritzel"].size, 3);
        assert!(files["00_Kritzel"].folder);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleted_files_go_after_the_keep_time_and_recent_ones_stay() {
        let dir = std::env::temp_dir().join(format!("kritzel-ablage-purge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let old = dir.join("sub/alt.kritzel");
        let new = dir.join("neu.kritzel");
        std::fs::write(&old, b"o").unwrap();
        std::fs::write(&new, b"n").unwrap();
        let long_ago =
            std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 3600);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        std::fs::create_dir_all(dir.join("leer")).unwrap();
        purge_deleted(&dir, 30);
        // On Unix the move into `.geloescht/` (here: the creation) is recent, so even an old modification time does
        // not let the file go yet; elsewhere the stamped modification time alone decides.
        assert_eq!(old.exists(), cfg!(unix));
        assert!(!dir.join("leer").exists(), "empty folders go");
        assert!(new.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_report_speaks_only_when_something_happened() {
        assert_eq!(Report::default().summary("E2"), None);
        let report = Report {
            downloaded: 2,
            conflicts: vec!["a.kritzel".into()],
            ..Default::default()
        };
        let text = report.summary("E2").unwrap();
        assert!(text.contains("2 geladen") && text.contains("Konflikt"));
        assert!(report.changed_local());
    }

    #[test]
    fn local_path_blocks_traversal_and_unsafe_cloud_paths() {
        let root = Path::new("/tmp/kritzel-root");
        assert_eq!(
            local_path(root, "00_Kritzel/a.kritzel").unwrap(),
            root.join("00_Kritzel").join("a.kritzel")
        );
        for bad in [
            "",
            "..",
            "../secret.txt",
            "a/../../etc/passwd",
            "/etc/passwd",
            "C:\\Windows\\win.ini",
            "a\\b",
            "a:b",
            "a/./b",
        ] {
            assert!(
                local_path(root, bad).is_err(),
                "local_path must reject {bad:?}"
            );
        }
    }
}
