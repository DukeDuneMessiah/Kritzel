//! Ruler geometry after the legacy Android app: 567 page points long, two edges and 15° snapping.
#[derive(Clone, Copy)]
pub struct Ruler {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub scale: f64,
}
impl Ruler {
    pub fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let (c, s) = (self.angle.cos(), self.angle.sin());
        (
            (x - self.x) * c + (y - self.y) * s,
            -(x - self.x) * s + (y - self.y) * c,
        )
    }
    pub fn point(&self, u: f64, v: f64) -> (f64, f64) {
        let (c, s) = (self.angle.cos(), self.angle.sin());
        (self.x + u * c - v * s, self.y + u * s + v * c)
    }
    pub fn edge_lock(&self, x: f64, y: f64, zoom: f64) -> Option<f64> {
        if !x.is_finite() || !y.is_finite() || !zoom.is_finite() || zoom <= 0.0 {
            return None;
        }
        let (u, v) = self.local(x, y);
        let half = 32.0 * self.scale;
        if u.abs() > 567.0 * self.scale / 2.0 + 20.0 / zoom {
            return None;
        }
        let (top, bottom) = ((v + half).abs(), (v - half).abs());
        if top.min(bottom) > 24.0 / zoom {
            None
        } else {
            Some(if top < bottom { -half } else { half })
        }
    }
    pub fn project(&self, x: f64, y: f64, edge: f64) -> (f64, f64) {
        self.point(self.local(x, y).0, edge)
    }
    pub fn snap(angle: f64) -> f64 {
        let step = 15.0_f64.to_radians();
        let target = (angle / step).round() * step;
        if (angle - target).abs() < 3.0_f64.to_radians() {
            target
        } else {
            angle
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_projection_is_straight_at_any_angle() {
        for angle in [0.0, 0.4, std::f64::consts::FRAC_PI_2] {
            let r = Ruler {
                x: 100.0,
                y: 200.0,
                angle,
                scale: 1.0,
            };
            let (x, y) = r.point(10.0, -30.0);
            let edge = r.edge_lock(x, y, 1.0).unwrap();
            assert_eq!(edge, -32.0);
            let (u, v) = r.local(
                r.project(500.0, 300.0, edge).0,
                r.project(500.0, 300.0, edge).1,
            );
            assert!(u.is_finite());
            assert!((v + 32.0).abs() < 1e-9);
        }
    }
    #[test]
    fn lock_reach_and_angle_snap_match_android() {
        let r = Ruler {
            x: 0.0,
            y: 0.0,
            angle: 0.0,
            scale: 2.0,
        };
        assert_eq!(r.edge_lock(0.0, 65.0, 2.0), Some(64.0));
        assert_eq!(r.edge_lock(0.0, 80.0, 2.0), None);
        assert_eq!(r.edge_lock(700.0, 64.0, 1.0), None);
        assert_eq!(Ruler::snap(16.0_f64.to_radians()), 15.0_f64.to_radians());
    }
}
