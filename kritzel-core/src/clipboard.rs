//! Transfers a selection between pages and notebooks, including the image files it uses.
use crate::{
    model::Element,
    selection::{transform, Scene, Transform},
    study::Cover,
    KritzelFile,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Clipboard {
    pub elements: Vec<Element>,
    pub images: BTreeMap<String, Vec<u8>>,
    /// Study tape in the selection (user wish 2026-12-12); pasted into the target page's covers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<Cover>,
}
impl Clipboard {
    pub fn capture(file: &KritzelFile, page_id: &str, ids: &[String]) -> Result<Self, String> {
        let page = file.pages.get(page_id).ok_or("Seite nicht gefunden.")?;
        let mut targets: HashSet<String> = ids.iter().cloned().collect();
        for diagram in page.elements.iter().filter_map(|e| match e {
            Element::Diagram(g) if ids.contains(&g.id) => Some(g),
            _ => None,
        }) {
            for element in &page.elements {
                if crate::selection::diagram_contains(diagram, element) {
                    if let Some(id) = element.id() {
                        targets.insert(id.to_owned());
                    }
                }
            }
            targets.extend(crate::selection::tip_riders(diagram, &page.elements));
        }
        let mut result = Self {
            elements: page
                .elements
                .iter()
                .filter(|e| e.id().is_some_and(|id| targets.contains(id)))
                .cloned()
                .collect(),
            images: BTreeMap::new(),
            // Damaged tape data does not stop copying the ink.
            covers: file
                .study_data()
                .map(|study| {
                    study
                        .covers(page_id)
                        .into_iter()
                        .filter(|c| targets.contains(&c.id))
                        .collect()
                })
                .unwrap_or_default(),
        };
        for element in &result.elements {
            if let Element::Image(image) = element {
                let bytes = file
                    .entry(&format!("images/{}", image.file))
                    .ok_or("Eine Bilddatei der Auswahl fehlt.")?;
                result.images.insert(image.file.clone(), bytes.to_vec());
                // Take along the original and the cut-out version of a clip so the background stays switchable
                // in the copy as well.
                for field in [crate::clip::ORIGINAL, crate::clip::FREE] {
                    let name = image.extra.get(field).and_then(serde_json::Value::as_str);
                    if let Some(name) = name {
                        if let Some(bytes) = file.entry(&format!("images/{name}")) {
                            result.images.insert(name.to_string(), bytes.to_vec());
                        }
                    }
                }
            }
        }
        // An empty selection is a valid, empty clipboard.
        result.elements.shrink_to_fit();
        Ok(result)
    }
    pub fn paste(
        &self,
        file: &mut KritzelFile,
        page_id: &str,
        center: (f64, f64),
        namespace: &str,
    ) -> Result<Vec<String>, String> {
        if self.elements.is_empty() && self.covers.is_empty() {
            return Ok(vec![]);
        }
        if namespace.is_empty()
            || namespace.len() > 100
            || namespace
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && b != b'-' && b != b'_')
            || !center.0.is_finite()
            || !center.1.is_finite()
        {
            return Err("Ungültige Einfügeposition oder Kennung.".into());
        }
        let page = file
            .meta
            .pages
            .iter()
            .find(|p| p.id == page_id)
            .ok_or("Seite nicht gefunden.")?;
        if !file.pages.contains_key(page_id)
            || !page.w.is_finite()
            || !page.h.is_finite()
            || page.w <= 0.0
            || page.h <= 0.0
        {
            return Err("Ungültige Zielseite.".into());
        }
        let scene = Scene::new(self.elements.clone());
        let selected: Vec<_> = self
            .elements
            .iter()
            .filter_map(Element::id)
            .map(str::to_owned)
            .collect();
        let bounds = scene
            .bounds(&selected)
            .into_iter()
            .chain(self.covers.iter().filter(|c| c.valid()).map(Cover::bounds))
            .reduce(crate::geom::Bounds::union)
            .ok_or("Auswahl hat keinen gültigen Rahmen.")?;
        let (cx, cy) = bounds.center();
        let fit = (0.9 * page.w / (bounds.r - bounds.l).max(1.0))
            .min(0.9 * page.h / (bounds.b - bounds.t).max(1.0))
            .min(1.0);
        let center = if page.endless == Some(true) {
            center
        } else {
            (center.0.clamp(0.0, page.w), center.1.clamp(0.0, page.h))
        };
        let tf = Transform {
            anchor_x: cx,
            anchor_y: cy,
            scale: fit,
            dx: center.0 - cx,
            dy: center.1 - cy,
            ..Default::default()
        };
        let used: HashSet<_> = file
            .pages
            .values()
            .flat_map(|p| p.elements.iter().filter_map(Element::id))
            .collect();
        let mut elements = Vec::with_capacity(self.elements.len());
        let mut assets = BTreeMap::new();
        let mut ids = Vec::new();
        let mut image_names = BTreeMap::new();
        for (index, element) in self.elements.iter().enumerate() {
            let id = format!("{namespace}-e{index}");
            if used.contains(id.as_str()) {
                return Err("Einfügekennung ist bereits vorhanden.".into());
            }
            let mut copy = transform(element, tf)?;
            copy.set_id(id.clone());
            if let Element::Image(image) = &mut copy {
                if !image_names.contains_key(&image.file) {
                    let bytes = self
                        .images
                        .get(&image.file)
                        .ok_or("Bilddatei fehlt in der Zwischenablage.")?;
                    let extension = image
                        .file
                        .rsplit_once('.')
                        .map(|(_, e)| e)
                        .filter(|e| {
                            !e.is_empty()
                                && e.len() <= 8
                                && e.bytes().all(|b| b.is_ascii_alphanumeric())
                        })
                        .unwrap_or("bin");
                    let name = format!("{namespace}-img{}.{}", image_names.len(), extension);
                    let path = format!("images/{name}");
                    if file.entry(&path).is_some() {
                        return Err("Einfüge-Bilddatei existiert bereits.".into());
                    }
                    image_names.insert(image.file.clone(), name.clone());
                    assets.insert(path, bytes.clone());
                }
                image.file = image_names[&image.file].clone();
                // The original and the cut-out version of a clip (switchable background) come along and are
                // renamed too. If the original is missing, the image is an ordinary image; if only the cut-out
                // version is missing, it is recomputed on the next removal.
                for field in [crate::clip::ORIGINAL, crate::clip::FREE] {
                    let Some(source) = image
                        .extra
                        .get(field)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                    else {
                        continue;
                    };
                    match self.images.get(&source) {
                        Some(bytes) => {
                            if !image_names.contains_key(&source) {
                                let name = format!("{namespace}-img{}.png", image_names.len());
                                let path = format!("images/{name}");
                                if file.entry(&path).is_some() {
                                    return Err("Einfüge-Bilddatei existiert bereits.".into());
                                }
                                image_names.insert(source.clone(), name);
                                assets.insert(path, bytes.clone());
                            }
                            image
                                .extra
                                .insert(field.into(), image_names[&source].clone().into());
                        }
                        None if field == crate::clip::ORIGINAL => {
                            image.extra.remove(crate::clip::ORIGINAL);
                            image.extra.remove(crate::clip::CLEAR);
                            image.extra.remove(crate::clip::FREE);
                            break;
                        }
                        None => {
                            image.extra.remove(field);
                        }
                    }
                }
            }
            ids.push(id);
            elements.push(copy);
        }
        // Resolve references only after every pasted element has its new id.
        // A fill copied without its chart is an ordinary polygon.
        let renamed: BTreeMap<_, _> = self
            .elements
            .iter()
            .zip(&ids)
            .filter_map(|(old, new)| Some((old.id()?, new.as_str())))
            .collect();
        for element in &mut elements {
            match element {
                Element::Shape(s) => {
                    if let Some(area) = s.extra.get_mut("area").and_then(|v| v.as_object_mut()) {
                        if let Some(id) = area
                            .get("chart")
                            .and_then(|v| v.as_str())
                            .and_then(|v| renamed.get(v))
                        {
                            area.insert("chart".into(), (*id).into());
                            let remap = |v: &mut serde_json::Value| {
                                if let Some(new) = v
                                    .as_str()
                                    .filter(|id| !id.is_empty())
                                    .and_then(|id| renamed.get(id))
                                {
                                    *v = (*new).into();
                                }
                            };
                            for key in ["up", "lo"] {
                                if let Some(v) = area.get_mut(key) {
                                    remap(v);
                                }
                            }
                            for key in ["ups", "los"] {
                                if let Some(list) = area.get_mut(key).and_then(|v| v.as_array_mut())
                                {
                                    list.iter_mut().for_each(remap);
                                }
                            }
                        } else if area.contains_key("chart") {
                            s.extra.remove("area");
                        }
                    }
                    if s.k == crate::signal::KIND {
                        if let Some(new) =
                            crate::signal::phasor_of(s).and_then(|id| renamed.get(id))
                        {
                            crate::signal::set_phasor_of(s, new);
                        }
                    }
                }
                Element::Diagram(d) => {
                    if let Some(mut link) = crate::chart_link::Link::read(&d.s) {
                        let remap = |id: &mut String| {
                            if let Some(new) = renamed.get(id.as_str()) {
                                *id = (*new).into();
                            }
                        };
                        remap(&mut link.src);
                        link.ids.iter_mut().for_each(remap);
                        if let Some((a, b)) = &mut link.pair {
                            remap(a);
                            remap(b);
                        }
                        if let Some(group) = &mut link.group {
                            *group = format!("{namespace}-{group}");
                        }
                        d.s.insert(crate::chart_link::KEY.into(), link.to_value());
                    }
                }
                _ => {}
            }
        }
        // A pasted component is its own, not part of the original.
        crate::schematic::renew_parts(&mut elements, namespace);
        // Tape lands with the same placement as the ink, under new ids.
        let study = if self.covers.is_empty() {
            None
        } else {
            let mut study = file.study_data()?;
            let taken: HashSet<String> = study.all_ids().into_iter().collect();
            let mut added = Vec::with_capacity(self.covers.len());
            for (index, cover) in self.covers.iter().enumerate() {
                let id = format!("{namespace}-c{index}");
                if taken.contains(&id) {
                    return Err("Einfügekennung ist bereits vorhanden.".into());
                }
                let mut copy = cover.transformed(tf).ok_or("Ungültige Abdeckung.")?;
                copy.id = id.clone();
                ids.push(id);
                added.push(copy);
            }
            study.apply(
                page_id,
                crate::cover_tools::CoverEdit {
                    removed: vec![],
                    added,
                },
            )?;
            Some(study.write()?)
        };
        // The document and files are changed only after the complete check.
        for (path, bytes) in assets {
            file.set_entry(&path, bytes);
        }
        if let Some(study) = study {
            file.set_entry("study.json", study);
        }
        file.pages
            .get_mut(page_id)
            .ok_or("Seite nicht gefunden.")?
            .elements
            .extend(elements);
        Ok(ids)
    }
}

/// Marker of a Kritzel selection in the text of the system clipboard (as JSON, like other drawing programs).
pub const SYSTEM_TYPE: &str = "kritzel/clipboard";
/// Larger selections (mostly with images) only carry their ID; pasting then works in the same window.
const SYSTEM_LIMIT: usize = 4 << 20;

/// Content of a Kritzel text from the system clipboard.
#[derive(Clone, Debug)]
pub struct SystemClip {
    /// ID of the copy, to recognize one's own selection.
    pub id: String,
    /// The selection, if it was small enough to send along.
    pub clipboard: Option<Clipboard>,
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<Clipboard>,
}

impl Clipboard {
    /// Text for the system clipboard. Another Kritzel window can paste it again.
    pub fn to_system_text(&self, id: &str) -> String {
        let full = Envelope {
            kind: SYSTEM_TYPE.into(),
            id: id.into(),
            data: Some(self.clone()),
        };
        match serde_json::to_string(&full) {
            Ok(text) if text.len() <= SYSTEM_LIMIT => text,
            _ => serde_json::to_string(&Envelope {
                kind: SYSTEM_TYPE.into(),
                id: id.into(),
                data: None,
            })
            .unwrap_or_default(),
        }
    }

    /// Recognizes a Kritzel text from the system clipboard; other text returns `None`.
    pub fn from_system_text(text: &str) -> Option<SystemClip> {
        let text = text.trim();
        if !text.starts_with('{') || !text.contains(SYSTEM_TYPE) {
            return None;
        }
        let envelope: Envelope = serde_json::from_str(text).ok()?;
        (envelope.kind == SYSTEM_TYPE).then_some(SystemClip {
            id: envelope.id,
            clipboard: envelope.data,
        })
    }
}

#[cfg(test)]
mod system_tests {
    use super::*;

    #[test]
    fn selections_travel_through_the_system_clipboard_as_tagged_json() {
        let clip: Clipboard = serde_json::from_value(serde_json::json!({
            "elements": [{"t":"x","id":"t1","text":"Hallo","x":1,"y":2,"size":16,"c":-16777216}],
            "images": {}
        }))
        .unwrap();
        let text = clip.to_system_text("k1");
        let back = Clipboard::from_system_text(&text).unwrap();
        assert_eq!(back.id, "k1");
        assert_eq!(back.clipboard.unwrap().elements, clip.elements);
        assert!(Clipboard::from_system_text("Hallo").is_none());
        assert!(Clipboard::from_system_text(r#"{"type":"anderes"}"#).is_none());

        let big = Clipboard {
            elements: vec![],
            images: [("a.png".to_owned(), vec![7u8; SYSTEM_LIMIT])].into(),
            covers: vec![],
        };
        let only_id = Clipboard::from_system_text(&big.to_system_text("k2")).unwrap();
        assert_eq!(
            (only_id.id.as_str(), only_id.clipboard.is_none()),
            ("k2", true)
        );
    }

    /// User wish 2026-12-12: tape in a selection is copied and pasted with the ink, keeping its place beside it.
    #[test]
    fn tape_travels_with_the_selection_and_lands_beside_the_ink() {
        let meta = serde_json::from_value(serde_json::json!({
            "id": "n", "title": "N", "pages": [{"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.get_mut("p1").unwrap().elements = serde_json::from_value(serde_json::json!([
            {"t":"x","id":"t1","text":"Frage","x":100,"y":100,"size":16,"c":-16777216}
        ]))
        .unwrap();
        let tape =
            Cover::from_drag("cv1".into(), (100.0, 140.0), (220.0, 170.0), 0xFFF8BBD0).unwrap();
        file.put_cover("p1", tape.clone()).unwrap();
        let clip = Clipboard::capture(&file, "p1", &["t1".into(), "cv1".into()]).unwrap();
        assert_eq!((clip.elements.len(), clip.covers.len()), (1, 1));
        // Through the system clipboard and back.
        let text = clip.to_system_text("k");
        let clip = Clipboard::from_system_text(&text)
            .unwrap()
            .clipboard
            .unwrap();
        assert_eq!(clip.covers, std::slice::from_ref(&tape));
        let ids = clip
            .paste(&mut file, "p1", (400.0, 500.0), "paste1")
            .unwrap();
        assert!(ids.contains(&"paste1-c0".to_owned()), "{ids:?}");
        let covers = file.study_data().unwrap().covers("p1");
        let copy = covers.iter().find(|c| c.id == "paste1-c0").unwrap();
        let text = file.pages["p1"]
            .elements
            .iter()
            .find_map(|e| match e {
                Element::Text(t) if t.id != "t1" => Some(t.clone()),
                _ => None,
            })
            .unwrap();
        // Same offset from the text box as the original, same size and color.
        assert!(((copy.x - text.x) - (tape.x - 100.0)).abs() < 0.01);
        assert!(((copy.y - text.y) - (tape.y - 100.0)).abs() < 0.01);
        assert_eq!((copy.w, copy.h, copy.c), (tape.w, tape.h, tape.c));
        // Tape alone is a valid selection too.
        let only = Clipboard::capture(&file, "p1", &["cv1".into()]).unwrap();
        assert!(only.elements.is_empty());
        let ids = only
            .paste(&mut file, "p1", (300.0, 300.0), "paste2")
            .unwrap();
        assert_eq!(ids, ["paste2-c0"]);
        let pasted = file.study_data().unwrap().covers("p1");
        let alone = pasted.iter().find(|c| c.id == "paste2-c0").unwrap();
        assert_eq!(alone.bounds().center(), (300.0, 300.0));
    }
}
