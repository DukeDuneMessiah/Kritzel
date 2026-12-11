//! Optional section tree and page list replacing the Ribbon layout’s notebook tabs.

use super::*;
use crate::i18n::{t, trs};
use crate::library::{QUICK_FOLDER, TabEntry};
use crate::new_menu::{self, New, NewMenu};
use crate::theme::AppMenu;
use egui::Ui;
use std::collections::HashSet;

enum Section {
    Group(String),
    Notebook(TabEntry),
}

struct Row {
    depth: usize,
    title: String,
    color: Color32,
    section: Section,
}

#[derive(Default)]
pub(super) struct Navigation {
    revision: Option<u64>,
    expanded: HashSet<String>,
    folder: Option<String>,
    rows: Vec<Row>,
    collapsed: bool,
    selection: Option<(String, usize)>,
    rename: Option<(String, String)>,
}

impl Navigation {
    pub(super) fn is_expanded(&self) -> bool {
        !self.collapsed
    }

    pub(super) fn toggle(&mut self) {
        self.collapsed = !self.collapsed;
    }

    pub(super) fn modal_open(&self) -> bool {
        self.rename.is_some()
    }

    pub(super) fn dismiss_modal(&mut self) {
        self.rename = None;
    }

    fn sync(&mut self, lib: &Library, folder: &str) {
        if self.folder.as_deref() != Some(folder) {
            self.folder = Some(folder.to_owned());
            let mut prefix = String::new();
            for part in folder.split('/').filter(|part| !part.is_empty()) {
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                if self.expanded.insert(prefix.clone()) {
                    self.revision = None;
                }
            }
        }
        if self.revision != Some(lib.navigation_revision) {
            self.rows.clear();
            self.collect(lib, "", 0);
            if lib.has_quick_notes() {
                self.group(
                    lib,
                    QUICK_FOLDER.into(),
                    t("Schnelle Notizen").into(),
                    Color32::GOLD,
                    0,
                );
            }
            self.revision = Some(lib.navigation_revision);
        }
    }

    fn collect(&mut self, lib: &Library, folder: &str, depth: usize) {
        let (notebooks, groups) = lib.tab_model(folder);
        self.rows.extend(notebooks.into_iter().map(|entry| Row {
            depth,
            title: entry.title.clone(),
            color: entry.color.map_or_else(
                || notebook_tabs::tab_color(&entry.id),
                |rgb| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            ),
            section: Section::Notebook(entry),
        }));
        for group in groups {
            self.group(lib, group.folder, group.name, group.color, depth);
        }
    }

    fn group(&mut self, lib: &Library, path: String, title: String, color: Color32, depth: usize) {
        let open = self.expanded.contains(&path);
        self.rows.push(Row {
            depth,
            title,
            color,
            section: Section::Group(path.clone()),
        });
        if open {
            self.collect(lib, &path, depth + 1);
        }
    }

    fn sections(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        height: f32,
        active: Option<&Path>,
        icons: &mut icons::Icons,
        menu: NewMenu<'static>,
    ) -> Option<SectionAction> {
        let mut action = None;
        egui::ScrollArea::vertical()
            .id_salt("sections")
            .max_height(ui.available_height())
            .show_rows(ui, height, self.rows.len(), |ui, visible| {
                for i in visible {
                    let row = &self.rows[i];
                    let (prefix, selected) = match &row.section {
                        Section::Group(path) => (
                            if self.expanded.contains(path) {
                                "▾"
                            } else {
                                "▸"
                            },
                            false,
                        ),
                        Section::Notebook(entry) => ("", active == Some(entry.path.as_path())),
                    };
                    let response = nav_row(
                        ui,
                        th,
                        &row.title,
                        height,
                        row.depth,
                        prefix,
                        Some(row.color),
                        selected,
                    );
                    if response.clicked() {
                        match &row.section {
                            Section::Group(path) => {
                                if !self.expanded.remove(path) {
                                    self.expanded.insert(path.clone());
                                }
                                self.revision = None;
                            }
                            Section::Notebook(entry) if !selected => {
                                action = Some(SectionAction::Open(entry.path.clone()));
                            }
                            Section::Notebook(_) => {}
                        }
                    }
                    if let Section::Group(folder) = &row.section
                        && folder != QUICK_FOLDER
                    {
                        egui::Popup::context_menu(&response)
                            .app_menu()
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                let menu = NewMenu { folder, ..menu };
                                new_menu::scrolling(ui, NewMenu::WIDTH, |ui| {
                                    if let Some(new) = menu.show(ui, th, icons) {
                                        action = Some(SectionAction::New(new, folder.clone()));
                                    }
                                });
                            });
                    }
                }
            });
        action
    }

    fn pages(&mut self, ui: &mut Ui, th: &Theme, height: f32, ed: &mut Editor) {
        let mut action = None;
        if ui
            .add_sized(
                [ui.available_width(), height],
                egui::Button::new(t("Seite hinzufügen")),
            )
            .clicked()
        {
            action = Some(PageAction::Add);
        }
        let (active_row, pages) = ed.navigation_page_indices();
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("navigation_pages", &ed.file.meta.id))
            .max_height(ui.available_height());
        let selection = (&ed.file.meta.id, active_row);
        if self.selection.as_ref().map(|(id, row)| (id, *row)) != Some(selection) {
            if self
                .selection
                .as_ref()
                .is_some_and(|(id, _)| id != selection.0)
            {
                self.rename = None;
            }
            let stride = height + ui.spacing().item_spacing.y;
            scroll = scroll.vertical_scroll_offset(
                (active_row as f32 * stride - ui.available_height() * 0.5).max(0.0),
            );
            self.selection = Some((selection.0.clone(), active_row));
        }
        scroll.show_rows(ui, height, pages.len(), |ui, visible| {
            for row in visible {
                let index = pages[row];
                let page = &ed.file.meta.pages[index];
                let fallback;
                let title = match page.title() {
                    Some(title) => title,
                    None => {
                        fallback = trs(format!("Seite {}", row + 1));
                        &fallback
                    }
                };
                let response = ui
                    .push_id(&page.id, |ui| {
                        nav_row(
                            ui,
                            th,
                            title,
                            height,
                            page.navigation_depth(),
                            "",
                            None,
                            active_row == row,
                        )
                    })
                    .inner;
                if response.clicked() && ed.current_page_index() != index {
                    action = Some(PageAction::Open(index));
                }
                if let Some(menu) = page_menu(&response, &pages, row, page) {
                    action = Some(menu);
                }
            }
        });
        match action.filter(|_| !ed.drawing()) {
            Some(PageAction::Open(index)) => ed.open_navigation_page(index),
            Some(PageAction::Add) => {
                if let Some(index) = ed.add_navigation_page() {
                    self.rename = Some((ed.file.meta.pages[index].id.clone(), String::new()));
                }
            }
            Some(PageAction::Rename(id, title)) => self.rename = Some((id, title)),
            Some(PageAction::Move(from, to)) => ed.move_page_to(from, to),
            Some(PageAction::Delete(index)) => ed.request_navigation_delete(index),
            None => {}
        }
        if ui.is_enabled()
            && let Some((id, title)) = self.rename.as_mut()
        {
            let modal = crate::material::card(
                ui.ctx(),
                th,
                egui::Id::unique("navigation_rename"),
                340.0,
                |ui| {
                    crate::material::card_title(ui, th, "Seitentitel ändern", None);
                    let input = crate::material::text_field(ui, th, title, "Name (optional)");
                    // The tablet opens its keyboard only after tapping the name field.
                    if !cfg!(target_os = "android")
                        && !input.has_focus()
                        && ui.memory(|m| m.focused().is_none())
                    {
                        input.request_focus();
                    }
                    let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    match crate::material::card_buttons(
                        ui,
                        th,
                        Some("Abbrechen"),
                        "Übernehmen",
                        false,
                    ) {
                        Some(value) => Some(value),
                        None => enter.then_some(true),
                    }
                },
            );
            if modal.inner == Some(true) {
                ed.rename_navigation_page(id, title);
            }
            if modal.inner.is_some() || modal.should_close() {
                self.rename = None;
            }
        }
    }
}

enum SectionAction {
    Open(PathBuf),
    Library,
    New(New, String),
}

/// A note has no pages: its headings take their place.
fn headings(ui: &mut Ui, th: &Theme, height: f32, note: &mut markdown::Note) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        t("Gliederung"),
        font(12.0, W::Semi),
        th.muted,
    );
    let headings = note.outline();
    if headings.is_empty() {
        ui.add_space(2.0);
        let hint = egui::RichText::new(t("Überschriften beginnen mit #."));
        ui.label(hint.color(th.muted).font(font(12.5, W::Regular)));
        return;
    }
    let top = headings.iter().map(|h| h.0).min().unwrap_or(1);
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt(("navigation_headings", &note.path))
        .max_height(ui.available_height())
        .show_rows(ui, height, headings.len(), |ui, visible| {
            for (level, title, at) in &headings[visible] {
                let depth = usize::from(level - top);
                let row = ui.push_id(at, |ui| {
                    nav_row(ui, th, title, height, depth, "", None, false)
                });
                if row.inner.clicked() {
                    chosen = Some(*at);
                }
            }
        });
    if let Some(at) = chosen {
        note.go_to(ui.ctx(), at);
    }
}

enum PageAction {
    Open(usize),
    Add,
    Rename(String, String),
    Move(usize, usize),
    Delete(usize),
}

fn page_menu(
    response: &egui::Response,
    pages: &[usize],
    row: usize,
    page: &kritzel_core::model::PageRef,
) -> Option<PageAction> {
    let mut action = None;
    response.context_menu(|ui| {
        let index = pages[row];
        if ui.button(t("Seitentitel ändern")).clicked() {
            action = Some(PageAction::Rename(
                page.id.clone(),
                page.title().unwrap_or_default().into(),
            ));
        }
        if ui
            .add_enabled(row > 0, egui::Button::new(t("Seite nach oben")))
            .clicked()
        {
            action = Some(PageAction::Move(index, pages[row - 1]));
        }
        if ui
            .add_enabled(
                row + 1 < pages.len(),
                egui::Button::new(t("Seite nach unten")),
            )
            .clicked()
        {
            action = Some(PageAction::Move(index, pages[row + 1]));
        }
        if ui
            .add_enabled(pages.len() > 1, egui::Button::new(t("Seite löschen …")))
            .clicked()
        {
            action = Some(PageAction::Delete(index));
        }
        if action.is_some() {
            ui.close();
        }
    });
    action
}

#[allow(clippy::too_many_arguments)]
fn nav_row(
    ui: &mut Ui,
    th: &Theme,
    title: &str,
    height: f32,
    depth: usize,
    prefix: &str,
    color: Option<Color32>,
    selected: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, title)
    });
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if selected || response.hovered() || response.has_focus() {
        painter.rect_filled(
            rect.shrink2(vec2(3.0, 1.0)),
            6.0,
            if selected { th.accc } else { th.hover() },
        );
    }
    let x = rect.left() + 10.0 + (depth as f32 * 12.0).min(rect.width() * 0.28);
    if let Some(color) = color {
        painter.rect_filled(
            Rect::from_center_size(pos2(x + 16.0, rect.center().y), vec2(4.0, 16.0)),
            2.0,
            color,
        );
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            prefix,
            font(13.0, W::Medium),
            th.muted,
        );
    }
    let start = x + if color.is_some() { 25.0 } else { 0.0 };
    let text = egui::WidgetText::from(title).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.right() - start - 8.0).max(0.0),
        font(13.0, if selected { W::Semi } else { W::Regular }),
    );
    painter.galley(
        pos2(start, rect.center().y - text.size().y * 0.5),
        text,
        th.ink,
    );
    response.on_hover_text(title)
}

fn region(ui: &mut Ui, rect: Rect, fill: Color32, id: &'static str) -> Ui {
    ui.painter().rect_filled(rect, 0.0, fill);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect.shrink(6.0)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child
}

impl App {
    pub(super) fn notebook_navigation_ui(&mut self, ui: &mut Ui, th: &Theme) -> Ui {
        let full = ui.max_rect();
        let compact = full.width() < 640.0;
        // Keep 48 dp touch targets on the tablet.
        let row = if cfg!(target_os = "android") {
            48.0
        } else {
            28.0
        };
        let mut body = full;
        let mut area = full;
        if compact {
            area.max.y = area.top() + area.height() * 0.36;
            body.min.y = area.bottom();
        } else {
            area.max.x = area.left() + (full.width() * 0.34).min(340.0);
            body.min.x = area.right();
        }
        let mut action = None;
        {
            let division = area.left() + area.width() * 0.53;
            let sections = Rect::from_min_max(area.min, pos2(division, area.bottom()));
            let pages = Rect::from_min_max(pos2(division, area.top()), area.max);
            let folder = self.document_folder();
            let active = self.open_path().map(Path::to_path_buf);
            let menu = self.new_menu(true);
            self.navigation.sync(&self.lib, &folder);
            let mut section_ui = region(ui, sections, th.surface, "navigation_sections");
            section_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let label = t("Bibliothek");
                let width = ui.available_width() - row - 4.0;
                if ui
                    .add_sized([width, row], egui::Button::new(label).truncate())
                    .on_hover_text(t("Bibliothek öffnen"))
                    .clicked()
                {
                    action = Some(SectionAction::Library);
                }
                let menu = NewMenu {
                    folder: &folder,
                    ..menu
                };
                let size = vec2(row, row);
                if let Some(new) = new_menu::plus_button(ui, size, th, &mut self.icons, menu) {
                    action = Some(SectionAction::New(new, folder.clone()));
                }
            });
            if let Some(chosen) = self.navigation.sections(
                &mut section_ui,
                th,
                row,
                active.as_deref(),
                &mut self.icons,
                menu,
            ) {
                action = Some(chosen);
            }
            let mut page_ui = region(ui, pages, th.surface2, "navigation_page_list");
            page_ui.add_enabled_ui(self.opening.is_none(), |ui| {
                if let Some(ed) = &mut self.editor {
                    self.navigation.pages(ui, th, row, ed);
                } else if let Some(note) = &mut self.note {
                    headings(ui, th, row, note);
                }
            });
            if self.editor.as_ref().is_some_and(Editor::drawing) {
                action = None;
            }
        }
        if let Some(ed) = &mut self.editor {
            ed.navigation_pages = true;
        }
        match action {
            Some(SectionAction::Open(path)) => self.open(&path),
            Some(SectionAction::Library) => self.go_home(),
            Some(SectionAction::New(new, folder)) => {
                if new == New::Folder {
                    self.navigation.expanded.insert(folder.clone());
                    self.navigation.revision = None;
                }
                let ctx = ui.ctx().clone();
                self.create(&ctx, new, &folder, true);
            }
            None => {}
        }
        ui.new_child(
            egui::UiBuilder::new()
                .id_salt("navigation_body")
                .max_rect(body),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label_position(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<egui::Pos2> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                let center = text.pos + text.galley.size() / 2.0;
                shape.clip_rect.contains(center).then_some(center)
            }
            _ => None,
        })
    }

    #[test]
    fn navigation_replaces_only_ribbon_tabs_and_opens_named_pages() {
        let root =
            std::env::temp_dir().join(format!("kritzel-nav-{}-{}", std::process::id(), now_ms()));
        let data = root.join("_data");
        std::fs::create_dir_all(&data).unwrap();
        let path = data.join("section.kritzel");
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "section", "title": "Workshop", "folder": "Example/Exercises",
            "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "BLANK", "endless": true, "title": "Introduction"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "BLANK", "endless": true, "title": "Practice questions"},
            ]
        })).unwrap();
        host::save_notebook(&KritzelFile::new(meta), &path).unwrap();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut app = App::build(
            Config {
                root: Some(root.clone()),
                ..Default::default()
            },
            PenInput::empty(),
            None,
        );
        app.open_wait(&path);
        assert!(!app.uses_notebook_navigation());
        app.cfg.settings.show_notebook_navigation = true;
        app.cfg.settings.one_note_layout = false;
        assert!(!app.uses_notebook_navigation());
        app.cfg.settings.one_note_layout = true;

        let mut frame = eframe::Frame::_new_kittest();
        let mut draw = |app: &mut App, pass, events| {
            let mut raw = crate::qa_render::input(1200.0, 800.0, pass);
            raw.events = events;
            let mut output = ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut frame));
            output.textures_delta.clear();
            output
        };
        let _ = draw(&mut app, 0, vec![]);
        let out = draw(&mut app, 1, vec![]);
        let title = label_position(&out.shapes, "Practice questions")
            .expect("page label should be visible");
        assert!(title.x < 450.0);
        for (pass, pressed) in [(2, true), (3, false)] {
            let _ = draw(
                &mut app,
                pass,
                vec![
                    egui::Event::PointerMoved(title),
                    egui::Event::PointerButton {
                        pos: title,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.editor.as_ref().unwrap().current_page_index(), 1);
        let ed = app.editor.as_mut().unwrap();
        let new_page = ed.add_navigation_page().unwrap();
        assert_eq!(ed.file.meta.pages[new_page].endless, Some(true));
        let new_id = ed.file.meta.pages[new_page].id.clone();
        ed.rename_navigation_page(&new_id, "Summary");
        ed.move_page_to(new_page, 1);
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert_eq!(reopened.meta.pages[1].title(), Some("Summary"));
        assert_eq!(reopened.meta.pages[2].title(), Some("Practice questions"));
        let _ = std::fs::remove_dir_all(root);
    }
}
