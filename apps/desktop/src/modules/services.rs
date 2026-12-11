use super::Module;
use super::status_badge;
use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_shell::egui;

pub struct Services;

impl Module for Services {
    fn id(&self) -> ModuleId {
        ModuleId::Services
    }
    fn icon(&self) -> Icon {
        Icon::BOXES
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        components::section_title(ui, "Services & fees");
        components::caption(
            ui,
            "A price of zero reads No charge. Old visits keep their own price.",
        );
        let services = state.services.clone();
        components::card(ui, |ui| {
            for s in services {
                ui.horizontal(|ui| {
                    ui.label(components::semibold(&s.name));
                    status_badge(ui, &s.kind);
                    if s.collect_before {
                        status_badge(ui, "before");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(components::numeric(state.money(s.price_minor)));
                    });
                });
            }
        });
    }
}
