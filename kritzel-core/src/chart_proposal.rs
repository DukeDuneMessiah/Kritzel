//! Recognition for the optional chart action. Only the last two elements can be candidates.
//! A bounding-box and direction check precedes any fit, once at lift-off.
use crate::diagram::{self, Spec};
use crate::model::{Diagram, Element, Shape};
use crate::signal::{Axes, Form, Signal};
use crate::wave::Wave;

#[derive(Debug)]
pub struct Proposal {
    pub chart: Diagram,
    pub signal: Option<Signal>,
}

fn frame(spec: Spec, x: f64, y: f64, w: f64, h: f64) -> Option<Diagram> {
    let (x, y, w, h) = diagram::frame_around(&spec, x, y, w, h)?;
    let mut s = serde_json::Map::new();
    spec.write_into(&mut s);
    Some(Diagram {
        id: String::new(),
        x,
        y,
        w,
        h,
        s,
        rot: None,
        extra: Default::default(),
    })
}

/// Reuse axes under an existing free wave, including shapes from older notebooks.
pub fn wave_signal(wave: Wave, axes: &Axes) -> Option<Signal> {
    let wave = wave.left_to_right();
    if wave.slope.abs() > 0.2 || axes.geo().rot != 0. || wave.period <= 0. || wave.amplitude <= 0. {
        return None;
    }
    let mid = wave.middle + wave.slope * (wave.end - wave.start) * 0.5;
    let [sx, sy] = axes.scale();
    let [start, base] = axes.axis([wave.start, mid]);
    let end = axes.axis([wave.end, mid])[0];
    let (x0, x1) = axes.x_range();
    let (y0, y1) = axes.y_range();
    let height = wave.amplitude / sy;
    if (end.min(x1) - start.max(x0)) < (end - start) * 0.8
        || base < y0
        || base > y1
        || height > y1 - y0
    {
        return None;
    }
    let period = wave.period / sx;
    let t0 = start - (wave.phase + std::f64::consts::PI) / std::f64::consts::TAU * period;
    Some(
        Signal {
            form: Form::Sine,
            t0: t0.rem_euclid(period),
            height,
            width: period,
            base,
            period: Some(period),
            from: None,
            to: None,
        }
        .fit_range(axes),
    )
}

fn line(element: &Element, zoom: f64) -> Option<([f64; 2], [f64; 2])> {
    let (p, stride) = match element {
        Element::Stroke(s) if s.pen != "HIGHLIGHTER" => (&s.p, 3),
        Element::Shape(s) if s.k == "LINE" => (&s.p, 2),
        _ => return None,
    };
    let a = *p.first_chunk::<2>()?;
    let b = *p.chunks_exact(stride).next_back()?.first_chunk::<2>()?;
    let len = (a[0] - b[0]).hypot(a[1] - b[1]);
    if len * zoom < 60.
        || p.chunks_exact(stride).any(|q| {
            crate::geom::seg_dist(q[0], q[1], a[0], a[1], b[0], b[1]) > (len * 0.055).max(3. / zoom)
        })
    {
        return None;
    }
    Some((a, b))
}

fn cross(a: &Element, b: &Element, zoom: f64) -> Option<Diagram> {
    if a.locked() || b.locked() {
        return None;
    }
    let (mut h, mut v) = (line(a, zoom)?, line(b, zoom)?);
    if (h.0[0] - h.1[0]).abs() < (h.0[1] - h.1[1]).abs() {
        std::mem::swap(&mut h, &mut v);
    }
    let (w, t) = ((h.0[0] - h.1[0]).abs(), (v.0[1] - v.1[1]).abs());
    if (h.0[1] - h.1[1]).abs() > 0.15 * w || (v.0[0] - v.1[0]).abs() > 0.15 * t {
        return None;
    }
    let (l, top) = (h.0[0].min(h.1[0]), v.0[1].min(v.1[1]));
    let (cx, cy) = ((v.0[0] + v.1[0]) * 0.5, (h.0[1] + h.1[1]) * 0.5);
    let (fx, fy) = ((cx - l) / w, (cy - top) / t);
    if ![fx, fy].iter().all(|f| (0.10..=0.90).contains(f)) {
        return None;
    }
    let mut spec = Spec::function();
    spec.grid = 0;
    spec.transparent = true;
    let unit = (w.max(t) / 8.).min(w.min(t) / 3.).max(8.);
    spec.x.min = -((cx - l) / unit).round().clamp(1., 30.);
    spec.x.max = ((l + w - cx) / unit).round().clamp(1., 30.);
    spec.y.max = ((cy - top) / unit).round().clamp(1., 30.);
    spec.y.min = -((top + t - cy) / unit).round().clamp(1., 30.);
    frame(
        spec.clone(),
        cx + spec.x.min * unit,
        cy - spec.y.max * unit,
        (spec.x.max - spec.x.min) * unit,
        (spec.y.max - spec.y.min) * unit,
    )
}

pub fn propose(last: &Element, previous: Option<&Element>, zoom: f64) -> Option<Proposal> {
    if last.locked() {
        return None;
    }
    let zoom = zoom.max(0.05);
    let b = crate::geom::element_bounds(last)?;
    let (w, h) = (b.r - b.l, b.b - b.t);
    if w.max(h) * zoom < 60. {
        return None;
    }
    if w.min(h) < w.max(h) * 0.2 {
        if let Some(chart) = previous.and_then(|p| cross(p, last, zoom)) {
            return Some(Proposal {
                chart,
                signal: None,
            });
        }
    }
    if w * zoom < 84. || h * zoom < 18. || h > w || w < 20. {
        return None;
    }
    let mut spec = Spec::signal();
    spec.x.min = -1.;
    spec.x.max = 5.;
    spec.y.min = -2.;
    spec.y.max = 2.;
    let unit = w / 4.;
    let vertical = h.max(w / 10.);
    let chart = frame(
        spec,
        b.l - unit,
        (b.t + b.b) / 2. - 2. * vertical,
        6. * unit,
        4. * vertical,
    )?;
    let axes = Axes::of(&chart)?;
    let mut signal = match last {
        Element::Stroke(s) if s.pen != "HIGHLIGHTER" && s.p.len() >= 18 => {
            crate::signal_recognition::recognize(&s.p, &axes, zoom)?
        }
        Element::Shape(s) if s.k == "CURVE" => wave_signal(Wave::from_curve(&s.p)?, &axes)?,
        _ => return None,
    };
    if !matches!(signal.form, Form::Sine | Form::Rect) {
        return None;
    }
    // Align zero to the baseline and make the amplitude one without changing the drawing's position.
    let mut spec = axes.geo().spec.clone();
    let mid = axes.page([0., signal.base])[1];
    let sy = (vertical * signal.height.abs()).max(6.);
    let sx = if signal.form == Form::Sine {
        unit * signal.period? / 2.
    } else {
        unit
    };
    if !(0.25..=24.).contains(&(w / sx)) {
        return None;
    }
    let scale = unit / sx;
    spec.x.max = (w / sx + 0.5).ceil().max(2.);
    let pw = (spec.x.max + 1.) * sx;
    let chart = frame(spec, b.l - sx, mid - 2. * sy, pw, 4. * sy)?;
    signal.base = 0.;
    signal.height = signal.height.signum();
    signal.t0 *= scale;
    signal.width *= scale;
    signal.period = signal.period.map(|p| p * scale);
    // Only an isolated pulse has a finite extent. Periodic signals follow both axis ends.
    if signal.period.is_none() {
        signal.from = Some(0.);
        signal.to = Some(w / sx);
    }
    Some(Proposal {
        chart,
        signal: Some(signal),
    })
}

pub fn as_signal(source: &Element, sig: Signal, axes: &Axes) -> Option<Shape> {
    let mut shape = match source {
        Element::Stroke(s) => sig.shape(axes, s.id.clone(), &s.pen, s.c, s.w),
        Element::Shape(s) => sig.shape(axes, s.id.clone(), &s.pen, s.c, s.w),
        _ => return None,
    };
    match source {
        Element::Stroke(s) => shape.d = s.d,
        Element::Shape(s) => {
            shape.d = s.d;
            if let Some(sketch) = crate::sketch::Sketch::of(s) {
                sketch.store(&mut shape);
            }
        }
        _ => {}
    }
    Some(shape)
}
