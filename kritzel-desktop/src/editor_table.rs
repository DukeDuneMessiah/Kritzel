//! Linked tables on the canvas (wish F21). The rules (CSV, drawing, linking) live in
//! `kritzel_core::linked_table`; here only drawing with resvg, file access via `host` and the cell editor.

use super::*;
use crate::host;
use kritzel_core::linked_table::{self, Grid, Table, TableLink};
use resvg::usvg;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// Freshly read table with its initial state.
pub(super) struct LoadedTable {
    pub table: Table,
    /// State at read time, to detect outside changes to the source file.
    pub base: Vec<u8>,
    pub path: Option<PathBuf>,
    /// The source file was readable and is written along on save.
    pub write_source: bool,
    pub error: Option<String>,
}

/// Open edit of a table.
pub(super) struct TableEdit {
    id: String,
    page: String,
    table: Table,
    /// State at open time, to detect outside changes to the source file.
    base: Vec<u8>,
    path: Option<PathBuf>,
    /// The source file was readable and is written along on save.
    write_source: bool,
    error: Option<String>,
    conflict: bool,
    changed: bool,
}

/// The built-in font for code (Hack).
pub(super) fn code_font() -> Option<&'static [u8]> {
    static FONT: OnceLock<Option<Arc<egui::FontData>>> = OnceLock::new();
    let font = FONT.get_or_init(|| egui::FontDefinitions::default().font_data.remove("Hack"));
    font.as_ref().map(|data| (*data.font).as_ref())
}

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(include_bytes!("../assets/inter-400.ttf").to_vec());
        db.load_font_data(include_bytes!("../assets/inter-600.ttf").to_vec());
        if let Some(font) = code_font() {
            db.load_font_data(font.to_vec());
        }
        Arc::new(db)
    })
    .clone()
}

/// Drawn table: PNG, pixels and size in pixels.
pub(super) type Drawn = (Vec<u8>, (u32, u32), (f64, f64));

/// Draws the table at double resolution as PNG.
pub(super) fn draw<G: Grid + ?Sized>(grid: &G) -> Result<Drawn, String> {
    rasterize(linked_table::render_svg(grid, "Inter"))
}

/// Rasterizes a core drawing (table, chart, Markdown card) with Inter at double resolution as PNG.
pub(super) fn rasterize(rendered: linked_table::Rendered) -> Result<Drawn, String> {
    let options = usvg::Options {
        fontdb: fonts(),
        font_family: "Inter".into(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&rendered.svg, &options).map_err(|e| e.to_string())?;
    const SCALE: f64 = 2.0;
    let (w, h) = (
        (rendered.width * SCALE).ceil() as u32,
        (rendered.height * SCALE).ceil() as u32,
    );
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(w, h).ok_or("Die Tabelle ist zu groß zum Zeichnen.")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(SCALE as f32, SCALE as f32),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied, PNG expects straight colors.
    let mut data = pixmap.take();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        &data,
        w,
        h,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| e.to_string())?;
    Ok((png, (w, h), (rendered.width, rendered.height)))
}

fn column_name(mut c: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            return name;
        }
        c = c / 26 - 1;
    }
}

impl Editor {
    pub(super) fn pick_table(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.start_picker(ctx, media::PickKind::Table);
        Ok(())
    }

    /// Inserts a chosen CSV or Excel file as a linked table at the insertion caret.
    pub(super) fn import_table(&mut self, file: host::PickedFile) -> Result<(), String> {
        let kind = linked_table::kind_for(&file.name);
        let table = Table::parse(kind, &file.bytes, None)?;
        let (png, pixels, size) = draw(&table)?;
        self.finish_text();
        let old = self.elements().to_vec();
        self.next_id += 1;
        let id = format!("tbl{}-{}", super::now_ms(), self.next_id);
        let page = self.page_ref().id.clone();
        linked_table::insert(
            &mut self.file,
            &page,
            &id,
            linked_table::Source {
                data: file.bytes,
                kind: kind.into(),
                sheet: table.sheet().map(Into::into),
                rel: file.path.as_deref().and_then(|source| {
                    linked_table::relative_path(self.path.as_deref()?.parent()?, source)
                }),
                path: file.path.map(|p| p.to_string_lossy().into_owned()),
            },
            png,
            pixels,
            size,
        )?;
        self.after_image_insert(old, id);
        Ok(())
    }

    /// The one selected table.
    pub(super) fn selected_table(&self) -> Option<(String, TableLink)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|e| match e {
            Element::Image(image) if &image.id == id => {
                linked_table::link_of(image).map(|link| (id.clone(), link))
            }
            _ => None,
        })
    }

    /// Source file of a table: the stored path or, if nothing is there, the same path relative to the notebook.
    pub(super) fn source_path(&self, link: &TableLink) -> Option<PathBuf> {
        let dir = self.path.as_deref().and_then(std::path::Path::parent);
        let candidates = linked_table::source_candidates(link, dir);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(found) = candidates.iter().find(|p| p.is_file()) {
            return Some(found.clone());
        }
        candidates.into_iter().next()
    }

    /// Reads the table fresh from the source file, otherwise from the copy in the notebook.
    pub(super) fn load_linked(&self, link: &TableLink) -> Result<LoadedTable, String> {
        let embedded = linked_table::data(&self.file, link)
            .ok_or("Die Tabellendaten fehlen im Heft.")?
            .to_vec();
        let path = self.source_path(link);
        let (base, error) = match &path {
            Some(path) => match host::read_linked(path) {
                Ok(bytes) => (bytes, None),
                Err(error) => (
                    embedded,
                    Some(format!(
                        "Die Quelldatei ist nicht erreichbar ({error}). Änderungen bleiben im Heft."
                    )),
                ),
            },
            None => (embedded, None),
        };
        let table = Table::parse(&link.kind, &base, link.sheet.as_deref())?;
        Ok(LoadedTable {
            table,
            write_source: path.is_some() && error.is_none(),
            base,
            path,
            error,
        })
    }

    pub(super) fn open_table_editor(&mut self) -> Result<(), String> {
        let (id, link) = self
            .selected_table()
            .ok_or("Bitte zuerst eine Tabelle auswählen.")?;
        let embedded = linked_table::data(&self.file, &link)
            .ok_or("Die Tabellendaten fehlen im Heft.")?
            .to_vec();
        let path = self.source_path(&link);
        let (base, error) = match &path {
            Some(path) => match host::read_linked(path) {
                Ok(bytes) => (bytes, None),
                Err(error) => (
                    embedded,
                    Some(format!(
                        "Die Quelldatei ist nicht erreichbar ({error}). Änderungen bleiben im Heft."
                    )),
                ),
            },
            None => (embedded, None),
        };
        let table = Table::parse(&link.kind, &base, link.sheet.as_deref())?;
        self.table = Some(Box::new(TableEdit {
            id,
            page: self.page_ref().id.clone(),
            table,
            write_source: path.is_some() && error.is_none(),
            base,
            path,
            error,
            conflict: false,
            changed: false,
        }));
        Ok(())
    }

    /// Replaces data and image of the table; undo shows the previous state.
    pub(super) fn apply_table_data(
        &mut self,
        page: &str,
        id: &str,
        bytes: Vec<u8>,
        table: &Table,
    ) -> Result<(), String> {
        let (png, _, size) = draw(table)?;
        let old = self.elements().to_vec();
        linked_table::update(
            &mut self.file,
            page,
            id,
            bytes,
            png,
            size,
            table.sheet().map(Into::into),
        )?;
        // Charts from this table show the new state (in the same undo step).
        self.refresh_charts(page, id, table);
        if page == self.page_ref().id {
            self.undo
                .push(kritzel_core::history::ElementEdit::Replace(old).into());
            self.redo.clear();
        }
        self.selection_scene = None;
        self.dirty = true;
        self.invalidate_shapes();
        Ok(())
    }

    /// Rereads the source file of the selected table. `true` if something changed.
    pub(super) fn refresh_table(&mut self) -> Result<bool, String> {
        let (id, link) = self
            .selected_table()
            .ok_or("Bitte zuerst eine Tabelle auswählen.")?;
        let path = self
            .source_path(&link)
            .ok_or("Diese Tabelle ist nur im Heft gespeichert.")?;
        let bytes = host::read_linked(&path)?;
        if linked_table::data(&self.file, &link) == Some(bytes.as_slice()) {
            return Ok(false);
        }
        let table = Table::parse(&link.kind, &bytes, link.sheet.as_deref())?;
        let page = self.page_ref().id.clone();
        self.apply_table_data(&page, &id, bytes, &table)?;
        Ok(true)
    }

    /// On open, syncs all linked tables with their source files. Unreachable files
    /// stay untouched. Returns the number of updated tables.
    pub fn refresh_linked_tables(&mut self) -> usize {
        let mut stale = Vec::new();
        for (page, content) in &self.file.pages {
            for element in &content.elements {
                if let Element::Image(image) = element
                    && let Some(link) = linked_table::link_of(image)
                    && let Some(path) = self.source_path(&link)
                    && let Ok(bytes) = host::read_linked(&path)
                    && linked_table::data(&self.file, &link) != Some(bytes.as_slice())
                {
                    stale.push((page.clone(), image.id.clone(), bytes, link));
                }
            }
        }
        let mut count = 0;
        for (page, id, bytes, link) in stale {
            let Ok(table) = Table::parse(&link.kind, &bytes, link.sheet.as_deref()) else {
                continue;
            };
            let Ok((png, _, size)) = draw(&table) else {
                continue;
            };
            if linked_table::update(&mut self.file, &page, &id, bytes, png, size, None).is_ok() {
                self.refresh_charts(&page, &id, &table);
                count += 1;
            }
        }
        if count > 0 {
            self.dirty = true;
            self.selection_scene = None;
            self.invalidate_shapes();
        }
        count
    }

    /// Writes the edit back. `force` also overwrites a source file changed in the meantime.
    fn save_table(&mut self, mut edit: Box<TableEdit>, force: bool) -> Result<(), Box<TableEdit>> {
        let bytes = match edit.table.write() {
            Ok(bytes) => bytes,
            Err(error) => {
                edit.error = Some(error);
                return Err(edit);
            }
        };
        if let Some(path) = edit
            .path
            .as_ref()
            .filter(|_| edit.write_source && bytes != edit.base)
        {
            if !force {
                match host::read_linked(path) {
                    Ok(now) if now != edit.base => {
                        edit.conflict = true;
                        return Err(edit);
                    }
                    Err(error) => {
                        edit.error = Some(error);
                        return Err(edit);
                    }
                    Ok(_) => {}
                }
            }
            if let Err(error) = host::write_linked(path, &bytes) {
                edit.error = Some(format!(
                    "Speichern in der Quelldatei fehlgeschlagen ({error}). Ist sie in einem anderen Programm geöffnet?"
                ));
                return Err(edit);
            }
        }
        if let Err(error) = self.apply_table_data(&edit.page, &edit.id, bytes, &edit.table) {
            edit.error = Some(error);
            return Err(edit);
        }
        self.pending_toast = Some(match edit.path.as_ref().filter(|_| edit.write_source) {
            Some(path) => format!(
                "Tabelle gespeichert und in {} zurückgeschrieben.",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            None => "Tabelle im Heft gespeichert.".into(),
        });
        Ok(())
    }

    pub(super) fn table_editor_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(mut edit) = self.table.take() else {
            return;
        };
        enum Choice {
            Save(bool),
            Reload,
            Cancel,
        }
        let mut choice = None;
        let screen = ui.ctx().content_rect().size();
        let modal = crate::material::modal(ui.ctx(), egui::Id::unique("table_editor"), |ui| {
            ui.set_max_width((screen.x * 0.85).max(320.0));
            ui.horizontal(|ui| {
                ui.heading(crate::i18n::t("Tabelle bearbeiten"));
                ui.add_space(8.0);
                let source = match &edit.path {
                    Some(path) if edit.write_source => format!(
                        "verknüpft mit {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    _ => "nur im Heft gespeichert".into(),
                };
                ui.label(egui::RichText::new(crate::i18n::tx(&source)).color(th.muted))
                    .on_hover_text(
                        edit.path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                    );
            });
            if edit.table.sheets().len() > 1 {
                let current = edit.table.sheet().unwrap_or_default().to_owned();
                let mut chosen = None;
                ui.add_enabled_ui(
                    !edit.changed || edit.table.sheet() != Some(&current),
                    |ui| {
                        egui::ComboBox::from_label(crate::i18n::t("Tabellenblatt"))
                            .selected_text(&current)
                            .show_ui(ui, |ui| {
                                for name in edit.table.sheets() {
                                    if ui.selectable_label(*name == current, name).clicked() {
                                        chosen = Some(name.clone());
                                    }
                                }
                            });
                    },
                )
                .response
                .on_disabled_hover_text(crate::i18n::t("Erst speichern oder abbrechen."));
                if let Some(name) = chosen.filter(|n| *n != current) {
                    match Table::parse("xlsx", &edit.base, Some(&name)) {
                        Ok(table) => {
                            edit.table = table;
                            // The new sheet should appear on the page.
                            edit.changed = true;
                        }
                        Err(error) => edit.error = Some(error),
                    }
                }
            }
            if let Some(error) = &edit.error {
                ui.colored_label(th.err, error);
            }
            ui.add_space(4.0);
            let cols = edit.table.columns().max(1);
            let widths: Vec<f32> = (0..cols)
                .map(|c| {
                    let chars = (0..edit.table.row_count().min(200))
                        .map(|r| edit.table.cell(r, c).chars().count())
                        .max()
                        .unwrap_or(0);
                    (chars as f32 * 7.5 + 16.0).clamp(64.0, 240.0)
                })
                .collect();
            let row_height = ui.spacing().interact_size.y + 2.0;
            egui::ScrollArea::horizontal()
                .id_salt("table_h")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized([34.0, 18.0], egui::Label::new(""));
                        for (c, w) in widths.iter().enumerate() {
                            ui.add_sized(
                                [*w, 18.0],
                                egui::Label::new(
                                    egui::RichText::new(column_name(c)).color(th.muted).small(),
                                ),
                            );
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("table_v")
                        .max_height((screen.y * 0.6).max(160.0))
                        .show_rows(ui, row_height, edit.table.row_count(), |ui, range| {
                            for r in range {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [34.0, row_height - 2.0],
                                        egui::Label::new(
                                            egui::RichText::new((r + 1).to_string())
                                                .color(th.muted)
                                                .small(),
                                        ),
                                    );
                                    for (c, w) in widths.iter().enumerate() {
                                        let id = egui::Id::unique(("table_cell", r, c));
                                        // Show the result; while editing, the formula (`=SUMME(…)`).
                                        let formula = edit.table.edit_text(r, c);
                                        let is_formula = formula.starts_with('=')
                                            && formula != edit.table.cell(r, c);
                                        let mut value = if ui.memory(|m| m.has_focus(id)) {
                                            formula.clone()
                                        } else {
                                            edit.table.cell(r, c).to_owned()
                                        };
                                        let mut field = egui::TextEdit::singleline(&mut value)
                                            .id(id)
                                            .desired_width(*w - 8.0);
                                        if r == 0 {
                                            field = field.font(egui::FontId::new(
                                                14.0,
                                                egui::FontFamily::Name("inter600".into()),
                                            ));
                                        }
                                        let locked = edit.table.locked(r, c);
                                        if locked {
                                            field = field.interactive(false);
                                        }
                                        let response = ui.add(field);
                                        if locked {
                                            response.on_hover_text(crate::i18n::t(
                                                "Geteilte oder Matrixformel: in Excel bearbeiten.",
                                            ));
                                        } else if is_formula && !response.has_focus() {
                                            response.on_hover_text(formula);
                                        } else if response.changed()
                                            && edit.table.set_cell(r, c, &value)
                                        {
                                            edit.changed = true;
                                        }
                                    }
                                });
                            }
                        });
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::t("Zeile hinzufügen")).clicked() {
                    edit.table.add_row();
                    edit.changed = true;
                }
                if ui.button(crate::i18n::t("Spalte hinzufügen")).clicked() {
                    edit.table.add_column();
                    edit.changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if edit.conflict {
                        if ui
                            .button(crate::i18n::t("Trotzdem überschreiben"))
                            .clicked()
                        {
                            choice = Some(Choice::Save(true));
                        }
                        if ui.button(crate::i18n::t("Neu laden")).clicked() {
                            choice = Some(Choice::Reload);
                        }
                        ui.colored_label(
                            th.err,
                            crate::i18n::t("Die Datei wurde inzwischen geändert."),
                        );
                    } else {
                        let save = egui::Button::new(
                            egui::RichText::new(crate::i18n::t("Speichern")).color(th.onacc),
                        )
                        .fill(th.acc);
                        if ui.add_enabled(edit.changed, save).clicked() {
                            choice = Some(Choice::Save(false));
                        }
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            choice = Some(Choice::Cancel);
                        }
                    }
                });
            });
        });
        if modal.should_close() && !edit.changed && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        match choice {
            None => self.table = Some(edit),
            Some(Choice::Cancel) => {}
            Some(Choice::Save(force)) => {
                if let Err(edit) = self.save_table(edit, force) {
                    self.table = Some(edit);
                }
            }
            Some(Choice::Reload) => {
                if let Some(path) = &edit.path {
                    let kind = edit.table.kind();
                    let sheet = edit.table.sheet().map(str::to_owned);
                    match host::read_linked(path)
                        .and_then(|b| Table::parse(kind, &b, sheet.as_deref()).map(|t| (b, t)))
                    {
                        Ok((bytes, table)) => {
                            edit.base = bytes;
                            edit.table = table;
                            edit.changed = false;
                            edit.conflict = false;
                            edit.error = None;
                        }
                        Err(error) => edit.error = Some(error),
                    }
                }
                self.table = Some(edit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kritzel_core::linked_table::{Csv, xlsx::Xlsx};

    fn csv_file(dir: &std::path::Path, text: &str) -> host::PickedFile {
        let path = dir.join("Messung.csv");
        std::fs::write(&path, text).unwrap();
        host::PickedFile {
            name: "Messung.csv".into(),
            bytes: text.as_bytes().to_vec(),
            path: Some(path),
        }
    }

    fn table_image(ed: &Editor) -> kritzel_core::model::Image {
        ed.elements()
            .iter()
            .find_map(|e| match e {
                Element::Image(image) => Some(image.clone()),
                _ => None,
            })
            .unwrap()
    }

    /// Visual check: `cargo test --lib table_snapshot -- --ignored`, image under `target/onenote-qa/`.
    #[test]
    #[ignore]
    fn table_snapshot() {
        let csv = Csv::parse(
            "Versuch;Zeit (s);Spannung (V);Strom (mA);Bemerkung\n1;0,0;1,50;12,4;Start\n2;0,5;1,62;13,1;\n3;1,0;1,71;\"13,9\";leicht erwärmt\n4;1,5;1,80;14,6;Wiederholung nötig, Kontakt locker\n"
                .as_bytes(),
        )
        .unwrap();
        let (png, _, _) = draw(&csv).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/onenote-qa");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("table.png"), png).unwrap();
    }

    #[test]
    fn column_names_continue_after_z() {
        assert_eq!(
            [0, 25, 26, 27, 701, 702].map(column_name),
            ["A", "Z", "AA", "AB", "ZZ", "AAA"]
        );
    }

    #[test]
    fn tables_render_crisp_pngs_with_text() {
        let csv = Csv::parse("Zeit;Spannung\n0;1,5\n".as_bytes()).unwrap();
        let (png, pixels, size) = draw(&csv).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((image.width(), image.height()), pixels);
        assert_eq!(pixels.0, (size.0 * 2.0).ceil() as u32);
        // Text is drawn: there are dark pixels in the header row.
        let dark = (0..image.width())
            .flat_map(|x| (0..52).map(move |y| (x, y)))
            .filter(|&(x, y)| image.get_pixel(x, y)[0] < 90)
            .count();
        assert!(dark > 40, "{dark}");
    }

    #[test]
    fn linked_tables_insert_edit_write_back_and_detect_outside_changes() {
        let dir = std::env::temp_dir().join(format!("kritzel-table-{}", super::super::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        let text = "Zeit;Spannung\r\n0;1,5\r\n1;2,0\r\n";
        ed.import_table(csv_file(&dir, text)).unwrap();
        let image = table_image(&ed);
        assert_eq!(ed.sel, vec![image.id.clone()]);
        assert!(ed.selected_table().is_some());
        let path = dir.join("Messung.csv");

        // Edit and write back: only the changed row changes.
        ed.open_table_editor().unwrap();
        let mut edit = ed.table.take().unwrap();
        edit.table.set_cell(2, 1, "2,5");
        ed.save_table(edit, false).ok().unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "Zeit;Spannung\r\n0;1,5\r\n1;2,5\r\n"
        );
        let edited = table_image(&ed);
        assert_ne!(edited.file, image.file);
        assert!((edited.x, edited.y) == (image.x, image.y));
        assert!(ed.can_undo());

        // An outside change during editing is detected instead of overwritten.
        ed.open_table_editor().unwrap();
        let mut edit = ed.table.take().unwrap();
        std::fs::write(&path, "Zeit;Spannung\r\n0;9\r\n").unwrap();
        edit.table.set_cell(1, 1, "7");
        let edit = ed.save_table(edit, false).err().unwrap();
        assert!(edit.conflict);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "Zeit;Spannung\r\n0;9\r\n"
        );
        ed.save_table(edit, true).ok().unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("0;7"));

        // Refresh from the file and on open.
        std::fs::write(&path, "Zeit;Spannung\r\n0;3\r\n").unwrap();
        assert!(ed.refresh_table().unwrap());
        assert!(!ed.refresh_table().unwrap());
        std::fs::write(&path, "Zeit;Spannung\r\n0;4\r\n").unwrap();
        assert_eq!(ed.refresh_linked_tables(), 1);
        assert_eq!(ed.refresh_linked_tables(), 0);
        let link = kritzel_core::linked_table::link_of(&table_image(&ed)).unwrap();
        assert_eq!(
            kritzel_core::linked_table::data(&ed.file, &link),
            Some(&b"Zeit;Spannung\r\n0;4\r\n"[..])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn excel_tables_write_values_back_keep_formulas_and_switch_sheets() {
        let dir = std::env::temp_dir().join(format!("kritzel-xlsx-{}", super::super::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Messung.xlsx");
        let book = kritzel_core::linked_table::xlsx::sample();
        std::fs::write(&path, &book).unwrap();
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.import_table(host::PickedFile {
            name: "Messung.xlsx".into(),
            bytes: book,
            path: Some(path.clone()),
        })
        .unwrap();
        let link = kritzel_core::linked_table::link_of(&table_image(&ed)).unwrap();
        assert_eq!(
            (link.kind.as_str(), link.sheet.as_deref()),
            ("xlsx", Some("Messung"))
        );
        assert!(link.src.ends_with(".xlsx"));

        ed.open_table_editor().unwrap();
        let mut edit = ed.table.take().unwrap();
        // Kritzel computes formulas itself: B3 = B2*2 follows the input immediately and is stored that way in the file.
        assert!(!edit.table.locked(2, 1));
        assert_eq!(edit.table.edit_text(2, 1), "=B2*2");
        edit.table.set_cell(1, 1, "2,5");
        assert_eq!(
            kritzel_core::linked_table::Grid::cell(&edit.table, 2, 1),
            "5"
        );
        ed.save_table(edit, false).ok().unwrap();
        let saved = Xlsx::parse(&std::fs::read(&path).unwrap(), None).unwrap();
        assert_eq!((saved.cell(1, 1), saved.cell(2, 1)), ("2,5", "5"));

        // Choose another sheet: the link remembers the sheet.
        ed.open_table_editor().unwrap();
        let mut edit = ed.table.take().unwrap();
        edit.table = Table::parse("xlsx", &edit.base, Some("Notizen")).unwrap();
        edit.table.set_cell(0, 0, "Hallo");
        ed.save_table(edit, false).ok().unwrap();
        let link = kritzel_core::linked_table::link_of(&table_image(&ed)).unwrap();
        assert_eq!(link.sheet.as_deref(), Some("Notizen"));
        let notes = Xlsx::parse(&std::fs::read(&path).unwrap(), Some("Notizen")).unwrap();
        assert_eq!(notes.cell(0, 0), "Hallo");
        assert_eq!(ed.refresh_linked_tables(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn links_survive_moving_the_notebook_together_with_its_files() {
        let root = std::env::temp_dir().join(format!("kritzel-move-{}", super::super::now_ms()));
        let (old, new) = (root.join("alt/Mathe"), root.join("neu/Mathe"));
        std::fs::create_dir_all(old.join("01 Kritzel")).unwrap();
        let text = "a;b\r\n1;2\r\n";
        std::fs::write(old.join("Messung.csv"), text).unwrap();
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.path = Some(old.join("01 Kritzel/Heft.kritzel"));
        ed.import_table(host::PickedFile {
            name: "Messung.csv".into(),
            bytes: text.as_bytes().to_vec(),
            path: Some(old.join("Messung.csv")),
        })
        .unwrap();
        let link = kritzel_core::linked_table::link_of(&table_image(&ed)).unwrap();
        assert_eq!(link.rel.as_deref(), Some("../Messung.csv"));
        // Move the whole storage location: the old path is gone, the relative one still works.
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(&old, &new).unwrap();
        ed.path = Some(new.join("01 Kritzel/Heft.kritzel"));
        std::fs::write(new.join("Messung.csv"), "a;b\r\n1;5\r\n").unwrap();
        assert_eq!(
            ed.source_path(&link),
            Some(new.join("01 Kritzel/../Messung.csv"))
        );
        assert_eq!(ed.refresh_linked_tables(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unlinked_tables_stay_editable_inside_the_notebook() {
        let mut ed = test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        ed.import_table(host::PickedFile {
            name: "a.csv".into(),
            bytes: b"a,b\n1,2\n".to_vec(),
            path: None,
        })
        .unwrap();
        ed.open_table_editor().unwrap();
        let mut edit = ed.table.take().unwrap();
        edit.table.set_cell(1, 1, "3");
        ed.save_table(edit, false).ok().unwrap();
        let link = kritzel_core::linked_table::link_of(&table_image(&ed)).unwrap();
        assert_eq!(
            kritzel_core::linked_table::data(&ed.file, &link),
            Some(&b"a,b\n1,3\n"[..])
        );
        assert!(ed.refresh_table().is_err());
    }
}
