mod chart;
mod consult;
mod counter;
mod lab;
mod pharmacy;
mod queue;
mod services;
mod today;

use crate::db::fhir::Observation;
use crate::state::{ModuleId, State, Station};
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
        Box::new(lab::Lab),
        Box::new(pharmacy::Pharmacy),
        Box::new(counter::Counter),
        Box::new(today::Today),
        Box::new(chart::Chart),
        Box::new(services::Services),
    ]
}

pub fn icon_for(id: ModuleId) -> Icon {
    match id {
        ModuleId::Queue => Icon::named("users").unwrap_or(Icon::USER),
        ModuleId::Consult => Icon::named("stethoscope").unwrap_or(Icon::DOCUMENT),
        ModuleId::Lab => Icon::named("microscope").unwrap_or(Icon::BOXES),
        ModuleId::Pharmacy => Icon::named("pill").unwrap_or(Icon::PACKAGE),
        ModuleId::Counter => Icon::MONEY,
        ModuleId::Today => Icon::named("calendar").unwrap_or(Icon::DASHBOARD),
        ModuleId::Chart => Icon::named("clipboard").unwrap_or(Icon::RECEIPT),
        ModuleId::Services => Icon::named("package").unwrap_or(Icon::BOXES),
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

/// A labelled single-line field with a unit suffix and an optional inline
/// warning. Border colour is the only validation cue; there is no popup.
pub(crate) fn unit_input(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    unit: &str,
    warning: Option<&str>,
    width: f32,
) -> egui::Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        components::field_label(ui, label);
        ui.horizontal(|ui| {
            let palette = theme::current(ui.ctx());
            let response = ui
                .scope(|ui| {
                    components::focus_ring(ui);
                    ui.add_sized(
                        [width, 38.0],
                        egui::TextEdit::singleline(value)
                            .hint_text(hint)
                            .margin(egui::Margin::symmetric(10, 8)),
                    )
                })
                .inner;
            let ink = if warning.is_some() {
                palette.warning
            } else if response.has_focus() {
                palette.accent
            } else {
                palette.border_strong
            };
            ui.painter().rect_stroke(
                response.rect.expand(1.0),
                egui::CornerRadius::same(6),
                egui::Stroke::new(
                    if response.has_focus() { 1.5 } else { 1.0 },
                    egui::Color32::from(ink),
                ),
                egui::StrokeKind::Inside,
            );
            if !unit.is_empty() {
                components::caption(ui, unit);
            }
            if let Some(message) = warning {
                ui.label(
                    egui::RichText::new(message)
                        .size(11.5)
                        .color(egui::Color32::from(ink)),
                );
            }
            response
        })
        .inner
    })
    .inner
}

/// Three-step progress, drawn as words with a number, not colour alone.
pub(crate) fn progress_dots(ui: &mut egui::Ui, step: usize, labels: &[&str]) {
    let palette = theme::current(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        for (index, label) in labels.iter().enumerate() {
            let ink = if index == step {
                palette.accent_ink()
            } else if index < step {
                palette.success
            } else {
                palette.text_muted
            };
            let mark = if index < step {
                "✓".to_owned()
            } else {
                (index + 1).to_string()
            };
            ui.label(
                egui::RichText::new(format!("{mark} {label}"))
                    .size(13.0)
                    .color(egui::Color32::from(ink)),
            );
            if index + 1 < labels.len() {
                ui.label("→");
            }
        }
    });
}

/// A toggleable symptom pill. The plus or tick is a word, not an icon alone.
pub(crate) fn chip_toggle(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let palette = theme::current(ui.ctx());
    let text = if active {
        format!("✓ {label}")
    } else {
        format!("+ {label}")
    };
    let fill = if active {
        egui::Color32::from(palette.accent_soft)
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(13.0).color(if active {
            egui::Color32::from(palette.accent_ink())
        } else {
            egui::Color32::from(palette.text)
        }))
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(16)),
    )
    .clicked()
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

/// Abnormal laboratory results interrupt once, in words. Normal results stay
/// in the chart; the action goes to the place that can show the detail.
pub(crate) fn result_callout(ui: &mut egui::Ui, state: &mut State, observation: &Observation) {
    let palette = theme::current(ui.ctx());
    let (word, ink) = match observation.abnormal_flag.as_str() {
        "CRIT" => ("Critical result", palette.danger),
        "A" => ("Abnormal result", palette.danger),
        "H" => ("High result", palette.warning),
        "L" => ("Low result", palette.warning),
        _ => ("Result", palette.text_muted),
    };
    let tint = palette.surface.mix(ink, 0.14);
    egui::Frame::NONE
        .fill(egui::Color32::from(tint))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from(ink)))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.label(components::semibold(word).color(egui::Color32::from(ink)));
            let mut detail = observation.display_name.clone();
            if !observation.value_text.is_empty() {
                detail.push_str(" · ");
                detail.push_str(&observation.value_text);
            }
            if !observation.unit.is_empty() {
                detail.push(' ');
                detail.push_str(&observation.unit);
            }
            ui.label(egui::RichText::new(detail).color(egui::Color32::from(palette.text)));
            if ui
                .add_sized([150.0, 36.0], egui::Button::new("Review in Labs"))
                .clicked()
            {
                state.chart_tab = 1;
                if state.stations().contains(&Station::Doctor) {
                    state.open(ModuleId::Consult);
                } else {
                    state.open(ModuleId::Chart);
                }
            }
        });
}

/// The flag as a word for the chart's Lab list. An empty flag means normal.
pub(crate) fn result_flag_word(flag: &str) -> &'static str {
    match flag {
        "CRIT" => "Critical",
        "H" => "High",
        "L" => "Low",
        "A" => "Abnormal",
        _ => "",
    }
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
