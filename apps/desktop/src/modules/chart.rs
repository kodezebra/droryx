use super::{Module, secondary_button, status_badge};
use crate::state::{ModuleId, State};
use egui_extras::{Column, TableBuilder};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::tokens::SPACING;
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
        ui.horizontal_wrapped(|ui| {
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
        ui.add_space(SPACING.md);

        let visits: Vec<_> = state
            .visits
            .iter()
            .filter(|v| v.patient_id == patient.id)
            .cloned()
            .collect();
        components::section_title(ui, &format!("Past visits ({})", visits.len()));
        components::card(ui, |ui| {
            if visits.is_empty() {
                components::caption(ui, "No past visits recorded.");
            } else {
                TableBuilder::new(ui)
                    .id_salt("chart_visits")
                    .striped(true)
                    .resizable(false)
                    .column(Column::initial(64.0).at_least(48.0))
                    .column(Column::initial(140.0).at_least(110.0))
                    .column(Column::remainder())
                    .column(Column::initial(96.0).at_least(88.0))
                    .header(32.0, |mut header| {
                        header.col(|ui| components::table_header(ui, "#"));
                        header.col(|ui| components::table_header(ui, "Date"));
                        header.col(|ui| components::table_header(ui, "Status"));
                        header.col(|ui| components::table_header(ui, ""));
                    })
                    .body(|body| {
                        body.rows(40.0, visits.len(), |mut row| {
                            let v = &visits[row.index()];
                            row.col(|ui| {
                                ui.label(components::numeric(format!("#{}", v.queue_no)));
                            });
                            row.col(|ui| {
                                ui.label(crate::db::day_label(v.opened_at));
                            });
                            row.col(|ui| {
                                status_badge(ui, &v.status);
                            });
                            row.col(|ui| {
                                if secondary_button(ui, "Open").clicked() {
                                    if let Err(e) = state.pin(&v.id) {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            });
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
                ui.add_space(SPACING.md);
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
