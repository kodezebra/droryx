use super::{Module, hint, status_badge, text_field};
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_shell::egui;

pub struct Lab;

impl Module for Lab {
    fn id(&self) -> ModuleId {
        ModuleId::Lab
    }
    fn icon(&self) -> Icon {
        Icon::named("microscope").unwrap_or(Icon::BOXES)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        hint(
            ui,
            "lab",
            "Take the sample, then type the result. Money is handled at Counter.",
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
            components::caption(ui, "Lab · samples & results · no payments here");
        });

        ui.add_space(10.0);
        components::section_title(ui, "Waiting for Lab");
        let queue = state.lab_queue();
        if queue.is_empty() {
            components::empty_state(
                ui,
                "Nothing waiting",
                "Tests ordered by the doctor will appear here.",
            );
            return;
        }

        components::card(ui, |ui| {
            for (visit_id, patient, line) in queue {
                let pinned = state.pinned_visit.as_deref() == Some(visit_id.as_str());
                let request_status = if pinned {
                    state
                        .line_request(&line)
                        .map(|request| request.status.clone())
                } else {
                    None
                };
                ui.horizontal(|ui| {
                    if pinned {
                        ui.label("▸");
                    }
                    ui.label(components::numeric(&patient));
                    ui.label(components::semibold(&line.name));
                    status_badge(ui, line.status());
                    if let Some(status) = request_status.as_deref() {
                        let word = match status {
                            "ordered" => "Awaiting sample",
                            "in_progress" => "Result pending",
                            "completed" => "Result in",
                            other => other,
                        };
                        status_badge(ui, word);
                    }
                    if line.collect_before && line.needs_payment() {
                        components::caption(ui, "Pay at counter first");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_sample = !line.collect_before || !line.needs_payment();
                        match request_status.as_deref() {
                            Some("in_progress") => {
                                if ui
                                    .add_sized([130.0, 44.0], egui::Button::new("Enter result"))
                                    .clicked()
                                {
                                    if !pinned {
                                        if let Err(e) = state.pin(&visit_id) {
                                            state.notice = Some(e.to_string());
                                        }
                                    }
                                    state.focus_lab_result(&line);
                                }
                            }
                            Some("completed") => {
                                components::caption(ui, "Result in");
                            }
                            _ => {
                                if ui
                                    .add_enabled(
                                        can_sample,
                                        egui::Button::new("Sample taken")
                                            .min_size(egui::vec2(130.0, 44.0)),
                                    )
                                    .clicked()
                                {
                                    let start = (|| -> anyhow::Result<()> {
                                        if !pinned {
                                            state.pin(&visit_id)?;
                                        }
                                        state.start_sample(&line)
                                    })();
                                    if let Err(e) = start {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            }
                        }
                        if ui.button("Open").clicked() {
                            if let Err(e) = state.pin(&visit_id) {
                                state.notice = Some(e.to_string());
                            }
                        }
                    });
                });

                if state.lab_result_line.as_deref() == Some(line.id.as_str()) {
                    let tpl = state.terminology.find_lab_template(&line.name);
                    if let Some(tpl) = tpl.as_ref() {
                        components::caption(ui, &format!("{} · LOINC {}", tpl.name, tpl.code));
                    }
                    if state.lab_result_unit.is_empty() {
                        if let Some(u) = tpl.as_ref().and_then(|t| t.unit.as_ref()) {
                            state.lab_result_unit = u.clone();
                        }
                    }
                    ui.add_space(4.0);
                    if let Some(rr) = tpl.as_ref().and_then(|t| t.ref_range.as_ref()) {
                        components::caption(ui, &format!("Ref: {rr}"));
                    }
                    ui.horizontal_wrapped(|ui| {
                        text_field(ui, &mut state.lab_result_value, "Result", 140.0);
                        text_field(ui, &mut state.lab_result_unit, "Unit", 90.0);
                        if let Some(picks) = tpl.as_ref().and_then(|t| t.quick_picks.as_ref()) {
                            for pick in picks.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                                if ui
                                    .add_sized(
                                        [88.0, 44.0],
                                        egui::Button::selectable(
                                            state.lab_result_value == pick,
                                            pick,
                                        ),
                                    )
                                    .clicked()
                                {
                                    state.lab_result_value = pick.to_owned();
                                    if pick.eq_ignore_ascii_case("Positive")
                                        || pick.eq_ignore_ascii_case("Abnormal")
                                    {
                                        state.lab_result_flag = "A".to_owned();
                                    } else {
                                        state.lab_result_flag.clear();
                                    }
                                }
                            }
                        } else if crate::state::qualitative_test(&line.name) {
                            if ui
                                .selectable_label(state.lab_result_value == "Positive", "Positive")
                                .clicked()
                            {
                                state.lab_result_value = "Positive".to_owned();
                                state.lab_result_flag = "A".to_owned();
                            }
                            if ui
                                .selectable_label(state.lab_result_value == "Negative", "Negative")
                                .clicked()
                            {
                                state.lab_result_value = "Negative".to_owned();
                                state.lab_result_flag.clear();
                            }
                        }
                        for (label, flag) in [
                            ("Normal", ""),
                            ("Abnormal", "A"),
                            ("Low", "L"),
                            ("High", "H"),
                            ("Critical", "CRIT"),
                        ] {
                            if ui
                                .selectable_label(state.lab_result_flag == flag, label)
                                .clicked()
                            {
                                state.lab_result_flag = flag.to_owned();
                            }
                        }
                        if components::primary_button(ui, "Save result").clicked() {
                            if let Err(e) = state.save_lab_result(&line) {
                                state.notice = Some(e.to_string());
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            state.lab_result_line = None;
                        }
                    });
                }
                ui.separator();
            }
        });
    }
}
