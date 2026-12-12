//! Change view inside a notebook (user wish 2026-12-13): an earlier version from the Git history or a conflict
//! copy shows on its pages what changed. New elements glow green, changed ones amber with their earlier shape as a
//! ghost, removed ones are red ghosts. A floating bar steps through the versions (‹ ›), jumps from change to change
//! (one step = nearby marks together) and offers the action of the view. In a conflict, a tap on something from the
//! other version leaves it out (and a second tap takes it again).
//!
//! The diff comes from `kritzel_core::changes`; the app owns the versions (`versions_ui.rs`). Nothing here runs
//! while no change view is open.
use super::*;
use kritzel_core::changes::{Changes, Cluster, Kind};
use std::collections::HashSet;

/// What the bar of the change view asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeStep {
    Older,
    Newer,
    Primary,
    Secondary,
    Close,
}

/// Highlights and bar of an open change view.
pub struct ChangeMarks {
    changes: Changes,
    clusters: Vec<Cluster>,
    focus: Option<usize>,
    focus_since: Option<web_time::Instant>,
    reveal: bool,
    /// Bar: when the shown version was saved, and its description.
    pub when: String,
    pub subject: String,
    pub older: bool,
    pub newer: bool,
    /// The bar is waiting for the next version.
    pub loading: bool,
    pub primary: Option<&'static str>,
    pub secondary: Option<&'static str>,
    /// Conflict: green marks come from the other version and can be left out by a tap.
    pub conflict: bool,
    /// Elements both versions changed (page, ID of the copy's twin): amber, "doppelt".
    pub twins: HashSet<(String, String)>,
    /// Elements of the other version left out (page, ID).
    pub rejected: HashSet<(String, String)>,
    bar: Option<Rect>,
}

const GREEN: Color32 = Color32::from_rgb(0x1F, 0xA2, 0x5E);
const AMBER: Color32 = Color32::from_rgb(0xE3, 0x9B, 0x16);
const RED: Color32 = Color32::from_rgb(0xDE, 0x46, 0x3C);

impl ChangeMarks {
    pub fn new(changes: Changes) -> Self {
        let clusters = changes.clusters();
        Self {
            focus: (!clusters.is_empty()).then_some(0),
            focus_since: None,
            reveal: !clusters.is_empty(),
            changes,
            clusters,
            when: String::new(),
            subject: String::new(),
            older: false,
            newer: false,
            loading: false,
            primary: None,
            secondary: None,
            conflict: false,
            twins: HashSet::new(),
            rejected: HashSet::new(),
            bar: None,
        }
    }

    fn color(&self, page: &str, id: &str, kind: Kind) -> Color32 {
        match kind {
            Kind::Added if self.twins.contains(&(page.to_string(), id.to_string())) => AMBER,
            Kind::Added => GREEN,
            Kind::Changed => AMBER,
            Kind::Removed => RED,
        }
    }
}

/// Points of an ink element (strokes and drawn shapes), for its ghost.
fn ghost_points(e: &Element) -> Option<(&[f64], f64)> {
    match e {
        Element::Stroke(s) => Some((&s.p, s.w)),
        _ => None,
    }
}

impl Editor {
    /// Shows `marks` on this (read-only) notebook and jumps to the first change.
    pub fn show_changes(&mut self, marks: ChangeMarks) {
        self.set_read_only(true);
        let first = marks.focus;
        self.changes = Some(Box::new(marks));
        if let Some(i) = first {
            self.focus_change(i);
        }
    }

    pub fn change_marks(&self) -> Option<&ChangeMarks> {
        self.changes.as_deref()
    }

    pub fn change_marks_mut(&mut self) -> Option<&mut ChangeMarks> {
        self.changes.as_deref_mut()
    }

    /// Goes to change cluster `i` (its page, then centered).
    fn focus_change(&mut self, i: usize) {
        let Some(marks) = self.changes.as_deref_mut() else {
            return;
        };
        let Some(cluster) = marks.clusters.get(i) else {
            return;
        };
        marks.focus = Some(i);
        marks.focus_since = Some(web_time::Instant::now());
        marks.reveal = true;
        let page = cluster.page.clone();
        if let Some(index) = self.file.meta.pages.iter().position(|p| p.id == page)
            && index != self.page
        {
            self.go_aligned(index, scroll::Align::Top);
        }
    }

    /// Centers the focused cluster once its page shows.
    fn reveal_change(&mut self, canvas: Rect) {
        let Some(marks) = self.changes.as_deref() else {
            return;
        };
        let Some(cluster) = marks.focus.and_then(|i| marks.clusters.get(i)) else {
            return;
        };
        if !marks.reveal || self.fit_pending || self.page_ref().id != cluster.page {
            return;
        }
        let (cx, cy) = cluster.bounds.center();
        let at = self.view(canvas).to_screen(cx as f32, cy as f32);
        let target = pos2(canvas.center().x, canvas.top() + canvas.height() * 0.42);
        self.offset += target - at;
        self.scroll_clamp(canvas);
        if let Some(marks) = self.changes.as_deref_mut() {
            marks.reveal = false;
        }
    }

    /// Draws the marks on the visible pages (after the ink).
    pub(super) fn paint_changes(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        view: View,
    ) {
        if self.changes.is_none() {
            return;
        }
        self.reveal_change(rect);
        // The reveal may have moved the view since the ink was drawn: only then use the new one.
        let view = if self.fit_pending {
            view
        } else {
            self.view(rect)
        };
        let paper = self.paper_shown(Color32::WHITE);
        let Some(marks) = self.changes.as_deref() else {
            return;
        };
        for (index, page_view) in self.drawn_pages(rect, view, 0.0) {
            let Some(page) = self.file.meta.pages.get(index) else {
                continue;
            };
            let z = page_view.zoom;
            let screen = |b: kritzel_core::geom::Bounds, pad: f32| {
                Rect::from_min_max(
                    page_view.to_screen(b.l as f32, b.t as f32),
                    page_view.to_screen(b.r as f32, b.b as f32),
                )
                .expand(pad)
            };
            for (_, mark) in marks.changes.on_page(&page.id) {
                let Some(b) = mark.bounds else { continue };
                let color = marks.color(&mark.page, &mark.id, mark.kind);
                let key = (mark.page.clone(), mark.id.clone());
                let rejected = marks.rejected.contains(&key);
                let r = screen(b, 5.0);
                // The ghost of the earlier state: the stroke itself, thin and faded.
                if let Some((points, width)) = mark.before.as_ref().and_then(ghost_points) {
                    let pts: Vec<Pos2> = points
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|q| page_view.to_screen(q[0] as f32, q[1] as f32))
                        .collect();
                    let w = (width as f32 * z).clamp(1.0, 6.0);
                    let alpha = if mark.kind == Kind::Removed {
                        0.55
                    } else {
                        0.4
                    };
                    if mark.kind == Kind::Removed {
                        painter.add(Shape::line(
                            pts,
                            Stroke::new(w, color.gamma_multiply(alpha)),
                        ));
                    } else {
                        painter.extend(Shape::dashed_line(
                            &pts,
                            Stroke::new(w.min(2.5), color.gamma_multiply(alpha)),
                            5.0,
                            4.0,
                        ));
                    }
                }
                let radius = CornerRadius::same(7);
                if rejected {
                    // Left out: the paper covers it, a dashed red outline says where it was.
                    painter.rect_filled(r, radius, paper.gamma_multiply(0.86));
                    painter.extend(Shape::dashed_line(
                        &[
                            r.left_top(),
                            r.right_top(),
                            r.right_bottom(),
                            r.left_bottom(),
                            r.left_top(),
                        ],
                        Stroke::new(1.5, RED),
                        6.0,
                        4.0,
                    ));
                } else if mark.kind == Kind::Removed {
                    painter.extend(Shape::dashed_line(
                        &[
                            r.left_top(),
                            r.right_top(),
                            r.right_bottom(),
                            r.left_bottom(),
                            r.left_top(),
                        ],
                        Stroke::new(1.2, color.gamma_multiply(0.7)),
                        5.0,
                        4.0,
                    ));
                } else {
                    painter.rect_filled(r, radius, color.gamma_multiply(0.10));
                    painter.rect_stroke(
                        r,
                        radius,
                        Stroke::new(1.5, color.gamma_multiply(0.85)),
                        egui::StrokeKind::Outside,
                    );
                }
                // Badge at the corner: + new, ~ changed, − removed, × left out.
                let glyph = if rejected {
                    "×"
                } else {
                    match mark.kind {
                        Kind::Added if color == AMBER => "2",
                        Kind::Added => "+",
                        Kind::Changed => "~",
                        Kind::Removed => "−",
                    }
                };
                let c = pos2(r.right(), r.top());
                painter.circle_filled(c, 8.0, if rejected { RED } else { color });
                painter.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    font(11.0, W::Semi),
                    Color32::WHITE,
                );
            }
            // The focused step: an accent ring that pulses once when it is reached.
            if let Some(cluster) = marks.focus.and_then(|i| marks.clusters.get(i))
                && cluster.page == page.id
            {
                let t = marks
                    .focus_since
                    .map_or(1.0, |since| (since.elapsed().as_secs_f32() / 1.1).min(1.0));
                let r = screen(cluster.bounds, 14.0 + 10.0 * (1.0 - t));
                let ring = egui::Color32::from_rgb(0x2F, 0x6B, 0xFF);
                painter.rect_stroke(
                    r,
                    CornerRadius::same(12),
                    Stroke::new(2.5, ring.gamma_multiply(0.35 + 0.65 * (1.0 - t))),
                    egui::StrokeKind::Outside,
                );
                if t < 1.0 {
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    /// Conflict: a tap on something from the other version leaves it out, a second tap takes it again. Runs before
    /// links, so the tap does not also open one.
    pub(super) fn changes_tap(&mut self) {
        let Some(marks) = self.changes.as_deref_mut() else {
            return;
        };
        if !marks.conflict {
            return;
        }
        let Some((x, y)) = self.link_tap else { return };
        let page = &self.file.meta.pages[self.page.min(self.file.meta.pages.len() - 1)].id;
        let pad = 6.0 / self.zoom.max(0.05) as f64;
        let hit = marks
            .changes
            .on_page(page)
            .filter(|(_, m)| m.kind == Kind::Added)
            .filter(|(_, m)| {
                m.bounds
                    .is_some_and(|b| b.expanded(pad).contains(x as f64, y as f64))
            })
            .map(|(_, m)| (m.page.clone(), m.id.clone()))
            .last();
        if let Some(key) = hit {
            self.link_tap = None;
            if !marks.rejected.remove(&key) {
                marks.rejected.insert(key);
            }
        }
    }

    /// The floating bar at the bottom: versions, counts, next change, actions.
    pub(super) fn changes_ui(&mut self, ui: &mut Ui, canvas: Rect, th: &Theme, icons: &mut Icons) {
        let Some(marks) = self.changes.as_deref() else {
            return;
        };
        let mut step = None;
        let mut next = None;
        let (older, newer, loading, conflict) =
            (marks.older, marks.newer, marks.loading, marks.conflict);
        let clusters = marks.clusters.len();
        let focus = marks.focus;
        let (primary, secondary) = (marks.primary, marks.secondary);
        let changes = &marks.changes;
        let mut counts: Vec<(Color32, String)> = Vec::new();
        if conflict {
            let twins = marks.twins.len();
            let taken = changes.count(Kind::Added)
                - twins
                - marks.rejected.len().min(changes.count(Kind::Added) - twins);
            if taken > 0 {
                counts.push((GREEN, crate::i18n::trs(format!("{taken} übernommen"))));
            }
            if !marks.rejected.is_empty() {
                counts.push((
                    RED,
                    crate::i18n::trs(format!("{} weggelassen", marks.rejected.len())),
                ));
            }
            if twins > 0 {
                counts.push((AMBER, crate::i18n::trs(format!("{twins} doppelt"))));
            }
        } else {
            for (kind, color, label) in [
                (Kind::Added, GREEN, "{} neu"),
                (Kind::Changed, AMBER, "{} geändert"),
                (Kind::Removed, RED, "{} entfernt"),
            ] {
                let n = changes.count(kind);
                if n > 0 {
                    counts.push((color, crate::i18n::trs(label.replace("{}", &n.to_string()))));
                }
            }
            let pages = changes.new_pages.len();
            if pages > 0 {
                counts.push((GREEN, crate::i18n::trs(format!("{pages} neue Seiten"))));
            }
            if !changes.removed_pages.is_empty() {
                counts.push((
                    RED,
                    crate::i18n::trs(format!("{} Seiten entfernt", changes.removed_pages.len())),
                ));
            }
        }
        if counts.is_empty() {
            counts.push((
                th.muted,
                crate::i18n::t("Keine Änderungen auf den Seiten").to_string(),
            ));
        }
        let when = marks.when.clone();
        let subject = if loading {
            crate::i18n::t("Fassung wird geladen …").to_string()
        } else if conflict {
            crate::i18n::t("Tippe auf Grünes, um es wegzulassen").to_string()
        } else {
            marks.subject.clone()
        };
        let (bg, shadow) = if th.dark {
            (
                Color32::from_rgb(0x30, 0x32, 0x38),
                Color32::from_black_alpha(90),
            )
        } else {
            (th.surface, Color32::from_black_alpha(36))
        };
        let h = if cfg!(target_os = "android") {
            64.0
        } else {
            56.0
        };
        let width = marks
            .bar
            .map_or(canvas.width() - 32.0, |r| r.width())
            .min(canvas.width() - 16.0);
        let r = Rect::from_center_size(
            // Above the page and zoom pills at the bottom edge.
            pos2(canvas.center().x, canvas.bottom() - 84.0 - h / 2.0),
            vec2(width, h),
        );
        let painter = ui.painter();
        painter.rect_filled(r.translate(vec2(0.0, 4.0)), CornerRadius::same(18), shadow);
        painter.rect_filled(r, CornerRadius::same(18), bg);
        painter.rect_stroke(
            r,
            CornerRadius::same(18),
            Stroke::new(1.0, th.line2),
            egui::StrokeKind::Inside,
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r.shrink2(vec2(10.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 6.0;
        let start = ui.cursor().left();
        if !conflict {
            if ui
                .add_enabled_ui(older && !loading, |ui| {
                    crate::widgets::icon_button(ui, th, icons, "r_chevl", false, "Ältere Fassung")
                })
                .inner
                .clicked()
            {
                step = Some(ChangeStep::Older);
            }
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space(if subject.is_empty() {
                (h - 20.0) / 2.0
            } else {
                (h - 38.0) / 2.0
            });
            ui.label(
                egui::RichText::new(&when)
                    .font(font(14.0, W::Semi))
                    .color(th.ink),
            );
            if !subject.is_empty() {
                let mut short: String = subject.chars().take(42).collect();
                if subject.chars().count() > 42 {
                    short.push('…');
                }
                ui.label(
                    egui::RichText::new(short)
                        .font(font(12.0, W::Regular))
                        .color(th.muted),
                );
            }
        });
        if !conflict
            && ui
                .add_enabled_ui(newer && !loading, |ui| {
                    crate::widgets::icon_button(ui, th, icons, "r_chevr", false, "Neuere Fassung")
                })
                .inner
                .clicked()
        {
            step = Some(ChangeStep::Newer);
        }
        ui.add_space(6.0);
        for (color, text) in &counts {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.5, *color);
            ui.label(
                egui::RichText::new(text)
                    .font(font(13.0, W::Medium))
                    .color(th.ink),
            );
            ui.add_space(4.0);
        }
        if clusters > 0 {
            let label = match focus {
                Some(i) => crate::i18n::trs(format!("Änderung {} / {clusters}", i + 1)),
                None => crate::i18n::t("Nächste Änderung").to_string(),
            };
            if crate::widgets::button(
                ui,
                th,
                icons,
                crate::widgets::Kind::Secondary,
                Some("r_chev"),
                &label,
                true,
            )
            .on_hover_text(crate::i18n::t("Zur nächsten Änderung (Leertaste)"))
            .clicked()
            {
                next = Some(focus.map_or(0, |i| (i + 1) % clusters));
            }
        }
        if let Some(label) = secondary
            && crate::widgets::button(
                ui,
                th,
                icons,
                crate::widgets::Kind::Secondary,
                None,
                label,
                !loading,
            )
            .clicked()
        {
            step = Some(ChangeStep::Secondary);
        }
        if let Some(label) = primary
            && crate::widgets::button(
                ui,
                th,
                icons,
                crate::widgets::Kind::Primary,
                None,
                label,
                !loading,
            )
            .clicked()
        {
            step = Some(ChangeStep::Primary);
        }
        if crate::widgets::icon_button(ui, th, icons, "r_close", false, "Schließen").clicked() {
            step = Some(ChangeStep::Close);
        }
        let used = ui.cursor().left() - start + 20.0;
        let bar = Rect::from_center_size(r.center(), vec2(used, h));
        let keys = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::N),
            )
        });
        if keys.0 {
            step = Some(ChangeStep::Close);
        }
        if keys.1 && older && !loading && !conflict {
            step = Some(ChangeStep::Older);
        }
        if keys.2 && newer && !loading && !conflict {
            step = Some(ChangeStep::Newer);
        }
        if keys.3 && clusters > 0 {
            next = Some(focus.map_or(0, |i| (i + 1) % clusters));
        }
        if let Some(marks) = self.changes.as_deref_mut() {
            if marks
                .bar
                .is_none_or(|b| (b.width() - bar.width()).abs() > 0.5)
            {
                ui.ctx().request_repaint();
            }
            marks.bar = Some(bar);
        }
        self.float_rects.push(r);
        if let Some(i) = next {
            self.focus_change(i);
        }
        if let Some(step) = step {
            self.pending_action = Some(EdAction::Changes(step));
        }
    }

    /// "Neu von anderen": a green hint at the top of the page after a Git sync brought changes from others into this
    /// notebook; "Ansehen" opens the change view, × dismisses it. Nothing is drawn without such changes.
    pub(super) fn incoming_ui(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        _th: &Theme,
        icons: &mut Icons,
    ) {
        if !self.git_incoming || self.changes.is_some() || self.presentation.is_some() {
            return;
        }
        let touch = cfg!(target_os = "android");
        let h = if touch { 48.0 } else { 40.0 };
        let painter = ui.painter();
        let label = painter.layout_no_wrap(
            crate::i18n::t("Neu von anderen").to_string(),
            font(14.0, W::Semi),
            Color32::WHITE,
        );
        let look = painter.layout_no_wrap(
            crate::i18n::t("Ansehen").to_string(),
            font(13.0, W::Semi),
            GREEN,
        );
        let look_w = look.size().x + 24.0;
        let w = 14.0 + 20.0 + 8.0 + label.size().x + 12.0 + look_w + 6.0 + h;
        let r = Rect::from_center_size(
            pos2(canvas.center().x, canvas.top() + 14.0 + h / 2.0),
            vec2(w, h),
        );
        painter.rect_filled(
            r.translate(vec2(0.0, 3.0)),
            CornerRadius::same(20),
            Color32::from_black_alpha(36),
        );
        painter.rect_filled(r, CornerRadius::same(20), GREEN);
        icons.paint(
            painter,
            pos2(r.left() + 24.0, r.center().y),
            20.0,
            "r_history",
            Color32::WHITE,
        );
        painter.galley(
            pos2(r.left() + 42.0, r.center().y - label.size().y / 2.0),
            label.clone(),
            Color32::WHITE,
        );
        let look_r = Rect::from_min_size(
            pos2(r.left() + 42.0 + label.size().x + 12.0, r.top() + 6.0),
            vec2(look_w, h - 12.0),
        );
        let close_r = Rect::from_center_size(pos2(r.right() - h / 2.0, r.center().y), vec2(h, h));
        let look_hit = ui
            .interact(look_r, ui.scope_id().with("incoming_look"), Sense::click())
            .on_hover_text(crate::i18n::t("Im Heft zeigen, was andere geändert haben"));
        let close_hit = ui
            .interact(
                close_r,
                ui.scope_id().with("incoming_close"),
                Sense::click(),
            )
            .on_hover_text(crate::i18n::t("Hinweis ausblenden"));
        let painter = ui.painter();
        let fill = if look_hit.hovered() {
            Color32::from_gray(235)
        } else {
            Color32::WHITE
        };
        painter.rect_filled(look_r, CornerRadius::same(((h - 12.0) / 2.0) as u8), fill);
        painter.galley(
            pos2(
                look_r.left() + 12.0,
                look_r.center().y - look.size().y / 2.0,
            ),
            look,
            GREEN,
        );
        icons.paint(
            painter,
            close_r.center(),
            18.0,
            "r_close",
            Color32::WHITE.gamma_multiply(if close_hit.hovered() { 1.0 } else { 0.85 }),
        );
        self.float_rects.push(r);
        if look_hit.clicked() {
            self.pending_action = Some(EdAction::GitIncoming(true));
        } else if close_hit.clicked() {
            self.pending_action = Some(EdAction::GitIncoming(false));
        }
    }
}
