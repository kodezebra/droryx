use crate::modules::{self, Module, primary_button, quiet_button, secondary_sized, unit_input};
use crate::state::{ModuleId, State, Station};
use crate::theme;
use std::path::PathBuf;
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme as kit_theme;
use ui_kit::tokens::{RADII, SPACING, TYPE};
use ui_shell::egui;
use ui_shell::regions::{self, Command, Palette, RailItem, Window};

pub struct ClinicShell {
    state: State,
    modules: Vec<Box<dyn Module>>,
    palette: Palette,
    settings_path: PathBuf,
    fonts_applied: bool,
}

impl ClinicShell {
    pub fn new(state: State, settings_path: PathBuf) -> Self {
        Self {
            state,
            modules: modules::all(),
            palette: Palette::default(),
            settings_path,
            fonts_applied: false,
        }
    }

    /// Commands follow the current hat. A role-scoped rail must not offer a
    /// palette command that silently does nothing, and the hint must be the
    /// key that actually opens the station.
    fn commands(&self) -> Vec<Command<State>> {
        let mut commands: Vec<Command<State>> = self
            .state
            .stations()
            .into_iter()
            .enumerate()
            .map(|(index, station)| {
                Command::new(station.label(), move |s: &mut State| {
                    s.open_station(station)
                })
                .hint(station_hotkey(index).unwrap_or(""))
            })
            .collect();
        commands.push(Command::new("Next patient", |s: &mut State| {
            s.next_patient()
        }));
        commands.push(
            Command::new("Zoom in", |s: &mut State| {
                s.zoom = theme::step_zoom(s.zoom, true);
                s.zoom_dirty = true;
            })
            .hint("Ctrl++"),
        );
        commands.push(
            Command::new("Zoom out", |s: &mut State| {
                s.zoom = theme::step_zoom(s.zoom, false);
                s.zoom_dirty = true;
            })
            .hint("Ctrl+-"),
        );
        commands.push(
            Command::new("Reset zoom", |s: &mut State| {
                s.zoom = theme::DESKTOP_ZOOM;
                s.zoom_dirty = true;
            })
            .hint("Ctrl+0"),
        );
        commands
    }

    pub fn window() -> Window {
        Window::default()
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        if !self.fonts_applied {
            theme::install_fonts(ui.ctx());
            theme::apply_zoom(ui.ctx(), self.state.zoom);
            fit_window_to_output(ui.ctx());
            self.fonts_applied = true;
        }
        if self.state.theme_dirty {
            let (palette, dark) = theme::palette_for(self.state.theme);
            kit_theme::install(ui.ctx(), palette, dark);
            // Palette install resets fonts to ui-kit's Inter stack; re-lead
            // with the product typeface and density.
            theme::install_fonts(ui.ctx());
            theme::apply_zoom(ui.ctx(), self.state.zoom);
            self.state.theme_dirty = false;
            self.state.settings.theme = Some(self.state.theme.name().to_owned());
            if let Err(e) = config::save(&self.settings_path, &self.state.settings) {
                self.state.notice = Some(format!("Could not save settings: {e}"));
            }
        }
        if self.state.zoom_dirty {
            theme::apply_zoom(ui.ctx(), self.state.zoom);
            self.state.zoom_dirty = false;
            self.state.settings.zoom = Some(self.state.zoom);
            if let Err(e) = config::save(&self.settings_path, &self.state.settings) {
                self.state.notice = Some(format!("Could not save settings: {e}"));
            }
        }
        if self.state.settings_dirty {
            self.state.settings_dirty = false;
            if let Err(e) = config::save(&self.settings_path, &self.state.settings) {
                self.state.notice = Some(format!("Could not save settings: {e}"));
            }
        }
        self.state.sync_tick();
        let had_input = ui.ctx().input(|i| !i.events.is_empty());
        self.state.note_activity(had_input);
        self.state.idle_tick();
        if self.state.locked() {
            crate::auth::lock_screen(ui, &mut self.state);
            return;
        }
        self.keys(ui);
        self.frame(ui);
        crate::auth::override_modal(ui.ctx(), &mut self.state);
        crate::auth::hat_switch_modal(ui.ctx(), &mut self.state);
        let commands = self.commands();
        self.palette.show(ui.ctx(), &commands, &mut self.state);
    }

    fn keys(&mut self, ui: &mut egui::Ui) {
        let stations = self.state.stations();
        let mut open = None;
        let mut close_drawer = false;
        let mut close_form = false;
        let palette_open = self.palette.is_open();
        ui.input(|i| {
            // The palette owns Escape while it is open; closing the drawer or
            // a form underneath it would lose the command the user typed.
            if i.key_pressed(egui::Key::Escape) && !palette_open {
                if self.state.selected_encounter.is_some() {
                    close_drawer = true;
                } else if self.state.show_new || self.state.show_svc_form {
                    close_form = true;
                }
            }
            for (index, station) in stations.iter().enumerate() {
                if let Some(key) = station_key(index) {
                    if i.key_pressed(key) {
                        open = Some(*station);
                    }
                }
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::P)
                || i.modifiers.ctrl && i.key_pressed(egui::Key::K)
            {
                self.palette.request_open();
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::T) {
                self.state.theme = self.state.theme.flipped();
                self.state.theme_dirty = true;
            }
            if i.modifiers.ctrl
                && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals))
            {
                self.state.zoom = theme::step_zoom(self.state.zoom, true);
                self.state.zoom_dirty = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Minus) {
                self.state.zoom = theme::step_zoom(self.state.zoom, false);
                self.state.zoom_dirty = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Num0) {
                self.state.zoom = theme::DESKTOP_ZOOM;
                self.state.zoom_dirty = true;
            }
        });
        if let Some(station) = open {
            self.state.open_station(station);
        }
        if close_drawer {
            if let Err(e) = self.state.close_drawer() {
                self.state.notice = Some(e.to_string());
            }
        }
        if close_form {
            self.state.close_forms();
        }
    }

    fn frame(&mut self, ui: &mut egui::Ui) {
        let active = self.state.active_module();

        regions::status(ui, |ui| self.status(ui));
        egui::Panel::top("clinic_topbar")
            .exact_size(56.0)
            .show(ui, |ui| self.top_bar(ui));

        // One navigation mechanism: the station rail. The top bar only holds
        // search and the walk-in action; it is not a second set of tabs.
        let stations = self.state.stations();
        let items: Vec<RailItem> = stations
            .iter()
            .enumerate()
            .map(|(index, station)| RailItem {
                icon: self
                    .modules
                    .iter()
                    .find(|module| module.id() == station.module())
                    .map(|module| module.icon())
                    .unwrap_or_else(|| modules::icon_for(station.module())),
                label: station.label(),
                hotkey: station_hotkey(index).unwrap_or(""),
            })
            .collect();
        let selected = stations
            .iter()
            .position(|station| *station == self.state.station)
            .unwrap_or(0);
        if let Some(index) = regions::rail(ui, &items, selected) {
            if let Some(station) = stations.get(index).copied() {
                self.state.open_station(station);
            }
        }

        // Mode A: a slide-over quick drawer takes the right edge only while a
        // patient card is selected. It replaces the visit rail so there is
        // never a second right-hand panel competing for the same clicks.
        let available = ui.available_width();
        let wide = available >= 1100.0;
        if self.state.selected_encounter.is_some() {
            // The drawer narrows with the window so a warning can never push
            // it under the center workspace on a small display.
            let drawer_width = (available * 0.34).clamp(260.0, 340.0);
            egui::Panel::right("quick_drawer")
                .exact_size(drawer_width)
                .resizable(false)
                .show(ui, |ui| self.quick_drawer(ui));
        } else if wide || self.state.pinned_patient.is_some() {
            let rail_width = if wide {
                (available * 0.26).clamp(220.0, 300.0)
            } else {
                180.0
            };
            egui::Panel::right("clinic_patient_rail")
                .exact_size(rail_width)
                .resizable(false)
                .show(ui, |ui| self.patient_rail(ui));
        }

        regions::workspace(ui, |ui| {
            // The workspace is the only scrolling region. Pinned chrome (top
            // bar, station rail, status, visit workspace) never scrolls with
            // the page. `auto_shrink(false)` keeps full-width boards and the
            // chart's two columns from narrowing when a scrollbar appears.
            egui::ScrollArea::vertical()
                .id_salt(format!("workspace-{active:?}"))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // `regions::workspace` already insets the center by
                    // xl/lg; adding a second inset here wasted 40px of
                    // width. This frame owns no padding. The scroll area
                    // is salted per module: switching stations lands at
                    // that module's top (and restores its own offset when
                    // you return), never mid-page inherited from another.
                    if let Some(module) = self.modules.iter_mut().find(|m| m.id() == active) {
                        module.draw(ui, &mut self.state);
                    }
                });
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        // 56px bar: 16px horizontal so the clinic name never sits flush
        // against the station rail, 8px vertical so the 40px controls keep
        // breathing room above and below instead of filling the bar edge to edge.
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(SPACING.lg as i8, SPACING.sm as i8))
            .show(ui, |ui| self.top_bar_inner(ui));
    }

    fn top_bar_inner(&mut self, ui: &mut egui::Ui) {
        let palette = kit_theme::current(ui.ctx());
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = SPACING.md;
            // Clinic name is chrome, not a clinical identifier: it may
            // ellipsize (with the full name on hover) before it can push
            // the search off a narrow window.
            let clinic_name = self.state.settings.clinic_name();
            let name_font = egui::FontId::new(TYPE.status, kit_theme::semibold());
            let shown_name = ellipsize(ui, clinic_name, name_font.clone(), 180.0);
            let name_resp = ui.label(
                egui::RichText::new(shown_name.clone())
                    .font(name_font)
                    .color(palette.text),
            );
            if shown_name != clinic_name {
                name_resp.on_hover_text(clinic_name);
            }
            // Compact left search: a patient name/phone needs ~30 chars,
            // not the whole bar. Width is a share of the window clamped
            // to a 200px floor and 460px cap; the right cluster pins to
            // the far edge and sheds its secondary label first when narrow.
            let search_width = (ui.available_width() * 0.34).clamp(200.0, 460.0);
            components::search_field_sized(
                ui,
                &mut self.state.search,
                "Find a patient…  Ctrl+K",
                search_width,
                40.0,
            );
            let show_local = ui.available_width() >= 300.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_sized(ui, "+ Walk-in", 112.0).clicked() {
                    self.state.show_new = true;
                    self.state.open_station(Station::Lobby);
                }
                if show_local {
                    ui.label(
                        egui::RichText::new("Local only · working")
                            .size(TYPE.status)
                            .color(palette.text_muted),
                    );
                }
            });
        });
    }

    fn patient_rail(&mut self, ui: &mut egui::Ui) {
        // Panel inset (16h/12v) matching the workspace gutter language, and
        // its own scroll: a long visit's lines must never clip unreachable
        // below the window edge. `auto_shrink(false)` keeps the rail width
        // fixed when the scrollbar appears.
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(SPACING.lg as i8, SPACING.md as i8))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.patient_rail_inner(ui));
            });
    }

    fn patient_rail_inner(&mut self, ui: &mut egui::Ui) {
        ui.add_space(SPACING.sm);
        components::section_title(ui, "Visit workspace");
        let Some(patient) = self.state.pinned_patient.clone() else {
            components::empty_state(
                ui,
                "No patient pinned",
                "Tap a name in Queue to open a visit.",
            );
            return;
        };

        // Patient banner: name plus a second identifier, on every screen that
        // acts on this patient. Both wrap; neither is ever truncated.
        ui.label(components::semibold(&patient.full_name).size(TYPE.heading));
        components::caption(ui, &format!("ID {} · phone {}", patient.id, patient.phone));
        let mut identity = String::new();
        if let Some(age) = patient.age {
            identity.push_str(&format!("{age} years · "));
        }
        identity.push_str(&patient.sex);
        components::caption(ui, &identity);

        let visit = self
            .state
            .visits
            .iter()
            .find(|v| Some(&v.id) == self.state.pinned_visit.as_ref())
            .map(|v| (v.queue_no, v.status.clone()));
        if let Some((queue_no, status)) = &visit {
            components::caption(ui, &format!("#{queue_no} · {status}"));
        }
        // The allergy is a callout, not a badge, and is visible in every role.
        if !patient.allergies.is_empty() {
            self.allergy_callout(ui, &patient.allergies);
        }
        // An abnormal lab result is the other fact that changes what happens
        // next, so it sits beside the allergy, in words.
        if let Some(result) = self.state.abnormal_result.clone() {
            crate::modules::result_callout(ui, &mut self.state, &result);
        }
        ui.separator();

        components::section_title(ui, "This visit");
        components::caption(ui, "Today's lines, newest first.");
        let see_money = self.state.sees_money();
        for line in &self.state.lines {
            ui.horizontal(|ui| {
                ui.label(&line.name);
                if see_money {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::modules::status_badge(ui, line.status());
                        ui.label(components::numeric(self.state.money(line.price_minor)));
                    });
                } else {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Payment as a word only: never an amount off-Counter.
                        crate::modules::status_badge(ui, line.status());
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
            if primary_button(ui, "Finish visit").clicked() {
                if let Err(e) = self.state.finish_visit() {
                    self.state.notice = Some(e.to_string());
                }
            }
        } else if active == ModuleId::Lab {
            // The rail acts on the pinned patient, not on a queue card. Its
            // button must do the work, not send the user to another button.
            let lab = self
                .state
                .visible_lines()
                .into_iter()
                .find(|line| line.delivered_at.is_none());
            match lab {
                Some(lab) => {
                    let awaiting_sample = self
                        .state
                        .line_request(&lab)
                        .is_some_and(|request| request.status == "ordered");
                    let label = if awaiting_sample {
                        "Take sample"
                    } else {
                        "Enter result"
                    };
                    if primary_button(ui, label).clicked() {
                        let result = if awaiting_sample {
                            self.state.start_sample(&lab)
                        } else {
                            self.state.focus_lab_result(&lab);
                            Ok(())
                        };
                        if let Err(e) = result {
                            self.state.notice = Some(e.to_string());
                        }
                    }
                }
                None => components::caption(ui, "No test waiting for this patient"),
            }
        } else if active == ModuleId::Pharmacy {
            let drug = self
                .state
                .visible_lines()
                .into_iter()
                .find(|line| line.delivered_at.is_none());
            match drug {
                Some(drug) => {
                    if drug.collect_before && drug.needs_payment() {
                        components::caption(ui, "Pay at counter first");
                    }
                    if primary_button(ui, "Give medicine").clicked() {
                        if let Err(e) = self.state.give_medicine(&drug) {
                            self.state.notice = Some(e.to_string());
                        }
                    }
                }
                None => components::caption(ui, "No medicine waiting for this patient"),
            }
        } else if active == ModuleId::Counter {
            // Read the due amount without touching the Counter's own selection:
            // this rail is drawn every frame and must not overwrite a cashier
            // who is picking individual lines.
            let due: i64 = self
                .state
                .lines
                .iter()
                .filter(|line| line.needs_payment())
                .map(|line| line.remaining_minor())
                .sum();
            if due > 0 {
                if primary_button(ui, "Take payment").clicked() {
                    self.state.select_all_to_pay();
                    if self.state.tender.trim().is_empty() {
                        self.state.tender = due.to_string();
                    }
                    if let Err(e) = self.state.take_payment() {
                        self.state.notice = Some(e.to_string());
                    }
                }
            } else {
                components::caption(ui, "Nothing to pay for this patient");
            }
        } else if active == ModuleId::Queue {
            let status = visit
                .as_ref()
                .map(|(_, status)| status.as_str())
                .unwrap_or("");
            if status == "waiting" && primary_button(ui, "Send to doctor").clicked() {
                if let Some(id) = self.state.pinned_visit.clone() {
                    if let Err(e) = self.state.send_to_doctor(&id) {
                        self.state.notice = Some(e.to_string());
                    }
                }
            }
        }
        if secondary_sized(ui, "Next patient", ui.available_width()).clicked() {
            self.state.next_patient();
        }
    }

    fn quick_drawer(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(SPACING.lg as i8, SPACING.md as i8))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.quick_drawer_inner(ui));
            });
    }

    fn quick_drawer_inner(&mut self, ui: &mut egui::Ui) {
        components::section_title(ui, "Quick triage");
        let Some(encounter) = self.state.selected_encounter().cloned() else {
            components::empty_state(ui, "No patient", "Select a card in the lobby.");
            return;
        };
        components::caption(
            ui,
            &format!("#{} · {}", encounter.queue_no, encounter.encounter_type),
        );
        if let Some(patient) = self.state.pinned_patient.clone() {
            ui.label(components::semibold(&patient.full_name).size(TYPE.heading));
            components::caption(
                ui,
                &format!("{} · {}", patient.age.unwrap_or(0), patient.sex),
            );
            if !patient.allergies.is_empty() {
                self.allergy_callout(ui, &patient.allergies);
            }
        }

        ui.add_space(SPACING.sm);
        components::card(ui, |ui| {
            ui.label(components::semibold("Vitals & triage"));
            let limits = self.state.settings.vitals();
            let warnings = self.state.settings.vital_warnings(
                &self.state.triage_temp,
                &self.state.triage_sys,
                &self.state.triage_dia,
            );
            let temp_warn = warnings
                .temperature
                .then(|| format!("High temperature · above {} °C", limits.temperature_high_c));
            let sys_warn = warnings
                .systolic
                .then(|| format!("High systolic pressure · above {}", limits.systolic_high));
            let dia_warn = warnings
                .diastolic
                .then(|| format!("High diastolic pressure · above {}", limits.diastolic_high));

            unit_input(
                ui,
                "Temperature",
                &mut self.state.triage_temp,
                "37.2",
                "°C",
                temp_warn.as_deref(),
                ui.available_width() - 48.0,
            );
            ui.horizontal(|ui| {
                // Two fields share the row; fixed widths used to overflow the
                // drawer once a warning was added on either side.
                let half = ((ui.available_width() - 64.0) * 0.5).clamp(72.0, 120.0);
                unit_input(
                    ui,
                    "Systolic",
                    &mut self.state.triage_sys,
                    "120",
                    "",
                    sys_warn.as_deref(),
                    half,
                );
                ui.label("/");
                unit_input(
                    ui,
                    "Diastolic",
                    &mut self.state.triage_dia,
                    "80",
                    "mmHg",
                    dia_warn.as_deref(),
                    half,
                );
            });
            unit_input(
                ui,
                "Pulse",
                &mut self.state.triage_pulse,
                "78",
                "bpm",
                None,
                ui.available_width() - 48.0,
            );
            components::caption(ui, "Enter saves · Escape closes and saves.");
        });

        if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            if let Err(e) = self.state.save_triage() {
                self.state.notice = Some(e.to_string());
            }
        }
        ui.add_space(SPACING.sm);
        if primary_button(ui, "Send to Doctor →").clicked() {
            if let Err(e) = self.state.route_selected("doctor") {
                self.state.notice = Some(e.to_string());
            }
        }
        if secondary_sized(ui, "Open Full Chart", ui.available_width()).clicked() {
            if let Err(e) = self.state.open_chart() {
                self.state.notice = Some(e.to_string());
            }
        }
        if quiet_button(ui, "Close").clicked() {
            if let Err(e) = self.state.close_drawer() {
                self.state.notice = Some(e.to_string());
            }
        }
    }

    fn allergy_callout(&self, ui: &mut egui::Ui, allergies: &str) {
        let palette = kit_theme::current(ui.ctx());
        let tint = palette.surface.mix(palette.danger, 0.14);
        egui::Frame::NONE
            .fill(egui::Color32::from(tint))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from(palette.danger)))
            .corner_radius(egui::CornerRadius::same(RADII.sm as u8))
            .inner_margin(egui::Margin::symmetric(SPACING.sm as i8, SPACING.sm as i8))
            .show(ui, |ui| {
                ui.label(
                    components::semibold("ALLERGY").color(egui::Color32::from(palette.danger)),
                );
                ui.label(egui::RichText::new(allergies).color(egui::Color32::from(palette.text)));
                components::caption(ui, "Check before prescribing");
            });
    }

    fn sync_word(&self) -> String {
        let status = &self.state.sync_status;
        if !self.state.settings.sync.enabled {
            "Sync off".to_owned()
        } else if status.syncing {
            "Syncing".to_owned()
        } else if status.error.is_some() {
            "Sync needs attention · working locally".to_owned()
        } else if let Some(at) = status.last_synced {
            format!("Synced · {}s ago", at.elapsed().as_secs())
        } else {
            "Waiting for peers".to_owned()
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        // The role switcher stays, but it is named rather than three orphan
        // labels. The patient lives in the banner, not in the chrome.
        // Leading inset so the first segment is not flush with the rail;
        // the 36px status bar is compact chrome (list-density), so its
        // labels keep the row height the bar itself defines.
        ui.add_space(SPACING.lg);
        ui.label("Working as:");
        if let Some(session) = self.state.session.clone() {
            ui.label(components::semibold(&session.name));
            ui.label(format!("· {}", session.hat.label()));
            // Only this person's own hats: a doctor who also mans Lab,
            // Pharmacy and the front desk flips between them here, and the
            // money hats ask for the PIN again (see `switch_hat`).
            for hat in session.hats.iter().filter(|hat| **hat != session.hat) {
                if ui.selectable_label(false, hat.label()).clicked() {
                    self.state.switch_hat(*hat);
                }
            }
            if quiet_button(ui, "Sign out").clicked() {
                self.state.lock();
            }
        }
        if let Some(notice) = self.state.notice.take() {
            // Notices ellipsize (full text on hover) instead of pushing
            // the right-hand tail off a narrow status bar.
            let accent = kit_theme::current(ui.ctx()).accent;
            let max_w = (ui.available_width() * 0.35).clamp(120.0, 360.0);
            let shown = ellipsize(
                ui,
                &notice,
                egui::FontId::new(TYPE.status, egui::FontFamily::Proportional),
                max_w,
            );
            let truncated = shown != notice;
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = SPACING.sm;
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
                Icon::CHECK
                    .image(18.0, egui::Color32::from(accent))
                    .paint_at(ui, rect);
                let resp = ui.label(
                    egui::RichText::new(&shown)
                        .size(TYPE.status)
                        .color(egui::Color32::from(accent)),
                );
                if truncated {
                    resp.on_hover_text(&notice);
                }
            });
        }
        // Word-style zoom control at the extreme right end: one custom
        // painted widget (see `zoom_control`) registered first in the
        // right-to-left tail so it lands flush to the edge, version after it.
        regions::status_end(ui, |ui| {
            // Sync is a word first: the colour of this label never carries
            // the state on its own.
            ui.label(
                egui::RichText::new(self.sync_word())
                    .size(TYPE.status)
                    .weak(),
            );
            ui.add_space(SPACING.md);
            // Leading space in this right-to-left tail is the right-edge
            // inset, mirroring the left cluster's 16px: the zoom percent
            // never sits flush against the window edge.
            ui.add_space(SPACING.lg);
            zoom_control(ui, &mut self.state);
            ui.add_space(SPACING.md);
            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(TYPE.status)
                    .weak(),
            );
        });
    }
}

/// Truncate `text` with an ellipsis to fit `max_width` at `font`. Chrome
/// labels only (clinic name, status notices) — clinical identifiers are
/// never ellipsized. Callers keep the full string for a hover tooltip.
fn ellipsize(ui: &egui::Ui, text: &str, font: egui::FontId, max_width: f32) -> String {
    let measure = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE)
            .size()
            .x
    };
    if measure(text) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let avail = (max_width - measure(ellipsis)).max(0.0);
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        if measure(&candidate) > avail {
            break;
        }
        out = candidate;
    }
    format!("{out}{ellipsis}")
}

/// First-frame window fit: if the window manager placed the window larger
/// than the output (half the status bar off-screen), shrink — never grow —
/// it to 92% of the monitor. Runs once; afterwards the WM/user owns size.
fn fit_window_to_output(ctx: &egui::Context) {
    let (monitor, inner) = ctx.input(|i| {
        let v = i.viewport();
        (v.monitor_size, v.inner_rect)
    });
    if let (Some(m), Some(r)) = (monitor, inner) {
        let max = egui::vec2(m.x * 0.92, m.y * 0.92);
        if r.width() > max.x || r.height() > max.y {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                r.width().min(max.x),
                r.height().min(max.y),
            )));
        }
    }
}

/// Word-style zoom control, hand-painted: tiny muted −/+ glyphs (text, not
/// buttons), a 2px track, and an 8px round knob — deliberately quiet so it
/// never pulls the eye in the chrome. Dragging previews the thumb position
/// but commits only on release, snapped to a 5% step, so zoom never
/// rebuilds the font atlas mid-drag. The whole control allocates exactly
/// the 36px bar height, so nothing paints outside the status bar at any
/// zoom. Clicking the percentage resets to the default.
fn zoom_control(ui: &mut egui::Ui, state: &mut State) {
    const TRACK_W: f32 = 100.0;
    const W: f32 = 194.0;
    let palette = kit_theme::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(W, 36.0), egui::Sense::hover());
    let minus_rect = egui::Rect::from_min_size(rect.min, egui::vec2(18.0, 36.0));
    let track_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 22.0, rect.top()),
        egui::vec2(TRACK_W, 36.0),
    );
    let plus_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 126.0, rect.top()),
        egui::vec2(18.0, 36.0),
    );
    let percent_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 150.0, rect.top()),
        egui::vec2(44.0, 36.0),
    );

    let minus = ui
        .interact(minus_rect, ui.id().with("zoom-out"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Zoom out (Ctrl+-)");
    if minus.clicked() {
        state.zoom = theme::step_zoom(state.zoom, false);
        state.zoom_dirty = true;
    }
    let plus = ui
        .interact(plus_rect, ui.id().with("zoom-in"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Zoom in (Ctrl++)");
    if plus.clicked() {
        state.zoom = theme::step_zoom(state.zoom, true);
        state.zoom_dirty = true;
    }
    let percent = ui
        .interact(
            percent_rect,
            ui.id().with("zoom-reset"),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Display zoom — click to reset to 95% (Ctrl+0)");
    if percent.clicked() {
        state.zoom = theme::DESKTOP_ZOOM;
        state.zoom_dirty = true;
    }
    let track = ui
        .interact(
            track_rect,
            ui.id().with("zoom-slider"),
            egui::Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Display zoom — drag, or Ctrl++/Ctrl+-");

    let mut displayed = state.zoom;
    if track.dragged() {
        if let Some(pos) = track.interact_pointer_pos() {
            displayed = egui::emath::remap_clamp(pos.x, track_rect.x_range(), 0.80..=1.15);
        }
    }
    if track.drag_stopped() {
        let snapped = theme::snap_zoom(displayed);
        if snapped != state.zoom {
            state.zoom = snapped;
            state.zoom_dirty = true;
        }
    }
    if track.has_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp)) {
            state.zoom = theme::step_zoom(state.zoom, true);
            state.zoom_dirty = true;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown))
        {
            state.zoom = theme::step_zoom(state.zoom, false);
            state.zoom_dirty = true;
        }
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let cy = rect.center().y;
        let thumb_x = egui::emath::remap_clamp(displayed, 0.80..=1.15, track_rect.x_range());
        painter.hline(
            egui::Rangef::new(track_rect.left(), thumb_x),
            cy,
            egui::Stroke::new(2.0, egui::Color32::from(palette.border_strong)),
        );
        painter.hline(
            egui::Rangef::new(thumb_x, track_rect.right()),
            cy,
            egui::Stroke::new(2.0, egui::Color32::from(palette.border)),
        );
        if track.has_focus() {
            painter.rect_stroke(
                egui::Rect::from_min_max(
                    egui::pos2(track_rect.left(), cy - 7.0),
                    egui::pos2(track_rect.right(), cy + 7.0),
                ),
                egui::CornerRadius::same(RADII.sm as u8),
                egui::Stroke::new(1.5, egui::Color32::from(palette.accent_ink())),
                egui::StrokeKind::Inside,
            );
        }
        let knob_center = egui::pos2(thumb_x, cy);
        let knob_stroke = if track.hovered() || track.dragged() || track.has_focus() {
            palette.accent_ink()
        } else {
            palette.border_strong
        };
        painter.circle_filled(knob_center, 4.0, egui::Color32::from(palette.surface));
        painter.circle_stroke(
            knob_center,
            4.0,
            egui::Stroke::new(1.0, egui::Color32::from(knob_stroke)),
        );
        let glyph = |r: egui::Rect, text: &str, hovered: bool| {
            let ink = if hovered {
                palette.text
            } else {
                palette.text_muted
            };
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::new(TYPE.small, egui::FontFamily::Proportional),
                egui::Color32::from(ink),
            );
        };
        glyph(minus_rect, "−", minus.hovered());
        glyph(plus_rect, "+", plus.hovered());
        let percent_ink = if percent.hovered() {
            palette.text
        } else {
            palette.text_muted
        };
        painter.text(
            percent_rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{:.0}%", state.zoom * 100.0),
            egui::FontId::new(TYPE.status, kit_theme::numeric()),
            egui::Color32::from(percent_ink),
        );
    }
}

/// Segmented control reused by the chart's reference-pane filter.
pub(crate) fn underline_tabs(
    ui: &mut egui::Ui,
    id: egui::Id,
    tabs: &[(String, Icon)],
    selected: usize,
) -> Option<usize> {
    const HEIGHT: f32 = 40.0;
    const PAD_X: f32 = 16.0;
    const ICON_SIZE: f32 = 16.0;
    const ICON_GAP: f32 = 6.0;
    const TAB_FONT: f32 = 16.0;

    let palette = kit_theme::current(ui.ctx());
    let full = ui.available_rect_before_wrap();
    let bar = egui::Rect::from_min_size(full.min, egui::vec2(full.width(), HEIGHT));
    let cell_radius = egui::CornerRadius {
        nw: RADII.sm as u8,
        ne: RADII.sm as u8,
        sw: 0,
        se: 0,
    };
    let baseline = bar.bottom();
    ui.painter().hline(
        bar.x_range(),
        baseline,
        egui::Stroke::new(1.0, egui::Color32::from(palette.border)),
    );

    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = SPACING.xs;

    let mut clicked = None;
    let mut selected_rect = None;
    for (index, (label, icon)) in tabs.iter().enumerate() {
        let is_selected = index == selected;
        let font = if is_selected {
            egui::FontId::new(TAB_FONT, kit_theme::semibold())
        } else {
            egui::FontId::proportional(TAB_FONT)
        };
        let ink = if is_selected {
            palette.accent_ink()
        } else {
            palette.text_muted
        };
        let text_width = row
            .painter()
            .layout_no_wrap(label.clone(), font.clone(), egui::Color32::from(ink))
            .size()
            .x;
        let tab_width = ICON_SIZE + ICON_GAP + text_width + PAD_X * 2.0;
        let (rect, response) =
            row.allocate_exact_size(egui::vec2(tab_width, HEIGHT), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if is_selected {
            selected_rect = Some(rect);
        }
        if row.is_rect_visible(rect) {
            let (fill, draw_color): (egui::Color32, _) = if is_selected {
                (
                    egui::Color32::from(palette.accent_soft),
                    palette.accent_ink(),
                )
            } else if response.hovered() {
                (row.visuals().widgets.hovered.bg_fill, palette.text)
            } else {
                (egui::Color32::TRANSPARENT, palette.text_muted)
            };
            let cell = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), baseline - 1.0));
            let painter = row.painter();
            if fill != egui::Color32::TRANSPARENT {
                painter.rect_filled(cell, cell_radius, fill);
            }
            // The tab has no frame: this ring is the only focus cue.
            if response.has_focus() {
                painter.rect_stroke(
                    cell,
                    cell_radius,
                    egui::Stroke::new(2.0, egui::Color32::from(palette.accent_ink())),
                    egui::StrokeKind::Inside,
                );
            }
            let galley =
                painter.layout_no_wrap(label.clone(), font, egui::Color32::from(draw_color));
            let content_width = ICON_SIZE + ICON_GAP + galley.size().x;
            let start_x = rect.center().x - content_width * 0.5;
            let icon_rect = egui::Rect::from_min_size(
                egui::pos2(start_x, rect.center().y - ICON_SIZE * 0.5),
                egui::Vec2::splat(ICON_SIZE),
            );
            icon.image(ICON_SIZE, egui::Color32::from(draw_color))
                .paint_at(&row, icon_rect);
            painter.galley(
                egui::pos2(
                    start_x + ICON_SIZE + ICON_GAP,
                    rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                egui::Color32::from(draw_color),
            );
        }
        if response.clicked() {
            clicked = Some(index);
        }
    }

    if let Some(target) = selected_rect {
        let min_x = ui
            .ctx()
            .animate_value_with_time(id.with("min_x"), target.left(), 0.12);
        let max_x = ui
            .ctx()
            .animate_value_with_time(id.with("max_x"), target.right(), 0.12);
        let indicator = egui::Rect::from_min_max(
            egui::pos2(min_x, baseline - 2.0),
            egui::pos2(max_x, baseline + 0.5),
        );
        ui.painter().rect_filled(
            indicator,
            egui::CornerRadius::same(1),
            egui::Color32::from(palette.accent_ink()),
        );
    }

    ui.advance_cursor_after_rect(bar);
    clicked
}

/// Rail position to function key. This is the only key mapping: the rail
/// tooltip, the palette hint and the key router all derive from it, so a hat
/// with fewer stations cannot advertise a key that opens something else.
fn station_key(index: usize) -> Option<egui::Key> {
    match index {
        0 => Some(egui::Key::F1),
        1 => Some(egui::Key::F2),
        2 => Some(egui::Key::F3),
        3 => Some(egui::Key::F4),
        4 => Some(egui::Key::F5),
        5 => Some(egui::Key::F6),
        6 => Some(egui::Key::F7),
        7 => Some(egui::Key::F8),
        8 => Some(egui::Key::F9),
        9 => Some(egui::Key::F10),
        _ => None,
    }
}

fn hotkey_label(key: egui::Key) -> &'static str {
    match key {
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        _ => "",
    }
}

fn station_hotkey(index: usize) -> Option<&'static str> {
    station_key(index).map(hotkey_label)
}

#[cfg(test)]
mod tests {
    use super::{station_hotkey, station_key};
    use crate::state::{Role, Station};

    #[test]
    fn every_role_station_has_a_registered_key() {
        for role in [
            Role::Front,
            Role::Clinician,
            Role::Lab,
            Role::Pharmacy,
            Role::Owner,
        ] {
            for (index, station) in Station::for_role(role).into_iter().enumerate() {
                assert!(
                    station_key(index).is_some(),
                    "{} has no key",
                    station.label()
                );
                assert_eq!(
                    station_hotkey(index).unwrap(),
                    format!("F{}", index + 1),
                    "{} advertises a key that does not open it",
                    station.label()
                );
            }
        }
    }
}
