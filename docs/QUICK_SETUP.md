# Quick setup

The shared UI offers a two-step guide on a fresh installation. Existing installations keep their preferences and can open it under Settings > General > Quick setup. Selecting a profile only changes a draft; Finish saves it. Cancel keeps the original preferences and dismisses automatic setup. A failed save leaves the guide open for retry.

Profiles are ordinary settings applied by `kritzel_core::setup::Profile`, not separate editors or feature gates. Every option remains independently editable. Existing notebooks are not converted.

| Setting | OneNote starting point | Workspace starting point |
| --- | --- | --- |
| Interface | Ribbon | Tool header and floating tool options using the selected theme |
| Notebook navigation | Sections and pages | Documents sidebar and optional page overview |
| New notebooks | Endless, anchored at top left | Paper pages, continuous scroll |
| Selection controls | Top bar | Near selected object |
| Library | List, uniform previews | Cards, page-format previews |
| Saved pens | Shown | Hidden initially |

Step two exposes notebook type, canvas bounds or page navigation, toolbar/navigation visibility, saved pens and pen-only drawing. Pen-only drawing retains the user's current default rather than forcing a tablet setting on desktop users. Both profiles retain Kritzel's drawing, text, selection, PDF and learning tools.

## Reference behavior

- [Microsoft OneNote navigation](https://support.microsoft.com/en-us/onenote/onenote-help-and-learning/navigate-your-notes-with-onenote): notebooks, sections and pages inform the Ribbon profile's navigation.
- [Goodnotes interface](https://support.goodnotes.com/hc/en-us/articles/13682253498767-Improved-User-Interface): writing toolbar, tool options and contextual selection inform the paper-oriented profile.

These are familiar starting workflows using Kritzel's existing features; they do not promise feature parity with either product.

## Persistence and validation

`quickSetupCompleted` is a local top-level config marker, outside portable notebook settings. Missing marker in an existing config object means completed; fresh absent config means not completed. Unknown settings and config fields are retained. Reopening the guide is always possible.

Core tests cover both profiles, preservation of unrelated preferences and serialization. Shared UI tests cover migration, draft isolation and rendering both steps at desktop, tablet and small window sizes. The ignored `setup::tests::guide_snapshots` test renders GPU images into `target/onenote-qa`; run it alone with `--ignored --test-threads=1`.

See the [iPad integration review](IPAD_INTEGRATION_REVIEW.md) for the current Windows validation and remaining device checks. The full core, FFI and desktop test run on 2026-12-17 passed 1,864 tests, with 180 intentionally ignored. This includes the UI style and scrolling guards and isolated Git storage tests.

The wizard uses shared tablet controls and scrolls within small windows. No drawing/input/rendering path was changed; setup blocks editing while open and adds only an inactive optional-state check during normal use. Android, iPad and Linux builds/device interaction remain unverified locally.

## Workspace view and pending commands

Select Workspace under General > Appearance > Layout or during quick setup. Its toolbar style is adjustable under Appearance; pen-only drawing and eraser behavior use the existing writing preferences. Switching views keeps separate choices for library layout, page navigation, tool presets, pen-only drawing and eraser options. Both views use the same notebook files.

The reference library shows a Documents sidebar, colored folders, notebook previews and a New menu. On narrow windows the sidebar becomes a menu. The editor has a tool header and a floating row for the active tool; both follow the selected color scheme and theme style. Pen widths, palettes, lasso filters, standard, precision and stroke erasing, tape, page creation and exports use the corresponding Kritzel commands.

Double-tap **New** to create and open one notebook in the current folder. When the default is paper, the new sheet takes its size, template, spacing and color from the most recently used paper notebook in that folder, then from the active storage location. The fallback is white A4 graph paper. A single tap opens the menu, where **Notebook with paper pages** lets you choose a different paper setup.

Pending entries visible in the UI include Shared, Marketplace, handwriting spell checking, AI assistant, Image Playground, stickers/GIF search and external display mirroring. They are disabled. Pen-tip sharpness, roundness and per-pen stabilization are marked in the pen menu. Collaboration links and Goodnotes-format export are marked in the sharing menu. Image insertion opens the existing Kritzel picker; the recent-photo gallery remains pending.
