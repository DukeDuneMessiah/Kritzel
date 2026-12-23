//! Draw a page (template, elements) - shared by the editor and the library thumbnails.
//! Prototype: belongs in `kritzel-engine` later (ARCHITECTURE.md, section 2).

#[path = "render/chart.rs"]
pub(crate) mod chart;
use crate::ink;
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke};
use kritzel_core::geom;
use kritzel_core::model::Element;
use std::collections::HashMap;

pub type Textures = HashMap<String, Option<egui::TextureHandle>>;

/// GPU access for [`ShapeLayer`], set at startup.
pub static GPU: std::sync::OnceLock<eframe::egui_wgpu::RenderState> = std::sync::OnceLock::new();

/// Finished shapes, drawn once into a texture. A frame then costs only one rectangle regardless of the number of
/// strokes. Without this, every stroke of the notebook runs through the tessellator and the GPU every frame, and the
/// tip lags further behind the pen the fuller the notebook is (docs/stift-latenz/NEXT_STEPS.md).
#[derive(Default)]
pub struct ShapeLayer {
    target: Option<LayerTarget>,
    key: Option<u64>,
    again: bool,
}

struct LayerTarget {
    _texture: eframe::wgpu::Texture,
    view: eframe::wgpu::TextureView,
    id: egui::TextureId,
    size: [u32; 2],
}

impl Drop for LayerTarget {
    fn drop(&mut self) {
        if let Some(gpu) = GPU.get() {
            gpu.renderer.write().free_texture(&self.id);
        }
    }
}

impl ShapeLayer {
    pub fn invalidate(&mut self) {
        self.key = None;
    }

    /// Must it be redrawn? After a change also in the following frame: images and glyphs created in this frame
    /// only reach the GPU at its end.
    pub fn stale(&mut self, key: u64) -> bool {
        let fresh = self.key != Some(key);
        let stale = fresh || self.again;
        self.again = fresh;
        self.key = Some(key);
        stale
    }

    /// Will the texture be drawn again in the next frame (see `stale`)?
    pub fn redraw_pending(&self) -> bool {
        self.again
    }

    pub fn texture(&self) -> Option<egui::TextureId> {
        self.target.as_ref().map(|t| t.id)
    }

    /// Take new confirmed strokes into the existing texture if the
    /// already drawn prefix exactly matches the current sheet and clip.
    /// `shown`: where the texture appears in the window, if it does not lie pixel for pixel on the window (previews).
    /// Otherwise only the area of the new strokes needs redrawing, not the whole window.
    #[allow(clippy::too_many_arguments)]
    pub fn append_ink(
        &mut self,
        previous: u64,
        next: u64,
        ctx: &egui::Context,
        size: [u32; 2],
        pixels_per_point: f32,
        clip: Rect,
        shapes: &[Shape],
        shown: Option<Rect>,
    ) -> bool {
        if self.key != Some(previous)
            || self.again
            || shapes.is_empty()
            || self
                .target
                .as_ref()
                .is_none_or(|target| target.size != size)
        {
            return false;
        }
        self.draw_incremental(
            ctx,
            size,
            pixels_per_point,
            clip,
            shapes,
            eframe::wgpu::FilterMode::Nearest,
            false,
        );
        let changed = shown.unwrap_or_else(|| {
            shapes
                .iter()
                .fold(Rect::NOTHING, |bounds, shape| {
                    bounds.union(shape.visual_bounding_rect())
                })
                .expand(1.0)
                .intersect(clip)
        });
        eframe::egui_wgpu::retained::invalidate(Some(changed));
        self.key = Some(next);
        true
    }

    /// Redraws the shapes. `size` in pixels; the shapes are in points from (0, 0) of the texture.
    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        pixels_per_point: f32,
        clip: Rect,
        shapes: &[Shape],
        filter: eframe::wgpu::FilterMode,
    ) {
        self.draw_incremental(ctx, size, pixels_per_point, clip, shapes, filter, true);
        eframe::egui_wgpu::retained::invalidate(None);
    }

    fn draw_incremental(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        pixels_per_point: f32,
        clip: Rect,
        shapes: &[Shape],
        filter: eframe::wgpu::FilterMode,
        mut clear: bool,
    ) {
        use eframe::{egui_wgpu, wgpu};
        let Some(gpu) = GPU.get() else { return };
        let max = gpu.device.limits().max_texture_dimension_2d;
        if size[0] == 0 || size[1] == 0 || size[0] > max || size[1] > max {
            self.target = None;
            return;
        }
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            clear = true;
            self.target = None;
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("kritzel_ebene"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: gpu.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | if cfg!(test) {
                        wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST
                    } else {
                        wgpu::TextureUsages::empty()
                    },
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let id = gpu
                .renderer
                .write()
                .register_native_texture(&gpu.device, &view, filter);
            self.target = Some(LayerTarget {
                _texture: texture,
                view,
                id,
                size,
            });
        }
        let Some(target) = &self.target else { return };
        let clipped = shapes
            .iter()
            .map(|shape| egui::epaint::ClippedShape::new(clip, shape.clone()))
            .collect();
        let jobs = ctx.tessellate(clipped, pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point,
        };
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kritzel_ebene"),
            });
        let mut renderer = gpu.renderer.write();
        let mut commands =
            renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("kritzel_ebene"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if clear {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, &jobs, &screen);
        }
        commands.push(encoder.finish());
        gpu.queue.submit(commands);
    }
}

/// Live highlighter as its own layer: drawn opaque, then laid over the page with the marker's opacity.
/// That way every spot covers equally, even where the stroke crosses itself, without the expensive per-frame merge
/// of the area.
#[derive(Default)]
pub struct MarkerLayer {
    layer: ShapeLayer,
    /// Area of the previous frame (for redrawing only the changed part of the window).
    bounds: Option<Rect>,
}

impl MarkerLayer {
    /// Redraws `mesh` (opaque, window points) and returns the layer with opacity `alpha` as a shape.
    /// `None` without a GPU: the caller then draws the mesh itself.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        clip: Rect,
        mesh: egui::Mesh,
        alpha: u8,
    ) -> Option<Shape> {
        GPU.get()?;
        let ppp = ctx.pixels_per_point();
        let content = ctx.content_rect().size() * ppp;
        let size = [content.x.round() as u32, content.y.round() as u32];
        let bounds = mesh.calc_bounds().expand(2.0).intersect(clip);
        self.layer.draw_incremental(
            ctx,
            size,
            ppp,
            clip,
            &[Shape::mesh(mesh)],
            eframe::wgpu::FilterMode::Nearest,
            true,
        );
        // The layer lies pixel for pixel on the window: only where the stroke lies now or lay before is new.
        let changed = self.bounds.map_or(bounds, |old| old.union(bounds));
        eframe::egui_wgpu::retained::invalidate(Some(changed));
        self.bounds = Some(bounds);
        let mut image = egui::Mesh::with_texture(self.layer.texture()?);
        image.add_rect_with_uv(
            Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(size[0] as f32 / ppp, size[1] as f32 / ppp),
            ),
            Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
            Color32::from_white_alpha(alpha),
        );
        Some(Shape::mesh(image))
    }

    /// Stroke finished: the next frame starts without an old area.
    pub fn reset(&mut self) {
        self.bounds = None;
    }
}

/// Upload immutable wet-ink sections to the GPU once. The short
/// stroke tail stays normal geometry; after Up the finished page layer draws.
#[derive(Default)]
pub struct WetLayer {
    layer: ShapeLayer,
    key: Option<u64>,
    uploaded: usize,
    head: Option<std::sync::Arc<egui::Mesh>>,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod frame_cost;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod retained_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod wet_gpu_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod write_bench;
impl WetLayer {
    pub fn reset(&mut self) {
        self.key = None;
        self.uploaded = 0;
        self.head = None;
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        clip: Rect,
        stroke_key: u64,
        prefix: &[std::sync::Arc<egui::Mesh>],
    ) -> Option<Shape> {
        use std::hash::{Hash, Hasher};
        if prefix.is_empty() || GPU.get().is_none() {
            return None;
        }
        let ppp = ctx.pixels_per_point();
        let content = ctx.content_rect().size() * ppp;
        let size = [content.x.round() as u32, content.y.round() as u32];
        let mut key = std::collections::hash_map::DefaultHasher::new();
        (
            stroke_key,
            size,
            ppp.to_bits(),
            clip.min.x.to_bits(),
            clip.min.y.to_bits(),
            clip.max.x.to_bits(),
            clip.max.y.to_bits(),
        )
            .hash(&mut key);
        let key = key.finish();
        if self.key != Some(key)
            || self.uploaded > prefix.len()
            || self
                .head
                .as_ref()
                .is_none_or(|head| !std::sync::Arc::ptr_eq(head, &prefix[0]))
        {
            self.reset();
            self.key = Some(key);
            self.head = Some(prefix[0].clone());
        }
        if self.uploaded < prefix.len() {
            let shapes: Vec<_> = prefix[self.uploaded..]
                .iter()
                .cloned()
                .map(Shape::Mesh)
                .collect();
            self.layer.draw_incremental(
                ctx,
                size,
                ppp,
                clip,
                &shapes,
                eframe::wgpu::FilterMode::Nearest,
                self.uploaded == 0,
            );
            // This layer lies pixel for pixel on the window: only the new sections changed.
            eframe::egui_wgpu::retained::invalidate((self.uploaded > 0).then(|| {
                shapes
                    .iter()
                    .fold(Rect::NOTHING, |bounds, shape| {
                        bounds.union(shape.visual_bounding_rect())
                    })
                    .intersect(clip)
            }));
            self.layer.texture()?;
            self.uploaded = prefix.len();
        }
        let mut image = egui::Mesh::with_texture(self.layer.texture()?);
        image.add_rect_with_uv(
            Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(size[0] as f32 / ppp, size[1] as f32 / ppp),
            ),
            Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        Some(Shape::mesh(image))
    }
}

/// Background of a paper page: template, spacing, page size and paper color.
#[derive(Clone, Copy, Debug)]
pub struct Background<'a> {
    pub tpl: &'a str,
    /// Spacing in points (0 = template default).
    pub spacing: f32,
    /// Page size in points; the new templates (`kritzel_core::paper`) align their pattern to it.
    pub size: [f32; 2],
    /// Paper color 0xRRGGBB, `None` = white. Line colors adapt to it.
    pub paper: Option<u32>,
}

impl<'a> Background<'a> {
    /// Background of a paper page as stored in `doc.json`.
    pub fn of(page: &'a kritzel_core::model::PageRef) -> Self {
        Background {
            tpl: &page.tpl,
            spacing: kritzel_core::page_template::spacing(page) as f32,
            size: [page.w as f32, page.h as f32],
            paper: kritzel_core::page_template::paper(page),
        }
    }

    /// Endless canvas: only the four older templates, without spacing.
    pub fn endless(tpl: &'a str, paper: Option<u32>) -> Self {
        Background {
            tpl,
            spacing: 0.0,
            size: [0.0, 0.0],
            paper,
        }
    }
}

/// Draw the background template. LINED and GRID like `drawTemplate` in `render.ts` (light on dark paper), DOTS with
/// small light dots, all other templates from `kritzel_core::paper` (cached per format, per frame only the
/// visible part). Zoomed out, lines and dots fade like the page's 100 % picture scaled down, and dots too small to
/// see are left out (bug report 2026-12-11: 6 mm dots at 26 % showed as clusters).
pub fn background(
    painter: &egui::Painter,
    bg: &Background,
    page: Rect,
    zoom: f32,
    endless: bool,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    to_page: &impl Fn(Pos2) -> (f32, f32),
) {
    background_with(painter, bg, page, zoom, endless, true, to_screen, to_page);
}

/// Like [`background`] for a template sample (paper picker): lines and dots stay visible at any size, so the
/// template can be recognized on a small sheet.
pub fn background_sample(
    painter: &egui::Painter,
    bg: &Background,
    page: Rect,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    to_page: &impl Fn(Pos2) -> (f32, f32),
) {
    background_with(painter, bg, page, zoom, false, false, to_screen, to_page);
}

/// Stroke of a paper line `width` page points wide: at least 0.5 screen points, and zoomed out (with `fade`) lighter
/// instead of relatively thicker (`ink_geometry::zoomed_out`).
fn paper_line(width: f32, zoom: f32, color: Color32, fade: bool) -> Stroke {
    if !fade {
        return Stroke::new((width * zoom).max(0.5), color);
    }
    let (half, alpha) = kritzel_core::ink_geometry::zoomed_out(width * zoom / 2.0, zoom, 0.25, 0.0);
    Stroke::new(half * 2.0, color.gamma_multiply(alpha))
}

#[allow(clippy::too_many_arguments)]
fn background_with(
    painter: &egui::Painter,
    bg: &Background,
    page: Rect,
    zoom: f32,
    endless: bool,
    fade: bool,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    to_page: &impl Fn(Pos2) -> (f32, f32),
) {
    // Outside this expanded clip even the anti-aliased edge of a dot or
    // rule is invisible. Keep full endpoints on visible lines.
    let padding = (1.1 * zoom).max(0.5) + 4.0 / painter.ctx().pixels_per_point();
    let visible = page.intersect(painter.clip_rect().expand(padding));
    if !visible.is_positive() {
        return;
    }
    if !kritzel_core::paper::legacy(bg.tpl) {
        if !endless {
            paper_style(painter, bg, visible, zoom, fade, to_screen, to_page);
        }
        return;
    }
    let line = paper_line(
        0.6,
        zoom,
        if kritzel_core::endless::dark_paper(bg.paper) {
            Color32::from_white_alpha(44)
        } else {
            Color32::from_rgb(196, 208, 222)
        },
        fade,
    );
    let (l, t) = to_page(page.min);
    let (r, b) = to_page(page.max);
    let (vl, vt) = to_page(visible.min);
    let (vr, vb) = to_page(visible.max);
    let step = if bg.spacing > 0.0 {
        bg.spacing.max(2.0)
    } else if bg.tpl == "LINED" {
        28.0
    } else {
        20.0
    };
    let from = |v: f32, base: f32| ((v - base) / step).floor() * step + base;
    match bg.tpl {
        "LINED" => {
            let first = if endless {
                from(t, 8.0)
            } else {
                2.0 * step + 8.0
            };
            let mut y = first.max(from(vt, 8.0));
            let last = if endless { b } else { b - 20.0 };
            while y < last && y <= vb {
                painter.line_segment([to_screen(l, y), to_screen(r, y)], line);
                y += step;
            }
            if !endless {
                painter.line_segment(
                    [to_screen(64.0, t), to_screen(64.0, b)],
                    paper_line(0.6, zoom, Color32::from_rgb(230, 160, 160), fade),
                );
            }
        }
        "GRID" => {
            let mut x = (from(l, 0.0) + step).max(from(vl, 0.0));
            while x < r && x <= vr {
                painter.line_segment([to_screen(x, t), to_screen(x, b)], line);
                x += step;
            }
            let mut y = (from(t, 0.0) + step).max(from(vt, 0.0));
            while y < b && y <= vb {
                painter.line_segment([to_screen(l, y), to_screen(r, y)], line);
                y += step;
            }
        }
        "DOTS" => {
            // Small, soft, light gray dots like in GoodNotes (user request, 2026-11-12, `paper::dot_radius`).
            let color =
                paper_color(kritzel_core::paper::colors(bg.paper.unwrap_or(0xFF_FFFF)).line);
            let radius = kritzel_core::paper::dot_radius(f64::from(step)) as f32 * zoom;
            cached_dots(
                painter,
                bg,
                zoom,
                fade,
                to_screen(0.0, 0.0),
                visible,
                |dots| {
                    let mut y = (from(t, 0.0) + step).max(from(vt, 0.0));
                    let first_x = (from(l, 0.0) + step).max(from(vl, 0.0));
                    while y < b - 10.0 && y <= vb {
                        let mut x = first_x;
                        while x < r - 10.0 && x <= vr {
                            dots.add(to_screen(x, y), radius, color);
                            x += step;
                        }
                        y += step;
                    }
                },
            );
        }
        _ => {}
    }
}

fn paper_color(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Many small dots as one mesh with a soft edge of half a screen pixel (like GoodNotes). Small dots
/// (radius under 2 screen pixels) are a square with a fringe (8 vertices), larger ones an octagon with a fringe (17
/// vertices). At least 1.1 screen pixels radius so the dots do not flicker.
///
/// Zoomed out (`fade`, the zoom below 1) a dot at the minimum radius keeps the share of the page it covers at 100 %:
/// it gets lighter with the square of the zoom, and is left out once it would be barely visible (6 mm dots below
/// about a third). Before, dense dots were thinned to one per 6-point cell, which against the dot spacing formed a
/// pattern of clusters (bug report 2026-12-11). Template samples (no `fade`) keep that thinning.
struct DotBatch {
    mesh: egui::Mesh,
    ppp: f32,
    fade: Option<f32>,
    thin: std::collections::HashSet<(i32, i32)>,
}

/// Dots fainter than this (fraction of their color) are left out when zoomed out.
const FAINTEST_DOT: f32 = 0.1;

impl DotBatch {
    fn new(painter: &egui::Painter, zoom: f32, fade: bool) -> Self {
        DotBatch {
            mesh: egui::Mesh::default(),
            ppp: painter.ctx().pixels_per_point().max(0.5),
            fade: (fade && zoom > 0.0 && zoom < 1.0).then_some(zoom),
            thin: Default::default(),
        }
    }

    /// Opacity of a dot of `radius` screen points when zoomed out, `None` if it is left out.
    fn faded(&self, radius: f32) -> Option<f32> {
        let min = 1.1 / self.ppp;
        let Some(zoom) = self.fade.filter(|_| radius < min) else {
            return Some(1.0);
        };
        // Radius drawn at 100 %, scaled to this zoom, as a share of the area drawn now.
        let scaled = (radius / zoom).max(min) * zoom;
        let alpha = (scaled / min).powi(2).min(1.0);
        (alpha >= FAINTEST_DOT).then_some(alpha)
    }

    fn add(&mut self, at: Pos2, radius: f32, color: Color32) {
        let color = if self.fade.is_some() {
            match self.faded(radius) {
                Some(alpha) => color.gamma_multiply(alpha),
                None => return,
            }
        } else {
            if radius < 0.35 {
                let cell = ((at.x / 6.0).floor() as i32, (at.y / 6.0).floor() as i32);
                if !self.thin.insert(cell) {
                    return;
                }
            }
            color
        };
        let feather = 0.5 / self.ppp;
        let r = radius.max(1.1 / self.ppp);
        let (inner, outer) = ((r - feather).max(0.0), r + feather);
        let base = self.mesh.vertices.len() as u32;
        if r * self.ppp < 2.0 {
            // Square with a fringe: 4 opaque, 4 transparent vertices.
            const DIRS: [(f32, f32); 4] = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
            // Same area as the circle (side √π · r), so the gray value is right.
            let k = 0.886;
            for (dx, dy) in DIRS {
                self.mesh
                    .colored_vertex(at + egui::vec2(dx, dy) * inner * k, color);
            }
            for (dx, dy) in DIRS {
                self.mesh
                    .colored_vertex(at + egui::vec2(dx, dy) * outer * k, Color32::TRANSPARENT);
            }
            self.mesh.indices.extend(QUAD_DOT.iter().map(|i| base + i));
            return;
        }
        self.mesh.colored_vertex(at, color);
        const DIRS: [(f32, f32); 8] = [
            (1.0, 0.0),
            (0.707_106_77, 0.707_106_77),
            (0.0, 1.0),
            (-0.707_106_77, 0.707_106_77),
            (-1.0, 0.0),
            (-0.707_106_77, -0.707_106_77),
            (0.0, -1.0),
            (0.707_106_77, -0.707_106_77),
        ];
        for (dx, dy) in DIRS {
            self.mesh
                .colored_vertex(at + egui::vec2(dx, dy) * inner, color);
            self.mesh
                .colored_vertex(at + egui::vec2(dx, dy) * outer, Color32::TRANSPARENT);
        }
        for i in 0..8u32 {
            let j = (i + 1) % 8;
            let (a_in, a_out) = (base + 1 + 2 * i, base + 2 + 2 * i);
            let (b_in, b_out) = (base + 1 + 2 * j, base + 2 + 2 * j);
            self.mesh.add_triangle(base, a_in, b_in);
            self.mesh.add_triangle(a_in, a_out, b_out);
            self.mesh.add_triangle(a_in, b_out, b_in);
        }
    }

    fn finish(self) -> std::sync::Arc<egui::Mesh> {
        std::sync::Arc::new(self.mesh)
    }
}

/// Triangles of a small dot: square 0-3, fringe 4-7.
const QUAD_DOT: [u32; 30] = [
    0, 1, 2, 0, 2, 3, // core
    0, 4, 5, 0, 5, 1, // fringe bottom
    1, 5, 6, 1, 6, 2, // fringe left
    2, 6, 7, 2, 7, 3, // fringe top
    3, 7, 4, 3, 4, 0, // fringe right
];

/// Key for finished dot meshes: everything that determines position and appearance (template, format, spacing, color,
/// zoom, position of the page on screen, visible area, pixels per point). While writing the view stands still, so
/// every frame reuses the finished mesh (measurement 2026-11-12: dot grid previously 1.8 ms per frame).
type DotKey = (String, [u32; 13]);

thread_local! {
    static DOT_MESHES: std::cell::RefCell<Vec<(DotKey, std::sync::Arc<egui::Mesh>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Finished dot mesh from the cache or newly from `build`, then drawn.
fn cached_dots(
    painter: &egui::Painter,
    bg: &Background,
    zoom: f32,
    fade: bool,
    origin: Pos2,
    visible: Rect,
    build: impl FnOnce(&mut DotBatch),
) {
    let key: DotKey = (
        bg.tpl.to_owned(),
        [
            bg.size[0].to_bits(),
            bg.size[1].to_bits(),
            bg.spacing.to_bits(),
            zoom.to_bits(),
            origin.x.to_bits(),
            origin.y.to_bits(),
            visible.min.x.to_bits(),
            visible.min.y.to_bits(),
            visible.max.x.to_bits(),
            visible.max.y.to_bits(),
            bg.paper.unwrap_or(0xFF_FFFF),
            painter.ctx().pixels_per_point().to_bits(),
            u32::from(fade),
        ],
    );
    let mesh = DOT_MESHES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            let hit = cache.remove(i);
            let mesh = hit.1.clone();
            cache.push(hit);
            return mesh;
        }
        let mut dots = DotBatch::new(painter, zoom, fade);
        build(&mut dots);
        let mesh = dots.finish();
        if cache.len() >= 12 {
            cache.remove(0);
        }
        cache.push((key, mesh.clone()));
        mesh
    });
    if !mesh.is_empty() {
        painter.add(Shape::Mesh(mesh));
    }
}

thread_local! {
    /// Computed patterns per (template, width, height, spacing). A few entries suffice: notebook pages usually have one
    /// format, plus the picker's thumbnails.
    static PAPER_MARKS: std::cell::RefCell<Vec<(PaperKey, std::rc::Rc<Vec<kritzel_core::paper::Mark>>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

type PaperKey = (String, u32, u32, u32);

fn paper_marks(bg: &Background) -> std::rc::Rc<Vec<kritzel_core::paper::Mark>> {
    let key: PaperKey = (
        bg.tpl.to_owned(),
        bg.size[0].to_bits(),
        bg.size[1].to_bits(),
        bg.spacing.to_bits(),
    );
    PAPER_MARKS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            let hit = cache.remove(i);
            let marks = hit.1.clone();
            cache.push(hit);
            return marks;
        }
        let marks = std::rc::Rc::new(
            kritzel_core::paper::marks(
                bg.tpl,
                f64::from(bg.size[0]),
                f64::from(bg.size[1]),
                f64::from(bg.spacing),
            )
            .unwrap_or_default(),
        );
        if cache.len() >= 40 {
            cache.remove(0);
        }
        cache.push((key, marks.clone()));
        marks
    })
}

/// Template from `kritzel_core::paper`: only the visible part, 1 mm lines only from 4 px spacing.
fn paper_style(
    painter: &egui::Painter,
    bg: &Background,
    visible: Rect,
    zoom: f32,
    fade: bool,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    to_page: &impl Fn(Pos2) -> (f32, f32),
) {
    use kritzel_core::paper::{self, Mark};
    let marks = paper_marks(bg);
    if marks.is_empty() {
        return;
    }
    let colors = paper::colors_for(bg.tpl, bg.paper.unwrap_or(0xFF_FFFF));
    let color = |role| paper_color(colors.of(role));
    let (vl, vt) = to_page(visible.min);
    let (vr, vb) = to_page(visible.max);
    let view = [f64::from(vl), f64::from(vt), f64::from(vr), f64::from(vb)];
    let fine = paper::PT_PER_MM as f32 * zoom >= 4.0;
    let at = |p: [f64; 2]| to_screen(p[0] as f32, p[1] as f32);
    let mut has_dots = false;
    for mark in paper::visible(&marks, view) {
        match *mark {
            Mark::Line {
                a,
                b,
                role,
                width,
                dash,
                fine: is_fine,
            } => {
                if is_fine && !fine {
                    continue;
                }
                let stroke = paper_line(width as f32, zoom, color(role), fade);
                match dash {
                    Some(d) if d[0] as f32 * zoom >= 1.5 => {
                        painter.extend(Shape::dashed_line(
                            &[at(a), at(b)],
                            stroke,
                            d[0] as f32 * zoom,
                            d[1] as f32 * zoom,
                        ));
                    }
                    _ => {
                        painter.line_segment([at(a), at(b)], stroke);
                    }
                }
            }
            Mark::Dot { .. } => has_dots = true,
            Mark::Rect {
                min,
                size,
                role,
                width,
            } => {
                let rect = Rect::from_min_max(at(min), at([min[0] + size[0], min[1] + size[1]]));
                painter.rect_stroke(
                    rect,
                    CornerRadius::ZERO,
                    paper_line(width as f32, zoom, color(role), fade),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
    if has_dots {
        cached_dots(
            painter,
            bg,
            zoom,
            fade,
            to_screen(0.0, 0.0),
            visible,
            |dots| {
                for mark in paper::visible(&marks, view) {
                    if let Mark::Dot { at: p, r, role } = *mark {
                        dots.add(at(p), r as f32 * zoom, color(role));
                    }
                }
            },
        );
    }
}

/// Does the rendering contain text galleys? These are only valid until egui clears the font atlas and must not
/// be kept across several frames.
pub fn has_galleys(e: &Element) -> bool {
    match e {
        Element::Text(_) | Element::Comment(_) => true,
        // The value of an angle is text.
        Element::Shape(s) => s.k == kritzel_core::angle_shape::KIND,
        _ => false,
    }
}

/// Rendering of a stored element.
/// Like [`element`] for thumbnails: strokes without the minimum width of the screen stroke.
pub fn element_thumb(
    e: &Element,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    painter: &egui::Painter,
    textures: &Textures,
) -> Shape {
    match e {
        Element::Stroke(s) => {
            let kind = ink::dash_kind(s.d);
            if kind != 0 && s.pen != "HIGHLIGHTER" {
                Shape::mesh(ink::dashed_stroke_mesh(
                    &s.p, &s.pen, s.c, s.w, kind, zoom, to_screen, 0.1, 0.3,
                ))
            } else {
                Shape::mesh(ink::stroke_mesh_min(
                    &s.p, &s.pen, s.c, s.w, zoom, to_screen, 0.1, 0.3,
                ))
            }
        }
        _ => element(e, zoom, to_screen, painter, textures),
    }
}

/// A polyline between two corners with its cumulative lengths.
struct Piece {
    pts: Vec<Pos2>,
    cum: Vec<f32>,
    len: f32,
}

impl Piece {
    fn new(pts: &[Pos2]) -> Self {
        let mut cum = vec![0.0];
        for pair in pts.windows(2) {
            cum.push(cum.last().copied().unwrap_or(0.0) + (pair[1] - pair[0]).length());
        }
        let len = cum.last().copied().unwrap_or(0.0);
        Piece {
            pts: pts.to_vec(),
            cum,
            len,
        }
    }

    /// The part of the polyline between the distances `a` and `b`.
    fn sub(&self, a: f32, b: f32) -> Vec<Pos2> {
        let at = |d: f32| {
            let i = self
                .cum
                .partition_point(|c| *c <= d)
                .saturating_sub(1)
                .min(self.pts.len() - 2);
            let t = ((d - self.cum[i]) / (self.cum[i + 1] - self.cum[i])).clamp(0.0, 1.0);
            (i, self.pts[i] + (self.pts[i + 1] - self.pts[i]) * t)
        };
        let (ia, pa) = at(a.clamp(0.0, self.len));
        let (ib, pb) = at(b.clamp(0.0, self.len));
        let mut v = vec![pa];
        v.extend((ia + 1..=ib).map(|i| self.pts[i]));
        v.push(pb);
        v
    }
}

/// Turn at `b` coming from `a` and going to `c` sharper than about 35°?
fn is_corner(a: Pos2, b: Pos2, c: Pos2) -> bool {
    let (u, v) = ((b - a).normalized(), (c - b).normalized());
    u.dot(v) < 0.82
}

/// Which inner vertices are corners. A sharp vertex turns by more than about 35° at once; a rounded corner (rectangles
/// with `roundCorners`) turns just as much, but spread over several close vertices, and counts once, at its middle.
fn corner_flags(pts: &[Pos2], zoom: f32) -> Vec<bool> {
    let n = pts.len();
    let mut flags = vec![false; n];
    // Vertices closer together than this belong to the same rounded corner; the whole bend must stay this short.
    let reach = 8.0 * zoom.max(0.05);
    let turn = |i: usize| {
        let (u, v) = (pts[i] - pts[i - 1], pts[i + 1] - pts[i]);
        (u.x * v.y - u.y * v.x).atan2(u.dot(v))
    };
    let small = 3_f32.to_radians();
    let mut i = 1;
    while i + 1 < n {
        if turn(i).abs() < small {
            i += 1;
            continue;
        }
        let start = i;
        let mut total = turn(i);
        i += 1;
        while i + 1 < n && turn(i).abs() >= small && pts[i].distance(pts[i - 1]) <= reach / 3.0 {
            total += turn(i);
            i += 1;
        }
        let end = i - 1;
        let length: f32 = (start..end).map(|k| pts[k].distance(pts[k + 1])).sum();
        let bend = if start == end {
            total.abs() >= 35_f32.to_radians()
        } else {
            total.abs() >= 40_f32.to_radians() && length <= reach
        };
        if bend {
            let mut walked = 0.0;
            let middle = (start..=end)
                .find(|k| {
                    walked += turn(*k).abs();
                    walked >= total.abs() / 2.0
                })
                .unwrap_or(start);
            flags[middle] = true;
        }
    }
    flags
}

/// Lay marks of the lengths `marks` (cycled) with the gap `gap` between them as `gap mark gap … mark gap` into `room`:
/// as many as fit best, the whole pattern stretched to end exactly at both ends. Returns (start, end) pairs.
fn fit_between(room: f32, marks: &[f32], gap: f32) -> Vec<(f32, f32)> {
    let mut best = (0usize, gap);
    let mut total = gap;
    let mut k = 0usize;
    while total < room * 1.5 + gap && k < 20_000 {
        k += 1;
        total += marks[(k - 1) % marks.len()] + gap;
        if (total - room).abs() < (best.1 - room).abs() {
            best = (k, total);
        }
    }
    let scale = room / best.1;
    let mut at = gap * scale;
    (0..best.0)
        .map(|i| {
            let len = marks[i % marks.len()] * scale;
            let span = (at, at + len);
            at += len + gap * scale;
            span
        })
        .collect()
}

/// Split a shape polyline into its solid/dashed/dotted marks (each mark is a polyline; zero-length marks are dots).
fn dash_marks(points: Vec<Pos2>, kind: i64, width: f32, zoom: f32) -> Vec<Vec<Pos2>> {
    if kind == 0 || points.len() < 2 {
        return vec![points];
    }
    let pattern: Vec<f32> = ink::dash_pattern(kind, width)
        .iter()
        .map(|v| (v * zoom).max(0.5))
        .collect();
    // Dots are marks of length 0, drawn as round discs of the stroke width (not as short square dashes).
    let (marks, gap): (Vec<f32>, f32) = match kind {
        1 => (vec![pattern[0]], pattern[1]),
        2 => (vec![0.0], pattern[1]),
        _ => (vec![pattern[0], 0.0], pattern[1]),
    };
    let mut pts: Vec<Pos2> = Vec::with_capacity(points.len());
    for p in &points {
        if pts.last().is_none_or(|q| q.distance(*p) > 1e-3) {
            pts.push(*p);
        }
    }
    if pts.len() < 2 {
        return vec![points];
    }
    let mut n = pts.len();
    let closed = n > 2 && pts[0].distance(pts[n - 1]) < 1e-3;
    let mut flags = corner_flags(&pts, zoom);
    let mut start_is_corner = false;
    if closed {
        start_is_corner = is_corner(pts[n - 2], pts[0], pts[1]);
        if !start_is_corner && let Some(c) = (1..n - 1).find(|i| flags[*i]) {
            // Begin at a corner, so the wrap-around is a corner like the others.
            let mut rotated: Vec<Pos2> = pts[c..n - 1].to_vec();
            rotated.extend_from_slice(&pts[..=c]);
            pts = rotated;
            n = pts.len();
            flags = corner_flags(&pts, zoom);
            start_is_corner = true;
        }
    }
    let mut out = Vec::new();
    // Smooth closed outline (ellipse): marks around the loop, no corner at all.
    if closed && !start_is_corner {
        let piece = Piece::new(&pts);
        let mut best = (2 * marks.len(), 0.0f32);
        let mut total = 0.0;
        let step = marks.len();
        let mut k = 0usize;
        while total < piece.len * 1.5 + gap && k < 20_000 {
            for i in 0..step {
                total += marks[(k + i) % marks.len()] + gap;
            }
            k += step;
            // At least two marks, so a small ring never becomes one arc with one gap.
            if k >= 2 * step
                && (best.1 == 0.0 || (total - piece.len).abs() < (best.1 - piece.len).abs())
            {
                best = (k, total);
            }
        }
        let scale = piece.len / best.1.max(1e-3);
        let mut at = 0.0;
        for i in 0..best.0 {
            let len = marks[i % marks.len()] * scale;
            out.push(piece.sub(at, at + len));
            at += (marks[i % marks.len()] + gap) * scale;
        }
        return out;
    }
    let mut cuts = vec![0usize];
    cuts.extend((1..n - 1).filter(|i| flags[*i]));
    cuts.push(n - 1);
    let pieces: Vec<Piece> = cuts
        .windows(2)
        .map(|w| Piece::new(&pts[w[0]..=w[1]]))
        .collect();
    // Half a mark on each side of a corner; a free end of an open outline starts with a whole mark.
    let half = marks[0] / 2.0;
    let mut head: Vec<f32> = pieces
        .iter()
        .enumerate()
        .map(|(j, p)| {
            let h = if closed || j > 0 { half } else { marks[0] };
            h.min(p.len / 2.0)
        })
        .collect();
    let mut tail: Vec<f32> = pieces
        .iter()
        .enumerate()
        .map(|(j, p)| {
            let h = if j + 1 < pieces.len() || closed {
                half
            } else {
                marks[0]
            };
            h.min(p.len / 2.0)
        })
        .collect();
    // A short side must still show a gap: the end marks give way instead of closing it up to a solid line.
    let stroke_w = (width * zoom).max(0.5);
    let min_gap = gap * 0.6;
    for (j, piece) in pieces.iter().enumerate() {
        if piece.len - head[j] - tail[j] < min_gap {
            let room = (piece.len - min_gap) / 2.0;
            if room >= stroke_w * 0.75 {
                head[j] = head[j].min(room);
                tail[j] = tail[j].min(room);
            }
        }
    }
    for (j, piece) in pieces.iter().enumerate() {
        let (a, b) = (head[j], piece.len - tail[j]);
        for (from, to) in fit_between(b - a, &marks, gap) {
            out.push(piece.sub(a + from, a + to));
        }
        // The mark at the end of this piece: around the corner with the next one, or alone at a free end.
        let next = (j + 1 < pieces.len())
            .then_some(j + 1)
            .or(closed.then_some(0));
        let mut cap = piece.sub(piece.len - tail[j], piece.len);
        if let Some(q) = next {
            cap.extend(pieces[q].sub(0.0, head[q]).into_iter().skip(1));
        }
        out.push(cap);
        if j == 0 && !closed {
            out.push(piece.sub(0.0, head[0]));
        }
    }
    out
}

/// Polyline of a shape, with the chosen line style (1 dashed, 2 dotted, 3 dash-dot) using a pattern like Android.
///
/// Rendered with soft-edged dots, round end caps and round corner joins (`ink::polyline_mesh`), matching freehand
/// ink, so open lines do not end flat and acute polygon vertices do not spike.
fn stroke_lines(points: Vec<Pos2>, stroke: Stroke, kind: i64, width: f32, zoom: f32) -> Vec<Shape> {
    let radius = (stroke.width / 2.0).max(0.5);
    // Zoomed out, thin outlines get lighter instead of thicker, like freehand strokes (`ink_geometry::zoomed_out`).
    let stroke = if zoom < 1.0 {
        let (half, alpha) = kritzel_core::ink_geometry::zoomed_out(
            width * zoom / 2.0,
            zoom,
            0.35,
            kritzel_core::ink_geometry::FEATHER,
        );
        Stroke::new(half * 2.0, stroke.color.gamma_multiply(alpha))
    } else {
        stroke
    };
    dash_marks(points, kind, width, zoom)
        .into_iter()
        .filter(|v| !v.is_empty())
        .map(|v| {
            let length: f32 = v.windows(2).map(|w| (w[1] - w[0]).length()).sum();
            if length < 1e-3 && kind == 0 {
                Shape::circle_filled(v[0], radius, stroke.color)
            } else {
                Shape::mesh(ink::polyline_mesh(&v, stroke.width, stroke.color, zoom))
            }
        })
        .collect()
}

#[cfg(test)]
mod dash_fit_tests {
    use super::*;

    fn line_marks(points: Vec<Pos2>, kind: i64, width: f32, zoom: f32) -> Vec<Vec<Pos2>> {
        dash_marks(points, kind, width, zoom)
            .into_iter()
            .filter(|v| v.windows(2).map(|w| (w[1] - w[0]).length()).sum::<f32>() >= 1e-3)
            .collect()
    }

    #[test]
    fn a_dashed_rectangle_has_a_closed_mark_around_every_corner() {
        let (a, b, c, d) = (
            Pos2::new(0.0, 0.0),
            Pos2::new(200.0, 0.0),
            Pos2::new(200.0, 120.0),
            Pos2::new(0.0, 120.0),
        );
        let lines = line_marks(vec![a, b, c, d, a], 1, 2.0, 1.0);
        for corner in [a, b, c, d] {
            assert!(
                lines
                    .iter()
                    .any(|l| l.len() >= 3 && l.iter().any(|p| p.distance(corner) < 1e-3)),
                "corner {corner:?} is not covered by one bent mark"
            );
        }
        // Everything stays on the outline.
        for p in lines.iter().flatten() {
            let on_edge = p.x.abs() < 1e-3
                || (p.x - 200.0).abs() < 1e-3
                || p.y.abs() < 1e-3
                || (p.y - 120.0).abs() < 1e-3;
            assert!(on_edge, "{p:?} is off the outline");
        }
    }

    /// User report 2026-12-02: a dashed rectangle with rounded corners (what shape hold makes) had a mark around some
    /// corners and a gap at others, because the bend is spread over several close vertices.
    #[test]
    fn a_dashed_rounded_rectangle_has_a_bent_mark_at_every_corner() {
        let rect = kritzel_core::shapes::shape_from_drag(
            "RECT",
            (10.0, 10.0),
            (420.0, 300.0),
            "r",
            "BALLPOINT",
            -1,
            2.0,
        )
        .unwrap();
        let Element::Shape(mut rect) = rect else {
            panic!("shape expected")
        };
        rect.extra.insert("roundCorners".into(), true.into());
        let pts: Vec<Pos2> = geom::shape_outline(&rect)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|q| Pos2::new(q[0] as f32, q[1] as f32))
            .collect();
        assert!(pts.len() > 20, "rounded: {}", pts.len());
        let lines = line_marks(pts, 1, 2.0, 1.0);
        for corner in [(10.0, 10.0), (420.0, 10.0), (420.0, 300.0), (10.0, 300.0)] {
            let near = |p: &Pos2| (p.x - corner.0).abs() < 5.0 && (p.y - corner.1).abs() < 5.0;
            assert!(
                lines.iter().any(|l| {
                    l.iter().any(near)
                        && l.iter()
                            .any(|p| (p.x - corner.0).abs() > 3.0 && (p.y - corner.1).abs() < 1.0)
                        && l.iter()
                            .any(|p| (p.y - corner.1).abs() > 3.0 && (p.x - corner.0).abs() < 1.0)
                }),
                "no mark bends around the corner {corner:?}"
            );
        }
    }

    #[test]
    fn held_dotted_shapes_match_the_soft_width_of_dotted_ink_at_every_zoom() {
        for (width, zoom) in [(3.0, 1.0), (3.0, 0.75), (1.0, 0.5), (0.5, 0.25)] {
            let ink = ink::dashed_stroke_mesh(
                &[0., 0., 0.5, 100., 0., 0.5],
                "BALLPOINT",
                0xFF_000000,
                f64::from(width),
                2,
                zoom,
                |x, y| Pos2::new(x * zoom, y * zoom),
                0.35,
                kritzel_core::ink_geometry::FEATHER,
            );
            let ink_radius = ink
                .vertices
                .iter()
                .map(|v| v.pos.y.abs())
                .fold(0., f32::max);
            let ink_alpha = ink.vertices.iter().map(|v| v.color.a()).max().unwrap();
            let marks = stroke_lines(
                vec![Pos2::ZERO, Pos2::new(100.0 * zoom, 0.0)],
                Stroke::new((width * zoom).max(0.5), Color32::BLACK),
                2,
                width,
                zoom,
            );
            assert!(marks.len() > 2);
            for mark in marks {
                let Shape::Mesh(mesh) = mark else {
                    panic!("dotted shapes should have the same feather as dotted ink");
                };
                let radius = mesh
                    .vertices
                    .iter()
                    .map(|v| v.pos.y.abs())
                    .fold(0., f32::max);
                assert!(
                    (radius - ink_radius).abs() < 0.03,
                    "width {width}, zoom {zoom}"
                );
                assert_eq!(
                    mesh.vertices.iter().map(|v| v.color.a()).max(),
                    Some(ink_alpha)
                );
            }
        }
    }

    #[test]
    fn a_short_dashed_line_still_shows_its_gap_and_a_small_ring_has_several_arcs() {
        // Dash 12, gap 6.2 at width 2: the whole line is hardly longer than two dashes.
        let lines = line_marks(vec![Pos2::new(0.0, 0.0), Pos2::new(28.0, 0.0)], 1, 2.0, 1.0);
        assert!(lines.len() >= 2, "a gap must remain: {lines:?}");
        let ring: Vec<Pos2> = (0..=48)
            .map(|i| {
                let t = i as f32 / 48.0 * std::f32::consts::TAU;
                Pos2::new(20.0 * t.cos(), 20.0 * t.sin())
            })
            .collect();
        assert!(line_marks(ring, 1, 2.0, 1.0).len() >= 4);
    }

    #[test]
    fn a_dashed_ellipse_and_an_open_line_still_break_into_marks() {
        let ring: Vec<Pos2> = (0..=64)
            .map(|i| {
                let t = i as f32 / 64.0 * std::f32::consts::TAU;
                Pos2::new(100.0 + 80.0 * t.cos(), 100.0 + 50.0 * t.sin())
            })
            .collect();
        assert!(line_marks(ring, 1, 2.0, 1.0).len() > 10);
        let lines = line_marks(
            vec![Pos2::new(0.0, 0.0), Pos2::new(150.0, 0.0)],
            3,
            2.0,
            1.0,
        );
        assert!(lines.len() > 3);
        let first = lines.iter().flatten().map(|p| p.x).fold(f32::MAX, f32::min);
        let last = lines.iter().flatten().map(|p| p.x).fold(f32::MIN, f32::max);
        assert!(
            first.abs() < 1e-3 && (last - 150.0).abs() < 1e-3,
            "ends with a mark"
        );
    }
}

/// A highlighter that merges with overlapping ones ("gleich"): strokes and unfilled shapes with the merge flag.
pub fn is_merge_marker(e: &Element) -> bool {
    match e {
        Element::Stroke(s) => s.pen == "HIGHLIGHTER" && kritzel_core::marker::merges(&s.extra),
        Element::Shape(s) => {
            s.pen == "HIGHLIGHTER" && s.f.is_none() && kritzel_core::marker::merges(&s.extra)
        }
        _ => false,
    }
}

/// The same marker as [`element`], but opaque: it is drawn into its own layer and laid over the page with the marker
/// opacity, so where several overlap the area is as strong as a single one.
pub fn opaque_marker(
    e: &Element,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
) -> Option<Shape> {
    match e {
        Element::Stroke(s) => Some(Shape::mesh(
            ink::marker_mesh_opaque(&s.p, s.c, s.w, zoom, to_screen, &[]).0,
        )),
        Element::Shape(s) => {
            let mut mesh = match geom::visible_paths(s).or_else(|| geom::paths_of(s)) {
                Some(paths) => ink::marker_paths_mesh(&paths, s.c, s.w, zoom, to_screen),
                None => ink::marker_mesh(
                    &geom::shape_outline_at_scale(s, f64::from(zoom)),
                    s.c,
                    s.w,
                    zoom,
                    to_screen,
                    &[],
                ),
            };
            // Vertex colors carry the marker opacity times the soft edge: scale back to opaque times the soft edge.
            let full = ink::color(s.c, "HIGHLIGHTER");
            let [r, g, b, a] = full.to_srgba_unmultiplied();
            let opaque = Color32::from_rgb(r, g, b);
            for v in &mut mesh.vertices {
                let edge = if a == 0 {
                    0.0
                } else {
                    (v.color.a() as f32 / a as f32).min(1.0)
                };
                v.color = opaque.gamma_multiply(edge);
            }
            Some(Shape::mesh(mesh))
        }
        _ => None,
    }
}

/// Terminal symbols and direction arrows of a wire (schematic mode), drawn in the wire's color.
fn wire_marks(
    s: &kritzel_core::model::Shape,
    e: &Element,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
) -> Shape {
    use kritzel_core::schematic::MarkShape;
    let color = ink::color(s.c, &s.pen);
    let point = |p: [f64; 2]| to_screen(p[0] as f32, p[1] as f32);
    Shape::Vec(
        kritzel_core::schematic::mark_shapes(e)
            .into_iter()
            .map(|mark| match mark {
                MarkShape::Circle {
                    center,
                    r,
                    filled: true,
                } => Shape::circle_filled(point(center), r as f32 * zoom, color),
                MarkShape::Circle {
                    center,
                    r,
                    filled: false,
                } => Shape::circle_stroke(
                    point(center),
                    r as f32 * zoom,
                    Stroke::new((s.w as f32 * zoom).max(0.5), color),
                ),
                MarkShape::Triangle(corners) => Shape::convex_polygon(
                    corners.iter().map(|&c| point(c)).collect(),
                    color,
                    Stroke::NONE,
                ),
            })
            .collect(),
    )
}

/// The value of an angle beside its mark ("90°"), in the angle's color, centered where the core places it.
fn angle_label(
    s: &kritzel_core::model::Shape,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    painter: &egui::Painter,
) -> Shape {
    use kritzel_core::angle_shape;
    let Some(angle) = angle_shape::Angle::of(s) else {
        return Shape::Noop;
    };
    let Some(([x, y], _)) = angle_shape::label_box(s) else {
        return Shape::Noop;
    };
    let size = angle_shape::label_size(s);
    let text = kritzel_core::locale::decimal(&angle_shape::label_text(angle.degrees()));
    let color = ink::color(s.c, &s.pen);
    let galley = painter.layout_no_wrap(
        text,
        crate::theme::font(size as f32 * zoom, crate::theme::W::Medium),
        color,
    );
    let at = to_screen(x as f32, y as f32) - galley.size() / 2.0;
    Shape::galley(at, galley, color)
}

pub fn element(
    e: &Element,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    painter: &egui::Painter,
    textures: &Textures,
) -> Shape {
    let base = element_base(e, zoom, to_screen, painter, textures);
    match e {
        Element::Shape(s)
            if s.k == kritzel_core::angle_shape::KIND
                && kritzel_core::angle_shape::shows_label(s) =>
        {
            Shape::Vec(vec![base, angle_label(s, zoom, to_screen, painter)])
        }
        Element::Shape(s) if kritzel_core::schematic::has_marks(e) => {
            // An empty ring hides the wire inside it: draw the wire only up to the ring.
            let line = kritzel_core::schematic::trimmed_for_marks(e)
                .map(|t| element_base(&t, zoom, to_screen, painter, textures))
                .unwrap_or(base);
            Shape::Vec(vec![line, wire_marks(s, e, zoom, to_screen)])
        }
        _ => base,
    }
}

fn element_base(
    e: &Element,
    zoom: f32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
    painter: &egui::Painter,
    textures: &Textures,
) -> Shape {
    match e {
        Element::Stroke(s) => {
            let kind = ink::dash_kind(s.d);
            if kind != 0 && s.pen != "HIGHLIGHTER" {
                Shape::mesh(ink::dashed_stroke_mesh(
                    &s.p,
                    &s.pen,
                    s.c,
                    s.w,
                    kind,
                    zoom,
                    to_screen,
                    0.35,
                    kritzel_core::ink_geometry::FEATHER,
                ))
            } else {
                Shape::mesh(ink::stroke_mesh(&s.p, &s.pen, s.c, s.w, zoom, to_screen))
            }
        }
        // Area made by the bucket (`region_fill`): only the fill, cut into triangles (the outline is the ink the
        // area was found between). Built once per element and zoom with the page layer.
        Element::Shape(s) if kritzel_core::region_fill::is_region(s) => {
            let (Some(f), Some(tri)) = (s.f, kritzel_core::region_fill::triangles_of(s)) else {
                return Shape::Vec(Vec::new());
            };
            // Hatched or crossed instead of solid (the bucket's pattern option).
            if let Some((lines, color, line_width)) = kritzel_core::sketch::pattern_fill(s) {
                let stroke =
                    Stroke::new((line_width as f32 * zoom).max(0.5), ink::color(color, ""));
                return Shape::Vec(
                    lines
                        .iter()
                        .flat_map(|line| {
                            stroke_lines(
                                line.iter()
                                    .map(|&[x, y]| to_screen(x as f32, y as f32))
                                    .collect(),
                                stroke,
                                0,
                                line_width as f32,
                                zoom,
                            )
                        })
                        .collect(),
                );
            }
            let color = ink::color(f, "");
            let mut mesh = egui::Mesh::default();
            for p in &tri.points {
                mesh.colored_vertex(to_screen(p[0] as f32, p[1] as f32), color);
            }
            mesh.indices = tri.indices;
            Shape::mesh(mesh)
        }
        Element::Shape(s) if s.pen == "HIGHLIGHTER" => {
            // Highlighter shapes like highlighter strokes: round ends, crossings not darker.
            let marker =
                |pts: &[f64]| Shape::mesh(ink::marker_mesh(pts, s.c, s.w, zoom, to_screen, &[]));
            let mut v = Vec::new();
            // Stretches taken away by the pixel eraser: the fill stays, the outline has gaps.
            let cut = geom::visible_paths(s);
            if cut.is_none() {
                if let Some(paths) = geom::paths_of(s) {
                    return Shape::mesh(ink::marker_paths_mesh(&paths, s.c, s.w, zoom, to_screen));
                }
            }
            let outline = geom::shape_outline_at_scale(s, f64::from(zoom));
            if let Some(f) = s.f {
                let pts: Vec<Pos2> = outline
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|q| to_screen(q[0] as f32, q[1] as f32))
                    .collect();
                if fills(&s.k) && pts.len() > 2 {
                    v.push(fill_star_shaped(&pts, ink::color(f, "")));
                }
            }
            v.push(match &cut {
                Some(paths) => {
                    Shape::mesh(ink::marker_paths_mesh(paths, s.c, s.w, zoom, to_screen))
                }
                None => marker(&outline),
            });
            Shape::Vec(v)
        }
        // Fraction bar set by math mode: like a stroke of the chosen pen (pressure profile, pen shape).
        Element::Shape(s)
            if s.k == "LINE"
                && s.p.len() >= 4
                && ink::dash_kind(s.d) == 0
                && kritzel_core::math_mode::mark_in(&s.extra)
                    == Some(kritzel_core::math_mode::MarkKind::Bar) =>
        {
            let pts = kritzel_core::math_mode::bar_pen_points(&s.p);
            Shape::mesh(ink::stroke_mesh(&pts, &s.pen, s.c, s.w, zoom, to_screen))
        }
        Element::Shape(s) => {
            let stroke = Stroke::new((s.w as f32 * zoom).max(0.5), ink::color(s.c, &s.pen));
            // Math glyphs as typeset: filled convex areas from the core.
            if let Some(glyph) =
                kritzel_core::math_shapes::glyph_at_scale(&s.k, &s.p, s.w, f64::from(zoom))
            {
                return math_glyph(&glyph, ink::color(s.c, &s.pen), to_screen);
            }
            let kind = ink::dash_kind(s.d);
            let cut = geom::visible_paths(s);
            let drawn = |paths: Vec<Vec<[f64; 2]>>| {
                Shape::Vec(
                    paths
                        .into_iter()
                        .flat_map(|path| {
                            stroke_lines(
                                path.into_iter()
                                    .map(|[x, y]| to_screen(x as f32, y as f32))
                                    .collect(),
                                stroke,
                                kind,
                                s.w as f32,
                                zoom,
                            )
                        })
                        .collect(),
                )
            };
            let solid_area = |v: &mut Vec<Shape>| {
                if s.k == kritzel_core::signal::KIND {
                    let (polys, argb) = kritzel_core::signal::drawn_fill(s);
                    let alpha = (argb as u32 >> 24) as f32 / 255.0;
                    let fill = ink::color(argb | 0xff000000, "").gamma_multiply(alpha);
                    for poly in polys {
                        if let Some(m) = fill_signal_band(&poly, fill, &to_screen) {
                            v.push(m);
                        }
                    }
                }
            };
            // Hand-drawn look (user wish 2026-12-13, like Excalidraw): wobbly double strokes from the clean paths,
            // the fill keeps the clean outline. Built once per element and zoom (the page layer caches it).
            if let Some(sketch) = kritzel_core::sketch::Sketch::of(s) {
                let clean = cut.clone().unwrap_or_else(|| geom::base_paths(s));
                let mut v = Vec::new();
                solid_area(&mut v);
                // Pattern fill (hatched or crossed lines, like Excalidraw) under the outline.
                let pattern = kritzel_core::sketch::pattern_fill(s);
                if let Some((lines, color, line_width)) = &pattern {
                    let fill_stroke =
                        Stroke::new((*line_width as f32 * zoom).max(0.5), ink::color(*color, ""));
                    for line in lines {
                        v.extend(stroke_lines(
                            line.iter()
                                .map(|&[x, y]| to_screen(x as f32, y as f32))
                                .collect(),
                            fill_stroke,
                            0,
                            *line_width as f32,
                            zoom,
                        ));
                    }
                }
                if let Some(f) = s.f
                    && pattern.is_none()
                    && fills(&s.k)
                {
                    let pts: Vec<Pos2> = geom::shape_outline_at_scale(s, f64::from(zoom))
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|q| to_screen(q[0] as f32, q[1] as f32))
                        .collect();
                    if pts.len() > 2 {
                        v.push(fill_star_shaped(&pts, ink::color(f, "")));
                    }
                }
                v.push(drawn(sketch.paths(s, &clean)));
                return Shape::Vec(v);
            }
            // A curve in a coordinate system: a pen line by the hand of its chart.
            if let Some(hand) = kritzel_core::hand_line::Hand::of(s) {
                let mut v = Vec::new();
                solid_area(&mut v);
                let clean = cut.unwrap_or_else(|| geom::base_paths(s));
                let lines = hand.lines(&clean);
                if kind != 0 {
                    v.push(drawn(lines));
                    return Shape::Vec(v);
                }
                for (i, line) in lines.iter().enumerate() {
                    for p in kritzel_core::hand_line::pressed(line, i as u32) {
                        let mesh = ink::stroke_mesh(&p, &s.pen, s.c, s.w, zoom, to_screen);
                        v.push(Shape::mesh(mesh));
                    }
                }
                return Shape::Vec(v);
            }
            if cut.is_none() {
                if let Some(paths) = geom::paths_of(s) {
                    let mut v = Vec::new();
                    solid_area(&mut v);
                    v.push(drawn(paths));
                    return Shape::Vec(v);
                }
            }
            let pts: Vec<Pos2> = geom::shape_outline_at_scale(s, f64::from(zoom))
                .as_chunks::<3>()
                .0
                .iter()
                .map(|q| to_screen(q[0] as f32, q[1] as f32))
                .collect();
            let mut v = Vec::new();
            solid_area(&mut v);
            if let Some(f) = s.f {
                if fills(&s.k) && pts.len() > 2 {
                    v.push(fill_star_shaped(&pts, ink::color(f, "")));
                }
            }
            match cut {
                Some(paths) => v.push(drawn(paths)),
                None => v.extend(stroke_lines(pts, stroke, kind, s.w as f32, zoom)),
            }
            Shape::Vec(v)
        }
        Element::Text(t) if kritzel_core::text::TextFormat::read(t).is_formatted() => {
            crate::text_render::shape(t, zoom, to_screen, painter)
        }
        Element::Text(t) => {
            let col = ink::color(t.c, "");
            Shape::Vec(
                t.text
                    .split('\n')
                    .enumerate()
                    .map(|(i, line)| {
                        let y = t.y as f32 + i as f32 * t.size as f32 * 1.25;
                        let g = painter.layout_no_wrap(
                            line.to_string(),
                            FontId::proportional(t.size as f32 * zoom),
                            col,
                        );
                        Shape::galley(to_screen(t.x as f32, y), g, col)
                    })
                    .collect(),
            )
        }
        Element::Image(i) if i.rotation() != 0.0 => {
            // Rotated image: quad with texture coordinates at the rotated corners.
            let corners: Vec<Pos2> = i
                .corners()
                .into_iter()
                .map(|(x, y)| to_screen(x as f32, y as f32))
                .collect();
            if let Some(Some(t)) = textures.get(&i.file) {
                let mut mesh = egui::Mesh::with_texture(t.id());
                for (pos, uv) in corners.iter().zip([
                    egui::pos2(0.0, 0.0),
                    egui::pos2(1.0, 0.0),
                    egui::pos2(1.0, 1.0),
                    egui::pos2(0.0, 1.0),
                ]) {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: *pos,
                        uv,
                        color: Color32::WHITE,
                    });
                }
                mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                return Shape::mesh(mesh);
            }
            Shape::convex_polygon(
                corners,
                Color32::from_rgb(245, 245, 248),
                Stroke::new(1.0, Color32::LIGHT_GRAY),
            )
        }
        Element::Image(i) => {
            let r = Rect::from_min_max(
                to_screen(i.x as f32, i.y as f32),
                to_screen((i.x + i.w) as f32, (i.y + i.h) as f32),
            );
            if let Some(Some(t)) = textures.get(&i.file) {
                return Shape::image(
                    t.id(),
                    r,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            Shape::Vec(vec![
                Shape::rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(245, 245, 248)),
                Shape::rect_stroke(
                    r,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, Color32::LIGHT_GRAY),
                    egui::StrokeKind::Inside,
                ),
            ])
        }
        // An anchored comment has no free marker: the editor draws its number at the end of the highlight
        // (`Editor::paint_comment_anchors`), because only it knows where the highlighted content is.
        Element::Comment(c) if kritzel_core::comments::anchor(c).is_some() => Shape::Noop,
        // The stored number; the editor passes the one it shows (`Editor::comment_number`) through `n`.
        Element::Comment(c) => comment_marker(
            c,
            c.n.max(0.0) as u32,
            to_screen(c.x as f32, c.y as f32),
            kritzel_core::comments::MARKER_RADIUS as f32,
            zoom,
            painter,
        ),
        Element::Diagram(g) => {
            let drawn = diagram_drawing(g);
            let strokes = &drawn.0;
            let mut shapes: Vec<Shape> = Vec::new();
            // White background as in the legacy Android app, can be disabled at creation (key `tr`).
            let geo = kritzel_core::diagram::Geo::from_element(g);
            if !geo.spec.transparent && !strokes.is_empty() {
                let corner = |x: f64, y: f64| {
                    let (wx, wy) = geo.to_world(x, y);
                    to_screen(wx as f32, wy as f32)
                };
                shapes.push(Shape::convex_polygon(
                    vec![
                        corner(geo.x, geo.y),
                        corner(geo.x + geo.w, geo.y),
                        corner(geo.x + geo.w, geo.y + geo.h),
                        corner(geo.x, geo.y + geo.h),
                    ],
                    Color32::WHITE,
                    Stroke::NONE,
                ));
            }
            shapes.extend(strokes.iter().map(|s| {
                let kind = ink::dash_kind(s.d);
                Shape::mesh(if kind != 0 {
                    ink::dashed_stroke_mesh(
                        &s.p,
                        &s.pen,
                        s.c,
                        s.w,
                        kind,
                        zoom,
                        to_screen,
                        0.35,
                        kritzel_core::ink_geometry::FEATHER,
                    )
                } else {
                    ink::stroke_mesh(&s.p, &s.pen, s.c, s.w, zoom, to_screen)
                })
            }));
            for (color, text) in &drawn.1 {
                shapes.push(Shape::mesh(letters_mesh(text, *color, to_screen)));
            }
            if strokes.is_empty() {
                shapes.push(Shape::rect_stroke(
                    Rect::from_min_max(
                        to_screen(g.x as f32, g.y as f32),
                        to_screen((g.x + g.w) as f32, (g.y + g.h) as f32),
                    ),
                    CornerRadius::same(2),
                    Stroke::new(1.0, Color32::from_rgb(150, 160, 175)),
                    egui::StrokeKind::Inside,
                ));
            }
            Shape::Vec(shapes)
        }
        Element::Unknown(_) => Shape::Noop,
    }
}

/// Round marker with the comment's number at `ctr` (screen); `radius` in page points (free marker or the smaller
/// badge of an anchored comment). It does not grow when zooming in (on large PDF pages it would otherwise cover far
/// too much).
pub fn comment_marker(
    c: &kritzel_core::model::Comment,
    number: u32,
    ctr: egui::Pos2,
    radius: f32,
    zoom: f32,
    painter: &egui::Painter,
) -> Shape {
    let scale = comment_marker_scale(zoom);
    let r = radius * scale;
    let color = comment_color(c);
    let luminance = 3 * color.r() as u32 + 6 * color.g() as u32 + color.b() as u32;
    let ink = if luminance >= 1350 {
        Color32::from_rgb(0x3a, 0x2a, 0x00)
    } else {
        Color32::WHITE
    };
    let n = format!("{number}");
    let size = 15.0 * scale * radius / kritzel_core::comments::MARKER_RADIUS as f32;
    let g = painter.layout_no_wrap(n, FontId::proportional(size), ink);
    Shape::Vec(vec![
        Shape::circle_filled(ctr, r, color),
        Shape::circle_stroke(
            ctr,
            r,
            Stroke::new((1.5 * scale).max(1.0), color.gamma_multiply(0.75)),
        ),
        Shape::galley(ctr - g.size() / 2.0, g, ink),
    ])
}

/// Color of a comment (marker, highlight, card): its own, grey once it is ticked off ("Erledigt").
pub fn comment_color(c: &kritzel_core::model::Comment) -> Color32 {
    if kritzel_core::comments::is_done(c) {
        Color32::from_rgb(0xA8, 0xA8, 0xA8)
    } else {
        crate::ink::color(c.col.unwrap_or(kritzel_core::comments::DEFAULT_COLOR), "")
    }
}

/// Scale of the comment marker: like the page up to 1:1, above that it stays the same size (at least just under half).
pub fn comment_marker_scale(zoom: f32) -> f32 {
    zoom.clamp(0.45, 1.0)
}

/// Typeset math glyph: bands as triangle strips with a soft fringe on both edges, bars and drops as
/// convex areas (egui smooths their edge itself).
fn math_glyph(
    glyph: &kritzel_core::math_shapes::Glyph,
    color: Color32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
) -> Shape {
    const SAUM: f32 = 0.8;
    let at = |p: [f64; 2]| to_screen(p[0] as f32, p[1] as f32);
    if !glyph.contours.is_empty() {
        let contours = glyph
            .contours
            .iter()
            .map(|contour| {
                contour
                    .iter()
                    .map(|&p| {
                        let p = at(p);
                        [p.x, p.y]
                    })
                    .collect()
            })
            .collect();
        let mesh = kritzel_core::math_shapes::operator_mesh(contours, SAUM);
        return Shape::mesh(ink::core_mesh(
            kritzel_core::ink_geometry::Geometry {
                positions: mesh.positions,
                coverage: mesh.opacities,
                indices: mesh.indices,
            },
            color,
        ));
    }
    let mut mesh = egui::Mesh::default();
    for (left, right) in &glyph.strips {
        let n = left.len().min(right.len());
        if n < 2 {
            continue;
        }
        let base = mesh.vertices.len() as u32;
        for i in 0..n {
            let (l, r) = (at(left[i]), at(right[i]));
            let out = (l - r).normalized() * SAUM;
            mesh.colored_vertex(l + out, Color32::TRANSPARENT);
            mesh.colored_vertex(l, color);
            mesh.colored_vertex(r, color);
            mesh.colored_vertex(r - out, Color32::TRANSPARENT);
        }
        for i in 0..n as u32 - 1 {
            let (a, b) = (base + i * 4, base + (i + 1) * 4);
            for k in 0..3 {
                mesh.add_triangle(a + k, b + k, b + k + 1);
                mesh.add_triangle(a + k, b + k + 1, a + k + 1);
            }
        }
    }
    let mut shapes = Vec::new();
    if !mesh.vertices.is_empty() {
        shapes.push(Shape::mesh(mesh));
    }
    shapes.extend(glyph.fill.iter().filter(|p| p.len() >= 3).map(|poly| {
        Shape::convex_polygon(poly.iter().map(|&p| at(p)).collect(), color, Stroke::NONE)
    }));
    Shape::Vec(shapes)
}

/// Decoded image or animated GIF frames produced on a background thread.
enum DecodedPayload {
    None,
    Static(egui::ColorImage),
    Animated(Vec<(egui::ColorImage, std::time::Duration)>),
}

/// Image decoded in the background.
type Decoded = (String, DecodedPayload);
/// Queue: file name and content.
type ImageQueue = std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<(String, Vec<u8>)>>>;

/// Maximum frames and total RGBA memory kept for a single animated GIF so huge GIFs never OOM.
const MAX_GIF_FRAMES: usize = 120;
const MAX_GIF_RGBA_BYTES: usize = 48 * 1024 * 1024;
const MIN_GIF_DELAY: std::time::Duration = std::time::Duration::from_millis(33);

struct AnimatedGif {
    frames: Vec<(egui::TextureHandle, std::time::Duration)>,
    total: std::time::Duration,
    current: usize,
    started: web_time::Instant,
}

fn decode_image(bytes: &[u8]) -> DecodedPayload {
    if bytes.starts_with(b"GIF8") {
        use image::AnimationDecoder;
        if let Ok(decoder) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)) {
            let mut frames = Vec::new();
            let mut used_bytes = 0usize;
            for frame in decoder.into_frames().flatten() {
                if frames.len() >= MAX_GIF_FRAMES {
                    break;
                }
                let (num, den) = frame.delay().numer_denom_ms();
                let ms = if den == 0 {
                    100
                } else {
                    (num as u64 / den as u64).max(33)
                };
                let delay = std::time::Duration::from_millis(ms);
                let rgba = frame.into_buffer();
                let raw_len = rgba.as_raw().len();
                if used_bytes.saturating_add(raw_len) > MAX_GIF_RGBA_BYTES && !frames.is_empty() {
                    break;
                }
                used_bytes = used_bytes.saturating_add(raw_len);
                let ci = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                frames.push((ci, delay));
            }
            if frames.len() >= 2 {
                return DecodedPayload::Animated(frames);
            }
            if let Some((first, _)) = frames.into_iter().next() {
                return DecodedPayload::Static(first);
            }
        }
    }
    let Some(rgba) = image::load_from_memory(bytes).ok().map(|i| i.to_rgba8()) else {
        return DecodedPayload::None;
    };
    DecodedPayload::Static(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Decode images in the background (2026-11-16). Previously the first frame of a notebook decoded all images at once on
/// the UI thread: a notebook with 63 PDF pages at 2000 px stalled the tab switch for 3 s. Now the page shows light
/// placeholders immediately, visible images go first (`urgent`), and only a few textures are uploaded per frame
/// ([`Self::poll`]), so no frame takes long. Natively up to four threads (one core stays free), in the
/// browser one image per pass. Animated GIFs decode all frames off-thread and cycle textures cheaply without blocking ink.
pub struct ImageLoader {
    pending: std::collections::HashSet<String>,
    queue: ImageQueue,
    tx: std::sync::mpsc::Sender<Decoded>,
    rx: std::sync::mpsc::Receiver<Decoded>,
    gifs: HashMap<String, AnimatedGif>,
    /// Running threads (native only; in the browser [`Self::poll`] decodes).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    workers: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Default for ImageLoader {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self {
            pending: Default::default(),
            queue: Default::default(),
            tx,
            rx,
            gifs: Default::default(),
            workers: Default::default(),
        }
    }
}

impl ImageLoader {
    /// Queue an image for decoding (once per file). `urgent` = currently visible, goes before the others.
    pub fn request(&mut self, name: &str, bytes: &[u8], urgent: bool) {
        if !self.pending.insert(name.to_owned()) {
            return;
        }
        if let Ok(mut queue) = self.queue.lock() {
            let job = (name.to_owned(), bytes.to_vec());
            if urgent {
                queue.push_front(job);
            } else {
                queue.push_back(job);
            }
        }
        self.start_workers();
    }

    /// Is an image still waiting?
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_workers(&self) {
        use std::sync::atomic::Ordering;
        // Without work return immediately (runs every frame).
        let queued = self.queue.lock().map_or(0, |q| q.len());
        if queued == 0 {
            return;
        }
        let max = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .saturating_sub(1)
            .clamp(1, 4);
        let mut running = self.workers.load(Ordering::Acquire);
        let wanted = max.min(running + queued);
        while running < wanted {
            self.workers.fetch_add(1, Ordering::AcqRel);
            running += 1;
            let (queue, tx, workers) = (self.queue.clone(), self.tx.clone(), self.workers.clone());
            std::thread::spawn(move || {
                loop {
                    let job = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some((name, bytes)) = job else { break };
                    if tx.send((name, decode_image(&bytes))).is_err() {
                        break;
                    }
                }
                workers.fetch_sub(1, Ordering::AcqRel);
            });
        }
    }

    /// Browser: no threads; [`Self::poll`] decodes one image per pass.
    #[cfg(target_arch = "wasm32")]
    fn start_workers(&self) {}

    /// Take over finished images as textures, at most `budget` per frame (0 = just let the work continue). Returns the
    /// file names that now have a texture; the caller must reset their cached shapes.
    pub fn poll(&mut self, ctx: &egui::Context, tex: &mut Textures, budget: usize) -> Vec<String> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.start_workers();
        #[cfg(target_arch = "wasm32")]
        if budget > 0
            && let Some((name, bytes)) = self.queue.lock().ok().and_then(|mut q| q.pop_front())
        {
            let _ = self.tx.send((name, decode_image(&bytes)));
        }
        let mut arrived = Vec::new();
        while arrived.len() < budget {
            let Ok((name, payload)) = self.rx.try_recv() else {
                break;
            };
            if !self.pending.remove(&name) {
                continue;
            }
            match payload {
                DecodedPayload::None => {
                    tex.insert(name.clone(), None);
                }
                DecodedPayload::Static(ci) => {
                    let texture = ctx.load_texture(&name, ci, egui::TextureOptions::LINEAR);
                    tex.insert(name.clone(), Some(texture));
                }
                DecodedPayload::Animated(raw_frames) => {
                    let mut frames = Vec::with_capacity(raw_frames.len());
                    let mut total = std::time::Duration::ZERO;
                    for (idx, (ci, delay)) in raw_frames.into_iter().enumerate() {
                        let handle = ctx.load_texture(
                            format!("{name}#f{idx}"),
                            ci,
                            egui::TextureOptions::LINEAR,
                        );
                        total += delay;
                        frames.push((handle, delay));
                    }
                    if let Some((first, _)) = frames.first() {
                        tex.insert(name.clone(), Some(first.clone()));
                    }
                    if frames.len() >= 2 && !total.is_zero() {
                        self.gifs.insert(
                            name.clone(),
                            AnimatedGif {
                                frames,
                                total,
                                current: 0,
                                started: web_time::Instant::now(),
                            },
                        );
                    }
                }
            }
            arrived.push(name);
        }
        arrived
    }

    /// Advances animated GIFs present on the current page. Zero cost when no animated GIFs are loaded,
    /// and paused while writing (`writing == true`) to preserve pen latency. Returns filenames whose active
    /// frame changed so the caller can invalidate their cached shapes.
    pub fn advance_gifs(
        &mut self,
        ctx: &egui::Context,
        tex: &mut Textures,
        elements: &[Element],
        writing: bool,
    ) -> Vec<String> {
        if self.gifs.is_empty() || writing {
            return Vec::new();
        }
        let now = web_time::Instant::now();
        let mut changed = Vec::new();
        let mut soonest: Option<std::time::Duration> = None;
        for el in elements {
            let Element::Image(img) = el else { continue };
            let Some(gif) = self.gifs.get_mut(&img.file) else {
                continue;
            };
            let elapsed_ms = now.saturating_duration_since(gif.started).as_millis();
            let total_ms = gif.total.as_millis().max(1);
            let mut pos_ms = elapsed_ms % total_ms;
            let mut target = 0usize;
            let mut rem_ms = 33u128;
            for (idx, (_, delay)) in gif.frames.iter().enumerate() {
                let d = delay.as_millis().max(1);
                if pos_ms < d {
                    target = idx;
                    rem_ms = d - pos_ms;
                    break;
                }
                pos_ms -= d;
            }
            if target != gif.current {
                gif.current = target;
                tex.insert(img.file.clone(), Some(gif.frames[target].0.clone()));
                if !changed.contains(&img.file) {
                    changed.push(img.file.clone());
                }
            }
            let wait = std::time::Duration::from_millis(rem_ms as u64).max(MIN_GIF_DELAY);
            soonest = Some(match soonest {
                Some(prev) => prev.min(wait),
                None => wait,
            });
        }
        if let Some(wait) = soonest {
            ctx.request_repaint_after(wait);
        }
        changed
    }
}

/// Register missing element images with the [`ImageLoader`]; `visible` says whether an image is currently in view.
pub fn request_images(
    loader: &mut ImageLoader,
    file: &kritzel_core::KritzelFile,
    els: &[Element],
    tex: &mut Textures,
    visible: impl Fn(&kritzel_core::model::Image) -> bool,
) {
    for e in els {
        if let Element::Image(i) = e {
            if tex.contains_key(&i.file) {
                continue;
            }
            match file.entry(&format!("images/{}", i.file)) {
                Some(bytes) => loader.request(&i.file, bytes, visible(i)),
                None => {
                    tex.insert(i.file.clone(), None);
                }
            }
        }
    }
}

/// Load a notebook's images as textures (once per file).
pub fn load_images(
    ctx: &egui::Context,
    file: &kritzel_core::KritzelFile,
    els: &[Element],
    tex: &mut Textures,
) {
    load_image_data(ctx, els, tex, |name| file.entry(&format!("images/{name}")));
}

pub fn load_image_data<'a>(
    ctx: &egui::Context,
    els: &[Element],
    tex: &mut Textures,
    image_bytes: impl Fn(&str) -> Option<&'a [u8]>,
) {
    for e in els {
        if let Element::Image(i) = e {
            if tex.contains_key(&i.file) {
                continue;
            }
            let t = image_bytes(&i.file)
                .and_then(|b| image::load_from_memory(b).ok())
                .map(|img| {
                    let rgba = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    ctx.load_texture(&i.file, ci, egui::TextureOptions::LINEAR)
                });
            tex.insert(i.file.clone(), t);
        }
    }
}

thread_local! {
    static GLYPHS: std::cell::RefCell<(u64, kritzel_core::diagram::Glyphs)> = Default::default();
    #[allow(clippy::type_complexity)]
    static DIAGRAMS: std::cell::RefCell<HashMap<String, (u64, kritzel_core::model::Diagram, std::rc::Rc<ChartDrawing>)>> =
        Default::default();
}

/// Own digits for the chart axis labels.
pub fn set_glyphs(glyphs: kritzel_core::diagram::Glyphs) {
    GLYPHS.with(|g| {
        let mut g = g.borrow_mut();
        g.0 += 1;
        g.1 = glyphs;
    });
}

/// Printed letters (triangles in page points) on screen, with the soft edge of the ink.
pub(crate) fn letters_mesh(
    text: &kritzel_core::region_fill::Triangles,
    color: i64,
    to_screen: impl Fn(f32, f32) -> Pos2,
) -> egui::Mesh {
    let at = |p: &[f64; 2]| {
        let q = to_screen(p[0] as f32, p[1] as f32);
        [q.x, q.y]
    };
    let soft = kritzel_core::marker::soft_fill(
        text.points.iter().map(at).collect(),
        text.indices.clone(),
        kritzel_core::ink_geometry::FEATHER,
    );
    let color = ink::color(color, "");
    let mut mesh = egui::Mesh::default();
    for (p, a) in soft.positions.iter().zip(&soft.opacities) {
        mesh.colored_vertex(egui::pos2(p[0], p[1]), color.gamma_multiply(*a));
    }
    mesh.indices = soft.indices;
    mesh
}

/// Strokes of a chart and its printed letters (color, triangles in page points).
type ChartDrawing = (
    Vec<kritzel_core::model::Stroke>,
    Vec<(i64, kritzel_core::region_fill::Triangles)>,
);

/// Strokes and letters of a chart from the core (cached per chart until position, settings or digits change).
fn diagram_drawing(d: &kritzel_core::model::Diagram) -> std::rc::Rc<ChartDrawing> {
    let generation = GLYPHS.with(|g| g.borrow().0);
    DIAGRAMS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((gen_, old, drawn)) = cache.get(&d.id)
            && *gen_ == generation
            && old == d
        {
            return drawn.clone();
        }
        let drawn = GLYPHS.with(|g| {
            kritzel_core::diagram::draw(&kritzel_core::diagram::Geo::from_element(d), &g.borrow().1)
        });
        let print = drawn.print.iter().map(|p| (p.color, p.triangles()));
        let drawn = std::rc::Rc::new((drawn.strokes, print.collect()));
        cache.insert(d.id.clone(), (generation, d.clone(), drawn.clone()));
        drawn
    })
}

/// Shape kinds that take a fill color (convex or star-shaped outlines, drawn as a triangle fan).
fn fills(kind: &str) -> bool {
    matches!(kind, "RECT" | "ELLIPSE" | "DIAMOND" | "STAR" | "POLY")
}

/// Fill of a closed shape outline that every point sees from its center (rectangle, ellipse, diamond, star): a
/// triangle fan from the center. A convex polygon fill would also cover the dents of a star (user report 2026-11-30).
fn fill_star_shaped(pts: &[Pos2], color: Color32) -> Shape {
    let n = pts.len() as f32;
    let center = pts.iter().fold(egui::Vec2::ZERO, |a, p| a + p.to_vec2()) / n;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center.to_pos2(), color);
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    let k = pts.len() as u32;
    for i in 1..=k {
        let j = if i == k { 1 } else { i + 1 };
        mesh.add_triangle(0, i, j);
    }
    Shape::mesh(mesh)
}

/// Artifact-free triangulation of the band between a signal curve and its `y = 0` baseline,
/// including non-convex curves and zero crossings. `poly` is `[base_start, curve..., base_end]`.
fn fill_signal_band(
    poly: &[[f64; 2]],
    color: Color32,
    to_screen: &impl Fn(f32, f32) -> Pos2,
) -> Option<Shape> {
    if poly.len() < 4 {
        return None;
    }
    let b0 = poly[0];
    let b1 = poly[poly.len() - 1];
    let dx = b1[0] - b0[0];
    let dy = b1[1] - b0[1];
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let nx = uy;
    let ny = -ux;
    let curve = &poly[1..poly.len() - 1];
    let mut mesh = egui::Mesh::default();
    let mut add_tri = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(to_screen(a[0] as f32, a[1] as f32), color);
        mesh.colored_vertex(to_screen(b[0] as f32, b[1] as f32), color);
        mesh.colored_vertex(to_screen(c[0] as f32, c[1] as f32), color);
        mesh.add_triangle(base, base + 1, base + 2);
    };
    let foot_and_h = |p: [f64; 2]| -> ([f64; 2], f64) {
        let rx = p[0] - b0[0];
        let ry = p[1] - b0[1];
        let s = rx * ux + ry * uy;
        let h = rx * nx + ry * ny;
        ([b0[0] + s * ux, b0[1] + s * uy], h)
    };
    for w in curve.windows(2) {
        let (p0, p1) = (w[0], w[1]);
        let (f0, h0) = foot_and_h(p0);
        let (f1, h1) = foot_and_h(p1);
        if h0 * h1 < 0.0 {
            let t = h0 / (h0 - h1);
            let zero = [p0[0] + t * (p1[0] - p0[0]), p0[1] + t * (p1[1] - p0[1])];
            add_tri(f0, p0, zero);
            add_tri(zero, p1, f1);
        } else {
            add_tri(f0, p0, p1);
            add_tri(f0, p1, f1);
        }
    }
    (!mesh.indices.is_empty()).then(|| Shape::mesh(mesh))
}

#[cfg(test)]
mod fill_tests {
    use super::*;
    use egui::pos2;

    /// All meshes (recursively) of a drawn element.
    fn meshes(shape: &Shape, out: &mut Vec<egui::Mesh>) {
        match shape {
            Shape::Mesh(m) => out.push((**m).clone()),
            Shape::Vec(v) => v.iter().for_each(|s| meshes(s, out)),
            _ => {}
        }
    }

    fn drawn(shape: &kritzel_core::model::Shape) -> Vec<egui::Mesh> {
        let ctx = egui::Context::default();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let e = Element::Shape(shape.clone());
        let to_screen = |x: f32, y: f32| pos2(x, y);
        let mut out = Vec::new();
        meshes(
            &element(&e, 1.0, &to_screen, &painter, &Textures::default()),
            &mut out,
        );
        out
    }

    fn filled(kind: &str, p: &[f64]) -> kritzel_core::model::Shape {
        kritzel_core::model::Shape {
            id: "s".into(),
            k: kind.into(),
            pen: "BALLPOINT".into(),
            c: -16777216,
            w: 2.0,
            p: p.to_vec(),
            d: None,
            f: Some(-65536),
            extra: Default::default(),
        }
    }

    /// Whether a red fill triangle covers `q`.
    fn fill_covers(meshes: &[egui::Mesh], q: Pos2) -> bool {
        meshes.iter().any(|mesh| {
            mesh.indices.chunks(3).any(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| &mesh.vertices[t[k] as usize]);
                if a.color.r() < 200 || a.color.g() > 60 || a.color.a() == 0 {
                    return false;
                }
                let s = |p: Pos2, q: Pos2, r: Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
                let (d1, d2, d3) = (s(a.pos, b.pos, q), s(b.pos, c.pos, q), s(c.pos, a.pos, q));
                !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
            })
        })
    }

    /// User report 2026-12-09: a filled rectangle lost its fill when turned, and filled triangles (also the diode and
    /// op-amp symbols) never showed theirs: only a few shape kinds were filled, not polygons.
    #[test]
    fn a_filled_triangle_and_a_turned_filled_rectangle_show_their_fill() {
        let triangle = filled("POLY", &[50.0, 0.0, 100.0, 100.0, 0.0, 100.0]);
        assert!(fill_covers(&drawn(&triangle), pos2(50.0, 70.0)));
        assert!(!fill_covers(&drawn(&triangle), pos2(5.0, 10.0)));

        let rect = Element::Shape(filled("RECT", &[0.0, 0.0, 100.0, 60.0]));
        // Quarter turn around the center (50, 30).
        let turned = kritzel_core::geom::map_element(
            &rect,
            |x, y| (50.0 - (y - 30.0), 30.0 + (x - 50.0)),
            1.0,
            true,
        );
        let Element::Shape(turned) = turned else {
            panic!("shape")
        };
        assert_eq!(turned.k, "POLY");
        assert!(fill_covers(&drawn(&turned), pos2(50.0, 30.0)));
        assert!(fill_covers(&drawn(&turned), pos2(50.0, 70.0)));
    }

    /// A fill made by the bucket is drawn as its triangles: a concave area and the hole of a ring stay as they are
    /// (the triangle fan of the other shapes would cover the notch and the hole).
    #[test]
    fn a_bucket_fill_shows_its_notch_and_its_hole() {
        let mut ring = filled(
            "POLY",
            &[
                0.0, 0.0, 100.0, 0.0, 100.0, 40.0, 40.0, 40.0, 40.0, 100.0, 0.0, 100.0,
            ],
        );
        ring.extra
            .insert(kritzel_core::region_fill::REGION_KEY.into(), true.into());
        let meshes = drawn(&ring);
        assert!(fill_covers(&meshes, pos2(20.0, 80.0)));
        assert!(fill_covers(&meshes, pos2(80.0, 20.0)));
        assert!(
            !fill_covers(&meshes, pos2(80.0, 80.0)),
            "the notch stays empty"
        );

        let mut donut = filled("POLY", &[0.0, 0.0, 100.0, 0.0, 100.0, 100.0, 0.0, 100.0]);
        donut
            .extra
            .insert(kritzel_core::region_fill::REGION_KEY.into(), true.into());
        donut.extra.insert(
            kritzel_core::region_fill::HOLES_KEY.into(),
            serde_json::json!([[30.0, 30.0, 70.0, 30.0, 70.0, 70.0, 30.0, 70.0]]),
        );
        let meshes = drawn(&donut);
        assert!(fill_covers(&meshes, pos2(10.0, 50.0)));
        assert!(
            !fill_covers(&meshes, pos2(50.0, 50.0)),
            "the hole stays empty"
        );
    }

    #[test]
    fn a_gap_in_the_outline_leaves_the_fill_alone() {
        let mut rect = filled("RECT", &[0.0, 0.0, 100.0, 60.0]);
        let whole = drawn(&rect);
        rect.extra.insert(
            kritzel_core::geom::CUT_KEY.into(),
            serde_json::json!([[0.3, 0.4]]),
        );
        let cut = drawn(&rect);
        assert!(fill_covers(&cut, pos2(50.0, 30.0)));
        // Area of the drawn black outline: the gap (10 % of it) is missing.
        let outline_area = |shape: &kritzel_core::model::Shape| {
            let mut total = 0.0f32;
            for mesh in drawn(shape) {
                for t in mesh.indices.chunks(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| &mesh.vertices[t[k] as usize]);
                    // Skip the red fill; only count opaque outline triangles.
                    if a.color.r() > 50 || a.color.a() == 0 || b.color.a() == 0 || c.color.a() == 0
                    {
                        continue;
                    }
                    let u = b.pos - a.pos;
                    let v = c.pos - a.pos;
                    total += (u.x * v.y - u.y * v.x).abs() * 0.5;
                }
            }
            total
        };
        let (full, gapped) = (
            outline_area(&{
                let mut r = rect.clone();
                r.extra.clear();
                r
            }),
            outline_area(&rect),
        );
        assert!(gapped < full * 0.95, "{gapped} of {full}");
        assert!(whole.len() <= cut.len() + 1);
    }

    #[test]
    fn a_star_fill_leaves_the_dents_between_its_points_empty() {
        // Five-pointed star: points at radius 50, dents at radius 20.
        let pts: Vec<Pos2> = (0..10)
            .map(|i| {
                let a = i as f32 * std::f32::consts::PI / 5.0 - std::f32::consts::FRAC_PI_2;
                let r = if i % 2 == 0 { 50.0 } else { 20.0 };
                pos2(100.0 + r * a.cos(), 100.0 + r * a.sin())
            })
            .collect();
        let Shape::Mesh(mesh) = fill_star_shaped(&pts, Color32::RED) else {
            panic!("mesh");
        };
        let inside = |q: Pos2| {
            mesh.indices.chunks(3).any(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| mesh.vertices[t[k] as usize].pos);
                let s = |p: Pos2, q: Pos2, r: Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
                let (d1, d2, d3) = (s(a, b, q), s(b, c, q), s(c, a, q));
                !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
            })
        };
        assert!(inside(pos2(100.0, 100.0)));
        // Between the top point and the upper right point, outside the star but inside its convex hull.
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI / 5.0;
        assert!(!inside(pos2(
            100.0 + 35.0 * a.cos(),
            100.0 + 35.0 * a.sin()
        )));
    }

    #[test]
    fn rendered_lines_have_round_caps_and_triangles_have_round_joins() {
        let mut line = filled("LINE", &[20.0, 50.0, 120.0, 50.0]);
        line.f = None;
        line.w = 6.0;
        let line_meshes = drawn(&line);
        assert_eq!(line_meshes.len(), 1);
        let solid_xs: Vec<f32> = line_meshes[0]
            .vertices
            .iter()
            .filter(|v| v.color.a() == 255)
            .map(|v| v.pos.x)
            .collect();
        let min_x = solid_xs.iter().copied().fold(f32::INFINITY, f32::min);
        let max_x = solid_xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        // Round caps extend by half stroke width (3.0) past both endpoints.
        assert!((min_x - 17.0).abs() < 0.1, "left round cap: {min_x}");
        assert!((max_x - 123.0).abs() < 0.1, "right round cap: {max_x}");

        let mut tri = filled("POLY", &[0.0, 100.0, 50.0, 0.0, 100.0, 100.0]);
        tri.f = None;
        tri.w = 6.0;
        let tri_meshes = drawn(&tri);
        assert_eq!(tri_meshes.len(), 1);
        let solid_top = tri_meshes[0]
            .vertices
            .iter()
            .filter(|v| v.color.a() == 255)
            .map(|v| v.pos.y)
            .fold(f32::INFINITY, f32::min);
        // Round join stays at y = -3.0 (half width), never spiking past y = -6.7 like a miter join.
        assert!(
            (solid_top - (-3.0)).abs() < 0.1,
            "round join top: {solid_top}"
        );
    }
}

#[cfg(test)]
mod math_design_render {
    use super::*;
    use crate::qa_render;
    use crate::theme::Theme;
    use kritzel_core::shape_recognition::RecognizedShape;

    /// Roots and integrals in three sizes for the design review (user wish 2026-12-12), drawn by the real renderer:
    /// `cargo test -p kritzel-desktop --lib math_glyph_designs -- --ignored`, image `target/onenote-qa/<name>.png`
    /// with `KRITZEL_DESIGN_NAME` (default `mathe-design`).
    #[test]
    #[ignore = "writes an image for the design review"]
    fn math_glyph_designs() {
        let name = std::env::var("KRITZEL_DESIGN_NAME").unwrap_or_else(|_| "mathe-design".into());
        let (w, h) = (1024.0, 704.0);
        let ink = 0xffd32f2f_u32 as i32 as i64;
        let shape = |kind: &'static str, x: f64, y: f64, sw: f64, sh: f64| -> Element {
            RecognizedShape {
                kind,
                points: vec![x, y, x + sw, y, x, y + sh],
            }
            .as_element(vec![x, y, x + sw, y, x, y + sh], "BALLPOINT", ink, 2.0)
        };
        let mut elements = Vec::new();
        // Roots: small, medium, large; then the variant with the tick at the end of the bar.
        for (kind, x, sw, sh) in [
            ("ROOT", 24.0, 60.0, 28.0),
            ("ROOT", 110.0, 140.0, 80.0),
            ("ROOT", 280.0, 330.0, 230.0),
            ("ROOT_HOOK", 640.0, 160.0, 80.0),
            ("ROOT_HOOK", 830.0, 170.0, 230.0),
        ] {
            elements.push(shape(kind, x, 30.0, sw, sh));
        }
        // Integrals: small, medium, large, then double, triple and contour integrals.
        for (kind, x, sw, sh) in [
            ("INTEGRAL", 30.0, 16.0, 40.0),
            ("INTEGRAL", 80.0, 40.0, 110.0),
            ("INTEGRAL", 150.0, 100.0, 300.0),
            ("IINT", 290.0, 90.0, 140.0),
            ("IIINT", 420.0, 120.0, 140.0),
            ("OINT", 580.0, 70.0, 140.0),
            ("SUM", 690.0, 110.0, 140.0),
            ("PRODUCT", 840.0, 110.0, 140.0),
        ] {
            elements.push(shape(kind, x, 380.0, sw, sh));
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        Theme::LIGHT.apply(&ctx);
        let textures = Textures::default();
        let mut output: Option<egui::FullOutput> = None;
        for frame in 0..2 {
            if let Some(out) = output.as_mut() {
                qa_render::upload(out);
            }
            output = Some(ctx.run_ui(qa_render::input(w, h, frame), |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect(), CornerRadius::ZERO, Color32::WHITE);
                let to_screen = |x: f32, y: f32| egui::pos2(x, y);
                for e in &elements {
                    ui.painter()
                        .add(element(e, 1.0, &to_screen, ui.painter(), &textures));
                }
            }));
        }
        qa_render::save(&ctx, output.unwrap(), w, h, &name);
    }
}
