//! The window a new user sees first: library without notebooks, its header, the cloud and subject dialogs and the first
//! quick note (user report with a screen recording, 2026-12-23).
use super::*;

/// A Kritzel without a single notebook and without a stored cloud account.
fn first_start(name: &str) -> Bench {
    let mut b = Bench::new(name, true);
    std::fs::remove_file(b.data.join("nb1.kritzel")).unwrap();
    b.size = vec2(960.0, 560.0);
    b.app.cfg.settings.dark_mode = 2;
    b.app.lib.scan();
    b.app.onedrive.no_account_for_test();
    b
}

/// Notebook "title" in `folder` of the bench's library.
fn add_notebook(b: &Bench, id: &str, title: &str, folder: &str) {
    let new = kritzel_core::notebook_new::NewNotebook {
        title,
        folder,
        ..Default::default()
    };
    let file = kritzel_core::notebook_new::create(&new, id, 2).unwrap();
    host::save_notebook(&file, &b.data.join(format!("{id}.kritzel"))).unwrap();
}

type Setup = fn(&mut Bench);

/// The states of the start window that are looked at and checked for untranslated text.
fn scenes() -> Vec<(&'static str, Setup)> {
    vec![
        ("start-leer", |_| {}),
        ("start-hell", |b| b.app.cfg.settings.dark_mode = 1),
        ("start-deutsch", |b| {
            crate::i18n::set(crate::i18n::Lang::DE);
            b.app.cfg.settings.language = "de".into();
        }),
        ("start-gross", |b| b.size = vec2(1600.0, 960.0)),
        ("start-schmal", |b| b.size = vec2(480.0, 800.0)),
        ("start-klein", |b| b.size = vec2(800.0, 560.0)),
        ("start-systemrahmen", |b| {
            b.app.cfg.settings.system_frame = true
        }),
        ("start-cloud", |b| b.app.onedrive.open = true),
        ("start-cloud-onedrive", |b| {
            b.app.onedrive.open = true;
            b.settle();
            b.run(vec![]);
            b.click("OneDrive");
        }),
        ("start-faecher", |b| b.app.locations_ui.open = true),
        ("start-faecher-nextcloud", |b| {
            b.app.locations_ui.open = true;
            b.settle();
            b.run(vec![]);
            b.click("From Nextcloud …");
        }),
        ("start-notiz", |b| {
            b.settle();
            let ctx = b.ctx.clone();
            b.app.create(&ctx, crate::new_menu::New::Quick, "", false);
            b.settle();
        }),
        ("start-nur-notiz", |b| {
            add_notebook(b, "e", "Quick note", "Schnelle Notizen");
            b.app.lib.scan();
            b.app.lib.mark_opened("e");
        }),
        ("start-voll", |b| {
            b.size = vec2(960.0, 800.0);
        }),
        ("start-ordner", |b| {
            b.app.lib.browse_folder("Maths/Analysis");
        }),
        ("start-suche", |b| {
            b.settle();
            b.app.lib.open_search("wee");
        }),
        ("start-auswahl", |b| {
            b.settle();
            b.app.lib.select_for_test("Shopping");
        }),
        ("start-papierkorb", |b| b.app.lib.show_trash_for_test()),
        ("start-klassisch-leer", |b| {
            b.app.cfg.settings.one_note_layout = false
        }),
        ("start-touch-cloud-klein", |b| {
            b.size = vec2(480.0, 640.0);
            b.app.onedrive.open = true;
        }),
        ("start-neu-menue", |b| {
            b.settle();
            b.run(vec![]);
            b.click("New");
        }),
        ("start-klassisch", |b| {
            b.app.cfg.settings.one_note_layout = false;
        }),
    ]
}

/// A library with a few notebooks and two of them opened lately.
fn fill(b: &mut Bench) {
    for (id, title, folder) in [
        ("a", "Week 1", "Maths/Analysis"),
        ("b", "Week 2", "Maths/Analysis"),
        ("c", "Lab", "Physics"),
        ("d", "Shopping", ""),
        ("e", "Quick note", "Schnelle Notizen"),
    ] {
        add_notebook(b, id, title, folder);
    }
    b.app.lib.scan();
    b.app.lib.mark_opened("e");
    b.app.lib.mark_opened("a");
}

/// The app in English in the state of this scene.
fn scene(name: &str, setup: Setup, capture: bool) -> Bench {
    crate::i18n::set(crate::i18n::Lang::EN);
    let mut b = first_start(name);
    b.app.cfg.settings.language = "en".into();
    b.capture = capture;
    if [
        "voll",
        "ordner",
        "suche",
        "auswahl",
        "papierkorb",
        "klassisch",
    ]
    .iter()
    .any(|n| name.ends_with(n))
    {
        fill(&mut b);
    }
    setup(&mut b);
    // The bench lies inside this checkout; its Git sync only reports that it leaves it alone.
    for _ in 0..20 {
        b.run(vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    b.app.toast = None;
    b
}

/// Pictures of the start window: `cargo test -p kritzel-desktop --lib start_window_snapshots -- --ignored
/// --test-threads=1`, images `start-*.png` in `qa_render::dir()`.
#[test]
#[ignore]
fn start_window_snapshots() {
    for (name, setup) in scenes() {
        scene(name, setup, true).picture(name, None);
    }
    crate::i18n::set(crate::i18n::Lang::DE);
}

/// Words and signs that only German has (names of notebooks and folders in the scenes are English).
fn looks_german(text: &str) -> bool {
    const WORDS: &str = " der die das und oder nicht kein keine mit von für auf aus ist sind wird ein eine einen zum \
        zur im den dem noch schon hier heft hefte ordner fach fächer seite notiz notizen datei abbrechen zurück \
        weiter schliessen neu suche papierkorb ablage ablagen anmelden verbinden einstellungen bibliothek zuletzt ";
    text.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü', '„'])
        || text
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.len() > 1 && WORDS.contains(&format!(" {} ", word.to_lowercase())))
        || crate::i18n::english(text) != text
}

/// Runs in a process of its own (below): the language is one setting for the whole app, and the other tests look for
/// German names at the same time.
#[test]
#[ignore = "started by english_shows_no_german_text"]
fn english_texts_of_all_scenes() {
    let mut german = Vec::new();
    for (name, setup) in scenes().into_iter().filter(|(n, _)| *n != "start-deutsch") {
        let mut b = scene(name, setup, false);
        b.run(vec![]);
        let texts = b.painted().into_iter().chain(b.labels.clone());
        // "start-…" is the folder of the bench.
        for (text, _) in texts.filter(|(t, _)| !t.contains("start-")) {
            if looks_german(&text) {
                german.push(format!("{name}: {text:?}"));
            }
        }
        if name == "start-notiz" {
            assert_tabs_apart(&b, "Quick notes", "Quick note");
        }
    }
    german.sort();
    german.dedup();
    assert!(
        german.is_empty(),
        "German on screen:\n{}",
        german.join("\n")
    );
}

#[test]
fn english_shows_no_german_text() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "english_texts_of_all_scenes",
            "--ignored",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && log.contains("1 passed"), "{log}");
}

impl Bench {
    /// Place of this text as painted.
    fn text_at(&self, text: &str) -> Rect {
        let all = self.painted();
        let found = all.iter().find(|(t, _)| t == text);
        found
            .unwrap_or_else(|| panic!("{text:?} is not painted: {all:?}"))
            .1
    }

    /// A few passes until a dialog that just opened has its final place.
    fn rest(&mut self) {
        for _ in 0..6 {
            self.run(vec![]);
        }
    }
}

/// The chip back to the folder and the tab beside it keep to their own part of the header.
fn assert_tabs_apart(b: &Bench, chip: &str, tab: &str) {
    let (chip, tab) = (b.text_at(chip), b.text_at(tab));
    assert!(
        chip.right() + 12.0 < tab.left(),
        "{chip:?} runs into {tab:?}"
    );
}

#[test]
fn back_chip_and_tab_do_not_overlap() {
    let mut b = first_start("start-tabs");
    b.settle();
    let ctx = b.ctx.clone();
    b.app.create(&ctx, crate::new_menu::New::Quick, "", false);
    b.settle();
    b.rest();
    let title = b
        .app
        .editor
        .as_ref()
        .expect("quick note open")
        .file
        .meta
        .title
        .clone();
    assert_tabs_apart(&b, "Schnelle Notizen", &title);
}

#[test]
fn the_header_names_the_library_once_in_both_frame_modes() {
    for system_frame in [false, true] {
        let mut b = first_start("start-titel");
        b.app.cfg.settings.system_frame = system_frame;
        b.settle();
        b.rest();
        let painted = b.painted();
        let count = |name: &str| painted.iter().filter(|(t, _)| t == name).count();
        assert_eq!(count("Kritzel"), 0, "system frame: {system_frame}");
        assert_eq!(count("Bibliothek"), 1, "system frame: {system_frame}");
        // One header row, then the filters.
        assert!(b.text_at("Alle").bottom() < 100.0);
    }
}

#[test]
fn the_cloud_dialog_stays_where_it_is() {
    let mut b = first_start("start-cloud-ruhig");
    b.app.onedrive.open = true;
    b.rest();
    let place = |b: &Bench| {
        (
            b.text_at("Cloud-Abgleich"),
            b.text_at("Schliessen").center().y,
        )
    };
    let before = place(&b);
    for provider in ["OneDrive", "Nextcloud", "OneDrive"] {
        b.click(provider);
        // Already the first pass after the click, not only once it has settled.
        assert_eq!(place(&b), before, "{provider}");
        b.rest();
        assert_eq!(place(&b), before, "{provider}");
    }
    b.click("Nextcloud");
    b.rest();
    let field = b.text_at("Adresse deiner Nextcloud");
    b.press(
        field.left_bottom() + vec2(30.0, 24.0),
        egui::PointerButton::Primary,
    );
    b.rest();
    assert!(
        b.ctx.memory(|m| m.focused()).is_some(),
        "field has the cursor"
    );
    assert_eq!(place(&b), before, "with the cursor in a field");
}

#[test]
fn nextcloud_for_a_subject_stays_in_the_same_dialog() {
    let mut b = first_start("start-faecher-ruhig");
    b.app.locations_ui.open = true;
    b.rest();
    let before = b.text_at("Fächer und Ablagen");
    b.click("Aus der Nextcloud …");
    b.rest();
    assert!(!b.app.onedrive.open, "no second window");
    let page = b.text_at("Fach aus der Nextcloud");
    // The two titles have letters of different height, so their centers differ a little.
    let moved = page.left_center() - before.left_center();
    assert!(moved.length() < 3.0, "title moved by {moved:?}");
    b.click("Zurück");
    b.rest();
    assert_eq!(b.text_at("Fächer und Ablagen"), before);
}

#[test]
fn new_and_quick_note_work_from_the_tool_row() {
    let mut b = first_start("start-knoepfe");
    b.settle();
    b.rest();
    let new = b.text_at("Neu");
    assert!(
        new.top() < 100.0 && new.right() > b.size.x - 60.0,
        "{new:?}"
    );
    b.press(new.center(), egui::PointerButton::Primary);
    b.rest();
    b.text_at("Notizbuch mit Papierseiten");
    b.press(pos2(20.0, b.size.y - 20.0), egui::PointerButton::Primary);
    b.rest();
    // The button of the tool row, not the tile below it.
    let quick = b
        .painted()
        .into_iter()
        .filter(|(t, _)| t == "Schnelle Notiz");
    let quick = quick
        .min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
        .unwrap();
    b.press(quick.1.center(), egui::PointerButton::Primary);
    b.settle();
    assert!(b.app.editor.is_some(), "quick note opens");
}

/// One gear for the settings everywhere: the one of the ribbon (user wish 2026-12-23).
#[test]
fn the_settings_have_one_icon() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let old = ["\"m_", "settings\""].concat();
    for file in std::fs::read_dir(src).unwrap().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.ends_with(".rs") && name != "icons_gen.rs" {
            let code = std::fs::read_to_string(file.path()).unwrap();
            assert!(!code.contains(&old), "{name} draws the old gear");
        }
    }
}
