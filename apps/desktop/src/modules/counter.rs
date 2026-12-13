use super::{
    Module, chip_toggle, danger_button, hint, primary_button, quiet_button, secondary_button,
    secondary_sized, status_badge, text_field,
};
use crate::state::{ModuleId, State};
use egui_extras::{Column, TableBuilder};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::tokens::{SPACING, TYPE};
use ui_shell::egui;

pub struct Counter;

impl Module for Counter {
    fn id(&self) -> ModuleId {
        ModuleId::Counter
    }
    fn icon(&self) -> Icon {
        Icon::MONEY
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        hint(
            ui,
            "counter",
            "Open a patient, select items, take payment. Lab and Pharmacy have their own screens.",
            state,
        );

        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, "Serve next").clicked() {
                if let Err(e) = state.serve_next() {
                    state.notice = Some(e.to_string());
                }
            }
            components::caption(ui, "Counter · the only place money is taken");
        });

        if state.handover_block {
            components::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let count = state
                        .visible_lines()
                        .iter()
                        .filter(|l| l.needs_payment())
                        .count();
                    ui.label(components::semibold(format!(
                        "{count} item(s) still to pay"
                    )));
                    for line in state.lines.iter().filter(|l| l.needs_payment()) {
                        ui.label(format!(
                            "{} · {}",
                            line.name,
                            state.money(line.remaining_minor())
                        ));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, "Take payment").clicked() {
                        state.select_all_to_pay();
                        if state.tender.trim().is_empty() {
                            state.tender = state.amount_due().to_string();
                        }
                        state.handover_block = false;
                        if let Err(e) = state.take_payment() {
                            state.notice = Some(e.to_string());
                        }
                    }
                    if secondary_sized(ui, "Treat now, pay later", 210.0).clicked() {
                        if let Err(e) = state.pay_later() {
                            state.notice = Some(e.to_string());
                        }
                    }
                });
            });
            ui.add_space(SPACING.sm);
        }

        components::section_title(ui, "Waiting to pay");
        let queue = state.counter_queue();
        if queue.is_empty() {
            components::empty_state(ui, "Nothing to pay", "Unpaid items will appear here.");
        } else {
            components::card(ui, |ui| {
                TableBuilder::new(ui)
                    .id_salt("counter_queue")
                    .striped(true)
                    .resizable(false)
                    .column(Column::initial(140.0).at_least(96.0))
                    .column(Column::remainder())
                    .column(Column::initial(130.0).at_least(96.0))
                    .column(Column::initial(110.0).at_least(80.0))
                    .column(Column::initial(96.0).at_least(80.0))
                    .header(32.0, |mut header| {
                        header.col(|ui| components::table_header(ui, "Patient"));
                        header.col(|ui| components::table_header(ui, "Item"));
                        header.col(|ui| components::table_header(ui, "Status"));
                        header.col(|ui| components::table_header(ui, "Amount due"));
                        header.col(|ui| components::table_header(ui, ""));
                    })
                    .body(|body| {
                        body.rows(40.0, queue.len(), |mut row| {
                            let (visit_id, patient, line) = &queue[row.index()];
                            row.col(|ui| {
                                let marker = if line.visit_id
                                    == state.pinned_visit.as_deref().unwrap_or("")
                                {
                                    "▸ "
                                } else {
                                    ""
                                };
                                let label = components::numeric(format!("{marker}{patient}"));
                                ui.add(egui::Label::new(label).truncate())
                                    .on_hover_text(patient);
                            });
                            row.col(|ui| {
                                ui.add(
                                    egui::Label::new(components::semibold(&line.name)).truncate(),
                                )
                                .on_hover_text(&line.name);
                            });
                            row.col(|ui| {
                                status_badge(ui, line.status());
                            });
                            row.col(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(components::numeric(
                                            state.money(line.remaining_minor()),
                                        ));
                                    },
                                );
                            });
                            row.col(|ui| {
                                if secondary_button(ui, "Open").clicked() {
                                    if let Err(e) = state.pin(visit_id) {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            });
                        });
                    });
            });
        }

        ui.add_space(SPACING.md);
        components::section_title(ui, "Take payment");
        if state.pinned_visit.is_none() {
            components::empty_state(ui, "No patient open", "Tap Open on a row above.");
            return;
        }
        let lines = state.lines.clone();
        components::card(ui, |ui| {
            for line in &lines {
                // Wrapped: a long item name plus its status badge and amount
                // overflowed the center on a narrow window.
                ui.horizontal_wrapped(|ui| {
                    let mut checked = state.selected.contains(&line.id);
                    if ui.checkbox(&mut checked, line.name.as_str()).changed() {
                        state.toggle(&line.id);
                    }
                    status_badge(ui, line.status());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(components::numeric(state.money(line.remaining_minor())));
                    });
                });
            }
            ui.horizontal(|ui| {
                if quiet_button(ui, "Select all to pay").clicked() {
                    state.select_all_to_pay();
                }
                if secondary_button(ui, "Undo last payment").clicked() {
                    if let Err(e) = state.undo_payment() {
                        state.notice = Some(e.to_string());
                    }
                }
                if secondary_button(ui, "Print receipt").clicked() {
                    match crate::print::send_receipt(&*state) {
                        Ok(route) => state.notice = Some(route.message()),
                        Err(e) => state.notice = Some(e.to_string()),
                    }
                }
            });
        });

        let due = state.amount_due();
        ui.horizontal(|ui| {
            ui.label(components::semibold("Amount due"));
            ui.label(components::numeric(state.money(due)).size(TYPE.total));
        });
        ui.horizontal_wrapped(|ui| {
            for (label, method) in [
                ("Cash", "cash"),
                ("Mobile money", "mobile_money"),
                ("On account", "on_account"),
            ] {
                let selected = state.method == method;
                if chip_toggle(ui, label, selected) {
                    state.method = method.to_owned();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for minor in [1_000, 2_000, 5_000, 10_000] {
                if secondary_button(ui, &state.money(minor)).clicked() {
                    state.tender = minor.to_string();
                }
            }
            if due > 0 && secondary_button(ui, &format!("Exact {}", state.money(due))).clicked() {
                state.tender = due.to_string();
            }
        });
        text_field(ui, &mut state.tender, "Amount received", 200.0);

        ui.add_space(SPACING.sm);
        ui.horizontal_wrapped(|ui| {
            // One filled primary per view: while the handover card above is
            // showing its own Take payment, this one steps down to secondary.
            let take_clicked = if state.handover_block {
                secondary_button(ui, "Take payment").clicked()
            } else {
                primary_button(ui, "Take payment").clicked()
            };
            if take_clicked {
                if let Err(e) = state.take_payment() {
                    state.notice = Some(e.to_string());
                }
            }
            if danger_button(ui, "Waive").clicked() {
                if let Err(e) = state.waive_selected() {
                    state.notice = Some(e.to_string());
                }
            }
            if secondary_button(ui, "Done").clicked() {
                if let Err(e) = state.done() {
                    state.notice = Some(e.to_string());
                }
            }
        });
    }
}
