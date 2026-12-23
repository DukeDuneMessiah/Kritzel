//! Free domains use disjoint, non-crossing contours. Even-odd nesting permits holes and islands.
//! Integrate horizontal spans between successive vertex levels. Reuse the same spans for the mesh.
use super::{
    integral::{Integral, Plot, Profile},
    Geo, Glyphs, Out,
};
use crate::plot_expression::Expression;
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, rc::Rc};

type Pt = [f64; 2];
type Vertex = [f64; 3];
const MAX: usize = 192;
const BLUE: i64 = 0xff2864b7u32 as i32 as i64;
const TEAL: i64 = 0xff00887du32 as i32 as i64;
const ORANGE: i64 = 0xffdf6228u32 as i32 as i64;
const LIGHT: i64 = 0xff91afc9u32 as i32 as i64;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub formula: String,
    pub contours: Vec<Vec<Pt>>,
}

fn edges(q: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> + '_ {
    q.iter().copied().zip(q.iter().copied().cycle().skip(1))
}

fn cross(a: Pt, b: Pt, c: Pt) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn intersects(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    (0..2).all(|k| a[k].min(b[k]) <= c[k].max(d[k]) && c[k].min(d[k]) <= a[k].max(b[k]))
        && cross(a, b, c) * cross(a, b, d) <= 0.
        && cross(c, d, a) * cross(c, d, b) <= 0.
}

fn signed_area(q: &[Pt]) -> f64 {
    edges(q)
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        / 2.
}

fn distance(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn valid(contours: &[Vec<Pt>]) -> bool {
    if contours.len() > 12 || contours.iter().map(Vec::len).sum::<usize>() > MAX {
        return false;
    }
    for (n, q) in contours.iter().enumerate() {
        if q.len() < 3
            || q.iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 1000.)
            || signed_area(q).abs() < 1e-9
        {
            return false;
        }
        for (i, (a, b)) in edges(q).enumerate() {
            if distance(a, b) < 1e-8 {
                return false;
            }
            if edges(q)
                .enumerate()
                .skip(i + 2)
                .any(|(j, (c, d))| !(i == 0 && j + 1 == q.len()) && intersects(a, b, c, d))
            {
                return false;
            }
            if contours[..n]
                .iter()
                .any(|other| edges(other).any(|(c, d)| intersects(a, b, c, d)))
            {
                return false;
            }
        }
    }
    true
}

fn orient(contours: &mut [Vec<Pt>]) {
    for i in 0..contours.len() {
        let [x, y] = contours[i][0];
        let depth = contours
            .iter()
            .enumerate()
            .filter(|(j, c)| *j != i && crate::geom::in_poly(x, y, c.as_flattened()))
            .count();
        if (signed_area(&contours[i]) > 0.) != depth.is_multiple_of(2) {
            contours[i].reverse();
        }
    }
}

impl Region {
    pub fn read(v: &serde_json::Value) -> Option<Self> {
        let r: Self = serde_json::from_value(v.clone()).ok()?;
        (r.formula.len() <= 256
            && r.contours.iter().all(|q| q.len() >= 3)
            && r.contours.len() <= 12
            && r.contours.iter().map(Vec::len).sum::<usize>() <= MAX)
            .then_some(r)
    }

    pub fn active(&self, p: Plot) -> bool {
        p.kind != Integral::Sphere
            && (!self.contours.is_empty()
                || (p.kind != Integral::Boundary && !self.formula.is_empty()))
    }

    pub fn with_loop(&self, mut q: Vec<Pt>, append: bool) -> Option<Self> {
        let mut next = self.clone();
        if !append {
            next.contours.clear();
        }
        if q.len() > 1 && q.first() == q.last() {
            q.pop();
        }
        next.contours.push(q);
        if !valid(&next.contours) {
            return None;
        }
        orient(&mut next.contours);
        Some(next)
    }

    /// Sample an x-simple domain as a polygon. Collapse shared tips, e.g. for y=x² to y=x.
    pub fn between(
        &self,
        lo: f64,
        hi: f64,
        lower: &str,
        upper: &str,
        append: bool,
    ) -> Option<Self> {
        if !(lo.is_finite() && hi.is_finite() && hi > lo) {
            return None;
        }
        let a = Expression::parse(lower)?;
        let b = Expression::parse(upper)?;
        let mut q = Vec::new();
        let mut top = Vec::new();
        for i in 0..=80 {
            let x = if i == 80 {
                hi
            } else {
                lo + (hi - lo) * i as f64 / 80.
            };
            let (l, h) = (a.value(x), b.value(x));
            if !l.is_finite() || !h.is_finite() || h < l || (i != 0 && i != 80 && h - l < 1e-8) {
                return None;
            }
            q.push([x, l]);
            if (h - l) > 1e-8 {
                top.push([x, h]);
            }
        }
        q.extend(top.into_iter().rev());
        q.push(q[0]);
        let idx = crate::stroke_tools::simplify_indices(q.as_flattened(), (hi - lo) * 1e-6).ok()?;
        self.with_loop(idx.into_iter().map(|i| q[i]).collect(), append)
    }

    /// Snap only the closing gap. A deliberate open stroke is never completed across the domain.
    pub fn traced(&self, path: &[Pt], tolerance: f64, append: bool) -> Result<Self, &'static str> {
        if path.len() < 4 || distance(path[0], *path.last().unwrap()) > tolerance {
            return Err("Umriss am Startpunkt schliessen");
        }
        let mut raw = path.to_vec();
        *raw.last_mut().unwrap() = raw[0];
        let indices = crate::stroke_tools::simplify_indices(raw.as_flattened(), tolerance * 0.08)
            .map_err(|_| "Umriss prüfen")?;
        let q: Vec<_> = indices.iter().map(|&i| raw[i]).collect();
        if signed_area(&q).abs() < tolerance * tolerance * 0.3 {
            return Err("Grösseren Umriss zeichnen");
        }
        self.with_loop(q, append)
            .ok_or("Einfacher zeichnen und keine Ränder kreuzen")
    }

    pub fn value(&self, p: Plot) -> Option<f64> {
        if !self.active(p) {
            return Some(p.value());
        }
        let mesh = self.mesh(p)?;
        let v = if p.flux && p.kind == Integral::Surface || p.kind == Integral::Boundary {
            mesh.area
        } else {
            mesh.value
        };
        Some(
            if p.reverse && (p.kind == Integral::Boundary || p.flux && p.kind == Integral::Surface)
            {
                -v
            } else {
                v
            },
        )
    }

    fn mesh(&self, p: Plot) -> Option<Rc<Mesh>> {
        // Camera-only edits never repeat quadrature. Bound the working set independently of page size.
        thread_local! {static LAST:RefCell<Vec<Cache>>=const{RefCell::new(Vec::new())};}
        let key = Plot {
            yaw: 0.,
            elevation: 0.,
            reverse: false,
            flux: false,
            guides: false,
            ..p
        };
        LAST.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some(hit) = cache.iter().find(|e| e.p == key && e.region == *self) {
                return hit.mesh.clone();
            }
            let mesh = Mesh::build(self, key).map(Rc::new);
            if cache.len() >= 4 {
                cache.remove(0);
            }
            cache.push(Cache {
                p: key,
                region: self.clone(),
                mesh: mesh.clone(),
            });
            mesh
        })
    }
}

struct Cache {
    p: Plot,
    region: Region,
    mesh: Option<Rc<Mesh>>,
}
struct Mesh {
    lines: Vec<Vec<Vertex>>,
    rims: Vec<Vec<Vertex>>,
    area: f64,
    value: f64,
    extent: f64,
    normal: Option<(Vertex, Vertex)>,
}

fn spans(contours: &[Vec<Pt>], y: f64, k: usize) -> Vec<f64> {
    let mut cuts = vec![];
    for (a, b) in contours.iter().flat_map(|q| edges(q)) {
        if (a[k] > y) != (b[k] > y) {
            cuts.push(a[1 - k] + (b[1 - k] - a[1 - k]) * (y - a[k]) / (b[k] - a[k]));
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts
}

fn sector(p: Plot) -> Vec<Pt> {
    let mut q = Vec::new();
    if p.sweep < 360. {
        q.push([0., 0.]);
    }
    for i in 0..=96 {
        if i == 96 && p.sweep == 360. {
            break;
        }
        let a = p.sweep.to_radians() * i as f64 / 96.;
        q.push([p.radius * a.cos(), p.radius * a.sin()]);
    }
    q
}

impl Mesh {
    fn build(region: &Region, p: Plot) -> Option<Self> {
        if !valid(&region.contours) {
            return None;
        }
        let mut loops = region.contours.clone();
        let polar = loops.is_empty();
        if polar {
            loops.push(sector(p));
        } else {
            orient(&mut loops);
        }
        let expr = if region.formula.is_empty() || p.kind == Integral::Boundary {
            None
        } else {
            Some(Expression::parse_xy(&region.formula)?)
        };
        let f = |x: f64, y: f64| {
            let t = x.hypot(y) / p.radius;
            let z = if p.kind == Integral::Boundary {
                0.
            } else if let Some(e) = &expr {
                e.at(x, y)
            } else {
                p.height
                    * match p.profile {
                        Profile::Plane => 1.,
                        Profile::Cone => 1. - t,
                        Profile::Paraboloid => 1. - t * t,
                    }
            };
            (z.is_finite() && z.abs() <= 1e8).then_some(z)
        };
        let bounds = |k: usize| {
            loops
                .iter()
                .flatten()
                .map(|a| a[k])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                    (lo.min(x), hi.max(x))
                })
        };
        let (xl, xh) = bounds(0);
        let (yl, yh) = bounds(1);
        let width = (xh - xl).max(yh - yl);
        let eps = width * 1e-5;
        let mut value = 0.;
        let mut normal = None;
        let mut count = 0;
        let mut integrate = |x: f64, y: f64, weight: f64| -> Option<()> {
            count += 1;
            if count > 16000 {
                return None;
            }
            let z = f(x, y)?;
            let v = if p.kind == Integral::Surface {
                let diff = |a: Option<f64>, b: Option<f64>| match (a, b) {
                    (Some(l), Some(r)) => Some((r - l) / (2. * eps)),
                    (Some(l), None) => Some((z - l) / eps),
                    (None, Some(r)) => Some((r - z) / eps),
                    _ => None,
                };
                let dx = diff(f(x - eps, y), f(x + eps, y))?;
                let dy = diff(f(x, y - eps), f(x, y + eps))?;
                let m = 1_f64.hypot(dx).hypot(dy);
                if normal.is_none() || count == 280 {
                    normal = Some(([x, y, z], [-dx / m, -dy / m, 1. / m]));
                }
                m
            } else {
                z
            };
            value += v * weight;
            Some(())
        };
        // Two-point Gaussian quadrature in each dimension. Split polygon strips at every vertex
        // so the active edges are affine throughout a strip, including narrow holes.
        let gauss = [0.5 - 0.5 / 3_f64.sqrt(), 0.5 + 0.5 / 3_f64.sqrt()];
        let area = if polar {
            let da = p.sweep.to_radians() / 32.;
            let dr = p.radius / 16.;
            for i in 0..32 {
                for u in gauss {
                    let (s, c) = ((i as f64 + u) * da).sin_cos();
                    for j in 0..16 {
                        for v in gauss {
                            let r = (j as f64 + v) * dr;
                            integrate(c * r, s * r, r * da * dr / 4.)?;
                        }
                    }
                }
            }
            p.sweep.to_radians() * p.radius.powi(2) / 2.
        } else {
            let mut ys: Vec<_> = loops.iter().flatten().map(|q| q[1]).collect();
            ys.sort_by(f64::total_cmp);
            ys.dedup();
            for ab in ys.windows(2) {
                let ny = ((ab[1] - ab[0]) * 20. / width).ceil() as usize;
                let dy = (ab[1] - ab[0]) / ny as f64;
                for i in 0..ny {
                    for v in gauss {
                        let y = ab[0] + (i as f64 + v) * dy;
                        for &[l, r] in spans(&loops, y, 1).as_chunks::<2>().0 {
                            let nx = (((r - l) * 16. / width).ceil() as usize).max(1);
                            let dx = (r - l) / nx as f64;
                            for j in 0..nx {
                                for u in gauss {
                                    integrate(l + (j as f64 + u) * dx, y, dx * dy / 4.)?;
                                }
                            }
                        }
                    }
                }
            }
            loops.iter().map(|q| signed_area(q)).sum()
        };
        let mut lines = Vec::new();
        for k in 0..2 {
            let (lo, hi) = bounds(k);
            for i in 0..18 {
                let fixed = lo + (i as f64 + 0.5) * (hi - lo) / 18.;
                for &[l, r] in spans(&loops, fixed, k).as_chunks::<2>().0 {
                    let mut line = Vec::new();
                    let n = (((r - l) * 36. / width).ceil() as usize).max(2);
                    for j in 0..=n {
                        let t = l + (r - l) * j as f64 / n as f64;
                        let (x, y) = if k == 0 { (fixed, t) } else { (t, fixed) };
                        line.push([x, y, f(x, y)?]);
                    }
                    lines.push(line);
                }
            }
        }
        let mut rims = vec![];
        for q in &loops {
            let mut rim = vec![];
            for (a, b) in edges(q) {
                let n = ((distance(a, b) * 36. / width).ceil() as usize).max(1);
                for i in 0..n {
                    let t = i as f64 / n as f64;
                    let x = a[0] + t * (b[0] - a[0]);
                    let y = a[1] + t * (b[1] - a[1]);
                    rim.push([x, y, f(x, y)?]);
                }
            }
            rim.push(rim[0]);
            rims.push(rim);
        }
        let extent = lines
            .iter()
            .chain(&rims)
            .flatten()
            .map(|q| q[0].hypot(q[1]).hypot(q[2]))
            .fold(1e-6, f64::max);
        value.is_finite().then_some(Self {
            lines,
            rims,
            extent,
            area,
            value,
            normal,
        })
    }
}

pub(super) fn draw(p: Plot, d: &Geo, g: &Glyphs, o: &mut Out) {
    let Some(mesh) = d.spec.region.mesh(p) else {
        return;
    };
    o.sketch = None;
    let unit = d.w.min(d.h);
    let w = unit * 0.004;
    let scale = unit * 0.38 / mesh.extent;
    let (sn, cs) = p.yaw.to_radians().sin_cos();
    let (s, c) = p.elevation.to_radians().sin_cos();
    let project = |[x, y, z]: Vertex| {
        [
            d.cx() + scale * (cs * x - sn * y),
            d.cy() - scale * (s * (sn * x + cs * y) + c * z),
        ]
    };
    let path = |o: &mut Out, q: &[Vertex], color, width, base: bool| {
        let pts: Vec<_> = q
            .iter()
            .flat_map(|&[x, y, z]| project([x, y, if base { 0. } else { z }]))
            .collect();
        o.poly(width, color, &pts);
    };
    if p.guides {
        let origin = project([0.; 3]);
        for (k, title) in ["x", "y", "z"].into_iter().enumerate() {
            let mut a = [0.; 3];
            a[k] = mesh.extent * 1.1;
            let tip = project(a);
            if distance(origin, tip) < unit * 0.05 {
                continue;
            }
            super::integral::arrow(o, origin, tip, w, o.color);
            g.emit(o, title, tip[0] + w, tip[1], unit * 0.044, w);
        }
    }
    if p.kind == Integral::Double {
        for rim in &mesh.rims {
            path(o, rim, LIGHT, w, true);
            for &[x, y, z] in rim.iter().step_by((rim.len() / 22).max(1)) {
                path(o, &[[x, y, 0.], [x, y, z]], LIGHT, w * 0.7, false);
            }
        }
    }
    let boundary = p.kind == Integral::Boundary;
    for line in &mesh.lines {
        path(
            o,
            line,
            if boundary { LIGHT } else { TEAL },
            w * 0.78,
            false,
        );
    }
    for rim in &mesh.rims {
        path(o, rim, if boundary { ORANGE } else { BLUE }, w * 1.7, false);
        if boundary {
            for i in (0..rim.len() - 1).step_by((rim.len() / 5).max(1)) {
                let a = project(rim[i]);
                let b = project(rim[(i + 4).min(rim.len() - 1)]);
                let (a, b) = if p.reverse { (b, a) } else { (a, b) };
                super::integral::arrow(o, a, b, w * 1.65, ORANGE);
            }
        }
    }
    if let Some((a, n)) = mesh.normal.filter(|_| p.guides) {
        let sign = if p.flux && p.reverse { -1. } else { 1. };
        let b = std::array::from_fn(|i| a[i] + sign * n[i] * mesh.extent * 0.26);
        super::integral::arrow(o, project(a), project(b), w * 1.7, ORANGE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Spec;

    fn square(a: f64, b: f64) -> Vec<Pt> {
        vec![[a, a], [a, b], [b, b], [b, a]]
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-7, "{a} != {b}");
    }
    #[test]
    fn region_xy_parser_and_signed_volume() {
        assert!(Expression::parse("y+x").is_none());
        close(
            Expression::parse_xy("f(x,y)=xy² + 0,5x")
                .unwrap()
                .at(2., 3.),
            19.,
        );
        let mut r = Region::default().with_loop(square(-1., 1.), false).unwrap();
        r.formula = "x²+y²".into();
        close(r.value(Plot::default()).unwrap(), 8. / 3.);
        r.formula = "x-y".into();
        close(r.value(Plot::default()).unwrap(), 0.);
        r.formula = "sqrt(x)".into();
        assert!(r.value(Plot::default()).is_none());
        r.formula = "sin(2x)·cos(2y)".into();
        assert!(r.value(Plot::default()).is_some());
    }
    #[test]
    fn region_holes_islands_flux_and_orientation() {
        let mut r = Region::default()
            .with_loop(square(0., 4.), false)
            .unwrap()
            .with_loop(square(1., 3.), true)
            .unwrap()
            .with_loop(square(-3., -2.), true)
            .unwrap();
        r.formula = "2x-y".into();
        let mut p = Plot {
            kind: Integral::Surface,
            ..Default::default()
        };
        close(r.value(p).unwrap(), 13. * 6_f64.sqrt());
        p.flux = true;
        close(r.value(p).unwrap(), 13.);
        p.kind = Integral::Boundary;
        p.reverse = true;
        close(r.value(p).unwrap(), -13.);
        let mut map = serde_json::Map::new();
        let s = Spec {
            region: r,
            kind: 1,
            integral: Some(p),
            ..Default::default()
        };
        s.write_into(&mut map);
        assert_eq!(Spec::from_map(&map), s);
    }
    #[test]
    fn region_concavity_closure_and_invalid_crossings() {
        let mut r = Region::default()
            .traced(
                &[
                    [0., 0.],
                    [2., 0.],
                    [2., 1.],
                    [1., 1.],
                    [1., 2.],
                    [0., 2.],
                    [0.01, 0.],
                ],
                0.1,
                false,
            )
            .unwrap();
        r.formula = "1".into();
        close(r.value(Plot::default()).unwrap(), 3.);
        assert!(r.with_loop(square(-1., 1.), true).is_none());
        assert!(r.traced(&square(-1., 1.), 0.1, false).is_err());
        assert!(r
            .with_loop(vec![[0., 0.], [2., 3.], [0., 2.], [1., 0.]], false)
            .is_none());
    }
    #[test]
    fn region_between_two_graphs_and_shared_tips() {
        let base = Region {
            formula: "1".into(),
            ..Default::default()
        };
        let p = Plot::default();
        let lens = base.between(0., 1., "x²", "x", false).unwrap();
        assert!((lens.value(p).unwrap() - 1. / 6.).abs() < 0.0001);
        let rect = base.between(-1., 2., "-1", "3", false).unwrap();
        close(rect.value(p).unwrap(), 12.);
        assert_eq!(rect.contours[0].len(), 4);
        assert!(base.between(-1., 1., "0", "x", false).is_none());
    }

    #[test]
    fn region_polar_quadrature_uses_radian_jacobian() {
        let r = Region {
            formula: "x^2+y^2".into(),
            ..Default::default()
        };
        close(r.value(Plot::default()).unwrap(), 6. * std::f64::consts::PI);
    }
}
