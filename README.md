# Kritzel

Kritzel is a pen-first app for handwritten notes and annotating PDFs. Windows, Linux, the browser and Android are built from
**one** Rust codebase: a shared core (`kritzel-core`) and a shared UI (`kritzel-desktop`, egui + wgpu). The stroke must appear
under the pen as fast as possible; that takes priority over everything else, see the
[performance rules](docs/stift-latenz/PERFORMANCE_RULES.md).

Highlights:

- Native desktop app for Windows and Linux (no WebView), the same UI as a WebAssembly app in the browser and as the new
  Android app.
- Own `.kritzel` notebook format (ZIP with JSON pages) with per-element 3-way merge for sync conflicts.
- Sync via a normal folder (Nextcloud/OneDrive clients) or directly with OneDrive and Nextcloud (WebDAV).
- Write directly on PDFs (notes are stored as an incremental update inside the same PDF), PDF export, OneNote import.
- Low-latency pen pipeline with stroke prediction, shape recognition, text boxes, paper templates, endless pages.

Anyone working on the code (human or AI agent) reads [AGENTS.md](AGENTS.md) and [ARCHITECTURE.md](ARCHITECTURE.md) first.

## Repository structure

| Folder | Contents |
|---|---|
| `kritzel-core/` | Rust core without UI: format `.kritzel` v1, geometry, selection, clip, merge/conflicts, sync rules (OneDrive, Nextcloud), PDF (feature `pdf`), pen prediction. Golden files from the legacy Android app in `tests/golden/` |
| `kritzel-desktop/` | Shared UI `kritzel_ui`: native app for Windows/Linux (`src/main.rs`), browser host as WebAssembly (`src/web.rs`, `web/`), Android host (`run_android`). Patched copies of `winit`, `egui-wgpu`, `octotablet` under `vendor/` |
| `kritzel-android/` | **New Android app** ("Kritzel Neu", `ch.kritzel.rust`): launcher for the shared UI, APK build without Gradle |
| `kritzel-ffi/` | UniFFI bindings of the core for Kotlin and Swift (iOS prepared) |
| `docs/` | Project documentation (overview below) |
| `tools/`, `trainingsdaten/` | Measurement and training tools; prediction corpus and Linux/Windows device comparison (recordings are local-only, only the READMEs are published) |
| `claude/` | Example notebooks per visible feature (`beispiele/`) and pen designs (`stift-entwuerfe/`) |

## Build and test

```bash
cargo run --release -p kritzel-desktop                     # native app (notebook or folder as argument possible)
cargo test -p kritzel-core && cargo test -p kritzel-desktop
cargo clippy -p kritzel-core -p kritzel-ffi -p kritzel-desktop --all-targets -- -D warnings
node kritzel-desktop/web/build.mjs                         # browser host, see kritzel-desktop/web/README.md
bash kritzel-android/build-apk.sh                          # Android app, see docs/ANDROID.md
```

Launching, WSL, Windows build from WSL and pen diagnostics (F12): [kritzel-desktop/README.md](kritzel-desktop/README.md).
CI (`.github/workflows/`): `core.yml` (core and FFI, also wasm32), `desktop.yml` (UI, Windows and Linux).

## Documentation

1. [AGENTS.md](AGENTS.md): binding working rules (speed, tablet check, example notebooks, commit lines "Tempo:"/"Tablet:").
2. [ARCHITECTURE.md](ARCHITECTURE.md): where logic goes, layers, file format, conflicts, UI, toolkit, code rules.
3. Android app: [docs/ANDROID.md](docs/ANDROID.md) (build, status),
   [docs/PLATFORM_DIFFERENCES.md](docs/PLATFORM_DIFFERENCES.md) (tablet ↔ PC, check rule).
4. Wishes and plans: [docs/FEATURE_WISHES.md](docs/FEATURE_WISHES.md), [docs/PEN_FUN_PLAN.md](docs/PEN_FUN_PLAN.md),
   [docs/PRODUCT_PLAN.md](docs/PRODUCT_PLAN.md) (from tool to product, preliminary name research).
5. [docs/NEXTCLOUD.md](docs/NEXTCLOUD.md): direct Nextcloud sync; [docs/ONENOTE_IMPORT.md](docs/ONENOTE_IMPORT.md): OneNote
   import; [docs/RESEARCH.md](docs/RESEARCH.md): sources and earlier attempts.
6. Pen latency: [overview](docs/stift-latenz/README.md), [performance rules](docs/stift-latenz/PERFORMANCE_RULES.md) (binding),
   [Linux in a window with VRR](docs/stift-latenz/LINUX_VRR_2026-11-14.md),
   [context prediction](docs/stift-latenz/ADAPTIVE_PREDICTION.md),
   [prediction and pipeline report](docs/stift-latenz/PREDICTION_AND_PIPELINE_2026-11-07.md),
   [Linux path](docs/stift-latenz/LINUX_PATH_2026-11-07.md), [next steps](docs/stift-latenz/NEXT_STEPS.md),
   [Windows findings](docs/stift-latenz/WINDOWS_FINDINGS.md).
8. [trainingsdaten/README.md](trainingsdaten/README.md): prediction recordings, checksums, training.
9. [claude/beispiele/README.md](claude/beispiele/README.md): example notebooks with generator tests.

## Legacy apps

Kritzel started as two separate apps: a Kotlin Android app (`Kritzel/`, "legacy Android app") and a TypeScript web app
(`kritzel-web/`, with a Tauri shell), plus a WASM bridge (`kritzel-wasm/`) and a Raspberry Pi relay (`kritzel-relay/`). They
are no longer developed and are not part of this repository. Paths like `Kritzel/app/…` or `kritzel-web/src/…` in the
documentation and code comments refer to those historical apps. Today everything runs on the shared Rust code.

## License

The repository does not contain a project license file yet. Vendored third-party code keeps its own license:
`kritzel-desktop/vendor/` (`winit`, `egui-wgpu`, `octotablet`) and `kritzel-core/vendor/hayro`, see the license files there.
