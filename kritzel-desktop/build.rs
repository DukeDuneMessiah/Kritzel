//! Version shown in the settings and written to the crash log (`KRITZEL_VERSION`), taken from the repository so it
//! never goes stale:
//!
//! 1. `KRITZEL_VERSION` from the environment (the release workflow passes the pushed tag, e.g. `v0.2.0`).
//! 2. Otherwise the newest annotated release tag `v*` (releases are annotated tags; the lightweight `v0.1.<run>`
//!    tags of old CI runs are skipped): exactly that version when the build is that commit, otherwise
//!    `<version> (dev <commit>)`.
//! 3. Without git: the package version from `Cargo.toml`.

use std::path::PathBuf;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn from_git() -> Option<String> {
    // Newest annotated tag `vX.Y.Z` by version, whether or not this branch contains it (`dev` is ahead of the last
    // release without merging `main` back).
    let tags = git(&[
        "for-each-ref",
        "--sort=-v:refname",
        "--format=%(refname:short) %(objecttype)",
        "refs/tags/v*",
    ])?;
    let tag = tags
        .lines()
        .filter_map(|line| line.strip_suffix(" tag"))
        .find(|name| name[1..].split('.').all(|part| part.parse::<u32>().is_ok()))?
        .to_string();
    let version = tag.trim_start_matches('v');
    let head = git(&["rev-parse", "HEAD"])?;
    let tagged = git(&["rev-parse", &format!("{tag}^{{commit}}")])?;
    if head == tagged {
        Some(version.to_string())
    } else {
        Some(format!("{version} (dev {})", &head[..7.min(head.len())]))
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=KRITZEL_VERSION");
    println!("cargo:rerun-if-env-changed=KRITZEL_WINDOWS_ICON_RES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && let Some(resource) = std::env::var_os("KRITZEL_WINDOWS_ICON_RES")
    {
        let resource = PathBuf::from(resource);
        println!("cargo:rerun-if-changed={}", resource.display());
        println!(
            "cargo:rustc-link-arg-bin=kritzel-desktop={}",
            resource.display()
        );
    }
    // Recompute after a commit, a branch switch or a new tag.
    if let Some(dir) = git(&["rev-parse", "--git-common-dir"]) {
        let dir = PathBuf::from(dir);
        for file in ["HEAD", "packed-refs", "refs/tags", "refs/heads"] {
            println!("cargo:rerun-if-changed={}", dir.join(file).display());
        }
    }
    if let Some(dir) = git(&["rev-parse", "--git-dir"]) {
        println!(
            "cargo:rerun-if-changed={}",
            PathBuf::from(dir).join("HEAD").display()
        );
    }
    let version = std::env::var("KRITZEL_VERSION")
        .ok()
        .map(|v| v.trim().trim_start_matches('v').to_string())
        .filter(|v| !v.is_empty())
        .or_else(from_git)
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    println!("cargo:rustc-env=KRITZEL_VERSION={version}");
}
