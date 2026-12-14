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
///
/// The happy path: this PC shows its code once, another PC pairs with it
/// (both links in one handshake), and discovery keeps addresses fresh
/// forever after. Everything else here is fallback or diagnostics.
fn sync_panel(ui: &mut egui::Ui, state: &mut State) {
    components::section_title(ui, "Sync & pairing");
    components::caption(
        ui,
        "Each PC keeps its own database. Sync copies changes between PCs on this network.",
    );
    components::card(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = SPACING.sm;
            let palette = ui_kit::theme::current(ui.ctx());
            let enabled = state.settings.sync.enabled;
            let my_name = state.settings.sync.name().to_owned();
            let my_token = state.settings.sync.sync_token.clone();
            let my_port = state.settings.sync.port();

            // Status is a word first, colour second.
            let (status_text, status_color) = if !enabled {
                (
                    "Sync is off on this PC.".to_owned(),
                    egui::Color32::from(palette.text_muted),
                )
            } else if let Some(error) = state.sync_status.error.as_deref() {
                (
                    format!("Sync needs attention — {error}"),
                    egui::Color32::from(palette.danger),
                )
            } else if state.sync_status.syncing {
                (
                    "Syncing now…".to_owned(),
                    egui::Color32::from(palette.text_muted),
                )
            } else if state.sync_peers.is_empty() {
                (
                    "Sync on — no other PCs paired yet.".to_owned(),
                    egui::Color32::from(palette.text_muted),
                )
            } else {
                let ago = state
                    .sync_status
                    .last_synced
                    .map(|at| {
                        let mins = at.elapsed().as_secs() / 60;
                        if mins == 0 {
                            "just now".to_owned()
                        } else {
                            format!("{mins} min ago")
                        }
                    })
                    .unwrap_or_else(|| "not yet".to_owned());
                (
                    format!(
                        "Sync on · {} paired · last synced {ago}",
                        state.sync_peers.len()
                    ),
                    egui::Color32::from(palette.success),
                )
            };
            ui.label(
                egui::RichText::new(status_text)
                    .size(TYPE.button)
                    .color(status_color),
            );
            if let Some(error) = state.sync_status.error.as_deref() {
                components::caption(ui, error);
            }

            ui.label(egui::RichText::new(format!("This PC: {my_name}")).strong());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(lan_http::pairing::spaced(&my_token))
                        .size(20.0)
                        .strong(),
                );
                if quiet_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(lan_http::pairing::spaced(&my_token));
                }
            });
            components::caption(
                ui,
                "Another PC enters this code once to pair with this one. Pairing then looks after itself.",
            );

            if !enabled {
                if primary_button(ui, "Turn on sync").clicked() {
                    state.sync_set_enabled(true);
                }
            } else if state.sync_pairing {
                ui.label("Pairing…");
            } else if secondary_sized(ui, "Sync now", 110.0).clicked() {
                state.sync_now();
            }

            if enabled {
                firewall_block(ui, state);
            }

            ui.add_space(SPACING.sm);
            components::section_title(ui, "Nearby PCs");
            let nearby = state.discovery.nearby();
            let discovery_error = state.discovery.error().map(str::to_owned);
            if nearby.is_empty() {
                if !enabled {
                    components::caption(ui, "Turn sync on to see other PCs on this network.");
                } else {
                    components::caption(
                        ui,
                        "None found yet. Check both PCs are on the same network and sync is on there too.",
                    );
                }
            }
            let paired_ids: Vec<String> = state
                .sync_peers
                .iter()
                .filter_map(|peer| peer.device_id.clone())
                .collect();
            for pc in &nearby {
                let already = paired_ids.iter().any(|id| id == &pc.id);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&pc.name).strong());
                    let seen = if pc.seen_secs_ago < 5 {
                        "just now".to_owned()
                    } else {
                        format!("{}s ago", pc.seen_secs_ago)
                    };
                    ui.label(egui::RichText::new(format!("{seen} · {}:{}", pc.host, pc.port)).weak());
                    if already {
                        ui.label(
                            egui::RichText::new("Paired")
                                .color(egui::Color32::from(palette.success)),
                        );
                    } else if !state.sync_pairing
                        && quiet_button(ui, "Pair…").clicked()
                    {
                        if !enabled {
                            state.sync_set_enabled(true);
                        }
                        state.sync_peer_draft.name = pc.name.clone();
                        state.sync_peer_draft.host = pc.host.clone();
                        state.sync_peer_draft.port = pc.port.to_string();
                        state.sync_peer_draft.token.clear();
                        state.sync_pair_for = Some((pc.name.clone(), pc.host.clone()));
                    }
                });
                if !already
                    && state.sync_pair_for.as_ref().is_some_and(|(name, host)| {
                        name == &pc.name && host == &pc.host
                    })
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("Code shown on {}:", pc.name));
                        text_field(ui, &mut state.sync_peer_draft.token, "Pairing code", 170.0);
                        if secondary_sized(ui, "Pair PC", 110.0).clicked() {
                            let draft = state.sync_peer_draft.clone();
                            state.sync_pair_for = None;
                            state.sync_pair(draft.name, draft.host, pc.port, draft.token);
                        }
                        if quiet_button(ui, "Cancel").clicked() {
                            state.sync_pair_for = None;
                        }
                    });
                    code_hint(ui, &state.sync_peer_draft.token);
                }
            }
            if let Some(error) = discovery_error {
                components::caption(ui, &error);
            }

            // Manual fallback for networks where discovery cannot see.
            let manual_label = if state.sync_show_manual {
                "Hide manual entry"
            } else {
                "PC not listed? Enter its address and code"
            };
            if quiet_button(ui, manual_label).clicked() {
                state.sync_show_manual = !state.sync_show_manual;
            }
            if state.sync_show_manual {
                ui.horizontal_wrapped(|ui| {
                    text_field(ui, &mut state.sync_peer_draft.name, "Name", 150.0);
                    text_field(ui, &mut state.sync_peer_draft.host, "Address", 170.0);
                    text_field(ui, &mut state.sync_peer_draft.port, "Port", 80.0);
                    text_field(ui, &mut state.sync_peer_draft.token, "Pairing code", 170.0);
                });
                code_hint(ui, &state.sync_peer_draft.token);
                if secondary_sized(ui, "Pair PC", 110.0).clicked() {
                    state.sync_add_peer();
                }
            }

            ui.add_space(SPACING.sm);
            components::section_title(ui, "Paired PCs");
            if state.sync_peers.is_empty() {
                components::caption(ui, "No peers yet. Local work is unaffected.");
            } else {
                let peers: Vec<(String, String, Option<String>)> = state
                    .sync_peers
                    .iter()
                    .map(|p| {
                        let word = match &p.last_error {
                            None => match &p.last_seen_at {
                                Some(seen) if !seen.is_empty() => {
                                    let time = seen.get(11..16).unwrap_or(seen);
                                    format!("Connected · checked {time}")
                                }
                                _ => "Paired — first check pending".to_owned(),
                            },
                            Some(error) if error.contains("Wrong pairing code") => {
                                "Wrong code — pair again".to_owned()
                            }
                            Some(error) if error.contains("Not reachable") => {
                                "Not reachable".to_owned()
                            }
                            Some(error) => error.clone(),
                        };
                        let name = if p.name.trim().is_empty() {
                            format!("{}:{}", p.host, p.port)
                        } else {
                            p.name.clone()
                        };
                        (p.id.clone(), format!("{name} — {word}"), p.last_error.clone())
                    })
                    .collect();
                for (id, label, error) in peers {
                    ui.horizontal(|ui| {
                        ui.label(&label);
                        if quiet_button(ui, "Remove").clicked() {
                            state.sync_remove_peer(&id);
                        }
                    });
                    if let Some(error) = error {
                        ui.label(egui::RichText::new(error).weak());
                    }
                }
            }

            egui::CollapsingHeader::new("Technical details")
                .default_open(false)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(format!(
                        "This PC id: {} · port {} · rows received: {}",
                        state.device_id().chars().rev().take(8).collect::<String>(),
                        my_port,
                        state.sync_status.applied
                    ))
                    .weak());
                });

            if enabled && quiet_button(ui, "Turn off sync").clicked() {
                state.sync_set_enabled(false);
            }
        });
    });
}

/// Live feedback while a code is typed: silent when it normalizes, plain
/// about what is missing otherwise.
fn code_hint(ui: &mut egui::Ui, token: &str) {
    if token.trim().is_empty() {
        return;
    }
    match lan_http::pairing::normalize(token) {
        Some(_) => {
            ui.label(
                egui::RichText::new("Code looks right").color(egui::Color32::from(
                    ui_kit::theme::current(ui.ctx()).success,
                )),
            );
        }
        None => {
            let count = token.chars().filter(|c| c.is_ascii_alphanumeric()).count();
            components::caption(
                ui,
                &format!(
                    "That code has {count} characters — it needs 10, as shown on the other PC."
                ),
            );
        }
    }
}

/// Whether this computer's firewall lets other PCs in, and the one button
/// that fixes it. The exact command stays one expander away, for the person
/// whose Windows refuses the prompt.
fn firewall_block(ui: &mut egui::Ui, state: &mut State) {
    use crate::firewall::Snapshot;
    let palette = ui_kit::theme::current(ui.ctx());
    let status = state.firewall.status();
    let port = state.settings.sync.port();
    let exe = std::env::current_exe()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (text, color) = match &status.snapshot {
        Snapshot::Unprobed => (
            "Checking whether this PC is ready to sync on this network…".to_owned(),
            egui::Color32::from(palette.text_muted),
        ),
        Snapshot::Clear => (
            "Ready to sync on this network.".to_owned(),
            egui::Color32::from(palette.text_muted),
        ),
        Snapshot::Allowed(backend) => (
            format!("Firewall allowed for this network ({}).", backend.label()),
            egui::Color32::from(palette.success),
        ),
        Snapshot::Unknown(backend) => (
            format!(
                "Windows security may be blocking sync. One approval is needed for {}.",
                backend.label()
            ),
            egui::Color32::from(palette.danger),
        ),
        Snapshot::PublicNetwork(_) => (
            "This Wi-Fi is marked Public, so Windows may block other PCs. Click Fix automatically."
                .to_owned(),
            egui::Color32::from(palette.danger),
        ),
    };
    ui.label(egui::RichText::new(text).size(TYPE.small).color(color));

    if status.snapshot.wants_allow() {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!status.busy, |ui| {
                if secondary_sized(ui, "Fix automatically", 150.0).clicked() {
                    state.firewall_allow_requested = true;
                }
            });
            if status.busy {
                components::caption(ui, "Waiting for permission…");
            } else {
                components::caption(ui, "Windows will ask permission once.");
            }
        });
    }
    if let Some(error) = status.error {
        ui.label(egui::RichText::new(error).color(egui::Color32::from(palette.danger)));
    }
    if let Some(command) = status.snapshot.command(port, &exe) {
        egui::CollapsingHeader::new(
            "Run the firewall command yourself (Administrator Command Prompt or PowerShell)",
        )
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                components::caption(ui, &command);
                if quiet_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(command.clone());
                }
            });
        });
    }
}
