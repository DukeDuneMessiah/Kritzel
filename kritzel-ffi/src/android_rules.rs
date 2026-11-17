//! Rules that used to live only in the legacy Android app (Kotlin), now from the core: sync decision,
//! backup, handwriting search, charts, PDF highlighting and library. All stateless: structures as
//! JSON text as in the other bridges, numbers as lists.

use super::{err, KritzelError};
use kritzel_core::{
    backup, conflict, diagram, diagram_edit, ink_grouping, ink_search, library, model,
    notebook_new, sync_decision, text_marker,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

// ---------- Sync ----------

fn remote_name(r: sync_decision::Remote) -> &'static str {
    match r {
        sync_decision::Remote::Same => "same",
        sync_decision::Remote::SameNewStamp => "sameNewStamp",
        sync_decision::Remote::Changed => "changed",
        sync_decision::Remote::Unsure => "unsure",
    }
}

fn remote_parse(s: &str) -> Option<sync_decision::Remote> {
    Some(match s {
        "same" => sync_decision::Remote::Same,
        "sameNewStamp" => sync_decision::Remote::SameNewStamp,
        "changed" => sync_decision::Remote::Changed,
        "unsure" => sync_decision::Remote::Unsure,
        _ => return None,
    })
}

/// State of the remote version: `same`, `sameNewStamp`, `changed` or `unsure`.
#[uniffi::export]
pub fn sync_remote_state(
    remote_hash: Option<String>,
    remote_modified: String,
    known_hash: Option<String>,
    known_modified: Option<String>,
) -> String {
    remote_name(sync_decision::remote(
        remote_hash.as_deref(),
        &remote_modified,
        known_hash.as_deref(),
        known_modified.as_deref(),
    ))
    .into()
}

/// Decision per notebook: `nothing`, `upload`, `download` or `conflict`. `remote` = `None`: no remote version.
#[uniffi::export]
pub fn sync_decide(
    ever_uploaded: bool,
    local_changed: bool,
    remote: Option<String>,
) -> Result<String, KritzelError> {
    let remote = match remote {
        Some(r) => Some(remote_parse(&r).ok_or_else(|| err(format!("Unbekannter Zustand „{r}“")))?),
        None => None,
    };
    Ok(
        match sync_decision::decide(ever_uploaded, local_changed, remote) {
            sync_decision::Action::Nothing => "nothing",
            sync_decision::Action::Upload => "upload",
            sync_decision::Action::Download => "download",
            sync_decision::Action::Conflict => "conflict",
        }
        .into(),
    )
}

/// Does the sync note only need to be updated?
#[uniffi::export]
pub fn sync_needs_refresh(
    remote: Option<String>,
    remote_hash: Option<String>,
    known_hash: Option<String>,
) -> bool {
    sync_decision::needs_refresh(
        remote.as_deref().and_then(remote_parse),
        remote_hash.as_deref(),
        known_hash.as_deref(),
    )
}

/// Real conflict? `sameAsSynced`, `sameAsLocal` or `real`.
#[uniffi::export]
pub fn sync_conflict(
    remote_doc_modified: Option<i64>,
    local_modified: i64,
    synced_local_modified: i64,
) -> String {
    match sync_decision::conflict(remote_doc_modified, local_modified, synced_local_modified) {
        sync_decision::Conflict::SameAsSynced => "sameAsSynced",
        sync_decision::Conflict::SameAsLocal => "sameAsLocal",
        sync_decision::Conflict::Real => "real",
    }
    .into()
}

/// Unique PDF paths per notebook. `docs_json`: `[{id,title,folder,created}]`; result: `{id: path}`.
#[uniffi::export]
pub fn sync_pdf_paths(
    docs_json: String,
    marked: Vec<String>,
    root: String,
) -> Result<String, KritzelError> {
    let docs: Vec<Value> = serde_json::from_str(&docs_json).map_err(err)?;
    let docs: Vec<sync_decision::PdfDoc> = docs
        .iter()
        .map(|d| sync_decision::PdfDoc {
            id: d["id"].as_str().unwrap_or(""),
            title: d["title"].as_str().unwrap_or(""),
            folder: d["folder"].as_str().unwrap_or(""),
            created: d["created"].as_i64().unwrap_or(0),
        })
        .collect();
    let marked = marked.into_iter().collect();
    serde_json::to_string(&sync_decision::pdf_paths(&docs, &marked, &root)).map_err(err)
}

/// Normalize the sync note (reads and writes `sync_state.json`, unknown fields are kept).
#[uniffi::export]
pub fn sync_state_normalize(text: String) -> Result<String, KritzelError> {
    Ok(kritzel_core::sync_state::SyncState::read(&text)
        .map_err(err)?
        .write())
}

// ---------- Backup ----------

#[uniffi::export]
pub fn backup_due(enabled: bool, last_backup_ms: i64, now_ms: i64) -> bool {
    backup::due(enabled, last_backup_ms, now_ms)
}

#[uniffi::export]
pub fn backup_includes(path: String) -> bool {
    backup::includes(&path)
}

#[uniffi::export]
pub fn backup_safe_path(name: String) -> bool {
    backup::safe_path(&name)
}

/// Names of the backups to delete (the `keep` newest stay). `names` and `times` belong together in pairs.
#[uniffi::export]
pub fn backup_to_delete(names: Vec<String>, times: Vec<i64>, keep: u32) -> Vec<String> {
    let list: Vec<(String, i64)> = names.into_iter().zip(times).collect();
    backup::to_delete(&list, keep as usize)
}

// ---------- Handwriting search ----------

/// Group lines. `strokes`: x, y, pressure per stroke. Result: `{blocks:[{strokes,width,height,x0,y0,x1,y1,slope,icpt,lh}],skipped}`.
#[uniffi::export]
pub fn ink_group(strokes: Vec<Vec<f32>>, page_w: f32) -> Result<String, KritzelError> {
    let g = ink_grouping::group(&strokes, page_w);
    let blocks: Vec<Value> = g
        .blocks
        .iter()
        .map(|b| {
            json!({"strokes": b.strokes, "width": b.width, "height": b.height, "x0": b.x0, "y0": b.y0,
                   "x1": b.x1, "y1": b.y1, "slope": b.slope, "icpt": b.icpt, "lh": b.lh})
        })
        .collect();
    serde_json::to_string(&json!({"blocks": blocks, "skipped": g.skipped})).map_err(err)
}

#[uniffi::export]
pub fn ink_fingerprint(strokes: Vec<Vec<f32>>) -> String {
    ink_grouping::fingerprint(&strokes)
}

#[uniffi::export]
pub fn ink_normalize_text(text: String) -> String {
    kritzel_core::ink_text::norm(&text)
}

#[uniffi::export]
pub fn ink_clean_text(text: Option<String>) -> Option<String> {
    kritzel_core::ink_text::clean(text.as_deref())
}

/// Searches recognized lines. `rows_json`: `[{doc,page,x0,y0,x1,y1,a,b,lh,text,lang}]` sorted by notebook and page.
/// Result: `[{doc,page,snippet,rects:[[l,t,r,b]]}]`.
#[uniffi::export]
pub fn ink_search(
    rows_json: String,
    query: String,
    only_doc: Option<String>,
) -> Result<String, KritzelError> {
    let rows: Vec<Value> = serde_json::from_str(&rows_json).map_err(err)?;
    let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    let rows: Vec<ink_search::Row> = rows
        .iter()
        .map(|r| {
            ink_search::Row::new(
                r["doc"].as_str().unwrap_or(""),
                r["page"].as_str().unwrap_or(""),
                ink_search::IndexedLine {
                    lang: r["lang"].as_str().unwrap_or("").into(),
                    x0: f(r, "x0"),
                    y0: f(r, "y0"),
                    x1: f(r, "x1"),
                    y1: f(r, "y1"),
                    a: f(r, "a"),
                    b: f(r, "b"),
                    lh: f(r, "lh"),
                    text: r["text"].as_str().unwrap_or("").into(),
                },
            )
        })
        .collect();
    let hits: Vec<Value> = ink_search::search(&rows, &query, only_doc.as_deref())
        .into_iter()
        .map(|h| {
            let rects: Vec<[f32; 4]> = h.rects.iter().map(|r| [r.l, r.t, r.r, r.b]).collect();
            json!({"doc": h.doc, "page": h.page, "snippet": h.snippet, "rects": rects})
        })
        .collect();
    serde_json::to_string(&hits).map_err(err)
}

/// Highlight bars per line. `glyphs`: l, t, r, b per text piece; `path`: x, y of the pen path. Result: l, t, r, b per line.
#[uniffi::export]
pub fn text_marker_lines(glyphs: Vec<f64>, path: Vec<f64>) -> Vec<f64> {
    let boxes: Vec<_> = glyphs
        .as_chunks::<4>()
        .0
        .iter()
        .map(|g| kritzel_core::geom::Bounds {
            l: g[0],
            t: g[1],
            r: g[2],
            b: g[3],
        })
        .collect();
    text_marker::lines(&boxes, &path)
        .iter()
        .flat_map(|b| [b.l, b.t, b.r, b.b])
        .collect()
}

// ---------- Charts ----------

fn geo(element_json: &str) -> Result<diagram::Geo, KritzelError> {
    let d: model::Diagram = serde_json::from_str(element_json).map_err(err)?;
    Ok(diagram::Geo::from_element(&d))
}

/// Strokes of a chart (`g` element as JSON, digit set as `glyphJson`). Result: list of stroke elements.
#[uniffi::export]
pub fn diagram_build(element_json: String, glyph_json: String) -> Result<String, KritzelError> {
    let strokes = diagram::build(
        &geo(&element_json)?,
        &diagram::Glyphs::from_json(&glyph_json),
    );
    let elements: Vec<model::Element> = strokes.into_iter().map(model::Element::Stroke).collect();
    serde_json::to_string(&elements).map_err(err)
}

/// Axis values at a point on the page: `[x, y]` or empty.
#[uniffi::export]
pub fn diagram_value_at(element_json: String, x: f64, y: f64) -> Result<Vec<f64>, KritzelError> {
    Ok(diagram::value_at(&geo(&element_json)?, x, y).map_or(vec![], |(a, b)| vec![a, b]))
}

#[uniffi::export]
pub fn diagram_snap_point(element_json: String, x: f64, y: f64) -> Result<Vec<f64>, KritzelError> {
    let (a, b) = diagram::snap_point(&geo(&element_json)?, x, y);
    Ok(vec![a, b])
}

#[uniffi::export]
pub fn diagram_format_axis(value: f64, step: f64, log: bool) -> String {
    diagram::format_axis(value, step, log)
}

/// Height for equal scale in x and y; `None` if not applicable.
#[uniffi::export]
pub fn diagram_equal_scale_height(
    element_json: String,
    width: f64,
) -> Result<Option<f64>, KritzelError> {
    Ok(diagram::equal_scale_height(
        &geo(&element_json)?.spec,
        width,
    ))
}

fn edit_json(e: diagram_edit::Edit) -> Result<String, KritzelError> {
    serde_json::to_string(&json!({"removed": e.removed, "added": e.added})).map_err(err)
}

fn counter(prefix: String) -> impl FnMut() -> String {
    let mut n = 0;
    move || {
        n += 1;
        format!("{prefix}{n}")
    }
}

fn elements(json: &str) -> Result<Vec<model::Element>, KritzelError> {
    serde_json::from_str(json).map_err(err)
}

/// Make lines in the chart exact. Result: `{removed:[ids], added:[elements]}`; new IDs `<id_prefix><n>`.
#[uniffi::export]
pub fn diagram_snap_lines(
    element_json: String,
    page_elements_json: String,
    id_prefix: String,
) -> Result<String, KritzelError> {
    edit_json(
        diagram_edit::snap_lines(
            &geo(&element_json)?,
            &elements(&page_elements_json)?,
            counter(id_prefix),
        )
        .map_err(err)?,
    )
}

#[uniffi::export]
pub fn diagram_smooth_curves(
    element_json: String,
    page_elements_json: String,
    id_prefix: String,
) -> Result<String, KritzelError> {
    edit_json(
        diagram_edit::smooth_curves(
            &geo(&element_json)?,
            &elements(&page_elements_json)?,
            counter(id_prefix),
        )
        .map_err(err)?,
    )
}

/// Carry lines over to the new canvas (`old` → `new`).
#[uniffi::export]
pub fn diagram_remap_content(
    old_json: String,
    new_json: String,
    page_elements_json: String,
    id_prefix: String,
) -> Result<String, KritzelError> {
    edit_json(diagram_edit::remap_content(
        &geo(&old_json)?,
        &geo(&new_json)?,
        &elements(&page_elements_json)?,
        counter(id_prefix),
    ))
}

// ---------- Library ----------

/// Remove IDs permanently from the trash (`_library.json`).
#[uniffi::export]
pub fn library_forget_trashed(
    text: Option<String>,
    ids: Vec<String>,
) -> Result<String, KritzelError> {
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    library::forget_trashed(text.as_deref(), &ids).map_err(err)
}

fn metas(json: &str) -> Result<Vec<model::DocMeta>, KritzelError> {
    serde_json::from_str(json).map_err(err)
}

/// Conflict copy → original (empty if unknown). `metas_json`: list of notebook headers.
#[uniffi::export]
pub fn conflict_originals(metas_json: String) -> Result<String, KritzelError> {
    let m = metas(&metas_json)?;
    let refs: Vec<&model::DocMeta> = m.iter().collect();
    let map: BTreeMap<_, _> = conflict::conflict_originals(&refs).into_iter().collect();
    serde_json::to_string(&map).map_err(err)
}

/// Library stacks as lists of indices into `metas_json`.
#[uniffi::export]
pub fn notebook_stacks(
    metas_json: String,
    notebook_front: bool,
) -> Result<Vec<Vec<u32>>, KritzelError> {
    let m = metas(&metas_json)?;
    let refs: Vec<&model::DocMeta> = m.iter().collect();
    Ok(notebook_new::stacks(&refs, notebook_front)
        .into_iter()
        .map(|s| s.into_iter().map(|i| i as u32).collect())
        .collect())
}

/// Label of a card in the stack ("Gelöst 2", solved 2).
#[uniffi::export]
pub fn notebook_stack_caption(members_json: String, index: u32) -> Result<String, KritzelError> {
    let m = metas(&members_json)?;
    let refs: Vec<&model::DocMeta> = m.iter().collect();
    refs.get(index as usize)
        .map(|_| notebook_new::caption(&refs, index as usize))
        .ok_or_else(|| err("Index ausserhalb des Stapels"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_rules_cross_the_bridge() {
        let state = sync_remote_state(
            Some("sha1Hash:B".into()),
            "t1".into(),
            Some("sha1Hash:A".into()),
            Some("t1".into()),
        );
        assert_eq!(state, "changed");
        assert_eq!(sync_decide(true, true, Some(state)).unwrap(), "conflict");
        assert_eq!(sync_decide(false, false, None).unwrap(), "upload");
        assert!(sync_decide(true, true, Some("kaputt".into())).is_err());
        assert!(sync_needs_refresh(Some("sameNewStamp".into()), None, None));
        assert_eq!(sync_conflict(Some(3), 5, 3), "sameAsSynced");
        let paths = sync_pdf_paths(
            r#"[{"id":"a","title":"Serie","folder":"M","created":1}]"#.into(),
            vec!["a".into()],
            "K".into(),
        )
        .unwrap();
        assert!(paths.contains("K/M/\u{26A0} Serie.pdf"), "{paths}");
        assert!(sync_state_normalize("{\"zukunft\":1}".into())
            .unwrap()
            .contains("zukunft"));
    }

    #[test]
    fn backup_and_library_rules_cross_the_bridge() {
        assert!(backup_due(true, 0, 90_000_000));
        assert!(!backup_safe_path("../x".into()) && backup_includes("a.json".into()));
        let del = backup_to_delete(
            vec!["a".into(), "b".into(), "c".into(), "d".into()],
            vec![1, 4, 2, 3],
            3,
        );
        assert_eq!(del, ["a"]);
        let t = library_forget_trashed(
            Some(r#"{"trashed":["a","b"],"x":1}"#.into()),
            vec!["a".into()],
        )
        .unwrap();
        assert!(t.contains("\"b\"") && !t.contains("\"a\"") && t.contains("\"x\""));
        let metas = r#"[{"id":"t","title":"S","created":1,"pages":[]},
                        {"id":"s","title":"S – gelöst","created":2,"task":"t","pages":[]}]"#;
        assert_eq!(
            notebook_stacks(metas.into(), false).unwrap(),
            vec![vec![0, 1]]
        );
        assert_eq!(notebook_stack_caption(metas.into(), 1).unwrap(), "Gelöst");
        assert!(notebook_stack_caption(metas.into(), 9).is_err());
        assert!(conflict_originals(metas.into()).unwrap().starts_with('{'));
    }

    #[test]
    fn ink_and_marker_rules_cross_the_bridge() {
        let letter = |cx: f32| {
            vec![
                cx - 3.0,
                45.0,
                0.5,
                cx + 3.0,
                45.0,
                0.5,
                cx + 3.0,
                55.0,
                0.5,
                cx - 3.0,
                55.0,
                0.5,
            ]
        };
        let strokes: Vec<Vec<f32>> = (0..8).map(|k| letter(20.0 + 12.0 * k as f32)).collect();
        let g: Value = serde_json::from_str(&ink_group(strokes.clone(), 600.0).unwrap()).unwrap();
        assert_eq!(g["blocks"].as_array().unwrap().len(), 1);
        assert_eq!(ink_fingerprint(strokes.clone()), ink_fingerprint(strokes));
        assert_ne!(ink_fingerprint(letters_again()), ink_fingerprint(vec![]));
    }

    fn letters_again() -> Vec<Vec<f32>> {
        let letter = |cx: f32| {
            vec![
                cx - 3.0,
                45.0,
                0.5,
                cx + 3.0,
                45.0,
                0.5,
                cx + 3.0,
                55.0,
                0.5,
                cx - 3.0,
                55.0,
                0.5,
            ]
        };
        (0..8).map(|k| letter(20.0 + 12.0 * k as f32)).collect()
    }

    #[test]
    fn ink_search_and_text_helpers() {
        let rows = r#"[{"doc":"d","page":"p","x0":100,"y0":50,"x1":400,"y1":70,"a":0,"b":60,"lh":20,"text":"Der Hebel wirkt","lang":"de"}]"#;
        let hits: Value =
            serde_json::from_str(&ink_search(rows.into(), "hebel".into(), None).unwrap()).unwrap();
        assert_eq!(hits[0]["doc"], "d");
        assert_eq!(hits[0]["rects"].as_array().unwrap().len(), 1);
        assert_eq!(ink_normalize_text("Größe".into()), "grose");
        assert_eq!(ink_clean_text(Some("~~".into())), None);
        let bars = text_marker_lines(
            vec![0.0, 10.0, 10.0, 22.0, 12.0, 10.0, 22.0, 22.0],
            vec![0.0, 16.0, 22.0, 16.0],
        );
        assert_eq!(bars, vec![0.0, 10.0, 22.0, 22.0]);
    }

    #[test]
    fn diagram_rules_cross_the_bridge() {
        let el = r#"{"t":"g","id":"d","x":100,"y":50,"w":300,"h":200,"s":{}}"#;
        let glyphs = {
            let one = r#"{"w":0.5,"s":[[0.25,0,0.25,1]]}"#;
            let body: Vec<String> = "0123456789-,"
                .chars()
                .map(|c| format!("\"{c}\":{one}"))
                .collect();
            format!("{{{}}}", body.join(","))
        };
        let strokes: Vec<Value> =
            serde_json::from_str(&diagram_build(el.into(), glyphs).unwrap()).unwrap();
        assert!(strokes.len() > 40 && strokes[0]["t"] == "s");
        let v = diagram_value_at(el.into(), 250.0, 150.0).unwrap();
        assert_eq!(v.len(), 2);
        assert!(diagram_value_at(el.into(), -500.0, 0.0).unwrap().is_empty());
        assert_eq!(
            diagram_snap_point(el.into(), 250.0, 150.0).unwrap().len(),
            2
        );
        assert_eq!(diagram_format_axis(0.02, 1.0, true), "0,02");
        assert!(diagram_equal_scale_height(el.into(), 300.0)
            .unwrap()
            .is_some());
        let line = r#"[{"t":"s","id":"l","pen":"BALLPOINT","c":-1,"w":1,"p":[150,100,0.5,200,100.4,0.5,250,100,0.5]}]"#;
        let e: Value =
            serde_json::from_str(&diagram_snap_lines(el.into(), line.into(), "n".into()).unwrap())
                .unwrap();
        assert_eq!(e["removed"][0], "l");
        assert!(diagram_smooth_curves(el.into(), "[]".into(), "n".into()).is_ok());
        let new = r#"{"t":"g","id":"d","x":100,"y":50,"w":600,"h":200,"s":{}}"#;
        assert!(diagram_remap_content(el.into(), new.into(), line.into(), "n".into()).is_ok());
        assert!(diagram_build("kaputt".into(), "".into()).is_err());
    }
}

// ---------- Math mode ----------

fn math_ink(v: &Value) -> kritzel_core::math_mode::Ink {
    let pts = v["pts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_f64)
                .map(|x| x as f32)
                .collect()
        })
        .unwrap_or_default();
    kritzel_core::math_mode::Ink::new(v["id"].as_str().unwrap_or(""), pts)
}

fn math_num(v: &Value, k: &str) -> f32 {
    v[k].as_f64().unwrap_or(0.0) as f32
}

/// Math mode for the stroke just finished. Input (JSON): `{s:{id,pts}, ink:[{id,pts}], bars:[{id,x1,y,x2}],
/// roots:[{id,tx,top,base,endX}], locked:[ids]}`. Result: `{plan:{outs:[{isRoot,pts,meta,replaces,isStroke}],keepNew,
/// remove}|null, note}`.
#[uniffi::export]
pub fn math_process(input_json: String) -> Result<String, KritzelError> {
    use kritzel_core::math_mode as m;
    let v: Value = serde_json::from_str(&input_json).map_err(err)?;
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let ink: Vec<m::Ink> = list("ink").iter().map(math_ink).collect();
    let bars: Vec<m::BarRef> = list("bars")
        .iter()
        .map(|b| m::BarRef {
            id: b["id"].as_str().unwrap_or("").into(),
            x1: math_num(b, "x1"),
            y: math_num(b, "y"),
            x2: math_num(b, "x2"),
        })
        .collect();
    let roots: Vec<m::RootRef> = list("roots")
        .iter()
        .map(|r| m::RootRef {
            id: r["id"].as_str().unwrap_or("").into(),
            tx: math_num(r, "tx"),
            top: math_num(r, "top"),
            base: math_num(r, "base"),
            end_x: math_num(r, "endX"),
        })
        .collect();
    let locked = list("locked")
        .iter()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect();
    let (plan, note) = m::process(&math_ink(&v["s"]), &ink, &bars, &roots, &locked);
    let plan = plan.map(|p| {
        let outs: Vec<Value> = p
            .outs
            .iter()
            .map(|o| {
                let mark = match m::mark_of(o) {
                    m::MarkKind::Bar => "bar",
                    m::MarkKind::Root => "root",
                    m::MarkKind::Lock => "lock",
                };
                json!({"isRoot": o.is_root, "pts": o.pts, "meta": o.meta, "replaces": o.replaces, "isStroke": o.is_stroke, "mark": mark})
            })
            .collect();
        json!({"outs": outs, "keepNew": p.keep_new, "remove": p.remove})
    });
    serde_json::to_string(&json!({"plan": plan, "note": note})).map_err(err)
}

/// Key of the marker on the adjusted element (`"math": "bar" | "root" | "lock"`).
#[uniffi::export]
pub fn math_mark_key() -> String {
    kritzel_core::math_mode::MARK_KEY.into()
}

/// Markers of the adjusted signs from the marked elements of a page (list of elements as JSON). Result:
/// `{bars:[{id,x1,y,x2}], roots:[{id,tx,top,base,endX}], locked:[ids]}`, directly usable as input for `math_process`.
#[uniffi::export]
pub fn math_session(elements_json: String) -> Result<String, KritzelError> {
    let session = kritzel_core::math_mode::session_of(&elements(&elements_json)?);
    let bars: Vec<Value> = session
        .bars
        .iter()
        .map(|b| json!({"id": b.id, "x1": b.x1, "y": b.y, "x2": b.x2}))
        .collect();
    let roots: Vec<Value> = session
        .roots
        .iter()
        .map(|r| json!({"id": r.id, "tx": r.tx, "top": r.top, "base": r.base, "endX": r.end_x}))
        .collect();
    let mut locked: Vec<&String> = session.locked.iter().collect();
    locked.sort();
    serde_json::to_string(&json!({"bars": bars, "roots": roots, "locked": locked})).map_err(err)
}

/// Geometry of an already adjusted root stroke: `[tx, top, base, endX]` or empty.
#[uniffi::export]
pub fn math_root_geometry(pts: Vec<f32>) -> Vec<f32> {
    kritzel_core::math_mode::root_geometry(&pts).map_or(vec![], |g| g.to_vec())
}

#[cfg(test)]
mod math_tests {
    use super::*;

    #[test]
    fn math_mode_crosses_the_bridge() {
        // Two digit blocks and a stroke between them: fraction bar.
        let block = |id: &str, y: f64| {
            let pts: Vec<f64> = (0..8)
                .flat_map(|k| [100.0 + k as f64 * 3.0, y + (k % 3) as f64 * 4.0, 0.5])
                .collect();
            json!({"id": id, "pts": pts})
        };
        let bar_pts: Vec<f64> = (0..=30)
            .flat_map(|k| [90.0 + k as f64 * 3.0, 100.0, 0.5])
            .collect();
        let bar = json!({"id": "b", "pts": bar_pts});
        let input = json!({"s": bar, "ink": [block("n", 80.0), block("d", 108.0), bar]});
        let out: Value = serde_json::from_str(&math_process(input.to_string()).unwrap()).unwrap();
        assert!(out["plan"]["outs"][0]["isRoot"] == false, "{out}");
        assert_eq!(out["plan"]["outs"][0]["pts"].as_array().unwrap().len(), 4);
        let lone: Value =
            serde_json::from_str(&math_process(json!({"s": bar_pts_only()}).to_string()).unwrap())
                .unwrap();
        assert!(lone["plan"].is_null());
        assert_eq!(out["plan"]["outs"][0]["mark"], "bar");
        assert!(math_root_geometry(vec![0.0; 6]).is_empty());
        assert!(math_process("kaputt".into()).is_err());
        assert_eq!(math_mark_key(), "math");
        let els = r#"[{"t":"f","id":"b","k":"LINE","pen":"BALLPOINT","c":-1,"w":2,"p":[1,5,9,5],"math":"bar"},
                      {"t":"s","id":"u","pen":"BALLPOINT","c":-1,"w":2,"p":[0,0,0.5,1,1,0.5],"math":"lock"},
                      {"t":"s","id":"x","pen":"BALLPOINT","c":-1,"w":2,"p":[0,0,0.5,1,1,0.5]}]"#;
        let sess: Value = serde_json::from_str(&math_session(els.into()).unwrap()).unwrap();
        assert_eq!(sess["bars"][0]["x2"], 9.0);
        assert_eq!(sess["locked"][0], "u");
        assert!(sess["roots"].as_array().unwrap().is_empty());
    }

    fn bar_pts_only() -> Value {
        let pts: Vec<f64> = (0..=30)
            .flat_map(|k| [90.0 + k as f64 * 3.0, 100.0, 0.5])
            .collect();
        json!({"id": "b", "pts": pts})
    }
}

// ---------- Curve dragging ----------

/// Curve being grabbed while dragging (Android "Kurve ziehen", drag curve).
#[derive(uniffi::Object)]
pub struct CurveWarp {
    inner: kritzel_core::curve_warp::Warp,
    element_id: String,
}

/// Nearest curve within grab range: `{id, index}` of the element and grab point, otherwise empty.
#[uniffi::export]
pub fn curve_warp_nearest(
    elements_json: String,
    x: f64,
    y: f64,
    reach: f64,
) -> Result<String, KritzelError> {
    let els = elements(&elements_json)?;
    let hit = kritzel_core::curve_warp::nearest_point(&els, x, y, reach);
    let out = hit.map(|h| {
        let id = match &els[h.element] {
            model::Element::Stroke(s) => s.id.clone(),
            _ => String::new(),
        };
        json!({"id": id, "pointIndex": h.index, "distance": h.distance,
               "x": h.stroke.p[h.index * 3], "y": h.stroke.p[h.index * 3 + 1]})
    });
    serde_json::to_string(&out).map_err(err)
}

/// Starts dragging on the curve that [`curve_warp_nearest`] finds; `None` if none is within grab range.
/// `diagram_json`: chart containing a straight line (empty = none).
#[uniffi::export]
pub fn curve_warp_begin(
    elements_json: String,
    x: f64,
    y: f64,
    reach: f64,
    diagram_json: Option<String>,
) -> Result<Option<std::sync::Arc<CurveWarp>>, KritzelError> {
    let els = elements(&elements_json)?;
    let Some(hit) = kritzel_core::curve_warp::nearest_point(&els, x, y, reach) else {
        return Ok(None);
    };
    let diagram = diagram_json.as_deref().map(geo).transpose()?;
    let element_id = hit.stroke.id.clone();
    let inner = kritzel_core::curve_warp::Warp::begin(&hit, x, y, diagram);
    Ok(Some(std::sync::Arc::new(CurveWarp { inner, element_id })))
}

#[uniffi::export]
impl CurveWarp {
    /// ID of the stroke being replaced.
    pub fn element_id(&self) -> String {
        self.element_id.clone()
    }

    /// Initial position of the grip `[x, y]`.
    pub fn anchor(&self) -> Vec<f64> {
        let (x, y) = self.inner.anchor();
        vec![x, y]
    }

    /// New points (x, y, pressure) and grip position `[x, y]` at the end of the list.
    pub fn move_to(&self, x: f64, y: f64) -> Vec<f64> {
        let (mut pts, (gx, gy)) = self.inner.move_to(x, y);
        pts.extend([gx, gy]);
        pts
    }

    /// The deformed stroke as element JSON under `new_id`.
    pub fn result_json(&self, x: f64, y: f64, new_id: String) -> Result<String, KritzelError> {
        serde_json::to_string(&model::Element::Stroke(self.inner.result(x, y, &new_id)))
            .map_err(err)
    }
}

#[cfg(test)]
mod curve_tests {
    use super::*;

    #[test]
    fn curve_warp_crosses_the_bridge() {
        let line =
            r#"[{"t":"s","id":"l","pen":"BALLPOINT","c":-1,"w":1,"p":[100,100,0.5,200,100,0.5]}]"#;
        let found: Value =
            serde_json::from_str(&curve_warp_nearest(line.into(), 195.0, 102.0, 26.0).unwrap())
                .unwrap();
        assert_eq!(found["id"], "l");
        assert!(curve_warp_nearest(line.into(), 500.0, 500.0, 26.0).unwrap() == "null");
        let w = curve_warp_begin(line.into(), 195.0, 102.0, 26.0, None)
            .unwrap()
            .unwrap();
        assert_eq!(w.element_id(), "l");
        let moved = w.move_to(215.0, 80.0);
        // Grip was at (195, 102), target (215, 80): the grabbed end (200, 100) moves by (+20, −22).
        assert_eq!(&moved[moved.len() - 2..], &[220.0, 78.0], "{moved:?}");
        let el: Value =
            serde_json::from_str(&w.result_json(215.0, 80.0, "n".into()).unwrap()).unwrap();
        assert_eq!(el["id"], "n");
        assert!(curve_warp_begin(line.into(), 900.0, 900.0, 26.0, None)
            .unwrap()
            .is_none());
    }
}
