//! Custom page templates like the legacy Android `PageTemplates.kt`: background, page format and all elements of a
//! page are stored as a template and later create new pages. The host manages the files (`template.json`,
//! `images/…`); format, capture and application are here.

use crate::archive::KritzelFile;
use crate::model::{Extra, Page, PageRef};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const HEAD: [&str; 5] = ["name", "w", "h", "tpl", "sp"];

#[derive(Clone, Debug, PartialEq)]
pub struct PageTemplate {
    pub name: String,
    pub width: f64,
    pub height: f64,
    /// BLANK, LINED, GRID or DOTS.
    pub tpl: String,
    /// Line spacing in points (0 = blank).
    pub spacing: f64,
    pub page: Page,
    /// Image files of the elements: name → bytes (`images/<name>` in the template folder).
    pub images: BTreeMap<String, Vec<u8>>,
}

/// Entry of the template list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub name: String,
}

/// Template list sorted alphabetically, case-insensitive.
pub fn sort_infos(list: &mut [Info]) {
    list.sort_by_key(|i| i.name.to_lowercase());
}

/// Name from a `template.json` (for the list), without reading the whole template.
pub fn read_name(text: &str) -> Option<String> {
    serde_json::from_str::<Value>(text)
        .ok()?
        .get("name")?
        .as_str()
        .map(str::to_string)
}

impl PageTemplate {
    /// Captures page `page_id` of `file` as a template. Endless surfaces are not paper pages and not possible.
    pub fn capture(file: &KritzelFile, page_id: &str, name: &str) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Die Vorlage braucht einen Namen.".into());
        }
        let page_ref = file
            .meta
            .pages
            .iter()
            .find(|p| p.id == page_id)
            .ok_or("Die Seite gibt es in diesem Heft nicht mehr.")?;
        if page_ref.endless == Some(true) {
            return Err("Eine Endlosfläche lässt sich nicht als Seitenvorlage speichern.".into());
        }
        let page = file.pages.get(page_id).cloned().unwrap_or_default();
        let mut images = BTreeMap::new();
        for element in &page.elements {
            if let crate::model::Element::Image(image) = element {
                if let Some(bytes) = file.entry(&format!("images/{}", image.file)) {
                    images.insert(image.file.clone(), bytes.to_vec());
                }
            }
        }
        Ok(PageTemplate {
            name: name.to_string(),
            width: page_ref.w,
            height: page_ref.h,
            tpl: page_ref.tpl.clone(),
            spacing: page_ref
                .extra
                .get("sp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            page,
            images,
        })
    }

    /// `template.json`: page content with the fields `name`, `w`, `h`, `tpl`, `sp` alongside.
    pub fn to_json(&self) -> Result<String, String> {
        let Value::Object(mut map) = serde_json::to_value(&self.page).map_err(|e| e.to_string())?
        else {
            return Err("Seite ist kein Objekt.".into());
        };
        map.insert("name".into(), self.name.clone().into());
        map.insert("w".into(), self.width.into());
        map.insert("h".into(), self.height.into());
        map.insert("tpl".into(), self.tpl.clone().into());
        map.insert("sp".into(), self.spacing.into());
        serde_json::to_string(&Value::Object(map)).map_err(|e| e.to_string())
    }

    /// Reads a `template.json`. Unknown extra fields are kept on the page, an unknown template kind becomes `BLANK`
    /// (like the legacy Android app); a missing name and a missing or invalid size are errors.
    pub fn from_json(text: &str, images: BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        let Value::Object(mut map) =
            serde_json::from_str::<Value>(text).map_err(|e| e.to_string())?
        else {
            return Err("Vorlage ist kein Objekt.".into());
        };
        let take = |map: &mut Map<String, Value>, k: &str| map.remove(k);
        let name = take(&mut map, "name")
            .and_then(|v| v.as_str().map(str::to_string))
            .ok_or("Vorlage ohne Namen.")?;
        let dim = |v: Option<Value>| {
            v.and_then(|v| v.as_f64())
                .filter(|d| d.is_finite() && *d > 0.0)
        };
        let width = dim(take(&mut map, "w")).ok_or("Vorlage ohne gültige Breite.")?;
        let height = dim(take(&mut map, "h")).ok_or("Vorlage ohne gültige Höhe.")?;
        let tpl = take(&mut map, "tpl")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|t| crate::page_template::known(t))
            .unwrap_or_else(|| "BLANK".into());
        let spacing = take(&mut map, "sp")
            .and_then(|v| v.as_f64())
            .filter(|s| s.is_finite() && *s >= 0.0)
            .unwrap_or(0.0);
        debug_assert!(HEAD.iter().all(|k| !map.contains_key(*k)));
        let page: Page = serde_json::from_value(Value::Object(map)).map_err(|e| e.to_string())?;
        Ok(PageTemplate {
            name,
            width,
            height,
            tpl,
            spacing,
            page,
            images,
        })
    }

    /// Creates a new page from the template with ID `new_id` at position `index` (`None` = at the end).
    /// Images go into the notebook unless an image with the same name is already there. Endless surface notebooks
    /// do not accept paper pages. Returns the number of the new page.
    pub fn insert_into(
        &self,
        file: &mut KritzelFile,
        new_id: &str,
        index: Option<usize>,
    ) -> Result<usize, String> {
        if !crate::endless::can_add_paper(&file.meta) {
            return Err("In diesem Heft können keine Papierseiten angelegt werden.".into());
        }
        if !crate::model::valid_archive_id(new_id)
            || file.meta.pages.iter().any(|p| p.id == new_id)
            || file.pages.contains_key(new_id)
        {
            return Err("Ungültige oder bereits verwendete Seitenkennung.".into());
        }
        let mut extra = Extra::default();
        if self.spacing > 0.0 {
            extra.insert("sp".into(), self.spacing.into());
        }
        let page_ref = PageRef {
            id: new_id.into(),
            w: self.width,
            h: self.height,
            tpl: self.tpl.clone(),
            endless: None,
            extra,
        };
        for (name, bytes) in &self.images {
            if !name.is_empty() && !name.contains(['/', '\\']) && name != ".." {
                let entry = format!("images/{name}");
                if file.entry(&entry).is_none() {
                    file.set_entry(&entry, bytes.clone());
                }
            }
        }
        let at = index
            .unwrap_or(file.meta.pages.len())
            .min(file.meta.pages.len());
        file.pages.insert(new_id.into(), self.page.clone());
        file.meta.pages.insert(at, page_ref);
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DocMeta;

    fn book() -> KritzelFile {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "b", "title": "B", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID", "sp": 14.2},
                {"id": "e", "w": 595, "h": 842, "tpl": "BLANK", "endless": true}
            ]
        }))
        .unwrap();
        let mut f = KritzelFile::new(meta);
        f.pages.insert(
            "p1".into(),
            serde_json::from_value(serde_json::json!({
                "elements": [
                    {"t": "x", "id": "x1", "text": "Titel", "x": 10, "y": 20, "size": 18, "c": -16777216},
                    {"t": "i", "id": "i1", "file": "a.png", "x": 0, "y": 0, "w": 5, "h": 5},
                    {"t": "z", "id": "u1", "zukunft": true}
                ],
                "futureField": 7
            }))
            .unwrap(),
        );
        f.set_entry("images/a.png", vec![1, 2, 3]);
        f
    }

    #[test]
    fn capture_roundtrips_through_json_and_creates_pages() {
        let f = book();
        let t = PageTemplate::capture(&f, "p1", "  Kopf  ").unwrap();
        assert_eq!(
            (t.name.as_str(), t.tpl.as_str(), t.spacing),
            ("Kopf", "GRID", 14.2)
        );
        assert_eq!(t.images["a.png"], vec![1, 2, 3]);
        let text = t.to_json().unwrap();
        assert_eq!(read_name(&text).as_deref(), Some("Kopf"));
        let back = PageTemplate::from_json(&text, t.images.clone()).unwrap();
        assert_eq!(back, t);
        assert_eq!(back.page.extra["futureField"], 7);

        let mut target = KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id": "z", "title": "Z", "pages": [
                {"id": "q1", "w": 100, "h": 100, "tpl": "BLANK"}]}))
            .unwrap(),
        );
        let at = back.insert_into(&mut target, "neu", Some(0)).unwrap();
        assert_eq!(at, 0);
        assert_eq!(target.meta.pages[0].id, "neu");
        assert_eq!(
            (target.meta.pages[0].w, target.meta.pages[0].tpl.as_str()),
            (595.0, "GRID")
        );
        assert_eq!(target.meta.pages[0].extra["sp"], 14.2);
        assert_eq!(target.pages["neu"], back.page);
        assert_eq!(target.entry("images/a.png"), Some(&[1u8, 2, 3][..]));
        assert!(KritzelFile::read(&target.write().unwrap()).is_ok());
        // An existing image with the same name is not overwritten.
        target.set_entry("images/a.png", vec![9]);
        back.insert_into(&mut target, "neu2", None).unwrap();
        assert_eq!(target.entry("images/a.png"), Some(&[9u8][..]));
        assert_eq!(target.meta.pages.last().unwrap().id, "neu2");
        assert!(back.insert_into(&mut target, "neu", None).is_err());
        assert!(back.insert_into(&mut target, "a/b", None).is_err());
    }

    #[test]
    fn invalid_captures_and_templates_are_refused() {
        let f = book();
        assert!(PageTemplate::capture(&f, "p1", "  ").is_err());
        assert!(PageTemplate::capture(&f, "e", "E").is_err());
        assert!(PageTemplate::capture(&f, "nix", "N").is_err());
        assert!(PageTemplate::from_json("[]", Default::default()).is_err());
        assert!(PageTemplate::from_json(r#"{"w":1,"h":1}"#, Default::default()).is_err());
        assert!(
            PageTemplate::from_json(r#"{"name":"a","w":0,"h":1}"#, Default::default()).is_err()
        );
        let odd = PageTemplate::from_json(
            r#"{"name":"a","w":1,"h":2,"tpl":"WAS","sp":-3}"#,
            Default::default(),
        )
        .unwrap();
        assert_eq!((odd.tpl.as_str(), odd.spacing), ("BLANK", 0.0));
        let mut canvas = KritzelFile::new(
            serde_json::from_value(serde_json::json!({"id": "c", "pages": [
                {"id": "e", "w": 1, "h": 1, "tpl": "BLANK", "endless": true}]}))
            .unwrap(),
        );
        assert!(odd.insert_into(&mut canvas, "n", None).is_err());
    }

    #[test]
    fn the_list_sorts_case_insensitively() {
        let mut list = vec![
            Info {
                id: "1".into(),
                name: "beta".into(),
            },
            Info {
                id: "2".into(),
                name: "Alpha".into(),
            },
            Info {
                id: "3".into(),
                name: "Zeta".into(),
            },
        ];
        sort_infos(&mut list);
        assert_eq!(
            list.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["2", "1", "3"]
        );
    }
}
