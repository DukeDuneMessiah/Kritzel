//! Library: groups conflict copies, detects conflict notebooks, reads `_library.json`.
//! Taken from `dedupe`, `conflictKinds` and `readLibraryInfo` in `kritzel-web/src/main.ts` (web v79).

use crate::model::DocMeta;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Name of a notebook or folder like the legacy Android `DocStore.cleanName`: forbidden characters become `_`,
/// surrounding whitespace and trailing dots are dropped, at most 60 characters.
pub fn clean_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|#%~&{}".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim().trim_end_matches(['.', ' ']);
    trimmed.chars().take(60).collect()
}

/// Folder path like the legacy Android `DocStore.normalizeFolder`: every part cleaned, empty parts removed.
pub fn normalize_folder(path: &str) -> String {
    path.split('/')
        .map(clean_name)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// File name of a notebook from its title, e.g. `Serie 3.kritzel`. The name is cleaned like [`clean_name`],
/// reserved Windows names (`CON`, `COM1` …) get a `_`. As long as `taken` reports the name as taken,
/// ` (2)`, ` (3)` … follow. The caller decides whether a name is taken (Windows: case-insensitive).
pub fn notebook_file_name(title: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut stem: String = clean_name(title)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    stem = stem.trim().trim_end_matches(['.', ' ']).to_string();
    if stem.is_empty() {
        stem = "Notizbuch".into();
    }
    if crate::notebook_locations::validate_subdirectory(&stem).is_err() {
        stem.push('_');
    }
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{stem}.kritzel")
        } else {
            format!("{stem} ({n}).kritzel")
        };
        if !taken(&name) {
            return name;
        }
        n += 1;
    }
}

/// Calendar date (UTC) from milliseconds like `formatDate` of the legacy Android app: `03.11.2025`.
/// For display in the UI language use `locale::date`.
pub fn date_de(ms: i64) -> String {
    let (y, m, d) = civil_date(ms);
    format!("{d:02}.{m:02}.{y}")
}

/// Year, month (1–12) and day (UTC) of milliseconds since 1970.
pub fn civil_date(ms: i64) -> (i64, i64, i64) {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// New modification time like the legacy Android `touch`: never backwards and never equal.
pub fn touched(modified: i64, now: i64) -> i64 {
    now.max(modified.saturating_add(1))
}

/// Renames a notebook (legacy Android `rename`). Empty names are rejected.
pub fn rename(meta: &mut DocMeta, title: &str, now: i64) -> Result<bool, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Der Name darf nicht leer sein.".into());
    }
    let title: String = title.chars().take(120).collect();
    if meta.title == title {
        return Ok(false);
    }
    meta.title = title;
    meta.modified = touched(meta.modified, now);
    Ok(true)
}

/// Moves a notebook into a folder (legacy Android `moveToFolder`); "" is the top level.
pub fn move_to_folder(meta: &mut DocMeta, folder: &str, now: i64) -> bool {
    let folder = normalize_folder(folder);
    if meta.folder == folder {
        return false;
    }
    meta.folder = folder;
    meta.modified = touched(meta.modified, now);
    true
}

/// Marks a notebook as favorite (legacy Android `setFavorite`, field `fav`). The modification date stays, as in
/// the legacy Android app, so the sync does not upload unnecessarily.
pub fn set_favorite(meta: &mut DocMeta, favorite: bool) -> bool {
    let current = meta.extra.get("fav").and_then(Value::as_bool) == Some(true);
    if current == favorite {
        return false;
    }
    if favorite {
        meta.extra.insert("fav".into(), true.into());
    } else {
        meta.extra.remove("fav");
    }
    true
}

/// Own order of the notebook tabs (user request 2026-11-19, OneNote view): indices of `ids` sorted by their position
/// in `order`; notebooks that are not in it keep their previous order behind the sorted ones (new notebooks appear at
/// the end).
pub fn tab_order(ids: &[&str], order: &[String]) -> Vec<usize> {
    let rank = |id: &str| order.iter().position(|o| o == id).unwrap_or(usize::MAX);
    let mut idx: Vec<usize> = (0..ids.len()).collect();
    idx.sort_by_key(|&i| rank(ids[i]));
    idx
}

/// New stored order after dragging tab `moved` before tab `before` (`None`: to the end). `ids` are the tabs of the
/// current group in their shown order; the order of other groups in `order` stays.
pub fn move_tab(order: &[String], ids: &[&str], moved: &str, before: Option<&str>) -> Vec<String> {
    let mut group: Vec<&str> = ids.iter().copied().filter(|id| *id != moved).collect();
    let at = before
        .and_then(|b| group.iter().position(|id| *id == b))
        .unwrap_or(group.len());
    if ids.contains(&moved) {
        group.insert(at, moved);
    }
    let mut out: Vec<String> = order
        .iter()
        .filter(|o| !ids.contains(&o.as_str()))
        .cloned()
        .collect();
    out.extend(group.into_iter().map(str::to_owned));
    out
}

/// New stored order after sorting the tabs of the current group (tab menu "Tabs sortieren", 2026-12-12): `sorted`
/// are its tab IDs in their new order; the order of other groups in `order` stays.
pub fn sort_tabs(order: &[String], sorted: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = order
        .iter()
        .filter(|o| !sorted.contains(&o.as_str()))
        .cloned()
        .collect();
    out.extend(sorted.iter().map(|id| (*id).to_owned()));
    out
}

/// Custom tab color of a notebook (0xRRGGBB), stored as `"tabColor": "#rrggbb"`.
pub fn tab_color(meta: &DocMeta) -> Option<u32> {
    let text = meta.extra.get("tabColor")?.as_str()?.strip_prefix('#')?;
    if text.len() != 6 {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}

/// Sets the tab color or resets it to the automatic color with `None`.
pub fn set_tab_color(meta: &mut DocMeta, color: Option<u32>, now: i64) -> bool {
    if tab_color(meta) == color.map(|c| c & 0xFF_FFFF) {
        return false;
    }
    match color {
        Some(c) => {
            meta.extra
                .insert("tabColor".into(), format!("#{:06x}", c & 0xFF_FFFF).into());
        }
        None => {
            meta.extra.remove("tabColor");
        }
    }
    meta.modified = touched(meta.modified, now);
    true
}

/// Changes `_library.json` without losing other or unknown fields: puts notebook `id` into the trash
/// (`trashed = true`) or restores it. If the file is missing, it is created. Returns the new text.
pub fn set_trashed(text: Option<&str>, id: &str, trashed: bool) -> Result<String, String> {
    edit_library(text, |object| {
        let list = object
            .entry("trashed")
            .or_insert_with(|| Value::Array(vec![]))
            .as_array_mut()
            .ok_or("Die Papierkorbliste in _library.json ist beschädigt.")?;
        let present = list.iter().any(|v| v.as_str() == Some(id));
        if trashed && !present {
            list.push(id.into());
        } else if !trashed {
            list.retain(|v| v.as_str() != Some(id));
        }
        Ok(())
    })
}

/// Deletes permanently from the trash (legacy Android `purgeFromTrash` / `emptyTrash`): the IDs disappear from
/// `trashed` in `_library.json`, other fields stay. The host deletes the files. If the file is missing, nothing
/// changes.
pub fn forget_trashed(text: Option<&str>, ids: &[&str]) -> Result<String, String> {
    edit_library(text, |object| {
        if let Some(list) = object.get_mut("trashed") {
            list.as_array_mut()
                .ok_or("Die Papierkorbliste in _library.json ist beschädigt.")?
                .retain(|v| v.as_str().is_none_or(|id| !ids.contains(&id)));
        }
        Ok(())
    })
}

/// Result of [`create_folder`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedFolder {
    /// Cleaned folder path, e.g. `Mathe/Analysis`.
    pub path: String,
    /// New content of `_library.json`.
    pub text: String,
}

/// New, possibly empty folder like the legacy Android `LibraryController.createFolder` and web `newFolderDialog`:
/// the name is cleaned (subfolders with `/` as in the web app) and created under `parent`. The path ends up sorted
/// and without duplicates in the field `folders` of `_library.json`; other fields are kept. If the file is missing,
/// it is created. The folder for quick notes (`quick_folder`) is reserved.
pub fn create_folder(
    text: Option<&str>,
    parent: &str,
    name: &str,
    quick_folder: &str,
) -> Result<CreatedFolder, String> {
    let leaf = normalize_folder(name);
    if leaf.is_empty() {
        return Err("Bitte einen Namen eingeben.".into());
    }
    let parent = normalize_folder(parent);
    let path = if parent.is_empty() {
        leaf
    } else {
        format!("{parent}/{leaf}")
    };
    if path == normalize_folder(quick_folder) {
        return Err("Dieser Name ist für schnelle Notizen reserviert.".into());
    }
    let text = edit_library(text, |object| {
        let mut list: Vec<String> = object
            .get("folders")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if !list.contains(&path) {
            list.push(path.clone());
        }
        // Sorting like `Array.sort` on the web and `sorted()` in Kotlin (UTF-16 units).
        list.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        list.dedup();
        object.insert("folders".into(), list.into());
        Ok(())
    })?;
    Ok(CreatedFolder { path, text })
}

/// Folder path after renaming/moving from `from` to `to` (legacy Android `remapFolder`): `from` itself and everything
/// below it moves along, other paths stay (`None`).
pub fn remap_folder(folder: &str, from: &str, to: &str) -> Option<String> {
    if folder == from {
        Some(to.to_string())
    } else {
        folder
            .strip_prefix(from)
            .filter(|rest| rest.starts_with('/'))
            .map(|rest| format!("{to}{rest}"))
    }
}

/// Does `folder` lie in `root` (or is it `root`)?
pub fn in_folder_tree(folder: &str, root: &str) -> bool {
    remap_folder(folder, root, root).is_some()
}

/// New path when renaming a folder (legacy Android `renameFolder`): only the last part changes.
pub fn renamed_folder_path(path: &str, name: &str) -> Result<String, String> {
    let name = clean_name(name);
    if name.is_empty() {
        return Err("Bitte einen Namen eingeben.".into());
    }
    Ok(match path.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{name}"),
        None => name,
    })
}

/// Target when moving a folder under `new_parent` ("" = top level), like the legacy Android `moveFolder`:
/// not into itself, and no folder with the same name may exist at the target (case-insensitive).
pub fn moved_folder_path<'a>(
    path: &str,
    new_parent: &str,
    existing: impl IntoIterator<Item = &'a str>,
) -> Result<String, String> {
    let new_parent = normalize_folder(new_parent);
    if in_folder_tree(&new_parent, path) {
        return Err("Ein Ordner kann nicht in sich selbst verschoben werden.".into());
    }
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let target = if new_parent.is_empty() {
        leaf.to_string()
    } else {
        format!("{new_parent}/{leaf}")
    };
    if target != path
        && existing
            .into_iter()
            .any(|f| f.to_lowercase() == target.to_lowercase())
    {
        return Err(format!("Dort gibt es schon einen Ordner „{leaf}“."));
    }
    Ok(target)
}

fn string_list(object: &serde_json::Map<String, Value>, key: &str) -> Vec<String> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn put_sorted(object: &mut serde_json::Map<String, Value>, key: &str, mut list: Vec<String>) {
    list.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    list.dedup();
    object.insert(key.into(), list.into());
}

/// Folder lists in `_library.json` (`folders`, `favFolders`, `archivedFolders`, old `folderColors`) whose
/// entries are folder paths.
const FOLDER_LISTS: [&str; 3] = ["folders", "favFolders", "archivedFolders"];

/// Folder `from` is now called `to` (legacy Android `relocateFolder`): folder lists and old colors in `_library.json`
/// move along, the target folder persists even when empty. The caller changes the notebooks with [`remap_folder`].
pub fn relocate_folder(text: Option<&str>, from: &str, to: &str) -> Result<String, String> {
    edit_library(text, |object| {
        for key in FOLDER_LISTS {
            let mut list: Vec<String> = string_list(object, key)
                .into_iter()
                .map(|f| remap_folder(&f, from, to).unwrap_or(f))
                .collect();
            if key == "folders" {
                list.push(to.to_string());
            }
            if object.contains_key(key) || key == "folders" {
                put_sorted(object, key, list);
            }
        }
        if let Some(colors) = object
            .get_mut("folderColors")
            .and_then(Value::as_object_mut)
        {
            let moved: Vec<(String, String)> = colors
                .keys()
                .filter_map(|k| remap_folder(k, from, to).map(|n| (k.clone(), n)))
                .collect();
            for (old, new) in moved {
                if let Some(v) = colors.remove(&old) {
                    colors.insert(new, v);
                }
            }
        }
        Ok(())
    })
}

/// Deletes a folder (legacy Android `deleteFolder`): it and its subfolders disappear from all folder lists.
/// The caller moves the notebooks inside into the parent folder.
pub fn remove_folder(text: Option<&str>, path: &str) -> Result<String, String> {
    edit_library(text, |object| {
        for key in FOLDER_LISTS {
            if object.contains_key(key) {
                let list = string_list(object, key)
                    .into_iter()
                    .filter(|f| !in_folder_tree(f, path))
                    .collect();
                put_sorted(object, key, list);
            }
        }
        if let Some(colors) = object
            .get_mut("folderColors")
            .and_then(Value::as_object_mut)
        {
            colors.retain(|k, _| !in_folder_tree(k, path));
        }
        Ok(())
    })
}

/// Marks a folder as favorite (`favFolders`) or archived (`archivedFolders`), or removes the mark.
pub fn set_folder_flag(
    text: Option<&str>,
    list: FolderFlag,
    path: &str,
    on: bool,
) -> Result<String, String> {
    let key = match list {
        FolderFlag::Favorite => "favFolders",
        FolderFlag::Archived => "archivedFolders",
    };
    edit_library(text, |object| {
        let mut items = string_list(object, key);
        items.retain(|f| f != path);
        if on {
            items.push(path.to_string());
        }
        put_sorted(object, key, items);
        Ok(())
    })
}

/// Takes a folder out of the archive. The archive mark applies to the whole folder tree: if a parent folder
/// is archived, the folder would stay archived with [`set_folder_flag`] alone. Therefore the marks of all
/// ancestors are dropped; their other subfolders (from `all_folders`) stay archived so only the chosen folder
/// comes out of the archive. Notebooks lying directly in a released ancestor are no longer archived afterwards.
pub fn unarchive_folder(
    text: Option<&str>,
    path: &str,
    all_folders: &[String],
) -> Result<String, String> {
    edit_library(text, |object| {
        let mut items = string_list(object, "archivedFolders");
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let prefixes: Vec<String> = (1..=segments.len())
            .map(|i| segments[..i].join("/"))
            .collect();
        let released: Vec<String> = prefixes
            .iter()
            .filter(|p| items.contains(p))
            .cloned()
            .collect();
        // Individually archived subfolders come out too (the folder should be back as a whole).
        let below = format!("{path}/");
        items.retain(|f| !prefixes.contains(f) && !f.starts_with(&below));
        // Ancestors (not the folder itself): their other direct subfolders stay archived.
        for (depth, ancestor) in prefixes
            .iter()
            .enumerate()
            .take(prefixes.len().saturating_sub(1))
        {
            if !released.contains(ancestor) {
                continue;
            }
            let on_path = &prefixes[depth + 1];
            for folder in all_folders {
                let parent = folder.rsplit_once('/').map(|(p, _)| p);
                if parent == Some(ancestor.as_str()) && folder != on_path && !items.contains(folder)
                {
                    items.push(folder.clone());
                }
            }
        }
        put_sorted(object, "archivedFolders", items);
        Ok(())
    })
}

/// Which folder mark [`set_folder_flag`] changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderFlag {
    Favorite,
    Archived,
}

/// Reads `_library.json`, changes it as an object and writes it back. Damaged content is never overwritten.
fn edit_library(
    text: Option<&str>,
    edit: impl FnOnce(&mut serde_json::Map<String, Value>) -> Result<(), String>,
) -> Result<String, String> {
    let mut root = match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => serde_json::from_str::<Value>(t)
            .map_err(|e| format!("_library.json ist beschädigt: {e}"))?,
        None => Value::Object(Default::default()),
    };
    let object = root
        .as_object_mut()
        .ok_or("_library.json ist kein Objekt.")?;
    edit(object)?;
    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

/// A `.kritzel` file in the folder `_data`.
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub name: String,
    pub meta: DocMeta,
}

/// Result of [`dedupe`]: one file per notebook ID.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Deduped {
    /// Index of the shown file per notebook (newest first by modification time).
    pub shown: Vec<usize>,
    /// Shown file → names of the other files with the same ID (OneDrive conflict copies).
    pub conflict: BTreeMap<usize, Vec<String>>,
    /// Shown files that are not called `<id>.kritzel` (the tablet only looks at those).
    pub copy: BTreeSet<usize>,
    pub copies: usize,
    pub names: Vec<String>,
}

/// The same notebook ID in several files: show the newer one, remember the others (web P6).
pub fn dedupe(list: &[FileEntry]) -> Deduped {
    let own = |e: &FileEntry| e.name == format!("{}.kritzel", e.meta.id);
    let mut by: Vec<(String, Vec<usize>)> = Vec::new();
    let mut pos: HashMap<&str, usize> = HashMap::new();
    for (i, e) in list.iter().enumerate() {
        match pos.get(e.meta.id.as_str()) {
            Some(&g) => by[g].1.push(i),
            None => {
                pos.insert(&e.meta.id, by.len());
                by.push((e.meta.id.clone(), vec![i]));
            }
        }
    }
    let mut out = Deduped::default();
    for (_, mut g) in by {
        g.sort_by(|&a, &b| {
            list[b]
                .meta
                .modified
                .cmp(&list[a].meta.modified)
                .then_with(|| own(&list[b]).cmp(&own(&list[a])))
        });
        let win = g[0];
        out.shown.push(win);
        if g.len() > 1 {
            out.conflict
                .insert(win, g[1..].iter().map(|&i| list[i].name.clone()).collect());
            out.copies += g.len() - 1;
            out.names.extend(g.iter().map(|&i| list[i].name.clone()));
        }
        if !own(&list[win]) {
            out.copy.insert(win);
        }
    }
    out
}

/// Notebooks in an unresolved conflict of the tablet app: 2 = conflict copy, 1 = original with copy.
/// Old copies without the `conflict` field are recognized by the title "… (lokal, Konflikt …)".
pub fn conflict_kinds(list: &[&DocMeta]) -> HashMap<String, u8> {
    let copies = crate::conflict::conflict_originals(list);
    let mut out = HashMap::new();
    for of in copies.values().filter(|of| !of.is_empty()) {
        out.insert(of.clone(), 1);
    }
    for id in copies.into_keys() {
        out.insert(id, 2);
    }
    out
}

/// Content of `_data/_library.json` (written by the tablet).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LibraryInfo {
    pub trashed: BTreeSet<String>,
    pub archived_folders: BTreeSet<String>,
    pub fav_folders: BTreeSet<String>,
    /// Empty folders (valid relative paths).
    pub folders: BTreeSet<String>,
    /// Old folder colors (before `_folders.json`): path → base color.
    pub folder_colors: BTreeMap<String, i64>,
}

fn strings(v: Option<&Value>) -> BTreeSet<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Reads `_library.json`. `None` if the file is not valid JSON.
pub fn parse_library(text: &str) -> Option<LibraryInfo> {
    let lj: Value = serde_json::from_str(text).ok()?;
    let folders = strings(lj.get("folders"))
        .into_iter()
        .filter(|x| !x.is_empty() && !x.starts_with('/') && !x.contains(".."))
        .collect();
    let folder_colors = lj
        .get("folderColors")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| {
                    v.as_f64()
                        .filter(|c| *c >= 0.0)
                        .map(|c| (k.clone(), c as i64))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(LibraryInfo {
        trashed: strings(lj.get("trashed")),
        archived_folders: strings(lj.get("archivedFolders")),
        fav_folders: strings(lj.get("favFolders")),
        folders,
        folder_colors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgetting_trashed_ids_keeps_other_fields() {
        let text = r#"{"trashed":["a","b","c"],"favFolders":["X"],"zukunft":1}"#;
        let out = forget_trashed(Some(text), &["a", "c"]).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["trashed"], serde_json::json!(["b"]));
        assert_eq!(v["favFolders"], serde_json::json!(["X"]));
        assert_eq!(v["zukunft"], 1);
        assert!(forget_trashed(Some(r#"{"trashed":5}"#), &["a"]).is_err());
        let none = forget_trashed(None, &["a"]).unwrap();
        assert!(serde_json::from_str::<Value>(&none)
            .unwrap()
            .get("trashed")
            .is_none());
    }

    #[test]
    fn notebook_files_are_named_after_their_title_without_collisions() {
        let none = |_: &str| false;
        assert_eq!(notebook_file_name("Serie 3", none), "Serie 3.kritzel");
        assert_eq!(
            notebook_file_name("Mathe: Übung 1/2?", none),
            "Mathe_ Übung 1_2_.kritzel"
        );
        assert_eq!(notebook_file_name("  ...  ", none), "Notizbuch.kritzel");
        assert_eq!(notebook_file_name("con", none), "con_.kritzel");
        assert_eq!(notebook_file_name("Ende. ", none), "Ende.kritzel");
        let taken = ["serie 3.kritzel", "serie 3 (2).kritzel"];
        assert_eq!(
            notebook_file_name("Serie 3", |name| taken
                .contains(&name.to_lowercase().as_str())),
            "Serie 3 (3).kritzel"
        );
    }
}

#[cfg(test)]
mod unarchive_tests {
    use super::*;

    fn archived(text: &str) -> Vec<String> {
        let mut v: Vec<String> = parse_library(text)
            .unwrap()
            .archived_folders
            .into_iter()
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_folder_inside_an_archived_tree_can_be_taken_out_alone() {
        let all: Vec<String> = ["A", "A/B", "A/C", "A/B/D"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let text = r#"{"archivedFolders":["A"],"favFolders":["X"]}"#;
        // Fetch A/B: A is released, A/C stays archived; A/B/D is still reachable via A/B and free.
        let out = unarchive_folder(Some(text), "A/B", &all).unwrap();
        assert_eq!(archived(&out), ["A/C"]);
        assert!(out.contains("favFolders"), "andere Felder bleiben");
        // Fetch the root folder: everything free.
        let out = unarchive_folder(Some(text), "A", &all).unwrap();
        assert!(archived(&out).is_empty());
        // A folder that is only a container for archived subfolders: everything inside comes out.
        let text2 = r#"{"archivedFolders":["A/B","A/C","Z"]}"#;
        let out = unarchive_folder(Some(text2), "A", &all).unwrap();
        assert_eq!(archived(&out), ["Z"]);
        // A folder that is not archived at all: unchanged.
        let out = unarchive_folder(Some(r#"{"archivedFolders":["Z"]}"#), "A/B", &all).unwrap();
        assert_eq!(archived(&out), ["Z"]);
    }

    #[test]
    fn dragged_tabs_keep_their_order_and_new_notebooks_come_last() {
        let ids = ["a", "b", "c", "d"];
        assert_eq!(
            tab_order(&ids, &[]),
            vec![0, 1, 2, 3],
            "without an own order: as before"
        );
        let order = move_tab(&[], &ids, "d", Some("b"));
        assert_eq!(order, vec!["a", "d", "b", "c"]);
        assert_eq!(tab_order(&ids, &order), vec![0, 3, 1, 2]);
        // A new notebook appears at the end; another group's order stays.
        let mut with_other = vec!["x".to_string(), "y".to_string()];
        with_other.extend(order.iter().cloned());
        let ids2 = ["a", "b", "c", "d", "e"];
        assert_eq!(tab_order(&ids2, &with_other), vec![0, 3, 1, 2, 4]);
        let moved = move_tab(&with_other, &["a", "d", "b", "c", "e"], "a", None);
        assert_eq!(moved, vec!["x", "y", "d", "b", "c", "e", "a"]);
    }

    #[test]
    fn sorting_the_tabs_of_a_group_keeps_other_groups() {
        let order: Vec<String> = ["x", "c", "y", "a"].map(String::from).to_vec();
        let sorted = sort_tabs(&order, &["a", "b", "c"]);
        assert_eq!(sorted, vec!["x", "y", "a", "b", "c"]);
        assert_eq!(tab_order(&["c", "b", "a"], &sorted), vec![2, 1, 0]);
    }
}
