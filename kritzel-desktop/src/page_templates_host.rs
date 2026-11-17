//! Custom page templates on disk like Android `PageTemplates.kt`: one folder per template
//! `page_templates/<id>/` with `template.json` and `images/<name>` next to the configuration. Format and application
//! live in the core (`kritzel_core::page_templates`), only the files here.

use kritzel_core::page_templates::{Info, PageTemplate, read_name, sort_infos};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> Option<PathBuf> {
    crate::config_path().and_then(|path| path.parent().map(|dir| dir.join("page_templates")))
}

/// All stored templates, alphabetically.
pub fn list() -> Vec<Info> {
    #[cfg(target_arch = "wasm32")]
    {
        Vec::new()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(root) = root() else {
            return Vec::new();
        };
        let mut infos: Vec<Info> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let id = entry.file_name().to_string_lossy().into_owned();
                let text = std::fs::read_to_string(entry.path().join("template.json")).ok()?;
                Some(Info {
                    name: read_name(&text)?,
                    id,
                })
            })
            .collect();
        sort_infos(&mut infos);
        infos
    }
}

/// Stores a template under a new ID.
pub fn save(template: &PageTemplate) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = template;
        Err("Seitenvorlagen gibt es im Browser noch nicht.".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let root = root().ok_or("Kein Ordner für Vorlagen.")?;
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let dir = root.join(format!("t{millis}"));
        std::fs::create_dir_all(dir.join("images")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("template.json"), template.to_json()?)
            .map_err(|e| e.to_string())?;
        for (name, bytes) in &template.images {
            if !name.is_empty() && !name.contains(['/', '\\']) && name != ".." {
                std::fs::write(dir.join("images").join(name), bytes).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

/// Reads the template with ID `id`.
pub fn load(id: &str) -> Result<PageTemplate, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = id;
        Err("Seitenvorlagen gibt es im Browser noch nicht.".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if id.is_empty() || id.contains(['/', '\\']) || id == ".." {
            return Err("Ungültige Vorlage.".into());
        }
        let dir = root().ok_or("Kein Ordner für Vorlagen.")?.join(id);
        let text = std::fs::read_to_string(dir.join("template.json")).map_err(|e| e.to_string())?;
        let mut images = BTreeMap::new();
        for entry in std::fs::read_dir(dir.join("images"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                images.insert(entry.file_name().to_string_lossy().into_owned(), bytes);
            }
        }
        PageTemplate::from_json(&text, images)
    }
}

/// Deletes the template with ID `id`.
pub fn delete(id: &str) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = id;
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if id.is_empty() || id.contains(['/', '\\']) || id == ".." {
            return Err("Ungültige Vorlage.".into());
        }
        let dir = root().ok_or("Kein Ordner für Vorlagen.")?.join(id);
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
    }
}
