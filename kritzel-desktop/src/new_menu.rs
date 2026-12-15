//! The one menu for everything that can be created, opened or imported. Library, tab bar, subject menu and section
//! navigation all show it, so the same thing has the same name and place everywhere.
use crate::i18n::{t, trs, tx};
use crate::icons::Icons;
use crate::library::OtherImport;
use crate::theme::{AppMenu, Theme, W, font};
use eframe::egui::{self, Color32, CornerRadius, Rect, Response, Sense, Ui, pos2, vec2};

const TOUCH: bool = cfg!(target_os = "android");

/// What the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    /// Endless notebook or pages, as set in the settings.
    Default,
    Endless,
    /// Paper pages: the dialog with template, paper color and format.
    Template,
    Markdown,
    Quick,
    OpenPdf,
    OpenMarkdown,
    Import(OtherImport),
    Folder,
}

/// Where the menu stands and what it offers there.
#[derive(Clone, Copy)]
pub struct NewMenu<'a> {
    /// The plain `+` creates an endless notebook (marked in the menu).
    pub endless: bool,
    /// Level the new things go to; empty at the top level.
    pub folder: &'a str,
    /// Label of the entry for a new folder or group, `None` where there can be none.
    pub new_folder: Option<&'static str>,
    /// A line under each kind that says what it is for.
    pub hints: bool,
    /// "Schnelle Notiz" (the library has its own button for it).
    pub quick: bool,
}

/// Small heading of a menu section.
pub fn caption(ui: &mut Ui, th: &Theme, text: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new(text)
                .color(th.muted)
                .font(font(12.0, W::Semi)),
        );
    });
}

/// Extras of a menu row.
#[derive(Default)]
pub struct Extra<'a> {
    pub hint: Option<&'a str>,
    /// Small label at the right edge.
    pub badge: Option<&'a str>,
    /// Arrow of a row that unfolds more rows.
    pub unfolded: Option<bool>,
    /// The current one of several.
    pub on: bool,
    pub indent: f32,
    /// Removes something: in the color of errors.
    pub danger: bool,
}

/// Menu row with an icon and an already translated label.
pub fn row(
    ui: &mut Ui,
    th: &Theme,
    icons: &mut Icons,
    icon: &'static str,
    label: &str,
    extra: Extra,
) -> Response {
    let height = match (extra.hint.is_some(), TOUCH) {
        (true, true) => 58.0,
        (true, false) => 46.0,
        (false, true) => 48.0,
        (false, false) => 34.0,
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), extra.on, label)
    });
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let lit = response.hovered() || response.has_focus() || response.is_pointer_button_down_on();
    if lit && ui.is_enabled() {
        p.rect_filled(rect, CornerRadius::same(8), th.hover());
    }
    let (ink, quiet) = if extra.on {
        (th.acc, th.acc)
    } else if !ui.is_enabled() {
        (th.muted.gamma_multiply(0.6), th.muted.gamma_multiply(0.5))
    } else if extra.danger {
        (th.err, th.err)
    } else {
        (th.ink, th.muted)
    };
    let left = rect.left() + extra.indent;
    let cy = rect.center().y;
    icons.paint(&p, pos2(left + 22.0, cy), 20.0, icon, quiet);
    let mut right = rect.right() - 12.0;
    if let Some(open) = extra.unfolded {
        let icon = if open { "r_chev" } else { "r_chevr" };
        icons.paint(&p, pos2(right - 6.0, cy), 14.0, icon, th.muted);
        right -= 20.0;
    }
    if let Some(badge) = extra.badge {
        let text = p.layout_no_wrap(badge.to_owned(), font(11.0, W::Semi), th.acc);
        let pill = Rect::from_min_max(
            pos2(right - text.size().x - 14.0, cy - 10.0),
            pos2(right, cy + 10.0),
        );
        p.rect_filled(pill, CornerRadius::same(10), th.accc);
        let at = pill.center() - text.size() / 2.0;
        p.galley(at, text, th.acc);
        right = pill.left() - 8.0;
    }
    if extra.on && extra.badge.is_none() {
        p.circle_filled(pos2(right - 4.0, cy), 3.5, th.acc);
        right -= 14.0;
    }
    let x = left + 42.0;
    let line = |text: &str, size: f32, weight: W, color: Color32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.to_owned(), font(size, weight), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(20.0));
        p.layout_job(job)
    };
    let weight = if extra.on { W::Semi } else { W::Medium };
    let title = line(label, 14.0, weight, ink);
    match extra.hint {
        None => {
            p.galley(pos2(x, cy - title.size().y / 2.0), title, ink);
        }
        Some(hint) => {
            let hint = line(hint, 12.0, W::Regular, th.muted);
            let top = cy - (title.size().y + hint.size().y + 1.0) / 2.0;
            let below = top + title.size().y + 1.0;
            p.galley(pos2(x, top), title, ink);
            p.galley(pos2(x, below), hint, th.muted);
        }
    }
    response
}

/// Runs `add` with the paddings of a menu, scrolling where the window is too low for it.
pub fn scrolling<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let height = (ui.ctx().content_rect().height() - 96.0).max(160.0);
    ui.set_width(width.min(ui.ctx().content_rect().width() - 32.0));
    ui.set_max_height(height);
    ui.spacing_mut().item_spacing.y = 1.0;
    crate::wheel_scroll::vertical(
        ui,
        "new_menu",
        egui::ScrollArea::vertical().max_height(height),
        add,
    )
    .inner
}

impl NewMenu<'_> {
    pub const WIDTH: f32 = 336.0;

    /// The entries in an open menu. Closes the menu after a choice.
    pub fn show(self, ui: &mut Ui, th: &Theme, icons: &mut Icons) -> Option<New> {
        let mut chosen = None;
        let place = self.folder.rsplit('/').next().unwrap_or_default();
        let head = if place.is_empty() {
            t("Neu").to_owned()
        } else {
            trs(format!("Neu in {place}"))
        };
        caption(ui, th, &head);
        let standard = t("Standard");
        // (kind, icon, label, what it is for)
        let mut kinds = vec![
            (
                New::Endless,
                "r_endless",
                "Endlosheft",
                "Unbegrenzt, wächst beim Schreiben mit",
            ),
            // One entry for paper notebooks (user request 2026-12-11): its dialog chooses template, paper color,
            // spacing and format, preset to a lined page.
            (
                New::Template,
                "r_addpage",
                "Notizbuch mit Papierseiten",
                "Vorlage, Papierfarbe, Abstand und Seitenformat wählen",
            ),
        ];
        kinds.push((
            New::Markdown,
            "a_description",
            "Markdown-Notiz",
            "Nur tippen, gespeichert als Textdatei (.md)",
        ));
        if self.quick {
            kinds.push((
                New::Quick,
                "g_quick",
                "Schnelle Notiz",
                "Sofort losschreiben, später einsortieren",
            ));
        }
        for (new, icon, label, hint) in kinds {
            let default = new
                == if self.endless {
                    New::Endless
                } else {
                    New::Template
                };
            let response = row(
                ui,
                th,
                icons,
                icon,
                &tx(label),
                Extra {
                    hint: self.hints.then_some(&*tx(hint)),
                    badge: default.then_some(standard),
                    ..Default::default()
                },
            );
            let clicked = response.clicked();
            if !self.hints {
                response.on_hover_text(tx(hint));
            }
            if clicked {
                chosen = Some(new);
            }
        }
        caption(ui, th, t("Öffnen und importieren"));
        for (new, icon, label, hint) in [
            (
                New::OpenPdf,
                "r_pdf",
                "PDF öffnen",
                crate::library::PDF_HINT,
            ),
            (
                New::OpenMarkdown,
                "a_description",
                "Markdown öffnen",
                "Eine .md-Datei von irgendwo bearbeiten",
            ),
        ] {
            let response = row(ui, th, icons, icon, &tx(label), Extra::default());
            if response.on_hover_text(tx(hint)).clicked() {
                chosen = Some(new);
            }
        }
        // A side menu, so the menu keeps its size (user wish 2026-12-15: unfolded in place it grew by eleven rows).
        // It opens on a click or tap as well as on hover, so it works with a finger too.
        let label = tx(crate::library::OTHER_IMPORTS);
        let extra = Extra {
            unfolded: Some(false),
            ..Default::default()
        };
        let trigger = row(ui, th, icons, "r_content", &label, extra);
        egui::containers::menu::SubMenu::new().show(ui, &trigger, |ui| {
            ui.set_width(IMPORTS_WIDTH);
            ui.spacing_mut().item_spacing.y = 1.0;
            for kind in OtherImport::all() {
                // Formats on the list that cannot be read yet stay greyed out.
                let response = ui
                    .add_enabled_ui(kind.ready(), |ui| {
                        row(
                            ui,
                            th,
                            icons,
                            kind.icon(),
                            &tx(&kind.label()),
                            Extra::default(),
                        )
                    })
                    .inner;
                let response = if kind.ready() {
                    response.on_hover_text(t(kind.hint()))
                } else {
                    response.on_disabled_hover_text(t(kind.hint()))
                };
                if response.clicked() {
                    chosen = Some(New::Import(kind));
                }
            }
        });
        if let Some(label) = self.new_folder {
            ui.add_space(3.0);
            ui.separator();
            if row(ui, th, icons, "r_folder", &tx(label), Extra::default()).clicked() {
                chosen = Some(New::Folder);
            }
        }
        if chosen.is_some() {
            ui.close();
        }
        chosen
    }
}

/// Width of the side menu "Andere Dateitypen importieren".
const IMPORTS_WIDTH: f32 = 240.0;

/// How long the pointer rests on a `+` before its menu opens by itself, and how long it may stay away from a menu
/// opened this way.
const REST: f64 = 0.65;
const AWAY: f64 = 0.45;

#[derive(Clone, Copy, Default, PartialEq)]
struct Rest {
    since: Option<f64>,
    /// Opened by resting: closes again when the pointer leaves.
    by_rest: bool,
    away: Option<f64>,
    /// Clicked or closed: nothing opens until the pointer has left the button.
    done: bool,
}

/// Menu of a `+` whose plain click creates the default: opens with a right click (two-finger tap on a touchpad), a
/// long press, or when the pointer rests on the button.
pub fn plus_menu(
    button: &Response,
    th: &Theme,
    icons: &mut Icons,
    menu: NewMenu<'_>,
) -> Option<New> {
    let ctx = &button.ctx;
    let id = egui::Popup::default_response_id(button);
    let (now, pointer, down) = ctx.input(|i| (i.time, i.pointer.hover_pos(), i.pointer.any_down()));
    let old: Rest = ctx.data(|d| d.get_temp(button.id)).unwrap_or_default();
    let before = egui::Popup::is_id_open(ctx, id);
    // Nothing to do while the pointer is elsewhere and the menu is closed (every frame while writing).
    let asked =
        button.hovered() || button.clicked() || button.secondary_clicked() || button.long_touched();
    if !asked && !before && old == Rest::default() {
        return None;
    }
    let mut rest = old;
    let mut open = before;
    let wake = |left: f64| {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.01)));
    };
    if button.secondary_clicked() || button.long_touched() {
        open = true;
        rest = Rest {
            done: true,
            ..Default::default()
        };
    } else if button.clicked() {
        open = false;
        rest = Rest {
            done: true,
            ..Default::default()
        };
    } else if !button.hovered() {
        rest.since = None;
        rest.done = false;
    } else if !open && !down && !rest.done {
        let since = *rest.since.get_or_insert(now);
        if now - since >= REST {
            open = true;
            rest = Rest {
                by_rest: true,
                done: true,
                ..Default::default()
            };
        } else {
            wake(REST - (now - since));
        }
    }
    let mut chosen = None;
    let shown = egui::Popup::menu(button)
        .open_memory((open != before).then_some(egui::SetOpenCommand::Bool(open)))
        .app_menu()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            scrolling(ui, NewMenu::WIDTH, |ui| chosen = menu.show(ui, th, icons));
        });
    if let Some(shown) = shown
        && rest.by_rest
    {
        let near = |rect: Rect| pointer.is_some_and(|p| rect.expand(14.0).contains(p));
        if near(shown.response.rect) || near(button.rect) || down {
            rest.away = None;
        } else {
            let since = *rest.away.get_or_insert(now);
            if now - since >= AWAY {
                egui::Popup::close_id(ctx, id);
                rest = Rest::default();
            } else {
                wake(AWAY - (now - since));
            }
        }
    }
    if rest != old {
        ctx.data_mut(|d| d.insert_temp(button.id, rest));
    }
    chosen
}

/// A `+` as a small button of its own that only opens the menu.
pub fn plus_button(
    ui: &mut Ui,
    size: egui::Vec2,
    th: &Theme,
    icons: &mut Icons,
    menu: NewMenu<'_>,
) -> Option<New> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let label = t("Neu");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let fill = if response.hovered() {
        th.accc
    } else {
        th.hover()
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    icons.paint(ui.painter(), rect.center(), 16.0, "r_plus", th.ink);
    let mut chosen = None;
    let id = egui::Popup::default_response_id(&response);
    if response.clicked() || egui::Popup::is_id_open(&response.ctx, id) {
        egui::Popup::menu(&response)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                scrolling(ui, NewMenu::WIDTH, |ui| chosen = menu.show(ui, th, icons));
            });
    }
    chosen
}
