//! Links on a page: in text boxes (like the web app) and in PDFs (user request 2026-11-23).
//!
//! - **Inside the PDF** (table of contents, "see page 12"): a tap jumps to the target page and, if the link names
//!   one, to the spot on it; a chip "← Zurück zu Seite n" leads back for a few seconds. Works on PDF pages of a
//!   notebook, on a PDF opened directly and on PDF pages placed on an endless canvas.
//! - **Web and mail addresses** (PDF and text boxes): a small menu at the link with "Öffnen" (open), "Kopieren"
//!   (copy) and "Kommentieren" (comment, with the address as its text). The core checks every address
//!   (`normalize_link`: only http/https/mailto), so a crafted notebook or PDF cannot open `file:` or `javascript:`.
//!
//! Who follows a link: a finger tap and a mouse click without moving (where finger and mouse do not draw, setting
//! "Nur der Stift zeichnet"), and every tap with the hand tool. The pen keeps writing over links (user decision
//! 2026-11-23), so notes in a table of contents stay possible. Dragging over a link pans as before.
//!
//! Speed: the links of a PDF are read once per source in the background (`pdf_nav::links`) when the notebook shows
//! it; per frame only hash look-ups, the hit test runs on a tap or when the mouse moves.

use super::{Editor, Tool, View, scroll};
use crate::text_render;
use crate::theme::Theme;
use eframe::egui::{self, Pos2, Rect, RichText, Ui, vec2};
use kritzel_core::model::Element;
use kritzel_core::pdf_nav::Link;
use kritzel_core::text::TextFormat;
use kritzel_core::text::command::normalize_link;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};

/// Extra reach around PDF links in page points (lines of a table of contents are low).
const LINK_PAD: f64 = 3.0;
/// How long the chip back to the page before the jump stays.
const BACK_SECONDS: f64 = 8.0;

/// What a link does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum LinkHit {
    /// Checked web or mail address: offer the menu.
    Uri(String),
    /// Notebook page and, if known, the height on it (page points).
    Jump { page: usize, y: Option<f64> },
}

/// Open menu of a web link: address, where it was tapped (screen) and the page point (for a comment).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LinkMenu {
    pub url: String,
    pub at: Pos2,
    pub point: (f64, f64),
}

/// After a jump: back to this page and view.
struct LinkBack {
    page: usize,
    offset: egui::Vec2,
    zoom: f32,
    since: f64,
}

/// Links of one PDF source per page index.
type SourceLinks = HashMap<usize, Vec<Link>>;

/// Links of the PDF sources, read in the background (per source: links per PDF page).
#[derive(Default)]
pub(super) struct PdfLinks {
    loaded: HashMap<String, Arc<SourceLinks>>,
    loading: HashSet<String>,
    jobs: Vec<mpsc::Receiver<(String, SourceLinks)>>,
    back: Option<LinkBack>,
    /// The mouse was over a link at its last movement.
    hover: bool,
}

impl Editor {
    /// Links of a PDF page, if already read; otherwise starts reading the source in the background.
    fn pdf_page_links(&mut self, source: &str, index: usize) -> Option<Vec<Link>> {
        if let Some(pages) = self.pdf_links.loaded.get(source) {
            return pages.get(&index).cloned();
        }
        if self.pdf_links.loading.insert(source.to_owned())
            && let Some(bytes) = self.source_bytes(source)
        {
            let (tx, rx) = mpsc::channel();
            let name = source.to_owned();
            crate::host::spawn_job(move || {
                // A damaged PDF simply has no links.
                let links = kritzel_core::pdf_nav::links(bytes)
                    .map(|pages| pages.into_iter().collect())
                    .unwrap_or_default();
                let _ = tx.send((name, links));
            });
            self.pdf_links.jobs.push(rx);
        }
        None
    }

    /// Take over finished reads; a tap that came before its PDF was read is evaluated again.
    fn poll_pdf_links(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        self.pdf_links.jobs.retain(|rx| match rx.try_recv() {
            Ok(result) => {
                done.push(result);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => false,
        });
        for (source, links) in done {
            self.pdf_links.loaded.insert(source, Arc::new(links));
        }
        if !self.pdf_links.jobs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Wait for the links of all PDF sources being read (tests).
    #[cfg(test)]
    pub(super) fn wait_pdf_links(&mut self) {
        for rx in std::mem::take(&mut self.pdf_links.jobs) {
            if let Ok((source, links)) = rx.recv() {
                self.pdf_links.loaded.insert(source, Arc::new(links));
            }
        }
    }

    /// Start reading the links of the PDF shown on the current page (paper page with a PDF background); on an
    /// endless canvas those of all PDF sources of the notebook (their pages lie on it as images). Per frame only a
    /// few look-ups: the notebook has few sources.
    fn prefetch_pdf_links(&mut self) {
        if self.is_endless_page() {
            let missing: Vec<String> = self
                .file
                .meta
                .sources
                .iter()
                .filter(|s| {
                    !self.pdf_links.loaded.contains_key(*s) && !self.pdf_links.loading.contains(*s)
                })
                .cloned()
                .collect();
            for source in missing {
                self.pdf_page_links(&source, 0);
            }
            return;
        }
        let page = self.page_ref();
        let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) else {
            return;
        };
        if self.pdf_links.loaded.contains_key(source) || self.pdf_links.loading.contains(source) {
            return;
        }
        let source = source.to_owned();
        let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        self.pdf_page_links(&source, index);
    }

    /// Text-box link at a page point (topmost box first), already validated; otherwise `None`.
    fn text_link_at(&self, painter: &egui::Painter, x: f64, y: f64) -> Option<String> {
        self.elements().iter().rev().find_map(|e| {
            let Element::Text(t) = e else { return None };
            // Quick rejection: outside the (estimated) outline or without formatting there is no link.
            let b = kritzel_core::text::geometry::bounds(t);
            if x < b.l - 2.0 || x > b.r + 2.0 || y < b.t - 2.0 || y > b.b + 2.0 {
                return None;
            }
            let format = TextFormat::read(t);
            if !format.has_runs || format.runs.iter().all(|r| r.style.href.is_none()) {
                return None;
            }
            let layout = text_render::layout(t, &format, painter);
            layout.href_at(t, x, y).and_then(normalize_link)
        })
    }

    /// PDF link at a page point: on a paper page with a PDF background, or on a PDF page placed on the canvas.
    fn pdf_link_at(&mut self, x: f64, y: f64) -> Option<LinkHit> {
        let page = self.page_ref().clone();
        if let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) {
            let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let links = self.pdf_page_links(source, index)?;
            let link = kritzel_core::pdf_nav::link_at(&links, page.w, page.h, x, y, LINK_PAD)?;
            return self.link_hit(source, &link, false);
        }
        // PDF pages as images on the canvas (topmost first).
        let images: Vec<(String, usize, Rect)> = self
            .elements()
            .iter()
            .rev()
            .filter_map(|e| {
                let (source, index) = kritzel_core::assets::pdf_image_source(e)?;
                let Element::Image(image) = e else {
                    return None;
                };
                let r = Rect::from_min_size(
                    egui::pos2(image.x as f32, image.y as f32),
                    vec2(image.w as f32, image.h as f32),
                );
                r.contains(egui::pos2(x as f32, y as f32))
                    .then_some((source, index, r))
            })
            .collect();
        for (source, index, r) in images {
            let Some(links) = self.pdf_page_links(&source, index) else {
                continue;
            };
            if let Some(link) = kritzel_core::pdf_nav::link_at(
                &links,
                r.width() as f64,
                r.height() as f64,
                x - r.left() as f64,
                y - r.top() as f64,
                LINK_PAD,
            ) {
                return self.link_hit(&source, &link, true);
            }
        }
        None
    }

    /// What a found PDF link does. `on_canvas`: the PDF page lies as an image on the canvas.
    fn link_hit(&self, source: &str, link: &Link, on_canvas: bool) -> Option<LinkHit> {
        if let Some(uri) = &link.uri {
            return normalize_link(uri).map(LinkHit::Uri);
        }
        let target = link.page?;
        let share = link
            .target_y
            .zip(link.target_h)
            .filter(|(_, h)| *h > 0.0)
            .map(|(y, h)| y / h);
        if on_canvas {
            // The image of the target page on the same canvas.
            let (top, height) = self.elements().iter().find_map(|e| {
                let (s, i) = kritzel_core::assets::pdf_image_source(e)?;
                let Element::Image(img) = e else { return None };
                (s == source && i == target).then_some((img.y, img.h))
            })?;
            return Some(LinkHit::Jump {
                page: self.page,
                y: Some(top + share.unwrap_or(0.0) * height),
            });
        }
        let page = kritzel_core::pdf_nav::notebook_page(&self.file.meta.pages, source, target)?;
        let height = self.file.meta.pages[page].h;
        Some(LinkHit::Jump {
            page,
            y: share.map(|s| s * height),
        })
    }

    /// Any link at a page point: text boxes first, then the PDF.
    pub(super) fn link_at(&mut self, painter: &egui::Painter, x: f64, y: f64) -> Option<LinkHit> {
        if let Some(url) = self.text_link_at(painter, x, y) {
            return Some(LinkHit::Uri(url));
        }
        self.pdf_link_at(x, y)
    }

    /// Jump to a link target; remembers the view for the way back.
    fn follow(&mut self, page: usize, y: Option<f64>, now: f64) {
        self.pdf_links.back = Some(LinkBack {
            page: self.page,
            offset: self.offset,
            zoom: self.zoom,
            since: now,
        });
        self.save_or_toast_in_background();
        let endless = self.is_endless_page();
        if page != self.page {
            self.go_aligned(page, scroll::Align::Top);
        }
        // The target line a little below the top edge.
        if let Some(y) = y {
            if endless {
                self.offset.y = 24.0 - y as f32 * self.zoom;
                self.fling = None;
                self.stop_wheel_motion();
            } else if self.scroll_mode() {
                self.offset.y -= (y as f32 * self.zoom - 24.0).max(0.0);
                if let Some(rect) = self.canvas_rect {
                    self.scroll_clamp(rect);
                }
            }
        }
        self.invalidate_shapes();
    }

    fn go_back(&mut self) {
        let Some(back) = self.pdf_links.back.take() else {
            return;
        };
        if back.page != self.page {
            self.go_aligned(back.page, scroll::Align::Top);
        }
        self.offset = back.offset;
        self.zoom = back.zoom;
        self.invalidate_shapes();
    }

    /// After drawing the page: pointer over links, evaluate taps, the link menu and the chip back.
    pub(super) fn link_ui(&mut self, ui: &mut Ui, rect: Rect, th: &Theme, view: View) {
        let ctx = ui.ctx().clone();
        self.poll_pdf_links(&ctx);
        if self.input_blocked {
            return;
        }
        self.prefetch_pdf_links();
        // The mouse shows a hand over links where it does not draw; tested only when it moves.
        let follows = self.tool == Tool::Hand || self.stylus_only;
        if follows && self.text_edit.is_none() && self.link_prompt.is_none() {
            let hover = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| rect.contains(*p));
            if let Some(pos) = hover
                && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
            {
                let (x, y) = view.to_page(pos);
                self.pdf_links.hover = self.link_at(ui.painter(), x as f64, y as f64).is_some();
            }
            if self.pdf_links.hover && hover.is_some() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        let now = ui.input(|i| i.time);
        if let Some((x, y)) = self.link_tap.take()
            && !self.open_comment_at(x as f64, y as f64)
            && !self.open_angle_at(x as f64, y as f64)
        {
            let hit = self.link_at(ui.painter(), x as f64, y as f64);
            if hit.is_some() {
                // A tap on a link is not a place to type: no caret there.
                self.pointer.caret = None;
            }
            match hit {
                Some(LinkHit::Uri(url)) => {
                    self.link_prompt = Some(LinkMenu {
                        url,
                        at: view.to_screen(x, y),
                        point: (x as f64, y as f64),
                    });
                }
                Some(LinkHit::Jump { page, y }) => self.follow(page, y, now),
                None => {}
            }
        }
        self.back_chip(ui, rect, th, now);
        self.link_menu(&ctx, rect, th);
    }

    /// "← Zurück zu Seite n" at the bottom of the canvas for a few seconds after a jump.
    fn back_chip(&mut self, ui: &mut Ui, rect: Rect, th: &Theme, now: f64) {
        let Some(back) = &self.pdf_links.back else {
            return;
        };
        let left = BACK_SECONDS - (now - back.since);
        if left <= 0.0 {
            self.pdf_links.back = None;
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        let text = crate::i18n::trs(format!("← Zurück zu Seite {}", back.page + 1));
        let galley = ui.painter().layout_no_wrap(
            text,
            crate::theme::font(13.0, crate::theme::W::Semi),
            th.onacc,
        );
        let size = galley.size() + vec2(28.0, 16.0);
        // Tablet: a 48 dp target.
        let height = if cfg!(target_os = "android") {
            size.y.max(48.0)
        } else {
            size.y
        };
        let chip = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - 40.0 - height / 2.0),
            vec2(size.x, height),
        );
        let response = ui.interact(chip, ui.scope_id().with("link_back"), egui::Sense::click());
        ui.painter()
            .rect_filled(chip, egui::CornerRadius::same(18), th.acc);
        ui.painter()
            .galley(chip.center() - galley.size() / 2.0, galley, th.onacc);
        if response.clicked() {
            self.go_back();
        }
    }

    /// Menu of a web link: open, copy, comment. Closes on Esc or a press outside.
    fn link_menu(&mut self, ctx: &egui::Context, canvas: Rect, th: &Theme) {
        let Some(menu) = self.link_prompt.clone() else {
            return;
        };
        // Tablet: 48 dp rows.
        let row = if cfg!(target_os = "android") {
            48.0
        } else {
            30.0
        };
        let width = 260.0;
        // Below the link, inside the canvas; above it if there is no room below.
        let mut at = menu.at + vec2(-width / 2.0, 12.0);
        at.x = at.x.clamp(
            canvas.left() + 8.0,
            (canvas.right() - width - 8.0).max(canvas.left()),
        );
        if at.y + 3.0 * row + 60.0 > canvas.bottom() {
            at.y = menu.at.y - 3.0 * row - 72.0;
        }
        let mut choice = None;
        let area = egui::Area::new(egui::Id::unique(("link_menu", &self.file.meta.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    ui.label(RichText::new(shorten(&menu.url, 44)).color(th.acc));
                    ui.add_space(4.0);
                    for (label, action) in [
                        ("Öffnen", LinkChoice::Open),
                        ("Kopieren", LinkChoice::Copy),
                        ("Kommentieren", LinkChoice::Comment),
                    ] {
                        if ui
                            .add_sized(vec2(width, row), egui::Button::new(crate::i18n::t(label)))
                            .clicked()
                        {
                            choice = Some(action);
                        }
                    }
                });
            });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        let mut close = outside || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        match choice {
            Some(LinkChoice::Open) => {
                if let Err(error) = crate::host::open_url(ctx, &menu.url) {
                    self.pending_toast = Some(error);
                }
                close = true;
            }
            Some(LinkChoice::Copy) => {
                ctx.copy_text(menu.url.clone());
                self.pending_toast = Some(crate::i18n::t("Link kopiert").to_string());
                close = true;
            }
            Some(LinkChoice::Comment) => {
                self.link_prompt = None;
                self.add_comment_at([menu.point.0, menu.point.1]);
                self.set_open_comment_text(&menu.url);
                return;
            }
            None => {}
        }
        if close {
            self.link_prompt = None;
        }
    }
}

#[derive(Clone, Copy)]
enum LinkChoice {
    Open,
    Copy,
    Comment,
}

/// Long addresses shortened in the middle, so the menu stays narrow.
fn shorten(url: &str, max: usize) -> String {
    let chars: Vec<char> = url.chars().collect();
    if chars.len() <= max {
        return url.to_owned();
    }
    let half = max / 2;
    let start: String = chars[..half].iter().collect();
    let end: String = chars[chars.len() - (max - half - 1)..].iter().collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{editor_with, frame_with, pen};
    use super::*;
    use crate::pen::Phase;
    use serde_json::json;

    fn page_with_link() -> Editor {
        editor_with(
            json!([
                { "t": "x", "id": "plain", "text": "Ohne Link", "x": 40, "y": 40, "size": 20, "c": -16777216 },
                { "t": "x", "id": "l", "text": "Seite und Link", "x": 40, "y": 200, "size": 20, "c": -16777216,
                  "rt": [{ "s": "Seite und " }, { "s": "Link", "href": "kritzel.ch" }] },
                { "t": "x", "id": "bad", "text": "Gefahr", "x": 40, "y": 300, "size": 20, "c": -16777216,
                  "rt": [{ "s": "Gefahr", "href": "file:///etc/passwd" }] }
            ]),
            Tool::Hand,
        )
    }

    /// Short tap with the hand (page point), then one frame for evaluation.
    fn tap(ed: &mut Editor, ctx: &egui::Context, x: f32, y: f32) {
        let at = ed.view(ed.canvas_rect.unwrap()).to_screen(x, y);
        frame_with(ed, ctx, vec![], vec![pen(Phase::Down, at)]);
        frame_with(ed, ctx, vec![], vec![pen(Phase::Up, at)]);
        frame_with(ed, ctx, vec![], vec![]);
    }

    #[test]
    fn hand_tippt_link_an_rueckfrage_dann_oeffnen() {
        let mut ed = page_with_link();
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // Tap on "Link" (after "Seite und ", 10 characters).
        let painter =
            egui::Painter::new(ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
        let link_x = 40.0 + EguiWidth::of(&painter, "Seite und ", 20.0) + 5.0;
        tap(&mut ed, &ctx, link_x, 210.0);
        assert_eq!(
            ed.link_prompt.as_ref().map(|m| m.url.as_str()),
            Some("https://kritzel.ch"),
            "Rückfrage mit geprüfter Adresse"
        );
        // Cancelling via Esc/click outside is egui's business; here: a tap without a link changes nothing.
        ed.link_prompt = None;
        tap(&mut ed, &ctx, 50.0, 50.0);
        assert_eq!(ed.link_prompt, None, "Feld ohne Link");
    }

    #[test]
    fn unsichere_adresse_wird_nicht_angeboten_ziehen_ist_kein_antippen() {
        let mut ed = page_with_link();
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        tap(&mut ed, &ctx, 50.0, 310.0);
        assert_eq!(ed.link_prompt, None, "file:-Link wird nicht geöffnet");
        // Panning with the hand over a link: not a tap.
        let v = ed.view(ed.canvas_rect.unwrap());
        let painter =
            egui::Painter::new(ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
        let link_x = 40.0 + EguiWidth::of(&painter, "Seite und ", 20.0) + 5.0;
        let a = v.to_screen(link_x, 210.0);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, a)]);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Move, a + egui::vec2(40.0, 0.0))],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![pen(Phase::Up, a + egui::vec2(40.0, 0.0))],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.link_prompt, None);
    }

    /// Width of a text in page points with the app fonts (as the layout measures).
    struct EguiWidth;
    impl EguiWidth {
        fn of(painter: &egui::Painter, s: &str, size: f64) -> f32 {
            use kritzel_core::text::{FontKey, Measure, RunFont};
            let f = RunFont {
                key: FontKey::Sans,
                size,
                bold: false,
                italic: false,
            };
            text_render::EguiMeasure(painter).width(&f, s) as f32
        }
    }
}

#[cfg(test)]
mod pdf_tests {
    use super::super::test_util::{frame_with, pen, touch};
    use super::*;
    use crate::pen::Phase;

    /// Notebook from the sample script (contents page with links), pen tool, only the pen draws.
    fn script() -> (Editor, egui::Context) {
        let file = kritzel_core::assets::pdf_notebook(
            "skript".into(),
            "Skript".into(),
            1,
            kritzel_core::pdf_nav::sample_toc_pdf(),
        )
        .unwrap();
        let mut ed = Editor::new(file, None);
        ed.stylus_only = true;
        ed.select_tool(Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        // The links of the contents page are read in the background as soon as it is shown.
        ed.wait_pdf_links();
        (ed, ctx)
    }

    fn screen(ed: &Editor, x: f32, y: f32) -> egui::Pos2 {
        ed.view(ed.canvas_rect.unwrap()).to_screen(x, y)
    }

    fn finger_tap(ed: &mut Editor, ctx: &egui::Context, at: egui::Pos2) {
        frame_with(ed, ctx, vec![], vec![touch(Phase::Down, at, 0.0)]);
        frame_with(ed, ctx, vec![], vec![touch(Phase::Up, at, 60.0)]);
        frame_with(ed, ctx, vec![], vec![]);
    }

    #[test]
    fn a_finger_tap_on_a_contents_line_jumps_there_and_the_chip_leads_back() {
        let (mut ed, ctx) = script();
        assert_eq!(ed.page, 0);
        // Line "1 Signale": PDF rectangle y 715..735 of 842, i.e. 107..127 from the top.
        let at = screen(&ed, 200.0, 117.0);
        finger_tap(&mut ed, &ctx, at);
        assert_eq!(ed.page, 1, "jumped to the page of the section");
        assert!(ed.pdf_links.back.is_some(), "chip back");
        assert_eq!(ed.link_prompt, None, "no menu for jumps inside the PDF");
        ed.go_back();
        assert_eq!(ed.page, 0);
        assert!(ed.pdf_links.back.is_none());
        // The named target ("3 Faltung") leads to the third page.
        let at = screen(&ed, 200.0, 167.0);
        finger_tap(&mut ed, &ctx, at);
        assert_eq!(ed.page, 2);
    }

    #[test]
    fn the_pen_writes_over_links_and_dragging_a_finger_pans() {
        let (mut ed, ctx) = script();
        let before = ed.elements().len();
        let a = screen(&ed, 120.0, 117.0);
        let b = screen(&ed, 260.0, 120.0);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Down, a)]);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Move, b)]);
        frame_with(&mut ed, &ctx, vec![], vec![pen(Phase::Up, b)]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.page, 0, "the pen does not follow links");
        assert_eq!(ed.elements().len(), before + 1, "it writes");
        // A finger drag starting on a link pans and does not jump.
        frame_with(&mut ed, &ctx, vec![], vec![touch(Phase::Down, a, 0.0)]);
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![touch(Phase::Move, a + egui::vec2(0.0, 80.0), 40.0)],
        );
        frame_with(
            &mut ed,
            &ctx,
            vec![],
            vec![touch(Phase::Up, a + egui::vec2(0.0, 80.0), 80.0)],
        );
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.page, 0);
        assert!(ed.pdf_links.back.is_none());
    }

    #[test]
    fn a_web_link_in_the_pdf_opens_the_menu_with_its_checked_address() {
        let (mut ed, ctx) = script();
        // "https://example.org/skript": PDF y 615..632, i.e. 210..227 from the top.
        let at = screen(&ed, 240.0, 218.0);
        finger_tap(&mut ed, &ctx, at);
        let menu = ed.link_prompt.clone().expect("menu");
        assert_eq!(menu.url, "https://example.org/skript");
        assert_eq!(ed.page, 0);
        // "Kommentieren": a comment at the link with the address as its text.
        ed.link_prompt = None;
        ed.add_comment_at([menu.point.0, menu.point.1]);
        ed.set_open_comment_text(&menu.url);
        assert!(ed.comment.is_some());
    }

    #[test]
    fn on_an_endless_canvas_a_contents_line_scrolls_to_the_section() {
        // The script's pages as images on one endless canvas, one below the other with 40 pt gaps.
        let mut file = kritzel_core::KritzelFile::new(kritzel_core::model::DocMeta {
            id: "tafel".into(),
            title: "Tafel".into(),
            folder: String::new(),
            created: 1,
            modified: 1,
            sources: vec![],
            pages: vec![kritzel_core::endless::new_page("p1".into())],
            extra: Default::default(),
        });
        file.pages.insert("p1".into(), Default::default());
        kritzel_core::assets::place_pdf_pages(
            &mut file,
            "p1",
            "skript",
            kritzel_core::pdf_nav::sample_toc_pdf(),
            (0.0, 0.0),
            40.0,
        )
        .unwrap();
        let mut ed = Editor::new(file, None);
        ed.stylus_only = true;
        ed.select_tool(Tool::Pen("BALLPOINT"));
        let ctx = egui::Context::default();
        frame_with(&mut ed, &ctx, vec![], vec![]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        ed.wait_pdf_links();
        let at = screen(&ed, 200.0, 117.0);
        finger_tap(&mut ed, &ctx, at);
        // "1 Signale" on the second image: its top 882 plus 47 of 842.
        let target = (842.0 + 40.0 + 47.0) * ed.zoom;
        assert!(
            (ed.offset.y - (24.0 - target)).abs() < 0.5,
            "{}",
            ed.offset.y
        );
        assert!(ed.pdf_links.back.is_some());
    }

    /// Example notebook `claude/beispiele/pdf-links/`: the sample script as a notebook and as a PDF to import.
    /// `cargo test -p kritzel-desktop --lib example_notebook_pdf_links -- --ignored`
    #[test]
    #[ignore]
    fn example_notebook_pdf_links() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/pdf-links");
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = kritzel_core::pdf_nav::sample_toc_pdf();
        std::fs::write(dir.join("Beispiel Skript mit Inhalt.pdf"), &pdf).unwrap();
        let file = kritzel_core::assets::pdf_notebook(
            "beispiel-pdf-links".into(),
            "Beispiel PDF-Links".into(),
            1_763_900_000_000,
            pdf,
        )
        .unwrap();
        crate::host::save_notebook(&file, &dir.join("Beispiel PDF-Links.kritzel")).unwrap();
    }

    fn mouse(phase: Phase, pos: egui::Pos2) -> crate::pen::Sample {
        crate::pen::Sample {
            src: crate::pen::Source::Maus,
            ..pen(phase, pos)
        }
    }

    #[test]
    fn a_mouse_click_on_the_letters_of_a_link_follows_it_and_dragging_selects_text() {
        let (mut ed, ctx) = script();
        ed.mouse_selects_pdf_text = true;
        // On the letters of "1 Signale" (baseline 842 - 720 = 122): there the mouse starts a PDF text selection.
        let at = screen(&ed, 100.0, 119.0);
        assert!(
            ed.begin_pdf_text_mouse(100.0, 119.0),
            "the letters are PDF text"
        );
        ed.finish_pdf_text(100.0, 119.0);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, at)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Up, at)]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.page, 1, "a click on the letters follows the link");
        ed.go_back();
        // Dragging over the letters still selects text and does not jump.
        let to = screen(&ed, 190.0, 119.0);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Down, at)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Move, to)]);
        frame_with(&mut ed, &ctx, vec![], vec![mouse(Phase::Up, to)]);
        frame_with(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(ed.page, 0, "dragging selects instead of jumping");
    }

    #[test]
    fn long_addresses_are_shortened_in_the_middle() {
        assert_eq!(shorten("https://a.ch", 44), "https://a.ch");
        let long = format!("https://example.org/{}", "x".repeat(80));
        let short = shorten(&long, 20);
        assert_eq!(short.chars().count(), 20);
        assert!(short.starts_with("https://ex") && short.contains('…'));
    }
}
