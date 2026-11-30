//! Charts from tables (user request, 2026-11-08): select a range of the table and insert it next to it as a line,
//! column, scatter or pie chart. Rules and drawing in `kritzel_core::chart`; here insertion, redrawing when the table
//! data changes, and type switching.

use super::*;
use kritzel_core::chart::{self, ChartKind, ChartLink, Range};
use kritzel_core::linked_table::{self, Table};

/// Gap between the table and a new chart.
const GAP: f64 = 24.0;

impl Editor {
    /// Data of a table as stored in the notebook.
    fn table_data(
        &self,
        page: &str,
        table_id: &str,
    ) -> Option<(kritzel_core::model::Image, Table)> {
        let image = self
            .file
            .pages
            .get(page)?
            .elements
            .iter()
            .find_map(|e| match e {
                Element::Image(image) if image.id == table_id => Some(image.clone()),
                _ => None,
            })?;
        let link = linked_table::link_of(&image)?;
        let bytes = linked_table::data(&self.file, &link)?;
        let table = Table::parse(&link.kind, bytes, link.sheet.as_deref()).ok()?;
        Some((image, table))
    }

    /// Chart from a range of the table (without a range: the whole table) to the right of it or below.
    pub(super) fn insert_chart(
        &mut self,
        table_id: &str,
        range: Option<Range>,
        kind: ChartKind,
    ) -> Result<(), String> {
        let page = self.page_ref().clone();
        let (table_image, table) = self
            .table_data(&page.id, table_id)
            .ok_or("Tabelle nicht gefunden.")?;
        let range = range.unwrap_or_else(|| Range::whole(&table));
        let data = chart::data(&table, range)?;
        let rendered = chart::render_svg(&data, kind, "Inter");
        let (png, pixels, size) = table::rasterize(rendered)?;
        // As large as the table is scaled, at most page width.
        let k = linked_table::link_of(&table_image)
            .filter(|link| link.w > 0.0)
            .map_or(1.0, |link| table_image.w / link.w);
        let endless = page.endless == Some(true);
        let mut k = k.clamp(0.4, 2.0);
        if !endless {
            k = k.min(page.w * 0.9 / size.0);
        }
        let (w, h) = (size.0 * k, size.1 * k);
        let right = table_image.x + table_image.w + GAP;
        let at = if endless || right + w <= page.w {
            (right, table_image.y)
        } else {
            (
                table_image.x.min((page.w - w).max(0.0)),
                table_image.y + table_image.h + GAP,
            )
        };
        self.finish_text();
        let old = self.elements().to_vec();
        self.next_id += 1;
        let id = format!("chart{}-{}", super::now_ms(), self.next_id);
        let link = ChartLink {
            table: table_id.to_owned(),
            range,
            kind,
            w: size.0,
        };
        chart::insert(&mut self.file, &page.id, &id, link, png, pixels, (w, h), at)?;
        self.undo
            .push(kritzel_core::history::ElementEdit::Replace(old).into());
        self.redo.clear();
        self.dirty = true;
        self.selection_scene = None;
        self.select_tool(Tool::Lasso);
        self.select_inserted(vec![id]);
        self.invalidate_shapes();
        Ok(())
    }

    /// Redraw the charts of this table (without its own undo step). Ranges without numbers stay as they are.
    pub(super) fn refresh_charts(&mut self, page: &str, table_id: &str, table: &Table) {
        let Some(content) = self.file.pages.get(page) else {
            return;
        };
        let charts: Vec<(String, ChartLink)> = chart::charts_of(&content.elements, table_id)
            .into_iter()
            .filter_map(|image| Some((image.id.clone(), chart::link_of(image)?)))
            .collect();
        for (id, link) in charts {
            let Ok(data) = chart::data(table, link.range) else {
                continue;
            };
            let Ok((png, _, size)) = table::rasterize(chart::render_svg(&data, link.kind, "Inter"))
            else {
                continue;
            };
            let _ = chart::update(&mut self.file, page, &id, link, png, size);
        }
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    /// The one selected chart.
    pub(super) fn selected_chart(&self) -> Option<(String, ChartLink)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|e| match e {
            Element::Image(image) if &image.id == id => {
                chart::link_of(image).map(|link| (id.clone(), link))
            }
            _ => None,
        })
    }

    /// Switch the chart type (one undo step).
    pub(super) fn set_chart_kind(&mut self, kind: ChartKind) -> Result<(), String> {
        let (id, link) = self
            .selected_chart()
            .ok_or("Bitte zuerst ein Diagramm auswählen.")?;
        if link.kind == kind {
            return Ok(());
        }
        let page = self.page_ref().id.clone();
        let (_, table) = self
            .table_data(&page, &link.table)
            .ok_or("Die Tabelle zu diesem Diagramm fehlt auf der Seite.")?;
        let data = chart::data(&table, link.range)?;
        let (png, _, size) = table::rasterize(chart::render_svg(&data, kind, "Inter"))?;
        let old = self.elements().to_vec();
        chart::update(
            &mut self.file,
            &page,
            &id,
            ChartLink { kind, ..link },
            png,
            size,
        )?;
        self.undo
            .push(kritzel_core::history::ElementEdit::Replace(old).into());
        self.redo.clear();
        self.dirty = true;
        self.selection_scene = None;
        self.invalidate_shapes();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;

    fn with_table() -> (Editor, String) {
        let mut ed = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        ed.import_table(crate::host::PickedFile {
            name: "m.csv".into(),
            bytes: "Zeit;Spannung;Strom\r\n0;1,5;12\r\n1;1,6;13\r\n2;1,8;15\r\n"
                .as_bytes()
                .to_vec(),
            path: None,
        })
        .unwrap();
        let id = ed.sel[0].clone();
        (ed, id)
    }

    fn chart_image(ed: &Editor) -> kritzel_core::model::Image {
        ed.elements()
            .iter()
            .find_map(|e| match e {
                Element::Image(i) if chart::is_chart(i) => Some(i.clone()),
                _ => None,
            })
            .expect("Diagramm")
    }

    #[test]
    fn a_chart_lands_beside_its_table_follows_edits_and_changes_kind() {
        let (mut ed, table) = with_table();
        ed.insert_chart(
            &table,
            Some(Range::between((0, 0), (3, 1))),
            ChartKind::Line,
        )
        .unwrap();
        let first = chart_image(&ed);
        let table_image = match &ed.elements()[0] {
            Element::Image(i) => i.clone(),
            _ => panic!(),
        };
        assert!(
            first.x >= table_image.x + table_image.w || first.y >= table_image.y + table_image.h,
            "neben oder unter der Tabelle"
        );
        assert_eq!(ed.sel, std::slice::from_ref(&first.id));
        // Change the table: the chart gets a new image, size and position stay.
        ed.begin_inline_table(&table, Some((1, 1))).unwrap();
        ed.type_into_cell("9,9");
        ed.finish_inline_table();
        let redrawn = chart_image(&ed);
        assert_ne!(redrawn.file, first.file);
        assert_eq!(
            (redrawn.x, redrawn.y, redrawn.w, redrawn.h),
            (first.x, first.y, first.w, first.h)
        );
        // Switch type; undo shows the line again.
        ed.sel = vec![redrawn.id.clone()];
        ed.set_chart_kind(ChartKind::Bar).unwrap();
        assert_eq!(
            chart::link_of(&chart_image(&ed)).unwrap().kind,
            ChartKind::Bar
        );
        ed.do_undo();
        assert_eq!(
            chart::link_of(&chart_image(&ed)).unwrap().kind,
            ChartKind::Line
        );
    }

    #[test]
    fn a_range_without_numbers_is_refused() {
        let (mut ed, table) = with_table();
        assert!(
            ed.insert_chart(&table, Some(Range::between((0, 0), (0, 2))), ChartKind::Bar)
                .is_err()
        );
        assert_eq!(ed.elements().len(), 1);
    }

    /// Visual check: `cargo test --lib chart_snapshots -- --ignored`, images under `target/onenote-qa/`.
    #[test]
    #[ignore]
    fn chart_snapshots() {
        let table = Table::parse(
            "csv",
            "Monat;Umsatz;Kosten\r\nJan;10;4\r\nFeb;12,5;6\r\nMär;9;7\r\nApr;14;6,5\r\nMai;16,2;8\r\n".as_bytes(),
            None,
        )
        .unwrap();
        let measured = Table::parse(
            "csv",
            "Zeit (s);Spannung (V)\r\n0;1,50\r\n0,5;1,62\r\n1;1,71\r\n1,5;1,80\r\n2,5;2,02\r\n"
                .as_bytes(),
            None,
        )
        .unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/onenote-qa");
        std::fs::create_dir_all(&dir).unwrap();
        for kind in ChartKind::ALL {
            let source = if kind == ChartKind::Scatter {
                &measured
            } else {
                &table
            };
            let data = chart::data(source, Range::whole(source)).unwrap();
            let (png, _, _) = table::rasterize(chart::render_svg(&data, kind, "Inter")).unwrap();
            std::fs::write(dir.join(format!("diagramm-{}.png", kind.label())), png).unwrap();
        }
    }

    /// Example notebook with a linked Excel and CSV table and all chart types:
    /// `cargo test --lib example_notebook -- --ignored`, stored under `claude/beispiele/tabellen-diagramme/`.
    #[test]
    #[ignore]
    fn example_notebook() {
        use kritzel_core::linked_table::xlsx;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/tabellen-diagramme")
            .canonicalize()
            .unwrap_or_else(|_| {
                let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../claude/beispiele/tabellen-diagramme");
                std::fs::create_dir_all(&dir).unwrap();
                dir.canonicalize().unwrap()
            });
        // Free fall: distance and velocity, as an Excel workbook.
        let mut book = xlsx::Xlsx::parse(&xlsx::blank(3, 10), None).unwrap();
        for (c, name) in ["Zeit (s)", "Weg (m)", "Geschwindigkeit (m/s)"]
            .iter()
            .enumerate()
        {
            book.set_cell(0, c, name);
        }
        for i in 0..9 {
            let t = i as f64 * 0.1;
            let fmt = |v: f64| format!("{v:.3}").replace('.', ",");
            book.set_cell(i + 1, 0, &format!("{t:.1}").replace('.', ","));
            book.set_cell(i + 1, 1, &fmt(4.905 * t * t));
            book.set_cell(i + 1, 2, &fmt(9.81 * t));
        }
        let xlsx_path = dir.join("Messdaten.xlsx");
        let xlsx_bytes = book.write().unwrap();
        std::fs::write(&xlsx_path, &xlsx_bytes).unwrap();
        let csv_path = dir.join("Umsatz.csv");
        let csv_bytes = "Monat;Umsatz;Kosten\r\nJan;10;4\r\nFeb;12,5;6\r\nMär;9;7\r\nApr;14;6,5\r\nMai;16,2;8\r\nJun;18;8,5\r\n"
            .as_bytes()
            .to_vec();
        std::fs::write(&csv_path, &csv_bytes).unwrap();

        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-tabellen-diagramme",
            "title": "Beispiel: Tabellen und Diagramme",
            "folder": "",
            "pages": [kritzel_core::endless::new_page("p1".into())]
        }))
        .unwrap();
        let notebook = dir.join("Beispiel Tabellen und Diagramme.kritzel");
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook.clone()));
        let texts: Vec<Element> = serde_json::from_value(serde_json::json!([
            {"t":"x","id":"titel","text":"Tabellen und Diagramme","x":40,"y":24,"size":28,"c":-14540254},
            {"t":"x","id":"hinweis","text":"Tabelle antippen, dann eine Zelle antippen und tippen (Tab, Enter, Pfeile). Über Zellen ziehen markiert einen Bereich,\ndie Leiste über der Tabelle macht daraus ein Diagramm. Rechtsklick auf ein Diagramm wechselt den Typ. Änderungen gehen in Messdaten.xlsx und Umsatz.csv.","x":40,"y":66,"size":13,"c":-11184811}
        ]))
        .unwrap();
        ed.elements_mut().extend(texts);
        let place = |ed: &mut Editor, id: &str, x: f64, y: f64| {
            if let Some(Element::Image(image)) =
                ed.elements_mut().iter_mut().find(|e| e.id() == Some(id))
            {
                (image.x, image.y) = (x, y);
            }
        };
        ed.import_table(crate::host::PickedFile {
            name: "Messdaten.xlsx".into(),
            bytes: xlsx_bytes,
            path: Some(xlsx_path),
        })
        .unwrap();
        let fall = ed.sel[0].clone();
        place(&mut ed, &fall, 40.0, 130.0);
        ed.insert_chart(&fall, None, ChartKind::Line).unwrap();
        let id = ed.sel[0].clone();
        place(&mut ed, &id, 520.0, 130.0);
        ed.insert_chart(
            &fall,
            Some(Range::between((0, 0), (9, 1))),
            ChartKind::Scatter,
        )
        .unwrap();
        let id = ed.sel[0].clone();
        place(&mut ed, &id, 1030.0, 130.0);
        ed.import_table(crate::host::PickedFile {
            name: "Umsatz.csv".into(),
            bytes: csv_bytes,
            path: Some(csv_path),
        })
        .unwrap();
        let sales = ed.sel[0].clone();
        place(&mut ed, &sales, 40.0, 470.0);
        ed.insert_chart(&sales, None, ChartKind::Bar).unwrap();
        let id = ed.sel[0].clone();
        place(&mut ed, &id, 520.0, 470.0);
        ed.insert_chart(&sales, Some(Range::between((0, 0), (6, 1))), ChartKind::Pie)
            .unwrap();
        let id = ed.sel[0].clone();
        place(&mut ed, &id, 1030.0, 470.0);
        ed.sel.clear();
        ed.dirty = true;
        ed.save().unwrap();
        assert!(notebook.exists());
        eprintln!("Beispielheft: {}", notebook.display());
    }

    /// Visual check of the example notebook: `cargo test --lib example_notebook_snapshot -- --ignored`.
    #[test]
    #[ignore]
    fn example_notebook_snapshot() {
        use crate::qa_render;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/tabellen-diagramme/Beispiel Tabellen und Diagramme.kritzel");
        let file = crate::host::read_notebook(&path).unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let mut ed = Editor::new(file, Some(path));
        let mut output = None;
        for frame in 0..6 {
            ed.zoom = 0.6;
            ed.offset = vec2(10.0, 10.0);
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(960.0, 576.0, frame), |ui| {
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
        qa_render::save(&ctx, output.unwrap(), 960.0, 576.0, "beispielheft");
    }
}
