//! Git repository as a storage location (host part, user wish 2026-12-12): when the folder of the notebooks lies in a
//! Git working tree, Kritzel commits what changed, pulls, merges and pushes, with the `git` program of the system.
//! Credentials come only from Git itself (credential helper, SSH agent); Kritzel never asks for them and Git is told
//! not to prompt (`GIT_TERMINAL_PROMPT=0`, SSH in batch mode), so a missing login fails instead of hanging.
//!
//! Rules in the core (`kritzel_core::git_store`): status parsing, commit message, and how a conflicted file is
//! settled (notebooks merged element by element, otherwise a conflict copy). Everything runs in its own thread and
//! only while no notebook or note is open (the app waits until it is closed), so the open file is never touched.
//! Desktop only: Android has no `git` program (`docs/PLATFORM_DIFFERENCES.md`).

use kritzel_core::git_store::{self as rules, GitState, Report};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

/// Repository root above `dir` (the folder that holds `.git`), found without running Git. Like Git itself it passes
/// over a `.git` that is no repository: with an empty `.git` folder in the home directory every notebook closed with
/// Git's error message (user report 2026-12-23).
pub fn repo_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|a| {
            let git = a.join(".git");
            // A file points to the repository of a worktree or submodule.
            git.is_file() || git.join("HEAD").exists()
        })
        .map(Path::to_path_buf)
}

fn git(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up for every Git call.
        command.creation_flags(0x0800_0000);
    }
    command
}

/// Runs Git and returns its output; the error is Git's own message.
fn run_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = git(root).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "Git ist auf diesem Gerät nicht installiert.".to_string()
        } else {
            e.to_string()
        }
    })?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let first = message.lines().last().unwrap_or("").to_string();
        Err(if first.is_empty() {
            format!("git {} fehlgeschlagen", args.first().unwrap_or(&""))
        } else {
            first
        })
    }
}

fn run(root: &Path, args: &[&str]) -> Result<String, String> {
    run_bytes(root, args).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// `dir` relative to `root`, with `/` (empty: the root itself).
fn relative(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root)
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default()
}

fn pathspec(rel: &str) -> &str {
    if rel.is_empty() { "." } else { rel }
}

/// Files that never go into a commit: half-written saves and editor leftovers.
fn temporary(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.ends_with(".tmp") || name.ends_with('~') || name.starts_with(".~lock")
}

fn stamp() -> String {
    crate::onedrive_host::local_label(crate::library::now_ms()).replace(':', ".")
}

/// Commit and (if there is an upstream) pull, merge and push the files below `dir`.
pub fn sync(dir: &Path) -> Result<Report, String> {
    let root = repo_root(dir).ok_or("Der Ordner liegt in keinem Git-Repository.")?;
    // UI tests can open examples from this checkout. Never let their automatic
    // notebook sync commit, merge or push the source repository itself.
    #[cfg(test)]
    if root.canonicalize().ok()
        == Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|path| path.canonicalize().ok())
    {
        return Err("Tests must not synchronize the source repository.".into());
    }
    if root.join(".git").join("MERGE_HEAD").exists() {
        return Err(
            "Im Repository ist ein Zusammenführen offen. Bitte zuerst in Git abschließen.".into(),
        );
    }
    let rel = relative(&root, dir);
    let spec = pathspec(&rel);
    let mut report = Report::default();
    // 1. Commit what changed here.
    let status = run(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            spec,
        ],
    )?;
    let changed: Vec<String> = rules::parse_status(&status)
        .into_iter()
        .filter(|(p, s)| *s == GitState::Changed && !temporary(p))
        .map(|(p, _)| p)
        .collect();
    if !changed.is_empty() {
        for chunk in changed.chunks(100) {
            let mut args = vec!["add", "-A", "--"];
            args.extend(chunk.iter().map(String::as_str));
            run(&root, &args)?;
        }
        commit(&root, &rules::commit_message(&changed))?;
        report.committed = changed.len();
    }
    // 2. Pull and push when the branch has an upstream.
    let upstream = run(
        &root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .is_ok();
    if upstream {
        run(&root, &["fetch", "-q"]).map_err(|e| format!("Holen fehlgeschlagen: {e}"))?;
        let (_, behind) = ahead_behind(&root)?;
        if behind > 0 {
            let names = rules::parse_paths(&run(
                &root,
                &["diff", "--name-only", "-z", "HEAD...@{u}", "--", spec],
            )?);
            report.pulled = names.len();
            report.before = run(&root, &["rev-parse", "HEAD"])
                .ok()
                .map(|rev| rev.trim().to_string());
            report.incoming = names;
            if run(&root, &["merge", "--no-edit", "-q", "@{u}"]).is_err() {
                settle_conflicts(&root, &mut report).inspect_err(|_| {
                    let _ = run(&root, &["merge", "--abort"]);
                })?;
            }
        }
        // Only what is still there (a file the others deleted has nothing to show).
        report
            .incoming
            .retain(|rel| !temporary(rel) && root.join(rel).is_file());
        let (ahead, _) = ahead_behind(&root)?;
        if ahead > 0 {
            run(&root, &["push", "-q"]).map_err(|e| format!("Hochladen fehlgeschlagen: {e}"))?;
            report.pushed = true;
        }
    } else if has_origin(&root) && run(&root, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok() {
        // A remote without upstream (set up in Kritzel or by hand): the first push links the branch to it, so
        // nobody has to run `git push -u` in a terminal.
        run(&root, &["push", "-q", "-u", "origin", "HEAD"]).map_err(|e| {
            format!("Hochladen fehlgeschlagen: {e}. Hat das Repository dort schon Inhalt, es mit „Klonen …“ holen.")
        })?;
        report.pushed = true;
    } else {
        report.local_only = true;
    }
    // 3. State of every file for the cards.
    let tracked = rules::parse_paths(&run(&root, &["ls-files", "-z", "--", spec])?);
    let changes = rules::parse_status(&run(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            spec,
        ],
    )?);
    let unpushed = if upstream {
        rules::parse_paths(&run(
            &root,
            &["diff", "--name-only", "-z", "@{u}..HEAD", "--", spec],
        )?)
    } else {
        Vec::new()
    };
    report.states = rules::file_states(&rel, &tracked, &changes, &unpushed);
    Ok(report)
}

fn has_origin(root: &Path) -> bool {
    run(root, &["remote"]).is_ok_and(|names| names.lines().any(|name| name.trim() == "origin"))
}

/// Makes `dir` (the folder of the notebooks) a Git repository on branch `main`, with `remote` as `origin` if given.
/// The next sync commits the notebooks and, with a remote, pushes them there. Returns the repository folder.
pub fn init(dir: &Path, remote: Option<&str>) -> Result<PathBuf, String> {
    if let Some(root) = repo_root(dir) {
        return Err(format!(
            "Der Ordner liegt schon im Git-Repository {}.",
            root.display()
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    run(dir, &["init", "-q"])?;
    // `git init -b` needs Git 2.28; this works with older versions too.
    let _ = run(dir, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    if let Some(url) = remote.map(str::trim).filter(|url| !url.is_empty()) {
        run(dir, &["remote", "add", "origin", url])?;
    }
    Ok(dir.to_path_buf())
}

fn ahead_behind(root: &Path) -> Result<(usize, usize), String> {
    let counts = run(
        root,
        &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
    )?;
    rules::parse_ahead_behind(&counts)
        .ok_or_else(|| format!("Unerwartete Antwort von Git: {counts}"))
}

/// Commit with the user's Git identity; without one, as "Kritzel" (a local address, never a real one).
fn commit(root: &Path, message: &str) -> Result<(), String> {
    let identity = run(root, &["config", "user.email"]).is_ok_and(|e| !e.trim().is_empty());
    let mut args = Vec::new();
    if !identity {
        args.extend([
            "-c",
            "user.name=Kritzel",
            "-c",
            "user.email=kritzel@localhost",
        ]);
    }
    args.extend(["commit", "-q", "--no-verify", "-m", message]);
    run(root, &args).map(|_| ())
}

/// Settles every conflicted file of a failed merge (rules in `git_store::resolve`) and finishes the merge.
fn settle_conflicts(root: &Path, report: &mut Report) -> Result<(), String> {
    let conflicted = rules::parse_paths(&run(
        root,
        &["diff", "--name-only", "--diff-filter=U", "-z"],
    )?);
    if conflicted.is_empty() {
        return Err("Zusammenführen fehlgeschlagen.".into());
    }
    let (now, stamp) = (crate::library::now_ms(), stamp());
    for path in &conflicted {
        let stage = |n: u8| run_bytes(root, &["show", &format!(":{n}:{path}")]).ok();
        let resolution = rules::resolve(
            path,
            stage(1).as_deref(),
            stage(2).as_deref(),
            stage(3).as_deref(),
            now,
            &stamp,
        );
        let target = root.join(path);
        match &resolution.keep {
            Some(bytes) => write_file(&target, bytes)?,
            None => {
                let _ = std::fs::remove_file(&target);
            }
        }
        run(root, &["add", "-A", "--", path])?;
        if let Some((name, bytes)) = &resolution.copy {
            let mut copy = target.with_file_name(name);
            let mut n = 2;
            while copy.exists() {
                copy = target.with_file_name(rules::conflict_name(
                    &target.file_name().unwrap_or_default().to_string_lossy(),
                    &format!("{stamp} {n}"),
                ));
                n += 1;
            }
            write_file(&copy, bytes)?;
            run(root, &["add", "--", &relative(root, &copy)])?;
            report
                .conflicts
                .push(path.rsplit('/').next().unwrap_or(path).to_string());
        } else if resolution.merged {
            report
                .merged
                .push(path.rsplit('/').next().unwrap_or(path).to_string());
        }
    }
    commit(root, "Kritzel: zusammengeführt")
}

fn write_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = target.with_extension("kritzel-git.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, target).map_err(|e| e.to_string())
}

/// Versions of `file` in the history, newest first (at most 60, followed across renames).
pub fn history(file: &Path) -> Result<Vec<rules::Version>, String> {
    let root = repo_root(file).ok_or("Die Datei liegt in keinem Git-Repository.")?;
    let rel = relative(&root, file);
    let format = format!("--format={}", rules::LOG_FORMAT);
    let log = run(&root, &["log", "-n", "60", "--follow", &format, "--", &rel])?;
    Ok(rules::parse_log(&log))
}

/// Content of `file` in commit `rev`.
pub fn version_bytes(file: &Path, rev: &str) -> Result<Vec<u8>, String> {
    let root = repo_root(file).ok_or("Die Datei liegt in keinem Git-Repository.")?;
    let rel = relative(&root, file);
    // With `--follow` an older version may have had another path: ask Git for the path in that commit.
    let names = run(
        &root,
        &[
            "log",
            "-n",
            "1",
            "--follow",
            "--name-only",
            "--format=",
            &format!("{rev}^!"),
            "--",
            &rel,
        ],
    )
    .ok()
    .and_then(|out| {
        out.lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_string)
    })
    .unwrap_or_else(|| rel.clone());
    run_bytes(&root, &["show", &format!("{rev}:{names}")])
}

/// Puts the version `rev` of `file` beside it as a copy and returns the copy. A notebook copy is marked like a
/// conflict copy, so the library offers to keep it in place of the current one or to drop it.
pub fn restore_copy(file: &Path, version: &rules::Version) -> Result<PathBuf, String> {
    let bytes = version_bytes(file, &version.rev)?;
    let label = crate::onedrive_host::local_label(version.time).replace(':', ".");
    let name = file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let content = if name.ends_with(".kritzel") {
        let id = kritzel_core::storage::read_archive_meta(file)
            .map(|m| m.id)
            .unwrap_or_default();
        rules::mark_version(&bytes, &id, crate::library::now_ms(), &label)?
    } else {
        bytes
    };
    let named = |extra: &str| {
        let stem_ext = name.rsplit_once('.');
        match stem_ext {
            Some((stem, ext)) if !stem.is_empty() => {
                format!("{stem} (Fassung {label}{extra}).{ext}")
            }
            _ => format!("{name} (Fassung {label}{extra})"),
        }
    };
    let mut copy = file.with_file_name(named(""));
    let mut n = 2;
    while copy.exists() {
        copy = file.with_file_name(named(&format!(" {n}")));
        n += 1;
    }
    write_file(&copy, &content)?;
    Ok(copy)
}

/// Clones `url` into a new folder below `parent`; returns the folder.
pub fn clone(url: &str, parent: &Path) -> Result<PathBuf, String> {
    let name = url
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("")
        .trim_end_matches(".git")
        .to_string();
    if name.is_empty() || name.starts_with('.') {
        return Err("Die Adresse nennt kein Repository.".into());
    }
    let target = parent.join(&name);
    if target.exists() {
        return Err(format!("„{name}“ gibt es in diesem Ordner schon."));
    }
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    run(parent, &["clone", "-q", "--", url, &name])?;
    Ok(target)
}

struct Job {
    rx: mpsc::Receiver<Result<Report, String>>,
    dir: PathBuf,
}

/// At most one Git sync runs at a time.
#[derive(Default)]
pub struct GitSync {
    job: Option<Job>,
}

impl GitSync {
    /// Starts the sync of `dir` in the background; `false` if one is running.
    pub fn start(&mut self, ctx: &eframe::egui::Context, dir: PathBuf) -> bool {
        if self.job.is_some() {
            return false;
        }
        let (tx, rx) = mpsc::channel();
        let (ctx, target) = (ctx.clone(), dir.clone());
        std::thread::spawn(move || {
            let _ = tx.send(sync(&target));
            ctx.request_repaint();
        });
        self.job = Some(Job { rx, dir });
        true
    }

    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Finished sync: (folder, result).
    pub fn poll(&mut self) -> Option<(PathBuf, Result<Report, String>)> {
        let job = self.job.as_ref()?;
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("Git-Abgleich unerwartet beendet".into()),
        };
        let job = self.job.take()?;
        Some((job.dir, result))
    }
}

/// Files from others of a report as absolute paths, for the library's "Neu von anderen".
pub fn absolute_incoming(dir: &Path, report: &Report) -> Vec<PathBuf> {
    let Some(root) = repo_root(dir) else {
        return Vec::new();
    };
    report
        .incoming
        .iter()
        .map(|rel| {
            let mut path = root.clone();
            path.extend(rel.split('/'));
            path
        })
        .collect()
}

/// File states of a report as absolute paths, for the cards of the library.
pub fn absolute_states(dir: &Path, report: &Report) -> HashMap<PathBuf, GitState> {
    let Some(root) = repo_root(dir) else {
        return HashMap::new();
    };
    report
        .states
        .iter()
        .map(|(rel, state)| {
            let mut path = root.clone();
            path.extend(rel.split('/'));
            (path, *state)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_examples_cannot_synchronize_the_source_checkout() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele");
        assert_eq!(
            sync(&examples).unwrap_err(),
            "Tests must not synchronize the source repository."
        );
    }

    #[test]
    fn an_empty_git_folder_above_the_library_is_no_repository() {
        let root = std::env::temp_dir().join(format!("kritzel-empty-git-{}", std::process::id()));
        let library = root.join("home/Kritzel");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(root.join("home/.git")).unwrap();
        assert_ne!(repo_root(&library), Some(root.join("home")));
        std::fs::write(root.join("home/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(repo_root(&library), Some(root.join("home")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn git_ok(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn notebook(id: &str, strokes: &[&str]) -> Vec<u8> {
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": id, "title": "Physik", "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = kritzel_core::KritzelFile::new(meta);
        file.pages.entry("p".into()).or_default().elements = strokes
            .iter()
            .map(|s| {
                serde_json::from_value(serde_json::json!({
                    "t":"s","id":s,"pen":"BALLPOINT","c":-16777216,"w":2,"p":[0.0,0.0,0.5,10.0,10.0,0.5]
                }))
                .unwrap()
            })
            .collect();
        file.write().unwrap()
    }

    /// "Git einrichten" in Kritzel: a plain folder becomes a repository; with a remote the first sync uploads to it.
    #[test]
    fn a_folder_set_up_for_git_pushes_to_its_remote_on_the_first_sync() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp =
            std::env::temp_dir().join(format!("kritzel-git-init-{}", crate::library::now_ms()));
        let (bare, dir) = (tmp.join("bare.git"), tmp.join("Physik").join("00_Kritzel"));
        std::fs::create_dir_all(&tmp).unwrap();
        git_ok(&tmp, &["init", "-q", "--bare", "-b", "main", "bare.git"]);
        assert_eq!(init(&dir, Some(bare.to_str().unwrap())).unwrap(), dir);
        assert_eq!(repo_root(&dir).as_deref(), Some(dir.as_path()));
        assert!(init(&dir, None).is_err(), "a second set-up is refused");
        git_ok(&dir, &["config", "user.name", "Test"]);
        git_ok(&dir, &["config", "user.email", "test@localhost"]);
        std::fs::write(dir.join("n.kritzel"), notebook("n1", &["s1"])).unwrap();
        let report = sync(&dir).unwrap();
        assert!(report.committed == 1 && report.pushed, "{report:?}");
        let log = Command::new("git")
            .arg("-C")
            .arg(&bare)
            .args(["log", "--oneline", "main"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&log.stdout).lines().count(), 1);
        // Later syncs use the upstream that the first push set.
        std::fs::write(dir.join("n.kritzel"), notebook("n1", &["s1", "s2"])).unwrap();
        assert!(sync(&dir).unwrap().pushed);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Two devices (clones of one bare repository) change the same notebook: the second sync merges both
    /// strokes element by element, pushes, and the first device gets the merged notebook back.
    #[test]
    fn two_devices_sync_one_notebook_through_git() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("kritzel-git-{}", crate::library::now_ms()));
        let (bare, a, b) = (tmp.join("bare.git"), tmp.join("a"), tmp.join("b"));
        std::fs::create_dir_all(&tmp).unwrap();
        git_ok(&tmp, &["init", "-q", "--bare", "-b", "main", "bare.git"]);
        git_ok(&tmp, &["clone", "-q", bare.to_str().unwrap(), "a"]);
        git_ok(&a, &["config", "user.name", "Test"]);
        git_ok(&a, &["config", "user.email", "test@localhost"]);
        // Device A starts the notebook and syncs (first push sets the upstream by hand, like a user would).
        let dir_a = a.join("Physik");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::write(dir_a.join("n.kritzel"), notebook("n1", &["s1"])).unwrap();
        // The first sync pushes and links the branch to the remote by itself (no `git push -u` by hand).
        let report = sync(&dir_a).unwrap();
        assert_eq!(report.committed, 1);
        assert!(report.pushed && !report.local_only);
        git_ok(&tmp, &["clone", "-q", bare.to_str().unwrap(), "b"]);
        git_ok(&b, &["config", "user.name", "Test"]);
        git_ok(&b, &["config", "user.email", "test@localhost"]);
        let dir_b = b.join("Physik");
        // Both write a stroke of their own.
        std::fs::write(dir_a.join("n.kritzel"), notebook("n1", &["s1", "from-a"])).unwrap();
        std::fs::write(dir_b.join("n.kritzel"), notebook("n1", &["s1", "from-b"])).unwrap();
        let first = sync(&dir_a).unwrap();
        assert!(first.pushed && first.committed == 1);
        let second = sync(&dir_b).unwrap();
        assert_eq!(second.merged, ["n.kritzel"], "{second:?}");
        assert!(second.pushed && second.conflicts.is_empty());
        let back = sync(&dir_a).unwrap();
        assert_eq!(back.pulled, 1);
        // What B wrote is "new from others" on A, measured against A's commit before the pull.
        assert_eq!(back.incoming, ["Physik/n.kritzel"]);
        let before = back.before.clone().expect("commit before the pull");
        assert_eq!(absolute_incoming(&dir_a, &back), [dir_a.join("n.kritzel")]);
        assert!(version_bytes(&dir_a.join("n.kritzel"), &before).is_ok());
        let merged =
            kritzel_core::KritzelFile::read(&std::fs::read(dir_a.join("n.kritzel")).unwrap())
                .unwrap();
        let ids: Vec<&str> = merged.pages["p"]
            .elements
            .iter()
            .filter_map(|e| e.id())
            .collect();
        assert!(
            ids.contains(&"from-a") && ids.contains(&"from-b"),
            "{ids:?}"
        );
        let states = absolute_states(&dir_a, &back);
        assert_eq!(states.get(&dir_a.join("n.kritzel")), Some(&GitState::Clean));
        // History: the first version comes back as a marked copy beside the notebook.
        let versions = history(&dir_a.join("n.kritzel")).unwrap();
        assert!(versions.len() >= 3, "{versions:?}");
        let first = versions.last().unwrap();
        let copy = restore_copy(&dir_a.join("n.kritzel"), first).unwrap();
        let old = kritzel_core::KritzelFile::read(&std::fs::read(&copy).unwrap()).unwrap();
        let ids: Vec<&str> = old.pages["p"]
            .elements
            .iter()
            .filter_map(|e| e.id())
            .collect();
        assert_eq!(ids, ["s1"]);
        assert_eq!(kritzel_core::conflict::conflict_of(&old.meta), "n1");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
