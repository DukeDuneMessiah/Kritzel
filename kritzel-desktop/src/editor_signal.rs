//! Shared signal diagram editor. The diagram model and paths live in kritzel-core.
use super::*;
use crate::widgets::{self, Kind as Button};
use kritzel_core::signal::{Correlation, Kind, MAX_SIGNALS, Signal, Trace};

const PRESETS: [(Kind, &str); 8] = [
    (Kind::Sine, "Sinus"),
    (Kind::Dirac, "Dirac-Impuls"),
    (Kind::Step, "Sprung"),
    (Kind::Pulse, "Rechteckimpuls"),
    (Kind::Square, "Periodisches Rechteck"),
    (Kind::Triangle, "Dreieckimpuls"),
    (Kind::Ramp, "Rampe"),
    (Kind::Exponential, "Exponentieller Abfall"),
];

#[derive(Clone)]
struct Draft {
    kind: Kind,
    captured: bool,
    amplitude: String,
    delay: String,
    scale: String,
    width: String,
    period: String,
    frequency: bool,
    phase: String,
    offset: String,
    slope: String,
    duration: String,
}

impl From<Signal> for Draft {
    fn from(s: Signal) -> Self {
        let format = display;
        Self {
            kind: s.kind,
            captured: s.duration.is_some(),
            amplitude: format(s.amplitude),
            delay: format(s.delay),
            scale: format(s.scale),
            width: format(s.width),
            period: format(s.period),
            frequency: false,
            phase: format(s.phase),
            offset: format(s.offset),
            slope: format(s.slope),
            duration: s.duration.map(format).unwrap_or_default(),
        }
    }
}

impl Draft {
    fn read(&self) -> Option<Signal> {
        use crate::editor::geometry_ui::parse_number as num;
        let kind = self.kind;
        let mut s = Signal {
            kind,
            amplitude: num(&self.amplitude)?,
            delay: num(&self.delay)?,
            scale: num(&self.scale)?,
            ..Signal::default()
        };
        if kind != Kind::Dirac {
            s.offset = num(&self.offset)?;
        }
        if matches!(kind, Kind::Sine | Kind::Square) {
            let value = num(&self.period)?;
            s.period = if self.frequency { value.recip() } else { value };
        }
        if kind == Kind::Sine {
            s.phase = num(&self.phase)?;
            if self.captured {
                s.duration = Some(num(&self.duration)?);
                s.slope = num(&self.slope)?;
            }
        }
        if matches!(
            kind,
            Kind::Pulse | Kind::Square | Kind::Triangle | Kind::Exponential
        ) {
            s.width = num(&self.width)?;
        }
        s.valid().then_some(s)
    }

    fn fields(&mut self) -> Vec<(&'static str, &mut String)> {
        let amplitude = match self.kind {
            Kind::Dirac => "Gewicht vor Zeitskalierung",
            Kind::Ramp => "Rampensteigung",
            _ => "Amplitude",
        };
        let mut fields = vec![
            (amplitude, &mut self.amplitude),
            ("Zeitversatz", &mut self.delay),
            ("Zeitfaktor", &mut self.scale),
        ];
        if self.kind != Kind::Dirac {
            fields.push(("Vertikaler Offset", &mut self.offset));
        }
        if matches!(self.kind, Kind::Sine | Kind::Square) {
            let label = if self.frequency {
                "Frequenz"
            } else {
                "Periode"
            };
            fields.push((label, &mut self.period));
        }
        if self.kind == Kind::Sine {
            fields.push(("Phase (°)", &mut self.phase));
            if self.captured {
                fields.extend([
                    ("Signaldauer", &mut self.duration),
                    ("Steigung der Mittellinie", &mut self.slope),
                ]);
            }
        }
        match self.kind {
            Kind::Pulse | Kind::Square | Kind::Triangle => {
                fields.push(("Impulsbreite", &mut self.width))
            }
            Kind::Exponential => fields.push(("Zeitkonstante", &mut self.width)),
            _ => {}
        }
        fields
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Signals,
    Axes,
    Correlation,
}

pub(in crate::editor) struct SignalEditor {
    page: String,
    id: String,
    active: usize,
    signals: Vec<Draft>,
    spec: Spec,
    axes: [String; 6],
    panel: Panel,
    add: bool,
    undo_started: bool,
    drag_offset: Option<f64>,
    lag: String,
    correlation_value: Option<f64>,
    correlation_sweep: Vec<[f64; 2]>,
    sweep_input: Option<(usize, Vec<Signal>)>,
    valid: bool,
}

fn display(value: f64) -> String {
    kritzel_core::locale::decimal(&value.to_string())
}

impl SignalEditor {
    fn new(page: String, id: String, spec: Spec, panel: Panel) -> Self {
        let axes = [
            spec.x.min,
            spec.x.max,
            spec.x.step,
            spec.y.min,
            spec.y.max,
            spec.y.step,
        ]
        .map(display);
        let signals: Vec<_> = spec
            .signals
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(Draft::from)
            .collect();
        let (correlation_sweep, sweep_input) = match (spec.correlation, &spec.signals) {
            (Some(mode), Some(signals)) => (
                mode.sweep(signals).unwrap_or_default(),
                Some((mode.reference, signals.clone())),
            ),
            _ => (Vec::new(), None),
        };
        Self {
            page,
            id,
            active: 0,
            add: signals.is_empty(),
            signals,
            axes,
            panel,
            lag: display(spec.correlation.map_or(0.0, |mode| mode.lag)),
            correlation_value: spec
                .correlation
                .and_then(|m| m.product(spec.signals.as_deref()?))
                .map(|(_, value)| value),
            correlation_sweep,
            sweep_input,
            valid: true,
            spec,
            undo_started: false,
            drag_offset: None,
        }
    }

    fn refresh_sweep(&mut self, spec: &Spec) {
        let Some(mode) = spec.correlation else {
            return;
        };
        let Some(signals) = &spec.signals else {
            return;
        };
        if self
            .sweep_input
            .as_ref()
            .is_none_or(|(index, old)| *index != mode.reference || old != signals)
        {
            self.correlation_sweep = mode.sweep(signals).unwrap_or_default();
            self.sweep_input = Some((mode.reference, signals.clone()));
        }
    }

    fn values(&self) -> Option<Spec> {
        use crate::editor::geometry_ui::parse_number;
        let mut spec = self.spec.clone();
        spec.traces.truncate(
            spec.traces
                .iter()
                .rposition(Option::is_some)
                .map_or(0, |last| last + 1),
        );
        let mut axes = self.axes.iter().map(|value| parse_number(value));
        let mut axis = || {
            Some(diagram::Axis {
                min: axes.next()??,
                max: axes.next()??,
                step: axes.next()??,
            })
        };
        spec.x = axis()?;
        spec.y = axis()?;
        if !spec.accepts_signals() || spec.x.step <= 0.0 || spec.y.step <= 0.0 {
            return None;
        }
        let signals: Vec<_> = self
            .signals
            .iter()
            .map(Draft::read)
            .collect::<Option<_>>()?;
        if self.panel == Panel::Correlation && signals.len() >= 2 {
            let previous = spec
                .correlation
                .map_or(signals.len() - 1, |mode| mode.reference);
            let reference = previous.min(signals.len() - 1);
            let lag = parse_number(&self.lag).filter(|v| v.abs() <= 1e6)?;
            spec.correlation = Some(Correlation { reference, lag });
        } else {
            spec.correlation = None;
        }
        spec.signals = Some(signals);
        Some(spec)
    }
}

impl Editor {
    pub(in crate::editor) fn begin_signal_diagram(&mut self) {
        self.diagram.insert_at = None;
        let mut spec = Spec::signal_plot(Vec::new());
        spec.signal_look = self.shape_sketch.min(2);
        spec.signal_seed = kritzel_core::sketch::seed(now_ms(), self.next_id);
        self.create_diagram(&spec);
        self.open_created_signal_editor(spec, true);
    }

    pub(in crate::editor) fn wave_into_signal_diagram(
        &mut self,
        id: &str,
        wave: kritzel_core::wave::Wave,
    ) {
        let Some(source) = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(id) && !e.locked())
        else {
            return;
        };
        let (points, color, width): (Vec<_>, _, _) = match source {
            Element::Shape(s) => (s.p.as_chunks::<2>().0.to_vec(), s.c, s.w),
            Element::Stroke(s) => (
                s.p.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|p| [p[0], p[1]])
                    .collect(),
                s.c,
                s.w,
            ),
            _ => return,
        };
        let Some(trace) = Trace::capture(wave, &points, color, width) else {
            return;
        };
        let wave = wave.left_to_right();
        let mut spec = Spec::signal_plot(vec![trace.source]);
        let duration = wave.periods();
        // Place the time origin at the start of the source and reserve some room around its actual ink.
        spec.x.min = -0.5;
        let time_end = (duration + 0.2)
            .max(1.2)
            .max(spec.x.min + 21.0 / wave.period);
        spec.x.max = (time_end * 1000.0).ceil() / 1000.0;
        let half_height = (10.5 / wave.amplitude).max(1.0);
        let min = trace
            .points
            .iter()
            .map(|p| p[1])
            .fold(-half_height, f64::min)
            - 0.32;
        let max = trace
            .points
            .iter()
            .map(|p| p[1])
            .fold(half_height, f64::max)
            + 0.32;
        spec.y.min = (min * 1000.0).floor() / 1000.0;
        spec.y.max = (max * 1000.0).ceil() / 1000.0;
        spec.transparent = true;
        spec.signal_look = self.shape_sketch.clamp(1, 2);
        spec.signal_seed = kritzel_core::sketch::seed(now_ms(), self.next_id);
        spec.traces.push(Some(trace));
        let bounds = diagram::capture_bounds(&spec, wave);
        self.create_diagram_replacing(&spec, Some((id, bounds)));
        self.open_created_signal_editor(spec, true);
    }

    fn open_created_signal_editor(&mut self, spec: Spec, undo_started: bool) {
        if let Some(id) = self.sel.first() {
            let mut edit =
                SignalEditor::new(self.page_ref().id.clone(), id.clone(), spec, Panel::Signals);
            edit.undo_started = undo_started;
            self.diagram.signal = Some(edit);
        }
    }

    pub(super) fn edit_signal_axes(&mut self, d: &Diagram) {
        self.open_signal_editor(d, Panel::Axes);
    }

    fn open_signal_editor(&mut self, d: &Diagram, panel: Panel) {
        let spec = Spec::from_map(&d.s);
        if spec.accepts_signals() {
            let panel = if panel == Panel::Signals && spec.correlation.is_some() {
                Panel::Correlation
            } else {
                panel
            };
            self.sel = vec![d.id.clone()];
            self.diagram.signal = Some(SignalEditor::new(
                self.page_ref().id.clone(),
                d.id.clone(),
                spec,
                panel,
            ));
        }
    }

    pub(in crate::editor) fn signal_selection_button(&mut self, ui: &mut Ui, look: sel_bar::Look) {
        let [id] = self.sel.as_slice() else {
            return;
        };
        let Some(d) = self.elements().iter().find_map(|e| match e {
            Element::Diagram(d) if &d.id == id && !e.locked() => Some(d),
            _ => None,
        }) else {
            return;
        };
        let enabled = |key| d.s.get(key).and_then(serde_json::Value::as_bool) == Some(true);
        let mode = |key| {
            d.s.get(key)
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
        };
        if enabled("xl")
            || enabled("yl")
            || enabled("yi")
            || mode("k") != 0
            || mode("bd") != 0
            || mode("g") == 3
        {
            return;
        }
        let open = self
            .diagram
            .signal
            .as_ref()
            .is_some_and(|edit| edit.id == *id);
        sel_bar::separator(ui, look);
        if sel_bar::text_button(
            ui,
            0.0,
            egui::RichText::new(crate::i18n::t("Signale")),
            open,
            look,
            "Signale bearbeiten",
        )
        .clicked()
        {
            if open {
                self.diagram.signal = None;
            } else {
                self.open_signal_editor(&d.clone(), Panel::Signals);
            }
        }
    }

    pub(super) fn signal_inline_ui(&mut self, ui: &Ui, th: &Theme) {
        let Some(mut edit) = self.diagram.signal.take() else {
            return;
        };
        let Some(canvas) = self.canvas_rect else {
            self.diagram.signal = Some(edit);
            return;
        };
        if self.page_ref().id != edit.page || !self.sel.contains(&edit.id) {
            return;
        }
        let Some(index) = self
            .elements()
            .iter()
            .position(|e| matches!(e, Element::Diagram(d) if d.id == edit.id && !e.locked()))
        else {
            return;
        };
        let Element::Diagram(d) = &self.elements()[index] else {
            return;
        };
        let geo = Geo::from_element(d);
        let view = self.view(canvas);
        let chart = Rect::from_two_pos(
            view.to_screen(geo.x as f32, geo.y as f32),
            view.to_screen((geo.x + geo.w) as f32, (geo.y + geo.h) as f32),
        );
        let attached = chart.intersect(canvas);
        if !attached.is_positive() {
            self.diagram.signal = Some(edit);
            return;
        }
        let inline_fields = self.signal_time_handle(ui, th, &geo, view, canvas, &mut edit);
        let width = (canvas.width() - 18.0).clamp(200.0, 392.0);
        let beside = canvas.right() - attached.right() >= width + 22.0;
        let free_below = canvas.bottom() - attached.bottom();
        let (anchor, height) = if beside {
            (
                pos2(attached.right(), attached.top()),
                (canvas.bottom() - attached.top() - 12.0).clamp(170.0, 390.0),
            )
        } else if free_below >= 195.0 {
            (
                attached.left_bottom(),
                (free_below - 10.0).clamp(170.0, 325.0),
            )
        } else {
            (pos2(attached.left(), canvas.bottom() - 192.0), 180.0)
        };
        let area_id = ui.scope_id().with(("signal_inline", &edit.id));
        let response = Area::new(area_id)
            .order(Order::Foreground)
            .fixed_pos(anchor)
            .constrain_to(canvas)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(th.surface)
                    .stroke(Stroke::new(1.0, th.line2))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        let close = ui
                            .horizontal_wrapped(|ui| {
                                for (tab, label) in [
                                    (Panel::Signals, "Signale"),
                                    (Panel::Axes, "Achsen"),
                                    (Panel::Correlation, "Kreuzkorrelation"),
                                ] {
                                    if widgets::chip(ui, th, edit.panel == tab, label).clicked() {
                                        edit.panel = tab;
                                    }
                                }
                                widgets::button(
                                    ui,
                                    th,
                                    &mut self.text_icons,
                                    Button::Secondary,
                                    None,
                                    "Fertig",
                                    true,
                                )
                                .clicked()
                            })
                            .inner;
                        egui::ScrollArea::vertical()
                            .max_height((height - 66.0).max(70.0))
                            .show(ui, |ui| match edit.panel {
                                Panel::Signals => {
                                    signal_fields(ui, th, &mut self.text_icons, &mut edit)
                                }
                                Panel::Axes => axis_fields(ui, th, &mut edit),
                                Panel::Correlation => correlation_fields(ui, th, &mut edit),
                            });
                        if !edit.valid {
                            ui.colored_label(
                                th.err,
                                crate::i18n::t("Signal- oder Achsenwerte ungültig."),
                            );
                        }
                        close
                    })
                    .inner
            });
        let values = edit.values();
        if edit.valid != values.is_some() {
            edit.valid = values.is_some();
            ui.ctx().request_repaint();
        }
        if let Some(spec) = values {
            edit.refresh_sweep(&spec);
            if spec != geo.spec {
                if !edit.undo_started {
                    self.snapshot();
                    edit.undo_started = true;
                }
                if let Element::Diagram(d) = &mut self.elements_mut()[index] {
                    spec.write_into(&mut d.s);
                }
                self.dirty = true;
                self.invalidate_shapes();
                edit.correlation_value = spec
                    .correlation
                    .and_then(|mode| mode.product(spec.signals.as_deref()?))
                    .map(|(_, value)| value);
                edit.spec = spec;
                ui.ctx().request_repaint();
            }
        }
        let pressed_elsewhere = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !response.response.rect.expand(4.0).contains(p)
                        && !attached.expand(12.0).contains(p)
                        && inline_fields.is_none_or(|rect| !rect.contains(p))
                })
        });
        if !response.inner && !pressed_elsewhere && !ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.diagram.signal = Some(edit);
        }
    }

    fn signal_time_handle(
        &self,
        ui: &Ui,
        th: &Theme,
        geo: &Geo,
        view: view::View,
        canvas: Rect,
        edit: &mut SignalEditor,
    ) -> Option<Rect> {
        let selected = if edit.panel == Panel::Correlation {
            edit.spec
                .correlation
                .map_or(edit.signals.len().saturating_sub(1), |m| m.reference)
        } else {
            edit.active
        };
        let signal = edit.signals.get(selected).and_then(Draft::read)?;
        let lag = edit.spec.correlation.map_or(0.0, |m| m.lag);
        let time = if edit.panel == Panel::Correlation {
            signal.delay + lag
        } else {
            signal.delay
        };
        let y = 0.0f64.clamp(geo.spec.y.min, geo.spec.y.max);
        if edit.panel == Panel::Axes {
            return None;
        }
        let visible_time = time.clamp(geo.spec.x.min, geo.spec.x.max);
        let (x, y) = diagram::position_at(geo, visible_time, y)?;
        let handle = view.to_screen(x as f32, y as f32);
        if !canvas.contains(handle) {
            return None;
        }
        let radius = if cfg!(target_os = "android") {
            24.0
        } else {
            13.0
        };
        let response = ui
            .interact(
                Rect::from_center_size(handle, Vec2::splat(radius * 2.0)),
                ui.scope_id()
                    .with(("signal_time_handle", edit.id.as_str(), selected)),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(crate::i18n::t("Signal auf der Zeitachse ziehen"));
        let painter = ui.painter();
        let color = crate::ink::color(diagram::signal_color(&edit.spec, selected), "BALLPOINT");
        painter.circle(handle, 6.5, th.surface, Stroke::new(2.0, color));
        if let Some(pos) = response.interact_pointer_pos()
            && let Some(plot) = diagram::plot_of(geo)
        {
            let time_at = |screen| {
                let (x, y) = view.to_page(screen);
                let (x, _) = geo.to_local(f64::from(x), f64::from(y));
                geo.spec.x.min + (x - plot.px) / plot.pw * (geo.spec.x.max - geo.spec.x.min)
            };
            let axis_time = time_at(pos);
            if response.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                edit.drag_offset = Some(visible_time - time_at(origin));
            }
            if response.dragged()
                && let Some(offset) = edit.drag_offset
            {
                let moved = ((axis_time + offset) * 1000.0).round() / 1000.0;
                if edit.panel == Panel::Correlation {
                    edit.lag = display(moved - signal.delay);
                } else {
                    edit.signals[selected].delay = display(moved);
                }
            }
        }
        if response.drag_stopped() {
            edit.drag_offset = None;
        }
        let field_id = ui.scope_id().with((
            "signal_time_value",
            &edit.id,
            selected,
            edit.panel == Panel::Correlation,
        ));
        let fields = Area::new(field_id)
            .order(Order::Foreground)
            .fixed_pos(handle + vec2(13.0, -widgets::row_height()))
            .constrain_to(canvas)
            .show(ui.ctx(), |ui| {
                widgets::row(ui, |ui| {
                    if edit.panel == Panel::Correlation {
                        ui.colored_label(th.muted, "τ");
                        widgets::text_field(ui, th, &mut edit.lag, "", 66.0);
                    } else {
                        let signal = &mut edit.signals[selected];
                        ui.colored_label(th.muted, "t₀");
                        ui.push_id("t0", |ui| {
                            widgets::text_field(ui, th, &mut signal.delay, "", 60.0);
                        });
                        ui.colored_label(th.muted, "A");
                        ui.push_id("a", |ui| {
                            widgets::text_field(ui, th, &mut signal.amplitude, "", 58.0);
                        });
                    }
                });
            });
        Some(fields.response.rect)
    }
}

fn signal_fields(ui: &mut Ui, th: &Theme, icons: &mut Icons, edit: &mut SignalEditor) {
    ui.horizontal_wrapped(|ui| {
        for (index, draft) in edit.signals.iter().enumerate() {
            let label = PRESETS
                .iter()
                .find(|(kind, _)| *kind == draft.kind)
                .map_or("Sinus", |(_, label)| *label);
            ui.colored_label(
                crate::ink::color(diagram::signal_color(&edit.spec, index), "BALLPOINT"),
                "●",
            );
            if widgets::chip(
                ui,
                th,
                edit.active == index,
                &format!("{} {}", index + 1, crate::i18n::t(label)),
            )
            .clicked()
            {
                edit.active = index;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if widgets::button(
            ui,
            th,
            icons,
            Button::Secondary,
            None,
            "Signal hinzufügen",
            edit.signals.len() < MAX_SIGNALS,
        )
        .clicked()
        {
            edit.add = !edit.add;
        }
        if !edit.signals.is_empty() {
            if widgets::button(
                ui,
                th,
                icons,
                Button::Secondary,
                None,
                "Duplizieren",
                edit.signals.len() < MAX_SIGNALS,
            )
            .clicked()
            {
                let index = edit.active;
                edit.spec.traces.resize(edit.signals.len(), None);
                edit.spec.traces.push(edit.spec.traces[index].clone());
                edit.signals.push(edit.signals[index].clone());
                edit.active = edit.signals.len() - 1;
            }
            if widgets::button(ui, th, icons, Button::Secondary, None, "Entfernen", true).clicked()
            {
                if edit.active < edit.spec.traces.len() {
                    edit.spec.traces.remove(edit.active);
                }
                edit.signals.remove(edit.active);
                edit.active = edit.active.min(edit.signals.len().saturating_sub(1));
                edit.add |= edit.signals.is_empty();
            }
        }
    });
    if edit.add && edit.signals.len() < MAX_SIGNALS {
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in PRESETS {
                if widgets::chip(ui, th, false, label).clicked() {
                    edit.active = edit.signals.len();
                    edit.signals.push(
                        Signal {
                            kind,
                            ..Signal::default()
                        }
                        .into(),
                    );
                    edit.add = false;
                }
            }
        });
    }
    if edit.signals.len() > 1 {
        widgets::switch_row(ui, th, &mut edit.spec.signal_sum, "Summe einblenden");
    }
    let Some(draft) = edit.signals.get_mut(edit.active) else {
        return;
    };
    ui.push_id(edit.active, |ui| {
        if matches!(draft.kind, Kind::Sine | Kind::Square) {
            ui.horizontal_wrapped(|ui| {
                for (frequency, label) in [(false, "Periode"), (true, "Frequenz")] {
                    if widgets::chip(ui, th, draft.frequency == frequency, label).clicked()
                        && draft.frequency != frequency
                    {
                        if let Some(number) =
                            crate::editor::geometry_ui::parse_number(&draft.period)
                                .filter(|v| *v > 0.0)
                        {
                            draft.period = display(number.recip());
                        }
                        draft.frequency = frequency;
                    }
                }
                if draft.kind == Kind::Sine && widgets::chip(ui, th, false, "Kosinus").clicked() {
                    draft.phase = "90".into();
                }
            });
        }
        let columns = if ui.available_width() >= 345.0 { 3 } else { 2 };
        egui::Grid::new("signal_parameters")
            .num_columns(columns)
            .show(ui, |ui| {
                for (index, (label, value)) in draft.fields().into_iter().enumerate() {
                    number_field(ui, th, label, value);
                    if (index + 1).is_multiple_of(columns) {
                        ui.end_row();
                    }
                }
            });
        if widgets::button(
            ui,
            th,
            icons,
            Button::Secondary,
            None,
            "Zeit spiegeln",
            draft.read().is_some(),
        )
        .clicked()
            && let Some(sig) = draft.read()
        {
            let mirrored = sig.reflected();
            draft.delay = display(mirrored.delay);
            draft.scale = display(mirrored.scale);
        }
    });
}

fn number_field(ui: &mut Ui, th: &Theme, label: &str, value: &mut String) {
    ui.push_id(label, |ui| {
        ui.vertical(|ui| {
            ui.set_width(105.0);
            ui.label(crate::i18n::tx(label));
            widgets::text_field(ui, th, value, "", 90.0);
        });
    });
}

fn axis_fields(ui: &mut Ui, th: &Theme, edit: &mut SignalEditor) {
    for (axis, fields) in ["x-Achse", "y-Achse"]
        .into_iter()
        .zip(edit.axes.chunks_mut(3))
    {
        ui.push_id(axis, |ui| {
            widgets::group_label(ui, th, axis);
            let columns = if ui.available_width() >= 345.0 { 3 } else { 2 };
            egui::Grid::new("axis_parameters")
                .num_columns(columns)
                .show(ui, |ui| {
                    for (index, (label, field)) in ["Minimum", "Maximum", "Schrittweite"]
                        .into_iter()
                        .zip(fields)
                        .enumerate()
                    {
                        number_field(ui, th, label, field);
                        if (index + 1).is_multiple_of(columns) {
                            ui.end_row();
                        }
                    }
                });
        });
    }
    ui.horizontal_wrapped(|ui| {
        for (look, label) in [(0, "Glatt"), (1, "Handgezeichnet"), (2, "Skizze")] {
            if widgets::chip(ui, th, edit.spec.signal_look == look, label).clicked() {
                edit.spec.signal_look = look;
            }
        }
    });
}

fn correlation_fields(ui: &mut Ui, th: &Theme, edit: &mut SignalEditor) {
    if edit.signals.len() < 2 {
        ui.label(crate::i18n::t(
            "Für die Kreuzkorrelation zwei Signale hinzufügen.",
        ));
        return;
    }
    ui.label(crate::i18n::t("Verschobenes Signal y(t − τ)"));
    ui.horizontal_wrapped(|ui| {
        let default = edit.signals.len() - 1;
        let mut mode = edit.spec.correlation.unwrap_or(Correlation {
            reference: default,
            lag: 0.0,
        });
        for index in 0..edit.signals.len() {
            if widgets::chip(ui, th, index == mode.reference, &(index + 1).to_string()).clicked() {
                mode.reference = index;
                edit.spec.correlation = Some(mode);
            }
        }
        number_field(ui, th, "Verschiebung τ", &mut edit.lag);
    });
    if let Some(value) = edit.correlation_value {
        correlation_plot(ui, th, edit);
        let sampled = edit.signals.iter().any(|draft| draft.kind == Kind::Sine);
        ui.colored_label(
            crate::ink::color(diagram::CORRELATION_COLOR as i32 as i64, "BALLPOINT"),
            format!(
                "∫ x(t) · y(t − τ) dt {} {}",
                if sampled { "≈" } else { "=" },
                diagram::format(value, 0.001)
            ),
        );
    } else {
        ui.label(crate::i18n::t(
            "Kreuzkorrelation für Rechteck- und Dreieckimpulse sowie begrenzte Wellen.",
        ));
    }
}
fn correlation_plot(ui: &mut Ui, th: &Theme, edit: &mut SignalEditor) {
    let samples = &edit.correlation_sweep;
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return;
    };
    let (min, max) = (first[0], last[0]);
    let (lo, hi) = samples
        .iter()
        .fold((0.0f64, 0.0f64), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    let y_range = (hi - lo).max(1e-9);
    let (rect, change) =
        ui.allocate_exact_size(vec2(ui.available_width(), 90.0), Sense::click_and_drag());
    let plot = rect.shrink(9.0);
    let screen = |t, y| {
        pos2(
            plot.left() + ((t - min) / (max - min)) as f32 * plot.width(),
            plot.bottom() - ((y - lo) / y_range) as f32 * plot.height(),
        )
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), th.surface2);
    painter.line_segment(
        [screen(min, 0.0), screen(max, 0.0)],
        Stroke::new(1.0, th.line),
    );
    let points: Vec<_> = samples.iter().map(|p| screen(p[0], p[1])).collect();
    let color = crate::ink::color(diagram::CORRELATION_COLOR as i32 as i64, "BALLPOINT");
    painter.add(egui::Shape::line(points, Stroke::new(1.65, color)));
    if let Some(lag) =
        crate::editor::geometry_ui::parse_number(&edit.lag).filter(|v| (*v >= min) && (*v <= max))
    {
        let x = screen(lag, 0.0).x;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.5, th.acc),
        );
    }
    if (change.clicked() || change.dragged())
        && let Some(p) = change.interact_pointer_pos()
    {
        let lag =
            min + f64::from(((p.x - plot.left()) / plot.width()).clamp(0.0, 1.0)) * (max - min);
        edit.lag = display((lag * 1000.0).round() / 1000.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_util::editor_pages;

    #[test]
    fn capture_replaces_only_the_wave_and_roundtrips_with_undo() {
        let mut editor = editor_pages(1, Tool::Hand);
        let wave = kritzel_core::wave::Wave {
            start: 65.0,
            end: 200.0,
            middle: 110.0,
            slope: 0.02,
            amplitude: 15.0,
            period: 45.0,
            phase: 0.7,
        };
        let shape = serde_json::from_value(serde_json::json!({
            "t": "f", "id": "wave", "k": "CURVE", "pen": "BALLPOINT", "p": wave.points(), "w": 1.5, "c": -16777216,
        }))
        .unwrap();
        editor.append_element(shape);
        editor.wave_into_signal_diagram("wave", wave);
        assert_eq!(editor.elements().len(), 1);
        let Element::Diagram(d) = &editor.elements()[0] else {
            panic!("missing signal diagram");
        };
        let mut signals = Spec::from_map(&d.s).signals.unwrap();
        assert_eq!(signals[0].duration, Some(3.0));
        let geo = Geo::from_element(d);
        let (x, y) = diagram::position_at(&geo, 0.0, 0.0).unwrap();
        assert!((x - wave.start).abs() < 1e-9 && (y - wave.middle).abs() < 1e-9);
        assert!(
            diagram::build(&Geo::from_element(d), &Glyphs::default())
                .iter()
                .any(|s| s.c == diagram::signal_color(&geo.spec, 0))
        );
        let impulse = Signal {
            kind: Kind::Dirac,
            delay: 1.5,
            ..Signal::default()
        };
        signals.push(impulse);
        let mut spec = Spec::from_map(&d.s);
        spec.signals = Some(signals.clone());
        spec.signal_sum = true;
        editor.snapshot();
        let Element::Diagram(d) = &mut editor.elements_mut()[0] else {
            panic!("missing chart");
        };
        spec.write_into(&mut d.s);
        let file = KritzelFile::read(&editor.file.write().unwrap()).unwrap();
        let Element::Diagram(d) = &file.pages[&file.meta.pages[0].id].elements[0] else {
            panic!("missing saved diagram");
        };
        let spec = Spec::from_map(&d.s);
        assert_eq!(spec.signals.unwrap(), signals);
        assert!(spec.signal_sum);
        editor.do_undo();
        editor.do_undo();
        assert_eq!(editor.elements()[0].id(), Some("wave"));
    }

    #[test]
    #[ignore = "Windowless GPU capture"]
    fn inline_signal_snapshots() {
        use crate::qa_render;
        let capture = |editor: &mut Editor, name: &str| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            editor.one_note_layout = true;
            editor.show_icon_labels = true;
            let mut output = None;
            let mut icons = Icons::default();
            for i in 0..7 {
                if let Some(previous) = output.as_mut() {
                    qa_render::upload(previous);
                }
                output = Some(ctx.run_ui(qa_render::input(1120.0, 1080.0, i), |ui| {
                    editor.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: Vec::new(),
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1120.0, 1080.0, name);
        };
        crate::i18n::set(crate::i18n::Lang::DE);
        let mut editor = editor_pages(1, Tool::Hand);
        let wave = kritzel_core::wave::Wave {
            start: 140.0,
            end: 435.0,
            middle: 205.0,
            slope: -0.03,
            amplitude: 42.0,
            period: 126.0,
            phase: 2.4,
        };
        let raw: Vec<_> = wave
            .points()
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .flat_map(|(i, &[x, y])| [x, y + (i as f64 * 0.17).sin() * 3.3, 0.52])
            .collect();
        let ink = serde_json::from_value(serde_json::json!({
            "t": "s", "id": "wave", "pen": "BALLPOINT", "p": raw, "w": 2.6, "c": -14864038
        }))
        .unwrap();
        editor.append_element(ink);
        editor.sel = vec!["wave".into()];
        capture(&mut editor, "signal-inline-01-ink");
        editor.wave_into_signal_diagram("wave", wave);
        capture(&mut editor, "signal-inline-02-on-page");
        editor.diagram.signal.as_mut().unwrap().panel = Panel::Axes;
        capture(&mut editor, "signal-inline-03-axes");

        let mut editor = editor_pages(1, Tool::Hand);
        let rect = Signal {
            kind: Kind::Pulse,
            ..Signal::default()
        };
        let mut spec = Spec::signal_plot(vec![
            rect,
            Signal {
                delay: 1.,
                amplitude: 0.5,
                ..rect
            },
            rect,
        ]);
        spec.signal_look = 1;
        spec.correlation = Some(Correlation {
            reference: 2,
            lag: 0.5,
        });
        editor.create_diagram(&spec);
        editor.open_created_signal_editor(spec, false);
        editor.diagram.signal.as_mut().unwrap().panel = Panel::Correlation;
        capture(&mut editor, "signal-inline-04-correlation");
        assert!(
            editor
                .diagram
                .signal
                .as_ref()
                .unwrap()
                .correlation_sweep
                .len()
                > 4
        );
    }

    /// Generate a synthetic example with no source files or external references.
    #[test]
    #[ignore]
    fn signal_example_notebook() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/signal-diagramme");
        std::fs::create_dir_all(&dir).unwrap();
        let meta: kritzel_core::DocMeta = serde_json::from_value(serde_json::json!({
            "id": "example-signals",
            "title": "Beispiel Signaldiagramme",
            "folder": "",
            "pages": [{"id": "signals", "w": 595, "h": 842},
                {"id": "correlation", "w": 595, "h": 842}]
        }))
        .unwrap();
        let mut file = KritzelFile::new(meta);
        let page = file.pages.get_mut("signals").unwrap();
        let pulse = Signal {
            kind: Kind::Pulse,
            delay: -1.0,
            width: 2.0,
            ..Signal::default()
        };
        let reflected = Signal {
            delay: 2.0,
            amplitude: 0.5,
            ..pulse.reflected()
        };
        let dirac = Signal {
            kind: Kind::Dirac,
            amplitude: -1.0,
            delay: 2.5,
            ..Signal::default()
        };
        let decay = Signal {
            kind: Kind::Exponential,
            delay: -0.5,
            ..Signal::default()
        };
        let wave = Signal {
            kind: Kind::Sine,
            delay: -1.0,
            duration: Some(4.0),
            ..Signal::default()
        };
        for (id, y, signals, caption) in [
            (
                "pulses",
                60.0,
                vec![pulse, reflected, dirac],
                "Rechteckimpulse, Dirac-Impuls und Summenkurve",
            ),
            (
                "functions",
                430.0,
                vec![wave, decay],
                "Begrenzte Welle und exponentieller Abfall",
            ),
        ] {
            page.elements.push(
                serde_json::from_value(serde_json::json!({
                    "t":"x", "id":format!("label-{id}"), "text":caption,
                    "x":70.0, "y":y - 26.0, "size":15.0, "c":-11184811
                }))
                .unwrap(),
            );
            let mut spec = Spec::signal_plot(signals);
            spec.signal_sum = id == "pulses";
            spec.signal_look = 1;
            spec.signal_seed = 491;
            let mut settings = serde_json::Map::new();
            spec.write_into(&mut settings);
            page.elements.push(Element::Diagram(Diagram {
                id: id.into(),
                x: 70.0,
                y,
                w: 450.0,
                h: 300.0,
                rot: None,
                s: settings,
                extra: Default::default(),
            }));
        }
        let page = file.pages.get_mut("correlation").unwrap();
        page.elements.push(
            serde_json::from_value(serde_json::json!({
                "t":"x", "id":"correlation-title", "text":"Kreuzkorrelation zweier Pulsformen",
                "x":70.0, "y":34.0, "size":15.0, "c":-11184811
            }))
            .unwrap(),
        );
        let reference = Signal {
            kind: Kind::Triangle,
            width: 2.0,
            ..Signal::default()
        };
        let mut spec = Spec::signal_plot(vec![pulse, reflected, reference]);
        spec.signal_look = 1;
        spec.signal_seed = 315;
        spec.correlation = Some(Correlation {
            reference: 2,
            lag: -0.75,
        });
        let mut settings = serde_json::Map::new();
        spec.write_into(&mut settings);
        page.elements.push(Element::Diagram(Diagram {
            id: "overlap".into(),
            x: 70.0,
            y: 65.0,
            w: 450.0,
            h: 320.0,
            rot: None,
            s: settings,
            extra: Default::default(),
        }));
        let bytes = file.write().unwrap();
        assert_eq!(
            KritzelFile::read(&bytes).unwrap().pages["signals"]
                .elements
                .len(),
            4
        );
        std::fs::write(dir.join("Beispiel Signaldiagramme.kritzel"), bytes).unwrap();
    }
}
