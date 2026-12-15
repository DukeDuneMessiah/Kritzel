//! Markdown notes: plain `.md` files as pages of the app, next to the notebooks in library and tabs. The source is
//! written with light coloring, the reading view (`markdown_view`) shows the result. All text rules are in the core
//! (`kritzel_core::markdown`), folder, favorite and trash of a note in `markdown_files`.
//!
//! Saving runs in the background after a short pause and never overwrites a change made by another program.
use super::*;
use crate::i18n::{t, trs, tx};
use crate::markdown_view::{Click, View as Reading};
use crate::theme::AppMenu;
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Key, Modifiers};
use kritzel_core::markdown::{self as rules, Format};
use kritzel_core::markdown_files::{self as files, Encoding};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) const FILTER: (&str, &[&str]) = ("Markdown", &["md", "markdown"]);
/// Pause after the last key before saving, and the longest time without saving while typing on.
const IDLE: Duration = Duration::from_millis(1500);
const LONGEST: Duration = Duration::from_secs(20);
/// After a failed attempt.
const RETRY: Duration = Duration::from_secs(10);
/// Larger files are data, not notes; laying them out would stall the window.
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Size of plain text on the page of a note.
const LETTERS: f32 = 15.0;
/// Widest text column.
const COLUMN: f32 = 760.0;
/// Below this width source and reading view do not fit next to each other.
pub(super) const BOTH_WIDTH: f32 = 720.0;
const TOUCH: bool = cfg!(target_os = "android");
const BUTTON: f32 = if TOUCH { 48.0 } else { 32.0 };
const BAR: f32 = if TOUCH { 52.0 } else { 42.0 };

pub(super) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| FILTER.1.iter().any(|kind| ext.eq_ignore_ascii_case(kind)))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Content of a note as it was read.
pub(super) struct Loaded {
    text: String,
    encoding: Encoding,
    bytes: Vec<u8>,
}

impl Loaded {
    fn new(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err("Die Datei ist zu groß für eine Markdown-Notiz (höchstens 4 MB).".into());
        }
        let (text, encoding) = files::decode(&bytes)?;
        Ok(Self {
            text,
            encoding,
            bytes,
        })
    }
}

/// Blocking: call in the background.
pub(super) fn read(path: &Path) -> Result<Loaded, String> {
    Loaded::new(host::fs::read(path).map_err(|e| e.to_string())?)
}

enum Outcome {
    /// The file now has this content.
    Saved(Vec<u8>),
    /// Another program changed the file; nothing was written.
    Changed(Vec<u8>),
}

/// Writes `new` unless the file no longer has the content `base`.
fn store(path: &Path, base: &[u8], new: Vec<u8>) -> Result<Outcome, String> {
    match host::fs::read(path) {
        Ok(now) if now == new => return Ok(Outcome::Saved(new)),
        Ok(now) if now != base => return Ok(Outcome::Changed(now)),
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error.to_string());
        }
        _ => {}
    }
    host::replace_file(path, &new)?;
    Ok(Outcome::Saved(new))
}

enum Job {
    /// Saving the text of this revision.
    Save(u64, Receiver<Result<Outcome, String>>),
    /// Looking whether another program changed the file.
    Check(Receiver<Option<Vec<u8>>>),
}

#[path = "markdown_write.rs"]
pub(crate) mod write;
use write::Writing;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    /// The Markdown source.
    #[default]
    Edit,
    Both,
    Read,
    /// Writing right in the rendered note, without seeing Markdown (`markdown_write`).
    Write,
}

impl Mode {
    pub(super) fn parse(value: &str) -> Self {
        match value {
            "edit" => Self::Edit,
            "read" => Self::Read,
            "write" => Self::Write,
            _ => Self::Both,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Both => "both",
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

/// State of a note that is no longer on screen.
pub(super) enum Leaving {
    Saving,
    Done,
    Failed(String),
}

/// What the app has to do for the page.
pub(super) enum Act {
    Back,
    Rename(String),
    /// Address from a link.
    Link(String),
    SaveAs,
    Settings,
    /// Copy a file from outside into the library.
    Import,
    Mode(Mode),
    /// Ctrl+S on a card in a notebook.
    Store,
}

/// Result of [`Note::inline_ui`].
pub(super) struct Inline {
    /// Lower end of the text.
    pub(super) bottom: f32,
    /// The cursor after typing, to keep it on the screen.
    pub(super) caret: Option<Rect>,
    pub(super) act: Option<Act>,
}

/// Colored source; rebuilt only when the text changes.
#[derive(Default)]
struct Colored {
    text: String,
    dark: bool,
    /// Size of the letters.
    letters: f32,
    job: egui::text::LayoutJob,
}

impl Colored {
    fn galley(
        &mut self,
        ui: &egui::Ui,
        text: &str,
        width: f32,
        letters: f32,
        th: &Theme,
    ) -> Arc<egui::Galley> {
        if self.text != text
            || self.dark != th.dark
            || self.letters != letters
            || self.job.sections.is_empty()
        {
            self.job = colored(text, letters, th);
            self.letters = letters;
            self.text = text.to_owned();
            self.dark = th.dark;
        }
        let mut job = self.job.clone();
        job.wrap.max_width = width;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }
}

/// `letters`: size of plain text.
fn colored(text: &str, letters: f32, th: &Theme) -> egui::text::LayoutJob {
    use rules::Kind;
    let k = letters / LETTERS;
    let line = Some(23.0 * k);
    let mut job = egui::text::LayoutJob::default();
    let heading = |level| {
        let size = match level {
            1 => 22.0,
            2 => 19.0,
            3 => 17.0,
            _ => LETTERS,
        };
        (font(size * k, W::Bold), Some((size * 1.5).round() * k))
    };
    let parts = rules::highlight(text);
    for (i, (range, kind)) in parts.iter().enumerate() {
        let part = &text[range.clone()];
        let mut format = egui::TextFormat {
            font_id: font(letters, W::Regular),
            line_height: line,
            color: th.ink,
            ..Default::default()
        };
        match kind {
            Kind::Text => {}
            Kind::Heading(level) => (format.font_id, format.line_height) = heading(*level),
            Kind::Strong => format.font_id = font(letters, W::Bold),
            Kind::Emphasis => format.italics = true,
            Kind::Strike => format.strikethrough = Stroke::new(1.2, th.muted),
            Kind::Code => {
                format.font_id = egui::FontId::monospace(letters * 0.92);
                if !part.contains('\n') {
                    // The background takes the height of the letters, not that of the line.
                    format.background = th.hover();
                    format.line_height = None;
                    format.valign = egui::Align::Center;
                }
            }
            Kind::Quote | Kind::Done => format.color = th.muted,
            Kind::Link => format.color = th.acc,
            Kind::Mark => {
                format.color = th.muted.gamma_multiply(0.75);
                // `#` stands on the same line as its heading.
                if let Some((_, Kind::Heading(level))) = parts.get(i + 1)
                    && !part.contains('\n')
                {
                    (format.font_id, format.line_height) = heading(*level);
                }
            }
        }
        job.append(part, 0.0, format);
    }
    if job.sections.is_empty() {
        job.append(
            "",
            0.0,
            egui::TextFormat {
                font_id: font(letters, W::Regular),
                line_height: line,
                color: th.ink,
                ..Default::default()
            },
        );
    }
    job
}

#[derive(Default)]
struct Find {
    query: String,
    hits: Vec<Range<usize>>,
    at: usize,
    /// Query and revision `hits` belong to.
    searched: Option<(String, u64)>,
    focus: bool,
}

/// Slash menu: a `/` typed where a block can start offers headings, lists, tables and more (`rules::slash`).
#[derive(Default)]
struct SlashMenu {
    /// The command being typed and the entries that fit it; never empty.
    found: Option<(rules::Slash, Vec<Format>)>,
    /// Entry chosen with the arrow keys.
    chosen: usize,
    /// Start of a `/` closed with Escape: it gets no menu until it is gone.
    closed: Option<usize>,
    /// Revision and selection the menu was last looked for at.
    seen: Option<(u64, Range<usize>)>,
    /// The pointer was over the menu in the last frame (a click on it takes the focus from the text).
    hovered: bool,
}

/// Icon, label and Markdown of an entry of the slash menu.
fn slash_row(format: Format) -> (&'static str, String, &'static str) {
    let (icon, label, hint) = match format {
        Format::Heading(level) => {
            let hint = ["#", "##", "###"][usize::from(level.clamp(1, 3)) - 1];
            let label = trs(format!("Überschrift {level}"));
            return ("md_heading", label, hint);
        }
        Format::Bullets => ("md_bullets", "Liste", "-"),
        Format::Numbers => ("md_numbers", "Nummerierte Liste", "1."),
        Format::Tasks => ("md_tasks", "Aufgaben", "- [ ]"),
        Format::Table => ("r_table", "Tabelle", "| |"),
        Format::Rule => ("md_rule", "Trennlinie", "---"),
        Format::Quote => ("md_quote", "Zitat", ">"),
        Format::CodeBlock | Format::Code => ("md_code", "Codeblock", "```"),
        Format::Link => ("r_link", "Link", "[ ]( )"),
        Format::Bold | Format::Italic | Format::Strike => ("md_bold", "", ""),
    };
    (icon, t(label).to_owned(), hint)
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Title,
    Text,
}

pub(super) struct Note {
    pub(super) path: PathBuf,
    /// Tells the text fields of two notes apart (cursor, undo).
    serial: u64,
    text: String,
    encoding: Encoding,
    /// Content of the file as last read or written.
    base: Vec<u8>,
    /// Counts the changes; `saved` is the one in the file.
    revision: u64,
    saved: u64,
    edited: Option<Instant>,
    dirty_since: Option<Instant>,
    job: Option<Job>,
    error: Option<String>,
    /// Text of a card in a notebook: the editor there stores it, never the note itself.
    card: bool,
    /// The file as another program left it, while there are own changes too.
    other: Option<Vec<u8>>,
    pub(super) read_only: bool,
    /// Only the reading view is on screen.
    reads: bool,
    title: String,
    focus: Option<Focus>,
    /// Scroll the source to the cursor.
    reveal: bool,
    colored: Colored,
    slash: SlashMenu,
    /// The field of the view "Schreiben", and whether that view is on screen.
    writing: Writing,
    reads_rendered: bool,
    reading: Reading,
    reading_revision: Option<u64>,
    stats: Option<(u64, rules::Stats)>,
    find: Option<Find>,
    /// Scroll positions of source and reading view, and those to take over in the next frame.
    offsets: [f32; 2],
    follow: [Option<f32>; 2],
    /// Wheel and touchpad scrolling of the source, reading and writing view (`wheel_scroll.rs`).
    scroll: [crate::wheel_scroll::PaneScroll; 3],
}

impl Note {
    pub(super) fn new(path: PathBuf, loaded: Loaded) -> Self {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let title = files::title(&file_name(&path)).to_owned();
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            path,
            serial,
            text: loaded.text,
            encoding: loaded.encoding,
            base: loaded.bytes,
            revision: 0,
            saved: 0,
            edited: None,
            dirty_since: None,
            job: None,
            error: None,
            card: false,
            other: None,
            read_only: false,
            reads: false,
            title,
            focus: None,
            reveal: false,
            colored: Colored::default(),
            slash: SlashMenu::default(),
            writing: Writing::new(serial),
            reads_rendered: false,
            reading: Reading::default(),
            reading_revision: None,
            stats: None,
            find: None,
            offsets: [0.0; 2],
            follow: [None; 2],
            scroll: Default::default(),
        }
    }

    /// Text of a card in a notebook. `path`: its file, only for pictures and links next to it.
    pub(super) fn for_card(text: String, path: Option<PathBuf>) -> Self {
        let loaded = Loaded {
            text,
            encoding: Encoding::default(),
            bytes: Vec::new(),
        };
        Self {
            card: true,
            ..Self::new(path.unwrap_or_default(), loaded)
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Cursor into the text in the next frame.
    pub(super) fn write_on(&mut self) {
        self.focus = Some(Focus::Text);
    }

    /// Another text as one step for undo.
    pub(super) fn replace_text(&mut self, ctx: &egui::Context, text: String) {
        let selection = 0..0;
        self.apply(ctx, rules::Edit { text, selection });
    }

    pub(super) fn name(&self) -> String {
        file_name(&self.path)
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
        files::encode(&self.text, self.encoding)
    }

    pub(super) fn moved(&mut self, path: PathBuf) {
        self.title = files::title(&file_name(&path)).to_owned();
        self.path = path;
    }

    /// A new note: first the name, Enter then leads into the text.
    pub(super) fn start_with_title(&mut self) {
        self.focus = Some(Focus::Title);
    }

    /// Headings: level, title and place in the text in bytes.
    pub(super) fn outline(&mut self) -> Vec<(u8, String, usize)> {
        self.refresh_reading();
        self.reading.headings().collect()
    }

    /// Shows the heading at this place and puts the cursor there.
    pub(super) fn go_to(&mut self, ctx: &egui::Context, at: usize) {
        self.reading.scroll_to(at);
        let at = self.text[..at].chars().count();
        self.select(ctx, at..at);
        if !self.reads {
            self.focus = Some(Focus::Text);
        }
    }

    fn dirty(&self) -> bool {
        self.revision != self.saved
    }

    /// Was the note changed since it was opened (saved or not)? Reading and scrolling are no change.
    pub(super) fn changed_since_open(&self) -> bool {
        self.edited.is_some()
    }

    fn text_id(&self) -> egui::Id {
        egui::Id::unique(("markdown_text", self.serial))
    }

    fn title_id(&self) -> egui::Id {
        egui::Id::unique(("markdown_title", self.serial))
    }

    fn touched(&mut self) {
        self.revision += 1;
        self.edited = Some(Instant::now());
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    // ------------------------------------------------------------ Saving

    fn finish(&mut self, revision: u64, result: Result<Outcome, String>) {
        match result {
            Ok(Outcome::Saved(bytes)) => {
                self.base = bytes;
                self.saved = revision;
                self.error = None;
                if !self.dirty() {
                    self.dirty_since = None;
                }
            }
            Ok(Outcome::Changed(bytes)) => self.changed_outside(bytes),
            Err(error) => {
                self.error = Some(error);
                self.edited = Some(Instant::now());
            }
        }
    }

    /// Another program wrote the file. Without own changes the page shows the new text, otherwise the person decides.
    fn changed_outside(&mut self, bytes: Vec<u8>) {
        if bytes == self.base {
            return;
        }
        if self.dirty() {
            self.other = Some(bytes);
            return;
        }
        self.take_file(bytes);
    }

    fn take_file(&mut self, bytes: Vec<u8>) {
        match Loaded::new(bytes) {
            Ok(loaded) => {
                self.text = loaded.text;
                self.encoding = loaded.encoding;
                self.base = loaded.bytes;
                self.revision += 1;
                self.saved = self.revision;
                self.dirty_since = None;
                self.other = None;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Takes over a finished job. `true` if the file was just written.
    fn poll(&mut self) -> bool {
        let gone = || Err("Dateizugriff abgebrochen.".to_owned());
        match &self.job {
            Some(Job::Save(revision, rx)) => {
                let revision = *revision;
                let result = match rx.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => gone(),
                };
                self.job = None;
                self.finish(revision, result);
                self.saved == revision
            }
            Some(Job::Check(rx)) => {
                let found = match rx.try_recv() {
                    Ok(found) => found,
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => None,
                };
                self.job = None;
                if let Some(bytes) = found {
                    self.changed_outside(bytes);
                }
                false
            }
            None => false,
        }
    }

    fn save_in_background(&mut self) {
        if !self.dirty() || self.other.is_some() || matches!(self.job, Some(Job::Save(..))) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let (path, base, new) = (self.path.clone(), self.base.clone(), self.bytes());
        host::spawn_job(move || {
            let _ = tx.send(store(&path, &base, new));
        });
        self.job = Some(Job::Save(self.revision, rx));
    }

    fn check_file(&mut self) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let path = self.path.clone();
        host::spawn_job(move || {
            let _ = tx.send(host::fs::read(&path).ok());
        });
        self.job = Some(Job::Check(rx));
    }

    /// Waits for a running job (before the file is moved).
    pub(super) fn settle(&mut self) {
        match self.job.take() {
            Some(Job::Save(revision, rx)) => {
                let result = rx
                    .recv()
                    .unwrap_or_else(|_| Err("Dateizugriff abgebrochen.".into()));
                self.finish(revision, result);
            }
            Some(Job::Check(_)) | None => {}
        }
    }

    /// Saves now and waits (window closes, Android in the background). With an undecided change from outside the own
    /// text goes into a file of its own, so neither is lost.
    pub(super) fn save_now(&mut self) -> Result<(), String> {
        self.settle();
        if self.dirty() && self.other.is_none() {
            let result = store(&self.path, &self.base, self.bytes());
            self.finish(self.revision, result);
        }
        if self.other.is_some() {
            return self.keep_both();
        }
        match &self.error {
            Some(error) if self.dirty() => Err(error.clone()),
            _ => Ok(()),
        }
    }

    /// Own text into a new file next to the note; the note itself is then the version of the other program.
    fn keep_both(&mut self) -> Result<(), String> {
        let Some(other) = self.other.clone() else {
            return Ok(());
        };
        let dir = self.path.parent().unwrap_or(Path::new(""));
        let taken = notebook_tabs::taken_names(dir, None);
        let name = files::file_name(files::title(&self.name()), |n| {
            taken.contains(&n.to_lowercase())
        });
        host::replace_file(&dir.join(name), &self.bytes())?;
        self.saved = self.revision;
        self.take_file(other);
        Ok(())
    }

    /// Saves after a pause and asks for the next look at the clock only while something is open. Returns whether the
    /// file was written.
    pub(super) fn tick(&mut self, ctx: &egui::Context, lost_focus: bool, got_focus: bool) -> bool {
        let written = self.poll();
        if self.dirty() && self.other.is_none() {
            let wait = if self.error.is_some() { RETRY } else { IDLE };
            let quiet = self.edited.map_or(wait, |at| at.elapsed());
            let open = self.dirty_since.map_or(Duration::ZERO, |at| at.elapsed());
            if lost_focus && TOUCH {
                // Android may end an app in the background without notice.
                let _ = self.save_now();
            } else if lost_focus || quiet >= wait || (open >= LONGEST && self.error.is_none()) {
                self.save_in_background();
            } else {
                ctx.request_repaint_after(wait - quiet);
            }
        } else if got_focus {
            self.check_file();
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        written
    }

    /// One step of putting the note away.
    pub(super) fn leave(&mut self, ctx: &egui::Context) -> Leaving {
        let failed_before = self.error.is_some();
        self.poll();
        if self.other.is_some()
            && let Err(error) = self.keep_both()
        {
            self.error = Some(error);
            self.edited = Some(Instant::now());
        }
        if let Some(error) = &self.error {
            if !failed_before {
                return Leaving::Failed(error.clone());
            }
            let since = self.edited.map_or(RETRY, |at| at.elapsed());
            if since < RETRY {
                ctx.request_repaint_after(RETRY - since);
                return Leaving::Saving;
            }
            self.error = None;
        }
        self.save_in_background();
        if !self.dirty() && !matches!(self.job, Some(Job::Save(..))) {
            return Leaving::Done;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        Leaving::Saving
    }

    // ------------------------------------------------------------ Editing

    fn selection(&self, ctx: &egui::Context) -> Range<usize> {
        TextEditState::load(ctx, self.text_id())
            .and_then(|state| state.cursor.char_range())
            .map_or(0..0, |range| {
                let range = range.as_sorted_char_range();
                range.start.0..range.end.0
            })
    }

    fn select(&mut self, ctx: &egui::Context, range: Range<usize>) {
        let mut state = TextEditState::load(ctx, self.text_id()).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(range.start),
            CCursor::new(range.end),
        )));
        state.store(ctx, self.text_id());
        self.reveal = true;
    }

    /// Takes over a changed text as one step for undo.
    fn apply(&mut self, ctx: &egui::Context, edit: rules::Edit) {
        if edit.text == self.text {
            self.select(ctx, edit.selection);
            return;
        }
        let mut state = TextEditState::load(ctx, self.text_id()).unwrap_or_default();
        let mut undoer = state.undoer();
        let before = state.cursor.char_range().unwrap_or_default();
        undoer.add_undo(&(before, std::mem::replace(&mut self.text, edit.text)));
        let after = CCursorRange::two(
            CCursor::new(edit.selection.start),
            CCursor::new(edit.selection.end),
        );
        undoer.add_undo(&(after, self.text.clone()));
        state.set_undoer(undoer);
        state.store(ctx, self.text_id());
        self.select(ctx, edit.selection);
        self.touched();
    }

    fn format(&mut self, ctx: &egui::Context, format: Format) {
        if self.format_in_gap(ctx, format) {
            return;
        }
        let edit = rules::apply(&self.text, self.selection(ctx), format);
        self.apply(ctx, edit);
        self.focus = Some(Focus::Text);
    }

    /// Keys that do more in a Markdown text than in a plain one.
    fn keys(&mut self, ctx: &egui::Context, mode: Mode, wide: bool) -> Option<Act> {
        let take = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        const SHIFT: Modifiers = Modifiers::SHIFT;
        const CMD: Modifiers = Modifiers::COMMAND;
        if take(CMD, Key::S) && self.card {
            return Some(Act::Store);
        } else if take(CMD, Key::S) {
            self.error = None;
            self.save_in_background();
        }
        if take(CMD, Key::E) {
            return Some(Act::Mode(if mode == Mode::Read {
                Mode::Edit
            } else {
                Mode::Read
            }));
        }
        // On a card Ctrl+F searches the notebook.
        if !self.card && take(CMD, Key::F) {
            return self.open_find(mode, wide);
        }
        if self.read_only || !self.typing(ctx) {
            return None;
        }
        if self.slash_keys(ctx) || mode == Mode::Write && self.writing_keys(ctx) {
            return None;
        }
        for (modifiers, key, format) in [
            (CMD | SHIFT, Key::X, Format::Strike),
            (CMD, Key::B, Format::Bold),
            (CMD, Key::I, Format::Italic),
            (CMD, Key::K, Format::Link),
            (CMD, Key::Num1, Format::Heading(1)),
            (CMD, Key::Num2, Format::Heading(2)),
            (CMD, Key::Num3, Format::Heading(3)),
        ] {
            if take(modifiers, key) {
                self.format(ctx, format);
                return None;
            }
        }
        let selection = self.selection(ctx);
        if take(CMD, Key::Enter) {
            if let Some(text) = rules::toggle_task(&self.text, selection.end) {
                self.apply(ctx, rules::Edit { text, selection });
            }
        } else if take(SHIFT, Key::Tab) {
            let edit = rules::indent(&self.text, selection, true);
            self.apply(ctx, edit);
        } else if take(Modifiers::NONE, Key::Tab) {
            let edit = rules::indent(&self.text, selection, false);
            self.apply(ctx, edit);
        } else if selection.is_empty()
            && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none())
            && let Some(edit) = rules::enter(&self.text, selection.end)
        {
            take(Modifiers::NONE, Key::Enter);
            self.apply(ctx, edit);
        }
        None
    }

    // ------------------------------------------------------------ Slash menu

    /// Looks for a `/` command at the cursor; only after the text or the cursor moved, so a quiet frame costs nothing.
    fn find_slash(&mut self, ctx: &egui::Context) {
        let focused = !self.read_only && self.typing(ctx);
        if !focused {
            if !self.slash.hovered {
                self.slash.found = None;
                self.slash.seen = None;
            }
            return;
        }
        let selection = self.selection(ctx);
        let seen = (self.revision, selection.clone());
        if self.slash.seen.as_ref() == Some(&seen) {
            return;
        }
        self.slash.seen = Some(seen);
        let found = if selection.is_empty() {
            rules::slash(&self.text, selection.start)
        } else {
            None
        };
        let Some(found) = found else {
            self.slash.found = None;
            self.slash.closed = None;
            return;
        };
        if self.slash.closed == Some(found.range.start) {
            self.slash.found = None;
            return;
        }
        let matches = rules::slash_matches(&found.query);
        let before = self.slash.found.as_ref().map(|(_, m)| m);
        if before != Some(&matches) {
            self.slash.chosen = 0;
        }
        self.slash.found = (!matches.is_empty()).then_some((found, matches));
    }

    /// Arrow keys choose in the open slash menu, Enter or Tab takes the entry, Escape closes it.
    fn slash_keys(&mut self, ctx: &egui::Context) -> bool {
        let Some((found, matches)) = &self.slash.found else {
            return false;
        };
        let (start, n) = (found.range.start, matches.len());
        let take = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if take(Key::ArrowDown) {
            self.slash.chosen = (self.slash.chosen + 1) % n;
        } else if take(Key::ArrowUp) {
            self.slash.chosen = (self.slash.chosen + n - 1) % n;
        } else if take(Key::Enter) || take(Key::Tab) {
            let format = matches[self.slash.chosen.min(n - 1)];
            self.slash_choose(ctx, format);
        } else if take(Key::Escape) {
            self.slash.closed = Some(start);
            self.slash.found = None;
        } else {
            return false;
        }
        true
    }

    fn slash_choose(&mut self, ctx: &egui::Context, format: Format) {
        let Some((found, _)) = self.slash.found.take() else {
            return;
        };
        let edit = rules::slash_apply(&self.text, &found.range, format);
        self.apply(ctx, edit);
        self.slash.hovered = false;
        self.focus = Some(Focus::Text);
        ctx.request_repaint();
    }

    /// The slash menu below the `/` (`anchor`: its place on the screen), above it where the screen ends.
    fn slash_ui(
        &mut self,
        ctx: &egui::Context,
        th: &Theme,
        icons: &mut icons::Icons,
        anchor: Rect,
    ) {
        let Some((_, matches)) = self.slash.found.clone() else {
            self.slash.hovered = false;
            return;
        };
        let rows: Vec<_> = matches.iter().map(|f| slash_row(*f)).collect();
        let row = if TOUCH { 44.0 } else { 32.0 };
        let height = rows.len() as f32 * row + 12.0;
        let screen = ctx.content_rect();
        let mut top = anchor.bottom() + 4.0;
        if top + height > screen.bottom() && anchor.top() - 4.0 - height >= screen.top() {
            top = anchor.top() - 4.0 - height;
        }
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::unique(("markdown_slash", self.serial)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(anchor.left() - 8.0, top))
            .constrain(true)
            .show(ctx, |ui| {
                editor::menu_frame(ui, th).show(ui, |ui| {
                    let width = editor::menu_width(
                        ui,
                        rows.iter().map(|(_, label, hint)| (label.as_str(), *hint)),
                    );
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, (icon, label, hint)) in rows.iter().enumerate() {
                        let marked = i == self.slash.chosen;
                        let row = editor::menu_row_marked(ui, icons, th, icon, label, hint, marked);
                        if row.hovered() && moved {
                            self.slash.chosen = i;
                        }
                        if row.clicked() {
                            chosen = Some(matches[i]);
                        }
                    }
                });
            });
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        self.slash.hovered = pointer.is_some_and(|at| area.response.rect.contains(at));
        if let Some(format) = chosen {
            self.slash_choose(ctx, format);
        }
    }

    fn open_find(&mut self, mode: Mode, wide: bool) -> Option<Act> {
        self.find.get_or_insert_with(Find::default).focus = true;
        // Hits are marked in the source.
        (mode == Mode::Read).then_some(Act::Mode(if wide { Mode::Both } else { Mode::Edit }))
    }

    // ------------------------------------------------------------ Page

    /// `back`: the page needs its own way back to the library (classic view). `inside`: the file lies in the library.
    pub(super) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        mode: Mode,
        back: bool,
        inside: bool,
        line: Option<Color32>,
    ) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let mut rect = ui.max_rect();
        if let Some(color) = line {
            let line = Rect::from_min_size(rect.min, vec2(rect.width(), 2.0));
            ui.painter().rect_filled(line, 0.0, color);
            rect.min.y = line.bottom();
        }
        let wide = rect.width() >= BOTH_WIDTH;
        let mode = match mode {
            _ if self.read_only => Mode::Read,
            Mode::Both if !wide => Mode::Edit,
            mode => mode,
        };
        self.reads = mode == Mode::Read;
        self.reads_rendered = mode == Mode::Write;
        let mut act = None;
        if ui.is_enabled() {
            act = self.keys(&ctx, mode, wide);
        }
        ui.painter().rect_filled(rect, 0.0, th.surface);
        let tools = mode != Mode::Read;
        let one_row = rect.width() >= 1120.0 && !TOUCH;
        let rows = if tools && !one_row { 2.0 } else { 1.0 };
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), BAR * rows));
        ui.painter().rect_filled(bar, 0.0, th.toolbar);
        ui.painter()
            .hline(bar.x_range(), bar.bottom() - 0.5, th.hair());
        let first = Rect::from_min_size(bar.min, vec2(bar.width(), BAR));
        act = self
            .head(
                ui,
                th,
                icons,
                first,
                mode,
                wide,
                back,
                inside,
                tools && one_row,
            )
            .or(act);
        if tools && !one_row {
            let second = Rect::from_min_max(pos2(bar.left(), first.bottom()), bar.max);
            self.tool_strip(ui, th, icons, second);
        }
        let mut body = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
        self.notices(ui, th, &mut body);
        self.text_ui(ui, th, icons, mode, body).or(act)
    }

    /// The text of a card right on the page of a notebook: without scrolling of its own, as tall as it needs.
    /// `place`: the card without its inner margin, `letters`: size of its text, both on the screen.
    pub(super) fn inline_ui(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        mode: Mode,
        place: Rect,
        letters: f32,
    ) -> Inline {
        // Cards keep the source and the rendered text; writing in place is the page of a note.
        let mode = if mode == Mode::Write {
            Mode::Edit
        } else {
            mode
        };
        let ctx = ui.ctx().clone();
        let mut act = None;
        if ui.is_enabled() {
            act = self.keys(&ctx, mode, true);
        }
        self.reads = mode == Mode::Read;
        let gap = letters * 2.2;
        let mut bottom = place.top();
        let mut caret = None;
        if mode != Mode::Read {
            let id = self.text_id();
            if self.focus.take() == Some(Focus::Text) {
                ctx.memory_mut(|m| m.request_focus(id));
            }
            let open = self.slash.found.is_some();
            let coloring = &mut self.colored;
            let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                coloring.galley(ui, text.as_str(), width, letters, th)
            };
            let hint = t("Schreib los. # macht eine Überschrift, - eine Liste.");
            let mut column = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("card_source")
                    .max_rect(place.with_max_y(f32::INFINITY)),
            );
            let edit = egui::TextEdit::multiline(&mut self.text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_width(place.width())
                .desired_rows(1)
                .lock_focus(true)
                .hint_text(egui::RichText::new(hint).font(font(letters, W::Regular)))
                .layouter(&mut layouter);
            let out = keep_escape(edit, open).show(&mut column);
            bottom = bottom.max(out.response.rect.bottom());
            let moved = std::mem::take(&mut self.reveal);
            if out.response.changed() {
                self.touched();
            }
            if out.response.changed() || moved {
                let at = self.selection(&ctx).end;
                let caret_at = out.galley.pos_from_cursor(CCursor::new(at));
                caret = Some(caret_at.translate(out.galley_pos.to_vec2()));
            }
            self.find_slash(&ctx);
            if let Some((found, _)) = &self.slash.found {
                let anchor = out.galley.pos_from_cursor(CCursor::new(found.range.start));
                self.slash_ui(&ctx, th, icons, anchor.translate(out.galley_pos.to_vec2()));
            }
        }
        if mode != Mode::Edit {
            self.refresh_reading();
            self.reading.set_letters(letters);
            let offset = if mode == Mode::Both {
                place.width() + gap
            } else {
                0.0
            };
            let column = place.translate(vec2(offset, 0.0));
            let mut column = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("card_reading")
                    .max_rect(column.with_max_y(f32::INFINITY)),
            );
            if self.text.trim().is_empty() {
                let hint = egui::RichText::new(t("Noch kein Text."));
                column.label(hint.font(font(letters, W::Regular)).color(th.muted));
            } else {
                let dir = self.path.parent().map(Path::to_path_buf);
                let click = self.reading.ui(&mut column, th, dir.as_deref());
                act = self.clicked(&ctx, click).or(act);
            }
            bottom = bottom.max(column.min_rect().bottom());
        }
        Inline { bottom, caret, act }
    }

    /// Formatting buttons of a card, next to each other.
    pub(super) fn card_tools(&mut self, ui: &mut egui::Ui, th: &Theme, icons: &mut icons::Icons) {
        self.tools(ui, th, icons);
    }

    /// A click beside the text continues writing at its end.
    pub(super) fn write_at_end(&mut self, ctx: &egui::Context) {
        let end = self.text.chars().count();
        self.select(ctx, end..end);
        self.focus = Some(Focus::Text);
    }

    /// Formatting buttons in a row that scrolls where it is too narrow.
    fn tool_strip(&mut self, ui: &mut egui::Ui, th: &Theme, icons: &mut icons::Icons, rect: Rect) {
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_tools")
                .max_rect(rect.shrink2(vec2(8.0, 0.0))),
        );
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut row, |ui| {
                ui.set_height(BAR);
                ui.horizontal_centered(|ui| self.tools(ui, th, icons));
            });
    }

    /// Search strip, source and reading view.
    fn text_ui(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        mode: Mode,
        mut body: Rect,
    ) -> Option<Act> {
        let ctx = ui.ctx().clone();
        self.find_ui(ui, th, icons, &mut body);
        match mode {
            Mode::Edit => {
                self.source(ui, th, icons, body);
                None
            }
            Mode::Write => self.written(ui, th, icons, body),
            Mode::Read => {
                let click = self.preview(ui, th, body).0;
                self.clicked(&ctx, click)
            }
            Mode::Both => {
                let middle = body.center().x.round();
                let left = Rect::from_min_max(body.min, pos2(middle, body.bottom()));
                let right = Rect::from_min_max(pos2(middle, body.top()), body.max);
                let forced = [self.follow[0].is_some(), self.follow[1].is_some()];
                let source = self.source(ui, th, icons, left);
                let (click, reading) = self.preview(ui, th, right);
                ui.painter().vline(middle, body.y_range(), th.hair());
                self.keep_together(&ctx, [source, reading], forced);
                self.clicked(&ctx, click)
            }
        }
    }

    fn clicked(&mut self, ctx: &egui::Context, click: Option<Click>) -> Option<Act> {
        match click? {
            Click::Link(target) => Some(Act::Link(target)),
            Click::Task(at) => {
                if !self.read_only
                    && let Some(text) = kritzel_core::markdown_doc::toggle(&self.text, &at)
                {
                    let selection = self.selection(ctx);
                    self.apply(ctx, rules::Edit { text, selection });
                    self.reveal = false;
                }
                None
            }
        }
    }

    /// The half that was not scrolled follows the other one (same share of its length).
    fn keep_together(&mut self, ctx: &egui::Context, now: [(f32, f32); 2], forced: [bool; 2]) {
        let moved = |i: usize| !forced[i] && (now[i].0 - self.offsets[i]).abs() > 0.5;
        let lead = [0, 1].into_iter().find(|i| moved(*i));
        if let Some(lead) = lead
            && !forced[1 - lead]
        {
            let other = 1 - lead;
            let share = now[lead].0 / now[lead].1.max(1.0);
            self.follow[other] = Some((share * now[other].1).clamp(0.0, now[other].1));
            ctx.request_repaint();
        }
        self.offsets = [now[0].0, now[1].0];
    }

    #[allow(clippy::too_many_arguments)]
    fn head(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        rect: Rect,
        mode: Mode,
        wide: bool,
        back: bool,
        inside: bool,
        tools: bool,
    ) -> Option<Act> {
        let mut act = None;
        let ctx = ui.ctx().clone();
        // From the right: menu, search, outline, view and statistics; the title gets the rest.
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_right")
                .max_rect(rect.shrink2(vec2(8.0, 0.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        {
            let ui = &mut right;
            ui.spacing_mut().item_spacing.x = 2.0;
            // At the same place as in the ribbon of a notebook.
            if tool(ui, th, icons, "r_gear", "Einstellungen", false).clicked() {
                act = Some(Act::Settings);
            }
            let more = tool(ui, th, icons, "r_more", "Weitere Aktionen", false);
            egui::Popup::menu(&more).app_menu().show(|ui| {
                ui.set_min_width(230.0);
                if ui.button(t("Als Datei speichern (.md)")).clicked() {
                    act = Some(Act::SaveAs);
                    ui.close();
                }
                if !inside && ui.button(t("In die Bibliothek kopieren")).clicked() {
                    act = Some(Act::Import);
                    ui.close();
                }
            });
            if tool(
                ui,
                th,
                icons,
                "r_search",
                "Suchen (Strg+F)",
                self.find.is_some(),
            )
            .clicked()
            {
                if self.find.take().is_none() {
                    act = self.open_find(mode, wide);
                }
            }
            let outline = tool(ui, th, icons, "md_outline", "Gliederung", false);
            let popup = egui::Popup::menu(&outline).app_menu();
            if popup.is_open() || outline.clicked() {
                let headings = self.outline();
                let mut chosen = None;
                popup.show(|ui| {
                    ui.set_min_width(220.0);
                    ui.set_max_width(360.0);
                    if headings.is_empty() {
                        ui.label(
                            egui::RichText::new(t("Überschriften beginnen mit #.")).color(th.muted),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for (level, title, at) in &headings {
                                let indent = "    ".repeat(usize::from(*level) - 1);
                                let label = egui::Button::new(format!("{indent}{title}"))
                                    .wrap_mode(egui::TextWrapMode::Truncate);
                                if ui.add(label).clicked() {
                                    chosen = Some(*at);
                                    ui.close();
                                }
                            }
                        });
                });
                if let Some(at) = chosen {
                    self.go_to(&ctx, at);
                }
            }
            ui.add_space(6.0);
            if !self.read_only {
                for (view, label) in [
                    (Mode::Read, "Lesen"),
                    (Mode::Both, "Beides"),
                    (Mode::Edit, "Markdown"),
                    (Mode::Write, "Schreiben"),
                ] {
                    if view == Mode::Both && !wide {
                        continue;
                    }
                    if segment(ui, th, t(label), view == mode, "") {
                        act = Some(Act::Mode(view));
                    }
                }
                ui.add_space(8.0);
            }
            if rect.width() >= 560.0 {
                let revision = self.revision;
                if self.stats.as_ref().is_none_or(|(at, _)| *at != revision) {
                    self.stats = Some((revision, rules::stats(&self.text)));
                }
                if let Some((_, stats)) = &self.stats {
                    let words = trs(format!("{} Wörter", stats.words));
                    let label = if stats.tasks > 0 {
                        format!("{} / {}  ·  {words}", stats.done, stats.tasks)
                    } else {
                        words
                    };
                    let hover = trs(format!(
                        "{} Zeichen · {} von {} Aufgaben erledigt",
                        stats.chars, stats.done, stats.tasks
                    ));
                    ui.label(
                        egui::RichText::new(label)
                            .font(font(12.5, W::Regular))
                            .color(th.muted),
                    )
                    .on_hover_text(hover);
                }
            }
        }
        let end = right.min_rect().left() - 10.0;
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_left")
                .max_rect(Rect::from_min_max(
                    rect.min + vec2(if back { 4.0 } else { 12.0 }, 0.0),
                    pos2(end.max(rect.left() + 80.0), rect.bottom()),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut left;
        ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
        ui.spacing_mut().item_spacing.x = 2.0;
        if back && tool(ui, th, icons, "r_chevl", "Zurück zur Bibliothek", false).clicked() {
            act = Some(Act::Back);
        }
        let room = ui.available_width()
            - if tools {
                13.0 * (BUTTON + 2.0) + 60.0
            } else {
                0.0
            };
        let title_id = self.title_id();
        let field = ui.add_enabled(
            !self.read_only,
            egui::TextEdit::singleline(&mut self.title)
                .id(title_id)
                .font(font(15.0, W::Semi))
                .frame(egui::Frame::NONE)
                .align(egui::Align2::LEFT_CENTER)
                .min_size(vec2(0.0, BUTTON))
                .desired_width(room.clamp(60.0, if tools { 240.0 } else { 520.0 })),
        );
        if self.focus == Some(Focus::Title) {
            self.focus = None;
            let mut state = TextEditState::load(&ctx, field.id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::select_all_str(&self.title)));
            state.store(&ctx, field.id);
            field.request_focus();
        }
        if field.lost_focus() {
            let old = files::title(&self.name()).to_owned();
            if ctx.input(|i| i.key_pressed(Key::Escape)) || self.title.trim().is_empty() {
                self.title = old;
            } else if self.title.trim() != old {
                act = Some(Act::Rename(self.title.trim().to_owned()));
            }
            // Taken out of the input, otherwise the text gets an empty line in the same frame.
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) && mode != Mode::Read {
                self.focus = Some(Focus::Text);
            }
        }
        if tools {
            ui.separator();
            self.tools(ui, th, icons);
        }
        act
    }

    fn tools(&mut self, ui: &mut egui::Ui, th: &Theme, icons: &mut icons::Icons) {
        ui.spacing_mut().item_spacing.x = 2.0;
        let ctx = ui.ctx().clone();
        let heading = tool(
            ui,
            th,
            icons,
            "md_heading",
            "Überschrift (Strg+1 bis 3)",
            false,
        );
        egui::Popup::menu(&heading).app_menu().show(|ui| {
            ui.set_min_width(190.0);
            for level in 1..=3u8 {
                let text = egui::RichText::new(trs(format!("Überschrift {level}")))
                    .font(font(22.0 - 2.5 * f32::from(level), W::Bold));
                if ui.button(text).clicked() {
                    self.format(&ctx, Format::Heading(level));
                    ui.close();
                }
            }
        });
        for (icon, hint, format) in [
            ("md_bold", "Fett (Strg+B)", Format::Bold),
            ("md_italic", "Kursiv (Strg+I)", Format::Italic),
            (
                "md_strike",
                "Durchgestrichen (Strg+Umschalt+X)",
                Format::Strike,
            ),
            ("", "", Format::Rule),
            ("md_bullets", "Liste", Format::Bullets),
            ("md_numbers", "Nummerierte Liste", Format::Numbers),
            ("md_tasks", "Aufgaben (Strg+Enter hakt ab)", Format::Tasks),
            ("", "", Format::Rule),
            ("md_quote", "Zitat", Format::Quote),
            ("md_code", "Code", Format::Code),
            ("r_link", "Link (Strg+K)", Format::Link),
            ("r_table", "Tabelle", Format::Table),
            ("md_rule", "Trennlinie", Format::Rule),
        ] {
            if icon.is_empty() {
                ui.add_space(4.0);
                let (rect, _) = ui.allocate_exact_size(vec2(1.0, 18.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, th.line2);
                ui.add_space(4.0);
            } else if tool(ui, th, icons, icon, hint, false).clicked() {
                // Code over several lines becomes a block.
                let selection = self.selection(&ctx);
                let lines = self
                    .text
                    .chars()
                    .skip(selection.start)
                    .take(selection.len())
                    .any(|c| c == '\n');
                let format = if format == Format::Code && lines {
                    Format::CodeBlock
                } else {
                    format
                };
                self.format(&ctx, format);
            }
        }
    }

    /// Change from outside and failed saving: a strip above the text.
    fn notices(&mut self, ui: &mut egui::Ui, th: &Theme, body: &mut Rect) {
        let message = if self.other.is_some() {
            t("Ein anderes Programm hat die Datei geändert.").to_owned()
        } else if let Some(error) = &self.error {
            trs(format!("Nicht gespeichert: {error}"))
        } else {
            return;
        };
        let strip = Rect::from_min_size(body.min, vec2(body.width(), BAR));
        body.min.y = strip.bottom();
        ui.painter().rect_filled(strip, 0.0, th.accc);
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_notice")
                .max_rect(strip.shrink2(vec2(14.0, 4.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.label(egui::RichText::new(message).color(th.ink));
        if let Some(other) = self.other.clone() {
            if row.button(t("Neu laden")).clicked() {
                self.saved = self.revision;
                self.take_file(other);
            } else if row.button(t("Meinen Text behalten")).clicked() {
                // The next save replaces exactly the version seen here.
                self.base = other;
                self.other = None;
                self.save_in_background();
            } else if row.button(t("Beides behalten")).clicked()
                && let Err(error) = self.keep_both()
            {
                self.error = Some(error);
            }
        } else if row.button(t("Erneut versuchen")).clicked() {
            self.error = None;
            self.save_in_background();
        }
    }

    fn find_ui(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        body: &mut Rect,
    ) {
        let Some(mut find) = self.find.take() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let strip = Rect::from_min_size(body.min, vec2(body.width(), BAR));
        body.min.y = strip.bottom();
        ui.painter().rect_filled(strip, 0.0, th.surface2);
        ui.painter()
            .hline(strip.x_range(), strip.bottom() - 0.5, th.hair());
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_find")
                .max_rect(strip.shrink2(vec2(12.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let width = (strip.width() - 4.0 * BUTTON - 90.0).clamp(80.0, 320.0);
        let field = row.add(
            egui::TextEdit::singleline(&mut find.query)
                .id(egui::Id::unique(("markdown_find", self.serial)))
                .hint_text(t("Suchen …"))
                .desired_width(width),
        );
        if std::mem::take(&mut find.focus) {
            field.request_focus();
        }
        let mut step = 0i32;
        if find
            .searched
            .as_ref()
            .is_none_or(|(query, revision)| *query != find.query || *revision != self.revision)
        {
            let typed = find.searched.as_ref().is_none_or(|s| s.0 != find.query);
            find.hits = rules::find(&self.text, &find.query);
            find.searched = Some((find.query.clone(), self.revision));
            let cursor = self.selection(&ctx).start;
            if typed {
                // The first hit from the cursor on.
                find.at = find
                    .hits
                    .iter()
                    .position(|hit| hit.start >= cursor)
                    .unwrap_or(0);
                if let Some(hit) = find.hits.get(find.at) {
                    self.select(&ctx, hit.clone());
                }
            }
            find.at = find.at.min(find.hits.len().saturating_sub(1));
        }
        if field.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
            step = if ctx.input(|i| i.modifiers.shift) {
                -1
            } else {
                1
            };
            find.focus = true;
        }
        let counter = if find.hits.is_empty() {
            if find.query.is_empty() {
                String::new()
            } else {
                t("Keine Treffer").to_owned()
            }
        } else {
            format!("{} / {}", find.at + 1, find.hits.len())
        };
        row.label(egui::RichText::new(counter).color(th.muted));
        if tool(&mut row, th, icons, "r_up", "Vorheriger Treffer", false).clicked() {
            step = -1;
        }
        if tool(&mut row, th, icons, "r_down", "Nächster Treffer", false).clicked() {
            step = 1;
        }
        if step != 0 && !find.hits.is_empty() {
            let n = find.hits.len() as i32;
            find.at = (find.at as i32 + step).rem_euclid(n) as usize;
            self.select(&ctx, find.hits[find.at].clone());
        }
        let close = tool(&mut row, th, icons, "r_close", "Suche schließen", false).clicked()
            || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if close {
            self.focus = Some(Focus::Text);
        } else {
            self.find = Some(find);
        }
    }

    /// Source with coloring. Returns scroll position and its largest value.
    fn source(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        icons: &mut icons::Icons,
        rect: Rect,
    ) -> (f32, f32) {
        let ctx = ui.ctx().clone();
        let id = self.text_id();
        if self.focus == Some(Focus::Text) {
            self.focus = None;
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_source")
                .max_rect(rect),
        );
        pane.set_clip_rect(ui.clip_rect().intersect(rect));
        let area = egui::ScrollArea::vertical()
            .id_salt(("markdown_source", self.serial))
            .auto_shrink(false);
        let mut area = self.scroll[0].drive(&pane, rect, area);
        if let Some(offset) = self.follow[0].take() {
            area = area.vertical_scroll_offset(offset);
        }
        let hit = self
            .find
            .as_ref()
            .and_then(|find| find.hits.get(find.at).cloned());
        let out = area.show(&mut pane, |ui| {
            let column = column(ui, rect.width());
            ui.add_space(20.0);
            let top = ui.cursor().top();
            let place = Rect::from_min_max(
                pos2(column.0, top),
                pos2(column.0 + column.1, f32::INFINITY),
            );
            let mut changed = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
                let open = self.slash.found.is_some();
                let coloring = &mut self.colored;
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                    coloring.galley(ui, text.as_str(), width, LETTERS, th)
                };
                let edit = egui::TextEdit::multiline(&mut self.text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_width(column.1)
                    .desired_rows(4)
                    .lock_focus(true)
                    .hint_text(t("Schreib los. # macht eine Überschrift, - eine Liste."))
                    .layouter(&mut layouter);
                let out = keep_escape(edit, open).show(ui);
                changed = out.response.changed();
                if changed {
                    self.touched();
                }
                let place = |at: usize| {
                    out.galley
                        .pos_from_cursor(CCursor::new(at))
                        .translate(out.galley_pos.to_vec2())
                };
                self.find_slash(&ctx);
                if let Some((found, _)) = &self.slash.found {
                    let anchor = place(found.range.start);
                    self.slash_ui(&ctx, th, icons, anchor);
                }
                if let Some(hit) = &hit {
                    let (from, to) = (place(hit.start), place(hit.end));
                    let right = if from.top() == to.top() {
                        to.left()
                    } else {
                        out.response.rect.right()
                    };
                    ui.painter().rect_filled(
                        Rect::from_min_max(from.min, pos2(right, from.bottom())),
                        CornerRadius::same(3),
                        th.star.gamma_multiply(0.35),
                    );
                }
                if std::mem::take(&mut self.reveal) {
                    let at = self.selection(&ctx).end;
                    ui.scroll_to_rect(place(at).expand2(vec2(0.0, 60.0)), None);
                }
            });
            // Free space below the text: a click continues writing at the end.
            let rest = (rect.height() - 20.0 - (ui.cursor().top() - top)).max(rect.height() * 0.4);
            let (_, below) = ui.allocate_exact_size(vec2(rect.width(), rest), egui::Sense::click());
            if below.clicked() {
                let end = self.text.chars().count();
                self.select(&ctx, end..end);
                self.focus = Some(Focus::Text);
                ctx.request_repaint();
            }
        });
        self.scroll[0].shown(out.state.clamped_offset().y);
        (
            out.state.clamped_offset().y,
            (out.content_size.y - out.inner_rect.height()).max(0.0),
        )
    }

    fn refresh_reading(&mut self) {
        if self.reading_revision != Some(self.revision) {
            self.reading.set_text(&self.text);
            self.reading_revision = Some(self.revision);
        }
    }

    fn preview(
        &mut self,
        ui: &mut egui::Ui,
        th: &Theme,
        rect: Rect,
    ) -> (Option<Click>, (f32, f32)) {
        self.refresh_reading();
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("markdown_reading")
                .max_rect(rect),
        );
        pane.set_clip_rect(ui.clip_rect().intersect(rect));
        let area = egui::ScrollArea::vertical()
            .id_salt(("markdown_reading", self.serial))
            .auto_shrink(false);
        let mut area = self.scroll[1].drive(&pane, rect, area);
        if let Some(offset) = self.follow[1].take() {
            area = area.vertical_scroll_offset(offset);
        }
        let dir = self.path.parent().map(Path::to_path_buf);
        let out = area.show(&mut pane, |ui| {
            let column = column(ui, rect.width());
            ui.add_space(20.0);
            let place = Rect::from_min_max(
                pos2(column.0, ui.cursor().top()),
                pos2(column.0 + column.1, f32::INFINITY),
            );
            let click = ui
                .scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
                    if self.text.trim().is_empty() {
                        ui.label(
                            egui::RichText::new(t("Noch kein Text."))
                                .font(font(15.0, W::Regular))
                                .color(th.muted),
                        );
                        return None;
                    }
                    self.reading.ui(ui, th, dir.as_deref())
                })
                .inner;
            ui.add_space(rect.height() * 0.4);
            click
        });
        self.scroll[1].shown(out.state.clamped_offset().y);
        (
            out.inner,
            (
                out.state.clamped_offset().y,
                (out.content_size.y - out.inner_rect.height()).max(0.0),
            ),
        )
    }
}

/// While the slash menu is open, Escape closes the menu and the text keeps its focus (egui drops it otherwise).
fn keep_escape(edit: egui::TextEdit<'_>, open: bool) -> egui::TextEdit<'_> {
    let filter = edit.get_event_filter();
    edit.event_filter(egui::EventFilter {
        escape: filter.escape || open,
        ..filter
    })
}

/// Left edge and width of the centered text column.
fn column(ui: &egui::Ui, width: f32) -> (f32, f32) {
    let margin = if width < 480.0 { 16.0 } else { 28.0 };
    let column = (width - 2.0 * margin).clamp(60.0, COLUMN);
    (
        (ui.max_rect().left() + (width - column) / 2.0).round(),
        column.round(),
    )
}

pub(super) fn tool(
    ui: &mut egui::Ui,
    th: &Theme,
    icons: &mut icons::Icons,
    icon: &'static str,
    hint: &str,
    on: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), egui::Sense::click());
    let hint = tx(hint);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &hint));
    if on || response.hovered() {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            CornerRadius::same(8),
            if on { th.accc } else { th.hover() },
        );
    }
    let color = if on {
        th.acc
    } else {
        th.ink
            .gamma_multiply(if ui.is_enabled() { 0.85 } else { 0.4 })
    };
    icons.paint(ui.painter(), rect.center(), 19.0, icon, color);
    response.on_hover_text(hint)
}

pub(super) fn segment(ui: &mut egui::Ui, th: &Theme, label: &str, on: bool, hint: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font(13.0, if on { W::Semi } else { W::Medium }),
        if on { th.acc } else { th.muted },
    );
    let (rect, response) = ui.allocate_exact_size(
        vec2(galley.size().x + 20.0, BUTTON.min(40.0) - 4.0),
        egui::Sense::click(),
    );
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, label));
    if on || response.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            if on { th.accc } else { th.hover() },
        );
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, th.ink);
    let clicked = response.clicked();
    if !hint.is_empty() {
        response.on_hover_text(hint);
    }
    clicked
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
