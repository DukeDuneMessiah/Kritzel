//! Endless page settings and output frame, compatible with web format.ts.
use crate::{
    geom::Bounds,
    model::{DocMeta, Element, Extra, PageRef},
    sidecar::PageStore,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasMode {
    OneNote,
    #[default]
    #[serde(other)]
    Free,
}

const NOTEBOOK_MODE: &str = "endlessCanvasMode";

impl CanvasMode {
    /// Unknown modes are kept in the metadata when reading.
    pub fn notebook_override(meta: &DocMeta) -> Option<Self> {
        match meta.extra.get(NOTEBOOK_MODE).and_then(Value::as_str) {
            Some("oneNote") => Some(Self::OneNote),
            Some("free") => Some(Self::Free),
            _ => None,
        }
    }

    pub fn set_notebook_override(meta: &mut DocMeta, mode: Option<Self>) -> bool {
        let value = mode.map(|mode| match mode {
            Self::OneNote => Value::from("oneNote"),
            Self::Free => Value::from("free"),
        });
        if meta.extra.get(NOTEBOOK_MODE) == value.as_ref() {
            return false;
        }
        if let Some(value) = value {
            meta.extra.insert(NOTEBOOK_MODE.into(), value);
        } else {
            meta.extra.remove(NOTEBOOK_MODE);
        }
        true
    }
}

pub fn content_bounds<'a>(
    elements: impl IntoIterator<Item = &'a Element>,
    frames: &[Frame],
) -> Option<Bounds> {
    elements
        .into_iter()
        .filter_map(crate::selection::bounds)
        .chain(frames.iter().map(Frame::bounds).filter(Bounds::is_valid))
        .reduce(Bounds::union)
}

/// View parameters for "Inhalt anzeigen" (show content), relative to the top left corner of the viewport.
pub fn fit_content(
    bounds: Bounds,
    viewport: [f64; 2],
    mode: CanvasMode,
) -> Option<(f64, [f64; 2])> {
    if !bounds.is_valid() || viewport.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    let [w, h] = viewport;
    let padded = |dimension: f64| (dimension - 48.0).max(1.0);
    let zoom = (padded(w) / (bounds.r - bounds.l).max(1.0))
        .min(padded(h) / (bounds.b - bounds.t).max(1.0))
        .clamp(0.1, 1.0);
    let (cx, cy) = bounds.center();
    let (mut x, mut y) = (w / 2.0 - cx * zoom, h / 2.0 - cy * zoom);
    if mode == CanvasMode::OneNote {
        let mut edge = CanvasEdge::default();
        edge.include(bounds);
        (x, y) = edge.clamp_offset(zoom, x, y);
    }
    Some((zoom, [x, y]))
}

/// Left and top camera limit in page coordinates. Older content stays reachable.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasEdge {
    pub left: f64,
    pub top: f64,
}

const OVERSCROLL_LIMIT: f64 = 80.0;

impl CanvasEdge {
    pub fn for_page<'a>(elements: impl IntoIterator<Item = &'a Element>, frames: &[Frame]) -> Self {
        let mut edge = Self::default();
        if let Some(bounds) = content_bounds(elements, frames) {
            edge.include(bounds);
        }
        edge
    }

    pub fn include(&mut self, bounds: Bounds) {
        if bounds.is_valid() {
            self.left = self.left.min(bounds.l.floor());
            self.top = self.top.min(bounds.t.floor());
        }
    }

    pub fn include_element(&mut self, element: &Element) {
        if let Some(bounds) = crate::selection::bounds(element) {
            self.include(bounds);
        }
    }

    /// Offset of the page origin relative to the top left corner of the viewport.
    pub fn clamp_offset(self, zoom: f64, x: f64, y: f64) -> (f64, f64) {
        (x.min(-self.left * zoom), y.min(-self.top * zoom))
    }

    /// Screen-space rubber band on the top and left edges. The other edges stay open.
    pub fn pan(self, zoom: f64, offset: [f64; 2], delta: [f64; 2]) -> [f64; 2] {
        let edges = [-self.left * zoom, -self.top * zoom];
        std::array::from_fn(|i| {
            let current = offset[i] - edges[i];
            // Undo the resistance before applying the next delta, so small events
            // have the same effect as one large event and reversing stays smooth.
            let raw = if current > 0.0 {
                current * OVERSCROLL_LIMIT / (OVERSCROLL_LIMIT - current).max(1.0)
            } else {
                current
            };
            let next = (raw + delta[i]).min(4.0 * OVERSCROLL_LIMIT);
            let resisted = if next > 0.0 {
                next * OVERSCROLL_LIMIT / (OVERSCROLL_LIMIT + next)
            } else {
                next
            };
            edges[i] + resisted
        })
    }

    pub fn settle(self, zoom: f64, offset: [f64; 2], seconds: f64) -> [f64; 2] {
        let (x, y) = self.clamp_offset(zoom, offset[0], offset[1]);
        let target = [x, y];
        let decay = (-18.0 * seconds.clamp(0.0, 0.1)).exp();
        std::array::from_fn(|i| {
            let excess = (offset[i] - target[i]) * decay;
            target[i] + if excess < 0.25 { 0.0 } else { excess }
        })
    }
}

#[cfg(test)]
#[test]
fn elastic_top_left_pan_reverses_and_settles_without_bounding_the_other_edges() {
    let edge = CanvasEdge {
        left: -20.0,
        top: 0.0,
    };
    let offset = [40.0, -500.0];
    let once = edge.pan(2.0, offset, [80.0, -500.0]);
    let twice = edge.pan(2.0, edge.pan(2.0, offset, [40.0, -250.0]), [40.0, -250.0]);
    assert_eq!(once, [80.0, -1000.0]);
    assert_eq!(once, twice);
    assert_eq!(edge.pan(2.0, once, [-90.0, 0.0]), [30.0, -1000.0]);
    let first = edge.settle(2.0, once, 0.016);
    assert!((40.0..80.0).contains(&first[0]));
    let resting = (0..40).fold(first, |position, _| edge.settle(2.0, position, 0.016));
    assert_eq!(resting, [40.0, -1000.0]);
}

pub fn new_page(id: String) -> PageRef {
    PageRef {
        id,
        w: 595.0,
        h: 842.0,
        tpl: Config::default().bg,
        endless: Some(true),
        extra: Extra::default(),
    }
}

pub fn single_canvas(meta: &DocMeta) -> bool {
    matches!(meta.pages.as_slice(), [page] if page.endless == Some(true))
}

pub fn can_add_paper(meta: &DocMeta) -> bool {
    !meta.pages.iter().any(|page| page.endless == Some(true))
}

pub fn can_convert_to_canvas(meta: &DocMeta) -> bool {
    matches!(meta.pages.as_slice(), [page] if page.endless != Some(true) && !page.extra.contains_key("src"))
}

pub fn convert_to_canvas(meta: &mut DocMeta, mode: CanvasMode) -> Result<(), String> {
    if !can_convert_to_canvas(meta) {
        return Err(
            "Nur ein Heft mit einer einzelnen Seite ohne PDF kann zum Endlosheft werden.".into(),
        );
    }
    meta.pages[0].endless = Some(true);
    CanvasMode::set_notebook_override(meta, Some(mode));
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub id: String,
    #[serde(serialize_with = "crate::num::f64")]
    pub x: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub y: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub w: f64,
    #[serde(serialize_with = "crate::num::f64")]
    pub h: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fmt: Option<String>,
    #[serde(serialize_with = "crate::num::f64")]
    pub n: f64,
    #[serde(flatten)]
    pub extra: Extra,
}
impl Frame {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && [
                self.x,
                self.y,
                self.w,
                self.h,
                self.n,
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
}
fn parse_frame(value: &Value, fallback: f64) -> Option<Frame> {
    let mut value = value.clone();
    let obj = value.as_object_mut()?;
    if obj.get("n").and_then(Value::as_f64).is_none() {
        obj.insert("n".into(), fallback.into());
    }
    serde_json::from_value::<Frame>(value)
        .ok()
        .filter(Frame::valid)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub origin: [f64; 2],
    pub bg: String,
    pub frames: Vec<Frame>,
    pub show: bool,
    /// Paper color as 0xRRGGBB; `None` is white. In `endless.json` as `"paper": "#rrggbb"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<u32>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            origin: [0.0, 0.0],
            bg: "GRID".into(),
            frames: vec![],
            show: false,
            paper: None,
        }
    }
}

/// Suggested paper colors for endless surfaces (0xRRGGBB, name).
pub const PAPER_COLORS: [(u32, &str); 9] = [
    (0xFFFFFF, "Weiss"),
    (0xFBF6E9, "Creme"),
    (0xEEF0F3, "Hellgrau"),
    (0xE6F4EA, "Mint"),
    (0xE7F0FB, "Himmelblau"),
    (0x2B2F36, "Schiefer"),
    (0x1F3A2E, "Tafelgrün"),
    (crate::paper::BLUEPRINT_PAPER, "Blaupause"),
    (0x111214, "Schwarz"),
];

/// Is the paper dark? Then lines and dots need a light color.
pub fn dark_paper(paper: Option<u32>) -> bool {
    let c = paper.unwrap_or(0xFFFFFF);
    let l = 0.299 * ((c >> 16) & 255) as f64
        + 0.587 * ((c >> 8) & 255) as f64
        + 0.114 * (c & 255) as f64;
    l < 128.0
}

/// Changes the template and paper color of an endless surface. Origin, frame and visibility stay.
/// White is stored as "no own color".
pub fn with_paper(mut config: Config, bg: &str, paper: Option<u32>) -> Result<Config, String> {
    if !crate::page_template::TEMPLATES.contains(&bg) {
        return Err(format!("Unbekannte Papiervorlage „{bg}“."));
    }
    if paper.is_some_and(|c| c > 0xFFFFFF) {
        return Err("Ungültige Papierfarbe.".into());
    }
    config.bg = bg.into();
    config.paper = paper.filter(|&c| c != 0xFFFFFF);
    Ok(config)
}

fn parse_paper(value: &Value) -> Option<u32> {
    let text = value.as_str()?.strip_prefix('#')?;
    if text.len() != 6 {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}
#[derive(Clone, Debug, Default)]
pub struct EndlessData {
    store: PageStore,
}
impl EndlessData {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self {
            store: PageStore::read(bytes)?,
        })
    }
    pub fn write(&self) -> Result<Vec<u8>, String> {
        self.store.write()
    }
    pub fn config(&self, page: &str) -> Config {
        self.stored_config(page).unwrap_or_default()
    }
    pub fn stored_config(&self, page: &str) -> Option<Config> {
        let value = self.store.page(page)?.as_object()?;
        let mut result = Config::default();
        if let Some(origin) = value.get("origin").and_then(Value::as_array) {
            if origin.len() >= 2 {
                if let (Some(x), Some(y)) = (origin[0].as_f64(), origin[1].as_f64()) {
                    result.origin = [x, y];
                }
            }
        }
        if let Some(bg) = value.get("bg").and_then(Value::as_str) {
            result.bg = bg.into();
        }
        result.show = value.get("show").and_then(Value::as_bool) == Some(true);
        result.paper = value.get("paper").and_then(parse_paper);
        if let Some(frames) = value.get("frames").and_then(Value::as_array) {
            for frame in frames {
                if let Some(frame) = parse_frame(frame, result.frames.len() as f64 + 1.0) {
                    result.frames.push(frame);
                }
            }
        }
        Some(result)
    }
    pub fn set_config(&mut self, page: &str, config: Config) -> Result<(), String> {
        if config.origin.iter().any(|v| !v.is_finite()) || config.frames.iter().any(|f| !f.valid())
        {
            return Err("Ungültige Endlosblatt-Einstellungen.".into());
        }
        let mut ids = std::collections::HashSet::new();
        if config.frames.iter().any(|f| !ids.insert(&f.id)) {
            return Err("Doppelte Rahmenkennung.".into());
        }
        self.store.edit(page, |old| {
            let mut object = match old {
                Some(v) => v
                    .as_object()
                    .cloned()
                    .ok_or("Beschädigte Endlosblatt-Seite.")?,
                None => Default::default(),
            };
            let previous = match object.get("frames") {
                Some(v) => v.as_array().cloned().ok_or("Beschädigte Rahmenliste.")?,
                None => vec![],
            };
            let mut frames = vec![];
            for frame in &config.frames {
                let mut base = previous
                    .iter()
                    .find(|v| v.get("id").and_then(Value::as_str) == Some(&frame.id))
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                base.extend(
                    serde_json::to_value(frame)
                        .map_err(|e| e.to_string())?
                        .as_object()
                        .ok_or("Ungültiger Rahmen.")?
                        .clone(),
                );
                frames.push(Value::Object(base));
            }
            // Unknown/invalid records are kept for newer program versions.
            frames.extend(
                previous
                    .into_iter()
                    .filter(|f| parse_frame(f, 1.0).is_none()),
            );
            object.insert("origin".into(), json!(config.origin));
            object.insert("bg".into(), config.bg.clone().into());
            object.insert("frames".into(), frames.into());
            object.insert("show".into(), config.show.into());
            match config.paper {
                Some(color) => {
                    object.insert("paper".into(), format!("#{:06x}", color & 0xFF_FFFF).into());
                }
                None => {
                    object.remove("paper");
                }
            }
            Ok(Some(object.into()))
        })
    }
    pub fn export_frames(&self, page: &str) -> Vec<Frame> {
        let mut frames = self.config(page).frames;
        frames.sort_by(|a, b| a.n.total_cmp(&b.n));
        frames
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;

    #[test]
    fn paper_color_and_template_round_trip_and_keep_frames_and_unknown_fields() {
        let raw = br#"{"v":1,"future":"bleibt","pages":{"ep1":{"origin":[0,0],"bg":"GRID","show":true,"frames":[{"id":"f1","x":0,"y":0,"w":595,"h":842,"fmt":"A4h","n":1}],"extra":7}}}"#;
        let mut data = EndlessData::read(raw).unwrap();
        let before = data.config("ep1");
        let next = with_paper(before.clone(), "DOTS", Some(0x1F3A2E)).unwrap();
        data.set_config("ep1", next).unwrap();
        let reread = EndlessData::read(&data.write().unwrap()).unwrap();
        let config = reread.config("ep1");
        assert_eq!(config.bg, "DOTS");
        assert_eq!(config.paper, Some(0x1F3A2E));
        assert_eq!(config.frames, before.frames);
        assert!(config.show);
        let text = String::from_utf8(reread.write().unwrap()).unwrap();
        assert!(text.contains("\"paper\":\"#1f3a2e\""), "{text}");
        assert!(text.contains("\"extra\":7") && text.contains("\"future\":\"bleibt\""));
        // Going back to white removes the color again.
        let mut data = reread;
        let white = with_paper(config, "BLANK", Some(0xFFFFFF)).unwrap();
        assert_eq!(white.paper, None);
        data.set_config("ep1", white).unwrap();
        assert!(!String::from_utf8(data.write().unwrap())
            .unwrap()
            .contains("paper"));
    }

    #[test]
    fn paper_rejects_unknown_templates_and_tells_dark_from_light() {
        assert!(with_paper(Config::default(), "MUSIC", None).is_err());
        assert!(with_paper(Config::default(), "GRID", Some(0x1_000000)).is_err());
        assert!(dark_paper(Some(0x111214)) && dark_paper(Some(0x2B2F36)));
        assert!(!dark_paper(None) && !dark_paper(Some(0xFBF6E9)));
    }

    #[test]
    fn one_note_edge_respects_legacy_content_and_frames_at_every_zoom() {
        let element = serde_json::from_value::<Element>(json!({
            "t": "i", "id": "legacy", "x": -52.5, "y": 11, "w": 20, "h": 20, "file": "img"
        }))
        .unwrap();
        let frame = parse_frame(&json!({"id":"frame","x":9,"y":-19,"w":400,"h":500}), 1.0).unwrap();
        let edge = CanvasEdge::for_page([&element], &[frame]);
        assert_eq!(
            edge,
            CanvasEdge {
                left: -53.0,
                top: -19.0
            }
        );
        assert_eq!(edge.clamp_offset(2.0, 150.0, 50.0), (106.0, 38.0));
        assert_eq!(
            edge.clamp_offset(0.25, -10_000.0, -20_000.0),
            (-10_000.0, -20_000.0)
        );
        assert_eq!(
            CanvasEdge::default().clamp_offset(1.0, 42.0, 1.0),
            (0.0, 0.0)
        );
    }

    #[test]
    fn old_settings_are_free_and_new_endless_page_survives_archive_roundtrip() {
        let settings: crate::settings::Settings =
            serde_json::from_value(json!({"smoothing":2})).unwrap();
        assert_eq!(settings.endless_canvas_mode, CanvasMode::Free);
        assert!(!settings.new_notes_endless);
        let settings: crate::settings::Settings = serde_json::from_value(json!({
            "endlessCanvasMode":"oneNote", "newNotesEndless":true
        }))
        .unwrap();
        assert_eq!(settings.endless_canvas_mode, CanvasMode::OneNote);
        assert_eq!(
            serde_json::to_value(settings).unwrap()["endlessCanvasMode"],
            "oneNote"
        );
        let mut meta: crate::DocMeta =
            serde_json::from_value(json!({"id":"n","title":"Notiz"})).unwrap();
        meta.pages.push(new_page("p".into()));
        let reopened =
            crate::KritzelFile::read(&crate::KritzelFile::new(meta).write().unwrap()).unwrap();
        assert_eq!(reopened.meta.pages[0].endless, Some(true));
        assert_eq!(reopened.meta.pages[0].tpl, "GRID");
    }

    #[test]
    fn notebook_override_survives_archive_and_fit_reaches_distant_ink() {
        let mut meta: crate::DocMeta =
            serde_json::from_value(json!({"id":"n","title":"Notiz"})).unwrap();
        meta.pages.push(new_page("p".into()));
        assert_eq!(CanvasMode::notebook_override(&meta), None);
        assert!(CanvasMode::set_notebook_override(
            &mut meta,
            Some(CanvasMode::OneNote)
        ));
        assert!(!CanvasMode::set_notebook_override(
            &mut meta,
            Some(CanvasMode::OneNote)
        ));
        let mut reopened =
            crate::KritzelFile::read(&crate::KritzelFile::new(meta).write().unwrap()).unwrap();
        assert_eq!(
            CanvasMode::notebook_override(&reopened.meta),
            Some(CanvasMode::OneNote)
        );
        assert!(CanvasMode::set_notebook_override(&mut reopened.meta, None));
        assert_eq!(CanvasMode::notebook_override(&reopened.meta), None);
        let bounds = Bounds {
            l: 6000.0,
            t: 7000.0,
            r: 6400.0,
            b: 7140.0,
        };
        let (zoom, [x, y]) = fit_content(bounds, [500.0, 400.0], CanvasMode::OneNote).unwrap();
        assert_eq!((zoom, x, y), (1.0, -5950.0, -6870.0));
        let bounds = Bounds {
            l: -90.0,
            t: -40.0,
            r: 100.0,
            b: 100.0,
        };
        let (_, offset) = fit_content(bounds, [500.0, 400.0], CanvasMode::OneNote).unwrap();
        assert_eq!(offset, [90.0, 40.0]);
    }
}
