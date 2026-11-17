//! Streaming exchange of the Android app: unchanged content, backups, errors without data loss.
use kritzel_core::storage::{
    extract_archive, pack_directory, read_archive, read_archive_meta, read_archive_preview,
    save_archive, validate_document_id,
};
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "kritzel-storage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn put(&self, name: &str, data: &[u8]) {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
const META: &[u8] = br#"{"id":"heft-1","pages":[{"id":"p1","w":595,"h":842,"tpl":"GRID","future":42}],"sources":["pdf1"],"future":{"v":3}}"#;

#[test]
fn native_save_replaces_only_a_complete_v1_archive() {
    let dir = Dir::new();
    let path = dir.0.join("heft.kritzel");
    let mut file = kritzel_core::KritzelFile::read(&zip(&[
        ("doc.json.bak", META),
        ("pages/p1.json", b"invalid"),
        ("pages/p1.json.bak", br#"{"future":7}"#),
        ("images/sample.png", &[0x81, 0x00, 0xff]),
    ]))
    .unwrap();
    assert_eq!(file.pages["p1"].extra["future"], 7);
    let mut second = file.meta.pages[0].clone();
    second.id = "p2".into();
    file.meta.pages.push(second);
    file.pages.insert("p2".into(), Default::default());
    file.pages.get_mut("p1").unwrap().elements.push(
        serde_json::from_str(
            r#"{"t":"i","id":"img","file":"sample.png","x":0,"y":0,"w":10,"h":10}"#,
        )
        .unwrap(),
    );
    file.other.push(("images/unused.png".into(), vec![7; 100]));
    file.set_entry("sources/pdf1.pdf", vec![23; 256 * 1024]);
    save_archive(&file, &path).unwrap();
    assert_eq!(read_archive_meta(&path).unwrap(), file.meta);
    assert_eq!(read_archive(&path).unwrap(), file);
    let preview = read_archive_preview(&path).unwrap().unwrap();
    assert_eq!(preview.page, file.meta.pages[0]);
    assert_eq!(preview.elements, file.pages["p1"].elements);
    assert_eq!(preview.images.len(), 1);
    assert_eq!(preview.images["sample.png"], [0x81, 0x00, 0xff]);
    assert_eq!(
        preview.pdf, None,
        "erste Seite ohne `src` hat keinen PDF-Hintergrund"
    );

    let before = std::fs::read(&path).unwrap();
    file.other.push(("doc.json".into(), b"duplicate".to_vec()));
    assert!(save_archive(&file, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);

    file.other.pop();
    file.meta.title = "neuer Titel".into();
    file.pages
        .get_mut("p1")
        .unwrap()
        .extra
        .insert("future".into(), 8.into());
    save_archive(&file, &path).unwrap();
    assert_eq!(read_archive(&path).unwrap(), file);

    // A changed attachment with the same length must use its new contents.
    file.set_entry("sources/pdf1.pdf", vec![24; 256 * 1024]);
    save_archive(&file, &path).unwrap();
    assert_eq!(read_archive(&path).unwrap(), file);
}
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, b) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}
#[test]
fn directory_roundtrip_preserves_every_unknown_byte() {
    let d = Dir::new();
    let out = Dir::new();
    let stage = Dir::new();
    d.put("doc.json", META);
    d.put(
        "pages/p1.json",
        br#"{"elements":[{"t":"future","id":"a","data":7}],"future":true}"#,
    );
    d.put("sources/pdf1.pdf", b"%PDF-unchanged");
    d.put("images/x.png", b"image");
    d.put("future/a.bin", &[0, 255, 1]);
    d.put("study.json", br#"{"v":1,"pages":{},"extra":7}"#);
    d.put("endless.json", b"{future}");
    d.put("pages/p1.json.bak", b"backup");
    let dest = out.0.join("heft.kritzel");
    pack_directory(&d.0, &dest, &[]).unwrap();
    let meta = extract_archive(&dest, &stage.0).unwrap();
    assert_eq!(meta.id, "heft-1");
    for n in [
        "doc.json",
        "pages/p1.json",
        "sources/pdf1.pdf",
        "images/x.png",
        "future/a.bin",
        "study.json",
        "endless.json",
        "pages/p1.json.bak",
    ] {
        assert_eq!(
            std::fs::read(d.0.join(n)).unwrap(),
            std::fs::read(stage.0.join(n)).unwrap(),
            "{n}"
        );
    }
}
#[test]
fn excludes_only_requested_sources_and_transient_files() {
    let d = Dir::new();
    let out = Dir::new();
    let stage = Dir::new();
    d.put("doc.json", META);
    for n in [
        "sources/pdf1.pdf",
        "sources/pdf2.pdf",
        "page.tmp",
        "page.defekt-1",
        "page.geloescht",
        "other/keep",
    ] {
        d.put(n, b"x");
    }
    let dest = out.0.join("h.kritzel");
    pack_directory(&d.0, &dest, &["pdf1".to_string()]).unwrap();
    extract_archive(&dest, &stage.0).unwrap();
    for n in [
        "sources/pdf1.pdf",
        "page.tmp",
        "page.defekt-1",
        "page.geloescht",
    ] {
        assert!(!stage.0.join(n).exists(), "{n}");
    }
    assert!(stage.0.join("sources/pdf2.pdf").exists());
    assert!(stage.0.join("other/keep").exists());
}
#[test]
fn backup_meta_is_recovered_without_losing_raw_fields() {
    let d = Dir::new();
    let stage = Dir::new();
    d.put(
        "bad.kritzel",
        &zip(&[("doc.json", b"broken"), ("doc.json.bak", META)]),
    );
    assert_eq!(
        extract_archive(&d.0.join("bad.kritzel"), &stage.0)
            .unwrap()
            .id,
        "heft-1"
    );
    assert_eq!(std::fs::read(stage.0.join("doc.json")).unwrap(), META);
}
#[test]
fn invalid_archive_never_replaces_an_existing_output() {
    let d = Dir::new();
    let out = Dir::new();
    d.put("doc.json", b"broken");
    out.put("keep.kritzel", b"previous");
    assert!(pack_directory(&d.0, &out.0.join("keep.kritzel"), &[]).is_err());
    assert_eq!(
        std::fs::read(out.0.join("keep.kritzel")).unwrap(),
        b"previous"
    );
    assert_eq!(std::fs::read_dir(&out.0).unwrap().count(), 1);
}
#[test]
fn rejects_unsafe_names_before_extracting_anything() {
    for n in [
        "../escape",
        "/absolute",
        "x/../../escape",
        "x\\..\\escape",
        "C:/escape",
        "./doc.json",
    ] {
        let d = Dir::new();
        let stage = Dir::new();
        d.put("h.kritzel", &zip(&[("doc.json", META), (n, b"x")]));
        assert!(
            extract_archive(&d.0.join("h.kritzel"), &stage.0).is_err(),
            "{n}"
        );
        assert_eq!(std::fs::read_dir(&stage.0).unwrap().count(), 0, "{n}");
    }
}
#[test]
fn validates_ids_used_as_local_paths() {
    for id in ["", "..", "../outside", "a/b", "a\\b", "C:", ".hidden"] {
        assert!(validate_document_id(id).is_err(), "{id}");
    }
    assert!(validate_document_id("heft_01-abc").is_ok());
    let d = Dir::new();
    let stage = Dir::new();
    d.put(
        "h.kritzel",
        &zip(&[(
            "doc.json",
            br#"{"id":"ok","sources":["../escape"],"pages":[]}"#,
        )]),
    );
    assert!(extract_archive(&d.0.join("h.kritzel"), &stage.0).is_err());
}
#[test]
fn nonempty_staging_keeps_existing_files() {
    let d = Dir::new();
    let stage = Dir::new();
    stage.put("important", b"keep");
    d.put("h.kritzel", &zip(&[("doc.json", META)]));
    assert!(extract_archive(&d.0.join("h.kritzel"), &stage.0).is_err());
    assert_eq!(std::fs::read(stage.0.join("important")).unwrap(), b"keep");
}
#[cfg(unix)]
#[test]
fn packing_does_not_follow_symlinks() {
    let d = Dir::new();
    let outside = Dir::new();
    let out = Dir::new();
    d.put("doc.json", META);
    outside.put("private", b"secret");
    std::os::unix::fs::symlink(&outside.0, d.0.join("linked")).unwrap();
    assert!(pack_directory(&d.0, &out.0.join("h.kritzel"), &[]).is_err());
    assert!(!out.0.join("h.kritzel").exists());
}
