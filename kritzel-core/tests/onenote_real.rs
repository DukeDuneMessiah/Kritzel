//! Convert real OneNote sections (only when started explicitly; the files are not in the repo):
//!
//! ```bash
//! KRITZEL_ONENOTE_DIR="C:/Users/<user>/OneNote/Notebook" cargo test -p kritzel-core --release --features onenote,pdf \
//!   --test onenote_real -- --ignored --nocapture
//! ```
//! Result: `target/onenote-lab/out/*.kritzel` and one line per section with content and duration.
#![cfg(feature = "onenote")]
use kritzel_core::onenote::{self, BuildOptions, Drawn};
use std::path::{Path, PathBuf};

fn sections(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_dir() && name != onenote::RECYCLE_BIN {
            sections(&path, out);
        } else if onenote::is_section_file(&name) {
            out.push(path);
        }
    }
}

#[test]
#[ignore]
fn echte_abschnitte_umwandeln() {
    let Ok(dir) = std::env::var("KRITZEL_ONENOTE_DIR") else {
        eprintln!("KRITZEL_ONENOTE_DIR nicht gesetzt");
        return;
    };
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/onenote-lab/out");
    std::fs::create_dir_all(&target).unwrap();
    let mut found = vec![];
    sections(Path::new(&dir), &mut found);
    let draw = |r: kritzel_core::linked_table::Rendered| -> Result<Drawn, String> {
        Ok((b"\x89PNG\r\n\x1a\n".to_vec(), (1, 1), (r.width, r.height)))
    };
    let mut total = onenote::Stats::default();
    for (n, path) in found.iter().enumerate() {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let started = std::time::Instant::now();
        let bytes = std::fs::read(path).unwrap();
        let section = onenote::read::read_section(&bytes, &name).unwrap();
        let read = started.elapsed();
        for (i, page) in section.pages.iter().enumerate() {
            let title = onenote::notebook_title(&section.name, page, i, section.pages.len());
            let built = onenote::build_page(
                page,
                0,
                &BuildOptions {
                    id: format!("one{n}x{i}"),
                    title: title.clone(),
                    folder: String::new(),
                    draw: &draw,
                    sharp_pdf: cfg!(feature = "pdf"),
                    progress: &|_, _| {},
                },
            )
            .unwrap();
            let file = target.join(format!(
                "{}-{}.kritzel",
                path.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy(),
                name
            ));
            let data = built.file.write().unwrap();
            std::fs::write(&file, &data).unwrap();
            println!(
                "{:<40} lesen {:>6.0?} gesamt {:>7.1?} {:>5.1} MB  {}",
                format!("{}/{title}", name),
                read,
                started.elapsed(),
                data.len() as f64 / 1e6,
                built.stats.summary()
            );
            total.add(&built.stats);
        }
        if !section.warnings.is_empty() {
            println!("    {} Hinweise des Lesers", section.warnings.len());
        }
    }
    println!("Gesamt: {}", total.summary());
}
