# Shared Rust UI in the browser

This preview builds **the same `kritzel_ui` library** as the native desktop app.
`src/editor*.rs`, `settings_ui.rs`, the library, the rendering code and `kritzel-core` are compiled together.
`src/main.rs` is only the native entry point; `src/web.rs` binds the UI to a browser canvas.

```powershell
node kritzel-desktop/web/build.mjs
py -3 -m http.server 4174 --bind 127.0.0.1 --directory kritzel-desktop/web
```

Then open `http://127.0.0.1:4174` in a WebGPU-capable browser. The build needs the Rust target `wasm32-unknown-unknown` and
the wasm-bindgen CLI in the version from `kritzel-desktop/Cargo.toml` (currently 0.2.130). Reload an already open preview
after the build. The tab title shows the time of the loaded WASM artifact, provided the server supplies the timestamp.

**Folders as on the desktop (since 2026-11-09):** In Edge or Chrome via `localhost`/`127.0.0.1` or HTTPS, "Ordner wählen …"
(choose folder; in the header bar, the library title, or "Ordner wählen" in the empty library) connects a Kritzel folder with
`_data`. If `_data` is missing, it is created; `_data` itself can also be chosen. The browser host reads `_data`
(notebooks, `_library.json`, `_folders.json`, `_blocks/`) into memory once; the shared UI works on it synchronously as on the
desktop, and after each frame the changed files are written back to the folder (`src/folder_mirror.rs`, bridge in
`src/web.rs`). Intermediate files for atomic saving never reach the disk. The folder is remembered: if the browser keeps the
permission, it is back right after reloading, otherwise "„Name“ wieder verbinden" (reconnect "name") appears. While writes are
still pending, the header bar shows "speichert …" (saving) and the browser asks before closing.

Limits: the whole content of `_data` is held in memory, so very large storage locations need correspondingly much RAM.
Changes that another program makes in the folder at the same time are only seen by the preview after reconnecting.
Linked tables and subject storage locations (`Ablagen`) are not available in the browser yet. Without a connected folder, the
provisional browser storage with notebook import/export remains (no guaranteed quota for large notebooks). PDFs are rendered
synchronously in this browser host; a web worker will follow. The legacy TypeScript app remains reference only (archived since
2026-11-12).

**PDF export (since 2026-11-09):** Share › "Als PDF exportieren …" (export as PDF) opens the same dialog as on the desktop. In the
browser the vector export is available as a download, and a notebook that is exactly one PDF exports to the original (the
background stays vector). Other pages with a PDF background and endless pages need the image output and only work on the
desktop (or with "PDF-Hintergründe" (PDF backgrounds) switched off). "Seite als Bild teilen" (share page as image) is not
available in the browser yet. The system dialogs for folders (switching the Kritzel folder, subject folders) return nothing in
the browser; folders are connected with "Ordner wählen …" (see above).

Without Node (e.g. in WSL), run the same two steps as `build.mjs` directly:

```bash
CARGO_INCREMENTAL=0 cargo build --locked --release -p kritzel-desktop --lib --target wasm32-unknown-unknown
wasm-bindgen target/wasm32-unknown-unknown/release/kritzel_ui.wasm --target web --out-dir kritzel-desktop/web/pkg --out-name kritzel_ui
python3 -m http.server 4174 --bind 127.0.0.1 --directory kritzel-desktop/web
```

From a Windows browser to a server in WSL: start with `--bind 0.0.0.0` and open `http://localhost:4174`. The WSL address
(`hostname -I`) also works, but is not a secure origin for the browser; WebGPU and folder selection are then only available
with `edge://flags/#unsafely-treat-insecure-origin-as-secure`. If `cargo build` fails, `wasm-bindgen` keeps producing an old
package: run both steps only in sequence with `&&` (or `set -o pipefail`).

Changes to the shared Rust modules take effect on desktop and browser after the respective rebuild.
Only real platform bindings need separate adjustment. Mobile bindings are prepared;
Android/iOS hosts of the same UI follow later.

**Browser smoke test:** `cd kritzel-desktop/web && npm install && npx playwright install chromium && npm test` (after the build).
It imports a notebook, draws with pressure, checks finger vs. "nur Stift" (pen only), exports and reopens; screenshots under
`target/rust-web-qa/`. Playwright and JSZip are in the folder's own `package.json` (previously taken from `kritzel-web`).
