//! Temporary iOS dialog adapter for compiler bring-up, not a document picker.
//!
//! Treat requests as cancelled so no path is invented and no file is overwritten.
//! Replace this adapter with UIKit document selection before shipping the iOS app.
use std::path::PathBuf;

fn unavailable() {
    eprintln!("Kritzel: iOS document selection is not implemented; request cancelled");
}

pub fn pick_folder(_title: &str) -> Option<PathBuf> {
    unavailable();
    None
}

pub fn pick_file(
    _title: &str,
    _filter: (&str, &[&str]),
    _directory: Option<PathBuf>,
) -> Option<PathBuf> {
    unavailable();
    None
}

pub fn pick_files(
    _title: &str,
    _filter: (&str, &[&str]),
    _directory: Option<PathBuf>,
) -> Vec<PathBuf> {
    unavailable();
    Vec::new()
}

pub fn save_file(
    _title: &str,
    _name: String,
    _filter: (&str, &[&str]),
    _directory: Option<PathBuf>,
) -> Option<PathBuf> {
    unavailable();
    None
}
