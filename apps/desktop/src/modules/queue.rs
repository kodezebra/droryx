use super::{
    Module, chip_toggle, hint, primary_button, progress_dots, quiet_button, secondary_sized,
    status_badge, text_field,
};
use crate::db::fhir::Encounter;
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::tokens::SPACING;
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
        ui.horizontal_wrapped(|ui| {
            let search_width = (ui.available_width() - 166.0).max(180.0);
            components::search_field_sized(
                ui,
                &mut state.search,
                "Name or phone",
                search_width,
                40.0,
            );
            if primary_button(ui, "+ New patient").clicked() {
                state.toggle_new_patient();
            }
        });

        if state.show_new {
            components::card(ui, |ui| {
                ui.label(components::semibold("New patient"));
                progress_dots(ui, state.wizard_step, &["Identity", "Contact", "Visit"]);
                ui.add_space(SPACING.sm);
                match state.wizard_step {
                    0 => {
                        ui.horizontal_wrapped(|ui| {
                            text_field(ui, &mut state.new_name, "Full name", 220.0);
                            text_field(ui, &mut state.new_age, "Age", 80.0);
                            text_field(ui, &mut state.new_sex, "Sex", 80.0);
                        });
                        if primary_button(ui, "Next →").clicked() {
                            if let Err(e) = state.wizard_next() {
                                state.notice = Some(e.to_string());
                            }
                        }
                    }
                    1 => {
                        text_field(ui, &mut state.new_phone, "Phone", 200.0);
                        // Clamped to the center: a fixed 420px field pushed
                        // past the right edge on narrow windows.
                        let allergies_width = 420.0_f32.min(ui.available_width());
                        components::field_label(ui, "Allergies (none if blank)");
                        let resp = components::search_field_sized(
                            ui,
                            &mut state.allergy_query,
                            "Type an allergy — penicillin, peanuts, latex…",
                            allergies_width,
                            40.0,
                        );
                        if resp.changed() {
                            state.refresh_allergy_hits();
                        }
                        let suggestions: Vec<_> =
                            state.allergy_hits.iter().take(8).cloned().collect();
                        ui.horizontal_wrapped(|ui| {
                            for hit in suggestions {
                                let selected = state
                                    .selected_allergens
                                    .iter()
                                    .any(|entry| entry.code == hit.code);
                                if chip_toggle(ui, &hit.name, selected) {
                                    state.toggle_allergen(&hit);
                                }
                            }
                        });
                        if let Some(hit) = state.allergy_hits.first() {
                            if !hit.synonyms.is_empty() {
                                let short: String = hit.synonyms.chars().take(70).collect();
                                components::caption(
                                    ui,
                                    &format!("{} · also: {short}", hit.category),
                                );
                            }
                        }
                        if !state.selected_allergens.is_empty() {
                            components::caption(ui, "Recorded allergies:");
                            for hit in state.selected_allergens.clone() {
                                ui.horizontal_wrapped(|ui| {
                                    status_badge(ui, &hit.name);
                                    if components::icon_button(ui, Icon::CLOSE, 38.0)
                                        .on_hover_text(format!("Remove {}", hit.name))
                                        .clicked()
                                    {
                                        state.remove_allergen(&hit.code);
                                    }
                                });
                            }
                        }
                        let changed = text_field(
                            ui,
                            &mut state.allergy_other,
                            "Other allergy not listed",
                            allergies_width,
                        )
                        .changed();
                        if changed {
                            state.set_allergy_other(state.allergy_other.clone());
                        }
                        ui.horizontal(|ui| {
                            if quiet_button(ui, "← Back").clicked() {
                                state.wizard_prev();
                            }
                            if primary_button(ui, "Next →").clicked() {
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
                                if secondary_sized(ui, label, 150.0).clicked() {
                                    if let Err(e) = state.wizard_commit(reason) {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            }
                        });
                        if quiet_button(ui, "← Back").clicked() {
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
            ui.add_space(SPACING.md);
            components::section_title(ui, "Matching patients");
            if matching.is_empty() {
                components::empty_state(ui, "No match", "Check in a new patient above.");
            } else {
                components::card(ui, |ui| {
                    for p in matching {
                        ui.horizontal_wrapped(|ui| {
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
                                    if secondary_sized(ui, "Check in & send", 150.0).clicked() {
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

        ui.add_space(SPACING.md);
        components::section_title(ui, "Clinic flow · live");
        components::caption(
            ui,
            "Open encounters · waiting longest first · completed patients leave the board.",
        );

        let board = state.board.clone();
        let total = board.len();
        // Lab and Pharmacy columns follow the derived queues, not the single
        // encounter status. A signed patient with both a test and a drug shows
        // in both columns; a patient with no work left shows in neither.
        let waiting: Vec<BoardCard> = board
            .iter()
            .filter(|encounter| matches!(encounter.status.as_str(), "waiting" | "triage"))
            .map(|encounter| {
                BoardCard::new(
                    encounter,
                    "Waiting",
                    minutes_waiting(encounter.arrived_at) > 15,
                )
            })
            .collect();
        let in_care: Vec<BoardCard> = board
            .iter()
            .filter(|encounter| encounter.status == "doctor")
            .map(|encounter| BoardCard::new(encounter, "In care", false))
            .collect();
        let at = |visit_id: &str| {
            board
                .iter()
                .find(|encounter| encounter.visit_id == visit_id)
        };
        let lab: Vec<BoardCard> = state
            .lab_queue()
            .iter()
            .filter_map(|(visit_id, _, _)| at(visit_id))
            .map(|encounter| BoardCard::new(encounter, "At lab", false))
            .collect();
        let pharmacy: Vec<BoardCard> = state
            .pharmacy_queue()
            .iter()
            .filter_map(|(visit_id, _, _)| at(visit_id))
            .map(|encounter| BoardCard::new(encounter, "At pharmacy", false))
            .collect();
        let groups: [(&str, Vec<BoardCard>); 4] = [
            ("Waiting", waiting),
            ("In care", in_care),
            ("Lab", lab),
            ("Pharmacy", pharmacy),
        ];
        if ui.available_width() >= 960.0 {
            ui.columns(4, |columns| {
                for (index, column) in columns.iter_mut().enumerate() {
                    let (label, cards) = &groups[index];
                    column_ui(column, state, label, cards, total);
                }
            });
        } else {
            for (label, cards) in &groups {
                column_ui(ui, state, label, cards, total);
                ui.add_space(SPACING.sm);
            }
        }
    }
}

#[derive(Clone)]
struct BoardCard {
    queue_no: i64,
    patient: String,
    wait: String,
    overdue: bool,
    priority: String,
    encounter_id: String,
}

impl BoardCard {
    fn new(encounter: &Encounter, stage: &str, overdue: bool) -> Self {
        Self {
            queue_no: encounter.queue_no,
            patient: encounter.patient_name.clone(),
            wait: format!("{stage} {}m", minutes_waiting(encounter.arrived_at)),
            overdue,
            priority: encounter.priority.clone(),
            encounter_id: encounter.id.clone(),
        }
    }
}

fn column_ui(ui: &mut egui::Ui, state: &mut State, label: &str, cards: &[BoardCard], total: usize) {
    ui.vertical(|ui| {
        ui.label(components::semibold(format!(
            "{label} {} of {total}",
            cards.len()
        )));
        if cards.is_empty() {
            components::empty_state(ui, "None", "No patient at this station.");
            return;
        }
        components::card(ui, |ui| {
            for card in cards {
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(components::numeric(format!("#{}", card.queue_no)));
                        ui.label(components::semibold(card.patient.clone()));
                    });
                    ui.horizontal(|ui| {
                        if card.overdue {
                            status_badge(ui, &card.wait);
                        } else {
                            components::caption(ui, &card.wait);
                        }
                        if card.priority != "routine" {
                            status_badge(ui, &card.priority);
                        }
                    });
                    if secondary_sized(ui, "Open chart", ui.available_width()).clicked() {
                        if let Err(e) = state.open_drawer(&card.encounter_id) {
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
