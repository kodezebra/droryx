use super::{Module, hint, status_badge, text_field};
use crate::db::Visit;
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
            let search_width = (ui.available_width() - 166.0).max(180.0);
            components::search_field_sized(
                ui,
                &mut state.search,
                "Name or phone",
                search_width,
                44.0,
            );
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

        // Patient lookup is search-only. With no query the board is the whole
        // screen, so it never competes with a second list of the same people.
        let query = state.search.trim().to_lowercase();
        if !query.is_empty() {
            let patients = state.patients.clone();
            let matching: Vec<_> = patients
                .iter()
                .filter(|p| {
                    p.full_name.to_lowercase().contains(&query)
                        || p.phone.to_lowercase().contains(&query)
                })
                .take(12)
                .collect();
            ui.add_space(10.0);
            components::section_title(ui, "Matching patients");
            if matching.is_empty() {
                components::empty_state(ui, "No match", "Check in a new patient above.");
            } else {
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
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_sized(
                                            [150.0, 44.0],
                                            egui::Button::new("Check in & send"),
                                        )
                                        .clicked()
                                    {
                                        if let Err(e) = state.check_in_and_send(&p.id) {
                                            state.notice = Some(e.to_string());
                                        }
                                    }
                                },
                            );
                        });
                    }
                });
            }
        } else {
            components::caption(
                ui,
                "Search by name or phone to check in an existing patient.",
            );
        }

        ui.add_space(10.0);
        components::section_title(ui, "Today's flow");
        components::caption(
            ui,
            "Today's visits · waiting longest first · done stays until end of day.",
        );

        let visits = state.visits.clone();
        let groups: [(&str, &str); 4] = [
            ("waiting", "Waiting"),
            ("with_doctor", "With doctor"),
            ("at_counter", "At counter"),
            ("done", "Done"),
        ];
        let total = visits.len();
        let available = ui.available_width();
        if available >= 1000.0 {
            // egui's `columns` gives every column the same top edge and a
            // fixed width. A hand-built horizontal row of `allocate_ui` does
            // not: its children march down as each card grows.
            ui.columns(4, |columns| {
                for (index, column) in columns.iter_mut().enumerate() {
                    let (word, label) = groups[index];
                    column_ui(column, state, &visits, word, label, total);
                }
            });
        } else {
            for (word, label) in groups {
                column_ui(ui, state, &visits, word, label, total);
                ui.add_space(8.0);
            }
        }
    }
}

fn column_ui(
    ui: &mut egui::Ui,
    state: &mut State,
    visits: &[Visit],
    word: &str,
    label: &str,
    total: usize,
) {
    let group: Vec<_> = visits.iter().filter(|v| v.status == word).collect();
    {
        ui.vertical(|ui| {
            ui.label(components::semibold(format!(
                "{} {} of {}",
                label,
                group.len(),
                total
            )));
            if group.is_empty() {
                components::empty_state(ui, "None", "No patient in this stage.");
                return;
            }
            components::card(ui, |ui| {
                for v in group {
                    let wait = wait_word(v);
                    let overdue = v.status == "waiting" && minutes_waiting(v.opened_at) > 15;
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(components::numeric(format!("#{}", v.queue_no)));
                            ui.label(components::semibold(v.patient_name.clone()));
                            if overdue {
                                status_badge(ui, &wait);
                            } else {
                                components::caption(ui, &wait);
                            }
                        });
                        ui.horizontal(|ui| {
                            let action = if word == "waiting" {
                                "Send to doctor"
                            } else {
                                "Open"
                            };
                            if ui
                                .add_sized([104.0, 44.0], egui::Button::new(action))
                                .clicked()
                            {
                                let result = if word == "waiting" {
                                    state.send_to_doctor(&v.id)
                                } else {
                                    state.pin(&v.id)
                                };
                                if let Err(e) = result {
                                    state.notice = Some(e.to_string());
                                }
                            }
                        });
                    });
                    ui.separator();
                }
            });
        });
    }
}

/// Total time since arrival, in words. Status-specific clocks would need new
/// timestamps; arrival time is the one signal we already store.
fn minutes_waiting(opened_at: i64) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(opened_at);
    ((now - opened_at).max(0) / 60).max(1)
}

fn wait_word(visit: &Visit) -> String {
    let minutes = minutes_waiting(visit.opened_at);
    let stage = match visit.status.as_str() {
        "waiting" => "Waiting",
        "with_doctor" => "With doctor",
        "at_counter" => "At counter",
        "done" => "Done",
        _ => "Here",
    };
    format!("{stage} {minutes}m")
}
