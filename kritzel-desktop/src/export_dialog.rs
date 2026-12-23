//! Export dialog "Als PDF exportieren" (export as PDF, modeled on GoodNotes): pages, format and quality, which content
//! comes along, file name, open afterwards. The rules (filters, vector possible?) live in the core
//! (`kritzel_core::pdf_export`); here only the choices are made. The location comes from the system file dialog
//! after "Exportieren …" (export).

use crate::theme::{Theme, W, font};
use eframe::egui::{self, RichText};
use kritzel_core::model::DocMeta;
use kritzel_core::pdf_export::{
    DPI_CHOICES, ExportOptions, PageChoice, format_page_ranges, parse_page_ranges,
    vector_blocker_for,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pages {
    All,
    Current,
    Odd,
    Even,
    /// Typed like in a printer dialog: "1-4, 6-8, 12".
    Range,
}

/// What the dialog returns at the end.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRequest {
    pub options: ExportOptions,
    /// Page indices from 0, in notebook order.
    pub pages: Vec<usize>,
    /// File name without extension.
    pub name: String,
    /// New Android app: open the share sheet afterwards (instead of "open"). Not a stored setting.
    pub share: bool,
}

pub enum Outcome {
    Export(ExportRequest),
    Cancel,
}

pub struct ExportDialog {
    pub options: ExportOptions,
    pages: Pages,
    /// Range as typed, page numbers from 1 as in the page bar ("1-4, 6-8, 12").
    range: String,
    name: String,
    current: usize,
    count: usize,
    /// Rows of the notebook: each page with its comment pages (`kritzel_core::page_attach`). The choice counts
    /// rows (page numbers as shown), the export takes the comment pages along if wanted.
    rows: Vec<Vec<usize>>,
    /// The notebook is exactly one PDF: all pages go onto the original (vector for the background too).
    pub fits_original: bool,
    /// New Android app: share the PDF afterwards (only this export, not in the settings).
    pub share_after: bool,
}

impl ExportDialog {
    pub fn new(options: ExportOptions, title: &str, current: usize, count: usize) -> Self {
        let name = kritzel_core::library::clean_name(title);
        Self {
            options,
            pages: Pages::All,
            range: String::new(),
            name: if name.is_empty() {
                "Kritzel".into()
            } else {
                name
            },
            current,
            count,
            rows: (0..count).map(|i| vec![i]).collect(),
            fits_original: false,
            share_after: false,
        }
    }

    /// Count pages as shown: comment pages belong to their page (`rows` from `page_attach::rows`, `current`
    /// the index of the current page).
    pub fn with_rows(mut self, rows: Vec<Vec<usize>>, current: usize) -> Self {
        self.current = rows.iter().position(|r| r.contains(&current)).unwrap_or(0);
        self.count = rows.len();
        self.rows = rows;
        self
    }

    /// Opened from selected pages (page indices from 0, also comment pages): "Bereich" with their page numbers.
    pub fn with_pages(mut self, pages: &[usize]) -> Self {
        let numbers: Vec<usize> = pages
            .iter()
            .filter_map(|p| self.rows.iter().position(|r| r.contains(p)))
            .collect();
        if !numbers.is_empty() {
            self.pages = Pages::Range;
            self.range = format_page_ranges(&numbers);
        }
        self
    }

    /// The notebook has comment pages: the dialog offers to leave them out.
    fn has_attached(&self) -> bool {
        self.rows.iter().any(|r| r.len() > 1)
    }

    /// Chosen page numbers (rows, from 0), or why the typed range is not valid.
    fn chosen(&self) -> Result<Vec<usize>, String> {
        let choice = match self.pages {
            Pages::All => PageChoice::All,
            Pages::Current => PageChoice::One(self.current),
            Pages::Odd => PageChoice::Odd,
            Pages::Even => PageChoice::Even,
            Pages::Range => return parse_page_ranges(&self.range, self.count),
        };
        Ok(choice.indices(self.count))
    }

    /// Chosen pages (indices from 0), each followed by its comment pages if they go along.
    pub fn indices(&self) -> Vec<usize> {
        kritzel_core::page_attach::export_order(
            &self.rows,
            &self.chosen().unwrap_or_default(),
            self.options.attached_pages,
        )
    }

    /// Result on "Exportieren …" (export).
    pub fn request(&self) -> ExportRequest {
        ExportRequest {
            options: self.options.clone(),
            pages: self.indices(),
            name: self.name.trim().to_string(),
            share: self.share_after,
        }
    }

    /// Draw the dialog in the style of the other dialogs (frame like "Fächer und Ablagen" / subjects and storage
    /// locations, cards, switches and segments as in the settings). `meta` for checking whether the chosen pages can go
    /// as vector.
    pub fn ui(&mut self, ctx: &egui::Context, meta: &DocMeta, th: &Theme) -> Option<Outcome> {
        use crate::settings_ui::section;
        let mut outcome = None;
        let pages = self.indices();
        let blocker = vector_blocker_for(meta, &pages, &self.options);
        let on_original = self.fits_original
            && self.pages == Pages::All
            && self.options.vector
            && self.options.pdf_backgrounds
            && !self.options.covers;
        let blocker = if on_original { None } else { blocker };
        let raster = !self.options.vector || blocker.is_some();
        // Vector with individual image pages (on the desktop); in the browser only pure vector exists.
        let mixed = self.options.vector && blocker.is_some();
        let width = (ctx.content_rect().width() - 56.0).clamp(300.0, 640.0);
        let height = (ctx.content_rect().height() - 220.0).max(160.0);
        let modal = egui::Modal::new(egui::Id::unique("kritzel_pdf_export_dialog"))
            .frame(
                egui::Frame::new()
                    .fill(crate::material::dialog_fill(th, th.bg))
                    .stroke(crate::material::dialog_stroke(egui::Stroke::new(1.0, th.line2)))
                    .corner_radius(crate::material::dialog_radius(20.0))
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(width);
                crate::material::style_if_android(ui, th);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.label(
                    RichText::new(crate::i18n::t("Als PDF exportieren"))
                        .font(font(21.0, W::Semi))
                        .color(th.ink),
                );
                ui.label(
                    RichText::new(
                        crate::i18n::t("Seiten und Inhalte wählen. Den Speicherort fragt Kritzel danach; die Wahl bleibt für den nächsten Export."),
                    )
                    .font(font(13.0, W::Regular))
                    .color(th.muted),
                );
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        section(ui, "Datei", th, |c| {
                            let name = &mut self.name;
                            c.row("Dateiname", Some("Ohne Endung; .pdf kommt dazu."), |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(name)
                                        .desired_width(200.0)
                                        .hint_text(crate::i18n::t("Kritzel")),
                                );
                            });
                        });
                        let all = format!("Alle ({})", self.count);
                        let current = format!("Aktuelle ({})", self.current + 1);
                        let range_error = self.chosen().err();
                        section(ui, "Seiten", th, |c| {
                            let before = self.pages;
                            c.choice(
                                &mut self.pages,
                                &[
                                    (Pages::All, all.as_str()),
                                    (Pages::Current, current.as_str()),
                                    (Pages::Odd, "Ungerade Seiten"),
                                    (Pages::Even, "Gerade Seiten"),
                                    (Pages::Range, "Bereich"),
                                ],
                                "Welche Seiten",
                                None,
                            );
                            if self.pages == Pages::Range {
                                if before != Pages::Range && self.range.trim().is_empty() {
                                    // Start from the current page, like a printer dialog.
                                    self.range = (self.current + 1).to_string();
                                }
                                let help = range_error
                                    .as_deref()
                                    .unwrap_or("Einzelne Seiten und Bereiche, z. B. 1-4, 6-8, 12");
                                let range = &mut self.range;
                                c.row("Seitenzahlen", Some(help), |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(range)
                                            .desired_width(200.0)
                                            .hint_text(crate::i18n::t("1-4, 6-8, 12")),
                                    );
                                });
                            }
                        });
                        section(ui, "Format", th, |c| {
                            let help = match blocker {
                                Some(reason) if self.options.vector => reason,
                                _ if self.options.vector => {
                                    "Striche, Formen und Text bleiben bei jedem Zoom scharf; Text ist auswählbar."
                                }
                                _ => "Jede Seite als Bild, genau wie auf dem Bildschirm.",
                            };
                            c.choice(
                                &mut self.options.vector,
                                &[(true, "Vektor"), (false, "Bild")],
                                "Ausgabe",
                                Some(help),
                            );
                            if raster {
                                let labels: Vec<String> = DPI_CHOICES
                                    .iter()
                                    .map(|(dpi, label)| format!("{label} {dpi}"))
                                    .collect();
                                let options: Vec<(u32, &str)> = DPI_CHOICES
                                    .iter()
                                    .zip(&labels)
                                    .map(|((dpi, _), label)| (*dpi, label.as_str()))
                                    .collect();
                                c.choice(
                                    &mut self.options.dpi,
                                    &options,
                                    "Bildqualität",
                                    Some("Punkte je Zoll; höher ist schärfer und grösser."),
                                );
                            }
                        });
                        let has_attached = self.has_attached();
                        section(ui, "Inhalt", th, |c| {
                            let o = &mut self.options;
                            c.switch(&mut o.drawings, "Handschrift, Formen und Diagramme", None);
                            c.switch(&mut o.text, "Textfelder", None);
                            c.switch(&mut o.images, "Bilder und Tabellen", None);
                            c.switch(
                                &mut o.template,
                                "Seitenvorlage",
                                Some("Linien, Karos und Punkte; die Papierfarbe bleibt."),
                            );
                            c.switch(&mut o.pdf_backgrounds, "PDF-Hintergründe", None);
                            c.switch(
                                &mut o.comments,
                                "Kommentare",
                                Some("Im Vektor-Export mit Nummern auf der Seite und eigenen Kommentarseiten."),
                            );
                            if has_attached {
                                c.switch(
                                    &mut o.attached_pages,
                                    "Angehängte Seiten",
                                    Some("Kommentarseiten neben einer Seite kommen nach ihrer Seite."),
                                );
                            }
                            c.switch(
                                &mut o.covers,
                                "Lernabdeckungen (Klebeband)",
                                Some("Standard aus: Die PDF zeigt, was unter dem Klebeband steht."),
                            );
                        });
                        section(ui, "Danach", th, |c| {
                            c.switch(&mut self.options.open_after, "PDF nach dem Export öffnen", None);
                            if cfg!(target_os = "android") {
                                c.switch(
                                    &mut self.share_after,
                                    "PDF danach teilen",
                                    Some("Öffnet das Teilen-Menü; ersetzt „öffnen“."),
                                );
                            }
                        });
                    });
                let n = pages.len();
                let kind = if on_original {
                    "Vektor auf der Original-PDF"
                } else if mixed {
                    "Vektor, einzelne Seiten als Bild"
                } else if raster {
                    "Bild"
                } else {
                    "Vektor"
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(match n {
                            0 if self.pages == Pages::Range && !self.range.trim().is_empty() => {
                                crate::i18n::t("Bereich prüfen").to_string()
                            }
                            0 => crate::i18n::t("Keine Seite gewählt").to_string(),
                            1 => crate::i18n::trs(format!("1 Seite · {kind}")),
                            n => crate::i18n::trs(format!("{n} Seiten · {kind}")),
                        })
                        .font(font(13.0, W::Medium))
                        .color(th.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ok = n > 0;
                        let export = ui
                            .add_enabled(
                                ok,
                                egui::Button::new(
                                    RichText::new(crate::i18n::t("Exportieren …"))
                                        .font(font(14.0, W::Semi))
                                        .color(th.onacc),
                                )
                                .fill(th.acc)
                                .corner_radius(10.0)
                                .min_size(egui::vec2(120.0, 36.0)),
                            )
                            .on_hover_text(crate::i18n::t("Speicherort wählen und die PDF schreiben"));
                        let cancel = ui.add(
                            egui::Button::new(RichText::new(crate::i18n::t("Abbrechen")).font(font(14.0, W::Medium)))
                                .corner_radius(10.0)
                                .min_size(egui::vec2(100.0, 36.0)),
                        );
                        if export.clicked() {
                            outcome = Some(Outcome::Export(self.request()));
                        }
                        if cancel.clicked() {
                            outcome = Some(Outcome::Cancel);
                        }
                    });
                });
            });
        if outcome.is_none() && modal.should_close() {
            outcome = Some(Outcome::Cancel);
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_follow_the_choice_and_the_name_comes_from_the_title() {
        let mut d = ExportDialog::new(ExportOptions::default(), "Mathe: Kapitel 4", 2, 5);
        assert_eq!(d.indices(), [0, 1, 2, 3, 4]);
        d.pages = Pages::Current;
        assert_eq!(d.indices(), [2]);
        d.pages = Pages::Range;
        d.range = "4-2".into();
        assert_eq!(d.indices(), [1, 2, 3]);
        d.range = "1, 3-5".into();
        assert_eq!(d.indices(), [0, 2, 3, 4]);
        d.pages = Pages::Odd;
        assert_eq!(d.indices(), [0, 2, 4]);
        d.pages = Pages::Even;
        assert_eq!(d.indices(), [1, 3]);
        d.pages = Pages::Range;
        d.range = "9".into();
        assert!(d.indices().is_empty() && d.chosen().is_err(), "no page 9");
        d.range = "2-4".into();
        let request = d.request();
        assert_eq!(request.pages, [1, 2, 3]);
        assert!(!request.name.is_empty() && !request.name.contains(':'));
        assert!(!request.options.covers);
    }

    #[test]
    fn page_numbers_count_rows_and_comment_pages_follow_their_page_or_stay_out() {
        // Pages 0 and 2, page 1 is the comment page of page 0, page 3 that of page 2.
        let rows = vec![vec![0, 1], vec![2, 3], vec![4]];
        let mut d = ExportDialog::new(ExportOptions::default(), "Heft", 3, 5).with_rows(rows, 3);
        assert_eq!(
            (d.count, d.current),
            (3, 1),
            "3 pages, the current is page 2"
        );
        assert_eq!(d.indices(), [0, 1, 2, 3, 4]);
        d.pages = Pages::Current;
        assert_eq!(d.indices(), [2, 3]);
        d.options.attached_pages = false;
        assert_eq!(d.indices(), [2]);
        d.pages = Pages::Range;
        d.range = "2-3".into();
        assert_eq!(d.indices(), [2, 4]);
        assert!(d.has_attached());
    }

    #[test]
    fn opened_from_selected_pages_the_range_holds_their_numbers() {
        // Page 1 is the comment page of page 0: choosing it means page number 1.
        let rows = vec![vec![0, 1], vec![2], vec![3], vec![4], vec![5]];
        let d = ExportDialog::new(ExportOptions::default(), "Heft", 0, 6)
            .with_rows(rows, 0)
            .with_pages(&[1, 2, 3, 5]);
        assert_eq!(d.pages, Pages::Range);
        assert_eq!(d.range, "1-3, 5");
        assert_eq!(d.indices(), [0, 1, 2, 3, 5]);
        let plain = ExportDialog::new(ExportOptions::default(), "Heft", 0, 3).with_pages(&[]);
        assert_eq!(plain.pages, Pages::All);
    }

    #[test]
    fn the_dialog_draws_and_escape_cancels() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "pages": [{"id": "p", "w": 595, "h": 842, "src": "pdf", "idx": 0}]
        }))
        .unwrap();
        let mut d = ExportDialog::new(ExportOptions::default(), "Heft", 0, 1);
        let run = |events: Vec<egui::Event>, d: &mut ExportDialog| {
            let mut result = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| result = d.ui(ui.ctx(), &meta, &Theme::LIGHT),
            );
            out.textures_delta.clear();
            result
        };
        assert!(run(vec![], &mut d).is_none(), "bleibt offen");
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(matches!(run(vec![escape], &mut d), Some(Outcome::Cancel)));
    }

    /// Example notebook for trying out the export: handwriting, shapes, text, comment, tape, three templates.
    /// `cargo test -p kritzel-desktop --lib example_notebook_pdf_export -- --ignored`,
    /// stored under `claude/beispiele/pdf-export/`.
    #[test]
    #[ignore]
    fn example_notebook_pdf_export() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/pdf-export");
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = kritzel_core::KritzelFile::new(
            serde_json::from_value(serde_json::json!({
                "id": "beispiel-pdf-export",
                "title": "Beispiel: PDF-Export",
                "folder": "",
                "pages": [
                    {"id":"p1","w":595,"h":842,"tpl":"LINED"},
                    {"id":"p2","w":595,"h":842,"tpl":"GRID"},
                    {"id":"p3","w":595,"h":842,"tpl":"DOTS"}
                ]
            }))
            .unwrap(),
        );
        let ink = -14540254;
        let wave = |id: &str, y: f64| {
            let p: Vec<f64> = (0..=30)
                .flat_map(|i| {
                    let t = i as f64 / 30.0;
                    [60.0 + t * 300.0, y - (t * 12.0).sin() * 10.0, 0.5]
                })
                .collect();
            serde_json::json!({"t":"s","id":id,"pen":"BALLPOINT","c":ink,"w":2.5,"p":p})
        };
        let text = |id: &str, text: &str, y: f64| serde_json::json!({"t":"x","id":id,"text":text,"x":60,"y":y,"size":16,"c":ink});
        let pages = [
            serde_json::json!([
                text("t1", "Seite 1: Handschrift, Form, Kommentar und Klebeband", 60.0),
                wave("s1", 150.0),
                wave("s2", 190.0),
                {"t":"f","id":"f1","k":"RECT","pen":"BALLPOINT","c":-14575885,"w":2,"p":[60,240,300,340]},
                {"t":"c","id":"c1","x":330,"y":260,"n":1,"text":"Kommentar: im Vektor-Export mit eigener Seite"},
                text("t2", "Unter dem Klebeband steht die Lösung: 42", 420.0)
            ]),
            serde_json::json!([
                text("t3", "Seite 2: nur Text auf Karopapier", 60.0),
                text(
                    "t4",
                    "Im Dialog „Textfelder“ ausschalten: die Seite bleibt leer.",
                    110.0
                )
            ]),
            serde_json::json!([
                text(
                    "t5",
                    "Seite 3: Punkte-Vorlage, „Seitenvorlage“ schaltet sie ab",
                    60.0
                ),
                wave("s3", 160.0)
            ]),
        ];
        for (id, elements) in ["p1", "p2", "p3"].iter().zip(pages) {
            file.pages.entry((*id).into()).or_default().elements =
                serde_json::from_value(elements).unwrap();
        }
        file.put_cover(
            "p1",
            serde_json::from_value(
                serde_json::json!({"id":"band","x":50,"y":400,"w":420,"h":40,"c":-16744448}),
            )
            .unwrap(),
        )
        .unwrap();
        let path = dir.join("Beispiel PDF-Export.kritzel");
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        assert_eq!(back.meta.pages.len(), 3);
        assert_eq!(back.study_data().unwrap().covers("p1").len(), 1);
    }

    /// Windowless as an image: `cargo test -p kritzel-desktop --lib export_dialog_render -- --ignored`,
    /// result `target/onenote-qa/export-dialog.png`.
    #[test]
    #[ignore]
    fn export_dialog_render() {
        use crate::qa_render;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "d", "pages": [
                {"id": "a", "w": 595, "h": 842},
                {"id": "b", "w": 595, "h": 842, "src": "pdf", "idx": 0}
            ]
        }))
        .unwrap();
        let mut d = ExportDialog::new(ExportOptions::default(), "Mathe Kapitel 4", 0, 2);
        let mut output = None;
        for frame in 0..6 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(960.0, 900.0, frame), |ui| {
                egui::CentralPanel::default().show(ui, |_| {});
                let _ = d.ui(ui.ctx(), &meta, &Theme::LIGHT);
            }));
        }
        qa_render::save(&ctx, output.unwrap(), 960.0, 900.0, "export-dialog");
    }
}
