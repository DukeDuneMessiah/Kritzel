//! Selection bar of the shared UI. Which buttons appear in which order is decided by the core
//! (`kritzel_core::selection_bar`); here it is only drawn. The text bar uses the same buttons while
//! writing (`editor_text_toolbar.rs`), so that all selections have the same order:
//!
//! Count · specific … | Duplicate Copy Cut Delete | More (· Done)
//!
//! Two looks depending on the setting "Auswahlleiste oben in der Mitte" (selection bar at the top center,
//! `selectionBarTop`):
//! - **top:** frosted glass like Android `GlassSurface`, round pill, larger buttons.
//! - **at the selection:** compact dark bar like the web app's text bar, smaller buttons.
//!
//! Both without a shadow (egui does not draw it soft enough; it looked like a stripe).

use super::*;
use eframe::egui::{PopupCloseBehavior, Response, RichText};
use kritzel_core::selection::Command;
use kritzel_core::selection_bar::{self, Entry, Item, MoreItem, Subject, Summary};

/// Colors and dimensions of a bar.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub bg: Color32,
    pub ink: Color32,
    pub hover: Color32,
    pub on: Color32,
    pub line: Color32,
    pub danger: Color32,
    pub border: Option<Color32>,
    pub radius: u8,
    /// Edge length of a button.
    pub btn: f32,
    pub icon: f32,
}

impl Look {
    /// Top center: frosted glass, 1 dp border.
    pub fn top(th: &Theme) -> Look {
        let alpha = if th.dark { 0.86 } else { 0.88 };
        Look {
            bg: th.glass_surface(alpha),
            ink: th.ink,
            hover: th.surface2,
            on: th.acc.gamma_multiply(0.18),
            line: th.line2,
            danger: th.err,
            border: Some(th.line),
            radius: 26,
            btn: 38.0,
            icon: 22.0,
        }
    }

    /// At the selection: compact and dark, stands out from the page.
    pub fn at_selection() -> Look {
        Look {
            bg: Color32::from_rgb(0x1F, 0x1F, 0x23),
            ink: Color32::from_rgb(0xF2, 0xF2, 0xF4),
            hover: Color32::from_white_alpha(28),
            on: Color32::from_white_alpha(52),
            line: Color32::from_white_alpha(46),
            danger: Color32::from_rgb(0xF8, 0x71, 0x71),
            // Keeps its edge on dark paper; on white paper nobody sees it.
            border: Some(Color32::from_white_alpha(40)),
            radius: 12,
            btn: 32.0,
            icon: 20.0,
        }
    }

    pub fn for_mode(top: bool, th: &Theme) -> Look {
        if top {
            Look::top(th)
        } else {
            Look::at_selection()
        }
    }

    /// Buttons in the dropdown menus.
    pub fn menu(th: &Theme) -> Look {
        Look {
            bg: th.surface,
            ink: th.ink,
            hover: th.line2.gamma_multiply(0.35),
            on: th.acc.gamma_multiply(0.18),
            line: th.line2,
            danger: Color32::from_rgb(0xD3, 0x2F, 0x2F),
            border: None,
            radius: 12,
            btn: 32.0,
            icon: 20.0,
        }
    }

    /// Frame of the bar with padding.
    pub fn frame(&self) -> egui::Frame {
        let pad = if self.btn > 34.0 { 7 } else { 4 };
        let frame = egui::Frame::new()
            .fill(self.bg)
            .corner_radius(self.radius)
            .inner_margin(egui::Margin::symmetric(pad + 2, pad));
        match self.border {
            Some(color) => frame.stroke(Stroke::new(1.0, color)),
            None => frame,
        }
    }
}

/// Button of the bar: surface on hover/selected, the content is drawn by `paint`.
pub(super) fn button(
    ui: &mut Ui,
    width: f32,
    on: bool,
    lk: Look,
    tip: &str,
    paint: impl FnOnce(&egui::Painter, Rect),
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, lk.btn), Sense::click());
    let resp = resp.on_hover_text(crate::i18n::tx(tip));
    if on || (resp.hovered() && ui.is_enabled()) {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            (lk.btn * 0.22).round(),
            if on { lk.on } else { lk.hover },
        );
    }
    paint(ui.painter(), rect);
    resp
}

pub(super) fn icon_button_tinted(
    ui: &mut Ui,
    icons: &mut Icons,
    name: &'static str,
    on: bool,
    lk: Look,
    tint: Color32,
    tip: &str,
) -> Response {
    let resp = button(ui, lk.btn, on, lk, tip, |_, _| {});
    let tint = if ui.is_enabled() {
        tint
    } else {
        tint.gamma_multiply(0.38)
    };
    icons.paint(ui.painter(), resp.rect.center(), lk.icon, name, tint);
    resp
}

pub(super) fn icon_button(
    ui: &mut Ui,
    icons: &mut Icons,
    name: &'static str,
    on: bool,
    lk: Look,
    tip: &str,
) -> Response {
    icon_button_tinted(ui, icons, name, on, lk, lk.ink, tip)
}

pub(super) fn text_button(
    ui: &mut Ui,
    width: f32,
    text: RichText,
    on: bool,
    lk: Look,
    tip: &str,
) -> Response {
    let color = lk.ink;
    let galley = egui::WidgetText::from(text.color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    button(
        ui,
        width.max(galley.size().x + 12.0),
        on,
        lk,
        tip,
        |p, r| {
            p.galley(r.center() - galley.size() / 2.0, galley, color);
        },
    )
}

/// A button with a small picture (drawn by `paint` into a 26 × 18 rect in the bar's ink) before a short text: the
/// kind of a coordinate system, a signal form, "+ Signal", "Umwandeln" (2026-12-18), so the bar reads by pictures.
pub(super) fn picture_button(
    ui: &mut Ui,
    text: &str,
    on: bool,
    lk: Look,
    tip: &str,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    let color = if ui.is_enabled() {
        lk.ink
    } else {
        lk.ink.gamma_multiply(0.38)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(text), font(13.0, W::Medium), color);
    let pic = vec2(26.0, 18.0);
    let width = 8.0 + pic.x + 6.0 + galley.size().x + 10.0;
    button(ui, width, on, lk, tip, |p, r| {
        let pic_rect = Rect::from_min_size(pos2(r.left() + 8.0, r.center().y - pic.y / 2.0), pic);
        paint(p, pic_rect, color);
        p.galley(
            pos2(pic_rect.right() + 6.0, r.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    })
}

/// An icon followed by a short text (the axes card "Achsen", "Ansicht").
pub(super) fn icon_text_button(
    ui: &mut Ui,
    icons: &mut Icons,
    icon: &'static str,
    text: &str,
    on: bool,
    lk: Look,
    tip: &str,
) -> Response {
    let color = if ui.is_enabled() {
        lk.ink
    } else {
        lk.ink.gamma_multiply(0.38)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(text), font(13.0, W::Medium), color);
    let size = lk.icon * 0.9;
    let width = 8.0 + size + 6.0 + galley.size().x + 10.0;
    let resp = button(ui, width, on, lk, tip, |p, r| {
        p.galley(
            pos2(
                r.left() + 8.0 + size + 6.0,
                r.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
    });
    icons.paint(
        ui.painter(),
        pos2(resp.rect.left() + 8.0 + size / 2.0, resp.rect.center().y),
        size,
        icon,
        color,
    );
    resp
}

/// Small menu below the button; closes only on a click outside.
pub(super) fn menu(resp: &Response, add: impl FnOnce(&mut Ui)) {
    menu_sized(resp, f32::INFINITY, add);
}

/// [`menu`] at most `width` wide, so that it covers no more of the drawing than it needs.
pub(super) fn menu_sized(resp: &Response, width: f32, add: impl FnOnce(&mut Ui)) {
    // egui flips a menu up when it fits above and not below; one that fits neither way scrolls inside the larger
    // room instead of running off the screen (user test 2026-12-18: the chart kind menu near the bottom edge).
    let screen = resp.ctx.content_rect();
    let room = ((screen.bottom() - resp.rect.bottom()).max(resp.rect.top() - screen.top()) - 24.0)
        .max(160.0);
    egui::Popup::from_toggle_button_response(resp)
        .app_menu()
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(6.0)
        .show(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
            ui.set_max_width(width.min(ui.available_width()));
            // egui gives a popup 400 points at first, however much room there is.
            ui.set_max_height(room);
            crate::wheel_scroll::vertical(
                ui,
                "sel_bar_menu",
                egui::ScrollArea::vertical().max_height(room),
                add,
            );
        });
}

/// Whether the menu of this bar button is open.
pub(super) fn menu_open(resp: &Response) -> bool {
    egui::Popup::is_id_open(&resp.ctx, egui::Popup::default_response_id(resp))
}

/// Words between the buttons of the bar, on the same middle line.
pub(super) fn caption(ui: &mut Ui, lk: Look, text: &str) {
    let galley = (ui.painter()).layout_no_wrap(text.to_owned(), font(13.0, W::Semi), lk.ink);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 6.0, lk.btn), Sense::hover());
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, lk.ink);
}

pub(super) fn separator(ui: &mut Ui, lk: Look) {
    let (rect, _) = ui.allocate_exact_size(vec2(11.0, lk.btn), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(lk.btn * 0.22),
        Stroke::new(1.0, lk.line),
    );
}

/// A button of the shared part. Returns `true` when tapped.
pub(super) fn common_button(ui: &mut Ui, icons: &mut Icons, entry: Entry<Item>, lk: Look) -> bool {
    let (icon, tip) = match entry.item {
        Item::Duplicate => ("mi_ControlPointDuplicate", "Duplizieren"),
        Item::Copy => ("mi_ContentCopy", "Kopieren"),
        Item::Cut => ("mi_ContentCut", "Ausschneiden"),
        Item::Delete => ("mi_Delete", "Löschen"),
        _ => return false,
    };
    let tint = if entry.item == Item::Delete {
        lk.danger
    } else {
        lk.ink
    };
    ui.add_enabled_ui(entry.enabled, |ui| {
        icon_button_tinted(ui, icons, icon, false, lk, tint, tip).clicked()
    })
    .inner
}

/// Icon and label of an entry in "Mehr" (more).
pub(super) fn more_label(item: MoreItem) -> (&'static str, &'static str) {
    match item {
        MoreItem::Paste => ("mi_ContentPaste", "Einfügen"),
        MoreItem::Lock => ("mi_Lock", "Sperren"),
        MoreItem::Unlock => ("mi_LockOpen", "Entsperren"),
        MoreItem::ToFront => ("mi_FlipToFront", "Nach vorne"),
        MoreItem::ToBack => ("mi_FlipToBack", "Nach hinten"),
        MoreItem::AutoWidth => ("mi_AutoFixHigh", "Breite automatisch"),
        MoreItem::Cover => ("mi_VisibilityOff", "Abdecken (Lernmodus)"),
        MoreItem::LineStyle => ("mi_Gesture", "Strichart wechseln"),
        MoreItem::SaveBlock => ("mi_Bookmarks", "Als Baustein speichern …"),
        MoreItem::Comment => ("a_addComment", "Kommentieren"),
        MoreItem::SineWaves => ("mi_Gesture", "Sinus: Wiederholungen ändern"),
        MoreItem::Turn => ("mi_RotateRight", "Um 90° drehen"),
        MoreItem::Mirror => ("mi_Flip", "Spiegeln"),
        MoreItem::Ungroup => ("mi_LinkOff", "Bauteil auflösen"),
        MoreItem::Size => ("mi_ZoomIn", "Grösse …"),
        MoreItem::DiagramValues => ("mi_MyLocation", "Werte ablesen"),
        MoreItem::DiagramTidy => ("mi_AutoFixHigh", "Linien glätten"),
        MoreItem::DiagramCurve => ("mi_Gesture", "Kurve ziehen"),
        MoreItem::DiagramDigits => ("mi_Draw", "Eigene Zeichen …"),
    }
}

/// Button "Mehr" (more) with its menu. Returns the chosen entry.
pub(super) fn more_button(
    ui: &mut Ui,
    icons: &mut Icons,
    entries: &[Entry<MoreItem>],
    lk: Look,
    th: &Theme,
) -> Option<MoreItem> {
    let any = entries.iter().any(|e| e.enabled);
    let resp = ui
        .add_enabled_ui(any, |ui| {
            icon_button(ui, icons, "m_more", false, lk, "Mehr")
        })
        .inner;
    let mut chosen = None;
    egui::Popup::menu(&resp).app_menu().show(|ui| {
        ui.set_width(pointer::menu_width(
            ui,
            entries.iter().map(|e| (more_label(e.item).1, "")),
        ));
        for entry in entries {
            let (icon, label) = more_label(entry.item);
            if pointer::menu_row(ui, icons, th, icon, label, "", entry.enabled).clicked() {
                chosen = Some(entry.item);
                ui.close();
            }
        }
    });
    chosen
}

/// Buttons of the text bar (formats for whole boxes or the selection).
fn is_text_item(item: Item) -> bool {
    matches!(
        item,
        Item::TextFont
            | Item::TextColor
            | Item::TextSize
            | Item::TextStyle
            | Item::TextAlign
            | Item::TextList
            | Item::TextHighlight
            | Item::TextLink
            | Item::TextFrame
            | Item::TextComment
    )
}

/// "Grösse …" dialog: the new size of the selection in percent of the current one.
pub(super) struct SizeDialog {
    percent: String,
    /// Scale the line widths along (off: they keep their value, so a halved circuit keeps its line weight).
    scale_widths: bool,
    focused: bool,
}

impl Default for SizeDialog {
    fn default() -> Self {
        Self {
            percent: "100".into(),
            scale_widths: false,
            focused: false,
        }
    }
}

/// Percent from the input field: "50", "50 %", "62,5". `None` when it is not a number in range.
fn parse_percent(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('%').trim().replace(',', ".");
    let percent: f64 = text.parse().ok()?;
    kritzel_core::selection::SCALE_RANGE
        .contains(&(percent / 100.0))
        .then_some(percent)
}

/// A comment's writing sheet offers no comment of its own (user wish 2026-12-12): "Kommentieren" goes from a bar.
pub(super) fn without_comments(layout: &mut selection_bar::Layout) {
    layout.more.retain(|e| e.item != MoreItem::Comment);
    for group in &mut layout.specific {
        group.retain(|e| e.item != Item::TextComment);
    }
    layout.specific.retain(|group| !group.is_empty());
}

impl Editor {
    /// Layout of the bar for the current selection.
    pub(super) fn sel_layout(&self) -> selection_bar::Layout {
        let tapes = self.sel_covers().len();
        let mut layout = selection_bar::layout(Subject::Objects(
            Summary::of(self.elements(), &self.sel).with_tapes(tapes),
        ));
        if self.selected_integral().is_some() {
            layout.specific.clear();
            layout.more.retain(|e| {
                !matches!(
                    e.item,
                    MoreItem::DiagramValues | MoreItem::DiagramTidy | MoreItem::DiagramCurve
                )
            });
        }
        if self.view_locked {
            without_comments(&mut layout);
        }
        layout
    }

    /// Color, width and pen of the first selected ink (stroke or shape), if any.
    pub(super) fn sel_ink(&self) -> Option<(i64, f64, bool)> {
        self.elements().iter().find_map(|e| match e {
            Element::Stroke(s) if self.sel.contains(&s.id) && !e.locked() => {
                Some((s.c, s.w, s.pen == "HIGHLIGHTER"))
            }
            Element::Shape(s) if self.sel.contains(&s.id) && !e.locked() => {
                Some((s.c, s.w, s.pen == "HIGHLIGHTER"))
            }
            _ => None,
        })
    }

    /// Color of the first selected element that has one (ink or text box).
    fn sel_color(&self) -> Option<i64> {
        self.elements()
            .iter()
            .find_map(|e| match e {
                Element::Stroke(s) if self.sel.contains(&s.id) && !e.locked() => Some(s.c),
                Element::Shape(s) if self.sel.contains(&s.id) && !e.locked() => {
                    let filling = s.f.filter(|_| s.extra.contains_key("area"));
                    Some(filling.map_or(s.c, |f| i64::from((f as u32 | 0xFF00_0000) as i32)))
                }
                Element::Text(t) if self.sel.contains(&t.id) && !e.locked() => Some(t.c),
                _ => None,
            })
            .or_else(|| self.sel_covers().first().map(|c| c.c))
    }

    /// Line style of the first selected ink (0 solid … 3).
    /// Gives the selected sine one more repetition (back to 1 after the most), as one undo step.
    pub(super) fn next_sine_periods(&mut self) {
        let before = self.elements().to_vec();
        let mut after = before.clone();
        let mut changed = false;
        for e in &mut after {
            if let Element::Shape(s) = e
                && self.sel.contains(&s.id)
                && let Some(n) = kritzel_core::shapes::sine_periods(s)
            {
                let next = n % kritzel_core::shapes::SINE_MAX_PERIODS + 1;
                changed |= kritzel_core::shapes::set_sine_periods(s, next);
            }
        }
        if changed {
            self.replace_after_command(after);
            self.dirty = true;
        }
    }

    fn sel_dash(&self) -> i64 {
        self.elements()
            .iter()
            .find_map(|e| match e {
                Element::Stroke(s) if self.sel.contains(&s.id) => Some(s.d.unwrap_or(0) & 3),
                Element::Shape(s) if self.sel.contains(&s.id) => Some(s.d.unwrap_or(0) & 3),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Tape over the selection (core `cover_tools::cover_selection`, Android "Abdecken" / cover), one undo step.
    pub(super) fn cover_sel(&mut self) {
        let page = self.page_ref().clone();
        self.next_id += 1;
        let id = format!("cv{}-{}", super::now_ms(), self.next_id);
        let color = self.study.color as i64;
        match kritzel_core::cover_tools::cover_selection(
            self.elements(),
            &self.sel,
            &id,
            page.w,
            page.h,
            color,
        ) {
            Some(cover) => self.add_cover(cover),
            None => {
                self.pending_toast =
                    Some("Für diese Auswahl lässt sich kein Klebeband anlegen.".into())
            }
        }
    }

    /// Selected, unlocked text boxes.
    fn sel_texts(&self) -> Vec<kritzel_core::model::Text> {
        self.elements()
            .iter()
            .filter_map(|e| match e {
                Element::Text(t) if self.sel.contains(&t.id) && !e.locked() => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    /// Text bar commands on all selected boxes (core `apply_to_field`). One undo step per
    /// command; dragging the size handle stays one step for the whole movement.
    pub(super) fn apply_text_commands(
        &mut self,
        commands: &[(
            kritzel_core::text::command::TextCommand,
            kritzel_core::text::history::ChangeKind,
        )],
    ) {
        use kritzel_core::text::history::ChangeKind;
        let dragging = commands.iter().any(|(_, kind)| *kind == ChangeKind::Drag);
        if commands.is_empty() {
            self.sel_text_drag = false;
            return;
        }
        if !(dragging && self.sel_text_drag) {
            self.snapshot();
        }
        self.sel_text_drag = dragging;
        let ids: Vec<String> = self.sel_texts().into_iter().map(|t| t.id).collect();
        for (cmd, _) in commands {
            for element in self.elements_mut().iter_mut() {
                if let Element::Text(t) = element
                    && ids.contains(&t.id)
                {
                    *t = kritzel_core::text::command::apply_to_field(t, cmd.clone());
                }
            }
        }
        for id in &ids {
            self.cache.remove(id);
        }
        self.invalidate_shapes();
        self.dirty = true;
    }

    /// The floating selection bar. `sel_bar` is set by `paint_selection`; here it is drawn and its
    /// measured size is remembered for the position in the next frame.
    pub(super) fn selection_bar_ui(&mut self, ui: &mut Ui, th: &Theme) {
        let Some(bar) = self.sel_bar else {
            return;
        };
        if self.input_blocked {
            self.sel_bar = None;
            self.signal.pad = None;
            return;
        }
        // On a phone there is one place for two bars: while the tiles of a sketch can still be switched they have it.
        if self.signal.tiles_cover(bar) {
            self.sel_bar = None;
            return;
        }
        let layout = self.sel_layout();
        let lk = Look::for_mode(self.selection_bar_top, th);
        let ctx = ui.ctx().clone();
        let mut command = None;
        let mut action = None;
        let mut mark_pick = None;
        // Narrow area (second notebook alongside): the bar wraps instead of sticking out over the half.
        let max_w = self
            .canvas_rect
            .map_or(f32::INFINITY, |r| (r.width() - 24.0).max(200.0));
        // Several text boxes: formats like in the text bar, display according to the first box.
        let text_draft = self
            .sel_texts()
            .first()
            .map(kritzel_core::text::command::FieldDraft::of_text);
        let (palette, page_scale) = (self.palette.clone(), self.page_scale());
        let link_id = ui.scope_id().with("sel_text_link");
        let mut text_actions = super::text_toolbar::Actions::default();
        let integral = self.selected_integral();
        let chart_bar = integral.is_some() || self.chart_selection();
        let area = egui::Area::new(ui.scope_id().with(("sel_bar", &self.file.meta.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(bar.min)
            .show(&ctx, |ui| {
                ui.set_max_width(max_w);
                lk.frame().show(ui, |ui| {
                    // A coordinate system or one of its signals gets its own layout (user feedback 2026-12-17):
                    // row 1 says what is selected, row 2 holds only what can be done there and wraps instead of
                    // running off the screen.
                    if chart_bar {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if let Some((d, p)) = &integral {
                                    self.integral_result(ui, lk, d, *p);
                                } else {
                                    self.signal_scope_header(ui, lk, th);
                                }
                                separator(ui, lk);
                                for entry in layout.common {
                                    if common_button(ui, &mut self.text_icons, entry, lk) {
                                        action = Some(Ok(entry.item));
                                    }
                                }
                                if let Some(item) =
                                    more_button(ui, &mut self.text_icons, &layout.more, lk, th)
                                {
                                    action = Some(Err(item));
                                }
                            });
                            if let Some((chart, p)) = &integral {
                                self.integral_controls(ui, lk, th, chart, *p, max_w.min(620.));
                                return;
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.set_max_width(max_w.min(700.0));
                                ui.spacing_mut().item_spacing.x = 2.0;
                                // Axes are set in the chart's "Ansicht" menu, not in a dialog (2026-12-19).
                                // An area has no line of its own to make thicker.
                                let area =
                                    (self.sel.first()).is_some_and(|id| self.is_chart_area(id));
                                let groups: Vec<Vec<_>> = layout
                                    .specific
                                    .iter()
                                    .map(|g| {
                                        g.iter()
                                            .filter(|e| e.item != Item::DiagramAxes)
                                            .filter(|e| !(area && e.item == Item::InkWidth))
                                            .copied()
                                            .collect()
                                    })
                                    .filter(|g: &Vec<_>| !g.is_empty())
                                    .collect();
                                for (i, group) in groups.iter().enumerate() {
                                    if i > 0 {
                                        separator(ui, lk);
                                    }
                                    for entry in group {
                                        if let Some(c) = self.specific_button(ui, *entry, lk, th) {
                                            command = Some(c);
                                        }
                                    }
                                }
                                if !groups.is_empty() {
                                    separator(ui, lk);
                                }
                                self.signal_buttons(ui, lk, th);
                            });
                        });
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if let Some(count) = layout.count {
                            let galley = ui.painter().layout_no_wrap(
                                count.to_string(),
                                font(15.0, W::Semi),
                                lk.ink,
                            );
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(galley.size().x + 16.0, lk.btn),
                                Sense::hover(),
                            );
                            ui.painter().galley(
                                rect.center() - galley.size() / 2.0,
                                galley,
                                lk.ink,
                            );
                        }
                        for group in &layout.specific {
                            separator(ui, lk);
                            for entry in group {
                                if let (true, Some(d)) = (is_text_item(entry.item), &text_draft) {
                                    super::text_toolbar::text_item(
                                        ui,
                                        &mut self.text_icons,
                                        d,
                                        th,
                                        lk,
                                        Look::menu(th),
                                        &palette,
                                        page_scale,
                                        link_id,
                                        entry.item,
                                        &mut text_actions,
                                    );
                                } else if let Some(c) = self.specific_button(ui, *entry, lk, th) {
                                    command = Some(c);
                                }
                            }
                        }
                        if let Some(pick) = self.wire_marks_button(ui, lk, th) {
                            mark_pick = Some(pick);
                        }
                        self.geometry_buttons(ui, lk, th);
                        self.signal_buttons(ui, lk, th);
                        self.sketch_button(ui, lk);
                        separator(ui, lk);
                        for entry in layout.common {
                            if common_button(ui, &mut self.text_icons, entry, lk) {
                                action = Some(Ok(entry.item));
                            }
                        }
                        if let Some(item) =
                            more_button(ui, &mut self.text_icons, &layout.more, lk, th)
                        {
                            action = Some(Err(item));
                        }
                    });
                });
            });
        let measured = area.response.rect;
        if (measured.size() - self.sel_bar_size).length() > 0.5 {
            self.sel_bar_size = measured.size();
            ctx.request_repaint();
        }
        self.sel_bar = Some(measured);
        if let Some(command) = command {
            self.apply_touch_command(command);
            self.dirty = true;
        }
        self.apply_text_commands(&text_actions.commands);
        if let Some((id, at, kind)) = mark_pick {
            self.set_wire_mark(&id, at, kind);
        }
        match action {
            Some(Ok(Item::Duplicate)) => self.duplicate_sel(),
            Some(Ok(Item::Copy)) => self.pending_clipboard = Some(clipboard::ClipboardAction::Copy),
            Some(Ok(Item::Cut)) => self.pending_clipboard = Some(clipboard::ClipboardAction::Cut),
            Some(Ok(Item::Delete)) => self.delete_sel(),
            Some(Err(MoreItem::Paste)) => {
                self.pending_clipboard = Some(clipboard::ClipboardAction::Paste)
            }
            Some(Err(MoreItem::Lock | MoreItem::Unlock)) => self.lock_sel(),
            Some(Err(MoreItem::ToFront)) => {
                self.apply_touch_command(Command::Reorder { front: true })
            }
            Some(Err(MoreItem::ToBack)) => {
                self.apply_touch_command(Command::Reorder { front: false })
            }
            Some(Err(MoreItem::Cover)) => self.cover_sel(),
            Some(Err(MoreItem::LineStyle)) => {
                let next = (self.sel_dash() + 1) % 4;
                self.apply_touch_command(Command::Dash { kind: next });
                self.dirty = true;
            }
            Some(Err(MoreItem::SineWaves)) => self.next_sine_periods(),
            Some(Err(MoreItem::SaveBlock)) => self.pending_action = Some(EdAction::BlockGallery),
            Some(Err(MoreItem::Comment)) => self.comment_selection(),
            Some(Err(item @ (MoreItem::Turn | MoreItem::Mirror))) => {
                self.turn_selection(item == MoreItem::Mirror, 1);
            }
            Some(Err(MoreItem::Size)) => self.size_dialog = Some(SizeDialog::default()),
            Some(Err(MoreItem::DiagramValues)) => {
                if let Some(dg) = self.active_diagram() {
                    self.diagram_action("Werte", &dg);
                }
            }
            Some(Err(MoreItem::DiagramTidy)) => {
                if let Some(dg) = self.active_diagram() {
                    self.diagram_action("Glätten", &dg);
                }
            }
            Some(Err(MoreItem::DiagramCurve)) => {
                if let Some(dg) = self.active_diagram() {
                    self.diagram_action("Ziehen", &dg);
                }
            }
            Some(Err(MoreItem::DiagramDigits)) => self.begin_digit_recording(),
            Some(Err(MoreItem::Ungroup)) => {
                let split = kritzel_core::schematic::split(self.elements(), &self.sel);
                self.replace_after_command(split);
            }
            _ => {}
        }
    }

    /// Scales the selection (whole components) about the center of its frame as one undo step; in schematic mode the
    /// wires follow and the connection points go back onto the grid.
    pub(super) fn scale_selection(&mut self, factor: f64, keep_widths: bool) {
        self.grow_selection();
        let before = self.elements().to_vec();
        match kritzel_core::selection::scaled_by(&before, &self.sel, factor, keep_widths) {
            Ok(mut elements) if elements != before => {
                self.follow_wires(&mut elements);
                self.snapshot();
                *self.elements_mut() = elements;
                self.selection_scene = None;
                self.invalidate_shapes();
                if self.schematic_mode {
                    self.snap_inserted_block();
                }
                self.dirty = true;
            }
            Ok(_) => {}
            Err(error) => self.pending_toast = Some(error),
        }
    }

    /// The "Grösse …" dialog of the selection menu (both views: the menu is the same). A card in the app style
    /// (docs/UI_STYLE.md): preset chips, the value field, a switch row and the card buttons.
    pub(super) fn size_dialog_ui(&mut self, ui: &mut Ui, th: &Theme) {
        let Some(mut dialog) = self.size_dialog.take() else {
            return;
        };
        let mut done = false;
        let mut apply = None;
        let modal =
            crate::material::card(ui.ctx(), th, egui::Id::unique("size_dialog"), 340.0, |ui| {
                crate::material::card_title(ui, th, "Grösse ändern", None);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for percent in ["50", "75", "125", "200"] {
                        if crate::widgets::chip(
                            ui,
                            th,
                            dialog.percent == percent,
                            &format!("{percent} %"),
                        )
                        .clicked()
                        {
                            dialog.percent = percent.into();
                        }
                    }
                });
                crate::widgets::row(ui, |ui| {
                    let field = crate::widgets::text_field(ui, th, &mut dialog.percent, "", 110.0);
                    if !dialog.focused {
                        field.request_focus();
                        dialog.focused = true;
                    }
                    ui.label(
                        egui::RichText::new("%")
                            .font(font(13.5, W::Medium))
                            .color(th.ink),
                    );
                });
                crate::widgets::switch_row(
                    ui,
                    th,
                    &mut dialog.scale_widths,
                    "Strichstärke mitskalieren",
                );
                let percent = parse_percent(&dialog.percent);
                if percent.is_none() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(
                            "Gib einen Wert zwischen 5 und 2000 ein.",
                        ))
                        .font(font(12.5, W::Regular))
                        .color(th.err),
                    );
                }
                ui.add_space(6.0);
                let answer = crate::material::card_buttons(ui, th, Some("Abbrechen"), "OK", false);
                // OK (or Enter) only with a valid value; the error line above says why not.
                if percent.is_some()
                    && (answer == Some(true) || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    apply = percent;
                    done = true;
                }
                if answer == Some(false) {
                    done = true;
                }
            });
        if modal.should_close() {
            done = true;
        }
        if let Some(percent) = apply {
            self.scale_selection(percent / 100.0, !dialog.scale_widths);
        }
        if !done {
            self.size_dialog = Some(dialog);
        }
    }

    /// Sets or removes a terminal symbol or direction arrow on a wire, one undo step.
    pub(super) fn set_wire_mark(
        &mut self,
        id: &str,
        at: f64,
        kind: Option<kritzel_core::schematic::MarkKind>,
    ) {
        if !self
            .elements()
            .iter()
            .any(|e| e.id() == Some(id) && kritzel_core::schematic::is_wire(e))
        {
            return;
        }
        self.snapshot();
        if let Some(wire) = self.elements_mut().iter_mut().find(|e| e.id() == Some(id)) {
            kritzel_core::schematic::put_mark(wire, at, kind);
        }
        self.selection_scene = None;
        self.invalidate_shapes();
        self.dirty = true;
    }

    /// "Markierung" menu for a single selected wire: symbols at both ends (empty or filled circle, arrow out or in)
    /// and along the wire (an arrow that is turned around by tapping it again). Returns the wire, position and symbol
    /// that were picked (`None` = remove).
    fn wire_marks_button(
        &mut self,
        ui: &mut Ui,
        lk: Look,
        th: &Theme,
    ) -> Option<(String, f64, Option<kritzel_core::schematic::MarkKind>)> {
        use kritzel_core::schematic::{self, MarkKind};
        if !self.schematic_mode {
            return None;
        }
        let [id] = &self.sel[..] else {
            return None;
        };
        let wire = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(id.as_str()) && schematic::is_wire(e))?
            .clone();
        let id = id.clone();
        separator(ui, lk);
        let resp = text_button(
            ui,
            0.0,
            RichText::new(crate::i18n::t("Markierung")),
            false,
            lk,
            "Symbole an den Enden und auf der Leitung",
        );
        let mut pick = None;
        // One captioned group of chips per place (docs/UI_STYLE.md: chips, not egui's selectable labels).
        menu(&resp, |ui| {
            ui.set_width(380.0);
            for (label, at) in [
                ("Anfang", schematic::START),
                ("Mitte", schematic::MIDDLE),
                ("Ende", schematic::END),
            ] {
                let current = schematic::mark_at(&wire, at);
                let end = at != schematic::MIDDLE;
                // Arrow pointing away from the wire at an end: along it at the end, against it at the start.
                let outward = if at == schematic::START {
                    MarkKind::Backward
                } else {
                    MarkKind::Forward
                };
                pointer::menu_caption(ui, th, label);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.add_space(4.0);
                    let mut choose = |text: &str, kind: Option<MarkKind>, on: bool| {
                        if crate::widgets::chip(ui, th, on, text).clicked() {
                            pick = Some((id.clone(), at, kind));
                        }
                    };
                    choose("Ohne", None, current.is_none());
                    choose(
                        "Kreis leer",
                        Some(MarkKind::Ring),
                        current == Some(MarkKind::Ring),
                    );
                    choose(
                        "Kreis voll",
                        Some(MarkKind::Dot),
                        current == Some(MarkKind::Dot),
                    );
                    if end {
                        let inward = outward.flipped();
                        choose("Pfeil nach aussen", Some(outward), current == Some(outward));
                        choose("Pfeil nach innen", Some(inward), current == Some(inward));
                    } else {
                        // Tapping the arrow again turns it around.
                        let next = match current {
                            Some(kind) if kind.is_arrow() => kind.flipped(),
                            _ => MarkKind::Forward,
                        };
                        choose(
                            "Pfeil (nochmal tippen: umdrehen)",
                            Some(next),
                            current.is_some_and(MarkKind::is_arrow),
                        );
                    }
                });
            }
        });
        pick
    }

    /// Turns the selection by `quarters` clockwise quarter turns, or mirrors it left to right, as one undo step; wires
    /// of a circuit follow. Used by the "more" menu and by the buttons above a selected component.
    pub(super) fn turn_selection(&mut self, mirror: bool, quarters: usize) {
        let before = self.elements().to_vec();
        let mut turned = before.clone();
        for _ in 0..quarters.max(1) {
            turned = kritzel_core::schematic::turned(&turned, &self.sel, mirror);
        }
        self.replace_after_command(turned);
        // Connection points go back onto the grid.
        self.snap_inserted_block();
        if self.schematic_mode {
            let mut after = self.elements().to_vec();
            kritzel_core::schematic::follow(&before, &mut after);
            kritzel_core::schematic::tidy_junctions(&mut after);
            if after != self.elements() {
                *self.elements_mut() = after;
                self.invalidate_shapes();
            }
        }
    }

    /// New elements of the page as one undo step.
    fn replace_after_command(&mut self, elements: Vec<Element>) {
        if elements == self.elements() {
            return;
        }
        self.snapshot();
        *self.elements_mut() = elements;
        self.selection_scene = None;
        self.invalidate_shapes();
        self.dirty = true;
    }

    /// A selection-specific button. Returns a core command if one was chosen.
    fn specific_button(
        &mut self,
        ui: &mut Ui,
        entry: Entry<Item>,
        lk: Look,
        th: &Theme,
    ) -> Option<Command> {
        match entry.item {
            Item::InkWidth => self.sel_width_button(ui, lk, th),
            Item::Color => self.sel_color_button(ui, lk, th),
            Item::AlignHandwriting => {
                // Use the shared touch target height on Android. The bar wraps the label as one unit.
                let lk = Look {
                    btn: lk.btn.max(crate::widgets::row_height()),
                    ..lk
                };
                if text_button(
                    ui,
                    0.0,
                    RichText::new(crate::i18n::t("Handschrift ausrichten"))
                        .font(font(13.0, W::Medium)),
                    false,
                    lk,
                    "Handschrift ausrichten",
                )
                .clicked()
                    && let Err(error) = self.begin_alignment()
                {
                    self.pending_toast = Some(error);
                }
                None
            }
            Item::DiagramAxes | Item::DiagramTidy | Item::DiagramCurve | Item::DiagramValues => {
                let (icon, name) = match entry.item {
                    Item::DiagramAxes => ("mi_Tune", "Achsen"),
                    Item::DiagramTidy => ("mi_AutoFixHigh", "Glätten"),
                    Item::DiagramCurve => ("mi_Gesture", "Ziehen"),
                    _ => ("mi_MyLocation", "Werte"),
                };
                let on = (entry.item == Item::DiagramCurve
                    && self.diagram.mode == super::diagram_ui::Mode::Curve)
                    || (entry.item == Item::DiagramValues
                        && self.diagram.mode == super::diagram_ui::Mode::Read);
                let tip = match name {
                    "Achsen" => "Achsen und Bereich",
                    "Glätten" => "Diagramm glätten",
                    "Ziehen" => "Kurve ziehen",
                    _ => "Werte ablesen",
                };
                if icon_button(ui, &mut self.text_icons, icon, on, lk, tip).clicked()
                    && let Some(dg) = self.active_diagram()
                {
                    self.diagram_action(name, &dg);
                }
                None
            }
            Item::TableEdit => {
                if icon_button(
                    ui,
                    &mut self.text_icons,
                    "mi_GridOn",
                    false,
                    lk,
                    "Tabelle bearbeiten",
                )
                .clicked()
                    && let Some(id) = self.sel.first().cloned()
                    && let Err(error) = self.begin_inline_table(&id, Some((0, 0)))
                {
                    self.pending_toast = Some(error);
                }
                None
            }
            Item::NoteEdit => {
                if icon_button(
                    ui,
                    &mut self.text_icons,
                    "a_description",
                    false,
                    lk,
                    "Markdown bearbeiten",
                )
                .clicked()
                    && let Some(id) = self.sel.first().cloned()
                    && let Err(error) = self.edit_note_card(&id)
                {
                    self.pending_toast = Some(error);
                }
                None
            }
            Item::ClipBackground => {
                self.clip_background_button(ui, lk);
                None
            }
            // Lock image: directly in the bar. Once locked it can no longer be selected, and the bar disappears.
            Item::LockObject => {
                if icon_button(ui, &mut self.text_icons, "mi_Lock", false, lk, "Sperren").clicked()
                {
                    self.lock_sel();
                }
                None
            }
            // Text formats exist only while writing (text bar).
            _ => None,
        }
    }

    /// Clip: remove or show the background (core `clip`). Highlighted while it is removed.
    /// Grayed out without a stored original (the core then returns `enabled = false`, here additionally a missing
    /// original file); hover (PC) and tap (tablet, no hover) state the reason. The button therefore stays
    /// tappable and is only drawn faded.
    fn clip_background_button(&mut self, ui: &mut Ui, lk: Look) {
        let state = self.selected_clip_state().map(|(_, state)| state);
        let reason = match state {
            // An ordinary image becomes the original itself on the first removal.
            Some(kritzel_core::clip::Background::NoOriginal) => None,
            Some(state) => kritzel_core::clip::unavailable_reason(state),
            None => Some("Bitte zuerst einen Ausschnitt auswählen."),
        };
        let cleared = state == Some(kritzel_core::clip::Background::Cleared);
        let busy = self.clip_background_busy();
        let tip = match (reason, busy, cleared) {
            (Some(reason), _, _) => reason,
            (None, true, _) => "Hintergrund wird entfernt …",
            (None, false, true) => "Hintergrund zeigen",
            (None, false, false) => "Hintergrund entfernen",
        };
        let ink = if reason.is_some() || busy {
            lk.ink.gamma_multiply(0.38)
        } else {
            lk.ink
        };
        // Checkerboard = transparent: background removed.
        let resp = button(ui, lk.btn, cleared, lk, tip, |p, r| {
            let side = lk.icon * 0.8;
            let frame = Rect::from_center_size(r.center(), vec2(side, side));
            let cell = side / 4.0;
            for row in 0..4 {
                for col in 0..4 {
                    if (row + col) % 2 == 0 {
                        let min = frame.min + vec2(col as f32 * cell, row as f32 * cell);
                        p.rect_filled(
                            Rect::from_min_size(min, vec2(cell, cell)),
                            0.0,
                            ink.gamma_multiply(0.55),
                        );
                    }
                }
            }
            p.rect_stroke(frame, 2.0, Stroke::new(1.5, ink), egui::StrokeKind::Middle);
        });
        if resp.clicked() {
            let result = match reason {
                Some(reason) => Err(reason.to_string()),
                None => self.toggle_clip_background(ui.ctx()),
            };
            if let Err(error) = result {
                self.pending_toast = Some(error);
            }
        }
    }

    /// Color dot: choose a pen bar color. One undo step.
    fn sel_color_button(&mut self, ui: &mut Ui, lk: Look, th: &Theme) -> Option<Command> {
        let color = self.sel_color()?;
        let swatch = |c: i64| {
            let col = ink::color(c, "");
            Color32::from_rgb(col.r(), col.g(), col.b())
        };
        let resp = button(ui, lk.btn, false, lk, "Farbe ändern", |p, r| {
            p.circle_filled(r.center(), lk.btn * 0.29, swatch(color));
            p.circle_stroke(r.center(), lk.btn * 0.29, Stroke::new(1.0, lk.line));
        });
        let mut command = None;
        // Chosen palette, followed by the first custom one (without duplicate colors if it is already chosen).
        let mut colors: Vec<i64> =
            Vec::with_capacity(self.palette.len() + self.custom_palette.len());
        for c in self
            .palette
            .iter()
            .map(|c| *c as i32 as i64)
            .chain(self.custom_palette.iter().copied())
        {
            if !colors.contains(&c) {
                colors.push(c);
            }
        }
        let signal = self
            .selected_touch_shape()
            .is_some_and(|s| s.k == kritzel_core::signal::KIND);
        if resp.clicked() {
            self.signal.picker = None;
        }
        menu(&resp, |ui| {
            ui.set_width(if cfg!(target_os = "android") {
                312.
            } else {
                260.
            });
            super::pointer::menu_caption(ui, th, "Farbe");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for &c in &colors {
                    if crate::widgets::color_swatch(
                        ui,
                        th,
                        c as u32,
                        (c as u32 & 0xffffff) == (color as u32 & 0xffffff),
                    )
                    .clicked()
                    {
                        command = Some(Command::Recolor { color: c });
                        ui.close();
                    }
                }
            });
            if signal {
                if let Some(picker) = &mut self.signal.picker {
                    picker.ui(ui, th);
                    if crate::widgets::button(
                        ui,
                        th,
                        &mut self.text_icons,
                        crate::widgets::Kind::Primary,
                        None,
                        "Übernehmen",
                        true,
                    )
                    .clicked()
                    {
                        command = Some(Command::Recolor {
                            color: picker.color() as i32 as i64,
                        });
                        ui.close();
                    }
                } else if crate::widgets::chip(ui, th, false, "Weitere Farben …").clicked() {
                    self.signal.picker = Some(crate::color_picker::ColorPicker::new(color as u32));
                }
            }
        });
        command
    }

    /// Width from the same steps as for the pen (marker steps for the highlighter). One undo step.
    fn sel_width_button(&mut self, ui: &mut Ui, lk: Look, th: &Theme) -> Option<Command> {
        let (color, width, marker) = self.sel_ink()?;
        let pen = if marker { "HIGHLIGHTER" } else { "" };
        let label = if width.fract().abs() < 0.01 {
            format!("{width:.0}")
        } else {
            format!("{width:.1}")
        };
        let resp = button(ui, lk.btn, false, lk, "Stärke ändern", |p, r| {
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tx(&label),
                font(14.0, W::Semi),
                lk.ink,
            );
        });
        let mut command = None;
        // The tapered slider of the tool row (user wish 2026-11-30); while dragging only the preview follows, the
        // width is applied on release (one undo step).
        let range = if marker {
            kritzel_core::tool_bar::MARKER_RANGE
        } else {
            kritzel_core::tool_bar::PEN_RANGE
        };
        let drag_id = resp.id.with("width_drag");
        egui::Popup::menu(&resp)
            .app_menu()
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(280.0);
                let shown: f64 = ui.data(|d| d.get_temp(drag_id)).unwrap_or(width);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::t("Stärke"))
                            .font(font(13.0, W::Semi))
                            .color(th.ink),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} pt", fmt_w(shown)))
                                .font(font(13.0, W::Medium))
                                .color(th.muted),
                        );
                    });
                });
                // Preview of the stroke in its color and the chosen width.
                let (line, _) = ui.allocate_exact_size(vec2(280.0, 30.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        pos2(line.left() + 16.0, line.center().y),
                        pos2(line.right() - 16.0, line.center().y),
                    ],
                    Stroke::new((shown as f32).clamp(0.5, 24.0), ink::color(color, pen)),
                );
                let (slider, chosen) = super::tool_row::tapered_slider(ui, th, shown, range, 280.0);
                if let Some(w) = chosen {
                    ui.data_mut(|d| d.insert_temp(drag_id, w));
                }
                if slider.drag_stopped() || slider.clicked() {
                    if let Some(w) = chosen.filter(|w| (w - width).abs() > 1e-9) {
                        command = Some(Command::Width { width: w });
                    }
                    ui.data_mut(|d| d.remove::<f64>(drag_id));
                }
            });
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_input_accepts_comma_percent_sign_and_refuses_out_of_range() {
        assert_eq!(parse_percent("50"), Some(50.0));
        assert_eq!(parse_percent(" 62,5 % "), Some(62.5));
        assert_eq!(parse_percent("200%"), Some(200.0));
        assert_eq!(parse_percent("4"), None);
        assert_eq!(parse_percent("2500"), None);
        assert_eq!(parse_percent("abc"), None);
    }

    #[test]
    fn the_selection_scales_by_an_exact_factor_in_one_undo_step() {
        let mut ed = super::super::test_util::editor_pages(1, Tool::Shape);
        ed.begin_shape(20.0, 20.0);
        ed.finish_shape(120.0, 80.0);
        ed.sel = vec![ed.elements()[0].id().unwrap().to_owned()];
        let width = |ed: &Editor| {
            let b = kritzel_core::selection::bounds(&ed.elements()[0]).unwrap();
            b.r - b.l
        };
        let before = width(&ed);
        ed.scale_selection(0.5, true);
        assert!(
            (width(&ed) - before * 0.5).abs() < 1.5,
            "{} -> {}",
            before,
            width(&ed)
        );
        ed.do_undo();
        assert!((width(&ed) - before).abs() < 1e-6);
        // The size entry is in the selection menu.
        ed.sel = vec![ed.elements()[0].id().unwrap().to_owned()];
        let layout = ed.sel_layout();
        assert!(
            layout
                .more
                .iter()
                .any(|e| e.item == kritzel_core::selection_bar::MoreItem::Size)
        );
    }

    /// Draw the bar windowless and return its measured position.
    fn draw(ed: &mut Editor) -> Option<Rect> {
        let ctx = egui::Context::default();
        let mut out = None;
        for _ in 0..2 {
            ed.sel_bar = Some(Rect::from_min_size(pos2(40.0, 40.0), ed.sel_bar_size));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                    ..Default::default()
                },
                |ui| {
                    ed.selection_bar_ui(ui, &Theme::LIGHT);
                    out = ed.sel_bar;
                },
            );
            output.textures_delta.clear();
        }
        out
    }

    #[test]
    fn both_modes_draw_the_core_layout_and_measure_their_size() {
        let mut ed = super::super::test_util::editor_with(
            serde_json::json!([
                {"t": "s", "id": "a", "pen": "BALLPOINT", "c": -16777216, "w": 2, "p": [10, 10, 0.5, 90, 90, 0.5]},
                {"t": "i", "id": "b", "file": "x.png", "x": 0, "y": 0, "w": 10, "h": 10}
            ]),
            Tool::Hand,
        );
        let mut widths = vec![];
        for top in [true, false] {
            ed.selection_bar_top = top;
            ed.sel = vec!["a".into()];
            let ink = draw(&mut ed).expect("Leiste gezeichnet");
            assert_eq!(ink.size(), ed.sel_bar_size, "gemessene Grösse gemerkt");
            ed.sel = vec!["a".into(), "b".into()];
            let mixed = draw(&mut ed).unwrap();
            assert!(
                mixed.width() < ink.width(),
                "Strich + Bild: ohne Stärke, Farbe und Ausrichten schmaler"
            );
            widths.push(ink.width());
        }
        assert!(widths[1] < widths[0], "an der Auswahl kompakter als oben");
    }

    #[test]
    fn handwriting_alignment_is_labeled_and_clickable_in_both_bar_modes() {
        let label = crate::i18n::t("Handschrift ausrichten");
        for top in [true, false] {
            for width in [228.0, 800.0] {
                let mut ed = super::super::test_util::editor_with(
                    serde_json::json!([
                        {"t": "s", "id": "a", "pen": "BALLPOINT", "c": -16777216, "w": 2, "p": [30, 50, 0.5, 90, 55, 0.5]}
                    ]),
                    Tool::Lasso,
                );
                ed.sel = vec!["a".into()];
                ed.selection_bar_top = top;
                let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 600.0));
                ed.canvas_rect = Some(screen);
                let ctx = egui::Context::default();
                crate::theme::install_fonts(&ctx);
                let mut run = |events| {
                    ed.sel_bar = Some(Rect::from_min_size(pos2(8.0, 8.0), ed.sel_bar_size));
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            events,
                            ..Default::default()
                        },
                        |ui| ed.selection_bar_ui(ui, &Theme::LIGHT),
                    );
                    output.textures_delta.clear();
                    output
                };
                run(vec![]);
                let output = run(vec![]);
                let (text_rect, clip_rect) = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => {
                            Some((text.visual_bounding_rect(), shape.clip_rect))
                        }
                        _ => None,
                    })
                    .expect("the selection bar shows the handwriting alignment label");
                assert!(screen.contains_rect(text_rect) && clip_rect.contains_rect(text_rect));
                let pos = text_rect.center();
                let click = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                run(vec![egui::Event::PointerMoved(pos), click(true)]);
                run(vec![click(false)]);
                assert!(ed.alignment.is_some());
            }
        }
    }

    /// Format several text boxes together: one command, all boxes, one undo step.
    #[test]
    fn several_text_boxes_take_one_format_together() {
        use kritzel_core::text::command::{StyleFlag, TextCommand};
        use kritzel_core::text::history::ChangeKind;
        let mut ed = super::super::test_util::editor_with(
            serde_json::json!([
                {"t": "x", "id": "a", "text": "Eins", "x": 20, "y": 30, "size": 20, "c": -16777216},
                {"t": "x", "id": "b", "text": "Zwei", "x": 20, "y": 90, "size": 20, "c": -16777216}
            ]),
            Tool::Hand,
        );
        ed.sel = vec!["a".into(), "b".into()];
        assert!(
            draw(&mut ed).is_some(),
            "Leiste mit Textformaten gezeichnet"
        );
        let undo = ed.undo.len();
        ed.apply_text_commands(&[(TextCommand::Toggle(StyleFlag::Bold), ChangeKind::Other)]);
        for e in ed.elements() {
            let Element::Text(t) = e else { panic!() };
            let f = kritzel_core::text::TextFormat::read(t);
            assert!(f.runs.iter().all(|r| r.style.b), "{} fett", t.text);
        }
        assert_eq!(ed.undo.len(), undo + 1);
        // Dragging the size handle: many commands, one step.
        for size in [22.0, 24.0, 26.0] {
            ed.apply_text_commands(&[(TextCommand::Size(size), ChangeKind::Drag)]);
        }
        ed.apply_text_commands(&[]);
        assert_eq!(ed.undo.len(), undo + 2);
        assert!(
            ed.elements()
                .iter()
                .all(|e| matches!(e, Element::Text(t) if t.size == 26.0))
        );
    }

    /// Android actions under "Mehr" (more): cover puts tape over the selection, line style cycles.
    #[test]
    fn cover_and_line_style_from_the_more_menu() {
        let mut ed = super::super::test_util::editor_with(
            serde_json::json!([
                {"t": "s", "id": "a", "pen": "BALLPOINT", "c": -16777216, "w": 2, "p": [100, 100, 0.5, 200, 140, 0.5]}
            ]),
            Tool::Hand,
        );
        ed.sel = vec!["a".into()];
        ed.cover_sel();
        let page = ed.page_ref().id.clone();
        let covers = ed.file.study_data().unwrap().covers(&page);
        assert_eq!(covers.len(), 1, "Klebeband über der Auswahl");
        let b = covers[0].bounds();
        assert!(b.l <= 100.0 && b.r >= 200.0 && b.t <= 100.0 && b.b >= 140.0);
        assert_eq!(ed.sel_dash(), 0);
        for expected in [1, 2, 3, 0] {
            let next = (ed.sel_dash() + 1) % 4;
            ed.apply_touch_command(Command::Dash { kind: next });
            assert_eq!(ed.sel_dash(), expected);
        }
    }

    /// Diagram selected: its tools in the selection bar; there is no floating diagram bar any more.
    #[test]
    fn a_selected_diagram_uses_the_selection_bar() {
        let mut ed = super::super::test_util::editor_with(
            serde_json::json!([{"t": "g", "id": "g", "x": 50, "y": 50, "w": 200, "h": 150}]),
            Tool::Hand,
        );
        assert_eq!(
            ed.diagram_bar_offset(),
            ed.overlay_top,
            "no bar above the selection bar"
        );
        ed.sel = vec!["g".into()];
        let lay = ed.sel_layout();
        let items: Vec<Item> = lay.items().map(|e| e.item).collect();
        let more: Vec<MoreItem> = lay.more.iter().map(|e| e.item).collect();
        assert!(items.contains(&Item::DiagramAxes));
        assert!(more.contains(&MoreItem::DiagramValues));
        assert!(draw(&mut ed).is_some());
    }

    #[test]
    fn the_bar_hides_while_settings_block_input() {
        let mut ed = super::super::test_util::editor_with(
            serde_json::json!([{"t": "s", "id": "a", "pen": "BALLPOINT", "c": 0, "w": 2, "p": [0, 0, 0.5, 9, 9, 0.5]}]),
            Tool::Hand,
        );
        ed.sel = vec!["a".into()];
        ed.input_blocked = true;
        assert_eq!(draw(&mut ed), None);
    }

    /// Example notebook for trying out the selection bar: one group per selection kind.
    /// `cargo test -p kritzel-desktop --lib example_notebook_selection_bar -- --ignored`,
    /// stored under `claude/beispiele/auswahlleiste/`.
    #[test]
    #[ignore]
    fn example_notebook_selection_bar() {
        use kritzel_core::model::{DocMeta, Page};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/auswahlleiste");
        std::fs::create_dir_all(&dir).unwrap();
        let ink = -14540254;
        let label = |id: &str, text: &str, y: f64| serde_json::json!({"t": "x", "id": id, "text": text, "x": 40, "y": y, "size": 15, "c": -9079435});
        // Handwriting "Hallo" as simple arcs, below it shapes and a text box.
        let wave = |id: &str, x0: f64, y0: f64| {
            let p: Vec<f64> = (0..=24)
                .flat_map(|i| {
                    let t = i as f64 / 24.0;
                    [
                        x0 + t * 60.0,
                        y0 - (t * std::f64::consts::TAU).sin() * 12.0,
                        0.5,
                    ]
                })
                .collect();
            serde_json::json!({"t": "s", "id": id, "pen": "BALLPOINT", "c": ink, "w": 2, "p": p})
        };
        let elements = serde_json::json!([
            label("l1", "1. Handschrift auswählen: Stärke, Farbe | Handschrift ausrichten", 40.0),
            wave("s1", 40.0, 110.0),
            wave("s2", 110.0, 112.0),
            wave("s3", 180.0, 114.0),
            label("l2", "2. Rechteck auswählen: zusätzlich „Form füllen“", 170.0),
            {"t": "f", "id": "f1", "k": "RECT", "pen": "BALLPOINT", "c": -16776961, "w": 3, "p": [40, 200, 200, 280]},
            {"t": "f", "id": "f2", "k": "LINE", "pen": "BALLPOINT", "c": -65536, "w": 3, "p": [240, 200, 400, 280]},
            label("l3", "3. Rechteck + Linie: Füllen verschwindet (gilt nicht für alle)", 310.0),
            label("l4", "4. Textfeld auswählen: Text-Leiste wie beim Schreiben. Ecken: ganzes Feld grösser; Seiten, oben, unten: nur mehr Platz", 360.0),
            {"t": "x", "id": "x1", "text": "Ein Textfeld", "x": 40, "y": 400, "size": 22, "c": ink},
            label("l5", "5. Alles auswählen (Lasso): nur der gemeinsame Teil rechts", 470.0),
            label(
                "l6",
                "6. Einstellung „Lasso wählt aus“: Ganz, Zur Hälfte oder Berührt, dann die Wellen oben halb umfahren",
                520.0,
            ),
        ]);
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-auswahlleiste",
            "title": "Beispiel: Auswahlleiste",
            "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 842, "tpl": "BLANK"}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        file.pages.insert(
            "p1".into(),
            Page {
                elements: serde_json::from_value(elements).unwrap(),
                ..Default::default()
            },
        );
        let path = dir.join("Beispiel Auswahlleiste.kritzel");
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        assert!(
            back.pages["p1"]
                .elements
                .iter()
                .all(|e| !matches!(e, Element::Unknown(_)))
        );
    }

    /// Clip selected: the "Hintergrund" (background) button is in the bar (top and at the selection); an
    /// ordinary image shows it grayed out.
    #[test]
    fn a_selected_clip_offers_its_background_in_the_bar() {
        let bytes = std::sync::Arc::new(
            include_bytes!("../../kritzel-core/tests/fixtures/media.pdf").to_vec(),
        );
        let clip =
            kritzel_core::pdf::clip_page_choice(bytes, 0, [0.06, 0.35, 0.4, 0.54], true).unwrap();
        let mut ed = super::super::test_util::editor_with(
            serde_json::json!([{"t": "i", "id": "foto", "file": "x.png", "x": 0, "y": 0, "w": 10, "h": 10}]),
            Tool::Hand,
        );
        ed.paste_clipboard(&clip, None).unwrap();
        let entry = |ed: &Editor| {
            ed.sel_layout()
                .items()
                .find(|e| e.item == Item::ClipBackground)
        };
        assert_eq!(entry(&ed).map(|e| e.enabled), Some(true));
        for top in [true, false] {
            ed.selection_bar_top = top;
            assert!(draw(&mut ed).is_some());
        }
        ed.sel = vec!["foto".into()];
        assert_eq!(entry(&ed).map(|e| e.enabled), Some(true));
        assert!(draw(&mut ed).is_some());
    }
}
