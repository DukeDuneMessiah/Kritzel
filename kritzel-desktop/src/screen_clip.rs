//! Screen clip from other programs (user request 2026-11-19, like OneNote's "Bildschirmausschnitt"): drag a frame
//! with the pen over any window, the cut-out lands as an image in the open notebook.
//!
//! - In Kritzel: Einfügen › Bildschirmausschnitt (insert › screen clip), the pen button action "SCREEN_CLIP" or the
//!   canvas menu. Kritzel minimizes itself first, so the program behind it can be clipped.
//! - From another program: `kritzel-desktop --bildschirmausschnitt` (or `--screen-clip`). A running Kritzel receives
//!   the request over a local socket (`$XDG_RUNTIME_DIR/kritzel.sock`), otherwise Kritzel starts and clips right
//!   away. Bound to a key or the pen button in the desktop settings (KDE: System Settings › Shortcuts or Drawing
//!   Tablet › pen button › key combination), this works with the pen from any app.
//!
//! The frame itself is drawn by the desktop's screenshot tool, because under Wayland no program may read the screen
//! of others: Spectacle (KDE), GNOME Screenshot, grim + slurp (wlroots), maim (X11), `screencapture` (macOS). On
//! Windows the Snipping Tool (`ms-screenclip:`) puts the clip on the clipboard; Strg+V inserts it.
//! Everything runs in a thread; the UI thread only polls a channel (no waiting in the frame).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// Request from outside (socket or command line), taken by the app in the next frame.
static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Command-line arguments that ask for a screen clip.
pub const ARGS: [&str; 2] = ["--bildschirmausschnitt", "--screen-clip"];

/// Delay after minimizing Kritzel, so that the window is really gone before the tool freezes the screen.
const HIDE_DELAY_MS: u64 = 450;

/// Result of a clip job.
pub enum Outcome {
    /// PNG of the chosen region.
    Image(Vec<u8>),
    /// The system tool puts the clip on the clipboard (Windows); the user pastes it with Strg+V.
    OnClipboard,
}

/// A running clip: Kritzel was hidden for it (`hidden`) and comes back when it ends.
pub struct Job {
    rx: mpsc::Receiver<Result<Outcome, String>>,
    pub hidden: bool,
}

#[derive(Default)]
pub struct ScreenClip {
    job: Option<Job>,
}

/// How the region is chosen: program and arguments; `{out}` is replaced by the output file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub program: String,
    pub args: Vec<String>,
}

impl Tool {
    fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|a| (*a).into()).collect(),
        }
    }

    /// Run the tool and read the PNG it wrote. A tool that ends without a file was cancelled (Esc).
    pub fn capture(&self, out: &Path) -> Result<Vec<u8>, String> {
        let _ = std::fs::remove_file(out);
        let out_text = out.to_string_lossy();
        let args: Vec<String> = self
            .args
            .iter()
            .map(|a| a.replace("{out}", &out_text))
            .collect();
        let status = std::process::Command::new(&self.program)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("{} lässt sich nicht starten: {e}", self.program))?;
        let bytes = std::fs::read(out).unwrap_or_default();
        let _ = std::fs::remove_file(out);
        if bytes.is_empty() {
            return Err(if status.success() {
                "Ausschnitt abgebrochen.".into()
            } else {
                format!(
                    "Ausschnitt abgebrochen ({} endete mit {status}).",
                    self.program
                )
            });
        }
        image::guess_format(&bytes)
            .map_err(|_| "Das Werkzeug hat kein Bild geliefert.".to_string())?;
        Ok(bytes)
    }
}

/// Is `name` an executable in `PATH`?
fn in_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            let file = dir.join(name);
            file.is_file()
        })
    })
}

/// The desktop's screenshot tool in region mode. `KRITZEL_SCREENSHOT_CMD` (a shell command with `{out}`) overrides
/// the choice, e.g. for other tools or tests.
pub fn system_tool() -> Result<Tool, String> {
    if let Ok(command) = std::env::var("KRITZEL_SCREENSHOT_CMD")
        && !command.trim().is_empty()
    {
        return Ok(Tool::new("sh", &["-c", &command]));
    }
    if cfg!(target_os = "macos") {
        return Ok(Tool::new("screencapture", &["-i", "-x", "{out}"]));
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let wayland = std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some();
    let candidates: [(bool, &str, Tool); 5] = [
        (
            desktop.contains("kde"),
            "spectacle",
            Tool::new(
                "spectacle",
                &[
                    "--region",
                    "--background",
                    "--nonotify",
                    "--output",
                    "{out}",
                ],
            ),
        ),
        (
            desktop.contains("gnome"),
            "gnome-screenshot",
            Tool::new("gnome-screenshot", &["--area", "--file={out}"]),
        ),
        (
            wayland && in_path("slurp"),
            "grim",
            Tool::new("sh", &["-c", "grim -g \"$(slurp)\" \"$0\"", "{out}"]),
        ),
        (!wayland, "maim", Tool::new("maim", &["--select", "{out}"])),
        // Any desktop: whatever is installed.
        (
            true,
            "spectacle",
            Tool::new(
                "spectacle",
                &[
                    "--region",
                    "--background",
                    "--nonotify",
                    "--output",
                    "{out}",
                ],
            ),
        ),
    ];
    candidates
        .into_iter()
        .find(|(fits, program, _)| *fits && in_path(program))
        .map(|(_, _, tool)| tool)
        .ok_or_else(|| {
            "Kein Werkzeug für Bildschirmausschnitte gefunden. Unter Linux Spectacle, GNOME Screenshot, grim und slurp oder maim installieren.".into()
        })
}

fn temp_file() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join(format!("kritzel-ausschnitt-{}.png", std::process::id()))
}

impl ScreenClip {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Start a clip. `hide`: Kritzel is in front (started from Kritzel itself) and steps aside first.
    pub fn start(&mut self, ctx: &eframe::egui::Context, hide: bool) -> Result<(), String> {
        if self.job.is_some() {
            return Err("Ein Bildschirmausschnitt läuft schon.".into());
        }
        let (tx, rx) = mpsc::channel();
        if cfg!(windows) {
            // Snipping Tool: the result goes to the clipboard.
            std::process::Command::new("explorer.exe")
                .arg("ms-screenclip:")
                .spawn()
                .map_err(|e| format!("Das Ausschneide-Tool lässt sich nicht starten: {e}"))?;
            let _ = tx.send(Ok(Outcome::OnClipboard));
            self.job = Some(Job { rx, hidden: false });
            return Ok(());
        }
        let tool = system_tool()?;
        let hidden = hide && !cfg!(target_os = "android");
        if hidden {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Minimized(true));
        }
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("kritzel-ausschnitt".into())
            .spawn(move || {
                if hidden {
                    std::thread::sleep(std::time::Duration::from_millis(HIDE_DELAY_MS));
                }
                let result = tool.capture(&temp_file()).map(Outcome::Image);
                let _ = tx.send(result);
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        self.job = Some(Job { rx, hidden });
        Ok(())
    }

    /// Finished clip (once), together with whether Kritzel was hidden for it.
    pub fn poll(&mut self) -> Option<(Result<Outcome, String>, bool)> {
        let job = self.job.as_ref()?;
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("Ausschnitt abgebrochen.".into()),
        };
        let hidden = job.hidden;
        self.job = None;
        Some((result, hidden))
    }
}

/// Request from outside since the last frame?
pub fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

/// Mark a request (command-line argument at startup).
pub fn request() {
    REQUESTED.store(true, Ordering::Release);
}

/// Socket over which a second start passes the request to the running Kritzel.
#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir).join("kritzel.sock"),
        // SAFETY: getuid has no preconditions.
        None => std::env::temp_dir().join(format!("kritzel-{}.sock", unsafe { libc_getuid() })),
    }
}

#[cfg(unix)]
unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

/// Pass the request to a running Kritzel. `true` if one took it (then this process ends).
#[cfg(unix)]
pub fn forward(path: &Path) -> bool {
    use std::io::Write;
    std::os::unix::net::UnixStream::connect(path)
        .and_then(|mut stream| stream.write_all(b"screen-clip\n"))
        .is_ok()
}

/// Listen for requests of later starts (thread, blocking accept; no work in the frame).
#[cfg(unix)]
pub fn listen(path: PathBuf, ctx: eframe::egui::Context) {
    use std::io::Read;
    use std::os::unix::net::{UnixListener, UnixStream};
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(_) if UnixStream::connect(&path).is_ok() => return, // another Kritzel listens
        Err(_) => {
            // Left over from a crashed run.
            let _ = std::fs::remove_file(&path);
            match UnixListener::bind(&path) {
                Ok(listener) => listener,
                Err(_) => return,
            }
        }
    };
    let _ = std::thread::Builder::new()
        .name("kritzel-ausschnitt-anfrage".into())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut text = String::new();
                let _ = (&mut stream).take(64).read_to_string(&mut text);
                if text.trim() == "screen-clip" {
                    request();
                    ctx.request_repaint();
                }
            }
        });
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(30, 20, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_tool_that_writes_the_file_delivers_the_png_and_cancelling_is_reported() {
        let dir = std::env::temp_dir().join(format!("kritzel-clip-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("quelle.png");
        std::fs::write(&source, png()).unwrap();
        let out = dir.join("aus.png");
        let copy = Tool::new("cp", &[source.to_str().unwrap(), "{out}"]);
        let bytes = copy.capture(&out).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 30);
        assert!(!out.exists(), "temporary file is removed");
        let cancel = Tool::new("true", &[]);
        assert_eq!(cancel.capture(&out).unwrap_err(), "Ausschnitt abgebrochen.");
        let missing = Tool::new("kritzel-gibt-es-nicht", &[]);
        assert!(
            missing
                .capture(&out)
                .unwrap_err()
                .contains("lässt sich nicht starten")
        );
        std::fs::write(&source, b"kein bild").unwrap();
        assert!(copy.capture(&out).unwrap_err().contains("kein Bild"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_start_hands_the_request_to_the_running_kritzel() {
        let path = std::env::temp_dir().join(format!("kritzel-test-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(!forward(&path), "nobody listens yet");
        let ctx = eframe::egui::Context::default();
        listen(path.clone(), ctx.clone());
        // A second listener does not steal the socket.
        listen(path.clone(), ctx);
        take_request();
        assert!(forward(&path));
        let start = std::time::Instant::now();
        while !take_request() {
            assert!(start.elapsed().as_secs() < 5, "request did not arrive");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = std::fs::remove_file(&path);
    }

    /// Manual check on the device with the real tool (Spectacle under KDE): select a region, the PNG is checked.
    /// `cargo test -p kritzel-desktop --lib screen_clip_real_tool -- --ignored --nocapture`
    #[test]
    #[ignore = "opens the screenshot tool of the desktop"]
    fn screen_clip_real_tool() {
        let tool = system_tool().unwrap();
        eprintln!("Werkzeug: {tool:?}");
        let bytes = tool.capture(&temp_file()).unwrap();
        let image = image::load_from_memory(&bytes).unwrap();
        eprintln!("Ausschnitt {} × {}", image.width(), image.height());
    }
}
