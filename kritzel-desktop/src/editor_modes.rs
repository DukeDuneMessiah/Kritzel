//! Classic header bar: the "Modi" button (shape on hold, math mode, magnet, only the pen draws) and the "Ansicht"
//! menu (page sidebar, saved pens) as switches instead of six separate buttons (user request 2026-11-24); the view menu
//! also opens a second notebook alongside and the presentation (2026-12-12).

use super::*;

impl Editor {
    /// Number of modes that are on (the modes button shows it).
    pub(super) fn modes_on(&self) -> usize {
        let tablet = cfg!(target_os = "android");
        [
            self.shape_recognition && !tablet,
            self.math_mode,
            self.schematic_mode,
            self.snap_enabled,
            self.stylus_only && !tablet,
        ]
        .into_iter()
        .filter(|on| *on)
        .count()
    }

    /// The modes as switches (classic header bar, button "Modi"). Stays open for several switches.
    pub(super) fn modes_popup(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let mut act = None;
        egui::Popup::menu(response)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(pointer::menu_frame(ui, th))
            .show(|ui: &mut Ui| {
                ui.set_width(250.0);
                pointer::menu_caption(ui, th, "Modi");
                // On the tablet the pen draws anyway and holding stays in the settings.
                let tablet = cfg!(target_os = "android");
                // Drawing: how the pen input is read.
                if !tablet {
                    let hold = pointer::menu_toggle(
                        ui,
                        icons,
                        th,
                        "r_hold",
                        "Form beim Halten",
                        self.shape_recognition,
                    );
                    // Math mode keeps the signs of a calculation as ink: say so where it would surprise.
                    let hold = if self.math_mode {
                        hold.on_hover_text(crate::i18n::t(super::ribbon::HOLD_IN_MATH))
                    } else {
                        hold
                    };
                    if hold.clicked() {
                        act = Some(EdAction::ShapeRecognition(!self.shape_recognition));
                    }
                    if pointer::menu_toggle(
                        ui,
                        icons,
                        th,
                        "r_touch",
                        "Nur der Stift zeichnet",
                        self.stylus_only,
                    )
                    .clicked()
                    {
                        act = Some(EdAction::StylusOnly(!self.stylus_only));
                    }
                }
                if pointer::menu_toggle(
                    ui,
                    icons,
                    th,
                    "mi_DeleteOutline",
                    "Kritzeln zum Radieren",
                    self.scribble_erase,
                )
                .clicked()
                {
                    act = Some(EdAction::ScribbleErase(!self.scribble_erase));
                }
                // Snapping: the magnet is the master, its parts hang under it and grey out without it.
                pointer::menu_separator(ui, th);
                pointer::menu_caption(ui, th, "Einrasten");
                if pointer::menu_toggle(
                    ui,
                    icons,
                    th,
                    "r_snap",
                    "Magnet (Einrasten)",
                    self.snap_enabled,
                )
                .clicked()
                {
                    act = Some(EdAction::Snap(!self.snap_enabled));
                }
                let off = (!self.snap_enabled).then_some("Zuerst den Magnet einschalten");
                if pointer::menu_toggle_ex(
                    ui,
                    icons,
                    th,
                    "r_snapangle",
                    "Winkel (45°)",
                    self.snap_angle,
                    off,
                    14.0,
                )
                .clicked()
                {
                    act = Some(EdAction::SnapAngle(!self.snap_angle));
                }
                if pointer::menu_toggle_ex(
                    ui,
                    icons,
                    th,
                    "r_snapobj",
                    "Objekte und Führungslinien",
                    self.snap_objects,
                    off,
                    14.0,
                )
                .clicked()
                {
                    act = Some(EdAction::SnapObjects(!self.snap_objects));
                }
                if pointer::menu_toggle_ex(
                    ui,
                    icons,
                    th,
                    "r_snapobj",
                    "Beim Vergrössern einrasten",
                    self.snap_resize,
                    off,
                    14.0,
                )
                .clicked()
                {
                    act = Some(EdAction::SnapResize(!self.snap_resize));
                }
                // Guide lines when moving a selection: "Mitten" is the easy one, two centers are hard to hit by eye.
                if let Some(choice) = pointer::menu_segments(
                    ui,
                    th,
                    "Führungslinien",
                    &["Alle", "Mitten", "Aus"],
                    usize::from(self.snap_guides.min(2)),
                    off,
                ) {
                    act = Some(EdAction::Guides(choice as u8));
                }
                let grid = if self.snap_grid == 0.0 {
                    0
                } else if self.snap_grid == kritzel_core::snap::GRID_LIKE_PAPER {
                    1
                } else {
                    2
                };
                if let Some(choice) =
                    pointer::menu_segments(ui, th, "Raster", &["Aus", "Papier", "Fest"], grid, off)
                {
                    act = Some(EdAction::Grid(match choice {
                        0 => 0.0,
                        1 => kritzel_core::snap::GRID_LIKE_PAPER,
                        // The step itself is chosen in the settings; 10 points until then.
                        _ if self.snap_grid > 0.0 => self.snap_grid,
                        _ => 10.0,
                    }));
                }
                // Special modes: they work on their own and do not change the snapping settings.
                pointer::menu_separator(ui, th);
                pointer::menu_caption(ui, th, "Fachmodi");
                if pointer::menu_toggle(ui, icons, th, "r_math", "Mathe-Modus", self.math_mode)
                    .clicked()
                {
                    act = Some(EdAction::MathMode(!self.math_mode));
                }
                if pointer::menu_toggle(
                    ui,
                    icons,
                    th,
                    "r_circuit",
                    "Schaltplan-Modus",
                    self.schematic_mode,
                )
                .clicked()
                {
                    act = Some(EdAction::SchematicMode(!self.schematic_mode));
                }
                pointer::menu_separator(ui, th);
                ui.menu_button(crate::i18n::t("Mathe-Funktionen …"), |ui| {
                    self.math_menu_items(ui, th)
                });
            });
        act
    }

    /// The view menu of the classic header bar: page sidebar and saved pens on or off, a second notebook alongside and
    /// the presentation.
    pub(super) fn view_popup(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        th: &Theme,
        icons: &mut Icons,
    ) -> Option<EdAction> {
        let mut act = None;
        egui::Popup::menu(response)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(pointer::menu_frame(ui, th))
            .show(|ui: &mut Ui| {
                let width = pointer::menu_width(
                    ui,
                    [("Zweites Heft daneben …", ""), ("Lieblingsstifte", "")],
                );
                ui.set_width(width.max(240.0));
                pointer::menu_caption(ui, th, "Ansicht");
                if !self.active().is_endless_page()
                    && pointer::menu_toggle(
                        ui,
                        icons,
                        th,
                        "a_menu",
                        "Seitenleiste",
                        self.show_pages,
                    )
                    .clicked()
                {
                    self.show_pages = !self.show_pages;
                }
                // Tablet: the saved pens stay visible (no switch).
                if !cfg!(target_os = "android")
                    && pointer::menu_toggle(
                        ui,
                        icons,
                        th,
                        "m_star",
                        "Lieblingsstifte",
                        self.show_favs,
                    )
                    .clicked()
                {
                    self.show_favs = !self.show_favs;
                    self.favs_changed = true;
                }
                // Where the favorites sit (the tablet chooses it in the settings).
                if !cfg!(target_os = "android") && self.show_favs {
                    use kritzel_core::toolbar::FavSide;
                    for (side, label) in [
                        (FavSide::Left, "Stifte links"),
                        (FavSide::Right, "Stifte rechts"),
                        (FavSide::Bottom, "Stifte unten"),
                    ] {
                        if pointer::menu_choice(ui, icons, th, label, self.fav_side == side)
                            .clicked()
                        {
                            self.choose_fav_side(side);
                        }
                    }
                }
                pointer::menu_separator(ui, th);
                if pointer::menu_row(
                    ui,
                    icons,
                    th,
                    "a_viewColumn",
                    "Zweites Heft daneben …",
                    "",
                    true,
                )
                .clicked()
                {
                    act = Some(EdAction::Split);
                    ui.close();
                }
                if pointer::menu_row(ui, icons, th, "mi_Slideshow", "Präsentation", "", true)
                    .clicked()
                {
                    self.active_mut().start_presentation();
                    ui.close();
                }
                if self.git_tracked
                    && pointer::menu_row(ui, icons, th, "r_history", "Verlauf …", "", true)
                        .on_hover_text(crate::i18n::t(
                            "Frühere Fassungen aus Git mit den Änderungen auf den Seiten",
                        ))
                        .clicked()
                {
                    act = Some(EdAction::GitHistory);
                    ui.close();
                }
            });
        act
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_util::editor_pages;
    use super::*;

    #[test]
    fn the_modes_are_one_button_that_counts_what_is_on() {
        let mut ed = editor_pages(1, Tool::Pen("BALLPOINT"));
        (
            ed.shape_recognition,
            ed.math_mode,
            ed.snap_enabled,
            ed.stylus_only,
        ) = (false, false, false, false);
        assert_eq!(ed.modes_on(), 0);
        ed.math_mode = true;
        ed.snap_enabled = true;
        assert_eq!(ed.modes_on(), 2);
        // Holding works in math mode too (large shapes), so both count.
        ed.shape_recognition = true;
        assert_eq!(ed.modes_on(), 3);
        // One button with its own key; the four mode buttons and the two view toggles left the row.
        assert!(RAIL_ORDER.contains(&17));
        for gone in [8, 10, 12, 13, 15, 16] {
            assert!(!RAIL_ORDER.contains(&gone), "{gone}");
        }
        assert_eq!(rail_key(17), "modes");
        assert_eq!(rail_key(9), "blocks");
        assert_eq!(RAIL_ORDER.len(), kritzel_core::toolbar::TOOLS.len());
    }
}
