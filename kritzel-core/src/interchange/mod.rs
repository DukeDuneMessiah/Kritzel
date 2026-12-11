//! Import and export of other apps' file formats ("interchange").
//!
//! Every format lives in its own module (folder) and implements [`Importer`] and/or [`Exporter`]
//! ([`format`]). It is registered with one line in [`importers`] / [`exporters`], behind its own Cargo feature, and
//! appears from there in every import menu, the "Importieren …" file picker, drag and drop and the "Exportieren als"
//! (export as) dialog. Nothing in the archive, the model or the UI changes for a new format.
//!
//! - Importers write through [`builder::NotebookBuilder`] (or, for existing code paths, return a finished
//!   [`crate::KritzelFile`]).
//! - Exporters read [`flatten::FlatNotebook`], which already applies what the format can hold and what the user
//!   chose for the rest.
//!
//! How to add a format, the mapping of each format and what is lost: `docs/FORMATS.md`.

pub mod builder;
#[cfg(feature = "excalidraw")]
pub mod excalidraw;
pub mod flatten;
pub mod format;
#[cfg(feature = "goodnotes")]
pub mod goodnotes;
#[cfg(feature = "inkml")]
pub mod inkml;
#[cfg(feature = "pdf")]
pub mod pdf;
#[cfg(feature = "svg")]
pub mod svg;
pub mod units;
#[cfg(feature = "xournal")]
pub mod xournal;

pub use format::{
    Companions, Confidence, Content, ExportOptions, Exported, ExportedFile, Exporter, FormatInfo,
    Handling, ImportContext, ImportInput, Imported, Importer, NoCompanions, Report, Support,
};

/// All importers compiled into this build, in menu order.
// One `push` per format, each behind its feature: a `vec![]` cannot hold the `cfg`s.
#[allow(clippy::vec_init_then_push)]
pub fn importers() -> Vec<&'static dyn Importer> {
    #[allow(unused_mut)]
    let mut list: Vec<&'static dyn Importer> = Vec::new();
    #[cfg(feature = "xournal")]
    list.push(&xournal::XOURNAL);
    #[cfg(feature = "excalidraw")]
    list.push(&excalidraw::EXCALIDRAW);
    #[cfg(feature = "inkml")]
    list.push(&inkml::INKML);
    #[cfg(feature = "goodnotes")]
    list.push(&goodnotes::GOODNOTES);
    #[cfg(feature = "pdf")]
    list.push(&pdf::GOODNOTES_PDF);
    #[cfg(feature = "pdf")]
    list.push(&pdf::PDF);
    list
}

/// All exporters compiled into this build, in menu order. PDF export has its own dialog and is not listed here.
// One `push` per format, each behind its feature: a `vec![]` cannot hold the `cfg`s.
#[allow(clippy::vec_init_then_push)]
pub fn exporters() -> Vec<&'static dyn Exporter> {
    #[allow(unused_mut)]
    let mut list: Vec<&'static dyn Exporter> = Vec::new();
    #[cfg(feature = "xournal")]
    list.push(&xournal::XOURNAL);
    #[cfg(feature = "excalidraw")]
    list.push(&excalidraw::EXCALIDRAW);
    #[cfg(feature = "svg")]
    list.push(&svg::SVG);
    #[cfg(feature = "inkml")]
    list.push(&inkml::INKML);
    list
}

/// Importer by its [`FormatInfo::id`].
pub fn importer(id: &str) -> Option<&'static dyn Importer> {
    importers().into_iter().find(|i| i.info().id == id)
}

/// Exporter by its [`FormatInfo::id`].
pub fn exporter(id: &str) -> Option<&'static dyn Exporter> {
    exporters().into_iter().find(|e| e.info().id == id)
}

/// The importer that reads this file best (highest [`Confidence`]; on a tie the earlier one in [`importers`]).
pub fn detect(name: &str, bytes: &[u8]) -> Option<&'static dyn Importer> {
    let mut best: Option<(Confidence, &'static dyn Importer)> = None;
    for importer in importers() {
        let confidence = importer.sniff(name, bytes);
        if confidence > Confidence::No && best.is_none_or(|(b, _)| confidence > b) {
            best = Some((confidence, importer));
        }
    }
    best.map(|(_, importer)| importer)
}

/// Every extension some importer reads (for file pickers), without duplicates.
pub fn import_extensions() -> Vec<&'static str> {
    let mut list: Vec<&'static str> = Vec::new();
    for importer in importers() {
        for ext in importer.info().extensions {
            if !list.contains(ext) {
                list.push(ext);
            }
        }
    }
    list
}

/// Title for a notebook imported from `name` by `importer`: the file name without the format's extension.
pub fn title_from_name(name: &str, importer: &dyn Importer) -> String {
    let stem = importer.info().stem(name).trim();
    if stem.is_empty() {
        importer.info().name.into()
    } else {
        stem.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_drop_only_the_format_extension() {
        let info = FormatInfo {
            id: "t",
            name: "T",
            extensions: &["excalidraw.md", "xopp"],
            hint: "",
        };
        assert_eq!(info.stem("Serie 3.1.XOPP"), "Serie 3.1");
        assert_eq!(info.stem("C:/a/b/Notiz.excalidraw.md"), "Notiz");
        assert_eq!(info.stem("Serie 3.1.pdf"), "Serie 3.1");
        assert_eq!(info.stem("ohne"), "ohne");
    }

    #[test]
    fn registered_formats_have_unique_ids_and_lowercase_extensions() {
        let mut ids: Vec<_> = importers()
            .iter()
            .map(|i| i.info().id)
            .chain(exporters().iter().map(|e| e.info().id))
            .collect();
        for info in importers()
            .iter()
            .map(|i| i.info())
            .chain(exporters().iter().map(|e| e.info()))
        {
            assert!(!info.extensions.is_empty(), "{}", info.id);
            assert!(info
                .extensions
                .iter()
                .all(|e| !e.starts_with('.') && *e == e.to_ascii_lowercase()));
        }
        ids.sort();
        // A format that both imports and exports appears twice with the same info; the ids stay unique per role.
        for role in [
            importers().iter().map(|i| i.info().id).collect::<Vec<_>>(),
            exporters().iter().map(|e| e.info().id).collect(),
        ] {
            let mut sorted = role.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), role.len());
        }
    }

    #[test]
    fn matches_name_needs_a_dot() {
        let info = FormatInfo {
            id: "t",
            name: "T",
            extensions: &["xopp"],
            hint: "",
        };
        assert!(info.matches_name("a.XOPP"));
        assert!(!info.matches_name("axopp"));
    }
}
