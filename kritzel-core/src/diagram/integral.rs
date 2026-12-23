//! Polar integration over a disk sector, a graph above it, a sphere and its oriented planar boundary.
//! Geometry is emitted as ordinary chart strokes for the canvas, thumbnails and print.
use super::{Geo, Glyphs, Out};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Integral {
    Double,
    Surface,
    Sphere,
    Boundary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Profile {
    Paraboloid,
    Cone,
    Plane,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plot {
    pub kind: Integral,
    pub profile: Profile,
    pub radius: f64,
    pub height: f64,
    /// Angles in degrees. Polar angle starts at the north pole.
    pub sweep: f64,
    pub polar: f64,
    pub yaw: f64,
    pub elevation: f64,
    pub reverse: bool,
    pub flux: bool,
    pub guides: bool,
}

impl Default for Plot {
    fn default() -> Self {
        Self {
            kind: Integral::Double,
            profile: Profile::Paraboloid,
            radius: 2.,
            height: 2.,
            sweep: 270.,
            polar: 90.,
            yaw: 32.,
            elevation: 29.,
            reverse: false,
            flux: false,
            guides: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Adjust {
    #[default]
    Orbit,
    Sweep,
    Radius,
    Height,
    Polar,
}

impl Plot {
    pub fn bounded(mut self) -> Self {
        self.radius = self.radius.clamp(0.25, 10.);
        self.height = self.height.clamp(0., 10.);
        self.sweep = self.sweep.clamp(5., 360.);
        self.polar = self.polar.clamp(5., 180.);
        self.elevation = self.elevation.clamp(-90., 90.);
        self.yaw = self.yaw.rem_euclid(360.);
        self
    }

    /// Displacements as fractions of the diagram size, always relative to pointer down.
    pub fn dragged(mut self, mode: Adjust, dx: f64, dy: f64) -> Self {
        match mode {
            Adjust::Orbit => {
                self.yaw += dx * 360.;
                self.elevation += dy * 180.;
            }
            Adjust::Sweep => self.sweep = (self.sweep + dx * 360.).round(),
            Adjust::Polar => self.polar = (self.polar + dy * 180.).round(),
            Adjust::Radius => self.radius = (self.radius * 20. + dx * 100.).round() / 20.,
            Adjust::Height => self.height = (self.height * 20. - dy * 100.).round() / 20.,
        }
        self.bounded()
    }

    pub fn value(self) -> f64 {
        let a = self.sweep.to_radians() * self.radius.powi(2) / 2.;
        let k = self.height / self.radius;
        let signed = if self.reverse { -a } else { a };
        // Unit vertical field on a graph. On a sphere the radial field has F·n = ±R.
        if self.flux {
            match self.kind {
                Integral::Surface => return signed,
                Integral::Sphere => {
                    return 2. * signed * self.radius * (1. - self.polar.to_radians().cos())
                }
                _ => {}
            }
        }
        match self.kind {
            Integral::Double => {
                a * self.height
                    * match self.profile {
                        Profile::Plane => 1.,
                        Profile::Cone => 1. / 3.,
                        Profile::Paraboloid => 0.5,
                    }
            }
            Integral::Surface => {
                a * match self.profile {
                    Profile::Plane => 1.,
                    Profile::Cone => k.hypot(1.),
                    Profile::Paraboloid => {
                        // 2 (b³ - 1) / (3 (b² - 1)), stable also for a flat surface.
                        let b = (2. * k).hypot(1.);
                        2. * (b + 1. / (b + 1.)) / 3.
                    }
                }
            }
            Integral::Sphere => 2. * a * (1. - self.polar.to_radians().cos()),
            Integral::Boundary => signed,
        }
    }

    /// (radius, height, radial and vertical components of the outward normal).
    fn section(self, t: f64) -> [f64; 4] {
        let r = self.radius;
        let h = self.height;
        match self.kind {
            Integral::Sphere => {
                let (s, c) = (t * self.polar.to_radians()).sin_cos();
                [r * s, r * c, s, c]
            }
            Integral::Boundary => [r * t, 0., 0., 1.],
            _ => match self.profile {
                Profile::Plane => [r * t, h, 0., 1.],
                Profile::Cone => [r * t, h * (1. - t), h / r, 1.],
                Profile::Paraboloid => [r * t, h * (1. - t * t), 2. * h * t / r, 1.],
            },
        }
    }
}

const BLUE: i64 = 0xff2864b7u32 as i32 as i64;
const TEAL: i64 = 0xff00887du32 as i32 as i64;
const AMBER: i64 = 0xffdf6228u32 as i32 as i64;
const REAR: i64 = 0xffa1bacdu32 as i32 as i64;
const BASE: i64 = 0xff719bbbu32 as i32 as i64;
type P = [f64; 2];

pub(super) fn arrow(o: &mut Out, a: P, b: P, w: f64, color: i64) {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let len = x.hypot(y);
    if len < 3. * w {
        return;
    }
    o.line(a[0], a[1], b[0], b[1], w, Some(color));
    let old = o.color;
    o.color = color;
    o.arrow(b[0], b[1], x / len, y / len, (5. * w).min(len * 0.65), w);
    o.color = old;
}

pub(super) fn draw(p: Plot, d: &Geo, g: &Glyphs, o: &mut Out) {
    if d.w < 40. || d.h < 40. {
        return;
    }
    o.sketch = None;
    let r = p.radius;
    let end = p.sweep.to_radians();
    let sphere = p.kind == Integral::Sphere;
    let boundary = p.kind == Integral::Boundary;
    let (s, c) = p.elevation.to_radians().sin_cos();
    let (sy, cy) = p.yaw.to_radians().sin_cos();
    let h = if sphere {
        r
    } else if boundary {
        0.
    } else {
        p.height
    };
    let center = if sphere { 0. } else { h / 2. };
    let scale = (d.w * 0.35 / r).min(d.h * 0.36 / if sphere { r } else { r.hypot(center) });
    // A smaller radius should visibly shrink the patch. Keep large models inside the frame.
    let scale = scale * (r / 2.).min(1.).sqrt();
    let unit = d.w.min(d.h);
    let w = unit * 0.004;
    let proj = |x: f64, y: f64, z: f64| {
        [
            d.cx() + scale * (cy * x - sy * y),
            d.cy() - scale * (s * (sy * x + cy * y) + c * (z - center)),
        ]
    };
    let at = |a: f64, r: f64, z: f64| proj(r * a.cos(), r * a.sin(), z);
    let point = |a: f64, t: f64| {
        let [r, z, ..] = p.section(t);
        at(a, r, z)
    };
    let origin = proj(0., 0., 0.);
    let n = (p.sweep / 15.).ceil() as usize;
    let angle = |i: usize| end * i as f64 / n as f64;
    let path = |o: &mut Out, col, width, num: usize, f: &dyn Fn(f64) -> P| {
        let pts = (0..=num)
            .flat_map(|i| f(i as f64 / num as f64))
            .collect::<Vec<_>>();
        o.poly(width, col, &pts);
    };
    let line =
        |o: &mut Out, a: P, b: P, col, width| o.line(a[0], a[1], b[0], b[1], width, Some(col));
    if p.guides {
        let axis = r * 1.21;
        for (label, b) in [
            ("x", proj(axis, 0., 0.)),
            ("y", proj(0., axis, 0.)),
            ("z", proj(0., 0., if sphere { axis } else { h + r * 0.32 })),
        ] {
            if (b[0] - origin[0]).hypot(b[1] - origin[1]) < unit * 0.04 {
                continue;
            }
            // Keep the projected axis tip and its name beyond the grid.
            let mut b = b;
            let target = scale * r * 1.16;
            if (b[0] - d.cx()).hypot(b[1] - d.cy()) < target {
                let dx = b[0] - origin[0];
                let dy = b[1] - origin[1];
                let offset = origin[1] - d.cy();
                let length = dx.hypot(dy);
                let along = offset * dy / length;
                let k = ((-along
                    + (along * along + target * target - offset * offset)
                        .max(0.)
                        .sqrt())
                    / length)
                    .max(1.);
                b = [origin[0] + dx * k, origin[1] + dy * k];
            }
            arrow(o, origin, b, w, o.color);
            let size = unit * 0.048;
            g.emit(o, label, b[0] + w * 2., b[1] - w, size, w);
        }
    }
    if p.kind == Integral::Double {
        path(o, BASE, w, 96, &|v| at(v * end, r, 0.));
        for i in 0..=n {
            let a = angle(i);
            line(o, origin, at(a, r, 0.), REAR, w * 0.5);
            line(o, at(a, r, 0.), point(a, 1.), BASE, w * 0.7);
        }
        for a in [0., end] {
            if p.sweep == 360. && a != 0. {
                continue;
            }
            for i in 0..=16 {
                let t = i as f64 / 16.;
                line(o, at(a, t * r, 0.), point(a, t), BASE, w * 0.85);
            }
        }
    }
    // Light rear grid, darker front. Split at the silhouette using the normal, not world z.
    let rings = if sphere { 12 } else { 8 };
    let mesh = |o: &mut Out, steps: usize, curve: &dyn Fn(f64) -> (f64, f64)| {
        let mut pts = Vec::new();
        let mut back = false;
        for i in 0..=steps {
            let (a, t) = curve(i as f64 / steps as f64);
            let [_, _, nr, nz] = p.section(t);
            let behind = nz * s - nr * c * (a + p.yaw.to_radians()).sin() < 0.;
            let q = point(a, t);
            pts.extend(q);
            if i > 0 && (behind != back || i == steps) {
                o.poly(
                    if back { w * 0.52 } else { w * 0.82 },
                    if back {
                        REAR
                    } else if boundary {
                        BASE
                    } else {
                        TEAL
                    },
                    &pts,
                );
                pts.clear();
                pts.extend(q);
            }
            back = behind;
        }
    };
    for i in 1..rings {
        mesh(o, 96, &|v| (v * end, i as f64 / rings as f64));
    }
    for i in 0..n {
        mesh(o, 32, &|t| (angle(i), t));
    }
    if sphere && p.sweep == 360. && p.polar == 180. {
        path(o, BLUE, 1.6 * w, 96, &|v| {
            [
                d.cx() + scale * r * (TAU * v).cos(),
                d.cy() + scale * r * (TAU * v).sin(),
            ]
        });
    }
    let rim = if boundary { AMBER } else { BLUE };
    if !sphere || p.polar < 180. {
        path(o, rim, 1.9 * w, 96, &|v| point(v * end, 1.));
    }
    if p.sweep < 360. {
        for a in [0., end] {
            path(o, rim, 1.8 * w, 40, &|t| point(a, t));
        }
    }
    let oriented = |o: &mut Out, a, b| {
        if p.reverse {
            arrow(o, b, a, w * 1.9, AMBER)
        } else {
            arrow(o, a, b, w * 1.9, AMBER)
        }
    };
    if boundary {
        if p.sweep < 360. {
            oriented(o, origin, point(0., 0.68));
            oriented(o, point(end, 1.), point(end, 0.36));
        }
        for i in (0..n).step_by(5) {
            let a = angle(i) + end / n as f64 * 0.5;
            let delta = 0.08_f64.min(end / n as f64 * 0.45);
            oriented(o, point(a - delta, 1.), point(a + delta, 1.));
        }
    }
    if p.guides {
        let t = if sphere { 0.58 } else { 0.64 };
        let a = end * 0.67;
        let b = point(a, t);
        let [rho, z, nr, nz] = p.section(t);
        if p.kind == Integral::Double {
            arrow(o, at(a, rho, 0.), b, w * 1.7, AMBER);
        } else {
            let k = r * 0.37 / nr.hypot(nz);
            let sign = if (boundary || p.flux) && p.reverse {
                -1.
            } else {
                1.
            };
            arrow(
                o,
                b,
                at(a, rho + sign * k * nr, z + sign * k * nz),
                w * 1.7,
                if boundary { BLUE } else { AMBER },
            );
        }
        if !boundary {
            let da = 0.25_f64.min(end * 0.2);
            let dt = 0.11;
            for i in 0..=6 {
                path(o, AMBER, w, 6, &|v| {
                    point(a + da * v, t + dt * i as f64 / 6.)
                });
            }
            for theta in [a, a + da] {
                line(o, point(theta, t), point(theta, t + dt), AMBER, w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::{build, Spec};
    use std::f64::consts::PI;
    #[test]
    fn integral_values_agree_with_reference_cases() {
        let mut p = Plot {
            sweep: 360.,
            ..Default::default()
        };
        let check = |a: f64, b: f64| assert!((a - b).abs() < 1e-10, "{a} != {b}");
        check(p.value(), 4. * PI);
        p.profile = Profile::Cone;
        check(p.value(), 8. * PI / 3.);
        p.kind = Integral::Surface;
        check(p.value(), 4. * PI * 2_f64.sqrt());
        p.profile = Profile::Paraboloid;
        check(p.value(), 2. * PI * (5_f64.powf(1.5) - 1.) / 3.);
        p.height = 0.;
        check(p.value(), 4. * PI);
        p.kind = Integral::Sphere;
        p.polar = 180.;
        check(p.value(), 16. * PI);
        p.sweep = 90.;
        p.polar = 90.;
        check(p.value(), 2. * PI);
        p.kind = Integral::Boundary;
        check(p.value(), PI);
        p.reverse = true;
        check(p.value(), -PI);
    }

    #[test]
    fn integral_flux_and_stokes_orientation() {
        let mut p = Plot {
            kind: Integral::Surface,
            flux: true,
            ..Default::default()
        };
        let area = p.value();
        p.reverse = true;
        assert_eq!(p.value(), -area);
        p.kind = Integral::Boundary;
        assert_eq!(p.value(), -area);
        p.kind = Integral::Sphere;
        p.sweep = 360.;
        p.polar = 180.;
        assert!((p.value() + 4. * PI * p.radius.powi(3)).abs() < 1e-9);
        p.flux = false;
        assert!(p.value() > 0.);
    }

    #[test]
    fn integral_round_trip_projection_and_bounds() {
        let mut map = serde_json::Map::new();
        for kind in [
            Integral::Double,
            Integral::Surface,
            Integral::Sphere,
            Integral::Boundary,
        ] {
            for elevation in [-90., -31., 0., 29., 90.] {
                let p = Plot {
                    kind,
                    elevation,
                    ..Default::default()
                };
                let spec = Spec {
                    kind: 1,
                    integral: Some(p),
                    ..Default::default()
                };
                spec.write_into(&mut map);
                assert_eq!(spec, Spec::from_map(&map));
                let geo = Geo {
                    id: "i".into(),
                    x: 0.,
                    y: 0.,
                    w: 380.,
                    h: 228.,
                    rot: 0.,
                    spec,
                };
                let strokes = build(&geo, &Glyphs::default());
                assert!((10..250).contains(&strokes.len()));
                for st in strokes {
                    for pt in st.p.as_chunks::<3>().0 {
                        assert!(
                            (0.0..=geo.w).contains(&pt[0]) && (0.0..=geo.h).contains(&pt[1]),
                            "{pt:?}"
                        );
                    }
                }
            }
        }
        map.get_mut("integral3d").unwrap()["radius"] = serde_json::json!(-1);
        assert_eq!(Spec::from_map(&map).integral.unwrap().radius, 0.25);
        Spec::default().write_into(&mut map);
        assert!(!map.contains_key("integral3d"));
    }
}
