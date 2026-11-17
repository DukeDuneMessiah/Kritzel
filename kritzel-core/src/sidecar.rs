//! Lossless base for additional JSON files organized by page.
use serde_json::{json, Value};
#[derive(Clone, Debug)]
pub(crate) struct PageStore {
    root: Value,
    original: Option<Vec<u8>>,
    dirty: bool,
}
impl Default for PageStore {
    fn default() -> Self {
        Self {
            root: json!({"v":1,"pages":{}}),
            original: None,
            dirty: false,
        }
    }
}
impl PageStore {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let root: Value =
            serde_json::from_slice(bytes).map_err(|e| format!("Ungültige Zusatzdatei: {e}"))?;
        if !root.is_object() {
            return Err("Die Zusatzdatei enthält kein JSON-Objekt.".into());
        }
        Ok(Self {
            root,
            original: Some(bytes.to_vec()),
            dirty: false,
        })
    }
    pub fn page(&self, id: &str) -> Option<&Value> {
        self.root.get("pages")?.get(id)
    }
    pub fn pages(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.root
            .get("pages")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
    }
    pub fn edit(
        &mut self,
        page_id: &str,
        f: impl FnOnce(Option<&Value>) -> Result<Option<Value>, String>,
    ) -> Result<(), String> {
        if self.root.get("v").is_some_and(|v| v.as_f64() != Some(1.0)) {
            return Err("Diese Dateiversion kann noch nicht bearbeitet werden.".into());
        }
        if self.root.get("pages").is_some_and(|p| !p.is_object()) {
            return Err("Die Seitenliste ist beschädigt und wird nicht überschrieben.".into());
        }
        let old = self.page(page_id);
        let next = f(old)?;
        if old == next.as_ref() {
            return Ok(());
        }
        let root = self.root.as_object_mut().ok_or("Ungültige Zusatzdatei.")?;
        root.insert("v".into(), 1.into());
        let pages = root
            .entry("pages")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Ungültige Seitenliste.")?;
        if let Some(next) = next {
            pages.insert(page_id.into(), next);
        } else {
            pages.remove(page_id);
        }
        self.dirty = true;
        Ok(())
    }
    pub fn write(&self) -> Result<Vec<u8>, String> {
        if !self.dirty {
            if let Some(bytes) = &self.original {
                return Ok(bytes.clone());
            }
        }
        serde_json::to_vec(&self.root).map_err(|e| e.to_string())
    }
}
