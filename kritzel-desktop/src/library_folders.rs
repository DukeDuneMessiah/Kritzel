//! Library folder actions like the legacy Android app (`LibraryController.renameFolder`, `moveFolder`, `deleteFolder`,
//! `setFolderFavorite`, `setFolderArchived`, `styleFoldersSelected`). The rules live in the core
//! (`library::relocate_folder`, `remove_folder`, `set_folder_flag`, `folders::relocate_text` ...); here only
//! applying them to the storage location's files and the notebooks in it.
use super::*;
use kritzel_core::folders;
use kritzel_core::library::{self as core_lib, FolderFlag};

impl App {
    pub(super) fn folder_action(&mut self, action: Action) {
        // The old folder path (rename, move, delete): with OneDrive it goes away with the next sync.
        let removed_path: Option<String> = match &action {
            Action::FolderDelete(path) => Some(path.clone()),
            _ => None,
        };
        // Renaming, moving and deleting folders: after the next full sync OneDrive is consistent again.
        let touches_folders = matches!(
            action,
            Action::FolderRename(..) | Action::FolderMove(..) | Action::FolderDelete(_)
        );
        let result = match action {
            Action::FolderRename(path, name) => core_lib::renamed_folder_path(&path, &name)
                .and_then(|target| self.relocate_folder(&path, &target)),
            Action::FolderMove(path, parent) => {
                let existing = self.lib.every_folder();
                core_lib::moved_folder_path(&path, &parent, existing.iter().map(String::as_str))
                    .and_then(|target| self.relocate_folder(&path, &target))
            }
            Action::FolderDelete(path) => self.delete_folder(&path),
            Action::FolderFlag(path, flag, on) => {
                let all = self.lib.every_folder();
                self.lib.edit_library_file(|text| {
                    if flag == FolderFlag::Archived && !on {
                        // Also from within an archived folder tree (the flag applies to the whole tree).
                        core_lib::unarchive_folder(text, &path, &all)
                    } else {
                        core_lib::set_folder_flag(text, flag, &path, on)
                    }
                })
            }
            .map(|()| match (flag, on) {
                (FolderFlag::Archived, true) => {
                    Some("Archiviert. Unter „Archiv“ wieder zu finden.".into())
                }
                (FolderFlag::Archived, false) => Some("Aus dem Archiv geholt.".into()),
                _ => None,
            }),
            Action::FolderColor(path, color, accent) => self
                .lib
                .edit_folders_file(|text| {
                    folders::set_style_text(text, &path, color, accent, now_ms())
                })
                .map(|()| None),
            _ => Ok(None),
        };
        self.lib.scan();
        #[cfg(not(target_arch = "wasm32"))]
        if result.is_ok() {
            if let Some(path) = &removed_path {
                crate::onedrive_host::record_folder_removed(path);
            }
            if touches_folders {
                // Folder moves affect many notebooks (new folder, moving PDFs): full sync in 5 s.
                self.queue_full_sync();
            }
        }
        match result {
            Ok(Some(message)) => self.toast(message),
            Ok(None) => {}
            Err(error) => self.toast(error),
        }
    }

    /// Rename or move a folder: folder lists, colors and the `folder` field of every notebook in it follow along.
    fn relocate_folder(&mut self, from: &str, to: &str) -> Result<Option<String>, String> {
        if from == to {
            return Ok(None);
        }
        if from == library::QUICK_FOLDER || to == library::QUICK_FOLDER {
            return Err("Der Ordner „Schnelle Notizen“ lässt sich nicht umbenennen.".into());
        }
        let clash = self.lib.every_folder().into_iter().any(|f| {
            f.to_lowercase() == to.to_lowercase() && f.to_lowercase() != from.to_lowercase()
        });
        if clash {
            let leaf = to.rsplit('/').next().unwrap_or(to);
            return Err(format!("Dort gibt es schon einen Ordner „{leaf}“."));
        }
        let notebooks = self.lib.notebooks_in_folder(from);
        self.lib
            .edit_library_file(|text| core_lib::relocate_folder(text, from, to))?;
        self.lib
            .edit_folders_file(|text| folders::relocate_text(text, from, to, now_ms()))?;
        let failed = self.move_notebooks(notebooks, |folder| {
            core_lib::remap_folder(folder, from, to).unwrap_or_else(|| folder.to_string())
        });
        self.lib.follow_folder(from, Some(to));
        // With OneDrive the folder moves with all its PDFs on the next sync.
        #[cfg(not(target_arch = "wasm32"))]
        crate::onedrive_host::record_folder_moved(from, to);
        if let Some(group) = core_lib::remap_folder(&self.tab_group, from, to) {
            self.tab_group = group;
        }
        let leaf = to.rsplit('/').next().unwrap_or(to);
        Ok(Some(if failed > 0 {
            format!("Ordner „{leaf}“ übernommen, {failed} Heft(e) konnten nicht mitziehen.")
        } else {
            format!("Ordner „{leaf}“ gespeichert.")
        }))
    }

    /// Delete a folder: the notebooks in it (including from subfolders) end up in the parent folder.
    fn delete_folder(&mut self, path: &str) -> Result<Option<String>, String> {
        if path == library::QUICK_FOLDER {
            return Err("Der Ordner „Schnelle Notizen“ lässt sich nicht löschen.".into());
        }
        let parent = path
            .rsplit_once('/')
            .map_or(String::new(), |(p, _)| p.to_string());
        let notebooks = self.lib.notebooks_in_folder(path);
        let failed = self.move_notebooks(notebooks, |_| parent.clone());
        if failed > 0 {
            return Err(format!(
                "{failed} Heft(e) liessen sich nicht verschieben, der Ordner bleibt bestehen."
            ));
        }
        self.lib
            .edit_library_file(|text| core_lib::remove_folder(text, path))?;
        self.lib
            .edit_folders_file(|text| folders::remove_tree_text(text, path, now_ms()))?;
        self.lib.follow_folder(path, None);
        if core_lib::in_folder_tree(&self.tab_group, path) {
            self.tab_group = parent;
        }
        let leaf = path.rsplit('/').next().unwrap_or(path);
        Ok(Some(format!("Ordner „{leaf}“ gelöscht.")))
    }

    /// Set the folder of several notebooks; returns the number of failures.
    fn move_notebooks(
        &mut self,
        notebooks: Vec<(PathBuf, String)>,
        target: impl Fn(&str) -> String,
    ) -> usize {
        let mut failed = 0;
        for (path, folder) in notebooks {
            let next = target(&folder);
            let result = self.change_notebook_meta(&path, |meta, now| {
                Ok(core_lib::move_to_folder(meta, &next, now))
            });
            if result.is_err() {
                failed += 1;
            }
        }
        failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notebook(dir: &Path, id: &str, folder: &str) {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": id, "folder": folder,
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        crate::host::save_notebook(&KritzelFile::new(meta), &dir.join(format!("{id}.kritzel")))
            .unwrap();
    }

    fn folders_of(dir: &Path) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".kritzel"))
            .map(|e| {
                let meta = crate::host::read_notebook_meta(&e.path()).unwrap();
                (meta.id, meta.folder)
            })
            .collect();
        out.sort();
        out
    }

    #[test]
    fn folder_rename_move_and_delete_carry_the_notebooks_along() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-folder-actions")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        notebook(&data, "a", "Mathe");
        notebook(&data, "b", "Mathe/Analysis");
        notebook(&data, "c", "Deutsch");
        std::fs::write(
            data.join("_library.json"),
            r#"{"folders":["Mathe/Leer"],"favFolders":["Mathe/Analysis"]}"#,
        )
        .unwrap();
        let cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);

        app.folder_action(Action::FolderRename("Mathe".into(), "Fach".into()));
        assert_eq!(
            folders_of(&data),
            [
                ("a".into(), "Fach".into()),
                ("b".into(), "Fach/Analysis".into()),
                ("c".into(), "Deutsch".into())
            ]
        );
        let info = kritzel_core::library::parse_library(
            &std::fs::read_to_string(data.join("_library.json")).unwrap(),
        )
        .unwrap();
        assert!(info.folders.contains("Fach/Leer") && info.fav_folders.contains("Fach/Analysis"));

        app.folder_action(Action::FolderMove("Fach/Analysis".into(), "Deutsch".into()));
        assert_eq!(
            folders_of(&data)[1],
            ("b".into(), "Deutsch/Analysis".into())
        );
        // Do not move into itself: nothing changes.
        app.folder_action(Action::FolderMove(
            "Deutsch".into(),
            "Deutsch/Analysis".into(),
        ));
        assert_eq!(folders_of(&data)[2], ("c".into(), "Deutsch".into()));

        app.folder_action(Action::FolderColor("Deutsch".into(), 4, -1));
        assert_eq!(app.lib.every_folder().len(), 4);
        app.folder_action(Action::FolderFlag(
            "Deutsch".into(),
            FolderFlag::Archived,
            true,
        ));
        assert!(
            std::fs::read_to_string(data.join("_library.json"))
                .unwrap()
                .contains("archivedFolders")
        );

        app.folder_action(Action::FolderDelete("Deutsch".into()));
        assert_eq!(
            folders_of(&data),
            [
                ("a".into(), "Fach".into()),
                ("b".into(), "".into()),
                ("c".into(), "".into())
            ]
        );
        let colors = kritzel_core::folders::parse(
            &std::fs::read_to_string(data.join("_folders.json")).unwrap(),
        )
        .unwrap();
        assert!(colors["Deutsch"].gone);
        let _ = std::fs::remove_dir_all(&root);
    }
}
