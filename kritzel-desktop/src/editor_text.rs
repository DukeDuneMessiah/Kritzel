//! Text tool on the desktop: a tap opens a box, done/delete commits it, options (color, size).
//! The input field itself (keys, syncing with the pieces, formatted display) is in `editor_text_input.rs`.
//! Format, layout and editing rules come from `kritzel_core::text`.

use super::{Editor, argb};
use crate::icons::Icons;
use crate::theme::Theme;
use eframe::egui::{self, Color32, Rect, Sense, Stroke, Ui, vec2};
use kritzel_core::text::edit::{ArrowEdit, sync_text, text_of};
use kritzel_core::text::format::{norm_runs, plain_runs};
use kritzel_core::text::{Run, TextFormat};
use kritzel_core::{
    geom,
    model::{Element, Text},
};

pub(super) struct TextEdit {
    pub(super) existing: Option<Text>,
    pub(super) page_id: String,
    /// Field values (position, size, color, extra fields). `value.text` is also the input field's buffer.
    pub(super) value: Text,
    /// Content with formatting; authoritative on save. Synced with `value.text` after every input.
    pub(super) runs: Vec<Run>,
    /// Formatting of the box at open time (font, alignment, width, frame …).
    pub(super) format: TextFormat,
    /// Arrow last inserted while typing (Backspace right after restores the characters).
    pub(super) arrow: Option<ArrowEdit>,
    /// Selected (frame, handles, bar for the whole box) or writing (caret in the box).
    pub(super) mode: TextMode,
    /// Running drag on the box or a handle.
    pub(super) drag: Option<FrameDrag>,
    /// Box at the start of dragging a corner (every frame scales from here, so nothing drifts).
    pub(super) scale_start: Option<kritzel_core::text::command::FieldDraft>,
    /// Last selection (characters from–to) while the input field had focus. egui clears it as soon as a
    /// bar button gets focus; the bar commands still act only on the selected characters.
    pub(super) marking: Option<(usize, usize)>,
    /// When switching to writing: put the caret at this screen position.
    pub(super) caret_at: Option<egui::Pos2>,
    /// Undo within the box (`editor_text_history.rs`); created on the first frame.
    pub(super) history: Option<super::text_history::FieldHistory>,
    /// Kind of change in this frame (typing is merged).
    pub(super) change: Option<kritzel_core::text::history::ChangeKind>,
    pub(super) focus: bool,
    pub(super) screen_rect: Option<Rect>,
    /// Text bar above the box (screen); belongs to the box when tapping.
    pub(super) toolbar_rect: Option<Rect>,
    pub(super) input_id: egui::Id,
    /// Areas of the selected characters in the last frame (screen), for "Kommentieren" (comment).
    pub(super) marking_rects: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextMode {
    Selected,
    Writing,
}

/// What is being dragged; values at the start (page points), so that dragging does not drift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum FrameDrag {
    Move {
        x: f64,
        y: f64,
    },
    Left {
        x: f64,
        w: f64,
    },
    Right {
        w: f64,
    },
    /// Top: height and position; `content` = height of the text without minimum height.
    Top {
        y: f64,
        h: f64,
        content: f64,
    },
    Bottom {
        h: f64,
        content: f64,
    },
    /// Corner: enlarge the whole box, the opposite corner stays. `sx`/`sy` = direction (−1 or 1),
    /// `w`/`h` = box size at the start. The initial state is in [`TextEdit::scale_start`].
    Corner {
        sx: f64,
        sy: f64,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
}

impl TextEdit {
    /// Box as it would be saved with the current state (for preview and done). Without formatting before
    /// and after, it stays a plain text box without extra fields.
    pub(super) fn written(&self) -> Text {
        let mut value = self.value.clone();
        let runs = if text_of(&self.runs) == value.text {
            self.runs.clone()
        } else {
            sync_text(&self.runs, &value.text, None).runs
        };
        // Write as soon as the box carries any formatting before or after (even just field values
        // like alignment or background).
        if self.format.is_formatted()
            || !plain_runs(&norm_runs(&runs))
            || TextFormat::read(&value).is_formatted()
        {
            let mut format = self.format.clone();
            format.runs = runs;
            format.write(&mut value);
        }
        value
    }

    /// Sync `value.text` and pieces (in case the buffer was changed without the input field).
    pub(super) fn sync_runs(&mut self) {
        if text_of(&self.runs) != self.value.text {
            self.runs = sync_text(&self.runs, &self.value.text, None).runs;
        }
    }

    fn write_runs(&mut self) {
        self.sync_runs();
        self.value = self.written();
    }
}

pub(super) struct TextTap {
    start: egui::Pos2,
    started: web_time::Instant,
    max_move_sq: f32,
}

impl TextTap {
    pub(super) fn new(pos: egui::Pos2) -> Self {
        Self {
            start: pos,
            started: web_time::Instant::now(),
            max_move_sq: 0.0,
        }
    }
    pub(super) fn moved(&mut self, pos: egui::Pos2) {
        self.max_move_sq = self.max_move_sq.max(self.start.distance_sq(pos));
    }
    pub(super) fn released(mut self, pos: egui::Pos2) -> bool {
        self.moved(pos);
        self.started.elapsed() < std::time::Duration::from_millis(260) && self.max_move_sq < 49.0
    }
}

impl Editor {
    pub(super) fn open_text(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        // Text into a table: directly into the cell.
        if self.tool == super::Tool::Text
            && let Some(id) = self.table_at(x, y)
        {
            let cell = self.table_cell_at(&id, x, y);
            if let Err(error) = self.begin_inline_table(&id, cell) {
                self.pending_toast = Some(error);
            }
            return;
        }
        self.finish_text();
        // Pick text only, from top to bottom, using the core's hit testing.
        let existing = self.elements().iter().rev().find_map(|element| {
            if let Element::Text(text) = element {
                geom::pick_at(std::slice::from_ref(element), x, y, 6.0 / self.zoom as f64)
                    .map(|_| text.clone())
            } else {
                None
            }
        });
        let value = existing.clone().unwrap_or_else(|| {
            let mut text = Text {
                id: String::new(),
                text: String::new(),
                x,
                y,
                size: self.text_size * self.page_scale(),
                c: self.text_color as i32 as i64,
                extra: Default::default(),
            };
            // Font, alignment and style for new text boxes from the settings (text tool row).
            let align = self.text_align != kritzel_core::text::format::Align::Left;
            if self.text_font.is_some() || align {
                let mut format = TextFormat::read(&text);
                format.font = self.text_font;
                if align {
                    format.align = Some(self.text_align);
                }
                format.write(&mut text);
            }
            text
        });
        let new = existing.is_none();
        self.begin_text_draft(existing, value);
        // Bold/italic/underline/strikethrough default: the new box starts with one empty run in that style, typed
        // text joins it.
        if new
            && (self.text_bold || self.text_italic || self.text_underline || self.text_strike)
            && let Some(draft) = &mut self.text_edit
        {
            let mut run = kritzel_core::text::format::Run::plain("");
            run.style.b = self.text_bold;
            run.style.i = self.text_italic;
            run.style.u = self.text_underline;
            run.style.st = self.text_strike;
            draft.runs = vec![run];
        }
    }

    /// Android `insertDate`: today's date (DD.MM.YYYY, in English 3 Nov 2025) as a text box at the top left,
    /// selected right away.
    pub(super) fn insert_date(&mut self) -> Result<(), String> {
        self.finish_text();
        let size = self.text_size.max(14.0) * self.page_scale();
        let text = kritzel_core::locale::date(super::now_ms());
        let width = size * 0.6 * text.chars().count() as f64;
        let element = Element::Text(Text {
            id: "datum".into(),
            text,
            x: 0.0,
            y: 0.0,
            size,
            c: self.text_color as i32 as i64,
            extra: Default::default(),
        });
        let clipboard = kritzel_core::clipboard::Clipboard {
            elements: vec![element],
            images: Default::default(),
            covers: vec![],
        };
        let tool = self.tool;
        self.paste_clipboard(&clipboard, Some((36.0 + width / 2.0, 30.0 + size * 0.6)))?;
        self.tool = tool;
        Ok(())
    }

    /// A selected text box (hand, lasso, selection rectangle, tap, in any tool) becomes the same selection
    /// as with the text tool: same frame, same bar, tapping again writes. Only a single, unlocked
    /// box.
    pub(super) fn adopt_text_selection(&mut self) {
        if self.sel.len() != 1
            || self.text_edit.is_some()
            || self.object_touch.is_some()
            || self.read_only
            || self.alignment.is_some()
        {
            return;
        }
        let Some(text) = self.elements().iter().find_map(|e| match e {
            Element::Text(t) if t.id == self.sel[0] && !e.locked() => Some(t.clone()),
            _ => None,
        }) else {
            return;
        };
        self.begin_text_draft(Some(text.clone()), text);
    }

    /// Create a draft: an existing box selected, a new box straight into writing.
    fn begin_text_draft(&mut self, existing: Option<Text>, value: Text) {
        self.next_id += 1;
        let existing_hit = existing.is_some();
        let format = TextFormat::read(&value);
        self.text_edit = Some(TextEdit {
            existing,
            runs: format.runs.clone(),
            format,
            arrow: None,
            value,
            page_id: self.page_ref().id.clone(),
            // Tapping an existing box = select; new box = write right away (like the web app).
            mode: if existing_hit {
                TextMode::Selected
            } else {
                TextMode::Writing
            },
            drag: None,
            scale_start: None,
            marking: None,
            caret_at: None,
            history: None,
            change: None,
            focus: !existing_hit,
            screen_rect: None,
            toolbar_rect: None,
            marking_rects: Vec::new(),
            input_id: egui::Id::unique((
                "inline_text",
                self.file.meta.id.as_str(),
                super::now_ms(),
                self.next_id,
            )),
        });
        self.width_menu = false;
        self.shape_menu = false;
        self.sel.clear();
        self.sel_bar = None;
    }

    pub(super) fn finish_text(&mut self) {
        self.finish_note_card();
        let Some(mut draft) = self.text_edit.take() else {
            return;
        };
        draft.write_runs();
        if draft.page_id != self.page_ref().id
            || !draft.value.size.is_finite()
            || draft.value.size <= 0.0
        {
            return;
        }
        self.text_size = (draft.value.size / self.page_scale()).clamp(8.0, 64.0);
        self.text_color = draft.value.c as u32;
        if let Some(old) = draft.existing {
            if old == draft.value {
                return;
            }
            let Some(index) = self
                .elements()
                .iter()
                .position(|e| matches!(e, Element::Text(t) if t.id == old.id))
            else {
                return;
            };
            self.snapshot();
            self.cache.remove(&old.id);
            if draft.value.text.trim().is_empty() {
                self.elements_mut().remove(index);
            } else {
                self.elements_mut()[index] = Element::Text(draft.value);
            }
        } else if !draft.value.text.trim().is_empty() {
            self.next_id += 1;
            draft.value.id = format!("x{}-{}", super::now_ms(), self.next_id);
            self.snapshot();
            self.elements_mut().push(Element::Text(draft.value));
        }
    }

    pub(super) fn text_options_popup(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        let mut open = self.width_menu;
        egui::Popup::new(
            egui::Id::unique("text_options"),
            ui.ctx().clone(),
            Rect::from_min_size(self.width_anchor, vec2(1.0, 1.0)),
            ui.layer_id(),
        )
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(400.0);
            self.text_tool_options(ui, th, icons);
        });
        self.width_menu = open;
    }

    pub(super) fn text_style_controls(&mut self, ui: &mut Ui, th: &Theme) {
        let old_color = self.color();
        let mut color = old_color;
        // Text boxes have a palette of their own (the pens' unless chosen otherwise).
        color_choices(ui, &mut color, th, &self.text_palette);
        // Clamp the slider's display, never an imported element's stored size.
        let mut size = self.width().clamp(8.0, 64.0);
        ui.spacing_mut().slider_width = 180.0;
        let changed = ui
            .add(egui::Slider::new(&mut size, 8.0..=64.0).text(crate::i18n::t("Grösse")))
            .changed();
        if color != old_color {
            self.text_color = color;
            if let Some(draft) = &mut self.text_edit {
                draft.value.c = color as i32 as i64;
            }
        }
        if changed {
            self.set_width(size);
        }
    }

    pub(super) fn text_tool_options(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        ui.horizontal_wrapped(|ui| {
            self.text_style_controls(ui, th);
            if self.text_edit.is_some() {
                let (r, response) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
                icons.paint(ui.painter(), r.center(), 24.0, "m_check", th.ink);
                if response.on_hover_text(crate::i18n::t("Fertig")).clicked() {
                    self.finish_text();
                }
                let (r, response) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
                icons.paint(ui.painter(), r.center(), 24.0, "a_delete", th.ink);
                if response
                    .on_hover_text(crate::i18n::t("Text löschen"))
                    .clicked()
                {
                    if let Some(draft) = &mut self.text_edit {
                        draft.value.text.clear();
                    }
                    self.finish_text();
                }
            } else {
                ui.label(crate::i18n::t("Auf die Seite tippen und direkt schreiben"));
            }
        });
    }
}

fn color_choices(ui: &mut Ui, color: &mut u32, th: &Theme, palette: &[u32]) {
    ui.horizontal_wrapped(|ui| {
        for c in palette.iter().copied().chain([0xFFFFFFFF]) {
            let (rect, response) = ui.allocate_exact_size(vec2(28.0, 32.0), Sense::click());
            ui.painter().circle_filled(rect.center(), 10.0, argb(c));
            ui.painter().circle_stroke(
                rect.center(),
                if *color == c { 13.0 } else { 10.0 },
                Stroke::new(
                    if *color == c { 2.0 } else { 1.0 },
                    if *color == c { th.acc } else { Color32::GRAY },
                ),
            );
            if response
                .on_hover_text(crate::i18n::trs(format!("#{:06X}", c & 0xFFFFFF)))
                .clicked()
            {
                *color = c;
            }
        }
    });
}
