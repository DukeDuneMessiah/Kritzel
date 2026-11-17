use std::sync::{Arc, Mutex};

#[uniffi::export]
pub fn ink_alignment_json(
    page_json: String,
    ids: Vec<String>,
    degrees: Option<f64>,
) -> Result<String, super::KritzelError> {
    let page: kritzel_core::Page = serde_json::from_str(&page_json).map_err(super::err)?;
    let alignment = kritzel_core::ink_alignment::InkAlignment::for_selection(&page.elements, &ids)
        .ok_or_else(|| super::err("Zum Ausrichten nur Handschrift auswählen."))?;
    let selected: std::collections::HashSet<_> = ids.iter().map(String::as_str).collect();
    let original: Vec<_> = page
        .elements
        .into_iter()
        .filter(|e| e.id().is_some_and(|id| selected.contains(id)))
        .collect();
    let preview = alignment
        .preview(&original, degrees.or(alignment.suggestion).unwrap_or(0.0))
        .map_err(super::err)?;
    Ok(serde_json::json!({"alignment":alignment,"preview":preview}).to_string())
}

/// xy pairs, edge coverage and triangle indices; color/clipping stay with the renderer.
#[derive(uniffi::Record)]
pub struct InkMesh {
    pub positions: Vec<f32>,
    pub coverage: Vec<f32>,
    pub indices: Vec<u32>,
}
impl From<kritzel_core::ink_geometry::Geometry> for InkMesh {
    fn from(geometry: kritzel_core::ink_geometry::Geometry) -> Self {
        Self {
            positions: geometry.positions.into_iter().flatten().collect(),
            coverage: geometry.coverage,
            indices: geometry.indices,
        }
    }
}
#[derive(uniffi::Record)]
pub struct InkMeshUpdate {
    pub prefix: Vec<InkMesh>,
    pub tail: InkMesh,
    pub confirmed_segments: u32,
}

/// Prepared mobile geometry bridge; no Kotlin/Swift renderer integration yet.
#[derive(uniffi::Object, Default)]
pub struct WetInkGeometry {
    inner: Mutex<kritzel_core::ink_geometry::StrokeTessellator>,
}
#[uniffi::export]
impl WetInkGeometry {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    /// Position and half pressure width in shared render coordinates.
    pub fn push(&self, x: f32, y: f32, radius: f32) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(kritzel_core::ink_geometry::Point::new(x, y, radius))
    }
    /// Append the prefix once, replace the previous tail. Never writes into the document.
    pub fn take_update(&self) -> InkMeshUpdate {
        let update = self
            .inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take_update();
        InkMeshUpdate {
            prefix: update.prefix.into_iter().map(Into::into).collect(),
            tail: update.tail.into(),
            confirmed_segments: update.confirmed_segments,
        }
    }
    pub fn reset(&self) {
        *self.inner.lock().unwrap_or_else(|p| p.into_inner()) = Default::default();
    }
}

#[uniffi::export]
pub fn ink_width_factor(pen: String, pressure: f32) -> f32 {
    kritzel_core::ink_geometry::width_factor(&pen, pressure)
}

#[derive(uniffi::Record)]
pub struct InkPrediction {
    pub dx: f64,
    pub dy: f64,
    pub horizon_ms: f64,
}

/// Android/iOS interface ready; the Kotlin editor still uses AndroidX.
#[derive(uniffi::Object)]
pub struct InkPredictor {
    inner: Mutex<kritzel_core::predict::PenPredictor>,
}

impl InkPredictor {
    fn with<T>(&self, f: impl FnOnce(&mut kritzel_core::predict::PenPredictor) -> T) -> T {
        f(&mut self.inner.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

#[uniffi::export]
impl InkPredictor {
    #[uniffi::constructor]
    pub fn new(mm_per_unit: f64) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(kritzel_core::predict::PenPredictor::new(mm_per_unit)),
        })
    }
    pub fn begin_stroke(&self) {
        self.with(|p| p.begin_stroke());
    }
    pub fn begin_stroke_at(&self, time_ms: f64) {
        self.with(|p| p.begin_stroke_at(time_ms));
    }
    pub fn push(&self, dt_ms: f64, x: f64, y: f64) {
        self.with(|p| p.push(dt_ms, x, y));
    }
    pub fn push_sample(&self, dt_ms: f64, x: f64, y: f64, pressure: f64) {
        self.with(|p| p.push_sample(dt_ms, x, y, pressure));
    }
    pub fn end_stroke(&self) {
        self.with(|p| p.end_stroke());
    }
    pub fn end_stroke_at(&self, time_ms: f64) {
        self.with(|p| p.end_stroke_at(time_ms));
    }
    pub fn cancel(&self) {
        self.with(|p| p.cancel());
    }
    pub fn prediction(&self, cap_ms: f64) -> InkPrediction {
        self.with(|p| {
            let p = p.prediction(cap_ms);
            InkPrediction {
                dx: p.dx,
                dy: p.dy,
                horizon_ms: p.horizon_ms,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_geometry_exports_prefix_once_and_reset_removes_it() {
        let geometry = WetInkGeometry::new();
        for i in 0..500 {
            geometry.push(i as f32 * 4., (i as f32 * 0.2).sin() * 10., 2.);
        }
        let first = geometry.take_update();
        assert!(!first.prefix.is_empty());
        assert_eq!(first.tail.positions.len(), first.tail.coverage.len() * 2);
        let next = geometry.take_update();
        assert!(next.prefix.is_empty());
        assert_eq!(first.tail.positions, next.tail.positions);
        geometry.reset();
        assert!(geometry.take_update().tail.positions.is_empty());
    }
    #[test]
    fn ffi_lifecycle_uses_the_common_predictor_without_persisting_a_tail() {
        let p = InkPredictor::new(1.);
        p.begin_stroke();
        for i in 0..60 {
            p.push(7.5, i as f64 * 1.5, 0.);
        }
        assert!(p.prediction(70.).horizon_ms > 50.);
        p.end_stroke();
        assert_eq!(p.prediction(70.).dx, 0.);
        p.begin_stroke();
        p.push(0., 500., 500.);
        assert_eq!(p.prediction(70.).horizon_ms, 0.);
        p.cancel();
    }
}
