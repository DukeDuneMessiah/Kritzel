//! Strokes as a triangle mesh (GPU), with pressure width and a soft edge.
//! Pen types and pressure curves like `widthFactor` in `kritzel-web/src/render.ts`.
//!
//! Prototype: belongs in `kritzel-engine` later (see ARCHITECTURE.md, section 2).

use eframe::egui::{Color32, Mesh, Pos2, Vec2, pos2};
use std::sync::Arc;
#[cfg(test)]
#[path = "ink_tests.rs"]
mod tests;

pub const HIGHLIGHTER_ALPHA: f32 = kritzel_core::marker::ALPHA;

/// Immutable stroke sections share their meshes; only the short tail is replaced.
/// The shared core keeps decimation, curves and seam normals consistent.
#[derive(Default)]
pub struct LiveMeshCache {
    key: Option<u64>,
    seen: usize,
    last_source: Option<[f64; 3]>,
    stream: kritzel_core::ink_geometry::StrokeTessellator,
    /// Pen effects of the current stroke (`ink_style`); created with the first point.
    style: Option<kritzel_core::ink_style::StrokeStyle>,
    chunks: Vec<Arc<Mesh>>,
    tail: Arc<Mesh>,
    /// Raw points whose smoothed final position is already in `stream` (`get_smoothed_stroke`).
    fed: usize,
}
impl LiveMeshCache {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Like [`Self::get_stroke`], but with the finished stroke's post-smoothing (`stroke_tools::post_smooth`) applied
    /// while writing, so small handwriting looks the same under the pen as after lifting it. A point's smoothed
    /// position is final once `margin` newer points exist; only those are fed into the stream. The newest points get
    /// a provisional smoothing and live in the replaceable tail. Per frame this touches only the new points plus a
    /// constant window, never the whole stroke.
    #[allow(clippy::too_many_arguments)]
    pub fn get_smoothed_stroke(
        &mut self,
        key: u64,
        pts: &[f64],
        pen: &str,
        c: i64,
        width: f64,
        zoom: f32,
        to_screen: impl Fn(f32, f32) -> Pos2,
        smoothing: u8,
    ) -> Vec<Arc<Mesh>> {
        let source = pts.as_chunks::<3>().0;
        if self.key != Some(key)
            || self.seen > source.len()
            || (self.seen > 0 && self.last_source != source.get(self.seen - 1).copied())
        {
            self.clear();
            self.key = Some(key);
        }
        if self.seen != source.len() {
            if self.seen == 0 {
                self.stream
                    .set_feather(kritzel_core::ink_geometry::zoomed_out_feather(
                        kritzel_core::ink_geometry::FEATHER,
                        zoom,
                    ));
                self.style = source.first().and_then(|p| {
                    kritzel_core::ink_style::StrokeStyle::new(
                        pen,
                        kritzel_core::ink_style::level(),
                        kritzel_core::ink_style::seed_of(p[0], p[1]),
                    )
                });
            }
            let n = source.len();
            // Influence radius of the smoothing: passes plus the corner detection around a point.
            let margin = usize::from(smoothing.min(3)) * 2 + 4;
            let from = self.fed.saturating_sub(margin);
            let mut window: Vec<f64> = pts[from * 3..].to_vec();
            let _ = kritzel_core::stroke_tools::post_smooth(&mut window, smoothing);
            let smoothed = window.as_chunks::<3>().0;
            let point_at = |style: &mut Option<kritzel_core::ink_style::StrokeStyle>, i: usize| {
                let p = &smoothed[i - from];
                let pos = to_screen(p[0] as f32, p[1] as f32);
                styled_point(
                    style,
                    p,
                    pos,
                    width as f32 * width_factor(pen, p[2] as f32) * zoom / 2.,
                    0.35,
                    zoom,
                    kritzel_core::ink_geometry::FEATHER,
                )
            };
            let final_count = n.saturating_sub(margin).max(self.fed);
            for i in self.fed..final_count {
                let point = point_at(&mut self.style, i);
                self.stream.push(point);
            }
            self.fed = final_count;
            let mut provisional_style = self.style.clone();
            let extra: Vec<kritzel_core::ink_geometry::Point> = (final_count..n)
                .map(|i| point_at(&mut provisional_style, i))
                .collect();
            self.seen = n;
            self.last_source = source.last().copied();
            let update = self.stream.take_update();
            self.chunks.extend(
                update
                    .prefix
                    .into_iter()
                    .map(|geometry| Arc::new(core_mesh(geometry, color(c, pen)))),
            );
            self.tail = Arc::new(core_mesh(self.stream.preview_tail(&extra), color(c, pen)));
        }
        self.chunks
            .iter()
            .cloned()
            .chain(std::iter::once(self.tail.clone()))
            .collect()
    }
    pub fn get_stroke(
        &mut self,
        key: u64,
        pts: &[f64],
        pen: &str,
        c: i64,
        width: f64,
        zoom: f32,
        to_screen: impl Fn(f32, f32) -> Pos2,
    ) -> Vec<Arc<Mesh>> {
        let source = pts.as_chunks::<3>().0;
        if self.key != Some(key)
            || self.seen > source.len()
            || (self.seen > 0 && self.last_source != source.get(self.seen - 1).copied())
        {
            self.clear();
            self.key = Some(key);
        }
        if self.seen != source.len() {
            if self.seen == 0 {
                self.stream
                    .set_feather(kritzel_core::ink_geometry::zoomed_out_feather(
                        kritzel_core::ink_geometry::FEATHER,
                        zoom,
                    ));
                self.style = source.first().and_then(|p| {
                    kritzel_core::ink_style::StrokeStyle::new(
                        pen,
                        kritzel_core::ink_style::level(),
                        kritzel_core::ink_style::seed_of(p[0], p[1]),
                    )
                });
            }
            for point in &source[self.seen..] {
                let pos = to_screen(point[0] as f32, point[1] as f32);
                self.stream.push(styled_point(
                    &mut self.style,
                    point,
                    pos,
                    width as f32 * width_factor(pen, point[2] as f32) * zoom / 2.,
                    0.35,
                    zoom,
                    kritzel_core::ink_geometry::FEATHER,
                ));
            }
            self.seen = source.len();
            self.last_source = source.last().copied();
            let update = self.stream.take_update();
            self.chunks.extend(
                update
                    .prefix
                    .into_iter()
                    .map(|geometry| Arc::new(core_mesh(geometry, color(c, pen)))),
            );
            self.tail = Arc::new(core_mesh(update.tail, color(c, pen)));
        }
        self.chunks
            .iter()
            .cloned()
            .chain(std::iter::once(self.tail.clone()))
            .collect()
    }
}

/// Point for the mesh: radius and edge opacity from the pen effects (`ink_style`), if the pen has any.
/// The live and the finished stroke call this with the same raw points in the same order.
/// Below 100 % zoom thin points get narrower or lighter instead of staying at `min_radius`
/// (`ink_geometry::zoomed_out`), so a zoomed-out page looks like its 100 % picture scaled down.
#[allow(clippy::too_many_arguments)]
fn styled_point(
    style: &mut Option<kritzel_core::ink_style::StrokeStyle>,
    raw: &[f64; 3],
    pos: Pos2,
    base_radius: f32,
    min_radius: f32,
    zoom: f32,
    feather: f32,
) -> kritzel_core::ink_geometry::Point {
    let shade = style
        .as_mut()
        .map_or(kritzel_core::ink_style::Shade::PLAIN, |s| {
            s.next(raw[0] as f32, raw[1] as f32, raw[2] as f32)
        });
    let (radius, alpha) = kritzel_core::ink_geometry::zoomed_out(
        base_radius * shade.radius,
        zoom,
        min_radius,
        feather,
    );
    let mut point = kritzel_core::ink_geometry::Point::new(pos.x, pos.y, radius);
    point.alpha_left = shade.alpha_left * alpha;
    point.alpha_right = shade.alpha_right * alpha;
    point
}

pub(crate) fn core_mesh(geometry: kritzel_core::ink_geometry::Geometry, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for (position, coverage) in geometry.positions.iter().zip(&geometry.coverage) {
        mesh.colored_vertex(
            pos2(position[0], position[1]),
            color.gamma_multiply(*coverage),
        );
    }
    mesh.indices = geometry.indices;
    mesh
}

/// Stroked shape polyline mesh with smooth round caps and round joins (matching freehand strokes and PDF `1 J 1 j`).
/// `zoom` only narrows the soft edge when zoomed out (`ink_geometry::zoomed_out_feather`).
pub(crate) fn polyline_mesh(points: &[Pos2], width: f32, color: Color32, zoom: f32) -> Mesh {
    let pts: Vec<[f32; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
    let half_width = (width / 2.0).max(0.35);
    core_mesh(
        kritzel_core::ink_geometry::stroke_polyline(
            &pts,
            half_width,
            kritzel_core::ink_geometry::zoomed_out_feather(
                kritzel_core::ink_geometry::FEATHER,
                zoom,
            ),
        ),
        color,
    )
}

/// Shared pressure curves in the Rust core.
pub fn width_factor(pen: &str, pressure: f32) -> f32 {
    kritzel_core::ink_geometry::width_factor(pen, pressure)
}

thread_local! {
    /// Dark reading view of the document alongside (`kritzel_core::paper::night`): set only while its pane draws.
    static NIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Switches the dark reading view for the ink drawn from now on in this thread; returns the previous state.
pub fn set_night(on: bool) -> bool {
    NIGHT.with(|n| n.replace(on))
}

/// Color from the format (ARGB as a signed 32-bit number). In the dark reading view the lightness is turned over
/// (highlighters keep their color, they are already light).
pub fn color(c: i64, pen: &str) -> Color32 {
    let c = c as u32;
    let mut a = ((c >> 24) & 255) as f32;
    let highlighter = pen == "HIGHLIGHTER";
    let night = NIGHT.with(std::cell::Cell::get);
    if highlighter {
        // On dark paper a see-through highlighter turns muddy: there it covers more.
        a *= if night {
            (HIGHLIGHTER_ALPHA * 1.8).min(0.75)
        } else {
            HIGHLIGHTER_ALPHA
        };
    }
    let mut rgb = [
        ((c >> 16) & 255) as u8,
        ((c >> 8) & 255) as u8,
        (c & 255) as u8,
    ];
    if !highlighter && night {
        rgb = kritzel_core::paper::night(rgb);
    }
    Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a as u8)
}

/// Points closer together than this many screen pixels are dropped (the pen delivers 133 points/s; with a slow hand
/// many are below one pixel apart). The first and last points stay.
const MIN_POINT_GAP: f32 = 1.2;

fn decimate(p: Vec<(Pos2, f32)>, gap: f32) -> Vec<(Pos2, f32)> {
    if p.len() <= 2 {
        return p;
    }
    let last = p[p.len() - 1];
    let mut out = Vec::with_capacity(p.len() / 2 + 2);
    out.push(p[0]);
    for q in &p[1..p.len() - 1] {
        if (q.0 - out[out.len() - 1].0).length() >= gap {
            out.push(*q);
        }
    }
    // Remove the second-to-last point if it lies almost on the last one (otherwise a kink appears).
    if out.len() > 1 && (last.0 - out[out.len() - 1].0).length() < gap * 0.5 {
        out.pop();
    }
    out.push(last);
    out
}

/// Width of the soft edge in screen pixels.
const FEATHER: f32 = 0.8;

fn mid(a: Pos2, b: Pos2) -> Pos2 {
    pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

/// Smoothed center line (quadratic curves through the midpoints, like the web app) with half width per point.
fn centerline(p: &[(Pos2, f32)]) -> Vec<(Pos2, f32)> {
    let n = p.len();
    if n < 3 {
        return p.to_vec();
    }
    let mut out = Vec::with_capacity(n * 4);
    out.push(p[0]);
    let mut start = p[0];
    for i in 1..n - 1 {
        let end = (mid(p[i].0, p[i + 1].0), (p[i].1 + p[i + 1].1) / 2.0);
        let ctrl = p[i];
        // Short pieces need no fine subdivision: fewer vertices, faster frames on full pages.
        let chord = (end.0 - start.0).length();
        let steps = if chord < 3.0 {
            1
        } else if chord < 8.0 {
            2
        } else {
            4
        };
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let u = 1.0 - t;
            let pos = pos2(
                u * u * start.0.x + 2.0 * u * t * ctrl.0.x + t * t * end.0.x,
                u * u * start.0.y + 2.0 * u * t * ctrl.0.y + t * t * end.0.y,
            );
            let hw = u * u * start.1 + 2.0 * u * t * ctrl.1 + t * t * end.1;
            out.push((pos, hw));
        }
        start = end;
    }
    out.push(p[n - 1]);
    out
}

/// Round cap (circle fan with a soft edge).
fn cap(mesh: &mut Mesh, c: Pos2, r: f32, col: Color32) {
    let segs = ((r * 1.5).ceil() as usize).clamp(8, 32);
    let center = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, col);
    for i in 0..=segs {
        let a = i as f32 / segs as f32 * std::f32::consts::TAU;
        let d = Vec2::angled(a);
        mesh.colored_vertex(c + d * r, col);
        mesh.colored_vertex(c + d * (r + FEATHER), Color32::TRANSPARENT);
    }
    for i in 0..segs as u32 {
        let (a, b) = (center + 1 + i * 2, center + 3 + i * 2);
        mesh.add_triangle(center, a, b);
        mesh.add_triangle(a, a + 1, b + 1);
        mesh.add_triangle(a, b + 1, b);
    }
}

/// Mesh of a stroke. `pts` = x, y, pressure in page points; `to_screen` maps to screen points, `zoom` = scale.
pub fn stroke_mesh(
    pts: &[f64],
    pen: &str,
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
) -> Mesh {
    stroke_mesh_min(
        pts,
        pen,
        c,
        width,
        zoom,
        to_screen,
        0.35,
        kritzel_core::ink_geometry::FEATHER,
    )
}

/// Like [`stroke_mesh`], with a selectable minimum radius in points. Thumbnails (notebook cards, sidebar) need
/// a small value, otherwise strokes get too thick at small scales and handwriting merges into blobs.
pub fn stroke_mesh_min(
    pts: &[f64],
    pen: &str,
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
    min_radius: f32,
    feather: f32,
) -> Mesh {
    stroke_mesh_end(
        pts,
        pen,
        c,
        width,
        zoom,
        to_screen,
        min_radius,
        feather,
        kritzel_core::ink_style::level(),
        true,
    )
}

/// Like [`stroke_mesh_min`]; `end_dot` = false omits the fountain pen's ink dot at the stroke end, so the
/// finished stroke looks exactly like the live one (compared in a test).
#[allow(clippy::too_many_arguments)]
fn stroke_mesh_end(
    pts: &[f64],
    pen: &str,
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
    min_radius: f32,
    feather: f32,
    level: kritzel_core::ink_style::StyleLevel,
    end_dot: bool,
) -> Mesh {
    if pen == "HIGHLIGHTER" {
        return marker_mesh(pts, c, width, zoom, to_screen, &[]);
    }
    let raw = pts.as_chunks::<3>().0;
    let mut style = raw.first().and_then(|p| {
        let style = kritzel_core::ink_style::StrokeStyle::new(
            pen,
            level,
            kritzel_core::ink_style::seed_of(p[0], p[1]),
        )?;
        // Only the finished stroke knows the end (fountain pen end dot checks `ink_style::end_dot()` itself;
        // brush and true ballpoint always apply their lift-off taper on finished strokes).
        Some(if end_dot {
            style.with_total(raw.len())
        } else {
            style
        })
    });
    let points: Vec<_> = raw
        .iter()
        .map(|point| {
            let pos = to_screen(point[0] as f32, point[1] as f32);
            styled_point(
                &mut style,
                point,
                pos,
                width as f32 * width_factor(pen, point[2] as f32) * zoom / 2.,
                min_radius,
                zoom,
                feather,
            )
        })
        .collect();
    let line = kritzel_core::ink_geometry::centerline(&points);
    core_mesh(
        kritzel_core::ink_geometry::tessellate_span_feather(
            &line,
            0,
            line.len().saturating_sub(1),
            true,
            true,
            kritzel_core::ink_geometry::zoomed_out_feather(feather, zoom),
        ),
        color(c, pen),
    )
}

/// Line style of a stroke or shape (bits 0-3 of `d`): 0 solid, 1 dashed, 2 dotted, 3 dash-dot.
pub fn dash_kind(d: Option<i64>) -> i64 {
    d.unwrap_or(0) & 0xF
}

/// Pattern like Android `PageRenderer.dashIntervals` (page points, alternating dash and gap) at width `w`.
pub(crate) fn dash_pattern(kind: i64, w: f32) -> Vec<f32> {
    let gap = w * 1.6 + 3.0;
    match kind {
        1 => vec![w * 3.0 + 6.0, gap + w * 0.6],
        2 => vec![0.1, w * 2.2 + 3.0],
        _ => vec![w * 3.0 + 6.0, gap, 0.1, gap],
    }
}

/// Pressure whose width a dashed, dotted or dash-dotted stroke gets ([`dashed_stroke_mesh`]).
const DASH_PRESSURE: f32 = 0.5;

/// Actual width of patterned ink, shared by freehand strokes and shapes recognized from them.
pub(crate) fn patterned_width(pen: &str, width: f32) -> f32 {
    width * width_factor(pen, DASH_PRESSURE)
}

/// Dashed, dotted or dash-dotted stroke in one pass with constant width and round caps like the solid
/// line. The pattern runs in page points and grows with zoom.
#[allow(clippy::too_many_arguments)]
pub fn dashed_stroke_mesh(
    pts: &[f64],
    pen: &str,
    c: i64,
    width: f64,
    kind: i64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
    min_radius: f32,
    feather: f32,
) -> Mesh {
    let raw = pts.as_chunks::<3>().0;
    let mut mesh = Mesh::default();
    if raw.len() < 2 {
        return mesh;
    }
    // Width at medium pressure, not the mean pressure of the points so far: the pattern runs along the arc length,
    // so with a mean every new point rescaled all dashes and dots behind the pen and they crawled along the line while
    // writing (user report 2026-12-12, worst with fountain pen and brush, whose width follows the pressure most).
    let w = patterned_width(pen, width as f32);
    let (radius, alpha) =
        kritzel_core::ink_geometry::zoomed_out(w * zoom / 2.0, zoom, min_radius, feather);
    let line: Vec<Pos2> = raw
        .iter()
        .map(|p| to_screen(p[0] as f32, p[1] as f32))
        .collect();
    let pattern: Vec<f32> = dash_pattern(kind, w)
        .iter()
        .map(|v| (v * zoom).max(0.05))
        .collect();
    let color = color(c, pen);
    let mut flush = |span: &mut Vec<Pos2>| {
        if span.is_empty() {
            return;
        }
        let points: Vec<kritzel_core::ink_geometry::Point> = span
            .iter()
            .map(|p| {
                let mut point = kritzel_core::ink_geometry::Point::new(p.x, p.y, radius);
                point.alpha_left = alpha;
                point.alpha_right = alpha;
                point
            })
            .collect();
        let last = points.len() - 1;
        let geometry = kritzel_core::ink_geometry::tessellate_span_feather(
            &points,
            0,
            last,
            true,
            true,
            kritzel_core::ink_geometry::zoomed_out_feather(feather, zoom),
        );
        let part = core_mesh(geometry, color);
        let offset = mesh.vertices.len() as u32;
        mesh.vertices.extend(part.vertices);
        mesh.indices.extend(part.indices.iter().map(|i| i + offset));
        span.clear();
    };
    let mut index = 0usize;
    let mut left = pattern[0];
    let mut on = true;
    let mut span: Vec<Pos2> = Vec::new();
    if on {
        span.push(line[0]);
    }
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b - a).length();
        if length <= f32::EPSILON {
            continue;
        }
        let mut done = 0.0;
        while length - done > left {
            done += left;
            let at = a + (b - a) * (done / length);
            if on {
                span.push(at);
                flush(&mut span);
            }
            index = (index + 1) % pattern.len();
            left = pattern[index];
            on = !on;
            if on {
                span.push(at);
            }
        }
        left -= length - done;
        if on {
            span.push(b);
        }
    }
    if on {
        flush(&mut span);
    }
    mesh
}

/// The marker and its predicted tip are drawn in one mesh, without a double end cap at the joint.
pub fn marker_mesh(
    pts: &[f64],
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
    tail: &[(Pos2, f32)],
) -> Mesh {
    let raw: Vec<_> = pts
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| (to_screen(p[0] as f32, p[1] as f32), 1.))
        .collect();
    let line = centerline(&decimate(raw, MIN_POINT_GAP));
    let mut points: Vec<_> = line
        .iter()
        .map(|(p, _)| kritzel_core::marker::Point {
            x: p.x,
            y: p.y,
            opacity: 1.,
        })
        .collect();
    points.extend(
        tail.iter()
            .skip(1)
            .map(|(p, opacity)| kritzel_core::marker::Point {
                x: p.x,
                y: p.y,
                opacity: *opacity,
            }),
    );
    let geometry = kritzel_core::marker::tessellate_flat(
        &points,
        (width as f32 * zoom / 2.).max(0.35),
        FEATHER,
    );
    let col = color(c, "HIGHLIGHTER");
    let mut mesh = Mesh::default();
    for (p, opacity) in geometry.positions.iter().zip(&geometry.opacities) {
        mesh.colored_vertex(pos2(p[0], p[1]), col.gamma_multiply(*opacity));
    }
    mesh.indices = geometry.indices;
    mesh
}

/// Live highlighter for its own GPU layer: the same center line as [`marker_mesh`], but opaque and without
/// merging the area (`tessellate` instead of `tessellate_flat`). Overlaps are invisible when opaque; the layer is
/// then drawn with the marker's opacity ([`crate::render::MarkerLayer`]) and looks like the merged
/// area. This saves the per-frame merge, which grows steeply with stroke length (800 points: 5.2 instead of 0.07 ms).
/// Returns the mesh and the opacity (0-255) of the marker color.
pub fn marker_mesh_opaque(
    pts: &[f64],
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
    tail: &[(Pos2, f32)],
) -> (Mesh, u8) {
    let raw: Vec<_> = pts
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| (to_screen(p[0] as f32, p[1] as f32), 1.))
        .collect();
    let line = centerline(&decimate(raw, MIN_POINT_GAP));
    let mut points: Vec<_> = line
        .iter()
        .map(|(p, _)| kritzel_core::marker::Point {
            x: p.x,
            y: p.y,
            opacity: 1.,
        })
        .collect();
    points.extend(
        tail.iter()
            .skip(1)
            .map(|(p, opacity)| kritzel_core::marker::Point {
                x: p.x,
                y: p.y,
                opacity: *opacity,
            }),
    );
    let geometry =
        kritzel_core::marker::tessellate(&points, (width as f32 * zoom / 2.).max(0.35), FEATHER);
    let [r, g, b, a] = color(c, "HIGHLIGHTER").to_srgba_unmultiplied();
    let opaque = Color32::from_rgb(r, g, b);
    let mut mesh = Mesh::default();
    for (p, opacity) in geometry.positions.iter().zip(&geometry.opacities) {
        mesh.colored_vertex(pos2(p[0], p[1]), opaque.gamma_multiply(*opacity));
    }
    mesh.indices = geometry.indices;
    (mesh, a)
}

/// Several polylines of a highlighter (arrow: shaft and head) as one even area.
pub fn marker_paths_mesh(
    paths: &[Vec<[f64; 2]>],
    c: i64,
    width: f64,
    zoom: f32,
    to_screen: impl Fn(f32, f32) -> Pos2,
) -> Mesh {
    let lines: Vec<Vec<kritzel_core::marker::Point>> = paths
        .iter()
        .map(|path| {
            let raw: Vec<_> = path
                .iter()
                .map(|p| (to_screen(p[0] as f32, p[1] as f32), 1.))
                .collect();
            centerline(&decimate(raw, MIN_POINT_GAP))
                .iter()
                .map(|(p, _)| kritzel_core::marker::Point {
                    x: p.x,
                    y: p.y,
                    opacity: 1.,
                })
                .collect()
        })
        .collect();
    let geometry = kritzel_core::marker::tessellate_flat_paths(
        &lines,
        (width as f32 * zoom / 2.).max(0.35),
        FEATHER,
    );
    let col = color(c, "HIGHLIGHTER");
    let mut mesh = Mesh::default();
    for (p, opacity) in geometry.positions.iter().zip(&geometry.opacities) {
        mesh.colored_vertex(pos2(p[0], p[1]), col.gamma_multiply(*opacity));
    }
    mesh.indices = geometry.indices;
    mesh
}

/// Opacity of the predicted piece at its start and at the tip.
/// Strong differences from the real ink pulse as soon as real points catch up with the tip.
pub const TAIL_ALPHA: (f32, f32) = (1.0, 0.72);
/// Control points of the predicted piece.
pub const TAIL_STEPS: usize = 6;
/// Faint lead up to the pen's likely position. If the prediction is off, that is
/// barely noticeable at this opacity. If it is right, no piece is missing between the tip and the pen.
pub const GHOST_STEPS: usize = 4;
pub const GHOST_END_ALPHA: f32 = 0.2;
pub const TAIL_POINTS: usize = TAIL_STEPS + GHOST_STEPS + 1;

pub type TailPoints = [(Pos2, f32); TAIL_POINTS];

/// Tip of a frame starting at the last real point `start`. `map` maps a path in caller coordinates
/// to the screen. Result: points with opacity, their count and the safe lead in ms.
pub fn fill_tail(
    trajectory: &kritzel_core::predict::Trajectory,
    age_ms: f64,
    latency_ms: f64,
    start: Pos2,
    map: impl Fn((f64, f64)) -> Option<Pos2>,
) -> Option<(TailPoints, usize, f64)> {
    let lead = trajectory.lead_ms(age_ms, latency_ms);
    let reach = trajectory.reach_ms(age_ms, latency_ms);
    if reach <= 0. {
        return None;
    }
    let (from, to) = TAIL_ALPHA;
    let mut points = [(start, from); TAIL_POINTS];
    let mut count = 1;
    for i in 1..=TAIL_STEPS {
        let f = i as f32 / TAIL_STEPS as f32;
        let Some(pos) = map(trajectory.displacement(lead * f64::from(f))) else {
            return (count >= 2).then_some((points, count, lead));
        };
        points[count] = (pos, from + (to - from) * f.powf(0.8));
        count += 1;
    }
    static GHOST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ghost = *GHOST.get_or_init(|| std::env::var("KRITZEL_TAIL_GHOST").as_deref() != Ok("0"));
    if ghost && reach > lead + 2. {
        // The safe part and the likely path diverge. The offset fades out toward the end.
        let safe = trajectory.displacement(lead);
        let likely = trajectory.likely_displacement(lead);
        for i in 1..=GHOST_STEPS {
            let f = i as f64 / GHOST_STEPS as f64;
            let d = trajectory.likely_displacement(lead + (reach - lead) * f);
            let shifted = (
                d.0 + (safe.0 - likely.0) * (1. - f),
                d.1 + (safe.1 - likely.1) * (1. - f),
            );
            let Some(pos) = map(shifted) else {
                break;
            };
            points[count] = (pos, to + (GHOST_END_ALPHA - to) * f as f32);
            count += 1;
        }
    }
    (count >= 2).then_some((points, count, lead))
}
/// The tip is slightly thicker than the stroke. Small sideways corrections of the prediction
/// thus stay within the width and do not show up as jitter at the edge.
pub const TIP_GROWTH: (f32, f32) = (0.3, 0.16);

/// Predicted piece as a continuous strip. Screen position and opacity per point.
/// `hw`: half width of the last real point.
pub fn tail_mesh(points: &[(Pos2, f32)], hw: f32, base: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    if points.len() < 2 {
        return mesh;
    }
    let growth = TIP_GROWTH.0.max(hw * TIP_GROWTH.1);
    let last = (points.len() - 1) as f32;
    let radius = |i: usize| {
        let f = (i as f32 / (last * 0.5)).min(1.);
        hw + growth * f * f * (3. - 2. * f)
    };
    for (i, &(pos, alpha)) in points.iter().enumerate() {
        let prev = points[i.saturating_sub(1)].0;
        let next = points[(i + 1).min(points.len() - 1)].0;
        let dir = (next - prev).normalized();
        let nrm = if dir.is_finite() && dir != Vec2::ZERO {
            dir.rot90()
        } else {
            Vec2::X
        };
        let hw = radius(i);
        let col = base.gamma_multiply(alpha.clamp(0.0, 1.0));
        mesh.colored_vertex(pos + nrm * (hw + FEATHER), Color32::TRANSPARENT);
        mesh.colored_vertex(pos + nrm * hw, col);
        mesh.colored_vertex(pos - nrm * hw, col);
        mesh.colored_vertex(pos - nrm * (hw + FEATHER), Color32::TRANSPARENT);
    }
    for i in 0..(points.len() as u32 - 1) {
        let (a, b) = (i * 4, (i + 1) * 4);
        for k in 0..3 {
            mesh.add_triangle(a + k, b + k, b + k + 1);
            mesh.add_triangle(a + k, b + k + 1, a + k + 1);
        }
    }
    let (pos, alpha) = points[points.len() - 1];
    cap(
        &mut mesh,
        pos,
        radius(points.len() - 1),
        base.gamma_multiply(alpha.clamp(0.0, 1.0)),
    );
    mesh
}

#[cfg(test)]
mod dash_tests {
    use super::*;

    #[test]
    fn dashed_and_dotted_strokes_break_into_several_pieces() {
        let pts = [0.0, 0.0, 0.5, 200.0, 0.0, 0.5];
        let to_screen = |x: f32, y: f32| pos2(x, y);
        let solid = stroke_mesh(&pts, "BALLPOINT", -16777216, 2.0, 1.0, to_screen);
        for kind in 1..=3 {
            let dashed = dashed_stroke_mesh(
                &pts,
                "BALLPOINT",
                -16777216,
                2.0,
                kind,
                1.0,
                to_screen,
                0.35,
                0.8,
            );
            assert!(
                dashed.vertices.len() > solid.vertices.len(),
                "Strichart {kind}: mehrere Stücke"
            );
            assert!(
                dashed
                    .indices
                    .iter()
                    .all(|i| (*i as usize) < dashed.vertices.len())
            );
            let right = dashed
                .vertices
                .iter()
                .map(|v| v.pos.x)
                .fold(f32::MIN, f32::max);
            assert!(right <= 203.0, "Muster überschreitet das Strichende nicht");
        }
        assert_eq!(
            dash_kind(Some(0x11)),
            1,
            "Bit 4 (eckige Enden) zählt nicht zur Strichart"
        );
    }

    /// User report 2026-12-12: the dots of a dotted pen crawled along the line while writing, because the pattern
    /// followed the mean pressure of all points so far. Points already drawn must stay where they are.
    #[test]
    fn dashes_and_dots_behind_the_pen_stay_in_place_while_the_stroke_grows() {
        let to_screen = |x: f32, y: f32| pos2(x, y);
        for pen in ["BALLPOINT", "FOUNTAIN", "BRUSH"] {
            for kind in 1..=3 {
                // Light touchdown, then firm pressure: the old mean rose with every point.
                let mut pts = Vec::new();
                let mut previous: Option<Mesh> = None;
                for i in 0..=60 {
                    let pressure = (0.1 + i as f64 / 40.0).min(1.0);
                    pts.extend([i as f64 * 5.0, 0.0, pressure]);
                    let mesh = dashed_stroke_mesh(
                        &pts, pen, -16777216, 3.0, kind, 1.0, to_screen, 0.35, 0.8,
                    );
                    if let Some(before) = &previous {
                        // Everything that lay before the last old point is unchanged.
                        let end = (i as f32 - 1.0) * 5.0 - 12.0;
                        let left = |m: &Mesh| -> Vec<(i32, i32)> {
                            let mut v: Vec<_> = m
                                .vertices
                                .iter()
                                .filter(|v| v.pos.x < end)
                                .map(|v| ((v.pos.x * 100.0) as i32, (v.pos.y * 100.0) as i32))
                                .collect();
                            v.sort_unstable();
                            v
                        };
                        assert_eq!(left(before), left(&mesh), "{pen} {kind} at point {i}");
                    }
                    previous = Some(mesh);
                }
            }
        }
    }
}
