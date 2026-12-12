//! Interplay with the Nextcloud desktop client (host part): find the settings file, status per file via the
//! client's socket interface (own thread, never in the frame), detect on-demand files and have them downloaded.
//! Rules and formats in the core (`kritzel_core::nextcloud_client`), flow in `docs/NEXTCLOUD.md`.
//!
//! If the client is not running or does not exist (new Android app, macOS), all functions silently return nothing:
//! Kritzel then works as before.

use kritzel_core::nextcloud_client::{self as ncc, ClientFolder, ClientStatus, SocketMessage};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The client's settings file (`nextcloud.cfg`), if it exists.
pub fn config_file() -> Option<PathBuf> {
    let file = if cfg!(target_os = "android") {
        return None;
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("Nextcloud")
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Preferences/Nextcloud")
    } else {
        // Linux: the native client and the Flatpak (`com.nextcloud.desktopclient.nextcloud`, whose settings live in
        // its sandbox under `~/.var/app`). The Flatpak shares the socket in `$XDG_RUNTIME_DIR/Nextcloud`, so only
        // the settings file needs a second place to look (user report 2026-12-12: client not detected).
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = [
            std::env::var_os("XDG_CONFIG_HOME").map(|c| PathBuf::from(c).join("Nextcloud")),
            home.as_ref().map(|h| h.join(".config/Nextcloud")),
            home.as_ref()
                .map(|h| h.join(".var/app/com.nextcloud.desktopclient.nextcloud/config/Nextcloud")),
        ];
        return candidates
            .into_iter()
            .flatten()
            .map(|dir| dir.join("nextcloud.cfg"))
            .find(|file| file.is_file());
    }
    .join("nextcloud.cfg");
    file.is_file().then_some(file)
}

/// Folders the client syncs (empty if there is no client).
pub fn client_folders() -> Vec<ClientFolder> {
    config_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|text| ncc::parse_config(&text))
        .unwrap_or_default()
}

/// Without the Windows prefix `\\?\` (from `canonicalize`), so paths match those of the client.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

/// Does the client sync the folder? Then: its folder and the path in Nextcloud.
pub fn client_folder_of(dir: &Path, folders: &[ClientFolder]) -> Option<(ClientFolder, String)> {
    let (folder, relative) = ncc::folder_for(&plain(dir), folders, cfg!(windows))?;
    let remote = ncc::remote_path(folder, &relative);
    Some((folder.clone(), remote))
}

/// Path as the client writes it (system separator, no trailing slash).
fn native(path: &Path) -> String {
    let text = ncc::normalize_local(&plain(path));
    if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text
    }
}

/// Key for comparisons (Windows case-insensitive).
fn key(path: &str) -> String {
    let text = ncc::normalize_local(path);
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// Connection to the running client, `None` without a client.
fn connect() -> Option<Box<dyn Stream>> {
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").ok()?;
        let pipe = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(ncc::windows_pipe_name(&user))
            .ok()?;
        Some(Box::new(pipe))
    }
    #[cfg(all(unix, not(target_os = "android"), not(target_os = "macos")))]
    {
        let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
        let socket =
            std::os::unix::net::UnixStream::connect(ncc::linux_socket_path(&runtime)).ok()?;
        Some(Box::new(socket))
    }
    #[cfg(not(any(
        windows,
        all(unix, not(target_os = "android"), not(target_os = "macos"))
    )))]
    {
        None
    }
}

/// Sends the client a command without a response. `false` if no client is running.
fn send_command(line: &str) -> bool {
    match connect() {
        Some(mut stream) => stream
            .write_all(line.as_bytes())
            .and_then(|()| stream.flush())
            .is_ok(),
        None => false,
    }
}

/// Status of a storage location's notebooks according to the client. A thread holds the connection, queries each file
/// once and then accepts the changes the client sends on its own. The library only reads the table (via
/// [`Self::version`] only when something changed).
#[derive(Clone, Default)]
pub struct ClientWatch {
    states: Arc<Mutex<HashMap<String, ClientStatus>>>,
    generation: Arc<AtomicU64>,
    version: Arc<AtomicU64>,
}

impl ClientWatch {
    /// Watches `files` (replaces an earlier watch). Without a client the thread ends immediately.
    pub fn watch(&self, ctx: &eframe::egui::Context, files: Vec<PathBuf>) {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        if let Ok(mut states) = self.states.lock() {
            states.clear();
        }
        self.version.fetch_add(1, Ordering::Relaxed);
        if files.is_empty() || cfg!(target_os = "android") {
            return;
        }
        let (this, ctx) = (self.clone(), ctx.clone());
        std::thread::spawn(move || {
            let wanted: HashSet<String> = files.iter().map(|f| key(&native(f))).collect();
            // After `UPDATE_VIEW` (a client sync finished) reconnect and query again, at most a few times
            // per minute; without a client stop right away.
            for _ in 0..1000 {
                let Some(mut stream) = connect() else { return };
                let requests: String = files
                    .iter()
                    .map(|f| ncc::status_request(&native(f)))
                    .collect();
                if stream
                    .write_all(requests.as_bytes())
                    .and_then(|()| stream.flush())
                    .is_err()
                {
                    return;
                }
                let mut again = false;
                for line in BufReader::new(stream).lines() {
                    if this.generation.load(Ordering::Relaxed) != generation {
                        return;
                    }
                    let Ok(line) = line else { return };
                    match ncc::parse_socket_line(&line) {
                        SocketMessage::Status { status, path } => {
                            let k = key(&path);
                            if !wanted.contains(&k) {
                                continue;
                            }
                            let changed = this
                                .states
                                .lock()
                                .map(|mut s| s.insert(k, status) != Some(status))
                                .unwrap_or(false);
                            if changed {
                                this.version.fetch_add(1, Ordering::Relaxed);
                                ctx.request_repaint();
                            }
                        }
                        SocketMessage::UpdateView(_) => {
                            again = true;
                            break;
                        }
                        _ => {}
                    }
                }
                if !again || this.generation.load(Ordering::Relaxed) != generation {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
    }

    /// Counter that increases on every change.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }

    /// Copy of the table (keys like [`state_key`]).
    pub fn snapshot(&self) -> HashMap<String, ClientStatus> {
        self.states.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Key of a file in [`ClientWatch::snapshot`].
pub fn state_key(path: &Path) -> String {
    key(&native(path))
}

/// Open the client's share window for a file. `false` if no client is running.
pub fn share(path: &Path) -> bool {
    send_command(&ncc::share_request(&native(path)))
}

/// Is the file only in the cloud (on-demand files)? Reads only the file attributes for this, never the content.
pub fn is_dehydrated(path: &Path, name: &str) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    ncc::placeholder_target(name, meta.len()).is_some()
        || windows_meta_is_dehydrated(&meta)
        || (meta.is_file() && linux_xattr_placeholder(path))
}

/// Linux client in `xattr` mode (files on demand without the `.nextcloud` suffix): the placeholder keeps its real
/// name and carries the extended attribute `user.nextcloud.hydrate_exec`. Asks only for the attribute's size, never
/// reads the file.
#[cfg(target_os = "linux")]
fn linux_xattr_placeholder(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let name = c"user.nextcloud.hydrate_exec";
    // SAFETY: both strings are NUL-terminated and live for the call; size 0 with a null buffer only asks for the
    // length of the value.
    let len = unsafe { libc::getxattr(c_path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) };
    len >= 0
}

#[cfg(not(target_os = "linux"))]
fn linux_xattr_placeholder(_path: &Path) -> bool {
    false
}

#[cfg(windows)]
fn windows_meta_is_dehydrated(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    ncc::windows_is_dehydrated(meta.file_attributes())
}

#[cfg(not(windows))]
fn windows_meta_is_dehydrated(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Downloads an on-demand file (call in the background). Windows: reading fetches the content via the system's
/// cloud files; Kritzel additionally asks the client to keep it locally. Linux: the client downloads placeholders
/// `….nextcloud` on request; Kritzel waits up to two minutes for the real file.
pub fn hydrate(path: &Path) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if let Some(target) = ncc::placeholder_target(&name, size) {
        let real = path.with_file_name(target);
        // Clients differ in which name they expect (with or without the suffix): ask for both.
        if !send_command(&ncc::make_available_request(&[native(path), native(&real)])) {
            return Err(
                "Der Nextcloud-Client läuft nicht: Datei dort „Lokal verfügbar machen“.".into(),
            );
        }
        for _ in 0..240 {
            if real.is_file() && !path.exists() {
                return Ok(real);
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        return Err("Der Nextcloud-Client hat die Datei noch nicht geladen.".into());
    }
    if linux_xattr_placeholder(path) {
        // `xattr` mode: reading would only return the empty placeholder. The client replaces the file in place and
        // drops the attribute when the download is done.
        if !send_command(&ncc::make_available_request(&[native(path)])) {
            return Err(
                "Der Nextcloud-Client läuft nicht: Datei dort „Lokal verfügbar machen“.".into(),
            );
        }
        for _ in 0..240 {
            if !linux_xattr_placeholder(path) && path.is_file() {
                return Ok(path.to_path_buf());
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        return Err("Der Nextcloud-Client hat die Datei noch nicht geladen.".into());
    }
    let _ = send_command(&ncc::make_available_request(&[native(path)]));
    let mut file = std::fs::File::open(path).map_err(|e| format!("Laden: {e}"))?;
    let mut buffer = vec![0u8; 256 * 1024];
    while file.read(&mut buffer).map_err(|e| format!("Laden: {e}"))? > 0 {}
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_ignore_separators_and_on_windows_case() {
        assert_eq!(
            state_key(Path::new("C:/A/b.kritzel")),
            state_key(Path::new(r"C:\A\b.kritzel"))
        );
        if cfg!(windows) {
            assert_eq!(
                state_key(Path::new(r"\\?\C:\A\B.kritzel")),
                state_key(Path::new(r"c:\a\b.kritzel"))
            );
        }
    }

    #[test]
    fn placeholders_of_the_linux_client_are_found_by_name_and_size() {
        let dir = std::env::temp_dir().join(format!("kritzel-ncc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ph = dir.join("Serie.kritzel.nextcloud");
        std::fs::write(&ph, b" ").unwrap();
        let real = dir.join("Echt.kritzel");
        std::fs::write(&real, b"PK....").unwrap();
        assert!(is_dehydrated(&ph, "Serie.kritzel.nextcloud"));
        assert!(!is_dehydrated(&real, "Echt.kritzel"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn placeholders_of_the_xattr_mode_are_found_by_their_attribute() {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::env::temp_dir().join(format!("kritzel-ncc-x-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ph = dir.join("Serie.kritzel");
        std::fs::write(&ph, b"").unwrap();
        let c_path = std::ffi::CString::new(ph.as_os_str().as_bytes()).unwrap();
        let value = b"nextcloud";
        // SAFETY: NUL-terminated strings and a buffer of the given length.
        let set = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                c"user.nextcloud.hydrate_exec".as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
            )
        };
        // Some file systems (old tmpfs) have no user attributes: nothing to check there.
        if set == 0 {
            assert!(is_dehydrated(&ph, "Serie.kritzel"));
        }
        let plain = dir.join("Echt.kritzel");
        std::fs::write(&plain, b"PK....").unwrap();
        assert!(!is_dehydrated(&plain, "Echt.kritzel"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
