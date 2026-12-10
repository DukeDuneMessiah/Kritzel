//! Dialog "Exportieren als …" (export as): writes the notebook in another app's format. The formats come from the
//! core registry (`kritzel_core::interchange::exporters`), so a new exporter appears here without a change. For every
//! kind of content on the chosen pages that the format cannot hold natively, the user decides whether it is converted
//! (as the format says, e.g. shapes as strokes) or left out. The conversions live in the core
//! (`interchange::flatten`); here only the choices are made. The location comes from the system file dialog after
//! "Exportieren …".
//!
//! PNG is listed here too, but is not a core exporter: its pages are drawn by the app's own renderer, exactly as on
//! screen (`pdf_export::PdfExport` with `png`). The browser has no image output yet, so it does not offer PNG.

use crate::theme::{Theme, W, font};
use eframe::egui::{self, RichText};
use kritzel_core::interchange::{self, Content, ExportOptions, Exporter, Handling, Support};
use std::collections::{BTreeMap, BTreeSet};

/// Id of the PNG entry (drawn by the app, not by a core exporter).
pub const PNG: &str = "png";

/// PNG output exists where the app can render pages off screen (not in the browser yet).
const HAS_PNG: bool = cfg!(not(target_arch = "wasm32"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pages {
    All,
    Current,
}

/// What the dialog returns at the end.
#[derive(Clone, Debug)]
pub struct ExportAsRequest {
    /// Exporter id (`FormatInfo::id`) or [`PNG`].
    pub format: &'static str,
    pub options: ExportOptions,
    /// Resolution of PNG pages (dots per inch).
    pub dpi: u32,
    /// File name without extension.
    pub name: String,
}

pub enum Outcome {
    Export(ExportAsRequest),
    Cancel,
}

pub struct ExportAsDialog {
    format: &'static str,
    pages: Pages,
    name: String,
    /// Rows of the notebook: each page with its comment pages (`kritzel_core::page_attach::rows`).
    rows: Vec<Vec<usize>>,
    /// Row of the current page.
    current: usize,
    /// Kinds of content on all pages and on the current row (computed once when opening, never per frame).
    present_all: BTreeSet<Content>,
    present_current: BTreeSet<Content>,
    pub handling: BTreeMap<Content, Handling>,
    dpi: u32,
}

impl ExportAsDialog {
    /// `None` if this build has no exporter.
    pub fn new(
        file: &kritzel_core::KritzelFile,
        current_page: usize,
        handling: BTreeMap<Content, Handling>,
        last_format: Option<&str>,
    ) -> Option<Self> {
        let exporters = interchange::exporters();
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
        let present_current = rows
            .get(current)
            .map(|row| interchange::flatten::present(file, row))
            .unwrap_or_default();
        Some(Self {
            format,
            pages: Pages::All,
            name: if name.is_empty() {
                "Kritzel".into()
            } else {
                name
            },
            present_all: interchange::flatten::present(file, &[]),
            present_current,
            rows,
            current,
            handling,
            dpi: 200,
        })
    }

    fn exporter(&self) -> Option<&'static dyn Exporter> {
        interchange::exporter(self.format)
    }

    fn indices(&self) -> Vec<usize> {
        match self.pages {
            Pages::All => Vec::new(),
            Pages::Current => self.rows.get(self.current).cloned().unwrap_or_default(),
        }
    }

    /// Kinds of content on the chosen pages that the format cannot keep as they are.
    fn losses(&self) -> Vec<(Content, Support)> {
        let Some(exporter) = self.exporter() else {
            return Vec::new();
        };
        let present = match self.pages {
            Pages::All => &self.present_all,
            Pages::Current => &self.present_current,
        };
        let no_text = exporter.support(Content::Texts) == Support::Unsupported;
        present
            .iter()
            // Formatting does not matter where text boxes cannot be kept at all.
            .filter(|&&c| !(no_text && c == Content::TextFormatting))
            .map(|&c| (c, exporter.support(c)))
            .filter(|(_, s)| *s != Support::Native)
            .collect()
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
            dpi: self.dpi,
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
        let losses = self.losses();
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
                        let mut labels: Vec<(&'static str, String)> = interchange::exporters()
                            .iter()
                            .map(|e| {
                                let info = e.info();
                                (info.id, format!("{} (.{})", info.name, info.extensions[0]))
                            })
                            .collect();
                        if HAS_PNG {
                            labels.push((PNG, "PNG (.png)".into()));
                        }
                        let options: Vec<(&'static str, &str)> =
                            labels.iter().map(|(id, l)| (*id, l.as_str())).collect();
                        let hint = match self.format {
                            PNG => Some("Ein Bild pro Seite, genau wie auf dem Bildschirm"),
                            _ => self.exporter().map(|e| e.info().hint),
                        };
                        section(ui, "Datei", th, |c| {
                            c.choice(&mut self.format, &options, "Format", hint);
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
                        let png = self.format == PNG;
                        section(ui, "Seiten", th, |c| {
                            c.choice(
                                &mut self.pages,
                                &[(Pages::All, all.as_str()), (Pages::Current, current.as_str())],
                                "Welche Seiten",
                                None,
                            );
                            if png {
                                let labels: Vec<String> = kritzel_core::pdf_export::DPI_CHOICES
                                    .iter()
                                    .map(|(dpi, label)| format!("{label} {dpi}"))
                                    .collect();
                                let options: Vec<(u32, &str)> = kritzel_core::pdf_export::DPI_CHOICES
                                    .iter()
                                    .zip(&labels)
                                    .map(|((dpi, _), label)| (*dpi, label.as_str()))
                                    .collect();
                                c.choice(
                                    &mut self.dpi,
                                    &options,
                                    "Bildqualität",
                                    Some("Punkte je Zoll; höher ist schärfer und grösser."),
                                );
                            }
                        });
                        if !losses.is_empty() {
                            section(ui, "Was das Format nicht kennt", th, |c| {
                                for (content, support) in &losses {
                                    match support {
                                        Support::Convert(how) => {
                                            let convert = format!("Umwandeln ({})", crate::i18n::tr(how));
                                            let mut value =
                                                self.handling.get(content).copied().unwrap_or_default();
                                            c.choice(
                                                &mut value,
                                                &[
                                                    (Handling::Convert, convert.as_str()),
                                                    (Handling::Drop, "Weglassen"),
                                                ],
                                                content.label(),
                                                None,
                                            );
                                            self.handling.insert(*content, value);
                                        }
                                        _ => c.row(
                                            content.label(),
                                            Some("Dieses Format kann das nicht speichern; es wird weggelassen."),
                                            |_| {},
                                        ),
                                    }
                                }
                            });
                        }
                    });
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let export = ui
                            .add(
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

    #[test]
    fn lists_only_what_the_chosen_pages_lose() {
        let file = notebook();
        let mut d = ExportAsDialog::new(&file, 0, BTreeMap::new(), None).unwrap();
        assert_eq!(d.format, "xournalpp");
        assert_eq!(
            d.losses().iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            [Content::Shapes]
        );
        d.pages = Pages::Current;
        assert!(d.losses().is_empty(), "the first page has no shape");
        assert_eq!(d.request().options.pages, [0]);
        assert!(!d.request().name.contains(':'));
    }

    #[test]
    fn png_is_offered_and_loses_nothing() {
        let file = notebook();
        let d = ExportAsDialog::new(&file, 0, BTreeMap::new(), Some(PNG)).unwrap();
        assert_eq!(d.format, PNG);
        assert!(d.losses().is_empty());
        assert_eq!(d.request().dpi, 200);
    }

    #[test]
    fn handwriting_formats_skip_formatting_when_text_cannot_stay() {
        let mut file = notebook();
        let text: kritzel_core::model::Element = serde_json::from_str(
            r#"{"t":"x","id":"t","text":"ab","x":0,"y":0,"size":12,"c":-16777216,"rt":[{"s":"a","b":1},{"s":"b"}]}"#,
        )
        .unwrap();
        file.pages.get_mut("a").unwrap().elements.push(text);
        let d = ExportAsDialog::new(&file, 0, BTreeMap::new(), Some("inkml")).unwrap();
        let kinds: Vec<Content> = d.losses().iter().map(|(c, _)| *c).collect();
        assert!(kinds.contains(&Content::Texts));
        assert!(!kinds.contains(&Content::TextFormatting));
    }

    #[test]
    fn the_choice_reaches_the_export() {
        let file = notebook();
        let mut d = ExportAsDialog::new(&file, 1, BTreeMap::new(), Some("xournalpp")).unwrap();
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
}
