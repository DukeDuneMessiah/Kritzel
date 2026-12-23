//! Snippets in the style of the legacy Android app's Material 3 dialogs (`AlertDialog`): rounded surface, 24 sp title,
//! text buttons at the bottom right, selection rows (48 dp), sliders, chips and outlined text fields.
//! Dimensions are dp from the legacy Android app (one egui unit equals one dp).
use crate::theme::{Theme, W, font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `surfaceContainerHigh` from Material 3 (classic: dark 2B2930, light ECE6F0; expressive themes: `th.surface`).
fn surface(th: &Theme) -> Color32 {
    if th.is_expressive() {
        return th.surface;
    }
    if th.dark {
        rgb(0x2B2930)
    } else {
        rgb(0xECE6F0)
    }
}

/// `secondaryContainer`: slider track and selected chip.
fn container(th: &Theme) -> Color32 {
    if th.is_expressive() {
        return th.accc;
    }
    if th.dark {
        rgb(0x4A4458)
    } else {
        rgb(0xE8DEF8)
    }
}

/// `outline` from Material 3.
fn outline(th: &Theme) -> Color32 {
    if th.is_expressive() {
        return th.muted;
    }
    if th.dark {
        rgb(0x938F99)
    } else {
        rgb(0x79747E)
    }
}

/// Dialog with the legacy Android app's surface. `width` in dp (Android: at most 560, here as needed).
pub(super) fn dialog<R>(
    ctx: &egui::Context,
    th: &Theme,
    id: egui::Id,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let frame = egui::Frame::new()
        .fill(surface(th))
        .corner_radius(CornerRadius::same(28))
        .inner_margin(egui::Margin::same(24));
    let modal = egui::Modal::new(id)
        .area(anchored(ctx, id))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width.min(ctx.content_rect().width() - 2.0 * 24.0 - 16.0));
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            add(ui)
        });
    Place::remember(ctx, id, modal.response.rect);
    modal
}

pub(super) fn title(ui: &mut Ui, th: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(crate::i18n::tx(text))
            .font(font(24.0, W::Regular))
            .color(th.ink),
    );
    ui.add_space(16.0);
}

/// Outlined text field (`OutlinedTextField`, 56 dp high) with the label as a hint.
/// New Android app: "Einfügen" (paste) next to it, because the on-screen keyboard does not pass paste on to the app.
pub(super) fn text_field(
    ui: &mut Ui,
    th: &Theme,
    value: &mut String,
    hint: &str,
) -> egui::Response {
    let paste = cfg!(target_os = "android");
    let width = (ui.available_width() - if paste { 104.0 } else { 0.0 }).clamp(120.0, 280.0);
    let frame = egui::Frame::new()
        .stroke(Stroke::new(1.0, outline(th)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(16, 0));
    let mut field = |ui: &mut Ui| {
        frame
            .show(ui, |ui| {
                ui.set_width(width - 32.0);
                ui.set_height(54.0);
                ui.add_sized(
                    vec2(width - 32.0, 54.0),
                    egui::TextEdit::singleline(value)
                        .frame(egui::Frame::NONE)
                        .font(font(17.0, W::Regular))
                        .text_color(th.ink)
                        .hint_text(
                            egui::RichText::new(crate::i18n::tx(hint))
                                .font(font(17.0, W::Regular))
                                .color(th.muted),
                        )
                        .align(egui::Align2::LEFT_CENTER),
                )
            })
            .inner
    };
    if !paste {
        return field(ui);
    }
    ui.horizontal(|ui| {
        let response = field(ui);
        paste_button(ui, th, &response);
        response
    })
    .inner
}

/// Id under which "Einfügen" stores the text for the next frame (`App::raw_input_hook` turns it into `Event::Paste`).
#[cfg_attr(not(target_os = "android"), allow(dead_code))] // new Android app only
pub(crate) const PASTE_PENDING: &str = "kritzel_android_paste_pending";

/// "Einfügen" (paste) button next to a text field (new Android app): text from the system clipboard at the field's
/// cursor.
fn paste_button(ui: &mut Ui, th: &Theme, field: &egui::Response) {
    let galley = ui.painter().layout_no_wrap(
        crate::i18n::t("Einfügen").to_owned(),
        font(14.0, W::Medium),
        th.acc,
    );
    let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 40.0), Sense::click());
    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(20), th.acc.gamma_multiply(0.12));
    }
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, th.acc);
    if resp.clicked() {
        #[cfg(target_os = "android")]
        if let Some(text) = crate::dialoge::clipboard_text().filter(|t| !t.is_empty()) {
            // Single line: line breaks disturb a text field (e.g. when copying from the portal).
            let text = text.replace(['\r', '\n'], " ").trim().to_owned();
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::unique(PASTE_PENDING), text));
            // The click took focus from the field: give it back so the text arrives there.
            field.request_focus();
            ui.ctx().request_repaint();
            eprintln!("Kritzel: Einfügen abgelegt, Feld {:?}", field.id);
        } else {
            eprintln!("Kritzel: Einfügen ohne Text");
        }
        #[cfg(not(target_os = "android"))]
        let _ = field;
    }
}

/// Selection row with a radio button (`RadioButton` + text, 48 dp high). `true` when tapped.
pub(super) fn radio_row(ui: &mut Ui, th: &Theme, selected: bool, label: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    let p = ui.painter();
    if resp.is_pointer_button_down_on() {
        p.rect_filled(r, CornerRadius::same(8), th.hover());
    }
    let c = pos2(r.left() + 24.0, r.center().y);
    let color = if selected { th.acc } else { th.muted };
    p.circle_stroke(c, 9.0, Stroke::new(2.0, color));
    if selected {
        p.circle_filled(c, 5.0, th.acc);
    }
    p.text(
        pos2(r.left() + 46.0, r.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(16.0, W::Regular),
        th.ink,
    );
    resp.clicked()
}

/// Slider like Material 3's `Slider` with a thick track. Returns `true` if the value changed.
pub(super) fn slider(
    ui: &mut Ui,
    th: &Theme,
    value: &mut f64,
    range: (f64, f64),
    step: f64,
) -> bool {
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click_and_drag());
    let (lo, hi) = range;
    let inset = 2.0;
    let track = Rect::from_min_max(
        pos2(r.left() + inset, r.center().y - 8.0),
        pos2(r.right() - inset, r.center().y + 8.0),
    );
    let mut changed = false;
    if let Some(pos) = resp
        .interact_pointer_pos()
        .filter(|_| resp.is_pointer_button_down_on() || resp.dragged())
    {
        let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
        let raw = lo + t * (hi - lo);
        let snapped = ((raw / step).round() * step).clamp(lo, hi);
        if (snapped - *value).abs() > f64::EPSILON {
            *value = snapped;
            changed = true;
        }
    }
    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let x = track.left() + t * track.width();
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(8), container(th));
    let active = Rect::from_min_max(track.min, pos2((x - 6.0).max(track.left()), track.bottom()));
    p.rect_filled(active, CornerRadius::same(8), th.acc);
    p.circle_filled(pos2(track.right() - 6.0, track.center().y), 2.0, th.acc);
    p.rect_filled(
        Rect::from_center_size(pos2(x, r.center().y), vec2(4.0, 44.0)),
        CornerRadius::same(2),
        th.acc,
    );
    changed
}

/// Selection chip (`FilterChip`): 32 dp high, radius 8, filled surface when selected.
pub(super) fn chip(ui: &mut Ui, th: &Theme, selected: bool, label: &str) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(14.0, W::Medium), th.ink);
    let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 32.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(r, CornerRadius::same(8), container(th));
    } else {
        p.rect_stroke(
            r,
            CornerRadius::same(8),
            Stroke::new(1.0, outline(th)),
            StrokeKind::Inside,
        );
    }
    p.galley(r.center() - galley.size() / 2.0, galley, th.ink);
    resp.clicked()
}

/// Text buttons at the bottom right (cancel, confirm). Returns the index of the pressed one.
pub(super) fn buttons(ui: &mut Ui, th: &Theme, labels: &[&str]) -> Option<usize> {
    let mut hit = None;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, 40.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (i, label) in labels.iter().enumerate().rev() {
                let galley = ui.painter().layout_no_wrap(
                    crate::i18n::tx(label),
                    font(14.0, W::Medium),
                    th.acc,
                );
                let (r, resp) =
                    ui.allocate_exact_size(vec2(galley.size().x + 24.0, 40.0), Sense::click());
                if resp.hovered() || resp.is_pointer_button_down_on() {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(20),
                        th.acc.gamma_multiply(0.12),
                    );
                }
                ui.painter()
                    .galley(r.center() - galley.size() / 2.0, galley, th.acc);
                if resp.clicked() {
                    hit = Some(i);
                }
            }
        },
    );
    hit
}

/// Like `egui::Modal`, but on the tablet in the legacy Android app's style: surface, radius 28, 24 sp title, large
/// rows, tonal buttons in accent color. On the desktop it stays the usual egui window.
pub(super) fn modal<R>(
    ctx: &egui::Context,
    id: egui::Id,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    if !cfg!(target_os = "android") {
        return egui::Modal::new(id).show(ctx, add);
    }
    let modal = egui::Modal::new(id).area(anchored(ctx, id));
    let active = Theme::from_ctx(ctx);
    let th = &active;
    let frame = egui::Frame::new()
        .fill(surface(th))
        .corner_radius(CornerRadius::same(28))
        .inner_margin(egui::Margin::same(24));
    modal.frame(frame).show(ctx, |ui| {
        style_dialog(ui, th);
        add(ui)
    })
}

/// Larger font and touch targets, flat tonal buttons (only inside the dialog).
fn style_dialog(ui: &mut Ui, th: &Theme) {
    use egui::{FontFamily, FontId, TextStyle};
    let style = ui.style_mut();
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(24.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(16.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(15.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.spacing.item_spacing = vec2(10.0, 10.0);
    style.spacing.button_padding = vec2(18.0, 10.0);
    style.spacing.interact_size = vec2(48.0, 44.0);
    style.spacing.icon_width = 24.0;
    style.spacing.icon_width_inner = 14.0;
    style.spacing.slider_rail_height = 16.0;
    style.visuals.extreme_bg_color = if th.is_expressive() {
        th.surface2
    } else if th.dark {
        rgb(0x211F26)
    } else {
        rgb(0xF7F2FA)
    };
    style.visuals.selection.bg_fill = th.acc.gamma_multiply(0.5);
    let tonal = container(th);
    for (w, fill) in [
        (&mut style.visuals.widgets.inactive, tonal),
        (
            &mut style.visuals.widgets.hovered,
            tonal.gamma_multiply(1.15),
        ),
        (&mut style.visuals.widgets.active, tonal.gamma_multiply(1.3)),
    ] {
        w.weak_bg_fill = fill;
        w.corner_radius = CornerRadius::same(20);
        w.fg_stroke = Stroke::new(1.5, th.acc);
        w.bg_stroke = Stroke::NONE;
    }
}

/// Where an open dialog sits: the center of the screen when it opens, and from then on its top edge stays put. A choice
/// inside that makes the dialog taller or lower only moves its lower edge; re-centered, everything jumped under the
/// pointer (user report 2026-12-23, "Cloud-Abgleich"). On the tablet the dialog moves to the very top while the
/// on-screen keyboard is open, so it does not cover the dialog (egui does not know the keyboard's height).
fn anchored(ctx: &egui::Context, id: egui::Id) -> egui::Area {
    let area = egui::Modal::default_area(id);
    if cfg!(any(target_os = "android", target_os = "ios")) && ctx.egui_wants_keyboard_input() {
        return area.anchor(Align2::CENTER_TOP, vec2(0.0, 16.0));
    }
    let screen = ctx.content_rect();
    match Place::current(ctx, id).and_then(|place| Some((place.top?, place.height))) {
        // Grown past the lower edge of the window: up as far as needed.
        Some((top, height)) => {
            let top = top.min(screen.height() - height - 8.0).max(8.0);
            area.anchor(Align2::CENTER_TOP, vec2(0.0, top))
        }
        None => area,
    }
}

/// Place of an open dialog, remembered from pass to pass.
#[derive(Clone, Copy)]
struct Place {
    pass: u64,
    screen: egui::Vec2,
    height: f32,
    /// Set once the dialog has its size (the first pass only measures it).
    top: Option<f32>,
}

impl Place {
    fn key(id: egui::Id) -> egui::Id {
        id.with("dialog_place")
    }

    /// The place from the last pass; `None` if the dialog was closed since or the window has another size.
    fn current(ctx: &egui::Context, id: egui::Id) -> Option<Self> {
        ctx.data(|d| d.get_temp::<Self>(Self::key(id)))
            .filter(|place| {
                place.pass + 1 >= ctx.cumulative_pass_nr()
                    && place.screen == ctx.content_rect().size()
            })
    }

    /// Remembers where the dialog was drawn in this pass.
    fn remember(ctx: &egui::Context, id: egui::Id, rect: Rect) {
        let before = Self::current(ctx, id);
        let screen = ctx.content_rect();
        let place = Self {
            pass: ctx.cumulative_pass_nr(),
            screen: screen.size(),
            height: rect.height(),
            top: before.and_then(|b| {
                let settled = (b.height - rect.height()).abs() < 0.5;
                b.top.or(settled.then_some(rect.top() - screen.top()))
            }),
        };
        ctx.data_mut(|d| d.insert_temp(Self::key(id), place));
    }
}

/// For dialogs with their own frame (export, storage locations): fill, radius and border on the tablet like the legacy
/// Android app.
pub(super) fn dialog_fill(th: &Theme, desktop: Color32) -> Color32 {
    if cfg!(target_os = "android") {
        surface(th)
    } else {
        desktop
    }
}

pub(super) fn dialog_radius(desktop: f32) -> f32 {
    if cfg!(target_os = "android") {
        28.0
    } else {
        desktop
    }
}

pub(super) fn dialog_stroke(desktop: Stroke) -> Stroke {
    if cfg!(target_os = "android") {
        Stroke::NONE
    } else {
        desktop
    }
}

/// Small dialog in the app's current style (surface and border of the menus, like "Als PDF exportieren"); on the
/// tablet the Material surface of the other dialogs. Esc or a click outside: `should_close()`.
pub(super) fn card<R>(
    ctx: &egui::Context,
    th: &Theme,
    id: egui::Id,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let frame = egui::Frame::new()
        .fill(dialog_fill(th, th.surface))
        .stroke(dialog_stroke(Stroke::new(1.0, th.line2)))
        .corner_radius(dialog_radius(16.0))
        .inner_margin(egui::Margin::same(20));
    let modal = egui::Modal::new(id)
        .area(anchored(ctx, id))
        .frame(frame)
        .show(ctx, |ui| {
            // A narrow window (or phone) keeps a margin beside the dialog.
            ui.set_width(width.min(ctx.content_rect().width() - 2.0 * 20.0 - 16.0));
            style_if_android(ui, th);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            add(ui)
        });
    Place::remember(ctx, id, modal.response.rect);
    modal
}

/// Title of a [`card`] with an optional muted line below.
pub(super) fn card_title(ui: &mut Ui, th: &Theme, title: &str, message: Option<&str>) {
    ui.label(
        egui::RichText::new(crate::i18n::tx(title))
            .font(font(18.0, W::Semi))
            .color(th.ink),
    );
    if let Some(message) = message {
        ui.label(
            egui::RichText::new(crate::i18n::tx(message))
                .font(font(13.0, W::Regular))
                .color(th.muted),
        );
    }
    ui.add_space(10.0);
}

/// Buttons at the bottom right of a [`card`]: `cancel` outlined (if any), `confirm` filled in the accent color, red
/// when `danger`. `Some(true)` confirm, `Some(false)` cancel.
pub(super) fn card_buttons(
    ui: &mut Ui,
    th: &Theme,
    cancel: Option<&str>,
    confirm: &str,
    danger: bool,
) -> Option<bool> {
    let mut hit = None;
    let height = if cfg!(target_os = "android") {
        44.0
    } else {
        34.0
    };
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (fill, ink) = if danger {
                (th.err, Color32::WHITE)
            } else {
                (th.acc, th.onacc)
            };
            let primary = egui::Button::new(
                egui::RichText::new(crate::i18n::tx(confirm))
                    .font(font(13.5, W::Semi))
                    .color(ink),
            )
            .fill(fill)
            .corner_radius(10.0)
            .min_size(vec2(96.0, height));
            if ui.add(primary).clicked() {
                hit = Some(true);
            }
            if let Some(cancel) = cancel {
                let secondary = egui::Button::new(
                    egui::RichText::new(crate::i18n::tx(cancel))
                        .font(font(13.5, W::Medium))
                        .color(th.ink),
                )
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, th.line2))
                .corner_radius(10.0)
                .min_size(vec2(90.0, height));
                if ui.add(secondary).clicked() {
                    hit = Some(false);
                }
            }
        },
    );
    hit
}

/// Larger font and tonal buttons in the dialog (tablet only).
pub(super) fn style_if_android(ui: &mut Ui, th: &Theme) {
    if cfg!(target_os = "android") {
        style_dialog(ui, th);
    }
}
