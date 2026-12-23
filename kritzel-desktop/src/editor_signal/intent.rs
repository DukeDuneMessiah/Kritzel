//! Decisions that need an explicit tap. The existing face is the on-page preview.
//! A scope change belongs to the same recognition undo step.
use super::*;
use crate::widgets::chip;
use kritzel_core::signal_region::boundaries;

pub(super) struct Question {
    page: String,
    undo: usize,
    chart: String,
    look: Option<AreaLook>,
    prompt: Prompt,
    /// Asked about an area selected later, not about a hatching just drawn: an answer is an undo step of its own.
    later: bool,
    /// Where the hatching itself ends, when the face goes on far beyond it.
    pub(super) here: [Option<f64>; 2],
}

enum Prompt {
    Fill {
        face: Option<String>,
        sources: Vec<String>,
        interval: (f64, f64),
        color: i64,
        style: Shade,
        full_face: bool,
    },
}

#[derive(Debug, PartialEq)]
pub(super) enum Answer {
    Face,
    Ink,
    Shade(String, Option<(f64, f64)>),
    /// Only as far as the hatching itself goes.
    Here,
}

impl Question {
    /// Asked about what was just drawn (not about an area selected later).
    pub(super) fn is_fresh(&self) -> bool {
        !self.later
    }

    pub(super) fn chart(&self) -> &str {
        &self.chart
    }

    /// The area or curve it is about.
    pub(super) fn part(&self) -> Option<&str> {
        let Prompt::Fill { face, sources, .. } = &self.prompt;
        face.as_deref().or(sources.first().map(String::as_str))
    }
}

impl Editor {
    #[cfg(test)]
    pub(in crate::editor) fn chart_question_open(&self) -> bool {
        self.signal.question.is_some()
    }

    pub(super) fn ask_fill(
        &mut self,
        axes: &Axes,
        face: Option<String>,
        sources: Vec<String>,
        stroke: &kritzel_core::model::Stroke,
        look: Option<AreaLook>,
        color: i64,
    ) {
        if sources.is_empty() {
            return;
        }
        let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in stroke.p.as_chunks::<3>().0 {
            let t = axes.axis([p[0], p[1]])[0];
            a = a.min(t);
            b = b.max(t);
        }
        let mut style = Shade::Solid;
        let mut full_face = false;
        if let Some(f) = &face {
            let (lo, hi) = axes.x_range();
            let eps = (hi - lo) * 1e-6;
            full_face = self
                .elements()
                .iter()
                .find_map(|e| match e {
                    Element::Shape(s) if s.id == *f => {
                        let m = &s.extra["area"];
                        Some(
                            sources.len() == 1
                                && boundaries(m).all(|n| n == sources[0])
                                && m["a"].as_f64()? <= lo + eps
                                && m["b"].as_f64()? >= hi - eps,
                        )
                    }
                    _ => None,
                })
                .unwrap_or(false);
        } else if let Some(Element::Shape(s)) =
            self.elements().iter().find(|e| e.id() == Some(&sources[0]))
        {
            style = signal::shade(s);
            if let Some(span) = signal::shade_span(s) {
                (a, b) = span;
            }
        }
        self.signal.question = Some(Question {
            page: self.page_ref().id.clone(),
            undo: self.undo.len(),
            chart: axes.id().into(),
            look,
            later: false,
            here: [None; 2],
            prompt: Prompt::Fill {
                face,
                sources,
                interval: (a, b),
                color: color | 0xFF00_0000,
                style,
                full_face,
            },
        });
    }

    pub(super) fn bracket_at(&mut self, p: [f64; 2], pixels: f64) -> Option<String> {
        let reach = pixels / f64::from(self.zoom.max(0.05));
        self.chart_cache().iter().rev().find_map(|c| {
            let [a, b] = c.axes.geo().spec.bracket_handles()?.map(|q| c.axes.page(q));
            let d = geom::seg_dist(p[0], p[1], a[0], a[1], b[0], b[1]);
            let label = (p[0] - (a[0] + b[0]) / 2.).hypot(p[1] - (a[1] + b[1]) / 2.);
            let size = c.axes.geo().spec.label_size;
            (d <= reach || label <= size + reach).then(|| c.axes.id().to_owned())
        })
    }

    /// Opens the length of the Δt bracket for typing, on the bracket itself.
    pub(super) fn edit_bracket(&mut self, id: String) -> bool {
        let Some([a, b]) = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == id && !e.locked() => Spec::from_map(&d.s).study.bracket,
            _ => None,
        }) else {
            return false;
        };
        self.sel = vec![id.clone()];
        self.sel_bar = None;
        self.enter_value(&id, Field::Bracket, signal::format_value((b - a).abs()));
        if let Some(e) = self.signal.entry.as_mut() {
            e.panel = Some(id);
        }
        true
    }

    /// A typed length keeps the left end of the bracket where it is. One that does not fit changes nothing.
    pub(super) fn save_duration(&mut self, chart: &str, text: &str) -> bool {
        let Some(c) = self
            .chart_cache()
            .iter()
            .find(|c| c.axes.id() == chart)
            .cloned()
        else {
            return false;
        };
        let (Some([a, b]), Some(length)) = (c.axes.geo().spec.study.bracket, number_value(text))
        else {
            return false;
        };
        let (start, (lo, hi)) = (a.min(b), c.axes.x_range());
        let end = start + length;
        if !(length > 0. && start >= lo - 1e-9 && end <= hi + 1e-9) {
            self.signal.reason = Some("So lang ist die Achse nicht.");
            return false;
        }
        self.edit_chart(chart, true, |s| s.study.bracket = Some([start, end]));
        true
    }

    /// An area that is selected gets the same choices as right after hatching it.
    pub(super) fn ask_selected_area(&mut self) {
        let [id] = self.sel.as_slice() else {
            self.signal.asked_area = None;
            return;
        };
        if self.signal.asked_area.as_ref() == Some(id) && self.signal.question.is_some() {
            return;
        }
        let id = id.clone();
        self.signal.asked_area = None;
        let found = self.chart_cache().iter().find_map(|c| {
            let area = c.areas.iter().find(|a| a.id == id)?;
            let info = area.extra.get("area")?;
            let sources: Vec<String> = c
                .signals
                .iter()
                .filter(|s| boundaries(info).any(|n| n == s.id))
                .map(|s| s.id.clone())
                .collect();
            let interval = (info["a"].as_f64()?, info["b"].as_f64()?);
            let color = area.f.unwrap_or(area.c) | 0xFF00_0000;
            Some((c.axes.id().to_owned(), sources, interval, color))
        });
        let Some((chart, sources, interval, color)) = found else {
            return;
        };
        self.signal.asked_area = Some(id.clone());
        self.signal.question = Some(Question {
            page: self.page_ref().id.clone(),
            undo: self.undo.len(),
            chart,
            look: Some(self.area_look(&id)),
            later: true,
            here: [None; 2],
            prompt: Prompt::Fill {
                face: Some(id),
                sources,
                interval,
                color: color as u32 as i32 as i64,
                style: Shade::Solid,
                full_face: false,
            },
        });
    }

    fn area_look(&self, id: &str) -> AreaLook {
        use kritzel_core::sketch::{FillStyle, Sketch};
        let Some(Element::Shape(s)) = self.elements().iter().find(|e| e.id() == Some(id)) else {
            return AreaLook::Smooth;
        };
        match Sketch::of(s).map(|k| k.fill) {
            Some(FillStyle::Cross) => AreaLook::Cross,
            Some(_) => AreaLook::Hatch,
            None if s.f.is_some_and(|f| (f >> 24) & 0xff == 0x38) => AreaLook::Highlighter,
            None => AreaLook::Smooth,
        }
    }

    pub(super) fn answer_chart(&mut self, answer: Answer) {
        let Some(q) = self.signal.question.take() else {
            return;
        };
        if self.read_only || q.page != self.page_ref().id || q.undo != self.undo.len() {
            return;
        }
        if q.later && answer != Answer::Ink {
            self.snapshot();
        }
        match (q.prompt, answer) {
            (Prompt::Fill { face: Some(id), .. }, Answer::Here) => {
                for e in self.elements_mut() {
                    if let Element::Shape(s) = e
                        && s.id == id
                        && let Some(area) = s.extra.get_mut("area")
                    {
                        kritzel_core::signal_region::set_limits(area, q.here);
                    }
                }
                self.refit_chart_areas(&q.chart);
                self.dirty = true;
            }
            (Prompt::Fill { .. }, Answer::Ink) => {
                self.do_undo();
            }
            (
                Prompt::Fill {
                    sources,
                    face: Some(_),
                    ..
                },
                Answer::Face,
            ) => {
                // Switching back to one lobe must remove a previous whole-curve fill.
                if let [id] = sources.as_slice()
                    && let Some(axes) = self
                        .chart_cache()
                        .iter()
                        .find(|c| c.axes.id() == q.chart)
                        .map(|c| c.axes.clone())
                    && let Some(Element::Shape(s)) =
                        self.elements_mut().iter_mut().find(|e| e.id() == Some(id))
                    && signal::shade(s) != Shade::None
                {
                    signal::set_shade(s, &axes, Shade::None, None);
                    self.invalidate_shapes();
                }
            }
            (
                Prompt::Fill {
                    face,
                    sources,
                    color,
                    style,
                    ..
                },
                Answer::Shade(id, span),
            ) if sources.contains(&id) => {
                let Some(axes) = self
                    .chart_cache()
                    .iter()
                    .find(|c| c.axes.id() == q.chart)
                    .map(|c| c.axes.clone())
                else {
                    return;
                };
                let els = self.elements_mut();
                let Some(Element::Shape(s)) = els.iter_mut().find(|e| e.id() == Some(&id)) else {
                    return;
                };
                signal::set_shade(s, &axes, style, span);
                s.extra.insert("shadeColor".into(), color.into());
                // Whole-function shading replaces earlier lobes of this curve only.
                els.retain(|e| {
                    if face.as_deref().is_some_and(|f| e.id() == Some(f)) {
                        return false;
                    }
                    let Element::Shape(s) = e else { return true };
                    let Some(area) = s.extra.get("area") else {
                        return true;
                    };
                    span.is_some()
                        || area["chart"] != q.chart
                        || !boundaries(area).any(|n| n == id)
                        || boundaries(area).any(|n| n != id)
                });
                self.selection_scene = None;
                self.dirty = true;
                self.invalidate_shapes();
            }
            _ => {}
        }
    }

    pub(super) fn expire_chart_controls(&mut self) {
        if self.signal.question.as_ref().is_some_and(|q| {
            self.read_only || q.page != self.page_ref().id || q.undo != self.undo.len()
        }) {
            self.signal.question = None;
        }
    }

    /// How far a hatching reaches and how it looks. The area itself already shows the answer that is lit. `bar`: as
    /// buttons of the selection bar instead of chips.
    pub(super) fn fill_choices(&mut self, ui: &mut Ui, th: &Theme, bar: Option<sel_bar::Look>) {
        let Some(mut q) = self.signal.question.take() else {
            return;
        };
        let Some(chart) = self.chart_cache().iter().find(|c| c.axes.id() == q.chart) else {
            return;
        };
        let var = chart_legend::variable(&chart.axes.geo().spec);
        let paper = th.surface;
        // What reaches further: the whole of each curve the area touches.
        let Prompt::Fill {
            face,
            sources,
            interval,
            full_face,
            ..
        } = &q.prompt;
        let choice = |ui: &mut Ui, on: bool, label: &str, tip: &str| match bar {
            Some(lk) => {
                let label = egui::RichText::new(crate::i18n::tx(label));
                sel_bar::text_button(ui, 0., label, on, lk, tip).clicked()
            }
            None => chip(ui, th, on, label)
                .on_hover_text(crate::i18n::tx(tip))
                .clicked(),
        };
        let mut answer = None;
        let mut restyle = None;
        let one = sources.len() == 1;
        let names = chart_legend::names(&chart.signals, var);
        let wide = |id: &String| {
            let (i, shape) = chart
                .signals
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == *id)?;
            let sig = Signal::of(shape)?;
            let name = names[i].clone();
            let (a, b) = sig.visible_span(&chart.axes, Some(*interval));
            Some((name, argb(shape.c as u32), a, b))
        };
        // What the whole curve would add, in the words for its form. Nothing: a single pulse is filled already.
        let filled = (face.as_ref())
            .and_then(|id| chart.areas.iter().find(|a| a.id == *id))
            .and_then(|a| a.extra["area"]["A"].as_f64());
        let whole = |id: &String| {
            let shape = chart.signals.iter().find(|s| s.id == *id)?;
            let sig = Signal::of(shape)?;
            let all = sig.integral_area(&chart.axes, Some(shape), None);
            let same = |v: f64| filled.is_some_and(|f| (v - f).abs() < 1e-3 * (1. + f.abs()));
            if one && !*full_face && sig.period.is_none() && all.is_some_and(same) {
                return None;
            }
            Some(match (sig.form, sig.period) {
                (Form::Rect, Some(_)) => "Alle Rechtecke",
                (Form::Triangle, Some(_)) => "Alle Dreiecke",
                (Form::Sine, _) => "Alle Bögen",
                (Form::Saw, _) => "Alle Zähne",
                _ => "Ganze Kurve",
            })
        };
        let further = sources.iter().any(|id| whole(id).is_some());
        if face.is_some() {
            let tip = "Nur die Fläche, die schraffiert wurde";
            if !*full_face && further && choice(ui, true, "Nur diese", tip) {
                answer = Some(Answer::Face);
            }
        } else if let Some((id, (_, _, a, b))) = sources
            .first()
            .and_then(|id| Some((id, wide(id)?)))
            .filter(|(_, (_, _, a, b))| b - a > 1e-5)
            && choice(ui, true, "Nur hier", "Nur so weit, wie schraffiert ist")
        {
            answer = Some(Answer::Shade(id.clone(), Some((a, b))));
        }
        if q.here != [None; 2] && choice(ui, false, "Nur hier", "Nur so weit, wie schraffiert ist")
        {
            answer = Some(Answer::Here);
        }
        for id in sources {
            let (Some((name, color, _, _)), Some(all)) = (wide(id), whole(id)) else {
                continue;
            };
            ui.push_id(id, |ui| {
                let label = if one {
                    crate::i18n::tx(all)
                } else {
                    format!("{} · {name}", crate::i18n::tx(all))
                };
                if !one {
                    let (r, _) = ui.allocate_exact_size(
                        vec2(10., crate::widgets::row_height()),
                        Sense::hover(),
                    );
                    ui.painter().circle_filled(
                        r.center(),
                        4.,
                        crate::render::chart::readable(color, paper, 3.),
                    );
                }
                let tip = "Jede Fläche unter der ganzen Kurve";
                if choice(ui, *full_face, &label, tip) {
                    answer = Some(Answer::Shade(id.clone(), None));
                }
            });
        }
        if let Some(lk) = bar {
            sel_bar::separator(ui, lk);
        }
        if let (Some(id), Some(current)) = (face, &mut q.look) {
            for look in AreaLook::ALL {
                let on = *current == look;
                let resp = match bar {
                    Some(lk) => sel_bar::button(ui, lk.btn + 4., on, lk, look.label(), |p, r| {
                        paint_look(p, r.center(), look, lk.ink)
                    }),
                    None => crate::widgets::painted_icon_button(
                        ui,
                        th,
                        on,
                        look.label(),
                        |p, at, ink| paint_look(p, at, look, ink),
                    ),
                };
                if resp.clicked() {
                    *current = look;
                    restyle = Some((id.clone(), look));
                }
            }
        }
        if !q.later
            && chip(ui, th, false, "Strich behalten")
                .on_hover_text(crate::i18n::tx("So lassen, wie es gezeichnet ist"))
                .clicked()
        {
            answer = Some(Answer::Ink);
        }
        // In the bar it stays for as long as the area is selected.
        let done = bar.is_none()
            && crate::widgets::icon_button(
                ui,
                th,
                &mut self.text_icons,
                "mi_Close",
                false,
                "Ausblenden",
            )
            .clicked();
        if let Some((id, look)) = restyle {
            self.next_id += 1;
            let seed = self.next_id as u32;
            if q.later {
                self.snapshot();
                q.undo = self.undo.len();
            }
            if let Some(Element::Shape(s)) =
                self.elements_mut().iter_mut().find(|e| e.id() == Some(&id))
            {
                set_area_look(s, look, seed);
                self.dirty = true;
                self.invalidate_shapes();
            }
        }
        if done {
            return;
        }
        self.signal.question = Some(q);
        if let Some(a) = answer {
            self.answer_chart(a);
        }
    }
}

/// A look of a filled area as a small picture.
fn paint_look(p: &egui::Painter, at: Pos2, look: AreaLook, ink: Color32) {
    let r = Rect::from_center_size(at, vec2(16., 16.));
    let line = Stroke::new(1.3, ink);
    match look {
        AreaLook::Smooth => {
            p.rect_filled(r, 3., ink.gamma_multiply(0.45));
        }
        AreaLook::Highlighter => {
            p.rect_filled(r, 3., ink.gamma_multiply(0.18));
        }
        AreaLook::Hatch | AreaLook::Cross => {
            for k in [-5., 0., 5.] {
                let d = 8. - f32::abs(k) * 0.5;
                p.line_segment([at + vec2(k - d, d), at + vec2(k + d, -d)], line);
                if look == AreaLook::Cross {
                    p.line_segment([at + vec2(k - d, -d), at + vec2(k + d, d)], line);
                }
            }
        }
    }
    p.rect_stroke(r, 3., line, egui::StrokeKind::Outside);
}
