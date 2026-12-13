//! Search the same setting groups and row labels that the settings page renders.
use super::{Info, PageResult, PageState, SECTIONS, render_section};
use crate::i18n::{self, english, tx};
use crate::icons::Icons;
use crate::theme::Theme;
use eframe::egui::{self, Align, Id, Response, Ui};
use kritzel_core::settings::Settings;

#[derive(Clone)]
struct Entry {
    section: usize,
    group: String,
    title: String,
    words: String,
}

#[derive(Clone, Default)]
struct Indexing {
    section: usize,
    group: String,
    entries: Vec<Entry>,
}

#[derive(Clone, Default)]
pub(super) struct Search {
    query: String,
    entries: Vec<Entry>,
    locale: Option<i18n::Lang>,
}

fn indexing_id() -> Id {
    Id::unique("settings_search_indexing")
}

fn scan_active_id() -> Id {
    Id::unique("settings_search_index_active")
}

fn search_id() -> Id {
    Id::unique("settings_search")
}

fn jump_id() -> Id {
    Id::unique("settings_search_jump")
}

pub(super) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        data.remove::<Search>(search_id());
        data.remove::<String>(jump_id());
    });
}

pub(super) fn take(ctx: &egui::Context) -> Search {
    ctx.data_mut(|data| data.remove_temp(search_id()).unwrap_or_default())
}

impl Search {
    pub(super) fn field(&mut self, ui: &mut Ui, th: &Theme, icons: &mut Icons) {
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let reserve = if self.query.is_empty() { 0.0 } else { 52.0 };
            crate::widgets::text_field(
                ui,
                th,
                &mut self.query,
                "Einstellungen suchen …",
                (width - reserve).clamp(120.0, 500.0),
            );
            if reserve > 0.0
                && crate::widgets::icon_button(ui, th, icons, "m_close", false, "Suche leeren")
                    .clicked()
            {
                self.query.clear();
            }
        });
    }

    /// Back to the settings pages (a category was chosen).
    pub(super) fn clear_query(&mut self) {
        self.query.clear();
    }

    pub(super) fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub(super) fn remember(self, ctx: &egui::Context) {
        ctx.data_mut(|data| data.insert_temp(search_id(), self));
    }

    fn index(&mut self, ui: &mut Ui, settings: &Settings, info: &Info, th: &Theme) {
        // The existing row helpers register labels during an invisible, non-interactive pass.
        // Work on a copy so opening search can never alter settings or execute an action.
        let mut copy = settings.clone();
        let mut definition = PageState::default();
        let mut icons = Icons::default();
        let mut probe = ui.new_child(egui::UiBuilder::new().id_salt("settings_index").invisible());
        let id = indexing_id();
        ui.ctx().data_mut(|data| {
            data.insert_temp(scan_active_id(), true);
            data.insert_temp(id, Indexing::default());
        });
        for section in 0..SECTIONS.len() {
            definition.section = section;
            ui.ctx().data_mut(|data| {
                let scan = data.get_temp_mut_or_default::<Indexing>(id);
                scan.section = section;
                scan.group.clear();
            });
            render_section(
                &mut probe,
                &mut copy,
                &mut definition,
                info,
                th,
                &mut icons,
                &mut PageResult::default(),
            );
        }
        self.locale = Some(i18n::lang());
        self.entries = ui.ctx().data_mut(|data| {
            data.remove::<bool>(scan_active_id());
            data.remove_temp::<Indexing>(id).unwrap_or_default().entries
        });
    }

    pub(super) fn results(
        &mut self,
        ui: &mut Ui,
        settings: &Settings,
        state: &mut PageState,
        info: &Info,
        th: &Theme,
        icons: &mut Icons,
    ) {
        if self.locale != Some(i18n::lang()) {
            self.index(ui, settings, info, th);
        }
        let query = self.query.to_lowercase();
        let mut found = false;
        let mut picked = None;
        for entry in &self.entries {
            if !query
                .split_whitespace()
                .all(|word| entry.words.contains(word))
            {
                continue;
            }
            found = true;
            let (category, icon) = SECTIONS[entry.section];
            let path = if entry.group.is_empty() || entry.group == entry.title {
                tx(category)
            } else {
                format!("{} › {}", tx(category), tx(&entry.group))
            };
            if crate::new_menu::row(
                ui,
                th,
                icons,
                icon,
                &tx(&entry.title),
                crate::new_menu::Extra {
                    hint: Some(&path),
                    ..Default::default()
                },
            )
            .clicked()
            {
                picked = Some(entry);
                break;
            }
        }
        if let Some(entry) = picked {
            state.section = entry.section;
            ui.ctx()
                .data_mut(|data| data.insert_temp(jump_id(), entry.group.clone()));
            self.query.clear();
            ui.ctx().request_repaint();
        } else if !found {
            crate::widgets::group_label(ui, th, "Keine passenden Einstellungen.");
        }
    }
}

pub(super) fn scanning(ui: &Ui) -> bool {
    ui.data(|data| data.get_temp::<bool>(scan_active_id()).unwrap_or(false))
}

fn add(index: &mut Indexing, title: &str, help: Option<&str>) {
    if index.entries.iter().any(|entry| {
        entry.section == index.section && entry.group == index.group && entry.title == title
    }) {
        return;
    }
    let category = SECTIONS[index.section].0;
    let help = help.unwrap_or_default();
    let words = [category, index.group.as_str(), title, help]
        .into_iter()
        .map(|part| format!("{part} {} {}", tx(part), english(part)))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    index.entries.push(Entry {
        section: index.section,
        group: index.group.clone(),
        title: title.to_owned(),
        words,
    });
}

pub(super) fn group(ui: &Ui, title: &str) -> bool {
    if !scanning(ui) {
        return false;
    }
    ui.data_mut(|data| {
        let index = data.get_temp_mut_or_default::<Indexing>(indexing_id());
        index.group = title.to_owned();
        add(index, title, None);
    });
    true
}

pub(super) fn row(ui: &Ui, title: &str, help: Option<&str>) -> bool {
    if !scanning(ui) {
        return false;
    }
    ui.data_mut(|data| {
        add(
            data.get_temp_mut_or_default::<Indexing>(indexing_id()),
            title,
            help,
        )
    });
    true
}

pub(super) fn jump(ui: &Ui, title: &str, response: &Response) {
    let id = jump_id();
    let matches = ui.data_mut(|data| {
        if data
            .get_temp::<String>(id)
            .is_some_and(|target| target == title)
        {
            data.remove::<String>(id);
            true
        } else {
            false
        }
    });
    if matches {
        response.scroll_to_me(Some(Align::Min));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_index_real_settings_without_changing_preferences() {
        let ctx = egui::Context::default();
        let th = &Theme::LIGHT;
        crate::theme::install_fonts(&ctx);
        let settings = Settings::default();
        let before = settings.clone();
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
            git: Some(None),
        };
        let mut search = Search::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024., 820.),
                )),
                ..Default::default()
            },
            |ui| search.index(ui, &settings, &info, th),
        );
        out.textures_delta.clear();
        assert_eq!(settings, before);
        assert!(search.entries.len() > 50);
        assert!(
            search
                .entries
                .iter()
                .any(|e| e.section == 2 && e.title == "Stiftvorhersage")
        );
        assert!(
            search
                .entries
                .iter()
                .any(|e| e.section == 0 && e.title == "Sprache · Language")
        );
        assert!(search.entries.iter().any(|entry| {
            entry.group == "Auswahl"
                && entry.title == "Handschrift ausrichten"
                && entry.words.contains("straighten handwriting")
                && entry.words.contains("lasso")
        }));
    }

    fn texts(shapes: &[egui::Shape], out: &mut Vec<(String, egui::Rect)>) {
        for shape in shapes {
            match shape {
                egui::Shape::Text(text) => {
                    out.push((text.galley.text().to_owned(), text.visual_bounding_rect()))
                }
                egui::Shape::Vec(inner) => texts(inner, out),
                _ => {}
            }
        }
    }

    /// The shared text field takes typing (it lost the focus on the first key, see `widgets::text_field`).
    #[test]
    fn the_shared_text_field_takes_typing() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let th = &Theme::LIGHT;
        let mut text = String::new();
        let mut t = 0.0;
        let mut run = |events: Vec<egui::Event>, text: &mut String| {
            t += 0.1;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 400.),
                    )),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::widgets::text_field(ui, th, text, "Suche", 300.0);
                },
            );
            out.textures_delta.clear();
        };
        run(vec![], &mut text);
        let p = egui::pos2(100.0, 15.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(vec![egui::Event::PointerMoved(p), click(true)], &mut text);
        run(vec![click(false)], &mut text);
        run(vec![egui::Event::Text("a".into())], &mut text);
        run(vec![egui::Event::Text("b".into())], &mut text);
        assert_eq!(text, "ab");
    }

    /// User report 2026-12-12: typing into the settings search did not search.
    #[test]
    fn typing_into_the_search_field_finds_settings() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let th = &Theme::LIGHT;
        let mut settings = Settings::default();
        let mut state = PageState::default();
        let mut icons = Icons::default();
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
            git: Some(None),
        };
        let mut t = 0.0;
        let mut run = |events: Vec<egui::Event>| {
            t += 0.1;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 800.),
                    )),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    super::super::render_page(
                        ui,
                        &mut settings,
                        &mut state,
                        &info,
                        th,
                        &mut icons,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            let mut found = Vec::new();
            texts(
                &out.shapes
                    .iter()
                    .map(|c| c.shape.clone())
                    .collect::<Vec<_>>(),
                &mut found,
            );
            found
        };
        let first = run(vec![]);
        let field = first
            .iter()
            .find(|(text, _)| text.contains("Einstellungen suchen"))
            .map(|(_, rect)| rect.center())
            .expect("search field");
        let click = |pressed| egui::Event::PointerButton {
            pos: field,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(vec![egui::Event::PointerMoved(field), click(true)]);
        run(vec![click(false)]);
        for letter in ["v", "o", "r", "h", "e", "r"] {
            run(vec![egui::Event::Text(letter.into())]);
        }
        let shown = run(vec![]);
        let search = ctx
            .data(|d| d.get_temp::<Search>(search_id()))
            .unwrap_or_default();
        assert_eq!(search.query, "vorher", "typed text reaches the search");
        assert!(
            shown.iter().any(|(text, _)| text == "Stiftvorhersage"),
            "results: {:?}",
            shown.iter().map(|(t, _)| t).collect::<Vec<_>>()
        );
    }

    #[test]
    fn searches_translated_and_original_row_labels() {
        let mut scan = Indexing {
            section: 2,
            group: "Schreibhilfen".into(),
            ..Default::default()
        };
        add(&mut scan, "Stiftvorhersage", Some("Schreiben"));
        let [entry] = scan.entries.as_slice() else {
            panic!("one entry expected");
        };
        assert!(entry.words.contains("prediction"));
        assert!(entry.words.contains("stiftvorhersage"));
        assert_eq!(entry.group, "Schreibhilfen");
    }
}
