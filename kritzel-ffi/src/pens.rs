//! Prepared mobile hosts use the same favorite and button rules.
use super::*;
#[uniffi::export]
pub fn pen_palette_json(
    settings_json: String,
    request_json: String,
) -> Result<String, KritzelError> {
    kritzel_core::palette::command_json(&settings_json, &request_json).map_err(err)
}
#[uniffi::export]
pub fn pen_presets_json(
    settings_json: String,
    request_json: String,
) -> Result<String, KritzelError> {
    kritzel_core::pen_presets::command_json(&settings_json, &request_json).map_err(err)
}
/// Pen sets (any number, named): list, create, from template, rename, duplicate, reorder, delete,
/// select. Contract in `kritzel_core::pen_sets::command_json`.
#[uniffi::export]
pub fn pen_sets_json(settings_json: String, request_json: String) -> Result<String, KritzelError> {
    kritzel_core::pen_sets::command_json(&settings_json, &request_json).map_err(err)
}
/// Share pen looks (F03): favorites set (JSON list k/c/w) as an exchange file.
#[uniffi::export]
pub fn pen_looks_export_json(presets_json: String) -> Result<String, KritzelError> {
    let presets: Vec<kritzel_core::pen_presets::Preset> =
        serde_json::from_str(&presets_json).map_err(err)?;
    Ok(kritzel_core::pen_presets::export_json(&presets))
}
/// Reads a pen look file strictly and returns the pens as a JSON list (k/c/w, optional n).
#[uniffi::export]
pub fn pen_looks_import_json(look_json: String) -> Result<String, KritzelError> {
    let presets = kritzel_core::pen_presets::import_json(&look_json).map_err(err)?;
    serde_json::to_string(&presets).map_err(err)
}
#[uniffi::export]
pub fn pen_action_catalog_json() -> String {
    serde_json::json!(kritzel_core::pen_shortcuts::ACTIONS).to_string()
}
#[derive(uniffi::Object, Default)]
pub struct PenSignals {
    inner: Mutex<kritzel_core::pen_shortcuts::SignalRouter>,
}

#[derive(uniffi::Object, Default)]
pub struct PenTipGestures {
    inner: Mutex<kritzel_core::tip_gestures::TipGestures>,
}
#[uniffi::export]
impl PenTipGestures {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn begin(&self, now_ms: u64, x: f64, y: f64, stylus: bool, tool_eligible: bool) {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).begin(
            now_ms,
            x,
            y,
            stylus,
            tool_eligible,
        );
    }
    pub fn moved(&self, x: f64, y: f64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .moved(x, y)
    }
    pub fn can_continue(&self, now_ms: u64, x: f64, y: f64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .can_continue(now_ms, x, y)
    }
    pub fn release(
        &self,
        now_ms: u64,
        x: f64,
        y: f64,
        double_enabled: bool,
        triple_enabled: bool,
    ) -> String {
        serde_json::json!(self
            .inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .release(now_ms, x, y, double_enabled, triple_enabled))
        .to_string()
    }
    pub fn cancel(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .cancel();
    }
}
#[uniffi::export]
impl PenSignals {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn configure(&self, settings_json: String) -> Result<String, KritzelError> {
        let settings = serde_json::from_str(&settings_json).map_err(err)?;
        serde_json::to_string(
            &self
                .inner
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .configure(&settings),
        )
        .map_err(err)
    }
    pub fn emit(&self, signal: String, down: bool, now_ms: u64) -> String {
        serde_json::json!(self
            .inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .emit(&signal, down, now_ms))
        .to_string()
    }
    pub fn tick(&self, now_ms: u64) -> String {
        serde_json::json!(self
            .inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tick(now_ms))
        .to_string()
    }
    pub fn deadline(&self) -> Option<u64> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .deadline()
    }
    pub fn is_mapped(&self, signal: String) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_mapped(&signal)
    }
    pub fn cancel(&self) -> String {
        serde_json::json!(self
            .inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .cancel())
        .to_string()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_bindings_use_core_defaults_hold_and_preset_roundtrip() {
        let router = PenSignals::new();
        router.configure("{}".into()).unwrap();
        assert!(router.is_mapped("BTN:PRIMARY".into()));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&router.emit("BTN:PRIMARY".into(), true, 0))
                .unwrap()[0]["held"],
            true
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&router.cancel()).unwrap()[0]["held"],
            false
        );
        let result = pen_presets_json(
            "{}".into(),
            r#"{"op":"add","set":1,"preset":{"k":"PENCIL","c":-1,"w":2}}"#.into(),
        )
        .unwrap();
        let result: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(result["presets"][0]["k"], "PENCIL");
        assert_eq!(result["changed"], true);
        let result = pen_presets_json(
            result["settings"].to_string(),
            r#"{"op":"read","set":1}"#.into(),
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&result).unwrap()["presets"][0]["w"],
            2.0
        );
    }
}
