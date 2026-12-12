//! One background check for the public GitHub release used by all native hosts.
use eframe::egui;
use std::{sync::mpsc, time::Duration};

const RELEASES: &str = "https://github.com/DukeDuneMessiah/Kritzel/releases";
const LATEST: &str = "https://api.github.com/repos/DukeDuneMessiah/Kritzel/releases/latest";

#[derive(Default)]
pub(super) enum Update {
    #[default]
    Idle,
    Checking(mpsc::Receiver<Option<String>>),
    Current,
    Available(String),
    Dismissed,
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let result = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(result)
}

fn latest(installed: [u32; 3]) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .user_agent("Kritzel release check")
        .build()
        .into();
    let mut reply = agent.get(LATEST).call().ok()?;
    let body = reply
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_to_string()
        .ok()?;
    let release: serde_json::Value = serde_json::from_str(&body).ok()?;
    let tag = release["tag_name"].as_str()?;
    (tag.starts_with('v') && version(tag)? > installed).then(|| tag.to_owned())
}

impl Update {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, area: egui::Rect) -> f32 {
        if !cfg!(test) && matches!(self, Self::Idle) {
            *self = match version(env!("KRITZEL_VERSION")) {
                Some(installed) => {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    crate::host::spawn_job(move || {
                        let _ = tx.send(latest(installed));
                        ctx.request_repaint();
                    });
                    Self::Checking(rx)
                }
                None => Self::Current,
            };
        }
        if let Self::Checking(rx) = self {
            match rx.try_recv() {
                Ok(Some(tag)) => *self = Self::Available(tag),
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => *self = Self::Current,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Self::Available(tag) = self {
            let url = format!("{RELEASES}/tag/{tag}");
            let mut ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("release-update")
                    .max_rect(area),
            );
            let (opened, dismissed) = ui
                .horizontal_wrapped(|ui| {
                    let height = if cfg!(target_os = "android") {
                        48.
                    } else {
                        24.
                    };
                    let title = format!("{} {tag}", crate::i18n::t("Update verfügbar"));
                    let opened = ui
                        .add(egui::Button::new(title).min_size(egui::vec2(0., height)))
                        .clicked();
                    let dismissed = ui
                        .add(
                            egui::Button::new(crate::i18n::t("Später"))
                                .min_size(egui::vec2(48., height)),
                        )
                        .clicked();
                    (opened, dismissed)
                })
                .inner;
            if opened && crate::host::open_url(ui.ctx(), &url).is_err() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            if dismissed {
                *self = Self::Dismissed;
                ui.ctx().request_repaint();
            }
            return ui.min_rect().bottom() - area.top() + 6.0;
        }
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn compares_numeric_stable_release_tags() {
        assert!(version("v0.10.0").unwrap() > version("0.9.4").unwrap());
        assert_eq!(version("0.4.0 (dev abcdefg)"), None);
        assert_eq!(version("v0.4.1-beta.1"), None);
        assert_eq!(version("v0.4.1/other"), None);
    }
}
