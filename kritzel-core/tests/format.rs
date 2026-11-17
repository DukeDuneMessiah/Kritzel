//! Format v1: reading, writing and preserving unknown data, checked on the real example notebook of the web app.

use kritzel_core::model::Element;
use kritzel_core::KritzelFile;
use serde_json::Value;
use std::io::{Cursor, Read, Write};

const EXAMPLE: &[u8] =
    include_bytes!("../../claude/beispiele/beispiel-endlosblatt-web-v79.kritzel");

fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    // Folder entries ("pages/") carry no content and are not written by the core
    (0..z.len())
        .filter_map(|i| {
            let mut f = z.by_index(i).unwrap();
            if f.is_dir() {
                return None;
            }
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            Some((f.name().unwrap().to_string(), b))
        })
        .collect()
}

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, d) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// JSON equality in which 3 and 3.0 are equal (Kotlin sometimes writes decimals with ".0").
fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| json_eq(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn liest_beispielheft() {
    let f = KritzelFile::read(EXAMPLE).unwrap();
    assert_eq!(f.meta.id, "endl-beispiel");
    assert_eq!(f.meta.pages.len(), 1);
    assert_eq!(f.meta.pages[0].endless, Some(true));
    assert_eq!(f.meta.extra.get("version"), Some(&Value::from(1)));
    let els = &f.pages["ep1"].elements;
    assert!(els.iter().any(|e| matches!(e, Element::Stroke(_))));
    assert!(els
        .iter()
        .any(|e| matches!(e, Element::Image(i) if i.lk == Some(true))));
    assert!(
        els.iter().all(|e| !matches!(e, Element::Unknown(_))),
        "alle Elemente des Beispiels sind bekannt"
    );
    assert!(f.entry("endless.json").is_some());
    assert!(f.entry("images/seite1.png").is_some());
}

#[test]
fn schreiben_und_lesen_ergibt_dasselbe() {
    let f = KritzelFile::read(EXAMPLE).unwrap();
    let again = KritzelFile::read(&f.write().unwrap()).unwrap();
    assert_eq!(f, again);
}

#[test]
fn json_bleibt_feldgleich_zum_original() {
    let orig = entries(EXAMPLE);
    let written = entries(&KritzelFile::read(EXAMPLE).unwrap().write().unwrap());
    for (name, data) in &orig {
        let (_, new) = written
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name} fehlt"));
        if name.ends_with(".json") {
            let (a, b): (Value, Value) = (
                serde_json::from_slice(data).unwrap(),
                serde_json::from_slice(new).unwrap(),
            );
            assert!(json_eq(&a, &b), "{name} hat sich verändert:\n{a}\n{b}");
        } else {
            assert_eq!(data, new, "{name} ist nicht Byte für Byte gleich");
        }
    }
    assert_eq!(orig.len(), written.len());
}

#[test]
fn ganze_zahlen_ohne_komma() {
    let f = KritzelFile::read(EXAMPLE).unwrap();
    let page = serde_json::to_string(&f.pages["ep1"]).unwrap();
    assert!(page.contains(r#""w":595"#), "{page}");
    assert!(!page.contains("595.0"));
}

#[test]
fn unbekanntes_bleibt_erhalten() {
    let bytes = zip_of(&[
        (
            "doc.json",
            r#"{"id":"a","title":"T","folder":"","created":1,"modified":2,"sources":[],"pages":[{"id":"p1","w":595,"h":842,"tpl":"LINED","neu":{"x":1}}],"zukunft":true}"#,
        ),
        (
            "pages/p1.json",
            r#"{"elements":[{"t":"s","id":"s1","pen":"BALLPOINT","c":-1,"w":2.5,"p":[1,2,0.5],"farbe2":7},{"t":"zz","id":"q","was":[1]}],"layer":3}"#,
        ),
        ("geheim/x.bin", "123"),
    ]);
    let f = KritzelFile::read(&bytes).unwrap();
    assert!(matches!(&f.pages["p1"].elements[1], Element::Unknown(_)));
    let out = entries(&f.write().unwrap());
    let get = |n: &str| -> Value {
        serde_json::from_slice(&out.iter().find(|(m, _)| m == n).unwrap().1).unwrap()
    };
    assert_eq!(get("doc.json")["zukunft"], Value::Bool(true));
    assert_eq!(get("doc.json")["pages"][0]["neu"]["x"], Value::from(1));
    let p = get("pages/p1.json");
    assert_eq!(p["layer"], Value::from(3));
    assert_eq!(p["elements"][0]["farbe2"], Value::from(7));
    assert_eq!(p["elements"][0]["t"], Value::from("s"));
    assert_eq!(p["elements"][1]["t"], Value::from("zz"));
    assert!(out.iter().any(|(n, d)| n == "geheim/x.bin" && d == b"123"));
}

#[test]
fn bak_dateien_als_rueckfall() {
    let bytes = zip_of(&[
        ("doc.json", "{kaputt"),
        (
            "doc.json.bak",
            r#"{"id":"b","pages":[{"id":"p1","w":1,"h":1,"tpl":"GRID"}]}"#,
        ),
        ("pages/p1.json", "{auch kaputt"),
        (
            "pages/p1.json.bak",
            r#"{"elements":[{"t":"x","id":"t1","text":"Hallo","x":1,"y":2,"size":16,"c":-16777216}]}"#,
        ),
    ]);
    let f = KritzelFile::read(&bytes).unwrap();
    assert_eq!(f.meta.id, "b");
    assert_eq!(f.pages["p1"].elements.len(), 1);
}

#[test]
fn fehlende_meta_ist_fehler() {
    assert!(KritzelFile::read(&zip_of(&[("x.json", "{}")])).is_err());
    assert!(KritzelFile::read(b"kein zip").is_err());
}
