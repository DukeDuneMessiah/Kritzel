//! Geometry, task clip and merge.

use kritzel_core::clip;
use kritzel_core::geom::{element_bounds, in_poly, pick_at, pick_by_lasso, shape_points};
use kritzel_core::merge::{merge_elements, merge_files, ConflictKind, DocConflict};
use kritzel_core::model::{DocMeta, Element, PageRef};
use kritzel_core::KritzelFile;
use serde_json::json;

#[test]
fn ausschnitt_prueft_abmessungen_und_massstab() {
    let black = [0, 0, 0, 255];
    assert!(clip::trim(&black, usize::MAX, 2, 1.0, 0.0, 0.0, false).is_none());
    assert!(clip::trim(&black, usize::MAX / 2, 1, 1.0, 0.0, 0.0, false).is_none());
    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::from_bits(1)] {
        assert!(clip::trim(&black, 1, 1, scale, 0.0, 0.0, false).is_none());
    }
    assert!(clip::trim(&black, 1, 1, 1.0, f64::INFINITY, 0.0, false).is_none());
    let clip = clip::trim(&black, 1, 1, f64::MAX, 0.0, 0.0, false).unwrap();
    assert_eq!((clip.px_w, clip.px_h), (1, 1));
    assert!(clip.w > 0.0 && clip.h > 0.0);
}

fn el(v: serde_json::Value) -> Element {
    serde_json::from_value(v).unwrap()
}
fn stroke(id: &str, pts: &[f64]) -> Element {
    el(json!({"t":"s","id":id,"pen":"BALLPOINT","c":-1,"w":2,"p":pts}))
}
fn ids(els: &[Element]) -> Vec<&str> {
    els.iter().filter_map(Element::id).collect()
}

// ---- Geometrie ----

#[test]
fn rahmen_mit_halber_strichbreite() {
    let b = element_bounds(&stroke("a", &[10.0, 20.0, 0.5, 30.0, 5.0, 0.5])).unwrap();
    assert_eq!((b.l, b.t, b.r, b.b), (9.0, 4.0, 31.0, 21.0));
}

#[test]
fn rechteck_umriss_wie_web() {
    let p = shape_points("RECT", &[0.0, 0.0, 10.0, 20.0], 2.0);
    assert_eq!(
        p,
        vec![0.0, 0.0, 0.5, 10.0, 0.0, 0.5, 10.0, 20.0, 0.5, 0.0, 20.0, 0.5, 0.0, 0.0, 0.5]
    );
    let f = el(json!({"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-1,"w":2,"p":[0,0,10,20]}));
    let b = element_bounds(&f).unwrap();
    assert_eq!((b.l, b.t, b.r, b.b), (-1.0, -1.0, 11.0, 21.0));
}

#[test]
fn lasso_braucht_halbe_punkte() {
    let square = [0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0];
    assert!(in_poly(50.0, 50.0, &square) && !in_poly(150.0, 50.0, &square));
    let els = vec![
        stroke("drin", &[10.0, 10.0, 0.5, 20.0, 20.0, 0.5]),
        stroke("halb", &[50.0, 50.0, 0.5, 150.0, 50.0, 0.5]),
        stroke("draussen", &[150.0, 150.0, 0.5, 160.0, 160.0, 0.5]),
        el(json!({"t":"x","id":"txt","text":"a","x":40,"y":40,"size":10,"c":-1})),
    ];
    assert_eq!(pick_by_lasso(&els, &square), vec!["drin", "halb", "txt"]);
}

#[test]
fn antippen_trifft_oberstes() {
    let els = vec![
        stroke("unten", &[0.0, 0.0, 0.5, 100.0, 0.0, 0.5]),
        stroke("oben", &[50.0, -10.0, 0.5, 50.0, 10.0, 0.5]),
    ];
    assert_eq!(pick_at(&els, 50.0, 0.0, 2.0), Some("oben"));
    assert_eq!(pick_at(&els, 10.0, 1.0, 2.0), Some("unten"));
    assert_eq!(pick_at(&els, 10.0, 30.0, 2.0), None);
}

// ---- Task clip ----

/// White image with a black square (x 40..60, y 30..50).
fn page_img(w: usize, h: usize) -> Vec<u8> {
    let mut v = vec![255u8; w * h * 4];
    for y in 30..50 {
        for x in 40..60 {
            let i = (y * w + x) * 4;
            v[i..i + 3].copy_from_slice(&[0, 0, 0]);
        }
    }
    v
}

#[test]
fn ausschnitt_schneidet_weiss_ab() {
    let c = clip::trim(&page_img(100, 100), 100, 100, 1.0, 10.0, 20.0, true).unwrap();
    // Margin of 6 pixels at k = 1
    assert_eq!((c.px_w, c.px_h), (32, 32));
    assert_eq!(
        c.bounds,
        [10.0 + 34.0, 20.0 + 24.0, 10.0 + 66.0, 20.0 + 56.0]
    );
    // Corner: white → transparent; center: black and opaque
    assert_eq!(&c.rgba[0..4], &[0, 0, 0, 0]);
    let mid = (16 * 32 + 16) * 4;
    assert_eq!(&c.rgba[mid..mid + 4], &[0, 0, 0, 255]);
}

#[test]
fn ausschnitt_ohne_inhalt_bleibt_ganz() {
    let c = clip::trim(&vec![255u8; 20 * 10 * 4], 20, 10, 2.0, 0.0, 0.0, false).unwrap();
    assert_eq!((c.px_w, c.px_h, c.w, c.h), (20, 10, 10.0, 5.0));
    assert_eq!(clip::scale_for(800.0, 400.0, 3.0), 3.0);
    assert_eq!(clip::scale_for(2400.0, 100.0, 3.0), 1.0);
}

// ---- Merge ----

#[test]
fn getrennte_aenderungen_ohne_konflikt() {
    let base = vec![stroke("a", &[0.0, 0.0, 0.5]), stroke("b", &[1.0, 1.0, 0.5])];
    let ours = vec![
        stroke("a", &[5.0, 5.0, 0.5]),
        stroke("b", &[1.0, 1.0, 0.5]),
        stroke("neu-hier", &[2.0, 2.0, 0.5]),
    ];
    let theirs = vec![
        stroke("a", &[0.0, 0.0, 0.5]),
        stroke("neu-dort", &[3.0, 3.0, 0.5]),
    ]; // b deleted
    let m = merge_elements("p", &base, &ours, &theirs);
    assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
    assert_eq!(ids(&m.elements), vec!["a", "neu-dort", "neu-hier"]);
    assert_eq!(m.elements[0], stroke("a", &[5.0, 5.0, 0.5]));
}

#[test]
fn beidseitig_geaendert_ist_konflikt() {
    let base = vec![stroke("a", &[0.0, 0.0, 0.5])];
    let ours = vec![stroke("a", &[1.0, 0.0, 0.5])];
    let theirs = vec![stroke("a", &[2.0, 0.0, 0.5])];
    let m = merge_elements("p", &base, &ours, &theirs);
    assert_eq!(m.conflicts.len(), 1);
    let c = &m.conflicts[0];
    assert_eq!(
        (c.page.as_str(), c.id.as_str(), c.kind),
        ("p", "a", ConflictKind::BothModified)
    );
    assert_eq!(c.theirs, Some(stroke("a", &[2.0, 0.0, 0.5])));
    assert_eq!(m.elements, ours);
}

#[test]
fn loeschen_gegen_aendern_verliert_nichts() {
    let base = vec![stroke("a", &[0.0, 0.0, 0.5]), stroke("b", &[0.0, 0.0, 0.5])];
    let ours = vec![stroke("b", &[9.0, 9.0, 0.5])]; // a deleted, b changed
    let theirs = vec![stroke("a", &[7.0, 7.0, 0.5])]; // a changed, b deleted
    let m = merge_elements("p", &base, &ours, &theirs);
    let kinds: Vec<_> = m
        .conflicts
        .iter()
        .map(|c| (c.id.as_str(), c.kind))
        .collect();
    assert!(kinds.contains(&("a", ConflictKind::DeletedHere)));
    assert!(kinds.contains(&("b", ConflictKind::DeletedThere)));
    assert_eq!(ids(&m.elements), vec!["a", "b"]);
}

#[test]
fn gleiche_aenderung_beidseitig_ist_kein_konflikt() {
    let base = vec![stroke("a", &[0.0, 0.0, 0.5])];
    let same = vec![stroke("a", &[4.0, 4.0, 0.5])];
    assert!(merge_elements("p", &base, &same, &same)
        .conflicts
        .is_empty());
}

fn file(title: &str, pages: &[(&str, Vec<Element>)]) -> KritzelFile {
    let meta = DocMeta {
        id: "d".into(),
        title: title.into(),
        folder: String::new(),
        created: 1,
        modified: 1,
        sources: vec![],
        pages: pages
            .iter()
            .map(|(id, _)| PageRef {
                id: (*id).into(),
                w: 595.0,
                h: 842.0,
                tpl: "GRID".into(),
                endless: None,
                extra: Default::default(),
            })
            .collect(),
        extra: Default::default(),
    };
    let mut f = KritzelFile::new(meta);
    for (id, els) in pages {
        f.pages.get_mut(*id).unwrap().elements = els.clone();
    }
    f
}

#[test]
fn heft_merge_mit_seiten_und_titel() {
    let s = |id| stroke(id, &[0.0, 0.0, 0.5]);
    let base = file("Alt", &[("p1", vec![s("a")]), ("p2", vec![])]);
    let ours = file("Neu hier", &[("p1", vec![s("a"), s("b")]), ("p2", vec![])]);
    let theirs = file("Neu dort", &[("p1", vec![s("a")]), ("p3", vec![s("c")])]); // p2 deleted, p3 new
    let m = merge_files(&base, &ours, &theirs);
    assert_eq!(m.file.meta.title, "Neu hier");
    assert!(m
        .doc_conflicts
        .iter()
        .any(|c| matches!(c, DocConflict::Field { name: "title", .. })));
    let pages: Vec<_> = m.file.meta.pages.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(pages, vec!["p1", "p3"]);
    assert_eq!(ids(&m.file.pages["p1"].elements), vec!["a", "b"]);
    assert!(m.conflicts.is_empty());
    // The result can be written and read again
    let back = KritzelFile::read(&m.file.write().unwrap()).unwrap();
    assert_eq!(back.pages["p3"].elements.len(), 1);
}

#[test]
fn verschieben_und_drehen_wie_web() {
    use kritzel_core::geom::{map_element, rotation};
    let s = stroke("a", &[10.0, 10.0, 0.7, 20.0, 15.0, 0.4]);
    let m = map_element(&s, |x, y| (x + 5.5, y - 2.0), 1.0, false);
    assert_eq!(m, stroke("a", &[15.5, 8.0, 0.7, 25.5, 13.0, 0.4]));
    let r = el(json!({"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":-1,"w":2,"p":[0,0,10,20]}));
    let d = map_element(&r, rotation(5.0, 10.0, 90.0), 1.0, true);
    let Element::Shape(sh) = d else { panic!() };
    assert_eq!(sh.k, "POLY");
    assert_eq!(sh.p, vec![15.0, 5.0, 15.0, 15.0, -5.0, 15.0, -5.0, 5.0]);
    let t = el(json!({"t":"x","id":"t","text":"a","x":1,"y":2,"size":10,"c":-1}));
    let Element::Text(tt) = map_element(&t, |x, y| (x * 2.0, y * 2.0), 2.0, false) else {
        panic!()
    };
    assert_eq!((tt.x, tt.y, tt.size), (2.0, 4.0, 20.0));
}
