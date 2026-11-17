//! Browser host of the same egui app: canvas/devices and import/export, no second UI.
use super::*;
use crate::pen::{Phase, Sample, Source};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, prelude::*};

#[derive(Default)]
struct WebState {
    ctx: Option<egui::Context>,
    samples: Vec<Sample>,
    signals: Vec<(String, bool)>,
    near: bool,
    down: bool,
    barrel: bool,
    eraser: bool,
    pos: egui::Pos2,
    import: Option<Vec<u8>>,
    export: bool,
    /// Folder fully read from the folder picker.
    folder: Option<Result<Option<FolderLoad>, String>>,
    folder_busy: bool,
    auto_tried: bool,
    callbacks: Vec<Closure<dyn FnMut(web_sys::PointerEvent)>>,
    runner: Option<eframe::WebRunner>,
}
thread_local! { static STATE:RefCell<WebState>=RefCell::default(); }

/// Folder access via the File System Access API (Edge/Chrome, only via localhost or HTTPS).
/// Only input and output here; what the app does with the files is handled by the shared code.
#[wasm_bindgen(inline_js = r#"
const roots = new Map(); let nextId = 1; let chain = Promise.resolve(); let pending = 0; let errors = [];
let stored = null;
function idb() { return new Promise((ok, fail) => { const r = indexedDB.open('kritzel-rust', 1);
  r.onupgradeneeded = () => r.result.createObjectStore('h'); r.onsuccess = () => ok(r.result); r.onerror = () => fail(r.error); }); }
async function idbDo(mode, f) { const db = await idb(); return new Promise((ok, fail) => {
  const t = db.transaction('h', mode); const req = f(t.objectStore('h')); t.oncomplete = () => ok(req && req.result); t.onerror = () => fail(t.error); }); }
const ready = idbDo('readonly', s => s.get('root')).then(h => { stored = h || null; }).catch(() => {});
async function load(handle) {
  let data = handle, created = false;
  if (handle.name !== '_data') {
    try { data = await handle.getDirectoryHandle('_data'); }
    catch (e) { if (e.name !== 'NotFoundError') throw e; data = await handle.getDirectoryHandle('_data', { create: true }); created = true; }
  }
  const files = [];
  async function walk(dir, prefix, deep) {
    for await (const [name, h] of dir.entries()) {
      if (h.kind === 'file') { const f = await h.getFile(); files.push(prefix + name, new Uint8Array(await f.arrayBuffer())); }
      else if (deep && name === '_blocks') await walk(h, prefix + name + '/', false);
    }
  }
  await walk(data, '', true);
  const id = nextId++; roots.set(id, data);
  return { id, name: handle.name, files, created };
}
async function within(data, rel, create) {
  const parts = rel.split('/'); const name = parts.pop(); let d = data;
  for (const p of parts) d = await d.getDirectoryHandle(p, { create });
  return [d, name];
}
function queue(rel, job) {
  pending++;
  chain = chain.then(job).catch(e => { errors.push(rel + ': ' + (e && e.message || e)); }).finally(() => { pending--; });
}
export function kritzel_folder_supported() { return typeof window.showDirectoryPicker === 'function'; }
export function kritzel_folder_stored() { return stored ? stored.name : ''; }
export async function kritzel_folder_pick() {
  if (!kritzel_folder_supported()) throw new Error('Dieser Browser kann keine Ordner öffnen. Bitte Edge oder Chrome über localhost oder HTTPS verwenden.');
  let h;
  try { h = await window.showDirectoryPicker({ id: 'kritzel', mode: 'readwrite' }); }
  catch (e) { if (e.name === 'AbortError') return null; throw e; }
  stored = h; idbDo('readwrite', s => s.put(h, 'root')).catch(() => {});
  return load(h);
}
export async function kritzel_folder_reconnect(ask) {
  await ready; if (!stored) return null;
  const opts = { mode: 'readwrite' };
  let state = await stored.queryPermission(opts);
  if (state !== 'granted' && ask) state = await stored.requestPermission(opts);
  if (state !== 'granted') { if (ask) throw new Error('Kein Zugriff auf den Ordner erlaubt.'); return null; }
  return load(stored);
}
export function kritzel_folder_write(id, rel, bytes) {
  const data = roots.get(id);
  queue(rel, async () => { const [d, name] = await within(data, rel, true);
    const w = await (await d.getFileHandle(name, { create: true })).createWritable(); await w.write(bytes); await w.close(); });
}
export function kritzel_folder_remove(id, rel) {
  const data = roots.get(id);
  queue(rel, async () => { try { const [d, name] = await within(data, rel, false); await d.removeEntry(name); }
    catch (e) { if (e.name !== 'NotFoundError') throw e; } });
}
export function kritzel_folder_pending() { return pending; }
export function kritzel_folder_errors() { const e = errors.join('\n'); errors = []; return e; }
window.addEventListener('beforeunload', e => { if (pending > 0) { e.preventDefault(); e.returnValue = ''; } });
"#)]
extern "C" {
    fn kritzel_folder_supported() -> bool;
    fn kritzel_folder_stored() -> String;
    #[wasm_bindgen(catch)]
    fn kritzel_folder_pick() -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(catch)]
    fn kritzel_folder_reconnect(ask: bool) -> Result<js_sys::Promise, JsValue>;
    fn kritzel_folder_write(id: u32, rel: &str, bytes: &js_sys::Uint8Array);
    fn kritzel_folder_remove(id: u32, rel: &str);
    fn kritzel_folder_pending() -> u32;
    fn kritzel_folder_errors() -> String;
}

pub(super) struct FolderLoad {
    id: u32,
    name: String,
    files: Vec<(String, Vec<u8>)>,
    created: bool,
}

fn js_error(error: JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

fn parse_load(value: JsValue) -> Result<Option<FolderLoad>, String> {
    if value.is_null() || value.is_undefined() {
        return Ok(None);
    }
    let get = |key: &str| js_sys::Reflect::get(&value, &JsValue::from_str(key)).map_err(js_error);
    let id = get("id")?.as_f64().ok_or("Ordner ohne Kennung.")? as u32;
    let name = get("name")?.as_string().unwrap_or_default();
    let created = get("created")?.as_bool().unwrap_or(false);
    let list: js_sys::Array = get("files")?.dyn_into().map_err(js_error)?;
    let mut files = Vec::with_capacity(list.length() as usize / 2);
    for i in (0..list.length()).step_by(2) {
        let path = list.get(i).as_string().unwrap_or_default();
        let bytes: js_sys::Uint8Array = list.get(i + 1).dyn_into().map_err(js_error)?;
        files.push((path, bytes.to_vec()));
    }
    Ok(Some(FolderLoad {
        id,
        name,
        files,
        created,
    }))
}

fn run_folder_load(start: impl FnOnce() -> Result<js_sys::Promise, JsValue> + 'static) {
    let busy = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().folder_busy, true));
    if busy {
        return;
    }
    // Call directly in the frame after the click, while the browser still honors the user action.
    let promise = start();
    wasm_bindgen_futures::spawn_local(async move {
        let result = match promise {
            Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .map_err(js_error)
                .and_then(parse_load),
            Err(error) => Err(js_error(error)),
        };
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.folder_busy = false;
            s.folder = Some(result);
        });
        repaint();
    });
}

/// Choose the Kritzel folder (contains `_data`), like "Ordner wählen" (choose folder) on the desktop.
pub fn pick_folder() {
    run_folder_load(kritzel_folder_pick);
}

/// Reconnect the last chosen folder; asks the browser for permission if needed.
pub fn reconnect_folder() {
    run_folder_load(|| kritzel_folder_reconnect(true));
}

/// For the header bar: folder picker available, remembered folder, pending writes, loading in progress.
pub fn folder_status() -> (bool, Option<String>, u32, bool) {
    let stored = kritzel_folder_stored();
    (
        kritzel_folder_supported(),
        (!stored.is_empty()).then_some(stored),
        kritzel_folder_pending(),
        STATE.with(|s| s.borrow().folder_busy),
    )
}
fn repaint() {
    STATE.with(|s| {
        if let Some(ctx) = &s.borrow().ctx {
            ctx.request_repaint();
        }
    });
}
pub fn open_dialog() {
    if let Some(element) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("open"))
    {
        if let Ok(element) = element.dyn_into::<web_sys::HtmlElement>() {
            element.click();
        }
    }
}

#[wasm_bindgen(js_name=startWeb)]
pub async fn start_web(canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
    for name in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "pointerleave",
        "lostpointercapture",
    ] {
        let canvas = canvas.clone();
        let target = canvas.clone();
        let callback = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(
            move |event: web_sys::PointerEvent| {
                if event.pointer_type() == "touch" {
                    // For a finger, `pointerdown` comes before `touchstart`, and eframe immediately computes a
                    // frame with a mouse click from it. The app would then take the swipe for a mouse motion (selection
                    // rectangle), the following touch events would abort it, and every second swipe would behave
                    // differently. So fingers arrive only via eframe's touch events, as on the desktop.
                    event.stop_immediate_propagation();
                    return;
                }
                if event.pointer_type() != "pen" {
                    return;
                }
                if name == "pointerdown" {
                    let _ = canvas.focus();
                }
                event.prevent_default();
                let bounds = canvas.get_bounding_client_rect();
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    let factor = s.ctx.as_ref().map_or(1., |ctx| {
                        canvas.width() as f32 / bounds.width() as f32 / ctx.pixels_per_point()
                    });
                    let pos = pos2(
                        (event.client_x() as f64 - bounds.left()) as f32 * factor,
                        (event.client_y() as f64 - bounds.top()) as f32 * factor,
                    );
                    if !pos.is_finite() {
                        return;
                    }
                    s.pos = pos;
                    let barrel = event.buttons() & 2 != 0;
                    if barrel != s.barrel {
                        s.signals.push(("BTN:PRIMARY".into(), barrel));
                        s.barrel = barrel;
                    }
                    s.eraser = event.buttons() & 32 != 0 || event.button() == 5;
                    let phase = match name {
                        "pointerdown" => {
                            let _ = canvas.set_pointer_capture(event.pointer_id());
                            s.down = true;
                            s.near = true;
                            Some(Phase::Down)
                        }
                        "pointermove" => {
                            s.near = true;
                            if s.down { Some(Phase::Move) } else { None }
                        }
                        "pointerup" => {
                            s.down = false;
                            Some(Phase::Up)
                        }
                        "pointercancel" | "lostpointercapture" => {
                            let was = s.down;
                            s.down = false;
                            s.near = false;
                            if was { Some(Phase::Cancel) } else { None }
                        }
                        _ => {
                            if !s.down {
                                s.near = false;
                            }
                            None
                        }
                    };
                    if let Some(phase) = phase {
                        s.samples.push(Sample {
                            time_ms: Some(event.time_stamp()),
                            captured_at: Some(web_time::Instant::now()),
                            phase,
                            src: Source::Stift,
                            pos,
                            pressure: event.pressure(),
                        });
                    }
                });
                repaint();
            },
        );
        target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
        STATE.with(|s| s.borrow_mut().callbacks.push(callback));
    }
    let runner = eframe::WebRunner::new();
    runner
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| {
                STATE.with(|s| s.borrow_mut().ctx = Some(cc.egui_ctx.clone()));
                Ok(Box::new(App::new(cc, None)))
            }),
        )
        .await?;
    STATE.with(|s| s.borrow_mut().runner = Some(runner));
    Ok(())
}

#[wasm_bindgen(js_name=importNotebook)]
pub fn import_notebook(bytes: Vec<u8>) -> Result<(), JsValue> {
    KritzelFile::read(&bytes).map_err(|e| JsValue::from_str(&e.to_string()))?;
    STATE.with(|s| s.borrow_mut().import = Some(bytes));
    repaint();
    Ok(())
}
#[wasm_bindgen(js_name=exportNotebook)]
pub fn export_notebook() {
    STATE.with(|s| s.borrow_mut().export = true);
    repaint();
}

type WebPenFrame = (Vec<Sample>, bool, bool, Vec<(String, bool)>, egui::Pos2);
pub fn drain_pen() -> WebPenFrame {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        (
            std::mem::take(&mut s.samples),
            s.near,
            s.eraser,
            std::mem::take(&mut s.signals),
            s.pos,
        )
    })
}
pub fn cancel_pen() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.down {
            let pos = s.pos;
            s.samples.push(Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                phase: Phase::Cancel,
                src: Source::Stift,
                pos,
                pressure: 0.,
            });
        }
        if s.barrel {
            s.signals.push(("BTN:PRIMARY".into(), false));
        }
        s.down = false;
        s.near = false;
        s.barrel = false;
        s.eraser = false;
    });
}
/// Write changed files back to the connected folder and report write errors.
fn flush_folder(app: &mut App) {
    for op in crate::host::fs::take_folder_ops() {
        match op {
            crate::host::fs::FolderOp::Write(id, rel, bytes) => {
                kritzel_folder_write(id, &rel, &js_sys::Uint8Array::from(&bytes[..]));
            }
            crate::host::fs::FolderOp::Remove(id, rel) => kritzel_folder_remove(id, &rel),
        }
    }
    let errors = kritzel_folder_errors();
    if !errors.is_empty() {
        app.toast(format!(
            "Im Ordner konnte nicht gespeichert werden:\n{errors}"
        ));
    }
}

/// Take over the loaded folder: save and close the open notebook, then switch the library to it.
fn mount_folder(app: &mut App, load: FolderLoad) {
    if let Some(ed) = &mut app.editor {
        if let Err(error) = ed.save() {
            app.toast(error);
            return;
        }
    }
    app.close_editor();
    if app.editor.is_some() {
        return;
    }
    // Whatever is still pending for the old folder goes out before the switch.
    flush_folder(app);
    let root = crate::host::fs::mount(load.id, &load.name, load.files);
    app.cfg.root = Some(root);
    app.refresh_library_location();
    app.toast(if load.created {
        format!("Ordner „{}“ verbunden, „_data“ wurde angelegt.", load.name)
    } else {
        format!("Ordner „{}“ verbunden.", load.name)
    });
}

pub(super) fn handle_requests(app: &mut App) {
    let (import, export, folder, auto) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let auto = !std::mem::replace(&mut s.auto_tried, true);
        (
            s.import.take(),
            std::mem::take(&mut s.export),
            s.folder.take(),
            auto,
        )
    });
    if auto {
        // If the browser kept the permission, the last folder is back right away.
        run_folder_load(|| kritzel_folder_reconnect(false));
    }
    match folder {
        Some(Ok(Some(load))) => mount_folder(app, load),
        Some(Err(error)) => app.toast(error),
        Some(Ok(None)) | None => {}
    }
    if let Some(bytes) = import {
        let result = (|| {
            if let Some(ed) = &mut app.editor {
                ed.save()?;
            }
            // Into the connected folder, otherwise into browser storage.
            let data = app.cfg.prepare_data_directory()?;
            let path = data.join(format!("import-{}.kritzel", now_ms()));
            crate::host::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            app.open(&path);
            app.lib.scan();
            Ok::<_, String>(())
        })();
        if let Err(error) = result {
            app.toast(error);
        }
    }
    if export {
        let mut save_error = None;
        let result = (|| {
            let ed = app.editor.as_mut().ok_or("Zuerst ein Heft öffnen.")?;
            save_error = ed.save().err();
            let bytes = ed.file.write().map_err(|e| e.to_string())?;
            download(&bytes, &format!("{}.kritzel", ed.file.meta.title))
                .map_err(|e| format!("Export fehlgeschlagen: {e:?}"))
        })();
        if let Err(error) = result {
            app.toast(error);
        } else if let Some(error) = save_error {
            app.toast(format!(
                "Heft exportiert. Lokales Speichern fehlgeschlagen: {error}"
            ));
        }
    }
}
/// After the frame: write back this frame's changes.
pub(super) fn end_frame(app: &mut App) {
    flush_folder(app);
}
pub(crate) fn download(bytes: &[u8], name: &str) -> Result<(), JsValue> {
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence(&parts)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let result = (|| {
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or_else(|| JsValue::from_str("Kein Browserdokument"))?;
        let link = document
            .create_element("a")?
            .dyn_into::<web_sys::HtmlAnchorElement>()?;
        link.set_href(&url);
        link.set_download(name);
        link.click();
        Ok(())
    })();
    web_sys::Url::revoke_object_url(&url)?;
    result
}
