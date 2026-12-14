//! Geometry objects edited as numbers (GitHub #2, user wish 2026-12-13): the value and mark of an angle, and the
//! length, amplitude, period and phase of a wave. A tap on an angle's value (pen, mouse or finger) or the "Winkel" /
//! "Welle" button of the selection bar opens a small panel right at the object (edited in place, no dimmed dialog);
//! both views share it, the computation is in the core
//! (`kritzel_core::angle_shape`, `kritzel_core::wave`).
use super::*;
use kritzel_core::angle_shape::{self, Angle, Mark};
use kritzel_core::wave::{MM_PER_POINT, Wave};

/// Room around an angle's value for a tap, in screen points: the pen is precise, mouse and finger get more.
const TAP_SLOP_PEN: f64 = 3.0;
const TAP_SLOP_FINGER: f64 = 10.0;

/// The open dialog of a geometry object.
pub(super) enum GeometryDialog {
    Angle(AngleDialog),
    Wave(WaveDialog),
}

pub(super) struct AngleDialog {
    id: String,
    value: String,
    mark: Mark,
    label: bool,
    focused: bool,
}

pub(super) struct WaveDialog {
    id: String,
    /// The wave as last stored (recognizing it again every frame would cost a few hundred fits).
    wave: Wave,
    amplitude: String,
    period: String,
    phase: String,
    periods: String,
    focused: bool,
}

impl WaveDialog {
    fn new(id: String, wave: &Wave) -> Self {
        let mut dialog = Self {
            id,
            wave: *wave,
            amplitude: String::new(),
            period: String::new(),
            phase: String::new(),
            periods: String::new(),
            focused: false,
        };
        dialog.fill(wave);
        dialog
    }

    /// Shows the numbers of `wave` (lengths in millimetres, the phase as in mathematics).
    fn fill(&mut self, wave: &Wave) {
        self.wave = *wave;
        self.amplitude = number(wave.amplitude * MM_PER_POINT, 2);
        self.period = number(wave.period * MM_PER_POINT, 2);
        // A sine fitted at 359.97° is a sine at 0°: round first, then wrap.
        self.phase = number(
            ((wave.math_phase_degrees() * 10.0).round() / 10.0).rem_euclid(360.0),
            1,
        );
        self.periods = number(wave.periods(), 2);
    }

    /// The typed numbers as page points and degrees, if all are numbers.
    fn values(&self) -> Option<(f64, f64, f64, f64)> {
        Some((
            parse_number(&self.amplitude)? / MM_PER_POINT,
            parse_number(&self.period)? / MM_PER_POINT,
            parse_number(self.phase.trim().trim_end_matches('°'))?,
            parse_number(&self.periods)?,
        ))
    }
}

/// A small panel floating at `anchor` (screen) in the look of the app's menus, kept on screen. Returns what `add`
/// returned and whether the pointer was pressed outside the panel in this frame.
fn floating_panel<R>(
    ctx: &egui::Context,
    th: &Theme,
    id: egui::Id,
    anchor: Pos2,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .constrain(true)
        .show(ctx, |ui| {
            super::pointer::menu_frame(ui, th)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(width);
                    add(ui)
                })
                .inner
        });
    let rect = area.response.rect;
    let outside = ctx.input(|i| {
        i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
    });
    (area.inner, outside)
}

/// A number with at most `decimals` decimals, trailing zeros dropped, with the language's decimal sign.
fn number(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    };
    kritzel_core::locale::decimal(if text == "-0" { "0" } else { &text })
}

/// Reads a typed number with a decimal point or comma.
pub(super) fn parse_number(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// Identity of a curve's points for the wave cache: recognizing a wave is a few hundred small fits, so it is done
/// once per selected curve and kept until the curve changes.
fn curve_key(p: &[f64]) -> (usize, [u64; 4]) {
    let at = |i: usize| p.get(i).copied().unwrap_or(0.0).to_bits();
    let n = p.len();
    (
        n,
        [
            at(0),
            at(1),
            at(n.saturating_sub(2)),
            at(n.saturating_sub(1)),
        ],
    )
}

/// Cached answer to "is this selected curve a wave?".
pub(super) type WaveCache = Option<(String, (usize, [u64; 4]), Option<Wave>)>;

impl Editor {
    fn shape_by_id(&self, id: &str) -> Option<&kritzel_core::model::Shape> {
        self.elements().iter().find_map(|e| match e {
            Element::Shape(s) if s.id == id && !e.locked() => Some(s),
            _ => None,
        })
    }

    /// Changes one shape as one undo step; `edit` returns false when nothing changed.
    fn edit_shape(
        &mut self,
        id: &str,
        edit: impl FnOnce(&mut kritzel_core::model::Shape) -> bool,
    ) -> bool {
        let Some(mut shape) = self.shape_by_id(id).cloned() else {
            return false;
        };
        let before = shape.clone();
        if !edit(&mut shape) || shape == before {
            return false;
        }
        self.snapshot();
        if let Some(Element::Shape(target)) =
            self.elements_mut().iter_mut().find(|e| e.id() == Some(id))
        {
            *target = shape;
        }
        self.selection_scene = None;
        self.invalidate_shapes();
        self.dirty = true;
        true
    }

    /// Pen or mouse pressed on the value of an angle: the press belongs to it (a tap opens the dialog). Fingers go
    /// through the tap of panning instead (`open_angle_at`), so a swipe that starts on the value still pans.
    pub(super) fn begin_angle_tap(&mut self, s: &crate::pen::Sample, x: f32, y: f32) -> bool {
        if self.read_only || s.src == Source::Touch || self.text_edit.is_some() {
            return false;
        }
        let slop = TAP_SLOP_PEN / self.zoom.max(0.05) as f64;
        let Some(id) = angle_shape::label_hit(self.elements(), x as f64, y as f64, slop)
            .map(|shape| shape.id.clone())
        else {
            return false;
        };
        self.angle_tap = Some((TextTap::new(s.pos), id));
        true
    }

    /// While a press on an angle's value is held: it draws nothing.
    pub(super) fn move_angle_tap(&mut self, pos: Pos2) -> bool {
        let Some((tap, _)) = &mut self.angle_tap else {
            return false;
        };
        tap.moved(pos);
        true
    }

    /// Lifted after a press on an angle's value: a tap opens its dialog, anything longer does nothing.
    pub(super) fn finish_angle_tap(&mut self, pos: Pos2) -> bool {
        let Some((tap, id)) = self.angle_tap.take() else {
            return false;
        };
        self.tip_gestures.cancel();
        if tap.released(pos) {
            self.open_angle_dialog(&id);
        }
        true
    }

    /// A finger (or hand tool) tap at (x, y): opens the dialog of the angle whose value is there.
    pub(super) fn open_angle_at(&mut self, x: f64, y: f64) -> bool {
        if self.read_only {
            return false;
        }
        let slop = TAP_SLOP_FINGER / self.zoom.max(0.05) as f64;
        let Some(id) = angle_shape::label_hit(self.elements(), x, y, slop).map(|s| s.id.clone())
        else {
            return false;
        };
        self.open_angle_dialog(&id);
        true
    }

    pub(super) fn open_angle_dialog(&mut self, id: &str) {
        let Some(shape) = self.shape_by_id(id) else {
            return;
        };
        let Some(angle) = Angle::of(shape) else {
            return;
        };
        self.geometry_dialog = Some(GeometryDialog::Angle(AngleDialog {
            id: id.to_owned(),
            value: number(angle.degrees(), 1),
            mark: Mark::of(shape),
            label: angle_shape::shows_label(shape),
            focused: false,
        }));
    }

    /// The selected curve as a wave, when exactly one curve is selected and it is one (cached per curve).
    pub(super) fn selected_wave(&mut self) -> Option<(String, Wave)> {
        let [id] = &self.sel[..] else {
            return None;
        };
        let shape = self
            .shape_by_id(id)
            .filter(|s| s.k == "CURVE" && s.p.len() >= 32)?;
        let key = curve_key(&shape.p);
        if let Some((cached, cached_key, wave)) = &self.wave_cache
            && cached == id
            && *cached_key == key
        {
            return wave.map(|w| (id.clone(), w));
        }
        let wave = Wave::from_curve(&shape.p);
        let id = id.clone();
        self.wave_cache = Some((id.clone(), key, wave));
        wave.map(|w| (id, w))
    }

    /// Raw handwritten waves can go straight to a plot. Fitting is cached for the selection.
    fn selected_ink_wave(&mut self, id: &str) -> Option<Wave> {
        let stroke = self.elements().iter().find_map(|e| match e {
            Element::Stroke(s) if s.id == id && s.pen != "HIGHLIGHTER" && !e.locked() => Some(s),
            _ => None,
        })?;
        let key = curve_key(&stroke.p);
        if let Some((cached, cached_key, wave)) = &self.wave_cache
            && cached == id
            && *cached_key == key
        {
            return *wave;
        }
        let wave = kritzel_core::signal::Signal::wave_from_ink(stroke.p.as_chunks::<3>().0);
        self.wave_cache = Some((id.to_owned(), key, wave));
        wave
    }

    fn open_wave_dialog(&mut self) {
        if let Some((id, wave)) = self.selected_wave() {
            self.geometry_dialog = Some(GeometryDialog::Wave(WaveDialog::new(id, &wave)));
        }
    }

    /// "Handgezeichnet" in the selection bar when shapes are selected: switches the hand-drawn look (like Excalidraw)
    /// on or off for all of them, as one undo step. Lit when all of them are hand-drawn.
    pub(super) fn sketch_button(&mut self, ui: &mut Ui, lk: sel_bar::Look) {
        let (mut any, mut all) = (false, true);
        for element in self.elements() {
            if let Element::Shape(shape) = element
                && !element.locked()
                && kritzel_core::sketch::can_sketch(shape)
                && self.sel.contains(&shape.id)
            {
                any = true;
                all &= kritzel_core::sketch::Sketch::of(shape).is_some();
            }
        }
        if !any {
            return;
        }
        sel_bar::separator(ui, lk);
        let resp = sel_bar::text_button(
            ui,
            0.0,
            egui::RichText::new(crate::i18n::t("Handgezeichnet")),
            all,
            lk,
            "Formen wie von Hand gezeichnet oder glatt",
        );
        if resp.clicked() {
            self.set_selection_sketch(!all);
        }
    }

    /// Fill pattern of the first selected hand-drawn shape, `None` when no selected shape is hand-drawn (then the
    /// fill menu shows no pattern choice).
    pub(super) fn sel_fill_pattern(&self) -> Option<kritzel_core::sketch::FillStyle> {
        self.elements().iter().find_map(|e| match e {
            Element::Shape(s) if self.sel.contains(&s.id) && !e.locked() => {
                kritzel_core::sketch::Sketch::of(s).map(|k| k.fill)
            }
            _ => None,
        })
    }

    /// Gives every selected hand-drawn shape this fill pattern, one undo step.
    pub(super) fn set_selection_fill_pattern(&mut self, style: kritzel_core::sketch::FillStyle) {
        let mut after = self.elements().to_vec();
        for element in &mut after {
            if element.locked() {
                continue;
            }
            if let Element::Shape(shape) = element
                && self.sel.contains(&shape.id)
            {
                kritzel_core::sketch::set_fill_style(shape, style);
            }
        }
        if after == self.elements() {
            return;
        }
        self.snapshot();
        *self.elements_mut() = after;
        self.selection_scene = None;
        self.invalidate_shapes();
        self.dirty = true;
    }

    /// Hand-drawn look on (shapes without one get a new seed and the look of the setting, else "Handgezeichnet") or
    /// off for the selected shapes, one undo step.
    pub(super) fn set_selection_sketch(&mut self, on: bool) {
        let roughness = self
            .sketch_roughness()
            .unwrap_or(kritzel_core::sketch::HAND);
        let mut counter = self.next_id;
        let mut after = self.elements().to_vec();
        for element in &mut after {
            if element.locked() {
                continue;
            }
            let Element::Shape(shape) = element else {
                continue;
            };
            if !self.sel.contains(&shape.id) || !kritzel_core::sketch::can_sketch(shape) {
                continue;
            }
            if !on {
                kritzel_core::sketch::clear(shape);
            } else if kritzel_core::sketch::Sketch::of(shape).is_none() {
                counter += 1;
                let seed = kritzel_core::sketch::seed(now_ms(), counter);
                kritzel_core::sketch::Sketch::new(seed, roughness).store(shape);
            }
        }
        if after == self.elements() {
            return;
        }
        self.next_id = self.next_id.max(counter);
        self.snapshot();
        *self.elements_mut() = after;
        self.selection_scene = None;
        self.invalidate_shapes();
        self.dirty = true;
    }

    /// "Winkel …" for a selected angle and "Welle …" for a selected wave in the selection bar (both views).
    pub(super) fn geometry_buttons(&mut self, ui: &mut Ui, lk: sel_bar::Look) {
        let [id] = &self.sel[..] else {
            return;
        };
        let id = id.clone();
        let angle = self
            .shape_by_id(&id)
            .is_some_and(|s| s.k == angle_shape::KIND);
        let wave = if angle {
            None
        } else {
            self.selected_wave()
                .map(|(_, wave)| wave)
                .or_else(|| self.selected_ink_wave(&id))
        };
        let (label, tip) = if angle {
            ("Winkel …", "Gradzahl, Markierung und Anzeige des Winkels")
        } else if wave.is_some() {
            (
                "In ein Koordinatensystem",
                "Handgezeichnete Welle als Signal übernehmen",
            )
        } else {
            return;
        };
        sel_bar::separator(ui, lk);
        let resp = sel_bar::text_button(
            ui,
            0.0,
            egui::RichText::new(crate::i18n::t(label)),
            self.geometry_dialog.is_some(),
            lk,
            tip,
        );
        if resp.clicked() {
            if angle {
                self.open_angle_dialog(&id);
            } else if let Some(wave) = wave {
                self.wave_into_signal_diagram(&id, wave);
            }
        }
        if wave.is_some()
            && self.shape_by_id(&id).is_some()
            && sel_bar::text_button(
                ui,
                0.0,
                egui::RichText::new(crate::i18n::t("Welle …")),
                self.geometry_dialog.is_some(),
                lk,
                "Welle verlängern, Amplitude, Periode und Phase eingeben",
            )
            .clicked()
        {
            self.open_wave_dialog();
        }
    }

    /// Screen position of page point (x, y); a fixed corner while the canvas is not laid out (tests).
    fn screen_of(&self, x: f64, y: f64) -> Pos2 {
        self.canvas_rect.map_or(pos2(40.0, 40.0), |rect| {
            self.view(rect).to_screen(x as f32, y as f32)
        })
    }

    /// Where an angle's panel opens: just below its value (or its vertex when the value is hidden).
    fn angle_anchor(&self, id: &str) -> Pos2 {
        let place = self.shape_by_id(id).and_then(|shape| {
            angle_shape::label_box(shape)
                .or_else(|| Angle::of(shape).map(|angle| (angle.vertex, [0.0, 0.0])))
        });
        match place {
            Some((center, half)) => {
                self.screen_of(center[0] - half[0], center[1] + half[1]) + vec2(0.0, 10.0)
            }
            None => self.screen_of(0.0, 0.0),
        }
    }

    /// Where a wave's panel opens: below the wave's left end.
    fn wave_anchor(&self, id: &str) -> Pos2 {
        let bounds = self
            .elements()
            .iter()
            .find(|e| e.id() == Some(id))
            .and_then(kritzel_core::selection::bounds);
        match bounds {
            Some(b) => self.screen_of(b.l, b.b) + vec2(0.0, 14.0),
            None => self.screen_of(0.0, 0.0),
        }
    }

    /// The open angle or wave panel: it floats at the object like a menu, the page stays visible (no dimmed dialog,
    /// the user's wish to edit in place). Enter or a press beside it takes the values, Esc leaves them.
    pub(super) fn geometry_dialog_ui(&mut self, ui: &mut Ui, th: &Theme) {
        match self.geometry_dialog.take() {
            Some(GeometryDialog::Angle(dialog)) => self.angle_dialog_ui(ui, th, dialog),
            Some(GeometryDialog::Wave(dialog)) => self.wave_dialog_ui(ui, th, dialog),
            None => {}
        }
    }

    fn angle_dialog_ui(&mut self, ui: &mut Ui, th: &Theme, mut dialog: AngleDialog) {
        if self.shape_by_id(&dialog.id).is_none() {
            return;
        }
        let mut done = false;
        let mut apply = None;
        let anchor = self.angle_anchor(&dialog.id);
        let (_, outside) = floating_panel(
            ui.ctx(),
            th,
            egui::Id::unique("angle_dialog"),
            anchor,
            330.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    "Winkel",
                    Some("Der erste Schenkel bleibt, der zweite dreht sich um den Scheitel."),
                );
                crate::widgets::row(ui, |ui| {
                    let field = crate::widgets::text_field(ui, th, &mut dialog.value, "", 110.0);
                    if !dialog.focused {
                        field.request_focus();
                        dialog.focused = true;
                    }
                    ui.label(
                        egui::RichText::new("°")
                            .font(font(13.5, W::Medium))
                            .color(th.ink),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for preset in [30, 45, 60, 90, 120, 135, 180, 270] {
                        let text = format!("{preset}°");
                        let on = angle_shape::parse_degrees(&dialog.value) == Some(preset as f64);
                        if crate::widgets::chip(ui, th, on, &text).clicked() {
                            dialog.value = preset.to_string();
                        }
                    }
                });
                ui.add_space(4.0);
                crate::widgets::group_label(ui, th, "Markierung am Scheitel");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (mark, text) in [
                        (Mark::Auto, "Automatisch"),
                        (Mark::Arc, "Bogen"),
                        (Mark::None, "Ohne"),
                    ] {
                        if crate::widgets::chip(ui, th, dialog.mark == mark, text).clicked() {
                            dialog.mark = mark;
                        }
                    }
                });
                crate::widgets::switch_row(ui, th, &mut dialog.label, "Gradzahl anzeigen");
                let value = angle_shape::parse_degrees(&dialog.value);
                if value.is_none() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(
                            "Gib einen Winkel zwischen 0° und 360° ein.",
                        ))
                        .font(font(12.5, W::Regular))
                        .color(th.err),
                    );
                }
                ui.add_space(6.0);
                let answer = crate::material::card_buttons(ui, th, Some("Abbrechen"), "OK", false);
                if value.is_some()
                    && (answer == Some(true) || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    apply = value;
                    done = true;
                }
                if answer == Some(false) {
                    done = true;
                }
            },
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            done = true;
            apply = None;
        } else if outside {
            // A press beside the panel ends editing like beside a text box: a valid value is taken.
            done = true;
            apply = apply.or(angle_shape::parse_degrees(&dialog.value));
        }
        if let Some(degrees) = apply {
            let (mark, label) = (dialog.mark, dialog.label);
            // One undo step for value, mark and label together; nothing when all stayed the same.
            self.edit_shape(&dialog.id, |shape| {
                angle_shape::set_degrees(shape, degrees);
                mark.store(shape);
                angle_shape::set_label(shape, label);
                true
            });
        }
        if !done {
            self.geometry_dialog = Some(GeometryDialog::Angle(dialog));
        }
    }

    fn wave_dialog_ui(&mut self, ui: &mut Ui, th: &Theme, mut dialog: WaveDialog) {
        if self.shape_by_id(&dialog.id).is_none() {
            return;
        }
        let wave = dialog.wave;
        let mut done = false;
        let mut extend = None;
        let mut into_diagram = None;
        let mut apply = None;
        let anchor = self.wave_anchor(&dialog.id);
        let (_, outside) = floating_panel(
            ui.ctx(),
            th,
            egui::Id::unique("wave_dialog"),
            anchor,
            400.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    "Welle",
                    Some(
                        "Von links gelesen; die Phase wie in der Mathematik: 0° Sinus, 90° Kosinus.",
                    ),
                );
                crate::widgets::group_label(ui, th, "Verlängern");
                for (side, text) in [(0, "Links"), (1, "Rechts")] {
                    crate::widgets::row(ui, |ui| {
                        ui.add_sized(
                            vec2(56.0, 20.0),
                            egui::Label::new(
                                egui::RichText::new(crate::i18n::t(text))
                                    .font(font(13.0, W::Medium))
                                    .color(th.ink),
                            ),
                        );
                        for (amount, chip) in
                            [(-0.25, "−¼"), (0.25, "+¼"), (0.5, "+½"), (1.0, "+1")]
                        {
                            if crate::widgets::chip(ui, th, false, chip).clicked() {
                                extend = Some((side, amount));
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                crate::widgets::group_label(ui, th, "Form");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (phase, text) in [
                        (0.0, "Sinus"),
                        (90.0, "Kosinus"),
                        (180.0, "−Sinus"),
                        (270.0, "−Kosinus"),
                    ] {
                        let on = parse_number(dialog.phase.trim_end_matches('°'))
                            .is_some_and(|p| (p.rem_euclid(360.0) - phase).abs() < 0.05);
                        if crate::widgets::chip(ui, th, on, text).clicked() {
                            dialog.phase = number(phase, 1);
                        }
                    }
                });
                ui.add_space(4.0);
                crate::widgets::group_label(ui, th, "Werte");
                let focused = dialog.focused;
                let mut first = None;
                for (text, unit, value) in [
                    ("Amplitude", "mm", &mut dialog.amplitude),
                    ("Periode", "mm", &mut dialog.period),
                    ("Phase", "°", &mut dialog.phase),
                    ("Perioden", "", &mut dialog.periods),
                ] {
                    crate::widgets::row(ui, |ui| {
                        ui.add_sized(
                            vec2(96.0, 20.0),
                            egui::Label::new(
                                egui::RichText::new(crate::i18n::t(text))
                                    .font(font(13.0, W::Medium))
                                    .color(th.ink),
                            ),
                        );
                        let field = crate::widgets::text_field(ui, th, value, "", 110.0);
                        first.get_or_insert(field);
                        ui.label(
                            egui::RichText::new(unit)
                                .font(font(13.0, W::Medium))
                                .color(th.muted),
                        );
                    });
                }
                if !focused && let Some(field) = first {
                    field.request_focus();
                    dialog.focused = true;
                }
                let values = dialog
                    .values()
                    .and_then(|(a, p, phase, n)| wave.with_values(a, p, phase, n));
                if let Some(values) = values
                    && crate::widgets::button(
                        ui,
                        th,
                        &mut self.text_icons,
                        crate::widgets::Kind::Secondary,
                        Some("mi_ShowChart"),
                        "In ein Koordinatensystem",
                        true,
                    )
                    .clicked()
                {
                    let original = WaveDialog::new(dialog.id.clone(), &wave);
                    let unchanged = dialog.amplitude == original.amplitude
                        && dialog.period == original.period
                        && dialog.phase == original.phase
                        && dialog.periods == original.periods;
                    into_diagram = Some(if unchanged { wave } else { values });
                }
                if values.is_none() {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(
                            "Amplitude, Periode und Perioden müssen grösser als null sein.",
                        ))
                        .font(font(12.5, W::Regular))
                        .color(th.err),
                    );
                }
                ui.add_space(6.0);
                let answer =
                    crate::material::card_buttons(ui, th, Some("Schliessen"), "Übernehmen", false);
                if values.is_some()
                    && (answer == Some(true) || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    apply = values;
                }
                if answer == Some(false) {
                    done = true;
                }
            },
        );
        if let Some(wave) = into_diagram {
            self.wave_into_signal_diagram(&dialog.id, wave);
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            done = true;
        } else if outside {
            // A press beside the panel takes typed numbers that differ from the wave, then closes it.
            done = true;
            let typed = dialog
                .values()
                .and_then(|(a, p, phase, n)| wave.with_values(a, p, phase, n));
            let same = WaveDialog::new(dialog.id.clone(), &wave);
            let edited = (
                &dialog.amplitude,
                &dialog.period,
                &dialog.phase,
                &dialog.periods,
            ) != (&same.amplitude, &same.period, &same.phase, &same.periods);
            if apply.is_none() && edited {
                apply = typed;
            }
        }
        // Lengthening works on the wave as seen from the left, so "Links" is always the left end.
        let changed = if let Some((side, amount)) = extend {
            let left = wave.left_to_right();
            let (at_left, at_right) = if side == 0 {
                (amount, 0.0)
            } else {
                (0.0, amount)
            };
            left.extended(at_left, at_right)
        } else {
            apply
        };
        if let Some(changed) = changed {
            if self.edit_shape(&dialog.id, |shape| {
                changed.store(shape);
                true
            }) {
                dialog.fill(&changed);
            }
            // "Übernehmen" keeps the dialog for the next change; the numbers now show what was stored.
        }
        if !done {
            self.geometry_dialog = Some(GeometryDialog::Wave(dialog));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_with;
    use super::*;
    use crate::pen::{Phase, Sample};

    fn pen(phase: Phase, x: f32, y: f32) -> Sample {
        Sample {
            time_ms: None,
            captured_at: None,
            src: Source::Stift,
            phase,
            pos: pos2(x, y),
            pressure: 0.5,
        }
    }

    /// Runs the open dialog for one frame, with Enter pressed when `enter`.
    fn dialog_frame(ed: &mut Editor, ctx: &egui::Context, enter: bool) {
        let events = if enter {
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]
        } else {
            vec![]
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| ed.geometry_dialog_ui(ui, &Theme::LIGHT),
        );
        output.textures_delta.clear();
    }

    fn angle_editor() -> Editor {
        editor_with(
            serde_json::json!([{"t":"f","id":"w","k":"ANGLE","pen":"BALLPOINT","c":-16777216,"w":2,
                "p":[300,400,200,400,200,300]}]),
            Tool::Pen("BALLPOINT"),
        )
    }

    fn degrees(ed: &Editor) -> f64 {
        let [Element::Shape(shape)] = ed.elements() else {
            panic!("one angle")
        };
        Angle::of(shape).unwrap().degrees()
    }

    #[test]
    fn a_pen_tap_on_the_value_opens_the_dialog_and_a_typed_value_turns_the_angle() {
        let mut ed = angle_editor();
        assert!((degrees(&ed) - 270.0).abs() < 1e-6);
        let [Element::Shape(shape)] = ed.elements() else {
            unreachable!()
        };
        let ([x, y], _) = angle_shape::label_box(shape).unwrap();
        // Beside the value the pen writes as usual.
        assert!(!ed.begin_angle_tap(&pen(Phase::Down, 0.0, 0.0), 250.0, 350.0));
        assert!(ed.begin_angle_tap(&pen(Phase::Down, 10.0, 10.0), x as f32, y as f32));
        assert!(ed.move_angle_tap(pos2(11.0, 10.0)));
        assert!(ed.finish_angle_tap(pos2(11.0, 10.0)));
        let Some(GeometryDialog::Angle(dialog)) = &mut ed.geometry_dialog else {
            panic!("angle dialog")
        };
        assert_eq!(dialog.value, "270");
        dialog.value = "37,5".into();
        dialog.mark = Mark::Arc;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        dialog_frame(&mut ed, &ctx, true);
        assert!(ed.geometry_dialog.is_none(), "OK closes the dialog");
        assert!((degrees(&ed) - 37.5).abs() < 0.01, "{}", degrees(&ed));
        let [Element::Shape(shape)] = ed.elements() else {
            unreachable!()
        };
        assert_eq!(Mark::of(shape), Mark::Arc);
        // One undo step brings the old angle back.
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert!((degrees(&ed) - 270.0).abs() < 1e-6);
    }

    #[test]
    fn a_finger_tap_on_the_value_opens_the_dialog_and_an_invalid_value_changes_nothing() {
        let mut ed = angle_editor();
        let [Element::Shape(shape)] = ed.elements() else {
            unreachable!()
        };
        let ([x, y], _) = angle_shape::label_box(shape).unwrap();
        assert!(!ed.open_angle_at(50.0, 50.0));
        assert!(ed.open_angle_at(x, y));
        let Some(GeometryDialog::Angle(dialog)) = &mut ed.geometry_dialog else {
            panic!("angle dialog")
        };
        dialog.value = "400".into();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        dialog_frame(&mut ed, &ctx, true);
        assert!(ed.geometry_dialog.is_some(), "stays open with the error");
        assert!(ed.undo.is_empty());
    }

    /// User wish 2026-12-13: "Handgezeichnet" in the selection bar turns the look of the selected shapes on and off,
    /// one undo step each; highlighters and math signs are left as they are.
    #[test]
    fn the_selection_switches_shapes_between_clean_and_hand_drawn() {
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":2,"p":[10,10,200,120]},
                {"t":"f","id":"e","k":"ELLIPSE","pen":"BALLPOINT","c":0,"w":2,"p":[300,300,360,300,300,340]},
                {"t":"f","id":"m","k":"RECT","pen":"HIGHLIGHTER","c":0,"w":8,"p":[10,200,100,240]},
                {"t":"f","id":"other","k":"LINE","pen":"BALLPOINT","c":0,"w":2,"p":[0,500,100,500]}
            ]),
            Tool::Lasso,
        );
        ed.sel = ["r", "e", "m"].map(str::to_owned).to_vec();
        let looks = |ed: &Editor| -> Vec<bool> {
            ed.elements()
                .iter()
                .map(|e| matches!(e, Element::Shape(s) if kritzel_core::sketch::Sketch::of(s).is_some()))
                .collect()
        };
        ed.set_selection_sketch(true);
        assert_eq!(looks(&ed), [true, true, false, false]);
        assert_eq!(ed.undo.len(), 1);
        let seeds: Vec<_> = ed
            .elements()
            .iter()
            .filter_map(|e| match e {
                Element::Shape(s) => kritzel_core::sketch::Sketch::of(s).map(|k| k.seed),
                _ => None,
            })
            .collect();
        assert_ne!(seeds[0], seeds[1], "every shape wobbles its own way");
        // On again changes nothing (no empty undo step).
        ed.set_selection_sketch(true);
        assert_eq!(ed.undo.len(), 1);
        ed.set_selection_sketch(false);
        assert_eq!(looks(&ed), [false; 4]);
        ed.do_undo();
        assert_eq!(looks(&ed), [true, true, false, false]);
    }

    /// Hand-drawn fills (like Excalidraw): hatched by default, the fill menu switches to cross-hatched or solid.
    #[test]
    fn the_fill_pattern_of_hand_drawn_shapes_can_be_chosen() {
        use kritzel_core::sketch::FillStyle;
        let mut ed = editor_with(
            serde_json::json!([
                {"t":"f","id":"r","k":"RECT","pen":"BALLPOINT","c":0,"w":2,"f":-16121,"p":[10,10,200,120],
                 "sketch":{"seed":5,"rough":1}},
                {"t":"f","id":"plain","k":"RECT","pen":"BALLPOINT","c":0,"w":2,"p":[10,200,100,240]}
            ]),
            Tool::Lasso,
        );
        ed.sel = vec!["plain".into()];
        assert_eq!(
            ed.sel_fill_pattern(),
            None,
            "no pattern choice for clean shapes"
        );
        ed.sel = vec!["r".into(), "plain".into()];
        assert_eq!(ed.sel_fill_pattern(), Some(FillStyle::Hachure));
        ed.set_selection_fill_pattern(FillStyle::Cross);
        assert_eq!(ed.sel_fill_pattern(), Some(FillStyle::Cross));
        assert_eq!(ed.undo.len(), 1);
        let Element::Shape(shape) = &ed.elements()[0] else {
            unreachable!()
        };
        assert!(kritzel_core::sketch::pattern_fill(shape).is_some());
        ed.set_selection_fill_pattern(FillStyle::Solid);
        let Element::Shape(shape) = &ed.elements()[0] else {
            unreachable!()
        };
        assert!(kritzel_core::sketch::pattern_fill(shape).is_none());
        ed.do_undo();
        let Element::Shape(shape) = &ed.elements()[0] else {
            unreachable!()
        };
        assert_eq!(
            kritzel_core::sketch::Sketch::of(shape).map(|k| k.fill),
            Some(FillStyle::Cross)
        );
    }

    #[test]
    fn a_selected_wave_offers_its_numbers_and_takes_typed_ones() {
        let Some(sine) = kritzel_core::shapes::shape_from_drag(
            "SINE",
            (100.0, 200.0),
            (400.0, 280.0),
            "s",
            "BALLPOINT",
            0,
            2.0,
        ) else {
            panic!("sine shape");
        };
        let mut ed = editor_with(
            serde_json::json!([sine, {"t":"f","id":"line","k":"LINE","pen":"BALLPOINT","c":0,"w":2,
                "p":[0,0,100,0]}]),
            Tool::Pen("BALLPOINT"),
        );
        ed.sel = vec!["line".into()];
        assert!(ed.selected_wave().is_none());
        ed.sel = vec!["s".into()];
        let (_, wave) = ed.selected_wave().expect("a sine is a wave");
        assert!((wave.periods() - 2.0).abs() < 1e-3);
        ed.open_wave_dialog();
        let Some(GeometryDialog::Wave(dialog)) = &mut ed.geometry_dialog else {
            panic!("wave dialog")
        };
        assert_eq!(dialog.periods, "2");
        assert_eq!(dialog.phase, "0");
        dialog.periods = "3".into();
        dialog.phase = "90".into();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        dialog_frame(&mut ed, &ctx, true);
        let (_, changed) = ed.selected_wave().expect("still a wave");
        assert!((changed.periods() - 3.0).abs() < 1e-2, "{changed:?}");
        assert!((changed.math_phase_degrees() - 90.0).abs() < 0.5);
        assert!((changed.period - wave.period).abs() < 0.05);
        assert_eq!(ed.undo.len(), 1);
        // "Übernehmen" keeps the dialog open with the stored numbers.
        let Some(GeometryDialog::Wave(dialog)) = &ed.geometry_dialog else {
            panic!("wave dialog stays")
        };
        assert_eq!(dialog.periods, "3");
    }

    /// Visual check: both pages of the angle example and the two dialogs.
    /// `cargo test -p kritzel-desktop --lib geometry_snapshots -- --ignored --test-threads=1`, images
    /// `target/onenote-qa/winkel-*.png` and `welle-dialog.png`.
    #[test]
    #[ignore = "Fensterlose GPU-Aufnahme; benötigt lokalen wgpu-Adapter"]
    fn geometry_snapshots() {
        use crate::qa_render;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/winkel/Beispiel Winkel.kritzel");
        let file = KritzelFile::read(&std::fs::read(&path).unwrap()).unwrap();
        let render = |ed: &mut Editor, name: &str, open: &dyn Fn(&mut Editor)| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            Theme::LIGHT.apply(&ctx);
            let mut icons = crate::icons::Icons::default();
            let mut output: Option<egui::FullOutput> = None;
            for i in 0..6 {
                if let Some(out) = output.as_mut() {
                    qa_render::upload(out);
                }
                if i == 3 {
                    open(ed);
                }
                output = Some(ctx.run_ui(qa_render::input(1408.0, 1700.0, i), |ui| {
                    ed.editor_ui(
                        ui,
                        &Theme::LIGHT,
                        &mut icons,
                        &PenFrame {
                            samples: vec![],
                            near: false,
                        },
                        false,
                    );
                }));
            }
            qa_render::save(&ctx, output.unwrap(), 1408.0, 1700.0, name);
        };
        for (page, name) in [(0, "winkel-seite-1"), (1, "winkel-seite-2")] {
            let mut ed = Editor::new(file.clone(), None);
            ed.page = page;
            render(&mut ed, name, &|_| {});
        }
        // The blueprint paper of the template example (GitHub #2).
        let templates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/papiervorlagen/Beispiel Papiervorlagen.kritzel");
        let templates = KritzelFile::read(&std::fs::read(&templates).unwrap()).unwrap();
        let mut ed = Editor::new(templates.clone(), None);
        ed.page = templates
            .meta
            .pages
            .iter()
            .position(|p| p.tpl == "BLUEPRINT")
            .unwrap();
        render(&mut ed, "blaupause", &|_| {});
        // Hand-drawn shapes (user wish 2026-12-13).
        let hand = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/handgezeichnet/Beispiel Handgezeichnet.kritzel");
        let hand = KritzelFile::read(&std::fs::read(&hand).unwrap()).unwrap();
        for (page, name) in [(0, "handgezeichnet-1"), (1, "handgezeichnet-2")] {
            let mut ed = Editor::new(hand.clone(), None);
            ed.page = page;
            render(&mut ed, name, &|_| {});
        }
        let mut ed = Editor::new(file.clone(), None);
        ed.page = 1;
        render(&mut ed, "winkel-dialog", &|ed| {
            ed.open_angle_dialog("typed-angle0")
        });
        let Some(sine) = kritzel_core::shapes::shape_from_drag(
            "SINE",
            (100.0, 300.0),
            (450.0, 380.0),
            "s",
            "BALLPOINT",
            -14540254,
            2.5,
        ) else {
            panic!("sine shape");
        };
        let mut ed = editor_with(serde_json::json!([sine]), Tool::Pen("BALLPOINT"));
        render(&mut ed, "welle-dialog", &|ed| {
            ed.sel = vec!["s".into()];
            ed.open_wave_dialog();
        });
    }
}
