//! Streaming file exchange for native apps. The UI manages the local document folder;
//! this adapter reads/writes the shared archive format without holding whole PDFs in RAM.
use crate::archive::{can_reuse_attachment, ArchiveError, KritzelFile, NotebookPreview};
use crate::model::DocMeta;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("{0}")]
    Invalid(String),
    #[error("Dateizugriff fehlgeschlagen: {0}")]
    Io(#[from] io::Error),
    #[error("Ungültiges Kritzel-Archiv: {0}")]
    Zip(#[from] zip::result::ZipError),
}
fn invalid(s: &str) -> StorageError {
    StorageError::Invalid(s.to_string())
}

/// IDs are also used as directory/file names; do not allow path components.
pub fn validate_document_id(id: &str) -> Result<(), StorageError> {
    if !crate::model::valid_archive_id(id) {
        return Err(invalid("Ungültige Heft-, Seiten- oder Quellenkennung"));
    }
    Ok(())
}
fn validate_meta(m: &DocMeta) -> Result<(), StorageError> {
    validate_document_id(&m.id)?;
    let mut seen = HashSet::new();
    for p in &m.pages {
        validate_document_id(&p.id)?;
        if !seen.insert(&p.id) {
            return Err(invalid("Doppelte Seitenkennung"));
        }
    }
    for s in &m.sources {
        validate_document_id(s)?;
    }
    Ok(())
}
fn safe_name(name: &str) -> Result<(), StorageError> {
    let clean = name.strip_suffix('/').unwrap_or(name);
    if clean.is_empty()
        || clean.contains(['\\', ':', '\0'])
        || clean
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(invalid("Ungültiger Pfad im Archiv"));
    }
    Ok(())
}
const META_LIMIT: u64 = 16 * 1024 * 1024;
/// Maximum uncompressed size per extracted file (256 MiB, defeats ZIP bombs).
const EXTRACT_ENTRY_LIMIT: u64 = 256 * 1024 * 1024;
/// Maximum total uncompressed size per extracted archive (1 GiB).
const EXTRACT_TOTAL_LIMIT: u64 = 1024 * 1024 * 1024;
fn read_limited(reader: impl Read) -> Result<Vec<u8>, StorageError> {
    let mut b = Vec::new();
    reader.take(META_LIMIT + 1).read_to_end(&mut b)?;
    if b.len() as u64 > META_LIMIT {
        return Err(invalid("doc.json ist zu gross"));
    }
    Ok(b)
}
fn meta_bytes(
    main: Option<Vec<u8>>,
    backup: Option<Vec<u8>>,
) -> Result<(DocMeta, Vec<u8>), StorageError> {
    for b in [main, backup].into_iter().flatten() {
        if let Ok(meta) = serde_json::from_slice::<DocMeta>(&b) {
            validate_meta(&meta)?;
            return Ok((meta, b));
        }
    }
    Err(invalid(
        "doc.json fehlt oder ist defekt (auch keine lesbare .bak)",
    ))
}
fn local_meta(dir: &Path) -> Result<(DocMeta, Vec<u8>), StorageError> {
    let load = |name| -> Result<Option<Vec<u8>>, StorageError> {
        let path = dir.join(name);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_file() => Ok(Some(read_limited(File::open(path)?)?)),
            Ok(_) => Err(invalid("Dokumentdatei ist keine reguläre Datei")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    };
    meta_bytes(load("doc.json")?, load("doc.json.bak")?)
}
fn collect(
    dir: &Path,
    base: &Path,
    exclude: &[String],
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), StorageError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let p = entry.path();
        if ty.is_symlink() {
            return Err(invalid(
                "Symbolische Links werden nicht ins Heft übernommen",
            ));
        }
        if ty.is_dir() {
            collect(&p, base, exclude, out)?;
        } else if ty.is_file() {
            let name = p
                .strip_prefix(base)
                .map_err(|_| invalid("Ungültiger Dokumentpfad"))?
                .to_str()
                .ok_or_else(|| invalid("Dateiname ist kein UTF-8"))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            safe_name(&name)?;
            if name.ends_with(".tmp") || name.contains(".defekt-") || name.ends_with(".geloescht") {
                continue;
            }
            if let Some(s) = name
                .strip_prefix("sources/")
                .and_then(|n| n.strip_suffix(".pdf"))
            {
                if exclude.iter().any(|e| e == s) {
                    continue;
                }
            }
            out.push((name, p));
        }
    }
    Ok(())
}
struct Temp(PathBuf);
impl Temp {
    fn create(parent: &Path) -> io::Result<(Self, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = parent.join(format!(
                ".kritzel-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((Self(path), file)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Opens a notebook without an extra copy of the complete ZIP archive.
pub fn read_archive(path: &Path) -> Result<KritzelFile, ArchiveError> {
    KritzelFile::read_from(BufReader::new(File::open(path)?))
}

/// Library index: reads only the ZIP index and the notebook header.
pub fn read_archive_meta(path: &Path) -> Result<DocMeta, ArchiveError> {
    crate::archive::read_meta_from(BufReader::new(File::open(path)?))
}

pub fn read_archive_preview(path: &Path) -> Result<Option<NotebookPreview>, ArchiveError> {
    crate::archive::read_preview_from(BufReader::new(File::open(path)?))
}

/// Writes directly to a temporary file on the same file system.
/// The existing notebook stays fully readable until it has completed successfully.
pub fn save_archive(file: &KritzelFile, target: &Path) -> Result<(), ArchiveError> {
    let resolved;
    let target = match fs::symlink_metadata(target) {
        Ok(metadata) if metadata.is_symlink() => {
            resolved = fs::canonicalize(target)?;
            resolved.as_path()
        }
        Ok(_) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => target,
        Err(error) => return Err(error.into()),
    };
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let previous = if file.meta.pages.len() > 1
        || file
            .other
            .iter()
            .any(|(name, data)| can_reuse_attachment(name, data))
    {
        File::open(target)
            .ok()
            .and_then(|f| ZipArchive::new(BufReader::new(f)).ok())
    } else {
        None
    };
    let (temp, output) = if let Some(previous) = previous {
        // A stale, corrupt, or concurrently modified source is only a cache miss.
        write_reused(file, parent, previous).or_else(|_| write_fresh(file, parent))?
    } else {
        write_fresh(file, parent)?
    };
    match fs::metadata(target) {
        Ok(metadata) => output.set_permissions(metadata.permissions())?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    output.sync_all()?;
    drop(output);
    fs::rename(&temp.0, target)?;
    Ok(())
}

fn write_fresh(file: &KritzelFile, parent: &Path) -> Result<(Temp, File), ArchiveError> {
    let (temp, output) = Temp::create(parent)?;
    let mut writer = file.write_to(BufWriter::new(output))?;
    writer.flush()?;
    Ok((
        temp,
        writer.into_inner().map_err(|error| error.into_error())?,
    ))
}

fn write_reused(
    file: &KritzelFile,
    parent: &Path,
    mut previous: ZipArchive<BufReader<File>>,
) -> Result<(Temp, File), ArchiveError> {
    let (temp, output) = Temp::create(parent)?;
    let mut packed = Vec::new();
    let mut buffer = [0; 32 * 1024];
    let mut writer = file.write_with_reuse(BufWriter::new(output), |zip, name, content| {
        let Ok(entry) = previous.by_name(name) else {
            return Ok(false);
        };
        if !entry.is_file()
            || entry.is_symlink()
            || entry.compression() != CompressionMethod::Deflated
            || entry.size() != content.len() as u64
            || entry.compressed_size() > 16 * 1024 * 1024
        {
            return Ok(false);
        }
        // Validate the same compressed bytes we will actually write, even if
        // another process changes the source archive while it is open.
        packed.clear();
        let mut snapshot = ZipWriter::new(io::Cursor::new(&mut packed));
        snapshot.raw_copy_file_rename(entry, name)?;
        snapshot.finish()?;
        let mut checked = ZipArchive::new(io::Cursor::new(packed.as_slice()))?;
        {
            let mut entry = checked.by_name(name)?;
            for chunk in content.chunks(buffer.len()) {
                let actual = &mut buffer[..chunk.len()];
                entry.read_exact(actual)?;
                if actual != chunk {
                    return Ok(false);
                }
            }
            // Read EOF, which also checks the entry's CRC.
            if entry.read(&mut buffer[..1])? != 0 {
                return Ok(false);
            }
        }
        zip.raw_copy_file_rename(checked.by_name(name)?, name)?;
        Ok(true)
    })?;
    writer.flush()?;

    Ok((
        temp,
        writer.into_inner().map_err(|error| error.into_error())?,
    ))
}

/// Packs an unpacked document folder. The target file is replaced only after a successful write.
/// The output must be outside the source folder. PDFs and images are not compressed again.
pub fn pack_directory(
    source: &Path,
    target: &Path,
    exclude_sources: &[String],
) -> Result<(), StorageError> {
    let base = fs::canonicalize(source)?;
    for id in exclude_sources {
        validate_document_id(id)?;
    }
    let (_, meta) = local_meta(&base)?;
    let mut files = Vec::new();
    collect(&base, &base, exclude_sources, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let parent = fs::canonicalize(parent)?;
    if parent.starts_with(&base) {
        return Err(invalid("Zielarchiv darf nicht im Dokumentordner liegen"));
    }
    let (temp, file) = Temp::create(&parent)?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let deflate = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6));
    zip.start_file("doc.json", deflate)?;
    zip.write_all(&meta)?;
    for (name, path) in files {
        if name == "doc.json" {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let opt = if ["pdf", "png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) {
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
        } else {
            deflate
        };
        zip.start_file(name.as_str(), opt)?;
        io::copy(&mut BufReader::new(File::open(path)?), &mut zip)?;
    }
    let mut writer = zip.finish()?;
    writer.flush()?;
    writer.get_ref().sync_all()?;
    drop(writer);
    fs::rename(&temp.0, target)?;
    Ok(())
}

/// Unpacks into an empty staging folder. All paths and IDs are checked before the first write.
/// `doc.json` is restored from `.bak` if needed. Only afterwards does the app decide on the swap.
pub fn extract_archive(archive: &Path, staging: &Path) -> Result<DocMeta, StorageError> {
    if fs::symlink_metadata(staging)?.file_type().is_symlink()
        || fs::read_dir(staging)?.next().is_some()
    {
        return Err(invalid(
            "Staging-Ordner muss leer und ein echtes Verzeichnis sein",
        ));
    }
    let mut zip = ZipArchive::new(BufReader::new(File::open(archive)?))?;
    let mut seen = HashSet::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        let name = f.name()?;
        safe_name(&name)?;
        if !seen.insert(name.trim_end_matches('/').to_string()) {
            return Err(invalid("Doppelter Archivpfad"));
        }
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(invalid("Symbolischer Link im Archiv"));
        }
    }
    let mut load = |name| -> Result<Option<Vec<u8>>, StorageError> {
        match zip.by_name(name) {
            Ok(f) => Ok(Some(read_limited(f)?)),
            Err(zip::result::ZipError::FileNotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    };
    let (meta, raw) = meta_bytes(load("doc.json")?, load("doc.json.bak")?)?;
    // Check whether a file also appears as a parent directory.
    for name in &seen {
        let mut parts = name.rsplitn(2, '/');
        parts.next();
        if let Some(mut parent) = parts.next() {
            loop {
                if let Ok(f) = zip.by_name(parent) {
                    if !f.is_dir() {
                        return Err(invalid("Datei und Verzeichnis kollidieren im Archiv"));
                    }
                }
                if let Some((p, _)) = parent.rsplit_once('/') {
                    parent = p;
                } else {
                    break;
                }
            }
        }
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        let name = f.name()?.to_string();
        let out = staging.join(&name);
        if f.is_dir() {
            fs::create_dir_all(out)?;
            continue;
        }
        fs::create_dir_all(
            out.parent()
                .ok_or_else(|| invalid("Ungültiger Archivpfad"))?,
        )?;
        let budget = EXTRACT_ENTRY_LIMIT.min(EXTRACT_TOTAL_LIMIT.saturating_sub(total));
        let mut output = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(out)?);
        let copied = io::copy(&mut f.take(budget + 1), &mut output)?;
        if copied > budget {
            return Err(invalid("Das Archiv ist zu gross."));
        }
        total += copied;
        output.flush()?;
    }
    fs::write(staging.join("doc.json"), raw)?;
    Ok(meta)
}
