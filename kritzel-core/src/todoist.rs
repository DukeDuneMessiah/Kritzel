//! Todoist adapter without network: addresses and the mapping of Todoist's REST API v1 onto the types of the Kritzel
//! Tasks Protocol ([`crate::task_protocol`]), as pure functions like [`crate::nextcloud`]. The host makes the HTTP calls
//! (`tasks_host.rs`).
//!
//! - Sign-in: the personal API token of the user (Todoist › Settings › Integrations › Developer), sent as
//!   `Authorization: Bearer <token>`. The token stays on the device.
//! - Tasks: `GET /api/v1/tasks/filter?query=…` (paginated with `next_cursor`), by default what can be worked on now:
//!   today, overdue and without a date.
//! - Tags: Todoist's personal labels, `GET /api/v1/labels`.
//! - Ticking off: `POST /api/v1/tasks/{id}/close` (answer 204; a recurring task moves to its next date).
//! - Todoist has no timer entries: the focus timer then runs without reporting.
//! - Parsing is lenient (unknown fields ignored, ids as strings or numbers), like the protocol itself.

use crate::task_protocol::{self as tp, Info, Tag, Task};
use serde_json::Value;

/// Base address of the REST API.
pub const BASE: &str = "https://api.todoist.com/api/v1";
/// Filter of the task list: what can be worked on now.
pub const DEFAULT_FILTER: &str = "today | overdue | no date";
/// Page size asked for (Todoist's maximum is 200).
pub const PAGE_SIZE: u32 = 200;
/// At most this many pages are read, so a huge account cannot keep the worker busy.
pub const MAX_PAGES: usize = 5;

/// What this adapter can do, in the words of the protocol: tasks, tags and ticking off, but no timer entries.
pub fn info() -> Info {
    Info {
        name: "Todoist".to_owned(),
        protocol: tp::PROTOCOL,
        capabilities: [tp::cap::TASKS, tp::cap::TAGS, tp::cap::WRITE]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    }
}

/// Full address of an API path (`tasks/filter?…`).
pub fn url(path: &str) -> String {
    format!("{BASE}/{}", path.trim_start_matches('/'))
}

fn with_cursor(mut path: String, cursor: Option<&str>) -> String {
    if let Some(cursor) = cursor {
        path.push_str("&cursor=");
        path.push_str(&tp::percent_encode_segment(cursor));
    }
    path
}

/// Path of one page of the task list.
pub fn tasks_path(filter: &str, cursor: Option<&str>) -> String {
    with_cursor(
        format!(
            "tasks/filter?query={}&limit={PAGE_SIZE}",
            tp::percent_encode_segment(filter)
        ),
        cursor,
    )
}

/// Path of one page of the personal labels.
pub fn labels_path(cursor: Option<&str>) -> String {
    with_cursor(format!("labels?limit={PAGE_SIZE}"), cursor)
}

/// Path that ticks a task off.
pub fn close_path(task_id: &str) -> String {
    format!("tasks/{}/close", tp::percent_encode_segment(task_id))
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn page(value: &Value) -> Result<(&Vec<Value>, Option<String>), String> {
    let results = value
        .get("results")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .ok_or("Antwort ohne Liste „results“")?;
    let next = value["next_cursor"]
        .as_str()
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    Ok((results, next))
}

fn parse_task(v: &Value) -> Option<Task> {
    let id = text(&v["id"])?;
    let title = v["content"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    // `due.date` is `YYYY-MM-DD` or a date-time; shown as it comes.
    let due = v["due"]["date"]
        .as_str()
        .or_else(|| v["due"]["datetime"].as_str())
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    // Only minutes are a working time; a duration in days says nothing about a focus phase.
    let estimate_minutes = (v["duration"]["unit"].as_str() == Some("minute"))
        .then(|| v["duration"]["amount"].as_u64())
        .flatten()
        .and_then(|m| u32::try_from(m).ok())
        .filter(|m| *m > 0);
    Some(Task {
        id,
        title: title.to_owned(),
        due,
        estimate_minutes,
        tags: v["labels"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| l.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        done: v["checked"].as_bool().unwrap_or(false),
    })
}

/// One page of tasks and the cursor of the next page, if there is one.
pub fn parse_tasks_page(body: &str) -> Result<(Vec<Task>, Option<String>), String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let (results, next) = page(&v)?;
    Ok((results.iter().filter_map(parse_task).collect(), next))
}

/// One page of personal labels and the cursor of the next page. Todoist colors are names, not `#rrggbb`: dropped.
pub fn parse_labels_page(body: &str) -> Result<(Vec<Tag>, Option<String>), String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let (results, next) = page(&v)?;
    let tags = results
        .iter()
        .filter_map(|l| {
            Some(Tag {
                id: text(&l["id"])?,
                name: l["name"].as_str()?.to_owned(),
                color: None,
            })
        })
        .collect();
    Ok((tags, next))
}

/// Sorts what Todoist sends by due date (undated last), so the nearest task is the first one in the menu.
pub fn sort_by_due(tasks: &mut [Task]) {
    tasks.sort_by(|a, b| (a.due.is_none(), &a.due).cmp(&(b.due.is_none(), &b.due)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_paths() {
        assert_eq!(url("/labels"), "https://api.todoist.com/api/v1/labels");
        assert_eq!(
            tasks_path(DEFAULT_FILTER, None),
            "tasks/filter?query=today%20%7C%20overdue%20%7C%20no%20date&limit=200"
        );
        assert!(tasks_path("p", Some("a b")).ends_with("&cursor=a%20b"));
        assert_eq!(labels_path(None), "labels?limit=200");
        assert_eq!(close_path("12/3"), "tasks/12%2F3/close");
    }

    #[test]
    fn announces_what_it_can() {
        let info = info();
        assert!(tp::compatible(&info));
        assert!(info.has(tp::cap::TASKS) && info.has(tp::cap::TAGS) && info.has(tp::cap::WRITE));
        assert!(!info.has(tp::cap::TIMERS));
    }

    #[test]
    fn maps_tasks_and_the_next_cursor() {
        let body = r#"{"results":[
            {"id":"8","content":"Write report","labels":["work","deep"],
             "due":{"date":"2026-12-17","is_recurring":false,"string":"Dec 17"},
             "duration":{"amount":50,"unit":"minute"},"checked":false,"project_id":"p"},
            {"id":9,"content":"Plan trip","labels":[],"due":null,"duration":{"amount":2,"unit":"day"}},
            {"id":"10","content":"  "},
            {"content":"No id"}
        ],"next_cursor":"abc"}"#;
        let (tasks, next) = parse_tasks_page(body).unwrap();
        assert_eq!(next.as_deref(), Some("abc"));
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].title, "Write report");
        assert_eq!(tasks[0].due.as_deref(), Some("2026-12-17"));
        assert_eq!(tasks[0].estimate_minutes, Some(50));
        assert_eq!(tasks[0].tags, ["work", "deep"]);
        assert_eq!(tasks[1].id, "9");
        assert_eq!(
            tasks[1].estimate_minutes, None,
            "a duration in days is no focus length"
        );
        assert_eq!(tasks[1].due, None);
        let (_, last) = parse_tasks_page(r#"{"results":[],"next_cursor":null}"#).unwrap();
        assert_eq!(last, None);
        assert!(parse_tasks_page(r#"{"error":"x"}"#).is_err());
    }

    #[test]
    fn maps_labels() {
        let (tags, next) = parse_labels_page(
            r#"{"results":[{"id":"1","name":"work","color":"berry_red","order_key":"a","is_favorite":false},{"id":"2"}],"next_cursor":""}"#,
        )
        .unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(
            (tags[0].name.as_str(), tags[0].color.as_deref()),
            ("work", None)
        );
        assert_eq!(next, None);
    }

    #[test]
    fn sorts_by_due_with_undated_last() {
        let task = |id: &str, due: Option<&str>| Task {
            id: id.to_owned(),
            title: id.to_owned(),
            due: due.map(str::to_owned),
            ..Task::default()
        };
        let mut tasks = vec![
            task("a", None),
            task("b", Some("2026-12-20")),
            task("c", Some("2026-12-17")),
        ];
        sort_by_due(&mut tasks);
        let ids: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["c", "b", "a"]);
    }
}
