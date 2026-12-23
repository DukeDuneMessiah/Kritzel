//! Markdown notes through the whole app: files on disk, library, tabs, keys.
use super::*;
use crate::{App, Config};

mod start_window_tests;

struct Bench {
    app: App,
    root: PathBuf,
    data: PathBuf,
    ctx: egui::Context,
    frame: u32,
    size: egui::Vec2,
    /// Labels of the last frame that can be pointed at, with their place.
    labels: Vec<(String, Rect)>,
    shapes: Vec<egui::epaint::ClippedShape>,
    /// When the last frame wanted the next one.
    next: Duration,
    /// Pictures follow: every frame hands its textures to the picture renderer (`qa_render`), so pictures can be
    /// taken between ordinary frames.
    capture: bool,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    fn new(name: &str, ribbon: bool) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/test-markdown")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let file = kritzel_core::notebook_new::create(
            &kritzel_core::notebook_new::NewNotebook {
                title: "Heft",
                ..Default::default()
            },
            "nb1",
            1,
        )
        .unwrap();
        host::save_notebook(&file, &data.join("nb1.kritzel")).unwrap();
        let mut cfg = Config {
            root: Some(root.clone()),
            ..Default::default()
        };
        cfg.settings.one_note_layout = ribbon;
        let mut app = App::build(cfg, crate::pen::PenInput::empty(), None);
        app.lib.set_location(Some(data.clone()), None);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.enable_accesskit();
        Self {
            app,
            root,
            data,
            ctx,
            frame: 0,
            size: vec2(1280.0, 800.0),
            labels: Vec::new(),
            shapes: Vec::new(),
            next: Duration::MAX,
            capture: false,
        }
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.data.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.data.join(name)).unwrap()
    }

    fn open(&mut self, name: &str) {
        self.app.lib.scan();
        self.app.open_wait(&self.data.join(name));
        self.run(vec![]);
    }

    fn note(&mut self) -> &mut Note {
        self.app.note.as_mut().expect("note on screen")
    }

    fn run(&mut self, events: Vec<egui::Event>) {
        let mut input = crate::qa_render::input(self.size.x, self.size.y, self.frame);
        self.frame += 1;
        input.events = events;
        let mut frame = eframe::Frame::_new_kittest();
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| {
            eframe::App::ui(app, ui, &mut frame);
        });
        if self.capture {
            crate::qa_render::upload(&mut out);
        } else {
            out.textures_delta.clear();
        }
        let root = &out.viewport_output[&egui::ViewportId::ROOT];
        self.next = root.repaint_delay;
        let tree = out.platform_output.accesskit_update.take();
        self.labels = tree
            .iter()
            .flat_map(|tree| &tree.nodes)
            .filter_map(|(_, node)| {
                let text = node.label().or(node.value())?.to_owned();
                let b = node.bounds()?;
                let at = |x: f64, y: f64| pos2(x as f32, y as f32);
                Some((text, Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1))))
            })
            .collect();
        self.shapes = std::mem::take(&mut out.shapes);
    }

    /// Every text painted in the last frame with its place, cut to what is visible.
    fn painted(&self) -> Vec<(String, Rect)> {
        fn collect(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, clip, out)),
                egui::Shape::Text(text) => {
                    let r = text.visual_bounding_rect().intersect(clip);
                    if r.is_positive() {
                        out.push((text.galley.text().to_owned(), r));
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for s in &self.shapes {
            collect(&s.shape, s.clip_rect, &mut out);
        }
        out
    }

    /// Place of the first button or text with this label.
    fn find(&self, label: &str) -> Option<egui::Pos2> {
        let found = self.labels.iter().find(|(text, _)| text == label);
        found.map(|(_, rect)| rect.center())
    }

    /// Place of the button or text with this label that lies furthest along `key` (a side menu lies to the right, a
    /// later section of a menu further down).
    fn at_most(&self, label: &str, key: impl Fn(egui::Pos2) -> f32) -> egui::Pos2 {
        let found = self
            .labels
            .iter()
            .filter(|(text, _)| text == label)
            .map(|(_, rect)| rect.center())
            .max_by(|a, b| key(*a).total_cmp(&key(*b)));
        found.unwrap_or_else(|| {
            let all: Vec<_> = self.labels.iter().map(|(text, _)| text).collect();
            panic!("{label:?} is not on screen: {all:?}")
        })
    }

    fn at(&self, label: &str) -> egui::Pos2 {
        self.find(label).unwrap_or_else(|| {
            let all: Vec<_> = self.labels.iter().map(|(text, _)| text).collect();
            panic!("{label:?} is not on screen: {all:?}")
        })
    }

    fn press(&mut self, pos: egui::Pos2, button: egui::PointerButton) {
        for pressed in [true, false] {
            self.run(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        self.run(vec![]);
    }

    fn click(&mut self, label: &str) {
        self.press(self.at(label), egui::PointerButton::Primary);
    }

    /// Draws the window into `name.png`, after a click at `click`.
    fn picture(&mut self, name: &str, click: Option<egui::Pos2>) {
        self.picture_after(name, click, egui::PointerButton::Primary);
    }

    fn picture_after(
        &mut self,
        name: &str,
        click: Option<egui::Pos2>,
        button: egui::PointerButton,
    ) {
        use crate::qa_render;
        let mut output: Option<egui::FullOutput> = None;
        let mut frame = eframe::Frame::_new_kittest();
        for i in 0..12 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            // Time goes on from the ordinary frames before.
            let mut input = qa_render::input(self.size.x, self.size.y, self.frame + i);
            if let Some(pos) = click.filter(|_| i == 4 || i == 5) {
                input.events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: i == 4,
                        modifiers: Modifiers::NONE,
                    },
                ];
            }
            let app = &mut self.app;
            output = Some(self.ctx.run_ui(input, |ui| {
                eframe::App::ui(app, ui, &mut frame);
            }));
            std::thread::sleep(Duration::from_millis(30));
        }
        self.frame += 12;
        let out = output.unwrap();
        qa_render::save(&self.ctx, out, self.size.x, self.size.y, name);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.run(vec![event(true), event(false)]);
    }

    /// Cursor into the text, then type.
    fn type_at(&mut self, at: usize, text: &str) {
        let ctx = self.ctx.clone();
        let note = self.note();
        note.select(&ctx, at..at);
        note.focus = Some(Focus::Text);
        self.run(vec![]);
        self.run(vec![egui::Event::Text(text.into())]);
    }

    /// Runs frames until all background jobs are done.
    fn settle(&mut self) {
        for _ in 0..400 {
            self.run(vec![]);
            let busy = self.app.note.as_ref().is_some_and(|n| n.job.is_some());
            if !busy && self.app.retiring_notes.is_empty() && self.app.opening.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("background job does not end");
    }
}

#[test]
fn typed_text_lands_in_the_file_with_its_line_ends() {
    let mut b = Bench::new("save", true);
    b.file("Notiz.md", "\u{feff}Eins\r\nZwei\r\n");
    b.open("Notiz.md");
    assert!(b.app.editor.is_none());
    b.type_at(4, "!");
    assert_eq!(b.note().text, "Eins!\nZwei\n");
    // Not between two keys, only after the pause.
    assert!(b.note().job.is_none());
    b.note().edited = Instant::now().checked_sub(IDLE);
    b.settle();
    assert_eq!(b.read("Notiz.md"), "\u{feff}Eins!\r\nZwei\r\n");
    assert!(!b.note().dirty());
}

#[test]
fn leaving_saves_at_once_and_coming_back_takes_the_same_note() {
    let mut b = Bench::new("leave", true);
    b.file("Notiz.md", "alt");
    b.open("Notiz.md");
    b.type_at(3, " neu");
    b.app.open_wait(&b.data.join("nb1.kritzel"));
    assert!(b.app.note.is_none() && b.app.editor.is_some());
    b.settle();
    assert_eq!(b.read("Notiz.md"), "alt neu");
    b.open("Notiz.md");
    assert!(b.app.editor.is_none());
    assert_eq!(b.note().text, "alt neu");
    // Closing the window writes without a pause.
    b.type_at(0, "x");
    b.app.save_documents().unwrap();
    assert_eq!(b.read("Notiz.md"), "xalt neu");
}

#[test]
fn a_change_by_another_program_is_never_overwritten() {
    let mut b = Bench::new("outside", true);
    b.file("Notiz.md", "eins");
    b.open("Notiz.md");
    // Without own changes the page follows the file.
    b.file("Notiz.md", "zwei");
    b.note().check_file();
    b.settle();
    assert_eq!(b.note().text, "zwei");
    // With own changes nothing is written until the person decides.
    b.type_at(4, " drei");
    b.file("Notiz.md", "fremd");
    b.note().edited = Instant::now().checked_sub(IDLE);
    b.settle();
    assert_eq!(b.read("Notiz.md"), "fremd");
    assert_eq!(b.note().text, "zwei drei");
    assert!(b.note().other.is_some());
    // Leaving without a decision keeps both.
    b.app.close_editor();
    b.settle();
    assert_eq!(b.read("Notiz.md"), "fremd");
    assert_eq!(b.read("Notiz (2).md"), "zwei drei");
}

#[test]
fn a_failed_save_keeps_the_text() {
    let mut b = Bench::new("fail", true);
    let path = b.file("Notiz.md", "eins");
    b.open("Notiz.md");
    b.type_at(4, " zwei");
    // A folder in place of the file: reading and replacing both fail.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    b.app.close_editor();
    for _ in 0..40 {
        b.run(vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(b.note().text, "eins zwei");
    assert!(b.note().error.is_some());
    assert!(b.app.save_documents().is_err());
    std::fs::remove_dir(&path).unwrap();
    b.app.save_documents().unwrap();
    assert_eq!(b.read("Notiz.md"), "eins zwei");
}

#[test]
fn renaming_moves_file_folder_mark_and_tabs() {
    for ribbon in [true, false] {
        let mut b = Bench::new(&format!("rename-{ribbon}"), ribbon);
        let old = b.file("Alt.md", "# Text");
        b.open("Alt.md");
        b.app
            .change_notebook_meta(&old, |meta, _| {
                meta.folder = "Physik".into();
                meta.extra.insert("fav".into(), true.into());
                Ok(true)
            })
            .unwrap();
        b.app.cfg.settings.pinned_tabs = vec!["Alt.md".into()];
        b.app.rename_notebook(&old, "Neu: Teil 1/2");
        let path = b.app.open_path().unwrap().to_path_buf();
        assert!(!old.exists() && path.exists());
        let name = file_name(&path);
        assert!(files::is_note(&name), "{name}");
        assert_eq!(b.app.cfg.settings.pinned_tabs, std::slice::from_ref(&name));
        let meta = b.app.lib.meta_of(&path).unwrap();
        assert_eq!(meta.folder, "Physik");
        assert_eq!(meta.extra["fav"], true);
        if !ribbon {
            assert_eq!(b.app.classic_tab_paths(), std::slice::from_ref(&path));
        }
        // Typing goes into the new file.
        b.type_at(0, "x");
        b.app.save_documents().unwrap();
        assert_eq!(b.read(&name), "x# Text");
        assert!(!old.exists());
        // A name already in use gets a number.
        let other = b.file("Zwei.md", "");
        b.app.lib.scan();
        b.app.rename_notebook(&other, files::title(&name));
        assert_eq!(b.read(&name), "x# Text");
    }
}

#[test]
fn a_new_note_lies_in_its_folder_and_goes_through_the_trash() {
    let mut b = Bench::new("library", true);
    b.app.new_markdown("Physik");
    b.app.poll_opening_wait();
    b.run(vec![]);
    let path = b.app.open_path().unwrap().to_path_buf();
    let id = file_name(&path);
    assert_eq!(b.app.lib.meta_of(&path).unwrap().folder, "Physik");
    // The name is selected: typing replaces it, Enter leads into the text.
    b.run(vec![egui::Event::Text("Plan".into())]);
    b.key(Key::Enter, Modifiers::NONE);
    b.run(vec![]);
    assert_eq!(b.app.open_path().unwrap(), b.data.join("Plan.md"));
    b.run(vec![egui::Event::Text("Los".into())]);
    assert_eq!(b.note().text, "Los");
    assert!(!b.data.join(&id).exists());

    b.app.duplicate_notebook(&b.data.join("Plan.md"));
    assert_eq!(b.read("Plan (2).md"), "Los");
    let copy = b.app.lib.meta_of(&b.data.join("Plan (2).md")).unwrap();
    assert_eq!(copy.folder, "Physik");

    b.app.set_notebook_trashed("Plan (2).md", true).unwrap();
    assert!(b.app.lib.meta_of(&b.data.join("Plan (2).md")).is_none());
    assert!(b.data.join("Plan (2).md").exists());
    b.app.lib.scan();
    assert!(b.app.lib.meta_of(&b.data.join("Plan (2).md")).is_none());
    b.app.set_notebook_trashed("Plan (2).md", false).unwrap();
    assert!(b.app.lib.meta_of(&b.data.join("Plan (2).md")).is_some());
    // The shared library file of the sync knows nothing about notes.
    let shared = std::fs::read_to_string(b.data.join("_library.json")).unwrap_or_default();
    assert!(!shared.contains(".md"), "{shared}");
}

#[test]
fn keys_write_markdown() {
    let mut b = Bench::new("keys", false);
    b.file("Notiz.md", "- [ ] eins");
    b.open("Notiz.md");
    b.type_at(10, "!");
    b.key(Key::Enter, Modifiers::NONE);
    assert_eq!(b.note().text, "- [ ] eins!\n- [ ] ");
    b.run(vec![egui::Event::Text("zwei".into())]);
    b.key(Key::Tab, Modifiers::NONE);
    assert_eq!(b.note().text, "- [ ] eins!\n  - [ ] zwei");
    b.key(Key::Tab, Modifiers::SHIFT);
    b.key(Key::Enter, Modifiers::COMMAND);
    assert_eq!(b.note().text, "- [ ] eins!\n- [x] zwei");
    let ctx = b.ctx.clone();
    b.note().select(&ctx, 6..10);
    b.run(vec![]);
    b.key(Key::B, Modifiers::COMMAND);
    assert_eq!(b.note().text, "- [ ] **eins**!\n- [x] zwei");
    b.run(vec![]);
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.note().text, "- [ ] eins!\n- [x] zwei");
}

#[test]
fn the_slash_menu_inserts_blocks() {
    let mut b = Bench::new("slash", true);
    b.file("Notiz.md", "Einkauf\n");
    b.open("Notiz.md");
    // Typed letter by letter, the menu follows; Enter takes the first entry that fits.
    let entries = |b: &mut Bench| b.note().slash.found.as_ref().map(|(_, m)| m.clone());
    b.type_at(8, "/");
    assert_eq!(
        entries(&mut b).map(|m| m.len()),
        Some(rules::SLASH_COMMANDS.len())
    );
    b.run(vec![egui::Event::Text("tab".into())]);
    assert_eq!(entries(&mut b), Some(vec![Format::Table]));
    b.key(Key::Enter, Modifiers::NONE);
    assert_eq!(
        b.note().text,
        "Einkauf\n\n| Spalte 1 | Spalte 2 |\n| --- | --- |\n|  |  |"
    );
    assert!(entries(&mut b).is_none());
    // Arrow keys choose, Escape closes and leaves the text as typed.
    let end = b.note().text.chars().count();
    b.type_at(end, "\n/");
    b.key(Key::ArrowDown, Modifiers::NONE);
    b.key(Key::Escape, Modifiers::NONE);
    assert!(b.note().slash.found.is_none());
    assert!(b.note().text.ends_with("\n/"));
    b.run(vec![egui::Event::Text("h".into())]);
    assert!(b.note().text.ends_with("\n/h"), "{:?}", b.note().text);
    assert!(
        b.note().slash.found.is_none(),
        "closed until the slash is gone"
    );
    b.key(Key::Backspace, Modifiers::NONE);
    b.key(Key::Backspace, Modifiers::NONE);
    b.run(vec![egui::Event::Text("/".into())]);
    b.key(Key::ArrowDown, Modifiers::NONE);
    b.key(Key::Enter, Modifiers::NONE);
    assert!(b.note().text.ends_with("\n## "), "{:?}", b.note().text);
    // A click on an entry works like Enter; one undo brings the typed text back.
    b.run(vec![egui::Event::Text("Liste /".into())]);
    // The entry in the menu, not the button of the same name in the toolbar.
    let tasks = b
        .labels
        .iter()
        .filter(|(text, _)| text == "Aufgaben")
        .map(|(_, rect)| rect.center())
        .max_by(|a, c| a.y.total_cmp(&c.y))
        .unwrap();
    b.press(tasks, egui::PointerButton::Primary);
    assert!(
        b.note().text.ends_with("\n- [ ] Liste "),
        "{:?}",
        b.note().text
    );
    b.key(Key::Z, Modifiers::COMMAND);
    assert!(
        b.note().text.ends_with("\n## Liste /"),
        "{:?}",
        b.note().text
    );
    // Paths stay text.
    b.run(vec![egui::Event::Text("a/b".into())]);
    assert!(b.note().slash.found.is_none());
}

/// A note in the view "Schreiben", the cursor at `at` (characters of the source).
fn writing(name: &str, text: &str, at: usize) -> Bench {
    let mut b = Bench::new(name, true);
    b.app.cfg.settings.markdown_view = "write".into();
    b.file("Notiz.md", text);
    b.open("Notiz.md");
    b.type_at(at, "");
    b
}

fn keys(b: &mut Bench, keys: &[Key]) {
    for key in keys {
        b.key(*key, Modifiers::NONE);
    }
}

fn typed(b: &mut Bench, text: &str) {
    b.run(vec![egui::Event::Text(text.into())]);
}

#[test]
fn writing_in_the_rendered_note_changes_only_its_text() {
    let mut b = writing("write-text", "# Titel\n\nText hier\n", 18);
    assert_eq!(
        b.note().writing.shown(),
        "Text hier",
        "the field holds the text only"
    );
    typed(&mut b, "!");
    assert_eq!(b.note().text, "# Titel\n\nText hier!\n");
    // Enter at the end: an empty line; what is typed there becomes a paragraph.
    keys(&mut b, &[Key::Enter]);
    assert_eq!(b.note().text, "# Titel\n\nText hier!\n");
    typed(&mut b, "Neu");
    assert_eq!(b.note().text, "# Titel\n\nText hier!\n\nNeu\n");
    // Markdown typed at the start becomes the format at once.
    keys(&mut b, &[Key::Enter]);
    typed(&mut b, "- ");
    typed(&mut b, "eins");
    assert_eq!(b.note().writing.shown(), "eins");
    keys(&mut b, &[Key::Enter]);
    typed(&mut b, "zwei");
    assert!(
        b.note().text.ends_with("\n\n- eins\n- zwei\n"),
        "{:?}",
        b.note().text
    );
    // An empty entry ends the list.
    keys(&mut b, &[Key::Enter, Key::Enter]);
    typed(&mut b, "/h2");
    keys(&mut b, &[Key::Enter]);
    typed(&mut b, "Zwei");
    assert!(
        b.note().text.ends_with("- zwei\n\n## Zwei\n"),
        "{:?}",
        b.note().text
    );
    assert_eq!(b.note().writing.shown(), "Zwei");
    // Backspace at the start of the heading makes text of it again; undo brings the heading back.
    let ctx = b.ctx.clone();
    let at = b.note().text.chars().count() - 5;
    b.note().select(&ctx, at..at);
    b.run(vec![]);
    b.run(vec![]);
    keys(&mut b, &[Key::Backspace]);
    assert!(
        b.note().text.ends_with("- zwei\n\nZwei\n"),
        "{:?}",
        b.note().text
    );
    b.key(Key::Z, Modifiers::COMMAND);
    assert!(
        b.note().text.ends_with("- zwei\n\n## Zwei\n"),
        "{:?}",
        b.note().text
    );
}

/// Types `text` one character per frame, as a person does.
fn typed_slowly(b: &mut Bench, text: &str) {
    for c in text.chars() {
        typed(b, &c.to_string());
    }
}

#[test]
fn spaces_and_markers_stay_as_typed_until_they_make_a_format() {
    let mut b = writing("write-spaces", "Text\n", 4);
    typed_slowly(&mut b, " und mehr ");
    assert_eq!(b.note().text, "Text und mehr \n");
    assert_eq!(b.note().writing.shown(), "Text und mehr ");
    // A `#` alone stays a character; with its space it becomes a heading.
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "#a");
    assert!(b.note().text.ends_with("\n\n#a\n"), "{:?}", b.note().text);
    assert_eq!(b.note().writing.shown(), "#a");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "#");
    b.run(vec![]);
    assert!(b.note().writing.plain(), "no heading look yet");
    assert_eq!(b.note().writing.shown(), "#");
    typed_slowly(&mut b, " Titel");
    assert!(
        b.note().text.ends_with("\n\n# Titel\n"),
        "{:?}",
        b.note().text
    );
    assert_eq!(b.note().writing.shown(), "Titel");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "-x");
    assert_eq!(b.note().writing.shown(), "-x");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "- eins");
    assert!(
        b.note().text.ends_with("\n\n- eins\n"),
        "{:?}",
        b.note().text
    );
    assert_eq!(b.note().writing.shown(), "eins");
}

#[test]
fn tab_nests_list_entries_while_writing() {
    let mut b = writing("write-nest", "1. eins\n", 7);
    keys(&mut b, &[Key::Enter]);
    keys(&mut b, &[Key::Tab]);
    typed_slowly(&mut b, "a");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "b");
    keys(&mut b, &[Key::Enter, Key::Tab]);
    typed_slowly(&mut b, "c");
    assert_eq!(b.note().text, "1. eins\n   1. a\n   2. b\n      1. c\n");
    // Shift+Tab goes back a level; an empty entry ends the list.
    keys(&mut b, &[Key::Enter]);
    b.key(Key::Tab, Modifiers::SHIFT);
    typed_slowly(&mut b, "d");
    assert_eq!(
        b.note().text,
        "1. eins\n   1. a\n   2. b\n      1. c\n   2. d\n"
    );
    let blocks: Vec<_> = kritzel_core::markdown_doc::parse(&b.note().text)
        .into_iter()
        .map(|b| b.lists)
        .collect();
    assert_eq!(
        blocks,
        [1, 2, 2, 3, 2],
        "Markdown reads the levels as written"
    );
}

#[test]
fn bold_switches_off_where_selected_and_on_again() {
    let mut b = writing("write-bold", "Ein **ganz fetter** Satz\n", 11);
    assert_eq!(b.note().writing.shown(), "Ein **ganz fetter** Satz");
    // "fetter Satz": partly bold. The first time the bold comes off, the second time all of it is bold.
    let ctx = b.ctx.clone();
    b.note().select(&ctx, 11..24);
    b.run(vec![]);
    b.key(Key::B, Modifiers::COMMAND);
    assert_eq!(b.note().text, "Ein **ganz** fetter Satz\n");
    assert_eq!(b.note().selection(&ctx), 13..24, "the part stays selected");
    b.run(vec![]);
    b.key(Key::B, Modifiers::COMMAND);
    assert_eq!(b.note().text, "Ein **ganz fetter Satz**\n");
    b.run(vec![]);
    b.key(Key::B, Modifiers::COMMAND);
    assert_eq!(b.note().text, "Ein **ganz** fetter Satz\n");
    // Italic and strikethrough the same way.
    b.run(vec![]);
    b.key(Key::I, Modifiers::COMMAND);
    assert_eq!(b.note().text, "Ein **ganz** *fetter Satz*\n");
    b.run(vec![]);
    b.key(Key::X, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(b.note().text, "Ein **ganz** *~~fetter Satz~~*\n");
    b.run(vec![]);
    b.key(Key::X, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(b.note().text, "Ein **ganz** *fetter Satz*\n");
}

#[test]
fn delete_joins_the_next_block() {
    let mut b = writing("write-delete", "Eins\n\n## Zwei\n\n---\n\nDrei\n", 4);
    keys(&mut b, &[Key::Delete]);
    assert_eq!(b.note().text, "EinsZwei\n\n---\n\nDrei\n");
    let ctx = b.ctx.clone();
    b.note().select(&ctx, 8..8);
    b.run(vec![]);
    keys(&mut b, &[Key::Delete]);
    assert_eq!(b.note().text, "EinsZwei\n\nDrei\n", "the divider goes");
}

/// Copied text of the last frames.
fn copied(b: &mut Bench, events: Vec<egui::Event>) -> Option<String> {
    let mut input = crate::qa_render::input(b.size.x, b.size.y, b.frame);
    b.frame += 1;
    input.events = events;
    let mut frame = eframe::Frame::_new_kittest();
    let app = &mut b.app;
    let mut out = b
        .ctx
        .run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    out.textures_delta.clear();
    out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn blocks_are_selected_together_over_their_edges() {
    let text = "# Titel\n\n- eins\n- zwei\n- drei\n\nEnde\n";
    let mut b = writing("write-select", text, 16);
    assert_eq!(b.note().writing.shown(), "eins");
    // Shift+Down at the end of an entry selects it and the next one.
    b.key(Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(b.note().writing.selected, Some((1, 2)));
    let copy = copied(&mut b, vec![egui::Event::Copy]);
    assert_eq!(copy.as_deref(), Some("- eins\n- zwei"));
    // Deleting keeps the rest of the list one list.
    keys(&mut b, &[Key::Backspace]);
    assert_eq!(b.note().text, "# Titel\n\n- drei\n\nEnde\n");
    assert!(b.note().writing.selected.is_none());
    // A drag from one block to another selects them; typing replaces them.
    b.run(vec![]);
    b.run(vec![]);
    let (from, to) = (b.at("Titel"), b.at("Ende"));
    b.run(vec![
        egui::Event::PointerMoved(from),
        egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]);
    b.run(vec![egui::Event::PointerMoved(to)]);
    b.run(vec![egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(b.note().writing.selected, Some((0, 2)));
    let cut = copied(&mut b, vec![egui::Event::Cut]);
    assert_eq!(cut.as_deref(), Some("# Titel\n\n- drei\n\nEnde"));
    assert_eq!(b.note().text, "");
    typed(&mut b, "Neu");
    assert_eq!(b.note().text, "Neu");
}

#[test]
fn quotes_code_and_tables_are_left_with_enter() {
    // A quote goes on line by line, as one quote: a line break of two spaces, no new paragraph.
    let mut b = writing("write-leave", "> Zitat\n", 7);
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "weiter");
    assert_eq!(b.note().text, "> Zitat  \n> weiter\n");
    assert_eq!(b.note().writing.shown(), "weiter");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "drei");
    assert_eq!(b.note().text, "> Zitat  \n> weiter  \n> drei\n");
    // Backspace at the start of a line joins the line above.
    let ctx = b.ctx.clone();
    b.note().select(&ctx, 23..23);
    b.run(vec![]);
    b.run(vec![]);
    keys(&mut b, &[Key::Backspace]);
    assert_eq!(b.note().text, "> Zitat  \n> weiterdrei\n");
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.note().text, "> Zitat  \n> weiter  \n> drei\n");
    // An empty line ends the quote.
    let end = b.note().text.chars().count() - 1;
    b.note().select(&ctx, end..end);
    b.run(vec![]);
    b.run(vec![]);
    keys(&mut b, &[Key::Enter, Key::Enter]);
    typed_slowly(&mut b, "danach");
    assert_eq!(b.note().text, "> Zitat  \n> weiter  \n> drei\n\ndanach\n");

    let mut b = writing("write-code", "```\na\n```\n", 5);
    assert_eq!(b.note().writing.shown(), "a");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "b");
    keys(&mut b, &[Key::Enter, Key::Enter]);
    typed_slowly(&mut b, "Text");
    assert_eq!(b.note().text, "```\na\nb\n```\n\nText\n");
    // Below the last block, the arrow opens an empty line.
    keys(&mut b, &[Key::ArrowUp, Key::ArrowUp]);
    let end = 9;
    let ctx = b.ctx.clone();
    b.note().select(&ctx, end..end);
    b.run(vec![]);

    let mut b = writing("write-rows", "| A |\n| --- |\n| 1 |\n", 17);
    assert_eq!(b.note().writing.shown(), "1");
    keys(&mut b, &[Key::Enter]);
    typed_slowly(&mut b, "2");
    keys(&mut b, &[Key::Enter]);
    // Backspace in the new empty row takes it away again.
    keys(&mut b, &[Key::Backspace]);
    assert_eq!(b.note().text, "| A |\n| --- |\n| 1 |\n| 2 |\n");
    keys(&mut b, &[Key::Enter, Key::Enter]);
    typed_slowly(&mut b, "Text");
    assert_eq!(b.note().text, "| A |\n| --- |\n| 1 |\n| 2 |\n\nText\n");
}

#[test]
fn enter_on_an_empty_line_keeps_it() {
    let mut b = writing("write-blank", "Eins\n", 4);
    keys(&mut b, &[Key::Enter, Key::Enter, Key::Enter]);
    typed_slowly(&mut b, "Zwei");
    assert_eq!(b.note().text, "Eins\n\n\u{a0}\n\n\u{a0}\n\nZwei\n");
    // Backspace at the start of "Zwei" takes an empty line away, then the next.
    let ctx = b.ctx.clone();
    let at = b.note().text.chars().count() - 5;
    b.note().select(&ctx, at..at);
    b.run(vec![]);
    keys(&mut b, &[Key::Backspace]);
    assert_eq!(b.note().text, "Eins\n\n\u{a0}\n\nZwei\n");
    // Deleting all text of a paragraph leaves its empty line.
    let end = b.note().text.chars().count() - 1;
    b.note().select(&ctx, end..end);
    b.run(vec![]);
    keys(
        &mut b,
        &[
            Key::Backspace,
            Key::Backspace,
            Key::Backspace,
            Key::Backspace,
        ],
    );
    assert_eq!(b.note().text, "Eins\n\n\u{a0}\n\n\u{a0}\n");
    // Backspace on an empty line removes it.
    keys(&mut b, &[Key::Backspace]);
    assert_eq!(b.note().text, "Eins\n\n\u{a0}\n");
}

#[test]
fn writing_in_a_table_moves_from_cell_to_cell() {
    let text = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let mut b = writing("write-table", text, 27);
    assert_eq!(b.note().writing.shown(), "1");
    typed(&mut b, "0");
    assert_eq!(b.note().text, "| A | B |\n| --- | --- |\n| 10 | 2 |\n");
    keys(&mut b, &[Key::Tab]);
    assert_eq!(b.note().writing.shown(), "2");
    typed(&mut b, "|3");
    assert_eq!(b.note().text, "| A | B |\n| --- | --- |\n| 10 | 2\\|3 |\n");
    // Tab after the last cell adds a row.
    keys(&mut b, &[Key::Tab]);
    typed(&mut b, "x");
    assert_eq!(
        b.note().text,
        "| A | B |\n| --- | --- |\n| 10 | 2\\|3 |\n| x |  |\n"
    );
}

#[test]
#[ignore]
fn writing_snapshot() {
    let text = include_str!("../../claude/beispiele/markdown/Beispiel Markdown.md");
    let mut b = Bench::new("markdown-schreiben-direkt", true);
    b.app.cfg.settings.dark_mode = 1;
    b.app.cfg.settings.markdown_view = "write".into();
    b.file("Vorlesung 3.md", text);
    b.app.lib.scan();
    b.app.open_wait(&b.data.join("Vorlesung 3.md"));
    let ctx = b.ctx.clone();
    // The cursor in the first paragraph, after "hervorheben**".
    let text = b.note().text.clone();
    let at = text.find("hervorheben**").unwrap() + "hervorheben**".len();
    let at = text[..at].chars().count();
    b.note().select(&ctx, at..at);
    b.note().focus = Some(Focus::Text);
    b.picture("markdown-schreiben-direkt", None);
}

#[test]
#[ignore]
fn writing_menu_and_selection_snapshots() {
    let text = "# Plan\n\nErste Zeile.\n\n| Thema | Wer |\n| --- | --- |\n| Alpha | Beta |\n\nZweite Zeile.\n";
    let open = |name: &str| {
        let mut b = Bench::new(name, true);
        b.app.cfg.settings.dark_mode = 1;
        b.app.cfg.settings.markdown_view = "write".into();
        b.size = vec2(960.0, 560.0);
        b.file("Notiz.md", text);
        b.app.lib.scan();
        b.app.open_wait(&b.data.join("Notiz.md"));
        let ctx = b.ctx.clone();
        b.note().select(&ctx, 8..8);
        b.note().focus = Some(Focus::Text);
        b
    };
    // Where the cell is, from a run of its own (the picture needs a fresh window).
    let mut probe = open("markdown-probe");
    probe.run(vec![]);
    probe.run(vec![]);
    let cell = probe.at("Beta");
    let mut b = open("markdown-tabellenmenue");
    b.picture_after(
        "markdown-tabellenmenue",
        Some(cell),
        egui::PointerButton::Secondary,
    );
    let mut b = open("markdown-bloecke-markiert");
    b.note().writing.selected = Some((1, 2));
    b.picture("markdown-bloecke-markiert", None);
}

#[test]
#[ignore]
fn slash_menu_snapshot() {
    let mut b = Bench::new("markdown-slash", true);
    b.app.cfg.settings.dark_mode = 1;
    b.app.cfg.settings.markdown_view = "edit".into();
    b.size = vec2(960.0, 640.0);
    let text = "# Einkauf\n\nFür das Wochenende:\n\n/";
    b.file("Notiz.md", text);
    b.app.lib.scan();
    b.app.open_wait(&b.data.join("Notiz.md"));
    let ctx = b.ctx.clone();
    let end = text.chars().count();
    b.note().select(&ctx, end..end);
    b.note().focus = Some(Focus::Text);
    b.picture("markdown-slash", None);
}

#[test]
fn a_note_outside_the_library_is_edited_in_place() {
    let mut b = Bench::new("place", true);
    let path = b.root.join("README.markdown");
    std::fs::write(&path, "Text").unwrap();
    b.app.open_wait(&path);
    b.run(vec![]);
    b.type_at(4, "!");
    b.app.save_documents().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Text!");
    assert!(!b.data.join(files::INDEX).exists());
}

#[test]
fn the_section_navigation_stays_next_to_a_note() {
    let mut b = Bench::new("navigation", true);
    b.app.cfg.settings.show_notebook_navigation = true;
    b.file("Plan.md", "# Start\n\nText\n\n## Ziel\n\nMehr");
    b.open("Plan.md");
    b.run(vec![]);
    // Sections on the left; a note has no pages, its outline is in its own bar.
    assert!(b.at("Heft").x < 200.0);
    assert!(b.find("Seite hinzufügen").is_none());
    // To a notebook and back, all within the same navigation.
    b.click("Heft");
    b.app.poll_opening_wait();
    b.run(vec![]);
    assert!(b.app.editor.is_some() && b.app.note.is_none());
    b.run(vec![]);
    b.click("Plan");
    b.app.poll_opening_wait();
    b.run(vec![]);
    assert!(b.app.note.is_some());
    b.run(vec![]);
    // The way to the library is in the subject picker on top of the navigation.
    b.click("Bibliothek öffnen, Fach wechseln");
    b.click("Bibliothek öffnen");
    assert!(!b.app.document_open());
}

#[test]
fn the_settings_open_from_a_note() {
    for ribbon in [true, false] {
        let mut b = Bench::new(&format!("settings-{ribbon}"), ribbon);
        b.file("Plan.md", "Text");
        b.open("Plan.md");
        b.run(vec![]);
        b.click("Einstellungen");
        assert!(b.app.settings_open);
        assert!(b.app.note.is_some(), "the note stays open behind them");
    }
}

#[test]
fn the_plus_creates_the_default_and_offers_the_rest() {
    let count = |b: &Bench| std::fs::read_dir(&b.data).unwrap().count();
    let mut b = Bench::new("plus", true);
    b.open("nb1.kritzel");
    b.run(vec![]);
    let before = count(&b);
    let plus = b.at("Neu");
    // Right click: only the menu.
    b.press(plus, egui::PointerButton::Secondary);
    assert_eq!(count(&b), before);
    b.click("Markdown-Notiz");
    b.app.poll_opening_wait();
    b.run(vec![]);
    assert!(b.app.note.is_some());
    b.run(vec![]);
    assert!(
        b.find("Notizbuch mit Papierseiten").is_none(),
        "menu closed"
    );

    // Resting on it opens the menu too, leaving closes it again.
    let plus = b.at("Neu");
    b.run(vec![egui::Event::PointerMoved(plus)]);
    assert!(b.find("Notizbuch mit Papierseiten").is_none());
    for _ in 0..80 {
        b.run(vec![egui::Event::PointerMoved(plus)]);
    }
    assert!(
        b.find("Notizbuch mit Papierseiten").is_some(),
        "menu after resting"
    );
    let away = pos2(900.0, 700.0);
    for _ in 0..80 {
        b.run(vec![egui::Event::PointerMoved(away)]);
    }
    assert!(
        b.find("Notizbuch mit Papierseiten").is_none(),
        "menu after leaving"
    );

    // The plain click creates what the settings say.
    b.app.cfg.settings.new_notes_endless = true;
    b.press(b.at("Neu"), egui::PointerButton::Primary);
    b.app.poll_opening_wait();
    b.run(vec![]);
    let page = &b.app.editor.as_ref().unwrap().file.meta.pages[0];
    assert_eq!(page.endless, Some(true));
}

/// The menus for everything new and the navigation next to a note, as [`markdown_snapshots`].
#[test]
#[ignore]
fn new_menu_snapshots() {
    use egui::PointerButton::{Primary, Secondary};
    let text = include_str!("../../claude/beispiele/markdown/Beispiel Markdown.md");
    crate::i18n::set(crate::i18n::Lang::EN);
    for (name, ribbon, open, click) in [
        ("neu-bibliothek", true, "", Some(("New", Primary))),
        ("neu-plus", true, "nb1.kritzel", Some(("New", Secondary))),
        ("neu-fach", true, "nb1.kritzel", Some(("", Primary))),
        (
            "neu-klassisch",
            false,
            "nb1.kritzel",
            Some(("Open or create a notebook", Secondary)),
        ),
        ("neu-navigation", true, "Vorlesung 3.md", None),
        (
            "neu-navigation-plus",
            true,
            "Vorlesung 3.md",
            Some(("New", Primary)),
        ),
    ] {
        let scene = || {
            let mut b = Bench::new(name, ribbon);
            b.app.cfg.settings.language = "en".into();
            b.app.cfg.settings.dark_mode = 2;
            b.app.cfg.settings.new_notes_endless = true;
            b.app.cfg.settings.show_notebook_navigation = name.starts_with("neu-navigation");
            b.file("Vorlesung 3.md", text);
            b.file("Einkauf.md", "- [x] Milch\n- [ ] Brot");
            b.app.lib.scan();
            if !open.is_empty() {
                b.app.open_wait(&b.data.join(open));
            }
            b
        };
        // A first window only to find the button: its textures never reach the picture.
        let at = click.map(|(label, _)| {
            let mut b = scene();
            for _ in 0..4 {
                b.run(vec![]);
            }
            if label.is_empty() {
                pos2(60.0, 20.0)
            } else {
                b.at(label)
            }
        });
        scene().picture_after(name, at, click.map_or(Primary, |(_, button)| button));
    }
    crate::i18n::set(crate::i18n::Lang::DE);
}

/// Visual check: `cargo test -p kritzel-desktop --lib markdown_snapshots -- --ignored`, images in `qa_render::dir()`.
#[test]
#[ignore]
fn markdown_snapshots() {
    let text = include_str!("../../claude/beispiele/markdown/Beispiel Markdown.md");
    for (name, ribbon, dark, mode, size) in [
        ("markdown-beides", true, false, "both", vec2(1280.0, 800.0)),
        (
            "markdown-beides-dunkel",
            true,
            true,
            "both",
            vec2(1280.0, 800.0),
        ),
        ("markdown-lesen", false, false, "read", vec2(960.0, 1200.0)),
        (
            "markdown-schreiben-schmal",
            false,
            true,
            "edit",
            vec2(480.0, 800.0),
        ),
        ("markdown-bibliothek", false, false, "", vec2(960.0, 640.0)),
    ] {
        let mut b = Bench::new(name, ribbon);
        b.size = size;
        b.app.cfg.settings.dark_mode = if dark { 2 } else { 1 };
        b.file("Vorlesung 3.md", text);
        b.file("Einkauf.md", "- [x] Milch\n- [ ] Brot\n- [ ] Käse");
        b.app.lib.scan();
        if !mode.is_empty() {
            b.app.cfg.settings.markdown_view = mode.into();
            b.app.open_wait(&b.data.join("Vorlesung 3.md"));
        }
        b.picture(name, None);
    }
}

fn note_file(path: &Path) -> host::PickedFile {
    host::PickedFile {
        name: file_name(path),
        bytes: std::fs::read(path).unwrap(),
        path: Some(path.to_path_buf()),
    }
}

impl Bench {
    fn editor(&mut self) -> &mut crate::editor::Editor {
        self.app.editor.as_mut().expect("notebook on screen")
    }

    /// Texts of all cards in the notebook.
    fn cards(&mut self) -> Vec<kritzel_core::markdown_card::NoteLink> {
        use kritzel_core::{markdown_card as card, model::Element};
        let pages = self.editor().file.pages.values();
        pages
            .flat_map(|page| &page.elements)
            .filter_map(|e| match e {
                Element::Image(image) => card::link_of(image),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_card_is_written_right_on_the_page() {
    let mut b = Bench::new("inline", true);
    let path = b.file("Plan.md", "# Start");
    b.open("nb1.kritzel");
    b.editor().import_note(note_file(&path)).unwrap();
    b.run(vec![]);
    let (id, _) = b.editor().selected_note_card().unwrap();
    b.editor().edit_note_card(&id).unwrap();
    b.run(vec![]);
    b.run(vec![]);
    // Typing goes to the end of the text, the tools float next to the card.
    b.run(vec![egui::Event::Text("!".into())]);
    b.key(Key::Enter, Modifiers::NONE);
    b.run(vec![egui::Event::Text("- eins".into())]);
    b.key(Key::Enter, Modifiers::NONE);
    b.run(vec![egui::Event::Text("zwei".into())]);
    assert!(b.find("Tabelle").is_some() && b.find("Gerendert").is_some());
    assert_eq!(b.read("Plan.md"), "# Start", "only when the card is left");
    // Rendered and back, still on the page.
    b.click("Gerendert");
    assert!(b.find("Tabelle").is_none(), "no writing tools there");
    // The Ribbon also has a "Text" tool button at the top; click the card's "Text" toggle further down.
    b.press(b.at_most("Text", |p| p.y), egui::PointerButton::Primary);
    b.run(vec![]);
    b.run(vec![egui::Event::Text("?".into())]);
    b.key(Key::Escape, Modifiers::NONE);
    b.run(vec![]);
    assert!(b.find("Gerendert").is_none());
    let text = "# Start!\n- eins\n- zwei?";
    assert_eq!(b.read("Plan.md"), text);
    assert_eq!(b.cards()[0].text, text);
}

#[test]
fn a_new_card_stays_where_it_was_written() {
    use kritzel_core::model::Element;
    let mut b = Bench::new("inline-new", true);
    b.open("nb1.kritzel");
    b.run(vec![]);
    // Nothing written: nothing on the page, nothing to undo.
    b.editor().new_note_card();
    b.run(vec![]);
    b.run(vec![]);
    let beside = pos2(1100.0, 600.0);
    b.press(beside, egui::PointerButton::Primary);
    assert!(b.cards().is_empty());
    assert!(!b.editor().editing_open());

    // The click left the insertion mark: the next card starts there.
    b.editor().new_note_card();
    b.run(vec![]);
    b.run(vec![]);
    let place = b.editor().note_edit_rect().unwrap();
    assert!((place.top() - beside.y).abs() < 2.0, "{place:?}");
    assert!(place.left() < beside.x, "moved to fit on the paper");
    b.run(vec![egui::Event::Text("Hallo".into())]);
    // A press beside the card ends it, like a text box.
    b.press(beside - vec2(200.0, 200.0), egui::PointerButton::Primary);
    assert_eq!(b.cards()[0].text, "Hallo");
    let ed = b.editor();
    let canvas = ed.canvas_area().unwrap();
    let elements = ed.file.pages.values().flat_map(|page| &page.elements);
    let mut images = elements.filter_map(|e| match e {
        Element::Image(image) => Some(image.clone()),
        _ => None,
    });
    let image = images.next().expect("card");
    let corner = ed.page_to_screen(canvas, image.x, image.y);
    assert!((corner - place.min).length() < 1.0, "{corner:?} {place:?}");
}

#[test]
fn the_page_follows_a_card_that_grows_out_of_sight() {
    let mut b = Bench::new("inline-follow", true);
    b.open("nb1.kritzel");
    b.run(vec![]);
    b.editor().new_note_card();
    b.run(vec![]);
    b.run(vec![]);
    let canvas = b.editor().canvas_area().unwrap();
    for i in 0..60 {
        b.run(vec![egui::Event::Text(format!("Zeile {i}"))]);
        b.key(Key::Enter, Modifiers::NONE);
    }
    b.run(vec![]);
    let card = b.editor().note_edit_rect().unwrap();
    assert!(card.height() > canvas.height(), "{card:?}");
    assert!(card.top() < canvas.top(), "{card:?}");
    assert!(
        card.bottom() < canvas.bottom(),
        "the last line is on screen: {card:?}"
    );
}

#[test]
fn a_file_changed_meanwhile_is_never_overwritten_by_a_card() {
    let mut b = Bench::new("inline-conflict", true);
    let path = b.file("Plan.md", "eins");
    b.open("nb1.kritzel");
    b.editor().import_note(note_file(&path)).unwrap();
    let (id, _) = b.editor().selected_note_card().unwrap();
    b.editor().edit_note_card(&id).unwrap();
    b.run(vec![]);
    b.run(vec![]);
    b.run(vec![egui::Event::Text(" zwei".into())]);
    b.file("Plan.md", "fremd");
    // "Fertig" keeps the card open and asks.
    b.click("Fertig (Esc)");
    assert!(b.find("Datei überschreiben").is_some());
    assert_eq!(b.read("Plan.md"), "fremd");
    // Leaving the page without an answer keeps both texts.
    b.app.save_documents().unwrap();
    assert_eq!(b.read("Plan.md"), "fremd");
    let card = &b.cards()[0];
    assert_eq!(card.text, "eins zwei");
    assert!(card.ahead);
}

impl Bench {
    /// Presses at `at`, moves to `to` in steps and lets go there.
    fn drag(&mut self, at: egui::Pos2, to: egui::Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.run(vec![egui::Event::PointerMoved(at), button(at, true)]);
        for step in 1..=8 {
            let pos = at + (to - at) * step as f32 / 8.0;
            self.run(vec![egui::Event::PointerMoved(pos)]);
        }
        self.run(vec![button(to, false)]);
        self.run(vec![]);
    }

    fn type_text(&mut self, text: &str) {
        self.run(vec![egui::Event::Text(text.into())]);
        self.key(Key::Enter, Modifiers::NONE);
        self.run(vec![]);
    }
}

#[test]
fn the_sections_are_named_sorted_and_cleared_in_place() {
    let mut b = Bench::new("sections", true);
    b.app.cfg.settings.show_notebook_navigation = true;
    for (id, title) in [("nb2", "Zwei"), ("nb3", "Drei")] {
        let file = kritzel_core::notebook_new::create(
            &kritzel_core::notebook_new::NewNotebook {
                title,
                ..Default::default()
            },
            id,
            2,
        )
        .unwrap();
        host::save_notebook(&file, &b.data.join(format!("{id}.kritzel"))).unwrap();
    }
    b.open("nb1.kritzel");
    b.run(vec![]);
    b.run(vec![]);
    // Rename: right click, "Umbenennen", type, Enter. No dialog.
    b.press(b.at("Zwei"), egui::PointerButton::Secondary);
    b.click("Umbenennen");
    b.type_text("Physik");
    assert_eq!(
        b.app.lib.title_of(&b.data.join("nb2.kritzel")),
        Some("Physik")
    );
    // Sorting: "Drei" dragged above "Heft".
    let (from, to) = (b.at("Drei"), b.at("Heft") - vec2(0.0, 10.0));
    b.drag(from, to);
    b.run(vec![]);
    // The rows themselves, not the tooltip that names the row under the pointer.
    let row = |b: &Bench, title: &str| {
        let ys = b.labels.iter().filter(|(text, _)| text == title);
        ys.map(|(_, rect)| rect.center().y).fold(f32::MAX, f32::min)
    };
    let rows = ["Drei", "Heft", "Physik"].map(|title| row(&b, title));
    assert!(rows[0] < rows[1] && rows[1] < rows[2], "{rows:?}");
    // A new group is named in its row too.
    b.press(b.at("Neu"), egui::PointerButton::Primary);
    b.click("Neue Gruppe");
    b.type_text("Übungen");
    assert!(b.app.lib.has_folder("Übungen"));
    assert!(b.find("Übungen").is_some());
    // Into the trash from the menu of its row.
    b.press(b.at("Physik"), egui::PointerButton::Secondary);
    b.click("In den Papierkorb");
    b.run(vec![]);
    assert!(b.find("Physik").is_none());
}

#[test]
fn pages_are_added_named_moved_and_deleted_in_the_list() {
    let mut b = Bench::new("pages", true);
    b.app.cfg.settings.show_notebook_navigation = true;
    b.open("nb1.kritzel");
    b.run(vec![]);
    b.click("Seite hinzufügen");
    b.type_text("Zusammenfassung");
    let titles = |b: &mut Bench| -> Vec<String> {
        let pages = &b.editor().file.meta.pages;
        pages
            .iter()
            .map(|p| p.title().unwrap_or("-").to_owned())
            .collect()
    };
    assert_eq!(titles(&mut b), ["-", "Zusammenfassung"]);
    let (from, to) = (b.at("Zusammenfassung"), b.at("Seite 1") - vec2(0.0, 10.0));
    b.drag(from, to);
    assert_eq!(titles(&mut b), ["Zusammenfassung", "-"]);
    // Deleting asks nothing; undo brings the page back.
    b.press(b.at("Zusammenfassung"), egui::PointerButton::Secondary);
    b.click("Seite löschen");
    assert_eq!(titles(&mut b), ["-"]);
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(titles(&mut b).len(), 2);
    // The list of pages can be put away.
    b.click("Seitenliste ausblenden");
    b.run(vec![]);
    assert!(b.find("Seite hinzufügen").is_none());
    assert!(!b.app.cfg.settings.navigation_pages);
}

#[test]
fn add_page_kind_menu_and_subpage_nesting_work_in_navigation() {
    let mut b = Bench::new("page-kind", true);
    b.app.cfg.settings.show_notebook_navigation = true;
    b.open("nb1.kritzel");
    b.run(vec![]);
    // Choose a squared page from the split-button dropdown.
    b.click("Seitenart wählen");
    b.click("Kariert");
    b.type_text("Rechnung");
    assert_eq!(b.editor().file.meta.pages[1].tpl, "GRID");
    assert_eq!(b.editor().file.meta.pages[1].title(), Some("Rechnung"));
    // Add a subpage from the same menu: it offers the same kinds in a side menu.
    b.click("Seitenart wählen");
    b.click("Unterseite hinzufügen");
    let dotted = b.at_most("Gepunktet", |p| p.x);
    b.press(dotted, egui::PointerButton::Primary);
    b.type_text("Nebenrechnung");
    assert_eq!(b.editor().file.meta.pages[2].navigation_depth(), 1);
    assert_eq!(b.editor().file.meta.pages[2].tpl, "DOTS");
    assert_eq!(b.editor().file.meta.pages[2].title(), Some("Nebenrechnung"));
    // Outdent via context menu.
    b.press(b.at("Nebenrechnung"), egui::PointerButton::Secondary);
    b.click("Eine Ebene höher");
    assert_eq!(b.editor().file.meta.pages[2].navigation_depth(), 0);
    // Drag onto the middle of "Seite 1" to nest as a subpage.
    let (from, to) = (b.at("Nebenrechnung"), b.at("Seite 1"));
    b.drag(from, to);
    assert_eq!(b.editor().file.meta.pages[1].title(), Some("Nebenrechnung"));
    assert_eq!(b.editor().file.meta.pages[1].navigation_depth(), 1);
}

/// User wish 2026-12-17: one page-kind menu everywhere (also for subpages and "Neue Seite darunter"), and a page
/// list behind the "1 / 4" pill that jumps to a page and adds one.
#[test]
fn page_list_and_page_kind_menus_work_alike_everywhere() {
    let mut b = Bench::new("page-list", true);
    b.app.cfg.settings.show_notebook_navigation = true;
    b.open("nb1.kritzel");
    b.run(vec![]);
    let pages = |b: &mut Bench| -> Vec<(Option<String>, String, Option<bool>, usize)> {
        b.editor()
            .file
            .meta
            .pages
            .iter()
            .map(|p| {
                (
                    p.title().map(str::to_owned),
                    p.tpl.clone(),
                    p.endless,
                    p.navigation_depth(),
                )
            })
            .collect()
    };
    // An endless dotted page from the paper notebook: the endless section comes second.
    b.click("Seitenart wählen");
    let endless_dots = b.at_most("Gepunktet", |p| p.y);
    b.press(endless_dots, egui::PointerButton::Primary);
    b.type_text("Tafel");
    assert_eq!(
        pages(&mut b)[1],
        (Some("Tafel".into()), "DOTS".into(), Some(true), 0)
    );
    assert_eq!(b.editor().current_page_index(), 1);

    // The pill opens the list; a row jumps to its page.
    b.click("Seitenliste");
    b.press(b.at_most("Seite 1", |p| p.x), egui::PointerButton::Primary);
    assert_eq!(b.editor().current_page_index(), 0);
    assert!(
        b.find("Seiten (2)").is_none(),
        "the list closes after a choice"
    );

    // Adding from the list: a squared paper page after the current one (the paper section is the upper one).
    b.click("Seitenliste");
    // The menu is measured in an invisible first frame; click where it then stands.
    b.run(vec![]);
    b.press(
        b.at_most("Seite hinzufügen", |p| p.x),
        egui::PointerButton::Primary,
    );
    b.press(b.at_most("Kariert", |p| -p.y), egui::PointerButton::Primary);
    let now = pages(&mut b);
    assert_eq!(now[1], (None, "GRID".into(), None, 0));
    assert_eq!(now[2].0.as_deref(), Some("Tafel"));
    assert_eq!(b.editor().current_page_index(), 1);
    b.editor().file.meta.pages[1].set_title("Rechnung");
    b.run(vec![]);

    // A subpage under "Rechnung", then "Neue Seite darunter" of "Rechnung" lands behind its subpage.
    b.click("Seitenart wählen");
    b.click("Unterseite hinzufügen");
    b.press(
        b.at_most("Wie diese Seite", |p| p.x),
        egui::PointerButton::Primary,
    );
    b.type_text("Nebenrechnung");
    b.press(b.at("Rechnung"), egui::PointerButton::Secondary);
    b.click("Neue Seite darunter");
    b.press(b.at_most("Liniert", |p| p.x), egui::PointerButton::Primary);
    b.type_text("Danach");
    let titles: Vec<_> = pages(&mut b).into_iter().map(|p| (p.0, p.3)).collect();
    assert_eq!(
        titles,
        [
            (None, 0),
            (Some("Rechnung".into()), 0),
            (Some("Nebenrechnung".into()), 1),
            (Some("Danach".into()), 0),
            (Some("Tafel".into()), 0),
        ]
    );
    assert_eq!(pages(&mut b)[3].1, "LINED");
}

/// `claude/beispiele/seiten/Beispiel Seiten.kritzel`: paper and endless pages mixed, with a subpage, to try the page
/// list ("1 / 5" pill, ribbon "Seiten", tab menu) and the page-kind menus.
#[test]
#[ignore]
fn example_notebook_pages() {
    use crate::editor::{PageKind, PagePlace};
    let mut b = Bench::new("beispiel-seiten", true);
    b.open("nb1.kritzel");
    let add = |b: &mut Bench, reference: usize, place, kind, title: &str| {
        let at = b.editor().add_page_at(reference, place, kind).unwrap();
        b.editor().file.meta.pages[at].set_title(title);
        at
    };
    let tpl = |endless, template| PageKind::Template { endless, template };
    b.editor().file.meta.pages[0].set_title("Einleitung");
    let regression = add(
        &mut b,
        0,
        PagePlace::After,
        tpl(false, "GRID"),
        "Regression",
    );
    add(
        &mut b,
        regression,
        PagePlace::Sub,
        tpl(false, "LINED"),
        "Beispiel Einkommen",
    );
    let board = add(
        &mut b,
        regression,
        PagePlace::After,
        tpl(true, "DOTS"),
        "Tafel",
    );
    add(
        &mut b,
        board,
        PagePlace::After,
        tpl(false, "LINED"),
        "Übungen",
    );
    let ed = b.editor();
    ed.file.meta.id = "beispiel-seiten".into();
    ed.file.meta.title = "Beispiel Seiten".into();
    ed.file.meta.folder.clear();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/seiten");
    std::fs::create_dir_all(&directory).unwrap();
    host::save_notebook(&ed.file, &directory.join("Beispiel Seiten.kritzel")).unwrap();
}

/// Pictures of the page list and the page-kind menus (`target/onenote-qa/seiten-*.png`).
#[test]
#[ignore]
fn page_menus_snapshot() {
    use crate::editor::{PageKind, PagePlace};
    let mut b = Bench::new("seiten-bilder", true);
    b.capture = true;
    b.app.cfg.settings.dark_mode = 1;
    b.app.cfg.settings.show_notebook_navigation = true;
    b.open("nb1.kritzel");
    let add = |b: &mut Bench, place, kind, title: &str| {
        let ed = b.editor();
        let here = ed.current_page_index();
        let at = ed.add_page_at(here, place, kind).unwrap();
        ed.file.meta.pages[at].set_title(title);
    };
    b.editor().file.meta.pages[0].set_title("Einleitung");
    let tpl = |endless, template| PageKind::Template { endless, template };
    add(&mut b, PagePlace::After, tpl(false, "GRID"), "Regression");
    add(
        &mut b,
        PagePlace::Sub,
        tpl(false, "GRID"),
        "Beispiel Einkommen",
    );
    b.editor()
        .run_page_list_choice(crate::editor::PageListChoice::Open(1));
    add(&mut b, PagePlace::After, tpl(true, "DOTS"), "Tafel");
    add(&mut b, PagePlace::After, tpl(false, "LINED"), "Übungen");
    let tafel = b
        .editor()
        .file
        .meta
        .pages
        .iter()
        .position(|p| p.title() == Some("Tafel"))
        .unwrap();
    b.app.cfg.settings.show_notebook_navigation = false;
    b.editor()
        .run_page_list_choice(crate::editor::PageListChoice::Open(tafel));
    b.settle();
    // 1. The "1 / 5" pill opens the page list.
    let pill = b.at("Seitenliste");
    b.picture("seiten-1-liste", Some(pill));
    b.run(vec![]);
    // 2. "Seite hinzufügen ›" in the list unfolds the page-kind menu.
    let add_row = b.at_most("Seite hinzufügen", |p| p.x);
    b.picture("seiten-2-liste-hinzufuegen", Some(add_row));
    b.run(vec![]);
    b.key(Key::Escape, Modifiers::NONE);
    b.key(Key::Escape, Modifiers::NONE);
    // 3. Ribbon section "Seite" on the endless page: "Seiten" and "Neue Seite".
    b.click("Seite");
    b.settle();
    let new_page = b.at("Neue Seite");
    b.picture("seiten-3-ribbon-neue-seite", Some(new_page));
    b.run(vec![]);
    b.key(Key::Escape, Modifiers::NONE);
    b.key(Key::Escape, Modifiers::NONE);
    // 4. The page navigation: "Neue Seite darunter" of a page.
    b.app.cfg.settings.show_notebook_navigation = true;
    b.settle();
    let row = b.at("Regression");
    b.press(row, egui::PointerButton::Secondary);
    let below = b.at_most("Neue Seite darunter", |p| p.x);
    b.picture("seiten-4-navigation-darunter", Some(below));
}

/// User wish 2026-12-13: in the navigation layout the header starts with the navigation switch, undo, redo and the
/// ribbon sections; the subject picker (with the way to the library) sits on top of the navigation instead.
#[test]
fn navigation_header_holds_history_and_sections_and_the_navigation_the_subject_picker() {
    let mut b = Bench::new("nav-head", true);
    b.app.cfg.settings.show_notebook_navigation = true;
    b.app.cfg.settings.navigation_pages = true;
    b.app.open_wait(&b.data.join("nb1.kritzel"));
    b.settle();
    let head = crate::notebook_tabs::HEAD_HEIGHT;
    let sections = b.at("Zeichnen");
    assert!(sections.x < 300.0 && sections.y < head, "{sections:?}");
    let picker = b.at("Bibliothek öffnen, Fach wechseln");
    assert!(picker.y > head && picker.x < 200.0, "{picker:?}");

    // The undo button at the left edge of the header undoes like Ctrl+Z.
    let pages = |b: &mut Bench| b.editor().file.meta.pages.len();
    let before = pages(&mut b);
    b.click("Seite hinzufügen");
    assert_eq!(pages(&mut b), before + 1);
    let undo = b.at("Rückgängig");
    let toggle = b.at("Navigation ausblenden");
    assert!(
        toggle.x < undo.x && undo.x < 120.0 && undo.y < head,
        "{toggle:?} {undo:?}"
    );
    b.press(undo, egui::PointerButton::Primary);
    assert_eq!(pages(&mut b), before);
    // The ribbon leaves undo out; it is in the header.
    assert!(b.app.editor.as_ref().unwrap().history_in_head);

    // The subject picker leads to the library.
    b.press(picker, egui::PointerButton::Primary);
    b.click("Bibliothek öffnen");
    b.settle();
    assert!(b.app.editor.is_none());
}

/// User feedback 2026-12-13: the cloud, subject and Git dialogs open over the settings page; it stays open behind
/// them instead of jumping back into the notebook, and Escape closes only the dialog.
#[test]
fn dialogs_from_the_settings_open_over_the_settings_page() {
    let mut b = Bench::new("settings-dialogs", true);
    b.app.open_wait(&b.data.join("nb1.kritzel"));
    b.app.settings_open = true;
    b.app.settings_section = 5;
    b.settle();
    // A new window is laid out invisibly in its first frame.
    b.run(vec![]);
    b.run(vec![]);
    b.click("Ablagen verwalten …");
    assert!(b.app.settings_open && b.app.locations_ui.open);
    b.key(Key::Escape, Modifiers::NONE);
    assert!(b.app.settings_open && !b.app.locations_ui.open);
    // The closed dialog's backdrop still takes the next frame's input.
    b.run(vec![]);
    let cloud = b
        .find("Einrichten …")
        .or_else(|| b.find("Verwalten …"))
        .unwrap();
    b.press(cloud, egui::PointerButton::Primary);
    assert!(b.app.settings_open && b.app.onedrive.open);
    b.key(Key::Escape, Modifiers::NONE);
    assert!(b.app.settings_open && !b.app.onedrive.open);
}

/// Pictures of the dialogs from the "Ablage und Sicherung" settings, as [`markdown_snapshots`].
#[test]
#[ignore]
fn storage_dialog_snapshots() {
    for (name, label) in [
        ("einst-ablage", None),
        ("einst-cloud", Some("Einrichten …")),
        ("einst-faecher", Some("Ablagen verwalten …")),
        ("einst-git", Some("Klonen …")),
        ("einst-cloud-nextcloud", Some("Einrichten …##nextcloud")),
    ] {
        let scene = || {
            let mut b = Bench::new(name, true);
            b.app.cfg.settings.dark_mode = 2;
            b.app.open_wait(&b.data.join("nb1.kritzel"));
            b.app.settings_open = true;
            b.app.settings_section = 5;
            b
        };
        let at = label.map(|label| {
            let mut b = scene();
            b.settle();
            b.run(vec![]);
            b.run(vec![]);
            b.at(label.split_once("##").map_or(label, |(label, _)| label))
        });
        let mut b = scene();
        if label.is_some_and(|l| l.ends_with("##nextcloud")) {
            b.app.onedrive.choose_nextcloud_for_test();
        }
        b.picture(name, at);
    }
}

/// The section navigation with its menus, as [`markdown_snapshots`].
#[test]
#[ignore]
fn navigation_snapshots() {
    use egui::PointerButton::Secondary;
    crate::i18n::set(crate::i18n::Lang::EN);
    for (name, open, click, pages) in [
        ("nav-heft", "nb1.kritzel", None, true),
        ("nav-abschnitt-menue", "nb1.kritzel", Some("Physik"), true),
        ("nav-seiten-menue", "nb1.kritzel", Some("Page 1"), true),
        ("nav-ohne-seiten", "nb1.kritzel", None, false),
        ("nav-notiz", "Plan.md", None, true),
    ] {
        let scene = || {
            let mut b = Bench::new(name, true);
            b.app.cfg.settings.language = "en".into();
            b.app.cfg.settings.dark_mode = 2;
            b.app.cfg.settings.show_notebook_navigation = true;
            b.app.cfg.settings.navigation_pages = pages;
            for (id, title, folder) in [("nb2", "Physik", ""), ("nb3", "Analysis", "Mathe")] {
                let mut file = kritzel_core::notebook_new::create(
                    &kritzel_core::notebook_new::NewNotebook {
                        title,
                        folder,
                        ..Default::default()
                    },
                    id,
                    2,
                )
                .unwrap();
                file.meta.extra.insert("tabColor".into(), "#2e7d32".into());
                host::save_notebook(&file, &b.data.join(format!("{id}.kritzel"))).unwrap();
            }
            b.file("Plan.md", "# Plan\n\n- [ ] eins");
            b.app.lib.scan();
            b.app.open_wait(&b.data.join(open));
            b
        };
        let at = click.map(|label| {
            let mut b = scene();
            for _ in 0..4 {
                b.run(vec![]);
            }
            b.at(label)
        });
        scene().picture_after(name, at, Secondary);
    }
    crate::i18n::set(crate::i18n::Lang::DE);
}

/// The shapes menu with all its groups in view, as [`markdown_snapshots`].
#[test]
#[ignore]
fn shape_menu_snapshot() {
    for (name, dark) in [("formen-menue", true), ("formen-menue-hell", false)] {
        let scene = || {
            let mut b = Bench::new(name, true);
            b.app.cfg.settings.dark_mode = if dark { 2 } else { 1 };
            b.app.open_wait(&b.data.join("nb1.kritzel"));
            b
        };
        let mut probe = scene();
        for _ in 0..4 {
            probe.run(vec![]);
        }
        let at = probe.at("Formen");
        scene().picture(name, Some(at));
    }
}

#[test]
fn a_lifted_finger_leaves_no_hovering_pointer() {
    let mut touches = std::collections::HashSet::new();
    let touch = |id, phase| egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos: pos2(20.0, 20.0),
        force: None,
    };
    let mut raw = egui::RawInput {
        events: vec![
            touch(1, egui::TouchPhase::Start),
            touch(2, egui::TouchPhase::Start),
        ],
        ..Default::default()
    };
    crate::forget_lifted_fingers(&mut touches, &mut raw);
    raw.events = vec![touch(1, egui::TouchPhase::End)];
    crate::forget_lifted_fingers(&mut touches, &mut raw);
    assert!(
        !raw.events.contains(&egui::Event::PointerGone),
        "one finger is still down"
    );
    raw.events = vec![touch(2, egui::TouchPhase::End)];
    crate::forget_lifted_fingers(&mut touches, &mut raw);
    assert_eq!(raw.events.last(), Some(&egui::Event::PointerGone));
}

/// Nothing may draw again and again while nothing moves: it costs battery and gets in the way of the pen.
#[test]
fn no_view_repaints_by_itself() {
    let quiet = |b: &mut Bench, what: &str| {
        // Opening, animations and background jobs (card layout, saving) may need some frames, and on a slow CI
        // runner some real time: wait until a frame asks for no early repaint (at most 3 s). A view that repaints
        // all the time never gets there and fails below all the same.
        // Background jobs (card layout, saving) do not ask for frames while they run and ask for one or two when
        // they finish, so a single quiet frame is not enough: wait for 30 quiet frames in a row (about 150 ms).
        let start = std::time::Instant::now();
        let mut calm = 0;
        for i in 0.. {
            b.run(vec![]);
            calm = if b.next >= Duration::from_millis(100) {
                calm + 1
            } else {
                0
            };
            if (i >= 60 && calm >= 30) || start.elapsed() > Duration::from_secs(3) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut delays = Vec::new();
        for _ in 0..10 {
            b.run(vec![]);
            delays.push(b.next);
        }
        // The blinking cursor of a text field takes about half a second.
        let busy = delays.iter().filter(|d| **d < Duration::from_millis(100));
        assert!(busy.count() <= 1, "{what}: {delays:?}");
    };
    for ribbon in [true, false] {
        let mut b = Bench::new(&format!("quiet-{ribbon}"), ribbon);
        b.app.cfg.settings.show_notebook_navigation = true;
        let path = b.file("Plan.md", "# Start\n\n- [ ] eins");
        b.app.lib.scan();
        quiet(&mut b, "library");
        b.open("Plan.md");
        quiet(&mut b, "note");
        b.open("nb1.kritzel");
        quiet(&mut b, "notebook");
        b.editor().import_note(note_file(&path)).unwrap();
        quiet(&mut b, "selected card");
        let (id, _) = b.editor().selected_note_card().unwrap();
        b.editor().edit_note_card(&id).unwrap();
        quiet(&mut b, "card being written");
        b.key(Key::Escape, Modifiers::NONE);
        if ribbon {
            b.app.cfg.settings.show_notebook_navigation = false;
            b.run(vec![]);
            b.run(vec![]);
            let plus = b.at("Neu");
            b.press(plus, egui::PointerButton::Secondary);
            quiet(&mut b, "menu of the plus");
        }
    }
}

/// Cards on a page, written in place, and the list of notes, as [`markdown_snapshots`].
#[test]
#[ignore]
fn note_card_snapshots() {
    let text = include_str!("../../claude/beispiele/markdown/Beispiel Markdown.md");
    for (name, ribbon, dark, what) in [
        ("markdown-karte", true, false, ""),
        ("markdown-karte-text", true, false, "Text"),
        ("markdown-karte-beides", true, true, "Beides"),
        ("markdown-karte-gerendert", false, false, "Gerendert"),
        ("markdown-karte-liste", true, true, "list"),
        ("markdown-karte-neu", false, true, "new"),
    ] {
        let scene = || {
            let mut b = Bench::new(name, ribbon);
            b.app.cfg.settings.dark_mode = if dark { 2 } else { 1 };
            let path = b.file("Vorlesung 3.md", text);
            b.file("Einkauf.md", "- [x] Milch\n- [ ] Brot");
            let data = b.data.clone();
            let file = kritzel_core::archive::KritzelFile::new(
                serde_json::from_value(serde_json::json!({
                    "id": "nb1", "title": "Heft", "folder": "",
                    "pages": [{"id": "p1", "w": 1100, "h": 800, "tpl": "DOTS", "endless": true}]
                }))
                .unwrap(),
            );
            host::save_notebook(&file, &data.join("nb1.kritzel")).unwrap();
            b.app.lib.scan();
            b.app.open_wait(&data.join("nb1.kritzel"));
            let mut notes = b.app.lib.note_list();
            if what == "list" {
                notes.retain(|(title, _, _)| title != "Einkauf");
                for (_, folder, _) in &mut notes {
                    *folder = "Mathematik".into();
                }
                notes.push((
                    "Formelsammlung".into(),
                    "Mathematik".into(),
                    b.file("Formelsammlung.md", text),
                ));
                notes.push((
                    "Mitschrift".into(),
                    "Physik".into(),
                    b.file("Mitschrift.md", text),
                ));
            }
            let ed = b.editor();
            if what != "new" {
                ed.import_note(note_file(&path)).unwrap();
            }
            match what {
                "" => {}
                "list" => ed.show_note_list(notes, "Mathematik"),
                "new" => ed.new_note_card(),
                _ => {
                    let (id, _) = ed.selected_note_card().unwrap();
                    ed.edit_note_card(&id).unwrap();
                }
            }
            b
        };
        let at = matches!(what, "Beides" | "Gerendert").then(|| {
            let mut b = scene();
            for _ in 0..6 {
                b.run(vec![]);
            }
            b.at(what)
        });
        scene().picture(name, at);
    }
}

/// Outline menu and search of the page, as [`markdown_snapshots`].
#[test]
#[ignore]
fn markdown_tool_snapshots() {
    let text = include_str!("../../claude/beispiele/markdown/Beispiel Markdown.md");
    for (name, at) in [
        ("markdown-gliederung", Some(pos2(1186.0, 60.0))),
        ("markdown-suche", None),
    ] {
        let mut b = Bench::new(name, true);
        b.app.cfg.settings.dark_mode = 1;
        b.file("Vorlesung 3.md", text);
        b.app.lib.scan();
        b.app.open_wait(&b.data.join("Vorlesung 3.md"));
        if at.is_none() {
            b.note().find = Some(Find {
                query: "notiz".into(),
                focus: true,
                ..Default::default()
            });
        }
        b.picture(name, at);
    }
}

#[test]
fn toolbar_formats_keep_the_selection_in_the_field() {
    let text = "Hallo, dies ist ein testfeld. Hier will ich bold machen. hier kursiv. usw\n";
    let mut b = writing("write-toolbar-format", text, 30);
    // "Hier will ich bold machen." chosen in the field with Shift+arrows.
    for _ in 0.."Hier will ich bold machen.".len() {
        b.key(Key::ArrowRight, Modifiers::SHIFT);
    }
    let ctx = b.ctx.clone();
    assert_eq!(b.note().selection(&ctx), 30..56);
    // The button takes the focus from the field for a moment; the selection stays on the same text.
    let press = |b: &mut Bench, button: &str, text: &str, selection: Range<usize>| {
        b.click(button);
        let note = b.note();
        assert_eq!(note.text, format!("{text}\n"), "{button}");
        assert_eq!(note.selection(&ctx), selection, "{button}: source");
        assert_eq!(
            note.writing.out.selection,
            Some(selection),
            "{button}: field"
        );
    };
    let plain = "Hallo, dies ist ein testfeld. Hier will ich bold machen. hier kursiv. usw";
    press(
        &mut b,
        "Fett (Strg+B)",
        "Hallo, dies ist ein testfeld. **Hier will ich bold machen.** hier kursiv. usw",
        32..58,
    );
    press(
        &mut b,
        "Kursiv (Strg+I)",
        "Hallo, dies ist ein testfeld. ***Hier will ich bold machen.*** hier kursiv. usw",
        33..59,
    );
    // Pressed again, each format comes off.
    press(
        &mut b,
        "Fett (Strg+B)",
        "Hallo, dies ist ein testfeld. *Hier will ich bold machen.* hier kursiv. usw",
        31..57,
    );
    press(&mut b, "Kursiv (Strg+I)", plain, 30..56);
}
