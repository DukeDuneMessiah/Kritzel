//! Kritzel core for Android (Kotlin) and iOS (Swift), bindings via uniffi.
//!
//! Same interface as `kritzel-wasm` for the web app: structures as JSON text, bytes as `ByteArray`/`Data`.
//! Generating Kotlin bindings: see `kritzel-ffi/README.md`.

use kritzel_core::model::{DocMeta, Element, Page};
use kritzel_core::{clip, geom, merge, KritzelFile};
use std::sync::{Arc, Mutex};
mod android_rules;
mod blocks;
mod doc_ops;
mod endless;
mod ink;
mod paper;
mod pens;
mod shape_hold;
mod study;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum KritzelError {
    #[error("{msg}")]
    Failed { msg: String },
}

fn err(e: impl std::fmt::Display) -> KritzelError {
    KritzelError::Failed { msg: e.to_string() }
}
#[uniffi::export]
pub fn smooth_stroke(mut points: Vec<f64>, level: u8) -> Result<Vec<f64>, KritzelError> {
    kritzel_core::stroke_tools::post_smooth(&mut points, level).map_err(err)?;
    Ok(points)
}
#[uniffi::export]
pub fn app_settings_json(json: String) -> Result<String, KritzelError> {
    kritzel_core::settings::normalize_json(&json).map_err(err)
}

/// Open notebook (`.kritzel`).
#[derive(uniffi::Object)]
pub struct Doc {
    inner: Mutex<KritzelFile>,
}

#[uniffi::export]
impl Doc {
    pub fn new_comment_json(
        &self,
        page_id: String,
        id: String,
        x: f64,
        y: f64,
        color: i64,
    ) -> Result<String, KritzelError> {
        self.with(|file| {
            let page_ref = file
                .meta
                .pages
                .iter()
                .find(|p| p.id == page_id)
                .ok_or_else(|| err("Seite nicht gefunden."))?;
            let page = file
                .pages
                .get(&page_id)
                .ok_or_else(|| err("Seite nicht gefunden."))?;
            let size = (page_ref.endless != Some(true)).then_some([page_ref.w, page_ref.h]);
            let marker =
                kritzel_core::comments::new_comment(&page.elements, id, [x, y], size, color)
                    .map_err(err)?;
            serde_json::to_string(&marker).map_err(err)
        })
    }

    pub fn finish_comment_json(
        &self,
        page_id: String,
        original_json: Option<String>,
        draft_json: String,
        delete: bool,
    ) -> Result<bool, KritzelError> {
        let original = original_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(err)?;
        let draft = serde_json::from_str(&draft_json).map_err(err)?;
        self.with(|file| {
            let page = file
                .pages
                .get_mut(&page_id)
                .ok_or_else(|| err("Seite nicht gefunden."))?;
            let result =
                kritzel_core::comments::finish(&page.elements, original.as_ref(), draft, delete)
                    .map_err(err)?;
            if let Some(elements) = result {
                page.elements = elements;
                Ok(true)
            } else {
                Ok(false)
            }
        })
    }
}

impl Doc {
    fn with<T>(&self, f: impl FnOnce(&mut KritzelFile) -> T) -> T {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut g)
    }
}

#[uniffi::export]
impl Doc {
    pub fn search_notes_json(&self, query: String) -> Result<String, KritzelError> {
        let book = self.with(|file| kritzel_core::search::BookText::notes(file));
        serde_json::to_string(&book.search(&query, || false)).map_err(err)
    }

    pub fn duplicate_paper_page(&self, source: String, target: String) -> Result<(), KritzelError> {
        self.with(|file| file.duplicate_paper_page(&source, &target).map_err(err))
    }

    /// Move a page (page sidebar: hold and drag). Returns the new position.
    pub fn move_paper_page(&self, from: u32, to: u32) -> Result<u32, KritzelError> {
        self.with(|file| {
            file.move_paper_page(from as usize, to as usize)
                .map(|i| i as u32)
                .map_err(err)
        })
    }

    pub fn set_covers_json(
        &self,
        page_id: String,
        covers_json: String,
    ) -> Result<(), KritzelError> {
        let covers = serde_json::from_str(&covers_json).map_err(err)?;
        self.with(|file| file.set_covers(&page_id, covers).map_err(err))
    }
    pub fn cover_ids_json(&self) -> Result<String, KritzelError> {
        self.with(|file| {
            serde_json::to_string(&file.study_data().map_err(err)?.all_ids()).map_err(err)
        })
    }
    pub fn covers_json(&self, page_id: String) -> Result<String, KritzelError> {
        self.with(|file| {
            serde_json::to_string(&file.study_data().map_err(err)?.covers(&page_id)).map_err(err)
        })
    }
    pub fn put_cover(&self, page_id: String, cover_json: String) -> Result<(), KritzelError> {
        let cover = serde_json::from_str(&cover_json).map_err(err)?;
        self.with(|file| file.put_cover(&page_id, cover).map_err(err))
    }
    pub fn remove_cover(&self, page_id: String, id: String) -> Result<(), KritzelError> {
        self.with(|file| file.remove_cover(&page_id, &id).map_err(err))
    }
    pub fn endless_json(&self, page_id: String) -> Result<String, KritzelError> {
        self.with(|file| {
            serde_json::to_string(&file.endless_data().map_err(err)?.config(&page_id)).map_err(err)
        })
    }
    pub fn endless_navigation(&self) -> Option<endless::CanvasNavigation> {
        self.with(|file| {
            kritzel_core::endless::CanvasMode::notebook_override(&file.meta).map(Into::into)
        })
    }
    pub fn set_endless_navigation(&self, mode: Option<endless::CanvasNavigation>) -> bool {
        self.with(|file| {
            kritzel_core::endless::CanvasMode::set_notebook_override(
                &mut file.meta,
                mode.map(Into::into),
            )
        })
    }
    pub fn convert_to_endless(&self, mode: endless::CanvasNavigation) -> Result<(), KritzelError> {
        self.with(|file| {
            kritzel_core::endless::convert_to_canvas(&mut file.meta, mode.into()).map_err(err)
        })
    }
    pub fn endless_camera_limit(
        &self,
        page_id: String,
    ) -> Result<endless::CanvasLimit, KritzelError> {
        self.with(|file| {
            let page = file
                .pages
                .get(&page_id)
                .ok_or_else(|| err("Seite nicht gefunden."))?;
            let config = file.endless_data().map_err(err)?.config(&page_id);
            let edge = kritzel_core::endless::CanvasEdge::for_page(&page.elements, &config.frames);
            Ok(endless::CanvasLimit {
                left: edge.left,
                top: edge.top,
            })
        })
    }
    pub fn set_endless_json(
        &self,
        page_id: String,
        config_json: String,
    ) -> Result<(), KritzelError> {
        let config = serde_json::from_str(&config_json).map_err(err)?;
        self.with(|file| file.set_endless(&page_id, config).map_err(err))
    }
    /// Reads an archive.
    #[uniffi::constructor]
    pub fn read(bytes: Vec<u8>) -> Result<Arc<Self>, KritzelError> {
        Ok(Arc::new(Doc {
            inner: Mutex::new(KritzelFile::read(&bytes).map_err(err)?),
        }))
    }

    /// New notebook from `doc.json` content.
    #[uniffi::constructor]
    pub fn from_meta(meta_json: String) -> Result<Arc<Self>, KritzelError> {
        let meta: DocMeta = serde_json::from_str(&meta_json).map_err(err)?;
        Ok(Arc::new(Doc {
            inner: Mutex::new(KritzelFile::new(meta)),
        }))
    }

    pub fn meta_json(&self) -> Result<String, KritzelError> {
        self.with(|f| serde_json::to_string(&f.meta).map_err(err))
    }

    pub fn set_meta_json(&self, meta_json: String) -> Result<(), KritzelError> {
        let meta: DocMeta = serde_json::from_str(&meta_json).map_err(err)?;
        self.with(|f| {
            for p in &meta.pages {
                f.pages.entry(p.id.clone()).or_default();
            }
            f.meta = meta;
        });
        Ok(())
    }

    pub fn page_json(&self, id: String) -> Result<Option<String>, KritzelError> {
        self.with(|f| {
            f.pages
                .get(&id)
                .map(|p| serde_json::to_string(p).map_err(err))
                .transpose()
        })
    }

    pub fn set_page_json(&self, id: String, page_json: String) -> Result<(), KritzelError> {
        let page: Page = serde_json::from_str(&page_json).map_err(err)?;
        self.with(|f| f.pages.insert(id, page));
        Ok(())
    }

    pub fn entry(&self, name: String) -> Option<Vec<u8>> {
        self.with(|f| f.entry(&name).map(<[u8]>::to_vec))
    }

    pub fn set_entry(&self, name: String, data: Vec<u8>) {
        self.with(|f| f.set_entry(&name, data));
    }

    pub fn remove_entry(&self, name: String) {
        self.with(|f| f.remove_entry(&name));
    }

    pub fn remove_page(&self, id: String) {
        self.with(|f| f.remove_page(&id));
    }

    pub fn entry_names(&self) -> Vec<String> {
        self.with(|f| f.other.iter().map(|(n, _)| n.clone()).collect())
    }

    pub fn write(&self) -> Result<Vec<u8>, KritzelError> {
        self.with(|f| f.write().map_err(err))
    }
    pub fn copy_selection(
        &self,
        page_id: String,
        ids: Vec<String>,
    ) -> Result<Arc<SelectionClipboard>, KritzelError> {
        self.with(|file| {
            kritzel_core::clipboard::Clipboard::capture(file, &page_id, &ids)
                .map(|inner| Arc::new(SelectionClipboard { inner }))
                .map_err(err)
        })
    }
    pub fn paste_selection(
        &self,
        clipboard: Arc<SelectionClipboard>,
        page_id: String,
        x: f64,
        y: f64,
        namespace: String,
    ) -> Result<Vec<String>, KritzelError> {
        self.with(|file| {
            clipboard
                .inner
                .paste(file, &page_id, (x, y), &namespace)
                .map_err(err)
        })
    }
}

#[derive(uniffi::Object)]
pub struct SelectionClipboard {
    inner: kritzel_core::clipboard::Clipboard,
}

#[derive(uniffi::Object)]
pub struct EraserStroke {
    inner: Mutex<kritzel_core::eraser::EraserSession>,
}
#[uniffi::export]
impl EraserStroke {
    /// Setting `eraserErasesText`: delete touched text boxes (default) or leave them.
    pub fn set_erase_text(&self, erase: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set_erase_text(erase);
    }
    pub fn set_radius(&self, radius: f64) -> Result<(), KritzelError> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set_radius(radius)
            .map_err(err)
    }
    #[uniffi::constructor]
    pub fn from_page_json(
        page_json: String,
        pixel: bool,
        radius: f64,
        namespace: String,
    ) -> Result<Arc<Self>, KritzelError> {
        let page = serde_json::from_str(&page_json).map_err(err)?;
        let mode = if pixel {
            kritzel_core::eraser::EraserMode::Pixel
        } else {
            kritzel_core::eraser::EraserMode::Stroke
        };
        Ok(Arc::new(Self {
            inner: Mutex::new(
                kritzel_core::eraser::EraserSession::new(page, mode, radius, namespace)
                    .map_err(err)?,
            ),
        }))
    }
    pub fn sample(&self, x: f64, y: f64) -> Result<bool, KritzelError> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .sample(x, y)
            .map_err(err)
    }
    pub fn page_json(&self) -> Result<String, KritzelError> {
        serde_json::to_string(self.inner.lock().unwrap_or_else(|p| p.into_inner()).page())
            .map_err(err)
    }
    pub fn changed(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .changed()
    }
}

/// Only the `doc.json` of an archive, as JSON text.
#[uniffi::export]
pub fn read_meta(bytes: Vec<u8>) -> Result<String, KritzelError> {
    let meta = kritzel_core::read_meta(&bytes).map_err(err)?;
    serde_json::to_string(&meta).map_err(err)
}

#[uniffi::export]
pub fn shape_points(k: String, c: Vec<f64>, width: f64) -> Vec<f64> {
    geom::shape_points(&k, &c, width)
}

/// Finished task clip.
#[derive(uniffi::Record)]
pub struct ClipOut {
    pub rgba: Vec<u8>,
    pub px_w: u32,
    pub px_h: u32,
    pub w: f64,
    pub h: f64,
    pub bounds: Vec<f64>,
}

#[uniffi::export]
pub fn trim_clip(
    rgba: Vec<u8>,
    px_w: u32,
    px_h: u32,
    k: f64,
    x0: f64,
    y0: f64,
    remove_bg: bool,
) -> Option<ClipOut> {
    clip::trim(&rgba, px_w as usize, px_h as usize, k, x0, y0, remove_bg).map(|c| ClipOut {
        rgba: c.rgba,
        px_w: c.px_w as u32,
        px_h: c.px_h as u32,
        w: c.w,
        h: c.h,
        bounds: c.bounds.to_vec(),
    })
}

#[uniffi::export]
pub fn clip_scale(w: f64, h: f64, max_k: f64) -> f64 {
    clip::scale_for(w, h, max_k)
}

/// 3-way merge of the elements of a page. Result: `{ elements, conflicts }` as JSON text.
#[uniffi::export]
pub fn merge_elements(
    page: String,
    base: String,
    ours: String,
    theirs: String,
) -> Result<String, KritzelError> {
    let parse = |s: &str| serde_json::from_str::<Vec<Element>>(s).map_err(err);
    let m = merge::merge_elements(&page, &parse(&base)?, &parse(&ours)?, &parse(&theirs)?);
    serde_json::to_string(&m).map_err(err)
}

/// Packs a local Android notebook without Java ZIP code and without the complete archive in RAM.
#[uniffi::export]
pub fn pack_directory(
    source_dir: String,
    target_file: String,
    exclude_sources: Vec<String>,
) -> Result<(), KritzelError> {
    kritzel_core::storage::pack_directory(
        std::path::Path::new(&source_dir),
        std::path::Path::new(&target_file),
        &exclude_sources,
    )
    .map_err(err)
}

/// Extracts into an empty temporary folder and returns the checked header. Swapping and source reloading stay with the app.
#[uniffi::export]
pub fn extract_archive(archive_path: String, staging_dir: String) -> Result<String, KritzelError> {
    let meta = kritzel_core::storage::extract_archive(
        std::path::Path::new(&archive_path),
        std::path::Path::new(&staging_dir),
    )
    .map_err(err)?;
    serde_json::to_string(&meta).map_err(err)
}

#[uniffi::export]
pub fn validate_document_id(id: String) -> Result<(), KritzelError> {
    kritzel_core::storage::validate_document_id(&id).map_err(err)
}

/// Control points of a dragged shape; Android uses the same rules as the Rust UI.
#[derive(uniffi::Record)]
pub struct ShapeControls {
    pub kind: String,
    pub points: Vec<f64>,
}

#[uniffi::export]
pub fn shape_controls(kind: String, x1: f64, y1: f64, x2: f64, y2: f64) -> Option<ShapeControls> {
    match kritzel_core::shapes::shape_from_drag(&kind, (x1, y1), (x2, y2), "", "BALLPOINT", 0, 1.0)?
    {
        Element::Shape(s) => Some(ShapeControls {
            kind: s.k,
            points: s.p,
        }),
        _ => None,
    }
}

/// Selection scene: JSON only on page change/edit, queries on cached Rust outlines.
/// Layout of the selection bar for selected elements of a page (core `selection_bar`), as JSON.
#[uniffi::export]
pub fn selection_bar_json(page_json: String, ids: Vec<String>) -> Result<String, KritzelError> {
    let page: Page = serde_json::from_str(&page_json).map_err(err)?;
    let summary = kritzel_core::selection_bar::Summary::of(&page.elements, &ids);
    serde_json::to_string(&kritzel_core::selection_bar::layout(
        kritzel_core::selection_bar::Subject::Objects(summary),
    ))
    .map_err(err)
}

/// Layout of the bar while writing in a text box, as JSON.
#[uniffi::export]
pub fn selection_bar_text_json(fixed_width: bool) -> Result<String, KritzelError> {
    serde_json::to_string(&kritzel_core::selection_bar::layout(
        kritzel_core::selection_bar::Subject::Text { fixed_width },
    ))
    .map_err(err)
}

#[derive(uniffi::Object)]
pub struct SelectionScene {
    inner: Mutex<kritzel_core::selection::Scene>,
}
#[uniffi::export]
impl SelectionScene {
    pub fn touch_object(&self, x: f64, y: f64, tolerance: f64) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .touch_object(x, y, tolerance)
            .map(str::to_owned)
    }
    #[uniffi::constructor]
    pub fn from_page_json(page_json: String) -> Result<Arc<Self>, KritzelError> {
        let page: Page = serde_json::from_str(&page_json).map_err(err)?;
        Ok(Arc::new(Self {
            inner: Mutex::new(kritzel_core::selection::Scene::new(page.elements)),
        }))
    }
    pub fn tap(&self, x: f64, y: f64, comments_visible: bool) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tap(
                x,
                y,
                kritzel_core::selection::SelectionOptions {
                    comments_visible,
                    ..Default::default()
                },
            )
            .map(str::to_owned)
    }
    pub fn lasso(&self, points: Vec<f64>, comments_visible: bool) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .lasso(
                &points,
                kritzel_core::selection::SelectionOptions {
                    comments_visible,
                    ..Default::default()
                },
            )
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
    /// Like `lasso`, with the setting `lassoMode` (`whole`, `half`, `partly`).
    pub fn lasso_with_mode(
        &self,
        points: Vec<f64>,
        comments_visible: bool,
        mode: String,
    ) -> Vec<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .lasso(
                &points,
                kritzel_core::selection::SelectionOptions {
                    comments_visible,
                    lasso: kritzel_core::selection::LassoMode::parse(&mode),
                    ..Default::default()
                },
            )
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
    pub fn bounds_json(&self, ids: Vec<String>) -> Result<Option<String>, KritzelError> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .bounds(&ids)
            .map(|b| serde_json::to_string(&b).map_err(err))
            .transpose()
    }
}

#[uniffi::export]
pub fn selection_command(
    page_json: String,
    ids: Vec<String>,
    command_json: String,
) -> Result<String, KritzelError> {
    let mut page: Page = serde_json::from_str(&page_json).map_err(err)?;
    let command = serde_json::from_str(&command_json).map_err(err)?;
    page.elements = kritzel_core::selection::apply(&page.elements, &ids, &command).map_err(err)?;
    serde_json::to_string(&page).map_err(err)
}

/// New core rules of 2026-11-09 via UniFFI (new Android app): move page, eraser without text boxes,
/// lasso mode, selection bar layout.
#[cfg(test)]
mod new_rules_tests {
    use super::*;

    #[test]
    fn page_move_eraser_text_lasso_mode_and_selection_bar() {
        let doc = Doc::from_meta(
            r#"{"id":"d","pages":[{"id":"a","w":100,"h":100},{"id":"b","w":100,"h":100}]}"#.into(),
        )
        .unwrap();
        assert_eq!(doc.move_paper_page(0, 1).unwrap(), 1);
        assert!(doc.meta_json().unwrap().find("\"b\"") < doc.meta_json().unwrap().find("\"a\""));
        assert!(doc.move_paper_page(5, 0).is_err());

        let page = r#"{"elements":[
            {"t":"x","id":"t","text":"Hallo","x":0,"y":0,"size":20,"c":0},
            {"t":"s","id":"s","pen":"BALLPOINT","c":0,"w":2,"p":[0,5,0.5,200,5,0.5]}
        ]}"#;
        let eraser = EraserStroke::from_page_json(page.into(), false, 4.0, "e".into()).unwrap();
        eraser.set_erase_text(false);
        assert!(eraser.sample(10.0, 5.0).unwrap());
        let left = eraser.page_json().unwrap();
        assert!(left.contains("Hallo") && !left.contains("\"s\""), "{left}");

        let scene = SelectionScene::from_page_json(page.into()).unwrap();
        let square = vec![-10.0, -10.0, 50.0, -10.0, 50.0, 50.0, -10.0, 50.0];
        assert!(!scene
            .lasso_with_mode(square.clone(), true, "whole".into())
            .contains(&"s".to_string()));
        assert!(scene
            .lasso_with_mode(square, true, "partly".into())
            .contains(&"s".to_string()));

        let bar = selection_bar_json(page.into(), vec!["s".into()]).unwrap();
        assert!(
            bar.contains("inkWidth") && bar.contains("alignHandwriting"),
            "{bar}"
        );
        assert!(selection_bar_text_json(false).unwrap().contains("textFont"));
    }
}
