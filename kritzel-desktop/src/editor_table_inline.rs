//! Edit tables directly on the canvas (user request, 2026-11-08): tap or click a cell and type.
//! Tab, Enter and the arrow keys change the cell, "+" on the right and at the bottom adds columns and rows.
//! Every cell that is left is written to the source file right away; leaving the table creates one
//! undo step and the new image for older clients. The layout comes from `kritzel_core::linked_table`,
//! so that the edited table lies exactly over the drawn image.

use super::*;
use crate::host;
use kritzel_core::linked_table::{self, Grid, Table, TableLayout, TableLink};
use std::path::PathBuf;
use std::sync::mpsc;

/// Table currently being edited on the canvas.
pub(super) struct InlineTable {
    pub id: String,
    page: String,
    table: Table,
    base: Vec<u8>,
    path: Option<PathBuf>,
    write_source: bool,
    /// Pixels on the page per table point.
    scale: f64,
    cell: (usize, usize),
    text: String,
    focus: bool,
    /// Unwritten change of the current cell.
    unsaved: bool,
    /// Changed since the start (undo step and new image on leaving).
    changed: bool,
    /// A pen, finger or mouse press belongs to the table until release.
    pub grab: bool,
    /// Other corner of a selected range (for charts); the active cell is the one corner.
    anchor: Option<(usize, usize)>,
    /// Cell on which the current press started (dragging selects a range).
    press: Option<(usize, usize)>,
}

/// Bar above the table: label and the four chart types, in screen points from the top left corner.
fn chart_bar() -> Vec<(Rect, Option<kritzel_core::chart::ChartKind>)> {
    let top = -36.0;
    let mut items = vec![(
        Rect::from_min_size(pos2(0.0, top), vec2(BAR_LABEL, BAR_H)),
        None,
    )];
    let mut x = BAR_LABEL + 4.0;
    for kind in kritzel_core::chart::ChartKind::ALL {
        items.push((
            Rect::from_min_size(pos2(x, top), vec2(BAR_BUTTON, BAR_H)),
            Some(kind),
        ));
        x += BAR_BUTTON + 4.0;
    }
    items
}

const BAR_LABEL: f32 = 104.0;
const BAR_BUTTON: f32 = 62.0;
const BAR_H: f32 = 26.0;

/// Waiting for the location of a new table.
pub(super) type NewTableDialog = (mpsc::Receiver<Option<PathBuf>>, &'static str);

const NEW_COLS: usize = 3;
const NEW_ROWS: usize = 5;
/// Distance of the "+" buttons from the table edge in screen points.
const ADD_GAP: f32 = 14.0;
const ADD_RADIUS: f32 = 9.0;
const INK: Color32 = Color32::from_rgb(0x1F, 0x23, 0x28);

fn blank(kind: &str) -> Vec<u8> {
    if kind == "xlsx" {
        linked_table::xlsx::blank(NEW_COLS, NEW_ROWS)
    } else {
        linked_table::Csv::blank(NEW_COLS, NEW_ROWS)
    }
}

impl Editor {
    /// Create a new Excel or CSV file, link it and edit it right away. In the browser it stays in the notebook.
    pub(super) fn new_table(&mut self, ctx: &egui::Context, kind: &'static str) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let directory = self.path.as_ref().and_then(|p| p.parent()).map(Into::into);
            let filter: (&'static str, &'static [&'static str]) = if kind == "xlsx" {
                ("Excel-Mappe", &["xlsx"])
            } else {
                ("CSV-Tabelle", &["csv"])
            };
            self.new_table_dialog = Some((
                host::pick_save_path(
                    ctx,
                    "Neue Tabelle speichern",
                    format!("Tabelle.{kind}"),
                    filter,
                    directory,
                ),
                kind,
            ));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            let result = self.create_table(format!("Tabelle.{kind}"), blank(kind), None);
            if let Err(error) = result {
                self.pending_toast = Some(error);
            }
        }
    }

    /// Take over finished save dialogs for new tables (once per frame).
    pub(super) fn poll_new_table(&mut self) {
        let Some((dialog, kind)) = &self.new_table_dialog else {
            return;
        };
        let kind = *kind;
        let Ok(path) = dialog.try_recv() else {
            return;
        };
        self.new_table_dialog = None;
        let Some(mut path) = path else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(kind);
        }
        let bytes = blank(kind);
        let result = host::write_linked(&path, &bytes).and_then(|()| {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.create_table(name, bytes, Some(path))
        });
        if let Err(error) = result {
            self.pending_toast = Some(error);
        }
    }

    fn create_table(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        path: Option<PathBuf>,
    ) -> Result<(), String> {
        self.import_table(host::PickedFile { name, bytes, path })?;
        let id = self
            .sel
            .first()
            .cloned()
            .ok_or("Tabelle nicht eingefügt.")?;
        self.begin_inline_table(&id, Some((1, 0)))
    }

    fn table_element(&self, id: &str) -> Option<(kritzel_core::model::Image, TableLink)> {
        self.elements().iter().find_map(|e| match e {
            Element::Image(image) if image.id == id => {
                linked_table::link_of(image).map(|link| (image.clone(), link))
            }
            _ => None,
        })
    }

    /// Topmost table under a page point.
    pub(super) fn table_at(&self, x: f64, y: f64) -> Option<String> {
        self.elements().iter().rev().find_map(|e| match e {
            Element::Image(image)
                if linked_table::is_table(image)
                    && !e.locked()
                    && x >= image.x
                    && x <= image.x + image.w
                    && y >= image.y
                    && y <= image.y + image.h =>
            {
                Some(image.id.clone())
            }
            _ => None,
        })
    }

    /// Cell of a table under a page point (layout as drawn).
    pub(super) fn table_cell_at(&self, id: &str, x: f64, y: f64) -> Option<(usize, usize)> {
        let (image, link) = self.table_element(id)?;
        let loaded = self.load_linked(&link).ok()?;
        let layout = linked_table::layout(&loaded.table);
        let k = image.w / layout.width.max(1.0);
        layout.cell_at((x - image.x) / k, (y - image.y) / k)
    }

    /// Open a table for editing, at `cell` or in the first data row.
    pub(super) fn begin_inline_table(
        &mut self,
        id: &str,
        cell: Option<(usize, usize)>,
    ) -> Result<(), String> {
        self.finish_inline_table();
        self.finish_text();
        let (image, link) = self.table_element(id).ok_or("Tabelle nicht gefunden.")?;
        let loaded = self.load_linked(&link)?;
        if let Some(error) = &loaded.error {
            self.pending_toast = Some(error.clone());
        }
        let layout = linked_table::layout(&loaded.table);
        let cell = cell
            .filter(|(r, c)| *r < layout.rows && *c < layout.cols)
            .unwrap_or((1.min(layout.rows - 1), 0));
        // Formula cells show the formula while editing (`=SUMME(A1:A3)`), otherwise the value.
        let text = loaded.table.edit_text(cell.0, cell.1);
        self.inline_table = Some(Box::new(InlineTable {
            id: id.to_owned(),
            page: self.page_ref().id.clone(),
            scale: if link.w > 0.0 { image.w / link.w } else { 1.0 },
            table: loaded.table,
            base: loaded.base,
            path: loaded.path,
            write_source: loaded.write_source,
            cell,
            text,
            focus: true,
            unsaved: false,
            changed: false,
            grab: false,
            anchor: None,
            press: None,
        }));
        self.sel.clear();
        self.sel_bar = None;
        self.pointer.caret = None;
        self.invalidate_shapes();
        Ok(())
    }

    /// Writes the current cell to the source file (only if it was changed).
    fn commit_inline_cell(&mut self) {
        let Some(edit) = self.inline_table.as_deref_mut() else {
            return;
        };
        if !std::mem::take(&mut edit.unsaved) {
            return;
        }
        edit.changed = true;
        let Some(path) = edit.path.clone().filter(|_| edit.write_source) else {
            return;
        };
        let bytes = match edit.table.write() {
            Ok(bytes) => bytes,
            Err(error) => {
                self.pending_toast = Some(error);
                return;
            }
        };
        match host::read_linked(&path) {
            Ok(now) if now != edit.base => {
                // Someone changed the file in the meantime: do not overwrite; the changes stay in the notebook.
                edit.write_source = false;
                self.pending_toast = Some(format!(
                    "{} wurde ausserhalb geändert. Deine Eingaben bleiben im Heft; zum Abgleichen Rechtsklick › Aus Datei aktualisieren.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
                return;
            }
            Err(error) => {
                edit.write_source = false;
                self.pending_toast = Some(error);
                return;
            }
            Ok(_) => {}
        }
        match host::write_linked(&path, &bytes) {
            Ok(()) => edit.base = bytes,
            Err(error) => {
                self.pending_toast = Some(format!(
                    "Speichern in der Quelldatei fehlgeschlagen ({error}). Ist sie in einem anderen Programm geöffnet?"
                ));
            }
        }
    }

    /// Switch to another cell; write the current one first. A selected range ends.
    fn move_inline_cell(&mut self, row: usize, col: usize) {
        self.commit_inline_cell();
        let Some(edit) = self.inline_table.as_deref_mut() else {
            return;
        };
        edit.anchor = None;
        let layout = linked_table::layout(&edit.table);
        let (row, col) = (row.min(layout.rows - 1), col.min(layout.cols - 1));
        edit.cell = (row, col);
        edit.text = edit.table.edit_text(row, col);
        edit.focus = true;
    }

    fn add_inline_row(&mut self) {
        self.commit_inline_cell();
        let Some(edit) = self.inline_table.as_deref_mut() else {
            return;
        };
        edit.table.add_row();
        edit.unsaved = true;
        let (row, col) = (edit.table.row_count() - 1, edit.cell.1);
        self.move_inline_cell(row, col);
    }

    fn add_inline_column(&mut self) {
        self.commit_inline_cell();
        let Some(edit) = self.inline_table.as_deref_mut() else {
            return;
        };
        edit.table.add_column();
        edit.unsaved = true;
        let (row, col) = (edit.cell.0, edit.table.columns() - 1);
        self.move_inline_cell(row, col);
    }

    /// End editing: write the last cell, renew the image and embedded copy (one undo step).
    pub(super) fn finish_inline_table(&mut self) {
        if self.inline_table.is_none() {
            return;
        }
        self.commit_inline_cell();
        let Some(edit) = self.inline_table.take() else {
            return;
        };
        self.invalidate_shapes();
        if !edit.changed {
            return;
        }
        let result = edit
            .table
            .write()
            .and_then(|bytes| self.apply_table_data(&edit.page, &edit.id, bytes, &edit.table));
        if let Err(error) = result {
            self.pending_toast = Some(error);
        }
    }

    /// Types into the active cell like the input field (for tests without a window).
    #[cfg(test)]
    pub(super) fn type_into_cell(&mut self, text: &str) {
        if let Some(edit) = self.inline_table.as_deref_mut() {
            edit.text = text.to_owned();
            let (row, col) = edit.cell;
            edit.table.set_cell(row, col, text);
            edit.unsaved = true;
        }
    }

    /// Position of the edited table: origin on the page, scale and layout.
    fn inline_geometry(&self) -> Option<((f64, f64), f64, TableLayout)> {
        let edit = self.inline_table.as_deref()?;
        if edit.page != self.page_ref().id {
            return None;
        }
        let (image, _) = self.table_element(&edit.id)?;
        Some((
            (image.x, image.y),
            edit.scale,
            linked_table::layout(&edit.table),
        ))
    }

    /// Press on the canvas while editing: in the table, select a cell or trigger "+" (`true`);
    /// outside, end editing (`false`, the press continues normally).
    pub(super) fn inline_table_pointer(&mut self, x: f32, y: f32) -> bool {
        let Some(((ox, oy), k, layout)) = self.inline_geometry() else {
            self.finish_inline_table();
            return false;
        };
        let (x, y) = (x as f64, y as f64);
        let zoom = self.zoom.max(0.01) as f64;
        // Chart bar above the table (screen offset from the top left corner).
        let offset = pos2(((x - ox) * zoom) as f32, ((y - oy) * zoom) as f32);
        if let Some((_, kind)) = chart_bar().into_iter().find(|(r, _)| r.contains(offset)) {
            if let Some(kind) = kind {
                let range = self.inline_range();
                let id = self.inline_table.as_ref().map(|t| t.id.clone());
                self.finish_inline_table();
                if let Some(id) = id
                    && let Err(error) = self.insert_chart(&id, range, kind)
                {
                    self.pending_toast = Some(error);
                }
            }
            return true;
        }
        let (w, h) = (layout.width * k, layout.height * k);
        let reach = (ADD_RADIUS as f64 + 6.0) / zoom;
        let gap = ADD_GAP as f64 / zoom;
        let near = |cx: f64, cy: f64| (x - cx).hypot(y - cy) <= reach;
        if near(ox + w + gap, oy + h / 2.0) {
            self.add_inline_column();
        } else if near(ox + w / 2.0, oy + h + gap) {
            self.add_inline_row();
        } else if let Some((row, col)) = layout.cell_at((x - ox) / k, (y - oy) / k) {
            let shift = self.pointer.mods.shift;
            let current = self.inline_table.as_ref().map(|e| e.cell);
            if current != Some((row, col)) {
                self.move_inline_cell(row, col);
            }
            if let Some(edit) = self.inline_table.as_deref_mut() {
                // Shift+click extends the range; otherwise a new selection starts here.
                edit.anchor = if shift { edit.anchor.or(current) } else { None };
                edit.press = Some((row, col));
            }
        } else {
            self.finish_inline_table();
            return false;
        }
        if let Some(edit) = self.inline_table.as_deref_mut() {
            edit.grab = true;
        }
        true
    }

    /// Dragging over the cells selects a range (for charts). `true` while the press belongs to the table.
    pub(super) fn inline_table_drag(&mut self, x: f32, y: f32) -> bool {
        if !self.inline_table.as_ref().is_some_and(|t| t.grab) {
            return false;
        }
        let Some(((ox, oy), k, layout)) = self.inline_geometry() else {
            return true;
        };
        let Some(cell) = layout.cell_at((x as f64 - ox) / k, (y as f64 - oy) / k) else {
            return true;
        };
        let Some(press) = self.inline_table.as_ref().and_then(|t| t.press) else {
            return true;
        };
        if self.inline_table.as_ref().is_some_and(|t| t.cell != cell) {
            self.move_inline_cell(cell.0, cell.1);
            if let Some(edit) = self.inline_table.as_deref_mut() {
                edit.anchor = (cell != press).then_some(press);
            }
        }
        true
    }

    /// Selected range, if more than one cell is chosen.
    pub(super) fn inline_range(&self) -> Option<kritzel_core::chart::Range> {
        let edit = self.inline_table.as_deref()?;
        edit.anchor
            .filter(|a| *a != edit.cell)
            .map(|a| kritzel_core::chart::Range::between(a, edit.cell))
    }

    /// Table keys: Tab/Shift+Tab, Enter, arrow up/down, Esc.
    fn inline_table_keys(&mut self, ui: &Ui, input_id: egui::Id) {
        let focused = ui.memory(|m| m.focused().is_none_or(|id| id == input_id));
        if !focused {
            return;
        }
        let extend = ui.input_mut(|i| {
            [
                (egui::Key::ArrowUp, (-1, 0)),
                (egui::Key::ArrowDown, (1, 0)),
                (egui::Key::ArrowLeft, (0, -1)),
                (egui::Key::ArrowRight, (0, 1)),
            ]
            .into_iter()
            .find(|(key, _)| i.consume_key(egui::Modifiers::SHIFT, *key))
            .map(|(_, step)| step)
        });
        if let Some((dr, dc)) = extend {
            let Some(edit) = self.inline_table.as_deref() else {
                return;
            };
            let layout = linked_table::layout(&edit.table);
            let (row, col) = edit.cell;
            let anchor = edit.anchor.unwrap_or(edit.cell);
            let row = (row as i64 + dr).clamp(0, layout.rows as i64 - 1) as usize;
            let col = (col as i64 + dc).clamp(0, layout.cols as i64 - 1) as usize;
            self.move_inline_cell(row, col);
            if let Some(edit) = self.inline_table.as_deref_mut() {
                edit.anchor = Some(anchor);
            }
            return;
        }
        let (next, previous, enter, up, down, escape) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        let Some(edit) = self.inline_table.as_deref() else {
            return;
        };
        let layout = linked_table::layout(&edit.table);
        let (row, col) = edit.cell;
        if escape {
            self.finish_inline_table();
        } else if next {
            if col + 1 < layout.cols {
                self.move_inline_cell(row, col + 1);
            } else if row + 1 < layout.rows {
                self.move_inline_cell(row + 1, 0);
            } else {
                self.add_inline_row();
                self.move_inline_cell(row + 1, 0);
            }
        } else if previous {
            if col > 0 {
                self.move_inline_cell(row, col - 1);
            } else if row > 0 {
                self.move_inline_cell(row - 1, layout.cols - 1);
            }
        } else if enter || down {
            if row + 1 < layout.rows {
                self.move_inline_cell(row + 1, col);
            } else if enter {
                self.add_inline_row();
            }
        } else if up && row > 0 {
            self.move_inline_cell(row - 1, col);
        }
    }

    /// Draws the edited table on the canvas and places the input field over the active cell.
    pub(super) fn inline_table_ui(&mut self, ui: &mut Ui, th: &Theme, view: View) {
        self.poll_new_table();
        let input_id = ui.scope_id().with("inline_table_cell");
        if self.inline_table.is_some() {
            self.inline_table_keys(ui, input_id);
        }
        let Some(((ox, oy), k, layout)) = self.inline_geometry() else {
            return;
        };
        let Some(edit) = self.inline_table.as_deref_mut() else {
            return;
        };
        let zoom = view.zoom;
        let to_screen =
            |tx: f64, ty: f64| view.to_screen((ox + tx * k) as f32, (oy + ty * k) as f32);
        let outer = Rect::from_min_max(to_screen(0.0, 0.0), to_screen(layout.width, layout.height));
        let painter = ui.painter().clone();
        let font = (linked_table::FONT_SIZE * k) as f32 * zoom;
        let row_h = (linked_table::ROW_HEIGHT * k) as f32 * zoom;
        // Surface, header row, zebra stripes and grid as in the drawn image.
        painter.rect_filled(outer, CornerRadius::same(6), Color32::WHITE);
        let header = Rect::from_min_max(outer.min, pos2(outer.right(), outer.top() + row_h));
        painter.rect_filled(
            header,
            CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            },
            Color32::from_rgb(0xED, 0xF1, 0xF6),
        );
        for r in (2..layout.rows).step_by(2) {
            let top = outer.top() + r as f32 * row_h;
            painter.rect_filled(
                Rect::from_min_max(pos2(outer.left(), top), pos2(outer.right(), top + row_h)),
                CornerRadius::ZERO,
                Color32::from_rgb(0xF7, 0xF9, 0xFB),
            );
        }
        for r in 1..layout.rows {
            let y = outer.top() + r as f32 * row_h;
            let color = if r == 1 {
                Color32::from_rgb(0xC3, 0xCB, 0xD6)
            } else {
                Color32::from_rgb(0xE3, 0xE7, 0xEC)
            };
            painter.line_segment(
                [pos2(outer.left(), y), pos2(outer.right(), y)],
                Stroke::new(1.0, color),
            );
        }
        for c in 1..layout.cols {
            let x = to_screen(layout.col_x(c), 0.0).x;
            painter.line_segment(
                [
                    pos2(x, outer.top()),
                    pos2(x, outer.top() + layout.rows as f32 * row_h),
                ],
                Stroke::new(1.0, Color32::from_rgb(0xE3, 0xE7, 0xEC)),
            );
        }
        let pad = (linked_table::CELL_PAD * k) as f32 * zoom;
        for r in 0..layout.rows {
            for c in 0..layout.cols {
                if (r, c) == edit.cell {
                    continue;
                }
                let text = linked_table::shown(edit.table.cell(r, c));
                if text.is_empty() {
                    continue;
                }
                let [l, t, rr, b] = layout.cell_rect(r, c);
                let cell = Rect::from_min_max(to_screen(l, t), to_screen(rr, b));
                let family = if r == 0 {
                    egui::FontFamily::Name("inter600".into())
                } else {
                    egui::FontFamily::Proportional
                };
                let right = if r == 0 {
                    layout.numeric_cols[c]
                } else {
                    linked_table::numeric(edit.table.cell(r, c))
                };
                let galley = painter.layout_no_wrap(text, egui::FontId::new(font, family), INK);
                let x = if right {
                    cell.right() - pad - galley.size().x
                } else {
                    cell.left() + pad
                };
                let pos = pos2(x, cell.center().y - galley.size().y / 2.0);
                painter.with_clip_rect(cell).galley(pos, galley, INK);
            }
        }
        painter.rect_stroke(
            outer,
            CornerRadius::same(6),
            Stroke::new(1.0, Color32::from_rgb(0xB9, 0xC2, 0xCD)),
            StrokeKind::Inside,
        );
        // Selected range.
        if let Some(anchor) = edit.anchor.filter(|a| *a != edit.cell) {
            let range = kritzel_core::chart::Range::between(anchor, edit.cell);
            let [l, t, _, _] = layout.cell_rect(range.r0, range.c0);
            let [_, _, r, b] = layout.cell_rect(range.r1, range.c1);
            let area = Rect::from_min_max(to_screen(l, t), to_screen(r, b));
            painter.rect_filled(area, CornerRadius::ZERO, th.acc.gamma_multiply(0.12));
            painter.rect_stroke(
                area,
                CornerRadius::ZERO,
                Stroke::new(1.5, th.acc),
                StrokeKind::Middle,
            );
        }
        // Chart bar above the table.
        let origin = outer.min;
        for (rect, kind) in chart_bar() {
            let rect = rect.translate(origin.to_vec2());
            match kind {
                None => {
                    let label = if edit.anchor.is_some_and(|a| a != edit.cell) {
                        "Diagramm aus Auswahl"
                    } else {
                        "Diagramm"
                    };
                    painter.text(
                        rect.left_center() + vec2(2.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        crate::i18n::tx(label),
                        egui::FontId::proportional(12.0),
                        th.muted,
                    );
                }
                Some(kind) => {
                    painter.rect(
                        rect,
                        CornerRadius::same(13),
                        th.surface,
                        Stroke::new(1.0, th.line2),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        crate::i18n::tx(kind.label()),
                        egui::FontId::proportional(12.5),
                        th.ink,
                    );
                }
            }
        }
        // Active cell with input field.
        let [l, t, r, b] = layout.cell_rect(edit.cell.0, edit.cell.1);
        let cell = Rect::from_min_max(to_screen(l, t), to_screen(r, b));
        painter.rect_filled(cell, CornerRadius::ZERO, Color32::WHITE);
        let family = if edit.cell.0 == 0 {
            egui::FontFamily::Name("inter600".into())
        } else {
            egui::FontFamily::Proportional
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cell));
        let align = if edit.cell.0 > 0 && linked_table::numeric(&edit.text) {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::LEFT_CENTER
        };
        let output = egui::TextEdit::singleline(&mut edit.text)
            .id(input_id)
            // Tab changes the cell instead of the focus.
            .lock_focus(true)
            .font(egui::FontId::new(font, family))
            .text_color(INK)
            .frame(egui::Frame::new())
            .margin(egui::Margin::symmetric(pad as i8, 0))
            .desired_width(cell.width())
            .align(align)
            .show(&mut child);
        if output.response.changed() {
            edit.unsaved = true;
            let (row, col) = edit.cell;
            edit.table.set_cell(row, col, &edit.text);
        }
        if std::mem::take(&mut edit.focus) {
            output.response.request_focus();
        }
        ui.painter().rect_stroke(
            cell,
            CornerRadius::ZERO,
            Stroke::new(2.0, th.acc),
            StrokeKind::Middle,
        );
        // "+" for another column on the right and another row at the bottom.
        for (center, hint) in [
            (
                pos2(outer.right() + ADD_GAP, outer.center().y),
                "Spalte anfügen",
            ),
            (
                pos2(outer.center().x, outer.bottom() + ADD_GAP),
                "Zeile anfügen",
            ),
        ] {
            ui.painter()
                .circle(center, ADD_RADIUS, th.surface, Stroke::new(1.2, th.acc));
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                "+",
                egui::FontId::proportional(15.0),
                th.acc,
            );
            ui.interact(
                Rect::from_center_size(center, vec2(ADD_RADIUS * 2.0, ADD_RADIUS * 2.0)),
                ui.scope_id().with(hint),
                Sense::hover(),
            )
            .on_hover_text(crate::i18n::tx(hint));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, pen};
    use super::*;
    use crate::pen::Phase;

    fn frame(
        ed: &mut Editor,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        samples: Vec<crate::pen::Sample>,
    ) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                events,
                ..Default::default()
            },
            |ui| {
                ed.shortcuts(ui.ctx());
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        out.textures_delta.clear();
    }

    fn table_editor(dir: &std::path::Path, kind: &'static str) -> (Editor, PathBuf) {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let path = dir.join(format!("Messung.{kind}"));
        let bytes = blank(kind);
        std::fs::write(&path, &bytes).unwrap();
        ed.create_table(format!("Messung.{kind}"), bytes, Some(path.clone()))
            .unwrap();
        // Inserting pans the view to the table; for the tests page = screen.
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        (ed, path)
    }

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn typing_into_cells_writes_the_file_and_tab_enter_move_like_a_spreadsheet() {
        for kind in ["csv", "xlsx"] {
            let dir = std::env::temp_dir()
                .join(format!("kritzel-inline-{kind}-{}", super::super::now_ms()));
            std::fs::create_dir_all(&dir).unwrap();
            let (mut ed, path) = table_editor(&dir, kind);
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            assert_eq!(ed.inline_table.as_ref().unwrap().cell, (1, 0));
            frame(&mut ed, &ctx, vec![], vec![]);
            frame(&mut ed, &ctx, vec![egui::Event::Text("0,5".into())], vec![]);
            frame(
                &mut ed,
                &ctx,
                vec![key(egui::Key::Tab, Default::default())],
                vec![],
            );
            assert_eq!(ed.inline_table.as_ref().unwrap().cell, (1, 1));
            let saved =
                linked_table::Table::parse(kind, &std::fs::read(&path).unwrap(), None).unwrap();
            assert_eq!(
                saved.cell(1, 0),
                "0,5",
                "{kind}: nach dem Verlassen der Zelle in der Datei"
            );
            frame(&mut ed, &ctx, vec![egui::Event::Text("12".into())], vec![]);
            frame(
                &mut ed,
                &ctx,
                vec![key(egui::Key::Enter, Default::default())],
                vec![],
            );
            assert_eq!(ed.inline_table.as_ref().unwrap().cell, (2, 1));
            // Esc ends: one undo step, the image shows the new state.
            frame(
                &mut ed,
                &ctx,
                vec![key(egui::Key::Escape, Default::default())],
                vec![],
            );
            assert!(ed.inline_table.is_none());
            assert_eq!(ed.undo.len(), 2, "{kind}: Einfügen und Bearbeiten");
            let image = ed
                .elements()
                .iter()
                .find_map(|e| match e {
                    Element::Image(image) => Some(image.clone()),
                    _ => None,
                })
                .unwrap();
            let link = linked_table::link_of(&image).unwrap();
            let embedded = linked_table::data(&ed.file, &link).unwrap();
            let table = linked_table::Table::parse(kind, embedded, link.sheet.as_deref()).unwrap();
            assert_eq!((table.cell(1, 0), table.cell(1, 1)), ("0,5", "12"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn tapping_cells_switches_and_the_plus_buttons_grow_the_table() {
        let dir =
            std::env::temp_dir().join(format!("kritzel-inline-plus-{}", super::super::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mut ed, path) = table_editor(&dir, "csv");
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        frame(&mut ed, &ctx, vec![], vec![]);
        let ((ox, oy), k, layout) = ed.inline_geometry().unwrap();
        // Tap cell (3, 2) with the pen: no stroke, cell changed.
        let [l, t, r, b] = layout.cell_rect(3, 2);
        let at = pos2(
            (ox + (l + r) / 2.0 * k) as f32,
            (oy + (t + b) / 2.0 * k) as f32,
        );
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Up, at)]);
        assert_eq!(ed.inline_table.as_ref().unwrap().cell, (3, 2));
        assert_eq!(ed.elements().len(), 1, "kein Strich");
        // "+" on the right: new column, the active cell jumps into it.
        let plus = pos2(
            (ox + layout.width * k) as f32 + ADD_GAP,
            (oy + layout.height * k / 2.0) as f32,
        );
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Down, plus)]);
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Up, plus)]);
        let edit = ed.inline_table.as_ref().unwrap();
        assert_eq!((edit.table.columns(), edit.cell), (4, (3, 3)));
        // Tapping outside ends editing and writes everything.
        frame(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Down, pos2(700.0, 480.0))],
        );
        frame(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Up, pos2(700.0, 480.0))],
        );
        assert!(ed.inline_table.is_none());
        let saved = linked_table::Csv::parse(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved.columns(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dragging_over_cells_marks_a_range_and_the_bar_makes_a_chart_of_it() {
        let dir =
            std::env::temp_dir().join(format!("kritzel-inline-chart-{}", super::super::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let path = dir.join("Messung.csv");
        let bytes = "Zeit;Spannung;Strom\r\n0;1,5;12\r\n1;1,6;13\r\n2;1,8;15\r\n"
            .as_bytes()
            .to_vec();
        std::fs::write(&path, &bytes).unwrap();
        ed.create_table("Messung.csv".into(), bytes, Some(path))
            .unwrap();
        if let Some(Element::Image(image)) = ed.elements_mut().first_mut() {
            (image.x, image.y) = (60.0, 120.0);
        }
        ed.zoom = 1.0;
        ed.offset = Vec2::ZERO;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        frame(&mut ed, &ctx, vec![], vec![]);
        let ((ox, oy), k, layout) = ed.inline_geometry().unwrap();
        let center = |r: usize, c: usize| {
            let [l, t, rr, b] = layout.cell_rect(r, c);
            pos2(
                (ox + (l + rr) / 2.0 * k) as f32,
                (oy + (t + b) / 2.0 * k) as f32,
            )
        };
        // Drag from "Zeit" to the last voltage.
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Down, center(0, 0))]);
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Move, center(2, 1))]);
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Move, center(3, 1))]);
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Up, center(3, 1))]);
        let range = ed.inline_range().expect("Bereich markiert");
        assert_eq!(range, kritzel_core::chart::Range::between((0, 0), (3, 1)));
        assert_eq!(ed.elements().len(), 1, "kein Strich");
        // "Säulen" (columns) in the bar above the table.
        let (bar, _) = chart_bar()[2];
        let at = pos2(ox as f32, oy as f32) + bar.center().to_vec2();
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Down, at)]);
        frame(&mut ed, &ctx, vec![], vec![pen(Phase::Up, at)]);
        assert!(ed.inline_table.is_none());
        let chart = ed
            .elements()
            .iter()
            .find_map(|e| match e {
                Element::Image(i) => kritzel_core::chart::link_of(i),
                _ => None,
            })
            .expect("Diagramm eingefügt");
        assert_eq!(
            (chart.kind, chart.range),
            (kritzel_core::chart::ChartKind::Bar, range)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Visual check: `cargo test --lib inline_table_snapshot -- --ignored`, images under `target/onenote-qa/`.
    #[test]
    #[ignore]
    fn inline_table_snapshot() {
        use crate::qa_render;
        let text = "Versuch;Zeit (s);Spannung (V);Bemerkung\r\n1;0,0;1,50;Start\r\n2;0,5;1,62;\r\n3;1,0;1,71;leicht erwärmt\r\n";
        for (name, edit) in [("tabelle-bild", false), ("tabelle-bearbeiten", true)] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
            ed.import_table(host::PickedFile {
                name: "m.csv".into(),
                bytes: text.as_bytes().to_vec(),
                path: None,
            })
            .unwrap();
            let id = ed.sel[0].clone();
            ed.sel.clear();
            if let Some(Element::Image(image)) = ed.elements_mut().first_mut() {
                (image.x, image.y) = (40.0, 60.0);
            }
            ed.zoom = 1.0;
            ed.offset = Vec2::ZERO;
            if edit {
                ed.begin_inline_table(&id, Some((2, 3))).unwrap();
            }
            let mut output = None;
            for frame in 0..4 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(640.0, 320.0, frame), |ui| {
                    ed.canvas(
                        ui,
                        &Theme::LIGHT,
                        &crate::pen::PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                        true,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 640.0, 320.0, name);
        }
    }
}
