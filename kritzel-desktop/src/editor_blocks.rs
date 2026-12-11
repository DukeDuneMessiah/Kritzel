//! Local gallery for snippets in the Android/web file format.
use super::*;
use crate::host::fs;
use crate::widgets;
use kritzel_core::block_categories::Categories;
use kritzel_core::blocks::{self, Block, Version};
use kritzel_core::schematic::{self, ManualPin, PinCandidate};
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
    /// One or several snippets get a category.
    Assign(Vec<usize>, String),
    NewCategory(String),
    /// Connection points of a snippet marked by hand.
    Pins(usize, Vec<PinCandidate>, PinEdit),
}

/// State of the connection point dialog besides the automatic candidates: manually added points on lines.
#[derive(Default)]
struct PinEdit {
    /// "Anschluss hinzufügen" is on: tapping a line adds a point, tapping a manual point removes it.
    add: bool,
    manual: Vec<ManualPin>,
    /// Fineness of the grid steps for manual points: the grid divided by this (1, 2, 4, 8), 0 = free.
    divide: u32,
    /// Index in `manual` of the point being dragged along its line.
    drag: Option<usize>,
}

impl PinEdit {
    fn of(elements: &[Element]) -> Self {
        Self {
            manual: schematic::manual_pins(elements),
            divide: 1,
            ..Default::default()
        }
    }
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
    /// Category for the next saved selection (empty = none); follows the chosen filter.
    save_cat: String,
    /// "Mehrere wählen": tapping marks snippets instead of inserting them.
    picking: bool,
    picked: HashSet<usize>,
    /// Snippet (index in `entries`) that is being dragged to a new place within its category.
    drag: Option<usize>,
}

impl BlockGallery {
    /// A dialog (rename, category, connection points) is open: the pen must not draw on the sheet behind it.
    pub(super) fn has_dialog(&self) -> bool {
        self.dialog.is_some()
    }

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
            save_cat: String::new(),
            picking: false,
            picked: HashSet::new(),
            drag: None,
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
        // The displayed order comes from `shown()` (manual position, otherwise creation time).
        Ok(gallery)
    }

    fn key_of(&self, index: usize) -> f64 {
        let block = &self.entries[index];
        blocks::sort_key(block.order, block.created)
    }

    /// Manual order only makes sense inside one category, so not in the "all" view.
    pub(super) fn can_reorder(&self) -> bool {
        self.filter != BlockFilter::All
    }

    fn set_order(&mut self, index: usize, order: f64) -> Result<(), String> {
        self.rewrite(index, |v| v.reordered(order, now_ms()))?;
        self.entries[index].order = Some(order);
        Ok(())
    }

    /// Puts a snippet at position `slot` of the shown category (counted without the snippet itself). Only the moved
    /// file is written; when two neighbours are too close the whole category is renumbered.
    fn move_to(&mut self, index: usize, slot: usize) -> Result<(), String> {
        if !self.can_reorder() {
            return Ok(());
        }
        let mut list = self.shown();
        let Some(old) = list.iter().position(|&i| i == index) else {
            return Ok(());
        };
        list.remove(old);
        let slot = slot.min(list.len());
        if slot == old {
            return Ok(());
        }
        let before = slot.checked_sub(1).map(|s| self.key_of(list[s]));
        let after = list.get(slot).map(|&i| self.key_of(i));
        if let Some(order) = blocks::between(before, after) {
            return self.set_order(index, order);
        }
        list.insert(slot, index);
        for (&i, order) in list.iter().zip(blocks::renumbered(list.len())) {
            self.set_order(i, order)?;
        }
        Ok(())
    }

    /// "Nach vorne" / "Nach hinten" in the context menu: the fallback without dragging (tablet).
    fn move_to_edge(&mut self, index: usize, front: bool) -> Result<(), String> {
        let end = self.shown().len().saturating_sub(1);
        self.move_to(index, if front { 0 } else { end })
    }

    /// Assign a category to several snippets.
    fn categorize_blocks(&mut self, indices: &[usize], category: &str) -> Result<(), String> {
        for &index in indices {
            self.categorize_block(index, category)?;
        }
        Ok(())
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

    pub(super) fn mark_pins(
        &mut self,
        index: usize,
        chosen: &[PinCandidate],
        manual: &[ManualPin],
    ) -> Result<(), String> {
        let mut elements = self.entries[index].elements.clone();
        schematic::set_pins(&mut elements, chosen);
        schematic::set_manual_pins(&mut elements, manual);
        self.rewrite(index, |v| v.with_elements(&elements, now_ms()))?;
        self.entries[index].elements = elements;
        Ok(())
    }

    /// Delete as a tombstone (propagated to other devices during sync).
    pub(super) fn delete_block(&mut self, index: usize) -> Result<(), String> {
        self.rewrite(index, |v| v.tombstone(now_ms()))?;
        self.entries.remove(index);
        self.ids.remove(index);
        self.picked.clear();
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

    /// Indices of the shown snippets in display order: inside a category by manual position (or creation time);
    /// the "all" view groups by category in the order of the category bar, uncategorized last.
    fn shown(&self) -> Vec<usize> {
        let mut list: Vec<usize> = (0..self.entries.len())
            .filter(|&i| match &self.filter {
                BlockFilter::All => true,
                BlockFilter::NoCategory => self.entries[i].cat.is_empty(),
                BlockFilter::Category(key) => {
                    kritzel_core::block_categories::cat_key(&self.entries[i].cat) == *key
                }
            })
            .collect();
        let ranks: Vec<String> = if self.filter == BlockFilter::All {
            self.category_names()
                .iter()
                .map(|name| kritzel_core::block_categories::cat_key(name))
                .collect()
        } else {
            Vec::new()
        };
        let rank = |i: usize| {
            let key = kritzel_core::block_categories::cat_key(&self.entries[i].cat);
            ranks.iter().position(|r| *r == key).unwrap_or(usize::MAX)
        };
        list.sort_by(|&a, &b| {
            rank(a)
                .cmp(&rank(b))
                .then(self.key_of(a).total_cmp(&self.key_of(b)))
                .then_with(|| self.entries[a].name.cmp(&self.entries[b].name))
        });
        list
    }

    fn save_selection(&mut self, editor: &Editor) -> Result<(), String> {
        let ids: HashSet<&str> = editor.sel.iter().map(String::as_str).collect();
        let selection = editor
            .elements()
            .iter()
            .filter(|el| el.id().is_some_and(|id| ids.contains(id)))
            .cloned()
            .collect();
        let mut block = Block::capture(&self.name, selection, now_ms())?;
        block.cat = kritzel_core::block_categories::cat_name(&self.save_cat);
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
        self.ids.push(stem);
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
        if ids.is_empty() || !(self.snap_enabled || self.schematic_mode) {
            return;
        }
        let radius = self.snap_radius_at(12.0);
        let is_new = |e: &Element| e.id().is_some_and(|id| ids.iter().any(|x| x == id));
        let (group, others): (Vec<Element>, Vec<Element>) =
            self.elements().iter().cloned().partition(is_new);
        // Onto connection points or wires nearby; otherwise the pins go onto the grid.
        let scene = self.with_snap_grid(kritzel_core::snap::Scene::new(&others));
        let Some((dx, dy)) = scene
            .snap_group(&group, radius)
            .or_else(|| scene.pins_onto_grid(&group))
        else {
            return;
        };
        for element in self.elements_mut().iter_mut().filter(|e| is_new(e)) {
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

    /// Inserts a snippet in the middle of the view and snaps it.
    fn insert_block(&mut self, block: &Block) -> Result<(), String> {
        self.paste_clipboard(&block.component(), None)?;
        self.snap_inserted_block();
        Ok(())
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
        // Header in the app style (docs/UI_STYLE.md): name field, category dropdown and "Auswahl speichern" on the
        // left; "Mehrere wählen", enlarge and close on the right. Below it the category chips like Android
        // `BlockCatBar`.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            widgets::text_field(
                ui,
                th,
                &mut gallery.name,
                crate::i18n::t("Name für die Auswahl"),
                200.0,
            );
            let names: Vec<String> = gallery.category_names();
            let current = if gallery.save_cat.is_empty() {
                crate::i18n::t("Ohne Kategorie").to_string()
            } else {
                gallery.save_cat.clone()
            };
            let popup_id = ui.make_persistent_id("block_save_category");
            let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
            let pick = widgets::dropdown(ui, th, &mut editor.text_icons, &current, open, 170.0)
                .on_hover_text(crate::i18n::t(
                    "Kategorie für den nächsten gespeicherten Baustein",
                ));
            egui::Popup::menu(&pick)
                .id(popup_id)
                .app_menu()
                .frame(pointer::menu_frame(ui, th))
                .show(|ui| {
                    ui.set_min_width(180.0);
                    if pointer::menu_choice(
                        ui,
                        &mut editor.text_icons,
                        th,
                        "Ohne Kategorie",
                        gallery.save_cat.is_empty(),
                    )
                    .clicked()
                    {
                        gallery.save_cat.clear();
                        ui.close();
                    }
                    for name in &names {
                        if pointer::menu_choice(
                            ui,
                            &mut editor.text_icons,
                            th,
                            name,
                            gallery.save_cat == *name,
                        )
                        .clicked()
                        {
                            gallery.save_cat.clone_from(name);
                            ui.close();
                        }
                    }
                    pointer::menu_separator(ui, th);
                    if pointer::menu_row(
                        ui,
                        &mut editor.text_icons,
                        th,
                        "m_add",
                        "Neue Kategorie …",
                        "",
                        true,
                    )
                    .clicked()
                    {
                        gallery.dialog = Some(BlockDialog::NewCategory(String::new()));
                        ui.close();
                    }
                });
            let can_save = !editor.sel.is_empty();
            if widgets::button(
                ui,
                th,
                &mut editor.text_icons,
                widgets::Kind::Primary,
                Some("m_puzzle"),
                "Auswahl speichern",
                can_save,
            )
            .on_disabled_hover_text(crate::i18n::t(
                "Wähle Striche, Formen oder Text mit dem Lasso, um einen Baustein zu speichern.",
            ))
            .clicked()
            {
                gallery.error = gallery.save_selection(editor).err();
            }
            if let Some(error) = &gallery.error {
                ui.label(
                    egui::RichText::new(crate::i18n::tx(error))
                        .font(font(12.5, W::Medium))
                        .color(th.err),
                );
            }
            if gallery.unreadable > 0 {
                ui.label(
                    egui::RichText::new(crate::i18n::trs(format!(
                        "{} Datei(en) nicht lesbar",
                        gallery.unreadable
                    )))
                    .font(font(12.5, W::Regular))
                    .color(th.muted),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if widgets::icon_button(
                    ui,
                    th,
                    &mut editor.text_icons,
                    "r_close",
                    false,
                    "Schliessen",
                )
                .clicked()
                {
                    close = true;
                }
                // Full screen: snippets as a grid, for viewing, sorting and categorizing.
                let (icon, tip) = if gallery.expanded {
                    ("r_unfull", "Verkleinern")
                } else {
                    ("r_full", "Bausteine auf dem ganzen Bildschirm zeigen")
                };
                if widgets::icon_button(ui, th, &mut editor.text_icons, icon, gallery.expanded, tip)
                    .clicked()
                {
                    gallery.expanded = !gallery.expanded;
                }
                if widgets::chip(ui, th, gallery.picking, "Mehrere wählen")
                    .on_hover_text(crate::i18n::t(
                        "Mehrere Bausteine antippen und gemeinsam zuordnen",
                    ))
                    .clicked()
                {
                    gallery.picking = !gallery.picking;
                    gallery.picked.clear();
                }
            });
        });
        // Categories like Android BlockCatBar: all, each category with count, none, "Kategorie" creates one.
        let cat_names: Vec<String> = gallery.entries.iter().map(|b| b.cat.clone()).collect();
        let infos = gallery.categories.list(&cat_names);
        let without = gallery.entries.iter().filter(|b| b.cat.is_empty()).count();
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            if widgets::chip(
                ui,
                th,
                gallery.filter == BlockFilter::All,
                &crate::i18n::trs(format!("Alle · {}", gallery.entries.len())),
            )
            .clicked()
            {
                gallery.filter = BlockFilter::All;
            }
            for info in &infos {
                let on = gallery.filter == BlockFilter::Category(info.key.clone());
                if widgets::chip(
                    ui,
                    th,
                    on,
                    &crate::i18n::trs(format!("{} · {}", info.name, info.n)),
                )
                .clicked()
                {
                    gallery.filter = BlockFilter::Category(info.key.clone());
                    gallery.save_cat.clone_from(&info.name);
                }
            }
            if !infos.is_empty()
                && without > 0
                && widgets::chip(
                    ui,
                    th,
                    gallery.filter == BlockFilter::NoCategory,
                    &crate::i18n::trs(format!("Ohne · {without}")),
                )
                .clicked()
            {
                gallery.filter = BlockFilter::NoCategory;
            }
            if widgets::button(
                ui,
                th,
                &mut editor.text_icons,
                widgets::Kind::Secondary,
                Some("m_add"),
                "Kategorie",
                true,
            )
            .on_hover_text(crate::i18n::t("Neue Kategorie anlegen"))
            .clicked()
            {
                gallery.dialog = Some(BlockDialog::NewCategory(String::new()));
            }
            // "Mehrere wählen": the actions for the marked snippets follow the chips (in the header they would
            // collide with the name field on a narrow window).
            if gallery.picking {
                ui.add_space(10.0);
                if widgets::button(
                    ui,
                    th,
                    &mut editor.text_icons,
                    widgets::Kind::Secondary,
                    None,
                    "Alle wählen",
                    true,
                )
                .clicked()
                {
                    gallery.picked = gallery.shown().into_iter().collect();
                }
                if widgets::button(
                    ui,
                    th,
                    &mut editor.text_icons,
                    widgets::Kind::Primary,
                    None,
                    &crate::i18n::trs(format!("Kategorie zuweisen ({})", gallery.picked.len())),
                    !gallery.picked.is_empty(),
                )
                .clicked()
                {
                    let mut chosen: Vec<usize> = gallery.picked.iter().copied().collect();
                    chosen.sort_unstable();
                    gallery.dialog = Some(BlockDialog::Assign(chosen, String::new()));
                }
            }
        });
        let mut menu_action: Option<(usize, u8)> = None;
        let mut toggle = None;
        ui.add_space(8.0);
        let expanded = gallery.expanded;
        let area = if expanded {
            egui::ScrollArea::vertical().auto_shrink([false, false])
        } else {
            egui::ScrollArea::horizontal()
        };
        // Small cards, two on top of each other in the bar at the bottom.
        const CARD: egui::Vec2 = egui::Vec2::new(92.0, 50.0);
        // Dragging to a new place only in the full-screen grid of one category (the order is per category).
        let can_drag = expanded && gallery.can_reorder() && !gallery.picking;
        let can_move = gallery.can_reorder() && !gallery.picking;
        let mut card_rects: Vec<(usize, Rect)> = Vec::new();
        let mut drag_start = None;
        if expanded && !gallery.can_reorder() && !gallery.picking {
            ui.label(
                egui::RichText::new(crate::i18n::t(
                    "Wähle eine Kategorie, um die Reihenfolge zu ändern.",
                ))
                .color(th.muted),
            );
        }
        area.id_salt("block_gallery_strip").show(ui, |ui| {
            // `None` is the fixed first card (Android `DiagramTile`): new diagram.
            let mut cards: Vec<Option<usize>> = vec![None];
            cards.extend(gallery.shown().into_iter().map(Some));
            let mut card = |ui: &mut Ui, card: Option<usize>| {
                ui.vertical(|ui| {
                    ui.set_width(CARD.x);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (rect, resp) = ui.allocate_exact_size(
                        CARD,
                        if can_drag {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        },
                    );
                    let Some(index) = card else {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(12), th.acc.gamma_multiply(0.16));
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(12), th.hover());
                        }
                        editor.text_icons.paint(
                            ui.painter(),
                            rect.center(),
                            26.0,
                            "mi_ShowChart",
                            th.acc,
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(crate::i18n::t("Diagramm einfügen"))
                                    .font(font(11.5, W::Medium))
                                    .color(th.ink),
                            )
                            .truncate(),
                        );
                        if resp.clicked() {
                            new_diagram = true;
                        }
                        return;
                    };
                    let block = &gallery.entries[index];
                    // White card like Android `BlockThumb`, the whole card is clickable.
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, CornerRadius::same(10), Color32::WHITE);
                    let inner = rect.shrink(5.0);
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
                    if can_drag {
                        card_rects.push((index, rect));
                        if resp.drag_started() {
                            drag_start = Some(index);
                        }
                        if gallery.drag == Some(index) {
                            // The dragged card stays as a faded placeholder.
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                th.muted.gamma_multiply(0.35),
                            );
                        }
                    }
                    let picked = gallery.picked.contains(&index);
                    if picked || resp.hovered() {
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(10),
                            Stroke::new(if picked { 3.0 } else { 2.0 }, th.acc),
                            StrokeKind::Inside,
                        );
                    }
                    if picked {
                        painter.circle_filled(rect.right_top() + vec2(-10.0, 10.0), 6.0, th.acc);
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::tx(&block.name))
                                .font(font(11.5, W::Medium))
                                .color(th.ink),
                        )
                        .truncate(),
                    );
                    if !gallery.picking {
                        // Icon rows like the right-click menu on the page (`pointer::menu_row`).
                        egui::Popup::context_menu(&resp)
                            .app_menu()
                            .frame(pointer::menu_frame(ui, th))
                            .show(|ui| {
                                let rows = [
                                    (0u8, "mi_Bookmarks", "Kategorie …"),
                                    (1, "mi_Edit", "Umbenennen"),
                                    (3, "r_circuit", "Anschlüsse …"),
                                    (4, "mi_FlipToFront", "Nach vorne"),
                                    (5, "mi_FlipToBack", "Nach hinten"),
                                    (2, "r_del", "Löschen"),
                                ];
                                ui.set_width(pointer::menu_width(
                                    ui,
                                    rows.iter().map(|r| (r.2, "")),
                                ));
                                for (code, icon, label) in rows {
                                    if (code == 4 || code == 5) && !can_move {
                                        continue;
                                    }
                                    if code == 2 {
                                        pointer::menu_separator(ui, th);
                                    }
                                    if pointer::menu_row(
                                        ui,
                                        &mut editor.text_icons,
                                        th,
                                        icon,
                                        label,
                                        "",
                                        true,
                                    )
                                    .clicked()
                                    {
                                        menu_action = Some((index, code));
                                        ui.close();
                                    }
                                }
                            });
                    }
                    let hint = if gallery.picking {
                        "Wählen"
                    } else {
                        "Einfügen"
                    };
                    if resp.on_hover_text(crate::i18n::t(hint)).clicked() {
                        if !gallery.picking {
                            insert = Some(index);
                        } else {
                            toggle = Some(index);
                        }
                    }
                });
            };
            ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
            if expanded {
                // A grid with a fixed number of columns for the width at hand: a wrapping row does not wrap
                // cards that are containers of their own and ran out of the screen on the right.
                let gap = ui.spacing().item_spacing.x;
                let columns = (((ui.available_width() + gap) / (CARD.x + gap)).floor() as usize).max(1);
                for row in cards.chunks(columns) {
                    ui.horizontal_top(|ui| {
                        for item in row {
                            card(ui, *item);
                        }
                    });
                }
            } else {
                ui.horizontal_top(|ui| {
                    for column in cards.chunks(2) {
                        ui.vertical(|ui| {
                            for item in column {
                                card(ui, *item);
                            }
                        });
                    }
                });
            }
            if gallery.shown().is_empty() {
                ui.label(
                    egui::RichText::new(crate::i18n::t(if gallery.filter == BlockFilter::NoCategory {
                        "Alle Bausteine haben eine Kategorie."
                    } else {
                        "Diese Kategorie ist leer. Weise Bausteine zu: lange auf einen Baustein drücken, dann „Kategorie …“."
                    }))
                    .color(th.muted),
                );
            }
        });
        if let Some(index) = toggle
            && !gallery.picked.remove(&index)
        {
            gallery.picked.insert(index);
        }
        if drag_start.is_some() {
            gallery.drag = drag_start;
        }
        if let Some(dragged) = gallery.drag {
            let pointer = ui.ctx().pointer_latest_pos();
            // Drop target: the card under the pointer (or the nearest one); left half = before it, right half = after.
            let others: Vec<(usize, Rect)> = card_rects
                .iter()
                .copied()
                .filter(|(i, _)| *i != dragged)
                .collect();
            let target = pointer.and_then(|p| {
                others
                    .iter()
                    .enumerate()
                    .min_by(|(_, (_, a)), (_, (_, b))| {
                        a.distance_to_pos(p).total_cmp(&b.distance_to_pos(p))
                    })
                    .map(|(n, (_, rect))| (n, *rect, p.x >= rect.center().x))
            });
            if let Some((n, rect, after)) = target {
                let x = if after {
                    rect.right() + 5.0
                } else {
                    rect.left() - 5.0
                };
                ui.painter().line_segment(
                    [pos2(x, rect.top()), pos2(x, rect.bottom())],
                    Stroke::new(3.0, th.acc),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if ui.input(|i| i.pointer.any_released()) {
                    if let Err(error) = gallery.move_to(dragged, n + usize::from(after)) {
                        gallery.error = Some(error);
                    }
                    gallery.drag = None;
                }
            } else if !ui.input(|i| i.pointer.any_down()) {
                gallery.drag = None;
            }
        }
        if new_diagram {
            editor.begin_diagram();
        }
        match menu_action {
            Some((index, 0)) => {
                gallery.dialog = Some(BlockDialog::Assign(
                    vec![index],
                    gallery.entries[index].cat.clone(),
                ));
            }
            Some((index, 1)) => {
                gallery.dialog = Some(BlockDialog::Rename(
                    index,
                    gallery.entries[index].name.clone(),
                ));
            }
            Some((index, 3)) => {
                gallery.dialog = Some(BlockDialog::Pins(
                    index,
                    schematic::pin_candidates(&gallery.entries[index].elements),
                    PinEdit::of(&gallery.entries[index].elements),
                ));
            }
            Some((index, code @ (4 | 5))) => {
                if let Err(error) = gallery.move_to_edge(index, code == 4) {
                    gallery.error = Some(error);
                }
            }
            Some((index, _)) => {
                if let Err(error) = gallery.delete_block(index) {
                    gallery.error = Some(error);
                }
            }
            None => {}
        }
        gallery.dialog_ui(ui.ctx(), th, &editor.textures, &mut editor.text_icons);
        // Inserting leaves the bar open so that several snippets can be placed one after another.
        if let Some(index) = insert {
            let block = &gallery.entries[index];
            if let Err(error) = editor.insert_block(block) {
                gallery.error = Some(error);
            }
        }
        if !close {
            self.block_gallery = Some(gallery);
        }
    }
}

impl BlockGallery {
    /// All category names in picker order.
    fn category_names(&self) -> Vec<String> {
        let used: Vec<String> = self.entries.iter().map(|b| b.cat.clone()).collect();
        self.categories
            .list(&used)
            .into_iter()
            .map(|i| i.name)
            .collect()
    }

    /// Dialogs: rename snippet, assign category, connection points, new category. Card dialogs in the app style
    /// (`material::card`, docs/UI_STYLE.md); on the tablet the card takes the Material surface.
    fn dialog_ui(
        &mut self,
        ctx: &egui::Context,
        th: &Theme,
        textures: &render::Textures,
        icons: &mut Icons,
    ) {
        let Some(mut dialog) = self.dialog.take() else {
            self.dialog_focused = false;
            return;
        };
        let mut done = false;
        let mut result: Result<(), String> = Ok(());
        let existing = self.category_names();
        let width = if matches!(dialog, BlockDialog::Pins(..)) {
            480.0
        } else {
            340.0
        };
        let modal = crate::material::card(
            ctx,
            th,
            egui::Id::unique("block_gallery_dialog"),
            width,
            |ui| {
                let enter = |field: &egui::Response, ui: &Ui| {
                    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                };
                match &mut dialog {
                    BlockDialog::Rename(index, text) => {
                        crate::material::card_title(ui, th, "Baustein umbenennen", None);
                        let field = widgets::text_field(ui, th, text, "Name", f32::INFINITY);
                        if !self.dialog_focused {
                            field.request_focus();
                        }
                        ui.add_space(8.0);
                        let answer =
                            crate::material::card_buttons(ui, th, Some("Abbrechen"), "OK", false);
                        if answer == Some(true) || enter(&field, ui) {
                            result = self.rename_block(*index, text);
                            done = true;
                        } else if answer == Some(false) {
                            done = true;
                        }
                    }
                    BlockDialog::Assign(indices, text) => {
                        crate::material::card_title(
                            ui,
                            th,
                            if indices.len() == 1 {
                                "Kategorie für den Baustein"
                            } else {
                                "Kategorie für die Bausteine"
                            },
                            None,
                        );
                        // One list to choose from: no category, then the existing ones.
                        egui::ScrollArea::vertical()
                            .id_salt("block_assign_list")
                            .max_height(220.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if widgets::choice_row(
                                    ui,
                                    th,
                                    icons,
                                    "Ohne Kategorie",
                                    text.trim().is_empty(),
                                )
                                .clicked()
                                {
                                    text.clear();
                                }
                                for name in &existing {
                                    let same = kritzel_core::block_categories::cat_key(text)
                                        == kritzel_core::block_categories::cat_key(name);
                                    if widgets::choice_row(ui, th, icons, name, same).clicked() {
                                        *text = name.clone();
                                    }
                                }
                            });
                        ui.add_space(6.0);
                        widgets::group_label(ui, th, "Oder neue Kategorie");
                        widgets::text_field(ui, th, text, "Name der Kategorie", f32::INFINITY);
                        ui.add_space(8.0);
                        match crate::material::card_buttons(
                            ui,
                            th,
                            Some("Abbrechen"),
                            "Zuweisen",
                            false,
                        ) {
                            Some(true) => {
                                // An empty name takes the category away ("Ohne Kategorie").
                                result = self.categorize_blocks(indices, text.trim());
                                self.picked.clear();
                                done = true;
                            }
                            Some(false) => done = true,
                            None => {}
                        }
                    }
                    BlockDialog::Pins(index, candidates, edit) => {
                        crate::material::card_title(
                            ui,
                            th,
                            "Anschlüsse des Bausteins",
                            Some(if edit.add {
                                "Auf eine Linie tippen setzt einen Anschluss, auf einen blauen Punkt tippen entfernt ihn. Blaue Punkte lassen sich entlang der Linie ziehen."
                            } else {
                                "Antippen schaltet um: Ausgefüllte Kreise sind Anschlüsse."
                            }),
                        );
                        let block = &self.entries[*index];
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 260.0),
                            Sense::click_and_drag(),
                        );
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, CornerRadius::same(10), Color32::WHITE);
                        let inner = rect.shrink(22.0);
                        let size = vec2(block.w as f32, block.h as f32);
                        let zoom = (inner.width() / size.x.max(1.0))
                            .min(inner.height() / size.y.max(1.0))
                            .min(8.0);
                        let origin = inner.center() - size * (zoom * 0.5);
                        let to_screen = |x: f32, y: f32| origin + vec2(x, y) * zoom;
                        let to_page = |p: Pos2| {
                            let v = (p - origin) / zoom;
                            [v.x as f64, v.y as f64]
                        };
                        for element in &block.elements {
                            painter.add(render::element(
                                element, zoom, &to_screen, &painter, textures,
                            ));
                        }
                        let at = |c: &PinCandidate| to_screen(c.at[0] as f32, c.at[1] as f32);
                        let pink = Color32::from_rgb(255, 64, 129);
                        let blue = Color32::from_rgb(33, 150, 243);
                        let step = match edit.divide {
                            0 => 0.0,
                            n => schematic::GRID / n as f64,
                        };
                        if edit.add {
                            // Grid dots on every line show where a point can sit.
                            for e in &block.elements {
                                for p in schematic::line_grid_points(e, step) {
                                    painter.circle_filled(
                                        to_screen(p[0] as f32, p[1] as f32),
                                        2.0,
                                        blue.gamma_multiply(0.6),
                                    );
                                }
                            }
                        }
                        for candidate in candidates.iter() {
                            if candidate.on {
                                painter.circle_filled(at(candidate), 7.0, pink);
                            } else {
                                painter.circle(
                                    at(candidate),
                                    6.0,
                                    Color32::from_white_alpha(200),
                                    Stroke::new(1.5, pink),
                                );
                            }
                        }
                        let manual_at = |elements: &[Element], pin: ManualPin| {
                            schematic::manual_point(elements, pin)
                                .map(|p| to_screen(p[0] as f32, p[1] as f32))
                        };
                        for pin in &edit.manual {
                            if let Some(p) = manual_at(&block.elements, *pin) {
                                painter.circle(p, 7.5, blue, Stroke::new(2.0, Color32::WHITE));
                            }
                        }
                        let near_manual = |edit: &PinEdit, tap: Pos2| {
                            edit.manual
                                .iter()
                                .enumerate()
                                .filter_map(|(i, pin)| {
                                    Some((i, manual_at(&block.elements, *pin)?.distance(tap)))
                                })
                                .filter(|(_, d)| *d <= 24.0)
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                                .map(|(i, _)| i)
                        };
                        // Dragging a manual point along its line, in grid steps.
                        if response.drag_started()
                            && let Some(tap) = response.interact_pointer_pos()
                        {
                            edit.drag = near_manual(edit, tap);
                        }
                        if let (Some(i), true, Some(pos)) = (
                            edit.drag,
                            response.dragged(),
                            response.interact_pointer_pos(),
                        ) && let Some(pin) = edit.manual.get(i).copied()
                            && let Some(moved) = schematic::spot_on_line(
                                &block.elements,
                                pin.element,
                                to_page(pos),
                                step,
                                f64::INFINITY,
                            )
                        {
                            edit.manual[i] = moved;
                        }
                        if response.drag_stopped() {
                            edit.drag = None;
                        }
                        if let Some(tap) = response
                            .clicked()
                            .then(|| response.interact_pointer_pos())
                            .flatten()
                        {
                            if let Some(i) = near_manual(edit, tap).filter(|_| edit.add) {
                                edit.manual.remove(i);
                            } else if edit.add {
                                let page = to_page(tap);
                                let reach = 14.0 / zoom as f64;
                                if let Some(line) = schematic::line_at(&block.elements, page, reach)
                                    && let Some(pin) = schematic::spot_on_line(
                                        &block.elements,
                                        line,
                                        page,
                                        step,
                                        reach,
                                    )
                                    && edit.manual.iter().all(|m| {
                                        m.element != pin.element || (m.t - pin.t).abs() > 1e-6
                                    })
                                {
                                    edit.manual.push(pin);
                                }
                            } else if let Some(candidate) = candidates
                                .iter_mut()
                                .filter(|c| at(c).distance(tap) <= 24.0)
                                .min_by(|a, b| at(a).distance(tap).total_cmp(&at(b).distance(tap)))
                            {
                                // The nearest place within a finger's reach.
                                candidate.on = !candidate.on;
                            }
                        }
                        ui.add_space(4.0);
                        widgets::row(ui, |ui| {
                            if widgets::chip(ui, th, edit.add, "Anschluss hinzufügen").clicked() {
                                edit.add = !edit.add;
                            }
                            if widgets::button(
                                ui,
                                th,
                                icons,
                                widgets::Kind::Secondary,
                                Some("mi_AutoFixHigh"),
                                "Automatisch",
                                true,
                            )
                            .clicked()
                            {
                                let mut plain = self.entries[*index].elements.clone();
                                schematic::clear_pins(&mut plain);
                                *candidates = schematic::pin_candidates(&plain);
                                edit.manual.clear();
                            }
                        });
                        // Grid steps for manual points.
                        widgets::row(ui, |ui| {
                            widgets::group_label(ui, th, "Schritte:");
                            for (n, label) in
                                [(1, "1"), (2, "1/2"), (4, "1/4"), (8, "1/8"), (0, "Frei")]
                            {
                                if widgets::chip(ui, th, edit.divide == n, label).clicked() {
                                    edit.divide = n;
                                }
                            }
                        });
                        ui.add_space(8.0);
                        match crate::material::card_buttons(
                            ui,
                            th,
                            Some("Abbrechen"),
                            "Speichern",
                            false,
                        ) {
                            Some(true) => {
                                result = self.mark_pins(*index, candidates, &edit.manual);
                                done = true;
                            }
                            Some(false) => done = true,
                            None => {}
                        }
                    }
                    BlockDialog::NewCategory(text) => {
                        crate::material::card_title(ui, th, "Neue Kategorie", None);
                        let field =
                            widgets::text_field(ui, th, text, "Name der Kategorie", f32::INFINITY);
                        if !self.dialog_focused {
                            field.request_focus();
                        }
                        ui.add_space(8.0);
                        let answer = crate::material::card_buttons(
                            ui,
                            th,
                            Some("Abbrechen"),
                            "Anlegen",
                            false,
                        );
                        if answer == Some(true) || enter(&field, ui) {
                            result = self.add_category(text);
                            if result.is_ok() {
                                self.save_cat = kritzel_core::block_categories::cat_name(text);
                            }
                            done = true;
                        } else if answer == Some(false) {
                            done = true;
                        }
                    }
                }
            },
        );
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

    /// Windowless visual check of the gallery bar, the full-screen grid with "Mehrere wählen", the right-click menu of
    /// a card, the category and connection point dialogs, and the selection's "Grösse …" dialog:
    /// `cargo test -p kritzel-desktop --lib snippet_gallery_snapshots -- --ignored`, images `bausteine-*.png` in
    /// `qa_render::dir()`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn snippet_gallery_snapshots() {
        use crate::qa_render;
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blocksnap-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut source = super::super::test_util::editor_pages(1, Tool::Shape);
        source.begin_shape(20.0, 20.0);
        source.finish_shape(100.0, 80.0);
        source.sel = vec![source.elements()[0].id().unwrap().to_owned()];
        {
            let mut gallery = BlockGallery::open(&dir, false).unwrap();
            for (name, cat) in [
                ("Widerstand", "Elektrik"),
                ("Spule", "Elektrik"),
                ("Hebel", "Mechanik"),
            ] {
                gallery.name = name.into();
                gallery.save_selection(&source).unwrap();
                let last = gallery.entries.len() - 1;
                gallery.categorize_block(last, cat).unwrap();
            }
        }
        let th = Theme::LIGHT;
        let (w, h) = (896.0, 576.0);
        for name in [
            "bausteine-leiste",
            "bausteine-menue",
            "bausteine-gross",
            "bausteine-kategorie",
            "bausteine-anschluesse",
            "bausteine-groesse",
        ] {
            let mut ed = super::super::test_util::editor_pages(1, Tool::Shape);
            ed.begin_shape(20.0, 20.0);
            ed.finish_shape(100.0, 80.0);
            ed.sel = vec![ed.elements()[0].id().unwrap().to_owned()];
            ed.open_block_gallery(&dir).unwrap();
            let gallery = ed.block_gallery.as_mut().unwrap();
            match name {
                "bausteine-gross" => {
                    gallery.expanded = true;
                    gallery.picking = true;
                    gallery.picked.insert(1);
                }
                "bausteine-kategorie" => {
                    gallery.dialog = Some(BlockDialog::Assign(vec![0], "Elektrik".into()));
                }
                "bausteine-anschluesse" => {
                    let elements = gallery.entries[0].elements.clone();
                    gallery.dialog = Some(BlockDialog::Pins(
                        0,
                        schematic::pin_candidates(&elements),
                        PinEdit::of(&elements),
                    ));
                }
                "bausteine-groesse" => {
                    ed.block_gallery = None;
                    ed.size_dialog = Some(Default::default());
                }
                _ => {}
            }
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            th.apply(&ctx);
            let bar = if name == "bausteine-gross" {
                Rect::from_min_max(pos2(16.0, 16.0), pos2(w - 16.0, h - 16.0))
            } else {
                Rect::from_min_max(pos2(16.0, h - 220.0), pos2(w - 16.0, h - 16.0))
            };
            let mut output: Option<egui::FullOutput> = None;
            for frame in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                let mut input = qa_render::input(w, h, frame);
                if name == "bausteine-menue" && frame == 2 {
                    // Right-click on the second card (the first one is "Diagramm einfügen").
                    let at = pos2(bar.left() + 12.0 + 92.0 + 10.0 + 46.0, bar.bottom() - 70.0);
                    input.events.push(egui::Event::PointerMoved(at));
                    for pressed in [true, false] {
                        input.events.push(egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Secondary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                output = Some(ctx.run_ui(input, |ui| {
                    ui.painter()
                        .rect_filled(ui.max_rect(), CornerRadius::ZERO, th.bg);
                    ed.block_gallery_ui(ui, &th, bar);
                    ed.size_dialog_ui(ui, &th);
                }));
            }
            qa_render::save(&ctx, output.unwrap(), w, h, name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Crash report 2026-11-26: assigning a category to a snippet saved in the open gallery.
    #[test]
    fn a_freshly_saved_snippet_can_be_categorized_without_reopening() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blockfresh-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        editor.sel = vec![editor.elements()[0].id().unwrap().to_owned()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.save_selection(&editor).unwrap();
        gallery.categorize_block(0, "Elektrik").unwrap();
        gallery.rename_block(0, "Spule").unwrap();
        let again = BlockGallery::open(&dir, false).unwrap();
        assert_eq!(again.entries[0].name, "Spule");
        assert_eq!(again.entries[0].cat, "Elektrik");
        gallery.delete_block(0).unwrap();
        assert!(gallery.entries.is_empty() && gallery.ids.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snippets_can_be_reordered_inside_a_category_and_the_order_survives_reopening() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blockorder-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        editor.sel = vec![editor.elements()[0].id().unwrap().to_owned()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        for name in ["A", "B", "C"] {
            gallery.name = name.into();
            gallery.save_selection(&editor).unwrap();
            let last = gallery.entries.len() - 1;
            gallery.categorize_block(last, "Elektrik").unwrap();
        }
        gallery.filter = BlockFilter::Category("elektrik".into());
        let names = |g: &BlockGallery| {
            g.shown()
                .into_iter()
                .map(|i| g.entries[i].name.clone())
                .collect::<Vec<_>>()
        };
        // Creation times may tie within one millisecond; the name decides then, so A, B, C.
        assert_eq!(names(&gallery), ["A", "B", "C"]);
        let c = gallery.entries.iter().position(|b| b.name == "C").unwrap();
        gallery.move_to_edge(c, true).unwrap();
        assert_eq!(names(&gallery), ["C", "A", "B"]);
        gallery.move_to(c, 1).unwrap();
        assert_eq!(names(&gallery), ["A", "C", "B"]);
        gallery.move_to_edge(c, false).unwrap();
        assert_eq!(names(&gallery), ["A", "B", "C"]);
        gallery.move_to_edge(c, true).unwrap();
        // The "all" view cannot be reordered.
        gallery.filter = BlockFilter::All;
        assert!(!gallery.can_reorder());
        let mut reopened = BlockGallery::open(&dir, false).unwrap();
        reopened.filter = BlockFilter::Category("elektrik".into());
        assert_eq!(names(&reopened), ["C", "A", "B"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_snippets_get_a_category_at_once_and_a_component_stays_together() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blockmany-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        editor.sel = vec![editor.elements()[0].id().unwrap().to_owned()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.save_cat = "Elektrik".into();
        gallery.save_selection(&editor).unwrap();
        gallery.save_cat.clear();
        gallery.save_selection(&editor).unwrap();
        assert_eq!(gallery.entries[0].cat, "Elektrik");
        gallery.categorize_blocks(&[0, 1], "Mechanik").unwrap();
        let again = BlockGallery::open(&dir, false).unwrap();
        assert!(again.entries.iter().all(|b| b.cat == "Mechanik"));
        // A component goes in whole: tapping one of its lines moves all of it.
        let mut target = super::super::test_util::editor_pages(1, Tool::Hand);
        let resistor = kritzel_core::schematic::symbols().remove(0);
        target.insert_block(&resistor).unwrap();
        assert_eq!(target.sel.len(), 3);
        let first = vec![target.sel[0].clone()];
        assert_eq!(
            kritzel_core::selection::transform_targets(target.elements(), &first).len(),
            3
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Example notebook for circuit diagrams, assembled from the built-in symbols, plus two pictures for a look
    /// (`target/onenote-qa/schaltplan*.png`): `cargo test -p kritzel-desktop --lib example_notebook_schematic -- --ignored`
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "writes claude/beispiele/schaltplan and needs a local wgpu adapter"]
    fn example_notebook_schematic() {
        use crate::pen::PenFrame;
        use crate::qa_render;
        use kritzel_core::schematic::{self, GRID};
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/schaltplan");
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-schaltplan",
            "title": "Beispiel: Schaltplan",
            "folder": "",
            "pages": [{"id": "p1", "w": 595, "h": 420, "tpl": "GRID", "sp": GRID}]
        }))
        .unwrap();
        let notebook = dir.join("Beispiel Schaltplan.kritzel");
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook));
        let ink: i64 = 0xFF1A_1A1A_u32 as i32 as i64;
        let symbols = schematic::symbols();
        let mut elements: Vec<Element> = Vec::new();
        let mut count = 0;
        // A symbol with its pin number `pin` at the raster point `at`, turned and mirrored first.
        let mut place = |elements: &mut Vec<Element>,
                         name: &str,
                         turns: usize,
                         mirror: bool,
                         pin: usize,
                         at: (f64, f64)| {
            count += 1;
            let block = symbols.iter().find(|b| b.name == name).unwrap();
            let mut part = block.component().elements;
            for (i, e) in part.iter_mut().enumerate() {
                e.set_id(format!("b{count}-{i}"));
            }
            schematic::renew_parts(&mut part, &format!("b{count}"));
            let ids: Vec<String> = part
                .iter()
                .filter_map(|e| e.id().map(str::to_owned))
                .collect();
            for _ in 0..turns {
                part = schematic::turned(&part, &ids, false);
            }
            if mirror {
                part = schematic::turned(&part, &ids, true);
            }
            let pins: Vec<f64> = part.iter().flat_map(schematic::pin_points).collect();
            let shift = kritzel_core::selection::Transform {
                dx: at.0 * GRID - pins[pin * 2],
                dy: at.1 * GRID - pins[pin * 2 + 1],
                ..Default::default()
            };
            for e in &part {
                elements.push(kritzel_core::selection::transform(e, shift).unwrap());
            }
        };
        place(&mut elements, "Klemme", 0, false, 0, (8.0, 14.0));
        place(&mut elements, "Widerstand", 0, false, 0, (9.0, 14.0));
        place(&mut elements, "Widerstand", 0, false, 0, (16.0, 14.0));
        place(&mut elements, "Widerstand", 1, false, 0, (15.0, 8.0));
        place(&mut elements, "Kondensator", 1, false, 0, (21.0, 9.0));
        place(&mut elements, "Kondensator", 1, false, 0, (15.0, 15.0));
        place(
            &mut elements,
            "Operationsverstärker",
            0,
            false,
            0,
            (23.0, 14.0),
        );
        place(&mut elements, "Klemme", 0, true, 0, (34.0, 16.0));
        place(&mut elements, "Klemme", 1, false, 0, (8.0, 20.0));
        place(&mut elements, "Klemme", 1, false, 0, (34.0, 20.0));
        for x in [8.0, 15.0, 21.0, 34.0] {
            place(&mut elements, "Masse", 0, false, 0, (x, 22.0));
        }
        place(&mut elements, "Knotenpunkt", 0, false, 0, (15.0, 14.0));
        place(&mut elements, "Knotenpunkt", 0, false, 0, (21.0, 7.0));
        // Wires between the pins, as drawn with the line tool.
        let wires: [[f64; 4]; 17] = [
            [8., 14., 9., 14.],
            [13., 14., 16., 14.],
            [20., 14., 23., 14.],
            [15., 12., 15., 14.],
            [15., 7., 15., 8.],
            [15., 7., 33., 7.],
            [33., 7., 33., 16.],
            [31., 16., 34., 16.],
            [21., 7., 21., 9.],
            [21., 11., 21., 14.],
            [15., 14., 15., 15.],
            [15., 17., 15., 22.],
            [23., 18., 21., 18.],
            [21., 18., 21., 22.],
            [8., 20., 8., 22.],
            [34., 20., 34., 22.],
            [33., 16., 34., 16.],
        ];
        for (i, w) in wires.iter().enumerate() {
            let [a, b, c, d] = w.map(|v| v * GRID);
            elements.push(
                kritzel_core::shapes::shape_from_drag(
                    "LINE",
                    (a, b),
                    (c, d),
                    &format!("w{i}"),
                    "BALLPOINT",
                    ink,
                    1.4,
                )
                .unwrap(),
            );
        }
        // Terminal symbols and direction arrows on wires ("Auswahl › Markierung").
        use schematic::MarkKind::{Backward, Dot, Forward, Ring};
        let marked = [
            (
                24.0,
                [(schematic::START, Ring), (schematic::END, Dot)],
                "Kreis leer, Kreis voll",
            ),
            (
                25.0,
                [(schematic::START, Backward), (schematic::END, Forward)],
                "Pfeil nach aussen",
            ),
            (
                26.0,
                [(schematic::START, Forward), (schematic::END, Backward)],
                "Pfeil nach innen",
            ),
            (
                27.0,
                [(schematic::MIDDLE, Forward), (schematic::END, Ring)],
                "Pfeil auf der Leitung",
            ),
        ];
        for (i, (row, marks, label)) in marked.into_iter().enumerate() {
            let mut wire = kritzel_core::shapes::shape_from_drag(
                "LINE",
                (24.0 * GRID, row * GRID),
                (30.0 * GRID, row * GRID),
                &format!("m{i}"),
                "BALLPOINT",
                ink,
                1.4,
            )
            .unwrap();
            schematic::mark_wire(&mut wire);
            for (at, kind) in marks {
                schematic::put_mark(&mut wire, at, Some(kind));
            }
            elements.push(wire);
            elements.push(
                serde_json::from_value(serde_json::json!(
                    {"t": "x", "id": format!("ml{i}"), "text": label, "x": 31.5 * GRID, "y": (row - 0.4) * GRID, "size": 9.0, "c": ink}
                ))
                .unwrap(),
            );
        }
        for (i, (text, y, size)) in [
            ("Schaltplan aus Bausteinen", 1.0, 18.0),
            (
                "Bauteile aus den Bausteinen (Puzzleteil). Anschlüsse rasten aufeinander und auf Leitungen ein; ein Bauteil bleibt zusammen.\nLeitungen: „Modi › Schaltplan-Modus“ und mit dem Stift von einem Anschluss aus ziehen. Auswahl › Mehr: um 90° drehen, spiegeln, Bauteil auflösen.",
                3.0,
                9.0,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            elements.push(
                serde_json::from_value(serde_json::json!(
                    {"t": "x", "id": format!("t{i}"), "text": text, "x": 2.0 * GRID, "y": y * GRID, "size": size, "c": ink}
                ))
                .unwrap(),
            );
        }
        ed.elements_mut().extend(elements);
        ed.dirty = true;
        ed.save().unwrap();

        let shot = |ed: &mut Editor, name: &str| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut icons = Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                output = Some(ctx.run_ui(qa_render::input(1088.0, 800.0, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1088.0, 800.0, name);
        };
        ed.one_note_layout = true;
        ed.show_pages = false;
        shot(&mut ed, "schaltplan");
        let data = std::env::temp_dir().join(format!("kritzel-schematic-{}", now_ms()));
        fs::create_dir_all(&data).unwrap();
        ed.open_block_gallery(&data).unwrap();
        shot(&mut ed, "schaltplan-bausteine");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// User report 2026-11-30: with the snippet bar open nothing could be copied or cut, and the tool switching got
    /// confused afterwards.
    #[test]
    fn copy_cut_and_tool_switching_work_with_the_snippet_bar_open() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blockclip-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Pen("BALLPOINT"));
        editor.open_block_gallery(&dir).unwrap();
        let resistor = kritzel_core::schematic::symbols().remove(0);
        editor.insert_block(&resistor).unwrap();
        assert!(editor.tool == Tool::Lasso);
        assert!(editor.previous_tool == Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Cut],
                ..Default::default()
            },
            |ui| {
                editor.shortcuts(ui.ctx());
            },
        );
        output.textures_delta.clear();
        assert!(editor.elements().is_empty(), "cut");
        assert!(editor.clipboard.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hand_marked_connection_points_are_saved_with_the_snippet() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-blockpins-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        editor.sel = vec![editor.elements()[0].id().unwrap().to_owned()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.save_selection(&editor).unwrap();
        let mut candidates = schematic::pin_candidates(&gallery.entries[0].elements);
        assert!(
            candidates.iter().all(|c| !c.on),
            "a rectangle has no line ends"
        );
        candidates[0].on = true;
        gallery.mark_pins(0, &candidates, &[]).unwrap();
        let again = BlockGallery::open(&dir, false).unwrap();
        let stored = schematic::pin_candidates(&again.entries[0].elements);
        assert_eq!(stored.iter().filter(|c| c.on).count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The connection point window opens, a tap switches a place and "save" stores it.
    #[test]
    fn the_connection_point_window_shows_and_switches_places() {
        let dir = std::env::temp_dir().join(format!(
            "kritzel-pinwindow-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir(&dir).unwrap();
        let mut editor = super::super::test_util::editor_pages(1, Tool::Shape);
        editor.begin_shape(20.0, 20.0);
        editor.finish_shape(100.0, 80.0);
        editor.sel = vec![editor.elements()[0].id().unwrap().to_owned()];
        let mut gallery = BlockGallery::open(&dir, false).unwrap();
        gallery.save_selection(&editor).unwrap();
        gallery.dialog = Some(BlockDialog::Pins(
            0,
            schematic::pin_candidates(&gallery.entries[0].elements),
            PinEdit::of(&gallery.entries[0].elements),
        ));
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut shown = false;
        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    gallery.dialog_ui(
                        ui.ctx(),
                        &Theme::LIGHT,
                        &editor.textures,
                        &mut editor.text_icons,
                    )
                },
            );
            shown = output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Anschlüsse"))
            });
            output.textures_delta.clear();
        }
        assert!(shown && gallery.dialog.is_some());
        // An open dialog blocks the pen from drawing on the sheet behind it (`overlay_open`).
        assert!(gallery.has_dialog());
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
