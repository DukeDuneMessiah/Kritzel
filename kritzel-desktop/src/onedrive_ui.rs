//! "Sicherung und Cloud" (backup and cloud) window: choose a provider (OneDrive or Nextcloud), sign in, sync notebooks
//! (download, upload), sign out. The calls run in background threads (`onedrive_host`, `nextcloud_host`); the UI only
//! polls their result, a network call never runs within the frame.

use crate::nextcloud_host as nch;
use crate::onedrive_host::{self as host, Provider};
use crate::theme::{Theme, W, font};
use eframe::egui::{self, Color32, RichText};
use kritzel_core::nextcloud as nc;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// State for the icon in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CloudState {
    #[default]
    Off,
    Connected,
    Busy,
}

/// What the app must do after the window.
#[derive(Default)]
pub struct Updates {
    /// Reload the library completely (the trash or many notebooks changed).
    pub rescan: bool,
    /// App ID changed: save the settings.
    pub save_client_id: bool,
    /// Message at the end of a sync when the window is closed.
    pub toast: Option<String>,
    /// Notebooks the running sync has just stored: show them in the library immediately.
    pub files: Vec<PathBuf>,
    /// Time (ms) of a just uploaded backup: remember it in the settings.
    pub backup_at: Option<i64>,
}

/// Progress of the running sync, set by the sync thread.
#[derive(Default)]
pub struct SyncProgress {
    pub done: usize,
    pub total: usize,
    pub name: String,
    /// Waiting because a notebook is open.
    pub paused: bool,
    ready: Vec<PathBuf>,
    library_changed: bool,
}

/// Short form for the library header bar: (done, total, paused).
pub type SyncStatus = (usize, usize, bool);

/// Messages from the sign-in thread.
enum LoginEvent {
    /// Nextcloud: address where Kritzel is approved in the browser.
    Url(String),
    /// Hint about the chosen folder (comes before `Done`).
    Note(String),
    Done(Result<host::Account, String>),
}

struct Login {
    provider: Provider,
    /// OneDrive: device code and address.
    code: Option<host::DeviceCode>,
    /// Nextcloud: address for approval, as soon as Nextcloud has responded.
    url: Option<String>,
    /// Hint about the chosen folder, shown after sign-in.
    note: Option<String>,
    rx: mpsc::Receiver<LoginEvent>,
    cancel: Arc<AtomicBool>,
}

struct Job {
    rx: mpsc::Receiver<(Result<host::DownloadReport, String>, host::Account)>,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<SyncProgress>>,
}

#[derive(Default)]
pub struct OneDrive {
    pub open: bool,
    account: Option<host::Account>,
    loaded: bool,
    login: Option<Login>,
    job: Option<Job>,
    message: String,
    client_edit: String,
    /// The input field was already filled from the settings (otherwise a cleared field would immediately refill
    /// itself).
    client_loaded: bool,
    /// Sync bookmarks for the clouds on the cards (only set while signed in).
    sync: Option<Arc<kritzel_core::sync_state::SyncState>>,
    /// ID of the notebook currently open in the editor (the sync then rests and does not touch it).
    open_doc: Arc<Mutex<Option<String>>>,
    /// End of the last full sync (ms), for "Letzter Abgleich" (last sync) in the window.
    last_sync: Option<i64>,
    /// The last sync failed on the connection (cloud with two bars).
    offline: bool,
    /// Provider chosen in the window while nobody is signed in.
    choice: Provider,
    /// Nextcloud: entered address and folder.
    nc_server: String,
    nc_root: String,
    /// Nextcloud sign-in only for Nextcloud storage locations (the Kritzel folder does not sync with it).
    nc_ablage: Option<nch::Account>,
    /// The window was opened from "Fächer und Ablagen" (subjects and storage locations) to sign in for a Nextcloud
    /// storage location.
    for_ablage: bool,
}

impl OneDrive {
    /// Did the last sync fail on the connection?
    pub fn offline(&self) -> bool {
        self.offline
    }

    /// For the library header bar: how far the running sync is.
    pub fn status(&self) -> Option<SyncStatus> {
        let job = self.job.as_ref()?;
        let p = job.progress.lock().ok()?;
        Some((p.done, p.total, p.paused))
    }

    /// Tells the sync which notebook is open (every frame, without a copy as long as it stays the same).
    pub fn set_open_doc(&self, id: Option<&str>) {
        if let Ok(mut open) = self.open_doc.lock()
            && open.as_deref() != id
        {
            *open = id.map(str::to_owned);
        }
    }

    pub fn state(&mut self) -> CloudState {
        self.ensure_loaded();
        if self.job.is_some() || self.login.is_some() {
            CloudState::Busy
        } else if self.account.is_some() {
            CloudState::Connected
        } else {
            CloudState::Off
        }
    }

    /// Nextcloud sign-in for Nextcloud storage locations: the Kritzel folder's one or a separate one only for storage
    /// locations.
    pub fn nextcloud_account(&mut self) -> Option<nch::Account> {
        self.ensure_loaded();
        match &self.account {
            Some(host::Account::Nextcloud(account)) => Some(account.clone()),
            _ => self.nc_ablage.clone(),
        }
    }

    /// Open the window to sign in for a Nextcloud storage location (without syncing the Kritzel folder).
    pub fn request_nextcloud_for_ablage(&mut self) {
        self.ensure_loaded();
        self.open = true;
        self.for_ablage = true;
        self.choice = Provider::Nextcloud;
        self.message.clear();
    }

    /// Opens the sign-in window with Nextcloud chosen (README recording, without a stored account).
    #[cfg(test)]
    pub(crate) fn show_nextcloud_choice(&mut self) {
        self.loaded = true;
        self.open = true;
        self.choice = Provider::Nextcloud;
        self.nc_server = "cloud.example.org".into();
        if self.nc_root.is_empty() {
            self.nc_root = nc::DEFAULT_ROOT.to_owned();
        }
    }

    /// Name of the connected provider for hints in the library (`None`: not connected).
    pub fn provider_name(&mut self) -> Option<&'static str> {
        self.ensure_loaded();
        self.account.as_ref().map(|a| a.provider().name())
    }

    fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.loaded = true;
            self.account = host::load_account();
            self.nc_ablage = crate::nextcloud_host::load_account().filter(|a| !a.data_sync);
            if let Some(account) = &self.account {
                host::set_active_provider(account.provider());
                self.choice = account.provider();
            }
            if self.nc_root.is_empty() {
                self.nc_root = nc::DEFAULT_ROOT.to_owned();
            }
            self.last_sync = host::load_last_sync();
            self.reload_sync();
        }
    }

    fn reload_sync(&mut self) {
        self.sync = self
            .account
            .is_some()
            .then(|| Arc::new(host::load_sync_state()));
    }

    /// Sync status per notebook; `None` if no provider is connected.
    pub fn sync_state(&mut self) -> Option<Arc<kritzel_core::sync_state::SyncState>> {
        self.ensure_loaded();
        self.sync.clone()
    }

    fn start_onedrive_login(&mut self, ctx: &egui::Context, client_id: &str) {
        match host::start_device_login(client_id) {
            Ok(code) => {
                let (tx, rx) = mpsc::channel();
                let cancel = Arc::new(AtomicBool::new(false));
                let (flag, id, device, interval, deadline) = (
                    cancel.clone(),
                    client_id.trim().to_owned(),
                    code.device_code.clone(),
                    code.interval,
                    code.expires_in,
                );
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let started = std::time::Instant::now();
                    loop {
                        std::thread::sleep(std::time::Duration::from_secs(interval));
                        if flag.load(Ordering::Relaxed) {
                            return;
                        }
                        if started.elapsed().as_secs() > deadline {
                            let _ = tx.send(LoginEvent::Done(Err(
                                "Der Code ist abgelaufen. Bitte neu anmelden.".into(),
                            )));
                            break;
                        }
                        match host::poll_device_login(&id, &device) {
                            Ok(Some(tokens)) => {
                                let _ =
                                    tx.send(LoginEvent::Done(Ok(host::Account::OneDrive(tokens))));
                                break;
                            }
                            Ok(None) => {}
                            // No network in the background (browser in front): keep polling until the code expires.
                            Err(error) if host::is_transient_network_error(&error) => {
                                host::debug_log(&format!(
                                    "Nachfragen ohne Netz, neuer Versuch: {error}"
                                ));
                            }
                            Err(error) => {
                                let _ = tx.send(LoginEvent::Done(Err(error)));
                                break;
                            }
                        }
                    }
                    ctx.request_repaint();
                });
                self.login = Some(Login {
                    provider: Provider::OneDrive,
                    code: Some(code),
                    url: None,
                    note: None,
                    rx,
                    cancel,
                });
                self.message.clear();
            }
            Err(error) => self.message = error,
        }
    }

    /// Nextcloud: start sign-in in the background (Login Flow v2). The thread first reports the address for the
    /// browser, then polls every two seconds and finally reports the account.
    fn start_nextcloud_login(&mut self, ctx: &egui::Context) {
        if let Err(error) =
            nc::normalize_server(&self.nc_server).and(nc::normalize_root(&self.nc_root))
        {
            self.message = error;
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (flag, server, root, ctx) = (
            cancel.clone(),
            self.nc_server.clone(),
            self.nc_root.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let done = |result: Result<host::Account, String>| {
                let _ = tx.send(LoginEvent::Done(result));
                ctx.request_repaint();
            };
            let start = match nch::start_login(&server) {
                Ok((_, start)) => start,
                Err(error) => return done(Err(error)),
            };
            let _ = tx.send(LoginEvent::Url(start.login_url.clone()));
            ctx.request_repaint();
            let started = std::time::Instant::now();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(nc::LOGIN_POLL_INTERVAL_S));
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                if started.elapsed().as_secs() > nc::LOGIN_TIMEOUT_S {
                    return done(Err(
                        "Die Anmeldung ist abgelaufen. Bitte neu anmelden.".into()
                    ));
                }
                match nch::poll_login(&start) {
                    Ok(Some(credentials)) => {
                        let result = nch::finish_login(credentials, &root);
                        if let Ok(account) = &result
                            && let Some(note) = nch::root_note(account)
                        {
                            let _ = tx.send(LoginEvent::Note(note));
                        }
                        return done(result.map(host::Account::Nextcloud));
                    }
                    Ok(None) => {}
                    Err(error) if host::is_transient_network_error(&error) => {
                        host::debug_log(&format!(
                            "Nextcloud: Nachfragen ohne Netz, neuer Versuch: {error}"
                        ));
                    }
                    Err(error) => return done(Err(error)),
                }
            }
        });
        self.login = Some(Login {
            provider: Provider::Nextcloud,
            code: None,
            url: None,
            note: None,
            rx,
            cancel,
        });
        self.message.clear();
    }

    /// Is a provider connected (sign-in present)?
    pub fn is_connected(&mut self) -> bool {
        self.ensure_loaded();
        self.account.is_some()
    }

    /// Start a sync, like "Jetzt abgleichen" (sync now) in the window (for the library's sync icon). No window: the
    /// progress is shown as a bar next to the cloud, the result comes as a message. If one is already running, nothing
    /// happens.
    pub fn sync_now(&mut self, ctx: &egui::Context, data: PathBuf, pdf: host::PdfSync) -> bool {
        if self.job.is_some() || self.login.is_some() || self.account.is_none() {
            return false;
        }
        self.start_download(ctx, data, pdf);
        true
    }

    /// Partial sync only for the named notebooks (after deleting and when leaving a notebook); `library`: also sync the
    /// trash. `false` if a sync is already running (try again later).
    pub fn sync_ids(
        &mut self,
        ctx: &egui::Context,
        data: PathBuf,
        pdf: host::PdfSync,
        ids: std::collections::BTreeSet<String>,
        library: bool,
    ) -> bool {
        if self.job.is_some() || self.login.is_some() || self.account.is_none() {
            return false;
        }
        self.start_job(ctx, data, pdf, Some((ids, library)));
        true
    }

    fn start_download(&mut self, ctx: &egui::Context, data: PathBuf, pdf: host::PdfSync) {
        self.start_job(ctx, data, pdf, None);
    }

    fn start_job(
        &mut self,
        ctx: &egui::Context,
        data: PathBuf,
        pdf: host::PdfSync,
        scope: Option<(std::collections::BTreeSet<String>, bool)>,
    ) {
        let Some(mut account) = self.account.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(SyncProgress::default()));
        let (flag, shared, ctx) = (cancel.clone(), progress.clone(), ctx.clone());
        let open_doc = self.open_doc.clone();
        std::thread::spawn(move || {
            let update = |change: &dyn Fn(&mut SyncProgress)| {
                if let Ok(mut p) = shared.lock() {
                    change(&mut p);
                }
                ctx.request_repaint();
            };
            let hooks = host::SyncHooks {
                progress: &|done, total, name| {
                    update(&|p| {
                        p.done = done;
                        p.total = total;
                        p.name = name.to_owned();
                    })
                },
                cancelled: &|| flag.load(Ordering::Relaxed),
                open_doc: &|| open_doc.lock().ok().and_then(|open| open.clone()),
                doc_ready: &|path| update(&|p| p.ready.push(path.to_path_buf())),
                library_changed: &|| update(&|p| p.library_changed = true),
                paused: &|paused| update(&|p| p.paused = paused),
            };
            let report = match &scope {
                None => host::sync_all(&mut account, &data, &pdf, &hooks),
                Some((ids, library)) => {
                    host::sync_some(&mut account, &data, &pdf, ids, *library, &hooks)
                }
            };
            let _ = tx.send((report, account));
            ctx.request_repaint();
        });
        self.job = Some(Job {
            rx,
            cancel,
            progress,
        });
        self.message.clear();
    }

    /// Take over the sign-in result.
    fn finish_login(&mut self, result: Result<host::Account, String>) {
        match result {
            // Signed in only for Nextcloud storage locations: the Kritzel folder keeps syncing as before (or not at
            // all).
            Ok(host::Account::Nextcloud(mut account)) if self.for_ablage => {
                account.data_sync = false;
                let label = account.label();
                self.message = match crate::nextcloud_host::save_account(&account) {
                    Ok(()) => format!(
                        "Angemeldet als {label}. Unter „Fächer und Ablagen“ jetzt den Nextcloud-Ordner wählen."
                    ),
                    Err(error) => {
                        format!("Angemeldet als {label}, aber nicht gespeichert: {error}")
                    }
                };
                self.nc_ablage = Some(account);
                self.for_ablage = false;
            }
            Ok(account) => {
                let label = account.label();
                // If saving fails, the sign-in only lasts until exit: report that honestly.
                self.message = match host::save_account(&account) {
                    Ok(()) => format!("Angemeldet als {label}."),
                    Err(error) => {
                        format!("Angemeldet als {label}, aber nicht gespeichert: {error}")
                    }
                };
                host::set_active_provider(account.provider());
                if matches!(account, host::Account::Nextcloud(_)) {
                    // The same sign-in now applies to the Kritzel folder and storage locations.
                    self.nc_ablage = None;
                }
                self.for_ablage = false;
                self.account = Some(account);
                self.last_sync = host::load_last_sync();
                self.reload_sync();
            }
            Err(error) => self.message = error,
        }
        self.login = None;
    }

    fn report_text(report: host::DownloadReport, name: &str) -> String {
        let mut parts = Vec::new();
        if report.uploaded > 0 {
            parts.push(format!("{} hochgeladen", report.uploaded));
        }
        if report.loaded > 0 {
            parts.push(format!("{} neu geladen", report.loaded));
        }
        if report.trashed > 0 {
            parts.push(format!("{} in den Papierkorb gelegt", report.trashed));
        }
        if report.restored > 0 {
            parts.push(format!("{} wiederhergestellt", report.restored));
        }
        if report.purged > 0 {
            parts.push(format!(
                "{} endgültig gelöscht (30 Tage im Papierkorb)",
                report.purged
            ));
        }
        if report.pdfs > 0 {
            parts.push(format!("{} PDF(s) abgelegt", report.pdfs));
        }
        if report.pdfs_removed > 0 {
            parts.push(format!(
                "{} PDF(s) aus den Ordnern genommen",
                report.pdfs_removed
            ));
        }
        if report.blocks > 0 {
            parts.push(format!("{} Baustein(e)/Kategorien", report.blocks));
        }
        if report.backup_done.is_some() {
            parts.push("Sicherung hochgeladen".to_owned());
        }
        if report.folders_moved > 0 {
            parts.push(format!(
                "{} Ordner in {name} verschoben",
                report.folders_moved
            ));
        }
        if report.folders_removed > 0 {
            parts.push(format!(
                "{} Ordner in {name} entfernt",
                report.folders_removed
            ));
        }
        if report.pdfs_moved > 0 {
            parts.push(format!("{} PDF(s) verschoben", report.pdfs_moved));
        }
        if report.updated > 0 {
            parts.push(format!("{} aktualisiert", report.updated));
        }
        let mut text = if parts.is_empty() {
            "Alles abgeglichen.".to_owned()
        } else {
            format!("Abgleich fertig: {}.", parts.join(", "))
        };
        if report.conflicts > 0 {
            text += &format!(
                " {} Heft(e) wurden auf beiden Seiten geändert ({}): Deine Fassung gilt, die von {name} liegt als Kopie „… (Konflikt …)“ in der Bibliothek.",
                report.conflicts,
                report.conflict_titles.join(", ")
            );
        }
        if !report.pdf_skipped.is_empty() {
            text += &format!(
                " {} Heft(e) ohne neue PDF (Vektor nicht möglich, z. B. PDF-Hintergrund): {}.",
                report.pdf_skipped.len(),
                report
                    .pdf_skipped
                    .iter()
                    .take(3)
                    .map(|s| s.split(':').next().unwrap_or(s).to_owned())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if report.strange > 0 {
            text += &format!(" {} Konfliktkopie(n) übergangen.", report.strange);
        }
        if !report.failed.is_empty() {
            text += &format!(" Fehler: {}", report.failed.join("; "));
        }
        text
    }

    #[cfg(test)]
    pub(crate) fn choose_nextcloud_for_test(&mut self) {
        self.choice = Provider::Nextcloud;
    }

    /// Draw the window and take over results of background work.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        th: &Theme,
        icons: &mut crate::icons::Icons,
        client_id: &mut String,
        data_dir: Option<PathBuf>,
        pdf: host::PdfSync,
    ) -> Updates {
        self.ensure_loaded();
        let mut updates = Updates::default();
        // Running sync: show finished notebooks immediately, reload a changed trash.
        if let Some(job) = &self.job
            && let Ok(mut p) = job.progress.lock()
        {
            updates.files.append(&mut p.ready);
            if p.library_changed {
                p.library_changed = false;
                updates.rescan = true;
            }
        }
        if let Some(login) = &mut self.login {
            let mut finished = None;
            while let Ok(event) = login.rx.try_recv() {
                match event {
                    LoginEvent::Url(url) => {
                        // Open in the browser right away; the address stays in the window in case that fails.
                        if let Err(error) = crate::host::open_url(ctx, &url) {
                            self.message = error;
                        }
                        login.url = Some(url);
                    }
                    LoginEvent::Note(note) => login.note = Some(note),
                    LoginEvent::Done(result) => finished = Some(result),
                }
            }
            if let Some(result) = finished {
                let note = login.note.take();
                self.finish_login(result);
                if let Some(note) = note {
                    self.message = format!("{} {note}", self.message);
                }
            }
        }
        if let Some(job) = &self.job
            && let Ok((result, account)) = job.rx.try_recv()
        {
            // Connection error: the cloud shows "offline" until a run gets through again.
            self.offline = match &result {
                Ok(report) => report.failed.iter().any(|f| f.contains("Keine Verbindung")),
                Err(error) => error.contains("Keine Verbindung"),
            };
            // Only a complete run counts for "Letzter Abgleich" (last sync) (no abort, no overall error).
            if !job.cancel.load(Ordering::Relaxed) && result.is_ok() {
                let now = crate::library::now_ms();
                self.last_sync = Some(now);
                host::save_last_sync(now);
            }
            // OneDrive refreshes its access token along the way: remember it. Nextcloud changes nothing about the
            // sign-in.
            if matches!(account, host::Account::OneDrive(_)) {
                let _ = host::save_account(&account);
            }
            let name = account.provider().name();
            self.account = Some(account);
            self.reload_sync();
            self.message = match result {
                Ok(report) => {
                    updates.backup_at = report.backup_done;
                    if report.loaded > 0
                        || report.updated > 0
                        || report.trashed > 0
                        || report.restored > 0
                        || report.purged > 0
                    {
                        updates.rescan = true;
                    }
                    Self::report_text(report, name)
                }
                Err(error) => error,
            };
            self.job = None;
            // Window closed: show the result as a message (otherwise it is shown in the window).
            if !self.open && !self.message.is_empty() {
                updates.toast = Some(self.message.clone());
            }
        }
        if !self.open {
            return updates;
        }
        let mut close = false;
        // In the look of the newer dialogs (user feedback 2026-12-13: the Android-style window was hard to follow):
        // choose the cloud as a card, then the few fields it needs, the main button at the bottom right.
        use crate::widgets::Kind::{Primary, Secondary};
        let modal = crate::material::card(
            ctx,
            th,
            egui::Id::unique("onedrive_window"),
            480.0,
            |ui| {
                let subtitle = if self.login.is_some() {
                    "Anmeldung läuft …"
                } else if self.job.is_some() {
                    "Abgleich läuft …"
                } else if self.account.is_none() && !self.for_ablage {
                    "Deine Hefte auf allen Geräten: Kritzel gleicht seinen Ordner mit deiner Cloud ab."
                } else {
                    ""
                };
                crate::material::card_title(
                    ui,
                    th,
                    "Cloud-Abgleich",
                    (!subtitle.is_empty()).then_some(subtitle),
                );
                let body = |ui: &mut egui::Ui, text: &str| {
                    ui.label(
                        RichText::new(crate::i18n::tx(text))
                            .font(font(14.0, W::Regular))
                            .color(th.ink),
                    );
                    ui.add_space(4.0);
                };
                let hint = |ui: &mut egui::Ui, text: &str| {
                    ui.label(
                        RichText::new(crate::i18n::tx(text))
                            .font(font(12.5, W::Regular))
                            .color(th.muted),
                    );
                    ui.add_space(4.0);
                };
                let link = |ui: &mut egui::Ui, text: &str| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(crate::i18n::tx(text))
                                .font(font(15.0, W::Medium))
                                .color(th.acc)
                                .underline(),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                };
                // Status of a connection: a colored dot, the name in bold, details below.
                let status = |ui: &mut egui::Ui, ok: bool, title: &str, lines: &[String]| {
                    egui::Frame::new()
                        .fill(th.bg)
                        .stroke(egui::Stroke::new(1.0, th.line2))
                        .corner_radius(12.0)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(
                                    egui::vec2(12.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                let color = if ok {
                                    Color32::from_rgb(0x2E, 0xA0, 0x43)
                                } else {
                                    th.muted
                                };
                                ui.painter().circle_filled(dot.center(), 5.0, color);
                                ui.label(
                                    RichText::new(crate::i18n::tx(title))
                                        .font(font(14.0, W::Semi))
                                        .color(th.ink),
                                );
                            });
                            for line in lines {
                                ui.label(
                                    RichText::new(crate::i18n::tx(line))
                                        .font(font(12.5, W::Regular))
                                        .color(th.muted),
                                );
                            }
                        });
                    ui.add_space(8.0);
                };
                if let Some(login) = &self.login {
                    match login.provider {
                        Provider::OneDrive => {
                            let code = login.code.clone().unwrap_or_else(|| host::DeviceCode {
                                user_code: String::new(),
                                verification_uri: String::new(),
                                device_code: String::new(),
                                interval: 5,
                                expires_in: 0,
                            });
                            body(
                                ui,
                                "Tippe auf die Adresse: sie öffnet sich im Browser, der Code ist dann schon kopiert.",
                            );
                            // Tap the address: open the page and put the code into the clipboard right away (on the
                            // tablet at the end of the frame via `CopyOut`), so it only needs to be pasted there.
                            if link(ui, &code.verification_uri) {
                                ctx.copy_text(code.user_code.clone());
                                match crate::host::open_url(ctx, &code.verification_uri) {
                                    Ok(()) => {
                                        self.message = "Code kopiert, Seite wird geöffnet.".into()
                                    }
                                    Err(error) => self.message = error,
                                }
                            }
                            ui.add_space(8.0);
                            // The code itself: tapping only copies it.
                            let label = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(&code.user_code)
                                            .font(font(30.0, W::Medium))
                                            .color(th.ink),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if label.clicked() {
                                ctx.copy_text(code.user_code.clone());
                                self.message = "Code kopiert.".into();
                            }
                            ui.add_space(8.0);
                            hint(ui, "Warte auf die Anmeldung …");
                        }
                        Provider::Nextcloud => match &login.url {
                            Some(url) => {
                                body(
                                    ui,
                                    "Im Browser bei der Nextcloud anmelden und „Zugriff gewähren“ tippen. Öffnet sich nichts, hier tippen:",
                                );
                                let url = url.clone();
                                if link(ui, "Anmeldeseite öffnen") {
                                    match crate::host::open_url(ctx, &url) {
                                        Ok(()) => self.message = "Seite wird geöffnet.".into(),
                                        Err(error) => self.message = error,
                                    }
                                }
                                ui.add_space(8.0);
                                hint(ui, "Warte auf die Freigabe …");
                            }
                            None => hint(ui, "Verbinde mit der Nextcloud …"),
                        },
                    }
                    ui.add_space(6.0);
                    if crate::widgets::dialog_buttons(ui, th, icons, &[("Abbrechen", Secondary)])
                        == Some(0)
                    {
                        login.cancel.store(true, Ordering::Relaxed);
                        self.login = None;
                    }
                } else if let Some(job) = &self.job {
                    let (done, total, name, paused) = job
                        .progress
                        .lock()
                        .map(|p| (p.done, p.total, p.name.clone(), p.paused))
                        .unwrap_or_default();
                    body(
                        ui,
                        &if paused {
                            "Pausiert, solange ein Heft offen ist …".to_owned()
                        } else if total == 0 {
                            "Suche Änderungen …".to_owned()
                        } else {
                            format!("Abgleich {} von {} …", (done + 1).min(total), total)
                        },
                    );
                    if total > 0 {
                        ui.add(egui::ProgressBar::new(done as f32 / total as f32).fill(th.acc));
                        ui.add_space(6.0);
                        hint(ui, &name);
                    }
                    ui.add_space(6.0);
                    match crate::widgets::dialog_buttons(
                        ui,
                        th,
                        icons,
                        &[("Abbrechen", Secondary), ("Schliessen", Secondary)],
                    ) {
                        Some(0) => job.cancel.store(true, Ordering::Relaxed),
                        Some(1) => close = true,
                        _ => {}
                    }
                } else if self.account.is_none()
                    || (self.for_ablage
                        && self.nc_ablage.is_none()
                        && !matches!(self.account, Some(host::Account::Nextcloud(_))))
                {
                    // OneDrive syncs the Kritzel folder; only a Nextcloud sign-in for storage locations is wanted.
                    let ablage_only = self.account.is_some();
                    // Step 1: which cloud. Each card says in one line what it needs.
                    if !ablage_only && !self.for_ablage && self.nc_ablage.is_none() {
                        crate::widgets::group_label(ui, th, "1  Cloud wählen");
                        let width = ui.available_width();
                        for (provider, title, detail) in [
                            (
                                Provider::Nextcloud,
                                "Nextcloud",
                                "Eigene, Firmen- oder Hochschul-Cloud. Anmeldung im Browser, auch mit Zwei-Faktor.",
                            ),
                            (
                                Provider::OneDrive,
                                "OneDrive",
                                "Microsoft-Konto. Braucht eine Anwendungs-ID (Client-ID) aus dem Azure-Portal, dieselbe wie in Android Alt.",
                            ),
                        ] {
                            if crate::widgets::option_card(
                                ui,
                                th,
                                title,
                                detail,
                                self.choice == provider,
                                width,
                            )
                            .clicked()
                            {
                                self.choice = provider;
                                self.message.clear();
                            }
                        }
                        ui.add_space(8.0);
                    }
                    let shown = if ablage_only || self.for_ablage {
                        Provider::Nextcloud
                    } else {
                        self.choice
                    };
                    let step = !ablage_only && !self.for_ablage && self.nc_ablage.is_none();
                    match shown {
                        Provider::Nextcloud if self.nc_ablage.is_some() => {
                            let label = self
                                .nc_ablage
                                .as_ref()
                                .map(|a| a.label())
                                .unwrap_or_default();
                            status(
                                ui,
                                true,
                                "Angemeldet bei Nextcloud",
                                &[
                                    label,
                                    crate::i18n::t("Gilt für Nextcloud-Ablagen (Fächer direkt in der Nextcloud). Der Kritzel-Ordner gleicht damit noch nicht ab.").to_string(),
                                ],
                            );
                            match crate::widgets::dialog_buttons(
                                ui,
                                th,
                                icons,
                                &[
                                    ("Ganz abmelden", Secondary),
                                    ("Schliessen", Secondary),
                                    ("Kritzel-Ordner auch abgleichen", Primary),
                                ],
                            ) {
                                Some(0) => {
                                    if let Some(account) = self.nc_ablage.take() {
                                        self.nc_server = account.server.clone();
                                        std::thread::spawn(move || nch::revoke(&account));
                                    }
                                    nch::forget_account();
                                    self.message = "Bei Nextcloud abgemeldet.".into();
                                }
                                Some(1) => close = true,
                                Some(2) => {
                                    if let Some(mut account) = self.nc_ablage.take() {
                                        account.data_sync = true;
                                        self.finish_login(Ok(host::Account::Nextcloud(account)));
                                    }
                                }
                                _ => {}
                            }
                        }
                        Provider::OneDrive => {
                            crate::widgets::group_label(
                                ui,
                                th,
                                if step { "2  Anmelden" } else { "Anmelden" },
                            );
                            if !self.client_loaded {
                                self.client_edit.clone_from(client_id);
                                self.client_loaded = true;
                            }
                            crate::widgets::text_field(
                                ui,
                                th,
                                &mut self.client_edit,
                                "Anwendungs-ID (Client-ID) aus Azure",
                                ui.available_width(),
                            );
                            hint(
                                ui,
                                "Danach mit dem Microsoft-Konto anmelden, mit dem auch Android Alt abgleicht. Hefte aus „Kritzel/_data“ erscheinen dann hier.",
                            );
                            ui.add_space(6.0);
                            match crate::widgets::dialog_buttons(
                                ui,
                                th,
                                icons,
                                &[("Schliessen", Secondary), ("Anmelden", Primary)],
                            ) {
                                Some(0) => close = true,
                                Some(1) if self.client_edit.trim().is_empty() => {
                                    self.message =
                                        "Bitte zuerst die Anwendungs-ID eintragen.".into();
                                }
                                Some(1) => {
                                    self.client_edit = self.client_edit.trim().to_owned();
                                    if self.client_edit != client_id.as_str() {
                                        client_id.clone_from(&self.client_edit);
                                        updates.save_client_id = true;
                                    }
                                    let id = client_id.clone();
                                    self.start_onedrive_login(ctx, &id);
                                }
                                _ => {}
                            }
                        }
                        Provider::Nextcloud => {
                            let for_ablage = self.for_ablage;
                            crate::widgets::group_label(
                                ui,
                                th,
                                if step {
                                    "2  Adresse eingeben und anmelden"
                                } else {
                                    "Für Nextcloud-Ablagen anmelden"
                                },
                            );
                            let width = ui.available_width();
                            crate::widgets::text_field(
                                ui,
                                th,
                                &mut self.nc_server,
                                "Adresse, z. B. cloud.example.org",
                                width,
                            );
                            if !for_ablage {
                                ui.add_space(2.0);
                                crate::widgets::group_label(
                                    ui,
                                    th,
                                    "Ordner in der Nextcloud, den Kritzel abgleicht",
                                );
                                crate::widgets::text_field(
                                    ui,
                                    th,
                                    &mut self.nc_root,
                                    "Kritzel",
                                    width,
                                );
                            }
                            hint(
                                ui,
                                "Die Anmeldung läuft im Browser. Kritzel bekommt ein eigenes App-Passwort, das sich in der Nextcloud unter Einstellungen › Sicherheit jederzeit widerrufen lässt.",
                            );
                            if !for_ablage {
                                hint(
                                    ui,
                                    "Diesen Ordner nicht zusätzlich mit dem Nextcloud-Client synchronisieren, sonst gleichen zwei Programme dieselben Dateien ab.",
                                );
                            }
                            // Storage location itself inside a Nextcloud client folder: otherwise the notebooks travel
                            // twice.
                            if !for_ablage
                                && data_dir.as_ref().is_some_and(|d| {
                                    d.to_string_lossy().to_lowercase().contains("nextcloud")
                                })
                            {
                                hint(
                                    ui,
                                    "Deine Ablage liegt in einem Nextcloud-Ordner. Bleibt der Nextcloud-Client dafür aktiv, kommen die Hefte doppelt in die Nextcloud (einmal über den Client, einmal über Kritzel). Für den direkten Abgleich diesen Ordner im Client ausnehmen.",
                                );
                            }
                            if nc::normalize_server(&self.nc_server)
                                .is_ok_and(|s| nc::is_insecure(&s))
                            {
                                ui.label(
                                    RichText::new(crate::i18n::t(
                                        "Achtung: Ohne https:// geht das App-Passwort unverschlüsselt über das Netz.",
                                    ))
                                    .font(font(12.5, W::Medium))
                                    .color(th.err),
                                );
                            }
                            ui.add_space(6.0);
                            match crate::widgets::dialog_buttons(
                                ui,
                                th,
                                icons,
                                &[("Schliessen", Secondary), ("Im Browser anmelden", Primary)],
                            ) {
                                Some(0) => close = true,
                                Some(1) => self.start_nextcloud_login(ctx),
                                _ => {}
                            }
                        }
                    }
                } else if let Some(account) = self.account.clone() {
                    let name = account.provider().name();
                    let folder = match &account {
                        host::Account::Nextcloud(nc_account) => nc_account.root.clone(),
                        host::Account::OneDrive(_) => host::ROOT.to_owned(),
                    };
                    status(
                        ui,
                        true,
                        &format!("Verbunden mit {name}"),
                        &[
                            account.label(),
                            format!("Ordner: {folder}/_data"),
                            match self.last_sync {
                                Some(ms) => format!("Letzter Abgleich: {}", host::local_label(ms)),
                                None => "Noch nicht abgeglichen.".to_owned(),
                            },
                        ],
                    );
                    hint(
                        ui,
                        &format!(
                            "Kritzel lädt neue Hefte, lädt Änderungen hoch und gleicht beim Schließen eines Heftes ab. Haben beide Seiten dasselbe Heft geändert, bleibt die Fassung von {name} als Konfliktkopie erhalten."
                        ),
                    );
                    if data_dir.is_none() {
                        hint(ui, "Zuerst eine Ablage wählen.");
                    }
                    ui.add_space(6.0);
                    match crate::widgets::dialog_buttons(
                        ui,
                        th,
                        icons,
                        &[
                            ("Abmelden", Secondary),
                            ("Schliessen", Secondary),
                            ("Jetzt abgleichen", Primary),
                        ],
                    ) {
                        Some(0) => {
                            self.choice = account.provider();
                            self.account = None;
                            self.sync = None;
                            match account {
                                // Nextcloud: only stop syncing the Kritzel folder; the sign-in stays for
                                // Nextcloud storage locations (sign out completely afterwards in the Nextcloud tab).
                                host::Account::Nextcloud(mut nc_account) => {
                                    self.nc_server = nc_account.server.clone();
                                    nc_account.data_sync = false;
                                    let _ = nch::save_account(&nc_account);
                                    self.nc_ablage = Some(nc_account);
                                    self.message = "Der Kritzel-Ordner gleicht nicht mehr mit der Nextcloud ab. Die Anmeldung bleibt für Nextcloud-Ablagen; ganz abmelden hier unter Nextcloud.".into();
                                }
                                host::Account::OneDrive(_) => {
                                    host::forget_account(&account);
                                    self.message = "Abgemeldet.".into();
                                }
                            }
                        }
                        Some(1) => close = true,
                        Some(2) => {
                            if let Some(dir) = data_dir.clone() {
                                self.start_download(ctx, dir, pdf.clone());
                            }
                        }
                        _ => {}
                    }
                }
                if !self.message.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(crate::i18n::tx(&self.message))
                            .font(font(12.5, W::Medium))
                            .color(th.muted),
                    );
                }
            },
        );
        if modal.should_close() {
            close = true;
        }
        if close {
            self.open = false;
            // Refill from the settings the next time it opens.
            self.client_loaded = false;
            self.for_ablage = false;
        }
        updates
    }
}
