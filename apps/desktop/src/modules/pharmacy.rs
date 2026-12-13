use super::{
    Module, hint, primary_button, quiet_button, secondary_button, status_badge, text_field,
};
use crate::state::{ModuleId, State};
use egui_extras::{Column, TableBuilder};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::{RADII, SPACING};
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

        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, "Serve next").clicked() {
                if let Err(e) = state.serve_next() {
                    state.notice = Some(e.to_string());
                }
            }
            components::caption(ui, "Pharmacy · give medicine · no payments here");
            if secondary_button(ui, "Print Rx").clicked() {
                match crate::print::send_rx(&*state) {
                    Ok(route) => state.notice = Some(route.message()),
                    Err(e) => state.notice = Some(e.to_string()),
                }
            }
        });

        ui.add_space(SPACING.md);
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
            TableBuilder::new(ui)
                .id_salt("pharmacy_queue")
                .striped(true)
                .resizable(false)
                .column(Column::initial(130.0).at_least(90.0))
                .column(Column::remainder())
                .column(Column::initial(180.0).at_least(120.0))
                .column(Column::initial(150.0).at_least(110.0))
                .column(Column::initial(180.0).at_least(140.0))
                .header(32.0, |mut header| {
                    header.col(|ui| components::table_header(ui, "Patient"));
                    header.col(|ui| components::table_header(ui, "Medicine"));
                    header.col(|ui| components::table_header(ui, "Status"));
                    header.col(|ui| components::table_header(ui, "Give"));
                    header.col(|ui| components::table_header(ui, ""));
                })
                .body(|body| {
                    // Taller rows: the action cell stacks Give medicine over
                    // Open, and the status cell can wrap several badges, so a
                    // compact 52px row would clip them at narrow widths.
                    body.rows(92.0, queue.len(), |mut row| {
                        let (visit_id, patient, line) = &queue[row.index()];
                        let pinned = state.pinned_visit.as_deref() == Some(visit_id.as_str());
                        let left = line.quantity_left();
                        let expired = state.line_expired(line);
                        let pay_first = line.collect_before && line.needs_payment();
                        // Allergy from the catalog of patients: the row is correct
                        // even before the visit is pinned.
                        let allergy = state
                            .visits
                            .iter()
                            .find(|visit| visit.id == *visit_id)
                            .and_then(|visit| {
                                state.patients.iter().find(|p| p.id == visit.patient_id)
                            })
                            .map(|p| p.allergies.clone())
                            .unwrap_or_default();
                        let stock = state.line_service(line).map(|service| {
                            service.stock_word(&today).unwrap_or_else(|| {
                                match service.stock_on_hand {
                                    Some(n) => format!("Stock {n} left"),
                                    None => String::new(),
                                }
                            })
                        });

                        row.col(|ui| {
                            let marker = if pinned { "▸ " } else { "" };
                            let label = components::numeric(format!("{marker}{patient}"));
                            ui.add(egui::Label::new(label).truncate())
                                .on_hover_text(patient);
                        });
                        row.col(|ui| {
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(components::semibold(&line.name)).truncate(),
                                )
                                .on_hover_text(&line.name);
                                let dose =
                                    format!("{} {}", line.dose.trim(), line.instructions.trim())
                                        .trim()
                                        .to_owned();
                                if !dose.is_empty() {
                                    components::caption(ui, &dose);
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if !allergy.is_empty() {
                                        status_badge(ui, &format!("ALLERGY: {allergy}"));
                                    }
                                    if let Some(allergen) = state.allergy_conflict(&line.name) {
                                        status_badge(
                                            ui,
                                            &format!("CHECK ALLERGY: {allergen} vs {}", line.name),
                                        );
                                    }
                                    if let Some(word) = stock.as_deref() {
                                        if !word.is_empty() {
                                            if word.starts_with("Stock ") {
                                                components::caption(ui, word);
                                            } else {
                                                status_badge(ui, word);
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        row.col(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                status_badge(ui, line.status());
                                if line.quantity_given > 0 && left > 0 {
                                    status_badge(ui, &format!("Part given · {left} left"));
                                }
                                if expired {
                                    status_badge(ui, "Expired · do not give");
                                }
                                if pay_first {
                                    components::caption(ui, "Pay at counter first");
                                }
                            });
                        });
                        row.col(|ui| {
                            if line.quantity_prescribed > 0 {
                                // Wrapped so the caption and field drop to a
                                // second line instead of overflowing the cell.
                                ui.horizontal_wrapped(|ui| {
                                    components::caption(ui, "Give:");
                                    let draft =
                                        state.give_drafts.entry(line.id.clone()).or_default();
                                    text_field(ui, draft, &left.to_string(), 70.0);
                                    components::caption(ui, &format!("of {left} left"));
                                });
                            }
                        });
                        row.col(|ui| {
                            let palette = theme::current(ui.ctx());
                            let can_give = !expired && !pay_first;
                            // Stacked: side by side these two buttons need
                            // ~210px and overflowed a narrow center column.
                            ui.vertical(|ui| {
                                if ui
                                    .add_enabled(
                                        can_give,
                                        egui::Button::new("Give medicine")
                                            .fill(egui::Color32::from(palette.surface))
                                            .stroke(egui::Stroke::new(
                                                1.0,
                                                egui::Color32::from(palette.border_strong),
                                            ))
                                            .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
                                            .min_size(egui::vec2(140.0, 40.0)),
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
                                            state.pin(visit_id)?;
                                            if !draft.trim().is_empty() {
                                                state.give_drafts.insert(line.id.clone(), draft);
                                            }
                                        }
                                        state.give_medicine(line)
                                    })();
                                    if let Err(e) = give {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                                if quiet_button(ui, "Open").clicked() {
                                    if let Err(e) = state.pin(visit_id) {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            });
                        });
                    });
                });
        });
    }
}
