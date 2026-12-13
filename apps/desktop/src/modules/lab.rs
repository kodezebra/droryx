use super::{Module, chip_toggle, hint, primary_button, quiet_button, status_badge, text_field};
use crate::state::{ModuleId, State};
use egui_extras::{Column, TableBuilder};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::{RADII, SPACING};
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

        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, "Serve next").clicked() {
                if let Err(e) = state.serve_next() {
                    state.notice = Some(e.to_string());
                }
            }
            components::caption(ui, "Lab · samples & results · no payments here");
        });

        ui.add_space(SPACING.md);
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

        // The result form sits above the table, not inside a fixed-height
        // row: picking "Enter result" opens it in view, then Save files it
        // back into the chart and the row returns to "Result in".
        if let Some((_, patient, line)) = queue
            .iter()
            .find(|(_, _, line)| state.lab_result_line.as_deref() == Some(line.id.as_str()))
            .cloned()
        {
            result_form(ui, state, &patient, &line);
            ui.add_space(SPACING.md);
        }

        components::card(ui, |ui| {
            TableBuilder::new(ui)
                .id_salt("lab_queue")
                .striped(true)
                .resizable(false)
                .column(Column::initial(120.0).at_least(80.0))
                .column(Column::remainder())
                .column(Column::initial(190.0).at_least(120.0))
                .column(Column::initial(180.0).at_least(140.0))
                .header(32.0, |mut header| {
                    header.col(|ui| components::table_header(ui, "Patient"));
                    header.col(|ui| components::table_header(ui, "Test"));
                    header.col(|ui| components::table_header(ui, "Status"));
                    header.col(|ui| components::table_header(ui, ""));
                })
                .body(|body| {
                    // Taller rows: the action cell stacks Sample taken /
                    // Enter result over Open, and the status cell wraps badges.
                    body.rows(80.0, queue.len(), |mut row| {
                        let (visit_id, patient, line) = &queue[row.index()];
                        let pinned = state.pinned_visit.as_deref() == Some(visit_id.as_str());
                        let request_status = if pinned {
                            state
                                .line_request(line)
                                .map(|request| request.status.clone())
                        } else {
                            None
                        };
                        row.col(|ui| {
                            let marker = if pinned { "▸ " } else { "" };
                            let label = components::numeric(format!("{marker}{patient}"));
                            ui.add(egui::Label::new(label).truncate())
                                .on_hover_text(patient);
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(components::semibold(&line.name)).truncate())
                                .on_hover_text(&line.name);
                        });
                        row.col(|ui| {
                            ui.horizontal_wrapped(|ui| {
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
                            });
                        });
                        row.col(|ui| {
                            let palette = theme::current(ui.ctx());
                            let can_sample = !line.collect_before || !line.needs_payment();
                            // Stacked: the sample button and Open together
                            // overflowed a narrow center column.
                            ui.vertical(|ui| {
                                match request_status.as_deref() {
                                    Some("in_progress") => {
                                        if primary_button(ui, "Enter result").clicked() {
                                            if !pinned {
                                                if let Err(e) = state.pin(visit_id) {
                                                    state.notice = Some(e.to_string());
                                                }
                                            }
                                            state.focus_lab_result(line);
                                        }
                                    }
                                    Some("completed") => {
                                        components::caption(ui, "Result in");
                                        if quiet_button(ui, "Print result").clicked() {
                                            match crate::print::send_result(&*state, visit_id) {
                                                Ok(route) => {
                                                    state.notice = Some(route.message());
                                                }
                                                Err(e) => state.notice = Some(e.to_string()),
                                            }
                                        }
                                    }
                                    _ => {
                                        if ui
                                            .add_enabled(
                                                can_sample,
                                                egui::Button::new("Sample taken")
                                                    .fill(egui::Color32::from(palette.surface))
                                                    .stroke(egui::Stroke::new(
                                                        1.0,
                                                        egui::Color32::from(palette.border_strong),
                                                    ))
                                                    .corner_radius(egui::CornerRadius::same(
                                                        RADII.sm as u8,
                                                    ))
                                                    .min_size(egui::vec2(130.0, 40.0)),
                                            )
                                            .clicked()
                                        {
                                            let start = (|| -> anyhow::Result<()> {
                                                if !pinned {
                                                    state.pin(visit_id)?;
                                                }
                                                state.start_sample(line)
                                            })(
                                            );
                                            if let Err(e) = start {
                                                state.notice = Some(e.to_string());
                                            }
                                        }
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

/// Inline result entry for the line picked in the table above. Value, unit
/// and flag are words/chips, never colour alone; the flag vocabulary is the
/// chart's, so a filed result reads the same here and in Consult.
fn result_form(ui: &mut egui::Ui, state: &mut State, patient: &str, line: &crate::db::Line) {
    components::card(ui, |ui| {
        ui.label(components::semibold(format!(
            "Result — {} · {patient}",
            line.name
        )));
        let tpl = state.terminology.find_lab_template(&line.name);
        if let Some(tpl) = tpl.as_ref() {
            components::caption(ui, &format!("{} · LOINC {}", tpl.name, tpl.code));
        }
        if state.lab_result_unit.is_empty() {
            if let Some(u) = tpl.as_ref().and_then(|t| t.unit.as_ref()) {
                state.lab_result_unit = u.clone();
            }
        }
        if let Some(rr) = tpl.as_ref().and_then(|t| t.ref_range.as_ref()) {
            components::caption(ui, &format!("Ref: {rr}"));
        }
        ui.add_space(SPACING.xs);
        ui.horizontal_wrapped(|ui| {
            text_field(ui, &mut state.lab_result_value, "Result", 140.0);
            text_field(ui, &mut state.lab_result_unit, "Unit", 90.0);
            if let Some(picks) = tpl.as_ref().and_then(|t| t.quick_picks.as_ref()) {
                for pick in picks.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if chip_toggle(ui, pick, state.lab_result_value == pick) {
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
                if chip_toggle(ui, "Positive", state.lab_result_value == "Positive") {
                    state.lab_result_value = "Positive".to_owned();
                    state.lab_result_flag = "A".to_owned();
                }
                if chip_toggle(ui, "Negative", state.lab_result_value == "Negative") {
                    state.lab_result_value = "Negative".to_owned();
                    state.lab_result_flag.clear();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, flag) in [
                ("Normal", ""),
                ("Abnormal", "A"),
                ("Low", "L"),
                ("High", "H"),
                ("Critical", "CRIT"),
            ] {
                if chip_toggle(ui, label, state.lab_result_flag == flag) {
                    state.lab_result_flag = flag.to_owned();
                }
            }
        });
        ui.horizontal(|ui| {
            if primary_button(ui, "Save result").clicked() {
                if let Err(e) = state.save_lab_result(line) {
                    state.notice = Some(e.to_string());
                }
            }
            if quiet_button(ui, "Cancel").clicked() {
                state.lab_result_line = None;
            }
        });
    });
}
