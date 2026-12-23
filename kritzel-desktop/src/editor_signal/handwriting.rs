//! Formulas written with the pen on a line beside a coordinate system. The strokes stay on the page where they were
//! written until they are read; what cannot be read stays as written. A job belongs to this draft only: dropping its
//! receiver makes a late result harmless.
use super::*;
use crate::pen::{Phase, Sample};
use kritzel_core::formula_ink::{self, Point, Reading};
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// The pen rests this long before the line is read.
const PAUSE: f64 = 0.78;
/// How long the user's own strokes stay after they were read: more strokes in this time belong to the same formula.
const LINGER: f64 = 1.8;
/// A shorter movement (screen points) is a tap, not writing.
const TAP: f32 = 6.;

/// A line that takes the pen.
pub(super) struct Zone {
    pub(super) rect: Rect,
    pub(super) chart: String,
    /// The curve whose formula it is, or the chart for a new one.
    pub(super) target: String,
    /// What is written there: the formula of a curve, or what an area integrates.
    pub(super) field: Field,
    /// Screen points per page point, so that small writing is read like large writing.
    pub(super) scale: f32,
}

pub(super) struct Draft {
    pub(super) chart: String,
    pub(super) target: String,
    pub(super) field: Field,
    page: String,
    undo: usize,
    pub(super) owner: Option<Source>,
    /// In page points: they stay in place while the view moves.
    pub(super) paths: Vec<Vec<Point>>,
    /// The line written on and everything written so far (page points): what comes next to it belongs to the formula,
    /// also after the first half of it was read and took its place.
    line: geom::Bounds,
    scale: f32,
    due: Option<f64>,
    job: Option<Receiver<Reading>>,
    pub(super) error: bool,
    /// Read and taken; the strokes show until this passes.
    pub(super) applied: bool,
}

impl Draft {
    fn changed(&mut self, now: f64) {
        self.job = None;
        self.due = (!self.paths.is_empty()).then_some(now + PAUSE);
        self.error = false;
        self.applied = false;
    }
}

impl Editor {
    pub(in crate::editor) fn cancel_formula_work(&mut self) {
        self.signal.writing = None;
        self.signal.zones.clear();
        self.signal.question = None;
    }

    pub(super) fn drop_formula_stroke(&mut self, now: f64) {
        if let Some(d) = self.signal.writing.as_mut().filter(|d| d.owner.is_none()) {
            d.paths.pop();
            d.changed(now);
            if d.paths.is_empty() {
                self.signal.writing = None;
            }
        }
    }

    pub(in crate::editor) fn formula_sample(
        &mut self,
        ui: &Ui,
        s: &Sample,
        cx: &CanvasFrame,
    ) -> bool {
        let now = ui.input(|i| i.time);
        let (x, y) = cx.view.to_page(s.pos);
        let owner = self.signal.writing.as_ref().and_then(|d| d.owner);
        if let Some(active) = owner {
            if active != s.src {
                return true;
            }
        } else {
            if s.phase != Phase::Down
                || s.src == Source::Touch
                || !cx.allow_start
                || self.read_only
                || cx.pen_eraser
                || self.tool == Tool::Eraser
                || self.live.is_some()
                || self.signal.drag.is_some()
                || self.signal.entry.is_some()
                || ui
                    .ctx()
                    .layer_id_at(s.pos)
                    .is_some_and(|l| l != ui.layer_id())
            {
                return false;
            }
            // Writing on: the strokes of one formula may leave its line a little.
            let going = self.signal.writing.as_ref().filter(|d| {
                let zoom = f64::from(cx.view.zoom.max(0.05));
                let (right, high) = (80. / zoom, 12. / zoom);
                (d.line.l - high..=d.line.r + right).contains(&f64::from(x))
                    && (d.line.t - high..=d.line.b + high).contains(&f64::from(y))
            });
            let zone = going
                .map(|d| (d.chart.clone(), d.target.clone(), d.field, d.scale, d.line))
                .or_else(|| {
                    let z = self.signal.zones.iter().find(|z| z.rect.contains(s.pos))?;
                    let (l, t) = cx.view.to_page(z.rect.min);
                    let (r, b) = cx.view.to_page(z.rect.max);
                    let line = geom::Bounds {
                        l: l.into(),
                        t: t.into(),
                        r: r.into(),
                        b: b.into(),
                    };
                    Some((z.chart.clone(), z.target.clone(), z.field, z.scale, line))
                });
            let Some((chart, target, field, scale, line)) = zone else {
                return false;
            };
            if self.sel.as_slice() != [target.clone()] {
                self.sel = vec![target.clone()];
                self.sel_bar = None;
                self.selection_scene = None;
            }
            if self
                .signal
                .writing
                .as_ref()
                .is_none_or(|d| d.target != target || d.field != field)
            {
                self.signal.writing = Some(Draft {
                    chart,
                    target,
                    field,
                    page: self.page_ref().id.clone(),
                    undo: self.undo.len(),
                    owner: None,
                    paths: vec![],
                    line,
                    scale,
                    due: None,
                    job: None,
                    error: false,
                    applied: false,
                });
            }
        }
        let Some(d) = self.signal.writing.as_mut() else {
            return false;
        };
        match s.phase {
            Phase::Down => {
                if d.owner.is_some() {
                    d.paths.pop();
                }
                if d.paths.len() >= formula_ink::MAX_STROKES {
                    d.error = true;
                    return true;
                }
                d.owner = Some(s.src);
                d.changed(now);
                d.due = None;
                d.paths.push(vec![[x, y]]);
            }
            Phase::Cancel => {
                d.paths.pop();
                d.owner = None;
                d.changed(now);
            }
            _ => {
                if let Some(path) = d.paths.last_mut()
                    && path.len() < formula_ink::MAX_POINTS
                    && path
                        .last()
                        .is_none_or(|p| (p[0] - x).hypot(p[1] - y) * cx.view.zoom > 0.65)
                {
                    path.push([x, y]);
                    d.line.r = d.line.r.max(x.into());
                    d.line.b = d.line.b.max(y.into());
                }
                if s.phase == Phase::Up {
                    d.owner = None;
                    d.changed(now);
                    // The first touch without a movement opens the line for typing (its click does that).
                    let tap = d.paths.len() == 1
                        && d.paths[0].iter().all(|p| {
                            (p[0] - d.paths[0][0][0]).hypot(p[1] - d.paths[0][0][1]) * cx.view.zoom
                                < TAP
                        });
                    if tap {
                        self.signal.writing = None;
                    }
                }
            }
        }
        if self
            .signal
            .writing
            .as_ref()
            .is_some_and(|d| d.paths.is_empty())
        {
            self.signal.writing = None;
        }
        ui.ctx().request_repaint();
        true
    }

    // Poll only after routing this frame's samples. A new pen down supersedes
    // an older reading even if its result became ready in the very same frame.
    pub(in crate::editor) fn tick_formula_ink(&mut self, ui: &Ui) {
        let Some(mut d) = self.signal.writing.take() else {
            return;
        };
        if self.read_only
            || self.page_ref().id != d.page
            || self.undo.len() != d.undo
            || self.sel.as_slice() != [d.target.as_str()]
        {
            return;
        }
        let now = ui.input(|i| i.time);
        let wait = |until: f64| {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64((until - now).max(0.)));
        };
        if d.applied && d.owner.is_none() {
            match d.due {
                Some(end) if now < end => wait(end),
                _ => {
                    ui.ctx().request_repaint();
                    return;
                }
            }
            self.signal.writing = Some(d);
            return;
        }
        if let Some(due) = d.due {
            if now < due {
                wait(due);
            } else {
                d.due = None;
                let k = d.scale;
                let origin = d.paths[0][0];
                let paths: Vec<Vec<Point>> = d
                    .paths
                    .iter()
                    .map(|p| {
                        p.iter()
                            .map(|q| [(q[0] - origin[0]) * k, (q[1] - origin[1]) * k])
                            .collect()
                    })
                    .collect();
                let glyphs = self.diagram.glyphs.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ui.ctx().clone();
                let integral = (d.field == Field::Integrand)
                    .then(|| self.integral_at(&d.target))
                    .flatten();
                crate::host::spawn_job(move || {
                    let read = match integral {
                        Some(at) => {
                            formula_ink::read_as(&paths, &glyphs, &|text| at.store(text).is_some())
                        }
                        None => formula_ink::read(&paths, &glyphs),
                    };
                    let _ = tx.send(read);
                    ctx.request_repaint();
                });
                d.job = Some(rx);
            }
        }
        let read = match d.job.as_ref().map(Receiver::try_recv) {
            Some(Ok(r)) => Some(r),
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => Some(Reading {
                text: String::new(),
                valid: false,
            }),
            _ => None,
        };
        if let Some(r) = read {
            d.job = None;
            let entry = Entry {
                id: d.target.clone(),
                kind: d.field,
                text: r.text,
                focus: false,
                error: false,
                reason: None,
                panel: Some(d.chart.clone()),
            };
            if r.valid && self.save_entry(&entry) {
                // From here on the strokes belong to the curve they made.
                d.target = self.sel[0].clone();
                d.undo = self.undo.len();
                d.applied = true;
                d.due = Some(now + LINGER);
            } else {
                d.error = true;
            }
            ui.ctx().request_repaint();
        }
        self.signal.writing = Some(d);
    }
}

#[cfg(test)]
impl Draft {
    pub(super) fn finished_for_test(&self) -> bool {
        self.job.is_none() && (self.due.is_none() || self.applied)
    }
}
