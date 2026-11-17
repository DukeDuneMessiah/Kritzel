# kritzel-ffi – core bindings for Kotlin and Swift

UniFFI bridge from `kritzel-core` to Kotlin and Swift. The Kritzel apps themselves (desktop, browser, Android) use the core
directly through the shared Rust UI `kritzel_ui`; this crate is kept ready for native mobile hosts (iOS later) and small platform
helpers. It is built and tested in CI (`core.yml`). Generated bindings are checked in under `bindings/kotlin` and
`bindings/swift`.

## Testing

```sh
cargo test -p kritzel-ffi
```

The Rust tests cover the archive round trip including unknown fields/files, `study.json`/`endless.json`, the backup fallback,
reloading sources, invalid paths/IDs and the pen/favorites bindings.

## Interfaces

| Task | Binding |
|---|---|
| Pack a document folder | `packDirectory(sourceDir, targetFile, excludeSources)` |
| Extract an archive into an empty staging folder | `extractArchive(archivePath, stagingDir)` → validated header as JSON |
| Validate an ID as a file name | `validateDocumentId(id)` |
| Compute dragged shapes (all eight shapes) | `shapeControls(kind, x1, y1, x2, y2)` |
| Notebook in memory | `Doc.read(bytes)`, `Doc.fromMeta(metaJson)`, `write()` |
| Header, pages, entries | `metaJson`, `setMetaJson`, `pageJson`, `setPageJson`, `entry`, `setEntry`, `removePage` |
| Library | `readMeta(bytes)` |
| Clip/outline/merge | `trimClip`, `clipScale`, `shapePoints`, `mergeElements` |

Unknown entries and JSON fields are preserved during archive exchange, without holding whole PDFs in RAM.

**Wet ink geometry:** `WetInkGeometry` with `push(x, y, radius)`, `takeUpdate()` and `reset()`. Append `InkMeshUpdate.prefix`
once, replace the old `tail`. Meshes contain xy pairs, edge coverage and indices. `inkWidthFactor` provides the shared pressure
curves. The host supplies render coordinates and color; these temporary meshes do not belong in the archive. The Rust UI uses
the same `StrokeTessellator` directly.

**Prediction:** `InkPredictor(mmPerUnit)` with `beginStroke`, `push(dtMs, x, y)`, `endStroke`, `cancel` and `prediction(capMs)`
→ `InkPrediction(dx, dy, horizonMs)`. It is the same Rust code as in the app. Do not store prediction points. Details and
time limits: [ADAPTIVE_PREDICTION.md](../docs/stift-latenz/ADAPTIVE_PREDICTION.md).

**Pen buttons:** `PenSignals` wraps the shared `SignalRouter`: `configure(settingsJson)`, `emit(signal, down, nowMs)`,
`tick(nowMs)`, `deadline()`, `isMapped(signal)`, `cancel()` return JSON actions with `id` and optional `held`. The host supplies
monotonic milliseconds, schedules the next timer and ends the state on focus/document changes. `penActionCatalogJson()` returns
the same action catalog as the app.

**Pen favorites:** `penPresetsJson(settingsJson, requestJson)` supports `read`, `add`, `replace`, `remove`, `move`, `cycle`;
response: settings with preserved extra fields, favorites, `changed`, optional `selected` index. The types and file rules live
only in `kritzel-core`.

## Regenerating bindings after changes

Doc comments are part of the UniFFI checksums, so regenerate the bindings after changing the API or its doc comments. Only the
bindings generator needs the feature `bindgen`.

Reproducible call including whitespace normalization: `python3 kritzel-ffi/tools/generate-bindings.py`. The individual commands
behind it:

```sh
cargo build -p kritzel-ffi --features bindgen
cargo run -p kritzel-ffi --features bindgen --bin uniffi-bindgen -- generate --library target/debug/libkritzel_ffi.so --language kotlin --out-dir kritzel-ffi/bindings/kotlin --no-format
cargo run -p kritzel-ffi --features bindgen --bin uniffi-bindgen -- generate --library target/debug/libkritzel_ffi.so --language swift --out-dir kritzel-ffi/bindings/swift --no-format
```

Under Windows `kritzel_ffi.dll`, under macOS `libkritzel_ffi.dylib` instead of `.so`.

## iOS (prepared)

Swift bindings exist; there is no iOS app or device check yet. `cargo build -p kritzel-ffi --release --target aarch64-apple-ios
--lib` produces the library for a later Xcode project.
