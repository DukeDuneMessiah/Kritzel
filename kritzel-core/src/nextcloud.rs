//! Nextcloud binding without network: addresses, request bodies and responses as pure functions, like
//! [`crate::onedrive`] for Microsoft Graph. The host makes the HTTP calls (desktop: `nextcloud_host.rs`) so
//! desktop, browser and mobile check the same rules. Procedure and decisions: `docs/NEXTCLOUD.md`.
//!
//! - Sign-in: Login Flow v2 (`POST /index.php/login/v2`, then polling at `poll.endpoint`). The result is an
//!   app password per device that can be revoked in Nextcloud under "Devices & sessions"; it also works with
//!   SSO and two-factor sign-in because the sign-in happens in the browser.
//! - Files: WebDAV under `/remote.php/dav/files/<user ID>/`. The user ID can differ from the login name
//!   (e.g. e-mail as login name) and comes from `/ocs/v2.php/cloud/user`.
//! - The ID of an entry is `oc:fileid` (stays the same when moving, like the ID on OneDrive). A
//!   WebDAV server without `oc:fileid` gets `path:<path>` as ID.
//! - The state of an entry is its ETag: it changes with every new content. Without a hash the sync decides
//!   cautiously with it: different ETag = changed (then the sync checks the notebook header before replacing anything).

use crate::sync_state::RemoteItem;
use serde_json::Value;

/// Folder in the Nextcloud root when nothing else is configured (like for OneDrive).
pub const DEFAULT_ROOT: &str = "Kritzel";
/// Name of the root folder in the sync paths (`Kritzel/_data/…`); mapped onto the configured folder.
pub const SYNC_ROOT: &str = "Kritzel";
/// Interval between two polls during sign-in (seconds). The docs suggest about one second; two
/// spare the server and the battery without anyone noticing.
pub const LOGIN_POLL_INTERVAL_S: u64 = 2;
/// How long a sign-in attempt stays valid (Login Flow v2: 20 minutes).
pub const LOGIN_TIMEOUT_S: u64 = 20 * 60;
/// Up to this size a file goes in one `PUT`; above it in chunks (Chunked Upload v2).
pub const SIMPLE_UPLOAD_MAX: usize = 20 * 1024 * 1024;
/// Size of a chunk for Chunked Upload v2 (Nextcloud requires 5 MB to 5 GB, only the last may be smaller).
pub const CHUNK_SIZE: usize = 10 * 1024 * 1024;

const DAV: &str = "DAV:";
const OC: &str = "http://owncloud.org/ns";
const SABRE: &str = "http://sabredav.org/ns";

/// Properties a folder listing should return.
pub const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
  <d:prop>
    <d:getetag/>
    <d:getlastmodified/>
    <d:getcontentlength/>
    <d:resourcetype/>
    <oc:fileid/>
    <oc:size/>
  </d:prop>
</d:propfind>"#;

/// Normalizes an entered server address: adds `https://`, removes paths like `/index.php/apps/files` (copied
/// from the address bar), the query and the trailing slash. Subfolder installations
/// (`https://example.org/nextcloud`) are kept.
pub fn normalize_server(input: &str) -> Result<String, String> {
    let mut text = input.trim().to_owned();
    if text.is_empty() {
        return Err("Bitte die Adresse der Nextcloud eingeben, z. B. cloud.example.org.".into());
    }
    if let Some(i) = text.find(['?', '#']) {
        text.truncate(i);
    }
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest.to_owned()),
        None => ("https".to_owned(), text.clone()),
    };
    if scheme != "https" && scheme != "http" {
        return Err("Die Adresse muss mit https:// beginnen.".into());
    }
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host.to_owned(), format!("/{path}")),
        None => (rest.clone(), String::new()),
    };
    if host.is_empty() || host.contains(char::is_whitespace) || host.contains('@') {
        return Err("Diese Adresse ist ungültig.".into());
    }
    let mut path = path;
    for marker in [
        "/index.php",
        "/remote.php",
        "/ocs/",
        "/apps/",
        "/login",
        "/s/",
    ] {
        if let Some(i) = path.find(marker) {
            path.truncate(i);
        }
    }
    let path = path.trim_end_matches('/');
    Ok(format!("{scheme}://{}{path}", host.to_ascii_lowercase()))
}

/// Unencrypted connection? Then every request sends the app password readably (hint in the UI).
pub fn is_insecure(server: &str) -> bool {
    server.starts_with("http://")
}

/// Normalizes the sync folder: without leading/trailing slashes, without `.`/`..`, empty =
/// [`DEFAULT_ROOT`].
pub fn normalize_root(input: &str) -> Result<String, String> {
    let parts: Vec<&str> = input
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.iter().any(|p| *p == "." || *p == "..") {
        return Err("Der Ordnername darf kein „.“ oder „..“ enthalten.".into());
    }
    if parts.is_empty() {
        return Ok(DEFAULT_ROOT.to_owned());
    }
    Ok(parts.join("/"))
}

/// Maps a sync path (`Kritzel/_data/x.kritzel`) onto the configured folder
/// (`Apps/Kritzel/_data/x.kritzel`). Other paths stay as they are.
pub fn map_root(root: &str, path: &str) -> String {
    let path = path.trim_matches('/');
    if path == SYNC_ROOT {
        root.to_owned()
    } else if let Some(rest) = path.strip_prefix(&format!("{SYNC_ROOT}/")) {
        format!("{root}/{rest}")
    } else {
        path.to_owned()
    }
}

// ---------- Sign-in (Login Flow v2) ----------

pub fn login_init_url(server: &str) -> String {
    format!("{server}/index.php/login/v2")
}

/// Response to the start of the sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginStart {
    /// Open in the browser: sign in there and authorize Kritzel.
    pub login_url: String,
    pub poll_endpoint: String,
    pub poll_token: String,
}

pub fn parse_login_start(code: u16, body: &str) -> Result<LoginStart, String> {
    if code == 404 {
        return Err(
            "Unter dieser Adresse antwortet keine Nextcloud (oder sie ist älter als Version 16)."
                .into(),
        );
    }
    if !(200..300).contains(&code) {
        return Err(error_message("Anmeldung starten", code, body));
    }
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "Unter dieser Adresse antwortet keine Nextcloud.".to_string())?;
    let http_url = |v: &Value, err: &str| -> Result<String, String> {
        let s = v.as_str().filter(|s| !s.is_empty()).ok_or(err)?;
        let lower = s.to_ascii_lowercase();
        let ok_scheme = lower.starts_with("https://") || lower.starts_with("http://");
        if !ok_scheme || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("Ungültige Adresse in der Serverantwort".into());
        }
        Ok(s.to_owned())
    };
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    Ok(LoginStart {
        login_url: http_url(&v["login"], "Antwort ohne Anmeldeadresse")?,
        poll_endpoint: http_url(&v["poll"]["endpoint"], "Antwort ohne Nachfrage-Adresse")?,
        poll_token: text(&v["poll"]["token"]).ok_or("Antwort ohne Nachfrage-Zeichen")?,
    })
}

/// Body of the poll (form `token=…`).
pub fn poll_body(token: &str) -> String {
    format!("token={}", crate::onedrive::url_encode(token))
}

/// Result of a successful sign-in.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub server: String,
    pub login_name: String,
    pub app_password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("server", &self.server)
            .field("login_name", &self.login_name)
            .field("app_password", &"…")
            .finish()
    }
}

/// Response to the poll: `Ok(None)` = not yet authorized (HTTP 404), `Ok(Some)` = signed in. The response with the
/// app password only comes once.
pub fn parse_login_poll(code: u16, body: &str) -> Result<Option<Credentials>, String> {
    if code == 404 {
        return Ok(None);
    }
    if code != 200 {
        return Err(error_message("Anmeldung", code, body));
    }
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let server = normalize_server(&text("server"))?;
    let (login_name, app_password) = (text("loginName"), text("appPassword"));
    if login_name.is_empty() || app_password.is_empty() {
        return Err("Die Nextcloud hat keine Zugangsdaten geliefert.".into());
    }
    Ok(Some(Credentials {
        server,
        login_name,
        app_password,
    }))
}

/// Own account (for the user ID in the WebDAV path and the display name).
pub fn user_url(server: &str) -> String {
    format!("{server}/ocs/v2.php/cloud/user?format=json")
}

/// Revokes the app password (`DELETE`, when signing out).
pub fn app_password_url(server: &str) -> String {
    format!("{server}/ocs/v2.php/core/apppassword?format=json")
}

/// (user ID, display name) from the response of [`user_url`].
pub fn parse_user(code: u16, body: &str) -> Result<(String, String), String> {
    if code == 401 {
        return Err(error_message("Konto lesen", code, body));
    }
    let v: Value = serde_json::from_str(body)
        .map_err(|_| format!("Konto lesen: unerwartete Antwort (HTTP {code})"))?;
    let data = &v["ocs"]["data"];
    let id = data["id"].as_str().unwrap_or_default().to_owned();
    if id.is_empty() {
        let message = v["ocs"]["meta"]["message"].as_str().unwrap_or_default();
        return Err(if message.is_empty() {
            format!("Konto lesen: HTTP {code}")
        } else {
            format!("Konto lesen: {message}")
        });
    }
    let display = data["display-name"]
        .as_str()
        .or_else(|| data["displayname"].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_owned();
    Ok((id, display))
}

/// `Authorization` header (HTTP Basic with app password).
pub fn basic_auth(login: &str, password: &str) -> String {
    format!("Basic {}", base64(format!("{login}:{password}").as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ---------- Adressen ----------

/// One path part for the address (RFC 3986: only `A–Z a–z 0–9 - . _ ~` stay).
pub fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Path for the address: parts encoded individually, empty parts dropped.
pub fn encode_path(path: &str) -> String {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Decodes `%XX` (paths in WebDAV responses).
pub fn decode_percent(s: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        (b as char).to_digit(16).map(|d| d as u8)
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let pair = (bytes[i] == b'%' && i + 2 < bytes.len())
            .then(|| Some(hex(bytes[i + 1])? << 4 | hex(bytes[i + 2])?))
            .flatten();
        match pair {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Root of an account's files: `https://…/remote.php/dav/files/<user ID>`.
pub fn files_url(server: &str, user_id: &str) -> String {
    format!("{server}/remote.php/dav/files/{}", encode_segment(user_id))
}

/// Address of a file or folder (`path` from the account's root).
pub fn file_url(server: &str, user_id: &str, path: &str) -> String {
    let encoded = encode_path(path);
    if encoded.is_empty() {
        files_url(server, user_id)
    } else {
        format!("{}/{encoded}", files_url(server, user_id))
    }
}

/// Folder for the chunks of a large file (Chunked Upload v2).
pub fn upload_dir_url(server: &str, user_id: &str, name: &str) -> String {
    format!(
        "{server}/remote.php/dav/uploads/{}/{}",
        encode_segment(user_id),
        encode_segment(name)
    )
}

/// Name of the `n`-th chunk (from 0): `00001`, `00002`, … (Nextcloud assembles them by name).
pub fn chunk_name(n: usize) -> String {
    format!("{:05}", n + 1)
}

/// Address for `SEARCH` (RFC 5323, root of the DAV tree).
pub fn search_url(server: &str) -> String {
    format!("{server}/remote.php/dav/")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Searches an entry by its `oc:fileid` in the whole account (for deleting and moving by ID when the
/// path is not known from a listing, e.g. after a restart).
pub fn search_by_id_body(user_id: &str, file_id: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<d:searchrequest xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
  <d:basicsearch>
    <d:select><d:prop><oc:fileid/><d:getetag/><d:resourcetype/><d:getcontentlength/></d:prop></d:select>
    <d:from><d:scope><d:href>/files/{}</d:href><d:depth>infinity</d:depth></d:scope></d:from>
    <d:where><d:eq><d:prop><oc:fileid/></d:prop><d:literal>{}</d:literal></d:eq></d:where>
    <d:orderby/>
  </d:basicsearch>
</d:searchrequest>"#,
        xml_escape(user_id),
        xml_escape(file_id)
    )
}

/// `oc:fileid` from the `OC-FileId` header of a response (`00000259oczn5x60nrdu` → `259`: leading digits, without
/// zeros).
pub fn file_id_from_header(header: &str) -> Option<String> {
    let digits: String = header
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let id = digits.trim_start_matches('0');
    (!digits.is_empty()).then(|| {
        if id.is_empty() {
            "0".to_owned()
        } else {
            id.to_owned()
        }
    })
}

/// Writes an ETag from a response header the way it appears in folder listings (with quotes).
pub fn quote_etag(etag: &str) -> String {
    let etag = etag.trim().trim_start_matches("W/");
    if etag.starts_with('"') {
        etag.to_owned()
    } else {
        format!("\"{etag}\"")
    }
}

/// Path part of the file root as it appears in WebDAV responses (decoded): `/nextcloud/remote.php/dav/files/anna`.
pub fn files_href_base(server: &str, user_id: &str) -> String {
    let path = server
        .split_once("://")
        .map_or("", |(_, rest)| rest.find('/').map_or("", |i| &rest[i..]));
    format!("{path}/remote.php/dav/files/{user_id}")
}

// ---------- Antworten ----------

/// An entry of a folder listing with its path from the account's root (without outer slashes).
#[derive(Clone, Debug, PartialEq)]
pub struct DavEntry {
    pub path: String,
    pub item: RemoteItem,
}

fn child<'a>(
    node: roxmltree::Node<'a, 'a>,
    ns: &str,
    name: &str,
) -> Option<roxmltree::Node<'a, 'a>> {
    node.children().find(|c| {
        c.is_element() && c.tag_name().name() == name && c.tag_name().namespace() == Some(ns)
    })
}

fn text_of(node: Option<roxmltree::Node>) -> String {
    node.and_then(|n| n.text())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Path of an `href` relative to `base` (decoded). Full addresses (`https://host/…`) are shortened to the path.
fn relative_path(href: &str, base: &str) -> Option<String> {
    let href = match href.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |i| &rest[i..]),
        None => href,
    };
    let decoded = decode_percent(href);
    let base = base.trim_end_matches('/');
    let rest = decoded.strip_prefix(base)?;
    if !(rest.is_empty() || rest.starts_with('/')) {
        return None;
    }
    Some(rest.trim_matches('/').to_owned())
}

/// Parses a `multistatus` response to `PROPFIND`. `base` = [`files_href_base`]. Entries outside the file root
/// are skipped. Properties only count from a `propstat` with status 200.
pub fn parse_multistatus(body: &str, base: &str) -> Result<Vec<DavEntry>, String> {
    let doc = roxmltree::Document::parse(body).map_err(|e| format!("Antwort nicht lesbar: {e}"))?;
    let mut out = Vec::new();
    for response in doc.descendants().filter(|n| {
        n.is_element() && n.tag_name().name() == "response" && n.tag_name().namespace() == Some(DAV)
    }) {
        let href = text_of(child(response, DAV, "href"));
        let Some(path) = relative_path(&href, base) else {
            continue;
        };
        let mut props = Vec::new();
        for propstat in response.children().filter(|c| {
            c.is_element()
                && c.tag_name().name() == "propstat"
                && c.tag_name().namespace() == Some(DAV)
        }) {
            let status = text_of(child(propstat, DAV, "status"));
            if status.split_whitespace().nth(1) == Some("200") {
                props.extend(child(propstat, DAV, "prop"));
            }
        }
        let find = |ns: &str, name: &str| props.iter().find_map(|p| child(*p, ns, name));
        let is_folder =
            find(DAV, "resourcetype").is_some_and(|r| child(r, DAV, "collection").is_some());
        let etag = Some(text_of(find(DAV, "getetag"))).filter(|e| !e.is_empty());
        let fileid = text_of(find(OC, "fileid"));
        let size = text_of(find(DAV, "getcontentlength"))
            .parse::<i64>()
            .or_else(|_| text_of(find(OC, "size")).parse::<i64>())
            .unwrap_or(0);
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        out.push(DavEntry {
            item: RemoteItem {
                id: if fileid.is_empty() {
                    format!("path:{path}")
                } else {
                    fileid
                },
                name,
                size,
                // The ETag is the state: new with every content (more precise than the date with seconds).
                modified: etag
                    .clone()
                    .unwrap_or_else(|| text_of(find(DAV, "getlastmodified"))),
                is_folder,
                hash: None,
                etag,
            },
            path,
        });
    }
    Ok(out)
}

/// Children of a folder from a `PROPFIND` response with `Depth: 1` (without the folder itself).
pub fn children_of(entries: Vec<DavEntry>, folder: &str) -> Vec<DavEntry> {
    let folder = folder.trim_matches('/');
    entries.into_iter().filter(|e| e.path != folder).collect()
}

/// Message from an error response (`<s:message>` from Sabre or `ocs.meta.message`), otherwise an understandable
/// text for the HTTP code.
pub fn error_message(what: &str, code: u16, body: &str) -> String {
    let from_xml = roxmltree::Document::parse(body).ok().and_then(|doc| {
        doc.descendants()
            .find(|n| n.tag_name().name() == "message" && n.tag_name().namespace() == Some(SABRE))
            .and_then(|n| n.text())
            .map(|t| t.trim().to_owned())
    });
    let from_json = || {
        serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|v| v["ocs"]["meta"]["message"].as_str().map(str::to_owned))
    };
    let known = match code {
        401 => Some("Die Nextcloud lehnt die Anmeldung ab (App-Passwort widerrufen?). Bitte abmelden und neu anmelden."),
        403 => Some("Kein Zugriff auf diesen Ordner."),
        423 => Some("Die Datei ist gerade gesperrt (wird woanders bearbeitet)."),
        429 => Some("Zu viele Anfragen: Die Nextcloud bremst gerade, später erneut versuchen."),
        503 => Some("Die Nextcloud ist gerade nicht erreichbar (Wartungsmodus?)."),
        507 => Some("Kein Speicherplatz mehr in der Nextcloud."),
        _ => None,
    };
    let detail = known
        .map(str::to_owned)
        .or(from_xml.filter(|m| !m.is_empty()))
        .or_else(|| from_json().filter(|m| !m.is_empty()))
        .unwrap_or_else(|| format!("HTTP {code}"));
    format!("{what}: {detail}")
}

/// Understandable text for TLS/connection errors (self-signed certificates are not accepted).
pub fn explain_connection_error(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if lower.contains("certificate")
        || lower.contains("unknownissuer")
        || lower.contains("invalid peer")
    {
        format!(
            "Keine Verbindung: Das Zertifikat der Nextcloud wird nicht anerkannt (selbst signiert?). Kritzel braucht ein gültiges Zertifikat, z. B. von Let's Encrypt. ({error})"
        )
    } else {
        format!("Keine Verbindung: {error}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses_are_cleaned() {
        assert_eq!(
            normalize_server("cloud.example.org").unwrap(),
            "https://cloud.example.org"
        );
        assert_eq!(
            normalize_server(" https://Cloud.Example.org/index.php/apps/files/?dir=/ ").unwrap(),
            "https://cloud.example.org"
        );
        assert_eq!(
            normalize_server("https://example.org/nextcloud/").unwrap(),
            "https://example.org/nextcloud"
        );
        assert_eq!(
            normalize_server("http://192.168.1.5:8080/remote.php/dav").unwrap(),
            "http://192.168.1.5:8080"
        );
        assert!(normalize_server("").is_err());
        assert!(normalize_server("ftp://x").is_err());
        assert!(normalize_server("https://user@host").is_err());
        assert!(is_insecure("http://x"));
        assert!(!is_insecure("https://x"));
    }

    #[test]
    fn the_sync_root_maps_onto_the_chosen_folder() {
        assert_eq!(normalize_root("").unwrap(), "Kritzel");
        assert_eq!(normalize_root("/Apps//Kritzel/").unwrap(), "Apps/Kritzel");
        assert!(normalize_root("a/../b").is_err());
        assert_eq!(
            map_root("Apps/Kritzel", "Kritzel/_data/x.kritzel"),
            "Apps/Kritzel/_data/x.kritzel"
        );
        assert_eq!(map_root("Apps/Kritzel", "Kritzel"), "Apps/Kritzel");
        assert_eq!(map_root("Apps/Kritzel", "KritzelX/a"), "KritzelX/a");
        assert_eq!(map_root("Kritzel", "Kritzel/_backup"), "Kritzel/_backup");
    }

    #[test]
    fn login_flow_answers_are_read() {
        let start = parse_login_start(
            200,
            r#"{"poll":{"token":"abc","endpoint":"https:\/\/c.org\/login\/v2\/poll"},"login":"https:\/\/c.org\/login\/v2\/flow\/xyz"}"#,
        )
        .unwrap();
        assert_eq!(start.poll_endpoint, "https://c.org/login/v2/poll");
        assert_eq!(start.login_url, "https://c.org/login/v2/flow/xyz");
        assert_eq!(start.poll_token, "abc");
        assert!(parse_login_start(404, "").is_err());
        assert!(parse_login_start(200, "<html>").is_err());
        assert_eq!(parse_login_poll(404, "").unwrap(), None);
        let done = parse_login_poll(
            200,
            r#"{"server":"https:\/\/c.org","loginName":"anna@x.ch","appPassword":"secret"}"#,
        )
        .unwrap()
        .unwrap();
        assert_eq!(done.server, "https://c.org");
        assert_eq!(done.login_name, "anna@x.ch");
        assert!(!format!("{done:?}").contains("secret"));
        assert_eq!(poll_body("a+b/c"), "token=a%2Bb%2Fc");
    }

    #[test]
    fn the_user_id_can_differ_from_the_login_name() {
        let (id, name) = parse_user(
            200,
            r#"{"ocs":{"meta":{"status":"ok","statuscode":200},"data":{"id":"anna","display-name":"Anna M."}}}"#,
        )
        .unwrap();
        assert_eq!((id.as_str(), name.as_str()), ("anna", "Anna M."));
        assert!(parse_user(401, "").is_err());
        assert!(parse_user(200, r#"{"ocs":{"meta":{"message":"nope"},"data":[]}}"#).is_err());
    }

    #[test]
    fn basic_auth_is_standard_base64() {
        assert_eq!(
            basic_auth("Aladdin", "open sesame"),
            "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"abc"), "YWJj");
    }

    #[test]
    fn paths_are_encoded_per_segment() {
        assert_eq!(
            file_url("https://c.org/nc", "anna m", "Kritzel/Mathe Ü/x.pdf"),
            "https://c.org/nc/remote.php/dav/files/anna%20m/Kritzel/Mathe%20%C3%9C/x.pdf"
        );
        assert_eq!(
            file_url("https://c.org", "a", ""),
            "https://c.org/remote.php/dav/files/a"
        );
        assert_eq!(decode_percent("Mathe%20%C3%9C"), "Mathe Ü");
        assert_eq!(decode_percent("100%"), "100%");
        assert_eq!(
            files_href_base("https://c.org/nc", "anna"),
            "/nc/remote.php/dav/files/anna"
        );
        assert_eq!(chunk_name(0), "00001");
        assert_eq!(
            file_id_from_header("00000259oczn5x60nrdu").as_deref(),
            Some("259")
        );
        assert_eq!(file_id_from_header("oc123"), None);
        assert_eq!(quote_etag("abc"), "\"abc\"");
        assert_eq!(quote_etag("\"abc\""), "\"abc\"");
        let body = search_by_id_body("a&b", "42");
        assert!(body.contains("<d:href>/files/a&amp;b</d:href>"));
        assert!(body.contains("<d:literal>42</d:literal>"));
        assert_eq!(
            upload_dir_url("https://c.org", "a", "k-1"),
            "https://c.org/remote.php/dav/uploads/a/k-1"
        );
    }

    const LISTING: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns" xmlns:oc="http://owncloud.org/ns">
 <d:response>
  <d:href>/nc/remote.php/dav/files/anna/Kritzel/_data/</d:href>
  <d:propstat><d:prop><d:getetag>"f0"</d:getetag><d:resourcetype><d:collection/></d:resourcetype><oc:fileid>10</oc:fileid><oc:size>99</oc:size></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>/nc/remote.php/dav/files/anna/Kritzel/_data/abc.kritzel</d:href>
  <d:propstat><d:prop><d:getetag>"e1"</d:getetag><d:getlastmodified>Tue, 11 Nov 2026 10:00:00 GMT</d:getlastmodified><d:getcontentlength>1234</d:getcontentlength><d:resourcetype/><oc:fileid>11</oc:fileid></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><oc:size/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>https://c.org/nc/remote.php/dav/files/anna/Kritzel/_data/Mathe%20%C3%9C</d:href>
  <d:propstat><d:prop><d:getetag>"e2"</d:getetag><d:resourcetype><d:collection/></d:resourcetype><oc:size>7</oc:size></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>/other/path</d:href>
  <d:propstat><d:prop><d:getetag>"x"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;

    #[test]
    fn a_listing_becomes_remote_items_with_file_ids_and_etags() {
        let all = parse_multistatus(LISTING, "/nc/remote.php/dav/files/anna").unwrap();
        assert_eq!(all.len(), 3);
        let kids = children_of(all, "Kritzel/_data");
        assert_eq!(kids.len(), 2);
        let file = &kids[0];
        assert_eq!(file.path, "Kritzel/_data/abc.kritzel");
        assert_eq!(file.item.id, "11");
        assert_eq!(file.item.name, "abc.kritzel");
        assert_eq!(file.item.size, 1234);
        assert_eq!(file.item.etag.as_deref(), Some("\"e1\""));
        assert_eq!(file.item.modified, "\"e1\"");
        assert!(!file.item.is_folder);
        let folder = &kids[1];
        assert_eq!(folder.path, "Kritzel/_data/Mathe Ü");
        assert_eq!(folder.item.name, "Mathe Ü");
        assert!(folder.item.is_folder);
        assert_eq!(folder.item.size, 7);
        // Without `oc:fileid` (another WebDAV server): the path is the ID.
        assert_eq!(folder.item.id, "path:Kritzel/_data/Mathe Ü");
    }

    #[test]
    fn error_texts_are_readable() {
        let body = r#"<?xml version="1.0"?><d:error xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns"><s:exception>Sabre\DAV\Exception\NotFound</s:exception><s:message>File with name x could not be located</s:message></d:error>"#;
        assert_eq!(
            error_message("Laden", 404, body),
            "Laden: File with name x could not be located"
        );
        assert!(error_message("Hochladen", 507, "").contains("Speicherplatz"));
        assert_eq!(error_message("X", 500, ""), "X: HTTP 500");
        assert!(
            explain_connection_error("invalid peer certificate: UnknownIssuer")
                .contains("Zertifikat")
        );
    }

    #[test]
    fn login_start_rejects_non_http_and_control_char_urls() {
        for bad_login in [
            "file:///C:/Windows/System32/calc.exe",
            "\\\\attacker\\share\\evil.exe",
            "javascript:alert(1)",
            "ms-msdt:/id",
            "https://cloud.example.org/login\0evil",
            "https://cloud.example.org/login\r\nfoo",
        ] {
            let body = serde_json::json!({
                "login": bad_login,
                "poll": { "endpoint": "https://cloud.example.org/poll", "token": "abc" }
            })
            .to_string();
            assert!(
                parse_login_start(200, &body).is_err(),
                "must reject login url {bad_login:?}"
            );
        }
        let bad_poll = serde_json::json!({
            "login": "https://cloud.example.org/login",
            "poll": { "endpoint": "file:///etc/passwd", "token": "abc" }
        })
        .to_string();
        assert!(parse_login_start(200, &bad_poll).is_err());
    }
}
