//! Previews of notebook cards (first page) for views that stay open while the pen writes, such as the cards of
//! "Daneben öffnen" (user wish 2026-12-15: the real previews of the home view). Unlike the library, nothing is read in
//! the frame: one background job at a time reads the first page, renders its PDF and decodes its images (one at a
//! time, so a full grid of PDF notebooks does not take all cores from the pen). The strokes are drawn once into a
//! texture (`render::ShapeLayer`), so a frame costs one image per card, however full the page is.
use crate::render;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Shape, pos2, vec2};
use kritzel_core::model::{Element, PageRef};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Longer edge of the PDF preview in pixels (as the library cards).
const PDF_EDGE: u16 = 480;
/// Longer edge of the cached element layer in logical points (rendered at 2x `pixels_per_point`, so 480 px at 1x,
/// matching `PDF_EDGE`, and shared across all card sizes such as "Recently opened" and the main grid).
const LAYER_EDGE: f32 = 240.0;
/// Longer edge of an image on a preview in pixels: a card shows it small.
const IMAGE_EDGE: u32 = 512;
/// Maximum cached ready card previews across folders/subjects so RAM and GPU textures stay bounded.
const MAX_CACHED: usize = 120;

/// The first page as read in the background.
struct Loaded {
    page: PageRef,
    elements: Vec<Element>,
    images: Vec<(String, Option<egui::ColorImage>)>,
    pdf: Option<kritzel_core::pdf::Raster>,
}

/// A card's preview, ready to draw.
struct Ready {
    page: PageRef,
    elements: Vec<Element>,
    textures: render::Textures,
    pdf: Option<egui::TextureHandle>,
    layer: render::ShapeLayer,
    /// `(frame, hash)` of the last `layer` draw so painting the same notebook twice in one frame (e.g.
    /// "Recently opened" and the main grid) never redraws or consumes `ShapeLayer::stale`'s follow-up pass early.
    drawn_frame: Option<(u64, u64)>,
    last_used: u64,
}

enum State {
    Waiting,
    /// Not readable (or no page): the card keeps its icon.
    Missing,
    Ready(Box<Ready>),
}

/// Previews by notebook ID and last change (a changed notebook is read again).
pub(crate) struct Previews {
    cards: HashMap<(String, i64), State>,
    queue: VecDeque<((String, i64), PathBuf)>,
    in_flight: HashSet<(String, i64)>,
    max_workers: usize,
    tick: u64,
    tx: Sender<((String, i64), Option<Loaded>)>,
    rx: Receiver<((String, i64), Option<Loaded>)>,
}

impl Default for Previews {
    fn default() -> Self {
        Self::with_workers(1)
    }
}

impl Previews {
    /// Creates a preview cache with up to `max_workers` concurrent background jobs (`1` alongside the editor so the
    /// pen keeps its cores, `2` in the library where no editor is active).
    pub(crate) fn with_workers(max_workers: usize) -> Self {
        let (tx, rx) = channel();
        Self {
            cards: HashMap::new(),
            queue: VecDeque::new(),
            in_flight: HashSet::new(),
            max_workers: max_workers.max(1),
            tick: 0,
            tx,
            rx,
        }
    }

    /// Drops queued unstarted previews (e.g. when switching subjects) while keeping already-loaded previews cached.
    pub(crate) fn clear_queue(&mut self) {
        self.queue.clear();
        let in_flight = &self.in_flight;
        self.cards
            .retain(|k, state| !matches!(state, State::Waiting) || in_flight.contains(k));
    }

    /// Removes cached previews for notebook `id` (after its file changed on disk).
    pub(crate) fn invalidate(&mut self, id: &str) {
        self.cards.retain(|(k, _), _| k != id);
        self.queue.retain(|((k, _), _)| k != id);
    }
}

/// PDF of a first page that lives beside the notebook (`<notebook>.src/<source>.pdf`, legacy Android app and sync)
/// instead of inside it: path and page index.
pub(crate) fn side_pdf(path: &Path, page: &PageRef) -> Option<(PathBuf, usize)> {
    let source = page.extra.get("src")?.as_str()?;
    let index = page.extra.get("idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    Some((
        path.with_extension("src").join(format!("{source}.pdf")),
        index,
    ))
}

/// Reads the first page of a notebook with its PDF and images (background thread).
fn load(path: &Path) -> Option<Loaded> {
    let mut preview = crate::host::read_notebook_preview(path).ok().flatten()?;
    let pdf = match preview.pdf.take() {
        Some(found) => Some(found),
        None if cfg!(not(target_arch = "wasm32")) => side_pdf(path, &preview.page)
            .and_then(|(file, index)| Some((crate::host::fs::read(file).ok()?, index))),
        None => None,
    }
    .and_then(|(bytes, index)| {
        std::panic::catch_unwind(|| {
            kritzel_core::pdf::render_page(std::sync::Arc::new(bytes), index, PDF_EDGE).ok()
        })
        .ok()
        .flatten()
    });
    let mut seen_images = HashSet::new();
    let images = preview
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::Image(i) if seen_images.insert(i.file.clone()) => Some(i.file.clone()),
            _ => None,
        })
        .map(|file| {
            let decoded = preview
                .images
                .get(&file)
                .and_then(|bytes| image::load_from_memory(bytes).ok())
                .map(|img| {
                    let img = if img.width().max(img.height()) > IMAGE_EDGE {
                        img.thumbnail(IMAGE_EDGE, IMAGE_EDGE)
                    } else {
                        img
                    };
                    let rgba = img.to_rgba8();
                    egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    )
                });
            (file, decoded)
        })
        .collect();
    Some(Loaded {
        page: preview.page,
        elements: preview.elements,
        images,
        pdf,
    })
}

impl Previews {
    /// Takes finished previews over (textures) and starts the next job. Cheap when nothing arrived.
    pub(crate) fn pump(&mut self, ctx: &egui::Context) {
        while let Ok((key, loaded)) = self.rx.try_recv() {
            self.in_flight.remove(&key);
            if !matches!(self.cards.get(&key), Some(State::Waiting)) {
                continue;
            }
            self.tick += 1;
            let state = match loaded {
                Some(loaded) => {
                    let name = |what: &str| format!("card-preview:{}:{what}", key.0);
                    let textures = loaded
                        .images
                        .into_iter()
                        .map(|(file, image)| {
                            let texture = image.map(|image| {
                                ctx.load_texture(name(&file), image, egui::TextureOptions::LINEAR)
                            });
                            (file, texture)
                        })
                        .collect();
                    let pdf = loaded.pdf.map(|r| {
                        ctx.load_texture(
                            name("pdf"),
                            egui::ColorImage::from_rgba_unmultiplied([r.width, r.height], &r.rgba),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    State::Ready(Box::new(Ready {
                        page: loaded.page,
                        elements: loaded.elements,
                        textures,
                        pdf,
                        layer: render::ShapeLayer::default(),
                        drawn_frame: None,
                        last_used: self.tick,
                    }))
                }
                None => State::Missing,
            };
            self.cards.insert(key, state);
            self.evict_if_full();
        }
        while self.in_flight.len() < self.max_workers {
            let Some((key, path)) = self.queue.pop_front() else {
                break;
            };
            if !self.in_flight.insert(key.clone()) {
                continue;
            }
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            crate::host::spawn_job(move || {
                let _ = tx.send((key, load(&path)));
                ctx.request_repaint();
            });
        }
    }

    fn evict_if_full(&mut self) {
        let ready_count = self
            .cards
            .values()
            .filter(|s| matches!(s, State::Ready(_)))
            .count();
        if ready_count <= MAX_CACHED {
            return;
        }
        let oldest = self
            .cards
            .iter()
            .filter_map(|(k, v)| match v {
                State::Ready(r) => Some((r.last_used, k.clone())),
                _ => None,
            })
            .min_by_key(|(used, _)| *used)
            .map(|(_, k)| k);
        if let Some(key) = oldest {
            self.cards.remove(&key);
        }
    }

    /// Draws the first page of `meta` into `thumb` (white paper; `fit`: the whole page in its proportions, otherwise
    /// fitted to the width and cut off at the bottom, as the library's two preview settings). Asks for it in the
    /// background the first time; `false` while there is nothing to draw yet.
    pub(crate) fn paint(
        &mut self,
        ui: &egui::Ui,
        meta: &kritzel_core::model::DocMeta,
        path: &Path,
        thumb: Rect,
        fit: bool,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let key = (meta.id.clone(), meta.modified);
        if !self.cards.contains_key(&key) {
            // An older version of the same notebook goes.
            self.cards.retain(|(id, _), _| *id != meta.id);
            self.queue.retain(|((id, _), _)| *id != meta.id);
            self.cards.insert(key.clone(), State::Waiting);
            self.queue.push_back((key.clone(), path.to_path_buf()));
        }
        self.pump(&ctx);
        self.tick += 1;
        let tick = self.tick;
        let Some(State::Ready(ready)) = self.cards.get_mut(&key) else {
            return false;
        };
        ready.last_used = tick;
        let p = ui.painter().with_clip_rect(thumb.intersect(ui.clip_rect()));
        p.rect_filled(thumb, CornerRadius::same(12), Color32::WHITE);
        let (pw, ph) = (ready.page.w.max(1.0) as f32, ready.page.h.max(1.0) as f32);
        let fit = fit && ready.page.endless != Some(true);
        let z = if fit {
            (thumb.width() / pw).min(thumb.height() / ph)
        } else {
            thumb.width() / pw
        };
        let o = if fit {
            thumb.center() - vec2(pw * z, ph * z) / 2.0
        } else {
            thumb.min
        };
        let to_s = move |x: f32, y: f32| pos2(o.x + x * z, o.y + y * z);
        let to_p = move |q: Pos2| ((q.x - o.x) / z, (q.y - o.y) / z);
        let page_rect = if fit {
            Rect::from_min_size(o, vec2(pw * z, ph * z)).intersect(thumb)
        } else {
            thumb
        };
        render::background(
            &p,
            &render::Background::of(&ready.page),
            page_rect,
            z,
            false,
            &to_s,
            &to_p,
        );
        if let Some(pdf) = &ready.pdf {
            p.image(
                pdf.id(),
                Rect::from_min_max(to_s(0.0, 0.0), to_s(pw, ph)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if ready.elements.is_empty() {
            return true;
        }
        if render::GPU.get().is_none() {
            // No GPU (tests): drawn directly.
            let shapes: Vec<Shape> = ready
                .elements
                .iter()
                .map(|e| render::element_thumb(e, z, &to_s, &p, &ready.textures))
                .collect();
            p.extend(shapes);
            return true;
        }
        // Render the page's elements once into a canonical texture independent of the card rect, then sample it into
        // every card showing this notebook ("Recently opened", main grid, split picker) without reallocating or
        // freeing the GPU texture mid-frame.
        let layer_w = pw;
        let layer_h = if ready.page.endless == Some(true) {
            ph.max(pw * 1.6)
        } else {
            ph
        };
        let layer_z = LAYER_EDGE / layer_w.max(layer_h);
        // Twice the resolution, averaged down when drawn (as the page strip): thin strokes stay whole.
        let ppp = (ctx.pixels_per_point() * 2.0).clamp(1.0, 6.0);
        let size = [
            (layer_w * layer_z * ppp).round().max(1.0) as u32,
            (layer_h * layer_z * ppp).round().max(1.0) as u32,
        ];
        let tex_w = size[0] as f32 / ppp;
        let tex_h = size[1] as f32 / ppp;
        let mut hash = DefaultHasher::new();
        (layer_z.to_bits(), size, ppp.to_bits()).hash(&mut hash);
        let key = hash.finish();
        let frame = ctx.cumulative_frame_nr();
        if ready.drawn_frame != Some((frame, key)) && ready.layer.stale(key) {
            let to_t = move |x: f32, y: f32| pos2(x * layer_z, y * layer_z);
            let shapes: Vec<Shape> = ready
                .elements
                .iter()
                .map(|e| render::element_thumb(e, layer_z, &to_t, &p, &ready.textures))
                .collect();
            ready.layer.draw(
                &ctx,
                size,
                ppp,
                Rect::from_min_size(Pos2::ZERO, vec2(tex_w, tex_h)),
                &shapes,
                eframe::wgpu::FilterMode::Linear,
            );
            ready.drawn_frame = Some((frame, key));
            if ready.layer.redraw_pending() {
                ctx.request_repaint_after(std::time::Duration::from_nanos(1));
            }
        }
        if let Some(texture) = ready.layer.texture() {
            p.image(
                texture,
                Rect::from_min_max(to_s(0.0, 0.0), to_s(tex_w / layer_z, tex_h / layer_z)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        true
    }

    /// Previews still being read and previews ready (tests).
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let count = |ready: bool| {
            self.cards
                .values()
                .filter(|s| match s {
                    State::Waiting => !ready,
                    State::Ready(_) => ready,
                    State::Missing => false,
                })
                .count()
        };
        (count(false), count(true))
    }
}
