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
                    "Mark a service No charge when it is free. Editing a price or cost never changes an old visit.",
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
            service_form(ui, state);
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

        ui.add_space(10.0);
        components::section_title(ui, "Suggested tests & medicines");
        components::caption(
            ui,
            "Tests and medicines clinics commonly offer. Add the ones you offer and set your price.",
        );
        let lab_hits = state.terminology.search_lab_tests("").unwrap_or_default();
        let drug_hits = state.terminology.search_drugs("").unwrap_or_default();
        components::card(ui, |ui| {
            for hit in &lab_hits {
                suggestion_row(
                    ui,
                    state,
                    owner,
                    &hit.name,
                    &hit.synonyms,
                    &hit.code,
                    "lab",
                    hit.catalog_ref.as_deref(),
                );
            }
            for hit in &drug_hits {
                suggestion_row(
                    ui,
                    state,
                    owner,
                    &hit.name,
                    &hit.synonyms,
                    &hit.code,
                    "drug",
                    hit.catalog_ref.as_deref(),
                );
            }
            if lab_hits.is_empty() && drug_hits.is_empty() {
                components::caption(ui, "No suggestions available.");
            }
        });
    }
}

fn service_form(ui: &mut egui::Ui, state: &mut State) {
    components::card(ui, |ui| {
        ui.label(components::semibold(if state.svc_edit_id.is_some() {
            "Edit service"
        } else if state.svc_suggest.is_some() {
            "Add to your catalog"
        } else {
            "New service"
        }));
        text_field(ui, &mut state.svc_name, "Name", 260.0);
        if state.svc_suggest.is_some() {
            status_badge(ui, &state.svc_kind.clone());
        } else {
            ui.horizontal_wrapped(|ui| {
                for kind in ["consultation", "lab", "drug", "service"] {
                    if ui.selectable_label(state.svc_kind == kind, kind).clicked() {
                        state.svc_kind = kind.to_owned();
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            text_field(ui, &mut state.svc_price, "Price", 140.0);
            text_field(ui, &mut state.svc_cost, "Our cost", 140.0);
        });
        ui.checkbox(&mut state.svc_no_charge, "No charge \u{2014} free");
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
        let save_label = if state.svc_suggest.is_some() {
            format!("Add {}", state.svc_name)
        } else {
            "Save service".to_owned()
        };
        ui.horizontal(|ui| {
            if components::primary_button(ui, &save_label).clicked() {
                if let Err(e) = state.save_service() {
                    state.notice = Some(e.to_string());
                }
            }
            if ui.button("Cancel").clicked() {
                state.close_service_form();
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn suggestion_row(
    ui: &mut egui::Ui,
    state: &mut State,
    owner: bool,
    name: &str,
    synonyms: &str,
    code: &str,
    kind: &str,
    catalog_ref: Option<&str>,
) {
    let offered_id = catalog_ref
        .filter(|id| state.services.iter().any(|svc| &svc.id == id))
        .map(str::to_owned)
        .or_else(|| {
            state
                .services
                .iter()
                .find(|svc| {
                    svc.kind == kind
                        && (svc.name.eq_ignore_ascii_case(name)
                            || name.to_lowercase().contains(&svc.name.to_lowercase()))
                })
                .map(|svc| svc.id.clone())
        });
    ui.horizontal_wrapped(|ui| {
        ui.label(components::semibold(name));
        status_badge(ui, kind);
        if !synonyms.is_empty() {
            components::caption(ui, &format!("also called {synonyms}"));
        }
        match &offered_id {
            Some(id) => {
                status_badge(ui, "Offered");
                if owner && ui.button("Edit").clicked() {
                    let id = id.clone();
                    state.edit_service(&id);
                }
            }
            None => {
                if owner && ui.button("Add\u{2026}").clicked() {
                    state.close_service_form();
                    state.show_svc_form = false;
                    state.svc_edit_id = None;
                    state.svc_name = name.to_owned();
                    state.svc_kind = kind.to_owned();
                    state.svc_price.clear();
                    state.svc_cost.clear();
                    state.svc_no_charge = false;
                    state.svc_collect_before = kind == "lab";
                    state.svc_requires_prescription = false;
                    state.svc_stock.clear();
                    state.svc_expiry.clear();
                    state.svc_suggest = Some(code.to_owned());
                }
            }
        }
    });
    if offered_id.is_none() && state.svc_suggest.as_deref() == Some(code) {
        ui.indent(("suggest", code), |ui| service_form(ui, state));
    }
    ui.separator();
}
