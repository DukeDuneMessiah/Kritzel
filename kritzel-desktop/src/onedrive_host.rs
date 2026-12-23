//! Cloud sync, host part: OneDrive (sign-in via device code, Graph API) and Nextcloud (WebDAV,
//! `nextcloud_host.rs`) with the same rules. The basic commands (`list`, `stat`, `download`, `upload`, `ensure_folder`,
//! `move_item`, `delete_*`) pick the provider via [`Conn`]; everything above them knows no provider. Downloading
//! notebooks. Addresses, responses and decisions live in the core (`kritzel_core::onedrive`, `sync_all`); only the
//! blocking HTTP calls (in UI background threads) and the files run here.
//!
//! Sign-in: OAuth2 device code (RFC 8628). The app registration at Microsoft must enable "Allow public client flows";
//! the app ID (client ID) is entered in the settings.

use kritzel_core::onedrive as od;
use kritzel_core::sync_state::RemoteItem;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCOPE: &str = "Files.ReadWrite offline_access User.Read";
/// Folder in the OneDrive root containing `_data` (like Android `SyncManager.ROOT`).
pub const ROOT: &str = "Kritzel";

use crate::nextcloud_host as nch;
use std::sync::atomic::{AtomicU8, Ordering as AtomicOrdering};

/// Sync provider. Only one is ever signed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Provider {
    #[default]
    OneDrive,
    Nextcloud,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::OneDrive => "OneDrive",
            Self::Nextcloud => "Nextcloud",
        }
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

/// Remembers the signed-in provider. It determines which bookmark files apply (`sync_state.json` for OneDrive,
/// `nextcloud_sync_state.json` for Nextcloud etc.), so switching providers mixes nothing up.
pub fn set_active_provider(provider: Provider) {
    ACTIVE.store(provider as u8, AtomicOrdering::Relaxed);
}

pub fn active_provider() -> Provider {
    if ACTIVE.load(AtomicOrdering::Relaxed) == Provider::Nextcloud as u8 {
        Provider::Nextcloud
    } else {
        Provider::OneDrive
    }
}

/// File name of a bookmark file for the signed-in provider (OneDrive keeps the existing names).
fn provider_file_name(name: &str) -> String {
    match active_provider() {
        Provider::OneDrive => name.to_owned(),
        Provider::Nextcloud => format!("nextcloud_{}", name.trim_start_matches("onedrive_")),
    }
}

fn provider_file(name: &str) -> Option<PathBuf> {
    config_side_file(&provider_file_name(name))
}

/// Account signed in with the provider.
#[derive(Clone, Debug)]
pub enum Account {
    OneDrive(Tokens),
    Nextcloud(nch::Account),
}

impl Account {
    pub fn provider(&self) -> Provider {
        match self {
            Self::OneDrive(_) => Provider::OneDrive,
            Self::Nextcloud(_) => Provider::Nextcloud,
        }
    }

    /// Account name for display.
    pub fn label(&self) -> String {
        match self {
            Self::OneDrive(tokens) if tokens.account.is_empty() => "OneDrive-Konto".to_owned(),
            Self::OneDrive(tokens) => tokens.account.clone(),
            Self::Nextcloud(account) => account.label(),
        }
    }
}

/// Connection for one section of the sync: a valid access token (OneDrive) or the account (Nextcloud).
#[derive(Clone)]
pub enum Conn {
    Graph(String),
    Dav(nch::Account),
}

/// Valid connection. With OneDrive an expired access token is refreshed and stored.
pub fn access_token(account: &mut Account) -> Result<Conn, String> {
    match account {
        Account::OneDrive(tokens) => graph_token(tokens).map(Conn::Graph),
        Account::Nextcloud(account) => Ok(Conn::Dav(account.clone())),
    }
}

/// Stored sign-in for syncing the Kritzel folder (Nextcloud or OneDrive). A Nextcloud sign-in only
/// for Nextcloud storage locations (`data_sync = false`) does not count here.
pub fn load_account() -> Option<Account> {
    nch::load_account()
        .filter(|a| a.data_sync)
        .map(Account::Nextcloud)
        .or_else(|| load_tokens().map(Account::OneDrive))
}

pub fn save_account(account: &Account) -> Result<(), String> {
    match account {
        Account::OneDrive(tokens) => save_tokens(tokens),
        Account::Nextcloud(account) => nch::save_account(account),
    }
}

pub fn forget_account(account: &Account) {
    match account {
        Account::OneDrive(_) => forget_tokens(),
        Account::Nextcloud(_) => nch::forget_account(),
    }
}

// ---------- Basic commands per provider ----------

/// Contents of a folder at the provider. A missing folder yields an empty list.
pub fn list(path: &str, token: &Conn) -> Result<Vec<RemoteItem>, String> {
    match token {
        Conn::Graph(token) => graph_list(path, token),
        Conn::Dav(account) => nch::list(account, path),
    }
}

/// Downloads the file `path` (from the root) to `dest`; first as `.part`, then renamed.
pub fn download(path: &str, token: &Conn, dest: &Path) -> Result<(), String> {
    match token {
        Conn::Graph(token) => graph_download(path, token, dest),
        Conn::Dav(account) => nch::download(account, path, dest),
    }
}

/// Downloads an entry by its ID (snippets: the list names IDs, not paths).
fn download_id(id: &str, token: &Conn, dest: &Path) -> Result<(), String> {
    match token {
        Conn::Graph(token) => graph_download_id(id, token, dest),
        Conn::Dav(account) => nch::download_id(account, id, dest),
    }
}

/// Deletes an entry by path (provider's trash). If it does not exist, that is fine.
fn delete_path(path: &str, token: &Conn) -> Result<(), String> {
    match token {
        Conn::Graph(token) => graph_delete_path(path, token),
        Conn::Dav(account) => nch::delete_path(account, path),
    }
}

/// Uploads `bytes` to `path`. `if_match`: replace only if the file still has this eTag (otherwise `Changed`).
/// `fail_if_exists`: create only (otherwise `Changed`).
fn upload(
    path: &str,
    token: &Conn,
    bytes: &[u8],
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<RemoteItem, UploadError> {
    match token {
        Conn::Graph(token) => graph_upload(path, token, bytes, if_match, fail_if_exists),
        Conn::Dav(account) => nch::upload(account, path, bytes, if_match, fail_if_exists),
    }
}

/// Creates the folder including parent folders if it is missing.
fn ensure_folder(path: &str, token: &Conn) -> Result<(), String> {
    match token {
        Conn::Graph(token) => graph_ensure_folder(path, token),
        Conn::Dav(account) => nch::ensure_folder(account, path),
    }
}

/// Entry at the provider (`None` = does not exist).
fn stat(path: &str, token: &Conn) -> Result<Option<RemoteItem>, String> {
    match token {
        Conn::Graph(token) => graph_stat(path, token),
        Conn::Dav(account) => nch::stat(account, path),
    }
}

/// Deletes an entry by its ID. If it no longer exists, that is fine.
fn delete_item(id: &str, token: &Conn) -> Result<(), String> {
    match token {
        Conn::Graph(token) => graph_delete_item(id, token),
        Conn::Dav(account) => nch::delete_item(account, id),
    }
}

/// Renames an entry and moves it to `new_path` (folders are created as needed).
fn move_item(
    id: &str,
    new_path: &str,
    token: &Conn,
    dirs_ready: &mut std::collections::HashSet<String>,
) -> Result<(), String> {
    match token {
        Conn::Graph(token) => graph_move_item(id, new_path, token, dirs_ready),
        Conn::Dav(account) => nch::move_item(account, id, new_path, dirs_ready),
    }
}

/// Uploads a (large) file in chunks without reading it fully into memory.
fn upload_file(path: &str, token: &Conn, file: &Path) -> Result<RemoteItem, UploadError> {
    match token {
        Conn::Graph(token) => graph_upload_file(path, token, file),
        Conn::Dav(account) => nch::upload_file(account, path, file),
    }
}

/// New Android app: log sign-in steps (only states and error texts, never tokens or passwords) to
/// `Android/data/ch.kritzel.rust/files/onedrive-log.txt`, so errors on the device can be inspected with `adb`.
pub(crate) fn debug_log(line: &str) {
    eprintln!("Kritzel OneDrive: {line}");
    #[cfg(target_os = "android")]
    if let Some(dir) = crate::dialoge::ANDROID_ROOT.get().and_then(|p| p.parent()) {
        use std::io::Write;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("onedrive-log.txt"))
        {
            let _ = writeln!(file, "{stamp} {line}");
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .build()
        .into()
}

fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", od::url_encode(k), od::url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let mut response = agent()
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form(fields))
        .map_err(|e| format!("Keine Verbindung: {e}"))?;
    let code = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    Ok((code, serde_json::from_str(&body).unwrap_or(Value::Null)))
}

/// Response to the device code request: this is what the app shows the user.
#[derive(Clone, Debug)]
pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    pub device_code: String,
    pub interval: u64,
    pub expires_in: u64,
}

/// No network, or DNS currently unreachable (Android blocks it for an app in the background, for example while the
/// code is being entered in the browser). When polling for sign-in, that is no reason to give up.
pub fn is_transient_network_error(error: &str) -> bool {
    error.starts_with("Keine Verbindung")
}

/// Understandable text for sign-in errors caused by the app registration (Azure). Sign-in by code
/// is a different flow than in the legacy Android app (redirect `kritzel://auth` there): Azure must enable "Allow
/// public client flows", otherwise Microsoft rejects it, even though the same app ID works in the legacy Android app.
pub fn explain_login_error(error: &str, description: &str) -> String {
    let text = format!("{error} {description}");
    if text.contains("AADSTS7000218")
        || text.contains("unauthorized_client")
        || text.contains("invalid_client")
    {
        "Microsoft lehnt die Anmeldung mit Code ab. In Azure (App-Registrierung › Authentifizierung) einmalig „Öffentliche Clientflows zulassen“ auf Ja stellen, dann erneut versuchen. Dieselbe App-ID wie in Android Alt ist richtig.".into()
    } else if text.contains("AADSTS700016") || text.contains("AADSTS90002") {
        "Diese App-ID kennt Microsoft nicht. Bitte die Anwendungs-ID (Client-ID) aus Android Alt unter Einstellungen › OneDrive genau abschreiben.".into()
    } else if description.is_empty() {
        "Anmeldung nicht möglich".into()
    } else {
        description.lines().next().unwrap_or(description).to_owned()
    }
}

pub fn start_device_login(client_id: &str) -> Result<DeviceCode, String> {
    if client_id.trim().is_empty() {
        return Err("Zuerst die App-ID (Client-ID) eintragen.".into());
    }
    let (code, body) = post_form(
        &format!("{}/devicecode", od::AUTHORITY),
        &[("client_id", client_id.trim()), ("scope", SCOPE)],
    )
    .inspect_err(|e| debug_log(&format!("Code anfordern: {e}")))?;
    debug_log(&format!("Code angefordert: HTTP {code}"));
    if code != 200 {
        let message = explain_login_error(
            body["error"].as_str().unwrap_or_default(),
            body["error_description"].as_str().unwrap_or_default(),
        );
        return Err(format!("{message} (HTTP {code})"));
    }
    let text = |k: &str| body[k].as_str().unwrap_or_default().to_owned();
    let verification_uri = text("verification_uri");
    if !verification_uri
        .to_ascii_lowercase()
        .starts_with("https://")
        || !kritzel_core::text::command::is_web_link(&verification_uri)
    {
        return Err("Ungültige Adresse in der Serverantwort".into());
    }
    Ok(DeviceCode {
        user_code: text("user_code"),
        verification_uri,
        device_code: text("device_code"),
        interval: body["interval"].as_u64().unwrap_or(5).max(2),
        expires_in: body["expires_in"].as_u64().unwrap_or(900),
    })
}

/// Stored sign-in (lives next to the configuration, readable only by this app).
#[derive(Clone, Default)]
pub struct Tokens {
    pub client_id: String,
    pub access: String,
    pub refresh: String,
    /// Expiry of the access token (seconds since 1970).
    pub expires_at: u64,
    pub account: String,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("client_id", &self.client_id)
            .field("account", &self.account)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn tokens_from(client_id: &str, body: &Value, account: &str) -> Result<Tokens, String> {
    Ok(Tokens {
        client_id: client_id.to_owned(),
        access: body["access_token"]
            .as_str()
            .ok_or("Antwort ohne Zugriffszeichen")?
            .to_owned(),
        refresh: body["refresh_token"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        expires_at: now_s()
            + body["expires_in"]
                .as_u64()
                .unwrap_or(3600)
                .saturating_sub(120),
        account: account.to_owned(),
    })
}

/// Ask once whether the user has entered the code. `Ok(None)` = not yet.
pub fn poll_device_login(client_id: &str, device_code: &str) -> Result<Option<Tokens>, String> {
    let (code, body) = post_form(
        &format!("{}/token", od::AUTHORITY),
        &[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", client_id.trim()),
            ("device_code", device_code),
        ],
    )?;
    if code == 200 {
        let mut tokens = tokens_from(client_id.trim(), &body, "")?;
        let account = account_name(&tokens.access);
        debug_log(&format!(
            "Angemeldet, Konto lesen: {}",
            account
                .as_ref()
                .map_or_else(|e| e.clone(), |a| format!("ok ({} Zeichen)", a.len()))
        ));
        tokens.account = account.unwrap_or_default();
        return Ok(Some(tokens));
    }
    let error = body["error"].as_str().unwrap_or_default();
    if !matches!(error, "authorization_pending" | "slow_down") {
        debug_log(&format!("Anmeldung abgebrochen: HTTP {code} {error}"));
    }
    match error {
        "authorization_pending" | "slow_down" => Ok(None),
        "authorization_declined" => Err("Die Anmeldung wurde abgelehnt.".into()),
        "expired_token" | "code_expired" => {
            Err("Der Code ist abgelaufen. Bitte neu anmelden.".into())
        }
        other => Err(explain_login_error(
            other,
            body["error_description"].as_str().unwrap_or_default(),
        )),
    }
}

fn token_file() -> Option<PathBuf> {
    crate::config_path().and_then(|p| p.parent().map(|d| d.join("onedrive.json")))
}

pub fn load_tokens() -> Option<Tokens> {
    let loaded = load_tokens_inner();
    debug_log(&format!(
        "Anmeldung beim Start: {}",
        if loaded.is_some() {
            "gefunden"
        } else {
            "keine"
        }
    ));
    loaded
}

fn load_tokens_inner() -> Option<Tokens> {
    let text = std::fs::read_to_string(token_file()?).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let tokens = Tokens {
        client_id: text("clientId"),
        access: text("access"),
        refresh: text("refresh"),
        expires_at: v["expiresAt"].as_u64().unwrap_or(0),
        account: text("account"),
    };
    (!tokens.refresh.is_empty() || !tokens.access.is_empty()).then_some(tokens)
}

pub fn save_tokens(tokens: &Tokens) -> Result<(), String> {
    let path = token_file().ok_or("Kein Ordner für die Anmeldung.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = serde_json::json!({
        "clientId": tokens.client_id, "access": tokens.access, "refresh": tokens.refresh,
        "expiresAt": tokens.expires_at, "account": tokens.account,
    });
    let result = write_secret_file(&path, body.to_string().as_bytes());
    debug_log(&format!(
        "Anmeldung speichern: {}",
        result
            .as_ref()
            .map_or_else(|e| e.clone(), |()| path.display().to_string())
    ));
    result
}

/// Atomically writes a credential file with owner-only (`0600`) permissions on Unix.
pub(crate) fn write_secret_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut file, bytes).map_err(|e| e.to_string())?;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn forget_tokens() {
    if let Some(path) = token_file() {
        let _ = std::fs::remove_file(path);
    }
}

/// Valid access token for Graph; on expiry it is fetched with the refresh token and stored.
fn graph_token(tokens: &mut Tokens) -> Result<String, String> {
    if !tokens.access.is_empty() && tokens.expires_at > now_s() {
        return Ok(tokens.access.clone());
    }
    if tokens.refresh.is_empty() {
        return Err("Nicht bei OneDrive angemeldet.".into());
    }
    let (code, body) = post_form(
        &format!("{}/token", od::AUTHORITY),
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &tokens.client_id),
            ("refresh_token", &tokens.refresh),
            ("scope", SCOPE),
        ],
    )?;
    if code != 200 {
        return Err(od::error_message(
            "Anmeldung erneuern",
            code,
            &body.to_string(),
        ));
    }
    let mut next = tokens_from(&tokens.client_id, &body, &tokens.account)?;
    if next.refresh.is_empty() {
        next.refresh = tokens.refresh.clone();
    }
    *tokens = next;
    let _ = save_tokens(tokens);
    Ok(tokens.access.clone())
}

fn get_json(url: &str, token: &str) -> Result<(u16, String), String> {
    let mut response = agent()
        .get(url)
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("Keine Verbindung: {e}"))?;
    let code = response.status().as_u16();
    Ok((
        code,
        response.body_mut().read_to_string().unwrap_or_default(),
    ))
}

pub fn account_name(token: &str) -> Result<String, String> {
    let (code, body) = get_json(
        "https://graph.microsoft.com/v1.0/me?$select=displayName,userPrincipalName",
        token,
    )?;
    if code != 200 {
        return Err(od::error_message("Konto lesen", code, &body));
    }
    let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(v["userPrincipalName"]
        .as_str()
        .or_else(|| v["displayName"].as_str())
        .unwrap_or_default()
        .to_owned())
}

/// Contents of a folder at the provider (all pages). A missing folder (404) yields an empty list.
fn graph_list(path: &str, token: &str) -> Result<Vec<RemoteItem>, String> {
    let mut url = od::list_url(path);
    let mut all = Vec::new();
    loop {
        let (code, body) = get_json(&url, token)?;
        if code == 404 {
            return Ok(all);
        }
        if code != 200 {
            return Err(od::error_message("Ordner lesen", code, &body));
        }
        let (items, next) = od::parse_list_page(&body)?;
        all.extend(items);
        match next {
            Some(next) => url = next,
            None => return Ok(all),
        }
    }
}

/// Downloads the file `path` (from the OneDrive root) to `dest`; first as `.part`, then renamed.
fn graph_download(path: &str, token: &str, dest: &Path) -> Result<(), String> {
    download_url(
        &format!("{}:/content", od::item_url(path)),
        path,
        token,
        dest,
    )
}

/// Downloads an entry by its ID (snippets: the list names IDs, not paths).
fn graph_download_id(id: &str, token: &str, dest: &Path) -> Result<(), String> {
    download_url(
        &format!("{}/items/{id}/content", od::GRAPH),
        id,
        token,
        dest,
    )
}

fn download_url(url: &str, what: &str, token: &str, dest: &Path) -> Result<(), String> {
    let path = what;
    let first = agent()
        .get(url)
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("Keine Verbindung: {e}"))?;
    let status = first.status().as_u16();
    let response = if (300..400).contains(&status) {
        // Redirect to a pre-authorized address: continue without the token.
        let location = first
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or("Weiterleitung ohne Ziel")?
            .to_owned();
        agent()
            .get(&location)
            .call()
            .map_err(|e| format!("Keine Verbindung: {e}"))?
    } else {
        first
    };
    let code = response.status().as_u16();
    if code != 200 {
        return Err(format!("{path}: HTTP {code}"));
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

/// Sync bookmark file (`sync_state.json`, format like the legacy Android app), next to the sign-in. It says which
/// notebooks are already synced with OneDrive (cloud on the cards). Damaged or missing: start empty.
fn sync_state_file() -> Option<PathBuf> {
    provider_file("sync_state.json")
}

pub fn load_sync_state() -> kritzel_core::sync_state::SyncState {
    sync_state_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|text| kritzel_core::sync_state::SyncState::read(&text).ok())
        .unwrap_or_default()
}

fn save_sync_state(state: &kritzel_core::sync_state::SyncState) -> Result<(), String> {
    let file = sync_state_file().ok_or("Kein Ordner für den Merkzettel.")?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, state.write()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

/// Result of [`sync_all`] (and [`download_missing`]).
#[derive(Clone, Debug, Default)]
pub struct DownloadReport {
    /// Newly downloaded notebooks (were only on OneDrive).
    pub loaded: usize,
    pub strange: usize,
    pub failed: Vec<String>,
    /// Uploaded notebooks.
    pub uploaded: usize,
    /// Replaced locally, because OneDrive had a newer version and nothing was changed locally.
    pub updated: usize,
    /// Changes on both sides: nothing overwritten (titles in `conflict_titles`).
    pub conflicts: usize,
    pub conflict_titles: Vec<String>,
    /// Notebooks newly moved to the trash here (because they are there on another device or in the legacy Android app).
    pub trashed: usize,
    /// Notebooks restored here (taken out of the trash on another device).
    pub restored: usize,
    /// Notebooks permanently deleted after 30 days in the trash (here or on another device).
    pub purged: usize,
    /// Favorite or archive marks of folders that changed through the sync.
    pub flags: usize,
    /// Finished PDFs that were stored or updated.
    pub pdfs: usize,
    /// PDFs of notebooks in the trash that were removed from the folders (OneDrive trash).
    pub pdfs_removed: usize,
    /// Snippets and categories that were uploaded, downloaded or deleted.
    pub blocks: usize,
    /// Folders in OneDrive removed after renaming, moving or deleting.
    pub folders_removed: usize,
    /// Folders in OneDrive moved along with their PDFs after renaming or moving.
    pub folders_moved: usize,
    /// Time (ms) at which a backup was uploaded to OneDrive.
    pub backup_done: Option<i64>,
    /// PDFs renamed or moved because of a new title or folder.
    pub pdfs_moved: usize,
    /// Notebooks for which no PDF was generated (with reason), e.g. PDF backgrounds or endless canvases.
    pub pdf_skipped: Vec<String>,
}

/// Feedback and control of the sync (the UI sets them, the sync thread calls them).
pub struct SyncHooks<'a> {
    /// (done, total, title).
    pub progress: &'a dyn Fn(usize, usize, &str),
    pub cancelled: &'a dyn Fn() -> bool,
    /// ID of the notebook currently open in the editor.
    pub open_doc: &'a dyn Fn() -> Option<String>,
    /// A notebook is new or updated in the storage location (the library shows it immediately).
    pub doc_ready: &'a dyn Fn(&Path),
    /// Trash or other library data changed: reload the library.
    pub library_changed: &'a dyn Fn(),
    /// The sync is waiting because a notebook is open.
    pub paused: &'a dyn Fn(bool),
}

/// While a notebook is open in the editor, the sync rests between two notebooks: this spares the pen path (no packing,
/// uploading or PDF generation next to writing) and prevents the open notebook from being replaced. It continues once
/// the notebook is closed.
fn wait_while_editing(hooks: &SyncHooks) {
    let mut announced = false;
    while (hooks.open_doc)().is_some() && !(hooks.cancelled)() {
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

/// Where the finished PDFs should go in OneDrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfMode {
    Off,
    /// All directly in `Kritzel/`.
    Flat,
    /// The app's folder structure like the legacy Android app: `Kritzel/<Fach>/<Unterordner>/<Titel>.pdf`.
    Tree,
}

impl PdfMode {
    pub fn parse(text: &str) -> Self {
        match text {
            "off" => Self::Off,
            "flat" => Self::Flat,
            _ => Self::Tree,
        }
    }
}

/// Settings for the finished PDFs during sync (from the app settings).
#[derive(Clone, Debug)]
pub struct PdfSync {
    pub mode: PdfMode,
    /// Regenerate on every upload of a notebook (otherwise only if no PDF is remembered yet).
    pub always: bool,
    pub options: kritzel_core::pdf_export::ExportOptions,
    pub glyph_json: String,
    /// Put a weekly backup on OneDrive (setting `backupToCloud`) and when the last one was (ms).
    pub backup_cloud: bool,
    pub last_cloud_backup: i64,
    /// Folder of the backup from the top of the cloud (setting `cloudBackupFolder`, empty: `Kritzel/_backup`).
    pub backup_folder: String,
}

impl PdfSync {
    #[cfg(test)]
    pub fn off() -> Self {
        Self {
            mode: PdfMode::Off,
            always: false,
            options: Default::default(),
            glyph_json: String::new(),
            backup_cloud: false,
            last_cloud_backup: 0,
            backup_folder: String::new(),
        }
    }

    pub fn from_settings(settings: &kritzel_core::settings::Settings) -> Self {
        Self {
            mode: PdfMode::parse(&settings.one_drive_pdf_mode),
            always: settings.one_drive_pdf_always,
            options: settings.pdf_export.clone(),
            glyph_json: settings.glyph_json.clone(),
            backup_cloud: settings.backup_to_cloud,
            last_cloud_backup: settings.last_cloud_backup,
            backup_folder: settings.cloud_backup_folder.clone(),
        }
    }
}

enum PdfOutcome {
    Made(Vec<u8>),
    /// Not possible as vector (PDF background): skipped, with reason.
    Skipped(&'static str),
    /// Endless page: needs no PDF, not reported.
    Ignored,
    Failed(String),
}

/// Vector PDF of a notebook for OneDrive. Source PDFs next to the archive (`<id>.src/`, from the legacy Android app)
/// are read for this, so a notebook that is exactly its PDF can be written onto the original.
fn make_pdf(path: &Path, id: &str, data: &Path, pdf: &PdfSync) -> PdfOutcome {
    use kritzel_core::pdf_export::{prepare, vector_blocker_for};
    use kritzel_core::pdf_overlay::{VectorOptions, export_on_original, export_vector_with};
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return PdfOutcome::Failed(error.to_string()),
    };
    let mut file = match kritzel_core::archive::KritzelFile::read(&bytes) {
        Ok(file) => file,
        Err(error) => return PdfOutcome::Failed(error.to_string()),
    };
    if let Ok(sources) = std::fs::read_dir(data.join(format!("{id}.src"))) {
        for entry in sources.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".pdf")
                && let Ok(source) = std::fs::read(entry.path())
            {
                file.set_entry(&format!("sources/{name}"), source);
            }
        }
    }
    let glyphs = kritzel_core::diagram::Glyphs::from_json(&pdf.glyph_json);
    kritzel_core::chart_legend::refresh_notebook(&mut file, &glyphs, &|w| crate::i18n::tx(w));
    let pages: Vec<usize> = (0..file.meta.pages.len()).collect();
    let mut options = pdf.options.clone();
    options.vector = true;
    if options.pdf_backgrounds && !options.covers {
        let mut prepared = prepare(&file, &pages, &options);
        kritzel_core::pdf_overlay::adopt_single_source(&mut prepared);
        if let Some(result) = export_on_original(&prepared, Some(&crate::text_render::pdf_fonts()))
        {
            return match result {
                Ok(bytes) => PdfOutcome::Made(bytes),
                Err(error) => PdfOutcome::Failed(error),
            };
        }
    }
    if let Some(reason) = vector_blocker_for(&file.meta, &pages, &options) {
        // Endless pages need no finished PDF.
        return if reason.starts_with("Endlos") {
            PdfOutcome::Ignored
        } else {
            PdfOutcome::Skipped(reason)
        };
    }
    let prepared = prepare(&file, &pages, &options);
    match export_vector_with(
        &prepared,
        &VectorOptions {
            fonts: Some(crate::text_render::pdf_fonts()),
            covers: options.covers,
            comments: options.comments,
            glyphs: Some(glyphs),
        },
    ) {
        Ok(bytes) => PdfOutcome::Made(bytes),
        Err(error) => PdfOutcome::Failed(error),
    }
}

/// Notebooks with source PDFs next to them (legacy Android app) for which a first PDF was tried: ID → state of the
/// notebook then. Without this a notebook that cannot become a PDF would be tried at every sync.
const PDF_TRIED: &str = "pdf_tried.json";

fn read_pdf_tried() -> std::collections::BTreeMap<String, i64> {
    provider_file(PDF_TRIED)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn record_pdf_tried(id: &str, modified: i64) {
    let mut all = read_pdf_tried();
    all.insert(id.to_owned(), modified);
    if let Some(file) = provider_file(PDF_TRIED) {
        write_atomic(&file, &serde_json::to_string(&all).unwrap_or_default());
    }
}

/// Downloads a notebook including any missing PDF sources (`<id>.src/`). Sources first: a downloaded notebook is always
/// complete. Returns the names of the downloaded sources (without `.pdf`).
fn fetch_doc(
    id: &str,
    token: &Conn,
    data: &Path,
) -> Result<std::collections::BTreeSet<String>, String> {
    let sources = list(&format!("{ROOT}/_data/{id}.src"), token)?;
    let mut fetched = std::collections::BTreeSet::new();
    for pdf in sources.iter().filter(|i| !i.is_folder) {
        let Some(stem) = pdf.name.strip_suffix(".pdf") else {
            continue;
        };
        if !kritzel_core::model::valid_archive_id(stem) {
            continue;
        }
        let dest = data.join(format!("{id}.src")).join(&pdf.name);
        if !dest.exists() {
            download(&format!("{ROOT}/_data/{id}.src/{}", pdf.name), token, &dest)?;
        }
        fetched.insert(stem.to_owned());
    }
    download(
        &format!("{ROOT}/_data/{id}.kritzel"),
        token,
        &data.join(format!("{id}.kritzel")),
    )?;
    Ok(fetched)
}

/// Names (without `.pdf`) of the source PDFs next to a notebook (`<id>.src/`).
fn local_sources(data: &Path, id: &str) -> Ids {
    std::fs::read_dir(data.join(format!("{id}.src")))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".pdf").map(str::to_owned)
        })
        .collect()
}

/// Brings the source PDFs of a notebook to both sides: uploads what the provider lacks and fetches what is missing
/// here. Without them another device only sees empty pages. Nothing is replaced or deleted. Returns the names now on
/// both sides.
fn sync_sources(token: &Conn, data: &Path, id: &str, remote_folder: bool) -> Result<Ids, String> {
    let folder = format!("{ROOT}/_data/{id}.src");
    let remote: Ids = if remote_folder {
        list(&folder, token)?
            .iter()
            .filter(|i| !i.is_folder)
            .filter_map(|i| {
                i.name
                    .strip_suffix(".pdf")
                    .filter(|stem| kritzel_core::model::valid_archive_id(stem))
                    .map(str::to_owned)
            })
            .collect()
    } else {
        Ids::new()
    };
    let local = local_sources(data, id);
    let dir = data.join(format!("{id}.src"));
    for name in remote.difference(&local) {
        let file = format!("{name}.pdf");
        download(&format!("{folder}/{file}"), token, &dir.join(&file))?;
    }
    let mut folder_ready = remote_folder;
    for name in local.difference(&remote) {
        if !folder_ready {
            ensure_folder(&folder, token)?;
            folder_ready = true;
        }
        let file = format!("{name}.pdf");
        match upload_file(&format!("{folder}/{file}"), token, &dir.join(&file)) {
            Ok(_) => {}
            Err(UploadError::Changed) => {
                return Err("PDF-Vorlage änderte sich in der Cloud".into());
            }
            Err(UploadError::Other(error)) => return Err(error),
        }
    }
    Ok(local.union(&remote).cloned().collect())
}

/// Does a page point to a source PDF that is neither inside the archive nor next to it?
fn lacks_source(path: &Path, data: &Path, id: &str, meta: &kritzel_core::model::DocMeta) -> bool {
    let beside = local_sources(data, id);
    let needed: Ids = meta
        .pages
        .iter()
        .filter_map(|p| p.extra.get("src").and_then(Value::as_str))
        .filter(|source| !beside.contains(*source))
        .map(str::to_owned)
        .collect();
    if needed.is_empty() {
        return false;
    }
    let Ok(archive) = std::fs::File::open(path)
        .map_err(|e| e.to_string())
        .and_then(|file| zip::ZipArchive::new(file).map_err(|e| e.to_string()))
    else {
        return false;
    };
    needed.iter().any(|source| {
        archive
            .index_for_name(&format!("sources/{source}.pdf"))
            .is_none()
    })
}

fn local_meta(path: &Path) -> Result<kritzel_core::model::DocMeta, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    kritzel_core::archive::read_meta_from(file).map_err(|e| e.to_string())
}

/// Trash of this storage location (`_library.json` in the `_data` folder).
fn local_trashed(data: &Path) -> std::collections::BTreeSet<String> {
    local_library(data)
        .ok()
        .flatten()
        .map(|info| info.trashed)
        .unwrap_or_default()
}

/// `_library.json` of the storage location. `None`: there is none. `Err`: there is one but it cannot be read.
fn local_library(data: &Path) -> Result<Option<kritzel_core::library::LibraryInfo>, String> {
    let text = match std::fs::read_to_string(data.join("_library.json")) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("_library.json: {error}")),
    };
    kritzel_core::library::parse_library(&text)
        .map(Some)
        .ok_or_else(|| "_library.json nicht lesbar".into())
}

type Ids = std::collections::BTreeSet<String>;

/// Three-way merge of the trash: `remote` (OneDrive), `local` (here) and `last` (state after this device's last
/// sync). What was added here since `last` is added; what was restored here since `last` is
/// dropped; everything else follows OneDrive. That way moving and restoring travel in both directions without
/// one device overwriting the other.
pub(crate) fn merge_trash(remote: &Ids, local: &Ids, last: &Ids) -> Ids {
    let restored_here: Ids = last.difference(local).cloned().collect();
    let added_here: Ids = local.difference(last).cloned().collect();
    remote
        .difference(&restored_here)
        .cloned()
        .chain(added_here)
        .collect()
}

/// The merged result plus what changed on this device since the sync read its state (`start` → `now`). Permanently
/// deleted IDs stay out.
fn apply_late_changes(merged: &Ids, now: &Ids, start: &Ids, purged: &Ids) -> Ids {
    merge_trash(merged, now, start)
        .difference(purged)
        .cloned()
        .collect()
}

fn last_sync_file() -> Option<PathBuf> {
    provider_file("onedrive_last_sync.txt")
}

/// Time (ms since 1970) of this device's last full sync.
pub fn load_last_sync() -> Option<i64> {
    std::fs::read_to_string(last_sync_file()?)
        .ok()
        .and_then(|t| t.trim().parse().ok())
}

pub fn save_last_sync(ms: i64) {
    if let Some(file) = last_sync_file() {
        let _ = std::fs::write(file, ms.to_string());
    }
}

fn library_snapshot_file() -> Option<PathBuf> {
    provider_file("library_sync.json")
}

/// What this device saw at the last trash sync: `neu` = state of the new-app file, `alt` = trash from the
/// legacy Android app.
#[derive(Default)]
struct TrashSnapshot {
    neu: Ids,
    alt: Ids,
    /// Everything the legacy Android app ever had in the trash.
    alt_ever: Ids,
    /// State of favorite and archived folders after the last sync (three-way merge as for the trash).
    neu_fav: Ids,
    neu_arch: Ids,
}

fn load_trash_snapshot() -> TrashSnapshot {
    let json: Option<Value> = library_snapshot_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok());
    let ids = |key: &str| -> Ids {
        json.as_ref()
            .and_then(|v| v.get(key))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    TrashSnapshot {
        neu: ids("neu"),
        alt: ids("alt"),
        alt_ever: ids("altEver"),
        neu_fav: ids("neuFav"),
        neu_arch: ids("neuArch"),
    }
}

fn save_trash_snapshot(snapshot: &TrashSnapshot) {
    if let Some(file) = library_snapshot_file() {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let json = serde_json::json!({
            "neu": snapshot.neu, "alt": snapshot.alt, "altEver": snapshot.alt_ever,
            "neuFav": snapshot.neu_fav, "neuArch": snapshot.neu_arch
        });
        let _ = std::fs::write(file, json.to_string());
    }
}

/// Sets the trash in `_library.json` exactly to `target` (other fields stay). Returns how many notebooks newly
/// went in and how many were restored.
fn set_local_trash(data: &Path, target: &Ids) -> (usize, usize) {
    let current = local_trashed(data);
    let library_file = data.join("_library.json");
    let mut text = std::fs::read_to_string(&library_file).ok();
    let (mut added, mut restored) = (0, 0);
    for id in target.difference(&current) {
        match kritzel_core::library::set_trashed(text.as_deref(), id, true) {
            Ok(next) => {
                text = Some(next);
                added += 1;
            }
            Err(error) => {
                debug_log(&format!("Papierkorb: {error}"));
                return (0, 0);
            }
        }
    }
    for id in current.difference(target) {
        match kritzel_core::library::set_trashed(text.as_deref(), id, false) {
            Ok(next) => {
                text = Some(next);
                restored += 1;
            }
            Err(error) => {
                debug_log(&format!("Papierkorb: {error}"));
                return (0, 0);
            }
        }
    }
    if added + restored > 0
        && let Some(text) = text
    {
        let tmp = library_file.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &library_file);
        }
    }
    (added, restored)
}

/// How long notebooks stay in the trash (days) before they are permanently deleted (as in the legacy Android app).
pub const TRASH_DAYS: i64 = 30;

fn read_last_backup() -> i64 {
    provider_file("cloud_backup.txt")
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

fn write_last_backup(ms: i64) {
    if let Some(file) = provider_file("cloud_backup.txt") {
        let _ = std::fs::write(file, ms.to_string());
    }
}

fn config_side_file(name: &str) -> Option<PathBuf> {
    crate::config_path().and_then(|p| p.parent().map(|d| d.join(name)))
}

fn read_id_list(name: &str) -> Ids {
    config_side_file(name)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn write_id_list(name: &str, ids: &Ids) {
    if let Some(file) = config_side_file(name) {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, serde_json::to_string(ids).unwrap_or_default());
    }
}

/// Remembers notebooks permanently deleted on this device ("Papierkorb leeren", empty trash). The next sync deletes
/// them in OneDrive too and tells the other devices (otherwise they would come back as normal notebooks).
pub fn record_purged(ids: &[String]) {
    let mut all = read_id_list("purged_local.json");
    all.extend(ids.iter().cloned());
    write_id_list("purged_local.json", &all);
}

/// Permanently deleted here and not yet synced. Asked per notebook: "empty trash" may happen while a sync runs.
fn is_purge_pending(id: &str) -> bool {
    read_id_list("purged_local.json").contains(id)
}

/// Since when each notebook has been in this trash (ID → ms): only for this storage location and this device, not in
/// the notebook and not in OneDrive. New entries get today's date; entries no longer in the trash
/// are dropped.
fn update_trash_stamps(trashed: &Ids, now: i64) -> std::collections::BTreeMap<String, i64> {
    let file = config_side_file("trash_since.json");
    let old: std::collections::BTreeMap<String, i64> = file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let next: std::collections::BTreeMap<String, i64> = trashed
        .iter()
        .map(|id| (id.clone(), old.get(id).copied().unwrap_or(now)))
        .collect();
    if let Some(file) = file {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, serde_json::to_string(&next).unwrap_or_default());
    }
    next
}

/// Notebooks in the trash that have been there longer than [`TRASH_DAYS`].
pub(crate) fn expired_trash(stamps: &std::collections::BTreeMap<String, i64>, now: i64) -> Ids {
    let limit = TRASH_DAYS * 24 * 60 * 60 * 1000;
    stamps
        .iter()
        .filter(|(_, since)| now - **since >= limit)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Empty the trash after [`TRASH_DAYS`] days, even without OneDrive (once at app start). Notebooks that have been there
/// longer are deleted; the next OneDrive sync then deletes them there too. Returns the count.
pub fn expire_trash_locally(data: &Path) -> usize {
    let trashed = local_trashed(data);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let expired = expired_trash(&update_trash_stamps(&trashed, now), now);
    if expired.is_empty() {
        return 0;
    }
    for id in &expired {
        delete_local_doc(data, id);
    }
    let mut recorded = read_id_list("purged_local.json");
    recorded.extend(expired.iter().cloned());
    write_id_list("purged_local.json", &recorded);
    let target: Ids = trashed.difference(&expired).cloned().collect();
    set_local_trash(data, &target);
    expired.len()
}

/// Deletes a notebook's file and source PDFs in the storage location.
fn delete_local_doc(data: &Path, id: &str) {
    let _ = std::fs::remove_file(data.join(format!("{id}.kritzel")));
    let _ = std::fs::remove_dir_all(data.join(format!("{id}.src")));
}

/// Deletes an entry on OneDrive by path (OneDrive trash). If it does not exist, that is fine.
fn graph_delete_path(path: &str, token: &str) -> Result<(), String> {
    let mut response = agent()
        .delete(&od::item_url(path))
        .header("Authorization", bearer(token))
        .call()
        .map_err(|e| format!("Keine Verbindung: {e}"))?;
    let code = response.status().as_u16();
    if matches!(code, 200 | 202 | 204 | 404) {
        return Ok(());
    }
    let body = response.body_mut().read_to_string().unwrap_or_default();
    Err(od::error_message("Löschen", code, &body))
}

/// Sets the favorite or archive marks of the folders in `_library.json` exactly to `target` (other fields stay).
/// Returns how many marks changed.
fn set_local_flags(data: &Path, flag: kritzel_core::library::FolderFlag, target: &Ids) -> usize {
    let current = std::fs::read_to_string(data.join("_library.json"))
        .ok()
        .and_then(|t| kritzel_core::library::parse_library(&t))
        .map(|info| match flag {
            kritzel_core::library::FolderFlag::Favorite => info.fav_folders,
            kritzel_core::library::FolderFlag::Archived => info.archived_folders,
        })
        .unwrap_or_default();
    let library_file = data.join("_library.json");
    let mut text = std::fs::read_to_string(&library_file).ok();
    let mut changed = 0;
    for (path, on) in target
        .difference(&current)
        .map(|p| (p, true))
        .chain(current.difference(target).map(|p| (p, false)))
    {
        match kritzel_core::library::set_folder_flag(text.as_deref(), flag, path, on) {
            Ok(next) => {
                text = Some(next);
                changed += 1;
            }
            Err(error) => {
                debug_log(&format!("Ordnermarkierung: {error}"));
                return 0;
            }
        }
    }
    if changed > 0
        && let Some(text) = text
    {
        write_atomic(&library_file, &text);
    }
    changed
}

/// Contents of a `_library*.json` from OneDrive: trash, permanently deleted notebooks, eTag.
struct RemoteLibrary {
    trashed: Ids,
    purged: Ids,
    fav: Ids,
    archived: Ids,
    etag: Option<String>,
}

/// `None`: file missing. `Err`: unreadable.
fn read_remote_trash(
    path: &str,
    token: &Conn,
    data: &Path,
) -> Result<Option<RemoteLibrary>, String> {
    let Some(item) = stat(path, token)? else {
        return Ok(None);
    };
    let tmp = data.join(".library.dl");
    let read = download(path, token, &tmp)
        .and_then(|()| std::fs::read_to_string(&tmp).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    let text = read?;
    let info = kritzel_core::library::parse_library(&text)
        .ok_or_else(|| format!("{path} in der Cloud nicht lesbar"))?;
    let purged: Ids = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.get("purged").and_then(Value::as_array).cloned())
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(RemoteLibrary {
        trashed: info.trashed,
        purged,
        fav: info.fav_folders,
        archived: info.archived_folders,
        etag: item.etag,
    }))
}

/// Syncs the trash without touching the legacy Android app:
/// - `_data/_library.json` (written by the legacy app) is only read: what is newly in the trash there is added.
/// - `_data/_library-neu.json` is the shared file of the new-app devices (PC, tablet): three-way merge, apply here,
///   write back. That way moving and restoring travel between the devices.
/// - After [`TRASH_DAYS`] days in the trash a notebook is permanently deleted (here and in OneDrive). For this the file
///   remembers `purged`: IDs that no device may download or bring back again; other devices also delete their copy
///   in the trash.
///
/// If the new-app file is missing, the local state applies (never empty just because the other side is missing). Errors
/// are no reason to abort the sync.
fn sync_library(tokens: &mut Account, data: &Path, report: &mut DownloadReport, hooks: &SyncHooks) {
    let result = (|| -> Result<(usize, usize, usize, usize), String> {
        let token = access_token(tokens)?;
        let alt_path = format!("{ROOT}/_data/_library.json");
        let neu_path = format!("{ROOT}/_data/_library-neu.json");
        let mut snapshot = load_trash_snapshot();
        // The state of this device at the start; whatever the user changes while the requests run is added at the end.
        // Without a file nothing was restored here: an empty list would restore everything on all devices.
        let (local, local_fav, local_arch) = match local_library(data)? {
            Some(info) => (info.trashed, info.fav_folders, info.archived_folders),
            None => (
                snapshot.neu.clone(),
                snapshot.neu_fav.clone(),
                snapshot.neu_arch.clone(),
            ),
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        // Trash from the legacy Android app: only what is newly there since last time (restoring here stays valid).
        let alt = read_remote_trash(&alt_path, &token, data)?.map(|l| l.trashed);
        let new_from_alt: Ids = alt
            .as_ref()
            .map(|a| a.difference(&snapshot.alt).cloned().collect())
            .unwrap_or_default();
        // What the legacy Android app ever had in the trash we never delete in OneDrive (the legacy app may have
        // restored it).
        if let Some(a) = &alt {
            snapshot.alt_ever.extend(a.iter().cloned());
        }
        let local_plus: Ids = local.union(&new_from_alt).cloned().collect();
        // Shared file of the new-app devices.
        let neu = read_remote_trash(&neu_path, &token, data)?;
        let mut merged = match &neu {
            Some(remote) => merge_trash(&remote.trashed, &local_plus, &snapshot.neu),
            None => local_plus.clone(),
        };
        // Permanently deleted: by other devices (delete the copy in the trash), expired here or emptied here.
        let purged_remote: Ids = neu.as_ref().map(|r| r.purged.clone()).unwrap_or_default();
        let mut purged_here = read_id_list("purged_local.json");
        let stamps = update_trash_stamps(&merged, now);
        purged_here.extend(expired_trash(&stamps, now));
        // Only notebooks in the trash here are affected by foreign deletions (a live notebook stays).
        let mut from_others: Ids = purged_remote.intersection(&merged).cloned().collect();
        // Also a notebook that still lives here because this device never saw the trash (notebook deleted on the other
        // device and the trash emptied right away): it is deleted as long as nothing unsaved is in it here.
        // Otherwise it would be uploaded again at the next sync and come back, without its folder.
        {
            let state = load_sync_state();
            for id in purged_remote.difference(&from_others.clone()) {
                let path = data.join(format!("{id}.kritzel"));
                if !path.exists() {
                    continue;
                }
                let synced = state.docs.get(id).map(|i| i.synced_local_modified);
                if let (Some(synced), Ok(meta)) = (synced, local_meta(&path))
                    && meta.modified <= synced
                {
                    from_others.insert(id.clone());
                }
            }
        }
        for id in purged_here.union(&from_others) {
            delete_local_doc(data, id);
        }
        // In OneDrive delete only what was deleted here (the other devices have already done it).
        // Also notebooks the legacy Android app ever had in the trash: the legacy app no longer cleans up, and
        // otherwise the file would remain on OneDrive and come back on a freshly set-up device at the first sync.
        // (Also what came from other devices and still lived here: its file may be back on OneDrive by now.)
        let to_delete: Vec<&String> = purged_here.union(&from_others).collect();
        let delete_total = to_delete.len();
        for (done, id) in to_delete.into_iter().enumerate() {
            // Many permanently deleted notebooks take minutes (two requests per notebook): show progress.
            (hooks.progress)(
                done,
                delete_total,
                "Gelöschte Hefte in der Cloud entfernen …",
            );
            for path in [
                format!("{ROOT}/_data/{id}.kritzel"),
                format!("{ROOT}/_data/{id}.src"),
            ] {
                if let Err(error) = delete_path(&path, &token) {
                    debug_log(&format!("Endgültig löschen: {error}"));
                }
            }
        }
        let purged_all: Ids = purged_remote
            .union(&purged_here)
            .cloned()
            .chain(from_others.iter().cloned())
            .collect();
        merged = merged.difference(&purged_all).cloned().collect();
        // Apply here, keeping what was trashed or restored while the requests ran (a note deleted during a sync would
        // otherwise reappear). The next sync sends these late changes to the other devices.
        let during = local_library(data)?;
        let target = match &during {
            Some(info) => apply_late_changes(&merged, &info.trashed, &local, &purged_all),
            None => merged.clone(),
        };
        let (added, restored) = set_local_trash(data, &target);
        // Favorite and archive folders travel between the new-app devices like the trash (three-way merge).
        let fav_merged = match &neu {
            Some(remote) => merge_trash(&remote.fav, &local_fav, &snapshot.neu_fav),
            None => local_fav.clone(),
        };
        let arch_merged = match &neu {
            Some(remote) => merge_trash(&remote.archived, &local_arch, &snapshot.neu_arch),
            None => local_arch.clone(),
        };
        let (fav_target, arch_target) = match &during {
            Some(info) => (
                apply_late_changes(&fav_merged, &info.fav_folders, &local_fav, &Ids::new()),
                apply_late_changes(
                    &arch_merged,
                    &info.archived_folders,
                    &local_arch,
                    &Ids::new(),
                ),
            ),
            None => (fav_merged.clone(), arch_merged.clone()),
        };
        let flags_changed = set_local_flags(
            data,
            kritzel_core::library::FolderFlag::Favorite,
            &fav_target,
        ) + set_local_flags(
            data,
            kritzel_core::library::FolderFlag::Archived,
            &arch_target,
        );
        // Never download deleted IDs again.
        if !purged_all.is_empty() {
            let mut state = load_sync_state();
            let before = state.ignored.len();
            state.ignored.extend(purged_all.iter().cloned());
            if state.ignored.len() != before {
                let _ = save_sync_state(&state);
            }
        }
        // Write back if OneDrive differs from the result.
        let remote_trashed = neu.as_ref().map(|r| &r.trashed);
        let upload_needed = neu.is_none()
            || remote_trashed != Some(&merged)
            || purged_remote != purged_all
            || neu
                .as_ref()
                .is_some_and(|r| r.fav != fav_merged || r.archived != arch_merged);
        if upload_needed {
            let body = serde_json::json!({
                "updated": now, "trashed": merged, "purged": purged_all,
                "favFolders": fav_merged, "archivedFolders": arch_merged,
            })
            .to_string();
            ensure_folder(&format!("{ROOT}/_data"), &token)?;
            let etag = neu.as_ref().and_then(|r| r.etag.clone());
            match upload(
                &neu_path,
                &token,
                body.as_bytes(),
                etag.as_deref(),
                neu.is_none(),
            ) {
                Ok(_) => {}
                Err(UploadError::Changed) => {
                    return Err("Papierkorb: hat sich in der Cloud inzwischen geändert, beim nächsten Abgleich".into());
                }
                Err(UploadError::Other(error)) => return Err(error),
            }
        }
        // Forget only after a successful write-back (whatever was added in the meantime stays).
        let remaining: Ids = read_id_list("purged_local.json")
            .difference(&purged_here)
            .cloned()
            .collect();
        write_id_list("purged_local.json", &remaining);
        snapshot.neu = merged;
        snapshot.neu_fav = fav_merged;
        snapshot.neu_arch = arch_merged;
        if let Some(alt) = alt {
            snapshot.alt = alt;
        }
        save_trash_snapshot(&snapshot);
        Ok((
            added,
            restored,
            purged_here.len() + from_others.len(),
            flags_changed,
        ))
    })();
    match result {
        Ok((added, restored, purged, flags)) => {
            report.trashed += added;
            report.restored += restored;
            report.purged += purged;
            report.flags += flags;
        }
        Err(error) => debug_log(&format!("Papierkorb nicht abgeglichen: {error}")),
    }
}

/// Downloads all notebooks from `Kritzel/_data` still missing locally in `data` (including PDF sources in `<id>.src/`).
/// Writes only locally; nothing changes at the provider or in existing local notebooks. `progress` reports (done,
/// total, title).
pub fn download_missing(
    tokens: &mut Account,
    data: &Path,
    hooks: &SyncHooks,
) -> Result<DownloadReport, String> {
    let token = access_token(tokens)?;
    let remote = list(&format!("{ROOT}/_data"), &token)?;
    let classified = kritzel_core::sync_all::classify_remote(&remote);
    let local: std::collections::HashSet<String> = std::fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".kritzel").map(str::to_owned)
        })
        .collect();
    let ignored = load_sync_state().ignored;
    let todo = kritzel_core::sync_all::docs_to_download(&classified.by_doc, &local, |id| {
        ignored.contains(id)
    });
    let mut report = DownloadReport {
        strange: classified.strange.len(),
        ..Default::default()
    };
    let total = todo.len();
    let mut state = load_sync_state();
    for (index, (id, item)) in todo.into_iter().enumerate() {
        wait_while_editing(hooks);
        if (hooks.cancelled)() {
            break;
        }
        (hooks.progress)(index, total, id);
        if is_purge_pending(id) {
            continue;
        }
        let token = access_token(tokens)?;
        match fetch_doc(id, &token, data) {
            // Deleted while it was loading.
            Ok(_) if is_purge_pending(id) => delete_local_doc(data, id),
            Ok(fetched) => {
                report.loaded += 1;
                (hooks.doc_ready)(&data.join(format!("{id}.kritzel")));
                // Mark as synced (cloud on the card), like the legacy Android app after downloading.
                if let Ok(meta) = local_meta(&data.join(format!("{id}.kritzel"))) {
                    let mut info = kritzel_core::sync_state::SyncInfo::default().with_remote(item);
                    info.kritzel_id = Some(item.id.clone());
                    info.synced_local_modified = meta.modified;
                    info.src_done = fetched;
                    state.docs.insert(id.to_owned(), info);
                }
            }
            Err(error) => report.failed.push(error),
        }
    }
    if report.loaded > 0 {
        let _ = save_sync_state(&state);
    }
    (hooks.progress)(total, total, "");
    Ok(report)
}

// ---------- Uploading and syncing ----------

/// Upload error. `Changed`: HTTP 412/409, the file on OneDrive has changed in the meantime or now
/// exists.
pub(crate) enum UploadError {
    Changed,
    Other(String),
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn finish_upload(code: u16, body: &str) -> Result<RemoteItem, UploadError> {
    match code {
        200 | 201 => serde_json::from_str::<Value>(body)
            .map_err(|e| e.to_string())
            .and_then(|v| od::parse_item(&v))
            .map_err(UploadError::Other),
        409 | 412 => Err(UploadError::Changed),
        _ => Err(UploadError::Other(od::error_message(
            "Hochladen",
            code,
            body,
        ))),
    }
}

/// Uploads `bytes` to `path`. `if_match`: replace only if the file still has this eTag (otherwise `Changed`).
/// `fail_if_exists`: create only (otherwise `Changed`). Large files via an upload session, like the legacy Android app.
fn graph_upload(
    path: &str,
    token: &str,
    bytes: &[u8],
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<RemoteItem, UploadError> {
    let other = |e: String| UploadError::Other(e);
    let offline = |e: ureq::Error| UploadError::Other(format!("Keine Verbindung: {e}"));
    if bytes.len() <= 3_800_000 {
        let behavior = if fail_if_exists { "fail" } else { "replace" };
        let url = format!(
            "{}:/content?@microsoft.graph.conflictBehavior={behavior}",
            od::item_url(path)
        );
        let mut request = agent()
            .put(&url)
            .header("Authorization", bearer(token))
            .header("Content-Type", "application/octet-stream");
        if let Some(etag) = if_match {
            request = request.header("If-Match", etag);
        }
        let mut response = request.send(bytes).map_err(offline)?;
        let code = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        return finish_upload(code, &body);
    }
    let url = format!("{}:/createUploadSession", od::item_url(path));
    let mut request = agent()
        .post(&url)
        .header("Authorization", bearer(token))
        .header("Content-Type", "application/json");
    if let Some(etag) = if_match {
        request = request.header("If-Match", etag);
    }
    let mut response = request.send(od::upload_session_body()).map_err(offline)?;
    let code = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    if code == 409 || code == 412 {
        return Err(UploadError::Changed);
    }
    if !(200..300).contains(&code) {
        return Err(other(od::error_message("Upload starten", code, &body)));
    }
    let session: Value = serde_json::from_str(&body).map_err(|e| other(e.to_string()))?;
    let upload_url = session["uploadUrl"]
        .as_str()
        .ok_or_else(|| other("Upload-Sitzung ohne Adresse".into()))?
        .to_owned();
    let total = bytes.len();
    // 10 MiB, a multiple of 320 KiB (required by Graph).
    let chunk = 327_680 * 32;
    let mut start = 0;
    while start < total {
        let end = (start + chunk).min(total);
        // The session's address is pre-authorized: do not send an access token.
        let mut response = agent()
            .put(&upload_url)
            .header(
                "Content-Range",
                format!("bytes {start}-{}/{total}", end - 1),
            )
            .header("Content-Type", "application/octet-stream")
            .send(&bytes[start..end])
            .map_err(offline)?;
        let code = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        match code {
            200 | 201 => return finish_upload(code, &body),
            202 => start = end,
            _ => return Err(other(od::error_message("Hochladen (Teil)", code, &body))),
        }
    }
    Err(other("Upload nicht abgeschlossen".into()))
}

/// Creates the folder including parent folders if it is missing.
fn graph_ensure_folder(path: &str, token: &str) -> Result<(), String> {
    for (parent, name, current) in od::folder_chain(path) {
        let (code, body) = get_json(&od::item_url(&current), token)?;
        if code == 200 {
            continue;
        }
        if code != 404 {
            return Err(od::error_message("Ordner prüfen", code, &body));
        }
        let mut response = agent()
            .post(&od::children_url(&parent))
            .header("Authorization", bearer(token))
            .header("Content-Type", "application/json")
            .send(od::new_folder_body(&name))
            .map_err(|e| format!("Keine Verbindung: {e}"))?;
        let code = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&code) && code != 409 {
            return Err(od::error_message("Ordner anlegen", code, &body));
        }
    }
    Ok(())
}

/// Entry on OneDrive (404 = does not exist).
fn graph_stat(path: &str, token: &str) -> Result<Option<RemoteItem>, String> {
    let (code, body) = get_json(&od::item_url(path), token)?;
    match code {
        404 => Ok(None),
        200 => {
            let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            Ok(Some(od::parse_item(&v)?))
        }
        _ => Err(od::error_message("Datei prüfen", code, &body)),
    }
}

/// Header of the remote version (ID and state) like Android `peekRemote`: briefly downloads the file next to the
/// notebooks.
fn peek_remote(
    id: &str,
    token: &Conn,
    data: &Path,
) -> Result<Option<kritzel_core::sync_plan::RemoteStand>, String> {
    let tmp = data.join(format!(".{id}.peek"));
    let result = download(&format!("{ROOT}/_data/{id}.kritzel"), token, &tmp)
        .map(|()| local_meta(&tmp).ok());
    let _ = std::fs::remove_file(&tmp);
    Ok(result?.map(|meta| kritzel_core::sync_plan::RemoteStand {
        id: meta.id,
        modified: meta.modified,
    }))
}

enum UploadOutcome {
    /// Uploaded. With the path of the conflict copy if OneDrive's version was backed up in the process.
    Done(kritzel_core::sync_state::SyncInfo, Option<PathBuf>),
}

/// Uploads the notebook and replaces the file on OneDrive only if it is still as the listing showed it (`If-Match`).
/// If it has changed in the meantime, it is rechecked (`sync_plan::after_precondition_failed`); at most three attempts.
/// If OneDrive has its own state in the meantime, it is first saved as a conflict copy: the new app never silently
/// overwrites.
fn upload_doc(
    tokens: &mut Account,
    id: &str,
    path: &Path,
    remote: Option<&RemoteItem>,
    info: &kritzel_core::sync_state::SyncInfo,
    data: &Path,
    folder_ready: &mut bool,
) -> Result<UploadOutcome, String> {
    use kritzel_core::sync_plan::{UPLOAD_ATTEMPTS, UploadRetry, after_precondition_failed};
    let mut remote_now: Option<RemoteItem> = remote.cloned();
    let mut conflict_copy: Option<PathBuf> = None;
    for _ in 0..UPLOAD_ATTEMPTS {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let meta = kritzel_core::archive::read_meta(&bytes).map_err(|e| e.to_string())?;
        let token = access_token(tokens)?;
        if !*folder_ready {
            ensure_folder(&format!("{ROOT}/_data"), &token)?;
            *folder_ready = true;
        }
        let target = format!("{ROOT}/_data/{id}.kritzel");
        let etag = remote_now.as_ref().and_then(|r| r.etag.clone());
        match upload(
            &target,
            &token,
            &bytes,
            etag.as_deref(),
            remote_now.is_none(),
        ) {
            Ok(item) => {
                let mut next = info.with_remote(&item);
                next.kritzel_id = Some(item.id.clone());
                next.synced_local_modified = meta.modified;
                return Ok(UploadOutcome::Done(next, conflict_copy));
            }
            Err(UploadError::Other(error)) => return Err(error),
            Err(UploadError::Changed) => {
                let now = stat(&target, &token)?;
                let stand = if now.is_some() {
                    peek_remote(id, &token, data)?
                } else {
                    None
                };
                match after_precondition_failed(
                    id,
                    now.is_some(),
                    stand.as_ref(),
                    meta.modified,
                    info.synced_local_modified,
                ) {
                    UploadRetry::CreateAgain => remote_now = None,
                    UploadRetry::Retry => remote_now = now,
                    // The file on OneDrive has its own state in the meantime: save it as a copy, then upload our own
                    // version (as with a conflict before uploading).
                    UploadRetry::SaveCopyThenRetry => {
                        conflict_copy = Some(save_conflict_copy(id, &token, data, &meta.title)?);
                        remote_now = now;
                    }
                    UploadRetry::OtherDocument => {
                        return Err("Die Datei in der Cloud gehört zu einem anderen Heft und wurde nicht ersetzt."
                            .into());
                    }
                }
            }
        }
    }
    Err(
        "Das Heft ändert sich in der Cloud laufend; der nächste Abgleich versucht es erneut."
            .into(),
    )
}

/// Offset of local time from UTC in milliseconds (currently valid; accurate enough for "last sync"). Where there is
/// no simple query, 0 (UTC).
pub fn local_offset_ms() -> i64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
        // SAFETY: Both calls only fill the passed, zero-initialized struct.
        let (local, utc) = unsafe {
            let mut local: SYSTEMTIME = std::mem::zeroed();
            let mut utc: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut local);
            GetSystemTime(&mut utc);
            (local, utc)
        };
        let ms = |t: &SYSTEMTIME| (i64::from(t.wHour) * 60 + i64::from(t.wMinute)) * 60_000;
        let day = 24 * 60 * 60_000;
        let mut diff = ms(&local) - ms(&utc);
        if diff > day / 2 {
            diff -= day;
        } else if diff < -day / 2 {
            diff += day;
        }
        diff
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: `localtime_r` writes only into the passed struct.
        unsafe {
            let now: libc::time_t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as libc::time_t);
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut tm).is_null() {
                return 0;
            }
            // `tm_gmtoff` is `c_long`: i32 on 32-bit targets, otherwise already i64.
            #[allow(clippy::useless_conversion)]
            let offset = i64::from(tm.tm_gmtoff);
            offset * 1000
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
    {
        0
    }
}

/// "11.11.2026 14:32" in local time.
pub fn local_label(ms: i64) -> String {
    let local = ms + local_offset_ms();
    let minutes = local.div_euclid(60_000).rem_euclid(24 * 60);
    format!(
        "{} {:02}:{:02}",
        kritzel_core::library::date_de(local),
        minutes / 60,
        minutes % 60
    )
}

/// "11.11. 14:32" in local time (for conflict copy titles, as in the legacy Android app).
fn local_short(ms: i64) -> String {
    let label = local_label(ms);
    let (date, time) = label.split_once(' ').unwrap_or((&label, ""));
    let short = date.rsplit_once('.').map_or(date, |(d, _)| d);
    format!("{short}. {time}")
}

/// Save OneDrive's version as a new notebook "<Titel> (Konflikt 11.11. 14:32)" (like the legacy Android app's
/// `savePcCopy`) before the local version applies. Both versions are kept; the copy is uploaded at the next sync like
/// any new notebook and appears on the other devices.
fn save_conflict_copy(
    id: &str,
    token: &Conn,
    data: &Path,
    local_title: &str,
) -> Result<PathBuf, String> {
    let tmp = data.join(format!(".{id}.conflict"));
    let read = download(&format!("{ROOT}/_data/{id}.kritzel"), token, &tmp)
        .and_then(|()| std::fs::read(&tmp).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    let mut file = kritzel_core::archive::KritzelFile::read(&read?).map_err(|e| e.to_string())?;
    let mut now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let mut new_id = format!("{now:x}");
    while data.join(format!("{new_id}.kritzel")).exists() {
        now += 1;
        new_id = format!("{now:x}");
    }
    // Source PDFs next to the archive belong to the copy too.
    let old_src = data.join(format!("{id}.src"));
    if old_src.is_dir() {
        let new_src = data.join(format!("{new_id}.src"));
        let _ = std::fs::create_dir_all(&new_src);
        for entry in std::fs::read_dir(&old_src).into_iter().flatten().flatten() {
            let _ = std::fs::copy(entry.path(), new_src.join(entry.file_name()));
        }
    }
    file.meta.id = new_id.clone();
    file.meta.title = format!("{local_title} (Konflikt {})", local_short(now));
    file.meta.modified = now;
    file.meta.extra.insert(
        "conflict".into(),
        serde_json::json!({
            "of": id,
            "at": now,
            "reason": "Beide Geräte hatten Änderungen; auf dem Gerät, das abgleicht, gilt die eigene Fassung. Dies ist die Fassung aus der Cloud.",
        }),
    );
    let path = data.join(format!("{new_id}.kritzel"));
    kritzel_core::storage::save_archive(&file, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Deletes an entry on OneDrive (ends up in the OneDrive trash). If it no longer exists, that is fine.
fn graph_delete_item(id: &str, token: &str) -> Result<(), String> {
    let mut response = agent()
        .delete(&format!("{}/items/{id}", od::GRAPH))
        .header("Authorization", bearer(token))
        .call()
        .map_err(|e| format!("Keine Verbindung: {e}"))?;
    let code = response.status().as_u16();
    if matches!(code, 200 | 202 | 204 | 404) {
        return Ok(());
    }
    let body = response.body_mut().read_to_string().unwrap_or_default();
    Err(od::error_message("Löschen", code, &body))
}

/// Renames an entry on OneDrive and moves it into the folder of `new_path` (folders are created as
/// needed).
fn graph_move_item(
    id: &str,
    new_path: &str,
    token: &str,
    dirs_ready: &mut std::collections::HashSet<String>,
) -> Result<(), String> {
    let (dir, name) = new_path.rsplit_once('/').ok_or("Ungültiger Pfad")?;
    if dirs_ready.insert(dir.to_owned()) {
        graph_ensure_folder(dir, token)?;
    }
    let body = serde_json::json!({
        "name": name,
        "parentReference": {"path": format!("/drive/root:/{dir}")},
        "@microsoft.graph.conflictBehavior": "replace",
    })
    .to_string();
    let mut response = agent()
        .patch(&format!("{}/items/{id}", od::GRAPH))
        .header("Authorization", bearer(token))
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| format!("Keine Verbindung: {e}"))?;
    let code = response.status().as_u16();
    if (200..300).contains(&code) {
        return Ok(());
    }
    let text = response.body_mut().read_to_string().unwrap_or_default();
    Err(od::error_message("Verschieben", code, &text))
}

/// Path where a trashed notebook's PDF probably lies (`Kritzel/<Ordner>/<Titel>.pdf`). `None` if
/// this path belongs to a notebook outside the trash: then it could be that notebook's PDF, and it stays untouched.
fn trashed_pdf_candidate(
    id: &str,
    meta: &kritzel_core::model::DocMeta,
    mode: PdfMode,
    live_paths: &std::collections::HashMap<String, String>,
) -> Option<String> {
    let doc = kritzel_core::sync_decision::PdfDoc {
        id,
        title: &meta.title,
        folder: if mode == PdfMode::Flat {
            ""
        } else {
            &meta.folder
        },
        created: meta.created,
    };
    let candidate = kritzel_core::sync_decision::pdf_paths(&[doc], &Default::default(), ROOT)
        .remove(id)
        .filter(|p| !p.is_empty())?;
    let taken = live_paths
        .values()
        .any(|p| p.eq_ignore_ascii_case(&candidate));
    (!taken).then_some(candidate)
}

/// Remove a trashed notebook's PDF from the folders. Known via the remembered PDF ID; for notebooks without a
/// remembered PDF (for example stored by the legacy Android app) via the name `Kritzel/<Ordner>/<Titel>.pdf`, but only
/// if this path belongs to no notebook outside the trash (otherwise a foreign PDF would be deleted). Returns whether
/// anything was removed.
fn remove_pdf_of_trashed(
    tokens: &mut Account,
    id: &str,
    meta: &kritzel_core::model::DocMeta,
    pdf: &PdfSync,
    live_paths: &std::collections::HashMap<String, String>,
    state: &mut kritzel_core::sync_state::SyncState,
) -> Result<bool, String> {
    let info = state.docs.get(id).cloned();
    // Already done (marker: empty path)?
    if info.as_ref().and_then(|i| i.pdf_path.as_deref()) == Some("") {
        return Ok(false);
    }
    let token = access_token(tokens)?;
    let mut removed = false;
    if let Some(pdf_id) = info.as_ref().and_then(|i| i.pdf_id.clone()) {
        delete_item(&pdf_id, &token)?;
        removed = true;
    } else {
        if let Some(candidate) = trashed_pdf_candidate(id, meta, pdf.mode, live_paths)
            && let Some(item) = stat(&candidate, &token)?
        {
            delete_item(&item.id, &token)?;
            removed = true;
        }
    }
    // Remember it so it is not searched again at every sync.
    if let Some(info) = state.docs.get_mut(id) {
        info.pdf_id = None;
        info.pdf_path = Some(String::new());
    }
    Ok(removed)
}

/// Syncs the folder colors with `_data/_folders.json` (the same file as the legacy Android app and the PC, rules in the
/// core: per folder the newer entry wins). An unreadable file on OneDrive is never overwritten;
/// conflict copies ("_folders (1).json") are merged in and then deleted. Returns whether the local
/// colors changed (the library then reloads).
fn sync_folder_colors(tokens: &mut Account, data: &Path) -> Result<bool, String> {
    use kritzel_core::folders;
    use kritzel_core::sync_all::{
        FOLDERS_ATTEMPTS, FOLDERS_NAME, FolderFile, folders_upload_needed, is_folders_file,
        merge_remote_folders,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    for _ in 0..FOLDERS_ATTEMPTS {
        let token = access_token(tokens)?;
        let items: Vec<RemoteItem> = list(&format!("{ROOT}/_data"), &token)?
            .into_iter()
            .filter(|i| !i.is_folder && is_folders_file(&i.name))
            .collect();
        let main = items.iter().find(|i| i.name == FOLDERS_NAME).cloned();
        let mut files = Vec::new();
        for item in main
            .iter()
            .chain(items.iter().filter(|i| i.name != FOLDERS_NAME))
        {
            let tmp = data.join(".folders.dl");
            let read = download(&format!("{ROOT}/_data/{}", item.name), &token, &tmp)
                .and_then(|()| std::fs::read_to_string(&tmp).map_err(|e| e.to_string()));
            let _ = std::fs::remove_file(&tmp);
            files.push(FolderFile {
                is_main: item.name == FOLDERS_NAME,
                parsed: folders::parse(&read?),
            });
        }
        let remote = merge_remote_folders(&files, now)?;
        // Local: `_folders.json` and the old colors from `_library.json`, as the library reads them.
        let file_colors = std::fs::read_to_string(data.join("_folders.json"))
            .ok()
            .and_then(|t| folders::parse(&t))
            .unwrap_or_default();
        let legacy: folders::Entries = std::fs::read_to_string(data.join("_library.json"))
            .ok()
            .and_then(|t| kritzel_core::library::parse_library(&t))
            .map(|info| {
                info.folder_colors
                    .iter()
                    .map(|(k, c)| (k.clone(), folders::FolderEntry::new(*c, 0, 0)))
                    .collect()
            })
            .unwrap_or_default();
        let local = folders::merge(&legacy, &file_colors, now);
        let merged = folders::merge(&local, &remote.merged, now);
        let changed_here = merged != file_colors;
        if changed_here {
            let tmp = data.join("_folders.json.tmp");
            if std::fs::write(&tmp, folders::serialize(&merged, now, false)).is_ok() {
                let _ = std::fs::rename(&tmp, data.join("_folders.json"));
            }
        }
        if folders_upload_needed(&merged, main.is_some(), &remote) {
            let body = folders::serialize(&merged, now, false);
            match upload(
                &format!("{ROOT}/_data/{FOLDERS_NAME}"),
                &token,
                body.as_bytes(),
                main.as_ref().and_then(|m| m.etag.as_deref()),
                main.is_none(),
            ) {
                Ok(_) => {}
                // Changed in the meantime (for example from the PC): download again and merge once more.
                Err(UploadError::Changed) => continue,
                Err(UploadError::Other(error)) => return Err(error),
            }
        }
        for variant in items.iter().filter(|i| i.name != FOLDERS_NAME) {
            let _ = delete_item(&variant.id, &token);
        }
        return Ok(changed_here);
    }
    Err("Ordnerfarben: änderten sich in der Cloud laufend, beim nächsten Abgleich".into())
}

// ---------- Backup ----------

/// Uploads a (large) file in chunks via an upload session without reading it fully into memory.
fn graph_upload_file(path: &str, token: &str, file: &Path) -> Result<RemoteItem, UploadError> {
    use std::io::Read;
    let other = |e: String| UploadError::Other(e);
    let offline = |e: ureq::Error| UploadError::Other(format!("Keine Verbindung: {e}"));
    let total = std::fs::metadata(file)
        .map_err(|e| other(e.to_string()))?
        .len() as usize;
    let url = format!("{}:/createUploadSession", od::item_url(path));
    let mut response = agent()
        .post(&url)
        .header("Authorization", bearer(token))
        .header("Content-Type", "application/json")
        .send(od::upload_session_body())
        .map_err(offline)?;
    let code = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    if !(200..300).contains(&code) {
        return Err(other(od::error_message("Upload starten", code, &body)));
    }
    let session: Value = serde_json::from_str(&body).map_err(|e| other(e.to_string()))?;
    let upload_url = session["uploadUrl"]
        .as_str()
        .ok_or_else(|| other("Upload-Sitzung ohne Adresse".into()))?
        .to_owned();
    let mut reader = std::fs::File::open(file).map_err(|e| other(e.to_string()))?;
    // 10 MiB, a multiple of 320 KiB (required by Graph).
    let chunk = 327_680 * 32;
    let mut buffer = vec![0u8; chunk];
    let mut start = 0;
    while start < total {
        let len = chunk.min(total - start);
        reader
            .read_exact(&mut buffer[..len])
            .map_err(|e| other(e.to_string()))?;
        let mut response = agent()
            .put(&upload_url)
            .header(
                "Content-Range",
                format!("bytes {start}-{}/{total}", start + len - 1),
            )
            .header("Content-Type", "application/octet-stream")
            .send(&buffer[..len])
            .map_err(offline)?;
        let code = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        match code {
            200 | 201 => return finish_upload(code, &body),
            202 => start += len,
            _ => return Err(other(od::error_message("Hochladen (Teil)", code, &body))),
        }
    }
    Err(other("Upload nicht abgeschlossen".into()))
}

/// Packs the storage location (notebooks, source PDFs, library and folder files, snippets) file by file into a ZIP.
/// Returns the number of notebooks. Without notebooks no backup is created.
fn build_backup_zip(data: &Path, dest: &Path) -> Result<usize, String> {
    use zip::write::SimpleFileOptions;
    let file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    // The notebooks are already compressed: just store them, saves time and heat.
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    let mut notebooks = 0;
    let add =
        |zip: &mut zip::ZipWriter<std::fs::File>, rel: &str, path: &Path| -> Result<(), String> {
            zip.start_file(rel, options).map_err(|e| e.to_string())?;
            let mut source = std::fs::File::open(path).map_err(|e| format!("{rel}: {e}"))?;
            std::io::copy(&mut source, zip).map_err(|e| format!("{rel}: {e}"))?;
            Ok(())
        };
    let skip = |name: &str| {
        name.starts_with('.')
            || name.ends_with(".tmp")
            || name.ends_with(".part")
            || name.ends_with(".bad")
            || name.contains(".defekt-")
    };
    for entry in std::fs::read_dir(data)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if skip(&name) {
            continue;
        }
        if path.is_file()
            && (name.ends_with(".kritzel")
                || matches!(
                    name.as_str(),
                    "_library.json" | "_folders.json" | "_blockcats.json"
                ))
        {
            if name.ends_with(".kritzel") {
                notebooks += 1;
            }
            add(&mut zip, &name, &path)?;
        } else if path.is_dir() && (name.ends_with(".src") || name == "_blocks") {
            for inner in std::fs::read_dir(&path)
                .map_err(|e| e.to_string())?
                .flatten()
            {
                let inner_name = inner.file_name().to_string_lossy().into_owned();
                if inner.path().is_file() && !skip(&inner_name) {
                    add(&mut zip, &format!("{name}/{inner_name}"), &inner.path())?;
                }
            }
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    if notebooks == 0 {
        let _ = std::fs::remove_file(dest);
    }
    Ok(notebooks)
}

/// "2026-11-11_1432" from local time (backup file name).
fn backup_stamp(ms: i64) -> String {
    let label = local_label(ms);
    let (date, time) = label.split_once(' ').unwrap_or((&label, "0000"));
    let mut parts = date.split('.');
    let (day, month, year) = (
        parts.next().unwrap_or("00"),
        parts.next().unwrap_or("00"),
        parts.next().unwrap_or("0000"),
    );
    format!("{year}-{month}-{day}_{}", time.replace(':', ""))
}

/// Backup to the cloud (folder `Kritzel/_backup` or the one from the settings, the last three stay), at most once a
/// week, as in the legacy Android app. Returns the time if a backup was uploaded.
fn cloud_backup(
    tokens: &mut Account,
    data: &Path,
    plan: &PdfSync,
    hooks: &SyncHooks,
) -> Result<Option<i64>, String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    // The time of the last backup is stored in a separate file that this thread writes itself (not only in
    // the settings, which the window takes over only later or may overwrite with an old state).
    let last = plan.last_cloud_backup.max(read_last_backup());
    if !kritzel_core::sync_all::cloud_backup_due(plan.backup_cloud, last, now)
        || (hooks.cancelled)()
    {
        return Ok(None);
    }
    let folder = kritzel_core::sync_all::backup_dir(&plan.backup_folder)?;
    let own_folder = folder != kritzel_core::sync_all::BACKUP_DIR;
    wait_while_editing(hooks);
    (hooks.progress)(0, 1, "Sicherung wird erstellt …");
    let tmp = data.join(".sicherung.zip.part");
    let built = build_backup_zip(data, &tmp);
    let notebooks = match built {
        Ok(n) => n,
        Err(error) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(error);
        }
    };
    if notebooks == 0 || (hooks.cancelled)() {
        let _ = std::fs::remove_file(&tmp);
        return Ok(None);
    }
    (hooks.progress)(0, 1, "Sicherung wird hochgeladen …");
    let token = access_token(tokens)?;
    ensure_folder(&folder, &token)?;
    let name = format!("kritzel-{}.zip", backup_stamp(now));
    let result = upload_file(&format!("{folder}/{name}"), &token, &tmp);
    let _ = std::fs::remove_file(&tmp);
    match result {
        Ok(_) => {}
        Err(UploadError::Changed) => {
            return Err("Sicherung: Datei änderte sich in der Cloud".into());
        }
        Err(UploadError::Other(error)) => return Err(error),
    }
    write_last_backup(now);
    // Clean up old backups (the newest three stay).
    if let Ok(items) = list(&folder, &token) {
        for old in kritzel_core::sync_all::old_cloud_backups(&items, own_folder) {
            let _ = delete_item(&old.id, &token);
        }
    }
    Ok(Some(now))
}

// ---------- Snippets and folders ----------

/// Access to `Kritzel/_data/_blocks` on OneDrive for the core's snippet sync (`block_sync`).
struct BlockCloud<'a> {
    tokens: &'a mut Account,
    data: &'a Path,
}

impl BlockCloud<'_> {
    fn token(&mut self) -> Result<Conn, kritzel_core::block_sync::RemoteError> {
        access_token(self.tokens).map_err(kritzel_core::block_sync::RemoteError::Other)
    }

    fn read_by_id(&mut self, id: &str) -> Result<String, kritzel_core::block_sync::RemoteError> {
        use kritzel_core::block_sync::RemoteError;
        let token = self.token()?;
        let tmp = self.data.join(".block.dl");
        let read = download_id(id, &token, &tmp)
            .and_then(|()| std::fs::read_to_string(&tmp).map_err(|e| e.to_string()));
        let _ = std::fs::remove_file(&tmp);
        read.map_err(RemoteError::Other)
    }
}

fn remote_file(item: RemoteItem) -> kritzel_core::block_sync::RemoteFile {
    kritzel_core::block_sync::RemoteFile {
        id: item.id,
        name: item.name,
        etag: item.etag,
    }
}

fn upload_text(
    path: &str,
    token: &Conn,
    text: &str,
    if_match: Option<&str>,
    fail_if_exists: bool,
) -> Result<kritzel_core::block_sync::RemoteFile, kritzel_core::block_sync::RemoteError> {
    use kritzel_core::block_sync::RemoteError;
    match upload(path, token, text.as_bytes(), if_match, fail_if_exists) {
        Ok(item) => Ok(remote_file(item)),
        Err(UploadError::Changed) => Err(RemoteError::Precondition),
        Err(UploadError::Other(error)) => Err(RemoteError::Other(error)),
    }
}

impl kritzel_core::block_sync::BlockRemote for BlockCloud<'_> {
    fn list(
        &mut self,
    ) -> Result<
        Option<Vec<kritzel_core::block_sync::RemoteFile>>,
        kritzel_core::block_sync::RemoteError,
    > {
        use kritzel_core::block_sync::RemoteError;
        let token = self.token()?;
        let dir = format!("{ROOT}/_data/_blocks");
        if stat(&dir, &token).map_err(RemoteError::Other)?.is_none() {
            return Ok(None);
        }
        let items = list(&dir, &token).map_err(RemoteError::Other)?;
        Ok(Some(
            items
                .into_iter()
                .filter(|i| !i.is_folder)
                .map(remote_file)
                .collect(),
        ))
    }

    fn ensure_folder(&mut self) -> Result<(), kritzel_core::block_sync::RemoteError> {
        let token = self.token()?;
        ensure_folder(&format!("{ROOT}/_data/_blocks"), &token)
            .map_err(kritzel_core::block_sync::RemoteError::Other)
    }

    fn download(&mut self, id: &str) -> Result<String, kritzel_core::block_sync::RemoteError> {
        self.read_by_id(id)
    }

    fn upload(
        &mut self,
        name: &str,
        text: &str,
        if_match: Option<&str>,
        fail_if_exists: bool,
    ) -> Result<kritzel_core::block_sync::RemoteFile, kritzel_core::block_sync::RemoteError> {
        let token = self.token()?;
        upload_text(
            &format!("{ROOT}/_data/_blocks/{name}"),
            &token,
            text,
            if_match,
            fail_if_exists,
        )
    }

    fn delete(&mut self, id: &str) -> Result<(), kritzel_core::block_sync::RemoteError> {
        let token = self.token()?;
        delete_item(id, &token).map_err(kritzel_core::block_sync::RemoteError::Other)
    }
}

/// The snippets in the storage location (`_blocks/<id>.json`).
struct LocalBlocks {
    root: PathBuf,
}

fn write_atomic(path: &Path, text: &str) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, path).is_ok()
}

impl kritzel_core::block_sync::BlockStore for LocalBlocks {
    fn ids(&self) -> Vec<String> {
        std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".json").map(str::to_owned)
            })
            .collect()
    }

    fn read(&self, id: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(format!("{id}.json"))).ok()
    }

    fn apply_remote(&mut self, id: &str, expected: Option<&str>, text: &str) -> bool {
        let path = self.root.join(format!("{id}.json"));
        // Take over only if the local file is still as it was at the comparison.
        if std::fs::read_to_string(&path).ok().as_deref() != expected {
            return false;
        }
        write_atomic(&path, text)
    }
}

/// Access to `_data/_blockcats*.json` (snippet categories).
struct CatCloud<'a>(BlockCloud<'a>);

impl kritzel_core::block_cat_sync::CatRemote for CatCloud<'_> {
    fn list(
        &mut self,
    ) -> Result<Vec<kritzel_core::block_sync::RemoteFile>, kritzel_core::block_sync::RemoteError>
    {
        use kritzel_core::block_sync::RemoteError;
        let token = self.0.token()?;
        let items = list(&format!("{ROOT}/_data"), &token).map_err(RemoteError::Other)?;
        Ok(items
            .into_iter()
            .filter(|i| !i.is_folder && kritzel_core::block_cat_sync::is_cats_file(&i.name))
            .map(remote_file)
            .collect())
    }

    fn download(&mut self, id: &str) -> Result<String, kritzel_core::block_sync::RemoteError> {
        self.0.read_by_id(id)
    }

    fn upload(
        &mut self,
        name: &str,
        text: &str,
        if_match: Option<&str>,
        fail_if_exists: bool,
    ) -> Result<kritzel_core::block_sync::RemoteFile, kritzel_core::block_sync::RemoteError> {
        let token = self.0.token()?;
        upload_text(
            &format!("{ROOT}/_data/{name}"),
            &token,
            text,
            if_match,
            fail_if_exists,
        )
    }

    fn delete(&mut self, id: &str) -> Result<(), kritzel_core::block_sync::RemoteError> {
        let token = self.0.token()?;
        delete_item(id, &token).map_err(kritzel_core::block_sync::RemoteError::Other)
    }
}

struct LocalCats {
    file: PathBuf,
}

impl kritzel_core::block_cat_sync::CatStore for LocalCats {
    fn read_text(&self) -> Option<String> {
        std::fs::read_to_string(&self.file).ok()
    }

    fn write_text(&mut self, text: &str, backup_old: bool) {
        if backup_old && self.file.exists() {
            let _ = std::fs::rename(&self.file, self.file.with_extension("json.bad"));
        }
        write_atomic(&self.file, text);
    }
}

/// Syncs snippets (`_data/_blocks`) and their categories (`_data/_blockcats.json`) with OneDrive: per snippet the newer
/// version wins, deletion is a tombstone, unreadable files are never overwritten (rules in the core, like the legacy
/// Android app and the PC). Returns how many snippets and categories changed.
fn sync_blocks(tokens: &mut Account, data: &Path) -> Result<usize, String> {
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64)
    };
    let cache_file = provider_file("blocks_sync.json");
    let mut cache = cache_file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| kritzel_core::block_sync::parse_cache(&t))
        .unwrap_or_default();
    let mut remote = BlockCloud { tokens, data };
    let mut store = LocalBlocks {
        root: data.join("_blocks"),
    };
    let blocks = kritzel_core::block_sync::run(&mut remote, &mut store, &mut cache, |c| {
        if let Some(file) = &cache_file {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(file, kritzel_core::block_sync::serialize_cache(c));
        }
    });
    let BlockCloud { tokens, .. } = remote;
    let mut cats_remote = CatCloud(BlockCloud { tokens, data });
    let mut cats_store = LocalCats {
        file: data.join("_blockcats.json"),
    };
    let cats = kritzel_core::block_cat_sync::run(&mut cats_remote, &mut cats_store, now);
    for error in blocks.errors.iter().chain(&cats.errors) {
        debug_log(&format!("Bausteine: {error}"));
    }
    if blocks.unreadable > 0 || cats.unreadable {
        debug_log("Bausteine: nicht lesbare Dateien, nichts überschrieben");
    }
    Ok(
        (blocks.uploaded + blocks.downloaded + blocks.removed) as usize
            + usize::from(cats.uploaded)
            + usize::from(cats.downloaded),
    )
}

/// Path of a folder under `Kritzel/` on OneDrive: each part cleaned with the PDF naming rules.
fn remote_folder_path(path: &str) -> String {
    path.split('/')
        .map(kritzel_core::sync_decision::sanitize_name)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn read_move_pairs() -> Vec<(String, String)> {
    provider_file("folder_moves.json")
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<Vec<(String, String)>>(&t).ok())
        .unwrap_or_default()
}

fn write_move_pairs(pairs: &[(String, String)]) {
    if let Some(file) = provider_file("folder_moves.json") {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, serde_json::to_string(pairs).unwrap_or_default());
    }
}

/// Remembers that a folder was renamed or moved here: the next sync moves `Kritzel/<alt>` on
/// OneDrive to `Kritzel/<neu>`, including all PDFs in it (also those the legacy Android app stored).
pub fn record_folder_moved(from: &str, to: &str) {
    let mut all = read_move_pairs();
    all.push((from.to_owned(), to.to_owned()));
    write_move_pairs(&all);
}

/// Moves the queued folders on OneDrive. If the new path already exists there (for example because the PDFs
/// moved individually) or the old one is missing, nothing happens; on a network error the entry stays for later.
fn apply_remote_folder_moves(tokens: &mut Account, report: &mut DownloadReport) {
    let pairs = read_move_pairs();
    if pairs.is_empty() {
        return;
    }
    let Ok(token) = access_token(tokens) else {
        return;
    };
    let mut ready = std::collections::HashSet::new();
    let mut remaining = Vec::new();
    for (from, to) in pairs {
        let (remote_from, remote_to) = (remote_folder_path(&from), remote_folder_path(&to));
        if remote_from.is_empty()
            || remote_to.is_empty()
            || remote_from.starts_with('_')
            || remote_to.starts_with('_')
        {
            continue;
        }
        let (full_from, full_to) = (
            format!("{ROOT}/{remote_from}"),
            format!("{ROOT}/{remote_to}"),
        );
        match (stat(&full_from, &token), stat(&full_to, &token)) {
            (Ok(Some(item)), Ok(None)) if item.is_folder => {
                match move_item(&item.id, &full_to, &token, &mut ready) {
                    Ok(()) => report.folders_moved += 1,
                    Err(error) => {
                        debug_log(&format!("Ordner verschieben: {error}"));
                        remaining.push((from, to));
                    }
                }
            }
            (Ok(_), Ok(_)) => {}
            _ => remaining.push((from, to)),
        }
    }
    write_move_pairs(&remaining);
}

/// Remembers a folder renamed, moved or deleted here: the next sync removes it on OneDrive
/// (`Kritzel/<Ordner>`, as in the legacy Android app), provided nothing is left in it and no notebook uses it any more.
pub fn record_folder_removed(path: &str) {
    let mut all = read_id_list(&provider_file_name("folder_deletes.json"));
    all.insert(path.to_owned());
    write_id_list(&provider_file_name("folder_deletes.json"), &all);
}

/// Folder without files (also in subfolders)?
fn folder_tree_is_empty(path: &str, token: &Conn) -> Result<bool, String> {
    for item in list(path, token)? {
        if !item.is_folder || !folder_tree_is_empty(&format!("{path}/{}", item.name), token)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Removes the queued folders on OneDrive. A folder still used by a notebook (or the folder list) stays, as does
/// one with files in it (for example PDFs the legacy Android app stored that are not regenerated here): better one
/// empty folder too many than a lost PDF. Folders whose name starts with "_" are never touched.
fn cleanup_remote_folders(tokens: &mut Account, used: &Ids, report: &mut DownloadReport) {
    let pending = read_id_list(&provider_file_name("folder_deletes.json"));
    if pending.is_empty() {
        return;
    }
    let Ok(token) = access_token(tokens) else {
        return;
    };
    let mut done = Ids::new();
    for path in &pending {
        let remote_path = remote_folder_path(path);
        let in_use = used
            .iter()
            .any(|u| u == path || u.starts_with(&format!("{path}/")));
        if remote_path.is_empty() || remote_path.starts_with('_') || path.contains("..") || in_use {
            done.insert(path.clone());
            continue;
        }
        let full = format!("{ROOT}/{remote_path}");
        match folder_tree_is_empty(&full, &token) {
            Ok(true) => match delete_path(&full, &token) {
                Ok(()) => {
                    report.folders_removed += 1;
                    done.insert(path.clone());
                }
                Err(error) => debug_log(&format!("Ordner löschen: {error}")),
            },
            // Still contains files (for example PDFs only removed in this run): retry at the next full
            // sync, do not forget forever.
            Ok(false) => debug_log(&format!(
                "Ordner „{path}“ enthält noch Dateien: bleibt vorerst in OneDrive"
            )),
            Err(error) => debug_log(&format!("Ordner prüfen: {error}")),
        }
    }
    let remaining: Ids = pending.difference(&done).cloned().collect();
    write_id_list(&provider_file_name("folder_deletes.json"), &remaining);
}

/// Cleans up empty folders under `Kritzel/` that no notebook or folder list here uses any more (leftovers of deleted
/// or renamed folders whose queue entry got lost). Folders with files and folders with "_" stay.
fn sweep_empty_remote_folders(
    tokens: &mut Account,
    used: &Ids,
    report: &mut DownloadReport,
    hooks: &SyncHooks,
) {
    let Ok(token) = access_token(tokens) else {
        return;
    };
    // All used paths in OneDrive spelling, including their parent folders.
    let mut keep: Ids = Ids::new();
    for path in used {
        let remote = remote_folder_path(path);
        let mut acc = String::new();
        for part in remote.split('/').filter(|p| !p.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            keep.insert(acc.clone());
        }
    }
    fn walk(
        path: &str,
        relative: &str,
        keep: &Ids,
        token: &Conn,
        report: &mut DownloadReport,
        hooks: &SyncHooks,
    ) {
        let Ok(items) = list(path, token) else {
            return;
        };
        for item in items.into_iter().filter(|i| i.is_folder) {
            if (hooks.cancelled)() {
                return;
            }
            if item.name.starts_with('_') && relative.is_empty() {
                continue;
            }
            let child_rel = if relative.is_empty() {
                item.name.clone()
            } else {
                format!("{relative}/{}", item.name)
            };
            let child = format!("{path}/{}", item.name);
            if keep.contains(&child_rel) {
                walk(&child, &child_rel, keep, token, report, hooks);
            } else if folder_tree_is_empty(&child, token).unwrap_or(false)
                && delete_path(&child, token).is_ok()
            {
                report.folders_removed += 1;
            }
        }
    }
    walk(ROOT, "", &keep, &token, report, hooks);
}

/// Does this notebook have anything to do in the sync? Upload, download, conflict check, update the bookmark or
/// maintain the PDF. Decided purely locally (no call), so unchanged notebooks do not hold up the sync.
fn doc_has_work(
    id: &str,
    meta: &kritzel_core::model::DocMeta,
    info: kritzel_core::sync_state::SyncInfo,
    remote: Option<&RemoteItem>,
    pdf: &PdfSync,
    pdf_paths: &std::collections::HashMap<String, String>,
    trashed: bool,
) -> bool {
    use kritzel_core::sync_plan::{DocInput, Step, plan_doc};
    let plan = plan_doc(&DocInput {
        id,
        modified: meta.modified,
        info: &info,
        remote,
        pdf_path: info.pdf_path.as_deref().unwrap_or(""),
        keep_local: false,
        prefer_remote: false,
    });
    if plan.refresh_state || !matches!(plan.step, Step::Nothing | Step::RenamePdfOrUpload) {
        return true;
    }
    if pdf.mode == PdfMode::Off {
        return false;
    }
    let marker_done = info.pdf_path.as_deref() == Some("");
    if trashed {
        // A trashed notebook's PDF has not been removed from the folders yet.
        return !marker_done;
    }
    // Back from the trash (recreate the PDF) or title/folder changed (move the PDF).
    marker_done
        || matches!(
            (&info.pdf_id, &info.pdf_path, pdf_paths.get(id)),
            (Some(_), Some(old), Some(target)) if !old.is_empty() && old != target
        )
}

/// Syncs the local notebooks with `Kritzel/_data`: upload, replace if OneDrive's version is newer, touch nothing on
/// changes on both sides. Decisions in the core (`sync_plan`, like Android `SyncManager.syncDoc`).
/// Not part of it (the legacy Android app does it): finished PDFs, folder moves, deletion, snippets, backup.
pub fn sync_docs(
    tokens: &mut Account,
    data: &Path,
    pdf: &PdfSync,
    only: Option<&Ids>,
    report: &mut DownloadReport,
    hooks: &SyncHooks,
) -> Result<(), String> {
    use kritzel_core::sync_plan::{DocInput, Resolution, Step, plan_doc, resolve_peek};
    use kritzel_core::sync_state::SyncInfo;
    // Move renamed or moved folders on OneDrive first (including PDFs), before single PDFs move.
    if only.is_none() && pdf.mode == PdfMode::Tree {
        apply_remote_folder_moves(tokens, report);
    }
    let token = access_token(tokens)?;
    let remote_items = list(&format!("{ROOT}/_data"), &token)?;
    let classified = kritzel_core::sync_all::classify_remote(&remote_items);
    let source_folders = kritzel_core::sync_all::remote_source_folders(&remote_items);
    // Read all headers once (cheap: only `doc.json` from the archive). From that: PDF paths and the notebooks that have
    // something to do. Only those run through the sync and count in the bar; unchanged notebooks cost no call.
    let mut locals: Vec<(String, PathBuf, kritzel_core::model::DocMeta)> = Vec::new();
    let trashed_ids = local_trashed(data);
    for entry in std::fs::read_dir(data).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".kritzel") else {
            continue;
        };
        if name.starts_with('.') || !kritzel_core::sync_all::is_doc_file_id(id) {
            continue;
        }
        let path = entry.path();
        match local_meta(&path) {
            Ok(meta) if meta.id == id => locals.push((id.to_owned(), path, meta)),
            Ok(_) => report.failed.push(format!(
                "{id}: Dateiname und Heft-Kennung passen nicht zusammen."
            )),
            // Broken file of a trashed notebook (for example an empty archive from the legacy Android app): do not
            // report.
            Err(_) if trashed_ids.contains(id) => {}
            Err(error) => report.failed.push(error),
        }
    }
    locals.sort_by(|a, b| a.0.cmp(&b.0));
    // Notebooks in the trash are synced too (so they can be restored on any device), but get
    // no finished PDF.
    let trashed = local_trashed(data);
    let mut state = load_sync_state();
    let mut folder_ready = false;
    // Where the finished PDFs belong (unique across all notebooks, as in the legacy Android app).
    let pdf_paths: std::collections::HashMap<String, String> = if pdf.mode == PdfMode::Off {
        Default::default()
    } else {
        let docs: Vec<kritzel_core::sync_decision::PdfDoc> = locals
            .iter()
            .filter(|(id, _, _)| !trashed.contains(id))
            .map(|(_, _, m)| kritzel_core::sync_decision::PdfDoc {
                id: &m.id,
                title: &m.title,
                folder: if pdf.mode == PdfMode::Flat {
                    ""
                } else {
                    &m.folder
                },
                created: m.created,
            })
            .collect();
        kritzel_core::sync_decision::pdf_paths(&docs, &Default::default(), ROOT)
    };
    let mut pdf_dirs_ready: std::collections::HashSet<String> = Default::default();
    // Partial sync (after deleting or leaving a notebook): only these notebooks; the PDF paths above know all of them.
    if let Some(only) = only {
        locals.retain(|(id, _, _)| only.contains(id));
    }
    // Archived notebooks are view-only and do not change: once synced, they stay out of the
    // sync (no upload, no PDF). If the folder is taken out of the archive, they run along again.
    let archived_folders = std::fs::read_to_string(data.join("_library.json"))
        .ok()
        .and_then(|t| kritzel_core::library::parse_library(&t))
        .map(|info| info.archived_folders)
        .unwrap_or_default();
    let in_archive = |folder: &str| {
        let parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
        (1..=parts.len()).any(|i| archived_folders.contains(&parts[..i].join("/")))
    };
    // Source PDFs travel separately from the notebook, also for unchanged and archived ones.
    let sources_pending: Ids = locals
        .iter()
        .filter(|(id, _, _)| {
            let done = state.docs.get(id).map(|i| i.src_done.clone());
            kritzel_core::sync_all::sources_need_sync(
                &local_sources(data, id),
                &done.unwrap_or_default(),
                source_folders.contains(id),
            )
        })
        .map(|(id, _, _)| id.clone())
        .collect();
    // Notebooks with a source PDF next to them that never got a PDF: made once, also without a change.
    let tried = read_pdf_tried();
    let first_pdf: Ids = locals
        .iter()
        .filter(|(id, _, meta)| {
            pdf.mode != PdfMode::Off
                && pdf_paths.contains_key(id)
                && !in_archive(&meta.folder)
                && state.docs.get(id).is_none_or(|i| i.pdf_id.is_none())
                && tried.get(id) != Some(&meta.modified)
                && !local_sources(data, id).is_empty()
        })
        .map(|(id, _, _)| id.clone())
        .collect();
    let work: Vec<usize> = locals
        .iter()
        .enumerate()
        .filter(|(_, (id, _, meta))| {
            sources_pending.contains(id)
                || first_pdf.contains(id)
                || (!(in_archive(&meta.folder)
                    && state.docs.contains_key(id)
                    && classified.by_doc.contains_key(id))
                    && doc_has_work(
                        id,
                        meta,
                        state.docs.get(id).cloned().unwrap_or_default(),
                        classified.by_doc.get(id),
                        pdf,
                        &pdf_paths,
                        trashed.contains(id),
                    ))
        })
        .map(|(index, _)| index)
        .collect();
    let total = work.len();
    for (index, position) in work.into_iter().enumerate() {
        wait_while_editing(hooks);
        if (hooks.cancelled)() {
            break;
        }
        let (id, path, meta) = locals[position].clone();
        (hooks.progress)(index, total, &meta.title);
        // Permanently deleted since the list was read: neither load it again nor report a missing file.
        if is_purge_pending(&id) || !path.exists() {
            continue;
        }
        let remote = classified.by_doc.get(&id);
        let mut info: SyncInfo = state.docs.get(&id).cloned().unwrap_or_default();
        // Sources first, so the notebook is complete on other devices and the PDF below can be made.
        if sources_pending.contains(&id) {
            let had = local_sources(data, &id);
            match access_token(tokens)
                .and_then(|token| sync_sources(&token, data, &id, source_folders.contains(&id)))
            {
                Ok(done) => {
                    if !done.is_subset(&had) {
                        (hooks.doc_ready)(&path);
                    }
                    info.src_done = done;
                    if let Some(entry) = state.docs.get_mut(&id) {
                        entry.src_done = info.src_done.clone();
                    }
                }
                Err(error) => report
                    .failed
                    .push(format!("{}: PDF-Vorlage: {error}", meta.title)),
            }
            // An archived notebook that is already synced needs nothing else.
            if in_archive(&meta.folder) && state.docs.contains_key(&id) && remote.is_some() {
                let _ = save_sync_state(&state);
                continue;
            }
        }
        let keep_local = (hooks.open_doc)().as_deref() == Some(id.as_str());
        let plan = plan_doc(&DocInput {
            id: &id,
            modified: meta.modified,
            info: &info,
            remote,
            // The new app does not manage PDFs: same path as remembered, so no rename is planned.
            pdf_path: info.pdf_path.as_deref().unwrap_or(""),
            keep_local,
            prefer_remote: false,
        });
        if plan.refresh_state
            && let Some(remote) = remote
        {
            info = info.with_remote(remote);
            state.docs.insert(id.clone(), info.clone());
        }
        let title = meta.title.clone();
        let uploaded_before = report.uploaded;
        // Upload as one step, so the upload decision and the conflict are counted in one place.
        let mut run_upload =
            |report: &mut DownloadReport,
             tokens: &mut Account,
             state: &mut kritzel_core::sync_state::SyncState| {
                match upload_doc(tokens, &id, &path, remote, &info, data, &mut folder_ready) {
                    Ok(UploadOutcome::Done(next, copy)) => {
                        state.docs.insert(id.clone(), next);
                        report.uploaded += 1;
                        if let Some(copy) = copy {
                            (hooks.doc_ready)(&copy);
                            report.conflicts += 1;
                            report.conflict_titles.push(title.clone());
                        }
                    }
                    Err(error) => report.failed.push(format!("{title}: {error}")),
                }
            };
        match plan.step {
            Step::Nothing | Step::RenamePdfOrUpload => {}
            Step::UploadWinning => run_upload(report, tokens, &mut state),
            Step::Download => {
                let Some(remote) = remote else { continue };
                let token = access_token(tokens)?;
                match fetch_doc(&id, &token, data)
                    .and_then(|fetched| local_meta(&path).map(|new_meta| (fetched, new_meta)))
                {
                    Ok((fetched, new_meta)) => {
                        let mut next = info.with_remote(remote);
                        next.kritzel_id = info.kritzel_id.clone().or(Some(remote.id.clone()));
                        next.synced_local_modified = new_meta.modified;
                        next.src_done.extend(fetched);
                        state.docs.insert(id.clone(), next);
                        report.updated += 1;
                        (hooks.doc_ready)(&path);
                    }
                    Err(error) => report.failed.push(format!("{}: {error}", meta.title)),
                }
            }
            Step::FetchAndPeek(purpose) => {
                let Some(remote) = remote else { continue };
                let token = access_token(tokens)?;
                let stand = match peek_remote(&id, &token, data) {
                    Ok(stand) => stand,
                    Err(error) => {
                        report.failed.push(format!("{}: {error}", meta.title));
                        continue;
                    }
                };
                let (resolution, _) = resolve_peek(
                    purpose,
                    &DocInput {
                        id: &id,
                        modified: meta.modified,
                        info: &info,
                        remote: Some(remote),
                        pdf_path: info.pdf_path.as_deref().unwrap_or(""),
                        keep_local,
                        prefer_remote: false,
                    },
                    plan.local_changed,
                    stand.as_ref(),
                );
                match resolution {
                    Resolution::UploadWinning => run_upload(report, tokens, &mut state),
                    Resolution::StateWithRemote => {
                        state.docs.insert(id.clone(), info.with_remote(remote));
                    }
                    // Both sides changed: OneDrive's version is kept as a copy, then our own applies
                    // (as in the legacy Android app: the syncing device keeps its version).
                    Resolution::SaveRemoteCopyThenUpload => {
                        match save_conflict_copy(&id, &token, data, &meta.title) {
                            Ok(copy) => {
                                (hooks.doc_ready)(&copy);
                                report.conflicts += 1;
                                report.conflict_titles.push(meta.title.clone());
                                run_upload(report, tokens, &mut state);
                            }
                            Err(error) => report
                                .failed
                                .push(format!("{}: Konfliktkopie: {error}", meta.title)),
                        }
                    }
                    Resolution::SaveLocalCopyThenTakeRemote | Resolution::ReportOpenConflict => {
                        report.conflicts += 1;
                        report.conflict_titles.push(meta.title.clone());
                    }
                    Resolution::OtherDocument => report.failed.push(format!(
                        "{}: Die Datei in der Cloud gehört zu einem anderen Heft.",
                        meta.title
                    )),
                }
            }
        }
        let (old_pdf_id, old_pdf_path) = state
            .docs
            .get(&id)
            .map(|i| (i.pdf_id.clone(), i.pdf_path.clone()))
            .unwrap_or_default();
        let mut pdf_rewritten = false;
        // Finished PDF: after every upload of the notebook (or if none is remembered yet); errors here are not fatal.
        // Also without upload, when the notebook is back from the trash (marker: empty path): recreate the PDF.
        let uploaded_now = report.uploaded > uploaded_before;
        let backfill = first_pdf.contains(&id) && state.docs.contains_key(&id);
        if (uploaded_now || backfill || old_pdf_path.as_deref() == Some(""))
            && !trashed.contains(&id)
            && let Some(target) = pdf_paths.get(&id)
        {
            let known = state.docs.get(&id).is_some_and(|i| i.pdf_id.is_some());
            // A first PDF for an unchanged notebook never replaces a file that is already there (for example the
            // user's own PDF of the same name, or one from the legacy app).
            let occupied = backfill
                && !uploaded_now
                && !known
                && match access_token(tokens).and_then(|token| stat(target, &token)) {
                    Ok(found) => found.is_some(),
                    Err(error) => {
                        report.failed.push(format!("PDF „{title}“: {error}"));
                        continue;
                    }
                };
            if occupied {
                record_pdf_tried(&id, meta.modified);
            } else if pdf.always || !known {
                match make_pdf(&path, &id, data, pdf) {
                    PdfOutcome::Made(bytes) => {
                        let result = access_token(tokens).and_then(|token| {
                            if let Some((dir, _)) = target.rsplit_once('/')
                                && pdf_dirs_ready.insert(dir.to_owned())
                            {
                                ensure_folder(dir, &token)?;
                            }
                            match upload(target, &token, &bytes, None, false) {
                                Ok(item) => Ok(item),
                                Err(UploadError::Changed) => {
                                    Err("PDF änderte sich in der Cloud".to_string())
                                }
                                Err(UploadError::Other(error)) => Err(error),
                            }
                        });
                        match result {
                            Ok(item) => {
                                if let Some(info) = state.docs.get_mut(&id) {
                                    info.pdf_id = Some(item.id);
                                    info.pdf_path = Some(target.clone());
                                }
                                report.pdfs += 1;
                                pdf_rewritten = true;
                                record_pdf_tried(&id, meta.modified);
                                // New location (title or folder changed): do not leave the old PDF behind.
                                if let (Some(old_id), Some(old)) = (&old_pdf_id, &old_pdf_path)
                                    && !old.is_empty()
                                    && old != target
                                    && let Ok(token) = access_token(tokens)
                                {
                                    let _ = delete_item(old_id, &token);
                                }
                            }
                            Err(error) => report.failed.push(format!("PDF „{title}“: {error}")),
                        }
                    }
                    PdfOutcome::Ignored => record_pdf_tried(&id, meta.modified),
                    PdfOutcome::Skipped(reason) => {
                        record_pdf_tried(&id, meta.modified);
                        report.pdf_skipped.push(format!("{title}: {reason}"))
                    }
                    PdfOutcome::Failed(error) => {
                        report.failed.push(format!("PDF „{title}“: {error}"))
                    }
                }
            }
        }
        if pdf.mode != PdfMode::Off {
            if trashed.contains(&id) {
                // Notebook in the trash: do not leave its PDF in the folders (OneDrive trash, 30 days there).
                match remove_pdf_of_trashed(tokens, &id, &meta, pdf, &pdf_paths, &mut state) {
                    Ok(true) => report.pdfs_removed += 1,
                    Ok(false) => {}
                    Err(error) => report
                        .failed
                        .push(format!("PDF „{title}“ entfernen: {error}")),
                }
            } else if !pdf_rewritten
                && let Some(target) = pdf_paths.get(&id)
                && let (Some(pdf_id), Some(old)) = (&old_pdf_id, &old_pdf_path)
                && !old.is_empty()
                && old != target
            {
                // Title or folder changed, the notebook itself did not: move the PDF to the new location.
                let moved = access_token(tokens)
                    .and_then(|token| move_item(pdf_id, target, &token, &mut pdf_dirs_ready));
                match moved {
                    Ok(()) => {
                        if let Some(info) = state.docs.get_mut(&id) {
                            info.pdf_path = Some(target.clone());
                        }
                        report.pdfs_moved += 1;
                    }
                    Err(error) => report
                        .failed
                        .push(format!("PDF „{title}“ verschieben: {error}")),
                }
            }
        }
        // Save after every notebook: if the sync aborts, no progress is lost.
        let _ = save_sync_state(&state);
    }
    (hooks.progress)(total, total, "");
    let _ = save_sync_state(&state);
    // Say it aloud if pages have lost their PDF: a backup holds it only for a few weeks.
    if only.is_none() && !(hooks.cancelled)() {
        let lacking: Vec<&str> = locals
            .iter()
            .filter(|(id, path, meta)| {
                !trashed.contains(id) && path.exists() && lacks_source(path, data, id, meta)
            })
            .map(|(_, _, meta)| meta.title.as_str())
            .collect();
        if !lacking.is_empty() {
            let names = lacking.iter().take(3).copied().collect::<Vec<_>>();
            report.failed.push(format!(
                "PDF-Vorlage fehlt in {} Heft(en), z. B. {}. Sie liegt vielleicht noch in einer Sicherung unter Kritzel/_backup.",
                lacking.len(),
                names.join(", ")
            ));
        }
    }
    // After a full sync: remove renamed, moved or deleted folders on OneDrive (only with the
    // PDF folders in the legacy Android style).
    if only.is_none() && pdf.mode == PdfMode::Tree {
        let mut used: Ids = std::fs::read_to_string(data.join("_library.json"))
            .ok()
            .and_then(|t| kritzel_core::library::parse_library(&t))
            .map(|info| info.folders)
            .unwrap_or_default();
        used.extend(
            locals
                .iter()
                .filter(|(id, _, _)| !trashed.contains(id))
                .map(|(_, _, m)| m.folder.clone()),
        );
        cleanup_remote_folders(tokens, &used, report);
        sweep_empty_remote_folders(tokens, &used, report, hooks);
    }
    Ok(())
}

/// Download missing notebooks, then sync the local ones (upload, update).
pub fn sync_all(
    tokens: &mut Account,
    data: &Path,
    pdf: &PdfSync,
    hooks: &SyncHooks,
) -> Result<DownloadReport, String> {
    let mut library_report = DownloadReport::default();
    // Trash first, so newly downloaded notebooks land in the right place right away.
    sync_library(tokens, data, &mut library_report, hooks);
    // Folder colors (file shared with the legacy Android app and the PC): merge, apply here, write back.
    match sync_folder_colors(tokens, data) {
        Ok(true) => (hooks.library_changed)(),
        Ok(false) => {}
        Err(error) => debug_log(&format!("Ordnerfarben nicht abgeglichen: {error}")),
    }
    if library_report.trashed
        + library_report.restored
        + library_report.purged
        + library_report.flags
        > 0
    {
        (hooks.library_changed)();
    }
    // Snippets and their categories (files shared with the legacy Android app and the PC).
    let blocks_changed = match sync_blocks(tokens, data) {
        Ok(n) => n,
        Err(error) => {
            debug_log(&format!("Bausteine nicht abgeglichen: {error}"));
            0
        }
    };
    let mut report = download_missing(tokens, data, hooks)?;
    report.blocks += blocks_changed;
    report.trashed += library_report.trashed;
    report.restored += library_report.restored;
    report.purged += library_report.purged;
    report.flags += library_report.flags;
    if !(hooks.cancelled)() {
        sync_docs(tokens, data, pdf, None, &mut report, hooks)?;
    }
    // The weekly backup last (large): the sync results are already in place, errors here are not fatal.
    match cloud_backup(tokens, data, pdf, hooks) {
        Ok(done) => report.backup_done = done,
        Err(error) => report.failed.push(format!("Sicherung: {error}")),
    }
    Ok(report)
}

/// Partial sync: only the named notebooks (and with `library` the trash), without downloading new notebooks. For the
/// automatic sync after deleting and when leaving a notebook.
pub fn sync_some(
    tokens: &mut Account,
    data: &Path,
    pdf: &PdfSync,
    ids: &Ids,
    library: bool,
    hooks: &SyncHooks,
) -> Result<DownloadReport, String> {
    let mut report = DownloadReport::default();
    if library {
        let mut library_report = DownloadReport::default();
        sync_library(tokens, data, &mut library_report, hooks);
        if library_report.trashed
            + library_report.restored
            + library_report.purged
            + library_report.flags
            > 0
        {
            (hooks.library_changed)();
        }
        report.trashed = library_report.trashed;
        report.restored = library_report.restored;
        report.purged = library_report.purged;
    }
    sync_docs(tokens, data, pdf, Some(ids), &mut report, hooks)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::{UploadError, explain_login_error, finish_upload};

    #[test]
    fn registration_errors_get_a_clear_german_hint() {
        let hint = explain_login_error(
            "invalid_client",
            "AADSTS7000218: The request body must contain 'client_assertion'",
        );
        assert!(hint.contains("Öffentliche Clientflows"));
        let unknown =
            explain_login_error("unauthorized_client", "AADSTS700016: Application not found");
        assert!(unknown.contains("Öffentliche Clientflows") || unknown.contains("App-ID"));
        assert!(explain_login_error("x", "AADSTS700016: nope").contains("App-ID"));
        assert_eq!(explain_login_error("x", ""), "Anmeldung nicht möglich");
        assert_eq!(
            explain_login_error("x", "Etwas anderes\nZweite Zeile"),
            "Etwas anderes"
        );
    }

    #[test]
    fn upload_answers_map_to_item_changed_or_error() {
        let ok = finish_upload(
            201,
            r#"{"id":"A1","name":"w1.kritzel","size":12,"eTag":"\"e1\"","lastModifiedDateTime":"2026-11-11T10:00:00Z","file":{"hashes":{"sha1Hash":"AB"}}}"#,
        );
        let Ok(item) = ok else {
            panic!("201 mit Eintrag muss gelingen")
        };
        assert_eq!(item.id, "A1");
        assert_eq!(item.hash.as_deref(), Some("sha1Hash:AB"));
        assert!(item.etag.is_some());
        // 412 (eTag mismatch) and 409 (file already exists) mean: recheck, do not overwrite.
        assert!(matches!(finish_upload(412, ""), Err(UploadError::Changed)));
        assert!(matches!(finish_upload(409, ""), Err(UploadError::Changed)));
        let Err(UploadError::Other(text)) = finish_upload(500, r#"{"error":{"message":"kaputt"}}"#)
        else {
            panic!("500 ist ein Fehler")
        };
        assert!(text.contains("kaputt"));
    }

    #[test]
    fn network_failures_while_waiting_for_the_login_are_retried() {
        assert!(super::is_transient_network_error(
            "Keine Verbindung: io: failed to lookup address information"
        ));
        assert!(!super::is_transient_network_error(
            "Die Anmeldung wurde abgelehnt."
        ));
    }

    #[test]
    fn pdf_mode_defaults_to_the_folder_tree_like_android_alt() {
        use super::PdfMode;
        assert_eq!(PdfMode::parse("tree"), PdfMode::Tree);
        assert_eq!(PdfMode::parse("flat"), PdfMode::Flat);
        assert_eq!(PdfMode::parse("off"), PdfMode::Off);
        // Unknown or old values: like the legacy Android app with folder structure.
        assert_eq!(PdfMode::parse(""), PdfMode::Tree);
    }

    #[test]
    fn a_paper_notebook_becomes_a_vector_pdf_and_an_endless_one_is_skipped() {
        use super::{PdfOutcome, PdfSync, make_pdf};
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele");
        let sync = PdfSync::from_settings(&kritzel_core::settings::Settings::default());
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-onedrive-pdf")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Paper pages (example "Linien einrasten"): vector PDF.
        let paper = examples.join("linien-einrasten/Beispiel Linien einrasten.kritzel");
        match make_pdf(&paper, "x", &dir, &sync) {
            PdfOutcome::Made(bytes) => assert!(bytes.starts_with(b"%PDF"), "keine PDF"),
            PdfOutcome::Skipped(reason) => panic!("ausgelassen: {reason}"),
            PdfOutcome::Ignored => panic!("Papierheft darf nicht übergangen werden"),
            PdfOutcome::Failed(error) => panic!("fehlgeschlagen: {error}"),
        }
        // Endless page: needs no PDF, silently skipped (no notice, no broken PDF).
        let endless = examples.join("beispiel-endlosblatt-web-v79.kritzel");
        assert!(
            matches!(make_pdf(&endless, "y", &dir, &sync), PdfOutcome::Ignored),
            "ein Endlosblatt muss still übergangen werden"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trash_merges_additions_and_restores_from_both_sides() {
        use super::{Ids, merge_trash};
        let ids = |v: &[&str]| -> Ids { v.iter().map(|s| s.to_string()).collect() };
        // This device's first sync (nothing remembered): everything from OneDrive and everything from here.
        assert_eq!(
            merge_trash(&ids(&["a", "b"]), &ids(&["c"]), &ids(&[])),
            ids(&["a", "b", "c"])
        );
        // "a" was restored here: it is dropped, even if OneDrive still lists it.
        assert_eq!(
            merge_trash(&ids(&["a", "b"]), &ids(&["b"]), &ids(&["a", "b"])),
            ids(&["b"])
        );
        // Another device restored "b", nothing done here: follows OneDrive.
        assert_eq!(
            merge_trash(&ids(&["a"]), &ids(&["a", "b"]), &ids(&["a", "b"])),
            ids(&["a"])
        );
        // Another device put "c" in the trash: it is added.
        assert_eq!(
            merge_trash(&ids(&["a", "c"]), &ids(&["a"]), &ids(&["a"])),
            ids(&["a", "c"])
        );
        // "d" newly trashed here, "c" there: both stay.
        assert_eq!(
            merge_trash(&ids(&["a", "c"]), &ids(&["a", "d"]), &ids(&["a"])),
            ids(&["a", "c", "d"])
        );
    }

    #[test]
    fn what_changes_during_a_sync_survives_it() {
        use super::{Ids, apply_late_changes};
        let ids = |v: &[&str]| -> Ids { v.iter().map(|s| s.to_string()).collect() };
        // "b" trashed and "a" restored while the sync ran; "c" arrived from another device.
        assert_eq!(
            apply_late_changes(&ids(&["a", "c"]), &ids(&["b"]), &ids(&["a"]), &ids(&[])),
            ids(&["b", "c"])
        );
        // Permanently deleted IDs do not return to the trash.
        assert_eq!(
            apply_late_changes(&ids(&["c"]), &ids(&["p"]), &ids(&[]), &ids(&["p"])),
            ids(&["c"])
        );
    }

    #[test]
    fn a_page_without_its_source_pdf_is_noticed() {
        use super::{lacks_source, local_sources};
        let data = std::env::temp_dir().join(format!("kritzel-sources-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "n", "title": "N",
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "BLANK", "src": "s", "idx": 0}]
        }))
        .unwrap();
        let path = data.join("n.kritzel");
        let mut file = kritzel_core::archive::KritzelFile::new(meta.clone());
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        assert!(lacks_source(&path, &data, "n", &meta));
        std::fs::create_dir_all(data.join("n.src")).unwrap();
        std::fs::write(data.join("n.src/s.pdf"), b"%PDF").unwrap();
        assert!(!lacks_source(&path, &data, "n", &meta));
        assert_eq!(local_sources(&data, "n"), ["s".to_string()].into());
        std::fs::remove_dir_all(data.join("n.src")).unwrap();
        file.set_entry("sources/s.pdf", b"%PDF".to_vec());
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        assert!(!lacks_source(&path, &data, "n", &meta));
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn tests_never_use_the_real_configuration() {
        let config = crate::config_path().unwrap();
        assert!(config.starts_with(std::env::temp_dir()), "{config:?}");
        assert!(super::load_tokens().is_none());
    }

    #[test]
    fn the_trash_in_the_library_file_is_set_exactly_and_other_fields_stay() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-onedrive-trash")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("_library.json"),
            r#"{"trashed":["b2","x9"],"favFolders":["Mathe"]}"#,
        )
        .unwrap();
        let target: super::Ids = ["a1", "b2"].iter().map(|s| s.to_string()).collect();
        // a1 is added (even though the file is still missing here), x9 is restored.
        assert_eq!(super::set_local_trash(&dir, &target), (1, 1));
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(dir.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(info.trashed, target);
        assert!(info.fav_folders.contains("Mathe"), "andere Felder bleiben");
        // A second pass changes nothing.
        assert_eq!(super::set_local_trash(&dir, &target), (0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pdf_of_a_trashed_notebook_is_found_by_name_unless_a_live_notebook_owns_it() {
        use super::{PdfMode, trashed_pdf_candidate};
        let meta: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "t1", "title": "Skript", "folder": "Mathe 3",
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let mut live = std::collections::HashMap::new();
        assert_eq!(
            trashed_pdf_candidate("t1", &meta, PdfMode::Tree, &live).as_deref(),
            Some("Kritzel/Mathe 3/Skript.pdf")
        );
        assert_eq!(
            trashed_pdf_candidate("t1", &meta, PdfMode::Flat, &live).as_deref(),
            Some("Kritzel/Skript.pdf")
        );
        // A notebook outside the trash has the same title in the same folder: delete nothing.
        live.insert("l2".to_string(), "Kritzel/Mathe 3/Skript.pdf".to_string());
        assert_eq!(
            trashed_pdf_candidate("t1", &meta, PdfMode::Tree, &live),
            None
        );
    }

    #[test]
    fn a_notebook_expires_after_thirty_days_in_the_trash() {
        use super::{TRASH_DAYS, expired_trash};
        let day = 24 * 60 * 60 * 1000_i64;
        let now = 100 * day;
        let mut stamps = std::collections::BTreeMap::new();
        stamps.insert("neu".to_string(), now - (TRASH_DAYS - 1) * day);
        stamps.insert("genau".to_string(), now - TRASH_DAYS * day);
        stamps.insert("alt".to_string(), now - 90 * day);
        let expired = expired_trash(&stamps, now);
        assert!(!expired.contains("neu"), "29 Tage: bleibt");
        assert!(expired.contains("genau") && expired.contains("alt"));
    }

    #[test]
    fn only_notebooks_with_something_to_do_go_through_the_sync() {
        use super::{PdfSync, doc_has_work};
        use kritzel_core::sync_state::{RemoteItem, SyncInfo};
        let meta = |modified: i64| -> kritzel_core::model::DocMeta {
            let mut m: kritzel_core::model::DocMeta = serde_json::from_value(serde_json::json!({
                "id": "a1", "title": "Heft", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
            }))
            .unwrap();
            m.modified = modified;
            m
        };
        let remote = RemoteItem {
            id: "r".into(),
            name: "a1.kritzel".into(),
            size: 1,
            modified: "2026-11-11T10:00:00Z".into(),
            hash: Some("sha1Hash:AB".into()),
            ..Default::default()
        };
        let synced = SyncInfo {
            kritzel_id: Some("r".into()),
            synced_local_modified: 10,
            remote_modified: Some("2026-11-11T10:00:00Z".into()),
            remote_hash: Some("sha1Hash:AB".into()),
            ..Default::default()
        };
        let off = PdfSync::off();
        let paths = std::collections::HashMap::new();
        // Nothing changed, nothing changed on OneDrive: no work.
        assert!(!doc_has_work(
            "a1",
            &meta(10),
            synced.clone(),
            Some(&remote),
            &off,
            &paths,
            false
        ));
        // Changed locally: upload.
        assert!(doc_has_work(
            "a1",
            &meta(11),
            synced.clone(),
            Some(&remote),
            &off,
            &paths,
            false
        ));
        // Changed on OneDrive: download.
        let mut changed = remote.clone();
        changed.hash = Some("sha1Hash:CD".into());
        assert!(doc_has_work(
            "a1",
            &meta(10),
            synced.clone(),
            Some(&changed),
            &off,
            &paths,
            false
        ));
        // Never uploaded: upload.
        assert!(doc_has_work(
            "a1",
            &meta(10),
            SyncInfo::default(),
            None,
            &off,
            &paths,
            false
        ));
    }

    #[test]
    fn the_local_time_label_has_date_and_time() {
        let label = super::local_label(1_794_385_000_000);
        // "DD.MM.YYYY HH:MM"
        assert_eq!(label.len(), 16, "{label}");
        assert_eq!(&label[2..3], ".");
        assert_eq!(&label[5..6], ".");
        assert_eq!(&label[10..11], " ");
        assert_eq!(&label[13..14], ":");
        let short = super::local_short(1_794_385_000_000);
        assert_eq!(short.len(), 12, "{short}");
        assert_eq!(&short[2..3], ".");
        assert_eq!(&short[5..7], ". ");
    }

    #[test]
    fn local_blocks_take_a_remote_version_only_if_the_local_file_is_unchanged() {
        use kritzel_core::block_cat_sync::CatStore;
        use kritzel_core::block_sync::BlockStore;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-onedrive-blocks")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = super::LocalBlocks {
            root: dir.join("_blocks"),
        };
        assert!(store.ids().is_empty());
        // If the file does not exist, a version may only be taken over with "expected: not present".
        assert!(!store.apply_remote("b1", Some("alt"), "{}"));
        assert!(store.apply_remote("b1", None, r#"{"name":"A"}"#));
        assert_eq!(store.ids(), ["b1"]);
        assert_eq!(store.read("b1").as_deref(), Some(r#"{"name":"A"}"#));
        // Locally different from expected in the meantime: overwrite nothing.
        assert!(!store.apply_remote("b1", Some("anders"), "{}"));
        assert!(store.apply_remote("b1", Some(r#"{"name":"A"}"#), r#"{"name":"B"}"#));
        // Categories: an unreadable file is set aside, not silently overwritten.
        let mut cats = super::LocalCats {
            file: dir.join("_blockcats.json"),
        };
        std::fs::write(&cats.file, "kaputt").unwrap();
        cats.write_text(r#"{"v":1}"#, true);
        assert_eq!(cats.read_text().as_deref(), Some(r#"{"v":1}"#));
        assert!(dir.join("_blockcats.json.bad").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod gap_tests {
    use super::*;

    #[test]
    fn folder_paths_are_cleaned_like_pdf_names() {
        assert_eq!(remote_folder_path("Schule/Mathe: 1?"), "Schule/Mathe_ 1_");
        assert_eq!(remote_folder_path(""), "");
    }

    #[test]
    fn tokens_debug_redacts_secrets() {
        let tokens = Tokens {
            client_id: "cid".into(),
            access: "SUPER_SECRET_ACCESS_TOKEN".into(),
            refresh: "SUPER_SECRET_REFRESH_TOKEN".into(),
            expires_at: 123,
            account: "user@example.org".into(),
        };
        let dbg = format!("{tokens:?}");
        assert!(!dbg.contains("SUPER_SECRET_ACCESS_TOKEN"));
        assert!(!dbg.contains("SUPER_SECRET_REFRESH_TOKEN"));
    }

    #[test]
    fn flags_follow_the_target_and_keep_other_fields() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-gap")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("_library.json"),
            r#"{"trashed":["x"],"archivedFolders":["Alt"]}"#,
        )
        .unwrap();
        let target: Ids = ["Neu".to_string()].into_iter().collect();
        let n = set_local_flags(&dir, kritzel_core::library::FolderFlag::Archived, &target);
        assert_eq!(n, 2);
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(dir.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(info.archived_folders, target);
        assert!(info.trashed.contains("x"));
        // Backup: one notebook gives a ZIP, none gives none.
        let zip_path = dir.join("b.zip");
        assert_eq!(build_backup_zip(&dir, &zip_path).unwrap(), 0);
        assert!(!zip_path.exists());
        std::fs::write(dir.join("a.kritzel"), b"abc").unwrap();
        assert_eq!(build_backup_zip(&dir, &zip_path).unwrap(), 1);
        assert!(zip_path.metadata().unwrap().len() > 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
