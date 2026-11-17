//! Notebook operations of the Android library on the `Doc` object: new notebooks, solution notebook, corrected, append note,
//! resolve conflict copy and custom page templates. Results are new `Doc` objects; the originals stay.

use super::{err, Doc, KritzelError};
use kritzel_core::{conflict, notebook_copy, notebook_new, page_templates, KritzelFile};
use serde_json::Value;
use std::sync::{Arc, Mutex};

fn wrap(file: KritzelFile) -> Arc<Doc> {
    Arc::new(Doc {
        inner: Mutex::new(file),
    })
}

fn snapshot(doc: &Doc) -> KritzelFile {
    doc.with(|f| f.clone())
}

/// Result of [`Doc::keep_conflict_copy`].
#[derive(uniffi::Record)]
pub struct KeptConflict {
    /// The copy as the valid version under the original's ID.
    pub current: Arc<Doc>,
    /// The previous version for the trash, `None` if the original is missing.
    pub previous: Option<Arc<Doc>>,
}

/// A captured page template: `json` for `template.json`, plus the image files.
#[derive(uniffi::Record)]
pub struct CapturedTemplate {
    pub json: String,
    pub image_names: Vec<String>,
    pub image_data: Vec<Vec<u8>>,
}

/// Creates a notebook from the description `{title, folder, template, pageCount, spacing, width, height}`.
fn with_spec<T>(
    json: &str,
    f: impl FnOnce(&notebook_new::NewNotebook) -> Result<T, String>,
) -> Result<T, KritzelError> {
    let v: Value = serde_json::from_str(json).map_err(err)?;
    let d = notebook_new::NewNotebook::default();
    let text = |k: &str, def: &str| v.get(k).and_then(Value::as_str).unwrap_or(def).to_string();
    let num = |k: &str, def: f64| v.get(k).and_then(Value::as_f64).unwrap_or(def);
    let (title, folder, template) = (
        text("title", d.title),
        text("folder", d.folder),
        text("template", d.template),
    );
    let spec = notebook_new::NewNotebook {
        title: &title,
        folder: &folder,
        template: &template,
        page_count: num("pageCount", d.page_count as f64).max(0.0) as usize,
        spacing: num("spacing", d.spacing),
        width: num("width", d.width),
        height: num("height", d.height),
    };
    f(&spec).map_err(err)
}

#[uniffi::export]
impl Doc {
    /// New notebook from paper pages. `spec_json`: `{title, folder, template, pageCount, spacing, width, height}`.
    #[uniffi::constructor]
    pub fn new_notebook(
        spec_json: String,
        id: String,
        now: i64,
    ) -> Result<Arc<Self>, KritzelError> {
        with_spec(&spec_json, |s| notebook_new::create(s, &id, now)).map(wrap)
    }

    /// Quick note; `stamp` is the time in the title (e.g. `09.11. 14:30`).
    #[uniffi::constructor]
    pub fn new_quick_note(
        spec_json: String,
        stamp: String,
        id: String,
        now: i64,
    ) -> Result<Arc<Self>, KritzelError> {
        with_spec(&spec_json, |s| {
            notebook_new::quick_note(s, &stamp, &id, now)
        })
        .map(wrap)
    }

    /// Empty solution notebook for this notebook as an assignment.
    pub fn new_solution_notebook(
        &self,
        template: String,
        spacing: f64,
        id: String,
        now: i64,
    ) -> Result<Arc<Doc>, KritzelError> {
        let meta = self.with(|f| f.meta.clone());
        notebook_new::solution_notebook(&meta, &template, spacing, &id, now)
            .map(wrap)
            .map_err(err)
    }

    /// Corrected copy of this solved notebook.
    pub fn new_corrected(&self, id: String, now: i64) -> Result<Arc<Doc>, KritzelError> {
        notebook_new::corrected(&snapshot(self), &id, now)
            .map(wrap)
            .map_err(err)
    }

    /// Append a quick note (or another notebook) to the end of this notebook; returns the new target notebook.
    pub fn with_appended(&self, source: Arc<Doc>, now: i64) -> Result<Arc<Doc>, KritzelError> {
        notebook_copy::append_pages(&snapshot(self), &snapshot(&source), now)
            .map(wrap)
            .map_err(err)
    }

    /// "Keep this version" for this conflict copy. `original`: the previous notebook, if present.
    pub fn keep_conflict_copy(
        &self,
        original: Option<Arc<Doc>>,
        previous_id: String,
        now: i64,
    ) -> Result<KeptConflict, KritzelError> {
        let original = original.map(|o| snapshot(&o));
        let kept = conflict::keep_copy(&snapshot(self), original.as_ref(), &previous_id, now)
            .map_err(err)?;
        Ok(KeptConflict {
            current: wrap(kept.current),
            previous: kept.previous.map(wrap),
        })
    }

    /// "Keep both": remove the conflict mark from this notebook.
    pub fn keep_both_conflict(&self, now: i64) {
        self.with(|f| conflict::keep_both(f, now));
    }

    /// Capture the page as a custom template.
    pub fn capture_page_template(
        &self,
        page_id: String,
        name: String,
    ) -> Result<CapturedTemplate, KritzelError> {
        let t =
            page_templates::PageTemplate::capture(&snapshot(self), &page_id, &name).map_err(err)?;
        let json = t.to_json().map_err(err)?;
        let (image_names, image_data) = t.images.into_iter().unzip();
        Ok(CapturedTemplate {
            json,
            image_names,
            image_data,
        })
    }

    /// New page `new_id` from a template at position `index` (`None` = end); returns the number of the new page.
    pub fn insert_page_template(
        &self,
        template_json: String,
        image_names: Vec<String>,
        image_data: Vec<Vec<u8>>,
        new_id: String,
        index: Option<u32>,
    ) -> Result<u32, KritzelError> {
        let t = page_templates::PageTemplate::from_json(
            &template_json,
            image_names.into_iter().zip(image_data).collect(),
        )
        .map_err(err)?;
        self.with(|f| t.insert_into(f, &new_id, index.map(|i| i as usize)))
            .map(|i| i as u32)
            .map_err(err)
    }
}

/// Name from a `template.json` for the template list.
#[uniffi::export]
pub fn page_template_name(json: String) -> Option<String> {
    page_templates::read_name(&json)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str =
        r#"{"title":"Mathe","folder":"Schule","template":"GRID","pageCount":2,"spacing":14}"#;

    #[test]
    fn notebooks_solutions_and_corrections_roundtrip() {
        let task = Doc::new_notebook(SPEC.into(), "t1".into(), 5).unwrap();
        assert!(task.meta_json().unwrap().contains("\"t1-p2\""));
        let sol = task
            .new_solution_notebook("LINED".into(), 20.0, "s1".into(), 6)
            .unwrap();
        assert!(sol.meta_json().unwrap().contains("Mathe – gelöst"));
        let cor = sol.new_corrected("k1".into(), 7).unwrap();
        assert!(cor.meta_json().unwrap().contains("Mathe – korrigiert"));
        assert!(Doc::new_notebook("{\"template\":\"XX\"}".into(), "x".into(), 1).is_err());
        let quick =
            Doc::new_quick_note(SPEC.into(), "09.11. 14:30".into(), "q1".into(), 9).unwrap();
        assert!(quick
            .meta_json()
            .unwrap()
            .contains("Schnelle Notiz 09.11. 14:30"));
        let joined = task.with_appended(quick, 10).unwrap();
        assert!(joined.meta_json().unwrap().contains("\"t1-p3\""));
        assert!(task.with_appended(task.clone(), 1).is_err());
        assert!(Doc::read(joined.write().unwrap()).is_ok());
    }

    #[test]
    fn conflicts_and_page_templates_work_on_doc_objects() {
        let orig = Doc::new_notebook(SPEC.into(), "o".into(), 1).unwrap();
        let copy = Doc::new_notebook(SPEC.into(), "c".into(), 2).unwrap();
        let mut meta: Value = serde_json::from_str(&copy.meta_json().unwrap()).unwrap();
        meta["conflict"] = serde_json::json!({"of": "o"});
        meta["title"] = "Mathe (lokal, Konflikt 1.1. 9:00)".into();
        copy.set_meta_json(meta.to_string()).unwrap();
        let kept = copy
            .keep_conflict_copy(Some(orig.clone()), "old1".into(), 50)
            .unwrap();
        let current: Value = serde_json::from_str(&kept.current.meta_json().unwrap()).unwrap();
        assert_eq!(
            (current["id"].as_str(), current["title"].as_str()),
            (Some("o"), Some("Mathe"))
        );
        assert!(kept
            .previous
            .unwrap()
            .meta_json()
            .unwrap()
            .contains("vorherige Fassung"));
        copy.keep_both_conflict(60);
        assert!(copy.meta_json().unwrap().contains("Kopie 1.1. 9:00"));

        let t = orig
            .capture_page_template("o-p1".into(), "Raster".into())
            .unwrap();
        assert_eq!(
            page_template_name(t.json.clone()).as_deref(),
            Some("Raster")
        );
        let at = orig
            .insert_page_template(t.json, t.image_names, t.image_data, "neu".into(), Some(0))
            .unwrap();
        assert_eq!(at, 0);
        assert!(orig.meta_json().unwrap().contains("\"neu\""));
        assert!(orig
            .capture_page_template("nix".into(), "x".into())
            .is_err());
    }
}
