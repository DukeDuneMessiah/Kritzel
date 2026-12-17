//! File actions, native PDF backgrounds and page overview.
use super::{EdAction, Editor, Tool};
use crate::{host, render, theme::Theme};
use eframe::egui::{self, Color32, Rect, Ui, vec2};
use kritzel_core::{assets, geom::Bounds, model::PageRef, pdf};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, mpsc},
};
/// What the running file selection inserts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PickKind {
    Image,
    Pdf,
    Table,
    MediaClip,
    Markdown,
}

pub(super) struct Media {
    pub menu: bool,
    /// Open section in the ⋮ menu (only ever one, like Android).
    pub menu_section: usize,
    pub overview: bool,
    /// Open "Seitenhintergrund" (page background) dialog: choice (template, spacing, paper color) and scope
    /// (0 this page, 1 from this one on, 2 all).
    pub bg_dialog: Option<(crate::paper_picker::Choice, u8)>,
    /// Open "Seite einfügen" (insert page) dialog: choice and format (0 = like the current page, otherwise
    /// `paper_picker::FORMATS[i - 1]`).
    pub insert_dialog: Option<(crate::paper_picker::Choice, usize)>,
    /// Slot (page index, navigation depth) chosen in a page menu for the insert dialog or a saved template
    /// (`editor_page_list`); `None`: right after the current page.
    pub insert_place: Option<(usize, usize)>,
    /// Page overview (Android): selection mode and selected pages (from 0).
    /// "+" menu of the page bar (anchor) and dialogs for custom page templates.
    pub add_menu: Option<Rect>,
    pub tpl_save: Option<String>,
    pub tpl_delete: bool,
    pub bookmarks: Option<super::bookmarks::BookmarkDialog>,
    pub page_select: bool,
    pub page_sel: std::collections::BTreeSet<usize>,
    /// Page sidebar (`editor_page_panel`): last clicked page (Shift+click selects from there), pages waiting for
    /// the delete confirmation, the table of contents once read, tab "Inhalt" open, pages for the background dialog's
    /// scope "Ausgewählte Seiten".
    pub sel_anchor: Option<usize>,
    pub delete_pages: Option<Vec<String>>,
    pub toc: Option<Vec<(String, usize, u8)>>,
    pub contents_tab: bool,
    pub bg_pages: Vec<usize>,
    sources: HashMap<String, Arc<Vec<u8>>>,
    pending: HashSet<String>,
    tx: mpsc::Sender<(String, Result<pdf::Raster, String>)>,
    rx: mpsc::Receiver<(String, Result<pdf::Raster, String>)>,
    picker: Option<host::FilePicker>,
    picker_kind: PickKind,
    matches: Option<PdfMatches>,
    /// PDF for an endless canvas, rendered in the background.
    pdf_job: Option<PdfJob>,
    /// Sharp clip of the PDF pages when zooming in (per page), requested next clip and job.
    details: HashMap<String, PdfDetail>,
    detail_want: Option<(String, DetailSpec, web_time::Instant)>,
    detail_job: Option<mpsc::Receiver<DetailResult>>,
    /// Finished clip waiting for idle: uploading the large texture redraws the whole window and
    /// does not belong between two strokes (rule 1, `docs/stift-latenz/PERFORMANCE_RULES.md`).
    detail_ready: Option<DetailResult>,
    /// Embedded audio/video clip queued to be opened by the OS player on the next UI pass.
    pub pending_media_play: Option<kritzel_core::media_clip::MediaInfo>,
    /// Since when neither the pen (near or writing) nor finger or mouse has been active; `None` = currently active.
    quiet_since: Option<web_time::Instant>,
}

/// How long it must be quiet after the last input (pen away) before a sharp PDF clip is rendered or
/// put in place.
const DETAIL_QUIET: std::time::Duration = std::time::Duration::from_millis(400);

/// Finished clip: page key, requested position and image.
type DetailResult = (String, DetailSpec, Result<pdf::Raster, String>);

/// Clip of a PDF page: position (fractions 0…1 of the page) and pixel size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DetailSpec {
    region: [f64; 4],
    px: (u16, u16),
}

pub(super) struct PdfDetail {
    spec: DetailSpec,
    texture: egui::TextureHandle,
    used: u64,
}

/// White becomes transparent (user request, 2026-11-16: highlighter lies behind the PDF text). Placed over white,
/// the image looks exactly as before; over a marker the text stays dark and the marker only shows
/// through where the PDF is light (like multiply). Runs in the background job, never in the frame.
pub(super) fn white_to_alpha(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let min = px[0].min(px[1]).min(px[2]);
        let alpha = 255 - min;
        if alpha == 0 {
            *px = [0, 0, 0, 0];
            continue;
        }
        // Not premultiplied: color × alpha + white × (1 − alpha) = original color.
        for c in &mut px[..3] {
            *c = ((u32::from(*c - min) * 255 + u32::from(alpha) / 2) / u32::from(alpha)) as u8;
        }
        px[3] = alpha;
    }
}

/// Long side of the whole PDF page rendered once, in pixels (see `pdf_background`).
const PDF_BASE_EDGE: f32 = 1800.0;
pub(super) struct PdfJob {
    rx: mpsc::Receiver<Result<Vec<assets::PageImage>, String>>,
    page: String,
    source: String,
    at: (f64, f64),
    bytes: Arc<Vec<u8>>,
}
type PdfMatchResult = (Vec<Bounds>, Vec<(String, Bounds)>);

struct PdfMatches {
    page: String,
    query: String,
    /// Highlight rectangles on the page's background PDF (fractions 0..1 of the page).
    background: Vec<Bounds>,
    /// Highlight rectangles on inserted PDF page images or PDF clips (in page coordinates), tagged with element ID.
    elements: Vec<(String, Bounds)>,
    /// Currently selected inserted PDF image/clip element ID and occurrence index within it.
    active_element: Option<String>,
    active_nth: usize,
    pending: Option<mpsc::Receiver<PdfMatchResult>>,
}
impl Default for Media {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            menu: false,
            menu_section: 0,
            overview: false,
            bg_dialog: None,
            insert_dialog: None,
            insert_place: None,
            add_menu: None,
            tpl_save: None,
            tpl_delete: false,
            bookmarks: None,
            page_select: false,
            page_sel: Default::default(),
            sel_anchor: None,
            delete_pages: None,
            toc: None,
            contents_tab: false,
            bg_pages: Vec::new(),
            sources: HashMap::new(),
            pending: HashSet::new(),
            tx,
            rx,
            picker: None,
            picker_kind: PickKind::Image,
            matches: None,
            pdf_job: None,
            details: HashMap::new(),
            detail_want: None,
            detail_job: None,
            detail_ready: None,
            pending_media_play: None,
            quiet_since: None,
        }
    }
}
impl Media {
    /// Drops the sharp PDF clips (they are made again for the page in view).
    pub(super) fn forget_details(&mut self) {
        self.details.clear();
    }

    pub fn has_dialog(&self) -> bool {
        self.overview
    }
}

impl Editor {
    pub(super) fn clear_pdf_matches(&mut self) -> bool {
        self.media.matches.take().is_some()
    }

    pub(super) fn show_pdf_matches(
        &mut self,
        ctx: &egui::Context,
        query: String,
        active_element: Option<String>,
        active_nth: usize,
    ) {
        let page = self.page_ref().clone();
        if let Some(existing) = &mut self.media.matches
            && existing.page == page.id
            && existing.query == query
        {
            existing.active_element = active_element;
            existing.active_nth = active_nth;
            return;
        }
        self.clear_pdf_matches();
        let bg = self
            .pdf_source(&page)
            .map(|(_, index, bytes)| (bytes, index));
        // Inserted PDF pages (`src`/`idx`) and PDF clips (`clipText`) on the current page.
        let mut pdf_elements: Vec<(String, Arc<Vec<u8>>, usize, Bounds)> = Vec::new();
        let mut clip_elements: Vec<(String, kritzel_core::pdf_select::PageText, Bounds)> =
            Vec::new();
        let elements: Vec<kritzel_core::model::Element> = self.elements().to_vec();
        for element in &elements {
            let kritzel_core::model::Element::Image(image) = element else {
                continue;
            };
            let rect = Bounds {
                l: image.x,
                t: image.y,
                r: image.x + image.w,
                b: image.y + image.h,
            };
            if let Some((source, index)) = assets::pdf_image_source(element) {
                if let Some(bytes) = self.source_bytes(&source) {
                    pdf_elements.push((image.id.clone(), bytes, index, rect));
                }
            } else if let Some(layout) = kritzel_core::clip_text::decode(image) {
                clip_elements.push((image.id.clone(), layout, rect));
            }
        }
        if bg.is_none() && pdf_elements.is_empty() && clip_elements.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let job_query = query.clone();
        host::spawn_job(move || {
            let background = bg
                .and_then(|(bytes, index)| {
                    std::panic::catch_unwind(|| pdf::page_matches(bytes, index, &job_query))
                        .ok()
                        .and_then(Result::ok)
                })
                .unwrap_or_default();
            let mut elem_bounds = Vec::new();
            for (id, bytes, index, place) in pdf_elements {
                let found =
                    std::panic::catch_unwind(|| pdf::page_matches(bytes, index, &job_query))
                        .ok()
                        .and_then(Result::ok)
                        .unwrap_or_default();
                let (w, h) = (place.r - place.l, place.b - place.t);
                for b in found {
                    elem_bounds.push((
                        id.clone(),
                        Bounds {
                            l: place.l + b.l * w,
                            t: place.t + b.t * h,
                            r: place.l + b.r * w,
                            b: place.t + b.b * h,
                        },
                    ));
                }
            }
            for (id, layout, place) in clip_elements {
                let (w, h) = (place.r - place.l, place.b - place.t);
                for b in layout.match_bounds(&job_query) {
                    elem_bounds.push((
                        id.clone(),
                        Bounds {
                            l: place.l + b.l * w,
                            t: place.t + b.t * h,
                            r: place.l + b.r * w,
                            b: place.t + b.b * h,
                        },
                    ));
                }
            }
            let _ = tx.send((background, elem_bounds));
            ctx.request_repaint();
        });
        self.media.matches = Some(PdfMatches {
            page: page.id,
            query,
            background: vec![],
            elements: vec![],
            active_element,
            active_nth,
            pending: Some(rx),
        });
    }

    fn poll_pdf_matches(&mut self) {
        let Some(matches) = &mut self.media.matches else {
            return;
        };
        let Some(pending) = &matches.pending else {
            return;
        };
        match pending.try_recv() {
            Ok((background, elements)) => {
                matches.background = background;
                matches.elements = elements;
                matches.pending = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => matches.pending = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Center of the `nth` highlighted match inside an inserted PDF image or clip (page coordinates), if ready.
    pub(super) fn pdf_element_match_point(
        &mut self,
        page: &str,
        element: &str,
        nth: usize,
    ) -> Option<(f64, f64)> {
        self.poll_pdf_matches();
        let matches = self.media.matches.as_ref()?;
        if matches.page != page || matches.pending.is_some() {
            return None;
        }
        let mut iter = matches.elements.iter().filter(|(id, _)| id == element);
        let first = iter.next()?;
        let chosen = if nth == 0 {
            first
        } else {
            iter.nth(nth - 1).unwrap_or(first)
        };
        let (_, b) = chosen;
        Some(((b.l + b.r) / 2.0, (b.t + b.b) / 2.0))
    }

    pub(super) fn paint_pdf_matches(
        &mut self,
        painter: &egui::Painter,
        page: &PageRef,
        rect: Rect,
    ) {
        self.poll_pdf_matches();
        let Some(matches) = &self.media.matches else {
            return;
        };
        if matches.page != page.id || matches.background.is_empty() {
            return;
        }
        let to_screen =
            |x: f64, y: f64| rect.min + vec2(x as f32 * rect.width(), y as f32 * rect.height());
        for bounds in &matches.background {
            let area =
                Rect::from_min_max(to_screen(bounds.l, bounds.t), to_screen(bounds.r, bounds.b))
                    .intersect(rect);
            if area.is_positive() {
                painter.rect_filled(area, 1.0, Color32::from_rgba_unmultiplied(255, 197, 0, 96));
            }
        }
    }

    /// Highlight rectangles on inserted PDF page images and clips, drawn over the finished elements layer.
    pub(super) fn paint_pdf_element_matches(
        &mut self,
        painter: &egui::Painter,
        page: &str,
        view: super::View,
    ) {
        self.poll_pdf_matches();
        let Some(matches) = &self.media.matches else {
            return;
        };
        if matches.page != page || matches.elements.is_empty() {
            return;
        }
        let clip = painter.clip_rect();
        let mut seen_in_active = 0usize;
        for (id, bounds) in &matches.elements {
            let is_elem = matches.active_element.as_deref() == Some(id.as_str());
            let active = is_elem && seen_in_active == matches.active_nth;
            if is_elem {
                seen_in_active += 1;
            }
            let area = Rect::from_min_max(
                view.to_screen(bounds.l as f32, bounds.t as f32),
                view.to_screen(bounds.r as f32, bounds.b as f32),
            );
            if !area.intersects(clip) {
                continue;
            }
            let fill = Color32::from_rgba_unmultiplied(255, 197, 0, if active { 125 } else { 78 });
            painter.rect_filled(area, 2.0, fill);
            if active {
                painter.rect_stroke(
                    area,
                    2.0,
                    egui::Stroke::new(2.0, Color32::from_rgb(0xF5, 0x8A, 0x00)),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }

    /// A single selected image that comes from a PDF page (endless notebook), with source, page and position.
    pub(super) fn selected_pdf_image(&self) -> Option<(String, usize, Bounds)> {
        let mut found = None;
        for element in self.elements() {
            if element
                .id()
                .is_some_and(|id| self.sel.iter().any(|s| s == id))
                && let Some((source, index)) = assets::pdf_image_source(element)
                && let kritzel_core::model::Element::Image(image) = element
            {
                if found.is_some() {
                    return None;
                }
                found = Some((
                    source,
                    index,
                    Bounds {
                        l: image.x,
                        t: image.y,
                        r: image.x + image.w,
                        b: image.y + image.h,
                    },
                ));
            }
        }
        found
    }

    /// The PDF page (image with source) that "PDF-Ausschnitt" and "PDF-Text" use in the endless notebook: the
    /// selected one, otherwise the one that covers most of the window (user feedback 2026-11-19: the PDF clip
    /// did not work in the endless notebook, because it silently required a selected PDF page first).
    pub(super) fn target_pdf_image(&self) -> Option<(String, usize, Bounds)> {
        if let Some(found) = self.selected_pdf_image() {
            return Some(found);
        }
        if !self.is_endless_page() {
            return None;
        }
        let window = self.canvas_rect.map(|rect| {
            let view = self.view(rect);
            let (l, t) = view.to_page(rect.min);
            let (r, b) = view.to_page(rect.max);
            Bounds {
                l: l as f64,
                t: t as f64,
                r: r as f64,
                b: b as f64,
            }
        });
        let mut best: Option<(f64, (String, usize, Bounds))> = None;
        for element in self.elements() {
            let (Some((source, index)), kritzel_core::model::Element::Image(image)) =
                (assets::pdf_image_source(element), element)
            else {
                continue;
            };
            let b = Bounds {
                l: image.x,
                t: image.y,
                r: image.x + image.w,
                b: image.y + image.h,
            };
            // Visible area in the window; without a known window the largest page.
            let score = window.map_or((b.r - b.l) * (b.b - b.t), |w| {
                (b.r.min(w.r) - b.l.max(w.l)).max(0.0) * (b.b.min(w.b) - b.t.max(w.t)).max(0.0)
            });
            if score > 0.0 && best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, (source, index, b)));
            }
        }
        best.map(|(_, found)| found)
    }

    /// PDF text is possible: on a PDF page or with a PDF page in the endless notebook (cheap: no area search).
    pub(super) fn has_pdf_text_source(&self) -> bool {
        self.has_pdf_background()
            || (self.is_endless_page()
                && self
                    .elements()
                    .iter()
                    .any(|e| assets::pdf_image_source(e).is_some()))
    }

    /// Source PDF of a notebook: inside the archive (`sources/<id>.pdf`) or, as with the legacy Android app and the
    /// OneDrive sync, as a file next to the archive (`<heft>.src/<id>.pdf`).
    fn load_source_pdf(&self, source: &str) -> Option<Vec<u8>> {
        if let Some(bytes) = self.file.entry(&format!("sources/{source}.pdf")) {
            return Some(bytes.to_vec());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.path.as_ref()?;
            let side = path.with_extension("src").join(format!("{source}.pdf"));
            return std::fs::read(side).ok();
        }
        #[allow(unreachable_code)]
        None
    }

    pub(super) fn source_bytes(&mut self, source: &str) -> Option<Arc<Vec<u8>>> {
        if !self.media.sources.contains_key(source) {
            let bytes = self.load_source_pdf(source)?;
            self.media
                .sources
                .insert(source.to_owned(), Arc::new(bytes));
        }
        self.media.sources.get(source).cloned()
    }

    /// Is anything in the selection locked? Then the selection bar offers "Entsperren" (unlock).
    pub(super) fn sel_has_locked(&self) -> bool {
        self.elements()
            .iter()
            .any(|e| e.locked() && e.id().is_some_and(|id| self.sel.iter().any(|s| s == id)))
    }

    /// Lock the selection, or unlock it if it already contains locked items. Locked images can no longer
    /// be moved by accident; the mouse selection rectangle still captures them.
    pub(super) fn lock_sel(&mut self) {
        let unlock = self.sel_has_locked();
        let command = kritzel_core::selection::Command::LockObjects { locked: !unlock };
        match kritzel_core::selection::apply(self.elements(), &self.sel, &command) {
            Ok(elements) if elements != self.elements() => {
                self.snapshot();
                *self.elements_mut() = elements;
                self.selection_scene = None;
                self.invalidate_shapes();
                if unlock {
                    self.pending_toast =
                        Some("Entsperrt. Jetzt lässt es sich wieder verschieben.".into());
                } else {
                    self.sel.clear();
                    self.sel_bar = None;
                    self.pending_toast = Some(
                        "Gesperrt. Mit dem Auswahlrechteck oder langem Halten wieder entsperren."
                            .into(),
                    );
                }
            }
            Ok(_) => {}
            Err(error) => self.pending_toast = Some(error),
        }
    }

    pub(super) fn has_pdf_background(&self) -> bool {
        self.page_ref()
            .extra
            .get("src")
            .and_then(serde_json::Value::as_str)
            .is_some()
    }

    #[cfg(test)]
    pub(super) fn scale_sel(&mut self, factor: f64) {
        let Some(bounds) = self.sel_bounds() else {
            return;
        };
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let (cx, cy) = ((bounds.l + bounds.r) / 2.0, (bounds.t + bounds.b) / 2.0);
        let command = kritzel_core::selection::Command::Transform {
            transform: kritzel_core::selection::Transform {
                anchor_x: cx,
                anchor_y: cy,
                scale: factor,
                ..Default::default()
            },
        };
        let Ok(changed) = kritzel_core::selection::apply(self.elements(), &self.sel, &command)
        else {
            return;
        };
        if changed == self.elements() {
            return;
        }
        self.snapshot();
        *self.elements_mut() = changed;
        self.invalidate_shapes();
    }
    pub(super) fn toggle_ruler(&mut self) {
        self.ruler = if self.ruler.is_some() {
            None
        } else {
            Some(kritzel_core::ruler::Ruler {
                x: self.page_ref().w / 2.0,
                y: self.page_ref().h / 2.0,
                angle: 0.0,
                scale: self.page_scale(),
            })
        };
        self.ruler_edge = None;
        self.ruler_drag = None;
        self.ruler_center_pending = self.ruler.is_some();
    }

    pub(super) fn paint_ruler(
        &self,
        painter: &egui::Painter,
        zoom: f32,
        to_screen: &impl Fn(f32, f32) -> egui::Pos2,
    ) {
        let Some(r) = self.ruler else { return };
        let point = |u: f64, v: f64| {
            let (x, y) = r.point(u * r.scale, v * r.scale);
            to_screen(x as f32, y as f32)
        };
        // While turning the ruler: show the angle (15° steps with the magnet on).
        if matches!(self.ruler_drag, Some((true, _, _))) {
            let mut deg = (-r.angle).to_degrees().rem_euclid(180.0);
            if deg > 179.95 {
                deg = 0.0;
            }
            let label = format!("{deg:.1}°").replace('.', ",");
            let at = point(283.5, -32.0) + egui::vec2(10.0, -26.0);
            let galley =
                painter.layout_no_wrap(label, egui::FontId::proportional(13.0), Color32::WHITE);
            let rect = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(6.0, 3.0));
            painter.rect_filled(rect, 6.0, Color32::from_black_alpha(190));
            painter.galley(at, galley, Color32::WHITE);
        }
        let corners = vec![
            point(-283.5, -32.0),
            point(283.5, -32.0),
            point(283.5, 32.0),
            point(-283.5, 32.0),
        ];
        painter.add(egui::Shape::convex_polygon(
            corners,
            Color32::from_rgba_unmultiplied(140, 190, 240, 70),
            egui::Stroke::new(1.0, Color32::from_rgb(65, 100, 150)),
        ));
        for tick in 0..=100 {
            let u = -283.5 + tick as f64 * 5.67;
            let len = if tick % 10 == 0 {
                12.0
            } else if tick % 5 == 0 {
                9.0
            } else {
                5.0
            };
            painter.line_segment(
                [point(u, -32.0), point(u, -32.0 + len)],
                egui::Stroke::new(1.0, Color32::from_rgb(65, 100, 150)),
            );
            if tick % 10 == 0 {
                painter.text(
                    point(u, -12.0),
                    egui::Align2::CENTER_CENTER,
                    (tick / 10).to_string(),
                    egui::FontId::proportional((10.0 * zoom).clamp(8.0, 16.0)),
                    Color32::DARK_GRAY,
                );
            }
        }
        painter.text(
            point(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            crate::i18n::trs(format!(
                "{:.0}° · ziehen: verschieben",
                r.angle.to_degrees()
            )),
            egui::FontId::proportional(12.0),
            Color32::DARK_GRAY,
        );
        painter.circle_filled(point(270.0, 0.0), 8.0, Color32::from_rgb(65, 100, 150));
    }
    /// Screen clip from another program (`screen_clip.rs`): into the active notebook at the insertion mark,
    /// selected like any inserted image, as large as it was on screen (`scale` = pixels per screen point) and with
    /// "remove background" available right away (`kritzel_core::screen_clip::insert`).
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    pub fn insert_screen_clip(&mut self, png: Vec<u8>, scale: f32) -> Result<(), String> {
        // An open comment takes the clip on its sheet (user wish 2026-12-12).
        let ed = self.sheet_or_active();
        if ed.read_only {
            return Err(
                "Dieses Heft ist schreibgeschützt; der Ausschnitt ist nicht eingefügt.".into(),
            );
        }
        let size = image::ImageReader::new(std::io::Cursor::new(&png))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok())
            .ok_or("Ausschnitt unlesbar.")?;
        if !matches!(image::guess_format(&png), Ok(image::ImageFormat::Png)) {
            // Other tools may write JPEG or WebP: take them like a picked image.
            return ed.import_image_bytes(png);
        }
        ed.finish_text();
        let old = ed.elements().to_vec();
        ed.next_id += 1;
        let id = format!("scr{}-{}", super::now_ms(), ed.next_id);
        let page = ed.page_ref().id.clone();
        kritzel_core::screen_clip::insert(&mut ed.file, &page, &id, png, size, scale)?;
        ed.after_image_insert(old, id);
        Ok(())
    }

    pub(super) fn import_image_bytes(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let image = image::load_from_memory(&bytes)
            .map_err(|e| format!("Bild kann nicht gelesen werden: {e}"))?;
        let extension = match image::guess_format(&bytes).map_err(|e| e.to_string())? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::WebP => "webp",
            image::ImageFormat::Gif => "gif",
            _ => return Err("Bitte PNG, JPEG, WebP oder GIF wählen.".into()),
        };
        self.finish_text();
        let old = self.elements().to_vec();
        self.next_id += 1;
        let id = format!("img{}-{}", super::now_ms(), self.next_id);
        let page = self.page_ref().id.clone();
        assets::insert_image(
            &mut self.file,
            &page,
            &id,
            extension,
            bytes,
            (image.width(), image.height()),
        )?;
        self.after_image_insert(old, id);
        Ok(())
    }

    /// After inserting an image (also a table): undo, selection and position at the insertion caret.
    pub(super) fn after_image_insert(
        &mut self,
        old: Vec<kritzel_core::model::Element>,
        id: String,
    ) {
        self.selection_scene = None;
        self.undo
            .push(kritzel_core::history::ElementEdit::Replace(old).into());
        self.redo.clear();
        self.dirty = true;
        self.select_tool(Tool::Lasso);
        self.select_inserted(vec![id]);
        if self.is_endless_page() || self.caret_point().is_some() {
            // At the insertion caret; on endless canvases otherwise where the user is currently looking.
            let at = self.caret_point().unwrap_or((
                (-self.offset.x / self.zoom) as f64 + 40.0,
                (-self.offset.y / self.zoom) as f64 + 40.0,
            ));
            if let Some(kritzel_core::model::Element::Image(image)) = self.elements_mut().last_mut()
            {
                image.x = at.0;
                image.y = at.1;
            }
        } else if let Some(kritzel_core::model::Element::Image(image)) = self.elements().last() {
            self.offset = vec2(
                24.0 - image.x as f32 * self.zoom,
                24.0 - image.y as f32 * self.zoom,
            );
        }
        self.invalidate_shapes();
    }

    pub(super) fn pick_image(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.start_picker(ctx, PickKind::Image);
        Ok(())
    }

    pub(super) fn pick_media_clip(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.start_picker(ctx, PickKind::MediaClip);
        Ok(())
    }

    /// Embeds an audio or video file into the `.kritzel` archive and places a clickable player card on the page.
    pub(super) fn import_media_clip_bytes(
        &mut self,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        let ext = std::path::Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(kind) = kritzel_core::media_clip::kind_for_ext(&ext) else {
            return Err(
                "Bitte eine Audio- (MP3, WAV, OGG, M4A, FLAC) oder Videodatei (MP4, WebM, MKV, MOV) wählen."
                    .into(),
            );
        };
        if bytes.len() > kritzel_core::media_clip::MAX_MEDIA_BYTES {
            return Err("Die Datei ist größer als 50 MB.".into());
        }
        let svg = kritzel_core::media_clip::card_svg(&name, kind, bytes.len() as u64);
        let (preview_png, _, _) = super::table::rasterize(kritzel_core::linked_table::Rendered {
            svg,
            width: 480.0,
            height: 112.0,
        })?;
        self.finish_text();
        let old = self.elements().to_vec();
        self.next_id += 1;
        let id = format!("med{}-{}", super::now_ms(), self.next_id);
        let page = self.page_ref().id.clone();
        kritzel_core::media_clip::insert_media_clip(
            &mut self.file,
            &page,
            &id,
            &name,
            &ext,
            bytes,
            preview_png,
        )?;
        self.after_image_insert(old, id);
        Ok(())
    }

    /// Extracts an embedded audio/video clip to a temporary cache file off the UI thread and opens it in the OS player.
    pub(super) fn play_media_clip(
        &mut self,
        ctx: &egui::Context,
        info: &kritzel_core::media_clip::MediaInfo,
    ) -> Result<(), String> {
        let Some(bytes) = self.file.entry(&info.file).map(|b| b.to_vec()) else {
            return Err("Die eingebettete Mediendatei wurde im Heft nicht gefunden.".into());
        };
        let safe_name: String = info
            .file
            .rsplit('/')
            .next()
            .unwrap_or("clip.bin")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        let safe_name = if safe_name.is_empty() {
            "clip.bin".to_owned()
        } else {
            safe_name
        };
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            return crate::web::download(&bytes, &safe_name)
                .map_err(|_| "Die Mediendatei konnte nicht heruntergeladen werden.".into());
        }
        #[cfg(target_os = "android")]
        {
            let ext = std::path::Path::new(&safe_name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            let mime = kritzel_core::media_clip::mime_for_ext(ext);
            let title = crate::i18n::t("Abspielen").to_owned();
            host::spawn_job(move || {
                let _ = crate::dialoge::share_bytes(&bytes, &safe_name, mime, &title);
            });
            return Ok(());
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        {
            let dir = std::env::temp_dir().join("kritzel-media");
            let out = dir.join(&safe_name);
            let ctx = ctx.clone();
            host::spawn_job(move || {
                if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&out, bytes).is_ok() {
                    let _ = host::open_path(&ctx, &out);
                }
            });
            Ok(())
        }
    }

    /// Returns the embedded media metadata of the currently selected media card, if exactly one is selected.
    pub(super) fn selected_media_clip(
        &self,
    ) -> Option<(String, kritzel_core::media_clip::MediaInfo)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|el| match el {
            kritzel_core::model::Element::Image(img) if &img.id == id => {
                kritzel_core::media_clip::info(img).map(|info| (img.id.clone(), info))
            }
            _ => None,
        })
    }

    /// Returns `(id, info)` if `(x, y)` hits an embedded media card on the current page.
    pub(super) fn media_clip_at(
        &self,
        x: f64,
        y: f64,
    ) -> Option<(String, kritzel_core::media_clip::MediaInfo)> {
        self.elements().iter().rev().find_map(|el| match el {
            kritzel_core::model::Element::Image(img) => {
                let info = kritzel_core::media_clip::info(img)?;
                let b = kritzel_core::selection::bounds(el)?;
                b.contains(x, y).then_some((img.id.clone(), info))
            }
            _ => None,
        })
    }

    pub(super) fn import_pdf_bytes(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        if self.is_endless_page() {
            return self.place_pdf_on_canvas(bytes);
        }
        if !self.can_add_paper_pages() {
            return Err(
                "PDF-Seiten können nur zu einem Heft mit Papierseiten hinzugefügt werden.".into(),
            );
        }
        let shared = Arc::new(bytes);
        let sizes = pdf::page_sizes(shared.clone())?;
        self.finish_text();
        self.next_id += 1;
        let source = format!("pdf{}-{}", super::now_ms(), self.next_id);
        let ids: Vec<_> = (0..sizes.len()).map(|i| format!("{source}-p{i}")).collect();
        let first = self.file.meta.pages.len();
        assets::append_pdf(
            &mut self.file,
            &source,
            &ids,
            shared.as_ref().clone(),
            &sizes,
        )?;
        self.media.sources.insert(source, shared);
        self.dirty = true;
        self.go_aligned(first, super::scroll::Align::Top);
        Ok(sizes.len())
    }

    /// Endless notebook: PDF pages as images one below the other from the insertion caret or the top left corner of the
    /// view. Rendering happens in the background; inserting and selecting happens as soon as all pages are ready.
    fn place_pdf_on_canvas(&mut self, bytes: Vec<u8>) -> Result<usize, String> {
        if self.media.pdf_job.is_some() {
            return Err("Eine PDF wird noch vorbereitet.".into());
        }
        let shared = Arc::new(bytes);
        let count = pdf::page_sizes(shared.clone())?.len();
        self.finish_text();
        self.next_id += 1;
        let at = self.caret_point().unwrap_or((
            (-self.offset.x / self.zoom) as f64 + 40.0,
            (-self.offset.y / self.zoom) as f64 + 40.0,
        ));
        let (tx, rx) = mpsc::channel();
        let job = shared.clone();
        host::spawn_job(move || {
            let result = std::panic::catch_unwind(|| assets::render_pdf_images(job))
                .unwrap_or_else(|_| Err("PDF-Verarbeitung fehlgeschlagen.".into()));
            let _ = tx.send(result);
        });
        self.media.pdf_job = Some(PdfJob {
            rx,
            page: self.page_ref().id.clone(),
            source: format!("pdf{}-{}", super::now_ms(), self.next_id),
            at,
            bytes: shared,
        });
        self.pending_toast = Some(format!("{count} PDF-Seite(n) werden vorbereitet …"));
        // In the browser the job runs immediately; then insert right away.
        if let Some(Err(error)) = self.poll_pdf_job(false) {
            return Err(error);
        }
        Ok(count)
    }

    /// Insert finished rendered PDF pages. `block` waits for them (for tests).
    pub(super) fn poll_pdf_job(&mut self, block: bool) -> Option<Result<(), String>> {
        let job = self.media.pdf_job.as_ref()?;
        let images = if block {
            job.rx.recv().ok()?
        } else {
            match job.rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("PDF-Verarbeitung wurde beendet.".into())
                }
            }
        };
        let job = self.media.pdf_job.take()?;
        Some(images.and_then(|images| {
            if self.page_ref().id != job.page {
                return Err("Die Seite für die PDF ist nicht mehr geöffnet.".into());
            }
            let old = self.elements().to_vec();
            let ids = assets::place_pdf_images(
                &mut self.file,
                &job.page,
                &job.source,
                job.bytes.as_ref().clone(),
                images,
                job.at,
                24.0,
            )?;
            self.media.sources.insert(job.source, job.bytes);
            self.selection_scene = None;
            self.undo
                .push(kritzel_core::history::ElementEdit::Replace(old).into());
            self.redo.clear();
            self.dirty = true;
            let count = ids.len();
            self.select_tool(Tool::Lasso);
            self.select_inserted(ids);
            self.invalidate_shapes();
            self.pending_toast = Some(format!(
                "{count} PDF-Seite(n) eingefügt. Zurechtschieben und in der Auswahlleiste sperren."
            ));
            Ok(())
        }))
    }

    pub(super) fn pick_pdf(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.start_picker(ctx, PickKind::Pdf);
        Ok(())
    }

    pub(super) fn start_picker(&mut self, ctx: &egui::Context, kind: PickKind) {
        if self.media.picker.is_some() {
            return;
        }
        let (title, filter): (_, (_, &[_])) = match kind {
            PickKind::Pdf => ("PDF-Seiten einfügen", ("PDF", &["pdf"])),
            PickKind::Image => (
                "Bild einfügen",
                ("Bilder & GIF", &["png", "jpg", "jpeg", "webp", "gif"]),
            ),
            PickKind::MediaClip => (
                "Audio / Video einfügen",
                ("Audio & Video", kritzel_core::media_clip::ALL_MEDIA_EXTS),
            ),
            PickKind::Table => (
                "Tabelle verknüpfen",
                ("Excel und CSV", &["xlsx", "xlsm", "csv", "tsv", "txt"]),
            ),
            PickKind::Markdown => ("Markdown-Datei einfügen", crate::markdown::FILTER),
        };
        self.wait_for_file(host::pick_file(ctx, title, filter, None), kind);
    }

    /// Takes over the file from `picker` as soon as it is there, unless another one is awaited.
    pub(super) fn wait_for_file(&mut self, picker: host::FilePicker, kind: PickKind) {
        if self.media.picker.is_none() {
            self.media.picker = Some(picker);
            self.media.picker_kind = kind;
        }
    }

    /// Tiles of the page overview: page template, PDF, strokes, number below; optionally "Neue Seite" (new page) at the
    /// end.
    fn overview_tiles(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        tile_w: f32,
        new_tile: bool,
        chosen: &mut Option<usize>,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 16.0);
            let mut tile_h = tile_w * 1.35;
            for i in 0..self.file.meta.pages.len() {
                let page = self.file.meta.pages[i].clone();
                // A slot of fixed size per tile: otherwise the wrapping layout sees the whole width and never wraps.
                let slot = vec2(tile_w, tile_w * 1.45 + 30.0);
                ui.allocate_ui(slot, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(tile_w);
                        let size = vec2(
                            tile_w,
                            (tile_w * page.h as f32 / page.w.max(1.0) as f32)
                                .clamp(tile_w * 0.5, tile_w * 1.45),
                        );
                        tile_h = size.y;
                        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                        let p = ui.painter().with_clip_rect(rect);
                        p.rect_filled(rect, 4.0, Color32::WHITE);
                        let z = tile_w / page.w.max(1.0) as f32;
                        let origin = rect.min;
                        let to_s = move |x: f32, y: f32| origin + vec2(x * z, y * z);
                        let to_p =
                            move |q: egui::Pos2| ((q.x - origin.x) / z, (q.y - origin.y) / z);
                        render::background(
                            &p,
                            &render::Background::of(&page),
                            rect,
                            z,
                            false,
                            &to_s,
                            &to_p,
                        );
                        self.pdf_background(ui.ctx(), &p, &page, rect, false);
                        if let Some(elements) =
                            self.file.pages.get(&page.id).map(|p| p.elements.clone())
                        {
                            render::load_images(
                                ui.ctx(),
                                &self.file,
                                &elements,
                                &mut self.textures,
                            );
                            for el in &elements {
                                p.add(render::element_thumb(el, z, &to_s, &p, &self.textures));
                            }
                        }
                        p.rect_stroke(
                            rect,
                            4.0,
                            egui::Stroke::new(
                                if i == self.page { 3.0 } else { 1.0 },
                                if i == self.page { th.acc } else { th.line },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let mods = ui.input(|input| input.modifiers);
                        if response.secondary_clicked() {
                            // Right-click: the page menu for the selection (or this page).
                            self.menu_on_page(i);
                            self.strip_menu = Some((i, rect));
                        }
                        if self.media.page_select || self.media.page_sel.len() > 1 {
                            // Selection mode: tapping toggles; circle at the top right, blue frame.
                            let picked = self.media.page_sel.contains(&i);
                            if response.clicked() {
                                if mods.shift || mods.command {
                                    self.strip_click(i, mods);
                                } else if self.media.page_select {
                                    if picked {
                                        self.media.page_sel.remove(&i);
                                    } else {
                                        self.media.page_sel.insert(i);
                                    }
                                } else if self.strip_click(i, mods) {
                                    *chosen = Some(i);
                                }
                            }
                            let c = rect.right_top() + vec2(-18.0, 18.0);
                            let (fill, line) = if picked {
                                (th.acc, th.acc)
                            } else {
                                (th.surface.gamma_multiply(0.85), th.line2)
                            };
                            ui.painter()
                                .circle(c, 12.0, fill, egui::Stroke::new(1.0, line));
                            if picked {
                                // Check mark as lines (the font has no ✓).
                                ui.painter().add(egui::Shape::line(
                                    vec![
                                        c + vec2(-5.0, 0.5),
                                        c + vec2(-1.5, 4.0),
                                        c + vec2(5.5, -4.0),
                                    ],
                                    egui::Stroke::new(2.2, th.onacc),
                                ));
                                ui.painter().rect_stroke(
                                    rect,
                                    8.0,
                                    egui::Stroke::new(2.0, th.acc),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        } else if response.long_touched() {
                            self.media.page_select = true;
                            self.media.page_sel.insert(i);
                        } else if response.clicked() && self.strip_click(i, mods) {
                            *chosen = Some(i);
                        }
                        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                            // Comment pages show the number of their page (`editor_comment_page`).
                            let n = self.attach_info_number(i);
                            ui.label(match self.attach_info().parents.get(i).copied().flatten() {
                                Some(_) => crate::i18n::trs(format!("Kommentar zu {n}")),
                                None => n.to_string(),
                            });
                        });
                    })
                });
            }
            if new_tile {
                ui.vertical(|ui| {
                    ui.set_width(tile_w);
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(tile_w, tile_h), egui::Sense::click());
                    ui.painter().rect_stroke(
                        rect,
                        12.0,
                        egui::Stroke::new(1.5, th.line),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        rect.center() + vec2(0.0, -14.0),
                        egui::Align2::CENTER_CENTER,
                        "+",
                        egui::FontId::proportional(34.0),
                        th.acc,
                    );
                    ui.painter().text(
                        rect.center() + vec2(0.0, 22.0),
                        egui::Align2::CENTER_CENTER,
                        crate::i18n::t("Neue Seite"),
                        egui::FontId::proportional(17.0),
                        th.acc,
                    );
                    if response.clicked() {
                        // The tile is after the last page: append there.
                        self.insert_page_at(self.file.meta.pages.len());
                    }
                });
            }
        });
    }

    pub(super) fn pdf_source(&mut self, page: &PageRef) -> Option<(String, usize, Arc<Vec<u8>>)> {
        let source = page.extra.get("src")?.as_str()?.to_owned();
        let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        if !self.media.sources.contains_key(&source) {
            let bytes = self.load_source_pdf(&source)?;
            self.media.sources.insert(source.clone(), Arc::new(bytes));
        }
        Some((source.clone(), index, self.media.sources[&source].clone()))
    }

    /// `canvas`: the editor's canvas. There the white is already underneath (`paint_page`), the highlighters in
    /// between, and the part under a sharp clip (`pdf_detail`) is skipped. Everywhere else
    /// (previews, export, dialogs) the white comes along here, so the image looks as before.
    pub(super) fn pdf_background(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        page: &PageRef,
        rect: Rect,
        canvas: bool,
    ) {
        while let Ok((key, result)) = self.media.rx.try_recv() {
            self.media.pending.remove(&key);
            let night = self.night;
            let texture = result.ok().map(|mut r| {
                if night {
                    kritzel_core::paper::night_rgba(&mut r.rgba);
                }
                ctx.load_texture(
                    &key,
                    egui::ColorImage::from_rgba_unmultiplied([r.width, r.height], &r.rgba),
                    egui::TextureOptions::LINEAR,
                )
            });
            self.textures.insert(key, texture);
            self.invalidate_shapes();
        }
        let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) else {
            return;
        };
        let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0);
        let key = format!("pdf:{source}:{index}");
        if let Some(texture) = self.textures.get(&key) {
            if let Some(texture) = texture {
                if !canvas {
                    painter.rect_filled(rect, egui::CornerRadius::ZERO, Color32::WHITE);
                }
                // Draw nothing under a sharp clip: both images are transparent, the blurry
                // text of the base image would otherwise show as a fringe around the sharp one.
                let hole = self
                    .media
                    .details
                    .get(&key)
                    .filter(|d| {
                        canvas
                            && ctx.cumulative_frame_nr().saturating_sub(d.used) < 120
                            && rect.width().max(rect.height()) * ctx.pixels_per_point()
                                > PDF_BASE_EDGE * 1.1
                            && rect.intersect(painter.clip_rect()).is_positive()
                    })
                    .map(|d| d.spec.region);
                let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
                    if x1 > x0 && y1 > y0 {
                        painter.image(
                            texture.id(),
                            Rect::from_min_max(
                                rect.min + vec2(x0, y0) * rect.size(),
                                rect.min + vec2(x1, y1) * rect.size(),
                            ),
                            Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1)),
                            Color32::WHITE,
                        );
                    }
                };
                match hole {
                    Some([l, t, r, b]) => {
                        let (l, t, r, b) = (l as f32, t as f32, r as f32, b as f32);
                        part(0.0, 0.0, 1.0, t);
                        part(0.0, b, 1.0, 1.0);
                        part(0.0, t, l, b);
                        part(r, t, 1.0, b);
                    }
                    None => part(0.0, 0.0, 1.0, 1.0),
                }
            } else {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    crate::i18n::t("PDF-Seite kann nicht angezeigt werden"),
                    egui::FontId::proportional(14.0),
                    Color32::DARK_GRAY,
                );
            }
            return;
        }
        if self.media.pending.len() < 2 && !self.media.pending.contains(&key) {
            if let Some((_, index, bytes)) = self.pdf_source(page) {
                self.media.pending.insert(key.clone());
                let tx = self.media.tx.clone();
                let ctx = ctx.clone();
                crate::host::spawn_job(move || {
                    crate::android_log(&format!("PDF-Render Start {key} ({} Bytes)", bytes.len()));
                    let raster = std::panic::catch_unwind(|| {
                        pdf::render_page(bytes, index, PDF_BASE_EDGE as u16)
                    })
                    .unwrap_or_else(|_| Err("PDF-Verarbeitung fehlgeschlagen.".into()))
                    .map(|mut raster| {
                        white_to_alpha(&mut raster.rgba);
                        raster
                    });
                    crate::android_log(&format!(
                        "PDF-Render Ende {key}: {}",
                        raster
                            .as_ref()
                            .map(|_| "ok".to_owned())
                            .unwrap_or_else(|e| e.clone())
                    ));
                    let _ = tx.send((key, raster));
                    ctx.request_repaint();
                });
            }
        }
    }

    /// Sharp PDF text when zooming in: the whole page exists only at 1800 pixels. If it is larger on
    /// screen, the visible part (slightly larger) is rendered at screen resolution as soon as the zoom
    /// rests briefly, and placed over the base image. Until then the base image stays; an older clip stays visible.
    pub(super) fn pdf_detail(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        page: &PageRef,
        rect: Rect,
    ) {
        let frame = ctx.cumulative_frame_nr();
        let now = web_time::Instant::now();
        // Idle: no pen nearby for `DETAIL_QUIET`, nothing pressed. Only then render and put in place.
        let quiet_left = match self.media.quiet_since {
            Some(since) => DETAIL_QUIET.saturating_sub(now.duration_since(since)),
            None => DETAIL_QUIET,
        };
        let quiet = quiet_left.is_zero();
        if let Some(rx) = &self.media.detail_job {
            match rx.try_recv() {
                Ok(done) => {
                    self.media.detail_job = None;
                    self.media.detail_ready = Some(done);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.media.detail_job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.media.detail_ready.is_some() && !quiet {
            // Waiting for idle: request one frame afterwards (no loop; if the user keeps writing, frames come anyway).
            ctx.request_repaint_after(quiet_left);
        } else if let Some((key, spec, result)) = self.media.detail_ready.take()
            && let Ok(mut r) = result
        {
            if self.night {
                kritzel_core::paper::night_rgba(&mut r.rgba);
            }
            let texture = ctx.load_texture(
                format!("{key}:detail"),
                egui::ColorImage::from_rgba_unmultiplied([r.width, r.height], &r.rgba),
                egui::TextureOptions::LINEAR,
            );
            self.media.details.insert(
                key,
                PdfDetail {
                    spec,
                    texture,
                    used: frame,
                },
            );
            // The strokes lie in their own transparent layer above the PDF: they stay as they are; the
            // new image appears with the next frame.
            ctx.request_repaint();
        }
        // Release clips of pages that have not been drawn for a while.
        self.media
            .details
            .retain(|_, d| frame.saturating_sub(d.used) < 120);
        let Some(source) = page.extra.get("src").and_then(|v| v.as_str()) else {
            return;
        };
        let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0);
        let key = format!("pdf:{source}:{index}");
        let ppp = ctx.pixels_per_point();
        if rect.width().max(rect.height()) * ppp <= PDF_BASE_EDGE * 1.1 {
            self.media.details.remove(&key);
            return;
        }
        let visible = rect.intersect(painter.clip_rect());
        if !visible.is_positive() {
            return;
        }
        // Draw the existing clip at its position.
        let to_screen = |region: [f64; 4]| {
            Rect::from_min_max(
                rect.min + vec2(region[0] as f32, region[1] as f32) * rect.size(),
                rect.min + vec2(region[2] as f32, region[3] as f32) * rect.size(),
            )
        };
        if let Some(detail) = self.media.details.get_mut(&key) {
            detail.used = frame;
            painter.image(
                detail.texture.id(),
                to_screen(detail.spec.region),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        // Requested clip: visible part with some margin, at screen resolution.
        let wanted = visible.expand2(visible.size() * 0.15).intersect(rect);
        let rel = |v: f32, o: f32, size: f32| f64::from(((v - o) / size).clamp(0.0, 1.0));
        let region = [
            rel(wanted.left(), rect.left(), rect.width()),
            rel(wanted.top(), rect.top(), rect.height()),
            rel(wanted.right(), rect.left(), rect.width()),
            rel(wanted.bottom(), rect.top(), rect.height()),
        ];
        let (mut pw, mut ph) = (wanted.width() * ppp, wanted.height() * ppp);
        // Never larger than the graphics card allows (browsers often 2048 or 4096).
        let max_side = ctx.input(|i| i.max_texture_side).min(4096) as f32;
        let shrink = (max_side / pw.max(ph)).min(1.0);
        pw *= shrink;
        ph *= shrink;
        if pw < 8.0 || ph < 8.0 {
            return;
        }
        let spec = DetailSpec {
            region,
            px: (pw.round() as u16, ph.round() as u16),
        };
        // Is the existing clip sufficient (covers the visible area, similarly fine)? Then do nothing.
        let fine = |s: &DetailSpec| f64::from(s.px.0) / (s.region[2] - s.region[0]).max(1e-9);
        let covers = |s: &DetailSpec| {
            let shown = to_screen(s.region);
            shown.expand(1.0).contains_rect(visible) && (fine(s) / fine(&spec) - 1.0).abs() < 0.2
        };
        if self
            .media
            .details
            .get(&key)
            .is_some_and(|d| covers(&d.spec))
        {
            self.media.detail_want = None;
            return;
        }
        // Render only once the clip rests briefly (zooming and panning would otherwise restart it constantly).
        let settle = std::time::Duration::from_millis(160);
        let same = |a: &DetailSpec, b: &DetailSpec| {
            a.region
                .iter()
                .zip(&b.region)
                .all(|(x, y)| (x - y).abs() < 0.01)
                && (fine(a) / fine(b) - 1.0).abs() < 0.05
        };
        match &self.media.detail_want {
            Some((k, w, since)) if *k == key && same(w, &spec) => {
                if now.duration_since(*since) < settle {
                    ctx.request_repaint_after(settle);
                    return;
                }
            }
            _ => {
                self.media.detail_want = Some((key, spec, now));
                ctx.request_repaint_after(settle);
                return;
            }
        }
        if self.media.detail_job.is_some() || self.media.detail_ready.is_some() {
            ctx.request_repaint_after(settle);
            return;
        }
        // Do not render while writing (compute time next to the pen), but when the pen is away.
        if !quiet {
            ctx.request_repaint_after(quiet_left);
            return;
        }
        let Some((_, index, bytes)) = self.pdf_source(page) else {
            return;
        };
        self.media.detail_want = None;
        let (tx, rx) = mpsc::channel();
        self.media.detail_job = Some(rx);
        let ctx = ctx.clone();
        crate::host::spawn_job(move || {
            let raster = std::panic::catch_unwind(|| {
                pdf::render_region(bytes, index, spec.region, spec.px.0, spec.px.1)
            })
            .unwrap_or_else(|_| Err("PDF-Verarbeitung fehlgeschlagen.".into()))
            .map(|mut raster| {
                white_to_alpha(&mut raster.rgba);
                raster
            });
            let _ = tx.send((key, spec, raster));
            ctx.request_repaint();
        });
    }

    /// Input in this frame (pen near or writing, finger or mouse pressed)? Remembers since when it has been quiet.
    /// Currently no input and no pen nearby (see [`Self::note_input`]).
    pub(super) fn media_quiet(&self) -> bool {
        self.media.quiet_since.is_some()
    }

    pub(super) fn note_input(&mut self, busy: bool) {
        if busy {
            self.media.quiet_since = None;
        } else if self.media.quiet_since.is_none() {
            self.media.quiet_since = Some(web_time::Instant::now());
        }
    }

    #[cfg(test)]
    pub(super) fn media_details_empty(&self) -> bool {
        self.media.details.is_empty()
    }

    pub(super) fn media_menu(
        &mut self,
        response: &egui::Response,
        th: &Theme,
        icons: &mut crate::icons::Icons,
    ) -> Option<EdAction> {
        use crate::theme::AppMenu;
        let mut action = 0;
        let study_active = self.active().study.state.active;
        let endless_pdf = self.active().is_endless_page();
        let has_pdf_text = self.active().has_pdf_text_source();
        let paper_page = !self.active().is_endless_page();
        let comments_shown = self.active().show_comments;
        let scroll_possible = self.active().scroll_possible();
        let scrolling = self.active().scroll_mode();
        let mut section = self.media.menu_section;
        // Sections like Android (⋮ menu); desktop functions without an Android counterpart are under "Einfügen"
        // (insert). Entry: (action, icon, text, available). Action 0 = not ported yet (grayed out).
        let study_title = if study_active {
            "Lernmodus beenden"
        } else {
            "Lernmodus starten"
        };
        let timer_title = if self.active().focus_timer.is_some() {
            "Fokus-Timer stoppen"
        } else {
            "Fokus-Timer (25 Min)"
        };
        // "Zweites Heft daneben" (second notebook) and "Präsentation" are in the view menu of the header bar, PDF export
        // and "Seite als Bild teilen" (share page as image) under its share button (user request 2026-12-12). The tablet
        // has no share button in the header bar: there they stay here (see below).
        let mut sections: Vec<MenuSection> = vec![
            // Everything about pages (background, paper color, selecting, PDF pages, templates, comment pages,
            // deleting, overview, table of contents) is in the page sidebar since 2026-11-24 (`editor_page_panel`).
            // The endless canvas has no sidebar: PDF pages stay here for it.
            (
                "EINFÜGEN",
                vec![
                    (24, "r_task", "Aufgabe einfügen …", true),
                    (1, "mi_AttachFile", "PDF-Seiten einfügen", endless_pdf),
                    (9, "r_hand", "Handwerkzeug", true),
                    (2, "r_image", "Bild einfügen", true),
                    (32, "mi_AttachFile", "Audio / Video einfügen …", true),
                    (17, "r_diagram", "Diagramm einfügen …", true),
                    (14, "r_table", "Neue Excel-Tabelle …", true),
                    (15, "r_table", "Neue CSV-Tabelle …", true),
                    (11, "r_table", "Tabelle (Excel/CSV) verknüpfen", true),
                    (33, "a_description", "Neue Markdown-Karte …", true),
                    (34, "a_description", "Markdown einfügen …", true),
                    (7, "m_crop", "PDF-Ausschnitt …", has_pdf_text),
                    (12, "m_copy", "Rahmen kopieren (Ausschnitt ziehen)", true),
                ],
            ),
            (
                "VORLAGEN UND NAVIGATION",
                vec![
                    (8, "r_search", "Im Heft suchen …", true),
                    (
                        20,
                        "mi_SaveAlt",
                        "Seite als Vorlage speichern …",
                        paper_page,
                    ),
                    (21, "a_delete", "Vorlagen löschen …", true),
                ],
            ),
            (
                "ANSICHT",
                vec![
                    (6, "a_school", study_title, true),
                    (31, "r_study", timer_title, true),
                    (5, "mi_VisibilityOff", "Abdecken", true),
                    (29, "a_addComment", "Alle Kommentare", true),
                    (
                        19,
                        "a_addComment",
                        if comments_shown {
                            "Kommentar-Symbole ausblenden"
                        } else {
                            "Kommentar-Symbole einblenden"
                        },
                        true,
                    ),
                    // Only on the tablet, where the header bar has no flip/scroll button (the PC has it there).
                    (
                        35,
                        if scrolling { "v_scroll" } else { "v_flip" },
                        if scrolling {
                            "Seiten: Blättern statt Scrollen"
                        } else {
                            "Seiten: Scrollen statt Blättern"
                        },
                        scroll_possible,
                    ),
                ],
            ),
        ];
        if cfg!(target_os = "android") {
            sections.insert(
                0,
                (
                    "TEILEN",
                    vec![
                        (13, "a_pictureAsPdf", "Als PDF exportieren …", true),
                        (26, "mi_Share", "Seite als Bild teilen", true),
                    ],
                ),
            );
        }
        egui::Popup::from_response(response)
            .open_bool(&mut self.media.menu)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .app_menu()
            .frame(
                egui::Frame::popup(&response.ctx.global_style())
                    .fill(th.surface)
                    .stroke(egui::Stroke::new(1.0, th.line2))
                    .corner_radius(12)
                    .inner_margin(6),
            )
            .show(|ui| {
                let longest = sections
                    .iter()
                    .flat_map(|(_, items)| items.iter().map(|item| (item.2, "")))
                    .chain(sections.iter().map(|(head, _)| (*head, "")));
                let width = super::pointer::menu_width(ui, longest) + 8.0;
                ui.set_width(if cfg!(target_os = "android") {
                    width.max(264.0)
                } else {
                    width
                });
                for (n, (head, items)) in sections.iter().enumerate() {
                    if menu_header(ui, icons, th, head, section == n) {
                        section = if section == n { usize::MAX } else { n };
                    }
                    if section != n {
                        continue;
                    }
                    for (id, icon, title, enabled) in items {
                        // "PDF-Seiten einfügen" is only here for the endless canvas (the sidebar has it otherwise).
                        if *id == 1 && !*enabled {
                            continue;
                        }
                        if *id == 35 && !cfg!(target_os = "android") {
                            continue;
                        }
                        if menu_row(ui, icons, th, icon, title, *enabled) && *id != 0 {
                            action = *id;
                            ui.close();
                        }
                    }
                }
            });
        self.media.menu_section = section;
        if action == 28 {
            return Some(EdAction::Settings);
        }
        if action == 24 {
            return Some(EdAction::TaskPicker);
        }
        if action == 25 {
            self.active_mut().open_extract_dialog();
            return None;
        }
        if action == 22 {
            self.active_mut().open_bookmarks();
            return None;
        }
        if action == 20 {
            self.active_mut().media.tpl_save = Some(String::new());
            return None;
        }
        if action == 21 {
            self.active_mut().media.tpl_delete = true;
            return None;
        }
        if action == 18 {
            self.sheet_or_active().open_background_dialog();
            return None;
        }
        if action == 27 {
            self.active_mut().open_insert_dialog();
            return None;
        }
        if action == 29 {
            self.active_mut().toggle_comment_list();
            return None;
        }
        if action == 30 {
            // Classic menu without a submenu: the format of its page (the ribbon offers A4/A5).
            self.active_mut().add_comment_page(None);
            return None;
        }
        if action == 31 {
            let active = self.active_mut();
            if active.focus_timer.is_some() {
                active.stop_focus_timer();
            } else {
                active.start_focus_timer(kritzel_core::focus_cycle::Phase::Focus, None);
            }
            return None;
        }
        if action == 19 {
            return Some(EdAction::ShowComments(!comments_shown));
        }
        if action == 35 {
            let scroll = !self.active().scroll_mode();
            self.set_scroll_pages(scroll);
            return Some(EdAction::PageView(scroll));
        }
        let result = match action {
            1 => self.active_mut().pick_pdf(&response.ctx),
            2 => self.active_mut().pick_image(&response.ctx),
            32 => self.active_mut().pick_media_clip(&response.ctx),
            4 => {
                self.active_mut().media.overview = true;
                Ok(())
            }
            5 => {
                self.active_mut().toggle_cover_tool();
                Ok(())
            }
            6 => {
                let active = self.active_mut();
                active.set_study_mode(!active.study.state.active);
                Ok(())
            }
            7 => self.begin_pdf_clip(),
            8 => {
                self.begin_search();
                Ok(())
            }
            9 => {
                self.select_tool(Tool::Hand);
                Ok(())
            }
            10 => {
                self.delete_page_prompt = true;
                Ok(())
            }
            11 => self.active_mut().pick_table(&response.ctx),
            33 => {
                self.active_mut().new_note_card();
                Ok(())
            }
            34 => return Some(EdAction::NoteList),
            12 => {
                self.set_clip_mode(super::quick_clip::ClipMode::Once);
                Ok(())
            }
            13 => return Some(EdAction::ExportPdf),
            26 => return Some(EdAction::SharePageImage),
            17 => {
                self.active_mut().begin_diagram();
                Ok(())
            }
            14 | 15 => {
                let ctx = response.ctx.clone();
                self.active_mut()
                    .new_table(&ctx, if action == 14 { "xlsx" } else { "csv" });
                Ok(())
            }
            _ => Ok(()),
        };
        result.err().map(EdAction::Toast)
    }

    #[cfg(test)]
    pub(crate) fn insert_dialog_open(&self) -> bool {
        self.media.insert_dialog.is_some()
    }

    /// Opens "Seite einfügen" (insert page): template, spacing and paper color like the current page (a PDF page
    /// suggests blank paper), format like the current page (or A4 portrait when starting from an endless page).
    pub(crate) fn open_insert_dialog(&mut self) {
        if !self.can_add_paper_pages() && !self.mixes_pages() {
            self.pending_toast =
                Some("In diesem Heft können keine Papierseiten eingefügt werden.".into());
            return;
        }
        let mut choice = crate::paper_picker::Choice::of(self.page_ref());
        let default_format = if self.page_ref().endless == Some(true) {
            if let Some(cfg) = &self.endless_config {
                choice.tpl = cfg.bg.clone();
                choice.paper = cfg.paper;
            }
            1
        } else {
            if self.page_ref().extra.contains_key("src") {
                choice = crate::paper_picker::Choice {
                    tpl: "BLANK".into(),
                    mm: 0.0,
                    paper: None,
                };
            }
            0
        };
        self.media.insert_dialog = Some((choice, default_format));
    }

    /// New paper page after the current one with template, spacing and paper color from `choice`, format `w` × `h`
    /// points.
    pub(super) fn insert_page_from(
        &mut self,
        choice: &crate::paper_picker::Choice,
        w: f64,
        h: f64,
    ) -> Result<usize, String> {
        let like = kritzel_core::page_template::paper_page(
            "vorbild",
            w,
            h,
            &choice.tpl,
            choice.spacing_pt(),
            choice.paper,
        )?;
        let (index, depth) = self.take_insert_place();
        let at = self
            .insert_page_like(index, &like)
            .ok_or_else(|| self.pending_toast.take().unwrap_or_default())?;
        if let Some(depth) = depth {
            self.place_depth(at, depth);
        }
        self.invalidate_shapes();
        self.strip_cache.clear();
        Ok(at)
    }

    /// "Seite einfügen" (insert page) dialog (template choice with format), inserts after the current page.
    fn insert_page_dialog(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        let (mut choice, mut format) = self.media.insert_dialog.clone()?;
        let here = (self.page_ref().w, self.page_ref().h);
        let size = |format: usize| match format {
            0 => here,
            i => {
                let (_, w, h) = crate::paper_picker::FORMATS[(i - 1).min(5)];
                (w, h)
            }
        };
        let mut pressed = None;
        let modal = crate::material::dialog(
            ui.ctx(),
            th,
            egui::Id::unique(("insert_page", &self.file.meta.id)),
            if cfg!(target_os = "android") {
                600.0
            } else {
                520.0
            },
            |ui| {
                crate::material::title(ui, th, "Seite einfügen");
                let (w, h) = size(format);
                let screen = ui.ctx().content_rect().height();
                crate::paper_picker::show(
                    ui,
                    th,
                    &mut choice,
                    [w as f32, h as f32],
                    (screen - 440.0).clamp(180.0, 440.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(crate::i18n::t("Seitenformat"))
                        .font(crate::theme::font(13.0, crate::theme::W::Semi))
                        .color(th.muted),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if self.page_ref().endless != Some(true) {
                        let same = format!(
                            "Wie diese Seite ({})",
                            crate::paper_picker::format_name(here.0, here.1)
                        );
                        if crate::material::chip(ui, th, format == 0, &same) {
                            format = 0;
                        }
                    }
                    for (i, (name, _, _)) in crate::paper_picker::FORMATS.iter().enumerate() {
                        if crate::material::chip(ui, th, format == i + 1, name) {
                            format = i + 1;
                        }
                    }
                });
                ui.add_space(16.0);
                pressed = crate::material::buttons(ui, th, &["Abbrechen", "Einfügen"]);
            },
        );
        if pressed == Some(1) {
            self.media.insert_dialog = None;
            let (w, h) = size(format);
            if let Err(error) = self.insert_page_from(&choice, w, h) {
                return Some(EdAction::Toast(error));
            }
        } else if pressed == Some(0) || modal.should_close() {
            self.media.insert_dialog = None;
            self.media.insert_place = None;
        } else {
            self.media.insert_dialog = Some((choice, format));
        }
        None
    }

    /// Opens "Seitenhintergrund" (page background) with the template, spacing and paper color of the current page.
    pub(super) fn open_background_dialog(&mut self) {
        let choice = crate::paper_picker::Choice::of(self.page_ref());
        self.media.bg_dialog = Some((choice, 0));
    }

    pub(super) fn media_dialogs(&mut self, ui: &mut Ui, th: &Theme) -> Option<EdAction> {
        if self.media.pdf_job.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(120));
        }
        if let Some(Err(error)) = self.poll_pdf_job(false) {
            return Some(EdAction::Toast(error));
        }
        if let Some(info) = self.media.pending_media_play.take()
            && let Err(error) = self.play_media_clip(ui.ctx(), &info)
        {
            return Some(EdAction::Toast(error));
        }
        if let Some(result) = host::poll_file(&mut self.media.picker) {
            let result = result.and_then(|picked| match picked {
                Some(file) => match self.media.picker_kind {
                    PickKind::Pdf => self.import_pdf_bytes(file.bytes).map(|_| ()),
                    PickKind::Image => self.import_image_bytes(file.bytes),
                    PickKind::MediaClip => self.import_media_clip_bytes(file.name, file.bytes),
                    PickKind::Table => self.import_table(file),
                    PickKind::Markdown => {
                        self.import_note_copy(ui.ctx(), file);
                        Ok(())
                    }
                },
                None => Ok(()),
            });
            if let Err(error) = result {
                return Some(EdAction::Toast(error));
            }
        }
        self.bookmark_dialog(ui, th);
        self.delete_pages_dialog(ui, th);
        if let Some(action) = self.template_dialogs(ui, th) {
            return Some(action);
        }
        if let Some(action) = self.insert_page_dialog(ui, th) {
            return Some(action);
        }
        if let Some((mut choice, mut scope)) = self.media.bg_dialog.clone() {
            // "Seitenhintergrund" (page background) as in the legacy Android app (kind, spacing, "Anwenden auf" / apply
            // to), with the template choice modeled on GoodNotes: previews of all templates, paper color and spacing
            // (`paper_picker`).
            let size = [self.page_ref().w as f32, self.page_ref().h as f32];
            let pdf_page = self.page_ref().extra.contains_key("src");
            let selected = self.media.bg_pages.len();
            // A comment's writing sheet (user wish 2026-12-12): one page, so no "Anwenden auf".
            let sheet = self.view_locked;
            let mut pressed = None;
            let modal = crate::material::dialog(
                ui.ctx(),
                th,
                egui::Id::unique(("page_background", &self.file.meta.id)),
                if cfg!(target_os = "android") {
                    600.0
                } else {
                    520.0
                },
                |ui| {
                    crate::material::title(
                        ui,
                        th,
                        if sheet {
                            "Hintergrund des Kommentars"
                        } else {
                            "Seitenhintergrund"
                        },
                    );
                    let screen = ui.ctx().content_rect().height();
                    crate::paper_picker::show(
                        ui,
                        th,
                        &mut choice,
                        size,
                        (screen - 420.0).clamp(200.0, 460.0),
                    );
                    ui.add_space(10.0);
                    if !sheet {
                        ui.label(
                            egui::RichText::new(crate::i18n::t("Anwenden auf"))
                                .font(crate::theme::font(13.0, crate::theme::W::Semi))
                                .color(th.muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            // Number from the order (0 this page, 1 from this one on, 2 all), no number pairs: the
                            // menu number test reads this file.
                            let scopes = ["Diese Seite", "Ab dieser Seite", "Alle Seiten"];
                            for (value, label) in (0u8..).zip(scopes) {
                                if crate::material::chip(ui, th, scope == value, label) {
                                    scope = value;
                                }
                            }
                            // Several pages chosen in the page sidebar (`editor_page_panel`).
                            if selected > 1 {
                                let label =
                                    crate::i18n::trs(format!("Ausgewählte Seiten ({selected})"));
                                if crate::material::chip(ui, th, scope == 3, &label) {
                                    scope = 3;
                                }
                            }
                        });
                        if pdf_page {
                            ui.add_space(6.0);
                            ui.label(
                            egui::RichText::new(crate::i18n::t("Diese Seite ist eine PDF-Seite und behält ihren Hintergrund. Bei „Ab dieser Seite“ und „Alle Seiten“ werden nur die Notizseiten geändert."))
                                .small()
                                .color(th.muted),
                        );
                        }
                    }
                    ui.add_space(16.0);
                    pressed = crate::material::buttons(ui, th, &["Abbrechen", "Übernehmen"]);
                },
            );
            if pressed == Some(1) {
                let ranges: Vec<(usize, usize)> = match scope {
                    0 => vec![(self.page, self.page)],
                    1 => vec![(self.page, usize::MAX)],
                    3 => self.media.bg_pages.iter().map(|&i| (i, i)).collect(),
                    _ => vec![(0, usize::MAX)],
                };
                self.media.bg_pages.clear();
                self.record_pages(&[]);
                let mut result = Ok(0);
                for (first, last) in ranges {
                    result = result.and_then(|before| {
                        kritzel_core::page_template::set_range_spaced(
                            &mut self.file.meta,
                            first,
                            last,
                            &choice.tpl,
                            Some(choice.spacing_pt()),
                        )
                        .and_then(|n| {
                            kritzel_core::page_template::set_range_paper(
                                &mut self.file.meta,
                                first,
                                last,
                                choice.paper,
                            )
                            .map(|m| before + n + m)
                        })
                    });
                }
                match result {
                    Ok(0) => {
                        self.page_undo.pop();
                    }
                    Ok(_) => {
                        self.dirty = true;
                        self.finished_page = None;
                        self.invalidate_shapes();
                        self.strip_cache.clear();
                    }
                    Err(error) => {
                        self.page_undo.pop();
                        self.media.bg_dialog = None;
                        return Some(EdAction::Toast(error));
                    }
                }
                self.media.bg_dialog = None;
            } else if pressed == Some(0) || modal.should_close() {
                self.media.bg_dialog = None;
                self.media.bg_pages.clear();
            } else {
                self.media.bg_dialog = Some((choice, scope));
            }
        }
        let mut chosen = None;
        // Full window on every platform (since 2026-11-24, before only Android): as many pages as fit, selecting
        // like in a file manager and the page menu by right-click (`editor_page_panel`).
        if self.media.overview {
            // Android: full-screen "Seiten" (pages) view as in the legacy Android app (back, page count, grid with
            // "Neue Seite").
            let screen = ui.ctx().content_rect();
            let mut close = false;
            egui::Window::new(crate::i18n::t("Seiten"))
                .id(egui::Id::unique(("page_overview_full", &self.file.meta.id)))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .movable(false)
                .fixed_pos(screen.min)
                // The frame's margin comes on top: without subtracting it the tiles ran past the right edge.
                .fixed_size(screen.size() - vec2(32.0, 24.0))
                .frame(
                    egui::Frame::new()
                        .fill(th.bg)
                        .inner_margin(egui::Margin::symmetric(16, 12)),
                )
                .show(ui.ctx(), |ui| {
                    // Fill the whole screen (the window otherwise adapts to the content).
                    ui.set_min_size(vec2(screen.width() - 32.0, screen.height() - 24.0));
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [48.0, 48.0],
                                egui::Button::new(egui::RichText::new("‹").size(34.0)).frame(false),
                            )
                            .clicked()
                        {
                            close = true;
                        }
                        let selecting = self.media.page_select;
                        let total = self.file.meta.pages.len();
                        ui.label(
                            egui::RichText::new(if selecting {
                                crate::i18n::trs(format!(
                                    "{} von {} ausgewählt",
                                    self.media.page_sel.len(),
                                    total
                                ))
                            } else {
                                crate::i18n::t("Seiten").to_owned()
                            })
                            .size(26.0)
                            .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if selecting {
                                if ui
                                    .button(
                                        egui::RichText::new(crate::i18n::t("Fertig"))
                                            .size(18.0)
                                            .strong()
                                            .color(th.acc),
                                    )
                                    .clicked()
                                {
                                    self.media.page_select = false;
                                    self.media.page_sel.clear();
                                }
                                if ui
                                    .button(
                                        egui::RichText::new(crate::i18n::t("Alle"))
                                            .size(18.0)
                                            .color(th.acc),
                                    )
                                    .clicked()
                                {
                                    self.media.page_sel = (0..total).collect();
                                }
                            } else {
                                if ui
                                    .button(
                                        egui::RichText::new(crate::i18n::t("Auswählen"))
                                            .size(18.0)
                                            .strong()
                                            .color(th.acc),
                                    )
                                    .clicked()
                                {
                                    self.media.page_select = true;
                                }
                                ui.label(
                                    egui::RichText::new(crate::i18n::trs(format!(
                                        "{total} Seiten"
                                    )))
                                    .size(18.0)
                                    .color(th.ink.gamma_multiply(0.7)),
                                );
                            }
                        });
                    });
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        self.overview_tiles(ui, th, 154.0, true, &mut chosen);
                    });
                });
            // Action bar at the bottom as in the legacy Android app: forward/back (only with one page), duplicate,
            // delete.
            let mut op = None;
            let mut more_anchor = None;
            if (self.media.page_select || self.media.page_sel.len() > 1)
                && !self.media.page_sel.is_empty()
            {
                let single = (self.media.page_sel.len() == 1)
                    .then(|| *self.media.page_sel.iter().next().unwrap());
                let total = self.file.meta.pages.len();
                egui::Area::new(egui::Id::unique(("page_select_bar", &self.file.meta.id)))
                    .order(egui::Order::Tooltip)
                    .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -56.0))
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(th.surface.gamma_multiply(0.92))
                            .stroke(egui::Stroke::new(1.0, th.line))
                            .corner_radius(egui::CornerRadius::same(28))
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.spacing_mut().button_padding = vec2(14.0, 10.0);
                                ui.horizontal(|ui| {
                                    if let Some(i) = single {
                                        if ui
                                            .add_enabled(
                                                i > 0,
                                                egui::Button::new(crate::i18n::t("‹  Vor"))
                                                    .frame(false),
                                            )
                                            .clicked()
                                        {
                                            op = Some((0, i));
                                        }
                                        if ui
                                            .add_enabled(
                                                i + 1 < total,
                                                egui::Button::new(crate::i18n::t("Zurück  ›"))
                                                    .frame(false),
                                            )
                                            .clicked()
                                        {
                                            op = Some((1, i));
                                        }
                                        ui.separator();
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(crate::i18n::t("Duplizieren"))
                                                .frame(false),
                                        )
                                        .clicked()
                                    {
                                        op = Some((2, 0));
                                    }
                                    ui.separator();
                                    let more = ui.add(
                                        egui::Button::new(crate::i18n::t("Mehr …")).frame(false),
                                    );
                                    if more.clicked() {
                                        op = Some((4, 0));
                                        more_anchor = Some(more.rect);
                                    }
                                    ui.separator();
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(crate::i18n::t("Löschen"))
                                                    .color(th.err),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        op = Some((3, 0));
                                    }
                                });
                            });
                    });
            }
            match op {
                Some((0, i)) => {
                    self.go(i);
                    self.move_page(-1);
                    self.media.page_sel = std::iter::once(i - 1).collect();
                }
                Some((1, i)) => {
                    self.go(i);
                    self.move_page(1);
                    self.media.page_sel = std::iter::once(i + 1).collect();
                }
                Some((4, _)) => {
                    if let (Some(anchor), Some(&first)) =
                        (more_anchor, self.media.page_sel.iter().next())
                    {
                        self.strip_menu = Some((first, anchor));
                    }
                }
                Some((2, _)) => {
                    let pages: Vec<usize> = self.media.page_sel.iter().rev().copied().collect();
                    for i in pages {
                        self.go(i);
                        self.duplicate_page();
                    }
                    self.media.page_sel.clear();
                }
                Some((_, _)) => {
                    let pages: Vec<usize> = self.media.page_sel.iter().rev().copied().collect();
                    for i in pages {
                        if self.file.meta.pages.len() <= 1 {
                            break;
                        }
                        self.go(i);
                        if let Err(error) = self.delete_current_page() {
                            self.pending_toast = Some(error);
                            break;
                        }
                    }
                    self.media.page_sel.clear();
                }
                None => {}
            }
            if close {
                self.media.overview = false;
                self.media.page_select = false;
                self.media.page_sel.clear();
            }
        }
        if let Some(i) = chosen {
            self.finish_text();
            self.go_aligned(i, super::scroll::Align::Top);
            self.media.overview = false;
        }
        None
    }
}

type MenuItem = (u8, &'static str, &'static str, bool);
type MenuSection = (&'static str, Vec<MenuItem>);

/// Section header in the ⋮ menu (Android `MenuSectionHeader`): small uppercase text, arrow on the right.
fn menu_header(
    ui: &mut Ui,
    icons: &mut crate::icons::Icons,
    th: &Theme,
    title: &str,
    open: bool,
) -> bool {
    let height = if cfg!(target_os = "android") {
        34.0
    } else {
        28.0
    };
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, egui::CornerRadius::same(8), th.hover());
    }
    ui.painter().text(
        r.left_center() + vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        crate::i18n::tx(title),
        crate::theme::font(11.5, crate::theme::W::Semi),
        th.muted,
    );
    icons.paint(
        ui.painter(),
        r.right_center() - vec2(16.0, 0.0),
        18.0,
        if open {
            "a_keyboardArrowUp"
        } else {
            "a_arrowDropDown"
        },
        th.muted,
    );
    resp.clicked()
}

/// Menu row with a 20 dp icon in front (Android `DropdownMenuItem` with `leadingIcon`).
fn menu_row(
    ui: &mut Ui,
    icons: &mut crate::icons::Icons,
    th: &Theme,
    icon: &'static str,
    title: &str,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let tablet = cfg!(target_os = "android");
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), if tablet { 44.0 } else { 32.0 }),
        sense,
    );
    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(r, egui::CornerRadius::same(8), th.hover());
    }
    let col = if enabled {
        th.ink
    } else {
        th.muted.gamma_multiply(0.55)
    };
    icons.paint(
        ui.painter(),
        r.left_center() + vec2(if tablet { 24.0 } else { 20.0 }, 0.0),
        if tablet { 20.0 } else { 18.0 },
        icon,
        col,
    );
    ui.painter().text(
        r.left_center() + vec2(if tablet { 48.0 } else { 40.0 }, 0.0),
        egui::Align2::LEFT_CENTER,
        crate::i18n::tx(title),
        if tablet {
            crate::theme::font(15.0, crate::theme::W::Regular)
        } else {
            crate::theme::font(13.0, crate::theme::W::Medium)
        },
        col,
    );
    enabled && resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kritzel_core::{
        KritzelFile,
        model::{DocMeta, Element},
    };
    fn editor() -> Editor {
        let meta: DocMeta = serde_json::from_str(
            r#"{"id":"media","pages":[{"id":"p1","w":600,"h":800,"tpl":"BLANK"}]}"#,
        )
        .unwrap();
        Editor::new(KritzelFile::new(meta), None)
    }
    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(40, 20, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }
    #[test]
    fn inserted_image_is_visible_selected_undoable_and_saved() {
        let mut ed = editor();
        ed.import_image_bytes(png()).unwrap();
        let Element::Image(image) = &ed.elements()[0] else {
            panic!()
        };
        assert_eq!(image.w / image.h, 2.0);
        assert_eq!(ed.sel, vec![image.id.clone()]);
        let saved = ed.file.write().unwrap();
        let restored = KritzelFile::read(&saved).unwrap();
        let bytes = restored.entry(&format!("images/{}", image.file)).unwrap();
        assert_eq!(image::load_from_memory(bytes).unwrap().width(), 40);
        ed.scale_sel(1.25);
        let Element::Image(resized) = &ed.elements()[0] else {
            panic!()
        };
        assert_eq!((resized.w, resized.h), (50.0, 25.0));
        ed.do_undo();
        ed.do_undo();
        assert!(ed.elements().is_empty());
        ed.do_redo();
        assert_eq!(ed.elements().len(), 1);
    }
    #[test]
    fn endless_pdf_lands_as_selected_pages_gives_text_and_can_be_locked() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "e", "title": "Endlos", "pages": [kritzel_core::endless::new_page("ep".into())]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let pdf = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf");
        assert!(ed.is_endless_page());
        assert_eq!(ed.import_pdf_bytes(pdf.to_vec()).unwrap(), 2);
        ed.poll_pdf_job(true);
        assert_eq!(
            ed.file.meta.pages.len(),
            1,
            "keine Papierseiten im Endlosheft"
        );
        assert_eq!(ed.sel.len(), 2);
        assert!(ed.tool == Tool::Lasso);
        // PDF text and clip work without selecting a page first (user feedback 2026-11-19): with two pages
        // selected or none, the page that covers most of the window counts.
        assert!(ed.has_pdf_text_source());
        ed.sel.clear();
        assert!(ed.target_pdf_image().is_some());
        ed.begin_pdf_clip().unwrap();
        assert!(ed.pdf_clip.is_some(), "PDF-Ausschnitt ohne Auswahl");
        ed.pdf_clip = None;
        let first = ed.elements()[0].id().unwrap().to_owned();
        ed.sel = vec![first];
        let (source, index, _) = ed.target_pdf_image().unwrap();
        let bytes = ed.source_bytes(&source).unwrap();
        assert!(
            pdf::page_text(bytes, index)
                .unwrap()
                .contains("Mathe: 2 + 2 = 4")
        );
        // Lock: both pages, afterwards no longer selectable.
        ed.sel = ed
            .elements()
            .iter()
            .filter_map(|e| e.id().map(str::to_owned))
            .collect();
        ed.lock_sel();
        assert!(ed.elements().iter().all(Element::locked));
        assert!(ed.sel.is_empty());
        // Undo: first the locking, then the insertion.
        ed.do_undo();
        assert!(ed.elements().iter().all(|e| !e.locked()));
        ed.do_undo();
        assert!(ed.elements().is_empty());
    }

    #[test]
    fn pdf_import_reopens_with_original_source_text_and_all_pages() {
        let mut ed = editor();
        let pdf = include_bytes!("../../kritzel-core/tests/fixtures/media.pdf");
        ed.import_image_bytes(png()).unwrap();
        assert_eq!(ed.import_pdf_bytes(pdf.to_vec()).unwrap(), 2);
        assert_eq!(ed.page, 1);
        assert_eq!(ed.file.meta.pages.len(), 3);
        let page = ed.page_ref().clone();
        let (_, index, bytes) = ed.pdf_source(&page).unwrap();
        assert!(
            pdf::page_text(bytes, index)
                .unwrap()
                .contains("Mathe: 2 + 2 = 4")
        );
        let restored = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert_eq!(restored.pages["p1"].elements.len(), 1);
        assert_eq!(
            restored.entry(&format!("sources/{}.pdf", restored.meta.sources[0])),
            Some(pdf.as_slice())
        );
        assert_eq!(restored.meta.pages[2].extra["idx"], 1);
        let before = ed.file.clone();
        assert!(ed.import_pdf_bytes(b"broken".to_vec()).is_err());
        assert_eq!(ed.file, before);
    }
    #[test]
    fn ruler_constrains_drawn_points_and_keeps_pressure() {
        let mut ed = editor();
        ed.fit_pending = false;
        let ruler = kritzel_core::ruler::Ruler {
            x: 200.0,
            y: 200.0,
            angle: 0.3,
            scale: 1.0,
        };
        ed.ruler = Some(ruler);
        let sample = |phase, u, v, pressure| {
            let (x, y) = ruler.point(u, v);
            crate::pen::Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                src: crate::pen::Source::Stift,
                phase,
                pos: egui::pos2(x as f32, y as f32),
                pressure,
            }
        };
        let pen = crate::pen::PenFrame {
            samples: vec![
                sample(crate::pen::Phase::Down, -60.0, -31.0, 0.2),
                sample(crate::pen::Phase::Move, 80.0, -70.0, 0.8),
                sample(crate::pen::Phase::Up, 80.0, -70.0, 0.0),
            ],
            near: false,
        };
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            },
            |ui| ed.canvas(ui, &Theme::LIGHT, &pen, false, true),
        );
        output.textures_delta.clear();
        let Element::Stroke(stroke) = &ed.elements()[0] else {
            panic!()
        };
        for point in stroke.p.as_chunks::<3>().0 {
            assert!((ruler.local(point[0], point[1]).1 + 32.0).abs() < 0.02);
        }
        assert!((stroke.p[2] - 0.2).abs() < 1e-6);
        assert!((stroke.p[5] - 0.8).abs() < 1e-6);
    }
}

#[cfg(test)]
mod menu_number_tests {
    /// Every menu row needs its own number: 24 was assigned twice, so "Seite als Bild teilen" (share page as image)
    /// opened the task picker.
    #[test]
    fn media_menu_action_numbers_are_unique() {
        let source = include_str!("editor_media.rs");
        let start = source
            .find("let mut sections: Vec<MenuSection> = vec![")
            .unwrap();
        let end = start
            + source[start..]
                .find(
                    "];
        let ",
                )
                .unwrap_or(4000);
        let mut seen = std::collections::BTreeMap::new();
        // A row that rustfmt split over several lines starts with a lone "(" and has its number on the next line:
        // 17 was used by both "Diagramm einfügen" and such a row (flip/scroll), so the diagram toggled the page view.
        let mut split_row = false;
        for line in source[start..end].lines() {
            let line = line.trim_start();
            let rest = if std::mem::take(&mut split_row) {
                line
            } else if line == "(" {
                split_row = true;
                continue;
            } else if let Some(rest) = line.strip_prefix('(') {
                rest
            } else {
                continue;
            };
            let Some((number, tail)) = rest.split_once(',') else {
                continue;
            };
            let Ok(number) = number.trim().parse::<u32>() else {
                continue;
            };
            if number == 0 {
                continue;
            }
            let label = tail.split('"').nth(3).unwrap_or(tail).to_string();
            if let Some(previous) = seen.insert(number, label.clone()) {
                panic!("Nummer {number} doppelt: „{previous}“ und „{label}“");
            }
        }
        assert!(seen.len() > 10, "Menüzeilen nicht gefunden");
    }
}

#[cfg(test)]
mod insert_page_tests {
    use super::super::Tool;
    use crate::paper_picker::{Choice, FORMATS};

    #[test]
    fn a_page_from_a_template_lands_after_the_current_one_and_undo_removes_it() {
        let mut ed = super::super::test_util::editor_pages(2, Tool::Hand);
        let pages = ed.file.meta.pages.len();
        let (here_w, here_h) = (ed.page_ref().w, ed.page_ref().h);
        ed.open_insert_dialog();
        let (choice, format) = ed.media.insert_dialog.clone().unwrap();
        assert_eq!(format, 0, "Format wie die aktuelle Seite vorgeschlagen");
        assert_eq!(choice.tpl, ed.page_ref().tpl);
        // Music staff lines in landscape on cream, custom spacing.
        let (_, w, h) = FORMATS[1];
        let music = Choice {
            tpl: "MUSIC".into(),
            mm: 2.5,
            paper: Some(0xFBF6E9),
        };
        let at = ed.insert_page_from(&music, w, h).unwrap();
        assert_eq!(at, 1);
        assert_eq!(ed.page, 1, "springt zur neuen Seite");
        let page = &ed.file.meta.pages[1];
        assert_eq!((page.tpl.as_str(), page.w, page.h), ("MUSIC", 842.0, 595.0));
        assert_eq!(kritzel_core::page_template::paper(page), Some(0xFBF6E9));
        assert!((kritzel_core::page_template::spacing(page) - music.spacing_pt()).abs() < 1e-9);
        assert_eq!(ed.file.meta.pages.len(), pages + 1);
        assert!(ed.dirty);
        // The remaining pages keep their format.
        assert_eq!(
            (ed.file.meta.pages[0].w, ed.file.meta.pages[0].h),
            (here_w, here_h)
        );
        assert!(ed.undo_pages());
        assert_eq!(ed.file.meta.pages.len(), pages);
        // An invalid choice changes nothing.
        let bad = Choice {
            tpl: "UNBEKANNT".into(),
            mm: 0.0,
            paper: None,
        };
        assert!(ed.insert_page_from(&bad, w, h).is_err());
        assert_eq!(ed.file.meta.pages.len(), pages);
    }

    #[test]
    fn media_clip_and_gif_import_embed_into_notebook() {
        let mut ed = super::super::test_util::editor_pages(1, Tool::Hand);
        ed.import_media_clip_bytes("demo.mp3".into(), vec![0x49, 0x44, 0x33, 0x03])
            .unwrap();
        let (_, info) = ed.selected_media_clip().expect("media clip selected");
        assert_eq!(info.name, "demo.mp3");
        assert_eq!(info.kind, kritzel_core::media_clip::MediaKind::Audio);
        assert!(ed.file.entry(&info.file).is_some());

        // Minimal 1x1 valid GIF89a image imports as a native GIF asset.
        let gif_bytes = vec![
            b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 0, 0x2C,
            0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3B,
        ];
        ed.import_image_bytes(gif_bytes).unwrap();
        assert!(ed.elements().iter().any(|el| matches!(
            el,
            kritzel_core::model::Element::Image(img) if img.file.ends_with(".gif")
        )));
    }
}
