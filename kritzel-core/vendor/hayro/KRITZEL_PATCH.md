# Kritzel patch to hayro 0.7.1

Unchanged from crates.io (Apache-2.0 OR MIT, see LICENSE-*), except for one field:
`RenderSettings::origin` shifts the rendered region so that `kritzel-core::pdf::render_region` renders only the visible
part of a page at high resolution (sharp PDF text when zooming in). Wired in via `[patch.crates-io]` in the workspace
`Cargo.toml`. When updating hayro, carry over the change in `src/lib.rs` (search for "Kritzel patch") or replace it with
an upstream solution.
