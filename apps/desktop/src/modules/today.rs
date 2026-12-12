use super::{Module, status_badge};
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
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
        let columns = if ui.available_width() >= 680.0 { 5 } else { 2 };
        for row in cards.chunks(columns) {
            ui.columns(row.len(), |cells| {
                for (cell, (label, value)) in cells.iter_mut().zip(row.iter()) {
                    cell.vertical(|ui| components::stat_card(ui, label, value));
                }
            });
            ui.add_space(8.0);
        }

        ui.add_space(12.0);
        components::section_title(ui, "Recent visits");
        components::card(ui, |ui| {
            for v in today.iter().take(40) {
                ui.horizontal(|ui| {
                    ui.label(components::numeric(format!("#{}", v.queue_no)));
                    ui.label(&v.patient_name);
                    status_badge(ui, &v.status);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Open").clicked() {
                            if let Err(e) = state.pin(&v.id) {
                                state.notice = Some(e.to_string());
                            }
                        }
                    });
                });
            }
        });
    }
}
