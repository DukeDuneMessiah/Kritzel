//! Nextcloud sync, host part: sign-in via Login Flow v2 and the WebDAV calls. Addresses, responses and
//! error texts live in the core (`kritzel_core::nextcloud`), the sync rules are the same as for OneDrive
//! (`onedrive_host::sync_all`, which picks the provider via [`crate::onedrive_host::Conn`]). Only the
//! blocking HTTP calls run here, always in background threads, never in the frame.
//!
//! Design and reasons: `docs/NEXTCLOUD.md`.

use crate::onedrive_host::{UploadError, debug_log};
use kritzel_core::nextcloud as nc;
use kritzel_core::sync_state::RemoteItem;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use ureq::http;

/// Signed-in Nextcloud account. The app password applies only to this device and can be revoked in Nextcloud under
/// "Settings › Security › Devices & sessions".
#[derive(Clone, Default)]
pub struct Account {
    /// `https://cloud.example.org` (no trailing slash).
    pub server: String,
    pub login_name: String,
    /// User ID for the WebDAV paths (may differ from the login name).
    pub user_id: String,
    pub app_password: String,
    pub display: String,
    /// Folder in Nextcloud containing `_data` (default `Kritzel`).
    pub root: String,
    /// Sync the Kritzel folder (`_data`) with this Nextcloud. `false`: sign-in only for Nextcloud storage locations
    /// (subject folders directly in Nextcloud); the Kritzel folder then stays with OneDrive or without sync.
    pub data_sync: bool,
    /// Known paths for IDs (`oc:fileid` → path from the account root), from listings and uploads. Saves the
    /// search by ID when deleting, moving and loading snippets.
    paths: Arc<Mutex<HashMap<String, String>>>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("nextcloud::Account")
            .field("server", &self.server)
            .field("user_id", &self.user_id)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl Account {
    /// Display name: "Anna M. (cloud.example.org)".
    pub fn label(&self) -> String {
        let host = self
            .server
            .split_once("://")
            .map_or(self.server.as_str(), |(_, rest)| rest);
        let name = if self.display.is_empty() {
            &self.login_name
        } else {
            &self.display
        };
        format!("{name} ({host})")
    }

    fn auth(&self) -> String {
        nc::basic_auth(&self.login_name, &self.app_password)
    }

    /// Path from the account root (`Kritzel/…` is mapped to the configured folder).
    fn dav_path(&self, path: &str) -> String {
        nc::map_root(&self.root, path)
    }

    fn url_of(&self, dav_path: &str) -> String {
        nc::file_url(&self.server, &self.user_id, dav_path)
    }

    fn href_base(&self) -> String {
        nc::files_href_base(&self.server, &self.user_id)
    }

    fn remember(&self, id: &str, dav_path: &str) {
        if id.starts_with("path:") {
            return;
        }
        if let Ok(mut map) = self.paths.lock() {
            map.insert(id.to_owned(), dav_path.to_owned());
        }
    }

    fn forget_path(&self, id: &str) {
        if let Ok(mut map) = self.paths.lock() {
            map.remove(id);
        }
    }

    /// After moving a folder: carry along remembered paths inside it.
    fn moved(&self, from: &str, to: &str) {
        if let Ok(mut map) = self.paths.lock() {
            let prefix = format!("{from}/");
            for path in map.values_mut() {
                if path == from {
                    *path = to.to_owned();
                } else if let Some(rest) = path.strip_prefix(&prefix) {
                    *path = format!("{to}/{rest}");
                }
            }
        }
    }
}

fn platform() -> &'static str {
    if cfg!(target_os = "android") {
        "Android"
    } else if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

/// One connection for all calls (keeps the connection to the server open, much faster than a new one per call). The
/// User-Agent appears in Nextcloud on the approval page and as the app password's name.
fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .allow_non_standard_methods(true)
            .user_agent(format!("Kritzel ({})", platform()))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_recv_body(Some(Duration::from_secs(600)))
            .build()
            .into()
    })
}

type Response = http::Response<ureq::Body>;

fn offline(error: ureq::Error) -> String {
    nc::explain_connection_error(&error.to_string())
}

/// A request with authentication. `body`: `None` = without a body.
fn send(
    account: &Account,
    method: &str,
    url: &str,
    headers: &[(&str, String)],
    body: Option<&[u8]>,
) -> Result<Response, String> {
    let mut builder = http::Request::builder()
        .method(http::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?)
        .uri(url)
        .header("Authorization", account.auth())
        .header("OCS-APIRequest", "true");
    for (name, value) in headers {
        builder = builder.header(*name, value.as_str());
    }
    match body {
        Some(bytes) => agent().run(builder.body(bytes.to_vec()).map_err(|e| e.to_string())?),
        None => agent().run(builder.body(()).map_err(|e| e.to_string())?),
    }
    .map_err(offline)
}

fn status_and_text(mut response: Response) -> (u16, String) {
    let code = response.status().as_u16();
    (
        code,
        response.body_mut().read_to_string().unwrap_or_default(),
    )
}

fn header(response: &Response, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

// ---------- Sign-in ----------

/// Starts sign-in: returns the cleaned-up server address and the address for the browser.
pub fn start_login(server_input: &str) -> Result<(String, nc::LoginStart), String> {
    let server = nc::normalize_server(server_input)?;
    let response = agent()
        .post(&nc::login_init_url(&server))
        .header("Accept", "application/json")
        .send_empty()
        .map_err(offline)?;
    let (code, body) = status_and_text(response);
    if (300..400).contains(&code) {
        return Err("Die Nextcloud leitet weiter: Bitte die genaue Adresse eingeben (mit https:// und gegebenenfalls Unterordner).".into());
    }
    debug_log(&format!("Nextcloud: Anmeldung gestartet, HTTP {code}"));
    Ok((server, nc::parse_login_start(code, &body)?))
}

/// Ask once whether sign-in was approved in the browser. `Ok(None)` = not yet.
pub fn poll_login(start: &nc::LoginStart) -> Result<Option<nc::Credentials>, String> {
    let response = agent()
        .post(&start.poll_endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .send(nc::poll_body(&start.poll_token))
        .map_err(offline)?;
    let (code, body) = status_and_text(response);
    nc::parse_login_poll(code, &body)
}

/// After approval: read user ID and name and check that WebDAV works (some proxies block `PROPFIND`).
pub fn finish_login(credentials: nc::Credentials, root: &str) -> Result<Account, String> {
    let mut account = Account {
        server: credentials.server,
        login_name: credentials.login_name,
        app_password: credentials.app_password,
        root: nc::normalize_root(root)?,
        data_sync: true,
        ..Default::default()
    };
    let response = send(
        &account,
        "GET",
        &nc::user_url(&account.server),
        &[("Accept", "application/json".into())],
        None,
    )?;
    let (code, body) = status_and_text(response);
    let (id, display) = nc::parse_user(code, &body)?;
    account.user_id = id;
    account.display = display;
    let response = send(
        &account,
        "PROPFIND",
        &nc::files_url(&account.server, &account.user_id),
        &[
            ("Depth", "0".into()),
            ("Content-Type", "application/xml".into()),
        ],
        Some(nc::PROPFIND_BODY.as_bytes()),
    )?;
    let (code, body) = status_and_text(response);
    if code != 207 {
        return Err(nc::error_message("Dateien öffnen (WebDAV)", code, &body));
    }
    debug_log("Nextcloud: angemeldet");
    Ok(account)
}

/// Notice after sign-in when the chosen folder already contains foreign files but no Kritzel storage location yet
/// (`_data`): then something else probably lives there, for example a folder the Nextcloud client syncs,
/// and finished PDFs would replace files of the same name.
pub fn root_note(account: &Account) -> Option<String> {
    let entries = propfind(account, &account.root, "1").ok()??;
    let children = nc::children_of(entries, &account.root);
    if children.is_empty()
        || children
            .iter()
            .any(|e| e.item.is_folder && e.item.name == "_data")
    {
        return None;
    }
    Some(format!(
        "Achtung: Im Ordner „{}“ liegen schon {} Einträge, aber noch keine Kritzel-Ablage. Fertige PDFs landen dort in Unterordnern je Fach und ersetzen gleichnamige PDFs. Wenn das nicht gewünscht ist: abmelden und einen leeren Ordner wählen, z. B. „Kritzel-Sync“.",
        account.root,
        children.len()
    ))
}

/// Revokes the app password in Nextcloud (on sign-out). Errors do not matter: it signs out locally anyway.
pub fn revoke(account: &Account) {
    match send(
        account,
        "DELETE",
        &nc::app_password_url(&account.server),
        &[],
        None,
    ) {
        Ok(response) => debug_log(&format!(
            "Nextcloud: App-Passwort widerrufen, HTTP {}",
            response.status().as_u16()
        )),
        Err(error) => debug_log(&format!("Nextcloud: Widerrufen nicht möglich: {error}")),
    }
}

fn account_file() -> Option<PathBuf> {
    crate::config_path().and_then(|p| p.parent().map(|d| d.join("nextcloud.json")))
}

pub fn load_account() -> Option<Account> {
    let text = std::fs::read_to_string(account_file()?).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let account = Account {
        server: text("server"),
        login_name: text("loginName"),
        user_id: text("userId"),
        app_password: text("appPassword"),
        display: text("display"),
        root: nc::normalize_root(&text("root")).unwrap_or_else(|_| nc::DEFAULT_ROOT.to_owned()),
        // Older files without the field come from the cloud window: there signing in always meant syncing too.
        data_sync: v["dataSync"].as_bool().unwrap_or(true),
        ..Default::default()
    };
    (!account.server.is_empty() && !account.app_password.is_empty() && !account.user_id.is_empty())
        .then_some(account)
}

/// Stores the sign-in next to the configuration (like `onedrive.json`).
pub fn save_account(account: &Account) -> Result<(), String> {
    let path = account_file().ok_or("Kein Ordner für die Anmeldung.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = serde_json::json!({
        "server": account.server, "loginName": account.login_name, "userId": account.user_id,
        "appPassword": account.app_password, "display": account.display, "root": account.root,
        "dataSync": account.data_sync,
    });
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body.to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

pub fn forget_account() {
    if let Some(path) = account_file() {
        let _ = std::fs::remove_file(path);
    }
}

// ---------- Files ----------

fn propfind(
    account: &Account,
    dav_path: &str,
    depth: &str,
) -> Result<Option<Vec<nc::DavEntry>>, String> {
    let response = send(
        account,
        "PROPFIND",
        &account.url_of(dav_path),
        &[
            ("Depth", depth.into()),
            ("Content-Type", "application/xml".into()),
        ],
        Some(nc::PROPFIND_BODY.as_bytes()),
    )?;
    let (code, body) = status_and_text(response);
    match code {
        404 => Ok(None),
        207 => {
            let entries = nc::parse_multistatus(&body, &account.href_base())?;
            for entry in &entries {
                account.remember(&entry.item.id, &entry.path);
            }
            Ok(Some(entries))
        }
        _ => Err(nc::error_message("Ordner lesen", code, &body)),
    }
}

/// Contents of a folder. A missing folder yields an empty list (as with OneDrive).
pub fn list(account: &Account, path: &str) -> Result<Vec<RemoteItem>, String> {
    let dav = account.dav_path(path);
    Ok(propfind(account, &dav, "1")?
        .map(|entries| {
            nc::children_of(entries, &dav)
                .into_iter()
                .map(|e| e.item)
                .collect()
        })
        .unwrap_or_default())
}

/// Entry in Nextcloud (`None` = does not exist).
pub fn stat(account: &Account, path: &str) -> Result<Option<RemoteItem>, String> {
    let dav = account.dav_path(path);
    Ok(propfind(account, &dav, "0")?
        .and_then(|entries| {
            entries
                .into_iter()
                .find(|e| e.path == dav.trim_matches('/'))
        })
        .map(|e| e.item))
}

/// Path for an ID: from memory, otherwise via `SEARCH`. `Ok(None)` = does not exist (any more).
fn resolve(account: &Account, id: &str) -> Result<Option<String>, String> {
    if let Some(path) = id.strip_prefix("path:") {
        return Ok(Some(path.to_owned()));
    }
    if let Some(path) = account.paths.lock().ok().and_then(|m| m.get(id).cloned()) {
        return Ok(Some(path));
    }
    let response = send(
        account,
        "SEARCH",
        &nc::search_url(&account.server),
        &[("Content-Type", "text/xml".into())],
        Some(nc::search_by_id_body(&account.user_id, id).as_bytes()),
    )?;
    let (code, body) = status_and_text(response);
    if code != 207 {
        return Err(nc::error_message("Datei suchen", code, &body));
    }
    let found = nc::parse_multistatus(&body, &account.href_base())?
        .into_iter()
        .find(|e| e.item.id == id)
        .map(|e| e.path);
    if let Some(path) = &found {
        account.remember(id, path);
    }
    Ok(found)
}

fn download_dav(account: &Account, dav_path: &str, dest: &Path) -> Result<(), String> {
    let mut response = send(account, "GET", &account.url_of(dav_path), &[], None)?;
    let code = response.status().as_u16();
    if code != 200 {
        let body = response.body_mut().read_to_string().unwrap_or_default();
        return Err(nc::error_message(
            &format!("Laden „{dav_path}“"),
            code,
            &body,
        ));
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut reader = response.into_body().into_reader();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|e| format!("Download abgebrochen: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(&part, dest).map_err(|e| e.to_string())
}

/// Downloads the file `path` to `dest`; first as `.part`, then renamed.
pub fn download(account: &Account, path: &str, dest: &Path) -> Result<(), String> {
    download_dav(account, &account.dav_path(path), dest)
}

/// Downloads an entry by its ID (snippets: the list names IDs).
pub fn download_id(account: &Account, id: &str, dest: &Path) -> Result<(), String> {
    let path = resolve(account, id)?.ok_or_else(|| format!("Datei {id} gibt es nicht mehr"))?;
    download_dav(account, &path, dest)
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn parent_of(dav_path: &str) -> Option<&str> {
    dav_path
        .trim_matches('/')
        .rsplit_once('/')
        .map(|(dir, _)| dir)
}

/// Result of an upload as an entry: from the response headers, otherwise with a short query.
fn uploaded_item(
    account: &Account,
    dav_path: &str,
    response: &Response,
    size: usize,
) -> Result<RemoteItem, UploadError> {
    let id = header(response, "oc-fileid").and_then(|h| nc::file_id_from_header(&h));
    let etag = header(response, "oc-etag")
        .or_else(|| header(response, "etag"))
        .map(|e| nc::quote_etag(&e));
    if let (Some(id), Some(etag)) = (id, etag) {
        account.remember(&id, dav_path);
        return Ok(RemoteItem {
            id,
            name: dav_path.rsplit('/').next().unwrap_or_default().to_owned(),
            size: size as i64,
            modified: etag.clone(),
            is_folder: false,
            hash: None,
            etag: Some(etag),
        });
    }
    propfind(account, dav_path, "0")
        .map_err(UploadError::Other)?
        .and_then(|entries| entries.into_iter().find(|e| e.path == dav_path))
        .map(|e| e.item)
        .ok_or_else(|| UploadError::Other("Hochgeladen, aber nicht wiedergefunden".into()))
}

fn precondition_headers(
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    if let Some(etag) = if_match {
        headers.push(("If-Match", etag.to_owned()));
    } else if fail_if_exists {
        headers.push(("If-None-Match", "*".to_owned()));
    }
    headers
}

/// Uploads `bytes` to `path`. `if_match`: replace only if the file still has this ETag; `fail_if_exists`: create
/// only. Otherwise [`UploadError::Changed`] (HTTP 412), as with OneDrive. If the parent folder is missing (HTTP 409),
/// it is created and retried once. Large files go in chunks.
pub fn upload(
    account: &Account,
    path: &str,
    bytes: &[u8],
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<RemoteItem, UploadError> {
    upload_dav(
        account,
        &account.dav_path(path),
        bytes,
        if_match,
        fail_if_exists,
    )
}

/// Like [`upload`], with a path from the account root (Nextcloud storage locations).
pub fn upload_dav(
    account: &Account,
    dav: &str,
    bytes: &[u8],
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<RemoteItem, UploadError> {
    let dav = dav.trim_matches('/').to_owned();
    if bytes.len() > nc::SIMPLE_UPLOAD_MAX {
        return upload_chunked(
            account,
            &dav,
            &mut std::io::Cursor::new(bytes),
            bytes.len(),
            if_match,
            fail_if_exists,
        );
    }
    for attempt in 0..2 {
        let mut headers = precondition_headers(if_match, fail_if_exists);
        headers.push(("Content-Type", "application/octet-stream".into()));
        headers.push(("X-OC-MTime", now_s().to_string()));
        let response = send(account, "PUT", &account.url_of(&dav), &headers, Some(bytes))
            .map_err(UploadError::Other)?;
        let code = response.status().as_u16();
        match code {
            200 | 201 | 204 => return uploaded_item(account, &dav, &response, bytes.len()),
            412 => return Err(UploadError::Changed),
            409 if attempt == 0 => {
                if let Some(dir) = parent_of(&dav) {
                    ensure_dav_folder(account, dir).map_err(UploadError::Other)?;
                }
            }
            _ => {
                let (_, body) = status_and_text(response);
                return Err(UploadError::Other(nc::error_message(
                    "Hochladen",
                    code,
                    &body,
                )));
            }
        }
    }
    Err(UploadError::Other("Hochladen: Ordner fehlt".into()))
}

/// Uploads a (large) file without reading it fully into memory (backup).
pub fn upload_file(account: &Account, path: &str, file: &Path) -> Result<RemoteItem, UploadError> {
    let total = std::fs::metadata(file)
        .map_err(|e| UploadError::Other(e.to_string()))?
        .len() as usize;
    let mut reader = std::fs::File::open(file).map_err(|e| UploadError::Other(e.to_string()))?;
    upload_chunked(
        account,
        &account.dav_path(path),
        &mut reader,
        total,
        None,
        false,
    )
}

/// Uploads a local file to a path from the account root (Nextcloud storage locations): small ones in one piece, large
/// ones in chunks without reading them fully. Conditions as for [`upload`].
pub fn upload_local_file(
    account: &Account,
    dav: &str,
    file: &Path,
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<RemoteItem, UploadError> {
    let total = std::fs::metadata(file)
        .map_err(|e| UploadError::Other(e.to_string()))?
        .len() as usize;
    if total <= nc::SIMPLE_UPLOAD_MAX {
        let bytes = std::fs::read(file).map_err(|e| UploadError::Other(e.to_string()))?;
        return upload_dav(account, dav, &bytes, if_match, fail_if_exists);
    }
    let mut reader = std::fs::File::open(file).map_err(|e| UploadError::Other(e.to_string()))?;
    upload_chunked(
        account,
        dav.trim_matches('/'),
        &mut reader,
        total,
        if_match,
        fail_if_exists,
    )
}

/// Children of a folder (path from the account root); `None` if the folder does not exist.
pub fn dav_children(account: &Account, dav: &str) -> Result<Option<Vec<nc::DavEntry>>, String> {
    let dav = dav.trim_matches('/');
    Ok(propfind(account, dav, "1")?.map(|entries| nc::children_of(entries, dav)))
}

/// Entry at a path from the account root.
pub fn dav_stat(account: &Account, dav: &str) -> Result<Option<RemoteItem>, String> {
    let dav = dav.trim_matches('/');
    Ok(propfind(account, dav, "0")?
        .and_then(|entries| entries.into_iter().find(|e| e.path == dav))
        .map(|e| e.item))
}

/// Downloads a file (path from the account root) to `dest`.
pub fn dav_download(account: &Account, dav: &str, dest: &Path) -> Result<(), String> {
    download_dav(account, dav.trim_matches('/'), dest)
}

/// Creates a folder including its parent folders (path from the account root).
pub fn dav_mkdir(account: &Account, dav: &str) -> Result<(), String> {
    ensure_dav_folder(account, dav)
}

/// Deletes an entry (Nextcloud trash). `if_match`: only if it is still unchanged. `Ok(false)`: changed
/// in the meantime and stayed.
pub fn dav_delete(account: &Account, dav: &str, if_match: Option<&str>) -> Result<bool, String> {
    let headers: Vec<(&str, String)> = if_match
        .map(|e| ("If-Match", e.to_owned()))
        .into_iter()
        .collect();
    let response = send(
        account,
        "DELETE",
        &account.url_of(dav.trim_matches('/')),
        &headers,
        None,
    )?;
    let code = response.status().as_u16();
    match code {
        200 | 204 | 404 => Ok(true),
        412 => Ok(false),
        _ => {
            let (_, body) = status_and_text(response);
            Err(nc::error_message("Löschen", code, &body))
        }
    }
}

/// Chunked Upload v2: create a folder under `uploads/`, upload chunks `00001…`, assemble with `MOVE …/.file`.
/// Conditions (`if_match`, `fail_if_exists`) are checked beforehand with a query. If the server does not support
/// chunks, the file goes in one `PUT`.
fn upload_chunked(
    account: &Account,
    dav: &str,
    reader: &mut dyn Read,
    total: usize,
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<RemoteItem, UploadError> {
    let other = UploadError::Other;
    let current = propfind(account, dav, "0")
        .map_err(other)?
        .and_then(|entries| entries.into_iter().find(|e| e.path == dav));
    match (&current, if_match) {
        (Some(_), None) if fail_if_exists => return Err(UploadError::Changed),
        (Some(now), Some(expected)) if now.item.etag.as_deref() != Some(expected) => {
            return Err(UploadError::Changed);
        }
        (None, Some(_)) => return Err(UploadError::Changed),
        _ => {}
    }
    if let Some(dir) = parent_of(dav) {
        ensure_dav_folder(account, dir).map_err(other)?;
    }
    let destination = account.url_of(dav);
    let folder = format!("kritzel-{:x}-{:x}", now_s(), std::process::id());
    let base = nc::upload_dir_url(&account.server, &account.user_id, &folder);
    let response = send(
        account,
        "MKCOL",
        &base,
        &[("Destination", destination.clone())],
        None,
    )
    .map_err(other)?;
    let code = response.status().as_u16();
    if !(200..300).contains(&code) {
        // Older servers without Chunked Upload v2: everything in one piece.
        debug_log(&format!(
            "Nextcloud: keine Stücke (HTTP {code}), lade in einem Stück"
        ));
        let mut bytes = Vec::with_capacity(total);
        reader
            .read_to_end(&mut bytes)
            .map_err(|e| other(e.to_string()))?;
        let mut headers = precondition_headers(if_match, fail_if_exists);
        headers.push(("Content-Type", "application/octet-stream".into()));
        let response = send(account, "PUT", &destination, &headers, Some(&bytes)).map_err(other)?;
        return match response.status().as_u16() {
            200 | 201 | 204 => uploaded_item(account, dav, &response, total),
            412 => Err(UploadError::Changed),
            code => {
                let (_, body) = status_and_text(response);
                Err(other(nc::error_message("Hochladen", code, &body)))
            }
        };
    }
    let abort = |account: &Account| {
        let _ = send(account, "DELETE", &format!("{base}/"), &[], None);
    };
    let mut buffer = vec![0u8; nc::CHUNK_SIZE];
    let mut sent = 0;
    let mut index = 0;
    while sent < total {
        let len = nc::CHUNK_SIZE.min(total - sent);
        if let Err(error) = reader.read_exact(&mut buffer[..len]) {
            abort(account);
            return Err(other(error.to_string()));
        }
        let response = send(
            account,
            "PUT",
            &format!("{base}/{}", nc::chunk_name(index)),
            &[
                ("Destination", destination.clone()),
                ("OC-Total-Length", total.to_string()),
                ("Content-Type", "application/octet-stream".into()),
            ],
            Some(&buffer[..len]),
        );
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                abort(account);
                return Err(other(error));
            }
        };
        let code = response.status().as_u16();
        if !(200..300).contains(&code) {
            let (_, body) = status_and_text(response);
            abort(account);
            return Err(other(nc::error_message("Hochladen (Teil)", code, &body)));
        }
        sent += len;
        index += 1;
    }
    let response = send(
        account,
        "MOVE",
        &format!("{base}/.file"),
        &[
            ("Destination", destination),
            ("OC-Total-Length", total.to_string()),
            ("X-OC-Mtime", now_s().to_string()),
        ],
        None,
    )
    .map_err(other)?;
    let code = response.status().as_u16();
    if !(200..300).contains(&code) {
        let (_, body) = status_and_text(response);
        abort(account);
        return Err(other(nc::error_message(
            "Hochladen (Zusammensetzen)",
            code,
            &body,
        )));
    }
    uploaded_item(account, dav, &response, total)
}

fn ensure_dav_folder(account: &Account, dav: &str) -> Result<(), String> {
    let dav = dav.trim_matches('/');
    if dav.is_empty() {
        return Ok(());
    }
    if propfind(account, dav, "0")?.is_some() {
        return Ok(());
    }
    let mut current = String::new();
    for part in dav.split('/').filter(|p| !p.is_empty()) {
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(part);
        let response = send(account, "MKCOL", &account.url_of(&current), &[], None)?;
        let code = response.status().as_u16();
        // 405: already exists.
        if !(200..300).contains(&code) && code != 405 {
            let (_, body) = status_and_text(response);
            return Err(nc::error_message("Ordner anlegen", code, &body));
        }
    }
    Ok(())
}

/// Creates the folder including parent folders if it is missing.
pub fn ensure_folder(account: &Account, path: &str) -> Result<(), String> {
    ensure_dav_folder(account, &account.dav_path(path))
}

fn delete_dav(account: &Account, dav: &str) -> Result<(), String> {
    let response = send(account, "DELETE", &account.url_of(dav), &[], None)?;
    let code = response.status().as_u16();
    if matches!(code, 200 | 204 | 404) {
        return Ok(());
    }
    let (_, body) = status_and_text(response);
    Err(nc::error_message("Löschen", code, &body))
}

/// Deletes an entry by path (ends up in the Nextcloud trash). If it does not exist, that is fine.
pub fn delete_path(account: &Account, path: &str) -> Result<(), String> {
    delete_dav(account, &account.dav_path(path))
}

/// Deletes an entry by its ID. If it no longer exists, that is fine.
pub fn delete_item(account: &Account, id: &str) -> Result<(), String> {
    let Some(path) = resolve(account, id)? else {
        return Ok(());
    };
    delete_dav(account, &path)?;
    account.forget_path(id);
    Ok(())
}

/// Renames an entry and moves it to `new_path` (folders are created as needed).
pub fn move_item(
    account: &Account,
    id: &str,
    new_path: &str,
    dirs_ready: &mut std::collections::HashSet<String>,
) -> Result<(), String> {
    let from = resolve(account, id)?.ok_or("Verschieben: Datei gibt es nicht mehr")?;
    let to = account.dav_path(new_path);
    if let Some(dir) = parent_of(&to)
        && dirs_ready.insert(dir.to_owned())
    {
        ensure_dav_folder(account, dir)?;
    }
    let response = send(
        account,
        "MOVE",
        &account.url_of(&from),
        &[
            ("Destination", account.url_of(&to)),
            ("Overwrite", "T".into()),
        ],
        None,
    )?;
    let code = response.status().as_u16();
    if (200..300).contains(&code) {
        account.remember(id, &to);
        account.moved(&from, &to);
        return Ok(());
    }
    let (_, body) = status_and_text(response);
    Err(nc::error_message("Verschieben", code, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_names_person_and_server_and_never_the_password() {
        let account = Account {
            server: "https://cloud.example.org".into(),
            login_name: "anna@x.ch".into(),
            app_password: "geheim".into(),
            display: "Anna M.".into(),
            root: "Kritzel".into(),
            ..Default::default()
        };
        assert_eq!(account.label(), "Anna M. (cloud.example.org)");
        assert!(!format!("{account:?}").contains("geheim"));
    }

    #[test]
    fn remembered_paths_follow_a_moved_folder() {
        let account = Account::default();
        account.remember("1", "Kritzel/Mathe/a.pdf");
        account.remember("2", "Kritzel/Mathe");
        account.remember("3", "Kritzel/Mathematik/b.pdf");
        account.moved("Kritzel/Mathe", "Kritzel/Analysis");
        let map = account.paths.lock().unwrap();
        assert_eq!(map["1"], "Kritzel/Analysis/a.pdf");
        assert_eq!(map["2"], "Kritzel/Analysis");
        assert_eq!(map["3"], "Kritzel/Mathematik/b.pdf");
    }

    #[test]
    fn preconditions_match_the_onedrive_meaning() {
        assert_eq!(
            precondition_headers(Some("\"e\""), false),
            vec![("If-Match", "\"e\"".to_owned())]
        );
        assert_eq!(
            precondition_headers(None, true),
            vec![("If-None-Match", "*".to_owned())]
        );
        assert!(precondition_headers(None, false).is_empty());
        assert_eq!(parent_of("Kritzel/_data/x.kritzel"), Some("Kritzel/_data"));
        assert_eq!(parent_of("x"), None);
    }
}
