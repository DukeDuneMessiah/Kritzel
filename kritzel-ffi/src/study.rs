use super::{err, KritzelError};
use kritzel_core::{
    cover_tools::CoverGesture,
    study::{Cover, StudyData, StudyState},
};
use std::sync::{Arc, Mutex};

#[derive(uniffi::Object)]
pub struct StudyDocument {
    inner: Mutex<(StudyData, StudyState)>,
}
impl StudyDocument {
    fn with<T>(&self, f: impl FnOnce(&mut StudyData, &mut StudyState) -> T) -> T {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let (data, state) = &mut *guard;
        f(data, state)
    }
}
#[uniffi::export]
impl StudyDocument {
    #[uniffi::constructor]
    pub fn empty() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new((StudyData::default(), StudyState::default())),
        })
    }
    #[uniffi::constructor]
    pub fn from_json(json: String) -> Result<Arc<Self>, KritzelError> {
        Ok(Arc::new(Self {
            inner: Mutex::new((
                StudyData::read(json.as_bytes()).map_err(err)?,
                StudyState::default(),
            )),
        }))
    }
    pub fn json(&self) -> Result<String, KritzelError> {
        self.with(|data, _| String::from_utf8(data.write().map_err(err)?).map_err(err))
    }
    pub fn covers_json(&self, page: String) -> Result<String, KritzelError> {
        self.with(|data, _| serde_json::to_string(&data.covers(&page)).map_err(err))
    }
    pub fn set_covers_json(&self, page: String, json: String) -> Result<(), KritzelError> {
        let covers = serde_json::from_str(&json).map_err(err)?;
        self.with(|data, _| data.set_covers(&page, covers).map_err(err))
    }
    pub fn apply_json(&self, page: String, json: String) -> Result<(), KritzelError> {
        let edit = serde_json::from_str(&json).map_err(err)?;
        self.with(|data, _| data.apply(&page, edit).map_err(err))
    }
    pub fn remove_page(&self, page: String) -> Result<(), KritzelError> {
        self.with(|data, _| data.remove_page(&page).map_err(err))
    }
    pub fn all_ids(&self) -> Vec<String> {
        self.with(|data, _| data.all_ids())
    }
    pub fn page_ids(&self) -> Vec<String> {
        self.with(|data, _| data.page_ids())
    }
    pub fn hit(&self, page: String, x: f64, y: f64, slop: f64) -> Option<String> {
        self.with(|data, _| data.hit(&page, x, y, slop).map(|c| c.id))
    }
    pub fn revealed_ids(&self) -> Vec<String> {
        self.with(|_, state| state.revealed.iter().cloned().collect())
    }
    pub fn set_active(&self, active: bool) {
        self.with(|_, state| state.set_active(active));
    }
    pub fn set_writing(&self, writing: bool) {
        self.with(|_, state| state.writing = writing);
    }
    pub fn may_write(&self, stylus: bool) -> bool {
        self.with(|_, state| state.may_write(stylus))
    }
    pub fn toggle(&self, id: String) {
        self.with(|_, state| state.toggle(&id));
    }
    pub fn reveal_page(&self, page: String) {
        self.with(|data, state| state.reveal_page(data, &page));
    }
    pub fn hide_page(&self, page: String) {
        self.with(|data, state| state.hide_page(data, &page));
    }
    pub fn reveal_all(&self) {
        self.with(|data, state| state.reveal_all(data));
    }
    pub fn hide_all(&self) {
        self.with(|_, state| state.hide_all());
    }
}
#[derive(uniffi::Record)]
pub struct CoverCoordinates {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[derive(uniffi::Object)]
pub struct CoverDrag {
    inner: Mutex<Option<CoverGesture>>,
}
#[uniffi::export]
impl CoverDrag {
    #[uniffi::constructor]
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        covers_json: String,
        selected: Option<String>,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        handle_radius: f64,
        color: i64,
    ) -> Result<Arc<Self>, KritzelError> {
        let covers: Vec<Cover> = serde_json::from_str(&covers_json).map_err(err)?;
        let gesture = CoverGesture::begin(
            &covers,
            selected.as_deref(),
            x,
            y,
            w,
            h,
            handle_radius,
            color,
        )
        .map_err(err)?;
        Ok(Arc::new(Self {
            inner: Mutex::new(Some(gesture)),
        }))
    }
    pub fn selected_id(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|g| g.selected_id().map(str::to_owned))
    }
    pub fn update(&self, x: f64, y: f64) -> Result<(), KritzelError> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_mut()
            .ok_or_else(|| err("Abdeckungsgeste ist beendet."))?
            .update(x, y)
            .map_err(err)
    }
    pub fn coordinates(&self) -> Option<CoverCoordinates> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|g| g.preview())
            .map(|c| CoverCoordinates {
                x: c.x,
                y: c.y,
                w: c.w,
                h: c.h,
            })
    }
    pub fn finish(&self, id: String, is_tap: bool) -> Result<Option<String>, KritzelError> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .and_then(|g| g.finish(&id, is_tap))
            .map(|edit| serde_json::to_string(&edit).map_err(err))
            .transpose()
    }
}
#[uniffi::export]
pub fn cover_outline(x: f64, y: f64, w: f64, h: f64) -> Vec<f64> {
    Cover {
        id: "outline".into(),
        x,
        y,
        w,
        h,
        c: 0,
        extra: Default::default(),
    }
    .outline()
}
#[uniffi::export]
pub fn cover_selection_json(
    page_json: String,
    ids: Vec<String>,
    id: String,
    w: f64,
    h: f64,
    color: i64,
) -> Result<Option<String>, KritzelError> {
    let page: kritzel_core::Page = serde_json::from_str(&page_json).map_err(err)?;
    kritzel_core::cover_tools::cover_selection(&page.elements, &ids, &id, w, h, color)
        .map(|c| serde_json::to_string(&c).map_err(err))
        .transpose()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exported_study_and_drag_objects_share_state_without_changing_saved_learning_data() {
        let study = StudyDocument::from_json(r#"{"v":1,"future":true,"pages":{}}"#.into()).unwrap();
        let drag = CoverDrag::begin("[]".into(), None, 10., 10., 100., 100., 30., -1).unwrap();
        drag.update(80., 50.).unwrap();
        assert_eq!(drag.coordinates().unwrap().w, 70.);
        let edit = drag.finish("cover".into(), false).unwrap().unwrap();
        assert!(drag.update(90., 50.).is_err());
        study.apply_json("p".into(), edit).unwrap();
        let before = study.json().unwrap();
        study.set_active(true);
        study.reveal_all();
        assert_eq!(study.revealed_ids(), vec!["cover"]);
        assert_eq!(study.hit("p".into(), 20., 20., 0.), Some("cover".into()));
        assert_eq!(study.json().unwrap(), before);
        let future = StudyDocument::from_json(r#"{"v":2,"pages":{}}"#.into()).unwrap();
        assert!(future
            .set_covers_json(
                "p".into(),
                r#"[{"id":"x","x":0,"y":0,"w":12,"h":12}]"#.into()
            )
            .is_err());
    }
}
