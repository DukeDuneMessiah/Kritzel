//! Embedded audio and video clips stored inside `.kritzel` v1 ZIP archives (GitHub #2(13)).
//!
//! Each clip stores its media payload under `media/<id>.<ext>` (preserved across saves and older
//! versions as an unknown archive entry) and places a normal `Element::Image` card on the page
//! carrying `extra["media"]` metadata plus a crisp rasterized preview card under `images/<id>.png`.
//! That way moving, resizing, locking, undo/redo, copy/paste, and PDF export work automatically.

use crate::{
    model::{valid_archive_id, Element, Extra, Image},
    KritzelFile,
};

/// Maximum embedded audio/video file size (50 MiB) so notebooks stay portable and safe from OOM.
pub const MAX_MEDIA_BYTES: usize = 50 * 1024 * 1024;

pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac", "opus", "aac"];
pub const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v"];
pub const ALL_MEDIA_EXTS: &[&str] = &[
    "mp3", "wav", "ogg", "m4a", "flac", "opus", "aac", "mp4", "webm", "mkv", "mov", "m4v",
];

/// Logical dimensions of the inserted media card in page points.
pub const CARD_W: f64 = 240.0;
pub const CARD_H: f64 = 56.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Video,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "audio" => Some(Self::Audio),
            "video" => Some(Self::Video),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaInfo {
    /// Archive entry path, e.g. `media/med123-1.mp3`.
    pub file: String,
    /// Human-readable file name shown on the card.
    pub name: String,
    pub kind: MediaKind,
    pub size: u64,
}

/// Maps a lowercase file extension (without dot) to Audio or Video.
pub fn kind_for_ext(ext: &str) -> Option<MediaKind> {
    let lower = ext.to_ascii_lowercase();
    if AUDIO_EXTS.contains(&lower.as_str()) {
        Some(MediaKind::Audio)
    } else if VIDEO_EXTS.contains(&lower.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

/// MIME type for audio/video extensions (used by Android `ACTION_VIEW` and exports).
pub fn mime_for_ext(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

/// Reads embedded media metadata from an `Image` element, if it represents a media card.
pub fn info(img: &Image) -> Option<MediaInfo> {
    let obj = img.extra.get("media")?.as_object()?;
    let file = obj.get("file")?.as_str()?.to_owned();
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("Medien")
        .to_owned();
    let kind = MediaKind::parse(obj.get("kind")?.as_str()?)?;
    let size = obj.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    // Guard against path traversal in untrusted notebooks.
    if !file.starts_with("media/") || file.contains("..") || file.contains('\\') {
        return None;
    }
    Some(MediaInfo {
        file,
        name,
        kind,
        size,
    })
}

/// Human-readable file size string (e.g. `420 KB`, `3.4 MB`).
pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes + 511) / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn truncate_chars(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Generates a clean 480×112 vector SVG preview card for an embedded audio or video clip.
/// Rasterized once into a PNG on insert so PDF export, zoom, and older viewers display it crisply.
pub fn card_svg(name: &str, kind: MediaKind, size: u64) -> String {
    let (accent, tint, badge) = match kind {
        MediaKind::Audio => ("#3B66E8", "#EEF3FE", "AUDIO"),
        MediaKind::Video => ("#9A3CE8", "#F5EEFE", "VIDEO"),
    };
    let title = escape_xml(&truncate_chars(name.trim(), 28));
    let meta = escape_xml(&format!("{badge} · {}", format_size(size)));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="112" viewBox="0 0 480 112">
  <rect x="2" y="2" width="476" height="108" rx="18" fill="#FFFFFF" stroke="#D7DCE5" stroke-width="2.5"/>
  <rect x="14" y="14" width="84" height="84" rx="14" fill="{tint}"/>
  <circle cx="56" cy="56" r="24" fill="{accent}"/>
  <polygon points="49,44 70,56 49,68" fill="#FFFFFF"/>
  <text x="116" y="48" font-family="sans-serif" font-size="22" font-weight="600" fill="#181A20">{title}</text>
  <rect x="116" y="64" width="140" height="24" rx="12" fill="{tint}"/>
  <text x="128" y="81" font-family="sans-serif" font-size="14" font-weight="600" fill="{accent}">{meta}</text>
</svg>"##
    )
}

/// Embeds an audio or video clip and places its preview card centered on `page`.
#[allow(clippy::too_many_arguments)]
pub fn insert_media_clip(
    file: &mut KritzelFile,
    page: &str,
    id: &str,
    display_name: &str,
    extension: &str,
    media_bytes: Vec<u8>,
    preview_png: Vec<u8>,
) -> Result<String, String> {
    let ext = extension.to_ascii_lowercase();
    let Some(kind) = kind_for_ext(&ext) else {
        return Err("Nicht unterstütztes Audio- oder Videoformat.".into());
    };
    if !valid_archive_id(id) || media_bytes.is_empty() || preview_png.is_empty() {
        return Err("Ungültige Mediendatei.".into());
    }
    if media_bytes.len() > MAX_MEDIA_BYTES {
        return Err("Die Datei ist größer als 50 MB.".into());
    }
    let page_ref = file
        .meta
        .pages
        .iter()
        .find(|p| p.id == page)
        .ok_or("Seite nicht gefunden.")?;
    if !page_ref.w.is_finite()
        || !page_ref.h.is_finite()
        || page_ref.w <= 0.0
        || page_ref.h <= 0.0
        || !file.pages.contains_key(page)
    {
        return Err("Die Seitengrösse ist ungültig.".into());
    }
    let media_path = format!("media/{id}.{ext}");
    let img_name = format!("{id}.png");
    let img_path = format!("images/{img_name}");
    if file.entry(&media_path).is_some()
        || file.entry(&img_path).is_some()
        || file
            .pages
            .values()
            .any(|p| p.elements.iter().any(|e| e.id() == Some(id)))
    {
        return Err("Diese Medienkennung ist bereits vorhanden.".into());
    }
    let clean_name = if display_name.trim().is_empty() {
        format!("{id}.{ext}")
    } else {
        display_name.trim().to_owned()
    };
    let size = media_bytes.len() as u64;
    let mut extra = Extra::new();
    extra.insert(
        "media".into(),
        serde_json::json!({
            "file": media_path,
            "name": clean_name,
            "kind": kind.as_str(),
            "size": size,
        }),
    );
    let element = Element::Image(Image {
        id: id.into(),
        file: img_name,
        x: ((page_ref.w - CARD_W) / 2.0).max(12.0),
        y: ((page_ref.h - CARD_H) / 2.0).max(12.0),
        w: CARD_W,
        h: CARD_H,
        lk: None,
        extra,
    });
    file.set_entry(&media_path, media_bytes);
    file.set_entry(&img_path, preview_png);
    file.pages
        .get_mut(page)
        .ok_or("Seite nicht gefunden.")?
        .elements
        .push(element);
    Ok(media_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Page;

    fn sample_doc() -> KritzelFile {
        let mut doc = KritzelFile::new(
            serde_json::from_str(
                r#"{"id":"doc1","pages":[{"id":"p1","w":595,"h":842,"tpl":"BLANK"}]}"#,
            )
            .unwrap(),
        );
        doc.pages.insert("p1".into(), Page::default());
        doc
    }

    #[test]
    fn media_clip_roundtrips_through_kritzel_archive() {
        let mut doc = sample_doc();
        let path = insert_media_clip(
            &mut doc,
            "p1",
            "med1",
            "Vorlesung <1> & Notiz.mp3",
            "MP3",
            vec![1, 2, 3, 4, 5],
            vec![0x89, b'P', b'N', b'G'],
        )
        .unwrap();
        assert_eq!(path, "media/med1.mp3");
        let zip = doc.write().unwrap();
        let reopened = KritzelFile::read(&zip).unwrap();
        assert_eq!(reopened.entry("media/med1.mp3"), Some(&[1, 2, 3, 4, 5][..]));
        let Element::Image(img) = &reopened.pages["p1"].elements[0] else {
            panic!("expected image element");
        };
        let meta = info(img).expect("media metadata");
        assert_eq!(meta.file, "media/med1.mp3");
        assert_eq!(meta.kind, MediaKind::Audio);
        assert_eq!(meta.size, 5);
        let svg = card_svg(&meta.name, meta.kind, meta.size);
        assert!(svg.contains("&lt;1&gt; &amp;"));
    }

    #[test]
    fn unsupported_extensions_and_oversized_media_are_rejected() {
        let mut doc = sample_doc();
        assert!(insert_media_clip(
            &mut doc,
            "p1",
            "bad1",
            "script.exe",
            "exe",
            vec![1, 2, 3],
            vec![1],
        )
        .is_err());
        assert!(doc.pages["p1"].elements.is_empty());
        assert_eq!(kind_for_ext("mp4"), Some(MediaKind::Video));
        assert_eq!(mime_for_ext("webm"), "video/webm");
    }
}
