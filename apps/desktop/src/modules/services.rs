use super::{
    Module, chip_toggle, danger_button, primary_button, quiet_button, secondary_button,
    secondary_sized, status_badge, text_field,
};
use crate::state::{ModuleId, Role, State};
use egui_extras::{Column, TableBuilder};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::SPACING;
use ui_kit::tokens::{RADII, TYPE};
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
        if owner {
            letterhead(ui, state);
            ui.add_space(SPACING.md);
        }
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
            ui.add_space(SPACING.sm);
            if primary_button(ui, "+ Add service").clicked() {
                state.new_service();
            }
        }

        if state.show_svc_form && owner {
            ui.add_space(SPACING.md);
            if state.svc_jump_to_form {
                ui.scroll_to_cursor(Some(egui::Align::Min));
                state.svc_jump_to_form = false;
            }
            service_form(ui, state);
        }

        ui.add_space(SPACING.md);
        components::section_title(ui, "You offer");
        let list_before = state.svc_list_query.clone();
        let width = ui.available_width();
        components::search_field_sized(
            ui,
            &mut state.svc_list_query,
            "Search what you offer — e.g. CBC, Artemether",
            width,
            40.0,
        );
        if state.svc_list_query != list_before {
            state.svc_list_limit = 10;
        }
        let list_query = state.svc_list_query.trim().to_lowercase();
        let services: Vec<_> = state
            .services
            .iter()
            .filter(|svc| list_query.is_empty() || svc.name.to_lowercase().contains(&list_query))
            .cloned()
            .collect();
        let total = services.len();
        let visible: Vec<_> = services.into_iter().take(state.svc_list_limit).collect();
        let shown = visible.len();
        components::card(ui, |ui| {
            if visible.is_empty() {
                components::caption(
                    ui,
                    if total == 0 && list_query.is_empty() {
                        "Nothing here yet — add a service above or pick from the suggestions below."
                    } else {
                        "No matches for your search."
                    },
                );
            }
            if !visible.is_empty() {
                let today = crate::db::today_iso();
                TableBuilder::new(ui)
                    .id_salt("services_catalog")
                    .striped(true)
                    .resizable(false)
                    .column(Column::remainder())
                    .column(Column::initial(130.0).at_least(80.0))
                    .column(Column::initial(100.0).at_least(64.0))
                    .column(Column::initial(100.0).at_least(64.0))
                    .column(Column::initial(100.0).at_least(64.0))
                    .column(Column::initial(150.0).at_least(120.0))
                    .header(32.0, |mut header| {
                        header.col(|ui| components::table_header(ui, "Service"));
                        header.col(|ui| components::table_header(ui, "Kind"));
                        header.col(|ui| components::table_header(ui, "Price"));
                        header.col(|ui| components::table_header(ui, "Our cost"));
                        header.col(|ui| components::table_header(ui, "Margin"));
                        header.col(|ui| components::table_header(ui, ""));
                    })
                    .body(|body| {
                        // The Kind cell may wrap several badges and the
                        // action cell stacks Edit over Archive, so compact
                        // 40px rows would clip them on a narrow center.
                        body.rows(72.0, visible.len(), |mut row| {
                            let s = &visible[row.index()];
                            row.col(|ui| {
                                ui.add(egui::Label::new(components::semibold(&s.name)).truncate())
                                    .on_hover_text(&s.name);
                            });
                            row.col(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    status_badge(ui, &s.kind);
                                    if s.collect_before {
                                        status_badge(ui, "before");
                                    }
                                    if s.requires_prescription {
                                        status_badge(ui, "Rx");
                                    }
                                    if s.kind == "drug" {
                                        if let Some(word) = s.stock_word(&today) {
                                            status_badge(ui, &word);
                                        } else if let Some(stock) = s.stock_on_hand {
                                            status_badge(ui, &format!("Stock {stock}"));
                                        }
                                    }
                                });
                            });
                            row.col(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if s.price_minor == 0 {
                                            ui.label(components::semibold("No charge"));
                                        } else {
                                            ui.label(components::numeric(
                                                state.money(s.price_minor),
                                            ));
                                        }
                                    },
                                );
                            });
                            row.col(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(components::numeric(state.money(s.cost_minor)));
                                    },
                                );
                            });
                            row.col(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(components::numeric(
                                            state.money(s.price_minor - s.cost_minor),
                                        ));
                                    },
                                );
                            });
                            row.col(|ui| {
                                if owner {
                                    let id = s.id.clone();
                                    let edit_icon =
                                        Icon::named("settings-2").unwrap_or(Icon::SETTINGS);
                                    let palette = theme::current(ui.ctx());
                                    let ink = egui::Color32::from(palette.text);
                                    // Stacked so the pair fits a narrow action
                                    // column instead of overflowing it.
                                    ui.vertical(|ui| {
                                        let resp = ui.add(
                                            egui::Button::image_and_text(
                                                edit_icon.image(18.0, ink),
                                                "Edit",
                                            )
                                            .fill(egui::Color32::from(palette.surface))
                                            .stroke(egui::Stroke::new(
                                                1.0,
                                                egui::Color32::from(palette.border_strong),
                                            ))
                                            .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
                                            .min_size(egui::vec2(0.0, 34.0)),
                                        );
                                        let clicked = resp.clicked();
                                        resp.on_hover_text(format!("Edit {}", s.name));
                                        if clicked {
                                            state.edit_service(&id);
                                        }
                                        if danger_button(ui, "Archive").clicked() {
                                            if let Err(e) = state.archive_service(&id) {
                                                state.notice = Some(e.to_string());
                                            }
                                        }
                                    });
                                }
                            });
                        });
                    });
            }
            if total > state.svc_list_limit {
                if secondary_sized(ui, "Show more", 160.0).clicked() {
                    state.svc_list_limit += 10;
                }
            }
            if shown > 0 {
                components::caption(ui, &format!("Showing {shown} of {total}"));
            }
        });

        ui.add_space(SPACING.md);
        components::section_title(ui, "Suggested tests & medicines");
        components::caption(
            ui,
            "Tests and medicines clinics commonly offer. Add the ones you offer and set your price.",
        );
        let suggest_before = (
            state.svc_suggest_query.clone(),
            state.svc_suggest_scope.clone(),
        );
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [
                ("All", None),
                ("Tests", Some("Labs")),
                ("Medicines", Some("Rx")),
            ] {
                if chip_toggle(ui, label, state.svc_suggest_scope.as_deref() == value) {
                    state.svc_suggest_scope = value.map(str::to_owned);
                }
            }
        });
        let width = ui.available_width();
        components::search_field_sized(
            ui,
            &mut state.svc_suggest_query,
            "Search tests or medicines — e.g. CBC, panadol",
            width,
            40.0,
        );
        if (
            state.svc_suggest_query.as_str(),
            state.svc_suggest_scope.as_deref(),
        ) != (suggest_before.0.as_str(), suggest_before.1.as_deref())
        {
            state.svc_suggest_limit = 10;
            state.svc_suggest = None;
            state.show_svc_form = false;
        }
        let limit = state.svc_suggest_limit;
        let scope = state.svc_suggest_scope.clone();
        let lab_hits = if scope.as_deref() == Some("Rx") {
            Vec::new()
        } else {
            state
                .terminology
                .search_lab_tests(&state.svc_suggest_query, limit)
                .unwrap_or_default()
        };
        let drug_hits = if scope.as_deref() == Some("Labs") {
            Vec::new()
        } else {
            state
                .terminology
                .search_drugs(&state.svc_suggest_query, limit)
                .unwrap_or_default()
        };
        let has_more = lab_hits.len() >= limit || drug_hits.len() >= limit;
        type Row = (
            String,
            String,
            String,
            &'static str,
            Option<String>,
            Option<String>,
        );
        let mut not_offered: Vec<Row> = Vec::new();
        let mut offered: Vec<Row> = Vec::new();
        for hit in &lab_hits {
            let oid = offered_service_id(state, "lab", &hit.name, hit.catalog_ref.as_deref());
            let row = (
                hit.name.clone(),
                hit.synonyms.clone(),
                hit.code.clone(),
                "lab",
                hit.catalog_ref.clone(),
                oid.clone(),
            );
            if oid.is_some() {
                offered.push(row)
            } else {
                not_offered.push(row)
            }
        }
        for hit in &drug_hits {
            let oid = offered_service_id(state, "drug", &hit.name, hit.catalog_ref.as_deref());
            let row = (
                hit.name.clone(),
                hit.synonyms.clone(),
                hit.code.clone(),
                "drug",
                hit.catalog_ref.clone(),
                oid.clone(),
            );
            if oid.is_some() {
                offered.push(row)
            } else {
                not_offered.push(row)
            }
        }
        let shown = not_offered.len();
        components::card(ui, |ui| {
            if not_offered.is_empty() && offered.is_empty() {
                components::caption(ui, "No suggestions match your search.");
            }
            for (name, synonyms, code, kind, _catalog_ref, oid) in &not_offered {
                suggestion_row(ui, state, owner, name, synonyms, code, kind, oid.as_deref());
            }
            if has_more {
                if secondary_sized(ui, "Show more", 160.0).clicked() {
                    state.svc_suggest_limit += 10;
                }
            }
            if !offered.is_empty() {
                let label = format!("Already offered ({})", offered.len());
                if chip_toggle(ui, &label, state.svc_suggest_expanded) {
                    state.svc_suggest_expanded = !state.svc_suggest_expanded;
                }
                if state.svc_suggest_expanded {
                    for (name, synonyms, code, kind, _catalog_ref, oid) in &offered {
                        suggestion_row(
                            ui,
                            state,
                            owner,
                            name,
                            synonyms,
                            code,
                            kind,
                            oid.as_deref(),
                        );
                    }
                }
            }
            if shown > 0 {
                components::caption(ui, &format!("Showing {shown} to add"));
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
                    if chip_toggle(ui, kind, state.svc_kind == kind) {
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
        ui.add_space(SPACING.sm);
        let save_label = if state.svc_suggest.is_some() {
            format!("Add {}", state.svc_name)
        } else {
            "Save service".to_owned()
        };
        ui.horizontal(|ui| {
            if primary_button(ui, &save_label).clicked() {
                if let Err(e) = state.save_service() {
                    state.notice = Some(e.to_string());
                }
            }
            if quiet_button(ui, "Cancel").clicked() {
                state.close_service_form();
            }
        });
    });
}

/// The lines printed under the clinic's name. Owner-only, saved as you type:
/// a letterhead is not a decision that needs a second button, and the shell
/// writes settings.json once at the end of the frame.
fn letterhead(ui: &mut egui::Ui, state: &mut State) {
    components::section_title(ui, "Clinic details (printed letterhead)");
    components::caption(
        ui,
        "Saved as you type. Prints on receipts, prescriptions and results.",
    );
    let mut name = state.settings.clinic_name.clone().unwrap_or_default();
    if text_field(ui, &mut name, "Clinic name", 240.0).changed() {
        state.settings.clinic_name = Some(name);
        state.settings_dirty = true;
    }
    ui.horizontal_wrapped(|ui| {
        if text_field(ui, &mut state.settings.address, "Address", 240.0).changed() {
            state.settings_dirty = true;
        }
        if text_field(ui, &mut state.settings.phone, "Phone", 150.0).changed() {
            state.settings_dirty = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        if text_field(ui, &mut state.settings.tax_number, "Tax / TIN", 150.0).changed() {
            state.settings_dirty = true;
        }
        if text_field(ui, &mut state.settings.footer, "Footer line", 240.0).changed() {
            state.settings_dirty = true;
        }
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
    offered_id: Option<&str>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(components::semibold(name));
        status_badge(ui, kind);
        if !synonyms.is_empty() {
            components::caption(ui, &format!("also called {synonyms}"));
        }
        match offered_id {
            Some(id) => {
                status_badge(ui, "Offered");
                if owner && secondary_button(ui, "Edit").clicked() {
                    state.edit_service(id);
                }
            }
            None => {
                if owner && secondary_button(ui, "Add…").clicked() {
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

fn offered_service_id(
    state: &State,
    kind: &str,
    name: &str,
    catalog_ref: Option<&str>,
) -> Option<String> {
    catalog_ref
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
        })
}
