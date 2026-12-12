use super::{Module, hint, status_badge, text_field};
use crate::state::{ModuleId, State, Station};
use ui_kit::components;
use ui_kit::icons::Icon;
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
            "Open a patient, select items, take payment, then deliver.",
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
            let caption = match state.station {
                Station::Lab => "Lab station · take samples",
                Station::Pharmacy => "Pharmacy station · dispense medicines",
                _ => "One counter · any order",
            };
            components::caption(ui, caption);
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
                    if ui
                        .add_sized([150.0, 44.0], egui::Button::new("Take payment"))
                        .clicked()
                    {
                        state.select_all_to_pay();
                        state.handover_block = false;
                    }
                    if ui
                        .add_sized([210.0, 44.0], egui::Button::new("Treat now, pay later"))
                        .clicked()
                    {
                        if let Err(e) = state.pay_later() {
                            state.notice = Some(e.to_string());
                        }
                    }
                });
            });
            ui.add_space(8.0);
        }

        components::section_title(ui, "To serve");
        let kind = state.station_kind();
        let open: Vec<_> = state
            .open_lines
            .iter()
            .filter(|(_, _, line)| kind.is_none_or(|k| line.kind == k))
            .cloned()
            .collect();
        if open.is_empty() {
            components::empty_state(ui, "Nothing waiting", "Check in a patient to begin.");
        } else {
            components::card(ui, |ui| {
                for (visit_id, patient, line) in open {
                    ui.horizontal(|ui| {
                        if line.visit_id == state.pinned_visit.as_deref().unwrap_or("") {
                            ui.label("▸");
                        }
                        ui.label(components::numeric(&patient));
                        ui.label(&line.name);
                        status_badge(ui, &line.kind);
                        status_badge(ui, line.status());
                        if line.collect_before && line.needs_payment() {
                            components::caption(ui, "Take payment first");
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let can_deliver = if line.collect_before {
                                !line.needs_payment()
                            } else {
                                true
                            };
                            let action = match state.station {
                                Station::Lab => "Sample taken",
                                Station::Pharmacy => "Dispensed",
                                _ => "Deliver",
                            };
                            if ui
                                .add_enabled(can_deliver, egui::Button::new(action))
                                .clicked()
                            {
                                if let Err(e) = state.deliver(&line.id) {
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
                }
            });
        }

        ui.add_space(10.0);
        components::section_title(ui, "Take payment");
        if state.pinned_visit.is_none() {
            components::empty_state(ui, "No patient open", "Tap Open on a row above.");
            return;
        }
        let lines = state.visible_lines();
        components::card(ui, |ui| {
            for line in &lines {
                ui.horizontal(|ui| {
                    let mut checked = state.selected.contains(&line.id);
                    if ui.checkbox(&mut checked, "").changed() {
                        state.toggle(&line.id);
                    }
                    ui.label(&line.name);
                    status_badge(ui, line.status());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(components::numeric(state.money(line.remaining_minor())));
                    });
                });
            }
            ui.horizontal(|ui| {
                if ui.button("Select all to pay").clicked() {
                    state.select_all_to_pay();
                }
                if ui.button("Undo last payment").clicked() {
                    if let Err(e) = state.undo_payment() {
                        state.notice = Some(e.to_string());
                    }
                }
            });
        });

        let due = state.amount_due();
        ui.horizontal(|ui| {
            ui.label(components::semibold("Amount due"));
            ui.label(components::numeric(state.money(due)).size(28.0));
        });
        ui.horizontal_wrapped(|ui| {
            for (label, method) in [
                ("Cash", "cash"),
                ("Mobile money", "mobile_money"),
                ("On account", "on_account"),
            ] {
                let selected = state.method == method;
                if ui.selectable_label(selected, label).clicked() {
                    state.method = method.to_owned();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for minor in [1_000, 2_000, 5_000, 10_000] {
                if ui.button(state.money(minor)).clicked() {
                    state.tender = minor.to_string();
                }
            }
            if due > 0 && ui.button(format!("Exact {}", state.money(due))).clicked() {
                state.tender = due.to_string();
            }
        });
        text_field(ui, &mut state.tender, "Amount received", 200.0);

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if components::primary_button(ui, "Take payment").clicked() {
                if let Err(e) = state.take_payment() {
                    state.notice = Some(e.to_string());
                }
            }
            if ui
                .add_sized([110.0, 44.0], egui::Button::new("Waive"))
                .clicked()
            {
                if let Err(e) = state.waive_selected() {
                    state.notice = Some(e.to_string());
                }
            }
            if ui
                .add_sized([90.0, 44.0], egui::Button::new("Done"))
                .clicked()
            {
                if let Err(e) = state.done() {
                    state.notice = Some(e.to_string());
                }
            }
        });
    }
}
