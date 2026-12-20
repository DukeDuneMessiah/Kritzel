//! Selection controls for the 3D integration models. Keep these separate from 2D signal grips.
use super::*;
use crate::i18n::tx;
use diagram::integral::{Integral, Profile};

const MODELS: [(Integral, &str, &str); 4] = [
    (
        Integral::Double,
        "Doppelintegral",
        "Volumen über einem Kreissektor",
    ),
    (
        Integral::Surface,
        "Oberflächenintegral",
        "Flächeninhalt mit Normalenvektor",
    ),
    (
        Integral::Sphere,
        "Kugelintegral",
        "Kugelstück vom Nordpol bis θ",
    ),
    (
        Integral::Boundary,
        "Randintegral",
        "Umlauf entlang des Sektorrands",
    ),
];

fn button(ui: &mut Ui, lk: sel_bar::Look, label: String, on: bool, tip: &str) -> egui::Response {
    sel_bar::text_button(
        ui,
        if cfg!(target_os = "android") { 48. } else { 0. },
        egui::RichText::new(label),
        on,
        lk,
        tip,
    )
}

fn models(
    ui: &mut Ui,
    lk: sel_bar::Look,
    th: &Theme,
    current: Option<Integral>,
    tip: &str,
) -> Option<Integral> {
    let label = MODELS
        .iter()
        .find(|m| Some(m.0) == current)
        .map_or("3D", |m| m.1);
    let resp = button(ui, lk, format!("∬ {} ▾", tx(label)), false, tip);
    let mut pick = None;
    sel_bar::menu(&resp, |ui| {
        ui.set_min_width(255.);
        super::super::pointer::menu_caption(ui, th, tip);
        for (kind, title, hint) in MODELS {
            if crate::widgets::detail_row(ui, th, title, hint, &[], Some(kind) == current, true)
                .clicked()
            {
                pick = Some(kind);
                ui.close();
            }
        }
    });
    pick
}

impl Editor {
    pub(in crate::editor) fn selected_integral(&self) -> Option<(Diagram, Plot)> {
        let [id] = self.sel.as_slice() else {
            return None;
        };
        self.elements().iter().find_map(|e| match e {
            Element::Diagram(d)
                if &d.id == id
                    && d.s.contains_key("integral3d")
                    && !e.locked()
                    && d.rot.unwrap_or_default() == 0. =>
            {
                Spec::from_map(&d.s).integral.map(|p| (d.clone(), p))
            }
            _ => None,
        })
    }

    pub(super) fn integral_hit(&self, p: [f64; 2]) -> Option<(String, String)> {
        self.signal
            .integral_bounds
            .iter()
            .rev()
            .find(|(_, b)| b.contains(p[0], p[1]))
            .map(|(id, _)| (id.clone(), id.clone()))
    }

    pub(super) fn write_plot(&mut self, id: &str, p: Plot) {
        self.edit_chart_quietly(id, |s| {
            s.kind = 1;
            s.integral = Some(p);
            s.sketch = None;
            s.formulas = false;
        });
        self.selection_scene = None;
        self.invalidate_shapes();
    }

    pub(super) fn integral_insert(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        d: &Diagram,
        separate: bool,
    ) {
        let tip = if separate {
            "3D-Integral daneben einfügen"
        } else {
            "Leeres Diagramm in 3D-Integral umwandeln"
        };
        if let Some(kind) = models(ui, lk, th, None, tip) {
            if separate {
                self.insert_coordinate_system(Some((d.x, d.y + d.h + 16.)));
            } else {
                self.snapshot();
            }
            let id = self.sel[0].clone();
            self.write_plot(
                &id,
                Plot {
                    kind,
                    ..Plot::default()
                },
            );
            self.signal.integral_tool = None;
            self.sel_bar = None;
        }
    }

    pub(super) fn plot_mode(&self, id: &str, p: Plot) -> Adjust {
        match &self.signal.integral_tool {
            Some((owner, m)) if owner == id => match m {
                Adjust::Polar if p.kind != Integral::Sphere => Adjust::Orbit,
                Adjust::Height if matches!(p.kind, Integral::Sphere | Integral::Boundary) => {
                    Adjust::Orbit
                }
                _ => *m,
            },
            _ => Adjust::Orbit,
        }
    }

    pub(in crate::editor) fn integral_result(&self, ui: &mut Ui, lk: sel_bar::Look, p: Plot) {
        let symbol = match p.kind {
            Integral::Double => "V",
            Integral::Surface | Integral::Sphere if p.flux => "Φ",
            Integral::Surface | Integral::Sphere => "A",
            Integral::Boundary => "∮ F·dr",
        };
        ui.label(
            egui::RichText::new(format!("{symbol} ≈ {:.4}", p.value()))
                .strong()
                .color(lk.ink),
        );
    }

    pub(in crate::editor) fn integral_controls(
        &mut self,
        ui: &mut Ui,
        lk: sel_bar::Look,
        th: &Theme,
        d: &Diagram,
        mut p: Plot,
        width: f32,
    ) {
        let old = p;
        let mut mode = self.plot_mode(&d.id, p);
        ui.set_max_width(width);
        ui.horizontal_wrapped(|ui| {
            if let Some(kind) = models(ui, lk, th, Some(p.kind), "Integraltyp wechseln") {
                p.kind = kind;
                mode = Adjust::Orbit;
            }
            if matches!(p.kind, Integral::Double | Integral::Surface) {
                let options = [
                    (Profile::Plane, "Ebene", "z = h"),
                    (Profile::Cone, "Kegel", "z = h(1 − r/R)"),
                    (Profile::Paraboloid, "Paraboloid", "z = h(1 − r²/R²)"),
                ];
                let name = options.iter().find(|row| row.0 == p.profile).unwrap().1;
                let resp = button(
                    ui,
                    lk,
                    format!("{} ▾", tx(name)),
                    false,
                    "Höhenfunktion wählen",
                );
                sel_bar::menu(&resp, |ui| {
                    ui.set_min_width(195.);
                    for (profile, name, formula) in options {
                        if crate::widgets::detail_row(
                            ui,
                            th,
                            name,
                            formula,
                            &[],
                            profile == p.profile,
                            true,
                        )
                        .clicked()
                        {
                            p.profile = profile;
                            ui.close();
                        }
                    }
                });
            }
            if matches!(p.kind, Integral::Surface | Integral::Sphere) {
                if button(
                    ui,
                    lk,
                    tx("Fluss"),
                    p.flux,
                    "Zwischen Fläche und Fluss wechseln",
                )
                .clicked()
                {
                    p.flux = !p.flux;
                }
                if p.flux
                    && button(
                        ui,
                        lk,
                        if p.reverse { "−n" } else { "+n" }.into(),
                        p.reverse,
                        "Normale umkehren",
                    )
                    .clicked()
                {
                    p.reverse = !p.reverse;
                }
            }
            if p.kind == Integral::Boundary
                && button(
                    ui,
                    lk,
                    if p.reverse { "↻" } else { "↺" }.into(),
                    p.reverse,
                    "Umlaufsinn umkehren",
                )
                .clicked()
            {
                p.reverse = !p.reverse;
            }
            if button(
                ui,
                lk,
                tx("Hilfen"),
                p.guides,
                "Achsen und Flächenelement zeigen",
            )
            .clicked()
            {
                p.guides = !p.guides;
            }
            if button(
                ui,
                lk,
                tx("Draufsicht"),
                p.elevation == 90.,
                "Sektor von oben betrachten",
            )
            .clicked()
            {
                p.elevation = 90.;
                p.yaw = 0.;
            }
            if button(ui, lk, tx("3D-Ansicht"), false, "Blickwinkel zurücksetzen").clicked() {
                p.elevation = Plot::default().elevation;
                p.yaw = Plot::default().yaw;
                mode = Adjust::Orbit;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut tool = |m, label, tip| {
                if button(ui, lk, label, mode == m, tip).clicked() {
                    mode = m;
                }
            };
            tool(Adjust::Orbit, tx("Drehen"), "Ansicht frei drehen");
            tool(
                Adjust::Sweep,
                format!("φ {:.0}°", p.sweep),
                "Öffnungswinkel ändern",
            );
            tool(
                Adjust::Radius,
                format!("R {:.2}", p.radius),
                "Radius ändern",
            );
            match p.kind {
                Integral::Sphere => tool(
                    Adjust::Polar,
                    format!("θ {:.0}°", p.polar),
                    "Polwinkel ändern",
                ),
                Integral::Boundary => (),
                _ => tool(Adjust::Height, format!("h {:.2}", p.height), "Höhe ändern"),
            }
            for (sign, label) in [(-1., "−"), (1., "+")] {
                if button(
                    ui,
                    lk,
                    label.into(),
                    false,
                    "Aktiven Wert schrittweise ändern",
                )
                .clicked()
                {
                    let step = match mode {
                        Adjust::Orbit | Adjust::Sweep => 1. / 24.,
                        Adjust::Polar => 1. / 12.,
                        _ => 0.05,
                    };
                    p = p.dragged(
                        mode,
                        sign * step,
                        if mode == Adjust::Orbit {
                            0.
                        } else if mode == Adjust::Height {
                            -sign * step
                        } else {
                            sign * step
                        },
                    );
                }
            }
        });
        if matches!(mode, Adjust::Sweep | Adjust::Polar) {
            ui.horizontal_wrapped(|ui| {
                for degree in [30., 45., 60., 90., 120., 180., 270., 360.] {
                    if mode == Adjust::Polar && degree > 180. {
                        continue;
                    }
                    let v = if mode == Adjust::Polar {
                        &mut p.polar
                    } else {
                        &mut p.sweep
                    };
                    if button(
                        ui,
                        lk,
                        format!("{degree}°"),
                        *v == degree,
                        "Winkel übernehmen",
                    )
                    .clicked()
                    {
                        *v = degree;
                    }
                }
            });
        }
        let f = match p.profile {
            Profile::Plane => "h",
            Profile::Cone => "h(1 − r/R)",
            Profile::Paraboloid => "h(1 − r²/R²)",
        };
        let formula = match p.kind {
            Integral::Double => format!("∬ z r dr dφ     z = {f}"),
            Integral::Surface if p.flux => format!("∬ F·n dS     F = (0, 0, 1)     z = {f}"),
            Integral::Sphere if p.flux => "∬ F·n dS     F = (x, y, z)".into(),
            Integral::Surface => format!("∬ √(1 + (dz/dr)²) r dr dφ     z = {f}"),
            Integral::Sphere => "∬ R² sin θ dθ dφ".into(),
            Integral::Boundary => "F = (−y/2, x/2, 0)".into(),
        };
        let hint = match mode {
            Adjust::Orbit => "Innen drehen, am Rand verschieben",
            Adjust::Sweep | Adjust::Radius => "Im Bild nach links oder rechts ziehen",
            Adjust::Height | Adjust::Polar => "Im Bild nach oben oder unten ziehen",
        };
        ui.label(
            egui::RichText::new(format!("{formula}    ·    {}", tx(hint)))
                .size(12.)
                .color(lk.ink),
        );
        if p != old && !self.read_only {
            self.snapshot();
            self.write_plot(&d.id, p);
        }
        if self
            .signal
            .integral_tool
            .as_ref()
            .is_none_or(|(id, m)| *m != mode || id != &d.id)
        {
            self.signal.integral_tool = Some((d.id.clone(), mode));
        }
    }
}
