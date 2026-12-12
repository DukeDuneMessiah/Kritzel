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
//! On Linux and macOS the frame is drawn by the desktop's screenshot tool, because under Wayland no program may read
//! the screen of others: Spectacle (KDE), GNOME Screenshot, grim + slurp (wlroots), maim (X11), `screencapture`
//! (macOS).
//!
//! On Windows Kritzel does it itself (`screen_clip_windows.rs`): it takes a screenshot of all monitors (the virtual
//! desktop) with GDI, with its own windows excluded from the capture (`WDA_EXCLUDEFROMCAPTURE`, no minimizing), shows
//! it frozen in a borderless window and lets the user drag the frame. The clip goes straight into the notebook. If the
//! screenshot fails, the Snipping Tool (`ms-screenclip:`) puts the clip on the clipboard instead. Ctrl+Alt+K
//! (setting `screenClipHotkey`) starts a clip from every program, a second start with `--screen-clip` is handed to
//! the running Kritzel through a message-only window, and the pen's side buttons trigger it while another program is
//! in front (`background_button`, Raw Input with `RIDEV_INPUTSINK`).
//!
//! Either way the clip keeps its size on screen in the notebook and its background can be removed right away
//! (`kritzel_core::screen_clip`). Everything slow runs in a thread; the UI thread only polls channels (no waiting in
//! the frame), and without a clip in progress a frame costs a few atomic loads.

use kritzel_core::pen_shortcuts::SignalRouter;
use kritzel_core::settings::Settings;
#[cfg(not(windows))]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};

/// Request from outside (socket or command line), taken by the app in the next frame.
static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Side buttons pressed while another program is in front, reported by the pen reader (`background_button`).
static BUTTONS: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());
/// Set together with [`BUTTONS`], so that the frame only takes the lock when there is something to read.
static BUTTONS_PENDING: AtomicBool = AtomicBool::new(false);
/// Wakes the app for requests that arrive on other threads.
static WAKE: OnceLock<eframe::egui::Context> = OnceLock::new();

/// Side button `index` (0 = first, 1 = second) pressed or released while another program is in front. Called by the
/// pen reader thread; only the screen clip reacts to it (`SignalRouter::background_bindings`), nothing goes into the
/// notebook.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn background_button(index: usize, down: bool) {
    if let Ok(mut buttons) = BUTTONS.lock()
        && buttons.len() < 64
    {
        buttons.push((index, down));
        BUTTONS_PENDING.store(true, Ordering::Release);
    }
    if let Some(ctx) = WAKE.get() {
        ctx.request_repaint();
    }
}

/// Command-line arguments that ask for a screen clip.
pub const ARGS: [&str; 2] = ["--bildschirmausschnitt", "--screen-clip"];

/// Delay after minimizing Kritzel, so that the window is really gone before the tool freezes the screen.
#[cfg(not(windows))]
const HIDE_DELAY_MS: u64 = 450;

/// Result of a clip job.
pub enum Outcome {
    /// PNG of the chosen region; `scale` = its pixels per screen point (keeps the size on screen in the notebook).
    Image { png: Vec<u8>, scale: f32 },
    /// The system tool puts the clip on the clipboard (Windows); the user pastes it with Strg+V.
    #[allow(dead_code)]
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
    /// Windows: screenshot, frame and encoding of a clip Kritzel makes itself.
    #[cfg(windows)]
    own: Option<windows::Stage>,
    /// Windows: the hotkey state last passed to the listener thread.
    #[cfg(windows)]
    hotkey: Option<bool>,
    /// Double clicks of side buttons in the background.
    router: SignalRouter,
    clock: Option<std::time::Instant>,
}

/// How the region is chosen: program and arguments; `{out}` is replaced by the output file.
#[cfg(not(windows))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub program: String,
    pub args: Vec<String>,
}

#[cfg(not(windows))]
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
#[cfg(not(windows))]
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
#[cfg(not(windows))]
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

#[cfg(not(windows))]
fn temp_file() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join(format!("kritzel-ausschnitt-{}.png", std::process::id()))
}

impl ScreenClip {
    pub fn running(&self) -> bool {
        #[cfg(windows)]
        if self.own.is_some() {
            return true;
        }
        self.job.is_some()
    }

    /// Start a clip. `hide`: Kritzel is in front (started from Kritzel itself) and steps aside first.
    pub fn start(&mut self, ctx: &eframe::egui::Context, hide: bool) -> Result<(), String> {
        if self.running() {
            return Err("Ein Bildschirmausschnitt läuft schon.".into());
        }
        #[cfg(windows)]
        {
            self.own = Some(windows::Stage::capture(ctx, hide));
            Ok(())
        }
        #[cfg(not(windows))]
        self.start_tool(ctx, hide)
    }

    /// Snipping Tool (Windows fallback): the result goes to the clipboard.
    #[cfg(windows)]
    fn start_snipping_tool(&mut self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        std::process::Command::new("explorer.exe")
            .arg("ms-screenclip:")
            .spawn()
            .map_err(|e| format!("Das Ausschneide-Tool lässt sich nicht starten: {e}"))?;
        let _ = tx.send(Ok(Outcome::OnClipboard));
        self.job = Some(Job { rx, hidden: false });
        Ok(())
    }

    /// Linux/macOS: the desktop's screenshot tool chooses the region.
    #[cfg(not(windows))]
    fn start_tool(&mut self, ctx: &eframe::egui::Context, hide: bool) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        let tool = system_tool()?;
        // The tool's PNG is in physical pixels; Kritzel's own scale is the best guess for the screen's.
        let scale = ctx.pixels_per_point();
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
                let result = tool
                    .capture(&temp_file())
                    .map(|png| Outcome::Image { png, scale });
                let _ = tx.send(result);
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        self.job = Some(Job { rx, hidden });
        Ok(())
    }

    /// Once per frame: hotkey setting, side buttons in the background, and the clip in progress. Returns the finished
    /// clip (once), together with whether Kritzel was hidden for it. Idle, this is a few atomic loads.
    pub fn poll(
        &mut self,
        ctx: &eframe::egui::Context,
        settings: &Settings,
    ) -> Option<(Result<Outcome, String>, bool)> {
        #[cfg(windows)]
        if self.hotkey != Some(settings.screen_clip_hotkey)
            && windows::set_hotkey(settings.screen_clip_hotkey)
        {
            self.hotkey = Some(settings.screen_clip_hotkey);
        }
        if self.background_buttons(ctx, settings) {
            request();
        }
        #[cfg(windows)]
        if let Some(stage) = self.own.take() {
            match stage.advance(ctx) {
                windows::Step::Busy(stage) => self.own = Some(stage),
                windows::Step::Done(result) => return Some((result, false)),
                windows::Step::CaptureFailed(error) => {
                    // No own screenshot (e.g. a remote session): the Snipping Tool still works.
                    crate::pen_button_diag::log(format_args!("Bildschirmfoto: {error}"));
                    if let Err(error) = self.start_snipping_tool() {
                        return Some((Err(error), false));
                    }
                }
            }
        }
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

impl ScreenClip {
    /// Side buttons from the background: single press and double click like inside Kritzel, but only bindings to
    /// "Ausschnitt"/"Bildschirmausschnitt" count. Without a button and without a pending double click: one atomic load.
    /// `true` when a clip should start.
    fn background_buttons(&mut self, ctx: &eframe::egui::Context, settings: &Settings) -> bool {
        let edges = if BUTTONS_PENDING.swap(false, Ordering::AcqRel) {
            BUTTONS
                .lock()
                .map(|mut b| std::mem::take(&mut *b))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if edges.is_empty() && self.router.deadline().is_none() {
            return false;
        }
        self.router.configure_background(settings);
        let now = self
            .clock
            .get_or_insert_with(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64;
        let mut actions = Vec::new();
        for (index, down) in edges {
            let signal = ["BTN:PRIMARY", "BTN:SECONDARY"][index.min(1)];
            actions.extend(self.router.emit(signal, down, now));
        }
        actions.extend(self.router.tick(now));
        if let Some(deadline) = self.router.deadline() {
            ctx.request_repaint_after(std::time::Duration::from_millis(
                deadline.saturating_sub(now),
            ));
        }
        actions
            .iter()
            .any(|a| a.id == "SCREEN_CLIP" && a.held != Some(false))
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
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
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

/// Windows: listen for Ctrl+Alt+K and for later starts with `--screen-clip` (thread with a message-only window,
/// blocking `GetMessageW`; no work in the frame).
#[cfg(windows)]
pub fn listen(ctx: eframe::egui::Context) {
    let _ = WAKE.set(ctx);
    windows::listen();
}

/// Windows: pass the request to a running Kritzel. `true` if one took it (then this process ends).
#[cfg(windows)]
pub fn forward() -> bool {
    windows::forward()
}

#[cfg(windows)]
#[path = "screen_clip_windows.rs"]
mod windows;

#[cfg(test)]
mod router_tests {
    use super::*;

    #[test]
    fn double_click_of_the_second_side_button_in_the_background_requests_a_clip() {
        let mut clip = ScreenClip::default();
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "penBindings": [{"s":"BTN:SECONDARY>BTN:SECONDARY","a":"CLIP"}]
        }))
        .unwrap();
        let ctx = eframe::egui::Context::default();
        // First button and a single press of the second: nothing.
        for (index, down) in [(0, true), (0, false), (1, true), (1, false)] {
            background_button(index, down);
        }
        assert!(!clip.background_buttons(&ctx, &settings));
        // Second press right after: double click, screen clip.
        background_button(1, true);
        assert!(clip.background_buttons(&ctx, &settings));
        // Idle: nothing pending, no router work.
        assert!(!clip.background_buttons(&ctx, &settings));
    }

    /// Writes `claude/beispiele/bildschirmausschnitt/Beispiel Bildschirmausschnitt.kritzel`: how to start a screen
    /// clip, and an inserted clip of a mock web page (white background, 150 % scaling) to switch the background.
    /// `cargo test -p kritzel-desktop --lib example_notebook_screen_clip -- --ignored`
    #[test]
    #[ignore = "writes the example notebook"]
    fn example_notebook_screen_clip() {
        use kritzel_core::model::{DocMeta, Element, Page};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/bildschirmausschnitt");
        std::fs::create_dir_all(&dir).unwrap();
        let label = |id: &str, text: &str, y: f64| serde_json::json!({"t": "x", "id": id, "text": text, "x": 40, "y": y, "size": 13, "c": -9079435});
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-bildschirmausschnitt",
            "title": "Beispiel: Bildschirmausschnitt",
            "folder": "",
            "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
        }))
        .unwrap();
        let mut file = kritzel_core::KritzelFile::new(meta);
        file.pages.insert(
            "p".into(),
            Page {
                elements: serde_json::from_value(serde_json::json!([
                    label("l1", "Bildschirmausschnitt: Einfügen › Bildschirmausschnitt, eine Stifttaste oder", 30.0),
                    label("l2", "„kritzel-desktop --screen-clip“; unter Windows auch Strg+Alt+K aus jedem Programm.", 48.0),
                    label("l3", "Rahmen mit dem Stift ziehen. Der Ausschnitt kommt so gross wie am Bildschirm ins Heft.", 66.0),
                    label("l4", "Unten ein eingefügter Ausschnitt: auswählen, Schachbrett-Knopf = weissen Hintergrund weg und zurück.", 84.0),
                ]))
                .unwrap(),
                ..Default::default()
            },
        );
        // Mock web page: title, text lines, a coloured chart, white background.
        let (w, h) = (540u32, 330u32);
        let page = image::RgbaImage::from_fn(w, h, |x, y| {
            let bar = |y0: u32, len: u32| (y0..y0 + 9).contains(&y) && (24..24 + len).contains(&x);
            let ink = if bar(24, 260) {
                [30, 41, 59]
            } else if bar(60, 470) || bar(80, 430) || bar(100, 455) || bar(120, 300) {
                [100, 116, 139]
            } else if (160..300).contains(&y) {
                let col = x.saturating_sub(40) / 70;
                let top = [250, 220, 190, 235, 205, 175][col.min(5) as usize];
                if (40..460).contains(&x) && (x - 40) % 70 < 46 && y >= top {
                    [[59, 130, 246], [16, 185, 129], [245, 158, 11]][(col % 3) as usize]
                } else if y == 299 && (36..470).contains(&x) {
                    [100, 116, 139]
                } else {
                    [255, 255, 255]
                }
            } else {
                [255, 255, 255]
            };
            image::Rgba([ink[0], ink[1], ink[2], 255])
        });
        let mut png = Vec::new();
        page.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let image = kritzel_core::screen_clip::insert(
            &mut file,
            "p",
            "beispiel-ausschnitt",
            png,
            (w, h),
            1.5,
        )
        .unwrap();
        assert_eq!((image.w, image.h), (360.0, 220.0));
        if let Some(Element::Image(image)) = file.pages.get_mut("p").unwrap().elements.last_mut() {
            image.y = 130.0;
        }
        let path = dir.join("Beispiel Bildschirmausschnitt.kritzel");
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        let Some(Element::Image(image)) = back.pages["p"].elements.last() else {
            panic!("no image")
        };
        assert_eq!(
            kritzel_core::clip::background(image, |name| back
                .entry(&format!("images/{name}"))
                .is_some()),
            kritzel_core::clip::Background::Shown
        );
    }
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
