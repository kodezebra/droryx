mod chart;
mod consult;
mod counter;
mod queue;
mod services;
mod today;

use crate::state::{ModuleId, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::SPACING;
use ui_shell::egui;

pub trait Module {
    fn id(&self) -> ModuleId;
    fn icon(&self) -> Icon;
    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State);
}

pub fn all() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(queue::Queue),
        Box::new(consult::Consult),
        Box::new(counter::Counter),
        Box::new(today::Today),
        Box::new(chart::Chart),
        Box::new(services::Services),
    ]
}

pub fn icon_for(id: ModuleId) -> Icon {
    match id {
        ModuleId::Queue => Icon::USER,
        ModuleId::Consult => Icon::DOCUMENT,
        ModuleId::Counter => Icon::MONEY,
        ModuleId::Today => Icon::DASHBOARD,
        ModuleId::Chart => Icon::RECEIPT,
        ModuleId::Services => Icon::BOXES,
    }
}

/// A fixed-width single-line field. `ui-kit` has search fields but no plain
/// text field, so this lives in the product exactly as it does in POS.
pub(crate) fn text_field(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    ui.scope(|ui| {
        components::focus_ring(ui);
        ui.add_sized(
            [width, 44.0],
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .margin(egui::vec2(SPACING.sm, SPACING.sm)),
        )
    })
    .inner
}

/// Status is a word first; colour only reinforces it.
pub(crate) fn status_badge(ui: &mut egui::Ui, word: &str) {
    let palette = theme::current(ui.ctx());
    let color = match word {
        "Paid ✓" | "No charge" | "Done" => palette.success,
        "To pay" | "Part paid" | "Waiting" => palette.warning,
        "Waived" | "On account" => palette.accent,
        _ => palette.text_muted,
    };
    components::badge(ui, word, color);
}

pub(crate) fn hint(ui: &mut egui::Ui, key: &'static str, text: &str, state: &mut State) {
    if state.hints.contains(key) {
        return;
    }
    components::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(components::semibold("First time here:"));
            ui.label(text);
            if ui.button("Got it").clicked() {
                state.hints.insert(key);
            }
        });
    });
}
