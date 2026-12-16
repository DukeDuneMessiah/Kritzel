//! Kritzel Tasks Protocol v1, client side without network: the data types, the addresses, the request bodies and
//! the lenient parsing of the answers as pure functions. The host makes the HTTP calls (desktop:
//! `tasks_host.rs`), so every platform checks the same rules. The protocol itself is described in
//! `docs/TASK_PROTOCOL.md`; anyone can implement it in their own to-do app.
//!
//! - Resources: tasks (to-dos), tags and timer entries.
//! - A server only implements what it can and says so in `GET /kritzel/v1/info` (`capabilities`).
//! - Parsing is lenient: unknown fields are ignored, ids may be strings or numbers, a list may be a bare array or
//!   wrapped in an object (`{"tasks": [...]}`). New optional fields do not raise the protocol version.

use serde_json::{json, Value};

/// Version of the protocol this client speaks.
pub const PROTOCOL: u32 = 1;
/// Path prefix added to the server address the user enters.
pub const API_PREFIX: &str = "/kritzel/v1";

/// Capability names a server may announce in `info`.
pub mod cap {
    /// Lists tasks (`GET /tasks`).
    pub const TASKS: &str = "tasks";
    /// Lists tags (`GET /tags`).
    pub const TAGS: &str = "tags";
    /// Accepts timer entries (`POST /timers`, `PATCH /timers/{id}`).
    pub const TIMERS: &str = "timers";
    /// Lets the client change things: complete a task.
    pub const WRITE: &str = "write";
    /// Two-way control of the running timer: Kritzel reports pause/resume and polls `GET /timers/{id}` for `state`.
    pub const TIMER_CONTROL: &str = "timer_control";
}

/// Answer of `GET /kritzel/v1/info`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub protocol: u32,
    pub capabilities: Vec<String>,
}

impl Info {
    /// `true` when the server announced this capability.
    pub fn has(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|c| c == capability)
    }
}

/// One to-do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// Due date or time as sent by the server (`2026-12-17` or RFC 3339), shown as is.
    pub due: Option<String>,
    /// Planned working time in minutes; the focus timer starts with it.
    pub estimate_minutes: Option<u32>,
    /// Names of the tags (a server may send tag objects; the name is taken).
    pub tags: Vec<String>,
    pub done: bool,
}

/// One tag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    pub id: String,
    pub name: String,
    /// `#rrggbb`, if the server has one.
    pub color: Option<String>,
}

/// What a timer entry measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerKind {
    Focus,
    Break,
}

impl TimerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::Break => "break",
        }
    }
}

/// Address of an API path below the server address the user entered (`http://host:8080` or with a trailing slash).
pub fn endpoint(server: &str, path: &str) -> String {
    let base = server.trim().trim_end_matches('/');
    let base = base.strip_suffix(API_PREFIX).unwrap_or(base);
    format!("{base}{API_PREFIX}/{}", path.trim_start_matches('/'))
}

/// `true` for an address the client accepts (`http://` or `https://` with a host).
pub fn valid_server(server: &str) -> bool {
    let s = server.trim();
    s.strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .is_some_and(|rest| !rest.trim_matches('/').is_empty())
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn list<'a>(value: &'a Value, key: &str) -> Result<&'a Vec<Value>, String> {
    value
        .as_array()
        .or_else(|| value.get(key).and_then(Value::as_array))
        .ok_or_else(|| format!("Antwort ohne Liste „{key}“"))
}

/// Parses the answer of `GET /info`.
pub fn parse_info(body: &str) -> Result<Info, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let protocol = v["protocol"]
        .as_u64()
        .and_then(|p| u32::try_from(p).ok())
        .ok_or("Antwort ohne „protocol“")?;
    Ok(Info {
        name: v["name"].as_str().unwrap_or_default().to_owned(),
        protocol,
        capabilities: v["capabilities"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// `true` when this client can talk to a server of that protocol version (same major version).
pub fn compatible(info: &Info) -> bool {
    info.protocol == PROTOCOL
}

fn parse_task(v: &Value) -> Option<Task> {
    let id = text(&v["id"])?;
    let title = v["title"]
        .as_str()
        .or_else(|| v["content"].as_str())?
        .trim();
    if title.is_empty() {
        return None;
    }
    let tags = v["tags"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    t.as_str()
                        .map(str::to_owned)
                        .or_else(|| t["name"].as_str().map(str::to_owned))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Task {
        id,
        title: title.to_owned(),
        due: v["due"]
            .as_str()
            .filter(|d| !d.is_empty())
            .map(str::to_owned),
        estimate_minutes: v["estimate_minutes"]
            .as_u64()
            .and_then(|m| u32::try_from(m).ok())
            .filter(|m| *m > 0),
        tags,
        done: v["done"].as_bool().unwrap_or(false),
    })
}

/// Parses the answer of `GET /tasks`. Entries without id or title are skipped, not an error.
pub fn parse_tasks(body: &str) -> Result<Vec<Task>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    Ok(list(&v, "tasks")?.iter().filter_map(parse_task).collect())
}

/// Parses the answer of `GET /tags`.
pub fn parse_tags(body: &str) -> Result<Vec<Tag>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    Ok(list(&v, "tags")?
        .iter()
        .filter_map(|t| {
            Some(Tag {
                id: text(&t["id"])?,
                name: t["name"].as_str()?.to_owned(),
                color: t["color"].as_str().map(str::to_owned),
            })
        })
        .collect())
}

/// Query of `GET /tasks`: open tasks, optionally of one tag and due until a date (`YYYY-MM-DD`).
pub fn tasks_query(tag: Option<&str>, due_before: Option<&str>) -> String {
    let mut query = String::from("tasks?status=open");
    if let Some(tag) = tag {
        query.push_str("&tag=");
        query.push_str(&percent_encode(tag));
    }
    if let Some(date) = due_before {
        query.push_str("&due_before=");
        query.push_str(&percent_encode(date));
    }
    query
}

/// Body of `POST /timers` when a phase starts. `task_id` is empty when no task is chosen.
pub fn timer_start_body(
    task_id: Option<&str>,
    kind: TimerKind,
    started_at: &str,
    planned_secs: u64,
) -> String {
    json!({
        "task_id": task_id,
        "kind": kind.as_str(),
        "started_at": started_at,
        "planned_secs": planned_secs,
        "state": TimerState::Running.as_str(),
    })
    .to_string()
}

/// Body of `PATCH /timers/{id}` when the phase ends. `completed` is `false` when it was stopped or skipped.
pub fn timer_end_body(ended_at: &str, completed: bool) -> String {
    json!({ "ended_at": ended_at, "completed": completed, "state": TimerState::Stopped.as_str() })
        .to_string()
}

/// State of an open timer entry. The user's to-do app may set it to control Kritzel's timer (`timer_control`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerState {
    Running,
    Paused,
    Stopped,
}

impl TimerState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
        }
    }

    /// Unknown words are not a state (the caller ignores them).
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "running" => Some(Self::Running),
            "paused" => Some(Self::Paused),
            "stopped" => Some(Self::Stopped),
            _ => None,
        }
    }
}

/// Body of `PATCH /timers/{id}` when the user pauses or resumes in Kritzel.
pub fn timer_state_body(state: TimerState, updated_at: &str) -> String {
    json!({ "state": state.as_str(), "updated_at": updated_at }).to_string()
}

/// Reads `state` from the answer of `GET /timers/{id}`. `Ok(None)` when the server sends none or an unknown word.
pub fn parse_timer_state(body: &str) -> Result<Option<TimerState>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    Ok(v["state"].as_str().and_then(TimerState::parse))
}

/// How often Kritzel asks for the state of an open entry (seconds).
pub const STATE_POLL_SECS: u64 = 5;

/// Reads the id of the entry from the answer of `POST /timers`.
pub fn parse_timer_id(body: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    text(&v["id"]).ok_or_else(|| "Antwort ohne „id“".to_owned())
}

/// Seconds since 1970-01-01 as `YYYY-MM-DDTHH:MM:SSZ` (UTC), the time format of the protocol.
pub fn rfc3339_utc(unix_secs: u64) -> String {
    let days = i64::try_from(unix_secs / 86_400).unwrap_or(0);
    let rest = unix_secs % 86_400;
    // Days since 1970 to a civil date (algorithm of H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// Encodes one path segment (a task or entry id) for an address.
pub fn percent_encode_segment(text: &str) -> String {
    percent_encode(text)
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte))
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_addresses_without_doubling_the_prefix() {
        assert_eq!(
            endpoint("http://localhost:8080", "info"),
            "http://localhost:8080/kritzel/v1/info"
        );
        assert_eq!(
            endpoint(" http://h/ ", "/tasks"),
            "http://h/kritzel/v1/tasks"
        );
        assert_eq!(
            endpoint("https://h/kritzel/v1", "tags"),
            "https://h/kritzel/v1/tags"
        );
    }

    #[test]
    fn checks_server_addresses() {
        assert!(valid_server("http://localhost:8080"));
        assert!(valid_server("https://todo.example.org/"));
        assert!(!valid_server("ftp://x"));
        assert!(!valid_server("https://"));
        assert!(!valid_server("localhost"));
    }

    #[test]
    fn parses_info_and_capabilities() {
        let info = parse_info(
            r#"{"name":"Mine","protocol":1,"capabilities":["tasks","timers"],"extra":1}"#,
        )
        .unwrap();
        assert_eq!(info.name, "Mine");
        assert!(compatible(&info));
        assert!(info.has(cap::TASKS) && info.has(cap::TIMERS));
        assert!(!info.has(cap::WRITE));
        assert!(parse_info(r#"{"name":"x"}"#).is_err());
        assert!(!compatible(&parse_info(r#"{"protocol":2}"#).unwrap()));
    }

    #[test]
    fn parses_tasks_leniently() {
        let body = r#"{"tasks":[
            {"id":7,"title":"Write report","due":"2026-12-17","estimate_minutes":50,"tags":["work",{"name":"urgent"}],"future":true},
            {"id":"b","title":"Done one","done":true},
            {"id":"c","title":"  "},
            {"title":"No id"}
        ]}"#;
        let tasks = parse_tasks(body).unwrap();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].id, "7");
        assert_eq!(tasks[0].estimate_minutes, Some(50));
        assert_eq!(tasks[0].tags, ["work", "urgent"]);
        assert!(tasks[1].done);
        assert_eq!(parse_tasks(r#"[{"id":"a","title":"t"}]"#).unwrap().len(), 1);
        assert!(parse_tasks("{}").is_err());
    }

    #[test]
    fn parses_tags_and_timer_ids() {
        let tags = parse_tags(r##"[{"id":1,"name":"work","color":"#ff0000"},{"id":2}]"##).unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].color.as_deref(), Some("#ff0000"));
        assert_eq!(parse_timer_id(r#"{"id":42}"#).unwrap(), "42");
        assert!(parse_timer_id("{}").is_err());
    }

    #[test]
    fn builds_queries_and_bodies() {
        assert_eq!(tasks_query(None, None), "tasks?status=open");
        assert_eq!(
            tasks_query(Some("deep work"), Some("2026-12-20")),
            "tasks?status=open&tag=deep%20work&due_before=2026-12-20"
        );
        let start: Value =
            serde_json::from_str(&timer_start_body(Some("7"), TimerKind::Focus, "t", 1500))
                .unwrap();
        assert_eq!(start["task_id"], "7");
        assert_eq!(start["kind"], "focus");
        assert_eq!(start["planned_secs"], 1500);
        let none: Value =
            serde_json::from_str(&timer_start_body(None, TimerKind::Break, "t", 300)).unwrap();
        assert!(none["task_id"].is_null());
        let end: Value = serde_json::from_str(&timer_end_body("t", false)).unwrap();
        assert_eq!(end["completed"], false);
    }

    #[test]
    fn reads_and_writes_the_timer_state() {
        assert_eq!(
            parse_timer_state(r#"{"id":"e","state":"paused"}"#).unwrap(),
            Some(TimerState::Paused)
        );
        assert_eq!(parse_timer_state(r#"{"state":"sleeping"}"#).unwrap(), None);
        assert_eq!(parse_timer_state("{}").unwrap(), None);
        assert!(parse_timer_state("nonsense").is_err());
        let body: Value =
            serde_json::from_str(&timer_state_body(TimerState::Running, "t")).unwrap();
        assert_eq!(
            (body["state"].as_str(), body["updated_at"].as_str()),
            (Some("running"), Some("t"))
        );
        let start: Value =
            serde_json::from_str(&timer_start_body(None, TimerKind::Focus, "t", 60)).unwrap();
        assert_eq!(start["state"], "running");
        let end: Value = serde_json::from_str(&timer_end_body("t", true)).unwrap();
        assert_eq!(end["state"], "stopped");
    }

    #[test]
    fn formats_utc_times() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(1_781_654_400), "2026-06-17T00:00:00Z");
        assert_eq!(rfc3339_utc(951_782_400 + 86_399), "2000-02-29T23:59:59Z");
    }
}
