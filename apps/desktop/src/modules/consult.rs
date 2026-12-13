use super::{
    Module, chip_toggle, primary_button, quiet_button, secondary_button, secondary_sized,
    status_badge, text_field,
};
use crate::shell::underline_tabs;
use crate::state::{ICD10, ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::{RADII, SPACING};
use ui_shell::egui;

const SYMPTOMS: [&str; 8] = [
    "Fever",
    "Cough",
    "Headache",
    "Fatigue",
    "Nausea",
    "Body aches",
    "Rash",
    "Abdominal pain",
];

/// The doctor screen is one column with one tab row. `chart_tab` is reused as
/// the top-level selection: Today is the active work, the rest are reference.
pub(crate) const CONSULT_TAB_TODAY: usize = 0;
pub(crate) const CONSULT_TAB_LABS: usize = 2;
pub(crate) const CONSULT_TAB_MEDS: usize = 3;

pub struct Consult;

impl Module for Consult {
    fn id(&self) -> ModuleId {
        ModuleId::Consult
    }
    fn icon(&self) -> Icon {
        Icon::named("stethoscope").unwrap_or(Icon::DOCUMENT)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        super::hint(
            ui,
            "consult",
            "Tap symptoms, find a diagnosis, add tests and medicine, then sign.",
            state,
        );

        let Some(encounter) = state.active_encounter() else {
            components::empty_state_fill(
                ui,
                "No visit open",
                "Open a patient from the lobby and send them to the doctor.",
            );
            return;
        };

        // Permanent patient context: name, second identifier, allergy.
        ui.horizontal_wrapped(|ui| {
            ui.label(components::semibold(format!(
                "{} · {} y · {} · #{}",
                encounter.patient_name,
                state
                    .pinned_patient
                    .as_ref()
                    .and_then(|patient| patient.age)
                    .unwrap_or(0),
                encounter.encounter_type,
                encounter.queue_no
            )));
            if let Some(patient) = &state.pinned_patient {
                if !patient.allergies.is_empty() {
                    status_badge(ui, &format!("ALLERGY: {}", patient.allergies));
                }
            }
        });
        ui.add_space(SPACING.sm);

        // An abnormal result is the one thing that may change the plan, so it
        // is said in words before the note is read.
        if let Some(result) = state.abnormal_result.clone() {
            super::result_callout(ui, state, &result);
            ui.add_space(SPACING.sm);
        }

        // One column, one tab row. The old two-column split widened the
        // workspace until the right pane painted under the patient rail;
        // a single tab strip keeps the doctor's work in the center.
        let tabs = [
            (
                "Today".to_owned(),
                Icon::named("clipboard").unwrap_or(Icon::RECEIPT),
            ),
            (
                "Past".to_owned(),
                Icon::named("calendar").unwrap_or(Icon::DASHBOARD),
            ),
            (
                "Labs".to_owned(),
                Icon::named("microscope").unwrap_or(Icon::BOXES),
            ),
            (
                "Meds".to_owned(),
                Icon::named("pill").unwrap_or(Icon::PACKAGE),
            ),
        ];
        if let Some(next) =
            underline_tabs(ui, egui::Id::new("consult_view"), &tabs, state.chart_tab)
        {
            state.chart_tab = next;
        }
        ui.add_space(SPACING.sm);
        if state.chart_tab == CONSULT_TAB_TODAY {
            action_pane(ui, state);
        } else {
            reference_pane(ui, state);
        }
    }
}

/// Reference half of the doctor screen: the past that informs today's
/// decision. The top-level tab row picks which slice to read; it is never a
/// second, nested tab strip.
fn reference_pane(ui: &mut egui::Ui, state: &mut State) {
    components::card(ui, |ui| match state.chart_tab {
        CONSULT_TAB_LABS => {
            components::caption(ui, "Laboratory observations, newest last.");
            let labs = crate::db::fhir::observations(
                state.store.conn(),
                &encounter_id(state),
                "laboratory",
            )
            .unwrap_or_default();
            if labs.is_empty() {
                components::empty_state(ui, "No labs yet", "Results appear here when recorded.");
            } else {
                for lab in labs {
                    let flag = super::result_flag_word(&lab.abnormal_flag);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(components::semibold(lab.display_name));
                        if !flag.is_empty() {
                            let palette = theme::current(ui.ctx());
                            let ink = if lab.abnormal_flag == "CRIT" || lab.abnormal_flag == "A" {
                                palette.danger
                            } else {
                                palette.warning
                            };
                            components::badge(ui, flag, ink);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(components::numeric(lab.value_text));
                            if !lab.unit.is_empty() {
                                components::caption(ui, &lab.unit);
                            }
                        });
                    });
                }
            }
        }
        CONSULT_TAB_MEDS => {
            components::caption(ui, "Active medicines from earlier visits.");
            let meds =
                crate::db::fhir::medication_requests(state.store.conn(), &encounter_id(state))
                    .unwrap_or_default();
            if meds.is_empty() {
                components::empty_state(ui, "None", "No active medications on file.");
            } else {
                for med in meds {
                    components::caption(ui, &format!("{} · {}", med.drug_name, med.dosage));
                }
            }
        }
        _ => {
            components::caption(ui, "This and earlier encounters, newest first.");
            let visits = crate::db::visits(state.store.conn(), 0, 30).unwrap_or_default();
            let patient_id = state
                .pinned_patient
                .as_ref()
                .map(|patient| patient.id.as_str());
            let history: Vec<_> = visits
                .iter()
                .filter(|visit| patient_id.is_none_or(|id| visit.patient_id == id))
                .take(8)
                .collect();
            if history.is_empty() {
                components::empty_state(ui, "No past visits", "This is the first visit.");
            } else {
                for visit in history {
                    ui.label(components::semibold(format!(
                        "#{} · {}",
                        visit.queue_no,
                        crate::db::day_label(visit.opened_at)
                    )));
                    components::caption(ui, &visit.reason);
                }
            }
            let vitals = crate::db::fhir::observations(
                state.store.conn(),
                &encounter_id(state),
                "vital-signs",
            )
            .unwrap_or_default();
            if !vitals.is_empty() {
                ui.separator();
                components::caption(ui, "Vitals this visit");
                for vital in vitals {
                    components::caption(
                        ui,
                        &format!(
                            "{}: {} {}",
                            vital.display_name, vital.value_text, vital.unit
                        ),
                    );
                }
            }
        }
    });
}

fn encounter_id(state: &State) -> String {
    state
        .active_encounter()
        .map(|encounter| encounter.id)
        .unwrap_or_default()
}

/// Right pane: everything needed to decide and sign, without leaving the
/// screen. Money is never rendered here.
fn action_pane(ui: &mut egui::Ui, state: &mut State) {
    components::card(ui, |ui| {
        ui.label(components::semibold("Chief complaint & symptoms"));
        ui.horizontal_wrapped(|ui| {
            for symptom in SYMPTOMS {
                let active = state.symptom_chips.iter().any(|entry| entry == symptom);
                if chip_toggle(ui, symptom, active) {
                    state.toggle_symptom(symptom);
                }
            }
        });
        ui.add_space(SPACING.sm);
        components::field_label(ui, "Clinical notes");
        ui.scope(|ui| {
            components::focus_ring(ui);
            ui.add_sized(
                [ui.available_width(), 110.0],
                egui::TextEdit::multiline(&mut state.complaint)
                    .hint_text("Patient presents with…")
                    .margin(egui::Margin::symmetric(10, 8)),
            );
        });
    });

    ui.add_space(SPACING.sm);
    components::card(ui, |ui| {
        ui.label(components::semibold("Diagnosis"));
        components::caption(ui, "Search by clinical term or pick a department.");
        let mut refresh_hits = false;
        ui.horizontal_wrapped(|ui| {
            let depts = [
                "All",
                "General",
                "Cardiology",
                "Endocrinology",
                "Neurology",
                "Orthopedics",
                "Dermatology",
            ];
            for dept in depts {
                let is_all = dept == "All";
                let active = if is_all {
                    state.dx_dept.is_none()
                } else {
                    state.dx_dept.as_deref() == Some(dept)
                };
                if chip_toggle(ui, dept, active) {
                    state.dx_dept = if is_all { None } else { Some(dept.to_owned()) };
                    refresh_hits = true;
                }
            }
        });
        ui.add_space(SPACING.sm);
        let width = ui.available_width();
        let resp = components::search_field_sized(
            ui,
            &mut state.dx_query,
            "Sore throat, high BP, headache…",
            width,
            40.0,
        );
        if resp.changed() || refresh_hits {
            state.dx_hits = state
                .terminology
                .search_diagnoses(&state.dx_query, state.dx_dept.as_deref())
                .unwrap_or_default();
        }
        ui.add_space(SPACING.xs);
        if state.dx_hits.is_empty() {
            components::caption(ui, "No matching diagnosis.");
        }
        for hit in state.dx_hits.iter().take(6).cloned() {
            let selected = state
                .dx_selected
                .as_ref()
                .is_some_and(|s| s.code == hit.code);
            if chip_toggle(ui, &hit.title, selected) {
                state.dx_bundles = state
                    .terminology
                    .get_bundles_for_code(&hit.code)
                    .unwrap_or_default();
                state.dx_selected = Some(hit);
            }
        }
        if let Some(synonyms) = state
            .dx_selected
            .as_ref()
            .map(|dx| dx.synonyms.as_str())
            .filter(|s| !s.is_empty())
        {
            components::caption(ui, &format!("Also known as: {synonyms}"));
        }
        if !state.dx_bundles.is_empty() {
            ui.add_space(SPACING.sm);
            components::caption(ui, "Suggested order bundles:");
            let bundles = state.dx_bundles.clone();
            for bundle in bundles {
                let contents = bundle
                    .items
                    .iter()
                    .map(|item| {
                        format!(
                            "{} · {} ×{}",
                            item.item_kind, item.catalog_ref, item.default_qty
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let tip = if contents.is_empty() {
                    bundle.icd10_code.clone()
                } else {
                    format!("{}\n{}", bundle.icd10_code, contents)
                };
                let button = secondary_sized(ui, &bundle.label, ui.available_width());
                let button = button.on_hover_text(tip);
                if button.clicked() {
                    state.apply_diagnosis_bundle(&bundle);
                }
            }
        }
        let query = state.diagnosis_query.trim().to_lowercase();
        if !query.is_empty() {
            let matches: Vec<_> = ICD10
                .iter()
                .filter(|(code, description)| {
                    code.to_lowercase().contains(&query)
                        || description.to_lowercase().contains(&query)
                })
                .take(6)
                .collect();
            ui.horizontal_wrapped(|ui| {
                for (code, description) in matches {
                    let label = format!("{code} · {description}");
                    if secondary_button(ui, &label).clicked() {
                        state.add_diagnosis(code, description);
                    }
                }
            });
        }
        let mut remove_diagnosis = None;
        for (code, description) in &state.diagnoses {
            let code_owned = code.clone();
            ui.horizontal_wrapped(|ui| {
                status_badge(ui, code);
                ui.label(description);
                if components::icon_button(ui, Icon::CLOSE, 38.0)
                    .on_hover_text("Remove diagnosis")
                    .clicked()
                {
                    remove_diagnosis = Some(code_owned);
                }
            });
        }
        if let Some(code) = remove_diagnosis {
            state.diagnoses.retain(|(existing, _)| existing != &code);
        }
    });

    ui.add_space(SPACING.sm);
    components::card(ui, |ui| {
        ui.label(components::semibold("Tests & Medicines"));
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [("All", None), ("Labs", Some("Labs")), ("Rx", Some("Rx"))] {
                if chip_toggle(ui, label, state.lab_scope.as_deref() == value) {
                    state.lab_scope = value.map(str::to_owned);
                }
            }
        });
        let width = ui.available_width();
        components::search_field_sized(
            ui,
            &mut state.order_query,
            "Type a drug or test — e.g. Coartem, CBC",
            width,
            40.0,
        );
        let query = state.order_query.trim().to_lowercase();
        if !query.is_empty() {
            let scope = state.lab_scope.clone();
            let lab_hits = if scope.as_deref() == Some("Rx") {
                Vec::new()
            } else {
                state
                    .terminology
                    .search_lab_tests(&query, 25)
                    .unwrap_or_default()
            };
            let drug_hits = if scope.as_deref() == Some("Labs") {
                Vec::new()
            } else {
                state
                    .terminology
                    .search_drugs(&query, 25)
                    .unwrap_or_default()
            };
            let services: Vec<_> = state
                .services
                .iter()
                .filter(|svc| {
                    (scope.as_deref() != Some("Labs") || svc.kind == "lab")
                        && (scope.as_deref() != Some("Rx") || svc.kind == "drug")
                })
                .filter(|svc| svc.name.to_lowercase().contains(&query))
                .filter(|svc| {
                    !lab_hits
                        .iter()
                        .any(|h| h.catalog_ref.as_deref() == Some(svc.id.as_str()))
                })
                .filter(|svc| {
                    !drug_hits
                        .iter()
                        .any(|h| h.catalog_ref.as_deref() == Some(svc.id.as_str()))
                })
                .take(6)
                .cloned()
                .collect();
            ui.horizontal_wrapped(|ui| {
                let mut shown = 0usize;
                let lab_cap = if scope.as_deref() == Some("Labs") {
                    6
                } else {
                    3
                };
                for hit in lab_hits.iter().take(lab_cap) {
                    let resp = secondary_button(ui, &format!("+ {} · {}", hit.name, hit.code));
                    let clicked = resp.clicked();
                    if !hit.synonyms.is_empty() {
                        resp.on_hover_text(&hit.synonyms);
                    }
                    shown += 1;
                    if clicked {
                        let svc_id = hit
                            .catalog_ref
                            .clone()
                            .filter(|id| state.services.iter().any(|svc| &svc.id == id))
                            .or_else(|| {
                                state
                                    .services
                                    .iter()
                                    .find(|svc| {
                                        svc.kind == "lab"
                                            && (svc.name.eq_ignore_ascii_case(&hit.name)
                                                || hit
                                                    .name
                                                    .to_lowercase()
                                                    .contains(&svc.name.to_lowercase()))
                                    })
                                    .map(|svc| svc.id.clone())
                            });
                        match svc_id {
                            Some(id) => {
                                if let Err(e) = state.add_order(&id) {
                                    state.notice = Some(e.to_string());
                                }
                            }
                            None => {
                                state.notice = Some(format!(
                                    "No local service mapped for {} · add it in Services",
                                    hit.name
                                ))
                            }
                        }
                    }
                }
                let drug_cap = if scope.as_deref() == Some("Rx") { 6 } else { 3 };
                for hit in drug_hits.iter().take(drug_cap) {
                    let label = match &hit.strength {
                        Some(strength) => format!("+ {} {}", hit.name, strength),
                        None => format!("+ {}", hit.name),
                    };
                    let resp = secondary_button(ui, &label);
                    let clicked = resp.clicked();
                    if !hit.synonyms.is_empty() {
                        resp.on_hover_text(&hit.synonyms);
                    }
                    shown += 1;
                    if clicked {
                        let svc_id = hit
                            .catalog_ref
                            .clone()
                            .filter(|id| state.services.iter().any(|svc| &svc.id == id))
                            .or_else(|| {
                                state
                                    .services
                                    .iter()
                                    .find(|svc| {
                                        svc.kind == "drug"
                                            && (svc.name.eq_ignore_ascii_case(&hit.name)
                                                || hit
                                                    .name
                                                    .to_lowercase()
                                                    .contains(&svc.name.to_lowercase()))
                                    })
                                    .map(|svc| svc.id.clone())
                            });
                        match svc_id {
                            Some(id) => {
                                if let Err(e) = state.add_order(&id) {
                                    state.notice = Some(e.to_string());
                                } else if let Some(draft) = state.order_drafts.last_mut() {
                                    if let Some(dose) = &hit.default_dose {
                                        draft.dose = dose.clone();
                                    }
                                    if let Some(freq) = &hit.default_freq {
                                        draft.frequency = freq.clone();
                                    }
                                    if let Some(days) = hit.default_days {
                                        draft.days = days;
                                    }
                                }
                            }
                            None => {
                                state.notice = Some(format!(
                                    "No local service mapped for {} · add it in Services",
                                    hit.name
                                ))
                            }
                        }
                    }
                }
                for service in services.iter().take(6usize.saturating_sub(shown)) {
                    // No price on the doctor's screen — ever.
                    if secondary_button(ui, &format!("+ {}", service.name)).clicked() {
                        if let Err(e) = state.add_order(&service.id) {
                            state.notice = Some(e.to_string());
                        }
                    }
                }
            });
            let mut unmapped: Vec<String> = Vec::new();
            let lab_cap = if scope.as_deref() == Some("Labs") {
                6
            } else {
                3
            };
            for hit in lab_hits.iter().take(lab_cap) {
                let mapped = hit
                    .catalog_ref
                    .as_ref()
                    .is_some_and(|id| state.services.iter().any(|svc| &svc.id == id))
                    || state.services.iter().any(|svc| {
                        svc.kind == "lab"
                            && (svc.name.eq_ignore_ascii_case(&hit.name)
                                || hit.name.to_lowercase().contains(&svc.name.to_lowercase()))
                    });
                if !mapped {
                    unmapped.push(hit.name.clone());
                }
            }
            let drug_cap = if scope.as_deref() == Some("Rx") { 6 } else { 3 };
            for hit in drug_hits.iter().take(drug_cap) {
                let mapped = hit
                    .catalog_ref
                    .as_ref()
                    .is_some_and(|id| state.services.iter().any(|svc| &svc.id == id))
                    || state.services.iter().any(|svc| {
                        svc.kind == "drug"
                            && (svc.name.eq_ignore_ascii_case(&hit.name)
                                || hit.name.to_lowercase().contains(&svc.name.to_lowercase()))
                    });
                if !mapped {
                    unmapped.push(hit.name.clone());
                }
            }
            if !unmapped.is_empty() {
                components::caption(
                    ui,
                    &format!(
                        "Not in your catalog yet: {} · add them in Services & fees",
                        unmapped.join(", ")
                    ),
                );
            }
        }
        if state.order_drafts.is_empty() {
            components::empty_state(ui, "No orders", "Search above to add tests or medicine.");
        } else {
            ui.add_space(SPACING.xs);
            let mut remove_order = None;
            let mut last_kind = "";
            for index in 0..state.order_drafts.len() {
                let group = if state.order_drafts[index].kind == "drug" {
                    "Medicines"
                } else {
                    "Tests"
                };
                if group != last_kind {
                    last_kind = group;
                    ui.add_space(SPACING.xs);
                    ui.label(components::semibold(group));
                }
                let order = &mut state.order_drafts[index];
                let kind = order.kind.clone();
                ui.horizontal_wrapped(|ui| {
                    ui.label(components::semibold(order.name.clone()))
                        .on_hover_text(&kind);
                    // Dose and duration belong to a prescription, not a test.
                    if kind == "drug" {
                        text_field(ui, &mut order.dose, "dose", 72.0);
                        text_field(ui, &mut order.frequency, "freq", 64.0);
                        ui.add(egui::DragValue::new(&mut order.days).range(1..=90));
                    }
                    if components::icon_button(ui, Icon::CLOSE, 38.0)
                        .on_hover_text("Remove order")
                        .clicked()
                    {
                        remove_order = Some(index);
                    }
                });
            }
            if let Some(index) = remove_order {
                state.remove_order(index);
            }
        }
    });

    ui.add_space(SPACING.md);
    if state.draft_id.is_some() {
        let awaiting = state
            .lab_requests
            .iter()
            .any(|request| request.status != "completed");
        components::caption(
            ui,
            if awaiting {
                "Held for a lab result · file it in Lab, then reopen the chart to sign."
            } else {
                "Draft restored · result filed · review and sign."
            },
        );
    }
    ui.horizontal_wrapped(|ui| {
        if quiet_button(ui, "Save draft").clicked() {
            state.save_draft();
        }
        let has_lab = state.order_drafts.iter().any(|order| {
            order.kind == "lab" && !state.committed_orders.contains(&order.service_id)
        });
        let palette = theme::current(ui.ctx());
        if ui
            .add_enabled(
                has_lab,
                egui::Button::new("Order lab & hold")
                    .fill(egui::Color32::from(palette.surface))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from(palette.border_strong),
                    ))
                    .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
                    .min_size(egui::vec2(160.0, 40.0)),
            )
            .clicked()
        {
            if let Err(e) = state.hold_for_result() {
                state.notice = Some(e.to_string());
            }
        }
        if primary_button(ui, "Sign ✓").clicked() {
            if let Err(e) = state.sign_consult() {
                state.notice = Some(e.to_string());
            }
        }
        // A prescription exists only once the note is signed. Before that
        // the doctor's draft is not an order anyone should dispense from.
        let signed = state.pinned_visit.as_deref().is_some_and(|id| {
            crate::db::notes(state.store.conn(), id)
                .map(|notes| notes.iter().any(|note| note.signed))
                .unwrap_or(false)
        });
        if signed && secondary_button(ui, "Print Rx").clicked() {
            match crate::print::send_rx(&*state) {
                Ok(route) => state.notice = Some(route.message()),
                Err(e) => state.notice = Some(e.to_string()),
            }
        }
    });
}
