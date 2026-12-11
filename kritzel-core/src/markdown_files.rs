//! Markdown files in the library. A note is a plain `.md` file next to the notebooks; nothing is written into it. What
//! the library needs beyond that (folder, favorite, tab color, creation date) stands in `_markdown.json`, by file name.
//! A file without an entry lies at the top level, so files copied in from outside simply show up.
//! The trash stands there too and not in `_library.json`: that list is shared by ID with other devices, and a file name
//! is no ID. Another device could have a different note of the same name.

use crate::model::{DocMeta, Extra};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const INDEX: &str = "_markdown.json";
const EXTENSIONS: [&str; 2] = ["md", "markdown"];

/// Is this the name of a Markdown file? Also the ID of a note: it is its file name.
pub fn is_note(name: &str) -> bool {
    !name.starts_with(['.', '_'])
        && !name.contains(['/', '\\'])
        && name.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty() && EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e))
        })
}

/// Title of a note: its file name without the extension.
pub fn title(name: &str) -> &str {
    if is_note(name) {
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    } else {
        name
    }
}

/// File name for a note titled `title`; ` (2)`, ` (3)` … while `taken` reports the name as taken.
pub fn file_name(title: &str, taken: impl Fn(&str) -> bool) -> String {
    let title = if title.trim().is_empty() {
        "Notiz"
    } else {
        title
    };
    let base = crate::library::notebook_file_name(title, |_| false);
    let stem = base
        .trim_end_matches(".kritzel")
        .trim_start_matches(['.', '_']);
    let stem = if stem.is_empty() { "Notiz" } else { stem };
    (1..)
        .map(|n| match n {
            1 => format!("{stem}.md"),
            n => format!("{stem} ({n}).md"),
        })
        .find(|name| !taken(name))
        .unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub created: i64,
    /// In the trash since (milliseconds); 0: not in the trash.
    #[serde(skip_serializing_if = "is_zero")]
    pub trashed: i64,
    /// Favorite, tab color and whatever newer versions add, as in a notebook's header.
    #[serde(flatten)]
    pub extra: Extra,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Index {
    pub notes: BTreeMap<String, Entry>,
    /// Earlier names of renamed notes → the next name, so cards in notebooks still find their file.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub renamed: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Index {
    /// A damaged index only costs folders and colors, never a note.
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Remembers the time of a change where files have none (browser storage).
    pub fn touch(&mut self, name: &str, now: i64) {
        let entry = self.notes.entry(name.to_owned()).or_default();
        entry.extra.insert("modified".into(), now.into());
    }

    /// Header of the note `name` as the library shows notebooks. `modified`: time of the file, 0 if unknown.
    pub fn meta(&self, name: &str, modified: i64) -> DocMeta {
        let entry = self.notes.get(name).cloned().unwrap_or_default();
        let modified = if modified > 0 {
            modified
        } else {
            let touched = entry.extra.get("modified").and_then(|v| v.as_i64());
            touched.unwrap_or(entry.created)
        };
        DocMeta {
            id: name.to_owned(),
            title: title(name).to_owned(),
            folder: entry.folder,
            created: if entry.created > 0 {
                entry.created
            } else {
                modified
            },
            modified,
            sources: vec![],
            pages: vec![],
            extra: entry.extra,
        }
    }

    /// Takes over what the rules for notebooks changed in `meta` (folder, favorite, color). `true` if it changed.
    pub fn set(&mut self, meta: &DocMeta) -> bool {
        let entry = Entry {
            folder: meta.folder.clone(),
            created: meta.created,
            trashed: self.trashed(&meta.id).unwrap_or(0),
            extra: meta.extra.clone(),
        };
        if self.notes.get(&meta.id) == Some(&entry) {
            return false;
        }
        self.notes.insert(meta.id.clone(), entry);
        true
    }

    pub fn rename(&mut self, from: &str, to: &str) {
        if let Some(entry) = self.notes.remove(from) {
            self.notes.insert(to.to_owned(), entry);
        }
        self.renamed.remove(to);
        if from != to {
            self.renamed.insert(from.to_owned(), to.to_owned());
        }
    }

    /// Today's name of a note that was once called `name`.
    pub fn renamed_to(&self, name: &str) -> Option<&str> {
        let mut at = self.renamed.get(name)?;
        // No chain is longer than the list: a damaged index must not run in circles.
        for _ in 0..self.renamed.len() {
            match self.renamed.get(at) {
                Some(next) => at = next,
                None => return Some(at),
            }
        }
        None
    }

    pub fn forget(&mut self, name: &str) {
        self.notes.remove(name);
        self.renamed.remove(name);
    }

    /// Since when the note has been in the trash.
    pub fn trashed(&self, name: &str) -> Option<i64> {
        self.notes
            .get(name)
            .map(|entry| entry.trashed)
            .filter(|at| *at > 0)
    }

    pub fn set_trashed(&mut self, name: &str, on: bool, now: i64) {
        let entry = self.notes.entry(name.to_owned()).or_default();
        entry.trashed = if on { now.max(1) } else { 0 };
    }

    /// Notes whose time in the trash is over (30 days, as for notebooks).
    pub fn expired(&self, now: i64) -> Vec<String> {
        const KEEP: i64 = 30 * 24 * 60 * 60 * 1000;
        self.notes
            .iter()
            .filter(|(name, e)| is_note(name) && e.trashed > 0 && now - e.trashed >= KEEP)
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// How a file stores its text, so that saving changes only what was edited.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Encoding {
    /// Windows line ends.
    pub crlf: bool,
    /// Byte order mark at the start.
    pub bom: bool,
}

pub fn decode(bytes: &[u8]) -> Result<(String, Encoding), String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "Die Markdown-Datei ist kein gültiger UTF-8-Text.")?;
    let stripped = text.strip_prefix('\u{feff}');
    let encoding = Encoding {
        crlf: text.contains("\r\n"),
        bom: stripped.is_some(),
    };
    Ok((stripped.unwrap_or(text).replace("\r\n", "\n"), encoding))
}

pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    let mut out = String::with_capacity(text.len() + 3);
    if encoding.bom {
        out.push('\u{feff}');
    }
    if encoding.crlf {
        out.push_str(&text.replace('\n', "\r\n"));
    } else {
        out.push_str(text);
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_markdown_files_are_notes() {
        for name in ["a.md", "Über uns.MD", "x.markdown", "1.2.md"] {
            assert!(is_note(name), "{name}");
        }
        for name in [
            "a.kritzel",
            "md",
            ".md",
            "_markdown.json",
            "a.md.tmp",
            ".a.md",
            "nb17",
            "../a.md",
            "a\\b.md",
        ] {
            assert!(!is_note(name), "{name}");
        }
        assert_eq!(title("1.2.md"), "1.2");
    }

    #[test]
    fn file_names_are_clean_and_free() {
        assert_eq!(file_name("Einkauf: Mai", |_| false), "Einkauf_ Mai.md");
        assert_eq!(file_name("  ", |_| false), "Notiz.md");
        assert_eq!(
            file_name("a", |n| n == "a.md" || n == "a (2).md"),
            "a (3).md"
        );
        assert!(is_note(&file_name("_x", |_| false)), "stays visible");
        assert!(is_note(&file_name("...", |_| false)));
    }

    #[test]
    fn folder_and_marks_survive_renaming_and_unknown_fields_stay() {
        let mut index = Index::parse(r#"{"v":1,"notes":{"a.md":{"folder":"Uni","neu":true}}}"#);
        let mut meta = index.meta("a.md", 500);
        assert_eq!((meta.folder.as_str(), meta.created), ("Uni", 500));
        assert!(crate::library::set_favorite(&mut meta, true));
        assert!(index.set(&meta));
        assert!(!index.set(&meta));
        index.rename("a.md", "b.md");
        let again = Index::parse(&index.to_text().unwrap());
        assert_eq!(again, index);
        let moved = again.meta("b.md", 900);
        assert_eq!((moved.title.as_str(), moved.created), ("b", 500));
        assert_eq!(moved.extra["fav"], true);
        assert_eq!(moved.extra["neu"], true);
        assert_eq!(again.extra["v"], 1);
        assert_eq!(again.meta("neu.md", 7).folder, "");
        assert_eq!(Index::parse("kaputt"), Index::default());
    }

    #[test]
    fn the_trash_survives_other_changes_and_ends_after_thirty_days() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let mut index = Index::default();
        index.set_trashed("a.md", true, DAY);
        let mut meta = index.meta("a.md", 5);
        meta.folder = "Uni".into();
        assert!(index.set(&meta));
        assert_eq!(index.trashed("a.md"), Some(DAY));
        assert!(index.expired(30 * DAY).is_empty());
        assert_eq!(index.expired(31 * DAY), ["a.md"]);
        index.set_trashed("a.md", false, 0);
        assert_eq!(index.trashed("a.md"), None);
        assert!(index.expired(99 * DAY).is_empty());
        // Nothing outside the folder is ever named for deletion.
        index.set_trashed("../a.md", true, 1);
        assert!(index.expired(99 * DAY).is_empty());
    }

    #[test]
    fn saving_keeps_line_ends_and_byte_order_mark() {
        for bytes in ["a\r\nb\r\n", "\u{feff}a\nb", "", "ä\n"] {
            let (text, encoding) = decode(bytes.as_bytes()).unwrap();
            assert!(!text.contains(['\r', '\u{feff}']));
            assert_eq!(encode(&text, encoding), bytes.as_bytes());
        }
        assert!(decode(&[0xff, 0xfe, b'a']).is_err());
    }
}
