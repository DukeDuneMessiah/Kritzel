//! The local clipboard uses the core format, also between both notebooks.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum ClipboardAction {
    Copy,
    Cut,
    Paste,
}

impl Editor {
    pub(super) fn clipboard_action(&mut self, action: ClipboardAction) -> Result<(), String> {
        match action {
            ClipboardAction::Copy | ClipboardAction::Cut => {
                let ed = self.active_mut();
                // Selected text box: copy the whole box (with its changes).
                let selected_text = ed
                    .text_edit
                    .as_ref()
                    .filter(|d| d.mode == super::text::TextMode::Selected)
                    .and_then(|d| d.existing.as_ref().map(|t| t.id.clone()));
                ed.finish_erase();
                ed.finish_text();
                if let Some(id) = selected_text {
                    ed.sel = vec![id];
                }
                // Tape tool: the chosen tape (its bar, Ctrl+C/X; user wish 2026-12-12). Only borrowed as the
                // selection: the tape tool keeps no lasso selection.
                let tape = ed.sel.is_empty() && ed.study.covering;
                if tape && let Some(id) = ed.study.selected.clone() {
                    ed.sel = vec![id];
                }
                let clipboard = kritzel_core::clipboard::Clipboard::capture(
                    &ed.file,
                    &ed.page_ref().id,
                    &ed.sel,
                );
                let empty = clipboard
                    .as_ref()
                    .is_ok_and(|c| c.elements.is_empty() && c.covers.is_empty());
                if matches!(action, ClipboardAction::Cut) && clipboard.is_ok() && !empty {
                    ed.delete_sel();
                }
                if tape {
                    ed.sel.clear();
                }
                let clipboard = clipboard?;
                if empty {
                    return Ok(());
                }
                self.clipboard = Some(clipboard);
                self.next_id += 1;
                self.clipboard_id = format!("{}-{}", now_ms(), self.next_id);
                self.os_copy_pending = true;
            }
            ClipboardAction::Paste => {
                if self.clipboard.is_none() {
                    return Ok(());
                }
                self.paste_internal(None)?;
            }
        }
        Ok(())
    }
    pub(super) fn paste_clipboard(
        &mut self,
        clipboard: &kritzel_core::clipboard::Clipboard,
        center: Option<(f64, f64)>,
    ) -> Result<(), String> {
        self.finish_text();
        self.finish_erase();
        let center = center.unwrap_or_else(|| {
            self.canvas_rect
                .map_or((self.page_ref().w / 2., self.page_ref().h / 2.), |rect| {
                    let point = (rect.center() - rect.min - self.offset) / self.zoom;
                    (point.x as f64, point.y as f64)
                })
        });
        self.next_id += 1;
        let namespace = format!("paste{}-{}", now_ms(), self.next_id);
        let before = self.elements().to_vec();
        let study_before = self.file.entry("study.json").map(<[u8]>::to_vec);
        let page = self.page_ref().id.clone();
        let ids = clipboard.paste(&mut self.file, &page, center, &namespace)?;
        if ids.is_empty() {
            return Ok(());
        }
        let elements = kritzel_core::history::ElementEdit::Replace(before).into();
        // Pasted tape lands in the study data: one undo step with the ink.
        if clipboard.covers.is_empty() {
            self.undo.push(elements);
        } else {
            self.study.reload(&self.file);
            self.undo.push(PageEdit::Group(vec![
                elements,
                PageEdit::Study(study_before),
            ]));
        }
        self.redo.clear();
        self.dirty = true;
        self.selection_scene = None;
        self.invalidate_shapes();
        if self.study.covering && clipboard.elements.is_empty() {
            // Only tape into the tape tool: the tool stays and the pasted tape is the chosen one.
            self.sel.clear();
            self.study.selected = ids.into_iter().next();
            return Ok(());
        }
        // A proper tool change, so that switching back (pen button, double tap) returns to the tool used before.
        self.select_tool(Tool::Lasso);
        self.select_inserted(ids);
        Ok(())
    }
    /// After copying: also put the selection on the system clipboard. A single text box as plain text
    /// (with pieces for pasting with formatting), otherwise as tagged JSON that Kritzel recognizes.
    fn publish_copy(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.os_copy_pending) {
            return;
        }
        let Some(clipboard) = &self.clipboard else {
            return;
        };
        self.clipboard_image = None;
        self.internal_clip_stamp = None;
        if let [Element::Text(t)] = clipboard.elements.as_slice() {
            ctx.copy_text(t.text.clone());
            super::text_clipboard::remember(ctx, kritzel_core::text::TextFormat::read(t).runs);
            self.clipboard_plain = Some(t.text.clone());
        } else if let [Element::Image(image)] = clipboard.elements.as_slice()
            && let Some(rgba) = clipboard
                .images
                .get(&image.file)
                .and_then(|bytes| image::load_from_memory(bytes).ok())
                .map(|decoded| decoded.to_rgba8())
        {
            // A single image (also a clip) as an image, so that it can be pasted into other programs too.
            let size = [rgba.width() as usize, rgba.height() as usize];
            ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(
                size,
                rgba.as_raw(),
            ));
            self.clipboard_image = Some(size);
            self.clipboard_plain = None;
        } else if cfg!(target_os = "android") {
            // Tablet: drawings stay in the app. Putting their code on the system clipboard made Android show a
            // "copied" pop-up on every copy (user report 2026-12-02). Text and images still go to the system.
            self.clipboard_plain = None;
            #[cfg(target_os = "android")]
            {
                self.internal_clip_stamp = Some(crate::dialoge::clipboard_stamp());
            }
        } else {
            ctx.copy_text(clipboard.to_system_text(&self.clipboard_id));
            self.clipboard_plain = None;
        }
    }

    /// Tablet: has the system clipboard stayed as it was when a drawing was copied inside the app?
    #[cfg(target_os = "android")]
    fn own_drawing_is_newest(&self) -> bool {
        self.clipboard.is_some()
            && self
                .internal_clip_stamp
                .is_some_and(|stamp| stamp == crate::dialoge::clipboard_stamp())
    }

    /// Paste via menu, bar or pen button: first query the system clipboard (images, text from
    /// other programs), otherwise the app's own selection. `at` is the target position on the page.
    pub(super) fn begin_paste(&mut self, at: Option<(f64, f64)>) {
        self.paste_wait = Some(PasteWait { at, sent: None });
    }

    fn paste_internal(&mut self, at: Option<(f64, f64)>) -> Result<(), String> {
        let clipboard = self
            .clipboard
            .clone()
            .ok_or("Die Zwischenablage ist leer.")?;
        let at = at
            .or_else(|| self.active().hover_page_point())
            .or_else(|| self.active().caret_point());
        self.active_mut().paste_clipboard(&clipboard, at)?;
        // Only tape into the tape tool: it stays (`paste_clipboard`).
        let tape_only = clipboard.elements.is_empty() && self.active().study.covering;
        if self.tool != Tool::Lasso && !tape_only {
            self.previous_tool = self.tool;
            self.tool = Tool::Lasso;
        }
        Ok(())
    }

    /// Inserts what came from the system clipboard.
    fn paste_incoming(&mut self, incoming: Incoming, at: Option<(f64, f64)>) -> Result<(), String> {
        // If the pen hovers over the page (Android), the pasted content goes there.
        let at = at.or_else(|| self.active().hover_page_point());
        match incoming {
            // Our own image back: with size and position as copied, not as a new screenshot.
            Incoming::Image(image)
                if self.clipboard.is_some() && self.clipboard_image == Some(image.size) =>
            {
                self.paste_internal(at)
            }
            Incoming::Image(image) => {
                let [w, h] = image.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for pixel in &image.pixels {
                    rgba.extend_from_slice(&pixel.to_srgba_unmultiplied());
                }
                let mut png = Vec::new();
                image::ImageEncoder::write_image(
                    image::codecs::png::PngEncoder::new(&mut png),
                    &rgba,
                    w as u32,
                    h as u32,
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(|e| e.to_string())?;
                let ed = self.active_mut();
                if let Some((x, y)) = at {
                    ed.set_caret(x, y);
                }
                ed.import_image_bytes(png)
            }
            Incoming::ImageBytes(bytes) => {
                let ed = self.active_mut();
                if let Some((x, y)) = at {
                    ed.set_caret(x, y);
                }
                ed.import_image_bytes(bytes)
            }
            Incoming::Text(text) => {
                if let Some(system) = kritzel_core::clipboard::Clipboard::from_system_text(&text) {
                    if system.id != self.clipboard_id || self.clipboard.is_none() {
                        let clipboard = system.clipboard.ok_or(
                            "Die Auswahl stammt aus einem anderen Kritzel-Fenster und ist zu groß für die Zwischenablage.",
                        )?;
                        self.clipboard = Some(clipboard);
                        self.clipboard_id = system.id;
                    }
                    return self.paste_internal(at);
                }
                let own_text = self.clipboard.is_some()
                    && self.clipboard_plain.as_deref().map(str::trim_end) == Some(text.trim_end());
                if own_text || text.trim().is_empty() {
                    return self.paste_internal(at);
                }
                // Text from another program becomes a text box in the current text size.
                let ed = self.active_mut();
                let element = Element::Text(kritzel_core::model::Text {
                    id: "extern".into(),
                    text: text.trim_end().to_owned(),
                    x: 0.0,
                    y: 0.0,
                    size: ed.text_size * ed.page_scale(),
                    c: ed.text_color as i32 as i64,
                    extra: Default::default(),
                });
                let clipboard = kritzel_core::clipboard::Clipboard {
                    elements: vec![element],
                    images: Default::default(),
                    covers: vec![],
                };
                let at = at.or_else(|| ed.caret_point());
                ed.paste_clipboard(&clipboard, at)?;
                self.tool = Tool::Lasso;
                Ok(())
            }
        }
    }

    /// Waits for the requested system clipboard; if nothing arrives, uses the app's own selection.
    fn settle_paste_wait(&mut self, ctx: &egui::Context) {
        // New Android app: egui has no system clipboard there (`RequestPaste` only returns its own
        // copy), so read the ClipboardManager directly (`dialoge::clipboard_text`, JNI).
        #[cfg(target_os = "android")]
        if let Some(mut wait) = self.paste_wait.take() {
            // Tablet: pasting only happens where the pen hovers (or where the menu was opened). Without a
            // hovering pen nothing happens, instead of placing something in the middle of the page (user request,
            // 2026-11-13).
            wait.at = wait.at.or_else(|| self.active().hover_page_point());
            if wait.at.is_none() {
                self.pending_toast =
                    Some("Stift über die gewünschte Stelle halten, dann einfügen.".into());
                return;
            }
            // A drawing copied in the app is newer than anything on the system clipboard: paste it without reading
            // the system clipboard (reading it can also show a pop-up).
            let result = if self.own_drawing_is_newest() {
                self.paste_internal(wait.at)
            // Image from the clipboard (gallery, browser, screenshot tool): insert as a new image.
            } else if let Some(bytes) = crate::dialoge::clipboard_image() {
                self.paste_incoming(Incoming::ImageBytes(bytes), wait.at)
            } else {
                match crate::dialoge::clipboard_text() {
                    Some(text) if !text.trim().is_empty() => {
                        self.paste_incoming(Incoming::Text(text), wait.at)
                    }
                    _ => self.paste_internal(wait.at),
                }
            };
            if let Err(error) = result {
                self.pending_toast = Some(error);
            }
            return;
        }
        let Some(wait) = &mut self.paste_wait else {
            return;
        };
        let now = ctx.input(|i| i.time);
        match wait.sent {
            None => {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                wait.sent = Some(now);
                ctx.request_repaint();
            }
            Some(sent) if now - sent > 0.35 => {
                let at = wait.at;
                self.paste_wait = None;
                if let Err(error) = self.paste_internal(at) {
                    self.pending_toast = Some(error);
                }
            }
            Some(_) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
        }
    }

    pub(super) fn clipboard_shortcuts(&mut self, ctx: &egui::Context) {
        self.publish_copy(ctx);
        // While typing, the clipboard belongs to the input field (`editor_text_clipboard.rs`);
        // a text box that is only selected is copied here as a whole.
        let writing = self
            .active()
            .text_edit
            .as_ref()
            .is_some_and(|d| d.mode == super::text::TextMode::Writing);
        if writing || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (action, incoming) = ctx.input_mut(|i| {
            let mut action = None;
            let mut incoming = None;
            i.events.retain(|event| {
                match event {
                    egui::Event::Copy => action = Some(ClipboardAction::Copy),
                    egui::Event::Cut => action = Some(ClipboardAction::Cut),
                    egui::Event::Paste(text) => incoming = Some(Incoming::Text(text.clone())),
                    egui::Event::PasteImage(image) => {
                        incoming = Some(Incoming::Image(image.clone()))
                    }
                    _ => return true,
                }
                false
            });
            for (key, command) in [
                (egui::Key::C, ClipboardAction::Copy),
                (egui::Key::X, ClipboardAction::Cut),
                (egui::Key::V, ClipboardAction::Paste),
            ] {
                if i.consume_key(egui::Modifiers::COMMAND, key) {
                    action = Some(command);
                }
            }
            (action, incoming)
        });
        if let Some(incoming) = incoming {
            let at = self.paste_wait.take().and_then(|wait| wait.at);
            if let Err(error) = self.paste_incoming(incoming, at) {
                self.pending_toast = Some(error);
            }
        } else if let (Some(ClipboardAction::Copy), Some(text)) =
            (action, self.active().pdf_text_selected())
        {
            // Selected PDF text: copy as plain text.
            self.pending_toast = Some(format!("Text kopiert ({} Zeichen).", text.chars().count()));
            ctx.copy_text(text);
        } else if let Some(action) = action {
            let result = match action {
                ClipboardAction::Paste => {
                    self.begin_paste(None);
                    Ok(())
                }
                _ => self.clipboard_action(action),
            };
            if let Err(error) = result {
                self.pending_toast = Some(error);
            }
            self.publish_copy(ctx);
        }
        self.settle_paste_wait(ctx);
    }
}

/// Content from the system clipboard.
enum Incoming {
    Text(String),
    Image(std::sync::Arc<egui::ColorImage>),
    /// Image file from the Android clipboard (PNG, JPEG, …), unchanged.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    ImageBytes(Vec<u8>),
}

/// Requested paste, until the system clipboard answers.
pub(super) struct PasteWait {
    at: Option<(f64, f64)>,
    /// Time of the request.
    sent: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor(id: &str) -> Editor {
        Editor::new(
            KritzelFile::new(
                serde_json::from_value(
                    serde_json::json!({"id":id,"pages":[{"id":"p","w":600,"h":800,"tpl":"BLANK"}]}),
                )
                .unwrap(),
            ),
            None,
        )
    }
    #[test]
    fn image_bytes_from_the_android_clipboard_are_pasted_as_a_new_image() {
        let mut ed = editor("img");
        let mut png = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &[
                255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 255,
            ],
            2,
            2,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        ed.paste_incoming(Incoming::ImageBytes(png), None).unwrap();
        assert!(ed.elements().iter().any(|e| matches!(e, Element::Image(_))));
    }

    #[test]
    fn cut_paste_between_notebooks_keeps_images_unknowns_and_separate_undo() {
        let mut left = editor("left");
        let right = editor("right");
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba([12, 34, 56, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = kritzel_core::assets::insert_image(
            &mut left.file,
            "p",
            "image",
            "png",
            png.into_inner(),
            (2, 2),
        );
        if let Element::Image(image) = &mut left.elements_mut()[0] {
            image.extra.insert("future".into(), true.into());
        }
        assert!(image.is_ok());
        left.sel = vec!["image".into()];
        left.clipboard_action(ClipboardAction::Cut).unwrap();
        assert!(left.elements().is_empty());
        left.split.editor = Some(Box::new(right));
        left.split.open = true;
        left.split.active = true;
        left.clipboard_action(ClipboardAction::Paste).unwrap();
        let right = left.split.editor.as_mut().unwrap();
        assert_eq!(right.elements().len(), 1);
        let Element::Image(image) = &right.elements()[0] else {
            panic!("Bild fehlt")
        };
        assert_eq!(image.extra["future"], true);
        assert_ne!(image.id, "image");
        assert!(
            right
                .file
                .entry(&format!("images/{}", image.file))
                .is_some()
        );
        let reopened = KritzelFile::read(&right.file.write().unwrap()).unwrap();
        assert_eq!(reopened.pages["p"].elements, right.elements());
        right.do_undo();
        assert!(right.elements().is_empty());
        right.do_redo();
        left.do_undo();
        assert_eq!(left.elements().len(), 1);
        assert_eq!(left.split.editor.as_ref().unwrap().elements().len(), 1);
    }
    #[test]
    fn rejected_paste_does_not_dirty_or_change_history() {
        let mut ed = editor("test");
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10., 10.);
        ed.finish_shape(50., 50.);
        ed.sel = ed
            .elements()
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        ed.clipboard_action(ClipboardAction::Copy).unwrap();
        ed.dirty = false;
        ed.file.meta.pages[0].w = f64::NAN;
        let before = ed.elements().to_vec();
        let history = ed.undo.len();
        assert!(ed.clipboard_action(ClipboardAction::Paste).is_err());
        assert_eq!(ed.elements(), before);
        assert_eq!(ed.undo.len(), history);
        assert!(!ed.dirty);
    }
    #[test]
    fn clipboard_keyboard_events_reach_the_active_notebook_and_leave_text_editing_alone() {
        let mut ed = editor("left");
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10., 10.);
        ed.finish_shape(50., 50.);
        ed.sel = ed
            .elements()
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Copy],
                ..Default::default()
            },
            |_| {
                ed.shortcuts(&ctx);
            },
        );
        output.textures_delta.clear();
        ed.split.editor = Some(Box::new(editor("right")));
        ed.split.active = true;
        ed.split.open = true;
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Paste(String::new())],
                ..Default::default()
            },
            |_| {
                ed.shortcuts(&ctx);
            },
        );
        output.textures_delta.clear();
        assert_eq!(ed.split.editor.as_ref().unwrap().elements().len(), 1);
        let right = ed.split.editor.as_mut().unwrap();
        right.select_tool(Tool::Text);
        right.open_text(10., 100.);
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Cut],
                ..Default::default()
            },
            |_| {
                ed.clipboard_shortcuts(&ctx);
                assert!(ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Cut))));
            },
        );
        output.textures_delta.clear();
        assert_eq!(ed.split.editor.as_ref().unwrap().elements().len(), 1);
    }

    fn shape_editor(id: &str) -> Editor {
        let mut ed = editor(id);
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10., 10.);
        ed.finish_shape(50., 50.);
        ed.sel = ed
            .elements()
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        ed
    }

    fn frame(
        ed: &mut Editor,
        ctx: &egui::Context,
        time: f64,
        events: Vec<egui::Event>,
    ) -> Vec<String> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(time),
                ..Default::default()
            },
            |_| {
                ed.shortcuts(ctx);
            },
        );
        output.textures_delta.clear();
        output
            .platform_output
            .commands
            .into_iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn copies_go_to_the_system_clipboard_and_come_back_in_another_window() {
        let ctx = egui::Context::default();
        let mut left = shape_editor("left");
        let copied = frame(&mut left, &ctx, 0.0, vec![egui::Event::Copy]);
        let [text] = copied.as_slice() else {
            panic!("{copied:?}")
        };
        assert!(text.contains(kritzel_core::clipboard::SYSTEM_TYPE));
        // Our own copy is recognized …
        frame(&mut left, &ctx, 0.1, vec![egui::Event::Paste(text.clone())]);
        assert_eq!(left.elements().len(), 2);
        // … and another window without its own copy pastes it from the JSON.
        let mut other = editor("other");
        frame(
            &mut other,
            &ctx,
            0.2,
            vec![egui::Event::Paste(text.clone())],
        );
        assert_eq!(other.elements().len(), 1);
        assert!(other.sel.len() == 1 && other.tool == Tool::Lasso);
    }

    #[test]
    fn text_and_images_from_other_programs_land_at_the_caret() {
        let ctx = egui::Context::default();
        let mut ed = editor("e");
        ed.set_caret(200.0, 300.0);
        frame(
            &mut ed,
            &ctx,
            0.0,
            vec![egui::Event::Paste("Aus dem Browser\n".into())],
        );
        let Element::Text(text) = &ed.elements()[0] else {
            panic!("kein Text")
        };
        assert_eq!(text.text, "Aus dem Browser");
        assert!((text.x - 200.0).abs() < 150.0 && (text.y - 300.0).abs() < 60.0);
        let image =
            egui::ColorImage::from_rgba_unmultiplied([2, 1], &[255, 0, 0, 255, 0, 0, 255, 128]);
        ed.set_caret(100.0, 100.0);
        frame(
            &mut ed,
            &ctx,
            0.1,
            vec![egui::Event::PasteImage(std::sync::Arc::new(image))],
        );
        let Element::Image(image) = &ed.elements()[1] else {
            panic!("kein Bild")
        };
        let png = ed.file.entry(&format!("images/{}", image.file)).unwrap();
        let decoded = image::load_from_memory(png).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 128]);
        assert_eq!((image.x, image.y), (100.0, 100.0));
    }

    #[test]
    fn menu_paste_falls_back_to_the_own_selection_without_system_content() {
        let ctx = egui::Context::default();
        let mut ed = shape_editor("e");
        ed.clipboard_action(ClipboardAction::Copy).unwrap();
        ed.begin_paste(Some((300.0, 300.0)));
        frame(&mut ed, &ctx, 1.0, vec![]);
        assert_eq!(
            ed.elements().len(),
            1,
            "wartet erst auf die System-Zwischenablage"
        );
        frame(&mut ed, &ctx, 1.5, vec![]);
        assert_eq!(ed.elements().len(), 2);
        assert!(ed.paste_wait.is_none());
    }
}
