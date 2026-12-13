use super::{Module, secondary_button, status_badge};
use crate::state::{ModuleId, State};
use egui_extras::{Column, TableBuilder};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::tokens::SPACING;
use ui_shell::egui;

pub struct Today;

impl Module for Today {
    fn id(&self) -> ModuleId {
        ModuleId::Today
    }
    fn icon(&self) -> Icon {
        Icon::named("calendar").unwrap_or(Icon::DASHBOARD)
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        let since = crate::db::now() - 86_400;
        let today: Vec<_> = state
            .visits
            .iter()
            .filter(|v| v.opened_at >= since)
            .cloned()
            .collect();
        let collected = crate::db::collected_since(state.store.conn(), since).unwrap_or(0);
        let margin = crate::db::margin_since(state.store.conn(), since).unwrap_or(0);
        let waiting = today.iter().filter(|v| v.status == "waiting").count();
        let at_counter = today.iter().filter(|v| v.status == "at_counter").count();

        // A fixed grid, not a wrapped row: the five figures must line up in
        // columns at every window width or the board reads as misaligned cards.
        let cards = [
            ("Visits today", today.len().to_string()),
            ("Collected", state.money(collected)),
            ("Margin", state.money(margin)),
            ("Waiting", waiting.to_string()),
            ("At counter", at_counter.to_string()),
        ];
        // Each stat card has a 128px minimum plus 32px of card padding. Below
        // ~860px five cards overflow their columns, so fall back to two.
        let columns = if ui.available_width() >= 860.0 { 5 } else { 2 };
        for row in cards.chunks(columns) {
            ui.columns(row.len(), |cells| {
                for (cell, (label, value)) in cells.iter_mut().zip(row.iter()) {
                    cell.vertical(|ui| components::stat_card(ui, label, value));
                }
            });
            ui.add_space(SPACING.sm);
        }

        ui.add_space(SPACING.md);
        components::section_title(ui, "Recent visits");
        components::caption(ui, "Today, newest first. Showing 40 at most.");
        let shown: Vec<_> = today.iter().take(40).collect();
        components::card(ui, |ui| {
            if shown.is_empty() {
                components::caption(ui, "No visits today yet.");
            } else {
                TableBuilder::new(ui)
                    .id_salt("today_visits")
                    .striped(true)
                    .resizable(false)
                    .column(Column::initial(64.0).at_least(48.0))
                    .column(Column::remainder())
                    .column(Column::initial(150.0).at_least(110.0))
                    .column(Column::initial(96.0).at_least(88.0))
                    .header(32.0, |mut header| {
                        header.col(|ui| components::table_header(ui, "#"));
                        header.col(|ui| components::table_header(ui, "Patient"));
                        header.col(|ui| components::table_header(ui, "Status"));
                        header.col(|ui| components::table_header(ui, ""));
                    })
                    .body(|body| {
                        body.rows(40.0, shown.len(), |mut row| {
                            let v = shown[row.index()];
                            row.col(|ui| {
                                ui.label(components::numeric(format!("#{}", v.queue_no)));
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(&v.patient_name).truncate())
                                    .on_hover_text(&v.patient_name);
                            });
                            row.col(|ui| {
                                status_badge(ui, &v.status);
                            });
                            row.col(|ui| {
                                if secondary_button(ui, "Open").clicked() {
                                    if let Err(e) = state.pin(&v.id) {
                                        state.notice = Some(e.to_string());
                                    }
                                }
                            });
                        });
                    });
            }
        });
    }
}
