//! Host part of the Kritzel Tasks Protocol (`docs/TASK_PROTOCOL.md`): the connection to the user's to-do app and the
//! blocking HTTP calls. Types, addresses and parsing live in the core (`kritzel_core::task_protocol`). Every call runs
//! in a background thread, never in a frame; the UI only reads the last result from [`snapshot`].
//!
//! Timer reports (phase start and end) go through one worker thread, so "end" never overtakes "start". In the
//! browser there is no direct network access: nothing is configured there and every call is skipped.

use kritzel_core::focus_cycle::Config as CycleConfig;
use kritzel_core::task_protocol::{self as tp, Info, Tag, Task, TimerKind};
use std::sync::{Mutex, OnceLock};

/// Which to-do service the timer talks to.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The user's own app, speaking the Kritzel Tasks Protocol (`docs/TASK_PROTOCOL.md`).
    #[default]
    Kritzel,
    /// Todoist's REST API v1 with the personal API token (`kritzel_core::todoist`).
    Todoist,
}

impl Backend {
    fn as_str(self) -> &'static str {
        match self {
            Self::Kritzel => "kritzel",
            Self::Todoist => "todoist",
        }
    }

    fn parse(text: &str) -> Self {
        if text == "todoist" {
            Self::Todoist
        } else {
            Self::Kritzel
        }
    }
}

/// The to-do service, its server address (own app only; empty for Todoist) and the token.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Connection {
    pub backend: Backend,
    pub server: String,
    pub token: String,
}

impl Connection {
    /// Full address of an API path. Todoist has a fixed base; a `server` set for it (tests only) replaces it.
    fn url(&self, path: &str) -> String {
        match self.backend {
            Backend::Kritzel => tp::endpoint(&self.server, path),
            Backend::Todoist if self.server.is_empty() => kritzel_core::todoist::url(path),
            Backend::Todoist => format!("{}/{}", self.server, path.trim_start_matches('/')),
        }
    }
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("backend", &self.backend)
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

/// What the UI shows: the last answers of the to-do app.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub connection: Connection,
    pub info: Option<Info>,
    pub tasks: Vec<Task>,
    pub tags: Vec<Tag>,
    /// Last problem or note for the user (German UI text); empty when all is well.
    pub status: String,
    pub loading: bool,
}

impl Snapshot {
    pub fn configured(&self) -> bool {
        match self.connection.backend {
            Backend::Kritzel => tp::valid_server(&self.connection.server),
            Backend::Todoist => !self.connection.token.is_empty(),
        }
    }

    pub fn can(&self, capability: &str) -> bool {
        self.info.as_ref().is_some_and(|i| i.has(capability))
    }
}

fn state() -> &'static Mutex<Snapshot> {
    static STATE: OnceLock<Mutex<Snapshot>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(Snapshot {
            connection: load_connection().unwrap_or_default(),
            ..Snapshot::default()
        })
    })
}

fn with<R>(f: impl FnOnce(&mut Snapshot) -> R) -> R {
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Copy of the current state; cheap, safe to call in a frame.
pub fn snapshot() -> Snapshot {
    with(|s| s.clone())
}

/// `true` when a to-do app is set up (used before any work for timer reports).
pub fn configured() -> bool {
    with(|s| s.configured())
}

/// Stores the connection and forgets everything learned from the old one.
pub fn set_connection(backend: Backend, server: &str, token: &str) -> Result<(), String> {
    let server = match backend {
        Backend::Kritzel => server.trim().trim_end_matches('/').to_owned(),
        Backend::Todoist => String::new(),
    };
    if !server.is_empty() && !tp::valid_server(&server) {
        return Err("Die Adresse muss mit http:// oder https:// beginnen.".to_owned());
    }
    let token = token.trim().to_owned();
    if backend == Backend::Todoist && token.is_empty() {
        return Err("Todoist braucht dein persönliches API-Token.".to_owned());
    }
    let connection = Connection {
        backend,
        server,
        token,
    };
    save_connection(&connection)?;
    with(|s| {
        *s = Snapshot {
            connection,
            ..Snapshot::default()
        };
    });
    Ok(())
}

/// Asks the to-do app for its capabilities, tasks and tags in the background.
pub fn refresh() {
    let connection = with(|s| {
        if !s.configured() || s.loading {
            return None;
        }
        s.loading = true;
        s.status.clear();
        Some(s.connection.clone())
    });
    let Some(connection) = connection else {
        return;
    };
    crate::host::spawn_job(move || {
        let result = fetch_all(&connection);
        with(|s| {
            if s.connection != connection {
                return; // the user switched servers meanwhile
            }
            s.loading = false;
            match result {
                Ok((info, tasks, tags)) => {
                    s.info = Some(info);
                    s.tasks = tasks;
                    s.tags = tags;
                }
                Err(error) => s.status = error,
            }
        });
    });
}

fn fetch_all(connection: &Connection) -> Result<(Info, Vec<Task>, Vec<Tag>), String> {
    if connection.backend == Backend::Todoist {
        return fetch_todoist(connection);
    }
    let info = tp::parse_info(&call(connection, "GET", "info", None)?.1)?;
    if !tp::compatible(&info) {
        return Err(format!(
            "Die To-do-App spricht Protokoll {} (erwartet {}).",
            info.protocol,
            tp::PROTOCOL
        ));
    }
    let tasks = if info.has(tp::cap::TASKS) {
        tp::parse_tasks(&call(connection, "GET", &tp::tasks_query(None, None), None)?.1)?
    } else {
        Vec::new()
    };
    let tags = if info.has(tp::cap::TAGS) {
        tp::parse_tags(&call(connection, "GET", "tags", None)?.1)?
    } else {
        Vec::new()
    };
    Ok((info, tasks, tags))
}

/// Todoist: the open tasks (what can be worked on now, nearest due date first) and the personal labels. Reads at most
/// [`kritzel_core::todoist::MAX_PAGES`] pages of each.
fn fetch_todoist(connection: &Connection) -> Result<(Info, Vec<Task>, Vec<Tag>), String> {
    use kritzel_core::todoist as td;
    let mut tasks = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..td::MAX_PAGES {
        let path = td::tasks_path(td::DEFAULT_FILTER, cursor.as_deref());
        let (page, next) = td::parse_tasks_page(&call(connection, "GET", &path, None)?.1)?;
        tasks.extend(page.into_iter().filter(|t| !t.done));
        cursor = next;
        if cursor.is_none() {
            break;
        }
    }
    td::sort_by_due(&mut tasks);
    let mut tags = Vec::new();
    cursor = None;
    for _ in 0..td::MAX_PAGES {
        let (page, next) = td::parse_labels_page(
            &call(connection, "GET", &td::labels_path(cursor.as_deref()), None)?.1,
        )?;
        tags.extend(page);
        cursor = next;
        if cursor.is_none() {
            break;
        }
    }
    Ok((td::info(), tasks, tags))
}

/// Ticks a task off in the to-do app (the caller asked the user first). The local list updates on success.
pub fn complete(task_id: &str) {
    let (connection, writable) = with(|s| (s.connection.clone(), s.can(tp::cap::WRITE)));
    if !writable || !with(|s| s.configured()) {
        return;
    }
    let id = task_id.to_owned();
    crate::host::spawn_job(move || {
        let result = match connection.backend {
            Backend::Kritzel => {
                let path = format!("tasks/{}/complete", tp::percent_encode_segment(&id));
                call(&connection, "POST", &path, Some(String::new()))
            }
            Backend::Todoist => call(
                &connection,
                "POST",
                &kritzel_core::todoist::close_path(&id),
                Some(String::new()),
            ),
        };
        with(|s| match result {
            Ok(_) => {
                s.tasks.retain(|t| t.id != id);
                s.status.clear();
            }
            Err(error) => s.status = error,
        });
    });
}

/// Report to the to-do app, in order.
enum Report {
    Start {
        task_id: Option<String>,
        kind: TimerKind,
        planned_secs: u64,
        started_at: String,
    },
    State {
        state: tp::TimerState,
        updated_at: String,
    },
    End {
        ended_at: String,
        completed: bool,
    },
}

/// A phase starts. Does nothing without a to-do app that takes timer entries.
pub fn timer_started(task_id: Option<&str>, kind: TimerKind, planned_secs: u64) {
    if !with(|s| s.can(tp::cap::TIMERS)) {
        return;
    }
    enqueue(Report::Start {
        task_id: task_id.map(str::to_owned),
        kind,
        planned_secs,
        started_at: tp::rfc3339_utc(now_secs()),
    });
}

/// The running phase ended (`completed`) or was stopped or skipped.
pub fn timer_ended(completed: bool) {
    if !with(|s| s.can(tp::cap::TIMERS)) {
        return;
    }
    enqueue(Report::End {
        ended_at: tp::rfc3339_utc(now_secs()),
        completed,
    });
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// State of the open timer entry as the worker knows it: what the to-do app has and what Kritzel last reported.
#[cfg(not(target_arch = "wasm32"))]
struct Worker {
    open_entry: Option<String>,
    known: tp::TimerState,
}

#[cfg(not(target_arch = "wasm32"))]
impl Worker {
    fn new() -> Self {
        Self {
            open_entry: None,
            known: tp::TimerState::Stopped,
        }
    }

    fn handle(&mut self, connection: &Connection, report: Report) -> Result<(), String> {
        match report {
            Report::Start {
                task_id,
                kind,
                planned_secs,
                started_at,
            } => {
                let body =
                    tp::timer_start_body(task_id.as_deref(), kind, &started_at, planned_secs);
                let (_, text) = call(connection, "POST", "timers", Some(body))?;
                self.open_entry = Some(tp::parse_timer_id(&text)?);
                self.known = tp::TimerState::Running;
                Ok(())
            }
            Report::State { state, updated_at } => {
                let Some(id) = &self.open_entry else {
                    return Ok(());
                };
                self.known = state;
                let path = format!("timers/{}", tp::percent_encode_segment(id));
                call(
                    connection,
                    "PATCH",
                    &path,
                    Some(tp::timer_state_body(state, &updated_at)),
                )
                .map(|_| ())
            }
            Report::End {
                ended_at,
                completed,
            } => {
                self.known = tp::TimerState::Stopped;
                let Some(id) = self.open_entry.take() else {
                    return Ok(());
                };
                let path = format!("timers/{}", tp::percent_encode_segment(&id));
                let body = tp::timer_end_body(&ended_at, completed);
                call(connection, "PATCH", &path, Some(body)).map(|_| ())
            }
        }
    }

    /// Asks the to-do app for the state of the open entry; `Some` when it differs from what Kritzel knows (the user
    /// paused, resumed or stopped the timer over there).
    fn poll(&mut self, connection: &Connection) -> Result<Option<tp::TimerState>, String> {
        let Some(id) = &self.open_entry else {
            return Ok(None);
        };
        let path = format!("timers/{}", tp::percent_encode_segment(id));
        let (_, text) = call(connection, "GET", &path, None)?;
        Ok(tp::parse_timer_state(&text)?
            .filter(|state| *state != self.known)
            .inspect(|state| self.known = *state))
    }
}

/// Command from the to-do app waiting for the UI (`take_remote_state`).
fn remote_cell() -> &'static Mutex<Option<tp::TimerState>> {
    static CELL: OnceLock<Mutex<Option<tp::TimerState>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

fn repaint_cell() -> &'static OnceLock<eframe::egui::Context> {
    static CELL: OnceLock<eframe::egui::Context> = OnceLock::new();
    &CELL
}

/// Lets the worker wake the UI when the to-do app changed the timer (a paused timer requests no repaints itself).
pub fn set_repaint(ctx: &eframe::egui::Context) {
    let _ = repaint_cell().set(ctx.clone());
}

/// The state the user set in the to-do app since the last call (pause, resume, stop), once.
pub fn take_remote_state() -> Option<tp::TimerState> {
    remote_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

#[cfg(not(target_arch = "wasm32"))]
fn publish_remote(state: tp::TimerState) {
    *remote_cell().lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    if let Some(ctx) = repaint_cell().get() {
        ctx.request_repaint();
    }
}

/// The user paused or resumed in Kritzel: tell the to-do app (only when it offers `timer_control`).
pub fn timer_state_changed(running: bool) {
    if !with(|s| s.can(tp::cap::TIMER_CONTROL)) {
        return;
    }
    enqueue(Report::State {
        state: if running {
            tp::TimerState::Running
        } else {
            tp::TimerState::Paused
        },
        updated_at: tp::rfc3339_utc(now_secs()),
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn enqueue(report: Report) {
    use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
    use std::time::Duration;
    static QUEUE: OnceLock<Sender<Report>> = OnceLock::new();
    let tx = QUEUE.get_or_init(|| {
        let (tx, rx) = channel::<Report>();
        std::thread::spawn(move || {
            let mut worker = Worker::new();
            loop {
                // Reports first; when nothing came for a while, ask the to-do app whether it changed the timer.
                let report = match rx.recv_timeout(Duration::from_secs(tp::STATE_POLL_SECS)) {
                    Ok(report) => Some(report),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                let connection = with(|s| s.connection.clone());
                let result = match report {
                    Some(report) => worker.handle(&connection, report),
                    None if worker.open_entry.is_some()
                        && with(|s| s.can(tp::cap::TIMER_CONTROL)) =>
                    {
                        worker.poll(&connection).map(|changed| {
                            if let Some(state) = changed {
                                publish_remote(state);
                            }
                        })
                    }
                    None => Ok(()),
                };
                if let Err(error) = result {
                    with(|s| s.status = error);
                }
            }
        });
        tx
    });
    let _ = tx.send(report);
}

#[cfg(target_arch = "wasm32")]
fn enqueue(_report: Report) {}

/// One call: `(status, body)` for 2xx, otherwise a German error text. `body`: `None` = no body.
#[cfg(not(target_arch = "wasm32"))]
fn call(
    connection: &Connection,
    method: &str,
    path: &str,
    body: Option<String>,
) -> Result<(u16, String), String> {
    use std::time::Duration;
    use ureq::http;
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(10)))
            .user_agent("Kritzel focus timer")
            .build()
            .into()
    });
    let mut builder = http::Request::builder()
        .method(http::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?)
        .uri(connection.url(path))
        .header("Accept", "application/json");
    if !connection.token.is_empty() {
        builder = builder.header("Authorization", format!("Bearer {}", connection.token));
    }
    let mut response = match body {
        // An empty body (ticking off) is sent with `Content-Length: 0` and no content type.
        Some(text) => {
            if !text.is_empty() {
                builder = builder.header("Content-Type", "application/json");
            }
            agent.run(builder.body(text.into_bytes()).map_err(|e| e.to_string())?)
        }
        None => agent.run(builder.body(()).map_err(|e| e.to_string())?),
    }
    .map_err(|e| format!("Keine Verbindung zur To-do-App: {e}"))?;
    let code = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_string()
        .unwrap_or_default();
    if (200..300).contains(&code) {
        Ok((code, text))
    } else {
        Err(match code {
            401 | 403 => format!("Die To-do-App lehnt das Token ab (Fehler {code})."),
            _ => format!("Die To-do-App antwortet mit Fehler {code}."),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn call(_: &Connection, _: &str, _: &str, _: Option<String>) -> Result<(u16, String), String> {
    Err("Im Browser nicht verfügbar.".to_owned())
}

// ---- Files: connection (owner-only) and focus timer settings -----------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
fn side_file(name: &str) -> Option<std::path::PathBuf> {
    crate::config_path().and_then(|p| p.parent().map(|d| d.join(name)))
}

#[cfg(not(target_arch = "wasm32"))]
fn load_connection() -> Option<Connection> {
    let text = std::fs::read_to_string(side_file("tasks.json")?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(Connection {
        backend: Backend::parse(v["backend"].as_str().unwrap_or_default()),
        server: v["server"].as_str().unwrap_or_default().to_owned(),
        token: v["token"].as_str().unwrap_or_default().to_owned(),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn save_connection(connection: &Connection) -> Result<(), String> {
    let path = side_file("tasks.json").ok_or("Kein Ordner für die Einstellungen.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = serde_json::json!({
        "backend": connection.backend.as_str(),
        "server": connection.server,
        "token": connection.token,
    });
    // The token is a credential: owner-only like the cloud sign-ins.
    crate::onedrive_host::write_secret_file(&path, body.to_string().as_bytes())
}

#[cfg(target_arch = "wasm32")]
fn load_connection() -> Option<Connection> {
    None
}

#[cfg(target_arch = "wasm32")]
fn save_connection(_: &Connection) -> Result<(), String> {
    Err("Im Browser nicht verfügbar.".to_owned())
}

/// Settings of the Pomodoro cycle (`focus.json` beside the configuration). Defaults when missing or broken.
fn load_cycle_config() -> CycleConfig {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let text = side_file("focus.json").and_then(|p| std::fs::read_to_string(p).ok());
        if let Some(v) = text.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
            let d = CycleConfig::default();
            let num = |k: &str, default: u32| {
                v[k].as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(default)
            };
            return CycleConfig {
                focus_minutes: num("focusMinutes", d.focus_minutes),
                short_break_minutes: num("shortBreakMinutes", d.short_break_minutes),
                long_break_minutes: num("longBreakMinutes", d.long_break_minutes),
                rounds_until_long: num("roundsUntilLong", d.rounds_until_long),
                auto_next: v["autoNext"].as_bool().unwrap_or(d.auto_next),
            }
            .sanitized();
        }
    }
    CycleConfig::default()
}

fn save_cycle_config(config: &CycleConfig) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = side_file("focus.json") {
        let body = serde_json::json!({
            "focusMinutes": config.focus_minutes,
            "shortBreakMinutes": config.short_break_minutes,
            "longBreakMinutes": config.long_break_minutes,
            "roundsUntilLong": config.rounds_until_long,
            "autoNext": config.auto_next,
        });
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, body.to_string());
    }
    #[cfg(target_arch = "wasm32")]
    let _ = config;
}

/// Settings of the Pomodoro cycle, read from the file once and kept (cheap, safe to call in a frame).
pub fn cycle_config() -> CycleConfig {
    *cycle_cell().lock().unwrap_or_else(|e| e.into_inner())
}

/// Stores new settings of the cycle (applies to the next phase that starts).
pub fn set_cycle_config(config: CycleConfig) {
    let config = config.sanitized();
    *cycle_cell().lock().unwrap_or_else(|e| e.into_inner()) = config;
    save_cycle_config(&config);
}

fn cycle_cell() -> &'static Mutex<CycleConfig> {
    static CELL: OnceLock<Mutex<CycleConfig>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(load_cycle_config()))
}

/// [`refresh`] at most every 30 seconds, called while the task menu is open.
pub fn refresh_if_stale() {
    use std::time::{Duration, Instant};
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let mut last = LAST
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) || !configured() {
        return;
    }
    *last = Some(Instant::now());
    drop(last);
    refresh();
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Tiny to-do app: answers `requests` calls in order, records "METHOD path auth" and the body of each.
    fn serve(requests: usize) -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buffer = [0u8; 4096];
                let (head, body) = loop {
                    let n = stream.read(&mut buffer).unwrap();
                    raw.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&raw).into_owned();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0usize);
                        if body.len() >= length || n == 0 {
                            break (head.to_owned(), body.to_owned());
                        }
                    }
                };
                let first = head.lines().next().unwrap_or_default().to_owned();
                let auth = head
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                    .unwrap_or("none")
                    .to_owned();
                let reply = if first.contains("/info") {
                    r#"{"name":"Test","protocol":1,"capabilities":["tasks","tags","timers","write"]}"#
                } else if first.contains("/tasks?") {
                    r#"[{"id":1,"title":"Write","estimate_minutes":30,"tags":["a"]}]"#
                } else if first.contains("/tags") {
                    r#"[{"id":"t","name":"a"}]"#
                } else if first.starts_with("POST") && first.contains("/timers") {
                    r#"{"id":"e1"}"#
                } else {
                    "{}"
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
                seen.push((format!("{first} | {auth}"), body));
            }
            seen
        });
        (address, handle)
    }

    #[test]
    fn talks_the_protocol_with_a_to_do_app() {
        let (server, handle) = serve(6);
        let connection = Connection {
            server,
            token: "secret".to_owned(),
            ..Connection::default()
        };
        let (info, tasks, tags) = fetch_all(&connection).unwrap();
        assert!(info.has(tp::cap::TIMERS));
        assert_eq!(tasks[0].title, "Write");
        assert_eq!(tasks[0].estimate_minutes, Some(30));
        assert_eq!(tags[0].name, "a");
        let body = tp::timer_start_body(Some("1"), TimerKind::Focus, "2026-12-17T09:00:00Z", 1500);
        let (_, text) = call(&connection, "POST", "timers", Some(body)).unwrap();
        assert_eq!(tp::parse_timer_id(&text).unwrap(), "e1");
        call(
            &connection,
            "PATCH",
            "timers/e1",
            Some(tp::timer_end_body("2026-12-17T09:25:00Z", true)),
        )
        .unwrap();
        call(&connection, "POST", "tasks/1/complete", Some(String::new())).unwrap();
        let seen = handle.join().unwrap();
        assert!(seen[0].0.starts_with("GET /kritzel/v1/info"));
        assert!(
            seen.iter()
                .all(|(line, _)| line.ends_with("authorization: Bearer secret")
                    || line.ends_with("Authorization: Bearer secret"))
        );
        assert!(seen[3].0.starts_with("POST /kritzel/v1/timers"));
        assert!(seen[3].1.contains(r#""kind":"focus""#));
        assert!(seen[4].0.starts_with("PATCH /kritzel/v1/timers/e1"));
        assert!(seen[4].1.contains(r#""completed":true"#));
        assert!(seen[5].0.starts_with("POST /kritzel/v1/tasks/1/complete"));
    }

    /// Answers one request per canned reply, in order; returns the request lines it saw.
    fn serve_script(replies: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut lines = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    raw.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&raw);
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0usize);
                        if body.len() >= length || n == 0 {
                            lines.push(format!(
                                "{} {}",
                                head.lines().next().unwrap_or_default(),
                                body
                            ));
                            break;
                        }
                    }
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
            lines
        });
        (address, handle)
    }

    #[test]
    fn follows_pause_and_resume_set_in_the_to_do_app_without_echo() {
        let (server, handle) = serve_script(vec![
            r#"{"id":"e1"}"#,                   // POST /timers
            r#"{"id":"e1","state":"running"}"#, // poll: nothing changed
            r#"{"id":"e1","state":"paused"}"#,  // poll: paused in the to-do app
            r#"{"id":"e1","state":"paused"}"#,  // poll: still paused, no new command
            "{}",                               // PATCH: Kritzel resumed locally
            r#"{"id":"e1","state":"running"}"#, // poll: equals what Kritzel reported, no command
            "{}",                               // PATCH: end
        ]);
        let connection = Connection {
            server,
            token: String::new(),
            ..Connection::default()
        };
        let mut worker = Worker::new();
        let start = Report::Start {
            task_id: None,
            kind: TimerKind::Focus,
            planned_secs: 1500,
            started_at: "t0".to_owned(),
        };
        worker.handle(&connection, start).unwrap();
        assert_eq!(worker.poll(&connection).unwrap(), None);
        assert_eq!(
            worker.poll(&connection).unwrap(),
            Some(tp::TimerState::Paused)
        );
        assert_eq!(worker.poll(&connection).unwrap(), None);
        let resume = Report::State {
            state: tp::TimerState::Running,
            updated_at: "t1".to_owned(),
        };
        worker.handle(&connection, resume).unwrap();
        assert_eq!(worker.poll(&connection).unwrap(), None);
        let end = Report::End {
            ended_at: "t2".to_owned(),
            completed: true,
        };
        worker.handle(&connection, end).unwrap();
        assert_eq!(
            worker.poll(&connection).unwrap(),
            None,
            "no entry, nothing to ask"
        );
        let lines = handle.join().unwrap();
        assert!(lines[0].starts_with("POST /kritzel/v1/timers"));
        assert!(lines[1].starts_with("GET /kritzel/v1/timers/e1"));
        assert!(
            lines[4].starts_with("PATCH /kritzel/v1/timers/e1")
                && lines[4].contains(r#""state":"running""#)
        );
        assert!(lines[6].contains(r#""state":"stopped""#));
    }

    #[test]
    fn reads_todoist_pages_sorts_by_due_and_ticks_off() {
        let (server, handle) = serve_script(vec![
            r#"{"results":[{"id":"2","content":"Later","due":{"date":"2026-12-20"},"labels":["a"]},{"id":"3","content":"Undated"}],"next_cursor":"c2"}"#,
            r#"{"results":[{"id":"1","content":"Soon","due":{"date":"2026-12-17"},"duration":{"amount":25,"unit":"minute"}},{"id":"4","content":"Done","checked":true}],"next_cursor":null}"#,
            r#"{"results":[{"id":"l1","name":"a","color":"berry_red"}],"next_cursor":null}"#,
            "",
        ]);
        let connection = Connection {
            backend: Backend::Todoist,
            server,
            token: "tok".to_owned(),
        };
        let (info, tasks, tags) = fetch_todoist(&connection).unwrap();
        assert!(info.has(tp::cap::WRITE) && !info.has(tp::cap::TIMERS));
        let titles: Vec<&str> = tasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Soon", "Later", "Undated"],
            "sorted by due date, done tasks dropped"
        );
        assert_eq!(tasks[0].estimate_minutes, Some(25));
        assert_eq!(tags[0].name, "a");
        call(
            &connection,
            "POST",
            &kritzel_core::todoist::close_path("1"),
            Some(String::new()),
        )
        .unwrap();
        let lines = handle.join().unwrap();
        assert!(lines[0].starts_with(
            "GET /tasks/filter?query=today%20%7C%20overdue%20%7C%20no%20date&limit=200 "
        ));
        assert!(lines[1].contains("&cursor=c2"), "{}", lines[1]);
        assert!(lines[2].starts_with("GET /labels?limit=200 "));
        assert!(lines[3].starts_with("POST /tasks/1/close "));
    }

    #[test]
    fn a_connection_is_configured_by_its_service() {
        let mut snap = Snapshot::default();
        assert!(!snap.configured());
        snap.connection.backend = Backend::Todoist;
        assert!(!snap.configured(), "Todoist needs a token");
        snap.connection.token = "t".to_owned();
        assert!(snap.configured());
        snap.connection = Connection {
            server: "http://localhost:8080".to_owned(),
            ..Connection::default()
        };
        assert!(snap.configured());
        assert!(set_connection(Backend::Todoist, "", "  ").is_err());
        assert!(set_connection(Backend::Kritzel, "ftp://x", "").is_err());
    }
    #[test]
    fn reports_a_refusing_server_in_german() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        });
        let error = call(
            &Connection {
                server,
                token: String::new(),
                ..Connection::default()
            },
            "GET",
            "info",
            None,
        )
        .unwrap_err();
        handle.join().unwrap();
        assert!(error.contains("401"), "{error}");
    }
}
