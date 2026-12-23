//! Shared settings page: explicit vertical content, adaptive navigation and Android groups.
use super::*;
use crate::icons::Icons;
use kritzel_core::endless::CanvasMode;
use kritzel_core::settings::{PenBinding, Settings};

#[path = "settings_search.rs"]
mod search;

/// Settings sections with icons.
const SECTIONS: [(&str, &str); 7] = [
    ("Allgemein", "r_gear"),
    ("Stift, Tasten und Gesten", "r_pen2"),
    ("Schreiben und Radieren", "r_hold"),
    ("Seiten und Hefte", "r_addpage"),
    ("Farben", "r_palette"),
    ("Ablage und Sicherung", "r_folder"),
    ("Hilfe", "r_task"),
];

#[derive(Default)]
struct PageState {
    section: usize,
    learn: bool,
    palette: PaletteUi,
}

/// State of the "Farben" (colors) page between two frames: color picker, edited custom palette, name in the field.
#[derive(Clone, Default)]
pub(crate) struct PaletteUi {
    picker: crate::color_picker::ColorPicker,
    /// Number of the custom palette edited below.
    slot: usize,
    /// The pens' custom palette last seen (`None` before the first frame). Only when that choice changes does the
    /// editor below follow it; otherwise the chip the user tapped stays.
    followed: Option<Option<usize>>,
    /// Name while typing (palette, text); applied with Enter or when leaving the field.
    name: Option<(usize, String)>,
    /// Tapped color (palette, color): "Ändern" (change) and the trash act on it.
    selected: Option<(usize, u32)>,
    /// Delete was pressed once, a second press deletes.
    confirm_delete: Option<usize>,
    /// Color currently being dragged (reorder or drop a new one at a position).
    drag: Option<ColorDrag>,
    /// Tests: positions of the palette's color dots, of the draggable dot under "Farbe mischen" (mix color) and of the
    /// "Ändern" (change) and trash buttons in the last frame.
    #[cfg(test)]
    swatches: (Vec<Rect>, Option<Rect>, Option<(Rect, Rect)>),
}

/// What hangs on the pointer while dragging in the palette.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ColorDrag {
    /// Color `index` of custom palette `slot` (reorder).
    Palette { slot: usize, index: usize },
    /// New color from "Farbe mischen" (mix color).
    New(u32),
}

struct Info {
    backend: String,
    last_signal: String,
    /// Gap between the last two presses of the same pen button (signal, ms).
    press_gap: Option<(String, u64)>,
    root: String,
    error: Option<String>,
    crash_log: Option<String>,
    browser: bool,
    view: Option<editor::CanvasOptions>,
    /// Connected cloud provider (OneDrive, Nextcloud), `None` without one.
    cloud: Option<&'static str>,
    /// Git: `Some(None)` on the desktop without a repository, `Some(Some(root))` with one; `None` where Git is not
    /// offered (Android, browser).
    git: Option<Option<String>>,
}
#[derive(Default)]
struct PageResult {
    quick_setup: bool,
    close: bool,
    pick_root: bool,
    export: bool,
    note_canvas_mode: Option<Option<CanvasMode>>,
    convert_canvas: Option<CanvasMode>,
    open_locations: bool,
    /// Open the handwritten axis digits recorder in the active editor.
    open_digit_recording: bool,
    /// "Importieren …" (import) on the "Farben" page: file picker for a GIMP palette.
    import_palette: bool,
    /// "Exportieren …" (export): file name and content of the GIMP palette.
    export_palette: Option<(String, String)>,
    /// Pen looks: choose a file and append pens to the current favorites set.
    import_looks: bool,
    /// Pen looks: save the current favorites set (file name, content).
    export_looks: Option<(String, String)>,
    /// "Cloud-Abgleich": open the cloud window (sign-in, sync, conflicts).
    open_cloud: bool,
    /// Git: sync now, or open the clone dialog.
    git_sync: bool,
    git_clone: bool,
    /// All settings: choose a file to take over, or save them (file name, content).
    import_settings: bool,
    export_settings: Option<(String, String)>,
    /// Message for the page (for example if the set is unreadable).
    error: Option<String>,
    #[cfg(test)]
    groups: Vec<Rect>,
}

fn palette_color(argb: u32) -> Color32 {
    let [a, r, g, b] = argb.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

impl App {
    /// Take over the prediction time from the setting (`KRITZEL_PREDICT_MS` takes precedence).
    pub(super) fn apply_prediction(&self) {
        if !PREDICT_FROM_ENV.load(std::sync::atomic::Ordering::Relaxed) {
            crate::editor::PREDICT_MS.store(
                self.cfg
                    .settings
                    .prediction_ms(cfg!(target_arch = "wasm32")),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    }

    /// A dialog opened from the settings page lies over it (cloud, subjects, Git clone); Escape closes that first.
    fn dialog_over_settings(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.onedrive.open || self.locations_ui.open {
            return true;
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if self.git_clone.is_some() {
            return true;
        }
        false
    }

    pub(super) fn settings(&mut self, ctx: &egui::Context, th: &Theme) {
        if !self.dialog_over_settings()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.settings_open = false;
            self.learn_pen = false;
            search::clear(ctx);
            return;
        }
        let before = self.cfg.settings.clone();
        let (tablets, pens) = self.pen.devices();
        let info = Info {
            backend: format!(
                "{} · {tablets} Tablet(s), {pens} Stift(e)",
                self.pen.backend()
            ),
            last_signal: self
                .last_pen_signal
                .clone()
                .unwrap_or_else(|| "noch keines".into()),
            press_gap: self.pen_press_gap.clone(),
            root: self.lib.data_dir().map_or_else(
                || "Keine erreichbare Ablage gewählt.".into(),
                |p| p.display().to_string(),
            ),
            error: self.pen.tablet_error.clone(),
            crash_log: if cfg!(target_arch = "wasm32") {
                None
            } else {
                config_path().map(|p| p.with_file_name("crash.log").display().to_string())
            },
            browser: cfg!(target_arch = "wasm32"),
            view: self.editor.as_ref().map(Editor::canvas_options),
            cloud: self.lib.cloud_provider(),
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            git: Some(self.git_root().map(|root| root.display().to_string())),
            #[cfg(any(target_arch = "wasm32", target_os = "android"))]
            git: None,
        };
        let mut state = PageState {
            section: self.settings_section,
            learn: self.learn_pen,
            palette: std::mem::take(&mut self.settings_palette),
        };
        let mut actions = PageResult::default();
        let custom_frame = crate::title_bar::shown(ctx, &self.cfg.settings);
        let full_rect = ctx.content_rect();
        egui::Window::new(crate::i18n::t("Einstellungen"))
            .id(egui::Id::unique("settings_page"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .resizable(false)
            .movable(false)
            .fixed_rect(full_rect)
            .frame(egui::Frame::NONE.fill(th.bg))
            .show(ctx, |ui| {
                // Full-bleed unclipped title bar at the very top when Kritzel draws its own window frame, so the
                // drag area and window buttons sit flush at the window edges (mouse, touch, and stylus).
                ui.spacing_mut().item_spacing.y = 0.0;
                let full = full_rect.size();
                let back = custom_frame && settings_title_bar(ui, full.x, th, &mut self.icons);
                let pad_y = if custom_frame { 14 } else { 18 };
                let body_h = if custom_frame {
                    (full.y - crate::notebook_tabs::HEAD_HEIGHT - 2.0 * pad_y as f32).max(0.0)
                } else {
                    (full.y - 36.0).max(0.0)
                };
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(24, pad_y))
                    .show(ui, |ui| {
                        ui.set_min_size(vec2((full.x - 48.0).max(0.0), body_h));
                        actions = render_page(
                            ui,
                            &mut self.cfg.settings,
                            &mut state,
                            &info,
                            th,
                            &mut self.icons,
                            !custom_frame,
                        );
                        actions.close |= back;
                    });
            });
        self.settings_section = state.section;
        self.learn_pen = state.learn;
        self.settings_palette = state.palette;
        if actions.import_palette && self.palette_import.is_none() {
            self.palette_import = Some(crate::host::pick_file(
                ctx,
                "Palette importieren",
                ("GIMP-Palette (Xournal++, GIMP, Inkscape)", &["gpl"]),
                None,
            ));
        }
        if let Some((name, text)) = actions.export_palette {
            self.export_palette(ctx, name, text);
        }
        if actions.import_looks && self.look_import.is_none() {
            self.look_import = Some(crate::host::pick_file(
                ctx,
                "Stiftlooks importieren",
                ("Stiftlooks", &["kritzel-pens", "json"]),
                None,
            ));
        }
        if let Some((name, text)) = actions.export_looks {
            self.export_looks(ctx, name, text);
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        {
            if actions.git_sync {
                self.git_due = true;
                self.toast("Git-Abgleich läuft …");
            }
            if actions.git_clone {
                // Over the settings page, which stays open behind it (user feedback 2026-12-13).
                self.open_git_clone();
            }
        }
        if actions.open_cloud {
            // The cloud dialog opens over the settings page, which stays open behind it: closing the page jumped back
            // into the notebook (user feedback 2026-12-13).
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.onedrive.open = true;
            }
        }
        if actions.import_settings && self.settings_import.is_none() {
            self.settings_import = Some(crate::host::pick_file(
                ctx,
                "Einstellungen importieren",
                ("Kritzel-Einstellungen", &["kritzel-settings", "json"]),
                None,
            ));
        }
        if let Some((name, text)) = actions.export_settings {
            self.export_settings(ctx, name, text);
        }
        if let Some(error) = actions.error.take() {
            self.toast(error);
        }
        if actions.close {
            self.settings_open = false;
            self.learn_pen = false;
            search::clear(ctx);
        }
        if actions.quick_setup {
            self.setup = Some(crate::setup::Setup::new(&self.cfg.settings));
        }
        if actions.pick_root {
            self.pick_root(ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if actions.open_locations {
            self.locations_ui.open = true;
        }
        if actions.open_digit_recording {
            if let Some(editor) = &mut self.editor {
                editor.begin_digit_recording();
                self.settings_open = false;
            } else {
                self.toast("Öffne zuerst ein Heft, um eigene Zeichen aufzunehmen.");
            }
        }
        if let Some(editor) = &mut self.editor {
            if let Some(mode) = actions.note_canvas_mode {
                editor.set_active_canvas_override(mode);
            }
            if let Some(mode) = actions.convert_canvas {
                match editor.convert_active_to_endless(mode) {
                    Ok(()) => self.settings_open = false,
                    Err(error) => self.toast(error),
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        if actions.export {
            crate::web::export_notebook();
        }
        if self.cfg.settings != before {
            if self.cfg.settings.language != before.language {
                crate::i18n::set(crate::i18n::from_setting(&self.cfg.settings.language));
            }
            self.apply_prediction();
            if let Some(ed) = &mut self.editor {
                ed.apply_settings_options(&before, &self.cfg.settings);
            }
            self.show_stats = self.cfg.settings.show_perf;
            if let Err(error) = self.cfg.save() {
                self.toast(error);
            }
        }
    }
}

fn settings_title_bar(ui: &mut egui::Ui, width: f32, th: &Theme, icons: &mut Icons) -> bool {
    crate::title_bar::begin_frame();
    let (bar, _) = ui.allocate_exact_size(
        vec2(width, crate::notebook_tabs::HEAD_HEIGHT),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(bar, 0.0, th.head);
    ui.painter()
        .hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, th.line));
    let caption_left = crate::title_bar::caption_buttons(ui, bar, th);
    let title_area = Rect::from_min_max(
        pos2(bar.left() + 8.0, bar.top()),
        pos2(caption_left, bar.bottom()),
    );
    let mut title = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(title_area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    title.spacing_mut().item_spacing.x = 4.0;
    let back = crate::widgets::icon_button(&mut title, th, icons, "r_chevl", false, "Zurück (Esc)");
    let label = title.add(
        egui::Label::new(
            egui::RichText::new(crate::i18n::t("Einstellungen")).font(font(16.0, W::Semi)),
        )
        .truncate(),
    );
    let drag = Rect::from_min_max(
        pos2(label.rect.right() + 8.0, bar.top()),
        pos2(caption_left, bar.bottom()),
    );
    if drag.width() > 0.0 {
        crate::title_bar::drag_area(ui, drag);
        crate::title_bar::add_caption_rect(drag);
    }
    back.clicked()
}

fn render_page(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    state: &mut PageState,
    info: &Info,
    th: &Theme,
    icons: &mut Icons,
    show_page_header: bool,
) -> PageResult {
    let mut result = PageResult::default();
    let mut search = search::take(ui.ctx());
    // The caller may be horizontal: the page and every card set their direction themselves.
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing = vec2(10., 10.);
        ui.spacing_mut().interact_size.y = 32.;
        if show_page_header {
            ui.horizontal(|ui| {
                let (rect, back) = ui.allocate_exact_size(vec2(40., 40.), egui::Sense::click());
                if back.hovered() {
                    ui.painter().rect_filled(rect, 10., th.hover());
                }
                icons.paint(ui.painter(), rect.center(), 22., "r_chevl", th.ink);
                if back.on_hover_text(crate::i18n::t("Zurück (Esc)")).clicked() {
                    result.close = true;
                }
                ui.label(
                    egui::RichText::new(crate::i18n::t("Einstellungen")).font(font(22., W::Semi)),
                );
            });
            ui.add_space(6.);
        }
        // Wide: the search sits at the top of the category column, which stays while searching (nothing jumps);
        // narrow: under the title, above the category chips (user wish 2026-12-12: the field hung on its own).
        let wide = ui.available_width() >= 860.;
        if !wide {
            search.field(ui, th, icons);
        }
        if !wide && !search.active() {
            egui::ScrollArea::horizontal()
                .id_salt("settings_categories")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, (label, _)) in SECTIONS.iter().enumerate() {
                            if chip(ui, th, label, state.section == i).clicked() {
                                state.section = i;
                            }
                        }
                    });
                });
        }
        let available = ui.available_size();
        ui.horizontal_top(|ui| {
            if wide {
                let nav_w = if th.is_expressive() { 252. } else { 236. };
                ui.allocate_ui_with_layout(
                    vec2(nav_w, available.y),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let mut render_nav = |ui: &mut egui::Ui| {
                            search.field(ui, th, icons);
                            ui.add_space(8.);
                            ui.spacing_mut().item_spacing.y =
                                if th.is_expressive() { 4. } else { 2. };
                            let searching = search.active();
                            for (i, (label, icon)) in SECTIONS.iter().enumerate() {
                                let on = !searching && state.section == i;
                                if nav_item(ui, th, icons, i, label, icon, on).clicked() {
                                    state.section = i;
                                    search.clear_query();
                                }
                            }
                        };
                        if th.is_expressive() {
                            egui::Frame::new()
                                .fill(th.surface)
                                .stroke(Stroke::new(1., th.line))
                                .corner_radius(16.)
                                .inner_margin(egui::Margin::same(10))
                                .shadow(egui::Shadow {
                                    offset: [0, 2],
                                    blur: 12,
                                    spread: 0,
                                    color: Color32::from_black_alpha(if th.dark { 34 } else { 14 }),
                                })
                                .show(ui, |ui| {
                                    ui.set_width(nav_w - 22.);
                                    render_nav(ui);
                                });
                        } else {
                            render_nav(ui);
                        }
                    },
                );
                ui.add_space(if th.is_expressive() { 16. } else { 12. });
            }
            // Desktop: content at most 780 wide; tablet like the legacy Android app across the whole remaining width.
            let max_width = if cfg!(target_os = "android") {
                f32::MAX
            } else {
                780.
            };
            let width = ui.available_width().clamp(160., max_width);
            let searching = search.active();
            ui.allocate_ui_with_layout(
                vec2(width, available.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    crate::wheel_scroll::vertical(
                        ui,
                        "settings_content",
                        egui::ScrollArea::vertical()
                            .id_salt(("settings_content", state.section, searching))
                            .max_height(available.y)
                            .auto_shrink([false, false]),
                        |ui| {
                            ui.set_width((width - 14.).max(140.));
                            if searching {
                                search.results(ui, settings, state, info, th, icons);
                                return;
                            }
                            ui.label(
                                egui::RichText::new(crate::i18n::t(
                                    SECTIONS[state.section.min(SECTIONS.len() - 1)].0,
                                ))
                                .font(font(18., W::Semi)),
                            );
                            ui.add_space(2.);
                            render_section(ui, settings, state, info, th, icons, &mut result);
                            ui.add_space(24.);
                        },
                    );
                },
            );
        });
    });
    search.remember(ui.ctx());
    result
}

fn nav_item(
    ui: &mut egui::Ui,
    th: &Theme,
    icons: &mut Icons,
    index: usize,
    label: &str,
    icon: &'static str,
    active: bool,
) -> egui::Response {
    // Tablet like the legacy Android app: 48 dp rows without an icon.
    let android = cfg!(target_os = "android");
    let expressive = th.is_expressive();
    let row_w = if expressive {
        ui.available_width().max(180.)
    } else {
        228.
    };
    let row_h = if android {
        48.
    } else if expressive {
        42.
    } else {
        40.
    };
    let (rect, response) = ui.allocate_exact_size(vec2(row_w, row_h), egui::Sense::click());
    let radius = if expressive { 11. } else { 10. };
    if active {
        ui.painter().rect_filled(rect, radius, th.accc);
        if expressive {
            let bar = Rect::from_min_size(
                pos2(rect.left() + 2., rect.center().y - 10.),
                vec2(3.5, 20.),
            );
            ui.painter().rect_filled(bar, 2., th.acc);
        }
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, th.hover());
    }
    let text_color = if active { th.acc } else { th.ink };
    if !android {
        if expressive {
            let accent = th.section_accent(index);
            let badge =
                Rect::from_center_size(pos2(rect.left() + 24., rect.center().y), vec2(28., 28.));
            let badge_fill = if active {
                accent.gamma_multiply(if th.dark { 0.24 } else { 0.16 })
            } else {
                accent.gamma_multiply(if th.dark { 0.16 } else { 0.12 })
            };
            ui.painter().rect_filled(badge, 8., badge_fill);
            icons.paint(ui.painter(), badge.center(), 17., icon, accent);
        } else {
            icons.paint(
                ui.painter(),
                pos2(rect.left() + 22., rect.center().y),
                19.,
                icon,
                text_color,
            );
        }
    }
    ui.painter().text(
        pos2(
            rect.left()
                + if android {
                    16.
                } else if expressive {
                    46.
                } else {
                    42.
                },
            rect.center().y,
        ),
        Align2::LEFT_CENTER,
        crate::i18n::tx(label),
        font(
            if android { 16. } else { 14. },
            if active { W::Semi } else { W::Medium },
        ),
        text_color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn chip(ui: &mut egui::Ui, th: &Theme, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(13., W::Medium), th.ink);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 28., 34.), egui::Sense::click());
    let fill = if active {
        th.accc
    } else if response.hovered() {
        th.hover()
    } else if th.is_expressive() {
        th.surface
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 17., fill);
    if th.is_expressive() && !active {
        ui.painter()
            .rect_stroke(rect, 17., Stroke::new(1., th.line), StrokeKind::Inside);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tx(label),
        font(13., if active { W::Semi } else { W::Medium }),
        if active { th.acc } else { th.ink },
    );
    response
}

/// Toggle like a light switch.
pub(crate) fn toggle(
    ui: &mut egui::Ui,
    th: &Theme,
    value: &mut bool,
    name: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(46., 28.), egui::Sense::click());
    let keyboard = response.has_focus()
        && ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        });
    if response.clicked() || keyboard {
        *value = !*value;
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *value, name)
    });
    paint_toggle(ui, th, rect.center(), response.id, *value);
    response
}

/// The switch pill of [`toggle`], centered on `center`; `id` keeps its slide animation.
pub(crate) fn paint_toggle(ui: &egui::Ui, th: &Theme, center: egui::Pos2, id: egui::Id, on: bool) {
    let pill = Rect::from_center_size(center, vec2(42., 24.));
    let t = ui.ctx().animate_bool_with_time(id, on, 0.12);
    ui.painter()
        .rect_filled(pill, 12., if on { th.acc } else { th.line2 });
    ui.painter().circle_filled(
        pos2(pill.left() + 12. + t * 18., pill.center().y),
        8.,
        if on { th.onacc } else { th.surface },
    );
}

fn segment_widths<T>(ui: &egui::Ui, th: &Theme, options: &[(T, &str)]) -> Vec<f32> {
    options
        .iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap(crate::i18n::tx(label), font(13., W::Medium), th.ink)
                .size()
                .x
                + 24.
        })
        .collect()
}

/// Width of a [`segmented`] control with these options.
fn segmented_width<T>(ui: &egui::Ui, th: &Theme, options: &[(T, &str)]) -> f32 {
    segment_widths(ui, th, options).iter().sum::<f32>() + 2. * (options.len() as f32 + 1.)
}

/// Segments side by side, one is selected.
pub(crate) fn segmented<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    th: &Theme,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let widths = segment_widths(ui, th, options);
    let total = widths.iter().sum::<f32>() + 2. * (options.len() as f32 + 1.);
    let height = ui.spacing().interact_size.y.max(32.);
    let (outer, base) = ui.allocate_exact_size(vec2(total, height), egui::Sense::hover());
    ui.painter().rect_filled(outer, 9., th.hover());
    let mut x = outer.left() + 2.;
    let mut changed = false;
    // Derived from this control's own id: two controls with the same labels in one card stay apart.
    for (index, ((option, label), w)) in options.iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, outer.top() + 2.), vec2(w, outer.height() - 4.));
        let response = ui.interact(r, base.id.with(("seg", index)), egui::Sense::click());
        let on = value == option;
        if on {
            ui.painter().rect(
                r,
                7.,
                th.surface,
                Stroke::new(1., th.line2),
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(r, 7., th.hover());
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            crate::i18n::tx(label),
            font(13., if on { W::Semi } else { W::Medium }),
            if on || response.hovered() {
                th.ink
            } else {
                th.muted
            },
        );
        if response.clicked() && !on {
            *value = option.clone();
            changed = true;
        }
        x += w + 2.;
    }
    changed
}

/// True inside a Flatpak sandbox (`/.flatpak-info` exists, Flatpak also sets `FLATPAK_ID`). Looked up once, because the
/// settings page calls this in every frame.
fn run_in_flatpak() -> bool {
    static FLATPAK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FLATPAK.get_or_init(|| {
        cfg!(target_os = "linux")
            && (std::env::var_os("FLATPAK_ID").is_some()
                || std::path::Path::new("/.flatpak-info").exists())
    })
}

/// Where a card row puts its control.
#[derive(Clone, Copy)]
enum Place {
    /// Right of the text in a wide card, below it in a narrow one.
    Auto,
    /// A small control of this width: always on the right.
    Right(f32),
    /// A control of this width: on the right as long as the text keeps enough room, otherwise below it.
    Fit(f32),
}

/// Card with a heading. A thin line separates the rows inside.
pub(crate) struct Card<'a> {
    ui: &'a mut egui::Ui,
    th: &'a Theme,
    rows: usize,
}

impl Card<'_> {
    fn divider(&mut self) {
        if self.rows > 0 {
            let w = self.ui.available_width();
            let (r, _) = self
                .ui
                .allocate_exact_size(vec2(w, 1.), egui::Sense::hover());
            self.ui.painter().rect_filled(r, 0., self.th.line);
        }
        self.rows += 1;
    }

    /// Title and explanation on the left, control on the right. Below them in a narrow window.
    pub(crate) fn row(
        &mut self,
        title: &str,
        help: Option<&str>,
        control: impl FnOnce(&mut egui::Ui),
    ) {
        self.row_sized(title, help, Place::Auto, control);
    }

    /// Like `row`, with the control placed as `place` says.
    fn row_sized(
        &mut self,
        title: &str,
        help: Option<&str>,
        place: Place,
        control: impl FnOnce(&mut egui::Ui),
    ) {
        if search::row(self.ui, title, help) {
            return;
        }
        self.divider();
        let th = self.th;
        let ui = &mut *self.ui;
        let width = ui.available_width();
        let wide = width >= 560.;
        let text_w = (width - 340.).max(width * 0.5).max(200.);
        let (beside, text_w) = match place {
            Place::Right(w) => (true, (width - w - 16.).max(80.)),
            Place::Auto if wide => (true, text_w),
            // A wider control takes room from the text; below the text once that would get too narrow (a long
            // explanation was drawn over by the control before).
            Place::Fit(w) if wide && width - w - 16. >= 180. => (true, text_w.min(width - w - 16.)),
            _ => (false, width),
        };
        let title_g =
            ui.painter()
                .layout(crate::i18n::tx(title), font(14., W::Medium), th.ink, text_w);
        let help_g = help.map(|h| {
            ui.painter()
                .layout(crate::i18n::tx(h), font(12.5, W::Regular), th.muted, text_w)
        });
        let text_h = title_g.size().y + help_g.as_ref().map_or(0., |g| 3. + g.size().y);
        let pad = 10.;
        if beside {
            let h = text_h.max(34.) + 2. * pad;
            let (rect, _) = ui.allocate_exact_size(vec2(width, h), egui::Sense::hover());
            let top = rect.center().y - text_h / 2.;
            let title_h = title_g.size().y;
            ui.painter().galley(pos2(rect.left(), top), title_g, th.ink);
            if let Some(g) = help_g {
                ui.painter()
                    .galley(pos2(rect.left(), top + title_h + 3.), g, th.muted);
            }
            let area = Rect::from_min_max(pos2(rect.left() + text_w + 16., rect.top()), rect.max);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            control(&mut child);
        } else {
            let (rect, _) =
                ui.allocate_exact_size(vec2(width, text_h + pad + 6.), egui::Sense::hover());
            let title_h = title_g.size().y;
            ui.painter()
                .galley(pos2(rect.left(), rect.top() + pad), title_g, th.ink);
            if let Some(g) = help_g {
                ui.painter().galley(
                    pos2(rect.left(), rect.top() + pad + title_h + 3.),
                    g,
                    th.muted,
                );
            }
            ui.horizontal_wrapped(control);
            ui.add_space(pad);
        }
    }

    pub(crate) fn switch(&mut self, value: &mut bool, title: &str, help: Option<&str>) {
        let th = self.th;
        self.row_sized(title, help, Place::Right(46.), |ui| {
            toggle(ui, th, value, title);
        });
    }

    /// A switch on the left and the setting that only matters while it is on on the right (title, control, short
    /// explanation; user wish 2026-12-11). The right column appears only while the switch is on; the left column keeps
    /// its width, so nothing moves when switching. Below each other in a narrow window.
    pub(crate) fn switch_beside(
        &mut self,
        value: &mut bool,
        title: &str,
        help: Option<&str>,
        side_title: &str,
        side_help: Option<&str>,
        side: impl FnOnce(&mut egui::Ui),
    ) {
        if search::row(self.ui, title, help) {
            search::row(self.ui, side_title, side_help);
            return;
        }
        let width = self.ui.available_width();
        if width < 560. {
            self.switch(value, title, help);
            if *value {
                self.row(side_title, side_help, side);
            }
            return;
        }
        self.divider();
        let th = self.th;
        let ui = &mut *self.ui;
        let on = *value;
        let gap = 32.;
        let col_w = (width - gap) / 2.;
        let text_w = col_w - 46. - 16.;
        let layout = |ui: &egui::Ui, text: &str, size: f32, weight: W, color: Color32, w: f32| {
            ui.painter()
                .layout(crate::i18n::tx(text), font(size, weight), color, w)
        };
        let title_g = layout(ui, title, 14., W::Medium, th.ink, text_w);
        let help_g = help.map(|h| layout(ui, h, 12.5, W::Regular, th.muted, text_w));
        let left_h = title_g.size().y + help_g.as_ref().map_or(0., |g| 3. + g.size().y);
        let side_title_g = layout(ui, side_title, 14., W::Medium, th.ink, col_w);
        let side_help_g = side_help.map(|h| layout(ui, h, 12.5, W::Regular, th.muted, col_w));
        let control_h = ui.spacing().interact_size.y.max(32.);
        let right_h = side_title_g.size().y
            + 8.
            + control_h
            + side_help_g.as_ref().map_or(0., |g| 6. + g.size().y);
        let pad = 12.;
        let h = left_h.max(right_h).max(34.) + 2. * pad;
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), egui::Sense::hover());
        // Left: title and explanation, the switch at the right edge of the column, level with the title.
        let top = rect.top() + pad;
        let title_h = title_g.size().y;
        ui.painter().galley(pos2(rect.left(), top), title_g, th.ink);
        if let Some(g) = help_g {
            ui.painter()
                .galley(pos2(rect.left(), top + title_h + 3.), g, th.muted);
        }
        let switch_center = pos2(rect.left() + col_w - 23., top + title_h / 2.);
        let mut child = ui.new_child(
            egui::UiBuilder::new().max_rect(Rect::from_center_size(switch_center, vec2(46., 28.))),
        );
        toggle(&mut child, th, value, title);
        if !on {
            return;
        }
        // Right: a thin line between the columns, then title, control and explanation.
        let line_x = rect.left() + col_w + gap / 2.;
        ui.painter().line_segment(
            [pos2(line_x, top), pos2(line_x, rect.bottom() - pad)],
            Stroke::new(1., th.line),
        );
        let x = rect.left() + col_w + gap;
        let side_title_h = side_title_g.size().y;
        ui.painter().galley(pos2(x, top), side_title_g, th.ink);
        let control_top = top + side_title_h + 8.;
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(x, control_top),
                    vec2(col_w, control_h),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        side(&mut child);
        if let Some(g) = side_help_g {
            ui.painter()
                .galley(pos2(x, control_top + control_h + 6.), g, th.muted);
        }
    }

    pub(crate) fn choice<T: PartialEq + Clone>(
        &mut self,
        value: &mut T,
        options: &[(T, &str)],
        title: &str,
        help: Option<&str>,
    ) {
        let th = self.th;
        let w = segmented_width(self.ui, th, options);
        self.row_sized(title, help, Place::Fit(w), |ui| {
            segmented(ui, th, value, options);
        });
    }

    /// Title and explanation across the full width, the content (picture tiles) below.
    pub(crate) fn stacked(
        &mut self,
        title: &str,
        help: Option<&str>,
        content: impl FnOnce(&mut egui::Ui),
    ) {
        if search::row(self.ui, title, help) {
            return;
        }
        self.divider();
        let th = self.th;
        let ui = &mut *self.ui;
        let width = ui.available_width();
        ui.add_space(10.);
        let title_g =
            ui.painter()
                .layout(crate::i18n::tx(title), font(14., W::Medium), th.ink, width);
        let help_g = help.map(|h| {
            ui.painter()
                .layout(crate::i18n::tx(h), font(12.5, W::Regular), th.muted, width)
        });
        let title_h = title_g.size().y;
        let h = title_h + help_g.as_ref().map_or(0., |g| 3. + g.size().y);
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), egui::Sense::hover());
        ui.painter().galley(rect.min, title_g, th.ink);
        if let Some(g) = help_g {
            ui.painter()
                .galley(rect.min + vec2(0., title_h + 3.), g, th.muted);
        }
        ui.add_space(10.);
        content(ui);
        ui.add_space(12.);
    }

    /// Animated picture of what the setting above does (belongs to the previous row, no divider).
    pub(crate) fn preview(&mut self, anim: crate::settings_preview::Anim) {
        if search::scanning(self.ui) {
            return;
        }
        self.ui.add_space(2.);
        crate::settings_preview::animated(self.ui, self.th, anim);
        self.ui.add_space(10.);
    }

    /// Animated picture of the setting above on the left and a setting belonging to it on the right (title, control,
    /// short explanation; user wish 2026-12-11). Without `show_side` (its switch is off) or in a narrow window the
    /// picture takes the full width and the setting follows below.
    pub(crate) fn preview_beside(
        &mut self,
        anim: crate::settings_preview::Anim,
        show_side: bool,
        side_title: &str,
        side_help: Option<&str>,
        side: impl FnOnce(&mut egui::Ui),
    ) {
        if search::row(self.ui, side_title, side_help) {
            return;
        }
        let width = self.ui.available_width();
        if !show_side || width < 560. {
            self.preview(anim);
            if show_side {
                self.row(side_title, side_help, side);
            }
            return;
        }
        let th = self.th;
        let ui = &mut *self.ui;
        let gap = 28.;
        let col_w = (width - gap) / 2.;
        let layout = |ui: &egui::Ui, text: &str, size: f32, weight: W, color: Color32| {
            ui.painter()
                .layout(crate::i18n::tx(text), font(size, weight), color, col_w)
        };
        let title_g = layout(ui, side_title, 14., W::Medium, th.ink);
        let help_g = side_help.map(|h| layout(ui, h, 12.5, W::Regular, th.muted));
        let control_h = ui.spacing().interact_size.y.max(32.);
        let right_h =
            title_g.size().y + 8. + control_h + help_g.as_ref().map_or(0., |g| 6. + g.size().y);
        let picture_h: f32 = 112.;
        ui.add_space(2.);
        let (rect, _) =
            ui.allocate_exact_size(vec2(width, picture_h.max(right_h)), egui::Sense::hover());
        let mut left = ui.new_child(
            egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min, vec2(col_w, picture_h))),
        );
        crate::settings_preview::animated(&mut left, th, anim);
        // Right: title, control and explanation, centered on the picture.
        let x = rect.left() + col_w + gap;
        let top = rect.top() + ((picture_h - right_h) / 2.).max(0.);
        let title_h = title_g.size().y;
        ui.painter().galley(pos2(x, top), title_g, th.ink);
        let control_top = top + title_h + 8.;
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(x, control_top),
                    vec2(col_w, control_h),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        side(&mut right);
        if let Some(g) = help_g {
            ui.painter()
                .galley(pos2(x, control_top + control_h + 6.), g, th.muted);
        }
        ui.add_space(10.);
    }

    /// Two small settings side by side in one row, each with its title on the left and its control at the right edge
    /// of its half (user wish 2026-12-11). Two rows in a narrow window.
    pub(crate) fn pair(
        &mut self,
        left_title: &str,
        left: impl FnOnce(&mut egui::Ui),
        right_title: &str,
        right: impl FnOnce(&mut egui::Ui),
    ) {
        if search::row(self.ui, left_title, None) {
            search::row(self.ui, right_title, None);
            return;
        }
        let width = self.ui.available_width();
        if width < 560. {
            self.row(left_title, None, left);
            self.row(right_title, None, right);
            return;
        }
        self.divider();
        let th = self.th;
        let ui = &mut *self.ui;
        let gap = 32.;
        let col_w = (width - gap) / 2.;
        let h = ui.spacing().interact_size.y.max(34.) + 20.;
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), egui::Sense::hover());
        let line_x = rect.left() + col_w + gap / 2.;
        ui.painter().line_segment(
            [
                pos2(line_x, rect.top() + 12.),
                pos2(line_x, rect.bottom() - 12.),
            ],
            Stroke::new(1., th.line),
        );
        for (i, (title, control)) in [
            (left_title, Box::new(left) as Box<dyn FnOnce(&mut egui::Ui)>),
            (right_title, Box::new(right)),
        ]
        .into_iter()
        .enumerate()
        {
            let col = Rect::from_min_size(
                pos2(rect.left() + i as f32 * (col_w + gap), rect.top()),
                vec2(col_w, h),
            );
            ui.painter().text(
                col.left_center(),
                Align2::LEFT_CENTER,
                crate::i18n::tx(title),
                font(14., W::Medium),
                th.ink,
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(col)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            control(&mut child);
        }
    }

    /// Free content across the full width.
    pub(crate) fn block(&mut self, content: impl FnOnce(&mut egui::Ui)) {
        if search::scanning(self.ui) {
            return;
        }
        self.divider();
        self.ui.add_space(9.);
        content(self.ui);
        self.ui.add_space(9.);
    }
}

/// Header bar editor (setting "Eigene Kopfzeile"): the tools as in the real header bar. Tap: always in the bar or only
/// behind the arrow (`toolbarMore`); drag: own order (`toolbarOrder`). Returns whether something changed.
fn header_bar_editor(
    ui: &mut egui::Ui,
    th: &Theme,
    icons: &mut Icons,
    more: &mut Vec<String>,
    order: &mut Vec<String>,
) -> bool {
    use kritzel_core::toolbar;
    let keys = toolbar::order(order);
    let n = keys.len() as f32;
    let width = ui.available_width().min(n * 48.0 + 16.0);
    let cell = ((width - 16.0) / n).min(48.0);
    let (bar, _) = ui.allocate_exact_size(vec2(width, 56.0), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(bar, CornerRadius::same(14), th.toolbar);
    p.rect_stroke(
        bar,
        CornerRadius::same(14),
        Stroke::new(1.0, th.line),
        egui::StrokeKind::Inside,
    );
    let drag_id = egui::Id::unique("header_bar_editor_drag");
    let dragging: Option<String> = ui.data(|d| d.get_temp(drag_id));
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let slot_at =
        |x: f32| (((x - bar.left() - 8.0) / cell).floor().max(0.0) as usize).min(keys.len() - 1);
    let mut changed = false;
    for (i, key) in keys.iter().enumerate() {
        let center = pos2(bar.left() + 8.0 + cell * (i as f32 + 0.5), bar.center().y);
        let r = Rect::from_center_size(center, vec2(cell - 4.0, 44.0));
        let label = toolbar::TOOLS
            .iter()
            .find(|(k, _)| k == key)
            .map_or("", |(_, l)| *l);
        let resp = ui
            .interact(r, drag_id.with(*key), egui::Sense::click_and_drag())
            .on_hover_text(crate::i18n::tx(label));
        let in_bar = !more.iter().any(|m| m == key);
        let lifted = dragging.as_deref() == Some(*key);
        if resp.hovered() && !lifted {
            p.rect_filled(r, CornerRadius::same(10), th.hover());
        }
        if !lifted {
            let color = if in_bar {
                th.ink
            } else {
                th.muted.gamma_multiply(0.6)
            };
            icons.paint(
                &p,
                center,
                22.0,
                crate::editor::header_tool_icon(key),
                color,
            );
            if !in_bar {
                // Off (only behind the arrow): greyed out with a line through (user wish 2026-12-01).
                p.line_segment(
                    [center + vec2(-13.0, 13.0), center + vec2(13.0, -13.0)],
                    Stroke::new(2.0, th.muted),
                );
            }
        }
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(drag_id, key.to_string()));
        }
        if resp.drag_stopped() {
            if let Some(q) = pointer {
                let to = slot_at(q.x);
                let next = toolbar::move_to(order, key, to);
                if next != *order {
                    *order = next;
                    changed = true;
                }
            }
            ui.data_mut(|d| d.remove::<String>(drag_id));
        } else if resp.clicked() {
            *more = toolbar::set_more(more, key, in_bar);
            changed = true;
        }
    }
    // The lifted tool follows the pointer; a line marks where it lands.
    if let (Some(key), Some(q)) = (dragging, pointer) {
        let to = slot_at(q.x);
        let x = bar.left()
            + 8.0
            + cell * to as f32
            + if to > keys.iter().position(|k| *k == key).unwrap_or(0) {
                cell
            } else {
                0.0
            };
        p.line_segment(
            [pos2(x, bar.top() + 8.0), pos2(x, bar.bottom() - 8.0)],
            Stroke::new(2.5, th.acc),
        );
        let lp = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, drag_id));
        let r = Rect::from_center_size(q, vec2(44.0, 44.0));
        lp.rect_filled(r, CornerRadius::same(12), th.accc);
        icons.paint(&lp, q, 22.0, crate::editor::header_tool_icon(&key), th.acc);
        ui.ctx().request_repaint();
    }
    changed
}

fn card_heading(ui: &mut egui::Ui, title: &str, th: &Theme) -> egui::Response {
    if th.is_expressive() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.;
            let (dot, _) = ui.allocate_exact_size(vec2(6., 14.), egui::Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 3., th.acc.gamma_multiply(0.85));
            ui.label(
                egui::RichText::new(crate::i18n::tx(title).to_uppercase())
                    .font(font(11.5, W::Semi))
                    .color(th.muted),
            )
        })
        .inner
    } else {
        ui.label(
            egui::RichText::new(crate::i18n::tx(title).to_uppercase())
                .font(font(11.5, W::Semi))
                .color(th.muted),
        )
    }
}

fn card_frame(th: &Theme) -> egui::Frame {
    let frame = egui::Frame::new()
        .fill(th.surface)
        .stroke(Stroke::new(1., th.line))
        .corner_radius(if th.is_expressive() { 16. } else { 14. })
        .inner_margin(egui::Margin::symmetric(16, 2));
    if th.is_expressive() {
        frame.shadow(egui::Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(if th.dark { 32 } else { 14 }),
        })
    } else {
        frame
    }
}

/// Card like in the settings, for other dialogs (export, …): heading, rows with a thin line.
pub(crate) fn section(ui: &mut egui::Ui, title: &str, th: &Theme, content: impl FnOnce(&mut Card)) {
    if search::group(ui, title) {
        content(&mut Card { ui, th, rows: 0 });
        return;
    }
    ui.add_space(6.);
    let heading = card_heading(ui, title, th);
    search::jump(ui, title, &heading);
    let width = ui.available_width();
    card_frame(th).show(ui, |ui| {
        ui.set_width((width - 34.).max(100.));
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(10., 0.);
            content(&mut Card { ui, th, rows: 0 });
        });
    });
    ui.add_space(8.);
}

fn card(
    ui: &mut egui::Ui,
    title: &str,
    th: &Theme,
    result: &mut PageResult,
    content: impl FnOnce(&mut Card),
) {
    if search::group(ui, title) {
        content(&mut Card { ui, th, rows: 0 });
        return;
    }
    ui.add_space(6.);
    let heading = card_heading(ui, title, th);
    search::jump(ui, title, &heading);
    let width = ui.available_width();
    let response = card_frame(th).show(ui, |ui| {
        ui.set_width((width - 34.).max(100.));
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(10., 0.);
            content(&mut Card { ui, th, rows: 0 });
        });
    });
    #[cfg(test)]
    result.groups.push(response.response.rect);
    #[cfg(not(test))]
    let _ = (response, result);
    ui.add_space(8.);
}

fn action_picker(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    action: &mut String,
    allow_quick_note: bool,
) {
    use kritzel_core::pen_shortcuts::{ACTIONS, action_help, action_name};
    let help = action_help(action);
    let picker = egui::ComboBox::from_id_salt(id)
        .width(200.)
        .selected_text(crate::i18n::tx(action_name(action)))
        .show_ui(ui, |ui| {
            for (key, label) in ACTIONS {
                if !allow_quick_note && *key == "QUICK_NOTE" {
                    continue;
                }
                let item = ui.selectable_value(action, (*key).into(), crate::i18n::t(label));
                let help = action_help(key);
                if !help.is_empty() {
                    item.on_hover_text(crate::i18n::t(help));
                }
            }
        });
    // What the chosen action does: as a hint on the closed list, too.
    if !help.is_empty() {
        picker.response.on_hover_text(crate::i18n::t(help));
    }
}

fn canvas_settings(
    ui: &mut egui::Ui,
    s: &mut Settings,
    info: &Info,
    th: &Theme,
    result: &mut PageResult,
) {
    const MODE_HELP: &str = "Oben links fest: oben und links begrenzt, rechts und unten offen.";
    let mut chosen_mode = None;
    let mut convert = None;
    card(ui, "Endlosblatt", th, result, |c| {
        c.switch(
            &mut s.new_notes_endless,
            "Neue Hefte als Endlosheft anlegen",
            Some("Gilt für „Neues Heft“ in der Bibliothek."),
        );
        c.stacked("Standard für Endlosflächen", Some(MODE_HELP), |ui| {
            use crate::settings_preview::{Mock, tiles};
            tiles(
                ui,
                th,
                &mut s.endless_canvas_mode,
                &[
                    (CanvasMode::Free, "Alle Richtungen", Mock::Free),
                    (CanvasMode::OneNote, "Oben links fest", Mock::Bounded),
                ],
            );
        });
        c.preview(crate::settings_preview::Anim::CanvasMode(
            s.endless_canvas_mode == CanvasMode::OneNote,
        ));
        match &info.view {
            Some(view) if view.endless => {
                let mut mode = view.override_mode;
                if c.choice_changed(
                    &mut mode,
                    &[
                        (None, "App-Standard"),
                        (Some(CanvasMode::Free), "Alle Richtungen"),
                        (Some(CanvasMode::OneNote), "Oben links fest"),
                    ],
                    "Dieses Heft",
                    Some("Weicht nur für das geöffnete Heft vom Standard ab."),
                ) {
                    chosen_mode = Some(mode);
                }
            }
            Some(view) if view.can_convert => {
                c.row(
                    "Papierseite als Endlosblatt weiterführen",
                    Some("Dieses Heft hat genau eine Papierseite ohne PDF."),
                    |ui| {
                        if ui
                            .button(crate::i18n::t("Endlosheft (oben links fest)"))
                            .clicked()
                        {
                            convert = Some(CanvasMode::OneNote);
                        }
                        if ui.button(crate::i18n::t("Freies Endlosheft")).clicked() {
                            convert = Some(CanvasMode::Free);
                        }
                    },
                );
            }
            _ => {}
        }
    });
    result.note_canvas_mode = chosen_mode;
    result.convert_canvas = convert;
}

impl Card<'_> {
    fn choice_changed<T: PartialEq + Clone>(
        &mut self,
        value: &mut T,
        options: &[(T, &str)],
        title: &str,
        help: Option<&str>,
    ) -> bool {
        let th = self.th;
        let mut changed = false;
        self.row(title, help, |ui| {
            changed = segmented(ui, th, value, options);
        });
        changed
    }
}

fn binding_name(signal: &str) -> String {
    let single = |s: &str| match s {
        "BTN:PRIMARY" => "Seitentaste 1",
        "BTN:SECONDARY" => "Seitentaste 2",
        _ => "Angelerntes Signal",
    };
    if let Some(button) = kritzel_core::pen_shortcuts::double_click_of(signal) {
        return format!("{} · Doppelklick", single(button));
    }
    if signal.contains('>') {
        return "Kombination".into();
    }
    single(signal).into()
}

/// A button with its assignments in the pen button card: side buttons always, learned signals and combinations when
/// they have assignments.
struct PenGroup {
    /// Signal of the button (single press); empty for the group of combinations `A>B`.
    key: String,
    name: String,
    /// Indices into the bindings: single press first, then double click.
    indices: Vec<usize>,
}

fn pen_groups(bindings: &[PenBinding]) -> Vec<PenGroup> {
    use kritzel_core::pen_shortcuts::double_click_of;
    let group = |key: &str, name: String| PenGroup {
        key: key.into(),
        name,
        indices: Vec::new(),
    };
    let mut groups = vec![
        group("BTN:PRIMARY", "Seitentaste 1".into()),
        group("BTN:SECONDARY", "Seitentaste 2".into()),
    ];
    let mut combos = group("", "Kombinationen".into());
    for (index, b) in bindings.iter().enumerate() {
        let key = match double_click_of(&b.signal) {
            Some(button) => button,
            None if b.signal.contains('>') => {
                combos.indices.push(index);
                continue;
            }
            None => b.signal.as_str(),
        };
        if let Some(g) = groups.iter_mut().find(|g| g.key == key) {
            g.indices.push(index);
        } else {
            let short = key.split_once(':').map_or(key, |(_, rest)| rest);
            let mut g = group(key, crate::i18n::trs(format!("{short} (angelernt)")));
            g.indices.push(index);
            groups.push(g);
        }
    }
    for g in &mut groups {
        g.indices
            .sort_by_key(|&i| double_click_of(&bindings[i].signal).is_some());
    }
    if !combos.indices.is_empty() {
        groups.push(combos);
    }
    groups
}

/// Small outlined pill button ("+ Doppelklick").
fn pill_button(ui: &mut egui::Ui, th: &Theme, label: &str) -> bool {
    ui.add(
        egui::Button::new(
            egui::RichText::new(crate::i18n::tx(label))
                .color(th.acc)
                .size(12.5),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1., th.line2))
        .corner_radius(16.)
        .min_size(vec2(0., 32.)),
    )
    .clicked()
}

#[allow(clippy::too_many_arguments)]
fn pen_group_ui(
    ui: &mut egui::Ui,
    th: &Theme,
    icons: &mut Icons,
    group: &PenGroup,
    bindings: &mut [PenBinding],
    advanced: bool,
    hold_erases: bool,
    remove: &mut Option<usize>,
    add: &mut Option<PenBinding>,
) {
    use kritzel_core::pen_shortcuts::{double_click, double_click_of, holdable};
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(crate::i18n::tx(&group.name)).font(font(14., W::Semi)));
        if group.key.is_empty() {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let has = |double: bool| {
                group
                    .indices
                    .iter()
                    .any(|&i| double_click_of(&bindings[i].signal).is_some() == double)
            };
            if !has(true) && pill_button(ui, th, "+ Doppelklick") {
                *add = Some(PenBinding {
                    signal: double_click(&group.key),
                    action: "CLIP".into(),
                    hold: false,
                    extra: Default::default(),
                });
            }
            if !has(false) && pill_button(ui, th, "+ Einmal drücken") {
                *add = Some(PenBinding {
                    signal: group.key.clone(),
                    action: "UNDO".into(),
                    hold: false,
                    extra: Default::default(),
                });
            }
        });
    });
    if group.indices.is_empty() {
        let text = if group.key == "BTN:PRIMARY" && hold_erases {
            "Noch nichts belegt: gedrückt halten radiert (siehe unten)."
        } else {
            "Noch nichts belegt."
        };
        ui.label(
            egui::RichText::new(crate::i18n::t(text))
                .color(th.muted)
                .size(12.5),
        );
    }
    for &index in &group.indices {
        let b = &mut bindings[index];
        let double = double_click_of(&b.signal).is_some();
        let combo = !double && b.signal.contains('>');
        ui.push_id(("pen_binding", index), |ui| {
            ui.add_space(4.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                let glyph = if double {
                    "2×"
                } else if combo {
                    "A›B"
                } else {
                    "1×"
                };
                let (chip, _) = ui.allocate_exact_size(vec2(44., 26.), egui::Sense::hover());
                ui.painter()
                    .rect_filled(chip, 13., th.acc.gamma_multiply(0.18));
                ui.painter().text(
                    chip.center(),
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    font(11., W::Semi),
                    th.acc,
                );
                let label = if double {
                    "Doppelklick"
                } else if combo {
                    "Kombination"
                } else {
                    "Einmal drücken"
                };
                ui.allocate_ui_with_layout(
                    vec2(112., 26.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(112.);
                        ui.label(egui::RichText::new(crate::i18n::t(label)).size(13.));
                    },
                );
                action_picker(ui, ("binding_action", index), &mut b.action, true);
                if !double && !combo && holdable(&b.action) {
                    let mut hold = b.hold;
                    if crate::material::chip(ui, th, hold, "halten") {
                        hold = !hold;
                    }
                    b.hold = hold;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (rect, del) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::click());
                    if del.hovered() {
                        ui.painter().rect_filled(rect, 8., th.hover());
                    }
                    icons.paint(ui.painter(), rect.center(), 18., "r_del", th.err);
                    if del
                        .on_hover_text(crate::i18n::t("Belegung entfernen"))
                        .clicked()
                    {
                        *remove = Some(index);
                    }
                });
            });
            if advanced {
                ui.horizontal(|ui| {
                    ui.add_space(54.);
                    ui.add(
                        egui::TextEdit::singleline(&mut b.signal)
                            .desired_width(240.)
                            .font(egui::TextStyle::Monospace)
                            .hint_text(crate::i18n::t("Signal oder A>B")),
                    )
                    .on_hover_text(crate::i18n::t(
                        "Signalname; zwei Signale mit > ergeben eine Kombination.",
                    ));
                });
            }
        });
    }
}

fn render_section(
    ui: &mut egui::Ui,
    s: &mut Settings,
    state: &mut PageState,
    info: &Info,
    th: &Theme,
    icons: &mut Icons,
    result: &mut PageResult,
) {
    match state.section {
        // ---------------- General
        0 => {
            let mut open_setup = false;
            card(ui, "Schnelleinrichtung", th, result, |c| {
                c.row(
                    "Arbeitsweise wählen",
                    Some("Ribbon oder Werkzeugzeile oben wählen und anschließend anpassen."),
                    |ui| {
                        open_setup = widgets::chip(ui, th, false, "Einrichtung öffnen").clicked();
                    },
                );
            });
            result.quick_setup |= open_setup;
            card(ui, "Darstellung", th, result, |c| {
                use crate::settings_preview::{Mock, tiles};
                // Bilingual title: whoever does not understand the current language still finds it. The languages
                // come from the table in i18n.rs, each named in itself; from four on as a drop-down.
                let options: Vec<(String, &str)> = std::iter::once((String::new(), "Automatisch"))
                    .chain(
                        crate::i18n::LANGUAGES
                            .iter()
                            .map(|l| (l.code.to_string(), l.name)),
                    )
                    .collect();
                if options.len() <= 3 {
                    c.choice(
                        &mut s.language,
                        &options,
                        "Sprache · Language",
                        Some("Automatisch folgt der Sprache des Systems."),
                    );
                } else {
                    let language = &mut s.language;
                    c.row(
                        "Sprache · Language",
                        Some("Automatisch folgt der Sprache des Systems."),
                        |ui| {
                            let shown = options
                                .iter()
                                .find(|(code, _)| code == language)
                                .map_or("", |(_, name)| name);
                            egui::ComboBox::from_id_salt("language")
                                .width(200.)
                                .selected_text(crate::i18n::tx(shown))
                                .show_ui(ui, |ui| {
                                    for (code, name) in &options {
                                        ui.selectable_value(
                                            language,
                                            code.clone(),
                                            crate::i18n::tx(name),
                                        );
                                    }
                                });
                        },
                    );
                }
                c.stacked(
                    "Farbschema",
                    Some("Dunkel schont die Augen am Abend, hell wirkt wie Papier. „Wie das System“ wechselt mit dem Betriebssystem."),
                    |ui| {
                        tiles(
                            ui,
                            th,
                            &mut s.dark_mode,
                            &[
                                (0, "Wie das System", Mock::ThemeSystem),
                                (1, "Hell", Mock::ThemeLight),
                                (2, "Dunkel", Mock::ThemeDark),
                            ],
                        );
                    },
                );
                c.stacked(
                    "Design-Stil",
                    Some("Klassisch: schlichtes Papier und tiefes Schwarz. Atelier, Salbei und Morgenrot nutzen weichere Flächen und freundliche Farben – auch im Dunkelmodus."),
                    |ui| {
                        use crate::theme::ThemeStyle;
                        let mut style = ThemeStyle::parse(s.ui_theme());
                        let options: Vec<_> = ThemeStyle::ALL
                            .into_iter()
                            .map(|item| (item, item.label(), Mock::Style(item)))
                            .collect();
                        if tiles(ui, th, &mut style, &options) {
                            s.ui_theme = style.setting_value().to_string();
                        }
                    },
                );
                c.stacked(
                    "Anordnung",
                    Some("Ribbon-Ansicht: Werkzeugzeile mit Zeichnen, Einfügen, Seite und Lernen. Klassisch: schwebende Leisten wie in der Android-App, mehr Platz für die Seite. Werkzeugzeile oben: die klassische Ansicht, Stift, Textmarker und Radierer bekommen eine zweite Zeile mit Stiftarten, drei Dicken und den Farben."),
                    |ui| {
                        // The third tile is the classic view with the tool row at the top (`goodnotesStyle`), not a
                        // separate view (see AGENTS.md, "One app, not one per developer").
                        let mut view = if s.one_note_layout {
                            0
                        } else if s.goodnotes_style {
                            2
                        } else {
                            1
                        };
                        if tiles(
                            ui,
                            th,
                            &mut view,
                            &[
                                (0, "Ribbon-Ansicht", Mock::OneNote),
                                (1, "Klassisch", Mock::Classic),
                                (2, "Werkzeugzeile oben", Mock::RowClassic),
                            ],
                        ) {
                            s.one_note_layout = view == 0;
                            if view != 0 {
                                s.goodnotes_style = view == 2;
                            }
                        }
                    },
                );
                if s.one_note_layout {
                    c.stacked(
                        "Notizbuch-Navigation",
                        Some("Wähle zwischen Heft-Tabs oben und einer Seitenleiste mit Abschnittsgruppen und Seiten."),
                        |ui| {
                            crate::settings_preview::tiles_wide(
                                ui,
                                th,
                                &mut s.show_notebook_navigation,
                                &[
                                    (false, "Heft-Tabs", Mock::OneNote),
                                    (true, "Abschnitte und Seiten", Mock::NotebookNavigation),
                                ],
                                126.0,
                            );
                        },
                    );
                }
                // Goodnotes style (classic view, user request 2026-11-30) and right below it the selection bar it decides
                // about: the tool row takes the top, so the selection bar then always sits at the selection.
                if !s.one_note_layout {
                    use kritzel_core::toolbar::FavSide;
                    c.choice(
                        &mut s.favorites_side,
                        &[
                            (FavSide::Left, "Links"),
                            (FavSide::Right, "Rechts"),
                            (FavSide::Bottom, "Unten"),
                        ],
                        "Lieblingsstifte",
                        Some("Wo die Leiste mit den gespeicherten Stiften sitzt (klassische Ansicht). Rechts oder unten ist praktisch, wenn die Hand die Stifte links verdeckt."),
                    );
                }
                if !s.one_note_layout {
                    c.preview(crate::settings_preview::Anim::Goodnotes(s.goodnotes_style));
                }
                // In the Goodnotes style the tool row is at the top and the selection bar always at the selection, so
                // the choice is not shown there (user wish 2026-12-01).
                if s.one_note_layout || !s.goodnotes_style {
                    c.switch(
                        &mut s.selection_bar_top,
                        "Auswahlleiste oben in der Mitte",
                        Some("Wie bei Android. Aus: die Leiste erscheint direkt über dem ausgewählten Element."),
                    );
                    c.preview(crate::settings_preview::Anim::SelectionBar(
                        s.selection_bar_top,
                    ));
                }
                // Look of the tool row (only in Goodnotes style).
                if s.goodnotes_style && !s.one_note_layout {
                    c.stacked(
                        "Leistenstil",
                        Some("Klassisch: die helle Zeile unter der Kopfzeile. Modern: eine durchscheinende, runde Leiste mit Kacheln, wie die Favoritenspalte. Gilt auch für Abdecken und Lernmodus."),
                        |ui| {
                            crate::settings_preview::tiles(
                                ui,
                                th,
                                &mut s.tool_row_modern,
                                &[
                                    (false, "Klassisch", crate::settings_preview::Mock::RowClassic),
                                    (true, "Modern", crate::settings_preview::Mock::RowModern),
                                ],
                            );
                        },
                    );
                }
                if s.one_note_layout {
                    c.stacked(
                        "Werkzeuge im Zeichnen-Ribbon",
                        Some("Wähle die Werkzeuge für die Leiste. Die übrigen findest du unter «Weitere Befehle» (⋯)."),
                        |ui| crate::editor::draw_toolbar_settings(ui, th, icons, &mut s.ribbon_draw_tools),
                    );
                    c.switch(
                        &mut s.show_icon_labels,
                        "Beschriftungen unter Symbolen",
                        Some(
                            "Zeigt kurze Namen unter den Werkzeug-Symbolen in der Ribbon-Leiste (hilfreich zum Kennenlernen).",
                        ),
                    );
                }
                // Android and the browser have no window frame.
                if cfg!(any(windows, target_os = "linux")) {
                    let system_bar = if cfg!(windows) {
                        "Windows-Titelleiste"
                    } else {
                        "System-Titelleiste"
                    };
                    c.stacked(
                        "Titelleiste",
                        Some("Kritzel: Tabs und Fensterknöpfe in einer Leiste, passend zur App. System: zusätzlich die schlichte graue Titelleiste des Systems darüber. Nur nötig, wenn sich das Fenster sonst nicht richtig verschieben, vergrössern oder schliessen lässt."),
                        |ui| {
                            crate::settings_preview::tiles_wide(
                                ui,
                                th,
                                &mut s.system_frame,
                                &[
                                    (false, "Kritzel-Titelleiste", crate::settings_preview::Mock::FrameOwn),
                                    (true, system_bar, crate::settings_preview::Mock::FrameSystem),
                                ],
                                82.0,
                            );
                        },
                    );
                }
                // One library for both views (user wish 2026-12-12): list or cards is a choice of its own.
                c.row(
                    "Hefte in der Bibliothek",
                    Some("Automatisch: Karten mit Vorschau; wer mit der Notizbuch-Navigation arbeitet, sieht eine Liste. Auch über den Ansicht-Knopf neben der Sortierung."),
                    |ui| {
                        segmented(
                            ui,
                            th,
                            &mut s.library_layout,
                            &[
                                ("auto".to_string(), "Automatisch"),
                                ("cards".to_string(), "Karten"),
                                ("list".to_string(), "Liste"),
                            ],
                        );
                    },
                );
                if !s.library_list() {
                    c.row(
                        "Grösse der Karten",
                        Some("Klein zeigt mehr Hefte auf einmal, gross mehr von jeder Seite."),
                        |ui| {
                            segmented(
                                ui,
                                th,
                                &mut s.library_card_size,
                                &[
                                    ("small".to_string(), "Klein"),
                                    ("medium".to_string(), "Mittel"),
                                    ("large".to_string(), "Gross"),
                                ],
                            );
                        },
                    );
                    c.switch(
                        &mut s.library_show_recent,
                        "Zuletzt geöffnet zeigen",
                        Some("Auf der Startseite ganz oben eine Reihe mit den Heften, die du zuletzt geöffnet hast."),
                    );
                    c.stacked(
                        "Vorschau der Hefte",
                        Some("Gleiche Grösse: alle Karten gleich, hohe Seiten werden abgeschnitten. Dokumentformat: die ganze erste Seite in ihrem Format, Karten unterschiedlich hoch."),
                        |ui| {
                            crate::settings_preview::tiles(
                                ui,
                                th,
                                &mut s.library_preview,
                                &[
                                    ("same".to_string(), "Gleiche Grösse", crate::settings_preview::Mock::PreviewSame),
                                    ("format".to_string(), "Dokumentformat", crate::settings_preview::Mock::PreviewFormat),
                                ],
                            );
                        },
                    );
                    c.stacked(
                        "Aufgabenstapel",
                        Some("Ein Aufgabenblatt und die Lösungshefte dazu liegen in der Bibliothek als ein Stapel. Hier wählst du, welche Karte oben liegt und angezeigt wird."),
                        |ui| {
                            crate::settings_preview::tiles(
                                ui,
                                th,
                                &mut s.stack_notebook_front,
                                &[
                                    (false, "Aufgabenblatt vorne", crate::settings_preview::Mock::StackTask),
                                    (true, "Lösungsheft vorne", crate::settings_preview::Mock::StackNotebook),
                                ],
                            );
                        },
                    );
                }
            });
            if !s.one_note_layout {
                card(ui, "Kopfzeile (klassische Ansicht)", th, result, |c| {
                    // One switch (user wish 2026-12-01); the editor only for those who want to customize.
                    let mut custom = s.custom_header();
                    c.switch(
                        &mut custom,
                        "Eigene Kopfzeile",
                        Some("Aus: die Standard-Kopfzeile. Ein: Werkzeuge ein- und ausblenden und ihre Reihenfolge ändern."),
                    );
                    if custom != s.custom_header() {
                        s.custom_header_bar = Some(custom);
                    }
                    if custom {
                        c.stacked(
                            "Werkzeuge der Kopfzeile",
                            Some("Tippen: ein- oder ausblenden; ausgeblendete Werkzeuge sind durchgestrichen und stehen nur hinter dem Pfeil. Ziehen: an eine andere Stelle. Was nicht in die Zeile passt, kommt von selbst hinter den Pfeil."),
                            |ui| {
                                header_bar_editor(ui, th, icons, &mut s.toolbar_more, &mut s.toolbar_order);
                                ui.add_space(8.0);
                                if ui
                                    .button(crate::i18n::t("Standard wiederherstellen"))
                                    .clicked()
                                {
                                    s.toolbar_more.clear();
                                    s.toolbar_order.clear();
                                }
                            },
                        );
                    }
                });
            }
        }
        // ---------------- Pen and buttons
        1 => {
            card(ui, "Stifttasten", th, result, |c| {
                // Variant C of the prototype (chosen 2026-11-20): one row per assignment, grouped by button, raw
                // signal names only on request.
                let advanced_id = egui::Id::unique("pen_signals_advanced");
                let mut advanced =
                    c.ui.data(|d| d.get_temp::<bool>(advanced_id).unwrap_or(false));
                c.switch(
                    &mut advanced,
                    "Signalnamen zeigen",
                    Some("Erweitert: das Signal jeder Belegung, zum Bearbeiten von Kombinationen und angelernten Tasten."),
                );
                c.ui.data_mut(|d| d.insert_temp(advanced_id, advanced));
                // Side button 1 without an own assignment erases while held (`side_button_eraser`); shown as a normal
                // row of the list, so it can be changed or removed there (user wish 2026-12-01: no extra switch).
                let mut bindings = s.effective_bindings();
                if s.side_button_eraser && !bindings.iter().any(|b| b.signal == "BTN:PRIMARY") {
                    bindings.push(PenBinding {
                        signal: "BTN:PRIMARY".into(),
                        action: "ERASER".into(),
                        hold: true,
                        extra: Default::default(),
                    });
                }
                let shown = bindings.clone();
                let mut remove = None;
                let mut add = None;
                for group in pen_groups(&bindings) {
                    c.block(|ui| {
                        pen_group_ui(
                            ui,
                            th,
                            icons,
                            &group,
                            &mut bindings,
                            advanced,
                            false,
                            &mut remove,
                            &mut add,
                        );
                    });
                }
                if let Some(index) = remove {
                    bindings.remove(index);
                }
                if let Some(binding) = add {
                    bindings.push(binding);
                }
                if bindings != shown {
                    // From now on the list says everything, also whether side button 1 erases.
                    s.pen_bindings = Some(bindings);
                    s.side_button_eraser = false;
                }
                c.block(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        let learn = egui::Button::new(
                            egui::RichText::new(crate::i18n::t(if state.learn {
                                "Anlernen abbrechen"
                            } else {
                                "Taste anlernen"
                            }))
                            .color(th.onacc)
                            .strong(),
                        )
                        .fill(th.acc)
                        .corner_radius(18.)
                        .min_size(vec2(0., 36.));
                        if ui.add(learn).clicked() {
                            state.learn = !state.learn;
                        }
                        ui.label(
                            egui::RichText::new(crate::i18n::t(if state.learn {
                                "Drücke jetzt die Stifttaste oder die Taste, die dein Stift sendet."
                            } else {
                                "Für Tasten am Tablet oder auf der Tastatur."
                            }))
                            .color(if state.learn { th.acc } else { th.muted })
                            .size(12.5),
                        );
                    });
                    ui.add_space(6.);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::trs(format!(
                                "Letztes Signal: {}",
                                info.last_signal
                            )))
                            .color(th.muted)
                            .size(12.5),
                        )
                        .wrap(),
                    );
                });
                // Double click time: quick choices, a slider, a moving picture and a live check with the real pen.
                let mut ms = s.double_click_ms() as u32;
                c.row(
                    "Doppelklick-Zeit",
                    Some("So schnell muss der zweite Druck folgen. Die Einzelaktion derselben Taste wartet so lange; Halten wirkt sofort."),
                    |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut ms,
                                kritzel_core::pen_shortcuts::DOUBLE_CLICK_MIN_MS as u32
                                    ..=kritzel_core::pen_shortcuts::DOUBLE_CLICK_MAX_MS as u32,
                            )
                            .step_by(25.0)
                            .suffix(" ms"),
                        );
                    },
                );
                c.ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    for (label, value) in [("Schnell", 300u32), ("Normal", 450), ("Langsam", 700)] {
                        let text = format!("{} · {value} ms", crate::i18n::t(label));
                        if crate::material::chip(ui, th, ms == value, &text) {
                            ms = value;
                        }
                    }
                });
                if ms != s.double_click_ms() as u32 {
                    s.pen_double_click_ms = ms;
                }
                c.preview(crate::settings_preview::Anim::DoubleClick(ms));
                c.block(|ui| {
                    let (text, color) = match &info.press_gap {
                        Some((signal, gap)) if *gap <= u64::from(ms) => (
                            crate::i18n::trs(format!(
                                "{}: zwei Drücke im Abstand von {gap} ms → Doppelklick",
                                crate::i18n::tx(&binding_name(signal))
                            )),
                            th.acc,
                        ),
                        Some((signal, gap)) => (
                            crate::i18n::trs(format!(
                                "{}: zwei Drücke im Abstand von {gap} ms → zwei Einzeldrücke (zu langsam)",
                                crate::i18n::tx(&binding_name(signal))
                            )),
                            th.muted,
                        ),
                        None => (
                            crate::i18n::t("Zum Ausprobieren eine Stifttaste zweimal drücken.").to_string(),
                            th.muted,
                        ),
                    };
                    ui.add(egui::Label::new(egui::RichText::new(text).color(color).size(12.5)).wrap());
                });
                let mut action = s.pen_action.clone();
                c.row(
                    "Vorschlag für neue Tasten",
                    Some("Diese Aktion bekommt eine frisch angelernte Taste zuerst."),
                    |ui| action_picker(ui, "default_pen_action", &mut action, true),
                );
                s.pen_action = action;
            });
            // Screen clip from other programs (`screen_clip.rs`), only on the PC.
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            card(ui, "Bildschirmausschnitt", th, result, |c| {
                #[cfg(windows)]
                {
                    c.switch(
                        &mut s.screen_clip_hotkey,
                        "Kurzbefehl Strg+Alt+K",
                        Some(
                            "Startet einen Bildschirmausschnitt aus jedem Programm, solange Kritzel läuft. Rahmen mit dem Stift ziehen; der Ausschnitt kommt so gross wie am Bildschirm ins offene Heft.",
                        ),
                    );
                    c.row(
                        "Mit der Stifttaste",
                        Some(
                            "Eine Seitentaste oben auf „Ausschnitt“ oder „Bildschirmausschnitt“ legen: Ist ein anderes Programm vorne, macht sie einen Bildschirmausschnitt (Wacom-Stifte).",
                        ),
                        |_| {},
                    );
                }
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "kritzel-desktop".into());
                c.row(
                    "Befehl für Kurzbefehl oder Stifttaste",
                    Some(
                        "Diesen Befehl einem Kurzbefehl des Systems oder einer Stifttaste im Treiber geben (KDE: Systemeinstellungen › Kurzbefehle). Ein laufendes Kritzel übernimmt ihn.",
                    ),
                    |ui| {
                        if ui.button(crate::i18n::t("Befehl kopieren")).clicked() {
                            ui.ctx().copy_text(format!("\"{exe}\" --screen-clip"));
                        }
                    },
                );
            });
            // Two picture tiles side by side, like the hovering pen (user wish 2026-12-11).
            card(ui, "Finger", th, result, |c| {
                c.block(|ui| {
                    use crate::settings_preview::{SwitchTile, TilePic, switch_tiles};
                    switch_tiles(
                        ui,
                        th,
                        &mut [
                            SwitchTile {
                                value: &mut s.finger_undo,
                                title: "Fingertipp: Rückgängig und Wiederholen",
                                note: "Zwei Finger: rückgängig. Drei Finger: wiederholen.",
                                help: "Kurz mit zwei Fingern auf die Seite tippen macht rückgängig, mit drei Fingern wiederholt.",
                                pic: TilePic::FingerTap,
                            },
                            SwitchTile {
                                value: &mut s.finger_clipboard,
                                title: "Drei Finger wischen: Kopieren und Einfügen",
                                note: "Nach oben kopiert, nach unten fügt ein. Lenovo nutzt das oft für Screenshots.",
                                help: "Nach oben kopiert die Auswahl, nach unten fügt ein. Lenovo belegt drei Finger oft mit dem Screenshot.",
                                pic: TilePic::FingerSwipe,
                            },
                        ],
                        1.0,
                    );
                });
            });
            // Double tap left, its action right and only while it is on (user wish 2026-12-11).
            card(ui, "Stiftspitze", th, result, |c| {
                let mut tap = s.tap_action.clone();
                c.switch_beside(
                    &mut s.double_tip_toggle,
                    "Doppeltipp",
                    Some("Zweimal kurz mit der Spitze tippen löst die gewählte Aktion aus."),
                    "Aktion",
                    Some("Ein zweiter Doppeltipp schaltet ein gewähltes Werkzeug wieder zurück."),
                    |ui| action_picker(ui, "tip_action", &mut tap, false),
                );
                s.tap_action = tap;
                // How a clip by tap or button press ends: only shown while one of them actually starts a clip (a held
                // button ends it on release anyway).
                let clip_by_tap = s.double_tip_toggle && s.tap_action == "CLIP";
                let clip_by_button = kritzel_core::pen_shortcuts::SignalRouter::bindings(s)
                    .iter()
                    .any(|b| b.action == "CLIP" && !b.hold);
                if clip_by_tap || clip_by_button {
                    c.choice(
                        &mut s.clip_stays,
                        &[
                            (true, "Bleibt an"),
                            (false, "Ein Rahmen"),
                        ],
                        "Ausschnitt per Doppeltipp oder Taste",
                        Some(
                            "Bleibt an: erneuter Doppeltipp oder Tastendruck beendet den Ausschnitt. Ein Rahmen: danach zurück zum Stift.",
                        ),
                    );
                }
                c.switch(
                    &mut s.triple_tip_next_pen,
                    "Dreifachtipp wechselt den Stift",
                    Some("Dreimal kurz tippen wählt den nächsten Stift der Palette."),
                );
            });
            card(ui, "Eingabegerät", th, result, |c| {
                c.row("Erkannte Geräte", Some(&info.backend), |_| {});
                if let Some(error) = &info.error {
                    c.block(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(crate::i18n::tx(error)).color(th.err),
                            )
                            .wrap(),
                        );
                    });
                }
            });
        }
        // ---------------- Writing and erasing
        2 => {
            use crate::settings_preview::Anim;
            card(ui, "Schreibhilfen", th, result, |c| {
                c.choice(
                    &mut s.smoothing,
                    &[(0, "Aus"), (1, "Leicht"), (2, "Mittel"), (3, "Stark")],
                    "Glättung",
                    Some("Glättet durchgezogene Linien nach dem Abheben. Bei Linienmustern bleiben die Abstände wie beim Zeichnen."),
                );
                c.preview(Anim::Smoothing(s.smoothing_level()));
                let mut predict = s.pen_prediction_enabled();
                c.switch(
                    &mut predict,
                    "Stiftvorhersage",
                    Some(
                        "Zeichnet ein kurzes Stück voraus, damit die Linie dem Stift näher folgt.",
                    ),
                );
                if predict != s.pen_prediction_enabled() {
                    s.pen_prediction = Some(predict);
                }
                let mut ms = s.pen_prediction_ms.clamp(10, 80);
                if predict {
                    c.row(
                        "Vorhersagezeit",
                        Some(
                            "Höchstens so weit voraus; weniger wirkt ruhiger, mehr näher am Stift.",
                        ),
                        |ui| {
                            ui.add(
                                egui::Slider::new(&mut ms, 10..=80)
                                    .step_by(5.0)
                                    .suffix(" ms"),
                            );
                        },
                    );
                    if ms != s.pen_prediction_ms.clamp(10, 80) {
                        s.pen_prediction_ms = ms;
                    }
                }
                c.preview(Anim::Prediction(predict.then_some(ms)));
                // Frame presentation belongs to the writing feel (user wish 2026-12-01); desktop only, the browser and
                // the new Android app do not choose the present mode themselves.
                if !info.browser && !cfg!(target_os = "android") {
                    let mut mode = match s.present_mode.as_str() {
                        "mailbox" | "vsync" => s.present_mode.clone(),
                        _ => String::new(),
                    };
                    c.choice(
                        &mut mode,
                        &[
                            (String::new(), "Schnellste"),
                            ("mailbox".to_string(), "Ohne Reissen"),
                            ("vsync".to_string(), "Bildsynchronisierung"),
                        ],
                        "Bildwechsel (gilt nach Neustart)",
                        Some("Schnellste: geringster Rückstand des Strichs. Ohne Reissen: kein Tearing, das neueste Bild gewinnt, kaum langsamer; hilft, wenn im Vollbild kurz schwarze Bilder erscheinen. Bildsynchronisierung: jedes Bild wartet auf den Bildschirm, der Strich hängt bis zu ein Bild weiter hinterher."),
                    );
                    if mode != s.present_mode {
                        s.present_mode = mode;
                    }
                }
                // Flatpak: the sandbox cannot read the pen device directly, so the pen path is a bit longer. Only a
                // hint row; nothing is measured or drawn per frame.
                if run_in_flatpak() {
                    c.row(
                        "Kritzel läuft als Flatpak",
                        Some(
                            "Die Sandbox sperrt den direkten Zugriff auf den Stift, deshalb folgt der Strich dem Stift etwas später. Für die schnellste Schrift Kritzel aus dem AUR (Arch, CachyOS, Manjaro) oder als Programm aus dem Download installieren.",
                        ),
                        |_| {},
                    );
                }
            });
            card(ui, "Stifteffekte", th, result, |c| {
                c.choice(
                    &mut s.ink_style,
                    &[
                        ("off".to_string(), "Aus"),
                        ("subtle".to_string(), "Dezent"),
                        ("strong".to_string(), "Kräftig"),
                    ],
                    "Tintenfluss und Körnung",
                    Some(
                        "Füller: langsam breiter und satter, schnell schlanker, mit Tintenpunkt am Anfang. Bleistift: feine Körnung, bei leichtem Druck stärker. Kugelschreiber und Textmarker bleiben glatt. Die Datei ändert sich nicht.",
                    ),
                );
                let level = match s.ink_style.as_str() {
                    "off" => 0,
                    "strong" => 2,
                    _ => 1,
                };
                c.preview(crate::settings_preview::Anim::InkStyle(level));
                c.switch(
                    &mut s.ink_end_dot,
                    "Füller: Tintenpunkt am Strichende",
                    Some(
                        "Beim Abheben wird das Ende des Füllerstrichs kurz etwas dicker, wie wenn Tinte stehen bleibt. Aus: das Ende bleibt, wie es beim Schreiben aussah.",
                    ),
                );
            });
            card(ui, "Schwebender Stift", th, result, |c| {
                // Three switches side by side, each with a small picture of what it does (user wish 2026-12-11).
                let opacity = f32::from(s.hover_opacity.clamp(15, 100)) / 100.0;
                let hover_style = s.hover_style.clone();
                c.block(|ui| {
                    use crate::settings_preview::{SwitchTile, TilePic, switch_tiles};
                    switch_tiles(
                        ui,
                        th,
                        &mut [
                            SwitchTile {
                                value: &mut s.hover_marker,
                                title: "Werkzeugsymbol an der Stiftspitze",
                                note: "",
                                help: "Zeigt beim Schweben ein kleines, halbdurchsichtiges Symbol von Stift, Radierer oder Lasso.",
                                pic: TilePic::ToolIcon,
                            },
                            SwitchTile {
                                value: &mut s.hover_dot,
                                title: "Tintenpunkt unter dem Stift",
                                note: "",
                                help: "Ein kleiner Ring zeigt beim Schweben, wo und wie dick der Strich beginnt.",
                                pic: TilePic::InkDot(crate::editor::HoverStyle::from_setting(
                                    &hover_style,
                                )),
                            },
                            SwitchTile {
                                value: &mut s.hold_animation,
                                title: "Halte-Animation",
                                note: "",
                                help: "Beim Stillhalten des Stifts füllt sich an der Spitze ein kleiner Kreis, bis die Form oder das Stiftrad erscheint. Aus: Halten wirkt gleich, nur ohne Kreis.",
                                pic: TilePic::HoldRing,
                            },
                        ],
                        opacity,
                    );
                });
                if s.hover_dot {
                    c.choice(
                        &mut s.hover_style,
                        &[
                            ("ring".to_string(), "Ring"),
                            ("dot".to_string(), "Punkt"),
                            ("cross".to_string(), "Fadenkreuz"),
                        ],
                        "Form des Tintenpunkts",
                        Some("Ring: zeigt auch die Strichbreite. Punkt: nur ein kleiner Punkt an der Spitze. Fadenkreuz: dünne Linien zum genauen Zielen."),
                    );
                }
                if s.hover_marker || s.hover_dot {
                    let mut pct = s.hover_opacity.clamp(15, 100);
                    c.row(
                        "Deckkraft",
                        Some("Wie deutlich Symbol und Tintenpunkt beim Schweben sichtbar sind."),
                        |ui| {
                            ui.add(
                                egui::Slider::new(&mut pct, 15..=100)
                                    .step_by(5.0)
                                    .suffix(" %"),
                            );
                        },
                    );
                    if pct != s.hover_opacity.clamp(15, 100) {
                        s.hover_opacity = pct;
                    }
                }
            });
            // Switch left, its hold time right (user wish 2026-12-11).
            // Laser pointer: trail or dot and its color (GitHub #2), also for the Ribbon view, whose laser button has
            // no options row.
            card(ui, "Laserpointer", th, result, |c| {
                c.switch(
                    &mut s.laser_line,
                    "Spur als Linie",
                    Some("Aus: nur ein Punkt folgt dem Stift."),
                );
                let current = s.laser_color;
                c.row("Farbe des Laserpointers", None, |ui| {
                    // The control area lays out right to left.
                    for &rgb in kritzel_core::settings::LASER_COLORS.iter().rev() {
                        if crate::widgets::color_swatch(ui, th, 0xFF00_0000 | rgb, rgb == current)
                            .clicked()
                        {
                            s.laser_color = rgb;
                        }
                    }
                });
            });
            card(ui, "Stiftrad", th, result, |c| {
                c.switch(
                    &mut s.pen_wheel,
                    "Stiftrad beim Halten",
                    Some(
                        "Den Stift auf einer Stelle ruhig halten: Ein Ring mit den Stiften des aktiven Favoriten-Sets öffnet sich. Zu einem Stift gleiten und abheben wählt ihn, in der Mitte abheben schließt den Ring.",
                    ),
                );
                // The animation on the left, the hold time on the right (user wish 2026-12-11).
                c.preview_beside(
                    Anim::PenWheel(s.pen_wheel),
                    s.pen_wheel,
                    "Haltezeit",
                    Some("Immer etwas länger als bei „Form beim Halten“. Lang hilft, wenn der Ring versehentlich aufgeht."),
                    |ui| {
                        segmented(
                            ui,
                            th,
                            &mut s.pen_wheel_delay,
                            &[(600, "Kurz"), (800, "Normal"), (1100, "Lang")],
                        );
                    },
                );
            });
            // The modes of the first bar's "Modi" button together (user wish 2026-12-01).
            card(ui, "Modi", th, result, |c| {
                c.switch(
                    &mut s.shape_recognition,
                    "Form beim Halten",
                    Some("Linien, Pfeile, Kreise, Winkel und ganze Sinus- oder Kosinuswellen werden glatt, wenn der Stift am Strichende kurz stillhält. Die Form lässt sich danach ziehen und drehen."),
                );
                c.preview_beside(
                    Anim::DrawHold(s.shape_recognition),
                    s.shape_recognition,
                    "Haltezeit",
                    Some("Lang hilft, wenn beim Schreiben versehentlich Formen entstehen."),
                    |ui| {
                        segmented(
                            ui,
                            th,
                            &mut s.hold_delay,
                            &[(250, "Kurz"), (380, "Normal"), (600, "Lang")],
                        );
                    },
                );
                c.choice(
                    &mut s.shape_sketch,
                    &[(0, "Glatt"), (1, "Handgezeichnet"), (2, "Skizze")],
                    "Aussehen der Formen",
                    Some("Wie neue Formen aus dem Halten und dem Formen-Werkzeug aussehen: glatt oder wie von Hand gezeichnet (ähnlich Excalidraw). Ausgewählte Formen schaltest du in der Auswahlleiste um."),
                );
                shape_color_rows(c, &mut s.shape_colors);
                // The other modes as picture tiles; the animation below shows the tile under the pointer or the one
                // switched last (user wish 2026-12-11).
                let shown_id = egui::Id::unique("settings_modes_preview");
                let mut shown = 1;
                c.block(|ui| {
                    use crate::settings_preview::{SwitchTile, TilePic, switch_tiles};
                    shown = ui.data(|d| d.get_temp(shown_id)).unwrap_or(1);
                    let out = switch_tiles(
                        ui,
                        th,
                        &mut [
                            SwitchTile {
                                value: &mut s.scribble_erase,
                                title: "Kritzeln zum Radieren",
                                note: "Über Tinte kritzeln radiert sie.",
                                help: "Mehrmals eng über bestehende Tinte oder Formen kritzeln radiert sie direkt aus (mit „Handschrift behalten“ zum Rückgängigmachen).",
                                pic: TilePic::Scribble,
                            },
                            SwitchTile {
                                value: &mut s.math_mode,
                                title: "Mathe-Modus",
                                note: "Brüche und Wurzeln werden sauber.",
                                help: "Bruchstriche, Wurzeln und doppelte Unterstreichungen werden nach dem Strich sauber angepasst. Zeichnen und Halten ist dann aus.",
                                pic: TilePic::Math,
                            },
                            SwitchTile {
                                value: &mut s.schematic_mode,
                                title: "Schaltplan-Modus",
                                note: "Striche werden rechtwinklige Leitungen.",
                                help: "Striche, die an einem Anschluss oder einer Leitung beginnen, werden beim Abheben zu rechtwinkligen Leitungen. Verschobene Bauteile nehmen ihre Leitungen mit; alles andere bleibt Handschrift. Der Modus funktioniert auch ohne Magnet und ohne Raster und ändert diese Einstellungen nicht.",
                                pic: TilePic::Schematic,
                            },
                            SwitchTile {
                                value: &mut s.stylus_only,
                                title: "Nur der Stift zeichnet",
                                note: "Finger verschieben nur die Seite.",
                                help: "Finger verschieben und zoomen die Ansicht.",
                                pic: TilePic::StylusOnly,
                            },
                        ],
                        1.0,
                    );
                    if let Some(i) = out.changed.or(out.hovered) {
                        shown = i;
                        ui.data_mut(|d| d.insert_temp(shown_id, i));
                    }
                });
                c.preview(match shown {
                    0 => Anim::ScribbleErase(s.scribble_erase),
                    1 => Anim::Math(s.math_mode),
                    2 => Anim::Schematic(s.schematic_mode),
                    _ => Anim::StylusOnly(s.stylus_only),
                });
                if s.scribble_erase {
                    c.row(
                        "Auslösen beim Kritzeln",
                        Some("Wie schnell Kritzeln radiert. „Sehr früh“ greift schon nach kurzem Durchstreichen."),
                        |ui| {
                            if cfg!(target_os = "android") {
                                // Keep each option tall enough to tap on the tablet.
                                ui.spacing_mut().interact_size.y = 52.;
                            }
                            segmented(
                                ui,
                                th,
                                &mut s.scribble_erase_turns,
                                &[(2, "Sehr früh"), (3, "Früh"), (4, "Normal"), (5, "Streng")],
                            );
                        },
                    );
                }
            });
            card(ui, "Kurze Hinweise", th, result, |c| {
                c.switch(
                    &mut s.chart_suggestions,
                    "Koordinatensystem vorschlagen",
                    Some("Nach Sinus, Rechtecksignal oder Achsenkreuz vier Sekunden lang eine Umwandlung anbieten."),
                );
                c.switch(
                    &mut s.angle_suggestions,
                    "Winkelbeschriftung vorschlagen",
                    Some("Nach dem Halten eines Winkels zwei Sekunden lang die Beschriftung anbieten."),
                );
                c.switch(
                    &mut s.chart_formulas,
                    "Formeln automatisch zeigen",
                    Some("Kurven und ausgemalte Flächen schreiben ihre Formel neben das Diagramm. Aus: nur zeichnen, Formeln über ƒ(x) in der Leiste."),
                );
                c.switch(
                    &mut s.chart_print,
                    "Diagramme in Druckschrift",
                    Some("Zahlen und Formeln neuer Diagramme stehen in Druckschrift statt in Handschrift. Jedes Diagramm lässt sich mit „Aa“ in der Leiste umschalten."),
                );
            });
            let mut open_digit_rec = false;
            card(ui, "Koordinatensysteme", th, result, |c| {
                let has_own = !s.glyph_json.trim().is_empty() && s.glyph_json.trim() != "{}";
                let mut clear_own = false;
                c.row(
                    "Handschrift für Achsen und Formeln",
                    Some(if has_own {
                        "Deine Zeichen sind gespeichert. Du kannst jedes einzeln ersetzen."
                    } else {
                        "Ziffern, Buchstaben und mathematische Zeichen selbst schreiben."
                    }),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if crate::widgets::button(
                                ui,
                                th,
                                icons,
                                crate::widgets::Kind::Secondary,
                                Some("mi_Draw"),
                                if has_own {
                                    "Bearbeiten …"
                                } else {
                                    "Aufnehmen …"
                                },
                                true,
                            )
                            .clicked()
                            {
                                open_digit_rec = true;
                            }
                            if has_own && crate::widgets::chip(ui, th, false, "Standard").clicked()
                            {
                                clear_own = true;
                            }
                        });
                    },
                );
                if clear_own {
                    s.glyph_json.clear();
                }
            });
            if open_digit_rec {
                result.open_digit_recording = true;
            }
            // Everything about snapping in one card: the magnet, its parts as picture tiles (greyed out while the magnet
            // is off), guide lines, grid and catch radius (user wish 2026-12-11).
            card(ui, "Einrasten", th, result, |c| {
                c.switch(
                    &mut s.snap_enabled,
                    "Einrasten (Magnet)",
                    Some("Linien, Formen und Auswahlen rasten ein. Aus: alles ganz frei. Auch über den Magnet in der Werkzeugzeile."),
                );
                let magnet = s.snap_enabled;
                c.block(|ui| {
                    use crate::settings_preview::{SwitchTile, TilePic, switch_tiles};
                    ui.add_enabled_ui(magnet, |ui| {
                        switch_tiles(
                            ui,
                            th,
                            &mut [
                                SwitchTile {
                                    value: &mut s.snap_angle,
                                    title: "Winkel (45°)",
                                    note: "Linien in 45°-, das Lineal in 15°-Schritten.",
                                    help: "Teil des Magnets: Linien rasten in 45°-Schritten ein, gehaltene Linien ebenso, das Lineal in 15°-Schritten. Nur wirksam, wenn der Magnet an ist.",
                                    pic: TilePic::SnapAngle,
                                },
                                SwitchTile {
                                    value: &mut s.snap_objects,
                                    title: "An Objekten",
                                    note: "Ecken, Kanten und Anschlüsse.",
                                    help: "Teil des Magnets: Formen und Linien rasten an Anschlusspunkten, Ecken und Kanten anderer Objekte ein, mit Führungslinien und gleichen Abständen. Nur wirksam, wenn der Magnet an ist.",
                                    pic: TilePic::SnapObjects,
                                },
                                SwitchTile {
                                    value: &mut s.snap_resize,
                                    title: "Beim Vergrössern",
                                    note: "Die gezogene Ecke rastet aufs Raster.",
                                    help: "Teil des Magnets: Beim Ziehen an den Griffen einer Auswahl bleibt die gegenüberliegende Ecke stehen, und die gezogene Ecke rastet aufs Raster ein. Nur wirksam, wenn der Magnet an ist.",
                                    pic: TilePic::SnapResize,
                                },
                                SwitchTile {
                                    value: &mut s.snap_line_grid,
                                    title: "Raster auf Linien",
                                    note: "Linienenden rasten am Raster ein.",
                                    help: "Ein Linienende, das sich an eine andere Linie hängt, rastet dort ein, wo sie das Raster trifft. Braucht Magnet und ein Raster (unten).",
                                    pic: TilePic::SnapLineGrid,
                                },
                            ],
                            1.0,
                        );
                    });
                });
                c.stacked(
                    "Führungslinien beim Ausrichten",
                    Some("Gestrichelte Linien, wenn eine verschobene Auswahl an anderen Objekten einrastet: an Kanten und Mitten, nur Mitte auf Mitte oder keine."),
                    |ui| {
                        ui.add_enabled_ui(magnet, |ui| {
                            crate::settings_preview::tiles_wide(
                                ui,
                                th,
                                &mut s.snap_guides,
                                &[
                                    (0u8, "Alle", crate::settings_preview::Mock::GuidesAll),
                                    (1, "Mitten", crate::settings_preview::Mock::GuidesCenters),
                                    (2, "Aus", crate::settings_preview::Mock::GuidesOff),
                                ],
                                64.,
                            );
                        });
                    },
                );
                c.choice(
                    &mut s.snap_grid,
                    &[
                        (0.0, "Aus"),
                        (kritzel_core::snap::GRID_LIKE_PAPER, "Wie Papier"),
                        (5.0, "5"),
                        (10.0, "10"),
                        (20.0, "20"),
                        (25.0, "25"),
                    ],
                    "Raster",
                    Some("Wo nichts anderes in der Nähe ist, rastet alles am Raster ein. „Wie Papier“: auf den Karos oder Punkten der Seite. Zahlen: Seitenpunkte (14,2 = 5 mm)."),
                );
                let mut radius = s.snap_radius.clamp(4., 40.);
                c.row(
                    "Fangradius",
                    Some("Wie nah ein Punkt oder eine Kante sein muss, damit es einrastet (Bildschirmpunkte)."),
                    |ui| {
                        ui.add(egui::Slider::new(&mut radius, 4.0..=40.0).show_value(true));
                    },
                );
                if radius != s.snap_radius.clamp(4., 40.) {
                    s.snap_radius = radius;
                }
            });
            card(ui, "Auswahl", th, result, |c| {
                c.choice(
                    &mut s.lasso_mode,
                    &[
                        ("whole".to_string(), "Ganz"),
                        ("half".to_string(), "Zur Hälfte"),
                        ("partly".to_string(), "Berührt"),
                    ],
                    "Lasso wählt aus",
                    Some("Ganz: alles muss im Lasso liegen. Zur Hälfte: wie bei Android. Berührt: ein Teil genügt."),
                );
                let lasso = match s.lasso_mode.as_str() {
                    "whole" => 0,
                    "partly" => 2,
                    _ => 1,
                };
                c.preview(Anim::Lasso(lasso));
                c.row(
                    "Handschrift ausrichten",
                    Some("Wähle mit dem Lasso nur Handschrift aus und tippe in der Auswahlleiste auf „Handschrift ausrichten“."),
                    |_| {},
                );
            });
            card(ui, "Neue Textfelder", th, result, |c| {
                text_defaults_card(c, s, th);
            });
            card(ui, "Radierer", th, result, |c| {
                // Mode and size in one row (user wish 2026-12-11).
                let mut radius = s.eraser_radius.clamp(3., 40.);
                let mut mode = s.eraser_mode();
                let modes = crate::editor::ERASER_MODES
                    .map(|mode| (mode, crate::editor::eraser_mode_short_label(mode)));
                c.pair(
                    "Modus",
                    |ui| {
                        if cfg!(any(target_os = "android", target_os = "ios")) {
                            ui.spacing_mut().interact_size.y = 52.0;
                        }
                        segmented(ui, th, &mut mode, &modes);
                    },
                    "Grösse",
                    |ui| {
                        ui.add(egui::Slider::new(&mut radius, 3.0..=40.0).show_value(true));
                    },
                );
                if mode != s.eraser_mode() {
                    s.set_eraser_mode(mode);
                }
                if radius != s.eraser_radius.clamp(3., 40.) {
                    s.eraser_radius = radius;
                }
                c.switch(
                    &mut s.eraser_speed_grow,
                    "Wächst beim schnellen Radieren",
                    None,
                );
                c.preview(Anim::EraserGrow(s.eraser_speed_grow));
                c.switch(
                    &mut s.eraser_erases_text,
                    "Radiert Textfelder",
                    Some(
                        "Aus: Textfelder bleiben stehen und lassen sich über die Auswahl löschen.",
                    ),
                );
            });
        }
        // ---------------- Pages and notebooks
        3 => {
            card(ui, "Seiten", th, result, |c| {
                if info.view.as_ref().is_none_or(|view| view.can_scroll_pages) {
                    use crate::settings_preview::{Mock, tiles};
                    let mut view = s.page_view.clone();
                    c.stacked(
                        "Papierseiten",
                        Some("Einzeln blättern wie in einem Heft oder alle Seiten fortlaufend untereinander scrollen."),
                        |ui| {
                            tiles(
                                ui,
                                th,
                                &mut view,
                                &[
                                    ("flip".to_string(), "Blättern", Mock::Flip),
                                    ("scroll".to_string(), "Scrollen", Mock::Scroll),
                                ],
                            );
                        },
                    );
                    s.page_view = view;
                    c.preview(crate::settings_preview::Anim::PageView(
                        s.page_view == "scroll",
                    ));
                }
                c.switch(&mut s.show_comments, "Kommentare anzeigen", None);
                c.switch(
                    &mut s.comment_margin,
                    "Kommentare neben der Seite am Rand zeigen",
                    Some("Karten mit Text und Handschrift rechts neben der Seite, mit Verbindungslinie zum Symbol."),
                );
                c.switch(
                    &mut s.lock_badge,
                    "Schloss an gesperrten Objekten immer zeigen",
                    Some("Ein kleines, blasses Schloss oben rechts an gesperrten Bildern und Objekten, sonst nur beim Zeigen und Auswählen."),
                );
                c.switch(
                    &mut s.pdf_read_only,
                    "Daneben geöffnete PDFs schreibgeschützt",
                    Some("Nur ansehen, Text markieren und Ausschnitte kopieren. Oben in der PDF umschaltbar."),
                );
                c.switch(
                    &mut s.mouse_selects_pdf_text,
                    "Maus markiert PDF-Text",
                    Some("Mit der Maus auf PDF-Text klicken und ziehen markiert ihn wie in einem PDF-Programm, ohne erst „Text markieren“ zu wählen. Der Stift schreibt weiter. Nur solange „Nur der Stift zeichnet“ an ist; sonst zeichnet die Maus."),
                );
            });
            canvas_settings(ui, s, info, th, result);
            card(ui, "Schnelle Notiz", th, result, |c| {
                c.switch(
                    &mut s.quick_pen_button,
                    "Stifttaste in der Bibliothek",
                    Some("Öffnet dort eine schnelle Notiz, im Heft behält die Taste ihre Aufgabe."),
                );
                c.switch(
                    &mut s.quick_hint,
                    "Hinweis bei vielen schnellen Notizen",
                    Some("Mehr als 5 unsortierte Notizen: ein leiser Hinweis, höchstens einmal am Tag."),
                );
                let mut template = s.quick_template.clone();
                c.choice(
                    &mut template,
                    &[
                        ("BLANK".to_string(), "Leer"),
                        ("LINED".to_string(), "Liniert"),
                        ("GRID".to_string(), "Kariert"),
                        ("DOTS".to_string(), "Gepunktet"),
                    ],
                    "Hintergrund",
                    None,
                );
                s.quick_template = template;
                let mut format = s.quick_format.clone();
                c.choice(
                    &mut format,
                    &[
                        ("A4_P".to_string(), "A4 hoch"),
                        ("A4_L".to_string(), "A4 quer"),
                        ("A5_P".to_string(), "A5 hoch"),
                        ("A5_L".to_string(), "A5 quer"),
                    ],
                    "Format",
                    None,
                );
                s.quick_format = format;
            });
        }
        // ---------------- Colors
        4 => {
            palette_section(ui, s, &mut state.palette, th, icons, result);
            // The favorites set as a file (moved here from "Stift und Tasten", user wish 2026-12-01).
            let (mut look_import, mut look_export, mut look_error) = (false, None, None);
            card(ui, "Stiftlooks teilen", th, result, |c| {
                let (mut import, mut export) = (false, false);
                c.row(
                    "Favoriten-Set",
                    Some("Das aktuelle Set als kleine Datei weitergeben (.kritzel-pens) oder Stifte aus einer Datei anhängen. Es wird nichts ausgeführt; Doppelte und alles über 16 Stifte werden übersprungen."),
                    |ui| {
                        export = ui.button(crate::i18n::t("Exportieren …")).clicked();
                        import = ui.button(crate::i18n::t("Importieren …")).clicked();
                    },
                );
                look_import |= import;
                if export {
                    match s.export_looks() {
                        Ok(json) => {
                            look_export =
                                Some((crate::i18n::t("Stiftlooks.kritzel-pens").to_string(), json))
                        }
                        Err(error) => look_error = Some(error),
                    }
                }
            });
            result.import_looks |= look_import;
            if look_export.is_some() {
                result.export_looks = look_export;
            }
            if look_error.is_some() {
                result.error = look_error;
            }
        }
        // ---------------- Storage and backup
        5 => {
            if info.browser {
                let mut pick = false;
                let mut export = false;
                card(ui, "Browserspeicher", th, result, |c| {
                    c.row(
                        "Hefte im Browser",
                        Some("Bleiben lokal in diesem Browser. Grosse Hefte regelmässig exportieren."),
                        |ui| {
                            export = ui.button(crate::i18n::t("Heft exportieren")).clicked();
                            pick = ui.button(crate::i18n::t("Heft öffnen …")).clicked();
                        },
                    );
                });
                result.pick_root = pick;
                result.export = export;
            } else {
                let mut pick = false;
                let mut locations = false;
                card(ui, "Ablage", th, result, |c| {
                    c.row("Kritzel-Ordner", Some(&info.root), |ui| {
                        pick = ui.button(crate::i18n::t("Ordner wählen …")).clicked();
                    });
                    c.row(
                        "Fächer und Ablagen",
                        Some("Jedes Fach verweist auf einen eigenen Ordner mit Unterordner für Hefte."),
                        |ui| {
                            locations = ui.button(crate::i18n::t("Ablagen verwalten …")).clicked();
                        },
                    );
                    let invalid = kritzel_core::notebook_locations::validate_subdirectory(
                        s.notebook_subfolder.trim(),
                    )
                    .err();
                    c.row(
                        "Unterordner für neue Fächer",
                        Some(invalid.as_deref().unwrap_or(
                            "Wird im gewählten Fachordner angelegt und nimmt die Hefte auf, z. B. 00_Kritzel.",
                        )),
                        |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut s.notebook_subfolder)
                                    .hint_text(crate::i18n::t("00_Kritzel"))
                                    .desired_width(160.),
                            );
                        },
                    );
                    c.switch(
                        &mut s.file_names_from_titles,
                        "Dateien wie das Heft benennen",
                        Some("In Fachablagen heisst die Datei wie das Heft, z. B. Serie 3.kritzel, auch nach dem Umbenennen. Der bisherige Kritzel-Ordner behält die Kennung, damit Android ihn weiter abgleicht."),
                    );
                });
                let mut open_cloud = false;
                let (mut git_sync, mut git_clone) = (false, false);
                card(ui, "Sicherung und Cloud", th, result, |c| {
                    // Set up here and in the library (user wish 2026-12-12: only the cloud symbol of the library led
                    // there, nobody looks for it in the library).
                    let status = info.cloud.map_or_else(
                        || crate::i18n::t("Nicht verbunden").to_string(),
                        |name| crate::i18n::trs(format!("Verbunden mit {name}")),
                    );
                    c.row(
                        "Cloud-Abgleich",
                        Some(&format!(
                            "{status}. {}",
                            crate::i18n::t("Mit OneDrive oder Nextcloud: Anmelden, Abgleich und Konflikte. Auch über das Wolkensymbol in der Bibliothek.")
                        )),
                        |ui| {
                            open_cloud = crate::widgets::button(
                                ui,
                                th,
                                icons,
                                crate::widgets::Kind::Secondary,
                                Some("a_cloud"),
                                if info.cloud.is_some() { "Verwalten …" } else { "Einrichten …" },
                                true,
                            )
                            .clicked();
                        },
                    );
                    if let Some(git) = &info.git {
                        // Git needs no command line (user question 2026-12-13): a repository around the notebook
                        // folder is found by itself, and "Einrichten …" creates one or clones one.
                        let detail = match git {
                            Some(root) => crate::i18n::trs(format!(
                                "Erkannt: Die Hefte liegen im Git-Repository {root}. Beim Schließen eines Heftes speichert Kritzel die Änderungen, holt und lädt hoch; ein Heft, das auf beiden Seiten geändert wurde, wird Strich für Strich zusammengeführt."
                            )),
                            None => crate::i18n::t("Kein Repository gefunden. Liegt der Ordner der Hefte in einem Git-Repository, erkennt Kritzel es von selbst. Sonst hier einrichten oder ein vorhandenes klonen.").to_string(),
                        };
                        c.row("Git-Repository", Some(&detail), |ui| {
                            let kind = crate::widgets::Kind::Secondary;
                            if git.is_some() {
                                git_sync = crate::widgets::button(
                                    ui,
                                    th,
                                    icons,
                                    kind,
                                    Some("r_sync"),
                                    "Jetzt abgleichen",
                                    true,
                                )
                                .clicked();
                            }
                            let label = if git.is_some() {
                                "Klonen …"
                            } else {
                                "Einrichten …"
                            };
                            git_clone =
                                crate::widgets::button(ui, th, icons, kind, None, label, true)
                                    .clicked();
                        });
                    }
                    c.row(
                        "Fertige PDFs in der Cloud",
                        Some("Mit Ordnern: wie in Android Alt Kritzel/<Fach>/<Titel>.pdf. Flach: alle direkt in „Kritzel“. Nur Hefte ohne PDF-Hintergrund oder Endlosfläche; die übrigen behalten ihre PDF aus Android Alt."),
                        |ui| {
                            segmented(
                                ui,
                                th,
                                &mut s.one_drive_pdf_mode,
                                &[
                                    ("off".to_string(), "Aus"),
                                    ("flat".to_string(), "Flach"),
                                    ("tree".to_string(), "Mit Ordnern"),
                                ],
                            );
                        },
                    );
                    c.switch(
                        &mut s.backup_to_cloud,
                        "Sicherung wöchentlich in die Cloud legen",
                        Some("Ein ZIP aller Hefte im Ordner unten (die letzten drei bleiben). Das ist viel Datenmenge: bei vielen Heften mehrere hundert MB."),
                    );
                    if s.backup_to_cloud {
                        let folder = kritzel_core::sync_all::backup_dir(&s.cloud_backup_folder);
                        c.row(
                            "Ordner für die Sicherung",
                            Some(match &folder {
                                Ok(_) => "Vom obersten Ordner der Cloud aus, z. B. Backups/Kritzel. Leer: Kritzel/_backup. Andere Dateien in diesem Ordner fasst Kritzel nicht an.",
                                Err(error) => error,
                            }),
                            |ui| {
                                crate::widgets::text_field(
                                    ui,
                                    th,
                                    &mut s.cloud_backup_folder,
                                    kritzel_core::sync_all::BACKUP_DIR,
                                    200.0,
                                );
                            },
                        );
                    }
                    c.switch(
                        &mut s.one_drive_pdf_always,
                        "PDFs bei jedem Hochladen aktualisieren",
                        Some("Aus: nur erzeugen, wenn es für das Heft noch keine PDF gibt."),
                    );
                });
                result.pick_root = pick;
                result.open_locations = locations;
                result.open_cloud = open_cloud;
                result.git_sync = git_sync;
                result.git_clone = git_clone;
            }
            let (mut import, mut export) = (false, false);
            card(ui, "Einstellungen übertragen", th, result, |c| {
                c.row(
                    "Alle Einstellungen",
                    Some("Als kleine Datei sichern, etwa vor dem Neuinstallieren, oder auf ein anderes Gerät mitnehmen. Geöffnete Tabs, Ordner und Konten bleiben auf jedem Gerät, wie sie sind."),
                    |ui| {
                        let kind = crate::widgets::Kind::Secondary;
                        export = crate::widgets::button(ui, th, icons, kind, None, "Exportieren …", true)
                            .clicked();
                        import = crate::widgets::button(ui, th, icons, kind, None, "Importieren …", true)
                            .clicked();
                    },
                );
            });
            result.import_settings |= import;
            if export {
                match s.export_json() {
                    Ok(json) => {
                        result.export_settings = Some((
                            crate::i18n::t("Kritzel-Einstellungen.kritzel-settings").to_string(),
                            json,
                        ));
                    }
                    Err(error) => result.error = Some(error),
                }
            }
        }
        // ---------------- Help
        _ => {
            let mut report = false;
            card(ui, "Hilfe", th, result, |c| {
                c.row(
                    "Fehler melden",
                    Some("Auf GitHub, mit kurzer Beschreibung und wenn möglich Bild."),
                    |ui| {
                        let kind = crate::widgets::Kind::Secondary;
                        report =
                            crate::widgets::button(ui, th, icons, kind, None, "Issue öffnen", true)
                                .clicked();
                    },
                );
                if let Some(path) = &info.crash_log {
                    c.row("Absturzprotokoll", Some(path), |_| {});
                }
                c.row("Version", Some(env!("KRITZEL_VERSION")), |_| {});
            });
            card(ui, "Diagnose", th, result, |c| {
                c.switch(
                    &mut s.show_perf,
                    "Leistungsanzeige",
                    Some("Bilder pro Sekunde und Zeichenzeit im Editor (F12)."),
                );
            });
            // Through the host, not egui's hyperlink: the desktop host does not act on egui's open-URL output,
            // so the link did nothing.
            if report {
                if let Err(error) = crate::host::open_url(ui.ctx(), REPORT_ISSUE_URL) {
                    result.error = Some(error);
                }
            }
        }
    }
}

/// Where "Fehler melden" leads: GitHub's form for a new issue in Kritzel's repository.
const REPORT_ISSUE_URL: &str = "https://github.com/DukeDuneMessiah/Kritzel/issues/new";

/// Defaults for new text boxes, the same as the "Neue Textfelder" menu of the Goodnotes tool row (user wish
/// 2026-12-01): font, size, color, bold/italic/underline/strikethrough and alignment.
fn text_defaults_card(c: &mut Card, s: &mut Settings, th: &Theme) {
    use kritzel_core::text::format::FontKey;
    let mut font_key = FontKey::parse(&s.text_font).unwrap_or_default();
    c.row(
        "Schrift",
        Some("Vorhandene Felder behalten ihre Schrift."),
        |ui| {
            egui::ComboBox::from_id_salt("settings_text_font")
                .selected_text(crate::i18n::tx(font_key.label()))
                .width(170.)
                .show_ui(ui, |ui| {
                    for f in FontKey::ALL {
                        ui.selectable_value(&mut font_key, f, crate::i18n::tx(f.label()));
                    }
                });
        },
    );
    s.text_font = font_key.key().to_string();
    // The row controls are laid out right to left: added in reverse order so they read left to right.
    c.row("Grösse", Some("4 bis 144 pt"), |ui| {
        if ui.button("+").clicked() {
            s.text_size = (s.text_size + 1.0).min(144.0);
        }
        ui.add(
            egui::DragValue::new(&mut s.text_size)
                .range(4.0..=144.0)
                .speed(0.25)
                .suffix(" pt"),
        );
        if ui.button("−").clicked() {
            s.text_size = (s.text_size - 1.0).max(4.0);
        }
    });
    c.row("Farbe", None, |ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        for color in s.palette_colors().into_iter().rev() {
            let (r, resp) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::click());
            let c32 = Color32::from_rgba_unmultiplied(
                (color >> 16) as u8,
                (color >> 8) as u8,
                color as u8,
                255,
            );
            ui.painter().circle_filled(r.center(), 11., c32);
            ui.painter()
                .circle_stroke(r.center(), 11., Stroke::new(0.5, th.line2));
            let on = (s.text_color as u32 | 0xFF00_0000) == (color | 0xFF00_0000);
            if on {
                ui.painter()
                    .circle_stroke(r.center(), 13.5, Stroke::new(2., th.acc));
            }
            if resp.clicked() {
                s.text_color = color as i32 as i64;
            }
        }
    });
    c.row("Stil und Ausrichtung", None, |ui| {
        // Alignment (drawn like in the tool row): right, center, left.
        for (key, tip) in [
            ("right", "Rechtsbündig"),
            ("center", "Zentriert"),
            ("left", "Linksbündig"),
        ] {
            let on = s.text_align == key || (key == "left" && s.text_align.is_empty());
            let (r, resp) = ui.allocate_exact_size(vec2(38., 32.), egui::Sense::click());
            if on {
                ui.painter().rect_filled(r, CornerRadius::same(8), th.accc);
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(8), th.hover());
            }
            let ink = if on { th.acc } else { th.ink };
            let cx = r.center().x;
            for (k, len) in [(0, 14.0_f32), (1, 9.0), (2, 14.0), (3, 9.0)] {
                let y = r.center().y - 7.0 + k as f32 * 4.7;
                let (a, b) = match key {
                    "left" => (cx - 7.0, cx - 7.0 + len),
                    "center" => (cx - len / 2.0, cx + len / 2.0),
                    _ => (cx + 7.0 - len, cx + 7.0),
                };
                ui.painter()
                    .line_segment([pos2(a, y), pos2(b, y)], Stroke::new(1.6, ink));
            }
            if resp.on_hover_text(crate::i18n::tx(tip)).clicked() {
                s.text_align = key.to_string();
            }
        }
        ui.separator();
        let toggle = |ui: &mut egui::Ui, on: &mut bool, text: egui::RichText, tip: &str| {
            if ui
                .add(egui::Button::selectable(*on, text.size(16.)).min_size(vec2(34., 32.)))
                .on_hover_text(crate::i18n::tx(tip))
                .clicked()
            {
                *on = !*on;
            }
        };
        toggle(
            ui,
            &mut s.text_strike,
            egui::RichText::new("S").strikethrough(),
            "Durchgestrichen",
        );
        toggle(
            ui,
            &mut s.text_underline,
            egui::RichText::new("U").underline(),
            "Unterstrichen",
        );
        toggle(
            ui,
            &mut s.text_italic,
            egui::RichText::new("I").italics(),
            "Kursiv",
        );
        toggle(
            ui,
            &mut s.text_bold,
            egui::RichText::new("B").strong(),
            "Fett",
        );
    });
}

/// "Farben" (colors) page: all palettes to choose from, manage custom palettes (several, import/export as a GIMP
/// palette like Xournal++), mix a color with a hex value. Rules and file format in the core (`kritzel_core::palette`).
fn palette_section(
    ui: &mut egui::Ui,
    s: &mut Settings,
    state: &mut PaletteUi,
    th: &Theme,
    icons: &mut Icons,
    result: &mut PageResult,
) {
    use kritzel_core::palette::{CUSTOM_INDEX, MAX_COLORS, MAX_PALETTES};
    let choices = crate::color_picker::palette_choices(s);
    let customs = s.custom_palettes();
    state.slot = state.slot.min(customs.len() - 1);
    // Choosing a custom palette also edits it below, but only at the moment it is chosen: a chip tapped by hand stays
    // (it used to jump back to the chosen palette after renaming).
    let chosen = s.custom_slot();
    if state.followed != Some(chosen) {
        state.followed = Some(chosen);
        if let Some(slot) = chosen {
            state.slot = slot;
        }
    }
    // One palette for everything, or own ones for pens, marker, text boxes and tape (user wishes 2026-12-11) and
    // folders (user wish 2026-12-10). Switched off, the choices stay stored for the next time.
    card(ui, "Paletten", th, result, |c| {
        let mut separate = s.separate_palettes();
        c.switch(
            &mut separate,
            "Verschiedene Paletten",
            Some("Stifte, Marker, Textfelder, Abdeckband, Ordner und Kommentare bekommen je eine eigene Palette. Aus: Marker, Textfelder und Abdeckband nehmen die Palette der Stifte, Ordner und Kommentare behalten ihre Farben."),
        );
        if separate != s.separate_palettes() {
            s.separate_palettes_on = Some(separate);
        }
        if !separate {
            return;
        }
        let pens = s.palette_colors();
        let folder_colors = kritzel_core::folders::BASE_RGB.to_vec();
        c.row("Stifte", None, |ui| {
            if let Some(Some(index)) = crate::color_picker::palette_picker(
                ui,
                th,
                "pens",
                Some(s.palette_index),
                None,
                &choices,
            ) {
                // The editor below follows in the next frame (`followed`).
                s.palette_index = index;
            }
        });
        c.row("Marker", None, |ui| {
            if let Some(index) = crate::color_picker::palette_picker(
                ui,
                th,
                "marker",
                s.marker_palette_index,
                Some(("Wie Stift", &pens)),
                &choices,
            ) {
                s.marker_palette_index = index;
            }
        });
        c.row(
            "Textfelder",
            Some("Farben beim Schreiben von Text und in der Leiste eines Textfelds."),
            |ui| {
                if let Some(index) = crate::color_picker::palette_picker(
                    ui,
                    th,
                    "text",
                    s.text_palette_index,
                    Some(("Wie Stift", &pens)),
                    &choices,
                ) {
                    s.text_palette_index = index;
                }
            },
        );
        c.row(
            "Abdeckband",
            Some("Farben des Klebebands, mit dem du im Lernmodus abdeckst."),
            |ui| {
                if let Some(index) = crate::color_picker::palette_picker(
                    ui,
                    th,
                    "tape",
                    s.tape_palette_index,
                    Some(("Wie Stift", &pens)),
                    &choices,
                ) {
                    s.tape_palette_index = index;
                }
            },
        );
        c.row(
            "Ordner",
            Some("Nur die Anzeige: Die Ordnerfarben bleiben gespeichert, andere Geräte zeigen ihre eigene Palette."),
            |ui| {
                if let Some(index) = crate::color_picker::palette_picker(
                    ui,
                    th,
                    "folders",
                    s.folder_palette_index,
                    Some(("Ordnerfarben (Standard)", &folder_colors)),
                    &choices,
                ) {
                    s.folder_palette_index = index;
                }
            },
        );
        // Comments (user wish 2026-12-12): everyone starts with the built-in comment colors. Names for colors are
        // given in a comment's color menu, also for the colors of a palette chosen here.
        c.row(
            "Kommentare",
            Some("Farben im Farbmenü eines Kommentars. Benennen kannst du jede Farbe dort, z. B. „Frage“."),
            |ui| {
                if let Some(index) = crate::color_picker::palette_picker(
                    ui,
                    th,
                    "comments",
                    s.comment_palette_index,
                    Some(("Kommentarfarben (Standard)", &kritzel_core::comments::PALETTE)),
                    &choices,
                ) {
                    s.comment_palette_index = index;
                }
            },
        );
    });
    card(ui, "Farbpalette", th, result, |c| {
        c.block(|ui| {
            ui.label(
                egui::RichText::new(
                    crate::i18n::t("Die gewählte Palette erscheint im Stiftmenü, in der Werkzeugzeile und in der Auswahlleiste."),
                )
                .font(font(12.5, W::Regular))
                .color(th.muted),
            );
            ui.add_space(6.);
            let columns = if ui.available_width() >= 620. { 2 } else { 1 };
            for row in choices.chunks(columns) {
                ui.columns(columns, |cols| {
                    for (col, (index, name, colors)) in cols.iter_mut().zip(row) {
                        let selected = if *index >= CUSTOM_INDEX {
                            s.custom_slot() == Some((*index - CUSTOM_INDEX) as usize)
                        } else {
                            s.palette_index == *index
                        };
                        if crate::color_picker::palette_row(col, th, name, colors, selected)
                            .clicked()
                        {
                            s.palette_index = *index;
                        }
                    }
                });
            }
        });
    });
    let slot = state.slot;
    let palette = customs[slot].clone();
    let (mut import_clicked, mut export_file) = (false, None);
    card(ui, "Eigene Paletten", th, result, |c| {
        c.block(|ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, p) in customs.iter().enumerate() {
                    // The typed name is not dropped here: the field loses focus in this frame and applies it to
                    // its own palette below.
                    if chip(ui, th, &p.name, i == slot).clicked() {
                        state.slot = i;
                        state.confirm_delete = None;
                    }
                }
                let full = customs.len() >= MAX_PALETTES;
                if !full && chip(ui, th, "+ Neue Palette", false).clicked() {
                    // A new, still empty palette is only edited here; the pens keep theirs until it is chosen in "Farbpalette".
                    let pens = s.palette_index;
                    if let Some(new) = s.new_custom_palette("Palette", &[]) {
                        s.palette_index = pens;
                        state.slot = new;
                        state.confirm_delete = None;
                    }
                }
            });
        });
        // Name: the field shows the name, Enter or leaving applies it.
        let mut rename = None;
        // A name typed for another palette (the chip changed in between) never shows up here: it is applied to its
        // own palette, as leaving the field would.
        if let Some((of, text)) = state.name.take_if(|(of, _)| *of != slot) {
            s.rename_custom_palette(of, &text);
        }
        c.row("Name", Some("Enter übernimmt den Namen."), |ui| {
            let (of, text) = state
                .name
                .get_or_insert_with(|| (slot, palette.name.clone()));
            let field = ui.add(
                egui::TextEdit::singleline(text)
                    .desired_width(220.)
                    .char_limit(40)
                    .margin(egui::Margin::symmetric(10, 6)),
            );
            if field.lost_focus() {
                rename = Some((*of, text.clone()));
            }
        });
        if let Some((of, text)) = rename {
            s.rename_custom_palette(of, &text);
            state.name = None;
        }
        // Palette colors: tapping selects one and loads it into the color picker, dragging reorders. Changing and
        // removing happen on purpose with the buttons under "Farbe mischen"; the former × on each dot was too easy
        // to hit by accident on the tablet (user wish 2026-12-11).
        let mut load = None;
        let mut dropped = None;
        let colors = palette.argb();
        let full = colors.len() >= MAX_COLORS;
        c.block(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::trs(format!(
                    "{} von {MAX_COLORS} Farben. Antippen wählt die Farbe zum Ändern oder Löschen aus, ziehen ordnet um.",
                    colors.len()
                )))
                .font(font(12.5, W::Regular))
                .color(th.muted),
            );
            ui.add_space(6.);
            if colors.is_empty() {
                ui.label(
                    egui::RichText::new(
                        crate::i18n::t("Noch leer. Unten eine Farbe mischen und hinzufügen oder ihren Punkt hierher ziehen."),
                    )
                    .color(th.muted),
                );
            }
            let dragging = state.drag;
            let mut rects = Vec::with_capacity(colors.len());
            let row = ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6., 6.);
                for (index, color) in colors.iter().copied().enumerate() {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(40., 40.), egui::Sense::click_and_drag());
                    rects.push(rect);
                    let lifted = dragging == Some(ColorDrag::Palette { slot, index });
                    let fill = palette_color(color);
                    // The dragged color stays faded in its place until it is dropped.
                    ui.painter().circle_filled(
                        rect.center(),
                        16.,
                        if lifted { fill.gamma_multiply(0.25) } else { fill },
                    );
                    ui.painter()
                        .circle_stroke(rect.center(), 16., Stroke::new(1., th.line2));
                    if !lifted && state.selected == Some((slot, color)) {
                        ui.painter()
                            .circle_stroke(rect.center(), 19., Stroke::new(2., th.acc));
                    }
                    if response.drag_started() {
                        state.drag = Some(ColorDrag::Palette { slot, index });
                    }
                    if dragging.is_none() {
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        let response = response.on_hover_text(crate::i18n::trs(format!(
                            "{} · antippen: auswählen, ziehen: umordnen",
                            kritzel_core::palette::hex(color)
                        )));
                        if response.clicked() {
                            load = Some(color);
                        }
                    }
                }
                if colors.is_empty() {
                    // Empty palette: room to drop a new color.
                    let (rect, _) = ui.allocate_exact_size(vec2(40., 40.), egui::Sense::hover());
                    ui.painter().circle_stroke(
                        rect.center(),
                        16.,
                        Stroke::new(1., th.line2),
                    );
                }
            });
            #[cfg(test)]
            {
                state.swatches.0.clone_from(&rects);
                state.swatches.2 = None;
            }
            // Dragging: marker between two dots, the color hangs on the pointer; releasing drops it.
            if let Some(drag) = state.drag {
                let area = row.response.rect.expand(14.);
                let pointer = ui.ctx().pointer_latest_pos();
                let target = pointer.and_then(|p| crate::drag_order::drop_in_rows(&rects, area, p)).filter(|(to, _)| match drag {
                    // Dropping at its own place changes nothing.
                    ColorDrag::Palette { index, .. } => *to != index && *to != index + 1,
                    ColorDrag::New(color) => !full || colors.contains(&color),
                });
                if let Some((_, bar)) = target {
                    ui.painter().rect_filled(bar, 2., th.acc);
                }
                let color = match drag {
                    ColorDrag::Palette { index, .. } => colors.get(index).copied(),
                    ColorDrag::New(color) => Some(color),
                };
                if let (Some(p), Some(color)) = (pointer, color) {
                    let ghost = ui.ctx().layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::unique("palette_drag_ghost"),
                    ));
                    // Above the pointer, so the caret (and on the tablet the finger) do not cover it.
                    let at = p + vec2(0., -34.);
                    ghost.circle_filled(at + vec2(0., 3.), 18., Color32::from_black_alpha(50));
                    ghost.circle_filled(at, 16., palette_color(color));
                    ghost.circle_stroke(at, 16., Stroke::new(2., th.surface));
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if !ui.input(|i| i.pointer.primary_down()) {
                    dropped = Some((drag, target.map(|(to, _)| to)));
                    state.drag = None;
                }
            }
        });
        match dropped {
            Some((
                ColorDrag::Palette {
                    slot: from_slot,
                    index,
                },
                Some(to),
            )) if from_slot == slot => {
                let to = if to > index { to - 1 } else { to };
                s.move_custom_color(slot, index, to);
            }
            Some((ColorDrag::New(color), Some(to))) => {
                s.insert_custom_color(slot, to, color);
                state.picker.set_color(color);
            }
            _ => {}
        }
        if let Some(color) = load {
            // Tapping the selected color again deselects it.
            if state.selected == Some((slot, color)) {
                state.selected = None;
            } else {
                state.selected = Some((slot, color));
                state.picker.set_color(color);
            }
        }
        let (mut import, mut export) = (false, false);
        c.row(
            "Datei",
            Some("GIMP-Palette (.gpl) wie in Xournal++, GIMP, Inkscape und Krita. Import legt eine neue Palette an."),
            |ui| {
                export = ui
                    .add_enabled(!palette.colors.is_empty(), egui::Button::new(crate::i18n::t("Exportieren …")))
                    .clicked();
                import = ui
                    .add_enabled(customs.len() < MAX_PALETTES, egui::Button::new(crate::i18n::t("Importieren …")))
                    .clicked();
            },
        );
        import_clicked |= import;
        if export {
            export_file = s.export_gpl(slot);
        }
        let confirm = state.confirm_delete == Some(slot);
        let mut delete = false;
        c.row(
            "Palette löschen",
            Some(if customs.len() == 1 {
                "Die letzte eigene Palette wird nur geleert."
            } else {
                "Entfernt die Palette mit ihren Farben."
            }),
            |ui| {
                let label = if confirm {
                    egui::RichText::new(crate::i18n::t("Wirklich löschen"))
                        .color(Color32::from_rgb(0xE5, 0x38, 0x4D))
                } else {
                    egui::RichText::new(crate::i18n::t("Löschen"))
                };
                delete = ui.button(label).clicked();
            },
        );
        if delete {
            if confirm {
                s.delete_custom_palette(slot);
                state.confirm_delete = None;
                state.name = None;
                state.selected = None;
                state.slot = slot.saturating_sub(1);
                // The chosen palette may have moved up by one: that is no new choice to follow.
                state.followed = Some(s.custom_slot());
            } else {
                state.confirm_delete = Some(slot);
            }
        }
    });
    result.import_palette |= import_clicked;
    if export_file.is_some() {
        result.export_palette = export_file;
    }
    let target = s.custom_palettes()[state.slot.min(s.custom_palettes().len() - 1)].clone();
    card(ui, "Farbe mischen", th, result, |c| {
        c.block(|ui| {
            state.picker.ui(ui, th);
        });
        let colors = target.argb();
        let full = colors.len() >= MAX_COLORS;
        // The tapped color, as long as it is still in the edited palette.
        let selected = state
            .selected
            .filter(|(of, _)| *of == state.slot)
            .and_then(|(_, color)| colors.iter().position(|c| *c == color).map(|i| (i, color)));
        if selected.is_none() {
            state.selected = None;
        }
        let (mut add, mut change, mut delete) = (false, false, false);
        let mut help = if full {
            crate::i18n::trs(format!(
                "„{}“ ist voll ({MAX_COLORS} Farben). Eine Farbe oben antippen, um sie zu ändern oder zu löschen.",
                target.name
            ))
        } else {
            crate::i18n::trs(format!(
                "Fügt die Farbe am Ende von „{}“ an. Oder den Farbpunkt an eine Stelle der Palette oben ziehen.",
                target.name
            ))
        };
        if selected.is_some() {
            help.push(' ');
            help.push_str(crate::i18n::t(
                "„Ändern“ ersetzt die ausgewählte Farbe durch diese, der Papierkorb löscht sie.",
            ));
        }
        let mut lift = None;
        c.row("Zur Palette hinzufügen", Some(&help), |ui| {
            let color = state.picker.color();
            // The dot can be dragged and dropped between two colors of the palette.
            let (dot, response) = ui.allocate_exact_size(vec2(34., 34.), egui::Sense::drag());
            add = ui
                .add_enabled(!full, egui::Button::new(crate::i18n::t("Hinzufügen")))
                .clicked();
            // With a selected color: change it to the mixed one, or delete it on purpose (right to left: the trash
            // ends up leftmost, away from "Hinzufügen").
            if let Some((index, old)) = selected {
                let taken = colors
                    .iter()
                    .enumerate()
                    .any(|(i, c)| i != index && *c == color);
                let change_button = ui
                    .add_enabled(
                        old != color && !taken,
                        egui::Button::new(crate::i18n::t("Ändern")),
                    )
                    .on_hover_text(crate::i18n::t("Die ausgewählte Farbe durch diese ersetzen"))
                    .on_disabled_hover_text(crate::i18n::t(if taken {
                        "Diese Farbe ist schon in der Palette."
                    } else {
                        "Zuerst im Farbwähler eine andere Farbe mischen."
                    }));
                change = change_button.clicked();
                let trash = ui
                    .add(egui::Button::new("").min_size(vec2(36., 0.)))
                    .on_hover_text(crate::i18n::t("Ausgewählte Farbe löschen"));
                icons.paint(
                    ui.painter(),
                    trash.rect.center(),
                    18.,
                    "mi_Delete",
                    Color32::from_rgb(0xE5, 0x38, 0x4D),
                );
                delete = trash.clicked();
                #[cfg(test)]
                {
                    state.swatches.2 = Some((change_button.rect, trash.rect));
                }
            }
            let lifted = state.drag == Some(ColorDrag::New(color));
            let fill = palette_color(color);
            ui.painter().circle_filled(
                dot.center(),
                13.,
                if lifted {
                    fill.gamma_multiply(0.25)
                } else {
                    fill
                },
            );
            ui.painter()
                .circle_stroke(dot.center(), 13., Stroke::new(1., th.line2));
            if response.hovered() && state.drag.is_none() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            let response = response.on_hover_text(crate::i18n::t("In die Palette oben ziehen"));
            if response.drag_started() {
                lift = Some(color);
            }
            #[cfg(test)]
            {
                state.swatches.1 = Some(dot);
            }
        });
        if let Some(color) = lift {
            state.drag = Some(ColorDrag::New(color));
        }
        if add {
            // Only the edited palette gets the color; the pens keep their palette until it is chosen in "Farbpalette".
            let pens = s.palette_index;
            s.add_custom_color_to(state.slot, state.picker.color());
            s.palette_index = pens;
        }
        if let Some((index, _)) = selected {
            let color = state.picker.color();
            if change && s.replace_custom_color(state.slot, index, color) {
                state.selected = Some((state.slot, color | 0xFF00_0000));
            }
            if delete && s.remove_custom_color_from(state.slot, index) {
                state.selected = None;
            }
        }
    });
}

impl App {
    /// Pen looks: fetch the import file and the save location.
    fn poll_look_files(&mut self) {
        if let Some(result) = crate::host::poll_file(&mut self.look_import) {
            match result {
                Ok(Some(file)) => {
                    let text = String::from_utf8_lossy(&file.bytes);
                    match self.cfg.settings.import_looks(&text) {
                        Ok(report) => {
                            let mut message =
                                crate::i18n::trs(format!("{} Stifte übernommen.", report.added));
                            if report.skipped > 0 {
                                message.push(' ');
                                message.push_str(&crate::i18n::trs(format!(
                                    "{} übersprungen (schon vorhanden oder das Set ist voll).",
                                    report.skipped
                                )));
                            }
                            if let Err(error) = self.cfg.save() {
                                message = error;
                            }
                            self.toast(message);
                        }
                        Err(error) => self.toast(error),
                    }
                }
                Ok(None) => {}
                Err(error) => self.toast(error),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((rx, _)) = &self.look_export
            && let Ok(path) = rx.try_recv()
        {
            let (_, text) = self.look_export.take().unwrap();
            if let Some(path) = path {
                let path = if path.extension().is_none() {
                    path.with_extension("kritzel-pens")
                } else {
                    path
                };
                match crate::host::write_linked(&path, text.as_bytes()) {
                    Ok(()) => self.toast(format!("Stiftlooks gespeichert: {}", path.display())),
                    Err(error) => self.toast(format!("Stiftlooks nicht gespeichert: {error}")),
                }
            }
        }
    }

    /// All settings: take over a chosen file, write an export to its save location.
    fn poll_settings_files(&mut self) {
        if let Some(result) = crate::host::poll_file(&mut self.settings_import) {
            match result {
                Ok(Some(file)) => {
                    let before = self.cfg.settings.clone();
                    let text = String::from_utf8_lossy(&file.bytes);
                    match self.cfg.settings.import_json(&text) {
                        Ok(_) => {
                            if self.cfg.settings.language != before.language {
                                crate::i18n::set(crate::i18n::from_setting(
                                    &self.cfg.settings.language,
                                ));
                            }
                            self.apply_prediction();
                            if let Some(ed) = &mut self.editor {
                                ed.apply_settings_options(&before, &self.cfg.settings);
                            }
                            self.show_stats = self.cfg.settings.show_perf;
                            match self.cfg.save() {
                                Ok(()) => self.toast(crate::i18n::t("Einstellungen übernommen.")),
                                Err(error) => self.toast(error),
                            }
                        }
                        Err(error) => self.toast(error),
                    }
                }
                Ok(None) => {}
                Err(error) => self.toast(error),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((rx, _)) = &self.settings_export
            && let Ok(path) = rx.try_recv()
        {
            let (_, text) = self.settings_export.take().unwrap();
            if let Some(path) = path {
                let path = if path.extension().is_none() {
                    path.with_extension("kritzel-settings")
                } else {
                    path
                };
                match crate::host::write_linked(&path, text.as_bytes()) {
                    Ok(()) => self.toast(format!("Einstellungen gespeichert: {}", path.display())),
                    Err(error) => self.toast(format!("Einstellungen nicht gespeichert: {error}")),
                }
            }
        }
    }

    /// Save all settings: on the desktop via the save dialog, in the browser as a download.
    pub(crate) fn export_settings(&mut self, ctx: &egui::Context, name: String, text: String) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.settings_export.is_none() {
            let rx = crate::host::pick_save_path(
                ctx,
                "Einstellungen exportieren",
                name,
                ("Kritzel-Einstellungen", &["kritzel-settings"]),
                None,
            );
            self.settings_export = Some((rx, text));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            if let Err(error) = crate::web::download(text.as_bytes(), &name) {
                self.toast(format!("Einstellungen nicht gespeichert: {error:?}"));
            }
        }
    }

    /// Save pen looks: on the desktop via the save dialog, in the browser as a download.
    pub(crate) fn export_looks(&mut self, ctx: &egui::Context, name: String, text: String) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.look_export.is_none() {
            let rx = crate::host::pick_save_path(
                ctx,
                "Stiftlooks exportieren",
                name,
                ("Stiftlooks", &["kritzel-pens"]),
                None,
            );
            self.look_export = Some((rx, text));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            if let Err(error) = crate::web::download(text.as_bytes(), &name) {
                self.toast(format!("Stiftlooks nicht gespeichert: {error:?}"));
            }
        }
    }

    /// Fetch the palette file picker (import) and save location (export); also runs when the settings are closed.
    pub(super) fn poll_palette_files(&mut self) {
        self.poll_look_files();
        self.poll_settings_files();
        if let Some(result) = crate::host::poll_file(&mut self.palette_import) {
            match result {
                Ok(Some(file)) => {
                    let text = String::from_utf8_lossy(&file.bytes);
                    let stem = std::path::Path::new(&file.name)
                        .file_stem()
                        .map_or_else(|| "Palette".into(), |s| s.to_string_lossy().into_owned());
                    match self.cfg.settings.import_gpl(&text, &stem) {
                        Ok(report) => {
                            self.settings_palette.slot = report.slot;
                            self.settings_palette.name = None;
                            let mut message = crate::i18n::trs(format!(
                                "Palette „{}“ mit {} Farben übernommen.",
                                report.name, report.colors
                            ));
                            if report.dropped > 0 {
                                message.push(' ');
                                message.push_str(&crate::i18n::trs(format!(
                                    "{} doppelte oder überzählige Farben weggelassen (höchstens {}).",
                                    report.dropped,
                                    kritzel_core::palette::MAX_COLORS
                                )));
                            }
                            if report.skipped > 0 {
                                message.push(' ');
                                message.push_str(&crate::i18n::trs(format!(
                                    "{} Zeilen nicht lesbar.",
                                    report.skipped
                                )));
                            }
                            if let Err(error) = self.cfg.save() {
                                message = error;
                            }
                            self.toast(message);
                        }
                        Err(error) => self.toast(error),
                    }
                }
                Ok(None) => {}
                Err(error) => self.toast(error),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((rx, _)) = &self.palette_export
            && let Ok(path) = rx.try_recv()
        {
            let (_, text) = self.palette_export.take().unwrap();
            if let Some(path) = path {
                // Without an extension the system dialog sometimes appends none.
                let path = if path.extension().is_none() {
                    path.with_extension("gpl")
                } else {
                    path
                };
                match crate::host::write_linked(&path, text.as_bytes()) {
                    Ok(()) => self.toast(format!("Palette gespeichert: {}", path.display())),
                    Err(error) => self.toast(format!("Palette nicht gespeichert: {error}")),
                }
            }
        }
    }

    /// Save a GIMP palette: on the desktop via the save dialog, in the browser as a download.
    fn export_palette(&mut self, ctx: &egui::Context, name: String, text: String) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.palette_export.is_none() {
            let rx = crate::host::pick_save_path(
                ctx,
                "Palette exportieren",
                name,
                ("GIMP-Palette", &["gpl"]),
                None,
            );
            self.palette_export = Some((rx, text));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            if let Err(error) = crate::web::download(text.as_bytes(), &name) {
                self.toast(format!("Palette nicht gespeichert: {error:?}"));
            }
        }
    }
}

/// Colors offered for recognized shapes: red first (the default), then colors that read apart from black and blue ink.
const SHAPE_COLORS: [u32; 8] = [
    kritzel_core::shape_colors::DEFAULT_COLOR,
    0xFF1E_88E5,
    0xFF43_A047,
    0xFFFB_8C00,
    0xFF8E_24AA,
    0xFF00_897B,
    0xFFD8_1B60,
    0xFF21_2121,
];

/// One row of color swatches; returns the color tapped. The control area lays out right to left, so the swatches
/// are added in reverse to read left to right.
fn shape_swatches(ui: &mut egui::Ui, th: &Theme, current: u32) -> Option<u32> {
    let mut picked = None;
    for &color in SHAPE_COLORS.iter().rev() {
        if crate::widgets::color_swatch(ui, th, color, color == current).clicked() {
            picked = Some(color);
        }
    }
    picked
}

/// "Formen einfärben" in the modes card: held shapes in a color of their own (GitHub #2), for all or per family.
fn shape_color_rows(c: &mut Card<'_>, colors: &mut kritzel_core::shape_colors::ShapeColors) {
    use kritzel_core::shape_colors::Family;
    let th = c.th;
    c.switch(
        &mut colors.on,
        "Formen einfärben",
        Some("Was beim Halten zur Form wird, bekommt eine eigene Farbe, damit sich Formen und Handschrift unterscheiden. Textmarker behalten ihre Farbe."),
    );
    if !colors.on {
        return;
    }
    let all = colors.all;
    c.row("Farbe der Formen", None, |ui| {
        if let Some(color) = shape_swatches(ui, th, all) {
            colors.all = color;
        }
    });
    let mut per_family = !colors.families.is_empty();
    c.switch(
        &mut per_family,
        "Je Formart eine eigene Farbe",
        Some("Linien, Winkel, geschlossene Formen, Kurven und Mathe-Zeichen getrennt einfärben."),
    );
    if !per_family {
        colors.families.clear();
        return;
    }
    for (family, title) in [
        (Family::Lines, "Linien und Pfeile"),
        (Family::Angles, "Winkel"),
        (Family::Closed, "Geschlossene Formen"),
        (Family::Curves, "Kurven und Wellen"),
        (Family::Math, "Mathe-Zeichen"),
    ] {
        let current = colors.family_color(family);
        c.row(title, None, |ui| {
            if let Some(color) = shape_swatches(ui, th, current) {
                colors.set_family(family, Some(color));
            }
        });
    }
    // Switched on just now: every family starts with the common color, stored so the switch stays on.
    if colors.families.is_empty() {
        for family in Family::ALL {
            colors.set_family(family, Some(colors.all));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_config_migrates_and_preserves_unknown_options() {
        let cfg = Config::from_json(
            serde_json::json!({"root":"/notes","theme":"dark","future":17,"settings":{"smoothing":2,"futureSetting":true}}),
        );
        assert_eq!(cfg.settings.theme(), "dark");
        assert_eq!(cfg.settings.smoothing, 2);
        let round = Config::from_json(cfg.json());
        assert_eq!(round.settings, cfg.settings);
        assert_eq!(round.json()["future"], 17);
        assert_eq!(round.json()["settings"]["futureSetting"], true);
    }

    #[test]
    fn a_new_installation_starts_in_ribbon_view_and_existing_users_keep_their_view() {
        // Never opened on this machine: starts in the Ribbon view by default.
        let fresh = Config::from_json(serde_json::Value::Null).settings;
        assert!(fresh.one_note_layout && !fresh.goodnotes_style && !fresh.tool_row_modern);
        // Saved settings without the entry also keep the Ribbon view.
        let old = Config::from_json(serde_json::json!({"settings":{"smoothing":2}})).settings;
        assert!(old.one_note_layout);
        // A saved choice stays as it is, also after a round trip.
        for on in [false, true] {
            let cfg = Config::from_json(serde_json::json!({"settings":{"oneNoteLayout":on}}));
            assert_eq!(cfg.settings.one_note_layout, on);
            assert_eq!(Config::from_json(cfg.json()).settings.one_note_layout, on);
        }
    }
    /// The new pictures of 2026-12-01 (window frame, notebook preview, stack, selection bar) and the header bar
    /// editor: `cargo test -p kritzel-desktop --lib general_pictures_snapshot -- --ignored`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn general_pictures_snapshot() {
        use crate::qa_render;
        use crate::settings_preview::Mock;
        let th = Theme::DARK;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut icons = crate::icons::Icons::default();
        let mut output = None;
        for frame in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(1024.0, 1088.0, frame), |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, th.bg);
                let mut frame_sys = false;
                let mut preview = "format".to_string();
                let mut stack = true;
                let mut more = vec!["blocks".to_string()];
                let mut order = vec!["text".to_string()];
                ui.vertical(|ui| {
                    ui.set_width(700.0);
                    crate::settings_preview::tiles_wide(
                        ui,
                        &th,
                        &mut frame_sys,
                        &[
                            (false, "Kritzel-Titelleiste", Mock::FrameOwn),
                            (true, "Windows-Titelleiste", Mock::FrameSystem),
                        ],
                        82.0,
                    );
                    crate::settings_preview::tiles(
                        ui,
                        &th,
                        &mut preview,
                        &[
                            ("same".to_string(), "Gleiche Grösse", Mock::PreviewSame),
                            ("format".to_string(), "Dokumentformat", Mock::PreviewFormat),
                        ],
                    );
                    crate::settings_preview::tiles(
                        ui,
                        &th,
                        &mut stack,
                        &[
                            (false, "Aufgabenblatt vorne", Mock::StackTask),
                            (true, "Lösungsheft vorne", Mock::StackNotebook),
                        ],
                    );
                    crate::settings_preview::animated(
                        ui,
                        &th,
                        crate::settings_preview::Anim::SelectionBar(false),
                    );
                    ui.add_space(12.0);
                    header_bar_editor(ui, &th, &mut icons, &mut more, &mut order);
                    let mut settings = Settings {
                        text_bold: true,
                        text_underline: true,
                        ..Default::default()
                    };
                    let mut result = PageResult::default();
                    card(ui, "Neue Textfelder", &th, &mut result, |c| {
                        text_defaults_card(c, &mut settings, &th);
                    });
                });
            }));
        }
        qa_render::save(
            &ctx,
            output.unwrap(),
            1024.0,
            1088.0,
            "einstellungen-bilder",
        );
    }

    /// The writing section in full height, to look at the hovering pen card with the dot style:
    /// `cargo test -p kritzel-desktop --lib hovering_pen_settings_snapshot -- --ignored`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn hovering_pen_settings_snapshot() {
        use crate::qa_render;
        let th = Theme::LIGHT;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        th.apply(&ctx);
        let mut settings = Settings {
            hover_style: "dot".into(),
            ..Default::default()
        };
        let mut state = PageState {
            section: 2,
            learn: false,
            palette: Default::default(),
        };
        let info = Info {
            backend: String::new(),
            last_signal: String::new(),
            press_gap: None,
            root: String::new(),
            error: None,
            crash_log: None,
            browser: false,
            view: None,
            cloud: None,
            git: None,
        };
        let mut icons = crate::icons::Icons::default();
        let mut output = None;
        let (w, h) = (1280.0, 4000.0);
        for frame in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                egui::Frame::NONE.fill(th.bg).show(ui, |ui| {
                    ui.set_min_size(egui::vec2(w, h));
                    render_page(ui, &mut settings, &mut state, &info, &th, &mut icons, true);
                });
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "einstellungen-schweben");
    }

    /// The Ribbon view's part of "Allgemein" with the tool chips: `cargo test -p kritzel-desktop --lib
    /// ribbon_tools_snapshot -- --ignored`.
    #[test]
    #[ignore]
    fn ribbon_tools_snapshot() {
        use crate::qa_render;
        for (dark, name) in [
            (true, "einstellungen-ribbon-dunkel"),
            (false, "einstellungen-ribbon-hell"),
        ] {
            let th = if dark { Theme::DARK } else { Theme::LIGHT };
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let mut settings = Settings {
                one_note_layout: true,
                ..Default::default()
            };
            let mut state = PageState::default();
            let info = Info {
                backend: String::new(),
                last_signal: String::new(),
                press_gap: None,
                root: String::new(),
                error: None,
                crash_log: None,
                browser: false,
                view: None,
                cloud: None,
                git: None,
            };
            let mut icons = crate::icons::Icons::default();
            let mut output = None;
            let (w, h) = (1280.0, 1800.0);
            for frame in 0..3 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                    egui::Frame::NONE.fill(th.bg).show(ui, |ui| {
                        render_page(ui, &mut settings, &mut state, &info, &th, &mut icons, true);
                    });
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        }
    }

    /// Windowless capture of all sections: `cargo test -p kritzel-desktop --lib snapshots -- --ignored`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn settings_snapshots() {
        use crate::qa_render;
        for (width, dark) in [(1280., true), (1280., false), (640., true)] {
            for section in 0..SECTIONS.len() {
                if width < 1000. && section > 1 {
                    continue;
                }
                let th = if dark { Theme::DARK } else { Theme::LIGHT };
                let ctx = egui::Context::default();
                crate::theme::install_fonts(&ctx);
                th.apply(&ctx);
                let mut settings = Settings {
                    pen_bindings: Some(vec![
                        PenBinding {
                            signal: "BTN:PRIMARY".into(),
                            action: "ERASER".into(),
                            hold: true,
                            extra: Default::default(),
                        },
                        PenBinding {
                            signal: "BTN:SECONDARY".into(),
                            action: "LASSO".into(),
                            hold: true,
                            extra: Default::default(),
                        },
                        PenBinding {
                            signal: "BTN:PRIMARY>BTN:PRIMARY".into(),
                            action: "CLIP".into(),
                            hold: false,
                            extra: Default::default(),
                        },
                        PenBinding {
                            signal: "KEY:F13".into(),
                            action: "SCREEN_CLIP".into(),
                            hold: false,
                            extra: Default::default(),
                        },
                    ]),
                    // Classic view with the Goodnotes style: its options are shown.
                    one_note_layout: false,
                    goodnotes_style: true,
                    // The header bar editor with one tool behind the arrow and one moved.
                    custom_header_bar: Some(true),
                    toolbar_more: vec!["blocks".into()],
                    toolbar_order: vec!["text".into()],
                    ..Default::default()
                };
                let mut state = PageState {
                    section,
                    learn: false,
                    palette: Default::default(),
                };
                let info = Info {
                    backend: "Wayland-Tablet · 1 Tablet(s), 1 Stift(e)".into(),
                    last_signal: "BTN:SECONDARY".into(),
                    press_gap: Some(("BTN:PRIMARY".into(), 280)),
                    root: "/home/nutzer/Kritzel/_data".into(),
                    error: None,
                    crash_log: Some("/home/nutzer/.config/kritzel-desktop/crash.log".into()),
                    browser: false,
                    view: None,
                    cloud: None,
                    git: Some(Some("/home/k/Notizen".into())),
                };
                let mut icons = crate::icons::Icons::default();
                let mut output = None;
                for frame in 0..3 {
                    if let Some(out) = output.as_mut() {
                        qa_render::upload(out);
                    }
                    output = Some(ctx.run_ui(qa_render::input(width, 800., frame), |ui| {
                        egui::Frame::NONE
                            .fill(th.bg)
                            .inner_margin(egui::Margin::symmetric(24, 18))
                            .show(ui, |ui| {
                                render_page(
                                    ui,
                                    &mut settings,
                                    &mut state,
                                    &info,
                                    &th,
                                    &mut icons,
                                    true,
                                );
                            });
                    }));
                }
                let name = format!(
                    "einstellungen-{section}-{}-{}",
                    width as u32,
                    if dark { "dunkel" } else { "hell" }
                );
                qa_render::save(&ctx, output.unwrap(), width, 800., &name);
            }
        }
    }

    /// The whole "Stift, Tasten und Gesten" and "Schreiben und Radieren" pages, wide and narrow:
    /// `cargo test -p kritzel-desktop --lib long_pages_snapshot -- --ignored`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn long_pages_snapshot() {
        use crate::qa_render;
        for (section, width, magnet) in [
            (1, 992., true),
            (1, 512., false),
            (2, 992., true),
            (2, 992., false),
            (2, 512., true),
        ] {
            let th = Theme::DARK;
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let mut settings = Settings {
                snap_enabled: magnet,
                scribble_erase: true,
                double_tip_toggle: magnet,
                tap_action: "CLIP".into(),
                ..Default::default()
            };
            let mut state = PageState {
                section,
                learn: false,
                palette: Default::default(),
            };
            let info = Info {
                backend: String::new(),
                last_signal: String::new(),
                press_gap: None,
                root: String::new(),
                error: None,
                crash_log: None,
                browser: false,
                view: None,
                cloud: None,
                git: None,
            };
            let mut icons = crate::icons::Icons::default();
            let height = 4064.;
            let mut output = None;
            for frame in 0..3 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(width, height, frame), |ui| {
                    egui::Frame::NONE
                        .fill(th.bg)
                        .inner_margin(egui::Margin::symmetric(24, 18))
                        .show(ui, |ui| {
                            render_page(
                                ui,
                                &mut settings,
                                &mut state,
                                &info,
                                &th,
                                &mut icons,
                                true,
                            );
                        });
                }));
            }
            let name = format!("seite-{section}-{}-{}", width as u32, magnet);
            qa_render::save(&ctx, output.unwrap(), width, height, &name);
        }
    }

    /// Visual check of the "Farben" page with two custom palettes (one imported from Xournal++) and an open color
    /// picker:
    /// `cargo test -p kritzel-desktop --lib palette_page_snapshot -- --ignored`, images in
    /// `target/onenote-qa/farben-*.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn palette_page_snapshot() {
        use crate::qa_render;
        const XOURNAL: &str = "GIMP Palette\nName: Xournal\n#\n0 0 0 Black\n0 128 0 Green\n0 192 255 Light Blue\n\
            0 255 0 Light Green\n51 51 204 Blue\n128 128 128 Gray\n255 0 0 Red\n255 0 255 Magenta\n255 128 0 Orange\n";
        for (width, height, dark) in [
            (1280., 1900., false),
            (1280., 1900., true),
            (640., 2600., false),
        ] {
            let th = if dark { Theme::DARK } else { Theme::LIGHT };
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let mut settings = Settings::default();
            settings.add_custom_color(0xffe5384d);
            settings.add_custom_color(0xff2f6bff);
            settings.import_gpl(XOURNAL, "palette").unwrap();
            // Dark and narrow: "Verschiedene Paletten" on, the marker on Pastell, folders on the Xournal palette.
            if dark || width < 1000. {
                settings.separate_palettes_on = Some(true);
                settings.marker_palette_index = Some(5);
                settings.text_palette_index = Some(3);
                settings.folder_palette_index = Some(kritzel_core::palette::CUSTOM_INDEX + 1);
            }
            let mut state = PageState {
                section: 4,
                learn: false,
                palette: Default::default(),
            };
            state.palette.picker.set_color(0xff12b8d8);
            // Dark: Xournal's green is selected, so "Ändern" and the trash show next to "Hinzufügen".
            if dark {
                state.palette.selected = Some((1, 0xff008000));
            }
            let info = Info {
                backend: String::new(),
                last_signal: String::new(),
                press_gap: None,
                root: String::new(),
                error: None,
                crash_log: None,
                browser: false,
                view: None,
                cloud: None,
                git: None,
            };
            let mut icons = crate::icons::Icons::default();
            let mut output = None;
            // Light and wide, additionally in the middle of a drag: the fourth color hangs on the pointer, marker
            // between first and second.
            let dragging = width > 1000. && !dark;
            let frames = if dragging { 7 } else { 3 };
            for frame in 0..frames {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                let mut input = qa_render::input(width, height, frame);
                if dragging && frame >= 3 {
                    let rects = &state.palette.swatches.0;
                    let from = rects[3].center();
                    let gap = pos2(rects[0].right() + 3., rects[0].center().y + 10.);
                    input.events.push(match frame {
                        3 => egui::Event::PointerMoved(from),
                        4 => egui::Event::PointerButton {
                            pos: from,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: Default::default(),
                        },
                        5 => egui::Event::PointerMoved(from + vec2(12., 0.)),
                        _ => egui::Event::PointerMoved(gap),
                    });
                }
                output = Some(ctx.run_ui(input, |ui| {
                    egui::Frame::NONE
                        .fill(th.bg)
                        .inner_margin(egui::Margin::symmetric(24, 18))
                        .show(ui, |ui| {
                            render_page(
                                ui,
                                &mut settings,
                                &mut state,
                                &info,
                                &th,
                                &mut icons,
                                true,
                            );
                        });
                }));
            }
            let name = format!(
                "farben-{}-{}{}",
                width as u32,
                if dark { "dunkel" } else { "hell" },
                if dragging { "-ziehen" } else { "" }
            );
            qa_render::save(&ctx, output.unwrap(), width, height, &name);
        }
    }

    #[test]
    fn drop_target_finds_the_gap_in_the_row_under_the_pointer() {
        // Two rows of three dots (40 wide, 6 spacing).
        let rects: Vec<Rect> = (0..6)
            .map(|i| {
                Rect::from_min_size(
                    pos2(10. + (i % 3) as f32 * 46., 100. + (i / 3) as f32 * 46.),
                    vec2(40., 40.),
                )
            })
            .collect();
        let area = Rect::from_min_max(pos2(0., 90.), pos2(300., 200.));
        let at = |x: f32, y: f32| {
            crate::drag_order::drop_in_rows(&rects, area, pos2(x, y)).map(|(i, _)| i)
        };
        assert_eq!(at(5., 120.), Some(0), "vor dem ersten");
        assert_eq!(at(60., 120.), Some(1), "zwischen erstem und zweitem");
        assert_eq!(
            at(250., 120.),
            Some(3),
            "hinter dem letzten der ersten Zeile"
        );
        assert_eq!(
            at(60., 160.),
            Some(4),
            "zweite Zeile, vor dem zweiten Punkt"
        );
        assert_eq!(
            at(80., 160.),
            Some(5),
            "zweite Zeile, hinter der Mitte des zweiten Punkts"
        );
        assert_eq!(at(250., 170.), Some(6), "ans Ende");
        assert_eq!(at(60., 250.), None, "ausserhalb");
        // The marker lies in the gap.
        let (_, bar) = crate::drag_order::drop_in_rows(&rects, area, pos2(60., 120.)).unwrap();
        assert!((bar.center().x - 53.).abs() < 0.5, "{bar:?}");
        // Empty palette: drop at position 0.
        assert_eq!(
            crate::drag_order::drop_in_rows(&[], area, pos2(20., 120.)).map(|(i, _)| i),
            Some(0)
        );
    }

    /// "Farben" page windowless: frames with pointer events; settings and state persist between frames.
    fn palette_frames(settings: &mut Settings, state: &mut PageState, steps: &[Vec<egui::Event>]) {
        let ctx = egui::Context::default();
        let th = Theme::LIGHT;
        let info = Info {
            backend: String::new(),
            last_signal: String::new(),
            press_gap: None,
            root: String::new(),
            error: None,
            crash_log: None,
            browser: false,
            view: None,
            cloud: None,
            git: None,
        };
        let mut icons = crate::icons::Icons::default();
        for events in steps {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 2400.))),
                    events: events.clone(),
                    ..Default::default()
                },
                |ui| {
                    render_page(ui, settings, state, &info, &th, &mut icons, true);
                },
            );
            output.textures_delta.clear();
        }
    }

    fn drag(from: egui::Pos2, to: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![
            vec![egui::Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![egui::Event::PointerMoved(from + vec2(12., 0.))],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false)],
            vec![],
        ]
    }

    #[test]
    fn dragging_reorders_colors_and_drops_a_new_one_between_two() {
        let mut settings = Settings::default();
        settings
            .new_custom_palette("Ordnung", &[0xff000001, 0xff000002, 0xff000003])
            .unwrap();
        let mut state = PageState {
            section: 4,
            learn: false,
            palette: Default::default(),
        };
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        let rects = state.palette.swatches.0.clone();
        assert_eq!(rects.len(), 3);
        // Drag the first color behind the third.
        let end = rects[2].right_center() + vec2(10., 0.);
        palette_frames(&mut settings, &mut state, &drag(rects[0].center(), end));
        assert_eq!(
            settings.palette_colors(),
            [0xff000002, 0xff000003, 0xff000001]
        );
        assert_eq!(state.palette.drag, None);
        // Put a new color from "Farbe mischen" between the first and second.
        state.palette.picker.set_color(0xff0000aa);
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        let (rects, dot, _) = state.palette.swatches.clone();
        let gap = pos2(rects[0].right() + 3., rects[0].center().y);
        palette_frames(&mut settings, &mut state, &drag(dot.unwrap().center(), gap));
        assert_eq!(
            settings.palette_colors(),
            [0xff000002, 0xff0000aa, 0xff000003, 0xff000001]
        );
        // Releasing outside the palette changes nothing.
        let (rects, _, _) = state.palette.swatches.clone();
        palette_frames(
            &mut settings,
            &mut state,
            &drag(rects[1].center(), pos2(640., 2300.)),
        );
        assert_eq!(settings.palette_colors()[1], 0xff0000aa);
        assert_eq!(state.palette.drag, None);
    }

    fn tap(at: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
            vec![],
        ]
    }

    /// Bug 2026-12-11: after tapping another palette's chip the name field still showed the chosen palette's name,
    /// and after renaming the editor jumped back to the chosen palette.
    #[test]
    fn the_tapped_palette_stays_with_its_own_name() {
        use kritzel_core::palette::CUSTOM_INDEX;
        let mut settings = Settings::default();
        settings.new_custom_palette("Eins", &[0xff000001]).unwrap();
        settings.new_custom_palette("Zwei", &[0xff000002]).unwrap();
        settings.new_custom_palette("Drei", &[]).unwrap();
        settings.palette_index = CUSTOM_INDEX + 1;
        let mut state = PageState {
            section: 4,
            learn: false,
            palette: Default::default(),
        };
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        assert_eq!(state.palette.slot, 1, "opens on the chosen palette");
        // The chip "Zwei" was tapped.
        state.palette.slot = 2;
        palette_frames(&mut settings, &mut state, &[vec![], vec![], vec![]]);
        assert_eq!(state.palette.slot, 2, "no jump back to the chosen palette");
        assert_eq!(state.palette.name, Some((2, "Zwei".into())));
        // Typed "Marker" for "Zwei", then tapped "Drei": the name goes to "Zwei", the editor stays on "Drei".
        state.palette.name = Some((2, "Marker".into()));
        state.palette.slot = 3;
        palette_frames(&mut settings, &mut state, &[vec![], vec![], vec![]]);
        let names: Vec<_> = settings
            .custom_palettes()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names[2], "Marker");
        assert_eq!(state.palette.slot, 3);
        assert_eq!(state.palette.name, Some((3, "Drei".into())));
        assert_eq!(
            settings.palette_index,
            CUSTOM_INDEX + 1,
            "the pens keep their palette"
        );
        // Choosing another palette for the pens still opens it in the editor.
        settings.palette_index = CUSTOM_INDEX + 2;
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        assert_eq!(state.palette.slot, 2);
    }

    /// User wish 2026-12-11: tapping a color selects it; "Ändern" replaces it, the trash deletes it. No × on the dots.
    #[test]
    fn a_tapped_color_is_changed_or_deleted_with_the_buttons() {
        let mut settings = Settings::default();
        settings
            .new_custom_palette("Ordnung", &[0xff000001, 0xff000002, 0xff000003])
            .unwrap();
        let mut state = PageState {
            section: 4,
            learn: false,
            palette: Default::default(),
        };
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        assert_eq!(
            state.palette.swatches.2, None,
            "no buttons without a selection"
        );
        // Tapping the dot's top right corner (where the × was) only selects.
        let rects = state.palette.swatches.0.clone();
        palette_frames(
            &mut settings,
            &mut state,
            &tap(rects[1].right_top() + vec2(-6., 6.)),
        );
        assert_eq!(settings.palette_colors().len(), 3);
        assert_eq!(state.palette.selected, Some((1, 0xff000002)));
        assert_eq!(state.palette.picker.color(), 0xff000002);
        // Mix another color and change the selected one in its place.
        state.palette.picker.set_color(0xff0000aa);
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        let (change, _) = state.palette.swatches.2.unwrap();
        palette_frames(&mut settings, &mut state, &tap(change.center()));
        assert_eq!(
            settings.palette_colors(),
            [0xff000001, 0xff0000aa, 0xff000003]
        );
        assert_eq!(state.palette.selected, Some((1, 0xff0000aa)));
        // A color already in the palette cannot replace another one.
        state.palette.picker.set_color(0xff000003);
        palette_frames(&mut settings, &mut state, &[vec![], vec![]]);
        let (change, trash) = state.palette.swatches.2.unwrap();
        palette_frames(&mut settings, &mut state, &tap(change.center()));
        assert_eq!(
            settings.palette_colors(),
            [0xff000001, 0xff0000aa, 0xff000003]
        );
        // The trash deletes the selected color, and the buttons disappear.
        palette_frames(&mut settings, &mut state, &tap(trash.center()));
        assert_eq!(settings.palette_colors(), [0xff000001, 0xff000003]);
        assert_eq!(state.palette.selected, None);
        palette_frames(&mut settings, &mut state, &[vec![]]);
        assert_eq!(state.palette.swatches.2, None);
        // Tapping a selected color again deselects it.
        let rects = state.palette.swatches.0.clone();
        palette_frames(&mut settings, &mut state, &tap(rects[0].center()));
        assert_eq!(state.palette.selected, Some((1, 0xff000001)));
        palette_frames(&mut settings, &mut state, &tap(rects[0].center()));
        assert_eq!(state.palette.selected, None);
    }

    #[test]
    fn settings_cards_stack_vertically_and_stay_inside_narrow_and_wide_windows() {
        for width in [640., 800., 1400.] {
            for section in 0..SECTIONS.len() {
                let ctx = egui::Context::default();
                crate::theme::install_fonts(&ctx);
                let mut settings = Settings {
                    pen_bindings: Some(vec![PenBinding {
                        signal: "KEY:DESKTOP:F20".repeat(4),
                        action: "PRESET_NEXT".into(),
                        hold: false,
                        extra: Default::default(),
                    }]),
                    ..Default::default()
                };
                let mut state = PageState {
                    section,
                    learn: false,
                    palette: Default::default(),
                };
                let info = Info {
                    backend: "Windows Pointer".into(),
                    last_signal: "BTN:PRIMARY".into(),
                    press_gap: None,
                    root: "C:/notes".into(),
                    error: None,
                    crash_log: None,
                    browser: false,
                    view: None,
                    cloud: None,
                    git: None,
                };
                let mut result = PageResult::default();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 900.))),
                        ..Default::default()
                    },
                    |ui| {
                        // Exactly the earlier failure case: called from a horizontal parent UI.
                        ui.horizontal(|ui| {
                            result = render_page(
                                ui,
                                &mut settings,
                                &mut state,
                                &info,
                                &Theme::LIGHT,
                                &mut crate::icons::Icons::default(),
                                true,
                            );
                        });
                    },
                );
                output.textures_delta.clear();
                assert!(!result.groups.is_empty());
                for rect in &result.groups {
                    assert!(rect.right() <= width + 1., "{width}/{section}: {rect:?}");
                }
                for pair in result.groups.windows(2) {
                    assert!(
                        pair[1].top() > pair[0].bottom(),
                        "{width}/{section}: Karten überlappen"
                    );
                }
                if section == 1 {
                    // Pen buttons with assignment, learning and suggestion
                    assert!(result.groups[0].height() > 200.);
                }
            }
        }
    }

    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn settings_back_button_moves_into_the_custom_window_caption() {
        use egui::{Event, Modifiers, PointerButton};
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
        for (system_frame, back) in [(false, pos2(25.0, 20.0)), (true, pos2(45.0, 38.0))] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut app = App::build(
                crate::Config::default(),
                crate::pen::PenInput::empty(),
                None,
            );
            app.cfg.settings.system_frame = system_frame;
            app.settings_open = true;
            for events in [
                vec![],
                vec![],
                vec![
                    Event::PointerMoved(back),
                    Event::PointerButton {
                        pos: back,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
                vec![Event::PointerButton {
                    pos: back,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            ] {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| app.settings(ui.ctx(), &Theme::LIGHT),
                );
                out.textures_delta.clear();
            }
            assert!(
                !app.settings_open,
                "back button with system frame: {system_frame}"
            );
        }
    }

    #[test]
    fn dragging_settings_header_moves_window_with_custom_frame() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
        let mut icons = crate::icons::Icons::default();
        let mut run = |events: Vec<egui::Event>| -> Vec<egui::ViewportCommand> {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Window::new("Einstellungen")
                        .id(egui::Id::unique("settings_drag_test"))
                        .title_bar(false)
                        .resizable(false)
                        .movable(false)
                        .fixed_rect(screen)
                        .frame(egui::Frame::NONE.fill(Theme::LIGHT.bg))
                        .show(ui.ctx(), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            settings_title_bar(ui, screen.width(), &Theme::LIGHT, &mut icons);
                        });
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.commands.clone())
                .unwrap_or_default()
        };
        // Warm up layout (a new egui::Window takes one sizing pass before entering hit-test layers).
        run(vec![]);
        run(vec![]);
        // Dragging the very top edge (y = 8, previously clipped by inner_margin) starts moving the window.
        let p0 = pos2(450.0, 8.0);
        let p1 = pos2(464.0, 8.0);
        let mut cmds = run(vec![
            egui::Event::PointerMoved(p0),
            egui::Event::PointerButton {
                pos: p0,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        cmds.extend(run(vec![egui::Event::PointerMoved(p1)]));
        cmds.extend(run(vec![egui::Event::PointerButton {
            pos: p1,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]));
        assert!(
            cmds.iter()
                .any(|c| matches!(c, egui::ViewportCommand::StartDrag)),
            "dragging settings top bar must emit StartDrag, got {cmds:?}"
        );
        // Clicking the flush top-right close button (previously clipped by right margin) closes the window.
        let close = pos2(985.0, 16.0);
        let _ = run(vec![
            egui::Event::PointerMoved(close),
            egui::Event::PointerButton {
                pos: close,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let close_cmds = run(vec![egui::Event::PointerButton {
            pos: close,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(
            close_cmds
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Close)),
            "close button at top-right of settings must emit Close, got {close_cmds:?}"
        );
    }
}
