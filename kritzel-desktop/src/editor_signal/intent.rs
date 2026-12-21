//! Decisions that need an explicit tap. The existing face is the on-page preview.
//! A scope change belongs to the same recognition undo step.
use super::*;
use crate::widgets::{Kind as Button, button};
use kritzel_core::signal_region::boundaries;

pub(super) struct Question {
    page: String,
    undo: usize,
    chart: String,
    prompt: Prompt,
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
    Measure([String; 2]),
}

#[derive(Debug, PartialEq)]
pub(super) enum Answer {
    Face,
    Ink,
    Shade(String, Option<(f64, f64)>),
    Measure(Option<[f64; 2]>),
    Close,
}

impl Editor {
    pub(in crate::editor) fn chart_question_open(&self) -> bool {
        self.signal.question.is_some()
    }

    pub(super) fn ask_fill(
        &mut self,
        axes: &Axes,
        face: Option<String>,
        sources: Vec<String>,
        stroke: &kritzel_core::model::Stroke,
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
            prompt: Prompt::Fill {
                face,
                sources,
                interval: (a, b),
                color: stroke.c,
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

    pub(super) fn edit_bracket(&mut self, id: String) -> bool {
        let Some(pair) = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if d.id == id && !e.locked() => Spec::from_map(&d.s).study.bracket,
            _ => None,
        }) else {
            return false;
        };
        self.sel = vec![id.clone()];
        self.sel_bar = None;
        self.signal.question = Some(Question {
            page: self.page_ref().id.clone(),
            undo: self.undo.len(),
            chart: id,
            prompt: Prompt::Measure(pair.map(|v| v.to_string())),
        });
        true
    }

    pub(super) fn answer_chart(&mut self, answer: Answer) {
        let Some(q) = self.signal.question.take() else {
            return;
        };
        if self.read_only || q.page != self.page_ref().id || q.undo != self.undo.len() {
            return;
        }
        match (q.prompt, answer) {
            (Prompt::Fill { .. }, Answer::Ink) => {
                self.signal.area_offer = None;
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
                if let Some(o) = &mut self.signal.area_offer {
                    o.until = now_ms() as u64 + OFFER_MS;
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
                self.signal.area_offer = None;
                self.selection_scene = None;
                self.dirty = true;
                self.invalidate_shapes();
            }
            (Prompt::Measure(_), Answer::Measure(pair)) => {
                self.snapshot();
                self.edit_chart_quietly(&q.chart, |s| s.study.bracket = pair);
                self.invalidate_shapes();
            }
            _ => {}
        }
    }

    pub(in crate::editor) fn chart_question_ui(&mut self, ui: &Ui, th: &Theme, icons: &mut Icons) {
        let Some(mut q) = self.signal.question.take() else {
            return;
        };
        if self.read_only || q.page != self.page_ref().id || q.undo != self.undo.len() {
            return;
        }
        let Some(chart) = self.chart_cache().iter().find(|c| c.axes.id() == q.chart) else {
            return;
        };
        let mut answer = None;
        let modal = crate::material::card(
            ui.ctx(),
            th,
            egui::Id::unique(("chart_question", &q.chart)),
            390.,
            |ui| match &mut q.prompt {
                Prompt::Measure(text) => {
                    crate::material::card_title(
                        ui,
                        th,
                        "Zeitintervall Δt",
                        Some("Ziehe die Enden der Messklammer oder gib die Grenzen ein."),
                    );
                    let (lo, hi) = chart.axes.x_range();
                    let mut pair = [0.; 2];
                    let mut valid = true;
                    for (i, v) in text.iter_mut().enumerate() {
                        crate::widgets::row(ui, |ui| {
                            ui.label(format!("t{} =", if i == 0 { "₁" } else { "₂" }));
                            crate::widgets::text_field(ui, th, v, "", 145.);
                        });
                        if let Some(n) = number_value(v).filter(|n| (lo..=hi).contains(n)) {
                            pair[i] = n;
                        } else {
                            valid = false;
                        }
                    }
                    valid &= pair[0] < pair[1];
                    if valid {
                        ui.label(format!("Δt = {}", signal::format_value(pair[1] - pair[0])));
                    } else {
                        ui.colored_label(
                            th.err,
                            crate::i18n::tx("Wähle zwei aufsteigende Werte innerhalb der Achse."),
                        );
                    }
                    if button(
                        ui,
                        th,
                        icons,
                        Button::Secondary,
                        None,
                        "Messklammer entfernen",
                        true,
                    )
                    .clicked()
                    {
                        answer = Some(Answer::Measure(None));
                    }
                    match crate::material::card_buttons(
                        ui,
                        th,
                        Some("Abbrechen"),
                        "Übernehmen",
                        false,
                    ) {
                        Some(true) if valid => answer = Some(Answer::Measure(Some(pair))),
                        Some(false) => answer = Some(Answer::Close),
                        _ => {}
                    }
                }
                Prompt::Fill {
                    face,
                    sources,
                    interval,
                    full_face,
                    ..
                } => {
                    crate::material::card_title(
                        ui,
                        th,
                        "Welche Fläche möchtest du füllen?",
                        Some(
                            "Die Füllung folgt der Funktion. Bei der ganzen Kurve zählen auch die Abschnitte unter der Achse.",
                        ),
                    );
                    if face.is_some()
                        && !*full_face
                        && button(
                            ui,
                            th,
                            icons,
                            Button::Primary,
                            None,
                            "Nur diese Fläche",
                            true,
                        )
                        .clicked()
                    {
                        answer = Some(Answer::Face);
                    }
                    for id in sources {
                        let Some(shape) = chart.signals.iter().find(|s| s.id == *id) else {
                            continue;
                        };
                        let Some(sig) = Signal::of(shape) else {
                            continue;
                        };
                        let constant = sig.form == Form::Line && sig.height == 0.;
                        let label = match sig.form {
                            Form::Sine => "Alle Flächen des Sinus",
                            Form::Line if constant => "Gesamte Konstante",
                            Form::Line => "Gesamte Gerade",
                            _ => "Alle Flächen der Funktion",
                        };
                        ui.add_space(4.);
                        if let Some(formula) =
                            signal::formula_of(shape, &chart.axes.geo().spec.x_name)
                        {
                            ui.label(
                                egui::RichText::new(formula)
                                    .color(th.ink)
                                    .font(font(14., W::Medium)),
                            );
                        }
                        if (constant || face.is_none() || *full_face)
                            && interval.1 - interval.0 > 1e-5
                        {
                            let (a, b) = sig.visible_span(&chart.axes, Some(*interval));
                            if b > a
                                && button(
                                    ui,
                                    th,
                                    icons,
                                    Button::Secondary,
                                    None,
                                    &format!(
                                        "{}  [{} … {}]",
                                        crate::i18n::tx("Nur markierter Abschnitt"),
                                        signal::format_value(a),
                                        signal::format_value(b)
                                    ),
                                    true,
                                )
                                .clicked()
                            {
                                answer = Some(Answer::Shade(id.clone(), Some((a, b))));
                            }
                        }
                        if button(ui, th, icons, Button::Secondary, None, label, true).clicked() {
                            answer = Some(Answer::Shade(id.clone(), None));
                        }
                    }
                    ui.add_space(6.);
                    if crate::widgets::chip(ui, th, false, "Handschrift behalten").clicked() {
                        answer = Some(Answer::Ink);
                    }
                }
            },
        );
        if modal.should_close() && answer.is_none() {
            answer = Some(if matches!(q.prompt, Prompt::Fill { .. }) {
                Answer::Ink
            } else {
                Answer::Close
            });
        }
        self.signal.question = Some(q);
        if let Some(a) = answer {
            self.answer_chart(a);
        }
    }
}
