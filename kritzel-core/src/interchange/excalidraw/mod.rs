//! Excalidraw (`.excalidraw`, and the drawing inside an Obsidian `.excalidraw.md` note): import and export.
//!
//! A scene is JSON: `elements` (bottom to top), `appState` and `files` (pictures as data URLs). Excalidraw is one
//! unbounded canvas in CSS pixels; Kritzel takes one scene pixel as one page point, so sizes look the same at 100 %.
//! Implemented from the published file format and our own files, not from Excalidraw's code.
//!
//! | Excalidraw | Kritzel import | Kritzel export |
//! |---|---|---|
//! | scene | one endless page; `viewBackgroundColor` → paper color, grid on → grid paper | paper pages one below the other, each a frame "Seite n" with a locked sheet in its paper color; an endless page keeps its coordinates |
//! | `freedraw` (`pressures`, `simulatePressure`) | stroke; width `strokeWidth · 4.25 · (0.4 + 1.2 · pressure)` like Excalidraw's outline | `freedraw` with pressures from the widths; highlighter as a translucent stroke |
//! | `rectangle`, `diamond` (`roundness`) | rectangle / diamond (round corners); turned: polygon | `rectangle` / `diamond` |
//! | `ellipse` | ellipse, also turned | `ellipse` with `angle` |
//! | `line` (closed or `polygon`) | line, smooth curve (rounded) or polygon with fill | `line`; polygons closed and filled |
//! | `arrow` (heads, rounded, elbowed) | arrow, double arrow or curved arrow; a polyline with two heads keeps the end head | `arrow` |
//! | `strokeColor`, `backgroundColor`, `opacity`, `strokeWidth`, `strokeStyle` | color with alpha, fill, width, dashed/dotted | the same; hachure fills and the sketchy look are not kept (noted) |
//! | `text` (`fontFamily`, `textAlign`, fixed width) | text box: hand / mono / sans font, alignment, width | `text`; formatting inside the box becomes plain text, as chosen |
//! | `image` (`fileId`, `angle`) | picture, turned | `image` + `files` entry |
//! | `frame`, `magicframe` | print frame of the endless page | print frames of an endless page |
//! | `embeddable`, `iframe` | skipped (noted) | – |
//! | – | – | stars, arcs and math shapes as lines; comments as text; charts as strokes; PDF pages as pictures; linked tables as their picture — or left out, as chosen |

mod lz;
mod read;
#[cfg(test)]
mod tests;
mod write;

use super::format::{
    Confidence, Content, ExportOptions, Exported, Exporter, FormatInfo, ImportContext, ImportInput,
    Imported, Importer, Support,
};
use crate::KritzelFile;

pub struct Excalidraw;
pub static EXCALIDRAW: Excalidraw = Excalidraw;

static INFO: FormatInfo = FormatInfo {
    id: "excalidraw",
    name: "Excalidraw",
    extensions: &["excalidraw", "excalidraw.md", "excalidraw.json"],
    hint: "Excalidraw-Zeichnungen (.excalidraw, auch aus Obsidian) mit Freihand, Formen, Pfeilen, Text und Bildern",
};

/// Excalidraw draws a free-hand stroke `strokeWidth · 4.25` wide at medium pressure.
pub const FREEDRAW_SIZE: f64 = 4.25;

/// `customData` key of the sheet Kritzel draws behind an exported page.
pub const PAPER_MARK: &str = "kritzelPaper";

impl Importer for Excalidraw {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence {
        let head = &bytes[..bytes.len().min(4096)];
        let has = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
        let json = head
            .iter()
            .find(|b| !b.is_ascii_whitespace())
            .is_some_and(|&b| b == b'{');
        if (json && (has(br#""type": "excalidraw""#) || has(br#""type":"excalidraw""#)))
            || has(b"excalidraw-plugin")
        {
            Confidence::Content
        } else if INFO.matches_name(name) {
            Confidence::Extension
        } else {
            Confidence::No
        }
    }

    fn import(&self, input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String> {
        read::import(input, context)
    }
}

impl Exporter for Excalidraw {
    fn info(&self) -> &'static FormatInfo {
        &INFO
    }

    fn support(&self, content: Content) -> Support {
        match content {
            Content::Handwriting
            | Content::Texts
            | Content::Images
            | Content::Shapes
            | Content::EndlessPages => Support::Native,
            Content::TextFormatting => {
                Support::Convert("als einfacher Text mit Schrift und Ausrichtung")
            }
            Content::Comments => Support::Convert("als Textfeld mit Nummer"),
            Content::Charts => Support::Convert("als Striche"),
            Content::LinkedTables => Support::Convert("als Bild"),
            Content::PdfBackgrounds => Support::Convert("als Bild"),
            Content::PaperTemplates => {
                Support::Convert("als Blatt in der Papierfarbe, ohne Linien")
            }
        }
    }

    fn export(&self, file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String> {
        write::export(file, options)
    }
}
