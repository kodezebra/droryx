use super::{Module, hint, status_badge, text_field};
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_shell::egui;

pub struct Queue;

impl Module for Queue {
    fn id(&self) -> ModuleId {
        ModuleId::Queue
    }
    fn icon(&self) -> Icon {
        Icon::USER
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        hint(
            ui,
            "queue",
            "Search for a patient, or add a new one. Tap a name to check them in.",
            state,
        );

        components::section_title(ui, "Check in");
        ui.horizontal(|ui| {
            components::search_field_sized(ui, &mut state.search, "Name or phone", 320.0, 44.0);
            if ui
                .add_sized([150.0, 44.0], egui::Button::new("+ New patient"))
                .clicked()
            {
                state.show_new = !state.show_new;
            }
        });

        if state.show_new {
            components::card(ui, |ui| {
                ui.label(components::semibold("New patient"));
                ui.horizontal_wrapped(|ui| {
                    text_field(ui, &mut state.new_name, "Full name", 220.0);
                    text_field(ui, &mut state.new_phone, "Phone", 160.0);
                    text_field(ui, &mut state.new_age, "Age", 80.0);
                    text_field(ui, &mut state.new_sex, "Sex", 80.0);
                });
                text_field(
                    ui,
                    &mut state.new_allergies,
                    "Allergies (leave blank if none)",
                    420.0,
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_sized([150.0, 44.0], egui::Button::new("See a doctor"))
                        .clicked()
                    {
                        if let Err(e) = state.create_and_check_in("doctor") {
                            state.notice = Some(e.to_string());
                        }
                    }
                    if ui
                        .add_sized([130.0, 44.0], egui::Button::new("Test only"))
                        .clicked()
                    {
                        if let Err(e) = state.create_and_check_in("test") {
                            state.notice = Some(e.to_string());
                        }
                    }
                    if ui
                        .add_sized([150.0, 44.0], egui::Button::new("Medicine only"))
                        .clicked()
                    {
                        if let Err(e) = state.create_and_check_in("medicine") {
                            state.notice = Some(e.to_string());
                        }
                    }
                });
            });
        }

        ui.add_space(10.0);
        components::section_title(ui, "Today's queue");

        let query = state.search.trim().to_lowercase();
        let patients = state.patients.clone();
        let matching: Vec<_> = patients
            .iter()
            .filter(|p| {
                query.is_empty()
                    || p.full_name.to_lowercase().contains(&query)
                    || p.phone.to_lowercase().contains(&query)
            })
            .take(12)
            .collect();

        if !matching.is_empty() {
            components::card(ui, |ui| {
                for p in matching {
                    ui.horizontal(|ui| {
                        ui.label(components::semibold(p.full_name.clone()));
                        if !p.phone.is_empty() {
                            ui.label(&p.phone);
                        }
                        if !p.allergies.is_empty() {
                            status_badge(ui, &format!("ALLERGY: {}", p.allergies));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Check in").clicked() {
                                if let Err(e) = state.check_in(&p.id, "doctor") {
                                    state.notice = Some(e.to_string());
                                }
                            }
                        });
                    });
                }
            });
        }

        ui.add_space(10.0);
        let visits = state.visits.clone();
        for (word, label) in [
            ("waiting", "Waiting"),
            ("with_doctor", "With doctor"),
            ("at_counter", "At counter"),
            ("done", "Done"),
        ] {
            let group: Vec<_> = visits.iter().filter(|v| v.status == word).collect();
            if group.is_empty() {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(components::semibold(format!("{} ({})", label, group.len())));
            });
            components::card(ui, |ui| {
                for v in group {
                    ui.horizontal(|ui| {
                        ui.label(components::numeric(format!("#{}", v.queue_no)));
                        ui.label(&v.patient_name);
                        status_badge(ui, label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if word == "waiting" && ui.button("Send to doctor").clicked() {
                                if let Err(e) = state.send_to_doctor(&v.id) {
                                    state.notice = Some(e.to_string());
                                }
                            } else if word != "waiting" && ui.button("Open").clicked() {
                                if let Err(e) = state.pin(&v.id) {
                                    state.notice = Some(e.to_string());
                                }
                            }
                        });
                    });
                }
            });
        }
    }
}
