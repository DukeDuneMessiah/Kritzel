//! Recordings of the coordinate systems: one run through a typical problem each, from the empty sheet to the result.
//! Everything on the picture is done the way a user does it (pen strokes and presses on the buttons).

use super::*;
use kritzel_core::diagram::Spec;
use kritzel_core::signal::Axes;
use kritzel_core::signal_domain::{self, Kind};

/// Window of these scenes in points: room for a chart, its result and the formulas.
const WINDOW: (f32, f32) = (1216.0, 684.0);

/// A hand that is never quite steady.
struct Hand(f32);

impl Hand {
    fn at(&mut self, (x, y): (f32, f32)) -> (f32, f32) {
        self.0 += 1.0;
        let t = self.0;
        (
            x + 0.7 * (t * 0.37).sin() + 0.3 * (t * 1.31).cos(),
            y + 0.8 * (t * 0.29).cos() + 0.3 * (t * 1.07).sin(),
        )
    }

    fn path(&mut self, points: impl IntoIterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
        points.into_iter().map(|p| self.at(p)).collect()
    }
}

/// A squared sheet without edges in an invented notebook, looking at `view` (left, top, right, bottom in page
/// points). A sheet without edges needs no page and zoom pills, so the whole canvas shows the drawing.
fn open(name: &str, title: &str, view: [f32; 4]) -> Rec {
    let root = study_folder(name);
    study_notebooks(&root, true);
    let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
        "id": name, "title": title, "pages": [kritzel_core::endless::new_page("p0".into())]
    }))
    .unwrap();
    let mut file = kritzel_core::KritzelFile::new(meta);
    let paper = kritzel_core::endless::Config {
        bg: "GRID".into(),
        ..Default::default()
    };
    file.set_endless("p0", paper).unwrap();
    let path = save_notebook(&file, &root, name);
    let mut rec = Rec::sized(name, app_for(&root, true), WINDOW.0, WINDOW.1);
    rec.low = true;
    rec.app.open_wait(&path);
    rec.ed().show_pages = false;
    rec.settle(10);
    look_at(&mut rec, view);
    rec
}

/// Moves the sheet so that `view` fills the canvas.
fn look_at(rec: &mut Rec, view: [f32; 4]) {
    let (zoom, offset) = aim(rec, view);
    rec.ed().zoom = zoom;
    rec.ed().offset = offset;
    rec.settle(3);
}

/// Zoom and offset with which `view` fills the canvas; leaves the view as it is.
fn aim(rec: &mut Rec, [l, t, r, b]: [f32; 4]) -> (f32, Vec2) {
    let (a, z) = (rec.screen(l, t), rec.screen(r, b));
    let ed = rec.ed();
    let canvas = ed.canvas_rect.expect("canvas");
    let (zoom, offset) = (ed.zoom, ed.offset);
    let factor = (canvas.width() / (z.x - a.x)).min(canvas.height() / (z.y - a.y));
    ed.zoom = zoom * factor;
    let middle = rec.screen((l + r) / 2.0, (t + b) / 2.0);
    let aimed = (zoom * factor, offset + (canvas.center() - middle));
    rec.ed().zoom = zoom;
    aimed
}

/// Glides to `view` in recorded frames, like a pinch.
fn glide(rec: &mut Rec, view: [f32; 4], frames: usize) {
    let (zoom, offset) = aim(rec, view);
    let (zoom0, offset0) = (rec.ed().zoom, rec.ed().offset);
    for i in 1..=frames {
        let u = i as f32 / frames as f32;
        let u = u * u * (3.0 - 2.0 * u);
        rec.ed().zoom = zoom0 + (zoom - zoom0) * u;
        rec.ed().offset = offset0 + (offset - offset0) * u;
        rec.run(Vec::new(), Vec::new(), true);
    }
    rec.settle(2);
}

fn say(rec: &mut Rec, text: &str, seconds: f32) {
    rec.caption = Some(text.into());
    rec.hold(seconds);
}

fn pen(rec: &mut Rec, color: u32, width: f64) {
    let mut pen = preset(rec.ed(), "FOUNTAIN", color);
    pen.width = width;
    rec.ed().apply_preset(pen);
}

/// Lets go of everything, so that the result stands there without a bar.
fn release(rec: &mut Rec) {
    rec.ed().sel.clear();
    rec.settle(3);
}

/// The charts on the page, in the order they were made.
fn charts(rec: &mut Rec) -> Vec<(String, Axes)> {
    let elements = rec.ed().elements().iter();
    elements
        .filter_map(|e| match e {
            Element::Diagram(d) => Some((d.id.clone(), Axes::of(d)?)),
            _ => None,
        })
        .collect()
}

/// An empty chart of this kind, as the bar makes it.
fn chart(rec: &mut Rec, at: (f64, f64), kind: Kind, change: impl Fn(&mut Spec)) -> Axes {
    rec.ed().insert_coordinate_system(Some(at));
    let id = rec.ed().sel[0].clone();
    for e in rec.ed().elements_mut() {
        if let Element::Diagram(d) = e
            && d.id == id
        {
            let mut spec = signal_domain::switched(&Spec::from_map(&d.s), kind);
            change(&mut spec);
            spec.write_into(&mut d.s);
        }
    }
    rec.ed().sel.clear();
    rec.ed().invalidate_shapes();
    rec.settle(3);
    charts(rec)[0].1.clone()
}

fn page(axes: &Axes, at: [f64; 2]) -> (f32, f32) {
    let [x, y] = axes.page(at);
    (x as f32, y as f32)
}

/// A line from one place of the chart to the next, drawn by hand.
fn line(axes: &Axes, hand: &mut Hand, corners: &[[f64; 2]], per_side: usize) -> Vec<(f32, f32)> {
    let corners: Vec<(f32, f32)> = corners.iter().map(|c| page(axes, *c)).collect();
    hand.path(super::tests::along(&corners, per_side))
}

/// Scribbled back and forth from `a` to `b`, between the levels of `band`.
fn scribble(
    axes: &Axes,
    hand: &mut Hand,
    [a, b]: [f64; 2],
    turns: usize,
    band: impl Fn(f64) -> [f64; 2],
) -> Vec<(f32, f32)> {
    let corners: Vec<[f64; 2]> = (0..=turns)
        .map(|i| {
            let t = a + (b - a) * i as f64 / turns as f64;
            [t, band(t)[i % 2]]
        })
        .collect();
    line(axes, hand, &corners, 5)
}

/// Taps the place of a chart, with a ring the viewer can follow.
fn touch(rec: &mut Rec, axes: &Axes, at: [f64; 2]) {
    let (x, y) = page(axes, at);
    let at = rec.screen(x, y);
    rec.press = Some(at);
    rec.hold(0.4);
    rec.press = None;
    rec.pen_path(&[at, at], 2, 0.5);
    rec.settle(2);
}

/// Drags a handle along places of a chart, with the ring under the pen.
fn drag(rec: &mut Rec, axes: &Axes, way: &[[f64; 2]], frames: usize) {
    let corners: Vec<(f32, f32)> = way.iter().map(|p| page(axes, *p)).collect();
    let path = super::tests::along(&corners, frames);
    let last = path.len() - 1;
    for (i, (x, y)) in path.into_iter().enumerate() {
        let pos = rec.screen(x, y);
        let phase = match i {
            0 => Phase::Down,
            i if i == last => Phase::Up,
            _ => Phase::Move,
        };
        rec.press = Some(pos);
        let sample = Sample {
            time_ms: Some(rec.t * 1000.0),
            captured_at: Some(web_time::Instant::now()),
            phase,
            src: Source::Stift,
            pos,
            pressure: 0.5,
        };
        rec.run(vec![sample], Vec::new(), true);
    }
    rec.press = None;
    rec.settle(3);
}

/// A wave on an empty sheet: pictures of what it could be, then the finished chart.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme für das README"]
fn readme_media_chart_sketch() {
    let mut rec = open("chart-sketch", "Signals", [-20.0, -36.0, 830.0, 379.0]);
    let mut hand = Hand(0.0);
    pen(&mut rec, BLUE, 1.6);
    say(&mut rec, "Draw a wave on an empty sheet …", 0.8);
    let wave = (0..=96).map(|i| {
        let u = i as f32 / 96.0;
        let phase = u * 2.0 * std::f32::consts::TAU;
        (130.0 + 350.0 * u, 158.0 - 48.0 * phase.sin())
    });
    let wave = hand.path(wave);
    rec.stroke(&wave, 5, 0.6);
    rec.settle(6);
    say(&mut rec, "… and tap the picture you meant", 2.0);
    rec.press("Angle in π");
    rec.settle(4);
    say(&mut rec, "Axes, numbers and formula are there", 1.8);
    rec.press("Mains 50 Hz");
    rec.settle(4);
    say(&mut rec, "Another picture? One more tap", 1.8);
    release(&mut rec);
    rec.settle(120);
    say(
        &mut rec,
        "All of it stays editable, in your handwriting",
        2.4,
    );
    rec.finish();
}

/// Hatching a part of a curve fills it and writes the integral; dragging the curve changes both.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme für das README"]
fn readme_media_chart_area() {
    let mut rec = open("chart-area", "Calculus II", [10.0, -14.0, 710.0, 328.0]);
    let mut hand = Hand(3.0);
    let axes = chart(&mut rec, (50.0, 60.0), Kind::Time, |s| {
        s.formulas = true;
        (s.y.min, s.y.max) = (-2.0, 2.0);
    });
    pen(&mut rec, BLUE, 1.6);
    say(&mut rec, "Draw a curve into the axes …", 0.6);
    let curve = |t: f64| 1.5 * (std::f64::consts::PI * t / 2.0).sin();
    let wave: Vec<[f64; 2]> = (0..=60)
        .map(|i| f64::from(i) / 10.0)
        .map(|t| [t, curve(t)])
        .collect();
    let wave = line(&axes, &mut hand, &wave, 2);
    rec.stroke(&wave, 6, 0.6);
    rec.settle(4);
    say(&mut rec, "… and its formula stands beside it", 1.6);
    say(&mut rec, "Scribble a little: Kritzel fills the rest", 0.5);
    let first = scribble(&axes, &mut hand, [0.4, 1.5], 9, |t| [0.15, curve(t) * 0.8]);
    rec.stroke(&first, 4, 0.6);
    rec.settle(4);
    rec.hold(1.6);
    let second = scribble(&axes, &mut hand, [2.5, 3.6], 9, |t| [-0.15, curve(t) * 0.8]);
    rec.stroke(&second, 4, 0.6);
    rec.settle(4);
    say(
        &mut rec,
        "Every area has its integral, same color and letter",
        2.2,
    );
    let id = charts(&mut rec)[0].0.clone();
    rec.ed().sel = vec![id];
    rec.settle(3);
    say(&mut rec, "Drag the curve: areas and integrals follow", 0.3);
    touch(&mut rec, &axes, [5.6, curve(5.6)]);
    drag(&mut rec, &axes, &[[1.0, 1.5], [1.0, 0.75]], 12);
    rec.hold(1.2);
    release(&mut rec);
    rec.hold(2.2);
    rec.finish();
}

/// Impulses become one equation, the z-transform its poles and zeros, and the steps are written beside it.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme für das README"]
fn readme_media_chart_ztransform() {
    let start = [10.0, -24.0, 710.0, 318.0];
    let mut rec = open("chart-ztransform", "Signals and Systems", start);
    let axes = chart(&mut rec, (40.0, 50.0), Kind::Sequence, |s| {
        s.formulas = true;
        (s.x.min, s.x.max) = (-1.0, 5.0);
        (s.y.min, s.y.max) = (-2.0, 3.0);
    });
    let mut hand = Hand(7.0);
    pen(&mut rec, BLUE, 2.0);
    say(&mut rec, "Draw impulses: one color, one equation", 0.8);
    for (k, weight) in [(0.0, 2.0), (1.0, 3.0), (2.0, -1.0)] {
        let impulse = line(&axes, &mut hand, &[[k, 0.0], [k, weight]], 40);
        rec.stroke(&impulse, 8, 0.6);
        rec.settle(3);
        rec.hold(0.8);
    }
    let id = charts(&mut rec)[0].0.clone();
    rec.ed().sel = vec![id];
    rec.settle(3);
    say(&mut rec, "One tap on X(z) …", 0.8);
    rec.press("X(z)");
    rec.settle(6);
    release(&mut rec);
    say(&mut rec, "… gives poles and zeros in the unit circle", 1.6);
    rec.press("Write down the steps");
    rec.settle(6);
    release(&mut rec);
    say(&mut rec, "… and the whole solution, step by step", 4.4);
    rec.finish();
}

/// What is drawn on the sheet, with a margin (room for the caption below).
fn everything(rec: &mut Rec) -> [f32; 4] {
    let elements = rec.ed().elements().iter();
    let boxes = elements.flat_map(kritzel_core::chart_legend::element_boxes);
    let all = boxes
        .reduce(|a, b| kritzel_core::geom::Bounds {
            l: a.l.min(b.l),
            t: a.t.min(b.t),
            r: a.r.max(b.r),
            b: a.b.max(b.b),
        })
        .expect("something on the sheet");
    [
        all.l as f32 - 14.0,
        all.t as f32 - 14.0,
        all.r as f32 + 14.0,
        all.b as f32 + 66.0,
    ]
}

/// A pulse and its spectrum stay linked: a wider pulse has a narrower spectrum.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme für das README"]
fn readme_media_chart_spectrum() {
    let start = [10.0, -24.0, 710.0, 318.0];
    let mut rec = open("chart-spectrum", "Signals and Systems", start);
    let axes = chart(&mut rec, (40.0, 50.0), Kind::Time, |s| s.formulas = true);
    let mut hand = Hand(11.0);
    pen(&mut rec, BLUE, 1.6);
    say(&mut rec, "Draw a pulse by hand …", 0.8);
    let corners = [[0.0, 0.0], [0.0, 1.5], [1.0, 1.5], [1.0, 0.0]];
    let pulse = line(&axes, &mut hand, &corners, 16);
    rec.stroke(&pulse, 5, 0.6);
    rec.settle(4);
    rec.hold(1.2);
    let id = charts(&mut rec)[0].0.clone();
    rec.ed().sel = vec![id];
    rec.settle(3);
    say(&mut rec, "… one tap, and its spectrum stands below it", 0.8);
    rec.press("Spectrum |X(f)|");
    // The caption would lie on the chart while the sheet moves.
    let caption = rec.caption.take();
    rec.settle(6);
    release(&mut rec);
    let [l, t, r, b] = everything(&mut rec);
    glide(&mut rec, [l, t - 96.0, r, b], 8);
    rec.caption = caption;
    rec.hold(1.2);
    touch(&mut rec, &axes, [0.5, 1.5]);
    say(
        &mut rec,
        "Both stay linked: a wider pulse, a narrower spectrum",
        0.6,
    );
    drag(&mut rec, &axes, &[[1.0, 0.75], [3.0, 0.75]], 16);
    release(&mut rec);
    rec.hold(2.6);
    rec.finish();
}

/// Measured points and their line of best fit with the steps, then a probability under a normal density.
#[test]
#[ignore = "Fensterlose GPU-Aufnahme für das README"]
fn readme_media_chart_fit() {
    let start = [10.0, -24.0, 710.0, 318.0];
    let mut rec = open("chart-fit", "Statistics", start);
    let axes = chart(&mut rec, (40.0, 60.0), Kind::Function, |s| {
        s.formulas = true;
        (s.x.min, s.x.max) = (0.0, 6.0);
        (s.y.min, s.y.max) = (0.0, 4.0);
    });
    pen(&mut rec, RED, 3.0);
    say(&mut rec, "Dot in your measured points …", 0.8);
    for at in [[0.5, 0.7], [1.5, 1.1], [2.5, 1.9], [3.5, 2.2], [4.5, 3.1]] {
        let (x, y) = page(&axes, at);
        let dot: Vec<(f32, f32)> = (0..=24)
            .map(|i| (i as f32 / 12.0 * std::f32::consts::TAU).sin_cos())
            .map(|(sin, cos)| (x + 1.1 * cos, y + 1.1 * sin))
            .collect();
        rec.stroke(&dot, 24, 0.6);
        rec.settle(1);
        rec.hold(0.25);
    }
    pen(&mut rec, BLUE, 1.6);
    let id = charts(&mut rec)[0].0.clone();
    rec.ed().sel = vec![id];
    rec.settle(3);
    rec.caption = None;
    rec.press("Insert ▾");
    rec.settle(2);
    rec.hold(0.8);
    rec.press("Line of best fit");
    rec.settle(6);
    say(&mut rec, "… and Kritzel draws the line of best fit", 1.4);
    rec.press("Write down the steps");
    rec.settle(6);
    release(&mut rec);
    say(
        &mut rec,
        "Means, slope, intercept and correlation, step by step",
        0.4,
    );
    let all = everything(&mut rec);
    glide(&mut rec, all, 8);
    rec.hold(4.0);
    rec.finish();
}
