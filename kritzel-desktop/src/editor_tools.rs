//! Desktop interaction state for tools and dragged shapes. Outlines come from the core. Text: `editor_text.rs`.

use super::{Editor, Tool};
use crate::{render, theme::Theme};
use eframe::egui::{self, Color32, Sense, pos2, vec2};
use kritzel_core::{model::Element, shapes::shape_from_drag};

/// Android's ShapeChoice order and menu labels (EditorToolbar.kt).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ShapeChoice {
    Line,
    Arrow,
    DoubleArrow,
    /// Right-angle arrow with a rounded corner (`curve_shapes::elbow_arrow`).
    ElbowArrow,
    /// Freehand arrow: the drawn path, smoothed (`shapes::freehand_arrow`).
    FreeArrow,
    Rect,
    Ellipse,
    Triangle,
    Diamond,
    Star,
    /// Sine wave of two periods across the dragged frame (`shapes::shape_from_drag`, stored as a curve).
    Sine,
    /// Math shape from `kritzel_core::geom::MATH_KINDS` (root, sum, integral …).
    Math(&'static str),
}

impl ShapeChoice {
    fn kind(self) -> &'static str {
        match self {
            Self::Line => "LINE",
            Self::Arrow => "ARROW",
            Self::DoubleArrow => "DOUBLE_ARROW",
            Self::ElbowArrow => "ELBOW_ARROW",
            Self::FreeArrow => "FREE_ARROW",
            Self::Rect => "RECT",
            Self::Ellipse => "ELLIPSE",
            Self::Triangle => "TRIANGLE",
            Self::Diamond => "DIAMOND",
            Self::Star => "STAR",
            Self::Sine => "SINE",
            Self::Math(kind) => kind,
        }
    }

    /// Math shapes with German names, in the core's order.
    pub(super) fn math() -> impl Iterator<Item = (Self, &'static str)> {
        kritzel_core::geom::MATH_KINDS
            .iter()
            .map(|(kind, name)| (Self::Math(kind), *name))
    }

    /// Quick note-taking symbols (check, cross, bullet, important, question, arrow bullet).
    pub(super) fn symbols() -> impl Iterator<Item = (Self, &'static str)> {
        kritzel_core::geom::SYMBOL_KINDS
            .iter()
            .map(|(kind, name)| (Self::Math(kind), *name))
    }

    /// Short name under a tile of the shapes menu (the full one is its tooltip).
    pub(super) fn tile_name(name: &str) -> &str {
        match name {
            "Freihandpfeil" => "Freihand",
            "Doppelpfeil" => "Doppel",
            "Winkelpfeil" => "Winkel",
            "Summenzeichen" => "Summe",
            "Produktzeichen" => "Produkt",
            "Ringintegral" => "Ring",
            "Doppelintegral" => "Doppel-∫",
            "Dreifachintegral" => "Dreifach-∫",
            "Doppelringintegral" => "Doppelring",
            "Runde Klammern" => "Runde",
            "Eckige Klammern" => "Eckige",
            "Geschweifte Klammern" => "Geschweift",
            "Betragsstriche" => "Betrag",
            "Aufzählung" | "Aufzählungspunkt" => "Punkt",
            "Fragezeichen" => "Frage",
            "Wichtig (!)" => "Wichtig",
            name => name,
        }
    }

    /// Line, arrow or double arrow.
    pub(super) fn is_line(self) -> bool {
        matches!(self, Self::Line | Self::Arrow | Self::DoubleArrow)
    }

    /// Shapes that are drawn out via a frame and whose dragged corner snaps, without the square lock.
    fn snaps_box(self) -> bool {
        matches!(
            self,
            Self::Ellipse | Self::Triangle | Self::Diamond | Self::Star
        )
    }

    /// All shapes that snap while being drawn out (except lines).
    fn snaps_frame(self) -> bool {
        self == Self::Rect || self.snaps_box()
    }

    /// German name of a shape (labels of [`Self::ALL`]).
    pub(super) fn name(label: &str) -> &'static str {
        match label {
            "Line" => "Linie",
            "Arrow" => "Pfeil",
            "Double_arrow" => "Doppelpfeil",
            "Elbow_arrow" => "Winkelpfeil",
            "Free_arrow" => "Freihandpfeil",
            "Rect" => "Rechteck",
            "Ellipse" => "Ellipse",
            "Triangle" => "Dreieck",
            "Diamond" => "Raute",
            "Sine" => "Sinus",
            _ => "Stern",
        }
    }

    /// Name for menus; a sine also tells its number of repetitions (choosing it again changes it).
    pub(super) fn shown(self, label: &str, periods: u32) -> String {
        let name = crate::i18n::tx(Self::name(label));
        if self == Self::Sine {
            format!("{name} · {periods}×")
        } else {
            name
        }
    }

    /// Small preview of the shape in a 32×32 box (menus and the tool row).
    pub(super) fn preview(self, ink: i64) -> Option<Element> {
        ShapeDraft {
            choice: self,
            start: (4.0, 8.0),
            end: (28.0, 28.0),
            snapped: None,
            path: vec![],
            pen: "BALLPOINT",
            color: ink,
            // Thin like the line icons of the rest of the row (user report 2026-12-12: 1.8 looked too bold).
            width: 1.3,
            periods: kritzel_core::shapes::SINE_PERIODS,
            seed: 7,
        }
        .element(String::new())
    }

    pub(super) const ALL: [(Self, &'static str); 11] = [
        (Self::Line, "Line"),
        (Self::Arrow, "Arrow"),
        (Self::DoubleArrow, "Double_arrow"),
        (Self::ElbowArrow, "Elbow_arrow"),
        (Self::FreeArrow, "Free_arrow"),
        (Self::Rect, "Rect"),
        (Self::Ellipse, "Ellipse"),
        (Self::Triangle, "Triangle"),
        (Self::Diamond, "Diamond"),
        (Self::Star, "Star"),
        (Self::Sine, "Sine"),
    ];
}

pub(super) struct ShapeDraft {
    pub(super) choice: ShapeChoice,
    pub(super) start: (f64, f64),
    pub(super) end: (f64, f64),
    /// Start and end after snapping to other lines (only lines and arrows).
    pub(super) snapped: Option<[f64; 4]>,
    /// Drawn path of a freehand arrow (page points).
    pub(super) path: Vec<[f64; 2]>,
    pen: &'static str,
    color: i64,
    width: f64,
    /// Repetitions of a sine.
    periods: u32,
    /// Seed of the hand-drawn look, fixed for the whole drag so the wobble does not flicker.
    pub(super) seed: u32,
}

impl ShapeDraft {
    pub(super) fn element(&self, id: String) -> Option<Element> {
        if self.choice == ShapeChoice::FreeArrow {
            // Without a drawn path (menu preview): a gentle S from start to end.
            let path = if self.path.len() >= 2 {
                self.path.clone()
            } else {
                let ((x1, y1), (x2, y2)) = (self.start, self.end);
                (0..=24)
                    .map(|i| {
                        let t = i as f64 / 24.0;
                        let wave =
                            (t * std::f64::consts::TAU).sin() * (y2 - y1).abs().max(4.0) * 0.3;
                        [x1 + (x2 - x1) * t, y1 + (y2 - y1) * t + wave]
                    })
                    .collect()
            };
            return kritzel_core::shapes::freehand_arrow(
                &path, &id, self.pen, self.color, self.width,
            );
        }
        // Right-angle arrow along the drawn path (several bends possible); a plain drag gives one bend.
        if self.choice == ShapeChoice::ElbowArrow && self.path.len() >= 2 {
            let mut path = self.path.clone();
            path.push([self.end.0, self.end.1]);
            return kritzel_core::shapes::elbow_arrow_path(
                &path, &id, self.pen, self.color, self.width,
            );
        }
        let (start, end) = match self.snapped {
            Some(c) => ((c[0], c[1]), (c[2], c[3])),
            None => (self.start, self.end),
        };
        let mut element = shape_from_drag(
            self.choice.kind(),
            start,
            end,
            &id,
            self.pen,
            self.color,
            self.width,
        );
        if self.choice == ShapeChoice::Sine
            && let Some(Element::Shape(shape)) = &mut element
        {
            kritzel_core::shapes::set_sine_periods(shape, self.periods);
        }
        element
    }
}

use kritzel_core::focus_cycle::{Cycle, Phase as FocusPhase, PhaseEnd};
use kritzel_core::task_protocol::{self as tp, TimerKind};

/// Pomodoro / focus timer shown as an unobtrusive pill on the canvas (GitHub #2(14)): focus, short break, focus, …
/// and a long break (`kritzel_core::focus_cycle`), optionally tied to a to-do of the user's own to-do app (Kritzel
/// Tasks Protocol, `docs/TASK_PROTOCOL.md`). Repaints at most once per second while running; zero cost when
/// inactive, paused or waiting.
#[derive(Clone, Debug)]
pub(super) struct FocusTimer {
    pub(super) cycle: Cycle,
    /// Chosen to-do: its id and title in the user's to-do app.
    pub(super) task: Option<(String, String)>,
    pub(super) last_tick: web_time::Instant,
}

impl FocusTimer {
    /// Advances by whole elapsed seconds; returns the phase that ended, if any.
    pub(super) fn tick_at(&mut self, now: web_time::Instant) -> Option<PhaseEnd> {
        if !self.cycle.running {
            self.last_tick = now;
            return None;
        }
        let elapsed = now.saturating_duration_since(self.last_tick).as_secs();
        if elapsed > 0 {
            self.last_tick += std::time::Duration::from_secs(elapsed);
        }
        self.cycle.advance(elapsed)
    }
}

fn timer_kind(phase: FocusPhase) -> TimerKind {
    if phase.is_break() {
        TimerKind::Break
    } else {
        TimerKind::Focus
    }
}

/// Draft of the focus timer settings dialog (cycle lengths and the connection to the to-do app).
#[derive(Clone, Debug, Default)]
pub(super) struct FocusSettingsDraft {
    backend: crate::tasks_host::Backend,
    server: String,
    token: String,
    focus: String,
    short_break: String,
    long_break: String,
    rounds: String,
    auto_next: bool,
    error: String,
}

impl FocusSettingsDraft {
    fn load() -> Self {
        let config = crate::tasks_host::cycle_config();
        let connection = crate::tasks_host::snapshot().connection;
        Self {
            backend: connection.backend,
            server: connection.server,
            token: connection.token,
            focus: config.focus_minutes.to_string(),
            short_break: config.short_break_minutes.to_string(),
            long_break: config.long_break_minutes.to_string(),
            rounds: config.rounds_until_long.to_string(),
            auto_next: config.auto_next,
            error: String::new(),
        }
    }

    /// Saves the cycle lengths and the connection; `Err` is shown in the dialog.
    fn save(&self) -> Result<(), String> {
        let number = |text: &str, name: &'static str| {
            text.trim().parse::<u32>().map_err(|_| {
                format!(
                    "{}: {}",
                    crate::i18n::t(name),
                    crate::i18n::t("bitte eine Zahl eingeben")
                )
            })
        };
        let config = kritzel_core::focus_cycle::Config {
            focus_minutes: number(&self.focus, "Fokus")?,
            short_break_minutes: number(&self.short_break, "Kurze Pause")?,
            long_break_minutes: number(&self.long_break, "Lange Pause")?,
            rounds_until_long: number(&self.rounds, "Runden bis zur langen Pause")?,
            auto_next: self.auto_next,
        };
        crate::tasks_host::set_connection(self.backend, &self.server, &self.token)?;
        crate::tasks_host::set_cycle_config(config);
        Ok(())
    }
}

impl Editor {
    /// Reports the end of the open timer entry to the to-do app (not while a phase only waits for its start).
    fn report_timer_end(timer: &FocusTimer, completed: bool) {
        if !timer.cycle.waiting {
            crate::tasks_host::timer_ended(completed);
        }
    }

    fn report_timer_start(timer: &FocusTimer) {
        let task = if timer.cycle.phase.is_break() {
            None
        } else {
            timer.task.as_ref().map(|(id, _)| id.as_str())
        };
        crate::tasks_host::timer_started(
            task,
            timer_kind(timer.cycle.phase),
            timer.cycle.planned_secs,
        );
    }

    /// Starts a phase now (a preset of the menu); `minutes` overrides the configured length. The chosen to-do stays.
    pub(super) fn start_focus_timer(&mut self, phase: FocusPhase, minutes: Option<u32>) {
        let task = self.focus_timer.as_ref().and_then(|t| t.task.clone());
        self.begin_focus_timer(phase, minutes, task);
    }

    fn begin_focus_timer(
        &mut self,
        phase: FocusPhase,
        minutes: Option<u32>,
        task: Option<(String, String)>,
    ) {
        let config = crate::tasks_host::cycle_config();
        if let Some(old) = self.focus_timer.take() {
            Self::report_timer_end(&old, false);
        }
        let minutes = minutes.unwrap_or(match phase {
            FocusPhase::Focus => config.focus_minutes,
            FocusPhase::ShortBreak => config.short_break_minutes,
            FocusPhase::LongBreak => config.long_break_minutes,
        });
        let timer = FocusTimer {
            cycle: Cycle::start_phase(config, phase, minutes),
            task,
            last_tick: web_time::Instant::now(),
        };
        Self::report_timer_start(&timer);
        self.focus_timer = Some(timer);
    }

    /// Stops the timer and tells the to-do app that the phase did not run to its end.
    pub(super) fn stop_focus_timer(&mut self) {
        if let Some(old) = self.focus_timer.take() {
            Self::report_timer_end(&old, false);
        }
    }

    /// Chooses a to-do and starts a focus phase for it (its estimate as the length, otherwise the configured one).
    fn focus_on_task(&mut self, task: &tp::Task) {
        self.begin_focus_timer(
            FocusPhase::Focus,
            task.estimate_minutes,
            Some((task.id.clone(), task.title.clone())),
        );
    }

    /// The phase that just ended: report it, announce it, report the next one when it starts by itself.
    fn on_phase_end(&mut self, end: PhaseEnd) {
        crate::tasks_host::timer_ended(end.completed);
        let Some(timer) = self.focus_timer.as_ref() else {
            return;
        };
        if timer.cycle.running {
            Self::report_timer_start(timer);
        }
        let msg = match (end.finished, end.next) {
            (FocusPhase::Focus, FocusPhase::LongBreak) => {
                crate::i18n::t("Fokus-Runden geschafft — Zeit für eine lange Pause!")
            }
            (FocusPhase::Focus, _) => {
                crate::i18n::t("Fokus-Timer abgelaufen — Zeit für eine kurze Pause!")
            }
            _ => crate::i18n::t("Pause vorbei — weiter geht's!"),
        };
        self.pending_toast = Some(msg.to_owned());
    }

    /// Reusable preset & control menu for the focus timer (Ribbon › Lernen and timer pill menu): the phases, the
    /// controls of a running timer and the to-dos of the user's to-do app.
    pub(super) fn focus_timer_menu(&mut self, ui: &mut egui::Ui, th: &Theme) {
        use super::pointer::{menu_caption, menu_row, menu_separator, menu_width};
        let config = crate::tasks_host::cycle_config();
        crate::tasks_host::refresh_if_stale();
        let snap = crate::tasks_host::snapshot();
        let mut icons = std::mem::take(&mut self.text_icons);
        ui.spacing_mut().item_spacing.y = 0.0;
        let min = |m: u32| format!("{m} Min");
        let presets: [(&str, FocusPhase, u32); 5] = [
            ("Fokus", FocusPhase::Focus, config.focus_minutes),
            ("Kurz-Fokus", FocusPhase::Focus, 15),
            ("Langer Fokus", FocusPhase::Focus, 45),
            ("Pause", FocusPhase::ShortBreak, config.short_break_minutes),
            (
                "Lange Pause",
                FocusPhase::LongBreak,
                config.long_break_minutes,
            ),
        ];
        let tasks: Vec<tp::Task> = snap
            .tasks
            .iter()
            .filter(|t| !t.done)
            .take(8)
            .cloned()
            .collect();
        let labels: Vec<String> = tasks.iter().map(|t| short_title(&t.title)).collect();
        let width = menu_width(
            ui,
            presets
                .iter()
                .map(|(l, ..)| (*l, "99 Min"))
                .chain(labels.iter().map(|l| (l.as_str(), "999 Min")))
                .chain([("To-do-App verbinden …", ""), ("Timer stoppen", "")]),
        );
        ui.set_width(if cfg!(target_os = "android") {
            width.max(260.0)
        } else {
            width
        });
        let mut start = None;
        for (label, phase, minutes) in presets {
            if menu_row(ui, &mut icons, th, "r_study", label, &min(minutes), true).clicked() {
                start = Some((phase, minutes));
                ui.close();
            }
        }
        let mut stop = false;
        let mut skip = false;
        let mut toggle = false;
        let mut extend = false;
        if let Some(timer) = &self.focus_timer {
            menu_separator(ui, th);
            let toggle_label = if timer.cycle.waiting {
                "Starten"
            } else if timer.cycle.running {
                "Pausieren"
            } else {
                "Fortsetzen"
            };
            toggle = menu_row(ui, &mut icons, th, "r_sync", toggle_label, "", true).clicked();
            skip = menu_row(ui, &mut icons, th, "r_sync", "Überspringen", "", true).clicked();
            extend = menu_row(ui, &mut icons, th, "r_plus", "+5 Minuten", "", true).clicked();
            stop = menu_row(ui, &mut icons, th, "r_close", "Timer stoppen", "", true).clicked();
        }
        // The to-dos of the user's own to-do app.
        menu_separator(ui, th);
        menu_caption(ui, th, "Aufgabe");
        let mut open_settings = false;
        let mut focus_task = None;
        let mut finish_task = false;
        let mut drop_task = false;
        if !snap.configured() {
            open_settings = menu_row(
                ui,
                &mut icons,
                th,
                "r_task",
                "To-do-App verbinden …",
                "",
                true,
            )
            .clicked();
        } else {
            if let Some((_, title)) = self.focus_timer.as_ref().and_then(|t| t.task.as_ref()) {
                menu_caption(ui, th, &short_title(title));
                if snap.can(tp::cap::WRITE) {
                    finish_task =
                        menu_row(ui, &mut icons, th, "m_check", "Aufgabe abhaken", "", true)
                            .clicked();
                }
                drop_task =
                    menu_row(ui, &mut icons, th, "r_close", "Keine Aufgabe", "", true).clicked();
            }
            for (task, label) in tasks.iter().zip(&labels) {
                let hint = task
                    .estimate_minutes
                    .map(|m| format!("{m} Min"))
                    .unwrap_or_default();
                if menu_row(ui, &mut icons, th, "r_task", label, &hint, true).clicked() {
                    focus_task = Some(task.clone());
                    ui.close();
                }
            }
            if snap.tasks.is_empty() && snap.status.is_empty() {
                menu_caption(
                    ui,
                    th,
                    if snap.loading {
                        crate::i18n::t("Lädt …")
                    } else {
                        crate::i18n::t("Keine offenen Aufgaben")
                    },
                );
            }
            if !snap.status.is_empty() {
                menu_caption(ui, th, &short_title(&snap.status));
            }
        }
        menu_separator(ui, th);
        if menu_row(
            ui,
            &mut icons,
            th,
            "m_settings",
            "Timer-Einstellungen …",
            "",
            true,
        )
        .clicked()
        {
            open_settings = true;
            ui.close();
        }
        self.text_icons = icons;

        if let Some((phase, minutes)) = start {
            self.start_focus_timer(phase, Some(minutes));
        }
        if let Some(task) = focus_task {
            self.focus_on_task(&task);
        }
        if open_settings {
            self.focus_settings = Some(FocusSettingsDraft::load());
            ui.close();
        }
        if finish_task && let Some((id, _)) = self.focus_timer.as_mut().and_then(|t| t.task.take())
        {
            crate::tasks_host::complete(&id);
            ui.close();
        }
        if drop_task && let Some(timer) = &mut self.focus_timer {
            timer.task = None;
        }
        if stop {
            self.stop_focus_timer();
            ui.close();
        } else if skip {
            if let Some(timer) = &mut self.focus_timer {
                let end = timer.cycle.skip();
                self.on_phase_end(end);
            }
            ui.close();
        } else if toggle {
            self.toggle_focus_timer();
            ui.close();
        } else if extend && let Some(timer) = &mut self.focus_timer {
            timer.cycle.extend(5);
            ui.close();
        }
    }

    /// Pauses a running timer, resumes a paused one or starts a waiting phase (a click on the pill or the menu row).
    fn toggle_focus_timer(&mut self) {
        let Some(timer) = &mut self.focus_timer else {
            return;
        };
        let was_waiting = timer.cycle.waiting;
        if timer.cycle.running {
            timer.cycle.pause();
        } else {
            timer.cycle.resume();
        }
        timer.last_tick = web_time::Instant::now();
        if was_waiting {
            Self::report_timer_start(timer);
        } else {
            crate::tasks_host::timer_state_changed(timer.cycle.running);
        }
    }

    /// The user paused, resumed or stopped the timer in their own to-do app (`timer_control`): follow it without
    /// reporting back what the to-do app already knows.
    fn apply_remote_timer_state(&mut self, state: tp::TimerState) {
        match state {
            tp::TimerState::Stopped => self.stop_focus_timer(),
            tp::TimerState::Paused => {
                if let Some(timer) = &mut self.focus_timer
                    && timer.cycle.running
                {
                    timer.cycle.pause();
                }
            }
            tp::TimerState::Running => {
                if let Some(timer) = &mut self.focus_timer
                    && !timer.cycle.running
                {
                    let was_waiting = timer.cycle.waiting;
                    timer.cycle.resume();
                    timer.last_tick = web_time::Instant::now();
                    if was_waiting {
                        Self::report_timer_start(timer);
                    }
                }
            }
        }
    }

    /// Compact floating timer pill at top-right of canvas while a focus timer is active, plus the settings dialog.
    pub(super) fn show_focus_timer(&mut self, ui: &mut egui::Ui, rect: egui::Rect, th: &Theme) {
        self.show_focus_settings(ui.ctx(), th);
        if self.focus_timer.is_some() {
            crate::tasks_host::set_repaint(ui.ctx());
            if let Some(state) = crate::tasks_host::take_remote_state() {
                self.apply_remote_timer_state(state);
            }
        }
        let ended = if let Some(timer) = &mut self.focus_timer {
            let end = timer.tick_at(web_time::Instant::now());
            if timer.cycle.running {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
            end
        } else {
            return;
        };
        if let Some(end) = ended {
            self.on_phase_end(end);
        }
        let Some(timer) = self.focus_timer.as_ref() else {
            return;
        };
        let cycle = timer.cycle;
        let phase_text = match cycle.phase {
            FocusPhase::Focus => format!(
                "{} {}/{}",
                crate::i18n::t("Fokus"),
                cycle.round,
                cycle.config.rounds_until_long
            ),
            FocusPhase::ShortBreak => crate::i18n::t("Pause").to_owned(),
            FocusPhase::LongBreak => crate::i18n::t("Lange Pause").to_owned(),
        };
        let text = format!("{} · {phase_text}", cycle.formatted());
        let task_title = timer.task.as_ref().map(|(_, title)| title.clone());
        let running = cycle.running;
        let waiting = cycle.waiting;
        let h = if cfg!(target_os = "android") {
            44.0
        } else {
            30.0
        };
        let w = if cfg!(target_os = "android") {
            224.0
        } else {
            188.0
        };
        let pos = egui::pos2(
            (rect.right() - w - 14.0).max(rect.left() + 8.0),
            rect.top() + 12.0,
        );
        let mut toggle = false;
        let mut stop = false;
        egui::Area::new(ui.scope_id().with("focus_timer_pill"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                let (pill_r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                let p = ui.painter();
                p.rect_filled(pill_r, h / 2.0, th.surface.gamma_multiply(0.95));
                p.rect_stroke(
                    pill_r,
                    h / 2.0,
                    egui::Stroke::new(1.0, if running { th.acc } else { th.line2 }),
                    egui::StrokeKind::Inside,
                );
                let cy = pill_r.center().y;
                p.circle_filled(
                    egui::pos2(pill_r.left() + 14.0, cy),
                    4.0,
                    if running { th.acc } else { th.muted },
                );
                p.text(
                    egui::pos2(pill_r.left() + 26.0, cy),
                    egui::Align2::LEFT_CENTER,
                    &text,
                    crate::theme::font(14.0, crate::theme::W::Semi),
                    th.ink,
                );
                let stop_r = egui::Rect::from_center_size(
                    egui::pos2(pill_r.right() - h / 2.0, cy),
                    vec2(h - 6.0, h - 6.0),
                );
                let stop_resp = ui
                    .interact(
                        stop_r,
                        ui.scope_id().with("focus_timer_stop"),
                        Sense::click(),
                    )
                    .on_hover_text(crate::i18n::t("Timer stoppen"));
                if stop_resp.hovered() {
                    p.circle_filled(stop_r.center(), (h - 8.0) / 2.0, th.hover());
                }
                let sc = stop_r.center();
                let s = 4.0;
                let st = egui::Stroke::new(1.4, th.muted);
                p.line_segment(
                    [
                        egui::pos2(sc.x - s, sc.y - s),
                        egui::pos2(sc.x + s, sc.y + s),
                    ],
                    st,
                );
                p.line_segment(
                    [
                        egui::pos2(sc.x - s, sc.y + s),
                        egui::pos2(sc.x + s, sc.y - s),
                    ],
                    st,
                );
                let action = if waiting {
                    crate::i18n::t("Klicken zum Starten")
                } else if running {
                    crate::i18n::t("Klicken zum Pausieren")
                } else {
                    crate::i18n::t("Pausiert — klicken zum Fortsetzen")
                };
                let tip = match &task_title {
                    Some(title) => format!("{title}\n{action}"),
                    None => action.to_owned(),
                };
                if stop_resp.clicked() {
                    stop = true;
                } else if resp.on_hover_text(tip).clicked() {
                    toggle = true;
                }
            });
        if stop {
            self.stop_focus_timer();
        } else if toggle {
            self.toggle_focus_timer();
        }
    }

    /// Dialog for the cycle lengths and the connection to the user's to-do app.
    fn show_focus_settings(&mut self, ctx: &egui::Context, th: &Theme) {
        let Some(mut draft) = self.focus_settings.take() else {
            return;
        };
        let mut done = None;
        let modal = crate::material::card(
            ctx,
            th,
            egui::Id::unique("focus_settings"),
            420.0,
            |ui| {
                crate::material::card_title(
                    ui,
                    th,
                    "Timer-Einstellungen",
                    Some("Längen in Minuten und deine eigene To-do-App (docs/TASK_PROTOCOL.md)"),
                );
                let width = ui.available_width();
                for (label, value) in [
                    ("Fokus", &mut draft.focus),
                    ("Kurze Pause", &mut draft.short_break),
                    ("Lange Pause", &mut draft.long_break),
                    ("Runden bis zur langen Pause", &mut draft.rounds),
                ] {
                    ui.label(
                        egui::RichText::new(crate::i18n::t(label))
                            .font(crate::theme::font(12.5, crate::theme::W::Medium))
                            .color(th.muted),
                    );
                    crate::widgets::text_field(ui, th, value, "", width.min(120.0));
                }
                crate::widgets::switch_row(
                    ui,
                    th,
                    &mut draft.auto_next,
                    crate::i18n::t("Nächste Phase automatisch starten"),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(crate::i18n::t("To-do-Dienst"))
                        .font(crate::theme::font(12.5, crate::theme::W::Medium))
                        .color(th.muted),
                );
                ui.horizontal(|ui| {
                    use crate::tasks_host::Backend;
                    for (backend, label) in [
                        (Backend::Kritzel, "Eigene To-do-App"),
                        (Backend::Todoist, "Todoist"),
                    ] {
                        if crate::widgets::chip(ui, th, draft.backend == backend, label).clicked() {
                            draft.backend = backend;
                        }
                    }
                });
                let todoist = draft.backend == crate::tasks_host::Backend::Todoist;
                if !todoist {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("Adresse der To-do-App"))
                            .font(crate::theme::font(12.5, crate::theme::W::Medium))
                            .color(th.muted),
                    );
                    crate::widgets::text_field(
                        ui,
                        th,
                        &mut draft.server,
                        "http://localhost:8080",
                        width,
                    );
                }
                ui.label(
                    egui::RichText::new(crate::i18n::t(if todoist {
                        "Persönliches API-Token (Todoist › Einstellungen › Integrationen › Entwickler)"
                    } else {
                        "Token (optional)"
                    }))
                    .font(crate::theme::font(12.5, crate::theme::W::Medium))
                    .color(th.muted),
                );
                crate::widgets::text_field(ui, th, &mut draft.token, "", width);
                if !draft.error.is_empty() {
                    ui.label(egui::RichText::new(&draft.error).color(th.err));
                }
                ui.add_space(8.0);
                done = crate::material::card_buttons(ui, th, Some("Abbrechen"), "Speichern", false);
            },
        );
        match done {
            Some(true) => match draft.save() {
                Ok(()) => {
                    crate::tasks_host::refresh();
                    return;
                }
                Err(error) => draft.error = error,
            },
            Some(false) => return,
            None if modal.should_close() => return,
            None => {}
        }
        self.focus_settings = Some(draft);
    }
}

/// A title short enough for a menu row.
fn short_title(title: &str) -> String {
    const MAX: usize = 38;
    let mut shown: String = title
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(MAX)
        .collect();
    if shown.chars().count() < title.chars().count() {
        shown.push('…');
    }
    shown
}

impl Editor {
    /// Choosing the sine again while it is already the shape tool gives the next sine one more repetition (back to 1
    /// after the most). Call before the choice is stored.
    pub(super) fn cycle_sine_again(&mut self, choice: ShapeChoice) {
        if choice == ShapeChoice::Sine
            && self.shape_choice == ShapeChoice::Sine
            && self.tool == Tool::Shape
        {
            self.sine_periods = self.sine_periods % kritzel_core::shapes::SINE_MAX_PERIODS + 1;
        }
    }

    pub(super) fn select_tool(&mut self, tool: Tool) {
        self.cancel_object_touch();
        self.finish_pending_dot();
        self.finish_erase();
        if tool != Tool::Text {
            self.finish_text();
        }
        if let Tool::Pen(pen) = self.tool {
            self.shape_pen = pen;
        }
        if self.tool != tool && !(matches!(self.tool, Tool::Pen(_)) && matches!(tool, Tool::Pen(_)))
        {
            self.previous_tool = self.tool;
        }
        self.tool = tool;
        self.alignment = None;
        self.study.covering = false;
        self.study.clear_selection();
        self.live = None;
        self.cancel_shape_hold();
        self.shape_draft = None;
        self.text_tap = None;
        self.shape_menu = false;
        self.width_menu = false;
        self.erasing = false;
        self.pan_from = None;
        self.lasso = None;
        self.drag_sel = None;
        self.sel.clear();
        self.pinch_selection.clear();
        self.sel_bar = None;
    }

    /// Toggles a non-pen tool (such as Laser or Shape): tapping it while active returns to the previous tool/pen.
    pub(super) fn toggle_tool(&mut self, tool: Tool) {
        if self.tool == tool {
            let back = if self.previous_tool != tool {
                self.previous_tool
            } else {
                Tool::Pen(self.shape_pen)
            };
            self.select_tool(back);
        } else {
            self.select_tool(tool);
        }
    }

    /// True while any egui popup (including `open_bool` popups that do not register in egui's popup memory) is open.
    /// Prevents touch-scrolling inside pen customization or shape menus from panning the canvas behind them.
    pub(super) fn has_open_popup(&self, ctx: &egui::Context) -> bool {
        egui::Popup::is_any_open(ctx)
            || self.ribbon_state.props_open()
            || self.shape_menu
            || self.extra_pen_menu
            || self.endless_menu_open
            || self.media.menu
            || self.pen_palette_menu
            || self.pen_mixer.is_some()
    }

    /// Snap radius in page points for `base` screen points (per setting `snapRadius`); 0 if snapping is off.
    pub(super) fn snap_radius_at(&self, base: f64) -> f64 {
        // Schematic mode connects wires on its own: it needs the radius, but not the magnet.
        if !self.snap_enabled && !self.schematic_mode {
            return 0.0;
        }
        base * self.snap_radius.clamp(4.0, 40.0) / 16.0 / self.zoom.max(0.01) as f64
    }

    /// Snapping scene with the grid from the settings, matched to the paper of the current page if chosen so. The
    /// parts of the magnet decide what is in it: with the magnet off only the connections of schematic mode remain,
    /// without a grid and without the angle lock.
    pub(super) fn with_snap_grid(
        &self,
        scene: kritzel_core::snap::Scene,
    ) -> kritzel_core::snap::Scene {
        let magnet = self.snap_enabled;
        let paper = (magnet && self.snap_grid == kritzel_core::snap::GRID_LIKE_PAPER)
            .then(|| self.paper_lattice())
            .flatten();
        scene
            .with_setting(if magnet { self.snap_grid } else { 0.0 }, paper)
            .with_line_grid(self.snap_line_grid)
            .with_angles(self.snap_angle_on())
            .with_targets(self.snap_objects_on(), self.schematic_mode)
            .with_guides(kritzel_core::snap::Guides::from_setting(self.snap_guides))
    }

    /// The angle lock (0°/45°/90°, 15° for the ruler) is in effect: magnet and "Winkel" on.
    pub(super) fn snap_angle_on(&self) -> bool {
        self.snap_enabled && self.snap_angle
    }

    /// Snapping to other objects (points, edges, guide lines) is in effect: magnet and "Objekte" on.
    pub(super) fn snap_objects_on(&self) -> bool {
        self.snap_enabled && self.snap_objects
    }

    /// Snapping to a grid is in effect: magnet on and a grid chosen.
    pub(super) fn snap_grid_on(&self) -> bool {
        self.snap_enabled && self.snap_grid != 0.0
    }

    fn paper_lattice(&self) -> Option<(f64, [f64; 2])> {
        let page = self.page_ref();
        if self.is_endless_page() {
            // The cached background of the endless canvas (loaded when it is painted); it has no spacing.
            let tpl = self.endless_config.as_ref().map_or(&page.tpl, |c| &c.bg);
            return kritzel_core::paper::snap_lattice(tpl, 0.0, 0.0, 0.0);
        }
        let spacing = kritzel_core::page_template::spacing(page);
        kritzel_core::paper::snap_lattice(&page.tpl, page.w, page.h, spacing)
    }

    pub(super) fn begin_shape(&mut self, x: f64, y: f64) {
        if self.tool != Tool::Shape || !x.is_finite() || !y.is_finite() {
            return;
        }
        self.sel.clear();
        self.sel_bar = None;
        // Lines and arrows snap to other lines (ends, body, 90°); the scene applies to this drawing.
        // Rectangles, triangles, ellipses, diamonds and stars snap with the dragged corner of their frame to edges and
        // corners.
        self.snap_hint = None;
        self.shape_scene = (self.snap_enabled
            && (self.shape_choice.is_line() || self.shape_choice.snaps_frame()))
        .then(|| self.with_snap_grid(kritzel_core::snap::Scene::new(self.elements())));
        // The start snaps to the grid (if set); it snaps to other shapes while dragging.
        let start = self
            .shape_scene
            .as_ref()
            .map_or((x, y), |scene| scene.grid_point(x, y));
        self.shape_draft = Some(ShapeDraft {
            choice: self.shape_choice,
            start,
            end: (x, y),
            snapped: None,
            path: vec![[x, y]],
            pen: self.pen_name(),
            color: self.color() as i32 as i64,
            width: self.width() * self.page_scale(),
            periods: self.sine_periods,
            seed: kritzel_core::sketch::seed(super::now_ms(), self.next_id),
        });
    }

    pub(super) fn update_shape(&mut self, x: f64, y: f64) {
        let radius = self.snap_radius_at(16.0);
        if let Some(draft) = &mut self.shape_draft {
            draft.end = (x, y);
            if matches!(
                draft.choice,
                ShapeChoice::FreeArrow | ShapeChoice::ElbowArrow
            ) && draft
                .path
                .last()
                .is_none_or(|q| (q[0] - x).hypot(q[1] - y) > 0.5)
            {
                draft.path.push([x, y]);
            }
            draft.snapped = None;
            self.snap_hint = None;
            if let Some(scene) = &self.shape_scene
                && draft.choice.snaps_box()
            {
                if let Some(((ex, ey), hint)) = scene.refine_drag_box(draft.start, (x, y), radius) {
                    draft.snapped = Some([draft.start.0, draft.start.1, ex, ey]);
                    self.snap_hint = Some(hint);
                }
            } else if let Some(scene) = &self.shape_scene {
                let ctrl = [draft.start.0, draft.start.1, x, y];
                if let Ok((out, hint)) =
                    scene.refine_hint(draft.choice.kind(), &ctrl, radius, None, 1, false)
                {
                    // Lines always return their end points, rectangles only if something snapped.
                    if draft.choice.is_line() || out != ctrl {
                        draft.snapped = Some([out[0], out[1], out[2], out[3]]);
                    }
                    self.snap_hint = (hint != Default::default()).then_some(hint);
                }
            }
        }
    }

    /// A new shape takes the line style chosen for the pen (solid, dashed, dotted, dash-dot), also while it is dragged.
    /// Roughness of the chosen look of new shapes, `None` for clean ones (setting `shapeSketch`).
    pub(super) fn sketch_roughness(&self) -> Option<f64> {
        match self.shape_sketch {
            1 => Some(kritzel_core::sketch::HAND),
            2 => Some(kritzel_core::sketch::SKETCHY),
            _ => None,
        }
    }

    /// Gives a new shape the chosen look (hand-drawn or sketchy, like Excalidraw) with `seed`. Wires of a circuit,
    /// highlighters and math signs stay clean.
    pub(super) fn apply_shape_look(&self, element: &mut Element, seed: u32) {
        if let Some(roughness) = self.sketch_roughness()
            && !self.schematic_mode
            && let Element::Shape(shape) = element
            && kritzel_core::sketch::can_sketch(shape)
        {
            kritzel_core::sketch::Sketch::new(seed, roughness).store(shape);
        }
    }

    pub(super) fn apply_pen_dash(&self, element: &mut Element) {
        if self.pen_dash != 0
            && !self.hl()
            && let Element::Shape(shape) = element
        {
            shape.d = Some(self.pen_dash);
        }
        if self.hl()
            && self.marker_merge
            && let Element::Shape(shape) = element
        {
            kritzel_core::marker::set_merge(&mut shape.extra, true);
        }
    }

    pub(super) fn finish_shape(&mut self, x: f64, y: f64) {
        self.update_shape(x, y);
        self.snap_hint = None;
        let Some(draft) = self.shape_draft.take() else {
            return;
        };
        let Some(mut element) = draft.element(String::new()) else {
            return;
        };
        self.next_id += 1;
        let id = format!("f{}-{}", super::now_ms(), self.next_id);
        element.set_id(id.clone());
        self.apply_pen_dash(&mut element);
        self.apply_shape_look(&mut element, draft.seed);
        self.snapshot();
        if self.schematic_mode {
            kritzel_core::schematic::mark_wire(&mut element);
        }
        self.elements_mut().push(element);
        self.tidy_schematic();
        self.sel = vec![id];
    }

    pub(super) fn shape_popup(&mut self, response: &egui::Response, th: &Theme) {
        let mut chosen = None;
        let mut return_to_pen = false;
        // The look is read and changed through locals: the popup holds `self.shape_menu`.
        let mut look = self.shape_sketch;
        let tile_look = self
            .sketch_roughness()
            .filter(|_| !self.schematic_mode)
            .map(|roughness| kritzel_core::sketch::Sketch::new(7, roughness));
        // Its own id: the header button also has a right-click menu, which would otherwise share the popup id of the
        // button. Only a click outside closes it (user report 2026-11-30: the menu vanished under the mouse).
        egui::Popup::from_response(response)
            .id(egui::Id::unique("kritzel_shape_menu"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .open_bool(&mut self.shape_menu)
            .frame(
                egui::Frame::popup(&response.ctx.style_of(if th.dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                }))
                .fill(if th.is_expressive() {
                    th.surface
                } else if th.dark {
                    Color32::from_rgb(34, 31, 38)
                } else {
                    Color32::from_rgb(243, 237, 247)
                })
                .corner_radius(8),
            )
            .show(|ui| {
                // Everything at one glance (GitHub #2: the math signs were hidden below a long list): three grids of
                // tiles with short names, the way back to the pen on top.
                let touch = cfg!(target_os = "android");
                let tile = if touch {
                    vec2(68.0, 64.0)
                } else {
                    vec2(62.0, 56.0)
                };
                let columns = 4;
                ui.set_width(tile.x * columns as f32 + 6.0 * (columns - 1) as f32);
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let ink =
                    i32::from_be_bytes([th.ink.a(), th.ink.r(), th.ink.g(), th.ink.b()]) as i64;
                if self.tool == Tool::Shape {
                    let height = if touch { 48.0 } else { 34.0 };
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                    ui.painter().rect_filled(
                        rect,
                        8.0,
                        if resp.hovered() { th.accc } else { th.hover() },
                    );
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        crate::i18n::t("Zurück zum Stift"),
                        crate::theme::font(13.5, crate::theme::W::Semi),
                        th.acc,
                    );
                    if resp.clicked() {
                        return_to_pen = true;
                        ui.close();
                    }
                }
                // Look of new shapes (user wish 2026-12-13: hand-drawn like Excalidraw), in both views.
                ui.label(
                    egui::RichText::new(crate::i18n::t("Aussehen"))
                        .font(crate::theme::font(12.5, crate::theme::W::Semi))
                        .color(th.muted),
                );
                ui.horizontal_wrapped(|ui| {
                    for (value, text) in [(0, "Glatt"), (1, "Handgezeichnet"), (2, "Skizze")] {
                        if crate::widgets::chip(ui, th, look == value, text).clicked() {
                            look = value;
                        }
                    }
                });
                ui.add_space(2.0);
                let max_h = (ui.ctx().content_rect().height() - 120.0).max(220.0);
                let mut body = |ui: &mut egui::Ui| {
                    let mut group =
                        |ui: &mut egui::Ui,
                         title: &str,
                         items: Vec<(ShapeChoice, String, String)>| {
                            ui.label(
                                egui::RichText::new(crate::i18n::tx(title))
                                    .font(crate::theme::font(12.5, crate::theme::W::Semi))
                                    .color(th.muted),
                            );
                            for row in items.chunks(columns) {
                                ui.horizontal(|ui| {
                                    for (choice, name, short) in row {
                                        let (rect, resp) =
                                            ui.allocate_exact_size(tile, Sense::click());
                                        let selected = self.tool == Tool::Shape
                                            && self.shape_choice == *choice;
                                        if selected || resp.hovered() {
                                            ui.painter().rect_filled(rect, 8.0, th.accc);
                                        }
                                        if selected {
                                            ui.painter().rect_stroke(
                                                rect.shrink(0.5),
                                                8.0,
                                                egui::Stroke::new(1.5, th.acc),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        // Keep tall glyphs legible and centered in the square tile.
                                        let inset = match choice {
                                            ShapeChoice::Math("INTEGRAL" | "OINT") => 10.0,
                                            _ => 6.0,
                                        };
                                        let preview = ShapeDraft {
                                            choice: *choice,
                                            start: (inset, 6.0),
                                            end: (32.0 - inset, 26.0),
                                            pen: "BALLPOINT",
                                            color: ink,
                                            width: 1.8,
                                            periods: kritzel_core::shapes::SINE_PERIODS,
                                            snapped: None,
                                            path: vec![],
                                            seed: 7,
                                        };
                                        if let Some(mut element) = preview.element(String::new()) {
                                            // The tiles show the chosen look.
                                            if let (Some(sketch), Element::Shape(shape)) =
                                                (tile_look, &mut element)
                                                && kritzel_core::sketch::can_sketch(shape)
                                            {
                                                sketch.store(shape);
                                            }
                                            let origin =
                                                pos2(rect.center().x - 16.0, rect.top() + 3.0);
                                            ui.painter().add(render::element(
                                                &element,
                                                1.0,
                                                &|x, y| origin + vec2(x, y),
                                                ui.painter(),
                                                &self.textures,
                                            ));
                                        }
                                        let mut job = egui::text::LayoutJob::simple_singleline(
                                            short.clone(),
                                            crate::theme::font(10.5, crate::theme::W::Medium),
                                            if selected { th.acc } else { th.muted },
                                        );
                                        job.wrap = egui::text::TextWrapping::truncate_at_width(
                                            tile.x - 4.0,
                                        );
                                        job.halign = egui::Align::Center;
                                        let galley = ui.painter().layout_job(job);
                                        ui.painter().galley(
                                            pos2(
                                                rect.center().x,
                                                rect.bottom() - galley.size().y - 3.0,
                                            ),
                                            galley,
                                            th.muted,
                                        );
                                        resp.widget_info(|| {
                                            egui::WidgetInfo::selected(
                                                egui::Role::Button,
                                                true,
                                                selected,
                                                name,
                                            )
                                        });
                                        if resp.on_hover_text(name.as_str()).clicked() {
                                            chosen = Some(*choice);
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            ui.add_space(4.0);
                        };
                    // Goodnotes style: the basic shapes are in the tool row, its ∑ shows only the math signs.
                    if !self.goodnotes {
                        let shapes = ShapeChoice::ALL
                            .iter()
                            .map(|(choice, label)| {
                                let short = ShapeChoice::tile_name(ShapeChoice::name(label));
                                let short = crate::i18n::tx(short);
                                let short = if *choice == ShapeChoice::Sine {
                                    format!("{short} · {}×", self.sine_periods)
                                } else {
                                    short
                                };
                                (*choice, choice.shown(label, self.sine_periods), short)
                            })
                            .collect();
                        group(ui, "Formen", shapes);
                    }
                    let tx = |(choice, name): (ShapeChoice, &str)| {
                        let short = crate::i18n::tx(ShapeChoice::tile_name(name));
                        (choice, crate::i18n::tx(name), short)
                    };
                    group(ui, "Mathe", ShapeChoice::math().map(tx).collect());
                    group(ui, "Symbole", ShapeChoice::symbols().map(tx).collect());
                };
                if max_h < 560.0 {
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .show(ui, body);
                } else {
                    body(ui);
                }
            });
        if look != self.shape_sketch {
            self.shape_sketch = look;
            self.shape_sketch_changed = true;
        }
        if return_to_pen {
            self.toggle_tool(Tool::Shape);
        } else if let Some(choice) = chosen {
            self.cycle_sine_again(choice);
            self.shape_choice = choice;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Editor, Tool};
    use eframe::egui::Rect;
    use kritzel_core::{DocMeta, KritzelFile, model::Element};

    fn editor() -> Editor {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "test", "title": "Tools", "pages": [
                {"id": "p1", "w": 600, "h": 800, "tpl": "BLANK"},
                {"id": "p2", "w": 600, "h": 800, "tpl": "BLANK"}
            ]
        }))
        .unwrap();
        Editor::new(KritzelFile::new(meta), None)
    }

    /// GitHub #2: the shapes menu showed "Doppel", "Summe", "Wichtig" … in the English interface. The names reach
    /// `tx` through variables, which the source scan of the i18n test cannot see, so every one is checked here.
    #[test]
    fn every_shape_name_and_tile_name_has_an_english_entry() {
        let names = ShapeChoice::ALL
            .iter()
            .map(|(_, label)| ShapeChoice::name(label))
            .chain(ShapeChoice::math().map(|(_, name)| name))
            .chain(ShapeChoice::symbols().map(|(_, name)| name));
        let mut missing: Vec<&str> = names
            .flat_map(|name| [name, ShapeChoice::tile_name(name)])
            .filter(|text| !crate::i18n::has(text))
            .collect();
        missing.dedup();
        assert!(missing.is_empty(), "missing in en.tsv: {missing:?}");
    }

    /// Example `claude/beispiele/pfeile/`: `cargo test -p kritzel-desktop --lib example_notebook_arrows -- --ignored`.
    #[test]
    #[ignore]
    fn example_notebook_arrows() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-pfeile", "title": "Beispiel Pfeile", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}
            ]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let note = |id: &str, text: &str, y: f64| {
            serde_json::from_value::<Element>(serde_json::json!({
                "t":"x","id":id,"text":text,"x":40,"y":y,"size":13,"c":-9079435
            }))
            .unwrap()
        };
        ed.elements_mut().push(note(
            "t1",
            "Winkelpfeil: Formen › Winkelpfeil, vom Start zum Ziel ziehen.",
            40.0,
        ));
        ed.elements_mut().push(note(
            "t2",
            "Freihandpfeil: Formen › Freihandpfeil, den Weg einfach zeichnen.",
            330.0,
        ));
        ed.select_tool(Tool::Shape);
        // Right-angle arrows in four directions.
        ed.shape_choice = ShapeChoice::ElbowArrow;
        for (a, b) in [
            ((60.0, 90.0), (260.0, 200.0)),
            ((300.0, 90.0), (360.0, 260.0)),
            ((540.0, 120.0), (400.0, 220.0)),
            ((120.0, 290.0), (300.0, 230.0)),
        ] {
            ed.begin_shape(a.0, a.1);
            ed.update_shape(b.0, b.1);
            ed.finish_shape(b.0, b.1);
        }
        // Freehand arrows: a wave and a loop, with hand jitter that gets smoothed.
        ed.shape_choice = ShapeChoice::FreeArrow;
        for (start, kind) in [((60.0, 420.0), 0), ((320.0, 420.0), 1)] {
            ed.begin_shape(start.0, start.1);
            let mut last = start;
            for i in 1..=60 {
                let t = i as f64 / 60.0;
                let jitter = if i % 2 == 0 { 1.2 } else { -1.2 };
                last = if kind == 0 {
                    (
                        start.0 + 220.0 * t,
                        start.1 + (t * 6.0).sin() * 40.0 + jitter,
                    )
                } else {
                    let a = t * std::f64::consts::TAU * 0.85;
                    (
                        start.0 + 110.0 + a.cos() * -90.0 + t * 60.0,
                        start.1 + 80.0 + a.sin() * 70.0 + jitter,
                    )
                };
                ed.update_shape(last.0, last.1);
            }
            ed.finish_shape(last.0, last.1);
        }
        let arrows = ed
            .elements()
            .iter()
            .filter(|e| matches!(e, Element::Shape(s) if s.k == "CURVE_ARROW"))
            .count();
        assert_eq!(arrows, 6);
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/pfeile");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel Pfeile.kritzel")).unwrap();
    }

    /// Example `claude/beispiele/handgezeichnet/` (user wish 2026-12-13, like Excalidraw): every shape of the menus
    /// clean, hand-drawn and sketchy side by side, made with the shape tool like by hand.
    /// `cargo test -p kritzel-desktop --lib example_notebook_hand_drawn -- --ignored`.
    #[test]
    #[ignore]
    fn example_notebook_hand_drawn() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-handgezeichnet", "title": "Beispiel Handgezeichnet", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "DOTS"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "DOTS"}
            ]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let ink = -14_540_254_i64;
        let text = |id: &str, text: &str, x: f64, y: f64, size: f64| {
            serde_json::from_value::<Element>(serde_json::json!({
                "t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink
            }))
            .unwrap()
        };
        ed.elements_mut().extend([
            text("titel", "Formen: glatt oder handgezeichnet", 40.0, 26.0, 20.0),
            text(
                "hinweis",
                "Formen-Menü › Aussehen (oder Einstellungen › Modi): Glatt, Handgezeichnet, Skizze. Gilt für neue Formen aus\ndem Halten und dem Formen-Werkzeug. Ausgewählte Formen: „Handgezeichnet“ in der Auswahlleiste.",
                40.0,
                56.0,
                10.5,
            ),
            text("k0", "Glatt", 70.0, 100.0, 13.0),
            text("k1", "Handgezeichnet", 240.0, 100.0, 13.0),
            text("k2", "Skizze", 430.0, 100.0, 13.0),
        ]);
        ed.select_tool(Tool::Shape);
        ed.pen_dash = 0;
        let rows = [
            ShapeChoice::Line,
            ShapeChoice::Arrow,
            ShapeChoice::DoubleArrow,
            ShapeChoice::ElbowArrow,
            ShapeChoice::Rect,
            ShapeChoice::Ellipse,
            ShapeChoice::Triangle,
            ShapeChoice::Diamond,
            ShapeChoice::Star,
            ShapeChoice::Sine,
        ];
        for (row, choice) in rows.into_iter().enumerate() {
            let top = 130.0 + row as f64 * 70.0;
            for look in 0..3u8 {
                ed.shape_sketch = look;
                ed.shape_choice = choice;
                let left = 50.0 + f64::from(look) * 180.0;
                let (start, end) = match choice {
                    ShapeChoice::Line | ShapeChoice::Arrow | ShapeChoice::DoubleArrow => {
                        ((left, top + 40.0), (left + 140.0, top + 10.0))
                    }
                    _ => ((left, top), (left + 140.0, top + 52.0)),
                };
                ed.begin_shape(start.0, start.1);
                ed.update_shape(end.0, end.1);
                ed.finish_shape(end.0, end.1);
            }
        }
        // Second page: a small sketch with angles, a filled box and a wave, all hand-drawn.
        ed.page = 1;
        ed.elements_mut().push(text(
            "titel2",
            "Eine Skizze, ganz handgezeichnet",
            40.0,
            26.0,
            20.0,
        ));
        let sketched = |kind: &str, p: Vec<f64>, fill: Option<i64>, n: u32| -> Element {
            let mut shape: kritzel_core::model::Shape = serde_json::from_value(serde_json::json!({
                "id": format!("h{n}"), "k": kind, "pen": "BALLPOINT", "c": ink, "w": 2.2, "p": p
            }))
            .unwrap();
            shape.f = fill;
            kritzel_core::sketch::Sketch::new(1000 + n, kritzel_core::sketch::HAND)
                .store(&mut shape);
            Element::Shape(shape)
        };
        let page2 = vec![
            sketched("RECT", vec![60.0, 90.0, 260.0, 190.0], Some(0x40FF_C107), 1),
            sketched(
                "ELLIPSE",
                vec![420.0, 140.0, 500.0, 140.0, 420.0, 190.0],
                None,
                2,
            ),
            sketched("ARROW", vec![260.0, 140.0, 335.0, 140.0], None, 3),
            sketched(
                kritzel_core::angle_shape::KIND,
                vec![
                    80.0 + 150.0 * 0.5,
                    380.0 - 150.0 * 0.866,
                    80.0,
                    380.0,
                    260.0,
                    380.0,
                ],
                None,
                4,
            ),
            sketched(
                kritzel_core::angle_shape::KIND,
                vec![340.0, 230.0, 340.0, 380.0, 520.0, 380.0],
                None,
                5,
            ),
            sketched(
                "POLY",
                vec![120.0, 460.0, 240.0, 640.0, 40.0, 640.0],
                None,
                6,
            ),
        ];
        ed.elements_mut().extend(page2);
        if let Some(Element::Shape(mut sine)) = kritzel_core::shapes::shape_from_drag(
            "SINE",
            (300.0, 520.0),
            (540.0, 620.0),
            "h7",
            "BALLPOINT",
            ink,
            2.2,
        ) {
            kritzel_core::sketch::Sketch::new(1007, kritzel_core::sketch::HAND).store(&mut sine);
            ed.elements_mut().push(Element::Shape(sine));
        }
        ed.page = 0;
        let hand_drawn = ed
            .file
            .pages
            .values()
            .flat_map(|p| &p.elements)
            .filter(
                |e| matches!(e, Element::Shape(s) if kritzel_core::sketch::Sketch::of(s).is_some()),
            )
            .count();
        assert_eq!(hand_drawn, 20 + 7);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/handgezeichnet");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel Handgezeichnet.kritzel")).unwrap();
    }

    fn hand_wave(left: f64, center: f64, phase: f64, periods: f64) -> Vec<f64> {
        (0..=80)
            .flat_map(|i| {
                let t = f64::from(i) / 80.0;
                let angle = phase + std::f64::consts::TAU * periods * t;
                let y = center - 34.0 * angle.sin() + 1.0 * (42.0 * t).cos();
                [left + 220.0 * t, y, 0.5]
            })
            .collect()
    }

    /// Two periods as a hand draws them: flat crests, pointed troughs and unequal half periods.
    fn uneven_wave(left: f64, center: f64) -> Vec<f64> {
        (0..=120)
            .flat_map(|i| {
                let t = f64::from(i) / 120.0;
                let warped = t + 0.05 * (3.0 * std::f64::consts::PI * t).sin();
                let s = (std::f64::consts::TAU * 2.0 * warped).sin();
                let shaped = if s > 0.0 {
                    s.powf(0.6)
                } else {
                    -(-s).powf(1.6)
                };
                [
                    left + 220.0 * t,
                    center - 34.0 * shaped + 1.5 * (37.0 * t).sin(),
                    0.5,
                ]
            })
            .collect()
    }

    fn hold_wave(ed: &mut Editor, points: Vec<f64>) {
        let end = &points[points.len() - 3..];
        ed.shape_hold.moved_at(0, end[0], end[1], points.len() / 3);
        ed.live = Some(points);
        ed.tick_shape_hold(&egui::Context::default(), 1000);
    }

    #[test]
    fn drawing_and_holding_sine_or_cosine_commits_a_smooth_curve() {
        for (phase, math) in [(0.0, false), (std::f64::consts::FRAC_PI_2, true)] {
            let mut ed = editor();
            ed.select_tool(Tool::Pen("BALLPOINT"));
            ed.shape_recognition = true;
            ed.math_mode = math;
            let points = hand_wave(40.0, 200.0, phase, 1.0);
            hold_wave(&mut ed, points);
            assert!(
                matches!(ed.held_shapes.as_slice(), [Element::Shape(shape)] if shape.k == "CURVE"),
                "the held wave should be previewed in math mode={math}"
            );
            let ink = ed.live.take().unwrap();
            ed.commit_held_shapes(ink, 0);
            let [Element::Shape(shape)] = ed.elements() else {
                panic!("the preview should commit as one object")
            };
            assert!((shape.p[1] - (200.0 - 34.0 * phase.sin())).abs() < 3.0);
            ed.do_undo();
            assert!(ed.elements().is_empty());
        }
    }

    /// Example `claude/beispiele/sinus/`: `cargo test -p kritzel-desktop --lib example_notebook_sine -- --ignored`.
    #[test]
    #[ignore]
    fn example_notebook_sine() {
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-sinus", "title": "Beispiel Sinus", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID"},
                {"id": "p2", "w": 595, "h": 842, "tpl": "GRID"}
            ]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let note = |id: &str, text: &str, y: f64| {
            serde_json::from_value::<Element>(serde_json::json!({
                "t":"x","id":id,"text":text,"x":40,"y":y,"size":13,"c":-9079435
            }))
            .unwrap()
        };
        ed.elements_mut().push(note(
            "t1",
            "Sinus: Formen › Sinus, einen Rahmen aufziehen. Sinus nochmal antippen: Wiederholungen der nächsten Kurve; markiert: Mehr › Sinus-Wiederholungen. Griffpunkte, Drehen und Strichart wie bei jeder Linie.",
            40.0,
        ));
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Sine;
        // A wide and flat one, a tall one and a small one, with different numbers of repetitions.
        for ((a, b), periods) in [
            (((60.0, 120.0), (520.0, 220.0)), 2),
            (((60.0, 300.0), (260.0, 520.0)), 1),
            (((340.0, 380.0), (540.0, 440.0)), 5),
        ] {
            ed.sine_periods = periods;
            ed.begin_shape(a.0, a.1);
            ed.update_shape(b.0, b.1);
            ed.finish_shape(b.0, b.1);
        }
        let waves = ed
            .elements()
            .iter()
            .filter(|e| matches!(e, Element::Shape(s) if s.k == "CURVE"))
            .count();
        assert_eq!(waves, 3);
        ed.go(1);
        ed.elements_mut().push(note(
            "t2",
            "Form beim Halten: Eine Sinus- oder Kosinuswelle zeichnen und den Stift am Ende kurz ruhig halten, auch ungleichmässig wie die unterste. Links Freihand, rechts die erkannte Kurve.",
            40.0,
        ));
        ed.select_tool(Tool::Pen("BALLPOINT"));
        ed.shape_recognition = true;
        let waves = [(0.0, 1.0), (std::f64::consts::FRAC_PI_2, 1.0), (0.0, 2.0)]
            .into_iter()
            .enumerate()
            .map(|(i, (phase, periods))| hand_wave(40.0, 140.0 + i as f64 * 140.0, phase, periods))
            .chain([uneven_wave(40.0, 560.0)]);
        for (i, freehand) in waves.enumerate() {
            ed.elements_mut()
                .push(Element::Stroke(kritzel_core::model::Stroke {
                    id: format!("wavestroke{i}"),
                    pen: "BALLPOINT".into(),
                    c: -9079435,
                    w: 2.0,
                    p: freehand.clone(),
                    d: None,
                    extra: Default::default(),
                }));
            let mut right = freehand;
            right.iter_mut().step_by(3).for_each(|x| *x += 280.0);
            hold_wave(&mut ed, right);
            let [Element::Shape(shape)] = ed.held_shapes.as_mut_slice() else {
                panic!("the example wave must be recognized")
            };
            shape.id = format!("waveform{i}");
            let shape = ed.held_shapes.pop().unwrap();
            ed.live = None;
            ed.cancel_shape_hold();
            ed.elements_mut().push(shape);
        }
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/sinus");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel Sinus.kritzel")).unwrap();
    }

    /// Example notebook for the pixel eraser on shapes: gaps in a rectangle, a filled triangle and a turned rectangle,
    /// all still shapes.
    #[test]
    #[ignore]
    fn example_notebook_shape_gaps() {
        use kritzel_core::eraser::{EraserMode, EraserSession};
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-luecken", "title": "Beispiel Luecken in Formen", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}
            ]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        let shape = |kind: &str, id: &str, p: &[f64], f: Option<i64>| {
            serde_json::from_value::<Element>(serde_json::json!({
                "t":"f","id":id,"k":kind,"pen":"BALLPOINT","c":-16777216,"w":2.5,"p":p,"f":f
            }))
            .unwrap()
        };
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!({
                "t":"x","id":"t1","x":40,"y":40,"size":13,"c":-9079435,
                "text":"Pixelradierer auf Formen: die Kontur bekommt eine Lücke, die Form bleibt eine Form (Griffpunkte, Füllung, Drehen)."
            }))
            .unwrap(),
        );
        ed.elements_mut()
            .push(shape("RECT", "r", &[60.0, 100.0, 260.0, 220.0], None));
        ed.elements_mut().push(shape(
            "POLY",
            "tri",
            &[400.0, 100.0, 500.0, 220.0, 300.0, 220.0],
            Some(-5192482),
        ));
        ed.elements_mut().push(shape(
            "ELLIPSE",
            "e",
            &[160.0, 360.0, 260.0, 360.0, 160.0, 420.0],
            Some(-2039584),
        ));
        let page = kritzel_core::model::Page {
            elements: ed.elements().to_vec(),
            extra: Default::default(),
        };
        let mut session = EraserSession::new(page, EraserMode::Pixel, 7.0, "e".into()).unwrap();
        for (x, y) in [
            (160.0, 100.0),
            (260.0, 160.0),
            (400.0, 220.0),
            (160.0, 300.0),
            (260.0, 360.0),
        ] {
            session.sample(x, y).unwrap();
            session.sample(x, y).unwrap();
        }
        *ed.elements_mut() = session.into_page().elements;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/formen-luecken");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel Luecken in Formen.kritzel"))
            .unwrap();
    }

    /// Compare the same eraser movement on identical strokes and leave room to try it.
    #[test]
    #[ignore]
    fn example_notebook_eraser_modes() {
        use crate::editor::{ERASER_MODES, eraser_mode_label};
        use kritzel_core::{eraser::EraserSession, model::Page};

        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "example-eraser-modes", "title": "Beispiel Radierer", "pages": [
                {"id": "p1", "w": 595, "h": 842, "tpl": "GRID"}
            ]
        }))
        .unwrap();
        let mut ed = Editor::new(KritzelFile::new(meta), None);
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!({
                "t":"x","id":"intro","x":48,"y":38,"size":16,"c":-16777216,
                "text":"Links das Ergebnis. Rechts kannst du die drei Radierer ausprobieren."
            }))
            .unwrap(),
        );
        for (index, mode) in ERASER_MODES.into_iter().enumerate() {
            let y = 130.0 + index as f64 * 105.0;
            let line = |suffix, x, y, color| {
                serde_json::from_value(serde_json::json!({
                    "t":"s","id":format!("{index}-{suffix}"),"pen":"BALLPOINT","c":color,
                    "w":3,"p":[x,y,0.5,x+170.0,y,0.5]
                }))
                .unwrap()
            };
            let page = Page {
                elements: vec![
                    line("cut", 50.0, y, -16777216),
                    line("nearby", 50.0, y + 14.0, -14265912),
                ],
                extra: Default::default(),
            };
            let mut eraser =
                EraserSession::new(page, mode, 10.0, format!("example-{index}")).unwrap();
            eraser.sample(135.0, y - 9.0).unwrap();
            ed.elements_mut().extend(eraser.into_page().elements);
            ed.elements_mut().push(line("try", 330.0, y, -16777216));
            ed.elements_mut()
                .push(line("try-nearby", 330.0, y + 14.0, -14265912));
            ed.elements_mut().push(
                serde_json::from_value(serde_json::json!({
                    "t":"x","id":format!("name-{index}"),"x":50,"y":y-33.0,
                    "size":14,"c":-16777216,"text":eraser_mode_label(mode)
                }))
                .unwrap(),
            );
        }
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!({
                "t":"x","id":"shape-intro","x":48,"y":418,"size":16,"c":-16777216,
                "text":"Gerade Formen: Beim Radieren soll die Lücke sofort sichtbar sein."
            }))
            .unwrap(),
        );
        for (id, y) in [("standard-shape", 515.0), ("precision-shape", 610.0)] {
            let shape = kritzel_core::shapes::shape_from_drag(
                "LINE",
                (50.0, y),
                (500.0, y),
                id,
                "BALLPOINT",
                -16777216,
                3.0,
            )
            .unwrap();
            ed.elements_mut().push(shape);
        }
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../claude/beispiele/radierer");
        std::fs::create_dir_all(&dir).unwrap();
        crate::host::save_notebook(&ed.file, &dir.join("Beispiel-Radierer.kritzel")).unwrap();
    }

    /// User request 2026-12-09: the repetitions of a sine are adjustable, for the next one and for a selected one.
    #[test]
    fn the_repetitions_of_a_sine_can_be_chosen_and_changed_afterwards() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        // The first choice selects the sine, choosing it again counts up (8 is followed by 1).
        ed.cycle_sine_again(ShapeChoice::Sine);
        assert_eq!(ed.sine_periods, 2);
        ed.shape_choice = ShapeChoice::Sine;
        ed.cycle_sine_again(ShapeChoice::Sine);
        assert_eq!(ed.sine_periods, 3);
        ed.sine_periods = 8;
        ed.cycle_sine_again(ShapeChoice::Sine);
        assert_eq!(ed.sine_periods, 1);
        ed.sine_periods = 4;
        ed.begin_shape(50.0, 50.0);
        ed.update_shape(450.0, 150.0);
        ed.finish_shape(450.0, 150.0);
        let sine = |ed: &Editor| match ed.elements().last() {
            Some(Element::Shape(s)) => s.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(kritzel_core::shapes::sine_periods(&sine(&ed)), Some(4));
        // Selected: one more repetition per press, one undo step each.
        ed.sel = vec![sine(&ed).id];
        ed.next_sine_periods();
        assert_eq!(kritzel_core::shapes::sine_periods(&sine(&ed)), Some(5));
        let frame = |s: &kritzel_core::model::Shape| (s.p[0], s.p[s.p.len() - 2]);
        assert_eq!(frame(&sine(&ed)), (50.0, 450.0));
        ed.do_undo();
        assert_eq!(kritzel_core::shapes::sine_periods(&sine(&ed)), Some(4));
    }

    #[test]
    fn the_elbow_and_the_freehand_arrow_become_curved_arrows() {
        for choice in [ShapeChoice::ElbowArrow, ShapeChoice::FreeArrow] {
            let mut ed = editor();
            ed.select_tool(Tool::Shape);
            ed.shape_choice = choice;
            ed.begin_shape(100.0, 100.0);
            for i in 1..=30 {
                let t = i as f64 / 30.0;
                ed.update_shape(100.0 + 200.0 * t, 100.0 + 80.0 * t + (t * 9.0).sin() * 3.0);
            }
            ed.finish_shape(300.0, 180.0);
            let Some(Element::Shape(s)) = ed.elements().last() else {
                panic!("{choice:?}: a shape");
            };
            assert_eq!(s.k, "CURVE_ARROW", "{choice:?}");
            let n = s.p.len();
            assert_eq!([s.p[0], s.p[1]], [100.0, 100.0]);
            assert_eq!([s.p[n - 2], s.p[n - 1]], [300.0, 180.0]);
        }
    }

    fn shape(editor: &Editor) -> &kritzel_core::model::Shape {
        let Element::Shape(shape) = &editor.elements()[0] else {
            panic!("expected shape")
        };
        shape
    }

    #[test]
    fn a_second_line_snaps_to_90_degrees_and_to_the_first_line() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Line;
        ed.zoom = 1.0;
        // First line horizontal.
        ed.begin_shape(0.0, 100.0);
        ed.finish_shape(200.0, 100.0);
        assert_eq!(shape(&ed).k, "LINE");
        // Second line from the middle of the first, almost vertically down (87.7°): becomes exactly vertical.
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Line;
        ed.begin_shape(100.0, 100.0);
        ed.update_shape(104.0, 180.0);
        let draft = ed.shape_draft.as_ref().unwrap();
        let snapped = draft.snapped.expect("eingerastet");
        assert!(
            (snapped[2] - snapped[0]).abs() < 1e-6,
            "senkrecht: {snapped:?}"
        );
        ed.finish_shape(104.0, 180.0);
        let Element::Shape(second) = &ed.elements()[1] else {
            panic!("zweite Linie")
        };
        assert!((second.p[2] - second.p[0]).abs() < 1e-6);
        // Rectangles far from edges are not touched.
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(10.0, 10.0);
        ed.update_shape(70.0, 60.0);
        assert!(ed.shape_draft.as_ref().unwrap().snapped.is_none());
        assert!(ed.snap_hint.is_none());
    }

    #[test]
    fn a_rectangle_corner_snaps_to_an_edge_and_reports_the_guide() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.zoom = 1.0;
        ed.begin_shape(100.0, 100.0);
        ed.finish_shape(200.0, 160.0);
        assert!(ed.snap_hint.is_none());
        // Second rectangle: right corner just next to the right edge (x = 200).
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(20.0, 20.0);
        ed.update_shape(204.0, 60.0);
        let snapped = ed
            .shape_draft
            .as_ref()
            .unwrap()
            .snapped
            .expect("eingerastet");
        assert_eq!((snapped[2], snapped[3]), (200.0, 60.0));
        assert_eq!(ed.snap_hint.unwrap().guide_x, Some(200.0));
        ed.finish_shape(204.0, 60.0);
        assert!(ed.snap_hint.is_none());
        let Element::Shape(second) = &ed.elements()[1] else {
            panic!("zweites Rechteck")
        };
        assert_eq!(second.p[2], 200.0);
    }

    #[test]
    fn triangle_and_ellipse_snap_their_frame_corner_without_squaring() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.zoom = 1.0;
        ed.begin_shape(100.0, 100.0);
        ed.finish_shape(200.0, 160.0);
        for choice in [ShapeChoice::Triangle, ShapeChoice::Ellipse] {
            ed.select_tool(Tool::Shape);
            ed.shape_choice = choice;
            ed.begin_shape(20.0, 20.0);
            ed.update_shape(197.0, 90.0);
            let draft = ed.shape_draft.as_ref().unwrap();
            let snapped = draft.snapped.expect("eingerastet");
            assert_eq!((snapped[2], snapped[3]), (200.0, 90.0));
            assert_eq!(ed.snap_hint.unwrap().guide_x, Some(200.0));
            // Far away from all edges: nothing.
            ed.update_shape(60.0, 70.0);
            assert!(ed.shape_draft.as_ref().unwrap().snapped.is_none());
            assert!(ed.snap_hint.is_none());
            ed.select_tool(Tool::Shape);
        }
    }

    #[test]
    fn snapping_can_be_switched_off_and_follows_radius_and_grid() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.zoom = 1.0;
        ed.begin_shape(100.0, 100.0);
        ed.finish_shape(200.0, 160.0);
        // Off: no snapping, no guide line, and no square or equal-size constraint either.
        ed.snap_enabled = false;
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(20.0, 20.0);
        ed.update_shape(204.0, 60.0);
        assert!(ed.shape_draft.as_ref().unwrap().snapped.is_none());
        assert!(ed.snap_hint.is_none());
        assert_eq!(ed.snap_radius_at(16.0), 0.0);
        ed.select_tool(Tool::Shape);
        // On, but tiny radius: 4 screen points no longer pull in at a distance of 4 points.
        ed.snap_enabled = true;
        ed.snap_radius = 4.0;
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(20.0, 20.0);
        ed.update_shape(204.0, 60.0);
        assert!(ed.shape_draft.as_ref().unwrap().snapped.is_none());
        ed.select_tool(Tool::Shape);
        // Grid 10: start and corner land on the grid.
        ed.snap_radius = 16.0;
        ed.snap_grid = 10.0;
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(23.0, 18.0);
        ed.update_shape(81.0, 118.0);
        let snapped = ed.shape_draft.as_ref().unwrap().snapped.expect("Raster");
        assert_eq!(snapped, [20.0, 20.0, 80.0, 120.0]);
    }

    #[test]
    fn the_parts_of_the_magnet_only_count_while_the_magnet_is_on() {
        let mut ed = editor();
        (ed.snap_enabled, ed.snap_angle, ed.snap_objects) = (true, true, true);
        ed.snap_grid = 0.0;
        assert!(ed.snap_angle_on() && ed.snap_objects_on() && !ed.snap_grid_on());
        ed.snap_angle = false;
        assert!(!ed.snap_angle_on() && ed.snap_objects_on());
        ed.snap_grid = kritzel_core::snap::GRID_LIKE_PAPER;
        assert!(ed.snap_grid_on());
        // Magnet off: nothing is in effect, whatever the parts are set to.
        ed.snap_enabled = false;
        ed.snap_angle = true;
        assert!(!ed.snap_angle_on() && !ed.snap_objects_on() && !ed.snap_grid_on());
    }

    #[test]
    fn objects_off_keeps_the_grid_but_drops_the_guide_lines() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.zoom = 1.0;
        ed.begin_shape(100.0, 100.0);
        ed.finish_shape(200.0, 160.0);
        ed.snap_objects = false;
        ed.snap_grid = 10.0;
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(20.0, 20.0);
        // Near the edge x = 200 (13 points away from the grid value 210): the grid wins, no guide line.
        ed.update_shape(213.0, 64.0);
        let snapped = ed.shape_draft.as_ref().unwrap().snapped.expect("Raster");
        assert_eq!((snapped[2], snapped[3]), (210.0, 60.0));
        assert!(ed.snap_hint.is_none());
        ed.select_tool(Tool::Shape);
        // Objects back on: the edge attracts again.
        ed.snap_objects = true;
        ed.shape_choice = ShapeChoice::Rect;
        ed.begin_shape(20.0, 20.0);
        ed.update_shape(204.0, 64.0);
        assert_eq!(ed.snap_hint.unwrap().guide_x, Some(200.0));
    }

    #[test]
    fn schematic_mode_needs_neither_the_magnet_nor_a_grid() {
        let mut ed = editor();
        ed.snap_enabled = false;
        ed.schematic_mode = false;
        assert_eq!(ed.snap_radius_at(16.0), 0.0);
        // Schematic mode alone brings the radius back (wires connect), without touching anything else.
        ed.schematic_mode = true;
        assert!(ed.snap_radius_at(16.0) > 0.0);
        assert!(!ed.snap_enabled);
        assert_eq!(ed.snap_grid, 0.0);
    }

    #[test]
    fn shape_preview_commits_once_with_style_and_undo_redo() {
        let mut ed = editor();
        ed.pen_color = 0xFFE5384D;
        ed.pen_w = 3.0;
        ed.select_tool(Tool::Shape);
        ed.begin_shape(80.0, 100.0);
        ed.update_shape(20.0, 40.0);
        assert!(ed.shape_draft.is_some());
        assert!(ed.elements().is_empty());
        assert!(!ed.dirty);
        assert!(ed.undo.is_empty());
        ed.finish_shape(10.0, 30.0);
        assert_eq!(shape(&ed).k, "RECT");
        assert_eq!(shape(&ed).p, vec![10.0, 30.0, 80.0, 100.0]);
        assert_eq!(shape(&ed).c, 0xFFE5384Du32 as i32 as i64);
        assert_eq!(shape(&ed).w, 3.0);
        assert!(ed.dirty);
        let committed = ed.elements().to_vec();
        ed.finish_shape(10.0, 30.0);
        assert_eq!(ed.elements(), committed);
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert!(ed.elements().is_empty());
        ed.do_redo();
        assert_eq!(ed.elements(), committed);
    }

    #[test]
    fn ellipse_and_triangle_use_archive_control_points() {
        for (choice, kind, points) in [
            (
                ShapeChoice::Ellipse,
                "ELLIPSE",
                vec![40.0, 60.0, 70.0, 60.0, 40.0, 100.0],
            ),
            (
                ShapeChoice::Triangle,
                "POLY",
                vec![40.0, 20.0, 70.0, 100.0, 10.0, 100.0],
            ),
        ] {
            let mut ed = editor();
            ed.select_tool(Tool::Shape);
            ed.shape_choice = choice;
            ed.begin_shape(70.0, 100.0);
            ed.finish_shape(10.0, 20.0);
            assert_eq!(shape(&ed).k, kind);
            assert_eq!(shape(&ed).p, points);
        }
    }

    #[test]
    fn arrows_keep_drag_direction_and_marker_style() {
        let mut ed = editor();
        ed.select_tool(Tool::Pen("HIGHLIGHTER"));
        ed.select_tool(Tool::Shape);
        ed.shape_choice = ShapeChoice::Arrow;
        ed.begin_shape(100.0, 90.0);
        ed.finish_shape(20.0, 10.0);
        assert_eq!(shape(&ed).k, "ARROW");
        // Exactly 45° (lines snap to 0/45/90°): same position up to rounding.
        let p = &shape(&ed).p;
        assert_eq!((p[0], p[1]), (100.0, 90.0));
        assert!(
            (p[2] - 20.0).abs() < 1e-9 && (p[3] - 10.0).abs() < 1e-9,
            "{p:?}"
        );
        assert_eq!(shape(&ed).pen, "HIGHLIGHTER");
        assert_eq!(shape(&ed).w, 14.0);
    }

    #[test]
    fn tiny_or_nonfinite_shape_gestures_leave_history_untouched() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        for (x, y) in [(11.0, 11.0), (f64::NAN, 90.0), (f64::INFINITY, 90.0)] {
            ed.begin_shape(10.0, 10.0);
            ed.finish_shape(x, y);
        }
        ed.shape_choice = ShapeChoice::Ellipse;
        ed.begin_shape(10.0, 10.0);
        ed.finish_shape(11.0, 100.0);
        assert!(ed.elements().is_empty());
        assert!(ed.undo.is_empty());
        assert!(!ed.dirty);
    }

    #[test]
    fn tool_and_page_changes_cancel_shape_drafts() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10.0, 10.0);
        ed.select_tool(Tool::Text);
        ed.finish_shape(100.0, 100.0);
        assert!(ed.elements().is_empty());
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10.0, 10.0);
        ed.go(1);
        ed.finish_shape(100.0, 100.0);
        assert!(ed.elements().is_empty());
        assert!(ed.file.pages["p1"].elements.is_empty());
    }

    #[test]
    fn all_shape_choices_roundtrip_through_core() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        for (choice, kind) in [
            (ShapeChoice::Line, "LINE"),
            (ShapeChoice::Arrow, "ARROW"),
            (ShapeChoice::DoubleArrow, "DOUBLE_ARROW"),
            (ShapeChoice::Rect, "RECT"),
            (ShapeChoice::Ellipse, "ELLIPSE"),
            (ShapeChoice::Triangle, "POLY"),
            (ShapeChoice::Diamond, "DIAMOND"),
            (ShapeChoice::Star, "STAR"),
            (ShapeChoice::Sine, "CURVE"),
        ] {
            ed.shape_choice = choice;
            ed.begin_shape(10.0, 20.0);
            ed.finish_shape(70.0, 100.0);
            let Element::Shape(shape) = ed.elements().last().unwrap() else {
                panic!("expected shape")
            };
            assert_eq!(shape.k, kind);
            assert!(shape.f.is_none());
        }
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert_eq!(reopened.pages["p1"].elements, ed.elements());
        let ids: std::collections::HashSet<_> =
            ed.elements().iter().filter_map(Element::id).collect();
        assert_eq!(ids.len(), 9);
    }

    #[test]
    fn page_change_commits_inline_text_on_original_page() {
        let mut ed = editor();
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Pending".into();
        ed.go(1);
        ed.finish_text();
        assert!(ed.text_edit.is_none());
        assert!(ed.elements().is_empty());
        let Element::Text(text) = &ed.file.pages["p1"].elements[0] else {
            panic!("expected text")
        };
        assert_eq!(text.text, "Pending");
        assert!(ed.dirty);
    }

    #[test]
    fn text_hit_testing_edits_topmost_text() {
        let mut ed = editor();
        for (id, text) in [("lower", "Below"), ("upper", "Above")] {
            ed.elements_mut().push(
                serde_json::from_value(serde_json::json!({
                    "t":"x", "id":id, "x":20, "y":30, "text":text, "size":16, "c":-16777216
                }))
                .unwrap(),
            );
        }
        ed.open_text(21.0, 31.0);
        assert_eq!(ed.text_edit.as_ref().unwrap().value.id, "upper");
        ed.text_edit.as_mut().unwrap().value.size = 40.0;
        ed.finish_text();
        let Element::Text(lower) = &ed.elements()[0] else {
            panic!("expected text")
        };
        let Element::Text(upper) = &ed.elements()[1] else {
            panic!("expected text")
        };
        assert_eq!(lower.size, 16.0);
        assert_eq!(upper.size, 40.0);
    }

    #[test]
    fn text_creation_roundtrips_through_core_and_undo_redo() {
        let mut ed = editor();
        ed.open_text(25.0, 35.0);
        let draft = ed.text_edit.as_mut().unwrap();
        draft.value.text = "Grüsse 👋\n  zweite Zeile  ".into();
        draft.value.size = 28.0;
        draft.value.c = 0xFF2F6BFFu32 as i32 as i64;
        ed.finish_text();
        let Element::Text(text) = &ed.elements()[0] else {
            panic!("expected text")
        };
        assert_eq!((text.x, text.y, text.size), (25.0, 35.0, 28.0));
        assert_eq!(text.text, "Grüsse 👋\n  zweite Zeile  ");
        assert_eq!(text.c, 0xFF2F6BFFu32 as i32 as i64);
        assert!(!text.id.is_empty());
        let committed = ed.elements().to_vec();
        let reopened = KritzelFile::read(&ed.file.write().unwrap()).unwrap();
        assert_eq!(reopened.pages["p1"].elements, committed);
        ed.do_undo();
        assert!(ed.elements().is_empty());
        ed.do_redo();
        assert_eq!(ed.elements(), committed);
        ed.open_text(300.0, 400.0);
        let draft = ed.text_edit.as_ref().unwrap();
        assert_eq!(draft.value.size, 28.0);
        assert_eq!(draft.value.c, 0xFF2F6BFFu32 as i32 as i64);
    }

    #[test]
    fn text_edit_preserves_identity_position_and_unknown_fields() {
        let mut ed = editor();
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!({
                "t":"x", "id":"old", "x":20, "y":30, "text":"Before", "size":16,
                "c":-16777216, "future":{"keep":true}
            }))
            .unwrap(),
        );
        ed.open_text(21.0, 31.0);
        let draft = ed.text_edit.as_mut().unwrap();
        assert_eq!(draft.value.text, "Before");
        draft.value.text = "After".into();
        ed.finish_text();
        assert_eq!(ed.elements().len(), 1);
        let Element::Text(text) = &ed.elements()[0] else {
            panic!("expected text")
        };
        assert_eq!(text.id, "old");
        assert_eq!((text.x, text.y), (20.0, 30.0));
        assert_eq!(text.text, "After");
        assert_eq!(text.extra["future"], serde_json::json!({"keep":true}));
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        let Element::Text(text) = &ed.elements()[0] else {
            panic!("expected text")
        };
        assert_eq!(text.text, "Before");
    }

    #[test]
    fn blank_and_unchanged_text_do_not_dirty_or_clear_redo() {
        let mut ed = editor();
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Saved".into();
        ed.finish_text();
        ed.do_undo();
        ed.dirty = false;
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "  \n  ".into();
        ed.finish_text();
        assert!(!ed.dirty);
        assert_eq!(ed.redo.len(), 1);
        ed.do_redo();
        ed.dirty = false;
        ed.open_text(21.0, 31.0);
        ed.finish_text();
        assert!(!ed.dirty);
    }

    #[test]
    fn blank_existing_text_deletes_and_can_be_restored() {
        let mut ed = editor();
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Saved".into();
        ed.finish_text();
        let saved = ed.elements().to_vec();
        ed.open_text(21.0, 31.0);
        ed.text_edit.as_mut().unwrap().value.text.clear();
        ed.finish_text();
        assert!(ed.elements().is_empty());
        ed.do_undo();
        assert_eq!(ed.elements(), saved);
    }

    /// Example notebook for snapping lines (to other lines, perpendicular, 90°):
    /// `cargo test -p kritzel-desktop --lib example_notebook_snapping -- --ignored`, stored under
    /// `claude/beispiele/linien-einrasten/`.
    #[test]
    #[ignore]
    fn example_notebook_snapping() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/linien-einrasten");
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-linien-einrasten",
            "title": "Beispiel: Linien einrasten",
            "folder": "",
            "pages": [{"id": "p1", "w": 842, "h": 595, "tpl": "GRID"}]
        }))
        .unwrap();
        let notebook = dir.join("Beispiel Linien einrasten.kritzel");
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook));
        let ink = -14540254;
        let text = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!(
                {"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink}
            ))
            .unwrap()
        };
        let line = |id: &str, a: (f64, f64), b: (f64, f64)| -> Element {
            kritzel_core::shapes::shape_from_drag("LINE", a, b, id, "BALLPOINT", ink, 2.5).unwrap()
        };
        let mut elements = vec![
            text("titel", "Linien einrasten", 30.0, 22.0, 22.0),
            text(
                "hinweis",
                "Werkzeug „Formen › Linie“. Ziehe eine Linie in die Nähe der grauen Linien: Enden rasten an Enden und Ecken ein,\nein Ende nahe an einer Linie hängt sich an, und ab einer Linie fast senkrecht wird der Winkel exakt 90°.\nAuch Parallelen zu berührten Linien rasten ein, ein freies Ende richtet sich an Kanten und Ecken von Formen aus (Führungslinie).
Rechtecke, Dreiecke, Ellipsen, Rauten und Sterne rasten beim Aufziehen und an ihren Griffen ein, verschobene Objekte an Kanten, Mitten und Ecken. Handschrift (Text unten) zieht nichts an.",
                30.0,
                56.0,
                11.0,
            ),
            // Exercise 1: perpendicular on a horizontal line.
            line("a-grund", (60.0, 260.0), (360.0, 260.0)),
            text(
                "a-text",
                "1  Von der Mitte der Linie nach oben ziehen: wird senkrecht (90°)",
                60.0,
                280.0,
                11.0,
            ),
            // Exercise 2: corner from two lines.
            line("b-eins", (460.0, 260.0), (460.0, 160.0)),
            text(
                "b-text",
                "2  Am Ende der Linie eine zweite ansetzen: Ende rastet ein, Richtung waagrecht",
                460.0,
                280.0,
                11.0,
            ),
            // Exercise 3: rectangle with a line at the edge.
            line("c-rahmen-o", (60.0, 400.0), (300.0, 400.0)),
            line("c-rahmen-u", (60.0, 480.0), (300.0, 480.0)),
            text(
                "c-text",
                "3  Eine Linie von oben nach unten zwischen die beiden: hängt an beiden an",
                60.0,
                500.0,
                11.0,
            ),
            // Exercise 4: draw out shapes via the frame or drag by the handle.
            kritzel_core::shapes::shape_from_drag(
                "RECT",
                (620.0, 120.0),
                (790.0, 190.0),
                "d-rahmen",
                "BALLPOINT",
                ink,
                2.5,
            )
            .unwrap(),
            text(
                "d-text",
                "4  Dreieck oder Ellipse neben dem Rechteck aufziehen: Kanten und Ecken rasten ein",
                520.0,
                205.0,
                11.0,
            ),
            // Exercise 5: moving.
            text(
                "e-text",
                "5  Ein Objekt (Form, Bild, Baustein) verschieben: richtet sich an Kanten, Mitten und Ecken der anderen aus",
                60.0,
                530.0,
                11.0,
            ),
        ];
        // Handwriting as a counter-check: curves where nothing may snap.
        let wave: Vec<f64> = (0..40)
            .flat_map(|i| {
                [
                    500.0 + i as f64 * 7.0,
                    430.0 + (i as f64 * 0.6).sin() * 18.0,
                    1.0,
                ]
            })
            .collect();
        elements.push(
            serde_json::from_value(serde_json::json!(
                {"t":"s","id":"schrift","pen":"BALLPOINT","c":ink,"w":2.0,"p":wave}
            ))
            .unwrap(),
        );
        elements.push(text(
            "schrift-text",
            "Handschrift: nichts rastet ein",
            500.0,
            480.0,
            11.0,
        ));
        ed.elements_mut().extend(elements);
        ed.dirty = true;
        ed.save().unwrap();
    }

    /// Example notebook with all math shapes and a linked Excel workbook with formulas:
    /// `cargo test --lib math_example_notebook -- --ignored`, stored under `claude/beispiele/mathe-formeln/`.
    #[test]
    #[ignore]
    fn math_example_notebook() {
        use kritzel_core::linked_table::xlsx;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../claude/beispiele/mathe-formeln");
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        // Calculation with formulas, entered in German as in Excel.
        let mut book = xlsx::Xlsx::parse(&xlsx::blank(4, 7), None).unwrap();
        let rows = [
            ["Artikel", "Menge", "Preis", "Betrag"],
            ["Hefte", "3", "2,5", "=B2*C2"],
            ["Stifte", "4", "1,2", "=B3*C3"],
            ["Lineal", "1", "3,9", "=B4*C4"],
            ["Total", "=SUMME(B2:B4)", "", "=SUMME(D2:D4)"],
            ["Mit 8,1 % MwSt", "", "", "=D5*(1+8,1%)"],
            ["Wurzel, Hoch", "", "", "=POTENZ(WURZEL(B5);2)+C2^2"],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                book.set_cell(r, c, text);
            }
        }
        let xlsx_path = dir.join("Rechnung.xlsx");
        let xlsx_bytes = book.write().unwrap();
        std::fs::write(&xlsx_path, &xlsx_bytes).unwrap();

        let meta: DocMeta = serde_json::from_value(serde_json::json!({
            "id": "beispiel-mathe-formeln",
            "title": "Beispiel: Mathe-Formen und Excel-Formeln",
            "folder": "",
            "pages": [{"id": "p1", "w": 842, "h": 595, "tpl": "GRID"}]
        }))
        .unwrap();
        let notebook = dir.join("Beispiel Mathe-Formen und Formeln.kritzel");
        let mut ed = Editor::new(KritzelFile::new(meta), Some(notebook.clone()));
        let ink = -14540254;
        let text = |id: &str, text: &str, x: f64, y: f64, size: f64| -> Element {
            serde_json::from_value(serde_json::json!(
                {"t":"x","id":id,"text":text,"x":x,"y":y,"size":size,"c":ink}
            ))
            .unwrap()
        };
        let mut elements = vec![
            text("titel", "Mathe-Formen und Excel-Formeln", 30.0, 22.0, 22.0),
            text(
                "hinweis",
                "Formen › Mathe: Rahmen ziehen. Oder Σ, ∫, √ von Hand zeichnen und den Stift kurz ruhig halten.\nDie Tabelle rechnet selbst: Menge oder Preis ändern, Betrag und Total folgen (=SUMME(B2:B4) oder =SUM(B2:B4)).",
                30.0,
                56.0,
                11.0,
            ),
        ];
        for (i, (kind, name)) in kritzel_core::geom::MATH_KINDS.iter().enumerate() {
            let (col, row) = (i % 3, i / 3);
            let (x, y) = (40.0 + col as f64 * 120.0, 120.0 + row as f64 * 115.0);
            let mut shape = kritzel_core::shapes::shape_from_drag(
                kind,
                (x, y),
                (x + 70.0, y + 90.0),
                &format!("mathe-{i}"),
                "BALLPOINT",
                ink,
                2.0,
            )
            .unwrap();
            shape.set_id(format!("mathe-{i}"));
            elements.push(shape);
            elements.push(text(&format!("name-{i}"), name, x, y + 100.0, 11.0));
        }
        ed.elements_mut().extend(elements);
        ed.import_table(crate::host::PickedFile {
            name: "Rechnung.xlsx".into(),
            bytes: xlsx_bytes,
            path: Some(xlsx_path),
        })
        .unwrap();
        let table = ed.sel[0].clone();
        if let Some(Element::Image(image)) = ed
            .elements_mut()
            .iter_mut()
            .find(|e| e.id() == Some(&table))
        {
            (image.x, image.y) = (440.0, 120.0);
        }
        ed.sel.clear();
        ed.dirty = true;
        ed.save().unwrap();
        // The workbook computes correctly: (3·2,5 + 4·1,2 + 3,9) = 16,2.
        let again =
            xlsx::Xlsx::parse(&std::fs::read(dir.join("Rechnung.xlsx")).unwrap(), None).unwrap();
        assert_eq!(again.cell(4, 3), "16,2");
        assert_eq!(again.cell(4, 1), "8");
        assert_eq!(again.cell(5, 3), "17,5122", "16,2 · 1,081");
        assert_eq!(again.cell(6, 3), "14,25", "√8² + 2,5²");
        eprintln!("Beispielheft: {}", notebook.display());
    }

    #[test]
    fn popup_previews_use_theme_ink_in_light_and_dark_modes() {
        fn check_paths(shape: &egui::Shape, color: Color32) -> usize {
            match shape {
                egui::Shape::Vec(shapes) => {
                    shapes.iter().map(|shape| check_paths(shape, color)).sum()
                }
                // Filled areas (set math signs) have no stroke.
                egui::Shape::Path(path) if path.stroke.width > 0.0 => {
                    assert_eq!(path.stroke.color, egui::epaint::ColorMode::Solid(color));
                    1
                }
                egui::Shape::Path(path) => {
                    assert_eq!(path.fill, color);
                    0
                }
                egui::Shape::Mesh(mesh) => {
                    assert!(mesh.vertices.iter().any(|v| v.color == color));
                    1
                }
                _ => 0,
            }
        }
        for theme in [Theme::LIGHT, Theme::DARK] {
            let mut ed = editor();
            ed.shape_menu = true;
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            theme.apply(&ctx);
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
            // Popups perform an initial invisible sizing pass.
            for frame in 0..3 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(800.0, 800.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        let response = ui.interact(
                            Rect::from_min_size(egui::pos2(16.0, 16.0), vec2(44.0, 44.0)),
                            ui.scope_id().with("shape-preview-test"),
                            Sense::click(),
                        );
                        ed.shape_popup(&response, &theme);
                    },
                );
                output.textures_delta.clear();
                if frame == 2 {
                    let mut meshes: Vec<_> = output
                        .shapes
                        .iter()
                        .map(|shape| check_paths(&shape.shape, theme.ink))
                        .filter(|&count| count != 0)
                        .collect();
                    meshes.sort_unstable();
                    // 11 basic shapes (7 single-part + 3 two-part arrows + 1 three-part double arrow)
                    // plus the 16 mesh-based math/symbol tiles (the remaining pure-fill tiles are checked as Path).
                    let mut expected = vec![1; 7 + 16];
                    expected.extend([2, 2, 2, 3]);
                    assert_eq!(meshes, expected);
                }
            }
        }
    }

    #[test]
    fn keyboard_undo_and_both_redo_shortcuts_restore_created_elements() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10.0, 20.0);
        ed.finish_shape(70.0, 100.0);
        let saved = ed.elements().to_vec();
        let ctx = egui::Context::default();
        for (key, modifiers, count) in [
            (egui::Key::Z, egui::Modifiers::COMMAND, 0),
            (
                egui::Key::Z,
                egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                1,
            ),
            (egui::Key::Z, egui::Modifiers::COMMAND, 0),
            (egui::Key::Y, egui::Modifiers::COMMAND, 1),
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ui| {
                    ed.shortcuts(ui.ctx());
                },
            );
            output.textures_delta.clear();
            assert_eq!(ed.elements().len(), count);
            if count == 1 {
                assert_eq!(ed.elements(), saved);
            }
        }
    }

    /// User report 2026-12-15: Escape left the notebook for the library. It now leaves what is going on: first the
    /// selection, then a tool other than a pen goes back to the pen; with the pen it does nothing.
    #[test]
    fn escape_leaves_the_selection_then_the_tool_but_never_the_notebook() {
        let mut ed = editor();
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Saved".into();
        ed.finish_text();
        ed.select_tool(Tool::Pen("FOUNTAIN"));
        ed.select_tool(Tool::Eraser);
        ed.sel = vec![ed.elements()[0].id().unwrap().to_string()];
        let ctx = egui::Context::default();
        let escape = |ed: &mut Editor| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ui| ed.shortcuts(ui.ctx()),
            );
            output.textures_delta.clear();
        };
        escape(&mut ed);
        assert!(ed.sel.is_empty(), "first the selection");
        assert!(ed.tool == Tool::Eraser, "the tool stays for now");
        escape(&mut ed);
        assert!(
            ed.tool == Tool::Pen("FOUNTAIN"),
            "back to the pen it came from"
        );
        escape(&mut ed);
        assert!(
            ed.tool == Tool::Pen("FOUNTAIN"),
            "with the pen nothing happens"
        );
        assert_eq!(ed.elements().len(), 1);
    }

    #[test]
    fn inline_shortcuts_do_not_delete_selection_or_leave_editor() {
        let mut ed = editor();
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Saved".into();
        ed.finish_text();
        ed.sel = vec![ed.elements()[0].id().unwrap().to_string()];
        ed.open_text(21.0, 31.0);
        ed.fit_pending = false;
        let ctx = eframe::egui::Context::default();
        for key in [
            eframe::egui::Key::Backspace,
            eframe::egui::Key::Num0,
            eframe::egui::Key::Escape,
        ] {
            let mut output = ctx.run_ui(
                eframe::egui::RawInput {
                    events: vec![eframe::egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: eframe::egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ui| {
                    ed.shortcuts(ui.ctx());
                },
            );
            output.textures_delta.clear();
            assert_eq!(ed.elements().len(), 1);
            assert!(!ed.fit_pending);
        }
        assert!(ed.text_edit.is_none());
    }

    fn canvas_frame(
        ed: &mut Editor,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        samples: Vec<crate::pen::Sample>,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                ed.shortcuts(ui.ctx());
                ed.canvas(
                    ui,
                    &Theme::LIGHT,
                    &crate::pen::PenFrame {
                        samples: samples.clone(),
                        near: false,
                    },
                    false,
                    true,
                );
            },
        );
        output.textures_delta.clear();
        output
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn inline_editor_tracks_page_transform_and_accepts_typing_without_global_shortcuts() {
        let mut ed = editor();
        ed.select_tool(Tool::Text);
        ed.fit_pending = false;
        ed.zoom = 2.0;
        ed.offset = vec2(10.0, 20.0);
        ed.open_text(25.0, 35.0);
        let ctx = egui::Context::default();
        canvas_frame(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(
            ed.text_edit.as_ref().unwrap().screen_rect.unwrap().min,
            egui::pos2(60.0, 90.0)
        );
        canvas_frame(
            &mut ed,
            &ctx,
            vec![egui::Event::Paste("Hallo".into())],
            vec![],
        );
        canvas_frame(
            &mut ed,
            &ctx,
            vec![key(egui::Key::Num0), egui::Event::Text("0".into())],
            vec![],
        );
        assert_eq!(ed.text_edit.as_ref().unwrap().value.text, "Hallo0");
        canvas_frame(&mut ed, &ctx, vec![key(egui::Key::Backspace)], vec![]);
        assert_eq!(ed.text_edit.as_ref().unwrap().value.text, "Hallo");
        assert!(!ed.fit_pending);
        assert!(ed.elements().is_empty());
        ed.zoom = 1.0;
        ed.offset = vec2(30.0, 40.0);
        canvas_frame(&mut ed, &ctx, vec![], vec![]);
        assert_eq!(
            ed.text_edit.as_ref().unwrap().screen_rect.unwrap().min,
            egui::pos2(55.0, 75.0)
        );
        canvas_frame(&mut ed, &ctx, vec![key(egui::Key::Escape)], vec![]);
        assert!(ed.text_edit.is_none());
        let Element::Text(text) = &ed.elements()[0] else {
            panic!("expected text")
        };
        assert_eq!(text.text, "Hallo");
        assert_eq!((text.x, text.y), (25.0, 35.0));
        assert_eq!(ed.undo.len(), 1);
    }

    #[test]
    fn tapping_inside_inline_field_keeps_editing_and_outside_commits_before_next_text() {
        let mut ed = editor();
        ed.select_tool(Tool::Text);
        ed.fit_pending = false;
        ed.open_text(25.0, 35.0);
        let ctx = egui::Context::default();
        canvas_frame(&mut ed, &ctx, vec![], vec![]);
        ed.text_edit.as_mut().unwrap().value.text = "First".into();
        let sample = |phase, x, y| crate::pen::Sample {
            time_ms: None,
            captured_at: Some(web_time::Instant::now()),
            src: crate::pen::Source::Stift,
            phase,
            pos: egui::pos2(x, y),
            pressure: 0.5,
        };
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![
                sample(crate::pen::Phase::Down, 26.0, 36.0),
                sample(crate::pen::Phase::Up, 26.0, 36.0),
            ],
        );
        assert!(ed.elements().is_empty());
        assert_eq!(ed.text_edit.as_ref().unwrap().value.text, "First");
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![sample(crate::pen::Phase::Down, 300.0, 300.0)],
        );
        assert!(ed.elements().is_empty());
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![sample(crate::pen::Phase::Up, 300.0, 300.0)],
        );
        let Element::Text(text) = &ed.elements()[0] else {
            panic!("expected text")
        };
        assert_eq!(text.text, "First");
        assert_eq!(
            (
                ed.text_edit.as_ref().unwrap().value.x,
                ed.text_edit.as_ref().unwrap().value.y
            ),
            (300.0, 300.0)
        );
        assert!(ed.text_edit.as_ref().unwrap().value.text.is_empty());
    }

    #[test]
    fn changing_tool_finishes_inline_text_as_one_undo_step() {
        let mut ed = editor();
        ed.select_tool(Tool::Text);
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Saved on tool switch".into();
        ed.select_tool(Tool::Pen("FOUNTAIN"));
        assert!(ed.text_edit.is_none());
        assert_eq!(ed.elements().len(), 1);
        ed.do_undo();
        assert!(ed.elements().is_empty());
    }

    #[test]
    fn save_finishes_and_persists_inline_text() {
        let mut ed = editor();
        let path = std::env::temp_dir().join(format!(
            "kritzel-inline-{}-{}.kritzel",
            std::process::id(),
            crate::library::now_ms()
        ));
        ed.path = Some(path.clone());
        ed.open_text(20.0, 30.0);
        ed.text_edit.as_mut().unwrap().value.text = "Saved while editing".into();
        ed.save().unwrap();
        let reopened = KritzelFile::read(&crate::host::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_file(path).unwrap();
        let Element::Text(text) = &reopened.pages["p1"].elements[0] else {
            panic!("expected text")
        };
        assert_eq!(text.text, "Saved while editing");
        assert!(!ed.dirty);
        assert!(ed.text_edit.is_none());
    }

    #[test]
    fn undo_delete_redo_does_not_lose_the_shape() {
        let mut ed = editor();
        ed.select_tool(Tool::Shape);
        ed.begin_shape(10.0, 20.0);
        ed.finish_shape(70.0, 100.0);
        let saved = ed.elements().to_vec();
        ed.do_undo();
        assert!(ed.sel.is_empty());
        ed.delete_sel();
        ed.do_redo();
        assert_eq!(ed.elements(), saved);
        assert!(ed.sel.is_empty());
        ed.do_undo();
        ed.sel = vec!["missing-id".into()];
        ed.dirty = false;
        ed.delete_sel();
        assert!(!ed.dirty);
        ed.do_redo();
        assert_eq!(ed.elements(), saved);
    }

    #[test]
    fn wide_pages_scale_stored_text_and_shape_width_but_not_toolbar_values() {
        let mut ed = editor();
        ed.file.meta.pages[0].w = 1684.0;
        ed.file.meta.pages[0].h = 2382.0;
        ed.select_tool(Tool::Text);
        ed.open_text(20.0, 30.0);
        assert_eq!(ed.text_edit.as_ref().unwrap().value.size, 32.0);
        assert_eq!(ed.width(), 16.0);
        ed.text_edit.as_mut().unwrap().value.text = "Scaled".into();
        ed.finish_text();
        assert_eq!(ed.text_size, 16.0);
        ed.select_tool(Tool::Shape);
        ed.begin_shape(50.0, 50.0);
        ed.finish_shape(100.0, 150.0);
        let Element::Shape(shape) = &ed.elements()[1] else {
            panic!("expected shape")
        };
        assert_eq!(shape.w, 4.0);
        assert_eq!(ed.width(), 2.0);
        // Height alone does not scale styles: Android uses width / 842, floored at 1.
        ed.go(1);
        ed.file.meta.pages[1].h = 3000.0;
        ed.select_tool(Tool::Text);
        ed.open_text(20.0, 30.0);
        assert_eq!(ed.text_edit.as_ref().unwrap().value.size, 16.0);
    }

    #[test]
    fn touch_release_with_pointer_gone_commits_shape_and_text_tap() {
        for tool in [Tool::Shape, Tool::Text] {
            let mut ed = editor();
            ed.select_tool(tool);
            ed.fit_pending = false;
            let ctx = egui::Context::default();
            let sample = |phase, pos| crate::pen::Sample {
                time_ms: None,
                captured_at: Some(web_time::Instant::now()),
                src: crate::pen::Source::Stift,
                phase,
                pos,
                pressure: 0.5,
            };
            canvas_frame(
                &mut ed,
                &ctx,
                vec![],
                vec![sample(crate::pen::Phase::Down, egui::pos2(25.0, 35.0))],
            );
            let pos = if tool == Tool::Shape {
                egui::pos2(100.0, 110.0)
            } else {
                egui::pos2(26.0, 36.0)
            };
            // egui-winit also produces PointerGone on a normal lift-off of the Windows pen.
            canvas_frame(
                &mut ed,
                &ctx,
                vec![
                    egui::Event::Touch {
                        device_id: egui::TouchDeviceId(1),
                        id: egui::TouchId(1),
                        phase: egui::TouchPhase::End,
                        pos,
                        force: Some(0.0),
                    },
                    egui::Event::PointerGone,
                ],
                vec![sample(crate::pen::Phase::Up, pos)],
            );
            if tool == Tool::Shape {
                assert_eq!(ed.elements().len(), 1);
            } else {
                assert!(ed.text_edit.is_some());
            }
        }
    }

    #[test]
    fn text_tool_waits_for_tap_release_and_ignores_drag_or_cancel() {
        let sample = |phase, x, y| crate::pen::Sample {
            time_ms: None,
            captured_at: Some(web_time::Instant::now()),
            src: crate::pen::Source::Stift,
            phase,
            pos: egui::pos2(x, y),
            pressure: 0.5,
        };
        let mut ed = editor();
        ed.select_tool(Tool::Text);
        ed.fit_pending = false;
        let ctx = egui::Context::default();
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![sample(crate::pen::Phase::Down, 25.0, 35.0)],
        );
        assert!(ed.text_edit.is_none());
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![
                sample(crate::pen::Phase::Move, 100.0, 100.0),
                sample(crate::pen::Phase::Up, 25.0, 35.0),
            ],
        );
        assert!(ed.text_edit.is_none());
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![sample(crate::pen::Phase::Down, 25.0, 35.0)],
        );
        canvas_frame(
            &mut ed,
            &ctx,
            vec![egui::Event::PointerGone],
            vec![sample(crate::pen::Phase::Cancel, 25.0, 35.0)],
        );
        assert!(ed.text_edit.is_none());
        canvas_frame(
            &mut ed,
            &ctx,
            vec![],
            vec![
                sample(crate::pen::Phase::Down, 25.0, 35.0),
                sample(crate::pen::Phase::Up, 26.0, 36.0),
            ],
        );
        let draft = ed.text_edit.as_ref().unwrap();
        assert_eq!((draft.value.x, draft.value.y), (26.0, 36.0));
        assert!(ed.elements().is_empty());
    }

    #[test]
    fn rendering_options_preserves_imported_text_size_above_slider_range() {
        let mut ed = editor();
        ed.select_tool(Tool::Text);
        ed.elements_mut().push(
            serde_json::from_value(serde_json::json!({
                "t":"x", "id":"large", "x":20, "y":30, "text":"Large", "size":128, "c":4278190080u64
            }))
            .unwrap(),
        );
        let saved = ed.elements().to_vec();
        ed.open_text(21.0, 31.0);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ed.text_style_controls(ui, &Theme::LIGHT);
        });
        output.textures_delta.clear();
        assert_eq!(ed.text_edit.as_ref().unwrap().value.size, 128.0);
        ed.finish_text();
        assert_eq!(ed.elements(), saved);
        assert!(!ed.dirty);
        assert!(ed.undo.is_empty());
    }

    #[test]
    fn core_eraser_commits_one_undo_step_and_cancel_restores_the_original() {
        let mut ed = editor();
        for (id, y) in [("one", 30), ("two", 80)] {
            ed.elements_mut().push(serde_json::from_value(serde_json::json!({"t":"s","id":id,"pen":"BALLPOINT","c":-1,"w":2,"p":[10,y,0.5,100,y,0.5]})).unwrap());
        }
        let original = ed.elements().to_vec();
        ed.erase_at(50., 30.);
        ed.erase_at(50., 80.);
        assert!(ed.elements().is_empty());
        assert_eq!(ed.file.pages["p1"].elements, original);
        assert!(ed.undo.is_empty());
        ed.finish_erase();
        assert!(ed.elements().is_empty());
        assert_eq!(ed.undo.len(), 1);
        ed.do_undo();
        assert_eq!(ed.elements(), original);
        ed.do_redo();
        assert!(ed.elements().is_empty());
        ed.do_undo();
        ed.erase_at(50., 30.);
        ed.erase_session = None;
        assert_eq!(ed.elements(), original);
    }

    #[test]
    fn partial_erasers_use_core_fragments_and_protect_images() {
        use kritzel_core::eraser::EraserMode;
        for mode in [EraserMode::Pixel, EraserMode::Standard] {
            let mut ed = editor();
            ed.eraser_mode = mode;
            ed.eraser_radius = 4.0;
            for value in [
                serde_json::json!({"t":"s","id":"s","pen":"BALLPOINT","c":-1,"w":2,"p":[0,30,0.2,100,30,0.8]}),
                serde_json::json!({"t":"i","id":"i","file":"a","x":0,"y":0,"w":100,"h":100}),
            ] {
                ed.elements_mut()
                    .push(serde_json::from_value(value).unwrap());
            }
            ed.erase_at(50., 30.);
            ed.finish_erase();
            assert_eq!(ed.elements().len(), 3);
            assert!(ed.elements().iter().any(|e| e.id() == Some("i")));
            ed.do_undo();
            assert_eq!(ed.elements().len(), 2);
        }
    }

    #[test]
    fn open_bool_popups_block_canvas_and_shape_toggles_back_to_pen() {
        let ctx = egui::Context::default();
        let mut ed = editor();
        ed.select_tool(Tool::Pen("BALLPOINT"));
        assert!(!ed.has_open_popup(&ctx));
        ed.shape_menu = true;
        assert!(ed.has_open_popup(&ctx));
        ed.shape_menu = false;
        ed.extra_pen_menu = true;
        assert!(ed.has_open_popup(&ctx));
        ed.extra_pen_menu = false;
        ed.toggle_tool(Tool::Shape);
        assert!(ed.tool == Tool::Shape);
        ed.toggle_tool(Tool::Shape);
        assert!(ed.tool == Tool::Pen("BALLPOINT"));
    }

    #[test]
    fn the_timer_follows_pause_resume_and_stop_from_the_to_do_app() {
        let mut ed = editor();
        ed.start_focus_timer(FocusPhase::Focus, Some(25));
        let running = |ed: &Editor| ed.focus_timer.as_ref().map(|t| t.cycle.running);
        assert_eq!(running(&ed), Some(true));
        ed.apply_remote_timer_state(tp::TimerState::Paused);
        assert_eq!(running(&ed), Some(false));
        ed.apply_remote_timer_state(tp::TimerState::Paused);
        assert_eq!(
            running(&ed),
            Some(false),
            "a repeated command changes nothing"
        );
        ed.apply_remote_timer_state(tp::TimerState::Running);
        assert_eq!(running(&ed), Some(true));
        ed.apply_remote_timer_state(tp::TimerState::Stopped);
        assert!(ed.focus_timer.is_none());
        ed.apply_remote_timer_state(tp::TimerState::Running);
        assert!(ed.focus_timer.is_none(), "no timer, nothing to resume");
    }
    #[test]
    fn focus_timer_counts_down_pauses_and_finishes_cleanly() {
        use kritzel_core::focus_cycle::Config;
        let config = Config {
            focus_minutes: 1,
            ..Config::default()
        };
        let mut t = FocusTimer {
            cycle: Cycle::start_phase(config, FocusPhase::Focus, 1),
            task: None,
            last_tick: web_time::Instant::now(),
        };
        assert_eq!(t.cycle.formatted(), "01:00");
        let t0 = t.last_tick;
        assert!(t.tick_at(t0 + std::time::Duration::from_secs(25)).is_none());
        assert_eq!(t.cycle.formatted(), "00:35");
        t.cycle.pause();
        assert!(
            t.tick_at(t0 + std::time::Duration::from_secs(100))
                .is_none()
        );
        assert_eq!(t.cycle.formatted(), "00:35");
        t.cycle.resume();
        let end = t
            .tick_at(t.last_tick + std::time::Duration::from_secs(40))
            .expect("the phase ends");
        assert!(end.completed);
        assert_eq!(end.next, FocusPhase::ShortBreak);
        assert!(t.cycle.waiting && !t.cycle.running);
        assert_eq!(t.cycle.formatted(), "05:00");
    }
}
