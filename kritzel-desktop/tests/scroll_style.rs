//! Guard for scrolling (`docs/UI_STYLE.md`, section "Scrolling"): new UI code must not bring egui's own wheel
//! handling back. egui smooths wheel steps over several frames and has no momentum of its own, so on Windows a
//! touchpad swipe lagged behind the fingers, stood still and then hopped on with Windows' lone momentum message (user
//! reports 2026-12-14/15: PDF view, Markdown notes, the "Zuletzt geöffnet" row). Scroll areas go through
//! `crate::wheel_scroll` (`vertical`, `vertical_rows`, `horizontal`, or a `PaneScroll` with `drive`/`shown`).
//!
//! Older files still hold plain egui scroll areas (small popups and dialogs); how many each file may hold is recorded
//! in `tests/scroll_style_baseline.tsv`, and the counts may only go down.
//!
//! - A file got more of them: show the area through `crate::wheel_scroll` instead.
//! - A file got fewer: run `KRITZEL_SCROLL_BASELINE=lower cargo test -p kritzel-desktop --test scroll_style` once; it
//!   lowers the recorded counts (it never raises them) and removes files that no longer have any.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// egui scroll areas that are created ...
const AREAS: &[&str] = &[
    "ScrollArea::vertical()",
    "ScrollArea::horizontal()",
    "ScrollArea::both()",
];
/// ... and the calls that hand one over to Kritzel's wheel and touchpad scrolling.
const DRIVEN: &[&str] = &[
    "wheel_scroll::vertical(",
    "wheel_scroll::vertical_rows(",
    "wheel_scroll::horizontal(",
    ".drive(",
];
/// The helpers themselves and their tests.
const EXEMPT: &[&str] = &["src/wheel_scroll.rs"];

const BASELINE: &str = "tests/scroll_style_baseline.tsv";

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

/// Plain egui scroll areas per file under `src/` (paths with `/`, relative to the crate).
fn counts(root: &Path) -> BTreeMap<String, usize> {
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    let mut map = BTreeMap::new();
    for path in files {
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if EXEMPT.contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let areas: usize = AREAS.iter().map(|p| text.matches(p).count()).sum();
        let driven: usize = DRIVEN.iter().map(|p| text.matches(p).count()).sum();
        let plain = areas.saturating_sub(driven);
        if plain > 0 {
            map.insert(name, plain);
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
        "# plain egui scroll areas each file may still hold (tests/scroll_style.rs, docs/UI_STYLE.md); counts only go down.\n",
    );
    for (file, n) in map {
        text.push_str(&format!("{file}\t{n}\n"));
    }
    std::fs::write(path, text).unwrap();
}

#[test]
fn no_new_plain_egui_scroll_areas() {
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
    if std::env::var("KRITZEL_SCROLL_BASELINE").as_deref() == Ok("lower") {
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
        "plain egui scroll areas were added (egui's own wheel handling lags behind a touchpad and hops on Windows):\n{}\n\
         Show them through crate::wheel_scroll::vertical / vertical_rows / horizontal (or a PaneScroll with drive \
         and shown). See docs/UI_STYLE.md, section \"Scrolling\".",
        grown.join("\n")
    );
    assert!(
        shrunk.is_empty(),
        "Fewer plain egui scroll areas than recorded, thank you! Lower the record with\n  \
         KRITZEL_SCROLL_BASELINE=lower cargo test -p kritzel-desktop --test scroll_style\n{}",
        shrunk.join("\n")
    );
}
