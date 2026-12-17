use kritzel_core::settings::Settings;
use serde_json::json;
#[test]
fn defaults_match_android_and_unknown_settings_survive() {
    let mut settings: Settings = serde_json::from_value(json!({"future":{"keep":true}})).unwrap();
    assert_eq!(settings.smoothing, 1);
    assert!(settings.side_button_eraser);
    assert_eq!(settings.quick_page("p".into()).w, 595.0);
    settings.quick_format = "A5_L".into();
    settings.quick_template = "GRID".into();
    let page = settings.quick_page("p".into());
    assert_eq!((page.w, page.h, page.tpl.as_str()), (595.0, 420.0, "GRID"));
    let value = serde_json::to_value(settings).unwrap();
    assert_eq!(value["future"], json!({"keep":true}));
}
#[test]
fn invalid_known_values_are_bounded_without_changing_future_fields() {
    let settings: Settings =
        serde_json::from_value(json!({"smoothing":90,"darkMode":-1,"quickFormat":"future"}))
            .unwrap();
    assert_eq!(settings.smoothing_level(), 3);
    assert_eq!(settings.theme(), "system");
    let page = settings.quick_page("p".into());
    assert_eq!((page.w, page.h), (595.0, 842.0));
}
#[test]
fn all_android_preferences_and_legacy_pen_bindings_have_one_shared_model() {
    let defaults = Settings::default();
    assert!(defaults.stylus_only && defaults.shape_recognition);
    assert!(
        defaults.auto_backup
            && defaults.backup_to_cloud
            && defaults.eraser_speed_grow
            && defaults.quick_pen_button
            && defaults.quick_hint
    );
    assert!(
        !defaults.scribble_erase
            && !defaults.double_tip_toggle
            && !defaults.triple_tip_next_pen
            && !defaults.finger_undo
            && !defaults.finger_clipboard
            && !defaults.ink_search
            && !defaults.marker_square
            && !defaults.bug_reports
    );
    assert_eq!(defaults.cover_style, 2);
    assert_eq!(defaults.eraser_radius, 10.0);
    assert_eq!(defaults.quick_folder, "Schnelle Notizen");
    assert_eq!(defaults.ui_theme(), "atelier");
    let classic: Settings = serde_json::from_value(json!({"uiTheme": "paper"})).unwrap();
    assert_eq!(classic.ui_theme(), "paper");
    let imported:Settings=serde_json::from_value(json!({"penSignal":"BTN:SECONDARY","penSignalMode":"HOLD","penAction":"ERASER","penSwipeUp":"KEY:1","penSwipeDown":"KEY:2","customColors":"-1,broken,-123","future":17})).unwrap();
    let bindings = imported.effective_bindings();
    assert_eq!(bindings.len(), 3);
    assert_eq!(bindings[0].signal, "BTN:SECONDARY");
    assert!(bindings[0].hold);
    assert_eq!(bindings[1].action, "COPY");
    assert_eq!(bindings[2].action, "PASTE");
    assert_eq!(imported.custom_colors, vec![-1, -123]);
    let saved = serde_json::to_value(&imported).unwrap();
    assert_eq!(saved["future"], 17);
    let explicit: Settings =
        serde_json::from_value(json!({"penBindings":"[]","penSignal":"legacy"})).unwrap();
    assert!(explicit.effective_bindings().is_empty());
}
#[test]
fn settings_patch_keeps_other_sections_and_failed_patch_keeps_everything() {
    let mut settings: Settings =
        serde_json::from_value(json!({"odClientId":"client","future":{"v":2},"smoothing":1}))
            .unwrap();
    settings
        .patch(json!({"smoothing":3,"coverStyle":0,"showComments":false}))
        .unwrap();
    assert_eq!(settings.smoothing, 3);
    assert_eq!(settings.cover_style, 0);
    assert!(!settings.show_comments);
    let before = serde_json::to_value(&settings).unwrap();
    assert_eq!(before["odClientId"], "client");
    assert_eq!(before["future"], json!({"v":2}));
    assert!(settings.patch(json!({"smoothing":"bad"})).is_err());
    assert_eq!(serde_json::to_value(&settings).unwrap(), before);
}

#[test]
fn pen_prediction_is_off_by_default_unless_chosen() {
    use kritzel_core::settings::Settings;
    let mut s = Settings::default();
    assert!(!s.pen_prediction_enabled());
    assert_eq!(s.prediction_ms(false), 0);
    assert_eq!(s.prediction_ms(true), 0);
    s.pen_prediction = Some(true);
    s.pen_prediction_ms = 30;
    assert_eq!(s.prediction_ms(true), 30);
    s.pen_prediction = Some(false);
    assert_eq!(s.prediction_ms(false), 0);
    s.pen_prediction = Some(true);
    s.pen_prediction_ms = 500;
    assert_eq!(s.prediction_ms(false), 80);
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["penPrediction"], true);
    assert_eq!(json["penPredictionMs"], 500);
    let back: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(back.pen_prediction, Some(true));
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.pen_prediction, None);
    assert_eq!(old.pen_prediction_ms, 60);
}
#[test]
fn math_mode_is_off_by_default_and_roundtrips_with_future_fields() {
    let defaults = Settings::default();
    assert!(!defaults.math_mode);
    let old: Settings = serde_json::from_value(json!({"shapeRecog": false})).unwrap();
    assert!(!old.math_mode, "ältere Dateien ohne das Feld");
    let mut on: Settings = serde_json::from_value(json!({"mathMode": true, "future": 1})).unwrap();
    assert!(on.math_mode);
    on.math_mode = false;
    let value = serde_json::to_value(on).unwrap();
    assert_eq!(value["mathMode"], json!(false));
    assert_eq!(value["future"], json!(1));
}

#[test]
fn new_text_fields_can_default_to_another_font() {
    use kritzel_core::settings::Settings;
    use kritzel_core::text::format::FontKey;
    let mut s = Settings::default();
    assert_eq!(s.text_font, "sans");
    assert_eq!(
        s.text_font(),
        None,
        "Standard: ohne Serifen, kein eigenes Feld"
    );
    s.text_font = "hand".into();
    assert_eq!(s.text_font(), Some(FontKey::Hand));
    assert_eq!(serde_json::to_value(&s).unwrap()["textFont"], "hand");
    s.text_font = "unbekannt".into();
    assert_eq!(s.text_font(), None);
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.text_font, "sans");
}

/// GitHub #2: "Can my custom settings be imported too in data backup?" The settings go into a file and back, but
/// what belongs to this device (open tabs, account, sync times) neither leaves nor gets overwritten.
#[test]
fn settings_go_into_a_file_and_back_without_the_entries_of_the_device() {
    let mut mine: Settings = serde_json::from_str("{}").unwrap();
    mine.math_mode = true;
    mine.hold_delay = 600;
    mine.language = "en".into();
    mine.open_tabs = vec!["/somewhere/heft.kritzel".into()];
    mine.one_drive_account = "account".into();
    mine.system_frame = true;
    let file = mine.export_json().unwrap();
    assert!(
        !file.contains("systemFrame"),
        "the window frame stays on its device"
    );
    assert!(
        !file.contains("somewhere") && !file.contains("\"account\""),
        "{file}"
    );

    let mut other: Settings = serde_json::from_str("{}").unwrap();
    other.open_tabs = vec!["/other/tab.kritzel".into()];
    other.one_drive_account = "other".into();
    let read = other.import_json(&file).unwrap();
    assert!(read > 50, "{read}");
    assert!(other.math_mode);
    assert_eq!(other.hold_delay, 600);
    assert_eq!(other.language, "en");
    assert_eq!(other.open_tabs, ["/other/tab.kritzel"]);
    assert_eq!(other.one_drive_account, "other");

    let before = other.clone();
    for broken in [
        "",
        "{}",
        r#"{"kind":"kritzel-pens","settings":{}}"#,
        r#"{"kind":"kritzel-settings","settings":{"mathMode":"yes"}}"#,
    ] {
        assert!(other.import_json(broken).is_err(), "{broken}");
        assert_eq!(other, before, "nothing changes: {broken}");
    }
}

/// "Zuletzt geöffnet" on the start page is shown unless switched off; settings from before keep showing it.
#[test]
fn the_start_page_shows_recently_opened_unless_switched_off() {
    let s: Settings = serde_json::from_str("{}").unwrap();
    assert!(s.library_show_recent, "on for old settings files");
    let off: Settings = serde_json::from_str(r#"{"libraryShowRecent":false}"#).unwrap();
    assert!(!off.library_show_recent);
    let back: Settings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
    assert!(!back.library_show_recent, "survives saving");
}

/// One library for both views (user wish 2026-12-12): cards with a preview unless chosen otherwise; those who move
/// through their notebooks with the notebook navigation get the list by default.
#[test]
fn the_library_shows_cards_unless_a_list_is_chosen_or_the_notebook_navigation_is_used() {
    let mut s: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(
        (s.library_layout.as_str(), s.library_card_size.as_str()),
        ("auto", "medium")
    );
    for ribbon in [false, true] {
        s.one_note_layout = ribbon;
        s.show_notebook_navigation = false;
        assert!(!s.library_list(), "cards in both views");
    }
    s.show_notebook_navigation = true;
    assert!(s.library_list(), "navigation users get the list");
    s.library_layout = "cards".into();
    assert!(!s.library_list());
    s.library_layout = "list".into();
    s.show_notebook_navigation = false;
    assert!(s.library_list());
}

/// In Ribbon view the library follows the Ribbon tab order by default (even when upgrading a config that saved the old
/// `"modified-desc"` default), while an explicit choice in the sort menu is always respected.
#[test]
fn ribbon_view_library_follows_tab_order_unless_explicitly_overridden() {
    use kritzel_core::library_sort::{SortKey, SortOrder};

    let tabs = SortOrder {
        key: SortKey::Tabs,
        ascending: true,
    };
    let modified = SortOrder {
        key: SortKey::Modified,
        ascending: false,
    };

    let fresh: Settings = serde_json::from_str("{}").unwrap();
    assert!(fresh.one_note_layout);
    assert_eq!(fresh.effective_library_sort(), tabs);

    let upgraded: Settings =
        serde_json::from_str(r#"{"oneNoteLayout":true,"librarySort":"modified-desc"}"#).unwrap();
    assert_eq!(upgraded.effective_library_sort(), tabs);

    let classic: Settings =
        serde_json::from_str(r#"{"oneNoteLayout":false,"librarySort":"modified-desc"}"#).unwrap();
    assert_eq!(classic.effective_library_sort(), modified);

    let explicit_name: Settings =
        serde_json::from_str(r#"{"oneNoteLayout":true,"librarySort":"name-asc"}"#).unwrap();
    assert_eq!(
        explicit_name.effective_library_sort(),
        SortOrder {
            key: SortKey::Name,
            ascending: true,
        }
    );

    let explicit_modified: Settings = serde_json::from_str(
        r#"{"oneNoteLayout":true,"librarySort":"modified-desc","librarySortChosen":true}"#,
    )
    .unwrap();
    assert_eq!(explicit_modified.effective_library_sort(), modified);
}
