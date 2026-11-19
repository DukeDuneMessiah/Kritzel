//! Local gallery for snippets in the Android/web file format.
use super::*;
use crate::host::fs;
use kritzel_core::block_categories::Categories;
use kritzel_core::blocks::{self, Block, Version};
use std::collections::HashSet;
use std::path::Path;

/// Gallery filter like Android `BlockCatBar`: all, uncategorized, or one category (key).
#[derive(Clone, PartialEq)]
enum BlockFilter {
    All,
    NoCategory,
    Category(String),
}

/// Gallery dialog: rename, assign a category (index in the entry) or create a new category.
enum BlockDialog {
    Rename(usize, String),
    Assign(usize, String),
    NewCategory(String),
}

pub(super) struct BlockGallery {
    root: PathBuf,
    right: bool,
    name: String,
    entries: Vec<Block>,
    /// File identifier per entry (same order as `entries`).
    ids: Vec<String>,
    categories: Categories,
    filter: BlockFilter,
    dialog: Option<BlockDialog>,
    error: Option<String>,
    unreadable: usize,
    /// Full screen instead of a bar at the bottom: snippets as a grid, for sorting into categories.
    pub(super) expanded: bool,
    /// The dialog's input field has already received focus (request only once, otherwise the
    /// on-screen keyboard on the tablet keeps popping open and closed).
    dialog_focused: bool,
}

impl BlockGallery {
    fn open(data: &Path, right: bool) -> Result<Self, String> {
        let mut gallery = Self {
            root: data.join("_blocks"),
            right,
            name: String::new(),
            entries: Vec::new(),
            ids: Vec::new(),
            categories: data
                .join("_blockcats.json")
                .exists()
                .then(|| fs::read_to_string(data.join("_blockcats.json")).ok())
                .flatten()
                .and_then(|text| Categories::read(&text).ok())
                .unwrap_or_default(),
            filter: BlockFilter::All,
            dialog: None,
            error: None,
            unreadable: 0,
            expanded: false,
            dialog_focused: false,
        };
        let files = match fs::read_dir(&gallery.root) {
            Ok(files) => files,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(gallery),
            Err(error) => return Err(format!("Bausteine konnten nicht geladen werden: {error}")),
        };
        for file in files {
            let file = file.map_err(|error| error.to_string())?;
            let name = file.file_name();
            let Some(id) = name.to_str().and_then(blocks::id_of_main) else {
                continue;
            };
            let block = fs::read_to_string(file.path())
                .map_err(|error| error.to_string())
                .and_then(|json| {
                    if Version::read(&id, &json)?.gone {
                        Ok(None)
                    } else {
                        Block::read(&json).map(Some)
                    }
                });
            match block {
                Ok(Some(block)) => {
                    gallery.entries.push(block);
                    gallery.ids.push(id);
                }
                Ok(None) => {}
                Err(_) => gallery.unreadable += 1,
            }
        }
        let mut order: Vec<usize> = (0..gallery.entries.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (&gallery.entries[a], &gallery.entries[b]);
            x.created.cmp(&y.created).then(x.name.cmp(&y.name))
        });
        gallery.entries = order.iter().map(|&i| gallery.entries[i].clone()).collect();
        gallery.ids = order.iter().map(|&i| gallery.ids[i].clone()).collect();
        Ok(gallery)
    }

    fn path_of(&self, index: usize) -> PathBuf {
        self.root.join(format!("{}.json", self.ids[index]))
    }

    /// Write a new version of the file atomically (with a higher stamp, like Android).
    fn rewrite(
        &self,
        index: usize,
        edit: impl Fn(&Version) -> Result<String, String>,
    ) -> Result<(), String> {
        let path = self.path_of(index);
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let version = Version::read(&self.ids[index], &text)?;
        let json = edit(&version)?;
        let temp = self.root.join(format!(".{}.tmp", self.ids[index]));
        fs::write(&temp, json)
            .and_then(|()| fs::rename(&temp, &path))
            .map_err(|e| format!("Baustein konnte nicht gespeichert werden: {e}"))
    }

    pub(super) fn rename_block(&mut self, index: usize, name: &str) -> Result<(), String> {
        self.rewrite(index, |v| v.renamed(name, now_ms()))?;
        self.entries[index].name = if name.trim().is_empty() {
            "Baustein".into()
        } else {
            name.trim().into()
        };
        Ok(())
    }

    pub(super) fn categorize_block(&mut self, index: usize, category: &str) -> Result<(), String> {
        self.rewrite(index, |v| v.categorized(category, now_ms()))?;
        self.entries[index].cat = kritzel_core::block_categories::cat_name(category);
        Ok(())
    }

    /// Delete as a tombstone (propagated to other devices during sync).
    pub(super) fn delete_block(&mut self, index: usize) -> Result<(), String> {
        self.rewrite(index, |v| v.tombstone(now_ms()))?;
        self.entries.remove(index);
        self.ids.remove(index);
        Ok(())
    }

    /// New (empty) category in `_blockcats.json` next to the snippets folder.
    pub(super) fn add_category(&mut self, name: &str) -> Result<(), String> {
        self.categories.add(name, now_ms())?;
        let json = self.categories.write(now_ms(), false)?;
        let path = self.root.with_file_name("_blockcats.json");
        let temp = self.root.with_file_name(".blockcats.tmp");
        fs::write(&temp, json)
            .and_then(|()| fs::rename(&temp, &path))
            .map_err(|e| format!("Kategorie konnte nicht gespeichert werden: {e}"))
    }

    fn shown(&self) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&i| match &self.filter {
                BlockFilter::All => true,
                BlockFilter::NoCategory => self.entries[i].cat.is_empty(),
                BlockFilter::Category(key) => {
                    kritzel_core::block_categories::cat_key(&self.entries[i].cat) == *key
                }
            })
            .collect()
    }

    fn save_selection(&mut self, editor: &Editor) -> Result<(), String> {
        let ids: HashSet<&str> = editor.sel.iter().map(String::as_str).collect();
        let selection = editor
            .elements()
            .iter()
            .filter(|el| el.id().is_some_and(|id| ids.contains(id)))
            .cloned()
            .collect();
        let block = Block::capture(&self.name, selection, now_ms())?;
        let json = block.json()?;
        let stamp = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let stem = format!("b{stamp:x}");
        let path = self.root.join(format!("{stem}.json"));
        let temp = self.root.join(format!(".{stem}.tmp"));
        fs::create_dir_all(&self.root).map_err(|error| error.to_string())?;
        fs::write(&temp, json)
            .and_then(|()| fs::rename(&temp, &path))
            .map_err(|error| format!("Baustein konnte nicht gespeichert werden: {error}"))?;
        self.entries.push(block);
        self.name.clear();
        self.error = None;
        Ok(())
    }
}

impl Editor {
    /// The puzzle piece opens the snippets and closes them again when tapped a second time.
    pub fn toggle_block_gallery(&mut self, data: &Path) -> Result<(), String> {
        if self.block_gallery.take().is_some() {
            return Ok(());
        }
        self.open_block_gallery(data)
    }

    /// Like Android `insertBlock` ("place" with snap radius): a freshly inserted snippet snaps with its connection
    /// points to ends and corners of the shapes on the page, so that two components are connected. The shift belongs to
    /// the same undo step as the insertion.
    pub(super) fn snap_inserted_block(&mut self) {
        let ids = self.sel.clone();
        if ids.is_empty() || !self.snap_enabled {
            return;
        }
        let radius = self.snap_radius_at(12.0);
        let page = self.page_ref().id.clone();
        let Some(content) = self.file.pages.get_mut(&page) else {
            return;
        };
        let is_new = |e: &Element| e.id().is_some_and(|id| ids.iter().any(|x| x == id));
        let group: Vec<Element> = content
            .elements
            .iter()
            .filter(|e| is_new(e))
            .cloned()
            .collect();
        let others: Vec<Element> = content
            .elements
            .iter()
            .filter(|e| !is_new(e))
            .cloned()
            .collect();
        let Some((dx, dy)) = kritzel_core::snap::snap_group(&group, &others, radius) else {
            return;
        };
        for element in content.elements.iter_mut().filter(|e| is_new(e)) {
            if let Ok(moved) = kritzel_core::selection::transform(
                element,
                kritzel_core::selection::Transform {
                    dx,
                    dy,
                    ..Default::default()
                },
            ) {
                *element = moved;
            }
        }
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    pub fn open_block_gallery(&mut self, data: &Path) -> Result<(), String> {
        self.active_mut().finish_text();
        let right = self.split.active && self.split.editor.is_some();
        self.block_gallery = Some(BlockGallery::open(data, right)?);
        Ok(())
    }

    pub(super) fn block_gallery_ui(&mut self, ui: &mut Ui, th: &Theme, rect: Rect) {
        let Some(mut gallery) = self.block_gallery.take() else {
            return;
        };
        let editor = if gallery.right {
            let Some(right) = self.split.editor.as_deref_mut() else {
                return;
            };
            right
        } else {
            &mut *self
        };
        let mut insert = None;
        let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
        Self::panel(ui, rect, th, 1.0);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(12.0)));
        let ui = &mut inner;
        let mut new_diagram = false;
        // Header: name and save, close on the right; below it the category chips like Android `BlockCatBar`.
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut gallery.name)
                    .hint_text(crate::i18n::t("Name für die Auswahl"))
                    .desired_width(200.0)
                    .margin(vec2(14.0, 8.0)),
            );
            if ui
                .add_enabled(!editor.sel.is_empty(), egui::Button::new(crate::i18n::t("Auswahl speichern")))
                .on_disabled_hover_text(
                    crate::i18n::t("Wähle Striche, Formen oder Text mit dem Lasso, um einen Baustein zu speichern."),
                )
                .clicked()
            {
                gallery.error = gallery.save_selection(editor).err();
            }
            if let Some(error) = &gallery.error {
                ui.label(egui::RichText::new(crate::i18n::tx(error)).color(th.err));
            }
            if gallery.unreadable > 0 {
                ui.label(crate::i18n::trs(format!("{} Datei(en) nicht lesbar", gallery.unreadable)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(crate::i18n::t("Schliessen")).clicked() {
                    close = true;
                }
                // Full screen: snippets as a grid, for viewing, sorting and categorizing.
                if ui
                    .button(if gallery.expanded { "Verkleinern" } else { "Vergrössern" })
                    .on_hover_text(crate::i18n::t("Bausteine auf dem ganzen Bildschirm zeigen"))
                    .clicked()
                {
                    gallery.expanded = !gallery.expanded;
                }
            });
        });
        // Categories like Android BlockCatBar: all, each category with count, none, "Kategorie ..." creates one.
        let cat_names: Vec<String> = gallery.entries.iter().map(|b| b.cat.clone()).collect();
        let infos = gallery.categories.list(&cat_names);
        let without = gallery.entries.iter().filter(|b| b.cat.is_empty()).count();
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(
                    gallery.filter == BlockFilter::All,
                    crate::i18n::trs(format!("Alle · {}", gallery.entries.len())),
                )
                .clicked()
            {
                gallery.filter = BlockFilter::All;
            }
            for info in &infos {
                let on = gallery.filter == BlockFilter::Category(info.key.clone());
                if ui
                    .selectable_label(on, crate::i18n::trs(format!("{} · {}", info.name, info.n)))
                    .clicked()
                {
                    gallery.filter = BlockFilter::Category(info.key.clone());
                }
            }
            if !infos.is_empty()
                && without > 0
                && ui
                    .selectable_label(
                        gallery.filter == BlockFilter::NoCategory,
                        crate::i18n::trs(format!("Ohne · {without}")),
                    )
                    .clicked()
            {
                gallery.filter = BlockFilter::NoCategory;
            }
            if ui
                .button(crate::i18n::t("Kategorie …"))
                .on_hover_text(crate::i18n::t("Neue Kategorie anlegen"))
                .clicked()
            {
                gallery.dialog = Some(BlockDialog::NewCategory(String::new()));
            }
        });
        let mut menu_action: Option<(usize, u8)> = None;
        ui.add_space(8.0);
        let expanded = gallery.expanded;
        let area = if expanded {
            egui::ScrollArea::vertical().auto_shrink([false, false])
        } else {
            egui::ScrollArea::horizontal()
        };
        area.id_salt("block_gallery_strip")
            .show(ui, |ui| {
                let content = |ui: &mut Ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if expanded {
                        ui.spacing_mut().item_spacing.y = 14.0;
                    }
                    // Fixed tile at the start (Android `DiagramTile`): new diagram.
                    let (tile, tile_resp) = ui.allocate_exact_size(vec2(120.0, 86.0), Sense::click());
                    ui.painter()
                        .rect_filled(tile, CornerRadius::same(16), th.acc.gamma_multiply(0.16));
                    if tile_resp.hovered() {
                        ui.painter()
                            .rect_filled(tile, CornerRadius::same(16), th.hover());
                    }
                    editor.text_icons.paint(ui.painter(), tile.center() - vec2(0.0, 14.0), 32.0, "mi_ShowChart", th.acc);
                    ui.painter().text(
                        tile.center() + vec2(0.0, 24.0),
                        Align2::CENTER_CENTER,
                        crate::i18n::t("Diagramm\neinfügen"),
                        font(12.5, W::Medium),
                        th.ink,
                    );
                    if tile_resp.clicked() {
                        new_diagram = true;
                    }
                    if gallery.entries.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                crate::i18n::t("Noch keine Bausteine. Wähle etwas mit dem Lasso und speichere es mit „Auswahl speichern“."),
                            )
                            .color(th.muted),
                        );
                    }
                    if !gallery.entries.is_empty() && gallery.shown().is_empty() {
                        ui.label(
                            egui::RichText::new(if gallery.filter == BlockFilter::NoCategory {
                                "Alle Bausteine haben eine Kategorie."
                            } else {
                                "Diese Kategorie ist leer. Weise Bausteine zu: lange auf einen Baustein drücken, dann „Kategorie …“."
                            })
                            .color(th.muted),
                        );
                    }
                    for index in gallery.shown() {
                        let block = &gallery.entries[index];
                        ui.vertical(|ui| {
                            ui.set_max_width(120.0);
                            // White card like Android `BlockThumb`, the whole card is clickable.
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(120.0, 86.0), Sense::click());
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, CornerRadius::same(12), Color32::WHITE);
                            let inner = rect.shrink(8.0);
                            let size = vec2(block.w as f32, block.h as f32);
                            if size.is_finite() {
                                let zoom = (inner.width() / size.x.max(1.0))
                                    .min(inner.height() / size.y.max(1.0))
                                    .min(3.0);
                                let origin = inner.center() - size * (zoom * 0.5);
                                let to_screen = |x, y| origin + vec2(x, y) * zoom;
                                for element in &block.elements {
                                    painter.add(render::element(
                                        element,
                                        zoom,
                                        &to_screen,
                                        &painter,
                                        &editor.textures,
                                    ));
                                }
                            }
                            if resp.hovered() {
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(12),
                                    Stroke::new(2.0, th.acc),
                                    StrokeKind::Inside,
                                );
                            }
                            ui.add_space(2.0);
                            ui.vertical_centered(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&block.name)
                                            .font(font(13.0, W::Medium))
                                            .color(th.ink),
                                    )
                                    .truncate(),
                                );
                            });
                            egui::Popup::context_menu(&resp)
                                .app_menu()
                                .show(|ui| {
                                    for (code, label) in [(0u8, "Kategorie …"), (1, "Umbenennen"), (2, "Löschen")] {
                                        if ui.button(crate::i18n::tx(label)).clicked() {
                                            menu_action = Some((index, code));
                                            ui.close();
                                        }
                                    }
                                });
                            if resp.on_hover_text(crate::i18n::t("Einfügen")).clicked() {
                                insert = Some(index);
                            }
                        });
                    }
                };
                if expanded {
                    ui.horizontal_wrapped(content);
                } else {
                    ui.horizontal(content);
                }
            });
        if new_diagram {
            editor.begin_diagram();
        }
        match menu_action {
            Some((index, 0)) => {
                gallery.dialog = Some(BlockDialog::Assign(
                    index,
                    gallery.entries[index].cat.clone(),
                ));
            }
            Some((index, 1)) => {
                gallery.dialog = Some(BlockDialog::Rename(
                    index,
                    gallery.entries[index].name.clone(),
                ));
            }
            Some((index, _)) => {
                if let Err(error) = gallery.delete_block(index) {
                    gallery.error = Some(error);
                }
            }
            None => {}
        }
        gallery.dialog_ui(ui.ctx(), th);
        // Inserting leaves the bar open so that several snippets can be placed one after another.
        if let Some(index) = insert {
            let block = &gallery.entries[index];
            if let Err(error) = editor.paste_clipboard(&block.clipboard(), None) {
                gallery.error = Some(error);
            } else {
                editor.snap_inserted_block();
            }
        }
        if !close {
            self.block_gallery = Some(gallery);
        }
    }
}

impl BlockGallery {
    /// Dialogs: rename snippet, assign category, new category.
    fn dialog_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut dialog) = self.dialog.take() else {
            self.dialog_focused = false;
            return;
        };
        let mut done = false;
        let mut result: Result<(), String> = Ok(());
        let existing: Vec<String> = self
            .categories
            .list(
                &self
                    .entries
                    .iter()
                    .map(|b| b.cat.clone())
                    .collect::<Vec<_>>(),
            )
            .into_iter()
            .map(|i| i.name)
            .collect();
        let modal = crate::material::modal(ctx, egui::Id::unique("block_gallery_dialog"), |ui| {
            ui.set_width(320.0);
            match &mut dialog {
                BlockDialog::Rename(index, text) => {
                    ui.heading(crate::i18n::t("Baustein umbenennen"));
                    let field =
                        ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    if !self.dialog_focused {
                        field.request_focus();
                    }
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::t("OK")).clicked() {
                            result = self.rename_block(*index, text);
                            done = true;
                        }
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            done = true;
                        }
                    });
                }
                BlockDialog::Assign(index, text) => {
                    ui.heading(crate::i18n::t("Kategorie für den Baustein"));
                    for name in &existing {
                        let same = kritzel_core::block_categories::cat_key(text)
                            == kritzel_core::block_categories::cat_key(name);
                        if ui.selectable_label(same, name).clicked() {
                            *text = name.clone();
                        }
                    }
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Oder neue Kategorie")).color(th.muted),
                    );
                    ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::t("Zuweisen")).clicked() {
                            result = self.categorize_block(*index, text);
                            done = true;
                        }
                        if ui.button(crate::i18n::t("Ohne Kategorie")).clicked() {
                            result = self.categorize_block(*index, "");
                            done = true;
                        }
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            done = true;
                        }
                    });
                }
                BlockDialog::NewCategory(text) => {
                    ui.heading(crate::i18n::t("Neue Kategorie"));
                    let field =
                        ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    if !self.dialog_focused {
                        field.request_focus();
                    }
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::t("Anlegen")).clicked() {
                            result = self.add_category(text);
                            done = true;
                        }
                        if ui.button(crate::i18n::t("Abbrechen")).clicked() {
                            done = true;
                        }
                    });
                }
            }
        });
        if let Err(error) = result {
            self.error = Some(error);
        }
        self.dialog_focused = true;
        if !done && !modal.should_close() {
            self.dialog = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_can_be_renamed_categorized_and_deleted_with_synced_versions() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blockcats-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        editor.sel = vec![editor.elements()[0].id().unwrap().to_owned()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.name = "Widerstand".into();
        gallery.save_selection(&editor).unwrap();
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.rename_block(0, "Spule").unwrap();
        gallery.categorize_block(0, "Elektrik").unwrap();
        gallery.add_category("Mechanik").unwrap();
        let again = BlockGallery::open(&dir, false).unwrap();
        assert_eq!(again.entries[0].name, "Spule");
        assert_eq!(again.entries[0].cat, "Elektrik");
        let names: Vec<String> = again
            .categories
            .list(&[again.entries[0].cat.clone()])
            .into_iter()
            .map(|i| i.name)
            .collect();
        let mut names = names;
        names.sort();
        assert_eq!(names, ["Elektrik", "Mechanik"]);
        let mut again = again;
        again.delete_block(0).unwrap();
        assert!(
            BlockGallery::open(&dir, false).unwrap().entries.is_empty(),
            "gelöscht (Grabstein)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_selection_reopens_from_its_location_and_pastes_with_fresh_ids() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blocks-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        let source = editor.elements()[0].id().unwrap().to_owned();
        editor.sel = vec![source.clone()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.name = "Schaltung".into();
        gallery.save_selection(&editor).unwrap();
        let live = fs::read_dir(&gallery.root)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let deleted = gallery.root.join("deleted.json");
        let version = Version::read("deleted", &fs::read_to_string(&live).unwrap()).unwrap();
        fs::write(&deleted, version.tombstone(now_ms()).unwrap()).unwrap();
        let gallery = BlockGallery::open(&dir, false).unwrap();
        assert_eq!(gallery.entries.len(), 1);
        assert_eq!(gallery.entries[0].name, "Schaltung");
        let mut target = super::super::test_util::editor_pages(1, Tool::Hand);
        target
            .paste_clipboard(&gallery.entries[0].clipboard(), Some((200.0, 200.0)))
            .unwrap();
        target
            .paste_clipboard(&gallery.entries[0].clipboard(), Some((300.0, 300.0)))
            .unwrap();
        assert_eq!(target.elements().len(), 2);
        assert_ne!(target.elements()[0].id(), Some(source.as_str()));
        assert_ne!(target.elements()[0].id(), target.elements()[1].id());
        target.do_undo();
        assert_eq!(target.elements().len(), 1);
        fs::remove_file(live).unwrap();
        fs::remove_file(deleted).unwrap();
        fs::remove_dir(gallery.root).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
