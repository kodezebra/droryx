use super::{Module, status_badge, text_field};
use crate::state::{ModuleId, Role, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::TYPE;
use ui_shell::egui;

pub struct Services;

impl Module for Services {
    fn id(&self) -> ModuleId {
        ModuleId::Services
    }
    fn icon(&self) -> Icon {
        Icon::named("package").unwrap_or(Icon::BOXES)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let owner = state.role() == Role::Owner;
        components::section_title(ui, "Services & fees");
        let muted = theme::current(ui.ctx()).text_muted;
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "A price of zero reads No charge. Editing a price or cost never changes an old visit.",
                )
                .size(TYPE.small)
                .color(muted),
            )
            .wrap(),
        );
        if owner {
            ui.add_space(8.0);
            if ui
                .add_sized([150.0, 44.0], egui::Button::new("+ Add service"))
                .clicked()
            {
                state.new_service();
            }
        }

        if state.show_svc_form && owner {
            ui.add_space(10.0);
            components::card(ui, |ui| {
                ui.label(components::semibold(if state.svc_edit_id.is_some() {
                    "Edit service"
                } else {
                    "New service"
                }));
                text_field(ui, &mut state.svc_name, "Name", 260.0);
                ui.horizontal_wrapped(|ui| {
                    for kind in ["consultation", "lab", "drug", "service"] {
                        if ui.selectable_label(state.svc_kind == kind, kind).clicked() {
                            state.svc_kind = kind.to_owned();
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    text_field(ui, &mut state.svc_price, "Price", 140.0);
                    text_field(ui, &mut state.svc_cost, "Our cost", 140.0);
                });
                if state.svc_kind == "drug" {
                    ui.horizontal_wrapped(|ui| {
                        text_field(ui, &mut state.svc_stock, "Stock on hand", 140.0);
                        text_field(ui, &mut state.svc_expiry, "Expiry (YYYY-MM-DD)", 180.0);
                    });
                    components::caption(ui, "Leave stock blank if not tracked yet.");
                }
                ui.checkbox(&mut state.svc_collect_before, "Collect before the service");
                ui.checkbox(&mut state.svc_requires_prescription, "Needs a prescription");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if components::primary_button(ui, "Save service").clicked() {
                        if let Err(e) = state.save_service() {
                            state.notice = Some(e.to_string());
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        state.show_svc_form = false;
                    }
                });
            });
        }

        ui.add_space(10.0);
        let services = state.services.clone();
        components::card(ui, |ui| {
            for s in services {
                ui.horizontal_wrapped(|ui| {
                    ui.label(components::semibold(&s.name));
                    status_badge(ui, &s.kind);
                    if s.collect_before {
                        status_badge(ui, "before");
                    }
                    if s.requires_prescription {
                        status_badge(ui, "Rx");
                    }
                    if s.kind == "drug" {
                        let today = crate::db::today_iso();
                        if let Some(word) = s.stock_word(&today) {
                            status_badge(ui, &word);
                        } else if let Some(stock) = s.stock_on_hand {
                            status_badge(ui, &format!("Stock {stock}"));
                        }
                    }
                    if owner {
                        let id = s.id.clone();
                        ui.menu_button("⋯", |ui| {
                            if ui.button("Edit").clicked() {
                                state.edit_service(&id);
                                ui.close();
                            }
                            if ui.button("Archive").clicked() {
                                if let Err(e) = state.archive_service(&id) {
                                    state.notice = Some(e.to_string());
                                }
                                ui.close();
                            }
                        });
                    }
                });
                ui.indent(("service", &s.id), |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "Price {} · Our cost {} · Margin {}",
                                state.money(s.price_minor),
                                state.money(s.cost_minor),
                                state.money(s.price_minor - s.cost_minor),
                            ))
                            .size(TYPE.small)
                            .color(muted),
                        )
                        .wrap(),
                    );
                });
                ui.separator();
            }
        });
    }
}
