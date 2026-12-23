# README pictures and GIFs

The pictures in `docs/media/` are recorded by the app itself, without a window: tests in
`kritzel-desktop/src/editor_readme_media.rs` build made-up notebooks (Calculus I, Physics, Ideas, Linear Algebra),
drive the real app (pen strokes, clicks, typing) and save every frame through the GPU renderer.

```bash
tools/readme/record.sh          # record all scenes and build docs/media/
tools/readme/record.sh math     # only one scene (test name readme_media_math)
tools/readme/make_media.sh      # only rebuild the GIFs from target/readme-media/
tools/readme/make_media.sh chart-area   # only this GIF
```

Needs a GPU adapter for wgpu (also a software one) and ImageMagick 7 (`magick`).

## How it works

1. Each scene is an ignored test `readme_media_<name>` that records into `target/readme-media/<scene>/`:
   numbered PNG frames plus `frames.txt` (file name and display time in 1/100 s).
2. `make_media.sh` turns a scene with one frame into a PNG, otherwise into an animated GIF (960 px wide, one shared
   palette, only changed pixels stored).
3. The README embeds `docs/media/<scene>.gif`.

The recorder `Rec` (same file) has the building blocks for new scenes: `settle` (render frames until the app is
still), `hold` (show the current frame for a while), `stroke` (pen stroke in page points), `mouse_drag`, `click`,
`crossfade` (to another frame) and `caption` (pill at the bottom). `press` finds a button by its text, shows a ring there
and clicks it. `low` puts the caption close to the lower edge, for scenes that hide the page and zoom pills. Settings per
scene through `app_with`.

The scenes about coordinate systems (`chart-sketch`, `chart-area`, `chart-ztransform`, `chart-spectrum`, `chart-fit`) are in
`editor_readme_media/charts.rs`. They draw in the units of the axes (`line`, `scribble`, `drag`) with a slightly unsteady
hand and move the sheet with `glide`.

## Rules (privacy and looks)

- **Only made-up content.** No real names, courses, notebooks, e-mail addresses or paths. `record.sh` runs with an
  empty config folder and home, so stored sign-ins and the Nextcloud client of this machine never show up.
- English UI (`language = "en"`), dark mode unless the scene is about the theme.
- Pen prediction off in recordings (`pen_prediction = false`), so strokes look exactly like the hand.
- Look at every frame before committing (`target/readme-media/<scene>/`), especially dialogs that show paths.
- On Windows the notebooks go to `%TEMP%`, which holds the user name, and a folder inside the repository makes the app
  offer Git sync with a toast. Run the tests with `TMP`, `TEMP`, `APPDATA`, `LOCALAPPDATA`, `HOME` and `USERPROFILE`
  pointing into a neutral folder outside any repository (e.g. `C:/tmp/kritzel-readme/...`); without ImageMagick, any
  tool that builds GIFs from `frames.txt` the same way as `make_media.sh` works.
