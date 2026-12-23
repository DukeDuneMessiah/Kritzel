//! Native folder picker and linking of local storage locations. The path rules live in the core.
use super::*;
use crate::host::fs;
use crate::theme::AppMenu;
use kritzel_core::notebook_locations::{NotebookLocation, NotebookLocations};
use std::sync::mpsc;

#[derive(Default)]
pub(super) struct LocationsUi {
    pub open: bool,
    picker: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// The default subfolder was changed in the dialog and is not saved yet.
    subfolder_dirty: bool,
    /// Folders of the Nextcloud client, read once each time the dialog opens (small file).
    client_folders: Option<Vec<kritzel_core::nextcloud_client::ClientFolder>>,
    /// The dialog shows its Nextcloud sign-in page; the folder choice follows by itself.
    sign_in: bool,
    /// Choose a Nextcloud folder for a Nextcloud storage location.
    remote: Option<RemoteBrowser>,
}

/// Folder picker in Nextcloud: current path, its subfolders (read in the background).
struct RemoteBrowser {
    account: crate::nextcloud_host::Account,
    path: String,
    folders: Vec<String>,
    error: String,
    loading: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
}

impl RemoteBrowser {
    fn open(ctx: &egui::Context, account: crate::nextcloud_host::Account, path: String) -> Self {
        let mut browser = RemoteBrowser {
            account,
            path: String::new(),
            folders: vec![],
            error: String::new(),
            loading: None,
        };
        browser.go(ctx, path);
        browser
    }

    /// Switch to `path` and read its subfolders in the background.
    fn go(&mut self, ctx: &egui::Context, path: String) {
        let (tx, rx) = mpsc::channel();
        let (account, target, ctx) = (self.account.clone(), path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = crate::nextcloud_host::dav_children(&account, &target).map(|entries| {
                let mut names: Vec<String> = entries
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|e| {
                        e.item.is_folder && !kritzel_core::folder_sync::ignored(&e.item.name)
                    })
                    .map(|e| e.item.name)
                    .collect();
                names.sort_by_key(|n| n.to_lowercase());
                names
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.path = path;
        self.folders.clear();
        self.error.clear();
        self.loading = Some(rx);
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok(folders) => self.folders = folders,
                Err(error) => self.error = error,
            }
            self.loading = None;
        }
    }
}

enum Action {
    Select(Option<String>),
    Unlink(String),
    Reorder(String, usize),
    Pick,
    Link(PathBuf),
    /// Choose a Nextcloud folder (shows the folder picker or, when not signed in, the sign-in page).
    BrowseRemote,
    LinkRemote(String),
}

/// Short form "cloud.example.org › 01_Uni/E2" for notices.
fn remote_label(server: &str, path: &str) -> String {
    let host = server.split_once("://").map_or(server, |(_, h)| h);
    if path.trim_matches('/').is_empty() {
        host.to_owned()
    } else {
        format!("{host} › {}", path.trim_matches('/'))
    }
}

/// Hint for a storage location: Nextcloud storage location or a folder synced by the Nextcloud client.
fn nextcloud_note(
    location: Option<&NotebookLocation>,
    dir: &Path,
    client: &[kritzel_core::nextcloud_client::ClientFolder],
) -> Option<String> {
    if let Some(remote) = location.and_then(NotebookLocation::remote) {
        return Some(format!(
            "Nextcloud-Ablage · {}",
            remote_label(&remote.server, &remote.path)
        ));
    }
    let (folder, remote) = crate::nextcloud_client_host::client_folder_of(dir, client)?;
    Some(format!(
        "Nextcloud-Client · {}{}",
        remote_label(&folder.server, &remote),
        if folder.virtual_files {
            " · Dateien auf Abruf"
        } else {
            ""
        }
    ))
}

pub(super) fn location_directory(
    location: &NotebookLocation,
    create: bool,
) -> Result<PathBuf, String> {
    let requested = location.data_path()?;
    let parent = fs::canonicalize(&location.parent).map_err(|error| {
        format!(
            "Fachordner „{}“ ist nicht erreichbar: {error}",
            location.name
        )
    })?;
    if create {
        match fs::create_dir(&requested) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(format!(
                    "Ablageordner konnte nicht angelegt werden: {error}"
                ));
            }
        }
    }
    let directory = fs::canonicalize(&requested).map_err(|error| {
        format!(
            "Ablageordner „{}“ ist nicht erreichbar: {error}",
            requested.display()
        )
    })?;
    if !directory.is_dir() || directory.parent() != Some(parent.as_path()) {
        return Err("Die Ablage muss ein Unterordner des gewählten Fachordners sein.".into());
    }
    Ok(directory)
}

impl App {
    pub(super) fn locations_ui(&mut self, ctx: &egui::Context, th: &Theme) {
        let mut action = None;
        if let Some(result) = self
            .locations_ui
            .picker
            .as_ref()
            .and_then(|rx| match rx.try_recv() {
                Ok(path) => Some(path),
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
                Err(mpsc::TryRecvError::Empty) => None,
            })
        {
            self.locations_ui.picker = None;
            action = result.map(Action::Link);
        }
        if !self.locations_ui.open {
            if let Some(action) = action {
                self.location_action(ctx, action);
            }
            return;
        }
        if self.locations_ui.client_folders.is_none() {
            self.locations_ui.client_folders = Some(crate::nextcloud_client_host::client_folders());
        }
        if let Some(browser) = &mut self.locations_ui.remote {
            browser.poll();
        }
        if self.locations_ui.sign_in
            && let Some(account) = self.onedrive.nextcloud_account()
        {
            self.locations_ui.sign_in = false;
            self.onedrive.end_ablage_sign_in();
            self.locations_ui.remote = Some(RemoteBrowser::open(ctx, account, String::new()));
        }
        let client = self.locations_ui.client_folders.clone().unwrap_or_default();

        let mut close = false;
        let active = self.cfg.locations.active.clone();
        let width = (ctx.content_rect().width() - 56.0).clamp(260.0, 600.0);
        // The look of the newer dialogs (`material::card`, `widgets`), user feedback 2026-12-13.
        let icons = &mut self.icons;
        let modal = crate::material::card(
            ctx,
            th,
            egui::Id::unique("kritzel_notebook_locations"),
            width,
            |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if self.locations_ui.sign_in {
                    crate::material::card_title(
                        ui,
                        th,
                        "Fach aus der Nextcloud",
                        Some("Melde dich an, dann wählst du hier den Ordner des Fachs."),
                    );
                    if self.onedrive.ablage_sign_in_ui(ui, ctx, th, icons) {
                        self.locations_ui.sign_in = false;
                        self.onedrive.end_ablage_sign_in();
                    }
                    return;
                }
                if let Some(browser) = &mut self.locations_ui.remote {
                    if remote_browser_ui(ui, ctx, th, icons, browser, &client, &mut action) {
                        self.locations_ui.remote = None;
                    }
                    return;
                }
                let sub = self.cfg.settings.notebook_subfolder.trim().to_string();
                crate::material::card_title(
                    ui,
                    th,
                    "Fächer und Ablagen",
                    Some(&crate::i18n::trs(format!(
                        "Jedes Fach ist ein Ordner, z. B. Mathe. Kritzel legt seine Hefte darin im Unterordner „{}“ ab; \
                         PDFs und andere Unterlagen bleiben, wo sie sind. Das gewählte Fach zeigt die Bibliothek.",
                        if sub.is_empty() { "00_Kritzel" } else { &sub }
                    ))),
                );
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() * 0.5).max(120.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if let Some(root) = &self.cfg.root {
                            let mut path =
                                kritzel_core::file_browser::display_path(&root.join("_data"));
                            if let Some(note) = nextcloud_note(None, &root.join("_data"), &client) {
                                path = format!("{note} · {path}");
                            }
                            match location_card(
                                ui,
                                th,
                                crate::i18n::t("Kritzel-Ordner"),
                                &path,
                                active.is_none(),
                                None,
                                &mut Vec::new(),
                            ) {
                                Some(CardAction::Select) => action = Some(Action::Select(None)),
                                Some(CardAction::Unlink | CardAction::Move(_)) | None => {}
                            }
                        }
                        let mut rows = Vec::new();
                        let total = self.cfg.locations.entries.len();
                        for (i, location) in self.cfg.locations.entries.iter().enumerate() {
                            let mut path = location
                                .data_path()
                                .map(|p| kritzel_core::file_browser::display_path(&p))
                                .unwrap_or_default();
                            if let Some(note) =
                                nextcloud_note(Some(location), &location.parent, &client)
                            {
                                path = if location.remote().is_some() {
                                    note
                                } else {
                                    format!("{note} · {path}")
                                };
                            }
                            let selected = active.as_deref() == Some(location.id.as_str());
                            match location_card(
                                ui,
                                th,
                                &location.name,
                                &path,
                                selected,
                                Some((&location.id, i, total)),
                                &mut rows,
                            ) {
                                Some(CardAction::Select) => {
                                    action = Some(Action::Select(Some(location.id.clone())))
                                }
                                Some(CardAction::Unlink) => {
                                    action = Some(Action::Unlink(location.id.clone()))
                                }
                                Some(CardAction::Move(to)) => {
                                    action = Some(Action::Reorder(location.id.clone(), to))
                                }
                                None => {}
                            }
                        }
                        if let Some((from, to)) = location_drop(ui, th, &rows) {
                            action = Some(Action::Reorder(
                                self.cfg.locations.entries[from].id.clone(),
                                to,
                            ));
                        }
                        if self.cfg.locations.entries.is_empty() && self.cfg.root.is_none() {
                            ui.label(
                                egui::RichText::new(crate::i18n::t("Noch kein Fach verknüpft."))
                                    .color(th.muted),
                            );
                        }
                    });
                ui.add_space(4.0);
                // Subfolder for new subjects (same setting as under Settings › storage location).
                crate::widgets::row(ui, |ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Unterordner für neue Fächer"))
                            .font(font(13.0, W::Medium))
                            .color(th.ink),
                    );
                    let edit = crate::widgets::text_field(
                        ui,
                        th,
                        &mut self.cfg.settings.notebook_subfolder,
                        "00_Kritzel",
                        160.0,
                    );
                    if edit.changed() {
                        self.locations_ui.subfolder_dirty = true;
                    }
                    if edit.lost_focus() && self.locations_ui.subfolder_dirty {
                        self.locations_ui.subfolder_dirty = false;
                        if let Err(error) = self.cfg.save() {
                            action = None;
                            ui.label(egui::RichText::new(crate::i18n::tx(&error)).color(th.err));
                        }
                    }
                });
                let valid = kritzel_core::notebook_locations::validate_subdirectory(
                    self.cfg.settings.notebook_subfolder.trim(),
                );
                if let Err(error) = &valid {
                    ui.label(
                        egui::RichText::new(crate::i18n::tx(error))
                            .font(font(12.0, W::Regular))
                            .color(th.err),
                    );
                }
                ui.add_space(6.0);
                crate::widgets::row(ui, |ui| {
                    use crate::widgets::Kind::{Primary, Secondary};
                    let add = crate::widgets::button(
                        ui,
                        th,
                        icons,
                        Primary,
                        Some("m_add"),
                        "Fach hinzufügen …",
                        self.locations_ui.picker.is_none() && valid.is_ok(),
                    )
                    .on_hover_text(crate::i18n::t(
                        "Ordner wählen, z. B. Mathe. Der Unterordner für Hefte wird angelegt.",
                    ));
                    if add.clicked() {
                        action = Some(Action::Pick);
                    }
                    let remote = crate::widgets::button(
                        ui,
                        th,
                        icons,
                        Secondary,
                        Some("r_cloud"),
                        "Aus der Nextcloud …",
                        valid.is_ok(),
                    )
                    .on_hover_text(
                        crate::i18n::t("Ein Fach direkt aus der Nextcloud, ohne Nextcloud-Client (z. B. am Tablet): gleiche Ordner und Dateinamen wie am PC."),
                    );
                    if remote.clicked() {
                        action = Some(Action::BrowseRemote);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::widgets::button(ui, th, icons, Secondary, None, "Fertig", true)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            },
        );
        if close || modal.should_close() {
            self.locations_ui.open = false;
            self.locations_ui.client_folders = None;
            self.locations_ui.remote = None;
            self.locations_ui.sign_in = false;
            self.onedrive.end_ablage_sign_in();
            if std::mem::take(&mut self.locations_ui.subfolder_dirty) {
                if let Err(error) = self.cfg.save() {
                    self.toast(error);
                }
            }
        }
        if let Some(action) = action {
            self.location_action(ctx, action);
        }
    }

    pub(super) fn select_location(&mut self, ctx: &egui::Context, id: Option<String>) {
        self.location_action(ctx, Action::Select(id));
    }

    fn location_action(&mut self, ctx: &egui::Context, action: Action) {
        let mut locations = self.cfg.locations.clone();
        let result = match action {
            Action::Reorder(id, to) => {
                if locations.move_to(&id, to) {
                    self.store_locations(Some(ctx), locations, false)
                } else {
                    Ok(())
                }
            }
            Action::Select(id) => locations
                .select(id)
                .and_then(|()| self.store_locations(Some(ctx), locations, true)),
            Action::Unlink(id) => {
                // Nextcloud storage location: the bookmark goes away, the local copy stays (nothing is deleted).
                if let Some(location) = locations.entries.iter().find(|l| l.id == id)
                    && location.remote().is_some()
                {
                    self.ablage.cancel_for(&id);
                    crate::nextcloud_ablage::forget(&id);
                    self.toast(format!(
                        "Verknüpfung gelöst. Die lokale Kopie bleibt unter {}.",
                        location.parent.display()
                    ));
                }
                locations.unlink(&id);
                self.store_locations(Some(ctx), locations, false)
            }
            Action::Pick => {
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let picked = crate::dialoge::pick_folder("Fachordner wählen (z. B. Mathe)");
                    let _ = tx.send(picked);
                    ctx.request_repaint();
                });
                self.locations_ui.picker = Some(rx);
                Ok(())
            }
            Action::Link(parent) => {
                self.locations_ui.remote = None;
                self.link_location(locations, parent)
            }
            Action::BrowseRemote => {
                match self.onedrive.nextcloud_account() {
                    Some(account) => {
                        self.locations_ui.remote =
                            Some(RemoteBrowser::open(ctx, account, String::new()));
                    }
                    None => {
                        // Sign in first, on a page of this dialog (only for storage locations; the Kritzel folder
                        // keeps syncing as before).
                        self.locations_ui.sign_in = true;
                        self.onedrive.begin_ablage_sign_in();
                    }
                }
                Ok(())
            }
            Action::LinkRemote(path) => {
                let account = self.locations_ui.remote.take().map(|b| b.account);
                match account {
                    Some(account) => self.link_remote(locations, &account, path),
                    None => Ok(()),
                }
            }
        };
        if let Err(error) = result {
            self.toast(error);
        }
    }

    /// Links the chosen subject folder with the configured subfolder (default `00_Kritzel`).
    pub(super) fn link_location(
        &mut self,
        mut locations: NotebookLocations,
        parent: PathBuf,
    ) -> Result<(), String> {
        let subdirectory = match self.cfg.settings.notebook_subfolder.trim() {
            "" => "00_Kritzel".to_string(),
            name => name.to_string(),
        };
        let name = parent
            .file_name()
            .map_or_else(|| "Fach".into(), |n| n.to_string_lossy().into_owned());
        let mut location = NotebookLocation {
            id: format!("location-{}", now_ms()),
            name: name.clone(),
            parent,
            subdirectory: subdirectory.clone(),
            extra: Default::default(),
        };
        let directory = location_directory(&location, true)?;
        location.parent = directory
            .parent()
            .ok_or("Ablageordner hat keinen Fachordner.")?
            .to_path_buf();
        locations.insert(location)?;
        self.store_locations(None, locations, false)?;
        self.toast(format!(
            "Fach „{name}“ verknüpft · Hefte in {name}/{subdirectory}"
        ));
        Ok(())
    }

    /// Nextcloud storage location: local copy of the Nextcloud folder under the program data, linked with this folder.
    /// The
    /// first sync then downloads everything (starts when switching to the storage location).
    fn link_remote(
        &mut self,
        mut locations: NotebookLocations,
        account: &crate::nextcloud_host::Account,
        path: String,
    ) -> Result<(), String> {
        let subdirectory = match self.cfg.settings.notebook_subfolder.trim() {
            "" => "00_Kritzel".to_string(),
            name => name.to_string(),
        };
        let path = path.trim_matches('/').to_owned();
        let name = path
            .rsplit('/')
            .next()
            .filter(|n| !n.is_empty())
            .map_or_else(|| "Nextcloud".to_owned(), str::to_owned);
        let id = format!("location-{}", now_ms());
        let mirror = crate::nextcloud_ablage::mirror_dir(&id, &name)
            .ok_or("Kein Ordner für die lokale Kopie.")?;
        fs::create_dir_all(&mirror).map_err(|e| format!("Lokale Kopie anlegen: {e}"))?;
        let mut location = NotebookLocation {
            id,
            name: name.clone(),
            parent: mirror,
            subdirectory,
            extra: Default::default(),
        };
        location.set_remote(Some(&kritzel_core::notebook_locations::RemoteFolder {
            server: account.server.clone(),
            user: account.user_id.clone(),
            path,
        }));
        let directory = location_directory(&location, true)?;
        location.parent = directory
            .parent()
            .ok_or("Ablageordner hat keinen Fachordner.")?
            .to_path_buf();
        locations.insert(location)?;
        self.store_locations(None, locations, false)?;
        self.toast(format!(
            "Nextcloud-Ordner „{name}“ verknüpft · wird geladen …"
        ));
        Ok(())
    }

    fn store_locations(
        &mut self,
        ctx: Option<&egui::Context>,
        locations: NotebookLocations,
        close: bool,
    ) -> Result<(), String> {
        let active = self.cfg.locations.active().ok().flatten();
        let next_active = locations.active().ok().flatten();
        let switching = self.cfg.locations.active != locations.active;
        let refresh = switching || active != next_active;
        let stay_in_document = switching
            && self.cfg.settings.one_note_layout
            && (self.document_open() || self.ribbon_transitioning());
        if switching {
            self.save_documents()?;
        }
        let previous = std::mem::replace(&mut self.cfg.locations, locations);
        if let Err(error) = self.cfg.save() {
            self.cfg.locations = previous;
            return Err(error);
        }
        if switching {
            self.retire_location_editor();
            self.opening = None;
            self.tab_group.clear();
            self.tab_synced = None;
        }
        if refresh || (close && !self.document_open()) {
            self.refresh_library_location_with(ctx);
        } else {
            self.sync_library_subjects();
        }
        if stay_in_document {
            if (!self.lib.is_scanning() || self.lib.has_cached_scan())
                && self.try_open_recent_in_location()
            {
                self.pending_subject_open = false;
                self.subject_switch_since = None;
            } else if self.lib.is_scanning() {
                self.pending_subject_open = true;
                self.opening_in_ribbon = true;
                self.subject_switch_since = Some(Instant::now());
            } else {
                self.pending_subject_open = false;
                self.opening_in_ribbon = false;
                self.subject_switch_since = None;
            }
        } else if switching {
            self.pending_subject_open = false;
            self.opening_in_ribbon = false;
            self.subject_switch_since = None;
        }
        if close {
            self.lib.close_subjects();
            self.locations_ui.open = false;
        }
        Ok(())
    }
}

pub(super) struct LocationDrag(pub usize);

pub(super) fn location_drop(ui: &egui::Ui, th: &Theme, rows: &[Rect]) -> Option<(usize, usize)> {
    let from = egui::DragAndDrop::payload::<LocationDrag>(ui.ctx())?.0;
    rows.get(from)?;
    let area = rows
        .first()?
        .union(*rows.last()?)
        .expand2(vec2(0., 4.))
        .intersect(ui.clip_rect());
    let pos = ui.input(|i| i.pointer.interact_pos())?;
    let (gap, marker) = crate::drag_order::drop_in_line(rows, area, pos, true)?;
    let to = crate::drag_order::moved_to(from, gap)?;
    ui.painter().rect_filled(marker, 2.0, th.acc);
    if ui.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(ui.ctx());
        Some((from, to))
    } else {
        None
    }
}

pub(super) fn location_order_handle(
    ui: &egui::Ui,
    th: &Theme,
    rect: Rect,
    id: &str,
    index: usize,
    count: usize,
) {
    if count < 2 {
        return;
    }
    let drag = ui.interact(rect, ui.scope_id().with((id, index)), egui::Sense::drag());
    drag.dnd_set_drag_payload(LocationDrag(index));
    drag.on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(crate::i18n::t("Fach verschieben"));
    for dy in [-4.0, 0.0, 4.0] {
        let pos = rect.center() + vec2(0.0, dy);
        ui.painter().line_segment(
            [pos - vec2(5.0, 0.0), pos + vec2(5.0, 0.0)],
            Stroke::new(1.5, th.muted),
        );
    }
}

fn location_order_buttons(ui: &mut egui::Ui, index: usize, count: usize) -> Option<usize> {
    for (to, label) in [
        (index.checked_sub(1), "Nach oben"),
        ((index + 1 < count).then_some(index + 1), "Nach unten"),
    ] {
        if ui
            .add_enabled(to.is_some(), egui::Button::new(crate::i18n::tx(label)))
            .clicked()
        {
            return to;
        }
    }
    None
}

enum CardAction {
    Select,
    Unlink,
    Move(usize),
}

/// Card of a subject: name, path of the storage location, active mark and a menu to unlink.
fn location_card(
    ui: &mut egui::Ui,
    th: &Theme,
    name: &str,
    path: &str,
    active: bool,
    location: Option<(&str, usize, usize)>,
    rows: &mut Vec<Rect>,
) -> Option<CardAction> {
    let width = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(width, 62.0), egui::Sense::click());
    let fill = if active {
        th.accc
    } else if resp.hovered() {
        th.surface2
    } else {
        th.surface
    };
    ui.painter().rect(
        r,
        14.0,
        fill,
        Stroke::new(
            if active { 1.5 } else { 1.0 },
            if active { th.acc } else { th.line },
        ),
        egui::StrokeKind::Inside,
    );
    let dot = pos2(r.left() + 24.0, r.center().y);
    ui.painter()
        .circle_filled(dot, 7.0, if active { th.acc } else { th.line2 });
    if active {
        ui.painter().circle_filled(dot, 3.0, th.onacc);
    }
    let text_w = r.width()
        - 56.0
        - if location.is_some() { 96.0 } else { 0.0 }
        - if active { 64.0 } else { 0.0 };
    let line = |text: &str, size: f32, weight: W, color: Color32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.into(), font(size, weight), color);
        job.wrap = egui::text::TextWrapping {
            max_width: text_w.max(20.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        ui.painter().layout_job(job)
    };
    let title = line(name, 15.0, W::Semi, th.ink);
    ui.painter()
        .galley(pos2(r.left() + 44.0, r.top() + 11.0), title, th.ink);
    let sub = line(path, 12.0, W::Regular, th.muted);
    ui.painter()
        .galley(pos2(r.left() + 44.0, r.top() + 33.0), sub, th.muted);
    let mut act = None;
    let mut right = r.right() - 12.0;
    if let Some((id, i, count)) = location {
        rows.push(r);
        let more = Rect::from_center_size(pos2(right - 24.0, r.center().y), vec2(48.0, 48.0));
        let more_resp = ui
            .interact(
                more,
                ui.scope_id().with(("location_more", id)),
                egui::Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Mehr"));
        if more_resp.hovered() {
            ui.painter().circle_filled(more.center(), 16.0, th.line);
        }
        ui.painter().text(
            more.center(),
            Align2::CENTER_CENTER,
            "⋯",
            font(18.0, W::Semi),
            th.muted,
        );
        egui::Popup::menu(&more_resp).app_menu().show(|ui| {
            if let Some(to) = location_order_buttons(ui, i, count) {
                act = Some(CardAction::Move(to));
                ui.close();
            }
            if ui
                .button(crate::i18n::t("Verknüpfung lösen"))
                .on_hover_text(crate::i18n::t(
                    "Ordner und Hefte bleiben erhalten; Kritzel zeigt das Fach nur nicht mehr an.",
                ))
                .clicked()
            {
                act = Some(CardAction::Unlink);
            }
        });
        let grip = Rect::from_center_size(more.center() - vec2(48.0, 0.0), more.size());
        location_order_handle(ui, th, grip, "location_card", i, count);
        right -= 96.0;
    }
    if active {
        let pill =
            egui::Rect::from_min_size(pos2(right - 56.0, r.center().y - 11.0), vec2(56.0, 22.0));
        ui.painter().rect_filled(pill, 11.0, th.acc);
        ui.painter().text(
            pill.center(),
            Align2::CENTER_CENTER,
            crate::i18n::t("Aktiv"),
            font(11.5, W::Semi),
            th.onacc,
        );
    }
    if resp.clicked() && act.is_none() && !active {
        act = Some(CardAction::Select);
    }
    resp.on_hover_text(path);
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independently_named_locations_preserve_paths_and_never_fall_back_when_offline() {
        let base = std::env::temp_dir().join(format!(
            "kritzel-locations-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let parent_a = base.join("Mathe");
        let parent_b = base.join("Physik");
        fs::create_dir_all(&parent_a).unwrap();
        fs::create_dir_all(&parent_b).unwrap();
        let mut cfg = Config::from_json(serde_json::json!({
            "root": base.join("Alt"),
            "futureConfig": true
        }));
        let make = |id: &str, parent: &Path, name: &str| NotebookLocation {
            id: id.into(),
            name: parent.file_name().unwrap().to_string_lossy().into_owned(),
            parent: parent.to_path_buf(),
            subdirectory: name.into(),
            extra: Default::default(),
        };
        let math = make("math", &parent_a, "01_Kritzel");
        let physics = make("physics", &parent_b, "00_Notizen");
        let a = location_directory(&math, true).unwrap();
        let b = location_directory(&physics, true).unwrap();
        cfg.locations.insert(math).unwrap();
        cfg.locations.insert(physics).unwrap();
        for (directory, title) in [(&a, "Mathematik Woche 1"), (&b, "Physik Woche 1")] {
            let meta: DocMeta = serde_json::from_value(serde_json::json!({
                "id":"w1","title":title,"pages":[{"id":"p1","w":595,"h":842,"tpl":"LINED"}]
            }))
            .unwrap();
            crate::host::save_notebook(&KritzelFile::new(meta), &directory.join("w1.kritzel"))
                .unwrap();
        }
        cfg = Config::from_json(cfg.json());
        let mut lib = Library::new();
        lib.set_location(cfg.data_directory().unwrap(), Some("Physik".into()));
        assert_eq!(lib.split_candidates("")[0].meta.title, "Physik Woche 1");
        cfg.locations.select(Some("math".into())).unwrap();
        lib.set_location(cfg.data_directory().unwrap(), Some("Mathe".into()));
        assert_eq!(lib.split_candidates("")[0].meta.title, "Mathematik Woche 1");
        assert_eq!(lib.split_candidates("")[0].path, a.join("w1.kritzel"));
        fs::remove_file(a.join("w1.kritzel")).unwrap();
        fs::remove_dir(&a).unwrap();
        assert!(cfg.data_directory().is_err());
        assert_eq!(cfg.locations.active.as_deref(), Some("math"));
        assert!(cfg.json()["futureConfig"].as_bool().unwrap());
        assert!(!parent_a.join("01_Kritzel").exists());
        cfg.locations.select(None).unwrap();
        assert_eq!(
            cfg.data_directory().unwrap(),
            Some(base.join("Alt").join("_data"))
        );
        fs::remove_file(b.join("w1.kritzel")).unwrap();
        fs::remove_dir(&b).unwrap();
        fs::remove_dir(parent_a).unwrap();
        fs::remove_dir(parent_b).unwrap();
        fs::remove_dir(base).unwrap();
    }
}

/// Local folder of the Nextcloud client for a Nextcloud path, if it is already synced on this device.
fn client_local_path(
    server: &str,
    remote: &str,
    client: &[kritzel_core::nextcloud_client::ClientFolder],
) -> Option<PathBuf> {
    let remote = remote.trim_matches('/');
    client
        .iter()
        .filter(|f| f.server.eq_ignore_ascii_case(server.trim_end_matches('/')))
        .filter_map(|f| {
            let rest = if f.target_path.is_empty() {
                remote
            } else if remote == f.target_path {
                ""
            } else {
                remote.strip_prefix(&format!("{}/", f.target_path))?
            };
            let path = if rest.is_empty() {
                PathBuf::from(&f.local_path)
            } else {
                rest.split('/')
                    .fold(PathBuf::from(&f.local_path), |p, part| p.join(part))
            };
            path.is_dir().then_some(path)
        })
        .next()
}

/// Folder picker in Nextcloud. Returns `true` if it should close.
fn remote_browser_ui(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    th: &Theme,
    icons: &mut crate::icons::Icons,
    browser: &mut RemoteBrowser,
    client: &[kritzel_core::nextcloud_client::ClientFolder],
    action: &mut Option<Action>,
) -> bool {
    use crate::widgets::Kind::{Primary, Secondary};
    use crate::widgets::button;
    let mut go_to: Option<String> = None;
    let mut cancel = false;
    crate::material::card_title(
        ui,
        th,
        "Nextcloud-Ordner wählen",
        Some(crate::i18n::t(
            "Wähle das Fach, z. B. Physik 2. Kritzel legt eine Kopie des ganzen Ordners (auch PDFs) auf dieses Gerät und \
             gleicht sie ab; die Hefte liegen darin im Unterordner wie am PC.",
        )),
    );
    // Breadcrumbs: account › folder › subfolder
    ui.horizontal_wrapped(|ui| {
        let host = remote_label(&browser.account.server, "");
        if ui.link(host).clicked() {
            go_to = Some(String::new());
        }
        let mut acc = String::new();
        for part in browser.path.split('/').filter(|p| !p.is_empty()) {
            ui.label(egui::RichText::new("›").color(th.muted));
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            if ui.link(part).clicked() {
                go_to = Some(acc.clone());
            }
        }
    });
    // Is the folder already available here via the Nextcloud client? Then better link the local folder.
    if !browser.path.is_empty()
        && let Some(local) = client_local_path(&browser.account.server, &browser.path, client)
    {
        ui.label(
            egui::RichText::new(crate::i18n::trs(format!(
                "Dieser Ordner ist auf diesem Gerät schon über den Nextcloud-Client da ({}). Dann besser den lokalen Ordner \
                 als Fach verknüpfen, sonst liegt er doppelt hier.",
                kritzel_core::file_browser::display_path(&local)
            )))
            .font(font(12.5, W::Regular))
            .color(th.acc),
        );
        if button(
            ui,
            th,
            icons,
            Secondary,
            Some("r_folder"),
            "Lokalen Ordner verknüpfen",
            true,
        )
        .clicked()
        {
            *action = Some(Action::Link(local));
        }
    }
    // Always the same height: the dialog does not change its size from folder to folder.
    let height = (ctx.content_rect().height() * 0.4).clamp(120.0, 300.0);
    crate::wheel_scroll::vertical(
        ui,
        "locations_list",
        egui::ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false]),
        |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let note = |ui: &mut egui::Ui, text: &str, color: Color32| {
                ui.label(
                    egui::RichText::new(crate::i18n::tx(text))
                        .font(font(13.0, W::Regular))
                        .color(color),
                );
            };
            if browser.loading.is_some() {
                note(ui, "Lädt …", th.muted);
            } else if !browser.error.is_empty() {
                note(ui, &browser.error, th.err);
            } else if browser.folders.is_empty() {
                note(ui, "Keine Unterordner.", th.muted);
            }
            for name in &browser.folders {
                let extra = crate::new_menu::Extra {
                    unfolded: Some(false),
                    ..Default::default()
                };
                if crate::new_menu::row(ui, th, icons, "r_folder", name, extra).clicked() {
                    go_to = Some(if browser.path.is_empty() {
                        name.clone()
                    } else {
                        format!("{}/{name}", browser.path)
                    });
                }
            }
        },
    );
    ui.add_space(6.0);
    crate::widgets::row(ui, |ui| {
        // Up through the folders, then back to the subjects.
        if button(ui, th, icons, Secondary, None, "Zurück", true).clicked() {
            match browser.path.rsplit_once('/') {
                Some((parent, _)) => go_to = Some(parent.to_owned()),
                None if browser.path.is_empty() => cancel = true,
                None => go_to = Some(String::new()),
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ready = !browser.path.is_empty() && browser.loading.is_none();
            let link = button(
                ui,
                th,
                icons,
                Primary,
                None,
                "Diesen Ordner verknüpfen",
                ready,
            )
            .on_hover_text(crate::i18n::t(
                "Das ganze Konto lässt sich nicht verknüpfen, nur ein Ordner darin.",
            ));
            if link.clicked() {
                *action = Some(Action::LinkRemote(browser.path.clone()));
            }
        });
    });
    if let Some(path) = go_to {
        browser.go(ctx, path);
    }
    cancel
}

#[cfg(test)]
mod nextcloud_tests {
    use super::*;

    #[test]
    fn a_remote_folder_maps_back_to_the_local_client_folder() {
        let dir = std::env::temp_dir().join(format!("kritzel-loc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Uni").join("E2")).unwrap();
        let local = dir
            .join("Uni")
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let client = vec![kritzel_core::nextcloud_client::ClientFolder {
            server: "https://cloud.example.org".into(),
            user: "anna".into(),
            display_name: String::new(),
            local_path: local,
            target_path: "01_Uni".into(),
            virtual_files: false,
            paused: false,
        }];
        assert_eq!(
            client_local_path("https://cloud.example.org/", "01_Uni/E2", &client),
            Some(dir.join("Uni").join("E2"))
        );
        assert_eq!(
            client_local_path("https://cloud.example.org", "01_Uni/Fehlt", &client),
            None
        );
        assert_eq!(
            client_local_path("https://andere.org", "01_Uni/E2", &client),
            None
        );
        assert_eq!(
            remote_label("https://cloud.example.org", "/a/b/"),
            "cloud.example.org › a/b"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
