use super::*;
impl Editor {
    pub fn release_pen_hold(&mut self) {
        self.shortcut_eraser = false;
        if let Some(previous) = self.held_tool.take() {
            self.select_tool(previous);
        }
        self.held_tool_return = None;
        self.release_comment_pen_hold();
    }

    /// After a held lasso: as soon as the selection is gone, the previous tool comes back.
    pub(super) fn settle_held_tool(&mut self) {
        let Some(previous) = self.held_tool_return else {
            return;
        };
        if !matches!(self.tool, Tool::Lasso | Tool::Shape) {
            self.held_tool_return = None;
        } else if self.lasso.is_none()
            && self.sel.is_empty()
            && self.drag_sel.is_none()
            && self.shape_draft.is_none()
        {
            self.select_tool(previous);
            self.held_tool_return = None;
        }
    }
    pub fn pen_action(&mut self, id: &str, held: Option<bool>) -> Result<(), String> {
        if let Some(result) = self.comment_pen_action(id, held) {
            return result;
        }
        if id == "CLIP" {
            use super::quick_clip::ClipMode;
            let mode = match held {
                Some(true) => ClipMode::Held,
                Some(false) => ClipMode::Off,
                None if self.clip_mode == ClipMode::Off && self.clip_stays => ClipMode::Stays,
                None if self.clip_mode == ClipMode::Off => ClipMode::Once,
                None => ClipMode::Off,
            };
            self.finish_pending_dot();
            self.set_clip_mode(mode);
            return Ok(());
        }
        if let Some(down) = held
            && matches!(id, "LASSO" | "SHAPE")
        {
            let tool = if id == "LASSO" {
                Tool::Lasso
            } else {
                Tool::Shape
            };
            if down {
                if self.tool != tool {
                    let previous = self.tool;
                    self.finish_pending_dot();
                    self.select_tool(tool);
                    self.held_tool = Some(previous);
                }
            } else if let Some(previous) = self.held_tool.take() {
                // A freshly drawn selection stays until it is cleared; only then switch back.
                if self.lasso.is_some()
                    || !self.sel.is_empty()
                    || self.drag_sel.is_some()
                    || self.shape_draft.is_some()
                {
                    self.held_tool_return = Some(previous);
                } else {
                    self.select_tool(previous);
                }
            }
            return Ok(());
        }
        if let Some(down) = held {
            if id == "ERASER" {
                if down {
                    self.finish_pending_dot();
                    if let Some(right) = &mut self.split.editor {
                        right.finish_pending_dot();
                    }
                }
                self.shortcut_eraser = down;
            }
            return Ok(());
        }
        match id {
            "ERASER" => self.select_tool(if self.tool == Tool::Eraser {
                if matches!(self.previous_tool, Tool::Eraser | Tool::Lasso) {
                    Tool::Pen(self.shape_pen)
                } else {
                    self.previous_tool
                }
            } else {
                Tool::Eraser
            }),
            "LAST_TOOL" => self.select_tool(self.previous_tool),
            "LASSO" => self.select_tool(if self.tool == Tool::Lasso {
                self.previous_tool
            } else {
                Tool::Lasso
            }),
            "TEXT" => self.select_tool(if self.tool == Tool::Text {
                self.previous_tool
            } else {
                Tool::Text
            }),
            "SHAPE" => self.select_tool(if self.tool == Tool::Shape {
                self.previous_tool
            } else {
                Tool::Shape
            }),
            "UNDO" => self.active_mut().do_undo(),
            "REDO" => self.active_mut().do_redo(),
            "RULER" => self.active_mut().toggle_ruler(),
            "FIT" => self.active_mut().fit_pending = true,
            "PAGE_NEXT" => {
                let ed = self.active_mut();
                if ed.page + 1 < ed.file.meta.pages.len() {
                    ed.go(ed.page + 1);
                }
            }
            "PAGE_PREV" => {
                let ed = self.active_mut();
                if ed.page > 0 {
                    ed.go(ed.page - 1);
                }
            }
            "COPY" => self.clipboard_action(clipboard::ClipboardAction::Copy)?,
            "CUT" => self.clipboard_action(clipboard::ClipboardAction::Cut)?,
            "PASTE" => self.begin_paste(None),
            "PRESET_NEXT" | "PRESET_PREV" => {
                if let Some(index) = kritzel_core::pen_presets::cycle(
                    &self.presets,
                    matches!(self.tool, Tool::Pen(_))
                        .then(|| self.current_preset())
                        .as_ref(),
                    id == "PRESET_NEXT",
                ) {
                    self.apply_preset(self.presets[index].clone());
                } else {
                    return Err("Keine gespeicherten Stifte (Stern-Symbol)".into());
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor() -> Editor {
        Editor::new(KritzelFile::new(serde_json::from_value(serde_json::json!({"id":"p","title":"Pen","pages":[{"id":"one","w":600,"h":800,"tpl":"BLANK"},{"id":"two","w":600,"h":800,"tpl":"BLANK"}]})).unwrap()), None)
    }
    #[test]
    fn mapped_tools_restore_previous_tool_and_hold_does_not_replace_selection() {
        let mut ed = editor();
        ed.select_tool(Tool::Pen("PENCIL"));
        ed.pen_action("ERASER", None).unwrap();
        assert!(ed.tool == Tool::Eraser);
        ed.pen_action("ERASER", None).unwrap();
        assert!(ed.tool == Tool::Pen("PENCIL"));
        ed.sel.push("keep".into());
        ed.pen_action("ERASER", Some(true)).unwrap();
        assert!(ed.shortcut_eraser);
        assert_eq!(ed.sel, vec!["keep"]);
        ed.release_pen_hold();
        assert!(!ed.shortcut_eraser);
        ed.pen_action("LASSO", None).unwrap();
        ed.pen_action("LAST_TOOL", None).unwrap();
        assert!(ed.tool == Tool::Pen("PENCIL"));
    }
    #[test]
    fn held_lasso_returns_to_the_pen_but_keeps_a_fresh_selection_until_it_is_dismissed() {
        let mut ed = editor();
        ed.select_tool(Tool::Pen("PENCIL"));
        // Short hold without a selection: switch back immediately on release.
        ed.pen_action("LASSO", Some(true)).unwrap();
        assert!(ed.tool == Tool::Lasso);
        ed.pen_action("LASSO", Some(false)).unwrap();
        assert!(ed.tool == Tool::Pen("PENCIL"));
        // With a selection: the lasso stays until the selection is cleared.
        ed.pen_action("LASSO", Some(true)).unwrap();
        ed.sel.push("strich".into());
        ed.pen_action("LASSO", Some(false)).unwrap();
        assert!(ed.tool == Tool::Lasso);
        ed.settle_held_tool();
        assert!(ed.tool == Tool::Lasso);
        ed.sel.clear();
        ed.settle_held_tool();
        assert!(ed.tool == Tool::Pen("PENCIL"));
        // Losing focus while holding also restores the tool.
        ed.pen_action("SHAPE", Some(true)).unwrap();
        assert!(ed.tool == Tool::Shape);
        ed.release_pen_hold();
        assert!(ed.tool == Tool::Pen("PENCIL"));
        assert!(!ed.dirty && ed.undo.is_empty());
    }
    #[test]
    fn page_actions_use_active_notebook_and_boundary_does_not_clear_undo() {
        let mut ed = editor();
        ed.undo
            .push(kritzel_core::history::ElementEdit::Replace(vec![]).into());
        ed.pen_action("PAGE_PREV", None).unwrap();
        assert_eq!(ed.undo.len(), 1);
        ed.split.open = true;
        ed.split.editor = Some(Box::new(editor()));
        ed.split.active = true;
        ed.pen_action("PAGE_NEXT", None).unwrap();
        assert_eq!(ed.page, 0);
        assert_eq!(ed.split.editor.as_ref().unwrap().page, 1);
        assert_eq!(ed.undo.len(), 1);
    }
    #[test]
    fn mapped_favorites_cycle_and_marker_width_does_not_bleed_into_pen() {
        let mut ed = editor();
        for _ in 0..8 {
            ed.pen_action("PRESET_NEXT", None).unwrap();
        }
        assert!(ed.tool == Tool::Pen("HIGHLIGHTER"));
        assert_eq!(ed.hl_w, 14.);
        ed.pen_action("PRESET_PREV", None).unwrap();
        assert!(ed.tool == Tool::Pen("FOUNTAIN"));
        assert_eq!(ed.pen_w, 1.);
    }
}
