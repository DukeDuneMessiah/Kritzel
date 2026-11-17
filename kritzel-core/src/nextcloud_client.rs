//! Interaction with the Nextcloud desktop client, pure rules without files and network (procedure:
//! `docs/NEXTCLOUD.md`).
//!
//! - Settings file `nextcloud.cfg` (Qt INI): which local folders the client syncs with which Nextcloud folder.
//! - The client's socket interface (the same one Explorer uses to draw its check marks): lines `COMMAND:argument\n`,
//!   the answer to `RETRIEVE_FILE_STATUS:<path>` is `STATUS:<state>:<path>`; afterwards the client sends changes in the
//!   same folder on its own. Windows: named pipe `\\.\pipe\nextcloud-<user>`, Linux:
//!   `$XDG_RUNTIME_DIR/Nextcloud/socket`,
//!   macOS: no socket interface (XPC).
//! - The client's conflict files: `Name (conflicted copy [user ]2026-11-11 123456).ext`, `Name (case clash from
//!   …).ext`, old `Name_conflict-20190328-182342.ext`.
//! - Files on demand: Windows placeholders carry `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`; the Linux client creates
//!   `Name.ext.nextcloud` with one byte.

/// A folder the client syncs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientFolder {
    /// `https://cloud.example.org` (without a trailing slash).
    pub server: String,
    /// User ID for WebDAV (`dav_user`).
    pub user: String,
    pub display_name: String,
    /// Local folder with `/` as separator, without a trailing slash.
    pub local_path: String,
    /// Folder in Nextcloud from the account's root, without outer slashes (empty = whole account).
    pub target_path: String,
    /// Files on demand (`virtualFilesMode` is not `off`).
    pub virtual_files: bool,
    pub paused: bool,
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let inner = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Normalizes a local path: `/` as separator, without a trailing slash (except for `/` itself).
pub fn normalize_local(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Reads the folders of all accounts from `nextcloud.cfg`. Anything unknown is skipped; a broken file gives an empty
/// or shorter list, never an error.
pub fn parse_config(text: &str) -> Vec<ClientFolder> {
    use std::collections::BTreeMap;
    let mut section = String::new();
    // account → key → value, and (account, group, folder) → key → value.
    let mut accounts: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut folders: BTreeMap<(String, String, String), BTreeMap<String, String>> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_owned();
            continue;
        }
        if section != "Accounts" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let parts: Vec<&str> = key.trim().split(['\\', '/']).collect();
        let value = unquote(value);
        match parts.as_slice() {
            [account, field] => {
                accounts
                    .entry((*account).to_owned())
                    .or_default()
                    .insert((*field).to_owned(), value);
            }
            [account, group, folder, field]
                if matches!(
                    *group,
                    "Folders" | "Multifolders" | "FoldersWithPlaceholders"
                ) =>
            {
                folders
                    .entry((
                        (*account).to_owned(),
                        (*group).to_owned(),
                        (*folder).to_owned(),
                    ))
                    .or_default()
                    .insert((*field).to_owned(), value);
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for ((account, group, _), fields) in folders {
        let Some(local) = fields.get("localPath").filter(|p| !p.trim().is_empty()) else {
            continue;
        };
        let info = accounts.get(&account);
        let get = |k: &str| info.and_then(|i| i.get(k)).cloned().unwrap_or_default();
        let mode = fields
            .get("virtualFilesMode")
            .map(String::as_str)
            .unwrap_or("off");
        let truthy = |v: Option<&String>| v.is_some_and(|v| v == "true" || v == "1");
        out.push(ClientFolder {
            server: get("url").trim_end_matches('/').to_owned(),
            user: {
                let dav = get("dav_user");
                if dav.is_empty() {
                    get("user")
                } else {
                    dav
                }
            },
            display_name: get("displayName"),
            local_path: normalize_local(local),
            target_path: fields
                .get("targetPath")
                .map(|t| t.trim_matches('/').to_owned())
                .unwrap_or_default(),
            virtual_files: (mode != "off" && !mode.is_empty())
                || group == "FoldersWithPlaceholders"
                || truthy(fields.get("usePlaceholders")),
            paused: truthy(fields.get("paused")),
        });
    }
    out
}

/// The folder synced by the client in which `path` lies, and the path inside it (with `/`, empty = the folder itself).
/// `case_insensitive` for Windows. With nested folders the longest wins.
pub fn folder_for<'a>(
    path: &str,
    folders: &'a [ClientFolder],
    case_insensitive: bool,
) -> Option<(&'a ClientFolder, String)> {
    let path = normalize_local(path);
    let fold = |s: &str| {
        if case_insensitive {
            s.to_lowercase()
        } else {
            s.to_owned()
        }
    };
    let folded = fold(&path);
    folders
        .iter()
        .filter_map(|f| {
            let root = fold(&f.local_path);
            let rest = folded.strip_prefix(&root)?;
            if !(rest.is_empty() || rest.starts_with('/')) {
                return None;
            }
            // Remainder from the original path (case preserved).
            let relative = path[path.len() - rest.len()..].trim_matches('/').to_owned();
            Some((f, relative, root.len()))
        })
        .max_by_key(|(_, _, len)| *len)
        .map(|(f, relative, _)| (f, relative))
}

/// Path in Nextcloud (from the account's root) for a path in the synced folder.
pub fn remote_path(folder: &ClientFolder, relative: &str) -> String {
    [folder.target_path.as_str(), relative.trim_matches('/')]
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("/")
}

// ---------- Socket ----------

/// Name of the client's named pipe on Windows (`USERNAME` from the environment, like the client itself).
pub fn windows_pipe_name(user: &str) -> String {
    format!(r"\\.\pipe\nextcloud-{user}")
}

/// The client's socket on Linux.
pub fn linux_socket_path(runtime_dir: &str) -> String {
    format!("{}/Nextcloud/socket", runtime_dir.trim_end_matches('/'))
}

/// State of a file according to the client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FileState {
    /// Unknown or not in a synced folder (`NOP`).
    #[default]
    None,
    /// Currently syncing or new (`SYNC`, `NEW`).
    Sync,
    /// Abgeglichen (`OK`).
    Ok,
    /// Excluded or with a warning (`IGNORE`).
    Warning,
    /// Sync error (`ERROR`).
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClientStatus {
    pub state: FileState,
    /// Geteilt (`+SWM`).
    pub shared: bool,
}

pub fn parse_status(code: &str) -> ClientStatus {
    let (base, shared) = match code.strip_suffix("+SWM") {
        Some(base) => (base, true),
        None => (code, false),
    };
    let state = match base {
        "OK" => FileState::Ok,
        "SYNC" | "NEW" => FileState::Sync,
        "IGNORE" => FileState::Warning,
        "ERROR" => FileState::Error,
        _ => FileState::None,
    };
    ClientStatus {
        state,
        shared: shared && state != FileState::None,
    }
}

/// One line from the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketMessage {
    Status {
        status: ClientStatus,
        path: String,
    },
    RegisterPath(String),
    UnregisterPath(String),
    /// A sync of the folder is finished: query the states again.
    UpdateView(String),
    Other,
}

/// Parses a line. Paths on Windows themselves contain `:` (`C:\…`): only split at the first colons.
pub fn parse_socket_line(line: &str) -> SocketMessage {
    let line = line.trim_end_matches(['\r', '\n']);
    let line = line.strip_prefix("BROADCAST:").unwrap_or(line);
    let Some((command, rest)) = line.split_once(':') else {
        return SocketMessage::Other;
    };
    match command {
        "STATUS" => match rest.split_once(':') {
            Some((code, path)) => SocketMessage::Status {
                status: parse_status(code),
                path: path.to_owned(),
            },
            None => SocketMessage::Other,
        },
        "REGISTER_PATH" => SocketMessage::RegisterPath(rest.to_owned()),
        "UNREGISTER_PATH" => SocketMessage::UnregisterPath(rest.to_owned()),
        "UPDATE_VIEW" => SocketMessage::UpdateView(rest.to_owned()),
        _ => SocketMessage::Other,
    }
}

/// Request for the state of a file (path with the system's separators, without a trailing slash).
pub fn status_request(native_path: &str) -> String {
    format!("RETRIEVE_FILE_STATUS:{native_path}\n")
}

/// Have files on demand downloaded and kept locally.
pub fn make_available_request(native_paths: &[String]) -> String {
    format!("MAKE_AVAILABLE_LOCALLY:{}\n", native_paths.join("\u{1e}"))
}

/// Opens the client's share window for a file.
pub fn share_request(native_path: &str) -> String {
    format!("SHARE:{native_path}\n")
}

// ---------- Conflict files and placeholders ----------

/// Removes a client conflict suffix from a file name: `Serie 3 (conflicted copy 2026-11-11 123456).kritzel`
/// → `Serie 3.kritzel`. `None` if the name does not belong to a conflict file of the client.
pub fn conflict_base_name(name: &str) -> Option<String> {
    for marker in [
        " (conflicted copy ",
        " (case clash from ",
        "(conflicted copy ",
        "(case clash from ",
    ] {
        if let Some(start) = name.rfind(marker) {
            let close = start + name[start..].find(')')?;
            let mut base = format!("{}{}", &name[..start], &name[close + 1..]);
            if base.is_empty() {
                base = name.to_owned();
            }
            return Some(base);
        }
    }
    let start = name.rfind("_conflict-")?;
    let tail = &name[start + "_conflict-".len()..];
    let stamp = tail
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(tail.len());
    (stamp > 0).then(|| format!("{}{}", &name[..start], &tail[stamp..]))
}

pub fn is_conflict_file(name: &str) -> bool {
    conflict_base_name(name).is_some()
}

/// Extension of the Linux client's placeholders (files on demand).
pub const PLACEHOLDER_SUFFIX: &str = ".nextcloud";

/// `Serie 3.kritzel.nextcloud` with size 1 → `Serie 3.kritzel`.
pub fn placeholder_target(name: &str, size: u64) -> Option<&str> {
    name.strip_suffix(PLACEHOLDER_SUFFIX)
        .filter(|t| !t.is_empty() && size <= 1)
}

/// Windows: the file only exists in the cloud (reading would download it).
pub fn windows_is_dehydrated(attributes: u32) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attributes
        & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_OFFLINE)
        != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = r#"[General]
clientVersion=3.14.2

[Accounts]
0\Folders\1\localPath=C:/Users/Anna/Nextcloud/
0\Folders\1\targetPath=/
0\Folders\1\paused=false
0\Folders\1\virtualFilesMode=off
0\FoldersWithPlaceholders\2\localPath=C:/Users/Anna/Uni/
0\FoldersWithPlaceholders\2\targetPath=/01_Uni
0\FoldersWithPlaceholders\2\virtualFilesMode=wincfapi
0\dav_user=anna
0\displayName=Anna M.
0\url=https://cloud.example.org/
version=13
"#;

    #[test]
    fn the_client_config_names_folders_and_server() {
        let folders = parse_config(CFG);
        assert_eq!(folders.len(), 2);
        let main = &folders[0];
        assert_eq!(main.local_path, "C:/Users/Anna/Nextcloud");
        assert_eq!(main.target_path, "");
        assert_eq!(main.server, "https://cloud.example.org");
        assert_eq!(main.user, "anna");
        assert!(!main.virtual_files);
        let uni = &folders[1];
        assert_eq!(uni.target_path, "01_Uni");
        assert!(uni.virtual_files);
        assert!(parse_config("kaputt\n[Accounts]\nx").is_empty());
    }

    #[test]
    fn a_local_path_maps_to_the_folder_in_the_nextcloud() {
        let folders = parse_config(CFG);
        let (folder, relative) =
            folder_for(r"c:\users\anna\Nextcloud\Mathe\00_Kritzel", &folders, true).unwrap();
        assert_eq!(folder.local_path, "C:/Users/Anna/Nextcloud");
        assert_eq!(relative, "Mathe/00_Kritzel");
        assert_eq!(remote_path(folder, &relative), "Mathe/00_Kritzel");
        let (uni, rel) = folder_for("C:/Users/Anna/Uni/Physik 2", &folders, false).unwrap();
        assert_eq!(remote_path(uni, &rel), "01_Uni/Physik 2");
        assert!(folder_for("C:/Users/Anna/NextcloudX/a", &folders, true).is_none());
        assert!(folder_for("C:/Users/Anna/Nextcloud/a", &folders, false).is_some());
        assert!(folder_for("c:/users/anna/nextcloud/a", &folders, false).is_none());
    }

    #[test]
    fn socket_lines_are_read_even_with_windows_paths() {
        assert_eq!(
            parse_socket_line("STATUS:OK+SWM:C:\\Users\\Anna\\Nextcloud\\a.kritzel\n"),
            SocketMessage::Status {
                status: ClientStatus {
                    state: FileState::Ok,
                    shared: true
                },
                path: "C:\\Users\\Anna\\Nextcloud\\a.kritzel".into()
            }
        );
        assert_eq!(
            parse_socket_line("REGISTER_PATH:/home/anna/Nextcloud"),
            SocketMessage::RegisterPath("/home/anna/Nextcloud".into())
        );
        assert_eq!(parse_status("NOP+SWM"), ClientStatus::default());
        assert_eq!(parse_status("SYNC").state, FileState::Sync);
        assert_eq!(parse_status("IGNORE").state, FileState::Warning);
        assert_eq!(parse_status("ERROR").state, FileState::Error);
        assert_eq!(parse_socket_line("GARBAGE"), SocketMessage::Other);
        assert_eq!(status_request("C:\\a"), "RETRIEVE_FILE_STATUS:C:\\a\n");
        assert_eq!(
            make_available_request(&["a".into(), "b".into()]),
            "MAKE_AVAILABLE_LOCALLY:a\u{1e}b\n"
        );
        assert_eq!(windows_pipe_name("Anna"), r"\\.\pipe\nextcloud-Anna");
        assert_eq!(
            linux_socket_path("/run/user/1000/"),
            "/run/user/1000/Nextcloud/socket"
        );
    }

    #[test]
    fn conflict_files_of_the_client_lead_back_to_their_original() {
        assert_eq!(
            conflict_base_name("Serie 3 (conflicted copy 2026-11-11 123456).kritzel").as_deref(),
            Some("Serie 3.kritzel")
        );
        assert_eq!(
            conflict_base_name("Serie 3 (conflicted copy anna 2026-11-11 123456).kritzel")
                .as_deref(),
            Some("Serie 3.kritzel")
        );
        assert_eq!(
            conflict_base_name("Serie 3 (case clash from 2026-11-11 123456).kritzel").as_deref(),
            Some("Serie 3.kritzel")
        );
        assert_eq!(
            conflict_base_name("Serie 3_conflict-20190328-182342.kritzel").as_deref(),
            Some("Serie 3.kritzel")
        );
        assert_eq!(conflict_base_name("Serie 3.kritzel"), None);
        assert_eq!(conflict_base_name("Serie_conflict-x.kritzel"), None);
    }

    #[test]
    fn placeholders_are_recognised_without_reading_them() {
        assert_eq!(
            placeholder_target("a.kritzel.nextcloud", 1),
            Some("a.kritzel")
        );
        assert_eq!(placeholder_target("a.kritzel.nextcloud", 5000), None);
        assert_eq!(placeholder_target("a.kritzel", 1), None);
        assert!(windows_is_dehydrated(0x0040_0020));
        assert!(!windows_is_dehydrated(0x20));
    }
}
