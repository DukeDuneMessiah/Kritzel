//! Classic header bar: the "Modi" button (shape on hold, math mode, magnet, only the pen draws) and the "Ansicht"
//! menu (page sidebar, saved pens) as switches instead of six separate buttons (user request 2026-11-24).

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
                if !tablet
                    && pointer::menu_toggle(
                        ui,
                        icons,
                        th,
                        "r_hold",
                        "Form beim Halten",
                        self.shape_recognition,
                    )
                    .clicked()
                {
                    act = Some(EdAction::ShapeRecognition(!self.shape_recognition));
                }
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
                if pointer::menu_toggle(
                    ui,
                    icons,
                    th,
                    "r_linegrid",
                    "Raster auf Linien",
                    self.line_grid_on(),
                )
                .clicked()
                {
                    act = Some(EdAction::LineGrid(!self.line_grid_on()));
                }
                if !tablet
                    && pointer::menu_toggle(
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
                pointer::menu_separator(ui, th);
                ui.menu_button(crate::i18n::t("Mathe-Funktionen …"), |ui| {
                    self.math_menu_items(ui)
                });
            });
        act
    }

    /// The view menu of the classic header bar: page sidebar and saved pens on or off.
    pub(super) fn view_popup(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        th: &Theme,
        icons: &mut Icons,
    ) {
        egui::Popup::menu(response)
            .app_menu()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(pointer::menu_frame(ui, th))
            .show(|ui: &mut Ui| {
                ui.set_width(240.0);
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
                        "Gespeicherte Stifte",
                        self.show_favs,
                    )
                    .clicked()
                {
                    self.show_favs = !self.show_favs;
                    self.favs_changed = true;
                }
            });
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
