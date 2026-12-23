# UI style: how menus, dialogs and controls look

Everything the user clicks in Kritzel shares one look. A new feature builds its menus, dialogs and controls from the shared
helpers listed here, never from egui's default widgets. Those come out small and very round next to the rest of the app, and
until 2026-12-11 every feature built with them added another old-looking menu that had to be restyled by hand afterwards
(the snippet gallery, the selection's size dialog, the wire end symbols menu).

**Rule:** before writing UI, pick the helper from the table below. If none fits, add one to `kritzel-desktop/src/widgets.rs`
(or extend the editor's menu helpers) and use it, instead of painting a one-off chip or calling `ui.button`.
`kritzel-desktop/tests/ui_style.rs` fails when a file gains egui default widgets.

## The look

- Colors only from the theme (`theme.rs`, "Ruhiges Papier"): `th.surface`/`th.surface2` for areas, `th.line`/`th.line2` for
  hairline borders, `th.ink` for text, `th.muted` for captions and hints, `th.acc` (with `th.onacc` on it) for the chosen
  option and the main action, `th.accc` for a soft accent background, `th.hover()` for hover, `th.err` for errors and delete.
- Font Inter through `theme::font`: 13 pt Medium for controls and rows (Semi when chosen), 11–12.5 pt for captions and
  hints, 18 pt Semi for dialog titles.
- Shapes: chips and buttons are pills (radius half the height, 30 pt visible); menus and cards have radius 12–16 with a 1 pt
  `th.line2` border; rows hover with a radius-8 `th.hover()` background.
- Sizes: rows and controls 32–34 pt on the desktop, 44–48 dp touch targets on the tablet (`cfg!(target_os = "android")`;
  the helpers below already do this).

## Which helper for what

| Need | Use | Where |
|---|---|---|
| Menu or popup | `egui::Popup::menu(&r).app_menu().frame(pointer::menu_frame(ui, th))` | `theme.rs`, `editor_pointer.rs` |
| Menu entry with icon (and shortcut hint) | `pointer::menu_row` (red automatically for `r_del`) | `editor_pointer.rs` |
| One choice of several in a menu | `pointer::menu_choice` (outside the editor: `widgets::choice_row`) | |
| On/off in a menu | `pointer::menu_toggle`, `menu_toggle_ex` (indented, greyed with a reason) | |
| A few short options in one menu row | `pointer::menu_segments` | |
| Caption, separator, icon row at the top of a menu | `pointer::menu_caption`, `menu_separator`, `quick_row`; width with `menu_width` | |
| Dialog | `material::card` + `card_title` + `card_buttons` (also gives the tablet look) | `material.rs` |
| Two or three ways to choose from in a dialog, each with a line of explanation | `widgets::option_cards` (side by side, equal height) | `widgets.rs` |
| Tile that starts something (start page) | `widgets::action_tile` | |
| Option, filter or preset | `widgets::chip` | `widgets.rs` |
| Action button | `widgets::button` with `Kind::Primary` (once per bar or dialog) or `Kind::Secondary` | |
| Icon-only button | `widgets::icon_button` | |
| Choose one of many (instead of a combo box) | `widgets::dropdown`, opening an app menu with `menu_choice` rows | |
| On/off in a dialog | `widgets::switch_row` (on a settings card: `Card::switch`) | |
| Text input | `widgets::text_field` | |
| Controls on one line, centered on each other | `widgets::row` | |
| Small heading above a group in a dialog | `widgets::group_label` | |
| Settings page | `settings_ui::section` with `Card` rows, picture tiles `settings_preview::tiles`, `settings_ui::segmented` | `settings_ui.rs`, `settings_preview.rs` |
| Colors | swatches like the tool row (circle radius 11, 0.5 pt `th.line2`, 2.5 pt `th.acc` ring when chosen); palettes with `color_picker::palette_row` | `editor_tool_row.rs`, `color_picker.rs` |
| Pen width and stroke type | `tapered_slider`, `line_preview` | `editor_tool_row.rs` |

**A dialog stays where it opened.** `material::card` and `material::dialog` keep the upper edge while their content changes; only
the lower edge moves. If a choice in the dialog switches between forms, reserve the height of the taller one so that the
buttons stay in place too (`onedrive_ui.rs`, `measure_form`). A further step (sign-in, choosing a folder) is a page of the
same dialog with "Zurück", never a second dialog (`locations_ui.rs`).

**Icons:** line icons `r_*` for tools; the settings are `r_gear` everywhere.

Inside an app menu (`.app_menu()`), egui's `ui.button` comes out as a plain text row; menus that consist only of such
rows (the library's "Neu" menu and the header bar's subject menu, which share the import submenu) are the accepted
text-only variant. A menu with choices, captions or icons uses the rows from the table instead.

Examples to copy from: the right-click menu on the page (`Editor::canvas_menu_ui`), the "Modi" menu
(`editor_modes.rs`), the snippet gallery and its dialogs (`editor_blocks.rs`), the selection's size dialog
(`Editor::size_dialog_ui`) and the fill menu (`editor_sel_bar.rs`), the tab menu in the header bar
(`App::tab_menu`) and the ribbon dropdowns (`editor_ribbon.rs`: split, table, shapes and backgrounds in the overflow).
Snapshot tests that show them: `snippet_gallery_snapshots`, `tab_menu_snapshot`, `ribbon_menus_snapshot` (run with
`-- --ignored --test-threads=1`).

## Not in new code

- egui's default widgets: `ui.button`, `small_button`, `selectable_label`, `selectable_value`, `ComboBox`, `checkbox`,
  `radio_value`, `ui.heading`, and `egui::Button::new(..)` without its own fill, border and radius.
- The legacy Material helpers `material::dialog`, `title`, `chip`, `buttons`, `radio_row` and `slider`: they copy the old
  Android app's Material 3 look and stay only where existing tablet dialogs use them. A new dialog is a `material::card`.
- A one-off painter for a chip, pill or dropdown inside a feature file: add it to `widgets.rs` once.

## Guard test

`cargo test -p kritzel-desktop --test ui_style` counts egui default widgets per file under `kritzel-desktop/src` and compares
them with `kritzel-desktop/tests/ui_style_baseline.tsv`. A file with more than recorded fails. A file with fewer (it was
restyled) also fails until the record is lowered with
`KRITZEL_UI_BASELINE=lower cargo test -p kritzel-desktop --test ui_style`, which never raises a count.

## Scrolling

Every scrolling surface uses Kritzel's own wheel and touchpad scrolling (`kritzel_core::scroll_view`,
`kritzel-desktop/src/wheel_scroll.rs`), never egui's own wheel handling:

- Lists and panes: show the `egui::ScrollArea` through `wheel_scroll::vertical`, `vertical_rows` (for `show_rows`) or
  `horizontal`; a pane that needs its own state (Markdown views) keeps a `PaneScroll` and calls `drive` before and
  `shown` after `show`. The notebook view (`editor_view.rs`) uses the same core types directly.
- What that gives: touchpad steps move at once (1:1), a swipe carries on with momentum after the fingers lift (also
  finger and two-finger swipes), mouse wheel notches glide, and the ends stop softly.
- Why: Windows sends touchpads as classic wheel messages without momentum. egui smooths each step over several frames,
  so the view lagged behind the fingers, stood still, and then hopped on when Windows sent its own momentum as one
  lone, large message about 250 ms after the swipe (user reports 2026-12-14/15: PDF view, Markdown notes, the
  "Zuletzt geöffnet" row). `TouchpadScroll` drops that message while Kritzel's momentum runs.
- When something still feels wrong: measure before changing anything. `KRITZEL_TRACE=<file>.csv` logs per frame the
  scroll position and motion state, and on Windows `<file>.wheel.csv` every wheel message with its arrival time
  (`docs/stift-latenz/NEXT_STEPS.md`). Reproduce what the log shows in a test with the same step sizes and times.

`cargo test -p kritzel-desktop --test scroll_style` fails when a file gains a plain egui scroll area
(`tests/scroll_style_baseline.tsv` holds the ones that are left, mostly small popups); after converting old code, lower
the record as the test message says.

## Still in the old look

The baseline file lists every file that still holds egui default widgets; the biggest as of 2026-12-11 are `library.rs`,
`settings_ui.rs`, `editor_diagram.rs`, `notebook_tabs.rs`, `editor_ribbon.rs`, `editor_header_dialogs.rs`,
`folder_import.rs` and `editor_text_toolbar.rs`. Restyle them with the helpers above and lower the record.
