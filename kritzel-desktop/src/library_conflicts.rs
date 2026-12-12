//! Resolve conflict copies like the legacy Android app
//! (`LibraryController.keepConflictCopy/dropConflictCopy/keepBothConflict`).
//! The rules live in `kritzel_core::conflict`; here only reading, saving and the trash.
use super::*;
use library::ConflictChoice;

impl App {
    pub(super) fn resolve_conflict(&mut self, choice: ConflictChoice, path: &Path, copy_id: &str) {
        let result = match choice {
            ConflictChoice::KeepCopy => self.keep_conflict_copy(path, copy_id),
            ConflictChoice::Merge => self.merge_conflict_copy(path, copy_id),
            // Opened by the app before it gets here (`versions_ui.rs`); nothing to resolve yet.
            ConflictChoice::Compare => return,
            ConflictChoice::DropCopy => self
                .lib
                .set_trashed(copy_id, true)
                .map(|()| "Kopie gelöscht. Sie liegt im Papierkorb.".to_string()),
            ConflictChoice::KeepBoth => self
                .change_notebook_meta(path, |meta, now| {
                    Ok(kritzel_core::conflict::keep_both_meta(meta, now))
                })
                .map(|_| {
                    self.lib.scan();
                    "Markierung entfernt, beide Fassungen bleiben.".to_string()
                }),
        };
        match result {
            Ok(message) => self.toast(message),
            Err(error) => self.toast(format!("Konflikt nicht geklärt: {error}")),
        }
    }

    /// "Zusammenführen" (merge): the original gets everything the copy adds (`kritzel_core::conflict::merge_copy`),
    /// the copy goes to the trash. The original is written first, so a failure loses nothing.
    fn merge_conflict_copy(&mut self, copy_path: &Path, copy_id: &str) -> Result<String, String> {
        let (_, original_path) = self
            .lib
            .conflict_original(copy_id)
            .ok_or("Das Heft ist keine Konfliktkopie.")?;
        let original_path = original_path.ok_or("Das Original der Konfliktkopie fehlt.")?;
        let copy = self.read_current_notebook(copy_path)?;
        let original = self.read_current_notebook(&original_path)?;
        let merged = kritzel_core::conflict::merge_copy(&original, &copy, now_ms());
        host::save_notebook(&merged.file, &original_path)?;
        self.lib.scan();
        self.lib.set_trashed(copy_id, true)?;
        Ok(match merged.twins.len() {
            0 => "Zusammengeführt. Die Kopie liegt im Papierkorb.".into(),
            n => crate::i18n::trs(format!(
                "Zusammengeführt; {n} in beiden geänderte Elemente liegen doppelt. Die Kopie liegt im Papierkorb."
            )),
        })
    }

    /// "Diese Fassung behalten" (keep this version): the copy is saved under the original's ID, the original's previous
    /// version gets a new ID and goes to the trash. Everything new is written first, then the copy is removed.
    fn keep_conflict_copy(&mut self, copy_path: &Path, copy_id: &str) -> Result<String, String> {
        let (original_id, original_path) = self
            .lib
            .conflict_original(copy_id)
            .ok_or("Das Heft ist keine Konfliktkopie.")?;
        let copy = self.read_current_notebook(copy_path)?;
        let original = match &original_path {
            Some(p) => Some(self.read_current_notebook(p)?),
            None => None,
        };
        let previous_id = self.fresh_notebook_id();
        let kept =
            kritzel_core::conflict::keep_copy(&copy, original.as_ref(), &previous_id, now_ms())?;
        debug_assert_eq!(kept.current.meta.id, original_id);
        // Back up the previous version first, then write the valid one.
        if let Some(previous) = &kept.previous {
            self.store_new_notebook(previous)?;
        }
        match &original_path {
            Some(p) => host::save_notebook(&kept.current, p)?,
            None => {
                self.store_new_notebook(&kept.current)?;
            }
        }
        host::fs::remove_file(copy_path).map_err(|e| format!("Kopie nicht entfernt: {e}"))?;
        self.lib.scan();
        if kept.previous.is_some() {
            self.lib.set_trashed(&previous_id, true)?;
        }
        Ok("Diese Fassung gilt jetzt. Die bisherige liegt im Papierkorb.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(data: &Path, id: &str, title: &str, extra: serde_json::Value) -> PathBuf {
        let mut v = serde_json::json!({
            "id": id, "title": title, "folder": "Mathe", "created": 1, "modified": 5,
            "pages": [{"id": format!("{id}-p"), "w": 595, "h": 842, "tpl": "LINED"}]
        });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let path = data.join(format!("{id}.kritzel"));
        host::save_notebook(&KritzelFile::new(serde_json::from_value(v).unwrap()), &path).unwrap();
        path
    }

    fn app_in(name: &str) -> (App, PathBuf, PathBuf) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(name)
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        (
            App::build(cfg, crate::pen::PenInput::empty(), None),
            data,
            root,
        )
    }

    fn metas(data: &Path) -> Vec<DocMeta> {
        let mut out: Vec<DocMeta> = std::fs::read_dir(data)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".kritzel"))
            .map(|e| host::read_notebook_meta(&e.path()).unwrap())
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    #[test]
    fn keeping_the_copy_replaces_the_original_and_trashes_the_old_version() {
        let (mut app, data, root) = app_in("test-conflict-keep");
        write(&data, "orig", "Serie 3", serde_json::json!({"fav": true}));
        let copy = write(
            &data,
            "kopie",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "orig"}}),
        );
        app.lib.set_location(Some(data.clone()), None);
        assert!(app.lib.is_conflict_copy("kopie") && !app.lib.is_conflict_copy("orig"));
        app.resolve_conflict(ConflictChoice::KeepCopy, &copy, "kopie");
        let all = metas(&data);
        assert_eq!(
            all.len(),
            2,
            "Kopie weg, Original (neue Fassung) und vorherige Fassung da"
        );
        let current = all.iter().find(|m| m.id == "orig").unwrap();
        assert_eq!(current.title, "Serie 3");
        assert!(!current.extra.contains_key("conflict"));
        assert_eq!(current.extra["fav"], true);
        assert_eq!(current.pages[0].id, "kopie-p", "Inhalt der Kopie gilt");
        let previous = all.iter().find(|m| m.id != "orig").unwrap();
        assert!(previous.title.ends_with("(vorherige Fassung)"));
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(data.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert!(info.trashed.contains(&previous.id));
        assert!(!copy.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merging_the_copy_adds_its_pages_to_the_original_and_trashes_it() {
        let (mut app, data, root) = app_in("test-conflict-merge");
        let original = write(&data, "orig", "Serie 3", serde_json::json!({"fav": true}));
        let copy = write(
            &data,
            "kopie",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "orig"}}),
        );
        app.lib.set_location(Some(data.clone()), None);
        app.resolve_conflict(ConflictChoice::Merge, &copy, "kopie");
        let merged = host::read_notebook_meta(&original).unwrap();
        assert_eq!(merged.title, "Serie 3");
        assert_eq!(merged.extra["fav"], true);
        let pages: Vec<&str> = merged.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            pages,
            ["kopie-p", "orig-p"],
            "both pages, the copy's before its successor"
        );
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(data.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert!(info.trashed.contains("kopie") && copy.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dropping_the_copy_trashes_it_and_keeping_both_clears_the_mark() {
        let (mut app, data, root) = app_in("test-conflict-drop");
        write(&data, "orig", "Serie 3", serde_json::json!({}));
        let copy = write(
            &data,
            "kopie",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "orig"}}),
        );
        let other = write(
            &data,
            "zwei",
            "Heft (lokal, Konflikt 2.2. 8:00)",
            serde_json::json!({"conflict": {"of": "orig"}}),
        );
        app.lib.set_location(Some(data.clone()), None);
        app.resolve_conflict(ConflictChoice::DropCopy, &copy, "kopie");
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(data.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert!(info.trashed.contains("kopie") && copy.exists());
        app.resolve_conflict(ConflictChoice::KeepBoth, &other, "zwei");
        let both = host::read_notebook_meta(&other).unwrap();
        assert!(!both.extra.contains_key("conflict"));
        assert_eq!(both.title, "Heft (Kopie 2.2. 8:00)");
        app.lib.scan();
        assert!(!app.lib.is_conflict_copy("zwei"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_whose_original_is_gone_takes_its_place() {
        let (mut app, data, root) = app_in("test-conflict-orphan");
        let copy = write(
            &data,
            "kopie",
            "Serie 3 (lokal, Konflikt 1.1. 9:00)",
            serde_json::json!({"conflict": {"of": "weg"}}),
        );
        app.lib.set_location(Some(data.clone()), None);
        app.resolve_conflict(ConflictChoice::KeepCopy, &copy, "kopie");
        let all = metas(&data);
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all[0].id.as_str(), all[0].title.as_str()),
            ("weg", "Serie 3")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
