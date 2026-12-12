//! Covers and study state after the legacy Android Study.kt / EditorController.
use crate::{geom::Bounds, model::Extra, sidecar::PageStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
fn default_color() -> i64 {
    0xff2f6bff_u32 as i32 as i64
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cover {
    pub id: String,
    #[serde(serialize_with = "crate::num::f64")]
    pub x: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub y: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub w: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub h: f64,
    #[serde(default = "default_color")]
    pub c: i64,
    #[serde(flatten)]
    pub extra: Extra,
}
impl Cover {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && [
                self.x,
                self.y,
                self.w,
                self.h,
                self.x + self.w,
                self.y + self.h,
            ]
            .iter()
            .all(|v| v.is_finite())
            && self.w > 0.0
            && self.h > 0.0
    }
    pub fn bounds(&self) -> Bounds {
        Bounds {
            l: self.x,
            t: self.y,
            r: self.x + self.w,
            b: self.y + self.h,
        }
    }
    pub fn from_drag(id: String, start: (f64, f64), end: (f64, f64), color: i64) -> Option<Self> {
        let c = Self {
            id,
            x: start.0.min(end.0),
            y: start.1.min(end.1),
            w: (end.0 - start.0).abs(),
            h: (end.1 - start.1).abs(),
            c: color,
            extra: Default::default(),
        };
        if c.valid() && c.w >= 12.0 && c.h >= 12.0 {
            Some(c)
        } else {
            None
        }
    }
    /// Does the lasso take this tape (user wish 2026-12-12)? Like any object frame (`selection::frame_in_lasso`).
    pub fn in_lasso(&self, poly: &[f64], mode: crate::selection::LassoMode) -> bool {
        self.valid() && crate::selection::frame_in_lasso(self.bounds(), poly, mode)
    }

    /// The tape under a selection transform (moving or scaling it with the lasso selection). Tape stays upright: a
    /// rotation only turns its center around the anchor; its size follows the scale and the stretch.
    pub fn transformed(&self, tf: crate::selection::Transform) -> Option<Cover> {
        let (cx, cy) = self.bounds().center();
        let (cx, cy) = tf.point(cx, cy);
        let (w, h) = (
            self.w * tf.scale * tf.stretch_x,
            self.h * tf.scale * tf.stretch_y,
        );
        let cover = Cover {
            x: cx - w / 2.0,
            y: cy - h / 2.0,
            w,
            h,
            ..self.clone()
        };
        cover.valid().then_some(cover)
    }

    pub fn outline(&self) -> Vec<f64> {
        if !self.valid() {
            return vec![];
        }
        let a = 3.5_f64.min(self.w.min(self.h) / 6.0).max(0.8);
        let n = ((self.h / (a * 2.0)).floor() as usize).clamp(2, 2048);
        let step = self.h / n as f64;
        let mut out = vec![self.x + a, self.y, self.x + self.w - a, self.y];
        for i in 0..n {
            out.extend_from_slice(&[
                self.x + self.w,
                self.y + step * (i as f64 + 0.5),
                self.x + self.w - a,
                self.y + step * (i + 1) as f64,
            ]);
        }
        out.extend_from_slice(&[self.x + a, self.y + self.h]);
        for i in 0..n {
            out.extend_from_slice(&[
                self.x,
                self.y + self.h - step * (i as f64 + 0.5),
                self.x + a,
                self.y + self.h - step * (i + 1) as f64,
            ]);
        }
        out
    }
}
fn parsed(value: &Value) -> Option<Cover> {
    serde_json::from_value::<Cover>(value.clone())
        .ok()
        .filter(Cover::valid)
}
#[derive(Clone, Debug, Default)]
pub struct StudyData {
    store: PageStore,
}
impl StudyData {
    pub fn page_ids(&self) -> Vec<String> {
        self.store
            .pages()
            .filter(|(id, _)| !self.covers(id).is_empty())
            .map(|(id, _)| id.clone())
            .collect()
    }
    pub fn remove_page(&mut self, page: &str) -> Result<(), String> {
        self.store.edit(page, |_| Ok(None))
    }
    pub(crate) fn copy_covers(&mut self, source: &str, target: &str) -> Result<bool, String> {
        let mut covers = self.covers(source);
        if covers.is_empty() {
            return Ok(false);
        }
        if self.store.page(target).is_some() {
            return Err("Für die Seitenkennung sind bereits Abdeckungsdaten vorhanden.".into());
        }
        let used: HashSet<_> = self.all_ids().into_iter().collect();
        let mut candidates = (1..).map(|number| format!("{target}-cover-{number}"));
        for cover in &mut covers {
            cover.id = candidates
                .find(|id| !used.contains(id))
                .ok_or("Keine freie Kennung für die Abdeckung.")?;
        }
        self.set_covers(target, covers)?;
        Ok(true)
    }
    pub fn apply(&mut self, page: &str, edit: crate::cover_tools::CoverEdit) -> Result<(), String> {
        let mut list = self.covers(page);
        let at = list.iter().position(|c| edit.removed.contains(&c.id));
        let added: HashSet<_> = edit.added.iter().map(|c| c.id.as_str()).collect();
        if added.len() != edit.added.len() || edit.added.iter().any(|c| !c.valid()) {
            return Err("Ungültige oder doppelte Abdeckung.".into());
        }
        list.retain(|c| !edit.removed.contains(&c.id) && !added.contains(c.id.as_str()));
        let at = at.unwrap_or(list.len()).min(list.len());
        list.splice(at..at, edit.added);
        self.set_covers(page, list)
    }
    pub fn set_covers(&mut self, page: &str, covers: Vec<Cover>) -> Result<(), String> {
        let mut ids = HashSet::new();
        if covers.iter().any(|c| !c.valid() || !ids.insert(&c.id)) {
            return Err("Ungültige oder doppelte Abdeckung.".into());
        }
        if self.covers(page) == covers {
            return Ok(());
        }
        self.store.edit(page, |old| {
            let previous = match old {
                Some(v) => v
                    .as_array()
                    .cloned()
                    .ok_or("Beschädigte Abdeckungsliste.")?,
                None => vec![],
            };
            let mut list = vec![];
            for cover in &covers {
                let mut base = previous
                    .iter()
                    .find(|v| v.get("id").and_then(Value::as_str) == Some(&cover.id))
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                base.extend(
                    serde_json::to_value(cover)
                        .map_err(|e| e.to_string())?
                        .as_object()
                        .ok_or("Ungültige Abdeckung.")?
                        .clone(),
                );
                list.push(Value::Object(base));
            }
            list.extend(previous.into_iter().filter(|v| parsed(v).is_none()));
            Ok(if list.is_empty() {
                None
            } else {
                Some(list.into())
            })
        })
    }
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self {
            store: PageStore::read(bytes)?,
        })
    }
    pub fn write(&self) -> Result<Vec<u8>, String> {
        self.store.write()
    }
    pub fn covers(&self, page: &str) -> Vec<Cover> {
        self.store
            .page(page)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(parsed)
            .collect()
    }
    pub fn all_ids(&self) -> Vec<String> {
        self.store
            .pages()
            .flat_map(|(_, p)| {
                p.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(parsed)
                    .map(|c| c.id)
            })
            .collect()
    }
    pub fn hit(&self, page: &str, x: f64, y: f64, slop: f64) -> Option<Cover> {
        if ![x, y, slop].iter().all(|v| v.is_finite()) || slop < 0.0 {
            return None;
        }
        self.covers(page)
            .into_iter()
            .rev()
            .find(|c| c.bounds().expanded(slop).contains(x, y))
    }
    pub fn put(&mut self, page: &str, cover: Cover) -> Result<(), String> {
        if !cover.valid() {
            return Err("Ungültige Abdeckung.".into());
        }
        self.store.edit(page, |old| {
            let mut list = match old {
                Some(v) => v
                    .as_array()
                    .cloned()
                    .ok_or("Beschädigte Abdeckungsliste.")?,
                None => vec![],
            };
            let next = serde_json::to_value(&cover).map_err(|e| e.to_string())?;
            if let Some(index) = list
                .iter()
                .position(|v| v.get("id").and_then(Value::as_str) == Some(&cover.id))
            {
                let mut base = list[index].as_object().cloned().unwrap_or_default();
                base.extend(next.as_object().ok_or("Ungültige Abdeckung.")?.clone());
                list[index] = Value::Object(base);
            } else {
                list.push(next);
            }
            Ok(Some(list.into()))
        })
    }
    pub fn remove(&mut self, page: &str, id: &str) -> Result<(), String> {
        self.store.edit(page, |old| {
            let Some(old) = old else { return Ok(None) };
            let mut list = old
                .as_array()
                .cloned()
                .ok_or("Beschädigte Abdeckungsliste.")?;
            list.retain(|value| value.get("id").and_then(Value::as_str) != Some(id));
            Ok(Some(list.into()))
        })
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StudyState {
    pub active: bool,
    pub writing: bool,
    pub revealed: HashSet<String>,
}
impl StudyState {
    pub fn may_write(&self, stylus: bool) -> bool {
        !self.active || (self.writing && stylus)
    }
    pub fn tap(&mut self, data: &StudyData, page: &str, x: f64, y: f64, slop: f64) -> bool {
        if !self.active {
            return false;
        }
        if let Some(cover) = data.hit(page, x, y, slop) {
            self.toggle(&cover.id);
            return true;
        }
        !self.writing
    }
    pub fn set_active(&mut self, active: bool) {
        if active != self.active {
            self.active = active;
            self.writing = false;
            if active {
                self.revealed.clear();
            }
        }
    }
    pub fn toggle(&mut self, id: &str) {
        if !self.revealed.insert(id.into()) {
            self.revealed.remove(id);
        }
    }
    pub fn reveal_page(&mut self, data: &StudyData, page: &str) {
        self.revealed
            .extend(data.covers(page).into_iter().map(|c| c.id));
    }
    pub fn hide_page(&mut self, data: &StudyData, page: &str) {
        for c in data.covers(page) {
            self.revealed.remove(&c.id);
        }
    }
    pub fn reveal_all(&mut self, data: &StudyData) {
        self.revealed.extend(data.all_ids());
    }
    pub fn hide_all(&mut self) {
        self.revealed.clear();
    }
}
