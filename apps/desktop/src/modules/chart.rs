use super::{Module, status_badge};
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_shell::egui;

pub struct Chart;

impl Module for Chart {
    fn id(&self) -> ModuleId {
        ModuleId::Chart
    }
    fn icon(&self) -> Icon {
        Icon::named("clipboard").unwrap_or(Icon::RECEIPT)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let Some(patient) = state.pinned_patient.clone() else {
            components::empty_state_fill(
                ui,
                "No patient selected",
                "Open a patient from the Queue.",
            );
            return;
        };
        ui.horizontal(|ui| {
            ui.label(components::semibold(format!(
                "{} · {} y · {}",
                patient.full_name,
                patient.age.unwrap_or(0),
                patient.phone
            )));
            if !patient.allergies.is_empty() {
                super::status_badge(ui, &format!("ALLERGY: {}", patient.allergies));
            }
        });
        ui.add_space(10.0);

        let visits: Vec<_> = state
            .visits
            .iter()
            .filter(|v| v.patient_id == patient.id)
            .cloned()
            .collect();
        components::section_title(ui, &format!("Past visits ({})", visits.len()));
        components::card(ui, |ui| {
            for v in visits {
                ui.horizontal(|ui| {
                    ui.label(components::numeric(format!("#{}", v.queue_no)));
                    ui.label(crate::db::day_label(v.opened_at));
                    status_badge(ui, &v.status);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Open").clicked() {
                            if let Err(e) = state.pin(&v.id) {
                                state.notice = Some(e.to_string());
                            }
                        }
                    });
                });
            }
        });

        if let Some(visit_id) = state.pinned_visit.clone() {
            let items = state.lines.clone();
            if !items.is_empty() {
                components::section_title(ui, "Items this visit");
                components::card(ui, |ui| {
                    for line in items {
                        ui.horizontal(|ui| {
                            ui.label(components::semibold(&line.name));
                            status_badge(ui, &line.kind);
                        });
                        if !line.dose.is_empty() || !line.instructions.is_empty() {
                            components::caption(
                                ui,
                                &format!("{} {}", line.dose, line.instructions),
                            );
                        }
                        if !line.prescriber.is_empty() {
                            components::caption(
                                ui,
                                &format!("Prescriber: {} · {}", line.prescriber, line.source),
                            );
                        }
                    }
                });
            }
            let notes = crate::db::notes(state.store.conn(), &visit_id).unwrap_or_default();
            if !notes.is_empty() {
                ui.add_space(10.0);
                components::section_title(ui, "Notes");
                components::card(ui, |ui| {
                    for note in notes {
                        ui.horizontal(|ui| {
                            ui.label(components::semibold(note.section));
                            components::caption(ui, &format!("· {}", note.author));
                            if note.signed {
                                status_badge(ui, "signed");
                            }
                        });
                        ui.label(&note.body);
                    }
                });
            }
        }
    }
}
