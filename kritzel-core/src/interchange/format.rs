//! The contracts every foreign file format implements: [`Importer`] and [`Exporter`], plus the small types they
//! exchange with the registry ([`super::importers`], [`super::exporters`]).
//!
//! A format never touches the `.kritzel` archive directly: importers write through
//! [`super::builder::NotebookBuilder`], exporters read a [`super::flatten::FlatNotebook`]. That keeps the archive
//! rules (ids, `doc.json`, sources, endless data) in one place and lets a new format live in its own folder.

use crate::KritzelFile;
use std::collections::BTreeMap;

/// Static description of a format, shown in menus and file pickers.
#[derive(Debug)]
pub struct FormatInfo {
    /// Stable, lowercase id (`"xournalpp"`). Never changes once released: settings may remember it.
    pub id: &'static str,
    /// Proper name of the format or app (`"Xournal++"`). Not translated.
    pub name: &'static str,
    /// File extensions in lowercase without the dot. The first one is written on export.
    pub extensions: &'static [&'static str],
    /// One-line explanation beside the menu entry: a German UI string, translated through
    /// `kritzel-desktop/i18n/*.tsv`. Menus show "<name> importieren …" and "<name> (.<extension>)".
    pub hint: &'static str,
}

impl FormatInfo {
    /// The file name without this format's extension, e.g. `Serie 3.1.xopp` → `Serie 3.1`. Names with another
    /// extension lose only their last one.
    pub fn stem<'a>(&self, name: &'a str) -> &'a str {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let lower = base.to_ascii_lowercase();
        for ext in self.extensions {
            if let Some(stem) = lower.strip_suffix(ext).and_then(|s| s.strip_suffix('.')) {
                return &base[..stem.len()];
            }
        }
        base.rsplit_once('.').map_or(base, |(stem, _)| stem)
    }

    /// Does the file name end in one of the format's extensions (case ignored)?
    pub fn matches_name(&self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        self.extensions.iter().any(|ext| {
            lower
                .strip_suffix(ext)
                .is_some_and(|stem| stem.ends_with('.'))
        })
    }
}

/// How sure an importer is that it can read a file ([`Importer::sniff`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Not this format.
    No,
    /// Only the extension fits (the content could not be checked cheaply).
    Extension,
    /// The content fits a family this importer reads, but another importer may be more specific.
    Generic,
    /// Magic bytes or structure identify the format.
    Content,
}

/// Other files an import may need, e.g. the PDF a Xournal++ file references for its background.
///
/// The host resolves a reference from the imported file (an absolute path or a name relative to the imported file);
/// the browser and Android, which have no paths, answer `None`, and the importer reports what is missing.
pub trait Companions: Sync {
    fn read(&self, reference: &str) -> Option<Vec<u8>>;
}

/// No companion files available.
pub struct NoCompanions;

impl Companions for NoCompanions {
    fn read(&self, _reference: &str) -> Option<Vec<u8>> {
        None
    }
}

/// A file handed to an importer.
pub struct ImportInput<'a> {
    /// File name with extension (no path), e.g. `Vorlesung 3.xopp`.
    pub name: &'a str,
    pub bytes: Vec<u8>,
    pub companions: &'a dyn Companions,
}

/// Identity of the notebook an import creates.
#[derive(Clone, Debug)]
pub struct ImportContext {
    /// Notebook id (`model::valid_archive_id`), reserved by the library.
    pub id: String,
    /// Title, usually the file name without extension.
    pub title: String,
    /// Creation time in milliseconds since the epoch.
    pub now: i64,
}

/// A finished import.
pub struct Imported {
    pub file: KritzelFile,
    pub report: Report,
}

/// What happened during an import or export: counts per kind and notices about anything converted or left out.
/// Shown to the user as one short summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Counts by kind, e.g. `"Striche"` → 1200. German UI words, translated by the UI.
    pub counts: BTreeMap<&'static str, usize>,
    /// Notices, German UI text (already complete sentences).
    pub notes: Vec<String>,
    /// Files the document refers to that were not found (file names without folders, e.g. the background PDF of a
    /// Xournal++ file). The UI can ask for them and import again with them as companions.
    pub missing: Vec<String>,
}

impl Report {
    pub fn count(&mut self, kind: &'static str) {
        *self.counts.entry(kind).or_default() += 1;
    }

    /// Notes a companion file that was not found, once.
    pub fn missing_file(&mut self, name: impl Into<String>) {
        let name = name.into();
        if !self.missing.contains(&name) {
            self.missing.push(name);
        }
    }

    /// Adds a notice once (repeated notices from many pages would only be noise).
    pub fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }
}

/// Import rules of one format.
pub trait Importer: Sync {
    fn info(&self) -> &'static FormatInfo;

    /// Can this importer read the file? `bytes` is the whole file. Must be cheap: no full parse.
    fn sniff(&self, name: &str, bytes: &[u8]) -> Confidence;

    /// Reads the file into a new notebook. Runs in a background job, never on the UI thread.
    fn import(&self, input: ImportInput<'_>, context: ImportContext) -> Result<Imported, String>;
}

/// Kinds of content an export can take along. The export dialog lists those on the chosen pages: the user may leave
/// any of them out, and the chosen format says per kind whether it keeps it, converts it or cannot hold it
/// ([`Support`], [`Handling`]). The order is the dialog's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Content {
    /// Pen, pencil and highlighter strokes. Every format holds them.
    Handwriting,
    /// Text boxes as such (formats that hold only handwriting cannot keep them).
    Texts,
    /// Pictures.
    Images,
    /// Geometric shapes (lines, rectangles, ellipses, arrows, math symbols).
    Shapes,
    /// Bold, italic, colors and lists inside text boxes.
    TextFormatting,
    /// Comment pins with their text and handwriting.
    Comments,
    /// Charts (snippets with axes and digits).
    Charts,
    /// Tables and charts linked to a spreadsheet (they stay visible as a picture).
    LinkedTables,
    /// PDF pages behind the notes.
    PdfBackgrounds,
    /// Paper templates (lines, grid, dots, …) and paper colors.
    PaperTemplates,
    /// Endless pages (unbounded canvas).
    EndlessPages,
}

impl Content {
    pub const ALL: [Content; 11] = [
        Content::Handwriting,
        Content::Texts,
        Content::Images,
        Content::Shapes,
        Content::TextFormatting,
        Content::Comments,
        Content::Charts,
        Content::LinkedTables,
        Content::PdfBackgrounds,
        Content::PaperTemplates,
        Content::EndlessPages,
    ];

    /// German UI label, translated by the UI.
    pub fn label(self) -> &'static str {
        match self {
            Content::Handwriting => "Handschrift",
            Content::Texts => "Textfelder",
            Content::Images => "Bilder",
            Content::Shapes => "Formen",
            Content::TextFormatting => "Textformatierung",
            Content::Comments => "Kommentare",
            Content::Charts => "Diagramme",
            Content::LinkedTables => "Verknüpfte Tabellen",
            Content::PdfBackgrounds => "PDF-Hintergründe",
            Content::PaperTemplates => "Papiervorlagen",
            Content::EndlessPages => "Endlosseiten",
        }
    }
}

/// What a format can do with a kind of content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Kept as it is.
    Native,
    /// Can be converted with a loss; the text says into what (German UI text, e.g. `"als Striche"`).
    Convert(&'static str),
    /// Cannot be represented at all: always left out.
    Unsupported,
}

/// The user's choice per kind of content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handling {
    /// Take it along: as it is where the format holds it, otherwise converted as its [`Support::Convert`] says.
    #[default]
    Convert,
    /// Leave it out, also where the format could hold it.
    Drop,
}

/// Choices of the "Exportieren als" (export as) dialog.
#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Page indices from 0 in notebook order; empty means all pages.
    pub pages: Vec<usize>,
    /// Per content kind; kinds missing here are taken along ([`Handling::Convert`]).
    pub handling: BTreeMap<Content, Handling>,
    /// Digits and letters for charts (`diagram::Glyphs`); without them charts lose their labels.
    pub glyphs: Option<crate::diagram::Glyphs>,
}

impl ExportOptions {
    pub fn handling(&self, content: Content) -> Handling {
        self.handling.get(&content).copied().unwrap_or_default()
    }
}

/// One written file, named after the file the user chose (so renaming in the save dialog keeps them together):
/// - empty `suffix`: the chosen file itself;
/// - a suffix starting with `.`: appended to the chosen name, for companions (`Heft.xopp` + `.bg.pdf`);
/// - any other suffix: inserted before the extension, for one file per page (`Heft.svg` + `-2` → `Heft-2.svg`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportedFile {
    pub suffix: String,
    pub bytes: Vec<u8>,
}

impl ExportedFile {
    /// File name of this part when the main file is called `main` (a name, not a path).
    pub fn name_for(&self, main: &str) -> String {
        if self.suffix.is_empty() {
            main.to_string()
        } else if self.suffix.starts_with('.') {
            format!("{main}{}", self.suffix)
        } else {
            match main.rsplit_once('.') {
                Some((stem, ext)) if !stem.is_empty() => format!("{stem}{}.{ext}", self.suffix),
                _ => format!("{main}{}", self.suffix),
            }
        }
    }
}

/// A finished export: the main file first.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    pub files: Vec<ExportedFile>,
    pub report: Report,
}

/// Export rules of one format.
pub trait Exporter: Sync {
    fn info(&self) -> &'static FormatInfo;

    /// What the format can do with each kind of content. Drives both the dialog and [`super::flatten`].
    fn support(&self, content: Content) -> Support;

    /// Writes the notebook. Runs in a background job, never on the UI thread.
    fn export(&self, file: &KritzelFile, options: &ExportOptions) -> Result<Exported, String>;
}
