use super::{Module, hint, text_field};
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_shell::egui;

pub struct Consult;

impl Module for Consult {
    fn id(&self) -> ModuleId {
        ModuleId::Consult
    }
    fn icon(&self) -> Icon {
        Icon::DOCUMENT
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        hint(
            ui,
            "consult",
            "Tap what's wrong, add tests or medicine, then Finish visit.",
            state,
        );

        if state.pinned_visit.is_none() {
            components::empty_state_fill(
                ui,
                "No patient selected",
                "Open a patient from the Queue and send them to the doctor.",
            );
            return;
        }
        let patient = state.pinned_patient.clone();
        if let Some(p) = &patient {
            ui.horizontal(|ui| {
                ui.label(components::semibold(format!(
                    "{} · {} y",
                    p.full_name,
                    p.age.unwrap_or(0)
                )));
                if !p.allergies.is_empty() {
                    super::status_badge(ui, &format!("ALLERGY: {}", p.allergies));
                }
            });
        }
        ui.add_space(8.0);

        components::section_title(ui, "What's wrong?");
        ui.horizontal_wrapped(|ui| {
            for chip in ["Fever", "Headache", "Cough", "Stomach pain", "Rash"] {
                if ui.button(chip).clicked() {
                    if !state.complaint.is_empty() {
                        state.complaint.push_str(", ");
                    }
                    state.complaint.push_str(chip);
                }
            }
        });
        text_field(ui, &mut state.complaint, "Or type what they said", 520.0);

        ui.add_space(10.0);
        components::section_title(ui, "Vitals");
        ui.horizontal_wrapped(|ui| {
            text_field(ui, &mut state.bp, "BP", 130.0);
            text_field(ui, &mut state.pulse, "Pulse", 110.0);
            text_field(ui, &mut state.temperature, "Temp", 110.0);
        });

        ui.add_space(10.0);
        components::section_title(ui, "What you found & plan");
        ui.horizontal_wrapped(|ui| {
            for chip in ["Malaria", "Typhoid", "URI", "Review in 2 days"] {
                if ui.button(chip).clicked() {
                    if !state.plan.is_empty() {
                        state.plan.push_str(", ");
                    }
                    state.plan.push_str(chip);
                }
            }
        });
        text_field(ui, &mut state.plan, "What should the patient do?", 520.0);

        ui.add_space(10.0);
        components::section_title(ui, "Tests & medicine");
        let services = state.services.clone();
        for kind in ["lab", "drug", "service"] {
            let group: Vec<_> = services.iter().filter(|s| s.kind == kind).collect();
            if group.is_empty() {
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                for s in group {
                    // No price on the doctor's screen — ever.
                    if ui
                        .add_sized([140.0, 44.0], egui::Button::new(s.name.as_str()))
                        .clicked()
                    {
                        if let Err(e) = state.add_service(&s.id) {
                            state.notice = Some(e.to_string());
                        }
                    }
                }
            });
        }

        ui.add_space(14.0);
        if components::primary_button(ui, "Finish visit").clicked() {
            if let Err(e) = state.finish_visit() {
                state.notice = Some(e.to_string());
            }
        }
    }
}
