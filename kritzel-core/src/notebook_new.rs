//! New notebooks and task stacks like the legacy Android `DocStore.createNotebook/createQuickNote/
//! createSolutionNotebook/createCorrected` and the stacking in `LibraryScreen`.
//!
//! IDs and timestamps come from the host so the rules stay testable without randomness and a clock.

use crate::archive::KritzelFile;
use crate::model::{DocMeta, Extra, PageRef};
use std::collections::HashSet;

pub const A4_WIDTH: f64 = 595.0;
pub const A4_HEIGHT: f64 = 842.0;

/// What a new notebook looks like.
#[derive(Clone, Debug)]
pub struct NewNotebook<'a> {
    pub title: &'a str,
    pub folder: &'a str,
    /// Papiervorlage (`page_template::known`).
    pub template: &'a str,
    pub page_count: usize,
    /// Line spacing in points (0 for blank paper).
    pub spacing: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for NewNotebook<'_> {
    fn default() -> Self {
        NewNotebook {
            title: "Neues Heft",
            folder: "",
            template: "BLANK",
            page_count: 1,
            spacing: 0.0,
            width: A4_WIDTH,
            height: A4_HEIGHT,
        }
    }
}

/// New notebook from paper pages. Pages are called `<id>-p1`, `<id>-p2` …
pub fn create(spec: &NewNotebook, id: &str, now: i64) -> Result<KritzelFile, String> {
    if !crate::model::valid_archive_id(id) {
        return Err("Ungültige Heftkennung.".into());
    }
    if !crate::page_template::known(spec.template) {
        return Err(format!("Unbekannte Papiervorlage „{}“.", spec.template));
    }
    if spec.page_count == 0 || spec.page_count > 1000 {
        return Err("Ein Heft braucht zwischen 1 und 1000 Seiten.".into());
    }
    let valid = |v: f64| v.is_finite() && v > 0.0;
    if !valid(spec.width) || !valid(spec.height) || !spec.spacing.is_finite() || spec.spacing < 0.0
    {
        return Err("Ungültige Seitengrösse oder Zeilenabstand.".into());
    }
    let pages = (1..=spec.page_count)
        .map(|n| {
            let mut extra = Extra::default();
            if spec.spacing > 0.0 && spec.template != "BLANK" {
                extra.insert("sp".into(), spec.spacing.into());
            }
            PageRef {
                id: format!("{id}-p{n}"),
                w: spec.width,
                h: spec.height,
                tpl: spec.template.into(),
                endless: None,
                extra,
            }
        })
        .collect();
    Ok(KritzelFile::new(DocMeta {
        id: id.into(),
        title: spec.title.into(),
        folder: crate::library::normalize_folder(spec.folder),
        created: now,
        modified: now,
        sources: vec![],
        pages,
        extra: Default::default(),
    }))
}

/// Quick note: one sheet; `quick` records the creation time so it stays recognizable even after the folder is
/// renamed. `stamp` is the time shown in the title (e.g. `09.11. 14:30`).
pub fn quick_note(
    spec: &NewNotebook,
    stamp: &str,
    id: &str,
    now: i64,
) -> Result<KritzelFile, String> {
    let title = format!("Schnelle Notiz {stamp}");
    let mut file = create(
        &NewNotebook {
            title: &title,
            page_count: 1,
            ..spec.clone()
        },
        id,
        now,
    )?;
    file.meta.extra.insert("quick".into(), now.into());
    Ok(file)
}

/// Empty solution notebook for a task: title "<Aufgabe> – gelöst" (<task> – solved), folder and page format of the
/// task; `task` points to the task.
pub fn solution_notebook(
    task: &DocMeta,
    template: &str,
    spacing: f64,
    id: &str,
    now: i64,
) -> Result<KritzelFile, String> {
    let first = task.pages.first();
    let title = format!("{} – gelöst", task.title);
    let mut file = create(
        &NewNotebook {
            title: &title,
            folder: &task.folder,
            template,
            page_count: 1,
            spacing,
            width: first.map_or(A4_WIDTH, |p| p.w),
            height: first.map_or(A4_HEIGHT, |p| p.h),
        },
        id,
        now,
    )?;
    file.meta
        .extra
        .insert("task".into(), task.id.clone().into());
    Ok(file)
}

/// Corrected copy of a solved notebook ("<Titel> – korrigiert", <title> – corrected), linked to the same task. The
/// solution stays unchanged. All pages, images and PDF sources come along (like `merge` with one notebook).
pub fn corrected(solved: &KritzelFile, id: &str, now: i64) -> Result<KritzelFile, String> {
    let title = solved.meta.title.as_str();
    let base = title
        .strip_suffix(" – gelöst")
        .or_else(|| title.strip_suffix(" – Lösungen"))
        .unwrap_or(title);
    let mut copy =
        crate::notebook_copy::merge(&[solved], id, &format!("{base} – korrigiert"), now)?;
    copy.meta.folder = solved.meta.folder.clone();
    if let Some(task) = solved
        .meta
        .extra
        .get("task")
        .filter(|t| t.as_str().is_some_and(|t| !t.is_empty()))
    {
        copy.meta.extra.insert("task".into(), task.clone());
    }
    Ok(copy)
}

/// Role of a notebook in the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Task,
    Solved,
    Corrected,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Task => "Aufgaben",
            Role::Solved => "Gelöst",
            Role::Corrected => "Korrigiert",
        }
    }
}

fn task_of(m: &DocMeta) -> &str {
    m.extra.get("task").and_then(|v| v.as_str()).unwrap_or("")
}

pub fn role(m: &DocMeta) -> Role {
    if task_of(m).is_empty() {
        Role::Task
    } else if m.title.ends_with("korrigiert") {
        Role::Corrected
    } else {
        Role::Solved
    }
}

/// Library stacks: a task and its solution notebooks lie together, otherwise a notebook stands alone.
/// `notebook_front`: solution notebooks first (setting `stackNotebookFront`), otherwise the task in front.
/// Result: indices into `docs`, in order of first occurrence.
pub fn stacks(docs: &[&DocMeta], notebook_front: bool) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut done: HashSet<usize> = HashSet::new();
    for (i, d) in docs.iter().enumerate() {
        if done.contains(&i) {
            continue;
        }
        let task_id = match task_of(d) {
            t if !t.is_empty() && docs.iter().any(|o| o.id == t) => t,
            _ => d.id.as_str(),
        };
        let task = docs.iter().position(|o| o.id == task_id);
        let sols: Vec<usize> = docs
            .iter()
            .enumerate()
            .filter(|(_, o)| task_of(o) == task_id)
            .map(|(k, _)| k)
            .collect();
        match task {
            Some(t) if !sols.is_empty() => {
                let members = if notebook_front {
                    sols.iter().copied().chain([t]).collect()
                } else {
                    [t].into_iter()
                        .chain(sols.iter().copied())
                        .collect::<Vec<_>>()
                };
                done.extend(members.iter().copied());
                out.push(members);
            }
            _ => {
                done.insert(i);
                out.push(vec![i]);
            }
        }
    }
    out
}

/// Label of a card in the stack: "Gelöst 2" (solved 2) if there are several of the same role (by creation),
/// otherwise only the role.
pub fn caption(members: &[&DocMeta], index: usize) -> String {
    let r = role(members[index]);
    let mut same: Vec<&&DocMeta> = members.iter().filter(|m| role(m) == r).collect();
    same.sort_by_key(|m| m.created);
    if same.len() > 1 {
        let n = same
            .iter()
            .position(|m| m.id == members[index].id)
            .unwrap_or(0)
            + 1;
        format!("{} {n}", r.label())
    } else {
        r.label().to_string()
    }
}

/// Number of a solved notebook, but only if there are several solved ones for the same task (otherwise 0).
pub fn solved_no(docs: &[&DocMeta], doc: &DocMeta) -> usize {
    if task_of(doc).is_empty() || doc.title.ends_with("korrigiert") {
        return 0;
    }
    let mut same: Vec<&&DocMeta> = docs
        .iter()
        .filter(|o| task_of(o) == task_of(doc) && !o.title.ends_with("korrigiert"))
        .collect();
    same.sort_by_key(|o| o.created);
    if same.len() >= 2 {
        same.iter()
            .position(|o| o.id == doc.id)
            .map_or(0, |p| p + 1)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(id: &str, title: &str, task: &str, created: i64) -> DocMeta {
        let mut v = serde_json::json!({"id": id, "title": title, "folder": "Mathe", "created": created, "pages": []});
        if !task.is_empty() {
            v["task"] = task.into();
        }
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn new_notebooks_have_numbered_pages_and_checked_input() {
        let f = create(
            &NewNotebook {
                title: "Mathe",
                folder: " Schule/ ",
                template: "GRID",
                page_count: 3,
                spacing: 14.0,
                ..Default::default()
            },
            "abc",
            5,
        )
        .unwrap();
        let ids: Vec<&str> = f.meta.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["abc-p1", "abc-p2", "abc-p3"]);
        assert_eq!(
            (f.meta.pages[0].w, f.meta.pages[0].tpl.as_str()),
            (595.0, "GRID")
        );
        assert_eq!(f.meta.pages[0].extra["sp"], 14.0);
        assert_eq!((f.meta.created, f.meta.modified), (5, 5));
        assert_eq!(f.pages.len(), 3);
        assert!(KritzelFile::read(&f.write().unwrap()).is_ok());
        let blank = create(
            &NewNotebook {
                spacing: 9.0,
                ..Default::default()
            },
            "x",
            1,
        )
        .unwrap();
        assert!(!blank.meta.pages[0].extra.contains_key("sp"));
        for bad in [
            NewNotebook {
                template: "XX",
                ..Default::default()
            },
            NewNotebook {
                page_count: 0,
                ..Default::default()
            },
            NewNotebook {
                width: 0.0,
                ..Default::default()
            },
            NewNotebook {
                spacing: -1.0,
                ..Default::default()
            },
        ] {
            assert!(create(&bad, "x", 1).is_err());
        }
        assert!(create(&NewNotebook::default(), "a/b", 1).is_err());
    }

    #[test]
    fn quick_notes_carry_their_creation_time() {
        let q = quick_note(
            &NewNotebook {
                folder: "Eingang",
                ..Default::default()
            },
            "09.11. 14:30",
            "q1",
            77,
        )
        .unwrap();
        assert_eq!(q.meta.title, "Schnelle Notiz 09.11. 14:30");
        assert_eq!(q.meta.extra["quick"], 77);
        assert_eq!(q.meta.pages.len(), 1);
    }

    #[test]
    fn solution_and_corrected_copy_link_to_the_task() {
        let mut task = meta("t", "Serie 3", "", 1);
        task.pages.push(
            serde_json::from_value(
                serde_json::json!({"id": "p", "w": 400, "h": 300, "tpl": "BLANK"}),
            )
            .unwrap(),
        );
        let sol = solution_notebook(&task, "LINED", 20.0, "s1", 9).unwrap();
        assert_eq!(sol.meta.title, "Serie 3 – gelöst");
        assert_eq!(
            (
                sol.meta.folder.as_str(),
                sol.meta.pages[0].w,
                sol.meta.pages[0].h
            ),
            ("Mathe", 400.0, 300.0)
        );
        assert_eq!(sol.meta.extra["task"], "t");
        let mut solved = sol.clone();
        solved.set_entry("future.bin", vec![1]);
        let cor = corrected(&solved, "k1", 20).unwrap();
        assert_eq!(cor.meta.title, "Serie 3 – korrigiert");
        assert_eq!(cor.meta.extra["task"], "t");
        assert_eq!(cor.meta.folder, "Mathe");
        assert_eq!(cor.meta.id, "k1");
        assert_eq!(cor.entry("future.bin"), Some(&[1u8][..]));
        assert_eq!(
            corrected(&cor, "k2", 21).unwrap().meta.title,
            "Serie 3 – korrigiert – korrigiert"
        );
    }

    #[test]
    fn stacks_group_a_task_with_its_notebooks() {
        let task = meta("t", "Serie", "", 1);
        let s1 = meta("s1", "Serie – gelöst", "t", 3);
        let s2 = meta("s2", "Serie – gelöst", "t", 2);
        let k = meta("k", "Serie – korrigiert", "t", 4);
        let lone = meta("l", "Allein", "", 5);
        let orphan = meta("o", "Waise", "weg", 6);
        let docs = [&s1, &task, &lone, &s2, &k, &orphan];
        let st = stacks(&docs, false);
        assert_eq!(st, vec![vec![1, 0, 3, 4], vec![2], vec![5]]);
        let st = stacks(&docs, true);
        assert_eq!(st[0], vec![0, 3, 4, 1]);
        assert_eq!(
            (role(&task), role(&s1), role(&k)),
            (Role::Task, Role::Solved, Role::Corrected)
        );
        let members = [&task, &s1, &s2, &k];
        assert_eq!(caption(&members, 0), "Aufgaben");
        assert_eq!(caption(&members, 1), "Gelöst 2");
        assert_eq!(caption(&members, 2), "Gelöst 1");
        assert_eq!(caption(&members, 3), "Korrigiert");
        assert_eq!(
            (
                solved_no(&docs, &s1),
                solved_no(&docs, &s2),
                solved_no(&docs, &k)
            ),
            (2, 1, 0)
        );
    }
}
