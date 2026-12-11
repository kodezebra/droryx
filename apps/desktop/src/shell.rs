use crate::modules::{self, Module};
use crate::state::{ModuleId, Role, State};
use crate::theme;
use std::path::PathBuf;
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme as kit_theme;
use ui_kit::tokens::{SPACING, TYPE};
use ui_shell::egui;
use ui_shell::regions::{self, Command, Palette, RailItem, Window};

pub struct ClinicShell {
    state: State,
    modules: Vec<Box<dyn Module>>,
    palette: Palette,
    commands: Vec<Command<State>>,
    settings_path: PathBuf,
}

impl ClinicShell {
    pub fn new(state: State, settings_path: PathBuf) -> Self {
        use ModuleId::*;
        let commands = vec![
            Command::new("Queue", |s: &mut State| s.open(Queue)).hint("F1"),
            Command::new("Consult", |s: &mut State| s.open(Consult)).hint("F2"),
            Command::new("Counter", |s: &mut State| s.open(Counter)).hint("F3"),
            Command::new("Today", |s: &mut State| s.open(Today)).hint("F4"),
            Command::new("Chart", |s: &mut State| s.open(Chart)).hint("F5"),
            Command::new("Services", |s: &mut State| s.open(Services)).hint("F6"),
            Command::new("Next patient", |s: &mut State| s.next_patient()),
        ];
        Self {
            state,
            modules: modules::all(),
            palette: Palette::default(),
            commands,
            settings_path,
        }
    }

    pub fn window() -> Window {
        Window::default()
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        if self.state.theme_dirty {
            let (palette, dark) = theme::palette_for(self.state.theme);
            kit_theme::install(ui.ctx(), palette, dark);
            self.state.theme_dirty = false;
            self.state.settings.theme = Some(self.state.theme.name().to_owned());
            if let Err(e) = config::save(&self.settings_path, &self.state.settings) {
                self.state.notice = Some(format!("Could not save settings: {e}"));
            }
        }
        self.keys(ui);
        self.frame(ui);
        self.palette.show(ui.ctx(), &self.commands, &mut self.state);
        self.state.notice = None;
    }

    fn keys(&mut self, ui: &mut egui::Ui) {
        let keys = [
            (egui::Key::F1, ModuleId::Queue),
            (egui::Key::F2, ModuleId::Consult),
            (egui::Key::F3, ModuleId::Counter),
            (egui::Key::F4, ModuleId::Today),
            (egui::Key::F5, ModuleId::Chart),
            (egui::Key::F6, ModuleId::Services),
        ];
        let mut open = None;
        ui.input(|i| {
            for (key, module) in keys {
                if i.key_pressed(key) {
                    open = Some(module);
                }
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::P) {
                self.palette.request_open();
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::T) {
                self.state.theme = self.state.theme.flipped();
                self.state.theme_dirty = true;
            }
        });
        if let Some(module) = open {
            self.state.open(module);
        }
    }

    fn frame(&mut self, ui: &mut egui::Ui) {
        let active = self.state.active_module();
        let rail: Vec<RailItem> = self
            .state
            .modules
            .iter()
            .map(|m| RailItem {
                icon: modules::icon_for(*m),
                label: m.label(),
                hotkey: m.hotkey(),
            })
            .collect();
        let selected = self.state.active.min(rail.len().saturating_sub(1));

        regions::status(ui, |ui| self.status(ui));
        if let Some(next) = regions::rail(ui, &rail, selected) {
            self.state.active = next.min(self.state.modules.len() - 1);
        }

        // Fixed patient rail — product code; ui-shell has no such region.
        egui::Panel::right("clinic_patient_rail")
            .exact_size(300.0)
            .resizable(false)
            .show(ui, |ui| self.patient_rail(ui));

        regions::workspace(ui, |ui| {
            self.tabs(ui);
            ui.add_space(SPACING.sm);
            if let Some(module) = self.modules.iter_mut().find(|m| m.id() == active) {
                module.draw(ui, &mut self.state);
            }
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let modules = self.state.modules.clone();
        let active = self.state.active;
        ui.horizontal(|ui| {
            for (index, module) in modules.iter().enumerate() {
                let mut label = module.label().to_owned();
                if *module == ModuleId::Consult {
                    if let Some(name) = self
                        .state
                        .pinned_patient
                        .as_ref()
                        .map(|p| p.full_name.as_str())
                    {
                        label = format!("Consult: {name}");
                    }
                }
                ui.horizontal(|ui| {
                    let icon = self
                        .modules
                        .iter()
                        .find(|m| m.id() == *module)
                        .map(|m| m.icon())
                        .unwrap_or_else(|| modules::icon_for(*module));
                    icon.paint(ui, 16.0);
                    if ui.selectable_label(index == active, label).clicked() {
                        self.state.active = index;
                    }
                });
            }
        });
        ui.separator();
    }

    fn patient_rail(&mut self, ui: &mut egui::Ui) {
        ui.add_space(SPACING.sm);
        components::section_title(ui, "Patient");
        let Some(patient) = self.state.pinned_patient.clone() else {
            components::empty_state(ui, "No patient selected", "Tap a name in Queue.");
            return;
        };
        let visit = self
            .state
            .visits
            .iter()
            .find(|v| Some(&v.id) == self.state.pinned_visit.as_ref());
        ui.label(components::semibold(&patient.full_name));
        if let Some(v) = visit {
            components::caption(ui, &format!("#{} · {}", v.queue_no, v.status));
        }
        if !patient.allergies.is_empty() {
            super_word_badge(ui, &format!("ALLERGY: {}", patient.allergies));
        }
        ui.separator();

        components::section_title(ui, "This visit");
        let clinical = self.state.role() == Role::Clinician;
        for line in &self.state.lines {
            ui.horizontal(|ui| {
                ui.label(&line.name);
                if !clinical {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        components::badge(
                            ui,
                            line.status(),
                            match line.status() {
                                "Paid ✓" | "No charge" => kit_theme::current(ui.ctx()).success,
                                "To pay" | "Part paid" => kit_theme::current(ui.ctx()).warning,
                                _ => kit_theme::current(ui.ctx()).text_muted,
                            },
                        );
                        ui.label(components::numeric(self.state.money(line.price_minor)));
                    });
                }
            });
            if !line.dose.is_empty() {
                components::caption(ui, &line.dose);
            }
        }

        ui.add_space(SPACING.md);
        let active = self.state.active_module();
        if active == ModuleId::Consult {
            if components::primary_button(ui, "Finish visit").clicked() {
                if let Err(e) = self.state.finish_visit() {
                    self.state.notice = Some(e.to_string());
                }
            }
        } else if active == ModuleId::Counter {
            if components::primary_button(ui, "Take payment").clicked() {
                self.state.select_all_to_pay();
                if let Err(e) = self.state.take_payment() {
                    self.state.notice = Some(e.to_string());
                }
            }
        } else if active == ModuleId::Queue {
            let status = visit.map(|v| v.status.as_str()).unwrap_or("");
            if status == "waiting" && components::primary_button(ui, "Send to doctor").clicked() {
                if let Some(id) = self.state.pinned_visit.clone() {
                    if let Err(e) = self.state.send_to_doctor(&id) {
                        self.state.notice = Some(e.to_string());
                    }
                }
            }
        }
        if ui
            .add_sized([280.0, 40.0], egui::Button::new("Next patient"))
            .clicked()
        {
            self.state.next_patient();
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let muted = kit_theme::current(ui.ctx()).text_muted;
        for name in ["Mary", "Dr A", "Owner"] {
            let selected = self.state.staff == name;
            if ui.selectable_label(selected, name).clicked() {
                self.state.staff = name.to_owned();
                self.state.set_modules_for_role();
                if let Err(e) = self.state.refresh() {
                    self.state.notice = Some(e.to_string());
                }
            }
        }
        regions::status_item(
            ui,
            Icon::USER,
            self.state.settings.clinic_name(),
            muted.into(),
        );
        let patient = self
            .state
            .pinned_patient
            .as_ref()
            .map(|p| p.full_name.as_str())
            .unwrap_or("no patient");
        regions::status_item(ui, Icon::USER, patient, muted.into());
        regions::status_item(ui, Icon::OFFLINE, "local only · sync later", muted.into());
        if let Some(notice) = self.state.notice.clone() {
            regions::status_item(
                ui,
                Icon::CHECK,
                &notice,
                kit_theme::current(ui.ctx()).accent.into(),
            );
        }
        regions::status_end(ui, |ui| {
            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(TYPE.status)
                    .weak(),
            );
        });
    }
}

fn super_word_badge(ui: &mut egui::Ui, text: &str) {
    let color = kit_theme::current(ui.ctx()).danger;
    components::badge(ui, text, color);
}
