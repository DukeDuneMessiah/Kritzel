//! Text bar above the open text box, like the web app's bar (`texttoolbar.ts`, same icons):
//!
//! Aa font · ● color · 18 size · B I style · alignment · list | highlight · link · cut ·
//! copy · delete | frame · more · done
//!
//! Almost every button opens a small menu directly below it (like GoodNotes): size with number, slider and −/+,
//! alignment left/center/right, style B/I/U/S etc. The menus close only on a click outside, so that
//! e.g. the input field for the link stays usable.
//!
//! The buttons only collect commands; they are executed afterwards via `TextEdit::command_as` with the rules from
//! `kritzel_core::text::command` (with a selection on the characters, without one on the whole box).

use super::Editor;
use super::sel_bar::{
    Look, button, common_button, icon_button, menu, more_button, separator, text_button,
};
use crate::icons::Icons;
use crate::theme::Theme;
use eframe::egui::{self, Color32, Rect, RichText, Sense, Ui, vec2};
use kritzel_core::selection_bar::{self, Item, MoreItem, Subject};
use kritzel_core::text::command::{FieldDraft, StyleFlag, TextCommand};
use kritzel_core::text::history::ChangeKind;
use kritzel_core::text::{Align, Border, BorderStyle, FontKey, ListKind, RunFont};

/// Highlights and backgrounds as in the web app (ARGB).
const HIGHLIGHTS: [u32; 5] = [0xFFFFE600, 0xFF9BF59B, 0xFFFFB3D9, 0xFF9ED8FF, 0xFFFFC98A];
const BACKGROUNDS: [u32; 7] = [
    0xFFFFFFFF, 0xFFFFF59D, 0xFFB3E5FC, 0xFFF8BBD0, 0xFFC8E6C9, 0xFFFFE0B2, 0xFFE1D5F5,
];
const LISTS: [(Option<ListKind>, &str, &str); 8] = [
    (None, "–", "Keine Liste"),
    (Some(ListKind::Bullet), "•", "Aufzählungspunkte"),
    (Some(ListKind::Arrow), "→", "Pfeile"),
    (Some(ListKind::Num), "1.", "Zahlen"),
    (Some(ListKind::Alpha), "a.", "Kleinbuchstaben"),
    (Some(ListKind::AlphaUpper), "A.", "Grossbuchstaben"),
    (Some(ListKind::Roman), "i.", "Römisch klein"),
    (Some(ListKind::RomanUpper), "I.", "Römisch gross"),
];
const BORDER_STYLES: [(BorderStyle, &str); 4] = [
    (BorderStyle::Solid, "durchgezogen"),
    (BorderStyle::Dash, "gestrichelt"),
    (BorderStyle::Long, "lang gestrichelt"),
    (BorderStyle::Dot, "gepunktet"),
];
const ALIGNS: [(Align, &str, &str); 3] = [
    (Align::Left, "t_align_l", "Links"),
    (Align::Center, "t_align_c", "Mitte"),
    (Align::Right, "t_align_r", "Rechts"),
];
/// Button size in the dropdown menus.
const BTN: f32 = 32.0;

fn argb(c: u32) -> Color32 {
    crate::ink::color(c as i32 as i64, "")
}

fn signed(c: u32) -> i64 {
    c as i32 as i64
}

/// What the bar triggered in this frame.
#[derive(Default)]
pub(super) struct Actions {
    pub(super) commands: Vec<(TextCommand, ChangeKind)>,
    copy: bool,
    cut: bool,
    duplicate: bool,
    delete: bool,
    done: bool,
    /// "Kommentieren" (comment): selected characters or the whole box.
    comment: bool,
}

impl Actions {
    fn cmd(&mut self, c: TextCommand) {
        self.commands.push((c, ChangeKind::Other));
    }
}

/// Round color button; `on` = selected.
fn swatch(ui: &mut Ui, color: Color32, on: bool, th: &Theme, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    ui.painter().circle_filled(rect.center(), 9.0, color);
    ui.painter().circle_stroke(
        rect.center(),
        if on { 12.0 } else { 9.0 },
        egui::Stroke::new(
            if on { 2.0 } else { 1.0 },
            if on { th.acc } else { Color32::GRAY },
        ),
    );
    resp.on_hover_text(crate::i18n::tx(tip)).clicked()
}

impl Editor {
    /// Draw the bar and execute its commands. Call after the inline editor (needs its frame).
    pub(super) fn text_toolbar(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme) {
        // The bar lies in the foreground (above everything); while settings or similar are open, hide it,
        // otherwise it would lie over their windows. The text box stays open.
        if self.input_blocked {
            if let Some(draft) = &mut self.text_edit {
                draft.toolbar_rect = None;
            }
            return;
        }
        let page_scale = self.page_scale();
        // The text boxes' palette (the pens' unless chosen otherwise in the settings).
        let palette = self.text_palette.clone();
        // Same position and look as the selection bar (setting "Auswahlleiste oben in der Mitte" / selection bar at top
        // center).
        let top = self.selection_bar_top;
        let top_y = canvas.top() + 10.0 + self.diagram_bar_offset();
        let lk = Look::for_mode(top, th);
        let icons = &mut self.text_icons;
        let Some(draft) = &mut self.text_edit else {
            return;
        };
        let Some(field) = draft.screen_rect else {
            return;
        };
        let ctx = ui.ctx().clone();
        let d = draft.draft(&ctx);
        // Top center, otherwise above the box; if there is not enough room, below it.
        let height = draft.toolbar_rect.map_or(44.0, |r| r.height());
        let above = field.top() - height - 8.0;
        let (pos, pivot) = if top {
            (
                egui::pos2(canvas.center().x, top_y),
                egui::Align2::CENTER_TOP,
            )
        } else if above >= canvas.top() + 4.0 {
            (egui::pos2(field.left(), above), egui::Align2::LEFT_TOP)
        } else {
            (
                egui::pos2(field.left(), field.bottom() + 8.0),
                egui::Align2::LEFT_TOP,
            )
        };
        let link_id = draft.input_id.with("link");
        let mut act = Actions::default();
        let comments = !self.view_locked;
        let area = egui::Area::new(draft.input_id.with("toolbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .pivot(pivot)
            .constrain_to(canvas)
            .show(&ctx, |ui| {
                // Narrow area (second notebook alongside): the bar wraps instead of sticking out over the half.
                ui.set_max_width((canvas.width() - 24.0).max(200.0));
                lk.frame().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        bar(
                            ui, icons, &d, th, lk, &palette, page_scale, link_id, &mut act,
                            comments,
                        );
                    });
                });
            });
        draft.toolbar_rect = Some(area.response.rect);
        let used = !act.commands.is_empty() || act.copy || act.cut || act.delete || act.done;
        for (cmd, kind) in act.commands {
            draft.command_as(&ctx, cmd, kind);
        }
        // Cut/copy/delete: the selection, without a selection the whole box (like the web app).
        if act.copy {
            draft.copy_selection_or_all(&ctx);
        }
        let remove_field = (act.cut && draft.cut_selection_or_field(&ctx))
            || (act.delete && draft.delete_selection_or_field(&ctx));
        if used {
            draft.focus = draft.mode == super::text::TextMode::Writing;
        }
        if remove_field {
            draft.value.text.clear();
            draft.runs.clear();
            self.finish_text();
        } else if act.comment {
            self.comment_text_marking();
        } else if act.done {
            self.finish_text();
        } else if act.duplicate {
            self.duplicate_text();
        }
    }

    /// "Duplizieren" (duplicate) in the text bar: commit the box, then duplicate it like any object. The copy lies
    /// offset next to it and becomes the new text selection (`adopt_text_selection`).
    pub(super) fn duplicate_text(&mut self) {
        let Some(draft) = &self.text_edit else {
            return;
        };
        let existing = draft.existing.as_ref().map(|t| t.id.clone());
        let before = self.elements().len();
        self.finish_text();
        // A new box only gets its identifier when committed; an empty one is dropped.
        let id = existing.or_else(|| {
            (self.elements().len() > before)
                .then(|| {
                    self.elements()
                        .last()
                        .and_then(|e| e.id())
                        .map(str::to_owned)
                })
                .flatten()
        });
        if let Some(id) = id {
            self.sel = vec![id];
            self.duplicate_sel();
        }
    }
}

/// Content of the bar.
#[allow(clippy::too_many_arguments)]
fn bar(
    ui: &mut Ui,
    icons: &mut Icons,
    d: &FieldDraft,
    th: &Theme,
    lk: Look,
    palette: &[u32],
    page_scale: f64,
    link_id: egui::Id,
    act: &mut Actions,
    comments: bool,
) {
    let mk = Look::menu(th);
    let mut layout = selection_bar::layout(Subject::Text {
        fixed_width: d.format.width.is_some(),
    });
    // On a comment's writing sheet: no comment inside the comment.
    if !comments {
        super::sel_bar::without_comments(&mut layout);
    }
    for (index, group) in layout.specific.iter().enumerate() {
        if index > 0 {
            separator(ui, lk);
        }
        for entry in group {
            text_item(
                ui, icons, d, th, lk, mk, palette, page_scale, link_id, entry.item, act,
            );
        }
    }
    separator(ui, lk);
    // Copy, cut, delete: the selection, without a selection the whole box (like the web app).
    for entry in layout.common {
        if common_button(ui, icons, entry, lk) {
            match entry.item {
                Item::Duplicate => act.duplicate = true,
                Item::Copy => act.copy = true,
                Item::Cut => act.cut = true,
                Item::Delete => act.delete = true,
                _ => {}
            }
        }
    }
    match more_button(ui, icons, &layout.more, lk, th) {
        Some(MoreItem::AutoWidth) => act.cmd(TextCommand::Width(None)),
        Some(MoreItem::Comment) => act.comment = true,
        _ => {}
    }
    if layout.done && icon_button(ui, icons, "t_done", false, lk, "Fertig (Esc)").clicked() {
        act.done = true;
    }
}

/// A text format button with its menu (also for several selected boxes in the selection bar).
#[allow(clippy::too_many_arguments)]
pub(super) fn text_item(
    ui: &mut Ui,
    icons: &mut Icons,
    d: &FieldDraft,
    th: &Theme,
    lk: Look,
    mk: Look,
    palette: &[u32],
    page_scale: f64,
    link_id: egui::Id,
    item: Item,
    act: &mut Actions,
) {
    match item {
        Item::TextFont => {
            // Font
            let font = d.font();
            let resp = text_button(
                ui,
                lk.btn,
                RichText::new(crate::i18n::t("Aa")).size(16.0),
                false,
                lk,
                "Schriftart",
            );
            menu(&resp, |ui| {
                ui.set_min_width(170.0);
                for key in FontKey::ALL {
                    let f = RunFont {
                        key,
                        size: 17.0,
                        bold: false,
                        italic: false,
                    };
                    let label = RichText::new(crate::i18n::tx(key.label()))
                        .font(crate::text_render::font_id(&f, 1.0));
                    if ui.selectable_label(font == Some(key), label).clicked() {
                        act.cmd(TextCommand::Font((key != FontKey::Sans).then_some(key)));
                        ui.close();
                    }
                }
            });
        }
        Item::TextColor => {
            // Color: dot in the current color
            let color = d.color_value();
            let dot = color.map_or(lk.ink, |c| crate::ink::color(c, ""));
            // Ring as in the web app; filled with the color so that black is visible on the dark bar too.
            let resp = button(ui, lk.btn, false, lk, "Farbe", |p, r| {
                p.circle_filled(r.center(), 7.0, dot);
                p.circle_stroke(r.center(), 8.5, egui::Stroke::new(1.8, lk.ink));
            });
            menu(&resp, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(230.0);
                    for c in palette.iter().copied() {
                        if swatch(ui, argb(c), color == Some(signed(c)), th, "Farbe") {
                            act.cmd(TextCommand::Color(signed(c)));
                            ui.close();
                        }
                    }
                });
            });
        }
        Item::TextSize => {
            // Size: number in the button; menu with number, slider and −/+
            let shown = d.size_value().map(|s| s / page_scale);
            let label = shown.map_or("–".to_string(), |s| {
                format!("{}", (s * 10.0).round() / 10.0)
            });
            let resp = text_button(
                ui,
                40.0,
                RichText::new(crate::i18n::tx(&label)).size(14.0),
                true,
                lk,
                "Schriftgrösse",
            );
            menu(&resp, |ui| {
                let cur = shown.unwrap_or(d.size / page_scale);
                let mut v = cur;
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("−").size(16.0))
                        .on_hover_text(crate::i18n::t("Kleiner"))
                        .clicked()
                    {
                        v = (v - 1.0).max(4.0);
                    }
                    ui.add(
                        egui::DragValue::new(&mut v)
                            .range(4.0..=300.0)
                            .speed(0.5)
                            .max_decimals(1),
                    );
                    if ui
                        .button(RichText::new("+").size(16.0))
                        .on_hover_text(crate::i18n::t("Grösser"))
                        .clicked()
                    {
                        v = (v + 1.0).min(300.0);
                    }
                });
                ui.spacing_mut().slider_width = 200.0;
                let mut s = v.min(120.0);
                let slider = ui.add(egui::Slider::new(&mut s, 6.0..=120.0).show_value(false));
                if slider.changed() {
                    v = s.round();
                }
                if (v - cur).abs() > 1e-9 {
                    // Dragging the slider: one undo step for the whole movement.
                    let kind = if slider.dragged() {
                        ChangeKind::Drag
                    } else {
                        ChangeKind::Other
                    };
                    act.commands.push((TextCommand::Size(v * page_scale), kind));
                }
            });
        }
        Item::TextStyle => {
            // Style: B I U S in the menu
            let any = [
                StyleFlag::Bold,
                StyleFlag::Italic,
                StyleFlag::Underline,
                StyleFlag::Strike,
            ]
            .into_iter()
            .any(|f| d.has(f));
            let resp = button(
                ui,
                40.0,
                any,
                lk,
                "Fett, kursiv, unterstrichen, durchgestrichen",
                |p, r| {
                    let fmt = |font_id: egui::FontId, italics: bool| egui::TextFormat {
                        font_id,
                        color: lk.ink,
                        italics,
                        ..Default::default()
                    };
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        "B",
                        0.0,
                        fmt(
                            egui::FontId::new(16.0, egui::FontFamily::Name("inter700".into())),
                            false,
                        ),
                    );
                    job.append("I", 3.0, fmt(egui::FontId::proportional(16.0), true));
                    let g = p.layout_job(job);
                    p.galley(r.center() - g.size() / 2.0, g, lk.ink);
                },
            );
            menu(&resp, |ui| {
                ui.horizontal(|ui| {
                    for (flag, label, tip) in [
                        (
                            StyleFlag::Bold,
                            RichText::new(crate::i18n::t("B")).strong(),
                            "Fett (Strg+B)",
                        ),
                        (
                            StyleFlag::Italic,
                            RichText::new(crate::i18n::t("I")).italics(),
                            "Kursiv (Strg+I)",
                        ),
                        (
                            StyleFlag::Underline,
                            RichText::new(crate::i18n::t("U")).underline(),
                            "Unterstrichen (Strg+U)",
                        ),
                        (
                            StyleFlag::Strike,
                            RichText::new(crate::i18n::t("S")).strikethrough(),
                            "Durchgestrichen",
                        ),
                    ] {
                        if text_button(ui, BTN, label.size(16.0), d.has(flag), mk, tip).clicked() {
                            act.cmd(TextCommand::Toggle(flag));
                        }
                    }
                });
            });
        }
        Item::TextAlign => {
            // Alignment: icon of the current one, menu left/center/right
            let al = d.format.align();
            let cur = ALIGNS
                .iter()
                .find(|(a, ..)| *a == al)
                .map_or("t_align_l", |a| a.1);
            let resp = icon_button(ui, icons, cur, false, lk, "Ausrichtung");
            menu(&resp, |ui| {
                ui.horizontal(|ui| {
                    for (a, icon, tip) in ALIGNS {
                        if icon_button(ui, icons, icon, a == al, mk, tip).clicked() {
                            act.cmd(TextCommand::Align(a));
                            ui.close();
                        }
                    }
                });
            });
        }
        Item::TextList => {
            // List
            let resp = icon_button(ui, icons, "t_list", false, lk, "Liste und Einzug");
            menu(&resp, |ui| {
                ui.horizontal(|ui| {
                    for (kind, label, tip) in LISTS {
                        if text_button(
                            ui,
                            BTN,
                            RichText::new(crate::i18n::tx(label)).size(15.0),
                            false,
                            mk,
                            tip,
                        )
                        .clicked()
                        {
                            act.cmd(TextCommand::List(kind));
                            ui.close();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if icon_button(
                        ui,
                        icons,
                        "t_outdent",
                        false,
                        mk,
                        "Ebene höher (Umschalt+Tab)",
                    )
                    .clicked()
                    {
                        act.cmd(TextCommand::Indent { out: true });
                    }
                    ui.label(crate::i18n::t("Ebene"));
                    if icon_button(ui, icons, "t_indent", false, mk, "Ebene tiefer (Tab)").clicked()
                    {
                        act.cmd(TextCommand::Indent { out: false });
                    }
                });
            });
        }
        Item::TextHighlight => {
            // Highlight
            let hl = d.highlight();
            let resp = icon_button(
                ui,
                icons,
                "t_highlight",
                matches!(hl, Some(Some(_))),
                lk,
                "Hervorheben",
            );
            // Yellow stroke as in the web app (icon 20 px for a 24 grid: x 4…12, y 20.5).
            let k = 20.0 / 24.0;
            let c = resp.rect.center();
            ui.painter().line_segment(
                [c + vec2(-8.0 * k, 8.5 * k), c + vec2(0.0, 8.5 * k)],
                egui::Stroke::new(3.0 * k, Color32::from_rgb(0xF5, 0xC4, 0x00)),
            );
            menu(&resp, |ui| {
                ui.horizontal(|ui| {
                    for c in HIGHLIGHTS {
                        if swatch(ui, argb(c), hl == Some(Some(signed(c))), th, "Hervorheben") {
                            act.cmd(TextCommand::Highlight(Some(signed(c))));
                            ui.close();
                        }
                    }
                });
                if ui.button(crate::i18n::t("Keine Hervorhebung")).clicked() {
                    act.cmd(TextCommand::Highlight(None));
                    ui.close();
                }
            });
        }
        Item::TextLink => {
            // Link
            let current = d.link().flatten();
            let resp = icon_button(ui, icons, "t_link", current.is_some(), lk, "Link");
            menu(&resp, |ui| {
                let mut input = ui.ctx().data_mut(|m| {
                    m.get_temp::<String>(link_id)
                        .unwrap_or_else(|| current.clone().unwrap_or_default())
                });
                ui.label(crate::i18n::t("Adresse (http, https, mailto)"));
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut input)
                        .hint_text(crate::i18n::t("https://…"))
                        .desired_width(240.0),
                );
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::t("Übernehmen")).clicked() || enter {
                        act.cmd(TextCommand::Link(Some(input.clone())));
                        input.clear();
                        ui.close();
                    }
                    if current.is_some() && ui.button(crate::i18n::t("Entfernen")).clicked() {
                        act.cmd(TextCommand::Link(None));
                        input.clear();
                        ui.close();
                    }
                });
                ui.ctx().data_mut(|m| m.insert_temp(link_id, input));
            });
        }
        Item::TextFrame => {
            // Frame and background
            let framed = d.format.border.is_some() || d.format.bg.is_some();
            let resp = icon_button(
                ui,
                icons,
                "t_border",
                framed,
                lk,
                "Rahmen, Hintergrund und Schatten",
            );
            menu(&resp, |ui| frame_menu(ui, d, th, palette, act));
        }
        // Like "Kommentieren" on PDF text: the highlighted words, without a highlight the whole box.
        Item::TextComment
            if icon_button(
                ui,
                icons,
                "a_addComment",
                false,
                lk,
                "Kommentieren: markierte Wörter, ohne Markierung das ganze Textfeld",
            )
            .clicked() =>
        {
            act.comment = true;
        }
        _ => {}
    }
}

/// Menu "Rahmen" (frame): background, frame (width, line, color), shadow.
/// Horizontal line in the frame's style, pattern like `STYLES` in `texttoolbar.ts`.
fn line_preview(p: &egui::Painter, r: Rect, style: BorderStyle, color: Color32) {
    let (a, b) = (
        r.left_center() + vec2(8.0, 0.0),
        r.right_center() - vec2(8.0, 0.0),
    );
    let stroke = egui::Stroke::new(2.4, color);
    match style {
        BorderStyle::Solid => {
            p.line_segment([a, b], stroke);
        }
        BorderStyle::Dash => {
            p.extend(egui::Shape::dashed_line(&[a, b], stroke, 6.0, 4.0));
        }
        BorderStyle::Long => {
            p.extend(egui::Shape::dashed_line(&[a, b], stroke, 12.0, 5.0));
        }
        BorderStyle::Dot => {
            p.extend(egui::Shape::dotted_line(&[a, b], color, 5.0, 1.3));
        }
    }
}

fn frame_menu(ui: &mut Ui, d: &FieldDraft, th: &Theme, palette: &[u32], act: &mut Actions) {
    let mk = Look::menu(th);
    let f = &d.format;
    ui.label(crate::i18n::t("Hintergrund"));
    ui.horizontal(|ui| {
        // No background: crossed-out circle (like ⌀ in the web app).
        let none = button(
            ui,
            26.0,
            false,
            mk,
            "Kein Hintergrund (durchsichtig)",
            |p, r| {
                let c = r.center();
                let on = f.bg.is_none();
                let stroke =
                    egui::Stroke::new(if on { 2.0 } else { 1.2 }, if on { th.acc } else { mk.ink });
                p.circle_stroke(c, 8.5, stroke);
                p.line_segment([c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)], stroke);
            },
        );
        if none.clicked() {
            act.cmd(TextCommand::Background(None));
        }
        for c in BACKGROUNDS {
            let tip = if c == 0xFFFFFFFF {
                "weiss"
            } else {
                "Haftnotiz"
            };
            if swatch(ui, argb(c), f.bg == Some(signed(c)), th, tip) {
                act.cmd(TextCommand::Background(Some(signed(c))));
            }
        }
    });
    ui.separator();
    ui.label(crate::i18n::t("Rahmen"));
    match f.border {
        None => {
            if ui.button(crate::i18n::t("Rahmen hinzufügen")).clicked() {
                act.cmd(TextCommand::Border(Some(Border {
                    w: 1.5,
                    c: d.color,
                    s: BorderStyle::Solid,
                })));
            }
        }
        Some(bd) => {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::t("Dicke"));
                if ui.small_button("−").clicked() {
                    act.cmd(TextCommand::Border(Some(Border {
                        w: (bd.w - 0.5).max(0.0),
                        ..bd
                    })));
                }
                ui.label(crate::i18n::trs(format!("{}", bd.w)));
                if ui.small_button("+").clicked() {
                    act.cmd(TextCommand::Border(Some(Border {
                        w: (bd.w + 0.5).min(8.0),
                        ..bd
                    })));
                }
            });
            // Line style as a preview (like the web app), word as a hint.
            ui.horizontal(|ui| {
                for (s, label) in BORDER_STYLES {
                    let resp = button(ui, 52.0, bd.s == s, mk, label, |p, r| {
                        line_preview(p, r, s, mk.ink);
                    });
                    if resp.clicked() {
                        act.cmd(TextCommand::Border(Some(Border { s, ..bd })));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(240.0);
                for c in palette.iter().copied() {
                    if swatch(ui, argb(c), bd.c == signed(c), th, "Rahmenfarbe") {
                        act.cmd(TextCommand::Border(Some(Border { c: signed(c), ..bd })));
                    }
                }
            });
            if ui.button(crate::i18n::t("Rahmen entfernen")).clicked() {
                act.cmd(TextCommand::Border(None));
            }
        }
    }
    ui.separator();
    let can_shadow = f.border.is_some() || f.bg.is_some();
    let mut shadow = f.shadow;
    if ui
        .add_enabled(can_shadow, egui::Checkbox::new(&mut shadow, "Schatten"))
        .on_disabled_hover_text(crate::i18n::t("Nur mit Rahmen oder Hintergrund"))
        .changed()
    {
        act.cmd(TextCommand::Shadow(shadow));
    }
}
