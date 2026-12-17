# Quick setup

The shared UI offers a two-step guide on a fresh installation. Existing installations keep their preferences and can open it under Settings > General > Quick setup. Selecting a profile only changes a draft; Finish saves it. Cancel keeps the original preferences and dismisses automatic setup. A failed save leaves the guide open for retry.

Profiles are ordinary settings applied by `kritzel_core::setup::Profile`, not separate editors or feature gates. Every option remains independently editable. Existing notebooks are not converted.

| Setting | Ribbon starting point | Top tool row starting point |
| --- | --- | --- |
| Interface | Ribbon | Classic view with the tool row at the top ("Werkzeugzeile oben") |
| Notebook navigation | Sections and pages | Classic tabs and optional page overview |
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

## The top tool row profile

The second profile selects the third tile under General > Appearance > Layout, "Werkzeugzeile oben": the classic view
with the tool row under the header bar (stored as `goodnotesStyle`). It is a variant of the classic view with the same
header bar, library and settings, not a separate view. Switching views changes only the layout; all other choices stay
as they are.

An earlier version offered a separate "Workspace" view with its own header bar, library and tool row variant, which
kept its own copy of the settings. It was removed again on 2026-12-17 (see `AGENTS.md`, "One app, not one per
developer"); settings that had it switched on open in the top tool row variant. Its ideas that are not built yet
(stickers, AI assistant, handwriting spell checking, mirroring to an external display, collaboration links) are only
built for the whole app. New notebooks that take the paper of the last notebook are a wish for a general setting
(`docs/FEATURE_WISHES.md`).
