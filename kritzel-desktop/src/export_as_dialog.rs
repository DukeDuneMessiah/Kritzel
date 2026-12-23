//! Dialog "Exportieren als …" (export as): writes the notebook in another app's format. The formats come from the
//! core registry (`kritzel_core::interchange::exporters`), so a new exporter appears here without a change. Pages are
//! chosen as in the PDF export (all, current, odd, even or a range like "1-4, 6-8, 12"). The section "Inhalt" lists
//! every kind of content on the chosen pages with a switch: what stays as it is, what the format converts (and into
//! what) and what it cannot hold. The conversions live in the core (`interchange::flatten`); here only the choices are
//! made. The location comes from the system file dialog after "Exportieren …".
//!
//! PNG is listed here too, but is not a core exporter: its pages are drawn by the app's own renderer, exactly as on
//! screen (`pdf_export::PdfExport` with `png`), so it offers the PDF export's content switches. The browser has no
//! image output yet, so it does not offer PNG.

use crate::theme::{Theme, W, font};
use eframe::egui::{self, RichText};
use kritzel_core::interchange::{self, Content, ExportOptions, Exporter, Handling, Support};
use kritzel_core::pdf_export::{self, PageChoice, parse_page_ranges};
use std::collections::{BTreeMap, BTreeSet};

/// Id of the PNG entry (drawn by the app, not by a core exporter).
pub const PNG: &str = "png";

/// PNG output exists where the app can render pages off screen (not in the browser yet).
const HAS_PNG: bool = cfg!(not(target_arch = "wasm32"));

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
#[derive(Clone, Debug)]
pub struct ExportAsRequest {
    /// Exporter id (`FormatInfo::id`) or [`PNG`].
    pub format: &'static str,
    pub options: ExportOptions,
    /// Contents and resolution of PNG pages (the PDF export's raster options).
    pub png: pdf_export::ExportOptions,
    /// File name without extension.
    pub name: String,
}

/// Choices kept for the next "Exportieren als" in this session.
#[derive(Clone, Debug, Default)]
pub struct Remembered {
    pub format: Option<&'static str>,
    pub handling: BTreeMap<Content, Handling>,
    pub png: Option<pdf_export::ExportOptions>,
}

impl ExportAsRequest {
    pub fn remembered(&self) -> Remembered {
        Remembered {
            format: Some(self.format),
            handling: self.options.handling.clone(),
            png: Some(self.png.clone()),
        }
    }
}

pub enum Outcome {
    Export(ExportAsRequest),
    Cancel,
}

pub struct ExportAsDialog {
    format: &'static str,
    pages: Pages,
    /// Range as typed, page numbers from 1 as in the page bar ("1-4, 6-8, 12").
    range: String,
    name: String,
    /// Rows of the notebook: each page with its comment pages (`kritzel_core::page_attach::rows`). The choice counts
    /// rows (page numbers as shown).
    rows: Vec<Vec<usize>>,
    /// Row of the current page.
    current: usize,
    /// Kinds of content per page (computed once when opening, never per frame).
    present: Vec<BTreeSet<Content>>,
    pub handling: BTreeMap<Content, Handling>,
    /// Comment pages beside a page go along after it.
    attached: bool,
    png: pdf_export::ExportOptions,
}

impl ExportAsDialog {
    /// `None` if this build has no exporter. `png` holds the PDF export's settings, used for PNG unless this session
    /// remembered other choices.
    pub fn new(
        file: &kritzel_core::KritzelFile,
        current_page: usize,
        remembered: &Remembered,
        png: &pdf_export::ExportOptions,
    ) -> Option<Self> {
        let exporters = interchange::exporters();
        let last_format = remembered.format;
        let format = match last_format {
            Some(PNG) if HAS_PNG => PNG,
            _ => {
                last_format
                    .and_then(interchange::exporter)
                    .or_else(|| exporters.first().copied())?
                    .info()
                    .id
            }
        };
        let rows = kritzel_core::page_attach::rows(&file.meta.pages);
        let current = rows
            .iter()
            .position(|row| row.contains(&current_page))
            .unwrap_or(0);
        let name = kritzel_core::library::clean_name(&file.meta.title);
        let present = (0..file.meta.pages.len())
            .map(|i| interchange::flatten::present(file, &[i]))
            .collect();
        let png = remembered
            .png
            .clone()
            .unwrap_or_else(|| pdf_export::ExportOptions {
                vector: false,
                ..png.clone()
            });
        Some(Self {
            format,
            pages: Pages::All,
            range: String::new(),
            name: if name.is_empty() {
                "Kritzel".into()
            } else {
                name
            },
            present,
            rows,
            current,
            handling: remembered.handling.clone(),
            attached: png.attached_pages,
            png,
        })
    }

    fn exporter(&self) -> Option<&'static dyn Exporter> {
        interchange::exporter(self.format)
    }

    /// The notebook has comment pages: the dialog offers to leave them out.
    fn has_attached(&self) -> bool {
        self.rows.iter().any(|r| r.len() > 1)
    }

    /// Chosen page numbers (rows, from 0), or why the typed range is not valid.
    fn chosen(&self) -> Result<Vec<usize>, String> {
        let count = self.rows.len();
        let choice = match self.pages {
            Pages::All => PageChoice::All,
            Pages::Current => PageChoice::One(self.current),
            Pages::Odd => PageChoice::Odd,
            Pages::Even => PageChoice::Even,
            Pages::Range => return parse_page_ranges(&self.range, count),
        };
        Ok(choice.indices(count))
    }

    /// Chosen pages (indices from 0), each followed by its comment pages if they go along.
    fn indices(&self) -> Vec<usize> {
        kritzel_core::page_attach::export_order(
            &self.rows,
            &self.chosen().unwrap_or_default(),
            self.attached,
        )
    }

    /// Kinds of content on the chosen pages, each with what the format does with it. Formatting is left out where
    /// text boxes do not go along at all.
    fn contents(&self, pages: &[usize]) -> Vec<(Content, Support)> {
        let Some(exporter) = self.exporter() else {
            return Vec::new();
        };
        let mut present = BTreeSet::new();
        for page in pages {
            if let Some(kinds) = self.present.get(*page) {
                present.extend(kinds.iter().copied());
            }
        }
        let texts = interchange::flatten::mode(
            exporter.support(Content::Texts),
            self.handling(Content::Texts),
        ) != interchange::flatten::Mode::Drop;
        present
            .into_iter()
            .filter(|&c| texts || c != Content::TextFormatting)
            .map(|c| (c, exporter.support(c)))
            .collect()
    }

    fn handling(&self, content: Content) -> Handling {
        self.handling.get(&content).copied().unwrap_or_default()
    }

    fn request(&self) -> ExportAsRequest {
        let name = kritzel_core::library::clean_name(&self.name);
        ExportAsRequest {
            format: self.format,
            options: ExportOptions {
                pages: self.indices(),
                handling: self.handling.clone(),
                glyphs: None,
            },
            png: pdf_export::ExportOptions {
                vector: false,
                attached_pages: self.attached,
                ..self.png.clone()
            },
            name: if name.is_empty() {
                "Kritzel".into()
            } else {
                name
            },
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Theme) -> Option<Outcome> {
        use crate::settings_ui::section;
        let mut outcome = None;
        let width = (ctx.content_rect().width() - 56.0).clamp(300.0, 640.0);
        let height = (ctx.content_rect().height() - 220.0).max(160.0);
        let pages = self.indices();
        let contents = self.contents(&pages);
        let png = self.format == PNG;
        let modal = egui::Modal::new(egui::Id::unique("kritzel_export_as_dialog"))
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
                    RichText::new(crate::i18n::t("Exportieren als …"))
                        .font(font(21.0, W::Semi))
                        .color(th.ink),
                );
                ui.label(
                    RichText::new(crate::i18n::t(
                        "Das Heft im Format einer anderen App speichern. Was das Format nicht kennt, wird umgewandelt oder weggelassen.",
                    ))
                    .font(font(13.0, W::Regular))
                    .color(th.muted),
                );
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mut formats: Vec<(&'static str, String)> = interchange::exporters()
                            .iter()
                            .map(|e| {
                                let info = e.info();
                                (info.id, format!("{} (.{})", info.name, info.extensions[0]))
                            })
                            .collect();
                        if HAS_PNG {
                            formats.push((PNG, "PNG (.png)".into()));
                        }
                        let hint = match self.format {
                            PNG => Some("Ein Bild pro Seite, genau wie auf dem Bildschirm"),
                            _ => self.exporter().map(|e| e.info().hint),
                        };
                        section(ui, "Datei", th, |c| {
                            // Chips that wrap: the formats do not fit beside each other in one segmented row.
                            let format = &mut self.format;
                            c.stacked("Format", hint, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                    for (id, label) in &formats {
                                        if crate::widgets::chip(ui, th, *format == *id, label).clicked() {
                                            *format = id;
                                        }
                                    }
                                });
                            });
                            if png {
                                let labels: Vec<String> = pdf_export::DPI_CHOICES
                                    .iter()
                                    .map(|(dpi, label)| format!("{label} {dpi}"))
                                    .collect();
                                let options: Vec<(u32, &str)> = pdf_export::DPI_CHOICES
                                    .iter()
                                    .zip(&labels)
                                    .map(|((dpi, _), label)| (*dpi, label.as_str()))
                                    .collect();
                                c.choice(
                                    &mut self.png.dpi,
                                    &options,
                                    "Bildqualität",
                                    Some("Punkte je Zoll; höher ist schärfer und grösser."),
                                );
                            }
                            let name = &mut self.name;
                            c.row("Dateiname", Some("Ohne Endung; sie kommt dazu."), |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(name)
                                        .desired_width(200.0)
                                        .hint_text(crate::i18n::t("Kritzel")),
                                );
                            });
                        });
                        let all = format!("Alle ({})", self.rows.len());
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
                        let has_attached = self.has_attached();
                        if png {
                            section(ui, "Inhalt", th, |c| {
                                let o = &mut self.png;
                                c.switch(&mut o.drawings, "Handschrift, Formen und Diagramme", None);
                                c.switch(&mut o.text, "Textfelder", None);
                                c.switch(&mut o.images, "Bilder und Tabellen", None);
                                c.switch(
                                    &mut o.template,
                                    "Seitenvorlage",
                                    Some("Linien, Karos und Punkte; die Papierfarbe bleibt."),
                                );
                                c.switch(&mut o.pdf_backgrounds, "PDF-Hintergründe", None);
                                c.switch(&mut o.comments, "Kommentare", None);
                                if has_attached {
                                    c.switch(
                                        &mut self.attached,
                                        "Angehängte Seiten",
                                        Some("Kommentarseiten neben einer Seite kommen nach ihrer Seite."),
                                    );
                                }
                                c.switch(
                                    &mut o.covers,
                                    "Lernabdeckungen (Klebeband)",
                                    Some("Standard aus: Das Bild zeigt, was unter dem Klebeband steht."),
                                );
                            });
                        } else if !contents.is_empty() || has_attached {
                            section(ui, "Inhalt", th, |c| {
                                for (content, support) in &contents {
                                    let help = match support {
                                        Support::Native => None,
                                        // German; the row translates it, with `how` as a label of its own.
                                        Support::Convert(how) => Some(format!("Wird umgewandelt: {how}")),
                                        Support::Unsupported => {
                                            c.row(
                                                content.label(),
                                                Some("Dieses Format kann das nicht speichern; es wird weggelassen."),
                                                |_| {},
                                            );
                                            continue;
                                        }
                                    };
                                    let mut on = self.handling(*content) != Handling::Drop;
                                    c.switch(&mut on, content.label(), help.as_deref());
                                    self.handling.insert(
                                        *content,
                                        if on { Handling::Convert } else { Handling::Drop },
                                    );
                                }
                                if has_attached {
                                    c.switch(
                                        &mut self.attached,
                                        "Angehängte Seiten",
                                        Some("Kommentarseiten neben einer Seite kommen nach ihrer Seite."),
                                    );
                                }
                            });
                        }
                    });
                let n = pages.len();
                let kind = match self.format {
                    PNG => "PNG",
                    _ => self.exporter().map_or("", |e| e.info().name),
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
                        let export = ui
                            .add_enabled(
                                n > 0,
                                egui::Button::new(
                                    RichText::new(crate::i18n::t("Exportieren …"))
                                        .font(font(14.0, W::Semi))
                                        .color(th.onacc),
                                )
                                .fill(th.acc)
                                .corner_radius(10.0)
                                .min_size(egui::vec2(120.0, 36.0)),
                            )
                            .on_hover_text(crate::i18n::t("Speicherort wählen und die Datei schreiben"));
                        let cancel = ui.add(
                            egui::Button::new(
                                RichText::new(crate::i18n::t("Abbrechen")).font(font(14.0, W::Medium)),
                            )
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

    fn notebook() -> kritzel_core::KritzelFile {
        let mut file = kritzel_core::KritzelFile::new(
            serde_json::from_str(
                r#"{"id":"d","title":"Mathe: Serie 3","pages":[
                    {"id":"a","w":595,"h":842,"tpl":"BLANK"},
                    {"id":"b","w":595,"h":842,"tpl":"BLANK"}]}"#,
            )
            .unwrap(),
        );
        let shape: kritzel_core::model::Element = serde_json::from_str(
            r#"{"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-16777216,"w":2,"p":[0,0,10,10]}"#,
        )
        .unwrap();
        file.pages.get_mut("b").unwrap().elements.push(shape);
        file
    }

    fn dialog(
        file: &kritzel_core::KritzelFile,
        current: usize,
        format: Option<&'static str>,
    ) -> Option<ExportAsDialog> {
        let remembered = Remembered {
            format,
            ..Default::default()
        };
        ExportAsDialog::new(file, current, &remembered, &Default::default())
    }

    fn kinds(d: &ExportAsDialog) -> Vec<Content> {
        d.contents(&d.indices()).iter().map(|(c, _)| *c).collect()
    }

    #[test]
    fn lists_what_the_chosen_pages_hold() {
        let file = notebook();
        let mut d = dialog(&file, 0, None).unwrap();
        assert_eq!(d.format, "xournalpp");
        assert_eq!(
            d.contents(&d.indices()),
            [(Content::Shapes, Support::Convert("als Striche"))]
        );
        d.pages = Pages::Current;
        assert!(kinds(&d).is_empty(), "the first page has no shape");
        assert_eq!(d.request().options.pages, [0]);
        assert!(!d.request().name.contains(':'));
    }

    #[test]
    fn pages_are_chosen_as_in_the_pdf_export() {
        let file = notebook();
        let mut d = dialog(&file, 1, None).unwrap();
        assert_eq!(d.indices(), [0, 1]);
        d.pages = Pages::Odd;
        assert_eq!(d.indices(), [0]);
        d.pages = Pages::Even;
        assert_eq!(d.indices(), [1]);
        d.pages = Pages::Current;
        assert_eq!(d.indices(), [1]);
        d.pages = Pages::Range;
        d.range = "2".into();
        assert_eq!(d.request().options.pages, [1]);
        assert_eq!(kinds(&d), [Content::Shapes]);
        d.range = "9".into();
        assert!(d.indices().is_empty() && d.chosen().is_err(), "no page 9");
    }

    #[test]
    fn png_is_offered_with_the_pdf_content_switches() {
        let file = notebook();
        let mut d = dialog(&file, 0, Some(PNG)).unwrap();
        assert_eq!(d.format, PNG);
        d.png.text = false;
        let request = d.request();
        assert_eq!(request.png.dpi, 200);
        assert!(!request.png.vector && !request.png.text);
        let again =
            ExportAsDialog::new(&file, 0, &request.remembered(), &Default::default()).unwrap();
        assert!(!again.png.text, "remembered for the next export");
    }

    #[test]
    fn formatting_is_listed_only_while_text_boxes_go_along() {
        let mut file = notebook();
        let text: kritzel_core::model::Element = serde_json::from_str(
            r#"{"t":"x","id":"t","text":"ab","x":0,"y":0,"size":12,"c":-16777216,"rt":[{"s":"a","b":1},{"s":"b"}]}"#,
        )
        .unwrap();
        file.pages.get_mut("a").unwrap().elements.push(text);
        let d = dialog(&file, 0, Some("inkml")).unwrap();
        let listed = d.contents(&d.indices());
        assert!(listed.contains(&(Content::Texts, Support::Unsupported)));
        assert!(!kinds(&d).contains(&Content::TextFormatting));
        let mut d = dialog(&file, 0, Some("xournalpp")).unwrap();
        assert!(kinds(&d).contains(&Content::TextFormatting));
        d.handling.insert(Content::Texts, Handling::Drop);
        assert!(!kinds(&d).contains(&Content::TextFormatting));
    }

    #[test]
    fn the_choice_reaches_the_export() {
        let file = notebook();
        let mut d = dialog(&file, 1, Some("xournalpp")).unwrap();
        d.handling.insert(Content::Shapes, Handling::Drop);
        let request = d.request();
        let exporter = interchange::exporter(request.format).unwrap();
        let exported = exporter.export(&file, &request.options).unwrap();
        assert!(
            exported
                .report
                .notes
                .iter()
                .any(|n| n == "Formen: weggelassen")
        );
    }

    #[test]
    fn the_dialog_draws_in_every_format_and_escape_cancels() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let file = notebook();
        let mut d = dialog(&file, 0, None).unwrap();
        let run = |events: Vec<egui::Event>, d: &mut ExportAsDialog| {
            let mut result = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| result = d.ui(ui.ctx(), &Theme::LIGHT),
            );
            out.textures_delta.clear();
            result
        };
        let mut formats: Vec<&'static str> = interchange::exporters()
            .iter()
            .map(|e| e.info().id)
            .collect();
        if HAS_PNG {
            formats.push(PNG);
        }
        for format in formats {
            d.format = format;
            assert!(run(vec![], &mut d).is_none(), "stays open");
        }
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(matches!(run(vec![escape], &mut d), Some(Outcome::Cancel)));
    }

    /// Windowless as images, one per format: `cargo test -p kritzel-desktop --lib export_as_dialog_render --
    /// --ignored`, results `target/onenote-qa/export-as-<format>.png`.
    #[test]
    #[ignore]
    fn export_as_dialog_render() {
        use crate::qa_render;
        let mut file = notebook();
        let text: kritzel_core::model::Element = serde_json::from_str(
            r#"{"t":"x","id":"t","text":"ab","x":0,"y":0,"size":12,"c":-16777216,"rt":[{"s":"a","b":1},{"s":"b"}]}"#,
        )
        .unwrap();
        file.pages.get_mut("a").unwrap().elements.push(text);
        let mut formats: Vec<&'static str> = interchange::exporters()
            .iter()
            .map(|e| e.info().id)
            .collect();
        formats.push(PNG);
        for format in formats {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::DARK.apply(&ctx);
            let mut d = dialog(&file, 0, Some(format)).unwrap();
            let mut output = None;
            for frame in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(960.0, 1000.0, frame), |ui| {
                    egui::CentralPanel::default().show(ui, |_| {});
                    let _ = d.ui(ui.ctx(), &Theme::DARK);
                }));
            }
            qa_render::save(
                &ctx,
                output.unwrap(),
                960.0,
                1000.0,
                &format!("export-as-{format}"),
            );
        }
    }
}
