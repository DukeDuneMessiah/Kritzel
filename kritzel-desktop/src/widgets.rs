//! Basic controls in the app's current look: pill chips, pill buttons, icon buttons, a dropdown button, switch rows
//! and text fields. New UI builds on these and on the menu and card helpers listed in `docs/UI_STYLE.md`, never on
//! egui's default widgets (`ui.button`, `selectable_label`, `ComboBox`, `checkbox`, `ui.heading`): those come out
//! small and very round next to the rest of the app. Sizes: 32–34 pt on the desktop, 44–48 dp touch targets on the
//! tablet (`cfg!(target_os = "android")`).

use crate::icons::Icons;
use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

/// Height of a chip or button row: 34 pt on the desktop, 44 dp touch target on the tablet.
pub(crate) fn row_height() -> f32 {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        44.0
    } else {
        34.0
    }
}

/// Visible height of a pill inside its row (the rest of the row is touch margin on the tablet).
const PILL_H: f32 = 30.0;

fn pill_rect(r: Rect) -> Rect {
    Rect::from_center_size(r.center(), vec2(r.width(), PILL_H.min(r.height())))
}

/// Choice chip (filter, preset, option): a pill, filled with the accent color when chosen, like the library's
/// filter chips. Act on `clicked()`.
pub(crate) fn chip(ui: &mut Ui, th: &Theme, on: bool, label: &str) -> Response {
    let weight = if on { W::Semi } else { W::Medium };
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tx(label),
        font(13.0, weight),
        if on { th.onacc } else { th.ink },
    );
    let (r, resp) =
        ui.allocate_exact_size(vec2(galley.size().x + 26.0, row_height()), Sense::click());
    let pill = pill_rect(r);
    let radius = CornerRadius::same((PILL_H / 2.0) as u8);
    let p = ui.painter();
    if on {
        p.rect_filled(pill, radius, th.acc);
    } else {
        p.rect_filled(
            pill,
            radius,
            if resp.hovered() {
                th.hover()
            } else {
                th.surface2
            },
        );
        p.rect_stroke(pill, radius, Stroke::new(1.0, th.line), StrokeKind::Inside);
    }
    p.galley(pill.center() - galley.size() / 2.0, galley, th.ink);
    resp
}

/// Kind of a [`button`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The main action of a bar or dialog: filled with the accent color.
    Primary,
    /// Further actions: outlined.
    Secondary,
}

/// Pill button with a label (optionally an icon in front). Disabled: faded and without reaction; the caller adds
/// `on_disabled_hover_text` with the reason.
pub(crate) fn button(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    kind: Kind,
    icon: Option<&'static str>,
    label: &str,
    enabled: bool,
) -> Response {
    let primary = kind == Kind::Primary;
    let fade = if enabled { 1.0 } else { 0.4 };
    // The faded color goes into the layout: a galley keeps the color it was laid out with.
    let ink = if primary { th.onacc } else { th.ink }.gamma_multiply(fade);
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tx(label),
        font(13.0, if primary { W::Semi } else { W::Medium }),
        ink,
    );
    let icon_w = if icon.is_some() { 24.0 } else { 0.0 };
    let height = if cfg!(target_os = "android") {
        row_height().max(ui.spacing().interact_size.y)
    } else {
        row_height()
    };
    let (r, resp) = ui.allocate_exact_size(
        vec2(galley.size().x + icon_w + 32.0, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    // Screen readers (and the headless tests) find the button by its text.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, galley.text()));
    let pill = pill_rect(r);
    let radius = CornerRadius::same((PILL_H / 2.0) as u8);
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    if primary {
        let fill = if hovered {
            th.acc.gamma_multiply(0.88)
        } else {
            th.acc
        };
        p.rect_filled(pill, radius, fill.gamma_multiply(fade));
    } else {
        if hovered {
            p.rect_filled(pill, radius, th.hover());
        }
        p.rect_stroke(
            pill,
            radius,
            Stroke::new(1.0, th.line2.gamma_multiply(fade)),
            StrokeKind::Inside,
        );
    }
    let left = pill.center().x - (galley.size().x + icon_w) / 2.0;
    if let Some(icon) = icon {
        icons.paint(p, pos2(left + 9.0, pill.center().y), 18.0, icon, ink);
    }
    p.galley(
        pos2(left + icon_w, pill.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    resp
}

/// Round icon button without a label (close, enlarge, …); `on` marks it with the accent color. The tooltip is the
/// label.
pub(crate) fn icon_button(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    icon: &'static str,
    on: bool,
    tip: &str,
) -> Response {
    painted_icon_button(ui, th, on, tip, |p, center, ink| {
        icons.paint(p, center, 20.0, icon, ink);
    })
}

pub(crate) fn painted_icon_button(
    ui: &mut Ui,
    th: &Theme,
    on: bool,
    tip: &str,
    paint: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> Response {
    let size = row_height();
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let p = ui.painter();
    if on {
        p.circle_filled(r.center(), PILL_H / 2.0, th.accc);
    } else if resp.hovered() {
        p.circle_filled(r.center(), PILL_H / 2.0, th.hover());
    }
    paint(p, r.center(), if on { th.acc } else { th.ink });
    resp.on_hover_text(crate::i18n::tx(tip))
}

/// Dropdown button: an outlined pill with the current choice and a chevron; `open` (its list shows) draws it in the
/// accent color. Opens an `egui::Popup::menu(&response).app_menu()` with [`crate::editor`]'s `menu_choice` rows.
pub(crate) fn dropdown(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    label: &str,
    open: bool,
    max_width: f32,
) -> Response {
    let ink = if open { th.acc } else { th.ink };
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::tx(label),
        font(13.0, if open { W::Semi } else { W::Medium }),
        ink,
    );
    let width = (galley.size().x + 14.0 + 30.0).min(max_width);
    let (r, resp) = ui.allocate_exact_size(vec2(width, row_height()), Sense::click());
    let pill = pill_rect(r);
    let radius = CornerRadius::same((PILL_H / 2.0) as u8);
    let p = ui.painter();
    if open {
        p.rect_filled(pill, radius, th.accc);
    } else if resp.hovered() {
        p.rect_filled(pill, radius, th.hover());
    }
    p.rect_stroke(
        pill,
        radius,
        Stroke::new(1.0, if open { th.acc } else { th.line2 }),
        StrokeKind::Inside,
    );
    let clip = Rect::from_min_max(pill.min, pos2(pill.right() - 26.0, pill.bottom()));
    p.with_clip_rect(clip).galley(
        pos2(pill.left() + 14.0, pill.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    icons.paint(
        p,
        pos2(pill.right() - 15.0, pill.center().y),
        18.0,
        if open {
            "a_keyboardArrowUp"
        } else {
            "a_keyboardArrowDown"
        },
        ink,
    );
    resp
}

/// Row with a label on the left and a switch on the right, for dialogs and menus without an icon (with an icon in
/// a menu: the editor's `menu_toggle`). Click anywhere on the row toggles `value`.
pub(crate) fn switch_row(ui: &mut Ui, th: &Theme, value: &mut bool, label: &str) -> Response {
    let mut resp = ui.allocate_response(vec2(ui.available_width(), row_height()), Sense::click());
    let r = resp.rect;
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    ui.painter().text(
        pos2(r.left() + 8.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(13.0, W::Medium),
        th.ink,
    );
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let id = resp.id;
    crate::settings_ui::paint_toggle(ui, th, pos2(r.right() - 29.0, r.center().y), id, *value);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *value, label)
    });
    resp
}

/// Single-line text field in the app style: surface, hairline border, rounded like the chips, accent border while
/// focused. `width` in points (`f32::INFINITY` fills the row).
/// A text written straight on the page: no box, only the line it stands on (`th` fits the paper, `ink` is the pen).
#[allow(clippy::too_many_arguments)]
pub(crate) fn line_field(
    ui: &mut Ui,
    th: &Theme,
    text: &mut String,
    hint: &str,
    width: f32,
    size: f32,
    ink: Color32,
    error: bool,
) -> Response {
    let height = row_height().max(size * 1.5);
    let (r, area) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let id = area.id.with("edit");
    let y = r.bottom() - 4.0;
    ui.painter().line_segment(
        [egui::pos2(r.left(), y), egui::pos2(r.right(), y)],
        Stroke::new(1.5, if error { th.err } else { th.acc }),
    );
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(crate::i18n::tx(hint))
        .font(font(size, W::Regular))
        .text_color(ink)
        .frame(egui::Frame::NONE)
        .align(Align2::LEFT_CENTER);
    let inner = r.shrink2(vec2(2.0, 2.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    // Caret and selection of the app's theme can vanish on the paper.
    let look = child.visuals_mut();
    look.text_cursor.stroke = Stroke::new(1.6, ink);
    look.selection.bg_fill = th.acc.gamma_multiply(0.28);
    look.selection.stroke = Stroke::new(1.0, ink);
    child.spacing_mut().interact_size.y = inner.height();
    child.add_sized(inner.size(), edit)
}

pub(crate) fn text_field(
    ui: &mut Ui,
    th: &Theme,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let width = width.min(ui.available_width());
    let (r, area) = ui.allocate_exact_size(vec2(width, row_height()), Sense::hover());
    // The edit needs an id of its own: with the area's id (`next_auto_id` before allocating) both were the same
    // widget for egui, which dropped the keyboard focus on the first key, so nothing could be typed (user report
    // 2026-12-12: the settings search took no text; the same for tab names, groups and categories).
    let id = area.id.with("edit");
    let focused = ui.memory(|m| m.has_focus(id));
    let field = pill_rect(r);
    ui.painter().rect(
        field,
        CornerRadius::same(10),
        th.surface,
        Stroke::new(
            if focused { 1.5 } else { 1.0 },
            if focused { th.acc } else { th.line2 },
        ),
        StrokeKind::Inside,
    );
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(crate::i18n::tx(hint))
        .font(font(13.5, W::Regular))
        .text_color(th.ink)
        .frame(egui::Frame::NONE)
        .align(Align2::LEFT_CENTER);
    // The padding lies outside the frameless edit, so the text keeps its distance from the border. A child Ui
    // leaves the row's cursor where the allocation above put it (`ui.put` would move it back onto the field).
    let inner = field.shrink2(vec2(12.0, 2.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    // Menus raise the minimum widget height (`theme::menu_style`); the edit must not grow below the field.
    child.spacing_mut().interact_size.y = inner.height();
    child.add_sized(inner.size(), edit)
}

/// One row of controls, all centered on the same line, [`row_height`] tall (egui's `ui.horizontal` centers a label
/// against the row height known when the label is placed, so it sits too high next to chips).
pub(crate) fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    row_of(ui, row_height(), add)
}

/// A [`row`] of another height (a lower follow-up line under a row, such as a formula's further forms).
pub(crate) fn row_of<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            add(ui)
        },
    )
    .inner
}

/// Small muted heading above a group of controls in a dialog (a menu has the editor's `menu_caption`).
/// A color to choose, like the tool row's swatches (docs/UI_STYLE.md): a filled circle of radius 11 with a hairline
/// edge and an accent ring when chosen; a 44 dp target on the tablet. `argb` is the stored color.
pub(crate) fn color_swatch(ui: &mut Ui, th: &Theme, argb: u32, on: bool) -> Response {
    let side = if cfg!(target_os = "android") {
        44.0
    } else {
        30.0
    };
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let painter = ui.painter();
    let fill = Color32::from_rgb((argb >> 16) as u8, (argb >> 8) as u8, argb as u8);
    painter.circle_filled(rect.center(), 11.0, fill);
    painter.circle_stroke(rect.center(), 11.0, Stroke::new(0.5, th.line2));
    if on {
        painter.circle_stroke(rect.center(), 14.0, Stroke::new(2.5, th.acc));
    } else if response.hovered() {
        painter.circle_stroke(rect.center(), 14.0, Stroke::new(1.0, th.line2));
    }
    response
}

pub(crate) fn group_label(ui: &mut Ui, th: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(crate::i18n::tx(text))
            .font(font(12.0, W::Semi))
            .color(th.muted),
    );
}

/// The choice rows of a dropdown list (one is chosen): check mark in front of the chosen one, label in the accent
/// color then. Same look as the editor's `menu_choice`, usable outside the editor.
pub(crate) fn choice_row(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    label: &str,
    on: bool,
) -> Response {
    let height = if cfg!(target_os = "android") {
        44.0
    } else {
        32.0
    };
    let galley_w = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(13.0, W::Semi), Color32::WHITE)
        .size()
        .x;
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().max(galley_w + 54.0), height),
        Sense::click(),
    );
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(8), th.hover());
    }
    let fg = if on { th.acc } else { th.ink };
    if on {
        icons.paint(
            ui.painter(),
            pos2(r.left() + 20.0, r.center().y),
            18.0,
            "m_check",
            fg,
        );
    }
    ui.painter().text(
        pos2(r.left() + 40.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(13.0, if on { W::Semi } else { W::Medium }),
        fg,
    );
    resp
}

/// File result row. Display the user's title and folder verbatim, with separate truncation for each.
pub(crate) fn file_row(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    title: &str,
    folder: &str,
    height: f32,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), th.hover());
    }
    icons.paint(
        ui.painter(),
        pos2(rect.left() + 19.0, rect.center().y),
        17.0,
        "a_description",
        th.muted,
    );
    let folder_width = ui
        .painter()
        .layout_no_wrap(folder.to_owned(), font(12.0, W::Regular), th.muted)
        .size()
        .x
        .min(width * 0.38);
    let title_rect = Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top()),
        pos2(rect.right() - folder_width - 24.0, rect.bottom()),
    );
    let folder_rect = Rect::from_min_max(
        pos2(rect.right() - folder_width - 10.0, rect.top()),
        pos2(rect.right() - 10.0, rect.bottom()),
    );
    for (text, text_rect, face, color) in [
        (title, title_rect, font(13.0, W::Medium), th.ink),
        (folder, folder_rect, font(12.0, W::Regular), th.muted),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), face, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(text_rect.width());
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter().galley(
            pos2(
                text_rect.left(),
                text_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            color,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response
}

/// One choice of a few, as a card: radio ring, title and a muted explanation that wraps (provider of the cloud sync,
/// "set up here" or "clone" for Git). The chosen one has an accent border. Clicked: choose it.
pub(crate) fn option_card(
    ui: &mut Ui,
    th: &Theme,
    title: &str,
    detail: &str,
    on: bool,
    width: f32,
) -> Response {
    option_card_of(ui, th, title, detail, on, width, 0.0)
}

fn option_card_of(
    ui: &mut Ui,
    th: &Theme,
    title: &str,
    detail: &str,
    on: bool,
    width: f32,
    min_height: f32,
) -> Response {
    let width = width.min(ui.available_width());
    let text_w = (width - 54.0).max(40.0);
    let title_g = ui
        .painter()
        .layout(crate::i18n::tx(title), font(14.0, W::Semi), th.ink, text_w);
    let detail_g = ui.painter().layout(
        crate::i18n::tx(detail),
        font(12.5, W::Regular),
        th.muted,
        text_w,
    );
    let height = (title_g.size().y + detail_g.size().y + 26.0)
        .max(row_height() + 12.0)
        .max(min_height);
    let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, crate::i18n::tx(title))
    });
    let radius = CornerRadius::same(12);
    let p = ui.painter();
    if on {
        p.rect_filled(r, radius, th.acc.gamma_multiply(0.12));
    } else if resp.hovered() {
        p.rect_filled(r, radius, th.hover());
    }
    p.rect_stroke(
        r.shrink(0.5),
        radius,
        if on {
            Stroke::new(1.5, th.acc)
        } else {
            Stroke::new(1.0, th.line2)
        },
        StrokeKind::Inside,
    );
    let ring = pos2(r.left() + 22.0, r.top() + 13.0 + title_g.size().y / 2.0);
    p.circle_stroke(
        ring,
        8.0,
        Stroke::new(1.6, if on { th.acc } else { th.muted }),
    );
    if on {
        p.circle_filled(ring, 4.5, th.acc);
    }
    let x = r.left() + 42.0;
    let title_h = title_g.size().y;
    p.galley(pos2(x, r.top() + 13.0), title_g, th.ink);
    p.galley(pos2(x, r.top() + 15.0 + title_h), detail_g, th.muted);
    resp
}

/// A few [`option_card`]s side by side, all as high as the highest (one below the other where the row is too narrow).
/// Returns the clicked one.
pub(crate) fn option_cards(
    ui: &mut Ui,
    th: &Theme,
    options: &[(&str, &str)],
    chosen: Option<usize>,
) -> Option<usize> {
    const GAP: f32 = 8.0;
    let mut hit = None;
    let n = options.len().max(1) as f32;
    let width = ((ui.available_width() - GAP * (n - 1.0)) / n).floor();
    if width < 180.0 {
        for (i, (title, detail)) in options.iter().enumerate() {
            let width = ui.available_width();
            if option_card(ui, th, title, detail, chosen == Some(i), width).clicked() {
                hit = Some(i);
            }
        }
        return hit;
    }
    let height = options.iter().fold(0.0_f32, |height, (title, detail)| {
        let text = |text: &str, size: f32, weight: W| {
            ui.painter()
                .layout(
                    crate::i18n::tx(text),
                    font(size, weight),
                    th.ink,
                    width - 54.0,
                )
                .size()
                .y
        };
        height.max(text(title, 14.0, W::Semi) + text(detail, 12.5, W::Regular) + 26.0)
    });
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (i, (title, detail)) in options.iter().enumerate() {
            if option_card_of(ui, th, title, detail, chosen == Some(i), width, height).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// Tile that starts something: icon on a soft accent circle, name and one line that says what it is for (start page
/// of an empty library). Tiles of one group share `size` so they line up.
pub(crate) fn action_tile(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    size: egui::Vec2,
    icon: &'static str,
    title: &str,
    hint: &str,
) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let title = crate::i18n::tx(title);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &title));
    let lit = resp.hovered() || resp.has_focus();
    let radius = CornerRadius::same(14);
    let p = ui.painter();
    p.rect_filled(r, radius, th.surface);
    if lit {
        p.rect_filled(r, radius, th.hover());
    }
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1.0, if lit { th.acc } else { th.line2 }),
        StrokeKind::Inside,
    );
    let left = r.left() + 16.0;
    let badge = pos2(left + 18.0, r.top() + 34.0);
    p.circle_filled(badge, 18.0, th.accc);
    icons.paint(p, badge, 20.0, icon, th.acc);
    let width = r.width() - 32.0;
    let title = p.layout(title, font(14.0, W::Semi), th.ink, width);
    let hint = p.layout(
        crate::i18n::tx(hint),
        font(12.5, W::Regular),
        th.muted,
        width,
    );
    let top = r.top() + 64.0;
    let below = top + title.size().y + 3.0;
    let clip = p.with_clip_rect(p.clip_rect().intersect(r));
    clip.galley(pos2(left, top), title, th.ink);
    clip.galley(pos2(left, below), hint, th.muted);
    resp
}

/// A tile with a small picture above its name (and an optional hint below), for choosing among things that are
/// easier to recognize than to read: signal forms, kinds of coordinate systems (2026-12-18). `paint` draws the
/// picture into the given rect in the given color. Chosen: accent border and tint; not enabled: greyed, no click.
/// Tiles of one menu share `size` so they line up in a grid (`ui.horizontal_wrapped`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn picture_tile(
    ui: &mut Ui,
    th: &Theme,
    size: egui::Vec2,
    title: &str,
    hint: &str,
    on: bool,
    enabled: bool,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, on, crate::i18n::tx(title))
    });
    let p = ui.painter();
    let radius = CornerRadius::same(12);
    if on {
        p.rect_filled(r, radius, th.acc.gamma_multiply(0.12));
    } else if resp.hovered() && enabled {
        p.rect_filled(r, radius, th.hover());
    }
    p.rect_stroke(
        r.shrink(0.5),
        radius,
        if on {
            Stroke::new(1.5, th.acc)
        } else {
            Stroke::new(1.0, th.line2)
        },
        StrokeKind::Inside,
    );
    let fade = if enabled { 1.0 } else { 0.45 };
    let ink = if on { th.acc } else { th.ink }.gamma_multiply(fade);
    // The hint wraps to at most two centred lines inside the tile instead of running past its edges.
    let hint_g = (!hint.is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::simple(
            crate::i18n::tx(hint).to_string(),
            font(10.5, W::Regular),
            th.muted.gamma_multiply(fade),
            r.width() - 12.0,
        );
        job.wrap.max_rows = 2;
        job.halign = egui::Align::Center;
        ui.fonts_mut(|f| f.layout_job(job))
    });
    let hint_h = hint_g.as_ref().map_or(0.0, |g| g.size().y + 1.0);
    let title_g = p.layout(
        crate::i18n::tx(title),
        font(12.5, if on { W::Semi } else { W::Medium }),
        ink,
        r.width() - 10.0,
    );
    let text_h = title_g.size().y + hint_h;
    let picture = Rect::from_min_max(
        pos2(r.left() + 10.0, r.top() + 8.0),
        pos2(r.right() - 10.0, r.bottom() - text_h - 10.0),
    );
    if picture.height() > 6.0 {
        paint(p, picture, ink);
    }
    let title_at = pos2(
        r.center().x - title_g.size().x / 2.0,
        picture.bottom() + 4.0,
    );
    p.galley(title_at, title_g, ink);
    if let Some(g) = hint_g {
        let y = r.bottom() - 6.0 - g.size().y;
        p.galley(pos2(r.center().x, y), g, th.muted);
    }
    resp
}

/// Buttons at the bottom right of a dialog, in the given order from left to right (`Kind::Primary` last, by
/// convention). Returns the index of the clicked one.
pub(crate) fn dialog_buttons(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    buttons: &[(&str, Kind)],
) -> Option<usize> {
    let mut hit = None;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), row_height()),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, (label, kind)) in buttons.iter().enumerate().rev() {
                if button(ui, th, icons, *kind, None, label, true).clicked() {
                    hit = Some(i);
                }
            }
        },
    );
    hit
}

/// Menu row with a title and a muted explanation below it, optional color dots in front (the signals a choice is
/// about) and a check mark when chosen. Disabled: greyed, no reaction; the caller adds the reason as hover text.
/// 40 pt high on the desktop, 52 dp on the tablet, so the pen hits it easily (user feedback 2026-12-17).
pub(crate) fn detail_row(
    ui: &mut Ui,
    th: &Theme,
    title: &str,
    hint: &str,
    dots: &[Color32],
    on: bool,
    enabled: bool,
) -> Response {
    let height = if cfg!(target_os = "android") {
        52.0
    } else if hint.is_empty() {
        34.0
    } else {
        42.0
    };
    let title = crate::i18n::tx(title);
    let hint = crate::i18n::tx(hint);
    let fg = if !enabled {
        th.muted.gamma_multiply(0.7)
    } else if on {
        th.acc
    } else {
        th.ink
    };
    let title_g = ui.painter().layout_no_wrap(
        title.clone(),
        font(13.0, if on { W::Semi } else { W::Medium }),
        fg,
    );
    let hint_g = ui.painter().layout_no_wrap(
        hint.clone(),
        font(11.5, W::Regular),
        th.muted.gamma_multiply(if enabled { 1.0 } else { 0.7 }),
    );
    let dots_w = if dots.is_empty() {
        0.0
    } else {
        dots.len() as f32 * 14.0 + 6.0
    };
    let text_w = title_g.size().x.max(hint_g.size().x);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width().max(text_w + dots_w + 52.0), height),
        sense,
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, &title));
    let p = ui.painter();
    if enabled && resp.hovered() {
        p.rect_filled(r, CornerRadius::same(8), th.hover());
    }
    if on {
        let c = pos2(r.left() + 16.0, r.center().y);
        p.line_segment(
            [c + vec2(-5.0, 0.0), c + vec2(-1.5, 4.0)],
            Stroke::new(2.0, th.acc),
        );
        p.line_segment(
            [c + vec2(-1.5, 4.0), c + vec2(5.5, -4.5)],
            Stroke::new(2.0, th.acc),
        );
    }
    let mut x = r.left() + 32.0;
    for &dot in dots {
        p.circle(
            pos2(x + 5.0, r.center().y),
            5.0,
            dot,
            Stroke::new(1.0, th.line2),
        );
        x += 14.0;
    }
    if !dots.is_empty() {
        x += 6.0;
    }
    if hint.is_empty() {
        p.galley(pos2(x, r.center().y - title_g.size().y / 2.0), title_g, fg);
    } else {
        let total = title_g.size().y + hint_g.size().y + 1.0;
        let top = r.center().y - total / 2.0;
        let th_y = title_g.size().y;
        p.galley(pos2(x, top), title_g, fg);
        p.galley(pos2(x, top + th_y + 1.0), hint_g, th.muted);
    }
    resp
}

/// Colors of a [`keypad`], taken from the bar it sits in.
#[derive(Clone, Copy)]
pub(crate) struct KeypadLook {
    pub key: Color32,
    pub hover: Color32,
    pub ink: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
}

/// Size of a keypad key: 44 pt on the desktop, 52 dp on the tablet, large enough for the pen and a finger.
pub(crate) fn keypad_key() -> f32 {
    if cfg!(target_os = "android") {
        52.0
    } else {
        44.0
    }
}

pub(crate) const KEYPAD_GAP: f32 = 5.;

/// A keypad for entering numbers and formulas with the pen or a finger (user feedback 2026-12-17: "a number field
/// I can use with the pen"): rows of keys, each a label; `"✓"` is drawn in the accent color. The rows share column widths. Returns the label of the key tapped in this frame.
pub(crate) fn keypad<'a>(
    ui: &mut Ui,
    look: KeypadLook,
    size: egui::Vec2,
    rows: &[&[&'a str]],
) -> Option<&'a str> {
    let mut pressed = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(KEYPAD_GAP);
        for row in rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(KEYPAD_GAP);
                for &key in *row {
                    let galley = ui.painter().layout_no_wrap(
                        key.to_owned(),
                        font(
                            if key.chars().count() > 2 {
                                (size.x * 0.39).min(14.)
                            } else {
                                (size.x * 0.55).min(18.)
                            },
                            W::Medium,
                        ),
                        look.ink,
                    );
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    let primary = key == "✓";
                    let fill = if primary {
                        look.accent
                    } else if resp.hovered() || resp.is_pointer_button_down_on() {
                        look.hover
                    } else {
                        look.key
                    };
                    ui.painter().rect_filled(r, CornerRadius::same(10), fill);
                    let color = if primary { look.on_accent } else { look.ink };
                    let c = r.center();
                    let pen = Stroke::new(2.0, color);
                    match key {
                        // Drawn, not typed: the app fonts have no ✓ and ⌫.
                        "✓" => {
                            ui.painter()
                                .line_segment([c + vec2(-7.0, 0.0), c + vec2(-2.0, 5.5)], pen);
                            ui.painter()
                                .line_segment([c + vec2(-2.0, 5.5), c + vec2(8.0, -6.0)], pen);
                        }
                        "⌫" => {
                            let tag = vec![
                                c + vec2(-11.0, 0.0),
                                c + vec2(-5.0, -7.0),
                                c + vec2(10.0, -7.0),
                                c + vec2(10.0, 7.0),
                                c + vec2(-5.0, 7.0),
                            ];
                            ui.painter()
                                .add(egui::Shape::closed_line(tag, Stroke::new(1.6, color)));
                            ui.painter()
                                .line_segment([c + vec2(-1.0, -3.0), c + vec2(5.0, 3.0)], pen);
                            ui.painter()
                                .line_segment([c + vec2(-1.0, 3.0), c + vec2(5.0, -3.0)], pen);
                        }
                        _ => {
                            ui.painter().galley(c - galley.size() / 2.0, galley, color);
                        }
                    }
                    if resp.clicked() {
                        pressed = Some(key);
                    }
                }
            });
        }
    });
    pressed
}
