//! Reads and writes the `.kritzel` archive (ZIP), compatible with the web and Android apps.
//!
//! - `doc.json` and `pages/<id>.json` are read; if a file is broken or missing, the `.bak` version applies.
//! - All other entries (images, `study.json`, `endless.json`, `.bak`, unknown ones) are kept byte for byte.
//! - Images are stored uncompressed (STORE), everything else with DEFLATE, as in `format.ts`.

use crate::model::{DocMeta, Element, Page, PageRef};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Maximum uncompressed size of `doc.json` or a single page JSON (16 MiB).
const MAX_JSON_BYTES: u64 = 16 * 1024 * 1024;
/// Maximum uncompressed size of a single archive attachment (256 MiB, defeats ZIP bombs).
const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum total uncompressed size across a `.kritzel` archive (1 GiB).
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("Die Datei ist kein gültiges Kritzel-Archiv: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("doc.json fehlt")]
    MissingMeta,
    #[error("doc.json defekt: {0}")]
    BadMeta(serde_json::Error),
    #[error("Das Archiv ist zu gross.")]
    TooLarge,
    #[error("Dateizugriff fehlgeschlagen: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON konnte nicht geschrieben werden: {0}")]
    Json(#[from] serde_json::Error),
}

/// An open notebook.
#[derive(Clone, Debug, PartialEq)]
pub struct KritzelFile {
    pub meta: DocMeta,
    /// Pages by ID. Pages without a file are empty.
    pub pages: BTreeMap<String, Page>,
    /// All other entries in archive order (name, content).
    pub other: Vec<(String, Vec<u8>)>,
}

fn page_name(id: &str) -> String {
    format!("pages/{id}.json")
}

pub(crate) fn can_reuse_attachment(name: &str, content: &[u8]) -> bool {
    !name.starts_with("images/") && content.len() >= 128 * 1024
}

/// Reads only the header of a notebook (for the library). Unpacks nothing except `doc.json`.
pub fn read_meta(bytes: &[u8]) -> Result<DocMeta, ArchiveError> {
    read_meta_from(Cursor::new(bytes))
}

/// Reads only the ZIP index and the notebook header from a file or another reader.
pub fn read_meta_from(reader: impl Read + Seek) -> Result<DocMeta, ArchiveError> {
    load_meta(&mut ZipArchive::new(reader)?)
}

fn load_meta<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<DocMeta, ArchiveError> {
    let main = match read_entry(zip, "doc.json", MAX_JSON_BYTES)? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(ArchiveError::BadMeta),
        None => Err(ArchiveError::MissingMeta),
    };
    if main.is_ok() {
        return main;
    }
    match read_entry(zip, "doc.json.bak", MAX_JSON_BYTES)? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(ArchiveError::BadMeta),
        None => main,
    }
}

fn read_entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Result<Option<Vec<u8>>, ArchiveError> {
    match zip.by_name(name) {
        Ok(entry) if !entry.is_dir() => {
            let mut bytes = Vec::new();
            entry.take(limit + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit {
                return Err(ArchiveError::TooLarge);
            }
            Ok(Some(bytes))
        }
        Ok(_) | Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Data for a library preview. Only the first page and its images.
pub struct NotebookPreview {
    pub page: PageRef,
    pub elements: Vec<Element>,
    pub images: BTreeMap<String, Vec<u8>>,
    /// PDF background of the first page: bytes of `sources/<src>.pdf` and page index (`idx`).
    pub pdf: Option<(Vec<u8>, usize)>,
}

pub fn read_preview_from(
    reader: impl Read + Seek,
) -> Result<Option<NotebookPreview>, ArchiveError> {
    let mut zip = ZipArchive::new(reader)?;
    let Some(page) = load_meta(&mut zip)?.pages.into_iter().next() else {
        return Ok(None);
    };
    let name = page_name(&page.id);
    let mut read_page = |name: &str| {
        Ok::<_, ArchiveError>(
            read_entry(&mut zip, name, MAX_JSON_BYTES)?
                .and_then(|bytes| serde_json::from_slice::<Page>(&bytes).ok()),
        )
    };
    let elements = match read_page(&name)? {
        Some(page) => page,
        None => read_page(&format!("{name}.bak"))?.unwrap_or_default(),
    }
    .elements;
    let mut images = BTreeMap::new();
    let mut total: u64 = 0;
    for element in &elements {
        let Element::Image(image) = element else {
            continue;
        };
        if images.contains_key(&image.file) {
            continue;
        }
        let budget = MAX_ENTRY_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
        if let Some(bytes) = read_entry(&mut zip, &format!("images/{}", image.file), budget)? {
            total += bytes.len() as u64;
            images.insert(image.file.clone(), bytes);
        }
    }
    let pdf = match page.extra.get("src").and_then(|v| v.as_str()) {
        Some(source) => {
            let budget = MAX_ENTRY_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
            read_entry(&mut zip, &format!("sources/{source}.pdf"), budget)?.map(|bytes| {
                let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0);
                (bytes, index as usize)
            })
        }
        None => None,
    };
    Ok(Some(NotebookPreview {
        page,
        elements,
        images,
        pdf,
    }))
}

impl KritzelFile {
    /// Duplicates a page (paper or endless) together with its PDF reference, extensions, endless config and study covers.
    pub fn duplicate_paper_page(&mut self, source: &str, target: &str) -> Result<(), String> {
        if !crate::model::valid_archive_id(target)
            || self.meta.pages.iter().any(|page| page.id == target)
            || self.pages.contains_key(target)
            || self.entry(&format!("pages/{target}.json.bak")).is_some()
        {
            return Err("Ungültige oder bereits verwendete Seitenkennung.".into());
        }
        let index = self
            .meta
            .pages
            .iter()
            .position(|page| page.id == source)
            .ok_or("Seite nicht gefunden.")?;
        let mut page = self.meta.pages[index].clone();
        page.id = target.into();
        let content = self.pages.get(source).cloned().unwrap_or_default();
        if page.endless == Some(true) && self.entry("endless.json").is_some() {
            let mut data = self.endless_data()?;
            if let Some(cfg) = data.stored_config(source) {
                data.set_config(target, cfg)?;
                self.set_entry("endless.json", data.write()?);
            }
        }
        if self.entry("study.json").is_some() {
            let mut study = self.study_data()?;
            if study.copy_covers(source, target)? {
                self.set_entry("study.json", study.write()?);
            }
        }
        self.pages.insert(target.into(), content);
        self.meta.pages.insert(index + 1, page);
        Ok(())
    }

    /// New blank paper page at position `index` (0 = at the very front, length = at the end) like the legacy Android
    /// `DocStore.addBlankPage`: format like `like`; template, line spacing (`sp`) and paper color (`paper`) too, unless
    /// `like` is a PDF page (then blank paper in the format of the PDF page). Also allowed alongside endless pages so
    /// notebooks can freely mix paper and endless pages. Returns the position of the new page.
    pub fn insert_blank_page(
        &mut self,
        index: usize,
        id: &str,
        like: &PageRef,
    ) -> Result<usize, String> {
        if !crate::model::valid_archive_id(id)
            || self.meta.pages.iter().any(|page| page.id == id)
            || self.pages.contains_key(id)
        {
            return Err("Ungültige oder bereits verwendete Seitenkennung.".into());
        }
        let pdf = like.extra.contains_key("src");
        let mut extra = crate::model::Extra::default();
        if !pdf {
            for key in ["sp", "paper"] {
                if let Some(value) = like.extra.get(key) {
                    extra.insert(key.into(), value.clone());
                }
            }
        }
        let w = if like.w.is_finite() && like.w > 0.0 {
            like.w
        } else {
            595.0
        };
        let h = if like.h.is_finite() && like.h > 0.0 {
            like.h
        } else {
            842.0
        };
        let index = index.min(self.meta.pages.len());
        self.meta.pages.insert(
            index,
            PageRef {
                id: id.into(),
                w,
                h,
                tpl: if pdf {
                    "BLANK".into()
                } else {
                    like.tpl.clone()
                },
                endless: None,
                extra,
            },
        );
        self.pages.insert(id.into(), Default::default());
        Ok(index)
    }

    /// Inserts a blank endless canvas beside the other pages of any notebook (paper or endless).
    pub fn insert_canvas_page(
        &mut self,
        index: usize,
        id: &str,
        like: &PageRef,
    ) -> Result<usize, String> {
        self.insert_canvas_page_with_template(index, id, like, None)
    }

    /// Like [`Self::insert_canvas_page`], optionally overriding the new endless page's background template
    /// (`BLANK`, `LINED`, `GRID`, `DOTS`). Works in both paper and endless notebooks.
    pub fn insert_canvas_page_with_template(
        &mut self,
        index: usize,
        id: &str,
        like: &PageRef,
        template: Option<&str>,
    ) -> Result<usize, String> {
        if let Some(tpl) = template {
            if !crate::page_template::known(tpl) {
                return Err(format!("Unbekannte Papiervorlage „{tpl}“."));
            }
        }
        if !crate::model::valid_archive_id(id)
            || self.meta.pages.iter().any(|page| page.id == id)
            || self.pages.contains_key(id)
        {
            return Err("Ungültige oder bereits verwendete Seitenkennung.".into());
        }
        let mut page = crate::endless::new_page(id.into());
        let mut data = self.endless_data()?;
        let previous = data.stored_config(&like.id).unwrap_or_else(|| {
            let paper = like
                .extra
                .get("paper")
                .and_then(|v| v.as_i64())
                .map(|c| c as u32);
            crate::endless::Config {
                bg: if like.extra.contains_key("src") {
                    "BLANK".into()
                } else {
                    like.tpl.clone()
                },
                paper,
                ..Default::default()
            }
        });
        let bg = template.map(str::to_owned).unwrap_or(previous.bg);
        page.tpl = bg.clone();
        data.set_config(
            id,
            crate::endless::Config {
                bg,
                paper: previous.paper,
                ..Default::default()
            },
        )?;
        let endless = data.write()?;
        let index = index.min(self.meta.pages.len());
        self.meta.pages.insert(index, page);
        self.pages.insert(id.into(), Page::default());
        self.set_entry("endless.json", endless);
        Ok(index)
    }

    /// Deletes a paper page like the legacy Android `DocStore.deletePage`: the last page stays, the content is not
    /// destroyed but set aside in the notebook as `pages/<id>.json.geloescht`. The page's covers are dropped.
    /// Returns the number of the page that should be current afterwards.
    pub fn delete_paper_page(&mut self, id: &str) -> Result<usize, String> {
        if self
            .meta
            .pages
            .iter()
            .any(|page| page.id == id && page.endless == Some(true))
        {
            return Err("Eine Endlosfläche lässt sich nicht als Seite löschen.".into());
        }
        self.delete_page(id)
    }

    /// Deletes a page of either kind. Canvas settings stay keyed by ID for undo and backup.
    pub fn delete_page(&mut self, id: &str) -> Result<usize, String> {
        if self.meta.pages.len() <= 1 {
            return Err("Die letzte Seite eines Hefts bleibt bestehen.".into());
        }
        let index = self
            .meta
            .pages
            .iter()
            .position(|page| page.id == id)
            .ok_or("Seite nicht gefunden.")?;
        let content = self.pages.get(id).cloned().unwrap_or_default();
        let backup = serde_json::to_vec(&content).map_err(|e| e.to_string())?;
        let mut study = None;
        if self.entry("study.json").is_some() {
            let mut data = self.study_data()?;
            data.remove_page(id)?;
            study = Some(data.write()?);
        }
        self.set_entry(&format!("pages/{id}.json.geloescht"), backup);
        if let Some(bytes) = study {
            self.set_entry("study.json", bytes);
        }
        self.meta.pages.remove(index);
        self.remove_page(id);
        Ok(index.saturating_sub(1).min(self.meta.pages.len() - 1))
    }

    /// Moves a page to another position (page sidebar: hold and drag, arrows up/down).
    /// `to` is the position in the new order. Content, covers and PDF references are attached to the page ID
    /// and move along. Returns the new position; invalid positions are an error, the same position changes nothing.
    pub fn move_paper_page(&mut self, from: usize, to: usize) -> Result<usize, String> {
        let n = self.meta.pages.len();
        if from >= n || to >= n {
            return Err("Seite nicht gefunden.".into());
        }
        if from != to {
            let page = self.meta.pages.remove(from);
            self.meta.pages.insert(to, page);
        }
        Ok(to)
    }

    pub fn study_data(&self) -> Result<crate::study::StudyData, String> {
        self.entry("study.json")
            .map(crate::study::StudyData::read)
            .transpose()
            .map(Option::unwrap_or_default)
    }
    pub fn set_covers(
        &mut self,
        page: &str,
        covers: Vec<crate::study::Cover>,
    ) -> Result<(), String> {
        if covers.is_empty() && self.entry("study.json").is_none() {
            return Ok(());
        }
        if !self.pages.contains_key(page) {
            return Err("Seite nicht gefunden.".into());
        }
        let mut study = self.study_data()?;
        study.set_covers(page, covers)?;
        self.set_entry("study.json", study.write()?);
        Ok(())
    }
    pub fn endless_data(&self) -> Result<crate::endless::EndlessData, String> {
        self.entry("endless.json")
            .map(crate::endless::EndlessData::read)
            .transpose()
            .map(Option::unwrap_or_default)
    }
    pub fn put_cover(&mut self, page: &str, cover: crate::study::Cover) -> Result<(), String> {
        if !self.pages.contains_key(page) {
            return Err("Seite nicht gefunden.".into());
        }
        let mut study = self.study_data()?;
        study.put(page, cover)?;
        self.set_entry("study.json", study.write()?);
        Ok(())
    }
    pub fn remove_cover(&mut self, page: &str, id: &str) -> Result<(), String> {
        if self.entry("study.json").is_none() {
            return Ok(());
        }
        let mut study = self.study_data()?;
        study.remove(page, id)?;
        self.set_entry("study.json", study.write()?);
        Ok(())
    }
    pub fn set_endless(
        &mut self,
        page: &str,
        config: crate::endless::Config,
    ) -> Result<(), String> {
        if !self.pages.contains_key(page) {
            return Err("Seite nicht gefunden.".into());
        }
        let mut endless = self.endless_data()?;
        endless.set_config(page, config)?;
        self.set_entry("endless.json", endless.write()?);
        Ok(())
    }
    /// New, empty notebook.
    pub fn new(meta: DocMeta) -> Self {
        let pages = meta
            .pages
            .iter()
            .map(|p| (p.id.clone(), Page::default()))
            .collect();
        KritzelFile {
            meta,
            pages,
            other: Vec::new(),
        }
    }

    /// Reads an archive from bytes.
    pub fn read(bytes: &[u8]) -> Result<Self, ArchiveError> {
        Self::read_from(Cursor::new(bytes))
    }

    /// While reading, holds only the document and the JSON buffer of one page in memory.
    pub fn read_from(mut reader: impl Read + Seek) -> Result<Self, ArchiveError> {
        let start = reader.stream_position()?;
        let archive_size = reader.seek(SeekFrom::End(0))?;
        reader.seek(SeekFrom::Start(start))?;
        let mut zip = ZipArchive::new(reader)?;
        let meta = load_meta(&mut zip)?;
        let expected: HashMap<_, _> = meta
            .pages
            .iter()
            .map(|p| (page_name(&p.id), &p.id))
            .collect();
        let mut pages = BTreeMap::new();
        let mut other = Vec::new();
        let mut json = Vec::new();
        let mut total: u64 = 0;
        for i in 0..zip.len() {
            let f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let name = f.name()?;
            if name == "doc.json" {
                continue;
            }
            if let Some(&id) = expected.get(name.as_ref()) {
                let budget = MAX_JSON_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
                json.clear();
                f.take(budget + 1).read_to_end(&mut json)?;
                if json.len() as u64 > budget {
                    return Err(ArchiveError::TooLarge);
                }
                total += json.len() as u64;
                if let Ok(mut page) = serde_json::from_slice::<Page>(&json) {
                    // Charts of the earlier signal diagram become one coordinate system with signal shapes.
                    crate::signal::adopt_inline(&mut page.elements);
                    pages.insert(id.clone(), page);
                }
            } else {
                let name = name.into_owned();
                let budget = MAX_ENTRY_BYTES.min(MAX_TOTAL_BYTES.saturating_sub(total));
                // Stored attachments cannot exceed the archive itself. Use
                // the real file length as a ceiling for the ZIP size hint.
                let mut bytes = if f.compression() == CompressionMethod::Stored {
                    Vec::with_capacity(
                        f.compressed_size()
                            .min(archive_size)
                            .min(budget)
                            .min(isize::MAX as u64) as usize,
                    )
                } else {
                    Vec::new()
                };
                f.take(budget + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > budget {
                    return Err(ArchiveError::TooLarge);
                }
                total += bytes.len() as u64;
                other.push((name, bytes));
            }
        }
        if pages.len() < expected.len() {
            let backups: HashMap<_, _> = other
                .iter()
                .filter(|(name, _)| name.ends_with(".json.bak"))
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
                .collect();
            for p in &meta.pages {
                pages.entry(p.id.clone()).or_insert_with(|| {
                    backups
                        .get(format!("{}.bak", page_name(&p.id)).as_str())
                        .and_then(|bytes| serde_json::from_slice(bytes).ok())
                        .unwrap_or_default()
                });
            }
        }
        Ok(KritzelFile { meta, pages, other })
    }

    /// Writes the archive. `doc.json` first, then the pages in notebook order, then the rest.
    pub fn write(&self) -> Result<Vec<u8>, ArchiveError> {
        Ok(self.write_to(Cursor::new(Vec::new()))?.into_inner())
    }

    /// Writes v1 directly into a seekable writer, e.g. a temporary file.
    pub fn write_to<W: Write + Seek>(&self, writer: W) -> Result<W, ArchiveError> {
        self.write_with_reuse(writer, |_, _, _| Ok(false))
    }

    pub(crate) fn write_with_reuse<W: Write + Seek>(
        &self,
        writer: W,
        mut reuse: impl FnMut(&mut ZipWriter<W>, &str, &[u8]) -> Result<bool, ArchiveError>,
    ) -> Result<W, ArchiveError> {
        let mut zip = ZipWriter::new(writer);
        let deflate = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6));
        let store = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        zip.start_file("doc.json", deflate)?;
        let mut json = serde_json::to_vec(&self.meta)?;
        zip.write_all(&json)?;
        for p in &self.meta.pages {
            self.encode_page(&p.id, &mut json)?;
            let name = page_name(&p.id);
            if !reuse(&mut zip, &name, &json)? {
                zip.start_file(name, deflate)?;
                zip.write_all(&json)?;
            }
        }
        for (name, data) in &self.other {
            if can_reuse_attachment(name, data) && reuse(&mut zip, name, data)? {
                continue;
            }
            let opt = if name.starts_with("images/") {
                store
            } else {
                deflate
            };
            zip.start_file(name.as_str(), opt)?;
            zip.write_all(data)?;
        }
        Ok(zip.finish()?)
    }

    fn encode_page(&self, id: &str, json: &mut Vec<u8>) -> Result<(), ArchiveError> {
        json.clear();
        serde_json::to_writer(json, self.pages.get(id).unwrap_or(&Page::default()))?;
        Ok(())
    }

    /// Writes the archive without the entry `skip` (e.g. an embedded source stored elsewhere).
    pub fn write_without(&self, skip: &str) -> Result<Vec<u8>, String> {
        let light = KritzelFile {
            meta: self.meta.clone(),
            pages: self.pages.clone(),
            other: self
                .other
                .iter()
                .filter(|(name, _)| name != skip)
                .cloned()
                .collect(),
        };
        light.write().map_err(|e| e.to_string())
    }

    /// Raw content of another entry (e.g. `study.json`, `images/a.png`).
    pub fn entry(&self, name: &str) -> Option<&[u8]> {
        self.other
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, b)| b.as_slice())
    }

    /// Removes another entry (e.g. the `.bak` of a deleted page).
    pub fn remove_entry(&mut self, name: &str) {
        self.other.retain(|(n, _)| n != name);
    }

    /// Removes a page together with its page file and `.bak` (the caller changes the page list in `meta`).
    pub fn remove_page(&mut self, id: &str) {
        self.pages.remove(id);
        self.remove_entry(&format!("pages/{id}.json.bak"));
    }

    /// Sets or replaces another entry.
    pub fn set_entry(&mut self, name: &str, data: Vec<u8>) {
        match self.other.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = data,
            None => self.other.push((name.to_string(), data)),
        }
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn zip_bomb_doc_json_is_rejected_without_oom() {
        // 17 MiB of spaces compresses to ~17 KiB with DEFLATE, exceeding MAX_JSON_BYTES (16 MiB).
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opt = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(9));
            zip.start_file("doc.json", opt).unwrap();
            let chunk = vec![b' '; 64 * 1024];
            for _ in 0..272 {
                zip.write_all(&chunk).unwrap();
            }
            zip.finish().unwrap();
        }
        let bomb = cursor.into_inner();
        assert!(bomb.len() < 128 * 1024, "compressed bomb should be tiny");
        assert!(matches!(read_meta(&bomb), Err(ArchiveError::TooLarge)));
        assert!(matches!(
            KritzelFile::read(&bomb),
            Err(ArchiveError::TooLarge)
        ));
    }

    #[test]
    fn insert_canvas_page_with_template_sets_background() {
        let mut file = KritzelFile::new(DocMeta {
            id: "nb".into(),
            title: "Endlos".into(),
            folder: String::new(),
            created: 0,
            modified: 0,
            pages: vec![crate::endless::new_page("p1".into())],
            sources: vec![],
            extra: Default::default(),
        });
        let like = file.meta.pages[0].clone();
        let idx = file
            .insert_canvas_page_with_template(1, "p2", &like, Some("GRID"))
            .unwrap();
        assert_eq!(idx, 1);
        assert_eq!(file.meta.pages[1].tpl, "GRID");
        assert_eq!(file.meta.pages[1].endless, Some(true));
        let data = file.endless_data().unwrap();
        assert_eq!(data.stored_config("p2").unwrap().bg, "GRID");
    }

    #[test]
    fn notebooks_can_freely_mix_paper_and_endless_pages() {
        let mut file = KritzelFile::new(DocMeta {
            id: "mix".into(),
            title: "Gemischt".into(),
            folder: String::new(),
            created: 0,
            modified: 0,
            pages: vec![crate::endless::new_page("e1".into())],
            sources: vec![],
            extra: Default::default(),
        });
        let a4 = crate::page_template::paper_page("tpl", 595.0, 842.0, "LINED", 0.0, None).unwrap();
        let p_idx = file.insert_blank_page(1, "p1", &a4).unwrap();
        assert_eq!(p_idx, 1);
        assert_eq!(file.meta.pages[1].endless, None);
        assert_eq!(file.meta.pages[1].tpl, "LINED");

        // Adding an endless page from a paper page template also works.
        let paper_like = file.meta.pages[1].clone();
        let e2_idx = file
            .insert_canvas_page_with_template(2, "e2", &paper_like, Some("DOTS"))
            .unwrap();
        assert_eq!(e2_idx, 2);
        assert_eq!(file.meta.pages[2].endless, Some(true));
        assert_eq!(file.meta.pages[2].tpl, "DOTS");
        assert_eq!(
            file.endless_data().unwrap().stored_config("e2").unwrap().bg,
            "DOTS"
        );

        // Duplicating an endless page preserves its endless background config.
        file.duplicate_paper_page("e2", "e2-copy").unwrap();
        assert_eq!(file.meta.pages[3].id, "e2-copy");
        assert_eq!(file.meta.pages[3].endless, Some(true));
        assert_eq!(
            file.endless_data()
                .unwrap()
                .stored_config("e2-copy")
                .unwrap()
                .bg,
            "DOTS"
        );
    }
}
