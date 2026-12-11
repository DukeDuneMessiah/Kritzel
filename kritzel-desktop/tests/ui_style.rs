//! Guard for the shared look (`docs/UI_STYLE.md`): new UI code must not bring egui's default widgets back (small,
//! very round buttons, plain text choices, combo boxes, check boxes). They still exist in older files; how many each
//! file may hold is recorded in `tests/ui_style_baseline.tsv`, and the counts may only go down.
//!
//! - A file got more of them: build the control with the shared helpers instead (`docs/UI_STYLE.md`).
//! - A file got fewer (restyled): run `KRITZEL_UI_BASELINE=lower cargo test -p kritzel-desktop --test ui_style` once;
//!   it lowers the recorded counts (it never raises them) and removes files that no longer exist.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// egui's default widgets and their typical calls. Styled `egui::Button::new(..)` with an own fill and radius is
/// allowed (the shared helpers are built from it), so it is not counted.
const PATTERNS: &[&str] = &[
    "ui.button(",
    ".small_button(",
    ".selectable_label(",
    ".selectable_value(",
    "ComboBox::",
    ".checkbox(",
    ".radio_value(",
    ".heading(",
];

const BASELINE: &str = "tests/ui_style_baseline.tsv";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Number of default-widget calls per file under `src/` (paths with `/`, relative to the crate).
fn counts(root: &Path) -> BTreeMap<String, usize> {
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    let mut map = BTreeMap::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let n: usize = PATTERNS.iter().map(|p| text.matches(p).count()).sum();
        if n > 0 {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            map.insert(name, n);
        }
    }
    map
}

fn read_baseline(path: &Path) -> BTreeMap<String, usize> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (file, n) = line.split_once('\t').expect("file<TAB>count");
            (file.to_owned(), n.trim().parse().expect("count"))
        })
        .collect()
}

fn write_baseline(path: &Path, map: &BTreeMap<String, usize>) {
    let mut text = String::from(
        "# egui default widgets each file may still hold (tests/ui_style.rs, docs/UI_STYLE.md); counts only go down.\n",
    );
    for (file, n) in map {
        text.push_str(&format!("{file}\t{n}\n"));
    }
    std::fs::write(path, text).unwrap();
}

#[test]
fn no_new_egui_default_widgets_in_the_ui() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let now = counts(root);
    let baseline_path = root.join(BASELINE);
    let baseline = read_baseline(&baseline_path);
    let mut grown = Vec::new();
    let mut shrunk = Vec::new();
    for (file, &n) in &now {
        let allowed = baseline.get(file).copied().unwrap_or(0);
        if n > allowed {
            grown.push(format!("  {file}: {n} (allowed {allowed})"));
        } else if n < allowed {
            shrunk.push(format!("  {file}: {n} (recorded {allowed})"));
        }
    }
    for (file, &allowed) in &baseline {
        if !now.contains_key(file) {
            shrunk.push(format!("  {file}: 0 (recorded {allowed})"));
        }
    }
    if std::env::var("KRITZEL_UI_BASELINE").as_deref() == Ok("lower") {
        // Lower only: a count above the record keeps the record and still fails below.
        let lowered: BTreeMap<String, usize> = baseline
            .iter()
            .filter_map(|(file, &allowed)| {
                let n = now.get(file).copied().unwrap_or(0);
                (n > 0).then(|| (file.clone(), n.min(allowed)))
            })
            .collect();
        write_baseline(&baseline_path, &lowered);
        shrunk.clear();
    }
    assert!(
        grown.is_empty(),
        "egui default widgets (ui.button, selectable_label, ComboBox, checkbox, heading, …) were added:\n{}\n\
         Use the shared controls instead: crate::widgets (chip, button, icon_button, dropdown, switch_row, \
         text_field), the editor's menu helpers (pointer::menu_row, menu_choice, menu_toggle) and material::card \
         for dialogs. See docs/UI_STYLE.md.",
        grown.join("\n")
    );
    assert!(
        shrunk.is_empty(),
        "Fewer egui default widgets than recorded, thank you! Lower the record with\n  \
         KRITZEL_UI_BASELINE=lower cargo test -p kritzel-desktop --test ui_style\n{}",
        shrunk.join("\n")
    );
}
