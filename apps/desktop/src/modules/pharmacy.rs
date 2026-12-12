use super::{Module, hint, status_badge, text_field};
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_shell::egui;

pub struct Pharmacy;

impl Module for Pharmacy {
    fn id(&self) -> ModuleId {
        ModuleId::Pharmacy
    }
    fn icon(&self) -> Icon {
        Icon::named("pill").unwrap_or(Icon::PACKAGE)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        hint(
            ui,
            "pharmacy",
            "Check the dose, type how many to give, then tap Give medicine. Money is handled at Counter.",
            state,
        );

        ui.horizontal(|ui| {
            if ui
                .add_sized([150.0, 44.0], egui::Button::new("Serve next"))
                .clicked()
            {
                if let Err(e) = state.serve_next() {
                    state.notice = Some(e.to_string());
                }
            }
            components::caption(ui, "Pharmacy · give medicine · no payments here");
        });

        ui.add_space(10.0);
        components::section_title(ui, "Waiting for Pharmacy");
        let queue = state.pharmacy_queue();
        if queue.is_empty() {
            components::empty_state(
                ui,
                "Nothing waiting",
                "Medicines prescribed by the doctor will appear here.",
            );
            return;
        }
        let today = crate::db::today_iso();

        components::card(ui, |ui| {
            for (visit_id, patient, line) in queue {
                let pinned = state.pinned_visit.as_deref() == Some(visit_id.as_str());
                let left = line.quantity_left();
                let expired = state.line_expired(&line);
                let pay_first = line.collect_before && line.needs_payment();
                // Allergy from the catalog of patients: the row is correct
                // even before the visit is pinned.
                let allergy = state
                    .visits
                    .iter()
                    .find(|visit| visit.id == visit_id)
                    .and_then(|visit| {
                        state
                            .patients
                            .iter()
                            .find(|patient| patient.id == visit.patient_id)
                    })
                    .map(|patient| patient.allergies.clone())
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    if pinned {
                        ui.label("▸");
                    }
                    ui.label(components::numeric(&patient));
                    ui.label(components::semibold(&line.name));
                    status_badge(ui, line.status());
                    if line.quantity_given > 0 && left > 0 {
                        status_badge(ui, &format!("Part given · {left} left"));
                    }
                    if pay_first {
                        components::caption(ui, "Pay at counter first");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if expired {
                            status_badge(ui, "Expired · do not give");
                        }
                        let can_give = !expired && !pay_first;
                        if ui
                            .add_enabled(
                                can_give,
                                egui::Button::new("Give medicine")
                                    .min_size(egui::vec2(140.0, 44.0)),
                            )
                            .clicked()
                        {
                            let give = (|| -> anyhow::Result<()> {
                                if !pinned {
                                    let draft = state
                                        .give_drafts
                                        .get(&line.id)
                                        .cloned()
                                        .unwrap_or_default();
                                    state.pin(&visit_id)?;
                                    if !draft.trim().is_empty() {
                                        state.give_drafts.insert(line.id.clone(), draft);
                                    }
                                }
                                state.give_medicine(&line)
                            })();
                            if let Err(e) = give {
                                state.notice = Some(e.to_string());
                            }
                        }
                        if ui.button("Open").clicked() {
                            if let Err(e) = state.pin(&visit_id) {
                                state.notice = Some(e.to_string());
                            }
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let dose = format!("{} {}", line.dose.trim(), line.instructions.trim())
                        .trim()
                        .to_owned();
                    if !dose.is_empty() {
                        components::caption(ui, &dose);
                    }
                    if !allergy.is_empty() {
                        status_badge(ui, &format!("ALLERGY: {allergy}"));
                    }
                    if let Some(service) = state.line_service(&line) {
                        if let Some(word) = service.stock_word(&today) {
                            status_badge(ui, &word);
                        } else if let Some(stock) = service.stock_on_hand {
                            components::caption(ui, &format!("Stock {stock} left"));
                        }
                    }
                    if line.quantity_prescribed > 0 {
                        let draft = state.give_drafts.entry(line.id.clone()).or_default();
                        components::caption(ui, "Give:");
                        text_field(ui, draft, &left.to_string(), 70.0);
                        components::caption(ui, &format!("of {left} left"));
                    }
                });
                ui.separator();
            }
        });
    }
}
