//! Folder colors (golden file from the legacy Android app) and library (conflict copies, _library.json).

use kritzel_core::folders::{self as f, Entries, FolderEntry};
use kritzel_core::library::{conflict_kinds, dedupe, parse_library, FileEntry};
use kritzel_core::model::DocMeta;

const GOLD: &str = include_str!("golden/ordnerfarben-kotlin.txt");

fn h(v: u32) -> String {
    format!("#{v:06X}")
}
fn entries(list: &[(&str, i64, i64, i64, bool)]) -> Entries {
    list.iter()
        .map(|&(k, c, a, t, g)| {
            (
                k.to_string(),
                FolderEntry {
                    gone: g,
                    ..FolderEntry::new(c, a, t)
                },
            )
        })
        .collect()
}

/// The same lines as `p39-ordnerfarben-logik.test.mjs`.
fn lines() -> Vec<String> {
    let mut out = Vec::new();
    for b in 0..8 {
        out.push(
            (0..5)
                .map(|s| h(f::shade(b, s)))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let e = f::parse(r#"{"v":1,"folders":{"Uni":{"color":3,"accent":0,"t":1000,"zz":"x"},"Uni/Mathe":{"color":-1,"accent":2,"t":2000},"Uni/Physik":{"color":5,"accent":1,"t":1500}}}"#).unwrap();
    for p in ["Uni", "Uni/Mathe", "Uni/Physik", "Uni/Mathe/Sub", "Andere"] {
        let t = f::tint(p, &e, None);
        let r = f::rgb_or_null(t).map_or("null".to_string(), h);
        out.push(format!("{p} {} {} {r}", t.base, t.accent));
    }
    out.push(f::serialize(&e, 5000, false));
    out.push(f::serialize(
        &f::relocate(&e, "Uni", "Studium", 5000),
        5000,
        false,
    ));
    out.push(f::serialize(
        &f::remove_tree(&e, "Uni/Mathe", 6000),
        6000,
        false,
    ));
    let a = entries(&[
        ("x", 1, 0, 100, false),
        ("y", 2, 1, 100, false),
        ("z", -1, 0, 5, true),
        ("w", 3, 3, 7, false),
    ]);
    let b = entries(&[
        ("x", 4, 0, 100, false),
        ("y", -1, 0, 100, true),
        ("z", 1, 0, 4, false),
        ("w", 2, 2, 8, false),
    ]);
    let big = 100 * 24 * 3600 * 1000;
    out.push(f::serialize(&f::merge(&a, &b, big), big, false));
    out.push(f::serialize(&f::merge(&b, &a, 1000), 1000, false));
    let one: Entries = [(
        "Uni/Mathe".to_string(),
        f::set_style(&e, "Uni/Mathe", 2, 4, 1500)["Uni/Mathe"].clone(),
    )]
    .into();
    out.push(f::serialize(&one, 1500, false));
    out.push(f::parse("kaputt").is_none().to_string());
    out.push(format!(
        "{}{}{}",
        f::needs_ring(0xE0A800, false),
        f::needs_ring(0x023FA4, true),
        f::needs_ring(0x0A60EE, false)
    ));
    let all = [
        "Uni",
        "Uni/Mathe",
        "Uni/Physik",
        "Uni/chemie",
        "Uni/Bio",
        "Uni/Zoo",
        "Uni/Ärzte",
        "Andere/X",
    ];
    out.push(
        [
            "Uni/Bio",
            "Uni/chemie",
            "Uni/Mathe",
            "Uni/Physik",
            "Uni/Zoo",
            "Uni/Ärzte",
            "Uni",
            "Andere/X",
            "Neu/Y",
        ]
        .iter()
        .map(|x| format!("{x}={}", f::auto_accent(x, all.iter().copied())))
        .collect::<Vec<_>>()
        .join(" "),
    );
    let (t2, t3, t4) = (
        f::tint("Uni/Physik", &e, Some(&all)),
        f::tint("Uni/Mathe", &e, Some(&all)),
        f::tint("Uni/Bio", &e, Some(&all)),
    );
    out.push(format!(
        "{}/{} {}/{} {}/{}",
        t2.base, t2.accent, t3.base, t3.accent, t4.base, t4.accent
    ));
    out
}

#[test]
fn ordnerfarben_wie_kotlin() {
    let gold: Vec<String> = GOLD.trim().lines().map(str::to_string).collect();
    let got = lines();
    for (i, (g, o)) in gold.iter().zip(&got).enumerate() {
        assert_eq!(g, o, "Zeile {}", i + 1);
    }
    assert_eq!(gold.len(), got.len());
}

fn meta(id: &str, title: &str, folder: &str, modified: i64) -> DocMeta {
    serde_json::from_value(
        serde_json::json!({"id": id, "title": title, "folder": folder, "modified": modified}),
    )
    .unwrap()
}

#[test]
fn konfliktkopien_neuere_gewinnt() {
    let list = vec![
        FileEntry {
            name: "a.kritzel".into(),
            meta: meta("a", "A", "", 100),
        },
        FileEntry {
            name: "a (1).kritzel".into(),
            meta: meta("a", "A", "", 200),
        },
        FileEntry {
            name: "b.kritzel".into(),
            meta: meta("b", "B", "", 50),
        },
    ];
    let d = dedupe(&list);
    assert_eq!(d.shown, vec![1, 2]);
    assert_eq!(d.conflict[&1], vec!["a.kritzel".to_string()]);
    assert!(d.copy.contains(&1), "gezeigte Datei heisst nicht a.kritzel");
    assert_eq!(d.copies, 1);
}

#[test]
fn konflikt_hefte_am_titel_und_feld() {
    let orig = meta("o", "Mathe", "Uni", 1);
    let alt = meta("k", "Mathe (lokal, Konflikt 03.11.)", "Uni", 2);
    let mut neu = meta("n", "Physik Kopie", "", 3);
    neu.extra
        .insert("conflict".into(), serde_json::json!({"of": "p"}));
    let k = conflict_kinds(&[&orig, &alt, &neu]);
    assert_eq!(k.get("o"), Some(&1));
    assert_eq!(k.get("k"), Some(&2));
    assert_eq!(k.get("n"), Some(&2));
    assert_eq!(k.get("p"), Some(&1));
}

#[test]
fn library_json() {
    let l = parse_library(r#"{"trashed":["x"],"favFolders":["Uni"],"folders":["Leer","/bös","a/../b",""],"folderColors":{"Uni":3,"Neg":-1}}"#).unwrap();
    assert!(l.trashed.contains("x") && l.fav_folders.contains("Uni"));
    assert_eq!(l.folders.iter().collect::<Vec<_>>(), vec!["Leer"]);
    assert_eq!(l.folder_colors.get("Uni"), Some(&3));
    assert!(!l.folder_colors.contains_key("Neg"));
    assert!(parse_library("kaputt").is_none());
}

#[test]
fn notebooks_are_renamed_moved_and_colored_like_on_android() {
    use kritzel_core::library::{
        clean_name, move_to_folder, normalize_folder, rename, set_tab_color, tab_color,
    };
    let mut meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
        "id": "w", "title": "Woche 1", "modified": 500, "future": 3,
        "pages": [{"id": "p", "w": 595, "h": 842, "tpl": "LINED"}]
    }))
    .unwrap();
    assert_eq!(clean_name("  Labor: A/B?. "), "Labor_ A_B_");
    assert_eq!(normalize_folder("/Labor//Versuch 1/"), "Labor/Versuch 1");
    assert!(rename(&mut meta, "  Woche 2 ", 100).unwrap());
    assert_eq!((meta.title.as_str(), meta.modified), ("Woche 2", 501));
    assert!(!rename(&mut meta, "Woche 2", 900).unwrap());
    assert!(rename(&mut meta, "   ", 900).is_err());
    assert!(move_to_folder(&mut meta, "Labor/", 900));
    assert_eq!((meta.folder.as_str(), meta.modified), ("Labor", 900));
    assert!(!move_to_folder(&mut meta, "Labor", 950));
    assert!(set_tab_color(&mut meta, Some(0x1B57A5), 1000));
    assert_eq!(tab_color(&meta), Some(0x1B57A5));
    assert!(set_tab_color(&mut meta, None, 1001));
    assert_eq!(tab_color(&meta), None);
    let json = serde_json::to_value(&meta).unwrap();
    assert_eq!(json["future"], 3, "unbekannte Felder bleiben");
}

#[test]
fn trash_list_changes_keep_other_library_fields() {
    use kritzel_core::library::{parse_library, set_trashed};
    let text = set_trashed(
        Some(r#"{"archivedFolders":["Alt"],"future":1}"#),
        "w1",
        true,
    )
    .unwrap();
    let info = parse_library(&text).unwrap();
    assert!(info.trashed.contains("w1") && info.archived_folders.contains("Alt"));
    assert!(text.contains("\"future\": 1"));
    let again = set_trashed(Some(&text), "w1", true).unwrap();
    assert_eq!(parse_library(&again).unwrap().trashed.len(), 1);
    let back = set_trashed(Some(&again), "w1", false).unwrap();
    assert!(parse_library(&back).unwrap().trashed.is_empty());
    assert!(set_trashed(None, "neu", true).unwrap().contains("neu"));
    assert!(set_trashed(Some("[1]"), "x", true).is_err());
}

#[test]
fn new_folders_land_in_the_library_list_like_on_android_and_web() {
    use kritzel_core::library::{create_folder, parse_library};
    let quick = "Schnelle Notizen";
    let first = create_folder(
        Some(r#"{"folders":["Zeta"],"favFolders":["Zeta"],"future":1}"#),
        "",
        "  Mathe  ",
        quick,
    )
    .unwrap();
    assert_eq!(first.path, "Mathe");
    assert!(first.text.contains("\"future\": 1"));
    let info = parse_library(&first.text).unwrap();
    assert!(info.fav_folders.contains("Zeta"));
    assert_eq!(info.folders.iter().collect::<Vec<_>>(), ["Mathe", "Zeta"]);

    // Subfolders below the current folder, forbidden characters as in Android `cleanName`, slashes as in the web app.
    let sub = create_folder(Some(&first.text), "Mathe", "Analysis/Übung: 1", quick).unwrap();
    assert_eq!(sub.path, "Mathe/Analysis/Übung_ 1");
    // A second time does not change the list.
    let again = create_folder(Some(&sub.text), "Mathe/", "Analysis/Übung: 1", quick).unwrap();
    assert_eq!(parse_library(&again.text).unwrap().folders.len(), 3);

    assert!(create_folder(None, "", " / ", quick).is_err());
    assert!(create_folder(None, "", quick, quick).is_err());
    assert!(create_folder(None, "Mathe", quick, quick).is_ok());
    assert!(create_folder(Some("[1]"), "", "A", quick).is_err());
    assert!(create_folder(Some("kaputt"), "", "A", quick).is_err());
    assert_eq!(create_folder(None, "", "Neu", quick).unwrap().path, "Neu");
}

#[test]
fn folder_style_text_keeps_other_folders_and_refuses_broken_files() {
    let text = f::set_style_text(None, "Mathe", 3, -1, 1_000).unwrap();
    let parsed = f::parse(&text).unwrap();
    assert_eq!(parsed["Mathe"].color, 3);
    assert_eq!(parsed["Mathe"].accent, -1);
    let more = f::set_style_text(Some(&text), "Deutsch", 1, 2, 2_000).unwrap();
    let parsed = f::parse(&more).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed["Mathe"].color, 3);
    assert!(f::set_style_text(Some("nicht json"), "Mathe", 1, 0, 1).is_err());
}

#[test]
fn folders_are_renamed_moved_deleted_and_flagged_like_on_android() {
    use kritzel_core::library::{
        moved_folder_path, parse_library, relocate_folder, remap_folder, remove_folder,
        renamed_folder_path, set_folder_flag, FolderFlag,
    };
    assert_eq!(
        remap_folder("Mathe", "Mathe", "Fach").as_deref(),
        Some("Fach")
    );
    assert_eq!(
        remap_folder("Mathe/A", "Mathe", "Fach").as_deref(),
        Some("Fach/A")
    );
    assert_eq!(remap_folder("Mathematik", "Mathe", "Fach"), None);
    assert_eq!(
        renamed_folder_path("Mathe/A", "B: neu").unwrap(),
        "Mathe/B_ neu"
    );
    assert_eq!(renamed_folder_path("Mathe", "Fach").unwrap(), "Fach");
    assert!(renamed_folder_path("Mathe", " ").is_err());
    let existing = ["Mathe", "Mathe/A", "Deutsch", "Deutsch/a"];
    assert_eq!(moved_folder_path("Mathe/A", "", existing).unwrap(), "A");
    assert!(
        moved_folder_path("Mathe", "Mathe/A", existing).is_err(),
        "nicht in sich selbst"
    );
    assert!(
        moved_folder_path("Mathe/A", "Deutsch", existing).is_err(),
        "Name schon da"
    );
    assert_eq!(
        moved_folder_path("Mathe/A", "Mathe", existing).unwrap(),
        "Mathe/A"
    );

    let text = r#"{"folders":["Mathe","Mathe/A","Zeta"],"favFolders":["Mathe/A"],
        "archivedFolders":["Mathe"],"folderColors":{"Mathe/A":3,"Zeta":1},"trashed":["x"]}"#;
    let moved = relocate_folder(Some(text), "Mathe", "Fach").unwrap();
    let info = parse_library(&moved).unwrap();
    assert_eq!(
        info.folders.iter().collect::<Vec<_>>(),
        ["Fach", "Fach/A", "Zeta"]
    );
    assert!(info.fav_folders.contains("Fach/A") && info.archived_folders.contains("Fach"));
    assert_eq!(info.folder_colors.get("Fach/A"), Some(&3));
    assert!(info.trashed.contains("x"));
    // A folder that only existed through notebooks remains as an empty folder after renaming.
    let only = relocate_folder(None, "Alt", "Neu").unwrap();
    assert!(parse_library(&only).unwrap().folders.contains("Neu"));

    let gone = remove_folder(Some(&moved), "Fach").unwrap();
    let info = parse_library(&gone).unwrap();
    assert_eq!(info.folders.iter().collect::<Vec<_>>(), ["Zeta"]);
    assert!(info.fav_folders.is_empty() && info.archived_folders.is_empty());
    assert_eq!(info.folder_colors.len(), 1);

    let fav = set_folder_flag(Some(&gone), FolderFlag::Favorite, "Zeta", true).unwrap();
    assert!(parse_library(&fav).unwrap().fav_folders.contains("Zeta"));
    let again = set_folder_flag(Some(&fav), FolderFlag::Favorite, "Zeta", true).unwrap();
    assert_eq!(parse_library(&again).unwrap().fav_folders.len(), 1);
    let off = set_folder_flag(Some(&again), FolderFlag::Favorite, "Zeta", false).unwrap();
    assert!(parse_library(&off).unwrap().fav_folders.is_empty());
    let arch = set_folder_flag(None, FolderFlag::Archived, "Alt", true).unwrap();
    assert!(parse_library(&arch)
        .unwrap()
        .archived_folders
        .contains("Alt"));
    assert!(set_folder_flag(Some("[]"), FolderFlag::Archived, "Alt", true).is_err());
}

#[test]
fn folder_colors_follow_renames_and_deletes() {
    let text = f::set_style_text(None, "Mathe/A", 2, 1, 1_000).unwrap();
    let moved = f::relocate_text(Some(&text), "Mathe", "Fach", 2_000).unwrap();
    let parsed = f::parse(&moved).unwrap();
    assert_eq!(parsed["Fach/A"].color, 2);
    assert!(
        parsed["Mathe/A"].gone,
        "Grabstein am alten Ort für den Abgleich"
    );
    let gone = f::remove_tree_text(Some(&moved), "Fach", 3_000).unwrap();
    assert!(f::parse(&gone).unwrap()["Fach/A"].gone);
    assert!(f::relocate_text(Some("kaputt"), "a", "b", 1).is_err());
}

#[test]
fn favorites_keep_the_modification_time() {
    use kritzel_core::library::set_favorite;
    let mut m = meta("a", "A", "", 5);
    assert!(set_favorite(&mut m, true));
    assert_eq!(m.extra["fav"], true);
    assert_eq!(m.modified, 5);
    assert!(!set_favorite(&mut m, true));
    assert!(set_favorite(&mut m, false));
    assert!(!m.extra.contains_key("fav"));
}
