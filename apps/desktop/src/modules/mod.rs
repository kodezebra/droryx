mod chart;
mod consult;
mod counter;
mod lab;
mod pharmacy;
mod queue;
mod services;
mod settings;
mod today;

use crate::db::fhir::Observation;
use crate::state::{ModuleId, State, Station};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme;
use ui_kit::tokens::{RADII, SPACING, TYPE};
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
        Box::new(settings::Settings),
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
        ModuleId::Settings => Icon::SETTINGS,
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
    let palette = theme::current(ui.ctx());
    ui.scope(|ui| {
        components::focus_ring(ui);
        ui.visuals_mut().widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0, egui::Color32::from(palette.border_strong));
        ui.add_sized(
            [width, 40.0],
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .margin(egui::vec2(SPACING.sm, SPACING.sm)),
        )
    })
    .inner
}

/// The same fixed-width field with the characters replaced by dots. A PIN
/// typed at a busy desk is read over shoulders; only the screen forgets.
pub(crate) fn secret_field(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let palette = theme::current(ui.ctx());
    ui.scope(|ui| {
        components::focus_ring(ui);
        ui.visuals_mut().widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0, egui::Color32::from(palette.border_strong));
        ui.add_sized(
            [width, 40.0],
            egui::TextEdit::singleline(text)
                .password(true)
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
        let (response, ink) = ui
            .horizontal(|ui| {
                let palette = theme::current(ui.ctx());
                let response = ui
                    .scope(|ui| {
                        components::focus_ring(ui);
                        ui.add_sized(
                            [width, 40.0],
                            egui::TextEdit::singleline(value).hint_text(hint).margin(
                                egui::Margin::symmetric(SPACING.md as i8, SPACING.sm as i8),
                            ),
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
                    egui::CornerRadius::same(RADII.sm as u8),
                    egui::Stroke::new(
                        if response.has_focus() { 1.5 } else { 1.0 },
                        egui::Color32::from(ink),
                    ),
                    egui::StrokeKind::Inside,
                );
                if !unit.is_empty() {
                    components::caption(ui, unit);
                }
                (response, ink)
            })
            .inner;
        // The warning is its own line inside this vertical stack. In the
        // field row it widened the right drawer past its rect, and the
        // center panel painted over the overflow.
        if let Some(message) = warning {
            ui.label(
                egui::RichText::new(message)
                    .size(TYPE.small)
                    .color(egui::Color32::from(ink)),
            );
        }
        response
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
                    .size(TYPE.small)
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
    // Minimum width from the actual glyphs: with width 0, egui squeezes the
    // last chip in a wrapped row into the leftover pixels and the label
    // stacks one character per line. A measured floor makes the chip drop
    // whole to the next line instead.
    let min_width = measured_min_width(
        ui,
        &text,
        egui::FontId::new(TYPE.small, egui::FontFamily::Proportional),
    );
    ui.scope(|ui| {
        components::focus_ring(ui);
        ui.add(
            egui::Button::new(egui::RichText::new(text).size(TYPE.small).color(if active {
                egui::Color32::from(palette.accent_ink())
            } else {
                egui::Color32::from(palette.text)
            }))
            .fill(fill)
            .corner_radius(egui::CornerRadius::same(u8::MAX))
            .min_size(egui::vec2(min_width, 38.0)),
        )
    })
    .inner
    .clicked()
}

/// Measured minimum width for a button label: glyphs plus button padding
/// (and slack). Used as `min_size` width so wrapped rows move the whole
/// button to the next line instead of squeezing its text vertical.
fn measured_min_width(ui: &egui::Ui, label: &str, font: egui::FontId) -> f32 {
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, egui::Color32::WHITE)
        .size()
        .x;
    text_width + ui.spacing().button_padding.x * 2.0 + 8.0
}

/// Local button kit. `ui-kit` owns the primary action; everything else in
/// the product goes through these so no screen invents a bare `egui::Button`
/// with a sub-density height or an off-palette fill. Desktop density:
/// 40px actions, 38px chips.
fn styled_button(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    fill: egui::Color32,
    stroke: egui::Stroke,
    ink: egui::Color32,
) -> egui::Response {
    let min_width = if width > 0.0 {
        width
    } else {
        measured_min_width(ui, label, egui::FontId::new(TYPE.button, theme::semibold()))
    };
    ui.scope(|ui| {
        components::focus_ring(ui);
        ui.add(
            egui::Button::new(
                egui::RichText::new(label)
                    .size(TYPE.button)
                    .family(theme::semibold())
                    .color(ink),
            )
            .fill(fill)
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
            .min_size(egui::vec2(min_width, 40.0)),
        )
    })
    .inner
}

/// The one filled primary action per view, at desktop density (40px):
/// accent fill, ink derived by the palette, scoped focus ring. Preferred
/// over ui-kit's 44px `primary_button` — this desk is mouse-first.
pub(crate) fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let palette = theme::current(ui.ctx());
    let min_width =
        measured_min_width(ui, label, egui::FontId::new(TYPE.button, theme::semibold()));
    ui.scope(|ui| {
        components::focus_ring(ui);
        ui.add(
            egui::Button::new(
                egui::RichText::new(label)
                    .size(TYPE.button)
                    .family(theme::semibold())
                    .color(palette.accent_text),
            )
            .fill(palette.accent)
            .stroke(egui::Stroke::NONE)
            .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
            .min_size(egui::vec2(min_width, 40.0)),
        )
    })
    .inner
}

/// Outlined secondary action: surface fill, strong border, text ink.
pub(crate) fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let palette = theme::current(ui.ctx());
    styled_button(
        ui,
        label,
        0.0,
        egui::Color32::from(palette.surface),
        egui::Stroke::new(1.0, egui::Color32::from(palette.border_strong)),
        egui::Color32::from(palette.text),
    )
}

/// Secondary action at a fixed width (header actions, full-width rows).
pub(crate) fn secondary_sized(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let palette = theme::current(ui.ctx());
    styled_button(
        ui,
        label,
        width,
        egui::Color32::from(palette.surface),
        egui::Stroke::new(1.0, egui::Color32::from(palette.border_strong)),
        egui::Color32::from(palette.text),
    )
}

/// Text-only action for Back / Cancel / Close: present, but never competing
/// with the one primary action on the view.
pub(crate) fn quiet_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let palette = theme::current(ui.ctx());
    styled_button(
        ui,
        label,
        0.0,
        egui::Color32::TRANSPARENT,
        egui::Stroke::NONE,
        egui::Color32::from(palette.accent_ink()),
    )
}

/// Named-verb danger action (Waive): danger outline and ink on surface, so
/// it reads as consequential without becoming a second filled primary.
pub(crate) fn danger_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let palette = theme::current(ui.ctx());
    styled_button(
        ui,
        label,
        0.0,
        egui::Color32::from(palette.surface),
        egui::Stroke::new(1.0, egui::Color32::from(palette.danger)),
        egui::Color32::from(palette.danger),
    )
}

/// Status is a word first; colour only reinforces it.
pub(crate) fn status_badge(ui: &mut egui::Ui, word: &str) {
    let palette = theme::current(ui.ctx());
    // Safety words are danger in every module, never the neutral fallthrough:
    // an allergy or an expired drug must not render as quiet metadata.
    let color = if word.starts_with("ALLERGY") || word.starts_with("Expired") {
        palette.danger
    } else {
        match word {
            "Paid ✓" | "No charge" | "Done" => palette.success,
            "To pay" | "Part paid" | "Waiting" => palette.warning,
            // Waived / On account are payment states, not brand actions:
            // the accent fill is reserved for the one primary button.
            _ => palette.text_muted,
        }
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
        .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
        .inner_margin(egui::Margin::symmetric(SPACING.md as i8, SPACING.md as i8))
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
            if secondary_sized(ui, "Review in Labs", 150.0).clicked() {
                state.chart_tab = consult::CONSULT_TAB_LABS;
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
            if quiet_button(ui, "Got it").clicked() {
                state.hints.insert(key);
            }
        });
    });
}
