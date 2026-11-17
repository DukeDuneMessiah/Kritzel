//! Windowless v1 archive comparison. Example: cargo run --release -p kritzel-core
//! --example archive_perf -- notebook.kritzel [more.kritzel]

use kritzel_core::KritzelFile;
use std::{hint::black_box, time::Instant};

fn median_ms(mut run: impl FnMut()) -> f64 {
    run();
    let mut elapsed = [0.; 9];
    for time in &mut elapsed {
        let start = Instant::now();
        run();
        *time = start.elapsed().as_secs_f64() * 1000.;
    }
    elapsed.sort_by(f64::total_cmp);
    elapsed[4]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!(
        "kritzel-archive-perf-{}.kritzel",
        std::process::id()
    ));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let scratch = Scratch(path);
    for path in std::env::args_os().skip(1) {
        let bytes = std::fs::read(&path)?;
        let file = KritzelFile::read(&bytes)?;
        let encoded = file.write()?;
        assert_eq!(KritzelFile::read(&encoded)?, file);
        let read = median_ms(|| {
            black_box(KritzelFile::read(black_box(&bytes)).unwrap());
        });
        let write = median_ms(|| {
            black_box(black_box(&file).write().unwrap());
        });
        let metadata_full = median_ms(|| {
            let data = std::fs::read(black_box(&path)).unwrap();
            black_box(kritzel_core::read_meta(&data).unwrap());
        });
        let metadata = median_ms(|| {
            black_box(kritzel_core::storage::read_archive_meta(black_box(path.as_ref())).unwrap());
        });
        let streamed = median_ms(|| {
            black_box(kritzel_core::storage::read_archive(black_box(path.as_ref())).unwrap());
        });
        let preview = median_ms(|| {
            black_box(
                kritzel_core::storage::read_archive_preview(black_box(path.as_ref())).unwrap(),
            );
        });
        let fresh = median_ms(|| {
            std::fs::write(&scratch.0, []).unwrap();
            kritzel_core::storage::save_archive(&file, &scratch.0).unwrap();
        });
        let mut edited = file.clone();
        let mut edit = 0;
        let update = median_ms(|| {
            edit += 1;
            if let Some(mut first) = edited.pages.first_entry() {
                first
                    .get_mut()
                    .extra
                    .insert("perf_revision".into(), edit.into());
            }
            kritzel_core::storage::save_archive(&edited, &scratch.0).unwrap();
        });
        assert_eq!(kritzel_core::storage::read_archive(&scratch.0)?, edited);
        println!(
            "{path:?}: {} pages, {} B in, {} B out | RAM read {read:.3} ms | RAM write {write:.3} ms | full file+meta {metadata_full:.3} ms | seek+meta {metadata:.3} ms | streamed open {streamed:.3} ms",
            file.pages.len(), bytes.len(), encoded.len()
        );
        println!("  preview {preview:.3} ms | atomic fresh save {fresh:.3} ms | update one page {update:.3} ms");
    }
    Ok(())
}

struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
