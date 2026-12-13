//! Planning of the full sync without network, ported from the legacy Android `SyncManager.syncAll` and its helpers:
//! report, sorting of the provider's file list, new notebooks and PDFs, linked folders, trash from the PC, folder
//! colors, library info and the weekly cloud backup. The host fetches the lists, executes the steps and updates the
//! sync notes ([`crate::sync_state::SyncState`]). The order of the steps is in [`STEPS`].

use crate::folders::{self, Entries};
use crate::sync_state::RemoteItem;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const ROOT: &str = "Kritzel";
pub const DATA: &str = "Kritzel/_data";
/// Shared folder colors; names like `_folders-PC.json` or `_folders (1).json` are conflict copies.
pub const FOLDERS_NAME: &str = "_folders.json";
pub const BLOCKS_DIR: &str = "Kritzel/_data/_blocks";
/// Delete requests from the PC: `{"ids":["…"],"t":ms}`.
pub const WEBTRASH_NAME: &str = "_webtrash.json";
pub const LIBRARY_NAME: &str = "_library.json";
pub const BACKUP_DIR: &str = "Kritzel/_backup";
/// Cloud backups that are kept.
pub const CLOUD_BACKUPS_KEEP: usize = 3;
/// Minimum interval of the cloud backup.
pub const CLOUD_BACKUP_INTERVAL_MS: i64 = 7 * 24 * 3600 * 1000;

/// Steps of `syncAll` in this order.
pub const STEPS: [&str; 12] = [
    "Ordner _data anlegen",
    "Löschwünsche abarbeiten (Hefte, übrig gebliebene PDFs)",
    "Hefte laden, die nur beim Anbieter liegen",
    "Neue PDFs vom PC übernehmen",
    "PDFs aus verknüpften Ordnern als Notizen übernehmen",
    "Lokale Hefte abgleichen (`sync_plan`, bis zu drei gleichzeitig)",
    "PDF-Namen mit Konfliktsymbol nachziehen",
    "Gelöschte Ordner beim Anbieter entfernen",
    "Cloud-Sicherung (wöchentlich)",
    "Papierkorb vom PC, Ordnerfarben, Bausteine, Kategorien, Bibliotheksinfo",
    "Wartende Fehlerberichte hochladen",
    "Zeitpunkt des letzten Abgleichs merken",
];

/// Result of a sync.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub uploaded: u32,
    pub downloaded: u32,
    pub imported: u32,
    pub conflicts: u32,
    pub errors: Vec<String>,
    /// Notices that are not errors.
    pub notes: Vec<String>,
}

impl SyncReport {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.uploaded > 0 {
            parts.push(format!("{} hochgeladen", self.uploaded));
        }
        if self.downloaded > 0 {
            parts.push(format!("{} geladen", self.downloaded));
        }
        if self.imported > 0 {
            parts.push(format!("{} PDF vom PC übernommen", self.imported));
        }
        if self.conflicts > 0 {
            parts.push(format!(
                "{} Konflikt(e) als Kopie gesichert",
                self.conflicts
            ));
        }
        if !self.notes.is_empty() {
            parts.push(self.notes.join(", "));
        }
        if parts.is_empty() && self.errors.is_empty() {
            parts.push("alles aktuell".into());
        }
        if !self.errors.is_empty() {
            parts.push(format!("{} Fehler", self.errors.len()));
        }
        parts.join(", ")
    }

    /// Adds the partial result of a single notebook.
    pub fn add(&mut self, other: SyncReport) {
        self.uploaded += other.uploaded;
        self.downloaded += other.downloaded;
        self.conflicts += other.conflicts;
        self.imported += other.imported;
        self.errors.extend(other.errors);
    }
}

/// This is what notebook IDs look like (letters, digits, underscore). Names with a hyphen, space or parentheses
/// are the provider's conflict copies.
pub fn is_doc_file_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Sorting of the folder listing of `Kritzel/_data`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Classified {
    /// ID → file `<ID>.kritzel`.
    pub by_doc: BTreeMap<String, RemoteItem>,
    /// Files `….kritzel` whose name is not an ID (the provider's conflict copies): ignore and report.
    pub strange: Vec<String>,
}

pub fn classify_remote(items: &[RemoteItem]) -> Classified {
    let mut out = Classified::default();
    for it in items
        .iter()
        .filter(|i| !i.is_folder && i.name.ends_with(".kritzel"))
    {
        let id = it.name.trim_end_matches(".kritzel");
        if is_doc_file_id(id) {
            out.by_doc.insert(id.to_string(), it.clone());
        } else {
            out.strange.push(it.name.clone());
        }
    }
    out
}

/// Notebooks with a folder of source PDFs (`<ID>.src`) in the listing of `Kritzel/_data`.
pub fn remote_source_folders(items: &[RemoteItem]) -> BTreeSet<String> {
    items
        .iter()
        .filter(|i| i.is_folder)
        .filter_map(|i| i.name.strip_suffix(".src"))
        .filter(|id| is_doc_file_id(id))
        .map(str::to_string)
        .collect()
}

/// Do the source PDFs of a notebook need a look at the provider? `local`: names in `<ID>.src/` here, `done`: names
/// known to be at the provider, `remote_folder`: the provider lists `<ID>.src`. True if something here may be missing
/// there (also after the folder vanished there) or the provider has sources and there are none here.
pub fn sources_need_sync(
    local: &BTreeSet<String>,
    done: &BTreeSet<String>,
    remote_folder: bool,
) -> bool {
    if local.is_empty() {
        remote_folder
    } else {
        !remote_folder || !local.is_subset(done)
    }
}

/// Message about ignored conflict copies, only if the list has changed since the last message.
/// Result: (notice, entry for the error log, new remembered value).
pub fn strange_note(strange: &[String], last: &str) -> (Option<String>, Option<String>, String) {
    if strange.is_empty() {
        return (None, None, String::new());
    }
    let names = strange.join(", ");
    if names == last {
        return (None, None, names);
    }
    let note = format!(
        "{} Konfliktkopie(n) in OneDrive ignoriert (in OneDrive löschen)",
        strange.len()
    );
    let log = format!("Konfliktkopie in OneDrive gefunden und ignoriert: {names}");
    (Some(note), Some(log), names)
}

/// Notebooks that only exist at the provider and are downloaded (not local, not ignored).
pub fn docs_to_download<'a>(
    by_doc: &'a BTreeMap<String, RemoteItem>,
    local_ids: &HashSet<String>,
    ignored: impl Fn(&str) -> bool,
) -> Vec<(&'a str, &'a RemoteItem)> {
    by_doc
        .iter()
        .filter(|(id, _)| !local_ids.contains(*id) && !ignored(id))
        .map(|(id, it)| (id.as_str(), it))
        .collect()
}

/// What happens with a new PDF in the folder `Kritzel`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfAction {
    /// Belongs to a known notebook (same path): only assign it in the sync notes.
    Assign {
        item_id: String,
        path: String,
        owner: String,
    },
    /// Take over as a new notebook (title = name without `.pdf`).
    Import {
        item_id: String,
        path: String,
        title: String,
    },
}

/// New PDFs in the root folder. `expected`: expected path (lowercase) → notebook ID. `owner_has_pdf`: whether the
/// notebook already has an assigned PDF (then nothing happens).
pub fn plan_root_pdfs(
    items: &[RemoteItem],
    expected: &HashMap<String, String>,
    ignored: impl Fn(&str) -> bool,
    knows_pdf: impl Fn(&str) -> bool,
    owner_has_pdf: impl Fn(&str) -> bool,
) -> Vec<PdfAction> {
    let mut out = Vec::new();
    for it in items {
        if it.is_folder
            || !it.name.to_lowercase().ends_with(".pdf")
            || ignored(&it.id)
            || knows_pdf(&it.id)
        {
            continue;
        }
        let path = format!("{ROOT}/{}", it.name);
        match expected.get(&path.to_lowercase()) {
            Some(owner) => {
                if !owner_has_pdf(owner) {
                    out.push(PdfAction::Assign {
                        item_id: it.id.clone(),
                        path,
                        owner: owner.clone(),
                    });
                }
            }
            None => out.push(PdfAction::Import {
                item_id: it.id.clone(),
                path,
                title: it.name[..it.name.len() - 4].to_string(),
            }),
        }
    }
    out
}

/// What happens with a PDF from a linked folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedAction {
    /// The title already exists in the app folder: only remember it as taken over.
    MarkSeen(String),
    /// Take over; first remember it as taken over, then move it into the app folder.
    Import { item_id: String, title: String },
}

/// PDFs of a linked folder. `have_titles`: titles (lowercase, trimmed) already in the app folder; the newly taken
/// over ones are added so the same slide deck is not created twice.
pub fn plan_linked_pdfs(
    items: &[RemoteItem],
    have_titles: &mut HashSet<String>,
    was_imported: impl Fn(&str) -> bool,
) -> Vec<LinkedAction> {
    let mut out = Vec::new();
    for it in items {
        if it.is_folder || !it.name.to_lowercase().ends_with(".pdf") || was_imported(&it.id) {
            continue;
        }
        let title = it.name[..it.name.len() - 4].to_string();
        let want = title.trim().to_lowercase();
        if have_titles.contains(&want) {
            out.push(LinkedAction::MarkSeen(it.id.clone()));
            continue;
        }
        have_titles.insert(want);
        out.push(LinkedAction::Import {
            item_id: it.id.clone(),
            title,
        });
    }
    out
}

fn in_folder_tree(folder: &str, root: &str) -> bool {
    folder == root || folder.starts_with(&format!("{root}/"))
}

/// Folders whose notebooks are no longer synced (archived), and whether linked folders are fetched.
pub fn is_archived(folder: &str, archived: &BTreeSet<String>) -> bool {
    archived.iter().any(|a| in_folder_tree(folder, a))
}

/// Local notebooks that are synced: not ignored and not in an archived folder.
pub fn docs_to_sync<'a>(
    docs: impl IntoIterator<Item = (&'a str, &'a str)>,
    ignored: impl Fn(&str) -> bool,
    archived: &BTreeSet<String>,
) -> Vec<&'a str> {
    docs.into_iter()
        .filter(|(id, folder)| !ignored(id) && !is_archived(folder, archived))
        .map(|(id, _)| id)
        .collect()
}

/// Deleted folders that may be removed at the provider: only if no notebook and no folder is left inside.
pub fn folders_to_remove<'a>(
    pending: &'a [String],
    doc_folders: &[&str],
    folder_paths: &[&str],
) -> Vec<&'a str> {
    pending
        .iter()
        .map(String::as_str)
        .filter(|p| {
            !doc_folders
                .iter()
                .chain(folder_paths)
                .any(|f| in_folder_tree(f, p))
        })
        .collect()
}

/// Is the cloud backup due (switched on and the last upload more than 7 days ago)?
pub fn cloud_backup_due(enabled: bool, last_ms: i64, now_ms: i64) -> bool {
    enabled && now_ms.saturating_sub(last_ms) >= CLOUD_BACKUP_INTERVAL_MS
}

/// Folder of the cloud backup from the setting `cloudBackupFolder`: a path from the top of the cloud, `/` or `\`
/// between the parts; empty means [`BACKUP_DIR`]. `.` and `..` are refused.
pub fn backup_dir(setting: &str) -> Result<String, String> {
    let parts: Vec<&str> = setting
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.iter().any(|p| *p == "." || *p == "..") {
        return Err("Der Ordner darf kein „.“ oder „..“ enthalten.".into());
    }
    Ok(if parts.is_empty() {
        BACKUP_DIR.to_owned()
    } else {
        parts.join("/")
    })
}

/// Old cloud backups (names) that get deleted: only `.zip`, sorted by name descending, the newest three stay. In a
/// folder of the user's choice (`own_folder`) only Kritzel's own `kritzel-….zip` count, other ZIPs there stay.
pub fn old_cloud_backups(items: &[RemoteItem], own_folder: bool) -> Vec<&RemoteItem> {
    let mut zips: Vec<&RemoteItem> = items
        .iter()
        .filter(|i| !i.is_folder && i.name.ends_with(".zip"))
        .filter(|i| !own_folder || i.name.starts_with("kritzel-"))
        .collect();
    zips.sort_by(|a, b| b.name.cmp(&a.name));
    zips.into_iter().skip(CLOUD_BACKUPS_KEEP).collect()
}

/// Delete requests from the PC: notebooks that now go to the trash, and how many stay in the list (the notebook is
/// open). If `keep == 0`, the file at the provider is deleted.
pub fn web_trash(
    text: &str,
    is_open: impl Fn(&str) -> bool,
    exists: impl Fn(&str) -> bool,
) -> (Vec<String>, usize) {
    let ids: Vec<String> = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.get("ids").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let (mut trash, mut keep) = (Vec::new(), 0);
    for id in ids {
        if !is_doc_file_id(&id) {
            continue;
        }
        if is_open(&id) {
            keep += 1;
            continue;
        }
        if exists(&id) {
            trash.push(id);
        }
    }
    (trash, keep)
}

/// `_library.json` for the PC: trash, folder favorites, archive, all folders (also empty ones) and colors.
pub fn library_info(
    now_ms: i64,
    trashed: &[&str],
    fav_folders: &BTreeSet<String>,
    archived: &BTreeSet<String>,
    folder_paths: &BTreeSet<String>,
    folder_colors: &BTreeMap<String, i64>,
) -> String {
    let folders: Vec<&String> = folder_paths
        .iter()
        .filter(|p| !p.trim().is_empty())
        .collect();
    json!({
        "updated": now_ms,
        "trashed": trashed,
        "favFolders": fav_folders,
        "archivedFolders": archived,
        "folders": folders,
        "folderColors": folder_colors,
    })
    .to_string()
}

// ---------- Folder colors ----------

/// Is `name` a folder colors file (`_folders*.json`)?
pub fn is_folders_file(name: &str) -> bool {
    name.starts_with("_folders") && name.ends_with(".json")
}

/// A folder colors file read from the provider. `parsed = None`: unreadable.
#[derive(Clone, Debug)]
pub struct FolderFile {
    pub is_main: bool,
    pub parsed: Option<Entries>,
}

/// Result of merging the provider's files.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteFolders {
    /// All readable files merged.
    pub merged: Entries,
    pub main: Option<Entries>,
    /// Conflict copies that were read: they are deleted at the provider after the upload.
    pub read_variants: usize,
}

/// Merges `_folders.json` and its conflict copies. If the main file is unreadable, that is an error and nothing is
/// overwritten; an unreadable conflict copy is skipped.
pub fn merge_remote_folders(files: &[FolderFile], now: i64) -> Result<RemoteFolders, String> {
    let mut merged = Entries::new();
    let mut main = None;
    let mut read_variants = 0;
    for f in files {
        let Some(parsed) = &f.parsed else {
            if f.is_main {
                return Err(format!(
                    "{FOLDERS_NAME} in OneDrive ist nicht lesbar und wurde nicht überschrieben"
                ));
            }
            continue;
        };
        merged = folders::merge(&merged, parsed, now);
        if f.is_main {
            main = Some(parsed.clone());
        } else {
            read_variants += 1;
        }
    }
    Ok(RemoteFolders {
        merged,
        main,
        read_variants,
    })
}

/// Does `_folders.json` need to be uploaded? `local_merged`: local colors merged with the remote state.
pub fn folders_upload_needed(
    local_merged: &Entries,
    main_exists: bool,
    remote: &RemoteFolders,
) -> bool {
    let unchanged = main_exists
        && remote.read_variants == 0
        && remote.main.as_ref().is_some_and(|m| m == local_merged);
    !unchanged && !(!main_exists && local_merged.is_empty())
}

/// How often merging is retried on "file changed in the meantime" (HTTP 412/409).
pub const FOLDERS_ATTEMPTS: u32 = 3;

pub fn folders_retry(http_code: u16) -> bool {
    http_code == 412 || http_code == 409
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::FolderEntry;

    fn item(id: &str, name: &str) -> RemoteItem {
        RemoteItem {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn source_pdfs_go_both_ways_until_both_sides_have_them() {
        let ids = |v: &[&str]| -> BTreeSet<String> { v.iter().map(|s| s.to_string()).collect() };
        // Never uploaded, or the folder vanished at the provider.
        assert!(sources_need_sync(&ids(&["a"]), &ids(&[]), false));
        assert!(sources_need_sync(&ids(&["a"]), &ids(&["a"]), false));
        // A new source next to uploaded ones.
        assert!(sources_need_sync(&ids(&["a", "b"]), &ids(&["a"]), true));
        // Missing here.
        assert!(sources_need_sync(&ids(&[]), &ids(&["a"]), true));
        // Up to date, or a notebook without sources.
        assert!(!sources_need_sync(&ids(&["a"]), &ids(&["a"]), true));
        assert!(!sources_need_sync(&ids(&[]), &ids(&[]), false));
        let mut folder = item("1", "nb1.src");
        folder.is_folder = true;
        assert_eq!(
            remote_source_folders(&[folder, item("2", "nb2.src"), item("3", "nb3.kritzel")]),
            ids(&["nb1"])
        );
    }

    #[test]
    fn the_report_reads_like_android() {
        let mut r = SyncReport::default();
        assert_eq!(r.summary(), "alles aktuell");
        r.uploaded = 2;
        r.downloaded = 1;
        r.imported = 1;
        r.conflicts = 3;
        r.notes.push("Hinweis".into());
        r.errors.push("x".into());
        assert_eq!(
            r.summary(),
            "2 hochgeladen, 1 geladen, 1 PDF vom PC übernommen, 3 Konflikt(e) als Kopie gesichert, Hinweis, 1 Fehler"
        );
        assert_eq!(
            SyncReport {
                errors: vec!["x".into()],
                ..Default::default()
            }
            .summary(),
            "1 Fehler"
        );
        let mut total = SyncReport::default();
        total.add(r.clone());
        total.add(SyncReport {
            uploaded: 1,
            ..Default::default()
        });
        assert_eq!(
            (total.uploaded, total.errors.len(), total.notes.len()),
            (3, 1, 0),
            "Hinweise zählen nur im Gesamtbericht"
        );
    }

    #[test]
    fn conflict_copies_of_the_provider_are_ignored_and_reported_once() {
        let items = vec![
            item("1", "abc123.kritzel"),
            item("2", "abc123-PC.kritzel"),
            item("3", "abc (1).kritzel"),
            item("4", "x.pdf"),
            RemoteItem {
                is_folder: true,
                ..item("5", "_blocks.kritzel")
            },
        ];
        let c = classify_remote(&items);
        assert_eq!(c.by_doc.keys().collect::<Vec<_>>(), ["abc123"]);
        assert_eq!(c.strange, ["abc123-PC.kritzel", "abc (1).kritzel"]);
        let (note, log, last) = strange_note(&c.strange, "");
        assert!(
            note.unwrap().starts_with("2 Konfliktkopie(n)")
                && log.unwrap().contains("abc123-PC.kritzel")
        );
        assert_eq!(
            strange_note(&c.strange, &last),
            (None, None, last.clone()),
            "gleiche Liste: keine neue Meldung"
        );
        assert_eq!(strange_note(&[], &last), (None, None, String::new()));
        assert!(is_doc_file_id("a_B9") && !is_doc_file_id("a-b") && !is_doc_file_id(""));
    }

    #[test]
    fn only_remote_only_documents_are_downloaded() {
        let c = classify_remote(&[
            item("1", "a.kritzel"),
            item("2", "b.kritzel"),
            item("3", "c.kritzel"),
        ]);
        let local: HashSet<String> = ["a".to_string()].into();
        let got = docs_to_download(&c.by_doc, &local, |id| id == "c");
        assert_eq!(got.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn new_pdfs_are_assigned_or_imported() {
        let expected: HashMap<String, String> =
            [("kritzel/serie 3.pdf".to_string(), "d1".to_string())].into();
        let items = vec![
            item("p1", "Serie 3.PDF"),
            item("p2", "Neu.pdf"),
            item("p3", "bekannt.pdf"),
            item("p4", "ignoriert.pdf"),
            item("p5", "notiz.txt"),
        ];
        let plan = plan_root_pdfs(
            &items,
            &expected,
            |id| id == "p4",
            |id| id == "p3",
            |_| false,
        );
        assert_eq!(
            plan,
            vec![
                PdfAction::Assign {
                    item_id: "p1".into(),
                    path: "Kritzel/Serie 3.PDF".into(),
                    owner: "d1".into()
                },
                PdfAction::Import {
                    item_id: "p2".into(),
                    path: "Kritzel/Neu.pdf".into(),
                    title: "Neu".into()
                },
            ]
        );
        let has = plan_root_pdfs(&items[..1], &expected, |_| false, |_| false, |o| o == "d1");
        assert!(has.is_empty(), "Heft hat schon eine PDF");
    }

    #[test]
    fn linked_folders_never_import_the_same_title_twice() {
        let items = vec![
            item("a", "Folie 1.pdf"),
            item("b", "folie 1.PDF"),
            item("c", "Folie 2.pdf"),
            item("d", "alt.pdf"),
        ];
        let mut have: HashSet<String> = ["folie 2".to_string()].into();
        let plan = plan_linked_pdfs(&items, &mut have, |id| id == "d");
        assert_eq!(
            plan,
            vec![
                LinkedAction::Import {
                    item_id: "a".into(),
                    title: "Folie 1".into()
                },
                LinkedAction::MarkSeen("b".into()),
                LinkedAction::MarkSeen("c".into()),
            ]
        );
        assert!(have.contains("folie 1"));
    }

    #[test]
    fn archived_folders_and_pending_folder_deletes() {
        let archived: BTreeSet<String> = ["Alt".to_string()].into();
        let docs = [
            ("a", "Alt"),
            ("b", "Alt/Sub"),
            ("c", "Neu"),
            ("d", "Altbau"),
            ("e", "Neu"),
        ];
        assert_eq!(docs_to_sync(docs, |id| id == "e", &archived), ["c", "d"]);
        assert!(is_archived("Alt/Sub", &archived) && !is_archived("Altbau", &archived));
        let pending = vec!["Weg".to_string(), "Benutzt".to_string(), "Leer".to_string()];
        let rm = folders_to_remove(&pending, &["Benutzt/Unter", "Anders"], &["Leer/Kind"]);
        assert_eq!(rm, ["Weg"]);
    }

    #[test]
    fn the_cloud_backup_runs_weekly_and_keeps_three() {
        assert!(
            !cloud_backup_due(false, 0, i64::MAX)
                && !cloud_backup_due(true, 0, CLOUD_BACKUP_INTERVAL_MS - 1)
        );
        assert!(cloud_backup_due(true, 0, CLOUD_BACKUP_INTERVAL_MS));
        let items: Vec<RemoteItem> = [
            "kritzel-2026-11-01.zip",
            "kritzel-2026-11-08.zip",
            "kritzel-2026-10-01.zip",
            "kritzel-2026-09-01.zip",
            "readme.txt",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| item(&i.to_string(), n))
        .collect();
        let old = old_cloud_backups(&items, false);
        assert_eq!(
            old.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["kritzel-2026-09-01.zip"]
        );
    }

    /// The backup can go into a folder of the user's choice (user wish 2026-12-13); other ZIPs there stay.
    #[test]
    fn the_cloud_backup_folder_is_chosen_and_foreign_zips_stay() {
        assert_eq!(backup_dir("").unwrap(), BACKUP_DIR);
        assert_eq!(backup_dir("  ").unwrap(), BACKUP_DIR);
        assert_eq!(
            backup_dir("/Backups\\Kritzel/ ").unwrap(),
            "Backups/Kritzel"
        );
        assert!(backup_dir("Backups/../x").is_err());
        let items: Vec<RemoteItem> = [
            "kritzel-2026-11-01.zip",
            "kritzel-2026-11-08.zip",
            "kritzel-2026-10-01.zip",
            "kritzel-2026-09-01.zip",
            "urlaubsfotos.zip",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| item(&i.to_string(), n))
        .collect();
        let old = old_cloud_backups(&items, true);
        assert_eq!(
            old.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["kritzel-2026-09-01.zip"]
        );
    }

    #[test]
    fn web_trash_keeps_open_notebooks_in_the_list() {
        let text = r#"{"ids":["a","b","c","a-b"],"t":5}"#;
        let (trash, keep) = web_trash(text, |id| id == "b", |id| id != "c");
        assert_eq!((trash, keep), (vec!["a".to_string()], 1));
        assert_eq!(web_trash("kaputt", |_| false, |_| true), (vec![], 0));
        assert_eq!(web_trash("{}", |_| false, |_| true), (vec![], 0));
    }

    #[test]
    fn the_library_info_has_the_windows_format() {
        let set = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let colors: BTreeMap<String, i64> = [("Mathe".to_string(), 3)].into();
        let text = library_info(
            7,
            &["t1"],
            &set(&["Mathe"]),
            &set(&["Alt"]),
            &set(&["Mathe", " ", "Mathe/A"]),
            &colors,
        );
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["updated"], 7);
        assert_eq!(v["trashed"], json!(["t1"]));
        assert_eq!(v["folders"], json!(["Mathe", "Mathe/A"]));
        assert_eq!(v["folderColors"]["Mathe"], 3);
        // The desktop reads the same file.
        let info = crate::library::parse_library(&text).unwrap();
        assert!(
            info.trashed.contains("t1")
                && info.fav_folders.contains("Mathe")
                && info.archived_folders.contains("Alt")
        );
    }

    fn entries(color: i64, t: i64) -> Entries {
        [("Mathe".to_string(), FolderEntry::new(color, 0, t))].into()
    }

    #[test]
    fn folder_colors_merge_and_upload_only_when_needed() {
        assert!(
            is_folders_file("_folders.json")
                && is_folders_file("_folders-PC.json")
                && !is_folders_file("folders.json")
        );
        let main = FolderFile {
            is_main: true,
            parsed: Some(entries(2, 10)),
        };
        let copy = FolderFile {
            is_main: false,
            parsed: Some(entries(5, 20)),
        };
        let r = merge_remote_folders(&[main.clone(), copy.clone()], 100).unwrap();
        assert_eq!(r.read_variants, 1);
        assert_eq!(r.merged["Mathe"].color, 5, "die neuere Fassung gewinnt");
        assert!(
            folders_upload_needed(&r.merged, true, &r),
            "Konfliktkopie gelesen: neu hochladen und Kopie löschen"
        );
        let only = merge_remote_folders(std::slice::from_ref(&main), 100).unwrap();
        assert!(
            !folders_upload_needed(&entries(2, 10), true, &only),
            "unverändert"
        );
        assert!(folders_upload_needed(&entries(3, 50), true, &only));
        let none = merge_remote_folders(&[], 100).unwrap();
        assert!(
            !folders_upload_needed(&Entries::new(), false, &none),
            "nichts zu schreiben"
        );
        assert!(
            folders_upload_needed(&entries(3, 50), false, &none),
            "Hauptdatei fehlt, lokal gibt es Farben"
        );
        // Unreadable main file: never overwrite. Unreadable copy: skip.
        let bad_main = FolderFile {
            is_main: true,
            parsed: None,
        };
        assert!(merge_remote_folders(&[bad_main], 1)
            .unwrap_err()
            .contains("nicht überschrieben"));
        let bad_copy = FolderFile {
            is_main: false,
            parsed: None,
        };
        assert_eq!(
            merge_remote_folders(&[main, bad_copy], 1)
                .unwrap()
                .read_variants,
            0
        );
        assert!(folders_retry(412) && folders_retry(409) && !folders_retry(500));
        assert_eq!(STEPS.len(), 12);
    }
}
