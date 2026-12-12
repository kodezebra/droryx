use super::{Module, hint, progress_dots, status_badge, text_field};
use crate::db::fhir::Encounter;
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
        Icon::named("users").unwrap_or(Icon::USER)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        hint(
            ui,
            "queue",
            "Search for a patient, or add a new one. Tap a card to open it.",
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
                progress_dots(ui, state.wizard_step, &["Identity", "Contact", "Visit"]);
                ui.add_space(8.0);
                match state.wizard_step {
                    0 => {
                        ui.horizontal_wrapped(|ui| {
                            text_field(ui, &mut state.new_name, "Full name", 220.0);
                            text_field(ui, &mut state.new_age, "Age", 80.0);
                            text_field(ui, &mut state.new_sex, "Sex", 80.0);
                        });
                        if ui
                            .add_sized([120.0, 44.0], egui::Button::new("Next →"))
                            .clicked()
                        {
                            if let Err(e) = state.wizard_next() {
                                state.notice = Some(e.to_string());
                            }
                        }
                    }
                    1 => {
                        text_field(ui, &mut state.new_phone, "Phone", 200.0);
                        text_field(
                            ui,
                            &mut state.new_allergies,
                            "Allergies (leave blank if none)",
                            420.0,
                        );
                        ui.horizontal(|ui| {
                            if ui.button("← Back").clicked() {
                                state.wizard_prev();
                            }
                            if ui.button("Next →").clicked() {
                                let _ = state.wizard_next();
                            }
                        });
                    }
                    _ => {
                        components::caption(ui, "What brings them in?");
                        ui.horizontal_wrapped(|ui| {
                            let reasons = [
                                ("See a doctor", "doctor"),
                                ("Test only", "test"),
                                ("Medicine only", "medicine"),
                            ];
                            for (label, reason) in reasons {
                                if ui
                                    .add_sized([150.0, 44.0], egui::Button::new(label))
                                    .clicked()
                                {
                                    if let Err(e) = state.wizard_commit(reason) {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            }
                        });
                        if ui.button("← Back").clicked() {
                            state.wizard_prev();
                        }
                    }
                }
            });
        }

        // Patient lookup is search-only: one list of people, never two.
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
        }

        ui.add_space(10.0);
        components::section_title(ui, "Clinic flow · live");
        components::caption(
            ui,
            "Open encounters · waiting longest first · completed patients leave the board.",
        );

        let board = state.board.clone();
        let total = board.len();
        // Lab and Pharmacy work is derived from unfinished lines, so a
        // patient can appear in both columns at once; the other columns
        // still follow the encounter stage.
        // (Lab/Pharmacy columns below still key off encounter stage;
        // the derived queues drive Serve next on those screens.)
        let groups: [(&str, &[&str]); 4] = [
            ("Waiting", &["waiting", "triage"]),
            ("In care", &["doctor"]),
            ("Lab", &["lab"]),
            ("Pharmacy", &["pharmacy"]),
        ];
        if ui.available_width() >= 960.0 {
            ui.columns(4, |columns| {
                for (index, column) in columns.iter_mut().enumerate() {
                    let (label, stations) = groups[index];
                    column_ui(column, state, &board, label, stations, total);
                }
            });
        } else {
            for (label, stations) in groups {
                column_ui(ui, state, &board, label, stations, total);
                ui.add_space(8.0);
            }
        }
    }
}

fn column_ui(
    ui: &mut egui::Ui,
    state: &mut State,
    board: &[Encounter],
    label: &str,
    stations: &[&str],
    total: usize,
) {
    let group: Vec<&Encounter> = board
        .iter()
        .filter(|encounter| stations.contains(&encounter.status.as_str()))
        .collect();
    ui.vertical(|ui| {
        ui.label(components::semibold(format!(
            "{label} {} of {total}",
            group.len()
        )));
        if group.is_empty() {
            components::empty_state(ui, "None", "No patient at this station.");
            return;
        }
        components::card(ui, |ui| {
            for encounter in group {
                let wait = wait_word(encounter);
                let overdue = matches!(encounter.status.as_str(), "waiting" | "triage")
                    && minutes_waiting(encounter.arrived_at) > 15;
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(components::numeric(format!("#{}", encounter.queue_no)));
                        ui.label(components::semibold(encounter.patient_name.clone()));
                    });
                    ui.horizontal(|ui| {
                        if overdue {
                            status_badge(ui, &wait);
                        } else {
                            components::caption(ui, &wait);
                        }
                        if encounter.priority != "routine" {
                            status_badge(ui, &encounter.priority);
                        }
                    });
                    if ui
                        .add_sized(
                            [ui.available_width(), 44.0],
                            egui::Button::new("Open chart"),
                        )
                        .clicked()
                    {
                        if let Err(e) = state.open_drawer(&encounter.id) {
                            state.notice = Some(e.to_string());
                        }
                    }
                });
                ui.separator();
            }
        });
    });
}

fn minutes_waiting(arrived_at: i64) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(arrived_at);
    ((now - arrived_at).max(0) / 60).max(1)
}

fn wait_word(encounter: &Encounter) -> String {
    let stage = match encounter.status.as_str() {
        "waiting" | "triage" => "Waiting",
        "doctor" => "In care",
        "lab" => "At lab",
        "pharmacy" => "At pharmacy",
        _ => "Here",
    };
    format!("{stage} {}m", minutes_waiting(encounter.arrived_at))
}
