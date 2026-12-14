use super::{Module, primary_button, quiet_button, secondary_sized, text_field};
use crate::settings::VitalThresholds;
use crate::state::{ModuleId, Role, State};
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme::Theme;
use ui_kit::tokens::{SPACING, TYPE};
use ui_shell::egui;

pub struct Settings;

impl Module for Settings {
    fn id(&self) -> ModuleId {
        ModuleId::Settings
    }

    fn icon(&self) -> Icon {
        Icon::SETTINGS
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &mut State) {
        components::section_title(ui, "Settings");
        components::caption(
            ui,
            "Saved on this PC. Display and sync affect this machine only.",
        );
        care_thresholds(ui, state);
        ui.add_space(SPACING.md);
        letterhead(ui, state);
        ui.add_space(SPACING.md);
        display(ui, state);
        ui.add_space(SPACING.md);
        sync_panel(ui, state);
        if state.role() == Role::Owner {
            ui.add_space(SPACING.md);
            crate::auth::staff_card(ui, state);
        }
    }
}

/// The High limits used by triage warnings and by the flag saved on new
/// vital observations. Per PC: two machines can disagree, so staff should set
/// these once from the Owner hat.
fn care_thresholds(ui: &mut egui::Ui, state: &mut State) {
    components::section_title(ui, "Care thresholds");
    components::caption(
        ui,
        "Used for the warning while typing and the High flag saved on new observations.",
    );
    components::card(ui, |ui| {
        let mut vitals = state.settings.vitals();
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut vitals.temperature_high_c)
                        .range(30.0..=45.0)
                        .speed(0.1),
                )
                .changed();
            ui.label("°C and above is High temperature");
        });
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut vitals.systolic_high)
                        .range(60.0..=300.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("mmHg and above is High systolic");
        });
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut vitals.diastolic_high)
                        .range(30.0..=200.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("mmHg and above is High diastolic");
        });
        if changed {
            state.settings.vitals = vitals.sanitized();
            state.settings_dirty = true;
        }
        if quiet_button(ui, "Reset to defaults").clicked() {
            state.settings.vitals = VitalThresholds::default();
            state.settings_dirty = true;
        }
    });
}

/// The lines printed under the clinic's name. Saved as you type; the shell
/// writes settings.json once at the end of the frame.
fn letterhead(ui: &mut egui::Ui, state: &mut State) {
    components::section_title(ui, "Clinic details (printed letterhead)");
    components::caption(
        ui,
        "Saved as you type. Prints on receipts, prescriptions and results.",
    );
    let mut name = state.settings.clinic_name.clone().unwrap_or_default();
    if text_field(ui, &mut name, "Clinic name", 240.0).changed() {
        state.settings.clinic_name = Some(name);
        state.settings_dirty = true;
    }
    ui.horizontal_wrapped(|ui| {
        if text_field(ui, &mut state.settings.address, "Address", 240.0).changed() {
            state.settings_dirty = true;
        }
        if text_field(ui, &mut state.settings.phone, "Phone", 150.0).changed() {
            state.settings_dirty = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        if text_field(ui, &mut state.settings.tax_number, "Tax / TIN", 150.0).changed() {
            state.settings_dirty = true;
        }
        if text_field(ui, &mut state.settings.footer, "Footer line", 240.0).changed() {
            state.settings_dirty = true;
        }
    });
}

/// Theme and zoom share state with the status-bar controls and shortcuts.
fn display(ui: &mut egui::Ui, state: &mut State) {
    components::section_title(ui, "Display");
    components::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, theme) in [
                ("Light", Theme::Light),
                ("Dark", Theme::Dark),
                ("Contrast", Theme::Contrast),
            ] {
                if ui.selectable_label(state.theme == theme, label).clicked() {
                    state.theme = theme;
                    state.theme_dirty = true;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    egui::DragValue::new(&mut state.zoom)
                        .range(0.80..=1.15)
                        .speed(0.01),
                )
                .changed()
            {
                state.zoom_dirty = true;
            }
            ui.label(egui::RichText::new("Display zoom").size(TYPE.small));
        });
    });
}

/// LAN replication setup. Off by default: a clinic works with zero peers.
fn sync_panel(ui: &mut egui::Ui, state: &mut State) {
    components::section_title(ui, "Sync & pairing");
    components::caption(
        ui,
        "Each PC keeps its own database. Sync copies changes over the LAN.",
    );
    components::card(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = SPACING.sm;
            let sync = &state.settings.sync;
            ui.label(egui::RichText::new(format!(
                "This PC: {} · port {}",
                sync.name(),
                sync.port()
            )));
            ui.label(egui::RichText::new(format!(
                "Pairing code: {}",
                lan_http::pairing::spaced(&sync.sync_token)
            )));
            ui.label(
                egui::RichText::new(format!(
                    "This PC id: {} · peers: {}",
                    state.device_id().chars().rev().take(8).collect::<String>(),
                    state.sync_status.peers
                ))
                .weak(),
            );
            if let Some(error) = state.sync_status.error.as_deref() {
                components::caption(ui, error);
            }

            let enabled = sync.enabled;
            let label = if enabled { "Sync now" } else { "Turn on sync" };
            if primary_button(ui, label).clicked() {
                if enabled {
                    state.sync_now();
                } else {
                    state.sync_set_enabled(true);
                }
            }

            ui.add_space(SPACING.sm);
            components::caption(ui, "Nearby PCs (you still enter their pairing code):");
            let nearby = state.discovery.nearby();
            let discovery_error = state.discovery.error().map(str::to_owned);
            if nearby.is_empty() {
                components::caption(ui, "None found yet. Check both PCs are on the same network.");
            } else {
                for pc in nearby {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} · {}:{}", pc.name, pc.host, pc.port));
                        if quiet_button(ui, "Use").clicked() {
                            state.sync_peer_draft.name = pc.name;
                            state.sync_peer_draft.host = pc.host;
                            state.sync_peer_draft.port = pc.port.to_string();
                        }
                    });
                }
            }
            if let Some(error) = discovery_error {
                components::caption(ui, &error);
            }

            ui.add_space(SPACING.sm);
            components::caption(ui, "Add another PC by its address and pairing code:");
            ui.horizontal_wrapped(|ui| {
                text_field(ui, &mut state.sync_peer_draft.name, "Name", 150.0);
                text_field(ui, &mut state.sync_peer_draft.host, "Address", 170.0);
                text_field(ui, &mut state.sync_peer_draft.port, "Port", 80.0);
                text_field(ui, &mut state.sync_peer_draft.token, "Pairing code", 170.0);
            });
            if secondary_sized(ui, "Add peer", 110.0).clicked() {
                state.sync_add_peer();
            }

            ui.add_space(SPACING.sm);
            if state.sync_peers.is_empty() {
                components::caption(ui, "No peers yet. Local work is unaffected.");
            } else {
                let peers: Vec<(String, String, Option<String>)> = state
                    .sync_peers
                    .iter()
                    .map(|p| {
                        (
                            p.id.clone(),
                            format!("{} · {}:{}", p.display_name(), p.host, p.port),
                            p.last_error.clone(),
                        )
                    })
                    .collect();
                for (id, label, error) in peers {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        if let Some(error) = error {
                            ui.label(egui::RichText::new(error).weak());
                        }
                        if quiet_button(ui, "Remove").clicked() {
                            state.sync_remove_peer(&id);
                        }
                    });
                }
            }
            if enabled {
                ui.add_space(SPACING.sm);
                let status = state.firewall.status();
                let port = state.settings.sync.port();
                let exe = std::env::current_exe()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                use crate::firewall::Snapshot;
                let (text, color) = match &status.snapshot {
                    Snapshot::Unprobed => (
                        "Checking whether this computer's firewall lets other PCs in…".to_owned(),
                        egui::Color32::from(ui_kit::theme::current(ui.ctx()).text_muted),
                    ),
                    Snapshot::Clear => (
                        "No host firewall is blocking other PCs.".to_owned(),
                        egui::Color32::from(ui_kit::theme::current(ui.ctx()).text_muted),
                    ),
                    Snapshot::Allowed(backend) => (
                        format!("Ports {port}/tcp and 5353/udp were allowed in {}.", backend.label()),
                        egui::Color32::from(ui_kit::theme::current(ui.ctx()).success),
                    ),
                    Snapshot::Unknown(backend) => (
                        format!(
                            "{} is running, so other PCs reach this one only after ports {port}/tcp and 5353/udp are allowed.",
                            backend.label()
                        ),
                        egui::Color32::from(ui_kit::theme::current(ui.ctx()).text_muted),
                    ),
                };
                ui.label(
                    egui::RichText::new(text)
                        .size(TYPE.small)
                        .color(color),
                );

                if status.snapshot.wants_allow() {
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!status.busy, |ui| {
                            if secondary_sized(ui, "Allow port", 110.0).clicked() {
                                state.firewall_allow_requested = true;
                            }
                        });
                        if status.busy {
                            components::caption(ui, "Waiting for permission…");
                        } else {
                            components::caption(ui, "Asks for the administrator password once.");
                        }
                    });
                }
                if let Some(error) = status.error {
                    ui.label(
                        egui::RichText::new(error)
                            .color(egui::Color32::from(ui_kit::theme::current(ui.ctx()).danger)),
                    );
                }
                if let Some(command) = status.snapshot.command(port, &exe) {
                    ui.horizontal_wrapped(|ui| {
                        components::caption(ui, &format!("Run this instead: {command}"));
                        if quiet_button(ui, "Copy").clicked() {
                            ui.ctx().copy_text(command.clone());
                        }
                    });
                }
            }
            if enabled && quiet_button(ui, "Turn off sync").clicked() {
                state.sync_set_enabled(false);
            }
        });
    });
}
