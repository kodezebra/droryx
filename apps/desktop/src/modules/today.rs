use super::{
    Module, primary_button, quiet_button, secondary_button, secondary_sized, status_badge,
    text_field,
};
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

        ui.add_space(SPACING.md);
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
                            "Checking whether this computer's firewall lets other PCs in…"
                                .to_owned(),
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
                    ui.label(egui::RichText::new(text).size(ui_kit::tokens::TYPE.small).color(color));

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
                        ui.label(egui::RichText::new(error).color(egui::Color32::from(ui_kit::theme::current(ui.ctx()).danger)));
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
}
