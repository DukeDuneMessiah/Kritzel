//! Covers and study mode for the shared UI. Edits go through the Rust core.
use super::*;
use kritzel_core::{
    cover_tools::{CoverEdit, CoverGesture, CoverOptions},
    study::{Cover, StudyData, StudyState},
};

const ENTRY: &str = "study.json";

pub(super) struct StudyEditor {
    data: Result<StudyData, String>,
    cached: HashMap<String, Vec<Cover>>,
    pub state: StudyState,
    pub covering: bool,
    pub(super) selected: Option<String>,
    pub drag: Option<(CoverGesture, TextTap)>,
    pub nav_tap: Option<TextTap>,
    pub toolbar: Option<Rect>,
    /// Bar at the chosen tape (duplicate, copy, cut, delete).
    pub tape_bar: Option<Rect>,
    folded: bool,
    /// Ids of all covers in the notebook for the study bar's notebook toggle; read once, dropped when covers change.
    notebook_ids: Option<Vec<String>>,
    pub color: i32,
    pub style: i32,
}

impl StudyEditor {
    pub(super) fn new(file: &KritzelFile) -> Self {
        let settings = kritzel_core::settings::Settings::default();
        Self {
            data: file.study_data(),
            cached: HashMap::new(),
            state: StudyState::default(),
            covering: false,
            selected: None,
            drag: None,
            nav_tap: None,
            toolbar: None,
            tape_bar: None,
            folded: false,
            notebook_ids: None,
            color: settings.last_cover_color,
            style: settings.cover_style,
        }
    }

    pub(super) fn covers(&mut self, page: &str) -> &[Cover] {
        self.cached.entry(page.into()).or_insert_with(|| {
            self.data
                .as_ref()
                .map_or_else(|_| vec![], |data| data.covers(page))
        })
    }

    /// The page's tape without filling the cache (read from the data when it is not cached).
    pub(super) fn page_covers(&self, page: &str) -> std::borrow::Cow<'_, [Cover]> {
        match self.cached.get(page) {
            Some(covers) => std::borrow::Cow::Borrowed(covers),
            None => std::borrow::Cow::Owned(
                self.data
                    .as_ref()
                    .map_or_else(|_| vec![], |data| data.covers(page)),
            ),
        }
    }

    pub(super) fn reload(&mut self, file: &KritzelFile) {
        self.data = file.study_data();
        self.cached.clear();
        self.notebook_ids = None;
    }

    /// Covers in the whole notebook and how many of them are revealed. The ids are read once and kept until the
    /// covers change, so the study bar does not walk the notebook's data in every frame.
    fn notebook_counts(&mut self) -> (usize, usize) {
        let ids = self.notebook_ids.get_or_insert_with(|| {
            self.data
                .as_ref()
                .map_or_else(|_| vec![], StudyData::all_ids)
        });
        let open = ids
            .iter()
            .filter(|id| self.state.revealed.contains(*id))
            .count();
        (ids.len(), open)
    }

    pub(super) fn cancel_input(&mut self) {
        self.drag = None;
        self.nav_tap = None;
    }

    pub(super) fn clear_selection(&mut self) {
        self.cancel_input();
        self.selected = None;
    }
}

/// What the tape bar and the study bar (and the ribbon's study section) ask for.
pub(super) enum Action {
    RevealPage(bool),
    RevealNotebook(bool),
    SetColor(i32),
    SetStyle(i32),
    /// The tape's own palette, `None` = the pens' (user wish 2026-12-11).
    SetPalette(Option<i32>),
    EditPalette,
    Delete,
    /// From the tape bar into the study mode.
    Start,
    /// Leave the study mode.
    End,
    /// From the study mode back to the tape (user wish 2026-12-11).
    Tape,
    /// Leave the tape.
    Done,
}

impl Editor {
    pub fn study_preferences(&mut self, color: i32, style: i32) {
        self.study.color = color;
        self.study.style = style;
    }

    /// The header bar's one button for tape and study mode (user wish 2026-12-11): in study mode it ends the study
    /// mode, otherwise it switches the tape on or off. Either way the button shows the tape again afterwards.
    pub(super) fn cover_button(&mut self) {
        let active = self.active_mut();
        if active.study.state.active {
            active.set_study_mode(false);
        } else {
            active.toggle_cover_tool();
        }
    }

    pub(super) fn toggle_cover_tool(&mut self) {
        self.finish_text();
        self.cancel_canvas_input();
        self.study.clear_selection();
        self.study.covering = !self.study.covering;
        if self.study.covering {
            self.study.state.set_active(false);
            self.sel.clear();
            self.sel_bar = None;
        }
    }

    pub(super) fn set_study_mode(&mut self, active: bool) {
        self.finish_text();
        self.cancel_canvas_input();
        self.study.clear_selection();
        self.study.covering = false;
        self.study.state.set_active(active);
        self.study.folded = false;
        self.sel.clear();
        self.sel_bar = None;
    }

    pub(super) fn start_cover(&mut self, cx: &CanvasFrame, pos: Pos2, x: f64, y: f64) {
        if !cx.on_page(x as f32, y as f32) {
            return;
        }
        if let Err(error) = &self.study.data {
            self.pending_toast = Some(error.clone());
            return;
        }
        let page = self.page_ref().id.clone();
        let opts = CoverOptions {
            w: cx.page_w as f64,
            h: cx.page_h as f64,
            endless: cx.endless,
            handle_radius: 30.0 / cx.view.zoom as f64,
            hit_slop: 0.0,
        };
        let selected = self.study.selected.clone();
        let color = self.study.color as i64;
        match CoverGesture::begin_options(
            self.study.covers(&page),
            selected.as_deref(),
            x,
            y,
            opts,
            color,
        ) {
            Ok(drag) => {
                self.study.selected = drag.selected_id().map(str::to_owned);
                self.study.drag = Some((drag, TextTap::new(pos)));
            }
            Err(error) => self.pending_toast = Some(error),
        }
    }

    /// Whether a tape (or the handles of the chosen tape) lies at this page point.
    pub(super) fn cover_at(&mut self, x: f64, y: f64, zoom: f32) -> bool {
        let page = self.page_ref().id.clone();
        let handle = 30.0 / zoom as f64;
        let selected = self.study.selected.clone();
        self.study.covers(&page).iter().any(|c| {
            let slop = if selected.as_deref() == Some(c.id.as_str()) {
                handle
            } else {
                4.0 / zoom as f64
            };
            c.bounds().expanded(slop).contains(x, y)
        })
    }

    pub(super) fn finish_cover(&mut self, pos: Pos2, x: f64, y: f64) {
        let Some((mut drag, tap)) = self.study.drag.take() else {
            return;
        };
        let is_tap = tap.released(pos);
        if let Err(error) = drag.update(x, y) {
            self.pending_toast = Some(error);
            return;
        }
        self.next_id += 1;
        let id = format!("cv{}-{}", now_ms(), self.next_id);
        if let Some(edit) = drag.finish(&id, is_tap) {
            self.apply_cover_edit(edit);
        }
    }

    pub(super) fn study_tap(&mut self, x: f64, y: f64) {
        let page = self.page_ref().id.clone();
        if let Ok(data) = &self.study.data {
            self.study
                .state
                .tap(data, &page, x, y, 6.0 / self.zoom as f64);
        }
    }

    /// New tape (e.g. over the selection), one undo step as when drawing it.
    pub(super) fn add_cover(&mut self, cover: Cover) {
        self.apply_cover_edit(CoverEdit {
            removed: vec![],
            added: vec![cover],
        });
    }

    /// Tape of this page that the lasso `poly` takes (filter "Abdeckband" of the lasso, user wish 2026-12-12). A tap
    /// (`tap` = tolerance) takes the topmost tape under it.
    pub(super) fn covers_in_lasso(&mut self, poly: &[f64], tap: Option<f64>) -> Vec<String> {
        if self.file.entry(ENTRY).is_none() {
            return vec![];
        }
        let page = self.page_ref().id.clone();
        let mode = self.lasso_mode;
        let covers = self.study.covers(&page);
        match tap {
            Some(slop) => covers
                .iter()
                .rev()
                .find(|c| c.bounds().expanded(slop).contains(poly[0], poly[1]))
                .map(|c| vec![c.id.clone()])
                .unwrap_or_default(),
            None => covers
                .iter()
                .filter(|c| c.in_lasso(poly, mode))
                .map(|c| c.id.clone())
                .collect(),
        }
    }

    /// The selected tape of this page (lasso selection).
    pub(super) fn sel_covers(&self) -> Vec<Cover> {
        if self.sel.is_empty() || self.file.entry(ENTRY).is_none() {
            return vec![];
        }
        self.study
            .page_covers(&self.page_ref().id)
            .iter()
            .filter(|c| self.sel.contains(&c.id))
            .cloned()
            .collect()
    }

    /// What a move, scale or turn of the selection takes: its unlocked elements (`selection::transform_targets`) and
    /// its tape, so a selection of tape alone moves too.
    pub(super) fn sel_targets(&self) -> std::collections::HashSet<String> {
        let mut targets = kritzel_core::selection::transform_targets(self.elements(), &self.sel);
        targets.extend(self.sel_covers().into_iter().map(|c| c.id));
        targets
    }

    /// Frame of the selected tape of this page, for the selection's frame and bar.
    pub(super) fn sel_cover_bounds(&self) -> Option<kritzel_core::geom::Bounds> {
        self.sel_covers()
            .iter()
            .map(Cover::bounds)
            .reduce(kritzel_core::geom::Bounds::union)
    }

    /// After a selection command on the ink, the selected tape follows (moved, scaled, recolored or deleted with it,
    /// user wish 2026-12-12). Ink and tape changed since `mark` (the undo length before) become one undo step.
    pub(super) fn covers_follow(
        &mut self,
        command: &kritzel_core::selection::Command,
        mark: usize,
    ) {
        if !self.sel.is_empty() && self.file.entry(ENTRY).is_some() {
            let page = self.page_ref().id.clone();
            let covers = self.study.covers(&page).to_vec();
            if let Some(edit) =
                kritzel_core::cover_tools::selection_edit(&covers, &self.sel, command)
            {
                // The tape tool's choice stays, unless that tape is gone.
                let chosen = self.study.selected.clone().filter(|id| {
                    !edit.removed.contains(id) || edit.added.iter().any(|c| c.id == *id)
                });
                self.apply_cover_edit(edit);
                self.study.selected = chosen;
            }
        }
        self.join_undo(mark);
    }

    /// Joins the undo steps pushed since `mark` into one.
    pub(super) fn join_undo(&mut self, mark: usize) {
        if self.undo.len() > mark + 1 {
            let edits: Vec<_> = self.undo.drain(mark..).collect();
            self.undo.push(super::PageEdit::Group(edits));
        }
    }

    /// Removes tape strips (the eraser with the filter "Abdeckband"), one undo step.
    pub(super) fn remove_covers(&mut self, ids: Vec<String>) {
        self.apply_cover_edit(CoverEdit {
            removed: ids,
            added: vec![],
        });
        self.study.selected = None;
    }

    fn apply_cover_edit(&mut self, edit: CoverEdit) {
        let page = self.page_ref().id.clone();
        let selected = edit.added.first().map(|cover| cover.id.clone());
        let result = self.study.data.clone().and_then(|mut data| {
            data.apply(&page, edit)?;
            Ok((data.write()?, data))
        });
        match result {
            Ok((bytes, data)) => {
                let previous = self.file.entry(ENTRY).map(<[u8]>::to_vec);
                if previous.as_deref() == Some(bytes.as_slice()) {
                    return;
                }
                self.file.set_entry(ENTRY, bytes);
                self.study.data = Ok(data);
                self.study.cached.remove(&page);
                self.study.notebook_ids = None;
                self.endless_edge = None;
                self.study.selected = selected;
                self.undo.push(super::PageEdit::Study(previous));
                self.redo.clear();
                self.dirty = true;
            }
            Err(error) => self.pending_toast = Some(error),
        }
    }

    pub(super) fn swap_study_data(&mut self, previous: Option<Vec<u8>>) -> Option<Vec<u8>> {
        let current = self.file.entry(ENTRY).map(<[u8]>::to_vec);
        if let Some(bytes) = previous {
            self.file.set_entry(ENTRY, bytes);
        } else {
            self.file.remove_entry(ENTRY);
        }
        self.study.reload(&self.file);
        self.endless_edge = None;
        self.study.clear_selection();
        current
    }

    pub(super) fn study_action(&mut self, action: Action) {
        let page = self.page_ref().id.clone();
        match action {
            Action::RevealPage(reveal) => {
                if let Ok(data) = &self.study.data {
                    if reveal {
                        self.study.state.reveal_page(data, &page);
                    } else {
                        self.study.state.hide_page(data, &page);
                    }
                }
            }
            Action::RevealNotebook(true) => {
                if let Ok(data) = &self.study.data {
                    self.study.state.reveal_all(data);
                }
            }
            Action::RevealNotebook(false) => self.study.state.hide_all(),
            Action::Delete => {
                if let Some(id) = self.study.selected.clone() {
                    self.apply_cover_edit(CoverEdit {
                        removed: vec![id],
                        added: vec![],
                    });
                }
            }
            Action::SetColor(color) => {
                self.study.color = color;
                let selected = self.study.selected.clone();
                if let Some(mut cover) = self
                    .study
                    .covers(&page)
                    .iter()
                    .find(|c| Some(&c.id) == selected.as_ref())
                    .cloned()
                    && cover.c != color as i64
                {
                    cover.c = color as i64;
                    self.apply_cover_edit(CoverEdit {
                        removed: vec![cover.id.clone()],
                        added: vec![cover],
                    });
                }
            }
            Action::SetStyle(style) => self.study.style = style,
            Action::SetPalette(index) => self.choose_tape_palette(index),
            Action::EditPalette => self.pending_action = Some(EdAction::EditPalette),
            Action::Start => self.set_study_mode(true),
            Action::End => self.set_study_mode(false),
            Action::Tape => {
                self.set_study_mode(false);
                self.toggle_cover_tool();
            }
            Action::Done => self.toggle_cover_tool(),
        }
    }

    /// Small bar at the chosen tape (user wish 2026-12-12): duplicate, copy, cut and delete, with the buttons and the
    /// look of the selection bar. Above the tape, below it when there is no room.
    pub(super) fn tape_bar(&mut self, ui: &Ui, rect: Rect, allow: bool) {
        use kritzel_core::selection_bar::{Entry, Item};
        self.study.tape_bar = None;
        if !self.study.covering || self.study.state.active || self.study.drag.is_some() {
            return;
        }
        let Some(id) = self.study.selected.clone() else {
            return;
        };
        let page = self.page_ref().id.clone();
        let Some(bounds) = self
            .study
            .covers(&page)
            .iter()
            .find(|c| c.id == id)
            .map(Cover::bounds)
        else {
            return;
        };
        let view = self.view(rect);
        let (top, bottom) = (
            view.to_screen(bounds.l as f32, bounds.t as f32),
            view.to_screen(bounds.r as f32, bounds.b as f32),
        );
        let lk = super::sel_bar::Look::at_selection();
        let x = ((top.x + bottom.x) / 2.0).clamp(rect.left() + 100.0, rect.right() - 100.0);
        // Clear of the handles (radius 6) and of the tape bar at the top.
        let room_from = self.study.toolbar.map_or(rect.top(), |bar| bar.bottom());
        let (pivot, at) = if top.y - 14.0 - (lk.btn + 12.0) > room_from {
            (Align2::CENTER_BOTTOM, pos2(x, top.y - 14.0))
        } else {
            (Align2::CENTER_TOP, pos2(x, bottom.y + 14.0))
        };
        let mut action = None;
        let icons = &mut self.text_icons;
        let bar = egui::Area::new(ui.scope_id().with("tape_bar"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                if !allow {
                    ui.disable();
                }
                ui.set_clip_rect(rect);
                lk.frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        for item in [Item::Duplicate, Item::Copy, Item::Cut, Item::Delete] {
                            let entry = Entry {
                                item,
                                enabled: true,
                            };
                            if super::sel_bar::common_button(ui, icons, entry, lk) {
                                action = Some(item);
                            }
                        }
                    });
                });
            });
        self.study.tape_bar = Some(bar.response.rect.intersect(rect));
        if let Some(item) = action {
            self.tape_bar_action(item);
        }
    }

    /// A button of the bar at the chosen tape. Copy and cut go the clipboard's usual way (it takes the chosen tape
    /// while nothing else is selected); a duplicate lands beside it and becomes the chosen tape.
    pub(super) fn tape_bar_action(&mut self, item: kritzel_core::selection_bar::Item) {
        use super::clipboard::ClipboardAction;
        use kritzel_core::selection_bar::Item;
        match item {
            Item::Duplicate => {
                if let Some(id) = self.study.selected.clone() {
                    self.sel = vec![id];
                    self.duplicate_sel();
                    // Only borrowed as the selection, also when pasting failed.
                    self.sel.clear();
                }
            }
            Item::Copy => self.pending_clipboard = Some(ClipboardAction::Copy),
            Item::Cut => self.pending_clipboard = Some(ClipboardAction::Cut),
            Item::Delete => self.study_action(Action::Delete),
            _ => {}
        }
    }

    /// Tape bar (while covering) and study bar (in study mode), both in the place of the tool row. User wish
    /// 2026-12-11: one header button for both; the tape bar chooses the tape's palette and goes into the study mode,
    /// the study bar has a toggle each for the page and the notebook and goes back to the tape.
    pub(super) fn study_toolbar(&mut self, ui: &Ui, th: &Theme, rect: Rect, allow: bool) {
        self.study.toolbar = None;
        let active = self.study.state.active;
        if !active && !self.study.covering {
            return;
        }
        let page = self.page_ref().id.clone();
        let total = self.study.covers(&page).len();
        let open = self.study.cached[&page]
            .iter()
            .filter(|c| self.study.state.revealed.contains(&c.id))
            .count();
        // The toggles show the state: open once every cover is revealed, otherwise closed.
        let page_open = total > 0 && open == total;
        let (book_total, book_open) = if active {
            self.study.notebook_counts()
        } else {
            (0, 0)
        };
        let book_all_open = book_total > 0 && book_open == book_total;
        // With a single page (or the endless canvas) the page toggle already covers the notebook.
        let one_page = self.is_endless_page() || self.file.meta.pages.len() <= 1;
        let mut action = None;
        let (folded, selected, style, color) = (
            self.study.folded,
            self.study.selected.is_some(),
            self.study.style,
            self.study.color,
        );
        let (pens, tape, tape_index, choices) = (
            &self.palette,
            &self.tape_palette,
            self.tape_palette_index,
            &self.palette_choices,
        );
        // Goodnotes style: the colors of the tool row (modern: neutral selection).
        let (goodnotes, modern) = (self.goodnotes, self.row_modern);
        let workspace_tape = self.goodnotes_view && !active;
        let row_theme = if goodnotes { self.row_theme(th) } else { *th };
        let th = &row_theme;
        let bar = egui::Area::new(ui.scope_id().with("study_toolbar"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(rect.center_top() + vec2(0.0, 8.0))
            .show(ui.ctx(), |ui| {
                if !allow {
                    ui.disable();
                }
                ui.set_clip_rect(rect);
                ui.set_max_width((rect.width() - 24.0).max(100.0));
                // Like Android `StudyBar`: semi-transparent surface, radius 24, icons above the labels. In the Goodnotes
                // style it takes the look of the tool row it replaces there (light row, or the glass of the favorites).
                let (fill, stroke, radius) = match (goodnotes, modern) {
                    (true, true) => (
                        if th.dark {
                            Color32::from_rgba_unmultiplied(0x1E, 0x1F, 0x24, 190)
                        } else {
                            Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 194)
                        },
                        th.line,
                        24,
                    ),
                    (true, false) => (th.surface2, th.line2, 16),
                    _ => (th.surface.gamma_multiply(0.62), th.line, 24),
                };
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, stroke))
                    .corner_radius(CornerRadius::same(radius))
                    .shadow(if goodnotes {
                        egui::epaint::Shadow {
                            offset: [0, 3],
                            blur: 10,
                            spread: 0,
                            color: Color32::from_black_alpha(if th.dark { 90 } else { 34 }),
                        }
                    } else {
                        egui::epaint::Shadow::NONE
                    })
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let icons = &mut self.text_icons;
                        let render_items = |ui: &mut Ui| {
                            if active && folded {
                                if bar_item(
                                    ui,
                                    icons,
                                    th,
                                    "a_school",
                                    "Lernmodus",
                                    true,
                                    true,
                                    false,
                                )
                                .clicked()
                                {
                                    self.study.folded = false;
                                }
                            } else if active {
                                // The count carries the mode: tapping a cover reveals it (user wish 2026-12-12: the
                                // "Aufdecken" button only showed that, so its icon now stands left of the count).
                                let (mark, _) =
                                    ui.allocate_exact_size(vec2(34.0, 46.0), Sense::hover());
                                icons.paint(
                                    ui.painter(),
                                    mark.center(),
                                    22.0,
                                    "mi_TouchApp",
                                    th.acc,
                                );
                                ui.label(
                                    egui::RichText::new(crate::i18n::trs(if total == 0 {
                                        "Keine Abdeckung\nauf dieser Seite".to_string()
                                    } else {
                                        format!("{open} von {total}\naufgedeckt")
                                    }))
                                    .font(font(12.5, W::Medium))
                                    // In the text color of the bar's labels: accent blue on the grey bar of the
                                    // dark and modern looks was hard to read (UX check 2026-12-12, contrast ~1.7:1).
                                    .color(th.ink),
                                );
                                ui.add_space(8.0);
                                let (icon, label) = if page_open {
                                    ("mi_Visibility", "Seite auf")
                                } else {
                                    ("mi_VisibilityOff", "Seite zu")
                                };
                                if bar_item(ui, icons, th, icon, label, false, total > 0, false)
                                    .clicked()
                                {
                                    action = Some(Action::RevealPage(!page_open));
                                }
                                if !one_page {
                                    let (icon, label) = if book_all_open {
                                        ("g_bookOpen", "Heft auf")
                                    } else {
                                        ("g_bookClosed", "Heft zu")
                                    };
                                    if bar_item(
                                        ui,
                                        icons,
                                        th,
                                        icon,
                                        label,
                                        false,
                                        book_total > 0,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(Action::RevealNotebook(!book_all_open));
                                    }
                                }
                                if bar_item(
                                    ui,
                                    icons,
                                    th,
                                    "mi_ExpandLess",
                                    "Zuklappen",
                                    false,
                                    true,
                                    false,
                                )
                                .clicked()
                                {
                                    self.study.folded = true;
                                }
                                if bar_item(
                                    ui,
                                    icons,
                                    th,
                                    "ag_cover",
                                    "Abdeckband",
                                    false,
                                    true,
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(Action::Tape);
                                }
                            } else {
                                // The workspace keeps its selected tape tool beside the tape colors.
                                if workspace_tape
                                    && crate::widgets::icon_button(
                                        ui,
                                        th,
                                        icons,
                                        "workspace_tape",
                                        true,
                                        "Klebeband",
                                    )
                                    .clicked()
                                {
                                    action = Some(Action::Done);
                                }
                                let palette_button = bar_item(
                                    ui,
                                    icons,
                                    th,
                                    "mi_Palette",
                                    "Farbe",
                                    false,
                                    true,
                                    false,
                                );
                                egui::Popup::menu(&palette_button)
                                    .app_menu()
                                    .frame(super::pointer::menu_frame(ui, th))
                                    .show(|ui| {
                                        ui.set_width(300.0);
                                        super::pointer::menu_caption(
                                            ui,
                                            th,
                                            "Palette für Abdeckband",
                                        );
                                        egui::ScrollArea::vertical().max_height(360.0).show(
                                            ui,
                                            |ui| {
                                                if crate::color_picker::palette_row(
                                                    ui,
                                                    th,
                                                    "Wie Stift",
                                                    pens,
                                                    tape_index.is_none(),
                                                )
                                                .clicked()
                                                {
                                                    action = Some(Action::SetPalette(None));
                                                    ui.close();
                                                }
                                                for (index, name, colors) in choices {
                                                    if crate::color_picker::palette_row(
                                                        ui,
                                                        th,
                                                        name,
                                                        colors,
                                                        tape_index == Some(*index),
                                                    )
                                                    .clicked()
                                                    {
                                                        action =
                                                            Some(Action::SetPalette(Some(*index)));
                                                        ui.close();
                                                    }
                                                }
                                            },
                                        );
                                        super::pointer::menu_separator(ui, th);
                                        if super::pointer::menu_row(
                                            ui,
                                            icons,
                                            th,
                                            "mi_Palette",
                                            "Farbpalette bearbeiten",
                                            "",
                                            true,
                                        )
                                        .clicked()
                                        {
                                            action = Some(Action::EditPalette);
                                            ui.close();
                                        }
                                    });
                                for &c in tape {
                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
                                    if (color as u32 | 0xFF00_0000) == c {
                                        ui.painter().circle_stroke(
                                            r.center(),
                                            16.5,
                                            Stroke::new(2.5, th.acc),
                                        );
                                    }
                                    ui.painter().circle_filled(r.center(), 13.0, argb(c));
                                    ui.painter().circle_stroke(
                                        r.center(),
                                        13.0,
                                        Stroke::new(0.5, th.line2),
                                    );
                                    if resp.clicked() {
                                        action = Some(Action::SetColor(c as i32));
                                    }
                                }
                                if bar_item(
                                    ui, icons, th, "a_delete", "Löschen", false, selected, false,
                                )
                                .clicked()
                                {
                                    action = Some(Action::Delete);
                                }
                                // The tape's look; the study mode shows it as chosen here.
                                let brush =
                                    bar_item(ui, icons, th, "mi_Brush", "Stil", false, true, false);
                                egui::Popup::menu(&brush)
                                    .app_menu()
                                    .frame(super::pointer::menu_frame(ui, th))
                                    .show(|ui| {
                                        for (i, label) in [
                                            (0, "Washi-Tape"),
                                            (3, "Gepunktet"),
                                            (1, "Schlicht"),
                                            (2, "Markerband"),
                                        ] {
                                            if super::pointer::menu_choice(
                                                ui,
                                                icons,
                                                th,
                                                label,
                                                style == i,
                                            )
                                            .clicked()
                                            {
                                                action = Some(Action::SetStyle(i));
                                                ui.close();
                                            }
                                        }
                                    });
                                if bar_item(
                                    ui,
                                    icons,
                                    th,
                                    "a_school",
                                    "Lernmodus",
                                    false,
                                    true,
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(Action::Start);
                                }
                            }
                            let (icon, label, leave) = if active {
                                ("mi_Close", "Beenden", Action::End)
                            } else {
                                ("mi_Check", "Fertig", Action::Done)
                            };
                            if !workspace_tape
                                && bar_item(ui, icons, th, icon, label, false, true, false)
                                    .clicked()
                            {
                                action = Some(leave);
                            }
                        };
                        if workspace_tape {
                            ui.horizontal_wrapped(render_items);
                        } else {
                            ui.horizontal(render_items);
                        }
                    });
            });
        self.study.toolbar = Some(bar.response.rect.intersect(rect));
        if let Some(action) = action {
            self.study_action(action);
            if workspace_tape {
                ui.ctx().request_repaint();
            }
        }
    }

    pub(super) fn paint_study_covers(
        &mut self,
        painter: &egui::Painter,
        cx: &CanvasFrame,
        th: &Theme,
    ) {
        if self.file.entry(ENTRY).is_none() && self.study.drag.is_none() {
            return;
        }
        // Tape in a lasso selection follows the running move, scale or turn (user wish 2026-12-12).
        let preview = (!self.sel.is_empty())
            .then(|| self.selection_preview())
            .flatten();
        for (index, view) in self.drawn_pages(cx.rect, cx.view, 0.0) {
            let page = &self.file.meta.pages[index].id;
            self.study.covers(page);
            let live = (index == self.page)
                .then(|| {
                    self.study
                        .drag
                        .as_ref()
                        .and_then(|(drag, _)| drag.preview())
                })
                .flatten();
            for cover in self.study.cached[page]
                .iter()
                .filter(|cover| live.is_none_or(|live| live.id != cover.id))
                .chain(live)
            {
                let selected = index == self.page
                    && self.study.covering
                    && self.study.selected.as_ref() == Some(&cover.id);
                let look = if !self.study.state.active {
                    Look::Edit
                } else if self.study.state.revealed.contains(&cover.id) {
                    Look::Open
                } else {
                    Look::Closed
                };
                let moving = preview
                    .filter(|_| index == self.page && self.sel.contains(&cover.id))
                    .and_then(|tf| cover.transformed(tf));
                let cover = moving.as_ref().unwrap_or(cover);
                paint_cover(painter, view, cover, look, self.study.style, selected, th);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Edit,
    Open,
    Closed,
}

pub(super) fn paint_cover(
    painter: &egui::Painter,
    view: View,
    cover: &Cover,
    look: Look,
    style: i32,
    selected: bool,
    th: &Theme,
) {
    let bounds = cover.bounds();
    let map = |x: f64, y: f64| view.to_screen(x as f32, y as f32);
    let rect = Rect::from_min_max(map(bounds.l, bounds.t), map(bounds.r, bounds.b));
    if !rect.is_finite() || !painter.clip_rect().expand(12.0).intersects(rect) {
        return;
    }
    let [_, r, g, b] = (cover.c as u32).to_be_bytes();
    let color = |alpha| Color32::from_rgba_unmultiplied(r, g, b, alpha);
    let fill = color(match look {
        Look::Edit => 120,
        Look::Open => 28,
        Look::Closed => 255,
    });
    if style == 1 || cover.w.min(cover.h) < 1.6 {
        let round = (3.5 * view.zoom)
            .min(rect.width().min(rect.height()) / 2.0)
            .round() as u8;
        painter.rect_filled(rect, round, fill);
    } else {
        let outline = cover.outline();
        let outline: Vec<_> = outline
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[x, y]| map(*x, *y))
            .collect();
        let center = Rect::from_min_max(outline[0], pos2(outline[1].x, rect.bottom()));
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(center, fill);
        // The core outline consists of two straight edges and even serrations along the sides.
        let half = (outline.len() - 2) / 2;
        for side in [&outline[1..=half + 1], &outline[half + 2..]] {
            for points in side.windows(3).step_by(2) {
                let first = mesh.vertices.len() as u32;
                for &point in points {
                    mesh.colored_vertex(point, fill);
                }
                mesh.add_triangle(first, first + 1, first + 2);
            }
        }
        painter.add(Shape::mesh(mesh));
        if look != Look::Open {
            let contrast = if look == Look::Closed { 70 } else { 40 };
            if style == 0 {
                let stripe_clip = center.intersect(painter.clip_rect());
                if stripe_clip.is_positive() {
                    let stripes = painter.with_clip_rect(stripe_clip);
                    let height = stripe_clip.height();
                    let start = stripe_clip.left() - height;
                    let count = (((stripe_clip.width() + height) / 9.0).ceil() as usize).min(4096);
                    for i in 0..count {
                        let x = start + i as f32 * 9.0;
                        stripes.line_segment(
                            [
                                pos2(x, stripe_clip.bottom()),
                                pos2(x + height, stripe_clip.top()),
                            ],
                            Stroke::new(2.6, Color32::from_white_alpha(contrast)),
                        );
                    }
                }
            } else if style == 3 {
                // Dotted tape (user wish 2026-12-12): white polka dots in staggered rows, anchored to the tape so
                // they move with it, sized with the zoom; skipped once they would be too small to see.
                let step = 14.0 * view.zoom;
                let dot_clip = center.intersect(painter.clip_rect());
                if step >= 5.0 && dot_clip.is_positive() {
                    let dots = painter.with_clip_rect(dot_clip);
                    let (row_h, radius) = (step * 0.866, step * 0.21);
                    let alpha = if look == Look::Closed { 170 } else { 120 };
                    let first_row =
                        ((dot_clip.top() - center.top()) / row_h).floor().max(0.0) as i64;
                    let last_row = ((dot_clip.bottom() - center.top()) / row_h).ceil() as i64;
                    let mut left = 4096_i64;
                    'rows: for row in first_row..=last_row {
                        let y = center.top() + row_h * (row as f32 + 0.5);
                        let shift = if row % 2 == 0 { 0.5 } else { 1.0 };
                        let first = ((dot_clip.left() - center.left()) / step - shift)
                            .floor()
                            .max(0.0);
                        let mut x = center.left() + step * (first + shift);
                        while x <= dot_clip.right() + radius {
                            dots.circle_filled(
                                pos2(x, y),
                                radius,
                                Color32::from_white_alpha(alpha),
                            );
                            x += step;
                            left -= 1;
                            if left == 0 {
                                break 'rows;
                            }
                        }
                    }
                }
            } else {
                let shine = Rect::from_min_max(
                    pos2(center.left(), rect.top() + rect.height() * 0.16),
                    pos2(center.right(), rect.top() + rect.height() * 0.40),
                );
                painter.rect_filled(
                    shine,
                    CornerRadius::ZERO,
                    Color32::from_white_alpha(contrast),
                );
            }
            painter.add(Shape::closed_line(outline, Stroke::new(1.0, color(200))));
        }
    }
    if look == Look::Open {
        let stroke = Stroke::new(1.6, color(200));
        if rect.width() + rect.height() < 8192.0 {
            painter.extend(Shape::dashed_line(
                &[
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ],
                stroke,
                5.0,
                4.0,
            ));
        } else {
            painter.rect_stroke(rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        }
    }
    if selected {
        painter.rect_stroke(
            rect.expand(3.0),
            CornerRadius::ZERO,
            Stroke::new(1.5, th.acc),
            StrokeKind::Inside,
        );
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ] {
            painter.circle(corner, 6.0, Color32::WHITE, Stroke::new(1.6, th.acc));
        }
    }
}

/// Icon above the label like Android `BarItem`: 22 dp icon, small text, active with a blue background.
#[allow(clippy::too_many_arguments)]
pub(super) fn bar_item(
    ui: &mut Ui,
    icons: &mut Icons,
    th: &Theme,
    icon: &'static str,
    label: &str,
    on: bool,
    enabled: bool,
    slashed: bool,
) -> egui::Response {
    let label_w = ui
        .painter()
        .layout_no_wrap(crate::i18n::tx(label), font(11.0, W::Medium), th.ink)
        .size()
        .x;
    let (r, resp) = ui.allocate_exact_size(
        vec2((label_w + 20.0).max(52.0), 46.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let col = if on {
        th.acc
    } else if enabled {
        th.ink
    } else {
        th.ink.gamma_multiply(0.35)
    };
    if on {
        ui.painter()
            .rect_filled(r, CornerRadius::same(12), th.acc.gamma_multiply(0.16));
    } else if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(12), th.hover());
    }
    let at = r.center_top() + vec2(0.0, 15.0);
    icons.paint(ui.painter(), at, 22.0, icon, col);
    if slashed {
        ui.painter().line_segment(
            [at + vec2(-8.0, -8.0), at + vec2(8.0, 8.0)],
            Stroke::new(1.8, col),
        );
    }
    ui.painter().text(
        r.center_bottom() - vec2(0.0, 8.0),
        Align2::CENTER_CENTER,
        crate::i18n::tx(label),
        font(11.0, W::Medium),
        col,
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, touch};
    use super::*;

    fn pen(phase: Phase, pos: Pos2, time: f64) -> crate::pen::Sample {
        crate::pen::Sample {
            src: Source::Stift,
            ..touch(phase, pos, time)
        }
    }

    fn drag(editor: &mut Editor, ctx: &egui::Context, start: Pos2, end: Pos2) {
        frame_with(
            editor,
            ctx,
            vec![],
            vec![
                pen(Phase::Down, start, 0.0),
                pen(Phase::Move, end, 80.0),
                pen(Phase::Up, end, 150.0),
            ],
        );
    }

    #[test]
    fn cover_tool_draws_edits_and_preserves_the_sidecar_through_undo_and_archive() {
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let unknown = br#"{"v":1,"future":true,"pages":{"p1":[{"future":"entry"}]}}"#.to_vec();
        editor.file.set_entry(ENTRY, unknown.clone());
        editor.study = StudyEditor::new(&editor.file);
        let ctx = egui::Context::default();
        editor.toggle_cover_tool();
        drag(&mut editor, &ctx, pos2(175.0, 190.0), pos2(295.0, 260.0));
        let data = editor.file.study_data().unwrap();
        let first = data.covers("p1").remove(0);
        assert_eq!((first.w, first.h), (120.0, 70.0));
        assert!(editor.elements().is_empty());
        assert_eq!(editor.undo.len(), 1);
        drag(&mut editor, &ctx, pos2(235.0, 225.0), pos2(265.0, 235.0));
        let moved = editor.file.study_data().unwrap().covers("p1").remove(0);
        assert_eq!((moved.x - first.x, moved.y - first.y), (30.0, 10.0));
        assert_eq!(moved.id, first.id);
        editor.do_undo();
        assert_eq!(editor.file.study_data().unwrap().covers("p1"), [first]);
        editor.do_undo();
        assert_eq!(editor.file.entry(ENTRY), Some(unknown.as_slice()));
        editor.do_redo();
        editor.do_redo();
        let file = KritzelFile::read(&editor.file.write().unwrap()).unwrap();
        assert_eq!(file.study_data().unwrap().covers("p1"), [moved]);
        let json: serde_json::Value = serde_json::from_slice(file.entry(ENTRY).unwrap()).unwrap();
        assert_eq!(json["future"], true);
        assert_eq!(json["pages"]["p1"][1]["future"], "entry");
    }

    #[test]
    fn a_finger_moves_a_tape_but_pans_on_empty_space() {
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.toggle_cover_tool();
        drag(&mut editor, &ctx, pos2(175.0, 190.0), pos2(295.0, 260.0));
        let first = editor.file.study_data().unwrap().covers("p1").remove(0);
        let finger = |editor: &mut Editor, start: Pos2, end: Pos2| {
            frame_with(
                editor,
                &ctx,
                vec![],
                vec![
                    touch(Phase::Down, start, 300.0),
                    touch(Phase::Move, end, 380.0),
                    touch(Phase::Up, end, 450.0),
                ],
            );
        };
        // On the tape: it moves.
        finger(&mut editor, pos2(235.0, 225.0), pos2(265.0, 235.0));
        let moved = editor.file.study_data().unwrap().covers("p1").remove(0);
        assert_eq!((moved.x - first.x, moved.y - first.y), (30.0, 10.0));
        // On empty space: no new tape.
        finger(&mut editor, pos2(420.0, 420.0), pos2(500.0, 480.0));
        assert_eq!(editor.file.study_data().unwrap().covers("p1").len(), 1);
    }

    /// User wish 2026-12-12: a finger tap beside the tapes lets go of the chosen one; a swipe still only pans.
    #[test]
    fn a_finger_tap_beside_the_tapes_lets_go_of_the_chosen_one() {
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.toggle_cover_tool();
        drag(&mut editor, &ctx, pos2(175.0, 190.0), pos2(295.0, 260.0));
        assert!(editor.study.selected.is_some());
        let (from, to) = (pos2(420.0, 420.0), pos2(500.0, 480.0));
        frame_with(
            &mut editor,
            &ctx,
            vec![],
            vec![
                touch(Phase::Down, from, 300.0),
                touch(Phase::Move, to, 380.0),
                touch(Phase::Up, to, 450.0),
            ],
        );
        assert!(
            editor.study.selected.is_some(),
            "a swipe keeps the tape chosen"
        );
        frame_with(
            &mut editor,
            &ctx,
            vec![],
            vec![
                touch(Phase::Down, from, 600.0),
                touch(Phase::Up, from, 650.0),
            ],
        );
        assert!(editor.study.selected.is_none(), "a tap lets go of it");
        assert!(editor.study.covering, "the tape tool stays on");
    }

    /// Visual check of the four tape looks (washi, dotted, plain, marker tape) while editing, covered and revealed.
    /// `cargo test -p kritzel-desktop --lib tape_styles_snapshot -- --ignored` → `target/onenote-qa/abdeckband-stile.png`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn tape_styles_snapshot() {
        use crate::qa_render;
        let (w, h) = (896.0, 560.0);
        let ctx = egui::Context::default();
        let colors = [0xFFF8_BBD0_u32, 0xFFD1_C4E9, 0xFFB3_E5FC, 0xFFFF_E0B2];
        let mut output: Option<egui::FullOutput> = None;
        for i in 0..3 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, i), |ui| {
                let painter = ui.painter();
                painter.rect_filled(ui.max_rect(), 0.0, Color32::WHITE);
                let view = View {
                    origin: pos2(0.0, 0.0),
                    zoom: 1.0,
                };
                for (row, style) in [0, 3, 1, 2].into_iter().enumerate() {
                    for (col, look) in [Look::Edit, Look::Closed, Look::Open]
                        .into_iter()
                        .enumerate()
                    {
                        let (x, y) = (30.0 + col as f64 * 290.0, 30.0 + row as f64 * 130.0);
                        let color = colors[(row + col) % colors.len()] as i64;
                        let cover = Cover::from_drag(
                            format!("{row}{col}"),
                            (x, y),
                            (x + 250.0, y + 80.0),
                            color,
                        )
                        .unwrap();
                        paint_cover(painter, view, &cover, look, style, false, &Theme::LIGHT);
                    }
                }
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, "abdeckband-stile");
    }

    /// User wish 2026-12-12: Delete or Backspace removes the chosen tape, one undo step.
    #[test]
    fn delete_and_backspace_remove_the_chosen_tape() {
        use super::super::test_util::key;
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.toggle_cover_tool();
        for k in [egui::Key::Delete, egui::Key::Backspace] {
            drag(&mut editor, &ctx, pos2(175.0, 190.0), pos2(295.0, 260.0));
            assert_eq!(editor.file.study_data().unwrap().covers("p1").len(), 1);
            frame_with(
                &mut editor,
                &ctx,
                vec![key(k, egui::Modifiers::NONE)],
                vec![],
            );
            assert!(
                editor.file.study_data().unwrap().covers("p1").is_empty(),
                "{k:?} removes the tape"
            );
            assert!(editor.study.selected.is_none());
        }
        editor.do_undo();
        assert_eq!(editor.file.study_data().unwrap().covers("p1").len(), 1);
    }

    #[test]
    fn study_taps_and_navigation_do_not_write() {
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.toggle_cover_tool();
        drag(&mut editor, &ctx, pos2(170.0, 190.0), pos2(290.0, 260.0));
        let id = editor.study.selected.clone().unwrap();
        editor.set_study_mode(true);
        let point = pos2(220.0, 220.0);
        let tap = |editor: &mut Editor| {
            frame_with(
                editor,
                &ctx,
                vec![],
                vec![
                    touch(Phase::Down, point, 200.0),
                    touch(Phase::Up, point, 220.0),
                ],
            )
        };
        tap(&mut editor);
        assert!(editor.study.state.revealed.contains(&id));
        tap(&mut editor);
        assert!(!editor.study.state.revealed.contains(&id));
        // The study bar has no write mode (user wish 2026-12-11): the pen never writes here.
        drag(&mut editor, &ctx, pos2(400.0, 340.0), pos2(490.0, 355.0));
        assert!(editor.elements().is_empty());
        editor.set_study_mode(false);
        editor.set_study_mode(true);
        assert!(editor.study.state.revealed.is_empty());
    }

    /// Example notebook for the tape and study mode workflow (user wish 2026-12-11): three pages of questions, the
    /// answers under tape, so the page and notebook toggles of the study bar can be tried.
    /// `cargo test -p kritzel-desktop --lib example_notebook_study -- --ignored`, stored under
    /// `claude/beispiele/lernmodus/`.
    #[test]
    #[ignore]
    fn example_notebook_study() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/lernmodus");
        std::fs::create_dir_all(&dir).unwrap();
        let pages = [
            (
                "p1",
                "Hauptstädte",
                [
                    ("Frankreich", "Paris"),
                    ("Italien", "Rom"),
                    ("Kanada", "Ottawa"),
                ],
            ),
            (
                "p2",
                "Rechnen",
                [("7 · 8", "56"), ("144 : 12", "12"), ("15 % von 80", "12")],
            ),
            (
                "p3",
                "Englisch",
                [
                    ("der Schmetterling", "butterfly"),
                    ("die Ameise", "ant"),
                    ("das Eichhörnchen", "squirrel"),
                ],
            ),
        ];
        let meta_pages: Vec<_> = pages
            .iter()
            .map(|(id, ..)| serde_json::json!({"id": id, "w": 595, "h": 842, "tpl": "LINED"}))
            .collect();
        let mut file = KritzelFile::new(
            serde_json::from_value(serde_json::json!({
                "id": "beispiel-lernmodus",
                "title": "Beispiel: Lernmodus",
                "folder": "",
                "pages": meta_pages,
            }))
            .unwrap(),
        );
        let ink = -14540254;
        let text = |id: String, text: &str, x: f64, y: f64, size: f64| serde_json::json!({"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink});
        // Tape colors as in the standard palette: blue, green, orange.
        let colors = [0xFF1E_6BFFu32, 0xFF1F_A35Bu32, 0xFFF0_8A1Eu32];
        for (n, (page, title, questions)) in pages.iter().enumerate() {
            let mut elements = vec![text(format!("{page}-t"), title, 60.0, 60.0, 24.0)];
            for (i, (question, answer)) in questions.iter().enumerate() {
                let y = 140.0 + i as f64 * 90.0;
                elements.push(text(format!("{page}-q{i}"), question, 60.0, y, 18.0));
                elements.push(text(format!("{page}-a{i}"), answer, 320.0, y, 18.0));
                let cover = Cover::from_drag(
                    format!("{page}-band{i}"),
                    (305.0, y - 8.0),
                    (520.0, y + 34.0),
                    colors[n] as i32 as i64,
                )
                .unwrap();
                file.put_cover(page, cover).unwrap();
            }
            file.pages.entry((*page).into()).or_default().elements =
                serde_json::from_value(serde_json::Value::Array(elements)).unwrap();
        }
        let path = dir.join("Beispiel Lernmodus.kritzel");
        kritzel_core::storage::save_archive(&file, &path).unwrap();
        let back = kritzel_core::storage::read_archive(&path).unwrap();
        assert_eq!(back.meta.pages.len(), 3);
        assert_eq!(back.study_data().unwrap().all_ids().len(), 9);
    }

    fn tape(id: &str, at: f64) -> Cover {
        Cover::from_drag(id.into(), (at, at), (at + 100.0, at + 40.0), 0xFF00_66FF).unwrap()
    }

    fn lasso(editor: &mut Editor, ctx: &egui::Context, from: Pos2, to: Pos2) {
        editor.select_tool(Tool::Lasso);
        editor.lasso_rect = true;
        drag(editor, ctx, from, to);
    }

    fn covers(editor: &Editor) -> Vec<Cover> {
        editor
            .file
            .study_data()
            .map(|data| data.covers("p1"))
            .unwrap_or_default()
    }

    fn ink_color(editor: &Editor) -> i64 {
        match &editor.elements()[0] {
            Element::Stroke(stroke) => stroke.c,
            other => panic!("{other:?}"),
        }
    }

    /// User wish 2026-12-12: the lasso takes tape (filter "Abdeckband"), and the tape moves, takes the color and goes
    /// with the ink, each time as one undo step.
    #[test]
    fn the_lasso_takes_tape_and_it_follows_the_ink() {
        use kritzel_core::selection::{Command, Transform};
        let ink = serde_json::json!([
            {"t": "s", "id": "ink", "pen": "BALLPOINT", "c": 0, "w": 2, "p": [110, 110, 0.5, 150, 130, 0.5]}
        ]);
        let mut editor = editor_with(ink, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.add_cover(tape("t", 200.0));
        editor.undo.clear();
        let (from, to) = (pos2(80.0, 80.0), pos2(420.0, 420.0));
        editor.select_tape = false;
        lasso(&mut editor, &ctx, from, to);
        assert_eq!(editor.sel, ["ink"], "the filter is off");
        editor.select_tape = true;
        lasso(&mut editor, &ctx, from, to);
        assert!(editor.sel.contains(&"ink".into()) && editor.sel.contains(&"t".into()));
        let frame = editor.sel_bounds().unwrap();
        assert!(
            frame.l <= 110.0 && frame.r >= 300.0 && frame.b >= 240.0,
            "{frame:?}"
        );
        assert_eq!(editor.sel_layout().count, Some(2));
        let shift = Transform {
            dx: 10.0,
            dy: 20.0,
            ..Default::default()
        };
        editor.apply_touch_command(Command::Transform { transform: shift });
        assert_eq!((covers(&editor)[0].x, covers(&editor)[0].y), (210.0, 220.0));
        editor.apply_touch_command(Command::Recolor { color: -65536 });
        assert_eq!((covers(&editor)[0].c, ink_color(&editor)), (-65536, -65536));
        assert_eq!(editor.undo.len(), 2, "one step each");
        editor.do_undo();
        assert_eq!((covers(&editor)[0].c, ink_color(&editor)), (0xFF00_66FF, 0));
        editor.do_undo();
        assert_eq!((covers(&editor)[0].x, covers(&editor)[0].y), (200.0, 200.0));
        // Delete takes both, and undo brings both back.
        lasso(&mut editor, &ctx, from, to);
        frame_with(
            &mut editor,
            &ctx,
            vec![super::super::test_util::key(
                egui::Key::Delete,
                egui::Modifiers::NONE,
            )],
            vec![],
        );
        assert!(editor.elements().is_empty() && covers(&editor).is_empty());
        editor.do_undo();
        assert_eq!((editor.elements().len(), covers(&editor).len()), (1, 1));
    }

    /// Duplicating and copying a lasso selection with tape: the copies land together, one undo step.
    #[test]
    fn duplicate_and_paste_bring_the_tape_along() {
        use super::super::clipboard::ClipboardAction;
        let ink = serde_json::json!([
            {"t": "s", "id": "ink", "pen": "BALLPOINT", "c": 0, "w": 2, "p": [110, 110, 0.5, 150, 130, 0.5]}
        ]);
        let mut editor = editor_with(ink, Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.add_cover(tape("t", 200.0));
        editor.undo.clear();
        lasso(&mut editor, &ctx, pos2(80.0, 80.0), pos2(420.0, 420.0));
        editor.duplicate_sel();
        assert_eq!((editor.elements().len(), covers(&editor).len()), (2, 2));
        assert_eq!(
            editor.sel.len(),
            2,
            "the copies are selected: {:?}",
            editor.sel
        );
        assert!(editor.sel_covers().iter().all(|c| c.id != "t"));
        assert_eq!(editor.undo.len(), 1);
        editor.do_undo();
        assert_eq!((editor.elements().len(), covers(&editor).len()), (1, 1));
        lasso(&mut editor, &ctx, pos2(80.0, 80.0), pos2(420.0, 420.0));
        editor.clipboard_action(ClipboardAction::Copy).unwrap();
        assert_eq!(editor.clipboard.as_ref().unwrap().covers.len(), 1);
        editor.clipboard_action(ClipboardAction::Paste).unwrap();
        assert_eq!((editor.elements().len(), covers(&editor).len()), (2, 2));
    }

    /// User wish 2026-12-12: the bar at the chosen tape duplicates, copies, cuts and deletes it; the tape tool stays.
    #[test]
    fn the_tape_bar_duplicates_copies_cuts_and_deletes_the_chosen_tape() {
        use super::super::clipboard::ClipboardAction;
        use kritzel_core::selection_bar::Item;
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        editor.toggle_cover_tool();
        drag(&mut editor, &ctx, pos2(175.0, 190.0), pos2(295.0, 260.0));
        let first = editor.study.selected.clone().unwrap();
        editor.tape_bar_action(Item::Duplicate);
        let copy = editor.study.selected.clone().unwrap();
        assert_ne!(copy, first, "the copy is the chosen tape");
        assert_eq!(covers(&editor).len(), 2);
        assert!(editor.study.covering && editor.sel.is_empty());
        assert!(editor.tool == Tool::Pen("BALLPOINT"), "the tape tool stays");
        // Copy and paste (the bar hands both to the clipboard).
        editor.tape_bar_action(Item::Copy);
        let copy_action = editor.pending_clipboard.take();
        assert!(matches!(copy_action, Some(ClipboardAction::Copy)));
        editor.clipboard_action(ClipboardAction::Copy).unwrap();
        assert!(
            editor.sel.is_empty(),
            "the copy only borrowed the selection"
        );
        editor.clipboard_action(ClipboardAction::Paste).unwrap();
        assert_eq!(covers(&editor).len(), 3);
        assert!(editor.study.covering && editor.sel.is_empty());
        assert!(editor.tool == Tool::Pen("BALLPOINT"));
        // Cut and delete.
        editor.tape_bar_action(Item::Cut);
        assert!(matches!(
            editor.pending_clipboard.take(),
            Some(ClipboardAction::Cut)
        ));
        editor.clipboard_action(ClipboardAction::Cut).unwrap();
        assert_eq!(covers(&editor).len(), 2);
        assert!(editor.study.selected.is_none() && editor.sel.is_empty());
        editor.study.selected = Some(first.clone());
        editor.tape_bar_action(Item::Delete);
        assert_eq!(covers(&editor).len(), 1);
        assert!(covers(&editor).iter().all(|c| c.id != first));
    }

    #[test]
    fn the_notebook_toggle_opens_every_page_and_the_tape_button_leads_back() {
        let mut editor = super::super::test_util::editor_pages(2, Tool::Pen("BALLPOINT"));
        editor.add_cover(tape("a", 100.0));
        editor.page = 1;
        editor.add_cover(tape("b", 200.0));
        editor.set_study_mode(true);
        assert_eq!(editor.study.notebook_counts(), (2, 0));
        editor.study_action(Action::RevealNotebook(true));
        assert_eq!(editor.study.notebook_counts(), (2, 2));
        editor.study_action(Action::RevealNotebook(false));
        assert_eq!(editor.study.notebook_counts(), (2, 0));
        // The page toggle stays on its page.
        editor.study_action(Action::RevealPage(true));
        assert_eq!(editor.study.notebook_counts(), (2, 1));
        assert!(editor.study.state.revealed.contains("b"));
        // Back to the tape: a new strip counts at once.
        editor.study_action(Action::Tape);
        assert!(editor.study.covering && !editor.study.state.active);
        editor.add_cover(tape("c", 300.0));
        editor.study_action(Action::Start);
        assert!(editor.study.state.active && !editor.study.covering);
        assert_eq!(editor.study.notebook_counts(), (3, 0));
    }

    #[test]
    fn the_header_button_ends_either_mode_and_starts_the_tape() {
        // No separate study button any more; the tape keeps its settings key.
        assert!(!RAIL_ORDER.contains(&7));
        assert_eq!(rail_key(6), "cover");
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        editor.cover_button();
        assert!(editor.study.covering);
        editor.study_action(Action::Start);
        // In study mode the button ends it; afterwards neither mode is on and the button shows the tape again.
        editor.cover_button();
        assert!(!editor.study.covering && !editor.study.state.active);
        editor.cover_button();
        assert!(editor.study.covering);
        editor.cover_button();
        assert!(!editor.study.covering);
    }

    #[test]
    fn the_tape_takes_its_own_palette_and_keeps_it_through_the_settings() {
        use kritzel_core::palette::ALL;
        let mut editor = editor_with(serde_json::json!([]), Tool::Pen("BALLPOINT"));
        let mut settings = kritzel_core::settings::Settings {
            palette_index: 2,
            ..Default::default()
        };
        editor.sync_favorites(&settings);
        assert_eq!(editor.tape_palette, ALL[2].colors, "follows the pens");
        editor.study_action(Action::SetPalette(Some(5)));
        assert_eq!(editor.tape_palette, ALL[5].colors);
        editor.store_preferences(&mut settings).unwrap();
        assert_eq!(settings.tape_palette_index, Some(5));
        assert!(
            settings.separate_palettes(),
            "an own palette switches them on"
        );
        // A new pens' palette leaves the tape's alone; "Wie Stift" follows the pens again.
        editor.choose_palette(3);
        assert_eq!(editor.tape_palette, ALL[5].colors);
        editor.study_action(Action::SetPalette(None));
        assert_eq!(editor.tape_palette, ALL[3].colors);
        editor.store_preferences(&mut settings).unwrap();
        assert_eq!(settings.tape_palette_index, None);
    }
}
