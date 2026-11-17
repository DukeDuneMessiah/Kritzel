//! Kritzel patch: keeps the finished image of the window and redraws only what changed.
//!
//! A frame stacks several full-window layers, so nearly all of its GPU time goes into pixels that are the same as
//! in the frame before. Redrawing the changed region and copying the result to the surface image gives the same
//! pixels for a fraction of the work. See `render/frame_cost.rs` in `kritzel-desktop` for the measurement and for
//! the test that compares both ways pixel by pixel.
use crate::{Renderer, ScreenDescriptor};
use epaint::emath::{Rect, pos2};
use epaint::{ClippedPrimitive, Color32, Mesh, Primitive};
use std::sync::Mutex;

/// Below this margin a changed edge could round to a neighbouring pixel.
const MARGIN_PX: f32 = 2.;
/// With this much of the window changed, a full redraw is simpler and no slower.
const FULL_SHARE: f32 = 0.9;

#[derive(Clone, Copy)]
enum Pending {
    Clean,
    Part(Rect),
    All,
}

/// Pixels that change without any primitive changing, such as a native texture rendered in place.
static PENDING: Mutex<Pending> = Mutex::new(Pending::Clean);

/// The content of a texture changed. `None`: Its place on the window is not known, so redraw all of it.
pub fn invalidate(region: Option<Rect>) {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *pending = match (*pending, region) {
        (Pending::All, _) | (_, None) => Pending::All,
        (Pending::Clean, Some(region)) => Pending::Part(region),
        (Pending::Part(old), Some(region)) => Pending::Part(old.union(region)),
    };
}

/// Whether the present thread may draw images of its own. It reads the surface image for that and writes it back,
/// while a retained image only ever writes to it.
pub fn replay_possible(usage: wgpu::TextureUsages, has_waker: bool) -> bool {
    has_waker && usage.contains(wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST)
}

/// What a new frame needs drawn, compared with the image at hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Nothing,
    Part(Rect),
    All,
}

fn same(a: &ClippedPrimitive, b: &ClippedPrimitive) -> bool {
    a.clip_rect == b.clip_rect
        && match (&a.primitive, &b.primitive) {
            (Primitive::Mesh(a), Primitive::Mesh(b)) => a == b,
            _ => false,
        }
}

fn visible(job: &ClippedPrimitive) -> Option<Rect> {
    let Primitive::Mesh(mesh) = &job.primitive else {
        return None;
    };
    let mut bounds = Rect::NOTHING;
    for vertex in &mesh.vertices {
        bounds.extend_with(vertex.pos);
    }
    Some(bounds.intersect(job.clip_rect))
}

/// Triangles that differ between two meshes. Equal runs at their start and end stay out of the region,
/// even when an insertion moved the later triangles to other indices.
fn changed_triangles(old: &Mesh, new: &Mesh) -> Rect {
    let corner = |mesh: &'_ Mesh, triangle: usize, corner: usize| {
        mesh.indices
            .get(triangle * 3 + corner)
            .and_then(|&index| mesh.vertices.get(index as usize))
            .copied()
    };
    let equal = |a: usize, b: usize| (0..3).all(|c| corner(old, a, c) == corner(new, b, c));
    let (old_count, new_count) = (old.indices.len() / 3, new.indices.len() / 3);
    let shorter = old_count.min(new_count);
    let start = (0..shorter).take_while(|&t| equal(t, t)).count();
    let end = (0..shorter - start)
        .take_while(|&t| equal(old_count - 1 - t, new_count - 1 - t))
        .count();
    let mut bounds = Rect::NOTHING;
    for (mesh, count) in [(old, old_count), (new, new_count)] {
        for triangle in start..count - end {
            for c in 0..3 {
                if let Some(vertex) = corner(mesh, triangle, c) {
                    bounds.extend_with(vertex.pos);
                }
            }
        }
    }
    bounds
}

/// The region in which two frames differ.
pub fn compare(old: &[ClippedPrimitive], new: &[ClippedPrimitive]) -> Change {
    let start = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let (old, new) = (&old[start..], &new[start..]);
    let end = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    let (old, new) = (&old[..old.len() - end], &new[..new.len() - end]);
    let mut region = Rect::NOTHING;
    if old.len() == new.len() {
        for (a, b) in old.iter().zip(new) {
            match (&a.primitive, &b.primitive) {
                (Primitive::Mesh(mesh_a), Primitive::Mesh(mesh_b))
                    if a.clip_rect == b.clip_rect && mesh_a.texture_id == mesh_b.texture_id =>
                {
                    region = region.union(changed_triangles(mesh_a, mesh_b).intersect(a.clip_rect));
                }
                _ => {
                    let (Some(a), Some(b)) = (visible(a), visible(b)) else {
                        return Change::All;
                    };
                    region = region.union(a).union(b);
                }
            }
        }
    } else {
        for job in old.iter().chain(new) {
            let Some(visible) = visible(job) else {
                return Change::All;
            };
            region = region.union(visible);
        }
    }
    if region.is_positive() {
        Change::Part(region)
    } else {
        Change::Nothing
    }
}

/// The primitives inside `region`, in their order, after one that resets it to the clear color.
fn inside(new: &[ClippedPrimitive], region: Rect, clear: [f32; 4]) -> Vec<ClippedPrimitive> {
    let channel = |value: f32| (value * 255.).round() as u8;
    let color = Color32::from_rgb(channel(clear[0]), channel(clear[1]), channel(clear[2]));
    let mut reset = Mesh::default();
    reset.add_colored_rect(region, color);
    let mut jobs = vec![ClippedPrimitive {
        clip_rect: region,
        primitive: Primitive::Mesh(reset),
    }];
    jobs.extend(new.iter().filter_map(|job| {
        let clip_rect = job.clip_rect.intersect(region);
        (clip_rect.is_positive() && visible(job).is_none_or(|shown| shown.intersects(region))).then(
            || ClippedPrimitive {
                clip_rect,
                primitive: job.primitive.clone(),
            },
        )
    }));
    jobs
}

struct Image {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// The window as last drawn.
#[derive(Default)]
pub struct RetainedImage {
    image: Option<Image>,
    shown: Vec<ClippedPrimitive>,
    size: [u32; 2],
    pixels_per_point: f32,
    format: Option<wgpu::TextureFormat>,
    clear: [f32; 4],
}

impl RetainedImage {
    /// The unmodified UI image, also usable as a base for ink-only frames.
    pub fn texture(&self) -> Option<&wgpu::Texture> {
        self.image.as_ref().map(|image| &image.texture)
    }

    pub fn change(
        &self,
        new: &[ClippedPrimitive],
        screen: &ScreenDescriptor,
        format: wgpu::TextureFormat,
        clear: [f32; 4],
    ) -> Change {
        if self.image.is_none()
            || self.size != screen.size_in_pixels
            || self.pixels_per_point != screen.pixels_per_point
            || self.format != Some(format)
            || self.clear != clear
        {
            return Change::All;
        }
        let compared = compare(&self.shown, new);
        let pending = *PENDING.lock().unwrap_or_else(|e| e.into_inner());
        let window = Rect::from_min_size(
            pos2(0., 0.),
            epaint::emath::vec2(
                screen.size_in_pixels[0] as f32,
                screen.size_in_pixels[1] as f32,
            ) / screen.pixels_per_point,
        );
        let region = match (compared, pending) {
            (Change::All, _) | (_, Pending::All) => return Change::All,
            (Change::Nothing, Pending::Clean) => return Change::Nothing,
            (Change::Part(region), Pending::Clean) | (Change::Nothing, Pending::Part(region)) => {
                region
            }
            (Change::Part(a), Pending::Part(b)) => a.union(b),
        };
        // Whole pixels, so that every primitive is cut at the same edge.
        let ppp = screen.pixels_per_point;
        let margin = MARGIN_PX / ppp;
        let region = Rect::from_min_max(
            pos2(
                ((region.min.x - margin) * ppp).floor() / ppp,
                ((region.min.y - margin) * ppp).floor() / ppp,
            ),
            pos2(
                ((region.max.x + margin) * ppp).ceil() / ppp,
                ((region.max.y + margin) * ppp).ceil() / ppp,
            ),
        )
        .intersect(window);
        if !region.is_positive() {
            *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Pending::Clean;
            return Change::Nothing;
        }
        if region.area() >= window.area() * FULL_SHARE {
            Change::All
        } else {
            Change::Part(region)
        }
    }

    /// Brings the image up to date. Returns the command buffers to submit before `encoder`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        encoder: &mut wgpu::CommandEncoder,
        new: &[ClippedPrimitive],
        change: Change,
        screen: &ScreenDescriptor,
        format: wgpu::TextureFormat,
        clear: [f32; 4],
    ) -> Vec<wgpu::CommandBuffer> {
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Pending::Clean;
        if self.size != screen.size_in_pixels || self.format != Some(format) || self.image.is_none()
        {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("kritzel_retained"),
                size: wgpu::Extent3d {
                    width: screen.size_in_pixels[0],
                    height: screen.size_in_pixels[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.image = Some(Image { texture, view });
            self.size = screen.size_in_pixels;
            self.format = Some(format);
        }
        self.pixels_per_point = screen.pixels_per_point;
        self.clear = clear;
        let part;
        let (jobs, load): (&[ClippedPrimitive], _) = match change {
            Change::Nothing => return Vec::new(),
            Change::All => (
                new,
                wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(clear[0]),
                    g: f64::from(clear[1]),
                    b: f64::from(clear[2]),
                    a: f64::from(clear[3]),
                }),
            ),
            Change::Part(region) => {
                part = inside(new, region, clear);
                (&part, wgpu::LoadOp::Load)
            }
        };
        let commands = renderer.update_buffers(device, queue, encoder, jobs, screen);
        let Some(image) = &self.image else {
            return commands;
        };
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("kritzel_retained"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &image.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), jobs, screen);
        self.shown.clear();
        self.shown.extend_from_slice(new);
        commands
    }

    /// Hands the finished image to a surface image.
    pub fn copy_to(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::Texture) {
        if let Some(image) = &self.image {
            encoder.copy_texture_to_texture(
                image.texture.as_image_copy(),
                target.as_image_copy(),
                image.texture.size(),
            );
        }
    }
}
