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
    /// Comments on characters of this box: their ranges follow every edit, their areas the layout (user report
    /// 2026-12-15: a line inserted above left the comment behind). Written to the comments with the box.
    pub(super) anchors: Vec<TextAnchor>,
    /// Text the ranges in `anchors` belong to.
    anchors_text: String,
    /// The box (at 0, 0) the areas in `anchors` were laid out for.
    anchors_for: Option<Text>,
}

/// A comment on characters of the open box.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TextAnchor {
    pub(super) comment: String,
    /// Commented characters; `None` once all of them were deleted (the comment then refers to the whole box).
    pub(super) range: Option<(usize, usize)>,
    /// Their areas relative to the box (page points), `[l, t, r, b]`.
    pub(super) r: Vec<[f64; 4]>,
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

    /// The box with its handles or its bar lies at this screen position: a press there belongs to the box (and its
    /// page), also where it reaches over another page (user report 2026-12-15: a bar button over the page above
    /// switched to that page and closed the box).
    pub(super) fn covers(&self, pos: egui::Pos2) -> bool {
        self.toolbar_rect.is_some_and(|bar| bar.contains(pos))
            || self
                .screen_rect
                .is_some_and(|r| r.expand(super::text_frame::GRIP_MARGIN).contains(pos))
    }

    fn write_runs(&mut self) {
        self.sync_runs();
        self.value = self.written();
        self.follow_text();
    }

    /// The commented ranges follow the text as it is now (one edit since the last call).
    fn follow_text(&mut self) {
        if self.anchors.is_empty() || self.anchors_text == self.value.text {
            return;
        }
        for anchor in &mut self.anchors {
            anchor.range = anchor.range.and_then(|(from, to)| {
                kritzel_core::comments::remap_range(&self.anchors_text, &self.value.text, from, to)
            });
        }
        self.anchors_text.clone_from(&self.value.text);
    }

    /// Ranges and areas of the box's comments for its current state (areas laid out again only when the box changed;
    /// nothing to do for a box without comments on its words).
    pub(super) fn follow_anchors(&mut self, painter: &egui::Painter) {
        if self.anchors.is_empty() {
            return;
        }
        self.follow_text();
        let mut basis = self.written();
        (basis.x, basis.y) = (0.0, 0.0);
        if self.anchors_for.as_ref() == Some(&basis) {
            return;
        }
        let format = TextFormat::read(&basis);
        let measure = crate::text_render::EguiMeasure(painter);
        for anchor in &mut self.anchors {
            anchor.r = anchor.range.map_or_else(Vec::new, |(from, to)| {
                kritzel_core::text::geometry::range_rects(&basis, &format, &measure, from, to)
            });
        }
        self.anchors_for = Some(basis);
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
        let existing = self.text_box_hit(x, y);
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

    /// Text box at a page point (only text, from top to bottom, using the core's hit testing).
    fn text_box_hit(&self, x: f64, y: f64) -> Option<Text> {
        self.elements()
            .iter()
            .rev()
            .find_map(|element| match element {
                Element::Text(text) => {
                    geom::pick_at(std::slice::from_ref(element), x, y, 6.0 / self.zoom as f64)
                        .map(|_| text.clone())
                }
                _ => None,
            })
    }

    /// Whether a text box lies at the page point.
    pub(super) fn text_box_at(&self, x: f64, y: f64) -> bool {
        self.text_box_hit(x, y).is_some()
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
        // Comments on words of this box.
        let anchors: Vec<TextAnchor> = existing
            .as_ref()
            .map(|text| {
                self.elements()
                    .iter()
                    .filter_map(|e| match e {
                        Element::Comment(c) => match kritzel_core::comments::anchor(c) {
                            Some(kritzel_core::comments::Anchor::Text { id, from, to, r })
                                if id == text.id =>
                            {
                                Some(TextAnchor {
                                    comment: c.id.clone(),
                                    range: Some((from, to)),
                                    r,
                                })
                            }
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.text_edit = Some(TextEdit {
            anchors,
            anchors_text: value.text.clone(),
            anchors_for: None,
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
                // Comments on its words move with them, in the same undo step.
                for anchor in draft.anchors {
                    for element in self.elements_mut().iter_mut() {
                        if let Element::Comment(c) = element
                            && c.id == anchor.comment
                        {
                            kritzel_core::comments::set_text_range(c, anchor.range, anchor.r);
                            break;
                        }
                    }
                }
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
