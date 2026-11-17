//! Toggle the background of a clip afterwards (PDF clip, copy frame, insert task).
//!
//! Rules in the core (`kritzel_core::clip`): the original with background stays in the notebook (`clipOriginal`), the
//! image shows it or the cut-out version (`clipClear`, `clipFree`). This survives saving and restarting.
//! Switching back is instant, as is removing again once the cut-out version exists.
//! Only the first removal computes: reading the PNG, cutting out and writing the PNG takes a few tens of milliseconds
//! for a large clip and therefore runs in its own thread (`host::spawn_job`). The finished pixels go
//! straight into the display as a texture, so the UI thread does not have to read the new PNG again.
//! Controls: button in the selection bar (both views) and right-click or long press on the image.

use super::*;
use crate::host;
use kritzel_core::clip::{self, Background, Switch};
use std::sync::mpsc;

/// Cut-out running in the background.
pub(super) struct Job {
    page: String,
    /// The image at the start; the result only applies if it is unchanged afterwards.
    image: kritzel_core::model::Image,
    /// File name of the cut-out version under `images/`.
    name: String,
    rx: mpsc::Receiver<Result<clip::Cleared, String>>,
}

impl Editor {
    /// The single selected image (not a table or chart image) and the state of its background.
    pub(super) fn selected_clip_state(&self) -> Option<(String, Background)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|e| match e {
            Element::Image(image) if &image.id == id => Some((
                id.clone(),
                clip::background(image, |name| {
                    self.file.entry(&format!("images/{name}")).is_some()
                }),
            )),
            _ => None,
        })
    }

    /// Selected clip with a toggleable background: identifier and whether the background is currently removed.
    pub(super) fn selected_clip(&self) -> Option<(String, bool)> {
        match self.selected_clip_state()? {
            (id, Background::Cleared) => Some((id, true)),
            (id, Background::Shown) => Some((id, false)),
            _ => None,
        }
    }

    /// Is the background currently being removed in the background thread?
    pub(super) fn clip_background_busy(&self) -> bool {
        self.clip_bg_job.is_some()
    }

    /// Remove or show the background of the selected clip (one undo step). If the cut-out version still has
    /// to be computed, that runs in the background and [`Self::poll_clip_background`] puts it in place.
    pub(super) fn toggle_clip_background(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if self.clip_bg_job.is_some() {
            return Err("Der Hintergrund wird gerade entfernt.".into());
        }
        let [id] = self.sel.as_slice() else {
            return Err("Bitte zuerst einen Ausschnitt auswählen.".into());
        };
        let Some(Element::Image(image)) = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(id.as_str()))
            .cloned()
        else {
            return Err("Bitte zuerst einen Ausschnitt auswählen.".into());
        };
        // Ordinary image without a stored original: the image itself becomes the original (bug list 2026-11-12:
        // "Bild bearbeiten" (edit image) directly in the bar, for every image). One more undo step.
        let mut image = image;
        if clip::background(&image, |name| {
            self.file.entry(&format!("images/{name}")).is_some()
        }) == Background::NoOriginal
        {
            if self.file.entry(&format!("images/{}", image.file)).is_none() {
                return Err("Das Bild ist nicht im Heft gespeichert.".into());
            }
            image
                .extra
                .insert(clip::ORIGINAL.into(), image.file.clone().into());
            self.replace_clip_image(image.clone());
        }
        let plan = clip::plan_switch(&image, |name| {
            self.file.entry(&format!("images/{name}")).is_some()
        })?;
        match plan {
            Switch::Ready(next) => {
                self.replace_clip_image(next);
                Ok(())
            }
            Switch::Compute { original, name } => {
                let bytes = self
                    .file
                    .entry(&format!("images/{original}"))
                    .ok_or("Das Original des Ausschnitts fehlt im Heft.")?
                    .to_vec();
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                host::spawn_job(move || {
                    let result = std::panic::catch_unwind(|| clip::clear_png(&bytes))
                        .unwrap_or_else(|_| Err("Freistellen fehlgeschlagen.".into()));
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
                self.clip_bg_job = Some(Job {
                    page: self.page_ref().id.clone(),
                    image,
                    name,
                    rx,
                });
                Ok(())
            }
        }
    }

    /// Put a finished cut-out in place. Costs nothing without a running job (just one `Option` comparison per frame).
    pub(super) fn poll_clip_background(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.clip_bg_job else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Freistellen abgebrochen.".into()),
        };
        let Some(job) = self.clip_bg_job.take() else {
            return;
        };
        let cleared = match result {
            Ok(cleared) => cleared,
            Err(error) => {
                self.pending_toast = Some(error);
                return;
            }
        };
        // Page changed, image deleted or modified in the meantime: discard the result.
        let unchanged = self.page_ref().id == job.page
            && self.elements().iter().any(|e| match e {
                Element::Image(image) => *image == job.image,
                _ => false,
            });
        if !unchanged {
            return;
        }
        let texture = ctx.load_texture(
            &job.name,
            egui::ColorImage::from_rgba_unmultiplied([cleared.w, cleared.h], &cleared.rgba),
            egui::TextureOptions::LINEAR,
        );
        self.textures.insert(job.name.clone(), Some(texture));
        self.file
            .set_entry(&format!("images/{}", job.name), cleared.png);
        self.replace_clip_image(clip::with_cleared(&job.image, &job.name));
    }

    /// Replace the image with the same identifier, one undo step.
    fn replace_clip_image(&mut self, next: kritzel_core::model::Image) {
        self.snapshot();
        for element in self.elements_mut().iter_mut() {
            if element.id() == Some(next.id.as_str()) {
                *element = Element::Image(next.clone());
            }
        }
        self.selection_scene = None;
        self.invalidate_shapes();
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;

    fn clipboard(remove_bg: bool) -> kritzel_core::clipboard::Clipboard {
        let bytes = std::sync::Arc::new(
            include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec(),
        );
        kritzel_core::pdf::clip_page_choice(bytes, 0, [0.06, 0.35, 0.4, 0.54], remove_bg).unwrap()
    }

    /// Until the background job is done (desktop: its own thread).
    fn settle(ed: &mut Editor, ctx: &egui::Context) {
        for _ in 0..500 {
            ed.poll_clip_background(ctx);
            if !ed.clip_background_busy() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("Freistellen wurde nicht fertig");
    }

    #[test]
    fn a_pasted_pdf_clip_switches_its_background_with_one_undo_step() {
        let ctx = egui::Context::default();
        let mut ed = editor_with(serde_json::json!([]), Tool::Hand);
        ed.paste_clipboard(&clipboard(true), None).unwrap();
        let (_, cleared) = ed
            .selected_clip()
            .expect("eingefügter Ausschnitt ist ausgewählt");
        assert!(cleared);
        ed.toggle_clip_background(&ctx).unwrap();
        assert!(!ed.selected_clip().unwrap().1);
        ed.toggle_clip_background(&ctx).unwrap();
        assert!(
            !ed.clip_background_busy(),
            "freigestellte Fassung ist schon da"
        );
        assert!(ed.selected_clip().unwrap().1);
        ed.do_undo();
        let Some(Element::Image(image)) = ed.elements().first() else {
            panic!()
        };
        assert_eq!(kritzel_core::clip::background_cleared(image), Some(false));
        let reread = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert!(
            reread
                .entry(&format!(
                    "images/{}",
                    image.extra[kritzel_core::clip::ORIGINAL].as_str().unwrap()
                ))
                .is_some()
        );
    }

    #[test]
    fn removing_the_background_the_first_time_runs_in_the_background_and_survives_a_restart() {
        let ctx = egui::Context::default();
        let mut ed = editor_with(serde_json::json!([]), Tool::Hand);
        ed.paste_clipboard(&clipboard(false), None).unwrap();
        assert!(!ed.selected_clip().unwrap().1);
        let undo_before = ed.undo.len();
        ed.toggle_clip_background(&ctx).unwrap();
        assert!(ed.clip_background_busy(), "erstes Entfernen rechnet");
        assert_eq!(ed.undo.len(), undo_before, "noch kein Rückgängig-Schritt");
        assert!(ed.toggle_clip_background(&ctx).is_err(), "nicht doppelt");
        settle(&mut ed, &ctx);
        assert!(ed.selected_clip().unwrap().1);
        assert_eq!(ed.undo.len(), undo_before + 1);
        let Some(Element::Image(image)) = ed.elements().first().cloned() else {
            panic!()
        };
        assert!(
            ed.textures.contains_key(&image.file),
            "Anzeige ohne erneutes Lesen"
        );
        // "Restart": write the notebook and reopen it, show the background and remove it again.
        let file = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        let mut ed = Editor::new(file, None);
        ed.sel = vec![image.id.clone()];
        assert!(ed.selected_clip().unwrap().1);
        ed.toggle_clip_background(&ctx).unwrap();
        assert!(!ed.selected_clip().unwrap().1);
        ed.toggle_clip_background(&ctx).unwrap();
        assert!(!ed.clip_background_busy());
        assert!(ed.selected_clip().unwrap().1);
    }

    #[test]
    fn a_result_for_a_changed_image_is_dropped() {
        let ctx = egui::Context::default();
        let mut ed = editor_with(serde_json::json!([]), Tool::Hand);
        ed.paste_clipboard(&clipboard(false), None).unwrap();
        ed.toggle_clip_background(&ctx).unwrap();
        ed.delete_sel();
        let entries = ed.file.other.len();
        settle(&mut ed, &ctx);
        assert_eq!(ed.file.other.len(), entries, "keine verwaiste Datei");
    }

    /// Example notebook `claude/beispiele/ausschnitt-hintergrund/`: three clips of the same PDF spot on grid paper,
    /// cut out, with background, and one as in notebooks before 2026-11-09 (without original, button grayed out).
    #[test]
    #[ignore = "schreibt das Beispielheft"]
    fn example_notebook_clip_background() {
        use kritzel_core::model::{DocMeta, Page};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/ausschnitt-hintergrund");
        std::fs::create_dir_all(&dir).unwrap();
        let label = |id: &str, text: &str, y: f64| serde_json::json!({"t": "x", "id": id, "text": text, "x": 40, "y": y, "size": 14, "c": -9079435});
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-ausschnitt-hintergrund",
            "title": "Beispiel: Ausschnitt-Hintergrund",
            "folder": "",
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "GRID"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.insert(
            "p".into(),
            Page {
                elements: serde_json::from_value(serde_json::json!([
                    label("l1", "1. Freigestellt eingefügt: auswählen, Knopf mit dem Schachbrett = Hintergrund zeigen", 30.0),
                    label("l2", "2. Mit Hintergrund eingefügt: Knopf = Hintergrund entfernen (rechnet einmal im Hintergrund)", 300.0),
                    label("l3", "3. Wie in älteren Heften, ohne gespeichertes Original: Knopf ausgegraut, Antippen nennt den Grund", 570.0),
                    label("l4", "Heft schliessen und wieder öffnen: der Umschalter geht weiter (auch Rechtsklick/langes Drücken).", 815.0),
                ]))
                .unwrap(),
                ..Default::default()
            },
        );
        let bytes = std::sync::Arc::new(
            include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec(),
        );
        let bounds = [0.06, 0.35, 0.4, 0.54];
        let old = kritzel_core::pdf::clip_page(bytes.clone(), 0, bounds, true)
            .unwrap()
            .png_clipboard()
            .unwrap();
        for (clip, y, ns) in [
            (clipboard(true), 170.0, "frei"),
            (clipboard(false), 440.0, "mit"),
            (old, 700.0, "alt"),
        ] {
            clip.paste(&mut file, "p", (300.0, y), ns).unwrap();
        }
        // Larger, so that the grid and the cut-out are easy to see.
        for element in &mut file.pages.get_mut("p").unwrap().elements {
            if let Element::Image(image) = element {
                let k = 200.0 / image.h;
                (image.x, image.y) = (40.0, image.y + image.h / 2.0 - 100.0);
                (image.w, image.h) = (image.w * k, 200.0);
            }
        }
        let path = dir.join("Beispiel Ausschnitt-Hintergrund.kritzel");
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        let states: Vec<Background> = back.pages["p"]
            .elements
            .iter()
            .filter_map(|e| match e {
                Element::Image(image) => Some(clip::background(image, |name| {
                    back.entry(&format!("images/{name}")).is_some()
                })),
                _ => None,
            })
            .collect();
        assert_eq!(
            states,
            [
                Background::Cleared,
                Background::Shown,
                Background::NoOriginal
            ]
        );
    }

    #[test]
    fn an_image_missing_from_the_notebook_reports_why() {
        let ctx = egui::Context::default();
        let mut ed = editor_with(
            serde_json::json!([{"t":"i","id":"alt","file":"a.png","x":0,"y":0,"w":10,"h":10}]),
            Tool::Hand,
        );
        ed.sel = vec!["alt".into()];
        assert_eq!(
            ed.selected_clip_state(),
            Some(("alt".into(), Background::NoOriginal))
        );
        assert!(ed.selected_clip().is_none());
        let error = ed.toggle_clip_background(&ctx).unwrap_err();
        assert!(error.contains("nicht im Heft"), "{error}");
    }

    #[test]
    fn a_plain_photo_can_lose_its_background_and_get_it_back() {
        let ctx = egui::Context::default();
        let mut ed = editor_with(serde_json::json!([]), Tool::Hand);
        let mut rgba = vec![255u8; 8 * 8 * 4];
        for pixel in rgba.as_chunks_mut::<4>().0.iter_mut().take(10) {
            pixel[..3].copy_from_slice(&[200, 0, 0]);
        }
        let mut png = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &rgba,
            8,
            8,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        ed.import_image_bytes(png).unwrap();
        let id = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Image(image) => Some(image.id.clone()),
                _ => None,
            })
            .expect("Bild eingefügt");
        ed.sel = vec![id];
        assert_eq!(
            ed.selected_clip_state().map(|s| s.1),
            Some(Background::NoOriginal)
        );
        ed.toggle_clip_background(&ctx).unwrap();
        settle(&mut ed, &ctx);
        assert_eq!(
            ed.selected_clip().map(|c| c.1),
            Some(true),
            "Hintergrund entfernt"
        );
        ed.toggle_clip_background(&ctx).unwrap();
        assert_eq!(
            ed.selected_clip().map(|c| c.1),
            Some(false),
            "Original zurück"
        );
    }
}
