//! Platform I/O only; format and document commands stay in kritzel-core.
#[cfg(not(target_arch = "wasm32"))]
pub use std::fs;

use kritzel_core::{DocMeta, KritzelFile};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

pub struct PickedFile {
    pub name: String,
    pub bytes: Vec<u8>,
    /// Path of the chosen file; unknown in the browser.
    pub path: Option<PathBuf>,
}

/// Reads a linked file again (not possible in the browser).
pub fn read_linked(path: &Path) -> Result<Vec<u8>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    return fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        Err("Verknüpfte Dateien gibt es im Browser nicht.".into())
    }
}

/// Last change of a file in milliseconds; 0 if unknown (browser).
pub fn modified_ms(path: &Path) -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    return fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |at| at.as_millis() as i64);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        0
    }
}

/// The first `max` bytes of a file.
pub fn read_start(path: &Path, max: usize) -> std::io::Result<Vec<u8>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Read;
        let mut out = Vec::new();
        fs::File::open(path)?
            .take(max as u64)
            .read_to_end(&mut out)?;
        Ok(out)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut bytes = fs::read(path)?;
        bytes.truncate(max);
        Ok(bytes)
    }
}

/// Replaces a file in one step: after a crash either the old or the new content is there. A linked file (symbolic
/// link) stays linked.
pub fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let real = fs::canonicalize(path);
        write_linked(real.as_deref().unwrap_or(path), bytes)
    }
    #[cfg(target_arch = "wasm32")]
    fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Writes a linked file via a sibling file and a rename, so it is never half-written.
pub fn write_linked(path: &Path, bytes: &[u8]) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Write;
        let name = path.file_name().ok_or("Ungültiger Dateiname.")?;
        let tmp = path.with_file_name(format!(".{}.kritzel-tmp", name.to_string_lossy()));
        let result = (|| {
            let mut out = fs::File::create(&tmp)?;
            out.write_all(bytes)?;
            out.sync_all()?;
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        let written = result.map_err(|e| format!("{}: {e}", path.display()));
        // Android: files from "Save as" live in the app cache and are copied to the chosen location
        // after writing (Java helper, see dialoge.rs).
        #[cfg(target_os = "android")]
        let written = written.and_then(|()| crate::dialoge::commit_save(path));
        written
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, bytes);
        Err("Verknüpfte Dateien gibt es im Browser nicht.".into())
    }
}

pub type FilePicker = mpsc::Receiver<Result<Option<PickedFile>, String>>;

/// Choose a save location (desktop only; the browser has no path).
#[cfg(not(target_arch = "wasm32"))]
pub fn pick_save_path(
    ctx: &eframe::egui::Context,
    title: &'static str,
    name: String,
    filter: (&'static str, &'static [&'static str]),
    directory: Option<PathBuf>,
) -> mpsc::Receiver<Option<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let path = crate::dialoge::save_file(title, name, filter, directory);
        let _ = tx.send(path);
        ctx.request_repaint();
    });
    rx
}

pub fn pick_file(
    ctx: &eframe::egui::Context,
    title: &'static str,
    filter: (&'static str, &'static [&'static str]),
    directory: Option<PathBuf>,
) -> FilePicker {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let result = crate::dialoge::pick_file(title, filter, directory)
            .map(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                fs::read(&path)
                    .map(|bytes| PickedFile {
                        name,
                        bytes,
                        path: Some(path.clone()),
                    })
                    .map_err(|error| error.to_string())
            })
            .transpose();
        let _ = tx.send(result);
        ctx.request_repaint();
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = directory;
        wasm_bindgen_futures::spawn_local(async move {
            let picked = rfd::AsyncFileDialog::new()
                .set_title(title)
                .add_filter(filter.0, filter.1)
                .pick_file()
                .await;
            let result = if let Some(file) = picked {
                Some(PickedFile {
                    name: file.file_name(),
                    bytes: file.read().await,
                    path: None,
                })
            } else {
                None
            };
            let _ = tx.send(Ok(result));
            ctx.request_repaint();
        });
    }
    rx
}

/// Multiple selection: all chosen files read, in the dialog's order. Empty = cancelled.
pub type FilesPicker = mpsc::Receiver<Result<Vec<PickedFile>, String>>;

/// Like [`pick_file`], but several files at once (read in the background, the UI keeps running).
pub fn pick_files(
    ctx: &eframe::egui::Context,
    title: &'static str,
    filter: (&'static str, &'static [&'static str]),
    directory: Option<PathBuf>,
) -> FilesPicker {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let result = crate::dialoge::pick_files(title, filter, directory)
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                fs::read(&path)
                    .map(|bytes| PickedFile {
                        name,
                        bytes,
                        path: Some(path.clone()),
                    })
                    .map_err(|error| format!("{}: {error}", path.display()))
            })
            .collect();
        let _ = tx.send(result);
        ctx.request_repaint();
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = directory;
        wasm_bindgen_futures::spawn_local(async move {
            let picked = rfd::AsyncFileDialog::new()
                .set_title(title)
                .add_filter(filter.0, filter.1)
                .pick_files()
                .await
                .unwrap_or_default();
            let mut files = Vec::with_capacity(picked.len());
            for file in picked {
                files.push(PickedFile {
                    name: file.file_name(),
                    bytes: file.read().await,
                    path: None,
                });
            }
            let _ = tx.send(Ok(files));
            ctx.request_repaint();
        });
    }
    rx
}

pub fn poll_files(picker: &mut Option<FilesPicker>) -> Option<Result<Vec<PickedFile>, String>> {
    let result = match picker.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Disconnected) => Err("Dateiauswahl wurde beendet.".into()),
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    *picker = None;
    Some(result)
}

pub fn poll_file(picker: &mut Option<FilePicker>) -> Option<Result<Option<PickedFile>, String>> {
    let result = match picker.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Disconnected) => Err("Dateiauswahl wurde beendet.".into()),
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    *picker = None;
    Some(result)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn wake_input(ctx: &eframe::egui::Context) {
    // egui schedules a second settling pass for a zero-delay request.
    // A hardware event needs one immediate pass. Widgets can request their
    // own follow-ups, including clearing an expired speculative stroke.
    ctx.request_repaint_after_for(
        std::time::Duration::from_nanos(1),
        eframe::egui::ViewportId::ROOT,
    );
}

/// Hovering needs only the pointer, once per panel frame.
#[cfg(any(windows, target_os = "linux"))]
pub const HOVER_WAKE_MS: u64 = 16;

#[cfg(target_os = "linux")]
pub fn wake_hover(ctx: &eframe::egui::Context) {
    ctx.request_repaint_after_for(
        std::time::Duration::from_millis(HOVER_WAKE_MS),
        eframe::egui::ViewportId::ROOT,
    );
}

pub fn read_notebook(path: &Path) -> Result<KritzelFile, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let result = kritzel_core::storage::read_archive(path);
    #[cfg(target_arch = "wasm32")]
    let result = KritzelFile::read(&fs::read(path).map_err(|error| error.to_string())?);
    result.map_err(|error| error.to_string())
}

pub fn read_notebook_meta(path: &Path) -> Result<DocMeta, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let result = kritzel_core::storage::read_archive_meta(path);
    #[cfg(target_arch = "wasm32")]
    let result = kritzel_core::read_meta(&fs::read(path).map_err(|error| error.to_string())?);
    result.map_err(|error| error.to_string())
}

pub fn read_notebook_preview(
    path: &Path,
) -> Result<Option<kritzel_core::archive::NotebookPreview>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let result = kritzel_core::storage::read_archive_preview(path);
    #[cfg(target_arch = "wasm32")]
    let result = kritzel_core::archive::read_preview_from(std::io::Cursor::new(
        fs::read(path).map_err(|error| error.to_string())?,
    ));
    result.map_err(|error| error.to_string())
}

pub fn save_notebook(file: &KritzelFile, path: &Path) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    return kritzel_core::storage::save_archive(file, path).map_err(|error| error.to_string());
    #[cfg(target_arch = "wasm32")]
    fs::write(path, file.write().map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_job(job: impl FnOnce() + Send + 'static) {
    std::thread::spawn(job);
}
#[cfg(target_arch = "wasm32")]
pub fn spawn_job(job: impl FnOnce() + 'static) {
    job();
}

/// Browser host: files for the shared UI, which reads and writes synchronously.
///
/// Without a connected folder, entries live in local browser storage (large notebooks can exceed the quota).
/// With a connected folder (Edge/Chrome, `showDirectoryPicker`) the host keeps a copy of `_data` in memory:
/// reads and writes go there immediately, and after each frame `web.rs` writes the changed files back
/// to the real folder ([`take_folder_ops`]). Temporary files renamed within the same frame never reach
/// the disk.
#[cfg(target_arch = "wasm32")]
pub mod fs {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::{
        cell::RefCell,
        ffi::OsString,
        io,
        path::{Path, PathBuf},
    };
    const PREFIX: &str = "kritzel.rust.files/";

    fn err(e: impl std::fmt::Debug) -> io::Error {
        io::Error::other(format!("Browserspeicher nicht verfügbar oder voll: {e:?}"))
    }
    fn storage() -> io::Result<web_sys::Storage> {
        web_sys::window()
            .ok_or_else(|| err("Kein Fenster"))?
            .local_storage()
            .map_err(err)?
            .ok_or_else(|| err("Kein lokaler Speicher"))
    }
    fn norm(path: impl AsRef<Path>) -> String {
        let text = path.as_ref().to_string_lossy().replace('\\', "/");
        text.trim_end_matches('/').to_string()
    }
    fn key(path: impl AsRef<Path>) -> String {
        format!("{PREFIX}{}", norm(path))
    }

    pub use crate::folder_mirror::FolderOp;
    use crate::folder_mirror::Mirror;

    thread_local! { static MIRROR: RefCell<Option<Mirror>> = const { RefCell::new(None) }; }

    /// Connect a folder (replaces a previously connected one). Returns the root path `ordner/<Name>`.
    pub fn mount(id: u32, name: &str, files: Vec<(String, Vec<u8>)>) -> PathBuf {
        let mirror = Mirror::new(id, name, files);
        let root = PathBuf::from(&mirror.root);
        MIRROR.with(|m| *m.borrow_mut() = Some(mirror));
        root
    }

    /// Name of the connected folder.
    pub fn mounted_name() -> Option<String> {
        MIRROR.with(|m| m.borrow().as_ref().map(|m| m.name.clone()))
    }

    /// Changes since the last call, as steps for the real folder.
    pub fn take_folder_ops() -> Vec<FolderOp> {
        MIRROR.with(|m| {
            m.borrow_mut()
                .as_mut()
                .map(Mirror::take_ops)
                .unwrap_or_default()
        })
    }

    /// Run in the connected folder, otherwise `None` (then browser storage).
    fn mounted<T>(path: &str, f: impl FnOnce(&mut Mirror, String) -> T) -> Option<T> {
        MIRROR.with(|m| {
            let mut guard = m.borrow_mut();
            let mirror = guard.as_mut()?;
            let rel = mirror.rel(path)?;
            Some(f(mirror, rel))
        })
    }

    pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
        let path = norm(path);
        if let Some(result) = mounted(&path, |m, rel| m.read(&rel)) {
            return result;
        }
        let value = storage()?
            .get_item(&key(&path))
            .map_err(err)?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        STANDARD.decode(value).map_err(err)
    }
    pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
        String::from_utf8(read(path)?).map_err(err)
    }
    pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
        let path = norm(path);
        let bytes = bytes.as_ref();
        if let Some(result) = mounted(&path, |m, rel| m.write(&rel, bytes)) {
            return result;
        }
        storage()?
            .set_item(&key(&path), &STANDARD.encode(bytes))
            .map_err(err)
    }
    pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
        let path = norm(path);
        if let Some(result) = mounted(&path, |m, rel| m.create_dir_all(&rel)) {
            return result;
        }
        storage().map(|_| ())
    }
    pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
        let (from, to) = (norm(from), norm(to));
        let moved = MIRROR.with(|m| {
            let mut guard = m.borrow_mut();
            let mirror = guard.as_mut()?;
            match (mirror.rel(&from), mirror.rel(&to)) {
                (Some(a), Some(b)) => Some(mirror.rename(&a, &b)),
                (None, None) => None,
                _ => Some(Err(io::Error::other(
                    "Verschieben zwischen Ordner und Browserspeicher ist nicht möglich.",
                ))),
            }
        });
        if let Some(result) = moved {
            return result;
        }
        let bytes = read(&from)?;
        write(&to, bytes)?;
        storage()?.remove_item(&key(&from)).map_err(err)
    }
    // Counterpart to `std::fs::remove_file`; the shared UI does not delete files yet.
    #[allow(dead_code)]
    pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
        let path = norm(path);
        if let Some(result) = mounted(&path, |m, rel| m.remove_file(&rel)) {
            return result;
        }
        storage()?.remove_item(&key(&path)).map_err(err)
    }
    pub struct DirEntry(PathBuf);
    impl DirEntry {
        pub fn path(&self) -> PathBuf {
            self.0.clone()
        }
        pub fn file_name(&self) -> OsString {
            self.0.file_name().unwrap_or_default().to_owned()
        }
    }
    pub fn read_dir(
        path: impl AsRef<Path>,
    ) -> io::Result<std::vec::IntoIter<io::Result<DirEntry>>> {
        let base = path.as_ref().to_path_buf();
        let path = norm(&base);
        if let Some(result) = mounted(&path, |m, rel| m.list(&rel)) {
            return result.map(|names| {
                names
                    .into_iter()
                    .map(|name| Ok(DirEntry(base.join(name))))
                    .collect::<Vec<_>>()
                    .into_iter()
            });
        }
        let storage = storage()?;
        let prefix = format!("{}/", key(&path));
        let mut entries = vec![];
        for i in 0..storage.length().map_err(err)? {
            if let Some(key) = storage.key(i).map_err(err)? {
                if let Some(rest) = key.strip_prefix(&prefix) {
                    if !rest.contains('/') {
                        entries.push(Ok(DirEntry(base.join(rest))));
                    }
                }
            }
        }
        Ok(entries.into_iter())
    }
}

/// Open a validated web or mail address (`http://`, `https://`, `mailto:`) in the default browser or mail
/// program. Rejects any other scheme, control characters or whitespace so an untrusted link or server response
/// cannot launch local files or executables.
#[cfg(target_os = "windows")]
pub fn open_url(_ctx: &eframe::egui::Context, url: &str) -> Result<(), String> {
    if !kritzel_core::text::command::is_web_link(url) {
        return Err("Ungültiger Link.".into());
    }
    shell_open_windows(url)
}

/// Open a local file or folder in the default system application (e.g. an exported PDF or folder).
#[cfg(target_os = "windows")]
pub fn open_path(_ctx: &eframe::egui::Context, path: &Path) -> Result<(), String> {
    let text = path.to_string_lossy();
    if text.is_empty() || text.contains('\0') {
        return Err("Ungültiger Pfad.".into());
    }
    shell_open_windows(&text)
}

#[cfg(target_os = "windows")]
fn shell_open_windows(target_str: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, target) = (wide("open"), wide(target_str));
    // SAFETY: Both strings are null-terminated and live until after the call; the other pointers are null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Per the documentation, values above 32 mean success.
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "Link konnte nicht geöffnet werden (Fehler {})",
            result as isize
        ))
    }
}

/// Android: `Intent.ACTION_VIEW` via the Java helper access (JNI from Rust, `dialoge::view_url`).
/// Web and mail addresses only.
#[cfg(target_os = "android")]
pub fn open_url(_ctx: &eframe::egui::Context, url: &str) -> Result<(), String> {
    if kritzel_core::text::command::is_web_link(url) {
        crate::dialoge::view_url(url)
    } else {
        Err("Ungültiger Link.".into())
    }
}

/// Android: open a locally exported PDF in a PDF app.
#[cfg(target_os = "android")]
pub fn open_path(_ctx: &eframe::egui::Context, path: &Path) -> Result<(), String> {
    if path.to_string_lossy().contains("/cache/export/") {
        crate::dialoge::view_saved(path)
    } else {
        Err("Dieses Ziel lässt sich auf dem Tablet nicht öffnen.".into())
    }
}

/// Linux/macOS (and WSL): open a validated web or mail address in the default browser or mail client.
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "windows"),
    not(target_os = "android")
))]
pub fn open_url(_ctx: &eframe::egui::Context, url: &str) -> Result<(), String> {
    if !kritzel_core::text::command::is_web_link(url) {
        return Err("Ungültiger Link.".into());
    }
    spawn_open_unix(url)
}

/// Linux/macOS (and WSL): open a local file or folder in the default system application.
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "windows"),
    not(target_os = "android")
))]
pub fn open_path(_ctx: &eframe::egui::Context, path: &Path) -> Result<(), String> {
    let text = path.to_string_lossy();
    if text.is_empty() || text.contains('\0') {
        return Err("Ungültiger Pfad.".into());
    }
    // Avoid a relative filename starting with `-` being parsed as an option by `xdg-open` or `open`.
    let safe = if text.starts_with('-') {
        format!("./{text}")
    } else {
        text.into_owned()
    };
    spawn_open_unix(&safe)
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "windows"),
    not(target_os = "android")
))]
fn spawn_open_unix(target: &str) -> Result<(), String> {
    let wsl = std::env::var_os("WSL_DISTRO_NAME").is_some();
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if wsl {
        // Under WSL use the Windows browser; explorer.exe treats commas as switches, so encode them.
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let arg = if wsl {
        target.replace(',', "%2C")
    } else {
        target.to_string()
    };
    let mut child = std::process::Command::new(program)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Link konnte nicht geöffnet werden ({program}: {e})"))?;
    // Wait for the process so no zombie remains; the result does not matter.
    spawn_job(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Browser: eframe opens a validated web or mail address in a new tab.
#[cfg(target_arch = "wasm32")]
pub fn open_url(ctx: &eframe::egui::Context, url: &str) -> Result<(), String> {
    if !kritzel_core::text::command::is_web_link(url) {
        return Err("Ungültiger Link.".into());
    }
    ctx.open_url(eframe::egui::OpenUrl::new_tab(url));
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn open_path(_ctx: &eframe::egui::Context, _path: &Path) -> Result<(), String> {
    Err("Dieses Ziel lässt sich im Browser nicht öffnen.".into())
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn open_url_rejects_dangerous_schemes_and_control_chars() {
        let ctx = eframe::egui::Context::default();
        for bad in [
            "",
            "file:///etc/passwd",
            "file:///C:/Windows/System32/calc.exe",
            "C:\\Windows\\System32\\calc.exe",
            "\\\\attacker\\share\\evil.exe",
            "ms-msdt:/id",
            "javascript:alert(1)",
            "--help",
            "https://example.com\0ignored",
            "https://example.com\nfoo",
            "https://example.com/a b",
        ] {
            assert!(open_url(&ctx, bad).is_err(), "open_url must reject {bad:?}");
        }
        assert!(open_path(&ctx, Path::new("")).is_err());
        assert!(open_path(&ctx, Path::new("bad\0path")).is_err());
    }
}
