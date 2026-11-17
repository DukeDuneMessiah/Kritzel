//! Android and iOS can use the same hold timer and the same shape recognition.
use super::*;

#[uniffi::export]
pub fn adjust_held_shapes_json(
    shapes_json: String,
    start: Vec<f64>,
    current: Vec<f64>,
    zoom: f64,
) -> Result<String, KritzelError> {
    let [sx, sy] = start.as_slice() else {
        return Err(err("Zwei Startkoordinaten erwartet."));
    };
    let [x, y] = current.as_slice() else {
        return Err(err("Zwei aktuelle Koordinaten erwartet."));
    };
    let shapes: Vec<Element> = serde_json::from_str(&shapes_json).map_err(err)?;
    let adjustment = kritzel_core::shape_hold::Adjustment::new(&shapes, (*sx, *sy), zoom);
    let preview = match adjustment {
        Some(mut adjustment) => adjustment.preview(&shapes, (*x, *y)).map_err(err)?,
        None => shapes,
    };
    serde_json::to_string(&preview).map_err(err)
}

#[uniffi::export]
pub fn shape_outline_json(shape_json: String) -> Result<Vec<f64>, KritzelError> {
    let shape = serde_json::from_str(&shape_json).map_err(err)?;
    Ok(kritzel_core::geom::shape_outline(&shape))
}

#[derive(uniffi::Object, Default)]
pub struct DrawAndHold {
    inner: Mutex<kritzel_core::shape_hold::ShapeHold>,
}

#[uniffi::export]
impl DrawAndHold {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn moved(&self, now_ms: u64, screen_x: f64, screen_y: f64) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .moved(now_ms, screen_x, screen_y);
    }

    pub fn deadline(&self) -> Option<u64> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .deadline()
    }

    pub fn tick_json(&self, now_ms: u64, stroke_points: Vec<f64>) -> Option<String> {
        let result = self
            .inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tick(now_ms, &stroke_points)?;
        serde_json::to_string(&result).ok()
    }

    pub fn cancel(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .cancel();
    }
}
