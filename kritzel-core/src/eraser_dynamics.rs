//! Speed-dependent eraser from the legacy Android InkPageView.updateEraseBoost/eraseRadius.
pub struct EraserDynamics {
    boost: f64,
    last: Option<(f64, f64, f64)>,
}
impl Default for EraserDynamics {
    fn default() -> Self {
        Self {
            boost: 1.,
            last: None,
        }
    }
}
impl EraserDynamics {
    pub fn update(&mut self, time_ms: f64, x: f64, y: f64, screen_scale: f64, enabled: bool) {
        if ![time_ms, x, y, screen_scale].iter().all(|v| v.is_finite()) || screen_scale <= 0. {
            return;
        }
        if !enabled {
            self.boost = 1.;
        } else if let Some((last, px, py)) = self.last {
            if time_ms > last {
                let speed = (x - px).hypot(y - py) * screen_scale / (time_ms - last);
                let target = 1. + ((speed - 0.6) / 1.8).clamp(0., 1.);
                self.boost += (target - self.boost) * if target > self.boost { 0.35 } else { 0.1 };
            }
        }
        self.last = Some((time_ms, x, y));
    }
    pub fn radius(&self, base: f64, page_scale: f64, zoom: f64, fit_zoom: f64) -> f64 {
        if ![base, page_scale, zoom, fit_zoom]
            .iter()
            .all(|v| v.is_finite() && *v > 0.)
        {
            return 0.;
        }
        base * self.boost * page_scale / (zoom / fit_zoom).max(1.)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn android_fast_motion_grows_and_resting_shrinks_with_the_same_factors() {
        let mut r = EraserDynamics::default();
        r.update(0., 0., 0., 1., true);
        r.update(10., 30., 0., 1., true);
        assert!((r.radius(10., 1., 1., 1.) - 13.5).abs() < 1e-10);
        r.update(20., 30., 0., 1., true);
        assert!((r.radius(10., 1., 1., 1.) - 13.15).abs() < 1e-10);
        r.update(30., 60., 0., 1., false);
        assert_eq!(r.radius(10., 1., 1., 1.), 10.);
    }
    #[test]
    fn zoom_above_fitted_page_keeps_screen_radius_and_invalid_points_do_not_change_state() {
        let mut r = EraserDynamics::default();
        r.update(0., 0., 0., 1., true);
        assert_eq!(r.radius(10., 2., 4., 2.), 10.);
        assert_eq!(r.radius(10., 2., 1., 2.), 20.);
        r.update(f64::NAN, 100., 100., 1., true);
        assert_eq!(r.radius(10., 1., 1., 1.), 10.);
    }
}
