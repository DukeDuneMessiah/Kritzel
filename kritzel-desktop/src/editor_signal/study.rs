use super::*;
use crate::i18n::tx;
use diagram::study::{Connection, Input, Operation};
use kritzel_core::{phasor, transfer::Cx};

pub(super) fn compatible(a: &Axes, b: &Axes) -> bool {
    let (a, b) = (&a.geo().spec, &b.geo().spec);
    Kind::of(a) == Kind::Time
        && Kind::of(b) == Kind::Time
        && a.x_name == b.x_name
        && a.x.min == b.x.min
        && a.x.max == b.x.max
        && !a.x_log
        && !b.x_log
}

impl Editor {
    pub(super) fn extra_transforms(
        &mut self,
        ui: &mut Ui,
        th: &Theme,
        signals: &[DocShape],
        kind: Kind,
    ) -> Option<TransformMode> {
        let row = |ui: &mut Ui, title: &str, hint: &str, dots: &[Color32]| {
            crate::widgets::detail_row(ui, th, title, hint, dots, false, true).clicked()
        };
        if kind == Kind::Sequence {
            for shape in signals
                .iter()
                .filter(|s| signal::discrete_stems(s).len() >= 2)
            {
                for (linear, title) in [(true, "Linear rekonstruieren"), (false, "Werte halten")] {
                    if row(
                        ui,
                        title,
                        "Zwischen den Messwerten auf t/Tₛ",
                        &[argb(shape.c as u32)],
                    ) {
                        return Some(TransformMode::Recover {
                            id: shape.id.clone(),
                            linear,
                        });
                    }
                }
            }
            return None;
        }
        let names = self.names_of(signals);
        let operands: Vec<_> = signals
            .iter()
            .enumerate()
            .filter(|(_, s)| kritzel_core::sampling::can_sample(s))
            .take(4)
            .collect();
        for (pos, &(i, x)) in operands.iter().enumerate() {
            for &(j, y) in &operands[pos + 1..] {
                let dots = [argb(x.c as u32), argb(y.c as u32)];
                let hint = format!("{} + {}", names[i], names[j]);
                if row(ui, "Signale addieren", &hint, &dots) {
                    return Some(TransformMode::Overlay {
                        a: x.id.clone(),
                        b: y.id.clone(),
                        slide: false,
                    });
                }
                let hint = format!("{}(τ) · {}(t − τ)", names[i], names[j]);
                if row(ui, "Faltung schrittweise ansehen", &hint, &dots) {
                    return Some(TransformMode::Overlay {
                        a: x.id.clone(),
                        b: y.id.clone(),
                        slide: true,
                    });
                }
            }
        }
        if kind != Kind::Time {
            return None;
        }
        let axes = self
            .selected_coordinate_system()
            .map(|(_, a)| a)
            .or_else(|| self.selected_signal().map(|(_, _, a)| a))?;
        for (i, chart) in self.chart_cache().iter().enumerate() {
            if !compatible(&axes, &chart.axes) || axes.id() == chart.axes.id() {
                continue;
            }
            let theirs = chart_legend::names(&chart.signals, "t");
            for (a, x) in signals.iter().enumerate() {
                for (b, y) in chart.signals.iter().enumerate() {
                    if !signal_domain::bode_operands(x, y) {
                        continue;
                    }
                    let name = format!("{} → #{} · {}", names[a], i + 1, theirs[b]);
                    if row(
                        ui,
                        "Bode mit anderem Diagramm",
                        &name,
                        &[argb(x.c as u32), argb(y.c as u32)],
                    ) {
                        return Some(TransformMode::TransferBode {
                            input: x.id.clone(),
                            output: y.id.clone(),
                        });
                    }
                }
            }
        }
        None
    }

    fn bode_partner(&self, chart: &Diagram, sp: &Spec) -> Option<(String, Spec)> {
        let link = sp.link.as_ref()?;
        let group = link.group.as_ref()?;
        self.elements().iter().find_map(|e| {
            let Element::Diagram(other) = e else {
                return None;
            };
            if other.id == chart.id || e.locked() {
                return None;
            }
            let peer = kritzel_core::chart_link::Link::read(&other.s)?;
            if peer.group.as_ref() != Some(group)
                || peer.src != link.src
                || peer.mode != link.mode
                || peer.ids != link.ids
                || peer.part == link.part
            {
                return None;
            }
            let spec = Spec::from_map(&other.s);
            (sp.bode + spec.bode == 3 && spec.x_name == sp.x_name).then(|| (other.id.clone(), spec))
        })
    }

    pub(super) fn study_input(&mut self, input: Input, text: &str) -> bool {
        if text.len() > 256 {
            return false;
        }
        let Some(v) = text
            .split(';')
            .map(|x| number_value(x.trim()))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if let Some(h) = input.transfer(&v) {
            return self.save_transfer(&h);
        }
        let Some((chart, axes)) = self.selected_coordinate_system() else {
            return false;
        };
        let sp = &axes.geo().spec;
        let Some(points) = input.points(&v) else {
            return false;
        };
        if matches!(input, Input::Pair | Input::Bode) {
            if sp.bode == 0 {
                return false;
            }
            let mut targets = Vec::new();
            if input == Input::Pair {
                let Some((id, other)) = self.bode_partner(&chart, sp) else {
                    return false;
                };
                targets.push((id, other));
            }
            targets.push((chart.id, sp.clone()));
            if targets.iter().any(|(_, s)| {
                s.study.points.len() >= 256
                    || !s.visible_measurement(
                        points[if input == Input::Pair && s.bode == 2 {
                            1
                        } else {
                            0
                        }],
                    )
            }) {
                self.signal.reason = Some("Messpunkt ausserhalb der Achsen oder Messreihe voll");
                return false;
            }
            self.snapshot();
            for (id, s) in targets {
                let p = points[if input == Input::Pair && s.bode == 2 {
                    1
                } else {
                    0
                }];
                self.edit_chart(&id, false, |s| s.study.points.push(p));
            }
            self.selection_scene = None;
            self.invalidate_shapes();
            return true;
        }
        if input == Input::ThreePhase && !sp.study.points.is_empty() {
            return false;
        }
        self.add_vectors(points, input == Input::ThreePhase)
    }

    fn add_vectors(&mut self, points: Vec<[f64; 2]>, star: bool) -> bool {
        let Some((_, axes)) = self.selected_coordinate_system() else {
            return false;
        };
        let sp = &axes.geo().spec;
        if !matches!(Kind::of(sp), Kind::Complex | Kind::Phasor | Kind::ZPlane)
            || sp.study.points.len() + points.len() > 256
        {
            return false;
        }
        self.change_coordinate_system(|s, d| {
            s.study.points.extend(points);
            s.study.connection = star.then_some(Connection::Star);
            if s.study.points.iter().any(|&p| !s.visible_measurement(p)) {
                let reach = s
                    .study
                    .points
                    .iter()
                    .flatten()
                    .map(|v| v.abs())
                    .fold(0_f64, f64::max);
                if reach > 0. {
                    let step = 10_f64.powf((reach / 3.).log10().ceil());
                    let lim = (reach / step).ceil() * step;
                    for a in [&mut s.x, &mut s.y] {
                        a.min = a.min.min(-lim);
                        a.max = a.max.max(lim);
                        a.step = a.step.max(step);
                    }
                    if let Some(h) = diagram::equal_scale_height(s, d.w) {
                        d.h = h;
                    }
                }
            }
        });
        true
    }

    pub(super) fn study_controls(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        d: &Diagram,
        s: &Spec,
        k: Kind,
    ) {
        if k == Kind::Time && !s.x_log && s.study.bracket.is_some() {
            let pair = s.bracket_handles();
            let label = pair.map_or_else(
                || "Δt".into(),
                |[a, b]| {
                    format!(
                        "Δt = {} {}",
                        signal::format_value((a[0] - b[0]).abs()),
                        signal_domain::time_unit(&s.x_name).unwrap_or("")
                    )
                },
            );
            if sel_bar::text_button(
                ui,
                0.,
                egui::RichText::new(label),
                pair.is_some(),
                lk,
                "Messklammer einblenden oder bearbeiten, Enden im Bild ziehen",
            )
            .clicked()
            {
                if pair.is_some() {
                    self.edit_bracket(d.id.clone());
                } else {
                    self.change_coordinate_system(|s, _| {
                        s.study.bracket =
                            Some([0.3, 0.7].map(|t| s.x.min + t * (s.x.max - s.x.min)));
                    });
                }
            }
            return;
        }
        let complex = matches!(k, Kind::Complex | Kind::ZPlane | Kind::Phasor);
        if !complex && s.bode == 0 {
            return;
        }
        let title = if complex {
            "Zeiger rechnen"
        } else {
            "Messpunkte"
        };
        let resp = sel_bar::text_button(
            ui,
            0.,
            egui::RichText::new(format!("{} ▾", tx(title))),
            false,
            lk,
            title,
        );
        sel_bar::menu_sized(&resp, 340., |ui| {
            ui.set_min_width(270.);
            let pts = &s.study.points;
            let row = |ui: &mut Ui, name: &str, hint: &str| {
                crate::widgets::detail_row(ui, th, name, hint, &[], false, true).clicked()
            };
            let mut choices = Vec::new();
            if complex {
                choices.extend([
                    (Input::Point, "Komplexer Punkt"),
                    (Input::Polar, "Zeiger polar"),
                    (Input::Series, "Impedanz einer RLC-Reihenschaltung"),
                ]);
                if pts.is_empty() {
                    choices.push((Input::ThreePhase, "Drehstrom in Stern oder Dreieck"));
                }
            } else {
                if self.bode_partner(d, s).is_some() {
                    choices.push((Input::Pair, "Messung in beide Diagramme"));
                }
                choices.push((Input::Bode, "Messung in dieses Diagramm"));
            }
            if k.transfer_var() == Some('s') && s.link.is_none() {
                choices.extend([
                    (Input::Pid, "PID-Regler als H(s)"),
                    (Input::State, "Zustandsraum mit zwei Zuständen als H(s)"),
                ]);
            }
            for (input, name) in choices {
                if row(ui, name, input.fields()) {
                    self.enter_value(&d.id, Field::Study(input), String::new());
                    ui.close();
                }
            }
            if let Some(&[x, y]) = pts.last() {
                let hint = if complex {
                    format!(
                        "{} = {}",
                        phasor::cartesian(Cx(x, y)),
                        phasor::polar(Cx(x, y))
                    )
                } else {
                    format!("({x} | {y})")
                };
                if row(ui, "Letzten Punkt entfernen", &hint) {
                    self.change_coordinate_system(|s, _| {
                        s.study.points.pop();
                        s.study.connection = None;
                    });
                    ui.close();
                }
            }
            if let Some(connection) = s.study.connection {
                let (label, next) = if connection == Connection::Star {
                    ("Dreieck zeigen", Connection::Delta)
                } else {
                    ("Stern zeigen", Connection::Star)
                };
                if row(ui, label, "Y ↔ Δ") {
                    self.change_coordinate_system(|s, _| s.study.connection = Some(next));
                    ui.close();
                }
            }
            if complex && let [.., a, b] = pts.as_slice() {
                super::super::pointer::menu_caption(ui, th, "Letzte zwei Zeiger A und B");
                ui.label(format!(
                    "A = {}   B = {}",
                    phasor::cartesian(Cx(a[0], a[1])),
                    phasor::cartesian(Cx(b[0], b[1]))
                ));
                for (op, name) in [
                    (Operation::Add, "A + B"),
                    (Operation::Subtract, "A − B"),
                    (Operation::Multiply, "A · B"),
                    (Operation::Divide, "A / B"),
                    (Operation::Parallel, "A ∥ B"),
                ] {
                    if let Some(p) = op.apply([*a, *b])
                        && row(ui, name, &phasor::cartesian(Cx(p[0], p[1])))
                    {
                        self.add_vectors(vec![p], false);
                        ui.close();
                    }
                }
            }
        });
    }
}
