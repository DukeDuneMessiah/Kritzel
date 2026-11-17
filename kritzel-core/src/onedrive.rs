//! OneDrive binding without network, ported from the legacy Android `OneDriveApi.kt` and `OneDriveAuth.kt`: addresses,
//! request bodies and responses as pure functions. The host does the HTTP calls, the redirect and storing the
//! tokens. That way desktop, browser and mobile check the same rules.

use crate::sync_state::RemoteItem;
use serde_json::{json, Value};

pub const GRAPH: &str = "https://graph.microsoft.com/v1.0/me/drive";
pub const REDIRECT_URI: &str = "kritzel://auth";
pub const SCOPE: &str = "Files.ReadWrite offline_access User.Read";
pub const AUTHORITY: &str = "https://login.microsoftonline.com/common/oauth2/v2.0";
/// Fields the folder listing should return.
const SELECT: &str = "id,name,size,lastModifiedDateTime,folder,file,eTag";

/// Like Java `URLEncoder.encode(…, "UTF-8")`: letters, digits and `.-*_` stay, a space becomes `+`.
pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Path for the address: parts encoded individually, spaces as `%20`, empty parts dropped.
pub fn encode_path(path: &str) -> String {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(|p| url_encode(p).replace('+', "%20"))
        .collect::<Vec<_>>()
        .join("/")
}

/// Address of the first page of a folder listing (`path` empty = root).
pub fn list_url(path: &str) -> String {
    let node = if path.trim().is_empty() {
        format!("{GRAPH}/root")
    } else {
        format!("{GRAPH}/root:/{}:", encode_path(path))
    };
    format!("{node}/children?$top=200&$select={SELECT}")
}

/// Address of an entry in the path (without a trailing colon).
pub fn item_url(path: &str) -> String {
    format!("{GRAPH}/root:/{}", encode_path(path))
}

/// Address for creating a subfolder in `parent` (empty = root).
pub fn children_url(parent: &str) -> String {
    if parent.is_empty() {
        format!("{GRAPH}/root/children")
    } else {
        format!("{GRAPH}/root:/{}:/children", encode_path(parent))
    }
}

/// Body for creating a folder; an existing folder (HTTP 409) is not an error.
pub fn new_folder_body(name: &str) -> String {
    json!({"name": name, "folder": {}, "@microsoft.graph.conflictBehavior": "fail"}).to_string()
}

/// Folder parts of a path, accumulated from top to bottom: `a/b/c` → `a`, `a/b`, `a/b/c` with parent path.
pub fn folder_chain(path: &str) -> Vec<(String, String, String)> {
    let mut parent = String::new();
    let mut out = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        let current = if parent.is_empty() {
            part.to_string()
        } else {
            format!("{parent}/{part}")
        };
        out.push((parent.clone(), part.to_string(), current.clone()));
        parent = current;
    }
    out
}

/// Message from an error response: `error.message`, otherwise `HTTP <code>`.
pub fn error_message(what: &str, code: u16, body: &str) -> String {
    let msg = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .filter(|m| !m.is_empty());
    format!("{what}: {}", msg.unwrap_or_else(|| format!("HTTP {code}")))
}

/// Hash from `file.hashes`; the kind comes first so a SHA-1 is never compared with a quickXor.
pub fn parse_hash(item: &Value) -> Option<String> {
    let hashes = item.get("file")?.get("hashes")?;
    ["sha256Hash", "sha1Hash", "quickXorHash"]
        .iter()
        .find_map(|k| {
            hashes
                .get(*k)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .map(|v| format!("{k}:{v}"))
        })
}

pub fn parse_item(item: &Value) -> Result<RemoteItem, String> {
    let text = |k: &str| {
        item.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    Ok(RemoteItem {
        id: item
            .get("id")
            .and_then(Value::as_str)
            .ok_or("Eintrag ohne Kennung")?
            .to_string(),
        name: text("name"),
        size: item.get("size").and_then(Value::as_i64).unwrap_or(0),
        modified: text("lastModifiedDateTime"),
        is_folder: item.get("folder").is_some(),
        hash: parse_hash(item),
        etag: Some(text("eTag")).filter(|e| !e.is_empty()),
    })
}

/// One page of the folder listing: entries and, if it continues, the address of the next page.
pub fn parse_list_page(body: &str) -> Result<(Vec<RemoteItem>, Option<String>), String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let items = v["value"]
        .as_array()
        .ok_or("Antwort ohne Liste")?
        .iter()
        .map(parse_item)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((
        items,
        v.get("@odata.nextLink")
            .and_then(Value::as_str)
            .map(str::to_string),
    ))
}

/// Body for renaming an entry.
pub fn rename_body(new_name: &str) -> String {
    json!({"name": new_name}).to_string()
}

/// Body for opening an upload session for large files (replaces an existing file).
pub fn upload_session_body() -> String {
    json!({"item": {"@microsoft.graph.conflictBehavior": "replace"}}).to_string()
}

/// From this size on a file needs an upload session (Graph allows simple uploads up to 4 MB).
pub const SIMPLE_UPLOAD_MAX: usize = 4 * 1024 * 1024;

// ---------- Sign-in (OAuth2 with PKCE) ----------

/// SHA-256 (for the PKCE checksum; no extra package needed).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, c) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// Base64 URL-safe, without padding (PKCE).
pub fn base64_url(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Random string of length `len` from arbitrary random bytes (the host supplies them from system randomness).
pub fn random_string(random_bytes: &[u8], len: usize) -> String {
    base64_url(random_bytes).chars().take(len).collect()
}

/// PKCE challenge for the verifier.
pub fn code_challenge(verifier: &str) -> String {
    base64_url(&sha256(verifier.as_bytes()))
}

/// Address of the Microsoft sign-in page.
pub fn authorize_url(client_id: &str, state: &str, verifier: &str) -> String {
    let q = [
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT_URI),
        ("response_mode", "query"),
        ("scope", SCOPE),
        ("state", state),
        ("code_challenge", &code_challenge(verifier)),
        ("code_challenge_method", "S256"),
        ("prompt", "select_account"),
    ];
    format!("{AUTHORITY}/authorize?{}", form(&q))
}

/// `application/x-www-form-urlencoded` like Java.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn token_url() -> String {
    format!("{AUTHORITY}/token")
}

/// Body for redeeming the code after sign-in.
pub fn code_exchange_body(client_id: &str, code: &str, verifier: &str) -> String {
    form(&[
        ("client_id", client_id),
        ("scope", SCOPE),
        ("code", code),
        ("redirect_uri", REDIRECT_URI),
        ("grant_type", "authorization_code"),
        ("code_verifier", verifier),
    ])
}

/// Body for refreshing the access token.
pub fn refresh_body(client_id: &str, refresh_token: &str) -> String {
    form(&[
        ("client_id", client_id),
        ("scope", SCOPE),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ])
}

/// Evaluates the return address `kritzel://auth?code=…&state=…`: the code or a message.
pub fn parse_callback(url: &str, expected_state: &str) -> Result<String, String> {
    let query = url
        .split_once('?')
        .map_or("", |(_, q)| q.split('#').next().unwrap_or(""));
    let get = |key: &str| -> Option<String> {
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| url_decode(v))
    };
    if let Some(error) = get("error") {
        return Err(get("error_description").unwrap_or(error));
    }
    let code = get("code").ok_or("Keine Antwort von Microsoft erhalten")?;
    if expected_state.is_empty() || get("state").as_deref() != Some(expected_state) {
        return Err("Ungültige Antwort (state stimmt nicht)".into());
    }
    Ok(code)
}

pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len()
                && b[i + 1].is_ascii_hexdigit()
                && b[i + 2].is_ascii_hexdigit() =>
            {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'?'));
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Stored tokens after a token response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub access: String,
    /// `None` if the response contained no new refresh token (the old one stays).
    pub refresh: Option<String>,
    /// Ablaufzeit in ms (Unix).
    pub expiry_ms: i64,
}

/// Evaluates the token service's response. `now_ms` is the host's clock time.
pub fn parse_token(code: u16, body: &str, now_ms: i64) -> Result<Token, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| format!("Unerwartete Antwort von Microsoft (HTTP {code})"))?;
    if !(200..300).contains(&code) {
        let desc = v["error_description"].as_str().filter(|d| !d.is_empty());
        return Err(desc
            .map(str::to_string)
            .or_else(|| v["error"].as_str().map(str::to_string))
            .unwrap_or(format!("HTTP {code}")));
    }
    Ok(Token {
        access: v["access_token"]
            .as_str()
            .ok_or("Antwort ohne Zugriffszeichen")?
            .to_string(),
        refresh: v["refresh_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        expiry_ms: now_ms + v["expires_in"].as_i64().unwrap_or(3600) * 1000,
    })
}

/// Does the access token need to be refreshed (one minute of reserve)?
pub fn needs_refresh(access: &str, expiry_ms: i64, now_ms: i64) -> bool {
    access.is_empty() || now_ms >= expiry_ms - 60_000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn sha256_and_pkce_match_the_reference_vectors() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(&[b'a'; 1000])),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
        // RFC 7636, appendix B.
        assert_eq!(
            code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(base64_url(b"\xfb\xff"), "-_8");
        assert_eq!(random_string(&[0u8; 60], 10), "AAAAAAAAAA");
    }

    #[test]
    fn urls_are_encoded_like_the_android_client() {
        assert_eq!(
            encode_path("Kritzel/Mathe Übung/a+b.pdf"),
            "Kritzel/Mathe%20%C3%9Cbung/a%2Bb.pdf"
        );
        assert_eq!(encode_path("//a//b/"), "a/b");
        assert_eq!(url_encode("a b*c~"), "a+b*c%7E");
        assert_eq!(
            list_url("Kritzel/_data"),
            "https://graph.microsoft.com/v1.0/me/drive/root:/Kritzel/_data:/children?$top=200&$select=id,name,size,lastModifiedDateTime,folder,file,eTag"
        );
        assert!(list_url("  ").contains("/root/children?"));
        assert_eq!(
            item_url("a b"),
            "https://graph.microsoft.com/v1.0/me/drive/root:/a%20b"
        );
        assert_eq!(children_url(""), format!("{GRAPH}/root/children"));
        assert_eq!(children_url("A/B"), format!("{GRAPH}/root:/A/B:/children"));
        let chain = folder_chain("A/B/C");
        assert_eq!(
            chain[2],
            ("A/B".to_string(), "C".to_string(), "A/B/C".to_string())
        );
        assert!(new_folder_body("x").contains("\"fail\""));
        assert_eq!(rename_body("n"), r#"{"name":"n"}"#);
    }

    #[test]
    fn lists_and_errors_are_parsed() {
        let page = r#"{"value":[
            {"id":"1","name":"a.kritzel","size":42,"lastModifiedDateTime":"2026-11-09T10:00:00Z","eTag":"\"x\"",
             "file":{"hashes":{"quickXorHash":"QQ==","sha1Hash":"AB"}}},
            {"id":"2","name":"Ordner","folder":{"childCount":3}}
        ],"@odata.nextLink":"https://next"}"#;
        let (items, next) = parse_list_page(page).unwrap();
        assert_eq!(next.as_deref(), Some("https://next"));
        assert_eq!(
            items[0].hash.as_deref(),
            Some("sha1Hash:AB"),
            "sha256 vor sha1 vor quickXor"
        );
        assert_eq!((items[0].size, items[0].is_folder), (42, false));
        assert!(items[1].is_folder && items[1].hash.is_none() && items[1].etag.is_none());
        assert!(parse_list_page(r#"{"value":[{"name":"ohne id"}]}"#).is_err());
        assert!(parse_list_page("kaputt").is_err());
        assert_eq!(
            error_message(
                "Ordner lesen",
                403,
                r#"{"error":{"message":"Zugriff verweigert"}}"#
            ),
            "Ordner lesen: Zugriff verweigert"
        );
        assert_eq!(
            error_message("Ordner lesen", 500, "<html>"),
            "Ordner lesen: HTTP 500"
        );
        assert!(
            parse_hash(&serde_json::json!({"file": {"hashes": {"sha256Hash": "Z"}}}))
                .unwrap()
                .starts_with("sha256Hash:")
        );
    }

    #[test]
    fn login_flow_helpers() {
        let url = authorize_url("cid", "st", "ver");
        assert!(url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=cid&response_type=code"));
        assert!(
            url.contains("redirect_uri=kritzel%3A%2F%2Fauth")
                && url.contains("code_challenge_method=S256")
        );
        assert!(url.contains("scope=Files.ReadWrite+offline_access+User.Read"));
        assert_eq!(
            parse_callback("kritzel://auth?code=abc%20d&state=s1", "s1").unwrap(),
            "abc d"
        );
        assert_eq!(
            parse_callback("kritzel://auth?code=abc&state=zzz", "s1").unwrap_err(),
            "Ungültige Antwort (state stimmt nicht)"
        );
        assert!(
            parse_callback("kritzel://auth?code=abc&state=s1", "").is_err(),
            "ohne gemerkten state nie annehmen"
        );
        assert_eq!(
            parse_callback(
                "kritzel://auth?error=access_denied&error_description=Abbruch+durch+Nutzer",
                "s"
            )
            .unwrap_err(),
            "Abbruch durch Nutzer"
        );
        assert_eq!(
            parse_callback("kritzel://auth", "s").unwrap_err(),
            "Keine Antwort von Microsoft erhalten"
        );
        let body = code_exchange_body("cid", "c o", "ver");
        assert!(
            body.contains("code=c+o")
                && body.contains("grant_type=authorization_code")
                && body.contains("code_verifier=ver")
        );
        assert!(refresh_body("cid", "r").contains("grant_type=refresh_token"));
        assert_eq!(url_decode("a%2Fb+c%zz%"), "a/b c%zz%");
    }

    #[test]
    fn token_answers_and_refresh_timing() {
        let ok = r#"{"access_token":"AT","refresh_token":"RT","expires_in":3600}"#;
        let t = parse_token(200, ok, 1_000).unwrap();
        assert_eq!(
            (t.access.as_str(), t.refresh.as_deref(), t.expiry_ms),
            ("AT", Some("RT"), 3_601_000)
        );
        assert_eq!(
            parse_token(200, r#"{"access_token":"AT"}"#, 0)
                .unwrap()
                .refresh,
            None
        );
        assert_eq!(
            parse_token(
                400,
                r#"{"error":"invalid_grant","error_description":"abgelaufen"}"#,
                0
            )
            .unwrap_err(),
            "abgelaufen"
        );
        assert_eq!(
            parse_token(400, r#"{"error":"invalid_grant"}"#, 0).unwrap_err(),
            "invalid_grant"
        );
        assert!(parse_token(502, "Bad Gateway", 0)
            .unwrap_err()
            .contains("HTTP 502"));
        assert!(
            needs_refresh("", 10_000_000, 0)
                && needs_refresh("x", 100_000, 40_001)
                && !needs_refresh("x", 100_000, 39_999)
        );
    }
}
