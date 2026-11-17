//! Local mapping of subject folders to freely named subfolders for notebooks.
use crate::model::Extra;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookLocation {
    pub id: String,
    pub name: String,
    pub parent: PathBuf,
    pub subdirectory: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Nextcloud folder mirrored by a storage location (Nextcloud storage location, `docs/NEXTCLOUD.md`): the subject
/// folder `parent` is then a local copy of this folder, and Kritzel syncs both file by file (`folder_sync`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFolder {
    /// `https://cloud.example.org`
    pub server: String,
    /// User ID of the account (WebDAV path).
    pub user: String,
    /// Folder from the account's root, e.g. `01_Uni/Semester 3/Physik 2`.
    pub path: String,
}

const REMOTE_KEY: &str = "nextcloud";

impl NotebookLocation {
    /// Linked Nextcloud folder if the storage location is a Nextcloud storage location.
    pub fn remote(&self) -> Option<RemoteFolder> {
        self.extra
            .get(REMOTE_KEY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn set_remote(&mut self, remote: Option<&RemoteFolder>) {
        match remote.and_then(|r| serde_json::to_value(r).ok()) {
            Some(value) => {
                self.extra.insert(REMOTE_KEY.into(), value);
            }
            None => {
                self.extra.remove(REMOTE_KEY);
            }
        }
    }

    pub fn data_path(&self) -> Result<PathBuf, String> {
        if self.id.is_empty() || self.name.trim().is_empty() || !self.parent.is_absolute() {
            return Err("Name und absoluter Fachordner sind erforderlich.".into());
        }
        validate_subdirectory(&self.subdirectory)?;
        Ok(self.parent.join(&self.subdirectory))
    }
}

/// The name is exactly one level below the subject folder and usable on Windows/Linux.
pub fn validate_subdirectory(name: &str) -> Result<(), String> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].into_iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    if name.is_empty()
        || name.trim() != name
        || name.ends_with('.')
        || reserved
        || name
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
    {
        return Err(
            "Gib einen einzelnen gültigen Unterordnernamen ein, zum Beispiel 00_Kritzel.".into(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotebookLocations {
    pub entries: Vec<NotebookLocation>,
    pub active: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl NotebookLocations {
    pub fn active(&self) -> Result<Option<&NotebookLocation>, String> {
        let Some(id) = &self.active else {
            return Ok(None);
        };
        self.entries
            .iter()
            .find(|loc| &loc.id == id)
            .map(Some)
            .ok_or_else(|| "Die gewählte Ablage ist nicht mehr verknüpft.".into())
    }

    pub fn insert(&mut self, location: NotebookLocation) -> Result<(), String> {
        let path = location.data_path()?;
        if self
            .entries
            .iter()
            .any(|entry| entry.id == location.id || entry.data_path().as_ref() == Ok(&path))
        {
            return Err("Diese Ablage ist schon verknüpft.".into());
        }
        self.active = Some(location.id.clone());
        self.entries.push(location);
        Ok(())
    }

    pub fn select(&mut self, id: Option<String>) -> Result<(), String> {
        if let Some(id) = &id {
            let location = self
                .entries
                .iter()
                .find(|loc| &loc.id == id)
                .ok_or("Die gewählte Ablage ist nicht mehr verknüpft.")?;
            location.data_path()?;
        }
        self.active = id;
        Ok(())
    }

    /// Moves a linked subject to a list position. The ID of the active storage location stays.
    pub fn move_to(&mut self, id: &str, to: usize) -> bool {
        let Some(from) = self.entries.iter().position(|location| location.id == id) else {
            return false;
        };
        if from == to || to >= self.entries.len() {
            return false;
        }
        let location = self.entries.remove(from);
        self.entries.insert(to, location);
        true
    }

    pub fn unlink(&mut self, id: &str) {
        self.entries.retain(|entry| entry.id != id);
        if self.active.as_deref() == Some(id) {
            self.active = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_cannot_escape_the_selected_parent() {
        for name in [
            "",
            ".",
            "..",
            "dir/inside",
            r"dir\inside",
            "C:other",
            "NUL.txt",
            "COM1",
            "Ende.",
            "Notizen ",
            "a\0b",
        ] {
            assert!(validate_subdirectory(name).is_err(), "{name:?}");
        }
        for name in [
            "00_Kritzel",
            "01 Notizen",
            "_data",
            "Mitschriften.2026",
            "Übungen",
        ] {
            assert!(validate_subdirectory(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn locations_keep_independent_paths_and_an_explicit_selection() {
        let parent = std::env::temp_dir();
        let math = NotebookLocation {
            id: "math".into(),
            name: "Mathe".into(),
            parent: parent.join("mathe"),
            subdirectory: "01_Kritzel".into(),
            extra: Extra::default(),
        };
        let physics = NotebookLocation {
            id: "physics".into(),
            name: "Physik".into(),
            parent: parent.join("physik"),
            subdirectory: "00_Notizen".into(),
            extra: Extra::default(),
        };
        let mut locations = NotebookLocations::default();
        locations.insert(math.clone()).unwrap();
        locations.insert(physics.clone()).unwrap();
        assert_eq!(locations.active().unwrap(), Some(&physics));
        assert!(locations
            .insert(NotebookLocation {
                id: "duplicate".into(),
                ..math.clone()
            })
            .is_err());
        assert!(locations.move_to("physics", 0));
        assert!(!locations.move_to("physics", 0));
        assert!(!locations.move_to("physics", 2));
        assert!(!locations.move_to("missing", 1));
        assert_eq!(locations.active().unwrap(), Some(&physics));
        let mut reopened: NotebookLocations =
            serde_json::from_slice(&serde_json::to_vec(&locations).unwrap()).unwrap();
        assert_eq!(reopened.entries, [physics.clone(), math.clone()]);
        reopened.select(Some(math.id.clone())).unwrap();
        assert_eq!(
            reopened.active().unwrap().unwrap().data_path().unwrap(),
            parent.join("mathe/01_Kritzel")
        );
        reopened.unlink(&math.id);
        assert_eq!(reopened.active().unwrap(), None);
        assert_eq!(reopened.entries, [physics]);
    }

    #[test]
    fn a_nextcloud_folder_link_survives_saving_and_can_be_removed() {
        let mut location = NotebookLocation {
            id: "nc".into(),
            name: "Physik 2".into(),
            parent: PathBuf::from("/spiegel/Physik 2"),
            subdirectory: "00_Kritzel".into(),
            extra: Extra::default(),
        };
        assert_eq!(location.remote(), None);
        let remote = RemoteFolder {
            server: "https://cloud.example.org".into(),
            user: "anna".into(),
            path: "01_Uni/Physik 2".into(),
        };
        location.set_remote(Some(&remote));
        let text = serde_json::to_string(&location).unwrap();
        assert!(text.contains("\"nextcloud\""));
        let back: NotebookLocation = serde_json::from_str(&text).unwrap();
        assert_eq!(back.remote(), Some(remote));
        location.set_remote(None);
        assert_eq!(location.remote(), None);
    }
}
